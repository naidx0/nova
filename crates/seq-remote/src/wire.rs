//! Frames: a four-byte big-endian length, then that many bytes of JSON. The top bit of the length says the body is
//! deflated: a free public relay carries about 120 KB a second, and a thread's JSON shrinks to a fifth. The first frame
//! each way is [`Hello`] and [`Welcome`]; every later one is a JSON-RPC message, as on the desktop's own socket.
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

pub const VERSION: u32 = 2;
/// The largest frame a client may send: a prompt with pasted text. The host never allocates more for a stranger.
pub const TO_HOST: usize = 1024 * 1024;
/// The largest frame a host may send: a page of a long thread.
pub const TO_CLIENT: usize = 16 * 1024 * 1024;
/// The largest frame either way between two computers. A pasted picture is sent in parts (seq-bridge's `picture_save`),
/// so one never holds up what else the link carries.
pub const COMPUTER: usize = 16 * 1024 * 1024;
/// A hello is small, and is read before the client is known.
pub const HELLO: usize = 4 * 1024;
pub const ROSTER: usize = 128 * 1024;
const DEFLATED: u32 = 1 << 31;
/// Below this a frame goes as it is.
const DEFLATE_FROM: usize = 1024;

pub type Half = [u8; 32];

pub fn random_half() -> Result<Half, String> {
    let mut half = [0; 32];
    getrandom::fill(&mut half).map_err(|e| e.to_string())?;
    Ok(half)
}
pub fn commit(a: &Half) -> Half {
    Sha256::digest(a).into()
}

pub fn digits(host: &Half, peer: &Half, a: &Half, b: &Half) -> String {
    let hash = Sha256::new()
        .chain_update(b"nova-digits-2")
        .chain_update(host)
        .chain_update(peer)
        .chain_update(a)
        .chain_update(b)
        .finalize();
    let n = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]) % 1_000_000;
    format!("{n:06}")
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reveal {
    pub a: Half,
}

impl Reveal {
    pub fn check(
        &self,
        expected: &Half,
        host: &Half,
        peer: &Half,
        b: &Half,
    ) -> Result<String, String> {
        if &commit(&self.a) != expected {
            return Err("The digits could not be verified.".into());
        }
        Ok(digits(host, peer, &self.a, b))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Back {
    pub relay: Option<String>,
}

/// The person approves this role once. A reconnect cannot change it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Phone,
    Computer,
}

impl Role {
    fn is_phone(&self) -> bool {
        *self == Role::Phone
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Hello {
    pub v: u32,
    /// What the dialing end is. It grants nothing: a host refuses a hello that differs from the role it keeps.
    #[serde(default, skip_serializing_if = "Role::is_phone")]
    pub role: Role,
    /// What the device calls itself, shown in the list of paired devices.
    pub name: String,
    /// The code's secret, on the first connection only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<String>,
    pub commitment: Option<Half>,
    pub back: Option<Back>,
    /// A device-list exchange never opens an RPC window.
    #[serde(default)]
    pub sync: bool,
    pub leave: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Welcome {
    pub v: u32,
    /// The computer's name.
    #[serde(default)]
    pub host: String,
    /// The app version on the computer.
    #[serde(default)]
    pub version: String,
    /// What the host lets this device be. A host too old to know of computers leaves it out.
    #[serde(default, skip_serializing_if = "Role::is_phone")]
    pub role: Role,
    /// Why the host will not talk to this client. Everything else is empty then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    #[serde(default)]
    pub waiting: bool,
    pub b: Option<Half>,
    pub client: Option<String>,
    pub binding: Option<String>,
    pub removed: Option<String>,
    pub roster: Option<serde_json::Value>,
}

impl Welcome {
    pub fn refuse(why: impl Into<String>) -> Self {
        Welcome {
            v: VERSION,
            refused: Some(why.into()),
            ..Welcome::default()
        }
    }
}

/// The next frame, or `None` when the other side finished cleanly between frames. `max` bounds the body both as it
/// travels and once inflated.
pub async fn read(r: &mut RecvStream, max: usize) -> Result<Option<Vec<u8>>, String> {
    let mut len = [0u8; 4];
    let mut have = 0;
    while have < len.len() {
        match r.read(&mut len[have..]).await.map_err(|e| e.to_string())? {
            Some(n) => have += n,
            None if have == 0 => return Ok(None),
            None => return Err("the stream ended inside a frame".into()),
        }
    }
    let head = u32::from_be_bytes(len);
    let n = (head & !DEFLATED) as usize;
    if n == 0 || n > max {
        return Err(format!("a frame of {n} bytes is over the limit of {max}"));
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body).await.map_err(|e| e.to_string())?;
    unpack(head & DEFLATED != 0, body, max).map(Some)
}

pub async fn write(w: &mut SendStream, body: &[u8]) -> Result<(), String> {
    let (head, body) = pack(body)?;
    w.write_all(&head.to_be_bytes())
        .await
        .map_err(|e| e.to_string())?;
    w.write_all(&body).await.map_err(|e| e.to_string())
}

fn pack(body: &[u8]) -> Result<(u32, Cow<'_, [u8]>), String> {
    if body.len() >= DEFLATE_FROM {
        let small = miniz_oxide::deflate::compress_to_vec(body, 4);
        if small.len() < body.len() {
            return Ok((length(small.len())? | DEFLATED, Cow::Owned(small)));
        }
    }
    Ok((length(body.len())?, Cow::Borrowed(body)))
}

fn length(n: usize) -> Result<u32, String> {
    u32::try_from(n)
        .ok()
        .filter(|n| n & DEFLATED == 0)
        .ok_or_else(|| "the frame is too big".to_owned())
}

fn unpack(deflated: bool, body: Vec<u8>, max: usize) -> Result<Vec<u8>, String> {
    if !deflated {
        return Ok(body);
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(&body, max)
        .map_err(|_| "a frame did not inflate within its limit".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_checks_the_reveal_and_binds_both_identities_and_halves() {
        assert_eq!(VERSION, 2);
        let (host, peer, a, b) = ([0; 32], [1; 32], [2; 32], [3; 32]);
        let expected = "713253";
        assert_eq!(digits(&host, &peer, &a, &b), expected);
        let reveal = Reveal { a };
        assert_eq!(
            reveal.check(&commit(&a), &host, &peer, &b).unwrap(),
            expected
        );
        assert!(reveal.check(&commit(&b), &host, &peer, &b).is_err());
        assert_ne!(digits(&peer, &host, &a, &b), expected);
        assert_ne!(digits(&host, &peer, &b, &b), expected);
        assert_ne!(digits(&host, &peer, &a, &a), expected);
    }

    #[test]
    fn a_long_frame_travels_small_and_reads_back() {
        let body = r#"{"role":"assistant","text":"hello"}"#.repeat(400).into_bytes();
        let (head, sent) = pack(&body).unwrap();
        assert!(head & DEFLATED != 0 && sent.len() * 5 < body.len());
        assert_eq!(unpack(true, sent.into_owned(), TO_CLIENT).unwrap(), body);
    }

    #[test]
    fn a_short_or_dense_frame_travels_as_it_is() {
        let mut noise = vec![0u8; 4096];
        getrandom::fill(&mut noise).unwrap();
        for body in [&b"{}"[..], &noise] {
            let (head, sent) = pack(body).unwrap();
            assert_eq!((head as usize, &*sent), (body.len(), body));
        }
    }

    #[test]
    fn a_small_frame_that_inflates_past_the_limit_is_refused() {
        let body = vec![b'x'; TO_HOST + 1];
        let (head, bomb) = pack(&body).unwrap();
        assert!(head & DEFLATED != 0 && bomb.len() < TO_HOST / 100);
        assert!(unpack(true, bomb.into_owned(), TO_HOST).is_err());
    }
}
