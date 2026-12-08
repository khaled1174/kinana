//! 0.9 «تراجع عن التحسين» (SPEC «التراجع», س3 (أ) with the owner's
//! addition). No model is called anywhere here.
mod support;

use kinana_core::{
    ImportOptions, build, edit, gitlog, import,
    improvement::apply::{self, ImprovementStatus, RoundInput},
    improvement::{Edit, revert},
    vault::Vault,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const ID: &str = "drafts";
const BODY: &str = "# Drafts\n\nWrite a draft.\nRun the tests.\nKeep it short.\n";

struct Fixture {
    root: PathBuf,
    vault: Vault,
}

impl Fixture {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {ID}\ndescription: Write drafts.\n---\n{BODY}"),
        )
        .unwrap();
        import::add(
            &vault,
            source.to_str().unwrap(),
            &root.join("scratch"),
            &ImportOptions::default(),
        )
        .unwrap();
        build::build(&vault, &[], false).unwrap();
        Self { root, vault }
    }

    fn approve(&self, edits: &[(&str, &str)], description: Option<&str>) -> String {
        let input = RoundInput {
            edits: edits
                .iter()
                .map(|(old, new)| Edit {
                    old: (*old).into(),
                    new: (*new).into(),
                })
                .collect(),
            description: description.map(Into::into),
            evidence: vec!["rule:CL-2".into()],
        };
        let expected = apply::expected(&self.vault, ID).unwrap();
        apply::commit_round(&self.vault, ID, &input, &expected)
            .unwrap()
            .commit
            .unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        git(&self.vault.root, args)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// Every file and directory under `root`, `.git` left out.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            let key = path.strip_prefix(root).unwrap().to_path_buf();
            if fs::symlink_metadata(&path).unwrap().is_dir() {
                out.insert(key, b"directory".to_vec());
                walk(root, &path, out);
            } else {
                out.insert(key, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn f3_revert_restores_the_metadata_before_the_approval_in_one_commit() {
    let f = Fixture::new();
    assert_eq!(
        revert::revert_preview(&f.vault, ID).unwrap_err().code,
        revert::NOT_FOUND
    );
    let original = tree(&f.vault.root);
    let first = f.approve(&[("Write a draft.", "Write a first draft.")], None);
    let after_first = tree(&f.vault.root);
    let second = f.approve(
        &[("Run the tests.", "Run all the tests.")],
        Some("Write good drafts."),
    );
    let after_second = tree(&f.vault.root);

    // The preview names the latest approval and what the revert writes.
    let preview = revert::revert_preview(&f.vault, ID).unwrap();
    assert_eq!(preview.apply_commit.commit, second);
    assert_eq!(
        preview.apply_commit.subject,
        format!("Apply improvement for {ID}")
    );
    assert_eq!(preview.reason_code, None);
    assert!(preview.changed.is_empty());
    assert!(preview.built_now.contains("Run all the tests."));
    assert!(!preview.built_after.contains("Run all the tests."));
    assert!(preview.built_after.contains("Write a first draft."));
    assert_eq!(
        preview.meta_after.as_bytes(),
        &after_first[&PathBuf::from(format!("meta/{ID}.toml"))][..]
    );
    let token = preview.preview_token.unwrap();
    // Reading wrote nothing.
    assert_eq!(tree(&f.vault.root), after_second);

    // A wrong token, or any commit since the preview, writes nothing.
    let head = gitlog::head(&f.vault.root).unwrap();
    assert_eq!(
        revert::revert(&f.vault, ID, "ir1.00").unwrap_err().code,
        "IMPROVEMENT_PREVIEW_CHANGED"
    );
    f.git(&["commit", "-q", "--allow-empty", "-m", "Unrelated"]);
    assert_eq!(
        revert::revert(&f.vault, ID, &token).unwrap_err().code,
        "IMPROVEMENT_PREVIEW_CHANGED"
    );
    assert_eq!(tree(&f.vault.root), after_second);
    assert_ne!(gitlog::head(&f.vault.root).unwrap(), head);

    // One new commit; meta and dist as they were before the approval.
    let token = revert::revert_preview(&f.vault, ID)
        .unwrap()
        .preview_token
        .unwrap();
    let count = f.git(&["rev-list", "--count", "HEAD"]);
    let report = revert::revert(&f.vault, ID, &token).unwrap();
    assert!(report.committed);
    assert_eq!(report.reverted_commit, second);
    assert_eq!(
        f.git(&["rev-list", "--count", "HEAD"])
            .trim()
            .parse::<usize>()
            .unwrap(),
        count.trim().parse::<usize>().unwrap() + 1
    );
    assert_eq!(
        f.git(&["log", "-1", "--format=%s"]).trim(),
        format!("Revert improvement for {ID}")
    );
    assert_eq!(
        f.git(&["show", "--name-only", "--format=", "HEAD"]).trim(),
        format!("meta/{ID}.toml")
    );
    assert_eq!(tree(&f.vault.root), after_first);

    // undo reverts the revert.
    f.vault.undo(false).unwrap();
    assert_eq!(tree(&f.vault.root), after_second);
    f.vault.undo(false).unwrap();
    assert_eq!(tree(&f.vault.root), after_first);

    // The approval before it is next, then none is left.
    let preview = revert::revert_preview(&f.vault, ID).unwrap();
    assert_eq!(preview.apply_commit.commit, first);
    revert::revert(&f.vault, ID, &preview.preview_token.unwrap()).unwrap();
    assert_eq!(tree(&f.vault.root), original);
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::None
    );
    assert_eq!(
        revert::revert_preview(&f.vault, ID).unwrap_err().code,
        revert::NOT_FOUND
    );
}

#[test]
fn f4_revert_refuses_and_names_what_changed() {
    let f = Fixture::new();
    let applied = f.approve(&[("Run the tests.", "Run all the tests.")], None);
    let refused = |f: &Fixture| {
        let preview = revert::revert_preview(&f.vault, ID).unwrap();
        assert_eq!(preview.apply_commit.commit, applied);
        assert_eq!(preview.reason_code.as_deref(), Some(revert::CHANGED_SINCE));
        assert_eq!(preview.preview_token, None);
        let before = tree(&f.vault.root);
        let head = gitlog::head(&f.vault.root).unwrap();
        let error = revert::revert(&f.vault, ID, "ir1.00").unwrap_err();
        assert_eq!(error.code, revert::CHANGED_SINCE);
        assert_eq!(tree(&f.vault.root), before);
        assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
        (preview, error)
    };

    // The metadata changed after the approval: named, with its commit.
    edit::set_pinned(&f.vault, ID, true, false).unwrap();
    let pinned = gitlog::head(&f.vault.root).unwrap();
    let (preview, error) = refused(&f);
    assert_eq!(preview.changed.len(), 1, "{:?}", preview.changed);
    assert_eq!(preview.changed[0].path, format!("meta/{ID}.toml"));
    let commits = &preview.changed[0].commits;
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].commit, pinned);
    assert_eq!(commits[0].subject, format!("Set favorite for {ID}: true"));
    assert!(!commits[0].time.is_empty());
    assert!(
        error.message.contains(&format!("meta/{ID}.toml")),
        "{error}"
    );
    assert!(
        error.message.contains("Set favorite for drafts: true"),
        "{error}"
    );

    // Changed back: the bytes are the approval's again, so it is allowed,
    // whatever commits came between.
    edit::set_pinned(&f.vault, ID, false, false).unwrap();
    let preview = revert::revert_preview(&f.vault, ID).unwrap();
    assert!(preview.changed.is_empty(), "{:?}", preview.changed);
    assert!(preview.preview_token.is_some());

    // dist edited by hand: named, without commits.
    let dist = f.vault.root.join("dist").join(ID).join("SKILL.md");
    let built = fs::read(&dist).unwrap();
    fs::write(&dist, b"edited by hand\n").unwrap();
    let (preview, error) = refused(&f);
    assert_eq!(
        preview.changed,
        vec![revert::ChangedFile {
            path: format!("dist/{ID}/"),
            commits: vec![],
        }]
    );
    assert!(error.message.contains(&format!("dist/{ID}/")), "{error}");
    fs::write(&dist, &built).unwrap();

    // A file of the skill changed and committed after the approval.
    let reference = f.vault.root.join("skills").join(ID).join("NOTES.md");
    fs::write(&reference, "A note.\n").unwrap();
    f.git(&["add", "--all"]);
    f.git(&["commit", "-qm", "Add a note by hand"]);
    let noted = gitlog::head(&f.vault.root).unwrap();
    let (preview, error) = refused(&f);
    let paths = preview
        .changed
        .iter()
        .map(|file| file.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(paths, vec![format!("skills/{ID}/NOTES.md")], "{preview:?}");
    assert_eq!(preview.changed[0].commits[0].commit, noted);
    assert!(error.message.contains("Add a note by hand"), "{error}");
}

/// Owner, 2026-12-08 (decision أ, item 3, revert): a revert that would make
/// a linked skill risky again (round 1 adds a recursive forced delete,
/// round 2 removes it, a project links the clean skill) is not offered: the
/// preview has no token and says RISKY_STAGE_EXPOSED with the project, and
/// the revert refuses it. The security rule is unchanged.
#[test]
fn f5_a_revert_that_makes_a_linked_skill_risky_is_refused_at_the_preview() {
    use kinana_core::projects::{self, Control, Request};
    let f = Fixture::new();
    let risky = "Run the tests.\nFirst clear the old results with rm -rf cache before the tests.";
    f.approve(&[("Run the tests.", risky)], None);
    f.approve(&[(risky, "Run the tests.")], None);
    let project = f.root.join("project-link");
    fs::create_dir(&project).unwrap();
    let request = Request::Use {
        project: project.clone(),
        selections: vec![ID.into()],
        agent: "claude".into(),
        mode: "link".into(),
        include_secondary: vec![],
    };
    let preview = projects::preview(&f.vault, &f.root, &request).unwrap();
    projects::apply(
        &f.vault,
        &f.root,
        &request,
        &preview.token,
        &Control::default(),
    )
    .unwrap();
    let preview = revert::revert_preview(&f.vault, ID).unwrap();
    assert_eq!(preview.reason_code.as_deref(), Some("RISKY_STAGE_EXPOSED"));
    assert!(preview.preview_token.is_none());
    assert!(preview.changed.is_empty(), "{:?}", preview.changed);
    assert_eq!(
        preview.linked_projects,
        vec![project.canonicalize().unwrap()]
    );
    let head = f.git(&["rev-parse", "HEAD"]);
    let error = revert::revert(&f.vault, ID, "ir1.anything").unwrap_err();
    assert_eq!(error.code, "RISKY_STAGE_EXPOSED", "{error}");
    assert!(error.message.contains("project-link"), "{error}");
    assert_eq!(f.git(&["rev-parse", "HEAD"]), head);
}
