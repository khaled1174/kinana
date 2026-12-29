//! 0.8 phase 1 (KIN-28, owner decision 2026-12-04): projects on network
//! volumes. The debug-only `KINANA_TEST_NETWORK_VOLUME` (one path, or several
//! joined by `:`) reports local folders as smbfs and makes them behave as
//! the owner's SMB share did in the probe: F_FULLFSYNC and exclusive renames
//! fail with ENOTSUP and a renamed node reports another mode. These tests
//! write to no network disk; the real SMB runs are in `network_smb.rs`.
#[allow(dead_code)]
mod support;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use support::Sandbox;

fn network_env(paths: &[&Path]) -> OsString {
    std::env::join_paths(paths).unwrap()
}

/// Run the CLI with `network` reported as smbfs and the extra variables.
fn run(
    sandbox: &Sandbox,
    network: &[&Path],
    extra: &[(&str, &str)],
    args: &[&str],
) -> (i32, Value) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"));
    command
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_FAULT");
    if !network.is_empty() {
        command.env("KINANA_TEST_NETWORK_VOLUME", network_env(network));
    }
    for (key, value) in extra {
        command.env(key, value);
    }
    let output = command
        .arg("--vault")
        .arg(&sandbox.vault)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{args:?}: {error}: {text} {}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap(), value)
}

fn ok(sandbox: &Sandbox, network: &[&Path], args: &[&str]) -> Value {
    let (code, value) = run(sandbox, network, &[], args);
    assert_eq!(code, 0, "{args:?}: {value}");
    value
}

fn refused(sandbox: &Sandbox, network: &[&Path], args: &[&str], code: &str) -> Value {
    let (exit, value) = run(sandbox, network, &[], args);
    assert_eq!(exit, 2, "{args:?}: {value}");
    assert_eq!(value["error"]["code"], code, "{args:?}: {value}");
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

/// No staging folder of any Kinana writer is left anywhere under `root`.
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

fn add(sandbox: &Sandbox, label: &str, name: &str) -> String {
    let source = sandbox.root.join(format!("source-{label}"));
    fs::create_dir_all(source.join("assets")).unwrap();
    fs::write(source.join("assets/data.bin"), [0, 1, 255]).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Review network projects\n---\n\n# Body\n"),
    )
    .unwrap();
    ok(sandbox, &[], &["add", source.to_str().unwrap()])["imported"][0]
        .as_str()
        .unwrap()
        .into()
}

fn project(sandbox: &Sandbox, name: &str) -> PathBuf {
    let path = sandbox.root.join(name);
    fs::create_dir(&path).unwrap();
    fs::write(path.join(".gitignore"), "keep-existing\n").unwrap();
    path
}

/// 0.8 item N1: a project on a network volume needs the user's consent
/// once. Without it every writing command and its preview is refused with
/// `NETWORK_PROJECT_CONSENT_REQUIRED` (exit 2) and nothing is written. The
/// CLI consents only through the explicit `--accept-network-project` flag,
/// which records the consent for the project (a preview records nothing);
/// `network-project` shows, records and withdraws it.
#[test]
fn a_network_project_needs_consent_and_consent_can_be_withdrawn() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "consent", "consent-probe");
    let project = project(&sandbox, "network-project");
    let path = project.to_str().unwrap();
    let net = [project.as_path()];
    let before = tree(&project);
    let use_args = |extra: &[&'static str]| {
        let mut args = vec![
            "use",
            id.as_str(),
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            "copy",
        ];
        args.extend_from_slice(extra);
        args
    };
    for args in [use_args(&[]), use_args(&["--dry-run"])] {
        let value = refused(&sandbox, &net, &args, "NETWORK_PROJECT_CONSENT_REQUIRED");
        let message = value["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(path) && message.contains("smbfs"),
            "{message}"
        );
        assert!(message.contains("--accept-network-project"), "{message}");
    }
    refused(
        &sandbox,
        &net,
        &["unuse", &id, "--project", path],
        "NETWORK_PROJECT_CONSENT_REQUIRED",
    );
    let status = ok(&sandbox, &net, &["network-project", "--project", path]);
    assert_eq!(status["network"], true, "{status}");
    assert_eq!(status["volume"], "smbfs", "{status}");
    assert_eq!(status["consented"], false, "{status}");
    // A preview with the flag is allowed and records nothing.
    ok(
        &sandbox,
        &net,
        &use_args(&["--dry-run", "--accept-network-project"]),
    );
    assert_eq!(
        ok(&sandbox, &net, &["network-project", "--project", path])["consented"],
        false
    );
    // A writing command with the flag records the consent (here an unuse
    // with nothing to remove, so nothing is written in the project).
    ok(
        &sandbox,
        &net,
        &["unuse", &id, "--project", path, "--accept-network-project"],
    );
    assert_eq!(
        ok(&sandbox, &net, &["network-project", "--project", path])["consented"],
        true
    );
    ok(&sandbox, &net, &use_args(&["--dry-run"]));
    // Withdrawn: refused again.
    let revoked = ok(
        &sandbox,
        &net,
        &["network-project", "--project", path, "--revoke"],
    );
    assert_eq!(revoked["consented"], false, "{revoked}");
    assert_eq!(revoked["changed"], true, "{revoked}");
    refused(
        &sandbox,
        &net,
        &use_args(&["--dry-run"]),
        "NETWORK_PROJECT_CONSENT_REQUIRED",
    );
    let accepted = ok(
        &sandbox,
        &net,
        &["network-project", "--project", path, "--accept"],
    );
    assert_eq!(accepted["consented"], true, "{accepted}");
    ok(&sandbox, &net, &use_args(&["--dry-run"]));
    assert_eq!(tree(&project), before, "nothing was written in the project");
    assert_no_staging(&project);
    // A local project is not a network project and needs no consent.
    let local = self::project(&sandbox, "local-project");
    let status = ok(
        &sandbox,
        &[],
        &["network-project", "--project", local.to_str().unwrap()],
    );
    assert_eq!(status["network"], false, "{status}");
    assert_eq!(status["consented"], false, "{status}");
}

/// 0.8 item N1: the vault stays on the Mac's disk. With the vault on a
/// network volume, activation is refused with `NETWORK_VOLUME_UNSUPPORTED`
/// for a local project and for a consented network project alike, and so is
/// a vault write such as `remove`; nothing is written in either place.
#[test]
fn the_vault_on_a_network_volume_stays_refused_for_a_consented_project() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "vault", "vault-probe");
    let network_project = project(&sandbox, "network-project");
    let local_project = project(&sandbox, "local-project");
    let net = [sandbox.vault.as_path(), network_project.as_path()];
    let vault_before = tree(&sandbox.vault);
    let project_before = tree(&network_project);
    for (project, extra) in [
        (&local_project, None),
        (&network_project, Some("--accept-network-project")),
    ] {
        let mut args = vec![
            "use",
            id.as_str(),
            "--project",
            project.to_str().unwrap(),
            "--agent",
            "claude",
            "--mode",
            "copy",
        ];
        args.extend(extra);
        let value = refused(&sandbox, &net, &args, "NETWORK_VOLUME_UNSUPPORTED");
        let message = value["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(sandbox.vault.to_str().unwrap()),
            "the vault is named: {message}"
        );
    }
    refused(
        &sandbox,
        &net,
        &["remove", &id],
        "NETWORK_VOLUME_UNSUPPORTED",
    );
    assert_eq!(
        tree(&sandbox.vault),
        vault_before,
        "nothing written in the vault"
    );
    assert_eq!(
        tree(&network_project),
        project_before,
        "nothing written in the project"
    );
    assert_no_staging(&sandbox.root);
    assert!(
        tree(&local_project).len() == 1,
        "only .gitignore in the local project"
    );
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

/// 0.8 item N2: on a consented network project, activation, update and
/// removal work in both modes although the volume refuses F_FULLFSYNC and
/// exclusive renames (ENOTSUP, as the owner's SMB share did) and reports
/// another mode for a renamed node: Kinana falls back to a plain fsync and a
/// checked rename, syncs the folder and reads every published node back.
/// Nothing is left in staging, and the project returns to its first state.
#[test]
fn use_update_and_unuse_work_in_both_modes_on_a_simulated_network_project() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "modes", "modes-probe");
    let project = project(&sandbox, "network-project");
    let path = project.to_str().unwrap();
    let net = [project.as_path()];
    let first = tree(&project);
    let target = project.join(".claude/skills/modes-probe");
    let dist = sandbox.vault.join("dist").join(&id);
    let use_mode = |mode: &'static str, accept: bool| {
        let mut args = vec![
            "use",
            id.as_str(),
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            mode,
        ];
        if accept {
            args.push("--accept-network-project");
        }
        ok(&sandbox, &net, &args)
    };
    let same_as_dist = |target: &Path| {
        assert_eq!(
            kinana_core::hash::hash_directory(target).unwrap(),
            kinana_core::hash::hash_directory(&dist).unwrap()
        );
    };
    // Copy: activate, update after the vault changed, remove.
    let report = use_mode("copy", true);
    assert_eq!(report["items"][0]["mode"], "copy", "{report}");
    assert!(fs::symlink_metadata(&target).unwrap().is_dir());
    same_as_dist(&target);
    assert_no_staging(&project);
    approve_description(&sandbox, &id, "Review projects kept on a network share");
    let updated = use_mode("copy", false);
    assert_eq!(updated["changed"], true, "{updated}");
    same_as_dist(&target);
    assert!(
        fs::read_to_string(target.join("SKILL.md"))
            .unwrap()
            .contains("network share")
    );
    assert_no_staging(&project);
    ok(&sandbox, &net, &["unuse", &id, "--project", path]);
    assert_eq!(tree(&project), first, "the project is as it was");
    // Link: activate, update to a copy and back, remove.
    use_mode("link", false);
    assert_eq!(fs::read_link(&target).unwrap(), dist);
    assert_no_staging(&project);
    use_mode("copy", false);
    assert!(fs::symlink_metadata(&target).unwrap().is_dir());
    same_as_dist(&target);
    use_mode("link", false);
    assert_eq!(fs::read_link(&target).unwrap(), dist);
    assert_no_staging(&project);
    ok(&sandbox, &net, &["unuse", &id, "--project", path]);
    assert_eq!(tree(&project), first, "the project is as it was");
    assert_no_staging(&project);
}

/// 0.8 item N3: a connection lost mid-write, **simulated** (no disk is
/// disconnected): the debug-only `KINANA_TEST_NETWORK_FAULT` makes the first
/// matching step on a simulated network folder fail once with ENOTCONN (57),
/// as a dropped SMB session does, or (`digest`) makes the re-read differ
/// from what was written. The points: `sync` (after the write, before the
/// rename), `rename` (publishing the staged node), `reread` (reading the
/// published node back) and `digest` (what was read back does not match).
/// At each point, on a first activation and on an update: the command fails
/// with exit 1, the error names the operation, the path and the OS error
/// with its number, the project is as it was before the command, no
/// staging folder is left, and the same command without the fault succeeds.
#[test]
fn a_simulated_disconnect_mid_write_rolls_back_and_names_operation_path_and_os_error() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "fault", "fault-probe");
    let project = project(&sandbox, "network-project");
    let path = project.to_str().unwrap();
    let net = [project.as_path()];
    let target = project.join(".claude/skills/fault-probe");
    ok(
        &sandbox,
        &net,
        &["network-project", "--project", path, "--accept"],
    );
    let faulted = |point: &str, mode: &str, label: &str| {
        let before = tree(&project);
        let vault_before = tree(&sandbox.vault);
        let args = [
            "use",
            id.as_str(),
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            mode,
        ];
        let (code, value) = run(
            &sandbox,
            &net,
            &[("KINANA_TEST_NETWORK_FAULT", point)],
            &args,
        );
        assert_eq!(code, 1, "{point} {mode} {label}: {value}");
        let error = &value["error"];
        assert_eq!(error["code"], "IO_ERROR", "{point} {mode} {label}: {value}");
        let message = error["message"].as_str().unwrap();
        let operation = match point {
            "sync" => "fsync failed for ",
            "rename" => "rename to ",
            _ => "verify (re-read) failed for ",
        };
        assert!(message.contains(operation), "{point} {label}: {message}");
        assert!(
            message.contains(path),
            "{point} {label}: the path: {message}"
        );
        if point == "digest" {
            assert_eq!(error["reason_code"], "IO_VERIFY_MISMATCH", "{value}");
        } else {
            assert!(
                message.contains("(os error 57)"),
                "{point} {label}: {message}"
            );
        }
        assert_eq!(
            tree(&project),
            before,
            "{point} {mode} {label}: rolled back"
        );
        assert_eq!(
            tree(&sandbox.vault),
            vault_before,
            "{point} {mode} {label}: vault"
        );
        assert_no_staging(&project);
        assert_no_staging(&sandbox.vault);
        ok(&sandbox, &net, &args);
        assert_no_staging(&project);
    };
    for (round, point) in ["sync", "rename", "reread", "digest"]
        .into_iter()
        .enumerate()
    {
        for mode in ["copy", "link"] {
            faulted(point, mode, "first activation");
            assert!(fs::symlink_metadata(&target).is_ok());
            ok(&sandbox, &net, &["unuse", &id, "--project", path]);
        }
        ok(
            &sandbox,
            &net,
            &[
                "use",
                &id,
                "--project",
                path,
                "--agent",
                "claude",
                "--mode",
                "copy",
            ],
        );
        approve_description(
            &sandbox,
            &id,
            &format!("Review network projects, round {round}"),
        );
        faulted(point, "copy", "update");
        assert!(
            fs::read_to_string(target.join("SKILL.md"))
                .unwrap()
                .contains(&format!("round {round}"))
        );
        ok(&sandbox, &net, &["unuse", &id, "--project", path]);
    }
}

/// 0.8 item N4 (owner decision 2026-12-04): on a network project `use`
/// without `--mode` copies; on a local project it still links. A link on a
/// network project is allowed with a warning, in `warnings` and in the
/// `network` object (`links_local_only`), because the link points to the
/// vault on this Mac and is broken from any other machine and from the
/// server itself. A copy carries the `network` object without the warning;
/// a local project carries neither.
#[test]
fn copy_is_the_default_mode_and_link_carries_a_warning_on_a_network_project() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "default", "default-probe");
    let network = project(&sandbox, "network-project");
    let local = project(&sandbox, "local-project");
    let net = [network.as_path()];
    let warned = |report: &Value| {
        report["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| {
                warning
                    .as_str()
                    .unwrap()
                    .contains("broken from any other machine")
            })
    };
    let path = network.to_str().unwrap();
    let base = ["use", id.as_str(), "--project", path, "--agent", "claude"];
    // The preview resolves the same default.
    let preview = ok(
        &sandbox,
        &net,
        &[&base[..], &["--accept-network-project", "--dry-run"]].concat(),
    );
    assert_eq!(preview["items"][0]["mode"], "copy", "{preview}");
    let copied = ok(
        &sandbox,
        &net,
        &[&base[..], &["--accept-network-project"]].concat(),
    );
    assert_eq!(copied["items"][0]["mode"], "copy", "{copied}");
    assert!(
        fs::symlink_metadata(network.join(".claude/skills/default-probe"))
            .unwrap()
            .is_dir()
    );
    assert_eq!(copied["network"]["volume"], "smbfs", "{copied}");
    assert_eq!(copied["network"]["links_local_only"], false, "{copied}");
    assert!(!warned(&copied), "{copied}");
    let linked = ok(&sandbox, &net, &[&base[..], &["--mode", "link"]].concat());
    assert_eq!(linked["items"][0]["mode"], "link", "{linked}");
    assert!(
        fs::symlink_metadata(network.join(".claude/skills/default-probe"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(linked["network"]["links_local_only"], true, "{linked}");
    assert!(warned(&linked), "{linked}");
    // A local project: link by default, no network object, no warning.
    let local_path = local.to_str().unwrap();
    let here = ok(
        &sandbox,
        &net,
        &["use", &id, "--project", local_path, "--agent", "claude"],
    );
    assert_eq!(here["items"][0]["mode"], "link", "{here}");
    assert!(here.get("network").is_none(), "{here}");
    assert!(!warned(&here), "{here}");
}

fn consent_fixture(command: &str) -> (Sandbox, PathBuf, String, PathBuf) {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, command, "consent-record-probe");
    let project = project(&sandbox, "network-project");
    let net = [project.as_path()];
    let path = project.to_str().unwrap();
    ok(
        &sandbox,
        &net,
        &["network-project", "--project", path, "--accept"],
    );
    if command == "unuse" {
        ok(
            &sandbox,
            &net,
            &["use", &id, "--project", path, "--agent", "claude"],
        );
    }
    if command == "adopt" {
        let target = project.join(".claude/skills/consent-record-probe");
        let dist = sandbox.vault.join("dist").join(&id);
        fs::create_dir_all(target.join("assets")).unwrap();
        fs::copy(dist.join("SKILL.md"), target.join("SKILL.md")).unwrap();
        fs::copy(dist.join("assets/data.bin"), target.join("assets/data.bin")).unwrap();
    }
    ok(
        &sandbox,
        &net,
        &["network-project", "--project", path, "--revoke"],
    );
    let state = kinana_core::state::index_path(&sandbox.home).unwrap();
    let record = fs::read_dir(state.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("network-projects-")
        })
        .unwrap();
    (sandbox, project, id, record)
}

fn consent_args<'a>(command: &'a str, path: &'a Path, id: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        command,
        "--project",
        path.to_str().unwrap(),
        "--accept-network-project",
        "--agent",
        "claude",
    ];
    if command == "adopt" {
        args.push("--yes");
    } else {
        args.push(id);
    }
    args
}

#[test]
fn corrupted_consent_record_refuses_each_command_before_changing_the_project() {
    for command in ["use", "unuse", "adopt"] {
        let (sandbox, project, id, record) = consent_fixture(command);
        let before = tree(&project);
        fs::write(&record, b"{").unwrap();
        let (exit, result) = run(
            &sandbox,
            &[&project],
            &[],
            &consent_args(command, &project, &id),
        );
        assert_eq!(exit, 1, "{command}: {result}");
        assert_eq!(result["error"]["code"], "NETWORK_CONSENT_INVALID");
        assert_eq!(tree(&project), before, "{command}");
        assert_eq!(fs::read(record).unwrap(), b"{");
    }
}

#[test]
fn an_unsuccessful_project_command_does_not_save_consent() {
    let (sandbox, project, id, record) = consent_fixture("use");
    let before = tree(&project);
    let record_before = fs::read(&record).unwrap();
    let (exit, result) = run(
        &sandbox,
        &[&project],
        &[("KINANA_TEST_NETWORK_FAULT", "rename")],
        &consent_args("use", &project, &id),
    );
    assert_eq!(exit, 1, "{result}");
    assert_eq!(tree(&project), before);
    assert_eq!(fs::read(record).unwrap(), record_before);
}

#[cfg(unix)]
#[test]
fn a_late_consent_write_failure_preserves_each_success_report_with_a_warning() {
    std::thread::scope(|threads| {
        for command in ["use", "unuse", "adopt"] {
            threads.spawn(move || {
                let (sandbox, project, id, record) = consent_fixture(command);
                let record_before = fs::read(&record).unwrap();
                // Only consent writers need the state directory lock. Reads
                // and the project transaction can still complete.
                let state_directory = fs::File::open(record.parent().unwrap()).unwrap();
                state_directory.lock().unwrap();
                let report = ok(&sandbox, &[&project], &consent_args(command, &project, &id));
                let target = project.join(".claude/skills/consent-record-probe");
                let warnings = match command {
                    "use" => {
                        assert!(target.is_dir());
                        assert_eq!(report["changed"], true);
                        &report["warnings"]
                    }
                    "unuse" => {
                        assert!(!target.exists());
                        assert_eq!(report["changed"], true);
                        &report["warnings"]
                    }
                    _ => {
                        assert!(target.is_symlink());
                        assert_eq!(report["activation"]["changed"], true);
                        &report["activation"]["warnings"]
                    }
                };
                assert!(
                    warnings.as_array().unwrap().iter().any(|warning| warning
                        .as_str()
                        .unwrap()
                        .contains("network consent could not be saved")),
                    "{command}: {report}"
                );
                assert_eq!(fs::read(record).unwrap(), record_before);
            });
        }
    });
}
