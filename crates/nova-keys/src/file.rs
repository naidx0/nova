//! The store of a Mac: one file for each name, sealed with a key in its chip. That key asks nobody, so any program of the
//! same person can have it open the file, as with the store of Windows. Copied to another Mac it is of no use.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use zeroize::{Zeroize, Zeroizing};

use crate::chip::Chip;
use crate::seal::Key;
use crate::{Keys, NO_ANSWER, NO_ROOM, OLDER, older};

/// What the file is sealed as, since the first one.
const OF: &str = "chip";

/// Everything below one name, in one file that is sealed for this chip.
pub struct SystemKeys {
    name: String,
    file: PathBuf,
    since: Mutex<Since>,
}

/// What it knows since it was used first.
#[derive(Default)]
struct Since {
    /// The key the file is sealed with, and what that is loaded from.
    key: Option<(Vec<u8>, Key)>,
    /// The keychain holds nothing any more that would be ours.
    swept: bool,
}

/// Stands for one that the keychain did not hand over. It is no base64, so no secret looks like it.
const CLOSED: &str = "closed";

/// Each entry in base64.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct All(BTreeMap<String, String>);

impl Drop for All {
    fn drop(&mut self) {
        self.0.values_mut().for_each(Zeroize::zeroize);
    }
}

impl All {
    /// What lay there before is wiped.
    fn takes(&mut self, of: &str, it: Option<String>) -> bool {
        let before = match it {
            Some(it) => self.0.insert(of.into(), it),
            None => self.0.remove(of),
        };
        before.map(|mut it| it.zeroize()).is_some()
    }

    /// Made long enough at once: what grows is copied, and nobody wipes the place where it lay before. Nothing in a secret has
    /// to be written in another way here, for it is base64.
    fn bytes(&self) -> Option<Zeroizing<Vec<u8>>> {
        let most = self.0.iter().map(|(of, it)| of.len() * 6 + it.len() + 6).sum::<usize>() + 2;
        let mut bytes = Zeroizing::new(Vec::with_capacity(most));
        serde_json::to_writer(&mut *bytes, self).ok()?;
        debug_assert!(bytes.len() <= most);
        Some(bytes)
    }
}

impl SystemKeys {
    /// `name`: of ours is what stands between its points, as in `nova.sites.v1`.
    pub fn new(name: &str, folder: &Path) -> Self {
        let file = folder.join(name.split('.').nth(1).unwrap_or(name)).with_extension("sealed");
        Self { name: name.into(), file, since: Mutex::default() }
    }

    fn since(&self) -> MutexGuard<'_, Since> {
        self.since.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn all(&self, since: &mut Since) -> Result<All, String> {
        let bytes = match std::fs::read(&self.file) {
            Err(why) if why.kind() == ErrorKind::NotFound => return self.sweeps(since),
            bytes => bytes.map_err(|_| NO_ANSWER)?,
        };
        // Once can be chance: then the chip only had something else to do.
        for n in 0..3 {
            std::thread::sleep(Duration::from_millis(150) * n);
            if let Some(all) = Self::opens(since, &bytes) {
                return Ok(all);
            }
        }
        // Of another Mac, when this chip does its work for a new one. It is put aside, for that Mac can still open it.
        Chip::makes(false).and_then(|it| Chip::load(&it, None)?.says()).ok_or(NO_ANSWER)?;
        let mut names = (1..).map(|n| if n == 1 { "other".into() } else { format!("other-{n}") });
        let aside = names.find_map(|it| Some(self.file.with_extension(it)).filter(|it| !it.exists()));
        std::fs::rename(&self.file, aside.ok_or(NO_ANSWER)?).map_err(|_| NO_ANSWER)?;
        Ok(All::default())
    }

    /// What an older Nova left in the keychain comes into the file and is gone there. Nobody is asked: what the system
    /// would ask for stays where it is, and whoever wants it hears so.
    fn sweeps(&self, since: &mut Since) -> Result<All, String> {
        let names = if since.swept { vec![] } else { older::names(&self.name).ok_or(NO_ANSWER)? };
        since.swept = true;
        if names.is_empty() {
            return Ok(All::default());
        }
        let took = |of: String| {
            let bytes = older::one(&self.name, &of, false);
            (of, bytes.map_or(CLOSED.into(), |bytes| BASE64.encode(bytes)))
        };
        let all = All(names.into_iter().map(took).collect());
        since.swept = self.put(since, &all).is_some();
        if !since.swept {
            return Err(NO_ANSWER.into());
        }
        all.0.iter().filter(|(_, it)| *it != CLOSED).for_each(|(of, _)| older::forget(&self.name, of));
        Ok(all)
    }

    /// The person wants one that `read` calls `OLDER`: the system may ask them for it, this once. What they do not hand
    /// over is as if it had never been.
    pub fn asks(&self, of: &str) -> Result<(), String> {
        let mut since = self.since();
        let mut all = self.all(&mut since)?;
        if all.0.get(of).is_none_or(|it| it != CLOSED) {
            return Ok(());
        }
        self.settles(&mut since, &mut all, of, older::one(&self.name, of, true))
    }

    fn settles(
        &self,
        since: &mut Since,
        all: &mut All,
        of: &str,
        it: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<(), String> {
        all.takes(of, it.as_ref().map(|it| BASE64.encode(it)));
        self.put(since, all).ok_or(NO_ANSWER)?;
        if it.is_some() {
            older::forget(&self.name, of);
        }
        Ok(())
    }

    pub fn words(&self, of: &str) -> Result<Option<String>, String> {
        let words = self.read(of)?.map(|bytes| String::from_utf8(bytes.to_vec()));
        words.transpose().map_err(|_| NO_ANSWER.into())
    }

    pub fn put_words(&self, of: &str, words: &str) -> Result<(), String> {
        self.write(of, words.as_bytes())
    }

    fn opens(since: &mut Since, bytes: &[u8]) -> Option<All> {
        let (from, sealed): (String, String) = serde_json::from_slice(bytes).ok()?;
        let from = BASE64.decode(from).ok()?;
        if since.key.as_ref().is_none_or(|(known, _)| *known != from) {
            let its = Key::of(&Chip::load(&from, None)?.says()?);
            since.key = Some((from, its));
        }
        let words = since.key.as_ref()?.1.open(&BASE64.decode(sealed).ok()?, OF)?;
        serde_json::from_slice(&words).ok()
    }

    fn put(&self, since: &mut Since, all: &All) -> Option<()> {
        if since.key.is_none() {
            let from = Chip::makes(false)?;
            let its = Key::of(&Chip::load(&from, None)?.says()?);
            since.key = Some((from, its));
        }
        let (from, its) = since.key.as_ref()?;
        let sealed = its.lock().seal(&all.bytes()?, OF)?;
        let bytes = serde_json::to_vec(&(BASE64.encode(from), BASE64.encode(sealed))).ok()?;
        // Whole or not at all, whatever happens to Nova meanwhile.
        let new = self.file.with_extension("new");
        std::fs::create_dir_all(self.file.parent()?).ok()?;
        let mut file =
            std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&new).ok()?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).ok()?;
        std::fs::rename(new, &self.file).ok()
    }
}

impl Keys for SystemKeys {
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let all = self.all(&mut self.since())?;
        if all.0.get(of).is_some_and(|it| it == CLOSED) {
            return Err(OLDER.into());
        }
        let bytes = all.0.get(of).map(|it| BASE64.decode(it).map(Zeroizing::new));
        bytes.transpose().map_err(|_| NO_ANSWER.into())
    }

    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.write_all(&[(of.into(), Zeroizing::new(bytes.into()))]).map(drop)
    }

    fn write_all(&self, new: &[(String, Zeroizing<Vec<u8>>)]) -> Result<Vec<usize>, String> {
        let mut since = self.since();
        let mut all = self.all(&mut since)?;
        for (of, bytes) in new {
            all.takes(of, Some(BASE64.encode(bytes)));
        }
        self.put(&mut since, &all).map(|()| vec![]).ok_or_else(|| NO_ROOM.into())
    }

    fn remove(&self, of: &str) -> Result<(), String> {
        let mut since = self.since();
        let mut all = self.all(&mut since)?;
        if !all.takes(of, None) { Ok(()) } else { self.put(&mut since, &all).ok_or_else(|| NO_ANSWER.into()) }
    }
}

/// With keys that the chip makes for these tests alone, and below a name that no Nova ever used.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const NAME: &str = "nova.test.v1";

    #[test]
    fn the_file_shows_nothing_and_one_of_another_mac_is_put_aside() {
        let data = tempfile::tempdir().unwrap();
        let read = |of: &str| SystemKeys::new(NAME, data.path()).read(of).unwrap().map(|it| it.to_vec());
        assert_eq!(read("https://a.example"), None);
        let keys = SystemKeys::new(NAME, data.path());
        keys.write("https://a.example", b"ada tiger").unwrap();
        keys.write("https://b.example", b"bob").unwrap();
        keys.remove("https://b.example").unwrap();
        keys.remove("https://c.example").unwrap();
        assert_eq!((read("https://a.example"), read("https://b.example")), (Some(b"ada tiger".to_vec()), None));
        let file = data.path().join("test.sealed");
        let text = std::fs::read_to_string(&file).unwrap();
        for words in ["example", "tiger", "ada"] {
            assert!(!text.contains(words) && !text.contains(&BASE64.encode(words)[..words.len()]), "{text}");
        }
        let (_, sealed): (String, String) = serde_json::from_str(&text).unwrap();
        let other = serde_json::to_string(&(BASE64.encode([7; 300]), sealed)).unwrap();
        std::fs::write(&file, &other).unwrap();
        assert_eq!(read("https://a.example"), None);
        assert_eq!(std::fs::read_to_string(data.path().join("test.other")).unwrap(), other);
        keys.write("https://a.example", b"anew").unwrap();
        assert_eq!(read("https://a.example"), Some(b"anew".to_vec()));
        // It happens once more, and the first one is not written over.
        std::fs::write(&file, "nothing").unwrap();
        assert_eq!(read("https://a.example"), None);
        let aside = |it: &str| std::fs::read_to_string(data.path().join(it)).unwrap();
        assert_eq!((aside("test.other"), aside("test.other-2")), (other, "nothing".into()));
    }

    #[test]
    fn one_that_the_keychain_did_not_hand_over_says_so_until_it_is_there_anew() {
        let data = tempfile::tempdir().unwrap();
        let keys = SystemKeys::new(NAME, data.path());
        let closed = |of: &str| {
            let mut since = keys.since();
            let mut all = keys.all(&mut since).unwrap();
            all.0.insert(of.into(), CLOSED.into());
            keys.put(&mut since, &all).unwrap();
        };
        let settles = |of: &str, it: Option<&[u8]>| {
            let mut since = keys.since();
            let mut all = keys.all(&mut since).unwrap();
            keys.settles(&mut since, &mut all, of, it.map(|it| Zeroizing::new(it.to_vec()))).unwrap();
        };
        ["given", "refused", "anew", "gone"].into_iter().for_each(closed);
        let next = SystemKeys::new(NAME, data.path());
        assert_eq!((keys.read("given"), next.words("given")), (Err(OLDER.into()), Err(OLDER.into())));
        settles("given", Some(b"from there"));
        settles("refused", None);
        keys.put_words("anew", "typed again").unwrap();
        keys.remove("gone").unwrap();
        assert_eq!(next.words("given").unwrap().as_deref(), Some("from there"));
        assert_eq!(next.words("anew").unwrap().as_deref(), Some("typed again"));
        assert_eq!((next.read("refused"), next.read("gone")), (Ok(None), Ok(None)));
        keys.asks("given").unwrap();
        assert_eq!(next.words("given").unwrap().as_deref(), Some("from there"), "nobody is asked for what is there");
    }
}
