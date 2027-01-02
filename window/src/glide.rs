//! A press opens something, or something goes, and what stands below finds its new place without a jump. What comes is whole
//! from the first picture on, only its edge and what makes room for it move. Everything is laid out once, where it ends: what
//! moves is only painted elsewhere on the way. A key moves nothing, and neither does another page in the place of one.

use std::collections::HashMap;

use stencil_ui::anim::{AnimId, Keyframe, Timing};
use stencil_ui::css::{Property, TimingFunction};
use stencil_ui::gfx::{Rect, Vec2};
use stencil_ui::{Document, EventKind, NodeId};

use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;

/// What holds things one under the other. The list of sessions has its own way, see `slide`, and so has the talk.
const HOLDS: [&str; 3] = [".centre-in", ".ch-rows", ".pl-in"];
/// What comes later than this did not come of the press.
const WAITS: f64 = 50.0;
/// Nobody sees less than this move.
const LEAST: f32 = 4.0;
/// `--lands`, `--comes` and `--goes`.
const LANDS: TimingFunction = TimingFunction::CubicBezier(0.23, 1.0, 0.32, 1.0);
const COMES: f64 = 90.0;
const GOES: f64 = 60.0;
/// `--unrolls`. What folds goes as fast as it came, wherever it is.
pub const UNROLLS: f64 = 160.0;
/// `--slides`: what takes another place goes there as the cards over the foot do. Panes, tabs, the lines at the left.
pub const SLIDES: f64 = crate::rove::SLIDES;

struct Stood {
    at: Vec2,
    high: f32,
    kids: Vec<NodeId>,
}

/// It is on its way: from how far.
#[derive(Clone, Copy)]
struct Way {
    held: AnimId,
    from: Vec2,
}

/// Until then something slides.
struct Slides(f64);

/// A picture that came late holds it up a little.
const LATE: f64 = 100.0;

fn sets_off(doc: &mut Document, long: f64) {
    let until = doc.now + long + LATE;
    let root = doc.root();
    if doc.state::<Slides>(root).is_none_or(|it| it.0 < until) {
        doc.set_state(root, Slides(until));
    }
}

/// Whether anything is on its way. Then each picture of the screen shows it a step further.
pub fn under_way(doc: &Document) -> bool {
    doc.state::<Slides>(doc.root()).is_some_and(|it| doc.now < it.0)
}

/// How much of its way what draws it has gone. Its clock alone knows that: it can stand while a picture takes long.
fn gone(doc: &Document, held: AnimId) -> f32 {
    let (at, long) = (doc.anim_current_time(held), doc.anim_duration(held));
    at.zip(long).map_or(1.0, |(at, long)| LANDS.evaluate((at / long.max(1.0)).min(1.0) as f32))
}

/// The first step of a way, however long the picture before it took.
const STEP: f64 = 1000.0 / 120.0;
/// And no step after it is longer than this: the way is steep at first, so that one late picture showed only its end. With
/// too few pictures it takes longer instead, but no longer than `IN_ALL` since it set out: then the last step is a larger one.
const MOST: f64 = 20.0;
const IN_ALL: f64 = 250.0;

/// What was sent off together: when its last picture was, when it set out, how much of its time it had until then, and
/// how much there is. `fades` are those that are gone when it is over.
struct Sent {
    seen: f64,
    out: f64,
    gone: f64,
    long: f64,
    held: Vec<AnimId>,
    fades: Vec<(NodeId, AnimId)>,
}

#[derive(Default)]
struct Late(Vec<Sent>);

/// What was just sent off is one step on its way in the next picture and no further. This one pays for a page that is new, and
/// took a part of the way with it: the longer it took, the further the first step.
pub fn waits(doc: &mut Document, node: NodeId) {
    let mut held: Vec<_> = doc.state::<Way>(node).map(|it| it.held).into_iter().collect();
    held.extend(doc.state::<Ends>(node).into_iter().flat_map(|it| it.held.iter().copied()));
    let fades = doc.state::<Fades>(node).map(|it| it.0);
    held.extend(fades);
    let (now, root) = (doc.now, doc.root());
    let mut late = doc.take_state::<Late>(root).unwrap_or_default();
    // What was sent off before goes on by the clock that it has.
    held.retain(|it| !late.0.iter().any(|sent| sent.held.contains(it)));
    if !held.is_empty() {
        // Held by the kit meanwhile, or a very long picture would be the end of it.
        held.iter().for_each(|it| doc.anim_defer_start(*it));
        let long = held.iter().filter_map(|it| doc.anim_duration(*it)).fold(0.0, f64::max);
        let fades = fades.filter(|it| held.contains(it)).map(|it| (node, it));
        match late.0.last_mut().filter(|it| it.seen == now && it.gone == 0.0) {
            Some(it) => {
                it.long = it.long.max(long);
                it.held.extend(held);
                it.fades.extend(fades);
            }
            None => {
                late.0.push(Sent { seen: now, out: now, gone: 0.0, long, held, fades: fades.into_iter().collect() })
            }
        }
    }
    doc.set_state(root, late);
}

/// At the start of each picture, before the kit looks which ways are at their end.
pub fn goes_on(doc: &mut Document) {
    let root = doc.root();
    let Some(mut late) = doc.take_state::<Late>(root) else { return };
    let now = doc.now;
    late.0.retain_mut(|it| {
        let since = now - it.seen;
        if since <= 0.0 {
            return true;
        }
        // What set out again meanwhile, or was put where it ends, is not moved on any more.
        it.held.retain(|held| doc.anim_state(*held).is_some());
        let first = it.gone == 0.0;
        if first {
            it.out = now;
        }
        let most = if first { STEP } else { MOST };
        let by = if now - it.out >= IN_ALL { it.long - it.gone } else { since.min(most) };
        (it.seen, it.gone) = (now, it.gone + by);
        if first || by != since {
            it.held.iter().for_each(|held| doc.anim_seek(*held, it.gone));
            sets_off(doc, it.long - it.gone);
        }
        let on = it.gone < it.long;
        if !on {
            for (node, held) in &it.fades {
                // Put back and lifted once more it fades by another clock, which has its own end.
                if doc.contains(*node) && doc.state::<Fades>(*node).is_some_and(|now| now.0 == *held) {
                    stays(doc, *node);
                    // Its style is read at once, or the kit would take it out of the row only with the next picture.
                    doc.rect(*node);
                }
            }
        }
        on
    });
    if !late.0.is_empty() {
        doc.set_state(root, late);
    }
}

/// How many ways and edges it moves with each picture.
#[cfg(test)]
pub fn clocks(doc: &Document) -> usize {
    doc.state::<Late>(doc.root()).map_or(0, |it| it.0.iter().map(|it| it.held.len()).sum())
}

/// It fades.
struct Fades(AnimId);

/// As long as it has this class it is there, whatever its own style says: `.fades-out` in top.css.
const FADES: &str = "fades-out";

/// It fades by the clock that its edge had when it set out.
pub fn fading(doc: &Document, node: NodeId) -> bool {
    doc.state::<Fades>(node).is_some()
}

/// It goes, and is seen less and less until what slides has arrived. Its own style would fade it by a clock that no late picture
/// holds, and then it was gone before anybody saw it go.
pub fn fades(doc: &mut Document, node: NodeId, long: f64) {
    if fading(doc, node) {
        return;
    }
    doc.add_class(node, FADES);
    let held = runs(doc, node, Property::Opacity, "1", "0", long);
    doc.set_state(node, Fades(held));
}

/// It is gone, or was put back before it was and is there whole.
pub fn stays(doc: &mut Document, node: NodeId) {
    if let Some(it) = doc.take_state::<Fades>(node) {
        doc.anim_cancel(it.0);
        doc.remove_class(node, FADES);
    }
}

/// From where it was painted a moment ago to where it stands now, which is so far.
pub fn goes(doc: &mut Document, node: NodeId, by: Vec2, long: f64) {
    // Turned round half way it goes on from there.
    let from = by + off(doc, node);
    // Its last way would run on under this one until its time is over, and with many in a row all of them.
    if let Some(it) = doc.take_state::<Way>(node) {
        doc.anim_cancel(it.held);
    }
    let zoom = doc.current_zoom(node);
    let start = format!("{}px {}px", from.x / zoom, from.y / zoom);
    let held = runs(doc, node, Property::Translate, &start, "0px 0px", long);
    doc.set_state(node, Way { held, from });
}

/// It is on its way to another place, or out of the row.
pub fn goes_there(doc: &Document, node: NodeId) -> bool {
    off(doc, node) != Vec2::ZERO || fading(doc, node)
}

/// How far from where it stands one sees it, while it is on its way.
pub fn off(doc: &Document, node: NodeId) -> Vec2 {
    doc.state::<Way>(node).map_or(Vec2::ZERO, |it| it.from * (1.0 - gone(doc, it.held)))
}

/// From now on it stands where it ends, and is as large as it is.
pub fn rests(doc: &mut Document, node: NodeId) {
    let held = doc.take_state::<Way>(node).map(|it| it.held);
    let edge = doc.take_state::<Ends>(node).map(|it| it.held).unwrap_or_default();
    held.into_iter().chain(edge).for_each(|it| doc.anim_cancel(it));
}

/// Its last edge is on its way.
struct Ends {
    held: Vec<AnimId>,
    from: f32,
    to: f32,
}

/// How much of it one sees, also while its last edge is on its way. `rest`: how much that is when it stands.
pub fn shown(doc: &Document, node: NodeId, rest: f32) -> f32 {
    let way = doc.state::<Ends>(node).zip(doc.state::<Ends>(node).and_then(|it| it.held.first()));
    way.map(|(it, held)| (it, gone(doc, *held)))
        .filter(|it| it.1 < 1.0)
        .map_or(rest, |(it, part)| it.from + (it.to - it.from) * part)
}

/// Its right edge goes from where one saw it to where it ends. What is in it is laid out once, for its end, and what goes keeps
/// how it was. `to`: how wide it will be, nothing when it goes.
pub fn ends(doc: &mut Document, node: NodeId, [from, to]: [f32; 2], long: f64) {
    if let Some(it) = doc.take_state::<Ends>(node) {
        it.held.into_iter().for_each(|it| doc.anim_cancel(it));
    }
    if (from - to).abs() < 0.5 {
        return;
    }
    let (zoom, most) = (doc.current_zoom(node), from.max(to));
    let round = match () {
        () if doc.has_class(node, "bundle") => "var(--r-strip)",
        () if doc.has_class(node, "bubble") => "18px",
        () => "var(--r-tab)",
    };
    // Its ground goes on behind the edge, which has no colour, so that what is in it has only the room it will have.
    let more = if to > 0.0 { most - to } else { 0.0 };
    let hold = || {
        let wide = Keyframe::new().text(Property::Width, &format!("{}px", most / zoom));
        wide.text(Property::BorderRightWidth, &format!("{}px", more / zoom))
    };
    let cut = |seen: f32| {
        let by = (most - seen) / zoom;
        Keyframe::new().text(Property::ClipPath, &format!("inset(0 {by}px 0 0 round {round})"))
    };
    let timing = || Timing { duration: long, easing: LANDS, ..Timing::default() };
    sets_off(doc, long);
    let held = [vec![hold(), hold()], vec![cut(from), cut(to)]].map(|it| doc.animate(node, it, timing()));
    doc.set_state(node, Ends { held: held.into(), from, to });
}

/// What lies in something whose edge is on its way, and is cut by it: `[from, to]` is how much of it lies behind that.
pub fn cuts(doc: &mut Document, node: NodeId, [from, to]: [f32; 2], long: f64) {
    if let Some(it) = doc.take_state::<Ends>(node) {
        it.held.into_iter().for_each(|it| doc.anim_cancel(it));
    }
    let (zoom, wide) = (doc.current_zoom(node), doc.box_size(node).w);
    let [from, to] = [from, to].map(|it| it.max(0.0));
    let [first, last] = [from, to].map(|it| format!("inset(0 {}px 0 0)", it / zoom));
    let held = vec![runs(doc, node, Property::ClipPath, &first, &last, long)];
    doc.set_state(node, Ends { held, from: wide - from, to: wide - to });
}

/// Whoever knows where it was painted says it the next time, and nothing is added to that.
pub fn forgets(doc: &mut Document, node: NodeId) {
    if let Some(it) = doc.state_mut::<Way>(node) {
        it.from = Vec2::ZERO;
    }
}

/// What takes another place and another size at once. It is laid out where it ends, with as much of its own ground around that
/// as it had, and its edge goes there: what is in it is laid out and wrapped once.
struct Shape {
    held: Vec<AnimId>,
    all: Rect,
    /// How much of that is hidden at each side, from the top round to the left, at first and at the end.
    cut: [[f32; 4]; 2],
    since: f64,
    long: f64,
}

fn between(small: Rect, large: Rect) -> [f32; 4] {
    [small.y - large.y, large.right() - small.right(), large.bottom() - small.bottom(), small.x - large.x]
}

/// Where one sees it in the window, also while its edge is on its way.
pub fn seen(doc: &Document, node: NodeId) -> Rect {
    if let Some(it) = doc.state::<Shape>(node).filter(|it| doc.now - it.since < it.long) {
        let part = LANDS.evaluate(((doc.now - it.since) / it.long) as f32);
        let [top, right, bottom, left] = std::array::from_fn(|n| it.cut[0][n] + (it.cut[1][n] - it.cut[0][n]) * part);
        return Rect::new(it.all.x + left, it.all.y + top, it.all.w - left - right, it.all.h - top - bottom);
    }
    let (at, size) = (doc.offset_in(node, doc.root()), doc.box_size(node));
    Rect::new(at.x, at.y, size.w, size.h)
}

/// From now on it stands where it ends.
pub fn lets_go(doc: &mut Document, node: NodeId) {
    if let Some(it) = doc.take_state::<Shape>(node) {
        it.held.into_iter().for_each(|it| doc.anim_cancel(it));
    }
}

/// It stands there already, and its edge comes from where one saw it. `node` has its place by `left` and `top`.
pub fn shapes(doc: &mut Document, node: NodeId, from: Rect, long: f64) {
    lets_go(doc, node);
    let zoom = doc.current_zoom(node);
    let to = seen(doc, node);
    if between(from, to).iter().all(|it| it.abs() < 0.5) {
        return;
    }
    let (x, y) = (from.x.min(to.x), from.y.min(to.y));
    let all = Rect::new(x, y, from.right().max(to.right()) - x, from.bottom().max(to.bottom()) - y);
    let cut = [between(from, all), between(to, all)];
    let above = doc.parent(node).map_or(Vec2::ZERO, |it| doc.offset_in(it, doc.root()));
    let held = [
        (Property::Left, all.x - above.x),
        (Property::Top, all.y - above.y),
        (Property::Width, all.w),
        (Property::Height, all.h),
        (Property::PaddingTop, cut[1][0]),
        (Property::PaddingRight, cut[1][1]),
        (Property::PaddingBottom, cut[1][2]),
        (Property::PaddingLeft, cut[1][3]),
    ];
    let frame = || held.iter().fold(Keyframe::new(), |it, (what, far)| it.text(*what, &format!("{}px", far / zoom)));
    let timing = Timing { duration: long, easing: LANDS, ..Timing::default() };
    let held = vec![doc.animate(node, vec![frame(), frame()], timing)];
    edges(doc, node, Shape { held, all, cut, since: doc.now, long });
}

/// It goes. It keeps its place and is laid out no more, and as much of it as one saw is covered up to `to`.
pub fn covered(doc: &mut Document, node: NodeId, from: Rect, to: Rect, long: f64) {
    lets_go(doc, node);
    let all = seen(doc, node);
    let cut = [between(from, all), between(to, all)];
    edges(doc, node, Shape { held: vec![], all, cut, since: doc.now, long });
}

fn edges(doc: &mut Document, node: NodeId, mut shape: Shape) {
    let zoom = doc.current_zoom(node);
    let edge = |all: [f32; 4]| {
        let by = all.map(|it| format!("{}px", it / zoom)).join(" ");
        Keyframe::new().text(Property::ClipPath, &format!("inset({by} round var(--r-pane))"))
    };
    let timing = Timing { duration: shape.long, easing: LANDS, ..Timing::default() };
    sets_off(doc, shape.long);
    shape.held.push(doc.animate(node, shape.cut.map(edge).into(), timing));
    doc.set_state(node, shape);
}

/// The lines of a list at the left, and what stands under them. Of many only those in sight are drawn, and folding a group can
/// turn the one kind of list into the other, so a line is known by its name and not by its node.
pub type Lines = Vec<(String, NodeId, f32)>;
/// The heading over those that are pinned. It is none of the lines, and there only while one is pinned.
const PINS: &str = ".pins";

/// `list` is the class of what holds them, `under` what stands below it. `at`: all of the left side.
pub fn lines(doc: &Document, at: NodeId, list: &str, under: &[&str]) -> Lines {
    let within = |node: NodeId, what: &str| doc.query_all_in(node, what).unwrap_or_default();
    let Some(list) = within(at, list).first().copied() else { return vec![] };
    let (from, down) = (doc.offset_in(list, doc.root()).y, doc.node(list).scroll.y);
    let mut found: Lines = vec![];
    for it in within(list, ".line:not(.bye)") {
        let named = within(it, "[id]").first().and_then(|its| doc.attr(*its, "id")?.text().map(|id| id.into_owned()));
        // Where its words begin: the air over it is another one when it is first in the list, or was.
        let words = kids(doc, it).first().copied().unwrap_or(it);
        // In the hand, or out of its way.
        let off = crate::moving::off(doc, list, words).y;
        found.extend(named.map(|id| (id, it, from + doc.offset_in(words, list).y + off - down)));
    }
    found.extend(within(list, PINS).iter().map(|it| (PINS.into(), *it, from + doc.offset_in(*it, list).y - down)));
    for what in under {
        for it in within(at, what) {
            let down = if doc.parent(it) == Some(list) { down } else { 0.0 };
            found.push(((*what).into(), it, doc.offset_in(it, doc.root()).y - down));
        }
    }
    found.sort_by(|a, b| a.2.total_cmp(&b.2));
    found
}

/// What a row of the list has when it is more than its name.
const NEW: &str = ".works-in, .asks-whole";

/// The lines go to where they stand now. Those that are gone stay where they were, and the edge of what comes up under them goes
/// over them.
pub fn slide(doc: &mut Document, list: NodeId, was: &Lines, now: &Lines) {
    let lines = |all: &Lines| all.iter().filter(|it| it.0 != PINS).cloned().collect::<Lines>();
    let pins = now.iter().find(|it| it.0 == PINS && !was.iter().any(|it| it.0 == PINS)).cloned();
    let (was, now) = (&lines(was), &lines(now));
    let stays = |name: &str| now.iter().find(|it| it.0 == name);
    // It comes out from under the line that stood there.
    if let Some(((_, node, y), (name, line, from))) = pins.zip(was.first())
        && let Some(to) = stays(name)
    {
        let from = from + off(doc, *line).y;
        closes(doc, node, 0.0, [y - from, y - to.2]);
    }
    let gone = doc.query_all_in(list, ".line.bye").unwrap_or_default();
    // From below, with the edge of the last one that stays, at first and at the end.
    let mut edge = None;
    for (name, line, y) in was.iter().rev() {
        let y = y + off(doc, *line).y;
        if let Some(it) = stays(name) {
            edge = Some([y, it.2]);
            continue;
        }
        let Some(its) = kids(doc, *line).first().copied().filter(|_| gone.contains(line)) else { continue };
        let (high, stands) = (doc.box_size(its).h, doc.offset_in(its, doc.root()).y - doc.node(list).scroll.y);
        let [from, to] = *edge.get_or_insert([y + high, stands]);
        closes(doc, its, y - stands, [y - from, y - to]);
    }
    for (name, line, _) in now {
        if !was.iter().any(|it| it.0 == *name) {
            rests(doc, *line);
            kids(doc, *line).into_iter().for_each(|it| rests(doc, it));
        }
    }
    // The next line stood right under one that grew. Its new words come out as soon as that one is off them.
    for ((name, line, y), below) in now.iter().zip(now.iter().skip(1)) {
        let Some(at) = was.iter().position(|it| it.0 == *name) else { continue };
        let Some(under) = was.get(at + 1).filter(|it| it.0 == below.0) else { continue };
        let grew = (below.2 - y) - (under.2 - was[at].2);
        if grew > LEAST {
            for its in doc.query_all_in(*line, NEW).unwrap_or_default() {
                let shows = |at: f32, it: &str| Keyframe::new().at(at).text(Property::Opacity, it);
                let timing = Timing { duration: SLIDES, easing: TimingFunction::Linear, ..Timing::default() };
                doc.animate(its, vec![shows(0.0, "0"), shows(0.5, "0"), shows(1.0, "1")], timing);
            }
        }
    }
    passes(doc, was, now);
    along(doc, was, now, None);
}

/// Where two lines change places the one that goes further is the one that somebody moved, and of two that go as far the one
/// that goes up. It goes over the other on a ground of its own, so that their words never mix.
pub fn passes(doc: &mut Document, was: &Lines, now: &Lines) {
    let went = now.iter().enumerate().filter_map(|(at, (name, node, y))| {
        let from = was.iter().position(|it| it.0 == *name)?;
        Some((*node, from, at, was[from].2 - y))
    });
    let mut went: Vec<_> = went.collect();
    went.sort_by(|a, b| (a.3.abs().total_cmp(&b.3.abs())).then(a.3.total_cmp(&b.3)));
    for (n, (node, from, at, _)) in went.iter().enumerate() {
        if went[..n].iter().any(|it| (it.1 < *from) != (it.2 < *at)) {
            let over = Keyframe::new().text(Property::ZIndex, &n.to_string());
            let over = over.text(Property::BackgroundColor, "var(--lifts)");
            doc.animate(
                *node,
                vec![over.clone(), over],
                Timing { duration: SLIDES, easing: LANDS, ..Timing::default() },
            );
        }
    }
}

/// It stays `by` from where it is laid out, and is covered from below. `over` as in `uncovers`.
pub fn closes(doc: &mut Document, node: NodeId, by: f32, over: [f32; 2]) {
    rests(doc, node);
    let (high, zoom) = (doc.box_size(node).h, doc.current_zoom(node));
    let at = format!("0px {}px", by / zoom);
    let stays = runs(doc, node, Property::Translate, &at, &at, SLIDES);
    let [from, to] = over.map(|it| (it + high) / zoom);
    let cut = |by: f32| format!("inset(0 0 {by}px 0)");
    let held = vec![stays, runs(doc, node, Property::ClipPath, &cut(from), &cut(to), SLIDES)];
    let [from, to] = over.map(|it| -it);
    doc.set_state(node, Ends { held, from, to });
}

#[derive(Default)]
struct Glide {
    /// The first picture after a press. At rest the clock stands, so the press itself has no time.
    pressed: Option<f64>,
    /// How everything stood when somebody pressed, until the first of it changes.
    stood: Option<HashMap<NodeId, Stood>>,
    /// Something unrolls, and what stands below goes along by itself.
    rolls: bool,
}

/// Something unrolls because of the press. Whatever else that changed did so in the same picture.
pub fn rolled(doc: &mut Document) {
    let root = doc.root();
    if let Some(it) = doc.state_mut::<Glide>(root) {
        it.rolls = true;
    }
}

/// The press led to another page, and what stands under that is where it is at once.
pub fn turned(doc: &mut Document) {
    let root = doc.root();
    if let Some(it) = doc.state_mut::<Glide>(root) {
        it.stood = None;
    }
}

/// How the list was, and how wide the window. And how large each page was.
#[derive(Default)]
struct Sides {
    list: (bool, bool),
    window: f32,
    pages: HashMap<NodeId, [f32; 2]>,
}

/// The rooms of all pages that were opened. They say it themselves: to search for them in every picture costs more the more
/// there is in the window.
struct Pages(Vec<NodeId>);

/// The room of a page, whose size this looks after.
pub fn holds(doc: &mut Document, page: NodeId) {
    let root = doc.root();
    match doc.state_mut::<Pages>(root) {
        Some(all) => all.0.push(page),
        None => doc.set_state(root, Pages(vec![page])),
    }
}

/// The panes begin further left or right (`panes`), and the tabs go with them (`top`). A page would make itself anew for
/// every picture: it is as large as the larger of both until they stand, so it does that once.
fn sides(doc: &mut Document, nova: &Nova) {
    let root = doc.root();
    let mut held = doc.take_state::<Pages>(root).map_or(vec![], |it| it.0);
    held.retain(|it| doc.is_attached(*it));
    let pages = held
        .iter()
        .map(|it| {
            (*it, {
                let size = doc.box_size(*it);
                [size.w, size.h]
            })
        })
        .collect();
    doc.set_state(root, Pages(held));
    let now = Sides { list: (nova.slim(), nova.large()), window: doc.viewport.w, pages };
    let was = doc.state_mut::<Sides>(root).map(std::mem::take);
    if let Some(was) = was.filter(|it| {
        it.list != now.list
            && it.window == now.window
            && !nova.narrow
            && !crate::pace::at_once(doc)
            && all(doc, ".held").is_empty()
    }) {
        for (page, size) in &now.pages {
            let Some(old) = was.pages.get(page) else { continue };
            let zoom = doc.current_zoom(*page);
            for (what, old, new) in [(Property::Width, old[0], size[0]), (Property::Height, old[1], size[1])] {
                let most = format!("{}px", old.max(new) / zoom);
                runs(doc, *page, what, &most, &most, SLIDES);
            }
        }
    }
    doc.set_state(root, now);
}

pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.set_state(root, Glide::default());
    doc.on_capture_event(root, EventKind::PointerUp, |doc, _| {
        let (root, stood) = (doc.root(), stands(doc));
        if let Some(it) = doc.state_mut::<Glide>(root) {
            (it.stood, it.pressed, it.rolls) = (Some(stood), None, false);
        }
    });
}

// How often the whole window was searched for something.
#[cfg(test)]
thread_local! { static SEARCHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn all(doc: &Document, what: &str) -> Vec<NodeId> {
    #[cfg(test)]
    SEARCHED.set(SEARCHED.get() + 1);
    doc.query_all(what).unwrap_or_default()
}

/// One in the view of a box goes as that does.
// The activity of the foot has a way of its own along the ground: both together threw it under the window.
const SHEETS: &str = ".sheet:not(.over-sheet, .foot-holds)";

fn kids(doc: &Document, node: NodeId) -> Vec<NodeId> {
    doc.children(node).iter().copied().filter(|it| !doc.node(*it).is_text()).collect()
}

fn stand(doc: &Document, node: NodeId, above: NodeId) -> Stood {
    Stood { at: doc.offset_in(node, above), high: doc.box_size(node).h, kids: kids(doc, node) }
}

/// Where everything stands that could move, each in what holds it.
fn stands(doc: &Document) -> HashMap<NodeId, Stood> {
    let mut stood = HashMap::new();
    let root = doc.root();
    stood.extend(all(doc, SHEETS).into_iter().map(|it| (it, stand(doc, it, root))));
    let mut left: Vec<_> = HOLDS.iter().flat_map(|what| all(doc, what)).map(|it| (it, root)).collect();
    while let Some((node, above)) = left.pop() {
        let it = stand(doc, node, above);
        left.extend(it.kids.iter().map(|kid| (*kid, node)));
        stood.insert(node, it);
    }
    stood
}

impl Glide {
    /// What is in `node` and stands elsewhere than before. Whether anything does.
    fn looks(&mut self, doc: &mut Document, was: &HashMap<NodeId, Stood>, node: NodeId, more: f32) -> bool {
        let (Some(before), kids) = (was.get(&node), kids(doc, node)) else { return true };
        let new: Vec<_> = kids.iter().copied().filter(|it| !before.kids.contains(it)).collect();
        // Another page in the place of one is there at once.
        if !new.is_empty() && before.kids.iter().any(|it| !kids.contains(it)) {
            return true;
        }
        let (mut inside, mut differs) = (false, more.abs() > LEAST);
        for kid in kids {
            let Some(old) = was.get(&kid) else { continue };
            let it = stand(doc, kid, node);
            let (by, grew) = (old.at - it.at, it.high - old.high);
            if by.y.abs() > LEAST {
                differs = true;
                goes(doc, kid, Vec2::new(0.0, by.y), UNROLLS);
            }
            if grew.abs() > LEAST {
                inside |= grew * more > 0.0;
                self.looks(doc, was, kid, grew);
            }
        }
        // Its edge goes down with what makes room, and what was added is whole behind it.
        if more > LEAST && !inside {
            opens(doc, node, more);
        }
        differs
    }

    fn sheet(&mut self, doc: &mut Document, old: &Stood, node: NodeId) -> bool {
        let it = stand(doc, node, doc.root());
        let (by, grew) = (old.at - it.at, it.high - old.high);
        let long = if grew >= 0.0 { COMES } else { GOES };
        if by.x.abs().max(by.y.abs()) > LEAST {
            goes(doc, node, by, long);
        }
        if grew > LEAST {
            let (by, round) = (grew / doc.current_zoom(node), "round var(--r-sheet)");
            runs(
                doc,
                node,
                Property::ClipPath,
                &format!("inset(0 0 {by}px 0 {round})"),
                &format!("inset(0 {round})"),
                long,
            );
        } else if grew < -LEAST {
            // Its ground is drawn as high as it is, so this one is laid out on the way: a sheet is small.
            let zoom = doc.current_zoom(node);
            runs(
                doc,
                node,
                Property::MinHeight,
                &format!("{}px", old.high / zoom),
                &format!("{}px", it.high / zoom),
                long,
            );
        }
        by.x.abs().max(by.y.abs()).max(grew.abs()) > LEAST
    }
}

/// Lines of a list that holds only what is in sight, by their names, before the press and now. Each goes from where it stood,
/// and the edge of what is new goes with the line under it. `ends`: how far down one sees, for a list whose last line may be
/// one of the new ones.
pub fn along<K: PartialEq>(doc: &mut Document, was: &[(K, NodeId, f32)], now: &[(K, NodeId, f32)], ends: Option<f32>) {
    let moved = |(name, _, y): &(K, NodeId, f32)| was.iter().find(|it| it.0 == *name).map(|it| it.2 - y);
    let by: Vec<_> = now.iter().map(moved).collect();
    let last = by.iter().rposition(Option::is_some);
    for (i, (_, node, y)) in now.iter().enumerate() {
        let next = by[i..].iter().zip(&now[i..]).find_map(|(by, it)| by.map(|by| (by, it.2)));
        let before = by[..i].iter().rev().flatten().next().copied();
        match (by[i], next) {
            (Some(by), _) if by.abs() > LEAST => goes(doc, *node, Vec2::new(0.0, by), UNROLLS),
            // It came into sight from above, with what stands under it.
            (None, Some((by, _))) if before.is_none() && by.abs() > LEAST => {
                goes(doc, *node, Vec2::new(0.0, by), UNROLLS);
            }
            // All goes up, and it came between: it goes along, or it stands on what is still over it.
            (None, Some((by, _))) if by > LEAST && before.is_some_and(|it| it > LEAST) => {
                goes(doc, *node, Vec2::new(0.0, before.unwrap_or(by)), UNROLLS);
            }
            (None, Some((by, edge))) if by < -LEAST => uncovers(doc, *node, [y - edge - by, y - edge], UNROLLS),
            // It came into sight from below, with what stands over it.
            (None, None) if before.is_some_and(|it| it > LEAST) => {
                goes(doc, *node, Vec2::new(0.0, before.unwrap_or_default()), UNROLLS);
            }
            // Nothing stands under it, or that went out of sight.
            (None, None) if let (Some(ends), Some(first)) = (ends, last.and_then(|it| now.get(it + 1))) => {
                uncovers(doc, *node, [y - first.2, y - ends], UNROLLS);
            }
            _ => {}
        }
    }
}

/// Its edge comes down to where it ends. A mask and no clip: what is still behind it can be pressed already.
pub fn opens(doc: &mut Document, node: NodeId, by: f32) {
    let (high, zoom) = (doc.box_size(node).h, doc.current_zoom(node));
    let frame = |high: f32| {
        Keyframe::new()
            .text(Property::MaskImage, "linear-gradient(#000, #000)")
            .text(Property::MaskRepeat, "no-repeat")
            .text(Property::MaskSize, &format!("100% {}px", high / zoom))
    };
    let frames = vec![frame(high - by), frame(high)];
    sets_off(doc, UNROLLS);
    doc.animate(node, frames, Timing { duration: UNROLLS, easing: LANDS, ..Timing::default() });
}

/// It got lower, and its edge goes up from `by` under where it ends. This is the ground of something and nothing is in it.
pub fn draws_up(doc: &mut Document, node: NodeId, by: f32) {
    let (high, zoom) = (doc.box_size(node).h, doc.current_zoom(node));
    let hold = || Keyframe::new().text(Property::Height, &format!("{}px", (high + by) / zoom));
    doc.animate(node, vec![hold(), hold()], Timing { duration: SLIDES, easing: LANDS, ..Timing::default() });
    let [from, to] = [0.0, by].map(|it| format!("inset(0 0 {}px 0 round var(--r-box))", it / zoom));
    runs(doc, node, Property::ClipPath, &from, &to, SLIDES);
}

/// What lies over it goes up and uncovers it. `over`: how far down that reaches in it, at first and at the end.
pub fn bares(doc: &mut Document, node: NodeId, over: [f32; 2]) {
    if over[0] > LEAST {
        let zoom = doc.current_zoom(node);
        let [from, to] = over.map(|it| format!("inset({}px 0 0 0)", it / zoom));
        runs(doc, node, Property::ClipPath, &from, &to, SLIDES);
    }
}

/// `over`: how far its upper edge is under the one that goes down, at first and at the end.
pub fn uncovers(doc: &mut Document, node: NodeId, over: [f32; 2], long: f64) {
    let (high, zoom) = (doc.box_size(node).h, doc.current_zoom(node));
    let [from, to] = over.map(|it| format!("inset(0 0 {}px 0)", (it + high) / zoom));
    runs(doc, node, Property::ClipPath, &from, &to, long);
}

/// What stood further down is there now, and comes up to it.
pub fn rises(doc: &mut Document, node: NodeId, from: f32) {
    runs(doc, node, Property::Translate, &format!("0px {from}px"), "0px 0px", COMES);
}

/// It is new between others that make room for it.
pub fn shows(doc: &mut Document, node: NodeId) {
    runs(doc, node, Property::Opacity, "0", "1", COMES);
}

fn runs(doc: &mut Document, node: NodeId, what: Property, from: &str, to: &str, long: f64) -> AnimId {
    let frames = vec![Keyframe::new().text(what, from), Keyframe::new().text(what, to)];
    sets_off(doc, long);
    doc.animate(node, frames, Timing { duration: long, easing: LANDS, ..Timing::default() })
}

/// The first change after a press. What comes later, from an engine, was not opened by the hand and is there at once.
pub struct Settles;

impl Area for Settles {
    fn draw(&mut self, _: &mut Document, _: &Nova, _: &News) {}

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        sides(doc, nova);
        crate::unroll::fit(doc);
        let root = doc.root();
        if doc.state::<Glide>(root).is_none_or(|it| it.stood.is_none()) {
            return;
        }
        let Some(mut it) = doc.state_mut::<Glide>(root).map(std::mem::take) else { return };
        let by_hand = !crate::pace::at_once(doc)
            && !doc.has_class(root, "by-key")
            && doc.now - *it.pressed.get_or_insert(doc.now) <= WAITS;
        if let Some(was) = it.stood.take().filter(|_| by_hand) {
            let mut differs = false;
            for node in HOLDS.iter().flat_map(|what| all(doc, what)).collect::<Vec<_>>() {
                let more = was.get(&node).map_or(0.0, |old| doc.box_size(node).h - old.high);
                differs |= it.looks(doc, &was, node, more);
            }
            for node in all(doc, SHEETS) {
                differs |= was.get(&node).is_some_and(|old| it.sheet(doc, old, node));
            }
            it.stood = (!differs && !it.rolls).then_some(was);
        }
        doc.set_state(root, it);
    }
}

#[cfg(test)]
mod tests {
    use stencil_ui::{Key, Modifiers, NodeId, ui};

    use crate::tests::Screen;

    /// Three things under each other, 40 high each, and a button that does nothing by itself.
    fn three() -> (Screen, NodeId) {
        let mut s = Screen::new();
        let ui = &mut s.window.ui;
        let body = ui.body();
        let mut holds = NodeId::default();
        ui!(retain ui, body => <div class="tried" style="position: fixed; left: 0; top: 0; z-index: 99; width: 300px; background: var(--page)">
            <button class="act" id="does">"Open"</button>
            <div ref={&mut holds} class="centre-in" style="display: block; padding: 0; margin: 0">
                <div id="one" style="height: 40px"></div><div id="two" style="height: 40px"></div><div id="three" style="height: 40px"></div>
            </div>
        </div>);
        s.run(600.0);
        (s, holds)
    }

    fn high(s: &mut Screen, what: &str, to: u32) {
        let node = s.one(what);
        s.window.ui.set_style(node, format!("height: {to}px"));
    }

    fn top(s: &mut Screen, what: &str) -> f32 {
        let node = s.one(what);
        s.rect(node)[1]
    }

    /// Where it is in each picture until it stands still.
    fn way(s: &mut Screen, what: &str) -> Vec<f32> {
        (0..20)
            .map(|_| {
                s.frame();
                top(s, what)
            })
            .collect()
    }

    /// It cost a quarter of each picture, the more the longer the talk, and mostly nothing had changed its side.
    #[test]
    fn nothing_is_searched_for_while_a_talk_scrolls() {
        let mut s = Screen::new();
        s.say(&format!("say {}", (0..200).map(|n| format!("Line {n}.\\n\\n")).collect::<String>()));
        s.until("a long answer", |s| s.window.nova.desk.running().is_empty() && s.says(".answer").contains("Line 199"));
        s.run(600.0);
        super::SEARCHED.set(0);
        for _ in 0..10 {
            s.wheel(".talk-scroll", -100.0);
        }
        assert_eq!(super::SEARCHED.get(), 0, "in 30 pictures");
        s.key(Key::Char('b'), stencil_ui::Modifiers { primary: true, ..Default::default() });
        assert!(super::SEARCHED.get() > 0, "the list went, and it looks whether something is in the hand");
    }

    #[test]
    fn what_is_below_glides_when_something_opens_and_when_it_goes() {
        let (mut s, _) = three();
        let from = top(&mut s, "#two");
        for (to, end) in [(140, from + 100.0), (40, from)] {
            let was = top(&mut s, "#two");
            s.press("#does");
            high(&mut s, "#one", to);
            let way = way(&mut s, "#two");
            assert!((way[0] - was).abs() < 60.0, "it jumps: {was} {way:?}");
            assert_eq!(*way.last().unwrap(), end);
            let between = way.iter().filter(|it| (**it - was).abs() > 1.0 && (**it - end).abs() > 1.0).count();
            // As long as whatever unrolls, 160 ms, since 28 December: it was 90 to come and 60 to go.
            assert!((5..=12).contains(&between), "{way:?}");
            assert!(way.windows(2).all(|it| (it[1] - it[0]) * (end - was) >= 0.0), "a step back: {way:?}");
        }
    }

    #[test]
    fn what_opens_can_be_pressed_in_its_first_picture() {
        let (mut s, _) = three();
        s.press("#does");
        let one = s.one("#one");
        let ui = &mut s.window.ui;
        ui.set_style(one, "height: 200px");
        ui!(retain ui, one => <div id="new" style="margin-top: 150px; height: 40px"></div>);
        s.frame();
        let new = s.one("#new");
        let (x, y) = s.middle(new);
        s.does(stencil_ui::InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
        assert!(s.window.ui.matches(new, ":hover"), "{y}");
    }

    #[test]
    fn what_comes_later_is_there_at_once() {
        let (mut s, _) = three();
        let from = top(&mut s, "#two");
        s.press("#does");
        s.run(80.0);
        high(&mut s, "#one", 140);
        assert_eq!(way(&mut s, "#two")[0], from + 100.0);
    }

    #[test]
    fn turned_round_half_way_it_goes_on_from_there() {
        let (mut s, _) = three();
        s.press("#does");
        high(&mut s, "#one", 240);
        s.frame();
        s.frame();
        let was = top(&mut s, "#two");
        s.press("#does");
        let was = was.max(top(&mut s, "#two"));
        high(&mut s, "#one", 40);
        s.frame();
        let now = top(&mut s, "#two");
        // Since it takes 160 ms it is still far from its end here, and goes on for the picture in which it was pressed.
        assert!(now > 100.0 && (now - was).abs() < 20.0, "{was} {now}");
        s.frame();
        assert!(top(&mut s, "#two") < now, "it turned round");
    }

    #[test]
    fn a_sheet_gets_as_high_as_what_is_in_it_without_a_jump() {
        let mut s = Screen::new();
        let ui = &mut s.window.ui;
        let body = ui.body();
        ui!(retain ui, body => <div class="tried" style="position: fixed; left: 500px; top: 0; z-index: 99; width: 300px; background: var(--page)">
            <button class="act" id="does">"Open"</button>
            <div class="sheet" id="that" style="top: 60px; left: 0; width: 200px"><div id="in" style="height: 300px"></div></div>
        </div>);
        s.run(600.0);
        s.press("#does");
        high(&mut s, "#in", 100);
        let node = s.one("#that");
        let way: Vec<_> = (0..20)
            .map(|_| {
                s.frame();
                s.rect(node)[3]
            })
            .collect();
        assert!(way[0] > 200.0 && *way.last().unwrap() == 100.0, "{way:?}");
        assert!(way.windows(2).all(|it| it[1] <= it[0]), "{way:?}");
    }

    #[test]
    fn a_key_less_motion_and_another_page_are_there_at_once() {
        let (mut s, holds) = three();
        let from = top(&mut s, "#two");
        s.key(Key::Down, Modifiers::default());
        high(&mut s, "#one", 140);
        assert_eq!(way(&mut s, "#two")[0], from + 100.0);
        s.window.ui.reduced_motion = true;
        s.press("#does");
        high(&mut s, "#one", 40);
        assert_eq!(way(&mut s, "#two")[0], from);
        s.window.ui.reduced_motion = false;
        s.press("#does");
        let ui = &mut s.window.ui;
        ui!(retain ui, holds => <div id="other" style="height: 300px"></div>);
        let one = s.one("#one");
        s.window.ui.remove(one);
        assert_eq!(way(&mut s, "#two")[0], from - 40.0);
    }
}
