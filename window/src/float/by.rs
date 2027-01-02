//! What was pressed, for what opens because of it. The window knows it for as long as the work of a press runs, so whoever asks
//! something says nothing of it. It is known past a menu that closed, a sheet that made way, and what was drawn anew.

use std::sync::Arc;

use stencil_ui::css::{Keyword, Property};
use stencil_ui::gfx::Rect;
use stencil_ui::placement::Side;
use stencil_ui::top_layer::{Anchor, AnchorPlacement, AnchorSizing};
use stencil_ui::{Document, NodeId, PxRect, WindowPx};

use crate::nova::Nova;
use crate::press;

/// What is higher is a page and no line: what is asked there belongs to no place of it.
const LINE: f32 = 200.0;
/// Between what was pressed, or its line, and what opens for it.
const GAP: f32 = 6.0;
/// To the edge of the window, or of the pane that it keeps to.
const EDGE: f32 = 8.0;
/// So much of a list is left at least before its sheet takes the other way out.
const LEFT: f32 = 120.0;
/// Whoever is pressed, and not what lies in it.
const PRESSED: &str = "button, a, input, textarea, [role=button], [role=switch], [href], [data-href], [data-go]";
/// A section that is narrower holds nothing of what opens in it.
const LEAST: f32 = 400.0;
/// On its way out.
const GOES: &str = ".bye, .closing";

/// One thing that was pressed.
#[derive(Clone, Debug)]
struct Spot {
    node: NodeId,
    /// Finds it when it was drawn anew, or else the line that it stood in.
    again: Vec<String>,
    /// The pointer was in its right half.
    right: bool,
}

/// What was pressed, and what had opened that, as far back as it goes: the button in a sheet, and the button of the sheet.
#[derive(Clone, Debug)]
pub struct By(Arc<[Spot]>);

impl PartialEq for By {
    fn eq(&self, other: &Self) -> bool {
        self.0.first().map(|it| it.node) == other.0.first().map(|it| it.node)
    }
}

/// At the root, while what a press does is heard.
struct Now(By);
/// At the root, the menu that is open: what was pressed in it belongs to what it opened at.
struct OfMenu(By);
/// At a sheet: what it was opened by, and whether it lies over another one.
struct OfSheet(By, bool);

fn is_there(doc: &mut Document, it: NodeId) -> bool {
    doc.contains(it) && doc.is_attached(it) && doc.closest(it, GOES).is_none() && {
        let r = doc.rect(it).raw();
        r.w > 0.0 && r.h > 0.0
    }
}

impl By {
    fn of(doc: &mut Document, node: NodeId) -> Self {
        let safe = |it| {
            let id = doc.attr(it, "id")?.text()?.into_owned();
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
                .then(|| format!("#{id}"))
        };
        let line = doc.ancestors(node).take(8).find_map(safe);
        let again = press::named(doc, node).into_iter().chain(line).collect();
        let mut all = vec![Spot { node, again, right: false }];
        if let Some(sheet) = doc.closest(node, ".sheet")
            && let Some(OfSheet(by, _)) = doc.state::<OfSheet>(sheet)
        {
            all.extend(by.0.iter().cloned());
        }
        Self(all.into())
    }

    /// The same, pressed there.
    fn pressed(mut self, doc: &mut Document, x: f32) -> Self {
        if let Some(it) = Arc::get_mut(&mut self.0).and_then(|all| all.first_mut()) {
            let at = doc.rect(it.node).raw();
            it.right = x > at.x + at.w / 2.0 + 1.0;
        }
        self
    }

    /// The thing itself, or what stands for it now. In something that closed it is gone, and then it is what opened that.
    pub fn stands(&self, doc: &mut Document) -> Option<NodeId> {
        for it in self.0.iter() {
            if is_there(doc, it.node) {
                return Some(it.node);
            }
            for what in &it.again {
                let all = doc.query_all(what).unwrap_or_default();
                let Some(node) = all.into_iter().find(|it| is_there(doc, *it)) else { continue };
                if doc.rect(node).raw().h <= LINE {
                    return Some(node);
                }
            }
        }
        None
    }
}

/// Something is pressed there, or has the keyboard and hears a key. `x`: where the pointer is, if it was one.
pub fn begins(doc: &mut Document, on: NodeId, x: Option<f32>) {
    let root = doc.root();
    doc.take_state::<Now>(root);
    if doc.closest(on, ".pop").is_some() {
        if let Some(OfMenu(by)) = doc.state::<OfMenu>(root) {
            let by = by.clone();
            doc.set_state(root, Now(by));
        }
        return;
    }
    let own = doc.closest(on, PRESSED);
    let it = own.or_else(|| {
        let all: Vec<_> = doc.inclusive_ancestors(on).collect();
        all.into_iter().find(|it| doc.attr(*it, "id").is_some())
    });
    if let Some(it) = it.filter(|it| doc.rect(*it).raw().h <= LINE) {
        let mut by = By::of(doc, it);
        if let Some(x) = x {
            by = by.pressed(doc, x);
        }
        doc.set_state(root, Now(by));
    }
}

/// What was pressed has been heard.
pub fn ends(doc: &mut Document) {
    let root = doc.root();
    doc.take_state::<Now>(root);
}

pub fn now(doc: &Document) -> Option<By> {
    doc.state::<Now>(doc.root()).map(|it| it.0.clone())
}

/// For what goes on with the document after the press.
pub fn again(doc: &mut Document, by: Option<By>, does: impl FnOnce(&mut Document)) {
    let root = doc.root();
    let was = doc.take_state::<Now>(root);
    by.into_iter().for_each(|by| doc.set_state(root, Now(by)));
    does(doc);
    doc.take_state::<Now>(root);
    was.into_iter().for_each(|it| doc.set_state(root, it));
}

/// A menu opened at this, or where the pointer was.
pub(super) fn menu(doc: &mut Document, at: Option<NodeId>, by: Option<By>) {
    let root = doc.root();
    match at.map(|it| By::of(doc, it)).or(by) {
        Some(by) => doc.set_state(root, OfMenu(by)),
        None => _ = doc.take_state::<OfMenu>(root),
    }
}

/// A sheet opened at this.
pub(super) fn sheet(doc: &mut Document, sheet: NodeId, (at, by): (Option<NodeId>, Option<By>), top: bool) {
    if let Some(by) = by.or_else(|| at.map(|it| By::of(doc, it))) {
        doc.set_state(sheet, OfSheet(by, top));
    }
}

pub(super) fn of_sheet(doc: &Document, sheet: NodeId) -> Option<(By, bool)> {
    doc.state::<OfSheet>(sheet).map(|it| (it.0.clone(), it.1))
}

/// The smallest thing around it with words that are no button's: what one reads for the answer.
fn line(doc: &mut Document, node: NodeId) -> Rect {
    let own = doc.rect(node).raw();
    let all: Vec<_> = doc.ancestors(node).collect();
    for it in all {
        let r = doc.rect(it).raw();
        if r.h > LINE {
            break;
        }
        if has_words(doc, it) {
            return r;
        }
    }
    own
}

fn has_words(doc: &Document, it: NodeId) -> bool {
    doc.children(it).iter().any(|it| {
        if doc.node(*it).is_text() {
            return !doc.text_content(*it).trim().is_empty();
        }
        !doc.matches(*it, "button, [role=button]") && has_words(doc, *it)
    })
}

/// Less than half of it is in sight: it was scrolled away.
fn is_away(doc: &mut Document, node: NodeId) -> bool {
    let r = doc.rect(node).raw();
    let (mut from, mut to) = (r.y.max(0.0), (r.y + r.h).min(doc.viewport.h));
    let all: Vec<_> = doc.ancestors(node).collect();
    for it in all {
        if it != doc.root() && !doc.node(it).style().computed.is(Property::OverflowY, Keyword::Visible) {
            let over = doc.rect(it).raw();
            (from, to) = (from.max(over.y), to.min(over.y + over.h));
        }
    }
    to - from < r.h / 2.0
}

/// How something stands that was opened by a press.
#[derive(Default)]
pub(super) struct Stands {
    /// It keeps to its side while it gets higher and lower.
    side: Option<Side>,
    /// As high as it wants to be in a window of this size, and as it has to be when its list rolls.
    high: f32,
    least: f32,
    /// How high it stood last and how long its lists were. Another list, and it is asked again what it wants.
    holds: (f32, f32),
    window: [f32; 2],
    /// It stands in the middle of a window of this size, because what was pressed is not in sight there.
    middle: Option<[f32; 2]>,
}

/// What was pressed is not in sight any more.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lost {
    /// Somebody scrolled it away.
    Scrolled,
    /// It is not there any more.
    Gone,
    /// Nobody did anything to it: the window has another size, or it never stood at it.
    Resized,
    /// It stands in the middle since then.
    Settled,
}

impl Stands {
    /// Why `place` had none.
    pub fn lost(&mut self, doc: &mut Document, by: &By) -> Lost {
        let window = [doc.viewport.w, doc.viewport.h];
        if self.middle == Some(window) {
            return Lost::Settled;
        }
        if self.window != window {
            *self = Self { middle: Some(window), ..Self::default() };
            return Lost::Resized;
        }
        if by.stands(doc).is_some() { Lost::Scrolled } else { Lost::Gone }
    }

    /// Under the line of what was pressed, or above it where there is no room, and lined up with one of the two. None when
    /// that is gone or out of sight.
    pub fn place(
        &mut self,
        doc: &mut Document,
        nova: &Nova,
        sheet: NodeId,
        by: &By,
    ) -> Option<(AnchorPlacement, AnchorSizing)> {
        let window = [doc.viewport.w, doc.viewport.h];
        // It does not jump back while somebody reads it there.
        if self.middle == Some(window) {
            return None;
        }
        let node = by.stands(doc)?;
        if is_away(doc, node) {
            return None;
        }
        let larger = nova.larger();
        let (at, line) = (doc.rect(node).raw(), line(doc, node));
        if self.window != window {
            *self = Self { window, ..Self::default() };
            doc.style(sheet).var("--room", "100vh");
        }
        let edge = EDGE * larger;
        // It keeps to its section where that has the room.
        let within = doc.closest(node, ".set, .pane").map(|it| doc.rect(it).raw()).filter(|it| it.w >= LEAST * larger);
        let wide = within.map_or(window[0], |it| it.w) - 2.0 * edge;
        doc.style(sheet).var("--wide", &format!("{}px", (wide / larger).floor()));
        doc.rect(sheet);
        let is = doc.box_size(sheet);
        let room = |side| match side {
            Side::Above => line.y - GAP * larger - edge,
            _ => window[1] - line.y - line.h - GAP * larger - edge,
        };
        let lists = doc.query_all_in(sheet, ".scrolls").unwrap_or_default();
        let holds = (is.h, lists.iter().map(|it| doc.scroll_size(*it).h).sum::<f32>());
        if holds != self.holds {
            // What was cut to its room wants to be as high as all that came into it since.
            doc.style(sheet).var("--room", "100vh");
            doc.rect(sheet);
            self.high = doc.box_size(sheet).h;
            // A list in it rolls where there is no room for all of it. What has none is whole, whatever it covers then.
            let rolls = lists.iter().map(|it| doc.rect(*it).raw().h).fold(0.0, f32::max);
            self.least = if rolls > 0.0 { self.high - (rolls - LEFT * larger).max(0.0) } else { self.high };
        }
        let least = self.least;
        if self.side.is_none_or(|it| room(it) < least) {
            let first = [Side::Below, Side::Above].into_iter().find(|it| room(*it) >= self.high);
            let more = if room(Side::Below) >= room(Side::Above) { Side::Below } else { Side::Above };
            self.side = Some(first.unwrap_or(more));
        }
        let side = self.side.unwrap_or(Side::Below);
        let high = if room(side) >= least { room(side) } else { window[1] - 2.0 * edge };
        doc.style(sheet).var("--room", &format!("{}px", (high / larger).floor()));
        doc.rect(sheet);
        let is = doc.box_size(sheet);
        self.holds = (is.h, lists.iter().map(|it| doc.scroll_size(*it).h).sum());
        // What stands at the right of its line ends with it, and all else begins with it. A button that is wider than this, a
        // whole row, has it at the half where the pointer was. Where that has no room the other edge or one of the line has it.
        let right = match by.0.first() {
            Some(it) if at.w > is.w => it.right,
            _ => at.x + at.w / 2.0 > line.x + line.w / 2.0 + 1.0,
        };
        let (begins, ends) = ([at.x, line.x], [at.x + at.w - is.w, line.x + line.w - is.w]);
        let all = if right { [ends, begins] } else { [begins, ends] };
        let (from, to) = match within.filter(|it| it.w >= is.w + 2.0 * edge) {
            Some(it) => (it.x + edge, it.x + it.w - is.w - edge),
            None => (edge, (window[0] - is.w - edge).max(edge)),
        };
        let fits = |x: &f32| (from..=to).contains(x) && *x < at.x + at.w && at.x < x + is.w;
        let left = all.as_flattened().iter().copied().find(fits).unwrap_or(all[0][0].clamp(from, to));
        let anchor = Anchor::Rect(PxRect::<WindowPx>::new(Rect::new(left, line.y, is.w, line.h)));
        Some((
            AnchorPlacement { anchor, prefer: side, gap: GAP * larger, margin: edge },
            AnchorSizing::Fixed(stencil_ui::placement::Overflow::Prefer),
        ))
    }
}
