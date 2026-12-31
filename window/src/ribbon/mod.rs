//! The ribbon: a ground like one pull of a wide brush, in four hands. The class of a thing chooses its hand (decided 87).
//!
//! It is one line in the style of a node that holds nothing else, so that what is kept of it goes with that node:
//! `background: #0b0b0c paint(ribbon, "looks", "beside")`. The second word is the member. Where words stand it sinks into the
//! ground: `"beside"` for a head, or so many px above the lower edge, and nothing where no words are. It cannot stand in a
//! sheet: the kit reads those while Nova is built, and knows no paint of ours there.
//!
//! It is drawn once and kept as a finished picture. At rest it asks for no frame.

pub mod numbers;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Once};

use stencil_ui::css::Value;
use stencil_ui::{Document, NodeId, PaintCx, Plugin, gfx};

use numbers::{Ask, Words, member, record};

#[cfg(test)]
pub mod tests;

/// What lies under a ribbon, in every look.
pub const GROUND: u32 = 0x0b0b0c;
/// A head that is narrower has its words below, so many px above the lower edge.
const NARROW: (f64, f64) = (520.0, 64.0);
/// A window that is pulled larger draws it anew for each size. So long after the last one it is drawn finely, in ms. The first
/// ribbon of all waits as long, until what it lies in has come: see [`has_come`].
const RESTS: f64 = 200.0;

/// The program for the graphics card. The kit builds it when it is made known, and that takes time: see `Ribbon::register`.
static KIND: LazyLock<gfx::PaintKind> = LazyLock::new(|| {
    gfx::register_paint(gfx::PaintDesc {
        label: "nova ribbon",
        wgsl: Cow::Borrowed(include_str!("ribbon.wgsl")),
        encode: Some(encode),
    })
});
/// Its program is wanted, or there already.
static KNOWN: AtomicBool = AtomicBool::new(false);
/// No graphics card draws, the processor does.
static SLOW: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Of the last few ribbons: how large each was, and since when.
    static SIZES: RefCell<Vec<(NodeId, [u32; 2], f64)>> = const { RefCell::new(vec![]) };
    /// The first ribbon of all, and since when it waits.
    static FIRST: Cell<Option<(NodeId, f64)>> = const { Cell::new(None) };
}

pub struct Ribbon;

impl Plugin for Ribbon {
    fn register() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            stencil_ui::register_paint_source("ribbon", paint);
        });
        // Its program is made known by the first ribbon and not here. A Mac would build it for the first picture of every start,
        // and Windows beside that picture, which then came 7 to 15 ms later (`window/tests/starts.py`).
    }

    fn install(_: &mut Document) {}
}

/// Its program is wanted now: by whoever makes all of them ahead.
pub fn knows() {
    KNOWN.store(true, Relaxed);
    LazyLock::force(&KIND);
}

/// What draws the window, as the kit says when it opens it.
pub fn drawn_by(card: &gfx::GpuInfo) {
    SLOW.store(card.software, Relaxed);
}

/// Lays the ribbon of a member into `at`, which is as large as it is to be.
#[allow(dead_code, reason = "what writes the finished shaders has no page")]
pub fn lies(doc: &mut Document, at: NodeId, member: &str) {
    stencil_ui::ui!(retain doc, at => <div class="pull" style={format!("position: absolute; inset: 0; {}", head(member))}></div>);
}

/// The style of `.ribbon` under a head, whose words stand at its left.
#[allow(dead_code, reason = "what writes the finished shaders has no page")]
pub fn head(member: &str) -> String {
    format!("background: #{GROUND:06x} paint(ribbon, \"{member}\", \"beside\")")
}

/// The kit knows how many dots of the screen one px has, and the rows get it from there.
fn encode(it: &mut gfx::PaintRecord<'_>) -> gfx::PaintFill {
    let (rows, _) = it.data.as_chunks::<4>();
    let Some(mut rows) = rows.first_chunk::<14>().copied() else { return gfx::PaintFill::Nothing };
    rows[0][2] = it.scale;
    it.push(&rows);
    gfx::PaintFill::Record
}

fn paint(cx: &mut PaintCx<'_>, args: &[Value]) {
    let Some(Value::Str(name)) = args.first() else { return };
    let Some(member) = member(name) else { return };
    let at = cx.content.raw();
    if at.is_empty() {
        return;
    }
    if !has_come(cx) {
        return;
    }
    let (wide, high) = (f64::from(at.w), f64::from(at.h));
    let words = match args.get(1) {
        Some(Value::Str(it)) if &**it == "beside" && wide < NARROW.0 => Words::Below(NARROW.1),
        Some(Value::Str(it)) if &**it == "beside" => Words::Beside,
        Some(Value::Number(it)) => Words::Below(f64::from(*it)),
        _ => Words::Nowhere,
    };
    let ask = Ask {
        wide,
        high,
        scale: f64::from(cx.scale),
        ground: GROUND,
        words,
        turned: 0.0,
        samples: samples(cx, [at.w.to_bits(), at.h.to_bits()]),
        own: None,
    };
    let rows = record(member, &ask);
    let mut version = DefaultHasher::new();
    rows.as_flattened().iter().for_each(|it| it.to_bits().hash(&mut version));
    cx.retained(0, version.finish(), cx.content, |cx| {
        cx.scene.fill(cx.content.raw(), gfx::Radii::ZERO, &filled(&rows));
    });
}

/// The kit makes the program in the picture that wants it first, and the window stands still for that: on GitHub's computers for
/// 0.2 to 0.7 s, and on a Mac no less after setup made it ahead (`what_the_first_ribbon_takes`). In the first pictures of a sheet one
/// would see it stop on its way, so the first ribbon of all comes after that, and its place has its plain ground until then.
fn has_come(cx: &PaintCx<'_>) -> bool {
    if KNOWN.load(Relaxed) {
        return true;
    }
    let since = FIRST.get().filter(|it| it.0 == cx.node).map_or(cx.now, |it| it.1);
    FIRST.set(Some((cx.node, since)));
    if cx.now - since < RESTS {
        cx.request_frame_at(since + RESTS);
        return false;
    }
    knows();
    true
}

fn filled(rows: &[[f32; 4]; 14]) -> gfx::Paint {
    gfx::Paint::Custom { kind: *KIND, data: rows.as_flattened().into(), tile: None, offset: gfx::Vec2::ZERO }
}

/// Along each edge of a dot: one without a graphics card, two while its size changes, and three when it rests.
fn samples(cx: &PaintCx<'_>, size: [u32; 2]) -> f64 {
    if SLOW.load(Relaxed) {
        return 1.0;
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
