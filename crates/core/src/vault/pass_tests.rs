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
        ("a whole skill with an unsafe name", false, |v| {
            fs::create_dir(v.join("skills/Sample_1")).unwrap();
            fs::copy(
                v.join("skills/sample-1/SKILL.md"),
                v.join("skills/Sample_1/SKILL.md"),
            )
            .unwrap();
            let meta = fs::read_to_string(v.join("meta/sample-1.toml")).unwrap();
            let renamed = meta.replace("id = \"sample-1\"", "id = \"Sample_1\"");
            assert_ne!(meta, renamed);
            fs::write(v.join("meta/Sample_1.toml"), renamed).unwrap();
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
fn a_skill_costs_three_opens_and_two_looks_however_deep_the_vault_is() {
    let calls = |skills: usize, query: &str| {
        let f = Fixture::new(skills);
        let filter = CatalogFilter {
            query: query.into(),
            ..Default::default()
        };
        probe::calls(|| catalog::list(&f.vault, &filter).unwrap()).1
    };
    for query in ["", "example"] {
        // Its folder is opened, SKILL.md and its metadata are looked at and
        // opened; no walk from `/`.
        assert_eq!(calls(9, query) - calls(4, query), 5 * 5, "{query:?}");
    }
}

/// Only what a pass reads, copied from a fixture: cheap enough for one vault
/// per case.
struct Tree {
    base: PathBuf,
    vault: Vault,
}

impl Tree {
    fn new(f: &Fixture, name: &str) -> Self {
        let base = f.root.join(name);
        let root = base.join("vault");
        for (side, text) in [("vault", "inside"), ("outside", "OUTSIDE")] {
            let side = base.join(side);
            fs::create_dir_all(side.join("meta")).unwrap();
            fs::copy(f.vault.root.join("box.toml"), side.join("box.toml")).unwrap();
            for id in ["sample-0", "sample-1", "sample-2"] {
                let skill = side.join("skills").join(id);
                fs::create_dir_all(&skill).unwrap();
                fs::write(
                    skill.join("SKILL.md"),
                    format!("---\nname: {id}\ndescription: {text}\n---\n"),
                )
                .unwrap();
                let meta = format!("meta/{id}.toml");
                fs::copy(f.vault.root.join(&meta), side.join(meta)).unwrap();
            }
        }
        let vault = Vault::new(root, base.join("index.db"));
        Self { base, vault }
    }

    /// `name` in the vault, `.` being the vault itself.
    fn path(&self, name: &str) -> PathBuf {
        if name == "." {
            self.vault.root.clone()
        } else {
            self.vault.root.join(name)
        }
    }
}

const PLACES: [&str; 6] = [
    ".",
    "skills",
    "meta",
    "skills/sample-1",
    "skills/sample-1/SKILL.md",
    "meta/sample-1.toml",
];

#[test]
fn a_link_put_at_any_call_of_a_pass_is_never_read_through() {
    let f = Fixture::new(3);
    let whole = Tree::new(&f, "whole");
    let (expected, total) = probe::calls(|| pass::read_all(&whole.vault).unwrap());
    let expected = outcome(Ok(expected));
    let mut answered = 0;
    for place in PLACES {
        for call in 0..total {
            // It stays, or it is gone again before one of the next calls.
            for gone_after in [None, Some(1), Some(2), Some(4)] {
                let tree = Tree::new(&f, "tree");
                let (path, target) = (tree.path(place), tree.base.join("outside").join(place));
                // Beside the vault: a new name inside it would be refused too.
                let away = tree.base.join("away");
                let (link, parked) = (path.clone(), away.clone());
                probe::before_call(call, move || {
                    fs::rename(&link, parked).unwrap();
                    symlink(target, link).unwrap();
                });
                if let Some(calls) = gone_after {
                    let path = path.clone();
                    probe::before_call(call + calls, move || {
                        fs::remove_file(&path).unwrap();
                        fs::rename(away, &path).unwrap();
                    });
                }
                let case = format!("{place} at call {call}, gone after {gone_after:?}");
                if let Some(skills) = pass::read_all(&tree.vault) {
                    assert_eq!(outcome(Ok(skills)), expected, "{case}");
                    answered += 1;
                }
                probe::no_more_swaps();
                if gone_after.is_none() {
                    // The command refuses it from then on.
                    let error = tree.vault.read_all().unwrap_err();
                    assert_eq!(error.code, "SYMLINK_PATH", "{case}");
                }
                fs::remove_dir_all(&tree.base).unwrap();
            }
        }
    }
    // Both outcomes were met, so the swaps did land inside the pass.
    assert!(answered > 0 && answered < PLACES.len() * total * 4);
}

/// Small, seeded and the same on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit as u64).unwrap()
    }
}

/// One hostile change at `path`; a change the earlier ones made impossible is
/// left out.
fn damage(random: &mut Random, tree: &Tree, name: &str) -> String {
    let path = tree.path(name);
    // Beside the vault, so that its name is not what is refused.
    let away = tree.base.join(format!("away-{}", random.below(1 << 30)));
    let modes = [0, 0o111, 0o311, 0o444, 0o600];
    let what = random.below(12);
    let _ = match what {
        0 => fs::rename(&path, &away),
        1 => fs::rename(&path, &away)
            .and_then(|()| symlink(tree.base.join("outside").join(name), &path)),
        2 => fs::rename(&path, &away).and_then(|()| symlink(&away, &path)),
        3 => fs::rename(&path, &away).and_then(|()| symlink(&path, &path)),
        4 => fs::rename(&path, &away).and_then(|()| symlink("nowhere", &path)),
        5 => fs::rename(&path, &away).and_then(|()| fs::create_dir(&path)),
        6 => fs::rename(&path, &away).and_then(|()| fs::write(&path, "text")),
        7 => fs::rename(&path, &away).and_then(|()| {
            Command::new("/usr/bin/mkfifo")
                .arg(&path)
                .status()
                .map(drop)
        }),
        8 => fs::set_permissions(
            &path,
            fs::Permissions::from_mode(modes[random.below(modes.len())]),
        ),
        // A second name for the same node, which the path checks accept.
        9 => fs::hard_link(&path, &away).and_then(|()| {
            fs::remove_file(&path)?;
            fs::hard_link(&away, &path)
        }),
        10 => fs::write(path.join("sample-9"), "text"),
        // Not into a pipe put here before: that would wait for a reader.
        _ if path.is_file() => fs::write(
            &path,
            [b"id = ".as_slice(), b"---\n", b"\xff"][random.below(3)],
        ),
        _ => Ok(()),
    };
    format!("{name}: {what}")
}

#[test]
fn a_hostile_layout_is_judged_as_by_the_path_checks() {
    let f = Fixture::new(3);
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let (mut read, mut refused) = (0, 0);
    for round in 0..600 {
        let tree = Tree::new(&f, "tree");
        let case = (0..1 + random.below(3))
            .map(|_| {
                let place = PLACES[random.below(PLACES.len())];
                damage(&mut random, &tree, place)
            })
            .collect::<Vec<_>>();
        let by_path = outcome(
            tree.vault
                .config()
                .and_then(|_| tree.vault.read_all_by_path()),
        );
        if let Some(skills) = pass::read_all(&tree.vault) {
            assert_eq!(outcome(Ok(skills)), by_path, "round {round}: {case:?}");
        }
        assert_eq!(
            outcome(tree.vault.read_all()),
            by_path,
            "round {round}: {case:?}"
        );
        if by_path.is_ok() {
            read += 1;
        } else {
            refused += 1;
        }
        make_removable(&tree.base);
        fs::remove_dir_all(&tree.base).unwrap();
    }
    assert!(read > 30 && refused > 300, "{read} read, {refused} refused");
}

/// Owner access for every real folder below `path`, from the top down.
fn make_removable(path: &Path) {
    set_mode(path, 0o700);
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            make_removable(&entry.path());
        }
    }
}

#[test]
fn a_pipe_in_place_of_a_file_is_not_opened() {
    for (name, last) in [
        ("skills/sample-1/SKILL.md", "sample-1.toml"),
        ("meta/sample-1.toml", "sample-1"),
    ] {
        let f = Fixture::new(3);
        let tree = Tree::new(&f, "tree");
        let pipe = tree.path(name);
        fs::remove_file(&pipe).unwrap();
        let made = Command::new("/usr/bin/mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let (read, opened) = probe::opened(|| pass::read_all(&tree.vault));
        assert!(read.is_none(), "{name}");
        // The pass stops at the look, so the pipe is not among the opens.
        assert_eq!(opened.last().unwrap(), last, "{name}: {opened:?}");
        assert_eq!(tree.vault.read_all().unwrap_err().code, "INVALID_VAULT");
    }
}
