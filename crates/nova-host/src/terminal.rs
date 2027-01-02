//! Terminals. Each has a thread that owns the shell and its screen, takes everything about them in one order and sends
//! each window what it does not have yet. It goes on when no window looks.
//!
//! A program that floods cannot fill anything: its output is read only as fast as the screen takes it, and a window that
//! has not said that it saw the last frames gets no new one. So the next frame always shows how it is by then, and what
//! a person types passes all that is still to be drawn.

use crate::{Core, Host, say, say_ahead};
use nova_link::Line as Window;
use nova_model::{
    Down, Got, Kind, Mark, No, NoCode, RunId, ThingId, files,
    terminal::{Cells, Does, Size, TerminalDown, TerminalUp},
};
use nova_store::Keep;
use nova_terminal::{Screen, Seen, pty, sane};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::watch;
use uuid::Uuid;

pub(crate) const WAKE: &str = "terminal-wake";

pub(crate) fn report(
    w: &mut nova_store::Write,
    terminal: ThingId,
    result: Option<&str>,
) -> nova_store::Result<crate::acts::Then> {
    let Some(result) = result else {
        crate::commands::cancel(w, terminal.0)?;
        return Ok(None);
    };
    let text = format!("Your command in terminal {} {result}.", nova_model::tools::short(terminal.0));
    crate::commands::finish(w, terminal.0, &text)
}

/// The least time from one frame to the next: a screen shows no more.
const FRAME: Duration = Duration::from_millis(8);
/// Frames on their way to a window that it has not said to have seen.
const AHEAD: u64 = 3;
/// Output in pieces of this size, and how many of them wait for the screen.
const PIECE: usize = 64 << 10;
const PIECES: usize = 3;
/// Answers that may wait for a program that does not read them, in bytes.
const ANSWERS: usize = 64 << 10;
/// How long what a program said last may still come after it ended. Another one can hold the terminal for ever.
const LAST: Duration = Duration::from_millis(300);
/// The screen goes into its file this long after it changed, and not more often.
const SOON: Duration = Duration::from_millis(500);
const SELDOM: Duration = Duration::from_secs(5);
/// Nothing came for so long: time to make the older rows small, one piece at a time.
const CALM: Duration = Duration::from_millis(50);
/// So long after something was written it is looked at where the shell is and what runs in it: a command that begins says
/// nothing of itself.
const LOOKS: Duration = Duration::from_millis(200);
/// So long a new shell may take to show a prompt before it gets its first command anyway.
const SILENT: Duration = Duration::from_secs(5);
/// So long the shell stands at one place with nothing running before a command of Nova is over: it can come back for a moment
/// between two programs. Longer when nothing was ever seen to run.
const STANDS: Duration = Duration::from_millis(500);
const UNSEEN: Duration = Duration::from_secs(2);
/// How long programs have to end by themselves when their terminal is taken away.
const LEAVE: Duration = Duration::from_secs(2);
const CUT_OFF: &str = "The computer or Nova stopped, and this terminal with it.";

/// How the last row ends when somebody has to answer it.
const QUESTION: [char; 3] = ['?', ':', ']'];
/// What a window writes that nobody typed: whether it has the keyboard, and the mouse.
const REPORTS: [&[u8]; 4] = [b"\x1b[I", b"\x1b[O", b"\x1b[<", b"\x1b[M"];
/// Those about the keyboard, each as it comes.
const KEYBOARD: [&[u8]; 2] = [b"\x1b[I", b"\x1b[O"];

/// Rows that an agent gets to read.
const READ: usize = 200;

/// What a terminal shows, and why it runs no more.
pub struct Words {
    /// Nothing of one where somebody signs in.
    pub text: Option<String>,
    pub ended: Option<String>,
}

#[derive(Default)]
pub struct Terminals {
    all: Mutex<HashMap<ThingId, Sender<Order>>>,
    /// Each terminal thread holds a receiver through its last save and the end of its shell.
    threads: watch::Sender<()>,
    /// How many have a shell that runs.
    pub alive: watch::Sender<()>,
    running: Mutex<HashMap<ThingId, (Shell, Arc<AtomicUsize>)>>,
}

/// The program of a terminal that runs. `plain`: one to type in, and not one command.
#[derive(Clone)]
pub struct Shell {
    pub thing: ThingId,
    /// Its number, and when it began.
    pub program: (u32, i64),
    pub plain: bool,
}

impl Terminals {
    pub fn shells(&self) -> Vec<Shell> {
        crate::lock(&self.running).values().map(|(shell, _)| shell.clone()).collect()
    }

    pub fn plain(&self) -> bool {
        let running = crate::lock(&self.running);
        running.len() == self.alive.receiver_count()
            && running.values().all(|(shell, waits)| shell.plain && waits.load(Relaxed) == 0)
    }

    /// How many there are, and how many bytes they have in memory. One that is at something else for so long does not count.
    pub fn holds(&self) -> (usize, usize) {
        let (give, says) = channel();
        let many = crate::lock(&self.all).values().filter(|it| it.send(Order::Holds(give.clone())).is_ok()).count();
        drop(give);
        let until = Instant::now() + LAST;
        let next = || says.recv_timeout(until.saturating_duration_since(Instant::now())).ok();
        (many, std::iter::from_fn(next).sum())
    }

    /// Those that something was sent to and has not come there yet.
    pub fn waited_for(&self) -> Vec<ThingId> {
        crate::lock(&self.running).iter().filter(|(_, (_, waits))| waits.load(Relaxed) > 0).map(|it| *it.0).collect()
    }

    pub fn close(&self, window: u64, thing: ThingId) {
        if let Some(tx) = crate::lock(&self.all).get(&thing) {
            let _ = tx.send(Order::Left(window));
        }
    }

    fn leave(&self) {
        for terminal in crate::lock(&self.all).values() {
            let _ = terminal.send(Order::Leave { deleted: false });
        }
    }

    /// An update cannot leave this to Drop: the process can end before the threads even hear it.
    pub(crate) async fn finish(&self) {
        self.leave();
        let _ = tokio::time::timeout(LEAVE, self.threads.closed()).await;
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        self.leave();
    }
}

enum Order {
    /// Accepted under the engine lock. Count it until the terminal has processed it.
    Pending(Box<Order>, watch::Receiver<()>),
    /// From one window, by its number.
    Up(u64, Window, TerminalUp),
    /// From somebody it was shared with. They see the screen as it is, and change nothing about it.
    Look(u64, Window),
    /// A command of Nova, and who hears how it goes.
    Runs(Window, Uuid, String),
    /// The window has gone.
    Left(u64),
    Output(Vec<u8>),
    /// The program will say no more.
    Silent(RunId),
    Ended(RunId, Option<i32>),
    /// Nova is about to end what runs in it.
    Stops,
    /// Runs this, in that folder when it is new: its own command once more, or what is typed into a shell.
    Starts(Option<PathBuf>, String),
    /// How many bytes it has in memory.
    Holds(Sender<usize>),
    /// An agent wants the last words of it, or only that it runs.
    Read(Sender<Words>),
    /// The thing was deleted, or else the host ends.
    Leave {
        deleted: bool,
    },
}

impl Host {
    pub fn terminal(self: &Arc<Self>, window: u64, line: &Window, thing: ThingId, up: TerminalUp) {
        self.to_terminal(&self.core(), thing, Order::Up(window, line.clone(), up));
    }

    /// `Get::Runs`.
    pub fn runs_in_terminal(
        self: &Arc<Self>,
        window: u64,
        line: &Window,
        thing: ThingId,
        id: Uuid,
        command: String,
    ) -> Result<Got, No> {
        let core = self.core();
        if !core.windows.get(&window).is_some_and(crate::Window::is_here) {
            return Err(crate::no(NoCode::Forbidden, "Only Nova on the computer itself can do this."));
        }
        if command.trim().is_empty() || command.contains(char::is_control) {
            return Err(crate::no(NoCode::Invalid, "This is not one command."));
        }
        self.to_terminal(&core, thing, Order::Runs(line.clone(), id, command));
        Ok(Got::Runs)
    }

    /// For a guest, who gets what is on the screen from now on and nothing that was on it before.
    pub fn look_at_terminal(self: &Arc<Self>, core: &Core, window: u64, line: &Window, thing: ThingId, up: TerminalUp) {
        let order = match up {
            TerminalUp::Open { .. } => Order::Look(window, line.clone()),
            TerminalUp::Close | TerminalUp::Seen { .. } => Order::Up(window, line.clone(), up),
            _ => return,
        };
        self.to_terminal(core, thing, order);
    }

    /// The last words of a terminal, for an agent. One that never had a shell gets it now, so a command that an agent
    /// opens runs also when no window looks.
    pub fn read_terminal(self: &Arc<Self>, thing: ThingId) -> Receiver<Words> {
        let (give, words) = channel();
        self.to_terminal(&self.core(), thing, Order::Read(give));
        words
    }

    pub fn terminal_stops(self: &Arc<Self>, thing: ThingId) {
        self.to_terminal(&self.core(), thing, Order::Stops);
    }

    pub fn terminal_starts(self: &Arc<Self>, thing: ThingId, folder: Option<PathBuf>, words: &str) {
        self.to_terminal(&self.core(), thing, Order::Starts(folder, words.into()));
    }

    fn to_terminal(self: &Arc<Self>, core: &Core, thing: ThingId, order: Order) {
        let opens = matches!(
            order,
            Order::Read(_)
                | Order::Starts(..)
                | Order::Look(..)
                | Order::Runs(..)
                | Order::Up(_, _, TerminalUp::Open { .. })
        );
        let order = if opens || matches!(order, Order::Up(_, _, TerminalUp::Type { .. } | TerminalUp::Again { .. })) {
            let Some(work) = core.working() else { return };
            Order::Pending(Box::new(order), work)
        } else {
            order
        };
        let mut all = crate::lock(&self.terminals.all);
        let order = if let Some(there) = all.get(&thing) {
            let Err(back) = there.send(order) else { return };
            back.0
        } else {
            order
        };
        if !opens {
            return;
        }
        let (orders, inbox) = channel();
        let _ = orders.send(order);
        let host = self.clone();
        let again = orders.clone();
        let here = self.terminals.threads.subscribe();
        let made = thread::Builder::new().name("terminal".into()).spawn(move || {
            let _here = here;
            let terminal = Terminal::new(&host, thing, again);
            drop(host);
            if let Some(terminal) = terminal {
                terminal.run(&inbox);
            }
        });
        if made.is_ok() {
            all.insert(thing, orders);
        }
    }

    pub fn left(&self, window: u64) {
        for terminal in crate::lock(&self.terminals.all).values() {
            let _ = terminal.send(Order::Left(window));
        }
    }

    /// The thing is gone, and with it the shell and what was kept of it.
    pub fn end_terminal(&self, thing: ThingId) {
        if let Some(terminal) = crate::lock(&self.terminals.all).remove(&thing) {
            let _ = terminal.send(Order::Leave { deleted: true });
        }
        let _ = fs::remove_file(self.file(thing));
    }

    fn file(&self, thing: ThingId) -> PathBuf {
        self.folder.join("terminals").join(format!("{thing}.json"))
    }
}

/// What outlives the host.
#[derive(Serialize, Deserialize)]
struct Kept {
    size: Size,
    /// The history, and the screen.
    rows: [Vec<Cells>; 2],
    title: String,
    folder: Option<String>,
    ended: Option<String>,
    /// A program had the keyboard. One from before this did not say it.
    #[serde(default)]
    busy: bool,
    /// The last command of Nova that was typed, so that no engine types it twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ran: Option<Uuid>,
}

/// An engine of before did not keep where its shells are, and is about to make room. Whoever sees them from outside writes it
/// down for the next one: by the folder that the prompt names, or when there is only one.
pub fn keep_places(data: &Path, mut places: Vec<PathBuf>) {
    places.sort();
    places.dedup();
    for file in fs::read_dir(data.join("terminals")).into_iter().flatten().flatten().map(|it| it.path()) {
        let kept = fs::read(&file).ok().and_then(|it| serde_json::from_slice::<Kept>(&it).ok());
        let Some(mut kept) = kept.filter(|it| it.folder.is_none() && it.ended.is_none()) else { continue };
        let prompt = kept.rows.iter().rev().flat_map(|it| it.iter().rev()).find(|it| !it.text.trim().is_empty());
        let named = |place: &&PathBuf| {
            let home = std::env::home_dir().as_ref() == Some(*place);
            let name = if home { Some("~".into()) } else { place.file_name().map(|it| it.to_string_lossy()) };
            prompt.zip(name).is_some_and(|(it, name)| it.text.contains(&*name))
        };
        let fits: Vec<_> =
            if places.len() == 1 { places.iter().collect() } else { places.iter().filter(named).collect() };
        if let [place] = fits[..] {
            kept.folder = Some(place.display().to_string());
            let _ = put(&file, &kept);
        }
    }
}

fn put(file: &Path, kept: &Kept) -> Option<()> {
    fs::create_dir_all(file.parent()?).ok()?;
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec(kept).ok()?).ok()?;
    fs::rename(&new, file).ok()
}

struct Viewer {
    line: Window,
    /// Nothing: a guest, for whom it does not become another size.
    size: Option<Size>,
    seen: Seen,
    /// The last frame it said it has.
    has: u64,
    /// When a person was last in it, by the count of `Terminal::uses`.
    used: u64,
    /// The person is in it now.
    front: bool,
}

/// A shell that runs.
struct Live {
    hold: pty::Hold,
    input: Sender<Vec<u8>>,
    /// How many bytes the program has not taken yet.
    waits: Arc<AtomicUsize>,
    /// Buffers go back to the one who reads. Without one it waits, and so does the program.
    empty: Sender<Vec<u8>>,
    /// How many bytes of each pen it got.
    pens: HashMap<Uuid, u64>,
    /// It has ended, with this number, and its last words have until then.
    ended: Option<(Option<i32>, Instant)>,
    _alive: Option<watch::Receiver<()>>,
    /// What a command of Nova has outside of the terminal. Of a shell in which the person types that is theirs.
    #[cfg(windows)]
    beside: Option<Arc<nova_agents::runs::Beside>>,
}

impl Live {
    /// Lets go of the terminal. Nothing of a command of Nova stays behind.
    fn lets_go(self) {
        #[cfg(windows)]
        if let Self { hold, beside: Some(beside), .. } = self {
            drop(hold);
            beside.end();
        }
    }

    fn give(&self, bytes: Vec<u8>) {
        self.waits.fetch_add(bytes.len(), Relaxed);
        let _ = self.input.send(bytes);
    }
}

struct SignMark(PathBuf);

impl Drop for SignMark {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.0);
    }
}

/// A command of Nova: `Get::Runs`.
struct Runs {
    id: Uuid,
    command: String,
    /// Exact line typed into the shell, which may include an exit-status marker for sign-in commands.
    sent: String,
    /// File created only if a wrapped sign-in command exited 0. `None` when the shell was not wrapped.
    mark: Option<SignMark>,
    /// Who asked, and hears how it goes.
    to: Window,
    /// Since when it waits, or since when it is typed.
    since: Instant,
    typed: bool,
    /// What had the keyboard then: a shell can have started another one. And what stood before the command.
    front: Option<String>,
    prompt: String,
    /// Something was seen to run since.
    ran: bool,
    /// Where the cursor stands, and since when, with nothing running or with something.
    stands: Option<((u64, String, bool), Instant)>,
    /// Since when nothing runs.
    rests: Option<Instant>,
    is: Does,
    /// What the person typed before it was its turn.
    held: Vec<u8>,
}

/// Wraps a sign-in command typed into an interactive shell so `mark` is created if and only if the command exits 0.
fn wrap_sign_in(shell: &Path, command: &str, mark: &Path) -> Option<String> {
    let stem = shell.file_stem()?.to_str()?.to_ascii_lowercase();
    let path = mark.to_string_lossy();
    match stem.as_str() {
        "sh" | "bash" | "zsh" | "dash" | "ksh" => {
            let escaped = path.replace('\'', "'\\''");
            Some(format!("{{ {command}; }} && : > '{escaped}'"))
        }
        "fish" => {
            let escaped = path.replace('\'', "'\\''");
            Some(format!("begin; {command}; end; and command touch '{escaped}'"))
        }
        "csh" | "tcsh" => {
            let escaped = path.replace('\'', "'\\''");
            Some(format!("({command}) && touch '{escaped}'"))
        }
        "nu" => {
            let escaped = path.replace('\'', "''");
            Some(format!("do {{ {command} }}; if $env.LAST_EXIT_CODE == 0 {{ '' | save -f '{escaped}' }}"))
        }
        "elvish" => {
            let escaped = path.replace('\'', "''");
            Some(format!("try {{ {command}; echo '' > '{escaped}' }} catch {{ }}"))
        }
        "cmd" => Some(format!("({command}) && type nul>\"{path}\"")),
        "powershell" | "pwsh" => {
            let escaped = path.replace('\'', "''");
            Some(format!(
                "$global:LASTEXITCODE=0; {command}; if ($? -and $LASTEXITCODE -eq 0) {{ $null > '{escaped}' }}"
            ))
        }
        _ => None,
    }
}

/// When it is looked again where the shell is and what runs in it.
struct Looks {
    at: Option<Instant>,
    /// When something was last written there.
    heard: Instant,
}

impl Looks {
    /// Something was written: soon, also when the next look was still far away.
    fn wakes(&mut self, now: Instant) {
        self.heard = now;
        let soon = now + LOOKS;
        self.at = Some(self.at.map_or(soon, |at| at.min(soon)));
    }

    /// A command of Nova goes on. One that waits for the browser can stand for hours, and its end writes a prompt.
    fn goes_on(&mut self, now: Instant) {
        let gap = match now.saturating_duration_since(self.heard) {
            // As long as it takes to know that nothing runs any more.
            quiet if quiet <= UNSEEN + 2 * LOOKS => LOOKS,
            quiet if quiet < Duration::from_secs(60) => Duration::from_secs(1),
            _ => Duration::from_secs(5),
        };
        self.at.get_or_insert(now + gap);
    }
}

struct Terminal {
    /// It must not live on because of a shell.
    host: Weak<Host>,
    file: PathBuf,
    thing: ThingId,
    orders: Sender<Order>,
    screen: Screen,
    live: Option<Live>,
    viewers: HashMap<u64, Viewer>,
    uses: u64,
    /// Something may be new for a window.
    stale: bool,
    framed: Instant,
    looks: Looks,
    /// The screen is not in its file.
    unsaved: Option<Instant>,
    saved: Instant,
    program: Option<String>,
    /// Where the project is.
    project: PathBuf,
    /// Where the shell was last, or else there.
    home: Option<PathBuf>,
    /// That its program ends is what Nova wanted.
    stops: bool,
    /// It was started again before that program was quite gone.
    then: bool,
    /// The command of Nova that goes on, and those that come after it.
    runs: Option<Runs>,
    after: VecDeque<Runs>,
    /// The last one that was typed.
    ran: Option<Uuid>,
    /// The person has typed a command here.
    theirs: bool,
    /// Somebody signs in here, and programs show a key as it is typed. So this is neither written down nor for agents.
    signs: bool,
}

fn era() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64)
}

impl Terminal {
    /// Nothing when there is no such thing. One that was here before comes back as it was, without its shell.
    fn new(host: &Arc<Host>, thing: ThingId, orders: Sender<Order>) -> Option<Self> {
        let there = host.write(Keep::Soon, |w| {
            let Some(it) = w.thing(thing)? else { return Ok(None) };
            let folder = w.workspace(it.workspace)?.and_then(|space| space.folder);
            Ok(match it.kind {
                // What an agent begins it also follows.
                Kind::Terminal { shell } => {
                    let signs = it.from.is_none() && shell.as_deref().is_some_and(signs_in);
                    Some((shell, folder, signs))
                }
                _ => None,
            })
        });
        let Some((program, project, signs)) = there.ok().flatten() else {
            crate::lock(&host.terminals.all).remove(&thing);
            return None;
        };
        let mut home = project.as_ref().map(PathBuf::from);
        let project = home.clone().unwrap_or_default();
        let now = Instant::now();
        let mut screen = Screen::new(Size { cols: 80, rows: 24 }, RunId::new(), era());
        let kept = fs::read(host.file(thing)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok());
        let ran = kept.as_ref().and_then(|it| it.ran);
        if let Some(kept) = kept {
            screen.resize(kept.size);
            let there = kept.folder.as_ref().and_then(|it| files::within(&project, it));
            home = there.filter(|it| it.is_dir()).or(home);
            screen.restore(kept.rows, kept.title, kept.folder);
            // Nothing was lost of a shell that waited for the next command: a new one goes on under its words.
            if kept.ended.is_none() && !kept.busy && pty::Shell::is_plain(program.as_deref()) {
                screen.again(RunId::new());
            } else {
                screen.ended = Some(kept.ended.unwrap_or_else(|| CUT_OFF.into()));
            }
            screen.rests();
        }
        Some(Self {
            host: Arc::downgrade(host),
            file: host.file(thing),
            thing,
            orders,
            screen,
            live: None,
            viewers: HashMap::new(),
            uses: 0,
            stale: true,
            framed: now,
            looks: Looks { at: None, heard: now },
            unsaved: None,
            saved: now,
            program,
            project,
            home,
            stops: false,
            then: false,
            runs: None,
            after: VecDeque::new(),
            ran,
            theirs: false,
            signs,
        })
    }

    fn run(mut self, inbox: &Receiver<Order>) {
        let mut heard = Instant::now();
        loop {
            let calm = self.screen.is_loose().then(|| heard + CALM);
            let next = match self.next().into_iter().chain(calm).min() {
                Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(Order::Leave { deleted }) => return self.leave(inbox, deleted),
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(order) => {
                    self.take(order);
                    heard = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) if calm.is_some_and(|at| at <= Instant::now()) => self.screen.presses(),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // What is there already goes into the same frame, but a frame does not wait for a flood to end.
            let began = Instant::now();
            while began.elapsed() < FRAME / 2
                && let Ok(order) = inbox.try_recv()
            {
                if let Order::Leave { deleted } = order {
                    return self.leave(inbox, deleted);
                }
                self.take(order);
            }
            self.due();
        }
    }

    /// When there is something to do without anybody asking.
    fn next(&self) -> Option<Instant> {
        let frame = (self.stale && self.viewers.values().any(Viewer::ready)).then(|| self.framed + FRAME);
        let save = self.unsaved.map(|since| (since + SOON).max(self.saved + SELDOM));
        let last = self.live.as_ref().and_then(|live| live.ended).map(|(_, until)| until);
        [frame, save, last, self.looks.at, self.screen.sync_until()].into_iter().flatten().min()
    }

    fn due(&mut self) {
        let now = Instant::now();
        if self.screen.sync_until().is_some_and(|at| at <= now) {
            self.screen.sync_over();
            self.changed();
        }
        if self.live.as_ref().and_then(|live| live.ended).is_some_and(|(_, until)| until <= now) {
            self.over();
        }
        if self.looks.at.is_some_and(|at| at <= now) {
            self.looks.at = None;
            let live = self.live.as_ref().filter(|it| it.ended.is_none());
            let folder = live.and_then(|it| it.hold.folder()).map(|it| it.display().to_string());
            self.stale |= self.screen.stands(folder, live.and_then(|it| it.hold.runs()));
            self.follows();
        }
        if self.stale && self.framed + FRAME <= now {
            self.frames();
        }
        if self.unsaved.is_some_and(|since| (since + SOON).max(self.saved + SELDOM) <= now) {
            self.save();
        }
    }

    fn changed(&mut self) {
        self.stale = true;
        self.looks.wakes(Instant::now());
        self.unsaved.get_or_insert_with(Instant::now);
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Pending(order, _work) => self.take(*order),
            Order::Up(window, line, up) => self.hear(window, line, up),
            Order::Look(window, line) => {
                self.viewers
                    .insert(window, Viewer { line, size: None, seen: Seen::default(), has: 0, used: 0, front: false });
                self.begin();
                self.stale = true;
            }
            Order::Runs(line, id, command) => self.asked(line, id, command),
            Order::Holds(give) => {
                // Nobody waits for it any more, or it hears it.
                let _ = give.send(self.screen.holds());
            }
            Order::Left(window) => {
                if self.viewers.remove(&window).is_some() {
                    self.fit();
                }
            }
            Order::Output(mut bytes) => {
                self.screen.take(&bytes);
                self.answer();
                self.copies();
                self.changed();
                self.types();
                if let Some(host) = self.host.upgrade() {
                    host.terminal_shows(self.thing);
                }
                bytes.clear();
                if let Some(live) = &self.live {
                    let _ = live.empty.send(bytes);
                }
            }
            Order::Silent(run) if run == self.screen.run => {
                if let Some(Live { ended: Some((_, until)), .. }) = &mut self.live {
                    *until = Instant::now();
                }
            }
            Order::Ended(run, code) if run == self.screen.run => {
                if let Some(live) = &mut self.live {
                    live.ended = Some((code, Instant::now() + LAST));
                }
            }
            // One to type in stays; only what it runs ends.
            Order::Stops => self.stops = !self.plain(),
            Order::Starts(folder, words) => {
                self.home = folder.filter(|it| it.is_dir()).or(self.home.take());
                if self.live.as_ref().is_some_and(|it| it.ended.is_some()) {
                    self.over();
                }
                if self.live.is_some() && self.stops {
                    self.then = true;
                    return;
                }
                if self.screen.ended.is_some() {
                    self.again()
                } else {
                    self.begin()
                }
                if let Some(live) = self.live.as_ref().filter(|_| self.plain()) {
                    live.give(format!("{words}\r").into_bytes());
                }
            }
            Order::Read(give) => {
                self.begin();
                let [old, screen] = self.screen.keep();
                let rows = old.iter().chain(&screen);
                let skip = (old.len() + screen.len()).saturating_sub(READ);
                let text = (!self.signs).then(|| nova_terminal::words(rows.skip(skip), 0, u16::MAX));
                let _ = give.send(Words { text, ended: self.screen.ended.clone() });
            }
            Order::Silent(_) | Order::Ended(..) | Order::Leave { .. } => {}
        }
    }

    fn hear(&mut self, window: u64, line: Window, up: TerminalUp) {
        match up {
            TerminalUp::Open { size, front, pen } => {
                self.uses += 1;
                let used = if front { self.uses } else { 0 };
                let has = self.live.as_ref().zip(pen).and_then(|(live, pen)| live.pens.get(&pen));
                if let Some(&at) = has {
                    self.say(&line, TerminalDown::Typed { run: self.screen.run, at });
                }
                let viewer = Viewer { line, size: Some(sane(size)), seen: Seen::default(), has: 0, used, front };
                self.viewers.insert(window, viewer);
                self.fit();
                self.begin();
                self.stale = true;
            }
            TerminalUp::Close => self.take(Order::Left(window)),
            TerminalUp::Size { size, front } => {
                self.uses += 1;
                if let Some(viewer) = self.viewers.get_mut(&window) {
                    viewer.size = Some(sane(size));
                    viewer.used = if front { self.uses } else { viewer.used };
                    viewer.front = front;
                    self.fit();
                }
            }
            TerminalUp::Type { pen, run, at, bytes } => self.typed(window, &line, pen, run, at, bytes),
            TerminalUp::Seen { n } => {
                if let Some(viewer) = self.viewers.get_mut(&window) {
                    viewer.has = viewer.has.max(n).min(viewer.seen.n);
                }
            }
            TerminalUp::Again { after } => {
                if self.live.is_none() && self.screen.run == after && self.screen.ended.is_some() {
                    self.again();
                }
            }
            TerminalUp::Past { from, count } => {
                let rows = self.screen.past(from, count.min(1000) as usize);
                self.say(&line, TerminalDown::Past { asked: from, era: self.screen.era(), rows });
            }
            TerminalUp::Find { text, count } => {
                let (places, more) = self.screen.find(&text, count.min(10_000) as usize);
                self.say(&line, TerminalDown::Found { text, era: self.screen.era(), places, more });
            }
            TerminalUp::Words { era, from, to } => {
                if era == self.screen.era() {
                    self.say(&line, TerminalDown::Copy { text: self.screen.words(from, to) });
                }
            }
        }
    }

    fn say(&self, to: &Window, down: TerminalDown) {
        say_ahead(to, &Down::Terminal { thing: self.thing, down });
    }

    /// Each byte once and in order, however often and from wherever it comes.
    fn typed(&mut self, window: u64, line: &Window, pen: Uuid, run: RunId, at: u64, bytes: Vec<u8>) {
        // The size of this window first: a command begins with it, and a shell draws its line anew when it changes.
        // Of one that only says whether it has the keyboard nobody uses it.
        self.uses += 1;
        let used = !KEYBOARD.contains(&&*bytes);
        if let Some(viewer) = self.viewers.get_mut(&window).filter(|_| used) {
            viewer.used = self.uses;
            self.fit();
        }
        let mut has = at + bytes.len() as u64;
        if let Some(live) = self.live.as_mut().filter(|_| run == self.screen.run) {
            let had = live.pens.entry(pen).or_default();
            if at > *had {
                // Something before it got lost with a connection. The window says all of it again.
                return;
            }
            let new = bytes.get((*had - at) as usize..).unwrap_or_default();
            *had = has.max(*had);
            has = *had;
            if !new.is_empty() {
                let new = new.to_vec();
                self.given(new);
            }
        }
        self.say(line, TerminalDown::Typed { run, at: has });
    }

    /// What a person typed goes to the shell. While a command of Nova waits for the prompt it goes behind that, so that neither
    /// gets into the other's line.
    fn given(&mut self, bytes: Vec<u8>) {
        let words = !REPORTS.iter().any(|it| bytes.starts_with(it));
        match &mut self.runs {
            Some(it) if !it.typed && words && it.is == Does::Goes && !bytes.contains(&3) => {
                return it.held.extend(bytes);
            }
            // They use what their profile started.
            Some(it) if !it.typed && words && it.is == Does::Asks && !wants(&self.screen.stands_at().1) => {
                self.gives_up()
            }
            Some(it) if it.is != Does::Over => {}
            _ => self.theirs |= words,
        }
        if let Some(live) = &self.live {
            live.give(bytes);
        }
    }

    /// Nova wants a command to run here.
    fn asked(&mut self, to: Window, id: Uuid, command: String) {
        let mut there = self.after.iter_mut().chain(self.runs.iter_mut());
        let is = there.find(|it| it.id == id).map(|it| {
            it.to = to.clone();
            it.is
        });
        if let Some(is) = is {
            return self.says_how(id, is);
        }
        if self.ran == Some(id) {
            let said = self.said(&command, true);
            return self.tells(&to, id, Does::Over, said);
        }
        self.begin();
        if self.theirs || self.live.as_ref().is_none_or(|it| it.ended.is_some()) {
            return self.tells(&to, id, Does::Theirs, vec![]);
        }
        self.tells(&to, id, Does::Goes, vec![]);
        self.signs |= signs_in(&command);
        let it = Runs {
            id,
            sent: command.clone(),
            command,
            mark: None,
            to,
            since: Instant::now(),
            typed: false,
            front: None,
            prompt: String::new(),
            ran: false,
            stands: None,
            rests: None,
            is: Does::Goes,
            held: vec![],
        };
        match &self.runs {
            Some(was) if was.is != Does::Over => self.after.push_back(it),
            _ => self.runs = Some(it),
        }
        self.looks.wakes(Instant::now());
        self.types();
    }

    /// What has the keyboard when that is not the shell. Without a name where the system does not say it.
    fn front(&self) -> Option<String> {
        let hold = &self.live.as_ref().filter(|it| it.ended.is_none())?.hold;
        hold.busy().then(|| hold.runs().unwrap_or_default())
    }

    /// Whoever waits behind the one before hears that it is not for here.
    fn lets_go(&mut self) {
        for it in std::mem::take(&mut self.after) {
            self.tells(&it.to, it.id, Does::Theirs, vec![]);
        }
    }

    /// The person was quicker, so the command that waits is not for here.
    fn gives_up(&mut self) {
        let Some(it) = self.runs.take() else { return };
        self.theirs = true;
        self.tells(&it.to, it.id, Does::Theirs, vec![]);
        self.lets_go();
        if let Some(live) = self.live.as_ref().filter(|_| !it.held.is_empty()) {
            live.give(it.held);
        }
    }

    /// Types the command that waits, once the shell stands at its prompt.
    fn types(&mut self) {
        let Some(it) = self.runs.as_ref().filter(|it| !it.typed && it.is != Does::Over) else { return };
        let (mut front, (_, row, col), long) = (self.front(), self.screen.stands_at(), it.since.elapsed() >= SILENT);
        // Windows does not say what has the keyboard. After so long at a prompt it is the shell, whatever the person's profile
        // left running.
        if long && col > 0 && !row.ends_with(QUESTION) && !wants(&row) && front.as_deref() == Some("") {
            self.live.iter().for_each(|it| it.hold.rests());
            front = self.front();
        }
        let shell = match &front {
            None => true,
            // The person's profile started another shell.
            Some(name) => long && pty::Shell::is_plain(Some(name)) && !name.is_empty(),
        };
        if wants(&row) {
            return self.is(Does::Asks);
        }
        // A prompt of another kind can leave the cursor at the edge, or end as a question does.
        if !shell || !(long || col > 0 && !row.ends_with(QUESTION)) {
            return match long {
                true if !it.held.is_empty() => self.gives_up(),
                true => self.is(Does::Asks),
                false => self.is(Does::Goes),
            };
        }
        if self.host.upgrade().is_some_and(|host| host.signs_out_at_work(&it.command)) {
            return self.refuses(nova_model::KEEPS_ACCOUNT);
        }
        // First into the file: an engine that ends now must not type it once more.
        let sign_in = self.host.upgrade().is_some_and(|host| host.is_sign_in(&it.command));
        let live_shell = self.live.as_ref().and_then(|live| live.hold.shell_name());
        let shell_program = front
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(PathBuf::from)
            .or_else(|| live_shell.map(PathBuf::from))
            .unwrap_or_else(|| pty::Shell::of(self.program.as_deref(), None).program);
        self.ran = Some(it.id);
        self.save();
        let (Some(it), Some(live)) = (&mut self.runs, &self.live) else { return };
        if sign_in {
            let mark = std::env::temp_dir().join(format!("nova-in-{}", it.id.simple()));
            _ = std::fs::remove_file(&mark);
            if let Some(wrapped) = wrap_sign_in(&shell_program, &it.command, &mark) {
                it.sent = wrapped;
                it.mark = Some(SignMark(mark));
            }
        }
        (it.typed, it.since, it.front, it.prompt) = (true, Instant::now(), front, row);
        self.looks.wakes(it.since);
        live.give([it.sent.as_bytes(), b"\r", &std::mem::take(&mut it.held)].concat());
        self.is(Does::Goes);
    }

    /// What waits is not typed. Whoever asked hears why in the place of its last lines.
    fn refuses(&mut self, why: &str) {
        let Some(mut it) = self.runs.take() else { return };
        if let Some(live) = self.live.as_ref().filter(|_| !it.held.is_empty()) {
            live.give(std::mem::take(&mut it.held));
        }
        self.tells(&it.to, it.id, Does::Over, vec![why.into()]);
        self.next_one();
    }

    /// Whether the command that Nova typed asks something, or is over. Looks again until it is.
    fn follows(&mut self) {
        self.types();
        let (front, (n, row, col)) = (self.front(), self.screen.stands_at());
        let Some(it) = self.runs.as_mut().filter(|it| it.is != Does::Over) else { return };
        let now = Instant::now();
        self.looks.goes_on(now);
        if !it.typed {
            return;
        }
        let busy = front != it.front;
        it.ran |= busy;
        it.rests = if busy { None } else { it.rests.or(Some(now)) };
        let at = (n, row, busy);
        let since = it.stands.take().filter(|was| was.0 == at).map_or(now, |was| was.1);
        let (stands, row) = (now - since, at.1.clone());
        it.stands = Some((at, since));
        let prompt = row == it.prompt;
        // The shell itself can ask something for the command.
        let asks = col > 0
            && !prompt
            && if busy { row.ends_with(QUESTION) || row.ends_with('>') } else { !it.ran && row.ends_with(QUESTION) };
        // Its own letters stand there until Enter has come through.
        let end = it.sent.trim_end();
        let own = !it.ran && !row.is_empty() && (row.ends_with(end) || end.ends_with(&row));
        let over = !busy
            && if it.ran {
                col > 0 && stands >= STANDS || it.rests.is_some_and(|at| now - at >= UNSEEN)
            } else {
                col > 0 && !asks && !own && stands >= if prompt { STANDS } else { UNSEEN }
            };
        match (over, asks && stands >= LOOKS) {
            (true, _) => self.is_over(),
            (_, true) => self.is(Does::Asks),
            _ => self.is(Does::Goes),
        }
    }

    fn is_over(&mut self) {
        self.is(Does::Over);
        self.next_one();
    }

    fn next_one(&mut self) {
        if let Some(mut next) = self.after.pop_front() {
            next.since = Instant::now();
            self.runs = Some(next);
            self.types();
        }
    }

    /// Tells who asked, when it is something else than before.
    fn is(&mut self, is: Does) {
        if let Some(it) = self.runs.as_mut().filter(|it| it.is != is) {
            it.is = is;
            let id = it.id;
            // Before anybody hears of it and asks who is in.
            if is == Does::Over
                && it.typed
                && let Some(host) = self.host.upgrade()
            {
                let ok = it.mark.take().map_or(true, |mark| mark.0.exists());
                host.signed_out(&it.command);
                host.signed_in(&it.command, ok);
            }
            self.says_how(id, is);
        }
    }

    fn tells(&self, to: &Window, id: Uuid, is: Does, said: Vec<String>) {
        say(to, &Down::Does { thing: self.thing, id, is, said });
    }

    fn says_how(&self, id: Uuid, is: Does) {
        let Some(it) = self.runs.iter().chain(&self.after).find(|it| it.id == id) else { return };
        let said = if is == Does::Goes { vec![] } else { self.said(&it.sent, is == Does::Over) };
        self.tells(&it.to, id, is, said);
    }

    /// The last lines behind this command, and without the prompt when it is `over`.
    fn said(&self, command: &str, over: bool) -> Vec<String> {
        let (cols, [old, screen]) = (usize::from(self.screen.size().cols), self.screen.keep());
        let (mut lines, mut goes_on) = (Vec::<String>::new(), false);
        let skip = (old.len() + screen.len()).saturating_sub(READ);
        for row in old.iter().chain(&screen).skip(skip) {
            match lines.last_mut().filter(|_| goes_on) {
                Some(line) => line.push_str(&row.text),
                None => lines.push(row.text.to_string()),
            }
            // The command itself can end at the edge. What comes then is what it said.
            let typed = lines.last().is_some_and(|it| it.trim_end().ends_with(command.trim()));
            goes_on = !typed && (row.wraps || row.text.chars().count() >= cols);
        }
        if over && self.screen.ended.is_none() && self.screen.stands_at().2 > 0 {
            lines.pop();
        }
        let from = lines.iter().rposition(|it| it.contains(command.trim())).map_or(0, |at| at + 1);
        // A prompt of several lines, as Git's on Windows, begins with an empty one. What stood over the command stands again.
        if over
            && let Some(above @ [empty, _]) = from.checked_sub(3).map(|at| &lines[at..from - 1])
            && empty.trim().is_empty()
            && lines[from..].ends_with(above)
        {
            lines.truncate(lines.len() - 2);
        }
        lines.drain(from..).map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect()
    }

    /// Everybody gets the size of the window that a person used last.
    fn fit(&mut self) {
        let owners = self.viewers.values().filter(|v| v.size.is_some());
        let Some(size) = owners.max_by_key(|v| v.used).and_then(|v| v.size) else { return };
        if size != self.screen.size() {
            match &self.live {
                Some(live) if pty::REDRAWS => {
                    self.screen.resize_redrawn(size);
                    live.hold.resize(size);
                }
                Some(live) => {
                    self.screen.resize(size);
                    live.hold.resize(size);
                }
                None => self.screen.resize(size),
            }
            self.changed();
        }
    }

    /// One to type in, and not one command.
    fn plain(&self) -> bool {
        pty::Shell::is_plain(self.program.as_deref())
    }

    fn again(&mut self) {
        let run = RunId::new();
        self.screen.again(run);
        self.start(run);
        self.changed();
    }

    /// Starts a shell when it never had one.
    fn begin(&mut self) {
        if self.live.is_none() && self.screen.ended.is_none() {
            self.start(self.screen.run);
        }
    }

    fn start(&mut self, run: RunId) {
        let mut shell = pty::Shell::of(self.program.as_deref(), self.home.clone());
        if cfg!(windows) {
            shell.word = Some((nova_agents::runs::SESSION, self.thing.to_string()));
        }
        match self.spawn(&shell, run) {
            Ok(live) => {
                (self.stops, self.theirs) = (false, false);
                if let Some(host) = self.host.upgrade() {
                    let program = live.hold.program();
                    // Without its birth nothing of it can be told from what has its number later.
                    let program = (program, nova_agents::runs::born(program).unwrap_or(0));
                    let it = Shell { thing: self.thing, program, plain: self.plain() };
                    crate::lock(&host.terminals.running).insert(self.thing, (it, live.waits.clone()));
                    host.look_at_jobs();
                }
                self.live = Some(live);
                self.save();
            }
            Err(why) => {
                self.screen.ended = Some(format!("{} could not start: {why}", shell.program.display()));
                self.tell(Mark::Stopped, "Could not start", Some("could not start"));
            }
        }
    }

    fn spawn(&self, shell: &pty::Shell, run: RunId) -> std::io::Result<Live> {
        let pty::Pty { mut output, mut input, hold, wait } = pty::start(shell, self.screen.size())?;
        let small = |name: &str| thread::Builder::new().name(name.into()).stack_size(256 << 10);
        let (empty, empties) = channel::<Vec<u8>>();
        (0..PIECES).for_each(|_| _ = empty.send(Vec::new()));
        let orders = self.orders.clone();
        small("terminal output").spawn(move || {
            for mut piece in empties {
                piece.resize(PIECE, 0);
                match output.read(&mut piece) {
                    Err(why) if why.kind() == std::io::ErrorKind::Interrupted => piece.clear(),
                    Ok(0) | Err(_) => break,
                    Ok(size) => piece.truncate(size),
                }
                if orders.send(Order::Output(piece)).is_err() {
                    break;
                }
            }
            let _ = orders.send(Order::Silent(run));
        })?;
        let (keys, typed) = channel::<Vec<u8>>();
        let waits = Arc::new(AtomicUsize::new(0));
        let given = waits.clone();
        small("terminal input").spawn(move || {
            for bytes in typed {
                if input.write_all(&bytes).is_err() {
                    break;
                }
                given.fetch_sub(bytes.len(), Relaxed);
            }
        })?;
        let orders = self.orders.clone();
        small("terminal program").spawn(move || {
            let code = wait.done();
            let _ = orders.send(Order::Ended(run, code));
        })?;
        let alive = self.host.upgrade().map(|host| host.terminals.alive.subscribe());
        #[cfg(windows)]
        let joins = hold.joins.clone();
        #[cfg(windows)]
        let beside = joins.map(|joins| nova_agents::runs::Beside::of(self.thing.0, hold.program(), joins));
        Ok(Live {
            hold,
            input: keys,
            waits,
            empty,
            pens: HashMap::new(),
            ended: None,
            _alive: alive,
            #[cfg(windows)]
            beside,
        })
    }

    /// The shell has ended and said its last.
    fn over(&mut self) {
        let Some(mut live) = self.live.take_if(|live| live.ended.is_some()) else { return };
        let (code, _alive) = (live.ended.and_then(|it| it.0), live._alive.take());
        live.lets_go();
        self.runs_no_more();
        // The button "Sign in" on a card opens one that is nothing but the sign-in. Before anybody hears that it is over.
        if let Some((host, program)) = self.host.upgrade().zip(self.program.as_deref()) {
            host.signed_in(program, code == Some(0) && !self.stops);
        }
        let asked = std::mem::take(&mut self.stops);
        let words = match code {
            _ if asked => "Nova stopped it.".into(),
            Some(0) => "The shell has ended.".into(),
            Some(code) => format!("The shell has ended with {code}."),
            None => "The shell was ended from outside.".into(),
        };
        let result = match code {
            _ if asked => None,
            Some(code) => Some(format!("ended with exit code {code}")),
            None => Some("ended without an exit code".into()),
        };
        self.tell(if asked || code == Some(0) { Mark::Seen } else { Mark::Stopped }, &words, result.as_deref());
        self.screen.ended = Some(words);
        self.is(Does::Over);
        self.lets_go();
        self.changed();
        self.save();
        if std::mem::take(&mut self.then) {
            self.again();
        }
    }

    fn runs_no_more(&self) {
        if let Some(host) = self.host.upgrade() {
            crate::lock(&host.terminals.running).remove(&self.thing);
        }
    }

    /// For the list.
    fn tell(&self, mark: Mark, line: &str, result: Option<&str>) {
        let Some(host) = self.host.upgrade() else { return };
        let _ = host.change(|w| {
            let now = w.now;
            w.change_thing(self.thing, |it| (it.mark, it.line, it.touched) = (mark, line.into(), now))?;
            Ok(((), report(w, self.thing, result)?.into_iter().collect()))
        });
    }

    /// What the program asked the terminal. One that asks and never reads the answers gets no more of them.
    fn answer(&mut self) {
        let answers = std::mem::take(&mut self.screen.answers);
        if let Some(live) = self.live.as_ref().filter(|_| !answers.is_empty())
            && live.waits.load(Relaxed) < ANSWERS
        {
            live.give(answers.into_bytes());
        }
    }

    /// What the program wants in the clipboard goes only to where the person is in it now. Nobody hears later of what they
    /// did not see.
    fn copies(&mut self) {
        let Some(text) = self.screen.copy.take() else { return };
        if let Some(viewer) = self.viewers.values().filter(|v| v.front).max_by_key(|v| v.used) {
            self.say(&viewer.line, TerminalDown::Copy { text });
        }
    }

    fn frames(&mut self) {
        self.framed = Instant::now();
        self.stale = false;
        // A program that draws in one go is not shown halfway.
        if self.screen.sync_until().is_some() {
            self.stale = true;
            return;
        }
        for viewer in self.viewers.values_mut() {
            if !viewer.ready() {
                self.stale = true;
            } else if let Some(mut frame) = self.screen.frame(&mut viewer.seen) {
                if viewer.size.is_none() {
                    (frame.first, frame.folder, frame.runs) = (frame.top, None, None);
                }
                let down = TerminalDown::Frame(Box::new(frame));
                say_ahead(&viewer.line, &Down::Terminal { thing: self.thing, down });
            }
        }
    }

    fn save(&mut self) {
        (self.unsaved, self.saved) = (None, Instant::now());
        let live = self.live.as_ref().filter(|it| it.ended.is_none());
        // Every program can say where it is, also on another computer.
        let said = || files::within(&self.project, self.screen.folder()?);
        self.home = live.and_then(|it| it.hold.folder()).or_else(said).or(self.home.take());
        let kept = Kept {
            size: self.screen.size(),
            rows: if self.signs { Default::default() } else { self.screen.keep() },
            title: self.screen.title().into(),
            folder: self.home.as_ref().map(|it| it.display().to_string()),
            ended: self.screen.ended.clone(),
            // Only of a plain shell anybody asks later whether something ran in it.
            busy: self.plain() && live.is_some_and(|it| it.hold.busy()),
            ran: self.ran,
        };
        // On a full disk the shell goes on; only what it showed would be missing after an end of the host.
        let _ = put(&self.file, &kept);
        self.screen.rests();
    }

    fn leave(mut self, inbox: &Receiver<Order>, deleted: bool) {
        if deleted {
            let _ = fs::remove_file(&self.file);
        } else if self.unsaved.is_some() {
            self.save();
        }
        self.runs_no_more();
        let Some(live) = self.live.take() else { return };
        if live.ended.is_some() {
            return live.lets_go();
        }
        // Release the screen and its viewers before waiting for the program to exit.
        drop(self);
        live.hold.hang_up();
        let until = Instant::now() + LEAVE;
        loop {
            match inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Order::Ended(..)) | Err(RecvTimeoutError::Disconnected) => return live.lets_go(),
                Ok(Order::Output(bytes)) => _ = live.empty.send(bytes),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    live.hold.kill();
                    return live.lets_go();
                }
            }
        }
    }
}

/// Whether this command of Nova is a sign-in: those of all makers have this word.
fn signs_in(command: &str) -> bool {
    command.split_whitespace().any(|it| it == "login")
}

/// The person's profile asks something before there is a prompt.
fn wants(row: &str) -> bool {
    let low = row.to_lowercase();
    let asks = ["y/n", "yes/no", "password", "passphrase"].iter().any(|word| low.contains(word));
    row.ends_with('?') || row.ends_with(QUESTION) && (asks || low.starts_with("enter ") || low.starts_with("press "))
}

impl Viewer {
    fn ready(&self) -> bool {
        self.seen.n < self.has + AHEAD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sign-in that waits for the browser was looked at five times a second for hours.
    #[test]
    fn a_command_that_is_quiet_is_looked_at_seldom_and_at_once_when_it_speaks() {
        let began = Instant::now();
        let mut looks = Looks { at: None, heard: began };
        looks.wakes(began);
        let (mut all, mut last) = (vec![], began);
        while last < began + Duration::from_secs(600) {
            last = looks.at.take().unwrap();
            all.push(last - began);
            looks.goes_on(last);
        }
        let within = |from: u64, to: u64| {
            all.iter().filter(|it| (Duration::from_secs(from)..Duration::from_secs(to)).contains(*it)).count()
        };
        assert_eq!((within(0, 2), within(10, 60), within(120, 600)), (9, 50, 96), "of {}", all.len());
        assert!(all.len() < 200, "{} in ten minutes, and 3000 before", all.len());

        // The next one is seconds away, and its prompt comes back.
        let speaks = last + Duration::from_secs(1);
        assert!(looks.at.unwrap() > speaks + LOOKS);
        looks.wakes(speaks);
        assert_eq!(looks.at, Some(speaks + LOOKS));
        looks.wakes(speaks + LOOKS / 2);
        assert_eq!(looks.at, Some(speaks + LOOKS), "one that writes without a break does not put it off");
    }
}
