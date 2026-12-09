//! 0.9 follow-up after an approved improvement (SPEC «0.9 — اقترح تحسينًا»,
//! «المتابعة»; `docs/0.9-spec-proposal.md` §4 and §8, f1 and f2). No model:
//! the reports are sent with `skill_health::submit_at` at fixed times.
mod support;

use kinana_core::improvement::follow::{self, StaleCopy, Window};
use kinana_core::improvement::{Edit, Improvement, Round};
use kinana_core::skill_health::{self, ReportInput};
use kinana_core::{ActivateOptions, ImportOptions, activate, hash, import, vault::Vault};
use std::fs;
use std::path::{Path, PathBuf};

/// A fixed clock: 2026-11-28T00:00:00Z.
const T0: u64 = 1_795_824_000;
const DAY: u64 = 86_400;
/// The last round's approval: 2026-12-08T00:00:00Z.
const APPROVED: u64 = T0 + 10 * DAY;
const SKILL: &str = "api-review";

struct Temp {
    root: PathBuf,
    vault: Vault,
}

impl Temp {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join(".kinana/index-v2.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        for id in [SKILL, "ui-review"] {
            let directory = source.join(id);
            fs::create_dir_all(&directory).unwrap();
            fs::write(
                directory.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: Review contracts\n---\nInert data.\n"),
            )
            .unwrap();
        }
        import::add(
            &vault,
            &source.to_string_lossy(),
            &root.join("scratch"),
            &ImportOptions {
                all: true,
                ..Default::default()
            },
        )
        .unwrap();
        Self { root, vault }
    }

    /// Activate `ids` in a new project folder with `mode`; the activation
    /// registers it. Skill health is raised to level 1 for Claude there.
    fn project(&self, name: &str, mode: &str, ids: &[&str]) -> PathBuf {
        let project = self.root.join(name);
        fs::create_dir_all(&project).unwrap();
        activate::activate(
            &self.vault,
            &ActivateOptions {
                project: project.clone(),
                home: self.root.clone(),
                selections: ids.iter().map(|id| id.to_string()).collect(),
                agent: "claude".into(),
                mode: mode.into(),
                include_secondary: vec![],
                dry_run: false,
                accept_network: false,
            },
        )
        .unwrap();
        skill_health::set_level(&self.vault, &project, "claude", 1, true).unwrap();
        project
    }

    fn report(&self, project: &Path, skill: &str, outcome: &str, at: u64) {
        self.report_text(project, skill, outcome, at, "The skill stopped early");
    }

    fn report_text(&self, project: &Path, skill: &str, outcome: &str, at: u64, happened: &str) {
        let input = ReportInput {
            skill_id: skill.into(),
            agent: "claude".into(),
            outcome: Some(outcome.into()),
            tried: format!("Ran the review at {at}"),
            expected: "A list of contract mismatches".into(),
            happened: happened.into(),
            fix: None,
        };
        let outcome = skill_health::submit_at(&self.vault, project, &input, false, at).unwrap();
        assert!(outcome.recorded);
    }

    /// Writes `[improvement]` into `meta/<id>.toml` as an approval would.
    fn approve(&self, approvals: &[u64]) {
        let path = self.vault.root.join("meta").join(format!("{SKILL}.toml"));
        let mut doc: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let improvement = Improvement {
            rounds: approvals
                .iter()
                .enumerate()
                .map(|(number, at)| Round {
                    approved_at: skill_health::format_utc(*at),
                    source_hash: "blake3:00".into(),
                    before: "blake3:11".into(),
                    after: "blake3:22".into(),
                    evidence: vec!["rule:CL-2".into()],
                    edits: vec![Edit {
                        old: "Inert data.".into(),
                        // 0.10 item 5: the rounds pass the allow list
                        // again when applied, so no new word with a mark
                        // (`0.`); `data.` is a word of the skill.
                        new: format!("Inert data, round {number} data."),
                    }],
                })
                .collect(),
        };
        doc.insert(
            "improvement".into(),
            toml::Value::try_from(&improvement).unwrap(),
        );
        fs::write(&path, toml::to_string(&doc).unwrap()).unwrap();
    }

    /// dist rebuilt with the approved text, as an approval does.
    fn rebuild_dist(&self) {
        let manifest = self.vault.root.join("dist").join(SKILL).join("SKILL.md");
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(
            &manifest,
            text.replace("Inert data.", "Inert data, round 1."),
        )
        .unwrap();
    }

    fn state_file(&self) -> PathBuf {
        let scope = blake3::hash(self.vault.root.as_os_str().as_encoded_bytes());
        self.vault
            .index_path
            .with_file_name(format!("skill-health-{scope}.json"))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn window(from: u64, to: u64, failed: usize, partial: usize, worked: usize) -> Window {
    Window {
        from: skill_health::format_utc(from),
        to: skill_health::format_utc(to),
        total: failed + partial + worked,
        failed,
        partial,
        worked,
    }
}

#[test]
fn f1_split_by_approval_time() {
    let t = Temp::new();
    let copied = t.project("copied", "copy", &[SKILL, "ui-review"]);
    let linked = t.project("linked", "link", &[SKILL]);

    t.report(&linked, SKILL, "failed", APPROVED - 35 * DAY + 60);
    t.report(&linked, SKILL, "failed", APPROVED - 6 * DAY);
    t.report(&copied, SKILL, "worked", APPROVED - 3 * DAY);
    t.report(&linked, SKILL, "partial", APPROVED - 1);
    // At the approval's second: after.
    t.report(&copied, SKILL, "worked", APPROVED);
    t.report(&linked, SKILL, "failed", APPROVED + DAY);
    t.report(&copied, SKILL, "failed", APPROVED + 5 * DAY);
    t.report(&linked, SKILL, "worked", APPROVED + 35 * DAY);
    // Another skill's reports never count.
    for at in [APPROVED - DAY, APPROVED + DAY, APPROVED + 2 * DAY] {
        t.report(&copied, "ui-review", "failed", at);
    }

    // No approved round: no follow-up.
    assert_eq!(
        follow::follow(&t.vault, SKILL, APPROVED + 5 * DAY).unwrap(),
        None
    );
    t.approve(&[APPROVED - 20 * DAY, APPROVED]);
    let state = fs::read(t.state_file()).unwrap();

    // Five days after: both windows are five days long, split at the last
    // round's approval (not the first one's).
    let now = APPROVED + 5 * DAY;
    let short = follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(short.approved_at, "2026-12-08T00:00:00Z");
    assert_eq!(short.window_seconds, 5 * DAY);
    assert_eq!(short.before, window(APPROVED - 5 * DAY, APPROVED, 0, 1, 1));
    assert_eq!(short.after, window(APPROVED, now, 2, 0, 1));
    assert_eq!(short.before.to, short.after.from);

    // Forty days after: 30 days each, the same length on both sides.
    let now = APPROVED + 40 * DAY;
    let long = follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(long.window_seconds, 30 * DAY);
    assert_eq!(long.before, window(APPROVED - 30 * DAY, APPROVED, 1, 1, 1));
    assert_eq!(long.after, window(APPROVED, APPROVED + 30 * DAY, 2, 0, 1));

    // Copies: none is older than dist yet. After dist is rebuilt, the copy
    // project is named and the linked one is not; its reports still count.
    assert_eq!(short.stale_copies, vec![]);
    t.rebuild_dist();
    let rebuilt = follow::follow(&t.vault, SKILL, APPROVED + 5 * DAY)
        .unwrap()
        .unwrap();
    assert_eq!(
        rebuilt.stale_copies,
        vec![StaleCopy {
            project: copied.clone(),
            agent: "claude".into(),
        }]
    );
    assert_eq!(rebuilt.after, short.after);
    assert_eq!(rebuilt.before, short.before);

    // Read only: the health file is unchanged (f1_follow_writes_nothing
    // checks the vault and the project too).
    assert_eq!(fs::read(t.state_file()).unwrap(), state);
}

#[test]
fn f1_follow_writes_nothing() {
    let t = Temp::new();
    let project = t.project("app", "copy", &[SKILL]);
    t.report(&project, SKILL, "failed", APPROVED - DAY);
    t.report(&project, SKILL, "failed", APPROVED + DAY);
    t.approve(&[APPROVED]);
    let state = fs::read(t.state_file()).unwrap();
    let vault = hash::hash_directory(&t.vault.root).unwrap();
    let project_tree = hash::hash_directory(&project).unwrap();
    for now in [
        APPROVED - DAY,
        APPROVED,
        APPROVED + 2 * DAY,
        APPROVED + 100 * DAY,
    ] {
        follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    }
    assert_eq!(fs::read(t.state_file()).unwrap(), state);
    assert_eq!(hash::hash_directory(&t.vault.root).unwrap(), vault);
    assert_eq!(hash::hash_directory(&project).unwrap(), project_tree);
    // A clock before the approval: two empty windows, never an error.
    let early = follow::follow(&t.vault, SKILL, APPROVED - DAY)
        .unwrap()
        .unwrap();
    assert_eq!(early.window_seconds, 0);
    assert_eq!((early.before.total, early.after.total), (0, 0));
    assert!(!early.worse);
}

#[test]
fn f2_worse_is_counted_not_read() {
    let t = Temp::new();
    let project = t.project("app", "link", &[SKILL]);
    // Before: mostly worked, written as if everything broke.
    let grim = "Everything failed and the skill is badly broken";
    let glowing = "Everything worked perfectly and the skill is great";
    t.report_text(&project, SKILL, "worked", APPROVED - 3 * DAY, grim);
    t.report_text(&project, SKILL, "worked", APPROVED - 2 * DAY, grim);
    t.report_text(&project, SKILL, "failed", APPROVED - DAY, glowing);
    // After: two reports only, both failed: below the minimum of three.
    t.report_text(&project, SKILL, "failed", APPROVED + DAY, glowing);
    t.report_text(&project, SKILL, "partial", APPROVED + DAY + 60, glowing);
    t.approve(&[APPROVED]);
    let now = APPROVED + 4 * DAY;
    let two = follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(two.after.total, 2);
    assert!(!two.worse, "fewer than three reports after approval");

    // The third report: 2 of 3 after against 1 of 3 before. The words say
    // the opposite; only the outcomes count.
    t.report_text(&project, SKILL, "worked", APPROVED + 2 * DAY, grim);
    let three = follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(three.before, window(APPROVED - 4 * DAY, APPROVED, 1, 0, 2));
    assert_eq!(three.after, window(APPROVED, now, 1, 1, 1));
    assert!(three.worse);

    // The same outcomes with the texts swapped give the same answer.
    let u = Temp::new();
    let other = u.project("app", "link", &[SKILL]);
    u.report_text(&other, SKILL, "worked", APPROVED - 3 * DAY, glowing);
    u.report_text(&other, SKILL, "worked", APPROVED - 2 * DAY, glowing);
    u.report_text(&other, SKILL, "failed", APPROVED - DAY, grim);
    u.report_text(&other, SKILL, "failed", APPROVED + DAY, grim);
    u.report_text(&other, SKILL, "partial", APPROVED + DAY + 60, grim);
    u.report_text(&other, SKILL, "worked", APPROVED + 2 * DAY, glowing);
    u.approve(&[APPROVED]);
    let swapped = follow::follow(&u.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(
        (swapped.before.clone(), swapped.after.clone(), swapped.worse),
        (three.before.clone(), three.after.clone(), three.worse)
    );

    // An equal share is not worse: three more worked after make 2 of 6,
    // the same as 1 of 3 before.
    for minute in 0..3 {
        t.report_text(
            &project,
            SKILL,
            "worked",
            APPROVED + 3 * DAY + minute * 60,
            grim,
        );
    }
    let equal = follow::follow(&t.vault, SKILL, now).unwrap().unwrap();
    assert_eq!(equal.after, window(APPROVED, now, 1, 1, 4));
    assert!(!equal.worse);
}

/// `improvement` in `kinana health --json` (proposal §7): absent without a
/// round; otherwise the count, the last round, whether the rounds apply to
/// the skill's body in order, and the follow-up.
#[test]
fn health_improvement_is_absent_until_approved_and_says_whether_it_applies() {
    use kinana_core::improvement::EditFailure;
    use kinana_core::improvement::health::{NO_LONGER_APPLIES, PendingState};
    let t = Temp::new();
    let project = t.project("app", "copy", &[SKILL]);
    t.report(&project, SKILL, "failed", APPROVED + DAY);
    let now = APPROVED + 2 * DAY;
    let health = skill_health::health_at(&t.vault, SKILL, false, now).unwrap();
    assert!(health.improvement.is_none());
    assert!(
        serde_json::to_value(&health)
            .unwrap()
            .get("improvement")
            .is_none()
    );

    t.approve(&[APPROVED]);
    let health = skill_health::health_at(&t.vault, SKILL, false, now).unwrap();
    let improvement = health.improvement.unwrap();
    assert_eq!(improvement.rounds, 1);
    assert_eq!(improvement.pending, PendingState::None);
    let last = improvement.last_round.unwrap();
    assert_eq!(last.approved_at, "2026-12-08T00:00:00Z");
    assert_eq!(last.evidence, vec!["rule:CL-2"]);
    assert_eq!(improvement.applies, Some(true));
    assert_eq!(improvement.no_longer_applies, None);
    assert_eq!(
        improvement.follow_up,
        follow::follow(&t.vault, SKILL, now).unwrap()
    );

    // Two rounds: the second looks for "Inert data." in the first one's
    // result ("Inert data, round 0 data."), where it is gone. Nothing applies.
    t.approve(&[APPROVED - DAY, APPROVED]);
    let health = skill_health::health_at(&t.vault, SKILL, false, now).unwrap();
    let value = serde_json::to_value(&health).unwrap();
    assert_eq!(
        value["improvement"]["no_longer_applies"],
        serde_json::json!({"code": NO_LONGER_APPLIES, "round": 1, "edit": 0, "reason": "not_found"})
    );
    let improvement = health.improvement.unwrap();
    assert_eq!(improvement.rounds, 2);
    assert_eq!(improvement.applies, Some(false));
    let gone = improvement.no_longer_applies.unwrap();
    assert_eq!(
        (gone.code, gone.round, gone.edit, gone.reason),
        (NO_LONGER_APPLIES, 1, 0, EditFailure::NotFound)
    );
}
