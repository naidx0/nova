use crate::{
    AWAY, COMING, Later, Out, Road, open,
    tasks::{
        self,
        time::{Instant, sleep_until, timeout},
    },
};
use nova_model::{
    Do, Down, Get, Gone, Half, HostId, Lent, No, NoCode, Outcome, PROTOCOL, Row, Since, StartId, Tail, ThingId, Up,
    Yours,
    terminal::{TerminalDown, TerminalUp},
};
use std::sync::Arc;
use std::{
    collections::{HashMap, HashSet},
    future::{pending, ready},
    io,
    time::Duration,
};
use tokio::sync::{
    Notify,
    mpsc::{self, OwnedPermit},
};

/// A window and its host often start together, and the host is there after a few of these.
const SOON: Duration = Duration::from_millis(10);
const LATER: Duration = Duration::from_secs(2);
/// A line that holds this long is one that works.
const WORKS: Duration = Duration::from_secs(1);
/// So long the dial of a press stands before the next press begins another in its place.
const PRESS: Duration = Duration::from_secs(1);
pub(crate) const WELCOME: Duration = Duration::from_secs(10);
/// How long what a window said may still take after it has gone.
const LEAVE: Duration = Duration::from_secs(5);
/// A road can report a refusal before the host sees Hello. Ordinary I/O errors say nothing about access.
#[derive(Debug)]
pub struct Refusal(pub &'static str);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Refusal {}

impl Refusal {
    pub fn notice(error: &io::Error) -> Option<Down> {
        let refused = error.get_ref()?.downcast_ref::<Self>()?;
        Some(Down::Bye { words: refused.0.into() })
    }
}

/// Keeps a window connected to a host.
///
/// What comes out is one stream: `Welcome` whenever the host is there, `Bye` once when it is not. After a break it asks
/// again from what the window has, and sends each act that has no answer yet again with the same id, to that host
/// only. When `Welcome` names another host, the window must supply that host's own work.
///
/// To close: drop the sender and read on until `None`. That comes when every act is answered, or after five seconds;
/// an act without its `Done` by then may not have arrived. Dropping both works too, as long as the program lives on.
pub fn connect(road: impl Road, window: &str) -> (mpsc::UnboundedSender<Up>, mpsc::Receiver<Down>) {
    connect_waking(road, window, Arc::default())
}

/// A return to the foreground can interrupt a retry, never an established stream.
pub fn connect_waking(
    road: impl Road,
    window: &str,
    wake: Arc<Notify>,
) -> (mpsc::UnboundedSender<Up>, mpsc::Receiver<Down>) {
    start(road, window, wake, false, |up| (None, up, None))
}

/// For a window that can still be sending to the last computer while a new Welcome waits in its inbox. Its acts have their ids
/// from the clock of this computer, so a Stop goes out for half a minute after the press and not later.
pub fn connect_to(
    road: impl Road,
    window: &str,
    wake: Arc<Notify>,
) -> (mpsc::UnboundedSender<(Option<HostId>, Up)>, mpsc::Receiver<Down>) {
    start(road, window, wake, true, |(host, up)| (host, up, None))
}

/// For a window whose work can wait behind a save even after the link has published a greeting. Its Stops are as those of
/// `connect_to`.
pub fn connect_window(road: impl Road, window: &str, wake: Arc<Notify>) -> (WindowSender, mpsc::Receiver<Down>) {
    let (up, down) = start(road, window, wake, true, |(host, up, seen)| (host, up, Some(seen)));
    (WindowSender { up, seen: 0 }, down)
}

pub struct WindowSender {
    up: mpsc::UnboundedSender<(Option<HostId>, Up, u64)>,
    seen: u64,
}

impl WindowSender {
    /// Once per Welcome, after retiring the old handoffs. True on a return.
    pub fn welcomed(&mut self) -> bool {
        self.seen += 1;
        self.seen > 1
    }

    pub fn say(&self, host: Option<HostId>, up: Up) {
        let _ = self.up.send((host, up, self.seen));
    }
}

type Address<T> = fn(T) -> (Option<HostId>, Up, Option<u64>);

fn start<T: Send + 'static>(
    road: impl Road,
    window: &str,
    wake: Arc<Notify>,
    dated: bool,
    address: Address<T>,
) -> (mpsc::UnboundedSender<T>, mpsc::Receiver<Down>) {
    let (up, ups) = mpsc::unbounded_channel();
    let (downs, down) = mpsc::channel(256);
    let hello = crate::Greeting::Hello {
        protocol: PROTOCOL,
        window: window.into(),
        short_times: true,
        changes: true,
        leaves_out: true,
    };
    tasks::spawn(
        Client {
            road: Arc::new(road),
            wake,
            hello,
            dated,
            address,
            ups,
            downs,
            welcomes: 0,
            kept: Kept::default(),
            owed: None,
            away: None,
            broke: None,
            leave: None,
            early: false,
        }
        .run(),
    );
    (up, down)
}

/// Something is to come in front there.
fn is_show(get: &Get) -> bool {
    matches!(get, Get::Show { .. })
}

async fn at(when: Option<Instant>) {
    if let Some(when) = when { sleep_until(when).await } else { pending().await }
}

struct Client<R, T> {
    road: Arc<R>,
    wake: Arc<Notify>,
    hello: crate::Greeting,
    /// The ids of its acts are from the clock of this computer: they say when something was pressed.
    dated: bool,
    address: Address<T>,
    ups: mpsc::UnboundedReceiver<T>,
    downs: mpsc::Sender<Down>,
    /// Counts greetings for this window even when a change of host resets Kept.
    welcomes: u64,
    kept: Kept,
    /// An act that was refused here, until the window has heard it: a break may come while it has no room.
    owed: Option<Down>,
    /// Last reason shown, until Welcome. Silence must not overwrite a refusal.
    away: Option<String>,
    /// The line broke, until the window has heard one or the other: when it is told so.
    broke: Option<Instant>,
    /// The window has gone. Until then its acts may still find the host.
    leave: Option<Instant>,
    /// The window said its last word before it was on this line.
    early: bool,
}

/// Ends once it is certain that the host is away. From a break on until the next greeting, or until the window heard it.
type Proof = Option<Later<'static, ()>>;

/// What the window has to hear next of a host that is not there: when its patience is over that the host is away, if that is
/// certain by then, else that nobody knows yet, and then that it is away as soon as it is.
async fn news(broke: Option<Instant>, gone: &mut Proof) -> &'static str {
    let Some(gone) = gone else { return pending().await };
    if let Some(at) = broke {
        sleep_until(at).await;
        return tokio::select! {
            biased;
            () = gone => AWAY,
            () = ready(()) => COMING,
        };
    }
    gone.await;
    AWAY
}

/// Whether the other computer said that it is awake. Some roads hear it only while this is waited for.
struct Calls<'a> {
    comes: Later<'a, ()>,
    came: bool,
}

impl Calls<'_> {
    /// Ends when it says so, and only once.
    async fn come(&mut self) {
        if self.came {
            return pending().await;
        }
        (&mut self.comes).await;
        self.came = true;
    }
}

async fn come(calls: &mut Option<Calls<'_>>) {
    let Some(calls) = calls else { return pending().await };
    calls.come().await;
}

impl<R: Road, T: Send> Client<R, T> {
    async fn run(mut self) {
        let mut wait = SOON;
        let mut gone: Proof = None;
        while !self.done() {
            let (began, done) = (Instant::now(), self.kept.done);
            // From before the dial: who wakes while it comes to its end calls only once, and that counts for the rest after it.
            let road = self.road.clone();
            let mut calls = Some(Calls { comes: road.calls(), came: false });
            // Once read, a last reply must survive a failed write even if the window is full.
            if let Some(bye) = self.talk(&mut gone, &mut calls).await.unwrap_or_else(|why| Refusal::notice(&why)) {
                self.hear(bye).await;
                gone = None;
            }
            self.pay().await;
            for id in self.kept.once.clone() {
                self.says_broke(id).await;
            }
            // A host that was there a moment ago is worth trying at once; one that is not, or ends the line right away
            // with nothing done, less and less often.
            let failed = self.away.is_some() || gone.is_some() || began.elapsed() < WORKS && self.kept.done == done;
            wait = if failed && self.leave.is_none() { (wait * 2).min(LATER) } else { SOON };
            if self.away.is_none() && gone.is_none() {
                // Before the first welcome there is nothing that a person could go on seeing.
                let patience = if self.kept.start.is_some() { self.road.patience() } else { Duration::ZERO };
                self.broke = Some(Instant::now() + patience);
                let road = self.road.clone();
                gone = Some(Box::pin(async move { road.gone().await }));
            }
            if self.broke.is_some_and(|at| Instant::now() >= at) {
                let words = news(self.broke, &mut gone).await;
                self.says(words, &mut gone).await;
            }
            let until = Instant::now() + wait;
            let wake = self.wake.clone();
            let foreground = wake.notified();
            tokio::pin!(foreground);
            let mut calls = calls.unwrap_or_else(|| Calls { comes: road.calls(), came: false });
            while !self.done() && !calls.came {
                let broke = self.broke;
                tokio::select! {
                    up = self.window() => if let Some(up) = up {
                        self.take(up).await;
                    },
                    words = news(broke, &mut gone) => self.says(words, &mut gone).await,
                    () = sleep_until(until) => break,
                    () = &mut foreground => break,
                    () = calls.come() => break,
                }
            }
        }
    }

    /// What `news` gave.
    async fn says(&mut self, words: &'static str, gone: &mut Proof) {
        // It may be asked once more when the window has no room now and the line comes to its end meanwhile.
        if words == AWAY {
            *gone = Some(Box::pin(ready(())));
        }
        // Who never saw the host is told that it is being looked for by the window itself.
        if words == AWAY || self.kept.start.is_some() {
            self.hear(Down::Bye { words: words.into() }).await;
        }
        self.broke = None;
        if words == AWAY {
            *gone = None;
        }
    }

    fn done(&self) -> bool {
        self.leave.is_some_and(|until| self.kept.acts.is_empty() || Instant::now() >= until)
    }

    /// What the window says next, down to the last word. `None` once, when it leaves; after that nothing more comes.
    async fn window(&mut self) -> Option<Up> {
        while self.leave.is_none() {
            tokio::select! {
                biased;
                up = self.ups.recv() => {
                    let Some(up) = up else {
                        self.leave = Some(Instant::now() + LEAVE);
                        return None;
                    };
                    // Even a word for a different host consumes its place in the queue.
                    self.early = self.kept.before_welcome != Some(0);
                    let stale = self.kept.start.is_some() && self.early;
                    if let Some(left) = &mut self.kept.before_welcome {
                        *left = left.saturating_sub(1);
                    }
                    let (to, mut up, seen) = (self.address)(up);
                    let before = seen.is_some_and(|n| n != self.welcomes);
                    if before && matches!(&up, Up::Get { get, .. } if is_show(get)) {
                        continue;
                    }
                    // The window says again what of this still counts.
                    if before
                        && let Up::Terminal { up: TerminalUp::Type { .. } | TerminalUp::Again { .. }, .. } = &up
                    {
                        continue;
                    }
                    if to.is_none_or(|id| *self.kept.host.get_or_insert(id) == id) {
                        if let Up::Lent(all) = &mut up {
                            // Reports queued before the sender left can still follow a replay.
                            if self.ups.is_closed() {
                                all.retain(|loan| !loan.tab);
                            }
                            // First contact accepts work composed before the first greeting.
                            let behind = self.welcomes > 1 && before;
                            self.kept.filter_turns(all, stale || behind);
                        }
                        return Some(up);
                    }
                }
                // Nobody listens any more, so nothing new counts, but what was said before does.
                () = self.downs.closed() => self.ups.close(),
            }
        }
        pending().await
    }

    /// Keeps what was said, ready to go. What could never arrive gets its answer here. A Stop that is too late gets none: the
    /// window counts the same time and has given it up.
    async fn take(&mut self, up: Up) -> Option<Out> {
        if matches!(&up, Up::Do(it) if self.dated && it.is_too_late()) {
            return None;
        }
        let out = Out::words(&up).ok();
        match up {
            Up::Do(it) if out.is_none() => {
                let no = No { code: NoCode::Invalid, words: "This is too long to send.".into() };
                self.owed = Some(Down::Done { id: it.id, outcome: Outcome::No(no) });
                self.pay().await;
            }
            Up::Get { id, get } if get.is_once() => {
                self.kept.once.push(id);
                if self.early || out.is_none() {
                    self.says_broke(id).await;
                    return None;
                }
            }
            up => self.kept.keep(up),
        }
        out
    }

    /// Room for one more in the window, if there still is one.
    async fn room(&self) -> Option<OwnedPermit<Down>> {
        let room = self.downs.clone().reserve_owned();
        match self.leave {
            Some(until) => timeout(until.saturating_duration_since(Instant::now()), room).await.ok()?.ok(),
            None => room.await.ok(),
        }
    }

    /// To whoever asked something that is said only once: it is not known what became of it, and it does not go again.
    async fn says_broke(&mut self, id: u64) {
        let no = No { code: NoCode::Failed, words: nova_model::BROKE.into() };
        self.hear(Down::Got { id, got: Err(no) }).await;
    }

    async fn pay(&mut self) {
        if self.owed.is_some()
            && let Some(room) = self.room().await
            && let Some(down) = self.owed.take()
        {
            room.send(down);
        }
    }

    /// Room first: when the line breaks while the window stands still, this must not count as heard.
    async fn hear(&mut self, down: Down) {
        if matches!(&down, Down::Bye { words } if self.away.as_ref() == Some(words)) {
            return;
        }
        let room = self.room().await;
        if let Down::Welcome { host, .. } = &down
            && self.kept.host.is_some_and(|before| before != host.id)
        {
            // Even the words still in the channel were for the old host. Do this before publishing Welcome.
            self.kept = Kept { quiet: self.kept.quiet, done: self.kept.done, ..Kept::default() };
            for _ in 0..self.ups.len() {
                let _ = self.ups.try_recv();
            }
        }
        let returning = self.kept.start.is_some();
        let heard = self.kept.hear(&down);
        if matches!(down, Down::Welcome { .. }) {
            // Only a returning host can have a previous connection's reports in flight.
            self.kept.before_welcome = Some(if returning { self.ups.len() } else { 0 });
        }
        if heard && let Some(room) = room {
            match &down {
                Down::Welcome { .. } => {
                    self.welcomes += 1;
                    // How long a press for this counts only the window knows, and it asks once more by itself.
                    self.kept.gets.retain(|it| !is_show(&it.1));
                    (self.away, self.broke) = (None, None);
                }
                Down::Bye { words } => (self.away, self.broke) = (Some(words.clone()), None),
                _ => {}
            }
            room.send(down);
        }
    }

    /// One connection, until it breaks or is not needed any more. `calls` ends with the welcome: whoever waits for one holds a
    /// place at the engine here, and the line can stand for days.
    async fn talk(&mut self, gone: &mut Proof, calls: &mut Option<Calls<'_>>) -> io::Result<Option<Down>> {
        let road = Arc::clone(&self.road);
        let dial = || Box::pin(async { timeout(WELCOME, road.dial()).await.map_err(|_| io::ErrorKind::TimedOut)? });
        // A press dials once more beside the one on its way and never ends that: on a slow relay whoever taps still gets there.
        let mut first = dial();
        let mut second = None;
        let stream = loop {
            let (broke, out) = (self.broke, self.away.is_some() || gone.is_some());
            let beside = async { if let Some((_, dial)) = &mut second { dial.await } else { pending().await } };
            tokio::select! {
                biased;
                result = &mut first => match (result, second.take()) {
                    (Err(_), Some((_, next))) => first = next,
                    (result, _) => break result?,
                },
                result = beside => {
                    second = None;
                    if let Ok(stream) = result {
                        break stream;
                    }
                }
                () = self.wake.notified(), if out => {
                    if second.as_ref().is_none_or(|(at, _): &(Instant, _)| at.elapsed() >= PRESS) {
                        second = Some((Instant::now(), dial()));
                    }
                }
                words = news(broke, gone) => self.says(words, gone).await,
                () = come(calls) => {}
            }
        };
        let (mut ear, line, send) = open(stream);
        let mut told = crate::Told::default();
        let mut welcomed = false;
        let hear = async {
            line.send(Out::words(&self.hello)?);
            let first = {
                let first = timeout(self.road.welcome_in(), ear.next::<Down>());
                tokio::pin!(first);
                loop {
                    let broke = self.broke;
                    tokio::select! {
                        biased;
                        first = &mut first => break first.map_err(|_| io::ErrorKind::TimedOut)??,
                        words = news(broke, gone) => self.says(words, gone).await,
                        () = come(calls) => {}
                    }
                }
            };
            if !matches!(first, Down::Welcome { .. }) {
                return Ok(matches!(first, Down::Bye { .. }).then_some(first));
            }
            welcomed = true;
            *calls = None;
            self.hear(first).await;
            *gone = None;
            // The sender can leave during the dial. Retrying its acts must not reclaim a replacement's tabs.
            if self.ups.is_closed()
                && let Some(all) = &mut self.kept.lent
            {
                all.retain(|loan| !loan.tab);
            }
            let dated = self.dated;
            self.kept.acts.retain(|it| !dated || !it.is_too_late());
            for out in self.kept.again().iter().flat_map(Out::words) {
                line.send(out);
            }
            while !self.done() {
                let leave = self.leave;
                let left = at(leave);
                tokio::select! {
                    up = self.window() => {
                        if let Some(up) = up && let Some(out) = self.take(up).await {
                            line.send(out);
                        }
                    }
                    down = ear.frame() => {
                        // What this version has no words for is for a newer window. See `PROTOCOL`.
                        let Some(down) = told.hear(&down?)? else { continue };
                        if matches!(down, Down::Bye { .. }) {
                            return Ok(Some(down));
                        }
                        if matches!(down, Down::Welcome { .. }) {
                            return Err(io::ErrorKind::InvalidData.into());
                        }
                        // A restored store rejected a changes-only request. Reopen before any
                        // following list or receipt can make an empty page look current.
                        if let Down::Items { thing, anew: true, older: Some(_), .. } = &down
                            && self.kept.open.get(thing).is_some_and(|o| o.complete && !o.begun)
                        {
                            for page in self.kept.open.values_mut().filter(|o| o.complete) {
                                page.complete = false;
                                page.since = None;
                            }
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        self.hear(down).await;
                    }
                    () = left => {}
                }
            }
            std::io::Result::Ok(None)
        };
        let result = tokio::select! {
            result = hear => result,
            result = send => result.map(|()| None),
        };
        // A tab's handoff ends with this connection, even when the next Welcome beats the window to it.
        if welcomed && self.kept.start.is_some() {
            self.kept.before_welcome = None;
            for turns in self.kept.turns.values_mut() {
                if let Some(id) = turns.live.take() {
                    turns.published = Some(id);
                }
            }
            for loan in self.kept.lent.iter_mut().flatten().filter(|it| it.tab) {
                let _ = loan.needs.take_if(|need| need.what == nova_model::Needs::Turn);
            }
        }
        result
    }
}

/// What has to be said again after a break.
#[derive(Default)]
struct Kept {
    /// An address from the saved desk can precede the first successful connection.
    host: Option<HostId>,
    start: Option<StartId>,
    watch: Option<Option<Since>>,
    open: HashMap<ThingId, Open>,
    /// Deleted for good. An answer that crosses this on its way is not for anyone any more.
    gone: HashSet<ThingId>,
    acts: Vec<Do>,
    /// How many acts were answered, and how often typed words or a part of a long answer arrived. A line that did one of
    /// them was worth it.
    done: usize,
    gets: Vec<(u64, Get)>,
    /// Those on their way that are never asked again.
    once: Vec<u64>,
    pages: Option<Vec<ThingId>>,
    keeps: Option<Vec<ThingId>>,
    rests: Option<Vec<ThingId>>,
    yours: Option<Vec<Yours>>,
    lent: Option<Vec<Lent>>,
    /// None between connections, then the remaining words queued before Welcome.
    before_welcome: Option<usize>,
    turns: HashMap<nova_model::LentId, TabTurns>,
    /// This window shows how busy the computer there is.
    busy: bool,
    offers: bool,
    /// It wants nothing of what commands print.
    quiet: bool,
}

#[derive(Default)]
struct TabTurns {
    /// Last live question on a broken connection and the latest distinct one seen during retry or Hello.
    published: Option<nova_model::AskId>,
    queued: Option<nova_model::AskId>,
    /// A late title can replace the saved report even after the next question went out.
    live: Option<nova_model::AskId>,
    present: bool,
}

struct Open {
    since: Option<Since>,
    last: u32,
    /// The last place of which something came.
    end: u64,
    /// The answer has begun to come. What came before it was for an earlier `Open`.
    begun: bool,
    /// This host delivered the requested page through a positive revision.
    complete: bool,
}

impl Kept {
    fn filter_turns(&mut self, all: &mut [Lent], stale: bool) {
        for loan in all.iter_mut().filter(|it| it.tab) {
            let Some(need) = loan.needs.as_ref().filter(|it| it.what == nova_model::Needs::Turn) else {
                if let Some(turns) = self.turns.get_mut(&loan.id) {
                    turns.present = true;
                }
                continue;
            };
            let turns = self.turns.entry(loan.id).or_default();
            turns.present = true;
            let id = Some(need.id);
            if stale || id == turns.published || id == turns.queued {
                if stale && id != turns.published {
                    turns.queued = id;
                }
                loan.needs = None;
            } else {
                turns.live = id;
            }
        }
        // Reports replace the entire list. Forget closed tabs and reuse the map for title changes.
        self.turns.retain(|_, turns| std::mem::take(&mut turns.present));
    }

    fn keep(&mut self, up: Up) {
        match up {
            Up::Watch { since } => self.watch = Some(since),
            Up::Open { thing, .. } if self.gone.contains(&thing) => {}
            Up::Open { thing, since, last } => {
                let end = since.and_then(|it| it.tail).map_or(0, |it| it.n);
                self.open.insert(thing, Open { since, last, end, begun: false, complete: false });
            }
            Up::Close { thing } => _ = self.open.remove(&thing),
            Up::Do(it) => {
                if let nova_model::Act::Server(
                    nova_model::servers::DoServer::SignOut { id }
                    | nova_model::servers::DoServer::Switch { id, on: false }
                    | nova_model::servers::DoServer::Drop { id },
                ) = &it.act
                {
                    // A later SignOut, Switch off, or Drop supersedes any pending OAuth sign-in for that server.
                    self.gets.retain(|(_, get)| {
                        !matches!(get, Get::Server(nova_model::servers::AskServer::SignIn { server }) if server == id)
                    });
                }
                if !self.acts.iter().any(|a| a.id == it.id) {
                    self.acts.push(it);
                }
            }
            Up::Get { id, get } => self.gets.push((id, get)),
            Up::Pages(pages) => self.pages = Some(pages),
            Up::Keeps(keeps) => self.keeps = Some(keeps),
            Up::Rests(rests) => self.rests = Some(rests),
            Up::Yours(yours) => self.yours = Some(yours),
            Up::Lent(lent) => self.lent = Some(lent),
            Up::Busy(busy) => self.busy = busy,
            Up::Offers(offers) => self.offers = offers,
            Up::Prints(prints) => self.quiet = !prints,
            // `nova_terminal::Copy` says again what counts after a break, and who asked for a page is gone with the connection.
            Up::Hello { .. } | Up::Terminal { .. } | Up::Paged { .. } => {}
            // Whoever still writes says it again, and a window tells all that it used when the list is there again.
            // How far an update is belongs to the engine that asked. The next one asks again.
            Up::Soon(_) | Up::Uses(_) | Up::Newest(_) => {}
        }
    }

    /// Takes note of what came. False when the window did not ask for it, or not any more.
    fn hear(&mut self, down: &Down) -> bool {
        match down {
            Down::Welcome { host, start, nova, .. } => {
                (self.host, self.start) = (Some(host.id), Some(*start));
                // A guest has no main agent. Its revision numbers start over on each connection.
                if nova.0.is_nil() {
                    self.watch = self.watch.map(|_| None);
                    self.gone.clear();
                    self.open.values_mut().for_each(|o| o.since = None);
                }
                for open in self.open.values_mut() {
                    open.begun = false;
                    open.complete &= open.since.is_some();
                }
                true
            }
            Down::Rows { rev, rows, anew } => {
                if *anew {
                    self.gone.clear();
                }
                for row in rows {
                    if let Row::Gone(Gone::Thing(thing)) = row {
                        self.open.remove(thing);
                        self.gone.insert(*thing);
                    }
                }
                let start = self.start;
                self.watch.as_mut().is_some_and(|since| {
                    *since = start.map(|it| Since::heard_part(it, *since, *rev, *anew, Half::of_rows(rows)));
                    true
                })
            }
            Down::Items { thing, rev, older, anew, items } => {
                let start = self.start;
                let done = &mut self.done;
                self.open.get_mut(thing).is_some_and(|open| {
                    open.begun |= older.is_some();
                    if open.begun {
                        let had = if *anew { 0 } else { open.end };
                        open.end = items.iter().map(|it| it.n).fold(had, u64::max);
                        // Every part but the last repeats the revision we asked from.
                        open.complete &= !anew;
                        open.complete |= *rev > open.since.filter(|_| !anew).map_or(0, |s| s.rev);
                        open.since = start.map(|start| match older {
                            Some(_) => Since::heard_part(start, open.since, *rev, *anew, Half::of_items(items)),
                            None => Since::heard(start, open.since, *rev, *anew),
                        });
                        *done += usize::from(open.since.is_some_and(|it| it.half.is_some()) && !items.is_empty());
                    }
                    open.begun
                })
            }
            Down::NotOpen { thing, .. } => self.open.remove(thing).is_some(),
            Down::Grow { thing, .. } => self.open.get(thing).is_some_and(|open| open.begun),
            Down::Done { id, .. } => {
                let mine = take(&mut self.acts, |it| it.id == *id);
                self.done += usize::from(mine);
                mine
            }
            Down::Got { id, .. } => take(&mut self.gets, |(get, _)| get == id) || take(&mut self.once, |get| get == id),
            Down::Terminal { down, .. } => {
                self.done += usize::from(matches!(down, TerminalDown::Typed { .. }));
                true
            }
            Down::Bye { .. }
            | Down::ComesNewest
            | Down::Swaps
            | Down::Clock(_)
            | Down::Does { .. }
            | Down::Page(_)
            | Down::Window(_)
            | Down::Another(_)
            | Down::Here(_)
            | Down::Again { .. }
            | Down::SetHere(_)
            | Down::PageCut { .. }
            | Down::ShowLent { .. }
            | Down::Passwords(_)
            | Down::PageMay { .. } => true,
            Down::Devices(_)
            | Down::Plans(_)
            | Down::Rights(_)
            | Down::Freely(_)
            | Down::Door(_)
            | Down::Jobs(_)
            | Down::Waits(_)
            | Down::Signed(_)
            | Down::Renewal(_)
            | Down::Busy(_) => true,
        }
    }

    /// Acts first and in order, so that what is asked for after them has them in it. Then the threads, then the list:
    /// when the list says that something is done, its words are there.
    fn again(&self) -> Vec<Up> {
        let acts = self.acts.iter().cloned().map(Up::Do);
        let watch = self.watch.map(|since| Up::Watch { since });
        let open = self.open.iter().map(|(thing, o)| Up::Open {
            thing: *thing,
            since: o.since.map(|it| Since { tail: Some(Tail { n: o.end, last: o.last }).filter(|it| it.n > 0), ..it }),
            last: if o.complete { 0 } else { o.last },
        });
        let gets = self.gets.iter().map(|(id, get)| Up::Get { id: *id, get: get.clone() });
        let pages = self.pages.iter().cloned().map(Up::Pages);
        let keeps = self.keeps.iter().cloned().map(Up::Keeps);
        let rests = self.rests.iter().cloned().map(Up::Rests);
        let yours = self.yours.iter().cloned().map(Up::Yours);
        // Before the acts: a yes to an agent means one of these.
        let lent = self.lent.iter().cloned().map(Up::Lent);
        let busy = self.busy.then_some(Up::Busy(true));
        // Before the acts as well: a message among them can start a program.
        let offers = self.offers.then_some(Up::Offers(true));
        // Before a talk is opened that has such a command.
        let quiet = self.quiet.then_some(Up::Prints(false));
        quiet
            .into_iter()
            .chain(offers)
            .chain(lent)
            .chain(acts)
            .chain(open)
            .chain(watch)
            .chain(gets)
            .chain(pages)
            .chain(keeps)
            .chain(rests)
            .chain(yours)
            .chain(busy)
            .collect()
    }
}

fn take<T>(all: &mut Vec<T>, is: impl Fn(&T) -> bool) -> bool {
    let at = all.iter().position(is);
    at.map(|at| all.remove(at)).is_some()
}
