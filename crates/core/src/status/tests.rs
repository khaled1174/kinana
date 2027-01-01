use super::*;
use crate::{ActivateOptions, ImportOptions, ProjectLock, activate, catalog, import, projects};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::{PermissionsExt, symlink},
    sync::atomic::{AtomicU64, Ordering},
};

/// Skills whose generated copy is damaged after every project activated them.
const DAMAGED: &[&str] = &[
    "bad-yaml",
    "gone",
    "inner-link",
    "inner-locked",
    "linked-folder",
    "locked-manifest",
    "manifest-folder",
    "manifest-link",
    "mode-changed",
    "no-manifest",
    "text-changed",
];
/// Skills whose target is damaged in one project only.
const TARGETS: &[&str] = &[
    "good",
    "older-lock",
    "target-edited",
    "target-gone",
    "target-relinked",
    "target-special",
];

struct Fixture {
    root: PathBuf,
    vault: Vault,
}

impl Fixture {
    fn new(ids: &[&str]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-status-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
        vault.init(false).unwrap();
        let sources = ids
            .iter()
            .map(|id| {
                let source = root.join("source").join(id);
                fs::create_dir_all(source.join("notes")).unwrap();
                fs::write(
                    source.join("SKILL.md"),
                    format!("---\nname: {id}\ndescription: Read {id}.\n---\nRead {id}.\n"),
                )
                .unwrap();
                fs::write(source.join("notes/data.txt"), format!("{id}\n")).unwrap();
                source
            })
            .collect::<Vec<_>>();
        import::import_scan(&vault, &sources, &ImportOptions::default()).unwrap();
        Self { root, vault }
    }

    fn project(&self, name: &str, ids: &[&str], agent: &str, mode: &str) -> PathBuf {
        let project = self.root.join(name);
        fs::create_dir(&project).unwrap();
        activate::activate(
            &self.vault,
            &ActivateOptions {
                project: project.clone(),
                home: self.root.clone(),
                selections: ids.iter().map(|id| (*id).into()).collect(),
                agent: agent.into(),
                mode: mode.into(),
                include_secondary: vec![],
                dry_run: false,
                accept_network: false,
            },
        )
        .unwrap();
        project
    }

    fn dist(&self, id: &str) -> PathBuf {
        self.vault.root.join("dist").join(id)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Unreadable files do not stop their removal; their folders can.
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn edit_lock(project: &Path, edit: impl FnOnce(&mut ProjectLock)) {
    let mut lock = lockfile::read(project).unwrap().unwrap();
    edit(&mut lock);
    fs::write(
        project.join(lockfile::NAME),
        toml::to_string(&lock).unwrap(),
    )
    .unwrap();
}

fn lock_away(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
}

/// How one activation was inspected before generated skills were shared: every
/// read is made again for every activation.
fn reference_inspect(vault: &Vault, project: &Path, skill: &LockedSkill) -> ActivationStatus {
    let target = lockfile::target_path(project, skill).unwrap();
    let (state, reason_code, message) = (|| {
        let snapshot = match Snapshot::read(&target) {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                return (
                    "broken",
                    "ACTIVATION_TARGET_MISSING",
                    "Activation target is missing",
                );
            }
            Err(_) => {
                return (
                    "modified",
                    "ACTIVATION_TARGET_UNSAFE",
                    "Target is unsafe or contains unsupported files; preserved without following links",
                );
            }
        };
        if skill
            .ownership
            .as_ref()
            .is_some_and(|identity| *identity != snapshot.ownership())
        {
            return (
                "modified",
                "ACTIVATION_TARGET_MODIFIED",
                "Target identity, permissions or contents changed",
            );
        }
        let generated = source(vault, skill);
        if skill.mode == "link" && snapshot.link() != Some(generated.as_path()) {
            return (
                "modified",
                "ACTIVATION_LINK_REPLACED",
                "Link no longer points to the recorded generated skill",
            );
        }
        if skill.mode == "copy" && snapshot.digest() != Some(skill.content_hash.as_str()) {
            return (
                "modified",
                "ACTIVATION_COPY_MODIFIED",
                "Copy differs from its recorded activation hash",
            );
        }
        let valid = index::validate_path(&generated.join("SKILL.md")).is_ok_and(|path| {
            fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file())
                && crate::frontmatter::read_skill(&path).is_ok()
        });
        if !valid {
            return (
                "broken",
                "ACTIVATION_MANIFEST_INVALID",
                "Generated skill has a missing, invalid or unsafe SKILL.md",
            );
        }
        match hash::hash_directory(&generated) {
            Ok(digest)
                if digest == skill.content_hash
                    && skill.generation_hash.as_ref().is_none_or(|generation| {
                        crate::build::source_payload(&generated)
                            .is_ok_and(|payload| payload.generation_hash() == *generation)
                    }) =>
            {
                if skill.ownership.is_some() {
                    (
                        "current",
                        "ACTIVATION_CURRENT",
                        "Target and generated skill match the lock",
                    )
                } else {
                    (
                        "current",
                        "ACTIVATION_LEGACY_UNOWNED",
                        "Content matches; legacy lock has no identity proof for deletion",
                    )
                }
            }
            Ok(_) => (
                "stale",
                "ACTIVATION_SOURCE_STALE",
                "Generated skill changed since activation",
            ),
            Err(_) => (
                "broken",
                "ACTIVATION_SOURCE_MISSING",
                "Generated skill is missing or unsafe",
            ),
        }
    })();
    ActivationStatus {
        id: skill.id.clone(),
        agent: skill.agent.clone(),
        target,
        state: state.into(),
        message: message.into(),
        reason_code: reason_code.into(),
    }
}

fn json(value: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

/// How often this thread read each directory in full while `run` ran.
fn reads<T>(run: impl FnOnce() -> T) -> (T, BTreeMap<PathBuf, usize>) {
    hash::DIRECTORY_READS.with(|reads| reads.borrow_mut().clear());
    let value = run();
    let mut counts = BTreeMap::new();
    for path in hash::DIRECTORY_READS.with(std::cell::RefCell::take) {
        *counts.entry(path).or_default() += 1;
    }
    (value, counts)
}

/// Every activation state and every project state in one registry, in an order
/// where a skill one project calls current is stale, legacy or damaged in
/// another. Returns the projects whose lock is valid.
fn every_state(f: &Fixture) -> Vec<PathBuf> {
    let ids = [DAMAGED, TARGETS].concat();
    let links = f.project("a-links", &ids, "claude", "link");
    let copies = f.project("b-copies", &ids, "claude", "copy");
    let shared = f.project("c-shared", &ids, "all", "link");
    let legacy_links = f.project("d-legacy-links", &ids, "codex", "link");
    let legacy_copies = f.project("e-legacy-copies", &ids, "codex", "copy");
    let manual = f.project("f-manual", &ids, "claude", "link");
    let untouched = f.project("g-untouched", &ids, "claude", "link");

    for project in [&legacy_links, &legacy_copies] {
        edit_lock(project, |lock| {
            for skill in &mut lock.active {
                skill.ownership = None;
                skill.generation_hash = None;
            }
        });
    }
    // Manual activations read dist/.manual, never the automatic skill.
    edit_lock(&manual, |lock| {
        for skill in &mut lock.active {
            skill.invocation = "manual".into();
            skill.ownership = None;
            let generated = source(&f.vault, skill);
            let target = lockfile::target_path(&manual, skill).unwrap();
            fs::remove_file(&target).unwrap();
            symlink(&generated, target).unwrap();
            if skill.id != "gone" {
                fs::create_dir_all(generated.join("notes")).unwrap();
                for file in ["SKILL.md", "notes/data.txt"] {
                    let _ = fs::remove_file(generated.join(file));
                    fs::copy(f.dist(&skill.id).join(file), generated.join(file)).unwrap();
                }
            }
        }
    });
    // One project recorded an earlier build of a skill the others call current.
    edit_lock(&links, |lock| {
        let skill = lock
            .active
            .iter_mut()
            .find(|skill| skill.id == "older-lock");
        skill.unwrap().content_hash = format!("blake3:{}", "0".repeat(64));
    });
    edit_lock(&shared, |lock| {
        for skill in &mut lock.active {
            if skill.id == "older-lock" {
                skill.generation_hash = Some(format!("blake3:{}", "0".repeat(64)));
            }
        }
    });
    for (project, prefix) in [
        (&links, ".claude/skills"),
        (&copies, ".claude/skills"),
        (&legacy_links, ".agents/skills"),
        (&legacy_copies, ".agents/skills"),
    ] {
        let target = |id: &str| project.join(prefix).join(id);
        let remove = |path: &Path| {
            if fs::symlink_metadata(path).unwrap().is_dir() {
                fs::remove_dir_all(path).unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }
        };
        remove(&target("target-gone"));
        remove(&target("target-relinked"));
        symlink(f.dist("good"), target("target-relinked")).unwrap();
        remove(&target("target-special"));
        fs::create_dir(target("target-special")).unwrap();
        symlink("nowhere", target("target-special").join("link")).unwrap();
        if target("target-edited").is_symlink() {
            remove(&target("target-edited"));
            fs::write(target("target-edited"), "a file\n").unwrap();
        } else {
            fs::write(target("target-edited").join("notes/data.txt"), "edited\n").unwrap();
        }
    }

    let manifest = |id: &str| f.dist(id).join("SKILL.md");
    let outside = f.root.join("outside");
    fs::write(manifest("bad-yaml"), "no frontmatter\n").unwrap();
    fs::remove_dir_all(f.dist("gone")).unwrap();
    symlink("data.txt", f.dist("inner-link").join("notes/link")).unwrap();
    lock_away(&f.dist("inner-locked").join("notes/data.txt"));
    fs::rename(f.dist("linked-folder"), &outside).unwrap();
    symlink(&outside, f.dist("linked-folder")).unwrap();
    lock_away(&manifest("locked-manifest"));
    fs::remove_file(manifest("manifest-folder")).unwrap();
    fs::create_dir(manifest("manifest-folder")).unwrap();
    fs::remove_file(manifest("manifest-link")).unwrap();
    symlink(outside.join("SKILL.md"), manifest("manifest-link")).unwrap();
    fs::set_permissions(
        f.dist("mode-changed").join("notes/data.txt"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    fs::remove_file(manifest("no-manifest")).unwrap();
    fs::write(f.dist("text-changed").join("notes/data.txt"), "new\n").unwrap();

    // Registered projects that cannot be inspected, or have nothing to inspect.
    let one = |name: &str| f.project(name, &["good"], "claude", "link");
    fs::remove_dir_all(one("p-missing")).unwrap();
    let file = one("q-file");
    fs::remove_dir_all(&file).unwrap();
    fs::write(&file, "a file\n").unwrap();
    let moved = one("r-link");
    fs::rename(&moved, f.root.join("moved")).unwrap();
    symlink(f.root.join("moved"), &moved).unwrap();
    fs::remove_file(one("s-no-lock").join(lockfile::NAME)).unwrap();
    edit_lock(&one("t-foreign"), |lock| lock.vault = f.root.join("other"));
    fs::write(one("u-broken-lock").join(lockfile::NAME), "vault = 1\n").unwrap();
    let parent = one("v-linked-parent");
    fs::rename(parent.join(".claude"), f.root.join("claude")).unwrap();
    symlink(f.root.join("claude"), parent.join(".claude")).unwrap();

    vec![
        links,
        copies,
        shared,
        legacy_links,
        legacy_copies,
        manual,
        untouched,
    ]
}

#[test]
fn sharing_generated_skills_changes_no_activation_in_any_state() {
    let ids = [DAMAGED, TARGETS].concat();
    let f = Fixture::new(&ids);
    let valid = every_state(&f);
    let report = status(&f.vault, None).unwrap();
    assert_eq!(report.projects.len(), valid.len() + 7);

    let mut reasons = BTreeSet::new();
    let mut per_skill = BTreeMap::<String, BTreeSet<String>>::new();
    for project in &report.projects {
        // Alone, a project shares nothing with the others.
        let alone = status(&f.vault, Some(&project.project)).unwrap();
        assert_eq!(json(project), json(&alone.projects[0]));
        if !valid.contains(&project.project) {
            assert!(project.items.is_empty());
            continue;
        }
        assert_eq!(project.state, "ok");
        let lock = lockfile::read(&project.project).unwrap().unwrap();
        let expected = lock
            .active
            .iter()
            .map(|skill| reference_inspect(&f.vault, &project.project, skill))
            .collect::<Vec<_>>();
        assert_eq!(json(&project.items), json(&expected));
        for item in &project.items {
            reasons.insert(item.reason_code.clone());
            per_skill
                .entry(item.id.clone())
                .or_default()
                .insert(item.reason_code.clone());
        }
    }
    assert_eq!(
        reasons.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "ACTIVATION_COPY_MODIFIED",
            "ACTIVATION_CURRENT",
            "ACTIVATION_LEGACY_UNOWNED",
            "ACTIVATION_LINK_REPLACED",
            "ACTIVATION_MANIFEST_INVALID",
            "ACTIVATION_SOURCE_MISSING",
            "ACTIVATION_SOURCE_STALE",
            "ACTIVATION_TARGET_MISSING",
            "ACTIVATION_TARGET_MODIFIED",
            "ACTIVATION_TARGET_UNSAFE",
        ],
        "the fixture must reach every state"
    );
    // The same read gives different answers to different lock entries.
    for reason in ["ACTIVATION_CURRENT", "ACTIVATION_SOURCE_STALE"] {
        assert!(per_skill["older-lock"].contains(reason), "{per_skill:?}");
    }
    let states = report
        .projects
        .iter()
        .map(|project| project.state.as_str())
        .collect::<BTreeSet<_>>();
    for state in [
        "ok",
        "no_lock",
        "INVALID_PROJECT",
        "FOREIGN_PROJECT_LOCK",
        "IO_ERROR",
    ] {
        assert!(states.contains(state), "{states:?}");
    }

    // The desktop list reports the same observations.
    let listed = projects::list(&f.vault, &[]).unwrap();
    assert_eq!(listed.len(), report.projects.len());
    for (listed, observed) in listed.iter().zip(&report.projects) {
        assert_eq!(listed.path, observed.project);
        assert_eq!(listed.state, observed.state);
        let summary = |id: &str, agent: &str, target: &Path, reason: &str, message: &str| {
            [id, agent, target.to_str().unwrap(), reason, message].map(str::to_owned)
        };
        assert_eq!(
            listed
                .activations
                .iter()
                .map(|a| summary(&a.id, &a.agent, &a.target, &a.reason_code, &a.message))
                .collect::<Vec<_>>(),
            observed
                .items
                .iter()
                .map(|a| summary(&a.id, &a.agent, &a.target, &a.reason_code, &a.message))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn skill_details_name_the_projects_the_full_inspection_would_name() {
    let ids = [DAMAGED, TARGETS].concat();
    let f = Fixture::new(&ids);
    every_state(&f);
    let only = f.project("w-one-skill", &["good"], "claude", "copy");
    let report = status(&f.vault, None).unwrap();
    let mut warnings = Vec::new();
    for project in &report.projects {
        if !matches!(project.state.as_str(), "ok" | "no_lock") {
            for warning in &project.warnings {
                warnings.push(format!("{}: {warning}", project.project.display()));
            }
        }
    }
    assert_eq!(warnings.len(), 6);
    for id in &ids {
        let expected = report
            .projects
            .iter()
            .filter(|project| project.items.iter().any(|item| item.id == *id))
            .map(|project| project.project.clone())
            .collect::<Vec<_>>();
        assert_eq!(expected.contains(&only), *id == "good");
        let (detail, reads) = reads(|| catalog::detail(&f.vault, id).unwrap());
        assert_eq!(detail.projects, expected, "{id}");
        assert_eq!(detail.warnings, warnings, "{id}");
        assert!(reads.is_empty(), "membership reads no skill: {reads:?}");
    }
}

#[test]
fn one_report_reads_each_generated_skill_once_and_every_copy() {
    let ids = ["alpha", "beta", "gamma"];
    let f = Fixture::new(&ids);
    let mut copies = Vec::new();
    for number in 0..4 {
        f.project(&format!("link-{number}"), &ids, "claude", "link");
        copies.push(f.project(&format!("copy-{number}"), &ids, "claude", "copy"));
    }
    let mut expected = BTreeMap::new();
    for id in ids {
        // Once for the content and once for the permissions it was built with.
        expected.insert(f.dist(id), 2);
        for project in &copies {
            expected.insert(project.join(".claude/skills").join(id), 1);
        }
    }
    let (report, first) = reads(|| status(&f.vault, None).unwrap());
    assert!(
        report
            .projects
            .iter()
            .flat_map(|project| &project.items)
            .all(|item| item.state == "current")
    );
    assert_eq!(first, expected);
    assert_eq!(reads(|| projects::list(&f.vault, &[]).unwrap()).1, expected);

    // Nothing is kept for the next call: it reads again and sees the change.
    fs::write(f.dist("alpha").join("notes/data.txt"), "new\n").unwrap();
    let (report, _) = reads(|| status(&f.vault, None).unwrap());
    let stale = report
        .projects
        .iter()
        .flat_map(|project| &project.items)
        .filter(|item| item.state == "stale")
        .collect::<Vec<_>>();
    assert_eq!(stale.len(), 8);
    assert!(stale.iter().all(|item| item.id == "alpha"));

    // A single inspection, the form callers outside a report use, shares nothing.
    let lock = lockfile::read(&copies[0]).unwrap().unwrap();
    let skill = lock.active.iter().find(|skill| skill.id == "beta").unwrap();
    let ((), counts) = reads(|| {
        for _ in 0..3 {
            inspect(&f.vault, &copies[0], skill).unwrap();
        }
    });
    assert_eq!(counts[&f.dist("beta")], 6);
}
