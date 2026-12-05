//! Friend codes and invitation codes: the short code one person gives another, by message or by voice.
//!
//! In plain words: Alex makes a code, `7KQM-4XHT-9RWD-2PJE`, and sends it to Bo (or the link
//! `sequence://join/7KQM-4XHT-9RWD-2PJE`, the same invite in another form). Bo's app finds Alex's machine with it,
//! proves it knows the code, and asks to be let in. A **friend code** makes Alex and Bo friends (their machines trust
//! each other for chat invitations); an **invitation code** brings Bo into one chat or team. Either way Alex approves
//! the request once, unless he marked that code auto-accept; nobody adds themselves (`crate::codes`).
//!
//! The format, 16 characters in four groups:
//! - Crockford base32 (`0-9 A-Z` without `I L O U`), so nothing is ambiguous; reading back, `I` and `L` mean `1`,
//!   `O` means `0`, case, spaces and dashes do not matter.
//! - 14 data characters: a version bit (0), the kind (friend or invitation), a 3-bit relay hint (which relay the
//!   code's rendezvous waits on, 0 for none: the LAN or a known address) and a 65-bit secret from the OS random source.
//! - 2 check characters: a Reed-Solomon code over GF(32), so every typo of one or two characters (a wrong character,
//!   two swapped neighbours) is detected for certain, and anything else passes only 1 time in 1,024.
//!
//! Nothing in a code comes from the long-term machine key. Two keys are derived from the secret (HKDF-SHA256): the
//! **rendezvous key**, a throwaway iroh endpoint key only holders of the code can compute (Alex's app waits on it while
//! the code is open), and the **redeem token** the joiner shows over that connection, which Alex's app compares, in
//! constant time, with the hash it kept. Someone who only sees the rendezvous key (a relay, a LAN neighbour) must
//! search 2^65 secrets to find the code, and the code dies after 24 hours, after one use, or after 5 wrong tokens.
use crate::id::{sha256_hex, Identity, KeyId};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

/// Crockford's base32 alphabet: no `I`, `L`, `O` or `U`.
pub const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Characters in a code, without the dashes.
pub const SYMBOLS: usize = 16;
const DATA: usize = 14;
/// Bits of the secret.
pub const SECRET_BITS: u32 = 65;
/// The link form: `sequence://join/<code>`.
pub const LINK_PREFIX: &str = "sequence://join/";
/// The highest relay hint (0 means no hint).
pub const MAX_RELAY_HINT: u8 = 7;
const SALT: &[u8] = b"seq-peer/v1/code";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeKind {
    /// Makes two people friends: their machines trust each other for chat invitations.
    Friend,
    /// Brings one person into one chat or team.
    Invitation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeError {
    /// Not 16 characters (dashes and spaces aside).
    Length,
    /// A character outside the alphabet.
    Character,
    /// A typo: the check characters do not match.
    Checksum,
    /// A code from a newer app.
    Version,
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CodeError::Length => "a code has 16 characters",
            CodeError::Character => "a code has only letters and digits (no I, L, O or U)",
            CodeError::Checksum => "this code has a typo: check it with the person who sent it",
            CodeError::Version => "this code comes from a newer version of the app",
        })
    }
}

/// A decoded code. `Debug` never prints the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    kind: CodeKind,
    relay_hint: u8,
    /// The low 65 bits.
    secret: u128,
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Code({:?}, hint {})", self.kind, self.relay_hint)
    }
}

// GF(32) with the primitive polynomial x^5 + x^2 + 1; alpha = 2.
const fn gf_tables() -> ([u8; 32], [u8; 32]) {
    let mut exp = [0u8; 32];
    let mut log = [0u8; 32];
    let mut x: u8 = 1;
    let mut i = 0;
    while i < 31 {
        exp[i] = x;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x20 != 0 {
            x ^= 0x25;
        }
        i += 1;
    }
    (exp, log)
}
const GF: ([u8; 32], [u8; 32]) = gf_tables();

fn gf_mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    let (exp, log) = (&GF.0, &GF.1);
    exp[(log[a as usize] as usize + log[b as usize] as usize) % 31]
}

/// The generator (x - a)(x - a^2) = x^2 + G1 x + G0.
fn generator() -> (u8, u8) {
    let (a1, a2) = (GF.0[1], GF.0[2]);
    (a1 ^ a2, gf_mul(a1, a2))
}

/// The two check symbols for 14 data symbols (systematic encoding: the remainder of m(x) x^2 by the generator).
fn check_symbols(data: &[u8; DATA]) -> [u8; 2] {
    let (g1, g0) = generator();
    let mut buf = [0u8; SYMBOLS];
    buf[..DATA].copy_from_slice(data);
    for i in 0..DATA {
        let c = buf[i];
        if c != 0 {
            buf[i + 1] ^= gf_mul(c, g1);
            buf[i + 2] ^= gf_mul(c, g0);
        }
    }
    [buf[DATA], buf[DATA + 1]]
}

/// The codeword evaluated at a^1 and a^2: both zero for a code without errors.
fn syndromes(word: &[u8; SYMBOLS]) -> (u8, u8) {
    let eval = |root: u8| word.iter().fold(0u8, |acc, &c| gf_mul(acc, root) ^ c);
    (eval(GF.0[1]), eval(GF.0[2]))
}

fn symbol_of(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'I' | 'L' => '1',
        'O' => '0',
        c => c,
    };
    ALPHABET
        .iter()
        .position(|&a| a as char == c)
        .map(|p| p as u8)
}

impl Code {
    /// A new code from the OS random source.
    pub fn generate(kind: CodeKind, relay_hint: u8) -> Result<Code, String> {
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).map_err(|e| format!("no OS randomness: {e}"))?;
        let secret = u128::from_be_bytes(b) & ((1u128 << SECRET_BITS) - 1);
        b.fill(0);
        Ok(Code::from_parts(kind, relay_hint, secret))
    }

    /// A code from its parts (tests, and the app reading back a code it made). The hint is clamped to 0..=7.
    pub fn from_parts(kind: CodeKind, relay_hint: u8, secret: u128) -> Code {
        Code {
            kind,
            relay_hint: relay_hint.min(MAX_RELAY_HINT),
            secret: secret & ((1u128 << SECRET_BITS) - 1),
        }
    }

    pub fn kind(&self) -> CodeKind {
        self.kind
    }

    /// Which relay the rendezvous waits on: 1..=7 index the app's relay list (sorted), 0 is no hint.
    pub fn relay_hint(&self) -> u8 {
        self.relay_hint
    }

    fn data_bits(&self) -> u128 {
        let kind = match self.kind {
            CodeKind::Friend => 0u128,
            CodeKind::Invitation => 1,
        };
        // version (0) << 69 | kind << 68 | hint << 65 | secret
        (kind << 68) | ((self.relay_hint as u128) << 65) | self.secret
    }

    fn data_symbols(&self) -> [u8; DATA] {
        let bits = self.data_bits();
        let mut d = [0u8; DATA];
        for (i, s) in d.iter_mut().enumerate() {
            *s = ((bits >> (5 * (DATA - 1 - i))) & 31) as u8;
        }
        d
    }

    fn word(&self) -> [u8; SYMBOLS] {
        let d = self.data_symbols();
        let c = check_symbols(&d);
        let mut w = [0u8; SYMBOLS];
        w[..DATA].copy_from_slice(&d);
        w[DATA..].copy_from_slice(&c);
        w
    }

    /// Read a code or a `sequence://join/` link. Typos are refused (`Checksum`), never guessed at.
    pub fn parse(input: &str) -> Result<Code, CodeError> {
        let t = input.trim();
        let t = match t.get(..LINK_PREFIX.len()) {
            Some(p) if p.eq_ignore_ascii_case(LINK_PREFIX) => &t[LINK_PREFIX.len()..],
            _ => t,
        };
        let t = t.trim_end_matches('/');
        let mut word = [0u8; SYMBOLS];
        let mut n = 0;
        for c in t.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            if n == SYMBOLS {
                return Err(CodeError::Length);
            }
            word[n] = symbol_of(c).ok_or(CodeError::Character)?;
            n += 1;
        }
        if n != SYMBOLS {
            return Err(CodeError::Length);
        }
        if syndromes(&word) != (0, 0) {
            return Err(CodeError::Checksum);
        }
        let bits = word[..DATA]
            .iter()
            .fold(0u128, |acc, &s| (acc << 5) | s as u128);
        if bits >> 69 != 0 {
            return Err(CodeError::Version);
        }
        let kind = if (bits >> 68) & 1 == 1 {
            CodeKind::Invitation
        } else {
            CodeKind::Friend
        };
        Ok(Code {
            kind,
            relay_hint: ((bits >> 65) & 7) as u8,
            secret: bits & ((1u128 << SECRET_BITS) - 1),
        })
    }

    /// `XXXX-XXXX-XXXX-XXXX`.
    pub fn display(&self) -> String {
        let w = self.word();
        let mut s = String::with_capacity(SYMBOLS + 3);
        for (i, &c) in w.iter().enumerate() {
            if i > 0 && i % 4 == 0 {
                s.push('-');
            }
            s.push(ALPHABET[c as usize] as char);
        }
        s
    }

    /// `sequence://join/XXXX-XXXX-XXXX-XXXX`: the same invite as the code.
    pub fn link(&self) -> String {
        format!("{LINK_PREFIX}{}", self.display())
    }

    fn derive(&self, info: &[u8]) -> [u8; 32] {
        let ikm = self.data_symbols();
        let hk = Hkdf::<Sha256>::new(Some(SALT), &ikm);
        let mut out = [0u8; 32];
        hk.expand(info, &mut out)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        out
    }

    /// The seed of the rendezvous key: the throwaway endpoint the code's maker waits on. Not a machine key.
    pub fn rendezvous_seed(&self) -> [u8; 32] {
        self.derive(b"rendezvous")
    }

    /// The rendezvous key as an identity (it signs nothing in the protocol; it only names the endpoint).
    pub fn rendezvous(&self) -> Identity {
        Identity::from_seed(&self.rendezvous_seed())
    }

    pub fn rendezvous_key(&self) -> KeyId {
        self.rendezvous().key()
    }

    /// What the joiner shows the rendezvous to prove it has the code.
    pub fn token(&self) -> [u8; 32] {
        self.derive(b"redeem")
    }

    /// The secret a team's chain keeps the hash of when this code is approved for a team (`TeamOp::Invite`).
    pub fn team_secret(&self) -> String {
        crate::id::hex(&self.derive(b"team-enroll"))
    }
}

/// What the code's maker keeps instead of the token.
pub fn token_hash(token: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"seq-peer/v1/code-token\n");
    h.update(token);
    h.finalize().into()
}

/// A short id for a code in lists and events: never enough to redeem it.
pub fn code_id(token_hash: &[u8; 32]) -> String {
    sha256_hex(&[b"seq-peer/v1/code-id\n", token_hash])[..12].to_string()
}

/// Equal in constant time (for equal lengths; the length is not secret).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b) {
        d |= x ^ y;
    }
    std::hint::black_box(d) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O reads back as 0 (I and L as 1), so only U is outside the alphabet; the refusal says so.
    #[test]
    fn only_u_is_refused_and_the_refusal_says_so() {
        let real = Code::parse("8000-EJRE-TAB5-M708").unwrap();
        assert_eq!(Code::parse("8OOO-EJRE-TAB5-M7O8"), Ok(real));
        assert_eq!(
            Code::parse("U000-EJRE-TAB5-M708"),
            Err(CodeError::Character)
        );
        assert_eq!(
            CodeError::Character.to_string(),
            "a code has only letters and digits, and no U"
        );
    }

    fn sample() -> Code {
        Code::from_parts(CodeKind::Invitation, 3, 0x1_2345_6789_abcd_ef01)
    }

    #[test]
    fn codes_round_trip_in_both_forms_and_read_back_forgivingly() {
        for kind in [CodeKind::Friend, CodeKind::Invitation] {
            for hint in 0..=MAX_RELAY_HINT {
                let c = Code::generate(kind, hint).unwrap();
                let s = c.display();
                assert_eq!(s.len(), 19, "{s}");
                assert_eq!(s.matches('-').count(), 3);
                assert!(!s.contains(['I', 'L', 'O', 'U']), "{s}");
                assert_eq!(Code::parse(&s).unwrap(), c);
                assert_eq!(Code::parse(&c.link()).unwrap(), c);
                assert_eq!(Code::parse(&s.to_lowercase().replace('-', " ")).unwrap(), c);
                assert_eq!((c.kind(), c.relay_hint()), (kind, hint));
            }
        }
        let s = sample().display();
        let fuzzy: String = s
            .chars()
            .map(|c| match c {
                '1' => 'l',
                '0' => 'O',
                c => c,
            })
            .collect();
        assert_eq!(Code::parse(&fuzzy).unwrap(), sample(), "{fuzzy}");
        assert_eq!(
            Code::parse(&format!("  SEQUENCE://JOIN/{s}/ ")).unwrap(),
            sample()
        );
    }

    #[test]
    fn every_one_or_two_character_typo_is_caught() {
        let c = sample();
        let w = c.word();
        let render = |w: &[u8; SYMBOLS]| -> String {
            w.iter().map(|&s| ALPHABET[s as usize] as char).collect()
        };
        let mut tried = 0;
        for i in 0..SYMBOLS {
            for v in 0..32u8 {
                if v == w[i] {
                    continue;
                }
                let mut t = w;
                t[i] = v;
                assert_eq!(Code::parse(&render(&t)), Err(CodeError::Checksum));
                tried += 1;
                // And a second wrong character anywhere else.
                let j = (i + 1 + v as usize) % SYMBOLS;
                if j != i {
                    let mut t2 = t;
                    t2[j] ^= 1 + (v % 31);
                    assert_eq!(Code::parse(&render(&t2)), Err(CodeError::Checksum));
                }
            }
        }
        assert_eq!(tried, SYMBOLS * 31);
        for i in 0..SYMBOLS - 1 {
            if w[i] != w[i + 1] {
                let mut t = w;
                t.swap(i, i + 1);
                assert_eq!(
                    Code::parse(&render(&t)),
                    Err(CodeError::Checksum),
                    "swap {i}"
                );
            }
        }
        // Positive control: the untouched word parses.
        assert_eq!(Code::parse(&render(&w)).unwrap(), c);
    }

    #[test]
    fn random_strings_pass_the_check_about_once_in_a_thousand() {
        let mut x: u64 = 0x2545_f491_4f6c_dd1d;
        let mut passed = 0;
        let n = 20_000;
        for _ in 0..n {
            let s: String = (0..SYMBOLS)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    ALPHABET[(x % 32) as usize] as char
                })
                .collect();
            match Code::parse(&s) {
                Ok(_) | Err(CodeError::Version) => passed += 1,
                Err(CodeError::Checksum) => {}
                Err(e) => panic!("{e:?}"),
            }
        }
        // Expected n / 1024 = 19.5.
        assert!((5..=45).contains(&passed), "{passed}");
    }

    #[test]
    fn malformed_codes_say_why() {
        assert_eq!(Code::parse("ABCD-EFGH"), Err(CodeError::Length));
        assert_eq!(
            Code::parse(&format!("{}0", sample().display())),
            Err(CodeError::Length)
        );
        let mut s = sample().display();
        s.replace_range(0..1, "U");
        assert_eq!(Code::parse(&s), Err(CodeError::Character));
        s.replace_range(0..1, "*");
        assert_eq!(Code::parse(&s), Err(CodeError::Character));
        // A newer version bit with a valid check is refused, not misread.
        let mut d = [0u8; DATA];
        d[0] = 0b10000;
        let c = check_symbols(&d);
        let w: String = d
            .iter()
            .chain(c.iter())
            .map(|&s| ALPHABET[s as usize] as char)
            .collect();
        assert_eq!(Code::parse(&w), Err(CodeError::Version));
    }

    #[test]
    fn a_code_carries_no_machine_key_and_its_derived_keys_are_independent() {
        let machine = Identity::from_seed(&[7; 32]);
        let a = Code::generate(CodeKind::Friend, 1).unwrap();
        let b = Code::generate(CodeKind::Friend, 1).unwrap();
        assert_ne!(a, b, "two codes share no secret");
        assert_ne!(a.rendezvous_key(), b.rendezvous_key());
        assert_ne!(a.rendezvous_key(), machine.key());
        assert_ne!(a.token(), a.rendezvous_seed());
        assert_ne!(a.team_secret(), crate::id::hex(&a.token()));
        // The kind and the hint are part of what the keys come from: the same secret as another kind is another code.
        let same_secret = Code::from_parts(CodeKind::Invitation, 1, a.secret);
        assert_ne!(same_secret.token(), a.token());
        // Deterministic: both ends derive the same keys from the same characters.
        let again = Code::parse(&a.display()).unwrap();
        assert_eq!(again.rendezvous_key(), a.rendezvous_key());
        assert_eq!(again.token(), a.token());
        // The debug form hides the secret.
        assert!(!format!("{a:?}").contains(&a.display()));
    }

    #[test]
    fn constant_time_compare_is_a_compare() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
        let h = token_hash(&sample().token());
        assert!(ct_eq(&h, &token_hash(&sample().token())));
        assert!(!ct_eq(&h, &token_hash(&[0; 32])));
        assert_eq!(code_id(&h).len(), 12);
    }
}
