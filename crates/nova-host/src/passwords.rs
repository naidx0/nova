//! Saved passwords on their way to another computer of the person. They lie in the window's own store and never here: the
//! engine that is asked asks its windows, the one that asks hands on what came, and in between there is one sealed piece
//! that neither can open. Nothing of it is written down or logged.
//!
//! Only a window at this very computer says yes. A window on another one, a guest and the program of an agent do not even
//! hear that somebody asks.

use crate::{Host, Window, decisions::clean, lock, servers::across::Pipe};
use nova_link::{Ear, Line, Out};
use nova_model::{
    Down, No, NoCode,
    passwords::{AskPasswords, Gives, GotPasswords, Marks, Passwords, PasswordsAsk},
};
use nova_store::no;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::oneshot, time::timeout};
use uuid::Uuid;

type Came<T> = Result<T, No>;

/// The engine there ends its question first, so that it can say why.
const LATER: Duration = Duration::from_secs(10);
/// It hangs up. An older Nova does, and so does one that takes nobody any more.
const SILENT: &str = "The other computer gave no answer. It may need the new Nova.";
/// It did not even hang up.
const LATE: &str = "The other computer gave no answer in time. Try again.";
/// So long is the name of a computer at most.
const NAME: usize = 40;
const OVER: &str = "Nobody waits for that any more.";

#[derive(Default)]
pub(crate) struct Asked {
    /// What the windows of this computer are asked, by the number that the engine gave it.
    here: Mutex<HashMap<Uuid, Waits>>,
    /// What windows of this computer wait for, by the number of their wish. Whoever drops one of these ends it.
    there: Mutex<HashMap<Uuid, (u64, oneshot::Sender<()>)>>,
}

struct Waits {
    /// The windows that heard of it and can still answer. When none of them is left nobody can.
    windows: HashSet<u64>,
    /// The person is asked, and not only what there is.
    person: bool,
    which: bool,
    /// What the windows said so far, in one.
    many: Option<Many>,
    says: oneshot::Sender<Option<Gives>>,
}

/// What a window says of what there is, the least first. That they could not be read is more than that there are none.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Many {
    Zero,
    Unread,
    Are(u32),
    Which(Marks),
}

impl Many {
    fn gives(self) -> Gives {
        match self {
            Self::Zero => Gives::Count(0),
            Self::Unread => Gives::Unread,
            Self::Are(many) => Gives::Count(many),
            Self::Which(marks) => Gives::Which(marks),
        }
    }

    /// Each window may know of some that the other one does not know of.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Which(mut one), Self::Which(other)) => {
                for (all, more) in [(&mut one.all, other.all), (&mut one.left, other.left)] {
                    all.extend(more);
                    all.sort_unstable();
                    all.dedup();
                }
                Self::Which(one)
            }
            (one, other) => one.max(other),
        }
    }
}

impl Asked {
    pub fn window_gone(&self, window: u64) {
        lock(&self.there).retain(|_, it| it.0 != window);
        let mut here = lock(&self.here);
        let its = here.iter_mut().filter(|(_, it)| it.windows.contains(&window));
        // It never said how many it knows of, so what the others said is no word about whether there are any.
        let its = its.map(|(id, it)| {
            it.many.take_if(|_| it.person);
            *id
        });
        let its: Vec<_> = its.collect();
        its.into_iter().for_each(|id| without(&mut here, id, window));
    }
}

/// This window says nothing more to it. After the last one it is over, with the most that any of them knew of.
fn without(here: &mut HashMap<Uuid, Waits>, id: Uuid, window: u64) {
    let Some(it) = here.get_mut(&id) else { return };
    it.windows.remove(&window);
    if it.windows.is_empty()
        && let Some(it) = here.remove(&id)
        && let Some(many) = it.many
    {
        _ = it.says.send(Some(many.gives()));
    }
}

/// However it ends, the question goes from the windows, and an answer that comes later finds nobody.
struct Ends<'a>(&'a Host, Uuid, bool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        lock(&self.0.passwords.here).remove(&self.1);
        if self.2 {
            self.0.core().send(&Down::PageCut { id: self.1 }, asks);
        }
    }
}

fn asks(window: &Window) -> bool {
    window.is_here() && !window.small && !window.command
}

fn failed(words: impl Into<String>) -> No {
    no(NoCode::Failed, words)
}

impl Host {
    /// A window of this computer says it. Whoever calls this has looked that it is one. What it wants and what it takes back
    /// is noted before this gives anything back, in the order in which the window said it: the rest may run in any.
    pub(crate) fn asked_for_passwords(
        self: &Arc<Self>,
        window: u64,
        ask: AskPasswords,
    ) -> impl Future<Output = Came<GotPasswords>> + Send + use<> {
        let (ends, ended) = oneshot::channel();
        match &ask {
            AskPasswords::Bring { wish, .. } => _ = lock(&self.passwords.there).insert(wish.id, (window, ends)),
            AskPasswords::Leave(id) => {
                lock(&self.passwords.there).retain(|it, (of, _)| (*it, *of) != (*id, window));
            }
            AskPasswords::Count { .. } | AskPasswords::Says { .. } => {}
        }
        let host = self.clone();
        async move { host.answers_for_passwords(window, ask, ended).await }
    }

    /// `ended`: a wish is over as soon as nobody has the other half of it any more.
    async fn answers_for_passwords(
        &self,
        window: u64,
        ask: AskPasswords,
        ended: oneshot::Receiver<()>,
    ) -> Came<GotPasswords> {
        match ask {
            AskPasswords::Count { road } => {
                let long = self.limits.counts + LATER;
                let said = match self.passwords_there(&road, &Passwords::PasswordsWhich, long).await {
                    // An older Nova hangs up on that word, and knows the one before it.
                    Err(no) if no.words == SILENT => {
                        self.passwords_there(&road, &Passwords::PasswordsCount, long).await
                    }
                    said => said,
                };
                match said? {
                    Gives::Which(marks) => Ok(GotPasswords::Which(marks)),
                    Gives::Count(many) => Ok(GotPasswords::Count(many)),
                    Gives::Sealed(_) | Gives::Unread => Err(failed(SILENT)),
                }
            }
            AskPasswords::Bring { road, wish } => {
                let id = wish.id;
                let there = Passwords::PasswordsWish { wish, name: self.me.name.clone() };
                let came = tokio::select! {
                    biased;
                    // Taken back before it began: nobody there hears of it.
                    _ = ended => Err(failed(OVER)),
                    came = self.passwords_there(&road, &there, self.limits.gives + LATER) => came,
                };
                lock(&self.passwords.there).remove(&id);
                match came? {
                    Gives::Sealed(it) => Ok(GotPasswords::Sealed(it)),
                    // What was new there is gone since.
                    Gives::Count(_) => Ok(GotPasswords::Count(0)),
                    Gives::Which(_) | Gives::Unread => Err(failed(SILENT)),
                }
            }
            AskPasswords::Leave(_) => Ok(GotPasswords::Heard),
            AskPasswords::Says { id, gives } => self.passwords_said(window, id, gives),
        }
    }

    async fn passwords_there(&self, road: &str, what: &Passwords, long: Duration) -> Came<Gives> {
        // The way there has a time of its own. Whoever did not answer yet is not away for that.
        let mut pipe = Pipe::opens(&self.peer(road).await?).await?;
        timeout(long, pipe.asks::<Gives>(what, SILENT)).await.map_err(|_| failed(LATE))?
    }

    fn passwords_said(&self, window: u64, id: Uuid, gives: Option<Gives>) -> Came<GotPasswords> {
        let mut all = lock(&self.passwords.here);
        let over = || no(NoCode::Missing, OVER);
        let it = all.get_mut(&id).filter(|it| it.windows.contains(&window)).ok_or_else(over)?;
        let many = match gives {
            Some(Gives::Count(0)) => Many::Zero,
            Some(Gives::Unread) => Many::Unread,
            Some(Gives::Count(many)) if !it.person => Many::Are(many),
            Some(Gives::Which(marks)) if it.which => Many::Which(marks),
            gives @ (None | Some(Gives::Sealed(_))) if it.person || gives.is_none() => {
                let it = all.remove(&id).ok_or_else(over)?;
                return it.says.send(gives).map(|()| GotPasswords::Heard).map_err(|_| over());
            }
            _ => return Err(no(NoCode::Invalid, "That is not what was asked.")),
        };
        it.many = Some(match it.many.take() {
            Some(known) => known.and(many),
            None => many,
        });
        without(&mut all, id, window);
        Ok(GotPasswords::Heard)
    }

    /// Another computer of the person asks. It hears one answer, and that only while it still may.
    pub(crate) async fn serves_passwords(
        self: &Arc<Self>,
        what: Passwords,
        device: &str,
        ear: &mut Ear,
        line: &Line,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) {
        let answer = tokio::select! {
            biased;
            // It gave up, or the line broke.
            _ = ear.frame() => return,
            answer = self.asks_for_passwords(what, device) => answer,
        };
        if active()
            && let Ok(out) = Out::words(&answer)
        {
            // Whoever only sends and goes takes the answer along, see `serve`.
            line.end(Some(out));
            std::future::pending().await
        }
    }

    async fn asks_for_passwords(&self, what: Passwords, device: &str) -> Came<Gives> {
        let me = &self.me.name;
        let closed = || no(NoCode::Missing, format!("Open Nova on {me}, and try again."));
        let unread = || failed(format!("The passwords on {me} could not be read."));
        let which = matches!(what, Passwords::PasswordsWhich);
        let (wish, name) = match what {
            Passwords::PasswordsWish { wish, name } => (Some(wish), clean(&name, NAME)),
            Passwords::PasswordsCount | Passwords::PasswordsWhich => (None, String::new()),
        };
        let (id, person, (says, said)) = (Uuid::new_v4(), wish.is_some(), oneshot::channel());
        let new = wish.as_ref().is_some_and(|it| !it.only.is_empty());
        let _ends = {
            let mut core = self.core();
            let windows: HashSet<_> = core.windows.iter().filter(|(_, it)| asks(it)).map(|(id, _)| *id).collect();
            if windows.is_empty() {
                return Err(closed());
            }
            {
                let mut all = lock(&self.passwords.here);
                if person && all.values().any(|it| it.person) {
                    return Err(failed(format!("{me} is asked already.")));
                }
                all.insert(id, Waits { windows, person, which, many: None, says });
            }
            core.send(&Down::Passwords(PasswordsAsk { id, device: device.into(), name, wish, which }), asks);
            Ends(self, id, person)
        };
        match timeout(if person { self.limits.gives } else { self.limits.counts }, said).await {
            Ok(Ok(Some(Gives::Unread))) => Err(unread()),
            Ok(Ok(Some(Gives::Count(_)))) if person && !new => Err(failed(format!("No passwords are saved on {me}."))),
            Ok(Ok(Some(gives))) => Ok(gives),
            Ok(Ok(None)) => Err(failed(format!("{me} gave none."))),
            Ok(Err(_)) => Err(closed()),
            Err(_) if person => Err(failed(format!("Nobody said yes on {me}. Try again when you are there."))),
            // One of them does not answer. What the others said counts.
            Err(_) => match lock(&self.passwords.here).get_mut(&id).and_then(|it| it.many.take()) {
                Some(Many::Unread) => Err(unread()),
                many => many.map(Many::gives).ok_or_else(closed),
            },
        }
    }
}
