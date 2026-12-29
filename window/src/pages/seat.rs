//! The hole in the window's picture where a page shows, and the page that is moved with it. Both go out together: the page
//! gets its place in the moment in which the picture with the hole is handed over.

use std::cell::RefCell;
use std::rc::Rc;

use nova_pages::{PageId, Pages, Place};
use stencil_ui::{Document, NativeView, NodeId};
use stencil_window::{Backdrop, Extension, Host};
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual;
use windows::core::Interface;

use super::glass::Hole;
use super::under::{self, Room};

pub fn listen() {
    #[cfg(feature = "harness")]
    if super::unseen::draws() {
        return;
    }
    // Without it `is_there` says no, and so does the window where a page would stand.
    let _ = under::listen();
}

/// Windows blends every picture with what lies under it. Only pages need that. Keep their surface while they are
/// behind another tab: replacing it on every return could leave a live page black.
pub fn backdrop(nova: &crate::nova::Nova) -> Backdrop {
    let through = under::listens() && (!super::seen(nova).open.is_empty() || super::seen(nova).tiny.lives());
    under::lets_through(nova.window.unwrap_or_default(), through);
    if through { Backdrop::Blur(0) } else { Backdrop::Opaque }
}

fn holds_page(doc: &Document) -> bool {
    doc.native_slots().iter().any(|it| it.view.kind() == "page")
}

pub fn is_there(window: isize) -> bool {
    Room::of(window).is_some()
}

/// A page that has its place in a node. It goes out of sight with the node.
struct Seat {
    pages: Rc<Pages>,
    page: PageId,
    hangs: Option<(Room, IDCompositionVisual)>,
    /// Left, top, width and height in dots, and how many of them are a point. Nothing: it is out of sight.
    lies: Option<([i32; 4], f64)>,
    /// That is not so on the screen yet.
    moves: bool,
}

/// The document has it by its node, and what moves it needs it when the document is not at hand.
struct Held(Rc<RefCell<Seat>>);

impl NativeView for Held {
    fn kind(&self) -> &'static str {
        "page"
    }

    fn removed(self: Box<Self>, _: &mut Document) {
        self.0.borrow_mut().stand_up();
    }
}

impl Seat {
    fn stand_up(&mut self) {
        self.pages.place(self.page, None);
        if let Some((room, place)) = self.hangs.take() {
            room.leave(&place);
        }
    }

    fn sit(&mut self) {
        let Some((room, scale)) = self.lies else {
            self.moves = false;
            return self.stand_up();
        };
        let Some(now) = Room::of(self.pages.window()) else { return };
        self.moves = false;
        if self.hangs.is_none() {
            self.hangs = now.place().ok().map(|place| (now, place));
        }
        let Some((under, place)) = &self.hangs else { return };
        // SAFETY: an object of this thread. The page says below that all of it is to be shown.
        unsafe {
            let _ = place.SetOffsetX2(room[0] as f32);
            let _ = place.SetOffsetY2(room[1] as f32);
        }
        let (visual, device) = (place.as_raw(), under.device.as_raw());
        self.pages.place(self.page, Some(Place { visual, device, room, scale, small: false }));
    }
}

/// From now on this page shows in this node.
pub fn sit(doc: &mut Document, node: NodeId, pages: &Rc<Pages>, page: PageId) {
    if doc.native_slot(node).is_some() {
        return;
    }
    doc.set_painted(node, Hole::default());
    let seat = Seat { pages: pages.clone(), page, hangs: None, lies: None, moves: false };
    doc.native_slot_or_embed(node, || Box::new(Held(Rc::new(RefCell::new(seat)))));
}

/// Moves the pages with the picture.
#[derive(Default)]
pub struct Seats {
    layers: Vec<stencil_ui::NativeLayer>,
    holes: Vec<stencil_ui::NativeHole>,
    moves: Vec<Rc<RefCell<Seat>>>,
}

impl<A: 'static> Extension<A> for Seats {
    fn stage(&mut self, host: &Host, doc: &mut Document, now: f64) -> bool {
        let window = host.hwnd().get();
        #[cfg(feature = "measure")]
        crate::meter::edit::stage(doc, window);
        self.moves.clear();
        if under::held(window) {
            doc.wake_at(now);
        }
        if !holds_page(doc) {
            return under::held(window);
        }
        doc.native_layers(&mut self.layers, &mut self.holes);
        let scale = f64::from(doc.scale);
        for layer in &self.layers {
            let held = doc.native_slot(layer.node).and_then(|slot| slot.view.downcast_ref::<Held>());
            let Some(held) = held.map(|held| held.0.clone()) else { continue };
            let lies = layer.rect.map(|r| {
                let dots = |v: f32| (f64::from(v) * scale).round() as i32;
                let (left, top) = (dots(r.x), dots(r.y));
                ([left, top, dots(r.x + r.w) - left, dots(r.y + r.h) - top], scale * f64::from(layer.zoom))
            });
            let mut seat = held.borrow_mut();
            seat.moves |= seat.lies != lies;
            seat.lies = lies;
            if seat.moves {
                self.moves.push(held.clone());
            }
        }
        !self.moves.is_empty() || under::held(window)
    }

    fn present(&mut self, _: &mut Host, _: f64) {
        self.moves.drain(..).for_each(|seat| seat.borrow_mut().sit());
    }

    fn presented(&mut self, host: &Host, shown: bool) {
        if shown {
            under::shows(host.hwnd().get());
        }
    }
}

#[cfg(test)]
mod tests {
    use stencil_ui::{Key, Modifiers, NativeView};
    use stencil_window::{Backdrop, Doc};

    use super::holds_page;

    struct Page;
    impl NativeView for Page {
        fn kind(&self) -> &'static str {
            "page"
        }
    }

    #[test]
    fn changing_tabs_keeps_the_same_surface_until_the_last_page_closes() {
        let mut s = crate::tests::Screen::new();
        // Without a screen Windows gives nothing to lie under the window: it stays closed, and no page shows through.
        let screen = crate::tests::has_screen();
        assert_eq!(super::under::listen().is_ok(), screen);
        let open = if screen { Backdrop::Blur(0) } else { Backdrop::Opaque };
        if !screen {
            println!("NOT CHECKED: there is no screen here on which a page can lie under the window");
        }
        s.say("say Ready");
        s.until("an answer", |s| !s.all(".answer").is_empty());
        assert_eq!(s.window.backdrop(), Backdrop::Opaque);
        super::super::tests::page(&mut s);
        let node = s.one(".page-lies");
        s.window.ui.native_slot_or_embed(node, || Box::new(Page));
        assert_eq!(s.window.backdrop(), open);
        for _ in 0..4 {
            s.press(".tab:not(.on)");
            s.run(2600.0);
            assert_eq!(s.window.backdrop(), open, "Windows lost the page on return");
        }
        s.key(Key::Char('w'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        assert_eq!(s.window.backdrop(), Backdrop::Opaque);
    }

    #[test]
    fn only_a_page_in_sight_needs_a_place_on_the_screen() {
        let mut s = crate::tests::Screen::new();
        s.say("say Ready");
        s.until("an answer", |s| !s.all(".answer").is_empty());
        assert!(!holds_page(&s.window.ui), "words need nothing behind them");
        super::super::tests::page(&mut s);
        let node = s.one(".page-lies");
        s.window.ui.native_slot_or_embed(node, || Box::new(Page));
        s.run(64.0);
        assert!(holds_page(&s.window.ui));
        s.key(Key::Char('w'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        assert!(!holds_page(&s.window.ui), "its tab is closed");
    }
}
