//! The app side of the hosted, sealed member relay (docs/TEAMMATES_SERVER.md): a person's contact
//! card carries their machine's ed25519 key and relay box, and invites and accepts travel as
//! envelopes sealed end to end (`seq_peer::sealbox`) so the relay only ever holds ciphertext. Thin
//! wrappers over `sequence_core::memberrelay` and `team::members_*_in`; the `*_in` functions take the
//! store, the identity and the HTTP client so tests drive them with fakes.
use crate::{Api, R};
use seq_http_bridge::relay::HttpsRelay;
use seq_peer::id::Identity;
use seq_peer::sealbox::SealBoxIdentity;
use sequence_core::memberrelay::{new_box, RelayHttp, RelayTransport};
use sequence_core::members::{Invite, NotSent};
use sequence_core::people::Contact;
use sequence_core::Store;
use serde_json::{json, Value};
use std::sync::Arc;

/// `app_kv`: this person's relay box (made once by `new_box`, kept — peers keep posting to it).
const BOX_KEY: &str = "memberrelay.box";
/// `app_kv`: the hosted relay's URL; empty when unset.
const URL_KEY: &str = "memberrelay.url";

fn coded(x: impl serde::Serialize + std::fmt::Display) -> String {
    crate::json_to_string(&x).unwrap_or_else(|_| x.to_string())
}

/// This machine's relay box: made once and kept in `app_kv`; the box on the card this machine
/// gives out and the box its transport polls are always the same one.
fn my_box(s: &Store) -> R<String> {
    if let Some(b) = s.kv(BOX_KEY).map_err(crate::e)? {
        return Ok(b);
    }
    let b = new_box();
    s.set_kv(BOX_KEY, &b).map_err(crate::e)?;
    Ok(b)
}

/// `k` is one ed25519 public key: 64 lowercase hex (the same check `people::add_contact_with_key` runs).
fn key_ok(k: &str) -> bool {
    k.len() == 64
        && k.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A box id as `new_box` makes it: `box_` then 40 lowercase hex.
/// A box id as `new_box` makes it (`box_`), or its post address as a card gives it out (`pbx_`, `post_address`).
fn box_ok(b: &str) -> bool {
    b.len() == 44
        && (b.starts_with("box_") || b.starts_with("pbx_"))
        && b[4..]
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// This person's card, `{name, key, relay_box}`: `name` is the id others reach them by (a pasted
/// card becomes a contact under it), `key` their machine key hex, `relay_box` their box's post address. With a relay
/// set, the box is addressed on it (`<relay>/box/<box>`), so a friend on another relay, or a friend
/// whose relay is this person's own hosted mailbox, posts where this person polls.
pub fn card_in(s: &Store, name: &str, key: &str) -> R<Value> {
    // Only the post address: the box id itself is the read secret and never leaves this machine (H5).
    let b = sequence_core::memberrelay::post_address(&my_box(s)?);
    let url = mailbox_url_in(s)?.unwrap_or_default();
    let address = match url.trim_end_matches('/') {
        "" => b,
        u => format!("{u}/box/{b}"),
    };
    Ok(json!({ "name": name, "key": key, "relay_box": address }))
}

/// The hosted mailbox's URL: the relay set, unless it is a WebSocket relay (that one carries this person's own
/// computers' links, `peers/ws_net.rs`, and holds no boxes).
fn mailbox_url_in(s: &Store) -> R<Option<String>> {
    let u = s.kv(URL_KEY).map_err(crate::e)?;
    Ok(u.filter(|u| !u.is_empty() && !crate::peers::ws_net::is_ws(u)))
}

/// The `seq-relay` WebSocket set for this person's computers (`wss://`, or `ws://` to this computer), if one is.
pub fn ws_relay_in(s: &Store) -> Option<String> {
    let u = s.kv(URL_KEY).ok().flatten()?;
    // Checked again on the way out: a value edited in the store keeps the same rule as `relay_set_url`.
    (crate::peers::ws_net::is_ws(&u))
        .then(|| crate::peers::ws_net::ws_url_allowed(&u).ok())
        .flatten()
}

/// The running peers take the WebSocket relay set in `store` (or let one go), read before the peers' lock is taken.
pub fn apply_ws_relay(
    store: &sequence_core::sync::Mutex<Store>,
    peers: &crate::peers::commands::Peers,
) {
    let url = store.lock().ok().and_then(|s| ws_relay_in(&s));
    let _ = peers.with(|m| {
        m.set_ws_relay(url);
        Ok(())
    });
}

/// A card's `relay_box`: a bare box id, or one addressed on a relay the bridge allows (`https://`, or
/// `http://` to this computer).
fn address_ok(a: &str) -> bool {
    match a.rsplit_once("/box/") {
        Some((relay, b)) => box_ok(b) && seq_http_bridge::url_allowed(relay).is_ok(),
        None => box_ok(a),
    }
}

/// A pasted card as a contact: `name` becomes the contact's id (what invites and the sealed accept
/// name), `key` must be one ed25519 key and `relay_box` a box id as `new_box` makes it.
pub fn add_contact_in(s: &Store, card: &Value) -> R<Contact> {
    let field = |f: &str| card.get(f).and_then(|v| v.as_str()).unwrap_or("");
    let (name, key, b) = (field("name"), field("key"), field("relay_box"));
    if !key_ok(key) {
        return Err("the card's key is not an ed25519 key (64 lowercase hex)".into());
    }
    if !address_ok(b) {
        return Err("the card's relay_box is not a relay box".into());
    }
    s.add_contact_with_key(name, name, Some(b), Some(key))
        .map_err(coded)
}

/// The sealed transport for the relay at `addr` (`https://`, or `http://` to this computer): this
/// person's box, and every contact's box and key for sealing. `http` is the HTTPS client for an
/// `https://` address. Always sealed — `id` opens what arrives and seals what leaves; there is no
/// plaintext fallback for the hosted relay.
pub fn transport_in(
    s: &Store,
    id: Identity,
    http: Option<Arc<dyn RelayHttp>>,
    addr: &str,
) -> R<RelayTransport> {
    let addr = seq_http_bridge::url_allowed(addr)?
        .as_str()
        .trim_end_matches('/')
        .to_string();
    let contacts = s.contacts().map_err(coded)?;
    let boxes = contacts
        .iter()
        .filter_map(|c| Some((c.id.clone(), c.relay_box.clone()?)))
        .collect();
    let keys = contacts
        .into_iter()
        .filter_map(|c| Some((c.id, c.key?)))
        .collect();
    Ok(RelayTransport {
        addr,
        my_box: my_box(s)?,
        boxes,
        keys,
        http,
        seal: Some(Arc::new(SealBoxIdentity(id))),
    })
}

/// Take what waits in this machine's box and apply each envelope; the number applied. An envelope
/// that fails to apply is skipped (counted nowhere else), never aborts the rest.
pub fn poll_in(s: &Store, t: &RelayTransport) -> R<usize> {
    let mut applied = 0;
    for env in t.poll()? {
        if s.apply_envelope(&env).is_ok() {
            applied += 1;
        }
    }
    Ok(applied)
}

impl Api {
    /// This person's card to hand to the other side (`relay_add_contact` reads it back there).
    pub fn relay_card(&self) -> R<Value> {
        let (name, id) = self.relay_who()?;
        card_in(&self.store.lock().unwrap(), &name, &id.key().to_hex())
    }

    /// Store a pasted card as a contact. Their key is what envelopes to them are sealed to.
    pub fn relay_add_contact(&self, card: Value) -> R<Contact> {
        add_contact_in(&self.store.lock().unwrap(), &card)
    }

    /// Where the hosted relay is: `https://` anywhere, `http://` only to this computer (the same
    /// rule as the connector bridge). `None` (or blank) clears it. A `seq-relay` WebSocket (`wss://` anywhere, `ws://`
    /// only to this computer) is the relay this person's computers meet on instead: the running peers take it at once,
    /// over the account's, and the member mailbox has none.
    pub fn relay_set_url(&self, url: Option<String>) -> R<()> {
        let url = match url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) if crate::peers::ws_net::is_ws(u) => {
                Some(crate::peers::ws_net::ws_url_allowed(u)?)
            }
            Some(u) => {
                seq_http_bridge::url_allowed(u)?;
                Some(u.to_string())
            }
            None => None,
        };
        (self.store.lock().unwrap())
            .set_kv(URL_KEY, url.as_deref().unwrap_or(""))
            .map_err(crate::e)?;
        if let Some(p) = self.live.get().and_then(|l| l.peers.get()) {
            let ws = url.filter(|u| crate::peers::ws_net::is_ws(u));
            let _ = p.with(|m| {
                m.set_ws_relay(ws);
                Ok(())
            });
        }
        Ok(())
    }

    /// The relay set, when it is the member mailbox (not a WebSocket relay).
    fn mailbox_url(&self) -> R<Option<String>> {
        Ok(self
            .relay_url()?
            .filter(|u| !crate::peers::ws_net::is_ws(u)))
    }

    pub fn relay_url(&self) -> R<Option<String>> {
        let u = self.store.lock().unwrap().kv(URL_KEY).map_err(crate::e)?;
        Ok(u.filter(|u| !u.is_empty()))
    }

    /// The sealed transport to the stored relay. Never an unsealed one: with no machine key there is
    /// nothing to seal or open with, so this is an error rather than a plaintext fallback.
    pub fn relay_transport(&self) -> R<RelayTransport> {
        let addr = self.mailbox_url()?.ok_or(
            "no member relay URL is set (relay_set_url): a WebSocket relay holds no mailbox",
        )?;
        let (_, id) = self.relay_who()?;
        let http: Option<Arc<dyn RelayHttp>> = Some(Arc::new(HttpsRelay::new()?));
        transport_in(&self.store.lock().unwrap(), id, http, &addr)
    }

    /// Take what the relay holds for this machine and apply each envelope; the number applied.
    pub fn relay_poll(&self) -> R<usize> {
        let t = self.relay_transport()?;
        poll_in(&self.store.lock().unwrap(), &t)
    }

    /// Invite someone through the hosted relay. With no relay set, or a relay that does not take it, the invite is
    /// `not_sent` with the reason: nothing else carries it off this computer, so nothing reads as invited.
    pub fn members_invite(
        &self,
        project: String,
        by: String,
        invitee: String,
        role: Option<String>,
    ) -> R<Invite> {
        if self.mailbox_url()?.is_none() {
            return Err(crate::team::not_sent(NotSent::NoRelay));
        }
        let t = self
            .relay_transport()
            .map_err(|e| crate::team::not_sent(NotSent::Unreachable(e)))?;
        crate::team::members_invite_in(
            &self.store.lock().unwrap(),
            &t,
            &project,
            &by,
            &invitee,
            role.as_deref(),
        )
    }

    /// `members_accept` delivered through the hosted relay; `members_accept` keeps the loopback.
    pub fn members_accept_relay(
        &self,
        code: String,
        me: String,
        name: Option<String>,
        share: Option<Vec<String>>,
    ) -> R<Value> {
        let t = self.relay_transport()?;
        crate::team::members_accept_in(
            &self.store.lock().unwrap(),
            &t,
            &code,
            &me,
            name.as_deref(),
            &share.unwrap_or_default(),
        )
    }

    /// This machine's key and the person id others reach it by: the running peer Machine's own,
    /// else the vault's one machine key (`id::MACHINE_KEY_LABEL`, loaded as `peers::machine` loads
    /// it) and a person id from the OS user name. One key per machine, never a second one.
    fn relay_who(&self) -> R<(String, Identity)> {
        if let Some(p) = self.live.get().and_then(|l| l.peers.get()) {
            if let Ok(me) = p.with_quiet(|m| Ok((m.me().person_id.clone(), m.id.clone()))) {
                return Ok(me);
            }
        }
        let id = seq_peer::id::machine_identity(&crate::peers::vault::OsVault)?;
        Ok((crate::peers::machine::person_id_for(&Api::user_name()), id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{members_accept_in, members_invite_in, members_list_in};
    use crate::{Api, NoEvents};
    use sequence_core::approval::ApprovalHub;
    use sequence_core::members::Role;
    use sequence_core::sync::Mutex;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// The hosted relay in memory, keyed by box: `POST /box/<b>` queues the body under `<b>`,
    /// `GET /box/<b>` drains it as a JSON array. Every body it ever held stays readable for the test.
    #[derive(Default)]
    struct Fake {
        boxes: Mutex<HashMap<String, Vec<String>>>,
        seen: Mutex<Vec<String>>,
    }
    impl RelayHttp for Fake {
        fn call(
            &self,
            _base: &str,
            method: &str,
            path: &str,
            body: &str,
        ) -> Result<(u16, String), String> {
            let id = path.strip_prefix("/box/").unwrap_or("");
            if method == "POST" {
                self.seen.lock().unwrap().push(body.into());
                self.boxes
                    .lock()
                    .unwrap()
                    .entry(id.into())
                    .or_default()
                    .push(body.into());
                return Ok((204, String::new()));
            }
            // The real relay's read rule: a post address is never read; a secret takes its post address's mail.
            if id.starts_with("pbx_") {
                return Ok((404, String::new()));
            }
            let mut b = self.boxes.lock().unwrap();
            let q: Vec<String> = [id.to_string(), sequence_core::memberrelay::post_address(id)]
                .iter()
                .flat_map(|k| b.remove(k).unwrap_or_default())
                .collect();
            Ok((200, format!("[{}]", q.join(","))))
        }
    }

    /// One person's half of the world: their store and their machine key.
    fn person(seed: u8) -> (Store, Identity) {
        (
            Store::memory_db().unwrap(),
            Identity::from_seed(&[seed; 32]),
        )
    }

    fn transport(s: &Store, id: &Identity, http: &Arc<Fake>) -> RelayTransport {
        transport_in(s, id.clone(), Some(http.clone()), "https://relay.example").unwrap()
    }

    /// Both people paste the other's card, then `project` is shared: an invite sealed into Bo's
    /// box, an accept sealed back into Alex's. Returns the invite Alex made.
    fn setup() -> (Store, Store, Arc<Fake>, Identity, Identity) {
        let http = Arc::new(Fake::default());
        let (sa, ida) = person(1);
        let (sb, idb) = person(2);
        let card_b = card_in(&sb, "bo", &idb.key().to_hex()).unwrap();
        let card_a = card_in(&sa, "alex", &ida.key().to_hex()).unwrap();
        add_contact_in(&sa, &card_b).unwrap();
        add_contact_in(&sb, &card_a).unwrap();
        (sa, sb, http, ida, idb)
    }

    #[test]
    fn two_people_invite_and_accept_through_a_sealed_relay() {
        let (sa, sb, http, ida, idb) = setup();
        let ta = transport(&sa, &ida, &http);
        let inv = members_invite_in(&sa, &ta, "proj", "alex", "bo", None).unwrap();
        assert_eq!(members_list_in(&sa, "proj").unwrap()[0].role, Role::Owner);

        // Bo polls: the invite Alex sealed into Bo's box lands as pending.
        let tb = transport(&sb, &idb, &http);
        assert_eq!(poll_in(&sb, &tb), Ok(1));
        let pending = sb.invites("proj").unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].code, inv.code);
        assert_eq!(pending[0].state, "pending");

        // Bo accepts; the accept goes sealed to Alex's key into Alex's box.
        members_accept_in(&sb, &tb, &inv.code, "bo", Some("Bo"), &[]).unwrap();
        assert!(sb.member("proj", "bo").unwrap().is_some());

        // Alex polls: Bo is a member of the project.
        assert_eq!(poll_in(&sa, &ta), Ok(1));
        let m = sa.member("proj", "bo").unwrap().unwrap();
        assert_eq!(m.role, Role::Member);
        assert_eq!(
            sa.invites("proj").unwrap()[0].accepted_by.as_deref(),
            Some("bo")
        );
    }

    /// What `Api::members_accept_relay` runs (it only wraps `members_accept_in` over the sealed
    /// transport): the second member accepts the invite through the relay and joins on both sides.
    #[test]
    fn accept_relay_joins_the_second_member() {
        let (sa, sb, http, ida, idb) = setup();
        let ta = transport(&sa, &ida, &http);
        let inv = members_invite_in(&sa, &ta, "proj", "alex", "bo", None).unwrap();
        assert_eq!(members_list_in(&sa, "proj").unwrap().len(), 1);

        let tb = transport(&sb, &idb, &http);
        assert_eq!(poll_in(&sb, &tb), Ok(1));
        members_accept_in(&sb, &tb, &inv.code, "bo", Some("Bo"), &[]).unwrap();

        assert_eq!(poll_in(&sa, &ta), Ok(1));
        assert_eq!(members_list_in(&sa, "proj").unwrap().len(), 2);
        assert_eq!(sa.member("proj", "bo").unwrap().unwrap().role, Role::Member);
        assert!(sb.member("proj", "bo").unwrap().is_some());
    }

    #[test]
    fn the_relay_only_ever_sees_ciphertext() {
        let (sa, sb, http, ida, idb) = setup();
        let ta = transport(&sa, &ida, &http);
        let inv = members_invite_in(&sa, &ta, "proj", "alex", "bo", None).unwrap();
        let tb = transport(&sb, &idb, &http);
        assert_eq!(poll_in(&sb, &tb), Ok(1));
        members_accept_in(&sb, &tb, &inv.code, "bo", Some("Bo"), &[]).unwrap();

        // Everything the relay ever held is the sealed wrapper: no invite code, no names, no kind.
        let held = http.seen.lock().unwrap().clone();
        assert_eq!(held.len(), 2, "the invite and the accept");
        for body in &held {
            assert!(body.starts_with("{\"v\":1,\"sealed\":\""), "{body}");
            for s in [
                &inv.code, "alex", "bo", "proj", "kind", "invite", "from_box",
            ] {
                assert!(!body.contains(s), "the relay saw plaintext {s}: {body}");
            }
        }
        // The queued accept is ciphertext too; a GET hands back no envelope fields to the relay.
        let queued: Vec<String> = http
            .boxes
            .lock()
            .unwrap()
            .values()
            .flatten()
            .cloned()
            .collect();
        assert_eq!(queued.len(), 1);
        assert!(
            queued[0].starts_with("{\"v\":1,\"sealed\":\""),
            "{queued:?}"
        );
        assert!(!queued[0].contains(&inv.code));
    }

    /// A real mailbox on this computer, as `seq-node --host-mailbox` runs it; its `http://127.0.0.1:<port>` address.
    fn host_mailbox() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || sequence_core::memberrelay::serve(l));
        url
    }

    /// What the host's own process can do with a box: a raw HTTP call to its mailbox.
    fn raw(url: &str, method: &str, path: &str, body: &str) -> String {
        use std::io::{Read, Write};
        let mut c = std::net::TcpStream::connect(url.trim_start_matches("http://")).unwrap();
        write!(
            c,
            "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        out.split_once("\r\n\r\n")
            .map(|x| x.1.to_string())
            .unwrap_or_default()
    }

    /// H1 (docs/plans/PLAN-ladder-and-hosting.md): each friend hosts a mailbox and polls only their own. An
    /// invite sent while the invitee is offline waits, sealed, in the invitee's mailbox (the one on their card), and
    /// is paid out on their next poll. The host holds only ciphertext.
    #[test]
    fn friends_on_their_own_hosted_mailboxes_reach_each_other() {
        let (alex_relay, bo_relay) = (host_mailbox(), host_mailbox());
        let (sa, ida) = person(1);
        let (sb, idb) = person(2);
        sa.set_kv(URL_KEY, &alex_relay).unwrap();
        sb.set_kv(URL_KEY, &bo_relay).unwrap();
        let card_b = card_in(&sb, "bo", &idb.key().to_hex()).unwrap();
        let card_a = card_in(&sa, "alex", &ida.key().to_hex()).unwrap();
        let bo_box = card_b["relay_box"].as_str().unwrap().to_string();
        assert!(
            bo_box.starts_with(&format!("{bo_relay}/box/pbx_")),
            "{bo_box}"
        );
        assert!(
            !card_b.to_string().contains(&my_box(&sb).unwrap()),
            "the card never carries the box secret"
        );
        add_contact_in(&sa, &card_b).unwrap();
        add_contact_in(&sb, &card_a).unwrap();

        // Bo is offline: Alex invites, and the invite goes to Bo's mailbox, not Alex's.
        let ta = transport_in(&sa, ida, None, &alex_relay).unwrap();
        let inv = members_invite_in(&sa, &ta, "proj", "alex", "bo", None).unwrap();
        let path = format!("/box/{}", bo_box.rsplit_once("/box/").unwrap().1);
        // H5: Alex holds Bo's card, and the card's address takes nothing.
        assert!(raw(&bo_relay, "GET", &path, "").contains("cannot be read"));
        // Bo's box secret (on Bo's machine only) reads what is held, here to show it is ciphertext.
        let held = raw(
            &bo_relay,
            "GET",
            &format!("/box/{}", my_box(&sb).unwrap()),
            "",
        );
        assert!(held.starts_with("[{\"v\":1,\"sealed\":\""), "{held}");
        for plain in [inv.code.as_str(), "alex", "proj", "invite"] {
            assert!(!held.contains(plain), "the host read {plain}: {held}");
        }
        // The host's look took the mail; put it back as it was, and Bo's next poll pays it out.
        let one = &held[1..held.len() - 1];
        raw(&bo_relay, "POST", &path, one);
        let tb = transport_in(&sb, idb, None, &bo_relay).unwrap();
        assert_eq!(poll_in(&sb, &tb), Ok(1));
        assert_eq!(sb.invites("proj").unwrap()[0].code, inv.code);

        // The accept goes back to Alex's own mailbox the same way.
        members_accept_in(&sb, &tb, &inv.code, "bo", Some("Bo"), &[]).unwrap();
        assert_eq!(poll_in(&sa, &ta), Ok(1));
        assert_eq!(sa.member("proj", "bo").unwrap().unwrap().role, Role::Member);
    }

    /// The relay as the inviter meets it when it will not take the invite: it answers `status`, or cannot be reached.
    struct Down(Result<(u16, String), String>);
    impl RelayHttp for Down {
        fn call(&self, _: &str, _: &str, _: &str, _: &str) -> Result<(u16, String), String> {
            self.0.clone()
        }
    }

    fn api() -> Api {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        }
    }

    /// The reason a `not_sent` refusal carries, as the page reads it.
    fn not_sent(err: &str) -> Value {
        let v: Value = crate::json_from_str(err).unwrap();
        assert_eq!(v["code"], "not_sent", "{err}");
        v["detail"].clone()
    }

    /// An invite reads as made only when it left this computer. With no relay nothing leaves, so the answer is
    /// `not_sent` (no relay) and no invite or member is written; someone who is not a contact, a relay that cannot be
    /// reached and one that refuses are each `not_sent` with that reason and leave no open invite; a relay that takes it
    /// answers the invite.
    #[test]
    fn an_invite_is_made_only_when_it_leaves_this_computer() {
        let app = api();
        let err = app
            .members_invite("workspace:w".into(), "me".into(), "bo".into(), None)
            .unwrap_err();
        assert_eq!(not_sent(&err), json!({ "reason": "no_relay" }));
        let s = app.store.lock().unwrap();
        assert!(
            s.invites("workspace:w").unwrap().is_empty(),
            "no invite is kept"
        );
        assert!(members_list_in(&s, "workspace:w").unwrap().is_empty());
        drop(s);

        // A code made on one computer is unknown on another: handing it over by hand joins nobody.
        let (sa, _) = person(1);
        let (sb, _) = person(2);
        let inv = members_invite_in(
            &sa,
            &sequence_core::members::Loopback::default(),
            "p",
            "alex",
            "bo",
            None,
        )
        .unwrap();
        let err = members_accept_in(
            &sb,
            &sequence_core::members::Loopback::default(),
            &inv.code,
            "bo",
            None,
            &[],
        )
        .unwrap_err();
        assert!(err.contains("no_such_invite"), "{err}");

        let (sa, _, _, ida, _) = setup();
        let up = Arc::new(Fake::default());
        let err = members_invite_in(&sa, &transport(&sa, &ida, &up), "proj", "alex", "cy", None)
            .unwrap_err();
        assert_eq!(
            not_sent(&err),
            json!({ "reason": "not_a_contact" }),
            "Cy is no contact"
        );
        assert!(
            up.seen.lock().unwrap().is_empty(),
            "the relay was never asked"
        );
        for (down, want) in [
            (
                Ok((503, "full".to_string())),
                json!({ "reason": "refused", "detail": 503 }),
            ),
            (
                Err("connection refused".to_string()),
                json!({ "reason": "unreachable", "detail": "connection refused" }),
            ),
        ] {
            let http: Arc<dyn RelayHttp> = Arc::new(Down(down));
            let t = transport_in(&sa, ida.clone(), Some(http), "https://relay.example").unwrap();
            let err = members_invite_in(&sa, &t, "proj", "alex", "bo", None).unwrap_err();
            assert_eq!(not_sent(&err), want);
        }
        assert!(
            sa.invites("proj")
                .unwrap()
                .iter()
                .all(|i| i.state != "pending"),
            "an invite the relay did not take is not open"
        );

        let http = Arc::new(Fake::default());
        let inv = members_invite_in(
            &sa,
            &transport(&sa, &ida, &http),
            "proj",
            "alex",
            "bo",
            None,
        )
        .unwrap();
        assert_eq!(inv.state, "pending");
        assert_eq!(http.seen.lock().unwrap().len(), 1, "the relay holds it");
    }

    #[test]
    fn a_bad_card_is_refused() {
        let (s, id) = person(3);
        let good = card_in(&s, "cy", &id.key().to_hex()).unwrap();
        let (key, b) = (
            good["key"].as_str().unwrap(),
            good["relay_box"].as_str().unwrap(),
        );
        assert_eq!(add_contact_in(&s, &good).unwrap().key.as_deref(), Some(key));
        for bad in [
            json!({"name": "x", "key": "not-hex", "relay_box": b}),
            json!({"name": "x", "key": "AB".repeat(32), "relay_box": b}),
            json!({"name": "x", "key": "ab".repeat(31), "relay_box": b}),
            json!({"name": "x", "key": key, "relay_box": "box_short"}),
            json!({"name": "x", "key": key, "relay_box": "0123456789abcdef0123456789abcdef01234567"}),
            json!({"name": "x", "relay_box": b}),
            json!({"name": "x", "key": key}),
            json!({"name": "x", "key": key, "relay_box": format!("ftp://relay.example/box/{b}")}),
            json!({"name": "x", "key": key, "relay_box": format!("http://relay.example/box/{b}")}),
            json!({"name": "x", "key": key, "relay_box": "https://relay.example/box/box_short"}),
        ] {
            assert!(add_contact_in(&s, &bad).is_err(), "{bad}");
        }
        assert_eq!(
            s.contacts().unwrap().len(),
            1,
            "only the good card was stored"
        );
        // A box addressed on an https relay is a good card too.
        let on_relay = json!({"name": "dee", "key": key, "relay_box": format!("https://relay.example/box/{b}")});
        assert!(add_contact_in(&s, &on_relay).is_ok());
    }

    #[test]
    fn the_relay_url_must_be_https_or_loopback() {
        let api = api();
        assert!(api
            .relay_set_url(Some("http://example.com".into()))
            .is_err());
        assert!(api.relay_url().unwrap().is_none());
        assert!(api
            .relay_set_url(Some("http://127.0.0.1:8799".into()))
            .is_ok());
        assert_eq!(
            api.relay_url().unwrap().as_deref(),
            Some("http://127.0.0.1:8799")
        );
        assert!(api
            .relay_set_url(Some("https://x.workers.dev".into()))
            .is_ok());
        assert_eq!(
            api.relay_url().unwrap().as_deref(),
            Some("https://x.workers.dev")
        );
        api.relay_set_url(None).unwrap();
        assert!(api.relay_url().unwrap().is_none());
        // With no URL there is no transport at all (and no vault is touched).
        assert!(api.relay_transport().is_err());
    }

    /// A `seq-relay` WebSocket is a relay for this person's computers: `wss://` anywhere, `ws://` only to this
    /// computer, and never the member mailbox (no box is addressed on it, no mailbox transport is made for it).
    #[test]
    fn a_websocket_relay_is_wss_or_loopback_ws_and_never_the_mailbox() {
        let api = api();
        for bad in [
            "ws://relay.example",
            "ws://192.168.1.5:8787",
            "wss://user@relay.example",
        ] {
            assert!(api.relay_set_url(Some(bad.into())).is_err(), "{bad}");
            assert!(api.relay_url().unwrap().is_none(), "{bad} was kept");
        }
        api.relay_set_url(Some("wss://relay.example/".into()))
            .unwrap();
        assert_eq!(
            api.relay_url().unwrap().as_deref(),
            Some("wss://relay.example")
        );
        let s = api.store.lock().unwrap();
        assert_eq!(ws_relay_in(&s).as_deref(), Some("wss://relay.example"));
        let card = card_in(&s, "rae", &"ab".repeat(32)).unwrap();
        assert!(
            !card["relay_box"].as_str().unwrap().contains("://"),
            "{card}"
        );
        drop(s);
        let err = api.relay_transport().err().unwrap();
        assert!(err.contains("WebSocket"), "{err}");
        api.relay_set_url(Some("ws://127.0.0.1:8787".into()))
            .unwrap();
        assert_eq!(
            ws_relay_in(&api.store.lock().unwrap()).as_deref(),
            Some("ws://127.0.0.1:8787")
        );
        // A value edited in the store keeps the rule: a query (or anything relay_set_url refuses) is no relay.
        (api.store.lock().unwrap())
            .set_kv(URL_KEY, "wss://relay.example/?room=1")
            .unwrap();
        assert_eq!(ws_relay_in(&api.store.lock().unwrap()), None);
        // Positive control: an https relay is the mailbox again, and no WebSocket relay is left.
        api.relay_set_url(Some("https://x.workers.dev".into()))
            .unwrap();
        assert_eq!(ws_relay_in(&api.store.lock().unwrap()), None);
    }
}
