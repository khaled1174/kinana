//! After an upgrade from the 0.1.0 beta: this version builds its own index
//! file from the vault and never touches the beta's `index.db`.
#[allow(dead_code)]
mod support;

use rusqlite::Connection;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::{Sandbox, as_left_by_the_beta, snapshot};

fn version(index: &Path) -> i64 {
    Connection::open(index)
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

fn head(vault: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(vault)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}

fn json(s: &Sandbox, args: &[&str], exit: i32) -> Value {
    let output = s.run(&[args, &["--json"]].concat());
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn source(s: &Sandbox, id: &str, description: &str) -> PathBuf {
    let source = s.root.join(format!("source-{id}"));
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {id}\ndescription: {description}\n---\n# Body\nText.\n"),
    )
    .unwrap();
    source
}

/// A vault with two skills whose state directory is as the beta left it.
/// Returns the beta's index and this version's index path.
fn upgraded_from_the_beta(s: &Sandbox) -> (PathBuf, PathBuf) {
    s.initialize();
    for (id, description) in [
        ("api", "Review REST API contracts"),
        ("forms", "Build accessible forms"),
    ] {
        json(s, &["add", source(s, id, description).to_str().unwrap()], 0);
    }
    let state = s.home.join(".kinana");
    as_left_by_the_beta(&state);
    assert_eq!(version(&state.join("index.db")), 1);
    (state.join("index.db"), state.join("index-v2.db"))
}

#[test]
fn the_first_command_after_the_upgrade_builds_this_versions_index_from_the_vault() {
    let s = Sandbox::new();
    let (beta, index) = upgraded_from_the_beta(&s);
    let beta_bytes = fs::read(&beta).unwrap();
    let vault = snapshot(&s.vault);
    let commit = head(&s.vault);

    // A read command answers without building (owner, 2026-11-30); see
    // `read_commands.rs` for every read command and state of the index.
    let found = json(&s, &["search", "contracts"], 0);
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["id"], "api");
    assert!(!index.exists());

    // The first command that is neither a preview nor a read builds it.
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    json(
        &s,
        &[
            "use",
            "forms",
            "--project",
            project.to_str().unwrap(),
            "--agent",
            "claude",
        ],
        0,
    );
    assert_eq!(version(&index), 2);
    assert_eq!(fs::read(&beta).unwrap(), beta_bytes);
    assert_eq!(json(&s, &["search", "contracts"], 0), found);

    // Only this version's cache and the project registry of `use` appeared:
    // vault files and Git are as they were.
    assert_eq!(snapshot(&s.vault), vault);
    assert_eq!(head(&s.vault), commit);
    let status = Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(status.stdout.is_empty(), "{:?}", status.stdout);
    let mut names = fs::read_dir(s.home.join(".kinana"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["index-v2.db", "index.db", "projects.toml"]);
    assert!(json(&s, &["doctor"], 0)["healthy"].as_bool().unwrap());
}

#[test]
fn a_preview_builds_nothing_and_the_next_command_does() {
    let s = Sandbox::new();
    let (_, index) = upgraded_from_the_beta(&s);
    let before = snapshot(&s.root);
    let report = json(&s, &["remove", "api", "--dry-run"], 1);
    assert_eq!(report["error"]["code"], "INDEX_MISSING");
    assert_eq!(snapshot(&s.root), before);
    // A search answers before the build, preview or not, and builds nothing
    // (owner, 2026-11-30); nor does reading the catalog.
    for arguments in [
        vec!["search", "contracts", "--dry-run"],
        vec!["search", "contracts"],
        vec!["list"],
    ] {
        let report = json(&s, &arguments, 0);
        if arguments[0] == "search" {
            assert_eq!(report["items"][0]["id"], "api", "{arguments:?}");
        } else {
            assert_eq!(report.as_array().unwrap().len(), 2);
        }
        assert_eq!(snapshot(&s.root), before, "{arguments:?}");
    }
    // Nor does `doctor` (owner, 2026-11-30): it answers as after the build.
    assert!(json(&s, &["doctor"], 0)["healthy"].as_bool().unwrap());
    assert_eq!(snapshot(&s.root), before);
    // `scan` still builds it (owner, 2026-11-30).
    let api = s.root.join("source-api");
    json(&s, &["scan", api.to_str().unwrap()], 0);
    assert_eq!(version(&index), 2);
    assert_eq!(
        json(&s, &["remove", "api", "--dry-run"], 0)["changed"],
        true
    );
}

#[test]
fn no_command_of_this_version_changes_the_beta_index() {
    let s = Sandbox::new();
    let (beta, index) = upgraded_from_the_beta(&s);
    let beta_bytes = fs::read(&beta).unwrap();
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    let project = project.to_str().unwrap();
    let extra = source(&s, "extra", "Plan database migrations");
    let commands: &[&[&str]] = &[
        &["add", extra.to_str().unwrap()],
        &["dimensions", "api", "--stack", "node", "--stage", "review"],
        &["pin", "forms"],
        &["use", "api", "--project", project, "--agent", "claude"],
        &["status", "--project", project],
        &["unuse", "api", "--project", project],
        &["remove", "forms"],
        &["undo"],
        &["doctor", "--rebuild-index"],
        &["search", "migrations"],
        &["doctor"],
    ];
    for arguments in commands {
        json(&s, arguments, 0);
        assert_eq!(fs::read(&beta).unwrap(), beta_bytes, "{arguments:?}");
    }
    assert_eq!((version(&beta), version(&index)), (1, 2));
}

#[test]
fn a_foreign_file_at_this_versions_index_path_is_refused_and_never_modified() {
    let s = Sandbox::new();
    let (_, index) = upgraded_from_the_beta(&s);
    // Another application's SQLite database, and bytes that are no database at all.
    for foreign in [None, Some(&b"not a database"[..])] {
        let _ = fs::remove_file(&index);
        match foreign {
            Some(bytes) => fs::write(&index, bytes).unwrap(),
            None => {
                let connection = Connection::open(&index).unwrap();
                connection
                    .execute_batch("PRAGMA application_id = 42; CREATE TABLE theirs (value TEXT);")
                    .unwrap();
            }
        }
        let before = snapshot(&s.root);
        assert_eq!(
            json(&s, &["search", "contracts"], 2)["error"]["code"],
            "INDEX_CONFLICT"
        );
        assert_eq!(snapshot(&s.root), before);
    }
}

fn spawn(s: &Sandbox, args: &[&str]) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_kinana"))
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .arg("--vault")
        .arg(&s.vault)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn commands_that_start_together_after_the_upgrade_all_get_an_index() {
    let s = Sandbox::new();
    let (beta, index) = upgraded_from_the_beta(&s);
    let beta_bytes = fs::read(&beta).unwrap();
    // Searches answer without building; `scan`s, which still build it
    // (owner, 2026-11-30) and take no lease of their own, build it together.
    let api = s.root.join("source-api");
    let children = (0..6)
        .map(|n| {
            if n % 2 == 0 {
                spawn(&s, &["search", "contracts", "--json"])
            } else {
                spawn(&s, &["scan", api.to_str().unwrap(), "--json"])
            }
        })
        .collect::<Vec<_>>();
    for (n, child) in children.into_iter().enumerate() {
        let output = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(output.status.success(), "{text}");
        let report: Value = serde_json::from_str(&text).unwrap();
        if n % 2 == 0 {
            assert_eq!(report["items"][0]["id"], "api");
        } else {
            assert_eq!(report["counts"]["duplicate"], 1, "{report}");
            assert!(output.stderr.is_empty(), "{output:?}");
        }
    }
    assert_eq!(version(&index), 2);
    assert!(json(&s, &["doctor"], 0)["healthy"].as_bool().unwrap());
    assert_eq!(fs::read(&beta).unwrap(), beta_bytes);
}

#[test]
fn a_first_build_that_cannot_run_is_reported_and_not_hidden() {
    let s = Sandbox::new();
    let (_, index) = upgraded_from_the_beta(&s);
    // Another writer holds the lease for as long as the command waits.
    let _guard = kinana_core::state::write_guard(&index, false).unwrap();
    let before = snapshot(&s.root);
    // A search builds nothing, so it neither waits nor warns.
    let output = spawn(&s, &["search", "contracts", "--json"])
        .wait_with_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["items"][0]["id"], "api");
    assert!(output.stderr.is_empty());
    assert_eq!(snapshot(&s.root), before);
    // Nor does `doctor` (owner, 2026-11-30): it answers as after the build.
    let output = spawn(&s, &["doctor", "--json"]).wait_with_output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["healthy"].as_bool().unwrap(), "{report}");
    assert!(output.stderr.is_empty());
    assert_eq!(snapshot(&s.root), before);
    // `scan` tries to build it and says why it could not, then answers.
    let api = s.root.join("source-api");
    let output = spawn(&s, &["scan", api.to_str().unwrap(), "--json"])
        .wait_with_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let warning = String::from_utf8_lossy(&output.stderr);
    assert!(warning.starts_with("Warning: "), "{warning}");
    assert!(warning.contains("STATE_BUSY"), "{warning}");
    assert!(!index.exists());
    assert_eq!(snapshot(&s.root), before);
}
