//! End-to-end sealing between two machines (slice 5).
//!
//! In plain words: the relay passes messages between computers, and it must not be able to read them. Every frame a
//! session sends is sealed for exactly one other machine before it reaches a transport, and only that machine opens
//! it. The relay (whoever runs it, or breaks into it) sees which machine keys talk, when and how much, never what.
//!
//! How, with standard pieces only:
//! - Each pair of machines agrees a fresh session with an ephemeral X25519 exchange, authenticated by their machine
//!   keys: each side signs both ephemeral keys and the other side's identity with its ed25519 machine key (a signed
//!   Diffie-Hellman). The machine key only ever signs. Traffic recorded today stays sealed if a machine key leaks
//!   later (forward secrecy), and a replayed handshake gives an attacker nothing: while its session stands the
//!   answer sent again is the one that already went over the wire, and it never replaces a newer session.
//! - A handshake with no answer yet is sent again as it was, never replaced: the other machine may have answered it
//!   and sealed frames under that session already, and the answer, read late, still opens them. That machine answers
//!   the same handshake again with the same answer while its session stands, and anew once a reset ended it, until a
//!   newer session with that machine is agreed. A session that opened a frame was agreed on both sides: its handshake
//!   is done, and no reset brings it back.
//! - Frames are sealed with XChaCha20-Poly1305 under one key per direction (HKDF-SHA256 over the exchange), with a
//!   random 24-byte nonce and the header (sender, recipient, session, counter) as associated data.
//! - Replay protection by sequence: each frame carries a counter and the receiver keeps a window of the last 1024,
//!   refusing a repeat or anything older. A frame for a session the receiver does not have (it restarted) is answered
//!   with a signed reset; the sender agrees a new session, and the sessions above resend what was lost.
//! - Anything that is not sealed for this machine, by the machine it says it is from, is dropped (fail closed).
//!
//! In a chat every frame goes member to host or host to member, so pairwise sessions are all there is: the host opens
//! a member's frame, checks it, and seals it again for each member it fans out to. A member who was removed holds no
//! key to anyone else's session and is sent nothing new.
use crate::guard::Bucket;
use crate::id::{verify, Identity, KeyId};
use crate::transport::{LinkEvent, LinkStatus, Received, Route, Transport, TransportError};
use crate::wire::MAX_ENVELOPE_BYTES;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use curve25519_dalek::montgomery::MontgomeryPoint;
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// What a sealed frame starts with on the wire (then standard base64).
pub const PREFIX: &str = "s1.";
const V: u8 = 1;
const K_INIT: u8 = 1;
const K_ACCEPT: u8 = 2;
const K_DATA: u8 = 3;
const K_RESET: u8 = 4;
/// Version, kind, sender and recipient keys.
const HEAD: usize = 2 + 32 + 32;
const INIT_LEN: usize = HEAD + 32 + 16 + 64;
const ACCEPT_LEN: usize = HEAD + 32 + 32 + 64;
const RESET_LEN: usize = HEAD + 8 + 64;
/// A data frame's header: session id, counter, nonce.
const DATA_HEAD: usize = HEAD + 8 + 8 + 24;
/// Bytes a sealed data frame adds before base64: its header and the tag.
pub const OVERHEAD: usize = DATA_HEAD + 16;
/// The largest sealed frame: an envelope of [`MAX_ENVELOPE_BYTES`], sealed and base64 encoded.
pub const MAX_SEALED_BYTES: usize = PREFIX.len() + (MAX_ENVELOPE_BYTES + OVERHEAD).div_ceil(3) * 4;
/// Counters remembered per session for replay protection.
pub const WINDOW: u64 = 1024;
/// Frames, and bytes, waiting for a handshake toward one machine before `send` says `Full`.
pub const QUEUE: usize = 256;
pub const QUEUE_BYTES: usize = 4 * 1024 * 1024;
/// A handshake without an answer is started again after this long (while frames wait).
pub const INIT_RETRY: Duration = Duration::from_millis(500);
/// Machines with a session at once; the least recently used idle one goes first.
pub const MAX_LINKS: usize = 512;
const SEEN_INITS: usize = 32;
const INIT_DOMAIN: &[u8] = b"seq-peer/v1/seal-init\n";
const ACCEPT_DOMAIN: &[u8] = b"seq-peer/v1/seal-accept\n";
const RESET_DOMAIN: &[u8] = b"seq-peer/v1/seal-reset\n";
const KDF_SALT: &[u8] = b"seq-peer/v1/seal";
const KDF_INFO: &[u8] = b"seq-peer/v1/seal keys\n";
const SID_DOMAIN: &[u8] = b"seq-peer/v1/seal sid\n";

fn encode(b: &[u8]) -> Vec<u8> {
    let mut s = PREFIX.to_string();
    base64::engine::general_purpose::STANDARD.encode_string(b, &mut s);
    s.into_bytes()
}

fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_SEALED_BYTES {
        return None;
    }
    let rest = bytes.strip_prefix(PREFIX.as_bytes())?;
    base64::engine::general_purpose::STANDARD.decode(rest).ok()
}

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).ok()?;
    Some(b)
}

fn arr<const N: usize>(b: &[u8]) -> [u8; N] {
    let mut a = [0u8; N];
    a.copy_from_slice(&b[..N]);
    a
}

fn head(kind: u8, from: &KeyId, to: &KeyId) -> Vec<u8> {
    let mut b = Vec::with_capacity(DATA_HEAD);
    b.push(V);
    b.push(kind);
    b.extend_from_slice(&from.0);
    b.extend_from_slice(&to.0);
    b
}

/// The counters seen in one session: everything up to `top` that is older than the window is refused.
#[derive(Debug, Clone)]
struct Window {
    top: u64,
    bits: [u64; (WINDOW / 64) as usize],
}

impl Window {
    fn new() -> Window {
        Window {
            top: 0,
            bits: [0; (WINDOW / 64) as usize],
        }
    }

    fn slot(c: u64) -> (usize, u64) {
        let i = (c % WINDOW) as usize;
        (i / 64, 1u64 << (i % 64))
    }

    /// `c` has not been seen and is not too old.
    fn fresh(&self, c: u64) -> bool {
        if c == 0 {
            return false;
        }
        if c > self.top {
            return true;
        }
        if self.top - c >= WINDOW {
            return false;
        }
        let (w, m) = Window::slot(c);
        self.bits[w] & m == 0
    }

    fn mark(&mut self, c: u64) {
        if c > self.top {
            if c - self.top >= WINDOW {
                self.bits = [0; (WINDOW / 64) as usize];
            } else {
                for x in self.top + 1..=c {
                    let (w, m) = Window::slot(x);
                    self.bits[w] &= !m;
                }
            }
            self.top = c;
        }
        let (w, m) = Window::slot(c);
        self.bits[w] |= m;
    }
}

struct Session {
    sid: [u8; 8],
    tx: XChaCha20Poly1305,
    rx: XChaCha20Poly1305,
    ctr: u64,
    window: Window,
}

/// Session keys from the exchange; both sides compute the same, each with its own direction to send in.
fn derive(
    initiator: &KeyId,
    responder: &KeyId,
    ei: &[u8; 32],
    er: &[u8; 32],
    shared: &[u8; 32],
    i_started: bool,
) -> Session {
    let info = [KDF_INFO, &initiator.0, &responder.0, ei, er].concat();
    let hk = Hkdf::<Sha256>::new(Some(KDF_SALT), shared);
    let mut okm = [0u8; 64];
    hk.expand(&info, &mut okm)
        .expect("64 bytes is a valid HKDF-SHA256 output");
    let i2r = XChaCha20Poly1305::new(Key::from_slice(&okm[..32]));
    let r2i = XChaCha20Poly1305::new(Key::from_slice(&okm[32..]));
    okm.fill(0);
    let sid = arr::<8>(&Sha256::digest([SID_DOMAIN, ei, er].concat()));
    let (tx, rx) = if i_started { (i2r, r2i) } else { (r2i, i2r) };
    Session {
        sid,
        tx,
        rx,
        ctr: 0,
        window: Window::new(),
    }
}

/// X25519 of a secret and a public key; `None` for a public key that gives no secret (small order).
fn dh(secret: &[u8; 32], public: &[u8; 32]) -> Option<[u8; 32]> {
    let s = MontgomeryPoint(*public).mul_clamped(*secret).to_bytes();
    (s != [0u8; 32]).then_some(s)
}

struct Started {
    secret: [u8; 32],
    public: [u8; 32],
    at: Instant,
    /// The handshake as sent, to send again as it was (876).
    init: Vec<u8>,
}

impl Drop for Started {
    fn drop(&mut self) {
        self.secret.fill(0);
    }
}

#[derive(Default)]
struct Link {
    cur: Option<Session>,
    /// The session before the current one, still opened for frames in flight.
    prev: Option<Session>,
    /// This machine's handshake waiting for an answer.
    started: Option<Started>,
    queue: VecDeque<Vec<u8>>,
    queued: usize,
    seen: VecDeque<[u8; 16]>,
    /// The handshake the current session answered (its nonce), that session's id and the answer as sent.
    answered: Option<([u8; 16], [u8; 8], Vec<u8>)>,
    /// A handshake whose session a reset ended: answered anew once, until a newer session with this machine stands.
    reopen: Option<[u8; 16]>,
    used: u64,
}

/// What the sealing layer did, for tests and diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SealStats {
    pub sealed: u64,
    pub opened: u64,
    /// Frames refused: not sealed, not for this machine, a bad tag, a repeat, an unknown session, a bad handshake.
    pub dropped: u64,
    pub handshakes: u64,
    pub resets: u64,
}

/// A transport that seals every frame for its one recipient and opens only frames sealed for this machine.
pub struct Sealed<T: Transport> {
    inner: T,
    id: Identity,
    links: HashMap<KeyId, Link>,
    out: VecDeque<Received>,
    stats: SealStats,
    limits: Bucket,
    start: Instant,
    clock: u64,
}

impl<T: Transport> Sealed<T> {
    pub fn new(inner: T, id: Identity) -> Sealed<T> {
        Sealed {
            inner,
            id,
            links: HashMap::new(),
            out: VecDeque::new(),
            stats: SealStats::default(),
            limits: Bucket::new(8, 2),
            start: Instant::now(),
            clock: 0,
        }
    }

    pub fn inner(&self) -> &T {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    pub fn stats(&self) -> SealStats {
        self.stats
    }

    /// A session with `peer` is in place.
    pub fn has_session(&self, peer: &KeyId) -> bool {
        self.links.get(peer).is_some_and(|l| l.cur.is_some())
    }

    fn now_ms(&self) -> i64 {
        self.start.elapsed().as_millis() as i64
    }

    /// Tests: `d` passes on this machine's clock with nothing read or sent meanwhile.
    #[cfg(test)]
    fn later(&mut self, d: Duration) {
        self.start = self.start.checked_sub(d).expect("a clock that far back");
        for s in self.links.values_mut().filter_map(|l| l.started.as_mut()) {
            s.at = s.at.checked_sub(d).expect("a clock that far back");
        }
    }

    fn link(&mut self, k: KeyId) -> &mut Link {
        self.clock += 1;
        if !self.links.contains_key(&k) && self.links.len() >= MAX_LINKS {
            let idle = self
                .links
                .iter()
                .filter(|(_, l)| l.queue.is_empty())
                .min_by_key(|(_, l)| l.used)
                .map(|(k, _)| *k);
            if let Some(old) = idle {
                self.links.remove(&old);
            }
        }
        let clock = self.clock;
        let l = self.links.entry(k).or_default();
        l.used = clock;
        l
    }

    fn drop_frame(&mut self) {
        self.stats.dropped += 1;
    }

    /// Send the handshake that waits for an answer from `to` again as it was, or start one.
    fn handshake(&mut self, to: KeyId) -> Result<(), TransportError> {
        let waiting =
            (self.links.get(&to).and_then(|l| l.started.as_ref())).map(|s| s.init.clone());
        let Some(init) = waiting else {
            return self.send_init(to);
        };
        self.inner.send(&Route::Peer(to), init)?;
        if let Some(s) = self.link(to).started.as_mut() {
            s.at = Instant::now();
        }
        Ok(())
    }

    /// Start a handshake with `to`.
    fn send_init(&mut self, to: KeyId) -> Result<(), TransportError> {
        let secret: [u8; 32] = random().ok_or(TransportError::Closed)?;
        let nonce: [u8; 16] = random().ok_or(TransportError::Closed)?;
        let public = MontgomeryPoint::mul_base_clamped(secret).to_bytes();
        let me = self.id.key();
        let sig = self
            .id
            .sign(&[INIT_DOMAIN, &to.0, &public, &nonce].concat());
        let mut b = head(K_INIT, &me, &to);
        b.extend_from_slice(&public);
        b.extend_from_slice(&nonce);
        b.extend_from_slice(&sig);
        let started = Started {
            secret,
            public,
            at: Instant::now(),
            init: encode(&b),
        };
        self.inner.send(&Route::Peer(to), started.init.clone())?;
        self.link(to).started = Some(started);
        self.stats.handshakes += 1;
        Ok(())
    }

    fn seal_data(&mut self, to: KeyId, plain: &[u8]) -> Option<Vec<u8>> {
        let me = self.id.key();
        let nonce: [u8; 24] = random()?;
        let s = self.links.get_mut(&to)?.cur.as_mut()?;
        s.ctr += 1;
        let mut b = head(K_DATA, &me, &to);
        b.extend_from_slice(&s.sid);
        b.extend_from_slice(&s.ctr.to_le_bytes());
        b.extend_from_slice(&nonce);
        let ct =
            s.tx.encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: &b,
                },
            )
            .ok()?;
        b.extend_from_slice(&ct);
        Some(encode(&b))
    }

    /// Send what waits for `to` under the current session; stops at a full transport (the rest waits).
    fn flush(&mut self, to: KeyId) {
        loop {
            let Some(front) = self
                .links
                .get(&to)
                .filter(|l| l.cur.is_some())
                .and_then(|l| l.queue.front().cloned())
            else {
                return;
            };
            let Some(sealed) = self.seal_data(to, &front) else {
                return;
            };
            match self.inner.send(&Route::Peer(to), sealed) {
                Err(TransportError::Full) => return,
                r => {
                    if r.is_ok() {
                        self.stats.sealed += 1;
                    }
                    let l = self.link(to);
                    if let Some(f) = l.queue.pop_front() {
                        l.queued -= f.len();
                    }
                }
            }
        }
    }

    /// Timers: start handshakes again that got no answer, and send what waited behind a full transport.
    fn tick(&mut self) {
        let due: Vec<(KeyId, bool)> = self
            .links
            .iter()
            .filter(|(_, l)| !l.queue.is_empty())
            .map(|(k, l)| (*k, l.cur.is_some()))
            .collect();
        for (k, ready) in due {
            if ready {
                self.flush(k);
            } else if self.links[&k]
                .started
                .as_ref()
                .is_none_or(|s| s.at.elapsed() >= INIT_RETRY)
            {
                let _ = self.handshake(k);
            }
        }
    }

    fn open(&mut self, from: KeyId, bytes: &[u8]) {
        let me = self.id.key();
        let Some(b) = decode(bytes) else {
            return self.drop_frame();
        };
        if b.len() < HEAD || b[0] != V || b[2..34] != from.0 || b[34..66] != me.0 {
            return self.drop_frame();
        }
        match (b[1], b.len()) {
            (K_INIT, INIT_LEN) => self.on_init(from, &b),
            (K_ACCEPT, ACCEPT_LEN) => self.on_accept(from, &b),
            (K_DATA, n) if n >= OVERHEAD => self.on_data(from, &b),
            (K_RESET, RESET_LEN) => self.on_reset(from, &b),
            _ => self.drop_frame(),
        }
    }

    fn on_init(&mut self, from: KeyId, b: &[u8]) {
        let me = self.id.key();
        let (ei, nonce) = (arr::<32>(&b[66..98]), arr::<16>(&b[98..114]));
        let sig = arr::<64>(&b[114..178]);
        if !verify(&from, &[INIT_DOMAIN, &me.0, &ei, &nonce].concat(), &sig) {
            return self.drop_frame();
        }
        let now = self.now_ms();
        if self.limits.take(&from.to_hex(), 1, now).is_err() {
            return self.drop_frame();
        }
        let link = self.link(from);
        if link.seen.contains(&nonce) && link.reopen != Some(nonce) {
            // Its answer was lost, or this is a replay: the same answer again while its session stands, nothing new.
            let again = (link.answered.as_ref())
                .filter(|(n, sid, _)| {
                    *n == nonce && link.cur.as_ref().is_some_and(|s| s.sid == *sid)
                })
                .map(|(.., reply)| reply.clone());
            if let Some(reply) = again {
                let _ = self.inner.send(&Route::Peer(from), reply);
            }
            return;
        }
        // Both sides started at once: the lower key leads, the other answers it. Its handshake goes again as it was,
        // since it may have been lost (that machine had not opened this channel yet); a repeat is ignored there (876).
        if let Some(init) = link.started.as_ref().filter(|_| me < from) {
            let init = init.init.clone();
            let _ = self.inner.send(&Route::Peer(from), init);
            return;
        }
        let Some(mut secret) = random::<32>() else {
            return;
        };
        let er = MontgomeryPoint::mul_base_clamped(secret).to_bytes();
        let shared = dh(&secret, &ei);
        secret.fill(0);
        let Some(shared) = shared else {
            return self.drop_frame();
        };
        let session = derive(&from, &me, &ei, &er, &shared, false);
        let sig = self.id.sign(&[ACCEPT_DOMAIN, &from.0, &ei, &er].concat());
        let mut reply = head(K_ACCEPT, &me, &from);
        reply.extend_from_slice(&ei);
        reply.extend_from_slice(&er);
        reply.extend_from_slice(&sig);
        // The initiator sends its handshake again if this answer is lost.
        let reply = encode(&reply);
        let _ = self.inner.send(&Route::Peer(from), reply.clone());
        let link = self.link(from);
        if link.reopen.take() != Some(nonce) {
            if link.seen.len() >= SEEN_INITS {
                link.seen.pop_front();
            }
            link.seen.push_back(nonce);
        }
        link.answered = Some((nonce, session.sid, reply));
        link.prev = link.cur.take();
        link.cur = Some(session);
        link.started = None;
        self.flush(from);
    }

    fn on_accept(&mut self, from: KeyId, b: &[u8]) {
        let me = self.id.key();
        let (ei, er) = (arr::<32>(&b[66..98]), arr::<32>(&b[98..130]));
        let sig = arr::<64>(&b[130..194]);
        if !verify(&from, &[ACCEPT_DOMAIN, &me.0, &ei, &er].concat(), &sig) {
            return self.drop_frame();
        }
        let ours = self
            .links
            .get_mut(&from)
            .and_then(|l| l.started.take_if(|s| s.public == ei));
        // An answer to a handshake this machine no longer waits for (a repeat, or one it started again).
        let Some(started) = ours else {
            return self.drop_frame();
        };
        let Some(shared) = dh(&started.secret, &er) else {
            return self.drop_frame();
        };
        let session = derive(&me, &from, &ei, &er, &shared, true);
        let link = self.link(from);
        link.reopen = None;
        link.prev = link.cur.take();
        link.cur = Some(session);
        self.flush(from);
    }

    fn on_data(&mut self, from: KeyId, b: &[u8]) {
        let sid = arr::<8>(&b[66..74]);
        let ctr = u64::from_le_bytes(arr::<8>(&b[74..82]));
        let nonce = arr::<24>(&b[82..106]);
        let link = self.links.get_mut(&from);
        let session = link.and_then(|l| {
            if l.cur.as_ref().is_some_and(|s| s.sid == sid) {
                l.cur.as_mut()
            } else if l.prev.as_ref().is_some_and(|s| s.sid == sid) {
                l.prev.as_mut()
            } else {
                None
            }
        });
        let Some(s) = session else {
            // A session this machine does not have (it restarted, or the frame is old): say so, signed.
            self.drop_frame();
            self.send_reset(from, sid);
            return;
        };
        if !s.window.fresh(ctr) {
            return self.drop_frame();
        }
        let opened = s.rx.decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &b[DATA_HEAD..],
                aad: &b[..DATA_HEAD],
            },
        );
        match opened {
            Ok(plain) if plain.len() <= MAX_ENVELOPE_BYTES => {
                s.window.mark(ctr);
                // A frame sealed under the session this machine answered: the starter has the answer, so that
                // handshake is done and no reset brings it back.
                if let Some(l) = self.links.get_mut(&from) {
                    l.answered.take_if(|(_, s, _)| *s == sid);
                }
                self.stats.opened += 1;
                self.out.push_back(Received::Frame { from, bytes: plain });
            }
            _ => self.drop_frame(),
        }
    }

    fn send_reset(&mut self, to: KeyId, sid: [u8; 8]) {
        let now = self.now_ms();
        if self
            .limits
            .take(&format!("reset:{}", to.to_hex()), 1, now)
            .is_err()
        {
            return;
        }
        let me = self.id.key();
        let sig = self.id.sign(&[RESET_DOMAIN, &to.0, &sid].concat());
        let mut b = head(K_RESET, &me, &to);
        b.extend_from_slice(&sid);
        b.extend_from_slice(&sig);
        let _ = self.inner.send(&Route::Peer(to), encode(&b));
        self.stats.resets += 1;
    }

    fn on_reset(&mut self, from: KeyId, b: &[u8]) {
        let me = self.id.key();
        let sid = arr::<8>(&b[66..74]);
        let sig = arr::<64>(&b[74..138]);
        if !verify(&from, &[RESET_DOMAIN, &me.0, &sid].concat(), &sig) {
            return self.drop_frame();
        }
        let Some(l) = self.links.get_mut(&from) else {
            return;
        };
        if l.cur.as_ref().is_some_and(|s| s.sid == sid) {
            // The next frame for this machine starts a new session. The other machine lacks this one: the handshake
            // it answered, sent again, is answered anew (once, and not after a newer session).
            if let Some((nonce, ..)) = l.answered.take_if(|(_, s, _)| *s == sid) {
                l.reopen = Some(nonce);
            }
            l.cur = l.prev.take();
        } else if l.prev.as_ref().is_some_and(|s| s.sid == sid) {
            l.prev = None;
        }
    }
}

impl<T: Transport> Transport for Sealed<T> {
    fn local(&self) -> KeyId {
        self.inner.local()
    }

    /// Seal `bytes` for `to`. Before the first session with `to` the frame waits (bounded) while a handshake runs.
    /// A room broadcast cannot be sealed for everyone at once and is refused.
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        let Route::Peer(k) = to else {
            return Err(TransportError::Closed);
        };
        let k = *k;
        if bytes.len() > MAX_ENVELOPE_BYTES {
            return Err(TransportError::TooLarge);
        }
        let ready = self
            .links
            .get(&k)
            .is_some_and(|l| l.cur.is_some() && l.queue.is_empty());
        if ready {
            let sealed = self.seal_data(k, &bytes).ok_or(TransportError::Closed)?;
            self.inner.send(&Route::Peer(k), sealed)?;
            self.stats.sealed += 1;
            self.link(k);
            return Ok(());
        }
        let l = self.link(k);
        if l.queue.len() >= QUEUE || l.queued + bytes.len() > QUEUE_BYTES {
            return Err(TransportError::Full);
        }
        let start = l.cur.is_none()
            && l.started
                .as_ref()
                .is_none_or(|s| s.at.elapsed() >= INIT_RETRY);
        if start {
            // Offline or full: the frame is not taken, the caller sees why.
            self.handshake(k)?;
        }
        let l = self.link(k);
        l.queued += bytes.len();
        l.queue.push_back(bytes);
        self.flush(k);
        Ok(())
    }

    fn try_recv(&mut self) -> Option<Received> {
        self.tick();
        loop {
            if let Some(r) = self.out.pop_front() {
                return Some(r);
            }
            match self.inner.try_recv()? {
                Received::Frame { from, bytes } => self.open(from, &bytes),
                Received::Link(ev) => {
                    if let LinkEvent::PeerUp(k) = &ev {
                        // A machine that comes back gets the waiting handshake at once.
                        let waiting = self
                            .links
                            .get(k)
                            .is_some_and(|l| l.cur.is_none() && !l.queue.is_empty());
                        if waiting {
                            let _ = self.handshake(*k);
                        }
                    }
                    return Some(Received::Link(ev));
                }
            }
        }
    }

    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A transport whose frames a test carries by hand (and can change, repeat or drop on the way).
    struct Hand {
        me: KeyId,
        sent: Vec<(KeyId, Vec<u8>)>,
        inbox: VecDeque<Received>,
        full: bool,
    }

    impl Transport for Hand {
        fn local(&self) -> KeyId {
            self.me
        }
        fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
            if self.full {
                return Err(TransportError::Full);
            }
            let Route::Peer(k) = to else {
                return Err(TransportError::Closed);
            };
            self.sent.push((*k, bytes));
            Ok(())
        }
        fn try_recv(&mut self) -> Option<Received> {
            self.inbox.pop_front()
        }
        fn status(&self) -> LinkStatus {
            LinkStatus::Online
        }
    }

    fn machine(n: u8) -> Sealed<Hand> {
        let id = Identity::from_seed(&[n; 32]);
        let me = id.key();
        Sealed::new(
            Hand {
                me,
                sent: vec![],
                inbox: VecDeque::new(),
                full: false,
            },
            id,
        )
    }

    /// Carry everything `a` sent to `b`, through `f` (which may change or drop a frame). Returns what was carried.
    fn carry(
        a: &mut Sealed<Hand>,
        b: &mut Sealed<Hand>,
        mut f: impl FnMut(Vec<u8>) -> Option<Vec<u8>>,
    ) -> Vec<Vec<u8>> {
        let to = b.local();
        let from = a.local();
        let (mine, rest): (Vec<_>, Vec<_>) = a.inner.sent.drain(..).partition(|(k, _)| *k == to);
        a.inner.sent = rest;
        let mut out = vec![];
        for (_, bytes) in mine {
            out.push(bytes.clone());
            if let Some(x) = f(bytes) {
                b.inner.inbox.push_back(Received::Frame { from, bytes: x });
            }
        }
        out
    }

    fn take(s: &mut Sealed<Hand>) -> Vec<Vec<u8>> {
        std::iter::from_fn(|| s.try_recv())
            .filter_map(|r| match r {
                Received::Frame { bytes, .. } => Some(bytes),
                _ => None,
            })
            .collect()
    }

    /// Run the handshake and deliver everything both ways until quiet.
    fn settle(a: &mut Sealed<Hand>, b: &mut Sealed<Hand>) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let (mut at_a, mut at_b) = (vec![], vec![]);
        for _ in 0..8 {
            carry(a, b, Some);
            at_b.extend(take(b));
            carry(b, a, Some);
            at_a.extend(take(a));
        }
        (at_a, at_b)
    }

    #[test]
    fn two_machines_agree_a_session_and_exchange_frames_both_ways() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"hello b".to_vec())
            .unwrap();
        b.send(&Route::Peer(a.local()), b"hello a".to_vec())
            .unwrap();
        let (at_a, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"hello b".to_vec()]);
        assert_eq!(at_a, vec![b"hello a".to_vec()]);
        assert!(a.has_session(&b.local()) && b.has_session(&a.local()));
        // Both started at once, and one session came out of it.
        assert_eq!(
            a.links[&b.local()].cur.as_ref().unwrap().sid,
            b.links[&a.local()].cur.as_ref().unwrap().sid
        );
        for i in 0..50 {
            a.send(&Route::Peer(b.local()), format!("m{i}").into_bytes())
                .unwrap();
        }
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b.len(), 50);
        assert_eq!(at_b[49], b"m49");
    }

    /// 876: the lower key's handshake is lost (the other machine had not opened this channel yet). When the other
    /// machine starts one, the lower key's goes again at once, with no wait for the retry timer, and both frames open.
    #[test]
    fn a_lost_handshake_of_the_lower_key_goes_again_when_the_other_starts_one() {
        let (mut a, mut b) = (machine(1), machine(2));
        let (lo, hi) = match a.local() < b.local() {
            true => (&mut a, &mut b),
            false => (&mut b, &mut a),
        };
        lo.send(&Route::Peer(hi.local()), b"welcome".to_vec())
            .unwrap();
        assert_eq!(carry(lo, hi, |_| None).len(), 1, "the handshake is lost");
        hi.send(&Route::Peer(lo.local()), b"hello".to_vec())
            .unwrap();
        let (at_lo, at_hi) = settle(lo, hi);
        assert_eq!(at_hi, vec![b"welcome".to_vec()]);
        assert_eq!(at_lo, vec![b"hello".to_vec()]);
        assert_eq!(
            lo.links[&hi.local()].cur.as_ref().unwrap().sid,
            hi.links[&lo.local()].cur.as_ref().unwrap().sid,
            "one session"
        );
    }

    #[test]
    fn what_travels_is_ciphertext_and_a_changed_or_repeated_frame_is_refused() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"secret plan".to_vec())
            .unwrap();
        settle(&mut a, &mut b);
        a.send(&Route::Peer(b.local()), b"secret plan 2".to_vec())
            .unwrap();
        let wire = carry(&mut a, &mut b, Some);
        assert_eq!(take(&mut b), vec![b"secret plan 2".to_vec()]);
        let frame = wire[0].clone();
        assert!(frame.starts_with(PREFIX.as_bytes()));
        assert!(!frame.windows(6).any(|w| w == b"secret"));
        // The relay sends it again: refused by the counter window.
        let dropped = b.stats().dropped;
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: frame.clone(),
        });
        assert!(take(&mut b).is_empty());
        assert_eq!(b.stats().dropped, dropped + 1);
        // One changed byte anywhere (header or ciphertext): refused.
        let raw = decode(&frame).unwrap();
        for at in [1usize, 40, 70, 78, 90, raw.len() - 1] {
            let mut x = raw.clone();
            x[at] ^= 1;
            b.inner.inbox.push_back(Received::Frame {
                from: a.local(),
                bytes: encode(&x),
            });
            assert!(take(&mut b).is_empty(), "byte {at}");
        }
        // Claimed by another machine, or not sealed at all: refused.
        b.inner.inbox.push_back(Received::Frame {
            from: Identity::from_seed(&[9; 32]).key(),
            bytes: frame,
        });
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: b"{\"v\":1}".to_vec(),
        });
        assert!(take(&mut b).is_empty());
        // Positive control: a new frame still opens.
        a.send(&Route::Peer(b.local()), b"next".to_vec()).unwrap();
        carry(&mut a, &mut b, Some);
        assert_eq!(take(&mut b), vec![b"next".to_vec()]);
    }

    #[test]
    fn frames_out_of_order_open_once_and_anything_older_than_the_window_is_refused() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"0".to_vec()).unwrap();
        settle(&mut a, &mut b);
        for i in 0..WINDOW {
            a.send(&Route::Peer(b.local()), i.to_string().into_bytes())
                .unwrap();
        }
        let mut wire: Vec<Vec<u8>> = a.inner.sent.drain(..).map(|(_, x)| x).collect();
        let first = wire.remove(0);
        wire.reverse();
        let from = a.local();
        let deliver = |b: &mut Sealed<Hand>, x: &[Vec<u8>]| {
            for f in x {
                b.inner.inbox.push_back(Received::Frame {
                    from,
                    bytes: f.clone(),
                });
            }
        };
        deliver(&mut b, &wire);
        assert_eq!(
            take(&mut b).len(),
            wire.len(),
            "newest first, each opens once"
        );
        deliver(&mut b, &wire);
        assert!(take(&mut b).is_empty(), "and only once");
        // Two more, and the first one is further back than the window.
        for i in 0..2 {
            a.send(&Route::Peer(b.local()), vec![i]).unwrap();
        }
        carry(&mut a, &mut b, Some);
        assert_eq!(take(&mut b).len(), 2);
        deliver(&mut b, &[first]);
        assert!(take(&mut b).is_empty(), "too old");
        let mut w = Window::new();
        assert!(!w.fresh(0));
        w.mark(5);
        assert!(!w.fresh(5) && w.fresh(4) && w.fresh(6));
        w.mark(5 + WINDOW);
        assert!(!w.fresh(5), "too old now");
        assert!(w.fresh(6), "inside the window and never seen");
        assert!(!w.fresh(5 + WINDOW));
    }

    #[test]
    fn a_forged_handshake_makes_no_session() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"x".to_vec()).unwrap();
        // Eve rewrites the sender of Alex's handshake to herself: the signature is Alex's, not hers.
        let eve = Identity::from_seed(&[9; 32]).key();
        let init = a.inner.sent.remove(0).1;
        let mut raw = decode(&init).unwrap();
        raw[2..34].copy_from_slice(&eve.0);
        b.inner.inbox.push_back(Received::Frame {
            from: eve,
            bytes: encode(&raw),
        });
        assert!(take(&mut b).is_empty());
        assert!(!b.has_session(&eve));
        // A handshake meant for another machine is refused too.
        let c = machine(3);
        let mut to_c = decode(&init).unwrap();
        to_c[34..66].copy_from_slice(&c.local().0);
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: encode(&to_c),
        });
        assert!(take(&mut b).is_empty());
        assert!(!b.has_session(&a.local()));
        // Positive control: the real one makes a session.
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: init,
        });
        take(&mut b);
        assert!(b.has_session(&a.local()));
    }

    /// The machine that started a handshake is not read for a while (its app was busy, or nobody pumped it), so the
    /// retry timer runs out before it reads the answer already waiting for it. The other machine took that session
    /// on answering and sealed a frame under it at once: the frame opens, and nothing is lost either way.
    #[test]
    fn an_answer_read_after_the_retry_timer_still_opens_what_was_sealed_under_it() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"profile".to_vec())
            .unwrap();
        carry(&mut a, &mut b, Some);
        assert!(
            take(&mut b).is_empty() && b.has_session(&a.local()),
            "b answered and took the session"
        );
        b.send(&Route::Peer(a.local()), b"invitation".to_vec())
            .unwrap();
        assert_eq!(
            carry(&mut b, &mut a, Some).len(),
            2,
            "the answer, then the invitation sealed under it"
        );
        a.later(INIT_RETRY * 4);
        assert_eq!(
            take(&mut a),
            vec![b"invitation".to_vec()],
            "the invitation opens"
        );
        let (at_a, at_b) = settle(&mut a, &mut b);
        assert_eq!((at_a, at_b), (vec![], vec![b"profile".to_vec()]));
        assert_eq!(
            a.links[&b.local()].cur.as_ref().unwrap().sid,
            b.links[&a.local()].cur.as_ref().unwrap().sid
        );
        assert_eq!(
            a.stats().dropped + b.stats().dropped,
            1,
            "only the answer sent again, which a no longer waits for"
        );
    }

    /// The answer to a handshake is lost on the way. The retry is the same handshake, and the other machine, which took
    /// its session already, answers it the same again: both end on that one session, and no new one is made.
    #[test]
    fn a_lost_answer_is_sent_again_for_the_same_handshake() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"hello b".to_vec())
            .unwrap();
        carry(&mut a, &mut b, Some);
        take(&mut b);
        let sid = b.links[&a.local()].cur.as_ref().unwrap().sid;
        assert_eq!(
            carry(&mut b, &mut a, |_| None).len(),
            1,
            "the answer is lost"
        );
        take(&mut a);
        a.later(INIT_RETRY);
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"hello b".to_vec()]);
        assert_eq!(
            a.links[&b.local()].cur.as_ref().unwrap().sid,
            sid,
            "a took the session b answered with"
        );
        assert_eq!(
            b.links[&a.local()].cur.as_ref().unwrap().sid,
            sid,
            "b made no new one"
        );
        assert_eq!(a.stats().handshakes, 1, "one handshake, sent twice");
    }

    /// The answer is lost but a frame sealed under its session arrives: the starter cannot open it and says so with a
    /// signed reset, which ends that session on the other machine. The same handshake, sent again, then gets a new
    /// answer, and the starter's frame goes through.
    #[test]
    fn a_handshake_whose_session_was_reset_is_answered_anew() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"hello b".to_vec())
            .unwrap();
        carry(&mut a, &mut b, Some);
        take(&mut b);
        b.send(&Route::Peer(a.local()), b"lost".to_vec()).unwrap();
        let mut first = true;
        carry(&mut b, &mut a, |f| {
            (!std::mem::take(&mut first)).then_some(f)
        });
        assert!(take(&mut a).is_empty(), "a has no session for it");
        carry(&mut a, &mut b, Some);
        take(&mut b);
        assert!(!b.has_session(&a.local()), "the reset ended b's session");
        a.later(INIT_RETRY);
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"hello b".to_vec()]);
        assert!(a.has_session(&b.local()) && b.has_session(&a.local()));
    }

    /// A reset lets the handshake its session answered be answered anew only until a newer session with that machine
    /// is agreed. Here the starter restarts and agrees a session from a new handshake; the old one, delivered again,
    /// then changes nothing and gets no answer.
    #[test]
    fn a_handshake_whose_session_was_reset_makes_no_session_once_a_newer_one_stands() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"hello b".to_vec())
            .unwrap();
        let old = a.inner.sent[0].1.clone();
        carry(&mut a, &mut b, Some);
        take(&mut b);
        b.send(&Route::Peer(a.local()), b"lost".to_vec()).unwrap();
        let mut first = true;
        carry(&mut b, &mut a, |f| {
            (!std::mem::take(&mut first)).then_some(f)
        });
        assert!(take(&mut a).is_empty(), "a has no session for it");
        carry(&mut a, &mut b, Some);
        take(&mut b);
        assert!(!b.has_session(&a.local()), "the reset ended b's session");
        // a restarts: same key, a new handshake, and both agree a session from it.
        let mut a = machine(1);
        a.send(&Route::Peer(b.local()), b"after".to_vec()).unwrap();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"after".to_vec()]);
        let sid = b.links[&a.local()].cur.as_ref().unwrap().sid;
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: old,
        });
        take(&mut b);
        assert_eq!(
            b.links[&a.local()].cur.as_ref().unwrap().sid,
            sid,
            "the old handshake makes no session"
        );
        assert!(b.inner.sent.is_empty(), "and gets no answer");
        a.send(&Route::Peer(b.local()), b"still".to_vec()).unwrap();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"still".to_vec()]);
    }

    /// A session that has opened a frame was agreed on both sides: the handshake it answered has done its work. A
    /// later reset of that session (the starter restarted) does not let that handshake, delivered again, make a session
    /// or get an answer; the restarted machine starts a new one. Control: that new one links them.
    #[test]
    fn a_session_that_has_already_opened_valid_data_does_not_reopen_its_handshake_after_a_later_reset(
    ) {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"one".to_vec()).unwrap();
        let old = a.inner.sent[0].1.clone();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"one".to_vec()], "b opened a frame under it");
        let mut a = machine(1);
        b.send(&Route::Peer(a.local()), b"lost".to_vec()).unwrap();
        carry(&mut b, &mut a, Some);
        assert!(
            take(&mut a).is_empty(),
            "the restarted a has no session for it"
        );
        carry(&mut a, &mut b, Some);
        take(&mut b);
        assert!(!b.has_session(&a.local()), "the reset ended b's session");
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: old,
        });
        take(&mut b);
        assert!(
            !b.has_session(&a.local()),
            "the old handshake makes no session"
        );
        assert!(b.inner.sent.is_empty(), "and gets no answer");
        a.send(&Route::Peer(b.local()), b"still".to_vec()).unwrap();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"still".to_vec()]);
    }

    #[test]
    fn a_replayed_handshake_gives_nothing_and_does_not_break_the_session() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"one".to_vec()).unwrap();
        let init = a.inner.sent[0].1.clone();
        settle(&mut a, &mut b);
        let sid = b.links[&a.local()].cur.as_ref().unwrap().sid;
        b.inner.inbox.push_back(Received::Frame {
            from: a.local(),
            bytes: init,
        });
        take(&mut b);
        assert_eq!(
            b.links[&a.local()].cur.as_ref().unwrap().sid,
            sid,
            "a repeat is ignored"
        );
        a.send(&Route::Peer(b.local()), b"two".to_vec()).unwrap();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"two".to_vec()]);
    }

    #[test]
    fn a_machine_that_restarted_gets_a_new_session_after_a_signed_reset() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), b"before".to_vec()).unwrap();
        settle(&mut a, &mut b);
        // b restarts: same key, no sessions.
        let mut b = machine(2);
        a.send(&Route::Peer(b.local()), b"lost".to_vec()).unwrap();
        carry(&mut a, &mut b, Some);
        assert!(take(&mut b).is_empty(), "b cannot open it");
        assert_eq!(b.stats().resets, 1);
        carry(&mut b, &mut a, Some);
        take(&mut a);
        assert!(
            !a.has_session(&b.local()),
            "the reset ended the old session"
        );
        a.send(&Route::Peer(b.local()), b"after".to_vec()).unwrap();
        let (_, at_b) = settle(&mut a, &mut b);
        assert_eq!(at_b, vec![b"after".to_vec()]);
        // A reset that nobody signed changes nothing.
        let sid = a.links[&b.local()].cur.as_ref().unwrap().sid;
        let mut forged = head(K_RESET, &b.local(), &a.local());
        forged.extend_from_slice(&sid);
        forged.extend_from_slice(&[0u8; 64]);
        a.inner.inbox.push_back(Received::Frame {
            from: b.local(),
            bytes: encode(&forged),
        });
        take(&mut a);
        assert!(a.has_session(&b.local()));
    }

    #[test]
    fn a_third_machine_cannot_open_frames_sealed_for_another() {
        let (mut host, mut ana, mut bo) = (machine(1), machine(2), machine(3));
        host.send(&Route::Peer(ana.local()), b"hi ana".to_vec())
            .unwrap();
        host.send(&Route::Peer(bo.local()), b"hi bo, secret".to_vec())
            .unwrap();
        settle(&mut host, &mut ana);
        settle(&mut host, &mut bo);
        host.send(&Route::Peer(bo.local()), b"for bo only".to_vec())
            .unwrap();
        let wire = carry(&mut host, &mut bo, |_| None);
        // Ana (removed, still on the relay) gets Bo's frame: not for her key, and not her session either.
        let mut raw = decode(&wire[0]).unwrap();
        ana.inner.inbox.push_back(Received::Frame {
            from: host.local(),
            bytes: wire[0].clone(),
        });
        raw[34..66].copy_from_slice(&ana.local().0);
        ana.inner.inbox.push_back(Received::Frame {
            from: host.local(),
            bytes: encode(&raw),
        });
        assert!(take(&mut ana).is_empty());
        assert!(ana.stats().dropped >= 2);
    }

    #[test]
    fn size_limits_and_backpressure() {
        let (mut a, mut b) = (machine(1), machine(2));
        a.send(&Route::Peer(b.local()), vec![b'x'; 10]).unwrap();
        settle(&mut a, &mut b);
        let big = vec![b'y'; MAX_ENVELOPE_BYTES];
        a.send(&Route::Peer(b.local()), big.clone()).unwrap();
        let wire = carry(&mut a, &mut b, Some);
        assert!(wire[0].len() <= MAX_SEALED_BYTES);
        assert_eq!(take(&mut b), vec![big]);
        assert_eq!(
            a.send(&Route::Peer(b.local()), vec![0; MAX_ENVELOPE_BYTES + 1]),
            Err(TransportError::TooLarge)
        );
        assert_eq!(
            a.send(&Route::Room, b"x".to_vec()),
            Err(TransportError::Closed),
            "a room broadcast cannot be sealed"
        );
        // Before a session, frames wait, up to the bound.
        let mut c = machine(3);
        c.inner.full = false;
        let to = Identity::from_seed(&[4; 32]).key();
        let mut n = 0;
        while c.send(&Route::Peer(to), vec![1; 1024]).is_ok() {
            n += 1;
            assert!(n <= QUEUE);
        }
        assert_eq!(n, QUEUE);
    }
}
