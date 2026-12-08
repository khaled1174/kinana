//! Network volumes (0.7 item 32, owner decision 2026-12-02, option 3).
//! Kinana's writes rely on F_FULLFSYNC, exclusive renames and stable file
//! identities. A network file system (smbfs, afpfs, nfs, webdav) refuses or
//! weakens these, so a write there is refused before it starts, by the
//! file system type `statfs` reports, instead of failing half way.
use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// File system types refused for writes. `statfs` names them in
/// `f_fstypename` on macOS.
const NETWORK_TYPES: &[&str] = &["smbfs", "afpfs", "nfs", "webdav", "ftp", "cifs"];

pub(crate) fn is_network_type(name: &str) -> bool {
    NETWORK_TYPES.contains(&name)
}

/// Refuse a write at `path` (or, when it does not exist yet, at its nearest
/// existing ancestor) on a network volume. Reads only.
pub(crate) fn refuse_network(path: &Path) -> Result<()> {
    match network_type(path) {
        Some(name) => Err(Error::decision(
            "NETWORK_VOLUME_UNSUPPORTED",
            format!(
                "{} is on a network volume ({name}); Kinana writes only to local disks. Nothing was written",
                path.display()
            ),
        )),
        None => Ok(()),
    }
}

/// The network file system type `path` (or, when it does not exist yet, its
/// nearest existing ancestor) is on, or None for a local or unknown one.
/// A symbolic link is on its folder's volume: statfs(2) follows the link to
/// the node it points to, so a link published in a project on a share,
/// pointing to the vault on this Mac, would read as local (found on the
/// owner's SMB share, 2026-12-04).
pub(crate) fn network_type(path: &Path) -> Option<String> {
    let start =
        if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            path.parent()?
        } else {
            path
        };
    let existing = start.ancestors().find(|ancestor| ancestor.exists())?;
    filesystem_type(existing).filter(|name| is_network_type(name))
}

pub(crate) fn is_network(path: &Path) -> bool {
    network_type(path).is_some()
}

/// Debug builds and the .e2e desktop build only: whether `path` is inside a
/// folder the tests report as smbfs (`KINANA_TEST_NETWORK_VOLUME`, one path or
/// several joined by `:`). The .e2e build gets it through the
/// `e2e-network-simulation` feature, for the network consent spec (owner
/// decision 2026-12-05); the faults and races below stay debug-only. Release
/// builds never simulate (scripts/static-isolation.py checks the release app
/// and CLI for the variable's name).
#[cfg(any(debug_assertions, feature = "e2e-network-simulation"))]
pub(crate) fn simulated(path: &Path) -> bool {
    std::env::var_os("KINANA_TEST_NETWORK_VOLUME").is_some_and(|value| {
        value
            .to_string_lossy()
            .split(':')
            .any(|network| !network.is_empty() && path.starts_with(network))
    })
}

#[cfg(not(any(debug_assertions, feature = "e2e-network-simulation")))]
pub(crate) fn simulated(_: &Path) -> bool {
    false
}

/// Debug builds only (0.8 item N3): a **simulated** dropped connection, for
/// the tests; no disk is disconnected. When `KINANA_TEST_NETWORK_FAULT`
/// names `point` (`sync`, `rename`, `reread` or `digest`) and `path` is in a
/// simulated network folder, the first such step of this process fails;
/// every later one (the rollback included) runs normally. Release builds
/// never fail here.
#[cfg(debug_assertions)]
pub(crate) fn fault(point: &str, path: &Path) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRED: AtomicBool = AtomicBool::new(false);
    simulated(path)
        && std::env::var("KINANA_TEST_NETWORK_FAULT").is_ok_and(|value| value == point)
        && !FIRED.swap(true, Ordering::SeqCst)
}

#[cfg(not(debug_assertions))]
pub(crate) fn fault(_: &str, _: &Path) -> bool {
    false
}

/// Debug builds only (0.8 review I3): a **simulated** race at publication on
/// a network volume, for the tests; nothing is written on a real share. When
/// `KINANA_TEST_NETWORK_RACE` is `target` and `target` is in a simulated
/// network folder, the first publication of this process finds a file of
/// another program put at `target` after its checks; when it is `parent`,
/// the folder holding `target` is moved aside to `<name>.moved` and a link
/// to `KINANA_TEST_NETWORK_RACE_OUTSIDE` put in its place. With
/// `KINANA_TEST_NETWORK_RACE_NAME`, only a target of that file name counts
/// as the first. Release builds never do this.
#[cfg(debug_assertions)]
pub(crate) fn race(target: &Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRED: AtomicBool = AtomicBool::new(false);
    if !simulated(target) {
        return;
    }
    let Ok(race) = std::env::var("KINANA_TEST_NETWORK_RACE") else {
        return;
    };
    if std::env::var_os("KINANA_TEST_NETWORK_RACE_NAME")
        .is_some_and(|name| target.file_name() != Some(name.as_os_str()))
    {
        return;
    }
    if FIRED.swap(true, Ordering::SeqCst) {
        return;
    }
    let parent = target.parent().expect("target parent");
    match race.as_str() {
        "target" => {
            let _ = fs::write(target, b"written by another program\n");
        }
        "parent" => {
            let mut moved = parent.as_os_str().to_owned();
            moved.push(".moved");
            if let Some(outside) = std::env::var_os("KINANA_TEST_NETWORK_RACE_OUTSIDE")
                && fs::rename(parent, &moved).is_ok()
            {
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(outside, parent);
            }
        }
        _ => {}
    }
}

#[cfg(not(debug_assertions))]
pub(crate) fn race(_: &Path) {}

/// Debug builds only (0.8 re-review N4): a share that refuses hard links.
/// When `KINANA_TEST_NETWORK_NO_HARDLINKS` is set and `target` is in a
/// simulated network folder, a hard link to `target` fails as such a share
/// fails it (EPERM), so the publication takes its rename path. Release
/// builds never do this.
#[cfg(debug_assertions)]
pub(crate) fn hard_links_refused(target: &Path) -> bool {
    simulated(target) && std::env::var_os("KINANA_TEST_NETWORK_NO_HARDLINKS").is_some()
}

#[cfg(not(debug_assertions))]
pub(crate) fn hard_links_refused(_: &Path) -> bool {
    false
}

/// Debug builds only (0.8 re-review N4): when `KINANA_TEST_NETWORK_RACE` is
/// `target-early`, a file of another program is put at `target` in a
/// simulated network folder before the publication's check of the target
/// (after the activation was planned), once per process, filtered by
/// `KINANA_TEST_NETWORK_RACE_NAME` as [`race`] is. Release builds never do
/// this.
#[cfg(debug_assertions)]
pub(crate) fn early_race(target: &Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRED: AtomicBool = AtomicBool::new(false);
    if !simulated(target)
        || std::env::var("KINANA_TEST_NETWORK_RACE").as_deref() != Ok("target-early")
        || std::env::var_os("KINANA_TEST_NETWORK_RACE_NAME")
            .is_some_and(|name| target.file_name() != Some(name.as_os_str()))
        || FIRED.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let _ = fs::write(target, b"written by another program\n");
}

#[cfg(not(debug_assertions))]
pub(crate) fn early_race(_: &Path) {}

/// Debug builds only (0.8 re-review N5): a **simulated** race at a removal
/// on rollback or cleanup, between the check of what is at `target` and its
/// removal. When `KINANA_TEST_REMOVAL_RACE` is `parent` and `target` is in a
/// simulated network folder, the folder holding `target` is moved aside
/// (`<folder>.moved`) and a symbolic link to
/// `KINANA_TEST_REMOVAL_RACE_OUTSIDE` put in its place, once per process.
/// With `KINANA_TEST_REMOVAL_RACE_NAME`, only a target of that file name
/// counts. Release builds never do this.
#[cfg(debug_assertions)]
pub(crate) fn removal_race(target: &Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRED: AtomicBool = AtomicBool::new(false);
    if !simulated(target)
        || std::env::var("KINANA_TEST_REMOVAL_RACE").as_deref() != Ok("parent")
        || std::env::var_os("KINANA_TEST_REMOVAL_RACE_NAME")
            .is_some_and(|name| target.file_name() != Some(name.as_os_str()))
        || FIRED.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let parent = target.parent().expect("target parent");
    let mut moved = parent.as_os_str().to_owned();
    moved.push(".moved");
    if let Some(outside) = std::env::var_os("KINANA_TEST_REMOVAL_RACE_OUTSIDE")
        && fs::rename(parent, &moved).is_ok()
    {
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(outside, parent);
    }
}

#[cfg(not(debug_assertions))]
pub(crate) fn removal_race(_: &Path) {}

/// The file system type of an existing path, or None when it is unknown.
fn filesystem_type(path: &Path) -> Option<String> {
    // Debug builds and the .e2e build only: the tests report local folders
    // as smbfs, so no test writes to a network disk. As statfs(2) does, a symbolic link is
    // followed: the type is the one of the node it points to.
    if simulated(&fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())) {
        return Some("smbfs".into());
    }
    statfs_type(path)
}

#[cfg(target_os = "macos")]
fn statfs_type(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    // `struct statfs` with 64-bit inodes (sys/mount.h); 2168 bytes.
    #[repr(C)]
    struct StatFs {
        f_bsize: u32,
        f_iosize: i32,
        f_blocks: u64,
        f_bfree: u64,
        f_bavail: u64,
        f_files: u64,
        f_ffree: u64,
        f_fsid: [i32; 2],
        f_owner: u32,
        f_type: u32,
        f_flags: u32,
        f_fssubtype: u32,
        f_fstypename: [u8; 16],
        f_mntonname: [u8; 1024],
        f_mntfromname: [u8; 1024],
        f_flags_ext: u32,
        f_reserved: [u32; 7],
    }
    unsafe extern "C" {
        #[cfg_attr(target_arch = "x86_64", link_name = "statfs$INODE64")]
        fn statfs(path: *const std::ffi::c_char, buf: *mut StatFs) -> i32;
    }
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buffer = std::mem::MaybeUninit::<StatFs>::zeroed();
    // The path is NUL-terminated and the buffer has the size statfs writes.
    if unsafe { statfs(path.as_ptr(), buffer.as_mut_ptr()) } != 0 {
        return None;
    }
    let buffer = unsafe { buffer.assume_init() };
    let name = &buffer.f_fstypename;
    let end = name
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(name.len());
    Some(String::from_utf8_lossy(&name[..end]).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn statfs_type(_: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_types_are_named_and_local_ones_are_not() {
        for name in ["smbfs", "afpfs", "nfs", "webdav"] {
            assert!(is_network_type(name), "{name}");
        }
        for name in ["apfs", "hfs", "msdos", "exfat", "devfs"] {
            assert!(!is_network_type(name), "{name}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_local_temporary_folder_is_not_refused() {
        let temp = std::env::temp_dir().canonicalize().unwrap();
        assert_eq!(filesystem_type(&temp).as_deref(), Some("apfs"));
        assert_eq!(filesystem_type(Path::new("/dev")).as_deref(), Some("devfs"));
        refuse_network(&temp.join("not/created/yet")).unwrap();
    }

    /// Owner decision 2026-12-05: the simulated network folder is compiled
    /// into debug builds and the .e2e desktop build (`e2e-network-simulation`)
    /// only, and the feature brings the folder alone: the simulated faults
    /// stay debug-only. Checked in a child process, the only one with the
    /// variables set; run it in each build (`--release`, with and without the
    /// feature) to see both sides. Nothing is written.
    #[test]
    fn network_simulation_is_compiled_only_into_debug_and_e2e_builds() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let name = "volumes::tests::network_simulation_child";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .args(["--exact", name, "--test-threads", "1"])
            .env("KINANA_TEST_SIMULATION_CHILD", "1")
            .env("KINANA_TEST_NETWORK_VOLUME", &folder)
            .env("KINANA_TEST_NETWORK_FAULT", "sync")
            .env("KINANA_TEST_NETWORK_NO_HARDLINKS", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(&format!("test {name} ... ok")),
            "{stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn network_simulation_child() {
        if std::env::var_os("KINANA_TEST_SIMULATION_CHILD").is_none() {
            return;
        }
        let folder =
            std::path::PathBuf::from(std::env::var_os("KINANA_TEST_NETWORK_VOLUME").unwrap());
        let project = folder.join("project-not-created");
        let compiled = cfg!(any(debug_assertions, feature = "e2e-network-simulation"));
        assert_eq!(simulated(&project), compiled);
        assert_eq!(
            network_type(&project).as_deref(),
            compiled.then_some("smbfs")
        );
        assert_eq!(hard_links_refused(&project), cfg!(debug_assertions));
        assert_eq!(fault("sync", &project), cfg!(debug_assertions));
    }
}
