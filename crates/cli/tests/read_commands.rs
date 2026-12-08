//! Commands that write nothing do not build or write the index (owner,
//! 2026-11-30, 0.7 items 4 and 4b; the table of every command is
//! docs/0.7-read-commands.md). The first test covers `list`, `search`,
//! `show` and the commands that share their path; the tests after it cover
//! `doctor`, `outdated`, `health` and every preview, unconfirmed or with
//! `--dry-run`, and `scan`, which still builds the index. Each command runs as text and as JSON against four states
//! of the index, and the whole sandbox (this version's index, the beta's
//! index, every local state file, the vault with `.git`, the sources and the
//! project) has the same fingerprint before and after: every path, its kind,
//! size, modification time and BLAKE3 of its content. A directory's
//! modification time also catches a file created and removed again, such as
//! a SQLite journal.
//!
//! 1. The index is current.
//! 2. Only the 0.1.0 beta's `index.db` exists (the upgrade case, where a read
//!    command used to build `index-v2.db`).
//! 3. `index-v2.db` exists with another vault's rows and none of this one,
//!    while the beta's file has this vault's rows (it used to be rebuilt).
//! 4. No index at all.
//!
//! In states 2 and 3 the answers are the ones of state 1, byte for byte; in
//! state 4 a search answers `INDEX_MISSING` as before. The skipped
//! classification (F5) and the redacted audit evidence (A1) are read, never
//! deleted or rewritten.
#[allow(dead_code)]
mod support;

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::SystemTime;
use support::{Sandbox, as_left_by_the_beta};

#[derive(Debug, PartialEq)]
struct Entry {
    path: PathBuf,
    kind: &'static str,
    size: u64,
    modified: Option<SystemTime>,
    content: String,
}

fn fingerprint(root: &Path) -> Vec<Entry> {
    fn walk(base: &Path, path: &Path, out: &mut Vec<Entry>) {
        let mut entries = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            let metadata = fs::symlink_metadata(&path).unwrap();
            let (kind, content) = if metadata.file_type().is_symlink() {
                (
                    "symlink",
                    fs::read_link(&path).unwrap().display().to_string(),
                )
            } else if metadata.is_dir() {
                ("dir", String::new())
            } else {
                (
                    "file",
                    blake3::hash(&fs::read(&path).unwrap()).to_hex().to_string(),
                )
            };
            out.push(Entry {
                path: path.strip_prefix(base).unwrap().to_path_buf(),
                kind,
                size: metadata.len(),
                modified: metadata.modified().ok(),
                content,
            });
            if kind == "dir" {
                walk(base, &path, out);
            }
        }
    }
    let metadata = fs::symlink_metadata(root).unwrap();
    let mut out = vec![Entry {
        path: PathBuf::new(),
        kind: "dir",
        size: metadata.len(),
        modified: metadata.modified().ok(),
        content: String::new(),
    }];
    walk(root, root, &mut out);
    out
}

/// The first difference, by path, for the failure message.
fn difference(before: &[Entry], after: &[Entry]) -> String {
    for entry in after {
        match before.iter().find(|old| old.path == entry.path) {
            None => return format!("created {}", entry.path.display()),
            Some(old) if old != entry => return format!("changed {}", entry.path.display()),
            Some(_) => {}
        }
    }
    for entry in before {
        if !after.iter().any(|new| new.path == entry.path) {
            return format!("removed {}", entry.path.display());
        }
    }
    "no difference".into()
}

fn source(s: &Sandbox, id: &str, body: &str) -> PathBuf {
    let source = s.root.join(format!("source-{id}"));
    fs::create_dir(&source).unwrap();
    fs::write(source.join("SKILL.md"), body).unwrap();
    source
}

fn succeed(s: &Sandbox, args: &[&str]) {
    let output = s.run(&[args, &["--json"]].concat());
    assert!(
        output.status.success(),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const SECRET: &str = "Fixture_key_1234";

struct Setup {
    s: Sandbox,
    state: PathBuf,
    project: PathBuf,
    commands: Vec<Vec<String>>,
}

/// A vault with three skills, one of them with an API key on a line the audit
/// reports (A1), a bundle, a project, and a skipped classification (F5).
fn setup() -> Setup {
    let s = Sandbox::new();
    s.initialize();
    for (id, body) in [
        (
            "api",
            "---\nname: api\ndescription: Review REST API contracts\n---\n# Review\nCompare contracts.\n"
                .to_string(),
        ),
        (
            "forms",
            "---\nname: forms\ndescription: Build accessible forms\n---\n# Forms\nLabel fields.\n"
                .to_string(),
        ),
        (
            "keyed",
            format!(
                "---\nname: keyed\ndescription: Call the status endpoint\n---\n# Status\ncurl -H 'X-Api-Key: {SECRET}' https://example.com\n"
            ),
        ),
    ] {
        let path = source(&s, id, &body);
        let mut args = vec!["add", path.to_str().unwrap()];
        if id == "keyed" {
            args.push("--allow-risky");
        }
        succeed(&s, &args);
    }
    let bundle = s.root.join("bundle.toml");
    fs::write(
        &bundle,
        "name = \"api-kit\"\ntitle = \"API kit\"\nagents = [\"claude\"]\n[[skills]]\nid = \"api\"\nrole = \"primary\"\ngroup = \"contracts\"\n[[skills]]\nid = \"forms\"\nrole = \"secondary\"\ngroup = \"contracts\"\n",
    )
    .unwrap();
    succeed(
        &s,
        &["bundle", "create", "--file", bundle.to_str().unwrap()],
    );
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("package.json"), "{\"name\":\"app\"}\n").unwrap();

    // F5: the record a skipped classification leaves beside the index.
    let state = s.home.join(".kinana");
    let scope = blake3::hash(
        s.vault
            .canonicalize()
            .unwrap()
            .as_os_str()
            .as_encoded_bytes(),
    );
    let history = state.join(format!("classification-skipped-{scope}.json"));
    fs::write(
        &history,
        r#"{"api":{"agent":"claude","reason_code":"AGENT_REFUSED","skipped_at":"2026-11-28T00:00:00Z"}}"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&history, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(skipped(&s).unwrap().reason_code, "AGENT_REFUSED");

    let project_arg = project.to_str().unwrap().to_string();
    let mut commands = Vec::new();
    for command in [
        vec!["list"],
        vec!["list", "--query", "contracts"],
        vec!["list", "--brief"],
        vec!["search", "contracts"],
        vec!["search", "status endpoint"],
        vec!["show", "api"],
        vec!["show", "keyed"],
        vec!["suggest", "--project", &project_arg],
        vec!["status"],
        vec!["groups"],
        vec!["bundle", "list"],
        vec!["bundle", "show", "api-kit"],
    ] {
        let command = command.into_iter().map(String::from).collect::<Vec<_>>();
        commands.push(command.clone());
        commands.push([command, vec!["--json".to_string()]].concat());
    }
    Setup {
        s,
        state,
        project,
        commands,
    }
}

fn skipped(s: &Sandbox) -> Option<kinana_core::classification_history::Skipped> {
    let vault = kinana_core::vault::Vault::new(
        s.vault.clone(),
        kinana_core::state::index_path(&s.home).unwrap(),
    );
    kinana_core::classification_history::skipped(&vault, "api").unwrap()
}

/// Every command, each checked against the fingerprint taken just before it.
fn run_all(setup: &Setup, case: &str) -> Vec<Output> {
    setup
        .commands
        .iter()
        .map(|command| {
            let args = command.iter().map(String::as_str).collect::<Vec<_>>();
            let before = fingerprint(&setup.s.root);
            let output = setup.s.run(&args);
            let after = fingerprint(&setup.s.root);
            assert!(
                before == after,
                "{case}: `{}` wrote: {}",
                args.join(" "),
                difference(&before, &after)
            );
            output
        })
        .collect()
}

fn searches(command: &[String]) -> bool {
    command[0] == "search" || command.iter().any(|arg| arg == "--query")
}

#[test]
fn list_search_and_show_write_nothing_in_any_state_of_the_index() {
    let setup = setup();
    let s = &setup.s;
    let index = setup.state.join("index-v2.db");
    let beta = setup.state.join("index.db");

    // 1. The index is current.
    let current = run_all(&setup, "index current");
    for (command, output) in setup.commands.iter().zip(&current) {
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{command:?}: {output:?}"
        );
    }
    let json = |output: &Output| serde_json::from_slice::<Value>(&output.stdout).unwrap();
    let position = |args: &[&str]| {
        setup
            .commands
            .iter()
            .position(|command| command == args)
            .unwrap()
    };
    let found = json(&current[position(&["search", "contracts", "--json"])]);
    let ids = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["api"]);
    assert_eq!(
        json(&current[position(&["list", "--json"])])
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // A1: the audit evidence `show` returns names the secret finding and
    // withholds the key.
    let audit = json(&current[position(&["show", "keyed", "--json"])])["metadata"]["audit"].clone();
    assert!(
        audit["details"]
            .as_array()
            .unwrap()
            .iter()
            .any(|detail| detail["rule"] == "secrets"),
        "{audit}"
    );
    assert!(
        !audit
            .to_string()
            .to_lowercase()
            .contains(&SECRET.to_lowercase()),
        "{audit}"
    );

    // 2. After the upgrade from the beta: only its `index.db`.
    as_left_by_the_beta(&setup.state);
    assert!(!index.exists());
    let upgraded = run_all(&setup, "only the beta's index");
    assert!(!index.exists(), "a read command built this version's index");
    for ((command, expected), output) in setup.commands.iter().zip(&current).zip(&upgraded) {
        assert_eq!(output, expected, "only the beta's index: {command:?}");
    }

    // 3. This version's index holds another vault's rows and none of this one.
    let other = s.root.join("other-vault");
    let other_source = source(
        s,
        "other",
        "---\nname: other\ndescription: Check API contracts twice\n---\n# Other\nText.\n",
    );
    for args in [
        vec!["init", "--json"],
        vec!["add", other_source.to_str().unwrap(), "--json"],
    ] {
        // `Sandbox::run` names the first vault; this is the same HOME.
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &s.home)
            .env("USERPROFILE", &s.home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .arg("--vault")
            .arg(&other)
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    assert!(index.exists() && beta.exists());
    let shared = run_all(&setup, "no rows for this vault");
    for ((command, expected), output) in setup.commands.iter().zip(&current).zip(&shared) {
        assert_eq!(output, expected, "no rows for this vault: {command:?}");
    }

    // 4. No index at all: a search reports it, as before; the rest answer
    // from the files as in state 1.
    fs::remove_file(&index).unwrap();
    fs::remove_file(&beta).unwrap();
    let missing = run_all(&setup, "no index");
    for ((command, expected), output) in setup.commands.iter().zip(&current).zip(&missing) {
        if searches(command) {
            assert_eq!(output.status.code(), Some(1), "{command:?}: {output:?}");
            if command.iter().any(|arg| arg == "--json") {
                assert_eq!(json(output)["error"]["code"], "INDEX_MISSING");
            }
        } else {
            assert_eq!(output, expected, "no index: {command:?}");
        }
    }
    assert!(!index.exists() && !beta.exists());

    // F5: every read left the skipped classification as it was.
    assert_eq!(skipped(s).unwrap().reason_code, "AGENT_REFUSED");
    // The project was only read.
    assert_eq!(
        fs::read_dir(&setup.project).unwrap().count(),
        1,
        "the project gained a file"
    );
}

// ---------------------------------------------------------------------------
// Every other command that writes nothing (owner, 2026-11-30, 0.7 item 4b):
// `doctor`, `outdated`, `health`, and every preview a mutating command shows,
// unconfirmed or with `--dry-run`. The table of all commands is
// docs/0.7-read-commands.md. Each command runs as text and as JSON in the
// same four states of the index as above; every write is collected, so a run
// on code that still builds the index names every command that did.
// ---------------------------------------------------------------------------

/// What the answers in states 2 and 3 are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    /// Byte for byte those of state 1: the command used to build the index
    /// first and now answers from memory as after that build.
    AsBuilt,
    /// As `AsBuilt`, except the preview token, which binds the index file's
    /// bytes (`refresh-audit`): a file that does not exist yet cannot be bound.
    AsBuiltButToken,
    /// A `--dry-run` preview never built the index and its code is
    /// unchanged; its answers are recorded, and checked where it matters.
    Unchanged,
}

struct Case {
    args: Vec<String>,
    answer: Answer,
}

fn case(args: &[&str], answer: Answer) -> Case {
    Case {
        args: args.iter().map(|arg| arg.to_string()).collect(),
        answer,
    }
}

/// Every path whose entry differs, was created or was removed.
fn changes(before: &[Entry], after: &[Entry]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in after {
        match before.iter().find(|old| old.path == entry.path) {
            Some(old) if old == entry => {}
            _ => paths.push(entry.path.clone()),
        }
    }
    for entry in before {
        if !after.iter().any(|new| new.path == entry.path) {
            paths.push(entry.path.clone());
        }
    }
    paths
}

/// The two index files' bytes, or their absence.
fn saved_index(s: &Sandbox) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    ["index-v2.db", "index.db"]
        .map(|name| {
            let path = s.home.join(".kinana").join(name);
            let bytes = fs::read(&path).ok();
            (path, bytes)
        })
        .to_vec()
}

/// Puts the index files back as they were, so that the commands after one
/// that wrote still run in the state under test.
fn restore_index(saved: &[(PathBuf, Option<Vec<u8>>)]) {
    for (path, bytes) in saved {
        match bytes {
            Some(bytes) => fs::write(path, bytes).unwrap(),
            None => {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// Each case as text, then as JSON. Any write is recorded in `violations`:
/// none of these commands writes anything. (`classify` takes the state lease
/// before it counts the batch: a lock on the existing `~/.kinana-write.lock`,
/// which changes no byte, size or time.)
fn run_cases(
    s: &Sandbox,
    cases: &[Case],
    state: &str,
    violations: &mut Vec<String>,
) -> Vec<[Output; 2]> {
    cases
        .iter()
        .map(|case| {
            let mut run = |json: bool| {
                let mut args = case.args.iter().map(String::as_str).collect::<Vec<_>>();
                if json {
                    args.push("--json");
                }
                let saved = saved_index(s);
                let before = fingerprint(&s.root);
                let output = s.run(&args);
                let after = fingerprint(&s.root);
                let wrote = changes(&before, &after)
                    .into_iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>();
                if !wrote.is_empty() {
                    violations.push(format!("{state}: `{}` wrote {wrote:?}", args.join(" ")));
                    restore_index(&saved);
                }
                output
            };
            [run(false), run(true)]
        })
        .collect()
}

/// The answer with the preview token of this state replaced.
fn masked(outputs: &[Output; 2]) -> [(Option<i32>, String, String); 2] {
    let token = serde_json::from_slice::<Value>(&outputs[1].stdout)
        .ok()
        .and_then(|value| value["preview_token"].as_str().map(str::to_owned))
        .filter(|token| !token.is_empty());
    let mask = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes).into_owned();
        match &token {
            Some(token) => text.replace(token, "<token>"),
            None => text,
        }
    };
    [0, 1].map(|i| {
        (
            outputs[i].status.code(),
            mask(&outputs[i].stdout),
            mask(&outputs[i].stderr),
        )
    })
}

fn error_code(output: &Output) -> String {
    serde_json::from_slice::<Value>(&output.stdout)
        .ok()
        .and_then(|value| value["error"]["code"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A second vault whose rows are the only ones in `index-v2.db`.
fn add_other_vault(s: &Sandbox) {
    let other = s.root.join("other-vault");
    let other_source = source(
        s,
        "other",
        "---\nname: other\ndescription: Check API contracts twice\n---\n# Other\nText.\n",
    );
    for args in [
        vec!["init", "--json"],
        vec!["add", other_source.to_str().unwrap(), "--json"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &s.home)
            .env("USERPROFILE", &s.home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .arg("--vault")
            .arg(&other)
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

/// The cases in the four states of the index, in order. Answers are checked
/// here; the caller checks what is specific to its commands.
fn in_four_states(setup: &Setup, cases: &[Case]) -> [Vec<[Output; 2]>; 4] {
    let s = &setup.s;
    let index = setup.state.join("index-v2.db");
    let beta = setup.state.join("index.db");
    let mut violations = Vec::new();

    let current = run_cases(s, cases, "index current", &mut violations);
    as_left_by_the_beta(&setup.state);
    let upgraded = run_cases(s, cases, "only the beta's index", &mut violations);
    let upgraded_built = index.exists();
    add_other_vault(s);
    assert!(index.exists() && beta.exists());
    let shared = run_cases(s, cases, "no rows for this vault", &mut violations);
    fs::remove_file(&index).unwrap();
    fs::remove_file(&beta).unwrap();
    let missing = run_cases(s, cases, "no index", &mut violations);

    assert!(
        violations.is_empty(),
        "{} command runs wrote:\n{}",
        violations.len(),
        violations.join("\n")
    );
    assert!(!upgraded_built, "a command built this version's index");
    for (state, outputs) in [
        ("only the beta's index", &upgraded),
        ("no rows for this vault", &shared),
    ] {
        for ((case, expected), output) in cases.iter().zip(&current).zip(outputs) {
            match case.answer {
                Answer::AsBuilt => assert_eq!(output, expected, "{state}: {:?}", case.args),
                Answer::AsBuiltButToken => {
                    assert_eq!(masked(output), masked(expected), "{state}: {:?}", case.args)
                }
                Answer::Unchanged => {}
            }
        }
    }
    // F5: the skipped classification was read, never rewritten.
    assert_eq!(skipped(s).unwrap().reason_code, "AGENT_REFUSED");
    [current, upgraded, shared, missing]
}

/// Two projects for `adopt`, each holding a byte-identical copy of one of
/// the vault's skills: `api`, and the risky `keyed` (A2: adopting an
/// identical copy of a risky skill is a risky activation).
fn adoption_projects(setup: &Setup) -> (String, String) {
    let mut paths = Vec::new();
    for (name, id) in [("adopt-clean", "api"), ("adopt-risky", "keyed")] {
        let project = setup.s.root.join(name);
        let target = project.join(".claude/skills").join(id);
        fs::create_dir_all(&target).unwrap();
        support::copy_tree(&setup.s.vault.join("skills").join(id), &target);
        paths.push(project.to_str().unwrap().to_string());
    }
    (paths.remove(0), paths.remove(0))
}

fn position(cases: &[Case], args: &[&str]) -> usize {
    cases
        .iter()
        .position(|case| case.args == args)
        .unwrap_or_else(|| panic!("no case {args:?}"))
}

#[test]
fn doctor_outdated_and_unconfirmed_previews_write_no_index_in_any_state() {
    let setup = setup();
    let (clean, risky) = adoption_projects(&setup);
    use Answer::*;
    let cases = vec![
        case(&["health", "api"], AsBuilt),
        case(&["health", "keyed", "--text"], AsBuilt),
        case(&["doctor"], AsBuilt),
        case(&["doctor", "--repair"], AsBuilt),
        case(&["outdated"], AsBuilt),
        case(&["review", "api"], AsBuilt),
        case(&["review", "api", "forms", "--accept"], AsBuilt),
        case(&["refresh-audit"], AsBuiltButToken),
        case(&["update", "api"], AsBuilt),
        case(
            &["adopt", "--project", &clean, "--agent", "claude"],
            AsBuilt,
        ),
        case(
            &["adopt", "--project", &risky, "--agent", "claude"],
            AsBuilt,
        ),
        case(&["classify", "--all", "--agent", "keywords"], AsBuilt),
        case(
            &["classify", "api", "forms", "--agent", "keywords"],
            AsBuilt,
        ),
        case(&["migrate"], AsBuilt),
        case(&["migrate", "--rollback"], AsBuilt),
    ];
    let [current, upgraded, shared, missing] = in_four_states(&setup, &cases);

    let json = |output: &Output| serde_json::from_slice::<Value>(&output.stdout).unwrap();
    // `doctor` answers as after the build, healthy, in states 1 to 3; with
    // no index at all it reports it, as before.
    let doctor = position(&cases, &["doctor"]);
    for (state, outputs) in [
        ("current", &current),
        ("beta", &upgraded),
        ("shared", &shared),
    ] {
        let report = json(&outputs[doctor][1]);
        assert_eq!(report["healthy"], true, "{state}: {report}");
        assert_eq!(outputs[doctor][1].status.code(), Some(0), "{state}");
    }
    let report = json(&missing[doctor][1]);
    let index_check = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == "index")
        .unwrap()
        .clone();
    assert_eq!(index_check["passed"], false, "{report}");
    assert_eq!(missing[doctor][1].status.code(), Some(1));

    // The `adopt` preview: a clean copy asks for --yes, a risky one stops at
    // the A2 gate (exit 2), in states 1 to 3 alike; with no index at all the
    // activation cache is missing, as before.
    let adopt_clean = position(&cases, &["adopt", "--project", &clean, "--agent", "claude"]);
    let adopt_risky = position(&cases, &["adopt", "--project", &risky, "--agent", "claude"]);
    for outputs in [&current, &upgraded, &shared] {
        assert_eq!(outputs[adopt_clean][1].status.code(), Some(2));
        assert_eq!(
            error_code(&outputs[adopt_clean][1]),
            "ADOPT_CONFIRMATION_REQUIRED"
        );
        assert_eq!(outputs[adopt_risky][1].status.code(), Some(2));
        assert_eq!(
            error_code(&outputs[adopt_risky][1]),
            "RISKY_ACTIVATION_REQUIRES_CONFIRMATION"
        );
    }
    for index in [adopt_clean, adopt_risky] {
        assert_eq!(error_code(&missing[index][1]), "INDEX_MISSING");
    }
    // `classify` without --yes stops before any call, as before.
    let classify = position(&cases, &["classify", "--all", "--agent", "keywords"]);
    for outputs in [&current, &upgraded, &shared, &missing] {
        assert_eq!(
            error_code(&outputs[classify][1]),
            "CLASSIFY_CONFIRMATION_REQUIRED"
        );
    }
    // The skill and its key stay withheld in `health --text` (A1).
    let health = position(&cases, &["health", "keyed", "--text"]);
    for outputs in [&current, &upgraded, &shared, &missing] {
        for output in &outputs[health] {
            assert!(
                !String::from_utf8_lossy(&output.stdout)
                    .to_lowercase()
                    .contains(&SECRET.to_lowercase())
            );
        }
    }
}

#[test]
fn dry_run_previews_of_every_mutating_command_write_nothing_in_any_state() {
    let setup = setup();
    let (clean, risky) = adoption_projects(&setup);
    let s = &setup.s;
    let project = setup.project.to_str().unwrap().to_string();
    let api_source = s.root.join("source-api").to_str().unwrap().to_string();
    let bundle = s.root.join("bundle.toml").to_str().unwrap().to_string();
    let web = s.root.join("web.toml");
    fs::write(
        &web,
        "name = \"web-kit\"\ntitle = \"Web kit\"\nagents = [\"claude\"]\n[[skills]]\nid = \"forms\"\nrole = \"primary\"\n",
    )
    .unwrap();
    let web = web.to_str().unwrap().to_string();
    let cases = [
        vec!["init"],
        vec!["init", "--install-router"],
        vec!["add", &api_source],
        vec!["scan", &api_source, "--import"],
        vec!["pin", "api"],
        vec!["pin", "api", "--unset"],
        vec!["remove", "forms"],
        vec!["category", "api", "development"],
        vec!["dimensions", "api", "--clear-stack"],
        vec!["classify", "api", "--agent", "keywords"],
        vec!["review", "api", "--accept"],
        vec!["review", "api", "--reject"],
        vec!["review", "api", "--original"],
        vec!["review", "api", "forms", "--accept", "--confirm", "r1.0"],
        vec!["build"],
        vec!["update", "api"],
        vec!["update", "api", "--confirm", "u1.0"],
        vec!["use", "api", "--project", &project, "--agent", "claude"],
        vec!["use", "keyed", "--project", &project, "--agent", "claude"],
        vec!["unuse", "api", "--project", &project],
        vec!["adopt", "--project", &clean, "--agent", "claude"],
        vec!["adopt", "--project", &risky, "--agent", "claude"],
        vec!["adopt", "--project", &clean, "--agent", "claude", "--yes"],
        vec!["bundle", "create", "--file", &web],
        vec!["bundle", "edit", "api-kit", "--file", &bundle],
        vec!["bundle", "delete", "api-kit"],
        vec!["refresh-audit"],
        vec!["refresh-audit", "--confirm", "0"],
        vec![
            "report",
            "api",
            "--agent",
            "claude",
            "--tried",
            "a",
            "--expected",
            "b",
            "--happened",
            "c",
        ],
        vec!["undo"],
        vec!["doctor"],
        vec!["doctor", "--rebuild-index"],
        vec!["doctor", "--repair"],
        vec!["doctor", "--repair", "--confirm", "0"],
        vec!["migrate"],
        vec!["migrate", "--confirm", "0"],
    ]
    .into_iter()
    .map(|args| case(&[args, vec!["--dry-run"]].concat(), Answer::Unchanged))
    .collect::<Vec<_>>();
    let [current, upgraded, shared, missing] = in_four_states(&setup, &cases);

    // A2: the `--dry-run` previews of `use` and `adopt` keep their gate.
    // With the index current, and with another vault's index, a risky skill
    // stops at it (exit 2); before the first build the activation cache is
    // missing (exit 1), as before (cli-json.md, the 8th contract's table).
    for args in [
        vec![
            "use",
            "keyed",
            "--project",
            &project,
            "--agent",
            "claude",
            "--dry-run",
        ],
        vec![
            "adopt",
            "--project",
            &risky,
            "--agent",
            "claude",
            "--dry-run",
        ],
    ] {
        let index = position(&cases, &args);
        for outputs in [&current, &shared] {
            assert_eq!(outputs[index][1].status.code(), Some(2), "{args:?}");
            assert_eq!(
                error_code(&outputs[index][1]),
                "RISKY_ACTIVATION_REQUIRES_CONFIRMATION",
                "{args:?}"
            );
        }
        for outputs in [&upgraded, &missing] {
            assert_eq!(outputs[index][1].status.code(), Some(1), "{args:?}");
            assert_eq!(error_code(&outputs[index][1]), "INDEX_MISSING", "{args:?}");
        }
    }
    // `use` of a clean skill previews in states 1 and 3.
    let use_api = position(
        &cases,
        &[
            "use",
            "api",
            "--project",
            &project,
            "--agent",
            "claude",
            "--dry-run",
        ],
    );
    for outputs in [&current, &shared] {
        assert_eq!(outputs[use_api][1].status.code(), Some(0));
    }
}

#[test]
fn scan_still_builds_the_index_and_writes_nothing_else() {
    // Owner, 2026-11-30: `scan` keeps writing the index. It builds this
    // version's file where a writing command would (states 2 and 3), and
    // changes nothing else; in states 1 and 4 it writes nothing.
    let setup = setup();
    let s = &setup.s;
    let index = setup.state.join("index-v2.db");
    let beta = setup.state.join("index.db");
    let sources = s.root.join("source-api");
    let scan = |state: &str, builds: bool| {
        for json in [false, true] {
            let mut args = vec!["scan", sources.to_str().unwrap()];
            if json {
                args.push("--json");
            }
            let saved = fs::read(&index).ok();
            let before = fingerprint(&s.root);
            let output = s.run(&args);
            let after = fingerprint(&s.root);
            assert!(output.status.success(), "{state}: {output:?}");
            let wrote = changes(&before, &after);
            if builds {
                for path in &wrote {
                    assert!(
                        [
                            Path::new("home"),
                            Path::new("home/.kinana"),
                            Path::new("home/.kinana/index-v2.db"),
                        ]
                        .contains(&path.as_path()),
                        "{state}: scan wrote {}",
                        path.display()
                    );
                }
                assert!(
                    wrote.contains(&PathBuf::from("home/.kinana/index-v2.db")),
                    "{state}: scan did not build the index"
                );
                // Back to the state as it was, for the next run.
                match saved {
                    Some(bytes) => fs::write(&index, bytes).unwrap(),
                    None => fs::remove_file(&index).unwrap(),
                }
            } else {
                assert!(wrote.is_empty(), "{state}: scan wrote {wrote:?}");
            }
        }
    };
    scan("index current", false);
    as_left_by_the_beta(&setup.state);
    scan("only the beta's index", true);
    add_other_vault(s);
    scan("no rows for this vault", true);
    fs::remove_file(&index).unwrap();
    fs::remove_file(&beta).unwrap();
    scan("no index", false);
}

#[test]
fn a_preview_whose_token_binds_the_index_answers_as_its_dry_run_form_before_the_first_build() {
    // `refresh-audit` with a re-audit to confirm: its token binds the index
    // file's bytes, so it cannot be bound to a file that does not exist yet.
    // Before the first build the unconfirmed preview answers what
    // `refresh-audit --dry-run` always has, `INDEX_MISSING`, and writes
    // nothing; with another vault's index it previews, as before.
    let setup = setup();
    let s = &setup.s;
    let meta = s.vault.join("meta/forms.toml");
    let text = fs::read_to_string(&meta).unwrap();
    let older = text
        .lines()
        .map(|line| {
            if line.starts_with("rules_version = ") {
                "rules_version = 1".to_string()
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_ne!(older, text);
    fs::write(&meta, older).unwrap();
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qam",
            "An audit of earlier rules",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let cases = vec![
        case(&["refresh-audit"], Answer::Unchanged),
        case(&["refresh-audit", "--dry-run"], Answer::Unchanged),
    ];
    let [current, upgraded, shared, missing] = in_four_states(&setup, &cases);
    let json = |output: &Output| serde_json::from_slice::<Value>(&output.stdout).unwrap();
    for outputs in [&current, &shared] {
        let preview = json(&outputs[0][1]);
        assert_eq!(preview["changed"], true, "{preview}");
        assert_eq!(preview["older"], 1, "{preview}");
        assert_eq!(outputs[0][1].status.code(), Some(2));
        assert_eq!(outputs[1][1].status.code(), Some(0));
    }
    for outputs in [&upgraded, &missing] {
        for form in outputs {
            assert_eq!(form[1].status.code(), Some(1));
            assert_eq!(error_code(&form[1]), "INDEX_MISSING");
        }
    }
}

/// What the owner is asked about (docs/0.7-read-commands.md): with an index
/// that has no rows for this vault (state 3) the `refresh-audit` preview
/// answers, and its token binds that file's bytes. The confirmation builds
/// this vault's rows first, so it refuses that token once; a new preview is
/// then confirmed.
#[test]
fn a_refresh_audit_token_taken_before_the_first_build_is_refused_once_then_a_new_preview_works() {
    let setup = setup();
    let s = &setup.s;
    let meta = s.vault.join("meta/forms.toml");
    let text = fs::read_to_string(&meta).unwrap();
    let older = text
        .lines()
        .map(|line| {
            if line.starts_with("rules_version = ") {
                "rules_version = 1"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(&meta, older).unwrap();
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qam",
            "An audit of earlier rules",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    as_left_by_the_beta(&setup.state);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .arg("--vault")
        .arg(s.root.join("other-vault"))
        .args(["init", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let preview = |exit: i32| {
        let output = s.run(&["refresh-audit", "--json"]);
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["preview_token"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let token = preview(2);
    let refused = s.run(&["refresh-audit", "--confirm", &token, "--json"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(error_code(&refused), "SETTINGS_PREVIEW_CHANGED");
    let token = preview(2);
    let confirmed = s.run(&["refresh-audit", "--confirm", &token, "--json"]);
    assert_eq!(confirmed.status.code(), Some(0), "{confirmed:?}");
}

/// The A2 gate refuses a risky `use` or `adopt --yes` before any write,
/// including building this version's index after the upgrade from the beta.
#[test]
fn a_refused_risky_activation_does_not_build_the_index_first() {
    let setup = setup();
    let (_, risky) = adoption_projects(&setup);
    let s = &setup.s;
    as_left_by_the_beta(&setup.state);
    let index = setup.state.join("index-v2.db");
    let project = setup.project.to_str().unwrap();
    for args in [
        vec![
            "use",
            "keyed",
            "--project",
            project,
            "--agent",
            "claude",
            "--json",
        ],
        vec![
            "adopt",
            "--project",
            &risky,
            "--agent",
            "claude",
            "--yes",
            "--json",
        ],
    ] {
        let before = fingerprint(&s.root);
        let output = s.run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(
            error_code(&output),
            "RISKY_ACTIVATION_REQUIRES_CONFIRMATION",
            "{args:?}"
        );
        assert!(!index.exists(), "{args:?} built the index before refusing");
        let after = fingerprint(&s.root);
        assert!(
            before == after,
            "{args:?} wrote: {}",
            difference(&before, &after)
        );
    }
}
