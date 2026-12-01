//! A server's peer key as a file, for `seq-node` on a machine with no OS credential store. Kept apart from
//! [`super::vault`], whose source is scanned to prove the app's key glue never opens a file.
#![cfg(unix)]
use super::vault::valid_label;
use seq_peer::id::KeyVault;

/// A server's peer key in a file only this user can read (`seq-node` on a machine with no credential store, as
/// `sshd` keeps its host keys and `tailscaled` its state): `<dir>/<label>.key`, the 32-byte seed, mode 0600 in a 0700
/// folder. A key file anyone else can read, or that is not 32 bytes, is refused, never used. The app never uses this.
pub struct FileVault(pub std::path::PathBuf);

impl FileVault {
    fn path(&self, label: &str) -> Result<std::path::PathBuf, String> {
        if !valid_label(label) {
            return Err("not a key label".into());
        }
        Ok(self.0.join(format!("{label}.key")))
    }
}

impl KeyVault for FileVault {
    fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String> {
        use std::os::unix::fs::MetadataExt;
        let p = self.path(label)?;
        let m = match std::fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        if !m.is_file() || m.mode() & 0o077 != 0 {
            return Err(format!(
                "{} must be a file only its owner can read (chmod 600)",
                p.display()
            ));
        }
        let b = std::fs::read(&p).map_err(|e| e.to_string())?;
        <[u8; 32]>::try_from(b.as_slice())
            .map(Some)
            .map_err(|_| format!("{} is not a key", p.display()))
    }
    fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let p = self.path(label)?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.0)
            .map_err(|e| e.to_string())?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)
            .map_err(|e| e.to_string())?;
        f.write_all(seed).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_key_file_is_its_owners_alone_or_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let v = FileVault(dir.path().join("keys"));
        assert_eq!(v.load("machine").unwrap(), None);
        v.store("machine", &[7; 32]).unwrap();
        assert_eq!(v.load("machine").unwrap(), Some([7; 32]));
        assert!(
            v.store("machine", &[8; 32]).is_err(),
            "a key is never overwritten"
        );
        let p = dir.path().join("keys/machine.key");
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            v.load("machine").is_err(),
            "a key others can read is refused"
        );
        assert!(v.load("../x").is_err());
    }
}
