//! Real web pages for the window, and an agent's hand on them.
//!
//! `Pages` lives on the window's own thread, takes plain values from the window (`Place`, `Mouse`) and tells it what
//! happens (`News`). An agent asks for two things (`Want`): a look at the page as short text, and a small program that
//! runs against it. What is only true for one system is in `win` and `mac`.

#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code, reason = "only a lent tab is there"))]

pub mod chrome;
mod crosses;
pub mod extension;
mod eyes;
mod far;
pub mod fresh;
mod hand;
#[cfg(target_os = "macos")]
mod icon;
#[cfg(test)]
mod inside_tests;
#[cfg(target_os = "linux")]
mod lin;
mod line;
mod log;
mod look;
#[cfg(target_os = "macos")]
mod mac;
pub mod others;
mod parts;
mod program;
pub mod programs;
mod reads;
mod rests;
mod shut;
#[cfg(target_os = "macos")]
pub mod signins;
mod signs;
mod starts;
mod times;
mod vault;
#[cfg(windows)]
mod win;
mod zip;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

pub use crosses::{Asking, mark, mark_of_one};
pub use far::{Lacks, Part, Wants};
#[cfg(target_os = "linux")]
pub use lin::{Pages, Was, extends, hello_there};
pub use log::Doing;
#[cfg(target_os = "macos")]
pub use mac::{Pages, Was, extends, hears_them_go, hello_there, stays_dark, window_of};
pub use nova_keys::{Keys, PLACE, SystemKeys};
pub use nova_model::{Alone, Undone, origin_of, site_of};
pub use rests::{Free, Memory, alone};
pub use shut::{Shut, Small, Told, shut_in};
pub use signs::{
    Agents, Code, Counts, Form, HELLO, Hello, Logins, ONLY_LOCKED, Offer, Opened, Secret, SignedIn, Stop, Took, closes,
    closings,
};
pub use starts::{Start, scheme};
pub use times::{Load, Spent};
pub use uuid::Uuid;

/// So long it stands over a page that fills the screen whose it is and how one gets out, and the second of these words.
pub const SAYS_WHOSE: Duration = Duration::from_secs(3);
pub const LEAVES: &str = "Press Esc to leave";

/// The first of them. The page could draw any other name there itself.
pub fn fills_the_screen(address: &str) -> String {
    let site = site_of(address).map_or("This page", |_| nova_model::files::parts(address).1);
    format!("{site} fills the screen")
}
#[cfg(all(windows, debug_assertions))]
#[doc(hidden)]
pub use win::{LOSES_THE_END, SAYS_NO, TOLD};
#[cfg(windows)]
pub use win::{Pages, Was, extends, hears_them_go, hello_goes, hello_there};

/// A test hears of each cookie that is about to be written back: its name and what is in it.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub type HearsWrites = Box<dyn Fn(&str, &str)>;
#[cfg(debug_assertions)]
thread_local! {
    #[doc(hidden)]
    pub static WRITES_BACK: std::cell::RefCell<Option<HearsWrites>> = const { std::cell::RefCell::new(None) };
}

#[cfg(all(debug_assertions, any(windows, target_os = "macos")))]
fn writes_back(name: &str, value: &str) {
    WRITES_BACK.with_borrow(|hears| hears.iter().for_each(|it| it(name, value)));
}

/// What lies behind a page before it draws, and where it has not grown as fast as its room: one grey, as the window has it.
static GROUND: AtomicU8 = AtomicU8::new(17);

/// For all pages that open from now on. Those that are there get it with `Pages::has_ground`.
pub fn ground_is(grey: u8) {
    GROUND.store(grey, Ordering::Relaxed);
}

pub fn ground() -> u8 {
    GROUND.load(Ordering::Relaxed)
}

/// The picture in `News::Seen`.
pub fn bytes(jpeg: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(jpeg).unwrap_or_default()
}

/// `address` as the person typed it, when it is one.
pub fn is_address(typed: &str) -> bool {
    hand::address_of(typed).is_ok()
}

/// The size of a page that nobody has in front of them.
pub const OUT_OF_SIGHT: (i32, i32) = (1280, 800);
/// The same for a small page of an answer, which stands in the talk as high as it is.
pub const SMALL_OUT_OF_SIGHT: (i32, i32) = (1440, 1200);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageId(pub u32);

/// How a page stands in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// In the bar on top, or beside a talk that is in sight.
    Open,
    Pinned,
    /// Beside a talk that is out of sight.
    Aside,
}

/// Whose sign-ins a page has. No two of them ever share a cookie, a cache or storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    /// The person's own. It stays signed in.
    Mine,
    /// One account an agent works with.
    Account(Uuid),
}

/// Where the window has room for a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// An `IDCompositionVisual` for the page to be drawn into, and the `IDCompositionDevice` it was made by. On a Mac the
    /// `NSView` that holds the page, and nothing: the view says how large the page is.
    pub visual: *mut std::ffi::c_void,
    pub device: *mut std::ffi::c_void,
    /// Left, top, width, height in the window's client area, in real pixels.
    pub room: [i32; 4],
    /// 1.5 on a screen set to 150%.
    pub scale: f64,
    /// Keep the page's own size and draw it smaller, to watch it.
    pub small: bool,
}

/// A piece of the window's glass over a page. The window's own blur cannot see a page, so the system blurs it below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// Left, top, width, height in the window's client area, in real pixels.
    pub room: [f64; 4],
    /// How round it is, in real pixels.
    pub corner: f64,
    /// From 0 to 1, while it comes and goes.
    pub there: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// What the person's mouse does over a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Move,
    Leave,
    Down(Button),
    Double(Button),
    Up(Button),
    /// Up is positive, 120 for one notch.
    Wheel(i32),
    /// Right is positive.
    WheelAcross(i32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub does: Does,
    /// Real pixels from the page's own corner.
    pub at: (i32, i32),
    /// Buttons that are held now.
    pub held: [bool; 3],
    pub ctrl: bool,
    pub shift: bool,
}

/// How a page is looked at where there is no place for the page itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Watch {
    /// The most a picture may have, in pixels. It keeps the page's shape.
    pub wide: u32,
    pub high: u32,
    /// The least time from one picture to the next.
    pub every: Duration,
}

/// Who has the page. The person takes it from an agent by touching it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Holder {
    #[default]
    Nobody,
    Agent(Uuid),
    Person,
}

/// Why only the person can go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    SignIn,
    Captcha,
    Key,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub words: String,
    /// There is a "no" as well.
    pub choice: bool,
    /// It asks for words, and this is what stands there already.
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    Started,
    /// So much of a hundred is there.
    Comes(u8),
    Done,
    Stopped,
}

/// What a site may only do when the person lets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum May {
    Hear,
    See,
    Place,
    Notify,
    ReadCopied,
    WriteFiles,
    ManyFiles,
    Instruments,
}

/// A page waits for the person's word: may this site do that?
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wish {
    /// `https://example.com`, also when it is only a frame of the page.
    pub origin: String,
    pub what: May,
}

/// What the person gives to an agent out of a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    /// The words they marked.
    Words(String),
    /// A picture in it, as it stands there: a PNG.
    Picture(Vec<u8>),
    /// All of it. An agent reads it by itself.
    Page,
}

/// In the menu over marked words.
pub(crate) const LOOKS: &str = "Search the web for this";

/// What a page tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Ready,
    /// The page cannot be shown, and why.
    Failed(String),
    /// Behind `Failed`: only the proof of who the site is was wrong, so the person can open it all the same.
    Unproven,
    Title(String),
    Address(String),
    /// The site's icon as PNG, or none.
    Icon(Option<Vec<u8>>),
    Loading,
    Loaded {
        ok: bool,
    },
    CanGo {
        back: bool,
        forward: bool,
    },
    Zoom(f64),
    /// Something in it, a video, is to have all the room there is, or not any more.
    Full(bool),
    /// The person asked for a link in a tab. The window can use a tab it has already.
    Link {
        address: String,
        front: bool,
    },
    /// The page asked for a new window. It is there already, in the same profile. The window gives it a place.
    Opened {
        page: PageId,
        address: String,
        behind: bool,
    },
    Download {
        file: PathBuf,
        state: Download,
    },
    /// The person marked these words and wants to find what the web says about them.
    Looks(String),
    /// The person gives this to an agent.
    Gives(Given),
    /// Which match is chosen, counted from 1, and how many there are.
    Found {
        at: u32,
        of: u32,
    },
    /// A load has come to its end, some time after `Loaded`, and so it went.
    Took(Box<Load>),
    /// The page asks something and waits. `None` when that is over.
    Asks(Option<Dialog>),
    /// The site wants what only the person can give. `None` when nothing waits any more. An agent is never asked.
    Wishes(Option<Wish>),
    /// The person pressed something that starts another program. Nothing started yet: see `Pages::starts`.
    Starts(Start),
    /// A page was refused the microphone or the camera and nobody was asked. A Mac that has it shut for Nova says so only
    /// to the page.
    Refused(May),
    /// Who listens or looks there, and with what. Empty when nobody does any more. The engine says when one begins and not
    /// when one stops by itself, so this ends with the page, or with `Pages::lets`.
    Listens(Vec<(String, May)>),
    /// The program that draws the page died. `back`: it is being loaded again.
    Died {
        words: String,
        back: bool,
    },
    /// The person did something in it and it does not answer, or it does again. Loading it again ends what it is at.
    Hangs(bool),
    Asleep(bool),
    /// It was put away and loads again, and now it has drawn itself where one stood on it. Until then `Pages::last` is what one
    /// saw of it.
    Drawn,
    /// Something in it is to be heard, or would be if it was not silenced.
    Sound {
        plays: bool,
        silent: bool,
    },
    /// The page closes itself, as a sign-in does when it is done.
    WantsClose,
    /// It is of an agent and works with its own sign-ins, and the person's store has something of this site, or nothing.
    HasMine(bool),
    /// An extension brings it to the front, on a key of the person's.
    WantsFront,
    /// A chord the window keeps for itself, pressed while the page had the keyboard. A Windows key code.
    Chord {
        key: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    /// The page got the keyboard or lost it. On a Mac also: the person pressed in it, which the window does not hear there.
    Focus(bool),
    /// A pointer shape by its Windows number; 32512 is the arrow.
    Cursor(u32),
    Held(Holder),
    /// Where an agent's pointer is, in the page's own points from its corner. `presses`: it presses there.
    Hand {
        at: [f64; 2],
        presses: bool,
    },
    /// What a watched page looks like now: a JPEG in base64, and how large the page is in its own points.
    Seen {
        jpeg: String,
        size: [f64; 2],
    },
    /// What the agent does there now, for whoever watches its talk. No word that it writes stands in it.
    Does(String),
    /// What it has in front of it, while `Pages::follow` asks for that and whenever that changed: a JPEG in base64 with no
    /// password in it, and how
    /// large that part of the page is in its own points.
    Before {
        jpeg: String,
        size: [f64; 2],
    },
    YourTurn {
        reason: Turn,
        words: String,
    },
    /// A form for signing in stands in the person's own page, or not any more.
    SignIn(Option<Form>),
    /// The person signed in, and their name and password could be kept: `Pages::keep` answers. `None`: not any more.
    Offers(Option<Offer>),
    /// The person is signed in at this address. While all these cookies are there they still are.
    Signed {
        address: String,
        /// The origin where the form stood, when they came in through one that Nova saw.
        door: Option<String>,
        marks: Vec<String>,
    },
    /// The page of an agent works with the person's sign-in, or with its own again.
    AsPerson(bool),
    /// How far the person is where passwords for programs are made. `None`: they are not there, or not any more.
    Makes(Option<Making>),
    /// A page that lies on another computer wants this of it. `Pages::brings` answers, whatever became of it.
    Wants(Wants),
    /// The number of the app called Nova that stands on this page of Slack. It is no secret, and all that is read there.
    App(String),
}

/// Hears what the pages of a window tell it.
pub type Hear = Rc<dyn Fn(PageId, News)>;

/// A key with what is held beside it. A Windows key code. On a Mac the command key counts as Ctrl.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Which chords the window keeps for itself even while a page has the keyboard.
pub type Ours = fn(Chord) -> bool;

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// `all`: also what is not in sight.
    Look { all: bool, picture: bool },
    /// JavaScript with the helpers of `nova-host/src/page.md`. Files for `upload` come only from below `folder`.
    Run { program: String, folder: Option<PathBuf> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub by: Uuid,
    pub want: Want,
    pub limit: Duration,
    /// Nobody sits at this agent: it only reads, and ends with `End::Left` before anything else.
    pub alone: Option<Alone>,
}

/// What stands on the page where one makes a password for a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Making {
    Form,
    /// Nothing to fill in: the maker has none for this person as they sign in now.
    Nothing,
    /// One was made and is there to be taken: `Pages::takes_made`.
    Made,
}

/// How an ask came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// The text says what and why.
    Failed,
    TimeOver,
    /// The person has the page.
    Taken,
    YourTurn,
    /// The person is signed in where the page is, and did not say yet whether this agent may use that: `Pages::may_use`.
    /// Without a text nothing was done at all.
    Signed,
    /// It wants to be signed in there, and the person is asked. Nothing was written so far: `Pages::sign_in_for`.
    SignIn,
    /// Nobody sits at this agent, and this goes further than reading: `Answer::left`.
    Left,
    /// Passwords for programs are made there, and that is the person's alone.
    Maker,
    /// Whoever asked wanted it to end.
    Cut,
    /// The page is closed or its program died.
    Gone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub end: End,
    /// For the agent.
    pub text: String,
    /// What is new in sight, after a program that did something and gave nothing back itself.
    pub now: Option<String>,
    /// PNG in base64.
    pub pictures: Vec<String>,
    /// What the page looked like for the talk, not for the model: a small JPEG in base64.
    pub seen: Option<String>,
    /// With `End::Left`: what it did not do.
    pub left: Option<Undone>,
    /// Whether one signs in on what a picture shows.
    pub sign_in: Option<bool>,
    /// The pages of the web that it read, in their order.
    pub read: Vec<nova_model::sources::Seen>,
}
