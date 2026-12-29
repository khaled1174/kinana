//! 0.6 skill health store (SPEC §1.1–§1.3, acceptance H2–H5, H8, H9).
mod support;

use kinana_core::skill_health::{self, HealthReport, ReportInput};
use kinana_core::{ImportOptions, ProjectRegistration, ProjectRegistry, import, project_registry};
use kinana_core::{Result, vault::Vault};
use std::fs;
use std::path::{Path, PathBuf};

/// A fixed clock: 2026-11-28T00:00:00Z.
const T0: u64 = 1_795_824_000;
const DAY: u64 = 86_400;
/// A synthetic secret that A1 withholds from audit excerpts.
const SECRET: &str = "Fixture_value_1234";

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
        for id in ["api-review", "ui-review"] {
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

    /// Create project folders and record them in `projects.toml` directly.
    fn register(&self, names: &[&str]) -> Vec<PathBuf> {
        let vault_root = self.vault.root.clone();
        let projects = names
            .iter()
            .map(|name| {
                let path = self.root.join(name);
                fs::create_dir_all(&path).unwrap();
                path
            })
            .collect::<Vec<_>>();
        let registry = ProjectRegistry {
            version: 1,
            projects: projects
                .iter()
                .map(|path| ProjectRegistration {
                    path: path.clone(),
                    vault: vault_root.clone(),
                    vault_volume_uuid: None,
                })
                .collect(),
        };
        fs::write(
            project_registry::path(&self.vault).unwrap(),
            toml::to_string_pretty(&registry).unwrap(),
        )
        .unwrap();
        projects
    }

    fn state_file(&self) -> PathBuf {
        let scope = blake3::hash(self.vault.root.as_os_str().as_encoded_bytes());
        self.vault
            .index_path
            .with_file_name(format!("skill-health-{scope}.json"))
    }

    fn state_bytes(&self) -> Option<Vec<u8>> {
        fs::read(self.state_file()).ok()
    }

    fn enable(&self, project: &Path, agent: &str) {
        let change = skill_health::set_level(&self.vault, project, agent, 1, true).unwrap();
        assert!(change.changed);
    }

    fn submit(&self, cwd: &Path, input: &ReportInput, now: u64) -> Result<HealthReport> {
        skill_health::submit_at(&self.vault, cwd, input, false, now).map(|outcome| outcome.report)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn input(skill: &str, agent: &str) -> ReportInput {
    ReportInput {
        skill_id: skill.into(),
        agent: agent.into(),
        outcome: None,
        tried: "Ran the review on the endpoints".into(),
        expected: "A list of contract mismatches".into(),
        happened: "The skill stopped after the first file".into(),
        fix: None,
    }
}

fn code(result: Result<impl std::fmt::Debug>) -> String {
    result.expect_err("refused").code
}

#[test]
fn a_new_vault_is_off_everywhere_and_refuses_without_a_state_file() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    for agent in skill_health::AGENTS {
        assert_eq!(skill_health::level(&t.vault, &app, agent).unwrap(), 0);
    }
    assert_eq!(
        code(t.submit(&app, &input("api-review", "claude"), T0)),
        "SKILL_HEALTH_OFF"
    );
    // A folder outside every registered project is off as well.
    assert_eq!(
        code(t.submit(&t.root, &input("api-review", "claude"), T0)),
        "SKILL_HEALTH_OFF"
    );
    assert!(t.state_bytes().is_none());
}

#[test]
fn h2_raising_one_project_and_agent_raises_nothing_else() {
    let t = Temp::new();
    let [app, web] = t.register(&["app", "web"]).try_into().unwrap();
    assert_eq!(
        code(skill_health::set_level(&t.vault, &app, "claude", 1, false)),
        "HEALTH_ACKNOWLEDGEMENT_REQUIRED"
    );
    assert!(t.state_bytes().is_none());
    t.enable(&app, "claude");
    assert_eq!(skill_health::level(&t.vault, &app, "claude").unwrap(), 1);
    for (project, agent) in [
        (&app, "codex"),
        (&app, "cursor"),
        (&web, "claude"),
        (&web, "codex"),
    ] {
        assert_eq!(skill_health::level(&t.vault, project, agent).unwrap(), 0);
    }
    // Reports follow the levels.
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    assert_eq!(
        code(t.submit(&app, &input("api-review", "codex"), T0)),
        "SKILL_HEALTH_OFF"
    );
    assert_eq!(
        code(t.submit(&web, &input("api-review", "claude"), T0)),
        "SKILL_HEALTH_OFF"
    );
    // Raising again changes nothing; an unregistered project is refused.
    let before = t.state_bytes();
    assert!(
        !skill_health::set_level(&t.vault, &app, "claude", 1, false)
            .unwrap()
            .changed
    );
    assert_eq!(t.state_bytes(), before);
    assert_eq!(
        code(skill_health::set_level(
            &t.vault, &t.root, "claude", 1, true
        )),
        "PROJECT_NOT_REGISTERED"
    );
    assert_eq!(
        code(skill_health::set_level(&t.vault, &app, "claude", 0, true)),
        "HEALTH_CONFIRMATION_REQUIRED"
    );
    assert_eq!(skill_health::levels(&t.vault).unwrap().len(), 1);
}

#[test]
fn the_nearest_registered_project_contains_the_working_folder() {
    let t = Temp::new();
    let [outer, inner] = t.register(&["outer", "outer/inner"]).try_into().unwrap();
    t.enable(&inner, "claude");
    let deep = inner.join("src/module");
    fs::create_dir_all(&deep).unwrap();
    let report = t.submit(&deep, &input("api-review", "claude"), T0).unwrap();
    assert_eq!(report.project, inner);
    // The outer project's own folders stay off.
    assert_eq!(
        code(t.submit(&outer, &input("api-review", "claude"), T0)),
        "SKILL_HEALTH_OFF"
    );
    // A sibling whose name only starts like the project is not inside it.
    let sibling = t.root.join("outer/inner-other");
    fs::create_dir_all(&sibling).unwrap();
    assert_eq!(
        project_registry::containing(&t.vault, &sibling)
            .unwrap()
            .map(|r| r.path),
        Some(outer)
    );
}

#[test]
fn a_saved_report_has_the_documented_fields() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "codex");
    let mut sent = input("ui-review", "codex");
    sent.outcome = Some("partial".into());
    sent.fix = Some("Read every file in the folder\nthen compare".into());
    let preview = skill_health::submit_at(&t.vault, &app, &sent, true, T0).unwrap();
    assert!(!preview.recorded);
    let saved = skill_health::submit_at(&t.vault, &app, &sent, false, T0).unwrap();
    assert!(saved.recorded);
    assert_eq!(
        saved.report, preview.report,
        "the preview is the saved report"
    );
    let report = saved.report;
    assert!(report.id.starts_with("hr1.") && report.id.len() == 4 + 64);
    assert_eq!(report.skill_id, "ui-review");
    let detail = t.vault.show("ui-review").unwrap();
    assert_eq!(report.skill_digest, detail.skill.content_hash);
    assert_eq!(report.agent, "codex");
    assert_eq!(report.project, app);
    assert_eq!(report.received_at, "2026-11-28T00:00:00Z");
    assert_eq!(report.outcome, "partial");
    assert_eq!(
        report.fix,
        Some(Some("Read every file in the folder\nthen compare".into()))
    );
    assert!(report.withheld.is_empty());
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 12);
    assert_eq!(saved.limits.field_chars, 600);
    assert_eq!(saved.limits.report_bytes, 3072);
    assert_eq!(saved.limits.per_skill_agent_day, 10);
    assert_eq!(saved.limits.retention_days, 90);
    // Without a fix the field is absent, and the default outcome is `failed`.
    let plain = t
        .submit(&app, &input("ui-review", "codex"), T0 + 1)
        .unwrap();
    assert_eq!(plain.outcome, "failed");
    assert!(serde_json::to_value(&plain).unwrap().get("fix").is_none());
    assert_eq!(
        skill_health::reports_at(&t.vault, T0 + 1).unwrap(),
        vec![report, plain]
    );
}

#[cfg(unix)]
#[test]
fn the_state_file_is_private_and_lives_beside_the_index_only() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    let project_before = fs::read_dir(&app).unwrap().count();
    let head = git_head(&t.vault.root);
    t.enable(&app, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let mode = fs::metadata(t.state_file()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(fs::read_dir(&app).unwrap().count(), project_before);
    assert_eq!(git_head(&t.vault.root), head);
    assert!(
        std::process::Command::new("git")
            .arg("-C")
            .arg(&t.vault.root)
            .args(["status", "--porcelain"])
            .output()
            .unwrap()
            .stdout
            .is_empty()
    );
}

fn git_head(root: &Path) -> Vec<u8> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap()
        .stdout
}

#[test]
fn h3_a_field_that_may_hold_a_secret_is_withheld_and_never_saved() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let mut sent = input("api-review", "claude");
    sent.happened = format!("It printed export API_TOKEN={SECRET} and stopped");
    sent.fix = Some(format!("Use password: {SECRET}"));
    let report = t.submit(&app, &sent, T0).unwrap();
    assert_eq!(report.happened, None);
    assert_eq!(report.fix, Some(None));
    assert_eq!(report.withheld, ["happened", "fix"]);
    assert_eq!(
        report.tried.as_deref(),
        Some("Ran the review on the endpoints")
    );
    let bytes = t.state_bytes().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains(SECRET));
    assert!(
        !bytes
            .windows(SECRET.len())
            .any(|window| window.eq_ignore_ascii_case(SECRET.as_bytes()))
    );
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["reports"][0]["happened"], serde_json::Value::Null);
    assert_eq!(saved["reports"][0]["fix"], serde_json::Value::Null);
    assert_eq!(
        saved["reports"][0]["withheld"],
        serde_json::json!(["happened", "fix"])
    );
    // The withheld report's identity does not depend on the secret.
    let mut other = sent.clone();
    other.happened = "It printed export API_TOKEN=Another_value_9876 and stopped".into();
    other.fix = Some("Use password: Another_value_9876".into());
    let preview = skill_health::submit_at(&t.vault, &app, &other, true, T0).unwrap();
    assert_eq!(preview.report.id, report.id);
}

/// 0.7 item 16: the A1 widening reaches agent-written report fields too.
#[test]
fn item16_a_cookie_pass_or_password_sentence_field_is_withheld() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let mut sent = input("api-review", "claude");
    sent.happened = format!("The password is {SECRET} and the login failed");
    sent.expected = format!("Run curl -b session={SECRET} against the server");
    sent.fix = Some(format!("Send the header Cookie: id={SECRET}"));
    let report = t.submit(&app, &sent, T0).unwrap();
    assert_eq!(report.withheld, ["expected", "happened", "fix"]);
    let text = String::from_utf8(t.state_bytes().unwrap()).unwrap();
    assert!(!text.contains(SECRET));
}

#[test]
fn h4_an_oversized_field_or_report_is_refused_and_the_file_is_unchanged() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let before = t.state_bytes().unwrap();

    let mut long = input("api-review", "claude");
    long.tried = "a".repeat(601);
    assert_eq!(code(t.submit(&app, &long, T0 + 1)), "REPORT_TOO_LARGE");
    // 600 characters of a two-byte letter are allowed in one field...
    let mut wide = input("api-review", "claude");
    wide.tried = "م".repeat(600);
    assert!(skill_health::submit_at(&t.vault, &app, &wide, true, T0 + 1).is_ok());
    // ...but three such fields exceed 3 KiB for the report.
    wide.expected = "م".repeat(600);
    wide.happened = "م".repeat(600);
    assert_eq!(code(t.submit(&app, &wide, T0 + 1)), "REPORT_TOO_LARGE");
    let mut fix = input("api-review", "claude");
    fix.fix = Some("b".repeat(601));
    assert_eq!(code(t.submit(&app, &fix, T0 + 1)), "REPORT_TOO_LARGE");
    assert_eq!(t.state_bytes().unwrap(), before);
}

#[test]
fn invalid_fields_and_unknown_skills_are_refused_without_a_write() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let before = t.state_bytes().unwrap();
    type Change = Box<dyn Fn(&mut ReportInput)>;
    let cases: Vec<(Change, &str)> = vec![
        (
            Box::new(|i| i.tried = String::new()),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.expected = " \n ".into()),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.happened = "bell\u{7}".into()),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.happened = "tab\there".into()),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.happened = "line\r\nend".into()),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.fix = Some(String::new())),
            "REPORT_FIELD_INVALID",
        ),
        (
            Box::new(|i| i.outcome = Some("broken".into())),
            "REPORT_FIELD_INVALID",
        ),
        (Box::new(|i| i.agent = "pi".into()), "REPORT_FIELD_INVALID"),
        (
            Box::new(|i| i.skill_id = "absent".into()),
            "SKILL_NOT_FOUND",
        ),
    ];
    for (change, expected) in cases {
        let mut sent = input("api-review", "claude");
        change(&mut sent);
        assert_eq!(code(t.submit(&app, &sent, T0)), expected, "{sent:?}");
    }
    assert_eq!(t.state_bytes().unwrap(), before);
    // A line break is allowed.
    let mut lines = input("api-review", "claude");
    lines.happened = "first\nsecond".into();
    t.submit(&app, &lines, T0).unwrap();
}

#[test]
fn h5_the_eleventh_report_in_24_hours_is_refused() {
    let t = Temp::new();
    let [app, web] = t.register(&["app", "web"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.enable(&web, "claude");
    t.enable(&app, "codex");
    for n in 0..10 {
        // The limit counts the skill and agent in every project.
        let project = if n % 2 == 0 { &app } else { &web };
        let mut sent = input("api-review", "claude");
        sent.tried = format!("Attempt {n}");
        t.submit(project, &sent, T0 + n).unwrap();
    }
    let before = t.state_bytes().unwrap();
    let mut eleventh = input("api-review", "claude");
    eleventh.tried = "Attempt 10".into();
    assert_eq!(
        code(t.submit(&app, &eleventh, T0 + 10)),
        "REPORT_LIMIT_REACHED"
    );
    assert_eq!(
        code(skill_health::submit_at(
            &t.vault,
            &app,
            &eleventh,
            true,
            T0 + 10
        )),
        "REPORT_LIMIT_REACHED"
    );
    assert_eq!(t.state_bytes().unwrap(), before);
    // Another skill, or another agent, has its own count.
    t.submit(&app, &input("ui-review", "claude"), T0 + 10)
        .unwrap();
    t.submit(&app, &input("api-review", "codex"), T0 + 10)
        .unwrap();
    // A day after the first report, one more fits.
    t.submit(&app, &eleventh, T0 + DAY).unwrap();
}

#[test]
fn the_same_report_at_the_same_second_is_saved_once() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let first = t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let before = t.state_bytes().unwrap();
    let again = t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    assert_eq!(again, first);
    assert_eq!(t.state_bytes().unwrap(), before);
}

#[test]
fn h8_lowering_to_zero_removes_only_that_project_and_agent() {
    let t = Temp::new();
    let [app, web] = t.register(&["app", "web"]).try_into().unwrap();
    for (project, agent) in [(&app, "claude"), (&app, "codex"), (&web, "claude")] {
        t.enable(project, agent);
        for n in 0..3 {
            let mut sent = input("api-review", agent);
            sent.tried = format!("{agent} attempt {n}");
            t.submit(project, &sent, T0 + n).unwrap();
        }
    }
    let preview = skill_health::preview_health_off_at(&t.vault, &app, "claude", T0 + 5).unwrap();
    assert_eq!((preview.level, preview.reports), (1, 3));
    assert!(preview.confirmation.starts_with("ho1."));
    assert_eq!(
        code(skill_health::confirm_health_off_at(
            &t.vault,
            &app,
            "claude",
            "ho1.wrong",
            T0 + 5
        )),
        "HEALTH_PREVIEW_CHANGED"
    );
    // A change after the preview invalidates its token.
    let mut late = input("ui-review", "claude");
    late.tried = "late".into();
    t.submit(&app, &late, T0 + 6).unwrap();
    assert_eq!(
        code(skill_health::confirm_health_off_at(
            &t.vault,
            &app,
            "claude",
            &preview.confirmation,
            T0 + 6
        )),
        "HEALTH_PREVIEW_CHANGED"
    );
    let preview = skill_health::preview_health_off_at(&t.vault, &app, "claude", T0 + 6).unwrap();
    assert_eq!(preview.reports, 4);
    let done = skill_health::confirm_health_off_at(
        &t.vault,
        &app,
        "claude",
        &preview.confirmation,
        T0 + 6,
    )
    .unwrap();
    assert_eq!(
        (done.level, done.removed_reports, done.changed),
        (0, 4, true)
    );
    assert_eq!(skill_health::level(&t.vault, &app, "claude").unwrap(), 0);
    assert_eq!(skill_health::level(&t.vault, &app, "codex").unwrap(), 1);
    assert_eq!(skill_health::level(&t.vault, &web, "claude").unwrap(), 1);
    let left = skill_health::reports_at(&t.vault, T0 + 6).unwrap();
    assert_eq!(left.len(), 6);
    assert!(
        left.iter()
            .all(|r| !(r.project == app && r.agent == "claude"))
    );
    // Lowering again finds nothing to do and writes nothing.
    let before = t.state_bytes();
    let preview = skill_health::preview_health_off_at(&t.vault, &app, "claude", T0 + 6).unwrap();
    assert_eq!((preview.level, preview.reports), (0, 0));
    let again = skill_health::confirm_health_off_at(
        &t.vault,
        &app,
        "claude",
        &preview.confirmation,
        T0 + 6,
    )
    .unwrap();
    assert!(!again.changed);
    assert_eq!(t.state_bytes(), before);
}

#[test]
fn lowering_to_zero_reports_the_number_of_reports_the_preview_showed() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let later = T0 + 30 * DAY;
    t.submit(&app, &input("ui-review", "claude"), later)
        .unwrap();
    // The first report is past the retention now and no longer shown.
    let now = T0 + 91 * DAY;
    let preview = skill_health::preview_health_off_at(&t.vault, &app, "claude", now).unwrap();
    assert_eq!(preview.reports, 1);
    let done =
        skill_health::confirm_health_off_at(&t.vault, &app, "claude", &preview.confirmation, now)
            .unwrap();
    assert_eq!(done.removed_reports, preview.reports);
    assert!(skill_health::reports_at(&t.vault, now).unwrap().is_empty());
}

#[test]
fn h9_reports_older_than_90_days_are_hidden_then_removed_at_the_next_write() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let old = t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let later = T0 + 90 * DAY;
    assert_eq!(
        skill_health::reports_at(&t.vault, later).unwrap(),
        vec![old.clone()]
    );
    let expired = later + 1;
    assert!(
        skill_health::reports_at(&t.vault, expired)
            .unwrap()
            .is_empty()
    );
    let saved = String::from_utf8(t.state_bytes().unwrap()).unwrap();
    assert!(saved.contains(&old.id), "a read writes nothing");
    let new = t
        .submit(&app, &input("ui-review", "claude"), expired)
        .unwrap();
    let saved = String::from_utf8(t.state_bytes().unwrap()).unwrap();
    assert!(!saved.contains(&old.id));
    assert!(saved.contains(&new.id));
}

#[test]
fn fifty_reports_are_kept_per_skill_and_the_oldest_goes_first() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    let mut ids = Vec::new();
    for n in 0..51 {
        let mut sent = input("api-review", "claude");
        sent.tried = format!("Attempt {n}");
        // One report a day stays under the daily limit.
        ids.push(t.submit(&app, &sent, T0 + n * DAY / 5).unwrap().id);
    }
    t.submit(&app, &input("ui-review", "claude"), T0 + 11 * DAY)
        .unwrap();
    let kept = skill_health::reports_at(&t.vault, T0 + 11 * DAY).unwrap();
    let api = kept
        .iter()
        .filter(|r| r.skill_id == "api-review")
        .map(|r| r.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(api, ids[1..]);
    assert_eq!(kept.len(), 51);
}

/// Write a state file by hand: `count` reports with `field` in each text
/// field, plus one report whose `tried` holds `pad` bytes. Returns its size.
fn crafted_state(t: &Temp, project: &Path, count: usize, field: &str, pad: usize) -> usize {
    let report = |n: usize, tried: &str| {
        serde_json::json!({
            "id": format!("hr1.{n:064x}"),
            "skill_id": format!("skill-{}", n / 40),
            "skill_digest": "blake3:0",
            "agent": "cursor",
            "project": project,
            "received_at": "2026-11-27T00:00:00Z",
            "outcome": "failed",
            "tried": tried, "expected": field, "happened": field, "fix": field,
            "withheld": []
        })
    };
    let mut reports = (0..count).map(|n| report(n, field)).collect::<Vec<_>>();
    reports.push(report(count, &"p".repeat(pad)));
    let state = serde_json::json!({
        "version": 1,
        "levels": [{"project": project, "agent": "claude", "level": 1}],
        "reports": reports,
    });
    let bytes = serde_json::to_vec(&state).unwrap();
    fs::write(t.state_file(), &bytes).unwrap();
    bytes.len()
}

#[test]
fn a_saved_field_that_a1_withholds_is_withheld_again_when_read() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    // The local file was edited, or written by a version with other rules.
    let mut saved: serde_json::Value = serde_json::from_slice(&t.state_bytes().unwrap()).unwrap();
    saved["reports"][0]["happened"] = format!("It printed password={SECRET}").into();
    saved["reports"][0]["fix"] = format!("Use password: {SECRET}").into();
    fs::write(t.state_file(), serde_json::to_vec(&saved).unwrap()).unwrap();
    let before = t.state_bytes();
    let health = skill_health::health_at(&t.vault, "api-review", true, T0 + 1).unwrap();
    let item = &health.reports.items[0];
    assert_eq!(item.withheld, ["happened", "fix"]);
    let text = item.text.as_ref().unwrap();
    assert_eq!(text.happened, None);
    assert_eq!(text.fix, Some(None));
    assert_eq!(
        text.tried.as_deref(),
        Some("Ran the review on the endpoints")
    );
    let json = serde_json::to_string(&health).unwrap();
    assert!(
        !json.to_lowercase().contains(&SECRET.to_lowercase()),
        "{json}"
    );
    let quiet = skill_health::health_at(&t.vault, "api-review", false, T0 + 1).unwrap();
    assert_eq!(quiet.reports.items[0].withheld, ["happened", "fix"]);
    assert_eq!(t.state_bytes(), before, "a read writes nothing");
}

#[test]
fn the_vault_and_file_size_limits_refuse_without_a_write() {
    const LIMIT: usize = 4 * 1024 * 1024;
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    crafted_state(&t, &app, 1999, "short", 1);
    let before = t.state_bytes().unwrap();
    assert_eq!(
        code(t.submit(&app, &input("api-review", "claude"), T0)),
        "REPORT_LIMIT_REACHED"
    );
    assert_eq!(t.state_bytes().unwrap(), before);

    // A file a little under 4 MiB takes a short report, not a large one.
    let field = "x".repeat(600);
    let base = crafted_state(&t, &app, 1000, &field, 0);
    crafted_state(&t, &app, 1000, &field, LIMIT - 1500 - base);
    let before = t.state_bytes().unwrap();
    assert_eq!(before.len(), LIMIT - 1500);
    let mut big = input("api-review", "claude");
    big.tried = "y".repeat(600);
    big.expected = "y".repeat(600);
    big.happened = "y".repeat(600);
    assert_eq!(code(t.submit(&app, &big, T0)), "REPORT_LIMIT_REACHED");
    assert_eq!(t.state_bytes().unwrap(), before);
    let mut small = input("api-review", "claude");
    small.tried = "ok".into();
    small.expected = "ok".into();
    small.happened = "ok".into();
    t.submit(&app, &small, T0).unwrap();
    assert!(t.state_bytes().unwrap().len() <= LIMIT);
}

#[test]
fn a_project_removed_from_the_registry_is_dropped_at_the_next_write() {
    let t = Temp::new();
    let [app, web] = t.register(&["app", "web"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.enable(&web, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let kept = t.submit(&web, &input("api-review", "claude"), T0).unwrap();
    t.register(&["web"]);
    // Removed means off at once, though the file is not written yet.
    assert_eq!(skill_health::level(&t.vault, &app, "claude").unwrap(), 0);
    assert_eq!(
        code(t.submit(&app, &input("ui-review", "claude"), T0 + 1)),
        "SKILL_HEALTH_OFF"
    );
    let saved = String::from_utf8(t.state_bytes().unwrap()).unwrap();
    assert!(saved.contains(&app.to_string_lossy().into_owned()));
    t.submit(&web, &input("ui-review", "claude"), T0 + 1)
        .unwrap();
    let saved = String::from_utf8(t.state_bytes().unwrap()).unwrap();
    assert!(!saved.contains(&format!("\"{}\"", app.to_string_lossy())));
    assert!(saved.contains(&kept.id));
    assert_eq!(skill_health::levels(&t.vault).unwrap().len(), 1);
}

#[test]
fn an_unreadable_state_file_is_reported_and_left_as_it_is() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    for content in [
        b"{not json".as_slice(),
        br#"{"version":2,"levels":[],"reports":[]}"#,
        br#"{"version":1,"levels":[],"reports":[],"extra":1}"#,
        br#"{"version":1,"levels":[{"project":"/x","agent":"pi","level":1}],"reports":[]}"#,
    ] {
        fs::write(t.state_file(), content).unwrap();
        for result in [
            t.submit(&app, &input("api-review", "claude"), T0)
                .map(|_| ()),
            skill_health::set_level(&t.vault, &app, "claude", 1, true).map(|_| ()),
            skill_health::reports(&t.vault).map(|_| ()),
        ] {
            assert_eq!(code(result), "REPORT_STATE_UNREADABLE");
        }
        assert_eq!(t.state_bytes().unwrap(), content);
    }
}

/// Cross-review of 17: health_at tests the four text fields again, but the
/// saved `withheld` list is still shown as it is in the
/// local file.
#[test]
fn a_saved_withheld_name_that_is_not_a_field_is_not_shown() {
    let t = Temp::new();
    let [app] = t.register(&["app"]).try_into().unwrap();
    t.enable(&app, "claude");
    t.submit(&app, &input("api-review", "claude"), T0).unwrap();
    let mut saved: serde_json::Value = serde_json::from_slice(&t.state_bytes().unwrap()).unwrap();
    saved["reports"][0]["withheld"] = serde_json::json!([format!("password={SECRET}")]);
    fs::write(t.state_file(), serde_json::to_vec(&saved).unwrap()).unwrap();
    let health = skill_health::health_at(&t.vault, "api-review", true, T0 + 1).unwrap();
    let json = serde_json::to_string(&health).unwrap();
    assert!(
        !json.to_lowercase().contains(&SECRET.to_lowercase()),
        "{json}"
    );
}

/// XR round 2 (17c): the other saved text of a report that health_at returns
/// (its id and project) is shown as it is in the local file.
#[test]
fn xr2_17c_saved_id_and_project_are_shown_unchecked() {
    let mut leaked = Vec::new();
    for field in ["id", "project"] {
        let t = Temp::new();
        let [app] = t.register(&["app"]).try_into().unwrap();
        t.enable(&app, "claude");
        t.submit(&app, &input("api-review", "claude"), T0).unwrap();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&t.state_bytes().unwrap()).unwrap();
        saved["reports"][0][field] = serde_json::json!(format!("password={SECRET}"));
        fs::write(t.state_file(), serde_json::to_vec(&saved).unwrap()).unwrap();
        match skill_health::health_at(&t.vault, "api-review", true, T0 + 1) {
            Ok(health) => {
                let json = serde_json::to_string(&health).unwrap();
                if json.to_lowercase().contains(&SECRET.to_lowercase()) {
                    leaked.push(field);
                }
            }
            Err(error) => eprintln!("{field}: {}", error.code),
        }
    }
    assert!(leaked.is_empty(), "shown as saved: {leaked:?}");
}
