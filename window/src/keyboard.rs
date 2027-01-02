//! An hour of use without a pointer. `NOVA_PICTURES=<folder>`, run with `--ignored`: it writes down what has the keyboard
//! at each stop, and draws it.

use std::fmt::Write;
use std::path::PathBuf;

use stencil_ui::{Key, Modifiers, NodeId};

use crate::changes::tests::shop;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

/// The keyboard is on this.
fn on(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, what))
}

fn tab_to(s: &mut Screen, what: &str) {
    for _ in 0..60 {
        if on(s, what) {
            return;
        }
        s.key(Key::Tab, NONE);
    }
    panic!("no Tab comes to {what}");
}

/// Two sessions, and the second one in front.
fn two() -> Screen {
    let mut s = Screen::new();
    for words in ["One", "Two"] {
        s.key(Key::Char('t'), CTRL);
        s.say(&format!("say {words}"));
        s.until(words, |s| s.says(".pane.on .answer").contains(words) && s.window.nova.desk.running().is_empty());
    }
    s.run(300.0);
    s
}

#[test]
fn escape_closes_a_menu_and_not_what_it_lies_over_and_one_is_where_one_was() {
    let mut s = Screen::new();
    s.key(Key::Char(','), CTRL);
    s.run(300.0);
    // While something is not set up they open there.
    s.press("#list-general");
    s.run(300.0);
    s.press("#list-browser");
    s.run(300.0);
    tab_to(&mut s, "#search-with");
    s.key(Key::Enter, NONE);
    s.run(300.0);
    assert!(!s.all(".pop").is_empty(), "the menu");
    s.key(Key::Escape, NONE);
    s.run(300.0);
    assert!(!s.all("#list-appearance").is_empty(), "the settings stay");
    assert!(on(&s, "#search-with"), "{}", at(&mut s));
    s.key(Key::Escape, NONE);
    s.run(300.0);
    assert!(s.all("#list-appearance").is_empty() && on(&s, "textarea"));
    // Over the pane as well.
    tab_to(&mut s, "[id^=plus-]");
    s.key(Key::Enter, NONE);
    s.run(300.0);
    s.key(Key::Escape, NONE);
    s.run(300.0);
    assert!(s.all(".pop").is_empty() && on(&s, "[id^=plus-]"), "{}", at(&mut s));
}

#[test]
fn a_sheet_keeps_tab_and_escape_leads_back_to_its_button() {
    let mut s = two();
    tab_to(&mut s, "[id^=model-]");
    s.key(Key::Enter, NONE);
    s.run(300.0);
    for _ in 0..25 {
        s.key(Key::Tab, NONE);
        let node = s.window.ui.focused().expect("something has the keyboard");
        assert!(s.window.ui.closest(node, ".sheet").is_some(), "under the sheet: {}", line(&mut s, node));
    }
    s.key(Key::Escape, NONE);
    s.run(300.0);
    assert!(on(&s, "[id^=model-]"), "{}", at(&mut s));
}

#[test]
fn sessions_are_one_stop_for_tab_and_the_arrows_go_through_them() {
    let mut s = two();
    let mut stops = 0;
    s.key(Key::Tab, NONE);
    for _ in 0..60 {
        stops += usize::from(on(&s, ".session button"));
        if on(&s, "textarea") {
            break;
        }
        s.key(Key::Tab, NONE);
    }
    assert_eq!(stops, 1);
    tab_to(&mut s, ".session .what");
    let label = |s: &mut Screen| at(s);
    assert!(label(&mut s).contains("Two"), "the one in front: {}", at(&mut s));
    s.key(Key::Down, NONE);
    assert!(label(&mut s).contains("One"), "{}", at(&mut s));
    s.key(Key::Right, NONE);
    assert!(on(&s, ".pin"), "{}", at(&mut s));
    s.key(Key::Right, NONE);
    assert!(on(&s, ".tick"));
    s.key(Key::Left, NONE);
    s.key(Key::Left, NONE);
    assert!(on(&s, ".what"));
    s.key(Key::F(10), SHIFT);
    s.run(300.0);
    assert!(s.says(".pop").contains("Rename"), "its menu: {}", s.says(".pop"));
    s.key(Key::Escape, NONE);
    s.run(300.0);
    assert!(on(&s, ".what"), "{}", at(&mut s));
    s.key(Key::Enter, NONE);
    s.run(300.0);
    assert!(s.says(".pane.on .answer").contains("One"));
}

#[test]
fn tabs_are_one_stop_and_delete_closes_one() {
    let mut s = two();
    tab_to(&mut s, ".tab");
    assert!(on(&s, ".tab.on"), "{}", at(&mut s));
    let count = s.window.nova.desk.tabs().len();
    s.key(Key::Left, NONE);
    assert!(on(&s, ".tab:not(.on)") && at(&mut s).contains("One"), "{}", at(&mut s));
    // The one in front is the stop of all of them.
    s.key(Key::Tab, NONE);
    assert!(on(&s, ".tab.on"), "{}", at(&mut s));
    s.key(Key::Tab, NONE);
    assert!(on(&s, "#new-tab"), "{}", at(&mut s));
    s.key(Key::Tab, SHIFT);
    tab_to(&mut s, ".tab");
    s.key(Key::Delete, NONE);
    s.run(300.0);
    assert_eq!(s.window.nova.desk.tabs().len(), count - 1);
    assert!(s.window.ui.focused().is_some(), "nothing has the keyboard");
}

/// Nova's talk lies over a part of the window and Tab goes on behind it. There the ring was drawn under the talk.
#[test]
fn what_tab_comes_to_never_lies_under_novas_talk() {
    let mut s = two();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.key(Key::Char('0'), CTRL);
    s.run(300.0);
    s.key(Key::Char('j'), CTRL);
    s.run(400.0);
    assert!(on(&s, ".reach-in textarea"), "{}", at(&mut s));
    let mut left = false;
    for _ in 0..40 {
        s.key(Key::Tab, NONE);
        s.run(400.0);
        let node = s.window.ui.focused().unwrap();
        let (x, y) = s.middle(node);
        let there = s.window.ui.hit_test(x, y).unwrap();
        let ui = &s.window.ui;
        let within = |it| ui.closest(it, ".reach-in").is_some();
        assert!(within(node) || !within(there), "under Nova's talk: {}", at(&mut s));
        left |= !within(node) && s.all(".reach-in").is_empty();
    }
    assert!(left, "nothing lay under it, so this test shows nothing");
    // One key, and it is there again.
    s.key(Key::Char('j'), CTRL);
    s.run(400.0);
    assert!(on(&s, ".reach-in textarea"), "{}", at(&mut s));
}

#[test]
fn the_inbox_has_the_keyboard_and_gets_it_back() {
    let mut s = two();
    s.key(Key::Char('0'), CTRL);
    s.run(300.0);
    assert!(on(&s, ".inbox"), "{}", at(&mut s));
    s.key(Key::Tab, NONE);
    assert!(on(&s, ".inbox button"), "Tab begins in it: {}", at(&mut s));
    // Out of it, and the same key leads back. No tab is in front, and Tab comes to them all the same.
    tab_to(&mut s, ".tab");
    s.key(Key::Char('0'), CTRL);
    s.run(300.0);
    assert!(on(&s, ".inbox"), "{}", at(&mut s));
    for (key, what) in [('k', "Find"), (',', "the settings"), ('j', "Nova")] {
        s.key(Key::Char(key), CTRL);
        s.run(300.0);
        s.key(Key::Escape, NONE);
        s.run(300.0);
        assert!(
            s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, ".inbox").is_some()),
            "after {what}: {}",
            at(&mut s)
        );
    }
}

#[test]
fn tab_does_not_go_under_novas_glass() {
    let mut s = two();
    s.key(Key::Char('j'), CTRL);
    s.run(300.0);
    for _ in 0..50 {
        s.key(Key::Tab, NONE);
        let node = s.window.ui.focused().expect("something has the keyboard");
        assert!(s.window.ui.closest(node, ".left, .beside-list").is_none(), "{}", line(&mut s, node));
    }
    s.key(Key::Char('j'), CTRL);
    s.run(300.0);
    tab_to(&mut s, ".session .what");
}

#[test]
fn from_the_field_of_the_models_tab_comes_to_the_effort() {
    let mut s = two();
    tab_to(&mut s, "[id^=model-]");
    s.key(Key::Enter, NONE);
    s.run(300.0);
    assert!(on(&s, ".models-field"));
    s.key(Key::Tab, NONE);
    assert!(on(&s, "[role=slider]"), "{}", at(&mut s));
}

#[test]
fn a_choice_in_the_settings_is_one_stop_and_the_arrows_go_through_it() {
    let mut s = Screen::new();
    s.key(Key::Char(','), CTRL);
    s.run(300.0);
    // While something is not set up they open there.
    s.press("#list-general");
    s.run(300.0);
    tab_to(&mut s, "#size-100");
    s.key(Key::Right, NONE);
    s.run(300.0);
    assert!(on(&s, "#size-110"), "{}", at(&mut s));
    assert!(!s.all("#list-appearance").is_empty() && !s.all("#size-100.on").is_empty(), "nothing is chosen yet");
    s.key(Key::Left, NONE);
    // What follows is a choice of its own, and so is what stands before it: the theme is the first of them.
    s.key(Key::Tab, NONE);
    assert!(on(&s, "[id^=lines-]"), "{}", at(&mut s));
    for next in ["[id^=size-]", "#glass-slide", "[id^=glass-][role=radio]", "[id^=frame-]"] {
        s.key(Key::Tab, Modifiers { shift: true, ..NONE });
        assert!(on(&s, next), "{next}: {}", at(&mut s));
    }
}

#[test]
fn who_comes_to_the_changes_by_key_sees_which_part_the_keys_are_for() {
    let mut s = Screen::new();
    let work = shop(s.folder());
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned())));
    s.key(Key::Char('t'), CTRL);
    let thing = s.window.nova.here().unwrap();
    let id = s.window.nova.desk.projects().iter().find(|it| it.name == "Shop").unwrap().id;
    s.window.nova.act(|d| d.choose_project(thing, id));
    s.say("edit cart.ts export const a = 1\nsay Done.");
    s.until("it rests", |s| !s.all(".proof-lines").is_empty() && s.window.nova.desk.running().is_empty());
    tab_to(&mut s, ".proof-lines");
    s.key(Key::Enter, NONE);
    tab_to(&mut s, ".proof-file");
    s.key(Key::Enter, NONE);
    s.until("the changes", |s| !s.all(".ch-page.keys .here").is_empty());
}

/// What has the keyboard, in one line, and whether one sees it.
fn at(s: &mut Screen) -> String {
    let Some(node) = s.window.ui.focused() else { return "NOTHING".into() };
    line(s, node)
}

fn line(s: &mut Screen, node: NodeId) -> String {
    let attr =
        |what: &str| s.window.ui.attr(node, what).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
    let (id, class, label, tag) =
        (attr("id"), attr("class"), attr("aria-label"), format!("{:?}", s.window.ui.node(node).tag()));
    let words: String = s.window.ui.text_content(node).chars().take(40).collect();
    let view = s.window.ui.viewport;
    let [x, y, w, h] = s.rect(node);
    let seen = if w < 2.0 || h < 2.0 {
        "NO PLACE"
    } else if x < 0.0 || y < 0.0 || x + w > view.w + 1.0 || y + h > view.h + 1.0 {
        "OUTSIDE"
    } else {
        ""
    };
    format!("{tag} #{id} .{class} [{label}] {words:?} {x:.0},{y:.0} {w:.0}x{h:.0} {seen}")
}

struct Walk {
    folder: PathBuf,
    wide: f32,
    log: String,
    n: usize,
}

impl Walk {
    fn stop(&mut self, s: &mut Screen, name: &str) {
        s.run(400.0);
        self.n += 1;
        let at = at(s);
        writeln!(self.log, "== {:02} {name}: {at}", self.n).unwrap();
        s.picture(&self.folder.join(format!("key-{:02}-{name}-{}.png", self.n, self.wide)));
    }

    /// Everything Tab comes to from here until it is back, and whether the picture shows where one is.
    fn round(&mut self, s: &mut Screen, most: usize) {
        let first = s.window.ui.focused();
        let mut was = s.image();
        let mut before = was.clone();
        let mut last = ([0.0; 4], 0);
        for n in 0..most {
            s.key(Key::Tab, NONE);
            s.run(250.0);
            let (says, now) = (at(s), s.image());
            let node = s.window.ui.focused();
            let seen = node.map_or(0, |node| {
                let ([x, y, w, h], wide) = (s.rect(node).map(|it| it * 2.0), now.width as usize);
                let (left, right) = ((x - 10.0).max(0.0) as usize, ((x + w + 10.0) as usize).min(wide));
                let (top, foot) = ((y - 10.0).max(0.0) as usize, ((y + h + 10.0) as usize).min(now.height as usize));
                let differs = |i: usize| {
                    let (a, b) = (now.pixels[i], was.pixels[i]);
                    a.0[0].abs_diff(b.0[0]).max(a.0[2].abs_diff(b.0[2])) > 12
                };
                (top..foot).flat_map(|y| (left..right).map(move |x| y * wide + x)).filter(|i| differs(*i)).count()
            });
            // What scrolls brings the next one to the same place, and there the ring looks as it did.
            let place = node.map_or([0.0; 4], |node| s.rect(node));
            let same = seen < 60 && place == last.0;
            last = (place, if same { last.1 } else { seen });
            let seen = last.1;
            // A ring that something cuts off is missing in the middle of one of the sides. A field has a caret, a line a grip.
            let ring = node.filter(|_| seen >= 60 && !same).filter(|it| {
                !s.window.ui.matches(*it, "textarea, input, [role=separator], [role=document], [role=slider]")
            });
            let cut = ring.is_some_and(|node| {
                let [x, y, w, h] = s.rect(node).map(|it| it * 2.0);
                let differs = |x: f32, y: f32| {
                    let i = y.clamp(0.0, now.height as f32 - 1.0) as usize * now.width as usize
                        + x.clamp(0.0, now.width as f32 - 1.0) as usize;
                    // The one before may have its ring on the same side.
                    [&was, &before].iter().any(|it| now.pixels[i].0[0].abs_diff(it.pixels[i].0[0]) > 12)
                };
                let near = |at: &dyn Fn(f32) -> (f32, f32)| {
                    (-14..14).any(|by| {
                        let (x, y) = at(by as f32);
                        differs(x, y)
                    })
                };
                let (across, down) = (x + w / 2.0, y + h / 2.0);
                ![
                    near(&|by| (x + by, down)),
                    near(&|by| (x + w + by, down)),
                    near(&|by| (across, y + by)),
                    near(&|by| (across, y + h + by)),
                ]
                .iter()
                .all(|it| *it)
            });
            if cut {
                self.log += "   CUT\n";
            }
            writeln!(
                self.log,
                "   tab {n}: {}{says}",
                if seen < 60 { format!("NOT SEEN ({seen}) ") } else { String::new() }
            )
            .unwrap();
            stencil_image::write_png(
                &self.folder.join(format!("stop-{:02}-{n:02}-{}.png", self.n, self.wide)),
                now.width,
                now.height,
                &now.pixels,
            )
            .unwrap();
            before = std::mem::replace(&mut was, now);
            if node == first {
                return;
            }
        }
    }

    fn key(&mut self, s: &mut Screen, key: Key, mods: Modifiers, name: &str) {
        s.key(key, mods);
        self.stop(s, name);
    }

    /// Tab until this has it.
    fn to(&mut self, s: &mut Screen, what: &str) -> bool {
        for n in 0..80 {
            if s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, what)) {
                writeln!(self.log, "   {n} tabs to {what}").unwrap();
                return true;
            }
            s.key(Key::Tab, NONE);
        }
        writeln!(self.log, "   NEVER {what}").unwrap();
        false
    }
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_without_a_pointer_wide() {
    hour(1440.0, 900.0);
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_without_a_pointer_narrow() {
    hour(900.0, 700.0);
}

fn hour(wide: f32, high: f32) {
    let w =
        &mut Walk { folder: PathBuf::from(std::env::var("NOVA_PICTURES").unwrap()), wide, log: String::new(), n: 0 };
    let mut s = Screen::new();
    let s = &mut s;
    s.window.ui.set_viewport(w.wide, high, 2.0);
    let work = shop(s.folder());
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned())));
    s.until("agents", |s| s.all(".agents-come").is_empty());
    w.stop(s, "open");
    w.round(s, 40);
    w.key(s, Key::Char('t'), CTRL, "new");
    // The folder.
    if w.to(s, "[id^=project-]") {
        w.stop(s, "at-project");
        w.key(s, Key::Enter, NONE, "projects");
        w.key(s, Key::Down, NONE, "projects-down");
        w.key(s, Key::Escape, NONE, "projects-escape");
        w.key(s, Key::Enter, NONE, "projects-again");
        w.key(s, Key::Down, NONE, "projects-down-again");
        w.key(s, Key::Enter, NONE, "project-chosen");
    }
    if w.to(s, "[id^=model-]") {
        w.key(s, Key::Enter, NONE, "models");
        w.round(s, 12);
        w.to(s, ".sheet input");
        w.key(s, Key::Down, NONE, "models-down");
        w.key(s, Key::Up, NONE, "models-up");
        w.key(s, Key::Enter, NONE, "model-chosen");
        w.key(s, Key::Escape, NONE, "model-escape");
    }
    w.to(s, "textarea");
    s.say("ran cargo test => 12 passed\nedit cart.ts export const a = 1\nedit bank.ts export const b = 2\nsay Two files.\nchoose Which one? The left one, The right one, Neither");
    s.until("it asks", |s| !s.all(".question").is_empty());
    w.stop(s, "asks");
    w.round(s, 30);
    s.types("2");
    w.key(s, Key::Enter, NONE, "answered-by-2");
    if !s.all(".question:not(.question-goes)").is_empty() {
        s.backspace();
        w.to(s, ".pill");
        w.key(s, Key::Enter, NONE, "answered-by-enter");
    }
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    w.stop(s, "rests");
    w.round(s, 30);
    if w.to(s, ".proof-lines") {
        w.key(s, Key::Enter, NONE, "changed-lines");
        w.to(s, ".proof-file");
        w.key(s, Key::Enter, NONE, "changes");
        s.live(1500.0, |_, _| ());
        w.stop(s, "changes-there");
        w.round(s, 40);
        w.to(s, "[id^=changes-]:not(textarea, button)");
        w.key(s, Key::Down, NONE, "changes-down");
        w.key(s, Key::Enter, NONE, "changes-kept");
        s.live(500.0, |_, _| ());
        w.key(s, Key::Delete, NONE, "changes-dropped");
        s.live(800.0, |_, _| ());
        w.stop(s, "changes-decided");
        w.key(s, Key::Escape, NONE, "changes-escape");
        w.key(s, Key::Char('w'), CTRL, "changes-closed");
    }
    w.key(s, Key::Char('t'), CTRL, "new-page");
    s.say("example.test/start");
    w.stop(s, "page");
    w.key(s, Key::Char('l'), CTRL, "page-address");
    w.key(s, Key::Escape, NONE, "page-address-escape");
    w.key(s, Key::Char('f'), CTRL, "page-find");
    w.key(s, Key::Escape, NONE, "page-find-escape");
    w.key(s, Key::Char('w'), CTRL, "page-closed");
    w.key(s, Key::Char('t'), CTRL, "new-terminal");
    if w.to(s, "#new-terminal") {
        w.key(s, Key::Enter, NONE, "terminal");
        s.live(800.0, |_, _| ());
        w.stop(s, "terminal-there");
        w.key(s, Key::Escape, NONE, "terminal-escape");
        w.key(s, Key::Tab, NONE, "terminal-tab");
        w.key(s, Key::Char('w'), CTRL, "terminal-closed");
    }
    // One that waits, for the Inbox.
    w.key(s, Key::F(2), NONE, "name");
    s.types("Till");
    w.key(s, Key::Escape, NONE, "name-escape");
    w.key(s, Key::F(2), NONE, "name-again");
    w.key(s, Key::Enter, NONE, "name-enter");
    s.key(Key::Char('t'), CTRL);
    s.say("choose Which till? Left, Right");
    s.until("it asks", |s| !s.all(".question").is_empty());
    w.key(s, Key::Char('0'), CTRL, "inbox-waits");
    w.round(s, 34);
    w.key(s, Key::Char('0'), CTRL, "inbox-key-again");
    w.key(s, Key::Char('0'), CTRL, "inbox-and-again");
    w.key(s, Key::Down, NONE, "inbox-waits-down");
    w.key(s, Key::Char('1'), NONE, "inbox-waits-answered");
    w.key(s, Key::Enter, NONE, "inbox-waits-enter");
    for key in ['0', 'k', ',', 'j'] {
        let name = match key {
            '0' => "inbox",
            'k' => "find",
            ',' => "settings",
            _ => "nova",
        };
        w.key(s, Key::Char(key), CTRL, name);
        w.round(s, 24);
        w.key(s, Key::Down, NONE, &format!("{name}-down"));
        w.key(s, Key::Escape, NONE, &format!("{name}-escape"));
        if name == "inbox" {
            w.key(s, Key::Escape, NONE, "inbox-escape-again");
        }
    }
    w.key(s, Key::Tab, SHIFT, "back-from-the-box");
    for n in 0..8 {
        w.key(s, Key::Char('w'), CTRL, &format!("close-{n}"));
        writeln!(w.log, "   {} tabs", s.window.nova.desk.tabs().len()).unwrap();
    }
    std::fs::write(w.folder.join(format!("key-{wide}.txt")), &w.log).unwrap();
}
