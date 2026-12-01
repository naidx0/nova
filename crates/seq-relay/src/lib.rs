//! seq-relay: a tiny WebSocket relay that lets two machines behind NAT reach each other for a Sequence peer chat.
//!
//! It forwards opaque, already signed envelopes inside a room, to one key or to everyone else in the room. For a
//! key that is offline it keeps a bounded, expiring blind mailbox of the sealed envelopes it cannot read, paid
//! out on that key's next join; it stores nothing else, parses nothing it forwards, and knows no accounts. A connection proves it holds its key by signing a fresh challenge, so a frame addressed to a key reaches
//! only that key's holder. What the relay can see: room ids, keys, timing and sizes. The envelopes it forwards are
//! sealed end to end between the two machines (`seq_peer::seal`), so it cannot read them. Self-host it; put TLS in
//! front of it.
pub mod proto;
pub mod server;

pub use server::{serve, Config};
