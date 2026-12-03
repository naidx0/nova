//! The test-only secret store of a throwaway debug profile (`SEQUENCE_DEBUG_PROFILE`: scripts/drive.mjs, `verify real`,
//! the app's debug hook). One plain file per item in `<profile>/test-only-vault`, named after the item's Windows target
//! (`Sequence connector/c-github/GITHUB_TOKEN` is `Sequence%20connector%2Fc-github%2FGITHUB_TOKEN.secret`), so a run
//! in a profile never reads, writes or deletes the person's real credentials, and removing the profile removes its
//! secrets. Not encrypted: a test profile holds test values only. Owner-only where the system allows it (0700 folder,
//! 0600 files on Unix; on Windows the profile sits in the person's own temp folder, whose ACL already admits only them,
//! the system and administrators). Picked only by the switch (`crate::backend_for`); never for a normal run.
//!
//! Only files this module names are opened: the folder is never listed, and a name is percent-encoded, so no item
//! reaches outside the folder.
use super::{Name, Store, VaultError, MAX_SECRET};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The folder inside the profile.
pub const DIR: &str = "test-only-vault";
/// Written beside the items, so a person who finds the folder knows what it is.
pub const README: &str = "README-TEST-ONLY.txt";
const README_TEXT: &str =
    "Test-only secret store of a throwaway Sequence debug profile (SEQUENCE_DEBUG_PROFILE).\n\
     Each .secret file is one item, in plain text. Never keep a real secret here:\n\
     a normal run uses the OS credential store.\n";

/// A debug profile's file store, in `dir` (`<profile>/test-only-vault`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStore {
    dir: PathBuf,
}

impl ProfileStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        ProfileStore { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file of the item `n`: every byte but letters, digits, `-` and `_` is written `%XX`, so two names never share
    /// a file and no name leaves the folder.
    pub fn file(&self, n: &Name) -> PathBuf {
        let mut s = String::with_capacity(n.target.len() + 16);
        for b in n.target.bytes() {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                s.push(b as char);
            } else {
                s.push_str(&format!("%{b:02X}"));
            }
        }
        self.dir.join(format!("{s}.secret"))
    }

    fn failed(&self, what: &str, e: std::io::Error) -> VaultError {
        VaultError::Failed(format!(
            "the test-only store in {} could not {what}: {e}",
            self.dir.display()
        ))
    }

    fn make_dir(&self) -> std::io::Result<()> {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&self.dir)?;
        let readme = self.dir.join(README);
        if !readme.exists() {
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            o.open(readme)?.write_all(README_TEXT.as_bytes())?;
        }
        Ok(())
    }

    fn write(&self, n: &Name, secret: &[u8]) -> std::io::Result<()> {
        self.make_dir()?;
        let f = self.file(n);
        // Written beside it, then moved over it: a reader in another process (seqd) never sees half an item. The name is
        // this process's and this write's, so two threads writing one item never share (or cut) a temporary file.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = f.with_extension(format!("tmp{}-{seq}", std::process::id()));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut file = o.open(&tmp)?;
        file.write_all(secret)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &f).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

impl Store for ProfileStore {
    fn get(&self, n: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        let file = match std::fs::File::open(self.file(n)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(self.failed("read an item", e)),
        };
        let mut v = Vec::new();
        file.take(MAX_SECRET as u64 + 1)
            .read_to_end(&mut v)
            .map_err(|e| self.failed("read an item", e))?;
        if v.len() > MAX_SECRET {
            return Err(VaultError::Failed(format!(
                "a test-only item in {} is over {MAX_SECRET} bytes",
                self.dir.display()
            )));
        }
        Ok(Some(v))
    }

    fn put(&self, n: &Name, secret: &[u8]) -> Result<(), VaultError> {
        if secret.len() > MAX_SECRET {
            return Err(VaultError::Failed(format!(
                "a secret is at most {MAX_SECRET} bytes"
            )));
        }
        self.write(n, secret)
            .map_err(|e| self.failed("keep an item", e))
    }

    fn delete(&self, n: &Name) -> Result<(), VaultError> {
        match std::fs::remove_file(self.file(n)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(self.failed("remove an item", e)),
        }
    }
}
