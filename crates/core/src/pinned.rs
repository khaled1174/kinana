//! A skill directory read through open descriptors (independent review §5
//! and §6, owner 2026-11-28).
//!
//! On macOS the directory is opened one component at a time from `/`, each
//! with `openat` relative to the one before and `O_NOFOLLOW`, so a symbolic
//! link anywhere on the way, put there at any moment, is not followed.
//! Every name under it is opened the same way, relative to its parent's
//! descriptor, and judged by `fstat` on what was opened, never by a look at
//! the path beforehand. A directory is listed from its own descriptor.
//!
//! Elsewhere (Windows) the path is looked at first, as before, and a file is
//! then opened without following a reparse point and judged by its open
//! handle. A directory swapped for a link between the look and the listing
//! is not covered there.
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;
use std::path::{Component, Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
    Other,
}

pub(crate) enum Opened {
    Missing,
    /// A link, a directory, or a special file: not opened for reading, or
    /// opened and found not to be a regular file.
    NotRegular,
    File(File, Metadata),
}

/// An open directory.
pub(crate) struct Dir {
    #[cfg(target_os = "macos")]
    file: File,
    #[cfg(not(target_os = "macos"))]
    path: PathBuf,
}

impl Dir {
    /// `path` (absolute, without `.` or `..`) as a directory reached without
    /// passing through a symbolic link; `None` when a component is a link,
    /// is missing, or is not a directory at the moment it is opened.
    pub(crate) fn open(path: &Path) -> io::Result<Option<Self>> {
        #[cfg(target_os = "macos")]
        {
            let mut components = path.components();
            if components.next() != Some(Component::RootDir) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected an absolute path",
                ));
            }
            let mut dir = Self {
                file: File::open("/")?,
            };
            for component in components {
                let Component::Normal(name) = component else {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Expected a path without . or ..",
                    ));
                };
                match dir.dir(name)? {
                    Some(next) => dir = next,
                    None => return Ok(None),
                }
            }
            Ok(Some(dir))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut checked = PathBuf::new();
            for component in path.components() {
                checked.push(component.as_os_str());
                match std::fs::symlink_metadata(&checked) {
                    Ok(metadata) if metadata.file_type().is_symlink() => return Ok(None),
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                    Err(error) => return Err(error),
                }
            }
            Ok(std::fs::symlink_metadata(path)
                .is_ok_and(|metadata| metadata.is_dir())
                .then(|| Self { path: path.into() }))
        }
    }

    /// The directory `name` inside this one; `None` when it is a link, is
    /// missing, or is not a directory when opened.
    pub(crate) fn dir(&self, name: &OsStr) -> io::Result<Option<Self>> {
        #[cfg(target_os = "macos")]
        {
            match sys::open_at(&self.file, name, sys::O_DIRECTORY) {
                Ok(file) if file.metadata()?.is_dir() => Ok(Some(Self { file })),
                Ok(_) => Ok(None),
                Err(error) if sys::not_followed(&error) => Ok(None),
                Err(error) => Err(error),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let path = self.path.join(name);
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_dir() => Ok(Some(Self { path })),
                Ok(_) => Ok(None),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }
    }

    /// The directory at `relative` (normal components only) below this one,
    /// each component opened as in [`Dir::dir`].
    pub(crate) fn descend(&self, relative: &Path) -> io::Result<Option<Self>> {
        let mut current: Option<Self> = None;
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Ok(None);
            };
            let next = current.as_ref().unwrap_or(self).dir(name)?;
            match next {
                Some(next) => current = Some(next),
                None => return Ok(None),
            }
        }
        match current {
            Some(dir) => Ok(Some(dir)),
            None => self.reopen().map(Some),
        }
    }

    fn reopen(&self) -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        {
            Ok(Self {
                file: sys::open_at(&self.file, OsStr::new("."), sys::O_DIRECTORY)?,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(Self {
                path: self.path.clone(),
            })
        }
    }

    /// The regular file `name` inside this one, opened for reading. A link
    /// is not followed; a directory or special file is not read.
    pub(crate) fn file(&self, name: &OsStr) -> io::Result<Opened> {
        #[cfg(target_os = "macos")]
        {
            // O_NONBLOCK: opening a FIFO put there returns at once.
            match sys::open_at(&self.file, name, sys::O_NONBLOCK) {
                Ok(file) => {
                    let metadata = file.metadata()?;
                    Ok(if metadata.is_file() {
                        Opened::File(file, metadata)
                    } else {
                        Opened::NotRegular
                    })
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Opened::Missing),
                Err(error) if sys::not_followed(&error) => Ok(Opened::NotRegular),
                Err(error) => Err(error),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let path = self.path.join(name);
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(_) => return Ok(Opened::NotRegular),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(Opened::Missing);
                }
                Err(error) => return Err(error),
            }
            let mut options = std::fs::OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
                options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
            }
            let file = match options.open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(Opened::Missing);
                }
                Err(error) => return Err(error),
            };
            let metadata = file.metadata()?;
            Ok(
                if metadata.is_file() && !metadata.file_type().is_symlink() {
                    Opened::File(file, metadata)
                } else {
                    Opened::NotRegular
                },
            )
        }
    }

    /// The names in this directory with their kind, `.` and `..` left out.
    pub(crate) fn entries(&self) -> io::Result<Vec<(OsString, Kind)>> {
        #[cfg(target_os = "macos")]
        {
            sys::entries(&self.file)?
                .into_iter()
                .map(|(name, kind)| {
                    let kind = match kind {
                        Some(kind) => kind,
                        // DT_UNKNOWN: judged by opening, as everything else.
                        None => {
                            if self.dir(&name)?.is_some() {
                                Kind::Directory
                            } else if matches!(self.file(&name)?, Opened::File(..)) {
                                Kind::File
                            } else {
                                Kind::Other
                            }
                        }
                    };
                    Ok((name, kind))
                })
                .collect()
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::read_dir(&self.path)?
                .map(|entry| {
                    let entry = entry?;
                    let kind = entry.file_type()?;
                    let kind = if kind.is_symlink() {
                        Kind::Link
                    } else if kind.is_dir() {
                        Kind::Directory
                    } else if kind.is_file() {
                        Kind::File
                    } else {
                        Kind::Other
                    };
                    Ok((entry.file_name(), kind))
                })
                .collect()
        }
    }

    /// The kind of `name` in this directory's listing, or `None` when it is
    /// not listed.
    pub(crate) fn kind(&self, name: &OsStr) -> io::Result<Option<Kind>> {
        Ok(self
            .entries()?
            .into_iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, kind)| kind))
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use super::Kind;
    use std::ffi::{CString, OsStr, OsString, c_char, c_int, c_void};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    pub(super) const O_NONBLOCK: c_int = 0x0004;
    const O_NOFOLLOW: c_int = 0x0100;
    pub(super) const O_DIRECTORY: c_int = 0x0010_0000;
    const O_CLOEXEC: c_int = 0x0100_0000;
    const ELOOP: i32 = 62;
    const ENOTDIR: i32 = 20;
    const ENOENT: i32 = 2;

    /// `struct dirent` with 64-bit inodes, the only layout on arm64 and the
    /// one the `$INODE64` symbols use on x86_64.
    #[repr(C)]
    struct Dirent {
        d_ino: u64,
        d_seekoff: u64,
        d_reclen: u16,
        d_namlen: u16,
        d_type: u8,
        d_name: [c_char; 1024],
    }

    unsafe extern "C" {
        fn openat(fd: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
        #[cfg_attr(target_arch = "x86_64", link_name = "fdopendir$INODE64")]
        fn fdopendir(fd: c_int) -> *mut c_void;
        #[cfg_attr(target_arch = "x86_64", link_name = "readdir$INODE64")]
        fn readdir(dir: *mut c_void) -> *const Dirent;
        fn closedir(dir: *mut c_void) -> c_int;
        fn __error() -> *mut c_int;
    }

    /// The error of an open that met a link (`ELOOP`), or met something that
    /// is not a directory where one was asked for (`ENOTDIR`; macOS also
    /// answers this for a link opened with `O_DIRECTORY | O_NOFOLLOW`), or
    /// found nothing.
    pub(super) fn not_followed(error: &io::Error) -> bool {
        matches!(error.raw_os_error(), Some(ELOOP | ENOTDIR | ENOENT))
    }

    /// `name` (one component) opened relative to `dir`, never through a link.
    pub(super) fn open_at(dir: &File, name: &OsStr, flags: c_int) -> io::Result<File> {
        let name = CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in file name"))?;
        // SAFETY: `dir` is an open descriptor and `name` is NUL-terminated,
        // both valid for the duration of the call; the mode argument is not
        // read without O_CREAT.
        let fd = unsafe {
            openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                flags | O_NOFOLLOW | O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `openat` returned a new descriptor that nothing else owns.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// The entries of `dir`, read from a new open file description of it
    /// (its own offset), with the kind `readdir` reports (`None` for
    /// `DT_UNKNOWN`).
    pub(super) fn entries(dir: &File) -> io::Result<Vec<(OsString, Option<Kind>)>> {
        let fd = open_at(dir, OsStr::new("."), O_DIRECTORY)?.into_raw_fd();
        // SAFETY: `fd` is an open directory descriptor; on success the stream
        // owns it and `closedir` closes it.
        let stream = unsafe { fdopendir(fd) };
        if stream.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: the descriptor is still ours when fdopendir failed.
            drop(unsafe { File::from_raw_fd(fd) });
            return Err(error);
        }
        let mut out = Vec::new();
        let result = loop {
            // SAFETY: `__error` returns this thread's errno location.
            unsafe { *__error() = 0 };
            // SAFETY: `stream` is an open directory stream.
            let entry = unsafe { readdir(stream) };
            if entry.is_null() {
                // SAFETY: as above.
                let code = unsafe { *__error() };
                break if code == 0 {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(code))
                };
            }
            // SAFETY: a non-null entry points to a dirent valid until the next
            // readdir or closedir on this stream; the name is copied now.
            let entry = unsafe { &*entry };
            let length = usize::from(entry.d_namlen).min(entry.d_name.len());
            // SAFETY: `d_name` holds at least `d_namlen` initialized bytes.
            let name =
                unsafe { std::slice::from_raw_parts(entry.d_name.as_ptr().cast::<u8>(), length) };
            if name == b"." || name == b".." {
                continue;
            }
            let kind = match entry.d_type {
                4 => Some(Kind::Directory),
                8 => Some(Kind::File),
                10 => Some(Kind::Link),
                0 => None,
                _ => Some(Kind::Other),
            };
            out.push((OsString::from_vec(name.to_vec()), kind));
        };
        // SAFETY: `stream` is open and not used after this.
        unsafe { closedir(stream) };
        result.map(|()| out)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn opens_without_following_and_lists_from_the_descriptor() {
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let base = loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let base = temp.join(format!("kinana-pinned-{nanos:x}"));
            if fs::create_dir(&base).is_ok() {
                break base;
            }
        };
        fs::create_dir_all(base.join("root/sub")).unwrap();
        fs::create_dir_all(base.join("outside")).unwrap();
        fs::write(base.join("root/file.txt"), "inside\n").unwrap();
        std::os::unix::fs::symlink(base.join("outside"), base.join("root/to-dir")).unwrap();
        std::os::unix::fs::symlink(base.join("root/file.txt"), base.join("root/to-file")).unwrap();
        std::os::unix::fs::symlink(base.join("root"), base.join("linked-root")).unwrap();

        assert!(Dir::open(&base.join("linked-root")).unwrap().is_none());
        assert!(Dir::open(&base.join("linked-root/sub")).unwrap().is_none());
        let root = Dir::open(&base.join("root")).unwrap().unwrap();
        let mut entries = root.entries().unwrap();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            entries,
            [
                ("file.txt".into(), Kind::File),
                ("sub".into(), Kind::Directory),
                ("to-dir".into(), Kind::Link),
                ("to-file".into(), Kind::Link),
            ]
        );
        assert!(root.dir(OsStr::new("sub")).unwrap().is_some());
        assert!(root.dir(OsStr::new("to-dir")).unwrap().is_none());
        assert!(root.dir(OsStr::new("file.txt")).unwrap().is_none());
        assert!(matches!(
            root.file(OsStr::new("to-file")).unwrap(),
            Opened::NotRegular
        ));
        assert!(matches!(
            root.file(OsStr::new("sub")).unwrap(),
            Opened::NotRegular
        ));
        assert!(matches!(
            root.file(OsStr::new("missing")).unwrap(),
            Opened::Missing
        ));
        let Opened::File(_, metadata) = root.file(OsStr::new("file.txt")).unwrap() else {
            panic!("file.txt is a regular file");
        };
        assert_eq!(metadata.len(), 7);
        // The descriptor keeps the directory it opened, whatever the path
        // names afterwards.
        fs::rename(base.join("root"), base.join("moved")).unwrap();
        std::os::unix::fs::symlink(base.join("outside"), base.join("root")).unwrap();
        assert_eq!(root.entries().unwrap().len(), 4);
        assert_eq!(root.kind(OsStr::new("sub")).unwrap(), Some(Kind::Directory));
        let _ = fs::remove_dir_all(&base);
    }
}
