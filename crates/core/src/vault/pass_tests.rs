//! The pass through open folders against the path checks it stands in for.
use super::{
    read_tests::{Fixture, json},
    *,
};
use crate::catalog::{self, CatalogFilter};
use std::os::unix::fs::{PermissionsExt, symlink};

type Outcome = std::result::Result<Vec<(String, String)>, (String, String)>;

fn outcome(read: Result<Vec<(SkillRecord, SkillMetadata)>>) -> Outcome {
    read.map(|skills| {
        skills
            .iter()
            .map(|(record, metadata)| (json(record), toml::to_string(metadata).unwrap()))
            .collect()
    })
    .map_err(|error| (error.code.to_string(), error.message))
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A copy of the fixture's vault whose texts all say OUTSIDE.
fn outside(f: &Fixture) -> PathBuf {
    let outside = f.root.join("outside");
    for name in ["skills", "meta"] {
        fs::create_dir_all(outside.join(name)).unwrap();
    }
    fs::copy(f.vault.root.join("box.toml"), outside.join("box.toml")).unwrap();
    for id in 0..4 {
        let (skill, meta) = (
            format!("skills/sample-{id}"),
            format!("meta/sample-{id}.toml"),
        );
        fs::create_dir(outside.join(&skill)).unwrap();
        fs::write(
            outside.join(skill).join("SKILL.md"),
            format!("---\nname: sample-{id}\ndescription: OUTSIDE\n---\n"),
        )
        .unwrap();
        fs::copy(f.vault.root.join(&meta), outside.join(meta)).unwrap();
    }
    outside
}

fn put_link(path: &Path, target: &Path) {
    fs::rename(path, path.with_extension("away")).unwrap();
    symlink(target, path).unwrap();
}

#[test]
fn a_damaged_vault_is_judged_as_by_the_path_checks() {
    type Damage = fn(&Path);
    let cases: &[(&str, bool, Damage)] = &[
        ("healthy", true, |_| {}),
        ("Finder files", true, |v| {
            fs::write(v.join("skills/.DS_Store"), "x").unwrap();
            fs::write(v.join("meta/.DS_Store"), "x").unwrap();
        }),
        ("extra files in a skill", true, |v| {
            fs::write(v.join("skills/sample-1/notes.txt"), "x").unwrap();
        }),
        ("a skill folder not listable", true, |v| {
            set_mode(&v.join("skills/sample-1"), 0o311);
        }),
        ("a skill folder not enterable", false, |v| {
            set_mode(&v.join("skills/sample-1"), 0o600);
        }),
        ("skills not listable", false, |v| {
            set_mode(&v.join("skills"), 0o311)
        }),
        ("SKILL.md not readable", false, |v| {
            set_mode(&v.join("skills/sample-1/SKILL.md"), 0);
        }),
        ("metadata not readable", false, |v| {
            set_mode(&v.join("meta/sample-1.toml"), 0);
        }),
        ("no SKILL.md", false, |v| {
            fs::remove_file(v.join("skills/sample-1/SKILL.md")).unwrap();
        }),
        ("no metadata", false, |v| {
            fs::remove_file(v.join("meta/sample-1.toml")).unwrap();
        }),
        ("no skills folder", false, |v| {
            fs::rename(v.join("skills"), v.join("elsewhere")).unwrap();
        }),
        ("no skill folder", false, |v| {
            fs::remove_dir_all(v.join("skills/sample-1")).unwrap();
        }),
        ("a file among the skills", false, |v| {
            fs::write(v.join("skills/notes"), "x").unwrap();
        }),
        ("an unsafe skill name", false, |v| {
            fs::create_dir(v.join("skills/Not Safe")).unwrap();
        }),
        ("a file among the metadata", false, |v| {
            fs::write(v.join("meta/notes.txt"), "x").unwrap();
        }),
        ("a folder among the metadata", false, |v| {
            fs::create_dir(v.join("meta/sample-9.toml")).unwrap();
        }),
        ("a pipe as SKILL.md", false, |v| {
            let path = v.join("skills/sample-1/SKILL.md");
            fs::remove_file(&path).unwrap();
            assert!(
                Command::new("/usr/bin/mkfifo")
                    .arg(path)
                    .status()
                    .unwrap()
                    .success()
            );
        }),
        ("a folder as SKILL.md", false, |v| {
            let path = v.join("skills/sample-1/SKILL.md");
            fs::remove_file(&path).unwrap();
            fs::create_dir(path).unwrap();
        }),
        ("invalid TOML", false, |v| {
            fs::write(v.join("meta/sample-1.toml"), "id = ").unwrap();
        }),
        ("metadata of another skill", false, |v| {
            fs::copy(v.join("meta/sample-2.toml"), v.join("meta/sample-1.toml")).unwrap();
        }),
        ("invalid frontmatter", false, |v| {
            fs::write(v.join("skills/sample-1/SKILL.md"), "no frontmatter").unwrap();
        }),
        ("SKILL.md not UTF-8", false, |v| {
            fs::write(v.join("skills/sample-1/SKILL.md"), [0xff]).unwrap();
        }),
        ("two damages", false, |v| {
            fs::write(v.join("skills/sample-1/SKILL.md"), "no frontmatter").unwrap();
            fs::write(v.join("meta/sample-0.toml"), "id = ").unwrap();
        }),
    ];
    for (case, readable, damage) in cases {
        let f = Fixture::new(4);
        damage(&f.vault.root);
        let by_path = outcome(f.vault.read_all_by_path());
        assert_eq!(by_path.is_ok(), *readable, "{case}: {by_path:?}");
        assert_eq!(outcome(f.vault.read_all()), by_path, "{case}");
        if let Some(skills) = pass::read_all(&f.vault) {
            assert_eq!(outcome(Ok(skills)), by_path, "{case}");
        }
        // So that the fixture can be removed; some cases have no such folder.
        for folder in ["skills", "skills/sample-1"] {
            let _ =
                fs::set_permissions(f.vault.root.join(folder), fs::Permissions::from_mode(0o755));
        }
    }
}

#[test]
fn a_link_put_on_the_way_during_a_pass_is_refused() {
    // Replaced just before `sample-2` is read, with a link to other texts.
    for name in [
        "skills/sample-2",
        "skills/sample-2/SKILL.md",
        "meta/sample-2.toml",
        "skills",
        "meta",
        "",
    ] {
        for by_path in [false, true] {
            let f = Fixture::new(4);
            let target = outside(&f);
            let path = if name.is_empty() {
                f.vault.root.clone()
            } else {
                f.vault.root.join(name)
            };
            let link = path.clone();
            probe::before("sample-2", move || put_link(&link, &target.join(name)));
            let read = if by_path {
                f.vault.read_all_by_path()
            } else {
                f.vault.read_all()
            };
            assert_eq!(
                outcome(read).unwrap_err(),
                (
                    "SYMLINK_PATH".to_string(),
                    format!("Refusing symbolic link: {}", path.display())
                ),
                "{name} by path: {by_path}"
            );
        }
        // The open folders alone never answer for it.
        let f = Fixture::new(4);
        let (path, target) = (f.vault.root.join(name), outside(&f).join(name));
        let path = PathBuf::from(path.to_str().unwrap().trim_end_matches('/'));
        probe::before("sample-2", move || put_link(&path, &target));
        assert!(pass::read_all(&f.vault).is_none(), "{name}");
    }
}

#[test]
fn a_link_above_the_vault_during_a_pass_is_refused() {
    let f = Fixture::new(4);
    let above = f.root.join("above");
    fs::create_dir(&above).unwrap();
    fs::rename(&f.vault.root, above.join("vault")).unwrap();
    let vault = Vault::new(above.join("vault"), f.vault.index_path.clone());
    let link = above.clone();
    probe::before("sample-2", move || {
        put_link(&link, &link.with_extension("away"));
    });
    let error = vault.records().unwrap_err();
    assert_eq!(error.code, "SYMLINK_PATH");
    assert!(error.message.ends_with(above.to_str().unwrap()), "{error}");
}

#[test]
fn a_link_that_comes_and_goes_during_a_pass_is_never_read_through() {
    for name in ["skills", "meta"] {
        let f = Fixture::new(4);
        let expected = outcome(f.vault.read_all_by_path());
        let (path, target) = (f.vault.root.join(name), outside(&f).join(name));
        probe::before("sample-1", move || {
            put_link(&path, &target);
            probe::before("sample-3", move || {
                fs::remove_file(&path).unwrap();
                fs::rename(path.with_extension("away"), &path).unwrap();
            });
        });
        let read = pass::read_all(&f.vault).expect("the folders first opened are back");
        assert_eq!(outcome(Ok(read)), expected, "{name}");
    }
}

#[test]
fn a_folder_replaced_during_a_pass_is_not_mixed_with_the_new_one() {
    let f = Fixture::new(4);
    let (skills, other) = (f.vault.root.join("skills"), outside(&f).join("skills"));
    probe::before("sample-2", move || {
        fs::rename(&skills, skills.with_extension("away")).unwrap();
        fs::rename(other, skills).unwrap();
    });
    let records = f.vault.records().unwrap();
    assert!(records.iter().all(|record| record.description == "OUTSIDE"));
}

#[test]
fn a_skill_costs_three_opens_however_deep_the_vault_is() {
    let calls = |skills: usize, query: &str| {
        let f = Fixture::new(skills);
        let filter = CatalogFilter {
            query: query.into(),
            ..Default::default()
        };
        probe::calls(|| catalog::list(&f.vault, &filter).unwrap()).1
    };
    for query in ["", "example"] {
        // Its folder, SKILL.md and its metadata; no walk from `/`.
        assert_eq!(calls(9, query) - calls(4, query), 5 * 3, "{query:?}");
    }
}
