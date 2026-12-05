//! D: a minimal self-hostable mailbox relay for project invites and accepts between two people's machines, and the
//! client [`RelayTransport`] behind [`MemberTransport`]. Plain HTTP/1.1 over std (no extra dependencies):
//!
//! - `POST /box/<box>` with a JSON body: queue it for that box (204). Body at most [`MAX_BODY`]; a box holds at most
//!   [`MAX_QUEUE`] messages.
//! - `GET /box/<box>`: take everything queued for that box and for its [`post_address`] (200, a JSON array). A
//!   `pbx_` post address is never read (404): a card gives out only that, so a friend can post but not take.
//!
//! A box id is a long random string its holder keeps; their contact card gives out its post address, so friends can
//! post to it and only the holder can read it. The relay keeps messages in memory only (for [`MSG_TTL`] at most), reads no bodies, has no accounts. Run it
//! behind TLS (docs/TEAMMATES_SERVER.md). `seqd member-relay --listen <addr>` runs it.
use crate::members::{Invite, Member, MemberTransport, NotSent};
use crate::people::Envelope;
use crate::sync::Mutex;
use crate::teammates::Teammate;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAX_BODY: usize = 256 * 1024;
pub const MAX_QUEUE: usize = 512;
/// Boxes with something queued, at most; a post to a new box past this is refused (429) so memory stays bounded.
pub const MAX_BOXES: usize = 10_000;
/// Connections handled at once; more are closed straight away.
pub const MAX_CONNS: usize = 256;
/// The request line and each header, at most (bytes); the header block at most 64 lines.
const MAX_LINE: u64 = 8 * 1024;
const MAX_HEADERS: usize = 64;

/// A message waits this long at most; older ones are dropped when the relay next looks at their box.
pub const MSG_TTL: Duration = Duration::from_secs(14 * 24 * 3600);

type Boxes = Arc<Mutex<HashMap<String, VecDeque<(Instant, String)>>>>;

/// Drop expired messages from every box, and boxes left empty.
fn sweep(b: &mut HashMap<String, VecDeque<(Instant, String)>>) {
    b.retain(|_, q| {
        q.retain(|(t, _)| t.elapsed() < MSG_TTL);
        !q.is_empty()
    });
}

fn box_ok(b: &str) -> bool {
    (16..=128).contains(&b.len())
        && b.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// Where a contact's box lives: `<relay>/box/<box>` (a card from someone who set their own relay, or hosts one) is
/// that relay and that box; a bare box id is on `mine`, the relay this person uses. Posting to the recipient's own
/// relay is what lets two friends on different relays reach each other: each polls only their own.
pub fn box_at<'a>(address: &'a str, mine: &'a str) -> (&'a str, &'a str) {
    match address.rsplit_once("/box/") {
        Some((relay, b)) if relay.starts_with("https://") || relay.starts_with("http://") => {
            (relay, b)
        }
        _ => (mine, address),
    }
}

/// The address friends post to for the box whose read secret is `secret`: `pbx_` and 40 hex of a hash of it. A card
/// gives out only this, and the relay never hands mail to a `pbx_` address, so whoever holds the card can post but not
/// take the mail. Only the holder, who knows `secret`, does (`GET /box/<secret>`).
pub fn post_address(secret: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(format!("seq-member-relay-post\0{secret}"));
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    format!("pbx_{}", &hex[..40])
}

/// A fresh box id for this person.
pub fn new_box() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(format!(
        "{:?}\0{}\0{:p}",
        std::time::SystemTime::now(),
        std::process::id(),
        &h as *const _
    ));
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let mut b = [0u8; 32];
        if f.read_exact(&mut b).is_ok() {
            h.update(b);
        }
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("box_{}", &hex[..40])
}

fn reply(s: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    // A refusal can arrive while the client is still sending (a huge header, an over-long body). Closing now would
    // RST the socket and discard this answer, so half-close the write side and drain what is in flight.
    let _ = s.shutdown(std::net::Shutdown::Write);
    let _ = s.set_read_timeout(Some(Duration::from_millis(250)));
    let mut sink = Vec::new();
    let _ = Read::by_ref(&mut *s)
        .take(MAX_BODY as u64)
        .read_to_end(&mut sink);
}

fn handle(mut s: TcpStream, boxes: Boxes) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let mut r = BufReader::new(match s.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    });
    // A line longer than MAX_LINE is cut there, so a client cannot make the relay buffer without end.
    let read_line = |r: &mut BufReader<TcpStream>, out: &mut String| -> bool {
        matches!((&mut *r).take(MAX_LINE).read_line(out), Ok(n) if n > 0) && out.ends_with('\n')
    };
    let mut line = String::new();
    if !read_line(&mut r, &mut line) {
        return;
    }
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut len = 0usize;
    for n in 0.. {
        let mut h = String::new();
        if n == MAX_HEADERS || !read_line(&mut r, &mut h) {
            return reply(
                &mut s,
                "431 Request Header Fields Too Large",
                "{\"error\":\"bad headers\"}",
            );
        }
        if h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(usize::MAX);
            }
        }
    }
    let Some(id) = path.strip_prefix("/box/").filter(|b| box_ok(b)) else {
        return reply(&mut s, "404 Not Found", "{\"error\":\"no such path\"}");
    };
    match method {
        "POST" => {
            if len > MAX_BODY {
                return reply(&mut s, "413 Payload Too Large", "{\"error\":\"too large\"}");
            }
            let mut body = vec![0u8; len];
            if r.read_exact(&mut body).is_err() {
                return reply(&mut s, "400 Bad Request", "{\"error\":\"short body\"}");
            }
            let Ok(body) = String::from_utf8(body) else {
                return reply(&mut s, "400 Bad Request", "{\"error\":\"not utf-8\"}");
            };
            // GET joins bodies into one JSON array, so one body that is not JSON would spoil the whole box.
            if crate::json_from_str::<serde::de::IgnoredAny>(&body).is_err() {
                return reply(&mut s, "400 Bad Request", "{\"error\":\"not json\"}");
            }
            let mut b = boxes.lock().unwrap_or_else(|p| p.into_inner());
            if !b.contains_key(id) && b.len() >= MAX_BOXES {
                sweep(&mut b);
            }
            if !b.contains_key(id) && b.len() >= MAX_BOXES {
                drop(b);
                return reply(
                    &mut s,
                    "429 Too Many Requests",
                    "{\"error\":\"relay full\"}",
                );
            }
            let q = b.entry(id.to_string()).or_default();
            q.retain(|(t, _)| t.elapsed() < MSG_TTL);
            if q.len() >= MAX_QUEUE {
                drop(b);
                return reply(&mut s, "429 Too Many Requests", "{\"error\":\"box full\"}");
            }
            q.push_back((Instant::now(), body));
            drop(b);
            reply(&mut s, "204 No Content", "")
        }
        "GET" if id.starts_with("pbx_") => reply(
            &mut s,
            "404 Not Found",
            "{\"error\":\"a post address cannot be read\"}",
        ),
        "GET" => {
            // The holder's secret takes what was posted to its post address, and what an older card posted to the
            // secret itself.
            let mut b = boxes.lock().unwrap_or_else(|p| p.into_inner());
            let taken: Vec<String> = [id.to_string(), post_address(id)]
                .iter()
                .flat_map(|k| b.remove(k).unwrap_or_default())
                .filter(|(t, _)| t.elapsed() < MSG_TTL)
                .map(|(_, m)| m)
                .collect();
            drop(b);
            // The bodies are JSON already: join them as an array without parsing.
            reply(&mut s, "200 OK", &format!("[{}]", taken.join(",")))
        }
        _ => reply(
            &mut s,
            "405 Method Not Allowed",
            "{\"error\":\"GET or POST\"}",
        ),
    }
}

/// Serve the relay on `listener` until the process ends (one thread per connection, at most [`MAX_CONNS`]).
pub fn serve(listener: TcpListener) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let boxes: Boxes = Arc::default();
    let live = Arc::new(AtomicUsize::new(0));
    for s in listener.incoming().flatten() {
        if live.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
            live.fetch_sub(1, Ordering::SeqCst);
            drop(s);
            continue;
        }
        let (b, live) = (boxes.clone(), live.clone());
        let spawned = std::thread::Builder::new().spawn({
            let live = live.clone();
            move || {
                handle(s, b);
                live.fetch_sub(1, Ordering::SeqCst);
            }
        });
        if spawned.is_err() {
            live.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// An HTTPS client for a relay at `https://host`: the app supplies one (seq-http-bridge::HttpsRelay), because seqd carries
/// no network crate (crates/seq-guards). The call returns the status and the body.
pub trait RelayHttp: Send + Sync {
    fn call(
        &self,
        base: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<(u16, String), String>;
}

/// Seals an envelope for one recipient's ed25519 key, and opens what was sealed for this machine's
/// key. The app supplies one (`seq_peer::sealbox::SealBoxIdentity`); seqd never holds one. With it
/// set, a post is `{"v":1,"sealed":"<hex>"}` — the relay stores only ciphertext — and a plaintext
/// envelope in the box is dropped, so a relay that serves a downgrade cannot be read.
pub trait EnvelopeSeal: Send + Sync {
    /// Seal `plain` to the recipient whose ed25519 key is `to_key_hex` (64 lowercase hex).
    fn seal(&self, to_key_hex: &str, plain: &[u8]) -> Result<Vec<u8>, String>;
    /// Open a box sealed for this machine's key; `None` on anything else.
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>>;
}

/// Lowercase hex of `b`, for the `sealed` field (this crate carries no base64).
fn to_hex(b: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push(H[(x >> 4) as usize] as char);
        s.push(H[(x & 15) as usize] as char);
    }
    s
}

/// `s` as bytes; `None` for odd length or anything but lowercase hex (the one form `to_hex` writes).
fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let v = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    s.as_bytes()
        .chunks(2)
        .map(|p| Some((v(p[0])? << 4) | v(p[1])?))
        .collect()
}

fn request(
    http: Option<&Arc<dyn RelayHttp>>,
    addr: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Result<(u16, String), String> {
    use std::net::ToSocketAddrs;
    if addr.starts_with("https://") {
        let Some(h) = http else {
            return Err(format!(
                "relay {addr} is https, and this build has no TLS client (the app has one; seqd relays over plain http only)"
            ));
        };
        return h.call(addr.trim_end_matches('/'), method, path, body);
    }
    let addr = addr
        .strip_prefix("http://")
        .unwrap_or(addr)
        .trim_end_matches('/');
    let to = addr
        .to_socket_addrs()
        .map_err(|e| format!("relay {addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("relay {addr}: no address"))?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(10))
        .map_err(|e| format!("relay {addr}: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(|e| e.to_string())?;
    // A full box is at most MAX_QUEUE bodies of MAX_BODY; never read more than that from a relay.
    let mut out = String::new();
    (&mut s)
        .take((MAX_QUEUE * (MAX_BODY + 1) + 64 * 1024) as u64)
        .read_to_string(&mut out)
        .map_err(|e| e.to_string())?;
    let status = out
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = out
        .split_once("\r\n\r\n")
        .map(|x| x.1)
        .unwrap_or("")
        .to_string();
    Ok((status, body))
}

/// Delivers through a relay at `addr` (host:port). `boxes` maps a person id to their box (from their contact card);
/// `my_box` is where replies to this person go.
pub struct RelayTransport {
    pub addr: String,
    pub my_box: String,
    pub boxes: HashMap<String, String>,
    /// The client for an `https://` address; none for plain `host:port`.
    pub http: Option<Arc<dyn RelayHttp>>,
    /// Person id -> their ed25519 key hex (from the same contact card), needed to seal for them.
    pub keys: HashMap<String, String>,
    /// Seals envelopes end to end when set (`seq_peer::sealbox::SealBoxIdentity` in the app). `None`
    /// keeps the plaintext behaviour of a local relay and tests.
    pub seal: Option<Arc<dyn EnvelopeSeal>>,
}

impl RelayTransport {
    /// Where the other side sends its answer: this box's post address, on this relay when it is an http(s) one. Never
    /// the box id, which is the read secret (H5).
    pub fn reply_address(&self) -> String {
        let post = post_address(&self.my_box);
        if self.addr.starts_with("https://") || self.addr.starts_with("http://") {
            format!("{}/box/{post}", self.addr.trim_end_matches('/'))
        } else {
            post
        }
    }

    /// Post `env` to `to`'s box. Not a contact with a box (and, sealed, a key that seals) is [`NotSent::NotAContact`]
    /// before any request; a relay that cannot be reached or answers other than 204 says so.
    fn post(&self, to: &str, env: &Envelope) -> Result<(), NotSent> {
        let to_box = self.boxes.get(to).ok_or(NotSent::NotAContact)?;
        let (addr, b) = box_at(to_box, &self.addr);
        let plain = crate::json_to_vec(env).map_err(|e| NotSent::Unreachable(e.to_string()))?;
        let body = match &self.seal {
            Some(seal) => {
                let key = self.keys.get(to).ok_or(NotSent::NotAContact)?;
                let sealed = seal.seal(key, &plain).map_err(|_| NotSent::NotAContact)?;
                format!("{{\"v\":1,\"sealed\":\"{}\"}}", to_hex(&sealed))
            }
            None => String::from_utf8_lossy(&plain).into_owned(),
        };
        match request(
            self.http.as_ref(),
            addr,
            "POST",
            &format!("/box/{b}"),
            &body,
        )
        .map_err(NotSent::Unreachable)?
        {
            (204, _) => Ok(()),
            (c, _) => Err(NotSent::Refused(c)),
        }
    }

    /// Take what is waiting in this person's box. Messages that do not parse are dropped; with
    /// `seal` set, so is everything that is not a sealed box that opens — a plaintext envelope is a
    /// downgrade and is dropped too.
    pub fn poll(&self) -> Result<Vec<Envelope>, String> {
        match request(
            self.http.as_ref(),
            &self.addr,
            "GET",
            &format!("/box/{}", self.my_box),
            "",
        )? {
            (200, b) => {
                let v: Vec<serde_json::Value> =
                    crate::json_from_str(&b).map_err(|e| e.to_string())?;
                Ok(match &self.seal {
                    Some(seal) => v
                        .iter()
                        .filter_map(|x| {
                            if x.get("v").and_then(|v| v.as_u64()) != Some(1) {
                                return None;
                            }
                            let sealed = from_hex(x.get("sealed")?.as_str()?)?;
                            crate::json_from_slice(&seal.open(&sealed)?).ok()
                        })
                        .collect(),
                    None => v
                        .into_iter()
                        .filter_map(|x| serde_json::from_value(x).ok())
                        .collect(),
                })
            }
            (c, b) => Err(format!("relay said {c}: {b}")),
        }
    }
}

impl MemberTransport for RelayTransport {
    fn send_invite(&self, invite: &Invite) -> Result<(), NotSent> {
        self.post(
            &invite.invitee,
            &Envelope::Invite {
                invite: invite.clone(),
                from_box: self.reply_address(),
            },
        )
    }
    fn send_accept(
        &self,
        invite: &Invite,
        member: &Member,
        agents: &[Teammate],
    ) -> Result<(), String> {
        self.post(
            &invite.invited_by,
            &Envelope::Accept {
                invite: invite.clone(),
                member: member.clone(),
                agents: agents.to_vec(),
            },
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// H5: the card's post address can be posted to and never read; the holder's secret reads it, and also what an
    /// older card posted to the secret itself.
    #[test]
    fn only_the_box_secret_takes_the_mail() {
        use std::io::{Read, Write};
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || serve(l));
        let call = |method: &str, id: &str, body: &str| {
            let mut c = TcpStream::connect(at).unwrap();
            write!(
                c,
                "{method} /box/{id} HTTP/1.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        // The vector deploy/member-relay/worker.js `postAddress` gives too (Web Crypto SHA-256), so both relays agree.
        assert_eq!(
            post_address("box_0123456789abcdef0123456789abcdef01234567"),
            "pbx_7c35b4bd509e1cb4774ca66ed8271ac483f4d975"
        );
        let secret = new_box();
        let post = post_address(&secret);
        assert!(post.starts_with("pbx_") && post.len() == 44 && !post.contains(&secret[4..]));
        assert!(call("POST", &post, "{\"n\":1}").starts_with("HTTP/1.1 204"));
        assert!(call("POST", &secret, "{\"n\":0}").starts_with("HTTP/1.1 204"));
        let thief = call("GET", &post, "");
        assert!(thief.starts_with("HTTP/1.1 404"), "{thief}");
        let got = call("GET", &secret, "");
        assert!(got.ends_with("[{\"n\":0},{\"n\":1}]"), "{got}");
        assert!(call("GET", &secret, "").ends_with("[]"), "taken once");
    }

    #[test]
    fn a_box_on_a_relay_is_posted_there_and_a_bare_box_on_mine() {
        let mine = "https://mine.example";
        assert_eq!(box_at("box_ab", mine), (mine, "box_ab"));
        assert_eq!(
            box_at("https://theirs.example/box/box_ab", mine),
            ("https://theirs.example", "box_ab")
        );
        assert_eq!(
            box_at("http://127.0.0.1:9/box/box_ab", mine),
            ("http://127.0.0.1:9", "box_ab")
        );
        // Not a relay address: the whole string is the box (the relay refuses it as no such path).
        assert_eq!(
            box_at("ftp://x/box/box_ab", mine),
            (mine, "ftp://x/box/box_ab")
        );
    }
    use crate::members::Role;

    /// A relay in memory: POST bodies are kept for the test to read, GET answers come from a queue.
    #[derive(Default)]
    struct Fake {
        posts: Mutex<Vec<String>>,
        gets: Mutex<VecDeque<String>>,
    }
    impl RelayHttp for Fake {
        fn call(
            &self,
            _base: &str,
            method: &str,
            _path: &str,
            body: &str,
        ) -> Result<(u16, String), String> {
            if method == "POST" {
                self.posts.lock().unwrap().push(body.into());
                return Ok((204, String::new()));
            }
            Ok((
                200,
                self.gets
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_else(|| "[]".into()),
            ))
        }
    }

    /// A stand-in seal (core cannot depend on seq-peer): a marker byte plus the plaintext reversed,
    /// so the wire holds no envelope text and `open` undoes it only while the marker is intact.
    struct Flip;
    impl EnvelopeSeal for Flip {
        fn seal(&self, to_key_hex: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
            match to_key_hex.len() == 64 {
                true => Ok([vec![0x5E], plain.iter().rev().copied().collect()].concat()),
                false => Err("no usable key".into()),
            }
        }
        fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
            let (m, rest) = sealed.split_first()?;
            (*m == 0x5E).then(|| rest.iter().rev().copied().collect())
        }
    }

    fn invite(code: &str) -> Invite {
        Invite {
            code: code.into(),
            project: "p".into(),
            invitee: "kim".into(),
            role: Role::Member,
            invited_by: "max".into(),
            state: "pending".into(),
            created_at: 1,
            expires_at: 2,
            accepted_by: None,
        }
    }

    fn transport(
        seal: Option<Arc<dyn EnvelopeSeal>>,
        keys: &[String],
        http: Arc<Fake>,
    ) -> RelayTransport {
        RelayTransport {
            addr: "https://r".into(),
            my_box: "mybox0123456789abcd".into(),
            boxes: HashMap::from([("kim".to_string(), "kimbox0123456789abcd".to_string())]),
            keys: keys
                .iter()
                .map(|k| ("kim".to_string(), k.clone()))
                .collect(),
            http: Some(http),
            seal,
        }
    }

    #[test]
    fn a_sealed_post_is_ciphertext_and_poll_opens_only_what_was_sealed() {
        let http = Arc::new(Fake::default());
        let key = "ab".repeat(32);
        let t = transport(Some(Arc::new(Flip)), &[key], http.clone());
        t.send_invite(&invite("inv_c0de")).unwrap();
        let post = http.posts.lock().unwrap()[0].clone();
        assert!(post.starts_with("{\"v\":1,\"sealed\":\""), "{post}");
        assert!(
            !post.contains("inv_c0de") && !post.contains("kind"),
            "no envelope text on the wire: {post}"
        );
        // Back it comes and opens; a plaintext envelope beside it — a relay serving a downgrade — is dropped.
        let plain = crate::json_to_string(&Envelope::Invite {
            invite: invite("inv_plain"),
            from_box: "x".into(),
        })
        .unwrap();
        http.gets
            .lock()
            .unwrap()
            .push_back(format!("[{plain},{post}]"));
        let got = t.poll().unwrap();
        assert_eq!(got.len(), 1, "only the sealed one opened");
        let Envelope::Invite { invite, .. } = &got[0] else {
            panic!("{got:?}")
        };
        assert_eq!(invite.code, "inv_c0de");
        // A "sealed" that does not open, and a box whose v is not 1, are dropped too.
        for get in [
            "[{\"v\":1,\"sealed\":\"00\"}]",
            "[{\"v\":2,\"sealed\":\"5e00\"}]",
            "[{\"sealed\":\"5e00\"}]",
        ] {
            http.gets.lock().unwrap().push_back(get.into());
            assert!(t.poll().unwrap().is_empty(), "{get}");
        }
    }

    #[test]
    fn sealing_to_someone_with_no_key_is_an_error_and_nothing_is_posted() {
        let http = Arc::new(Fake::default());
        let t = transport(Some(Arc::new(Flip)), &[], http.clone());
        let e = t.send_invite(&invite("c")).unwrap_err();
        assert_eq!(e, NotSent::NotAContact);
        assert!(
            http.posts.lock().unwrap().is_empty(),
            "no plaintext fallback"
        );
    }

    #[test]
    fn without_a_seal_envelopes_are_plaintext_as_before() {
        let http = Arc::new(Fake::default());
        let t = transport(None, &[], http.clone());
        t.send_invite(&invite("inv_plain")).unwrap();
        let post = http.posts.lock().unwrap()[0].clone();
        assert!(post.contains("inv_plain"), "{post}");
        // The invite says where to answer: the post address on this relay, never the box secret.
        assert!(!post.contains("mybox0123456789abcd"), "{post}");
        assert!(
            post.contains(&format!(
                "https://r/box/{}",
                post_address("mybox0123456789abcd")
            )),
            "{post}"
        );
        http.gets.lock().unwrap().push_back(format!("[{post}]"));
        assert_eq!(t.poll().unwrap().len(), 1, "a plaintext envelope parses");
    }
}
