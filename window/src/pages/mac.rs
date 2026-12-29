//! WebKit draws below the Metal layer. Only the parts of the page that show through
//! take presses. The view and its hit area move together when a frame is presented.
//! The kit's blur sees nothing of a page, so the system blurs it below each piece of glass.

use std::cell::RefCell;
use std::rc::Rc;

use nova_pages::{Glass, PageId, Pages};
use stencil_ui::gfx::Rect;
use stencil_ui::{Document, NativeHole, NativeLayer, NativeView, NodeId};
use stencil_window::{Backdrop, Extension, Host};

use super::glass::{Hole, glass_over_pages, meet, shown};

/// The system blurs the page below the glass, so the glass hides less than where a page stands sharp behind it: `:root.clear`
/// in tokens.css has the glass of a Mac.
pub fn clears(doc: &mut Document) {
    let root = doc.root();
    doc.toggle_class(root, "clear", true);
}

pub fn backdrop() -> Backdrop {
    Backdrop::Blur(0)
}

pub fn is_there(_: isize) -> bool {
    true
}

#[derive(PartialEq)]
struct Place {
    page: NativeHole,
    scale: f64,
    clip: Option<Rect>,
    interactive: bool,
    above: Vec<NativeHole>,
}

impl Place {
    /// `over`: the layers that are painted later. The kit does not count those among what covers the page.
    fn read(layer: &NativeLayer, over: &[NativeLayer], all: &[NativeHole], scale: f64) -> Option<Self> {
        let whole = |layer: &NativeLayer, rect| NativeHole { rect, radius: layer.radius * layer.zoom };
        let rect = layer.rect?;
        let glass = over
            .iter()
            .filter(|it| it.interactive)
            .filter_map(|it| Some(whole(it, shown(it)?)))
            .filter(|it| meet(it.rect, rect));
        Some(Self {
            page: whole(layer, rect),
            scale,
            clip: layer.clip,
            interactive: layer.interactive,
            above: all[layer.holes.start..layer.occluders.end].iter().copied().chain(glass).collect(),
        })
    }

    fn frame(&self) -> [i32; 4] {
        let r = self.page.rect;
        let dots = |v: f32| (f64::from(v) * self.scale).round() as i32;
        let (left, top) = (dots(r.x), dots(r.y));
        [left, top, dots(r.x + r.w) - left, dots(r.y + r.h) - top]
    }

    fn takes(&self, x: f64, y: f64) -> bool {
        let (x, y) = ((x / self.scale) as f32, (y / self.scale) as f32);
        let inside = |rect: Rect| x >= rect.x && y >= rect.y && x < rect.x + rect.w && y < rect.y + rect.h;
        let hits = |area: &NativeHole| {
            let rect = area.rect;
            if !inside(rect) {
                return false;
            }
            let (left, top) = (x - rect.x, y - rect.y);
            let (right, bottom) = (rect.w - left, rect.h - top);
            let [tl, tr, br, bl] = area.radius.to_array();
            let r = match (left < right, top < bottom) {
                (true, true) => tl,
                (false, true) => tr,
                (false, false) => br,
                (true, false) => bl,
            };
            let dx = (r - left.min(right)).max(0.0);
            let dy = (r - top.min(bottom)).max(0.0);
            dx * dx + dy * dy <= r * r
        };
        self.interactive && self.clip.is_none_or(inside) && hits(&self.page) && !self.above.iter().any(hits)
    }
}

struct Seat {
    pages: Rc<Pages>,
    page: PageId,
    place: Option<Rc<Place>>,
    moved: bool,
}

struct Held(Rc<RefCell<Seat>>);

impl NativeView for Held {
    fn kind(&self) -> &'static str {
        "page"
    }

    fn removed(self: Box<Self>, _: &mut Document) {
        let mut seat = self.0.borrow_mut();
        seat.moved = false;
        seat.pages.place(seat.page, None);
    }
}

pub fn sit(doc: &mut Document, node: NodeId, pages: &Rc<Pages>, page: PageId) {
    if doc.native_slot(node).is_some() {
        return;
    }
    pages.prepare_under();
    doc.set_painted(node, Hole::default());
    let seat = Seat { pages: pages.clone(), page, place: None, moved: false };
    doc.native_slot_or_embed(node, || Box::new(Held(Rc::new(RefCell::new(seat)))));
}

#[derive(Default)]
pub struct Seats {
    layers: Vec<NativeLayer>,
    holes: Vec<NativeHole>,
    moves: Vec<Rc<RefCell<Seat>>>,
    /// What the system blurs, and whom to tell while there is any.
    glass: Vec<Glass>,
    pages: Option<Rc<Pages>>,
}

impl<A: 'static> Extension<A> for Seats {
    fn stage(&mut self, _: &Host, doc: &mut Document, _: f64) -> bool {
        self.moves.clear();
        if self.glass.is_empty() && doc.native_slots().iter().all(|slot| slot.view.downcast_ref::<Held>().is_none()) {
            return false;
        }
        doc.native_layers(&mut self.layers, &mut self.holes);
        let mut pages = None;
        for (at, layer) in self.layers.iter().enumerate() {
            let held = doc.native_slot(layer.node).and_then(|s| s.view.downcast_ref::<Held>());
            let Some(Held(held)) = held else { continue };
            let mut seat = held.borrow_mut();
            let next = Place::read(layer, &self.layers[at + 1..], &self.holes, f64::from(doc.scale));
            pages = Some(seat.pages.clone());
            if next.as_ref() != seat.place.as_deref() {
                seat.place = next.map(Rc::new);
                seat.moved = true;
            }
            if seat.moved {
                self.moves.push(held.clone());
            }
        }
        let glass = glass_over_pages(doc, &self.layers);
        let changed = glass != self.glass;
        if changed {
            self.glass = glass;
            // The last page can go before the glass over it.
            self.pages = pages.or(self.pages.take());
        }
        changed || !self.moves.is_empty()
    }

    fn present(&mut self, _: &mut Host, _: f64) {
        for held in self.moves.drain(..) {
            let mut seat = held.borrow_mut();
            if !std::mem::take(&mut seat.moved) {
                continue;
            }
            if let Some(place) = seat.place.clone() {
                seat.pages.place_under(seat.page, place.frame(), move |x, y| place.takes(x, y));
            } else {
                seat.pages.place(seat.page, None);
            }
        }
        if let Some(pages) = &self.pages {
            pages.glass(&self.glass);
        }
        if self.glass.is_empty() {
            self.pages = None;
        }
    }
}

#[test]
fn a_mac_page_can_show_through_the_window() {
    assert_eq!(backdrop(), stencil_window::Backdrop::Blur(0), "the window hides the native page");
}

#[cfg(test)]
#[path = "mac_tests.rs"]
mod tests;
