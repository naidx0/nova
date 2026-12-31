//! The page where a service asks the person for their Allow, in Nova's own browser and with their own sign-ins. It is no
//! `Page` among the open ones: those have a thing that engines, agents, the history and the list of tabs know. This one has
//! only the id of its service there, and what stands here is all that is known of it. Its address never leaves this file but
//! for the browser that the person asks for.

use std::collections::HashMap;

use nova_desk::{Over, View};
use nova_model::ServerId;
use nova_model::servers::Login;
use nova_pages::{Dialog, News as Says, PageId, Pages, Profile};
use stencil_ui::{Document, Event, NodeId, ui};

use super::{Web, keys, known, loads, seat, seen, start, view, web};
use crate::areas::Area;
use crate::control::{self, connect};
use crate::first;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, soon};
use crate::start::Icon;

/// In sight there until the Allow is given: for a service that refuses this browser, and for who is signed in only in the other.
const OTHER: &str = "Use your other browser";

#[derive(Default)]
pub struct Allows {
    all: HashMap<ServerId, Allow>,
    /// The page that has the keyboard.
    pub(super) keyboard: Option<PageId>,
    /// A test has no engine for pages, and gives them numbers.
    #[cfg(test)]
    pub(super) pretends: Option<u32>,
}

struct Allow {
    /// As the service gave it. A second browser goes on with the same sign-in.
    visit: String,
    /// Where the service sends the person when they are done. The engine listens there.
    back: Option<String>,
    /// The page and what it opened, the last one in front.
    pages: Vec<One>,
    /// The engine said that it waits. Before that nothing is over.
    waited: bool,
    /// What lay over the tabs where it was pressed.
    over: Over,
    /// Nobody pressed for it, and since when it is there. It gets the keyboard with a press, or when somebody comes back to it.
    itself: Option<f64>,
}

struct One {
    id: PageId,
    /// Whose page it is. No more of its address is kept.
    site: String,
    loading: bool,
    /// The service has sent the person back, and the rest is between the engine and the service.
    done: bool,
    trouble: Option<String>,
    asks: Option<Dialog>,
    back: bool,
}

impl One {
    fn new(id: PageId, address: &str) -> Self {
        let site = known::site(address).to_owned();
        Self { id, site, loading: true, done: false, trouble: None, asks: None, back: false }
    }
}

/// Where the sign-in ends, out of its own address.
pub(super) fn way_back(visit: &str) -> Option<String> {
    let query = visit.split_once('?')?.1;
    let its = query.split('&').find_map(|it| it.strip_prefix("redirect_uri="))?;
    let its = its.replace("%3A", ":").replace("%3a", ":").replace("%2F", "/").replace("%2f", "/");
    ["http://127.0.0.1:", "http://localhost:"].iter().any(|here| its.starts_with(here)).then_some(its)
}

fn allow(nova: &Nova, id: ServerId) -> Option<&Allow> {
    seen(nova).allows.all.get(&id)
}

/// Which of them stands in front.
pub(super) fn front(nova: &Nova) -> Option<ServerId> {
    if let View::Allow(id) = nova.desk.front() { Some(id) } else { None }
}

/// A test has pages here from now on.
#[cfg(test)]
pub fn pretends(nova: &mut Nova) {
    web(nova).allows.pretends = Some(100);
}

/// Keys go to such a page now.
#[cfg(test)]
pub fn has_keys(nova: &Nova) -> bool {
    seen(nova).allows.keyboard.is_some()
}

#[cfg(test)]
pub(super) fn visit_of(nova: &Nova, id: ServerId) -> String {
    allow(nova, id).expect("its page").visit.clone()
}

pub fn is(view: View) -> bool {
    matches!(view, View::Allow(_))
}

/// The page of this sign-in in a tab in front. False where Nova can show none.
pub fn opens(nova: &mut Nova, id: ServerId, visit: &str) -> bool {
    if nova.small {
        return false;
    }
    let Some(page) = makes(nova, visit) else { return false };
    let itself = first::round::began_itself(nova, id).then_some(nova.clock);
    let over = nova.act(|d| d.opens_allow(id));
    let pages = vec![One::new(page, visit)];
    let it = Allow { visit: visit.into(), back: way_back(visit), pages, waited: false, over, itself };
    if let Some(old) = web(nova).allows.all.insert(id, it) {
        closes(nova, old);
    }
    nova.focus_box();
    if itself.is_some() {
        nova.no_keys();
    }
    true
}

fn makes(nova: &mut Nova, address: &str) -> Option<PageId> {
    #[cfg(test)]
    if let Some(n) = &mut web(nova).allows.pretends {
        *n += 1;
        return Some(PageId(*n));
    }
    start(nova).then(|| seen(nova).pages.as_ref().map(|pages| pages.open(Profile::Mine, address)))?
}

fn closes(nova: &mut Nova, it: Allow) {
    it.pages.iter().for_each(|page| web(nova).close(page.id));
}

/// Before each picture, also in the small window: a page goes with its sign-in, and a sign-in with its page.
pub fn turn(nova: &mut Nova) {
    if seen(nova).allows.all.is_empty() {
        return;
    }
    let here = front(nova);
    if seen(nova).allows.all.iter().any(|(id, it)| it.itself.is_some_and(|at| nova.down > at || here != Some(*id))) {
        let down = nova.down;
        let all = web(nova).allows.all.iter_mut();
        all.for_each(|(id, it)| it.itself = it.itself.filter(|at| down <= *at && here == Some(*id)));
    }
    let ids: Vec<_> = seen(nova).allows.all.keys().copied().collect();
    for id in ids {
        let there = nova.desk.server(id).filter(|it| it.on);
        let (waits, gone) = (there.is_some_and(|it| it.login == Some(Login::Waiting)), there.is_none());
        let Some(it) = allow(nova, id) else { continue };
        if gone || it.waited && !waits {
            ends(nova, id, true);
        } else if !nova.desk.has_tab(View::Allow(id)) {
            // Closed in whichever way a tab closes.
            let it = web(nova).allows.all.remove(&id);
            // Behind the Allow the engine does the rest, with or without the tab.
            let given = it.as_ref().is_some_and(|it| it.pages.iter().any(|page| page.done));
            it.into_iter().for_each(|it| closes(nova, it));
            if !given {
                connect::shut(nova, id);
            }
        } else if waits && !it.waited {
            web(nova).allows.all.get_mut(&id).into_iter().for_each(|it| it.waited = true);
        }
    }
}

/// `back`: to where the person pressed, with what lay over the tabs there.
fn ends(nova: &mut Nova, id: ServerId, back: bool) -> Option<String> {
    let it = web(nova).allows.all.remove(&id)?;
    let (visit, over) = (it.visit.clone(), if back { it.over } else { Over::Nothing });
    closes(nova, it);
    let was = nova.desk.over();
    nova.act_then_type(|d| d.ends_allow(id, over));
    if was != Over::Settings && nova.desk.over() == Over::Settings {
        // They begin with their first page, and it was pressed on this one.
        control::open(nova, control::List::Connected);
    }
    Some(visit)
}

/// Slack asks an admin first, and that can take days. The person said so, as nothing else does.
fn waits_for_admin(nova: &mut Nova, id: ServerId) {
    if ends(nova, id, true).is_some() {
        connect::shut(nova, id);
        nova.act(|d| d.slack_waits(true));
    }
}

/// The same sign-in goes on there.
fn elsewhere(nova: &mut Nova, id: ServerId) {
    if let Some(visit) = ends(nova, id, true) {
        connect::outside(nova, id, visit);
    }
}

/// Everything closes.
pub fn leave(nova: &mut Nova) {
    let all: Vec<_> = std::mem::take(&mut web(nova).allows.all).into_iter().collect();
    for (id, it) in all {
        closes(nova, it);
        connect::shut(nova, id);
    }
}

/// What such a page says of itself. True: it was one, and nobody else hears of it. What is not named here is not answered:
/// it is in no history, brings no file, starts no program and offers no password to be kept.
pub fn hear(nova: &mut Nova, id: PageId, says: &Says) -> bool {
    let its = |it: &Allow| it.pages.iter().position(|page| page.id == id);
    let Some((server, at)) = seen(nova).allows.all.iter().find_map(|(server, it)| Some((*server, its(it)?))) else {
        return false;
    };
    match says {
        // They stay in this tab, and what opened them can still talk with them.
        Says::Opened { page, address, .. } => adds(nova, server, One::new(*page, address)),
        Says::Link { address, .. } => {
            if let Some(page) = makes(nova, address) {
                adds(nova, server, One::new(page, address));
            }
        }
        Says::WantsClose if at > 0 => drops(nova, server, at),
        Says::Wishes(Some(wish)) => {
            seen(nova).pages.iter().for_each(|pages| pages.lets(&wish.origin, wish.what, false));
        }
        Says::Chord { key, ctrl, shift, alt } => {
            keys::from_page(nova, nova_pages::Chord { key: *key, ctrl: *ctrl, shift: *shift, alt: *alt });
        }
        Says::Cursor(shape) => {
            let shape = *shape;
            nova.later(move |doc, _| view::shaped(doc, &node_id(id), shape));
        }
        #[cfg(target_os = "macos")]
        Says::Focus(true) => {
            web(nova).allows.all.get_mut(&server).into_iter().for_each(|it| it.itself = None);
            pressed(nova, server)
        }
        Says::Download { .. } => loads::of_nobody(nova, says.clone()),
        Says::Address(_)
        | Says::Loading
        | Says::Loaded { .. }
        | Says::CanGo { .. }
        | Says::Failed(_)
        | Says::Died { .. }
        | Says::Asks(_) => {
            let Some(it) = web(nova).allows.all.get_mut(&server) else { return true };
            let (back, page) = (it.back.as_deref(), &mut it.pages[at]);
            match says {
                Says::Address(address) => {
                    page.done |= back.is_some_and(|back| address.starts_with(back));
                    if !page.done {
                        page.site = known::site(address).to_owned();
                    }
                }
                Says::Loading => (page.loading, page.trouble) = (true, None),
                Says::Loaded { .. } => page.loading = false,
                Says::CanGo { back, .. } => page.back = *back,
                Says::Failed(why) | Says::Died { words: why, back: false } if !page.done => {
                    (page.loading, page.trouble) = (false, Some(why.clone()));
                }
                Says::Asks(asks) => page.asks.clone_from(asks),
                _ => {}
            }
        }
        _ => {}
    }
    true
}

fn adds(nova: &mut Nova, id: ServerId, page: One) {
    if let Some(it) = web(nova).allows.all.get_mut(&id) {
        it.pages.push(page);
    }
}

fn drops(nova: &mut Nova, id: ServerId, at: usize) {
    let Some(it) = web(nova).allows.all.get_mut(&id) else { return };
    let page = it.pages.remove(at);
    web(nova).close(page.id);
}

/// The person pressed in the page, which the window does not hear on a Mac.
#[cfg(target_os = "macos")]
fn pressed(nova: &mut Nova, id: ServerId) {
    let shown = move |n: &Nova| n.desk.tab()?.pane_of(View::Allow(id));
    if !nova.desk.focused() || nova.unseen || shown(nova).is_none() {
        return;
    }
    nova.later(move |doc, _| {
        doc.dismiss_top_layer();
        soon(doc, move |n| {
            if let Some(pane) = shown(n) {
                n.act_then_type(|d| d.focus_pane(pane));
            }
        });
    });
}

fn node_id(page: PageId) -> String {
    format!("allow-{}", page.0)
}

fn top(nova: &Nova, id: ServerId) -> Option<&One> {
    allow(nova, id)?.pages.last()
}

/// The page in front and its place, when it is what one types in.
pub(super) fn types(doc: &Document, nova: &Nova) -> Option<(PageId, NodeId)> {
    let its = allow(nova, front(nova)?).filter(|it| it.itself.is_none())?;
    let page = its.pages.last().filter(|it| it.asks.is_none() && it.trouble.is_none() && !it.done)?;
    Some((page.id, doc.get_element_by_id(&node_id(page.id))?))
}

fn back(nova: &mut Nova, id: ServerId) {
    let Some(it) = allow(nova, id) else { return };
    let (at, page) = (it.pages.len() - 1, &it.pages[it.pages.len() - 1]);
    match page.back {
        true => {
            let page = page.id;
            seen(nova).pages.iter().for_each(|pages| pages.back(page));
        }
        false if at > 0 => drops(nova, id, at),
        false => {}
    }
}

fn again(nova: &mut Nova, id: ServerId) {
    let Some(page) = web(nova).allows.all.get_mut(&id).and_then(|it| it.pages.last_mut()) else { return };
    (page.trouble, page.loading) = (None, true);
    let page = page.id;
    seen(nova).pages.iter().for_each(|pages| Pages::reload(pages, page));
}

fn answers(nova: &mut Nova, id: ServerId, yes: bool) {
    let Some(page) = web(nova).allows.all.get_mut(&id).and_then(|it| it.pages.last_mut()) else { return };
    // It gets no words: nobody types any into a question of a page here.
    let (page, yes) = (page.id, yes && page.asks.take().is_none_or(|it| it.text.is_none()));
    seen(nova).pages.iter().for_each(|pages| pages.answer(page, yes, None));
    nova.focus_box();
}

/// Its line in the head of the pane: whose page it is, and the way out. The address itself nobody can take from there.
pub(super) fn line(doc: &mut Document, at: NodeId, nova: &Nova, id: ServerId) -> NodeId {
    let page = top(nova, id);
    let slack = nova.desk.server(id).is_some_and(|it| it.reach.is_slack());
    let goes_back = page.is_some_and(|it| it.back && !it.done) || allow(nova, id).is_some_and(|it| it.pages.len() > 1);
    let (site, loading) = page.map_or(("", false), |it| (&*it.site, it.loading && it.trouble.is_none() && !it.done));
    ui!(retain doc, at =>
        <div class="page-line-top">
            <button class="icon" title="Back" aria-label="Back" disabled={!goes_back} on:click={press(move |n| back(n, id))}><i:arrow-left/></button>
            <p class="page-address allow-site" title={site}><b class:shone={loading}>{site}</b><span class="fades"></span></p>
            if !page.is_some_and(|it| it.done) && slack { <button id="allow-admin" class="act" on:click={press(move |n| waits_for_admin(n, id))}>"An admin has to allow it"</button> }
            // Behind the Allow there is nothing left to do there. At Slack the person signed in here a moment ago.
            else if !page.is_some_and(|it| it.done) { <button id="allow-other" class="act" on:click={press(move |n| elsewhere(n, id))}>{OTHER}</button> }
        </div>
    )
}

pub struct Pane {
    id: ServerId,
    at: NodeId,
}

impl Pane {
    pub fn new(at: NodeId, id: ServerId) -> Self {
        Self { id, at }
    }
}

impl Area for Pane {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Web>() && !news.any(|show| matches!(show, nova_desk::Show::Tabs)) {
            return;
        }
        let id = self.id;
        let page = top(nova, id);
        let sits = page.filter(|it| !it.done).map(|it| it.id);
        let mut place = NodeId::default();
        ui!(retain doc, self.at =>
            <div class="web">
                <div class="page-room">
                    for page in sits.as_slice(), key = page.0 {
                        <div ref={&mut place} id={node_id(*page)} class="page-lies" class:page-gone={top(nova, id).is_some_and(|it| it.trouble.is_some())} role="document" aria-label="Sign in"
                            on:pointerdown={move |doc: &mut Document, _: &mut Event| {
                                doc.blur();
                                hand(doc, Nova::focus_box);
                            }}></div>
                    }
                    <div class="page-over-place">
                        if let Some(it) = page {
                            if it.done {
                                <div class="page-trouble" role="status"><p>"Signing you in"</p></div>
                            } else if let Some(why) = &it.trouble {
                                <div class="page-trouble">
                                    <p>{why}</p>
                                    <div class="page-ways"><button id="allow-again" class="act page-way" on:click={press(move |n| again(n, id))}>"Try again"</button></div>
                                </div>
                            } else if let Some(asks) = &it.asks {
                                <div class="page-over page-waits">
                                    <div class="glass page-asks" role="dialog" aria-label="The page asks">
                                        <span class="page-who">{format!("{} asks", it.site)}</span>
                                        <p>{&asks.words}</p>
                                        <div class="page-ends">
                                            if asks.choice { <button id="allow-no" class="act page-way" on:click={press(move |n| answers(n, id, false))}>"No"</button> }
                                            <button id="allow-yes" class="act page-way main page-does" on:click={press(move |n| answers(n, id, true))}>{if asks.choice { "Yes" } else { "Good" }}</button>
                                        </div>
                                    </div>
                                </div>
                            }
                        }
                    </div>
                </div>
            </div>
        );
        if let Some((pages, page)) = seen(nova).pages.as_ref().zip(sits) {
            seat::sit(doc, place, pages, page);
        }
    }
}
