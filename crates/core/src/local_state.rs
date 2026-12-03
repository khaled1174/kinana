//! Private local state files next to the index, outside the vault and Git.
//!
//! One file per vault and purpose: `<prefix>-<blake3(vault root)>.json` in the
//! state directory, replaced atomically at mode 0600. Used by the skipped
//! classification record (F5) and by skill health (0.6); written so a third
//! purpose (the V2 "skip" record) takes it as it is.
//!
//! Independent review §3 (owner, 2026-11-28): a write is one `rename` of a
//! complete private file over the existing one, on the same file system, so
//! a reader finds the old file or the new one and never no file. A writer
//! holds [`lock`] from reading the file to replacing it, so two writers at
//! the same moment both keep their change: the second waits for the first.
use crate::activation_transaction::{Snapshot, changed, matches};
use crate::vault::Vault;
use crate::{Error, Result, index, state};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long a writer waits for another writer before refusing.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(10);

/// The file for `prefix` and the selected vault, next to the local index.
pub(crate) fn vault_scoped_path(vault: &Vault, prefix: &str) -> Result<PathBuf> {
    let root = index::validate_path(&vault.root)?;
    let scope = blake3::hash(root.as_os_str().as_encoded_bytes());
    let file = format!("{prefix}-{scope}.json");
    index::validate_path(&vault.index_path.with_file_name(file))
}

/// The writer lease and the lock on the `prefix` file's state directory,
/// held from reading the file to replacing it (independent review §3). The
/// lease refuses legacy state (`MIGRATION_REQUIRED`) like every state write.
pub(crate) fn writing(vault: &Vault, prefix: &str) -> Result<(state::WriteGuard, StateLock)> {
    let deadline = Instant::now() + LOCK_WAIT;
    let guard = loop {
        match state::write_guard(&vault.index_path, false) {
            Err(error) if error.code == "STATE_BUSY" && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            guard => break guard?,
        }
    };
    let lock = lock(&vault_scoped_path(vault, prefix)?)?;
    Ok((guard, lock))
}

/// The file as it is now, or `None` when it does not exist. A writer may
/// rename a new file over it between the two looks `Snapshot::read` takes at
/// the path; then the read is taken again (review §3), a few times at most.
pub(crate) fn read(path: &Path) -> Result<Option<Snapshot>> {
    let mut attempts = 0;
    loop {
        match Snapshot::read(path) {
            Err(error) if error.code == "ACTIVATION_CONFLICT" && attempts < 50 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(1));
            }
            read => return read,
        }
    }
}

/// Held by a writer from reading a state file to replacing it. On Unix it
/// is a `flock` on the state directory, which leaves no file behind; on
/// Windows a lock file opened for this process alone and deleted when closed.
/// Readers never take it: a replacement is atomic.
pub(crate) struct StateLock {
    _file: File,
}

/// Wait up to [`LOCK_WAIT`] for the lock on `path`'s state directory.
pub(crate) fn lock(path: &Path) -> Result<StateLock> {
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        if let Some(lock) = try_lock(path)? {
            return Ok(lock);
        }
        if Instant::now() >= deadline {
            return Err(Error::decision(
                "STATE_BUSY",
                "Another Kinana process is writing local state",
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn try_lock(path: &Path) -> Result<Option<StateLock>> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::new("INVALID_PATH", "Local state has no parent"))?;
    let directory = File::open(index::validate_path(parent)?)?;
    match directory.try_lock() {
        Ok(()) => Ok(Some(StateLock { _file: directory })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

#[cfg(windows)]
fn try_lock(path: &Path) -> Result<Option<StateLock>> {
    use std::os::windows::fs::OpenOptionsExt;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const DELETE: u32 = 0x0001_0000;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    match OpenOptions::new()
        .write(true)
        .create(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(PathBuf::from(name))
    {
        Ok(file) => Ok(Some(StateLock { _file: file })),
        // Open elsewhere, or deleted and not yet closed by its last holder.
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED)
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

/// Replace `path` with `data` at mode 0600 in one atomic step, provided it
/// still matches `prior` (still absent when `prior` is `None`). The bytes go
/// to a new private file next to it, are synced, and that file is renamed
/// over `path`: no moment without the file. On failure the file is left as
/// it was. Call it while holding [`lock`].
pub(crate) fn write_private(path: PathBuf, prior: Option<Snapshot>, data: Vec<u8>) -> Result<()> {
    static STAGED: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .ok_or_else(|| Error::new("INVALID_PATH", "Local state has no parent"))?
        .to_path_buf();
    let name = path
        .file_name()
        .ok_or_else(|| Error::new("INVALID_PATH", "Local state has no file name"))?
        .to_string_lossy()
        .into_owned();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // A new name each time, from the clock and a counter; a name already
    // taken (another writer's, or one left by an interrupted write) is
    // skipped and never touched.
    let mut attempts = 0;
    let (staged, file) = loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let staged = index::validate_path(&parent.join(format!(
            ".{name}.{nanos:x}-{:x}.tmp",
            STAGED.fetch_add(1, Ordering::Relaxed)
        )))?;
        match options.open(&staged) {
            Ok(file) => break (staged, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempts < 16 => {
                attempts += 1;
            }
            Err(error) => return Err(error.into()),
        }
    };
    let publish = |mut file: File| -> Result<()> {
        file.write_all(&data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.sync_all()?;
        drop(file);
        if !matches(&path, prior.as_ref())? {
            return Err(changed("Local state changed while it was being written"));
        }
        fs::rename(&staged, &path)?;
        #[cfg(unix)]
        File::open(&parent)?.sync_all()?;
        Ok(())
    };
    let result = publish(file);
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}
