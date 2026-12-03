//! Keep the displaced project file until its separate line record commits.
use super::{FileChange, Target, preview_changed};
use crate::activation_transaction::{Snapshot, matches, same_entry};
use crate::{Error, Result, index, safe_rename::rename_no_replace};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn publish_new(from: &Path, to: &Path) -> Result<()> {
    index::validate_path(to.parent().expect("project or stage directory"))?;
    rename_no_replace(from, to).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            preview_changed()
        } else {
            error.into()
        }
    })
}

fn publication_conflict(message: String) -> Error {
    let mut error = Error::decision("SKILL_HEALTH_LINE_CONFLICT", message);
    error.reason_code = "SKILL_HEALTH_LINE_PUBLICATION_CONFLICT".into();
    error
}

fn check(path: &Path, expected: Option<&Snapshot>) -> Result<()> {
    if matches(path, expected)? {
        Ok(())
    } else {
        Err(preview_changed())
    }
}

/// Verify the entry the rename actually moved. If an editor won the race,
/// put its entry back exclusively, or leave both versions reachable.
pub(super) fn verify_capture(live: &Path, saved: &Path, expected: &Snapshot) -> Result<()> {
    if let Err(error) = check(saved, Some(expected)) {
        if publish_new(saved, live).is_err() {
            return Err(publication_conflict(format!(
                "The project file changed during the move. The displaced entry is at {}",
                saved.display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

fn capture(live: &Path, saved: &Path, expected: &Snapshot) -> Result<()> {
    check(live, Some(expected))?;
    publish_new(live, saved)?;
    verify_capture(live, saved, expected)
}

struct Stage {
    dir: PathBuf,
    identity: fs::Metadata,
}

impl Stage {
    fn create(parent: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = index::validate_path(parent)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        loop {
            let dir = parent.join(format!(
                ".kinana-health-line-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match builder.create(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        identity: fs::symlink_metadata(&dir)?,
                        dir,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn check(&self) -> Result<()> {
        index::validate_path(&self.dir)?;
        if !same_entry(&self.identity, &fs::symlink_metadata(&self.dir)?) {
            return Err(preview_changed());
        }
        Ok(())
    }
}

fn prepare(path: &Path, bytes: &[u8], prior: Option<&Snapshot>) -> Result<Snapshot> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    if let Some(mode) = prior.and_then(Snapshot::file_mode) {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    file.sync_all()?;
    let snapshot = Snapshot::read(path)?.ok_or_else(preview_changed)?;
    if snapshot.bytes() != Some(bytes)
        || !same_entry(&file.metadata()?, &fs::symlink_metadata(path)?)
    {
        return Err(preview_changed());
    }
    Ok(snapshot)
}

pub(super) fn commit_change(
    target: &Target,
    change: FileChange,
    save_record: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    let prior = target.snapshot.as_ref();
    check(&target.file, prior)?;
    if matches!(change, FileChange::None) {
        save_record()?;
        return Ok(false);
    }
    let parent = target.file.parent().expect("project file has parent");
    let stage = Stage::create(parent)?;
    let new = stage.dir.join("candidate");
    let swap = cfg!(any(target_os = "macos", target_os = "linux"))
        && prior.is_some()
        && !matches!(change, FileChange::Delete);
    // On systems with atomic exchange, the staged name receives the original.
    let old = if swap {
        new.clone()
    } else {
        stage.dir.join("original")
    };
    let withdrawn = stage.dir.join("withdrawn");
    let mut after = None;
    let mut saved = false;
    let mut published = false;
    let result = (|| {
        if let FileChange::Create(bytes) | FileChange::Replace(bytes) = change {
            after = Some(prepare(&new, &bytes, prior)?);
        }
        stage.check()?;
        if swap {
            check(&target.file, prior)?;
            crate::safe_rename::exchange(&new, &target.file)?;
            saved = true;
            published = true;
        } else {
            if let Some(expected) = prior {
                capture(&target.file, &old, expected)?;
                saved = true;
            }
            if after.is_some() {
                publish_new(&new, &target.file)?;
                published = true;
            }
        }
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        check(&target.file, after.as_ref())?;
        if saved {
            check(&old, prior)?;
        }
        save_record()
    })();
    let finish = (|| {
        stage.check()?;
        if result.is_ok() {
            if saved {
                check(&old, prior)?;
                fs::remove_file(&old)?;
            }
        } else {
            if published {
                // Withdraw only the inode we published. Its private name
                // remains reachable for an editor that still has it open.
                capture(
                    &target.file,
                    &withdrawn,
                    after.as_ref().expect("published file"),
                )?;
            }
            if saved {
                publish_new(&old, &target.file)?;
            }
            if !published && after.is_some() && matches(&new, after.as_ref())? {
                fs::remove_file(&new)?;
            }
        }
        Ok::<_, Error>(())
    })();
    let retained = stage.check().is_err() || fs::remove_dir(&stage.dir).is_err();
    if let Err(rollback) = finish {
        let reason = match result {
            Err(error) => format!("{}; rollback stopped: {}", error.message, rollback.message),
            Ok(()) => format!(
                "The line record was saved; cleanup stopped: {}",
                rollback.message
            ),
        };
        let mut message = format!("{reason}. The project file was preserved");
        if retained {
            message.push_str(&format!(". Recovery files are at {}", stage.dir.display()));
        }
        return Err(publication_conflict(message));
    }
    if retained && result.is_ok() {
        return Err(publication_conflict(format!(
            "The line record was saved. Additional entries were kept at {}",
            stage.dir.display()
        )));
    }
    result.map_err(|mut error| {
        if retained {
            error
                .message
                .push_str(&format!(". Recovery files are at {}", stage.dir.display()));
        }
        error
    })?;
    Ok(true)
}
