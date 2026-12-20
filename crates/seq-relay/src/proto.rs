//! The relay's own small protocol: JSON text frames, tagged by `t`.
//!
//! ```text
//! relay  -> client  {"t":"challenge","nonce":"<32 hex>","proto":"seq-relay/1"}
//! client -> relay   {"t":"hello","room":"<32..64 hex>","key":"<64 hex>","sig":"<128 hex>"}
//! relay  -> client  {"t":"ready","peers":["<key>", ...]}             or {"t":"error","code":"auth"}
//! client -> relay   {"t":"send","to":"<key>","data":"<envelope>"}  (no "to": everyone else in the room)
//! relay  -> client  {"t":"recv","from":"<key>","data":"<envelope>"}
//! relay  -> client  {"t":"peer","key":"<key>","up":true|false}
//! client -> relay   {"t":"ping"}                                    (keeps an idle connection open)
//! ```
//! `sig` is ed25519 by `key` over [`auth_bytes`]`(room, nonce)`.
use serde::{Deserialize, Serialize};

pub const PROTO: &str = "seq-relay/1";
/// Largest relay frame: one sealed envelope (a 1 MiB envelope, sealed and base64 encoded: about 1.33 MiB) plus the
/// JSON around it.
pub const MAX_FRAME: usize = 1536 * 1024;
const AUTH_DOMAIN: &str = "seq-relay/v1/auth\n";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToRelay {
    Hello {
        room: String,
        key: String,
        sig: String,
    },
    Send {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        data: String,
    },
    Ping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FromRelay {
    Challenge {
        nonce: String,
        proto: String,
    },
    Ready {
        peers: Vec<String>,
    },
    Peer {
        key: String,
        up: bool,
    },
    Recv {
        from: String,
        data: String,
    },
    Error {
        code: String,
    },
    #[serde(other)]
    Unknown,
}

/// What a client signs to join `room` after the relay sent `nonce`.
pub fn auth_bytes(room: &str, nonce: &str) -> Vec<u8> {
    format!("{AUTH_DOMAIN}{room}\n{nonce}").into_bytes()
}

fn is_hex(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A room id is 32 to 64 lowercase hex characters (at least 128 random bits, chosen by the chat's owner).
pub fn valid_room(room: &str) -> bool {
    (32..=64).contains(&room.len()) && room.len().is_multiple_of(2) && is_hex(room)
}

pub fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !is_hex(s) {
        return None;
    }
    let v = |c: u8| if c <= b'9' { c - b'0' } else { c - b'a' + 10 };
    Some(
        s.as_bytes()
            .chunks(2)
            .map(|p| (v(p[0]) << 4) | v(p[1]))
            .collect(),
    )
}

/// Checks a Hello: a usable key and a strict signature over this connection's challenge.
pub fn verify_hello(room: &str, key: &str, sig: &str, nonce: &str) -> bool {
    use ed25519_dalek::{Signature, VerifyingKey};
    let Some(k) = unhex(key).and_then(|v| <[u8; 32]>::try_from(v).ok()) else {
        return false;
    };
    let Some(s) = unhex(sig).and_then(|v| <[u8; 64]>::try_from(v).ok()) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&k) else {
        return false;
    };
    !vk.is_weak()
        && valid_room(room)
        && vk
            .verify_strict(&auth_bytes(room, nonce), &Signature::from_bytes(&s))
            .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn frames_have_a_stable_shape() {
        let s = serde_json::to_string(&ToRelay::Send {
            to: None,
            data: "x".into(),
        })
        .unwrap();
        assert_eq!(s, r#"{"t":"send","data":"x"}"#);
        let r: FromRelay = serde_json::from_str(r#"{"t":"peer","key":"ab","up":false}"#).unwrap();
        assert_eq!(
            r,
            FromRelay::Peer {
                key: "ab".into(),
                up: false
            }
        );
        assert_eq!(
            serde_json::to_string(&ToRelay::Ping).unwrap(),
            r#"{"t":"ping"}"#
        );
    }

    #[test]
    fn rooms_are_long_lowercase_hex() {
        assert!(valid_room(&"a1".repeat(16)));
        assert!(!valid_room(&"a1".repeat(15)), "too short to be unguessable");
        assert!(!valid_room(&"A1".repeat(16)));
        assert!(!valid_room(&"zz".repeat(16)));
        assert!(!valid_room(&"a".repeat(33)));
    }

    #[test]
    fn a_hello_verifies_only_for_its_own_room_nonce_and_key() {
        let sk = SigningKey::from_bytes(&[5; 32]);
        let key = hex(&sk.verifying_key().to_bytes());
        let room = "0f".repeat(16);
        let sig = hex(&sk.sign(&auth_bytes(&room, "n1")).to_bytes());
        assert!(verify_hello(&room, &key, &sig, "n1"));
        assert!(
            !verify_hello(&room, &key, &sig, "n2"),
            "a replayed hello fails a new challenge"
        );
        assert!(
            !verify_hello(&"1f".repeat(16), &key, &sig, "n1"),
            "another room"
        );
        let other = hex(&SigningKey::from_bytes(&[6; 32]).verifying_key().to_bytes());
        assert!(!verify_hello(&room, &other, &sig, "n1"), "another key");
        assert!(!verify_hello(&room, "zz", &sig, "n1"));
        assert!(!verify_hello(&room, &key, "00", "n1"));
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(unhex(&hex(&[0, 1, 254, 255])), Some(vec![0, 1, 254, 255]));
        assert_eq!(unhex("0G"), None);
        assert_eq!(unhex("abc"), None);
    }
}
