//! A sheet of glass lies over the window, the settings above all. What moves under it holds still there: nobody sees more of
//! it than a glow, and for each of its pictures the graphics would blur all of that glass again.

use std::cell::RefCell;

use stencil_ui::gfx::Rect;
use stencil_ui::{Document, NodeId, PaintCx};

/// At the root while there is one.
struct Sheets {
    /// Each with its place, the lowest first.
    all: Vec<(NodeId, Rect)>,
    /// The signs that hold still, each as it was at this moment, to be painted again when they come out from under it.
    held: RefCell<Vec<(NodeId, f64)>>,
}

/// In every picture, once all places are known: the sheets that are open, the lowest first.
pub fn lies(doc: &mut Document, sheets: &[NodeId]) {
    let root = doc.root();
    let was = doc.take_state::<Sheets>(root);
    if sheets.is_empty() && was.is_none() {
        return;
    }
    let all: Vec<_> = sheets.iter().map(|it| (*it, doc.rect_now(*it).raw())).collect();
    let same = was.as_ref().is_some_and(|it| it.all == all);
    if !all.is_empty() {
        let held = was.filter(|_| same).map(|it| it.held).unwrap_or_default();
        doc.set_state(root, Sheets { all, held });
    }
    if same {
        came_out(doc).into_iter().for_each(|sign| doc.mark_repaint(sign));
    } else {
        super::go_on(doc);
    }
}

/// What was scrolled away from under it.
fn came_out(doc: &Document) -> Vec<NodeId> {
    let Some(sheets) = doc.state::<Sheets>(doc.root()) else { return vec![] };
    let (stay, out): (Vec<_>, Vec<_>) = sheets.held.take().into_iter().partition(|it| is(doc, it.0));
    sheets.held.replace(stay);
    out.into_iter().map(|it| it.0).collect()
}

/// Whether one of them lies over most of this. What is in a sheet lies over those before it.
///
/// The light along the line of a box comes out beside the settings by a few points. For those Nova drew all that moves in the
/// window, for what lies partly under something the system cannot play.
pub fn is(doc: &Document, node: NodeId) -> bool {
    let Some(sheets) = doc.state::<Sheets>(doc.root()) else { return false };
    let it = doc.rect_now(node).raw();
    let over = |at: &Rect| {
        let wide = (it.x + it.w).min(at.x + at.w) - it.x.max(at.x);
        let high = (it.y + it.h).min(at.y + at.h) - it.y.max(at.y);
        wide.max(0.0) * high.max(0.0) > it.w * it.h / 2.0
    };
    let within = |sheet: NodeId| doc.inclusive_ancestors(node).any(|it| it == sheet);
    sheets.all.iter().rev().take_while(|(sheet, _)| !within(*sheet)).any(|(_, at)| over(at))
}

/// The same for whoever paints a sign: since when it holds still. So it is painted as it was then, whatever else brings a
/// picture, and it asks for none itself.
pub fn holds(cx: &PaintCx<'_>) -> Option<f64> {
    let sheets = cx.doc.state::<Sheets>(cx.doc.root()).filter(|_| is(cx.doc, cx.node))?;
    let mut held = sheets.held.borrow_mut();
    if let Some(it) = held.iter().find(|it| it.0 == cx.node) {
        return Some(it.1);
    }
    held.push((cx.node, cx.now));
    Some(cx.now)
}
