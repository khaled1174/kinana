//! 0.6 V2: the "skip" record for overlap pairs (open question 8, answer A).
mod support;

use kinana_core::pair_skips::{self, SkippedPair};
use kinana_core::{ImportOptions, import, vault::Vault};
use std::fs;
use std::path::{Path, PathBuf};

struct Temp {
    root: PathBuf,
    vault: Vault,
}

impl Temp {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join(".kinana/index-v2.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        for id in ["api-review", "ui-review", "docs-writer"] {
            let directory = source.join(id);
            fs::create_dir_all(&directory).unwrap();
            fs::write(
                directory.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: Review contracts\n---\nInert data.\n"),
            )
            .unwrap();
        }
        import::add(
            &vault,
            &source.to_string_lossy(),
            &root.join("scratch"),
            &ImportOptions {
                all: true,
                ..Default::default()
            },
        )
        .unwrap();
        Self { root, vault }
    }

    fn state_file(&self) -> PathBuf {
        let scope = blake3::hash(self.vault.root.as_os_str().as_encoded_bytes());
        self.root.join(format!(".kinana/pair-skipped-{scope}.json"))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn pair(left: &str, right: &str) -> SkippedPair {
    SkippedPair {
        skill_ids: [left.into(), right.into()],
    }
}

fn git(root: &Path, args: &[&str]) -> Vec<u8> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
        .stdout
}

/// Every path under `root` with its bytes, for a before/after comparison.
fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut entries = vec![];
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                pending.push(path.clone());
                entries.push((path, vec![]));
            } else {
                entries.push((path.clone(), fs::read(&path).unwrap_or_default()));
            }
        }
    }
    entries.sort();
    entries
}

#[cfg(unix)]
#[test]
fn a_skip_is_a_private_file_beside_the_index_and_nothing_in_the_vault_or_git() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::new();
    let head = git(&t.vault.root, &["rev-parse", "HEAD"]);
    let vault_before = tree(&t.vault.root);
    let state_before: Vec<_> = fs::read_dir(t.root.join(".kinana"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    pair_skips::skip(&t.vault, "ui-review", "api-review").unwrap();

    let file = t.state_file();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(file.parent(), t.vault.index_path.parent());
    let mut state_after: Vec<_> = fs::read_dir(t.root.join(".kinana"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    state_after.retain(|name| !state_before.contains(name));
    assert_eq!(
        state_after,
        vec![file.file_name().unwrap().to_owned()],
        "one new file, no staging file left"
    );
    assert_eq!(tree(&t.vault.root), vault_before, "the vault is untouched");
    assert_eq!(git(&t.vault.root, &["rev-parse", "HEAD"]), head);
    assert!(git(&t.vault.root, &["status", "--porcelain"]).is_empty());
    // Only the IDs and their content hashes are kept.
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let record = &saved["api-review+ui-review"]["content_hashes"];
    assert_eq!(record.as_array().unwrap().len(), 2);
    assert_eq!(saved.as_object().unwrap().len(), 1);
}

#[test]
fn the_pair_identity_does_not_depend_on_the_order() {
    let t = Temp::new();
    assert!(pair_skips::skipped(&t.vault).unwrap().is_empty());
    pair_skips::skip(&t.vault, "ui-review", "api-review").unwrap();
    pair_skips::skip(&t.vault, "api-review", "ui-review").unwrap();
    assert_eq!(
        pair_skips::skipped(&t.vault).unwrap(),
        vec![pair("api-review", "ui-review")]
    );
    pair_skips::skip(&t.vault, "docs-writer", "api-review").unwrap();
    assert_eq!(
        pair_skips::skipped(&t.vault).unwrap(),
        vec![
            pair("api-review", "docs-writer"),
            pair("api-review", "ui-review")
        ]
    );
    // Showing it again, given in the other order, removes the same record.
    pair_skips::restore(&t.vault, "ui-review", "api-review").unwrap();
    assert_eq!(
        pair_skips::skipped(&t.vault).unwrap(),
        vec![pair("api-review", "docs-writer")]
    );
}

#[test]
fn a_changed_skill_brings_the_suggestion_back_and_the_stale_record_is_dropped() {
    let t = Temp::new();
    pair_skips::skip(&t.vault, "api-review", "ui-review").unwrap();
    pair_skips::skip(&t.vault, "api-review", "docs-writer").unwrap();
    // Simulate a content change of ui-review after the skip.
    let file = t.state_file();
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    saved["api-review+ui-review"]["content_hashes"][1] = "blake3:changed".into();
    fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(
        pair_skips::skipped(&t.vault).unwrap(),
        vec![pair("api-review", "docs-writer")]
    );
    // The next write keeps only records that still apply.
    pair_skips::skip(&t.vault, "docs-writer", "ui-review").unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let mut keys: Vec<_> = saved.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["api-review+docs-writer", "docs-writer+ui-review"]);
}

#[test]
fn unknown_skills_or_an_invalid_record_write_nothing() {
    let t = Temp::new();
    let file = t.state_file();
    assert_eq!(
        pair_skips::skip(&t.vault, "api-review", "missing")
            .unwrap_err()
            .code,
        "SKILL_NOT_FOUND"
    );
    assert_eq!(
        pair_skips::skip(&t.vault, "api-review", "api-review")
            .unwrap_err()
            .code,
        "PAIR_SKIP_INVALID"
    );
    assert!(!file.exists());
    // Restoring a pair that was never skipped creates no file.
    pair_skips::restore(&t.vault, "api-review", "ui-review").unwrap();
    assert!(!file.exists());
    fs::write(&file, b"not json").unwrap();
    for error in [
        pair_skips::skipped(&t.vault).unwrap_err(),
        pair_skips::skip(&t.vault, "api-review", "ui-review").unwrap_err(),
        pair_skips::restore(&t.vault, "api-review", "ui-review").unwrap_err(),
    ] {
        assert_eq!(error.code, "PAIR_SKIPS_INVALID");
    }
    assert_eq!(fs::read(&file).unwrap(), b"not json");
}

#[test]
fn skipping_with_legacy_state_is_refused_like_every_other_state_write() {
    let temp = Temp::new();
    let legacy = temp.root.join(".skillsbox");
    fs::create_dir(&legacy).unwrap();
    let vault = Vault::new(temp.vault.root.clone(), legacy.join("index.db"));
    let error = pair_skips::skip(&vault, "api-review", "ui-review")
        .expect_err("legacy state is read-only until kinana migrate");
    assert_eq!(error.code, "MIGRATION_REQUIRED", "{error:?}");
    assert_eq!(fs::read_dir(&legacy).unwrap().count(), 0);
}
