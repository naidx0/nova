//! "Set up this computer": a small glass with all that one can bring here, which stays open while it comes. A browser is one
//! "Set up this computer": a small glass with all that one can bring here, which stays open while it comes. A browser is one
//! line: one press reads what it has and brings it, and the line says what came. Nothing is read before that press. Passwords
//! come over a file that the person saves in that browser themselves. On a Mac they can come straight out of it, with the
//! sign-ins, when the person turned that on: see `sign_ins.rs`. Without it Nova opens none of the stores of a browser.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

use nova_desk::carry::Next;
use nova_desk::{Over, Show};
use nova_model::ThingId;
use nova_pages::fresh::{self, Fresh};
use nova_pages::origin_of;
use nova_pages::others::{Other, Page, from_file, others};
use serde::{Deserialize, Serialize};
use stencil_ui::gfx::{ImageData, ImageFormat};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::brings::{self, bin, chooses, count};
#[cfg(target_os = "macos")]
use super::sign_ins;
use super::{Pixels, crossing, icon, seen, signed, web};
use crate::areas::Area;
use crate::control::{carries, connect};
use crate::devices;
use crate::float::{Ask, Under};
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::rove;
use crate::signs::boxed::{Of, boxed, theirs};
use crate::start::Icon;

pub const NAME: &str = "Set up this computer";
/// In the settings, where the rest stands around it.
const SHORT: &str = "Bring over from a browser";
/// So many dots a side has the sign of a program: enough on a fine screen with large words.
const SIDE: u32 = 48;
/// Between it and what was pressed, the edge of the window, and its own line on both sides.
const AROUND: f32 = 14.0;
/// A line, and what is around all of them. As in pages.css.
const LINE: f32 = 32.0;
const REST: f32 = 21.0;
/// As `.set-up` in pages.css.
const WIDE: f32 = 380.0;
/// Between two looks for a new file.
const LOOKS: Duration = Duration::from_millis(if cfg!(test) { 30 } else { 700 });
/// The file that still lies there with all passwords in it, until it is thrown away or the person keeps it.
pub(super) const LEFT: &str = "passwords-file";

/// What each calls the page on which it saves passwords into a file, and the button there. None opens it when another program
/// asks for it, so the address is copied as well.
fn saves(browser: &str) -> Option<(&'static str, &'static str)> {
    Some(match browser {
        "Chrome" => ("chrome://password-manager/settings", "Download file"),
        "Brave" => ("brave://password-manager/settings", "Download file"),
        "Arc" => ("arc://password-manager/settings", "Download file"),
        "Edge" => ("edge://wallet/passwords", "Export passwords"),
        _ => return None,
    })
}

/// Of one browser or of several. The same page in two of them is one.
#[derive(Clone, Debug, Default, PartialEq)]
struct Many {
    marked: HashSet<String>,
    sites: HashSet<String>,
    /// Something of it could not be read.
    missed: bool,
}

impl Many {
    fn of(all: &[Page], missed: bool) -> Self {
        let (marked, used): (Vec<_>, Vec<_>) = all.iter().partition(|it| it.folder.is_some());
        let sites = used.iter().filter_map(|it| origin_of(&it.address)).collect();
        Self { marked: marked.iter().map(|it| it.address.clone()).collect(), sites, missed }
    }

    fn and(mut self, other: &Self) -> Self {
        self.marked.extend(other.marked.iter().cloned());
        self.sites.extend(other.sites.iter().cloned());
        self.missed |= other.missed;
        self
    }

    fn says(&self) -> String {
        let all = [(self.marked.len(), "bookmarks"), (self.sites.len(), "sites")];
        let all: Vec<_> = all.into_iter().filter(|it| it.0 > 0).map(|(many, what)| count(many, what)).collect();
        if all.is_empty() { "Nothing there".into() } else { all.join(", ") }
    }
}

#[derive(Default)]
enum Is {
    #[default]
    Rests,
    Reads,
    Came(Many),
    Wrong(String),
}

pub(super) struct Browser {
    is: Is,
    pub other: Other,
    program: PathBuf,
    /// None until somebody looked, and then none for one without a sign.
    sign: Option<Option<Pixels>>,
}

#[derive(Default)]
pub(super) enum Keys {
    #[default]
    Rests,
    /// Until it is known what lies in the folder already.
    Begins,
    Waits {
        /// Nova sees what comes into the folder.
        sees: bool,
        came: Option<fresh::Came>,
    },
    Takes,
    /// So many, and out of which browser. The file is there as long as `Brings::left` says so.
    Came(usize, Option<&'static str>),
    Wrong(String),
    /// Without a file.
    #[cfg(target_os = "macos")]
    Straight(sign_ins::Is),
}

impl Keys {
    fn comes(&self) -> bool {
        match self {
            Keys::Takes => true,
            #[cfg(target_os = "macos")]
            Keys::Straight(it) => matches!(it, sign_ins::Is::Comes),
            _ => false,
        }
    }

    /// It came or comes now. All else goes with the glass.
    fn stays(&self) -> bool {
        match self {
            Keys::Takes | Keys::Came(..) => true,
            #[cfg(target_os = "macos")]
            Keys::Straight(it) => matches!(it, sign_ins::Is::Comes | sign_ins::Is::Came(_)),
            _ => false,
        }
    }
}

#[derive(Default)]
pub(super) struct SetUp {
    browsers: Vec<Browser>,
    pub keys: Keys,
    /// Which of them the passwords come from.
    from: usize,
    /// It lives as long as somebody waits for a file or for the system: the line is open, and the glass that it stands in.
    pub waits: Option<Arc<()>>,
    /// The glass that is open.
    open: Weak<()>,
    /// A question stands in its place, and this is where it stood: it is back when that is answered.
    back: Option<(String, bool)>,
    stood: bool,
    /// It opened where no site stood yet. The first ones come when it is closed, so that nothing moves under the pointer.
    bare: bool,
}

pub(super) fn mine(nova: &mut Nova) -> &mut SetUp {
    &mut web(nova).brings.set_up
}

pub(super) fn its(nova: &Nova) -> &SetUp {
    &seen(nova).brings.set_up
}

/// Passwords and sign-ins come straight out of a browser: on a Mac, and when the person turned it on.
pub(super) fn straight(nova: &Nova) -> bool {
    cfg!(target_os = "macos") && nova.desk.brings_sign_ins()
}

pub(super) fn is_open(nova: &Nova) -> bool {
    its(nova).open.strong_count() > 0
}

/// Sites came, and they wait until this is closed.
pub(super) fn holds_sites(nova: &Nova) -> bool {
    is_open(nova) && its(nova).bare
}

/// Nobody asks for a password or a sign-in.
#[cfg(all(test, target_os = "macos"))]
pub(super) fn rests(nova: &Nova) -> bool {
    matches!(its(nova).keys, Keys::Rests)
}

/// Nova looks into the folder of downloads now.
#[cfg(test)]
pub(super) fn waits(nova: &Nova) -> bool {
    is_open(nova) && its(nova).waits.is_some()
}

/// Which browsers are here. Of each only whether it is there: nothing of it is read. Beside the window, for the disk can be
/// slow, and the line of each comes when that is known.
pub fn finds(nova: &mut Nova) {
    let Some(home) = brings::home(nova) else { return };
    let post = nova.post();
    std::thread::spawn(move || {
        let here = are_here(&home);
        post.send(move |n: &mut Nova| stand(n, here));
    });
}

/// The one that the person uses comes first, and Edge last: it is on every Windows, whoever uses it or not.
fn are_here(home: &std::path::Path) -> Vec<(PathBuf, Other)> {
    let mut all: Vec<_> = others(home).into_iter().filter_map(|it| Some((program(home, it.name)?, it))).collect();
    let usual = usual(home).unwrap_or_default();
    let by_itself = |name: &str| !cfg!(target_os = "macos") && name == "Edge";
    all.sort_by_key(|it| (!usual.contains(it.1.name), by_itself(it.1.name)));
    all
}

fn usual(_home: &std::path::Path) -> Option<String> {
    #[cfg(test)]
    return std::fs::read_to_string(_home.join("programs/usual")).ok();
    #[cfg(not(test))]
    nova_pages::programs::usual()
}

fn stand(nova: &mut Nova, here: Vec<(PathBuf, Other)>) {
    let same = its(nova).browsers.iter().map(|it| (&it.program, &it.other)).eq(here.iter().map(|it| (&it.0, &it.1)));
    if same {
        return;
    }
    let all = mine(nova);
    let mut was = std::mem::take(&mut all.browsers);
    // What came, and what is read now, still stands there.
    all.browsers = here
        .into_iter()
        .map(|(program, other)| match was.iter().position(|it| it.other == other && it.program == program) {
            Some(at) => was.swap_remove(at),
            None => Browser { is: Is::Rests, other, program, sign: None },
        })
        .collect();
    looks_for_signs(nova);
}

/// Their names, in one order.
pub fn here(nova: &Nova) -> impl Iterator<Item = &'static str> {
    its(nova).browsers.iter().map(|it| it.other.name)
}

/// Passwords come out of one of them that Nova knows the page of.
pub fn has_passwords(nova: &Nova) -> bool {
    here(nova).any(|it| saves(it).is_some())
}

pub fn reads(nova: &Nova) -> bool {
    its(nova).reads()
}

/// One of them has a sign that could be read out of its program.
pub fn has_signs(nova: &Nova) -> bool {
    its(nova).browsers.iter().any(|it| matches!(it.sign, Some(Some(_))))
}

/// How it went with this one, since Nova began.
#[derive(Clone, Copy, PartialEq)]
pub enum Went<'a> {
    Nothing,
    Came,
    Wrong(&'a str),
}

pub fn went<'a>(nova: &'a Nova, name: &str) -> Went<'a> {
    match its(nova).browsers.iter().find(|it| it.other.name == name).map(|it| &it.is) {
        Some(Is::Came(_)) => Went::Came,
        Some(Is::Wrong(why)) => Went::Wrong(why),
        _ => Went::Nothing,
    }
}

/// Every browser that is here gave what it has, and be it nothing.
pub fn has_all(nova: &Nova) -> bool {
    its(nova).came().is_some() && here(nova).next().is_some()
}

/// What comes over, in a few words: that it does, or what came.
pub fn sum(nova: &Nova) -> Option<String> {
    let all = &its(nova).browsers;
    if its(nova).reads() {
        return Some("Bookmarks come over".into());
    }
    if let Some(it) = all.iter().find(|it| matches!(it.is, Is::Wrong(_))) {
        return Some(format!("{} did not come over", it.other.name));
    }
    let came = all.iter().filter_map(|it| if let Is::Came(many) = &it.is { Some(many) } else { None });
    Some(came.cloned().reduce(|all, it| all.and(&it))?.says())
}

pub fn sign_at(doc: &mut Document, at: NodeId, nova: &Nova, name: &str) -> NodeId {
    match its(nova).browsers.iter().find(|it| it.other.name == name) {
        Some(it) => sign(doc, at, it),
        None => theirs(doc, at, |doc, at| ui!(retain doc, at => <i></i>)),
    }
}

/// The glass under this button, and in it the way to the passwords of a browser, which goes over a file.
pub fn passwords_from(nova: &mut Nova, under: &str) {
    open(nova, under, true);
    if its(nova).waits.is_none() {
        asks(nova);
    }
}

/// Under what was pressed. `short`: only what comes out of a browser.
pub(super) fn open(nova: &mut Nova, under: &str, short: bool) {
    let here = brings::home(nova).map(|home| are_here(&home)).unwrap_or_default();
    stand(nova, here);
    let bare = !super::places::has_any(nova);
    let all = mine(nova);
    all.bare = bare;
    all.shuts();
    let alive = Arc::new(());
    all.open = Arc::downgrade(&alive);
    let name = if short { SHORT } else { NAME };
    // In the settings it ends where its button ends, so it stays over them.
    let (pressed, id) = (under.to_owned(), under.to_owned());
    let under =
        if nova.desk.over() == Over::Settings { Under::Row { pressed, wide: WIDE } } else { Under::Below(pressed) };
    nova.sheet_over(under, name, move |_, at, _| {
        Box::new(Glass { at, under: id.clone(), least: None, short, first: true, _alive: alive.clone() })
    });
}

fn program(_home: &std::path::Path, name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    return Some(_home.join("programs").join(name)).filter(|it| it.exists());
    #[cfg(not(test))]
    nova_pages::programs::place(name)
}

fn sign_of(program: &std::path::Path) -> Option<Pixels> {
    #[cfg(test)]
    let (side, bytes) =
        std::fs::read(program).ok().map(|it| ((it.len() as u32 / 4).isqrt(), it)).filter(|it| it.0 > 0)?;
    #[cfg(not(test))]
    let nova_pages::programs::Sign { side, dots: bytes } = nova_pages::programs::sign(program, SIDE)?;
    Some(Pixels(Arc::new(ImageData { width: side, height: side, format: ImageFormat::Rgba8Premul, bytes })))
}

/// It takes a moment to read one out of a program.
fn looks_for_signs(nova: &mut Nova) {
    let all: Vec<_> = its(nova).browsers.iter().filter(|it| it.sign.is_none()).map(|it| it.program.clone()).collect();
    if all.is_empty() {
        return;
    }
    let post = nova.post();
    std::thread::spawn(move || {
        for program in all {
            let sign = sign_of(&program);
            post.send(move |n: &mut Nova| {
                mine(n)
                    .browsers
                    .iter_mut()
                    .filter(|it| it.program == program)
                    .for_each(|it| it.sign = Some(sign.clone()));
            });
        }
    });
}

impl SetUp {
    /// Nobody waits any more.
    fn shuts(&mut self) {
        self.waits = None;
        if !self.keys.stays() {
            self.keys = Keys::Rests;
        }
    }

    pub fn several(&self) -> bool {
        self.browsers.len() > 1
    }

    /// The one whose passwords the line is about.
    pub fn from(&self) -> Option<&Browser> {
        self.browsers.get(self.from).or(self.browsers.first())
    }

    /// The line is open, and it goes on with this browser. Whether it was another one.
    pub fn turns_to(&mut self, at: usize) -> bool {
        let turns = self.from != at;
        if turns {
            self.shuts();
            self.from = at;
        }
        turns
    }

    fn of(&mut self, name: &str) -> Option<&mut Browser> {
        self.browsers.iter_mut().find(|it| it.other.name == name)
    }

    /// What came, once it came out of all of them.
    fn came(&self) -> Option<Many> {
        let came = self.browsers.iter().map(|it| if let Is::Came(many) = &it.is { Some(many) } else { None });
        came.collect::<Option<Vec<_>>>().map(|all| all.into_iter().fold(Many::default(), Many::and))
    }

    fn reads(&self) -> bool {
        self.browsers.iter().any(|it| matches!(it.is, Is::Reads))
    }
}

/// A press on the line of a browser: it reads what is there and keeps it, also when the glass is closed meanwhile.
pub fn takes(nova: &mut Nova, name: &'static str) {
    let Some(it) = mine(nova).of(name) else { return };
    if matches!(std::mem::replace(&mut it.is, Is::Reads), Is::Reads) {
        return;
    }
    let (from, post) = (it.other.clone(), nova.post());
    std::thread::spawn(move || {
        let got = from.brings();
        post.send(move |n: &mut Nova| {
            let (is, pages) = match got {
                Ok((pages, missed)) => (Is::Came(Many::of(&pages, missed)), Some(pages)),
                Err(why) => (Is::Wrong(why), None),
            };
            if let Some(it) = mine(n).of(name) {
                it.is = is;
            }
            brings::misses(n, name, pages.is_none());
            if let Some(pages) = pages {
                brings::pages(n, pages);
            }
            // The one question that is left, where the person looks at its line. Nothing else opens it.
            if is_open(n) && its(n).came().is_some() && straight(n) && matches!(its(n).keys, Keys::Rests) {
                asks(n);
            }
        });
    });
}

/// The same for all of them that did not come so far, and once all did for all again.
pub fn takes_all(nova: &mut Nova) {
    if its(nova).reads() {
        return;
    }
    let again = its(nova).came().is_some();
    let next = |it: &&Browser| again || !matches!(it.is, Is::Came(_));
    let all: Vec<_> = its(nova).browsers.iter().filter(next).map(|it| it.other.name).collect();
    all.into_iter().for_each(|name| takes(nova, name));
}

/// The line of the passwords opens, or shuts. While they come in it does neither.
pub(super) fn asks(nova: &mut Nova) {
    if its(nova).keys.comes() {
        return;
    }
    if its(nova).waits.is_some() {
        return mine(nova).shuts();
    }
    #[cfg(target_os = "macos")]
    if straight(nova) && its(nova).from().is_some() {
        return sign_ins::asks(nova);
    }
    by_file(nova);
}

/// With it opens the page of the browser on which one saves them.
pub(super) fn by_file(nova: &mut Nova) {
    let Some(it) = its(nova).from() else { return chooses(nova) };
    let (name, program) = (it.other.name, it.program.clone());
    let Some((address, _)) = saves(name) else { return chooses(nova) };
    let alive = Arc::new(());
    let (waits, glass, post) = (Arc::downgrade(&alive), its(nova).open.clone(), nova.post());
    #[cfg(test)]
    let folder = seen(nova).brings.downloads.clone();
    let all = mine(nova);
    (all.keys, all.waits) = (Keys::Begins, Some(alive));
    std::thread::spawn(move || {
        let goes_on = || waits.strong_count() > 0 && glass.strong_count() > 0;
        #[cfg(not(test))]
        let folder = fresh::folder();
        // On a Mac the system may ask the person here, and it waits for them. So the browser comes after it.
        let mut looks = folder.and_then(|it| Fresh::from_now(&it));
        if !goes_on() {
            return;
        }
        let (sees, still) = (looks.is_some(), waits.clone());
        post.send(move |n: &mut Nova| {
            if still.strong_count() > 0 {
                mine(n).keys = Keys::Waits { sees, came: None };
                n.copy(address.into());
                goes_to(n, name, program, address);
            }
        });
        while let Some(it) = looks.as_mut().filter(|it| goes_on() && !it.is_over()) {
            if let Some(it) = it.looks() {
                let still = waits.clone();
                post.send(move |n: &mut Nova| {
                    if still.strong_count() > 0
                        && let Keys::Waits { came, .. } = &mut mine(n).keys
                    {
                        *came = Some(it);
                    }
                });
            }
            std::thread::sleep(LOOKS);
        }
        // Ten minutes went by. The person still can choose the file.
        if goes_on() && sees {
            post.send(move |n: &mut Nova| {
                if waits.strong_count() > 0
                    && let Keys::Waits { sees, .. } = &mut mine(n).keys
                {
                    *sees = false;
                }
            });
        }
    });
}

fn goes_to(nova: &mut Nova, name: &'static str, program: PathBuf, address: &'static str) {
    #[cfg(test)]
    {
        drop(program);
        web(nova).brings.opened.push((name, address));
    }
    #[cfg(not(test))]
    {
        let post = nova.post();
        std::thread::spawn(move || {
            if nova_pages::programs::opens(&program, address).is_err() {
                post.send(move |n: &mut Nova| n.tell(format!("{name} did not open. The address is copied")));
            }
        });
    }
}

/// One of several browsers, while the line is open.
fn asks_of(nova: &mut Nova, at: usize) {
    if mine(nova).turns_to(at) {
        by_file(nova);
    }
}

/// The file that Nova saw. Only this press takes it.
fn takes_file(nova: &mut Nova) {
    let from = its(nova).from().map(|it| it.other.name);
    let all = mine(nova);
    let Keys::Waits { came: Some(it), .. } = &all.keys else { return };
    let file = it.file.clone();
    (all.keys, all.waits) = (Keys::Takes, None);
    let post = nova.post();
    std::thread::spawn(move || {
        let left = Left::of(&file);
        let got = from_file(&file).map(|it| it.logins.map_or(vec![], |it| it.0));
        post.send(move |n: &mut Nova| match got {
            Err(why) => mine(n).keys = Keys::Wrong(why),
            Ok(all) if all.is_empty() => mine(n).keys = Keys::Wrong("There are no passwords in that file.".into()),
            Ok(all) => {
                signed::opens(n, move |n, opened| match opened {
                    Err(why) => mine(n).keys = Keys::Wrong(why),
                    Ok(()) => signed::takes_in(n, all, move |n, took| match took {
                        Err(why) => mine(n).keys = Keys::Wrong(why),
                        Ok(took) => {
                            brings::done(n);
                            came(n, took.new.len(), from);
                            // What is nowhere else is not thrown away.
                            let all = !brings::not_all(n, &took);
                            stays(n, left.filter(|_| all));
                        }
                    }),
                });
            }
        });
    });
}

/// So many passwords are here now.
pub(super) fn came(nova: &mut Nova, many: usize, from: Option<&'static str>) {
    let all = mine(nova);
    (all.keys, all.waits) = (Keys::Came(many, from), None);
}

/// A file with passwords that lies where anybody at this computer can read it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct Left {
    file: PathBuf,
    long: u64,
    written: SystemTime,
}

impl Left {
    fn of(file: &std::path::Path) -> Option<Self> {
        let about = std::fs::symlink_metadata(file).ok().filter(std::fs::Metadata::is_file)?;
        Some(Self { file: file.into(), long: about.len(), written: about.modified().ok()? })
    }

    /// It is there, and nobody put another one in its place.
    fn is_there(&self) -> bool {
        Self::of(&self.file).as_ref() == Some(self)
    }

    fn name(&self) -> String {
        brings::name(&self.file)
    }
}

/// It is asked about now, and at each start until it is gone or the person keeps it.
fn stays(nova: &mut Nova, left: Option<Left>) {
    nova.keep(LEFT, left.as_ref().and_then(|it| serde_json::to_vec(it).ok()));
    web(nova).brings.left = left;
}

fn throws(nova: &mut Nova) {
    let left = web(nova).brings.left.take();
    stays(nova, None);
    if let Some(left) = left.filter(Left::is_there) {
        brings::throws(nova, &left.file);
    }
}

/// Before each picture.
pub(super) fn turn(nova: &mut Nova) {
    let open = is_open(nova);
    if its(nova).stood != open {
        let all = mine(nova);
        all.stood = open;
        if !open {
            all.shuts();
        }
    }
    if its(nova).back.is_some()
        && !nova.asks_something()
        && let Some((under, short)) = mine(nova).back.take()
    {
        self::open(nova, &under, short);
    }
    asks_about_the_file(nova);
}

/// Once, soon after Nova started.
fn asks_about_the_file(nova: &mut Nova) {
    if seen(nova).brings.left_before.is_none() {
        return;
    }
    let Some(left) = web(nova).brings.left_before.take() else { return };
    let post = nova.post();
    std::thread::spawn(move || {
        let there = left.is_there();
        post.send(move |n: &mut Nova| {
            stays(n, Some(left.clone()).filter(|_| there));
            if there {
                n.yes_or_no(Ask {
                    sign: Icon::Key,
                    title: concat!("Move the file with your passwords to the ", bin!(), "?").into(),
                    line: format!("{} is still there. Anybody at this computer can read it.", left.name()),
                    yes: "Move it",
                    no: Some(("Keep it", Rc::new(|n| stays(n, None)))),
                    by_itself: true,
                    does: Box::new(|n, yes| {
                        throws(n);
                        yes.ends(n, Ok(()));
                    }),
                    ..Ask::default()
                });
            }
        });
    });
}

/// What stands at the end of a line.
pub(super) enum End {
    Says(String),
    /// Under the name, and at the end what the next press does.
    More(Vec<String>, &'static str),
    Works(&'static str),
    Tick(String, Option<String>),
}

struct Glass {
    at: NodeId,
    /// What was pressed for it.
    under: String,
    /// Its lines as they are at first need so much.
    least: Option<f32>,
    short: bool,
    first: bool,
    _alive: Arc<()>,
}

const MISSED: &str = "Not all could be read. Close it and try again";
const AGAIN: &str = "Sites ask you to sign in again";

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let first = std::mem::take(&mut self.first);
        let carries = news.any(|show| matches!(show, Show::Control));
        if !first && !carries && !news.own::<super::Web>() && !news.own::<crossing::Crossing>() {
            return;
        }
        let (all, short, node) = (its(nova), self.short, self.at);
        let several = all.several();
        let sessions = if short { vec![] } else { devices::sessions(nova) };
        let over = if short { vec![] } else { carries::lines(nova) };
        ui!(retain doc, node =>
            <div class="set-up scrolls" on:keydown={move |doc: &mut Document, ev: &mut Event| {
                rove::along(doc, ev, node, "button:not([disabled])", [&[Key::Up], &[Key::Down]]);
            }}>
                for (n, it) in over.iter().enumerate(), key = (it.road.clone(), it.passwords) {
                    <div class="set-more">if it.chooses { {|doc: &mut Document, at| offers(doc, at, n, it, &self.under, short)} } else { {|doc: &mut Document, at| from_there(doc, at, n, it)} }</div>
                }
                if !over.is_empty() { <div class="set-apart"></div> }
                if several { <div class="set-more">{|doc: &mut Document, at| everything(doc, at, nova)}</div> }
                for it in all.browsers.iter(), key = it.other.name { <div class="set-more">{|doc: &mut Document, at| one(doc, at, nova, it, several && all.came().is_some())}</div> }
                {|doc: &mut Document, at| passwords(doc, at, nova)}
                <div class="set-more">{|doc: &mut Document, at| row(doc, at, "set-file", |doc, at| boxed(doc, at, Of::Files, Icon::FileText), "A file", End::Says("Bookmarks or passwords".into()), chooses)}</div>
                if !short {
                    <div class="set-more">{|doc: &mut Document, at| row(doc, at, "set-sessions", |doc, at| boxed(doc, at, Of::Agents, Icon::ArrowDown), crate::left::bring::NAME, End::Says("From other programs".into()), crate::left::bring::open_alone)}</div>
                    <div class="set-apart"></div>
                    for (n, (sign, name, does)) in sessions.into_iter().enumerate(), key = name.clone() {
                        <div class="set-more">{|doc: &mut Document, at| {
                            let does = does.clone();
                            row(doc, at, &format!("set-session-{n}"), |doc, at| boxed(doc, at, Of::Computers, sign), &name, End::Says(String::new()), move |n| leaves(n, |n| does(n)))
                        }}</div>
                    }
                    <div class="set-more">{|doc: &mut Document, at| row(doc, at, "set-computer", |doc, at| boxed(doc, at, Of::Computers, marks::computer(Default::default())), "Another computer", End::Says(String::new()), |n| leaves(n, devices::join))}</div>
                    <div class="set-more">{|doc: &mut Document, at| row(doc, at, "set-service", |doc, at| boxed(doc, at, Of::Web, Icon::Plug), "A service", End::Says(String::new()), |n| leaves(n, connect::begin))}</div>
                    <div class="set-more">{|doc: &mut Document, at| row(doc, at, "set-plugin", |doc, at| boxed(doc, at, Of::Agents, Icon::Folder), "A plugin", End::Says("From a folder".into()), |n| leaves(n, connect::plugin_folder))}</div>
                }
            </div>
        );
        if first && let Some(first) = doc.query_all_in(node, "button").ok().and_then(|it| it.first().copied()) {
            doc.focus(first);
        }
    }

    /// It gets higher while it is open, and never goes over to the other side of what was pressed for that: then its lines
    /// would run away under the pointer. What has no room rolls.
    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let Some(from) = doc.get_element_by_id(&self.under).map(|it| doc.rect(it).raw()) else { return };
        let larger = nova.larger();
        let below = (doc.viewport.h - from.y - from.h) / larger - AROUND;
        let least = *self.least.get_or_insert_with(|| {
            doc.query_all_in(self.at, ".set-more").map_or(0.0, |it| it.len() as f32 * LINE + REST)
        });
        let room = if below >= least { below } else { below.max(from.y / larger - AROUND) };
        let all = doc.query_all_in(self.at, ".set-up").ok().and_then(|it| it.first().copied());
        if let Some(it) = all {
            doc.style(it).var("--room", &format!("{}px", room.floor()));
        }
    }
}

fn leaves(nova: &mut Nova, does: impl FnOnce(&mut Nova)) {
    nova.shut_over();
    does(nova);
}

pub(super) fn row(
    doc: &mut Document,
    at: NodeId,
    id: &str,
    sign: impl Fn(&mut Document, NodeId) -> NodeId,
    name: &str,
    end: End,
    does: impl Fn(&mut Nova) + 'static,
) -> NodeId {
    let works = matches!(end, End::Works(_));
    let (under, says, next, tick) = match end {
        End::Says(says) => (vec![], says, None, false),
        End::More(under, next) => (under, String::new(), Some(next), false),
        End::Works(says) => (vec![], says.into(), None, false),
        End::Tick(says, more) => (more.into_iter().collect(), says, None, true),
    };
    ui!(retain doc, at =>
        <button id={id} class="row set-line" class:tall={!under.is_empty()} aria-busy={works.to_string()} on:click={press(does)}>
            <i class="set-sign">{|doc: &mut Document, at| sign(doc, at)}</i>
            <span class="set-words"><span class="set-name fades">{name}</span>for (n, it) in under.iter().enumerate(), key = n { <span class="set-under">{it}</span> }</span>
            <span class="set-says" aria-live="polite">{says}</span>
            if let Some(next) = next { <span class="act set-next">{next}</span> }
            if tick { <span class="set-tick"><i:check/></span> }
        </button>
    )
}

/// What one has to know about what came.
fn more_of(nova: &Nova, many: &Many) -> Option<String> {
    if many.missed { Some(MISSED.into()) } else { (!straight(nova)).then(|| AGAIN.into()) }
}

fn everything(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = its(nova);
    let names: Vec<_> = all.browsers.iter().map(|it| it.other.name).collect();
    let names = match &names[..] {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => String::new(),
    };
    let end = match all.came() {
        Some(many) => End::Tick(many.says(), more_of(nova, &many)),
        None if all.reads() => End::Works("Comes in"),
        None => End::Says(names),
    };
    row(doc, at, "set-all", |doc, at| boxed(doc, at, Of::Web, Icon::ArrowDown), "Bring over everything", end, takes_all)
}

/// Something is new on another computer. One press brings it, and one shows all of it first, so the line itself is no press.
fn offers(doc: &mut Document, at: NodeId, n: usize, it: &carries::Line, under: &str, short: bool) -> NodeId {
    let (road, back) = (it.road.clone(), (under.to_owned(), short));
    let chooses = move |n: &mut Nova| {
        carries::chooses(n, &road);
        if n.asks_something() {
            mine(n).back = Some(back.clone());
        }
    };
    ui!(retain doc, at =>
        <div class="row set-line set-two tall">
            <i class="set-sign">{|doc: &mut Document, at| boxed(doc, at, Of::Computers, marks::computer(it.made))}</i>
            <span class="set-words"><span class="set-name fades">{format!("From {}", it.name)}</span><span class="set-under" aria-live="polite">{&it.says}</span></span>
            <button id={format!("set-choose-{n}")} class="act bare" on:click={press(chooses)}>"Choose"</button>
            if let Some(does) = it.next { <button id={format!("set-over-{n}")} class="act set-next" on:click={press({ let road = it.road.clone(); move |n| carries::goes(n, &road, does) })}>{does.says()}</button> }
        </div>
    )
}

/// What came from another computer of the person, and what is on its way.
fn from_there(doc: &mut Document, at: NodeId, n: usize, it: &carries::Line) -> NodeId {
    // The whole line is the press here. So what came only stands there, and is taken back where a button says it.
    let next = it.next.filter(|next| *next != carries::Does::Things(Next::Back));
    let end = match next {
        Some(next) => End::More(vec![it.says.clone()], next.says()),
        None if it.came => End::Tick(it.says.clone(), None),
        None if it.works => End::Works("Comes in"),
        None => End::Says(it.says.clone()),
    };
    let (road, does) = (it.road.clone(), next.or(it.old.then_some(carries::Does::Passwords(""))));
    let sign = |doc: &mut Document, at| boxed(doc, at, Of::Computers, marks::computer(it.made));
    row(doc, at, &format!("set-over-{n}"), sign, &format!("From {}", it.name), end, move |n| {
        if let Some(does) = does {
            carries::goes(n, &road, does);
        }
    })
}

/// The one that its program has. Nothing stands in for one that is not there or cannot be read.
fn sign(doc: &mut Document, at: NodeId, it: &Browser) -> NodeId {
    theirs(doc, at, |doc, at| {
        let node = ui!(retain doc, at => <i class:site-mark={matches!(it.sign, Some(Some(_)))}></i>);
        if let Some(Some(sign)) = &it.sign {
            icon::shows_free(doc, node, sign);
        }
        node
    })
}

/// `together`: the line over them says for all what one has to know.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, it: &Browser, together: bool) -> NodeId {
    let name = it.other.name;
    let end = match &it.is {
        Is::Rests => End::Says("Bookmarks and sites".into()),
        Is::Reads => End::Works("Comes in"),
        Is::Came(many) => End::Tick(many.says(), more_of(nova, many).filter(|_| many.missed || !together)),
        Is::Wrong(why) => End::More(vec![why.clone()], "Try again"),
    };
    let id = format!("set-{}", name.to_lowercase());
    row(doc, at, &id, |doc, at| sign(doc, at, it), name, end, move |n| takes(n, name))
}

/// Of which browser, where there are several.
pub(super) fn which(doc: &mut Document, at: NodeId, all: &SetUp, does: fn(&mut Nova, usize)) -> NodeId {
    let names = all.browsers.iter().map(|it| it.other.name).enumerate();
    let each = names.map(|(n, it)| (format!("set-from-{it}"), it.to_owned(), n));
    rove::several(doc, at, "Which browser", "several set-from", each, all.from.min(all.browsers.len() - 1), does)
}

fn passwords(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    #[cfg(target_os = "macos")]
    if let Some(line) = sign_ins::line(doc, at, nova) {
        return line;
    }
    let all = its(nova);
    let from = all.from().map(|it| it.other.name);
    let end = match &all.keys {
        Keys::Takes => End::Works("Comes in"),
        Keys::Came(0, _) => End::Tick("They were here already".into(), None),
        Keys::Came(many, Some(from)) => End::Tick(format!("{}from {from}", count(*many, "")), None),
        Keys::Came(many, None) => End::Tick(count(*many, "passwords"), None),
        Keys::Wrong(why) => End::More(vec![why.clone()], "Try again"),
        _ => End::Says(from.map_or_else(|| "From a file".into(), |it| format!("Opens {it}"))),
    };
    let left = seen(nova).brings.left.as_ref().filter(|_| matches!(all.keys, Keys::Came(..)));
    let open = matches!(all.keys, Keys::Waits { .. }) || left.is_some();
    let (_, does) = from.and_then(saves).unwrap_or_default();
    let from = from.unwrap_or_default();
    ui!(retain doc, at =>
        <div class="set-more">
            {|doc: &mut Document, at| row(doc, at, "set-passwords", |doc, at| boxed(doc, at, Of::Keys, Icon::Key), "Passwords", end, asks)}
            if open {
                <div id="set-passwords-part" class="set-part">
                    if let Keys::Waits { sees, came } = &all.keys {
                        if let Some(came) = came {
                            <p class="set-found"><b>{count(came.many, "passwords")}</b><span class="set-under">{brings::name(&came.file)}</span></p>
                            <div class="set-ways"><button id="set-bring" class="act main" on:click={press(takes_file)}>"Bring in"</button></div>
                        } else {
                            if all.several() { {|doc: &mut Document, at| which(doc, at, all, asks_of)} }
                            <ol class="set-steps">
                                <li>{format!("Paste the address in {from}. It is copied")}</li>
                                <li>{format!("Press \"{does}\" there")}</li>
                                <li>{if *sees { "Nova sees the file and asks you" } else { "Choose the file here" }}</li>
                            </ol>
                            <div class="set-ways"><button id="set-choose" class="act" class:bare={*sees} on:click={press(chooses)}>"Choose the file"</button></div>
                        }
                    }
                    if let Some(left) = left {
                        <p class="set-found"><b>"The file is still there"</b><span class="set-under">{format!("Anybody at this computer can read it: {}", left.name())}</span></p>
                        <div class="set-ways">
                            <button id="set-keep" class="act bare" on:click={press(|n| stays(n, None))}>"Keep it"</button>
                            <button id="set-throw" class="act main" on:click={press(throws)}>{concat!("Move to ", bin!())}</button>
                        </div>
                    }
                </div>
            }
        </div>
    )
}

pub fn setup(nova: &mut Nova) {
    open(nova, "setup-here", false);
}

pub fn first_setup(nova: &mut Nova, thing: ThingId) {
    open(nova, &format!("setup-start-{thing}"), false);
}
