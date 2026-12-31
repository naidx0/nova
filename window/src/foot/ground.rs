//! How whatever hangs over a row of numbers moves. It comes from under its number and goes there again, a short way and with a
//! fade: `foot.css`. Over another number the same one goes along the ground, from where one sees it now to where it stands next,
//! and gets that size on the way. It is laid out once, where it ends. Its foot never leaves the ground.

use stencil_ui::anim::{AnimId, Keyframe, Timing};
use stencil_ui::css::Property;
use stencil_ui::{Document, NodeId};

use crate::rove::{LANDS, SLIDES};

/// Of the card and the sheet, as in `foot.css`.
const CORNER: f32 = 16.0;

/// Where it stands: its left edge in the window, how wide it is and how high.
type Place = [f32; 3];

struct Ground {
    at: Place,
    /// The window in which that was measured.
    view: [f32; 3],
    /// From where it set out, when, and what draws the way.
    way: Option<(Place, f64, Vec<AnimId>)>,
}

/// Where one sees it now, also in the middle of a way.
fn seen(it: &Ground, now: f64) -> Place {
    let Some((from, since, _)) = it.way.as_ref().filter(|it| now - it.1 < SLIDES) else { return it.at };
    let part = LANDS.evaluate(((now - since) / SLIDES) as f32);
    std::array::from_fn(|n| from[n] + (it.at[n] - from[n]) * part)
}

/// After each layout. `ground` holds the glass and the words, which are laid out where they end. Only what stood somewhere
/// already goes anywhere: that is known when it is asked, and not by whoever put it there.
pub fn goes_along(doc: &mut Document, ground: NodeId, larger: f32) {
    let &[glass, all] = doc.children(ground) else { return };
    // Where it is laid out. What is drawn is on its way, and would be taken for another place in each picture.
    let (it, x) = (doc.box_size(all), doc.offset_in(all, doc.root()).x);
    let (at, view) = ([x, it.w, it.h], [doc.viewport.w, doc.viewport.h, larger]);
    if it.w < 1.0 || it.h < 1.0 {
        return;
    }
    let now = doc.now;
    let was = doc.state::<Ground>(ground).map(|it| (it.at, it.view, seen(it, now)));
    if was.is_some_and(|it| it.1 == view && it.0.iter().zip(at).all(|(a, b)| (a - b).abs() < 0.1)) {
        return;
    }
    let old = doc.take_state::<Ground>(ground).and_then(|it| it.way);
    old.into_iter().flat_map(|it| it.2).for_each(|it| doc.anim_cancel(it));
    // In another window it stands at another place, and did not go there.
    let from = was.filter(|it| it.1 == view && !crate::pace::at_once(doc)).map(|it| it.2);
    let way = from.map(|from| {
        let [x, wide, high] = std::array::from_fn(|n| (from[n] - at[n]) / larger);
        let frame = |of, says: [String; 2]| says.map(|it| Keyframe::new().text(of, &it)).into();
        let px = |of, [from, to]: [f32; 2]| frame(of, [from, to].map(|it| format!("{}px", it / larger)));
        // What is under the glass ends where that does, on its way too.
        let cut =
            [[-high, -wide], [0.0; 2]].map(|[top, right]| format!("inset({top}px {right}px 0px 0px round {CORNER}px)"));
        let ways: [(NodeId, Vec<Keyframe>); 4] = [
            (ground, frame(Property::Translate, [format!("{x}px 0px"), "0px 0px".into()])),
            (glass, px(Property::Width, [from[1], at[1]])),
            (glass, px(Property::Height, [from[2], at[2]])),
            (all, frame(Property::ClipPath, cut)),
        ];
        let timing = || Timing { duration: SLIDES, easing: LANDS, ..Timing::default() };
        (from, now, ways.into_iter().map(|(it, frames)| doc.animate(it, frames, timing())).collect())
    });
    doc.set_state(ground, Ground { at, view, way });
}
