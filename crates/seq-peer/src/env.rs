//! The person's computers as one place, read side: one computer asks another computer of the same device circle a
//! command and gets one answer back, over the sealed `env` channel ([`CHANNEL`]).
//!
//! A question is a command name and a JSON argument object, as `sequence_core::chatapi` takes them; the answer is one
//! JSON value or a refusal `{ code, message }`. Only the circle's own computers are answered: a call from any other key
//! (a friend, a teammate) is refused before any method runs. The node keeps the channel to the circle too
//! (`IrohNode::restrict`), so this is the second gate, not the only one. A reply is taken only from the computer the
//! question went to, for a question still waiting; anything else is dropped.
//!
//! The methods are the caller's ([`Serve`]): the app serves `sequence_core::envapi`. This is a plain state machine
//! over a [`Transport`]; the app pumps it on network events.
//!
//! A computer can also watch another ([`Endpoint::watch`]): the computer watched answers where the watch starts, then
//! pushes items ([`Endpoint::push`]) until the watcher stops it or the computer watched ends it, and the watcher says
//! how far it has got with a [`StreamCursor`] ([`Endpoint::ack`]), so the computer watched sends again only what did
//! not arrive. What a watch carries is the app's (`seq_shell::peers::env`: a thread's run as the stream's batches and
//! snapshot, a computer's threads and their status); this engine keeps who may watch, whose pushes count and how many
//! watches there are.
use crate::id::KeyId;
use crate::stream::StreamCursor;
use crate::transport::{LinkEvent, Received, Route, Transport, TransportError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// The channel the engine runs on (circle members only on the node: `IrohNode::restrict`).
pub const CHANNEL: &str = "env";
/// A question with no answer after this long is given up.
pub const TIMEOUT: Duration = Duration::from_secs(15);
/// What a call from a computer outside the person's device circle is told.
pub const NOT_YOURS: &str = "Only your own computers can ask this computer.";
/// Questions waiting at once (an answer lost to a dropped link must not grow the table forever).
const PENDING_MAX: usize = 256;
/// Bytes of one frame either end sends or parses.
pub const FRAME_MAX: usize = 512 * 1024;
/// Watches one computer serves at once, and holds on others at once.
pub const WATCHES_MAX: usize = 64;
/// What a watch past [`WATCHES_MAX`] is told.
pub const TOO_MANY: &str = "This computer is already watched as much as it can be.";
/// What a question is told when the computer it went to left the circle before its answer.
pub const NOT_A_MEMBER: &str = "That is not one of your computers.";
/// Stops that did not go (their link was down) this end still sends when the link comes back.
const UNSENT_MAX: usize = 256;
/// A stop sent as its link came back goes again this often until the computer watched answers it ([`TIMEOUT`] at most).
const RESTOP: Duration = Duration::from_secs(1);

/// One frame on the channel (JSON inside the sealed envelope).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    Call {
        id: u64,
        method: String,
        #[serde(default)]
        args: Value,
    },
    Reply {
        id: u64,
        value: Value,
    },
    Refused {
        id: u64,
        code: String,
        message: String,
    },
    /// Watch `method` with `args`: the computer it goes to answers `reply` (where the watch starts) or `refused` under
    /// the same id, then pushes until the watcher sends `unwatch` or the computer watched sends `end`.
    Watch {
        id: u64,
        method: String,
        #[serde(default)]
        args: Value,
    },
    /// One item of watch `id`, from the computer watched.
    Push {
        id: u64,
        item: Value,
    },
    /// The watcher of watch `id` has every item up to `cursor.upto` (`resend`: send what follows again).
    Ack {
        id: u64,
        cursor: StreamCursor,
    },
    /// From the watcher: it stopped watch `id`, or holds no such watch (a push for it is answered so). With `ack`, the
    /// computer watched answers `end`: the stop went as its link came back, when the first frames may be lost.
    Unwatch {
        id: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ack: bool,
    },
    /// From the computer watched: watch `id` is over, or it serves no such watch (a cursor for it is answered so). Apart
    /// from `unwatch`, as each end numbers its own watches: the end of a watch held is never read as the stop of one
    /// served under the same id.
    End {
        id: u64,
    },
}

/// What arrived on the channel for the app to act on, besides answers ([`Endpoint::notes`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// `from`, one of the person's computers, asks to watch `method` with `args` under its id `id`: the app answers
    /// with [`Endpoint::start`].
    Watch {
        from: KeyId,
        id: u64,
        method: String,
        args: Value,
    },
    /// The watcher `from` of watch `id` has got this far.
    Ack {
        from: KeyId,
        id: u64,
        cursor: StreamCursor,
    },
    /// The watcher `from` stopped watch `id`.
    Unwatched { from: KeyId, id: u64 },
    /// An item of this computer's watch `id`.
    Pushed { id: u64, item: Value },
    /// The computer watched ended this computer's watch `id`.
    Ended { id: u64 },
    /// A computer came or went, or this end's network did.
    Link(LinkEvent),
}

/// Why a call got no value: `forbidden` (not one of the person's computers), `too_large` (the answer does not fit a
/// frame), or the method's own code (`invalid`, `not_found`, `refused`, `unknown_command`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl Refusal {
    pub fn new(code: &str, message: impl Into<String>) -> Refusal {
        Refusal {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// What a computer answers from.
pub trait Serve {
    fn call(&self, method: &str, args: &Value) -> Result<Value, Refusal>;
    /// Same as [`Serve::call`], with the authenticated circle computer `from` that asked.
    fn call_from(&self, _from: KeyId, method: &str, args: &Value) -> Result<Value, Refusal> {
        self.call(method, args)
    }
}

/// What came back for a question.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Value(Value),
    Refused(Refusal),
    TimedOut,
}

#[derive(Debug)]
struct Pending {
    to: KeyId,
    at: Instant,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// Calls answered by a method (with a value or the method's refusal).
    pub served: u64,
    /// Calls refused before any method ran: not one of the person's computers.
    pub forbidden: u64,
    /// Frames that were too large, did not parse, or answered no question of ours.
    pub dropped: u64,
}

/// Both ends on one channel: it answers what the person's other computers ask and collects what it asked itself.
#[derive(Debug, Default)]
pub struct Endpoint {
    next: u64,
    pending: HashMap<u64, Pending>,
    done: HashMap<u64, Answer>,
    stats: Stats,
    /// Watches this computer serves: the watcher and its id for the watch.
    served: HashSet<(KeyId, u64)>,
    /// Watches this computer holds on others: its id and the computer watched.
    watching: HashMap<u64, KeyId>,
    /// The newest stops of this computer's watches that did not go: each goes when its link comes back.
    unsent: VecDeque<(KeyId, u64)>,
    /// Stops sent as their link came back, each with when it first and last went: it goes again until it is answered.
    stopping: HashMap<(KeyId, u64), (Instant, Instant)>,
    /// The watches an old network served, each to be told its end (tried on every pump until it goes).
    ended: VecDeque<(KeyId, u64)>,
    notes: VecDeque<Note>,
    /// Computers a frame came from since their link was last down.
    heard: HashSet<KeyId>,
    /// Computers whose link is down, each since its `PeerDown`; and whether every link is.
    down: HashSet<KeyId>,
    all_down: bool,
}

fn send(t: &mut dyn Transport, to: KeyId, f: &Frame) -> Result<(), TransportError> {
    let bytes = crate::json_to_vec(f).map_err(|_| TransportError::TooLarge)?;
    if bytes.len() > FRAME_MAX {
        return Err(TransportError::TooLarge);
    }
    t.send(&Route::Peer(to), bytes)
}

impl Endpoint {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new endpoint for a network that started again: questions and watches of this one are lost, and its ids are
    /// not used again. The watches it held are stopped once a link to their computer is up (that computer may not
    /// have heard the network went, and would serve them on), and the watches it served are told their end (a
    /// watcher may not have heard it either: the old network may have answered its cursor just before).
    pub fn restarted(&self) -> Self {
        let mut next = Self {
            next: self.next,
            unsent: self.unsent.clone(),
            ended: self.ended.clone(),
            ..Self::default()
        };
        for (&id, &host) in &self.watching {
            next.stop_later(host, id);
        }
        for &(host, id) in self.stopping.keys() {
            next.stop_later(host, id);
        }
        for &(to, id) in &self.served {
            if next.ended.len() >= UNSENT_MAX {
                next.ended.pop_front();
            }
            next.ended.push_back((to, id));
        }
        next
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Ask `host` to run `method` with `args`. Returns the question's id.
    pub fn ask(
        &mut self,
        t: &mut dyn Transport,
        host: KeyId,
        method: &str,
        args: Value,
    ) -> Result<u64, TransportError> {
        if self.pending.len() >= PENDING_MAX {
            return Err(TransportError::Full);
        }
        self.next += 1;
        let id = self.next;
        let call = Frame::Call {
            id,
            method: method.into(),
            args,
        };
        send(t, host, &call)?;
        self.pending.insert(
            id,
            Pending {
                to: host,
                at: Instant::now(),
            },
        );
        Ok(id)
    }

    /// The answer to question `id`, once it is in (taken: asking again gives `None`). For a watch, where it starts.
    pub fn take(&mut self, id: u64) -> Option<Answer> {
        let a = self.done.remove(&id);
        if matches!(a, Some(Answer::Refused(_))) {
            self.watching.remove(&id);
        }
        a
    }

    /// What arrived for the app since it last looked: watches asked, cursors, items, ends and link changes.
    pub fn notes(&mut self) -> Vec<Note> {
        self.notes.drain(..).collect()
    }

    /// Watch `method` with `args` on `host`. Returns the watch's id: where it starts is its answer ([`Endpoint::take`]),
    /// then its items come as [`Note::Pushed`].
    pub fn watch(
        &mut self,
        t: &mut dyn Transport,
        host: KeyId,
        method: &str,
        args: Value,
    ) -> Result<u64, TransportError> {
        if self.watching.len() >= WATCHES_MAX || self.pending.len() >= PENDING_MAX {
            return Err(TransportError::Full);
        }
        self.next += 1;
        let id = self.next;
        let watch = Frame::Watch {
            id,
            method: method.into(),
            args,
        };
        send(t, host, &watch)?;
        self.pending.insert(
            id,
            Pending {
                to: host,
                at: Instant::now(),
            },
        );
        self.watching.insert(id, host);
        Ok(id)
    }

    /// The computer this computer's watch `id` is on, while it holds it.
    pub fn watched(&self, id: u64) -> Option<KeyId> {
        self.watching.get(&id).copied()
    }

    /// The watches this computer holds on others now.
    pub fn watches(&self) -> usize {
        self.watching.len()
    }

    /// Tell the computer watched how far watch `id` has got.
    pub fn ack(
        &mut self,
        t: &mut dyn Transport,
        id: u64,
        cursor: StreamCursor,
    ) -> Result<(), TransportError> {
        let host = self.watched(id).ok_or(TransportError::Closed)?;
        send(t, host, &Frame::Ack { id, cursor })
    }

    /// Stop this computer's watch `id`; nothing more of it is taken. A stop that does not go now goes when the link to
    /// the computer watched comes back.
    pub fn unwatch(&mut self, t: &mut dyn Transport, id: u64) {
        self.pending.remove(&id);
        self.done.remove(&id);
        if let Some(host) = self.watching.remove(&id) {
            self.stop(t, host, id);
        }
    }

    /// Tell `host` this computer's watch `id` is over; a stop that does not go now goes when the link comes back.
    fn stop(&mut self, t: &mut dyn Transport, host: KeyId, id: u64) {
        if send(t, host, &Frame::Unwatch { id, ack: false }).is_err() {
            self.stop_later(host, id);
        }
    }

    /// A stop of watch `id` on `host` that could not go now: it goes when a link to `host` comes back.
    fn stop_later(&mut self, host: KeyId, id: u64) {
        if self.unsent.len() >= UNSENT_MAX {
            self.unsent.pop_front();
        }
        self.unsent.push_back((host, id));
    }

    /// Answer `from`'s watch `id` ([`Note::Watch`]) with where it starts, or refuse it. A started watch is served until
    /// the watcher stops it or [`Endpoint::end`] ends it.
    pub fn start(
        &mut self,
        t: &mut dyn Transport,
        from: KeyId,
        id: u64,
        start: Result<Value, Refusal>,
    ) -> Result<(), TransportError> {
        // A watch under an id served already replaces it, refused or not.
        self.served.remove(&(from, id));
        let frame = match start {
            Ok(_) if self.served.len() >= WATCHES_MAX => Frame::Refused {
                id,
                code: "too_many".into(),
                message: TOO_MANY.into(),
            },
            Ok(value) => {
                self.served.insert((from, id));
                Frame::Reply { id, value }
            }
            Err(r) => Frame::Refused {
                id,
                code: r.code,
                message: r.message,
            },
        };
        let sent = send(t, from, &frame);
        if sent.is_err() {
            self.served.remove(&(from, id));
        }
        sent
    }

    /// Whether `to`'s watch `id` is served here.
    pub fn serves(&self, to: KeyId, id: u64) -> bool {
        self.served.contains(&(to, id))
    }

    /// Push `item` to `to`'s watch `id`, while it is served here.
    pub fn push(
        &mut self,
        t: &mut dyn Transport,
        to: KeyId,
        id: u64,
        item: Value,
    ) -> Result<(), TransportError> {
        if !self.serves(to, id) {
            return Err(TransportError::Closed);
        }
        send(t, to, &Frame::Push { id, item })
    }

    /// End `to`'s watch `id` here, and tell the watcher.
    pub fn end(&mut self, t: &mut dyn Transport, to: KeyId, id: u64) {
        if self.served.remove(&(to, id)) {
            let _ = send(t, to, &Frame::End { id });
        }
    }

    /// Whether a question or a watch being started waits on a computer whose link is up and that nothing came from
    /// since: the sealed channel may hold it behind a handshake that was lost, which goes again only when the channel
    /// is read ([`crate::seal::INIT_RETRY`] after the last), so the app reads it again soon.
    pub fn waits_unheard(&self) -> bool {
        let unheard = |k: &KeyId| !self.heard.contains(k) && !self.down.contains(k);
        !self.all_down && self.pending.values().any(|p| unheard(&p.to))
    }

    /// When the oldest question or watch still waiting on its answer times out ([`TIMEOUT`]), if any is.
    pub fn next_expiry(&self) -> Option<Instant> {
        let restops =
            (self.stopping.values()).map(|(first, last)| (*last + RESTOP).min(*first + TIMEOUT));
        (self.pending.values().map(|p| p.at + TIMEOUT))
            .chain(restops)
            .min()
    }

    /// Give up on questions older than `after`: each becomes [`Answer::TimedOut`]. A watch given up on is stopped as
    /// [`Endpoint::unwatch`] stops one: only its answer may have been lost, and the computer watched would serve it on.
    pub fn expire(&mut self, t: &mut dyn Transport, after: Duration) {
        let late: Vec<u64> = (self.pending.iter())
            .filter(|(_, p)| p.at.elapsed() >= after)
            .map(|(id, _)| *id)
            .collect();
        for id in late {
            self.pending.remove(&id);
            self.done.insert(id, Answer::TimedOut);
            if let Some(host) = self.watching.remove(&id) {
                self.stop(t, host, id);
            }
        }
    }

    /// Read what arrived: answer the calls of the computers in `members` (the device circle, this one left out) from
    /// `serve`, refuse every other caller before any method runs, and file the replies of members to this computer's
    /// questions. A watch asked by a member, a member watcher's cursor or stop, an item of this computer's own watch
    /// once answered or its end from the member it is on, and a link change are filed for the app ([`Endpoint::notes`]);
    /// anything else of a watch is dropped, and a member feeding a watch this end does not hold is told it is over. A
    /// link that comes back takes the stops that did not go, and the ends of the watches an old network served go
    /// first. Watches either way with a computer no longer in `members` end here, and questions to it fail.
    pub fn pump(&mut self, t: &mut dyn Transport, serve: &dyn Serve, members: &[KeyId]) {
        for (to, id) in std::mem::take(&mut self.ended) {
            if members.contains(&to) && send(t, to, &Frame::End { id }).is_err() {
                self.ended.push_back((to, id));
            }
        }
        while let Some(r) = t.try_recv() {
            let (from, bytes) = match r {
                Received::Frame { from, bytes } => {
                    self.heard.insert(from);
                    self.down.remove(&from);
                    (from, bytes)
                }
                Received::Link(e) => {
                    let back = match &e {
                        LinkEvent::PeerUp(k) => {
                            self.down.remove(k);
                            Some(Some(*k))
                        }
                        LinkEvent::Up => {
                            self.all_down = false;
                            Some(None)
                        }
                        LinkEvent::PeerDown(k) => {
                            self.heard.remove(k);
                            self.down.insert(*k);
                            self.restop_later(Some(*k));
                            None
                        }
                        LinkEvent::PeerDegraded(k) => {
                            self.heard.remove(k);
                            self.down.insert(*k);
                            None
                        }
                        LinkEvent::Down => {
                            self.heard.clear();
                            self.all_down = true;
                            self.restop_later(None);
                            None
                        }
                    };
                    if let Some(k) = back {
                        let unsent = std::mem::take(&mut self.unsent);
                        for (host, id) in unsent {
                            let due = k.is_none_or(|k| k == host);
                            let stop = Frame::Unwatch { id, ack: true };
                            if due && send(t, host, &stop).is_ok() {
                                if self.stopping.len() < UNSENT_MAX {
                                    let now = Instant::now();
                                    self.stopping.insert((host, id), (now, now));
                                }
                                continue;
                            }
                            self.unsent.push_back((host, id));
                        }
                    }
                    self.notes.push_back(Note::Link(e));
                    continue;
                }
            };
            let frame = match bytes.len() <= FRAME_MAX {
                true => crate::json_from_slice::<Frame>(&bytes).ok(),
                false => None,
            };
            let Some(frame) = frame else {
                self.stats.dropped += 1;
                continue;
            };
            match frame {
                Frame::Call { id, method, args } => {
                    let reply = match members.contains(&from) {
                        false => {
                            self.stats.forbidden += 1;
                            Frame::Refused {
                                id,
                                code: "forbidden".into(),
                                message: NOT_YOURS.into(),
                            }
                        }
                        true => {
                            self.stats.served += 1;
                            match serve.call_from(from, &method, &args) {
                                Ok(value) => Frame::Reply { id, value },
                                Err(r) => Frame::Refused {
                                    id,
                                    code: r.code,
                                    message: r.message,
                                },
                            }
                        }
                    };
                    if send(t, from, &reply) == Err(TransportError::TooLarge) {
                        let _ = send(
                            t,
                            from,
                            &Frame::Refused {
                                id,
                                code: "too_large".into(),
                                message: "The answer is too large to send. Ask for less.".into(),
                            },
                        );
                    }
                }
                Frame::Reply { id, value } => {
                    if self.accept(id, &from, members) {
                        self.done.insert(id, Answer::Value(value));
                    }
                }
                Frame::Refused { id, code, message } => {
                    if self.accept(id, &from, members) {
                        self.done
                            .insert(id, Answer::Refused(Refusal { code, message }));
                    }
                }
                Frame::Watch { id, method, args } => {
                    if members.contains(&from) {
                        self.notes.push_back(Note::Watch {
                            from,
                            id,
                            method,
                            args,
                        });
                        continue;
                    }
                    self.stats.forbidden += 1;
                    let _ = send(
                        t,
                        from,
                        &Frame::Refused {
                            id,
                            code: "forbidden".into(),
                            message: NOT_YOURS.into(),
                        },
                    );
                }
                Frame::Push { id, item } => {
                    let member = members.contains(&from);
                    let held = self.watching.get(&id) == Some(&from);
                    // An item counts only once its watch is answered: before that, the computer asked may still feed an
                    // older watch under the same id (this end restarted, its ids from 1 again) until the watch gets
                    // there and replaces it.
                    if member && held && !self.pending.contains_key(&id) {
                        self.notes.push_back(Note::Pushed { id, item });
                        continue;
                    }
                    self.stats.dropped += 1;
                    // A member feeding a watch this end does not hold (this end restarted, or its stop did not get
                    // there): told it is over, so it stops.
                    if member && !held {
                        let _ = send(t, from, &Frame::Unwatch { id, ack: false });
                    }
                }
                Frame::Ack { id, cursor } => {
                    match self.served.contains(&(from, id)) && members.contains(&from) {
                        true => self.notes.push_back(Note::Ack { from, id, cursor }),
                        false => {
                            self.stats.dropped += 1;
                            // A member's watch this end no longer serves (it restarted): told it is over, so it watches
                            // again instead of waiting on a watch nobody serves.
                            if members.contains(&from) {
                                let _ = send(t, from, &Frame::End { id });
                            }
                        }
                    }
                }
                Frame::Unwatch { id, ack } => {
                    match members.contains(&from) && self.served.remove(&(from, id)) {
                        true => self.notes.push_back(Note::Unwatched { from, id }),
                        false => self.stats.dropped += 1,
                    }
                    if ack && members.contains(&from) {
                        let _ = send(t, from, &Frame::End { id });
                    }
                    // A watch read in this same pump is not started yet: its stop takes it back before the app does.
                    let asked = |n: &Note| matches!(n, Note::Watch { from: f, id: i, .. } if (*f, *i) == (from, id));
                    self.notes.retain(|n| !asked(n));
                }
                Frame::End { id } => {
                    match members.contains(&from) && self.watching.get(&id) == Some(&from) {
                        true => {
                            self.watching.remove(&id);
                            self.pending.remove(&id);
                            self.notes.push_back(Note::Ended { id });
                        }
                        // The answer to a stop that went as its link came back.
                        false if self.stopping.remove(&(from, id)).is_some() => {}
                        false => self.stats.dropped += 1,
                    }
                }
            }
        }
        // A computer that left the circle watches nothing here any more, and nothing of it is watched from here: each
        // watch this computer held on it ends now (the app hears the end), what it sends for one is dropped, and a stop
        // for it that did not go is dropped too.
        self.served.retain(|(k, _)| members.contains(k));
        self.unsent.retain(|(k, _)| members.contains(k));
        self.stopping.retain(|(k, _), _| members.contains(k));
        self.restop(t);
        let gone: Vec<u64> = (self.watching.iter())
            .filter(|(_, k)| !members.contains(k))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.watching.remove(&id);
            self.pending.remove(&id);
            self.done.remove(&id);
            self.notes.push_back(Note::Ended { id });
        }
        let left: Vec<u64> = (self.pending.iter())
            .filter(|(_, p)| !members.contains(&p.to))
            .map(|(id, _)| *id)
            .collect();
        for id in left {
            self.pending.remove(&id);
            let no = Refusal::new("forbidden", NOT_A_MEMBER);
            self.done.insert(id, Answer::Refused(no));
        }
        self.expire(t, TIMEOUT);
    }

    /// Stops with no answer yet whose link went down (`Some`), or every link did: each goes again when its link comes
    /// back, so the time a stop is given up after counts only while its link is up.
    fn restop_later(&mut self, k: Option<KeyId>) {
        let down: Vec<(KeyId, u64)> = (self.stopping.keys())
            .filter(|(host, _)| k.is_none_or(|k| k == *host))
            .copied()
            .collect();
        for (host, id) in down {
            self.stopping.remove(&(host, id));
            self.stop_later(host, id);
        }
    }

    /// Send again each stop that went as its link came back and has no answer yet; one sent [`TIMEOUT`] ago over a
    /// link up all the while is given up (a computer that does not answer stops at all).
    fn restop(&mut self, t: &mut dyn Transport) {
        self.stopping
            .retain(|_, (first, _)| first.elapsed() < TIMEOUT);
        let due: Vec<(KeyId, u64)> = (self.stopping.iter())
            .filter(|(_, (_, last))| last.elapsed() >= RESTOP)
            .map(|(k, _)| *k)
            .collect();
        for (host, id) in due {
            let _ = send(t, host, &Frame::Unwatch { id, ack: true });
            if let Some(s) = self.stopping.get_mut(&(host, id)) {
                s.1 = Instant::now();
            }
        }
    }

    /// A reply counts only for a question still waiting, from the computer it was sent to, while that one is a member.
    fn accept(&mut self, id: u64, from: &KeyId, members: &[KeyId]) -> bool {
        match self.pending.get(&id) {
            Some(p) if p.to == *from && members.contains(from) => {
                self.pending.remove(&id);
                true
            }
            _ => {
                self.stats.dropped += 1;
                false
            }
        }
    }
}

/// A job or receipt carries its own signature even after transport sealing is removed.
pub struct JobPacket;
impl JobPacket {
    pub const PREFIX: &'static [u8] = b"nova-job-v2\0";
    pub fn sign(me: &crate::id::Identity, to: KeyId, body: &[u8]) -> Option<Vec<u8>> {
        if body.len() > 8192 {
            return None;
        }
        let mut out = [Self::PREFIX, &to.0, body].concat();
        out.extend_from_slice(&me.sign(&out));
        Some(out)
    }
    pub fn open(packet: &[u8], from: KeyId, to: KeyId) -> Option<&[u8]> {
        let (msg, sig) = packet.split_at_checked(packet.len().checked_sub(64)?)?;
        let body = msg
            .strip_prefix(Self::PREFIX)?
            .strip_prefix(to.0.as_slice())?;
        (body.len() <= 8192 && crate::id::verify(&from, msg, sig.try_into().ok()?)).then_some(body)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportRung {
    Lan,
    Direct,
    Relay,
    Mailbox,
}

pub fn transport_rung(path: Option<crate::transport::Rung>, thin: bool) -> TransportRung {
    use crate::transport::Rung;
    match path {
        None => TransportRung::Mailbox,
        Some(Rung::Lan) if !thin => TransportRung::Lan,
        Some(Rung::Direct) if !thin => TransportRung::Direct,
        Some(_) => TransportRung::Relay,
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CapabilityCard {
    pub device_id: KeyId,
    pub os: String,
    pub installed_clis: Vec<String>,
    pub shared_repos: Vec<String>,
    pub online_state: String,
    pub transport_rung: TransportRung,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;
    use crate::transport::MemHub;
    use serde_json::json;
    use std::cell::Cell;

    /// A computer that says what it was asked, and counts how often a method ran.
    #[derive(Default)]
    struct Echo(Cell<u32>);

    impl Serve for Echo {
        fn call(&self, method: &str, args: &Value) -> Result<Value, Refusal> {
            self.0.set(self.0.get() + 1);
            match method {
                "env_describe" => Ok(json!({ "name": "Studio", "args": args })),
                "big" => Ok(json!({ "text": "x".repeat(FRAME_MAX) })),
                _ => Err(Refusal::new(
                    "unknown_command",
                    format!("No command {method}."),
                )),
            }
        }
    }

    fn key(n: u8) -> KeyId {
        Identity::from_seed(&[n; 32]).key()
    }

    /// Pump both ends until `id` is answered on `a`.
    fn answer(
        a: (&mut Endpoint, &mut dyn Transport),
        b: (&mut Endpoint, &mut dyn Transport, &Echo, &[KeyId]),
        id: u64,
    ) -> Option<Answer> {
        let none = Echo::default();
        // The asker's circle is the computer it asks, as in the app (it asks only its own computers): the asker's pump
        // used to pass an empty circle, which counted for nothing on the asking side; a reply now counts only from a
        // member of it.
        let asked = [b.1.local()];
        for _ in 0..8 {
            b.0.pump(b.1, b.2, b.3);
            a.0.pump(a.1, &none, &asked);
            if let Some(x) = a.0.take(id) {
                return Some(x);
            }
        }
        None
    }

    /// One of the person's computers asks another and gets its answer; a method the other refuses comes back as that
    /// refusal, and an answer too large for a frame is refused as such instead of vanishing.
    #[test]
    fn a_circle_computer_gets_the_answer_and_the_methods_own_refusal() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, serve) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a
            .ask(&mut ta, kb, "env_describe", json!({ "x": 1 }))
            .unwrap();
        let got = answer((&mut a, &mut ta), (&mut b, &mut tb, &serve, &[ka]), id);
        assert_eq!(
            got,
            Some(Answer::Value(
                json!({ "name": "Studio", "args": { "x": 1 } })
            ))
        );
        let id = a.ask(&mut ta, kb, "nope", json!({})).unwrap();
        let got = answer((&mut a, &mut ta), (&mut b, &mut tb, &serve, &[ka]), id);
        assert!(
            matches!(&got, Some(Answer::Refused(r)) if r.code == "unknown_command"),
            "{got:?}"
        );
        let id = a.ask(&mut ta, kb, "big", json!({})).unwrap();
        let got = answer((&mut a, &mut ta), (&mut b, &mut tb, &serve, &[ka]), id);
        assert!(
            matches!(&got, Some(Answer::Refused(r)) if r.code == "too_large"),
            "{got:?}"
        );
        assert_eq!(b.stats().served, 3);
    }

    /// A key outside the circle (a friend, a teammate) is refused before any method runs.
    #[test]
    fn a_key_outside_the_circle_is_refused_before_any_method_runs() {
        let hub = MemHub::new(64);
        let (friend, kb) = (key(3), key(2));
        let (mut tf, mut tb) = (hub.connect(friend), hub.connect(kb));
        let (mut f, mut b, serve) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = f.ask(&mut tf, kb, "env_describe", json!({})).unwrap();
        let got = answer((&mut f, &mut tf), (&mut b, &mut tb, &serve, &[key(1)]), id);
        assert_eq!(
            got,
            Some(Answer::Refused(Refusal::new("forbidden", NOT_YOURS)))
        );
        assert_eq!(serve.0.get(), 0, "no method ran");
        assert_eq!((b.stats().forbidden, b.stats().served), (1, 0));
    }

    /// A reply from a computer the question did not go to, or for no question, is dropped; the question still waits
    /// and times out.
    #[test]
    fn a_reply_from_another_computer_is_dropped_and_the_question_times_out() {
        let hub = MemHub::new(64);
        let (ka, kb, kc) = (key(1), key(2), key(4));
        let (mut ta, mut tc) = (hub.connect(ka), hub.connect(kc));
        let _tb = hub.connect(kb);
        let mut a = Endpoint::new();
        let id = a.ask(&mut ta, kb, "env_describe", json!({})).unwrap();
        for f in [
            Frame::Reply {
                id,
                value: json!("forged"),
            },
            Frame::Reply {
                id: id + 7,
                value: json!("stray"),
            },
        ] {
            send(&mut tc, ka, &f).unwrap();
        }
        // The asker's circle holds the computer it asked (it used to be empty, which counted for nothing here).
        a.pump(&mut ta, &Echo::default(), &[kb]);
        assert_eq!(a.take(id), None);
        assert_eq!(a.stats().dropped, 2);
        a.expire(&mut ta, Duration::ZERO);
        assert_eq!(a.take(id), Some(Answer::TimedOut));
    }

    // A watcher in these tests pumps with the computer it watches as its circle (`&[kb]`): what a watch brings back
    // counts only from a member of the watcher's own circle, as what it serves goes only to one.
    fn cursor(upto: u64) -> StreamCursor {
        StreamCursor {
            run: "shell".into(),
            upto,
            resend: false,
        }
    }

    /// One of the person's computers watches another: the other is asked, answers where the watch starts, pushes two
    /// items that arrive in order, hears the watcher's cursor, and hears it stop; a push after that is refused there and
    /// would be dropped here.
    #[test]
    fn a_circle_computer_watches_another_and_gets_its_pushes_until_it_stops() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a
            .watch(&mut ta, kb, "shell_watch", json!({ "after": 0 }))
            .unwrap();
        b.pump(&mut tb, &none, &[ka]);
        let asked: Vec<Note> = (b.notes().into_iter())
            .filter(|n| matches!(n, Note::Watch { .. }))
            .collect();
        assert_eq!(
            asked,
            vec![Note::Watch {
                from: ka,
                id,
                method: "shell_watch".into(),
                args: json!({ "after": 0 }),
            }]
        );
        b.start(&mut tb, ka, id, Ok(json!({ "seq": 0 }))).unwrap();
        for n in 1..=2 {
            b.push(&mut tb, ka, id, json!({ "seq": n })).unwrap();
        }
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({ "seq": 0 }))));
        let pushed: Vec<Note> = (a.notes().into_iter())
            .filter(|n| matches!(n, Note::Pushed { .. }))
            .collect();
        assert_eq!(
            pushed,
            [1, 2].map(|n| Note::Pushed {
                id,
                item: json!({ "seq": n })
            })
        );
        a.ack(&mut ta, id, cursor(2)).unwrap();
        a.unwatch(&mut ta, id);
        b.pump(&mut tb, &none, &[ka]);
        let heard: Vec<Note> = (b.notes().into_iter())
            .filter(|n| !matches!(n, Note::Link(_)))
            .collect();
        assert_eq!(
            heard,
            vec![
                Note::Ack {
                    from: ka,
                    id,
                    cursor: cursor(2)
                },
                Note::Unwatched { from: ka, id },
            ]
        );
        assert!(!b.serves(ka, id), "the watch is over there");
        assert_eq!(
            b.push(&mut tb, ka, id, json!({ "seq": 3 })),
            Err(TransportError::Closed)
        );
        send(
            &mut tb,
            ka,
            &Frame::Push {
                id,
                item: json!({ "seq": 3 }),
            },
        )
        .unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert!(
            !a.notes().iter().any(|n| matches!(n, Note::Pushed { .. })),
            "a push for a watch this computer stopped is dropped"
        );
    }

    /// The computer watched ends a watch: the watcher hears it, and the watch is no longer its. A computer that no longer
    /// serves a watch (it restarted) answers the watcher's next cursor with that watch's end.
    #[test]
    fn the_computer_watched_ends_a_watch_and_the_watcher_hears_it() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        b.end(&mut tb, ka, id);
        a.pump(&mut ta, &none, &[kb]);
        assert!(a.notes().contains(&Note::Ended { id }));
        assert_eq!(a.watched(id), None);
        // The studio restarts and no longer serves a watch the laptop holds: the laptop's cursor is answered with its
        // end, so the laptop watches again.
        let id = a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        let mut b = Endpoint::new();
        a.ack(&mut ta, id, cursor(1)).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        a.pump(&mut ta, &none, &[kb]);
        assert!(a.notes().contains(&Note::Ended { id }));
        assert_eq!(a.watched(id), None);
        // A key outside the circle sending a cursor is told nothing.
        let friend = key(3);
        let mut tf = hub.connect(friend);
        send(
            &mut tf,
            kb,
            &Frame::Ack {
                id: 5,
                cursor: cursor(1),
            },
        )
        .unwrap();
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            std::iter::from_fn(|| tf.try_recv()).all(|r| matches!(r, Received::Link(_))),
            "no frame goes back to a stranger"
        );
    }

    /// A key outside the circle cannot watch: it is refused before the app hears of it. A push from a computer the
    /// watch is not on, or for a watch nobody holds, is dropped; so are a cursor and an unwatch for a watch not served.
    #[test]
    fn a_watch_from_outside_the_circle_is_refused_and_a_stray_push_is_dropped() {
        let hub = MemHub::new(64);
        let (friend, ka, kb) = (key(3), key(1), key(2));
        let (mut tf, mut ta, mut tb) = (hub.connect(friend), hub.connect(ka), hub.connect(kb));
        let (mut f, mut a, mut b, none) = (
            Endpoint::new(),
            Endpoint::new(),
            Endpoint::new(),
            Echo::default(),
        );
        let id = f.watch(&mut tf, kb, "shell_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            !b.notes().iter().any(|n| matches!(n, Note::Watch { .. })),
            "the app never hears a stranger's watch"
        );
        assert_eq!(b.stats().forbidden, 1);
        f.pump(&mut tf, &none, &[kb]);
        assert_eq!(
            f.take(id),
            Some(Answer::Refused(Refusal::new("forbidden", NOT_YOURS)))
        );
        assert_eq!(f.watched(id), None);
        // The laptop watches the studio; the friend pushes into it, and a push names a watch nobody holds.
        let id = a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap();
        for frame in [
            Frame::Push {
                id,
                item: json!("forged"),
            },
            Frame::Push {
                id: id + 9,
                item: json!("stray"),
            },
        ] {
            send(&mut tf, ka, &frame).unwrap();
        }
        a.pump(&mut ta, &none, &[kb]);
        assert!(!a.notes().iter().any(|n| matches!(n, Note::Pushed { .. })));
        // A cursor and an unwatch for a watch the studio does not serve.
        send(
            &mut ta,
            kb,
            &Frame::Ack {
                id: 77,
                cursor: cursor(1),
            },
        )
        .unwrap();
        send(&mut ta, kb, &Frame::Unwatch { id: 77, ack: false }).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        let heard: Vec<Note> = (b.notes().into_iter())
            .filter(|n| matches!(n, Note::Ack { .. } | Note::Unwatched { .. }))
            .collect();
        assert_eq!(heard, vec![]);
    }

    /// A computer that leaves the circle loses the watches it held here; a computer stops being served past the cap.
    #[test]
    fn a_watcher_that_leaves_the_circle_is_no_longer_served_and_watches_are_capped() {
        let hub = MemHub::new(4 * WATCHES_MAX);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let mut ids = vec![];
        for _ in 0..=WATCHES_MAX {
            let id = a.watch(&mut ta, kb, "shell_watch", json!({}));
            ids.extend(id.ok());
            b.pump(&mut tb, &none, &[ka]);
            for n in b.notes() {
                if let Note::Watch { from, id, .. } = n {
                    b.start(&mut tb, from, id, Ok(json!({}))).unwrap();
                }
            }
        }
        assert_eq!(ids.len(), WATCHES_MAX, "the watcher holds at most the cap");
        assert!(ids.iter().all(|id| b.serves(ka, *id)), "each is served");
        let id = 999;
        send(
            &mut ta,
            kb,
            &Frame::Watch {
                id,
                method: "shell_watch".into(),
                args: json!({}),
            },
        )
        .unwrap();
        b.pump(&mut tb, &none, &[ka]);
        for n in b.notes() {
            if let Note::Watch { from, id, .. } = n {
                b.start(&mut tb, from, id, Ok(json!({}))).unwrap();
            }
        }
        assert!(!b.serves(ka, id), "one past the cap is refused");
        b.pump(&mut tb, &none, &[]);
        assert!(
            !ids.iter().any(|id| b.serves(ka, *id)),
            "the laptop left the circle: none of its watches is served"
        );
    }

    /// Whether only link events wait on `t` (no frame came back).
    fn nothing_back(t: &mut dyn Transport) -> bool {
        std::iter::from_fn(|| t.try_recv()).all(|r| matches!(r, Received::Link(_)))
    }

    /// The computer watched pushes for a watch the watcher does not hold (the watcher restarted, and its watch went with
    /// no word): the watcher answers with that watch's end, so the computer watched stops feeding nobody. A push still on
    /// its way for a watch the watcher stopped itself is answered so too: its first stop may not have got there, and a
    /// second one is dropped by a computer that serves the watch no more. Control: a stranger's push gets no answer.
    #[test]
    fn a_push_for_a_watch_the_watcher_does_not_hold_is_answered_with_its_end() {
        let hub = MemHub::new(64);
        let (ka, kb, friend) = (key(1), key(2), key(3));
        let (mut ta, mut tb, mut tf) = (hub.connect(ka), hub.connect(kb), hub.connect(friend));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));

        let mut a = Endpoint::new();
        b.push(&mut tb, ka, id, json!({ "seq": 1 })).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert!(!a.notes().iter().any(|n| matches!(n, Note::Pushed { .. })));
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            b.notes().contains(&Note::Unwatched { from: ka, id }),
            "the studio hears the watch is over"
        );
        assert!(!b.serves(ka, id));

        send(
            &mut tf,
            ka,
            &Frame::Push {
                id: 5,
                item: json!("stray"),
            },
        )
        .unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert!(nothing_back(&mut tf), "nothing goes back to a stranger");

        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        b.push(&mut tb, ka, id, json!({ "seq": 1 })).unwrap();
        a.unwatch(&mut ta, id);
        a.pump(&mut ta, &none, &[kb]);
        let dropped = b.stats().dropped;
        b.pump(&mut tb, &none, &[ka]);
        // Rewritten when the two directions got frames of their own (`end` from the computer watched): a second stop
        // can no longer read as the end of a watch held under the same id, so the push on its way is answered too.
        let stops = (b.notes().into_iter())
            .filter(|n| matches!(n, Note::Unwatched { .. }))
            .collect::<Vec<_>>();
        assert_eq!(
            stops,
            vec![Note::Unwatched { from: ka, id }],
            "the watch stops once there"
        );
        assert_eq!(
            b.stats().dropped,
            dropped + 1,
            "the stop that answers the push on its way is dropped there"
        );
    }

    /// The endpoint made when the network starts again uses no id of the one before: a computer still feeding an old
    /// watch (it has not heard the watch is gone) never feeds a new one by mistake.
    #[test]
    fn an_endpoint_made_again_for_a_new_network_uses_no_id_twice() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let mut ta = hub.connect(ka);
        let _tb = hub.connect(kb);
        let mut a = Endpoint::new();
        let old: Vec<u64> = (0..3)
            .map(|_| a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap())
            .collect();
        let mut a = a.restarted();
        assert_eq!(a.watches(), 0, "the watches of the old network are gone");
        let new = a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap();
        assert!(!old.contains(&new), "{new} was used before: {old:?}");
    }

    /// The computer asked leaves the asker's circle while the question waits: its reply is not taken, and the question
    /// fails at once instead of waiting out its time. Control: a member's reply is taken.
    #[test]
    fn a_reply_from_a_computer_that_left_the_circle_is_not_taken() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, serve) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.ask(&mut ta, kb, "env_describe", json!({})).unwrap();
        b.pump(&mut tb, &serve, &[ka]);
        assert_eq!(serve.0.get(), 1, "the studio answered");
        a.pump(&mut ta, &Echo::default(), &[]);
        let got = a.take(id);
        assert!(
            matches!(&got, Some(Answer::Refused(r)) if r.code == "forbidden"),
            "{got:?}"
        );

        let id = a.ask(&mut ta, kb, "env_describe", json!({})).unwrap();
        let got = answer((&mut a, &mut ta), (&mut b, &mut tb, &serve, &[ka]), id);
        assert!(
            matches!(got, Some(Answer::Value(_))),
            "control: a member's reply is taken"
        );
    }

    /// The watching side's gate: once the computer watched leaves the watcher's circle, the watch ends there (the app
    /// hears it), and a push or a stop from that computer is dropped with no answer. Control: before, its push came in.
    #[test]
    fn a_computer_that_left_the_watchers_circle_is_heard_no_more() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        b.push(&mut tb, ka, id, json!(1)).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));
        assert!(
            a.notes().contains(&Note::Pushed { id, item: json!(1) }),
            "control: a member's push comes in"
        );

        b.push(&mut tb, ka, id, json!(2)).unwrap();
        a.pump(&mut ta, &none, &[]);
        let notes = a.notes();
        assert!(notes.contains(&Note::Ended { id }), "the watch ends here");
        assert!(
            !notes.iter().any(|n| matches!(n, Note::Pushed { .. })),
            "its push is dropped"
        );
        assert_eq!((a.watched(id), a.watches()), (None, 0));
        b.push(&mut tb, ka, id, json!(3)).unwrap();
        // The computer watched ends a watch with `end` (it was `unwatch` before the two were told apart).
        send(&mut tb, ka, &Frame::End { id }).unwrap();
        a.pump(&mut ta, &none, &[]);
        assert_eq!(a.notes(), vec![], "nothing more of it is heard");
        assert!(nothing_back(&mut tb), "and nothing goes back to it");
    }

    /// Each computer watches the other under id 1 (each starts its ids at 1). The studio restarts and watches the
    /// laptop again; the laptop's cursor for its own watch 1 reaches a studio that serves no such watch: the laptop's
    /// watch ends, and the laptop goes on serving the studio's watch 1. Control: the studio's new watch is served.
    #[test]
    fn an_end_of_a_watch_held_is_not_read_as_a_stop_of_one_served_under_the_same_id() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let mine = a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, mine, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(mine), Some(Answer::Value(json!({}))));

        let mut b = Endpoint::new();
        let theirs = b.watch(&mut tb, ka, "shell_watch", json!({})).unwrap();
        assert_eq!(theirs, mine, "both start their ids at 1");
        a.pump(&mut ta, &none, &[kb]);
        a.start(&mut ta, kb, theirs, Ok(json!({}))).unwrap();
        assert!(
            a.serves(kb, theirs),
            "control: the studio's new watch is served"
        );
        a.ack(&mut ta, mine, cursor(1)).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        a.notes();
        a.pump(&mut ta, &none, &[kb]);
        assert!(
            a.notes().contains(&Note::Ended { id: mine }),
            "the laptop's watch ends"
        );
        assert_eq!(a.watched(mine), None);
        assert!(
            a.serves(kb, theirs),
            "and the studio's watch is still served"
        );
    }

    /// The watcher asks a watch under an id the computer asked still feeds an older watch under (the watcher restarted,
    /// its ids from 1 again), and an item of that older watch gets here before the answer: it is not taken, and nothing
    /// goes back (the new watch is not stopped). Control: once the watch is answered, its item is taken.
    #[test]
    fn an_item_for_a_watch_not_yet_answered_is_not_taken() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        let old = Frame::Push {
            id,
            item: json!("an older watch's"),
        };
        send(&mut tb, ka, &old).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        let pushed = |notes: Vec<Note>| -> Vec<Note> {
            (notes.into_iter())
                .filter(|n| matches!(n, Note::Pushed { .. }))
                .collect()
        };
        assert_eq!(pushed(a.notes()), vec![], "nothing taken before the answer");
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            !b.notes()
                .iter()
                .any(|n| matches!(n, Note::Unwatched { .. })),
            "and the new watch is not stopped"
        );

        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        b.push(&mut tb, ka, id, json!("its own")).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));
        assert_eq!(
            pushed(a.notes()),
            vec![Note::Pushed {
                id,
                item: json!("its own")
            }],
            "control: once answered, its item is taken"
        );
    }

    /// The watcher stops a watch while the link to the computer watched is down, so the stop does not go: it goes when
    /// the link comes back, and the watch is served no more. Control: until then, it is served.
    #[test]
    fn a_stop_that_did_not_go_goes_when_the_link_comes_back() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));

        hub.disconnect(kb);
        a.unwatch(&mut ta, id);
        a.pump(&mut ta, &none, &[kb]);
        let mut tb = hub.connect(kb);
        b.pump(&mut tb, &none, &[ka]);
        assert!(b.serves(ka, id), "control: served while the stop is away");
        a.pump(&mut ta, &none, &[kb]);
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            b.notes().contains(&Note::Unwatched { from: ka, id }),
            "the stop got there once the link came back"
        );
        assert!(!b.serves(ka, id));
    }

    /// A watch and its stop are read together (the watcher let it go before the computer watched read its ask): the
    /// watch is not started, so nothing serves it. Control: a watch read alone is started and served.
    #[test]
    fn a_watch_stopped_before_it_was_read_is_not_started() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let start_asked = |b: &mut Endpoint, tb: &mut dyn Transport| {
            b.pump(tb, &none, &[ka]);
            for n in b.notes() {
                if let Note::Watch { from, id, .. } = n {
                    b.start(tb, from, id, Ok(json!({}))).unwrap();
                }
            }
        };
        let kept = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        start_asked(&mut b, &mut tb);
        assert!(b.serves(ka, kept), "control: a watch read alone is served");

        let gone = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        a.unwatch(&mut ta, gone);
        start_asked(&mut b, &mut tb);
        assert!(
            !b.serves(ka, gone),
            "a watch stopped before it was read is not served"
        );
        assert!(b.serves(ka, kept));
    }

    /// The watcher's network starts again while the link to the computer watched is down: once that link is up on the
    /// new network, the watch of the old one is stopped, and served no more. Control: until then, it is served.
    #[test]
    fn a_network_that_starts_again_stops_the_watches_of_the_old_one() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));

        hub.disconnect(kb);
        let (mut a, mut ta) = (a.restarted(), hub.connect(ka));
        a.pump(&mut ta, &none, &[kb]);
        let mut tb = hub.connect(kb);
        b.pump(&mut tb, &none, &[ka]);
        assert!(b.serves(ka, id), "control: served while the link is down");
        a.pump(&mut ta, &none, &[kb]);
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            !b.serves(ka, id),
            "the old network's watch is stopped once the link is up"
        );
    }

    /// The same, with the stop lost on the way as the link comes back (the sealed channel's first frames may be): it
    /// goes again until the computer watched answers it, then no more. Controls: the stop was lost and the watch still
    /// served; a stop no one answers is given up after TIMEOUT and wakes nothing after.
    #[test]
    fn a_stop_of_the_old_network_lost_as_the_link_comes_back_goes_again_until_answered() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));

        hub.disconnect(kb);
        let (mut a, mut ta) = (a.restarted(), hub.connect(ka));
        a.pump(&mut ta, &none, &[kb]);
        let mut tb = hub.connect(kb);
        a.pump(&mut ta, &none, &[kb]);
        let lost = std::iter::from_fn(|| tb.try_recv())
            .filter(|r| matches!(r, Received::Frame { .. }))
            .count();
        assert_eq!(lost, 1, "control: the stop went and was lost");
        b.pump(&mut tb, &none, &[ka]);
        assert!(b.serves(ka, id), "control: served after its stop was lost");
        let due = a.next_expiry().expect("the stop goes again");
        assert!(due <= Instant::now() + RESTOP);
        a.stopping.values_mut().for_each(|s| s.1 -= RESTOP);
        a.pump(&mut ta, &none, &[kb]);
        b.pump(&mut tb, &none, &[ka]);
        assert!(!b.serves(ka, id), "the stop went again and got there");
        a.pump(&mut ta, &none, &[kb]);
        assert!(a.stopping.is_empty(), "answered: it goes no more");
        assert_eq!(a.next_expiry(), None);

        let mut c = Endpoint::new();
        c.unsent.push_back((kb, 9));
        let mut c = c.restarted();
        hub.disconnect(kb);
        let _tb = hub.connect(kb);
        c.pump(&mut ta, &none, &[kb]);
        assert_eq!(c.stopping.len(), 1, "control: a stop waits on its answer");
        c.stopping.values_mut().for_each(|s| s.0 -= TIMEOUT);
        c.pump(&mut ta, &none, &[kb]);
        assert!(c.stopping.is_empty(), "a stop no one answers is given up");
        assert_eq!(c.next_expiry(), None);
    }

    /// A stop lost as the link comes back whose link drops again: it waits for the link, however long that takes, with
    /// nothing to wake for meanwhile, and goes when the link is back. A network that starts again carries it, and a
    /// computer that leaves the circle gets it no more. Control: the stop was lost and the watch still served.
    #[test]
    fn a_stop_lost_as_the_link_comes_back_waits_for_the_link_when_it_drops_again() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));
        hub.disconnect(kb);
        let (mut a, mut ta) = (a.restarted(), hub.connect(ka));
        a.pump(&mut ta, &none, &[kb]);
        let mut tb = hub.connect(kb);
        a.pump(&mut ta, &none, &[kb]);
        while tb.try_recv().is_some() {}
        b.pump(&mut tb, &none, &[ka]);
        assert!(b.serves(ka, id), "control: served after its stop was lost");
        assert!(
            a.restarted().unsent.contains(&(kb, id)),
            "a network that starts again carries the stop"
        );

        hub.disconnect(kb);
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(
            a.next_expiry(),
            None,
            "nothing wakes while its link is down"
        );
        a.stopping.values_mut().for_each(|s| s.0 -= TIMEOUT);
        let mut tb = hub.connect(kb);
        a.pump(&mut ta, &none, &[kb]);
        b.pump(&mut tb, &none, &[ka]);
        assert!(!b.serves(ka, id), "back, the stop goes and gets there");

        let mut c = Endpoint::new();
        c.stopping
            .insert((kb, 9), (Instant::now(), Instant::now() - RESTOP));
        while tb.try_recv().is_some() {}
        c.pump(&mut ta, &none, &[]);
        assert!(c.stopping.is_empty(), "it left the circle: no more stop");
        assert!(tb.try_recv().is_none(), "nothing went to it");
    }

    /// The computer watched starts its network again: each watch the old network served ends at its watcher, which may
    /// not have heard the network went (the old network may have answered its cursor just before). Control: until
    /// then, the watcher holds its watch.
    #[test]
    fn a_network_that_starts_again_ends_the_watches_it_served() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "shell_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));

        let mut b = b.restarted();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.watched(id), Some(kb), "control: held while nothing came");
        b.pump(&mut tb, &none, &[ka]);
        a.pump(&mut ta, &none, &[kb]);
        assert!(a.notes().contains(&Note::Ended { id }), "the watch ended");
        assert_eq!(a.watched(id), None);
    }

    /// A question, and a watch being started, on a computer nothing came from since its link came up: the endpoint says
    /// so (the sealed channel may hold them behind a handshake that was lost) until a frame of that computer arrives,
    /// and not while its link is down. Controls: nothing asked; a computer heard from.
    #[test]
    fn an_ask_on_a_computer_unheard_since_its_link_came_up_is_said() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, serve) = (Endpoint::new(), Endpoint::new(), Echo::default());
        a.pump(&mut ta, &serve, &[kb]);
        assert!(!a.waits_unheard(), "control: nothing asked");
        let id = a.ask(&mut ta, kb, "env_describe", json!({})).unwrap();
        assert!(a.waits_unheard(), "a question");
        assert!(answer((&mut a, &mut ta), (&mut b, &mut tb, &serve, &[ka]), id).is_some());
        a.ask(&mut ta, kb, "env_describe", json!({})).unwrap();
        assert!(!a.waits_unheard(), "control: the studio was heard from");

        let (mut c, mut tc) = (Endpoint::new(), hub.connect(key(3)));
        c.pump(&mut tc, &serve, &[kb]);
        c.watch(&mut tc, kb, "thread_watch", json!({})).unwrap();
        assert!(c.waits_unheard(), "a watch being started");
        hub.disconnect(kb);
        c.pump(&mut tc, &serve, &[kb]);
        assert!(!c.waits_unheard(), "not while its link is down");
    }

    /// A watch whose answer was lost times out at the watcher while the computer watched serves it: the watcher stops
    /// it as `unwatch` stops one, and it is served no more. Control: until then, it is served.
    #[test]
    fn a_watch_that_timed_out_is_stopped_where_it_is_served() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        while ta.try_recv().is_some() {}
        let late = Instant::now().checked_sub(TIMEOUT).expect("up a while");
        a.pending.get_mut(&id).expect("asked").at = late;
        assert!(b.serves(ka, id), "control: served while the watcher waits");
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::TimedOut));
        b.pump(&mut tb, &none, &[ka]);
        assert!(
            b.notes().contains(&Note::Unwatched { from: ka, id }),
            "the watch that timed out is stopped there"
        );
        assert!(!b.serves(ka, id));
    }

    /// A stop that did not go, of a watch on a computer that then left the circle, is dropped: it is not tried at every
    /// link that comes back. Control: while that computer is a member, the stop waits.
    #[test]
    fn a_stop_that_did_not_go_to_a_computer_that_left_the_circle_is_dropped() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (mut ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let (mut a, mut b, none) = (Endpoint::new(), Endpoint::new(), Echo::default());
        let id = a.watch(&mut ta, kb, "thread_watch", json!({})).unwrap();
        b.pump(&mut tb, &none, &[ka]);
        b.start(&mut tb, ka, id, Ok(json!({}))).unwrap();
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.take(id), Some(Answer::Value(json!({}))));
        hub.disconnect(kb);
        a.unwatch(&mut ta, id);
        a.pump(&mut ta, &none, &[kb]);
        assert_eq!(a.unsent.len(), 1, "control: it waits while a member");
        a.pump(&mut ta, &none, &[]);
        assert!(
            a.unsent.is_empty(),
            "the computer left: its stop is dropped"
        );
    }

    /// A watch asked under an id served already (the watcher restarted) and refused: the old watch under that id is
    /// served no more either. Control: one under a new id that is refused leaves the served one alone.
    #[test]
    fn a_refused_watch_under_an_id_served_is_served_no_more() {
        let hub = MemHub::new(64);
        let (ka, kb) = (key(1), key(2));
        let (_ta, mut tb) = (hub.connect(ka), hub.connect(kb));
        let mut b = Endpoint::new();
        b.start(&mut tb, ka, 1, Ok(json!({}))).unwrap();
        let no = || Err(Refusal::new("not_found", "No such thread."));
        b.start(&mut tb, ka, 2, no()).unwrap();
        assert!(b.serves(ka, 1), "control: another id's refusal leaves it");
        b.start(&mut tb, ka, 1, no()).unwrap();
        assert!(
            !b.serves(ka, 1),
            "the refused watch under its id is not served"
        );
    }
}

#[test]
fn connect_job_signatures_and_transport_policy() {
    use crate::id::Identity;
    use crate::transport::Rung;
    let a = Identity::from_seed(&[11; 32]);
    let b = Identity::from_seed(&[12; 32]);
    let signed = JobPacket::sign(&a, b.key(), b"test").unwrap();
    assert_eq!(JobPacket::open(&signed, a.key(), b.key()).unwrap(), b"test");
    assert!(JobPacket::open(&signed, b.key(), a.key()).is_none());
    let mut forged = signed;
    *forged.last_mut().unwrap() ^= 1;
    assert!(JobPacket::open(&forged, a.key(), b.key()).is_none());
    assert_eq!(transport_rung(None, false), TransportRung::Mailbox);
    assert_eq!(transport_rung(Some(Rung::Lan), false), TransportRung::Lan);
    assert_eq!(
        transport_rung(Some(Rung::Direct), false),
        TransportRung::Direct
    );
    assert_eq!(
        transport_rung(Some(Rung::Direct), true),
        TransportRung::Relay
    );
    assert_eq!(
        transport_rung(Some(Rung::OwnRelay), false),
        TransportRung::Relay
    );
}
