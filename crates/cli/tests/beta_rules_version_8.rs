//! 0.11 item 10 (owner, 2026-12-09): the published 0.8.0, 0.9.0 and 0.10.0
//! betas read a vault where this version stored audits by rules version 8,
//! without an error and without writing, as 0.8.0 and 0.9.0 read version 7
//! (`beta_rules_version_7.rs` of 0.10, which this file replaces: this
//! version no longer stores version 7). 0.8.0 and 0.9.0 know rules version
//! 6 (no `dynamic_context`), 0.10.0 knows 7 (`` `$1! `` still counted).
//!
//! Ignored by default because the binaries are not part of this workspace:
//! copy `kinana` (the CLI, never `kinana-desktop`) out of
//! `Kinana.app/Contents/MacOS/` in the 0.8.0, 0.9.0 and 0.10.0 beta DMGs,
//! point `KINANA_BETA080_BIN`, `KINANA_BETA090_BIN` and
//! `KINANA_BETA0100_BIN` at them and run `scripts/test-without-agents.sh
//! cargo test -p kinana --test beta_rules_version_8 -- --ignored`. Every
//! binary runs with the test's own HOME and vault, PATH the system
//! directories only; no agent is reachable.
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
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

/// `beta_rules` is the rules version the beta audits with.
fn reads_rules_version_8(binary: &Path, beta_rules: u32) {
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let s = Sandbox::new();
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    // `loader` runs a command at load in every version from 7; `inline`
    // holds `` `$1! ``, counted by version 7 only.
    let skills = [
        (
            "loader",
            "## Pull request context\n- PR diff: !`gh pr diff`\n",
        ),
        ("inline", "Use `$1! now\n"),
    ];

    // This version creates the vault and stores the audits.
    run(new, &s, &["init"], 0);
    for (id, body) in skills {
        let source = s.root.join(format!("source-{id}"));
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Summarize a pull request\n---\n{body}"),
        )
        .unwrap();
        run(
            new,
            &s,
            &["add", source.to_str().unwrap(), "--allow-risky"],
            0,
        );
    }
    let meta = s.vault.join("meta/loader.toml");
    let stored = fs::read(&meta).unwrap();
    let text = String::from_utf8(stored.clone()).unwrap();
    assert_eq!(kinana_core::audit::RULES_VERSION, 8);
    assert!(text.contains("rules_version = 8"), "{text}");
    assert!(text.contains("rule = \"dynamic_context\""), "{text}");
    let inline = fs::read_to_string(s.vault.join("meta/inline.toml")).unwrap();
    assert!(inline.contains("rules_version = 8"), "{inline}");
    assert!(inline.contains("level = \"clean\""), "{inline}");
    let head = git(&s, &["rev-parse", "HEAD"]);
    let vault = snapshot(&s.vault.join("meta"));

    // The beta reads them without an error and writes nothing to the vault.
    let list = run(binary, &s, &["list"], 0);
    assert!(list.to_string().contains("loader"), "{list}");
    assert!(list.to_string().contains("inline"), "{list}");
    let shown = run(binary, &s, &["show", "loader"], 0);
    let audit = &shown["metadata"]["audit"];
    assert_eq!(audit["rules_version"], 8, "{audit}");
    assert_eq!(audit["level"], "risky", "{audit}");
    let finding = audit["details"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["rule"] == "dynamic_context")
        .unwrap_or_else(|| panic!("{audit}"));
    assert_eq!(finding["reason_code"], "AUDIT_DYNAMIC_CONTEXT_STRONG");
    assert_eq!(finding["line"], 6);
    let shown = run(binary, &s, &["show", "inline"], 0);
    assert_eq!(shown["metadata"]["audit"]["rules_version"], 8, "{shown}");
    assert_eq!(shown["metadata"]["audit"]["level"], "clean", "{shown}");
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
    // Its re-audit preview does not count version 8 as older, and offers
    // the levels of its own rules (exit 2: confirmation needed), writing
    // nothing until then: version 6 does not see the command in `loader`,
    // version 7 counts `` `$1! `` in `inline`.
    let refresh = run(binary, &s, &["refresh-audit"], 2);
    assert_eq!(refresh["rules_version"], beta_rules, "{refresh}");
    assert_eq!(refresh["older"], 0, "{refresh}");
    let (raised, lowered) = match beta_rules {
        6 => (
            json!([]),
            json!([{"id": "loader", "from": "risky", "to": "clean"}]),
        ),
        _ => (
            json!([{"id": "inline", "from": "clean", "to": "risky"}]),
            json!([]),
        ),
    };
    assert_eq!(refresh["raised"], raised, "{refresh}");
    assert_eq!(refresh["lowered"], lowered, "{refresh}");
    assert_eq!(fs::read(&meta).unwrap(), stored);
    assert_eq!(snapshot(&s.vault.join("meta")), vault);
    assert_eq!(git(&s, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&s, &["status", "--porcelain"]), "");

    // And this version still reads the vault after the beta.
    let again = run(new, &s, &["show", "loader"], 0);
    assert_eq!(again["metadata"]["audit"]["rules_version"], 8);
    assert_eq!(again["metadata"]["audit"]["level"], "risky");
    let again = run(new, &s, &["refresh-audit"], 0);
    assert_eq!(again["older"], 0, "{again}");
}

#[test]
#[ignore = "needs KINANA_BETA080_BIN, the kinana CLI from the published 0.8.0 DMG"]
fn the_published_080_reads_an_audit_stored_by_rules_version_8() {
    reads_rules_version_8(&beta("KINANA_BETA080_BIN", "0.8.0-beta"), 6);
}

#[test]
#[ignore = "needs KINANA_BETA090_BIN, the kinana CLI from the published 0.9.0 DMG"]
fn the_published_090_reads_an_audit_stored_by_rules_version_8() {
    reads_rules_version_8(&beta("KINANA_BETA090_BIN", "0.9.0-beta"), 6);
}

#[test]
#[ignore = "needs KINANA_BETA0100_BIN, the kinana CLI from the published 0.10.0 DMG"]
fn the_published_0100_reads_an_audit_stored_by_rules_version_8() {
    reads_rules_version_8(&beta("KINANA_BETA0100_BIN", "0.10.0-beta"), 7);
}
