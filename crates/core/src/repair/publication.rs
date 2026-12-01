//! Publish the reviewed Git data while keeping the actual displaced entries reachable.
use super::{
    Backup, Plan, copy_file, entry_path, new_private_file, private_directory, private_parents,
    stale,
};
use crate::{
    DoctorRepairReport, Error, Result, gitlog, index, safe_rename::rename_no_replace, state,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// Move the actual inode (or entire stage) into recovery. Recheck it after
/// the move, then publish exclusively so a newly arrived entry always wins.
fn replace(
    root: &Path,
    plan: &Plan,
    relative: &str,
    saved: &Path,
    new: Option<&Path>,
) -> Result<()> {
    let target = entry_path(root, relative)?;
    plan.verify(relative, &target, false)?;
    if plan.was_present(relative) {
        rename_no_replace(&target, saved).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                stale(relative)
            } else {
                error.into()
            }
        })?;
    }
    publish_captured(root, plan, relative, saved, new)
}

pub(super) fn publish_captured(
    root: &Path,
    plan: &Plan,
    relative: &str,
    saved: &Path,
    new: Option<&Path>,
) -> Result<()> {
    let present = plan.was_present(relative);
    let publish = (|| {
        if present {
            plan.verify(relative, saved, false)?;
        }
        let target = entry_path(root, relative)?;
        if let Some(new) = new {
            rename_no_replace(new, &target).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    stale(relative)
                } else {
                    e.into()
                }
            })?;
        } else if state::exists(&target)? {
            return Err(stale(relative));
        }
        Ok(())
    })();
    if let Err(mut error) = publish {
        if present
            && entry_path(root, relative)
                .and_then(|target| rename_no_replace(saved, &target).map_err(Error::from))
                .is_err()
        {
            error.message.push_str(&format!(
                ". The displaced entry is preserved at {}",
                saved.display()
            ));
        }
        return Err(error);
    }
    Ok(())
}

pub(super) fn apply(
    root: &Path,
    plan: &Plan,
    backup: &Backup,
    report: &mut DoctorRepairReport,
) -> Result<()> {
    for relative in plan.originals.keys() {
        plan.verify(relative, &entry_path(root, relative)?, false)?;
    }
    let recovery = recovery_directory(root, backup, report)?;
    let worktree = recovery.join("worktree");
    let prepared_index = recovery.join("index");
    let changes_index = !plan.restore.is_empty() || !plan.unstage.is_empty();
    if changes_index {
        private_directory(&worktree, false)?;
        if plan.was_present(".git/index") {
            copy_file(
                &backup.directory.join("git-index"),
                &prepared_index,
                &recovery,
            )?;
            plan.verify(".git/index", &prepared_index, true)?;
        }
        gitlog::prepare_repair(
            root,
            &worktree,
            &prepared_index,
            &plan.head,
            &plan.restore,
            true,
        )?;
        gitlog::prepare_repair(
            root,
            &worktree,
            &prepared_index,
            &plan.head,
            &plan.unstage,
            false,
        )?;
        if gitlog::head_commit(root)? != plan.head {
            return Err(stale("HEAD"));
        }
    }
    let mut retained = Vec::new();
    for path in &plan.restore {
        let saved = recovery.join("vault").join(path);
        private_parents(&saved, &recovery)?;
        let target = entry_path(root, path)?;
        fs::create_dir_all(target.parent().expect("vault file has parent"))?;
        replace(root, plan, path, &saved, Some(&worktree.join(path)))?;
        if plan.was_present(path) {
            retained.push((path.as_str(), saved));
        }
    }
    if changes_index {
        // Respect Git's writer lock through the final comparison and rename.
        // A successful publication consumes index.lock like Git itself does.
        let lock = index::validate_path(&root.join(".git/index.lock"))?;
        if plan.was_present(".git/index") {
            fs::set_permissions(
                &prepared_index,
                fs::symlink_metadata(root.join(".git/index"))?.permissions(),
            )?;
        }
        rename_no_replace(&prepared_index, &lock)?;
        if let Err(mut error) = replace(
            root,
            plan,
            ".git/index",
            &recovery.join("git-index"),
            Some(&lock),
        ) {
            if let Err(e) = rename_no_replace(&lock, &prepared_index) {
                error.message.push_str(&format!(
                    ". Could not return {} to recovery: {e}",
                    lock.display()
                ));
            }
            return Err(error);
        }
        if plan.was_present(".git/index") {
            retained.push((".git/index", recovery.join("git-index")));
        }
    }
    for directory in &plan.recreate_directories {
        // A link or file put in the way since the plan is left alone.
        if gitlog::blocked_on_disk(root, directory) {
            report.warnings.push(format!(
                "Not recreated, something else is in the way: {}",
                crate::names::visible(directory)
            ));
            continue;
        }
        fs::create_dir_all(index::validate_path(&root.join(directory))?)?;
    }
    for stage in &plan.stages {
        let saved = recovery.join("stages").join(stage);
        private_parents(&saved, &recovery)?;
        replace(root, plan, stage, &saved, None)?;
        retained.push((stage.as_str(), saved));
    }
    for (relative, saved) in retained {
        plan.verify(relative, &saved, false).map_err(|mut error| {
            error.message.push_str(&format!(
                ". The original entry is preserved at {}",
                saved.display()
            ));
            error
        })?;
    }
    Ok(())
}

/// Keep displaced inodes reachable even for a writer with an open handle.
fn recovery_directory(
    root: &Path,
    backup: &Backup,
    report: &mut DoctorRepairReport,
) -> Result<PathBuf> {
    let mut directory = backup.directory.join("originals");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(root)?.dev() != fs::metadata(&backup.directory)?.dev() {
            // An external vault cannot rename its live inodes into HOME.
            let dist = index::validate_path(&root.join("dist"))?;
            private_directory(&dist, true)?;
            let stamp = backup.directory.file_name().expect("stamped backup");
            directory = dist.join(format!(
                ".kinana-repair-originals-{}",
                stamp.to_string_lossy()
            ));
            let mut location = new_private_file(&backup.directory.join("ORIGINALS.txt"))?;
            writeln!(location, "{}", directory.display())?;
            location.sync_all()?;
            report.warnings.push(format!(
                "Original entries are preserved on the vault volume at {}",
                directory.display()
            ));
        }
    }
    private_directory(&directory, false)?;
    Ok(directory)
}
