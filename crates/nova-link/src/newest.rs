//! Following another computer of the person while it brings itself to the newest Nova. Not through the connection of a window:
//! that ends when the two no longer speak the same words, and this must not.

use crate::{
    Out, Road,
    client::WELCOME,
    open,
    tasks::{
        self,
        time::{Instant, sleep, timeout},
    },
};
use nova_model::{HowFar, HowNew, Newest};
use std::{io, time::Duration};
use tokio::sync::{mpsc, watch};

const SOON: Duration = Duration::from_secs(1);
const LATER: Duration = Duration::from_secs(30);
/// Longer than any change takes that goes well.
const COMES_BACK: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
pub enum Stands {
    /// It was not heard yet.
    Dials,
    Says(HowFar),
    /// A press is kept until it is back.
    Away,
    /// It went to change over, and was not heard since.
    NotBack,
    /// Its Nova is from before it could be asked. That one is updated there.
    Old,
}

/// Lives as long as somebody looks or a press is under way. Dropped, it ends nothing at the other computer.
pub struct Follows {
    asks: mpsc::UnboundedSender<Newest>,
    pub stands: watch::Receiver<Stands>,
}

impl Follows {
    /// The person wants it. Kept while the other one is away, and said again after a break until it is there.
    pub fn brings(&self, now: bool) {
        _ = self.asks.send(Newest { begins: true, now });
    }

    /// What it waits for is cut off.
    pub fn hurries(&self) {
        _ = self.asks.send(Newest { begins: false, now: true });
    }
}

pub fn follow(road: impl Road) -> Follows {
    let (asks, asked) = mpsc::unbounded_channel();
    let (tells, stands) = watch::channel(Stands::Dials);
    let mut one = One { asked, tells, wish: Newest::default(), changes: false, left: None, heard: false };
    tasks::spawn(async move { one.run(&road).await });
    Follows { asks, stands }
}

struct One {
    asked: mpsc::UnboundedReceiver<Newest>,
    tells: watch::Sender<Stands>,
    wish: Newest,
    /// The last that it said was that it changes over.
    changes: bool,
    /// Since when it has been gone for that.
    left: Option<Instant>,
    /// It answered on this line.
    heard: bool,
}

/// Whoever followed has gone.
struct Gone;

impl One {
    async fn run(&mut self, road: &impl Road) {
        let mut wait = SOON;
        loop {
            self.heard = false;
            let Err(why) = self.talk(road).await else { return };
            if self.changes {
                self.left.get_or_insert_with(Instant::now);
            }
            let stands = match self.left {
                Some(left) if left.elapsed() < COMES_BACK => None,
                Some(_) => Some(Stands::NotBack),
                None if !self.heard && why.kind() == io::ErrorKind::ConnectionAborted => Some(Stands::Old),
                None => Some(Stands::Away),
            };
            if let Some(stands) = stands {
                self.tells(stands);
            }
            wait = if self.heard || matches!(self.left, Some(left) if left.elapsed() < COMES_BACK) {
                SOON
            } else {
                (wait * 2).min(LATER)
            };
            tokio::select! {
                () = sleep(wait) => {}
                ask = self.asked.recv() => match ask {
                    Some(ask) => self.wishes(ask),
                    None => return,
                },
            }
        }
    }

    fn tells(&self, stands: Stands) {
        self.tells.send_if_modified(|had| {
            let new = *had != stands;
            *had = stands;
            new
        });
    }

    fn wishes(&mut self, ask: Newest) {
        self.wish = Newest { begins: self.wish.begins || ask.begins, now: self.wish.now || ask.now };
    }

    /// One line, until it breaks.
    async fn talk(&mut self, road: &impl Road) -> io::Result<Gone> {
        let stream = timeout(WELCOME, road.dial()).await.map_err(|_| io::ErrorKind::TimedOut)??;
        let (mut ear, line, send) = open(stream);
        let hears = async {
            line.send(Out::words(&self.wish)?);
            loop {
                tokio::select! {
                    it = ear.frame() => {
                        let it = match it {
                            // It let this line in and ended it without a word: it does not know the question.
                            Err(why) if !self.heard && why.kind() == io::ErrorKind::UnexpectedEof => {
                                return Err(io::ErrorKind::ConnectionAborted.into());
                            }
                            it => serde_json::from_slice::<HowFar>(&it?)?,
                        };
                        (self.heard, self.left) = (true, None);
                        self.changes = matches!(it.far, HowNew::Changes { .. } | HowNew::Opens { .. });
                        if it.far.is_over() {
                            self.wish = Newest::default();
                        }
                        self.tells(Stands::Says(it));
                    }
                    ask = self.asked.recv() => {
                        let Some(ask) = ask else { return Ok(Gone) };
                        self.wishes(ask);
                        line.send(Out::words(&ask)?);
                    }
                    () = sleep(WELCOME), if !self.heard => return Err(io::ErrorKind::TimedOut.into()),
                }
            }
        };
        tokio::select! {
            it = hears => it,
            it = send => { it?; Err(io::ErrorKind::BrokenPipe.into()) }
        }
    }
}
