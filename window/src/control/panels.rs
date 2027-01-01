//! What Nova knows as a picture: a panel for each thing it is about, with its sentences, and what sessions were given most
//! first. One of them opens over the page. And "Use": how much sessions were given of it in the last four weeks.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::panels::{DAYS, Panel};
use nova_desk::whence::{Known, WAITS_WHY, Whence};
use nova_desk::{Desk, Sentence, table::MemoryAs, words};
use nova_model::{MemoryId, SortedBy};
use stencil_ui::anim::{Keyframe, Timing};
use stencil_ui::css::Property;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ScrollBehavior, ui};

use super::bar::drop_down;
use super::moments::{self, Moments};
use super::{At, Gone, Mine, Page, change, memory};
use crate::chart::{self, Line, Plot, Read};
use crate::float::Under;
use crate::moving;
use crate::nova::Nova;
use crate::press::{choice, drawn, hand, press};
use crate::rove::{LANDS, SLIDES};
use crate::start::Icon;

/// So many stand beside each other in the first rows, and in all after them.
const BESIDE: [usize; 3] = [2, 3, 4];
/// Between two of them.
const GAP: usize = 10;
/// So many stand there at first.
const FIRST: usize = 9;
/// So many sentences, and letters, are on a panel of the first rows and of all after them. More of them is a wall of text.
const ROOM: [(usize, usize); 3] = [(4, 480), (3, 300), (2, 200)];
/// So many that wait are answered on their panel. The next one comes when one of them was.
const DECIDED: usize = 4;
/// Given so often in four weeks, a sentence on a panel is as bright as it gets.
const OFTEN: u64 = 5;
/// The highest of the waves, and as low as one gets.
const WAVE: (f64, f64) = (90.0, 46.0);
/// The button that says in which order they stand.
const BY: &str = "panels-by";
/// How the person put them is one of these once they did.
const BYS: [(SortedBy, &str); 4] = [
    (SortedBy::Hand, "Your order"),
    (SortedBy::Used, "Used most"),
    (SortedBy::Newest, "Newest"),
    (SortedBy::Name, "Name"),
];
/// As what one sees it.
pub const WAYS: [(MemoryAs, &str, &str); 3] = [
    (MemoryAs::Picture, "memory-picture", "Picture"),
    (MemoryAs::Words, "memory-words", "Words"),
    (MemoryAs::Use, "memory-use", "Use"),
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

/// So many of them show.
fn shown(whole: bool) -> usize {
    if whole { usize::MAX } else { FIRST }
}

/// Those that show, for the keys.
pub fn places(d: &Desk, whole: bool) -> impl Iterator<Item = At> {
    all(d).into_iter().take(shown(whole)).map(|it| At::Panel(key(&it.of)))
}

/// In which row each of them stands, how much of that is its own, and how many stand there. Most given is widest.
fn stands_at(all: &[Panel]) -> Vec<(usize, f32, usize)> {
    let most = all.iter().map(|it| it.used).max().unwrap_or_default().max(1) as f32;
    let wide = |it: &Panel| 1.0 + 0.5 * (it.used as f32 / most).sqrt();
    let (mut places, mut left, mut row) = (vec![], all, 0);
    while !left.is_empty() {
        let (these, rest) = left.split_at(BESIDE[row.min(BESIDE.len() - 1)].min(left.len()));
        let whole: f32 = these.iter().map(wide).sum();
        places.extend(these.iter().map(|it| (row, wide(it) / whole, these.len())));
        (left, row) = (rest, row + 1);
    }
    places
}

fn many(many: usize) -> String {
    format!("{many} {}", if many == 1 { "sentence" } else { "sentences" })
}

/// Which way they stand.
fn by(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let now = nova.desk.sorted().map_or(SortedBy::Used, |it| it.by);
    let name = BYS.iter().find(|it| it.0 == now).map_or("", |it| it.1);
    drop_down(doc, at, BY, name, None, sorts)
}

/// Two of them can change places.
fn can_sort(all: &[Panel]) -> bool {
    all.iter().filter(|it| it.of.place().is_some()).count() > 1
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
        // Behind the last one that shows it still shows.
        let shown = shown(nova.see::<Mine>().0.borrow().all_panels);
        let before = match before {
            Some(name) => known(name),
            None => all.get(shown).map(|it| it.of.clone()),
        };
        nova.act(|d| d.put_panel(&of, before.as_ref()));
        // The keys go on from there, and no longer from the button that the hand was on.
        change(nova, |page, _| page.at = Some(At::Panel(key(&of))));
        nova.later(|doc, _| doc.blur());
    }
}

/// By key it changes places with the one before it or behind it.
pub fn takes_along(nova: &mut Nova, back: bool) {
    let (here, shown) = match *nova.see::<Mine>().0.borrow() {
        Page { at: Some(At::Panel(here)), all_panels, .. } => (here, shown(all_panels)),
        _ => return,
    };
    let all = all(&nova.desk);
    let last = all.iter().take(shown).filter(|it| it.of.place().is_some()).count();
    let all: Vec<_> = all.into_iter().map(|it| it.of).filter(|it| it.place().is_some()).collect();
    let Some(at) = all.iter().position(|it| key(it) == here) else { return };
    let before = if back { at.checked_sub(1).map(|to| all.get(to)) } else { Some(all.get(at + 2)) };
    if let Some(before) = before.filter(|_| back || at + 1 < all.len()) {
        // Past the last one that shows the list opens, so that it and the keys stay in sight.
        if !back && at + 1 >= last {
            change(nova, |page, _| page.all_panels = true);
        }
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

/// What was forgotten on this panel: for ten seconds the way back stands on it.
fn gone<'a>(page: &'a Page, of: &Known) -> Vec<&'a Gone> {
    page.gone.iter().filter(|it| it.of.as_ref() == Some(of) && it.shows(page)).collect()
}

/// One whose last sentence was forgotten stands where it stood as long as that can be taken back.
fn stays(page: &Page, all: &mut Vec<Panel>) {
    // What went last goes in first: the places of those before it were counted with it.
    for it in page.gone.iter().rev().filter(|it| it.shows(page)) {
        if let Some(of) = it.of.as_ref().filter(|of| !all.iter().any(|it| it.of == **of)) {
            let (at, used) = it.stood;
            all.insert(at.min(all.len()), Panel { of: of.clone(), rows: vec![], used, days: [0; DAYS] });
        }
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, mut all: Vec<Panel>) -> NodeId {
    stays(page, &mut all);
    let sorts = can_sort(&all);
    let rest = all.len().saturating_sub(shown(page.all_panels));
    all.truncate(all.len() - rest);
    let here = |of: &Known| page.at == Some(At::Panel(key(of)));
    let shape = |(row, share, beside): (usize, f32, usize)| {
        (format!("row-{}", row.min(2)), format!("--share: {share:.4}; --gaps: {}px", (beside - 1) * GAP))
    };
    let shapes: Vec<_> = stands_at(&all).into_iter().map(|it| (it.0, shape(it))).collect();
    ui!(retain doc, at =>
        <div class="memory-picture">
            <div class="knows-panels">
                for (n, (it, (row, (class, style)))) in all.iter().zip(&shapes).enumerate(), key = key(&it.of) {
                    <div id={format!("panel-of-{:x}", key(&it.of))} class={format!("panel-place {class}")} class:of-waits={it.of == Known::Waits} class:here={here(&it.of)} class:forgets={it.of != Known::Waits && !gone(page, &it.of).is_empty()} style={style.clone()} data-shape={style.clone()} data-place={it.of.place().filter(|_| !it.rows.is_empty()).map(str::to_owned)}
                        on:pointerdown={|doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::sorts(doc, ev, puts); }}>
                        {|doc: &mut Document, at| one(doc, at, nova, page, (n, *row), it)}
                        if it.of != Known::Waits && !gone(page, &it.of).is_empty() {
                            <div class="panel-forgot">
                                for it in gone(page, &it.of), key = it.id { <div role="group" aria-label={format!("Forgotten: {}", it.title)}><p class="fades">{&it.title}</p>{|doc: &mut Document, at| undo(doc, at, it)}</div> }
                            </div>
                        }
                    </div>
                }
            </div>
            if rest > 0 || sorts {
                <div class="panels-foot">
                    if rest > 0 { <button id="panels-more" class="act bare" on:click={press(|n| change(n, |page, _| page.all_panels = true))}>{format!("{rest} more")}</button> }
                    if sorts { <div>{|doc: &mut Document, at| by(doc, at, nova)}</div> }
                </div>
            }
        </div>
    )
}

/// The first of its sentences, as many as there is room for, and whether each was given often.
fn says(d: &Desk, it: &Panel, row: usize) -> Vec<(MemoryId, String, bool)> {
    let (most, fill) = ROOM[row.min(ROOM.len() - 1)];
    let (mut all, mut letters) = (vec![], 0);
    for (it, times) in it.rows.iter().take(most).filter_map(|(id, times)| Some((d.sentence_of(*id)?, *times))) {
        if letters < fill {
            letters += it.text.chars().count();
            all.push((it.id, it.text.clone(), times >= OFTEN));
        }
    }
    all
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, (n, row): (usize, usize), it: &Panel) -> NodeId {
    if it.of == Known::Waits {
        return asks(doc, at, nova, page, n, it);
    }
    let of = it.of.clone();
    let days = nova.desk.says_days(it);
    let heard = format!("{}, {}", it.of.name(), many(it.rows.len()));
    let heard = if days.is_empty() { heard } else { format!("{heard}. {days}") };
    ui!(retain doc, at =>
        <button id={format!("panel-{n}")} class="knows-panel panel-opens" aria-label={heard} on:click={move |doc: &mut Document, ev: &mut Event| grows(doc, ev, &of)}>
            <span class="panel-name fades">{it.of.name()}</span>
            <span class="panel-says">
                for (id, text, often) in says(&nova.desk, it, row), key = id.to_string() { <span class:often={often}>{text}</span> }
            </span>
        </button>
    )
}

/// It opens from where a hand pressed it. By key it is there at once.
fn grows(doc: &mut Document, ev: &mut Event, of: &Known) {
    let place = doc.closest(ev.current, ".panel-place").unwrap_or(ev.current);
    let (it, keys) = (doc.rect(place).raw(), by_key(doc));
    let from = (!doc.reduced_motion && !keys).then_some([it.x, it.y, it.w, it.h]);
    let of = of.clone();
    hand(doc, move |n| {
        n.see::<Mine>().0.borrow().grows.set(from);
        opens(n, of, keys);
    });
}

fn by_key(doc: &Document) -> bool {
    doc.has_class(doc.root(), "by-key")
}

/// After it was laid out: its ground comes from where it was pressed, and the words come with it.
pub fn fits(doc: &mut Document, at: NodeId, page: &Page) {
    let part = |doc: &Document, what| doc.query_all_in(at, what).ok()?.first().copied();
    let Some((ground, words)) = part(doc, ".panel-ground").zip(part(doc, ".panel-in")) else { return };
    let Some([x, y, w, h]) = page.grows.take() else { return };
    let to = doc.rect(ground).raw();
    let timing = || Timing { duration: SLIDES, easing: LANDS, ..Timing::default() };
    let frames = |of, says: [String; 2]| says.map(|it| Keyframe::new().text(of, &it)).into();
    let zoom = doc.current_zoom(ground);
    let way = |x: f32, y: f32, w: f32, h: f32| format!("translate({x}px, {y}px) scale({w}, {h})");
    let from = way((x - to.x) / zoom, (y - to.y) / zoom, w / to.w.max(1.0), h / to.h.max(1.0));
    doc.animate(ground, frames(Property::Transform, [from, way(0.0, 0.0, 1.0, 1.0)]), timing());
    doc.animate(words, frames(Property::Opacity, ["0".into(), "1".into()]), timing());
}

fn undo(doc: &mut Document, at: NodeId, it: &Gone) -> NodeId {
    let id = it.id;
    ui!(retain doc, at => <button class="act bare need-undo" aria-label={format!("{} {}", words::UNDO, it.title)} on:click={press(move |n| change(n, |page, d| page.undo(d, id)))}>{words::UNDO}<kbd>"Z"</kbd></button>)
}

/// Nobody opens it for one press: each of them has its two answers beside it, and the head opens all of it.
fn asks(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, n: usize, it: &Panel) -> NodeId {
    let d = &nova.desk;
    let heard = format!("{}, {}", it.of.name(), many(it.rows.len()));
    ui!(retain doc, at =>
        <div class="knows-panel panel-decides" role="group" aria-label={it.of.name().to_owned()}>
            <button id={format!("panel-{n}")} class="panel-opens" aria-label={heard} on:click={|doc: &mut Document, ev: &mut Event| grows(doc, ev, &Known::Waits)}><span class="panel-name fades">{it.of.name()}</span></button>
            for it in it.rows.iter().take(DECIDED).filter_map(|(id, _)| d.sentence_of(*id)), key = it.id.to_string() {
                <div id={format!("panel-asks-{}", it.id)} class="panel-asks" role="group" aria-label={it.text.clone()}>
                    <div class="panel-asked"><p>{&it.text}</p>
                        <em>for (n, part) in parts(d, &it).iter().enumerate(), key = n { <span>{|doc: &mut Document, at| told(doc, at, nova, page, it.id, part)}</span> }</em></div>
                    <div class="panel-ways">
                        <button class="act pill" data-does="keep" aria-label={format!("Keep: {}", it.text)} on:click={{ let (id, text) = (it.id, it.text.clone()); press(move |n| n.act(|d| d.reword(id, &text))) }}>"Keep"</button>
                        <button class="act bare" data-does="forget" aria-label={format!("Forget: {}", it.text)} on:click={{ let id = it.id; press(move |n| change(n, |page, d| page.forget(d, id))) }}>"Forget"</button>
                    </div>
                </div>
            }
            for it in gone(page, &it.of), key = format!("gone-{}", it.id) {
                <div class="panel-asks panel-gone" role="group" aria-label={format!("Forgotten: {}", it.title)}>
                    <div class="panel-asked"><p>{&it.title}</p><em>"Forgotten"</em></div>
                    <div class="panel-ways">{|doc: &mut Document, at| undo(doc, at, it)}</div>
                </div>
            }
        </div>
    )
}

/// The scroller of the page, and how far down it is.
fn stands(doc: &Document) -> Option<(NodeId, f32)> {
    drawn(doc, ".inbox-all.centre-scroll").map(|it| (it, doc.node(it).scroll.y))
}

/// It begins where it begins, wherever the panel stood. `tabs`: Tab led to it, and goes on from the way back.
pub fn opens(nova: &mut Nova, of: Known, tabs: bool) {
    nova.later(move |doc, _| {
        let was = stands(doc);
        hand(doc, move |n| {
            change(n, |page, d| {
                page.shuts();
                page.moments = Moments::begins(d, &of);
                (page.panel, page.stood) = (Some(of), was.map_or(0.0, |it| it.1));
            });
            goes_to(n, 0.0);
            // What had the keyboard is gone with the panels.
            n.later(move |doc, _| match drawn(doc, "#panel-back").filter(|_| tabs) {
                Some(it) => doc.focus(it),
                None => super::inbox(doc),
            });
        });
    });
}

/// By its key it opens.
pub fn opens_at(nova: &mut Nova, at: u64) {
    let of = all(&nova.desk).into_iter().map(|it| it.of).find(|it| key(it) == at);
    of.into_iter().for_each(|of| opens(nova, of, false));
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
    comes_back(nova, stood);
}

/// As far down as one was, and the keys are for the page: the button that had them is gone.
pub fn comes_back(nova: &mut Nova, stood: f32) {
    goes_to(nova, stood);
    nova.later(|doc, _| {
        if !super::writing::elsewhere(doc) {
            super::inbox(doc);
        }
    });
}

/// Where one that waits comes from, without who had it last.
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

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, of: &Known) -> NodeId {
    let when = page.moments.stand(&nova.desk);
    ui!(retain doc, at =>
        <section class="panel-open" aria-label={of.name().to_owned()}>
            <i class="panel-ground" aria-hidden="true"></i>
            <div class="panel-in">
                <button id="panel-back" class="act bare" aria-label={format!("Back from {}", of.name())} on:click={|doc: &mut Document, _: &mut Event| { let keys = by_key(doc); hand(doc, move |n| closes(n, keys)) }}><i:arrow-left/><span class="panel-name fades">{of.name()}</span></button>
                <div class="panel-both">
                    <div class="knows-page">if *of == Known::Waits { <p class="knows-why">{WAITS_WHY}</p> }
                        {|doc: &mut Document, at| memory::rows(doc, at, nova, page)}</div>
                    if when { <aside class="moments-room" aria-label="When it came">{|doc: &mut Document, at| moments::draw(doc, at, &nova.desk, page)}</aside> }
                </div>
            </div>
        </section>
    )
}

fn times(many: u64) -> String {
    format!("{many} {}", if many == 1 { "time" } else { "times" })
}

/// Like "Tuesday, 22 December".
fn called(day: i64) -> String {
    chrono::DateTime::from_timestamp(day * 86_400, 0).map_or(String::new(), |it| it.format("%A, %-d %B").to_string())
}

/// Only to look at: when sessions were given what is known, and which agents.
pub fn uses(doc: &mut Document, at: NodeId, nova: &Nova, mut all: Vec<Panel>) -> NodeId {
    let d = &nova.desk;
    let today = nova_desk::table::day_of(d.now(), super::wall());
    let sum = |it: &Panel| it.days.iter().sum::<u64>();
    all.retain(|it| sum(it) > 0);
    all.sort_by_key(|it| std::cmp::Reverse(sum(it)));
    // One measure for all of them, so that one that is twice as high was given twice as often.
    let peak = |it: &Panel| it.days.iter().copied().max().unwrap_or_default() as f64;
    let most = all.iter().map(peak).fold(1.0, f64::max);
    let agents = d.given_agents();
    let largest = agents.first().map_or(1, |it| it.1).max(1);
    let wave = |doc: &mut Document, at, it: &Panel| {
        let (high, read) = ((WAVE.0 * peak(it) / most).max(WAVE.1), it.days);
        let plot = Plot {
            name: format!("{}. {}", it.of.name(), d.says_days(it)),
            high: high.round() as u16,
            of: it.of.name().to_owned(),
            long: DAYS as f64,
            now: today as f64,
            at: chart::evenly(DAYS),
            lines: vec![Line { values: it.days.iter().map(|it| Some(*it as f64)).collect(), ..Line::default() }],
            top: most * high.round() / WAVE.0,
            grid: vec![],
            names: vec![],
            reads: Some(Rc::new(move |n| Read {
                when: called(today - DAYS as i64 + 1 + n as i64),
                says: times(read[n]),
                ..Read::default()
            })),
        };
        chart::draw(doc, at, &plot)
    };
    ui!(retain doc, at =>
        <section class="memory-used" aria-label="Given to sessions">
            if all.is_empty() { <p class="centre-none">"No session was given any of it yet."</p> } else {
                for it in all.iter(), key = key(&it.of) {
                    <div class="memory-wave">
                        <div class="wave-name"><b class="fades">{it.of.name()}</b><p class="digits">{times(sum(it))}</p></div>
                        <div>{|doc: &mut Document, at| wave(doc, at, it)}</div>
                    </div>
                }
                <div class="memory-wave memory-when" aria-hidden="true"><p>"Given to sessions"</p><p><span>{words::WEEKS}</span><span>"Today"</span></p></div>
                if let Some(day) = d.counted_since() { <p class="memory-since">{format!("Counted since {}. Before that nothing was counted.", called(day))}</p> }
                <div class="memory-agents">
                    for (agent, many) in agents.iter(), key = agent.clone() {
                        <div class="memory-agent">
                            <p><span class="fades">{agent}</span><span class="digits">{many.to_string()}</span></p>
                            <div class="memory-bar" aria-hidden="true"><i style={format!("width: {:.1}%", *many as f64 * 100.0 / largest as f64)}></i></div>
                        </div>
                    }
                </div>
            }
        </section>
    )
}
