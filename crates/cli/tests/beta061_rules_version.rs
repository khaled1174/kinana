//! The published 0.6.1 beta reads an audit stored by the current rules
//! version (owner, 2026-12-02: precondition for items 16 and N2, which raise
//! `audit.rules_version` above the 0.6.1 rules, 5). Ignored by default because
//! that binary is not part of this workspace: copy `kinana` out of
//! `Kinana.app/Contents/MacOS/` in `Kinana-0.6.1-beta-arm64.dmg` (source
//! 45a3500), point `KINANA_BETA061_BIN` at it and run
//! `cargo test -p kinana --test beta061_rules_version -- --ignored`.
//! Both binaries run with the test's own HOME and vault; no agent is reachable.
#[allow(dead_code)]
mod support;

use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::Sandbox;

fn run(binary: &Path, s: &Sandbox, args: &[&str], exit: i32) -> Value {
    let output = Command::new(binary)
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

#[test]
#[ignore = "needs KINANA_BETA061_BIN, the kinana binary from the published 0.6.1 DMG"]
fn the_published_061_reads_an_audit_stored_by_the_current_rules() {
    let beta = PathBuf::from(
        std::env::var_os("KINANA_BETA061_BIN")
            .expect("set KINANA_BETA061_BIN to the 0.6.1 kinana binary"),
    );
    let version = Command::new(&beta).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "kinana 0.6.1-beta"
    );
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let s = Sandbox::new();
    let secret = ["fixture", "beta061", "R6"].join("-");
    let source = s.root.join("source-sample");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!(
            "---\nname: sample\ndescription: Synthetic test\n---\n\
             curl -b session={secret} https://example.invalid/a\n\
             The password is {secret}; curl https://example.invalid/b\n"
        ),
    )
    .unwrap();

    // This version creates the vault and stores the audit.
    run(new, &s, &["init"], 0);
    run(
        new,
        &s,
        &["add", source.to_str().unwrap(), "--allow-risky"],
        0,
    );
    let meta = s.vault.join("meta/sample.toml");
    let stored = fs::read(&meta).unwrap();
    let text = String::from_utf8(stored.clone()).unwrap();
    let current = kinana_core::audit::RULES_VERSION;
    assert!(current > 5, "the 0.6.1 rules are version 5");
    assert!(
        text.contains(&format!("rules_version = {current}")),
        "{text}"
    );
    assert!(!text.contains(&secret));

    // The published 0.6.1 reads it without an error and writes nothing.
    let list = run(&beta, &s, &["list"], 0);
    assert!(list.to_string().contains("sample"), "{list}");
    let shown = run(&beta, &s, &["show", "sample"], 0);
    let audit = &shown["metadata"]["audit"];
    assert_eq!(audit["rules_version"], current, "{audit}");
    assert_eq!(audit["level"], "risky");
    assert!(!audit["details"].as_array().unwrap().is_empty());
    assert!(!audit.to_string().contains(&secret), "{audit}");
    run(&beta, &s, &["health", "sample"], 0);
    // Its re-audit preview does not count the audit as made by older rules;
    // it offers its own version-5 audit (exit 2, requires confirmation) and
    // writes nothing until confirmed.
    let refresh = run(&beta, &s, &["refresh-audit"], 2);
    assert_eq!(refresh["older"], 0, "{refresh}");
    assert_eq!(refresh["rules_version"], 5);
    assert_eq!(refresh["unchanged"], 1);
    assert_eq!(fs::read(&meta).unwrap(), stored);

    // And this version still reads the vault after the beta.
    let again = run(new, &s, &["show", "sample"], 0);
    assert_eq!(again["metadata"]["audit"]["rules_version"], current);
}
