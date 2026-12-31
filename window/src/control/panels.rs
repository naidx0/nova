//! What Nova knows, at a look: a panel for each thing it is about, with its sign, what is used most of it, how much there is,
//! and how much sessions were given of it day by day. One of them opens over the page.

use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::panels::{DAYS, Panel};
use nova_desk::whence::{Known, WAITS_WHY, Whence};
use nova_desk::{Desk, Sentence, words};
use nova_model::{MemoryId, SortedBy};
use stencil_ui::css::Property;
use stencil_ui::gfx::{Paint, Radii, Rect};
use stencil_ui::{Document, Event, Key, NodeId, PaintCx, Painted, PointerButton, ScrollBehavior, ui};

use super::bar::drop_down;
use super::moments::{self, Moments};
use super::{At, Gone, Mine, Page, change, memory};
use crate::float::Under;
use crate::moving;
use crate::nova::Nova;
use crate::press::{choice, drawn, press};
use crate::start::Icon;

/// More than that no panel has room for.
const ROOM: usize = 4;
/// So many letters fill it, also where a panel is as wide as the page. What comes behind them nobody would see.
const LETTERS: usize = 240;
/// So many projects are told apart by their colour.
const COLOURS: usize = 6;
/// So many that wait are decided on their panel. Of more nobody could read there what a press is about.
const DECIDED: usize = 2;
/// Between two of the days.
const GAP: f32 = 3.0;
/// The button that says in which order they stand.
const BY: &str = "panels-by";
/// How the person put them is one of these once they did.
const BYS: [(SortedBy, &str); 4] = [
    (SortedBy::Hand, "Your order"),
    (SortedBy::Used, "Used most"),
    (SortedBy::Newest, "Newest"),
    (SortedBy::Name, "Name"),
];

/// What the keys know it by, wherever it stands.
pub fn key(of: &Known) -> u64 {
    let mut it = DefaultHasher::new();
    // A project can have the name of one of ours.
    (matches!(of, Known::Project(_)), of.name()).hash(&mut it);
    it.finish()
}

/// All sentences are looked at for it, so who draws has them once and hands them on.
pub fn all(d: &Desk) -> Vec<Panel> {
    #[cfg(test)]
    crate::tests::PUT_TOGETHER.set(crate::tests::PUT_TOGETHER.get() + 1);
    d.panels()
}

/// All of them, for the keys.
pub fn places(d: &Desk) -> impl Iterator<Item = At> {
    all(d).into_iter().map(|it| At::Panel(key(&it.of)))
}

fn kind(of: &Known, nth: usize) -> String {
    match of {
        Known::Waits => "of-waits".into(),
        Known::New => "of-new".into(),
        Known::You => "of-you".into(),
        Known::Project(_) => format!("of-{}", nth % COLOURS),
    }
}

fn sign(doc: &mut Document, at: NodeId, of: &Known) -> NodeId {
    let icon = match of {
        Known::Waits => Icon::Asks,
        Known::New => Icon::Spark,
        Known::You => Icon::Person,
        // Nova's own shape, with its first letter in it.
        Known::Project(name) => {
            let first = name.chars().find(|it| it.is_alphanumeric()).into_iter().flat_map(char::to_uppercase);
            let first: String = first.collect();
            return ui!(retain doc, at => <span class="panel-sign cell" aria-hidden="true"><i:cell/><b>{&first}</b></span>);
        }
    };
    ui!(retain doc, at => <span class="panel-sign" aria-hidden="true"><i:{icon}/></span>)
}

fn many(many: usize) -> String {
    format!("{many} {}", if many == 1 { "sentence" } else { "sentences" })
}

/// Which way they stand. Nothing where there is nothing to sort.
pub fn by(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let now = nova.desk.sorted().map_or(SortedBy::Used, |it| it.by);
    let name = BYS.iter().find(|it| it.0 == now).map_or("", |it| it.1);
    drop_down(doc, at, BY, name, None, sorts)
}

/// Two of them can change places.
pub fn can_sort(page: &Page, all: &[Panel]) -> bool {
    page.panel.is_none() && page.find.trim().is_empty() && all.iter().filter(|it| it.of.place().is_some()).count() > 1
}

fn sorts(nova: &mut Nova) {
    let was = nova.desk.sorted();
    let (now, mine) = (was.map_or(SortedBy::Used, |it| it.by), was.is_some_and(|it| !it.hand.is_empty()));
    let all = BYS.iter().filter(|it| it.0 != SortedBy::Hand || mine);
    let all = all.map(|(by, name)| choice(*name, *by == now, move |n| n.act(|d| d.sort_panels(*by))));
    nova.menu(Under::Node(BY.into()), "Sort by", all.collect());
}

/// The hand put it before that one, or behind all. Their names are those at `data-place`.
fn puts(nova: &mut Nova, name: &str, before: Option<&str>) {
    let all = all(&nova.desk);
    let known = |name: &str| all.iter().map(|it| &it.of).find(|it| it.place() == Some(name)).cloned();
    if let Some(of) = known(name) {
        let before = before.and_then(known);
        nova.act(|d| d.put_panel(&of, before.as_ref()));
        // The keys go on from there, and no longer from the button that the hand was on.
        change(nova, |page, _| page.at = Some(At::Panel(key(&of))));
        nova.later(|doc, _| doc.blur());
    }
}

/// By key it changes places with the one before it or behind it.
pub fn takes_along(nova: &mut Nova, back: bool) {
    let Some(At::Panel(here)) = nova.see::<Mine>().0.borrow().at else { return };
    let all: Vec<_> = all(&nova.desk).into_iter().map(|it| it.of).filter(|it| it.place().is_some()).collect();
    let Some(at) = all.iter().position(|it| key(it) == here) else { return };
    let before = if back { at.checked_sub(1).map(|to| all.get(to)) } else { Some(all.get(at + 2)) };
    if let Some(before) = before.filter(|_| back || at + 1 < all.len()) {
        nova.act(|d| d.put_panel(&all[at], before));
    }
    nova.later(|doc, _| {
        if let Some(it) = drawn(doc, ".panel-place.here") {
            moving::glides(doc, it);
        }
        in_sight(doc);
    });
}

pub fn in_sight(doc: &mut Document) {
    if let Some(it) = drawn(doc, ".panel-place.here") {
        doc.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
    }
}

/// An arrow goes to the one that stands there. False when the keys are at none of them, or nothing stands there.
pub fn walks(doc: &Document, to: Key) -> Option<At> {
    let here = drawn(doc, ".panel-place.here")?;
    let r = doc.offset_in(here, doc.root());
    let id = |doc: &Document, it: NodeId| {
        u64::from_str_radix(doc.attr(it, "id")?.text()?.strip_prefix("panel-of-")?, 16).ok()
    };
    let mut best = None;
    for it in doc.query_all(".panel-place").unwrap_or_default() {
        let its = doc.offset_in(it, doc.root());
        // First the nearest in that direction, and of those that are as near the one beside it.
        let (far, aside) = match to {
            Key::Left => (r.x - its.x, (its.y - r.y).abs()),
            Key::Right => (its.x - r.x, (its.y - r.y).abs()),
            Key::Up => (r.y - its.y, (its.x - r.x).abs()),
            Key::Down => (its.y - r.y, (its.x - r.x).abs()),
            _ => return None,
        };
        let row = matches!(to, Key::Up | Key::Down) || aside < 1.0;
        if far > 1.0 && row && best.is_none_or(|(near, side, _)| (far, aside) < (near, side)) {
            best = id(doc, it).map(|id| (far, aside, id));
        }
    }
    best.map(|it| At::Panel(it.2))
}

/// One that waited on its panel and was forgotten there: for ten seconds its place is the way back.
fn gone<'a>(page: &'a Page, of: &Known) -> Vec<&'a Gone> {
    let its = |it: &&Gone| *of == Known::Waits && it.of.as_ref() == Some(of) && it.shows(page);
    page.gone.iter().filter(its).collect()
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, mut all: Vec<Panel>) -> NodeId {
    if !gone(page, &Known::Waits).is_empty() && all.first().is_none_or(|it| it.of != Known::Waits) {
        all.insert(0, Panel { of: Known::Waits, nth: 0, rows: vec![], used: 0, days: [0; DAYS] });
    }
    let here = |of: &Known| page.at == Some(At::Panel(key(of)));
    ui!(retain doc, at =>
        <div class="knows-panels">
            for (n, it) in all.iter().enumerate(), key = key(&it.of) {
                <div id={format!("panel-of-{:x}", key(&it.of))} class={format!("panel-place {}", kind(&it.of, it.nth))} class:here={here(&it.of)} data-place={it.of.place().map(str::to_owned)}
                    on:pointerdown={|doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::sorts(doc, ev, puts); }}>
                    {|doc: &mut Document, at| one(doc, at, nova, page, n, it)}
                </div>
            }
        </div>
    )
}

fn top(doc: &mut Document, at: NodeId, it: &Panel) -> NodeId {
    ui!(retain doc, at => <span class="panel-top">{|doc: &mut Document, at| sign(doc, at, &it.of)}<span class="panel-name fades">{it.of.name()}</span><span class="panel-many digits">{it.rows.len().to_string()}</span></span>)
}

/// The first of its sentences, as many as there is room for.
fn says(d: &Desk, it: &Panel) -> Vec<(MemoryId, String)> {
    let (mut all, mut letters) = (vec![], 0);
    for it in it.rows.iter().take(ROOM).filter_map(|id| d.sentence_of(*id)) {
        if letters < LETTERS {
            letters += it.text.chars().count();
            all.push((it.id, it.text.clone()));
        }
    }
    all
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, n: usize, it: &Panel) -> NodeId {
    if it.of == Known::Waits && it.rows.len() <= DECIDED {
        return asks(doc, at, nova, page, n, it);
    }
    let of = it.of.clone();
    let days = nova.desk.says_days(it);
    let heard = format!("{}, {}", it.of.name(), many(it.rows.len()));
    let heard = if days.is_empty() { heard } else { format!("{heard}. {days}") };
    ui!(retain doc, at =>
        <button id={format!("panel-{n}")} class="knows-panel panel-opens" aria-label={heard} on:click={press(move |n| opens(n, of.clone()))}>
            {|doc: &mut Document, at| top(doc, at, it)}
            <span class="panel-says">
                for (id, text) in says(&nova.desk, it), key = id.to_string() { <span>{text}if matches!(it.of, Known::New | Known::Waits) { <em>{whence(&nova.desk, id)}</em> }</span> }
            </span>
            if it.days.iter().any(|it| *it > 0) { {|doc: &mut Document, at| bars(doc, at, it, days)} }
        </button>
    )
}

/// How much sessions were given of it on each day. One box paints them all: a box for each day made forty panels three times
/// as heavy as their words.
#[derive(PartialEq)]
struct Bars([u64; DAYS]);

impl Painted for Bars {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let (room, ink, dot) = (cx.content.raw(), cx.style.color(Property::Color), 1.0 / cx.scale);
        let most = self.0.iter().copied().max().unwrap_or_default().max(1) as f32;
        let wide = (room.w - GAP * (DAYS - 1) as f32) / DAYS as f32;
        // Each edge on a dot of the screen, so none of them is blurred.
        let on = |it: f32| (it / dot).round() * dot;
        for (n, times) in self.0.iter().enumerate() {
            let from = room.x + n as f32 * (wide + GAP);
            let (left, right) = (on(from), on(from + wide).max(on(from) + dot));
            let high = room.h * (0.08 + 0.92 * (*times as f32 / most).sqrt());
            let top = on(room.y + room.h - high);
            let bar = Rect::new(left, top, right - left, room.y + room.h - top);
            let light = if *times == 0 { 0.22 } else { 0.7 };
            cx.scene.fill(bar, Radii::all(1.5), &Paint::Solid(ink.with_alpha(ink.a() * light)));
        }
    }
}

fn bars(doc: &mut Document, at: NodeId, it: &Panel, says: String) -> NodeId {
    let node = ui!(retain doc, at => <span class="panel-days" aria-hidden="true" title={says}></span>);
    let new = Bars(it.days);
    if doc.painted::<Bars>(node).is_none_or(|was| *was != new) {
        doc.set_painted(node, new);
    }
    node
}

/// Nobody opens it for one press: each of them has its two answers beside it, and the head opens all of it.
fn asks(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, n: usize, it: &Panel) -> NodeId {
    let d = &nova.desk;
    let heard = format!("{}, {}", it.of.name(), many(it.rows.len()));
    ui!(retain doc, at =>
        <div class="knows-panel panel-decides" role="group" aria-label={it.of.name().to_owned()}>
            <button id={format!("panel-{n}")} class="panel-opens" aria-label={heard} on:click={press(|n| opens(n, Known::Waits))}>{|doc: &mut Document, at| top(doc, at, it)}</button>
            for it in it.rows.iter().filter_map(|id| d.sentence_of(*id)), key = it.id.to_string() {
                <div id={format!("panel-asks-{}", it.id)} class="panel-asks" role="group" aria-label={it.text.clone()}>
                    <p>{&it.text}</p>
                    <em>for (n, part) in parts(d, &it).iter().enumerate(), key = n { <span>{|doc: &mut Document, at| told(doc, at, nova, page, it.id, part)}</span> }</em>
                    <div class="panel-ways">
                        <button class="act pill" data-does="keep" on:click={{ let (id, text) = (it.id, it.text.clone()); press(move |n| n.act(|d| d.reword(id, &text))) }}>"Keep"</button>
                        <button class="act bare" data-does="forget" aria-label={format!("Forget: {}", it.text)} on:click={{ let id = it.id; press(move |n| change(n, |page, d| page.forget(d, id))) }}>"Forget"</button>
                    </div>
                </div>
            }
            for it in gone(page, &it.of), key = format!("gone-{}", it.id) {
                <div class="panel-gone" role="group" aria-label={format!("Forgotten: {}", it.title)}>
                    <p>{&it.title}</p>
                    <em>"Forgotten."</em><div class="panel-ways"><button class="act bare need-undo" aria-label={format!("{} {}", words::UNDO, it.title)} on:click={{ let id = it.id; press(move |n| change(n, |page, d| page.undo(d, id))) }}>{words::UNDO}<kbd>"Z"</kbd></button></div>
                </div>
            }
        </div>
    )
}

/// The scroller of the page, and how far down it is.
fn stands(doc: &Document) -> Option<(NodeId, f32)> {
    drawn(doc, ".inbox-all.centre-scroll").map(|it| (it, doc.node(it).scroll.y))
}

/// It begins where it begins, wherever the panel stood.
pub fn opens(nova: &mut Nova, of: Known) {
    nova.later(move |doc, _| {
        let was = stands(doc);
        crate::press::hand(doc, move |n| {
            change(n, |page, d| {
                page.shuts();
                page.moments = Moments::begins(d, &of);
                (page.panel, page.stood) = (Some(of), was.map_or(0.0, |it| it.1));
            });
            goes_to(n, 0.0);
        });
    });
}

/// By its key it opens.
pub fn opens_at(nova: &mut Nova, at: u64) {
    let of = all(&nova.desk).into_iter().map(|it| it.of).find(|it| key(it) == at);
    of.into_iter().for_each(|of| opens(nova, of));
}

fn goes_to(nova: &mut Nova, down: f32) {
    nova.later(move |doc, _| {
        if let Some((page, _)) = stands(doc) {
            doc.scroll_to(page, 0.0, down, ScrollBehavior::Auto);
        }
    });
}

/// Back to all of them, as far down as one was. `keys`: they are at that one again.
pub fn closes(nova: &mut Nova, keys: bool) {
    let stood = change(nova, |page, _| {
        page.shuts();
        page.moments = Moments::default();
        let was = page.panel.take();
        page.at = was.filter(|_| keys).map(|it| At::Panel(key(&it)));
        std::mem::take(&mut page.stood)
    });
    goes_to(nova, stood);
}

/// Where a new one comes from, without who had it last.
fn whence(d: &Desk, id: MemoryId) -> String {
    let Some(it) = d.sentence_of(id) else { return String::new() };
    parts(d, &it).iter().map(|it| it.says(d.now(), super::wall())).collect()
}

fn parts(d: &Desk, it: &Sentence) -> Vec<Whence> {
    let project = it.folder.as_deref().map(|folder| d.project_name(folder));
    d.whence(it, project).into_iter().take_while(|it| *it != Whence::Words(".".into())).collect()
}

/// Only an address is pressed here: what leads elsewhere is in the panel itself.
fn told(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, of: MemoryId, part: &Whence) -> NodeId {
    match part {
        Whence::Place { .. } => memory::tells(doc, at, page, of, part),
        part => ui!(retain doc, at => <span>{part.says(nova.desk.now(), super::wall())}</span>),
    }
}

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, of: &Known, all: &[Panel]) -> NodeId {
    let nth = all.iter().find(|it| it.of == *of).map_or(0, |it| it.nth);
    let rows = all.iter().find(|it| it.of == *of).map_or(0, |it| it.rows.len());
    let when = page.moments.stand(&nova.desk);
    ui!(retain doc, at =>
        <section class={format!("panel-open {}", kind(of, nth))} aria-label={of.name().to_owned()}>
            <div class="panel-bar"><button id="panel-back" class="act bare" aria-label={format!("Back from {}", of.name())} on:click={press(|n| closes(n, false))}><i:arrow-left/>"All"</button>
                if when { {|doc: &mut Document, at| moments::opens(doc, at, page)} }</div>
            <div class="panel-in" class:with-moments={when}>
                if when { {|doc: &mut Document, at| moments::draw(doc, at, &nova.desk, page)} }
                <div class="knows-page"><div class="panel-top">{|doc: &mut Document, at| sign(doc, at, of)}<h3 class="knows-head fades">{of.name()}</h3><span class="panel-many digits">{rows.to_string()}</span></div>
                    if *of == Known::Waits { <p class="knows-why">{WAITS_WHY}</p> }
                    {|doc: &mut Document, at| memory::rows(doc, at, nova, page)}</div>
            </div>
        </section>
    )
}
