//! Web pages in panes. What is open and where stands with the desk; here is the engine's page for each, what it says of
//! itself, and who has the keyboard. The system draws a page into a place under the window's own picture (`under`), and
//! that picture has a hole there (`seat`).

pub mod allow;
#[cfg(test)]
mod allow_tests;
mod behind;
mod brings;
pub mod crossing;
#[cfg(test)]
mod crossing_tests;
mod does;
pub mod extensions;
mod fills;
mod fresh;
mod gives;
mod glass;
mod hand;
mod kept;
#[cfg(test)]
mod places_tests;
pub use hand::page_of;
#[cfg(test)]
pub use known::SORTS as WALKS;
#[cfg(test)]
mod hour_tests;
mod keys;
/// The before and after of each change, which is built in the version before too.
#[cfg(test)]
#[path = "../look_tests.rs"]
pub mod look_tests;
#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(target_os = "linux", path = "lin.rs")]
mod seat;
#[cfg(test)]
pub(crate) mod second_hour_tests;
#[cfg(test)]
mod shop_tests;
#[cfg(test)]
pub mod storm;
#[cfg(test)]
pub mod tests;
#[cfg(windows)]
mod under;
#[cfg(all(windows, feature = "harness"))]
mod unseen;
/// Opens a window that has no pages, and so none of the room for them.
#[cfg(not(windows))]
pub fn plain<T>(opens: impl FnOnce() -> T) -> T {
    opens()
}
#[cfg(windows)]
pub use under::{card, leaves, plain, swap};
/// What a walk over the real window wants of it: see `unseen`. Nobody can want anything of the program that people get.
pub fn asks(what: &str) -> bool {
    cfg!(feature = "harness")
        && std::env::var_os("NOVA_UNSEEN").is_some_and(|at| std::path::Path::new(&at).join(what).exists())
}
mod hits;
mod icon;
mod known;
mod loads;
mod locks;
#[cfg(test)]
mod locks_tests;
pub mod makes;
mod names;
mod near;
#[cfg(all(windows, feature = "measure"))]
mod nowhere;
mod open;
mod places;
mod ports;
mod queue;
pub mod set_up;
#[cfg(test)]
pub mod set_up_tests;
#[cfg(target_os = "macos")]
mod sign_ins;
#[cfg(all(test, target_os = "macos"))]
mod sign_ins_tests;
pub mod signed;
#[cfg(test)]
mod signed_tests;
pub mod slack;
#[cfg(test)]
mod slack_tests;
pub(crate) mod small;
pub mod tiny;
mod took;
mod typed;
mod view;
mod whole;
mod wishes;
mod zooms;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use nova_desk::{Opens, Over, Show, Strip, TabId, View, words};
use nova_model::{Kind, PageAnswer, Profile, ThingId, Up, Yours, far_page};
use nova_pages::{Dialog, Holder, News as Says, PageId, Pages, SAYS_WHOSE};
use stencil_ui::gfx::{ImageData, ImageFormat};
use stencil_ui::{Document, NodeId};
use uuid::Uuid;

use crate::areas::Area;
use crate::files;
use crate::news::News;
use crate::nova::{HERE, Nova, Post};
use crate::press::soon;
use crate::setup;
use crate::talk::sees;

pub use behind::{key_of, large, lines, rests, shows};
pub use brings::{Came, IMPORTED, brings, came, ends, has_imported, imported, marked, marks, misses_one};
pub use does::{opens as says_why, was_slow};
pub use fills::here as fills_here;
pub use fresh::{End, HINT, all, fits, icon, leads, look, mark, needs_me, offer, site, takes};
pub use glass::{meet, shown, tells};
pub use hand::{asked, cut, waits_there};
pub use hits::{Hit, Is};
pub use icon::known_icon;
#[cfg(test)]
pub use keys::{from_page, ours};
pub use keys::{key, on_key_up, paged};
pub use known::{Known, bare};
pub use near::near;
pub use open::{Stands, close, open};
pub use places::{has_sessions, row as sites};
#[cfg(target_os = "macos")]
pub use seat::clears;
#[cfg(windows)]
pub use seat::listen;
pub use seat::{Seats, backdrop};
pub use set_up::{first_setup, setup};
pub use small::{no_wider, small};
pub use tiny::{
    begins as tiny_begins, looks_anew, on_its_way as tiny_on_its_way, so_far as tiny_so_far, stands as tiny_stands,
};
pub use typed::{completes, turns_down, without};
pub use view::{MENU, Page as Body, SHEET, again, has_line, is_tool, line, runs};
pub use whole::{lacks, written_again};
pub use wishes::{listens, live};

/// Seconds until the engine is made ready: from the first picture, when a page stands in one of the tabs, and after a page was
/// opened, which loads by itself until then.
const WARM: f64 = 0.7;
const LOADS: f64 = 1.5;
/// Seconds between two words about where the same page is.
const AGAIN: f64 = 2.0;
/// So many closed pages are remembered with their way back.
const WAS: usize = 10;
/// The sign-ins that agents work with, apart from the person's own.
const AGENTS: nova_pages::Profile = nova_pages::Profile::Account(Uuid::from_u128(1));

/// A small picture, as the kit takes it.
#[derive(Clone)]
pub struct Pixels(Arc<ImageData>);

/// What one saw last of the tabs that nobody looks at.
pub fn weighs(nova: &Nova) -> nova_desk::Weight {
    let (many, bytes) = seen(nova).pages.as_ref().map_or((0, 0), |pages| pages.lasts());
    nova_desk::Weight { what: "webpage previews", many, bytes }
}

fn pixels(png: &[u8]) -> Option<Pixels> {
    let dots = stencil_image::Limits::EMBEDDED.decode_premul(png)?;
    let (width, height) = (dots.width, dots.height);
    Some(Pixels(Arc::new(ImageData { width, height, format: ImageFormat::Rgba8Premul, bytes: dots.into_bytes() })))
}

#[derive(Default)]
pub struct Web {
    pages: Option<Rc<Pages>>,
    /// Why there are none here.
    trouble: Option<String>,
    open: HashMap<ThingId, Page>,
    queue: queue::Queue,
    /// Pages that come from another window and lie there until this one has room for them.
    comes: Vec<(PageId, Option<Rc<Pages>>)>,
    /// Things that came along and are not in the list here yet.
    came: HashSet<ThingId>,
    /// Pages that went into another window, and who hears there what still arrives here.
    goes: HashMap<PageId, Post>,
    /// Pages that are only there for a small picture of them, and who waits for it.
    small: HashMap<PageId, small::Then>,
    /// Small pages of agents within their answers.
    tiny: tiny::Tiny,
    /// The person's own that were closed last, as they were. In memory only: where one went in a tab is written down nowhere.
    was: Vec<(ThingId, nova_pages::Was)>,
    /// How each stands in the window and in which tab, as the engine knows it.
    stands: HashMap<PageId, (nova_pages::Stands, Option<TabId>)>,
    /// The system said that this window has the keyboard. Nothing it did not say counts.
    front: bool,
    /// The page that has the keyboard.
    keyboard: Option<ThingId>,
    /// Ctrl is still held after Ctrl+Tab. The window has to hear when it is let go, so no page gets the keyboard yet.
    ctrl: bool,
    /// The page that has the whole screen, for a video.
    full: Option<ThingId>,
    /// Until when it stands there whose it is, and whether that goes already.
    whose: Option<(f64, bool)>,
    /// What agents wait for, and on which page.
    asked: HashMap<Uuid, (PageId, u64)>,
    /// The pages that the engine knows are alive here.
    alive: Vec<ThingId>,
    /// What may not go away by itself, as the engine knows it. None until it was told once.
    keeps: Option<Vec<ThingId>>,
    /// Which sleep with nothing in them, as the engine knows it.
    rests: Vec<ThingId>,
    /// Those of them that the person has while an agent waits, as the engine knows it.
    yours: Vec<Yours>,
    known: Known,
    loads: took::Loads,
    zooms: zooms::Zooms,
    signed: signed::Signed,
    locks: locks::Locks,
    /// The mailbox for which the person makes a password now.
    makes: Option<makes::Makes>,
    /// The app that the person makes for themselves at Slack.
    slack: Option<slack::Own>,
    /// Where services ask for the person's Allow.
    allows: allow::Allows,
    extensions: extensions::Extensions,
    brings: brings::Brings,
    without: places::Without,
    /// Where no password is offered to be filled in.
    fills: fills::Fills,
    here: fresh::Here,
    /// Pages that the person opened for what stands at their address, and whether a sign-in came between.
    bound: HashMap<ThingId, (String, bool)>,
    /// Where a line was opened ahead of the person, and when.
    lines: HashMap<String, f64>,
    /// The new page whose box was seen before.
    begun: Option<ThingId>,
    /// When the next page is made ready.
    warm_at: Option<f64>,
    /// One was made ready, or is about to be.
    warmed: bool,
    /// The empty tab that stood there from the start. Nobody opened it.
    stood: Option<Option<ThingId>>,
    /// What the engine was asked to do with a page, for a test that has none.
    #[cfg(test)]
    did: Vec<(ThingId, String)>,
    #[cfg(test)]
    closed: Vec<PageId>,
    /// Sites where the engine finds the person signed in, for a test that has none.
    #[cfg(test)]
    doors: Vec<String>,
    #[cfg(test)]
    weighs: HashMap<PageId, u64>,
    /// What the engine says of a page, for a test that has none.
    #[cfg(test)]
    doing: HashMap<PageId, (nova_pages::Doing, Option<u64>, Option<std::time::Duration>)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Named {
    #[default]
    Its,
    /// Of the page before.
    Before,
    /// Of the page before, and that was another site.
    Elsewhere,
}

/// One page as the window knows it.
#[derive(Default)]
struct Page {
    /// None until the window is there to draw it in.
    id: Option<PageId>,
    /// Since when it is given to the engine. None while it waits for its turn.
    begun: Option<f64>,
    address: String,
    /// An answer that stands large: whose it is, and the file that it names. It is shut in here too.
    whole: Option<whole::Whole>,
    title: String,
    /// Whose name that is, while the next page comes.
    named: Named,
    /// The address and title that its computer knows, and when it can be told the next.
    told: (String, String),
    tell_at: f64,
    icon: Option<Pixels>,
    /// The one to be kept for its address: what it had when it was loaded, not what it counts with it later.
    to_keep: Option<Vec<u8>>,
    has_kept: bool,
    back: bool,
    forward: bool,
    loading: bool,
    trouble: Option<String>,
    /// It does not answer what the person does there.
    hangs: bool,
    /// It did not come only because the site proved nothing, so one can go there all the same.
    unproven: bool,
    zoom: f64,
    held: Holder,
    hand: Option<hand::Hand>,
    /// What its agent does there now, in words.
    does: String,
    /// Its address is being typed.
    types: bool,
    /// What was typed there so far, and which of the offers under it is meant.
    line: Option<(String, Option<usize>)>,
    /// What the page asks and waits for.
    asks: Option<Dialog>,
    /// What it wants to be let do, and since when that stands there.
    wish: Option<(nova_pages::Wish, f64)>,
    /// The program that it wants to start.
    starts: Option<wishes::Starts>,
    /// What the system refused it.
    refused: Option<nova_pages::May>,
    /// Who listens or looks there, and with what.
    listens: Vec<(String, nova_pages::May)>,
    /// Nobody needed it for a while, so it does nothing now.
    sleeps: bool,
    /// Its tab went by itself, and its engine heard that its program may end.
    left: bool,
    /// What is looked for in it.
    find: Option<Find>,
    /// What it does, while the person looks at that.
    does_now: Option<does::Does>,
    /// How long it took to come.
    took: Option<took::Took>,
    /// The person's own, with their sign-ins: only where these go is remembered.
    mine: bool,
    /// An agent works there with the person's sign-in.
    as_person: bool,
    /// It is an agent's, and the person's own store has something of this site too.
    has_mine: bool,
    /// A form for signing in stands there.
    form: Option<nova_pages::Form>,
    /// One stood in this page or in the one before it, and where: what was sent there takes a moment to be a sign-in.
    form_at: Option<(String, bool)>,
    /// The person lets this agent use the sign-in at this site, once they have finished it here themselves.
    agreed: Option<(ThingId, String)>,
    /// A sign-in that could be kept.
    offer: Option<nova_pages::Offer>,
    /// The file it brought last.
    load: Option<loads::Load>,
    /// Whether it plays something, and whether it was silenced.
    sound: (bool, bool),
    /// Something of it was there to look at.
    came: bool,
    /// What it wants of another computer, while it goes from one window into another.
    wants: Vec<nova_pages::Wants>,
}

#[derive(Default)]
struct Find {
    words: String,
    /// Which match is chosen, and how many there are.
    at: u32,
    of: u32,
}

impl Page {
    fn new(address: String) -> Self {
        Self { told: (address.clone(), String::new()), address, loading: true, zoom: 1.0, ..Self::default() }
    }
}

impl Web {
    fn close(&mut self, id: PageId) {
        #[cfg(test)]
        self.closed.push(id);
        self.pages.iter().for_each(|p| p.close(id));
    }

    /// With where the person was before.
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.known = Known::read(kept);
        self.loads = took::Loads::read(kept);
        self.zooms = zooms::Zooms::read(kept);
        self.signed = signed::Signed::read(kept);
        self.extensions = extensions::Extensions::read(kept);
        self.brings = brings::Brings::read(kept);
        self.without = places::Without::read(kept);
        self.fills = fills::Fills::read(kept);
    }

    fn id(&self, thing: ThingId) -> Option<PageId> {
        self.open.get(&thing)?.id
    }

    #[cfg(test)]
    fn did(&mut self, thing: ThingId, what: impl std::fmt::Display) {
        self.did.push((thing, what.to_string()));
    }

    /// Does this with the engine's page for a thing, when it is there.
    fn with(&self, thing: ThingId, does: impl FnOnce(&Pages, PageId)) {
        if let Some((pages, id)) = self.pages.as_ref().zip(self.id(thing)) {
            does(pages, id);
        }
    }
}

/// Whether an open page is silenced, when there is anything to say about its sound.
pub fn silent(nova: &Nova, thing: ThingId) -> Option<bool> {
    page(nova, thing).map(|page| page.sound).filter(|(plays, silent)| *plays || *silent).map(|(_, silent)| silent)
}

/// It plays something, somebody listens or looks there, or it brings a file.
pub fn goes_on(nova: &Nova, thing: ThingId) -> bool {
    page(nova, thing)
        .is_some_and(|it| it.sound.0 || !it.listens.is_empty() || it.load.as_ref().is_some_and(loads::comes))
}

/// What a press on the sign of its sound does.
pub fn sounds(silent: bool) -> &'static str {
    if silent { "Unmute" } else { "Mute" }
}

pub fn silence(nova: &mut Nova, thing: ThingId, on: bool) {
    #[cfg(test)]
    web(nova).did(thing, format_args!("silence {on}"));
    seen(nova).with(thing, |pages, id| pages.silence(id, on));
}

/// What the engine was asked to do, for the tests of others.
#[cfg(test)]
pub fn did(nova: &Nova) -> &[(ThingId, String)] {
    &seen(nova).did
}

fn web(nova: &mut Nova) -> &mut Web {
    nova.my()
}

/// Whether a page was made for it, for the tests of others.
#[cfg(test)]
pub fn is_open(nova: &Nova, thing: ThingId) -> bool {
    page(nova, thing).is_some()
}

/// The own sign of a site, when it is known.
pub fn shows_sign(doc: &mut Document, nova: &Nova, at: NodeId, url: &str) -> bool {
    seen(nova).known.icon(url).map(|it| icon::shows(doc, at, it)).is_some()
}

/// The site that one was at has this sign.
#[cfg(test)]
pub fn is_signed(nova: &mut Nova, url: &str, png: &[u8]) {
    web(nova).known.has_icon(url, png);
}

/// The person was there then.
#[cfg(test)]
pub fn was_then(nova: &mut Nova, address: &str, at: nova_model::Ms) {
    _ = web(nova).known.came(address, "", at);
}

/// On how many of the last fourteen days the person was at a page that is one of these.
pub fn days_at(nova: &Nova, is: impl Fn(&str) -> bool) -> u32 {
    seen(nova).known.days(nova.desk.now(), is)
}

pub fn has_sign(nova: &Nova, url: &str) -> bool {
    seen(nova).known.icon(url).is_some()
}

fn seen(nova: &Nova) -> &Web {
    nova.see()
}

fn page(nova: &Nova, thing: ThingId) -> Option<&Page> {
    seen(nova).open.get(&thing)
}

fn page_mut(nova: &mut Nova, thing: ThingId) -> Option<&mut Page> {
    web(nova).open.get_mut(&thing)
}

fn address_of(nova: &Nova, thing: ThingId) -> Option<(&str, Profile)> {
    match &nova.desk.thing(thing)?.kind {
        Kind::Page { url, profile } => Some((url, *profile)),
        _ => None,
    }
}

/// What tells it from others that are called the same: the address of a page, and else its project. That it has none tells
/// nothing.
pub fn whose(nova: &Nova, thing: ThingId) -> Option<String> {
    let page = address_of(nova, thing).map(|it| bare(it.0).to_owned());
    let project = || nova.desk.project_at(thing).filter(|it| it.name != nova_desk::words::NO_PROJECT);
    page.or_else(|| Some(project()?.name.to_owned()))
}

/// The address of a page of the web that is open there, or was.
pub fn web_address(nova: &Nova, thing: ThingId) -> Option<String> {
    let kept = address_of(nova, thing)?.0;
    let now = page(nova, thing).map_or(kept, |it| &it.address);
    now.starts_with("http").then(|| now.to_owned())
}

/// The same page once more, as every browser has it.
pub fn duplicates(nova: &mut Nova, thing: ThingId) {
    if let Some(address) = web_address(nova, thing) {
        let name = nova.desk.thing(thing).map(|it| it.name.clone()).unwrap_or_default();
        nova.act_then_type(|d| _ = d.page_from(thing, address, &name, false));
    }
}

/// The page in this place. Most files the window draws itself.
pub fn of(nova: &Nova, view: View) -> Option<ThingId> {
    let thing = view.thing().filter(|_| matches!(view, View::Thing(_) | View::New(_)))?;
    address_of(nova, thing).filter(|_| !files::draws(nova, thing)).map(|_| thing)
}

/// Pages one was at that have these words and are open nowhere: the address and the name of each.
pub fn visited(nova: &Nova, words: &str, most: usize) -> Vec<(String, String)> {
    let open: Vec<_> = nova.desk.hits().filter_map(|it| address_of(nova, it.thing)).map(|it| bare(it.0)).collect();
    let (known, now) = (&seen(nova).known, crate::nova::now());
    // Who asks for the bookmarks by that word means those, and what stands behind it is looked for in them.
    let (first, rest) = words.split_once(' ').unwrap_or((words, ""));
    let all = if first.len() > 3 && "bookmarks".starts_with(&first.to_lowercase()) {
        known.marked_like(rest, now, most + open.len())
    } else {
        known.like(words, now, most + open.len())
    };
    let new = all.into_iter().filter(|it| !open.contains(&bare(&it.address)));
    new.take(most).map(|it| (it.address.clone(), hits::named(&it.title, &it.address))).collect()
}

#[cfg(test)]
pub fn was_at(nova: &mut Nova, address: &str, title: &str) {
    _ = web(nova).known.came(address, title, crate::nova::now());
}

/// The empty tab becomes one for pages, and an empty half becomes a page where it is.
pub fn begin(nova: &mut Nova) {
    nova.act(|d| match d.tab().map(|t| (t.id, t.at, t.panes().len() > 1)) {
        Some((_, half, true)) => d.open_tool(half, Opens::Page),
        here => {
            match d.front().thing() {
                Some(from) => {
                    d.new_draft(from, Strip::Browser);
                }
                None => {
                    d.new_tab(Strip::Browser);
                }
            }
            here.into_iter().for_each(|(tab, ..)| d.close_tab(tab));
        }
    });
    nova.focus_box();
}

/// And back: the empty tab for pages becomes one for an agent. In the side of a session, where all is for pages, that is a
/// tab of its own. Gives the new one.
pub fn turns_back(nova: &mut Nova, thing: ThingId) -> ThingId {
    let tab = nova.desk.tab().map(|t| (t.id, t.panes().len() > 1));
    let new = nova.act(|d| {
        let new = d.new_draft(thing, Strip::Agent);
        match tab {
            Some((_, true)) => d.leaves(thing),
            tab => tab.into_iter().for_each(|(tab, _)| d.close_tab(tab)),
        }
        new
    });
    nova.focus_box();
    new
}

/// Escape in its empty box. A half stays where it is.
pub fn steps_back(nova: &mut Nova, thing: ThingId) {
    if begins(nova, thing) && nova.desk.tab().is_some_and(|t| t.panes().len() == 1) {
        turns_back(nova, thing);
    }
}

/// Keeps the keyboard where it belongs, and gives a video the whole window.
pub struct Watch {
    window: NodeId,
}

impl Watch {
    pub fn new(window: NodeId) -> Self {
        Self { window }
    }
}

impl Area for Watch {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if news.own::<Web>() || news.any(|show| matches!(show, Show::Tabs)) {
            doc.toggle_class(self.window, "only-page", seen(nova).full.is_some());
            let panes = nova.desk.tab().map_or(vec![], |tab| tab.panes());
            let body = doc.body();
            doc.toggle_class(
                body,
                "over-web",
                panes.iter().any(|pane| allow::is(pane.view) || of(nova, pane.view).is_some()),
            );
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        tiny::beat(doc, nova);
        // A key goes to the window in front, and only that one says what Escape is for.
        if !nova.small && crate::over::calls(nova) {
            keys::LARGE.store(nova.large(), std::sync::atomic::Ordering::Relaxed);
        }
        let to = keyboard(doc, nova);
        // Each of its dots is one of the screen.
        seen(nova).pages.iter().for_each(|pages| pages.icons((icon::SIDE * doc.scale).ceil() as u32));
        let allow = allow::types(doc, nova).filter(|_| to.is_none() && is_free(doc, nova));
        let page = to.and_then(|to| doc.get_element_by_id(&view::node_id(to)));
        keys::has(doc, page.or(allow.map(|it| it.1)));
        let allow = allow.map(|it| it.0);
        if seen(nova).keyboard != to || seen(nova).allows.keyboard != allow {
            soon(doc, move |n| give_keyboard(n, to, allow));
        }
        None
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        tiny::fit(doc, nova);
        #[cfg(windows)]
        glass::fit(doc, nova);
    }
}

/// Whether this empty place will be a page.
pub fn begins(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.thing(thing).is_none() && nova.desk.is_for_page(thing)
}

/// The page the person has in front of them.
fn front(nova: &Nova) -> Option<ThingId> {
    of(nova, nova.desk.front())
}

/// Whether the large window shows one.
pub fn any_in_front(nova: &Nova) -> bool {
    let is_open = |view| of(nova, view).is_some_and(|it| seen(nova).open.contains_key(&it));
    !nova.small && nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|p| is_open(p.view)))
}

/// A page with the sign-ins of agents, and none of the person's.
fn is_agents(nova: &Nova, thing: ThingId) -> bool {
    address_of(nova, thing).is_some_and(|(_, profile)| profile == Profile::Agents)
}

/// The window has another look: what lies behind its pages has the grey of that, `start::page_ground`.
pub fn stands_on(nova: &Nova, grey: u8) {
    nova_pages::ground_is(grey);
    if let Some(pages) = &seen(nova).pages {
        pages.has_ground();
    }
    #[cfg(windows)]
    under::has_ground(nova.window.unwrap_or_default());
}

/// The engine lives as long as the first page needs it. False when there is none.
fn start(nova: &mut Nova) -> bool {
    if seen(nova).pages.is_some() {
        return true;
    }
    // Without a window, as in tests, there is nothing to draw into.
    let Some(window) = nova.window.filter(|_| seen(nova).trouble.is_none()) else { return false };
    if !seat::is_there(window) {
        web(nova).trouble = Some("Web pages can't be shown here.".into());
        return false;
    }
    let post = nova.post();
    let hear = Rc::new(move |id, says| post.send(move |n: &mut Nova| hear(n, id, says)));
    let made = Pages::new(window, &nova.data.join("pages"), hear, keys::ours);
    let (logins, sites, free) = (signed::logins(nova), signed::open_to(nova), signed::free_now(nova));
    let own_downloads = nova.pretend.then(|| nova.data.join("downloads"));
    let web = web(nova);
    match made {
        Ok(pages) => {
            pages.logins_in(logins);
            pages.sites(sites);
            pages.freely(free);
            pages.in_front(web.front);
            own_downloads.iter().for_each(|folder| pages.downloads_into(folder));
            web.pages = Some(Rc::new(pages));
            extensions::tells(nova);
            extensions::reads_signs(nova);
        }
        Err(why) => web.trouble = Some(why.to_string()),
    }
    seen(nova).pages.is_some()
}

/// Before each picture: pages come, go out of sight and close as the desk says. Gives when the next one is due though
/// nothing happens.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    allow::turn(nova);
    // The pages stand in the large window.
    if nova.small {
        return None;
    }
    let clock = nova.clock;
    signed::follows(nova);
    let clears = signed::clears(nova);
    signed::joins(nova);
    arrives(nova);
    let passed = tiny::rests(nova);
    brings::tells(nova);
    crossing::turn(nova);
    crate::control::carries::turn(nova);
    seen(nova).pages.iter().for_each(|pages| pages.covered(nova.unseen));
    let panes = nova.desk.tab().map_or(vec![], |tab| tab.panes());
    if !seen(nova).warmed {
        let new = panes.iter().find_map(|p| if let View::New(thing) = p.view { Some(thing) } else { None });
        let stood = *nova.quiet::<Web>().stood.get_or_insert(new);
        if new.is_some() && new != stood {
            expects(nova);
        } else if nova.desk.has_page_in_a_tab() {
            warms_in(nova, WARM);
        }
    }
    let mut next = earlier(earlier(warm(nova), passed), clears);
    let shown: HashSet<ThingId> = panes.iter().filter_map(|p| of(nova, p.view)).collect();
    if panes.iter().any(|p| matches!(p.view, View::New(thing) if begins(nova, thing))) {
        next = earlier(next, fresh::look_here(nova));
    }
    let begun = panes
        .iter()
        .find_map(|p| if let View::New(thing) = p.view { begins(nova, thing).then_some(thing) } else { None });
    if seen(nova).begun != begun {
        web(nova).begun = begun;
        if begun.is_some() {
            near::finds(nova);
        }
    }
    // An agent works on its pages while the person looks at something else.
    queue::looks(nova);
    let in_front = front(nova);
    let sight = panes.iter().filter_map(|p| of(nova, p.view)).filter(|it| Some(*it) != in_front);
    let wanted: Vec<ThingId> = in_front.into_iter().chain(sight).chain(nova.desk.pages_at_work()).collect();
    for &thing in &wanted {
        let until = queue::waits(nova, thing, in_front == Some(thing), shown.contains(&thing));
        next = earlier(next, earlier(until, opens(nova, thing, until.is_some())));
    }
    // One that nobody could find any more played its film on. A call beside a session goes on: the row of that says so.
    let calls = |t: &ThingId| listens(nova, Some(*t)) && nova.desk.carrier(*t).is_some();
    let known = |t: &ThingId| {
        nova.desk.went_by_itself(*t)
            || nova.desk.thing(*t).is_some_and(|it| !it.settled) && (nova.desk.needs_page(*t) || calls(t))
            || shown.contains(t)
            || seen(nova).came.contains(t)
    };
    // One that somebody passed before it was its turn is as it was before.
    let passed = |(it, page): (&ThingId, &Page)| page.id.is_none() && page.begun.is_none() && !wanted.contains(it);
    let gone = seen(nova).open.iter().filter(|(it, page)| !known(it) || passed((it, page)));
    let gone: Vec<_> = gone.map(|(it, _)| *it).collect();
    // One press has all of a sweep back, each with its way back.
    let most = WAS.max(nova.desk.many_swept());
    for thing in gone {
        loads::goes_on(nova, thing);
        let web = web(nova);
        let page = web.open.remove(&thing);
        if let Some((pages, (id, mine))) = web.pages.as_ref().zip(page.and_then(|it| Some((it.id?, it.mine)))) {
            if let Some(was) = pages.was(id).filter(|_| mine) {
                web.was.push((thing, was));
                web.was.drain(..web.was.len().saturating_sub(most));
            }
            pages.close(id);
        }
    }
    ends_programs(nova);
    stand(nova);
    whole::tells(nova, |it| shown.contains(&it));
    if seen(nova).full.is_some() && (seen(nova).full != front(nova) || nova.desk.over() != Over::Nothing) {
        fill_screen(nova, None);
    }
    if let Some((at, goes)) = seen(nova).whose {
        if clock >= at {
            web(nova).whose = (!goes).then_some((clock + WHOSE_GOES, true));
        }
        next = earlier(next, seen(nova).whose.map(|it| it.0));
    }
    hand::turn(nova);
    makes::turn(nova);
    slack::turn(nova);
    // Whether a question stood there long enough is told by the last picture, so one is due when a yes counts.
    let counts = seen(nova).open.values().filter_map(wishes::since).map(|at| at + wishes::SEEN);
    let counts = counts.filter(|at| *at > clock).reduce(f64::min);
    behind::turn(nova);
    let does = does::turn(nova, |it| shown.contains(&it));
    let came = |it: &&ThingId| nova.desk.thing(**it).is_some() && !seen(nova).open[*it].wants.is_empty();
    for thing in seen(nova).open.keys().filter(came).copied().collect::<Vec<_>>() {
        let Some(page) = page_mut(nova, thing) else { continue };
        let (id, wants) = (page.id, std::mem::take(&mut page.wants));
        wants.into_iter().zip(id.into_iter().cycle()).for_each(|(it, id)| files::far::wants(nova, thing, id, it));
    }
    let open = seen(nova).open.iter().map(|(it, page)| (*it, page.id)).collect();
    next = earlier(next, files::far::turn(nova, &open));
    earlier(earlier(earlier(next, counts), does), remember(nova))
}

/// It gets a page of the engine. `waits`: it only stands there as one that loads, until it is its turn. Gives when the next
/// one is made ready.
fn opens(nova: &mut Nova, thing: ThingId, waits: bool) -> Option<f64> {
    if seen(nova).id(thing).is_some() || seen(nova).trouble.is_some() {
        return None;
    }
    let Some((kept, profile)) = address_of(nova, thing).map(|(a, p)| (a.to_owned(), p)) else { return None };
    let far = files::far::lies(nova, thing);
    // A file of another computer is none of this one, whatever lies here under its name.
    if far.is_none() && kept.starts_with("file:") && !nova.desk.is_here(thing) {
        return None;
    }
    let address = far.unwrap_or(kept);
    let whole = whole::of(nova, &address);
    // The person stopped it before it was its turn.
    if page(nova, thing).is_some_and(|it| it.begun.is_none() && !it.loading) {
        return None;
    }
    let there = !waits && start(nova);
    if !there && page(nova, thing).is_some_and(|it| waits || it.begun.is_some()) {
        return None;
    }
    let clock = nova.clock;
    let by = signed::agent_of(nova, thing).filter(|_| profile != Profile::Mine);
    let by = by.map(|by| (by, nova.desk.thing(thing).is_some_and(|it| it.person)));
    let run = nova.desk.thing(thing).is_some_and(|it| nova.desk.by_itself(it));
    let there_at = files::far::at(nova, thing, &address);
    let web = web(nova);
    let known = there_at.unwrap_or_else(|| address.clone());
    let page = web.open.entry(thing).or_insert_with(|| Page::new(known));
    page.mine = profile == Profile::Mine && whole.is_none();
    let at = match &whole {
        Some(it) => it.address.clone(),
        None if far_page::is(&address) => address,
        None => page.address.clone(),
    };
    page.whole = whole.map(|it| it.is);
    if waits {
        return None;
    }
    page.begun = Some(clock);
    #[cfg(test)]
    web.did.push((thing, "opens".into()));
    if let Some(pages) = &web.pages {
        let profile = if page.mine { nova_pages::Profile::Mine } else { AGENTS };
        let was = web.was.iter().position(|it| it.0 == thing).map(|at| web.was.remove(at).1);
        let id = match (was, by) {
            (Some(was), _) => pages.open_again(profile, &at, was),
            (None, Some((by, person))) => pages.open_for(by.0, person, profile, &at),
            (None, None) => pages.open(profile, &at),
        };
        page.id = Some(id);
        if run {
            pages.only_reads(id);
        }
        if let Some(zoom) = page.mine.then(|| web.zooms.of(&page.address)).filter(|it| *it != 1.0) {
            pages.zoom(id, zoom);
        }
        // The next one of the person. An agent has no use for that.
        if page.mine {
            (web.warmed, web.warm_at) = (true, Some(clock + LOADS));
            return web.warm_at;
        }
    }
    None
}

/// What a page wanted that lies beside it on another computer.
pub fn far_gives(nova: &Nova, id: PageId, no: u64, got: Result<nova_pages::Part, nova_pages::Lacks>) {
    seen(nova).pages.iter().for_each(|pages| pages.brings(id, no, got.clone()));
}

/// The system says it now, and the engine hears it now: the next turn of another window can come first.
pub fn in_front(nova: &mut Nova, on: bool) {
    let web = web(nova);
    web.front = on;
    // What ran here a minute ago is nothing for whoever comes back.
    if on {
        web.here.looked = None;
    }
    web.pages.iter().for_each(|pages| pages.in_front(on));
    if on {
        crate::fresh::going::anew(nova);
        locks::in_front(nova);
    }
}

/// What went by itself keeps its way back, and no program.
fn ends_programs(nova: &mut Nova) {
    let its = |(id, page): (&ThingId, &Page)| {
        let left = nova.desk.went_by_itself(*id) && !nova.desk.needs_page(*id);
        (left != page.left).then_some((*id, left))
    };
    let new: Vec<_> = seen(nova).open.iter().filter_map(its).collect();
    for (thing, left) in new {
        if left {
            seen(nova).with(thing, Pages::put_away);
        }
        page_mut(nova, thing).into_iter().for_each(|page| page.left = left);
    }
}

/// The engine hears which pages are pinned, and which stand beside a talk that is out of sight.
fn stand(nova: &mut Nova) {
    use nova_pages::Stands;
    let how = |thing: &ThingId| match nova.desk.thing(*thing) {
        Some(it) if it.pinned => Stands::Pinned,
        _ if nova.desk.is_aside(*thing) => Stands::Aside,
        _ => Stands::Open,
    };
    let has = seen(nova);
    // One that is still on its way here hears nothing yet.
    let there = |id: &PageId| !has.comes.iter().any(|it| it.0 == *id);
    let its = |(it, page): (&ThingId, &Page)| Some((page.id.filter(there)?, (how(it), nova.desk.tab_with(*it))));
    let now: HashMap<_, _> = has.open.iter().filter_map(its).collect();
    if seen(nova).stands != now {
        let web = web(nova);
        let new = now.iter().filter(|(id, how)| web.stands.get(id) != Some(how));
        new.for_each(|(id, (how, tab))| web.pages.iter().for_each(|pages| pages.stands(*id, *how, *tab)));
        web.stands = now;
    }
}

/// Whether what stands there could go into another window now. Not while an agent has it, or while it waits for an answer.
pub fn can_go(nova: &Nova, thing: ThingId) -> bool {
    let web = seen(nova);
    let free = |id| web.pages.as_ref().is_none_or(|pages| pages.is_free(id));
    web.full != Some(thing) && page(nova, thing).is_none_or(|it| it.asks.is_none() && it.id.is_none_or(free))
}

/// These go into a window that opens for them, as they are: nothing loads again.
pub fn goes_along(nova: &mut Nova, to: &mut Nova, things: &[ThingId]) {
    let all = gives(nova, &to.post(), things);
    receives(to, all);
}

/// Pages between two windows, each with who has it until the other one takes it.
#[derive(Default)]
pub struct Along(Vec<(ThingId, Page, Option<Rc<Pages>>, files::far::Goes)>);

pub fn gives(nova: &mut Nova, to: &Post, things: &[ThingId]) -> Along {
    if seen(nova).keyboard.is_some_and(|it| things.contains(&it)) {
        nova.desk.page_has_keyboard(false);
    }
    let mut all = vec![];
    for thing in things {
        let id = seen(nova).id(*thing);
        let mut far = files::far::leaves(nova, *thing, id);
        let from = web(nova);
        let Some(mut page) = from.open.remove(thing) else { continue };
        page.wants.append(&mut far.wants);
        from.keyboard.take_if(|it| it == thing);
        let has = page.id.and_then(|id| {
            from.goes.insert(id, to.clone());
            // It came itself just now, and still lies where it was before.
            let at = from.comes.iter().position(|it| it.0 == id);
            at.and_then(|at| from.comes.remove(at).1).or_else(|| from.pages.clone())
        });
        all.push((*thing, page, has, far));
    }
    Along(all)
}

pub fn receives(nova: &mut Nova, all: Along) {
    for (thing, page, has, far) in all.0 {
        files::far::comes(nova, thing, far);
        let there = web(nova);
        if let Some(id) = page.id {
            there.goes.remove(&id);
            there.comes.push((id, has));
        }
        there.came.insert(thing);
        there.open.insert(thing, page);
    }
}

/// There is a window for what came along.
fn arrives(nova: &mut Nova) {
    if seen(nova).came.iter().any(|it| nova.desk.thing(*it).is_some()) {
        let all: Vec<_> = seen(nova).came.iter().copied().filter(|it| nova.desk.thing(*it).is_none()).collect();
        web(nova).came = all.into_iter().collect();
    }
    if seen(nova).comes.is_empty() || !start(nova) {
        return;
    }
    let web = web(nova);
    let Some(pages) = web.pages.clone() else { return };
    for (id, from) in std::mem::take(&mut web.comes) {
        if !from.as_ref().is_some_and(|from| from.hands(id, &pages)) {
            // An agent was quicker. It loads again here.
            from.iter().for_each(|from| from.close(id));
            web.open.values_mut().filter(|it| it.id == Some(id)).for_each(|it| it.id = None);
        }
    }
    // It gets the keyboard once more, now that it can take it.
    web.keyboard = None;
}

fn earlier(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    a.into_iter().chain(b).reduce(f64::min)
}

/// Something was pointed at or opened that leads to a page: the engine and one empty page are made before somebody asks for
/// them, so that a page is there as quickly as any other. Who opens none has neither, and pays no memory for them.
pub fn expects(nova: &mut Nova) {
    if !seen(nova).warmed {
        warms_in(nova, FIRST);
    }
}

/// The engine holds the window for more than a tenth of a second when it begins. So the picture that answers the pointer goes
/// first, and there is one between its two halves.
const FIRST: f64 = 0.02;

fn warms_in(nova: &mut Nova, time: f64) {
    let at = nova.clock + time;
    let web = web(nova);
    (web.warmed, web.warm_at) = (true, Some(at));
}

fn warm(nova: &mut Nova) -> Option<f64> {
    let (clock, was) = (nova.clock, seen(nova));
    let at = was.warm_at.filter(|_| was.trouble.is_none() && nova.window.is_some())?;
    if clock < at {
        return Some(at);
    }
    let begun = was.pages.is_some();
    web(nova).warm_at = (start(nova) && !begun).then_some(clock + FIRST);
    if begun {
        seen(nova).pages.iter().for_each(|pages| pages.warm());
    }
    seen(nova).warm_at
}

/// So long it fades, in seconds.
const WHOSE_GOES: f64 = 0.1;

fn fill_screen(nova: &mut Nova, page: Option<ThingId>) {
    if seen(nova).full != page {
        let until = nova.clock + SAYS_WHOSE.as_secs_f64();
        let web = web(nova);
        (web.full, web.whose) = (page, page.map(|_| (until, false)));
        web.pages.iter().for_each(|p| p.fill_screen(page.is_some()));
    }
}

/// Its computer hears where a page went, so that it opens there again. Not each time a title counts up.
fn remember(nova: &mut Nova) -> Option<f64> {
    let (clock, mut next) = (nova.clock, None);
    // Until it has a name an engine can give the address for one.
    let is_named = |p: &Page| !p.loading || p.named == Named::Its && words::address(&p.title).is_none();
    let other = |p: &Page| is_named(p) && !p.title.is_empty() && (p.told.0 != p.address || p.told.1 != p.title);
    let went: Vec<_> = seen(nova)
        .open
        .iter()
        .filter(|(t, p)| other(p) && !files::far::is_copy(nova, **t))
        .map(|(t, p)| (*t, p.tell_at))
        .collect();
    for (thing, at) in went {
        if clock < at {
            next = earlier(next, Some(at));
            continue;
        }
        let web = web(nova);
        let Some(page) = web.open.get_mut(&thing) else { continue };
        page.told = (page.address.clone(), page.title.clone());
        page.tell_at = clock + AGAIN;
        let (url, title) = page.told.clone();
        if let Some(known) = page.mine.then(|| web.known.called(&url, &title)).flatten() {
            known.into_iter().for_each(|(name, bytes)| nova.keep(name, Some(bytes)));
        }
        nova.act(|d| d.went(thing, &url, &title));
    }
    next
}

/// The window keeps the keyboard while tabbing through its buttons, including after Escape closes a menu.
/// A pointer press on an ordinary button leaves the keyboard with the page.
fn is_free(doc: &Document, nova: &Nova) -> bool {
    let in_window = doc.focused().is_some_and(|it| {
        doc.matches(it, "textarea, input, .page-sign button, .page-does-now button, button:focus-visible")
    });
    !in_window && !seen(nova).ctrl && doc.top_layer().is_none()
}

fn keyboard(doc: &Document, nova: &Nova) -> Option<ThingId> {
    let free = is_free(doc, nova);
    // Where only words of ours stand there is no page that could do anything with Tab, and it leads to what stands under them.
    let has = |p: &Page| p.begun.is_some() && p.asks.is_none() && p.trouble.is_none();
    let there = |it| page(nova, it).is_some_and(has) && !loads::alone(nova, it);
    front(nova).filter(|it| free && there(*it))
}

/// Gives it to that page, or takes it back to the window.
fn give_keyboard(nova: &mut Nova, to: Option<ThingId>, allow: Option<PageId>) {
    if seen(nova).keyboard != to || seen(nova).allows.keyboard != allow {
        nova.desk.page_has_keyboard(to.is_some() || allow.is_some());
        let web = web(nova);
        (web.keyboard, web.allows.keyboard) = (to, allow);
        let id = to.and_then(|to| web.id(to)).or(allow);
        web.pages.iter().for_each(|pages| pages.keyboard(id));
    }
}

/// An address typed by the person belongs in their own profile. Leave an agent's page in place.
fn go_to(nova: &mut Nova, thing: ThingId, typed: &str) {
    let found = words::address(typed).or_else(|| nova.desk.search(typed));
    types_no_more(nova, thing);
    if setup::follows(nova, typed) {
        return;
    }
    match found {
        None => _ = words::no_file(typed).inspect(|why| nova.tell(why)),
        Some((address, _)) if address.starts_with("file:") => _ = files::open(nova, thing, typed, false),
        Some((address, name)) => goes(nova, thing, address, name),
    }
}

fn goes(nova: &mut Nova, thing: ThingId, address: String, name: String) {
    let own_page = nova.desk.in_a_tab().is_some() || is_agents(nova, thing);
    let Some(page) = page_mut(nova, thing) else { return };
    // The place of an answer reaches nobody, and stays one.
    if own_page || page.whole.is_some() {
        nova.act_then_type(|d| d.page_beside(thing, Kind::Page { url: address, profile: Profile::Mine }, &name));
    } else {
        page.address.clone_from(&address);
        page.trouble = None;
        web(nova).bound.remove(&thing);
        seen(nova).with(thing, |pages, id| pages.go(id, &address));
    }
}

/// The person goes back, so they do not want to where they were led any more.
fn back(nova: &mut Nova, thing: ThingId) {
    web(nova).bound.remove(&thing);
    seen(nova).with(thing, Pages::back);
}

/// The person wants to what stands at the address of this page, and not only to its site.
pub fn bound(nova: &mut Nova, thing: ThingId) {
    if let Some((url, _)) = address_of(nova, thing).map(|(url, whose)| (url.to_owned(), whose)) {
        web(nova).bound.insert(thing, (url, false));
    }
}

/// Out of the history that an older Nova wrote.
pub fn cuts_passwords(nova: &mut Nova) {
    let files = web(nova).known.cuts_passwords();
    files.into_iter().flatten().for_each(|(name, bytes)| nova.keep(name, Some(bytes)));
}

/// Another site asked them to sign in, and from there one comes to the start of the first. Once it goes on from there to
/// where they wanted to.
fn goes_on_there(nova: &mut Nova, thing: ThingId) {
    let web = web(nova);
    let (Some(page), Some((url, away))) = (web.open.get(&thing), web.bound.get_mut(&thing)) else { return };
    if near::origin(&page.address) != near::origin(url) {
        *away = true;
    } else if *away {
        let there = page.address == *url;
        let url = web.bound.remove(&thing).map(|it| it.0).filter(|_| !there);
        if let Some(url) = url {
            #[cfg(test)]
            web.did(thing, format_args!("bound {url}"));
            web.with(thing, |pages, id| pages.go(id, &url));
        }
    }
}

/// The address can be typed over.
fn edit_address(nova: &mut Nova, thing: ThingId) {
    if let Some(page) = page_mut(nova, thing) {
        (page.types, page.line) = (true, None);
        let address = page.address.clone();
        if page.mine {
            near::finds(nova);
        }
        nova.later(move |doc, _| view::select(doc, &view::address_id(thing), Some(&address)));
    }
}

/// The engine made the new page already. It gets a tab and stays the one that its opener can talk to.
fn opened(nova: &mut Nova, opener: ThingId, id: PageId, address: String, behind: bool) {
    let name = words::address(&address).map_or_else(|| "New tab".into(), |(_, name)| name);
    let made = nova.act(|d| d.page_from(opener, address.clone(), &name, behind));
    let mine = !is_agents(nova, opener);
    let web = web(nova);
    match made {
        Some(thing) => _ = web.open.insert(thing, Page { id: Some(id), mine, ..Page::new(address) }),
        None => web.close(id),
    }
}

/// WebKit reports a real mouse-down here. WebView2 also reports programmatic focus.
#[cfg(target_os = "macos")]
fn webkit_pressed(nova: &mut Nova, thing: ThingId, id: PageId) {
    let displayed = move |n: &Nova| {
        let page = page(n, thing)?;
        if !n.desk.focused()
            || n.unseen
            || page.id != Some(id)
            || page.asks.is_some()
            || page.trouble.is_some()
            || loads::alone(n, thing)
        {
            return None;
        }
        let tab = n.desk.tab()?;
        let pane = tab.panes().into_iter().find(|p| of(n, p.view) == Some(thing))?;
        Some((tab.id, pane.id))
    };
    let Some(place) = displayed(nova) else { return };
    nova.later(move |doc, n| {
        // Width fitting can leave a pane in the tab but out of the window.
        let Some(node) = doc.get_element_by_id(&view::node_id(thing)) else { return };
        if displayed(n) != Some(place)
            || !doc.visible(node)
            || !doc.layer_allows(node)
            || doc.closest(node, &format!("#pane-{}", place.1)).is_none()
            || doc.closest(node, ".bye, .page-gone").is_some()
            || doc.native_slot(node).is_none()
        {
            return;
        }
        // Dismissal can queue a return to the opener. Focus the page after that.
        doc.dismiss_top_layer();
        soon(doc, move |n| {
            if displayed(n) == Some(place) {
                n.act(|d| d.focus_pane(place.1));
                pressed(n, thing);
            }
        });
    });
}

/// As soon as the page is there and the person was at it, whichever comes first.
fn keeps_icon(nova: &mut Nova, thing: ThingId) {
    let web = web(nova);
    let Some(page) = web.open.get_mut(&thing).filter(|it| !it.loading) else { return };
    let Some(png) = page.to_keep.take() else { return };
    page.has_kept = true;
    let files = web.known.has_icon(&page.address, &png);
    files.into_iter().flatten().for_each(|(name, bytes)| nova.keep(&name, bytes));
}

fn hear(nova: &mut Nova, id: PageId, says: Says) {
    if tiny::hear(nova, id, &says) || allow::hear(nova, id, &says) {
        return;
    }
    let Some(thing) = seen(nova).open.iter().find(|(_, p)| p.id == Some(id)).map(|(thing, _)| *thing) else {
        if let Some(to) = seen(nova).goes.get(&id).cloned() {
            return to.send(move |n| hear(n, id, says));
        }
        // The browser already made the child. No opener remains to give it a tab.
        if let Says::Opened { page, .. } = says {
            return web(nova).close(page);
        }
        small::hear(nova, id, &says);
        return loads::of_nobody(nova, says);
    };
    // Of a page that was put away one sees what it looked like until it has drawn itself, or something needs to be seen.
    if let Says::Drawn | Says::Died { .. } | Says::Asks(Some(_)) | Says::Wishes(Some(_)) | Says::Hangs(true) = &says {
        nova.later(move |doc, nova| {
            // With it goes the line that says what it is.
            if glass::drawn(doc, thing) {
                nova.post().send(|n| _ = web(n));
            }
        });
    }
    if whole::hear(nova, thing, &says) {
        return;
    }
    match says {
        Says::Focus(true) | Says::Held(Holder::Person) => nova.act(|d| d.takes_hold(nova_desk::View::Thing(thing))),
        Says::Held(Holder::Agent(_)) => nova.act(|d| d.works_again(thing)),
        _ => {}
    }
    #[cfg(target_os = "macos")]
    if let Says::Focus(true) = says {
        return webkit_pressed(nova, thing, id);
    }
    // This comes with every move of the mouse and changes nothing that is drawn.
    if let Says::Cursor(shape) = says {
        return nova.later(move |doc, _| view::cursor(doc, thing, shape));
    }
    // So does this, with every picture of a page that moves below glass.
    if let Says::Seen { jpeg, .. } = says {
        return nova.later(move |doc, nova| {
            if !glass::looks(doc, thing, &nova_pages::bytes(&jpeg)) {
                seen(nova).with(thing, |pages, id| pages.watch(id, None));
            }
        });
    }
    if let Says::Does(_) | Says::Before { .. } | Says::Hand { presses: true, .. } = &says
        && let Some(by) = hand::page_by(nova, thing)
    {
        match &says {
            Says::Before { jpeg, .. } if behind::hears(nova, thing, by, jpeg) => {}
            Says::Before { jpeg, size } => sees::came(nova, by, Some(*size), {
                let jpeg = jpeg.clone();
                move || nova_pages::bytes(&jpeg)
            }),
            Says::Does(words) => {
                page_mut(nova, thing).into_iter().for_each(|it| it.does.clone_from(words));
                sees::does(nova, by, words.clone());
            }
            Says::Hand { at, .. } => sees::presses(nova, by, *at),
            _ => {}
        }
    }
    if let Says::Wants(it) = says {
        // It is still on its way into this window. Then it asks once it is here.
        if nova.desk.thing(thing).is_none() || seen(nova).comes.iter().any(|it| it.0 == id) {
            if let Some(page) = page_mut(nova, thing) {
                page.wants.push(it);
            }
            return;
        }
        return files::far::wants(nova, thing, id, it);
    }
    // What the engine calls a page of another computer is nobody's word for it.
    let says = match says {
        Says::Address(at) if files::far::is_written(&at) => return,
        Says::Address(at) => {
            files::far::goes(nova, id, &at);
            Says::Address(files::far::at(nova, thing, &at).unwrap_or(at))
        }
        Says::Link { address, front } if far_page::is(&address) => {
            if let Some(path) = files::far::named(nova, thing, &address) {
                crate::press::in_a_tab(nova, Some(front), move |n| files::far::open(n, thing, path, true));
            }
            return;
        }
        says => says,
    };
    if let Says::Loading = says {
        files::far::loads(nova, id);
    }
    if let Says::Gives(given) = says {
        return gives::gives(nova, thing, given);
    }
    if let Says::Looks(words) = says {
        // A whole article is no question.
        let found = nova.desk.search(&words.chars().take(300).collect::<String>());
        if let Some((url, name)) = found {
            if is_agents(nova, thing) {
                nova.act(|d| d.page_as_tab(thing, Kind::Page { url, profile: Profile::Mine }, &name));
            } else {
                nova.act(|d| d.page_from(thing, url, &name, false));
            }
        }
        return;
    }
    let (is_front, now, clock) = (front(nova) == Some(thing), crate::nova::now(), nova.clock);
    let spoke = if let Says::Held(Holder::Agent(by)) = says { hand::spoke(nova, ThingId(by)) } else { None };
    let web = web(nova);
    let Some(page) = web.open.get_mut(&thing) else { return };
    match says {
        Says::Address(address) => {
            // It took the line that was open. The next one to go there needs another.
            near::origin(&address).and_then(|it| web.lines.remove(it));
            // A question of the site that one has left.
            if known::site(&page.address) != known::site(&address) {
                (page.starts, page.icon) = (None, None);
                if page.named == Named::Before {
                    page.named = Named::Elsewhere;
                }
            }
            page.address = address;
            zooms::arrives(nova, thing);
            goes_on_there(nova, thing);
        }
        Says::Title(title) => (page.title, page.named) = (title, Named::Its),
        Says::Icon(icon) => {
            page.icon = icon.as_deref().and_then(pixels);
            if page.mine && (page.loading || !page.has_kept) {
                page.to_keep = icon;
                keeps_icon(nova, thing);
            }
        }
        Says::Loading => {
            // Files that came are told of until one is done with them. Of a page that was nothing but its file it is over.
            page.load = page.load.take().filter(|_| page.came).and_then(loads::Load::stays);
            (page.loading, page.trouble, page.refused) = (true, None, None);
            (page.unproven, page.has_kept, page.to_keep) = (false, false, None);
            (page.took, page.named) = (None, Named::Before);
            page.form_at = page.form_at.take().filter(|it| it.1).map(|it| (it.0, false));
            // Only a page that counts in its title waits before it is told of again.
            page.tell_at = 0.0;
        }
        Says::Unproven => page.unproven = page.mine,
        Says::Loaded { ok } => {
            page.loading = false;
            page.came |= ok;
            page.named = Named::Its;
            // It is there, and nobody asked for a sign-in.
            if ok && web.bound.get(&thing).is_some_and(|it| near::origin(&it.0) == near::origin(&page.address)) {
                web.bound.remove(&thing);
            }
            if !page.mine {
                return;
            }
            let (address, title) = (page.address.clone(), page.title.clone());
            if ok
                && !nova.desk.looked_for(&address)
                && let Some(came) = self::web(nova).known.came(&address, &title, now)
            {
                came.into_iter().for_each(|(name, bytes)| nova.keep(name, Some(bytes)));
            }
            keeps_icon(nova, thing);
            signed::went_on(nova, thing, &address);
            signed::looks_at(nova, &address);
        }
        Says::Took(load) => {
            let (took, files) = web.loads.came(&load, now);
            page.took = Some(took).filter(|_| !load.cancelled);
            files.into_iter().for_each(|(name, bytes)| nova.keep(&name, bytes));
        }
        Says::Hangs(on) => page.hangs = on,
        Says::CanGo { back, forward } => (page.back, page.forward) = (back, forward),
        Says::Zoom(zoom) => {
            page.zoom = zoom;
            zooms::chosen(nova, thing);
        }
        Says::Sound { plays, silent } => page.sound = (plays, silent),
        // Only what the person has in front of them, and never for an agent.
        Says::Full(on) => {
            let may = on && !matches!(page.held, Holder::Agent(_)) && is_front;
            if may || web.full == Some(thing) {
                fill_screen(nova, may.then_some(thing));
            }
        }
        Says::Held(holder) => {
            page.held = holder;
            if let Holder::Agent(by) = holder {
                let was = page.hand.take().filter(|it| it.by.0 == by).map(|it| it.since);
                let hand = page.hand.insert(hand::Hand::new(by, spoke));
                hand.since = was.unwrap_or(hand.since);
            }
        }
        Says::Hand { at, presses } => page.hand.iter_mut().for_each(|h| {
            h.at = Some(at);
            h.presses += u32::from(presses);
        }),
        Says::YourTurn { words, .. } => page.hand.iter_mut().for_each(|h| h.turn = Some(words.clone())),
        Says::Failed(words) | Says::Died { words, back: false } => (page.loading, page.trouble) = (false, Some(words)),
        Says::Chord { key, ctrl, shift, alt } => {
            keys::from_page(nova, nova_pages::Chord { key, ctrl, shift, alt });
        }
        Says::Asks(dialog) => {
            // The words of an agent's page never take the keyboard.
            let takes = dialog.is_some() && !matches!(page.held, Holder::Agent(_));
            let text = dialog.as_ref().and_then(|d| d.text.clone());
            page.asks = dialog;
            // An agent's gets its words, too, and the person's keyboard stays where it is.
            nova.later(move |doc, _| {
                let field = view::reply_id(thing);
                if takes {
                    view::select(doc, &field, text.as_deref());
                } else if let (Some(node), Some(text)) = (doc.get_element_by_id(&field), &text) {
                    doc.set_input_value(node, text);
                }
            });
        }
        Says::Found { at, of } => page.find.iter_mut().for_each(|f| (f.at, f.of) = (at, of)),
        // An agent goes on in the page it has. Nothing comes up in front of the person for it.
        Says::Opened { page: new, address, .. } if matches!(page.held, Holder::Agent(_)) => {
            web.close(new);
            if address.starts_with("http") {
                web.with(thing, |pages, id| pages.go(id, &address));
            }
        }
        Says::Link { address, front } if page.mine && !matches!(page.held, Holder::Agent(_)) => {
            let name = words::address(&address).map_or_else(|| "New tab".into(), |(_, name)| name);
            crate::press::in_a_tab(nova, Some(front && is_front), move |n| {
                n.act(|d| d.page_as_tab(thing, Kind::Page { url: address, profile: Profile::Mine }, &name));
            });
        }
        Says::Opened { page, address, behind } => opened(nova, thing, page, address, behind),
        Says::Download { file, state } => loads::came(nova, thing, file, state),
        Says::Wishes(wish) => page.wish = wish.map(|wish| (wish, clock)),
        Says::Starts(it) => wishes::starts(nova, thing, it),
        Says::Refused(what) => wishes::refused(nova, thing, what),
        Says::Listens(all) => page.listens = all,
        Says::Asleep(on) => page.sleeps = on,
        Says::SignIn(form) => signed::form(nova, thing, form),
        Says::Offers(offer) => signed::offers(nova, thing, offer),
        Says::Signed { address, door, marks } => {
            let form = page.form_at.take().map(|it| it.0);
            let agreed = page.agreed.take().filter(|(_, site)| nova_pages::site_of(&address).as_ref() == Some(site));
            signed::came(nova, &address, door, marks);
            if let Some((by, site)) = agreed {
                signed::said(nova, by, &site, nova_model::SiteMay::Once);
            }
            signed::stood(nova, &address, form);
        }
        Says::AsPerson(on) => page.as_person = on,
        Says::HasMine(on) => page.has_mine = on,
        Says::Makes(far) => web.makes.iter_mut().filter(|it| it.thing == thing).for_each(|it| it.is_at(far)),
        Says::App(app) => slack::came(nova, thing, app),
        Says::WantsClose => nova.act(|d| d.settle(thing, true)),
        Says::WantsFront => nova.act(|d| d.go(View::Thing(thing))),
        _ => {}
    }
}

/// The person pressed in it. What was open over it closes.
fn pressed(nova: &mut Nova, thing: ThingId) {
    pressed_away(nova, thing);
    nova.focus_box();
}

/// The address is not typed any more.
fn pressed_away(nova: &mut Nova, thing: ThingId) {
    if page(nova, thing).is_some_and(|p| p.types) {
        types_no_more(nova, thing);
    }
}

fn types_no_more(nova: &mut Nova, thing: ThingId) {
    page_mut(nova, thing).into_iter().for_each(|page| (page.types, page.line) = (false, None));
}

/// An agent opened the address of a page that it has already. What is typed there stays.
pub fn anew(nova: &mut Nova, thing: ThingId) {
    let Some(address) = address_of(nova, thing).map(|(address, _)| address.to_owned()) else { return };
    let far = files::far::lies(nova, thing);
    if far.is_none() && address.starts_with("file:") && !nova.desk.is_here(thing) {
        return;
    }
    let address = far.unwrap_or(address);
    #[cfg(test)]
    web(nova).did(thing, format_args!("anew {address}"));
    seen(nova).with(thing, |pages, id| {
        if !pages.is_in_the_middle(id) {
            pages.go(id, &address);
        }
    });
}

/// The first page an engine asks about is not here.
fn not_here(nova: &mut Nova, thing: ThingId, id: Uuid) {
    let text = "This window doesn't have that page.".into();
    nova.ask(thing, Up::Paged { id, answer: PageAnswer { ok: false, text, pictures: vec![], ..Default::default() } });
}

/// What of this computer may not go away by itself now: what stands in a pane in front, and pages in the middle of something.
fn keeps(nova: &Nova) -> Vec<ThingId> {
    let in_front = nova.desk.tab().map_or(vec![], |tab| tab.panes()).into_iter().filter_map(|pane| pane.view.thing());
    let is_tool = |it: &ThingId| {
        nova.desk.thing(*it).is_some_and(|it| matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. }))
    };
    let web = seen(nova);
    let pages = web.open.iter().filter(|(_, page)| in_the_middle(web, page)).map(|(thing, _)| *thing);
    let mut all: Vec<_> = in_front.filter(is_tool).chain(pages).collect();
    all.retain(|&it| nova.road_for(it) == Some(HERE));
    all.sort();
    all.dedup();
    all
}

fn in_the_middle(web: &Web, page: &Page) -> bool {
    let there = web.pages.as_ref().zip(page.id);
    page.sound.0 || !page.listens.is_empty() || there.is_some_and(|(pages, id)| pages.is_in_the_middle(id))
}

/// Whether it sleeps and could close, and nothing would be lost. Before its sleep it was asked for what the window does not
/// know: a film, a call, words in a form.
fn sleeps_empty(web: &Web, page: &Page) -> bool {
    let there = web.pages.as_ref().zip(page.id);
    let asks = page.asks.is_some() || page.wish.is_some() || page.starts.is_some();
    page.sleeps && !asks && !in_the_middle(web, page) && there.is_none_or(|(pages, id)| pages.loses_nothing(id))
}

/// The pages that do something now, or in which something would be lost: a sweep of the tabs leaves them.
pub fn needed(nova: &Nova) -> BTreeSet<ThingId> {
    let web = seen(nova);
    let asks = |page: &Page| page.asks.is_some() || page.wish.is_some() || page.starts.is_some();
    let comes = |page: &Page| page.load.as_ref().is_some_and(loads::comes);
    let needs = |page: &Page| asks(page) || hand::wants_me(page) || comes(page) || in_the_middle(web, page);
    web.open.iter().filter(|(_, page)| needs(page)).map(|(it, _)| *it).collect()
}

/// Which pages could close, and nothing would be lost. `keeps`: what may not go away.
fn sleep_empty(nova: &Nova, keeps: &[ThingId]) -> Vec<ThingId> {
    let web = seen(nova);
    let its = |it: &ThingId| !keeps.contains(it) && nova.road_for(*it) == Some(HERE);
    let empty = web.open.iter().filter(|(it, page)| its(it) && sleeps_empty(web, page));
    let mut all: Vec<_> = empty.map(|(it, _)| *it).collect();
    all.sort();
    all
}

/// The engine hears which pages are alive here, and at which of them an agent waits for the person.
fn tell_alive(nova: &mut Nova, mut alive: Vec<ThingId>, mut yours: Vec<Yours>) {
    alive.retain(|&page| nova.road_for(page) == Some(HERE));
    yours.retain(|it| nova.road_for(it.page) == Some(HERE) && nova.road_for(it.by) == Some(HERE));
    if seen(nova).alive != alive {
        web(nova).alive.clone_from(&alive);
        nova.ask_road(HERE, Up::Pages(alive));
    }
    let web_now = seen(nova);
    let awake = web_now.open.iter().filter(|(_, page)| !sleeps_empty(web_now, page)).map(|(it, _)| *it).collect();
    nova.desk.pages_awake(awake);
    let keeps = keeps(nova);
    let rests = sleep_empty(nova, &keeps);
    if seen(nova).rests != rests {
        web(nova).rests.clone_from(&rests);
        nova.ask_road(HERE, Up::Rests(rests));
    }
    let said = seen(nova);
    // With no page here and nothing to keep the engine thinks the same without a word: a window that starts asks nothing.
    let counts = said.keeps.is_some() || !keeps.is_empty() || !said.alive.is_empty();
    if counts && said.keeps.as_ref() != Some(&keeps) {
        web(nova).keeps = Some(keeps.clone());
        nova.ask_road(HERE, Up::Keeps(keeps));
    }
    if seen(nova).yours != yours {
        web(nova).yours.clone_from(&yours);
        nova.ask_road(HERE, Up::Yours(yours));
    }
}

/// Everything closes. What was signed in stays signed in.
pub fn leave(nova: &mut Nova) {
    allow::leave(nova);
    let web = web(nova);
    web.open.clear();
    web.was.clear();
    web.pages = None;
}
