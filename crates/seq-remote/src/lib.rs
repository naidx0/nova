//! Nova on a phone, in a browser or on the person's other computer.
//!
//! In plain words: the computer that runs the threads opens one iroh endpoint with a key of its own. A phone scans a
//! code that names that key, dials it, and gets one stream that carries the desktop's own JSON-RPC. The connection is
//! QUIC with TLS 1.3 between the two keys, so a relay in the middle moves ciphertext and never reads a word. No server
//! of Nova's own is involved and nobody signs up for anything.
//!
//! Who may connect: a key the person paired. A code works once and for ten minutes ([`pairing`]); the TLS handshake
//! proves the phone holds its key, so the key alone names it afterwards. What a paired phone may ask for is the
//! bridge's list (crates/seq-bridge/src/phone.rs), not this crate's. A second computer dials with [`client`] too, and
//! the code it was given made it a [`wire::Role::Computer`].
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
use wire::{read, write, Hello, Role, Welcome, VERSION};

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
        .address_lookup(address_lookup::PkarrResolver::n0_dns())
        .alpns(vec![ALPN.to_vec()])
        .transport_config(
            iroh::endpoint::QuicTransportConfig::builder()
                .max_concurrent_bidi_streams(1u32.into())
                .max_concurrent_uni_streams(0u32.into())
                .datagram_receive_buffer_size(None)
                .datagram_send_buffer_size(0)
                .receive_window((3u32 * 1024 * 1024).into())
                .build(),
        )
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
    pub digits: Option<String>,
    /// The name of this pairing, which the host saves with the device.
    pub binding: Option<String>,
}

/// How a device closes a link its person cancelled, so a host that already allowed it forgets it.
pub const CANCELLED: u32 = 499;

/// Dial the host and say hello. The host's refusal is the error, as a sentence a person can act on.
pub async fn dial(ep: &Endpoint, host: EndpointAddr, hello: &Hello) -> Result<Link, String> {
    let host_key = host.id;
    let a = hello
        .pair
        .as_ref()
        .map(|_| wire::random_half())
        .transpose()?;
    let mut request = hello.clone();
    request.commitment = a.as_ref().map(wire::commit);
    let conn = timeout(DIAL, ep.connect(host, ALPN))
        .await
        .map_err(|_| UNREACHABLE.to_owned())?
        .map_err(|_| UNREACHABLE.to_owned())?;
    let greet = async {
        let (mut send, mut recv) = conn.open_bi().await.ok()?;
        let hello = serde_json::to_vec(&request).ok()?;
        write(&mut send, &hello).await.ok()?;
        let reply = read(
            &mut recv,
            if request.sync {
                wire::ROSTER
            } else {
                64 * 1024
            },
        )
        .await
        .ok()??;
        Some((send, recv, serde_json::from_slice::<Welcome>(&reply).ok()?))
    };
    let (mut send, recv, welcome) = timeout(DIAL, greet)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| UNREACHABLE.to_owned())?;
    if let Some(why) = &welcome.refused {
        return Err(why.clone());
    }
    if let Some(why) = mismatch(hello, &welcome) {
        conn.close(400u32.into(), b"version");
        return Err(why.to_owned());
    }
    if welcome.waiting != a.is_some() {
        return Err("This computer did not confirm the link.".into());
    }
    let digits = if let Some(a) = a {
        let b = welcome
            .b
            .ok_or("The computer did not send its digits challenge.")?;
        let proof = serde_json::to_vec(&wire::Reveal { a }).map_err(|e| e.to_string())?;
        timeout(DIAL, write(&mut send, &proof))
            .await
            .map_err(|_| UNREACHABLE)??;
        Some(wire::digits(
            host_key.as_bytes(),
            ep.id().as_bytes(),
            &a,
            &b,
        ))
    } else {
        None
    };
    Ok(Link {
        digits,
        binding: request.commitment.map(|c| ticket::hex(&c)),
        conn,
        send,
        recv,
        welcome,
    })
}

pub async fn finish(recv: &mut RecvStream, role: Role) -> Result<Welcome, String> {
    let bytes = timeout(Duration::from_secs(610), read(recv, wire::ROSTER))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .ok_or(UNREACHABLE)?;
    let reply: Welcome = serde_json::from_slice(&bytes).map_err(|_| UNREACHABLE)?;
    if let Some(why) = reply.refused {
        return Err(why);
    }
    if reply.waiting || reply.role != role || reply.v != VERSION {
        return Err("The computer did not confirm the link.".into());
    }
    Ok(reply)
}

/// Why this end will not go on with a host that let it in.
fn mismatch(hello: &Hello, welcome: &Welcome) -> Option<&'static str> {
    if welcome.v > VERSION {
        Some("That computer runs a newer Nova than this one can talk to. Update Nova here.")
    } else if welcome.v < VERSION || (hello.role == Role::Computer && welcome.role == Role::Phone) {
        Some("That computer runs an older Nova than this one can talk to. Update Nova there.")
    } else if hello.role != welcome.role {
        Some("That link is for a different kind of device.")
    } else {
        None
    }
}

pub const UNREACHABLE: &str =
    "Your computer did not answer. Check that it is awake, online and has phone access on.";

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_host_only_buffers_its_one_rpc_stream() {
        let local = |b: Builder| {
            b.clear_address_lookup()
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .unwrap()
        };
        let server = local(host(SecretKey::from_bytes(&[1; 32])))
            .bind()
            .await
            .unwrap();
        let ep = local(Endpoint::builder(presets::Minimal))
            .bind()
            .await
            .unwrap();
        let addr = EndpointAddr::new(server.id()).with_ip_addr(server.bound_sockets()[0]);
        let (c, _incoming) = tokio::join!(ep.connect(addr, ALPN), async {
            server.accept().await.unwrap().await.unwrap()
        });
        let c = c.unwrap();
        let mut streams = Vec::new();
        for _ in 0..8 {
            let Ok(Ok((mut send, recv))) = timeout(Duration::from_millis(200), c.open_bi()).await
            else {
                break;
            };
            send.write_all(&[0; 16384]).await.unwrap();
            streams.push((send, recv));
        }
        assert_eq!(streams.len(), 1, "simultaneous streams accepting 16 KiB");
        assert!(timeout(Duration::from_millis(200), c.open_uni())
            .await
            .is_err());
        assert!(c.max_datagram_size().is_none());
    }

    #[test]
    fn a_host_of_another_version_says_which_end_to_update() {
        let hello = |role| Hello {
            role,
            ..Hello::default()
        };
        let host = |v, role| Welcome {
            v,
            role,
            ..Welcome::default()
        };
        let says = |role, w| mismatch(&hello(role), &w).unwrap_or_default();
        assert!(says(Role::Phone, host(VERSION + 1, Role::Phone)).contains("Update Nova here"));
        assert!(says(Role::Phone, host(VERSION - 1, Role::Phone)).contains("Update Nova there"));
        // A host that does not know of computers would give this one a phone's calls.
        assert!(says(Role::Computer, host(VERSION, Role::Phone)).contains("Update Nova there"));
        assert_eq!(says(Role::Computer, host(VERSION, Role::Computer)), "");
        assert_eq!(says(Role::Phone, host(VERSION, Role::Phone)), "");
        // A phone must also reject a welcome for a different role.
        assert!(!says(Role::Phone, host(VERSION, Role::Computer)).is_empty());
    }

    #[test]
    fn a_phone_and_a_host_without_roles_still_talk() {
        let old: Hello = serde_json::from_str(r#"{"v":1,"name":"Pocket"}"#).unwrap();
        assert_eq!(old.role, Role::Phone);
        assert!(!serde_json::to_string(&old).unwrap().contains("role"));
        assert!(serde_json::from_str::<Hello>(r#"{"v":1,"name":"x","role":"owner"}"#).is_err());
    }
}
