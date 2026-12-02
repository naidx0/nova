//! An anonymous sealed box to one person's ed25519 key, for the member relay's envelopes
//! (crates/core/memberrelay.rs): the relay only ever holds ciphertext.
//!
//! There is no handshake to reuse (`seal.rs` has sessions): an invite waits in a mailbox until the
//! other machine polls, so each message is sealed one-shot. The recipient's ed25519 key becomes its
//! X25519 (Montgomery) point; a fresh ephemeral X25519 key per message gives the shared secret, and
//! SHA-256 over (domain || shared || ephemeral public || recipient public) keys XChaCha20-Poly1305
//! under a random 24-byte nonce — the same pieces as `seal.rs`. Whoever holds the box bytes and not
//! the recipient's secret sees a header and ciphertext. Wire: version(1) || ephemeral public(32) ||
//! nonce(24) || ciphertext.
use crate::id::{Identity, KeyId};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use curve25519_dalek::montgomery::MontgomeryPoint;
use sha2::{Digest, Sha256, Sha512};

const V: u8 = 1;
const NONCE: usize = 24;
/// version || ephemeral X25519 public || nonce.
const HEAD: usize = 1 + 32 + NONCE;
const DOMAIN: &[u8] = b"seq-relay-box-v1";

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).ok()?;
    Some(b)
}

fn arr<const N: usize>(b: &[u8]) -> [u8; N] {
    let mut a = [0u8; N];
    a.copy_from_slice(&b[..N]);
    a
}

/// X25519 of a secret and a public key; `None` for a public key that gives no secret (small order).
fn dh(secret: &[u8; 32], public: &[u8; 32]) -> Option<[u8; 32]> {
    let s = MontgomeryPoint(*public).mul_clamped(*secret).to_bytes();
    (s != [0u8; 32]).then_some(s)
}

/// An ed25519 public key as its X25519 (Montgomery) point; `None` for bytes that are not a point.
fn to_montgomery(ed: &[u8; 32]) -> Option<MontgomeryPoint> {
    curve25519_dalek::edwards::CompressedEdwardsY(*ed)
        .decompress()
        .map(|p| p.to_montgomery())
}

/// The X25519 secret of an ed25519 seed: SHA-512's first half, clamped by the multiplication.
fn x_secret(seed: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha512::digest(seed);
    let mut s = [0u8; 32];
    s.copy_from_slice(&h[..32]);
    h[..].fill(0);
    s
}

fn box_key(shared: &[u8; 32], eph: &[u8; 32], to: &[u8; 32]) -> [u8; 32] {
    Sha256::digest([DOMAIN, shared, eph, to].concat()).into()
}

/// Seal `plain` for `recipient`'s ed25519 key. Empty output: no OS randomness, or a key with no
/// point to seal to; either way nothing an `open` could mistake for a box is produced.
pub fn seal_to(recipient: &KeyId, plain: &[u8]) -> Vec<u8> {
    let Some(to) = to_montgomery(&recipient.0) else {
        return vec![];
    };
    let Some(mut eph) = random::<32>() else {
        return vec![];
    };
    let eph_pub = MontgomeryPoint::mul_base_clamped(eph).to_bytes();
    let shared = dh(&eph, &to.to_bytes());
    eph.fill(0);
    let Some(mut shared) = shared else {
        return vec![];
    };
    let Some(nonce) = random::<NONCE>() else {
        return vec![];
    };
    let mut out = Vec::with_capacity(HEAD + plain.len() + 16);
    out.push(V);
    out.extend_from_slice(&eph_pub);
    out.extend_from_slice(&nonce);
    let mut key = box_key(&shared, &eph_pub, &to.to_bytes());
    shared.fill(0);
    let ct = XChaCha20Poly1305::new(Key::from_slice(&key)).encrypt(
        XNonce::from_slice(&nonce),
        Payload {
            msg: plain,
            aad: &out,
        },
    );
    key.fill(0);
    let Ok(ct) = ct else {
        return vec![];
    };
    out.extend_from_slice(&ct);
    out
}

/// Open a box sealed for `me`'s key; `None` on anything that is not a whole v1 box for this key.
pub fn open(me: &Identity, sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < HEAD + 16 || sealed[0] != V {
        return None;
    }
    let eph_pub = arr::<32>(&sealed[1..33]);
    let nonce = arr::<NONCE>(&sealed[33..HEAD]);
    let mut seed = me.secret_seed();
    let mut sk = x_secret(&seed);
    seed.fill(0);
    let to = to_montgomery(&me.key().0)?;
    let shared = dh(&sk, &eph_pub);
    sk.fill(0);
    let mut shared = shared?;
    let mut key = box_key(&shared, &eph_pub, &to.to_bytes());
    shared.fill(0);
    let plain = XChaCha20Poly1305::new(Key::from_slice(&key)).decrypt(
        XNonce::from_slice(&nonce),
        Payload {
            msg: &sealed[HEAD..],
            aad: &sealed[..HEAD],
        },
    );
    key.fill(0);
    plain.ok()
}

/// The member-relay seal the app wires into `RelayTransport`: this machine's key opens, a contact's
/// key (from `contacts.key`, as hex) is sealed to. seqd never holds one (crates/seq-guards).
pub struct SealBoxIdentity(pub Identity);

impl sequence_core::memberrelay::EnvelopeSeal for SealBoxIdentity {
    fn seal(&self, to_key_hex: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        let to = KeyId::from_hex(to_key_hex)
            .ok_or_else(|| "a contact's key is not an ed25519 key".to_string())?;
        let sealed = seal_to(&to, plain);
        if sealed.is_empty() {
            return Err("could not seal: no OS randomness".into());
        }
        Ok(sealed)
    }

    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        open(&self.0, sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::memberrelay::EnvelopeSeal;

    #[test]
    fn a_sealed_box_opens_only_for_its_recipient() {
        let (bo, cy) = (Identity::from_seed(&[2; 32]), Identity::from_seed(&[3; 32]));
        let sealed = seal_to(&bo.key(), b"code inv_secret and a plan");
        assert!(!sealed.is_empty());
        assert!(!sealed.windows(6).any(|w| w == b"secret" || w == b"invite"),);
        assert_eq!(
            open(&bo, &sealed),
            Some(b"code inv_secret and a plan".to_vec())
        );
        assert_eq!(open(&cy, &sealed), None, "sealed for Bo, not Cy");
        // Short, empty and wrong-version inputs are refused, never panic.
        for bad in [
            vec![],
            vec![1],
            vec![V; HEAD],
            [&[2u8], &sealed[1..]].concat(),
            sealed[..sealed.len() - 1].to_vec(),
        ] {
            assert_eq!(open(&bo, &bad), None);
        }
    }

    #[test]
    fn any_flipped_byte_fails_to_open() {
        let bo = Identity::from_seed(&[2; 32]);
        let sealed = seal_to(&bo.key(), b"for bo");
        assert_eq!(open(&bo, &sealed), Some(b"for bo".to_vec()), "control");
        for at in 0..sealed.len() {
            let mut x = sealed.clone();
            x[at] ^= 1;
            assert_eq!(open(&bo, &x), None, "byte {at}");
        }
    }

    #[test]
    fn two_seals_of_one_message_differ() {
        let bo = Identity::from_seed(&[2; 32]);
        let (a, b) = (seal_to(&bo.key(), b"same"), seal_to(&bo.key(), b"same"));
        assert_ne!(a, b, "a fresh ephemeral key and nonce per seal");
        assert_eq!(open(&bo, &a), open(&bo, &b));
    }

    #[test]
    fn the_apps_seal_is_the_identitys_box() {
        let (ana, kim) = (
            SealBoxIdentity(Identity::from_seed(&[7; 32])),
            SealBoxIdentity(Identity::from_seed(&[8; 32])),
        );
        let sealed = ana.seal(&kim.0.key().to_hex(), b"an invite").unwrap();
        assert_eq!(kim.open(&sealed), Some(b"an invite".to_vec()));
        assert_eq!(ana.open(&sealed), None, "not for Ana");
        assert!(ana.seal("not-hex", b"x").is_err());
        assert!(ana.seal(&"ab".repeat(32), b"x").is_err(), "not a real key");
    }
}
