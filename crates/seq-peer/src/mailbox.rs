//! A person's own mailbox (`deploy/mailbox`, protocol `seq-mailbox/1`): where a frame waits, sealed for one machine's
//! key, while that machine is off. The mailbox runs on the person's own free Cloudflare account; this is its client
//! side, with no network code: what is signed, sealed and checked.
//!
//! - The owner signs the list of keys that may drop ([`sign_list`]); a drop by any other key is refused.
//! - A drop is the frame sealed for the owner ([`crate::sealbox`]) and signed by the sender ([`seal_drop`]), so the
//!   mailbox keeps ciphertext it cannot open and cannot forge a sender.
//! - The owner takes its mail by signing a fresh challenge ([`pickup_sig`]); a signature over another challenge fails.
//!
//! A mailbox is never trusted for delivery: the sender's outbox keeps every frame until the receiving machine's own
//! receipt, and the receiving sessions drop a frame they already have.
use crate::id::{hex, sha256_hex, unhex, verify, Identity, KeyId};
use base64::Engine;
use serde::{Deserialize, Serialize};

pub const PROTO: &str = "seq-mailbox/1";
const ALLOW_DOMAIN: &str = "seq-mailbox/v1/allow\n";
const DROP_DOMAIN: &str = "seq-mailbox/v1/drop\n";
const PICKUP_DOMAIN: &str = "seq-mailbox/v1/pickup\n";
const ID_DOMAIN: &str = "seq-mailbox/v1/id\n";
/// Keys that may drop for one owner.
pub const MAX_KEYS: usize = 1024;
/// Keys that may keep a mailbox beside the one that claimed the Worker.
pub const MAX_OWNERS: usize = 256;
/// The largest envelope a drop carries (sealed, before base64).
pub const MAX_ITEM_BYTES: usize = 1_114_112;
/// How long a mailbox keeps a drop.
pub const TTL_MS: i64 = 30 * 24 * 3600 * 1000;
/// How far a drop's time may be from the mailbox's clock.
pub const AT_SKEW_MS: i64 = 10 * 60 * 1000;
/// The longest mailbox address a profile carries.
pub const MAX_URL: usize = 256;

/// The owner's list as signed: who may drop (`keys`) and, for the key that claimed the Worker, who else may keep a
/// mailbox there (`owners`). `ver` only grows, so an old list cannot come back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub v: u32,
    pub owner: KeyId,
    pub ver: u64,
    pub keys: Vec<KeyId>,
    #[serde(default)]
    pub owners: Vec<KeyId>,
    pub at: i64,
}

/// The body of `PUT /m/<owner>/allow`: the list's exact text and the owner's signature over it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedList {
    pub list: String,
    pub sig: String,
}

fn sorted(keys: &[KeyId], me: &KeyId, max: usize) -> Vec<KeyId> {
    let mut v: Vec<KeyId> = keys.iter().copied().filter(|k| k != me).collect();
    v.sort();
    v.dedup();
    v.truncate(max);
    v
}

/// This machine's list, signed: `keys` may drop for it, `owners` may keep a mailbox beside it.
pub fn sign_list(
    me: &Identity,
    ver: u64,
    keys: &[KeyId],
    owners: &[KeyId],
    now: i64,
) -> SignedList {
    let list = List {
        v: 1,
        owner: me.key(),
        ver,
        keys: sorted(keys, &me.key(), MAX_KEYS),
        owners: sorted(owners, &me.key(), MAX_OWNERS),
        at: now,
    };
    let list = crate::json_to_string(&list).unwrap_or_default();
    let sig = hex(&me.sign(format!("{ALLOW_DOMAIN}{list}").as_bytes()));
    SignedList { list, sig }
}

/// The list in `s`, if `owner` signed it and it is for `owner`.
pub fn check_list(owner: &KeyId, s: &SignedList) -> Option<List> {
    let sig = sig64(&s.sig)?;
    if !verify(owner, format!("{ALLOW_DOMAIN}{}", s.list).as_bytes(), &sig) {
        return None;
    }
    let l: List = crate::json_from_str(&s.list).ok()?;
    (l.v == 1 && l.owner == *owner && l.ver > 0 && l.keys.len() <= MAX_KEYS).then_some(l)
}

/// The body of `POST /m/<owner>/drop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drop {
    pub from: KeyId,
    pub id: String,
    pub at: i64,
    pub data: String,
    pub sig: String,
}

/// One kept drop as the owner takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub from: KeyId,
    pub at: i64,
    pub data: String,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn sig64(s: &str) -> Option<[u8; 64]> {
    unhex(s)?.try_into().ok()
}

fn drop_bytes(owner: &KeyId, id: &str, at: i64, data: &[u8]) -> Vec<u8> {
    format!(
        "{DROP_DOMAIN}{}\n{id}\n{at}\n{}",
        owner.to_hex(),
        sha256_hex(&[data])
    )
    .into_bytes()
}

/// A drop's id: the same frame always has the same one, so a resend is kept once.
pub fn drop_id(plain: &[u8]) -> String {
    sha256_hex(&[ID_DOMAIN.as_bytes(), plain])[..32].to_string()
}

/// `plain` sealed for `owner` and signed by this machine; `None` when it is too large or cannot be sealed.
pub fn seal_drop(me: &Identity, owner: &KeyId, plain: &[u8], now: i64) -> Option<Drop> {
    let sealed = crate::sealbox::seal_to(owner, plain);
    if sealed.is_empty() || sealed.len() > MAX_ITEM_BYTES {
        return None;
    }
    let id = drop_id(plain);
    let sig = hex(&me.sign(&drop_bytes(owner, &id, now, &sealed)));
    Some(Drop {
        from: me.key(),
        id,
        at: now,
        data: b64().encode(&sealed),
        sig,
    })
}

/// Why a mailbox refuses a drop (the reply's `error`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoMailbox,
    BadRequest,
    NotAllowed,
    BadSig,
    BadTime,
    TooLarge,
    SlowDown,
    Full,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NoMailbox => "no_mailbox",
            Refusal::BadRequest => "bad_request",
            Refusal::NotAllowed => "not_allowed",
            Refusal::BadSig => "bad_sig",
            Refusal::BadTime => "bad_time",
            Refusal::TooLarge => "too_large",
            Refusal::SlowDown => "slow_down",
            Refusal::Full => "full",
        }
    }

    pub fn from_code(c: &str) -> Option<Refusal> {
        [
            Refusal::NoMailbox,
            Refusal::BadRequest,
            Refusal::NotAllowed,
            Refusal::BadSig,
            Refusal::BadTime,
            Refusal::TooLarge,
            Refusal::SlowDown,
            Refusal::Full,
        ]
        .into_iter()
        .find(|r| r.code() == c)
    }

    /// Worth trying again later: the box is busy or full now, not wrong.
    pub fn later(self) -> bool {
        matches!(self, Refusal::SlowDown | Refusal::Full | Refusal::BadTime)
    }
}

/// The checks a mailbox makes on a drop for `owner` under `list`, in its order; the sealed bytes when it is kept.
pub fn check_drop(list: &List, d: &Drop, now: i64) -> Result<Vec<u8>, Refusal> {
    let id_ok = (32..=64).contains(&d.id.len()) && unhex(&d.id).is_some();
    let data = b64().decode(&d.data).map_err(|_| Refusal::BadRequest)?;
    let sig = sig64(&d.sig).ok_or(Refusal::BadRequest)?;
    if !id_ok {
        return Err(Refusal::BadRequest);
    }
    if !list.keys.contains(&d.from) {
        return Err(Refusal::NotAllowed);
    }
    if !verify(&d.from, &drop_bytes(&list.owner, &d.id, d.at, &data), &sig) {
        return Err(Refusal::BadSig);
    }
    if (now - d.at).abs() > AT_SKEW_MS {
        return Err(Refusal::BadTime);
    }
    if data.len() > MAX_ITEM_BYTES {
        return Err(Refusal::TooLarge);
    }
    Ok(data)
}

/// The frame inside a kept drop, if it was sealed for this machine.
pub fn open_item(me: &Identity, item: &Item) -> Option<Vec<u8>> {
    crate::sealbox::open(me, &b64().decode(&item.data).ok()?)
}

fn pickup_bytes(owner: &KeyId, nonce: &str) -> Vec<u8> {
    format!("{PICKUP_DOMAIN}{}\n{nonce}", owner.to_hex()).into_bytes()
}

/// This machine's answer to a mailbox's challenge.
pub fn pickup_sig(me: &Identity, nonce: &str) -> String {
    hex(&me.sign(&pickup_bytes(&me.key(), nonce)))
}

/// Whether `sig` is `owner`'s answer to exactly this `nonce`.
pub fn check_pickup(owner: &KeyId, nonce: &str, sig: &str) -> bool {
    sig64(sig).is_some_and(|s| verify(owner, &pickup_bytes(owner, nonce), &s))
}

/// What the owner sends on its WebSocket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToBox {
    Auth { sig: String },
    Ack { ids: Vec<String> },
    Ping,
    Wipe,
}

/// What the mailbox sends on the owner's WebSocket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FromBox {
    Challenge { nonce: String, proto: String },
    Ready,
    Mail { items: Vec<Item> },
    Error { code: String },
    Pong,
}

/// A mailbox address a profile may carry: `https://` and a host, or `http://` to this computer (a local test
/// Worker); no user, query or fragment, at most [`MAX_URL`] characters.
pub fn valid_url(s: &str) -> bool {
    let rest = if let Some(r) = s.strip_prefix("https://") {
        r
    } else if let Some(r) = s.strip_prefix("http://") {
        let host = r.split(['/', ':']).next().unwrap_or("");
        if !matches!(host, "127.0.0.1" | "localhost") {
            return false;
        }
        r
    } else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    s.len() <= MAX_URL
        && !host.is_empty()
        && !host.starts_with(':')
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'@' | b'?' | b'#' | b'\\'))
}

/// A mailbox address as the app keeps it: no trailing slash.
pub fn clean_url(s: &str) -> Option<String> {
    let t = s.trim().trim_end_matches('/');
    valid_url(t).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Identity {
        Identity::from_seed(&[n; 32])
    }

    #[test]
    fn a_list_checks_only_for_its_owner_and_its_exact_text() {
        let (bo, ana) = (id(2), id(1));
        let s = sign_list(&bo, 3, &[ana.key(), bo.key(), ana.key()], &[], 7);
        let l = check_list(&bo.key(), &s).expect("Bo's own list");
        assert_eq!(l.keys, vec![ana.key()], "sorted, deduped, never the owner");
        assert_eq!((l.ver, l.at, l.owner), (3, 7, bo.key()));
        assert_eq!(check_list(&ana.key(), &s), None, "not Ana's list");
        let forged = SignedList {
            list: s.list.replace("\"ver\":3", "\"ver\":4"),
            sig: s.sig.clone(),
        };
        assert_eq!(check_list(&bo.key(), &forged), None, "a changed list");
    }

    #[test]
    fn a_drop_is_kept_only_from_a_listed_key_with_its_own_signature() {
        let (bo, ana, cy) = (id(2), id(1), id(3));
        let list = check_list(&bo.key(), &sign_list(&bo, 1, &[ana.key()], &[], 0)).unwrap();
        let d = seal_drop(&ana, &bo.key(), b"a frame", 1_000).unwrap();
        let sealed = check_drop(&list, &d, 1_000).expect("Ana is listed");
        assert!(!sealed.windows(5).any(|w| w == b"frame"), "sealed");
        let item = Item {
            id: d.id.clone(),
            from: d.from,
            at: d.at,
            data: d.data.clone(),
        };
        assert_eq!(open_item(&bo, &item), Some(b"a frame".to_vec()));
        assert_eq!(open_item(&ana, &item), None, "only Bo opens it");
        let stranger = seal_drop(&cy, &bo.key(), b"spam", 1_000).unwrap();
        assert_eq!(
            check_drop(&list, &stranger, 1_000),
            Err(Refusal::NotAllowed)
        );
        let posing = Drop {
            from: ana.key(),
            ..stranger
        };
        assert_eq!(check_drop(&list, &posing, 1_000), Err(Refusal::BadSig));
        let late = Drop {
            at: 1_000 - AT_SKEW_MS - 1,
            ..d.clone()
        };
        assert_eq!(
            check_drop(&list, &late, 1_000),
            Err(Refusal::BadSig),
            "the time is signed"
        );
        assert_eq!(
            check_drop(&list, &d, 1_000 + AT_SKEW_MS + 1),
            Err(Refusal::BadTime)
        );
        let other_box = check_list(&cy.key(), &sign_list(&cy, 1, &[ana.key()], &[], 0)).unwrap();
        assert_eq!(
            check_drop(&other_box, &d, 1_000),
            Err(Refusal::BadSig),
            "signed for Bo's box"
        );
    }

    #[test]
    fn the_same_frame_has_the_same_drop_id() {
        assert_eq!(drop_id(b"x"), drop_id(b"x"));
        assert_ne!(drop_id(b"x"), drop_id(b"y"));
        assert_eq!(drop_id(b"x").len(), 32);
        let (ana, bo) = (id(1), id(2));
        let (a, b) = (
            seal_drop(&ana, &bo.key(), b"x", 1).unwrap(),
            seal_drop(&ana, &bo.key(), b"x", 2).unwrap(),
        );
        assert_eq!(a.id, b.id);
        assert_ne!(a.data, b.data, "sealed afresh each time");
    }

    #[test]
    fn a_pickup_answers_one_challenge() {
        let (bo, ana) = (id(2), id(1));
        let sig = pickup_sig(&bo, "n1");
        assert!(check_pickup(&bo.key(), "n1", &sig));
        assert!(
            !check_pickup(&bo.key(), "n2", &sig),
            "a replay fails a new challenge"
        );
        assert!(!check_pickup(&ana.key(), "n1", &sig), "not Ana's");
        assert!(!check_pickup(&ana.key(), "n1", &pickup_sig(&bo, "n1")));
        assert!(!check_pickup(&bo.key(), "n1", "zz"));
    }

    #[test]
    fn the_wire_shapes_match_the_worker() {
        assert_eq!(
            serde_json::to_string(&ToBox::Ack {
                ids: vec!["ab".into()]
            })
            .unwrap(),
            r#"{"t":"ack","ids":["ab"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ToBox::Ping).unwrap(),
            r#"{"t":"ping"}"#
        );
        let m: FromBox =
            serde_json::from_str(r#"{"t":"challenge","nonce":"n","proto":"seq-mailbox/1"}"#)
                .unwrap();
        assert_eq!(
            m,
            FromBox::Challenge {
                nonce: "n".into(),
                proto: PROTO.into()
            }
        );
        for c in ["no_mailbox", "not_allowed", "full", "slow_down"] {
            assert_eq!(Refusal::from_code(c).map(Refusal::code), Some(c));
        }
        assert_eq!(Refusal::from_code("nope"), None);
    }

    #[test]
    fn a_mailbox_address_is_https_or_this_computer() {
        for ok in [
            "https://sequence-mailbox.bo.workers.dev",
            "https://box.example.com/team",
            "http://127.0.0.1:8787",
            "http://localhost:9",
        ] {
            assert!(valid_url(ok), "{ok}");
        }
        for bad in [
            "http://box.example.com",
            "ftp://x",
            "https://",
            "https://u:p@x.dev",
            "https://x.dev/?a=1",
            "https://x.dev/#f",
            "https://x .dev",
            "javascript:alert(1)",
        ] {
            assert!(!valid_url(bad), "{bad}");
        }
        assert_eq!(
            clean_url(" https://b.workers.dev/ ").as_deref(),
            Some("https://b.workers.dev")
        );
        assert!(!valid_url(&format!("https://{}.dev", "a".repeat(MAX_URL))));
    }
}
