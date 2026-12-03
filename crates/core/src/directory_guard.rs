//! Membership of an existing project or scan root in protected directories.
use crate::Result;
use std::{fs, io, path::Path};

#[cfg(unix)]
type Identity = (u64, u64);
#[cfg(windows)]
type Identity = (u64, [u8; 16]);
#[cfg(not(any(unix, windows)))]
type Identity = ();

#[cfg(unix)]
pub(crate) fn identity(path: &Path) -> io::Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path)?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
pub(crate) fn identity(path: &Path) -> io::Result<Identity> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    #[repr(C)]
    struct FileIdInfo {
        volume: u64,
        id: [u8; 16],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut std::ffi::c_void,
            class: i32,
            info: *mut FileIdInfo,
            size: u32,
        ) -> i32;
    }
    let handle = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(0x02000000) // FILE_FLAG_BACKUP_SEMANTICS opens directories.
        .open(path)?;
    let mut info = FileIdInfo {
        volume: 0,
        id: [0; 16],
    };
    // FileIdInfo (18) fills the volume serial and 128-bit file ID atomically.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            18,
            &mut info,
            size_of::<FileIdInfo>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((info.volume, info.id))
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn identity(_path: &Path) -> io::Result<Identity> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(crate) struct Directory<'a> {
    path: &'a Path,
    ancestors: Vec<Identity>,
}

impl<'a> Directory<'a> {
    pub(crate) fn open(path: &'a Path) -> Result<Self> {
        let ancestors = path.ancestors().map(identity).collect::<io::Result<_>>()?;
        Ok(Self { path, ancestors })
    }

    pub(crate) fn matches(&self, root: &Path) -> Result<bool> {
        self.compare(root, false, false)
    }

    pub(crate) fn within(&self, root: &Path) -> Result<bool> {
        self.compare(root, true, false)
    }

    /// Membership in a recorded import source. A source that cannot be
    /// inspected (for example permission denied) keeps only the name
    /// comparison, so it cannot block activation for unrelated projects.
    pub(crate) fn within_source(&self, source: &Path) -> Result<bool> {
        self.compare(source, true, true)
    }

    fn compare(
        &self,
        root: &Path,
        descendants: bool,
        name_only_if_unreadable: bool,
    ) -> Result<bool> {
        if self.path == root || (descendants && self.path.starts_with(root)) {
            return Ok(true);
        }
        match identity(root) {
            Ok(id) if descendants => Ok(self.ancestors.contains(&id)),
            Ok(id) => Ok(self.ancestors.first() == Some(&id)),
            Err(e)
                if name_only_if_unreadable
                    || matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn protected_project(&self, vault: &Path, home: &Path) -> Result<bool> {
        if self.matches(home)? || self.within(vault)? {
            return Ok(true);
        }
        for root in crate::activation_risk::AGENT_ROOTS {
            if self.within(&home.join(root))? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
