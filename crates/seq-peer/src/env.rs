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
use crate::id::KeyId;
use crate::transport::{Received, Route, Transport, TransportError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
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

    /// The answer to question `id`, once it is in (taken: asking again gives `None`).
    pub fn take(&mut self, id: u64) -> Option<Answer> {
        self.done.remove(&id)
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
    pub fn pump(&mut self, t: &mut dyn Transport, serve: &dyn Serve, members: &[KeyId]) {
        while let Some(r) = t.try_recv() {
            let Received::Frame { from, bytes } = r else {
                continue;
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
            }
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
        for _ in 0..8 {
            b.0.pump(b.1, b.2, b.3);
            a.0.pump(a.1, &none, &[]);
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
        a.pump(&mut ta, &Echo::default(), &[]);
        assert_eq!(a.take(id), None);
        assert_eq!(a.stats().dropped, 2);
        a.expire(Duration::ZERO);
        assert_eq!(a.take(id), Some(Answer::TimedOut));
    }
}
