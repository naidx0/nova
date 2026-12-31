//! The store of Linux: the key store of the desktop where there is one, else a file that only this user can read. Where the
//! first key went the others go too, and nothing moves by itself: a server that starts with nobody signed in has another
//! answer to "is there a key store?" than the same one with somebody at its screen, and new keys would make it a computer
//! that nobody knows.

mod file;
mod service;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::{Keys, NO_ANSWER, NO_ROOM, SHUT};
use file::Kept;
use service::{Not, marks, within};

/// Everything below one name.
pub struct SystemKeys {
    /// There from the moment on in which the keys lie in it.
    file: Kept,
    /// There from the moment on in which the keys lie in the key store: by what they are found in it.
    mark: PathBuf,
    name: String,
    bus: Option<String>,
}

/// Where the keys are, or will be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lies {
    /// `new`: nothing was kept yet, and there is no key store.
    File { at: PathBuf, new: bool },
    /// In the key store, which is open.
    Store,
    /// It is shut, does not answer, or went away with the keys in it. `ours`: there are some in it.
    Shut { ours: bool },
}

/// What became of the keys from before when they go into the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    /// There were none, or they lay in it already.
    Nothing,
    /// They came along, and the key store has them no more.
    Along,
    /// They stay in the key store, which is shut. Only [`SystemKeys::clear`] looks for them there.
    Behind,
}

impl SystemKeys {
    /// `name`: of ours is what stands between its points, as in `nova.sites.v1`.
    pub fn new(name: &str, folder: &Path) -> Self {
        let file = folder.join(name.split('.').nth(1).unwrap_or(name));
        Self {
            mark: file.with_extension("store"),
            file: Kept(file.with_extension("keys")),
            name: name.into(),
            bus: None,
        }
    }

    /// The same on another bus than that of this user.
    pub fn on(self, bus: &str) -> Self {
        Self { bus: Some(bus.into()), ..self }
    }

    /// By what the store knows ours, if any are in it.
    fn id(&self) -> Result<Option<String>, String> {
        match std::fs::read_to_string(&self.mark) {
            Ok(id) if !id.trim().is_empty() => Ok(Some(id.trim().into())),
            Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
            _ => Err(NO_ANSWER.into()),
        }
    }

    /// An error when they lie in the file and that is not used: others can read it, or it is damaged.
    pub fn lies(&self) -> Result<Lies, String> {
        let file = |new| Lies::File { at: self.file.0.clone(), new };
        if self.file.0.exists() {
            self.file.is_good()?;
            return Ok(file(false));
        }
        let ours = self.id()?.is_some();
        Ok(match within(self.bus.as_deref(), |_| Ok(())) {
            Ok(()) => Lies::Store,
            Err(Not::There) if !ours => file(true),
            Err(_) => Lies::Shut { ours },
        })
    }

    /// From now on they lie in the key store, also before the first one does: one that is gone at the next start is no reason
    /// for a file then.
    pub fn in_the_store(&self) -> Result<(), String> {
        let _alone = self.file.alone().ok_or(NO_ROOM)?;
        self.begins().map(drop)
    }

    /// The person wants them in the file, or there is no other place: from now on they lie there. From a key store that is open
    /// they go along.
    pub fn in_a_file(&self) -> Result<Went, String> {
        let _alone = self.file.alone().ok_or(NO_ROOM)?;
        if self.file.0.exists() {
            return self.file.is_good().map(|()| Went::Nothing);
        }
        let Some(id) = self.id()? else { return self.file.begins().map(|()| Went::Nothing) };
        let of = id.clone();
        let all = move |all: &secret_service::blocking::Collection<'_>| {
            let its = |it: &secret_service::blocking::Item<'_>| {
                let name = it.get_attributes()?.remove("of").unwrap_or_default();
                Ok((name, Zeroizing::new(it.get_secret()?)))
            };
            all.search_items(marks(&of, None))?.iter().map(its).collect::<Result<Vec<_>, _>>()
        };
        let all = match within(self.bus.as_deref(), all) {
            Ok(all) => all,
            // It is open and only did not give them. New keys would be a high price for that.
            Err(_) if within(self.bus.as_deref(), |_| Ok(())).is_ok() => return Err(NO_ANSWER.into()),
            Err(_) => return self.file.begins().map(|()| Went::Behind),
        };
        self.file.write_all(&all)?;
        // They are whole in the file now. What does not go from the store just now is found by its mark later.
        if self.leaves(id).is_ok() {
            let _ = std::fs::remove_file(&self.mark);
        }
        Ok(if all.is_empty() { Went::Nothing } else { Went::Along })
    }

    fn leaves(&self, id: String) -> Result<(), Not> {
        let gone = move |all: &secret_service::blocking::Collection<'_>| {
            all.search_items(marks(&id, None))?.iter().try_for_each(|it| it.delete())
        };
        within(self.bus.as_deref(), gone)
    }

    /// All of it goes, for a person who wants it gone.
    pub fn clear(&self) -> Result<(), String> {
        let gone = |it: &PathBuf| match std::fs::remove_file(it) {
            Err(why) if why.kind() != ErrorKind::NotFound => Err(NO_ANSWER.to_owned()),
            _ => Ok(()),
        };
        gone(&self.file.0)?;
        if let Some(id) = self.id()? {
            self.leaves(id).map_err(|_| SHUT)?;
        }
        gone(&self.mark)
    }

    pub fn words(&self, of: &str) -> Result<Option<String>, String> {
        let words = self.read(of)?.map(|bytes| String::from_utf8(bytes.to_vec()));
        words.transpose().map_err(|_| NO_ANSWER.into())
    }

    pub fn put_words(&self, of: &str, words: &str) -> Result<(), String> {
        self.write(of, words.as_bytes())
    }

    /// See the Mac's.
    pub fn asks(&self, _of: &str) -> Result<(), String> {
        Ok(())
    }

    /// The id under which the next one goes into the store. It is written down before the first key is, or a key could lie there
    /// that nobody finds.
    fn begins(&self) -> Result<String, String> {
        if let Some(id) = self.id()? {
            return Ok(id);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| NO_ROOM)?;
        let id = bytes.map(|it| format!("{it:02x}")).concat();
        let write = || {
            let new = self.mark.with_extension("new");
            std::fs::write(&new, &id)?;
            std::fs::File::open(&new)?.sync_all()?;
            std::fs::rename(new, &self.mark)
        };
        write().map_err(|_| NO_ROOM)?;
        Ok(id)
    }
}

impl Keys for SystemKeys {
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        match self.lies()? {
            Lies::File { .. } => return self.file.read(of),
            Lies::Shut { .. } => return Err(SHUT.into()),
            Lies::Store => {}
        }
        let (Some(id), of) = (self.id()?, of.to_owned()) else { return Ok(None) };
        let read = move |all: &secret_service::blocking::Collection<'_>| {
            let found = all.search_items(marks(&id, Some(&of)))?;
            found.first().map(|it| it.get_secret().map(Zeroizing::new)).transpose()
        };
        within(self.bus.as_deref(), read).map_err(|_| SHUT.into())
    }

    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.write_all(&[(of.into(), Zeroizing::new(bytes.into()))]).map(drop)
    }

    fn write_all(&self, new: &[(String, Zeroizing<Vec<u8>>)]) -> Result<Vec<usize>, String> {
        let _alone = self.file.alone().ok_or(NO_ROOM)?;
        match self.lies()? {
            Lies::File { .. } => return self.file.write_all(new),
            Lies::Shut { .. } => return Err(SHUT.into()),
            Lies::Store => {}
        }
        let (id, label, many, new) = (self.begins()?, format!("Nova ({})", self.name), new.len(), new.to_vec());
        let write = move |all: &secret_service::blocking::Collection<'_>| {
            let lost = new.iter().enumerate().filter(|(_, (of, bytes))| {
                all.create_item(&label, marks(&id, Some(of)), bytes, true, "application/octet-stream").is_err()
            });
            Ok(lost.map(|it| it.0).collect::<Vec<_>>())
        };
        let lost = within(self.bus.as_deref(), write).map_err(|_| NO_ROOM)?;
        if many > 0 && lost.len() == many { Err(NO_ROOM.into()) } else { Ok(lost) }
    }

    fn remove(&self, of: &str) -> Result<(), String> {
        if !self.file.0.exists() && !self.mark.exists() {
            return Ok(());
        }
        let _alone = self.file.alone().ok_or(NO_ANSWER)?;
        match self.lies()? {
            Lies::File { .. } => return self.file.remove(of),
            Lies::Shut { .. } => return Err(SHUT.into()),
            Lies::Store => {}
        }
        let (Some(id), of) = (self.id()?, of.to_owned()) else { return Ok(()) };
        let gone = move |all: &secret_service::blocking::Collection<'_>| {
            all.search_items(marks(&id, Some(&of)))?.iter().try_for_each(|it| it.delete())
        };
        within(self.bus.as_deref(), gone).map_err(|_| SHUT.into())
    }
}
