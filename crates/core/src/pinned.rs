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

    /// The kind of `name` in this directory, a link not followed; `None`
    /// when nothing is there (0.8 review I3).
    pub(crate) fn kind_at(&self, name: &OsStr) -> io::Result<Option<Kind>> {
        #[cfg(target_os = "macos")]
        {
            sys::kind_at(&self.file, name)
        }
        #[cfg(not(target_os = "macos"))]
        {
            match std::fs::symlink_metadata(self.path.join(name)) {
                Ok(metadata) => Ok(Some(if metadata.file_type().is_symlink() {
                    Kind::Link
                } else if metadata.is_dir() {
                    Kind::Directory
                } else if metadata.is_file() {
                    Kind::File
                } else {
                    Kind::Other
                })),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }
    }

    /// Whether `other` is this same directory (device and inode).
    pub(crate) fn same_as(&self, other: &Self) -> io::Result<bool> {
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::MetadataExt;
            let (left, right) = (self.file.metadata()?, other.file.metadata()?);
            Ok(left.dev() == right.dev() && left.ino() == right.ino())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(self.path == other.path)
        }
    }

    /// `rename(2)` of `from` in this directory to `to` in `target`, relative
    /// to both descriptors: a link put in place of either directory after it
    /// was opened is not followed. Like `rename`, it replaces a file or an
    /// empty directory at `to`.
    pub(crate) fn rename_to(&self, from: &OsStr, target: &Self, to: &OsStr) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::rename_at(&self.file, from, &target.file, to)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::rename(self.path.join(from), target.path.join(to))
        }
    }

    /// `from` in this directory renamed to `to` in `target`, relative to
    /// both descriptors and only when nothing, a link or an empty folder
    /// included, is at `to` (`EEXIST` then): `renameatx_np` with
    /// `RENAME_EXCL` (0.10 item 8). A link put in place of either directory
    /// after it was opened is not followed, and a link at `from` is renamed,
    /// not followed. Elsewhere the exclusive rename of the two paths.
    pub(crate) fn rename_exclusive_to(
        &self,
        from: &OsStr,
        target: &Self,
        to: &OsStr,
    ) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::rename_exclusive_at(&self.file, from, &target.file, to)
        }
        #[cfg(not(target_os = "macos"))]
        {
            crate::safe_rename::rename_no_replace(&self.path.join(from), &target.path.join(to))
        }
    }

    /// A second hard link `to` in `target` to the node `from` in this
    /// directory, relative to both descriptors; it fails with `EEXIST` when
    /// anything is at `to`, and a link at `from` is linked, not followed.
    pub(crate) fn link_to(&self, from: &OsStr, target: &Self, to: &OsStr) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::link_at(&self.file, from, &target.file, to)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::hard_link(self.path.join(from), target.path.join(to))
        }
    }

    /// Removes the name `name` (not a directory) from this directory.
    pub(crate) fn unlink(&self, name: &OsStr) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::unlink_at(&self.file, name)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::remove_file(self.path.join(name))
        }
    }

    /// The destination of the symbolic link `name` in this directory, read
    /// relative to the descriptor (`readlinkat`) as it is written in the
    /// link, never followed (R3-4). An error (`EINVAL`) when `name` is not a
    /// link, `ENOENT` when nothing is there.
    pub(crate) fn read_link_at(&self, name: &OsStr) -> io::Result<std::path::PathBuf> {
        #[cfg(target_os = "macos")]
        {
            sys::read_link_at(&self.file, name)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::read_link(self.path.join(name))
        }
    }

    /// A new regular file `name` in this directory with `mode`, opened for
    /// writing relative to the descriptor (`O_CREAT | O_EXCL | O_NOFOLLOW`,
    /// R3-4): it fails with `EEXIST` when anything, a link included, is at
    /// `name`, and a link put in place of a folder on the way after this
    /// directory was opened is not followed.
    pub(crate) fn create_new(&self, name: &OsStr, mode: u32) -> io::Result<File> {
        #[cfg(target_os = "macos")]
        {
            sys::create_at(&self.file, name, mode)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(mode);
            }
            #[cfg(not(unix))]
            let _ = mode;
            options.open(self.path.join(name))
        }
    }

    /// A new directory `name` in this directory with `mode` (less the
    /// umask), made relative to the descriptor (`mkdirat`, 0.9 item 4): it
    /// fails with `EEXIST` when anything, a link included, is at `name`, and
    /// a link put in place of a folder on the way after this directory was
    /// opened is not followed.
    pub(crate) fn create_dir(&self, name: &OsStr, mode: u32) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::mkdir_at(&self.file, name, mode)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(mode);
            }
            #[cfg(not(unix))]
            let _ = mode;
            builder.create(self.path.join(name))
        }
    }

    /// Gives this directory `permissions` through its descriptor (`fchmod`,
    /// 0.9 item 4): the directory opened, whatever its path names now.
    pub(crate) fn set_permissions(&self, permissions: std::fs::Permissions) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.file.set_permissions(permissions)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::set_permissions(&self.path, permissions)
        }
    }

    /// The device and inode of `name` in this directory, a link not
    /// followed; `None` when nothing is there (0.8 re-review N5).
    #[cfg(unix)]
    pub(crate) fn identity_at(&self, name: &OsStr) -> io::Result<Option<(u64, u64)>> {
        #[cfg(target_os = "macos")]
        {
            sys::identity_at(&self.file, name)
        }
        #[cfg(not(target_os = "macos"))]
        {
            use std::os::unix::fs::MetadataExt;
            match std::fs::symlink_metadata(self.path.join(name)) {
                Ok(metadata) => Ok(Some((metadata.dev(), metadata.ino()))),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }
    }

    /// This directory's own metadata, from its descriptor.
    pub(crate) fn metadata(&self) -> io::Result<Metadata> {
        #[cfg(target_os = "macos")]
        {
            self.file.metadata()
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::symlink_metadata(&self.path)
        }
    }

    /// Removes the empty directory `name` from this directory.
    pub(crate) fn remove_dir(&self, name: &OsStr) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::remove_dir_at(&self.file, name)
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::remove_dir(self.path.join(name))
        }
    }

    /// Empties this directory (0.8 re-review N5): every entry is removed
    /// relative to its folder's descriptor, each folder opened without
    /// following a link and made writable for its owner first; a link is
    /// removed, never followed.
    pub(crate) fn remove_contents(&self) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = self.file.metadata()?.permissions().mode();
            self.file
                .set_permissions(std::fs::Permissions::from_mode(mode | 0o700))?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::symlink_metadata(&self.path)?.permissions().mode();
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(mode | 0o700))?;
        }
        for (name, _) in self.entries()? {
            match self.kind_at(&name)? {
                None => {}
                Some(Kind::Directory) => match self.dir(&name)? {
                    Some(child) => {
                        child.remove_contents()?;
                        self.remove_dir(&name)?;
                    }
                    // No longer a directory when opened: removed as a name.
                    None => self.unlink(&name)?,
                },
                Some(_) => self.unlink(&name)?,
            }
        }
        Ok(())
    }

    /// A symbolic link `name` in this directory pointing to `destination`;
    /// it fails with `EEXIST` when anything is at `name`.
    pub(crate) fn symlink(&self, destination: &Path, name: &OsStr) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            sys::symlink_at(destination, &self.file, name)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::os::unix::fs::symlink(destination, self.path.join(name))
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(destination, self.path.join(name))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (destination, name);
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use super::Kind;
    use std::ffi::{CString, OsStr, OsString, c_char, c_int, c_uint, c_void};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    pub(super) const O_NONBLOCK: c_int = 0x0004;
    const O_WRONLY: c_int = 0x0001;
    const O_CREAT: c_int = 0x0200;
    const O_EXCL: c_int = 0x0800;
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

    const AT_SYMLINK_NOFOLLOW: c_int = 0x0020;
    const AT_REMOVEDIR: c_int = 0x0080;
    const S_IFMT: u16 = 0o170_000;

    /// The start of `struct stat` with 64-bit inodes (the only layout on
    /// arm64, the `$INODE64` one on x86_64), padded beyond its 144 bytes.
    #[repr(C, align(8))]
    struct Stat {
        st_dev: i32,
        st_mode: u16,
        st_nlink: u16,
        st_ino: u64,
        rest: [u8; 240],
    }

    unsafe extern "C" {
        #[cfg_attr(target_arch = "x86_64", link_name = "fstatat$INODE64")]
        fn fstatat(fd: c_int, path: *const c_char, buf: *mut Stat, flag: c_int) -> c_int;
        fn renameat(from_fd: c_int, from: *const c_char, to_fd: c_int, to: *const c_char) -> c_int;
        fn renameatx_np(
            from_fd: c_int,
            from: *const c_char,
            to_fd: c_int,
            to: *const c_char,
            flags: c_uint,
        ) -> c_int;
        fn linkat(
            from_fd: c_int,
            from: *const c_char,
            to_fd: c_int,
            to: *const c_char,
            flag: c_int,
        ) -> c_int;
        fn unlinkat(fd: c_int, path: *const c_char, flag: c_int) -> c_int;
        fn mkdirat(fd: c_int, path: *const c_char, mode: u16) -> c_int;
        fn symlinkat(destination: *const c_char, fd: c_int, path: *const c_char) -> c_int;
        fn readlinkat(fd: c_int, path: *const c_char, buf: *mut c_char, size: usize) -> isize;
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
        #[cfg(test)]
        crate::vault::probe::open(name);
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

    /// A new regular file `name` relative to `dir`, created with `mode` and
    /// opened for writing; `EEXIST` when anything (a link too) is there.
    pub(super) fn create_at(dir: &File, name: &OsStr, mode: c_uint) -> io::Result<File> {
        let name = c_name(name)?;
        // SAFETY: `dir` is an open descriptor and `name` is NUL-terminated,
        // both valid for the duration of the call; with O_CREAT the mode is
        // read as the variadic unsigned int argument passed.
        let fd = unsafe {
            openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC,
                mode,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `openat` returned a new descriptor that nothing else owns.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// The destination written in the link `name` relative to `dir`.
    pub(super) fn read_link_at(dir: &File, name: &OsStr) -> io::Result<std::path::PathBuf> {
        let name = c_name(name)?;
        let mut buffer = vec![0_u8; 1024];
        loop {
            // SAFETY: `dir` is open, `name` NUL-terminated and `buffer`
            // writable for `buffer.len()` bytes, all valid for the call.
            let length = unsafe {
                readlinkat(
                    dir.as_raw_fd(),
                    name.as_ptr(),
                    buffer.as_mut_ptr().cast::<c_char>(),
                    buffer.len(),
                )
            };
            let Ok(length) = usize::try_from(length) else {
                return Err(io::Error::last_os_error());
            };
            // A destination that filled the buffer may have been cut short.
            if length < buffer.len() {
                buffer.truncate(length);
                return Ok(OsString::from_vec(buffer).into());
            }
            buffer.resize(buffer.len() * 2, 0);
        }
    }

    fn c_name(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in file name"))
    }

    fn checked(result: c_int) -> io::Result<()> {
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn kind_at(dir: &File, name: &OsStr) -> io::Result<Option<Kind>> {
        #[cfg(test)]
        crate::vault::probe::call();
        let name = c_name(name)?;
        let mut stat = Stat {
            st_dev: 0,
            st_mode: 0,
            st_nlink: 0,
            st_ino: 0,
            rest: [0; 240],
        };
        // SAFETY: `dir` is open, `name` NUL-terminated and `stat` larger
        // than the `struct stat` written, all valid for the call.
        let result = unsafe {
            fstatat(
                dir.as_raw_fd(),
                name.as_ptr(),
                &mut stat,
                AT_SYMLINK_NOFOLLOW,
            )
        };
        if result < 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ENOENT) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        Ok(Some(match stat.st_mode & S_IFMT {
            0o040_000 => Kind::Directory,
            0o100_000 => Kind::File,
            0o120_000 => Kind::Link,
            _ => Kind::Other,
        }))
    }

    pub(super) fn identity_at(dir: &File, name: &OsStr) -> io::Result<Option<(u64, u64)>> {
        let name = c_name(name)?;
        let mut stat = Stat {
            st_dev: 0,
            st_mode: 0,
            st_nlink: 0,
            st_ino: 0,
            rest: [0; 240],
        };
        // SAFETY: as in `kind_at`.
        let result = unsafe {
            fstatat(
                dir.as_raw_fd(),
                name.as_ptr(),
                &mut stat,
                AT_SYMLINK_NOFOLLOW,
            )
        };
        if result < 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ENOENT) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        // As `MetadataExt::dev` widens `st_dev`.
        Ok(Some((stat.st_dev as u64, stat.st_ino)))
    }

    pub(super) fn rename_at(
        from_dir: &File,
        from: &OsStr,
        to_dir: &File,
        to: &OsStr,
    ) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: both descriptors are open and both names NUL-terminated
        // for the duration of the call.
        checked(unsafe {
            renameat(
                from_dir.as_raw_fd(),
                from.as_ptr(),
                to_dir.as_raw_fd(),
                to.as_ptr(),
            )
        })
    }

    /// `renameatx_np(2)` flag: fail with `EEXIST` when anything is at the
    /// destination.
    const RENAME_EXCL: c_uint = 0x0000_0004;

    pub(super) fn rename_exclusive_at(
        from_dir: &File,
        from: &OsStr,
        to_dir: &File,
        to: &OsStr,
    ) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: both descriptors are open and both names NUL-terminated
        // for the duration of the call.
        checked(unsafe {
            renameatx_np(
                from_dir.as_raw_fd(),
                from.as_ptr(),
                to_dir.as_raw_fd(),
                to.as_ptr(),
                RENAME_EXCL,
            )
        })
    }

    pub(super) fn link_at(
        from_dir: &File,
        from: &OsStr,
        to_dir: &File,
        to: &OsStr,
    ) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: as for `rename_at`; flag 0 does not follow a link at
        // `from`.
        checked(unsafe {
            linkat(
                from_dir.as_raw_fd(),
                from.as_ptr(),
                to_dir.as_raw_fd(),
                to.as_ptr(),
                0,
            )
        })
    }

    pub(super) fn unlink_at(dir: &File, name: &OsStr) -> io::Result<()> {
        let name = c_name(name)?;
        // SAFETY: `dir` is open and `name` NUL-terminated for the call.
        checked(unsafe { unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) })
    }

    pub(super) fn remove_dir_at(dir: &File, name: &OsStr) -> io::Result<()> {
        let name = c_name(name)?;
        // SAFETY: `dir` is open and `name` NUL-terminated for the call.
        checked(unsafe { unlinkat(dir.as_raw_fd(), name.as_ptr(), AT_REMOVEDIR) })
    }

    /// A new directory `name` relative to `dir` with `mode`; `EEXIST` when
    /// anything (a link too) is there.
    pub(super) fn mkdir_at(dir: &File, name: &OsStr, mode: c_uint) -> io::Result<()> {
        let name = c_name(name)?;
        let mode = u16::try_from(mode & 0o7777).expect("a mode fits mode_t");
        // SAFETY: `dir` is open and `name` NUL-terminated for the call.
        checked(unsafe { mkdirat(dir.as_raw_fd(), name.as_ptr(), mode) })
    }

    pub(super) fn symlink_at(
        destination: &std::path::Path,
        dir: &File,
        name: &OsStr,
    ) -> io::Result<()> {
        let (destination, name) = (c_name(destination.as_os_str())?, c_name(name)?);
        // SAFETY: `dir` is open and both strings NUL-terminated for the call.
        checked(unsafe { symlinkat(destination.as_ptr(), dir.as_raw_fd(), name.as_ptr()) })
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
