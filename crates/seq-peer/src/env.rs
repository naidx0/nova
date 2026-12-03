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
//! pushes items ([`Endpoint::push`]) until either end stops it, and the watcher says how far it has got with a
//! [`StreamCursor`] ([`Endpoint::ack`]), so the computer watched sends again only what did not arrive. What a watch
//! carries is the app's (`seq_shell::peers::env`: a thread's run as the stream's batches and snapshot, a computer's
//! threads and their status); this engine keeps who may watch, whose pushes count and how many watches there are.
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
    /// the same id, then pushes until either end unwatches.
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
    /// Watch `id` is over: the watcher stopped it, or the computer watched no longer serves it.
    Unwatch {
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
    notes: VecDeque<Note>,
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
        if matches!(a, Some(Answer::Refused(_) | Answer::TimedOut)) {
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

    /// Stop this computer's watch `id`; nothing more of it is taken.
    pub fn unwatch(&mut self, t: &mut dyn Transport, id: u64) {
        self.pending.remove(&id);
        self.done.remove(&id);
        if let Some(host) = self.watching.remove(&id) {
            let _ = send(t, host, &Frame::Unwatch { id });
        }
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
            let _ = send(t, to, &Frame::Unwatch { id });
        }
    }

    /// Give up on questions older than `after`: each becomes [`Answer::TimedOut`].
    pub fn expire(&mut self, after: Duration) {
        let late: Vec<u64> = (self.pending.iter())
            .filter(|(_, p)| p.at.elapsed() >= after)
            .map(|(id, _)| *id)
            .collect();
        for id in late {
            self.pending.remove(&id);
            self.done.insert(id, Answer::TimedOut);
        }
    }

    /// Read what arrived: answer the calls of the computers in `members` (the device circle, this one left out) from
    /// `serve`, refuse every other caller before any method runs, and file the replies to this computer's questions.
    /// A watch asked by a member, a member watcher's cursor or stop, an item or end of this computer's own watch from
    /// the member it is on, and a link change are filed for the app ([`Endpoint::notes`]); anything else of a watch is
    /// dropped. Watches either way with a computer no longer in `members` end here.
    pub fn pump(&mut self, t: &mut dyn Transport, serve: &dyn Serve, members: &[KeyId]) {
        while let Some(r) = t.try_recv() {
            let (from, bytes) = match r {
                Received::Frame { from, bytes } => (from, bytes),
                Received::Link(e) => {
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
                            match serve.call(&method, &args) {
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
                    if self.accept(id, &from) {
                        self.done.insert(id, Answer::Value(value));
                    }
                }
                Frame::Refused { id, code, message } => {
                    if self.accept(id, &from) {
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
                    match self.watching.get(&id) == Some(&from) && members.contains(&from) {
                        true => self.notes.push_back(Note::Pushed { id, item }),
                        false => self.stats.dropped += 1,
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
                                let _ = send(t, from, &Frame::Unwatch { id });
                            }
                        }
                    }
                }
                Frame::Unwatch { id } => {
                    if !members.contains(&from) {
                        self.stats.dropped += 1;
                    } else if self.served.remove(&(from, id)) {
                        self.notes.push_back(Note::Unwatched { from, id });
                    } else if self.watching.get(&id) == Some(&from) {
                        self.watching.remove(&id);
                        self.pending.remove(&id);
                        self.notes.push_back(Note::Ended { id });
                    } else {
                        self.stats.dropped += 1;
                    }
                }
            }
        }
        // A computer that left the circle watches nothing here any more, and nothing of it is watched from here: each
        // watch this computer held on it ends now (the app hears the end), and what it sends for one is dropped.
        self.served.retain(|(k, _)| members.contains(k));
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
        self.expire(TIMEOUT);
    }

    /// A reply counts only for a question still waiting, from the computer it was sent to.
    fn accept(&mut self, id: u64, from: &KeyId) -> bool {
        match self.pending.get(&id) {
            Some(p) if p.to == *from => {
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
        a.expire(Duration::ZERO);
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
        send(&mut ta, kb, &Frame::Unwatch { id: 77 }).unwrap();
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
}
