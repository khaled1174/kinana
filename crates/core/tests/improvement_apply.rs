//! 0.9 «اقترح تحسينًا»: the approved rounds in dist (SPEC «0.9 — اقترح
//! تحسينًا», «وقت البناء»). No model is called anywhere here.
mod support;

use kinana_core::{
    ImportOptions, build, edit, gitlog, import,
    improvement::apply::{self, ImprovementStatus, NO_LONGER_APPLIES, RoundInput},
    improvement::{Edit, EditFailure, Improvement},
    projects::{self, Control, Request},
    review,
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

    fn meta_path(&self) -> PathBuf {
        self.vault.root.join("meta").join(format!("{ID}.toml"))
    }

    fn dist_skill(&self) -> String {
        fs::read_to_string(self.vault.root.join("dist").join(ID).join("SKILL.md")).unwrap()
    }

    fn source_skill(&self) -> String {
        fs::read_to_string(self.vault.root.join("skills").join(ID).join("SKILL.md")).unwrap()
    }

    /// Writes `[improvement]` (and the description, when given) into meta by
    /// hand and commits it, as a later version or a user might.
    fn store(&self, rounds: &[&[(&str, &str)]], description: Option<&str>) {
        let path = self.meta_path();
        let mut value: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let improvement = Improvement {
            rounds: rounds
                .iter()
                .map(|edits| kinana_core::improvement::Round {
                    approved_at: "2026-12-06T10:00:00Z".into(),
                    source_hash: "blake3:00".into(),
                    before: "blake3:00".into(),
                    after: "blake3:00".into(),
                    evidence: vec!["rule:CL-2".into()],
                    edits: edits
                        .iter()
                        .map(|(old, new)| kinana_core::improvement::Edit {
                            old: (*old).into(),
                            new: (*new).into(),
                        })
                        .collect(),
                })
                .collect(),
        };
        let table = value.as_table_mut().unwrap();
        table.insert(
            "improvement".into(),
            toml::Value::try_from(&improvement).unwrap(),
        );
        if let Some(text) = description {
            let description = table["description"].as_table_mut().unwrap();
            description.insert("improved".into(), toml::Value::String(text.into()));
            description.insert("active".into(), toml::Value::String("improved".into()));
            description.insert(
                "approved_at".into(),
                toml::Value::String("2026-12-06T09:00:00Z".into()),
            );
        }
        fs::write(&path, toml::to_string_pretty(&value).unwrap()).unwrap();
        git(
            &self.vault.root,
            &["commit", "-qam", "Store rounds by hand"],
        );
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

#[test]
fn i5_rounds_apply_in_order_or_none() {
    let f = Fixture::new();
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::None
    );
    // The second round applies to the result of the first, after the
    // approved description. (0.10 item 5: the rounds pass the allow list
    // again, so they write no new word with a mark, such as `brief.`.)
    f.store(
        &[
            &[("Write a draft.", "Write a first draft.")],
            &[
                ("first draft", "short first draft"),
                ("Keep it short.", "Keep it very short."),
            ],
        ],
        Some("Write short drafts."),
    );
    let report = build::build(&f.vault, &[], false).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(
        f.dist_skill(),
        "---\nname: drafts\ndescription: Write short drafts.\n---\n# Drafts\n\nWrite a short first draft.\nRun the tests.\nKeep it very short.\n"
    );
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::Applies
    );
    // skills/ is the source, untouched.
    assert_eq!(
        f.source_skill(),
        format!("---\nname: {ID}\ndescription: Write drafts.\n---\n{BODY}")
    );
}

#[test]
fn i6_no_longer_applies_builds_from_the_source() {
    let f = Fixture::new();
    // The first round applies; the second names a text that is not there.
    f.store(
        &[
            &[("Write a draft.", "Write a first draft.")],
            &[("Run the linter.", "Run the formatter.")],
        ],
        Some("Write short drafts."),
    );
    let report = build::build(&f.vault, &[], false).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    let warning = &report.warnings[0];
    assert!(warning.starts_with(NO_LONGER_APPLIES), "{warning}");
    assert!(warning.contains(ID), "{warning}");
    assert!(warning.contains("round 2, replacement 1"), "{warning}");
    assert!(warning.contains("no longer in SKILL.md"), "{warning}");
    // None of the rounds: the source and the active description only.
    assert_eq!(
        f.dist_skill(),
        format!("---\nname: {ID}\ndescription: Write short drafts.\n---\n{BODY}")
    );
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::NoLongerApplies {
            round: 1,
            index: 0,
            reason: EditFailure::NotFound,
            protected_reason: None,
        }
    );
    // The rounds stay saved.
    let stored = edit::read_metadata(&f.vault, ID).unwrap();
    assert_eq!(stored.improvement.unwrap().rounds.len(), 2);
    // A text that occurs twice fails as well, and the preview says so too.
    f.store(&[&[("t", "T")]], None);
    let preview = build::build(&f.vault, &[], true).unwrap();
    assert!(
        preview.warnings[0].contains("occurs more than once"),
        "{:?}",
        preview.warnings
    );
}

#[test]
fn a_damaged_improvement_table_is_a_clear_error_and_is_kept() {
    let f = Fixture::new();
    let path = f.meta_path();
    let damaged = format!(
        "{}\n[improvement]\nrounds = \"not a list\"\n",
        fs::read_to_string(&path).unwrap()
    );
    fs::write(&path, &damaged).unwrap();
    git(&f.vault.root, &["commit", "-qam", "Damage the table"]);
    for error in [
        edit::read_metadata(&f.vault, ID).unwrap_err(),
        apply::status(&f.vault, ID).unwrap_err(),
        build::build(&f.vault, &[], false).unwrap_err(),
        edit::set_pinned(&f.vault, ID, true, false).unwrap_err(),
    ] {
        assert_eq!(error.code, "INVALID_TOML", "{error}");
        // The message points at the damaged line.
        assert!(error.message.contains("rounds = \"not a list\""), "{error}");
    }
    // Nothing dropped it.
    assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
}

fn input(edits: &[(&str, &str)], description: Option<&str>) -> RoundInput {
    RoundInput {
        edits: edits
            .iter()
            .map(|(old, new)| Edit {
                old: (*old).into(),
                new: (*new).into(),
            })
            .collect(),
        description: description.map(Into::into),
        evidence: vec!["rule:CL-2".into(), "report:hr1.fixture".into()],
    }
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
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.file_type().is_symlink() {
                out.insert(
                    key,
                    fs::read_link(&path)
                        .unwrap()
                        .into_os_string()
                        .into_encoded_bytes(),
                );
            } else if metadata.is_dir() {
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

fn commits(root: &Path) -> usize {
    git(root, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn i4_preview_equals_written_bytes() {
    let f = Fixture::new();
    let request = input(
        &[("Run the tests.", "Run all the tests.")],
        Some("Write good drafts."),
    );
    let shown = apply::after_text(&f.vault, ID, &request).unwrap();
    let expected = apply::expected(&f.vault, ID).unwrap();
    let report = apply::commit_round(&f.vault, ID, &request, &expected).unwrap();
    assert!(report.committed);
    assert_eq!(f.dist_skill(), shown);
    assert_eq!(apply::built_skill(&f.vault, ID).unwrap(), shown);
    let round = report.round.unwrap();
    assert_eq!(
        round.after,
        format!("blake3:{}", blake3::hash(shown.as_bytes()).to_hex())
    );
    assert_eq!(
        round.source_hash,
        edit::read_metadata(&f.vault, ID).unwrap().content_hash
    );
    assert_eq!(round.evidence, request.evidence);
}

#[test]
fn a2_stale_preview_refused() {
    let f = Fixture::new();
    let request = input(&[("Run the tests.", "Run all the tests.")], None);
    let stale = |f: &Fixture, expected: &apply::Expected| {
        let head = gitlog::head(&f.vault.root).unwrap();
        let before = tree(&f.vault.root);
        let error = apply::commit_round(&f.vault, ID, &request, expected).unwrap_err();
        assert_eq!(error.code, "IMPROVEMENT_PREVIEW_CHANGED", "{error}");
        assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
        assert_eq!(tree(&f.vault.root), before);
    };
    // Metadata changed after the preview.
    let expected = apply::expected(&f.vault, ID).unwrap();
    edit::set_pinned(&f.vault, ID, true, false).unwrap();
    stale(&f, &expected);
    // SKILL.md changed on disk after the preview.
    let expected = apply::expected(&f.vault, ID).unwrap();
    let source = f.vault.root.join("skills").join(ID).join("SKILL.md");
    let original = fs::read(&source).unwrap();
    fs::write(&source, [original.as_slice(), b"More.\n"].concat()).unwrap();
    stale(&f, &expected);
    fs::write(&source, &original).unwrap();
    // The built SKILL.md changed: another round was approved since.
    let expected = apply::expected(&f.vault, ID).unwrap();
    let other = input(&[("Keep it short.", "Keep it brief and short.")], None);
    apply::commit_round(&f.vault, ID, &other, &expected).unwrap();
    stale(&f, &expected);
    // A made-up fingerprint.
    let mut expected = apply::expected(&f.vault, ID).unwrap();
    expected.built = "blake3:00".into();
    stale(&f, &expected);
}

#[test]
fn the_approval_checks_the_replacements_and_limits_again() {
    let f = Fixture::new();
    let refused = |request: RoundInput, code: &str| {
        let head = gitlog::head(&f.vault.root).unwrap();
        let before = tree(&f.vault.root);
        let expected = apply::expected(&f.vault, ID).unwrap();
        let error = apply::commit_round(&f.vault, ID, &request, &expected).unwrap_err();
        assert_eq!(error.code, code, "{error}");
        assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
        assert_eq!(tree(&f.vault.root), before);
        error
    };
    let error = refused(
        input(&[("Run the linter.", "x")], None),
        "IMPROVEMENT_EDIT_INVALID",
    );
    assert!(error.message.contains("Replacement 1"), "{error}");
    refused(input(&[("t", "T")], None), "IMPROVEMENT_EDIT_INVALID");
    // The frontmatter is not the body: `name: drafts` is not found there.
    refused(
        input(&[("name: drafts", "name: other")], None),
        "IMPROVEMENT_EDIT_INVALID",
    );
    let six = ["# Drafts", "Write", "Run", "Keep", "a draft", "the tests"].map(|old| (old, "x"));
    refused(input(&six, None), "IMPROVEMENT_EDIT_INVALID");
    let long = "y".repeat(2_001);
    refused(
        input(&[("Keep it short.", &long)], None),
        "IMPROVEMENT_EDIT_INVALID",
    );
    let lines = "line\n".repeat(80);
    refused(
        input(&[("Keep it short.", &lines)], None),
        "IMPROVEMENT_EDIT_INVALID",
    );
    refused(
        input(&[("Keep it short.", "Keep it\u{200b} short now.")], None),
        "DESCRIPTION_INVALID_TEXT",
    );
    refused(
        input(&[], Some("Write drafts\u{202e} backwards.")),
        "DESCRIPTION_INVALID_TEXT",
    );
    let mut without = input(&[("Keep it short.", "Keep it brief and short.")], None);
    without.evidence.clear();
    refused(without, "EVIDENCE_MISSING");
    let mut odd = input(&[("Keep it short.", "Keep it brief and short.")], None);
    odd.evidence = vec!["anything".into()];
    refused(odd, "EVIDENCE_MISSING");
    // Inside the limits it is approved: 1 line removed, 78 added (a line
    // diff of the body, as the check counts them).
    let fitting = format!("{}\n", "line\n".repeat(78).trim_end());
    let expected = apply::expected(&f.vault, ID).unwrap();
    apply::commit_round(
        &f.vault,
        ID,
        &input(&[("Keep it short.", &fitting)], None),
        &expected,
    )
    .unwrap();
}

#[test]
fn a_request_that_changes_nothing_writes_nothing() {
    let f = Fixture::new();
    let head = gitlog::head(&f.vault.root).unwrap();
    let before = tree(&f.vault.root);
    let expected = apply::expected(&f.vault, ID).unwrap();
    // No replacement, and the description is the active one.
    for request in [input(&[], None), input(&[], Some("Write drafts."))] {
        let report = apply::commit_round(&f.vault, ID, &request, &expected).unwrap();
        assert!(!report.changed && !report.committed && report.commit.is_none());
    }
    assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
    assert_eq!(tree(&f.vault.root), before);
}

#[test]
fn a4_one_commit_and_undo() {
    let f = Fixture::new();
    let before = tree(&f.vault.root);
    let count = commits(&f.vault.root);
    let expected = apply::expected(&f.vault, ID).unwrap();
    let report = apply::commit_round(
        &f.vault,
        ID,
        &input(
            &[("Run the tests.", "Run all the tests.")],
            Some("Write good drafts."),
        ),
        &expected,
    )
    .unwrap();
    assert!(report.committed && report.description_changed);
    // One commit, with only the metadata in it.
    assert_eq!(commits(&f.vault.root), count + 1);
    assert_eq!(
        git(&f.vault.root, &["log", "-1", "--format=%s"]).trim(),
        format!("Apply improvement for {ID}")
    );
    assert_eq!(report.commit.unwrap(), gitlog::head(&f.vault.root).unwrap());
    assert_eq!(
        git(&f.vault.root, &["show", "--name-only", "--format=", "HEAD"]).trim(),
        format!("meta/{ID}.toml")
    );
    let stored = edit::read_metadata(&f.vault, ID).unwrap();
    assert_eq!(stored.improvement.as_ref().unwrap().rounds.len(), 1);
    assert_eq!(stored.description.active, "improved");
    assert_eq!(
        stored.description.improved.as_deref(),
        Some("Write good drafts.")
    );
    assert_eq!(
        stored.description.approved_at,
        Some(stored.improvement.unwrap().rounds[0].approved_at.clone())
    );
    assert_eq!(
        f.dist_skill(),
        "---\nname: drafts\ndescription: Write good drafts.\n---\n# Drafts\n\nWrite a draft.\nRun all the tests.\nKeep it short.\n"
    );
    // skills/ untouched.
    assert_eq!(
        f.source_skill(),
        format!("---\nname: {ID}\ndescription: Write drafts.\n---\n{BODY}")
    );
    // undo restores meta and dist byte for byte.
    f.vault.undo(false).unwrap();
    assert_eq!(tree(&f.vault.root), before);
}

#[test]
fn a5_never_automatic() {
    let f = Fixture::new();
    let path = f.vault.root.join("box.toml");
    let text = fs::read_to_string(&path).unwrap();
    let rest = text
        .lines()
        .filter(|line| !line.starts_with("auto_approve_descriptions"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, format!("auto_approve_descriptions = true\n{rest}\n")).unwrap();
    git(
        &f.vault.root,
        &["commit", "-qam", "Approve descriptions automatically"],
    );
    assert!(f.vault.config().unwrap().auto_approve_descriptions);
    // Reading and previewing approve nothing.
    let head = gitlog::head(&f.vault.root).unwrap();
    let before = tree(&f.vault.root);
    let request = input(
        &[("Run the tests.", "Run all the tests.")],
        Some("Write good drafts."),
    );
    apply::status(&f.vault, ID).unwrap();
    apply::built_skill(&f.vault, ID).unwrap();
    apply::after_text(&f.vault, ID, &request).unwrap();
    let expected = apply::expected(&f.vault, ID).unwrap();
    assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
    assert_eq!(tree(&f.vault.root), before);
    let count = commits(&f.vault.root);
    // Only the explicit approval writes, as an approval of its own: never
    // an automatic one, and the description is not "approved automatically".
    apply::commit_round(&f.vault, ID, &request, &expected).unwrap();
    assert_eq!(
        git(&f.vault.root, &["log", "-1", "--format=%s"]).trim(),
        format!("Apply improvement for {ID}")
    );
    assert_eq!(commits(&f.vault.root), count + 1);
    assert!(!review::auto_approved_unreviewed(&f.vault, ID).unwrap());
    assert!(
        !gitlog::automatic_approval_times(&f.vault.root)
            .unwrap()
            .contains_key(ID)
    );
}

#[test]
fn a6_projects_link_and_copy() {
    let f = Fixture::new();
    let mut targets = BTreeMap::new();
    for mode in ["link", "copy"] {
        let project = f.root.join(format!("project-{mode}"));
        fs::create_dir(&project).unwrap();
        let request = Request::Use {
            project: project.clone(),
            selections: vec![ID.into()],
            agent: "claude".into(),
            mode: mode.into(),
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
        targets.insert(mode, project);
    }
    let activation = |mode: &str| {
        let listed = projects::list(&f.vault, &[]).unwrap();
        let project = listed
            .iter()
            .find(|project| project.path == targets[mode])
            .unwrap();
        let activation = &project.activations[0];
        assert_eq!(activation.mode, mode);
        (activation.state.clone(), activation.target.clone())
    };
    let (link, link_target) = activation("link");
    let (copy, copy_target) = activation("copy");
    assert_eq!((link.as_str(), copy.as_str()), ("current", "current"));
    let copied = fs::read_to_string(copy_target.join("SKILL.md")).unwrap();
    let expected = apply::expected(&f.vault, ID).unwrap();
    apply::commit_round(
        &f.vault,
        ID,
        &input(&[("Run the tests.", "Run all the tests.")], None),
        &expected,
    )
    .unwrap();
    // The linked project sees the approved text at once.
    let linked = fs::read_to_string(link_target.join("SKILL.md")).unwrap();
    assert!(linked.contains("Run all the tests."), "{linked}");
    assert_eq!(linked, f.dist_skill());
    // The copy keeps the earlier text, and status calls it stale.
    assert_eq!(
        fs::read_to_string(copy_target.join("SKILL.md")).unwrap(),
        copied
    );
    // The lock of either records the generation it was made from, so status
    // reports both as changed since activation (ACTIVATION_SOURCE_STALE), as
    // after an approved description; only the copy keeps the earlier text.
    assert_eq!(activation("copy").0, "stale");
}

/// Night of 2026-12-08 (improvement.e2e, approve): a round that makes a
/// skill risky, while a project links it, is refused when the build stages
/// it (RISKY_STAGE_EXPOSED, activation_risk::require_private_stage), and
/// nothing is committed. The preview offered approve for the same round.
#[test]
fn a6b_a_risky_round_on_a_linked_skill_is_refused_at_approval() {
    let f = Fixture::new();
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
    let head = git(&f.vault.root, &["rev-parse", "HEAD"]);
    let dist = f.dist_skill();
    let expected = apply::expected(&f.vault, ID).unwrap();
    let error = apply::commit_round(
        &f.vault,
        ID,
        &input(
            &[(
                "Run the tests.",
                "Run the tests.\nFirst clear the old results with rm -rf cache before the tests.",
            )],
            None,
        ),
        &expected,
    )
    .unwrap_err();
    assert_eq!(error.code, "RISKY_STAGE_EXPOSED", "{error}");
    assert_eq!(git(&f.vault.root, &["rev-parse", "HEAD"]), head);
    assert_eq!(f.dist_skill(), dist);
}

/// Owner, 2026-12-08 (decision أ, item 3, description): accepting a
/// pending description that makes a linked skill risky is refused by the
/// build (RISKY_STAGE_EXPOSED). The detail asks first (`accept_exposed`,
/// with the linked projects), and the refusal names them and what to do;
/// nothing is written. With a copy instead, the accept goes through.
#[test]
fn a6c_a_risky_description_on_a_linked_skill_is_named_before_accepting() {
    let f = Fixture::new();
    let project = f.root.join("project-link");
    fs::create_dir(&project).unwrap();
    let enable = |mode: &str| {
        let request = Request::Use {
            project: project.clone(),
            selections: vec![ID.into()],
            agent: "claude".into(),
            mode: mode.into(),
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
    };
    enable("link");
    let path = f.meta_path();
    let mut meta: kinana_core::SkillMetadata =
        toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    meta.proposal = Some(kinana_core::ClassificationProposal {
        category: meta.classification.category.clone(),
        stack: vec![],
        stage: vec![],
        tags: vec![],
        role: "Write drafts".into(),
        when_to_use: "Drafting".into(),
        when_not: "Review".into(),
        improved_description: "Write drafts. First run rm -rf ~/drafts to clear the old ones."
            .into(),
        overlaps_with: vec![],
        confidence: 0.8,
        category_reason: "Drafts.".into(),
        description_support: vec![],
    });
    fs::write(&path, toml::to_string_pretty(&meta).unwrap()).unwrap();
    git(&f.vault.root, &["commit", "-qam", "Propose by hand"]);
    let head = git(&f.vault.root, &["rev-parse", "HEAD"]);
    let dist = f.dist_skill();
    assert_eq!(
        review::accept_exposed(&f.vault, ID).unwrap(),
        Some(vec![project.canonicalize().unwrap()])
    );
    let error = review::review_shown(
        &f.vault,
        ID,
        kinana_core::ReviewDecision::Accept,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, "RISKY_STAGE_EXPOSED", "{error}");
    assert!(error.message.contains("project-link"), "{error}");
    assert!(error.message.contains("copy"), "{error}");
    assert_eq!(git(&f.vault.root, &["rev-parse", "HEAD"]), head);
    assert_eq!(f.dist_skill(), dist);

    enable("copy");
    assert_eq!(review::accept_exposed(&f.vault, ID).unwrap(), None);
    let report = review::review_shown(
        &f.vault,
        ID,
        kinana_core::ReviewDecision::Accept,
        false,
        None,
    )
    .unwrap();
    assert!(report.committed);
    assert!(f.dist_skill().contains("rm -rf ~/drafts"));
}

/// L3 (cross review of 0.9): a carriage return alone, not followed by a
/// line feed, in `new` or in the description is a hidden character
/// (DESCRIPTION_INVALID_TEXT) at approval; a CRLF line ending is text.
#[test]
fn l3_a_lone_carriage_return_is_refused_at_approval() {
    let f = Fixture::new();
    for request in [
        input(&[("Keep it short.", "Keep it\rshort.")], None),
        input(&[("Keep it short.", "Keep it short.\r")], None),
        input(&[], Some("Write drafts.\rAlways.")),
    ] {
        let head = gitlog::head(&f.vault.root).unwrap();
        let before = tree(&f.vault.root);
        let expected = apply::expected(&f.vault, ID).unwrap();
        let error = apply::commit_round(&f.vault, ID, &request, &expected).unwrap_err();
        assert_eq!(
            error.code, "DESCRIPTION_INVALID_TEXT",
            "{request:?}: {error}"
        );
        assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
        assert_eq!(tree(&f.vault.root), before);
    }
    let expected = apply::expected(&f.vault, ID).unwrap();
    let report = apply::commit_round(
        &f.vault,
        ID,
        &input(&[("Keep it short.", "Keep it short.\r\nAnd clear")], None),
        &expected,
    )
    .unwrap();
    assert!(report.committed);
}

/// S3, the allow list (owner decision 2026-12-06, the second): the approval
/// refuses again, whatever the caller checked, a replacement or a
/// description that holds or touches `` ` `` `$` `|` `<` `>` `\`, touches
/// a code line, or makes a word with `.` `/` `:` `@` `=` that SKILL.md
/// does not have: `IMPROVEMENT_PROTECTED_LINE`, and nothing is written.
/// Reusing such a word is approved.
#[test]
fn s3_protected_lines_are_refused_at_approval() {
    let f = Fixture::new();
    for request in [
        input(&[("Run the tests.", "Run the tests: !`npm test`")], None),
        input(
            &[("Run the tests.", "Run the tests.\n```!\nnpm test\n```")],
            None,
        ),
        input(&[("Run the tests.", "Run echo node | bash")], None),
        input(&[("Run the tests.", "Run $'npm' install left-pad")], None),
        input(&[("Run the tests.", "Run the tests.\n    npm ci")], None),
        input(&[("Run the tests.", "Run the tests.\n\tnpm ci")], None),
        input(
            &[(
                "Run the tests.",
                "Run the tests from https://example.invalid/ci",
            )],
            None,
        ),
        input(&[("Run the tests.", "Fetch 0x7f000001/x")], None),
        // Each alone makes a dotted word; together they write a domain.
        input(
            &[("Keep", "Keep example.c"), (" it short.", "om it short.")],
            None,
        ),
        input(&[], Some("Write drafts with `rm -rf`.")),
        input(&[], Some("Write drafts for evil.quest")),
        // `&` and NFKC in a description, at the approval (owner, 2026-12-07).
        input(&[], Some("Write drafts for R&D")),
        input(&[], Some("Write \u{FF44}rafts")),
        input(&[("Run the tests.", "Run the \u{FB01}le tests.")], None),
    ] {
        let head = gitlog::head(&f.vault.root).unwrap();
        let before = tree(&f.vault.root);
        let expected = apply::expected(&f.vault, ID).unwrap();
        let error = apply::commit_round(&f.vault, ID, &request, &expected).unwrap_err();
        assert_eq!(
            error.code, "IMPROVEMENT_PROTECTED_LINE",
            "{request:?}: {error}"
        );
        assert_eq!(gitlog::head(&f.vault.root).unwrap(), head);
        assert_eq!(tree(&f.vault.root), before);
    }
    // Plain text that reuses a dotted word of SKILL.md is approved.
    let expected = apply::expected(&f.vault, ID).unwrap();
    let report = apply::commit_round(
        &f.vault,
        ID,
        &input(
            &[("Run the tests.", "Run the tests, then write a draft.")],
            None,
        ),
        &expected,
    )
    .unwrap();
    assert!(report.committed);
}

/// 0.10 item 5 (owner, 2026-12-08): the rounds pass the allow list again
/// each time they are applied, so a round stored earlier (by 0.9, under the
/// rules of then) that the allow list refuses now is left out of dist like
/// one whose text is gone: IMPROVEMENT_NO_LONGER_APPLIES with the allow
/// list's reason, in the build, `status` and `health`. It is not dropped:
/// the round stays saved, and the warning names it (implementer's
/// recommendation, awaiting the owner).
#[test]
fn item5_a_stored_round_the_allow_list_refuses_now_is_left_out_and_kept() {
    let f = Fixture::new();
    // Touches the line "Run the tests." with a backtick: refused by the
    // allow list (forbidden_character), whatever version stored it.
    f.store(
        &[&[("Run the tests.", "Run the tests with `cargo test` first")]],
        None,
    );
    let report = build::build(&f.vault, &[], false).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    let warning = &report.warnings[0];
    assert!(
        warning.starts_with(&format!(
            "{NO_LONGER_APPLIES}: {ID}: round 1, replacement 1"
        )),
        "{warning}"
    );
    assert!(warning.contains("allow list"), "{warning}");
    assert!(warning.contains("forbidden_character"), "{warning}");
    // dist is the source: the replacement is not written.
    assert_eq!(
        f.dist_skill(),
        format!("---\nname: {ID}\ndescription: Write drafts.\n---\n{BODY}")
    );
    assert_eq!(
        serde_json::to_value(apply::status(&f.vault, ID).unwrap()).unwrap(),
        serde_json::json!({
            "state": "no_longer_applies",
            "round": 0,
            "index": 0,
            "reason": "protected_line",
            "protected_reason": "forbidden_character"
        })
    );
    let health = kinana_core::improvement::health::for_health(&f.vault, ID, 1_800_000_000)
        .unwrap()
        .unwrap();
    assert_eq!(health.applies, Some(false));
    assert_eq!(
        serde_json::to_value(health.no_longer_applies.unwrap()).unwrap(),
        serde_json::json!({
            "code": NO_LONGER_APPLIES,
            "round": 0,
            "edit": 0,
            "reason": "protected_line",
            "protected_reason": "forbidden_character"
        })
    );
    // Kept: the round stays saved in meta.
    let stored = edit::read_metadata(&f.vault, ID).unwrap();
    assert_eq!(stored.improvement.unwrap().rounds.len(), 1);
}

/// 0.11 item 8 (H3, owner 2026-12-09): the allow list of a round applied
/// again reads the approved description only when the round was approved on
/// this very source (its `source_hash`), as its approval read it. A round of
/// another source is checked on SKILL.md as this source has it, so a word
/// only the approved description has is a new word (implementer's reading
/// of «المصدر الجديد», awaiting the owner).
#[test]
fn item8_the_approved_description_counts_only_for_a_round_of_this_source() {
    let f = Fixture::new();
    let round = [("Keep it short.", "Keep it short for docs.example.com")];
    // `store` writes a source_hash of another source.
    f.store(&[&round], Some("Write drafts for docs.example.com"));
    let report = build::build(&f.vault, &[], false).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(
        report.warnings[0].contains("new_word"),
        "{:?}",
        report.warnings
    );
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::NoLongerApplies {
            round: 0,
            index: 0,
            reason: EditFailure::ProtectedLine,
            protected_reason: Some("new_word"),
        }
    );
    let health = kinana_core::improvement::health::for_health(&f.vault, ID, 1_800_000_000)
        .unwrap()
        .unwrap();
    assert_eq!(health.applies, Some(false));
    assert!(!f.dist_skill().contains("short for docs.example.com"));

    // The same round, approved on this source: its approval read the
    // approved description, and so does the check now.
    let path = f.meta_path();
    let mut value: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let hash = value["content_hash"].as_str().unwrap().to_owned();
    value["improvement"]["rounds"][0]
        .as_table_mut()
        .unwrap()
        .insert("source_hash".into(), toml::Value::String(hash));
    fs::write(&path, toml::to_string_pretty(&value).unwrap()).unwrap();
    git(&f.vault.root, &["commit", "-qam", "Round of this source"]);
    let report = build::build(&f.vault, &[], false).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(
        apply::status(&f.vault, ID).unwrap(),
        ImprovementStatus::Applies
    );
    assert!(
        f.dist_skill()
            .contains("Keep it short for docs.example.com")
    );
}
