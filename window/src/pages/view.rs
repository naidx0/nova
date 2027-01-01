//! A page in its pane: where it can go, its address, the room it is drawn in, and what lies over it.

use nova_desk::View;
use nova_model::{ThingId, files};
use nova_pages::{LEAVES, PageId, Pages, fills_the_screen};
use stencil_ui::{Document, Event, EventKind, Key, Modifiers, NodeId, Sheet, sheet, ui};

use super::{
    Find, Web, extensions, hand, kept, loads, makes, of, page, page_mut, pressed, pressed_away, seat, seen, signed,
    slack, typed, wishes,
};
use super::{does, fresh};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand as gives, open, press, typing};
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("pages.css");

pub fn address_id(thing: ThingId) -> String {
    format!("address-{thing}")
}

pub fn reply_id(thing: ThingId) -> String {
    format!("reply-{thing}")
}

fn find_id(thing: ThingId) -> String {
    format!("page-find-{thing}")
}

pub fn node_id(thing: ThingId) -> String {
    format!("page-{thing}")
}

/// The keyboard is there, and what stands there is typed over. `says`: what stands there first, for the kit does not take
/// it from the field's own `value`.
pub fn select(doc: &mut Document, id: &str, says: Option<&str>) {
    if let Some(field) = doc.get_element_by_id(id) {
        says.into_iter().for_each(|says| doc.set_input_value(field, says));
        doc.focus(field);
        doc.select_input(field);
    }
}

/// Whether its line stands in the head of its pane instead of a name.
pub fn has_line(nova: &Nova, view: View) -> bool {
    super::allow::is(view) || of(nova, view).is_some()
}

/// In the side of a session the head has the names, and the line stands below them.
pub fn is_tool(nova: &Nova, view: View) -> bool {
    nova.desk.tab().is_some_and(|t| t.pane_of(view).is_some_and(|pane| !t.tools(pane).is_empty()))
}

/// Where it can go and where it is.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, view: View) -> NodeId {
    if let View::Allow(id) = view {
        return super::allow::line(doc, at, nova, id);
    }
    let Some(thing) = of(nova, view) else { return at };
    let page = page(nova, thing);
    let (back, forward) = page.map_or((false, false), |p| (p.back, p.forward));
    let types = page.is_some_and(|p| p.types);
    let loading = page.is_some_and(|p| p.loading) && seen(nova).trouble.is_none();
    let address = page.map_or_else(|| super::address_of(nova, thing).map_or("", |(a, _)| a), |p| &p.address).to_owned();
    let zoom = page.map(|p| (p.zoom * 100.0).round()).filter(|zoom| *zoom != 100.0);
    let (before, site, after) =
        extensions::whose(nova, &address).map_or_else(|| parts(&address), |name| ("", name, ""));
    // What it calls itself, and until it does, where in the site it is.
    let name = page.filter(|p| p.named != super::Named::Elsewhere).map_or("", |p| p.title.trim());
    let name = if name.is_empty() || name == site { after } else { name };
    // What stands there is the last that one saw of it.
    let name = if nova.desk.is_here(thing) && crate::files::stopped(nova, &address) { "Stopped" } else { name };
    ui!(retain doc, at =>
        <div class="page-line-top">
            <button class="icon" title="Back" aria-label="Back" disabled={!back} on:click={press(move |n| super::back(n, thing))}><i:arrow-left/></button>
            <button class="icon" title="Forward" aria-label="Forward" disabled={!forward} on:click={press(move |n| seen(n).with(thing, Pages::forward))}><i:arrow-right/></button>
            if loading { <button class="icon" title="Stop" aria-label="Stop" on:click={press(move |n| stop(n, thing))}><i:x/></button> }
            else { <button class="icon" title="Reload" aria-label="Reload" on:click={press(move |n| again(n, thing))}><i:refresh-cw/></button> }
            if types {
                <input id={address_id(thing)} class="types page-types" aria-label="Address" placeholder={fresh::HINT}
                    on:input={move |doc: &mut Document, ev: &mut Event| {
                        let text = doc.input_value(ev.current).to_owned();
                        gives(doc, move |n| typed::letter(n, thing, text));
                    }}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        if ev.key == Some(Key::Enter) {
                            ev.prevent();
                            let stands = doc.input_value(ev.current).to_owned();
                            // What is meant is read before the line is forgotten with the keyboard.
                            open(doc, move |n| typed::enter(n, thing, &stands));
                            doc.blur();
                        }
                        if let Some(Key::Down | Key::Up) = ev.key && ev.mods == Modifiers::default() {
                            ev.prevent();
                            typed::without(doc, ev.current);
                            let down = ev.key == Some(Key::Down);
                            gives(doc, move |n| typed::step(n, thing, down));
                        }
                    }}
                    on:blur={move |doc: &mut Document, _: &mut Event| gives(doc, move |n| {
                        pressed_away(n, thing);
                    })}/>
            } else {
                <button class="page-address" title={address.clone()} aria-label={if loading { format!("Address, {address}, loading") } else { format!("Address, {address}") }}
                    on:click={press(move |n| super::edit_address(n, thing))}>
                    if !before.is_empty() { <span class="page-plain">{before}</span> }
                    <b class:shone={loading}>{site}</b>
                    <span class="fades">{name}</span>
                </button>
            }
            {|doc: &mut Document, at| kept::sound(doc, at, nova, thing)}
            {|doc: &mut Document, at| kept::star(doc, at, nova, thing)}
            {|doc: &mut Document, at| signed::whose(doc, at, nova, thing)}
            if let Some(zoom) = zoom {
                <button class="act bare" title="Back to its own size" on:click={press(move |n| seen(n).with(thing, |pages, id| pages.zoom(id, 1.0)))}>{format!("{zoom}%")}</button>
            }
            {|doc: &mut Document, at| extensions::signs(doc, at, nova, thing)}
        </div>
    )
}

type MenuAction = fn(&mut Nova, ThingId);

/// What its menu can do with it, before what it can do with every pane.
pub const MENU: [(Icon, &str, &str, MenuAction); 5] = [
    (Icon::Spark, "Give it to an agent", "Ctrl+Shift+J", |nova, thing| seen(nova).with(thing, Pages::gives)),
    (Icon::Search, "Find in the page", "Ctrl+F", find),
    (Icon::Network, "What this page does", "", does::opens),
    (Icon::Copy, "Copy the address", "", |nova, thing| {
        if let Some(address) = page(nova, thing).map(|p| p.address.clone()) {
            nova.copy(address)
        }
    }),
    (Icon::ExternalLink, "Open in your browser", "", elsewhere),
];

fn elsewhere(nova: &mut Nova, thing: ThingId) {
    if let Some(address) = page(nova, thing).map(|p| p.address.clone()).filter(|a| a.starts_with("http")) {
        nova.system(move |host| _ = host.open_url(&address));
    }
}

/// On this computer or in this house, where nobody has a certificate.
fn near(site: &str) -> bool {
    let name = site.rsplit_once(':').map_or(site, |(name, _)| name);
    name == "localhost"
        || name.ends_with(".local")
        || name.ends_with(".localhost")
        || name.parse::<std::net::Ipv4Addr>().is_ok()
}

/// An address without what is the same for all: what stands before the site, the site, and the rest.
fn parts(address: &str) -> (&str, &str, &str) {
    let (before, site, after) = files::parts(address);
    let usual = before == "https://" || before == "http://" && near(site);
    (if usual { "" } else { before }, site, if after == "/" { "" } else { after })
}

/// Loads it again, also one that could not be shown.
pub fn again(nova: &mut Nova, thing: ThingId) {
    loads(nova, thing, "again", Pages::reload);
}

/// The server at this address of this computer ends, or answers again. A page that could not be shown comes back by itself,
/// and one that is there stays as one left it.
pub fn runs(nova: &mut Nova, url: &str, on: bool) {
    let port = files::door(url);
    let its =
        super::web(nova).open.iter().filter(|(_, it)| on && it.trouble.is_some() && files::door(&it.address) == port);
    let all: Vec<_> = its.map(|(thing, _)| *thing).collect();
    all.into_iter().for_each(|it| again(nova, it));
}

/// The same without anything that was kept of it.
pub fn afresh(nova: &mut Nova, thing: ThingId) {
    loads(nova, thing, "afresh", Pages::afresh);
}

fn loads(nova: &mut Nova, thing: ThingId, _how: &str, does: fn(&Pages, PageId)) {
    #[cfg(test)]
    super::web(nova).did(thing, _how);
    // So does one that was stopped before it was its turn.
    if page(nova, thing).is_some_and(|p| p.trouble.is_some() || p.begun.is_none())
        && let Some(page) = page_mut(nova, thing)
    {
        (page.trouble, page.loading) = (None, true);
    }
    seen(nova).with(thing, does);
}

/// The person says that it is the right site though it cannot prove it.
fn anyway(nova: &mut Nova, thing: ThingId) {
    loads(nova, thing, "anyway", Pages::anyway);
}

/// What came of it until now stays.
fn stop(nova: &mut Nova, thing: ThingId) {
    if let Some(page) = page_mut(nova, thing) {
        page.loading = false;
    }
    seen(nova).with(thing, |pages, id| pages.stop(id));
}

/// A shape by its Windows number, for the page of this thing.
pub fn cursor(doc: &mut Document, thing: ThingId, shape: u32) {
    shaped(doc, &node_id(thing), shape);
}

pub fn shaped(doc: &mut Document, id: &str, shape: u32) {
    let name = match shape {
        32513 => "text",
        32649 => "pointer",
        32648 => "not-allowed",
        32646 => "move",
        32644 => "ew-resize",
        32645 => "ns-resize",
        32642 => "nwse-resize",
        32643 => "nesw-resize",
        32515 => "crosshair",
        _ => "default",
    };
    if let Some(node) = doc.get_element_by_id(id) {
        doc.set_style(node, format!("cursor: {name}"));
    }
}

/// What stands in the pane.
pub struct Page {
    thing: ThingId,
    at: NodeId,
    top: NodeId,
    bar: NodeId,
    page: NodeId,
    over: NodeId,
    sits: bool,
}

impl Page {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId, nova: &Nova) -> Self {
        let [mut top, mut bar, mut page, mut over] = [NodeId::default(); 4];
        let at = ui!(retain doc, at =>
            <div class="web">
                <div ref={&mut top} class="page-top"></div>
                <div ref={&mut bar} class="page-bar-place"></div>
                <div class="page-room">
                    <div ref={&mut page} id={node_id(thing)} class="page-lies" role="document" aria-label={nova.desk.look(View::Thing(thing)).name}
                        on:pointerdown={move |doc: &mut Document, _: &mut Event| {
                            doc.blur();
                            gives(doc, move |n| pressed(n, thing));
                        }}></div>
                    <div ref={&mut over} class="page-over-place"></div>
                </div>
            </div>
        );
        crate::glide::holds(doc, page);
        Self { thing, at, top, bar, page, over, sits: false }
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Web>() && !news.any(|show| matches!(show, nova_desk::Show::Tabs)) {
            return;
        }
        let (thing, web) = (self.thing, seen(nova));
        if let Some((pages, id)) = web.pages.as_ref().zip(web.id(thing)).filter(|_| !self.sits) {
            self.sits = true;
            seat::sit(doc, self.page, pages, id);
            // Only what really lies over the page holds a press back.
            let shows = pages.last(id).is_some_and(|last| super::glass::was(doc, self.page, &last));
            pages.shows_last(id, shows);
            for (kind, over) in [(EventKind::PointerEnter, true), (EventKind::PointerLeave, false)] {
                let pages = pages.clone();
                // At once: the system hands the very same move to the page next.
                doc.on_event(self.page, kind, move |_, _| pages.under_pointer(over.then_some(id)));
            }
        }
        // A file has its own line there.
        let tool =
            is_tool(nova, View::Thing(thing)) && nova.desk.thing(thing).is_none_or(|it| it.kind.file().is_none());
        doc.toggle_class(self.at, "web-tool", tool);
        ui!(retain doc, self.top => <div class="page-top-in">if tool { {|doc: &mut Document, at| line(doc, at, nova, View::Thing(thing))} }</div>);
        let barred = kept::has_bar(nova, thing);
        doc.toggle_class(self.at, "web-barred", barred);
        // Nothing covers what is to be pressed at Slack.
        doc.toggle_class(self.at, "web-guides", slack::is_at(nova, thing));
        ui!(retain doc, self.bar => <div>if barred { {|doc: &mut Document, at| kept::bar(doc, at, nova, thing)} }</div>);
        let page = page(nova, thing);
        let trouble = page.and_then(|p| p.trouble.as_deref()).or(web.trouble.as_deref()).map(str::to_owned);
        // What one saw of it can still be read. Not where somebody else may stand on the way.
        let before = super::glass::shows_before(doc, self.page);
        let keeps = trouble.is_some() && web.trouble.is_none() && !page.is_some_and(|p| p.unproven) && before;
        doc.toggle_class(self.page, "page-gone", trouble.is_some() && !keeps);
        ui!(retain doc, self.over =>
            <div class="page-overs">
                if page.is_some_and(|p| p.address.contains("tidepool.example")) { {|doc: &mut Document, at| crate::vault::site(doc, at, nova)} }
                if let Some((_, goes)) = web.whose.filter(|_| web.full == Some(thing)) {
                    <div class="page-whose" class:goes={goes}>
                        <div class="glass floats" role="status">
                            <p>{fills_the_screen(page.map_or("", |it| &it.address))}</p>
                            <span class="page-leaves">{LEAVES}</span>
                        </div>
                    </div>
                }
                if before && trouble.is_none() { <p class="page-was">"This is how you left it. The page is still loading."</p> }
                if let Some(why) = &trouble {
                    <div class="page-trouble" class:page-keeps={keeps}>
                        <p>{why}</p>
                        if page.is_some_and(|p| p.unproven) { <p>"Somebody on the way could show you another site and read what you type there."</p> }
                        <div class="page-ways">
                            if web.trouble.is_none() { <button class="act page-way" on:click={press(move |n| again(n, thing))}>"Try again"</button> }
                            if page.is_some_and(|p| p.unproven) { <button class="act page-way" data-does="anyway" on:click={press(move |n| anyway(n, thing))}>"Open it anyway"</button> }
                            if page.is_some_and(|p| p.address.starts_with("http")) { <button class="act page-way" on:click={press(move |n| elsewhere(n, thing))}>"Open in your browser"</button> }
                        </div>
                    </div>
                }
                <div>{|doc: &mut Document, at| loads::draw(doc, at, nova, thing, true)}</div>
                <div>{|doc: &mut Document, at| hand::frame(doc, at, nova, thing)}</div>
                <div>{|doc: &mut Document, at| loads::draw(doc, at, nova, thing, false)}</div>
                <div>{|doc: &mut Document, at| signed::foot(doc, at, nova, thing)}</div>
                if slack::is_at(nova, thing) {
                    <div>{|doc: &mut Document, at| slack::foot(doc, at, nova, thing)}</div>
                } else {
                    <div>{|doc: &mut Document, at| makes::foot(doc, at, nova, thing)}</div>
                }
                <div>{|doc: &mut Document, at| wishes::draw(doc, at, nova, thing)}</div>
                if typed::any(nova, thing) { <div>{|doc: &mut Document, at| typed::offers(doc, at, nova, thing)}</div> }
                if page.is_some_and(|p| p.asks.is_some()) { <div class="page-over page-waits">{|doc: &mut Document, at| asks(doc, at, nova, thing)}</div> }
                else if page.is_some_and(|p| p.hangs && p.trouble.is_none()) { <div class="page-over">{|doc: &mut Document, at| hangs(doc, at, nova, thing)}</div> }
                else if page.is_some_and(|p| p.find.is_some()) { <div class="page-over">{|doc: &mut Document, at| finds(doc, at, nova, thing)}</div> }
                else if page.is_some_and(|p| p.does_now.is_some()) { <div class="page-over">{|doc: &mut Document, at| does::draw(doc, at, nova, thing)}</div> }
            </div>
        );
    }
}

/// The page asks something and waits for the answer. Nothing else can be done in it until then.
fn asks(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let Some((page, asks)) = page(nova, thing).and_then(|p| Some((p, p.asks.as_ref()?))) else { return at };
    let site = nova_desk::words::address(&page.address).map_or_else(|| "The page".into(), |(_, name)| name);
    let says = move |doc: &mut Document, yes: bool| {
        let words = doc.get_element_by_id(&reply_id(thing)).map(|field| doc.input_value(field).to_owned());
        gives(doc, move |n| answer(n, thing, yes, words));
    };
    ui!(retain doc, at =>
        <div class="glass page-asks" role="dialog" aria-label="The page asks">
            <span class="page-who">{format!("{site} asks")}</span>
            <p>{&asks.words}</p>
            if asks.text.is_some() {
                <input id={reply_id(thing)} class="types page-reply" aria-label="Answer"
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        if ev.key == Some(Key::Enter) {
                            ev.prevent();
                            says(doc, true);
                        }
                    }}/>
            }
            <div class="page-ends">
                if asks.choice { <button id="page-no" class="act page-way" on:click={move |doc: &mut Document, _: &mut Event| says(doc, false)}>"No"</button> }
                <button id="page-yes" class="act page-way main page-does" on:click={move |doc: &mut Document, _: &mut Event| says(doc, true)}>{if asks.choice { "Yes" } else { "Good" }}</button>
            </div>
        </div>
    )
}

/// The page is at something and hears nobody. One can wait, or end that.
fn hangs(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let site = page(nova, thing).and_then(|p| nova_desk::words::address(&p.address));
    let site = site.map_or_else(|| "The page".into(), |(_, name)| name);
    ui!(retain doc, at =>
        <div class="glass page-asks page-hangs" role="alert">
            <p>{format!("{site} does not answer.")}</p>
            <div class="page-ends">
                <button class="act page-way" on:click={press(move |n| page_mut(n, thing).into_iter().for_each(|p| p.hangs = false))}>"Wait"</button>
                <button class="act page-way main page-does" on:click={press(move |n| again(n, thing))}>"Load again"</button>
            </div>
        </div>
    )
}

pub fn answer(nova: &mut Nova, thing: ThingId, yes: bool, words: Option<String>) {
    let Some(asks) = page_mut(nova, thing).and_then(|p| p.asks.take()) else { return };
    let words = asks.text.and(words);
    seen(nova).with(thing, |pages, id| pages.answer(id, yes, words.as_deref()));
    nova.focus_box();
}

pub fn find(nova: &mut Nova, thing: ThingId) {
    if let Some(page) = page_mut(nova, thing) {
        page.types = false;
        page.does_now = None;
        page.find.get_or_insert_with(Find::default);
        nova.later(move |doc, _| select(doc, &find_id(thing), None));
    }
}

fn look_for(nova: &mut Nova, thing: ThingId, words: String) {
    seen(nova).with(thing, |pages, id| pages.find(id, &words));
    if let Some(find) = page_mut(nova, thing).and_then(|p| p.find.as_mut()) {
        *find = Find { words, at: 0, of: 0 };
    }
}

pub fn next(nova: &Nova, thing: ThingId, back: bool) {
    seen(nova).with(thing, |pages, id| pages.find_next(id, back));
}

/// Words that are looked for in the page, and how many there are.
fn finds(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let Some(find) = page(nova, thing).and_then(|p| p.find.as_ref()) else { return at };
    let count = match (find.words.is_empty(), find.of) {
        (true, _) => String::new(),
        (_, 0) => "None".into(),
        (_, of) => format!("{} of {of}", find.at),
    };
    ui!(retain doc, at =>
        <div class="glass page-finds" role="search">
            <input id={find_id(thing)} aria-label="Find in the page" placeholder="Find in the page" value={find.words.clone()}
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, words| look_for(n, thing, words))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    if ev.key == Some(Key::Enter) {
                        ev.prevent();
                        let back = ev.mods.shift;
                        gives(doc, move |n| next(n, thing, back));
                    }
                }}/>
            <span class="digits page-count" role="status">{count}</span>
            <button class="icon" title="The one before" aria-label="The one before" on:click={press(move |n| next(n, thing, true))}><i:arrow-left/></button>
            <button class="icon" title="The next one" aria-label="The next one" on:click={press(move |n| next(n, thing, false))}><i:arrow-right/></button>
            <button class="icon" title="Close" aria-label="Close" on:click={press(move |n| super::keys::escape(n, thing))}><i:x/></button>
        </div>
    )
}
