//! What stands in the window already, taken to the list: a tab, a session and a terminal. A row takes, and a head sorts.

use std::rc::Rc;

use nova_desk::View;
use nova_model::ThingId;
use stencil_math::Vec2;
use stencil_ui::{Document, InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, ui};

use super::Taken;
use crate::control::came::tests::pulled::Film;
use crate::gives::{Below, Over, To};
use crate::nova::Nova;
use crate::start::Icon;
use crate::terminal::tests::shell;
use crate::tests::Screen;

/// Sessions with these names, the last one in front. Each has answered.
pub fn sessions(names: &[&str]) -> (Screen, Vec<ThingId>) {
    let mut s = Screen::new();
    let all = names.iter().map(|name| begins(&mut s, name)).collect();
    s.run(400.0);
    (s, all)
}

pub fn begins(s: &mut Screen, name: &str) -> ThingId {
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

pub fn row_of(s: &Screen, thing: ThingId) -> NodeId {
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
        // It is on its way home, and in no hand.
        assert_eq!(s.all(".carried").len(), s.all(".carried.returns").len(), "{how}");
        s.run(400.0);
        assert!(s.all(".carried").is_empty() && s.all(".lands").is_empty(), "{how}");
        assert_eq!((files(&s, all[0]), way(&s)), (0, None), "{how}");
        assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "{how}");
        assert_eq!(s.window.nova.desk.tabs().len(), 3, "{how}");
    }
}

/// A tab and a session go back to where the hand took them in one movement, as a letter does. With less movement they fade.
#[test]
fn what_nobody_takes_goes_back_to_where_it_was() {
    for (what, less) in [("tab", false), ("session", false), ("tab", true)] {
        let (mut s, all) = sessions(&["Till", "Receipt"]);
        s.window.ui.set_reduced_motion(less);
        let from = if what == "tab" { tab_of(&s, all[1]) } else { row_of(&s, all[1]) };
        let start = s.middle(from);
        let nova = s.middle(s.one("#settings"));
        s.carries(start, nova);
        let [x, y, ..] = s.rect(s.one(".carried"));
        s.key(Key::Escape, Modifiers::default());
        s.run(60.0);
        let to = s.rect(s.one(".carried.returns"));
        let far = |[x, y]: [f32; 2]| (x - start.0).hypot(y - start.1);
        let nearer = far([to[0], to[1]]) < far([x, y]) - 1.0;
        assert_eq!(nearer, !less, "{what}: {to:?} from {:?} to {start:?}", (x, y));
        s.run(400.0);
        assert_eq!(s.all(".carried").len(), 0, "{what}");
        s.carries(start, nova);
        lets_go(&mut s, nova);
        s.run(400.0);
        assert_eq!((s.all(".carried").len(), s.window.nova.desk.tabs().len()), (0, 2));
    }
}

/// One reads it before one lets go, also where a tab or a session gets another place.
#[test]
fn what_gets_another_place_says_where_too() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| _ = d.make_group("Harbour"));
    s.run(400.0);
    let tab = tab_of(&s, all[0]);
    let from = s.middle(tab);
    let [x, y, w, h] = s.rect(s.one(".pane.on"));
    let group = s.window.ui.get_element_by_id("group-Harbour").unwrap();
    s.carries(from, (x + w * 0.9, y + h * 0.5));
    assert_eq!(s.says(".gives-to"), "Open beside");
    // Over its box it would be given to it.
    moves_to(&mut s, (x + w * 0.5, y + h * 0.78));
    assert_eq!(s.says(".gives-to"), "Open below");
    moves_to(&mut s, (x + w * 0.5, y + h * 0.05));
    assert_eq!(s.says(".gives-to"), "Open above");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    let row = row_of(&s, all[0]);
    let (from, to) = (s.middle(row), s.middle(group));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Into Harbour");
    s.key(Key::Escape, Modifiers::default());
}

/// In a window without room for the list, that lies over the page. A session goes from there beside another one, and one sees
/// both and not the list.
#[test]
fn in_a_narrow_window_the_list_goes_when_a_session_was_put_beside_another() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(600.0);
    s.press("#fold");
    s.run(400.0);
    let row = row_of(&s, all[0]);
    let from = s.middle(row);
    s.pulls(from, (440.0, 450.0));
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tab().unwrap().panes().len(), 2);
    assert!(s.window.nova.desk.front() == View::Thing(all[0]) && s.sees(".session").is_empty());
}

/// Somebody else put the session away for good while one holds something over it.
#[test]
fn a_session_that_goes_under_the_hand_gets_nothing() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    let tab = tab_of(&s, all[1]);
    let to = over(&mut s, tab, all[0]);
    // No picture comes between the two: one still holds it over what stands there no more.
    s.window.nova.act(|d| d.delete(all[0]));
    assert!(s.window.nova.desk.thing(all[0]).is_none());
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

/// Out of the row it is the same small card as a letter, beside the hand, with its whole name: over the talk, over the list
/// where nobody takes it, and at each edge of the window. In the row it is a tab again.
#[test]
fn out_of_the_row_a_tab_is_a_card_beside_the_hand() {
    let (mut s, all) = sessions(&["Till", "The receipt is one cent off"]);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(600.0);
    let tab = tab_of(&s, all[1]);
    let from = s.middle(tab);
    s.carries(from, (200.0, 300.0));
    let card = |s: &mut Screen| {
        let it = s.one(".carried");
        (s.rect(it), s.says(".carried .gives-what > .fades:not(.gives-to)"))
    };
    for at in [(200.0, 300.0), (14.0, 300.0), (470.0, 300.0), (200.0, 890.0)] {
        moves_to(&mut s, at);
        moves_to(&mut s, at);
        let ([x, y, w, h], name) = card(&mut s);
        assert_eq!(name, "The receipt is one cent off", "{at:?}");
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 480.0 && y + h <= 900.0, "{at:?}: {:?}", [x, y, w, h]);
        let beside = x > at.0 || y > at.1 || x + w < at.0 || y + h < at.1;
        assert!(beside || at.0 > 400.0 || at.1 > 850.0, "one sees what is under the hand at {at:?}");
    }
    moves_to(&mut s, from);
    assert_eq!((s.all(".carried.in-row").len(), s.all(".carried.gives").len()), (1, 0));
}

/// What the row of it says of its box, or nothing.
fn unsent(s: &Screen, thing: ThingId) -> Option<String> {
    let line = s.window.ui.closest(row_of(s, thing), ".session").unwrap();
    let all = s.window.ui.query_all_in(line, ".unsent").unwrap();
    all.first().map(|it| s.window.ui.attr(*it, "title").unwrap().text().unwrap().into_owned())
}

/// Given in passing it is not forgotten: the row of the session shows a sign of what lies in its box, until that is sent or
/// taken out. For the one in front one sees the box itself.
#[test]
fn the_row_shows_what_lies_unsent_in_the_box() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    assert_eq!((unsent(&s, all[0]), unsent(&s, all[1])), (None, None));
    let tab = tab_of(&s, all[1]);
    let to = over(&mut s, tab, all[0]);
    lets_go(&mut s, to);
    assert_eq!(unsent(&s, all[0]).as_deref(), Some("A session is not sent yet"));
    s.press("#note-undo");
    s.run(200.0);
    assert_eq!(unsent(&s, all[0]), None, "it is taken out");
    // Words are the same thing.
    s.window.nova.focus_box();
    s.run(48.0);
    s.types("Is Friday right?");
    s.run(48.0);
    assert_eq!(unsent(&s, all[1]), None, "one sees it");
    s.window.nova.act(|d| d.go(View::Thing(all[0])));
    s.run(200.0);
    assert_eq!(unsent(&s, all[1]).as_deref(), Some("Words are not sent yet"));
    s.window.nova.act(|d| d.go(View::Thing(all[1])));
    s.run(200.0);
    s.window.nova.focus_box();
    s.run(48.0);
    s.key(Key::Enter, Modifiers::default());
    s.run(48.0);
    s.window.nova.act(|d| d.go(View::Thing(all[0])));
    s.run(200.0);
    assert_eq!(unsent(&s, all[1]), None, "it went");
}

/// With each height of the rows there is a place for it.
#[test]
fn rows_of_every_height_show_what_is_unsent() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| d.add_chip(all[0], all[1]));
    for lines in ["1", "2", "3"] {
        s.window.nova.act(|d| _ = d.set("lines", lines));
        s.run(300.0);
        assert_eq!(unsent(&s, all[0]).as_deref(), Some("A session is not sent yet"), "{lines}");
        let (row, sign) = (s.window.ui.closest(row_of(&s, all[0]), ".session").unwrap(), s.one(".unsent"));
        let ([x, y, w, h], [a, b, c, d]) = (s.rect(row), s.rect(sign));
        assert!(c > 0.0 && a >= x && b >= y && a + c <= x + w && b + d <= y + h, "{lines}");
    }
}

/// Words are forgotten most in a session that was put away. Emptied by hand the sign goes at once.
#[test]
fn the_sign_stands_for_a_settled_session_and_goes_when_the_box_is_emptied() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| {
        d.typed(all[0], "Is Friday right?");
        d.settle(all[0], true);
    });
    s.until("it is settled", |s| s.all("#settled").len() == 1);
    s.press("#settled");
    s.run(400.0);
    assert_eq!(unsent(&s, all[0]).as_deref(), Some("Words are not sent yet"));
    s.window.nova.act(|d| d.typed(all[0], ""));
    s.run(32.0);
    assert_eq!(unsent(&s, all[0]), None);
}

/// It is the first row one looks at. In front of its box one sees what lies there.
#[test]
fn the_sign_stands_for_nova_too() {
    let (mut s, _) = sessions(&["Till"]);
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some() && !s.all("#nova-tile").is_empty());
    let sign = |s: &Screen| {
        let title = s.window.ui.attr(*s.all("#nova-tile .unsent").first()?, "title")?;
        title.text().map(|it| it.into_owned())
    };
    let high = s.rect(s.one("#nova-tile"));
    let id = s.window.nova.desk.nova().unwrap();
    s.window.nova.act(|d| d.typed(id, "Is Friday right?"));
    s.run(32.0);
    assert_eq!(sign(&s).as_deref(), Some("Words are not sent yet"));
    let (tile, it) = (s.rect(s.one("#nova-tile")), s.rect(s.one("#nova-tile .unsent")));
    assert_eq!(tile, high, "it moves nothing");
    assert_eq!((it[2], it[3], tile[0] + tile[2] - it[0] - it[2]), (14.0, 14.0, 12.0));
    let heard = s.window.ui.attr(s.one("#nova-tile"), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.ends_with("Words are not sent yet"), "{heard}");
    s.press("#nova-tile");
    s.run(400.0);
    assert_eq!(sign(&s), None, "one is there");
    s.window.nova.act(|d| d.go_tab(d.tabs()[0].id));
    s.run(400.0);
    assert!(sign(&s).is_some());
    s.window.nova.act(|d| d.typed(id, ""));
    s.run(32.0);
    assert_eq!(sign(&s), None);
}

/// Nothing is written in it and nobody knows it yet, so there is nothing to give. It said "On another computer".
#[test]
fn an_empty_new_tab_is_given_to_nobody_and_nothing_is_said() {
    let (mut s, all) = sessions(&["Till"]);
    s.press("#new-tab");
    s.run(300.0);
    let id = s.window.nova.desk.tab().unwrap().id;
    let tab = s.one(&format!("#tab-{id}"));
    let to = over(&mut s, tab, all[0]);
    assert_eq!((s.says(".gives-to"), s.all(".lands").len()), (String::new(), 0));
    lets_go(&mut s, to);
    assert_eq!((files(&s, all[0]), s.window.nova.note()), (0, None));
}

/// What somebody else could build with it: a card that goes into another one's place, and says so.
struct Panel(&'static str);

/// Which one went where.
#[derive(Default)]
struct Went(Vec<(&'static str, String)>);

impl Taken for Panel {
    fn sign(&self, doc: &mut Document, at: NodeId, _: &Nova) -> NodeId {
        ui!(retain doc, at => <i:{Icon::Works}/>)
    }

    fn name(&self) -> String {
        self.0.into()
    }

    fn over(&self, nova: &Nova, at: &Below, was: Option<&Over>) -> Option<Over> {
        let Below::Place(id, (x, _), r) = at else { return None };
        let says = if *x < 0.5 { "Before it" } else { "Behind it" };
        Some(Over::new(nova, To::Place(id.clone()), says, *r, was))
    }

    fn lands(self: Rc<Self>, nova: &mut Nova, to: To, _: Vec2) -> bool {
        let To::Place(id) = to else { return false };
        nova.my::<Went>().0.push((self.0, id));
        nova.tell_back("Moved", |n| _ = n.my::<Went>().0.pop());
        true
    }
}

/// It says what it is and which places it knows, and gets the hand, the light, Escape and "Bring back" with that.
#[test]
fn whatever_says_what_it_is_gets_the_hand_the_light_and_its_way_back() {
    let (mut s, _) = sessions(&["Till"]);
    let body = s.window.ui.body();
    for (id, x) in [("plums", 400), ("pears", 700)] {
        let it = s.window.ui.create(stencil_ui::Tag::Div);
        s.window
            .ui
            .set_style(it, format!("position: fixed; z-index: 9; left: {x}px; top: 300px; width: 200px; height: 80px"));
        s.window.ui.set_attr(it, "id", id);
        s.window.ui.add_class(it, "takes");
        s.window.ui.append(body, it);
        s.window.ui.on(it, stencil_ui::EventKind::PointerDown, |doc, ev| {
            crate::moving::taken(doc, ev, |_| Some(Rc::new(Panel("Plums"))));
        });
    }
    s.run(48.0);
    let (from, to) = ((450.0, 340.0), (720.0, 340.0));
    s.carries(from, to);
    assert_eq!((s.says(".carried .fades:not(.gives-to)"), s.says(".gives-to")), ("Plums".into(), "Before it".into()));
    let light = s.one(".lands");
    assert_eq!(s.rect(light), [700.0, 300.0, 200.0, 80.0]);
    s.key(Key::Escape, Modifiers::default());
    lets_go(&mut s, to);
    assert!(s.window.nova.see::<Went>().0.is_empty() && s.all(".lands").is_empty());
    s.pulls(from, to);
    assert_eq!(s.window.nova.see::<Went>().0, [("Plums", "pears".to_string())]);
    assert_eq!(way(&s), Some("Bring back"));
    s.press("#note-undo");
    assert!(s.window.nova.see::<Went>().0.is_empty());
}

/// `NOVA_PICTURES=<folder>`, Ultra black, 60 pictures for each second: a tab onto a session. At 480 the list comes at the
/// left edge first.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_onto_a_session() {
    film((1440.0, 900.0));
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_onto_a_session_at_480() {
    film((480.0, 900.0));
}

/// And beside the talk that was in front: two panes.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_onto_a_side() {
    beside((1440.0, 900.0));
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_onto_a_side_at_480() {
    beside((480.0, 900.0));
}

fn beside(size: (f32, f32)) {
    let Some(mut film) = Film::new(&format!("27-drag-beside-{}-", size.0), size, 2) else { return };
    let (mut s, all) = sessions(&["Receipt one cent off", "Berth in May", "Till on one page"]);
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    let narrow = size.0 < 640.0;
    film.begins(&mut s, if narrow { "A session beside another one" } else { "A tab beside another one" });
    let [x, y, w, h] = s.rect(s.one(".pane.on"));
    // Only the tab in front has room in a narrow row, so there another one comes out of the list.
    let held = if narrow {
        let to = s.middle(s.one("#fold"));
        film.moves(&mut s, to, 40);
        s.press("#fold");
        film.runs(&mut s, 60);
        row_of(&s, all[1])
    } else {
        tab_of(&s, all[1])
    };
    film.takes(&mut s, held);
    film.moves(&mut s, (x + w * 0.88, y + h * 0.45), 90);
    film.runs(&mut s, 44);
    film.lets_go(&mut s, 120);
    let panes = s.window.nova.desk.tab().unwrap().panes().len();
    assert_eq!(panes, 2, "two in one tab");
}

fn film(size: (f32, f32)) {
    let Some(mut film) = Film::new(&format!("27-drag-tab-{}-", size.0), size, 2) else { return };
    let (mut s, all) = sessions(&["Receipt one cent off", "Berth in May", "Till on one page"]);
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    film.begins(&mut s, "A tab onto a session");
    let held = if size.0 < 640.0 { all[2] } else { all[1] };
    let tab = tab_of(&s, held);
    film.takes(&mut s, tab);
    if size.0 < 640.0 {
        film.moves(&mut s, (5.0, 420.0), 80);
        film.runs(&mut s, 100);
    }
    let line = row_of(&s, all[0]);
    let to = s.middle(line);
    film.moves(&mut s, to, 90);
    film.runs(&mut s, 44);
    film.lets_go(&mut s, 70);
    film.moves(&mut s, (size.0 * 0.6, size.1 * 0.7), 50);
    film.runs(&mut s, 70);
    assert_eq!((files(&s, all[0]), way(&s)), (1, Some("Bring back")));
}

/// The menu of the row of this one, and what stands behind "Give to".
fn menu_of(s: &mut Screen, thing: ThingId) -> Vec<String> {
    let row = row_of(s, thing);
    s.press_with(row, PointerButton::Secondary);
    s.run(300.0);
    s.choose("Give to\u{2026}");
    s.run(300.0);
    s.each(".pop:not(.closing) .mi")
}

/// The same table without a hand: a session is given to another one, and nobody is offered who would not take it.
#[test]
fn a_session_is_given_by_the_menu_too() {
    let (mut s, all) = sessions(&["Till", "Receipt", "Berth"]);
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    let lines = menu_of(&mut s, all[1]);
    assert_eq!(
        lines,
        ["Berth", "Till", "Nova", "Search sessions"],
        "not itself, and no new session: its place is in the list"
    );
    s.choose("Till");
    s.run(300.0);
    assert_eq!((files(&s, all[0]), s.window.nova.note()), (1, Some("Given to Till")));
    assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "one stays where one is");
    // And any other by its name.
    menu_of(&mut s, all[1]);
    s.choose("Search sessions");
    s.run(400.0);
    s.types("ber");
    s.until("one is found", |s| s.all(".hit").len() == 1);
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(files(&s, all[2]), 1);
}
