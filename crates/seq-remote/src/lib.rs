//! Nova on a phone or in a browser.
//!
//! In plain words: the computer that runs the threads opens one iroh endpoint with a key of its own. A phone scans a
//! code that names that key, dials it, and gets one stream that carries the desktop's own JSON-RPC. The connection is
//! QUIC with TLS 1.3 between the two keys, so a relay in the middle moves ciphertext and never reads a word. No server
//! of Nova's own is involved and nobody signs up for anything.
//!
//! Who may connect: a key the person paired. A code works once and for ten minutes ([`pairing`]); the TLS handshake
//! proves the phone holds its key, so the key alone names it afterwards. What a paired phone may ask for is the
//! bridge's list (crates/seq-bridge/src/remote.rs), not this crate's.
//!
//! What a relay and n0's address lookup can see: both ends' IP addresses, these two keys, when they talk and how much.
//! The host key is used for nothing else, so it does not tie to the person's machine key.
pub mod pairing;
pub mod ticket;
#[cfg(target_family = "wasm")]
mod web;
pub mod wire;

pub use iroh;
pub use ticket::Ticket;

use iroh::endpoint::{presets, Builder, Connection, RecvStream, SendStream};
use iroh::{address_lookup, Endpoint, EndpointAddr, RelayMode, SecretKey};
use n0_future::time::{timeout, Duration};
use wire::{read, write, Hello, Welcome, HELLO};

pub const ALPN: &[u8] = b"nova-remote/1";
const DIAL: Duration = Duration::from_secs(20);

/// A phone's end: public relays, and n0's address lookup to find the relay the host is on now.
pub fn client(key: SecretKey) -> Builder {
    Endpoint::builder(presets::Minimal)
        .secret_key(key)
        .relay_mode(RelayMode::Default)
        .address_lookup(address_lookup::PkarrResolver::n0_dns())
}

/// The computer's end. It publishes which relay it is on, never its own addresses, so a phone paired at home still
/// finds a laptop that moved.
#[cfg(not(target_family = "wasm"))]
pub fn host(key: SecretKey) -> Builder {
    Endpoint::builder(presets::Minimal)
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(RelayMode::Default)
        .address_lookup(
            address_lookup::PkarrPublisher::n0_dns()
                .addr_filter(address_lookup::AddrFilter::relay_only()),
        )
}

/// A stream to the host, greeted and answered.
pub struct Link {
    pub conn: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
    pub welcome: Welcome,
}

/// Dial the host and say hello. The host's refusal is the error, as a sentence a person can act on.
pub async fn dial(ep: &Endpoint, host: EndpointAddr, hello: &Hello) -> Result<Link, String> {
    let conn = timeout(DIAL, ep.connect(host, ALPN))
        .await
        .map_err(|_| UNREACHABLE.to_owned())?
        .map_err(|_| UNREACHABLE.to_owned())?;
    let greet = async {
        let (mut send, mut recv) = conn.open_bi().await.ok()?;
        let hello = serde_json::to_vec(hello).ok()?;
        write(&mut send, &hello).await.ok()?;
        let reply = read(&mut recv, HELLO).await.ok()??;
        Some((send, recv, serde_json::from_slice::<Welcome>(&reply).ok()?))
    };
    let (send, recv, welcome) = timeout(DIAL, greet)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| UNREACHABLE.to_owned())?;
    if let Some(why) = &welcome.refused {
        return Err(why.clone());
    }
    Ok(Link {
        conn,
        send,
        recv,
        welcome,
    })
}

pub const UNREACHABLE: &str =
    "Your computer did not answer. Check that it is awake, online and has phone access on.";
