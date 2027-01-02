//! Passwords that the person gives to another computer of theirs. The window there makes a key for this one request and
//! keeps the half that opens, in memory only. The window here seals what was picked with the other half: sites, names and
//! passwords in one piece. The cryptography is that of `nova_keys`, as for everything that Nova keeps.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use nova_keys::{Key, Lock};
use nova_model::origin_of;
use nova_model::passwords::{Sealed, Wish};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::others::Login;
use crate::signs::{Logins, Secret};

const NOT_MINE: &str = "This response wasn't for this window, so nothing was saved. Try again.";
const NOT_ASKED: &str = "Nova didn't understand the request. Update Nova on that computer.";
const NOT_SEALED: &str = "Couldn't encrypt them, so nothing was sent.";

/// What a window waits for. It opens one answer and is gone with it, or with the window.
pub struct Asking {
    wish: Wish,
    key: Key,
}

/// What is sealed for one request opens for no other.
fn of(id: Uuid) -> String {
    format!("nova.passwords.v1 {id}")
}

/// The number of one saved password for the computer with this public id, see `Marks`.
pub fn mark(of: &str, origin: &str, name: &str) -> u64 {
    // None of the three has a line break in it, so no two of them make the same words.
    number(&format!("nova.passwords.mark.v1\n{of}\n{origin}\n{name}"))
}

/// The same for who wants one password and no other: for this name there, or for whoever signs in there. None: nobody here
/// knows the name. An older Nova knows no password with such a number and gives none.
pub fn mark_of_one(of: &str, origin: &str, name: Option<&str>) -> u64 {
    let name = name.map(|it| format!("\n{it}")).unwrap_or_default();
    number(&format!("nova.passwords.one.v1\n{of}\n{origin}{name}"))
}

fn number(words: &str) -> u64 {
    Sha256::digest(words).iter().take(8).fold(0, |sum, byte| sum << 8 | u64::from(*byte))
}

impl Asking {
    /// None: the system has no random numbers, and then nothing is asked.
    pub fn new() -> Option<Self> {
        let key = Key::once()?;
        let wish = Wish { id: Uuid::now_v7(), lock: BASE64.encode(key.lock().bytes()), only: vec![] };
        Some(Self { wish, key })
    }

    pub fn wish(&self) -> &Wish {
        &self.wish
    }

    /// All of it or nothing.
    pub fn opens(self, sealed: &Sealed) -> Result<Vec<Login>, String> {
        let bytes = BASE64.decode(&sealed.0).ok().and_then(|it| self.key.open(&it, &of(self.wish.id)));
        let bytes = bytes.ok_or(NOT_MINE)?;
        let all: Vec<(String, String, String)> = serde_json::from_slice(&bytes).map_err(|_| NOT_MINE)?;
        let all: Vec<_> =
            all.into_iter().map(|(origin, name, words)| Login { origin, name, secret: Secret::new(words) }).collect();
        // It becomes the name of an entry, so it is one that Nova would have given itself.
        if all.iter().any(|it| !is_origin(&it.origin)) { Err(NOT_MINE.into()) } else { Ok(all) }
    }
}

fn is_origin(it: &str) -> bool {
    origin_of(it).as_deref() == Some(it)
}

impl Logins {
    /// These, by their site and name, for who asked, and how many of them are gone or did not open here, and stay.
    pub fn gives(&self, wish: &Wish, picked: &[(String, String)]) -> Result<(Sealed, usize), String> {
        let lock = BASE64.decode(&wish.lock).ok().and_then(|it| Lock::read(&it)).ok_or(NOT_ASKED)?;
        let all: Vec<_> = picked
            .iter()
            .filter(|(origin, _)| is_origin(origin))
            .filter_map(|(origin, name)| Some((origin, name, self.own(origin, name).ok()??)))
            .collect();
        if all.is_empty() {
            return Err("None of them could be unlocked, so nothing was sent.".into());
        }
        let words: Vec<_> = all.iter().map(|(origin, name, secret)| (origin, name, secret.words())).collect();
        let words = Zeroizing::new(serde_json::to_vec(&words).map_err(|_| NOT_SEALED)?);
        let sealed = lock.seal(&words, &of(wish.id)).ok_or(NOT_SEALED)?;
        Ok((Sealed(BASE64.encode(sealed)), picked.len() - all.len()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);

    impl nova_keys::Keys for Memory {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            Ok(self.0.lock().unwrap().get(of).cloned().map(Zeroizing::new))
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(of.into(), bytes.into());
            Ok(())
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(of);
            Ok(())
        }
    }

    const ALL: [(&str, &str, &str); 3] = [
        ("https://bread.example", "ada", "made-up-1"),
        ("https://bread.example", "bob", "made-up-2"),
        ("https://bank.example", "ada", "made-up-3"),
    ];

    fn one(origin: &str, name: &str, words: &str) -> Login {
        Login { origin: origin.into(), name: name.into(), secret: Secret::new(words.into()) }
    }

    fn with_all() -> Logins {
        let all = Logins::new(Arc::new(Memory::default()));
        all.keep_all(ALL.iter().map(|(origin, name, words)| one(origin, name, words)).collect(), false).unwrap();
        all
    }

    fn picked(which: &[usize]) -> Vec<(String, String)> {
        which.iter().map(|n| (ALL[*n].0.to_owned(), ALL[*n].1.to_owned())).collect()
    }

    fn plain(all: &[Login]) -> Vec<(&str, &str, &str)> {
        all.iter().map(|it| (&*it.origin, &*it.name, it.secret.words())).collect()
    }

    #[test]
    fn only_what_was_picked_goes_and_nothing_of_it_can_be_read_on_the_way() {
        let asks = Asking::new().unwrap();
        let (sealed, missed) = with_all().gives(asks.wish(), &picked(&[0, 1])).unwrap();
        assert_eq!(missed, 0);
        let bytes = BASE64.decode(&sealed.0).unwrap();
        for word in ["bread", "example", "ada", "bob", "made-up", "bank"] {
            assert!(!bytes.windows(word.len()).any(|it| it == word.as_bytes()) && !sealed.0.contains(word), "{word}");
        }
        assert_eq!(plain(&asks.opens(&sealed).unwrap()), ALL[..2]);
    }

    /// The key is made for one request: with the next one the same piece is only noise, and so is one that was changed.
    #[test]
    fn it_opens_for_the_request_that_it_was_sealed_for_and_for_no_other() {
        let all = with_all();
        let (one, other) = (Asking::new().unwrap(), Asking::new().unwrap());
        assert_ne!(one.wish(), other.wish());
        let (sealed, _) = all.gives(one.wish(), &picked(&[0])).unwrap();
        assert!(other.opens(&sealed).is_err());
        // The same key under another number.
        let (wish, asks) = (one.wish().clone(), one);
        let (sealed, _) = all.gives(&Wish { id: Uuid::now_v7(), ..wish }, &picked(&[0])).unwrap();
        assert!(asks.opens(&sealed).is_err());
        for broken in ["", "AAAA", "not base64!"] {
            assert!(Asking::new().unwrap().opens(&Sealed(broken.into())).is_err());
        }
    }

    /// They are kept, and the other computer makes them too, perhaps with another Nova: this number is for ever.
    #[test]
    fn a_mark_is_the_same_everywhere_and_another_one_for_each_place_name_and_computer() {
        let it = mark("the first", "https://bread.example", "ada");
        assert_eq!(it, 0x7372889431f8851b);
        let others = [
            mark("the second", "https://bread.example", "ada"),
            mark("the first", "https://bread.example", "bob"),
            mark("the first", "http://bread.example", "ada"),
        ];
        assert!(!others.contains(&it), "{others:?}");
    }

    #[test]
    fn the_number_for_one_password_is_none_of_the_others() {
        let all = [
            mark_of_one("the first", "https://bread.example", None),
            mark_of_one("the first", "https://bread.example", Some("")),
            mark_of_one("the first", "https://bread.example", Some("ada")),
            mark_of_one("the second", "https://bread.example", Some("ada")),
            mark("the first", "https://bread.example", "ada"),
            mark("the first", "https://bread.example", ""),
        ];
        assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), all.len(), "{all:?}");
    }

    #[test]
    fn a_request_that_everybody_could_open_gets_nothing() {
        for lock in [String::new(), "AAAA".into(), BASE64.encode([0; 32])] {
            assert!(with_all().gives(&Wish { id: Uuid::now_v7(), lock, only: vec![] }, &picked(&[0])).is_err());
        }
    }

    #[test]
    fn what_does_not_open_here_stays_and_is_counted() {
        let asks = Asking::new().unwrap();
        let mut some = picked(&[2]);
        some.push(("https://nobody.example".into(), "ada".into()));
        let (sealed, missed) = with_all().gives(asks.wish(), &some).unwrap();
        assert_eq!((missed, plain(&asks.opens(&sealed).unwrap())), (1, ALL[2..].to_vec()));
        assert!(with_all().gives(Asking::new().unwrap().wish(), &some[1..]).is_err(), "an empty piece says nothing");
        // Sealed here by a Hello that nobody asked yet: it stays shut, and goes nowhere either.
        let keys = Arc::new(Memory::default());
        let shut = Logins::new(keys.clone());
        shut.opens(b"what Hello signed", &[]).unwrap();
        shut.keep_all(vec![one("https://bread.example", "ada", "made-up-1")], false).unwrap();
        assert!(Logins::new(keys).gives(Asking::new().unwrap().wish(), &picked(&[0])).is_err());
        assert!(shut.gives(Asking::new().unwrap().wish(), &picked(&[0])).is_ok());
    }

    /// It had its tick, and is gone before the yes. One of the same name from before the site had a lock is another one.
    #[test]
    fn what_is_gone_meanwhile_gets_no_other_in_its_place() {
        let all = with_all();
        let (now, before) = ("https://late.example", "http://late.example");
        all.keep(before, "ada", Secret::new("made-up-old".into())).unwrap();
        let some = [picked(&[0]), vec![(now.to_owned(), "ada".to_owned())]].concat();
        let asks = Asking::new().unwrap();
        let (sealed, missed) = all.gives(asks.wish(), &some).unwrap();
        assert_eq!((missed, plain(&asks.opens(&sealed).unwrap())), (1, ALL[..1].to_vec()));
        // That one goes where it was ticked itself, and comes there as what it is.
        let asks = Asking::new().unwrap();
        let (sealed, _) = all.gives(asks.wish(), &[(before.into(), "ada".into())]).unwrap();
        assert_eq!(plain(&asks.opens(&sealed).unwrap()), [(before, "ada", "made-up-old")]);
    }

    /// Whoever seals can write anything into it. What is no site becomes no entry.
    #[test]
    fn what_is_no_site_brings_nothing_at_all() {
        for origin in ["lock", "https://bread.example/path", "file://bread", "HTTPS://bread.example", ""] {
            let asks = Asking::new().unwrap();
            let lock = Lock::read(&BASE64.decode(&asks.wish().lock).unwrap()).unwrap();
            let words = serde_json::to_vec(&[ALL[0], (origin, "ada", "made-up")]).unwrap();
            let sealed = Sealed(BASE64.encode(lock.seal(&words, &of(asks.wish().id)).unwrap()));
            assert!(asks.opens(&sealed).is_err(), "{origin}");
        }
    }

    /// Nothing that is here already is written over.
    #[test]
    fn what_came_leaves_what_is_here_as_it_is() {
        let here = Logins::new(Arc::new(Memory::default()));
        here.keep("https://bread.example", "ada", Secret::new("my-own".into())).unwrap();
        let asks = Asking::new().unwrap();
        let (sealed, _) = with_all().gives(asks.wish(), &picked(&[0, 1, 2])).unwrap();
        let new = here.keep_all(asks.opens(&sealed).unwrap(), false).unwrap().new;
        assert_eq!(new.len(), 2);
        assert_eq!(here.secret("https://bread.example", "ada").unwrap().unwrap().words(), "my-own");
    }
}
