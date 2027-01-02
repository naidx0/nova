//! A drawing in its pane. The kit has the whole of it: the shapes, the tools that make them, how they stick to each other and
//! how one step is taken back. Here is where it stands, how it is kept, which keys are its own, and what one sees around it.

mod agent;
#[cfg(test)]
pub use agent::file_of;
pub mod aside;
mod asks;
mod bar;
mod colors;
mod comes;
mod frames;
mod keeps;
mod list;
#[cfg(test)]
mod measures;
mod names;
mod order;
mod out;
#[cfg(test)]
mod placed_tests;
mod reads;
pub mod replaced;
mod room;
mod sets;
mod settle;
mod sight;
mod sketch;
mod strays;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use stencil_canvas::camera::Camera;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{CLIP_TYPE, Clip, Command, Editor, Tool};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Asset, Change, Id, Ids, Look, Meta, Op, Snapshot};
use stencil_canvas::render::PAPER_SPACING;
use stencil_canvas::view::{self, CanvasEvent, CanvasView, ImageFormat, MenuCommand, Options};
use stencil_math::DVec2;
use stencil_ui::{Clipboard, ClipboardData, Document, Event, EventKind, Key, NodeId, Sheet, sheet, ui};
use stencil_window::read_clipboard;
use stencil_window::system::{FileFilter, OpenDialog};

use nova_desk::{Command as Asks, View};
use nova_model::{Kind, ThingId, plugs as known};

use crate::areas::Area;
use crate::files::{self, body_id};
use crate::float::Under;
use crate::keys;
use crate::news::News;
use crate::nova::Nova;
use crate::plugs::Plug;
use crate::press::{hand, taken};
use crate::start::Icon;
use comes::Comes;
use keeps::{Keeps, Way};

pub use asks::gives;
pub use sketch::{Proposals, line};

pub fn changed(news: &News) -> bool {
    news.own::<asks::Chosen>()
        || news.own::<sketch::Proposals>()
        || news.own::<strays::Strays>()
        || news.own::<replaced::Replaced>()
}

pub const PLUG: Plug = Plug {
    key: "canvas",
    icon: Icon::Canvas,
    sheet: SHEET,
    kit: &[view::SHEET],
    pane: |doc, at, thing, nova| Box::new(Canvas::new(doc, at, thing, nova)),
    read,
    small: |doc, it, then| {
        let Some(picture) = it.downcast_ref::<Snapshot>().and_then(|it| agent::small_of(doc, it)) else { return };
        let body = doc.body();
        doc.picture_for(body, picture, move |doc, dots| {
            if let Some(dots) = dots {
                then(doc, dots);
            }
        });
    },
    paste,
    closed: |nova, thing| {
        nova.see::<Away>().0.borrow_mut().retain(|it, (editor, keeps)| {
            *it != thing || {
                last(editor, keeps);
                keeps.ends()
            }
        });
        nova.quiet::<asks::Chosen>().0.remove(&thing);
    },
    hurries: |nova| nova.see::<Open>().0.borrow().iter().for_each(|(hand, view, _)| hand.hurries(view)),
    leave: |nova| {
        nova.see::<Open>().0.borrow_mut().clear();
        // Without a pane or a tab nothing more comes, so what was written is made fast at once.
        nova.see::<Away>().0.borrow_mut().drain().for_each(|(_, (editor, keeps))| last(&editor, &keeps));
        nova.see::<Way>().leave()
    },
    starts: |nova| {
        for aside::Kept { thing, at, it } in aside::all(nova) {
            let path = files::path(nova, thing).unwrap_or(it.path);
            let keeps = Keeps::new(path, nova.see::<Way>(), nova.post(), at);
            keeps.goes_on(it.was, it.is.clone());
            let mut editor = Editor::new(it.is, luck());
            // No pane had it yet, so the first one finds the place that shows all of it.
            editor.set_view(DVec2::ZERO);
            nova.see::<Away>().0.borrow_mut().insert(thing, (editor, keeps));
        }
    },
    lost,
    unsaved: |nova, thing| {
        let away = nova.see::<Away>().0.borrow();
        Some(Box::new(away.get(&thing)?.1.was()))
    },
    asked: agent::asked,
    cut: agent::cut,
    lights: |nova, thing, all| _ = nova.see::<Lit>().0.borrow_mut().insert(thing, (nova.clock, all)),
    along: |nova, talk| asks::along(nova, talk).into_iter().chain(sketch::became(nova, talk)).collect(),
    leaves_out: |nova, talk, it| {
        if it.points {
            asks::leaves_out(nova, it.from, true);
        } else {
            sketch::told(nova, it.from, talk);
        }
    },
};

const SHEET: Sheet = sheet!("canvas.css");

const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tiff"];
/// So long nobody draws before it goes to the disk, and so long at most while somebody does, in ms.
const RESTS: f64 = 400.0;
const MOST: f64 = 2_000.0;
/// So much air around a drawing that is opened.
const AIR: f64 = 64.0;
/// So long after the person did something on it the view stays where they have it, in ms.
const THEIRS: f64 = 3_000.0;

/// Drawings in tabs that nobody sees: what is in them and every step back, and nothing that was painted.
#[derive(Default)]
struct Away(RefCell<HashMap<ThingId, (Editor, Keeps)>>);

/// Drawings in panes that are kept here.
#[derive(Default)]
struct Open(RefCell<Vec<(Rc<Hand>, CanvasView, ThingId)>>);

/// What is on it now, for whoever has only the window: it stands in a pane or behind a tab.
fn live<T>(nova: &Nova, thing: ThingId, reads: impl FnOnce(&Doc) -> T) -> Option<T> {
    if let Some((_, view, _)) = nova.see::<Open>().0.borrow().iter().find(|it| it.2 == thing) {
        return Some(reads(view.editor().doc()));
    }
    nova.see::<Away>().0.borrow().get(&thing).map(|it| reads(it.0.doc()))
}

/// The disk refused it, and it is time to try again. It may lie in a tab that nobody sees.
fn gives_again(nova: &Nova, is: impl Fn(&Keeps) -> bool) {
    if let Some((editor, keeps)) = nova.see::<Away>().0.borrow().values().find(|it| is(&it.1)) {
        return keeps.gives(editor.doc().snapshot());
    }
    let open = nova.see::<Open>().0.borrow();
    if let Some((hand, view, _)) = open.iter().find(|it| it.0.keeps.borrow().as_ref().is_some_and(&is)) {
        hand.gives_all(view);
    }
}

/// Its file is somebody else's now, and no drawing: it goes on under the next name that is free beside it.
fn elsewhere(nova: &mut Nova, is: impl Fn(&Keeps) -> bool) {
    let away = nova.see::<Away>().0.borrow().iter().find(|it| is(&it.1.1)).map(|it| (*it.0, it.1.1.path()));
    let its = away.or_else(|| {
        let open = nova.see::<Open>().0.borrow();
        open.iter()
            .find_map(|(hand, _, thing)| Some((*thing, hand.keeps.borrow().as_ref().filter(|it| is(it))?.path())))
    });
    let Some((thing, was)) = its else { return };
    let file = was.file_name().unwrap_or_default().to_string_lossy();
    let called = known::called(&file);
    let end = file.strip_prefix(called).unwrap_or(&file);
    // After "Plan 2" comes "Plan 3".
    let bare = called.rsplit_once(' ').filter(|it| it.1.parse::<u32>().is_ok()).map_or(called, |it| it.0);
    // Another one can be open there before anything is in it.
    let open: HashSet<_> = nova.desk.things().filter_map(|it| it.kind.file()).map(PathBuf::from).collect();
    let free = |name: &String| {
        let to = was.with_file_name(format!("{name}{end}"));
        to.symlink_metadata().is_err() && !open.contains(&to)
    };
    let Some(name) = (2..1_000).map(|n| format!("{bare} {n}")).find(free) else { return };
    let to = was.with_file_name(format!("{name}{end}"));
    let url = nova_model::files::file_url(&to.to_string_lossy());
    let given = nova.desk.thing(thing).is_some_and(|it| !PLUG.is().is_unnamed(&it.name));
    nova.act(|d| {
        d.went(thing, &url, &name);
        // A name that the person gave stays with a page wherever it goes.
        if given {
            d.rename(thing, &name);
        }
    });
    let goes = |it: &Keeps| is(it).then(|| it.goes_to(to.clone())).is_some();
    if !nova.see::<Away>().0.borrow().values().any(|it| goes(&it.1)) {
        nova.see::<Open>().0.borrow().iter().any(|it| it.0.keeps.borrow().as_ref().is_some_and(goes));
    }
    gives_again(nova, is);
    nova.tell(format!("{called} was changed by another app. Your version was saved as {name}."));
}

/// Its file cannot be read any more, so what stands here may be the only one there is. An empty one is no loss.
fn lost(nova: &Nova, thing: ThingId) {
    if let Some((editor, keeps)) = nova.see::<Away>().0.borrow().get(&thing) {
        let all = editor.doc().snapshot();
        if !all.shapes.is_empty() && !keeps.is_refused() {
            keeps.gives(all);
        }
        return;
    }
    let open = nova.see::<Open>().0.borrow();
    if let Some((hand, view, _)) = open.iter().find(|it| it.2 == thing)
        && hand.keeps.borrow().as_ref().is_some_and(|it| !it.is_refused())
    {
        let all = hand.all(view);
        if !all.shapes.is_empty() {
            hand.gives_these(view, all);
        }
    }
}

/// All of one that was closed is in its file. Unless somebody opened it again, nobody needs it any more.
fn is_there(nova: &Nova, is: impl Fn(&Keeps) -> bool) {
    nova.see::<Away>().0.borrow_mut().retain(|thing, it| !is(&it.1) || nova.desk.needs_page(*thing));
}

/// It closes, and what was refused has no other time.
fn last(editor: &Editor, keeps: &Keeps) {
    if keeps.is_refused() {
        keeps.gives(editor.doc().snapshot());
    }
}

/// What an agent just drew or changed, shape by shape, or whether it only points there. Its hand goes over it, and the view
/// goes along.
#[derive(Default)]
struct Visits(RefCell<HashMap<ThingId, (Vec<DRect>, bool)>>);

/// What the person wants to see on it, and when they pressed on the line that tells of it.
#[derive(Default)]
struct Lit(RefCell<HashMap<ThingId, (f64, Vec<String>)>>);

/// Its file may be read only a moment after the press. Later than this, in seconds, nobody expects it any more.
const SOON: f64 = 5.0;

/// A new one has the letters of Nova. One that is there keeps its own.
fn empty() -> Snapshot {
    Snapshot { meta: Meta { look: Look::Clean, ..Meta::default() }, ..Snapshot::default() }
}

fn read(bytes: &[u8]) -> Result<Box<dyn std::any::Any + Send + Sync>, String> {
    if bytes.is_empty() {
        return Ok(Box::new(empty()));
    }
    let it = export::open(bytes, &mut Ids::new(luck())).map_err(|why| match why {
        export::ExportError::Version(_) => {
            "This drawing was made with a newer version of Nova. Update Nova to open it."
        }
        _ => "Nova can't read this drawing.",
    })?;
    Ok(Box::new(it))
}

/// Which shape this writes.
fn shape_of(op: &Op) -> Option<Id> {
    match op {
        Op::Put(it) => Some(it.id),
        Op::Remove(id) => Some(*id),
        _ => None,
    }
}

fn luck() -> u64 {
    uuid::Uuid::new_v4().as_u128() as u64
}

/// What the hand does, for those who draw around it.
#[derive(Default)]
struct Hand {
    /// Since when something is new that is not on its way yet, and when the last of it came.
    new: Cell<Option<(f64, f64)>>,
    /// The state of it that went to its file last. The kit tells of a step also when that is there already.
    gave: Cell<Option<u64>>,
    /// Something is different since the last picture.
    other: Cell<bool>,
    /// The pointer is down on it.
    down: Cell<bool>,
    /// It went down to draw, and when the last stroke ended.
    draws: Cell<bool>,
    drawn: Cell<Option<f64>>,
    /// When the person last did something here. Nothing: not yet.
    last: Cell<Option<f64>>,
    frames: frames::Holds,
    /// What changed since the last picture. Nothing: nobody knows, so it may be all of it.
    touched: RefCell<Option<HashSet<Id>>>,
    /// The list of all keys is open.
    keys: Cell<bool>,
    /// A change that is proposed stands over it, here. Until the person took or left it one only looks.
    sketch: Cell<Option<DRect>>,
    /// What one sees then has a view of its own.
    over: RefCell<Option<CanvasView>>,
    /// Its file was read, so what stands here is all of it.
    read: Cell<bool>,
    /// What an agent draws just now.
    comes: RefCell<Comes>,
    /// Nothing on another computer, where nobody would take it.
    keeps: RefCell<Option<Keeps>>,
}

impl Hand {
    /// The drawing that one sees, which may be a sketch of this one.
    fn seen(&self, own: &CanvasView) -> CanvasView {
        self.over.borrow().as_ref().unwrap_or(own).clone()
    }

    fn drew(&self, now: f64) {
        self.other.set(true);
        if self.new.replace(Some((self.new.get().map_or(now, |it| it.0), now))).is_none()
            && let Some(keeps) = &*self.keeps.borrow()
        {
            keeps.waits();
        }
    }

    fn touches(&self, ids: impl IntoIterator<Item = Id>) {
        if let Some(all) = &mut *self.touched.borrow_mut() {
            all.extend(ids);
        }
    }

    fn changed(&self, change: &Change) {
        // How all of it looks is another thing.
        if change.ops.iter().any(|it| matches!(it, Op::Meta(_))) {
            self.touched.take();
        }
        self.touches(change.ops.iter().filter_map(shape_of));
    }

    /// To the disk with what is new on it.
    fn gives(&self, view: &CanvasView) {
        let now = Some(view.editor().doc().revision());
        if self.gave.get() == now && !self.comes.borrow().is_under_way() {
            self.new.take();
        } else if self.new.get().is_some() {
            self.gives_all(view);
        }
    }

    fn gives_all(&self, view: &CanvasView) {
        if self.keeps.borrow().is_some() {
            self.gives_these(view, self.all(view));
        }
    }

    /// Also what still comes, one shape after the other.
    fn all(&self, view: &CanvasView) -> Arc<Snapshot> {
        let all = view.editor().doc().snapshot();
        goes_through(all.shapes.len());
        Arc::new(self.comes.borrow().whole(all))
    }

    fn gives_these(&self, view: &CanvasView, all: Arc<Snapshot>) {
        self.new.take();
        self.gave.set(Some(view.editor().doc().revision()));
        if let Some(keeps) = &*self.keeps.borrow() {
            keeps.gives(all);
        }
    }

    /// Also what was refused: a pane that goes has no other time.
    fn gives_last(&self, view: &CanvasView) {
        if self.keeps.borrow().as_ref().is_some_and(Keeps::is_refused) {
            self.gives_all(view);
        }
        self.gives(view);
    }

    /// Nobody looks at it any more, and perhaps never again: a power cut takes nothing of it from here on.
    fn hurries(&self, view: &CanvasView) {
        self.gives(view);
        if let Some(keeps) = &*self.keeps.borrow() {
            keeps.hurries();
        }
    }
}

struct Canvas {
    thing: ThingId,
    view: CanvasView,
    bar: bar::Bar,
    hand: Rc<Hand>,
    /// The reading of its file that it has.
    round: Option<u64>,
    /// It was there before its pane, with what its file may not have.
    had: bool,
    /// It has its place, or has to find one that shows all of it.
    placed: bool,
    /// The size of the room that it has its place in.
    laid: DVec2,
    /// There may be words on it that it can be called after.
    names: bool,
    /// A frame on it may have to be put right.
    untidy: bool,
    /// What was chosen, and how the drawing was, when it was last told what the person points at.
    told: Option<(u64, Vec<Id>, bool)>,
    /// Where a sketch stands, and the one that does.
    over: NodeId,
    sketch: Option<sketch::Sketch>,
}

impl Canvas {
    fn new(doc: &mut Document, at: NodeId, thing: ThingId, nova: &Nova) -> Self {
        let here = nova.desk.is_here(thing);
        let away = nova.see::<Away>().0.borrow_mut().remove(&thing);
        // It was in another room before: beside a talk it has less of it.
        let laid = away.as_ref().map_or(DVec2::ZERO, |it| it.0.view());
        let had = away.is_some();
        let (editor, keeps) = match away {
            Some((editor, keeps)) => (editor, Some(keeps)),
            None => (Editor::new(empty(), luck()), None),
        };
        let path = files::path(nova, thing).filter(|_| here);
        let keeps =
            keeps.or_else(|| Some(Keeps::new(path?, nova.see::<Way>(), nova.post(), vec![aside::of(nova, thing)])));
        let [mut place, mut over, mut sketch] = [NodeId::default(); 3];
        ui!(retain doc, at =>
            <div class="canvas" class:canvas-looks={!here}>
                <div ref={&mut place} class="canvas-place"></div>
                <div ref={&mut sketch} class="canvas-sketch" aria-hidden="true"></div>
                <div ref={&mut over} class="canvas-over"></div>
            </div>
        );
        let view = CanvasView::mount(doc, place, editor, Options { keys: false, chrome: false });
        doc.set_attr(view.surface(), "id", body_id(thing));
        sight::shows(doc, &view);
        let hand = Rc::new(Hand { keeps: RefCell::new(keeps), ..Hand::default() });
        if hand.keeps.borrow().is_some() {
            nova.see::<Open>().0.borrow_mut().push((hand.clone(), view.clone(), thing));
        }
        listen(doc, thing, place, &view, &hand, here);
        if !here {
            view.run(doc, Command::Tool(Tool::Hand));
        }
        // Whoever opens it wants to draw.
        if nova.desk.front() == View::Thing(thing) {
            crate::press::soon(doc, Nova::focus_box);
        }
        Self {
            thing,
            bar: bar::Bar::new(over, here),
            view,
            hand,
            round: None,
            had,
            placed: laid.min_element() >= 1.0,
            laid,
            names: false,
            untidy: false,
            told: None,
            over: sketch,
            sketch: None,
        }
    }

    /// Its file was read: for the first time, or because somebody else wrote it.
    fn takes(&mut self, doc: &mut Document, nova: &Nova) {
        let Some((round, it)) = files::plugged(nova, self.thing).filter(|it| self.round != Some(it.0)) else { return };
        let first = self.round.replace(round).is_none() && !self.placed && !self.had;
        self.hand.read.set(true);
        let Some(theirs) = it.it.downcast_ref::<Snapshot>() else { return };
        // It was taken away while one draws: it comes back with the next stroke.
        if it.size == 0 && !first {
            return;
        }
        let lay = match &*self.hand.keeps.borrow() {
            Some(keeps) => keeps.takes(it.sum, theirs),
            None => return self.view.reset(doc, theirs.clone()),
        };
        let Some(lay) = lay else { return };
        self.hand.other.set(true);
        if first && self.hand.new.get().is_none() {
            self.hand.touched.take();
            return self.view.reset(doc, theirs.clone());
        }
        let change = differs(&lay, theirs);
        if !change.ops.is_empty() {
            strays::sees(doc, nova, self.thing, lay, theirs, &change);
            // Whose talk is beside it and at work, that one draws.
            let draws = asks::beside(nova, self.thing).and_then(|it| nova.desk.thing(it)).is_some_and(|it| it.busy());
            let new: Vec<Id> =
                change.ops.iter().filter_map(|it| if let Op::Put(it) = it { Some(it.id) } else { None }).collect();
            self.hand.comes.borrow_mut().takes(doc, &self.view, change);
            if draws {
                let all = Doc::new(self.hand.comes.borrow().whole(self.view.editor().doc().snapshot()));
                let new: Vec<_> = new.iter().map(|it| all.bounds(*it)).collect();
                if let Some(new) = around(&new) {
                    self.goes_along(doc, new);
                }
            } else {
                self.hand.comes.borrow_mut().ends(doc, &self.view);
            }
            // One of ours without it may be on its way.
            self.hand.drew(doc.now);
        }
    }

    /// All of it in the middle, and nothing larger than it is. An empty one lies so that no dot of its paper is cut off.
    /// When the room changes, all of it stays in sight if it was, and else the middle stays the middle.
    fn place(&mut self, doc: &mut Document) {
        let size = self.size(doc);
        if size.min_element() < 1.0 {
            return;
        }
        let (all, now) = (self.view.editor().doc().content(), sight::landing(doc, &self.view));
        if all.is_some() && self.round.is_none() {
            return;
        }
        let was = std::mem::replace(&mut self.laid, size);
        let camera = match all {
            Some(all) if !self.placed => in_sight(&all, size),
            _ if was == size => return,
            None => rests(Camera { origin: DVec2::ZERO, zoom: 1.0 }, size),
            Some(all) => {
                let middle = now.origin + was / now.zoom / 2.0;
                // Smaller only for who had all of it in sight, and would not any more.
                let half = (middle - DVec2::new(all.x, all.y)).max(DVec2::new(all.x + all.w, all.y + all.h) - middle);
                let fits = (size / 2.0 / half.max(DVec2::ONE)).min_element();
                let fits = fits.max(stencil_canvas::camera::MIN_ZOOM);
                let zoom = if sees(&all, &now, was) { now.zoom.min(fits) } else { now.zoom };
                Camera { origin: middle - size / zoom / 2.0, zoom }
            }
        };
        self.placed |= self.round.is_some();
        self.view.edit(doc, |it, _| it.set_camera(camera));
    }

    fn size(&self, doc: &Document) -> DVec2 {
        let size = doc.box_size(self.view.surface());
        DVec2::new(size.w.into(), size.h.into())
    }

    /// Somebody else drew this. All of it comes in sight, unless the person has the view for themselves just now.
    fn goes_along(&self, doc: &mut Document, new: DRect) {
        let theirs = self.hand.down.get() || self.hand.last.get().is_some_and(|it| doc.now - it < THEIRS);
        if !theirs && self.view.editor().editing().is_none() {
            self.glides(doc, new);
        }
    }

    /// No further than it has to, and smaller only when there is no room for it.
    fn glides(&self, doc: &mut Document, to: DRect) {
        let size = self.size(doc);
        if size.min_element() < 1.0 {
            return;
        }
        let was = sight::landing(doc, &self.view);
        let room = (size - DVec2::new(0.0, bar::FOOT)) / was.zoom;
        let (from, wide) = (DVec2::new(to.x, to.y), DVec2::new(to.w, to.h));
        let air = DVec2::splat(AIR / was.zoom).min((room - wide) / 2.0);
        if air.min_element() < 0.0 {
            return sight::goes(doc, &self.view, in_sight(&to, size));
        }
        let origin = was.origin.max(from + wide + air - room).min(from - air);
        if origin != was.origin {
            sight::goes(doc, &self.view, Camera { origin, ..was });
        }
    }

    /// One that nobody named is called after its first frame as one reads them, or else after the first words on it. Its file
    /// stays where it is: an agent may be at it.
    fn names_it(&self, doc: &mut Document, nova: &Nova) {
        let (thing, it) = (self.thing, self.view.editor());
        let Some(is) = nova.desk.thing(thing).filter(|_| self.hand.keeps.borrow().is_some()) else {
            return;
        };
        let Kind::Page { url, .. } = &is.kind else { return };
        if !PLUG.is().is_unnamed(&is.name) {
            return;
        }
        let first = frames::in_order(it.doc()).into_iter().find_map(|frame| words_on(it.doc(), frame.name?));
        let words = || {
            it.doc().paint_order().iter().find_map(|id| {
                goes_through(1);
                words_on(it.doc(), *id)
            })
        };
        if let Some(words) = first.or_else(words) {
            let url = url.clone();
            hand(doc, move |n| n.act(|d| d.went(thing, &url, &words)));
        }
    }

    /// What is chosen goes with the next message of the talk beside it, as it is called now.
    fn points(&mut self, doc: &mut Document, nova: &Nova) {
        let it = self.view.editor();
        if self.hand.keeps.borrow().is_none() || self.hand.down.get() || it.editing().is_some() {
            return;
        }
        let now = it.doc().revision();
        // Only a talk beside it asks what that is called.
        let named = asks::beside(nova, self.thing).is_some();
        if self.told.as_ref().is_some_and(|(was, ids, has)| *was == now && ids == it.selection() && *has == named) {
            return;
        }
        self.told = Some((now, it.selection().to_vec(), named));
        let (thing, chosen) = (self.thing, asks::One::of(&it, named));
        drop(it);
        hand(doc, move |n| asks::chose(n, thing, chosen));
    }

    /// The person pressed on what tells of these: they are chosen, and in sight. No hand has to draw them first.
    fn lights(&mut self, doc: &mut Document, nova: &Nova) {
        if self.round.is_none() || !self.placed {
            return;
        }
        let mut lit = nova.see::<Lit>().0.borrow_mut();
        let Some((at, all)) = lit.get(&self.thing) else { return };
        self.hand.comes.borrow_mut().ends(doc, &self.view);
        let (late, ids) = (nova.clock - at > SOON, all.iter().filter_map(|it| it.parse().ok()).collect::<Vec<Id>>());
        let there = {
            let it = self.view.editor();
            let there = ids.iter().filter(|id| it.doc().shape(**id).is_some());
            there.map(|id| it.doc().bounds(*id)).collect::<Vec<_>>()
        };
        if late || !there.is_empty() {
            lit.remove(&self.thing);
        }
        if let Some(all) = around(&there).filter(|_| !late) {
            self.view.edit(doc, |it, _| it.select(&ids));
            self.glides(doc, all);
        }
    }
}

#[cfg(test)]
thread_local! {
    static THROUGH: Cell<usize> = const { Cell::new(0) };
}

/// So many shapes are gone through here. What does that for each picture gets slow with the drawing, and a test counts it.
#[inline]
fn goes_through(shapes: usize) {
    #[cfg(test)]
    THROUGH.set(THROUGH.get() + shapes);
    let _ = shapes;
}

#[cfg(test)]
fn gone_through() -> usize {
    THROUGH.get()
}

/// The smallest place that has all of these.
fn around(all: &[DRect]) -> Option<DRect> {
    all.iter().copied().reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        DRect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
    })
}

/// The camera that has all of it in sight, over the bar. A wide one is as wide as the pane: from there each px counts.
fn in_sight(all: &DRect, size: DVec2) -> Camera {
    let over = DVec2::new(0.0, bar::corners(size.x));
    let room = size - over - DVec2::new(0.0, bar::FOOT);
    let fits = (room - 2.0 * DVec2::new(frames::SIDE, AIR)).max(DVec2::splat(1.0));
    let zoom = (fits / DVec2::new(all.w, all.h).max(DVec2::ONE)).min_element();
    let zoom = zoom.clamp(stencil_canvas::camera::MIN_ZOOM, 1.0);
    let middle = DVec2::new(all.x + all.w / 2.0, all.y + all.h / 2.0);
    Camera { origin: middle - (over + room / 2.0) / zoom, zoom }
}

fn sees(all: &DRect, camera: &Camera, size: DVec2) -> bool {
    let it = camera.visible(size);
    all.x >= it.x && all.y >= it.y && all.x + all.w <= it.x + it.w && all.y + all.h <= it.y + it.h
}

/// The first dot of the paper from each edge. It is as far from the one as from the other, and never close.
fn dots(size: DVec2, step: f64) -> DVec2 {
    let half = size.rem_euclid(DVec2::splat(step)) / 2.0;
    let of = |half: f64| if half < step / 4.0 { half + step / 2.0 } else { half };
    DVec2::new(of(half.x), of(half.y))
}

/// The same place, less than one dot away.
fn rests(it: Camera, size: DVec2) -> Camera {
    let step = PAPER_SPACING * it.zoom;
    let off = dots(size, step) + it.origin * it.zoom;
    let off = off - (off / step).round() * step;
    Camera { origin: it.origin - off / it.zoom, ..it }
}

/// What they changed, shape by shape. What only we have changed since stays as it is.
fn differs(was: &Snapshot, is: &Snapshot) -> Change {
    goes_through(was.shapes.len() + is.shapes.len());
    let before: HashMap<Id, _> = was.shapes.iter().map(|it| (it.id, it)).collect();
    let now: HashSet<Id> = is.shapes.iter().map(|it| it.id).collect();
    let pictures = is.assets.iter().filter(|it| !was.assets.iter().any(|was| was.id == it.id));
    let mut ops: Vec<_> = pictures.cloned().map(Op::PutAsset).collect();
    ops.extend(is.shapes.iter().filter(|it| before.get(&it.id) != Some(it)).cloned().map(Op::Put));
    ops.extend(was.shapes.iter().filter(|it| !now.contains(&it.id)).map(|it| Op::Remove(it.id)));
    ops.extend((was.meta != is.meta).then_some(Op::Meta(is.meta)));
    Change { ops }
}

impl Area for Canvas {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, _: &News) {
        if self
            .hand
            .keeps
            .borrow()
            .as_ref()
            .zip(files::path(nova, self.thing))
            .is_some_and(|(keeps, path)| keeps.lies(path))
        {
            self.hand.gave.take();
            self.hand.drew(doc.now);
        }
        self.takes(doc, nova);
        self.bar.draw(doc, nova, self.thing, &self.view, &self.hand, self.hand.comes.borrow().hand());
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let due = self.hand.new.get().map(|(first, last)| (last + RESTS).min(first + MOST));
        if due.is_some_and(|due| doc.now >= due) {
            self.hand.gives(&self.view);
        }
        if let Some((places, points)) = nova.see::<Visits>().0.borrow_mut().remove(&self.thing) {
            if let Some(new) = around(&places) {
                self.goes_along(doc, new);
            }
            self.hand.comes.borrow_mut().visits(
                doc.now,
                places.iter().map(|it| DVec2::new(it.x + it.w, it.y + it.h)).collect(),
                points,
            );
        }
        self.lights(doc, nova);
        let comes = self.hand.comes.borrow_mut().beat(doc, &self.view);
        frames::rests(doc, &self.view, &self.hand);
        sight::flies(doc, &self.view);
        let came = self.hand.comes.borrow_mut().came();
        if self.hand.other.take() || !came.is_empty() {
            self.hand.touches(came);
            let new = self.hand.touched.replace(Some(HashSet::new()));
            colors::reads(doc, &self.view, new.as_ref());
            let led = new.as_ref().map(|new| {
                let it = self.view.editor();
                settle::follows(it.doc(), &mut agent::Letters(&mut doc.fonts), new)
            });
            if let Some(ops) = led.filter(|it| !it.is_empty()) {
                self.view.receive(doc, &Change { ops });
            }
            frames::knows(self.view.editor().doc(), &self.hand, new.as_ref());
            self.names |= has_words(self.view.editor().doc(), new.as_ref());
            self.untidy = true;
        }
        // Half a frame is none that has to be mended.
        if self.untidy && !self.hand.comes.borrow().is_under_way() {
            self.untidy = false;
            if frames::tidies(doc, &self.view, &self.hand) {
                self.hand.drew(doc.now);
            }
        }
        self.points(doc, nova);
        let at = (self.thing, self.over);
        // Before its file is read nothing is on it, and no change would fit.
        if self.round.is_some()
            && let Some(new) = sketch::draw(doc, nova, at, &self.view, &self.hand, &mut self.sketch)
        {
            self.goes_along(doc, new);
        }
        sketch::follows(doc, nova, self.thing, &self.view, &self.hand);
        // Not in the middle of a word.
        if self.names && self.view.editor().editing().is_none() {
            self.names = false;
            self.names_it(doc, nova);
        }
        self.bar.draw(doc, nova, self.thing, &self.view, &self.hand, self.hand.comes.borrow().hand());
        let next = self.hand.new.get().and(due);
        next.into_iter().chain(comes).chain(self.bar.due()).reduce(f64::min).map(|it| it / 1000.0)
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        self.view.sync_view(doc);
        self.place(doc);
    }

    fn leaves(&mut self, doc: &mut Document, nova: &Nova) {
        // What was chosen on it goes along no more.
        hand(doc, |n| _ = n.my::<asks::Chosen>());
        if self.hand.keeps.borrow().is_none() {
            return;
        }
        nova.see::<Open>().0.borrow_mut().retain(|it| !Rc::ptr_eq(&it.0, &self.hand));
        // Words that one still types are done, else they would be open in a field that nobody sees.
        if self.view.edit(doc, |it, _| it.editing().is_some() && it.key_down(&Key::Escape, Default::default())) {
            // The kit says so only later, and then nobody is here.
            self.hand.drew(doc.now);
        }
        self.hand.comes.borrow_mut().ends(doc, &self.view);
        self.hand.gives_last(&self.view);
        self.hand.hurries(&self.view);
        let keeps = self.hand.keeps.take().filter(|it| nova.desk.needs_page(self.thing) || it.ends());
        let Some(keeps) = keeps else { return };
        let empty = Editor::new(Snapshot::default(), 0);
        let editor = self.view.edit(doc, |it, _| std::mem::replace(it, empty));
        nova.see::<Away>().0.borrow_mut().insert(self.thing, (editor, keeps));
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.hand.gives_last(&self.view);
        self.hand.keeps.take();
    }
}

/// What a drawing can be called after.
fn words_on(doc: &Doc, id: Id) -> Option<String> {
    let words = nova_model::called(doc.shape(id)?.kind.text()?);
    Some(words).filter(|it| !it.is_empty() && !nova_model::plugs::canvas::is_unnamed(it))
}

/// Whether there may be other words on it than before.
fn has_words(doc: &Doc, new: Option<&HashSet<Id>>) -> bool {
    new.is_none_or(|new| new.iter().any(|id| words_on(doc, *id).is_some()))
}

/// The one that has the keyboard and writes no words.
fn front(doc: &Document) -> Option<CanvasView> {
    let at = doc.focused().filter(|it| !doc.matches(*it, "textarea, input"))?;
    doc.inclusive_ancestors(at).find_map(|it| CanvasView::from_node(doc, it))
}

fn by_name(doc: &Document, thing: ThingId) -> Option<CanvasView> {
    let at = doc.get_element_by_id(&body_id(thing))?;
    doc.inclusive_ancestors(at).find_map(|it| CanvasView::from_node(doc, it))
}

fn hand_of(doc: &Document, view: &CanvasView) -> Option<Rc<Hand>> {
    doc.inclusive_ancestors(view.root()).find_map(|it| doc.state::<Rc<Hand>>(it).cloned())
}

/// One may draw on it: it is on this computer, and no change that is proposed stands over it. Else one only looks.
fn may(doc: &Document, view: &CanvasView) -> bool {
    hand_of(doc, view).is_some_and(|it| it.keeps.borrow().is_some() && it.sketch.get().is_none())
}

fn listen(doc: &mut Document, thing: ThingId, place: NodeId, view: &CanvasView, hand_: &Rc<Hand>, here: bool) {
    doc.set_state(place, hand_.clone());
    let its = view.clone();
    doc.on_capture_event(
        place,
        EventKind::KeyDown,
        move |doc, ev| if here { key(doc, ev, &its) } else { only_window(doc, ev) },
    );
    for kind in [
        EventKind::PointerDown,
        EventKind::PointerUp,
        EventKind::Wheel,
        EventKind::Magnify,
        EventKind::KeyDown,
        EventKind::Input,
    ] {
        let its = hand_.clone();
        doc.on_capture_event(place, kind, move |doc, _| its.last.set(Some(doc.now)));
    }
    // A letter that means nothing here is no word for a talk either.
    doc.on_event(place, EventKind::KeyDown, |_, ev| {
        if matches!(ev.key, Some(Key::Char(_))) && !ev.mods.primary && !ev.mods.secondary {
            ev.stop();
        }
    });
    for kind in [EventKind::PointerDown, EventKind::PointerUp, EventKind::PointerCancel, EventKind::LostPointerCapture]
    {
        let (its, view) = (hand_.clone(), view.clone());
        doc.on_capture_event(place, kind, move |doc, ev| {
            its.down.set(ev.kind == EventKind::PointerDown);
            // The kit lays the tool away in the middle of the stroke.
            let draws = its.down.get() && bar::draws(view.editor().tool());
            if its.draws.replace(draws) {
                its.drawn.set(Some(doc.now));
            }
            // On another computer one only looks.
            if !here && ev.kind == EventKind::PointerDown && ev.button == stencil_ui::PointerButton::Secondary {
                taken(ev);
            }
            doc.mark_paint(place);
        });
    }
    for kind in [EventKind::PointerDown, EventKind::PointerMove, EventKind::PointerUp] {
        let (its, view) = (hand_.clone(), view.clone());
        doc.on_capture_event(place, kind, move |doc, ev| {
            let first = ev.button == stencil_ui::PointerButton::Primary;
            // A press beside the list only shuts it.
            if kind == EventKind::PointerDown && list::shows(doc, &view, false) {
                return taken(ev);
            }
            frames::on_name(doc, &view, &its, ev);
            match kind {
                EventKind::PointerDown if here && first => frames::down(doc, &view, &its, ev),
                EventKind::PointerMove if here => frames::moves(doc, &view, &its),
                EventKind::PointerUp if here && first => frames::up(doc, &view, &its, ev),
                _ => {}
            }
        });
    }
    let its = view.clone();
    doc.on_capture_event(place, EventKind::Drop, move |doc, ev| drops(doc, (thing, &its), ev, here));
    let (its, view) = (hand_.clone(), view.clone());
    doc.on_action::<CanvasEvent>(place, move |doc, event| {
        match event.clone() {
            CanvasEvent::Changed(all) if here => {
                all.iter().for_each(|it| its.changed(it));
                its.drew(doc.now);
            }
            CanvasEvent::Menu { x, y, facts } if here && its.sketch.get().is_none() => {
                out::menu(doc, thing, Under::Point(x, y), &facts)
            }
            CanvasEvent::CopyAs(format) => out::copies_as(doc, &view, format),
            CanvasEvent::Export(format) => out::saves_as(doc, &view, thing, format),
            CanvasEvent::Copied(clip) => copies(doc, clip),
            CanvasEvent::Paste { at } if here => pastes(doc, thing, at),
            CanvasEvent::PickImage { at } if here => hand(doc, move |n| picks(n, thing, at)),
            _ => {}
        }
        true
    });
}

/// The kit takes the pictures of what is let go over it and says nothing of the rest.
fn drops(doc: &mut Document, (thing, view): (ThingId, &CanvasView), ev: &mut Event, here: bool) {
    if hand_of(doc, view).is_some_and(|it| it.sketch.get().is_some()) {
        doc.remove_class(view.root(), "drop");
        hand(doc, move |n| n.tell_at(thing, "Apply or discard the suggested change first"));
        return taken(ev);
    }
    frames::shuts(doc, view);
    let mut says = (!here).then(|| "You can only edit this on the computer it's on".to_owned());
    let mut lands = here;
    if let Some(data) = ev.data.as_mut().filter(|it| here && !it.files.is_empty()) {
        let (pictures, others): (Vec<_>, Vec<_>) =
            std::mem::take(&mut data.files).into_iter().partition(|it| is_picture(it));
        data.files = pictures;
        lands = !data.files.is_empty() || !data.blobs.is_empty();
        says = others.first().map(|it| {
            let name = nova_model::clip(&it.file_name().unwrap_or_default().to_string_lossy(), 40);
            let who = match others.len() {
                1 => format!("\u{201c}{name}\u{201d} isn't an image"),
                n => format!("\u{201c}{name}\u{201d} and {} more aren't images", n - 1),
            };
            format!("{who}. You can add images and text to a drawing.")
        });
    }
    if let Some(says) = says {
        hand(doc, move |n| n.tell_at(thing, says));
    }
    if !lands {
        doc.remove_class(view.root(), "drop");
        taken(ev);
    }
}

fn is_picture(path: &std::path::Path) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    // Of these the kit reads more than what they begin with.
    if ["svg", "bmp", "tif", "tiff"].contains(&end.as_str()) {
        return path.is_file();
    }
    // Any other file may be large.
    let begins = PICTURES.contains(&end.as_str()) || path.metadata().is_ok_and(|it| it.len() < 32 << 20);
    begins && std::fs::read(path).is_ok_and(|it| Asset::image(it).is_some())
}

/// The keys of the window stay those of the window. What is left is for drawing.
fn key(doc: &mut Document, ev: &mut Event, view: &CanvasView) {
    let Some(key) = ev.key.filter(|_| doc.closest(ev.target, "textarea, input").is_none()) else { return };
    only_window(doc, ev);
    if ev.is_prevented() {
        return;
    }
    let bare = !ev.mods.primary && !ev.mods.secondary && !ev.mods.alt;
    if matches!(key, Key::PageDown | Key::PageUp) && bare && !ev.mods.shift {
        if frames::next(doc, view, key == Key::PageUp) {
            taken(ev);
        }
        return;
    }
    if hand_of(doc, view).is_some_and(|it| it.sketch.get().is_some()) {
        use Command::{ZoomIn, ZoomOut, ZoomReset, ZoomToFit};
        if let Some(it @ (ZoomIn | ZoomOut | ZoomReset | ZoomToFit)) = Command::from_key(&key, ev.mods) {
            frames::runs(doc, view, MenuCommand::Run(it));
        }
        return taken(ev);
    }
    let did = match key {
        Key::Char('?') if bare => {
            list::turns(doc, view);
            true
        }
        Key::Escape => list::shows(doc, view, false) || frames::key(doc, view, ev),
        Key::Char('f') if bare && !ev.mods.shift => frames::tool(doc, view),
        // The pen of Excalidraw. The kit has a tool there that nobody finds in the bar.
        Key::Char('p') if bare && !ev.mods.shift => {
            frames::takes(doc, view, false, Command::Tool(Tool::Draw));
            true
        }
        _ => frames::key(doc, view, ev),
    };
    if did {
        return taken(ev);
    }
    let plain = ev.mods.primary && !ev.mods.shift && !ev.mods.alt && !ev.mods.secondary;
    let clip = match key {
        Key::Char('c' | 'C') if plain => Some(MenuCommand::Copy),
        Key::Char('x' | 'X') if plain => Some(MenuCommand::Cut),
        Key::Char('c' | 'C') if ev.mods.primary && ev.mods.shift && !ev.mods.alt && !ev.mods.secondary => {
            Some(MenuCommand::CopyAs(ImageFormat::Png))
        }
        _ => None,
    };
    // People use both. On a Mac it is that one already.
    let again = !cfg!(target_os = "macos") && ev.mods.primary && ev.mods.shift && !ev.mods.alt;
    if again && matches!(key, Key::Char('z' | 'Z')) {
        frames::runs(doc, view, MenuCommand::Run(Command::Redo));
        return taken(ev);
    }
    let did = match clip {
        Some(clip) => frames::runs(doc, view, clip),
        None => Command::from_key(&key, ev.mods).is_some_and(|it| match it {
            Command::Tool(_) => frames::takes(doc, view, false, it),
            it => frames::runs(doc, view, MenuCommand::Run(it)),
        }),
    };
    if did {
        taken(ev);
    }
}

fn only_window(doc: &mut Document, ev: &mut Event) {
    let name = ev.key.and_then(|key| keys::desk_key(key, ev.mods, false));
    if let Some(name) = name.filter(|it| nova_desk::command(*it).is_some_and(|it| it != Asks::Escape)) {
        taken(ev);
        hand(doc, move |n| keys::does(n, name));
    }
}

fn copies(doc: &mut Document, clip: Clip) {
    let data = ClipboardData { text: clip.text, custom: vec![(CLIP_TYPE.into(), clip.data)], ..Default::default() };
    hand(doc, move |n| n.copy_data(data));
}

fn paste(doc: &mut Document, clipboard: &dyn Clipboard) -> bool {
    let Some(view) = front(doc) else { return false };
    if !may(doc, &view) {
        return true;
    }
    frames::shuts(doc, &view);
    match clipboard.detach() {
        // Who copied may answer slowly, so nobody waits for them.
        Some(reader) => {
            let root = view.root();
            read_clipboard(doc, root, reader, whole, move |doc, all| _ = view.paste_board(doc, &all, None, false));
        }
        None => _ = view.paste_board(doc, clipboard, None, false),
    }
    true
}

fn whole(from: &dyn Clipboard) -> ClipboardData {
    let types: Vec<_> = from.types().into_iter().filter(|it| view::reads(it)).collect();
    let types: Vec<_> = types.iter().map(String::as_str).collect();
    ClipboardData { custom: from.flavors(&types), ..from.data() }
}

/// From the menu, where the pointer was.
fn pastes(doc: &mut Document, thing: ThingId, at: Option<DVec2>) {
    hand(doc, move |n| {
        let post = n.post();
        n.system(move |host| {
            let Some(reader) = host.detach() else { return };
            std::thread::spawn(move || {
                let all = whole(&*reader);
                post.send(move |n| {
                    n.later(move |doc, _| {
                        if let Some(view) = by_name(doc, thing) {
                            frames::shuts(doc, &view);
                            view.paste_board(doc, &all, at, false);
                        }
                    });
                });
            });
        });
    });
}

fn picks(nova: &mut Nova, thing: ThingId, at: DVec2) {
    let ends = PICTURES.map(String::from).to_vec();
    let filters = vec![FileFilter { name: "Images".into(), extensions: ends }];
    nova.choose(OpenDialog { multiple: true, filters, ..OpenDialog::default() }, move |n, all| {
        let post = n.post();
        std::thread::spawn(move || {
            let all: Vec<_> = all.iter().filter_map(|it| std::fs::read(it).ok()).collect();
            post.send(move |n| {
                n.later(move |doc, _| {
                    if let Some(view) = by_name(doc, thing) {
                        frames::shuts(doc, &view);
                        view.paste_images(doc, all, Some(at));
                    }
                });
            });
        });
    });
}
