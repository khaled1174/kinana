//! 0.8 phase 1 (KIN-28): the real SMB runs. They run only when
//! `KINANA_TEST_SMB_DIR` names a test folder on a mounted SMB share, and
//! skip themselves when it is not set (owner, 2026-12-05: no default path):
//!
//! ```text
//! KINANA_TEST_SMB_DIR=/Volumes/<share>/<test folder> \
//!   scripts/test-without-agents.sh cargo test -p kinana --test network_smb -- --nocapture
//! ```
//!
//! The vault stays in a temporary folder on this Mac's disk; only the
//! projects are on the share. Each run makes a new folder
//! `run-<date>-<time>-<pid>` under the test folder and leaves it there for
//! the record; it never deletes anything on the share. A test folder that is
//! not an existing folder under `/Volumes/` is refused by the test itself.
#[allow(dead_code)]
mod support;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use support::Sandbox;

fn run(sandbox: &Sandbox, args: &[&str]) -> (i32, Value) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_VOLUME")
        .env_remove("KINANA_TEST_NETWORK_FAULT")
        .arg("--vault")
        .arg(&sandbox.vault)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{args:?}: {error}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap(), value)
}

fn ok(sandbox: &Sandbox, args: &[&str]) -> Value {
    let (code, value) = run(sandbox, args);
    assert_eq!(code, 0, "{args:?}: {value}");
    value
}

/// Every node under `root`: file bytes, link targets, and "dir".
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, at: &Path, values: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if metadata.file_type().is_symlink() {
                values.insert(
                    relative,
                    fs::read_link(&path)
                        .unwrap()
                        .as_os_str()
                        .as_encoded_bytes()
                        .to_vec(),
                );
            } else if metadata.is_dir() {
                values.insert(relative, b"dir".to_vec());
                visit(root, &path, values);
            } else {
                values.insert(relative, fs::read(path).unwrap());
            }
        }
    }
    let mut values = BTreeMap::new();
    visit(root, root, &mut values);
    values
}

fn assert_no_staging(root: &Path) {
    let left = tree(root)
        .into_keys()
        .filter(|path| {
            path.components().any(|part| {
                let name = part.as_os_str().to_string_lossy();
                name.starts_with(".skillsbox-activation-") || name.starts_with(".skillsbox-lock-")
            })
        })
        .collect::<Vec<_>>();
    assert!(left.is_empty(), "staging left behind: {left:?}");
}

fn approve_description(sandbox: &Sandbox, id: &str, text: &str) {
    let vault = kinana_core::vault::Vault::new(
        sandbox.vault.clone(),
        sandbox.home.join(".kinana/index-v2.db"),
    );
    let mut metadata = kinana_core::edit::read_metadata(&vault, id).unwrap();
    metadata.description.active = "improved".into();
    metadata.description.improved = Some(text.into());
    metadata.description.approved_at = Some("2026-12-04".into());
    kinana_core::edit::apply(
        &vault,
        &BTreeMap::from([(id.to_owned(), metadata)]),
        "Approve fixture description",
        false,
    )
    .unwrap();
}

/// A new run folder under the test folder `KINANA_TEST_SMB_DIR`, kept
/// after the run; `None` (the test skips) when the variable is not set.
fn run_folder() -> Option<PathBuf> {
    let Some(base) = std::env::var_os("KINANA_TEST_SMB_DIR") else {
        println!("skipped: KINANA_TEST_SMB_DIR is not set");
        return None;
    };
    let base = PathBuf::from(base);
    assert!(
        base.is_absolute()
            && base.starts_with("/Volumes")
            && base.components().count() > 3
            && !base
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir)),
        "the SMB tests write only under a folder of a mounted volume, not {}",
        base.display()
    );
    assert!(base.is_dir(), "{} is not mounted", base.display());
    let stamp = std::process::Command::new("/bin/date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .unwrap();
    let folder = base.join(format!(
        "run-{}-{}",
        String::from_utf8_lossy(&stamp.stdout).trim(),
        std::process::id()
    ));
    fs::create_dir(&folder).unwrap();
    println!("SMB run folder: {}", folder.display());
    Some(folder)
}

/// On the owner's SMB share: consent is required, then activation, update
/// and removal work in copy (the default there) and in link mode, the link
/// carries the warning, nothing is left in staging, and the project returns
/// to its first state.
#[test]
fn use_update_and_unuse_in_both_modes_on_the_real_smb_share() {
    let Some(folder) = run_folder() else {
        return;
    };
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let source = sandbox.root.join("source");
    fs::create_dir_all(source.join("assets")).unwrap();
    fs::write(source.join("assets/data.bin"), [0, 1, 255]).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: smb-probe\ndescription: Review network projects\n---\n\n# Body\n",
    )
    .unwrap();
    let id: String = ok(&sandbox, &["add", source.to_str().unwrap()])["imported"][0]
        .as_str()
        .unwrap()
        .into();
    let dist = sandbox.vault.join("dist").join(&id);
    for (round, mode) in ["copy", "link"].into_iter().enumerate() {
        let project = folder.join(format!("project-{mode}"));
        fs::create_dir(&project).unwrap();
        fs::write(project.join(".gitignore"), "keep-existing\n").unwrap();
        let path = project.to_str().unwrap();
        let first = tree(&project);
        let status = ok(&sandbox, &["network-project", "--project", path]);
        assert_eq!(status["network"], true, "{status}");
        assert_eq!(status["volume"], "smbfs", "{status}");
        // Without consent: refused, nothing written.
        let (code, refused) = run(
            &sandbox,
            &[
                "use",
                &id,
                "--project",
                path,
                "--agent",
                "claude",
                "--mode",
                mode,
            ],
        );
        assert_eq!(code, 2, "{refused}");
        assert_eq!(refused["error"]["code"], "NETWORK_PROJECT_CONSENT_REQUIRED");
        assert_eq!(tree(&project), first);
        // Activate: copy is the default there, link is asked for.
        let mut args = vec!["use", id.as_str(), "--project", path, "--agent", "claude"];
        if mode == "link" {
            args.extend(["--mode", "link"]);
        }
        let mut accepted = args.clone();
        accepted.push("--accept-network-project");
        let report = ok(&sandbox, &accepted);
        println!("{mode} use: {report}");
        assert_eq!(report["items"][0]["mode"], mode, "{report}");
        assert_eq!(report["network"]["volume"], "smbfs", "{report}");
        assert_eq!(
            report["network"]["links_local_only"],
            mode == "link",
            "{report}"
        );
        let target = project.join(".claude/skills/smb-probe");
        if mode == "link" {
            assert_eq!(fs::read_link(&target).unwrap(), dist);
        } else {
            assert_eq!(
                kinana_core::hash::hash_directory(&target).unwrap(),
                kinana_core::hash::hash_directory(&dist).unwrap()
            );
        }
        assert_no_staging(&project);
        // Update after the vault changed.
        let text = format!("Review projects on the SMB share, round {round}");
        approve_description(&sandbox, &id, &text);
        let updated = ok(&sandbox, &args);
        println!("{mode} update: {updated}");
        assert!(
            fs::read_to_string(target.join("SKILL.md"))
                .unwrap()
                .contains(&text)
        );
        if mode == "copy" {
            assert_eq!(updated["changed"], true, "{updated}");
            assert_eq!(
                kinana_core::hash::hash_directory(&target).unwrap(),
                kinana_core::hash::hash_directory(&dist).unwrap()
            );
        }
        assert_no_staging(&project);
        // Remove: the project is as it was.
        let removed = ok(&sandbox, &["unuse", &id, "--project", path]);
        println!("{mode} unuse: {removed}");
        assert_eq!(tree(&project), first, "{mode}: the project is as it was");
        assert_no_staging(&project);
        // The consent is withdrawn (it is kept on this Mac, not on the share).
        let revoked = ok(
            &sandbox,
            &["network-project", "--project", path, "--revoke"],
        );
        assert_eq!(revoked["consented"], false, "{revoked}");
    }
}
