//! What an agent has in front of it, a page or a window of another program: one picture that stays in its place and changes
//! as the agent goes on, with where that is and what it does there. Once its work is done it is a small one, and a press
//! opens the looks before it. The engines make the pictures, here they are only drawn.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_desk::{Is, Line, RowId, Shot, View};
use nova_model::{ItemId, Kind, Mark, ThingId, What};
use stencil_image::Limits;
use stencil_kit::drag::{Arm, Axis};
use stencil_ui::gfx::{Radii, Rect, Sampling, Vec2};
use stencil_ui::{
    Document, DragData, DragOps, Event, EventKind, ImageKey, NodeId, PaintCx, Painted, PointerButton, ui,
};

use super::rows::unfold;
<<<<<<< the-base
use crate::files::{Drawn, Seen, far, fine};
use crate::lately::Lately;
||||||| 993d694b1b
use crate::files::{Drawn, Seen};
=======
use crate::files::{Drawn, Seen, fine};
use crate::lately::Lately;
>>>>>>> as-it-was
use crate::nova::Nova;
use crate::press::{open, opens, soon};
use crate::start::Icon;
use crate::{control, pages, reach, windows};

/// So many of the looks before the last one are shown. Of older ones the computer keeps no picture.
const MOST: usize = 24;
/// The most dots across of a live one, large and small.
const DOTS: [u32; 2] = [1_400, 320];
<<<<<<< the-base
/// The places of those that are read from the disk, in points: one that goes on is as wide as the words, the largest of the
/// small ones is a tile, and those that were read stand whole, tiny in a row, one that goes on, and the last ones under an
/// answer. And the memory for them, the newest large one and some tiles: an agent that goes through pages fills it in a
/// minute, whatever it is, and what it looked at before is never seen large again.
const PLACES: [[f32; 2]; 5] = [[800.0, 500.0], [264.0, 165.0], [56.0, 40.0], [240.0, 150.0], [102.0, 64.0]];
const TINY_ONE: usize = 2;
const NEWEST: usize = 3;
const UNDER: usize = 4;
const KEEPS: usize = 12 << 20;
||||||| 993d694b1b
const KEEPS: usize = 32 << 20;
=======
/// The places of those that are read from the disk, in points: one that goes on is as wide as the words, and the largest of
/// the small ones is a tile. And the memory for them.
const PLACES: [[f32; 2]; 2] = [[800.0, 500.0], [264.0, 165.0]];
const KEEPS: usize = 32 << 20;
>>>>>>> as-it-was
/// How long one picture takes to become the next, in seconds.
const FADES: f64 = 0.12;
/// Width by height, as in the sheet of styles.
const SHAPE: f64 = 1.6;

/// What each agent has in front of it now, one picture each and none once it rests, and what the panes show.
#[derive(Default)]
pub struct Sees(HashMap<ThingId, Now>, Vec<View>);

#[derive(Default)]
struct Now {
    does: String,
    /// Goes up with all that is new, and with every picture that was asked for.
    n: u32,
    asked: u32,
    /// Which it is, and it large and small.
    picture: Option<(u32, [Seen; 2])>,
    /// Where it pressed last and how often, and how large that is which the picture shows.
    press: Option<([f64; 2], u32)>,
    size: [f64; 2],
}

fn change(nova: &mut Nova, by: ThingId, does: impl FnOnce(&mut Now)) {
    let now = nova.my::<Sees>().0.entry(by).or_default();
    does(now);
    now.n += 1;
}

pub fn does(nova: &mut Nova, by: ThingId, words: String) {
    change(nova, by, |it| it.does = words);
}

pub fn presses(nova: &mut Nova, by: ThingId, at: [f64; 2]) {
    change(nova, by, |it| it.press = Some((at, it.press.map_or(1, |(_, n)| n + 1))));
}

/// It is read elsewhere than on the thread of the window. `size`: that of the page, when a place on it counts in its points.
pub fn came(nova: &mut Nova, by: ThingId, size: Option<[f64; 2]>, bytes: impl FnOnce() -> Vec<u8> + Send + 'static) {
    let post = nova.post();
    let it = nova.my::<Sees>().0.entry(by).or_default();
    it.asked += 1;
    let asked = it.asked;
    std::thread::spawn(move || {
        let Some(large) = Limits::EMBEDDED.decode_premul(&bytes()).map(|it| pages::no_wider(it, DOTS[0])) else {
            return;
        };
        let small = Seen::dots(pages::no_wider(large.clone(), DOTS[1]));
        let seen = Seen::dots(large);
        post.send(move |n| {
            let new =
                n.see::<Sees>().0.get(&by).is_some_and(|it| it.picture.as_ref().is_none_or(|(was, _)| *was < asked));
            if new && works(n, by) {
                change(n, by, |it| {
                    (it.size, it.picture) =
                        (size.unwrap_or([seen.size.w, seen.size.h].map(f64::from)), Some((asked, [seen, small])))
                });
            }
        });
    });
}

fn works(nova: &Nova, by: ThingId) -> bool {
    nova.desk.thing(by).is_some_and(|it| matches!(it.mark, Mark::Working { .. } | Mark::Asks))
}

/// Before each picture: of what rests nothing is kept.
pub fn turn(nova: &mut Nova) {
    if nova.see::<Sees>().0.keys().any(|by| !works(nova, *by)) {
        let rest: Vec<_> = nova.see::<Sees>().0.keys().copied().filter(|by| !works(nova, *by)).collect();
        rest.iter().for_each(|by| _ = nova.my::<Sees>().0.remove(by));
    }
    let now = nova.clock;
    let cache = nova.quiet::<Read>();
    for gone in cache.0.rests(now, |_| false) {
        cache.1.get_mut().remove(&gone);
    }
}

/// Its talk is in sight, or it stands beside Nova's, so pictures of what it does are worth making.
pub fn followed(nova: &Nova, by: ThingId) -> bool {
    let there = || nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(by)).is_some());
    let beside = || control::now::shows(nova, by);
    !nova.unseen
        && nova.desk.is_here(by)
        && works(nova, by)
        && (there() || nova.desk.nova() == Some(by) && reach::is_here(nova) || beside())
}

/// The panes say what they show: a tab can have more than the window has room for.
pub fn shown(doc: &mut Document, nova: &Nova, panes: impl Iterator<Item = View>) {
    let panes: Vec<_> = panes.collect();
    if nova.see::<Sees>().1 != panes {
        soon(doc, move |n| {
            for view in std::mem::replace(&mut n.my::<Sees>().1, panes) {
                if let View::Thing(id) = view
                    && !n.see::<Sees>().1.contains(&view)
                {
                    super::crew::left(n, id);
                }
            }
        });
    }
}

/// How a look is drawn: large while it goes on, small when it rests or when what it shows stands beside it anyway.
#[derive(Clone, Copy, PartialEq)]
pub struct State {
    /// It goes on, or the person has to do something there.
    goes: bool,
    pub large: bool,
    /// There is a picture. Without one it is a line.
    has: bool,
    /// Goes up with what is new.
    n: u32,
}

pub fn state(nova: &Nova, thing: ThingId, it: &Line) -> Option<State> {
    let [_, newest] = it.looks.filter(|_| nova.desk.is_here(thing))?;
    let sees = nova.see::<Sees>();
    let goes = newest && (works(nova, thing) || waits(nova, thing));
    // What stands beside it or in a card over the box is not shown large a second time.
    let twice = |to: View| sees.1.contains(&to) || to.thing().is_some_and(|it| nova.desk.behind(thing).contains(&it));
    let large = goes && !it.to.is_some_and(twice);
    let live = || goes && it.looks.is_some_and(|it| it[0]) && sees.0.get(&thing).is_some_and(|it| it.picture.is_some());
    let has = live() || it.pictures.last().is_some_and(|it| kept(nova, it.0));
    Some(State { goes, large, has, n: if goes { sees.0.get(&thing).map_or(0, |it| it.n) } else { 0 } })
}

/// The words over its picture, for the line at the box, so that both say the same.
pub fn doing(nova: &Nova, by: ThingId) -> Option<&str> {
    nova.see::<Sees>().0.get(&by).map(|it| &*it.does).filter(|it| !it.is_empty())
}

pub fn waits(nova: &Nova, thing: ThingId) -> bool {
    pages::waits_there(nova, thing)
        || windows::waits_there(nova, thing)
        || nova.desk.thing(thing).is_some_and(|it| it.mark == Mark::Asks)
}

/// "shop.example, Orders": the site and what the page is called, or the program.
fn place(nova: &Nova, it: &Line) -> String {
    let Some(page) = it.to.and_then(View::thing).and_then(|id| nova.desk.thing(id)) else { return it.thing.clone() };
    let Kind::Page { url, .. } = &page.kind else { return it.thing.clone() };
    let (before, site, _) = nova_model::files::parts(url);
    let site = if before.is_empty() { "" } else { site };
    let site = site.trim_start_matches("www.");
    if site.is_empty() || page.name.contains(site) { page.name.clone() } else { format!("{site}, {}", page.name) }
}

/// Where in the picture, in hundredths of it, something of the page stands. It fills its place from the top.
fn within([x, y]: [f64; 2], [w, h]: [f64; 2]) -> Option<[f64; 2]> {
    let by = (SHAPE / w.max(1.0)).max(1.0 / h.max(1.0));
    let at = [0.5 + (x - w / 2.0) * by / SHAPE, y * by];
    at.iter().all(|it| (0.0..=1.0).contains(it)).then(|| at.map(|it| it * 100.0))
}

pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    it: &Line,
    icon: Option<Icon>,
    State { goes, large, has, .. }: State,
) -> NodeId {
    let now = nova.see::<Sees>().0.get(&thing);
    let live = now.filter(|_| goes && it.looks.is_some_and(|[now, _]| now));
    let (newest, older) =
        it.pictures.split_last().map_or((None, &[][..]), |(last, older)| (Some(last.0.to_owned()), older));
    let icon = icon.unwrap_or(Icon::Globe);
    let asks = goes && waits(nova, thing);
    let says = if asks { "Needs you" } else { live.map_or("", |it| &it.does) };
    let ring = live.and_then(|it| Some((within(it.press?.0, it.size)?, it.press?.1)));
    let ring = ring.map(|([x, y], n)| (n, format!("left: {x:.1}%; top: {y:.1}%")));
    let older: Vec<_> = older.iter().filter(|it| kept(nova, it.0)).collect();
    let (to, count) = (it.to, older.len());
    // While it goes on it leads to what it shows, and at rest it opens what there was before.
    let unfolds = !goes && count > 0;
    let file = newest.clone();
    let at = ui!(retain doc, node =>
        <div class="work sees" class:sees-small={!large}>
            <div class="work-head">
                <button class="work-line" data-more={(it.whole != it.thing).then_some(it.whole)} on:click={opens(move |n| if let Some(to) = to { n.act_then_type(|d| d.go(to)) })}>
                    <i:{icon}/><span class="fades thing">{place(nova, it)}</span>
                </button>
                if count > 0 {
                    <button class="seen-more digits" class:open={it.open} aria-expanded={it.open.to_string()}
                        on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                        {format!("{count} earlier")}<span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
                    </button>
                }
                if !says.is_empty() { <span class="sees-does" class:asks={asks} role="status">if asks { <i class="needs"><i:asks/></i> }<span class="fades">{says}</span></span> }
            </div>
            if has {
                <button class="seen-shot" title={&it.thing} aria-label={if unfolds { "Show what it saw before".into() } else { format!("Open {}", it.thing) }}
                    on:click={move |doc: &mut Document, ev: &mut Event| {
                        if unfolds { return unfold(doc, ev, thing, id) }
                        let file = file.clone();
                        open(doc, move |n| match (to, file) {
                            (Some(to), _) => n.act_then_type(|d| d.go(to)),
                            (None, Some(path)) => crate::files::looks_at(n, thing, &path),
                            _ => {}
                        });
                    }}>
                    <span class="seen-stage" class:small={!large} data-path={newest}></span>
                    if let Some((n, at)) = &ring { for n in [*n], key = n { <i class="seen-ring" style={at.clone()}></i> } }
                </button>
            }
            if count > 0 { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at =>
                <div class="seen-older">
                    for (i, (old, verb, name)) in older.iter().rev().take(MOST).enumerate(), key = i {
                        <button class="seen-old" title={format!("{verb} {name}")} aria-label={format!("Look at {name}")}
                            on:click={opens({ let kept = (*old).to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>
                            <span class="seen-stage small" data-path={*old}></span>
                        </button>
                    }
                </div>
            ))} }
        </div>
    );
    let mut stages = doc.query_all_in(at, ".seen-stage").unwrap_or_default().into_iter();
    if let Some((stage, (n, seen))) = live.and_then(|it| it.picture.as_ref()).and_then(|it| Some((stages.next()?, it)))
    {
        paint(doc, stage, &n.to_string(), &seen[0]);
    }
    for stage in stages {
        if let Some(path) = path_of(doc, stage) {
            read(doc, stage, nova, path);
        }
    }
    at
}

/// So many pictures of a chapter stand beside each other.
const BESIDE: usize = 3;

/// The pictures of a turn that is over, in their order: the last three, and a press shows those before them.
pub fn strip(doc: &mut Document, node: NodeId, nova: &Nova, thing: ThingId, id: RowId, it: &Line) -> NodeId {
    // A page, or the window of a program.
    let icon = if it.to.is_some() || it.did == Some(What::Ran) { Icon::Globe } else { Icon::Monitor };
    let all: Vec<_> = it.pictures.iter().filter(|it| kept(nova, it.0)).collect();
    if all.is_empty() {
        let names = it.pictures.iter().map(|it| &*it.2).collect::<Vec<_>>().join(", ");
        return ui!(retain doc, node => <div class="work seen-strip"><span class="work-line"><i:{icon}/><span class="fades">{names}</span></span></div>);
    }
    let more = all.len().saturating_sub(BESIDE);
    let (older, last) = all.split_at(more);
    let older = &older[more.saturating_sub(MOST - BESIDE)..];
    let row = |doc: &mut Document, at: NodeId, all: &[&(&str, &str, String)]| {
        // The rows above are whole, and what is left over stands at the end of the first one.
        let begins = BESIDE - (all.len() + BESIDE - 1) % BESIDE;
        ui!(retain doc, at =>
            <div class="seen-row">
                for (i, (path, verb, name)) in all.iter().copied().enumerate(), key = i {
                    <button class="seen-tile" style={if i == 0 && more > 0 { format!("grid-column: {begins}") } else { String::new() }} title={format!("{verb} {name}")} aria-label={format!("Look at {name}")}
                        on:click={opens({ let kept = (*path).to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>
                        <span class="seen-pane"><span class="seen-stage small" data-path={*path}></span></span>
                        <span class="seen-says fades">{name.as_str()}</span>
                    </button>
                }
            </div>
        )
    };
    let at = ui!(retain doc, node =>
        <div class="work seen-strip">
            if more > 0 { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| row(doc, at, older))} }
            {|doc: &mut Document, at| row(doc, at, last)}
            if more > 0 {
                <button class="work-line more-steps digits" aria-expanded={it.open.to_string()}
                    on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>{if it.open { "Show less".into() } else { format!("{more} earlier") }}</button>
            }
        </div>
    );
    for stage in doc.query_all_in(at, ".seen-stage").unwrap_or_default() {
        if let Some(path) = path_of(doc, stage) {
            read(doc, stage, nova, path);
        }
    }
    at
}

/// The file of a stage, and which of `PLACES` it is.
fn path_of(doc: &Document, stage: NodeId) -> Option<(String, usize)> {
    let place = [(2, "tiny"), (3, "newest"), (4, "last"), (1, "small")]
        .into_iter()
        .find(|it| doc.has_class(stage, it.1))
        .map_or(0, |it| it.0);
    Some((doc.attr(stage, "data-path")?.text()?.into_owned(), place))
}

<<<<<<< the-base
/// Those that were read from the disk, those and all that are being read, and all that were found there and whether they can
/// be drawn. A file that is gone has none. The last are those of another computer that nobody can make small: a press shows
/// them.
||||||| 993d694b1b
/// Those that were read from the disk, those that are being read, and all that were found there and whether they can be drawn.
/// A file that is gone has none.
=======
/// Those that were read from the disk, those and all that are being read, and all that were found there and whether they can
/// be drawn. A file that is gone has none.
>>>>>>> as-it-was
#[derive(Default)]
<<<<<<< the-base
struct Read(
    Lately<(String, usize), Option<Seen>, { usize::MAX }, KEEPS>,
    RefCell<HashSet<(String, usize)>>,
    RefCell<HashMap<String, bool>>,
    HashSet<String>,
);

/// What stands in this place comes from another computer, and is asked for by the step it belongs to.
struct Wants(ItemId);

/// How many dots each has that is kept here.
#[cfg(test)]
pub fn copies(nova: &Nova) -> Vec<[u32; 2]> {
    let dots = |it: &Option<Seen>| match &it.as_ref()?.is {
        Drawn::Dots(it) => Some([it.width, it.height]),
        Drawn::Lines(_) => None,
    };
    nova.see::<Read>().0.values().filter_map(dots).collect()
}
||||||| 993d694b1b
struct Read(HashMap<(String, bool), Option<Seen>>, RefCell<HashSet<(String, bool)>>, RefCell<HashMap<String, bool>>);
=======
struct Read(
    Lately<(String, bool), Option<Seen>, { usize::MAX }, KEEPS>,
    RefCell<HashSet<(String, bool)>>,
    RefCell<HashMap<String, bool>>,
);

/// How many dots each has that is kept here.
#[cfg(test)]
pub fn copies(nova: &Nova) -> Vec<[u32; 2]> {
    let dots = |it: &Option<Seen>| match &it.as_ref()?.is {
        Drawn::Dots(it) => Some([it.width, it.height]),
        Drawn::Lines(_) => None,
    };
    nova.see::<Read>().0.values().filter_map(dots).collect()
}
>>>>>>> as-it-was

/// As after a restart.
#[cfg(test)]
pub fn forgets(nova: &mut Nova) {
    *nova.my::<Read>() = Read::default();
}

/// This one is read for as long as the test goes on.
#[cfg(test)]
pub fn takes_long(nova: &mut Nova, path: &str) {
    nova.my::<Read>().1.borrow_mut().extend([0, 1, 2, 3].map(|place| (path.into(), place)));
}

/// It lies there, so it gets its room before it was read.
fn kept(nova: &Nova, path: &str) -> bool {
    let mut found = nova.see::<Read>().2.borrow_mut();
    found.get(path).copied().unwrap_or_else(|| Path::new(path).exists() && found.insert(path.into(), true).is_none())
}

/// How many of its pictures can be drawn.
pub fn there(nova: &Nova, thing: ThingId, is: &Is) -> usize {
    let looks = if let Is::Work(it) = is { it.pictures.iter().filter(|it| kept(nova, it.0)).count() } else { 0 };
    looks + of(is).iter().filter(|it| is_small(nova, thing, it)).count()
}

<<<<<<< the-base
/// The pictures that were read here and stand under this line.
fn of<'a, 'b>(is: &'b Is<'a>) -> &'b [Shot<'a>] {
    match is {
        Is::Work(it) if !it.shown => &it.reads,
        Is::Service { reads, .. } | Is::Quiet { reads, .. } | Is::Rest { reads, .. } | Is::Saw(reads) => reads,
        _ => &[],
||||||| 993d694b1b
fn read(doc: &mut Document, stage: NodeId, nova: &Nova, path: (String, bool)) {
    let cache = nova.see::<Read>();
    if let Some(Some(seen)) = cache.0.get(&path) {
        return paint(doc, stage, &path.0, seen);
=======
/// Which one stands in a place. One that came to rest stands there large until the small one was read.
fn name((path, small): &(String, bool)) -> String {
    format!("{} {path}", if *small { "small" } else { "large" })
}

fn read(doc: &mut Document, stage: NodeId, nova: &Nova, path: (String, bool)) {
    let name = name(&path);
    // One that stands there needs no other copy of itself.
    if doc.painted::<Shot>(stage).is_some_and(|it| it.is.0 == name) {
        return;
    }
    let cache = nova.see::<Read>();
    if let Some(Some(seen)) = cache.0.get(&path, nova.clock) {
        return paint(doc, stage, &name, seen);
>>>>>>> as-it-was
    }
}

/// This one can be looked at: it lies here, or on another computer of the person that did not say it is gone.
pub fn is_there(nova: &Nova, thing: ThingId, it: &Shot) -> bool {
    if nova.desk.is_here(thing) {
        return kept(nova, it.kept);
    }
    far::sends(nova, thing) && nova.see::<Read>().2.borrow().get(it.kept) != Some(&false)
}

/// And it can stand small under its line.
fn is_small(nova: &Nova, thing: ThingId, it: &Shot) -> bool {
    is_there(nova, thing, it) && !nova.see::<Read>().3.contains(it.kept)
}

/// So many stand in the row under a line, in a wide pane and in a narrow one.
const TINY: [usize; 2] = [8, 5];

/// Those that can be drawn, how many are gone, and whether they are of work that goes on.
pub fn read_here<'a>(nova: &Nova, thing: ThingId, is: &Is<'a>) -> (Vec<Shot<'a>>, usize, bool) {
    let all = if nova.desk.is_here(thing) || far::sends(nova, thing) { of(is) } else { &[] };
    let there: Vec<_> = all.iter().filter(|it| is_small(nova, thing, it)).cloned().collect();
    let gone = all.iter().filter(|it| !is_there(nova, thing, it)).count();
    (there, gone, matches!(is, Is::Rest { .. }))
}

/// Where the picture of a place lies, and its copy.
struct Pulled(Option<PathBuf>, PathBuf);

/// One is pulled out as a file: into a box, or into any program that takes one.
fn pulls(doc: &mut Document, at: NodeId) {
    /// Where the button went down.
    struct Held(Option<Arm>);
    doc.on(at, EventKind::PointerDown, |doc, ev| {
        if ev.button == PointerButton::Primary {
            doc.set_pointer_capture(ev.current);
            doc.set_state(ev.current, Held(Some(Arm::new(Vec2::new(ev.x, ev.y), 6.0, Axis::Both))));
        }
    });
    doc.on(at, EventKind::PointerMove, |doc, ev| {
        let Some(held) = doc.state_mut::<Held>(ev.current) else { return };
        if held.0.as_mut().is_some_and(|it| it.advance(Vec2::new(ev.x, ev.y))) {
            held.0 = None;
            let Some(Pulled(lies, kept)) = doc.state::<Pulled>(ev.current) else { return };
            let files = vec![crate::files::still(lies.clone(), kept.clone())];
            doc.start_drag(DragData { files, ..DragData::default() }, None, DragOps::COPY);
        }
    });
    for kind in [EventKind::PointerUp, EventKind::LostPointerCapture] {
        doc.on(at, kind, |doc, ev| doc.set_state(ev.current, Held(None)));
    }
}

/// The pictures that were read, under the line that says so. While it works that is the newest one, which changes in its
/// place, and afterwards a row of tiny ones. Those on another computer of the person have their room until they come.
pub fn read_stands(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    thing: ThingId,
    (all, gone, works): (Vec<Shot<'_>>, usize, bool),
) {
    // A row that never had one has no place for it.
    let had = |doc: &Document| doc.children(node).iter().any(|it| doc.has_class(*it, "read-shots"));
    if all.is_empty() && gone == 0 && !had(doc) {
        return;
    }
<<<<<<< the-base
    let named = |it: &Shot| crate::files::shot_called(nova, it);
    let newest = all.last().filter(|_| works).map(|it| (it.kept, named(it)));
    let tiny = if newest.is_some() { &[][..] } else { &all[..all.len().min(TINY[0])] };
    let over = TINY.map(|most| all.len().saturating_sub(most));
    let rest = |most: usize| all.get(most).map(|it| it.kept.to_owned());
    // Of a turn that goes on only the newest one counts.
    let gone = if newest.is_some() { 0 } else { gone };
    let more = [
        ("read-more if-wide-shots digits", over[0], rest(TINY[0])),
        ("read-more if-few-shots digits", over[1], rest(TINY[1])),
    ];
    let at = ui!(retain doc, node =>
        <div class="read-shots" class:read-none={all.is_empty() && gone == 0}>
            if let Some((path, name)) = &newest {
                <button class="seen-shot read-newest" title={name} aria-label={format!("Look at {name}")}
                    on:click={opens({ let kept = (*path).to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>
                    <span class="seen-stage newest" data-path={*path}></span>
                </button>
            }
            for (i, (path, name)) in tiny.iter().map(|it| (it.kept, named(it))).enumerate(), key = i {
                <button class="read-tiny" class:if-room={i >= TINY[1]} title={&name} aria-label={format!("Look at {name}")}
                    on:click={opens({ let kept = path.to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>
                    <span class="seen-stage tiny" data-path={path}></span>
                </button>
            }
            for (class, many, kept) in more.into_iter().filter(|it| it.1 > 0 && newest.is_none()), key = class {
                <button class={class} aria-label={format!("Look at {many} more")}
                    on:click={opens(move |n| if let Some(kept) = &kept { crate::files::looks_at(n, thing, kept) })}>{format!("+{many}")}</button>
            }
            if gone > 0 { <span class="read-gone">{if gone == 1 { "1 picture is gone".to_owned() } else { format!("{gone} pictures are gone") }}</span> }
        </div>
    );
    stages(doc, at, nova, thing, &all);
}

/// The last ones that it looked at, under its answer. A press on what is behind them goes on from there.
pub fn last(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, all: &[Shot<'_>]) -> NodeId {
    let (before, last) = all.split_at(all.len().saturating_sub(BESIDE));
    let at = ui!(retain doc, at =>
        <div class="read-shots read-last" class:read-none={all.is_empty()}>
            for (i, (path, name)) in last.iter().map(|it| (it.kept, crate::files::shot_called(nova, it))).enumerate(), key = i {
                <button class="read-tiny" title={&name} aria-label={format!("Look at {name}")}
                    on:click={opens({ let kept = path.to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>
                    <span class="seen-stage last" data-path={path}></span>
                </button>
            }
            if let Some(it) = before.last() {
                <button class="act bare read-more digits" aria-label={format!("Look at {} more", before.len())}
                    on:click={opens({ let kept = it.kept.to_owned(); move |n| crate::files::looks_at(n, thing, &kept) })}>{format!("{} more", before.len())}</button>
            }
        </div>
    );
    stages(doc, at, nova, thing, last);
    at
}

/// Brings each into its place, from the disk or from the computer of its agent.
fn stages(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, all: &[Shot<'_>]) {
    for stage in doc.query_all_in(at, ".seen-stage").unwrap_or_default() {
        if let Some(path) = path_of(doc, stage) {
            // Its place is kept when another one comes there, so whoever pulls asks which one it is.
            let shot = all.iter().find(|it| it.kept == path.0);
            if nova.desk.is_here(thing) {
                let lies = shot.and_then(|it| crate::files::lay_at(nova, thing, it));
                let new = doc.state::<Pulled>(stage).is_none();
                doc.set_state(stage, Pulled(lies, PathBuf::from(&path.0)));
                if new {
                    pulls(doc, stage);
                }
            } else if let Some(shot) = shot {
                doc.set_state(stage, Wants(shot.item));
            }
            read(doc, stage, nova, path);
        }
    }
}

/// Which one stands in a place. One that came to rest stands there large until the small one was read.
fn name((path, place): &(String, usize)) -> String {
    format!("{} {path}", ["large", "small", "tiny", "newest", "last"][*place])
}

fn read(doc: &mut Document, stage: NodeId, nova: &Nova, path: (String, usize)) {
    let name = name(&path);
    // One that stands there needs no other copy of itself.
    if doc.painted::<Drawing>(stage).is_some_and(|it| it.is.0 == name) {
        return;
    }
    let cache = nova.see::<Read>();
    if let Some(Some(seen)) = cache.0.get(&path, nova.clock) {
        return paint(doc, stage, &name, seen);
    }
    // One of another computer is asked for once it is in sight.
    if doc.state::<Wants>(stage).is_some() || !cache.1.borrow_mut().insert(path.clone()) {
        return;
    }
    let (post, fine) = (nova.post(), fine(nova));
||||||| 993d694b1b
    let post = nova.post();
=======
    let (post, fine) = (nova.post(), fine(nova));
>>>>>>> as-it-was
    std::thread::spawn(move || {
<<<<<<< the-base
        let seen = Seen::read(Path::new(&path.0), u32::MAX).ok().map(|it| in_place(it, path.1, fine));
||||||| 993d694b1b
        let seen = Seen::read(Path::new(&path.0), DOTS[usize::from(path.1)]).ok();
=======
        let place = PLACES[usize::from(path.1)].map(|it| it * fine);
        let seen = Seen::read(Path::new(&path.0), u32::MAX).ok().map(|it| it.filling(place));
>>>>>>> as-it-was
        post.send(move |n| was_read(n, path, seen));
    });
}

<<<<<<< the-base
/// With no more dots than this place has. The tiny one and the newest stand whole, the others fill theirs.
fn in_place(it: Seen, place: usize, fine: f32) -> Seen {
    let room = PLACES[place].map(|it| it * fine);
    if [TINY_ONE, NEWEST].contains(&place) { it.fitting(room) } else { it.filling(room) }
}

/// The rows have their places: what is in sight and comes from another computer is asked for now, the newest first.
pub fn asks(doc: &mut Document, nova: &Nova, thing: ThingId, scroll: NodeId) {
    let mut free = if nova.desk.is_here(thing) { 0 } else { far::free(nova, thing) };
    if free == 0 {
        return;
    }
    let (room, cache) = (doc.rect(scroll).raw(), nova.see::<Read>());
    for stage in doc.query_all_in(scroll, ".read-shots .seen-stage").unwrap_or_default().into_iter().rev() {
        let (Some(item), Some(path)) = (doc.state::<Wants>(stage).map(|it| it.0), path_of(doc, stage)) else {
            continue;
        };
        let at = doc.rect(stage).raw();
        let seen = at.w > 0.0 && at.y < room.y + room.h && at.y + at.h > room.y;
        let has = doc.painted::<Drawing>(stage).is_some_and(|it| it.is.0 == name(&path));
        // What is on its way for another place comes for this one too.
        let comes = |place: usize| {
            let it = (path.0.clone(), place);
            place != path.1 && cache.1.borrow().contains(&it) && cache.0.get(&it, nova.clock).is_none()
        };
        if !seen || has || (0..PLACES.len()).any(comes) || !cache.1.borrow_mut().insert(path.clone()) {
            continue;
        }
        soon(doc, move |n| far::asks_small(n, thing, item, path));
        free -= 1;
        if free == 0 {
            return;
        }
    }
}

/// It did not come, and is asked for again when somebody sees its place.
pub fn not_yet(nova: &mut Nova, path: &(String, usize)) {
    nova.my::<Read>().1.get_mut().remove(path);
    nova.my::<Sees>();
}

/// Its computer has it no more.
pub fn gone(nova: &mut Nova, path: String) {
    nova.my::<Read>().2.get_mut().insert(path, false);
    nova.my::<Sees>();
}

/// Its line stands alone from now on, and a press on that shows it whole.
pub fn only_large(nova: &mut Nova, path: String) {
    nova.my::<Read>().3.insert(path);
    nova.my::<Sees>();
}

/// It came from another computer, for the place that asked and for those where it rests, so nobody asks for it twice.
pub fn came_small(nova: &Nova, (path, asked): (String, usize), bytes: Vec<u8>) {
    let (post, fine) = (nova.post(), fine(nova));
    std::thread::spawn(move || {
        let Some(it) = Limits::EMBEDDED.decode_premul(&bytes).map(Seen::dots) else {
            return post.send(move |n| only_large(n, path));
        };
        let rests = [TINY_ONE, UNDER].into_iter().filter(|it| *it != asked);
        let all: Vec<_> = [asked].into_iter().chain(rests).map(|at| (at, in_place(it.clone(), at, fine))).collect();
        post.send(move |n| all.into_iter().for_each(|(at, seen)| was_read(n, (path.clone(), at), Some(seen))));
    });
}

pub fn was_read(nova: &mut Nova, path: (String, usize), seen: Option<Seen>) {
    let now = nova.clock;
    let cache = nova.my::<Read>();
    cache.1.get_mut().insert(path.clone());
    let weighs = seen.as_ref().map_or(0, Seen::weighs);
    for gone in cache.0.put(path.clone(), seen.clone(), weighs, now) {
        cache.1.get_mut().remove(&gone);
||||||| 993d694b1b
pub(super) fn was_read(nova: &mut Nova, path: (String, bool), seen: Option<Seen>) {
    let cache = nova.my::<Read>();
    let size = |it: &Seen| if let Drawn::Dots(it) = &it.is { it.bytes.len() } else { 0 };
    if cache.0.values().flatten().chain(&seen).map(size).sum::<usize>() > KEEPS {
        cache.0.clear();
        cache.1.take();
=======
pub(super) fn was_read(nova: &mut Nova, path: (String, bool), seen: Option<Seen>) {
    let now = nova.clock;
    let cache = nova.my::<Read>();
    let weighs = seen.as_ref().map_or(0, Seen::weighs);
    for gone in cache.0.put(path.clone(), seen.clone(), weighs, now) {
        cache.1.get_mut().remove(&gone);
>>>>>>> as-it-was
    }
    let Some(seen) = seen else {
        // It is a line from now on, as one that is gone.
        cache.2.borrow_mut().insert(path.0, false);
        // Whoever has a place for it is drawn again.
        nova.my::<Sees>();
        return;
    };
    nova.later(move |doc, _| {
        for at in doc.query_all(".seen-stage").unwrap_or_default() {
            if path_of(doc, at).as_ref() == Some(&path) {
                paint(doc, at, &name(&path), &seen);
            }
        }
    });
}

/// A picture fills its place from the top, with no dark bars at the sides, and comes over the one before it.
struct Drawing {
    /// Which it is, its size and its dots.
    is: (String, [f32; 2], ImageKey),
    was: Option<([f32; 2], ImageKey)>,
    since: Option<f64>,
    /// All of it stands in the middle of its place, and no dot of it is larger than one.
    whole: bool,
}

/// Which picture stands small in a place, since when, and whether the next one waits for its second.
struct Last(u32, f64, bool);

/// How long a small one stands at least, in thousandths of a second.
const STANDS: f64 = 1_000.0;

/// The live picture of this agent once more, small. False while there is none to show.
pub fn small(doc: &mut Document, at: NodeId, nova: &Nova, by: ThingId) -> bool {
    let Some((n, [_, seen])) = nova.see::<Sees>().0.get(&by).and_then(|it| it.picture.as_ref()) else { return false };
    let now = doc.now;
    if let Some(Last(was, since, waits)) = doc.state_mut::<Last>(at) {
        let left = STANDS - (now - *since);
        if was == n {
            return true;
        }
        if left > 0.0 {
            if !std::mem::replace(waits, true) {
                doc.after_for(at, left, move |doc| {
                    doc.state_mut::<Last>(at).into_iter().for_each(|it| (it.1, it.2) = (it.1 - STANDS, false));
                    soon(doc, |n| _ = n.my::<Sees>());
                });
            }
            return true;
        }
    }
    paint(doc, at, &n.to_string(), seen);
    doc.set_state(at, Last(*n, now, false));
    true
}

pub fn paint(doc: &mut Document, at: NodeId, name: &str, seen: &Seen) {
    let Drawn::Dots(dots) = &seen.is else { return };
    let before = doc.painted::<Drawing>(at).map(|it| (it.is.clone(), it.was));
    if before.as_ref().is_some_and(|(is, _)| is.0 == name) {
        return;
    }
    if let Some((_, Some((_, gone)))) = before {
        doc.remove_image(gone);
    }
    let key = doc.add_mipmapped_image_for(at, (**dots).clone());
    let mut was = before.map(|((_, size, key), _)| (size, key));
    if doc.reduced_motion {
        if let Some((_, gone)) = was.take() {
            doc.remove_image(gone);
        }
    } else if was.is_some() {
        // The final screenshot may sit here for hours. Retire the old one even if no third one arrives.
        doc.after_for(at, FADES * 1000.0 + 16.0, move |doc| {
            let old =
                doc.painted_mut::<Drawing>(at).filter(|shot| shot.is.2 == key).and_then(|mut shot| shot.was.take());
            if let Some((_, gone)) = old {
                doc.remove_image(gone);
                doc.mark_paint(at);
            }
        });
    }
    let whole = ["tiny", "newest"].iter().any(|it| doc.has_class(at, it));
    doc.set_painted(at, Drawing { is: (name.into(), [seen.size.w, seen.size.h], key), was, since: None, whole });
}

impl Painted for Drawing {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let room = cx.content.raw();
        let since = *self.since.get_or_insert(cx.now);
        let there = if self.was.is_none() || cx.doc.reduced_motion {
            1.0
        } else {
            ((cx.now - since) / 1000.0 / FADES).min(1.0)
        };
        cx.scene.push_clip(room, Radii::default());
        let before = self
            .was
            .filter(|_| there < 1.0)
            .map(|(size, key)| (size, key, if self.whole { 1.0 - there as f32 } else { 1.0 }));
        for ([w, h], key, light) in before.into_iter().chain([(self.is.1, self.is.2, there as f32)]) {
            let [wide, high] = [room.w / w.max(1.0), room.h / h.max(1.0)];
            let by = if self.whole { wide.min(high).min(1.0) } else { wide.max(high) };
            let y = if self.whole { room.y + (room.h - h * by) / 2.0 } else { room.y };
            let at = Rect::new(room.x + (room.w - w * by) / 2.0, y, w * by, h * by);
            if let Some(id) = cx.image(key) {
                cx.scene.image(at, Radii::default(), id, light, Sampling::HighQuality);
            }
        }
        cx.scene.pop_clip();
        if there < 1.0 {
            cx.request_frame_at(cx.now);
        }
    }
}

#[cfg(test)]
pub fn held_images(doc: &Document, at: NodeId) -> usize {
    doc.painted::<Drawing>(at).map_or(0, |shot| 1 + usize::from(shot.was.is_some()))
}

/// Which picture is drawn in a place.
#[cfg(test)]
pub fn drawn(doc: &Document, at: NodeId) -> Option<String> {
    doc.painted::<Drawing>(at).map(|it| it.is.0.clone())
}

#[cfg(test)]
impl Sees {
    /// Which picture an agent has here.
    pub fn shows(&self, by: ThingId) -> Option<u32> {
        Some(self.0.get(&by)?.picture.as_ref()?.0)
    }
}
