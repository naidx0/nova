use seq_shell::{e, R};
#[cfg(unix)]
use std::io::Error;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

pub struct Directory {
    path: PathBuf,
    #[cfg(unix)]
    handle: File,
    #[cfg(windows)]
    _pins: Vec<File>,
}

impl Directory {
    pub fn open(path: &Path) -> R<Self> {
        if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
            return Err("Choose an absolute export folder without parent components".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let resolved = macos_system_root(path);
            let mut dir = Self {
                path: PathBuf::from("/"),
                handle: OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open("/")
                    .map_err(e)?,
            };
            for part in resolved.components() {
                if let Component::Normal(name) = part {
                    dir = dir.child_unix(name, false, false)?;
                }
            }
            Ok(dir)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const SHARE_READ_WRITE: u32 = 3;
            const OPEN_DIRECTORY_NO_FOLLOW: u32 = 0x0220_0000;
            let mut pins = Vec::new();
            // Open from the volume root down and deny delete sharing so a checked parent cannot be swapped.
            for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
                let file = OpenOptions::new()
                    .read(true)
                    .share_mode(SHARE_READ_WRITE)
                    .custom_flags(OPEN_DIRECTORY_NO_FOLLOW)
                    .open(ancestor)
                    .map_err(e)?;
                let metadata = file.metadata().map_err(e)?;
                if is_link(&metadata) || !metadata.is_dir() {
                    return Err("Linked export paths are not supported".into());
                }
                pins.push(file);
            }
            Ok(Self {
                path: path.into(),
                _pins: pins,
            })
        }
        #[cfg(not(any(windows, unix)))]
        Err("Safe export is unavailable on this platform".into())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn child(&self, name: &str, exclusive: bool) -> R<Self> {
        #[cfg(unix)]
        {
            self.child_unix(name.as_ref(), true, exclusive)
        }
        #[cfg(not(unix))]
        {
            let path = self.path.join(name);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == ErrorKind::AlreadyExists && !exclusive => {}
                Err(err) => return Err(e(err)),
            }
            Self::open(&path)
        }
    }

    pub fn remove_empty_child(&self, name: &str) {
        #[cfg(unix)]
        if let Ok(name) = unix_name(name.as_ref()) {
            use std::os::fd::AsRawFd;
            unsafe { libc::unlinkat(self.handle.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR) };
        }
        #[cfg(not(unix))]
        let _ = fs::remove_dir(self.path.join(name));
    }

    #[cfg(unix)]
    fn child_unix(&self, name: &std::ffi::OsStr, create: bool, exclusive: bool) -> R<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let name_c = unix_name(name).map_err(e)?;
        let parent = self.handle.as_raw_fd();
        if create && unsafe { libc::mkdirat(parent, name_c.as_ptr(), 0o700) } != 0 {
            let err = Error::last_os_error();
            if exclusive || err.kind() != ErrorKind::AlreadyExists {
                return Err(e(err));
            }
        }
        let flags = libc::O_DIRECTORY | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let fd = unsafe { libc::openat(parent, name_c.as_ptr(), flags) };
        if fd < 0 {
            return Err(format!(
                "Could not open export folder without following links: {}",
                Error::last_os_error()
            ));
        }
        // The successful open returns a new descriptor owned by this directory.
        Ok(Self {
            path: self.path.join(name),
            handle: unsafe { File::from_raw_fd(fd) },
        })
    }

    pub fn file_metadata(&self, name: &str) -> R<Option<Metadata>> {
        match fs::symlink_metadata(self.path.join(name)) {
            Ok(meta) if meta.is_file() && !is_link(&meta) => Ok(Some(meta)),
            Ok(_) => Err("Linked or non-regular export files are not supported".into()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(e(err)),
        }
    }

    pub fn write(&self, name: &str, text: &str, exclusive: bool) -> R<()> {
        let metadata = self.file_metadata(name)?;
        if exclusive && metadata.is_some() {
            return Err("The export file already exists".into());
        }
        let temp = format!(".nova-teach-{}.tmp", std::process::id());
        let mut file = self.open_temp(&temp).map_err(e)?;
        let result = (|| {
            file.write_all(text.as_bytes()).map_err(e)?;
            if let Some(meta) = metadata {
                file.set_permissions(meta.permissions()).map_err(e)?;
            }
            drop(file);
            self.file_metadata(name)?;
            self.publish(&temp, name, exclusive).map_err(e)
        })();
        self.clean_temp(&temp);
        result
    }

    #[cfg(unix)]
    fn open_temp(&self, temp: &str) -> std::io::Result<File> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let temp = unix_name(temp.as_ref())?;
        let flags =
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let fd = unsafe { libc::openat(self.handle.as_raw_fd(), temp.as_ptr(), flags, 0o600) };
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    #[cfg(not(unix))]
    fn open_temp(&self, temp: &str) -> std::io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path.join(temp))
    }

    #[cfg(unix)]
    fn publish(&self, temp: &str, name: &str, exclusive: bool) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        let temp = unix_name(temp.as_ref())?;
        let name = unix_name(name.as_ref())?;
        let dir = self.handle.as_raw_fd();
        let result = if exclusive {
            unsafe { libc::linkat(dir, temp.as_ptr(), dir, name.as_ptr(), 0) }
        } else {
            unsafe { libc::renameat(dir, temp.as_ptr(), dir, name.as_ptr()) }
        };
        os_ok(result)
    }

    #[cfg(not(unix))]
    fn publish(&self, temp: &str, name: &str, exclusive: bool) -> std::io::Result<()> {
        let temp = self.path.join(temp);
        let path = self.path.join(name);
        if exclusive {
            fs::hard_link(temp, path)
        } else {
            fs::rename(temp, path)
        }
    }

    fn clean_temp(&self, temp: &str) {
        #[cfg(unix)]
        if let Ok(temp) = unix_name(temp.as_ref()) {
            use std::os::fd::AsRawFd;
            unsafe { libc::unlinkat(self.handle.as_raw_fd(), temp.as_ptr(), 0) };
        }
        #[cfg(not(unix))]
        let _ = fs::remove_file(self.path.join(temp));
    }
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

#[cfg(unix)]
fn macos_system_root(path: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        for (alias, target) in [("/var", "/private/var"), ("/tmp", "/private/tmp")] {
            if let Ok(rest) = path.strip_prefix(alias) {
                return Path::new(target).join(rest);
            }
        }
    }
    path.to_path_buf()
}

#[cfg(unix)]
fn unix_name(name: &std::ffi::OsStr) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(name.as_bytes()).map_err(Into::into)
}

#[cfg(unix)]
fn os_ok(status: i32) -> std::io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}
