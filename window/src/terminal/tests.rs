//! A real shell in the real engine, in the window without a screen.

use std::cell::Cell as Held;

use nova_desk::View;
use nova_model::terminal::Mouse;
use nova_model::{Act, ActId, Do, Kind, ThingId, Up, WorkspaceId};
use stencil_ui::{Code, InputEvent, Key, Modifiers, Physical, Pointer, PointerButton, ScrollPhase};

use super::{MAC, Terminals};
use crate::nova::box_id;
use crate::tests::Screen;

pub const SH: &str = if cfg!(windows) { "C:/Program Files/Git/bin/bash.exe" } else { "/bin/sh" };
/// It says again what is typed, and runs none of it.
const REPEATS: &str = if cfg!(windows) { "C:/Program Files/Git/usr/bin/cat.exe" } else { "/bin/cat" };

thread_local! {
    /// What a terminal that the window starts by itself has as its shell.
    pub static SHELL: Held<&'static str> = const { Held::new(REPEATS) };
}

/// The commands that the engine was asked to run.
pub fn first(s: &Screen) -> Vec<String> {
    s.window.nova.see::<Terminals>().asked.values().map(|it| it.command.clone()).collect()
}

const NONE: Modifiers = Modifiers { shift: false, secondary: false, alt: false, primary: false, alt_right: false };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
/// Control, for the shell.
const CTRL: Modifiers = if MAC { Modifiers { secondary: true, ..NONE } } else { Modifiers { primary: true, ..NONE } };

fn make(s: &mut Screen, shell: &str) -> ThingId {
    let (id, workspace) = (ThingId::new(), WorkspaceId::new());
    let kind = Kind::Terminal { shell: Some(shell.into()) };
    let name = "Shop".to_string();
    for act in [
        Act::MakeWorkspace { id: workspace, name: name.clone(), folder: None },
        Act::Make { id, workspace, kind, name: Some(name) },
    ] {
        s.window.nova.ask(id, Up::Do(Do { id: ActId::new(), act }));
    }
    super::then(&mut s.window.nova, id, "echo the first command".into());
    s.until("the terminal in the list", |s| s.window.nova.desk.thing(id).is_some());
    show(s, id);
    id
}

fn show(s: &mut Screen, id: ThingId) {
    s.window.nova.act(|d| d.go(View::Thing(id)));
    s.window.nova.focus_box();
    s.run(48.0);
}

/// A new terminal in the middle of the window.
pub fn shell(s: &mut Screen) -> ThingId {
    let id = make(s, SH);
    until(s, id, "its first command", |s| screen(s, id).contains("\nthe first command\n"));
    id
}

fn until(s: &mut Screen, id: ThingId, what: &str, so: impl Fn(&Screen) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !so(s) {
        assert!(std::time::Instant::now() < end, "never: {what}\n{}", screen(s, id));
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.run(48.0);
}

/// Rows and columns, as its engine has them.
pub fn size(s: &Screen, id: ThingId) -> (u16, u16) {
    super::seen(&s.window.nova, id).map_or((0, 0), |pane| (pane.edges().1, pane.edges().2))
}

/// The rows in sight, as they are painted.
pub fn screen(s: &Screen, id: ThingId) -> String {
    let Some(pane) = super::seen(&s.window.nova, id) else { return String::new() };
    let start = pane.top() as u64;
    let rows = (start..start + u64::from(pane.edges().1)).filter_map(|n| pane.copy.row(n));
    rows.map(|r| format!("{}\n", r.row.text)).collect()
}

/// Git's shell on Windows swallows letters while it takes in a new size. It is done with that once it answers an empty
/// line. The first Enter only brings the view back to the end, where the answers stand.
fn awake(s: &mut Screen, id: ThingId) {
    let prompts = |s: &Screen| screen(s, id).lines().filter(|row| row.trim_end().ends_with(['$', '%', '#'])).count();
    s.key(Key::Enter, NONE);
    s.run(48.0);
    let before = prompts(s);
    for _ in 0..20 {
        s.key(Key::Enter, NONE);
        for _ in 0..200 {
            s.frame();
            if prompts(s) > before {
                return s.run(48.0);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    panic!("the shell does not answer an empty line\n{}", screen(s, id));
}

fn line(s: &mut Screen, words: &str) {
    s.say(words);
}

/// Where this cell is in the window.
fn cell(s: &Screen, id: ThingId, col: u16, row: u16) -> (f32, f32) {
    let cell = super::seen(&s.window.nova, id).unwrap().cell;
    let r = s.window.ui.rect_now(s.one(".term-rows")).raw();
    (r.x + (f32::from(col) + 0.4) * cell.wide, r.y + (f32::from(row) + 0.5) * cell.high)
}

fn down(s: &mut Screen, (x, y): (f32, f32), clicks: u32, mods: Modifiers) {
    let pointer = Pointer::default();
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks, pointer, mods });
    s.frame();
}

fn up(s: &mut Screen, (x, y): (f32, f32), mods: Modifiers) {
    s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer: Pointer::default(), mods });
    s.run(32.0);
}

fn press(s: &mut Screen, at: (f32, f32), clicks: u32) {
    down(s, at, clicks, NONE);
    up(s, at, NONE);
}

/// Cmd and this letter on a Mac, Ctrl and Shift elsewhere.
fn command(s: &mut Screen, letter: char) {
    s.key(Key::Char(letter), Modifiers { primary: true, shift: !MAC, ..NONE });
}

/// More than the window has: the engine gives it.
fn comes(s: &mut Screen) -> String {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(words) = s.clipboard() {
            return words;
        }
        assert!(std::time::Instant::now() < end, "nothing was copied");
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn copies(s: &mut Screen) -> String {
    command(s, 'c');
    s.clipboard().unwrap_or_default()
}

fn wheel(s: &mut Screen, (x, y): (f32, f32), dy: f32) {
    let phase = ScrollPhase::default();
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods: NONE });
    s.run(48.0);
}

/// The line of the menu that begins with this.
#[cfg(not(windows))]
fn choose(s: &mut Screen, says: &str) {
    let all = s.all(".pop:not(.closing) .mi");
    let line = all.into_iter().find(|it| s.window.ui.text_content(*it).trim().starts_with(says));
    s.press_with(line.unwrap_or_else(|| panic!("no {says} in {}", s.says(".mi"))), PointerButton::Primary);
}

/// The cursor is drawn as that of the one with the keyboard.
fn holds(s: &Screen, id: ThingId) -> bool {
    let rows = s.one(&format!(".term:has(#box-{id}) .term-rows"));
    s.window.ui.painted::<super::draw::Grid>(rows).unwrap().holds()
}

/// The row on the screen that says this.
fn row_of(s: &Screen, id: ThingId, words: &str) -> u16 {
    let at = screen(s, id).lines().position(|l| l == words);
    at.unwrap_or_else(|| panic!("no row {words:?} in\n{}", screen(s, id))) as u16
}

/// A screen with history and a last word, without a process or a system clipboard.
fn finished() -> super::Pane {
    let cell = super::Cell { wide: 8.0, high: 16.0, scale: 1.0 };
    let mut pane = super::Pane::new([640.0, 320.0], cell);
    let mut screen = nova_terminal::Screen::new(super::cells(pane.size, cell), nova_model::RunId::new(), 1);
    screen.take("row\r\n".repeat(40).as_bytes());
    screen.take(b"finished");
    let mut frame = screen.frame(&mut Default::default()).unwrap();
    frame.ended = Some("Done".into());
    pane.copy.hear(super::TerminalDown::Frame(Box::new(frame)));
    pane
}

#[test]
fn a_hidden_terminal_keeps_its_rows_until_it_is_deleted() {
    let mut s = Screen::new();
    let id = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.start(id, Kind::Terminal { shell: Some(REPEATS.into()) }, "Shop");
        d.new_tab(nova_desk::Strip::Agent);
    });
    s.window.nova.my::<Terminals>().all.insert(id, finished());
    super::then(&mut s.window.nova, id, "echo waiting".into());
    s.frame();
    assert!(s.window.nova.desk.thing(id).is_some());
    assert!(screen(&s, id).contains("finished"));
    assert_eq!(first(&s), ["echo waiting"]);
    s.window.nova.act(|d| d.delete(id));
    s.until("the terminal went", |s| s.window.nova.desk.thing(id).is_none());
    s.frame();
    assert!(super::seen(&s.window.nova, id).is_none());
    assert!(first(&s).is_empty());
}

/// A program writes it while the person is somewhere else, and what they copied there stays.
#[test]
fn what_a_program_copies_comes_only_while_the_window_is_in_sight() {
    let mut s = Screen::new();
    let id = ThingId::new();
    s.window.nova.my::<Terminals>().all.insert(id, super::Pane { open: true, ..finished() });
    let mut copies = |s: &mut Screen, unseen: bool, open: bool, text: &str| {
        s.window.nova.unseen = unseen;
        s.window.nova.my::<Terminals>().all.get_mut(&id).unwrap().open = open;
        super::hear(&mut s.window.nova, id, super::TerminalDown::Copy { text: text.into() });
        s.window.nova.unseen = false;
        s.frame();
        s.clipboard()
    };
    assert_eq!(copies(&mut s, false, true, "one").as_deref(), Some("one"));
    assert_eq!(copies(&mut s, true, true, "two"), None);
    assert_eq!(copies(&mut s, false, false, "three"), None);
}

#[cfg(windows)]
#[test]
fn ctrl_c_copies_a_selection_after_exit() {
    let mut s = Screen::new();
    let id = ThingId::new();
    let mut pane = finished();
    let at = (pane.last(), 1);
    pane.picked = Some(super::Picked::new(&pane.copy, at, at, super::Unit::Word));
    s.window.nova.my::<Terminals>().all.insert(id, pane);
    super::key(&mut s.window.nova, id, super::KeyEvent::new(Key::Char('c'), CTRL.into(), Some('c')));
    s.frame();
    assert_eq!(s.clipboard().as_deref(), Some("finished"));
    assert!(super::seen(&s.window.nova, id).unwrap().picked.is_none());
}

#[test]
fn a_late_find_cannot_move_a_terminal_after_escape() {
    let mut s = Screen::new();
    let id = ThingId::new();
    let mut pane = finished();
    let era = pane.copy.now.as_ref().unwrap().era;
    let found = || super::TerminalDown::Found { text: "row".into(), era, places: vec![(0, 0, 3)], more: false };
    pane.find = Some(super::Find { words: "row".into(), asked: "row".into(), at: None });
    s.window.nova.my::<Terminals>().all.insert(id, pane);
    let n = &mut s.window.nova;
    super::hear(n, id, found());
    assert_eq!(super::seen(n, id).unwrap().at, Some(0.0));
    super::pane(n, id).unwrap().at = None;
    super::find(n, id, false);
    super::hear(n, id, found());
    let pane = super::seen(n, id).unwrap();
    assert_eq!(pane.at, None);
    assert!(pane.copy.found.is_none());
    super::find(n, id, true);
    super::pane(n, id).unwrap().find.as_mut().unwrap().words = "new".into();
    super::hear(n, id, found());
    assert!(super::seen(n, id).unwrap().copy.found.is_none());
}

#[test]
fn a_person_types_scrolls_back_and_finds_the_shell_again_in_the_next_window() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "stty size; echo answer $((6 * 7))");
    until(&mut s, id, "the answer", |s| screen(s, id).contains("\nanswer 42\n"));
    let (_, rows, cols, _) = super::seen(&s.window.nova, id).unwrap().edges();
    assert!(rows > 20 && cols > 80, "{rows} {cols}");
    assert!(screen(&s, id).contains(&format!("\n{rows} {cols}\n")), "the shell knows the size: {}", screen(&s, id));

    line(&mut s, "i=0; while [ $i -lt 300 ]; do i=$((i+1)); echo row $i; done");
    until(&mut s, id, "all rows", |s| screen(s, id).contains("\nrow 300\n"));
    assert!(s.all(".term-thumb").is_empty());
    s.key(Key::Home, SHIFT);
    // All of them: those further up come from the engine one part after the other.
    until(&mut s, id, "the first rows", |s| {
        screen(s, id).contains("answer 42") && screen(s, id).lines().count() == usize::from(rows)
    });
    assert_eq!(s.all(".term-thumb").len(), 1, "it says that this is further up");
    let before = screen(&s, id);
    super::write(&mut s.window.nova, id, b"echo more\n");
    until(&mut s, id, "more at the end", |s| {
        let pane = super::seen(&s.window.nova, id).unwrap();
        (pane.edges().0..=pane.last()).any(|n| pane.copy.row(n).is_some_and(|r| &*r.row.text == "more"))
    });
    assert_eq!(screen(&s, id), before, "it stays where the person reads");
    let middle = cell(&s, id, 10, 10);
    wheel(&mut s, middle, 44.0);
    assert_ne!(screen(&s, id), before, "the wheel goes on from there");
    line(&mut s, "echo typed");
    until(&mut s, id, "the end again", |s| screen(s, id).contains("\ntyped\n"));
    line(&mut s, "clear; echo last");
    until(&mut s, id, "the last", |s| {
        screen(s, id).starts_with("last\n") && screen(s, id).trim_end().ends_with(['$', '%', '#'])
    });
    let last = screen(&s, id);

    let mut s = s.again();
    show(&mut s, id);
    until(&mut s, id, "the same screen", |s| screen(s, id) == last);
}

#[test]
fn from_a_shell_a_person_gets_to_nova_by_key_and_the_shell_keeps_its_own() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    let here = |s: &Screen| s.window.nova.desk.front();
    // The shell's: what was typed is taken back, and a new line. `/bin/sh` has only the keys of the system.
    s.types("echo one");
    s.key(Key::Char('u'), CTRL);
    s.types("echo two");
    s.key(Key::Char('j'), CTRL);
    until(&mut s, id, "only two", |s| screen(s, id).contains("\ntwo\n"));
    assert!(!screen(&s, id).contains("\none\n") && here(&s) == View::Thing(id));

    s.key(Key::Char('t'), Modifiers { primary: true, ..NONE });
    assert_ne!(here(&s), View::Thing(id), "a new tab");
    s.types("words");
    let new = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(new).text, "words", "and its box has the keyboard");
    show(&mut s, id);
    let field = s.window.ui.get_element_by_id(&box_id(id)).unwrap();
    assert_eq!(s.window.ui.focused(), Some(field));
    command(&mut s, 'k');
    assert_eq!(s.all("#find-words").len(), 1, "find anything");
    s.key(Key::Escape, NONE);
    let tabs = s.window.nova.desk.tabs().len();
    show(&mut s, id);
    command(&mut s, 'w');
    assert_eq!((s.window.nova.desk.tabs().len(), here(&s) == View::Thing(id)), (tabs - 1, false), "the tab is closed");
    s.run(200.0);
    assert!(s.window.nova.desk.thing(id).is_some(), "the shell goes on");
}

#[test]
fn words_are_picked_copied_found_and_pasted() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    // Not `clear`: on Windows that also takes away what stands further up, and "everything" below asks for it.
    line(&mut s, "printf '\\n%.0s' $(seq 100); printf 'alpha src/main.rs gamma\\nsecond row 漢字 end\\n\\nlast\\n'");
    // The prompt too: it moves them up.
    until(&mut s, id, "the rows", |s| {
        let all = screen(s, id);
        all.contains("\nlast\n") && !all.contains("printf") && all.trim_end().ends_with(['$', '%', '#'])
    });
    let row = row_of(&s, id, "alpha src/main.rs gamma");
    assert_eq!(copies(&mut s), "", "nothing is picked");

    let at = cell(&s, id, 8, row);
    press(&mut s, at, 1);
    press(&mut s, at, 2);
    assert_eq!(copies(&mut s), "src/main.rs", "a double press takes the path");
    press(&mut s, at, 3);
    assert_eq!(copies(&mut s), "alpha src/main.rs gamma", "a third one the line, without its end: that would run it");

    let (from, to) = (cell(&s, id, 18, row), cell(&s, id, 13, row + 1));
    down(&mut s, from, 1, NONE);
    for i in 1..=10 {
        let share = i as f32 / 10.0;
        let (x, y) = (from.0 + (to.0 - from.0) * share, from.1 + (to.1 - from.1) * share);
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: NONE });
        s.frame();
    }
    up(&mut s, to, NONE);
    assert_eq!(copies(&mut s), "gamma\nsecond row 漢");
    let shorter = cell(&s, id, 23, row);
    down(&mut s, shorter, 1, SHIFT);
    up(&mut s, shorter, SHIFT);
    assert_eq!(copies(&mut s), "gamma", "with Shift the end goes there");
    command(&mut s, 'a');
    command(&mut s, 'c');
    let all = comes(&mut s);
    assert!(all.contains("the first command") && all.contains("second row 漢字 end\n\nlast"), "everything: {all}");

    super::write(&mut s.window.nova, id, b"i=0; while [ $i -lt 200 ]; do i=$((i+1)); echo filler $i; done\r");
    until(&mut s, id, "more rows", |s| screen(s, id).contains("\nfiller 200\n"));
    assert!(holds(&s, id), "a full cursor");
    command(&mut s, 'f');
    s.types("second row");
    assert!(!holds(&s, id), "an outline: the keyboard is in the glass");
    until(&mut s, id, "the place", |s| {
        s.says(".term-count").contains(" of ") && screen(s, id).contains("second row 漢字 end")
    });
    s.window.ui.set_viewport(420.0, 800.0, 1.0);
    until(&mut s, id, "another width", |s| super::seen(&s.window.nova, id).unwrap().edges().2 < 60);
    until(&mut s, id, "it is looked for again there", |s| s.says(".term-count").contains(" of "));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    until(&mut s, id, "the first width again", |s| super::seen(&s.window.nova, id).unwrap().edges().2 > 100);
    s.key(Key::Escape, NONE);
    assert!(s.all(".term-find").is_empty());
    awake(&mut s, id);
    line(&mut s, "echo back");
    until(&mut s, id, "the shell has the keyboard again", |s| screen(s, id).contains("\nback\n") && holds(s, id));

    // A program that knows a paste from typing gets it as one.
    line(&mut s, "clear; printf '\\033[?2004hready\\n'; cat -v");
    until(&mut s, id, "its mode", |s| {
        super::seen(&s.window.nova, id).unwrap().copy.modes().paste
            && screen(s, id).lines().any(|row| row.trim_end() == "ready")
    });
    s.does(InputEvent::Paste("one\ntwo".into()));
    line(&mut s, "");
    until(&mut s, id, "the paste", |s| screen(s, id).contains("^[[200~one") && screen(s, id).contains("two^[[201~"));
    s.does(InputEvent::Paste("word".into()));
    line(&mut s, "");
    until(&mut s, id, "one word is a paste too", |s| screen(s, id).contains("^[[200~word^[[201~"));
}

/// Held above the edge the rows went by so many for each picture, and so twice as fast on a screen of 120 as on one of 60.
#[test]
fn what_is_pulled_past_the_edge_goes_as_fast_on_every_screen() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    super::write(&mut s.window.nova, id, b"i=0; while [ $i -lt 300 ]; do i=$((i+1)); echo filler $i; done\r");
    until(&mut s, id, "the rows", |s| screen(s, id).contains("\nfiller 300\n"));
    let mut far = vec![];
    for pictures in [60.0, 120.0] {
        let from = cell(&s, id, 4, 6);
        down(&mut s, from, 1, NONE);
        let rows = s.window.ui.rect_now(s.one(".term-rows")).raw();
        s.does(InputEvent::PointerMove { x: from.0, y: rows.y - 40.0, pointer: Pointer::default(), mods: NONE });
        s.frame();
        let top = |s: &Screen| super::seen(&s.window.nova, id).unwrap().top();
        let (was, mut last) = (top(&s), top(&s));
        for _ in 0..(pictures * 0.25) as usize {
            s.frame_at(s.now + 1000.0 / pictures);
            assert!(top(&s) < last, "it stands in no picture");
            last = top(&s);
        }
        far.push(was - last);
        up(&mut s, from, NONE);
    }
    assert!((far[0] - 10.0).abs() < 1.0 && (far[0] - far[1]).abs() < 1.0, "rows in a quarter of a second: {far:?}");
}

#[test]
fn letters_of_several_keys_stand_at_the_cursor_until_they_are_done() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "PS1='$ '; clear");
    until(&mut s, id, "its prompt", |s| screen(s, id).trim() == "$");
    s.does(InputEvent::Preedit { text: "に".into(), cursor: None });
    s.run(48.0);
    let cell = cell(&s, id, 2, 0);
    let r = s.window.ui.rect_now(s.one(".term-before")).raw();
    assert_eq!(s.says(".term-before"), "に");
    assert!((r.x + 3.1 - cell.0).abs() < 1.0 && r.y < cell.1 && cell.1 < r.y + r.h, "{r:?} {cell:?}");
    assert!(!screen(&s, id).contains('に'), "the shell knows nothing of it yet");
    s.does(InputEvent::Text("日本".into()));
    until(&mut s, id, "the words", |s| screen(s, id).contains("日本") && s.all(".term-before").is_empty());
}

#[test]
fn a_link_is_one_only_with_the_key_that_opens_it() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "clear; echo 'see https://a.test/page.'");
    until(&mut s, id, "the address", |s| {
        screen(s, id).contains("\nsee https") || screen(s, id).starts_with("see https")
    });
    let (x, y) = cell(&s, id, 8, row_of(&s, id, "see https://a.test/page."));
    let opens = Modifiers { primary: true, ..NONE };
    let over = |s: &mut Screen, x, mods| {
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods });
        s.run(32.0);
        s.all(".term-screen.links").len()
    };
    assert_eq!([over(&mut s, x, NONE), over(&mut s, x, opens), over(&mut s, x - 60.0, opens)], [0, 1, 0]);
    let link = super::seen(&s.window.nova, id).and_then(|p| super::select::link(&p.copy, p.place([64.0, 10.0]).0));
    assert_eq!(link.unwrap().address, "https://a.test/page");
}

#[test]
fn an_address_opens_in_nova_beside_the_terminal_that_names_it() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "clear; echo 'Ready on 0.0.0.0:3000, or read https://a.test/page.'");
    until(&mut s, id, "the addresses", |s| screen(s, id).lines().any(|row| row.starts_with("Ready on")));
    for (col, address) in [(12, "http://localhost:3000/"), (36, "https://a.test/page")] {
        let row = row_of(&s, id, "Ready on 0.0.0.0:3000, or read https://a.test/page.");
        let (at, opens) = (cell(&s, id, col, row), Modifiers { primary: true, ..NONE });
        down(&mut s, at, 1, opens);
        up(&mut s, at, opens);
        s.run(300.0);
        let desk = &s.window.nova.desk;
        let beside = desk.tab().unwrap().views().into_iter().filter_map(|view| Some(&desk.thing(view.thing()?)?.kind));
        let pages: Vec<_> =
            beside.filter_map(|it| if let Kind::Page { url, .. } = it { Some(&**url) } else { None }).collect();
        assert!(pages.contains(&address), "{pages:?}, {}", s.says(".notice"));
    }
}

#[cfg(not(windows))]
#[test]
fn the_right_button_says_what_can_be_done() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    let at = s.one(".term-screen");
    s.press_with(at, PointerButton::Secondary);
    assert!(!s.says(".mi").contains("Copy"), "nothing is picked");
    choose(&mut s, "Select everything");
    s.press_with(at, PointerButton::Secondary);
    choose(&mut s, "Copy");
    let all = comes(&mut s);
    assert!(all.contains("the first command"), "{all}");
    assert!(super::seen(&s.window.nova, id).unwrap().picked.is_some());
}

#[test]
fn a_program_that_wants_the_mouse_gets_it() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "stty -echo raw; printf '\\033[?1002h\\033[?1006h'; cat -v");
    until(&mut s, id, "its mode", |s| {
        // It asks for two things, and they may come one after the other.
        let modes = super::seen(&s.window.nova, id).unwrap().copy.modes();
        modes.mouse == Mouse::Drag && modes.sgr
    });
    let at = cell(&s, id, 4, 9);
    press(&mut s, at, 1);
    until(&mut s, id, "the press", |s| screen(s, id).contains("^[[<0;5;10M^[[<0;5;10m"));
    let high = super::seen(&s.window.nova, id).unwrap().cell.high;
    wheel(&mut s, at, 3.0 * high);
    until(&mut s, id, "the wheel", |s| screen(s, id).contains("^[[<65;5;10M^[[<65;5;10M"));
    down(&mut s, at, 1, SHIFT);
    up(&mut s, at, SHIFT);
    // What comes after it is there, so it would be too.
    wheel(&mut s, at, -3.0 * high);
    let all = |s: &Screen| screen(s, id).replace('\n', "");
    until(&mut s, id, "the wheel back", |s| all(s).contains("^[[<64;5;10M"));
    // 4 is Shift.
    assert!(!all(&s).contains("[<4;"), "with Shift it is the window's\n{}", all(&s));
}

#[test]
fn a_program_that_asks_hears_that_a_key_is_held_and_let_go() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "stty -echo raw; printf '@033[=3u'; cat -v".replace('@', "\\").as_str());
    until(&mut s, id, "its mode", |s| super::seen(&s.window.nova, id).unwrap().copy.modes().keys == 3);
    s.holds(Key::Up, NONE, false);
    s.holds(Key::Up, NONE, true);
    s.lets_go(Key::Up, NONE);
    s.key(Key::Up, NONE);
    let all = "^[[A^[[1;1:2A^[[1;1:3A^[[A^[[1;1:3A";
    until(&mut s, id, "each of them", |s| screen(s, id).contains(all));
}

#[test]
fn a_command_in_the_box_of_a_new_tab_runs_and_a_terminal_opens_beside() {
    SHELL.set(SH);
    let mut s = Screen::new();
    let thing = s.window.nova.here().unwrap();
    line(&mut s, "$ echo from the box $((6 * 7))");
    until(&mut s, thing, "its answer", |s| screen(s, thing).contains("\nfrom the box 42\n"));
    assert_eq!(s.window.nova.here(), Some(thing));
    let tab = s.one(".tab.on");
    let rests = s.window.ui.attr(tab, "title").and_then(|it| it.text()).unwrap_or_default().into_owned();
    let says = [s.window.nova.desk.look(nova_desk::View::Thing(thing)).name, &rests].join("|");
    assert!(
        says.starts_with("echo from|echo from\necho from the box $((6 * 7))"),
        "the name is short, resting on it says all: {says}"
    );
    s.key(Key::Char('d'), Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.press("#new-terminal");
    let other = s.window.nova.here().unwrap();
    assert_ne!(other, thing);
    until(&mut s, other, "its prompt", |s| !screen(s, other).trim().is_empty());
    line(&mut s, "echo 'only here'");
    until(&mut s, other, "its answer", |s| screen(s, other).contains("\nonly here\n"));
    assert!(!screen(&s, thing).contains("only here"), "the keyboard is in one of them");
    assert_eq!(s.all(".term").len(), 2, "both are in sight");
}

/// Behind a long folder a narrow pane breaks what Nova types after a few letters. It still learns when that is over.
#[test]
fn nova_knows_that_its_command_is_over_also_when_the_pane_breaks_it() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    let cols = super::seen(&s.window.nova, id).unwrap().edges().2;
    let prompt = format!("{}>", "x".repeat(usize::from(cols) - 8));
    // Nova's own, for where a person has typed Nova types no more.
    super::then(&mut s.window.nova, id, format!("PS1='{prompt} '"));
    until(&mut s, id, "the long prompt", |s| screen(s, id).lines().any(|row| row.trim_end() == prompt));
    super::then(&mut s.window.nova, id, "echo Busy; sleep 1".into());
    super::then(&mut s.window.nova, id, "echo One; sleep 1; echo Two".into());
    until(&mut s, id, "that it began", |s| screen(s, id).contains("\nOne\n"));
    assert!(!super::rests(&s.window.nova, id), "it is still at it");
    until(&mut s, id, "that it is over", |s| super::rests(&s.window.nova, id));
    assert!(screen(&s, id).contains("\nTwo\n"));
}

/// A shell with plugins asks for a command late, and many say the time or the branch in their prompt. Nova waited for ever for
/// the words that stood before its own command.
#[cfg(unix)]
#[test]
fn nova_knows_that_its_command_is_over_however_the_shell_asks_for_the_next_one() {
    use std::os::unix::fs::PermissionsExt;
    // The number of the command is another one each time, as the time is.
    let (same, other) = ("$ ", "\\# $ ");
    // Its first letters stand in it twice, as with two programs of one folder.
    let long = "/bin/sleep 1; echo One; /bin/sleep 1; echo Two";
    for (prompt, late, command) in [(other, 0, long), (same, 2, long), (other, 2, "echo Two")] {
        let what = format!("{prompt:?}, {late} s late, {command}");
        let place = tempfile::tempdir().unwrap();
        let file = place.path().join("shell");
        // What it says first is no prompt.
        let says = if late > 0 { format!("printf 'Loading plugins'; sleep {late}; echo") } else { String::new() };
        std::fs::write(&file, format!("#!/bin/sh\n{says}\nPS1='{prompt}' exec /bin/bash --norc --noprofile -i\n"))
            .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        SHELL.set(Box::leak(file.display().to_string().into_boxed_str()));
        let mut s = Screen::new();
        let id = super::beside(&mut s.window.nova, command.into(), None);
        let early = std::cell::Cell::new(false);
        until(&mut s, id, &format!("its answer: {what}"), |s| {
            let answered = screen(s, id).lines().any(|it| it.trim() == "Two");
            early.set(early.get() || !answered && super::rests(&s.window.nova, id));
            answered
        });
        assert!(!early.get(), "it was still at it: {what}");
        until(&mut s, id, &format!("that it is over: {what}"), |s| super::rests(&s.window.nova, id));
    }
}

/// After an update the engine from before works on until nothing runs in it. A pressed "Install" must do something there too.
#[test]
fn an_engine_from_before_that_cannot_run_a_command_gets_it_typed() {
    SHELL.set(SH);
    let mut s = Screen::new();
    let id = super::beside(&mut s.window.nova, "echo typed $((6 * 7))".into(), None);
    let asked = s.window.nova.my::<Terminals>().asked.get_mut(&id).unwrap();
    let n = asked.n;
    // It says no to a question that it does not know.
    asked.unsaid = false;
    let no = nova_model::No { code: nova_model::NoCode::Invalid, words: "Update Nova on that computer.".into() };
    super::taken(&mut s.window.nova, n, Err(no));
    until(&mut s, id, "its answer", |s| screen(s, id).contains("\ntyped 42\n"));
    assert!(!super::rests(&s.window.nova, id), "nobody knows whether it is over");
}

/// They typed half a line in the terminal of an installer, and "Try again" was typed behind it.
#[cfg(unix)]
#[test]
fn where_a_person_has_typed_a_command_of_nova_gets_a_terminal_of_its_own() {
    SHELL.set(SH);
    let mut s = Screen::new();
    let id = super::beside(&mut s.window.nova, "echo One".into(), Some("Fig"));
    until(&mut s, id, "that it is over", |s| super::rests(&s.window.nova, id));
    s.types("half a line");
    until(&mut s, id, "their words", |s| screen(s, id).contains("half a line"));
    super::then(&mut s.window.nova, id, "echo Again".into());
    let other = |s: &Screen| s.window.nova.see::<Terminals>().asked.iter().find(|it| *it.0 != id).map(|it| *it.0);
    until(&mut s, id, "another terminal", |s| other(s).is_some());
    let own = other(&s).unwrap();
    until(&mut s, own, "its end", |s| super::rests(&s.window.nova, own));
    assert_eq!(super::said(&s.window.nova, own), ["Again"]);
    assert_eq!(s.window.nova.desk.thing(own).unwrap().name, "Fig");
    assert_eq!(s.window.nova.here(), Some(id), "they type on where they were");
    assert!(super::is_theirs(&s.window.nova, id) && !screen(&s, id).contains("Again"), "{}", screen(&s, id));
}

#[test]
fn a_shell_that_ended_says_so_and_enter_starts_a_new_one() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    line(&mut s, "exit");
    until(&mut s, id, "that it ended", |s| s.says(".term-ended").contains("Enter starts a new one."));
    s.types("x");
    s.key(Key::Enter, NONE);
    until(&mut s, id, "a new one", |s| s.all(".term-ended").is_empty());
    line(&mut s, "echo again");
    until(&mut s, id, "its answer", |s| screen(s, id).contains("\nagain\n"));
}

/// The tab has its name, so the head says what that does not: where one is, and what goes on there.
#[cfg(unix)]
#[test]
fn the_head_says_where_the_shell_is_and_what_runs_in_it() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    let head = |s: &Screen| s.says(".pane-head h2");
    line(&mut s, "cd /usr/lib");
    until(&mut s, id, "its folder", |s| head(s) == "/usr/lib");
    line(&mut s, "cat");
    until(&mut s, id, "what runs", |s| head(s) == "cat in /usr/lib");
    s.shots("terminal-head", &[(860.0, 900.0), (1440.0, 900.0)], 200.0);
    s.key(Key::Char('c'), CTRL);
    until(&mut s, id, "that it is over", |s| head(s) == "/usr/lib");
}

/// The second one never shows that it is ready.
#[cfg(unix)]
#[test]
fn a_first_command_waits_for_the_shell() {
    let mut s = Screen::new();
    for (name, prompt) in [("prompt", "ready> "), ("silent", "")] {
        let file = s.folder().join(name);
        let away = "stty -icanon min 0 time 0; cat > /dev/null; stty icanon";
        let words = format!("echo hello; sleep 0.5; {away}; printf '{prompt}'; read words; echo \"got $words\"; cat");
        std::fs::write(&file, words).unwrap();
        let id = make(&mut s, &format!("/bin/sh {}", file.display()));
        if prompt.is_empty() {
            until(&mut s, id, "that it greets", |s| screen(s, id).contains("hello\n"));
        }
        until(&mut s, id, "its answer", |s| screen(s, id).contains("\ngot echo the first command\n"));
        assert_eq!(screen(&s, id).matches("first command").count(), 2, "{}", screen(&s, id));
    }
}

/// Option writes on many keyboards, `@` in German. Only the left one is Alt for the shell.
#[test]
fn a_key_goes_where_it_belongs() {
    use super::{KeyEvent, Whose, whose};
    use stencil_ui::KeyPress;
    let modes = Default::default();
    let of = |key: Key, code: Code, unshifted: Option<char>, mods: Modifiers| {
        let press = KeyPress { key, mods, physical: Physical { code, unshifted } };
        let event = KeyEvent::of(&press).unwrap();
        let whose = whose(&event, mods.alt_right, &modes);
        let bytes = (whose == Whose::Shell).then(|| super::keys::key(&event, super::Press::Down, &modes)).flatten();
        (whose, bytes.map(|b| String::from_utf8(b).unwrap().replace('\x1b', "^")))
    };
    let shell = |bytes: &str| (Whose::Shell, Some(bytes.to_owned()));
    assert_eq!(of(Key::Char('a'), Code::KeyA, Some('a'), NONE), (Whose::Text, None));
    assert_eq!(of(Key::Char('c'), Code::KeyC, Some('c'), CTRL), shell("\x03"));
    assert_eq!(of(Key::Char('с'), Code::KeyC, Some('с'), CTRL), shell("\x03"), "a Russian keyboard");
    assert_eq!(of(Key::Up, Code::Unidentified, None, NONE), shell("^[A"));
    assert_eq!(of(Key::Space, Code::Space, Some(' '), CTRL), shell("\0"));
    assert_eq!(of(Key::Tab, Code::Tab, None, CTRL), (Whose::Window, None));
    let alt = Modifiers { alt: true, ..NONE };
    assert_eq!(of(Key::Char('b'), Code::KeyB, Some('b'), alt), shell("^b"));
    if MAC {
        assert_eq!(
            of(Key::Char('l'), Code::KeyL, Some('l'), Modifiers { alt_right: true, ..alt }),
            (Whose::Text, None)
        );
        assert_eq!(
            of(Key::Char('w'), Code::KeyW, Some('w'), Modifiers { primary: true, ..NONE }),
            (Whose::Window, None)
        );
        assert_eq!(of(Key::Left, Code::ArrowLeft, None, alt), shell("^b"));
    } else {
        assert_eq!(of(Key::Char('q'), Code::KeyQ, Some('q'), Modifiers { alt: true, ..CTRL }), (Whose::Text, None));
        assert_eq!(
            of(Key::Char('w'), Code::KeyW, Some('w'), Modifiers { shift: true, ..CTRL }),
            (Whose::Named("w"), None)
        );
        assert_eq!(of(Key::Char('i'), Code::KeyI, Some('i'), CTRL), shell("\t"));
        assert_eq!(
            of(Key::Char('i'), Code::KeyI, Some('i'), Modifiers { shift: true, ..CTRL }),
            (Whose::Named("i"), None)
        );
        assert_eq!(of(Key::Char('q'), Code::KeyQ, Some('q'), CTRL), shell("\x11"), "it goes on with what Ctrl+S held");
        assert_eq!(of(Key::Char('q'), Code::KeyQ, Some('q'), Modifiers { shift: true, ..CTRL }), (Whose::Window, None));
    }
}

#[test]
fn larger_is_larger_and_the_pointer_still_finds_the_word() {
    let mut s = Screen::new();
    let id = shell(&mut s);
    let of = |s: &Screen| {
        let pane = super::seen(&s.window.nova, id).unwrap();
        let room = s.window.ui.rect_now(s.one(".term-screen")).raw();
        (pane.cell.wide, pane.edges().2, room.w / pane.cell.wide)
    };
    let (wide, cols, _) = of(&s);
    s.window.nova.act(|d| d.resize(2));
    s.run(64.0);
    until(&mut s, id, "fewer columns", |s| of(s).1 < cols);
    let (larger, cols, room) = of(&s);
    assert!(
        (larger - wide * s.window.nova.larger()).abs() < 0.01
            && s.window.nova.larger() > 1.05
            && (room - f32::from(cols)).abs() < 1.1,
        "{larger} {cols} {room}"
    );
    line(&mut s, "clear; echo alpha beta gamma");
    until(&mut s, id, "the words", |s| screen(s, id).contains("alpha beta gamma\n") && !screen(s, id).contains("echo"));
    let at = cell(&s, id, 12, row_of(&s, id, "alpha beta gamma"));
    press(&mut s, at, 2);
    assert_eq!(copies(&mut s), "gamma");
    // The system puts its window for Japanese there.
    until(&mut s, id, "the prompt", |s| screen(s, id).trim_end().ends_with(['$', '%', '#']));
    let cursor = super::seen(&s.window.nova, id).unwrap().copy.now.as_ref().unwrap().cursor.unwrap();
    let want = cell(&s, id, cursor.col, cursor.row);
    let keys = s.window.ui.rect_now(s.one(".term-keys")).raw();
    let half = super::seen(&s.window.nova, id).unwrap().cell.high / 2.0;
    assert!((keys.x - want.0).abs() < half && (keys.y + half - want.1).abs() < 2.0, "{keys:?} is not at {want:?}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let shows = |s: &mut Screen, name: &str| {
        for wide in [1440.0, 1000.0, 420.0] {
            s.window.ui.set_viewport(wide, 800.0, 2.0);
            s.run(300.0);
            std::thread::sleep(std::time::Duration::from_millis(300));
            s.run(100.0);
            s.shot(&format!("terminal-{name}-{wide}"));
        }
    };
    let mut s = Screen::new();
    shows(&mut s, "new");
    let id = shell(&mut s);
    s.window.ui.set_viewport(1440.0, 800.0, 2.0);
    s.run(100.0);
    let words = r"PS1='$ '; clear; printf '\033[1mbold\033[0m \033[3mitalic\033[0m \033[4munder\033[0m \033[4:3mcurl\033[0m \033[9mgone\033[0m \033[7mturned\033[0m \033[2mdim\033[0m\n'; for i in 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do printf '\033[38;5;%dm%3d \033[48;5;%dm    \033[0m' $i $i $i; done; printf '\n┌──────┬──────┐\n│ box  │ 漢字 │\n├──────┼──────┤\n│ ▁▂▃▄▅▆▇█ ░▒▓ │\n╰──────┴──────╯ ⠋⠙⠹ é ñ 🙂 → ✓ == != ->\n╔══╦══╗ ┏━━┳━━┓ ╱╲╳   \n\033[38;2;255;100;0mown colour\033[0m https://a.test/page\n'";
    line(&mut s, words);
    until(&mut s, id, "the colours", |s| screen(s, id).contains("own colour https"));
    shows(&mut s, "colours");
    line(
        &mut s,
        "clear; i=0; while [ $i -lt 200 ]; do i=$((i+1)); echo \"row $i of the build, and what it says\"; done",
    );
    until(&mut s, id, "rows", |s| screen(s, id).contains("\nrow 200 of"));
    let (from, to) = (cell(&s, id, 4, 4), cell(&s, id, 20, 7));
    s.key(Key::PageUp, SHIFT);
    down(&mut s, from, 1, NONE);
    s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer: Pointer::default(), mods: NONE });
    up(&mut s, to, NONE);
    command(&mut s, 'f');
    s.types("build");
    until(&mut s, id, "places", |s| s.says(".term-count").contains(" of "));
    shows(&mut s, "find");
    s.key(Key::Escape, NONE);
    line(&mut s, "clear; exit");
    until(&mut s, id, "its end", |s| !s.all(".term-ended").is_empty());
    shows(&mut s, "ended");
}

/// `cargo test --release -- --ignored --exact terminal::tests::how_long_a_picture_takes --nocapture`
#[test]
#[ignore = "a measurement"]
fn how_long_a_picture_takes() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = Screen::new();
    let id = shell(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(200.0);
    let mut measure = |s: &mut Screen, what: &str| {
        let mut others = 0;
        let mut all: Vec<f64> = (0..300)
            .map(|_| {
                let had = screen(s, id);
                std::thread::sleep(std::time::Duration::from_millis(8));
                let begun = std::time::Instant::now();
                s.frame();
                s.window.ui.scene(&gpu, &mut renderer);
                let took = begun.elapsed().as_secs_f64() * 1000.0;
                others += usize::from(screen(s, id) != had);
                took
            })
            .collect();
        all.sort_by(f64::total_cmp);
        println!(
            "{what}: half under {:.2} ms, 95 of 100 under {:.2} ms, longest {:.2} ms; {others} of 300 showed other words",
            all[150], all[285], all[299]
        );
    };
    measure(&mut s, "at rest");
    line(
        &mut s,
        r"i=0; while :; do i=$((i+1)); printf '\033[3%dmrow %d\033[0m of the build, \033[1mand what\033[0m it says about \033[38;5;%dmall of its parts\033[0m\n' $((i%8)) $i $((i%256)); done",
    );
    until(&mut s, id, "rows", |s| screen(s, id).contains("of the build"));
    measure(&mut s, "a program that writes without an end");
    s.key(Key::Char('c'), CTRL);
}

/// The owner, 25 December: "when you open a new tab side by side you can see the running servers active in your chat."
#[test]
fn a_new_tab_in_a_side_begins_with_the_terminals_of_that_session() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.press(".side-turns");
    s.run(200.0);
    assert!(s.all(".in-side .goes").is_empty());
    s.press("#new-terminal");
    s.run(200.0);
    let id = s.window.nova.desk.front().thing().unwrap();
    s.press("[id^=\"adds-\"]");
    s.run(200.0);
    assert_eq!(
        (s.says(".in-side .head"), s.all(".in-side .goes").len(), s.all(".tool").len()),
        ("Runs here".into(), 1, 2)
    );
    // A press goes to it, and the new tab was only the way there.
    s.press(".in-side .goes");
    s.until("it is in front", |s| s.window.nova.desk.front() == View::Thing(id) && s.all(".tool").len() == 1);
    // Another session has nothing of it.
    s.press("#new-tab");
    s.say("say Hello too");
    s.until("it rests", |s| s.says(".answer").contains("too") && s.window.nova.desk.running().is_empty());
    s.press(".side-turns");
    s.run(200.0);
    assert!(s.all(".in-side .goes").is_empty() && s.all(".in-side").len() == 1);
}

/// What somebody opened on the very first start, before the engine was there. It comes a moment later.
fn opened_too_early(command: Option<&str>) -> (Screen, ThingId) {
    let mut s = Screen::before_its_engine();
    SHELL.set(SH);
    s.press("#new-tab");
    s.run(300.0);
    match command {
        None => s.press("#new-terminal"),
        Some(it) => {
            let here = s.window.nova.here().unwrap();
            super::start(&mut s.window.nova, here, Some(it.into()));
        }
    }
    s.run(300.0);
    let id = s.window.nova.desk.front().thing().unwrap();
    s.engine_comes();
    (s, id)
}

/// Its `Open` came before the engine had heard that it is to be made, and it stayed empty.
#[test]
fn a_terminal_that_is_opened_before_the_engine_is_there_starts_when_it_comes() {
    let (mut s, id) = opened_too_early(None);
    until(&mut s, id, "its shell", |s| !screen(s, id).trim().is_empty());
}

#[test]
fn a_command_that_is_begun_before_the_engine_is_there_runs_when_it_comes() {
    let (mut s, id) = opened_too_early(Some("echo it runs"));
    until(&mut s, id, "what it says", |s| screen(s, id).contains("\nit runs\n"));
}

/// The same for all else that one can begin then.
#[test]
fn what_is_begun_before_the_engine_is_there_is_there_when_it_comes() {
    for which in ["#new-page", "#new-canvas"] {
        let mut s = Screen::before_its_engine();
        s.press("#new-tab");
        s.run(300.0);
        s.press(which);
        s.run(300.0);
        if which == "#new-page" {
            s.types("127.0.0.1:9");
            s.key(Key::Enter, NONE);
            s.run(300.0);
        }
        let id = s.window.nova.desk.front().thing().unwrap();
        s.engine_comes();
        s.until(which, |s| s.window.nova.desk.thing(id).is_some_and(|it| it.rev > 0));
    }
    let mut s = Screen::before_its_engine();
    s.say("say It is heard.");
    s.engine_comes();
    s.until("the answer", |s| s.says(".answer").contains("It is heard."));
}

/// The engine has all of its rows. A pane that nobody sees keeps those that one comes back to.
#[test]
fn a_terminal_that_nobody_looks_at_keeps_the_rows_that_one_comes_back_to() {
    use crate::lately::STAYS;
    let mut s = Screen::new();
    let id = shell(&mut s);
    awake(&mut s, id);
    line(&mut s, "seq -f 'row %g' 900");
    // The shell is ready again a moment after that, and its line is one row more.
    until(&mut s, id, "the last row and the shell", |s| {
        let all = screen(s, id);
        all.contains("row 900\n") && all.trim_end().ends_with(['$', '%', '#'])
    });
    let has = |s: &Screen| {
        let pane = super::seen(&s.window.nova, id).unwrap();
        (pane.edges().3..pane.edges().0).filter(|n| pane.copy.row(*n).is_some()).count()
    };
    // Once at its end, and once further up.
    for up in [0.0, 40.0] {
        if up > 0.0 {
            let place = cell(&s, id, 1, 3);
            wheel(&mut s, place, -up * 20.0);
            until(&mut s, id, "what is further up", |s| {
                !screen(s, id).contains("row 900\n") && screen(s, id).contains("row 8")
            });
        }
        let (was, all) = (screen(&s, id), has(&s));
        assert!(up == 0.0 || all > 100, "{all}");
        s.press("#new-tab");
        s.run(100.0);
        s.jump(STAYS - 5.0);
        assert_eq!(has(&s), all, "one was there a moment ago");
        s.jump(10.0);
        let rows = usize::from(size(&s, id).0);
        assert!(has(&s) <= if up > 0.0 { rows + 1 } else { 0 }, "{} of {all}", has(&s));
        s.window.nova.act(|d| d.go(View::Thing(id)));
        s.frame();
        assert_eq!(screen(&s, id), was, "the first picture");
        s.run(300.0);
        assert_eq!(screen(&s, id), was, "and a moment later");
    }
}

/// Nobody could bring its rows again. Those that went before say why they are not there.
#[test]
fn a_terminal_whose_computer_is_away_keeps_its_rows_and_says_which_come_later() {
    use crate::lately::STAYS;
    use crate::rest_tests::{apart, goes_away};
    const LATER: &str = "More lines come when Nova's engine is back";
    for rests in [false, true] {
        let (mut s, engine) = apart();
        let id = shell(&mut s);
        awake(&mut s, id);
        line(&mut s, "seq -f 'row %g' 900");
        until(&mut s, id, "the last row", |s| screen(s, id).contains("row 900\n"));
        let place = cell(&s, id, 1, 3);
        let up = |s: &mut Screen| {
            wheel(s, place, -800.0);
            s.run(300.0);
        };
        up(&mut s);
        until(&mut s, id, "what is further up", |s| screen(s, id).lines().count() >= usize::from(size(s, id).0));
        let was = screen(&s, id);
        assert!(s.all(".term-lacks").is_empty());
        s.press("#new-tab");
        s.run(100.0);
        if rests {
            s.jump(STAYS + 5.0);
            goes_away(&mut s, engine);
        } else {
            goes_away(&mut s, engine);
            s.jump(STAYS + 5.0);
        }
        s.window.nova.act(|d| d.go(View::Thing(id)));
        s.run(300.0);
        assert_eq!((screen(&s, id), s.all(".term-lacks").len()), (was, 0), "what one comes back to is there");
        up(&mut s);
        let rows = screen(&s, id).lines().count();
        assert_eq!(rows < usize::from(size(&s, id).0), rests, "{rows} rows");
        s.shot(&format!("terminal-away-{rests}"));
        assert_eq!(s.each(".term-lacks"), if rests { vec![LATER] } else { vec![] });
    }
}

/// What goes to the shell of another computer, in its order.
fn goes(s: &mut Screen) -> Vec<u8> {
    let all = std::mem::take(&mut s.window.nova.asked).into_iter().filter_map(|up| match up {
        Up::Terminal { up: nova_model::terminal::TerminalUp::Type { bytes, .. }, .. } => Some(bytes),
        _ => None,
    });
    all.flatten().collect()
}

/// While its line is made anew for a moment nothing is lost. After a few seconds nothing waits any more, and it says so.
#[test]
fn what_one_types_into_a_terminal_goes_there_while_its_line_stands() {
    use crate::nova::{WALL, now};
    use nova_model::{Down, Host, HostId, PROTOCOL, Row, RunId, StartId, Thing, Workspace, terminal::*};
    const LOST: &str = "What you typed did not go there";
    for (seconds, before) in [(2, true), (3_600, true), (3_600, false)] {
        let (mut s, id, space) = (Screen::new(), ThingId::new(), WorkspaceId::new());
        let (host, run) = (HostId::new(), RunId::new());
        let thing = Thing { rev: 1, ..Thing::new(id, space, Kind::Terminal { shell: None }, "Shop".into(), 1) };
        let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
        let rows = vec![Row::Workspace(project), Row::Thing(thing)];
        let home = ThingId::new();
        crate::files::far::tests::links(&mut s, ("other", "Studio", host), home, rows);
        show(&mut s, id);
        let screen = |s: &mut Screen| {
            let mut screen = nova_terminal::Screen::new(Size { cols: 80, rows: 24 }, run, 0);
            screen.take(b"$ ");
            let frame = screen.frame(&mut nova_terminal::Seen::default()).unwrap();
            let down = TerminalDown::Frame(Box::new(frame));
            s.window.nova.hear("other", vec![Down::Terminal { thing: id, down }]);
            s.run(48.0);
        };
        screen(&mut s);
        goes(&mut s);
        s.window.nova.hear("other", vec![Down::Bye { words: nova_model::COMING.into() }]);
        let start = now();
        WALL.set(Some(start + 1));
        // Typed right after the break, or when it lasted already.
        if !before {
            WALL.set(Some(start + seconds * 1_000 - 500));
        }
        super::paste(&mut s.window.nova, id, "echo late");
        super::typed(&mut s.window.nova, id, b"\r");
        s.run(48.0);
        WALL.set(Some(start + seconds * 1_000));
        s.run(48.0);
        goes(&mut s);
        let back = Host {
            id: host,
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let back = Down::Welcome { protocol: PROTOCOL, host: back, start: StartId::new(), nova: home };
        s.window.nova.hear("other", vec![back]);
        screen(&mut s);
        let (went, says) = (goes(&mut s), s.each(".term-lacks"));
        if seconds == 2 {
            assert_eq!((went, says), (b"echo late\r".to_vec(), vec![]), "the line was back soon");
        } else {
            assert_eq!((went, says), (vec![], vec![LOST.to_string()]), "typed right after the break: {before}");
            s.shot("terminal-did-not-go");
            super::typed(&mut s.window.nova, id, b"ls\r");
            s.run(48.0);
            assert_eq!((goes(&mut s), s.all(".term-lacks").len()), (b"ls\r".to_vec(), 0), "it goes on");
        }
        WALL.set(None);
    }
}

/// The same for the command that a terminal there begins with.
#[test]
fn what_a_terminal_begins_with_goes_there_while_its_line_stands() {
    use crate::nova::{WALL, now};
    use nova_model::{Down, HostId, Row, Thing, Workspace};
    for (seconds, goes) in [(2, true), (3_600, false)] {
        let (mut s, id, space) = (Screen::new(), ThingId::new(), WorkspaceId::new());
        let thing = Thing { rev: 1, ..Thing::new(id, space, Kind::Terminal { shell: None }, "Shop".into(), 1) };
        let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
        let rows = vec![Row::Workspace(project), Row::Thing(thing)];
        crate::files::far::tests::links(&mut s, ("other", "Studio", HostId::new()), ThingId::new(), rows);
        let nova = &mut s.window.nova;
        nova.hear("other", vec![Down::Bye { words: nova_model::COMING.into() }]);
        super::then(nova, id, "echo late".into());
        show(&mut s, id);
        WALL.set(Some(now() + seconds * 1_000));
        s.run(48.0);
        let waits = s.window.nova.see::<Terminals>().first.contains_key(&id);
        assert_eq!((waits, s.all(".term-lacks").is_empty()), (goes, goes), "after {seconds} seconds");
        WALL.set(None);
    }
}
