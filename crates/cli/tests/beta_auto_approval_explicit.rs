//! 0.9 (owner, 2026-12-05 after RC2; docs/0.9-plan.md, items the owner
//! added after RC1, 5): the published 0.7.0 and 0.8.0 betas read the
//! `auto_approve_descriptions = false` line this version writes as off, in a
//! vault upgraded from 0.8 and in a new one, and write nothing to box.toml.
//!
//! Neither beta prints the setting in its JSON: the classification preview
//! keeps it for the desktop (`estimated_tokens.auto_approve` is not in the
//! CLI Estimate). What shows it is a classification whose proposal the
//! automatic approval takes: `auto_approved` in `classify --json`, and the
//! approval commit. So each beta classifies with a fake `claude` in the
//! test's own HOME (`~/.local/bin`, a location both look in); PATH is the
//! system directories only and no real agent is reachable (run under
//! scripts/test-without-agents.sh). Two controls show the proposal is one
//! the approval takes: 0.7 approves it in a vault as 0.8 left it (no line,
//! which 0.7 reads as on: the reason for this change), and 0.8 approves it
//! with the line `true`. Before classifying, each beta's read commands and
//! classification preview leave the whole sandbox unchanged.
//!
//! Ignored by default because the binaries are not part of this workspace:
//! copy `kinana` out of `Kinana.app/Contents/MacOS/` in the 0.7.0 and 0.8.0
//! beta DMGs, point `KINANA_BETA070_BIN` and `KINANA_BETA080_BIN` at them and
//! run `scripts/test-without-agents.sh cargo test -p kinana --test
//! beta_auto_approval_explicit -- --ignored`.
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use support::Sandbox;

const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const LINE: &str = "auto_approve_descriptions = false";
const ORIGINAL: &str = "Build a startup brand from discovery to launch.";
const SUPPORTED: &str = "During interviews, avoid collecting sensitive personal information.";

fn run(binary: &Path, s: &Sandbox, args: &[&str], exit: i32) -> Value {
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
    let out = Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=kinana-test@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Every file and directory under `root` with its bytes, `.git` included.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let kind = fs::symlink_metadata(&path).unwrap().file_type();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if kind.is_dir() {
                files.insert(relative, None);
                stack.push(path);
            } else if kind.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                files.insert(relative, Some(target.into_os_string().into_encoded_bytes()));
            } else {
                files.insert(relative, Some(fs::read(&path).unwrap()));
            }
        }
    }
    files
}

/// A skill whose proposal both betas approve automatically when the
/// setting is on: it keeps the description and adds the whole sentence of
/// its reference, word for word.
fn source(s: &Sandbox) -> String {
    let source = s.root.join("source-brand");
    fs::create_dir_all(source.join("references")).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: brand\ndescription: {ORIGINAL}\n---\n# brand\n\nScore three directions before choosing one.\n"),
    )
    .unwrap();
    fs::write(
        source.join("references/discovery-and-positioning.md"),
        format!("{SUPPORTED}\n"),
    )
    .unwrap();
    source.to_str().unwrap().to_owned()
}

/// A fake `claude` in the sandbox's `~/.local/bin`. Every call is recorded
/// in `claude-calls.log` beside the sandbox's HOME. The quotes are given
/// only to a version whose request asks for them (0.8 and later).
fn fake_claude(s: &Sandbox) {
    let bin = s.home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let answer = json!({
        "improved_description": format!("{ORIGINAL} {SUPPORTED}"),
        "description_support": [{"sentence": SUPPORTED, "file": "references/discovery-and-positioning.md", "quote": SUPPORTED}],
    });
    let script = r#"#!/usr/bin/python3
import json, sys
with open(@LOG@, 'a') as log:
    log.write(json.dumps(sys.argv[1:]) + '\n')
if sys.argv[1:] == ['--help']:
    print(@HELP@)
elif sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
else:
    text = sys.stdin.read() + json.dumps(sys.argv[1:])
    proposal = {"category":"other","category_reason":"Brand work.","stack":[],"stage":[],"tags":["brand"],"role":"Build a brand","when_to_use":"Starting a company","when_not":"Backend work","overlaps_with":[],"confidence":0.9}
    proposal.update(json.loads(@ANSWER@))
    # 0.7 refuses a field it does not ask for; 0.8 and later ask for quotes.
    if 'description_support' not in text:
        del proposal['description_support']
    print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput'],'model':'claude-fixture'}))
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'terminal_reason':'completed','structured_output':proposal}))
"#
    .replace(
        "@LOG@",
        &serde_json::to_string(s.root.join("claude-calls.log").to_str().unwrap()).unwrap(),
    )
    .replace(
        "@HELP@",
        &serde_json::to_string(include_str!(
            "../../../tests/fixtures/classification/claude-help.txt"
        ))
        .unwrap(),
    )
    .replace(
        "@ANSWER@",
        &serde_json::to_string(&answer.to_string()).unwrap(),
    );
    fs::write(bin.join("claude"), script).unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o700)).unwrap();
}

fn calls(s: &Sandbox) -> usize {
    fs::read_to_string(s.root.join("claude-calls.log"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

fn box_toml(s: &Sandbox) -> String {
    fs::read_to_string(s.vault.join("box.toml")).unwrap()
}

fn approvals(s: &Sandbox) -> usize {
    git(s, &["log", "--format=%s"])
        .lines()
        .filter(|subject| subject.starts_with("Approve descriptions automatically for "))
        .count()
}

/// A vault `writer` created with one skill, `brand`, and the fake `claude`.
fn vault(writer: &Path, s: &Sandbox) {
    run(writer, s, &["init"], 0);
    run(writer, s, &["add", &source(s)], 0);
    fake_claude(s);
}

/// `beta` classifies `brand` with the fake `claude`; whether it approved
/// the proposal automatically, after checking every other effect.
fn classify(beta: &Path, s: &Sandbox) -> bool {
    let before = calls(s);
    let config = box_toml(s);
    let report = run(
        beta,
        s,
        &["classify", "brand", "--agent", "claude", "--yes"],
        0,
    );
    assert!(calls(s) > before, "the fake claude was not the one called");
    assert_eq!(box_toml(s), config, "{} wrote box.toml", beta.display());
    let approved = report.get("auto_approved").is_some();
    assert_eq!(approvals(s), usize::from(approved), "{report}");
    let meta: toml::Value =
        toml::from_str(&fs::read_to_string(s.vault.join("meta/brand.toml")).unwrap()).unwrap();
    if approved {
        assert_eq!(report["auto_approved"]["ids"], json!(["brand"]), "{report}");
        assert_eq!(meta["description"]["active"].as_str(), Some("improved"));
    } else {
        assert!(meta.get("proposal").is_some(), "{meta}");
        assert_eq!(meta["description"]["active"].as_str(), Some("original"));
    }
    approved
}

/// `beta`'s read commands and classification preview change nothing in
/// the sandbox, the vault and its state included.
fn reads_write_nothing(beta: &Path, s: &Sandbox) {
    let before = snapshot(&s.root);
    assert_eq!(run(beta, s, &["list"], 0).as_array().unwrap().len(), 1);
    run(beta, s, &["show", "brand"], 0);
    run(beta, s, &["status"], 0);
    run(beta, s, &["health", "brand"], 0);
    run(
        beta,
        s,
        &["classify", "brand", "--agent", "claude", "--dry-run"],
        0,
    );
    assert_eq!(snapshot(&s.root), before, "{} wrote", beta.display());
}

fn binary(variable: &str, version: &str) -> PathBuf {
    let path =
        PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("set {variable}")));
    let s = Sandbox::new();
    let output = Command::new(&path)
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .env("PATH", SYSTEM_PATH)
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), version);
    path
}

#[test]
#[ignore = "needs KINANA_BETA070_BIN and KINANA_BETA080_BIN, the kinana binaries of the published 0.7.0 and 0.8.0 DMGs"]
fn the_published_070_and_080_read_the_explicit_line_as_off() {
    let b070 = binary("KINANA_BETA070_BIN", "kinana 0.7.0-beta");
    let b080 = binary("KINANA_BETA080_BIN", "kinana 0.8.0-beta");
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));

    // Control: 0.8 leaves no line while the approval is off, and 0.7 reads
    // that as on: it approves the proposal automatically.
    let control = Sandbox::new();
    vault(&b080, &control);
    assert!(!box_toml(&control).contains("auto_approve_descriptions"));
    assert!(
        classify(&b070, &control),
        "0.7 did not approve with no line"
    );
    eprintln!("control: 0.7 approved automatically in a vault as 0.8 left it");

    // Control: 0.8 approves the same proposal when the line is `true`.
    let control = Sandbox::new();
    vault(&b080, &control);
    let text = box_toml(&control);
    fs::write(
        control.vault.join("box.toml"),
        format!("auto_approve_descriptions = true\n{text}"),
    )
    .unwrap();
    git(&control, &["commit", "-qam", "Turn the approval on"]);
    assert!(classify(&b080, &control), "0.8 did not approve when on");
    eprintln!("control: 0.8 approved automatically with the line true");

    for (name, beta) in [("0.7", &b070), ("0.8", &b080)] {
        // Upgraded from 0.8: the first write of this version adds the line.
        let s = Sandbox::new();
        vault(&b080, &s);
        let old = box_toml(&s);
        assert!(!old.contains("auto_approve_descriptions"), "{old}");
        run(new, &s, &["pin", "brand"], 0);
        assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));
        reads_write_nothing(beta, &s);
        assert!(!classify(beta, &s), "{name} approved in an upgraded vault");
        eprintln!("{name}: off in a vault upgraded from 0.8; read commands wrote nothing");

        // New: this version creates the vault.
        let s = Sandbox::new();
        vault(new, &s);
        assert_eq!(
            box_toml(&s)
                .lines()
                .filter(|line| line.contains("auto_approve_descriptions"))
                .collect::<Vec<_>>(),
            [LINE]
        );
        reads_write_nothing(beta, &s);
        assert!(!classify(beta, &s), "{name} approved in a new vault");
        eprintln!("{name}: off in a vault this version created; read commands wrote nothing");
    }
}
