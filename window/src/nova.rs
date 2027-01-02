//! What the window knows and does: the desk, the way to each computer and to the disk. It draws nothing and knows no
//! view. What only one area cares about stays with that area: see `my`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use nova_desk::{Desk, Out, Over, Show, Strip, View, words};
use nova_model::terminal::TerminalUp;
use nova_model::{Act, Down, Ms, SiteMay, ThingId, Up};
use stencil_ui::{ClipboardData, Document, ScrollBlock};
use stencil_window::system::{OpenDialog, SaveDialog};
use stencil_window::{Host, Wake};

use crate::disk::{Disk, Lies};
use crate::engine::{Engine, Hears, Talk};
use crate::float::by::{self, By};
use crate::flow::Flow;
use crate::left::bring;
use crate::news::News;
use crate::own::Own;
use crate::{
    alerts, changes, control, devices, drafts, files, first, foot, helpers, pages, panes, plans, plugs, reach, rooms,
    setup, shown, talk, terminal, windows,
};

pub use nova_desk::HERE;
/// What a press beside a note does.
type Way = Rc<dyn Fn(&mut Nova)>;
/// How long a note stays, in seconds.
const READ: f64 = 7.0;
/// And what one can take back with one press.
const BACK: f64 = 10.0;

#[derive(Clone)]
pub struct Start {
    pub data: PathBuf,
    /// What starts an engine when none answers.
    pub program: Option<PathBuf>,
    /// That engine only pretends to have an agent.
    pub pretend: bool,
    /// For the small window over every program (`over`).
    pub small: bool,
    /// Which of the large windows, from 1 on.
    pub no: u32,
}

type Said = Box<dyn FnOnce(&mut Nova) + Send>;
type Later = Box<dyn FnOnce(&mut Document, &Nova)>;
type Asks = Box<dyn FnOnce(&mut Host)>;
/// What is done with the files or folders that were chosen.
pub type Chosen = Box<dyn FnOnce(&mut Nova, Vec<PathBuf>)>;

/// How other threads say something. It wakes the window.
#[derive(Clone)]
pub struct Post {
    way: Sender<Said>,
    wake: Arc<Mutex<Option<Wake>>>,
}

impl Post {
    pub fn send(&self, said: impl FnOnce(&mut Nova) + Send + 'static) {
        // A window that closes hears nothing more.
        let _ = self.way.send(Box::new(said));
        if let Some(wake) = &*self.wake.lock().unwrap_or_else(|e| e.into_inner()) {
            wake.wake();
        }
    }

    pub fn wakes(&self, wake: Wake) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }
}

pub struct Nova {
    /// Read it freely. To change it, use `act`.
    pub desk: Desk,
    /// There is no room for the list at the left: it comes over the window when it is asked for.
    pub narrow: bool,
    /// The window has the whole screen. That takes nothing away: only with one pane alone the tabs go too.
    pub screen: bool,
    /// How wide the window is, as large as everything is drawn.
    pub wide: f32,
    /// The line at the bottom has room for all of it.
    pub roomy: bool,
    /// It is high enough for a chart beside a list.
    pub tall: bool,
    /// How high the window is.
    pub high: f32,
    /// Nobody can see the window: it is small, or others lie over all of it.
    pub unseen: bool,
    /// Nobody touched it for long: `pace::rests`. The first move brings a picture.
    pub rests: bool,
    /// Nothing is drawn: the next picture is one that somebody can see. Behind others at rest it is drawn all the same.
    pub undrawn: bool,
    /// Some time ago there was a picture, and somebody looks whether another one came since: `Window::goes`.
    pub was_long: bool,
    /// This picture is the first one that somebody sees again.
    pub returns: bool,
    /// Seconds since the window opened, as the pictures count them.
    pub clock: f64,
    /// When the pointer last went down or up.
    pub pressed: f64,
    /// When it last went down.
    pub down: f64,
    /// When somebody last typed, wherever in the window.
    pub typed: f64,
    /// When somebody last pressed or typed here, by the time of day: `clock` stands while nobody sees the window.
    pub hand: Ms,
    /// The second of two quick presses is a 2. The first may have done what one wanted, and another button is there now.
    pub presses: u32,
    /// It was pressed where one of the same kind was pressed before, and the pointer lay still between the two.
    pub again: bool,
    /// What was pressed for what is done now.
    by: Option<By>,
    pub data: PathBuf,
    /// Its agent only pretends, and nothing it does reaches what is the person's.
    pub pretend: bool,
    /// Nova's talk alone, over every program: see `over`.
    pub small: bool,
    /// Which of the large windows.
    pub no: u32,
    /// The system's own name for it. None before it is there, and in a test.
    pub window: Option<isize>,
    news: News,
    own: Own,
    post: Post,
    said: Receiver<Said>,
    later: Vec<Later>,
    /// The same for an agent, which waits for it: also when nobody sees the window.
    does: Vec<Later>,
    /// The same before the next picture is made.
    first: Vec<Later>,
    asks: Vec<Asks>,
    dialogs: Vec<(OpenDialog, Chosen)>,
    saves: Vec<(SaveDialog, Chosen)>,
    note: Option<(String, f64)>,
    /// When what nobody looks at since the last change of tabs lets go of what can be had again. A picture is made for it.
    lets_go: Option<f64>,
    /// When all parts were asked last what there is to do, and what came of it.
    turned: Option<Turned>,
    /// Something happened since.
    stirred: bool,
    /// Over whose pane it stands. Without one, or when that is not in sight, over the pane in front.
    note_at: Option<ThingId>,
    /// What can be done about what the note says, and its word.
    way: Option<(&'static str, Way)>,
    warning: Option<(&'static str, bool)>,
    /// For the disk and the engines, in the order the desk said it.
    todo: VecDeque<Out>,
    /// What the desk said before the first turn, besides what went to the engine at once.
    early: Vec<Out>,
    /// The first of them is on its way to the disk, and nothing goes on before it is there. Hears when that is so.
    writing: Option<Receiver<bool>>,
    /// Folders of what a window that is gone left to this one. Each goes when all of it is on the disk here.
    left_here: Vec<PathBuf>,
    /// What says which tabs there are does not wait a second.
    at_once: bool,
    /// So many things are on their way into other windows.
    still: u32,
    /// It gave back what it was opened for. Nothing in it is the only one of its kind, so it closes without a word.
    pub gave_back: bool,
    confirms: Vec<Box<dyn FnOnce(&mut Self, bool)>>,
    /// Words that stream, on their way into their talk.
    pub flow: Flow,
    /// The threads in the last picture.
    reads: Vec<ThingId>,
    disk: Option<Disk>,
    talks: HashMap<String, Talk>,
    /// `Screen::one_by_one`.
    #[cfg(test)]
    pub one_by_one: Arc<std::sync::atomic::AtomicU64>,
    /// Pages that would have opened in the person's own browser.
    #[cfg(test)]
    pub went: Vec<String>,
    /// What was asked of an engine, in its order.
    #[cfg(test)]
    pub asked: Vec<Up>,
    /// In place of the line from the system when something cannot be kept.
    #[cfg(test)]
    pub told: Option<Box<dyn FnMut(&str)>>,
    /// All that was said in a note, in its order: the next can take its place before anybody looks.
    #[cfg(test)]
    pub notes: Vec<String>,
}

/// What time it is in a test that goes by the clock of its pictures.
#[cfg(test)]
thread_local!(pub static WALL: std::cell::Cell<Option<Ms>> = const { std::cell::Cell::new(None) });

pub fn now() -> Ms {
    #[cfg(test)]
    if let Some(it) = WALL.get() {
        return it;
    }
    #[cfg(feature = "harness")]
    if let Some(still) = crate::scene::still() {
        return still;
    }
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}

/// What the frame writes down of itself before a picture.
type Frame = ([bool; 8], [f32; 2]);

/// All parts were asked what there is to do: when, by the clock of the pictures, when somebody will have something next, and
/// what the frame was then.
struct Turned {
    at: f64,
    next: Option<f64>,
    frame: Frame,
    /// The same moment by the time of day, which can jump: a computer slept.
    day: Ms,
    /// Nobody had anything to do.
    calm: bool,
    /// Nor had anybody the time before, and nothing happened in between.
    sure: bool,
}

/// After so long, in seconds, all are asked again. So who changes something and says nothing of it is seen all the same.
const IDLE: f64 = 0.1;
/// The time of day went on by so much more or less than the pictures, in seconds: the computer slept, or its clock was set.
const JUMPS: f64 = 0.5;

/// Where the pieces of this window lie.
pub fn lies(data: &Path, small: bool, no: u32) -> Lies {
    let first = data.join("window");
    match no {
        _ if small => data.join("over").into(),
        ..=1 => first.into(),
        _ => Lies { own: data.join(format!("window-{no}")), shared: first },
    }
}

fn trouble(data: &Path, why: &std::io::Error) -> String {
    format!("Nova can't use the folder {}: {why}", data.display())
}

/// For `window/tests/starts.py`: when the first greeting of the engine here came, and the first words of a session.
#[cfg(feature = "measure")]
fn marks(road: &str, all: &[Down], [greeting, words]: [&'static str; 2]) {
    let says = |name, like: fn(&Down) -> bool| {
        if road == HERE && all.iter().any(like) {
            stencil_window::perf::launch_mark(name);
        }
    };
    says(greeting, |it| matches!(it, Down::Welcome { .. }));
    says(words, |it| matches!(it, Down::Items { .. }));
}

#[cfg(test)]
thread_local! {
    /// How often all parts were asked whether something is to be done.
    pub static TURNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Nova {
    pub fn open(start: Start) -> Result<Self, String> {
        let mut nova = Self::numbered(start.data, start.small, start.no)?;
        nova.pretend = start.pretend;
        if let Some(program) = &start.program {
            setup::change_engine(&nova, program.clone());
        }
        let engine = Engine::of(&nova.data, start.program, start.pretend).map_err(|why| trouble(&nova.data, &why))?;
        let name = if start.small { nova_model::SMALL } else { "window" };
        #[cfg(feature = "measure")]
        stencil_window::perf::launch_mark("called");
        nova.link(HERE, |hear| Talk::start_as(name, engine, hear));
        nova.asks_early();
        nova.focus_box();
        Ok(nova)
    }

    /// Asks for what is in sight while the window is still being made, so that the first picture has it. Everything else the desk
    /// says waits for the first turn, as ever.
    fn asks_early(&mut self) {
        let (asks, rest) = self.desk.take().into_iter().partition(|out| matches!(out, Out::Say { .. }));
        self.early = rest;
        self.todo.extend::<Vec<_>>(asks);
        self.work();
    }

    /// With what it kept, and no computer yet.
    pub fn alone(data: PathBuf, small: bool) -> Result<Self, String> {
        Self::numbered(data, small, 1)
    }

    fn numbered(data: PathBuf, small: bool, no: u32) -> Result<Self, String> {
        let lies = lies(&data, small, no);
        let kept = lies.read().map_err(|why| trouble(&data, &why))?;
        files::far::clear(&data, small, no);
        let mut own = Own::default();
        own.my::<pages::Web>().knows(&kept);
        own.my::<crate::talk::Watched>().knows(&kept);
        own.my::<plans::Dismissed>().knows(&kept);
        own.my::<bring::Offers>().knows(&kept);
        own.my::<crate::control::goes::Allowed>().knows(&kept);
        own.my::<crate::control::whole::Whole>().knows(&kept);
        own.my::<pages::crossing::Crossing>().knows(&kept);
        own.my::<files::kept::Kept>().knows(&kept);
        own.my::<crate::canvas::Proposals>().knows(&kept);
        own.my::<crate::canvas::replaced::Replaced>().knows(&kept);
        let blocks = crate::talk::chosen_blocks(&kept);
        let mut desk = Desk::open(kept, now(), uuid::Uuid::new_v4().into_bytes());
        desk.knows_blocks(blocks);
        desk.draws_cards();
        // Before anything is opened that asks for it: a limit says its hour in the first talk.
        desk.wall(crate::control::wall());
        if desk.tabs().is_empty() {
            // So that one can type at once.
            desk.new_tab(Strip::Agent);
        }
        let (way, said) = channel();
        let post = Post { way, wake: Arc::default() };
        let tells = post.clone();
        let mut nova = Self {
            desk,
            narrow: false,
            screen: false,
            wide: 0.0,
            roomy: true,
            tall: true,
            high: 0.0,
            unseen: false,
            rests: false,
            undrawn: false,
            was_long: false,
            returns: false,
            clock: 0.0,
            pressed: f64::NEG_INFINITY,
            typed: f64::NEG_INFINITY,
            hand: now(),
            down: f64::NEG_INFINITY,
            presses: 1,
            again: false,
            by: None,
            data,
            pretend: false,
            small,
            no,
            window: None,
            news: News::default(),
            own,
            post,
            said,
            later: vec![],
            does: vec![],
            first: vec![],
            asks: vec![],
            dialogs: vec![],
            saves: vec![],
            note: None,
            lets_go: None,
            turned: None,
            stirred: false,
            note_at: None,
            way: None,
            warning: None,
            todo: VecDeque::new(),
            early: vec![],
            writing: None,
            left_here: vec![],
            at_once: false,
            still: 0,
            gave_back: false,
            confirms: vec![],
            flow: Flow::default(),
            reads: vec![],
            disk: Some(Disk::start(lies, move |done| tells.send(move |nova| nova.kept(done, words::DISK_TYPED)))),
            talks: HashMap::new(),
            #[cfg(test)]
            one_by_one: Arc::new(crate::tests::pause().into()),
            #[cfg(test)]
            went: vec![],
            #[cfg(test)]
            asked: vec![],
            #[cfg(test)]
            told: None,
            #[cfg(test)]
            notes: vec![],
        };
        plugs::starts(&nova);
        pages::cuts_passwords(&mut nova);
        pages::extensions::tells_others(&mut nova);
        Ok(nova)
    }

    /// This is kept in that folder until it is on the disk here.
    pub fn takes_over(&mut self, folder: PathBuf, files: Vec<(String, Vec<u8>)>) {
        self.todo.extend(files.into_iter().map(|(name, bytes)| Out::Keep { name, bytes: Some(bytes), now: true }));
        self.left_here.push(folder);
    }

    /// Hears when the tabs and words that this window has now are on its disk, and `false` when that does not take them.
    /// Nobody waits for it: a disk can need a tenth of a second.
    pub fn once_on_disk(&mut self, then: impl FnOnce(&mut Self, bool) + 'static) {
        self.at_once = true;
        self.confirms.push(Box::new(then));
        self.stirs();
        self.turn();
        self.at_once = false;
    }

    fn confirm(&mut self, done: bool) {
        std::mem::take(&mut self.confirms).into_iter().for_each(|then| then(self, done));
    }

    /// Nothing of this window reaches its disk or an engine until `goes_on`: another one takes something over from it, and
    /// has to have it on its own disk first.
    pub fn stands_still(&mut self) {
        self.still += 1;
    }

    pub fn goes_on(&mut self) {
        self.still = self.still.saturating_sub(1);
    }

    /// Another window wrote this. What this one still had to write of it is older and must not come after.
    pub fn keeps_too(&mut self, name: String, bytes: Vec<u8>) {
        self.todo.push_back(Out::Keep { name, bytes: Some(bytes), now: false });
    }

    // What areas use.

    /// Something the person did, for the desk.
    pub fn act<T>(&mut self, does: impl FnOnce(&mut Desk) -> T) -> T {
        self.stirs();
        self.desk.time(now());
        let is = does(&mut self.desk);
        if let Some(it) = self.desk.take_going_on() {
            self.tells_going_on(it);
        }
        is
    }

    /// By itself, and not through `act`: that would be made anew for each of its own closures without an end.
    fn tells_going_on(&mut self, it: nova_desk::GoesOn) {
        self.tell_with(it.says(), words::STOP, move |n| {
            n.desk.time(now());
            n.desk.end_going_on(&it);
        });
    }

    /// What came by itself is in front now. It gets the keyboard with a press there and not before, for Enter is a yes in there.
    pub fn no_keys(&mut self) {
        self.later(|doc, _| doc.blur());
    }

    /// The same, and what is typed next goes into the box in front.
    pub fn act_then_type<T>(&mut self, does: impl FnOnce(&mut Desk) -> T) {
        self.act(does);
        self.focus_box();
    }

    /// What an area remembers for itself. Whoever draws from it is drawn again.
    pub fn my<T: Default + 'static>(&mut self) -> &mut T {
        self.stirs();
        self.news.add_own::<T>();
        self.own.my()
    }

    /// The same for what nobody draws.
    pub fn quiet<T: Default + 'static>(&mut self) -> &mut T {
        self.own.my()
    }

    pub fn see<T: Default + 'static>(&self) -> &T {
        self.own.see()
    }

    /// Something only the drawn window can do: the keyboard, a place to scroll to, a menu. It happens after the next
    /// drawing.
    pub fn later(&mut self, does: impl FnOnce(&mut Document, &Self) + 'static) {
        self.stirs();
        match self.by.clone() {
            None => self.later.push(Box::new(does)),
            by => self.later.push(Box::new(move |doc, nova| by::again(doc, by, |doc| does(doc, nova)))),
        }
    }

    /// What was pressed for this. Nothing when it came without a press.
    pub fn by(&self) -> Option<By> {
        self.by.clone()
    }

    /// What goes on later because of that press, when a file was chosen or somebody answered.
    pub fn as_pressed<T>(&mut self, by: Option<By>, does: impl FnOnce(&mut Self) -> T) -> T {
        let was = std::mem::replace(&mut self.by, by);
        let it = does(self);
        self.by = was;
        it
    }

    /// One pane has the whole window but for the tabs, and the list is away.
    pub fn large(&self) -> bool {
        self.desk.tab().is_some_and(|tab| tab.full.is_some())
    }

    /// The list is one column of letters. Where there is no list it is not that either.
    pub fn slim(&self) -> bool {
        self.desk.slim() && !self.narrow && !self.large()
    }

    /// How wide the list at the left stands.
    pub fn left_wide(&self) -> f32 {
        if self.slim() { panes::SLIM } else { self.list_wide() }
    }

    /// How wide it is while it is whole.
    pub fn list_wide(&self) -> f32 {
        panes::list(self.desk.left_wide().map_or(panes::LIST, f32::from), self.wide)
    }

    /// How many times as large as usual everything is drawn. What is measured is that large already, and what is written gets
    /// so: whoever writes what they measured divides by it.
    pub fn larger(&self) -> f32 {
        f32::from(self.desk.size()) / 100.0
    }

    /// Something only the system can do: a page in the browser, the size of the window.
    pub fn system(&mut self, does: impl FnOnce(&mut Host) + 'static) {
        self.asks.push(Box::new(does));
    }

    /// Words into the clipboard. Whoever says that they are copied may say so at once: when they do not arrive, `copies` says it.
    pub fn copy(&mut self, text: String) {
        self.later(move |doc, _| doc.copy(text));
    }

    /// The same for pictures, files and drawings, which the document cannot copy.
    pub fn copy_data(&mut self, data: ClipboardData) {
        #[cfg(windows)]
        let post = self.post();
        self.system(move |host| {
            #[cfg(windows)]
            crate::copies::watches(post);
            host.set_clipboard(&data);
        });
    }

    /// A page in the person's own browser. `failed` when there is none that opens.
    pub fn browse(&mut self, url: String, failed: impl FnOnce(&mut Self) + Send + 'static) {
        #[cfg(test)]
        {
            drop(failed);
            self.went.push(url);
        }
        // A window that only a program drives opens nothing in front of a person: it writes down where it would go.
        #[cfg(all(feature = "harness", not(test)))]
        if let Some(file) = std::env::var_os("NOVA_BROWSER") {
            let all = std::fs::read_to_string(&file).unwrap_or_default();
            let _ = std::fs::write(file, format!("{all}{url}\n"));
            return;
        }
        #[cfg(not(test))]
        {
            let post = self.post();
            self.system(move |host| {
                if host.open_url(&url).is_err() {
                    post.send(failed);
                }
            });
        }
    }

    /// Opens a file with what the person opens such files with, or shows it in its folder. A window that only a program
    /// drives does neither.
    pub fn file(&mut self, path: PathBuf, shows: bool) {
        // Windows finds a file only by the strokes it writes itself.
        let path: PathBuf = path.components().collect();
        #[cfg(test)]
        self.went.push(format!("{} {}", if shows { "show" } else { "open" }, path.display()));
        #[cfg(not(test))]
        if !self.pretend {
            let post = self.post();
            self.system(move |host| {
                if if shows { host.reveal_path(&path) } else { host.open_path(&path) }.is_err() {
                    post.send(|n: &mut Self| n.tell("No app on this computer opens this file."));
                }
            });
        }
    }

    /// The system's own window for files or folders. Closed without a choice nothing happens.
    pub fn choose(&mut self, dialog: OpenDialog, then: impl FnOnce(&mut Self, Vec<PathBuf>) + 'static) {
        // A window that only a program drives has nobody who could choose in the system's own: this file says it.
        #[cfg(feature = "harness")]
        if let Some(file) = std::env::var_os("NOVA_CHOSEN") {
            let all = std::fs::read_to_string(file).unwrap_or_default();
            return then(self, all.lines().map(PathBuf::from).collect());
        }
        let by = self.by();
        self.dialogs.push((dialog, Box::new(move |n, all| n.as_pressed(by, |n| then(n, all)))));
    }

    /// The same for a place to write to: it is given one, or nothing happens.
    pub fn saves(&mut self, dialog: SaveDialog, then: impl FnOnce(&mut Self, Vec<PathBuf>) + 'static) {
        #[cfg(feature = "harness")]
        if let Some(file) = std::env::var_os("NOVA_CHOSEN") {
            let all = std::fs::read_to_string(file).unwrap_or_default();
            return then(self, all.lines().map(PathBuf::from).collect());
        }
        let by = self.by();
        self.saves.push((dialog, Box::new(move |n, all| n.as_pressed(by, |n| then(n, all)))));
    }

    /// For what another thread will say.
    pub fn post(&self) -> Post {
        self.post.clone()
    }

    /// How many may still say something: what reads a file or a picture is one of them until it has done so.
    #[cfg(test)]
    pub fn posts(&self) -> usize {
        Arc::strong_count(&self.post.wake)
    }

    /// Words for the person that go away by themselves.
    pub fn tell(&mut self, words: impl Into<String>) {
        let words = words.into();
        #[cfg(test)]
        self.notes.push(words.clone());
        self.note = Some((words, self.clock + READ));
        (self.way, self.note_at) = (None, None);
        self.changed(Show::Note(String::new()));
    }

    /// The same about what the person did in the pane of this one, wherever the keyboard is.
    pub fn tell_at(&mut self, thing: ThingId, words: impl Into<String>) {
        self.tell(words);
        self.note_at = Some(thing);
    }

    /// The pane over which it stands.
    pub fn note_pane(&self) -> Option<nova_desk::PaneId> {
        self.desk.tab()?.pane_of(View::Thing(self.note_at.filter(|_| self.note.is_some())?))
    }

    /// The same, with Undo beside it as long as it stands there.
    pub fn tell_undo(&mut self, words: impl Into<String>, undoes: fn(&mut Self)) {
        self.tell_with(words, words::UNDO, undoes);
    }

    /// The same with another word beside it.
    pub fn tell_with(&mut self, words: impl Into<String>, says: &'static str, does: impl Fn(&mut Self) + 'static) {
        self.tell(words);
        self.way = Some((says, Rc::new(does)));
    }

    /// Something was let go and is where it was to go. As long as this stands there one press takes it back.
    pub fn tell_back(&mut self, words: impl Into<String>, does: impl Fn(&mut Self) + 'static) {
        self.tell_with(words, "Reopen", does);
        self.note.as_mut().into_iter().for_each(|it| it.1 = self.clock + BACK);
    }

    pub fn way(&self) -> Option<(&'static str, Way)> {
        self.way.clone().filter(|_| self.note.is_some())
    }

    /// What one has to know, whatever else is said meanwhile. It stands there until one closes it or goes where more is said:
    /// among the connections, when it is about one.
    pub fn warn(&mut self, words: &'static str, connection: bool) {
        self.warning = Some((words, connection));
        self.untell();
    }

    /// The person has seen what it was a warning about.
    pub fn heeds(&mut self) {
        self.warning = None;
        self.changed(Show::Note(String::new()));
    }

    /// What was said is not so any more.
    pub fn untell(&mut self) {
        self.note = None;
        self.changed(Show::Note(String::new()));
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(|(words, _)| &**words).or(self.warning.map(|it| it.0))
    }

    pub fn warns_of_a_connection(&self) -> bool {
        self.warning.is_some_and(|it| it.1)
    }

    /// Whether what stands there now goes by itself.
    pub fn note_goes(&self) -> bool {
        self.note.is_some()
    }

    /// As if it was typed into the box of this talk. What stands there half written stays.
    pub fn say_to(&mut self, thing: ThingId, words: &str) {
        self.act(|d| d.say(thing, words));
    }

    /// A thread with a known owner but no road must wait. Only a new one defaults to this computer.
    pub(crate) fn road_for(&self, thing: ThingId) -> Option<&str> {
        self.desk.road_of(thing).or_else(|| self.desk.host_of(thing.0).is_none().then_some(HERE))
    }

    /// To the engine that has this thread, after everything that was said and kept before.
    pub fn ask(&mut self, thing: ThingId, up: Up) {
        if let Some(road) = self.road_for(thing) {
            self.todo.push_back(Out::Say { road: road.into(), up });
        }
    }

    /// The same to the computer at the end of this road.
    pub fn ask_road(&mut self, road: &str, up: Up) {
        self.todo.push_back(Out::Say { road: road.into(), up });
    }

    #[cfg(test)]
    pub(crate) fn queued_lent(&self, at: &str) -> Vec<Vec<nova_model::Lent>> {
        self.todo
            .iter()
            .filter_map(|out| match out {
                Out::Say { road, up: Up::Lent(all) } if road == at => Some(all.clone()),
                _ => None,
            })
            .collect()
    }

    /// What this window told the engine here of its way to the newest Nova, and has not sent yet.
    #[cfg(test)]
    pub(crate) fn queued_newest(&self) -> Vec<nova_model::HowNew> {
        let far = |out: &Out| if let Out::Say { up: Up::Newest(far), .. } = out { Some(far.clone()) } else { None };
        self.todo.iter().filter_map(far).collect()
    }

    /// What was asked of computers that nobody has: the scene answers it itself.
    #[cfg(feature = "harness")]
    pub fn asked(&mut self) -> Vec<Up> {
        std::mem::take(&mut self.todo)
            .into_iter()
            .filter_map(|out| if let Out::Say { up, .. } = out { Some(up) } else { None })
            .collect()
    }

    /// Writes a piece that belongs to the window alone into its folder.
    pub fn keep(&self, name: &str, bytes: Option<Vec<u8>>) {
        if let Some(disk) = &self.disk {
            disk.soon(name.into(), bytes);
        }
    }

    /// The same at once, and `then` hears whether the disk took it.
    pub fn keep_now(&self, name: &str, bytes: Vec<u8>, then: impl FnOnce(&mut Self, bool) + Send + 'static) {
        let (post, then) = (self.post(), std::sync::Mutex::new(Some(then)));
        let told = move |done| {
            // The disk goes on trying, and says so each time.
            let then = then.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            if let Some(then) = then {
                post.send(move |n: &mut Self| then(n, done));
            }
        };
        match &self.disk {
            Some(disk) => disk.now(name.into(), Some(bytes), told),
            None => told(false),
        }
    }

    /// To the shell of this one. When the engine has it already, that need not wait for the disk.
    pub fn tell_terminal(&mut self, thing: ThingId, up: TerminalUp, known: bool) {
        let Some(road) = self.road_for(thing).map(String::from) else { return };
        let up = Up::Terminal { thing, up };
        match self.talks.get(&road) {
            Some(talk) if known => talk.say(self.desk.host_on(&road), up),
            _ => self.todo.push_back(Out::Say { road, up }),
        }
    }

    /// The thread or empty page that has the keyboard.
    pub fn here(&self) -> Option<ThingId> {
        match self.desk.front() {
            View::New(thing) | View::Thing(thing) => Some(thing),
            _ => None,
        }
    }

    /// The keyboard goes to what has this name, as soon as it is drawn, and it is brought into sight. From this letter on
    /// what stands there is chosen.
    pub fn focus_on(&mut self, id: impl Into<String>, from: Option<usize>) {
        let id = id.into();
        self.later(move |doc, _| {
            if let Some(field) = doc.get_element_by_id(&id) {
                doc.scroll_into_view(field, ScrollBlock::Nearest);
                doc.focus(field);
                doc.scroll_into_view(field, ScrollBlock::Nearest);
                from.into_iter().for_each(|from| doc.select_input_range(field, from, usize::MAX));
            }
        });
    }

    /// What is typed next goes into the box in front, whatever was pressed.
    pub fn focus_box(&mut self) {
        self.later(|doc, nova| {
            // While one looks for something the words belong there.
            if nova.desk.over() != Over::Nothing {
                return;
            }
            // Nor is a letter or an Enter for the box while it is asked who will see something: the search that led there closes.
            if nova.is_open(crate::gives::ASKS) {
                return;
            }
            let reached = nova.desk.nova().filter(|_| nova.is_open(reach::NAME)).map(View::Thing);
            let front = reached.unwrap_or(nova.desk.front());
            let words = match front {
                View::Changes(thing) => changes::page_id(thing),
                View::Helpers(of) => return helpers::focus(doc, nova, of),
                View::Inbox(_) if control::beside::has_keys(doc) => return,
                View::Inbox(_) => return control::inbox(doc),
                View::Trace(thing) => crate::talk::trace::page_id(thing),
                View::Plan(thing) => nova.see::<plans::Plans>().rests(doc, thing),
                view if files::of(nova, view).is_some_and(|it| files::draws(nova, it)) => {
                    view.thing().map(files::body_id).unwrap_or_default()
                }
                view => view.thing().map(box_id).unwrap_or_default(),
            };
            // One that is on its way out has a box of the same name.
            let all = doc.query_all(&format!("[id=\"{words}\"]")).unwrap_or_default();
            if let Some(field) = all.into_iter().find(|it| doc.closest(*it, ".bye").is_none()) {
                doc.focus(field);
            } else if nova.desk.front() == View::Control
                && doc.focused().is_none_or(|it| doc.closest(it, ".inbox").is_none())
            {
                control::inbox(doc);
            } else if pages::allow::is(front) || pages::of(nova, nova.desk.front()).is_some() {
                // A page in front has it, as soon as nothing here does.
                doc.blur();
            }
        });
    }

    // What the frame of the window uses.

    /// Begins to talk with the computer at the end of this road.
    pub fn link(&mut self, road: &str, start: impl FnOnce(Hears) -> std::io::Result<Talk>) {
        if self.talks.contains_key(road) {
            self.end_talk(road);
        }
        self.desk.link(road);
        let (post, of) = (self.post(), road.to_string());
        #[cfg(test)]
        let pause = Arc::clone(&self.one_by_one);
        let hear = move |link: Arc<tokio::sync::Notify>, all: Vec<Down>| {
            let road = of.clone();
            #[cfg(feature = "harness")]
            crate::replay::keeps(&road, &all);
            #[cfg(feature = "measure")]
            marks(&road, &all, ["greeted", "answered"]);
            let hears = |all| {
                let (road, link) = (road.clone(), Arc::clone(&link));
                post.send(move |nova: &mut Self| {
                    // An old listener can still have a greeting or a receipt waiting in the window.
                    if nova.talks.get(&road).is_some_and(|it| Arc::ptr_eq(&it.wake, &link)) {
                        nova.hear(&road, all);
                    }
                });
            };
            #[cfg(test)]
            if let ms @ 1.. = pause.load(std::sync::atomic::Ordering::Relaxed) {
                for one in all {
                    hears(vec![one]);
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }
                return;
            }
            hears(all);
        };
        match start(Box::new(hear)) {
            Ok(talk) => _ = self.talks.insert(road.into(), talk),
            Err(why) => self.desk.hear(road, Down::Bye { words: why.to_string() }),
        }
    }

    pub fn retry_connections(&self) {
        for talk in self.talks.values() {
            talk.wake.notify_waiters();
        }
    }

    /// That computer is dialled anew when it is away. One that is there does not listen for this.
    pub fn wants(&self, road: &str) {
        if let Some(talk) = self.talks.get(road) {
            talk.wake.notify_waiters();
        }
    }

    /// The computers it talks with.
    pub fn roads(&self) -> Vec<String> {
        self.talks.keys().cloned().collect()
    }

    /// This one is none of ours any longer.
    pub fn unlink(&mut self, road: &str) {
        if let Some(talk) = self.end_talk(road) {
            std::thread::spawn(|| talk.leave());
        }
        self.act(|desk| desk.hear(road, Down::Bye { words: nova_model::NO_ENTRY.into() }));
    }

    // A new Talk starts its welcome count over, even on the same road.
    fn end_talk(&mut self, road: &str) -> Option<Talk> {
        windows::left(self, road);
        files::far::ended(self, road);
        self.retire_turns(road);
        // What waits here for the disk was for the link that ends. The desk says to the next one what still counts, and what
        // it dropped with this one, like a Stop, would come out of nowhere.
        self.todo.retain(|it| !matches!(it, Out::Say { road: to, up } if to == road && !matches!(up, Up::Lent(_))));
        self.talks.remove(road)
    }

    // A save can hold reports here until work or leave sends them on the new connection.
    fn retire_turns(&mut self, road: &str) {
        for out in &mut self.todo {
            let Out::Say { road: to, up: Up::Lent(all) } = out else { continue };
            if to.as_str() == road {
                for loan in all.iter_mut().filter(|it| it.tab) {
                    let _ = loan.needs.take_if(|need| need.what == nova_model::Needs::Turn);
                }
            }
        }
    }

    pub(crate) fn hear(&mut self, road: &str, all: Vec<Down>) {
        self.stirs();
        #[cfg(feature = "measure")]
        marks(road, &all, ["met", "read"]);
        let mut rest = vec![];
        for down in all {
            match down {
                Down::Terminal { thing, down } => terminal::hear(self, thing, down),
                // The list that has this page may have come right before it, and is heard only after this loop.
                Down::Page(ask) if self.desk.thing(ask.page).is_none() => rest.push(Down::Page(ask)),
                Down::Page(ask) => self.asks_page(ask),
                Down::Freely(all) => pages::signed::freely(self, road, all),
                Down::PageMay { by, site, may, everywhere } => {
                    let may = if everywhere { SiteMay::Everywhere } else { may };
                    pages::signed::said(self, by, &site, may)
                }
                Down::Busy(load) => foot::heard(self, road, load),
                Down::ComesNewest if road == HERE => setup::comes_newest(self),
                Down::Does { thing, id, is, said } => terminal::does(self, thing, id, is, said),
                Down::Got { id, got } if id > bring::MINE => bring::hear(self, id, got),
                Down::Done { id, outcome } if bring::did(self, id) => bring::done(self, outcome),
                Down::Passwords(ask) => pages::crossing::asked(self, road, ask),
                Down::Got { id, got } if id > pages::crossing::MINE => pages::crossing::hear(self, road, id, got),
                Down::Got { id, got } if id > talk::there::MINE => talk::there::hear(self, road, id, got),
                Down::Got { id, got } if id > terminal::MINE => terminal::taken(self, id, got),
                Down::Got { id, got } if id > files::far::MINE => files::far::hear(self, road, id, got),
                Down::Got { id, got } if id > talk::elsewhere::MINE => talk::elsewhere::hear(self, id, got),
                Down::Got { id, got } if id > devices::MINE => devices::hear(self, road, id, got),
                Down::Got { id, got } if id > rooms::MINE => rooms::hear(self, id, got),
                Down::Got { id, got } if id > changes::MINE => changes::got(self, id, got),
                Down::Got { id, got } if id > crate::fresh::going::MINE => crate::fresh::going::hear(self, id, got),
                Down::Done { id, outcome } if changes::did(self, id) => changes::done(self, id, outcome),
                Down::Window(ask) => windows::asked(self, road, ask),
                Down::ShowLent { id, lent } => windows::asked_for(self, road, id, lent),
                Down::Another(it) => windows::another(self, road, &it),
                // Whoever waits for it knows it by its number: a page or a window.
                Down::PageCut { id } => {
                    rest.retain(|it| !matches!(it, Down::Page(ask) if ask.id == id));
                    pages::cut(self, id);
                    pages::crossing::cut(self, road, id);
                    plugs::cut(self, id);
                    windows::cut(self, id);
                }
                down => {
                    if let Down::Here(it) = &down {
                        let on = self.desk.host_on(road);
                        control::shows(self, on, it);
                    }
                    if let Down::Again { page } = down {
                        pages::anew(self, page);
                    }
                    // Whoever greets again knows of no window, and who says goodbye works in none.
                    if matches!(down, Down::Bye { .. } | Down::Welcome { .. }) {
                        windows::left(self, road);
                        pages::crossing::left(self, road);
                    }
                    if matches!(down, Down::Bye { .. }) {
                        terminal::left(self, road);
                    }
                    if matches!(&down, Down::Bye { words } if words != nova_model::COMING) {
                        talk::there::away(self, road);
                        files::far::away(self, road);
                    }
                    if let Down::Welcome { host, .. } = &down {
                        // Before the answers that came along with it: they are of a line that was not known yet.
                        bring::welcome(self, road);
                        let old = self.desk.host_on(road);
                        let returning = self.talks.get_mut(road).map_or(old.is_some(), Talk::welcomed);
                        if old.is_some_and(|old| old != host.id) {
                            files::far::cancel_opens(self, road);
                            self.todo.retain(|it| !matches!(it, Out::Say { road: to, .. } if to == road));
                        } else if returning {
                            self.retire_turns(road);
                        }
                        talk::there::back(self, road);
                    }
                    // Who may come here, or where this window may go, can be another one now.
                    if road == HERE && matches!(down, Down::Devices(_)) {
                        devices::look(self);
                    }
                    changes::hear(self, &down);
                    rest.push(down);
                }
            }
        }
        if rest.is_empty() {
            return;
        }
        let back = rest.iter().any(|down| matches!(down, Down::Welcome { .. }));
        let list = road == HERE && rest.iter().any(|down| matches!(down, Down::Rows { .. }));
        for down in &rest {
            if let Down::Items { thing, .. } | Down::Grow { thing, .. } = down
                && let Some(nova_model::Kind::Thread { pick: Some(pick) }) = self.desk.thing(*thing).map(|it| &it.kind)
            {
                self.flow.answers(road, *thing, &pick.agent);
            }
        }
        let ready = self.flow.take(road, rest, self.clock, |id| self.desk.acts_in(id));
        self.desk.time(now());
        ready.into_iter().for_each(|down| self.tells(road, down));
        if back {
            terminal::welcome(self, road);
            changes::welcome(self, road);
        }
        if list {
            setup::listed(self);
            bring::listed(self);
        }
    }

    /// The desk hears it, and who lends a window hears of each mark that changes with it.
    fn tells(&mut self, road: &str, down: Down) {
        if let Down::Page(ask) = down {
            return self.asks_page(ask);
        }
        self.desk.hear_with(road, down, &mut |desk, to, before, after| {
            self.own.my::<windows::Lending>().changed(desk, to, before, after);
        });
    }

    fn asks_page(&mut self, ask: nova_model::PageAsk) {
        if let Some(ask) = plugs::asked(self, ask) {
            pages::asked(self, ask);
        }
    }

    /// From here on nobody but the test tells it anything. What the engine says between streaming words takes them all along.
    #[cfg(test)]
    pub fn by_itself(&mut self) {
        self.said = channel().1;
    }

    /// The same, but that its other windows are heard again, once they are told anew who there is.
    #[cfg(test)]
    pub fn by_its_windows(&mut self) {
        (self.post.way, self.said) = channel();
    }

    /// Does what other threads said. True when they said something.
    pub fn listen(&mut self) -> bool {
        let said: Vec<_> = self.said.try_iter().collect();
        let some = !said.is_empty();
        self.stirred |= some;
        said.into_iter().for_each(|said| said(self));
        some
    }

    /// Something happened: before the next picture all parts are asked what it means to them.
    pub fn stirs(&mut self) {
        self.stirred = true;
    }

    /// Something was done since the last picture, and nobody sees it yet.
    #[cfg(test)]
    pub fn is_stirred(&self) -> bool {
        self.stirred
    }

    fn frame(&self) -> Frame {
        let is = [self.narrow, self.screen, self.roomy, self.tall, self.unseen, self.undrawn, self.rests, self.returns];
        (is, [self.wide, self.high])
    }

    /// Nothing happened since all parts were asked.
    fn is_still(&self) -> bool {
        !self.stirred && self.turned.as_ref().is_some_and(|it| it.frame == self.frame()) && self.desk.has_told_all()
    }

    /// When the next picture is due, where nobody has to be asked for this one.
    fn nobody_is_asked(&self) -> Option<Option<f64>> {
        let it = self.turned.as_ref().filter(|it| it.calm && self.is_still())?;
        let (passed, by_day) = (self.clock - it.at, (now() - it.day) as f64 / 1000.0);
        let over = passed >= IDLE || it.next.is_some_and(|at| at <= self.clock) || (by_day - passed).abs() >= JUMPS;
        // What changed and was not said is seen a little later. Only after something happened: an alarm after each time that all
        // were asked would bring the next one.
        let again = (!it.sure).then_some(it.at + IDLE);
        (passed >= 0.0 && !over).then(|| it.next.into_iter().chain(again).reduce(f64::min))
    }

    /// Before each picture. Gives when the next one is due though nothing happens. Then, as while only a light goes over a line,
    /// nobody is asked what there is to do: that took a fifth of such a picture.
    pub fn turn(&mut self) -> Option<f64> {
        self.desk.time(now());
        // Words flow only where one has been reading. Nobody waits for those that nobody sees, and whoever comes back has all of
        // them in the first picture.
        let sees =
            if self.unseen { vec![] } else { self.desk.in_sight().into_iter().filter_map(View::thing).collect() };
        let before = std::mem::replace(&mut self.reads, sees);
        let mut all = self.flow.out_of(|it| !before.contains(&it) || !self.reads.contains(&it));
        all.extend(self.flow.step(self.clock));
        if all.is_empty()
            && let Some(next) = self.nobody_is_asked()
        {
            return self.flow.wakes(crate::start::LATER).into_iter().chain(next).reduce(f64::min);
        }
        #[cfg(test)]
        TURNS.set(TURNS.get() + 1);
        let still = all.is_empty() && self.is_still();
        all.into_iter().for_each(|(road, down)| self.tells(&road, down));
        self.act(|_| ());
        reach::turn(self);
        files::comes(self);
        talk::who_answers(self);
        let looks = first::turn(self);
        let going = crate::fresh::going::turn(self);
        let shell = terminal::turn(self);
        changes::turn(self);
        bring::turn(self);
        let writes = plans::turn(self);
        let comes = control::turn(self);
        let page = pages::turn(self);
        let held = crate::moving::turn(self);
        if self.desk.letters_due().is_some() {
            self.act(|d| d.letters_turn());
        }
        let letters = self.desk.letters_due().map(|at| self.clock + (at - now()).max(0) as f64 / 1000.0);
        // One that was stopped can be started again until then.
        let again = self.desk.again_until().map(|at| self.clock + (at - now()).max(0) as f64 / 1000.0);
        foot::turn(self);
        crate::setup::turn(self);
        alerts::turn(self);
        talk::sends(self);
        talk::sees::turn(self);
        shown::pictures::rest(self);
        let lent = windows::turn(self);
        let voice = talk::voice::turn(self);
        let digits = rooms::turn(self);
        let shows = talk::there::turn(self);
        let opens = files::far::gives_up(self);
        let mut outs: VecDeque<_> = std::mem::take(&mut self.early).into_iter().chain(self.desk.take()).collect();
        while let Some(out) = outs.pop_front() {
            match out {
                Out::Show(Show::Note(words)) => self.tell(words),
                Out::Show(Show::Missed { words, again: false }) => self.tell(words),
                Out::Show(Show::Missed { words, again: true }) => {
                    self.tell_with(words, "Do it now", |n| n.act(|d| d.do_missed()));
                }
                Out::Show(Show::Left(road)) => rooms::left(self, &road),
                Out::Show(Show::Bound(thing)) => pages::bound(self, thing),
                Out::Show(Show::Reads(of)) => {
                    control::reads(self, of);
                    outs.extend(self.desk.take());
                }
                Out::Show(Show::Back { of, to, words }) => {
                    helpers::tells_again(self, of, &to, &words);
                    // Where they stand has to be drawn in this picture, so that the keyboard finds it.
                    outs.extend(self.desk.take());
                }
                Out::Show(show) => {
                    if let Show::Over(thing) = show {
                        terminal::forget(self, thing);
                    }
                    // Whoever goes to a session wants its computer there.
                    if show == Show::Tabs {
                        if let Some(road) = self.desk.front().thing().and_then(|it| self.desk.road_of(it)) {
                            self.wants(road);
                        }
                        changes::lets_go(self);
                        self.lets_go = Some(self.clock + crate::lately::STAYS + 1.0);
                        crate::over::holds(self);
                    }
                    self.news.add(show);
                }
                mut out => {
                    if let Out::Keep { name, now, .. } = &mut out {
                        *now |= self.at_once && name == "places";
                    }
                    if let Out::Keep { name, bytes: Some(bytes), .. } = &out {
                        crate::over::shares(self, name, bytes);
                    }
                    self.todo.push_back(out);
                }
            }
        }
        // All that was done until now is taken.
        self.stirred = false;
        // A terminal that was just made has to be there first.
        terminal::asks_engine(self);
        self.work();
        if self.writing.is_none() && self.still == 0 && self.disk.is_some() {
            self.confirm(true);
            for it in std::mem::take(&mut self.left_here) {
                if let Err(why) = std::fs::remove_dir_all(&it)
                    && it.exists()
                {
                    eprintln!("Couldn't restore drafts from a closed window. They're in {}: {why}", it.display());
                }
            }
        }
        if self.note.as_ref().is_some_and(|(_, until)| self.clock >= *until) {
            self.untell();
        }
        let note = self.note.as_ref().map(|(_, until)| *until);
        let write = drafts::turn(self);
        let stands = crate::press::turn(self);
        self.lets_go = self.lets_go.filter(|at| self.clock < *at);
        let all = [note, stands, write, shell, writes, looks, going, comes, page, lent, digits, voice, held, letters];
        let next = all.into_iter().chain([self.lets_go, again, shows, opens]).flatten().reduce(f64::min);
        // Words are for their talk alone. All else is drawn first, and that can leave something to do.
        let waits = !(self.first.is_empty() && self.later.is_empty() && self.does.is_empty() && self.asks.is_empty())
            || !(self.dialogs.is_empty() && self.saves.is_empty());
        let calm = self.news.is_only(|it| matches!(it, Show::Rows { .. })) && !waits && !self.stirred;
        let sure = still && self.news.is_empty();
        self.turned = Some(Turned { at: self.clock, next, frame: self.frame(), day: now(), calm, sure });
        self.flow.wakes(crate::start::LATER).into_iter().chain(next).reduce(f64::min)
    }

    pub fn take_news(&mut self) -> News {
        std::mem::take(&mut self.news)
    }

    pub fn take_later(&mut self) -> Vec<Later> {
        std::mem::take(&mut self.later)
    }

    /// Something for an agent. After the next drawing, and at once when there is none. Whoever answers does it with `post`,
    /// which wakes a window that nobody sees too.
    pub fn does(&mut self, does: impl FnOnce(&mut Document, &Self) + 'static) {
        self.stirs();
        self.does.push(Box::new(does));
    }

    /// Something that has to be looked up in the window, for the next picture and not the one after it.
    pub fn does_first(&mut self, does: impl FnOnce(&mut Document, &Self) + 'static) {
        self.stirs();
        self.first.push(Box::new(does));
    }

    pub fn take_first(&mut self) -> Vec<Later> {
        std::mem::take(&mut self.first)
    }

    pub fn take_does(&mut self) -> Vec<Later> {
        std::mem::take(&mut self.does)
    }

    pub fn take_dialogs(&mut self) -> Vec<(OpenDialog, Chosen)> {
        std::mem::take(&mut self.dialogs)
    }

    pub fn take_saves(&mut self) -> Vec<(SaveDialog, Chosen)> {
        std::mem::take(&mut self.saves)
    }

    /// Something the frame itself saw.
    pub fn changed(&mut self, show: Show) {
        self.stirs();
        self.news.add(show);
    }

    pub fn take_asks(&mut self) -> Vec<Asks> {
        std::mem::take(&mut self.asks)
    }

    /// Nothing that was pressed waits for the disk any more.
    #[cfg(test)]
    pub fn is_out(&self) -> bool {
        self.writing.is_none() && self.still == 0 && self.todo.is_empty()
    }

    /// Hands on what the desk said, in its order.
    fn work(&mut self) {
        while self.writing.is_none()
            && self.still == 0
            && let Some(out) = self.todo.pop_front()
        {
            match out {
                Out::Keep { name, bytes, now } => {
                    let Some(disk) = &self.disk else { continue };
                    if !now {
                        disk.soon(name, bytes);
                        continue;
                    }
                    let (tell, told) = channel();
                    let post = self.post.clone();
                    disk.now(name, bytes, move |done| {
                        let _ = tell.send(done);
                        post.send(move |nova| nova.written(done));
                    });
                    self.writing = Some(told);
                }
                Out::Say { road, up } => {
                    #[cfg(test)]
                    self.asked.push(up.clone());
                    if let Some(talk) = self.talks.get(&road) {
                        #[cfg(feature = "measure")]
                        if road == HERE && matches!(up, Up::Open { .. }) {
                            stencil_window::perf::launch_mark("asked");
                        }
                        talk.say(self.desk.host_on(&road), up);
                    }
                }
                Out::Show(_) => {}
            }
        }
    }

    fn written(&mut self, done: bool) {
        if done {
            self.writing = None;
        } else {
            self.confirm(false);
        }
        self.kept(done, words::DISK);
    }

    /// It is said again each second until the disk takes it, and is not so any more.
    fn kept(&mut self, done: bool, says: &'static str) {
        if !done {
            self.tell(says);
        } else if self.note() == Some(says) {
            self.untell();
        }
    }

    /// The window closes: everything typed and done is on the disk and with the engine before this comes back.
    pub fn leave(&mut self) {
        let unkept = plugs::leave(self);
        windows::leave(self);
        plans::hand_on_all(self);
        pages::leave(self);
        crate::files::leave(self);
        self.act(Desk::leave);
        self.todo.extend(std::mem::take(&mut self.early));
        self.todo.extend(self.desk.take());
        let Some(disk) = self.disk.take() else { return };
        if self.still > 0 {
            // Nobody has said yet that it is on the disk of another window, so it stays on this one too.
            let gone = |it: &Out| matches!(it, Out::Keep { name, bytes, .. } if name == "places" || name.starts_with("slip-") && bytes.is_none());
            self.todo.retain(|it| !gone(it));
        }
        disk.leaves();
        // A message goes out when it is on the disk. One that is not stays here, and goes at the next start.
        let mut goes = self.writing.take().is_none_or(|told| told.iter().any(|done| done));
        for out in std::mem::take(&mut self.todo) {
            match out {
                Out::Keep { name, bytes, now: true } => {
                    let (tell, told) = channel();
                    disk.now(name, bytes, move |done| _ = tell.send(done));
                    goes = told.iter().any(|done| done);
                }
                Out::Keep { name, bytes, now: false } => disk.soon(name, bytes),
                // What is typed goes there also when this disk is full: the other one may have room.
                Out::Say { up: Up::Do(it), .. } if !goes && !matches!(it.act, Act::Draft(_)) => {}
                Out::Say { road, up } => {
                    if let Some(talk) = self.talks.get(&road) {
                        talk.say(self.desk.host_on(&road), up);
                    }
                }
                Out::Show(_) => {}
            }
        }
        #[cfg(test)]
        let mut told = self.told.take();
        let gave_back = self.gave_back;
        disk.leave(!unkept.is_empty(), |typed| {
            // What it gave back is with the window that it came from.
            let typed = typed && !gave_back;
            if !typed && unkept.is_empty() {
                return;
            }
            let says = words::leaves(typed, &unkept);
            #[cfg(test)]
            told.as_mut().expect("nobody waits for this")(&says);
            #[cfg(not(test))]
            setup::trouble(&says);
        });
        self.confirm(true);
        if !unkept.is_empty() {
            plugs::leave(self);
        }
        // The others hear their goodbye at the same time, and a computer that cannot be reached holds up nobody.
        let here = self.talks.remove(HERE);
        for (_, talk) in self.talks.drain() {
            std::thread::spawn(|| talk.leave());
        }
        if let Some(talk) = here {
            talk.leave();
        }
    }
}

/// The name of the field in which one types to this thread.
pub fn box_id(thing: ThingId) -> String {
    format!("box-{thing}")
}

#[cfg(test)]
mod lent_on_return {
    use super::{HERE, Nova, Out, Talk, channel, windows};
    use crate::windows::tests::{handoff, loan_tab, native_question};
    use nova_desk::Reach;
    use nova_link::{Ear, Later, Line, Road, Stream};
    use nova_model::{
        Act, ActId, Do, Down, Get, Got, Host, HostId, Kind, Lent, Needs, Outcome, PROTOCOL, Row, StartId, Thing,
        ThingId, Up, WorkspaceId,
    };
    use serde_json::json;
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::io::{DuplexStream, duplex};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    struct Quick(Mutex<Vec<Box<dyn Stream>>>);

    impl Road for Quick {
        fn patience(&self) -> Duration {
            Duration::from_secs(60)
        }

        fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
            let next = self.0.lock().expect("road").pop();
            Box::pin(async move { next.ok_or_else(|| std::io::ErrorKind::NotFound.into()) })
        }
    }

    fn welcome() -> Down {
        let id = HostId::new();
        Down::Welcome {
            protocol: PROTOCOL,
            host: Host {
                id,
                name: "Shop".into(),
                system: "test".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            },
            start: StartId::new(),
            nova: ThingId(id.0),
        }
    }

    async fn greet(stream: DuplexStream, hello: &Down, posted: &mut UnboundedReceiver<Down>) -> (Ear, Line) {
        let (mut ear, line, send) = nova_link::open(Box::new(stream));
        tokio::spawn(send);
        assert!(matches!(ear.next::<Up>().await.expect("Hello"), Up::Hello { protocol: PROTOCOL, .. }));
        line.send(nova_link::Out::words(hello).expect("Welcome"));
        assert_eq!(&posted.recv().await.expect("posted"), hello, "no intervening Bye");
        (ear, line)
    }

    fn listed(n: &mut Nova, road: &str, rev: u64, rows: Vec<Row>) {
        n.desk.hear(road, Down::Rows { rev, rows, anew: rev == 1 });
        let id = n
            .desk
            .take()
            .into_iter()
            .find_map(|out| match out {
                Out::Say { road: at, up: Up::Get { id, get: Get::Older { count: 0, .. } } } if at == road => Some(id),
                _ => None,
            })
            .expect("list fence");
        n.hear(road, vec![Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }]);
        assert_eq!(n.desk.computer_at(road).expect("listed road").reach, Reach::Here);
    }

    fn thread(n: &mut Nova, road: &str) -> ThingId {
        let to = ThingId::new();
        let thing = Thing::new(to, WorkspaceId::new(), Kind::Thread { pick: None }, "Till".into(), 1);
        listed(n, road, 1, vec![Row::Thing(thing)]);
        assert_eq!(n.desk.road_of(to), Some(road));
        to
    }

    async fn next(ear: &mut Ear) -> Up {
        ear.next().await.expect("window frame")
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Release {
        BeforeBreak,
        BeforeListen,
        AfterListen,
    }

    #[tokio::test]
    async fn a_tab_turn_waiting_for_disk_cannot_cross_an_unread_welcome() {
        check(Release::BeforeListen).await;
    }

    #[tokio::test]
    async fn a_tab_turn_waiting_for_disk_cannot_cross_a_processed_welcome() {
        check(Release::AfterListen).await;
    }

    #[tokio::test]
    async fn a_late_chrome_title_keeps_the_fresh_turn_after_welcome() {
        check(Release::BeforeBreak).await;
    }

    async fn check(release: Release) {
        tokio::time::timeout(Duration::from_secs(10), reconnect(release)).await.expect("reconnect");
    }

    async fn reconnect(release: Release) {
        let folder = tempfile::tempdir().expect("folder");
        let mut n = Nova::alone(folder.path().into(), false).expect("window");
        n.disk.take().expect("idle disk").leave(false, |_| panic!("no writes"));
        let (one, first) = duplex(16 << 10);
        let (two, second) = duplex(16 << 10);
        let road = Quick(Mutex::new(vec![Box::new(two), Box::new(one)]));
        let (sent, mut posted) = unbounded_channel();
        n.link(HERE, |hear| {
            let post = move |link, all: Vec<Down>| {
                let copy = all.clone();
                hear(link, all);
                for down in copy {
                    let _ = sent.send(down);
                }
            };
            Talk::start(road, Box::new(post))
        });
        let hello = welcome();
        let (mut ear, line) = greet(first, &hello, &mut posted).await;
        assert!(n.listen());
        let to = thread(&mut n, HERE);
        let order = ThingId::new();
        let thing = Thing::new(order, WorkspaceId::new(), Kind::Thread { pick: None }, "Order".into(), 2);
        n.desk.hear(HERE, Down::Rows { rev: 2, rows: vec![Row::Thing(thing)], anew: false });
        let (tab, said) = loan_tab(&mut n, to, 1);
        let close = native_question(&mut n, order);
        n.desk.link("other");
        n.hear("other", vec![welcome()]);
        let there = thread(&mut n, "other");
        let (other, _) = loan_tab(&mut n, there, 2);
        let start = n.queued_lent(HERE);
        let [blank, owner] = start.last().expect("loans").as_slice() else { panic!("tab and native window") };
        assert!(blank.tab && blank.to == to && blank.needs.is_none());
        assert!(!owner.tab && owner.to == order);
        assert_eq!(owner.needs.as_ref().expect("native question").what, Needs::Turn);
        let pending = Do { id: ActId::new(), act: Act::Stop { thing: to } };
        n.ask_road(HERE, Up::Do(pending.clone()));
        n.work();
        for loans in &start {
            assert_eq!(next(&mut ear).await, Up::Lent(loans.clone()));
        }
        assert_eq!(next(&mut ear).await, Up::Do(pending.clone()));

        // Stand in for the pending synchronous write, including its completion channel.
        let (writer, writing) = channel();
        n.writing = Some(writing);
        n.asked.clear();
        handoff(&mut n, &tab, 1, "Check the total");
        let queued = n.queued_lent(HERE);
        let [before] = queued.as_slice() else { panic!("one blocked report") };
        let old = before[0].needs.as_ref().expect("unseen question");
        assert_eq!((old.what, old.text.as_str()), (Needs::Turn, "Check the total"));
        assert_eq!(before[0].id, blank.id);
        assert_eq!(&before[1], owner);

        // Chrome asks for the title again before the break. Its second answer will come after the next handoff.
        let call = |method: &str| {
            let mut calls = said.lock().expect("Chrome calls");
            let at = calls.iter().position(|word| word["method"] == method).expect("call");
            calls.remove(at)["id"].clone()
        };
        let frame = json!({ "id": "page", "url": "https://till.example/" });
        tab.heard(&json!({ "id": call("Page.getFrameTree"), "result": { "frameTree": { "frame": frame } } }));
        let first_title = call("Runtime.evaluate");
        tab.heard(&json!({ "id": first_title, "result": { "result": { "value": "Receipt" } } }));
        tab.heard(&json!({ "event": "Page.frameStoppedLoading", "params": { "frameId": "page" } }));
        let title = call("Runtime.evaluate");
        assert!(n.listen());
        windows::turn(&mut n);
        let renamed = Lent { name: "Receipt".into(), ..blank.clone() };
        let mut named = before.clone();
        named[0].name = renamed.name.clone();
        assert_eq!(n.queued_lent(HERE), [before.clone(), named.clone()]);
        handoff(&mut n, &other, 2, "Other question");
        let elsewhere = n.queued_lent("other");
        assert_eq!(elsewhere[0][0].needs.as_ref().expect("other question").text, "Other question");
        n.work();
        assert!(n.asked.is_empty());
        let finish = |n: &mut Nova| {
            writer.send(true).expect("write");
            n.written(true);
            n.work();
        };
        if release == Release::BeforeBreak {
            finish(&mut n);
            assert_eq!(next(&mut ear).await, Up::Lent(before.clone()));
            assert_eq!(next(&mut ear).await, Up::Lent(named));
        }
        line.end(None);
        drop(ear);

        let (mut ear, line) = greet(second, &hello, &mut posted).await;
        let replay = if release == Release::BeforeBreak { &renamed } else { blank };
        assert_eq!(next(&mut ear).await, Up::Lent(vec![replay.clone(), owner.clone()]));
        assert_eq!(next(&mut ear).await, Up::Do(pending.clone()));
        assert!(windows::waits_there(&n, to), "Welcome is posted but unread");
        if release == Release::AfterListen {
            assert!(n.listen());
            assert!(!windows::waits_there(&n, to));
        }
        let fence = Do { id: ActId::new(), act: Act::Seen { id: to } };
        n.ask_road(HERE, Up::Do(fence.clone()));
        if release != Release::BeforeBreak {
            assert_eq!(n.queued_lent("other"), elsewhere);
            finish(&mut n);
        } else {
            n.work();
        }
        assert!(n.asked.contains(&Up::Lent(elsewhere[0].clone())));
        assert!(windows::waits_there(&n, there));
        let mut last = replay.clone();
        let mut leaked = vec![];
        loop {
            match next(&mut ear).await {
                Up::Do(it) if it == fence => break,
                Up::Lent(all) => {
                    let [loan, native] = all.as_slice() else { panic!("lost a loan: {all:?}") };
                    assert_eq!(native, owner);
                    assert_eq!(loan.id, blank.id);
                    last = loan.clone();
                    if let Some(need) = last.needs.take() {
                        leaked.push(need);
                    }
                }
                word => panic!("unexpected frame before Seen: {word:?}"),
            }
        }
        assert_eq!(last, renamed, "the blocked title must arrive before Seen");

        if release != Release::AfterListen {
            assert!(n.listen());
        }
        listed(&mut n, HERE, 3, vec![]);
        assert!(n.listen(), "drain the holder return");
        windows::turn(&mut n);
        n.work();
        assert_eq!(next(&mut ear).await, Up::Lent(vec![renamed.clone(), owner.clone()]));
        handoff(&mut n, &tab, 1, "Sign the receipt");
        n.work();
        let Up::Lent(mut fresh) = next(&mut ear).await else { panic!("fresh report") };
        let question = fresh[0].needs.as_ref().expect("fresh question");
        assert_eq!((question.what, question.text.as_str()), (Needs::Turn, "Sign the receipt"));
        assert_ne!(question.id, old.id);
        assert_eq!(fresh, [Lent { needs: Some(question.clone()), ..renamed }, owner.clone()]);
        tab.heard(&json!({ "id": title, "result": { "result": { "value": "Paid" } } }));
        assert!(n.listen());
        windows::turn(&mut n);
        n.work();
        fresh[0].name = "Paid".into();
        assert_eq!(next(&mut ear).await, Up::Lent(fresh), "only the title changed");
        tab.end();
        assert!(n.listen());
        close(&mut n);
        n.work();
        assert_eq!(next(&mut ear).await, Up::Lent(vec![owner.clone()]));
        assert_eq!(next(&mut ear).await, Up::Lent(vec![]));
        for id in [pending.id, fence.id] {
            let done = Down::Done { id, outcome: Outcome::Ok };
            line.send(nova_link::Out::words(&done).expect("Done"));
            assert_eq!(posted.recv().await, Some(done));
        }
        n.talks.remove(HERE).expect("Talk").leave();
        line.end(None);
        n.leave();
        assert!(leaked.is_empty(), "a stale tab Turn crossed Welcome before Seen: {leaked:?}");
    }

    mod new_talk {
        use super::*;

        const ROAD: &str = "shop";
        const OTHER: &str = "office";

        struct Peer {
            ear: Ear,
            line: Line,
            posted: UnboundedReceiver<Down>,
        }

        fn link(n: &mut Nova, at: &str) -> (DuplexStream, UnboundedReceiver<Down>) {
            let (client, host) = duplex(16 << 10);
            let (sent, posted) = unbounded_channel();
            n.link(at, |hear| {
                let road = Quick(Mutex::new(vec![Box::new(client)]));
                Talk::start(
                    road,
                    Box::new(move |link, all: Vec<Down>| {
                        hear(link, all.clone());
                        for down in all {
                            let _ = sent.send(down);
                        }
                    }),
                )
            });
            (host, posted)
        }

        fn fence(n: &mut Nova, road: &str, to: ThingId) -> Do {
            let seen = Do { id: ActId::new(), act: Act::Seen { id: to } };
            n.ask_road(road, Up::Do(seen.clone()));
            seen
        }

        impl Peer {
            async fn open((stream, mut posted): (DuplexStream, UnboundedReceiver<Down>), hello: &Down) -> Self {
                let (ear, line) = greet(stream, hello, &mut posted).await;
                Self { ear, line, posted }
            }

            async fn through(&mut self, seen: Do) -> Vec<Vec<Lent>> {
                let mut reports = vec![];
                loop {
                    match next(&mut self.ear).await {
                        Up::Lent(all) => reports.push(all),
                        Up::Do(it) if it == seen => break,
                        word => panic!("unexpected frame before Seen: {word:?}"),
                    }
                }
                let done = Down::Done { id: seen.id, outcome: Outcome::Ok };
                self.line.send(nova_link::Out::words(&done).expect("Done"));
                assert_eq!(self.posted.recv().await, Some(done));
                reports
            }

            async fn closed(mut self) {
                assert_eq!(
                    self.ear.next::<Up>().await.expect_err("Talk should be closed").kind(),
                    std::io::ErrorKind::UnexpectedEof
                );
                self.line.end(None);
            }
        }

        /// A Stop that waited behind a write was for the link of then. The desk drops it with that link, and says itself to the
        /// next one what still counts.
        #[test]
        fn what_waited_for_the_disk_goes_with_the_link_that_it_was_for() {
            let folder = tempfile::tempdir().expect("folder");
            let mut n = Nova::alone(folder.path().into(), false).expect("window");
            let _first = link(&mut n, ROAD);
            let stop = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: ThingId::new() } });
            let lent = Up::Lent(vec![]);
            for (road, up) in [(ROAD, &stop), (ROAD, &lent), (OTHER, &stop)] {
                n.ask_road(road, up.clone());
            }
            let waits = |n: &Nova| {
                let says =
                    |it: &Out| if let Out::Say { road, up } = it { Some((road.clone(), up.clone())) } else { None };
                n.todo.iter().filter_map(says).collect::<Vec<_>>()
            };
            assert_eq!(waits(&n).len(), 3);
            let _second = link(&mut n, ROAD);
            assert_eq!(waits(&n), [(ROAD.into(), lent), (OTHER.into(), stop)], "what is lent is still lent");
            // Nobody answers there, so nobody waits for an answer.
            n.talks.clear();
            n.leave();
        }

        #[derive(Clone, Copy, PartialEq)]
        enum Change {
            Unlink,
            Forget,
            Replace,
        }

        #[derive(Clone, Copy, PartialEq)]
        enum Drain {
            Unread,
            Read,
            Leave,
        }

        #[tokio::test]
        async fn unlink_retires_the_turn_before_the_new_greeting_is_read() {
            check_road(Change::Unlink, Drain::Unread).await;
        }

        #[tokio::test]
        async fn forgetting_and_pairing_again_retires_the_turn_even_after_listen() {
            check_road(Change::Forget, Drain::Read).await;
        }

        #[tokio::test]
        async fn replacing_a_talk_directly_cannot_restore_the_turn_with_a_title() {
            check_road(Change::Replace, Drain::Unread).await;
        }

        #[tokio::test]
        async fn pairing_again_cannot_send_a_turn_while_welcome_is_unread() {
            check_road(Change::Forget, Drain::Unread).await;
        }

        #[tokio::test]
        async fn a_processed_greeting_cannot_restore_a_turn_on_direct_replacement() {
            check_road(Change::Replace, Drain::Read).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
        async fn shutdown_drains_the_save_through_the_new_talk() {
            check_road(Change::Forget, Drain::Leave).await;
        }

        async fn check_road(change: Change, drain: Drain) {
            tokio::time::timeout(Duration::from_secs(15), repair(change, drain)).await.expect("new Talk");
        }

        async fn repair(change: Change, drain: Drain) {
            let folder = tempfile::tempdir().expect("folder");
            let mut n = Nova::alone(folder.path().into(), false).expect("window");
            let hello = welcome();
            let mut old = Peer::open(link(&mut n, ROAD), &hello).await;
            assert!(n.listen());
            let host = n.desk.host_on(ROAD).expect("paired");
            let (to, order) = (ThingId::new(), ThingId::new());
            let row = |id, name: &str| {
                Row::Thing(Thing::new(id, WorkspaceId::new(), Kind::Thread { pick: None }, name.into(), 1))
            };
            let rows = vec![row(to, "Till"), row(order, "Order")];
            listed(&mut n, ROAD, 1, rows.clone());
            let (tab, said) = loan_tab(&mut n, to, 1);
            let _close = native_question(&mut n, order);
            let mut office = Peer::open(link(&mut n, OTHER), &welcome()).await;
            assert!(n.listen());
            let there = thread(&mut n, OTHER);
            let (other, _) = loan_tab(&mut n, there, 2);
            let first = fence(&mut n, ROAD, to);
            let second = fence(&mut n, OTHER, there);
            n.work();
            let sent = old.through(first).await;
            let [blank, owner] = sent.last().expect("loans").as_slice() else { panic!("tab and native window") };
            assert!(blank.tab && blank.to == to && blank.needs.is_none());
            assert!(!owner.tab && owner.to == order);
            assert_eq!(owner.needs.as_ref().expect("native question").what, Needs::Turn);
            assert_eq!(office.through(second).await.last().expect("office")[0].to, there);

            let (writer, writing) = channel();
            n.writing = Some(writing);
            n.asked.clear();
            handoff(&mut n, &tab, 1, "Check the total");
            let call = |method: &str| {
                let mut calls = said.lock().expect("Chrome calls");
                let at = calls.iter().position(|word| word["method"] == method).expect("call");
                calls.remove(at)["id"].clone()
            };
            let frame = json!({ "id": "page", "url": "https://till.example/" });
            tab.heard(&json!({ "id": call("Page.getFrameTree"), "result": { "frameTree": { "frame": frame } } }));
            let title = |n: &mut Nova, name: &str| {
                tab.heard(&json!({ "id": call("Runtime.evaluate"), "result": { "result": { "value": name } } }));
                assert!(n.listen());
                windows::turn(n);
                tab.heard(&json!({ "event": "Page.frameStoppedLoading", "params": { "frameId": "page" } }));
            };
            title(&mut n, "Receipt");
            handoff(&mut n, &other, 2, "Other question");
            let elsewhere = n.queued_lent(OTHER);
            assert_eq!(elsewhere[0][0].needs.as_ref().expect("office question").text, "Other question");
            let blocked = n.queued_lent(ROAD);
            let [before, named] = blocked.as_slice() else { panic!("question and rename: {blocked:?}") };
            let need = before[0].needs.as_ref().expect("blocked tab question");
            assert_eq!((need.what, need.text.as_str()), (Needs::Turn, "Check the total"));
            let asked = Lent { needs: Some(need.clone()), ..blank.clone() };
            assert_eq!(before.as_slice(), [asked.clone(), owner.clone()]);
            assert_eq!(named.as_slice(), [Lent { name: "Receipt".into(), ..asked }, owner.clone()]);
            n.work();
            assert!(n.asked.is_empty());

            if change != Change::Replace {
                n.unlink(ROAD);
            }
            if change == Change::Forget {
                n.act(|desk| desk.forget_computer(ROAD));
                assert_eq!(n.desk.host_on(ROAD), None);
                assert_eq!(n.desk.road_of(to), None);
            } else {
                assert_eq!(n.desk.host_on(ROAD), Some(host));
            }
            let replacement = link(&mut n, ROAD);
            old.closed().await;
            let mut renamed = Lent { name: "Receipt".into(), ..blank.clone() };
            let mut expected = vec![vec![blank.clone(), owner.clone()], vec![renamed.clone(), owner.clone()]];
            if change != Change::Forget {
                // An answer to Chrome before Welcome must not build the retired question again.
                title(&mut n, "Invoice");
                renamed.name = "Invoice".into();
                expected.push(vec![renamed.clone(), owner.clone()]);
            }
            let mut peer = Peer::open(replacement, &hello).await;
            if drain == Drain::Read {
                assert!(n.listen());
                assert_eq!(n.desk.host_on(ROAD), Some(host));
            }
            assert_eq!(n.queued_lent(OTHER), elsewhere);
            assert!(windows::waits_there(&n, there));
            let seen = fence(&mut n, ROAD, to);
            let live = fence(&mut n, OTHER, there);
            writer.send(true).expect("save completed");
            if drain == Drain::Leave {
                // Drive both peers while the UI synchronously closes its real disk.
                let reads = tokio::spawn(async move { tokio::join!(peer.through(seen), office.through(live)) });
                assert!(n.disk.is_some() && n.writing.is_some());
                n.leave();
                let (reports, other_reports) = reads.await.expect("shutdown peer");
                assert_eq!(other_reports, elsewhere);
                assert_eq!(reports, expected, "shutdown sent a stale tab Turn before Seen");
                return;
            }
            n.written(true);
            n.work();
            let reports = peer.through(seen).await;
            assert_eq!(office.through(live).await, elsewhere);
            assert_eq!(reports, expected, "replacement sent a stale tab Turn before Seen");

            if drain == Drain::Unread {
                assert!(n.listen());
            }
            assert_eq!(n.desk.host_on(ROAD), Some(host));
            listed(&mut n, ROAD, 1, rows);
            n.listen();
            windows::turn(&mut n);
            assert!(!windows::waits_there(&n, to));
            assert!(windows::waits_there(&n, there));
            let back = fence(&mut n, ROAD, to);
            n.work();
            assert_eq!(peer.through(back).await, [vec![renamed.clone(), owner.clone()]]);

            handoff(&mut n, &tab, 1, "Sign the receipt");
            title(&mut n, "Paid");
            let paid = fence(&mut n, ROAD, to);
            n.work();
            let fresh = peer.through(paid).await;
            let question = fresh[0][0].needs.as_ref().expect("fresh tab question");
            assert_ne!(question.id, need.id);
            assert_eq!((question.what, question.text.as_str()), (Needs::Turn, "Sign the receipt"));
            renamed.needs = Some(question.clone());
            assert_eq!(
                fresh,
                [vec![renamed.clone(), owner.clone()], vec![Lent { name: "Paid".into(), ..renamed }, owner.clone()]]
            );
            for road in [ROAD, OTHER] {
                n.talks.remove(road).expect("Talk").leave();
            }
            peer.closed().await;
            office.closed().await;
            n.leave();
        }

        #[tokio::test]
        async fn a_saved_address_keeps_a_real_first_question() {
            tokio::time::timeout(Duration::from_secs(15), async {
                let folder = tempfile::tempdir().expect("folder");
                let mut previous = Nova::alone(folder.path().into(), false).expect("previous window");
                let hello = welcome();
                previous.desk.link(ROAD);
                previous.hear(ROAD, vec![hello.clone()]);
                let to = thread(&mut previous, ROAD);
                let host = previous.desk.host_on(ROAD).expect("paired");
                previous.leave();

                let mut n = Nova::alone(folder.path().into(), false).expect("reopened window");
                assert_eq!(n.desk.host_on(ROAD), Some(host));
                assert_eq!(n.desk.road_of(to), Some(ROAD));
                assert!(n.roads().is_empty());
                let (tab, _) = loan_tab(&mut n, to, 1);
                handoff(&mut n, &tab, 1, "First question");
                let queued = n.queued_lent(ROAD);
                let need = queued.last().expect("loan")[0].needs.as_ref().expect("first question");
                assert_eq!((need.what, need.text.as_str()), (Needs::Turn, "First question"));
                let mut peer = Peer::open(link(&mut n, ROAD), &hello).await;
                assert!(n.listen());
                let seen = fence(&mut n, ROAD, to);
                n.work();
                assert_eq!(peer.through(seen).await, queued);
                n.talks.remove(ROAD).expect("Talk").leave();
                peer.closed().await;
                n.leave();
            })
            .await
            .expect("first contact");
        }
    }
}

#[test]
fn a_replacement_never_receives_what_waited_for_the_disk() {
    use nova_model::{HostId, PROTOCOL, StartId};
    let folder = tempfile::tempdir().expect("folder");
    let mut nova = Nova::alone(folder.path().into(), false).expect("window");
    let welcome = |id| Down::Welcome {
        protocol: PROTOCOL,
        host: nova_model::Host {
            id,
            name: "Test".into(),
            system: "test".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        },
        start: StartId::new(),
        nova: ThingId(id.0),
    };
    let a = HostId::new();
    nova.desk.link(HERE);
    nova.hear(HERE, vec![welcome(a)]);
    let page = ThingId::new();
    let thing = nova_model::Thing::new(
        page,
        nova_model::WorkspaceId::new(),
        nova_model::Kind::Terminal { shell: None },
        "shell".into(),
        1,
    );
    nova.desk.hear(HERE, Down::Rows { rev: 1, rows: vec![nova_model::Row::Thing(thing)], anew: true });
    let old = Up::Pages(vec![page]);
    nova.ask_road(HERE, old.clone());
    nova.ask_road("elsewhere", old.clone());
    let waits =
        |n: &Nova, at: &str| n.todo.iter().any(|it| matches!(it, Out::Say { road, up } if road == at && up == &old));
    nova.hear(HERE, vec![welcome(a)]);
    assert!(waits(&nova, HERE));
    nova.hear(HERE, vec![welcome(HostId::new())]);
    assert!(nova.desk.host_of(page.0).is_some());
    nova.ask(page, Up::Close { thing: page });
    assert!(!nova.todo.iter().any(|it| matches!(it, Out::Say { up: Up::Close { thing }, .. } if *thing == page)));
    assert!(!waits(&nova, HERE));
    assert!(waits(&nova, "elsewhere"));
    nova.leave();
}

#[test]
fn a_late_greeting_from_a_discarded_link_cannot_take_its_place_again() {
    let folder = tempfile::tempdir().expect("folder");
    let mut nova = Nova::alone(folder.path().into(), false).expect("window");
    let mut old = None;
    nova.link(HERE, |hear| {
        old = Some(hear);
        Err(std::io::ErrorKind::Interrupted.into())
    });
    nova.link(HERE, |_| Err(std::io::ErrorKind::Interrupted.into()));
    old.expect("old link")(
        Arc::default(),
        vec![Down::Welcome {
            protocol: nova_model::PROTOCOL,
            host: nova_model::Host {
                id: nova_model::HostId::new(),
                name: "Old".into(),
                system: "test".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            },
            start: nova_model::StartId::new(),
            nova: ThingId::new(),
        }],
    );
    nova.listen();
    assert_eq!(nova.desk.computer_at(HERE).expect("road").reach, nova_desk::Reach::Away);
    nova.leave();
}
