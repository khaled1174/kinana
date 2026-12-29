//! macOS SMB vaults keep the working tree and Git inside a server-backed APFS
//! image. APFS supplies the mode bits and exclusive renames the vault needs.
//! The mount point, per-device claim identity and SQLite index are local.
use crate::{Error, Result, index, volumes};
use std::{
    fs,
    path::{Path, PathBuf},
};

const IMAGE: &str = "Kinana.sparsebundle";
const CLAIM: &str = ".kinana-mount.lock";

pub(crate) fn valid_volume_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, byte)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
        && value.bytes().any(|byte| !matches!(byte, b'0' | b'-'))
}

pub(crate) fn supported(path: &Path) -> bool {
    cfg!(target_os = "macos")
        && !volumes::simulated(path)
        && volumes::network_type(path).as_deref() == Some("smbfs")
}

pub(crate) fn image(path: &Path) -> PathBuf {
    path.join(IMAGE)
}

pub(crate) fn known(path: &Path, index: &Path) -> bool {
    connection_state(path, index).is_ok_and(|state| state.join("owner").is_file())
}

fn connection_state(path: &Path, index: &Path) -> Result<PathBuf> {
    let parent = index.parent().ok_or_else(|| unavailable(path))?;
    Ok(parent.join("network-vaults").join(
        blake3::hash(path.as_os_str().as_encoded_bytes())
            .to_hex()
            .as_str(),
    ))
}

pub(crate) fn unavailable(share: &Path) -> Error {
    Error::decision(
        "NETWORK_VAULT_UNAVAILABLE",
        format!(
            "Can't connect to the network vault at {}. Make sure the SMB share is mounted and the Kinana disk image is available.",
            share.display()
        ),
    )
}

pub(crate) fn inspect(path: &Path, create: bool) -> Result<bool> {
    index::validate_path(path)?;
    let image = index::validate_path(&image(path))?;
    if matches!(fs::symlink_metadata(&image), Ok(meta) if meta.is_dir()) {
        for required in ["Info.plist", "bands"] {
            let node = index::validate_path(&image.join(required))?;
            let metadata = fs::symlink_metadata(node)?;
            if (required == "bands" && !metadata.is_dir())
                || (required == "Info.plist" && !metadata.is_file())
            {
                return Err(conflict(path));
            }
        }
        return Ok(true);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if create && meta.is_dir() && only_claim(path)? => Ok(false),
        Err(e) if create && e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(conflict(path)),
    }
}

fn only_claim(path: &Path) -> Result<bool> {
    for entry in fs::read_dir(path)? {
        if entry?.file_name() != CLAIM {
            return Ok(false);
        }
    }
    Ok(true)
}

fn conflict(path: &Path) -> Error {
    Error::decision(
        "NETWORK_VAULT_FOLDER",
        format!(
            "Choose an empty folder to create a network vault, or a folder containing a Kinana network vault: {}",
            path.display()
        ),
    )
}

#[cfg(target_os = "macos")]
pub(crate) use mac::Mount;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{
        ffi::OsStr,
        fs::{File, OpenOptions},
        io::{self, Write},
        os::{
            fd::AsRawFd,
            unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt},
        },
        process::{Command, Stdio},
    };

    #[derive(Debug)]
    pub(crate) struct Mount {
        share: PathBuf,
        mount: PathBuf,
        state: PathBuf,
        owner: String,
        share_identity: (u64, u64),
        mounted: Option<File>,
        users: File,
        volume_uuid: String,
        cleanup: Option<ConnectionKind>,
    }

    #[derive(Debug, Clone, Copy)]
    enum ConnectionKind {
        Normal,
        Preview,
    }

    impl Mount {
        pub(crate) fn open(share: &Path, index_path: &Path, create: bool) -> Result<Self> {
            let share = index::validate_path(share)?;
            if !supported(&share) {
                return Err(unavailable(&share));
            }
            let parent = index_path.parent().ok_or_else(|| unavailable(&share))?;
            let parent = index::validate_path(parent)?;
            volumes::refuse_network(&parent)?;
            let state = connection_state(&share, index_path)?;
            private_directory(&state)?;
            let gate = local_file(&state.join("transition"), true)?;
            gate.lock()?;

            let exists = inspect(&share, create)?;
            if !exists && !share.exists() {
                fs::create_dir_all(&share)?;
            }
            if !supported(&share) {
                return Err(unavailable(&share));
            }
            let share_identity = identity(&share)?;
            let owner = local_owner(&state)?;
            let image = image(&share);
            let mount = state.join("volume");
            let attached = attached_at(&image, &mount)?;
            let users = local_file(&state.join("users"), true)?;
            claim(&share, &owner)?;

            let mounted = (|| {
                if !exists {
                    if !only_claim(&share)? {
                        return Err(conflict(&share));
                    }
                    diskutil(
                        [
                            OsStr::new("image"),
                            OsStr::new("create"),
                            OsStr::new("blank"),
                            OsStr::new("--format"),
                            OsStr::new("UDSB"),
                            OsStr::new("--size"),
                            OsStr::new("64g"),
                            OsStr::new("--volumeName"),
                            OsStr::new("Kinana Vault"),
                            image.as_os_str(),
                        ],
                        &share,
                    )?;
                }
                if !attached {
                    // The OS creates and removes the mount point. Never write
                    // into a local directory left behind by a lost mount.
                    if fs::symlink_metadata(&mount).is_ok() {
                        return Err(unavailable(&share));
                    }
                    validate_image(&image)?;
                    let response = diskutil(
                        [
                            OsStr::new("image"),
                            OsStr::new("attach"),
                            OsStr::new("--plist"),
                            OsStr::new("--mountPoint"),
                            mount.as_os_str(),
                            OsStr::new("--mountOptions"),
                            OsStr::new("nodev,nosuid"),
                            image.as_os_str(),
                        ],
                        &share,
                    )?;
                    let data = plist(&response)?;
                    if !mounted_apfs(&data, &mount) {
                        return Err(unavailable(&share));
                    }
                }
                if identity(&share)? != share_identity || !attached_at(&image, &mount)? {
                    return Err(unavailable(&share));
                }
                let directory = File::open(index::validate_path(&mount)?)?;
                if directory.metadata()?.dev() == fs::metadata(&state)?.dev() {
                    return Err(unavailable(&share));
                }
                let volume_uuid = volume_uuid(&mount, &share)?;
                users.lock_shared()?;
                // A normal connection now owns responsibility for this mount.
                // Clear deferred work from an earlier connection or mount.
                users.set_len(0)?;
                Ok((directory, volume_uuid))
            })();
            match mounted {
                Ok((directory, volume_uuid)) => Ok(Self {
                    share,
                    mount,
                    state,
                    owner,
                    share_identity,
                    mounted: Some(directory),
                    users,
                    volume_uuid,
                    cleanup: Some(ConnectionKind::Normal),
                }),
                Err(error) => {
                    // On a failed mount with uncertain state, retain the
                    // claim. Only a confirmed detach can release a mount.
                    if matches!(attached_at(&image, &mount), Ok(false))
                        && identity(&share).ok() == Some(share_identity)
                    {
                        let _ = release(&share, &owner);
                    }
                    Err(error)
                }
            }
        }

        /// Use an already active connection without attaching an image or
        /// creating local state or a remote claim for a CLI dry run.
        pub(crate) fn preview(share: &Path, index_path: &Path) -> Result<Self> {
            let state = connection_state(share, index_path)?;
            let unavailable = || {
                Error::decision(
                    "NETWORK_VAULT_PREVIEW_NEEDS_CONNECTION",
                    "Open this network vault in Kinana before running a CLI preview.",
                )
            };
            let gate = local_file(&state.join("transition"), false).map_err(|_| unavailable())?;
            gate.lock()?;
            let mount = state.join("volume");
            if !attached_at(&image(share), &mount)? {
                return Err(unavailable());
            }
            let owner = read_owner(&index::validate_path(&state.join("owner"))?)?;
            let users = local_file(&state.join("users"), false)?;
            users.lock_shared()?;
            let mut connection = Self {
                share: share.to_path_buf(),
                share_identity: identity(share)?,
                mounted: Some(File::open(index::validate_path(&mount)?)?),
                volume_uuid: volume_uuid(&mount, share)?,
                mount,
                state,
                owner,
                users,
                cleanup: None,
            };
            connection.check()?;
            connection.cleanup = Some(ConnectionKind::Preview);
            Ok(connection)
        }

        pub(crate) fn root(&self) -> PathBuf {
            self.mount.join("vault")
        }

        pub(crate) fn volume_uuid(&self) -> &str {
            &self.volume_uuid
        }

        pub(crate) fn check(&self) -> Result<()> {
            if !supported(&self.share)
                || identity(&self.share).ok() != Some(self.share_identity)
                || fs::metadata(&self.mount).ok().map(|m| (m.dev(), m.ino()))
                    != self
                        .mounted
                        .as_ref()
                        .and_then(|file| file.metadata().ok())
                        .map(|m| (m.dev(), m.ino()))
                || read_owner(&self.share.join(CLAIM)).ok().as_deref() != Some(&self.owner)
            {
                return Err(unavailable(&self.share));
            }
            Ok(())
        }
    }

    impl Drop for Mount {
        fn drop(&mut self) {
            let Some(kind) = self.cleanup else {
                return;
            };
            let Ok(gate) = local_file(&self.state.join("transition"), false) else {
                return;
            };
            if gate.lock().is_err() {
                return;
            }
            let request = self.check().ok().and_then(|()| {
                let metadata = self.mounted.as_ref()?.metadata().ok()?;
                let (share_dev, share_ino) = self.share_identity;
                Some(format!(
                    "{}:{}:{share_dev}:{share_ino}:{}:{}",
                    self.owner,
                    self.volume_uuid,
                    metadata.dev(),
                    metadata.ino(),
                ))
            });
            drop(self.mounted.take());
            close_connection(&self.users, kind, request.as_deref(), || {
                if !matches!(attached_at(&image(&self.share), &self.mount), Ok(true))
                    || diskutil([OsStr::new("eject"), self.mount.as_os_str()], &self.share).is_err()
                    || !matches!(attached_at(&image(&self.share), &self.mount), Ok(false))
                    || identity(&self.share).ok() != Some(self.share_identity)
                {
                    return false;
                }
                release(&self.share, &self.owner).is_ok()
            });
        }
    }

    // Called under the transition gate, with this user's volume handle closed.
    // Only a normal connection can ask for a detach. Its request is recorded
    // in the existing local users file, so a preview can service it even in
    // another process, without creating state or a remote claim.
    fn close_connection(
        users: &File,
        kind: ConnectionKind,
        request: Option<&str>,
        detach: impl FnOnce() -> bool,
    ) {
        if users.unlock().is_err() {
            return;
        }
        let Some(request) = request.map(str::as_bytes) else {
            return;
        };
        match kind {
            ConnectionKind::Normal => {
                if users.write_all_at(request, 0).is_err()
                    || users.set_len(request.len() as u64).is_err()
                {
                    return;
                }
            }
            ConnectionKind::Preview => {
                // A request from another attachment or owner does not confer
                // permission to detach this mount.
                let mut pending = vec![0; request.len()];
                if users.metadata().ok().map(|meta| meta.len()) != Some(request.len() as u64)
                    || users.read_exact_at(&mut pending, 0).is_err()
                    || pending != request
                {
                    return;
                }
            }
        }
        if users.try_lock().is_ok() {
            if detach() {
                let _ = users.set_len(0);
            }
            // Release before the transition gate is dropped.
            let _ = users.unlock();
        }
    }

    fn volume_uuid(mount: &Path, share: &Path) -> Result<String> {
        let data = diskutil(
            [OsStr::new("info"), OsStr::new("-plist"), mount.as_os_str()],
            share,
        )?;
        // Extract only the scalar fields we need. Other Disk Utility values
        // may not have a JSON representation.
        let filesystem = plist_field(&data, "FilesystemType", share)?;
        let mount_point = plist_field(&data, "MountPoint", share)?;
        let uuid = plist_field(&data, "VolumeUUID", share)?;
        if filesystem != "apfs" || Path::new(&mount_point) != mount || !valid_volume_uuid(&uuid) {
            return Err(unavailable(share));
        }
        Ok(uuid.to_ascii_lowercase())
    }

    fn plist_field(data: &[u8], field: &str, share: &Path) -> Result<String> {
        let mut cmd = Command::new("/usr/bin/plutil")
            .args([
                "-extract", field, "raw", "-expect", "string", "-n", "-o", "-", "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        cmd.stdin.take().expect("piped stdin").write_all(data)?;
        let output = cmd.wait_with_output()?;
        if !output.status.success() {
            return Err(unavailable(share));
        }
        String::from_utf8(output.stdout).map_err(|_| unavailable(share))
    }

    fn identity(path: &Path) -> io::Result<(u64, u64)> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotADirectory));
        }
        Ok((metadata.dev(), metadata.ino()))
    }

    fn private_directory(path: &Path) -> Result<()> {
        let path = index::validate_path(path)?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)?;
        index::validate_path(&path)?;
        Ok(())
    }

    fn local_file(path: &Path, create: bool) -> Result<File> {
        let path = index::validate_path(path)?;
        // O_NOFOLLOW on Darwin protects the last component at open.
        let file = OpenOptions::new()
            .create(create)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(0x100)
            .open(path)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        Ok(file)
    }

    fn local_owner(state: &Path) -> Result<String> {
        let path = index::validate_path(&state.join("owner"))?;
        match read_owner(&path) {
            Ok(owner) => Ok(owner),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let output = system("/usr/bin/uuidgen", [], state)?;
                let owner = String::from_utf8_lossy(&output).trim().to_string();
                let mut file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(&path)?;
                file.write_all(owner.as_bytes())?;
                file.sync_all()?;
                Ok(owner)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn read_owner(path: &Path) -> io::Result<String> {
        let file = OpenOptions::new()
            .read(true)
            // O_NOFOLLOW | O_NONBLOCK: reject links and named pipes.
            .custom_flags(0x104)
            .open(path)?;
        if !file.metadata()?.is_file() || file.metadata()?.len() != 36 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        use io::Read;
        let mut value = String::new();
        file.take(37).read_to_string(&mut value)?;
        if value.len() != 36 || !value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(value)
    }

    fn claim(share: &Path, owner: &str) -> Result<()> {
        let lock = share.join(CLAIM);
        match OpenOptions::new().create_new(true).write(true).open(&lock) {
            Ok(mut file) => {
                let result = file.write_all(owner.as_bytes()).and_then(|()| {
                    // Rust sync_all may request F_FULLFSYNC, which some SMB
                    // servers reject. This step uses plain fsync on the claim.
                    unsafe extern "C" {
                        fn fsync(fd: i32) -> i32;
                    }
                    if unsafe { fsync(file.as_raw_fd()) } == 0 {
                        Ok(())
                    } else {
                        Err(io::Error::last_os_error())
                    }
                });
                if let Err(error) = result {
                    if let (Ok(owned), Ok(current)) = (file.metadata(), fs::symlink_metadata(&lock))
                        && current.is_file()
                        && (current.dev(), current.ino()) == (owned.dev(), owned.ino())
                    {
                        let _ = fs::remove_file(&lock);
                    }
                    return Err(error.into());
                }
                if read_owner(&lock).ok().as_deref() != Some(owner) {
                    return Err(unavailable(share));
                }
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if read_owner(&lock).ok().as_deref() == Some(owner) {
                    return Ok(());
                }
                Err(Error::decision(
                    "NETWORK_VAULT_BUSY",
                    format!(
                        "The network vault at {} is in use or has a pending connection.",
                        share.display()
                    ),
                ))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn release(share: &Path, owner: &str) -> Result<()> {
        let lock = share.join(CLAIM);
        if read_owner(&lock).ok().as_deref() == Some(owner) {
            fs::remove_file(lock)?;
        }
        Ok(())
    }

    fn validate_image(path: &Path) -> Result<()> {
        for entry in walkdir::WalkDir::new(path).follow_links(false) {
            let entry =
                entry.map_err(|e| Error::new("NETWORK_VAULT_UNAVAILABLE", e.to_string()))?;
            if !entry.file_type().is_file() && !entry.file_type().is_dir() {
                return Err(unavailable(path));
            }
        }
        Ok(())
    }

    fn mounted_apfs(info: &serde_json::Value, mount: &Path) -> bool {
        info["system-entities"].as_array().is_some_and(|entities| {
            entities.iter().any(|entry| {
                entry["mount-point"].as_str().map(Path::new) == Some(mount)
                    && entry["filesystem-type"].as_str() == Some("apfs")
            })
        })
    }

    fn attached_at(image: &Path, path: &Path) -> Result<bool> {
        let info = plist(&system(
            "/usr/bin/hdiutil",
            [OsStr::new("info"), OsStr::new("-plist")],
            image,
        )?)?;
        let images = info["images"]
            .as_array()
            .ok_or_else(|| unavailable(image))?;
        let mut found = false;
        for item in images {
            let mounted = item["system-entities"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["mount-point"].as_str().map(Path::new));
            let same_image = item["image-path"].as_str().map(Path::new) == Some(image);
            for mount in mounted {
                if same_image != (mount == path) {
                    return Err(Error::decision(
                        "NETWORK_VAULT_BUSY",
                        format!(
                            "The disk image or mount point for {} is already in use.",
                            image.display()
                        ),
                    ));
                }
                found |= same_image && mount == path;
            }
        }
        Ok(found)
    }

    fn plist(data: &[u8]) -> Result<serde_json::Value> {
        let mut cmd = Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        cmd.stdin
            .take()
            .ok_or_else(|| {
                Error::new(
                    "NETWORK_VAULT_UNAVAILABLE",
                    "Can't read disk image information",
                )
            })?
            .write_all(data)?;
        let output = cmd.wait_with_output()?;
        if !output.status.success() {
            return Err(Error::new(
                "NETWORK_VAULT_UNAVAILABLE",
                "Can't read disk image information",
            ));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|e| Error::new("NETWORK_VAULT_UNAVAILABLE", e.to_string()))
    }

    fn diskutil<const N: usize>(args: [&OsStr; N], path: &Path) -> Result<Vec<u8>> {
        system("/usr/sbin/diskutil", args, path)
    }

    fn system<const N: usize>(program: &str, args: [&OsStr; N], path: &Path) -> Result<Vec<u8>> {
        let result = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()?;
        if !result.status.success() {
            let reason = String::from_utf8_lossy(if result.stderr.is_empty() {
                &result.stdout
            } else {
                &result.stderr
            });
            return Err(Error::decision(
                "NETWORK_VAULT_UNAVAILABLE",
                format!(
                    "Disk image operation failed for {}. {}",
                    path.display(),
                    reason.trim()
                ),
            ));
        }
        Ok(result.stdout)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            cell::Cell,
            time::{SystemTime, UNIX_EPOCH},
        };

        struct Sandbox(PathBuf);

        impl Sandbox {
            fn new() -> io::Result<Self> {
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let root = std::env::temp_dir()
                    .canonicalize()?
                    .join(format!("kinana-mount-{}-{stamp}", std::process::id()));
                fs::create_dir(&root)?;
                Ok(Self(root))
            }
        }

        impl Drop for Sandbox {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn whichever_user_closes_last_services_the_normal_connections_detach() -> Result<()> {
            for normal_first in [true, false] {
                let sandbox = Sandbox::new()?;
                let users = sandbox.0.join("users");
                let owner = "01234567-0123-0123-0123-0123456789ab";
                let second_owner = "ab234567-0123-0123-0123-0123456789ab";
                claim(&sandbox.0, owner)?;
                let normal = local_file(&users, true)?;
                normal.lock_shared()?;
                let preview = local_file(&users, false)?;
                preview.lock_shared()?;
                let last_preview = local_file(&users, false)?;
                last_preview.lock_shared()?;
                let ejections = Cell::new(0);
                let detach = || {
                    ejections.set(ejections.get() + 1);
                    release(&sandbox.0, owner).unwrap();
                    true
                };

                let normal = (&normal, ConnectionKind::Normal);
                let last_preview = (&last_preview, ConnectionKind::Preview);
                let (first, last) = if normal_first {
                    (normal, last_preview)
                } else {
                    (last_preview, normal)
                };
                close_connection(first.0, first.1, Some("attachment"), detach);
                close_connection(
                    &preview,
                    ConnectionKind::Preview,
                    Some("attachment"),
                    detach,
                );
                assert_eq!(ejections.get(), 0);
                assert_eq!(
                    claim(&sandbox.0, second_owner).unwrap_err().code,
                    "NETWORK_VAULT_BUSY"
                );
                close_connection(last.0, last.1, Some("attachment"), detach);
                assert_eq!(ejections.get(), 1);
                assert!(!sandbox.0.join(CLAIM).exists());
                assert_eq!(fs::metadata(&users)?.len(), 0);
                claim(&sandbox.0, second_owner)?;
            }
            Ok(())
        }

        #[test]
        fn preview_requires_a_pending_owned_detach_and_failed_ejection_keeps_it() -> Result<()> {
            let sandbox = Sandbox::new()?;
            let users = sandbox.0.join("users");
            let normal = local_file(&users, true)?;
            let preview = local_file(&users, false)?;
            preview.lock_shared()?;
            close_connection(
                &preview,
                ConnectionKind::Preview,
                Some("attachment"),
                || panic!("no detach requested"),
            );
            assert_eq!(fs::metadata(&users)?.len(), 0);

            normal.lock_shared()?;
            close_connection(&normal, ConnectionKind::Normal, Some("attachment"), || {
                false
            });
            assert_eq!(fs::read(&users)?, b"attachment");
            preview.lock_shared()?;
            close_connection(&preview, ConnectionKind::Preview, None, || {
                panic!("connection lost")
            });
            assert_eq!(fs::read(&users)?, b"attachment");
            preview.lock_shared()?;
            close_connection(
                &preview,
                ConnectionKind::Preview,
                Some("replacement"),
                || panic!("pending detach belongs to a previous mount"),
            );
            assert_eq!(fs::read(&users)?, b"attachment");
            preview.lock_shared()?;
            close_connection(
                &preview,
                ConnectionKind::Preview,
                Some("attachment"),
                || true,
            );
            assert_eq!(fs::metadata(&users)?.len(), 0);
            Ok(())
        }
    }
}
