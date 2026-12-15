//! A person's own mailbox in the app (`seq_peer::mailbox`; the Worker is `deploy/mailbox`): a fallback for when a
//! frame cannot reach its machine. Direct iroh comes first, as before. When the machine a frame is for (a chat's host,
//! or a member a host owes log entries) has been away for [`MAIL_AFTER_MS`], the frame also goes, sealed for that
//! machine, into the mailbox its profile names. A machine takes its own mail when it starts and stays subscribed while
//! it runs; what it takes goes into the chat's session as if it came over the link, so the sessions' own frame numbers
//! drop a repeat. The sender's outbox and the host's log keep every frame until the machine's own receipt or ack: a
//! mailbox is never trusted to deliver, only to keep.
use super::machine::{Machine, R};
use seq_peer::id::{Identity, KeyId};
use seq_peer::mailbox::{self as mb, Drop, Item, Refusal, SignedList};
use seq_peer::transport::{LinkStatus, Received, Route, Transport, TransportError, Wake};
use seq_peer::wire::{Frame, SignedEnvelope};
#[cfg(any(test, feature = "testing"))]
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
#[cfg(any(test, feature = "testing"))]
use std::sync::Arc;

/// The mailbox template's page: its README's first line is Cloudflare's Deploy button, which copies it into the
/// person's GitHub and deploys it to their own Cloudflare account.
pub const TEMPLATE: &str = "https://github.com/naidx0/sequence-mailbox";
/// How long a machine is away before what waits for it also goes to its mailbox.
pub const MAIL_AFTER_MS: i64 = 10_000;
/// A drop the mailbox could not keep now (busy, full, unreachable) is tried again after this.
pub const RETRY_MS: i64 = 60_000;
/// Log entries a host drops for one machine at most (a mailbox keeps 256 from one sender).
pub const OWED_MAX: usize = 256;

/// Why a mailbox call did not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxError {
    Refused(Refusal),
    /// The Worker is someone else's.
    NotOwner,
    /// A newer list is there already.
    Stale,
    Unreachable(String),
}

impl BoxError {
    fn later(&self) -> bool {
        match self {
            BoxError::Refused(r) => r.later(),
            BoxError::Unreachable(_) => true,
            _ => false,
        }
    }

    pub fn why(&self) -> String {
        match self {
            BoxError::Refused(r) => r.code().into(),
            BoxError::NotOwner => "not_owner".into(),
            BoxError::Stale => "stale".into(),
            BoxError::Unreachable(w) => w.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxEvent {
    /// A drop, a list or a wipe: done, or why not.
    Done {
        ticket: u64,
        result: Result<(), BoxError>,
    },
    /// Mail for this machine, from its own mailbox.
    Mail(Vec<Item>),
    /// The subscription to this machine's own mailbox came up, or went down (and why).
    Link { up: bool, why: Option<String> },
}

/// What the app needs from the network for mailboxes. The real one is `MailboxNet` (HTTPS for drops and the list, a
/// WebSocket for pickup); tests use [`MemPost`]'s handles.
pub trait Mailboxes: Send {
    /// Store this machine's signed list in its own mailbox at `url`.
    fn put_list(&mut self, url: &str, owner: KeyId, list: SignedList) -> u64;
    /// Drop into `owner`'s mailbox at `url`.
    fn drop_to(&mut self, url: &str, owner: KeyId, d: Drop) -> u64;
    /// Take this machine's mail at the address and stay subscribed; `None` stops.
    fn subscribe(&mut self, to: Option<(String, Identity)>);
    /// Mail this machine has kept: the mailbox may delete it.
    fn ack(&mut self, ids: Vec<String>);
    /// Delete this machine's list and mail at `url`.
    fn wipe(&mut self, url: &str, id: Identity) -> u64;
    fn take(&mut self) -> Vec<BoxEvent>;
    /// What to notify when an event is ready (the pump's wake).
    fn set_wake(&mut self, _w: Wake) {}
}

/// A transport that hands a session the frames its mailbox kept before what the link carries.
pub(crate) struct WithMail<'a> {
    pub(crate) mail: VecDeque<(KeyId, Vec<u8>)>,
    pub(crate) t: &'a mut dyn Transport,
}

impl Transport for WithMail<'_> {
    fn local(&self) -> KeyId {
        self.t.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        self.t.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        match self.mail.pop_front() {
            Some((from, bytes)) => Some(Received::Frame { from, bytes }),
            None => self.t.try_recv(),
        }
    }
    fn status(&self) -> LinkStatus {
        self.t.status()
    }
}

/// This machine's own mailbox as the store keeps it (`mailbox`): its address, the list last stored there, and how it
/// stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    pub url: Option<String>,
    pub ver: u64,
    pub keys: Vec<KeyId>,
    pub owners: Vec<KeyId>,
    /// `checking`, `on` or `error`.
    pub state: String,
    pub error: Option<String>,
}

/// What waits for a machine: a member's own frame for its host, or a log entry a host owes a member.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Slot {
    Out {
        chat: String,
        seq: u64,
    },
    Owed {
        chat: String,
        to: KeyId,
        host_seq: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    Waiting,
    Sending(u64),
    Kept,
    Later(i64),
    /// This mailbox will not keep it (a refusal that will not change): it waits for the machine.
    Never,
}

#[derive(Debug, Clone)]
struct Wait {
    to: KeyId,
    /// A message this person wrote: the chat shows how it stands.
    shown: bool,
    stand: Stand,
}

#[derive(Debug, Clone)]
enum Ticket {
    Drop(Slot),
    List {
        ver: u64,
        keys: Vec<KeyId>,
        owners: Vec<KeyId>,
    },
    Wipe,
}

#[derive(Default)]
pub(crate) struct MailState {
    pub(crate) net: Option<Box<dyn Mailboxes>>,
    pub(crate) mine: Mine,
    /// Other machines' mailboxes, from their signed profiles (stored as `mailboxes`).
    pub(crate) addrs: BTreeMap<KeyId, String>,
    /// Frames from this machine's mailbox, by chat, for the next receive.
    pub(crate) inbox: HashMap<String, VecDeque<(KeyId, Vec<u8>)>>,
    /// Mail taken this pump: acked once the store has what it carried.
    taken: Vec<String>,
    waits: BTreeMap<Slot, Wait>,
    tickets: HashMap<u64, Ticket>,
    /// Since when each machine a chat waits on has been away, by chat.
    away: HashMap<(String, KeyId), i64>,
    subscribed: Option<String>,
    up: bool,
}

impl MailState {
    pub(crate) fn next_deadline(&self, now: i64) -> Option<i64> {
        let mut next: Option<i64> = None;
        let mut add = |at: i64| next = Some(next.map_or(at, |n| n.min(at)));
        if self.net.is_some() {
            for since in self.away.values() {
                if now - since < MAIL_AFTER_MS {
                    add(since + MAIL_AFTER_MS);
                }
            }
            for w in self.waits.values() {
                if let Stand::Later(at) = w.stand {
                    add(at);
                }
            }
        }
        next
    }
}

fn slot_chat(s: &Slot) -> &str {
    match s {
        Slot::Out { chat, .. } | Slot::Owed { chat, .. } => chat,
    }
}

/// Whether a host's log frame carries a chat message `me` wrote.
fn mine_in(bytes: &[u8], me: &KeyId) -> bool {
    let Ok(o) = SignedEnvelope::open(bytes) else {
        return false;
    };
    match o.payload.frame {
        Frame::Log { entry, .. } => {
            entry.key == *me
                && entry
                    .verify()
                    .is_ok_and(|e| matches!(e.payload.frame, Frame::Chat { .. }))
        }
        _ => false,
    }
}

impl Machine {
    /// Use `net` for mailboxes (the app's real one, or a test's); without it nothing goes to a mailbox.
    pub fn set_mailboxes(&mut self, net: Box<dyn Mailboxes>) {
        self.mail.net = Some(net);
        self.mail.subscribed = None;
    }

    /// This machine's own mailbox: `{ url, state, error }`.
    pub fn mailbox_view(&self) -> serde_json::Value {
        let m = &self.mail.mine;
        json!({ "url": m.url, "state": if m.url.is_some() { m.state.as_str() } else { "off" }, "error": m.error,
            "linked": self.mail.up })
    }

    /// Turn this machine's mailbox on at `url` (a Worker of `deploy/mailbox` the person deployed), or off with `None`:
    /// off wipes this machine's list and mail there. On is checked by storing this machine's signed list: it says
    /// `on` once the mailbox took it (`peers://mailbox`).
    pub fn set_mailbox(&mut self, url: Option<&str>, now: i64) -> R<serde_json::Value> {
        let url = match url {
            Some(u) => Some(mb::clean_url(u).ok_or("a mailbox address is https://")?),
            None => None,
        };
        if self.mail.net.is_none() {
            return Err("this build has no mailbox client".into());
        }
        if let Some(old) = self
            .mail
            .mine
            .url
            .clone()
            .filter(|o| Some(o) != url.as_ref())
        {
            let id = self.id.clone();
            if let Some(net) = self.mail.net.as_mut() {
                let t = net.wipe(&old, id);
                self.mail.tickets.insert(t, Ticket::Wipe);
                net.subscribe(None);
            }
            self.mail.subscribed = None;
        }
        self.mail.mine = Mine {
            url: url.clone(),
            ver: self.mail.mine.ver,
            state: if url.is_some() {
                "checking".into()
            } else {
                String::new()
            },
            ..Mine::default()
        };
        if url.is_none() {
            self.publish_mailbox(None, now)?;
        }
        self.save_mine()?;
        self.sync_list(now);
        Ok(self.mailbox_view())
    }

    fn save_mine(&mut self) -> R<()> {
        let mine = self.mail.mine.clone();
        self.save("mailbox", &mine)
    }

    /// This machine's profile names its mailbox (or none), and friends hear it.
    fn publish_mailbox(&mut self, url: Option<String>, now: i64) -> R<()> {
        let mut p = self.social.profile().clone();
        if p.mailbox == url {
            return Ok(());
        }
        p.mailbox = url;
        p.updated_at = now.max(p.updated_at + 1);
        let pic = self.picture.as_ref().map(|(_, b)| b.clone());
        self.social
            .set_profile(p, pic.as_deref())
            .map_err(|e| format!("{e:?}"))?;
        let profile = self.social.profile().clone();
        self.save("profile", &profile)
    }

    /// What the store kept: this machine's mailbox and the others' addresses.
    pub(crate) fn mail_load(&mut self) -> R<()> {
        self.mail.mine = self.db.get("mailbox")?.unwrap_or_default();
        self.mail.addrs = self.db.get("mailboxes")?.unwrap_or_default();
        Ok(())
    }

    /// A friend's or teammate's profile came: keep the mailbox it names (or that it names none now).
    pub(crate) fn mail_note_profile(&mut self, key: &KeyId) {
        let url = self.social.profile_of(key).and_then(|p| p.mailbox.clone());
        if self.mail.addrs.get(key) == url.as_ref() {
            return;
        }
        match url {
            Some(u) => self.mail.addrs.insert(*key, u),
            None => self.mail.addrs.remove(key),
        };
        let addrs = self.mail.addrs.clone();
        if let Err(e) = self.save("mailboxes", &addrs) {
            self.note_error(e);
        }
    }

    /// Who may drop into this machine's mailbox (at most `MAX_KEYS` of [`Machine::droppers`]), and which other keys
    /// may keep a mailbox beside it (this person's other computers).
    fn list_keys(&self) -> (Vec<KeyId>, Vec<KeyId>) {
        let me = self.key();
        let mut owners = self.answering_keys();
        owners.retain(|k| *k != me);
        owners.sort();
        owners.dedup();
        (
            self.droppers().into_iter().take(mb::MAX_KEYS).collect(),
            owners,
        )
    }

    /// Everyone who may drop into this machine's mailbox: friends, teammates, linked computers, and the people of its
    /// chats.
    fn droppers(&self) -> BTreeSet<KeyId> {
        let mut keys: BTreeSet<KeyId> = self.trusted_keys();
        for c in self.hosted_ids() {
            if let Some(s) = self.hosted(&c) {
                keys.extend(s.roster().people.iter().map(|p| p.key));
            }
        }
        for c in self.joined_ids() {
            if let Some(s) = self.joined_session(&c) {
                keys.insert(s.host());
                if let Some(r) = s.roster() {
                    keys.extend(r.people.iter().map(|p| p.key));
                }
            }
        }
        keys.remove(&self.key());
        keys
    }

    /// Store this machine's list again when who may drop changed (or it never went), and keep subscribed.
    fn sync_list(&mut self, now: i64) {
        let Some(url) = self.mail.mine.url.clone() else {
            return;
        };
        if self.mail.net.is_none()
            || self
                .mail
                .tickets
                .values()
                .any(|t| matches!(t, Ticket::List { .. }))
        {
            return;
        }
        let (keys, owners) = self.list_keys();
        let fresh = self.mail.mine.state == "checking"
            || (self.mail.mine.state == "on"
                && (keys != self.mail.mine.keys || owners != self.mail.mine.owners));
        if fresh {
            let ver = (self.mail.mine.ver + 1).max(now.max(0) as u64);
            let list = mb::sign_list(&self.id, ver, &keys, &owners, now);
            let me = self.key();
            if let Some(net) = self.mail.net.as_mut() {
                let t = net.put_list(&url, me, list);
                self.mail
                    .tickets
                    .insert(t, Ticket::List { ver, keys, owners });
            }
        }
        if self.mail.mine.state == "on" && self.mail.subscribed.as_deref() != Some(url.as_str()) {
            let id = self.id.clone();
            if let Some(net) = self.mail.net.as_mut() {
                net.subscribe(Some((url.clone(), id)));
            }
            self.mail.subscribed = Some(url);
        }
    }

    /// Before the sessions receive: what the mailbox client heard. Mail goes to its chat's session (a member's frame to
    /// the chat this machine hosts, the host's log entry to a chat it is in); results move what waits.
    pub(crate) fn mail_in(&mut self, now: i64) {
        let may_drop = self.droppers();
        let Some(net) = self.mail.net.as_mut() else {
            return;
        };
        if let Some(w) = self.net.wake() {
            net.set_wake(w);
        }
        let events = net.take();
        let me = self.key();
        let mut junk = vec![];
        for ev in events {
            match ev {
                BoxEvent::Mail(items) => {
                    let mut frames: Vec<(String, KeyId, u64, String, Vec<u8>)> = vec![];
                    for item in items {
                        let Some(plain) = mb::open_item(&self.id, &item) else {
                            junk.push(item.id);
                            continue;
                        };
                        if plain.starts_with(seq_peer::env::JobPacket::PREFIX) {
                            if self.receive_job(item.from, &plain).is_ok() {
                                self.mail.taken.push(item.id);
                            }
                            continue;
                        }
                        let Ok(o) = SignedEnvelope::open(&plain) else {
                            junk.push(item.id);
                            continue;
                        };
                        let chat = o.payload.chat.clone();
                        let for_host = self.hosted(&chat).is_some()
                            && o.key != me
                            && o.payload.frame.sequenced();
                        let for_member = self
                            .joined_session(&chat)
                            .is_some_and(|s| s.host() == o.key)
                            && matches!(o.payload.frame, Frame::Log { .. } | Frame::LogSkip { .. });
                        let have =
                            self.hosted(&chat).is_some() || self.joined_session(&chat).is_some();
                        match mail_for(for_host || for_member, have, may_drop.contains(&o.key)) {
                            Mail::Take => frames.push((chat, o.key, o.payload.seq, item.id, plain)),
                            Mail::Junk => junk.push(item.id),
                            // A chat this machine does not have (yet): left in the mailbox, it comes again next time.
                            Mail::Wait => {}
                        }
                    }
                    // A member's frames apply in its own order.
                    frames.sort_by(|a, b| (&a.0, a.1, a.2).cmp(&(&b.0, b.1, b.2)));
                    for (chat, from, _, id, plain) in frames {
                        self.mail
                            .inbox
                            .entry(chat)
                            .or_default()
                            .push_back((from, plain));
                        self.mail.taken.push(id);
                    }
                }
                BoxEvent::Done { ticket, result } => self.mail_done(ticket, result, now),
                BoxEvent::Link { up, why } => {
                    // The client reconnects by itself: subscribing again here would only restart its backoff.
                    self.mail.up = up;
                    self.mail.mine.error = if up { None } else { why };
                    let view = self.mailbox_view();
                    self.emit("peers://mailbox", view);
                }
            }
        }
        if !junk.is_empty() {
            if let Some(net) = self.mail.net.as_mut() {
                net.ack(junk);
            }
        }
    }

    fn mail_done(&mut self, ticket: u64, result: Result<(), BoxError>, now: i64) {
        match self.mail.tickets.remove(&ticket) {
            Some(Ticket::Drop(slot)) => {
                let Some(w) = self.mail.waits.get_mut(&slot) else {
                    return;
                };
                w.stand = match &result {
                    Ok(()) => Stand::Kept,
                    Err(e) if e.later() => Stand::Later(now + RETRY_MS),
                    Err(_) => Stand::Never,
                };
                if w.stand == Stand::Kept {
                    let (to, shown) = (w.to, w.shown);
                    if shown {
                        self.show_wait(&slot, &to, "kept");
                    }
                }
            }
            Some(Ticket::List { ver, keys, owners }) => {
                match result {
                    Ok(()) => {
                        let first = self.mail.mine.state != "on";
                        self.mail.mine.ver = ver;
                        self.mail.mine.keys = keys;
                        self.mail.mine.owners = owners;
                        self.mail.mine.state = "on".into();
                        self.mail.mine.error = None;
                        if first {
                            let url = self.mail.mine.url.clone();
                            if let Err(e) = self.publish_mailbox(url, now) {
                                self.note_error(e);
                            }
                        }
                    }
                    // A newer list is there (another run of this machine): the next one goes past it.
                    Err(BoxError::Stale) => self.mail.mine.ver = self.mail.mine.ver.max(ver),
                    Err(e) => {
                        self.mail.mine.state = "error".into();
                        self.mail.mine.error = Some(e.why());
                    }
                }
                if let Err(e) = self.save_mine() {
                    self.note_error(e);
                }
                let view = self.mailbox_view();
                self.emit("peers://mailbox", view);
                self.sync_list(now);
            }
            Some(Ticket::Wipe) | None => {}
        }
    }

    fn show_wait(&mut self, slot: &Slot, to: &KeyId, state: &str) {
        let (chat, of) = match slot {
            Slot::Out { chat, seq } => (chat.clone(), json!({ "of": seq })),
            Slot::Owed { chat, host_seq, .. } => (chat.clone(), json!({ "host_seq": host_seq })),
        };
        let name = self.name_in(&chat, to);
        let mut v = json!({ "chat_id": chat, "state": state, "to": name, "key": to });
        if let (Some(v), Some(o)) = (v.as_object_mut(), of.as_object()) {
            v.extend(o.clone());
        }
        self.emit("peer://mailbox", v);
    }

    /// A person's name in a chat, by their key.
    fn name_in(&self, chat: &str, key: &KeyId) -> String {
        let roster = self
            .hosted(chat)
            .map(|s| s.roster())
            .or_else(|| self.joined_session(chat).and_then(|s| s.roster()));
        roster
            .and_then(|r| r.person_by_key(key))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| key.short())
    }

    /// After the store has this pump's state: ack the mail it took, keep this machine's list current, and drop what
    /// has waited [`MAIL_AFTER_MS`] for a machine that is away into that machine's mailbox.
    pub(crate) fn mail_out(&mut self, now: i64) {
        if self.mail.net.is_none() {
            return;
        }
        let taken = std::mem::take(&mut self.mail.taken);
        if !taken.is_empty() {
            if let Some(net) = self.mail.net.as_mut() {
                net.ack(taken);
            }
        }
        self.sync_list(now);
        let me = self.key();
        let linked: HashSet<KeyId> = self.net.peers().iter().map(|p| p.key).collect();
        // Machines something already waits for: their frames stay listed until they are taken, even once back.
        let had: HashSet<(String, KeyId)> = self
            .mail
            .waits
            .iter()
            .map(|(s, w)| (slot_chat(s).to_string(), w.to))
            .collect();
        // What still waits, and what is due for a mailbox now (in order): (slot, machine, frame).
        let mut present: HashSet<Slot> = HashSet::new();
        let mut due: Vec<(Slot, KeyId, Vec<u8>)> = vec![];
        let mut away: HashMap<(String, KeyId), i64> = HashMap::new();
        let mut is_due = |chat: &str, k: KeyId, map: &HashMap<(String, KeyId), i64>| -> bool {
            let since = map.get(&(chat.to_string(), k)).copied().unwrap_or(now);
            away.insert((chat.to_string(), k), since);
            now - since >= MAIL_AFTER_MS
        };
        for chat in self.joined_ids() {
            let Some(s) = self.joined_session(&chat) else {
                continue;
            };
            let host = s.host();
            let gone = s.ended().is_some() || linked.contains(&host);
            if s.outbox_len() == 0 || (gone && !had.contains(&(chat.clone(), host))) {
                continue;
            }
            let now_due = !gone && is_due(&chat, host, &self.mail.away);
            for (seq, bytes) in s.outbox() {
                let slot = Slot::Out {
                    chat: chat.clone(),
                    seq,
                };
                present.insert(slot.clone());
                if now_due {
                    due.push((slot, host, bytes.to_vec()));
                }
            }
        }
        for chat in self.hosted_ids() {
            let Some(s) = self.hosted(&chat) else {
                continue;
            };
            for p in &s.roster().people {
                let here = s.is_online(&p.key) || linked.contains(&p.key);
                if p.key == me || (here && !had.contains(&(chat.clone(), p.key))) {
                    continue;
                }
                let owed = s.owed(&p.key, OWED_MAX);
                if owed.is_empty() {
                    continue;
                }
                let now_due = !here && is_due(&chat, p.key, &self.mail.away);
                for (host_seq, bytes) in owed {
                    let slot = Slot::Owed {
                        chat: chat.clone(),
                        to: p.key,
                        host_seq,
                    };
                    present.insert(slot.clone());
                    if now_due {
                        due.push((slot, p.key, bytes));
                    }
                }
            }
        }
        self.mail.away = away;
        // What no longer waits: its machine took it (or the chat went). A shown entry says it was read.
        let gone: Vec<(Slot, Wait)> = self
            .mail
            .waits
            .iter()
            .filter(|(s, _)| !present.contains(*s))
            .map(|(s, w)| (s.clone(), w.clone()))
            .collect();
        for (slot, w) in gone {
            self.mail.waits.remove(&slot);
            if w.shown {
                self.show_wait(&slot, &w.to, "read");
            }
        }
        // Each machine's frames go in order: one waits until the one before it is kept.
        let mut blocked: HashSet<(String, KeyId)> = HashSet::new();
        for (slot, to, bytes) in due {
            let chat = slot_chat(&slot).to_string();
            if !self.mail.waits.contains_key(&slot) {
                let shown = match &slot {
                    Slot::Out { .. } => true,
                    Slot::Owed { .. } => mine_in(&bytes, &me),
                };
                self.mail.waits.insert(
                    slot.clone(),
                    Wait {
                        to,
                        shown,
                        stand: Stand::Waiting,
                    },
                );
                if shown {
                    self.show_wait(&slot, &to, "waiting");
                }
            }
            let stand = self.mail.waits[&slot].stand;
            let ready = match stand {
                Stand::Waiting => true,
                Stand::Later(at) => now >= at,
                _ => false,
            };
            let key = (chat, to);
            if blocked.contains(&key) {
                continue;
            }
            if stand != Stand::Kept {
                blocked.insert(key);
            }
            let Some(url) = self.mail.addrs.get(&to).cloned() else {
                continue;
            };
            if !ready {
                continue;
            }
            let Some(d) = mb::seal_drop(&self.id, &to, &bytes, now) else {
                if let Some(w) = self.mail.waits.get_mut(&slot) {
                    w.stand = Stand::Never;
                }
                continue;
            };
            if let Some(net) = self.mail.net.as_mut() {
                let t = net.drop_to(&url, to, d);
                self.mail.tickets.insert(t, Ticket::Drop(slot.clone()));
                if let Some(w) = self.mail.waits.get_mut(&slot) {
                    w.stand = Stand::Sending(t);
                }
            }
        }
    }
}

#[cfg(any(test, feature = "testing"))]
/// Every mailbox of an in-memory world, by address and owner: what the Worker keeps, with the same checks
/// (`seq_peer::mailbox::check_list`, `check_drop`), the per-sender share and the claim. Machines come and go; the
/// mailboxes stay (they stand for the person's Cloudflare account).
#[derive(Clone, Default)]
pub struct MemPost(Arc<Mutex<Post>>);

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct Post {
    boxes: HashMap<(String, KeyId), MemBox>,
    /// Which key claimed each address.
    roots: HashMap<String, (KeyId, Vec<KeyId>)>,
    down: bool,
    /// Every drop asked for, kept or not (tests read what a mailbox was offered).
    pub drops: usize,
}

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct MemBox {
    list: Option<mb::List>,
    items: Vec<Item>,
    /// Bumped by every kept drop, so a subscriber sees what is new.
    gen: u64,
}

#[cfg(any(test, feature = "testing"))]
/// One machine's view of a [`MemPost`].
pub struct MemMailbox {
    post: MemPost,
    sub: Option<(String, Identity)>,
    /// What this connection already handed over (the Worker sends each kept item once per connection).
    handed: HashSet<String>,
    seen_gen: u64,
    next: u64,
    events: VecDeque<BoxEvent>,
    up: bool,
}

#[cfg(any(test, feature = "testing"))]
impl MemPost {
    fn lock(&self) -> std::sync::MutexGuard<'_, Post> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A machine's mailbox client on this post.
    pub fn client(&self) -> MemMailbox {
        MemMailbox {
            post: self.clone(),
            sub: None,
            handed: HashSet::new(),
            seen_gen: 0,
            next: 0,
            events: VecDeque::new(),
            up: false,
        }
    }

    /// No mailbox can be reached (the internet is down), or again.
    pub fn set_down(&self, down: bool) {
        self.lock().down = down;
    }

    /// The envelopes kept for `owner` at `url`.
    pub fn kept(&self, url: &str, owner: &KeyId) -> usize {
        self.lock()
            .boxes
            .get(&(url.to_string(), *owner))
            .map_or(0, |b| b.items.len())
    }

    /// Whether `owner` has a list at `url`.
    pub fn has_list(&self, url: &str, owner: &KeyId) -> bool {
        self.lock()
            .boxes
            .get(&(url.to_string(), *owner))
            .is_some_and(|b| b.list.is_some())
    }

    /// Drops asked for so far.
    pub fn drops(&self) -> usize {
        self.lock().drops
    }
}

#[cfg(any(test, feature = "testing"))]
impl MemMailbox {
    fn ticket(&mut self, result: Result<(), BoxError>) -> u64 {
        self.next += 1;
        self.events.push_back(BoxEvent::Done {
            ticket: self.next,
            result,
        });
        self.next
    }
}

#[cfg(any(test, feature = "testing"))]
impl Mailboxes for MemMailbox {
    fn put_list(&mut self, url: &str, owner: KeyId, list: SignedList) -> u64 {
        let r = {
            let mut p = self.post.lock();
            if p.down {
                Err(BoxError::Unreachable("offline".into()))
            } else if let Some(l) = mb::check_list(&owner, &list) {
                let root = p.roots.entry(url.to_string()).or_insert((owner, vec![]));
                if root.0 == owner {
                    root.1 = l.owners.clone();
                }
                let may = root.0 == owner || root.1.contains(&owner);
                let b = p.boxes.entry((url.to_string(), owner)).or_default();
                if !may {
                    Err(BoxError::NotOwner)
                } else if b.list.as_ref().is_some_and(|o| o.ver >= l.ver) {
                    Err(BoxError::Stale)
                } else {
                    b.list = Some(l);
                    Ok(())
                }
            } else {
                Err(BoxError::Refused(Refusal::BadSig))
            }
        };
        self.ticket(r)
    }

    fn drop_to(&mut self, url: &str, owner: KeyId, d: Drop) -> u64 {
        let r = {
            let mut p = self.post.lock();
            p.drops += 1;
            if p.down {
                Err(BoxError::Unreachable("offline".into()))
            } else {
                match p.boxes.get_mut(&(url.to_string(), owner)) {
                    Some(b) => match b.list.as_ref().map(|l| mb::check_drop(l, &d, d.at)) {
                        None => Err(BoxError::Refused(Refusal::NoMailbox)),
                        Some(Err(r)) => Err(BoxError::Refused(r)),
                        Some(Ok(_)) => {
                            let from_sender = b.items.iter().filter(|i| i.from == d.from).count();
                            if b.items.iter().any(|i| i.id == d.id) {
                                Ok(())
                            } else if from_sender >= 256 || b.items.len() >= 1024 {
                                Err(BoxError::Refused(Refusal::Full))
                            } else {
                                b.items.push(Item {
                                    id: d.id,
                                    from: d.from,
                                    at: d.at,
                                    data: d.data,
                                });
                                b.gen += 1;
                                Ok(())
                            }
                        }
                    },
                    None => Err(BoxError::Refused(Refusal::NoMailbox)),
                }
            }
        };
        self.ticket(r)
    }

    fn subscribe(&mut self, to: Option<(String, Identity)>) {
        self.sub = to;
        self.handed.clear();
        self.seen_gen = 0;
        self.up = false;
    }

    fn ack(&mut self, ids: Vec<String>) {
        let Some((url, id)) = &self.sub else {
            return;
        };
        let mut p = self.post.lock();
        if let Some(b) = p.boxes.get_mut(&(url.clone(), id.key())) {
            b.items.retain(|i| !ids.contains(&i.id));
        }
    }

    fn wipe(&mut self, url: &str, id: Identity) -> u64 {
        self.post.lock().boxes.remove(&(url.to_string(), id.key()));
        self.ticket(Ok(()))
    }

    fn take(&mut self) -> Vec<BoxEvent> {
        if let Some((url, id)) = self.sub.clone() {
            let p = self.post.lock();
            let down = p.down;
            let b = p.boxes.get(&(url.clone(), id.key()));
            if down || b.is_none_or(|b| b.list.is_none()) {
                if self.up {
                    self.up = false;
                    self.handed.clear();
                    self.events.push_back(BoxEvent::Link {
                        up: false,
                        why: Some(if down { "offline" } else { "no_mailbox" }.into()),
                    });
                }
            } else if let Some(b) = b {
                if !self.up {
                    // The Worker's challenge: only the owner's signature over this nonce opens the box.
                    let nonce = format!("{:x}", b.gen ^ 0x5eed);
                    if !mb::check_pickup(&id.key(), &nonce, &mb::pickup_sig(&id, &nonce)) {
                        return self.events.drain(..).collect();
                    }
                    self.up = true;
                    self.events.push_back(BoxEvent::Link {
                        up: true,
                        why: None,
                    });
                }
                if b.gen != self.seen_gen || self.handed.len() < b.items.len() {
                    let fresh: Vec<Item> = b
                        .items
                        .iter()
                        .filter(|i| !self.handed.contains(&i.id))
                        .cloned()
                        .collect();
                    self.seen_gen = b.gen;
                    if !fresh.is_empty() {
                        self.handed.extend(fresh.iter().map(|i| i.id.clone()));
                        self.events.push_back(BoxEvent::Mail(fresh));
                    }
                }
            }
        }
        self.events.drain(..).collect()
    }
}

/// What a mailbox item becomes.
#[derive(Debug, PartialEq, Eq)]
enum Mail {
    Take,
    Junk,
    Wait,
}

/// Taken when its chat's session takes it; junk when its chat is here and does not, or its sender may no longer drop
/// here (a removed computer's mail for the chat that went with it); otherwise it waits for a chat not here yet.
fn mail_for(takes: bool, have_chat: bool, sender_may_drop: bool) -> Mail {
    if takes {
        Mail::Take
    } else if have_chat || !sender_may_drop {
        Mail::Junk
    } else {
        Mail::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mail from a computer no longer let drop here (removed, say), for a
    /// chat that went with it, is junk, not left to come again every time. The controls: mail for a chat here is
    /// taken or junked, and mail from someone still let drop waits for its chat.
    #[test]
    fn mail_from_a_sender_no_longer_let_drop_is_junk_not_left_for_good() {
        assert_eq!(
            mail_for(false, false, false),
            Mail::Junk,
            "a removed sender"
        );
        assert_eq!(
            mail_for(false, false, true),
            Mail::Wait,
            "a chat not here yet"
        );
        assert_eq!(mail_for(true, true, true), Mail::Take);
        assert_eq!(mail_for(false, true, true), Mail::Junk);
    }
}
