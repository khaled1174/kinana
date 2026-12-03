//! Network volumes (0.7 item 32, owner decision 2026-12-02, option 3).
//! Kinana's writes rely on F_FULLFSYNC, exclusive renames and stable file
//! identities. A network file system (smbfs, afpfs, nfs, webdav) refuses or
//! weakens these, so a write there is refused before it starts, by the
//! file system type `statfs` reports, instead of failing half way.
use crate::{Error, Result};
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
    let Some(existing) = path.ancestors().find(|ancestor| ancestor.exists()) else {
        return Ok(());
    };
    match filesystem_type(existing) {
        Some(name) if is_network_type(&name) => Err(Error::decision(
            "NETWORK_VOLUME_UNSUPPORTED",
            format!(
                "{} is on a network volume ({name}); Kinana writes only to local disks. Nothing was written",
                path.display()
            ),
        )),
        _ => Ok(()),
    }
}

/// The file system type of an existing path, or None when it is unknown.
fn filesystem_type(path: &Path) -> Option<String> {
    // Debug builds only: the tests report one local folder as smbfs, so no
    // test writes to a network disk. It can only refuse more.
    #[cfg(debug_assertions)]
    if let Some(network) = std::env::var_os("KINANA_TEST_NETWORK_VOLUME")
        && path.starts_with(Path::new(&network))
    {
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
}
