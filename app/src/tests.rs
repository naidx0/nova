//! The whole window without a screen: the sample story, a pointer, and frames as they would come.

use nova_model::Id;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton};
use stencil_window::{Doc, Mode};

use super::{App, boot, view::all};

struct Screen {
    app: App,
    now: f64,
}

impl Screen {
    fn new() -> Self {
        let mut app = boot(&["--demo".into()], Mode::Headless).unwrap();
        app.ui.set_viewport(1280.0, 800.0, 1.0);
        let mut screen = Self { app, now: 0.0 };
        screen.run(400.0);
        screen
    }

    /// Lets time pass, 60 frames a second.
    fn run(&mut self, ms: f64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += 16.0;
            self.app.ui.now = self.now;
            self.app.tick(self.now);
            stencil_window::update(&mut self.app, self.now);
        }
    }

    fn find(&self, class: &str) -> Vec<NodeId> {
        all(&self.app.ui, self.app.view.root(), class)
    }

    fn id(&self, id: &str) -> NodeId {
        self.app.ui.get_element_by_id(id).unwrap()
    }

    /// A point in a node, by its share of the width.
    fn point(&mut self, node: NodeId, share: f32) -> (f32, f32) {
        let r = self.app.ui.rect(node).raw();
        (r.x + r.w * share, r.y + r.h / 2.0)
    }

    fn go(&mut self, (x, y): (f32, f32)) {
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        self.app.ui.handle_input(InputEvent::PointerMove { x, y, pointer, mods });
    }

    fn press(&mut self, (x, y): (f32, f32)) {
        self.go((x, y));
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        self.app.ui.handle_input(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    }

    fn release(&mut self, (x, y): (f32, f32)) {
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        self.app.ui.handle_input(InputEvent::PointerUp { x, y, button, pointer, mods });
    }

    fn click(&mut self, node: NodeId) {
        let at = self.point(node, 0.5);
        self.press(at);
        self.release(at);
        self.run(32.0);
    }

    fn tabs(&self) -> Vec<Id> {
        let state = self.app.view.shared.state.borrow();
        state.desk().tabs.iter().filter_map(|t| t[0].show.chat().cloned()).collect()
    }
}

#[test]
fn a_click_hides_the_details_until_another_session_is_pointed_at() {
    let mut s = Screen::new();
    let shown = |s: &Screen| s.find("tipc").iter().any(|n| s.app.ui.has_class(*n, "v"));
    let (home, drafts) = (s.id("row-home"), s.id("row-drafts"));
    let at = s.point(home, 0.3);
    s.go(at);
    s.run(600.0);
    assert!(shown(&s));
    s.click(home);
    s.run(900.0);
    assert!(!shown(&s), "a click is not a wish to read about it");
    s.go((700.0, 300.0));
    s.run(300.0);
    let at = s.point(home, 0.3);
    s.go(at);
    s.run(900.0);
    assert!(!shown(&s), "nor is coming back to the same one");
    let at = s.point(drafts, 0.3);
    s.go(at);
    s.run(900.0);
    assert!(shown(&s));
}

#[test]
fn a_chat_at_its_last_line_stays_there_when_the_trace_opens_below_it() {
    let mut s = Screen::new();
    s.app.ui.set_viewport(720.0, 420.0, 1.0);
    s.run(6000.0);
    let body = s.find("body")[0];
    let left = |s: &Screen| s.app.ui.max_scroll(body).y - s.app.ui.node(body).scroll.y;
    let before = s.app.ui.max_scroll(body).y;
    assert!(before > 0.0 && left(&s) < 1.0);
    let graph = s.find("do")[0];
    s.click(graph);
    for _ in 0..30 {
        s.run(16.0);
        assert!(left(&s) < 1.0, "{} px short", left(&s));
    }
    assert!(s.app.ui.max_scroll(body).y > before + 20.0, "the trace took some room");
}

#[test]
fn letters_typed_right_after_opening_search_go_into_it() {
    let mut s = Screen::new();
    let mods = Modifiers { primary: true, ..Modifiers::default() };
    s.app.ui.handle_input(InputEvent::KeyDown {
        key: Key::Char('k'),
        mods,
        repeat: false,
        physical: Physical::default(),
    });
    s.app.ui.handle_input(InputEvent::Text("dra".into()));
    s.run(32.0);
    let state = s.app.view.shared.state.borrow();
    assert_eq!(state.hits().first().map(|h| h.label.as_str()), Some("Offline drafts"));
    assert_eq!(state.draft(&state.panes()[0].show), "");
}

#[test]
fn a_fast_drag_swaps_once_and_the_next_click_counts() {
    let mut s = Screen::new();
    assert_eq!(s.tabs(), ["cart", "uploads", "home"]);
    let tabs = s.find("tab");
    let (from, to) = (s.point(tabs[0], 0.4), s.point(tabs[1], 0.5));
    s.press(from);
    s.go((from.0 + 20.0, from.1));
    // Twice before a frame, then on while the tabs still slide.
    s.go(to);
    s.go(to);
    for _ in 0..12 {
        s.run(16.0);
        s.go(to);
        assert_eq!(s.tabs(), ["uploads", "cart", "home"]);
    }
    s.release(to);
    s.run(16.0);
    let home = s.find("tab")[2];
    let button = s.app.ui.children(home)[0];
    s.click(button);
    assert_eq!(s.app.view.shared.state.borrow().desk().cur, 2);
}

#[test]
fn a_session_picked_up_and_put_back_does_not_open() {
    let mut s = Screen::new();
    let home = s.id("row-home");
    let (from, to) = (s.point(home, 0.2), s.point(home, 0.7));
    s.press(from);
    s.go(to);
    s.run(32.0);
    s.release(to);
    s.run(32.0);
    let shows = |s: &Screen| s.app.view.shared.state.borrow().panes()[0].show.chat().cloned();
    assert_eq!(shows(&s).as_deref(), Some("cart"));
    s.click(home);
    assert_eq!(shows(&s).as_deref(), Some("home"));
}

#[test]
fn what_opens_from_the_chat_box_stands_clear_of_the_row_above_it() {
    let mut s = Screen::new();
    let home = s.id("row-home");
    s.click(home);
    s.run(400.0);
    let row = s.find("dk")[0];
    let top = s.app.ui.rect(row).raw().y;
    let pane = s.app.view.shared.state.borrow().panes()[0].key;
    for menu in ["Memory", "Model", "Add"] {
        let button = s.id(&format!("menu-{menu}-{pane}"));
        s.click(button);
        s.run(400.0);
        let float = s.id("float");
        let r = s.app.ui.rect(float).raw();
        assert!((r.y + r.h - (top - 8.0)).abs() < 0.6, "{menu} ends at {}, the row begins at {top}", r.y + r.h);
        s.app.ui.handle_input(InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::default(),
            repeat: false,
            physical: Physical::default(),
        });
        s.run(400.0);
    }
}
