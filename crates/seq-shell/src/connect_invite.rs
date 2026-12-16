//! Add a device: a computer already in the account shows a single-use link (and the same link as a QR code), and the
//! new computer, signed in to the same account and waiting, proves it holds that link over the account server's relay.
//! The person then allows it with one click. The typed code ([`account::admit`]) stays beside it, unchanged.
//!
//! The link carries 128 random bits that live in this computer's memory only, for ten minutes and one use. The relay
//! room is a hash of them, so only a holder of the link (and the relay, which never learns the bits) finds the room.
//! The proof is HMAC-SHA256 keyed by the secret over the new computer's key, this computer's key and the account
//! server's host, so it admits only the key that sent it, only here, only on this server. Before the person is asked,
//! the registry must list that exact key as waiting in this account; the admit itself is [`account::admit`] with the
//! fingerprint of the key the proof verified.
use crate::account::{self, AccountStatus, MachineState};
use crate::peers::commands::now_ms;
use crate::{e, Api, R};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use seq_peer::id::{hex, sha256_hex, unhex, Identity, KeyId, KeyVault};
use seq_peer::transport::{LinkEvent, Received, Route, Transport, Wake};
use seq_peer::ws::{WsOptions, WsTransport};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long an invite stays open.
pub const TTL_MS: i64 = 10 * 60 * 1000;
/// How long the new computer waits for the other one to answer its proof.
pub const JOIN_WAIT: Duration = Duration::from_secs(20);
const ROOM_DOMAIN: &[u8] = b"nova-connect-invite-v1\n";
const MAC_DOMAIN: &[u8] = b"nova-connect-admit-v1\n";
/// Where the link points on the account server. The secret rides in the fragment, which a browser never sends.
const PATH: &str = "/add#";
const SECRET_LEN: usize = 16;

type HmacSha256 = Hmac<Sha256>;

/// The account server as both computers name it in the proof: its host, with the port when the address writes one.
pub fn host_of(base: &str) -> R<String> {
    let u = seq_http_bridge::url_allowed(base.trim())?;
    let host = u
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or("The account server has no host")?;
    Ok(match u.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    })
}

/// The relay room an invite's two computers meet in (64 lowercase hex characters, a `seq-relay` room).
pub fn room_for(secret: &[u8]) -> String {
    sha256_hex(&[ROOM_DOMAIN, secret])
}

fn mac(secret: &[u8], new: &KeyId, admitter: &KeyId, host: &str) -> R<HmacSha256> {
    let mut m = HmacSha256::new_from_slice(secret).map_err(e)?;
    m.update(MAC_DOMAIN);
    m.update(new.to_hex().as_bytes());
    m.update(b"\n");
    m.update(admitter.to_hex().as_bytes());
    m.update(b"\n");
    m.update(host.as_bytes());
    Ok(m)
}

/// The new computer's proof that `new` holds the link `admitter` showed for the account server `host`.
pub fn proof(secret: &[u8], new: &KeyId, admitter: &KeyId, host: &str) -> R<String> {
    Ok(hex(&mac(secret, new, admitter, host)?
        .finalize()
        .into_bytes()))
}

/// The two frames of the invite room: the new computer's proof, and the answer it gets back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    Prove {
        key: String,
        mac: String,
    },
    /// The proof holds: the person is asked to allow it.
    Seen,
    Refused,
}

fn frame_bytes(f: &Frame) -> Vec<u8> {
    crate::json_to_vec(f).unwrap_or_default()
}

/// One open invite on the computer that admits.
pub struct Invite {
    secret: [u8; SECRET_LEN],
    host: String,
    me: KeyId,
    expires_at: i64,
    used: bool,
    /// The waiting computer whose proof held, and its name in the registry.
    proven: Option<(KeyId, String)>,
}

impl Invite {
    /// A fresh invite for this computer `me` on the account server `host`, open for [`TTL_MS`] from `now`.
    pub fn mint(host: &str, me: KeyId, now: i64) -> R<Invite> {
        let mut secret = [0u8; SECRET_LEN];
        getrandom::fill(&mut secret).map_err(|e| format!("no OS randomness: {e}"))?;
        Ok(Invite {
            secret,
            host: host.to_string(),
            me,
            expires_at: now + TTL_MS,
            used: false,
            proven: None,
        })
    }

    /// `https://<server>/add#<22 characters>`.
    pub fn link(&self, base: &str) -> String {
        let secret = URL_SAFE_NO_PAD.encode(self.secret);
        format!("{}{PATH}{secret}", base.trim_end_matches('/'))
    }

    pub fn room(&self) -> String {
        room_for(&self.secret)
    }

    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    fn open(&self, now: i64) -> R<()> {
        if self.used {
            return Err("This invite was already used. Start a new one.".into());
        }
        if now >= self.expires_at {
            return Err("This invite has ended. Start a new one.".into());
        }
        Ok(())
    }

    /// A proof `from` sent, read at `now`: the invite is open, the proof names its own sender, its MAC (compared in
    /// constant time) is over that key, this computer's key and this server's host, and no other computer's proof
    /// is already waiting for the person.
    pub fn check(&self, key: &str, tag: &str, from: &KeyId, now: i64) -> R<KeyId> {
        self.open(now)?;
        let k = KeyId::from_hex(key)
            .filter(|k| k == from)
            .ok_or("The proof names another computer")?;
        let tag = unhex(tag).ok_or("Invalid proof")?;
        mac(&self.secret, &k, &self.me, &self.host)?
            .verify_slice(&tag)
            .map_err(|_| "Wrong proof")?;
        if self.proven.as_ref().is_some_and(|(p, _)| *p != k) {
            return Err("Another computer is already waiting".into());
        }
        Ok(k)
    }

    /// Allow: the one computer whose proof held, once, while the invite is open. Returns its name.
    pub fn take(&mut self, key: &KeyId, now: i64) -> R<String> {
        self.open(now)?;
        let name = (self.proven.as_ref())
            .filter(|(p, _)| p == key)
            .map(|(_, n)| n.clone())
            .ok_or("That computer has not shown this invite")?;
        self.used = true;
        Ok(name)
    }

    /// Cancelled or done: nothing more is accepted, and the secret is gone from memory.
    fn close(&mut self) {
        self.used = true;
        self.proven = None;
        self.secret.fill(0);
        std::hint::black_box(&self.secret);
    }

    fn event(&self, state: &str) -> Value {
        let (key, name) = match &self.proven {
            Some((k, n)) => (Some(k.to_hex()), Some(n.clone())),
            None => (None, None),
        };
        json!({"state":state,"host":self.host,"key":key,"name":name,"expires_at_ms":self.expires_at})
    }
}

impl Drop for Invite {
    fn drop(&mut self) {
        self.close();
    }
}

fn lock<T>(m: &Mutex<T>) -> impl std::ops::DerefMut<Target = T> + '_ {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The name the registry has for `key` while it is a computer of this account waiting to be admitted. Refused unless
/// this computer is one the account trusts to admit.
pub fn waiting(s: &AccountStatus, key: &KeyId) -> R<String> {
    if !s.bound {
        return Err("Add a device from a computer already in your account".into());
    }
    (s.machines.iter())
        .find(|m| m.key == *key && m.state == MachineState::Pending)
        .map(|m| m.name.clone())
        .ok_or_else(|| "That computer is not waiting in your account".into())
}

/// One frame from the invite room: a proof that holds and whose key the registry lists as waiting becomes the
/// computer the person is asked about (`pending_allow`, the event returned). Anything else is refused.
pub fn on_frame(
    invite: &Mutex<Invite>,
    from: &KeyId,
    bytes: &[u8],
    now: i64,
    registry: &dyn Fn(&KeyId) -> R<String>,
) -> R<Value> {
    let Ok(Frame::Prove { key, mac: tag }) = crate::json_from_slice::<Frame>(bytes) else {
        return Err("Not a proof".into());
    };
    let k = lock(invite).check(&key, &tag, from, now)?;
    // The registry answers with the invite unlocked, so a cancel is never held up by it.
    let name = registry(&k)?;
    let mut inv = lock(invite);
    // Cancelled, used or ended while the registry answered, or another computer got there first.
    inv.check(&key, &tag, from, now)?;
    inv.proven = Some((k, name));
    Ok(inv.event("pending_allow"))
}

/// The registry check `listen` asks before the person is: [`waiting`]'s answer for a key.
pub type Registry = Box<dyn Fn(&KeyId) -> R<String> + Send>;
/// Where `listen` sends `connect://invite`'s payloads.
pub type Emit = Box<dyn Fn(Value) + Send>;

/// The open invite's ear on the relay. Dropped, its socket closes and its thread ends.
pub struct Listening {
    stop: Arc<AtomicBool>,
    wake: Wake,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.wake.notify();
    }
}

/// Join the invite's room on `relay` as `id` and answer each proof that arrives, until dropped or the invite ends
/// (then `expired` is emitted).
pub fn listen(
    relay: &str,
    invite: Arc<Mutex<Invite>>,
    id: &Identity,
    registry: Registry,
    emit: Emit,
) -> R<Listening> {
    let wake = Wake::new();
    let room = lock(&invite).room();
    let opts = WsOptions {
        wake: Some(wake.clone()),
        ..WsOptions::default()
    };
    let mut ws = WsTransport::connect(relay, &room, id, opts)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (stopped, w) = (stop.clone(), wake.clone());
    std::thread::Builder::new()
        .name("connect-invite".into())
        .spawn(move || loop {
            let seen = w.generation();
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            while let Some(r) = ws.try_recv() {
                if let Received::Frame { from, bytes } = r {
                    let answer = match on_frame(&invite, &from, &bytes, now_ms(), &*registry) {
                        Ok(ev) => {
                            emit(ev);
                            Frame::Seen
                        }
                        Err(_) => Frame::Refused,
                    };
                    let _ = ws.send(&Route::Peer(from), frame_bytes(&answer));
                }
            }
            let left = lock(&invite).expires_at - now_ms();
            if left <= 0 {
                if !stopped.load(Ordering::SeqCst) {
                    emit(lock(&invite).event("expired"));
                }
                return;
            }
            w.wait(seen, Some(Duration::from_millis(left.min(1000) as u64)));
        })
        .map_err(e)?;
    Ok(Listening { stop, wake })
}

/// Allow on the computer that admits: the invite's proven computer, once, admitted through [`account::admit`] with
/// the fingerprint of the key its proof verified.
#[allow(clippy::too_many_arguments)]
pub fn allow(
    store: &sequence_core::Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn account::IdHttp,
    events: &dyn crate::Events,
    peers: Option<&crate::peers::commands::Peers>,
    invite: &Mutex<Invite>,
    key: &str,
    now: i64,
) -> R<AccountStatus> {
    let k = KeyId::from_hex(key).ok_or("Invalid machine key")?;
    lock(invite).take(&k, now)?;
    account::admit(
        store,
        secrets,
        keys,
        http,
        events,
        peers,
        key,
        &k.fingerprint(),
    )
}

/// What the new computer needs to prove a link, checked against its own account before any relay is asked.
pub struct Ask {
    relay: String,
    room: String,
    host: String,
    secret: [u8; SECRET_LEN],
    me: Identity,
}

impl Drop for Ask {
    fn drop(&mut self) {
        self.secret.fill(0);
        std::hint::black_box(&self.secret);
    }
}

fn parse_link(link: &str) -> R<(String, [u8; SECRET_LEN])> {
    let (base, secret) =
        (link.trim().split_once(PATH)).ok_or("That is not an Add a device link")?;
    let secret = (URL_SAFE_NO_PAD.decode(secret).ok())
        .and_then(|b| <[u8; SECRET_LEN]>::try_from(b).ok())
        .ok_or("That link is incomplete. Copy it again.")?;
    Ok((base.to_string(), secret))
}

/// The new computer's side, before the relay: `link` names the account server this computer is signed in to, and
/// this computer is one of that account's, waiting to be admitted.
pub fn ask(s: &AccountStatus, me: Option<Identity>, link: &str) -> R<Ask> {
    let (base, secret) = parse_link(link)?;
    let host = host_of(&base)?;
    let own = s
        .url
        .as_deref()
        .filter(|_| s.signed_in)
        .ok_or("Sign in on this computer first, with the account your other computer uses")?;
    if host_of(own)? != host {
        return Err(format!(
            "This link is for {host}. Sign in to that account server on this computer first."
        ));
    }
    let mine = s.machine.as_ref().ok_or("Sign in on this computer first")?;
    match mine.state {
        MachineState::Pending => {}
        MachineState::Active => return Err("This computer is already in your account".into()),
        MachineState::Revoked => return Err("This computer was removed from your account".into()),
    }
    let me = me
        .filter(|me| me.key() == mine.key)
        .ok_or("Missing machine key")?;
    let relay = crate::peers::ws_net::from_account(own).ok_or("The account server has no relay")?;
    Ok(Ask {
        relay,
        room: room_for(&secret),
        host,
        secret,
        me,
    })
}

/// Prove the link to every computer in its room and wait up to `wait` for the answer: `Seen` means the other
/// computer now asks its person to allow this one.
pub fn send_proof(ask: &Ask, wait: Duration) -> R<Value> {
    let wake = Wake::new();
    let opts = WsOptions {
        wake: Some(wake.clone()),
        ..WsOptions::default()
    };
    let mut ws = WsTransport::connect(&ask.relay, &ask.room, &ask.me, opts)?;
    let me = ask.me.key();
    let end = Instant::now() + wait;
    let mut asked = HashSet::new();
    loop {
        let seen = wake.generation();
        while let Some(r) = ws.try_recv() {
            match r {
                Received::Link(LinkEvent::PeerUp(k)) if k != me => {
                    let prove = Frame::Prove {
                        key: me.to_hex(),
                        mac: proof(&ask.secret, &me, &k, &ask.host)?,
                    };
                    if ws.send(&Route::Peer(k), frame_bytes(&prove)).is_ok() {
                        asked.insert(k);
                    }
                }
                Received::Frame { from, bytes } if asked.contains(&from) => {
                    match crate::json_from_slice::<Frame>(&bytes) {
                        Ok(Frame::Seen) => return Ok(json!({"state":"sent","host":ask.host})),
                        Ok(Frame::Refused) => return Err(
                            "Your other computer refused this link. Start Add a device there again.".into(),
                        ),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(
                "Your other computer did not answer. Keep Add a device open there and try again."
                    .into(),
            );
        }
        wake.wait(seen, Some(left));
    }
}

/// The open invite of one desktop connection: at most one, gone with the connection.
#[derive(Default)]
pub struct Invites(Mutex<Option<Open>>);

struct Open {
    invite: Arc<Mutex<Invite>>,
    _listening: Listening,
}

impl Drop for Open {
    fn drop(&mut self) {
        lock(&self.invite).close();
    }
}

impl Invites {
    fn invite(&self) -> R<Arc<Mutex<Invite>>> {
        (lock(&self.0).as_ref())
            .map(|o| o.invite.clone())
            .ok_or_else(|| "Start Add a device first".into())
    }

    fn end(&self) -> Option<Value> {
        let open = lock(&self.0).take()?;
        let ev = lock(&open.invite).event("cancelled");
        Some(ev)
    }
}

impl Api {
    /// "Add a device" on a computer already in the account: a fresh single-use link, open ten minutes, and its ear
    /// on the account server's relay. Starting again replaces the open one.
    pub fn connect_invite_start(self: &Arc<Self>, invites: &Invites) -> R<Value> {
        let s = account::refresh(self)?;
        let base = s
            .url
            .clone()
            .filter(|_| s.bound)
            .ok_or("Add a device from a computer already in your account")?;
        let host = host_of(&base)?;
        let relay =
            crate::peers::ws_net::from_account(&base).ok_or("The account server has no relay")?;
        let me = account::stored_identity(&crate::peers::vault::OsVault)?
            .ok_or("Missing machine key")?;
        let invite = Arc::new(Mutex::new(Invite::mint(&host, me.key(), now_ms())?));
        let (asks, says) = (Arc::downgrade(self), Arc::downgrade(self));
        let listening = listen(
            &relay,
            invite.clone(),
            &me,
            Box::new(move |k| {
                let api = asks.upgrade().ok_or("Closed")?;
                waiting(&account::refresh(&api)?, k)
            }),
            Box::new(move |v| {
                if let Some(api) = says.upgrade() {
                    api.events.emit("connect://invite", v);
                }
            }),
        )?;
        let mut started = lock(&invite).event("waiting");
        started["link"] = json!(lock(&invite).link(&base));
        *lock(&invites.0) = Some(Open {
            invite,
            _listening: listening,
        });
        Ok(started)
    }

    /// Close Add a device: the secret is dropped and the relay left at once.
    pub fn connect_invite_cancel(&self, invites: &Invites) -> Value {
        if let Some(ev) = invites.end() {
            self.events.emit("connect://invite", ev);
        }
        Value::Null
    }

    /// "Allow" on the computer that showed the invite: the computer whose proof held joins the account, as a typed
    /// code would admit it. The invite is spent either way.
    pub fn connect_invite_allow(&self, invites: &Invites, key: &str) -> R<AccountStatus> {
        let invite = invites.invite()?;
        let admitted = self.registry_read(|store| {
            allow(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &account::CurlId,
                &*self.events,
                self.account_peers().as_ref(),
                &invite,
                key,
                now_ms(),
            )
        });
        let done = lock(&invite).event(if admitted.is_ok() {
            "done"
        } else {
            "cancelled"
        });
        drop(invites.end());
        self.events.emit("connect://invite", done);
        admitted
    }

    /// On the new computer, signed in and waiting: prove the link from the other computer's Add a device, which then
    /// asks its person to allow this one.
    pub fn connect_invite_join(&self, link: &str) -> R<Value> {
        let s = account::refresh(self)?;
        let me = account::stored_identity(&crate::peers::vault::OsVault)?;
        send_proof(&ask(&s, me, link)?, JOIN_WAIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::tests::{boot, code, peer_machine, LoopRelay, TcpId};
    use crate::account::{set_url, signin_finish, signin_start, status};
    use crate::peers::testing::MemVault;
    use crate::NoEvents;
    use sequence_core::Store;

    const HOST: &str = "connect.example:8443";

    fn id(n: u8) -> Identity {
        Identity::from_seed(&[n; 32])
    }

    /// The frame `new` sends with a proof made from `secret` for `admitter` on `host`.
    fn prove(secret: &[u8], new: &Identity, admitter: &KeyId, host: &str) -> Vec<u8> {
        let mac = proof(secret, &new.key(), admitter, host).unwrap();
        frame_bytes(&Frame::Prove {
            key: new.key().to_hex(),
            mac,
        })
    }

    /// An invite this test can prove, with the secret the link carries.
    fn minted(admitter: &Identity, now: i64) -> (Mutex<Invite>, [u8; SECRET_LEN]) {
        let inv = Invite::mint(HOST, admitter.key(), now).unwrap();
        let (_, secret) = parse_link(&inv.link("https://connect.example:8443/")).unwrap();
        (Mutex::new(inv), secret)
    }

    fn named(name: &'static str) -> impl Fn(&KeyId) -> R<String> {
        move |_| Ok(name.to_string())
    }

    #[test]
    fn a_link_carries_22_url_safe_characters_and_meets_in_a_relay_room() {
        let a = id(1);
        let inv = Invite::mint(HOST, a.key(), 0).unwrap();
        let link = inv.link("https://connect.example:8443/");
        let secret = link
            .strip_prefix("https://connect.example:8443/add#")
            .unwrap();
        assert_eq!(secret.len(), 22, "{link}");
        assert!(secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        let (base, bytes) = parse_link(&link).unwrap();
        assert_eq!(base, "https://connect.example:8443");
        assert_eq!(bytes, inv.secret);
        assert!(seq_relay::proto::valid_room(&inv.room()));
        assert_eq!(inv.room(), room_for(&bytes));
        assert_ne!(Invite::mint(HOST, a.key(), 0).unwrap().secret, inv.secret);
        assert_eq!(inv.expires_at(), TTL_MS);
        assert_eq!(
            host_of("https://Connect.Example").unwrap(),
            "connect.example"
        );
        assert_eq!(host_of("http://127.0.0.1:9000/").unwrap(), "127.0.0.1:9000");
        assert!(parse_link("https://connect.example/add#short").is_err());
        assert!(parse_link("https://connect.example/join#AAAAAAAAAAAAAAAAAAAAAA").is_err());
    }

    #[test]
    fn a_wrong_proof_is_refused() {
        let (a, b, c) = (id(1), id(2), id(3));
        let (inv, secret) = minted(&a, 0);
        let other = [7u8; SECRET_LEN];
        for (frame, from, why) in [
            (prove(&other, &b, &a.key(), HOST), b.key(), "another secret"),
            (
                prove(&secret, &b, &c.key(), HOST),
                b.key(),
                "for another computer",
            ),
            (
                prove(&secret, &b, &a.key(), "connect.example"),
                b.key(),
                "another host",
            ),
            (
                prove(&secret, &b, &a.key(), HOST),
                c.key(),
                "a proof another computer sent on",
            ),
            (b"{\"t\":\"seen\"}".to_vec(), b.key(), "not a proof"),
        ] {
            assert!(
                on_frame(&inv, &from, &frame, 1, &named("Studio")).is_err(),
                "{why}"
            );
        }
        let tag = proof(&secret, &b.key(), &a.key(), HOST).unwrap();
        assert!(lock(&inv)
            .check(&b.key().to_hex(), &tag[..62], &b.key(), 1)
            .is_err());
        assert!(lock(&inv)
            .check(&b.key().to_hex(), "zz", &b.key(), 1)
            .is_err());
        assert!(lock(&inv).proven.is_none());
        assert!(
            lock(&inv).take(&b.key(), 1).is_err(),
            "nothing proven, nothing to allow"
        );
        // Control: the right proof holds, and names the computer the registry has.
        let ev = on_frame(
            &inv,
            &b.key(),
            &prove(&secret, &b, &a.key(), HOST),
            1,
            &named("Studio"),
        );
        let ev = ev.unwrap();
        assert_eq!(ev["state"], "pending_allow");
        assert_eq!(ev["key"], b.key().to_hex());
        assert_eq!(ev["name"], "Studio");
        assert_eq!(ev["host"], HOST);
        assert_eq!(ev["expires_at_ms"], TTL_MS);
    }

    #[test]
    fn an_invite_admits_once() {
        let (a, b, c) = (id(1), id(2), id(3));
        let (inv, secret) = minted(&a, 0);
        let frame = prove(&secret, &b, &a.key(), HOST);
        assert!(on_frame(&inv, &b.key(), &frame, 1, &named("Studio")).is_ok());
        // A second computer with the link waits behind no one: the first proven is the one asked about.
        let rival = prove(&secret, &c, &a.key(), HOST);
        assert!(on_frame(&inv, &c.key(), &rival, 2, &named("Other")).is_err());
        assert!(lock(&inv).take(&c.key(), 2).is_err());
        assert_eq!(lock(&inv).take(&b.key(), 2).unwrap(), "Studio");
        assert!(lock(&inv).take(&b.key(), 3).is_err(), "allowed twice");
        assert!(
            on_frame(&inv, &b.key(), &frame, 3, &named("Studio")).is_err(),
            "proved again"
        );
    }

    #[test]
    fn an_invite_ends_after_ten_minutes() {
        let (a, b) = (id(1), id(2));
        let (inv, secret) = minted(&a, 1_000);
        let frame = prove(&secret, &b, &a.key(), HOST);
        let end = 1_000 + TTL_MS;
        assert!(on_frame(&inv, &b.key(), &frame, end, &named("Studio")).is_err());
        assert!(lock(&inv).proven.is_none());
        assert!(on_frame(&inv, &b.key(), &frame, end - 1, &named("Studio")).is_ok());
        assert!(
            lock(&inv).take(&b.key(), end).is_err(),
            "allowed after it ended"
        );
    }

    #[test]
    fn closing_an_invite_drops_its_secret() {
        let (a, b) = (id(1), id(2));
        let (inv, secret) = minted(&a, 0);
        lock(&inv).close();
        assert_eq!(lock(&inv).secret, [0; SECRET_LEN]);
        let frame = prove(&secret, &b, &a.key(), HOST);
        assert!(on_frame(&inv, &b.key(), &frame, 1, &named("Studio")).is_err());
    }

    /// Signs `name` in to the account at `store`'s registry; the first is the account's first computer (active).
    fn enroll(
        store: &Store,
        http: &TcpId,
        mail: &crate::account::tests::SentMail,
        name: &str,
    ) -> (
        Arc<seq_vault::MemStore>,
        Arc<MemVault>,
        crate::peers::commands::Peers,
    ) {
        let (sec, kv) = (
            Arc::<seq_vault::MemStore>::default(),
            Arc::<MemVault>::default(),
        );
        let p = peer_machine(&kv, name);
        signin_start(store, http, "rae@example.com").unwrap();
        signin_finish(
            store,
            &*sec,
            &*kv,
            http,
            &NoEvents,
            Some(&p),
            "rae@example.com",
            &code(mail),
        )
        .unwrap();
        (sec, kv, p)
    }

    fn me(kv: &MemVault) -> Identity {
        account::stored_identity(kv).unwrap().unwrap()
    }

    /// The name the registry lists for `key` (the computer's own device name, as its attestation gave it).
    fn listed(s: &AccountStatus, key: &KeyId) -> String {
        (s.machines.iter().find(|m| m.key == *key))
            .map(|m| m.name.clone())
            .unwrap()
    }

    #[test]
    fn a_key_the_registry_does_not_list_as_waiting_is_refused() {
        let (port, mail) = boot();
        let http = TcpId(port);
        let store = Store::memory_db().unwrap();
        let base = format!("http://127.0.0.1:{port}");
        set_url(&store, &base).unwrap();
        let (sec1, kv1, p1) = enroll(&store, &http, &mail, "Air");
        let (sec2, kv2, p2) = enroll(&store, &http, &mail, "Studio");
        let (a, b, stranger) = (me(&kv1), me(&kv2), id(9));
        let inv = Mutex::new(Invite::mint(&host_of(&base).unwrap(), a.key(), now_ms()).unwrap());
        let secret = lock(&inv).secret;
        let host = host_of(&base).unwrap();
        let registry = |k: &KeyId| waiting(&status(&store, &*sec1, &*kv1, &http, Some(&p1))?, k);
        // Holds the link but was never registered; and the admitting computer itself, active already.
        for who in [&stranger, &a] {
            let frame = prove(&secret, who, &a.key(), &host);
            let why = on_frame(&inv, &who.key(), &frame, now_ms(), &registry).unwrap_err();
            assert!(why.contains("not waiting"), "{why}");
        }
        assert!(lock(&inv).proven.is_none());
        // A computer of the account that is not yet in it may not admit, even with a proof that holds.
        let b_asks = |k: &KeyId| waiting(&status(&store, &*sec2, &*kv2, &http, Some(&p2))?, k);
        let why = on_frame(
            &inv,
            &b.key(),
            &prove(&secret, &b, &a.key(), &host),
            now_ms(),
            &b_asks,
        );
        assert!(why.unwrap_err().contains("already in your account"));
        // Control: the waiting computer's proof holds, and one click admits it with no typed code.
        let frame = prove(&secret, &b, &a.key(), &host);
        let ev = on_frame(&inv, &b.key(), &frame, now_ms(), &registry).unwrap();
        let name = listed(
            &status(&store, &*sec2, &*kv2, &http, Some(&p2)).unwrap(),
            &b.key(),
        );
        assert_eq!(ev["key"], b.key().to_hex());
        assert_eq!(ev["name"], name);
        let admit = |key: &str| {
            allow(
                &store,
                &*sec1,
                &*kv1,
                &http,
                &NoEvents,
                Some(&p1),
                &inv,
                key,
                now_ms(),
            )
        };
        assert!(admit(&stranger.key().to_hex()).is_err());
        let s = admit(&b.key().to_hex()).unwrap();
        assert!(s.machines.iter().all(|m| m.state == MachineState::Active));
        assert!(
            admit(&b.key().to_hex()).is_err(),
            "the invite admitted twice"
        );
    }

    /// Two computers of one account and the one Nova Connect address: seq-idd for the registry and a real seq-relay for
    /// its WebSocket upgrades, on loopback. The first shows Add a device; the second, signed in and waiting, proves the
    /// link over the relay; the first is asked about it and allows it; the second is in the account and the device
    /// circle without a code typed anywhere. The spent link then admits no one else.
    #[test]
    fn a_new_computer_joins_with_the_link_and_one_click() {
        let relay = LoopRelay::new();
        let _server = relay.up();
        let (port, mail) = boot();
        let http = TcpId(port);
        let base = format!("http://{}", relay.addr());
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        set_url(&lock(&store), &base).unwrap();
        let (sec1, kv1, p1) = enroll(&lock(&store), &http, &mail, "Air");
        let (sec2, kv2, p2) = enroll(&lock(&store), &http, &mail, "Studio");
        let (a, b) = (me(&kv1), me(&kv2));
        let ws = crate::peers::ws_net::from_account(&base).unwrap();
        assert_eq!(ws, format!("ws://{}", relay.addr()));

        let inv = Arc::new(Mutex::new(
            Invite::mint(&host_of(&base).unwrap(), a.key(), now_ms()).unwrap(),
        ));
        let link = lock(&inv).link(&base);
        let (tx, heard) = std::sync::mpsc::channel();
        let registry: Registry = {
            let (store, sec1, kv1, p1) = (store.clone(), sec1.clone(), kv1.clone(), p1.clone());
            Box::new(move |k| {
                waiting(
                    &status(&lock(&store), &*sec1, &*kv1, &TcpId(port), Some(&p1))?,
                    k,
                )
            })
        };
        let listening = listen(
            &ws,
            inv.clone(),
            &a,
            registry,
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
        )
        .unwrap();

        let s2 = status(&lock(&store), &*sec2, &*kv2, &http, Some(&p2)).unwrap();
        assert_eq!(s2.machine.as_ref().unwrap().state, MachineState::Pending);
        assert!(
            ask(&s2, Some(id(5)), &link).is_err(),
            "another key than this computer's"
        );
        let sent = send_proof(&ask(&s2, Some(me(&kv2)), &link).unwrap(), JOIN_WAIT).unwrap();
        assert_eq!(sent["state"], "sent");
        let ev = heard.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(ev["state"], "pending_allow");
        assert_eq!(ev["key"], b.key().to_hex());
        assert_eq!(ev["name"], listed(&s2, &b.key()));

        let s1 = allow(
            &lock(&store),
            &*sec1,
            &*kv1,
            &http,
            &NoEvents,
            Some(&p1),
            &inv,
            &b.key().to_hex(),
            now_ms(),
        )
        .unwrap();
        assert!(s1.machines.iter().all(|m| m.state == MachineState::Active));
        let s2 = status(&lock(&store), &*sec2, &*kv2, &http, Some(&p2)).unwrap();
        assert!(s2.bound, "the new computer is in the account");
        p2.with(|m| {
            assert!((m.social.circle()).is_some_and(|c| c.is_member(&b.key())));
            assert!(
                (m.social.devices().iter()).any(|d| !d.host),
                "and linked the first"
            );
            Ok(())
        })
        .unwrap();

        // The spent link: a third computer that holds it is refused.
        let (sec3, kv3, p3) = enroll(&lock(&store), &http, &mail, "Mini");
        let s3 = status(&lock(&store), &*sec3, &*kv3, &http, Some(&p3)).unwrap();
        let why = send_proof(&ask(&s3, Some(me(&kv3)), &link).unwrap(), JOIN_WAIT).unwrap_err();
        assert!(why.contains("refused"), "{why}");
        // And once Add a device closes, nobody answers in the room at all.
        drop(listening);
        let why = send_proof(
            &ask(&s3, Some(me(&kv3)), &link).unwrap(),
            Duration::from_secs(2),
        );
        assert!(why.unwrap_err().contains("did not answer"));
    }
}
