//! What an agent has in front of it, a page or a window of another program: one picture that stays in its place and changes
//! as the agent goes on, with where that is and what it does there. Once its work is done it is a small one, and a press
//! opens the looks before it. The engines make the pictures, here they are only drawn.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use nova_desk::{Line, RowId, View};
use nova_model::files::file_url;
use nova_model::{Kind, Mark, ThingId, What};
use stencil_image::Limits;
use stencil_ui::gfx::{Radii, Rect, Sampling};
use stencil_ui::{Document, Event, ImageKey, NodeId, PaintCx, Painted, ui};

use super::rows::unfold;
use crate::files::{Drawn, Seen};
use crate::nova::Nova;
use crate::press::{open, opens, soon};
use crate::start::Icon;
use crate::{control, pages, reach, windows};

/// So many of the looks before the last one are shown. Of older ones the computer keeps no picture.
const MOST: usize = 24;
/// The most dots across of a large one and of a small one, and the memory for those that were read from the disk.
const DOTS: [u32; 2] = [1_400, 320];
const KEEPS: usize = 32 << 20;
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
                            (None, Some(path)) => super::follow(n, thing, &file_url(&path)),
                            _ => {}
                        });
                    }}>
                    <span class="seen-stage" data-path={newest}></span>
                    if let Some((n, at)) = &ring { for n in [*n], key = n { <i class="seen-ring" style={at.clone()}></i> } }
                </button>
            }
            if count > 0 { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at =>
                <div class="seen-older">
                    for (i, (old, verb, name)) in older.iter().rev().take(MOST).enumerate(), key = i {
                        <button class="seen-old" title={format!("{verb} {name}")} aria-label={format!("Look at {name}")}
                            on:click={opens({ let link = file_url(old); move |n| super::follow(n, thing, &link) })}>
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
                        on:click={opens({ let link = file_url(path); move |n| super::follow(n, thing, &link) })}>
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

/// The file of a stage, and whether it is a small one.
fn path_of(doc: &Document, stage: NodeId) -> Option<(String, bool)> {
    Some((doc.attr(stage, "data-path")?.text()?.into_owned(), doc.has_class(stage, "small")))
}

/// Those that were read from the disk, those that are being read, and all that were found there and whether they can be drawn.
/// A file that is gone has none.
#[derive(Default)]
struct Read(HashMap<(String, bool), Option<Seen>>, RefCell<HashSet<(String, bool)>>, RefCell<HashMap<String, bool>>);

/// As after a restart.
#[cfg(test)]
pub fn forgets(nova: &mut Nova) {
    *nova.my::<Read>() = Read::default();
}

/// This one is read for as long as the test goes on.
#[cfg(test)]
pub fn takes_long(nova: &mut Nova, path: &str) {
    nova.my::<Read>().1.borrow_mut().extend([true, false].map(|small| (path.into(), small)));
}

/// It lies there, so it gets its room before it was read.
fn kept(nova: &Nova, path: &str) -> bool {
    let mut found = nova.see::<Read>().2.borrow_mut();
    found.get(path).copied().unwrap_or_else(|| Path::new(path).exists() && found.insert(path.into(), true).is_none())
}

/// How many of its pictures can be drawn.
pub fn there(nova: &Nova, it: &Line) -> usize {
    it.pictures.iter().filter(|it| kept(nova, it.0)).count()
}

fn read(doc: &mut Document, stage: NodeId, nova: &Nova, path: (String, bool)) {
    let cache = nova.see::<Read>();
    if let Some(Some(seen)) = cache.0.get(&path) {
        return paint(doc, stage, &path.0, seen);
    }
    if !cache.1.borrow_mut().insert(path.clone()) {
        return;
    }
    let post = nova.post();
    std::thread::spawn(move || {
        let seen = Seen::read(Path::new(&path.0), DOTS[usize::from(path.1)]).ok();
        post.send(move |n| was_read(n, path, seen));
    });
}

pub(super) fn was_read(nova: &mut Nova, path: (String, bool), seen: Option<Seen>) {
    let cache = nova.my::<Read>();
    let size = |it: &Seen| if let Drawn::Dots(it) = &it.is { it.bytes.len() } else { 0 };
    if cache.0.values().flatten().chain(&seen).map(size).sum::<usize>() > KEEPS {
        cache.0.clear();
        cache.1.take();
    }
    cache.0.insert(path.clone(), seen.clone());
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
                paint(doc, at, &path.0, &seen);
            }
        }
    });
}

/// A picture fills its place from the top, with no dark bars at the sides, and comes over the one before it.
struct Shot {
    /// Which it is, its size and its dots.
    is: (String, [f32; 2], ImageKey),
    was: Option<([f32; 2], ImageKey)>,
    since: Option<f64>,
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
    let before = doc.painted::<Shot>(at).map(|it| (it.is.clone(), it.was));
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
            let old = doc.painted_mut::<Shot>(at).filter(|shot| shot.is.2 == key).and_then(|mut shot| shot.was.take());
            if let Some((_, gone)) = old {
                doc.remove_image(gone);
                doc.mark_paint(at);
            }
        });
    }
    doc.set_painted(at, Shot { is: (name.into(), [seen.size.w, seen.size.h], key), was, since: None });
}

impl Painted for Shot {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let room = cx.content.raw();
        let since = *self.since.get_or_insert(cx.now);
        let there = if self.was.is_none() || cx.doc.reduced_motion {
            1.0
        } else {
            ((cx.now - since) / 1000.0 / FADES).min(1.0)
        };
        cx.scene.push_clip(room, Radii::default());
        let before = self.was.filter(|_| there < 1.0).map(|(size, key)| (size, key, 1.0));
        for ([w, h], key, light) in before.into_iter().chain([(self.is.1, self.is.2, there as f32)]) {
            let by = (room.w / w.max(1.0)).max(room.h / h.max(1.0));
            let at = Rect::new(room.x + (room.w - w * by) / 2.0, room.y, w * by, h * by);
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
    doc.painted::<Shot>(at).map_or(0, |shot| 1 + usize::from(shot.was.is_some()))
}

/// Which picture is drawn in a place.
#[cfg(test)]
pub fn drawn(doc: &Document, at: NodeId) -> Option<String> {
    doc.painted::<Shot>(at).map(|it| it.is.0.clone())
}

#[cfg(test)]
impl Sees {
    /// Which picture an agent has here.
    pub fn shows(&self, by: ThingId) -> Option<u32> {
        Some(self.0.get(&by)?.picture.as_ref()?.0)
    }
}
