//! What opens the passwords that are kept. They are sealed for one key that Nova makes once, and that key lies wrapped
//! beside them, once for each thing that opens it: Windows Hello or Touch ID, and a recovery code that only its person has.
//! So a Hello that is set up anew takes nothing away.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use nova_keys::{Key, Lock, by_chance, unwraps, wraps};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::signs::Secret;

/// Beside the sites lies the key that they are sealed for. No site has such a name. One that nothing here opens any more is
/// put behind it, as `vault 2` and so on: somebody may find what opens it.
pub const VAULT: &str = "vault";

pub fn at(n: usize) -> String {
    if n == 0 { VAULT.into() } else { format!("{VAULT} {}", n + 1) }
}

/// What can open it. Another one that a later Nova adds stays as it is.
pub const BY_HELLO: &str = "hello";
pub const BY_CODE: &str = "code";
/// So many codes that were shown and not saved still open it.
const SHOWN: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Opener {
    by: String,
    sealed: String,
    /// Of Hello: the half of what it signs that says nothing of it. So one that is set up anew is told from a change that
    /// somebody else made here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    of: String,
    /// Of a code: the person has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    saved: bool,
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// As it is written down.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vault {
    lock: String,
    by: Vec<Opener>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

impl Vault {
    pub fn new(own: &Own) -> Self {
        Self { lock: own.named(), by: vec![], more: Map::new() }
    }

    pub fn read(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        serde_json::to_vec(self).ok()
    }

    /// The half that seals.
    pub fn lock(&self) -> Option<Lock> {
        Lock::read(&BASE64.decode(&self.lock).ok()?)
    }

    /// It opens with this. What seals may be another one all the same: then somebody else put theirs there.
    pub fn opens(&self, by: &str, with: &[u8]) -> Option<Own> {
        self.by.iter().filter(|it| it.by == by).find_map(|it| {
            let sealed = BASE64.decode(&it.sealed).ok()?;
            Own::of(&unwraps(with, &sealed, by)?)
        })
    }

    pub fn is_of(&self, own: &Own) -> bool {
        self.lock == own.named()
    }

    /// Hello signed the same before, and yet it did not open.
    pub fn is_changed(&self, hello: &Key) -> bool {
        let of = BASE64.encode(hello.lock().bytes());
        self.by.iter().any(|it| it.by == BY_HELLO && it.of == of)
    }

    /// From now on this Hello opens it, in the place of the last one.
    pub fn takes_hello(&mut self, own: &Own, signed: &[u8]) -> Option<()> {
        let sealed = BASE64.encode(wraps(signed, &own.seed[..], BY_HELLO)?);
        let of = BASE64.encode(Key::of(signed).lock().bytes());
        self.lock = own.named();
        self.by.retain(|it| it.by != BY_HELLO);
        self.by.push(Opener { by: BY_HELLO.into(), sealed, of, saved: false, more: Map::new() });
        Some(())
    }

    /// From now on this code opens it too. Those that are saved stay, and of those that were only shown the last ones: more of
    /// them than windows can stand there at once.
    pub fn takes_code(&mut self, own: &Own, with: &[u8], saved: bool) -> Option<()> {
        let sealed = BASE64.encode(wraps(with, &own.seed[..], BY_CODE)?);
        let shown = |it: &Opener| it.by == BY_CODE && !it.saved;
        while self.by.iter().filter(|it| shown(it)).count() >= SHOWN
            && let Some(first) = self.by.iter().position(shown)
        {
            self.by.remove(first);
        }
        self.by.push(Opener { by: BY_CODE.into(), sealed, of: String::new(), saved, more: Map::new() });
        Some(())
    }

    /// Whether there is a code, and whether the person has one.
    pub fn code(&self) -> Option<bool> {
        let mut codes = self.by.iter().filter(|it| it.by == BY_CODE).peekable();
        codes.peek()?;
        Some(codes.any(|it| it.saved))
    }

    /// The person has this one. Those from before it go: it is the newest that somebody saved. `false`: it does not open this.
    pub fn code_is_saved(&mut self, with: &[u8]) -> bool {
        let opens = |it: &Opener| {
            let sealed = BASE64.decode(&it.sealed).ok().filter(|_| it.by == BY_CODE);
            sealed.is_some_and(|sealed| unwraps(with, &sealed, BY_CODE).is_some())
        };
        let Some(at) = self.by.iter().position(opens) else { return false };
        let mut n = 0..;
        self.by.retain(|it| n.next().is_some_and(|n| it.by != BY_CODE || n == at || n > at && !it.saved));
        self.by.iter_mut().filter(|it| opens(it)).for_each(|it| it.saved = true);
        true
    }
}

/// The key of a vault. It lies in one place, as `Key` does, and is overwritten there when it goes.
pub struct Own {
    seed: Box<Zeroizing<[u8; 32]>>,
    key: Key,
}

impl Own {
    pub fn new() -> Option<Self> {
        let mut seed = Box::new(Zeroizing::new([0; 32]));
        by_chance(&mut seed[..])?;
        let key = Key::of(&seed[..]);
        Some(Self { seed, key })
    }

    fn of(words: &[u8]) -> Option<Self> {
        let mut seed = Box::new(Zeroizing::new([0; 32]));
        seed.copy_from_slice(words.get(..32).filter(|_| words.len() == 32)?);
        let key = Key::of(&seed[..]);
        Some(Self { seed, key })
    }

    /// The same one, for who holds it from now on.
    pub fn again(&self) -> Self {
        Self { seed: self.seed.clone(), key: Key::of(&self.seed[..]) }
    }

    pub fn lock(&self) -> Lock {
        self.key.lock()
    }

    fn named(&self) -> String {
        BASE64.encode(self.key.lock().bytes())
    }
}

/// What is open: the vault, and what opens those that were sealed before there was one, or for another.
pub struct Ring {
    pub own: Own,
    pub more: Vec<Key>,
}

impl Ring {
    /// As it is to be.
    pub fn open(&self, sealed: &[u8], of: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.own.key.open(sealed, of)
    }

    /// Sealed for another key that is open too.
    pub fn open_older(&self, sealed: &[u8], of: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.more.iter().find_map(|key| key.open(sealed, of))
    }

    /// The same one, and one more that it opens.
    pub fn with(self, older: impl IntoIterator<Item = Own>) -> Self {
        let more = self.more.into_iter().chain(older.into_iter().map(|it| it.key)).collect();
        Self { own: self.own, more }
    }
}

// The recovery code.

/// Without those that look alike. So many that a number below it has an inverse, and with that one wrong sign, or two that
/// changed places, are always seen.
const SIGNS: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const LONG: usize = 25;

/// 24 signs by chance, which is more than anybody can try, and one that is right only with the others.
pub fn new_code() -> Option<Secret> {
    let mut all = Zeroizing::new([0_u8; LONG]);
    for sign in &mut all[..LONG - 1] {
        *sign = loop {
            let mut one = [0];
            by_chance(&mut one)?;
            // Those above would make some signs more likely than others.
            if one[0] < 248 {
                break one[0] % 31;
            }
        };
    }
    // The last one counts 25 times. 25 times 5 is 1 more than 4 times 31.
    all[LONG - 1] = ((31 - sum(&all[..LONG - 1])) * 5 % 31) as u8;
    let mut code = String::with_capacity(LONG + 4);
    for (n, sign) in all.iter().enumerate() {
        if n > 0 && n % 5 == 0 {
            code.push('-');
        }
        code.push(SIGNS[*sign as usize].into());
    }
    Some(Secret::new(code))
}

fn sum(all: &[u8]) -> usize {
    all.iter().zip(1..).map(|(it, n)| usize::from(*it) * n).sum::<usize>() % 31
}

/// As it was typed or pasted, in small letters or large ones and with what stands between them. None: it has a typo.
pub fn reads_code(words: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut all = Zeroizing::new(Vec::with_capacity(LONG));
    for it in words.chars().filter(|it| !it.is_whitespace() && *it != '-') {
        if all.len() == LONG {
            return None;
        }
        let it = u8::try_from(it.to_ascii_uppercase()).ok()?;
        all.push(SIGNS.iter().position(|sign| *sign == it)? as u8);
    }
    (all.len() == LONG && sum(&all) == 0).then_some(all)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_code_says_at_once_that_it_has_a_typo() {
        for _ in 0..40 {
            let code = new_code().unwrap();
            let words = code.words();
            assert_eq!(words.len(), 29, "five groups of five");
            assert!(words.split('-').all(|it| it.len() == 5 && it.bytes().all(|it| SIGNS.contains(&it))));
            let same = reads_code(words).unwrap();
            for other in [words.to_lowercase(), words.replace('-', " "), words.replace('-', ""), format!(" {words}\n")]
            {
                assert_eq!(reads_code(&other).as_ref(), Some(&same), "it is read as it is typed");
            }
            let signs: Vec<char> = words.replace('-', "").chars().collect();
            for n in 0..LONG {
                for other in SIGNS.iter().map(|it| char::from(*it)).filter(|it| *it != signs[n]) {
                    let mut wrong = signs.clone();
                    wrong[n] = other;
                    assert!(reads_code(&wrong.iter().collect::<String>()).is_none(), "sign {n} is another");
                }
                for m in (0..n).filter(|m| signs[*m] != signs[n]) {
                    let mut wrong = signs.clone();
                    wrong.swap(n, m);
                    assert!(reads_code(&wrong.iter().collect::<String>()).is_none(), "{n} and {m} changed places");
                }
            }
            assert!(reads_code(&words[1..]).is_none() && reads_code(&format!("{words}A")).is_none());
        }
        assert!(reads_code("").is_none() && reads_code("AAAA0-AAAAA-AAAAA-AAAAA-AAAAA").is_none());
        assert_ne!(new_code(), new_code());
    }

    #[test]
    fn what_a_later_nova_adds_to_it_stays() {
        let own = Own::new().unwrap();
        let mut it = Vault::new(&own);
        it.takes_hello(&own, b"signed").unwrap();
        let mut value: Value = serde_json::from_slice(&it.bytes().unwrap()).unwrap();
        value["since"] = 7.into();
        value["by"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "by": "computer", "sealed": "AAAA", "which": "b" }));
        let mut it = Vault::read(&serde_json::to_vec(&value).unwrap()).unwrap();
        it.takes_code(&own, b"a code", true).unwrap();
        it.takes_hello(&own, b"signed anew").unwrap();
        let now: Value = serde_json::from_slice(&it.bytes().unwrap()).unwrap();
        assert_eq!((&now["since"], &now["by"][0]["which"]), (&7.into(), &"b".into()));
        assert!(it.opens(BY_HELLO, b"signed").is_none() && it.opens(BY_CODE, b"signed anew").is_none());
        assert!(
            [(BY_HELLO, &b"signed anew"[..]), (BY_CODE, b"a code")]
                .iter()
                .all(|(by, with)| { it.opens(by, with).is_some_and(|opened| it.is_of(&opened)) })
        );
    }
}
