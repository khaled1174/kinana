use super::*;
use crate::safe_rename::rename_no_replace;
use std::sync::atomic::{AtomicU64, Ordering};

// Pause between the same backup and application steps as confirmed repair.
// All paths, Git data and writer actions belong to this synthetic fixture.
fn with_backup(run: impl FnOnce(&Path, &Plan, &Backup, &mut DoctorRepairReport)) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir().canonicalize().unwrap().join(format!(
        "kinana-repair-boundary-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&base).unwrap();
    let root = base.join("vault");
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("bundles")).unwrap();
    let tracked = "bundles/note";
    fs::write(root.join(tracked), "committed").unwrap();
    gitlog::init(&root).unwrap();
    fs::write(root.join("bundles/missing"), "committed as well").unwrap();
    gitlog::commit(&root, "fixture").unwrap();
    fs::remove_file(root.join("bundles/missing")).unwrap();
    fs::write(root.join(tracked), "original work").unwrap();
    let stage = root.join(".skillsbox-stage");
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("note"), "original stage").unwrap();
    let vault = Vault::new(root.clone(), base.join("index.db"));
    let plan = plan(&vault).unwrap();
    let mut report = report(&vault, &plan, false);
    let backup = backup(&vault, &base, "fixture", &plan).unwrap();
    run(&root, &plan, &backup, &mut report);
    assert_eq!(
        fs::read(backup.directory.join("vault").join(tracked)).unwrap(),
        b"original work"
    );
    assert_eq!(
        fs::read(backup.directory.join("stages/.skillsbox-stage/note")).unwrap(),
        b"original stage"
    );
    fs::remove_dir_all(base).unwrap();
}

fn after_backup(change: impl FnOnce(&Path, &Path) -> PathBuf) {
    with_backup(|root, plan, backup, report| {
        let changed_path = change(root, &backup.directory);
        let latest = fs::read(&changed_path).unwrap();
        let error = apply(root, plan, backup, report).unwrap_err();
        assert_eq!(error.code, "DOCTOR_REPAIR_STALE");
        assert_eq!(fs::read(changed_path).unwrap(), latest);
    });
}

#[test]
fn tracked_edit_after_backup_is_preserved() {
    after_backup(|root, _| {
        fs::write(root.join("bundles/note"), "latest edit").unwrap();
        root.join("bundles/note")
    });
}

#[test]
fn stage_addition_after_backup_is_preserved() {
    after_backup(|root, _| {
        fs::write(root.join(".skillsbox-stage/new"), "latest stage").unwrap();
        root.join(".skillsbox-stage/new")
    });
}

#[test]
fn missing_tracked_file_recreated_after_backup_is_preserved() {
    after_backup(|root, _| {
        fs::write(root.join("bundles/missing"), "appeared after backup").unwrap();
        root.join("bundles/missing")
    });
}

#[test]
fn git_index_edit_after_backup_is_preserved() {
    after_backup(|root, backup| {
        fs::write(root.join("bundles/staged"), "latest staged bytes").unwrap();
        let git = crate::executables::git(&[root.to_path_buf()]).unwrap();
        let status = std::process::Command::new(git)
            .arg("-C")
            .arg(root)
            .args(["add", "--", "bundles/staged"])
            .status()
            .unwrap();
        assert!(status.success());
        let bytes = fs::read(root.join(".git/index")).unwrap();
        assert_ne!(bytes, fs::read(backup.join("git-index")).unwrap());
        root.join(".git/index")
    });
}
#[test]
fn entry_changed_during_its_move_is_checked_at_its_recovery_name() {
    with_backup(|root, plan, backup, _| {
        let relative = "bundles/note";
        let target = root.join(relative);
        let mut writer = OpenOptions::new().append(true).open(&target).unwrap();
        let saved = backup.directory.join("captured");
        rename_no_replace(&target, &saved).unwrap();
        writer.write_all(b" with later bytes").unwrap();
        let new = backup.directory.join("prepared");
        fs::write(&new, b"committed").unwrap();
        let error =
            publication::publish_captured(root, plan, relative, &saved, Some(&new)).unwrap_err();
        assert_eq!(error.code, "DOCTOR_REPAIR_STALE");
        assert_eq!(fs::read(target).unwrap(), b"original work with later bytes");
        assert!(new.is_file());
    });
}

#[test]
fn new_arrival_after_capture_wins_and_displaced_bytes_remain_recoverable() {
    with_backup(|root, plan, backup, _| {
        let relative = "bundles/note";
        let target = root.join(relative);
        let saved = backup.directory.join("captured");
        rename_no_replace(&target, &saved).unwrap();
        fs::write(&target, b"new arrival").unwrap();
        let new = backup.directory.join("prepared");
        fs::write(&new, b"committed").unwrap();
        let error =
            publication::publish_captured(root, plan, relative, &saved, Some(&new)).unwrap_err();
        assert_eq!(error.code, "DOCTOR_REPAIR_STALE");
        assert!(error.message.contains(saved.to_str().unwrap()));
        assert_eq!(fs::read(target).unwrap(), b"new arrival");
        assert_eq!(fs::read(saved).unwrap(), b"original work");
    });
}

#[test]
fn open_writers_keep_reachable_entries_after_publication() {
    with_backup(|root, plan, backup, report| {
        let paths = [
            ("bundles/note", "vault/bundles/note"),
            (".skillsbox-stage/note", "stages/.skillsbox-stage/note"),
        ];
        let writers: Vec<_> = paths
            .iter()
            .map(|(relative, saved)| {
                (
                    OpenOptions::new()
                        .append(true)
                        .open(root.join(relative))
                        .unwrap(),
                    saved,
                )
            })
            .collect();
        apply(root, plan, backup, report).unwrap();
        for (mut writer, relative) in writers {
            writer.write_all(b" from open descriptor").unwrap();
            let saved = backup.directory.join("originals").join(relative);
            assert!(fs::read(saved).unwrap().ends_with(b" from open descriptor"));
        }
        assert_eq!(fs::read(root.join("bundles/note")).unwrap(), b"committed");
        assert!(!root.join(".skillsbox-stage").exists());
    });
}
