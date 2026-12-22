//! The whole window without a screen: the sample story, a pointer, and frames as they would come.

use nova_model::{Act, Event, Id, Tool};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton, ScrollPhase};
use stencil_window::{Doc, Mode};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{
    App, Link, boot,
    state::{Held, Input, Land, Menu},
    view::{Do, all, markdown},
};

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

    fn key(&mut self, key: Key) {
        self.app.ui.handle_input(InputEvent::KeyDown {
            key,
            mods: Modifiers::default(),
            repeat: false,
            physical: Physical::default(),
        });
        self.run(32.0);
    }

    fn on(&mut self, input: Input) {
        self.app.view.shared.inbox.borrow_mut().push(input);
        self.run(32.0);
    }

    /// The key of a pane of the open tab.
    fn pane(&self, at: usize) -> u64 {
        self.app.view.shared.state.borrow().panes()[at].key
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

#[test]
fn sending_in_one_pane_leaves_the_other_where_it_was_scrolled() {
    let mut s = Screen::new();
    s.app.ui.set_viewport(1280.0, 300.0, 1.0);
    s.on(Input::Drop { held: Held::Session("uploads".into()), land: Land::In(1) });
    s.run(6000.0);
    let bodies = s.find("body");
    let body = bodies[0];
    assert_eq!(bodies.len(), 2);
    let far = s.app.ui.max_scroll(body).y;
    assert!(far > 60.0, "only {far} px to scroll");
    let (x, y) = s.point(body, 0.5);
    s.app.ui.handle_input(InputEvent::Wheel {
        x,
        y,
        dx: 0.0,
        dy: -4000.0,
        precise: true,
        phase: ScrollPhase::default(),
        momentum: ScrollPhase::default(),
        mods: Modifiers::default(),
    });
    s.run(100.0);
    assert_eq!(s.app.ui.node(body).scroll.y, 0.0);
    let pane = s.pane(1);
    s.on(Input::Typed { pane, text: "Go on".into() });
    s.on(Input::Send(pane));
    s.run(200.0);
    assert!(s.app.ui.node(body).scroll.y < 1.0, "it went to {}", s.app.ui.node(body).scroll.y);
}

#[test]
fn enter_opens_a_link() {
    let mut s = Screen::new();
    s.run(3000.0);
    let root = s.app.view.root();
    let node = s.app.ui.create(stencil_ui::Tag::Div);
    s.app.ui.append(root, node);
    markdown(&mut s.app.ui, node, "[The page](https://example.com/a)", &[]);
    s.run(32.0);
    let mut link = node;
    while s.app.ui.attr(link, "role").is_none() {
        link = s.app.ui.children(link)[0];
    }
    s.app.ui.focus(link);
    s.key(Key::Enter);
    assert_eq!(*s.app.view.shared.wishes.borrow(), [Do::Open("https://example.com/a".into())]);
}

#[test]
fn room_in_memory_is_made_without_a_pointer() {
    let mut s = Screen::new();
    let pane = s.pane(0);
    s.on(Input::Menu { menu: Menu::Memory, pane });
    s.key(Key::Tab);
    let on = s.app.ui.focused().unwrap();
    assert_eq!(s.app.ui.text_content(on), "Free up room");
    s.key(Key::Enter);
    let state = s.app.view.shared.state.borrow();
    assert_eq!(state.float, None);
    let used = state.panes()[0].show.chat().and_then(|id| state.talk(id)?.memory.clone()).unwrap();
    assert!(used.share() < 0.2, "{used:?}");
}

#[test]
fn the_lit_row_of_a_menu_stays_in_a_low_window() {
    let mut s = Screen::new();
    s.app.ui.set_viewport(640.0, 200.0, 1.0);
    let pane = s.pane(0);
    s.on(Input::Menu { menu: Menu::Model, pane });
    for _ in 0..7 {
        s.run(400.0);
        let lit = s.find("hi")[0];
        let r = s.app.ui.rect(lit).raw();
        assert!(r.y >= 0.0 && r.y + r.h <= 200.0, "the lit row is at {} to {}", r.y, r.y + r.h);
        let list = s.app.ui.parent(lit).unwrap();
        let l = s.app.ui.rect(list).raw();
        assert!(r.y >= l.y - 0.5 && r.y + r.h <= l.y + l.h + 0.5, "it is inside what its list shows");
        s.key(Key::Down);
    }
}

#[test]
fn escape_lets_go_of_what_is_held() {
    let mut s = Screen::new();
    let row = s.id("row-home");
    let from = s.point(row, 0.2);
    s.press(from);
    s.go((700.0, 300.0));
    s.run(32.0);
    s.key(Key::Escape);
    s.release((700.0, 300.0));
    s.run(32.0);
    assert_eq!(s.app.view.shared.state.borrow().panes().len(), 1, "nothing was dropped");
}

#[test]
fn another_session_from_the_add_menu_takes_the_letters_typed_next() {
    let mut s = Screen::new();
    let pane = s.pane(0);
    s.on(Input::Menu { menu: Menu::Add, pane });
    s.on(Input::Find(Some(pane)));
    s.app.ui.handle_input(InputEvent::Text("dra".into()));
    s.run(32.0);
    assert_eq!(
        s.app.view.shared.state.borrow().hits().first().map(|h| h.label.clone()).as_deref(),
        Some("Offline drafts")
    );
}

#[test]
fn the_keyboard_goes_to_the_main_message_when_its_pane_is_gone() {
    let mut s = Screen::new();
    s.on(Input::Drop { held: Held::Session("uploads".into()), land: Land::In(1) });
    let pane = s.pane(1);
    s.app.view.focus(&mut s.app.ui, pane);
    s.on(Input::Close(pane));
    s.run(400.0);
    let on = s.app.ui.focused().filter(|n| s.app.ui.contains(*n));
    let main = s.pane(0);
    s.app.view.focus(&mut s.app.ui, main);
    assert_eq!(on, s.app.ui.focused());
}

#[test]
fn a_notice_stands_clear_of_every_pane() {
    let mut s = Screen::new();
    s.app.view.shared.state.borrow_mut().apply(nova_model::Event::Link(nova_model::Link::Lost {
        why: "Nova's engine stopped.".into(),
        retry_in_ms: 500,
    }));
    s.run(400.0);
    let notice = s.find("oops")[0];
    let n = s.app.ui.rect(notice).raw();
    for pane in s.find("pane") {
        let p = s.app.ui.rect(pane).raw();
        assert!(n.y >= p.y + p.h, "the notice begins at {}, the pane ends at {}", n.y, p.y + p.h);
    }
    assert!(n.h > 0.0 && n.y + n.h <= 800.0);
}

/// A shell beside a chat, with the test as its engine.
struct Shell {
    s: Screen,
    id: Id,
    acts: UnboundedReceiver<Act>,
    tell: UnboundedSender<Event>,
    size: (u16, u16),
}

/// The key that means Ctrl on a PC and is a shell's own there.
const CTRL: Modifiers = Modifiers { shift: false, secondary: false, alt: false, primary: true, alt_right: false };

impl Shell {
    fn new() -> Self {
        let mut s = Screen::new();
        let (to, mut acts) = unbounded_channel();
        let (tell, events) = unbounded_channel();
        s.app.link = Some(Link { acts: to, events });
        s.on(Input::Side(Tool::Terminal));
        s.run(200.0);
        let opened = std::iter::from_fn(|| acts.try_recv().ok()).find_map(|act| match act {
            Act::TermOpen { id, cols, rows, .. } => Some((id, (cols, rows))),
            _ => None,
        });
        let (id, size) = opened.expect("a shell is asked for");
        Self { s, id, acts, tell, size }
    }

    fn print(&mut self, bytes: &[u8]) {
        self.tell.send(Event::Term { id: self.id.clone(), bytes: bytes.to_vec() }).unwrap();
        self.s.run(32.0);
    }

    /// What reached the shell since the last time.
    fn typed(&mut self) -> String {
        let acts = std::iter::from_fn(|| self.acts.try_recv().ok());
        let bytes = acts.filter_map(|act| match act {
            Act::TermWrite { bytes, .. } => Some(bytes),
            _ => None,
        });
        String::from_utf8(bytes.flatten().collect()).unwrap()
    }

    fn press(&mut self, key: Key, mods: Modifiers) {
        let physical = Physical::default();
        self.s.app.ui.handle_input(InputEvent::KeyDown { key, mods, repeat: false, physical });
        self.s.run(32.0);
    }

    fn grid(&self) -> NodeId {
        self.s.find("shell")[0]
    }
}

#[test]
fn a_shell_gets_the_answers_it_asks_the_window_for() {
    let mut t = Shell::new();
    assert!(t.size.0 > 20 && t.size.1 > 10, "{:?}", t.size);
    t.print(b"ab\x1b[6n");
    assert_eq!(t.typed(), "\x1b[1;3R");
    // Nobody but the person hands over what is on the clipboard.
    t.print(b"\x1b]52;c;?\x07");
    assert_eq!(t.typed(), "");
}

#[test]
fn a_shell_is_answered_while_the_window_is_minimised() {
    let mut t = Shell::new();
    t.tell.send(Event::Term { id: t.id.clone(), bytes: b"\x1b[6n".to_vec() }).unwrap();
    t.s.app.refresh();
    assert_eq!(t.typed(), "\x1b[1;1R");
}

#[test]
fn what_is_typed_and_pasted_goes_to_the_shell() {
    let mut t = Shell::new();
    t.s.app.ui.handle_input(InputEvent::Text("ls".into()));
    t.press(Key::Enter, Modifiers::default());
    assert_eq!(t.typed(), "ls\r");
    let paste = |t: &mut Shell| {
        let shared = t.s.app.view.shared.clone();
        shared.shells.paste(&mut t.s.app.ui, &t.id, "one\ntwo");
        t.s.run(32.0);
        t.typed()
    };
    assert_eq!(paste(&mut t), "one\rtwo");
    t.print(b"\x1b[?2004h");
    assert_eq!(paste(&mut t), "\x1b[200~one\ntwo\x1b[201~", "a program that asks for marks can tell it was pasted");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn ctrl_c_copies_what_is_selected_and_stops_the_program_otherwise() {
    let mut t = Shell::new();
    t.print(b"hello there");
    t.press(Key::Char('c'), CTRL);
    assert_eq!(t.typed(), "\x03");
    let grid = t.grid();
    let r = t.s.app.ui.rect(grid).raw();
    // Across the first line, from its start to well past its end.
    t.s.press((r.x + 10.0, r.y + 14.0));
    t.s.go((r.x + 60.0, r.y + 14.0));
    t.s.go((r.x + r.w - 20.0, r.y + 14.0));
    t.s.release((r.x + r.w - 20.0, r.y + 14.0));
    t.press(Key::Char('c'), CTRL);
    assert_eq!(t.typed(), "", "what is selected is copied instead");
    t.press(Key::Char('c'), CTRL);
    assert_eq!(t.typed(), "\x03", "and once only");
    t.press(Key::Char('v'), CTRL);
    assert_eq!(t.typed(), "");
    // The host turns that key into this.
    t.s.app.ui.handle_input(InputEvent::Paste("one\ntwo".into()));
    t.s.run(32.0);
    assert_eq!(t.typed(), "one\rtwo");
}

#[test]
fn a_shell_keeps_a_hundred_thousand_lines_to_the_last_ten_thousand() {
    let mut t = Shell::new();
    let text: String = (0..100_000).map(|i| format!("row {i}\r\n")).collect();
    for part in text.as_bytes().chunks(64 * 1024) {
        t.tell.send(Event::Term { id: t.id.clone(), bytes: part.to_vec() }).unwrap();
    }
    t.s.run(100.0);
    let shared = t.s.app.view.shared.clone();
    let kept = shared.shells.text(&t.id);
    assert!(kept.trim_end().ends_with("row 99999"), "{}", &kept[kept.len() - 40..]);
    let lines = kept.lines().count();
    assert!((10_000..10_200).contains(&lines), "{lines} lines");
}

#[test]
fn a_shell_changes_its_size_with_its_pane() {
    let mut t = Shell::new();
    t.s.app.ui.set_viewport(1280.0, 500.0, 1.0);
    t.s.run(400.0);
    let sizes = std::iter::from_fn(|| t.acts.try_recv().ok()).filter_map(|act| match act {
        Act::TermSize { cols, rows, .. } => Some((cols, rows)),
        _ => None,
    });
    let (cols, rows) = sizes.last().expect("the shell hears of it");
    assert!(cols == t.size.0 && rows < t.size.1, "{:?} to {:?}", t.size, (cols, rows));
}

#[test]
fn a_shell_opens_web_pages_and_nothing_else() {
    let mut t = Shell::new();
    for (page, opens) in [("https://example.com/a?b=1", true), ("file:///C:/a.exe", false)] {
        t.print(format!("\x1b[2J\x1b[H\x1b]8;;{page}\x1b\\{}\x1b]8;;\x1b\\", "link ".repeat(8)).as_bytes());
        let r = t.s.app.ui.rect(t.grid()).raw();
        let at = (r.x + 40.0, r.y + 14.0);
        t.s.go(at);
        t.s.press(at);
        t.s.release(at);
        t.s.run(32.0);
        let wishes = std::mem::take(&mut *t.s.app.view.shared.wishes.borrow_mut());
        assert_eq!(wishes, if opens { vec![Do::Open(page.into())] } else { vec![] });
    }
}
