//! Where what an agent draws comes to lie, so that nothing covers anything. Each of these is one rule, in the order they run:
//! 1. Until the last step all lies where the steps say, and what has no place where there is room for all of its words. What
//!    lies on a frame or in a box of this ask then belongs to it, and what was on a frame and gets larger stays on that.
//! 2. Then each finds its place, from the inside out, and of two the later one goes: to the nearest room. New things near each
//!    other, or held by an arrow, go as they were laid out. What no step names never moves, what lay over another may again,
//!    and a frame that was there gets larger only where nothing stands beside it.
//! 3. Then the arrows: those that came, and those that lead to what was put somewhere or is larger or smaller now. Until then
//!    they are in nobody's way. One of an agent goes level or upright where its boxes have room for that, else out of the
//!    middle of the one, across between the rows, and into the middle of the other, but not along another arrow. Without
//!    room for that it goes from middle to middle, and where something lies there it goes round that, and along no other where it can. One of the
//!    person keeps its aim, and goes round what lies on it then. One that goes along with its frame goes through what it went
//!    through. The spots and the corners that Nova found it finds anew once the ends lie otherwise to each other, also under
//!    the hand of the person. A spot that they chose is theirs, and so is a part that they moved.
//! 4. What is cleared takes along the arrows that led to it, and a frame that is cleared stays. If something of the person's
//!    would go, nothing is done before they took it (`agent`, `replaced`).
//! 5. All that one ask cleared comes back with one press by these rules, on the frame that it was on, and what took its place
//!    goes (`replaced`).

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Command, Editor, Measure, ScriptError, StyleEdit};
use stencil_canvas::geom::flatten::{Polyline, flatten, polygon_contains};
use stencil_canvas::geom::{self, DRect};
use stencil_canvas::model::{Arrow, Bind, Change, Form, Id, Kind, Line, Look, Op, Route, Shape, Snapshot, VAlign};
use stencil_math::{DAffine2, DVec2};

use super::around;
use super::frames::{self, AIR, ends, root};
use super::order::{self, Along, Row};
use super::room::{self, Ends, GAP, ROUND, There, cover, crosses, nearest};

/// So wide the first row is of what comes without a place.
const ROW: f64 = 1_100.0;
/// What came nearer to each other than this is one.
const NEAR: f64 = 200.0;
/// So far from all that was there something new stands, with a name over it.
const FAR: f64 = 150.0;
/// So far an arrow that Nova aims stays from a box that it does not lead to.
const PAST: f64 = 8.0;
/// So many lines its agent reads of one kind.
const TOLD: usize = 8;
/// No frame that fits what is on it is smaller.
const LEAST: DVec2 = DVec2::new(240.0, 160.0);
/// So far from the last corner of an arrow its bend is where Nova led it.
const LED: f64 = 1_000.0;
/// Where Nova aims an arrow is a whole number of these parts of a box, to both sides. It is a prime number, so the middle is none
/// of them, and a hand finds none.
const PARTS: f64 = 1_000_003.0;
/// Where on an arrow its words may be, the best first.
const ALONG: [f64; 7] = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8];

pub fn bad(why: ScriptError) -> String {
    why.to_string()
}

fn is_line(doc: &Doc, id: Id) -> bool {
    matches!(doc.shape(id).map(|it| &it.kind), Some(Kind::Arrow(_) | Kind::Line(_)))
}

/// The numbers of shapes are luck. In this order the same steps make the same drawing.
fn as_drawn(doc: &Doc, mut its: Vec<Id>) -> Vec<Id> {
    its.sort_by_cached_key(|it| (doc.shape(*it).map(|it| it.index.clone()), *it));
    its
}

/// What is painted of it: itself, or all that is in a group.
pub fn leaves(doc: &Doc, id: Id) -> Vec<Id> {
    match doc.children(Some(id)) {
        [] => vec![id],
        its => its.iter().flat_map(|it| leaves(doc, *it)).collect(),
    }
}

/// Its own box, without the air that the kit paints in. A frame has its name over it.
pub fn lies(doc: &Doc, id: Id) -> DRect {
    let its = leaves(doc, id);
    let its = its.iter().filter_map(|it| Some(geom::frame(doc.shape(*it)?).transform(&doc.transform(*it))));
    around(&its.collect::<Vec<_>>()).unwrap_or_default()
}

/// The arrows that lead to these, and are none of them.
pub fn lead_to(doc: &Doc, ids: &[Id]) -> Vec<Id> {
    let own: HashSet<_> = ids.iter().flat_map(|it| leaves(doc, *it)).collect();
    let mut its: Vec<_> = own.iter().flat_map(|it| doc.bound_to(*it)).filter(|it| !own.contains(it)).copied().collect();
    its.sort_unstable();
    its.dedup();
    its
}

/// What gets larger when this holds something, and where it lies: the line of a frame, or a box.
fn holds(doc: &Doc, id: Id) -> Option<(Id, DRect)> {
    let is_box = || matches!(doc.shape(id).map(|it| &it.kind), Some(Kind::Geo(it)) if it.form == Form::Rect);
    frames::of(doc, id).map(|it| (it.edge, it.lies)).or_else(|| is_box().then(|| (id, lies(doc, id))))
}

/// Nova found its corners, unless this is nothing. The kit has no use for a bend where there are some, and stretches it with
/// them. So it says, level and upright, whether the ends lie to each other as they did.
fn as_led(it: &Arrow) -> Option<[bool; 2]> {
    let (last, bend) = it.waypoints.last().zip(it.bend).filter(|_| it.route == Route::Elbow)?;
    Some((bend - *last).to_array().map(|by| (by - LED).abs() < 0.5))
}

pub fn is_led(it: &Arrow) -> bool {
    as_led(it).is_some()
}

/// Nova found this spot. Nobody has moved it since, not even level or upright.
pub fn is_aimed(it: &Bind) -> bool {
    let is_part = |it: f64| it > 0.0 && it < 1.0 && (it * PARTS - (it * PARTS).round()).abs() < 1e-6;
    is_part(it.anchor.x) && is_part(it.anchor.y)
}

/// Nobody chose a spot for one of its ends, bent it or gave it corners.
fn is_plain(it: &Arrow) -> bool {
    let middle = |it: &Bind| it.anchor == DVec2::splat(0.5) && !it.precise;
    let straight = it.route == Route::Straight && it.waypoints.is_empty() || is_led(it);
    straight && [it.start.bind, it.end.bind].iter().all(|it| it.as_ref().is_some_and(|it| middle(it) || is_aimed(it)))
}

/// Nova aims it, whoever has it now. Its spots are good only for where its boxes lay.
fn is_put(it: &Arrow) -> bool {
    is_plain(it) && [it.start.bind, it.end.bind].iter().flatten().any(is_aimed)
}

/// So much larger that the other can be in it, and does not cover it.
fn is_larger(it: &DRect, than: &DRect) -> bool {
    it.w * it.h > 1.1 * than.w * than.h
}

/// Where the words in a box are, or would be. How wide they are only the window knows, so all of that line is theirs.
fn words(doc: &Doc, id: Id, at: Option<VAlign>) -> Option<DRect> {
    let it = doc.shape(id)?;
    let style = match &it.kind {
        Kind::Geo(it) => &it.label.style,
        Kind::Polygon(it) => &it.label.style,
        _ => return None,
    };
    let (words, room) = (it.kind.text().filter(|it| !it.trim().is_empty())?, geom::text_box(it)?);
    let size = f64::from(style.size);
    let rows = words.lines().map(|it| (it.chars().count() as f64 * size * 0.6 / room.w.max(size)).ceil().max(1.0));
    let high = (rows.sum::<f64>() * size * 1.4).min(room.h);
    let over = match at.unwrap_or(style.valign) {
        VAlign::Top => 0.0,
        VAlign::Middle => (room.h - high) / 2.0,
        VAlign::Bottom => room.h - high,
    };
    Some(DRect { y: room.y + over, h: high, ..room }.transform(&doc.transform(id)))
}

/// What one sees of a shape: its lines and its words.
struct Seen {
    lies: DRect,
    lines: Vec<Polyline>,
    solid: Option<DRect>,
    /// Others can be in it.
    holds: bool,
}

impl Seen {
    fn new(doc: &Doc, id: Id) -> Self {
        let mut is = Self { lies: lies(doc, id), lines: vec![], solid: None, holds: false };
        let Some(it) = doc.shape(id) else { return is };
        match &it.kind {
            Kind::Text(_) => is.solid = Some(is.lies),
            kind => {
                let at = doc.transform(id);
                let parts = geom::outline(it, Look::Clean).parts;
                is.lines = parts.iter().flat_map(|it| flatten(&it.path, 1.0)).collect();
                if let Kind::Image(_) = kind {
                    is.lines.push(Polyline { points: geom::frame(it).corners().to_vec(), closed: true });
                }
                is.lines.iter_mut().flat_map(|it| &mut it.points).for_each(|it| *it = at.transform_point2(*it));
                is.solid = match kind {
                    Kind::Arrow(it) => geom::label_box(it).map(|it| it.transform(&at)),
                    _ => words(doc, id, None),
                };
                is.holds = geom::can_bind(it);
            }
        }
        is
    }

    fn has(&self, at: DVec2) -> bool {
        self.lines.iter().any(|it| it.closed && polygon_contains(&it.points, at))
    }

    /// This stands in it.
    fn bears(&self, it: &DRect) -> bool {
        is_larger(&self.lies, it) && self.has(it.center())
    }
}

/// Something that is in the way, and what of it.
struct Met {
    leaf: Id,
    root: Id,
    lies: DRect,
    /// It is only a line. One may cross it, and not lie on it.
    line: bool,
}

/// A drawing as one sees it, as long as nothing on it changes.
struct Sees<'a> {
    doc: &'a Doc,
    known: RefCell<HashMap<Id, Rc<Seen>>>,
}

impl<'a> Sees<'a> {
    fn new(doc: &'a Doc) -> Self {
        Self { doc, known: RefCell::default() }
    }

    fn of(&self, id: Id) -> Rc<Seen> {
        self.known.borrow_mut().entry(id).or_insert_with(|| Rc::new(Seen::new(self.doc, id))).clone()
    }

    /// What is in the way in this area, of all that counts. A box is in the way as a whole, but where one is in it only its line
    /// and its words are: `ground`. The kit finds it by its place, so nothing else of a large drawing is gone through.
    fn there(&self, area: &DRect, ground: &dyn Fn(Id, &Seen) -> bool, counts: &dyn Fn(Id) -> bool) -> Vec<Met> {
        let (mut near, mut all) = (vec![], vec![]);
        self.doc.query(*area, &mut near);
        // The kit gives them in no order.
        near.sort_unstable();
        for leaf in near {
            let root = root(self.doc, leaf);
            if !counts(root) {
                continue;
            }
            let it = self.of(leaf);
            let lines = it.lines.iter().flat_map(Polyline::edges).filter_map(|(a, b)| room::part(a, b, area));
            let lines: Vec<_> = lines.map(|(a, b)| DRect::from_corners(a, b).outset(1.0)).collect();
            if it.holds && !ground(leaf, &it) {
                if !lines.is_empty() || it.has(area.center()) {
                    all.push(Met { leaf, root, lies: it.lies, line: false });
                }
                continue;
            }
            all.extend(lines.into_iter().map(|lies| Met { leaf, root, lies, line: true }));
            let solid = it.solid.filter(|it| cover(it, area));
            all.extend(solid.map(|lies| Met { leaf, root, lies, line: false }));
        }
        all
    }

    /// What an arrow or a line goes through, and what its words lie on, also where that is only a line.
    fn through(&self, id: Id) -> Vec<Id> {
        let is = self.of(id);
        let met = |area: &DRect| self.there(area, &|_, _| false, &|it| it != id);
        let line = is.lines.iter().flat_map(Polyline::edges).flat_map(|(a, b)| {
            let its = met(&DRect::from_corners(a, b).outset(2.0)).into_iter();
            its.filter(move |it| !it.line && crosses(a, b, &it.lies))
        });
        line.chain(is.solid.iter().flat_map(met)).map(|it| it.root).collect()
    }

    /// It is the line of a frame. One goes over that to what is on it.
    fn is_edge(&self, leaf: Id) -> bool {
        frames::of(self.doc, root(self.doc, leaf)).is_some_and(|frame| frame.edge == leaf)
    }
}

/// What a shape is called where its agent is told of it.
fn named(doc: &Doc, id: Id) -> String {
    let words = super::agent::called(doc, id).map_or_else(String::new, |(kind, words)| {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() { kind } else { format!("{:?}", nova_model::clip(&words, 40)) }
    });
    format!("{words} ({})", id.to_string().chars().take(4).collect::<String>())
}

fn told(mut lines: Vec<String>) -> String {
    let more = lines.len().saturating_sub(TOLD);
    lines.truncate(TOLD);
    lines.extend((more > 0).then(|| format!("{more} more for the same reason.")));
    lines.iter().map(|it| format!("\n{it}")).collect()
}

/// Where something new has room: to the side of a high drawing, and under a wide one.
pub fn beside(doc: &Doc) -> DVec2 {
    doc.content().map_or(DVec2::ZERO, |it| {
        if is_wide(&it) { DVec2::new(it.x, it.bottom() + FAR) } else { DVec2::new(it.right() + FAR, it.y) }
    })
}

fn is_wide(it: &DRect) -> bool {
    it.w > it.h * 1.6
}

/// Where the next frame stands: after the last one, so that one reads them as they came. With a wide drawing a new row begins.
pub fn after(doc: &Doc, size: DVec2) -> DVec2 {
    let next = frames::in_order(doc).pop().zip(doc.content()).and_then(|(last, all)| {
        let is = DRect::new(last.lies.right() + FAR, last.lies.y, size.x, size.y);
        let free = doc.children(None).iter().all(|it| !cover(&is.outset(GAP), &lies(doc, *it)));
        (free && (!is_wide(&all) || is.right() <= all.right())).then(|| is.origin())
    });
    next.unwrap_or_else(|| beside(doc))
}

/// How far something has to go, over what it would lie, and how large the frame or the box becomes that holds it.
#[derive(Default)]
struct Goes {
    by: DVec2,
    over: Option<String>,
    grows: Option<(Id, DRect)>,
    /// It is a box that was drawn around what is there.
    around: bool,
}

/// How something lay before this ask changed it.
struct Had {
    lies: DRect,
    /// What it lay on or over, or what lay over it. So they may lie again.
    over: HashSet<Id>,
    /// The frame that it was on.
    on: Option<Id>,
}

/// What the steps of one ask put somewhere.
#[derive(Default)]
pub struct Placed {
    /// Each that a step put somewhere, in that order, until it has its place. Before them the frames that were cleared.
    put: Row,
    /// What goes where another goes: what is on a frame or in a box, the rest of a set, an arrow with a loose end.
    along: Along,
    /// What came on a frame that was there, or gets larger on it. True: there and nowhere else.
    homes: HashMap<Id, (Id, bool)>,
    /// These are where they were, and may be larger. A new frame around what was there is one of them.
    larger: Vec<Id>,
    /// Its arrows and lines.
    lines: Row,
    /// What was there and is different now.
    had: HashMap<Id, Had>,
    /// Frames that were cleared and stand there.
    stood: HashSet<Id>,
    /// All that was put somewhere, or is larger or smaller. The arrows that lead to it are led anew.
    moved: HashSet<Id>,
    /// Nobody said where these are, so nobody hears where they went.
    free: HashSet<Id>,
    /// Frames that become as large as what is on them.
    fits: Vec<Id>,
    /// The person points at these frames, so what comes on them stays there.
    only: Vec<Id>,
    /// Where the next one without a place would stand, and where its row began.
    next: Option<(DVec2, DVec2)>,
    /// These went, because they would have covered that.
    told: Vec<(Vec<Id>, Option<String>)>,
    /// All of it comes back.
    back: bool,
}

impl Placed {
    pub fn new(only: &[Id]) -> Self {
        Self { only: only.to_vec(), ..Self::default() }
    }

    /// How these lie. `stood`: frames among them that were cleared and stand there.
    pub fn of(doc: &Doc, ids: &[Id], stood: &[Id]) -> Self {
        let mut is = Self { stood: stood.iter().copied().collect(), ..Self::default() };
        ids.iter().for_each(|it| is.changes(doc, *it));
        is
    }

    /// All of `before` is on `now` again, and as it lay it may lie. `stood`: those frames were there all the while. `over`:
    /// what of it lay on or over what else is there.
    pub fn again(before: &Doc, now: &Doc, stood: &[Id], over: &[(Id, Id)]) -> Self {
        let all = before.children(None);
        let mut is = Self { back: true, ..Self::of(before, all, stood) };
        for (id, it) in over {
            is.had.entry(*id).and_modify(|had| _ = had.over.insert(*it));
        }
        is.lines = all.iter().copied().filter(|it| is_line(before, *it)).collect();
        let by_itself = |it: &Id| !is.along.has(it) && ends(before, *it) == [None; 2];
        is.put = all.iter().copied().filter(by_itself).collect();
        // Not on a frame that somebody made there since.
        let on = |it: Id| Some((it, (is.holder(now, it, false).filter(|on| over.contains(&(it, *on)))?, false)));
        is.homes = is.put.iter().filter_map(on).collect();
        is.free = is.put.iter().collect();
        is.moved = all.iter().copied().collect();
        // Its frame may be somewhere else by now, and there it lies as it lay.
        for id in is.put.iter().collect::<Vec<_>>() {
            let lies = is.lies(now, id);
            is.had.entry(id).and_modify(|it| it.lies = lies);
        }
        is
    }

    /// What comes back comes by no step of the kit, and that looks after the ends of an arrow only when a step touches what it
    /// holds on to. What is locked it does not touch.
    pub fn touches(&self, all: &mut Batch) {
        let doc = all.editor().doc();
        let held = |it: &Id| match ends(doc, *it) {
            [None, None] => vec![*it],
            its => its.into_iter().flatten().collect(),
        };
        let its: HashSet<_> = self.moved.iter().flat_map(held).collect();
        its.into_iter().for_each(|it| _ = all.translate(&[it], DVec2::ZERO));
    }

    /// It, and what goes where it goes.
    fn with(&self, id: Id) -> Vec<Id> {
        self.along.with(id)
    }

    /// It, what it goes along with, and what that goes along with.
    fn over(&self, id: Id) -> impl Iterator<Item = Id> {
        self.along.over(id)
    }

    fn top(&self, id: Id) -> Id {
        self.over(id).last().unwrap_or(id)
    }

    /// A step put this somewhere, and it went along.
    fn by(&self, id: Id) -> Option<Id> {
        self.over(id).find(|it| self.put.has(it))
    }

    /// On what it came.
    fn home(&self, id: Id) -> Option<Id> {
        self.along.get(&id).or_else(|| Some(self.homes.get(&id)?.0))
    }

    /// This ask put it somewhere, alone or with what it is on, and it has no place yet.
    pub fn is_open(&self, id: Id) -> bool {
        self.put.has(&self.top(id))
    }

    /// It came on one of these frames, also where that has to get larger for it.
    pub fn is_on(&self, id: Id, frames: &[Id]) -> bool {
        let top = self.top(id);
        frames.contains(&top) || self.homes.get(&top).is_some_and(|it| frames.contains(&it.0))
    }

    pub fn lies(&self, doc: &Doc, id: Id) -> DRect {
        let its = self.with(id).into_iter().filter(|it| *it == id || !is_line(doc, *it));
        around(&its.map(|it| lies(doc, it)).collect::<Vec<_>>()).unwrap_or_default()
    }

    /// What is on this frame, with what came there in this ask. On one that came itself only that is: where it lies now others
    /// may be under it.
    pub fn on(&self, doc: &Doc, frame: Id) -> Vec<Id> {
        if self.is_open(frame) {
            return self.with(frame).into_iter().filter(|it| *it != frame).collect();
        }
        let mut all: Vec<_> = frames::on(doc, frame).into_iter().filter(|it| !self.is_open(*it)).collect();
        let on = |it: &Id| self.homes.get(it).is_some_and(|it| it.0 == frame || all.contains(&it.0));
        let new = self.put.iter().chain(self.larger.iter().copied()).filter(on).flat_map(|it| self.with(it));
        let new: Vec<_> = new.filter(|it| !all.contains(it)).collect();
        all.extend(new);
        all
    }

    /// The boxes on a frame, for what comes there without a place.
    pub fn boxes(&self, doc: &Doc, frame: Id) -> Vec<DRect> {
        self.on(doc, frame).into_iter().filter(|it| !is_line(doc, *it)).map(|it| lies(doc, it)).collect()
    }

    /// The smallest frame that has it. `open`: one of this ask, or a box of it that has all of it.
    fn holder(&self, doc: &Doc, id: Id, open: bool) -> Option<Id> {
        let (its, own) = (self.with(id), frames::of(doc, id).map(|it| it.lies));
        let is = own.unwrap_or_else(|| self.lies(doc, id));
        let mut near = vec![];
        doc.query(DRect::from_center_size(is.center(), DVec2::ONE.into()), &mut near);
        let all = near.into_iter().map(|it| root(doc, it)).filter(|it| !its.contains(it) && self.is_open(*it) == open);
        let has = all.filter_map(|it| {
            let frame = frames::of(doc, it).is_some();
            let (_, lies) = holds(doc, it).filter(|_| frame || open)?;
            let has = if frame && own.is_none() { lies.contains(is.center()) } else { lies.contains_rect(&is) };
            (has && is_larger(&lies, &is)).then_some((lies.w * lies.h, it))
        });
        has.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map(|it| it.1)
    }

    /// What steps put there, each with what is on it.
    pub fn under(&self, doc: &Doc, area: &DRect) -> Vec<Id> {
        let has = |it: &Id| {
            let is = self.lies(doc, *it);
            let all = frames::of(doc, *it).is_some();
            let has = if all { area.contains_rect(&is) } else { area.contains(is.center()) };
            has && is_larger(area, &is) && !self.stood.contains(it) && root(doc, *it) == *it
        };
        // For each box of a large drawing this is asked, so only what lies there is looked at.
        let mut near = vec![];
        doc.query(*area, &mut near);
        order::looks_at(near.len());
        let near: HashSet<_> = near.into_iter().flat_map(|it| self.over(root(doc, it))).collect();
        let mut its: Vec<_> = near.into_iter().filter(|it| self.put.has(it) && has(it)).collect();
        its.sort_by_key(|it| self.put.at(it));
        self.outer(&its)
    }

    /// These without what is on another of them.
    fn outer(&self, its: &[Id]) -> Vec<Id> {
        its.iter().copied().filter(|it| !self.over(*it).skip(1).any(|on| its.contains(&on))).collect()
    }

    /// Beside the last one that came without a place. The first stands beside all that is there.
    pub fn somewhere(&mut self, doc: &Doc, size: DVec2) -> DVec2 {
        let (mut at, mut row) = self.next.unwrap_or_else(|| (beside(doc), beside(doc)));
        if at.x > row.x && at.x + size.x > row.x + ROW {
            let feet = self.put.iter().filter(|it| self.free.contains(it)).map(|it| lies(doc, it).bottom());
            row.y = feet.fold(row.y, f64::max) + GAP;
            at = row;
        }
        self.next = Some((DVec2::new(at.x + size.x + GAP, at.y), row));
        at
    }

    /// Nobody said where it is.
    pub fn frees(&mut self, id: Id) {
        self.free.insert(id);
    }

    /// It has no place, and now one knows how large it is with its words: on a frame it goes where there is room for that, and
    /// on the page the next one stands beside it.
    pub fn sits(&mut self, all: &mut Batch, id: Id, into: Option<Id>) -> Result<(), String> {
        let doc = all.editor().doc();
        let is = lies(doc, id);
        let Some(frame) = into.and_then(|it| frames::of(doc, it)) else {
            if let Some((next, _)) = &mut self.next {
                next.x = is.right() + GAP;
            }
            return Ok(());
        };
        let others = self.on(doc, frame.id).into_iter().filter(|it| *it != id && !is_line(doc, *it));
        let others: Vec<_> = others.map(|it| lies(doc, it)).collect();
        let by = frames::room(&frame, &others, is.max() - is.origin()) - is.origin();
        if by == DVec2::ZERO || is_line(doc, id) { Ok(()) } else { all.translate(&[id], by).map_err(bad) }
    }

    /// It is about to be another, or somewhere else.
    pub fn changes(&mut self, doc: &Doc, id: Id) {
        // What came in this ask had no place before.
        if self.lines.has(&id) || self.by(id).is_some_and(|it| it == id || !self.had.contains_key(&it)) {
            return;
        }
        let over: Vec<_> = self.over(id).collect();
        let on = if frames::of(doc, id).is_some() { frames::on(doc, id) } else { vec![] };
        for it in &on {
            // What is on a frame that lies on this one goes with that. Two of the same size have each other.
            let deeper = self.along.get(it).is_some_and(|on| !over.contains(&on));
            if !deeper && !over.contains(it) && !self.put.has(it) {
                self.along.goes(*it, id);
            }
        }
        let sees = Sees::new(doc);
        let arrows = on.into_iter().filter(|it| is_line(doc, *it) && !self.lines.has(it));
        for it in arrows.chain([id]).collect::<Vec<_>>() {
            if !self.had.contains_key(&it) {
                let had = self.lay(&sees, it);
                self.had.insert(it, had);
            }
        }
    }

    /// How it lay when this ask had not touched it yet.
    fn lay(&self, sees: &Sees, id: Id) -> Had {
        let (doc, line) = (sees.doc, is_line(sees.doc, id));
        let (is, over): (_, Vec<_>) = (self.lies(doc, id), self.over(id).collect());
        // Another step may have put it there, or made it so large. What was in it before that lay in it.
        let was = |it: &Id| {
            let lay = |had: &Had| had.over.contains(&id) || !line && !is_line(doc, *it) && cover(&had.lies, &is);
            over.contains(it) || self.had.get(it).map_or_else(|| self.by(*it) == self.by(id), lay)
        };
        if line {
            return Had { lies: is, over: sees.through(id).into_iter().filter(was).collect(), on: None };
        }
        let its = self.with(id);
        let there = sees.there(&is, &|_, it| it.bears(&is), &|it| !its.contains(&it));
        let on = [true, false].into_iter().filter_map(|open| self.holder(doc, id, open)).filter(was);
        let on: Vec<_> = on.collect();
        let over = there.iter().map(|it| it.root).filter(was).chain(on.iter().copied()).collect();
        Had { lies: is, over, on: on.first().copied() }
    }

    /// Its step says that it lies there, on this frame or without a word of one.
    pub fn stands(&mut self, all: &mut Batch, id: Id, into: Option<Id>) -> Result<(), String> {
        let doc = all.editor().doc();
        if is_line(doc, id) {
            self.line(doc, id);
            return Ok(());
        }
        let area = holds(doc, id).map(|it| it.1).filter(|_| frames::of(doc, id).is_none());
        if area.is_some() && self.put.has(&id) {
            // What was in this box stays where it is.
            let its = self.along.its(&id).filter(|it| !is_line(doc, *it)).collect();
            self.loosens(doc, its);
        }
        self.comes(doc, id, into.map(|it| (it, true)));
        if let Some(area) = area {
            let own = |it: &Id| self.home(*it) == self.home(id) && area.contains_rect(&self.lies(doc, *it));
            let its: Vec<_> = self.under(doc, &area).into_iter().filter(own).collect();
            let mut front: Vec<_> = its.iter().flat_map(|it| self.with(*it)).collect();
            front.extend(lead_to(doc, &front).into_iter().filter(|it| doc.shape(*it).is_some_and(|it| !it.locked)));
            self.takes(&its, id);
            if !front.is_empty() {
                // It came after what is in it, and that is seen over it.
                all.run(&front, Command::BringToFront).map_err(bad)?;
            }
        }
        for it in [Some(id), self.along.get(&id)].into_iter().flatten() {
            self.lifts(all, it)?;
        }
        Ok(())
    }

    /// It is where it was, and may be larger. On what it was it stays, however large it is.
    pub fn stays(&mut self, doc: &Doc, id: Id) {
        let on = self.had.get(&id).and_then(|it| it.on);
        if is_line(doc, id) {
            self.line(doc, id);
        } else if !self.is_open(id) {
            if !self.larger.contains(&id) {
                self.larger.push(id);
                self.homes.extend(on.map(|it| (id, (it, true))));
            }
        } else if !self.put.has(&id) {
            self.comes(doc, id, on.map(|it| (it, false)));
        }
    }

    /// It came on this, or on whatever has it there. True: there and nowhere else.
    fn comes(&mut self, doc: &Doc, id: Id, into: Option<(Id, bool)>) {
        self.along.leaves(&id);
        self.homes.remove(&id);
        self.put.comes(id);
        // What came on a frame before that goes somewhere belongs to it now.
        let its = self.homes.iter().filter(|it| self.is_open(it.1.0)).map(|it| *it.0).collect();
        let its: Vec<_> = as_drawn(doc, its).into_iter().map(|it| (it, self.homes[&it])).collect();
        its.into_iter().for_each(|(it, on)| self.comes(doc, it, Some(on)));
        self.moved.extend(self.with(id));
        let holder = |open: bool| Some((self.holder(doc, id, open)?, false));
        let Some((on, must)) = into.or_else(|| holder(true)).or_else(|| holder(false)) else { return };
        // Two cannot be on each other.
        let on_this = self.over(on).find(|it| self.along.get(it) == Some(id));
        if let Some(it) = on_this {
            self.along.leaves(&it);
            self.put.comes(it);
        }
        if self.is_open(on) {
            self.along.goes(id, on);
            // That may get larger for it.
            if !self.put.has(&on) {
                self.comes(doc, on, None);
            }
        } else {
            self.homes.insert(id, (on, must || self.only.contains(&on)));
        }
    }

    /// These go with it from now on.
    fn takes(&mut self, its: &[Id], on: Id) {
        for it in its {
            self.homes.remove(it);
            self.along.goes(*it, on);
        }
    }

    /// These go no longer with what they went with.
    fn loosens(&mut self, doc: &Doc, its: Vec<Id>) {
        its.iter().for_each(|it| self.along.leaves(it));
        as_drawn(doc, its).into_iter().for_each(|it| self.comes(doc, it, None));
    }

    /// An arrow or a line of this ask. With a loose end it goes where the other one goes.
    fn line(&mut self, doc: &Doc, id: Id) {
        self.lines.comes(id);
        match ends(doc, id) {
            [Some(_), Some(_)] => {}
            [Some(it), None] | [None, Some(it)] => {
                if self.is_open(it) {
                    self.along.goes(id, it);
                }
            }
            [None, None] if self.had.contains_key(&id) || self.is_open(id) => {}
            [None, None] => match self.holder(doc, id, true) {
                Some(on) => self.along.goes(id, on),
                None => self.put.comes(id),
            },
        }
    }

    /// A set lies as somebody made it, and is one.
    pub fn brings(&mut self, all: &mut Batch, set: &[Id], into: Option<Id>, free: bool) -> Result<(), String> {
        let doc = all.editor().doc();
        let Some(first) = set.iter().copied().find(|it| !is_line(doc, *it)).or(set.first().copied()) else {
            return Ok(());
        };
        set.iter().filter(|it| **it != first).for_each(|it| self.along.goes(*it, first));
        self.free.extend(free.then_some(first));
        self.stands(all, first, into)
    }

    /// A new frame, and what it stands around. If some of that was there, it stays where it is, and so does all of it.
    pub fn frames(&mut self, all: &mut Batch, id: Id, its: &[Id]) -> Result<(), String> {
        let doc = all.editor().doc();
        // With a frame comes what is on it.
        its.iter().for_each(|it| self.changes(doc, *it));
        let its = self.outer(its);
        if its.iter().any(|it| !self.is_open(*it)) {
            self.takes(&its, id);
            self.moved.insert(id);
            self.larger.push(id);
            return Ok(());
        }
        // It comes on what those came on.
        let on = its.first().and_then(|it| self.home(*it));
        let on = on.filter(|on| its.iter().all(|it| self.home(*it) == Some(*on)));
        let must = its.iter().any(|it| self.homes.get(it).is_some_and(|it| it.1));
        self.takes(&its, id);
        self.comes(doc, id, on.map(|it| (it, must)));
        self.along.get(&id).map_or(Ok(()), |it| self.lifts(all, it))
    }

    /// Somebody said how large it is.
    pub fn sized(&mut self, id: Id) {
        self.fits.retain(|it| *it != id);
    }

    /// So large a frame has to be for what is on it.
    pub fn least(&self, doc: &Doc, id: Id) -> DVec2 {
        let its = around(&self.boxes(doc, id)).zip(frames::of(doc, id));
        its.map_or(DVec2::ZERO, |(its, is)| its.max() + DVec2::splat(AIR) - is.lies.origin())
    }

    /// Some of what was there is gone.
    pub fn went(&mut self, doc: &Doc) {
        let there = |it: &Id| doc.shape(*it).is_some();
        let loose = self.along.iter().filter(|it| there(&it.0) && !there(&it.1)).map(|it| it.0).collect();
        [&mut self.put, &mut self.lines].into_iter().for_each(|all| all.keeps(there));
        [&mut self.larger, &mut self.fits].into_iter().for_each(|all| all.retain(there));
        let gone: Vec<_> = self.along.iter().filter(|it| !there(&it.0) || !there(&it.1)).collect();
        gone.iter().for_each(|it| self.along.leaves(&it.0));
        self.homes.retain(|it, on| there(it) && there(&on.0));
        self.loosens(doc, loose);
    }

    /// This frame was cleared. What comes on it is new, so it gets as large as that needs, and goes where there is room for it.
    pub fn cleared(&mut self, doc: &Doc, id: Id, fits: bool) {
        if !self.is_open(id) {
            // It was there, so what comes in this ask goes round it.
            self.along.leaves(&id);
            self.put.leads(id);
            self.stood.insert(id);
            let on = self.holder(doc, id, false);
            self.homes.extend(on.map(|it| (id, (it, false))));
        } else if !self.put.has(&id) {
            self.comes(doc, id, None);
        }
        self.moved.insert(id);
        self.fits.extend(fits.then_some(id));
    }

    /// What was cleared, and on or over what that is there still it lay.
    pub fn lay_over(&self, doc: &Doc) -> Vec<(Id, Id)> {
        let there = |it: &Id| doc.shape(*it).is_some();
        let gone = self.had.iter().filter(|it| !there(it.0) || self.stood.contains(it.0));
        let over = gone.flat_map(|(id, had)| had.over.iter().map(|it| (*id, *it)));
        let mut all: Vec<_> = over.filter(|it| there(&it.1)).collect();
        all.sort_unstable();
        all
    }

    /// A step made this arrow. One that came with a set, or comes back, lies as it lay.
    fn made(&self, arrow: Id) -> bool {
        !self.back && self.lines.has(&arrow) && !self.had.contains_key(&arrow)
    }

    /// An arrow that comes back, or goes along with its frame, went through this before.
    fn went_over(&self, arrow: Id, it: Id) -> bool {
        (self.back || !self.lines.has(&arrow)) && self.had.get(&arrow).is_some_and(|had| had.over.contains(&it))
    }

    /// The words of a box stand over what is in it, where they would be under that.
    fn lifts(&self, all: &mut Batch, home: Id) -> Result<(), String> {
        let doc = all.editor().doc();
        let its: Vec<_> = self.along.its(&home).filter(|it| !is_line(doc, *it)).map(|it| lies(doc, it)).collect();
        let under = |at| words(doc, home, at).is_some_and(|words| its.iter().any(|it| cover(it, &words)));
        if under(None) && !under(Some(VAlign::Top)) {
            all.restyle(&[home], StyleEdit::VAlign(VAlign::Top)).map_err(bad)?;
        }
        Ok(())
    }

    /// Where these can stand, as they lie to each other. `home`: what holds them, and whether they may be nowhere else.
    /// `counts`: over what of all that is there they may not lie. `others`: where they may not go besides.
    fn finds(
        &self,
        doc: &Doc,
        ids: &[Id],
        home: Option<(Id, bool)>,
        counts: &dyn Fn(Id) -> bool,
        others: &dyn Fn(Id) -> bool,
    ) -> Result<Goes, String> {
        let parts = ids.iter().filter(|it| !is_line(doc, **it)).map(|it| (*it, self.lies(doc, *it)));
        let parts: Vec<_> = parts.collect();
        let all: Vec<_> = ids.iter().map(|it| self.lies(doc, *it)).collect();
        let Some(is) = around(&all).filter(|_| !parts.is_empty()) else { return Ok(Goes::default()) };
        let (want, size) = (is.origin(), is.max() - is.origin());
        let ours: HashSet<_> = ids.iter().flat_map(|it| self.with(*it)).map(|it| root(doc, it)).collect();
        // An arrow that is led round in the end is in nobody's way.
        let led = |it: Id| self.lines.has(&it) || ends(doc, it).into_iter().flatten().any(|it| ours.contains(&it));
        let free = |it: Id| ours.contains(&it) || is_line(doc, it) && led(it);
        let sees = Sees::new(doc);
        let holder = home.and_then(|(it, _)| {
            let ((edge, lies), frame) = (holds(doc, it)?, frames::of(doc, it).is_some());
            Some((it, edge, lies, frame))
        });
        let there = |area: &DRect, from: &DRect, counts: &dyn Fn(Id) -> bool| {
            // A frame that got larger over what stands beside it does not have that on it.
            let on = |leaf: Id| home.is_some() && !self.is_open(root(doc, leaf)) || !sees.is_edge(leaf);
            let mut all = sees.there(area, &|leaf, it| it.bears(from) && on(leaf), &|it| counts(it) && !free(it));
            // The line of what holds it goes where it has to.
            all.retain(|it| holder.is_none_or(|(_, edge, _, frame)| it.leaf != edge || !frame && !it.line));
            all
        };
        let inside = |at: DVec2, lies: &DRect| lies.contains_rect(&DRect::from_origin_size(at, size.into()));
        // Where it was it may stay, also close to the line of its frame, or over that.
        let was = if let [id] = ids { self.had.get(id).map(|it| it.lies) } else { None };
        let still = |at: DVec2| was.is_some_and(|was| inside(at, &was));
        let same = was.is_some_and(|it| it.origin() == want);
        // So large that has to be with this there. On a frame there is air around it.
        let grows = |at: DVec2| {
            let (id, _, lies, frame) = holder?;
            let to = lies.max().max(at + size + DVec2::splat(AIR));
            let fits = to == lies.max() || still(at) || inside(at, &lies) && (same || !frame);
            (!fits).then(|| (id, DRect::from_corners(lies.origin(), to)))
        };
        let beside = |at: DVec2| -> Vec<Met> {
            let Some(((id, to), (_, _, lies, _))) = grows(at).zip(holder).filter(|it| !self.is_open(it.0.0)) else {
                return vec![];
            };
            let right = DRect::from_corners(DVec2::new(lies.right(), lies.y), to.max());
            let below = DRect::from_corners(DVec2::new(lies.x, lies.bottom()), DVec2::new(lies.right(), to.bottom()));
            let new = [right, below].into_iter().filter(|it| it.w > 0.0 && it.h > 0.0);
            let stands = |it: Id| {
                let is = self.lies(doc, it);
                let on = is_larger(&lies, &is) && lies.contains(is.center());
                it != id && others(it) && !free(it) && !is_line(doc, it) && !on
            };
            // For what stays where it was the frame may come as close to its neighbours as there is room.
            let air = if same && at == want { 0.0 } else { ROUND };
            new.flat_map(|it| sees.there(&it.outset(air), &|_, it| it.bears(&lies), &stands)).collect()
        };
        let may = |at: DVec2| {
            holder.is_none_or(|(_, _, lies, _)| {
                let below = same && at == want || at.x >= lies.x && at.y >= lies.y;
                still(at) || below && (inside(at, &lies) || beside(at).is_empty())
            })
        };
        let goes = |to: DVec2, over: Option<String>, around: bool| {
            let grows = grows(to).filter(|_| beside(to).is_empty());
            Goes { by: to - want, over, grows, around }
        };
        let had = |id: Id, it: Id| self.had.get(&id).is_some_and(|had| had.over.contains(&it));
        let so = |id: Id, it: Id| had(id, it) || had(it, id);
        let why = parts.iter().flat_map(|(id, is)| there(is, is, &|it| counts(it) && !so(*id, it)));
        let why: Vec<_> = why.collect();
        // A box without words may be drawn around what is there. Then it is only its line that covers nothing.
        let encloses = || {
            let [id] = ids else { return false };
            let (corners, is_box) = (is.corners(), frames::of(doc, *id).is_none() && holds(doc, *id).is_some());
            let leads_in = |it: Id| ends(doc, it).into_iter().flatten().any(|it| is.contains_rect(&lies(doc, it)));
            let mut line = (0..4).map(|n| DRect::from_corners(corners[n], corners[(n + 1) % 4]).outset(2.0));
            ours.len() == 1
                && is_box
                && words(doc, *id, None).is_none()
                && line.all(|it| there(&it, &is, counts).iter().all(|it| leads_in(it.root)))
        };
        let around = !why.is_empty() && encloses();
        if (why.is_empty() || around) && may(want) {
            return Ok(goes(want, None, around));
        }
        let covers = |it: &Met| parts.iter().map(|is| is.1.intersect(&it.lies)).map(|it| it.w * it.h).sum::<f64>();
        let over = why.iter().max_by(|a, b| covers(a).total_cmp(&covers(b))).map(|it| named(doc, it.root));
        let rects = |area: &DRect| there(area, &is, others).iter().map(|it| it.lies).collect::<Vec<_>>();
        match (nearest(want, size, rects, may, holder.map(|it| it.2.outset(-AIR))), home) {
            (Some(to), _) => Ok(goes(to, over, false)),
            (None, Some((home, true))) => {
                let (name, why) = (named(doc, home), beside(want));
                let why = why.first().map(|it| format!(": {} stands beside it", named(doc, it.root)));
                let (why, to, id) = (why.unwrap_or_default(), self::beside(doc), home.to_string());
                Err(format!(
                    "There is no room for {} on the frame {name}{why}. Give it a frame of its own, or move this one first: \
                     {{\"change\": {:?}, \"at\": [{:.0}, {:.0}]}}.",
                    named(doc, ids[0]),
                    id.chars().take(8).collect::<String>(),
                    to.x,
                    to.y
                ))
            }
            // Nobody said that it belongs there.
            (None, Some(_)) => self.finds(doc, ids, None, counts, others),
            (None, None) => Ok(Goes { by: self::beside(doc) - want, over, ..Goes::default() }),
        }
    }

    fn goes(&mut self, all: &mut Batch, ids: &[Id], goes: Goes) -> Result<(), String> {
        if goes.by != DVec2::ZERO {
            let its: Vec<_> = ids.iter().flat_map(|it| self.with(*it)).collect();
            all.translate(&its, goes.by).map_err(bad)?;
            let told: Vec<_> =
                ids.iter().filter(|it| !self.free.contains(it) && !self.lines.has(it)).copied().collect();
            if !told.is_empty() {
                self.told.push((told, goes.over));
            }
            self.moved.extend(its);
        }
        if goes.around {
            all.run(ids, Command::SendToBack).map_err(bad)?;
        }
        if let Some((id, to)) = goes.grows
            && let Some((edge, _)) = holds(all.editor().doc(), id)
        {
            all.reframe(&[edge], to).map_err(bad)?;
            self.moved.insert(id);
        }
        Ok(())
    }

    /// New things that came near each other, or are held together by an arrow, are one. What was there goes by itself, first.
    fn together(&self, doc: &Doc, open: &[Id]) -> Vec<Vec<Id>> {
        let near: HashMap<_, _> = open.iter().map(|it| (*it, self.lies(doc, *it).outset(NEAR / 2.0))).collect();
        let held: HashSet<_> = self.lines.iter().map(|it| ends(doc, it).map(|it| it.map(|it| self.top(it)))).collect();
        let was = |it: &Id| self.had.contains_key(it);
        let mut all: Vec<Vec<Id>> = open.iter().filter(|it| was(it)).map(|it| vec![*it]).collect();
        for id in open.iter().filter(|it| !was(it)) {
            let one = |it: &Id| {
                let held = [[*it, *id], [*id, *it]].iter().any(|it| held.contains(&it.map(Some)));
                !was(it) && (cover(&near[it], &near[id]) || held)
            };
            let (its, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|ids| ids.iter().any(one));
            all = rest;
            all.push([its.concat(), vec![*id]].concat());
        }
        all
    }

    /// After the last step, or before a frame is to stand around some of it: each finds its place, from the inside out.
    pub fn settles(&mut self, all: &mut Batch) -> Result<(), String> {
        let doc = all.editor().doc();
        // What got larger on something that went somewhere since belongs to that.
        for id in std::mem::take(&mut self.larger) {
            self.stays(doc, id);
        }
        // And a frame that a step made larger, or put there, has what lies on it now.
        let may = |it: &Id| !self.along.has(it) && self.homes.get(it).is_none_or(|it| !it.1);
        let its = self.put.iter().filter(|it| may(it) && !self.free.contains(it) && !self.stood.contains(it));
        for id in its.collect::<Vec<_>>() {
            self.comes(doc, id, None);
        }
        let mut its: Vec<_> = self.put.iter().collect();
        its.sort_by_key(|it| Reverse(self.over(*it).count()));
        for id in its {
            self.fit(all, id)?;
            let Some(on) = self.along.get(&id) else { continue };
            let goes = {
                // First what no step put there, then as they came.
                let at = |it: Id| self.put.at(&it);
                let part = |it: Id| self.over(it).find(|it| self.along.get(it) == Some(on));
                let before = |it: Id| it == on || part(it).is_some_and(|it| at(it) < at(id));
                let others = |it: Id| it == on || part(it).is_some();
                self.finds(all.editor().doc(), &[id], Some((on, false)), &before, &others)?
            };
            self.goes(all, &[id], goes)?;
        }
        for id in std::mem::take(&mut self.larger) {
            let (doc, home) = (all.editor().doc(), self.homes.get(&id).copied());
            let is_frame = frames::of(doc, id).is_some();
            if is_frame {
                self.covers_nothing(doc, id)?;
            }
            let (is, had) = (self.lies(doc, id), self.had.get(&id).map(|it| it.lies));
            // Also what only got smaller has arrows that lead to it.
            self.moved.extend(had.filter(|had| *had != is).map(|_| id));
            // With nothing around it a frame stays where it is.
            if had.is_none_or(|had| had.contains_rect(&is)) || is_frame && home.is_none() {
                continue;
            }
            let goes = self.finds(doc, &[id], home, &|it| !self.is_open(it), &|_| true)?;
            self.goes(all, &[id], goes)?;
        }
        for (id, home) in self.put.iter().filter_map(|it| Some((it, *self.homes.get(&it)?))).collect::<Vec<_>>() {
            let goes = self.finds(all.editor().doc(), &[id], Some(home), &|it| !self.is_open(it), &|_| true)?;
            self.goes(all, &[id], goes)?;
            self.put.goes(&id);
        }
        // On the page the later one goes too, and not where another one will be.
        let open: Vec<_> = self.put.iter().filter(|it| !self.along.has(it)).collect();
        for id in &open {
            let before = |it: Id| self.put.at(&self.top(it)).is_some_and(|it| Some(it) < self.put.at(id));
            let goes = self.finds(all.editor().doc(), &[*id], None, &before, &|it| self.is_open(it))?;
            self.goes(all, &[*id], goes)?;
        }
        for ids in self.together(all.editor().doc(), &open) {
            let goes = self.finds(all.editor().doc(), &ids, None, &|it| !self.is_open(it), &|_| true)?;
            self.goes(all, &ids, goes)?;
            ids.iter().for_each(|it| self.put.goes(it));
        }
        self.put = Row::default();
        self.homes.clear();
        self.fits.clear();
        Ok(())
    }

    /// A frame that was cleared is as large as what came on it. An empty one stays as it is.
    fn fit(&self, all: &mut Batch, id: Id) -> Result<(), String> {
        let doc = all.editor().doc();
        let Some(is) = frames::of(doc, id).filter(|_| self.fits.contains(&id)) else { return Ok(()) };
        let least = self.least(doc, id);
        if least != DVec2::ZERO {
            let to = is.lies.origin() + least.max(LEAST);
            all.reframe(&[is.edge], DRect::from_corners(is.lies.origin(), to)).map_err(bad)?;
        }
        Ok(())
    }

    /// This frame is larger now, or new. What stands beside it is not on it, and its name lies over nothing.
    fn covers_nothing(&self, doc: &Doc, id: Id) -> Result<(), String> {
        let (its, had, sees) = (self.with(id), self.had.get(&id), Sees::new(doc));
        let beside = |it: Id| {
            let had = had.is_some_and(|had| had.over.contains(&it));
            !had && !its.contains(&it) && !self.is_open(it) && !is_line(doc, it)
        };
        let parts = leaves(doc, id).into_iter().map(|it| lies(doc, it));
        let over = parts.flat_map(|is| sees.there(&is, &|_, it| it.bears(&is), &beside)).next();
        over.map_or(Ok(()), |it| {
            let (name, other) = (named(doc, id), named(doc, it.root));
            Err(format!("The frame {name} would then cover {other}. Move one of them first."))
        })
    }

    /// For its agent: what lies elsewhere than it wrote.
    pub fn says(&self, doc: &Doc) -> String {
        let line = |(ids, over): &(Vec<Id>, Option<String>)| {
            let ids: Vec<_> = ids.iter().copied().filter(|it| doc.shape(*it).is_some()).collect();
            let (first, more) = (*ids.first()?, ids.len() - 1);
            let at = frames::of(doc, first).map_or_else(|| lies(doc, first), |it| it.lies);
            let (name, at) = (named(doc, first), format!("{:.0},{:.0}", at.x, at.y));
            let why = over.as_ref().map_or_else(|| "has no room there".into(), |it| format!("would lie over {it}"));
            Some(match more {
                0 => format!("{name} {why}, so it is at {at}."),
                n => format!(
                    "{name} or one of {n} more {why}, so all of them were moved as they are: {name} is at {at}."
                ),
            })
        };
        told(self.told.iter().filter_map(line).collect())
    }
}

/// The kit has no step for the corners of an arrow. What it has a step for takes them along into the one that is open, so they
/// are taken back and done again with it. One that is locked stays.
fn writes(it: &mut Editor, m: &mut dyn Measure, is: Shape) {
    let (id, seen) = (is.id, is.opacity);
    let other = if seen > 0.5 { 0.25 } else { 0.75 };
    let mut step = it.batch(&mut *m);
    let free = step.restyle(&[id], StyleEdit::Opacity(other)).is_ok();
    std::mem::forget(step);
    if free {
        it.receive(&Change { ops: vec![Op::Put(Shape { opacity: other, ..is })] });
        let mut step = it.batch(m);
        _ = step.restyle(&[id], StyleEdit::Opacity(seen));
        std::mem::forget(step);
    }
}

/// The arrows that came, and those that lead to what was put somewhere, go round what lies between their ends, and their words
/// lie on nothing. All of it is in the step that is open. `new`: all that came with it. Says which found no way.
pub fn leads(it: &mut Editor, m: &mut dyn Measure, placed: &Placed, new: &[Id]) -> String {
    let mut lines = vec![];
    let (arrows, goes) = {
        let doc = it.doc();
        let to = placed.moved.iter().flat_map(|it| leaves(doc, *it)).flat_map(|it| doc.bound_to(it).to_vec());
        // One that only got other words goes as it went.
        let comes = |it: &Id| placed.back || !placed.had.contains_key(it);
        // With one that comes also those between the same two: they make room for it.
        let mates = placed.lines.iter().filter(|it| comes(it)).flat_map(|it| mates(doc, it));
        let to: HashSet<_> = to.chain(mates).collect();
        let all: HashSet<_> = to.iter().copied().chain(placed.lines.iter()).filter(|it| is_line(doc, *it)).collect();
        let arrows = as_drawn(doc, all.into_iter().collect());
        let goes: Vec<_> = arrows.iter().filter(|it| to.contains(it) || comes(it)).copied().collect();
        (arrows, goes)
    };
    let its = [&arrows[..], new].map(|it| it.iter().copied().collect::<HashSet<_>>());
    let led: Vec<_> = {
        let (sees, mut ways) = (Sees::new(it.doc()), Ways::new(&goes));
        goes.iter().filter_map(|one| round(&sees, placed, *one, &its, &mut ways, &mut lines)).collect()
    };
    led.into_iter().for_each(|one| writes(it, m, one));
    let said = {
        let (sees, mut chips) = (Sees::new(it.doc()), vec![]);
        let all = arrows.iter().filter_map(|it| slides(&sees, placed, *it, &its, &mut chips, &mut lines));
        all.collect::<Vec<_>>()
    };
    said.into_iter().for_each(|one| writes(it, m, one));
    told(lines)
}

/// Somebody moved these. An arrow whose ends went together went along as it is, and of a whole frame nothing is looked at. Of the
/// others Nova finds its spots and corners anew. What the kit would write then.
pub fn follows(doc: &Doc, m: &mut dyn Measure, moved: &HashSet<Id>) -> Vec<Op> {
    let ends = |it: &Arrow| [it.start.bind, it.end.bind].into_iter().flatten().map(|it| it.target).collect::<Vec<_>>();
    let over = |it: Id| std::iter::successors(Some(it), |it| doc.parent(*it));
    let went = |it: &Arrow| ends(it).into_iter().filter(|it| over(*it).any(|it| moved.contains(&it))).count();
    // Both went, and each by itself: it goes askew now, and went level before or could.
    let slanted = |id: Id| {
        between(doc, id).is_some_and(|it| {
            let [a, b] = it.aims;
            let was_level = [a, b].iter().zip(&it.boxes).any(|(at, is)| at.distance(is.center()) > 0.5);
            (a - b).abs().min_element() > 0.5 && (was_level || level(&it.boxes, 0.5).is_some())
        })
    };
    let (mut arrows, mut ops) = (vec![], vec![]);
    for is in moved.iter().filter_map(|it| doc.shape(*it)).filter(|it| !it.locked) {
        let Kind::Arrow(it) = &is.kind else { continue };
        match as_led(it) {
            Some([true, true]) => {}
            // A part of it alone goes only level or only upright, and only somebody's hand does that.
            Some([level, upright]) if level != upright && went(it) == 0 => {
                let kind = Kind::Arrow(Arrow { bend: None, ..it.clone() });
                ops.push(Op::Put(Shape { kind, ..is.clone() }));
            }
            Some(_) => arrows.push(is.id),
            None if is_put(it) && (went(it) == 1 || slanted(is.id)) => arrows.push(is.id),
            None => {}
        }
    }
    let (sees, placed) = (Sees::new(doc), Placed::default());
    let arrows = as_drawn(doc, arrows);
    let (mut ways, its) = (Ways::new(&arrows), [arrows.iter().copied().collect(), HashSet::new()]);
    let led = arrows.iter().filter_map(|it| round(&sees, &placed, *it, &its, &mut ways, &mut vec![]));
    ops.extend(led.filter_map(|is| {
        let (id, Kind::Arrow(it)) = (is.id, &is.kind) else { return None };
        let its = ends(it).into_iter().flat_map(over).chain([id]);
        let shapes = its.collect::<HashSet<_>>().into_iter().filter_map(|it| doc.shape(it).cloned()).collect();
        let mut alone = Editor::new(Snapshot { shapes, ..Snapshot::default() }, 0);
        writes(&mut alone, m, is);
        let is = alone.doc().shape(id)?;
        (doc.shape(id) != Some(is)).then(|| Op::Put(is.clone()))
    }));
    ops
}

/// Where both ends of an arrow are: what they hold on to and where in that, or a point.
fn between(doc: &Doc, id: Id) -> Option<Ends> {
    let at = doc.transform(id);
    let ends = match &doc.shape(id)?.kind {
        Kind::Arrow(it) => [(it.start.point, it.start.bind), (it.end.point, it.end.bind)],
        Kind::Line(it) => [(it.start, None), (it.end, None)],
        _ => return None,
    };
    let ends = ends.map(|(point, bind)| {
        let held = bind.and_then(|it| Some((it, geom::frame(doc.shape(it.target)?))));
        held.map_or_else(
            || (DRect::from_origin_size(at.transform_point2(point), DVec2::ZERO.into()), at.transform_point2(point)),
            |(it, is)| {
                let aim = is.origin() + it.anchor * (is.max() - is.origin());
                (lies(doc, it.target), doc.transform(it.target).transform_point2(aim))
            },
        )
    });
    Some(Ends { boxes: ends.map(|it| it.0), aims: ends.map(|it| it.1) })
}

/// All arrows between the same two as this one, and itself, as they were drawn.
fn mates(doc: &Doc, arrow: Id) -> Vec<Id> {
    let Some(Kind::Arrow(it)) = doc.shape(arrow).map(|it| &it.kind) else { return vec![] };
    let [Some(a), Some(b)] = [it.start.bind, it.end.bind].map(|it| it.map(|it| doc.bound_to(it.target))) else {
        return vec![];
    };
    as_drawn(doc, a.iter().filter(|it| b.contains(it)).copied().collect())
}

/// Level where two boxes have height in common, or upright where they have width, though they are not equally large. `part`: of
/// what they have in common, from its beginning.
fn level([a, b]: &[DRect; 2], part: f64) -> Option<[DVec2; 2]> {
    let (from, to) = (a.origin().max(b.origin()), a.max().min(b.max()));
    // What both have of the width and of the height, and how much of that is enough.
    let (both, enough) = (to - from, DVec2::new(a.w.min(b.w), a.h.min(b.h)) / 2.0);
    let (at, middles) = (from + both * part, [a.center(), b.center()]);
    if both.x <= 0.0 && both.y >= enough.y {
        Some(middles.map(|it| DVec2::new(it.x, at.y)))
    } else if both.y <= 0.0 && both.x >= enough.x {
        Some(middles.map(|it| DVec2::new(at.x, it.y)))
    } else {
        None
    }
}

/// Where an arrow that Nova aims can go level or upright, and whether it may go from the middle of the one to the middle of the
/// other. Of several between the same two each has its part of what those have in common, and only the first goes through the
/// middles, or one would run over the words of another. Nothing when somebody chose a spot, bent it or gave it corners.
fn aims(sees: &Sees, placed: &Placed, id: Id, boxes: &[DRect; 2]) -> Option<(Option<[DVec2; 2]>, bool)> {
    let doc = sees.doc;
    let is_novas = |id: Id, it: &Arrow| placed.made(id) || is_put(it);
    let is = |id: Id| if let Kind::Arrow(it) = &doc.shape(id)?.kind { Some(it) } else { None };
    let turned = |it: &Id| doc.transform(*it).transform_vector2(DVec2::X) != DVec2::X;
    let ends = is(id).filter(|it| is_novas(id, it)).and_then(|it| Some([it.start.bind?, it.end.bind?]))?;
    let ends = ends.map(|it| it.target);
    if ends.iter().any(turned) {
        return None;
    }
    // Those that stay as somebody has them come first, for most of them go through the middle, and so do the parts beside it.
    let mut all = mates(doc, id);
    all.sort_by_key(|id| is(*id).is_some_and(|it| is_novas(*id, it)));
    let nth = all.iter().position(|it| *it == id).unwrap_or_default();
    let mut parts: Vec<_> = (0..all.len()).map(|n| (n as f64 + 0.5) / all.len() as f64 - 0.5).collect();
    parts.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
    let level = parts.get(nth).and_then(|it| level(boxes, 0.5 + it));
    // Not every spot beside the middle of a triangle is in it.
    let is_in = |to: &[DVec2; 2]| {
        ends.iter().zip(to).all(|(id, at)| {
            let it = sees.of(*id);
            it.lines.is_empty() || it.has(*at)
        })
    };
    Some((level.filter(is_in), nth == 0))
}

/// Where an arrow or a line goes, on the page.
fn goes(shape: &Shape, at: &DAffine2) -> Option<Vec<DVec2>> {
    let path = match &shape.kind {
        Kind::Arrow(it) => geom::route(it),
        Kind::Line(it) => geom::line_path(it),
        _ => return None,
    };
    let points = flatten(&path, 1.0).into_iter().flat_map(|it| it.points);
    Some(points.map(|it| at.transform_point2(it)).collect())
}

/// The level and the upright parts of a way: only along these another one can go.
fn legs(way: &[DVec2]) -> impl Iterator<Item = (bool, DRect)> {
    way.windows(2).filter_map(|it| Some((room::is_level(it[0], it[1])?, DRect::from_corners(it[0], it[1]))))
}

/// Where arrows go now: those that are led in this step, each once that is known, and those that stay.
struct Ways {
    led: HashSet<Id>,
    /// Upright ones by how far to the right they are, and level ones by how far down.
    legs: [BTreeMap<i64, Vec<(Id, DRect)>>; 2],
    stay: RefCell<HashMap<Id, Rc<[(bool, DRect)]>>>,
}

impl Ways {
    fn new(arrows: &[Id]) -> Self {
        Self { led: arrows.iter().copied().collect(), legs: Default::default(), stay: RefCell::default() }
    }

    fn goes(&mut self, id: Id, way: &[DVec2]) {
        for (level, leg) in legs(way) {
            let at = if level { leg.y } else { leg.x };
            self.legs[usize::from(level)].entry(at.floor() as i64).or_default().push((id, leg));
        }
    }

    /// The parts of others in this area. One from the same box, or to the same, may lie on it: there they are one. Between the
    /// same two each goes by itself.
    fn others(&self, doc: &Doc, id: Id, area: &DRect, level: bool) -> Vec<DRect> {
        let [from, to] = frames::ends(doc, id);
        let is_other = |it: Id| {
            let its = frames::ends(doc, it);
            it != id && ((from.is_some() && its[0] == from) == (to.is_some() && its[1] == to))
        };
        let (first, last) = if level { (area.y, area.bottom()) } else { (area.x, area.right()) };
        let led = self.legs[usize::from(level)].range(first.floor() as i64..=last.floor() as i64);
        let led = led.flat_map(|it| it.1).filter(|(it, leg)| leg.touches(area) && is_other(*it)).map(|it| it.1);
        let mut near = vec![];
        doc.query(*area, &mut near);
        let mut known = self.stay.borrow_mut();
        let stay = near.into_iter().filter(|it| is_line(doc, *it) && !self.led.contains(it)).flat_map(|it| {
            let its = known.entry(it).or_insert_with(|| {
                let way = doc.shape(it).and_then(|is| goes(is, &doc.transform(it))).unwrap_or_default();
                legs(&way).collect()
            });
            let here = its.iter().filter(|(is, leg)| *is == level && leg.touches(area)).map(|it| it.1);
            let here: Vec<_> = here.collect();
            if here.is_empty() || !is_other(it) { vec![] } else { here }
        });
        led.chain(stay).collect()
    }
}

/// The arrow as it goes round boxes and words, or nothing where it is good as it is. One that Nova aims goes straight wherever it
/// can. As somebody led another, it is good as long as nothing lies there, and as Nova led that, it is found anew too.
fn round(
    sees: &Sees,
    placed: &Placed,
    id: Id,
    [arrows, new]: &[HashSet<Id>; 2],
    ways: &mut Ways,
    told: &mut Vec<String>,
) -> Option<Shape> {
    let (doc, mut ends) = (sees.doc, between(sees.doc, id)?);
    let (shape, at) = (doc.shape(id)?, doc.transform(id));
    let was = goes(shape, &at)?;
    // One from place to place lies among what came with it as it was drawn.
    let loose = frames::ends(doc, id) == [None; 2];
    let counts = |it: Id| !arrows.contains(&it) && !(loose && new.contains(&it)) && !placed.went_over(id, it);
    let boxes = ends.boxes;
    let is_in = |area: &DRect, air: f64, is: &dyn Fn(&DRect) -> bool| -> Vec<DRect> {
        let ground = |_: Id, it: &Seen| boxes.iter().any(|end| it.bears(end));
        let all = sees.there(&area.outset(2.0 + air), &ground, &counts).into_iter();
        // Words may stand close to it: they can be about it.
        let near = |it: &Met| {
            let is = sees.of(it.leaf);
            if is.holds && is.lies == it.lies { it.lies.outset(air) } else { it.lies }
        };
        let all = all.filter(|it| !it.line && !sees.is_edge(it.leaf) && is(&near(it)));
        all.map(|it| it.lies).filter(|it| !boxes.iter().any(|end| end.contains_rect(it))).collect()
    };
    let met = |a: DVec2, b: DVec2, air: f64| is_in(&DRect::from_corners(a, b), air, &|it| crosses(a, b, it));
    let aims = aims(sees, placed, id, &boxes);
    let led = matches!(&shape.kind, Kind::Arrow(it) if is_led(it));
    let along = |ways: &Ways, a: DVec2, b: DVec2| {
        let area = DRect::from_corners(a, b).outset(room::ALONG);
        room::is_level(a, b).map_or_else(Vec::new, |level| ways.others(doc, id, &area, level))
    };
    // From where it leaves the one to where it comes to the other.
    let leaves = |from: DVec2, to: DVec2, it: &DRect| room::part(from, to, it).map_or(from, |it| it.1);
    // `good`: the corners of the first of its ways that is free. `taken`: another one goes through the same middles.
    let (mut good, mut taken) = (None, false);
    if let Some((level, is_first)) = aims {
        let is_free = |[a, b]: &[DVec2; 2]| met(leaves(*a, *b, &boxes[0]), leaves(*b, *a, &boxes[1]), PAST).is_empty();
        let middles = boxes.map(|it| it.center());
        (ends.aims, taken) = (middles, !is_first);
        let along = |a, b| along(ways, a, b);
        // Of several between the same two each has its part of the box.
        let is_apart = |it: &[DVec2; 2]| {
            let [from, to] = [leaves(it[0], it[1], &boxes[0]), leaves(it[1], it[0], &boxes[1])];
            mates(doc, id).len() > 1 || along(from, to).is_empty()
        };
        if let Some(level) = level.filter(is_free).filter(is_apart) {
            (ends.aims, good) = (level, Some(vec![]));
        } else if is_first {
            let there = There {
                on: &|a, b| met(a, b, PAST),
                inside: &|area| is_in(area, 0.0, &|it| cover(it, area)),
                legs: &|area, level| ways.others(doc, id, area, level),
            };
            let turns = room::turns(&boxes, &there);
            good = turns.map(Vec::from).or_else(|| (is_free(&middles) && is_apart(&middles)).then(Vec::new));
        }
    } else if !led {
        let astray = matches!(&shape.kind, Kind::Arrow(it) if it.route == Route::Elbow) && ends.is_astray(&was);
        if !astray && was.windows(2).all(|it| met(it[0], it[1], 0.0).is_empty()) {
            ways.goes(id, &was);
            return None;
        }
    }
    let there = |a: DVec2, b: DVec2, air: f64| -> Vec<DRect> {
        let middle = DRect::from_center_size((a + b) / 2.0, DVec2::splat(ROUND).into());
        met(a, b, air).into_iter().chain((taken && [a, b] == ends.aims).then_some(middle)).collect()
    };
    let way = || {
        let along = |a, b| along(ways, a, b);
        [PAST, 0.0].into_iter().find_map(|air| room::way(&ends, |a, b| there(a, b, air), along))
    };
    let way = good.or_else(way);
    if way.is_none() {
        told.push(format!("The arrow {} finds no way round what lies between its ends.", named(doc, id)));
    }
    // Without a way it goes straight on, as a new one does.
    let Some(corners) = way.or_else(|| (led || aims.is_some()).then(Vec::new)) else {
        ways.goes(id, &was);
        return None;
    };
    // As it is drawn, for so the others know one that stays.
    let mut way = [&[ends.aims[0]], &corners[..], &[ends.aims[1]]].concat();
    let last = way.len() - 1;
    (way[0], way[last]) = (leaves(way[0], way[1], &boxes[0]), leaves(way[last], way[last - 1], &boxes[1]));
    ways.goes(id, &way);
    let to_own = at.inverse();
    let corners: Vec<_> = corners.into_iter().map(|it| to_own.transform_point2(it)).collect();
    let kind = match &shape.kind {
        Kind::Arrow(it) => {
            let route = if corners.is_empty() { Route::Straight } else { Route::Elbow };
            let bend = corners.last().map(|it| *it + DVec2::splat(LED));
            let mut is = Arrow { route, bend, waypoints: corners, ..it.clone() };
            for (n, end) in [&mut is.start, &mut is.end].into_iter().enumerate().filter(|_| aims.is_some()) {
                end.bind = end.bind.map(|it| Bind { anchor: spot(&boxes[n], ends.aims[n]), ..it });
            }
            if is == *it {
                return None;
            }
            // From there the kit knows to which side it leaves.
            is.start.point = to_own.transform_point2(ends.aims[0]);
            is.end.point = to_own.transform_point2(ends.aims[1]);
            Kind::Arrow(is)
        }
        Kind::Line(it) => Kind::Line(Line { waypoints: corners, spline: false, ..it.clone() }),
        _ => return None,
    };
    Some(Shape { kind, ..shape.clone() })
}

/// Where in a box that is, as the kit has it, and to be known as Nova's.
fn spot(it: &DRect, at: DVec2) -> DVec2 {
    let is = (at - it.origin()) / (it.max() - it.origin()).max(DVec2::ONE);
    (is * PARTS).round() / PARTS
}

/// The arrow with its words where they lie on no box, on no other words and best on no other arrow. Nothing: they are there.
fn slides(
    sees: &Sees,
    placed: &Placed,
    id: Id,
    [arrows, new]: &[HashSet<Id>; 2],
    chips: &mut Vec<(Id, DRect)>,
    told: &mut Vec<String>,
) -> Option<Shape> {
    let (doc, ends) = (sees.doc, between(sees.doc, id)?);
    let (shape, at) = (doc.shape(id)?, doc.transform(id));
    let Kind::Arrow(is) = &shape.kind else { return None };
    let chip = |along: f64| geom::label_box(&Arrow { label_at: along, ..is.clone() }).map(|it| it.transform(&at));
    let first = chip(is.label_at)?;
    // On the line of its own ends they may lie, and not on the words in there.
    let middles = ends.boxes.map(|it| DRect::from_center_size(it.center(), DVec2::ZERO.into()));
    let over = |chip: &DRect, lines: bool| {
        let in_the_way = |it: &Met| {
            if !is_line(doc, it.root) {
                !it.line && !sees.is_edge(it.leaf)
            } else if it.line {
                lines
            } else {
                // Where the words of those are that are led with it is in `chips`.
                !arrows.contains(&it.root)
            }
        };
        let counts = |it: Id| it != id && !placed.went_over(id, it);
        let ground = |_: Id, it: &Seen| middles.iter().any(|middle| it.bears(middle));
        sees.there(chip, &ground, &counts).into_iter().find(in_the_way).map(|it| it.root)
    };
    let free = |along: &f64, lines: bool| {
        let others = |it: &DRect| chips.iter().any(|(of, other)| cover(other, it) && !placed.went_over(id, *of));
        chip(*along).is_some_and(|it| !others(&it) && over(&it, lines).is_none())
    };
    let all = [is.label_at].into_iter().chain(ALONG).collect::<Vec<_>>();
    let to = all.iter().find(|it| free(it, true)).or_else(|| all.iter().find(|it| free(it, false)));
    let Some(to) = to.copied() else {
        if let Some(it) = over(&first, false).filter(|_| new.contains(&id)) {
            let (it, name) = (named(doc, it), named(doc, id));
            told.push(format!("The words of the arrow {name} lie over {it}: use fewer, or leave more room for them."));
        }
        chips.push((id, first));
        return None;
    };
    chips.extend(chip(to).map(|it| (id, it)));
    let kind = Kind::Arrow(Arrow { label_at: to, ..is.clone() });
    (to != is.label_at).then(|| Shape { kind, ..shape.clone() })
}
