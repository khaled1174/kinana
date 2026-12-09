//! 0.10 item 7 (owner, 2026-12-08): the published 0.8.0 and 0.9.0 betas
//! read a vault where this version stored an audit by rules version 7 with
//! the new `dynamic_context` finding, without an error and without writing,
//! as the published 0.6.1 read version 6 (`beta061_rules_version.rs`, owner
//! decision «16 + N2»). Both betas know rules version 6.
//!
//! Ignored by default because the binaries are not part of this workspace:
//! copy `kinana` (the CLI, never `kinana-desktop`) out of
//! `Kinana.app/Contents/MacOS/` in the 0.8.0 and 0.9.0 beta DMGs, point
//! `KINANA_BETA080_BIN` and `KINANA_BETA090_BIN` at them and run
//! `scripts/test-without-agents.sh cargo test -p kinana --test
//! beta_rules_version_7 -- --ignored`. Every binary runs with the test's own
//! HOME and vault, PATH the system directories only; no agent is reachable.
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::{Sandbox, snapshot};

fn run(binary: &Path, s: &Sandbox, args: &[&str], exit: i32) -> Value {
    let output = Command::new(binary)
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .arg("--vault")
        .arg(&s.vault)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{} {args:?}: {} {}",
        binary.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn git(s: &Sandbox, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn beta(variable: &str, version: &str) -> PathBuf {
    let binary = PathBuf::from(
        std::env::var_os(variable).unwrap_or_else(|| panic!("set {variable} to the beta's kinana")),
    );
    let output = Command::new(&binary)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("kinana {version}")
    );
    binary
}

fn reads_rules_version_7(binary: &Path) {
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let s = Sandbox::new();
    let source = s.root.join("source-loader");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: loader\ndescription: Summarize a pull request\n---\n\
         ## Pull request context\n- PR diff: !`gh pr diff`\n",
    )
    .unwrap();
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();

    // This version creates the vault and stores the audit.
    run(new, &s, &["init"], 0);
    run(
        new,
        &s,
        &["add", source.to_str().unwrap(), "--allow-risky"],
        0,
    );
    let meta = s.vault.join("meta/loader.toml");
    let stored = fs::read(&meta).unwrap();
    let text = String::from_utf8(stored.clone()).unwrap();
    assert_eq!(kinana_core::audit::RULES_VERSION, 7);
    assert!(text.contains("rules_version = 7"), "{text}");
    assert!(text.contains("rule = \"dynamic_context\""), "{text}");
    let head = git(&s, &["rev-parse", "HEAD"]);
    let vault = snapshot(&s.vault.join("meta"));

    // The beta reads it without an error and writes nothing to the vault.
    let list = run(binary, &s, &["list"], 0);
    assert!(list.to_string().contains("loader"), "{list}");
    let shown = run(binary, &s, &["show", "loader"], 0);
    let audit = &shown["metadata"]["audit"];
    assert_eq!(audit["rules_version"], 7, "{audit}");
    assert_eq!(audit["level"], "risky", "{audit}");
    let finding = audit["details"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["rule"] == "dynamic_context")
        .unwrap_or_else(|| panic!("{audit}"));
    assert_eq!(finding["reason_code"], "AUDIT_DYNAMIC_CONTEXT_STRONG");
    assert_eq!(finding["line"], 6);
    run(binary, &s, &["health", "loader"], 0);
    // Its CLI still refuses to activate the skill the stored audit calls
    // risky, and writes nothing in the project.
    let denied = run(
        binary,
        &s,
        &[
            "use",
            "loader",
            "--project",
            project.to_str().unwrap(),
            "--agent",
            "claude",
            "--dry-run",
        ],
        2,
    );
    assert_eq!(
        denied["error"]["code"], "RISKY_ACTIVATION_REQUIRES_CONFIRMATION",
        "{denied}"
    );
    assert!(fs::read_dir(&project).unwrap().next().is_none());
    // Its re-audit preview does not count version 7 as older; its own
    // version-6 rules do not see the command, so it offers to lower the
    // level (exit 2: confirmation needed) and writes nothing until then.
    let refresh = run(binary, &s, &["refresh-audit"], 2);
    assert_eq!(refresh["rules_version"], 6, "{refresh}");
    assert_eq!(refresh["older"], 0, "{refresh}");
    assert_eq!(refresh["lowered"][0]["id"], "loader", "{refresh}");
    assert_eq!(refresh["lowered"][0]["from"], "risky");
    assert_eq!(refresh["lowered"][0]["to"], "clean");
    assert_eq!(fs::read(&meta).unwrap(), stored);
    assert_eq!(snapshot(&s.vault.join("meta")), vault);
    assert_eq!(git(&s, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&s, &["status", "--porcelain"]), "");

    // And this version still reads the vault after the beta.
    let again = run(new, &s, &["show", "loader"], 0);
    assert_eq!(again["metadata"]["audit"]["rules_version"], 7);
    assert_eq!(again["metadata"]["audit"]["level"], "risky");
}

#[test]
#[ignore = "needs KINANA_BETA080_BIN, the kinana CLI from the published 0.8.0 DMG"]
fn the_published_080_reads_an_audit_stored_by_rules_version_7() {
    reads_rules_version_7(&beta("KINANA_BETA080_BIN", "0.8.0-beta"));
}

#[test]
#[ignore = "needs KINANA_BETA090_BIN, the kinana CLI from the published 0.9.0 DMG"]
fn the_published_090_reads_an_audit_stored_by_rules_version_7() {
    reads_rules_version_7(&beta("KINANA_BETA090_BIN", "0.9.0-beta"));
}
