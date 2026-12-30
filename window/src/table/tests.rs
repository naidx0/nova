//! What stands in the window already, taken to the list: a tab, a session and a terminal. A row takes, and a head sorts.

use nova_desk::{Desk, View};
use nova_model::ThingId;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use crate::terminal::tests::shell;
use crate::tests::Screen;

/// Sessions with these names, the last one in front. Each has answered.
fn sessions(names: &[&str]) -> (Screen, Vec<ThingId>) {
    let mut s = Screen::new();
    let all = names.iter().map(|name| begins(&mut s, name)).collect();
    s.run(400.0);
    (s, all)
}

fn begins(s: &mut Screen, name: &str) -> ThingId {
    s.press("#new-tab");
    s.say(&format!("say The words of {name}"));
    s.until("an answer", |s| s.says(".answer").contains(&format!("The words of {name}")));
    s.until("its end", |s| s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.rename(thing, name));
    thing
}

fn tab_of(s: &Screen, thing: ThingId) -> NodeId {
    let tabs = s.window.nova.desk.tabs();
    let id = tabs.iter().find(|it| it.main == View::Thing(thing)).unwrap().id;
    s.one(&format!("#tab-{id}"))
}

fn row_of(s: &Screen, thing: ThingId) -> NodeId {
    let all = s.all(&format!("[id=\"side-{thing}\"], [id=\"in-{thing}\"]"));
    // Over the window it is there a second time.
    *all.last().unwrap()
}

fn files(s: &Screen, thing: ThingId) -> usize {
    s.window.nova.desk.paper(thing).files.len()
}

fn way(s: &Screen) -> Option<&'static str> {
    s.window.nova.way().map(|it| it.0)
}

fn moves_to(s: &mut Screen, (x, y): (f32, f32)) {
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    s.frame();
}

fn lets_go(s: &mut Screen, (x, y): (f32, f32)) {
    let (button, pointer, mods) = (PointerButton::Primary, Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(400.0);
}

/// Into the hand, and over the row of that one.
fn over(s: &mut Screen, node: NodeId, onto: ThingId) -> (f32, f32) {
    let (from, line) = (s.middle(node), row_of(s, onto));
    let to = s.middle(line);
    s.carries(from, to);
    to
}

fn empty_place(s: &mut Screen) -> (f32, f32) {
    let all = s.all(".left .line:not(.bye)").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let [x, y, w, h] = all.into_iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
    (x + w / 2.0, y + h + 120.0)
}

/// The row lights up and the hand says who gets it. Then it lies in that box, and one is where one was before the press.
#[test]
fn a_tab_on_a_session_lies_in_its_box() {
    let (mut s, all) = sessions(&["Till", "Receipt", "Berth"]);
    let tab = tab_of(&s, all[1]);
    let to = over(&mut s, tab, all[0]);
    assert_eq!(s.says(".gives-to"), "Give to Till");
    let (light, line) = (s.one(".lands"), row_of(&s, all[0]));
    let line = s.window.ui.closest(line, ".line").unwrap();
    assert_eq!(s.rect(light), s.rect(line));
    assert_eq!(files(&s, all[0]), 0, "not before one lets go");
    lets_go(&mut s, to);
    assert!(s.all(".carried").is_empty() && s.all(".lands").is_empty());
    assert_eq!((files(&s, all[0]), s.window.nova.desk.tabs().len()), (1, 3), "it stays a tab");
    assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "one stays where one was");
    assert_eq!((s.window.nova.note(), way(&s)), (Some("Given to Till"), Some("Bring back")));
    assert!(!s.window.nova.desk.running().contains(&all[0]), "nothing went");
    s.press("#note-undo");
    s.run(200.0);
    assert_eq!(files(&s, all[0]), 0);
}

/// A line of the list on another one is given to that one, and stays in its group. Only a head sorts.
#[test]
fn a_session_on_another_one_in_a_group_is_given_and_not_sorted() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| {
        d.make_group("Launch");
        d.put_in_group(all[0], Some("Launch"));
    });
    s.until("it is in it", |s| !s.all(&format!("[id=\"in-{}\"]", all[0])).is_empty());
    s.run(400.0);
    let row = row_of(&s, all[1]);
    let to = over(&mut s, row, all[0]);
    assert_eq!(s.says(".gives-to"), "Give to Till");
    lets_go(&mut s, to);
    assert_eq!((files(&s, all[0]), s.window.nova.desk.group_of(all[1])), (1, None));
}

/// On its own line nothing happens, and it is no reason to say anything.
#[test]
fn a_session_on_its_own_line_takes_nothing() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let tab = tab_of(&s, all[1]);
    let to = over(&mut s, tab, all[1]);
    assert!(s.all(".lands").is_empty() && s.says(".gives-to").is_empty(), "{}", s.says(".carries"));
    lets_go(&mut s, to);
    assert_eq!((files(&s, all[1]), way(&s)), (0, None));
}

#[test]
fn a_tab_on_nova_on_top_of_the_list_lies_in_its_box() {
    let (mut s, all) = sessions(&["Till"]);
    let (tab, tile) = (tab_of(&s, all[0]), s.one("#nova-tile"));
    let (from, to) = (s.middle(tab), s.middle(tile));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Give to Nova");
    lets_go(&mut s, to);
    let nova = s.window.nova.desk.nova().unwrap();
    assert_eq!((files(&s, nova), s.window.nova.desk.front()), (1, View::Thing(all[0])));
}

/// A terminal stands in no list and in no group, so on an empty place it is what a new session begins with.
#[test]
fn a_terminal_on_an_empty_place_begins_a_session_with_it() {
    let (mut s, _) = sessions(&["Till"]);
    let terminal = shell(&mut s);
    s.run(200.0);
    let tab = tab_of(&s, terminal);
    let (from, to, tabs) = (s.middle(tab), empty_place(&mut s), s.window.nova.desk.tabs().len());
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "New session with this");
    lets_go(&mut s, to);
    let View::New(new) = s.window.nova.desk.front() else { panic!("{:?}", s.window.nova.desk.front()) };
    assert_eq!((files(&s, new), s.window.nova.desk.tabs().len()), (1, tabs + 1));
    let words = s.window.ui.get_element_by_id(&crate::nova::box_id(new));
    assert!(words.is_some() && s.window.ui.focused() == words, "the keys are there");
    s.press("#note-undo");
    s.run(300.0);
    assert_eq!(s.window.nova.desk.tabs().len(), tabs, "with nothing else in it, it goes again");
}

/// Escape, letting go beside the window, and the window that loses the keyboard.
#[test]
fn a_tab_that_nobody_gets_leaves_all_as_it_was() {
    for how in ["Escape", "away", "outside", "nowhere"] {
        let (mut s, all) = sessions(&["Till", "Receipt", "Berth"]);
        let tab = tab_of(&s, all[1]);
        let mut to = over(&mut s, tab, all[0]);
        match how {
            "Escape" => s.key(Key::Escape, Modifiers::default()),
            "away" => crate::moving::breaks(&mut s.window.ui),
            // The edge of the window, where a tab gets no window of its own yet.
            "outside" => to = (-10.0, to.1),
            _ => {
                let settings = s.one("#settings");
                to = s.middle(settings);
            }
        }
        moves_to(&mut s, to);
        lets_go(&mut s, to);
        assert!(s.all(".carried").is_empty() && s.all(".lands").is_empty(), "{how}");
        assert_eq!((files(&s, all[0]), way(&s)), (0, None), "{how}");
        assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "{how}");
        assert_eq!(s.window.nova.desk.tabs().len(), 3, "{how}");
    }
}

/// Somebody else put the session away for good while one holds something over it.
#[test]
fn a_session_that_goes_under_the_hand_gets_nothing() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let tab = tab_of(&s, all[1]);
    let to = over(&mut s, tab, all[0]);
    s.window.nova.act(|d| d.delete(all[0]));
    s.until("it is gone", |s| s.window.nova.desk.thing(all[0]).is_none());
    lets_go(&mut s, to);
    assert_eq!(s.window.nova.note(), Some("That session is not there any more."));
    assert!(s.all(".carried").is_empty());
}

/// Without room for the list, the button and the edge bring it for a tab as for a letter.
#[test]
fn at_480_the_list_comes_for_a_tab_too() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(600.0);
    let tab = tab_of(&s, all[1]);
    let from = s.middle(tab);
    s.carries(from, (3.0, 500.0));
    assert_eq!(s.says(".gives-to"), "Hold still for the sessions");
    s.run(1100.0);
    assert_eq!((s.all(".left.over").len(), s.all(".carried").len()), (1, 1));
    let line = row_of(&s, all[0]);
    let to = s.middle(line);
    moves_to(&mut s, to);
    assert_eq!(s.says(".gives-to"), "Give to Till");
    lets_go(&mut s, to);
    assert_eq!((s.all(".left.over").len(), files(&s, all[0])), (0, 1));
}
