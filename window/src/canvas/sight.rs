//! What one sees of a drawing. The kit paints a document as it is, and a text there has one size at every distance. So it gets
//! two of Nova's own to paint, made of the real one as far as that is in sight: as it is close up, and as it is from afar
//! (`names`). The one lies over the other, whole and opaque, and between them only the light of the upper one changes. The
//! names of frames lie over both, and none is too small to read.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use stencil_canvas::camera::Camera;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Editor, Measure};
use stencil_canvas::geom::{self, DRect};
use stencil_canvas::model::{Change, Id, Kind, Look, Op, Shape, Snapshot, TextStyle};
use stencil_canvas::render::{self, Renderer};
use stencil_canvas::text::{TextLayout, layout};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::css::Scheme;
use stencil_ui::style::font_smoothing;
use stencil_ui::text::GlyphMask;
use stencil_ui::{Document, NodeId, PaintCx, Painted, gfx, ui};

use super::agent::Letters;
use super::frames::Frame;
use super::names::{self, Laid, Widths};
use super::room::cover;
use super::{frames, hand_of, in_sight, reads, settle};
use crate::rove::{LANDS, SLIDES};

/// Words that are lower than this, in px, nobody reads: then one sees names. What is about them goes a little later than it
/// came, or it would come and go under a hand that is not quite still.
const READS: f64 = reads::LEAST;
const GOES: f64 = 8.4;
/// So many shapes are made for the other way to see it in one picture. What one sees already never waits.
const AT_ONCE: usize = 150;
/// So little light nobody sees. With none at all nothing is painted, and nothing would be ready.
const UNSEEN: f32 = 0.004;
/// No name of a frame is lower, in px, or nearer to its line. From afar it is higher where its frame has room for that: a part
/// is called before what is in it. In a frame that is narrower or lower than this it has no place.
const NAME: f64 = 14.0;
const AFAR: f64 = 18.0;
const OVER: f64 = 4.0;
const NARROW: DVec2 = DVec2::new(56.0, 24.0);
/// Where a name ends that has no room its last letters fade, over so much of it.
const FADES: f64 = 24.0;

/// What is in sight, and a little around it.
#[derive(Default)]
struct Seen {
    /// The state of the drawing that was looked at, and what the editor draws something around.
    of: Option<(u64, Vec<Id>)>,
    round: u64,
    area: DRect,
    ids: Vec<Id>,
    frames: Vec<Frame>,
    /// How high the words in most boxes are.
    letters: f64,
}

impl Seen {
    fn looks(&mut self, it: &Editor, size: DVec2, landing: &Camera) {
        let (doc, over) = (it.doc(), it.overlay());
        let (now, then) = (it.camera().visible(size), landing.visible(size));
        let around = over.selected.iter().chain(&over.targets).chain(&over.hover).copied().collect::<Vec<_>>();
        let of = (doc.revision(), around);
        let both = now.union(&then);
        if self.of.as_ref() == Some(&of) && self.area.contains_rect(&both) && both.w * 4.0 > self.area.w {
            return;
        }
        let air = DVec2::new(both.w, both.h) / 4.0;
        self.area = DRect::new(both.x - air.x, both.y - air.y, both.w + 2.0 * air.x, both.h + 2.0 * air.y);
        self.ids.clear();
        doc.query(self.area, &mut self.ids);
        self.ids.extend(of.1.iter().flat_map(|it| settle::leaves(doc, *it)));
        super::goes_through(self.ids.len());
        // Of a box that is only partly in sight its frame may not be in sight at all.
        let is_box = |id: &Id| doc.shape(*id).is_some_and(|it| names::label(&it.kind).is_some());
        let middles = self.ids.iter().filter(|it| is_box(it)).map(|it| doc.bounds(*it).center());
        let mut under = vec![];
        for at in middles.filter(|it| !self.area.contains(*it)) {
            doc.query(DRect::from_center_size(at, DVec2::ONE.into()), &mut under);
        }
        let all = self.ids.iter().chain(&under).filter(|it| doc.parent(**it).is_some());
        let groups: HashSet<_> = all.map(|it| frames::root(doc, *it)).collect();
        self.frames = groups.into_iter().filter_map(|it| frames::of(doc, it)).collect();
        // Of two that lie on each other the upper one comes last.
        self.frames.sort_by_cached_key(|it| (doc.shape(it.id).map(|it| it.index.clone()), it.id));
        let mut high: Vec<_> =
            self.ids.iter().filter_map(|it| names::letters(names::label(&doc.shape(*it)?.kind)?)).collect();
        let middle = high.len() / 2;
        self.letters =
            if high.is_empty() { 0.0 } else { f64::from(*high.select_nth_unstable_by(middle, f32::total_cmp).1) };
        (self.of, self.round) = (Some(of), self.round + 1);
    }
}

/// What the look of a box from afar hangs on besides itself: where the first thing begins that lies on it, and how large all
/// names on its frame are.
type Around = (Option<f64>, Option<f32>);

/// One of the two ways to see it.
struct Side {
    far: bool,
    doc: Doc,
    paints: Renderer,
    /// Of each shape what it was made of: its state, and what is around it.
    has: HashMap<Id, (u64, Around)>,
    /// How large the name in a box can be, for as long as that stays as it is.
    sizes: HashMap<Id, (u64, Option<[f32; 2]>)>,
    /// How the words lie in a box, for as long as it stays that box.
    laid: HashMap<Id, (Kind, Laid)>,
    widths: Widths,
    /// The last look at what is in sight of which it has all.
    round: u64,
    /// So many pictures come before all of it can be seen: the kit reads one photo for each.
    late: usize,
}

impl Side {
    fn new(far: bool) -> Self {
        Self {
            far,
            doc: Doc::new(Snapshot::default()),
            paints: Renderer::new(),
            has: HashMap::new(),
            sizes: HashMap::new(),
            laid: HashMap::new(),
            widths: Widths::default(),
            round: 0,
            late: 0,
        }
    }

    /// What came since the last picture it has in the next one.
    fn is_ready(&self, seen: &Seen) -> bool {
        self.round > 0 && self.round + 1 >= seen.round && self.late == 0
    }

    /// What is in sight as it is now, but not more than `most` that is new at once.
    fn takes(&mut self, all: &Doc, seen: &Seen, mut most: usize, m: &mut dyn Measure) {
        if self.round == seen.round {
            return;
        }
        let mut ops = vec![];
        if self.doc.meta() != all.meta() {
            if self.doc.meta().look != all.meta().look {
                *self = Self::new(self.far);
            }
            ops.push(Op::Meta(*all.meta()));
        }
        // What lay there, and is not there any more or elsewhere.
        let mut lay = vec![];
        self.doc.query(seen.area, &mut lay);
        lay.retain(|it| self.has.get(it).is_some_and(|had| had.0 != all.version(*it)));
        let mut whole = true;
        let around = if self.far { self.around(all, &seen.frames, m) } else { HashMap::new() };
        for id in seen.ids.iter().copied().chain(lay) {
            for id in std::iter::successors(Some(id), |it| all.parent(*it)) {
                // How large a name is from afar hangs on what lies on its box, and that may have come from anywhere.
                let alone = || (all.shape(id).filter(|_| self.far).and_then(|it| first_on(all, it)), None);
                let is = (all.version(id), around.get(&id).copied().unwrap_or_else(alone));
                if self.has.get(&id).copied().unwrap_or_default() == is {
                    continue;
                }
                if most == 0 {
                    whole = false;
                    continue;
                }
                most -= 1;
                self.puts(all, id, is, &mut ops, m);
            }
        }
        if !ops.is_empty() {
            self.doc.apply(&Change { ops });
        }
        if whole {
            self.round = seen.round;
        }
    }

    /// What is around the boxes on these frames, also around those that are not in sight: the names of the others are as large.
    fn around(&mut self, all: &Doc, frames: &[Frame], m: &mut dyn Measure) -> HashMap<Id, Around> {
        let (mut around, mut on): (HashMap<Id, Around>, HashMap<Id, Vec<Id>>) = Default::default();
        let mut its = vec![];
        frames.iter().for_each(|it| all.query(it.lies, &mut its));
        its.sort_unstable();
        its.dedup();
        self.sizes.retain(|it, _| all.shape(*it).is_some());
        for id in its {
            let Some(it) = all.shape(id).filter(|it| names::label(&it.kind).is_some_and(|it| !it.text.is_empty()))
            else {
                continue;
            };
            if let Some(frame) = frames::home(all, frames, id) {
                around.insert(id, (first_on(all, it), None));
                on.entry(frame.id).or_default().push(id);
            }
        }
        for its in on.values() {
            let sizes = its.iter().filter_map(|id| {
                let is = all.version(*id);
                if self.sizes.get(id).is_none_or(|it| it.0 != is) {
                    let size = names::sizes(all.shape(*id)?, all.meta().look, &mut self.widths, m);
                    self.sizes.insert(*id, (is, size));
                }
                self.sizes[id].1
            });
            let alike = names::alike(&sizes.collect::<Vec<_>>());
            for id in its {
                around.entry(*id).and_modify(|it| it.1 = alike);
            }
        }
        around
    }

    fn puts(&mut self, all: &Doc, id: Id, is: (u64, Around), ops: &mut Vec<Op>, m: &mut dyn Measure) {
        let (was, look) = (self.laid.remove(&id), all.meta().look);
        let had = was.is_some();
        let Some(it) = all.shape(id) else {
            self.has.remove(&id);
            ops.push(Op::Remove(id));
            ops.extend(names::texts(id).into_iter().filter(|_| had).map(Op::Remove));
            return;
        };
        self.has.insert(id, is);
        if let Kind::Image(image) = &it.kind
            && self.doc.asset(image.asset).is_none()
        {
            ops.extend(all.asset(image.asset).cloned().map(Op::PutAsset));
            self.late += 1;
        }
        let its = if self.far {
            names::far(it, is.1, look, &mut self.widths, m).map_or_else(|| vec![it.clone()], |it| vec![it])
        } else {
            let laid = was.filter(|(kind, _)| *kind == it.kind).or_else(|| {
                let laid = names::near(&it.kind, geom::text_box(it)?, look, m)?;
                Some((it.kind.clone(), laid))
            });
            let its = laid.as_ref().map_or_else(|| vec![it.clone()], |laid| names::pieces(it, &laid.1));
            self.laid.extend(laid.map(|laid| (id, laid)));
            its
        };
        ops.extend(names::texts(id).into_iter().filter(|_| had && its.len() == 1).map(Op::Remove));
        ops.extend(its.into_iter().filter(|it| self.doc.shape(it.id) != Some(it)).map(Op::Put));
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>, it: &Editor, seen: &Seen, (is_seen, moves): (bool, bool)) {
        self.late = self.late.saturating_sub(1);
        self.takes(it.doc(), seen, if is_seen { usize::MAX } else { AT_ONCE }, &mut Letters(&mut *cx.fonts));
        let mut over = it.overlay().clone();
        for list in [&mut over.hidden, &mut over.faded] {
            let its: Vec<_> = list.iter().filter(|it| self.laid.contains_key(it)).copied().collect();
            list.extend(its.into_iter().flat_map(names::texts));
        }
        over.hidden.extend(seen.frames.iter().filter_map(|it| it.name));
        let dark = cx.style.scheme() == Scheme::Dark;
        let (camera, moving) = (it.camera(), moves || it.moving());
        let its = render::Frame { doc: &self.doc, camera, overlay: &over, dark, moving, dots: it.dots() };
        self.paints.paint(cx, &its);
    }
}

/// Where what lies on a box begins, from its top.
fn first_on(all: &Doc, it: &Shape) -> Option<f64> {
    names::label(&it.kind).filter(|it| !it.text.is_empty())?;
    let (is, depth, mut its) = (all.bounds(it.id), all.depth(it.id)?, vec![]);
    all.query(is, &mut its);
    let is_thing = |id: &Id| {
        let kind = all.shape(*id).map(|it| &it.kind);
        matches!(kind, Some(Kind::Geo(_) | Kind::Polygon(_) | Kind::Text(_) | Kind::Image(_)))
    };
    let on = its.into_iter().filter(|it| is_thing(it) && all.depth(*it) > Some(depth)).map(|it| all.bounds(it));
    on.filter(|it| cover(&is, it)).map(|it| it.y - is.y).reduce(f64::min)
}

/// On the way to another place, as the cards over the foot go: off at once, and softly to where it lands.
struct Flies {
    from: Camera,
    to: Camera,
    since: f64,
    /// Where it put the camera last. When that is elsewhere, somebody else has it.
    at: Camera,
}

impl Flies {
    /// All on the paper goes there on a straight line, and what is under one point of the pane all the way gets larger there.
    fn now(&self, now: f64) -> Camera {
        let part = f64::from(LANDS.evaluate(((now - self.since) / SLIDES).clamp(0.0, 1.0) as f32));
        let (from, by) = (self.from.zoom, self.to.zoom / self.from.zoom);
        let zoom = from * by.powf(part);
        let far = |zoom: f64| zoom.recip() - from.recip();
        let part = if by.ln().abs() < 1e-6 { part } else { far(zoom) / far(self.to.zoom) };
        Camera { origin: self.from.origin.lerp(self.to.origin, part), zoom }
    }
}

/// How a pane shows its drawing.
pub struct Sight {
    view: CanvasView,
    seen: Seen,
    near: Side,
    far: Side,
    /// It is from afar, or goes there. Nothing: there was no picture yet.
    is: Option<bool>,
    wants: bool,
    /// How much light the upper one has, and since when and from where that changes.
    light: f32,
    turns: Option<(f64, f32)>,
    words: HashMap<Id, (String, TextStyle, Look, TextLayout)>,
    /// The names of frames in this picture, and where they are in the pane, in px.
    names: Vec<(Frame, DRect)>,
    flies: Option<Flies>,
}

impl Sight {
    fn new(view: CanvasView) -> Self {
        Self {
            view,
            seen: Seen::default(),
            near: Side::new(false),
            far: Side::new(true),
            is: None,
            wants: false,
            light: 0.0,
            turns: None,
            words: HashMap::new(),
            names: vec![],
            flies: None,
        }
    }

    fn landing(&self, it: &Editor) -> Camera {
        self.flies.as_ref().map_or_else(|| it.landing(), |it| it.to)
    }

    /// Before each picture: how far one is from it, and how much of the way there is done.
    fn turns(&mut self, cx: &mut PaintCx<'_>, it: &Editor) {
        let landing = self.landing(it);
        if self.flies.is_some() {
            cx.request_frame();
        }
        self.seen.looks(it, DVec2::from(cx.content.raw().size().as_dsize()), &landing);
        let high = self.seen.letters * landing.zoom;
        // Where one flies to it looks the same whichever way one came.
        let stays = self.is == Some(false) && self.flies.is_none();
        self.wants = high > 0.0 && high < if stays { GOES } else { READS };
        // Without any words nothing goes over into anything, and what comes then is there at once.
        if high == 0.0 {
            (self.is, self.turns, self.light) = (None, None, 0.0);
            return;
        }
        let ready = self.turns.is_some() || if self.wants { &self.far } else { &self.near }.is_ready(&self.seen);
        match self.is {
            None => (self.is, self.light) = (Some(self.wants), f32::from(self.wants)),
            Some(is) if is != self.wants && ready => {
                (self.is, self.turns) = (Some(self.wants), Some((cx.now, self.light)));
            }
            Some(is) if is != self.wants => cx.request_frame(),
            Some(_) => {}
        }
        let Some((since, from)) = self.turns else { return };
        let (to, at) = (f32::from(self.is == Some(true)), ((cx.now - since) / SLIDES).clamp(0.0, 1.0) as f32);
        self.light = from + (to - from) * LANDS.evaluate(at);
        if at >= 1.0 || cx.doc.reduced_motion {
            (self.turns, self.light) = (None, to);
        } else {
            cx.request_frame();
        }
    }

    fn lower(&mut self, cx: &mut PaintCx<'_>) {
        let view = self.view.clone();
        let it = view.editor();
        self.turns(cx, &it);
        if self.light < 1.0 || !self.wants {
            self.near.paint(cx, &it, &self.seen, (self.light < 1.0, self.flies.is_some()));
        }
    }

    fn upper(&mut self, cx: &mut PaintCx<'_>) {
        let view = self.view.clone();
        let it = view.editor();
        if self.light > 0.0 || self.wants {
            let content = cx.content.raw();
            let (opacity, raster_scale) = (self.light.max(UNSEEN), Some(cx.scale));
            if opacity < 1.0 {
                cx.scene.push_layer(gfx::Layer { opacity, raster_scale, ..gfx::Layer::new(content) });
            }
            self.far.paint(cx, &it, &self.seen, (self.light > 0.0, self.flies.is_some()));
            if opacity < 1.0 {
                cx.scene.pop_layer();
            }
        }
        self.names(cx, &it);
    }

    fn names(&mut self, cx: &mut PaintCx<'_>, it: &Editor) {
        let (all, camera, look) = (it.doc(), it.camera(), it.doc().meta().look);
        let (content, smoothing) = (cx.content.raw(), font_smoothing(cx.style));
        let theme = if self.light > 0.0 { &self.far } else { &self.near }.paints.theme();
        self.names.clear();
        self.words.retain(|id, _| all.shape(*id).is_some());
        cx.scene.push_clip(content, gfx::Radii::ZERO);
        for frame in &self.seen.frames {
            // One that is written now stands in its field.
            let name = frame.name.filter(|name| !it.overlay().hidden.contains(name));
            let Some((id, words)) = name.and_then(|id| Some((id, all.shape(id)?))) else { continue };
            let Kind::Text(text) = &words.kind else { continue };
            let wide = DVec2::new(frame.lies.w, frame.lies.h) * camera.zoom;
            if wide.cmplt(NARROW).any() {
                continue;
            }
            let has = self.words.get(&id).is_some_and(|it| it.0 == text.text && it.1 == text.style && it.2 == look);
            if !has {
                let laid = layout(cx.fonts, &text.text, &text.style, look, None);
                self.words.insert(id, (text.text.clone(), text.style, look, laid));
            }
            let laid = &self.words[&id].3;
            let high = |least: f64| camera.zoom.max(least / f64::from(text.style.size));
            let far = high(AFAR).min(wide.x / laid.width.max(1.0)).max(high(NAME));
            let units = high(NAME) + (far - high(NAME)) * f64::from(self.light);
            let at = camera.to_view(DVec2::new(frame.lies.x, frame.lies.y));
            let at = at - DVec2::new(0.0, laid.height * units + (frames::OVER * camera.zoom).max(OVER));
            self.names.push((*frame, DRect::new(at.x, at.y, (laid.width * units).min(wide.x), laid.height * units)));
            let light = words.opacity * all.shape(frame.id).map_or(1.0, |it| it.opacity);
            let ink = theme.ink(text.style.color);
            let (mask, mut glyphs) = (GlyphMask::new(smoothing, ink.to_rgba8().rgb()), vec![]);
            let from = content.origin().as_dvec2() + at;
            laid.glyphs(cx.fonts, from, laid.width, units, cx.scale, mask, &mut glyphs);
            let ends = if laid.width * units > wide.x { from.x + wide.x } else { f64::INFINITY };
            let (whole, fades): (Vec<_>, Vec<_>) = glyphs.into_iter().partition(|it| f64::from(it.x) < ends - FADES);
            cx.scene.glyphs(&whole, &gfx::Paint::Solid(ink.with_alpha(ink.a() * light)));
            for one in fades {
                let left = ((ends - f64::from(one.x)) / FADES - 0.3).max(0.0) as f32;
                cx.scene.glyphs(&[one], &gfx::Paint::Solid(ink.with_alpha(ink.a() * light * left)));
            }
        }
        cx.scene.pop_clip();
    }
}

/// All of it, for who paints it elsewhere.
pub fn whole(all: &Doc, far: bool, m: &mut dyn Measure) -> Doc {
    let mut side = Side::new(far);
    let seen = Seen { ids: all.paint_order().to_vec(), frames: frames::all(all), round: 1, ..Seen::default() };
    side.takes(all, &seen, usize::MAX, m);
    side.doc
}

#[cfg(test)]
pub mod bakery;
#[cfg(test)]
mod tests;

struct Paper {
    sight: Rc<RefCell<Sight>>,
    upper: bool,
}

impl Painted for Paper {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let mut sight = self.sight.borrow_mut();
        if self.upper { sight.upper(cx) } else { sight.lower(cx) }
    }
}

/// From here on this view shows its drawing so.
pub fn shows(doc: &mut Document, view: &CanvasView) {
    let surface = view.surface();
    let [mut beats, mut lower, mut upper] = [NodeId::default(); 3];
    ui!(retain doc, surface =>
        <div class="canvas-seen" aria-hidden="true">
            <div ref={&mut beats} class="canvas-beats"></div>
            <div ref={&mut lower} class="canvas-seen"></div>
            <div ref={&mut upper} class="canvas-seen"></div>
        </div>
    );
    // The kit's painter also lets the time go on for what moves. It has no room now to paint in.
    doc.share_painted(surface, beats);
    doc.clear_painted(surface);
    let sight = Rc::new(RefCell::new(Sight::new(view.clone())));
    doc.set_painted(lower, Paper { sight: sight.clone(), upper: false });
    doc.set_painted(upper, Paper { sight: sight.clone(), upper: true });
    doc.set_state(surface, sight);
}

fn of(doc: &Document, view: &CanvasView) -> Option<Rc<RefCell<Sight>>> {
    doc.state::<Rc<RefCell<Sight>>>(view.surface()).cloned()
}

/// From here on it is on its way there.
pub fn goes(doc: &mut Document, view: &CanvasView, to: Camera) {
    let from = view.editor().camera();
    // Whatever moves it ends here.
    view.edit(doc, |it, _| it.set_camera(from));
    if let Some(it) = of(doc, view) {
        it.borrow_mut().flies = Some(Flies { from, to, since: doc.now, at: from });
    }
    doc.mark_paint(view.surface());
}

/// All of it, by the same way as one frame of it.
pub fn shows_all(doc: &mut Document, view: &CanvasView) -> bool {
    let seen = hand_of(doc, view).map_or_else(|| view.clone(), |it| it.seen(view));
    let Some(all) = ({ seen.editor().doc().content() }) else { return false };
    let size = view.editor().view();
    goes(doc, view, in_sight(&all, size));
    true
}

pub fn is_on_its_way(doc: &Document, view: &CanvasView) -> bool {
    of(doc, view).is_some_and(|it| it.borrow().flies.is_some())
}

/// Before each picture.
pub fn flies(doc: &mut Document, view: &CanvasView) {
    let Some(sight) = of(doc, view) else { return };
    let mut its = sight.borrow_mut();
    let Some(it) = &mut its.flies else { return };
    let theirs = { view.editor().camera() != it.at || view.editor().moving() };
    let over = doc.reduced_motion || doc.now - it.since >= SLIDES;
    it.at = if over { it.to } else { it.now(doc.now) };
    let at = it.at;
    if theirs || over {
        its.flies = None;
    }
    drop(its);
    if !theirs {
        view.edit(doc, |it, _| it.set_camera(at));
    }
}

/// Where it is, or will be in a moment.
pub fn landing(doc: &Document, view: &CanvasView) -> Camera {
    let its = of(doc, view);
    its.map_or_else(|| view.editor().landing(), |it| it.borrow().landing(&view.editor()))
}

/// The frame whose name one sees here, in px of the pane.
pub fn named(doc: &Document, view: &CanvasView, at: DVec2) -> Option<Frame> {
    let its = of(doc, view)?;
    let its = its.borrow();
    its.names.iter().rev().find(|it| it.1.contains_inclusive(at)).map(|it| it.0)
}
