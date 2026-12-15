//! Zero-dependency UUIDv7 identity types and deterministic migration helpers.
//!
//! Layout follows RFC 9562 section 5.7 (48-bit Unix ms timestamp, 4-bit version 7,
//! 12-bit rand_a, 2-bit variant 10, 62-bit rand_b) with lock-free monotonic ordering
//! inside each millisecond.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// Validation or parsing failure for a UUID string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdError {
    reason: &'static str,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}

impl std::error::Error for IdError {}

/// A canonical 128-bit UUIDv7 identifier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UuidV7([u8; 16]);

/// Namespaced helpers for generating and validating portable Nova v2 identifiers.
pub struct Ids;

impl Ids {
    /// Generates a new monotonic RFC 9562 UUIDv7 identifier.
    pub fn new_id() -> UuidV7 {
        new_id()
    }

    /// Generates a new portable room identifier.
    pub fn room() -> RoomId {
        RoomId::new()
    }

    /// Generates a new portable pilot identifier.
    pub fn pilot() -> PilotId {
        PilotId::new()
    }

    /// Generates a new portable artifact identifier.
    pub fn artifact() -> ArtifactId {
        ArtifactId::new()
    }

    /// Generates a new portable device identifier.
    pub fn device() -> DeviceId {
        DeviceId::new()
    }
}

impl UuidV7 {
    /// Generates a fresh monotonic UUIDv7 identifier.
    pub fn now_v7() -> Self {
        new_id()
    }

    /// Returns the raw 16 bytes in big-endian network order.
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Extracts the 48-bit Unix epoch timestamp in milliseconds.
    pub fn timestamp_ms(&self) -> u64 {
        let mut buf = [0u8; 8];
        buf[2..8].copy_from_slice(&self.0[0..6]);
        u64::from_be_bytes(buf)
    }

    /// Canonical 36-character lowercase hyphenated representation (`8-4-4-4-12`).
    pub fn to_hyphenated(&self) -> String {
        let b = &self.0;
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
        )
    }

    /// 32-character lowercase hexadecimal representation without hyphens.
    /// Guaranteed to satisfy `is_ascii_alphanumeric()` for sync log keys.
    pub fn compact_hex(&self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }

    /// Parses either a 36-character hyphenated UUID or a 32-character compact hex UUID.
    pub fn parse(s: &str) -> Result<Self, IdError> {
        let hex: String = if s.len() == 36 {
            if !is_valid_uuid(s) {
                return Err(IdError {
                    reason: "invalid hyphenated UUID",
                });
            }
            s.bytes().filter(|&b| b != b'-').map(char::from).collect()
        } else if s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
            s.to_string()
        } else {
            return Err(IdError {
                reason: "expected 36-char UUID or 32-char compact hex",
            });
        };
        let mut out = [0u8; 16];
        for (i, slot) in out.iter_mut().enumerate() {
            let chunk = &hex[i * 2..i * 2 + 2];
            *slot = u8::from_str_radix(chunk, 16).map_err(|_| IdError {
                reason: "invalid hexadecimal UUID byte",
            })?;
        }
        Ok(Self(out))
    }

    /// Parses and additionally requires RFC 9562 version 7 and variant `10xx`.
    pub fn parse_v7(s: &str) -> Result<Self, IdError> {
        let id = Self::parse(s)?;
        if (id.0[6] >> 4) != 7 || (id.0[8] >> 6) != 0b10 {
            return Err(IdError {
                reason: "not a UUIDv7 value",
            });
        }
        Ok(id)
    }

    /// Returns `true` when `s` is a valid canonical 36-character hyphenated UUID string.
    pub fn is_valid_uuid(s: &str) -> bool {
        is_valid_uuid(s)
    }
}

impl fmt::Debug for UuidV7 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hyphenated())
    }
}

impl fmt::Display for UuidV7 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hyphenated())
    }
}

impl FromStr for UuidV7 {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for UuidV7 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hyphenated())
    }
}

impl<'de> Deserialize<'de> for UuidV7 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

fn entropy_seed() -> &'static [u8; 32] {
    use sha2::{Digest, Sha256};
    #[cfg(unix)]
    use std::io::Read;
    use std::sync::OnceLock;
    static SEED: OnceLock<[u8; 32]> = OnceLock::new();
    SEED.get_or_init(|| {
        #[cfg(unix)]
        let mut buf = [0u8; 32];
        #[cfg(not(unix))]
        let buf = [0u8; 32];
        #[cfg(unix)]
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(&mut buf).is_ok() {
                return buf;
            }
        }
        let mut h = Sha256::new();
        h.update(std::process::id().to_le_bytes());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        h.update(nanos.to_le_bytes());
        let stack_addr = (&buf as *const [u8; 32]) as usize;
        h.update(stack_addr.to_le_bytes());
        h.finalize().into()
    })
}

fn unix_ms_now() -> u64 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    u64::try_from(ms).unwrap_or(u64::MAX) & 0x0000_FFFF_FFFF_FFFF
}

/// Generates a new monotonic RFC 9562 UUIDv7 identifier.
pub fn new_id() -> UuidV7 {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU64, Ordering};
    static MONO_STATE: AtomicU64 = AtomicU64::new(0);

    let state = loop {
        let prev = MONO_STATE.load(Ordering::Relaxed);
        let now = unix_ms_now();
        let prev_ms = prev >> 12;
        let next = if now > prev_ms {
            now << 12
        } else {
            prev.saturating_add(1)
        };
        if MONO_STATE
            .compare_exchange_weak(prev, next, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            break next;
        }
    };

    let ts_ms = (state >> 12) & 0x0000_FFFF_FFFF_FFFF;
    let seq12 = (state & 0x0FFF) as u16;
    let ts_be = ts_ms.to_be_bytes();

    let mut h = Sha256::new();
    h.update(entropy_seed());
    h.update(state.to_le_bytes());
    let digest: [u8; 32] = h.finalize().into();

    let mut out = [0u8; 16];
    out[0..6].copy_from_slice(&ts_be[2..8]);
    out[6] = 0x70 | ((seq12 >> 8) as u8 & 0x0F);
    out[7] = (seq12 & 0xFF) as u8;
    out[8..16].copy_from_slice(&digest[0..8]);
    out[8] = (out[8] & 0x3F) | 0x80;
    UuidV7(out)
}

/// Validates a canonical 36-character hyphenated UUID (`8-4-4-4-12`).
pub fn is_valid_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// Validates a canonical 36-character hyphenated RFC 9562 UUIDv7 (`8-4-4-4-12` with version 7 and variant `10xx`).
pub fn is_valid_uuid_v7(s: &str) -> bool {
    is_valid_uuid(s) && UuidV7::parse_v7(s).is_ok()
}

fn sha_v7_bytes(ts_ms: u64, namespace: &str, key: &str) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"nova-v2-id:");
    h.update(namespace.as_bytes());
    h.update([0]);
    h.update(key.as_bytes());
    let digest: [u8; 32] = h.finalize().into();

    let ts = (ts_ms & 0x0000_FFFF_FFFF_FFFF).to_be_bytes();
    let mut out = [0u8; 16];
    out[0..6].copy_from_slice(&ts[2..8]);
    out[6] = 0x70 | (digest[0] & 0x0F);
    out[7] = digest[1];
    out[8..16].copy_from_slice(&digest[2..10]);
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

/// Generates a deterministic UUIDv7 carrying an explicit timestamp and SHA-256 derived random bits.
pub fn deterministic_v7(ts_ms: u64, namespace: &str, key: &str) -> UuidV7 {
    UuidV7(sha_v7_bytes(ts_ms, namespace, key))
}

/// Generates a deterministic v7-formatted UUID from `(namespace, key)` alone (using SHA-256 timestamp+random bits).
pub fn deterministic_uuid(namespace: &str, key: &str) -> UuidV7 {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"nova-v2-ts:");
    h.update(namespace.as_bytes());
    h.update([0]);
    h.update(key.as_bytes());
    let digest: [u8; 32] = h.finalize().into();
    let mut ts_buf = [0u8; 8];
    ts_buf[2..8].copy_from_slice(&digest[0..6]);
    let ts_ms = u64::from_be_bytes(ts_buf);
    UuidV7(sha_v7_bytes(ts_ms, namespace, key))
}

macro_rules! id_newtype {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new() -> Self {
                Self(new_id().to_hyphenated())
            }

            pub fn parse(s: &str) -> Result<Self, IdError> {
                UuidV7::parse(s).map(|u| Self(u.to_hyphenated()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn compact_hex(&self) -> Result<String, IdError> {
                UuidV7::parse(&self.0).map(|u| u.compact_hex())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse(s)
            }
        }
    };
}

id_newtype!(RoomId, "Portable UUIDv7 identifier for a room.");
id_newtype!(PilotId, "Portable UUIDv7 identifier for a Pilot.");
id_newtype!(ArtifactId, "Portable UUIDv7 identifier for an artifact.");
id_newtype!(DeviceId, "Portable UUIDv7 identifier for a machine/device.");

/// Kind of unified room backed by Schema v55 `rooms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomKind {
    CodeThread,
    Channel,
    PilotDm,
    PersonDm,
}

impl RoomKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CodeThread => "code_thread",
            Self::Channel => "channel",
            Self::PilotDm => "pilot_dm",
            Self::PersonDm => "person_dm",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "code_thread" => Some(Self::CodeThread),
            "channel" => Some(Self::Channel),
            "pilot_dm" => Some(Self::PilotDm),
            "person_dm" => Some(Self::PersonDm),
            _ => None,
        }
    }

    /// Maps a legacy `threads.kind` string into a v2 [`RoomKind`].
    pub fn from_thread_kind(kind: &str) -> Self {
        match kind {
            "channel" => Self::Channel,
            _ => Self::CodeThread,
        }
    }
}

/// Deterministic portable [`RoomId`] for migrating a legacy v54 `threads.id` row.
pub fn legacy_thread_room_id(thread_id: i64, created_at_ms: i64) -> RoomId {
    let ts = u64::try_from(created_at_ms).unwrap_or(0);
    RoomId(deterministic_v7(ts, "thread", &thread_id.to_string()).to_hyphenated())
}

/// Deterministic portable [`PilotId`] for backfilling a legacy Pilot profile without `pilot_uid`.
pub fn legacy_pilot_id(handle_or_id: &str) -> PilotId {
    PilotId(deterministic_uuid("pilot", handle_or_id).to_hyphenated())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn generated_id_matches_rfc_9562_v7_format_and_compact_hex() {
        let id = new_id();
        let bytes = id.as_bytes();
        assert_eq!(bytes[6] >> 4, 7, "version nibble must be 7");
        assert_eq!(bytes[8] >> 6, 0b10, "variant must be RFC 9562 10xx");

        let s = id.to_string();
        assert_eq!(s.len(), 36);
        assert!(
            is_valid_uuid(&s),
            "canonical UUID string should validate: {s}"
        );
        assert!(
            is_valid_uuid_v7(&s),
            "canonical UUIDv7 string should validate: {s}"
        );
        assert_eq!(s.as_bytes()[14], b'7');
        assert!(matches!(s.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(s, s.to_ascii_lowercase());

        let compact = id.compact_hex();
        assert_eq!(compact.len(), 32);
        assert!(
            compact
                .chars()
                .all(|c| c.is_ascii_alphanumeric() && !c.is_ascii_uppercase()),
            "compact_hex must be 32 lowercase alphanumeric chars: {compact}"
        );
        assert_eq!(UuidV7::parse(&compact).unwrap(), id);
        assert_eq!(UuidV7::parse(&s).unwrap(), id);
    }

    #[test]
    fn strictly_monotonic_within_same_millisecond() {
        let count = 4096usize;
        let mut ids = Vec::with_capacity(count);
        for _ in 0..count {
            ids.push(new_id());
        }
        for pair in ids.windows(2) {
            assert!(
                pair[0] < pair[1],
                "UUIDv7 must strictly increase: {} < {}",
                pair[0],
                pair[1]
            );
            assert!(pair[0].to_string() < pair[1].to_string());
            assert!(pair[0].compact_hex() < pair[1].compact_hex());
        }
    }

    #[test]
    fn unique_and_valid_across_many_threads() {
        let threads = 8usize;
        let per_thread = 500usize;
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                std::thread::spawn(move || {
                    let mut local = Vec::with_capacity(per_thread);
                    for _ in 0..per_thread {
                        local.push(new_id());
                    }
                    local
                })
            })
            .collect();

        let mut seen = HashSet::with_capacity(threads * per_thread);
        for handle in handles {
            let local = handle.join().unwrap();
            for pair in local.windows(2) {
                assert!(pair[0] < pair[1]);
            }
            for id in local {
                assert_eq!(id.as_bytes()[6] >> 4, 7);
                assert_eq!(id.as_bytes()[8] >> 6, 0b10);
                assert!(seen.insert(id), "duplicate UUIDv7 across threads: {id}");
            }
        }
        assert_eq!(seen.len(), threads * per_thread);
    }

    #[test]
    fn validation_rejects_malformed_strings() {
        assert!(!is_valid_uuid(""));
        assert!(!is_valid_uuid("not-a-uuid"));
        assert!(!is_valid_uuid("0193a8b2-0000-7000-8000-00000000000"));
        assert!(!is_valid_uuid("0193a8b2-0000-7000-8000-00000000000g"));
        assert!(!is_valid_uuid("0193a8b2000070008000000000000000"));
        assert!(!is_valid_uuid_v7("0193a8b2-0000-4000-8000-000000000000"));
        assert!(!is_valid_uuid_v7("0193a8b2-0000-7000-c000-000000000000"));
    }

    #[test]
    fn deterministic_backfill_helpers_are_stable_and_valid_v7() {
        let a = legacy_thread_room_id(42, 1_700_000_000_000);
        let b = legacy_thread_room_id(42, 1_700_000_000_000);
        let c = legacy_thread_room_id(43, 1_700_000_000_000);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(is_valid_uuid_v7(a.as_str()));
        assert_eq!(
            UuidV7::parse(a.as_str()).unwrap().timestamp_ms(),
            1_700_000_000_000
        );

        let p1 = legacy_pilot_id("scout");
        let p2 = legacy_pilot_id("scout");
        let p3 = legacy_pilot_id("sentinel");
        assert_eq!(p1, p2);
        assert_ne!(p1, p3);
        assert!(is_valid_uuid_v7(p1.as_str()));
    }

    #[test]
    fn newtypes_and_room_kind_roundtrip() {
        let rid = Ids::room();
        let pid = Ids::pilot();
        let aid = Ids::artifact();
        let did = Ids::device();
        assert!(is_valid_uuid_v7(rid.as_str()));
        assert!(is_valid_uuid_v7(pid.as_str()));
        assert!(is_valid_uuid_v7(aid.as_str()));
        assert!(is_valid_uuid_v7(did.as_str()));

        let json = serde_json::to_string(&RoomKind::PilotDm).unwrap();
        assert_eq!(json, "\"pilot_dm\"");
        assert_eq!(
            serde_json::from_str::<RoomKind>(&json).unwrap(),
            RoomKind::PilotDm
        );
        assert_eq!(RoomKind::from_thread_kind("channel"), RoomKind::Channel);
        assert_eq!(RoomKind::from_thread_kind("chat"), RoomKind::CodeThread);
    }
}
