//! Regression tests for the independent security review of 0.8 (phase 4),
//! KIN-28 (projects on network volumes). Each test is named after the review
//! finding it fixes. Only the debug-only `KINANA_TEST_NETWORK_VOLUME`
//! simulation on local temporary folders is used: nothing is written to
//! /Volumes.
#[allow(dead_code)]
mod support;
use serde_json::Value;
use std::{fs, path::Path, path::PathBuf};
use support::Sandbox;

fn run(sandbox: &Sandbox, network: &[&Path], args: &[&str]) -> (i32, Value) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"));
    command
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_FAULT")
        .env_remove("KINANA_TEST_NETWORK_RACE");
    if !network.is_empty() {
        command.env(
            "KINANA_TEST_NETWORK_VOLUME",
            std::env::join_paths(network).unwrap(),
        );
    }
    let output = command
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

fn add(sandbox: &Sandbox, name: &str) -> String {
    let source = sandbox.root.join(format!("source-{name}"));
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Review network projects\n---\n\n# Body\n"),
    )
    .unwrap();
    let (code, value) = run(sandbox, &[], &["add", source.to_str().unwrap()]);
    assert_eq!(code, 0, "{value}");
    value["imported"][0].as_str().unwrap().into()
}

fn project(sandbox: &Sandbox, name: &str) -> PathBuf {
    let path = sandbox.root.join(name);
    fs::create_dir(&path).unwrap();
    path
}

fn consented(sandbox: &Sandbox, project: &Path) -> bool {
    let (code, status) = run(
        sandbox,
        &[project],
        &["network-project", "--project", project.to_str().unwrap()],
    );
    assert_eq!(code, 0, "{status}");
    status["consented"].as_bool().unwrap()
}

/// P1-a: `--accept-network-project` recorded the consent before the command
/// ran, so a command refused for another reason (here: the vault on a
/// network volume) left it recorded. It is recorded only after the command
/// succeeds.
#[test]
fn p1a_consent_is_not_recorded_when_the_command_is_refused() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "probe-a");
    let network_project = project(&sandbox, "network-project");
    let path = network_project.to_str().unwrap();
    let net = [sandbox.vault.as_path(), network_project.as_path()];
    for mode in ["copy", "link"] {
        let args = [
            "use",
            &id,
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            mode,
            "--accept-network-project",
        ];
        let (code, value) = run(&sandbox, &net, &args);
        assert_eq!(code, 2, "{args:?}: {value}");
        assert_eq!(
            value["error"]["code"], "NETWORK_VOLUME_UNSUPPORTED",
            "{value}"
        );
        assert!(!consented(&sandbox, &network_project), "{args:?}");
    }
    // A command that succeeds records it.
    let (code, value) = run(
        &sandbox,
        &[network_project.as_path()],
        &[
            "use",
            &id,
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            "copy",
            "--accept-network-project",
        ],
    );
    assert_eq!(code, 0, "{value}");
    assert!(consented(&sandbox, &network_project));
}

/// P1-b: `unuse` did not check the vault root. With the vault reported as
/// smbfs, `use` was refused but `unuse` on a consented network project ran.
/// It is refused as `use` is (recommendation of the implementer, waiting
/// for the owner), and nothing is removed.
#[test]
fn p1b_unuse_is_refused_with_the_vault_on_a_network_volume() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "probe-b");
    let network_project = project(&sandbox, "network-project");
    let path = network_project.to_str().unwrap();
    // Activated while only the project is reported as network.
    let (code, value) = run(
        &sandbox,
        &[network_project.as_path()],
        &[
            "use",
            &id,
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            "copy",
            "--accept-network-project",
        ],
    );
    assert_eq!(code, 0, "{value}");
    let target = network_project.join(".claude/skills/probe-b");
    assert!(target.is_dir());
    // Now the vault is on the network volume too.
    let net = [sandbox.vault.as_path(), network_project.as_path()];
    for args in [
        vec!["unuse", id.as_str(), "--project", path],
        vec!["--dry-run", "unuse", id.as_str(), "--project", path],
    ] {
        let (code, value) = run(&sandbox, &net, &args);
        assert_eq!(code, 2, "{args:?}: {value}");
        assert_eq!(
            value["error"]["code"], "NETWORK_VOLUME_UNSUPPORTED",
            "{value}"
        );
        let message = value["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(sandbox.vault.to_str().unwrap()),
            "{message}"
        );
        assert!(target.is_dir(), "{args:?}");
    }
    // Back on this Mac's disk, it runs.
    let (code, value) = run(
        &sandbox,
        &[network_project.as_path()],
        &["unuse", &id, "--project", path],
    );
    assert_eq!(code, 0, "{value}");
    assert!(!target.exists());
}

/// `use` with `--accept-network-project` on `project`, reported as smbfs,
/// with the debug-only race `race` (`target` or `parent`) at the first
/// publication of a target named `name` (any target with `None`).
fn use_with_race(
    sandbox: &Sandbox,
    id: &str,
    project: &Path,
    mode: &str,
    (race, name): (&str, Option<&str>),
    outside: &Path,
) -> (i32, Value) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"));
    command.env_remove("KINANA_TEST_NETWORK_RACE_NAME");
    if let Some(name) = name {
        command.env("KINANA_TEST_NETWORK_RACE_NAME", name);
    }
    let output = command
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_FAULT")
        .env("KINANA_TEST_NETWORK_VOLUME", project)
        .env("KINANA_TEST_NETWORK_RACE", race)
        .env("KINANA_TEST_NETWORK_RACE_OUTSIDE", outside)
        .arg("--vault")
        .arg(&sandbox.vault)
        .arg("--json")
        .args([
            "use",
            id,
            "--project",
            project.to_str().unwrap(),
            "--agent",
            "claude",
        ])
        .args(["--mode", mode, "--accept-network-project"])
        .output()
        .unwrap();
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{mode} {race}: {error}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap(), value)
}

/// I3 (important): a network volume refuses the exclusive rename, so the
/// publication checked the target and then renamed by path. **Simulated**
/// (the debug-only `KINANA_TEST_NETWORK_RACE` on a local folder reported
/// as smbfs; nothing is written on /Volumes): after the checks, a file of
/// another program appears at the target, or the folder holding it is
/// replaced by a link to a folder outside the project. The command is
/// refused, the other program's file is kept, and nothing is written
/// outside the project.
#[test]
fn i3_a_race_at_publication_on_a_network_volume_is_refused() {
    for mode in ["link", "copy"] {
        for race in ["target", "parent"] {
            let sandbox = Sandbox::new();
            sandbox.initialize();
            let id = add(&sandbox, "probe-race");
            let network_project = project(&sandbox, "network-project");
            let outside = project(&sandbox, "outside");
            let (code, value) = use_with_race(
                &sandbox,
                &id,
                &network_project,
                mode,
                (race, None),
                &outside,
            );
            assert_ne!(code, 0, "{mode} {race}: {value}");
            assert_eq!(
                value["error"]["code"], "ACTIVATION_CONFLICT",
                "{mode} {race}: {value}"
            );
            let target = network_project.join(".claude/skills/probe-race");
            if race == "target" {
                assert_eq!(
                    fs::read_to_string(&target).ok().as_deref(),
                    Some("written by another program\n"),
                    "{mode}: {value}"
                );
            } else {
                assert!(
                    fs::symlink_metadata(network_project.join(".claude/skills"))
                        .unwrap()
                        .file_type()
                        .is_symlink(),
                    "{mode}: the race ran"
                );
                let written = fs::read_dir(&outside).unwrap().count();
                assert_eq!(written, 0, "{mode}: written outside the project: {value}");
            }
            assert!(!consented(&sandbox, &network_project), "{mode} {race}");
        }
    }
}

/// I3, the project's lock file (a file, in both modes): a file of another
/// program that appears at `.kinana.lock` after the checks is not replaced.
#[test]
fn i3_a_file_put_at_the_lock_file_during_publication_is_kept() {
    for mode in ["link", "copy"] {
        let sandbox = Sandbox::new();
        sandbox.initialize();
        let id = add(&sandbox, "probe-lock");
        let network_project = project(&sandbox, "network-project");
        let outside = project(&sandbox, "outside");
        let race = ("target", Some(".kinana.lock"));
        let (code, value) = use_with_race(&sandbox, &id, &network_project, mode, race, &outside);
        assert_ne!(code, 0, "{mode}: {value}");
        assert_eq!(
            value["error"]["code"], "ACTIVATION_CONFLICT",
            "{mode}: {value}"
        );
        assert_eq!(
            fs::read_to_string(network_project.join(".kinana.lock"))
                .ok()
                .as_deref(),
            Some("written by another program\n"),
            "{mode}: {value}"
        );
        assert!(!consented(&sandbox, &network_project), "{mode}");
    }
}

/// N5 (security re-review of 0.8, round 2): the rollback checked what was
/// published at the target and then removed it by path, so a folder on the
/// way replaced by a link in between made it remove a node outside the
/// project. **Simulated** (debug-only `KINANA_TEST_NETWORK_FAULT=reread`
/// fails the publication's read-back so it is rolled back, and
/// `KINANA_TEST_REMOVAL_RACE=parent` replaces `.claude/skills` with a link to
/// a folder outside the project between the check and the removal; nothing
/// is written on /Volumes). Nothing outside the project is removed.
#[test]
fn n5_a_rollback_removal_does_not_follow_a_folder_replaced_by_a_link() {
    for mode in ["copy", "link"] {
        let sandbox = Sandbox::new();
        sandbox.initialize();
        let id = add(&sandbox, "probe-removal");
        let network_project = project(&sandbox, "network-project");
        let outside = project(&sandbox, "outside");
        // What the removal would reach through the link: a folder for a
        // copy, a file for a link.
        let decoy = outside.join("probe-removal");
        if mode == "copy" {
            fs::create_dir(&decoy).unwrap();
            fs::write(decoy.join("keep.txt"), "another program's data\n").unwrap();
        } else {
            fs::write(&decoy, "another program's data\n").unwrap();
        }
        let before = fs::read_dir(&outside).unwrap().count();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &sandbox.home)
            .env("USERPROFILE", &sandbox.home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env_remove("KINANA_TEST_NETWORK_RACE")
            .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
            .env("KINANA_TEST_NETWORK_FAULT", "reread")
            .env("KINANA_TEST_REMOVAL_RACE", "parent")
            .env("KINANA_TEST_REMOVAL_RACE_NAME", "probe-removal")
            .env("KINANA_TEST_REMOVAL_RACE_OUTSIDE", &outside)
            .arg("--vault")
            .arg(&sandbox.vault)
            .arg("--json")
            .args(["use", &id, "--project", network_project.to_str().unwrap()])
            .args([
                "--agent",
                "claude",
                "--mode",
                mode,
                "--accept-network-project",
            ])
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_ne!(output.status.code(), Some(0), "{mode}: {value}");
        assert!(
            fs::symlink_metadata(network_project.join(".claude/skills"))
                .unwrap()
                .file_type()
                .is_symlink(),
            "{mode}: the race ran: {value}"
        );
        if mode == "copy" {
            assert_eq!(
                fs::read_to_string(decoy.join("keep.txt")).ok().as_deref(),
                Some("another program's data\n"),
                "{mode}: removed outside the project: {value}"
            );
        } else {
            assert_eq!(
                fs::read_to_string(&decoy).ok().as_deref(),
                Some("another program's data\n"),
                "{mode}: removed outside the project: {value}"
            );
        }
        assert_eq!(
            fs::read_dir(&outside).unwrap().count(),
            before,
            "{mode}: {value}"
        );
    }
}

/// N5, cleanup half (security re-review of 0.8, round 3 cross-review): the
/// cleanup removed the staged `new` node by path as well. **Simulated**
/// (debug-only `KINANA_TEST_NETWORK_FAULT=rename` fails the first
/// publication so its staged `new` is cleaned up, and
/// `KINANA_TEST_REMOVAL_RACE=parent` with `_NAME=new` replaces the staging
/// folder with a link to a folder outside the project between the check and
/// the removal; nothing is written on /Volumes). In both modes nothing
/// outside the project is removed.
#[test]
fn n5_b_cleanup_removal_does_not_follow_a_staging_folder_replaced_by_a_link() {
    for mode in ["copy", "link"] {
        let sandbox = Sandbox::new();
        sandbox.initialize();
        let id = add(&sandbox, "probe-cleanup");
        let network_project = project(&sandbox, "network-project");
        let outside = project(&sandbox, "outside");
        // What a removal by path would reach through the link: a folder
        // with a file for a staged copy, a file for a staged link.
        let decoy = outside.join("new");
        if mode == "copy" {
            fs::create_dir(&decoy).unwrap();
            fs::write(decoy.join("keep.txt"), "another program's data\n").unwrap();
        } else {
            fs::write(&decoy, "another program's data\n").unwrap();
        }
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &sandbox.home)
            .env("USERPROFILE", &sandbox.home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env_remove("KINANA_TEST_NETWORK_RACE")
            .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
            .env("KINANA_TEST_NETWORK_FAULT", "rename")
            .env("KINANA_TEST_REMOVAL_RACE", "parent")
            .env("KINANA_TEST_REMOVAL_RACE_NAME", "new")
            .env("KINANA_TEST_REMOVAL_RACE_OUTSIDE", &outside)
            .arg("--vault")
            .arg(&sandbox.vault)
            .arg("--json")
            .args(["use", &id, "--project", network_project.to_str().unwrap()])
            .args([
                "--agent",
                "claude",
                "--mode",
                mode,
                "--accept-network-project",
            ])
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_ne!(output.status.code(), Some(0), "{mode}: {value}");
        assert_eq!(value["error"]["code"], "IO_ERROR", "{mode}: {value}");
        // The race ran: the staging folder was moved aside and a link to
        // the outside folder put in its place.
        let skills = network_project.join(".claude/skills");
        let names = fs::read_dir(&skills)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        let staging = names
            .iter()
            .find(|name| name.starts_with(".skillsbox-activation-") && !name.ends_with(".moved"))
            .unwrap_or_else(|| panic!("{mode}: no staging: {names:?} {value}"));
        assert!(
            names.contains(&format!("{staging}.moved")),
            "{mode}: {names:?} {value}"
        );
        assert!(
            fs::symlink_metadata(skills.join(staging))
                .unwrap()
                .file_type()
                .is_symlink(),
            "{mode}: the race ran: {value}"
        );
        if mode == "copy" {
            assert_eq!(
                fs::read_to_string(decoy.join("keep.txt")).ok().as_deref(),
                Some("another program's data\n"),
                "{mode}: removed outside the project: {value}"
            );
        } else {
            assert_eq!(
                fs::read_to_string(&decoy).ok().as_deref(),
                Some("another program's data\n"),
                "{mode}: removed outside the project: {value}"
            );
        }
        assert_eq!(
            fs::read_dir(&outside).unwrap().count(),
            1,
            "{mode}: {value}"
        );
    }
}

/// N4 (security re-review of 0.8, round 2): on a share that refuses hard
/// links a file is published by a rename after a check that nothing is at
/// the target. **Simulated** (debug-only `KINANA_TEST_NETWORK_NO_HARDLINKS`
/// refuses the hard link; `KINANA_TEST_NETWORK_RACE=target-early` puts a
/// file of another program at the target after the activation is planned
/// and before that check). For the skill and for `.kinana.lock`, in both
/// modes: the command is refused with ACTIVATION_CONFLICT, the other
/// program's file is kept byte for byte, and the consent is not recorded.
/// A file put there after the check is the residual window (SPEC, waiting
/// for the owner); it is not tested here.
#[test]
fn n4_without_hard_links_a_file_already_at_the_target_is_not_replaced() {
    for name in ["probe-nolink", ".kinana.lock"] {
        for mode in ["link", "copy"] {
            let sandbox = Sandbox::new();
            sandbox.initialize();
            let id = add(&sandbox, "probe-nolink");
            let network_project = project(&sandbox, "network-project");
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
                .env("HOME", &sandbox.home)
                .env("USERPROFILE", &sandbox.home)
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env_remove("KINANA_TEST_NETWORK_FAULT")
                .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
                .env("KINANA_TEST_NETWORK_NO_HARDLINKS", "1")
                .env("KINANA_TEST_NETWORK_RACE", "target-early")
                .env("KINANA_TEST_NETWORK_RACE_NAME", name)
                .arg("--vault")
                .arg(&sandbox.vault)
                .arg("--json")
                .args(["use", &id, "--project", network_project.to_str().unwrap()])
                .args([
                    "--agent",
                    "claude",
                    "--mode",
                    mode,
                    "--accept-network-project",
                ])
                .output()
                .unwrap();
            let value: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_ne!(output.status.code(), Some(0), "{name} {mode}: {value}");
            assert_eq!(
                value["error"]["code"], "ACTIVATION_CONFLICT",
                "{name} {mode}: {value}"
            );
            let target = if name == ".kinana.lock" {
                network_project.join(".kinana.lock")
            } else {
                network_project.join(".claude/skills/probe-nolink")
            };
            assert_eq!(
                fs::read_to_string(&target).ok().as_deref(),
                Some("written by another program\n"),
                "{name} {mode}: {value}"
            );
            assert!(!consented(&sandbox, &network_project), "{name} {mode}");
            // Without the other program's file the same command publishes
            // through the rename path.
            fs::remove_file(&target).unwrap();
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
                .env("HOME", &sandbox.home)
                .env("USERPROFILE", &sandbox.home)
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env_remove("KINANA_TEST_NETWORK_FAULT")
                .env_remove("KINANA_TEST_NETWORK_RACE")
                .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
                .env("KINANA_TEST_NETWORK_NO_HARDLINKS", "1")
                .arg("--vault")
                .arg(&sandbox.vault)
                .arg("--json")
                .args(["use", &id, "--project", network_project.to_str().unwrap()])
                .args([
                    "--agent",
                    "claude",
                    "--mode",
                    mode,
                    "--accept-network-project",
                ])
                .output()
                .unwrap();
            let value: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(output.status.code(), Some(0), "{name} {mode}: {value}");
            assert!(
                network_project.join(".kinana.lock").is_file(),
                "{name} {mode}"
            );
        }
    }
}

/// The names in `.claude/skills` of `project`, and the one staging folder
/// a removal race replaced with a link (its `.moved` sibling present).
fn raced_staging(project: &Path, value: &Value) -> (Vec<String>, String) {
    let skills = project.join(".claude/skills");
    let names = fs::read_dir(&skills)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    let staging = names
        .iter()
        .find(|name| {
            name.starts_with(".skillsbox-activation-")
                && !name.ends_with(".moved")
                && fs::symlink_metadata(skills.join(name)).is_ok()
        })
        .unwrap_or_else(|| panic!("no staging: {names:?} {value}"))
        .clone();
    (names, staging)
}

/// N5, partial files (security re-review of 0.8, round 5 addition): the
/// cleanup of a write that was never prepared removes the files it had
/// created in its stage. **Simulated** (debug-only
/// `KINANA_TEST_NETWORK_FAULT=sync` fails the sync of the staged
/// `new/SKILL.md`, so the copy is never prepared and its partial file is
/// cleaned up; `KINANA_TEST_REMOVAL_RACE=parent` with `_NAME=SKILL.md`
/// replaces the staged `new` folder with a link to a folder outside the
/// project between the check and the removal; nothing is written on
/// /Volumes). Nothing outside the project is removed.
#[test]
fn n5_c_cleanup_of_a_partial_file_does_not_follow_a_folder_replaced_by_a_link() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let id = add(&sandbox, "probe-partial");
    let network_project = project(&sandbox, "network-project");
    let outside = project(&sandbox, "outside");
    let decoy = outside.join("SKILL.md");
    fs::write(&decoy, "another program's data\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_RACE")
        .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
        .env("KINANA_TEST_NETWORK_FAULT", "sync")
        .env("KINANA_TEST_REMOVAL_RACE", "parent")
        .env("KINANA_TEST_REMOVAL_RACE_NAME", "SKILL.md")
        .env("KINANA_TEST_REMOVAL_RACE_OUTSIDE", &outside)
        .arg("--vault")
        .arg(&sandbox.vault)
        .arg("--json")
        .args(["use", &id, "--project", network_project.to_str().unwrap()])
        .args([
            "--agent",
            "claude",
            "--mode",
            "copy",
            "--accept-network-project",
        ])
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_ne!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["error"]["code"], "IO_ERROR", "{value}");
    // The race ran: the staged `new` folder was moved aside and a link to
    // the outside folder put in its place.
    let (_, staging) = raced_staging(&network_project, &value);
    let stage = network_project.join(".claude/skills").join(&staging);
    assert!(stage.join("new.moved").is_dir(), "{value}");
    assert!(
        fs::symlink_metadata(stage.join("new"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the race ran: {value}"
    );
    assert_eq!(
        fs::read_to_string(&decoy).ok().as_deref(),
        Some("another program's data\n"),
        "removed outside the project: {value}"
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1, "{value}");
}

/// N5, "old" (security re-review of 0.8, round 5 addition): after a
/// publication, the cleanup removes the node the target held before,
/// staged as `old`. A second `use` rewrites `.kinana.lock`, so the first
/// one is staged as `old` and removed once the change is finished.
/// **Simulated** (debug-only `KINANA_TEST_REMOVAL_RACE=parent` with
/// `_NAME=old` replaces that staging folder with a link to a folder
/// outside the project between the check and the removal; no fault is
/// needed; nothing is written on /Volumes). Nothing outside the project is
/// removed.
#[test]
fn n5_d_cleanup_of_old_does_not_follow_a_staging_folder_replaced_by_a_link() {
    let sandbox = Sandbox::new();
    sandbox.initialize();
    let first = add(&sandbox, "probe-first");
    let second = add(&sandbox, "probe-second");
    let network_project = project(&sandbox, "network-project");
    let path = network_project.to_str().unwrap();
    let (code, value) = run(
        &sandbox,
        &[&network_project],
        &[
            "use",
            &first,
            "--project",
            path,
            "--agent",
            "claude",
            "--mode",
            "copy",
            "--accept-network-project",
        ],
    );
    assert_eq!(code, 0, "{value}");
    let lock = fs::read(network_project.join(".kinana.lock")).unwrap();
    let outside = project(&sandbox, "outside");
    let decoy = outside.join("old");
    fs::write(&decoy, "another program's data\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kinana"))
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("KINANA_TEST_NETWORK_RACE")
        .env_remove("KINANA_TEST_NETWORK_FAULT")
        .env("KINANA_TEST_NETWORK_VOLUME", &network_project)
        .env("KINANA_TEST_REMOVAL_RACE", "parent")
        .env("KINANA_TEST_REMOVAL_RACE_NAME", "old")
        .env("KINANA_TEST_REMOVAL_RACE_OUTSIDE", &outside)
        .arg("--vault")
        .arg(&sandbox.vault)
        .arg("--json")
        .args(["use", &second, "--project", path])
        .args([
            "--agent",
            "claude",
            "--mode",
            "copy",
            "--accept-network-project",
        ])
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    // The race ran on the cleanup of the earlier `.kinana.lock`: its
    // staging folder was moved aside, holding it, and a link put in its
    // place.
    let (_, staging) = raced_staging(&network_project, &value);
    let skills = network_project.join(".claude/skills");
    assert!(
        fs::symlink_metadata(skills.join(&staging))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the race ran: {value}"
    );
    assert_eq!(
        fs::read_to_string(&decoy).ok().as_deref(),
        Some("another program's data\n"),
        "removed outside the project: {value}"
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1, "{value}");
    assert_eq!(
        fs::read(skills.join(format!("{staging}.moved")).join("old")).ok(),
        None,
        "the old lock was removed from the real staging folder: {value}"
    );
    assert_ne!(
        fs::read(network_project.join(".kinana.lock")).unwrap(),
        lock,
        "{value}"
    );
}
