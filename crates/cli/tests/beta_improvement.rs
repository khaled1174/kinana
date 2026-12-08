//! 0.9 «اقترح تحسينًا» (SPEC «التوافق مع البيتا المنشورة»): the published
//! 0.7.0 and 0.8.0 betas read a vault with an approved improvement round
//! without an error and write nothing; what they do when they write the
//! metadata (`pin`) or rebuild dist (`build`) is printed as it is, as a
//! known limit when they drop the round, never repaired here.
//!
//! Ignored by default: the binaries are not part of this workspace. Point
//! `KINANA_BETA070_BIN` and `KINANA_BETA080_BIN` at `kinana` copied out of
//! `Kinana.app/Contents/MacOS/` of each published DMG and run
//! `cargo test -p kinana --test beta_improvement -- --ignored --nocapture`.
//! Every binary runs with this test's own HOME, vault and PATH (system
//! directories only); no agent is reachable and no model is called.
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use kinana_core::{
    improvement::Edit,
    improvement::apply::{self, ImprovementStatus, RoundInput},
    vault::Vault,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::{Sandbox, snapshot};

const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const ID: &str = "drafts";

fn run(binary: &Path, s: &Sandbox, args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(binary)
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .env("PATH", SYSTEM_PATH)
        .arg("--vault")
        .arg(&s.vault)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    (
        output.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ),
    )
}

fn read(binary: &Path, s: &Sandbox, args: &[&str]) -> Value {
    let (code, output) = run(binary, s, args);
    assert_eq!(code, Some(0), "{} {args:?}: {output}", binary.display());
    serde_json::from_str(&output).unwrap()
}

/// A vault this version wrote, with one approved round and an approved
/// description, built.
fn vault_with_an_improvement() -> Sandbox {
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let s = Sandbox::new();
    read(new, &s, &["init"]);
    let source = s.root.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!(
            "---\nname: {ID}\ndescription: Write drafts.\n---\n# Drafts\n\nWrite a draft.\nRun the tests.\n"
        ),
    )
    .unwrap();
    read(new, &s, &["add", source.to_str().unwrap()]);
    let vault = Vault::new(
        s.vault.clone(),
        kinana_core::state::index_path(&s.home).unwrap(),
    );
    let input = RoundInput {
        edits: vec![Edit {
            old: "Run the tests.".into(),
            new: "Run every test.".into(),
        }],
        description: Some("Write drafts well.".into()),
        evidence: vec!["rule:CL-2".into()],
    };
    let expected = apply::expected(&vault, ID).unwrap();
    apply::commit_round(&vault, ID, &input, &expected).unwrap();
    assert!(dist(&s).contains("Run every test."));
    s
}

fn dist(s: &Sandbox) -> String {
    fs::read_to_string(s.vault.join("dist").join(ID).join("SKILL.md")).unwrap()
}

fn has_rounds(s: &Sandbox) -> bool {
    let meta: toml::Value = toml::from_str(
        &fs::read_to_string(s.vault.join("meta").join(format!("{ID}.toml"))).unwrap(),
    )
    .unwrap();
    meta.get("improvement")
        .and_then(|improvement| improvement.get("rounds"))
        .and_then(toml::Value::as_array)
        .is_some_and(|rounds| rounds.len() == 1)
}

#[test]
#[ignore = "needs KINANA_BETA070_BIN and KINANA_BETA080_BIN, the kinana binaries of the published 0.7.0 and 0.8.0 DMGs"]
fn b1_published_betas_read_a_vault_with_an_improvement() {
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    for (variable, release) in [
        ("KINANA_BETA070_BIN", "0.7.0"),
        ("KINANA_BETA080_BIN", "0.8.0"),
    ] {
        let beta =
            PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("set {variable}")));
        let version = Command::new(&beta).arg("--version").output().unwrap();
        let version = String::from_utf8_lossy(&version.stdout).trim().to_owned();
        assert!(version.contains(release), "{variable}: {version}");
        eprintln!("== {version}");

        // Reading: no error, nothing written.
        let s = vault_with_an_improvement();
        let before = snapshot(&s.vault);
        let list = read(&beta, &s, &["list"]);
        assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
        let shown = read(&beta, &s, &["show", ID]);
        assert_eq!(shown["metadata"]["description"]["active"], "improved");
        assert_eq!(
            shown["metadata"]["description"]["improved"],
            "Write drafts well."
        );
        read(&beta, &s, &["status"]);
        read(&beta, &s, &["health", ID]);
        assert!(snapshot(&s.vault) == before, "{version} wrote to the vault");
        eprintln!("{version}: list, show, status, health: exit 0, vault unchanged");

        // Writing the metadata: what is left of [improvement], as it is.
        let (code, output) = run(&beta, &s, &["pin", ID]);
        eprintln!(
            "{version}: pin: exit {code:?}; [improvement] kept: {}; {output}",
            has_rounds(&s)
        );
        // SPEC: they do not drop the table (seen with both betas on
        // 2026-12-06).
        assert!(has_rounds(&s), "{version} dropped [improvement] on pin");
        // This version still reads the vault afterwards.
        read(new, &s, &["show", ID]);
        let vault = Vault::new(
            s.vault.clone(),
            kinana_core::state::index_path(&s.home).unwrap(),
        );
        eprintln!(
            "{version}: after pin, this version: status {:?}",
            apply::status(&vault, ID).unwrap()
        );

        // Rebuilding dist: built without the round, as SPEC expects.
        let (code, output) = run(&beta, &s, &["build"]);
        eprintln!(
            "{version}: build: exit {code:?}; dist has the round: {}; {output}",
            dist(&s).contains("Run every test.")
        );
        // This version's build puts the round back when it is still saved.
        let (code, output) = run(new, &s, &["build"]);
        eprintln!(
            "{version}: then this version's build: exit {code:?}; dist has the round: {}; {output}",
            dist(&s).contains("Run every test.")
        );
        if has_rounds(&s) {
            assert_eq!(
                apply::status(&vault, ID).unwrap(),
                ImprovementStatus::Applies
            );
        }
        let _ = fs::remove_dir_all(&s.root);
    }
}
