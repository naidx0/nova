//! The paper recovery key (spaces model gap G5, slice 6a): an offline member of a person's device circle, of its own
//! kind, made when the circle is founded and shown once as a grouped code to write down or print (Keybase paper keys,
//! Apple's Recovery Key). The key is derived from the code alone, so nothing of it stays on a computer: the circle keeps
//! only its public key. It may sign only the add of a new computer (circle.rs), for a person who lost every computer.
use crate::id::{Identity, KeyId};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// Crockford's base32: no I, L, O or U, so a code copied by hand reads back.
const ABC: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 160 random bits as 32 characters, then 4 check characters (20 bits); shown in groups of 4.
const BODY: usize = 32;
const CHECK: usize = 4;

/// A paper recovery key, in memory only while it is used: no `Serialize`, and `Debug` prints only its public key.
#[derive(Debug)]
pub struct RecoveryKey {
    id: Identity,
}

impl RecoveryKey {
    /// A new paper key from the OS random source, and its code to show once (wiped when dropped). Never store or log
    /// the code.
    pub fn create() -> Result<(RecoveryKey, Zeroizing<String>), String> {
        let mut entropy = Zeroizing::new([0u8; 20]);
        getrandom::fill(&mut *entropy).map_err(|e| format!("no OS randomness: {e}"))?;
        Ok(RecoveryKey::from_entropy(&entropy))
    }

    pub(crate) fn from_entropy(entropy: &[u8; 20]) -> (RecoveryKey, Zeroizing<String>) {
        let body = Zeroizing::new(base32(entropy));
        let all = Zeroizing::new([body.as_str(), &check(&body)].concat());
        let groups: Vec<&str> = all
            .as_bytes()
            .chunks(4)
            .filter_map(|g| std::str::from_utf8(g).ok())
            .collect();
        (RecoveryKey::derive(&body), Zeroizing::new(groups.join("-")))
    }

    /// The paper key a typed code names: case, spaces and dashes do not matter, O reads as 0 and I or L as 1. None when
    /// the check characters do not match (a character copied wrong).
    pub fn from_code(code: &str) -> Option<RecoveryKey> {
        // Sized up front so no copy of the code is left behind by a reallocation; wiped when dropped.
        let mut s = Zeroizing::new(String::with_capacity(code.len()));
        s.extend(
            code.chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .map(|c| match c.to_ascii_uppercase() {
                    'O' => '0',
                    'I' | 'L' => '1',
                    c => c,
                }),
        );
        if s.len() != BODY + CHECK || !s.bytes().all(|b| ABC.contains(&b)) {
            return None;
        }
        let (body, sum) = s.split_at(BODY);
        (*check(body) == sum).then(|| RecoveryKey::derive(body))
    }

    fn derive(body: &str) -> RecoveryKey {
        let mut seed: [u8; 32] = Sha256::new()
            .chain_update(b"seq-peer/v1/recovery-key\n")
            .chain_update(body)
            .finalize()
            .into();
        let id = Identity::from_seed(&seed);
        seed.zeroize();
        RecoveryKey { id }
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }

    /// Signing stays in this crate: the circle lets this key sign only the add of a computer.
    pub(crate) fn identity(&self) -> &Identity {
        &self.id
    }
}

fn base32(bytes: &[u8]) -> String {
    let (mut acc, mut n) = (0u32, 0);
    let mut out = String::with_capacity(bytes.len() * 8 / 5);
    for &b in bytes {
        acc = ((acc << 8) | u32::from(b)) & 0xfff;
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(char::from(ABC[(acc >> n) as usize & 31]));
        }
    }
    acc.zeroize();
    out
}

fn check(body: &str) -> Zeroizing<String> {
    let mut h = Sha256::new()
        .chain_update(b"seq-peer/v1/recovery-check\n")
        .chain_update(body)
        .finalize();
    let mut sum = Zeroizing::new(base32(&h[..5]));
    h.as_mut_slice().zeroize();
    sum.truncate(CHECK);
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_reads_back_to_its_key_however_it_is_typed_and_a_cut_code_is_refused() {
        // Fixed throwaway entropy, never a real key.
        let (k, code) = RecoveryKey::from_entropy(&[7; 20]);
        assert_eq!(code.len(), 9 * 4 + 8);
        assert!(code
            .split('-')
            .all(|g| g.len() == 4 && g.bytes().all(|b| ABC.contains(&b))));
        let typed = code
            .to_lowercase()
            .replace('-', " ")
            .replace('0', "o")
            .replace('1', "l");
        assert_eq!(
            RecoveryKey::from_code(&typed).map(|r| r.key()),
            Some(k.key())
        );
        assert_eq!(
            RecoveryKey::from_code(&code[..code.len() - 1]).map(|r| r.key()),
            None
        );
        let (other, other_code) = RecoveryKey::from_entropy(&[8; 20]);
        assert!(other.key() != k.key() && other_code != code);
        let (x, y) = (
            RecoveryKey::create().unwrap().0,
            RecoveryKey::create().unwrap().0,
        );
        assert!(x.key() != y.key());
    }
}
