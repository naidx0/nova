//! A frame: a part of the drawing with a name. What lies on it goes where it goes, comes along in a copy and is saved with
//! it, and an agent finds it by its name. The kit has none, so it is a group of a thin line and the words over its corner.
//! Nothing says of a shape that it belongs to one: it does as long as it lies there.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use nova_model::plugs::canvas::is_unnamed;
use stencil_canvas::camera::Camera;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Command, Editor, Make, Measure, ScriptError, StyleEdit, Tool};
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{
    Align, BoldSpans, Change, Color, Form, Id, Ids, Kind, Op, Shape, Swatch, Text, TextStyle, VAlign, ZIndex,
};
use stencil_canvas::text::layout;
use stencil_canvas::view::{CanvasView, MenuCommand};
use stencil_math::DVec2;
use stencil_ui::{Cursor, Document, Event, EventKind, Key, PointerButton};

use super::{Hand, around, bar, hand_of, may, sees, sight};
use crate::press::taken;

const FORM: Tool = Tool::Geo(Form::Rect);
const LINE: Color = Color::Swatch(Swatch::MUTED);
/// The words over its corner, and how far over it.
const NAME: f32 = 18.0;
pub const OVER: f64 = 6.0;
/// One that is only pressed and not pulled.
const SIZE: DVec2 = DVec2::new(800.0, 500.0);
/// Around what it is put around.
pub const AIR: f64 = 40.0;
/// So near to its line is on it, in px.
const NEAR: f64 = 8.0;
/// So far from there one pulls and does not press, as the kit has it.
const PULLS: f64 = 4.0;
/// Around one that fills the pane, in px, and what it has to get larger by before a press on its name moves anything.
pub const SIDE: f64 = 24.0;
const LARGER: f64 = 1.25;
/// So much between two shapes that an agent puts there without a place.
const GAP: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub id: Id,
    /// Its line, to which arrows hold.
    pub edge: Id,
    pub name: Option<Id>,
    /// Where it lies, without the words over it.
    pub lies: DRect,
}

/// What the hand is about to do with one.
#[derive(Default)]
pub struct Holds {
    /// The box that is pulled will be a frame.
    pub tool: Cell<bool>,
    /// The pointer went down on one.
    on: Cell<bool>,
    /// What was chosen only so that it comes along.
    along: RefCell<Vec<Id>>,
    /// Where the next one is to be, once the kit has let go.
    next: Cell<Option<DRect>>,
    /// The one whose name was pressed, and where. The second press of two may find it elsewhere.
    name: Cell<Option<(Id, DVec2)>>,
    /// So far from the pointer the name is that the kit knows.
    by: Cell<DVec2>,
    /// This one fills the pane next.
    to: Cell<Option<Id>>,
    /// All that are there. Nothing: nobody has looked yet.
    known: RefCell<Option<Vec<Id>>>,
}

impl Holds {
    pub fn are_there(&self) -> Option<bool> {
        self.known.borrow().as_ref().map(|it| !it.is_empty())
    }
}

/// What lies on the page: it, or the group that it is in.
pub fn root(doc: &Doc, id: Id) -> Id {
    std::iter::successors(Some(id), |it| doc.parent(*it)).last().unwrap_or(id)
}

/// What an arrow holds on to, as it lies on the page. A loose end is nothing.
pub fn ends(doc: &Doc, id: Id) -> [Option<Id>; 2] {
    let Some(Kind::Arrow(it)) = doc.shape(id).map(|it| &it.kind) else { return [None; 2] };
    [&it.start, &it.end].map(|it| it.bind.as_ref().map(|it| root(doc, it.target)))
}

/// Its line has words that say nothing, and they look as nobody else's do.
fn is_edge(it: &Shape) -> bool {
    matches!(&it.kind, Kind::Geo(it) if it.form == Form::Rect && it.label.text.is_empty() && it.label.style.underline && it.label.style.italic)
}

pub fn of(doc: &Doc, id: Id) -> Option<Frame> {
    let it = doc.shape(id).filter(|it| it.parent.is_none() && matches!(it.kind, Kind::Group))?;
    let parts = doc.children(Some(it.id));
    let edge = parts.iter().copied().find(|it| doc.shape(*it).is_some_and(is_edge))?;
    let names = parts.iter().copied().filter(|it| *it != edge).collect::<Vec<_>>();
    let words = |id: &Id| if let Kind::Text(it) = &doc.shape(*id)?.kind { Some(bare(&it.text)) } else { None };
    let mut said = names.iter().map(words).collect::<Option<Vec<_>>>()?;
    // Two windows may each have given it one. The words of a person count, and two of those are no frame but a group.
    let at = said.iter().position(|it| !is_unnamed(it)).unwrap_or(0);
    let name = names.get(at).copied();
    if name.is_some() {
        let is = said.remove(at);
        if said.iter().any(|it| *it != is && !is_unnamed(it)) {
            return None;
        }
    }
    let Kind::Geo(size) = &doc.shape(edge)?.kind else { return None };
    let at = doc.transform(edge).transform_point2(DVec2::ZERO);
    Some(Frame { id, edge, name, lies: DRect { x: at.x, y: at.y, w: size.w, h: size.h } })
}

pub fn all(doc: &Doc) -> Vec<Frame> {
    super::goes_through(doc.children(None).len());
    doc.children(None).iter().filter_map(|it| of(doc, *it)).collect()
}

/// After a change. Only what is new, or changed, can have become one.
pub fn knows(doc: &Doc, hand: &Hand, new: Option<&HashSet<Id>>) {
    let mut known = hand.frames.known.borrow_mut();
    let mut may = match (known.take(), new) {
        (Some(was), Some(new)) => {
            let new: HashSet<_> = new.iter().map(|id| doc.parent(*id).unwrap_or(*id)).collect();
            let was: Vec<_> = was.into_iter().filter(|it| !new.contains(it)).collect();
            was.into_iter().chain(new).collect()
        }
        _ => doc.children(None).to_vec(),
    };
    super::goes_through(may.len());
    may.retain(|it| of(doc, *it).is_some());
    *known = Some(may);
}

/// As one reads them: row by row, and each from the left. What begins above the middle of the first one stands in its row.
pub fn in_order(doc: &Doc) -> Vec<Frame> {
    let mut left = all(doc);
    left.sort_by(|a, b| a.lies.y.total_cmp(&b.lies.y));
    let mut read = vec![];
    while let Some(first) = left.first() {
        let middle = first.lies.y + first.lies.h / 2.0;
        let (mut row, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|it| it.lies.y < middle);
        row.sort_by(|a, b| a.lies.x.total_cmp(&b.lies.x));
        // One without any height would never be read.
        left = if row.is_empty() {
            read.extend(rest);
            vec![]
        } else {
            rest
        };
        read.extend(row);
    }
    read
}

fn bare(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn called(doc: &Doc, it: &Frame) -> String {
    bare(it.name.and_then(|it| doc.shape(it)?.kind.text()).unwrap_or_default())
}

fn unused(doc: &Doc) -> String {
    let taken: HashSet<_> = all(doc).iter().map(|it| called(doc, it)).collect();
    let mut names = (1..).map(|n| if n == 1 { "Frame".to_owned() } else { format!("Frame {n}") });
    names.find(|it| !taken.contains(it)).unwrap_or_default()
}

pub fn has(it: &DRect, at: DVec2) -> bool {
    at.x >= it.x && at.y >= it.y && at.x <= it.x + it.w && at.y <= it.y + it.h
}

fn wider(it: &DRect, by: f64) -> DRect {
    DRect { x: it.x - by, y: it.y - by, w: it.w + 2.0 * by, h: it.h + 2.0 * by }
}

/// The smallest frame that has the middle of this. Another frame has to lie on it with all of itself. A copy lies over what
/// it was copied from, as large as that: of those it is the last one that lies behind this.
pub fn home<'a>(doc: &Doc, frames: &'a [Frame], id: Id) -> Option<&'a Frame> {
    let one = frames.iter().find(|it| it.id == id).map(|it| it.lies);
    let is = one.unwrap_or_else(|| doc.bounds(id));
    let holds = |it: &&Frame| {
        it.id != id
            && is.w * is.h <= it.lies.w * it.lies.h
            && if one.is_some() {
                has(&it.lies, DVec2::new(is.x, is.y)) && has(&it.lies, DVec2::new(is.x + is.w, is.y + is.h))
            } else {
                has(&it.lies, DVec2::new(is.x + is.w / 2.0, is.y + is.h / 2.0))
            }
    };
    let size = |it: &Frame| it.lies.w * it.lies.h;
    let least = frames.iter().filter(holds).map(size).min_by(f64::total_cmp)?;
    let mut same = frames.iter().filter(holds).filter(|it| size(it) == least);
    let own = doc.shape(root(doc, id))?;
    let behind = |it: &&Frame| doc.shape(it.id).is_some_and(|it| it.index < own.index);
    same.clone().rfind(behind).or_else(|| same.next())
}

/// What lies on it, also on a frame that lies on it. An arrow does when all that it holds on to does.
pub fn on(doc: &Doc, frame: Id) -> Vec<Id> {
    let frames = all(doc);
    let lies = |id: Id| {
        let mut at = id;
        // Two of the same size have each other.
        for _ in 0..frames.len() {
            match home(doc, &frames, at) {
                Some(it) if it.id == frame => return true,
                Some(it) => at = it.id,
                None => return false,
            }
        }
        false
    };
    super::goes_through(2 * doc.children(None).len());
    let others = || doc.children(None).iter().copied().filter(|it| *it != frame);
    let mut there: Vec<_> = others().filter(|it| ends(doc, *it) == [None; 2] && lies(*it)).collect();
    let known: HashSet<_> = there.iter().copied().chain([frame]).collect();
    there.extend(others().filter(|it| {
        let ends = ends(doc, *it);
        ends != [None; 2] && ends.iter().flatten().all(|it| known.contains(it))
    }));
    there
}

/// The frame of which this is a part, or itself.
fn owner(doc: &Doc, id: Id) -> Id {
    doc.parent(id).filter(|it| of(doc, *it).is_some()).unwrap_or(id)
}

/// The only thing that is chosen.
pub fn chosen(it: &Editor) -> Option<Frame> {
    if let [id] = it.selection() { of(it.doc(), owner(it.doc(), *id)) } else { None }
}

/// The kit keeps the proportions of whatever has words in it. So the hand has the line of a chosen frame, and its name
/// follows. For all that is done to the frame, the frame is chosen: `shuts`.
fn opens(it: &mut Editor, frame: &Frame) {
    it.select(&[frame.edge]);
    if it.selection() != [frame.edge] {
        it.select(&[frame.id]);
        it.key_down(&Key::Enter, Default::default());
        it.select(&[frame.edge]);
    }
}

/// The frame is chosen and none of its parts, or what one draws next would become one.
pub fn shuts(doc: &mut Document, view: &CanvasView) {
    let frame = {
        let it = view.editor();
        chosen(&it).filter(|_| it.editing().is_none())
    };
    if let Some(frame) = frame {
        view.edit(doc, |it, _| {
            it.key_down(&Key::Escape, Default::default());
            it.select(&[frame.id]);
        });
    }
}

pub fn are_chosen(it: &Editor) -> bool {
    !it.selection().is_empty() && it.selection().iter().all(|id| of(it.doc(), owner(it.doc(), *id)).is_some())
}

/// What is chosen, a frame as a whole.
pub fn picked(it: &Editor) -> Vec<Id> {
    let mut known = HashSet::new();
    it.selection().iter().map(|id| owner(it.doc(), *id)).filter(|it| known.insert(*it)).collect()
}

/// What is chosen, with all that lies on a frame among it.
pub fn with_theirs(it: &Editor) -> Vec<Id> {
    let mut all = picked(it);
    let mut known: HashSet<_> = all.iter().copied().collect();
    for id in all.clone().into_iter().filter(|id| of(it.doc(), *id).is_some()) {
        all.extend(on(it.doc(), id).into_iter().filter(|it| known.insert(*it)));
    }
    all
}

/// What lies on the chosen frames is chosen too. It says what that was.
fn whole(it: &mut Editor) -> Vec<Id> {
    let (was, all) = (picked(it).len(), with_theirs(it));
    it.select(&all);
    all[was..].to_vec()
}

/// Only the frames again, also those that were just copied.
fn alone(it: &mut Editor, along: &[Id]) {
    if along.is_empty() {
        return;
    }
    let all = it.selection().to_vec();
    let held: HashSet<_> =
        all.iter().filter(|id| of(it.doc(), **id).is_some()).flat_map(|id| on(it.doc(), *id)).collect();
    let left: Vec<_> = all.into_iter().filter(|it| !along.contains(it) && !held.contains(it)).collect();
    it.select(&left);
}

/// The same command, and what lies on a frame comes along where it has to.
pub fn runs(doc: &mut Document, view: &CanvasView, command: MenuCommand) -> bool {
    use Command::{Delete, Duplicate, ZoomToFit};
    if command == MenuCommand::Run(ZoomToFit) {
        return sight::shows_all(doc, view);
    }
    shuts(doc, view);
    if !matches!(command, MenuCommand::Copy | MenuCommand::Cut | MenuCommand::Run(Delete | Duplicate)) {
        return view.menu_command(doc, command);
    }
    let along = view.edit(doc, |it, _| whole(it));
    let did = view.menu_command(doc, command);
    view.edit(doc, |it, _| alone(it, &along));
    did
}

/// Its own keys: Enter writes its name, and what moves or deletes it does so with all that lies on it.
pub fn key(doc: &mut Document, view: &CanvasView, ev: &Event) -> bool {
    let Some(key) = ev.key.filter(|_| !ev.mods.primary && !ev.mods.secondary) else { return false };
    let there = {
        let it = view.editor();
        picked(&it).iter().any(|id| of(it.doc(), *id).is_some()).then(|| chosen(&it))
    };
    let Some(one) = there else { return false };
    match key {
        Key::Escape if one.is_some() && view.editor().editing().is_none() => {
            shuts(doc, view);
            view.edit(doc, |it, _| it.select(&[]));
            true
        }
        Key::Enter => one.is_some_and(|it| names(doc, view, &it)),
        Key::Delete | Key::Backspace | Key::Up | Key::Down | Key::Left | Key::Right => view.edit(doc, |it, _| {
            let along = whole(it);
            let did = it.key_down(&key, ev.mods);
            alone(it, &along);
            did
        }),
        _ => false,
    }
}

/// One writes its name.
pub fn names(doc: &mut Document, view: &CanvasView, frame: &Frame) -> bool {
    let Some(name) = frame.name else { return false };
    view.edit(doc, |it, _| {
        // Into the group, as Enter does, or the words cannot be chosen by themselves.
        it.select(&[frame.id]);
        it.key_down(&Key::Enter, Default::default());
        it.select(&[name]);
    });
    view.run(doc, Command::EditText)
}

/// The room for one frame in a pane that is so large, between what stands around a chosen one.
pub fn space(size: DVec2) -> DVec2 {
    (size - DVec2::new(2.0 * SIDE, bar::over(size.x) + bar::FOOT + SIDE / 2.0)).max(DVec2::ONE)
}

/// The camera that has all of it in sight, as large as there is room.
pub fn fills(lies: &DRect, size: DVec2) -> Camera {
    let (over, room) = (bar::over(size.x), space(size));
    let zoom = (room / DVec2::new(lies.w, lies.h).max(DVec2::ONE)).min_element();
    let zoom = zoom.clamp(stencil_canvas::camera::MIN_ZOOM, 1.0);
    let middle = DVec2::new(size.x / 2.0, over + room.y / 2.0);
    Camera { origin: lies.center() - middle / zoom, zoom }
}

/// It fills the pane, and it is what is chosen.
pub fn goes(doc: &mut Document, view: &CanvasView, id: Id) {
    let seen = hand_of(doc, view).map_or_else(|| view.clone(), |it| it.seen(view));
    let Some(frame) = ({ of(seen.editor().doc(), id) }) else { return };
    if may(doc, view) {
        shuts(doc, view);
        view.edit(doc, |it, _| it.select(&[id]));
    }
    let size = view.editor().view();
    sight::goes(doc, view, fills(&frame.lies, size));
}

/// From the one that is chosen, or else the one that one looks at. After the last one comes the first.
pub fn next(doc: &mut Document, view: &CanvasView, back: bool) -> bool {
    let (seen, sees) = (hand_of(doc, view).map(|it| it.seen(view)), sight::landing(doc, view));
    let to = {
        let it = view.editor();
        let (all, size) = (in_order(seen.as_ref().unwrap_or(view).editor().doc()), it.view());
        let middle = sees.origin + size / sees.zoom / 2.0;
        let large = |it: &Frame| it.lies.w * sees.zoom > size.x / 2.0 || it.lies.h * sees.zoom > size.y / 2.0;
        let is = chosen(&it).and_then(|is| all.iter().position(|it| it.id == is.id));
        let is = is.or_else(|| all.iter().position(|it| has(&it.lies, middle) && large(it)));
        let count = all.len();
        let at = match is {
            _ if count == 0 => return false,
            Some(at) => (at + if back { count - 1 } else { 1 }) % count,
            None => {
                if back {
                    count - 1
                } else {
                    0
                }
            }
        };
        all[at].id
    };
    goes(doc, view, to);
    true
}

/// Of all that this drawing is asked to draw with, the box may be a frame.
pub fn takes(doc: &mut Document, view: &CanvasView, frame: bool, command: Command) -> bool {
    // A box and a frame are the same tool for the kit, so it would draw nothing anew.
    if hand_of(doc, view).is_some_and(|it| it.frames.tool.replace(frame) != frame) {
        doc.mark_paint(view.root());
    }
    shuts(doc, view);
    view.run(doc, command)
}

/// The next box that one pulls is one.
pub fn tool(doc: &mut Document, view: &CanvasView) -> bool {
    takes(doc, view, true, Command::Tool(FORM))
}

pub fn is_tool(hand: &Hand, tool: Tool) -> bool {
    hand.frames.tool.get() && tool == FORM
}

fn in_pane(doc: &mut Document, view: &CanvasView, ev: &Event) -> DVec2 {
    let is = doc.rect(view.surface()).raw();
    DVec2::new((ev.x - is.x).into(), (ev.y - is.y).into())
}

/// Before anybody else hears of the pointer. From afar a name is seen larger than it is, and what the hand does on it, it does
/// on the small one, for the kit knows only that. A press on it, and no pull, leads to its frame.
pub fn on_name(doc: &mut Document, view: &CanvasView, hand: &Hand, ev: &mut Event) {
    let (holds, at) = (&hand.frames, in_pane(doc, view, ev));
    let first = ev.button == PointerButton::Primary && ev.clicks < 2 && ev.mods == Default::default();
    let pulls = hand.down.get() && ev.kind == EventKind::PointerMove;
    if ev.kind == EventKind::PointerUp {
        let pressed = holds.name.get().filter(|it| it.1.distance(at) < PULLS);
        holds.to.set(pressed.filter(|_| ev.button == PointerButton::Primary).map(|it| it.0));
    } else if !pulls {
        let it = view.editor();
        let on =
            matches!(it.tool(), Tool::Select | Tool::Hand).then(|| sight::named(doc, &hand.seen(view), at)).flatten();
        let small = on.and_then(|it| it.name).filter(|id| it.doc().shape(*id).is_some()).map(|id| it.doc().bounds(id));
        let (camera, small) = (it.camera(), small.filter(|small| !small.contains_inclusive(it.camera().to_page(at))));
        holds.by.set(small.map_or(DVec2::ZERO, |it| camera.to_view(it.center()) - at));
        if ev.kind == EventKind::PointerDown && ev.clicks < 2 {
            holds.name.set(on.filter(|_| first).map(|it| (it.id, at)));
        }
    }
    let by = holds.by.get().as_vec2();
    (ev.x, ev.y) = (ev.x + by.x, ev.y + by.y);
}

/// The pointer goes down.
pub fn down(doc: &mut Document, view: &CanvasView, hand: &Hand, ev: &mut Event) {
    hand.frames.on.set(false);
    let at = in_pane(doc, view, ev);
    // The second press of two on a name writes it, wherever the first one led.
    let again = hand.frames.name.get().filter(|_| ev.clicks > 1 && view.editor().tool() == Tool::Select);
    if let Some(frame) = ({ again.and_then(|it| of(view.editor().doc(), it.0)) }) {
        hand.frames.name.take();
        taken(ev);
        names(doc, view, &frame);
        return;
    }
    let (frame, inside) = {
        let it = view.editor();
        let at = it.camera().to_page(at);
        // With a handle in the hand its size changes, and what lies on it stays.
        if it.tool() != Tool::Select || it.cursor() != Cursor::Default {
            return;
        }
        let hover = it.overlay().hover;
        let near = NEAR / it.camera().zoom;
        let chosen: Vec<_> = picked(&it).into_iter().filter_map(|id| of(it.doc(), id)).collect();
        let over = hover.and_then(|id| of(it.doc(), owner(it.doc(), id)));
        let all: Vec<_> = it.selection().iter().map(|id| it.doc().bounds(*id)).collect();
        let on = match hover {
            Some(_) => over.is_some(),
            None => !chosen.is_empty() && around(&all).is_some_and(|it| has(&wider(&it, near), at)),
        };
        hand.frames.on.set(on);
        let line = |it: &Frame| has(&wider(&it.lies, near), at) && !has(&wider(&it.lies, -near), at);
        let name = |one: &Frame| one.name.is_some_and(|id| has(&wider(&it.doc().bounds(id), near), at));
        let its = over.or_else(|| chosen.iter().copied().find(|it| hover.is_none() && (line(it) || name(it))));
        (its, chosen.iter().any(|it| hover.is_none() && has(&it.lies, at)))
    };
    if ev.clicks < 2 {
        return;
    }
    if let Some(frame) = frame {
        hand.frames.on.set(false);
        taken(ev);
        names(doc, view, &frame);
    } else if inside {
        // Words that one writes there are its own, and no part of the frame.
        shuts(doc, view);
        view.edit(doc, |it, _| it.select(&[]));
    }
}

/// It is pulled: from here on all that lies on it is in the hand too.
pub fn moves(doc: &mut Document, view: &CanvasView, hand: &Hand) {
    if hand.down.get() && hand.frames.on.take() {
        let along = view.edit(doc, |it, _| whole(it));
        hand.frames.along.replace(along);
    }
}

/// The pointer comes up. A box that was to be a frame is none for the kit.
pub fn up(doc: &mut Document, view: &CanvasView, hand: &Hand, ev: &Event) {
    let next = {
        let it = view.editor();
        let pulled = it.overlay().previews.first().map(|it| &it.shape).filter(|_| is_tool(hand, it.tool()));
        let small = NEAR / it.camera().zoom;
        pulled.and_then(|it| match &it.kind {
            Kind::Geo(size) if size.w < small && size.h < small => {
                Some(DRect { x: it.x - SIZE.x / 2.0, y: it.y - SIZE.y / 2.0, w: SIZE.x, h: SIZE.y })
            }
            Kind::Geo(size) => Some(DRect { x: it.x, y: it.y, w: size.w, h: size.h }),
            _ => None,
        })
    };
    if next.is_some() {
        view.edit(doc, |it, _| it.pointer_cancel(ev.pointer.id));
        hand.frames.next.set(next);
    }
}

/// Before each picture, once the hand is up.
pub fn rests(doc: &mut Document, view: &CanvasView, hand: &Hand) {
    if hand.down.get() {
        return;
    }
    let along = hand.frames.along.take();
    if !along.is_empty() {
        view.edit(doc, |it, _| alone(it, &along));
    }
    if let Some(id) = hand.frames.to.take() {
        let (now, size) = (sight::landing(doc, view), view.editor().view());
        let lies = of(hand.seen(view).editor().doc(), id).map(|it| it.lies);
        // Who has all of it in sight, and would not see it much larger, only chose it.
        let is_there =
            |it: DRect| sees(&it, &now, size - DVec2::new(0.0, bar::FOOT)) && fills(&it, size).zoom < now.zoom * LARGER;
        if lies.is_some_and(|it| !is_there(it)) {
            goes(doc, view, id);
        }
    }
    if let Some(lies) = hand.frames.next.take() {
        hand.frames.tool.set(false);
        view.run(doc, Command::Tool(Tool::Select));
        view.edit(doc, |it, m| makes(it, m, lies));
    }
    let frame = {
        let it = view.editor();
        let first = it.selection().first().and_then(|id| of(it.doc(), owner(it.doc(), *id)));
        let parts = it.selection().iter().all(|id| it.doc().parent(*id).is_some());
        let one = it.selection().len() == 1 || parts;
        first.filter(|frame| {
            let free = it.doc().shape(frame.id).is_some_and(|it| !it.locked);
            one && free && it.tool() == Tool::Select && it.editing().is_none() && it.selection() != [frame.edge]
        })
    };
    if let Some(frame) = frame {
        view.edit(doc, |it, _| opens(it, &frame));
    }
}

fn makes(it: &mut Editor, m: &mut dyn Measure, lies: DRect) {
    let name = unused(it.doc());
    let mut step = it.batch(m);
    match adds(&mut step, lies, &name) {
        Ok(id) => {
            drop(step);
            it.select(&[id]);
        }
        Err(_) => step.abandon(),
    }
}

/// Around all that is chosen.
pub fn surrounds(doc: &mut Document, view: &CanvasView) {
    view.edit(doc, |it, m| {
        let all: Vec<_> = it.selection().iter().map(|id| it.doc().bounds(*id)).collect();
        if let Some(all) = around(&all) {
            makes(it, m, wider(&all, AIR));
        }
    });
}

/// Behind all that is there, so that what lies on it stays in front.
pub fn adds(all: &mut Batch, lies: DRect, name: &str) -> Result<Id, ScriptError> {
    let plain = [StyleEdit::Color(LINE), StyleEdit::Opacity(1.0)];
    let sign = [StyleEdit::Fill(None), StyleEdit::Width(2.0), StyleEdit::Underline(true), StyleEdit::Italic(true)];
    let edge = Make::Geo { form: Form::Rect, rect: lies, label: String::new() };
    let edge = all.add(edge, &[&plain[..], &sign].concat())?;
    let at = DVec2::new(lies.x, lies.y);
    let words =
        [StyleEdit::FontSize(NAME), StyleEdit::Bold(false), StyleEdit::Italic(false), StyleEdit::Underline(false)];
    let name = all.add(Make::Text { at, text: name.into(), width: None }, &[&plain[..], &words].concat())?;
    let high = all.editor().doc().bounds(name).h;
    all.translate(&[name], DVec2::new(0.0, -high - OVER))?;
    let made = all.run(&[edge, name], Command::Group)?;
    all.run(&made, Command::SendToBack)?;
    made.first().copied().ok_or(ScriptError::Missing(edge))
}

/// Its name stands over its corner in its own size, whatever was done to it. That belongs to the change and is no step.
/// Whether one had no name, or one too many: then the file has to hear of it too.
pub fn tidies(doc: &mut Document, view: &CanvasView, hand: &Hand) -> bool {
    let known = hand.frames.known.borrow();
    let known = known.as_deref().unwrap_or_default();
    let there = |doc: &Doc| {
        super::goes_through(known.len());
        known.iter().filter_map(|it| of(doc, *it)).collect::<Vec<_>>()
    };
    let straight: Vec<Op> = {
        let it = view.editor();
        let frames = there(it.doc());
        frames.iter().flat_map(|frame| straightens(it.doc(), frame)).map(Op::Put).collect()
    };
    if !straight.is_empty() {
        view.receive(doc, &Change { ops: straight });
    }
    let ops: Vec<Op> = {
        let it = view.editor();
        let (all, look, edits) = (it.doc(), it.doc().meta().look, it.editing().map(|it| it.id));
        let frames = there(all).into_iter().filter(|it| it.name.is_none() || it.name != edits);
        frames
            .filter_map(|frame| {
                let edge = all.shape(frame.edge)?;
                let mut is = match frame.name.and_then(|it| all.shape(it)) {
                    Some(it) => it.clone(),
                    None => {
                        let style =
                            TextStyle { color: LINE, align: Align::Start, valign: VAlign::Top, ..TextStyle::default() };
                        let (text, bold) = (unused(all), BoldSpans::NONE);
                        let text = Text { text, w: 1.0, h: 1.0, style, bold, autosize: true };
                        let index = ZIndex::between(Some(&edge.index), None);
                        // Every window that finds it so gives it the same.
                        let id = Ids::new(frame.id.0).mint();
                        Shape { parent: Some(frame.id), ..Shape::new(id, index, Kind::Text(text)) }
                    }
                };
                let was = is.clone();
                let Kind::Text(words) = &mut is.kind else { return None };
                let size = {
                    words.style.size = NAME;
                    layout(&mut doc.fonts, words.styled(), look, None)
                };
                (words.w, words.h) = (size.width.max(1.0), size.height.max(1.0));
                (is.x, is.y) = (edge.x, edge.y - words.h - OVER);
                let far = (is.x - was.x).abs().max((is.y - was.y).abs());
                let same = matches!(&was.kind, Kind::Text(it) if it.style.size == NAME) && far < 0.01;
                (!same || frame.name.is_none()).then_some(Op::Put(is))
            })
            .collect()
    };
    let (mut ops, mut mended) = (ops, false);
    {
        let it = view.editor();
        let (all, edits) = (it.doc(), it.editing().map(|it| it.id));
        for frame in there(all) {
            let parts = all.children(Some(frame.id)).iter().copied();
            let more = parts.filter(|it| frame.name.is_some() && *it != frame.edge && Some(*it) != frame.name);
            let more: Vec<_> = more.filter(|it| Some(*it) != edits).map(Op::Remove).collect();
            mended |= frame.name.is_none() || !more.is_empty();
            ops.extend(more);
        }
    }
    if !ops.is_empty() {
        view.receive(doc, &Change { ops });
    }
    mended
}

/// One that is turned holds nothing any more, so none is: it stands straight about its middle.
fn straightens(doc: &Doc, frame: &Frame) -> Vec<Shape> {
    let Some((group, edge)) = doc.shape(frame.id).zip(doc.shape(frame.edge)) else { return vec![] };
    if group.rotation == 0.0 && edge.rotation == 0.0 {
        return vec![];
    }
    let half = DVec2::new(frame.lies.w, frame.lies.h) / 2.0;
    let at = doc.transform(frame.edge).transform_point2(half) - half - DVec2::new(group.x, group.y);
    let edge = Shape { x: at.x, y: at.y, rotation: 0.0, ..edge.clone() };
    vec![Shape { rotation: 0.0, ..group.clone() }, edge]
}

/// The first place on it where this has room beside these, from its corner, line by line. Below all of them there always is one.
pub fn room(frame: &Frame, there: &[DRect], size: DVec2) -> DVec2 {
    let corner = DVec2::new(frame.lies.x, frame.lies.y) + DVec2::splat(AIR);
    let mut columns: Vec<_> = there.iter().map(|it| it.x + it.w + GAP).chain([corner.x]).collect();
    let mut rows: Vec<_> = there.iter().map(|it| it.y + it.h + GAP).chain([corner.y]).collect();
    columns.sort_by(f64::total_cmp);
    rows.sort_by(f64::total_cmp);
    let free = |at: DVec2| {
        let is = wider(&DRect { x: at.x, y: at.y, w: size.x, h: size.y }, GAP - 1.0);
        let fits = at.x == corner.x || at.x + size.x + AIR <= frame.lies.x + frame.lies.w;
        fits && at.x >= corner.x && at.y >= corner.y && there.iter().all(|it| super::bar::apart(it, &is))
    };
    let all = rows.iter().flat_map(|y| columns.iter().map(|x| DVec2::new(*x, *y)));
    all.into_iter().find(|it| free(*it)).unwrap_or(corner)
}
