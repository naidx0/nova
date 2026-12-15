//! Machine identity: one ed25519 keypair per machine and chat member. Never derived from a provider login,
//! session file or token: provider accounts stay a local concern with manual switching.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::fmt;

/// Lowercase hex. The only spelling `unhex` accepts, so one key has one id.
pub fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

/// Lowercase hex to bytes; `None` for odd length, uppercase or any other character.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let v = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    s.as_bytes()
        .chunks(2)
        .map(|p| Some((v(p[0])? << 4) | v(p[1])?))
        .collect()
}

/// SHA-256 of `parts` joined, as lowercase hex.
pub fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    hex(&h.finalize())
}

/// Deterministic, order-independent 6-digit Short Authentication String (`"NNN NNN"`)
/// derived from two machine keys so both sides display the exact same verification code
/// during AirDrop-style LAN pairing.
pub fn sas_code_for_keys(a: &KeyId, b: &KeyId) -> String {
    let (lo, hi) = if a.0 <= b.0 {
        (&a.0, &b.0)
    } else {
        (&b.0, &a.0)
    };
    let digest = Sha256::new()
        .chain_update(b"seq-peer/v1/sas\n")
        .chain_update(lo)
        .chain_update(hi)
        .finalize();
    let n = u64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ]) % 1_000_000;
    format!("{:03} {:03}", n / 1_000, n % 1_000)
}

/// An ed25519 public key: who signed an envelope. Serialized as 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(pub [u8; 32]);

impl KeyId {
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }

    /// Parses a key and checks that it is a usable ed25519 point (not malformed, not of small order).
    pub fn from_hex(s: &str) -> Option<KeyId> {
        let b: [u8; 32] = unhex(s)?.try_into().ok()?;
        let vk = VerifyingKey::from_bytes(&b).ok()?;
        if vk.is_weak() {
            return None;
        }
        Some(KeyId(b))
    }

    /// The "safety number" two people compare out of band: 96 bits of SHA-256 over the key, six groups of four.
    pub fn fingerprint(&self) -> String {
        let h = sha256_hex(&[b"seq-peer/v1/fingerprint\n", &self.0]);
        h.as_bytes()[..24]
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether `typed` is this key's [`fingerprint`](Self::fingerprint) as a person copied it from another screen:
    /// case, spaces and dashes do not count, every one of its 24 characters does.
    pub fn matches_fingerprint(&self, typed: &str) -> bool {
        let typed = typed
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .to_ascii_lowercase();
        typed == self.fingerprint().replace(' ', "")
    }

    /// First 8 hex characters, for labels only (never for decisions).
    pub fn short(&self) -> String {
        self.to_hex()[..8].to_string()
    }
}

impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyId({})", self.short())
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for KeyId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for KeyId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        KeyId::from_hex(&s).ok_or_else(|| serde::de::Error::custom("not an ed25519 key"))
    }
}

/// This machine's signing key. `Debug` never prints the secret.
#[derive(Clone)]
pub struct Identity {
    sk: SigningKey,
}

impl Identity {
    /// A new key from the OS random source.
    pub fn generate() -> Result<Identity, String> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| format!("no OS randomness: {e}"))?;
        let id = Identity::from_seed(&seed);
        seed.fill(0);
        Ok(id)
    }

    pub fn from_seed(seed: &[u8; 32]) -> Identity {
        Identity {
            sk: SigningKey::from_bytes(seed),
        }
    }

    /// The secret seed, only for a [`KeyVault`] (the OS credential store) and to key this machine's iroh endpoint
    /// (the same key, so the QUIC handshake proves the machine key). Never write it to a file, a log or the wire.
    pub fn secret_seed(&self) -> [u8; 32] {
        self.sk.to_bytes()
    }

    pub fn key(&self) -> KeyId {
        KeyId(self.sk.verifying_key().to_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        self.sk.sign(msg).to_bytes()
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({})", self.key().short())
    }
}

/// Strict ed25519 verification (rejects malleable signatures and weak keys).
pub fn verify(key: &KeyId, msg: &[u8], sig: &[u8; 64]) -> bool {
    match VerifyingKey::from_bytes(&key.0) {
        Ok(vk) => vk.verify_strict(msg, &Signature::from_bytes(sig)).is_ok(),
        Err(_) => false,
    }
}

/// Where the app keeps machine keys: the OS credential store (Windows Credential Manager, macOS Keychain, Secret
/// Service). Implemented by the app in a later slice; there is deliberately no file-backed implementation.
pub trait KeyVault {
    fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String>;
    fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String>;
}

/// The vault label of this machine's one key: one stable key per machine for every
/// chat and team. A machine is authorized once (a team enrollment, or an invite into a chat of links); after that a
/// chat lets it in by a roster entry naming this key, never by a new key or a new sign-in.
pub const MACHINE_KEY_LABEL: &str = "machine";

/// This machine's key, created on first use.
pub fn machine_identity(vault: &dyn KeyVault) -> Result<Identity, String> {
    load_or_create(vault, MACHINE_KEY_LABEL)
}

/// The key for `label`, created and stored on first use. Fails closed: a vault that cannot store means no key.
pub fn load_or_create(vault: &dyn KeyVault, label: &str) -> Result<Identity, String> {
    if let Some(seed) = vault.load(label)? {
        return Ok(Identity::from_seed(&seed));
    }
    let id = Identity::generate()?;
    vault.store(label, &id.secret_seed())?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn hex_round_trips_and_only_lowercase_parses() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(unhex("000fff"), Some(vec![0, 15, 255]));
        assert_eq!(unhex("000FFF"), None);
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
    }

    // RFC 8032 section 7.1, test 1: keys and signatures stay byte-identical across ed25519-dalek
    // upgrades, so identities and signed records made by an older build still verify.
    #[test]
    fn signing_matches_the_rfc_8032_vector() {
        let seed: [u8; 32] =
            unhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
                .unwrap()
                .try_into()
                .unwrap();
        let id = Identity::from_seed(&seed);
        assert_eq!(
            id.key().to_hex(),
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        );
        let sig = id.sign(b"");
        assert_eq!(
            hex(&sig),
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        );
        assert!(verify(&id.key(), b"", &sig));
    }

    #[test]
    fn keys_sign_and_verify_and_a_changed_byte_fails() {
        let a = Identity::from_seed(&[7; 32]);
        let sig = a.sign(b"hello");
        assert!(verify(&a.key(), b"hello", &sig));
        assert!(!verify(&a.key(), b"hellp", &sig));
        let b = Identity::from_seed(&[8; 32]);
        assert!(!verify(&b.key(), b"hello", &sig));
        let mut bad = sig;
        bad[0] ^= 1;
        assert!(!verify(&a.key(), b"hello", &bad));
    }

    #[test]
    fn key_ids_parse_their_own_hex_and_reject_junk_and_weak_points() {
        let k = Identity::from_seed(&[1; 32]).key();
        assert_eq!(KeyId::from_hex(&k.to_hex()), Some(k));
        assert_eq!(KeyId::from_hex(&k.to_hex().to_uppercase()), None);
        assert_eq!(KeyId::from_hex("ab"), None);
        // The identity point (small order) is a valid encoding but a weak key.
        let mut ident = [0u8; 32];
        ident[0] = 1;
        assert_eq!(KeyId::from_hex(&hex(&ident)), None);
        let j = crate::json_to_string(&k).unwrap();
        assert_eq!(crate::json_from_str::<KeyId>(&j).unwrap(), k);
        assert!(crate::json_from_str::<KeyId>("\"00\"").is_err());
    }

    #[test]
    fn fingerprints_are_six_groups_and_differ_per_key() {
        let a = Identity::from_seed(&[1; 32]).key().fingerprint();
        let b = Identity::from_seed(&[2; 32]).key().fingerprint();
        assert_eq!(a.split(' ').count(), 6);
        assert!(a.split(' ').all(|g| g.len() == 4));
        assert_ne!(a, b);
    }

    #[test]
    fn a_typed_fingerprint_matches_whatever_its_case_and_spacing_but_only_whole() {
        let k = Identity::from_seed(&[1; 32]).key();
        let fp = k.fingerprint();
        for typed in [
            fp.clone(),
            fp.to_uppercase(),
            fp.replace(' ', ""),
            format!("  {}  ", fp.replace(' ', "-")),
        ] {
            assert!(k.matches_fingerprint(&typed), "{typed}");
        }
        let other = Identity::from_seed(&[2; 32]).key();
        assert!(!other.matches_fingerprint(&fp));
        for typed in [&fp[..fp.len() - 1], "", &format!("{fp}0")] {
            assert!(!k.matches_fingerprint(typed), "{typed}");
        }
    }

    #[test]
    fn generated_keys_differ_and_debug_hides_the_secret() {
        let a = Identity::generate().unwrap();
        let b = Identity::generate().unwrap();
        assert_ne!(a.key(), b.key());
        let d = format!("{a:?}");
        assert!(!d.contains(&hex(&a.secret_seed())));
        assert!(d.contains(&a.key().short()));
    }

    struct MemVault(RefCell<HashMap<String, [u8; 32]>>, bool);
    impl KeyVault for MemVault {
        fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String> {
            Ok(self.0.borrow().get(label).copied())
        }
        fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String> {
            if !self.1 {
                return Err("locked".into());
            }
            self.0.borrow_mut().insert(label.into(), *seed);
            Ok(())
        }
    }

    #[test]
    fn the_vault_keeps_one_key_per_label_and_a_vault_that_cannot_store_fails_closed() {
        let v = MemVault(RefCell::new(HashMap::new()), true);
        let a = load_or_create(&v, "chat").unwrap();
        let again = load_or_create(&v, "chat").unwrap();
        assert_eq!(a.key(), again.key());
        let locked = MemVault(RefCell::new(HashMap::new()), false);
        assert!(load_or_create(&locked, "chat").is_err());
    }

    #[test]
    fn a_machine_has_one_stable_key() {
        let v = MemVault(RefCell::new(HashMap::new()), true);
        let a = machine_identity(&v).unwrap();
        assert_eq!(machine_identity(&v).unwrap().key(), a.key());
        assert_eq!(v.0.borrow().keys().collect::<Vec<_>>(), [MACHINE_KEY_LABEL]);
    }

    #[test]
    fn sas_code_is_order_independent_formatted_and_spread() {
        let a = Identity::from_seed(&[1; 32]).key();
        let b = Identity::from_seed(&[2; 32]).key();
        let ab = sas_code_for_keys(&a, &b);
        let ba = sas_code_for_keys(&b, &a);
        assert_eq!(ab, ba, "both machines must see the exact same 6 digits");
        let check_format = |s: &str| {
            let bytes = s.as_bytes();
            assert_eq!(bytes.len(), 7, "expected 'NNN NNN', got {s:?}");
            assert_eq!(bytes[3], b' ', "expected space separator, got {s:?}");
            assert!(bytes[0..3].iter().all(u8::is_ascii_digit), "{s:?}");
            assert!(bytes[4..7].iter().all(u8::is_ascii_digit), "{s:?}");
        };
        check_format(&ab);
        assert_eq!(ab, sas_code_for_keys(&a, &b), "deterministic");

        let mut seen = std::collections::HashSet::new();
        for i in 0u8..100 {
            let k1 = Identity::from_seed(&[i; 32]).key();
            let k2 = Identity::from_seed(&[i.wrapping_add(101); 32]).key();
            let code = sas_code_for_keys(&k1, &k2);
            check_format(&code);
            assert_eq!(code, sas_code_for_keys(&k2, &k1));
            seen.insert(code);
        }
        assert!(
            seen.len() >= 95,
            "expected good collision spread across 100 pairs, got {} unique codes",
            seen.len()
        );
    }
}
