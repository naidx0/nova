//! A second link on computer three for the inputs a native desk cannot originate,
//! including an old click, a future client and a tool with no run.
use crate::{Result, catalog::Verb, check::Book, issue, world::World};
use nova_model::{ActId, Down, Got, No, NoCode, Outcome, RunId, Up, terminal::TerminalDown};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

pub enum Receipt {
    // The phone or desk took the command. Its acts have their own receipts in Player.
    Window,
    Hello(usize),
    Act(ActId, Option<NoCode>),
    Get(u64, Option<NoCode>),
    // A notification has no receipt. It doesn't earn credit for acceptance.
    Sent,
}

struct Line {
    send: mpsc::UnboundedSender<Up>,
    hear: mpsc::Receiver<Down>,
    welcomed: bool,
}

impl Line {
    fn new(world: &World) -> Result<Self> {
        let (send, hear) = nova_link::connect(world.road(2, 0)?, "another");
        Ok(Self { send, hear, welcomed: false })
    }
}

pub struct Wire {
    lines: Vec<Line>,
    done: BTreeMap<ActId, Outcome>,
    got: BTreeMap<u64, std::result::Result<Got, No>>,
    pub run: Option<RunId>,
}

impl Wire {
    pub fn new(world: &World) -> Result<Self> {
        Ok(Self { lines: vec![Line::new(world)?], done: BTreeMap::new(), got: BTreeMap::new(), run: None })
    }

    pub fn hello(&mut self, world: &World) -> Result<Receipt> {
        // nova_link::connect always issues Hello first.
        self.lines.push(Line::new(world)?);
        Ok(Receipt::Hello(self.lines.len() - 1))
    }

    pub fn send(&mut self, verb: Verb, up: Up, expect: Option<NoCode>) -> Result<Receipt> {
        if Verb::up(&up) != verb {
            return Err(issue("setup", format!("wanted {verb:?}, sent {:?}", Verb::up(&up))));
        }
        let receipt = match &up {
            Up::Do(it) => Receipt::Act(it.id, expect),
            Up::Get { id, .. } => Receipt::Get(*id, expect),
            _ => Receipt::Sent,
        };
        self.lines[0].send.send(up).map_err(|_| issue("ended", "the extra link ended"))?;
        Ok(receipt)
    }

    pub fn read(&mut self) -> Result<()> {
        for line in &mut self.lines {
            while let Ok(down) = line.hear.try_recv() {
                match down {
                    Down::Welcome { .. } => line.welcomed = true,
                    Down::Bye { .. } => line.welcomed = false,
                    Down::Done { id, outcome } => {
                        if self.done.insert(id, outcome).is_some() {
                            return Err(issue("doubled", "two receipts on the extra link"));
                        }
                    }
                    Down::Got { id, got } => {
                        if self.got.insert(id, got).is_some() {
                            return Err(issue("doubled", "two answers to a read"));
                        }
                    }
                    Down::Terminal { down: TerminalDown::Frame(frame), .. } => self.run = Some(frame.run),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn check(&self, verb: Verb, receipt: Receipt, book: &Book) -> Result<char> {
        let missing = || issue("wait", format!("{verb:?} still has no answer"));
        let (expect, actual) = match receipt {
            Receipt::Window => return Ok(' '),
            Receipt::Sent => return Ok('?'),
            Receipt::Hello(n) => {
                if !self.lines[n].welcomed {
                    return Err(missing());
                }
                return Ok(' ');
            }
            Receipt::Act(id, expect) => {
                let outcome = self.done.get(&id).ok_or_else(missing)?;
                // An unknown act must be retried after upgrading so the host explicitly never records it.
                // What is done with the models of this computer is not written down: one of these holds a key.
                let never = matches!(
                    verb,
                    Verb::Unknown
                        | Verb::LocalSetUp
                        | Verb::LocalGet
                        | Verb::LocalStop
                        | Verb::LocalLetGo
                        | Verb::LocalDelete
                        | Verb::LocalAddress
                );
                let stored = (!never).then_some(outcome);
                if book.receipts.get(&id) != stored {
                    return Err(issue("lost", format!("{verb:?} receipt differs from the store")));
                }
                let no = match outcome {
                    Outcome::Ok => None,
                    Outcome::No(no) => Some(no.code),
                };
                (expect, no)
            }
            Receipt::Get(id, expect) => {
                let got = self.got.get(&id).ok_or_else(missing)?;
                if verb == Verb::GetFolders
                    && !matches!(got, Ok(Got::Folders(it)) if it.names.iter().any(|n| n == "shop"))
                {
                    return Err(issue("answer", "the list of folders is missing the shop"));
                }
                (expect, got.as_ref().err().map(|no| no.code))
            }
        };
        if expect != actual {
            return Err(issue("answer", format!("{verb:?} expected {expect:?}, received {actual:?}")));
        }
        Ok(if actual.is_some() { '!' } else { ' ' })
    }
}
