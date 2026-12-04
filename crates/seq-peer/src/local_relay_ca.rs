//! The `local-relay-ca` feature: a debug build may trust one relay root the run gives (`IrohOptions::relay_ca_der`),
//! for a real-app proof of two profiles linking through a relay on this machine. It never compiles without debug
//! assertions, so no release build has it; `crates/seq-guards/tests/local_relay_ca.rs` compiles this file both ways.
#[cfg(all(feature = "local-relay-ca", not(debug_assertions)))]
compile_error!("seq-peer's `local-relay-ca` feature is for debug builds only: a release build never trusts a run's own relay root");

/// Named in the option's refusal, so a binary built with the feature carries it (scripts/test-switch-check.mjs).
pub const MARKER: &str = "seq-peer-local-relay-ca";
