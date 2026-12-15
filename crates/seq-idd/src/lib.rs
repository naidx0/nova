//! seq-idd: the Sequence account registry as a self-hostable service (the same posture as `seq-relay`: plain
//! listener on loopback, a TLS proxy in front, nothing exposed by default). It answers the account calls in
//! `seq-id` over one JSON document per request: ask for a sign-in code, finish a sign-in, register a machine's
//! attestation, list machines, admit, revoke, sign out everywhere.
//!
//! It is a coordination service, never a data service: it stores persons, hashed session tokens and public
//! machine keys — no private key, no message, no credential. Bearer session tokens authorize calls; a token
//! admits a new machine only when the session is bound to an already-active one, so the database alone (or a
//! stolen token) cannot grow a fleet.
//!
//! `seq-idd [--listen 127.0.0.1:7879] [--store seq-id.db] [--mail sendmail|log] [--sendmail PATH]
//!          [--google-client-id ID]`
pub mod claims;
pub mod github;
pub mod mail;
pub mod server;

pub use server::{serve, App};

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    // Direct, not through `Value`: a derived parse refuses a member named twice (RFC 7519 §4), and this
    // server is not part of the app binary, so the size reason for the `Value` route does not apply.
    serde_json::from_slice(b)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_slice(s.as_bytes())
}
