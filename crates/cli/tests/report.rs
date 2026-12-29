//! 0.6 `kinana report` (SPEC §1.2; acceptance H1, H7, H12). No test here
//! starts an agent: the only executables on PATH are markers that record
//! being run, and a control test shows that a marker that runs is seen.
#[allow(dead_code)]
mod support;

use kinana_core::{ProjectRegistration, ProjectRegistry, project_registry, skill_health, vault};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use support::Sandbox;

struct Health {
    s: Sandbox,
    project: PathBuf,
}

impl Health {
    /// An initialized vault with one skill, `api`, and one registered
    /// project, `app`, at level 0 for every agent.
    fn new() -> Self {
        let s = Sandbox::new();
        s.initialize();
        let source = s.root.join("source-api");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\nname: api\ndescription: Review REST API contracts\n---\n# Review\nCompare contracts.\n",
        )
        .unwrap();
        assert!(
            s.run(&["add", source.to_str().unwrap(), "--json"])
                .status
                .success()
        );
        let project = s.root.join("app");
        fs::create_dir_all(project.join("src")).unwrap();
        let health = Self { s, project };
        health.register(std::slice::from_ref(&health.project));
        health
    }

    fn vault(&self) -> vault::Vault {
        vault::Vault::new(
            self.s.vault.clone(),
            kinana_core::state::index_path(&self.s.home).unwrap(),
        )
    }

    fn register(&self, projects: &[PathBuf]) {
        let registry = ProjectRegistry {
            version: 1,
            projects: projects
                .iter()
                .map(|path| ProjectRegistration {
                    path: path.clone(),
                    vault: self.s.vault.clone(),
                    vault_volume_uuid: None,
                })
                .collect(),
        };
        fs::write(
            project_registry::path(&self.vault()).unwrap(),
            toml::to_string_pretty(&registry).unwrap(),
        )
        .unwrap();
    }

    fn enable(&self, agent: &str) {
        skill_health::set_level(&self.vault(), &self.project, agent, 1, true).unwrap();
    }

    fn state_files(&self) -> Vec<PathBuf> {
        fs::read_dir(self.s.home.join(".kinana"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("skill-health-")
            })
            .collect()
    }

    fn state(&self) -> Option<Vec<u8>> {
        self.state_files()
            .first()
            .map(|path| fs::read(path).unwrap())
    }

    /// A PATH holding only marker executables, and the folder their marks go to.
    fn marker_path(&self) -> (PathBuf, PathBuf) {
        let bin = self.s.root.join("marker-bin");
        let marks = self.s.root.join("marks");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&marks).unwrap();
        #[cfg(unix)]
        for name in MARKERS {
            use std::os::unix::fs::PermissionsExt;
            let script = bin.join(name);
            fs::write(
                &script,
                // A shell redirection, not `touch`: the marker PATH holds
                // nothing else, so a mark must need no other program.
                format!("#!/bin/sh\n: > '{}/{name}'\nexit 1\n", marks.display()),
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        (bin, marks)
    }

    fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kinana"));
        command
            .current_dir(cwd)
            .env("HOME", &self.s.home)
            .env("USERPROFILE", &self.s.home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .arg("--vault")
            .arg(&self.s.vault)
            .args(args);
        command
    }

    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        self.command(cwd, args).output().unwrap()
    }

    /// `kinana report … --json`; the exit code and the JSON answer.
    fn report(&self, cwd: &Path, args: &[&str]) -> (i32, Value) {
        let mut all = vec!["report"];
        all.extend_from_slice(args);
        all.push("--json");
        let output = self.run(cwd, &all);
        let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "{error}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output.status.code().unwrap(), value)
    }
}

/// The programs a regression could start by name. Each one on the marker
/// PATH records that it ran, then fails.
const MARKERS: [&str; 12] = [
    "git",
    "claude",
    "codex",
    "cursor",
    "cursor-agent",
    "pi",
    "curl",
    "wget",
    "ssh",
    "node",
    "python3",
    "open",
];

/// The marks left so far, sorted.
fn marks_in(marks: &Path) -> Vec<String> {
    let mut found = fs::read_dir(marks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    found.sort();
    found
}

const FIELDS: [&str; 6] = [
    "--tried",
    "Ran the review",
    "--expected",
    "A list of mismatches",
    "--happened",
    "It stopped after one file",
];

/// `api --agent <agent>` and the three required fields; a field named in
/// `extra` replaces its default.
fn args<'a>(agent: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut all = vec!["api", "--agent", agent];
    for pair in FIELDS.chunks(2) {
        if !extra.contains(&pair[0]) {
            all.extend_from_slice(pair);
        }
    }
    all.extend_from_slice(extra);
    all
}

fn error_code(value: &Value) -> &str {
    value["error"]["code"].as_str().unwrap()
}

#[test]
fn h1_a_new_vault_refuses_with_skill_health_off_and_creates_no_state_file() {
    let h = Health::new();
    for cwd in [&h.project, &h.project.join("src"), &h.s.root] {
        for agent in ["claude", "codex", "cursor"] {
            let (exit, value) = h.report(cwd, &args(agent, &[]));
            assert_eq!(exit, 1);
            assert_eq!(error_code(&value), "SKILL_HEALTH_OFF");
            assert_eq!(value["error"]["reason_code"], "SKILL_HEALTH_OFF");
            assert!(value["error"]["message"].is_string());
        }
    }
    assert!(h.state_files().is_empty());
    // A preview answers the same and writes nothing either.
    let (exit, value) = h.report(&h.project, &args("claude", &["--dry-run"]));
    assert_eq!((exit, error_code(&value)), (1, "SKILL_HEALTH_OFF"));
    assert!(h.state_files().is_empty());
}

#[test]
fn a_report_is_saved_and_answered_as_documented() {
    let h = Health::new();
    h.enable("claude");
    let (exit, value) = h.report(
        &h.project.join("src"),
        &args(
            "claude",
            &["--fix", "Read the remaining files", "--outcome", "partial"],
        ),
    );
    assert_eq!(exit, 0, "{value}");
    assert_eq!(value["recorded"], true);
    let report = &value["report"];
    assert!(report["id"].as_str().unwrap().starts_with("hr1."));
    assert_eq!(report["skill_id"], "api");
    assert!(
        report["skill_digest"]
            .as_str()
            .unwrap()
            .starts_with("blake3:")
    );
    assert_eq!(report["agent"], "claude");
    assert_eq!(report["project"], h.project.to_str().unwrap());
    assert!(report["received_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(report["outcome"], "partial");
    assert_eq!(report["tried"], "Ran the review");
    assert_eq!(report["expected"], "A list of mismatches");
    assert_eq!(report["happened"], "It stopped after one file");
    assert_eq!(report["fix"], "Read the remaining files");
    assert_eq!(report["withheld"], serde_json::json!([]));
    assert_eq!(
        value["limits"],
        serde_json::json!({"field_chars":600,"report_bytes":3072,"per_skill_agent_day":10,"retention_days":90})
    );
    let saved: Value = serde_json::from_slice(&h.state().unwrap()).unwrap();
    assert_eq!(&saved["reports"][0], report);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&h.state_files()[0])
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Without --fix the field is absent, and the outcome defaults to failed.
    let (exit, value) = h.report(&h.project, &args("claude", &["--tried", "Again"]));
    assert_eq!(exit, 0);
    assert!(value["report"].get("fix").is_none());
    assert_eq!(value["report"]["outcome"], "failed");
    assert_eq!(value["report"]["tried"], "Again");
    // The text form names the report.
    let output = h.run(&h.project, &{
        let mut all = vec!["report"];
        all.extend(args("claude", &["--tried", "Text form"]));
        all
    });
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("Recorded report hr1."), "{text}");
}

#[test]
fn a_preview_returns_the_report_and_writes_nothing() {
    let h = Health::new();
    h.enable("codex");
    let before = h.state();
    let (exit, preview) = h.report(&h.project, &args("codex", &["--dry-run"]));
    assert_eq!(exit, 0);
    assert_eq!(preview["recorded"], false);
    assert_eq!(h.state(), before);
    let (_, saved) = h.report(&h.project, &args("codex", &[]));
    assert_eq!(saved["recorded"], true);
    assert_eq!(
        saved["report"]["skill_digest"],
        preview["report"]["skill_digest"]
    );
    assert_eq!(saved["report"]["tried"], preview["report"]["tried"]);
}

#[test]
fn refusals_use_exit_1_and_leave_the_state_file_unchanged() {
    let h = Health::new();
    h.enable("claude");
    h.report(&h.project, &args("claude", &[]));
    let before = h.state().unwrap();
    let long = "a".repeat(601);
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (args("pi", &[]), "REPORT_FIELD_INVALID"),
        (
            args("claude", &["--outcome", "broken"]),
            "REPORT_FIELD_INVALID",
        ),
        (args("claude", &["--tried", ""]), "REPORT_FIELD_INVALID"),
        (
            args("claude", &["--happened", "bell\u{7}"]),
            "REPORT_FIELD_INVALID",
        ),
        (args("claude", &["--fix", " "]), "REPORT_FIELD_INVALID"),
        (args("claude", &["--expected", &long]), "REPORT_TOO_LARGE"),
        (
            vec![
                "absent",
                "--agent",
                "claude",
                "--tried",
                "a",
                "--expected",
                "b",
                "--happened",
                "c",
            ],
            "SKILL_NOT_FOUND",
        ),
        (
            vec!["api", "--agent", "claude", "--tried", "a"],
            "INVALID_ARGUMENTS",
        ),
    ];
    for (input, expected) in cases {
        let (exit, value) = h.report(&h.project, &input);
        assert_eq!((exit, error_code(&value)), (1, expected), "{input:?}");
        assert_eq!(h.state().unwrap(), before);
    }
    // The eleventh report in a day.
    for n in 0..9 {
        let tried = format!("Attempt {n}");
        let (exit, _) = h.report(&h.project, &args("claude", &["--tried", &tried]));
        assert_eq!(exit, 0);
    }
    let full = h.state().unwrap();
    let (exit, value) = h.report(&h.project, &args("claude", &["--tried", "Attempt 10"]));
    assert_eq!((exit, error_code(&value)), (1, "REPORT_LIMIT_REACHED"));
    assert_eq!(h.state().unwrap(), full);
    // A damaged state file is reported and kept.
    fs::write(&h.state_files()[0], b"{damaged").unwrap();
    let (exit, value) = h.report(&h.project, &args("claude", &[]));
    assert_eq!((exit, error_code(&value)), (1, "REPORT_STATE_UNREADABLE"));
    assert_eq!(h.state().unwrap(), b"{damaged");
}

#[test]
fn h3_a_secret_in_a_field_is_withheld_end_to_end() {
    let h = Health::new();
    h.enable("cursor");
    let secret = ["Fixture", "cli", "secret", "4321"].join("_");
    let happened = format!("The output showed export API_TOKEN={secret}");
    let (exit, value) = h.report(&h.project, &args("cursor", &["--happened", &happened]));
    assert_eq!(exit, 0);
    assert_eq!(value["report"]["happened"], Value::Null);
    assert_eq!(value["report"]["withheld"], serde_json::json!(["happened"]));
    assert!(!value.to_string().contains(&secret));
    let state = h.state().unwrap();
    assert!(!String::from_utf8(state).unwrap().contains(&secret));
}

#[test]
fn h7_no_stdin_no_file_and_no_path_are_read() {
    let h = Health::new();
    h.enable("claude");
    // Standard input stays open and unread: the command neither waits on it
    // nor saves anything from it.
    let mut child = h
        .command(&h.project, &{
            let mut all = vec!["report"];
            all.extend(args("claude", &["--json"]));
            all
        })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"STDIN-MARKER-TEXT\n").unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            panic!("kinana report waited on standard input");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    drop(stdin);
    assert!(status.success());
    let output = child.wait_with_output().unwrap();
    assert!(!String::from_utf8_lossy(&output.stdout).contains("STDIN-MARKER"));
    assert!(
        !String::from_utf8(h.state().unwrap())
            .unwrap()
            .contains("STDIN-MARKER")
    );

    // A field naming a file is text: the file is not opened.
    fs::write(h.project.join("notes.txt"), "FILE-MARKER-TEXT").unwrap();
    let (exit, value) = h.report(&h.project, &args("claude", &["--happened", "notes.txt"]));
    assert_eq!(exit, 0);
    assert_eq!(value["report"]["happened"], "notes.txt");
    assert!(
        !String::from_utf8(h.state().unwrap())
            .unwrap()
            .contains("FILE-MARKER")
    );

    // There is no option for a path, a file, an attachment or stdin.
    let before = h.state().unwrap();
    let path = h.project.to_str().unwrap();
    for option in [
        vec!["--project", path],
        vec!["--path", path],
        vec!["--file", "notes.txt"],
        vec!["--attachment", "notes.txt"],
        vec!["--stdin"],
        vec!["-"],
    ] {
        let (exit, value) = h.report(&h.project, &args("claude", &option));
        assert_eq!(
            (exit, error_code(&value)),
            (1, "INVALID_ARGUMENTS"),
            "{option:?}"
        );
    }
    assert_eq!(h.state().unwrap(), before);

    // Outside every registered project the answer is SKILL_HEALTH_OFF, even
    // inside the vault or a project of another vault.
    for cwd in [h.s.root.clone(), h.s.vault.clone(), h.s.home.clone()] {
        let (exit, value) = h.report(&cwd, &args("claude", &[]));
        assert_eq!((exit, error_code(&value)), (1, "SKILL_HEALTH_OFF"));
    }
    assert_eq!(h.state().unwrap(), before);
}

#[test]
fn a_project_removed_from_the_registry_is_off() {
    let h = Health::new();
    h.enable("claude");
    assert_eq!(h.report(&h.project, &args("claude", &[])).0, 0);
    h.register(&[]);
    let (exit, value) = h.report(&h.project, &args("claude", &[]));
    assert_eq!((exit, error_code(&value)), (1, "SKILL_HEALTH_OFF"));
}

#[cfg(unix)]
#[test]
fn h12_report_starts_no_other_program() {
    let h = Health::new();
    h.enable("claude");
    let (bin, marks) = h.marker_path();
    let path = std::env::join_paths([bin]).unwrap();
    for extra in [vec!["--dry-run"], vec![]] {
        let mut all = vec!["report"];
        all.extend(args("claude", &extra));
        all.push("--json");
        let output = h
            .command(&h.project, &all)
            .env("PATH", &path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    // A refusal starts nothing either.
    let output = h
        .command(&h.s.root, &{
            let mut all = vec!["report"];
            all.extend(args("claude", &["--json"]));
            all
        })
        .env("PATH", &path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    // `show` runs C18 (`agent_load`): the same check applies (review, §7).
    let output = h
        .command(&h.project, &["show", "api", "--json"])
        .env("PATH", &path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        shown["agent_load"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()),
        "{shown}"
    );
    let started = marks_in(&marks);
    assert!(started.is_empty(), "started: {started:?}");
}

/// The control for H12 and H10 (independent review, §7): the marker check is
/// evidence only if it sees a program that does run. Every marker, started
/// by name under the same PATH the checks use, leaves its mark; and so does
/// `git` when Kinana itself starts it (`add` commits to the vault).
#[cfg(unix)]
#[test]
fn h12_control_the_marker_check_sees_a_program_that_runs() {
    let h = Health::new();
    let (bin, marks) = h.marker_path();
    for name in MARKERS {
        let status = Command::new(name)
            .env_clear()
            .env("PATH", &bin)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1), "{name}");
    }
    let mut expected = MARKERS.map(String::from).to_vec();
    expected.sort();
    assert_eq!(marks_in(&marks), expected, "a marker ran and left no mark");
    for name in MARKERS {
        fs::remove_file(marks.join(name)).unwrap();
    }
    let source = h.s.root.join("source-forms");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: forms\ndescription: Build accessible forms\n---\n# Forms\nLabel inputs.\n",
    )
    .unwrap();
    let output = h
        .command(&h.s.root, &["add", source.to_str().unwrap(), "--json"])
        .env("PATH", &bin)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "add succeeded without git: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(marks_in(&marks), ["git"], "Kinana started git unseen");
}

/// Review §1 (owner, 2026-11-28): after an upgrade from the 0.1.0 beta,
/// `report` and `health` build no index. Only commands that write anyway,
/// and the app, build it. Here the beta's `index.db` is there and this
/// version's is not; health, a preview and every refusal leave the vault and
/// the state folder byte for byte as they were, and a saved report changes
/// the skill health file and nothing else there.
#[test]
fn report_and_health_build_no_index_after_the_beta_upgrade() {
    let h = Health::new();
    h.enable("claude");
    let state = h.s.home.join(".kinana");
    support::as_left_by_the_beta(&state);
    assert!(!state.join("index-v2.db").exists());
    let snapshot = || {
        (
            support::snapshot(&h.s.vault),
            support::snapshot(&state),
            support::snapshot(&h.project),
        )
    };
    let before = snapshot();
    let state_file = h.state_files()[0].clone();
    let unchanged = |what: &str| {
        assert!(
            snapshot() == before,
            "{what} wrote to the vault or the state"
        );
    };
    for extra in [&[][..], &["--text"][..]] {
        let mut all = vec!["health", "api"];
        all.extend_from_slice(extra);
        all.push("--json");
        let output = h.run(&h.project, &all);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        unchanged("health");
    }
    let (code, _) = h.report(&h.project, &args("claude", &["--dry-run"]));
    assert_eq!(code, 0);
    unchanged("a preview");
    let (code, value) = h.report(&h.s.root, &args("claude", &[]));
    assert_eq!((code, error_code(&value)), (1, "SKILL_HEALTH_OFF"));
    unchanged("SKILL_HEALTH_OFF");
    let (code, value) = h.report(&h.project, &args("codex", &[]));
    assert_eq!((code, error_code(&value)), (1, "SKILL_HEALTH_OFF"));
    unchanged("SKILL_HEALTH_OFF for an agent at level 0");
    let (code, value) = h.report(&h.project, &args("claude", &["--tried", "a\u{7}b"]));
    assert_eq!((code, error_code(&value)), (1, "REPORT_FIELD_INVALID"));
    unchanged("REPORT_FIELD_INVALID");

    let (code, value) = h.report(&h.project, &args("claude", &[]));
    assert_eq!(code, 0, "{value}");
    let after = snapshot();
    assert!(after.0 == before.0, "report wrote to the vault");
    assert!(after.2 == before.2, "report wrote to the project");
    let name = state_file.file_name().unwrap();
    let others = |files: &[(PathBuf, Vec<u8>)]| {
        files
            .iter()
            .filter(|(path, _)| path.as_os_str() != name)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(
        others(&after.1) == others(&before.1),
        "report changed the state folder beyond its own file: {:?}",
        after.1.iter().map(|(path, _)| path).collect::<Vec<_>>()
    );
    assert_ne!(
        fs::read(&state_file).unwrap(),
        before
            .1
            .iter()
            .find(|(p, _)| p.as_os_str() == name)
            .unwrap()
            .1
    );
    assert!(!state.join("index-v2.db").exists());
}

/// Review §3 (owner, 2026-11-28): two agents reporting at the same moment
/// both keep every report, and a reader alongside them always finds the
/// state file (never absent between two renames, never half written).
#[test]
fn two_concurrent_reporters_lose_nothing_and_a_reader_always_finds_the_file() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let h = Health::new();
    h.enable("claude");
    skill_health::set_level(&h.vault(), &h.project, "codex", 1, true).unwrap();
    let done = AtomicBool::new(false);
    let (failures, reads) = std::thread::scope(|scope| {
        let writers = ["claude", "codex"].map(|agent| {
            let h = &h;
            scope.spawn(move || {
                let mut failures = vec![];
                for round in 0..skill_health::PER_SKILL_AGENT_DAY {
                    let tried = format!("Run {round} by {agent}");
                    let (code, value) = h.report(&h.project, &args(agent, &["--tried", &tried]));
                    if code != 0 {
                        failures.push(format!("{agent} round {round}: {}", error_code(&value)));
                    }
                }
                failures
            })
        });
        // Stops when the writers stop, whatever they found.
        let reader = scope.spawn(|| {
            let mut reads = vec![];
            while !done.load(Ordering::SeqCst) {
                let output = h.run(&h.project, &["health", "api", "--json"]);
                let value: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
                if output.status.code() != Some(0) {
                    eprintln!("read: {}", String::from_utf8_lossy(&output.stdout));
                }
                reads.push((
                    output.status.code(),
                    value["levels"].as_array().map(Vec::len),
                ));
            }
            reads
        });
        let failures = writers
            .into_iter()
            .flat_map(|writer| writer.join().unwrap())
            .collect::<Vec<_>>();
        done.store(true, Ordering::SeqCst);
        (failures, reader.join().unwrap())
    });
    assert!(failures.is_empty(), "reports refused: {failures:?}");
    assert!(!reads.is_empty());
    let missed = reads
        .iter()
        .filter(|read| **read != (Some(0), Some(2)))
        .collect::<Vec<_>>();
    assert!(
        missed.is_empty(),
        "{} of {} reads found no state: {missed:?}",
        missed.len(),
        reads.len()
    );
    let output = h.run(&h.project, &["health", "api", "--json"]);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        value["reports"]["total"],
        2 * skill_health::PER_SKILL_AGENT_DAY,
        "a report was lost"
    );
}

/// The router points agents to this help (owner's option هـ); it must carry
/// the three instructions word for word, however clap lays out the lines.
#[test]
fn report_help_carries_the_router_instructions_verbatim() {
    let h = Health::new();
    let required = [
        "Fields: --tried, --expected and --happened are required; --fix and --outcome are optional.",
        "Short facts only, never the request or file contents.",
        "If the answer is SKILL_HEALTH_OFF, stop reporting.",
    ];
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for flag in ["--help", "-h"] {
        let output = h.run(&h.s.root, &["report", flag]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        for sentence in required {
            assert!(
                text.contains(sentence),
                "{flag} lost a line: {sentence}\n{text}"
            );
            assert!(plain(&text).contains(sentence));
        }
        let output = h.run(&h.s.root, &["report", flag, "--json"]);
        let help: Value = serde_json::from_slice(&output.stdout).unwrap();
        for sentence in required {
            assert!(help["help"].as_str().unwrap().contains(sentence));
        }
    }
    let output = h.run(&h.s.root, &["help", "report"]);
    let text = String::from_utf8(output.stdout).unwrap();
    for sentence in required {
        assert!(text.contains(sentence));
    }
}

/// H10 (0.6 item 6): `kinana health` writes nothing. The vault, the state
/// directory (index, skill health file, everything else) and the project are
/// byte for byte the same before and after, with and without `--text`, and
/// no other program is started.
#[test]
fn h10_health_writes_nothing_and_starts_no_program() {
    let h = Health::new();
    h.enable("claude");
    let (code, _) = h.report(&h.project, &args("claude", &[]));
    assert_eq!(code, 0);
    let before = (
        support::snapshot(&h.s.vault),
        support::snapshot(&h.s.home),
        support::snapshot(&h.project),
    );
    let (bin, marks) = h.marker_path();
    for extra in [&[][..], &["--text"][..]] {
        let mut all = vec!["health", "api"];
        all.extend_from_slice(extra);
        all.push("--json");
        let output = h
            .command(&h.project, &all)
            .env("PATH", &bin)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["reports"]["total"], 1);
        assert_eq!(
            value["reports"]["items"][0].get("tried").is_some(),
            !extra.is_empty()
        );
    }
    let after = (
        support::snapshot(&h.s.vault),
        support::snapshot(&h.s.home),
        support::snapshot(&h.project),
    );
    assert!(before == after, "kinana health changed a file");
    assert_eq!(marks_in(&marks), Vec::<String>::new(), "a program ran");
}
