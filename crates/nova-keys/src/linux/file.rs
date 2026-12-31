//! One file for each name, which only this user can read. Any program of this user can read it, as with the store of Windows.

use std::collections::BTreeMap;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use zeroize::{Zeroize, Zeroizing};

use crate::{Keys, NO_ANSWER, NO_ROOM};

pub struct Kept(pub PathBuf);

/// Each entry in base64.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct All(BTreeMap<String, String>);

impl Drop for All {
    fn drop(&mut self) {
        self.0.values_mut().for_each(Zeroize::zeroize);
    }
}

impl Kept {
    /// Nobody else writes until this one is dropped.
    pub fn alone(&self) -> Option<File> {
        let folder = self.0.parent()?;
        DirBuilder::new().recursive(true).mode(0o700).create(folder).ok()?;
        let folder = File::open(folder).ok()?;
        folder.lock().ok()?;
        Some(folder)
    }

    fn all(&self) -> Result<All, String> {
        let mut file = match File::open(&self.0) {
            Err(why) if why.kind() == ErrorKind::NotFound => return Ok(All::default()),
            file => file.map_err(|_| NO_ANSWER)?,
        };
        if file.metadata().map_err(|_| NO_ANSWER)?.mode() & 0o077 != 0 {
            let at = self.0.display();
            return Err(format!(
                "Others on this computer can read the keys of Nova, so it does not use them. To close them: chmod 600 {at}"
            ));
        }
        let mut bytes = Zeroizing::new(vec![]);
        file.read_to_end(&mut bytes).map_err(|_| NO_ANSWER)?;
        serde_json::from_slice(&bytes).map_err(|_| {
            format!(
                "The file with the keys of Nova is damaged: {}\nPut it back from a copy. Or take it away: then Nova has new \
                 keys, and your computers have to be connected again.",
                self.0.display()
            )
        })
    }

    /// Whether it is used. If not, why, and what a person can do.
    pub fn is_good(&self) -> Result<(), String> {
        self.all().map(drop)
    }

    fn put(&self, all: &All) -> Option<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(all).ok()?);
        // Whole or not at all, whatever happens to Nova meanwhile.
        let new = self.0.with_extension("new");
        _ = std::fs::remove_file(&new);
        let mut file = OpenOptions::new().create_new(true).write(true).mode(0o600).open(&new).ok()?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).ok()?;
        std::fs::rename(new, &self.0).ok()?;
        // The name as well, for a machine that loses its power now.
        File::open(self.0.parent()?).and_then(|folder| folder.sync_all()).ok()
    }

    /// From now on it is there, and what is in it stays.
    pub fn begins(&self) -> Result<(), String> {
        if self.0.exists() { Ok(()) } else { self.put(&All::default()).ok_or_else(|| NO_ROOM.into()) }
    }
}

/// Whoever writes has `alone` before.
impl Keys for Kept {
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let all = self.all()?;
        let bytes = all.0.get(of).map(|it| BASE64.decode(it).map(Zeroizing::new));
        bytes.transpose().map_err(|_| NO_ANSWER.into())
    }

    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.write_all(&[(of.into(), Zeroizing::new(bytes.into()))]).map(drop)
    }

    fn write_all(&self, new: &[(String, Zeroizing<Vec<u8>>)]) -> Result<Vec<usize>, String> {
        let mut all = self.all()?;
        all.0.extend(new.iter().map(|(of, bytes)| (of.clone(), BASE64.encode(bytes))));
        self.put(&all).map(|()| vec![]).ok_or_else(|| NO_ROOM.into())
    }

    fn remove(&self, of: &str) -> Result<(), String> {
        if !self.0.exists() {
            return Ok(());
        }
        let mut all = self.all()?;
        if all.0.remove(of).is_none() { Ok(()) } else { self.put(&all).ok_or_else(|| NO_ANSWER.into()) }
    }
}
