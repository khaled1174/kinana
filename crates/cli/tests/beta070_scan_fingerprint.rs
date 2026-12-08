//! Item 20 against the published 0.7.0 beta (owner, 2026-12-02: "(أ) مع اختبار
//! توافق"). `scan` now hashes a skill root without its `.git`, as import and
//! the index always did. What is stored is unchanged: a vault skill's
//! `content_hash` comes from import (root `.git` left out in 0.7 too), and the
//! index's location hashes are payload hashes in both versions. The scan
//! hash itself is only reported, never stored. This test proves it with the
//! published binary: both versions record the same hash for a skill that is
//! its own Git repository, 0.7 scans it as a variant of itself and this
//! version as a duplicate, and each version reads the vault and index the
//! other one wrote, without an error or a change to the stored metadata.
//!
//! Ignored by default because that binary is not part of this workspace: copy
//! `kinana` out of `Kinana.app/Contents/MacOS/` in `Kinana-0.7.0-beta-arm64.dmg`
//! (sha256 a957fda7…f708 for the CLI), point `KINANA_BETA070_BIN` at it and run
//! `cargo test -p kinana --test beta070_scan_fingerprint -- --ignored`.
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
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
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

fn entry<'a>(scan: &'a Value, path: &Path) -> &'a Value {
    scan["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == path.to_str().unwrap())
        .unwrap_or_else(|| panic!("{} not in {scan}", path.display()))
}

#[test]
#[ignore = "needs KINANA_BETA070_BIN, the kinana binary from the published 0.7.0 DMG"]
fn item20_the_published_070_and_this_version_share_the_stored_fingerprints() {
    let beta = PathBuf::from(
        std::env::var_os("KINANA_BETA070_BIN")
            .expect("set KINANA_BETA070_BIN to the 0.7.0 kinana binary"),
    );
    let version = Command::new(&beta)
        .env("HOME", "/nonexistent-kinana-test-home")
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "kinana 0.7.0-beta"
    );
    let new = Path::new(env!("CARGO_BIN_EXE_kinana"));
    let s = Sandbox::new();
    let project = s.root.join("project");
    let skill = project.join(".claude/skills/review");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: review\ndescription: Synthetic review skill\n---\nReview the change.\n",
    )
    .unwrap();
    let init = Command::new("git")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["init", "-q"])
        .current_dir(&skill)
        .status()
        .unwrap();
    assert!(init.success());
    assert!(skill.join(".git/HEAD").is_file());

    // The published 0.7 creates the vault and imports the skill.
    run(&beta, &s, &["init"], 0);
    run(&beta, &s, &["add", skill.to_str().unwrap()], 0);
    let meta = s.vault.join("meta/review.toml");
    let stored = fs::read(&meta).unwrap();
    let recorded = run(&beta, &s, &["show", "review"], 0)["metadata"]["content_hash"]
        .as_str()
        .unwrap()
        .to_owned();

    // 0.7's scan hashed the root with .git: a variant of itself.
    let old_scan = run(&beta, &s, &["scan", project.to_str().unwrap()], 0);
    let old = entry(&old_scan, &skill);
    assert_eq!(old["status"], "variant", "{old}");
    assert_ne!(old["content_hash"], recorded.as_str());

    // This version: the hash import records, so a duplicate.
    let new_scan = run(new, &s, &["scan", project.to_str().unwrap()], 0);
    let current = entry(&new_scan, &skill);
    assert_eq!(current["status"], "duplicate", "{current}");
    assert_eq!(current["content_hash"], recorded.as_str());
    assert_eq!(current["skill_id"], "review");
    // This version reads 0.7's vault and records the same hash.
    let shown = run(new, &s, &["show", "review"], 0);
    assert_eq!(shown["metadata"]["content_hash"], recorded.as_str());
    run(new, &s, &["list"], 0);
    assert_eq!(fs::read(&meta).unwrap(), stored);

    // And 0.7 reads the vault and index after this version's scan.
    let list = run(&beta, &s, &["list"], 0);
    assert!(list.to_string().contains("\"review\""), "{list}");
    let again = run(&beta, &s, &["show", "review"], 0);
    assert_eq!(again["metadata"]["content_hash"], recorded.as_str());
    run(
        &beta,
        &s,
        &["status", "--project", project.to_str().unwrap()],
        0,
    );
    assert_eq!(fs::read(&meta).unwrap(), stored);

    // A vault this version creates: 0.7 reads the same stored hash.
    let t = Sandbox::new();
    run(new, &t, &["init"], 0);
    run(new, &t, &["add", skill.to_str().unwrap()], 0);
    assert_eq!(
        run(&beta, &t, &["show", "review"], 0)["metadata"]["content_hash"],
        recorded.as_str()
    );
    run(&beta, &t, &["list"], 0);
}
