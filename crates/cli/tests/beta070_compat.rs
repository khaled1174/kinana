//! KIN-27 (owner, 2026-12-04): the published 0.7.0 beta reads a vault this
//! version wrote after the change, without an error, and writes nothing:
//! a pending proposal whose quotes are stored beside it, a description
//! approved automatically, and one kept by the user (`review --keep`).
//! Ignored by default because that binary is not part of this workspace:
//! copy `kinana` out of `Kinana.app/Contents/MacOS/` in the 0.7.0 beta DMG
//! (`--version` prints "kinana 0.7.0-beta"), point `KINANA_BETA070_BIN` at it
//! and run `cargo test -p kinana --test beta070_compat -- --ignored`.
//! Both binaries run with the test's own HOME and vault; only a fake
//! `claude` is reachable, and only this version starts it.
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use support::Sandbox;

const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const REAL_LINE: &str = "avoid collecting sensitive personal information";

fn run(binary: &Path, s: &Sandbox, path: &std::ffi::OsStr, args: &[&str], exit: i32) -> Value {
    let output = Command::new(binary)
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("USERPROFILE", &s.home)
        .env("PATH", path)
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

/// Every file under `root` with its bytes, `.git` included.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let kind = fs::symlink_metadata(&path).unwrap().file_type();
            if kind.is_dir() {
                stack.push(path);
            } else {
                let bytes = if kind.is_symlink() {
                    fs::read_link(&path)
                        .unwrap()
                        .into_os_string()
                        .into_encoded_bytes()
                } else {
                    fs::read(&path).unwrap()
                };
                files.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
            }
        }
    }
    files
}

fn skill(s: &Sandbox, id: &str, description: &str, reference: bool) -> PathBuf {
    let source = s.root.join(format!("source-{id}"));
    fs::create_dir_all(source.join("references")).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {id}\ndescription: {description}\n---\n# {id}\n\nScore three directions before choosing one.\n"),
    )
    .unwrap();
    if reference {
        fs::write(
            source.join("references/discovery-and-positioning.md"),
            format!("During interviews, {REAL_LINE}.\n"),
        )
        .unwrap();
    }
    source
}

/// A fake `claude`: for each skill named in `answers`, that improved
/// description and its `description_support`.
fn fake_claude(s: &Sandbox, answers: Value) -> OsString {
    let bin = s.root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = r#"#!/usr/bin/python3
import json, sys
if sys.argv[1:] == ['--help']:
    print(@HELP@)
elif sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
else:
    text = sys.stdin.read()
    proposal = {"category":"other","category_reason":"Brand work.","stack":[],"stage":[],"tags":["brand"],"role":"Build a brand","when_to_use":"Starting a company","when_not":"Backend work","overlaps_with":[],"confidence":0.9}
    for name, answer in json.loads(@ANSWERS@).items():
        if 'name: %s\n' % name in text:
            proposal.update(answer)
    print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput'],'model':'claude-fixture'}))
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'terminal_reason':'completed','structured_output':proposal}))
"#
    .replace(
        "@HELP@",
        &serde_json::to_string(include_str!(
            "../../../tests/fixtures/classification/claude-help.txt"
        ))
        .unwrap(),
    )
    .replace(
        "@ANSWERS@",
        &serde_json::to_string(&answers.to_string()).unwrap(),
    );
    fs::write(bin.join("claude"), script).unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap()
}

#[test]
#[ignore = "needs KINANA_BETA070_BIN, the kinana binary from the published 0.7.0 DMG"]
fn the_published_070_reads_a_vault_with_quotes_and_writes_nothing() {
    let beta = PathBuf::from(
        std::env::var_os("KINANA_BETA070_BIN")
            .expect("set KINANA_BETA070_BIN to the 0.7.0 kinana binary"),
    );
    let version = Command::new(&beta).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "kinana 0.7.0-beta"
    );
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let system = std::ffi::OsStr::new(SYSTEM_PATH);
    let s = Sandbox::new();

    // This version creates the vault and classifies three skills.
    run(new, &s, system, &["init"], 0);
    // Owner 2026-12-05: off by default; this test reads approved ones.
    support::automatic_approval(&s.vault);
    let original = "Build a startup brand from discovery to launch.";
    for (id, reference) in [("brand", true), ("approved", true), ("kept", true)] {
        let source = skill(&s, id, original, reference);
        run(
            new,
            &s,
            system,
            &["add", source.to_str().unwrap(), "--allow-risky"],
            0,
        );
    }
    // The whole sentence of the reference, word for word (owner, 2026-12-05).
    let supported = format!("During interviews, {REAL_LINE}.");
    let quoted = json!({
        "improved_description": format!("{original} {supported}"),
        "description_support": [{"sentence": supported, "file": "references/discovery-and-positioning.md", "quote": supported}],
    });
    let invented = "Avoid founder personal branding.";
    let path = fake_claude(
        &s,
        json!({
            "brand": {
                "improved_description": format!("{original} {invented}"),
                "description_support": [{"sentence": invented, "file": "SKILL.md", "quote": "avoid founder personal branding"}],
            },
            "approved": quoted,
            "kept": quoted,
        }),
    );
    let report = run(new, &s, &path, &["classify", "--all", "--yes"], 0);
    assert_eq!(
        report["auto_approved"]["ids"],
        json!(["approved", "kept"]),
        "{report}"
    );
    let brand = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "brand")
        .unwrap();
    assert_eq!(
        brand["auto_approval_refused"]["reason_code"],
        "DESCRIPTION_UNSUPPORTED"
    );
    run(new, &s, system, &["review", "kept", "--keep"], 0);
    let stored = fs::read_to_string(s.vault.join("meta/brand.toml")).unwrap();
    assert!(stored.contains("[proposal_dimensions]"), "{stored}");
    assert!(stored.contains("description_support"), "{stored}");
    let unreviewed = run(new, &s, system, &["list", "--state", "auto_unreviewed"], 0);
    assert_eq!(unreviewed.as_array().unwrap().len(), 1, "{unreviewed}");
    assert_eq!(unreviewed[0]["id"], "approved");

    // The published 0.7 reads it without an error and writes nothing.
    let before = snapshot(&s.vault);
    let list = run(&beta, &s, system, &["list"], 0);
    assert_eq!(list.as_array().unwrap().len(), 3, "{list}");
    let shown = run(&beta, &s, system, &["show", "brand"], 0);
    let proposal = &shown["metadata"]["proposal"];
    assert_eq!(
        proposal["improved_description"],
        format!("{original} {invented}"),
        "{shown}"
    );
    for id in ["approved", "kept"] {
        let shown = run(&beta, &s, system, &["show", id], 0);
        let description = &shown["metadata"]["description"];
        assert_eq!(description["active"], "improved", "{shown}");
        assert_eq!(
            description["improved"],
            format!("{original} {supported}"),
            "{shown}"
        );
    }
    let preview = run(&beta, &s, system, &["review", "brand"], 0);
    assert_eq!(preview["decision"], "preview");
    assert_eq!(
        preview["proposed"],
        format!("{original} {invented}"),
        "{preview}"
    );
    let pending = run(&beta, &s, system, &["list", "--state", "proposal"], 0);
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    run(&beta, &s, system, &["health", "brand"], 0);
    run(&beta, &s, system, &["status"], 0);
    assert_eq!(snapshot(&s.vault), before, "0.7 wrote to the vault");

    // And this version still reads the vault after the beta.
    let preview = run(new, &s, system, &["review", "brand"], 0);
    assert_eq!(preview["support"][0]["sentence"], invented, "{preview}");
    assert_eq!(preview["support"][0]["supported"], false);
    let unreviewed = run(new, &s, system, &["list", "--state", "auto_unreviewed"], 0);
    assert_eq!(unreviewed.as_array().unwrap().len(), 1, "{unreviewed}");

    // Control: had the quotes been stored inside `[proposal]`, which 0.7
    // reads with unknown fields refused, 0.7 would fail on this skill.
    let meta = s.vault.join("meta/brand.toml");
    let mut value: toml::Value = toml::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
    let quotes = value["proposal_dimensions"]
        .as_table_mut()
        .unwrap()
        .remove("description_support")
        .unwrap();
    value["proposal"]
        .as_table_mut()
        .unwrap()
        .insert("description_support".into(), quotes);
    fs::write(&meta, toml::to_string(&value).unwrap()).unwrap();
    let output = Command::new(&beta)
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("PATH", SYSTEM_PATH)
        .arg("--vault")
        .arg(&s.vault)
        .args(["show", "brand", "--json"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "0.7 read description_support inside [proposal]: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    eprintln!(
        "control, 0.7 with the quotes inside [proposal]: exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).trim()
    );
}
