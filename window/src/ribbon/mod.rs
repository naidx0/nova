//! The ribbon: many strands that lie loose at the left, come together before the middle and go on as one warm band, the same one
//! everywhere (decided 145). It begins behind the words that stand beside it.
//!
//! [`lies`] puts it into its place, as a node of its own that holds nothing else, so that what is kept of it goes with that
//! node. It is one line in its style: `background: paint(ribbon, "beside")`. Where words stand it goes: `"beside"` for a head, or so
//! many px above the lower edge, and `""` where no words are. `"head"` is a head that ends where its page does: there it leaves. The second word says how much of the ribbon is there. It cannot stand
//! in a sheet: the kit reads those while Nova is built, and knows no paint of ours there.
//!
//! It has no ground of its own. Its dark end is what it lies on, in every look and also on glass.
//!
//! It is drawn once and kept as a finished picture. At rest it asks for no frame. Its program is made beside the window when the
//! first one is there, and until then nothing of it is there.

pub mod numbers;

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Once};

use stencil_icons::{AnyIcon, IconSet};
use stencil_ui::css::{Property, Value};
use stencil_ui::{Document, NodeId, PaintCx, Plugin, gfx};

pub use numbers::Words;
use numbers::{Ask, record};

#[cfg(test)]
pub mod tests;

/// A head that is narrower has its words below, so many px above the lower edge.
const NARROW: (f64, f64) = (520.0, 64.0);
/// One that is lower has words from the left to the right.
const LOW: f64 = 100.0;
/// A window that is pulled larger draws it anew for each size. So long after the last one it is drawn finely, in ms.
const RESTS: f64 = 200.0;

/// The program for the graphics card. Who asks for it first makes it known, and the kit makes it beside the window then: that
/// takes 0.2 to 0.7 s (`what_the_first_ribbon_takes`). No start asks for it, or a Mac would make it before its first picture, and
/// Windows beside that one, which then came 7 to 15 ms later (`window/tests/starts.py`).
static KIND: LazyLock<gfx::PaintKind> = LazyLock::new(|| gfx::register_paint_beside(program()));

pub fn program() -> gfx::PaintDesc {
    gfx::PaintDesc { label: "nova ribbon", wgsl: Cow::Borrowed(include_str!("ribbon.wgsl")), encode: Some(encode) }
}

/// No graphics card draws, the processor does.
static SLOW: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Of the last few ribbons: how large each was, and since when.
    static SIZES: RefCell<Vec<(NodeId, [u32; 2], f64)>> = const { RefCell::new(vec![]) };
}

pub struct Ribbon;

impl Plugin for Ribbon {
    fn register() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            stencil_ui::register_paint_source("ribbon", paint);
        });
    }

    fn install(_: &mut Document) {}
}

/// Its program is wanted now: by whoever makes all of them ahead.
pub fn knows() {
    LazyLock::force(&KIND);
}

/// Whether it is there. Whoever asks wants it.
pub fn ready() -> bool {
    gfx::paint_ready(*KIND)
}

/// What draws the window, as the kit says when it opens it.
pub fn drawn_by(card: &gfx::GpuInfo) {
    SLOW.store(card.software, Relaxed);
}

/// It was there before its program. It begins to come when it hears of it, and not in a picture that finds it made: that one would
/// show all of it, and the next one its first light.
struct Waits;

/// The size that the picture of a ribbon was drawn for, and whether its place has another one just now.
#[derive(Clone, Copy)]
struct Drawn {
    wide: f32,
    high: f32,
    pulled: bool,
}

/// Lays the ribbon into `at`, a place that is as large as it is to be. It goes where these words stand.
#[allow(dead_code, reason = "what writes the finished shaders has no page")]
pub fn lies(doc: &mut Document, at: NodeId, words: Words) -> NodeId {
    grows(doc, at, words, 1.0)
}

/// The same, and only so much of it is there, from 0 to 1: strand after strand comes to it, and at 1 it is whole. It is drawn once
/// for each step, and between two of them nothing runs.
#[allow(dead_code, reason = "what writes the finished shaders has no page")]
pub fn grows(doc: &mut Document, at: NodeId, words: Words, whole: f64) -> NodeId {
    let it = stencil_ui::ui!(retain doc, at => <div class="pull"></div>);
    let style = format!("position: absolute; inset: 0; transform-origin: 0 0; {}", painted(words, whole));
    if doc.state::<String>(it) == Some(&style) {
        return it;
    }
    doc.set_style(it, style.as_str());
    doc.set_state(it, style);
    if !ready() {
        doc.set_state(it, Waits);
        // The kit wakes every window when it is made.
        doc.after_work_for(it, move |doc| {
            let is = ready();
            if is {
                doc.take_state::<Waits>(it);
                doc.toggle_class(it, "came", true);
                doc.mark_paint(it);
            }
            is
        });
    }
    doc.observe_size(at, move |doc, at, _| pulled(doc, at, it));
    it
}

/// The place has another size. Without a graphics card a drawing takes long, and over Remote Desktop it has to be sent: there the
/// picture that is there is stretched, until the last change is [`RESTS`] ago. Both have the solid glass, too.
fn pulled(doc: &mut Document, at: NodeId, it: NodeId) {
    let [wide, high] = size(doc, at);
    let keeps = (SLOW.load(Relaxed) || doc.reduced_transparency) && wide > 0.0 && high > 0.0;
    let was = doc.state_mut::<Drawn>(it).filter(|it| keeps && it.wide > 0.0 && it.high > 0.0);
    let Some(was) = was.filter(|it| it.pulled || [it.wide, it.high] != [wide, high]) else {
        return fits(doc, at, it);
    };
    was.pulled = true;
    let was = *was;
    let mut style = doc.style(it);
    style.text(Property::Width, &format!("{}px", was.wide));
    style.text(Property::Height, &format!("{}px", was.high));
    style.text(Property::Transform, &format!("scale({}, {})", wide / was.wide, high / was.high));
    doc.debounce(it, RESTS, move |doc| fits(doc, at, it));
}

/// It is drawn for the size that its place has now.
fn fits(doc: &mut Document, at: NodeId, it: NodeId) {
    let [wide, high] = size(doc, at);
    let was = doc.state::<Drawn>(it).is_some_and(|it| it.pulled);
    doc.set_state(it, Drawn { wide, high, pulled: false });
    if was {
        let mut style = doc.style(it);
        for what in [Property::Width, Property::Height, Property::Transform] {
            style.clear(what);
        }
    }
}

fn size(doc: &mut Document, at: NodeId) -> [f32; 2] {
    let (size, zoom) = (doc.box_size(at), doc.current_zoom(at));
    [size.w / zoom, size.h / zoom]
}

fn painted(words: Words, whole: f64) -> String {
    let words = match words {
        Words::Nowhere => "\"\"".into(),
        Words::Head => "\"head\"".into(),
        Words::Beside | Words::Over => "\"beside\"".into(),
        Words::Below(high) => high.to_string(),
    };
    format!("background: paint(ribbon, {words}, {})", whole.clamp(0.0, 1.0))
}

/// Lays a sign over a ribbon, with its shadow: 40 large on a card and 72 on one that invites. `at` lies in the place of the
/// ribbon, behind it. The middle of what one sees of the sign stands at 73% of the width, where the ribbon does, and so far down.
#[allow(dead_code, reason = "what writes the finished shaders has no page")]
pub fn floats(doc: &mut Document, at: NodeId, sign: impl IconSet, size: f32, down: f32) -> NodeId {
    let sign = sign.any();
    let place = floating(doc, at, size, down, middle(sign));
    use AnyIcon as Icon;
    stencil_ui::ui!(retain doc, place => <i:{sign}/>);
    place
}

/// The place for a sign that is no drawing of the set, as Nova's face. `off`: where the middle of what one sees of it lies, from
/// that of its box, which is 1 large.
pub fn floating(doc: &mut Document, at: NodeId, size: f32, down: f32, off: [f32; 2]) -> NodeId {
    let [x, y] = off.map(|it| size * (0.5 + it));
    let style = format!("--s: {size}px; left: calc(73% - {x}px); top: {}px", down - y);
    stencil_ui::ui!(retain doc, at => <i class="over-ribbon" style={style} aria-hidden="true"></i>)
}

/// Where the middle of what one sees of a sign lies, from that of its box, which is 1 large. A computer stands on its foot and the
/// arrow of a page hangs below it, so both lie lower than their box says.
fn middle(sign: AnyIcon) -> [f32; 2] {
    let Some(svg) = sign.svg() else { return [0.0; 2] };
    let (size, ink) = (svg.size(), svg.tree().root.stroke_bounding_box);
    let edge = size.w.max(size.h);
    [ink.x + (ink.w - size.w) / 2.0, ink.y + (ink.h - size.h) / 2.0].map(|it| it / edge)
}

/// The kit knows how many dots of the screen one px has, and the rows get it from there.
fn encode(it: &mut gfx::PaintRecord<'_>) -> gfx::PaintFill {
    let (rows, _) = it.data.as_chunks::<4>();
    let Some(mut rows) = rows.first_chunk::<4>().copied() else { return gfx::PaintFill::Nothing };
    rows[0][2] = it.scale;
    it.push(&rows);
    gfx::PaintFill::Record
}

fn paint(cx: &mut PaintCx<'_>, args: &[Value]) {
    let at = cx.content.raw();
    if at.is_empty() {
        return;
    }
    if !ready() || cx.doc.state::<Waits>(cx.node).is_some() {
        return;
    }
    // A sheet that opens grows by a hair, and so would the dots of what lies in it. It is drawn for the size that it ends at.
    cx.scale = cx.doc.scale;
    let (wide, high) = (f64::from(at.w), f64::from(at.h));
    let named = |what: &str| matches!(args.first(), Some(Value::Str(it)) if &**it == what);
    let leaves = named("head");
    let words = match args.first() {
        _ if (leaves || named("beside")) && high < LOW => Words::Over,
        _ if (leaves || named("beside")) && wide < NARROW.0 => Words::Below(NARROW.1),
        _ if leaves || named("beside") => Words::Beside,
        Some(Value::Number(it)) => Words::Below(f64::from(*it)),
        _ => Words::Nowhere,
    };
    let ask = Ask {
        wide,
        high,
        scale: f64::from(cx.scale),
        words,
        leaves,
        samples: samples(cx, [at.w.to_bits(), at.h.to_bits()]),
        whole: args.get(1).map_or(1.0, |it| if let Value::Number(it) = it { f64::from(*it) } else { 1.0 }),
        grain: true,
    };
    let rows = record(&ask);
    let mut version = DefaultHasher::new();
    rows.as_flattened().iter().for_each(|it| it.to_bits().hash(&mut version));
    // Stretched it keeps its dots, or the kit draws it again as soon as it would need more of them.
    let holds = cx.doc.state::<Drawn>(cx.node).is_some_and(|it| it.pulled);
    if holds {
        let mut layer = gfx::Layer::new(at);
        (layer.raster_scale, layer.raster_hold) = (Some(cx.scale), true);
        cx.scene.push_layer(layer);
    }
    cx.retained(0, version.finish(), cx.content, |cx| {
        cx.scene.fill(cx.content.raw(), gfx::Radii::ZERO, &filled(&rows));
    });
    if holds {
        cx.scene.pop_layer();
    }
}

fn filled(rows: &[[f32; 4]; 4]) -> gfx::Paint {
    gfx::Paint::Custom { kind: *KIND, data: rows.as_flattened().into(), tile: None, offset: gfx::Vec2::ZERO }
}

/// Along each edge of a dot: one without a graphics card, two while its size changes, and three when it rests.
fn samples(cx: &PaintCx<'_>, size: [u32; 2]) -> f64 {
    if SLOW.load(Relaxed) {
        return 1.0;
    }
    // There it keeps its picture until its size rests, see `pulled`.
    if cx.doc.reduced_transparency {
        return 3.0;
    }
    let since = SIZES.with_borrow_mut(|all| {
        let was = all.iter().position(|it| it.0 == cx.node).map(|at| all.remove(at));
        let since = match was {
            // The first time it comes finely at once.
            None => f64::NEG_INFINITY,
            Some((_, was, since)) if was == size => since,
            Some(_) => cx.now,
        };
        all.push((cx.node, size, since));
        if all.len() > 8 {
            all.remove(0);
        }
        since
    });
    if cx.now - since < RESTS {
        cx.request_frame_at(since + RESTS);
        return 2.0;
    }
    3.0
}
