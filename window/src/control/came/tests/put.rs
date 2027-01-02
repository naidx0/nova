//! A letter that is taken to the list at the left: onto a session, and onto an empty place, in a wide window and in one that
//! has no room for the list. Before one lets go one reads what will happen, and nothing is ever sent by it.

use super::*;
use stencil_ui::NodeId;

const BOAT: &str = "The boat for the week in May";

/// The room under the last line of the list, where nothing is.
pub fn empty_place(s: &mut Screen) -> (f32, f32) {
    let [x, top, w, high] = left_of(s);
    let at = (x + w / 2.0, under_all(s) + 120.0);
    assert!(at.1 < top + high - 60.0, "there is no empty place: {at:?}");
    at
}

/// The list, also where it lies over the window.
fn left_of(s: &mut Screen) -> [f32; 4] {
    let all: Vec<_> = s.all(".left").into_iter().map(|it| s.rect(it)).collect();
    all.into_iter().rfind(|it| it[2] > 0.0 && it[3] > 100.0).unwrap()
}

/// Where the last line ends.
fn under_all(s: &mut Screen) -> f32 {
    let all = s.all(".left .line:not(.bye)").into_iter().map(|it| s.rect(it)).map(|[_, y, _, h]| y + h);
    all.fold(0.0, f32::max)
}

/// It is in the hand over the line of this session, and which one that is.
fn over_a_session(s: &mut Screen) -> ThingId {
    let (row, line) = (row_of(s, "The boat"), s.one(".session .what"));
    let (from, to) = (middle(s, row), middle(s, line));
    s.carries(from, to);
    thing_of(s, line)
}

/// Another window began a session. While a hand is over the list that waits (decided 88), and a pin does not. Nobody draws
/// that window any more after this, so its messages have to be out before. No time goes by for the hand while the engine is
/// slow: where it rests for long a session opens.
fn another_comes(s: &mut Screen) {
    let mut other = s.beside();
    other.until("the engine", |s| s.window.nova.desk.nova().is_some());
    other.press("#new-tab");
    other.say("say The till is near");
    other.until("its answer", |s| s.says(".answer").contains("The till is near"));
    let new = other.window.nova.here().unwrap();
    s.comes("it is known", |s| s.window.nova.desk.entry(new).is_some());
    s.run(100.0);
    assert_eq!(s.all(".session").len(), 1, "it waits: {}", s.says(".left"));
    other.window.nova.act(|d| d.pin(new, true));
    other.goes_out();
    s.comes("it is in the list", |s| s.all(".session").len() == 2);
}

fn name_of(s: &Screen, thing: ThingId) -> String {
    s.window.nova.desk.thing(thing).unwrap().name.clone()
}

fn way(s: &Screen) -> Option<&'static str> {
    s.window.nova.way().map(|it| it.0)
}

fn is_in(outer: [f32; 4], [x, y, w, h]: [f32; 4]) -> bool {
    let [ox, oy, ow, oh] = outer;
    x >= ox - 1.0 && y >= oy - 1.0 && x + w <= ox + ow + 1.0 && y + h <= oy + oh + 1.0
}

/// It names the session that gets it, with the word of the button in the Inbox. Then it lies in that box and is not sent.
#[test]
fn a_letter_over_a_session_says_who_gets_it_and_lies_in_its_box() {
    let mut s = beside_a_session();
    let thing = over_a_session(&mut s);
    let name = name_of(&s, thing);
    assert_eq!(s.says(".gives-to"), format!("Send to {name}"));
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    lets_go(&mut s, to);
    assert_eq!(s.window.nova.desk.front(), View::Control, "one stays where one is");
    assert_eq!(s.window.nova.desk.paper(thing).files.len(), 1);
    assert_eq!(s.window.nova.note(), Some(&*format!("Sent to {name}")));
    assert!(!s.log().contains(nova_model::FROM_INBOX), "nothing went");
}

/// One press takes it out of that box again, for ten seconds. What lay there before stays.
#[test]
fn what_was_given_is_brought_back_with_one_press_for_ten_seconds() {
    for presses in [true, false] {
        let mut s = beside_a_session();
        let line = s.one(".session .what");
        let thing = thing_of(&s, line);
        let (row, to) = (row_of(&s, "Search finds nothing"), middle(&mut s, line));
        let from = middle(&mut s, row);
        s.pulls(from, to);
        s.run(400.0);
        over_a_session(&mut s);
        lets_go(&mut s, to);
        assert_eq!((s.window.nova.desk.paper(thing).files.len(), way(&s)), (2, Some("Reopen")));
        s.run(9_000.0);
        assert_eq!(way(&s), Some("Reopen"), "it still stands there");
        if presses {
            s.press("#note-undo");
            let left = s.window.nova.desk.paper(thing).files.to_vec();
            assert!(left.len() == 1 && !left[0].contains(BOAT), "{left:?}");
            assert_eq!(s.all(".mail-one").len(), 3, "all of it is in the Inbox as before");
        } else {
            s.run(1_500.0);
            assert_eq!((way(&s), s.window.nova.desk.paper(thing).files.len()), (None, 2));
        }
    }
}

/// Where the list has no line there is room for a new one. It lights up from under the last line, and says it.
#[test]
fn a_letter_on_an_empty_place_in_the_list_begins_a_session_with_it() {
    let mut s = beside_a_session();
    let tabs = s.window.nova.desk.tabs().len();
    let row = row_of(&s, "The boat");
    let (from, to) = (middle(&mut s, row), empty_place(&mut s));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "New session with this email");
    let (light, list, last) = (s.one(".lands"), left_of(&mut s), under_all(&mut s));
    let light = s.rect(light);
    assert!(is_in(list, light) && light[1] >= last - 1.0, "{light:?} in {list:?} under {last}");
    assert!(is_in(light, [to.0, to.1, 0.0, 0.0]), "the hand is in it: {light:?}");
    lets_go(&mut s, to);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
    assert_eq!(s.says(".chip-letter"), BOAT);
    let View::New(new) = s.window.nova.desk.front() else { panic!("{:?}", s.window.nova.desk.front()) };
    let words = s.window.ui.get_element_by_id(&crate::nova::box_id(new));
    assert!(words.is_some() && s.window.ui.focused() == words, "the keys are there");
    assert!(!s.log().contains(nova_model::FROM_INBOX), "nothing went");
    s.types("Is Friday right?");
    assert_eq!(s.window.nova.desk.paper(new).text, "Is Friday right?");
    // It is as if nothing had been taken.
    s.press("#note-undo");
    assert_eq!((s.window.nova.desk.front(), s.window.nova.desk.tabs().len()), (View::New(new), tabs + 1));
    assert_eq!(s.window.nova.desk.paper(new).text, "Is Friday right?", "what one wrote meanwhile stays");
    assert!(s.window.nova.desk.paper(new).files.is_empty());
}

/// Brought back before anybody wrote, the new session goes too, and one is in the Inbox again.
#[test]
fn a_session_that_only_had_the_letter_goes_with_it() {
    let mut s = beside_a_session();
    let tabs = s.window.nova.desk.tabs().len();
    let row = row_of(&s, "The boat");
    let (from, to) = (middle(&mut s, row), empty_place(&mut s));
    s.pulls(from, to);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
    s.press("#note-undo");
    s.run(300.0);
    assert_eq!((s.window.nova.desk.front(), s.window.nova.desk.tabs().len()), (View::Control, tabs));
}

/// One of them is a ticket, so they are not called letters.
#[test]
fn several_letters_on_an_empty_place_begin_one_session_with_all_of_them() {
    let mut s = beside_a_session();
    for title in ["The boat", "Search finds nothing"] {
        let row = row_of(&s, title);
        let tick = s.window.ui.parent(row).unwrap();
        let tick = s.part(tick, ".mail-box");
        s.press_with(tick, PointerButton::Primary);
    }
    let row = row_of(&s, "The boat");
    let (from, to) = (middle(&mut s, row), empty_place(&mut s));
    let tabs = s.window.nova.desk.tabs().len();
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "New session with these 2");
    lets_go(&mut s, to);
    s.until("both", |s| s.all(".chip-letter").len() == 2);
    assert_eq!(s.window.nova.desk.tabs().len(), tabs + 1);
}

/// The hand holds a pile, and says how many. The row of who got them says that they lie there.
#[test]
fn three_letters_in_the_hand_are_one_pile_with_its_number() {
    let mut s = Screen::with(|data| letters(data, &POST));
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    s.until("its end", |s| s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    opens(&mut s);
    s.until("the list", |s| s.all(".mail-one").len() == POST.len());
    ticks(&mut s, &["Keys for the shed", "Who opens on Monday", "The plums are ripe"]);
    let (row, line) = (row_of(&s, "Who opens on Monday"), s.one(".session .what"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, line));
    s.carries(from, to);
    assert_eq!(s.says(".carried.pile .fades:not(.gives-to)"), "3 emails");
    assert_eq!(s.says(".gives-to"), format!("Send to {}", name_of(&s, thing)));
    lets_go(&mut s, to);
    assert_eq!(s.window.nova.desk.paper(thing).files.len(), 3);
    let sign = s.one(".session .unsent");
    assert_eq!(s.window.ui.attr(sign, "title").unwrap().text().unwrap(), "3 unsent emails");
}

fn ticks(s: &mut Screen, titles: &[&str]) {
    for title in titles {
        let row = row_of(s, title);
        let row = s.window.ui.parent(row).unwrap();
        let tick = s.part(row, ".mail-box");
        s.press_with(tick, PointerButton::Primary);
    }
}

/// A line that leads somewhere, a page and what is settled are no empty place.
#[test]
fn what_stands_in_the_list_and_takes_nothing_does_not_light_up() {
    let mut s = beside_a_session();
    let thing = thing_of(&s, s.one(".session .what"));
    s.window.nova.act(|d| d.settle(thing, true));
    s.until("it is settled", |s| s.all("#settled").len() == 1);
    s.run(400.0);
    let (row, head) = (row_of(&s, "The boat"), s.one("#settled"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, head));
    s.carries(from, to);
    assert!(s.all(".lands").is_empty() && s.says(".gives-to").is_empty(), "{}", s.says(".carries"));
    lets_go(&mut s, to);
    s.run(400.0);
    assert!(s.all(".carried").is_empty() && s.all(".chip-letter").is_empty());
}

/// Escape, the window that loses the keyboard, and letting go beside the window: nothing began and nothing lies anywhere.
#[test]
fn over_an_empty_place_escape_and_letting_go_outside_begin_nothing() {
    for how in ["Escape", "away", "outside"] {
        let mut s = beside_a_session();
        let tabs = s.window.nova.desk.tabs().len();
        let row = row_of(&s, "The boat");
        let (from, to) = (middle(&mut s, row), empty_place(&mut s));
        s.carries(from, to);
        assert_eq!(s.all(".lands").len(), 1, "{how}");
        match how {
            "Escape" => plain(&mut s, Key::Escape),
            "away" => crate::moving::breaks(&mut s.window.ui),
            _ => moves_to(&mut s, (-60.0, to.1)),
        }
        let at = if how == "outside" { (-60.0, to.1) } else { to };
        lets_go(&mut s, at);
        s.run(400.0);
        assert!(s.all(".carried").is_empty() && s.all(".lifted").is_empty(), "{how}");
        assert_eq!((s.window.nova.desk.front(), s.window.nova.desk.tabs().len()), (View::Control, tabs), "{how}");
        assert_eq!((s.all(".mail-one").len(), way(&s)), (3, None), "{how}");
    }
}

/// Another session begins while one holds it: the empty place is under that one now.
#[test]
fn the_empty_place_goes_down_with_a_line_that_comes() {
    let mut s = beside_a_session();
    let row = row_of(&s, "The boat");
    let (from, to) = (middle(&mut s, row), empty_place(&mut s));
    s.carries(from, to);
    let light = |s: &mut Screen| {
        let it = s.one(".lands");
        s.rect(it)[1]
    };
    let before = light(&mut s);
    another_comes(&mut s);
    s.run(400.0);
    // The hand did not move.
    let (now, last) = (light(&mut s), under_all(&mut s));
    assert!(now > before && now >= last - 1.0, "{before}, then {now} under {last}");
    lets_go(&mut s, to);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
}

/// A session comes in while the hand rests over another one: who was named still gets it, and the light is where that is now.
#[test]
fn who_was_named_gets_it_when_the_lines_move_under_the_hand() {
    let mut s = beside_a_session();
    let thing = over_a_session(&mut s);
    let name = name_of(&s, thing);
    another_comes(&mut s);
    s.run(400.0);
    let line = s.window.ui.get_element_by_id(&format!("side-{thing}")).unwrap();
    let (light, line) = (s.one(".lands"), s.window.ui.closest(line, ".line").unwrap());
    let (light, line) = (s.rect(light), s.rect(line));
    assert_eq!((light, s.says(".gives-to")), (line, format!("Send to {name}")));
    let to = (line[0] + line[2] / 2.0, line[1] + line[3] / 2.0);
    // Wherever that is: the hand let go where it was.
    lets_go(&mut s, to);
    assert_eq!(s.window.nova.desk.paper(thing).files.len(), 1);
    assert_eq!(s.window.nova.desk.things().filter(|it| !s.window.nova.desk.paper(it.id).files.is_empty()).count(), 1);
}

/// The one in the hand goes from the Inbox meanwhile, as when it is cleared on the phone. It is still given.
#[test]
fn a_letter_that_is_cleared_meanwhile_still_begins_a_session() {
    let mut s = beside_a_session();
    let row = row_of(&s, "Search finds nothing");
    let (from, to) = (middle(&mut s, row), empty_place(&mut s));
    s.carries(from, to);
    s.window.nova.act(|d| d.look_for(|look| look.words = "boat".into()));
    s.until("its line is gone", |s| !s.says(".mail-list").contains("Search finds nothing"));
    lets_go(&mut s, to);
    s.until("the chip", |s| s.says(".chip-letter").contains("Search finds nothing"));
}

/// Where a window is too narrow for the list, its button at the top brings it while one holds something over it.
fn at_480(over: impl Fn(&mut Screen) -> (f32, f32)) -> (Screen, (f32, f32)) {
    let mut s = beside_a_session();
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(600.0);
    assert!(s.all(".session").is_empty(), "there is no room for it");
    let (row, fold) = (row_of(&s, "The boat"), s.one("#fold"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, fold));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Hold to see your sessions");
    s.run(700.0);
    assert_eq!((s.all(".left.over").len(), s.all(".carried.gives").len()), (1, 1), "it came, and the hand is full");
    s.run(400.0);
    let to = over(&mut s);
    moves_to(&mut s, to);
    (s, to)
}

fn line_in(s: &mut Screen) -> (f32, f32) {
    let line: NodeId = s.one(".left.over .session .what");
    middle(s, line)
}

#[test]
fn in_a_narrow_window_the_list_comes_and_a_session_takes_it() {
    let (mut s, to) = at_480(line_in);
    let thing = thing_of(&s, s.one(".left.over .session .what"));
    assert_eq!(s.says(".gives-to"), format!("Send to {}", name_of(&s, thing)));
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!(s.window.nova.desk.paper(thing).files.len(), 1);
    assert!(s.all(".left.over").is_empty() && s.window.nova.desk.front() == View::Control, "the list goes again");
    assert_eq!(way(&s), Some("Reopen"));
}

#[test]
fn in_a_narrow_window_an_empty_place_of_the_list_begins_a_session() {
    let (mut s, to) = at_480(empty_place);
    assert_eq!(s.says(".gives-to"), "New session with this email");
    lets_go(&mut s, to);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
    s.run(400.0);
    assert!(s.all(".left.over").is_empty() && matches!(s.window.nova.desk.front(), View::New(_)));
}

/// The list came for what was in the hand, so with Escape it goes with it.
#[test]
fn in_a_narrow_window_escape_takes_the_list_away_again() {
    let (mut s, to) = at_480(line_in);
    plain(&mut s, Key::Escape);
    lets_go(&mut s, to);
    s.run(400.0);
    assert!(s.all(".carried").is_empty() && s.all(".left.over").is_empty(), "{}", s.text());
    assert_eq!(s.window.nova.desk.front(), View::Control);
}

/// How bright the window is at this point.
fn bright(s: &mut Screen, (x, y): (f32, f32)) -> u32 {
    let image = s.image();
    let part = image.width as f32 / s.window.ui.viewport.w;
    let at = (y * part) as u32 * image.width + (x * part) as u32;
    image.pixels[at as usize].0[..3].iter().map(|it| u32::from(*it)).sum()
}

/// The list lies over the window there, and the light lies over the list. A row does not show what one can press on it, for
/// the hand is full.
#[test]
fn in_a_narrow_window_the_light_is_seen_on_the_list() {
    let (mut s, _) = at_480(empty_place);
    s.run(400.0);
    let light = s.one(".lands");
    let [x, y, _, high] = s.rect(light);
    // Away from the hand, and from what it holds.
    let (inside, beside) = ((x + 12.0, y + high - 20.0), (x + 12.0, y - 2.0));
    let (lit, dark) = (bright(&mut s, inside), bright(&mut s, beside));
    assert!(lit > dark + 15, "{lit} in the light and {dark} over it");
    let to = line_in(&mut s);
    moves_to(&mut s, to);
    s.run(400.0);
    let can = s.one(".left.over .session .can");
    let opacity = s.window.ui.node(can).style().computed.number(stencil_ui::css::Property::Opacity);
    assert!(opacity.is_some_and(|it| it < 0.01), "the hand is full: {opacity:?}");
}

/// Nova stands on top of the list, and it is a row like any other: it gets the letter, and one stays where one is.
#[test]
fn nova_on_top_of_the_list_takes_a_letter_like_any_session() {
    let mut s = beside_a_session();
    let row = row_of(&s, "The boat");
    let tile = s.one("#nova-tile");
    let (from, to) = (middle(&mut s, row), middle(&mut s, tile));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "Send to Nova");
    let light = s.one(".lands");
    assert_eq!(s.rect(light), s.rect(tile));
    lets_go(&mut s, to);
    let nova = s.window.nova.desk.nova().unwrap();
    assert_eq!(s.window.nova.desk.paper(nova).files.len(), 1);
    assert_eq!((s.window.nova.desk.front(), s.window.nova.note()), (View::Control, Some("Sent to Nova")));
}

/// A session that was put away takes it as well, says that it comes back with it, and does. Brought back it is put away again.
#[test]
fn a_settled_session_takes_a_letter_and_comes_back_with_it() {
    let mut s = beside_a_session();
    let thing = thing_of(&s, s.one(".session .what"));
    let name = name_of(&s, thing);
    s.window.nova.act(|d| d.settle(thing, true));
    s.until("it is settled", |s| s.all("#settled").len() == 1);
    s.press("#settled");
    s.run(400.0);
    let settled = |s: &Screen| s.window.nova.desk.thing(thing).unwrap().settled;
    assert!(settled(&s));
    let (row, line) = (row_of(&s, "The boat"), s.one(".session .what"));
    let (from, to) = (middle(&mut s, row), middle(&mut s, line));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), format!("Send to {name} and reopen it"));
    assert!(settled(&s), "nothing happens before one lets go");
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!((settled(&s), s.window.nova.desk.paper(thing).files.len()), (false, 1));
    assert_eq!(s.window.nova.desk.front(), View::Control, "one stays where one is");
    s.press("#note-undo");
    s.run(400.0);
    assert_eq!((settled(&s), s.window.nova.desk.paper(thing).files.len()), (true, 0));
}

/// At the left edge of a window that has no room for the list it comes as well, after the same time, and goes with the hand.
#[test]
fn held_at_the_left_edge_the_list_comes_and_goes_again() {
    let mut s = beside_a_session();
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(600.0);
    let row = row_of(&s, "The boat");
    let (from, edge) = (middle(&mut s, row), (3.0, 500.0));
    s.carries(from, edge);
    assert_eq!(s.says(".gives-to"), "Hold to see your sessions");
    s.run(300.0);
    assert!(s.all(".left.over").is_empty(), "somebody only passes there");
    s.run(400.0);
    assert_eq!((s.all(".left.over").len(), s.all(".carried.gives").len()), (1, 1));
    s.run(300.0);
    let to = line_in(&mut s);
    moves_to(&mut s, to);
    let thing = thing_of(&s, s.one(".left.over .session .what"));
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!((s.all(".left.over").len(), s.window.nova.desk.paper(thing).files.len()), (0, 1));
}

/// While one pane fills the window there is no list either.
#[test]
fn held_at_the_left_edge_the_list_comes_over_a_pane_that_fills_the_window() {
    let mut s = beside_a_session();
    let session = s.one(".session .what");
    let thing = thing_of(&s, session);
    s.press_with(session, PointerButton::Primary);
    s.run(400.0);
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.run(600.0);
    s.key(Key::Char('i'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("its letters", |s| s.all(".small .mail-one").len() == 3);
    s.run(400.0);
    assert!(s.window.nova.large() && s.sees(".session").is_empty(), "nothing is beside it");
    let row = row_of(&s, "The boat");
    let (from, edge) = (middle(&mut s, row), (3.0, 500.0));
    s.carries(from, edge);
    assert_eq!(s.says(".gives-to"), "Hold to see your sessions");
    s.run(700.0);
    s.run(400.0);
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    moves_to(&mut s, to);
    assert_eq!(s.says(".gives-to"), format!("Send to {}", name_of(&s, thing)));
    lets_go(&mut s, to);
    s.run(800.0);
    assert_eq!((s.sees(".session").len(), s.window.nova.desk.paper(thing).files.len()), (0, 1), "it goes again");
}

/// With the list beside it the edge is no place of its own.
#[test]
fn with_the_list_there_the_left_edge_brings_nothing() {
    let mut s = beside_a_session();
    let row = row_of(&s, "The boat");
    let from = middle(&mut s, row);
    s.carries(from, (3.0, 500.0));
    s.run(700.0);
    assert!(
        s.all(".left.over").is_empty() && !s.says(".gives-to").contains("Hold to see your sessions"),
        "{}",
        s.says(".carries")
    );
}

/// The newest last.
const POST: [(&str, &str, bool); 7] = [
    ("The harbour", "Your berth from May on", true),
    ("Dan Oduya", "Keys for the shed", true),
    ("The printer", "Is 300 g right for the spring list?", true),
    ("Orchard news", "Pears, quinces and a new press", true),
    ("Cleo Marsh", "Who opens on Monday", true),
    ("Bo Ek", "My receipt says one cent less than the till", true),
    ("Ada Byron", "The plums are ripe", true),
];

/// `NOVA_PICTURES=<folder>`, Ultra black, 60 pictures for each second: a letter onto a session in the list, and one onto the
/// empty place under it. At 480 the hand waits at the button of the list first. Each by itself, for they take long to draw.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_letter_onto_a_session() {
    films((1440.0, 900.0), false, 1);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_letter_onto_an_empty_place() {
    films((1440.0, 900.0), true, 1);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_letter_onto_a_session_at_480() {
    films((480.0, 900.0), false, 1);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_letter_onto_an_empty_place_at_480() {
    films((480.0, 900.0), true, 1);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_three_letters_onto_a_session() {
    films((1440.0, 900.0), false, 3);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_three_letters_onto_a_session_at_480() {
    films((480.0, 900.0), false, 3);
}

fn films(size: (f32, f32), empty: bool, many: usize) {
    let (name, title) = match (empty, many) {
        (true, _) => ("empty", "A letter onto an empty place"),
        (_, 1) => ("session", "A letter onto a session"),
        _ => ("three", "Three letters onto a session"),
    };
    let Some(mut film) = super::pulled::Film::new(&format!("27-drag-{name}-{}-", size.0), size, 2) else { return };
    let mut s = Screen::with(|data| letters(data, &POST));
    for (name, says) in [("Receipt one cent off", "The till rounds twice."), ("Till on one page", "It is on one page.")]
    {
        s.press("#new-tab");
        s.say(&format!("say {says}"));
        s.until("an answer", |s| s.says(".answer").contains(says));
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.rename(thing, name));
    }
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    opens(&mut s);
    s.until("the list", |s| s.all(".mail-one").len() == POST.len());
    if many > 1 {
        ticks(&mut s, &["My receipt says", "Keys for the shed", "Who opens on Monday"]);
    }
    film.begins(&mut s, title);
    let row = row_of(&s, "one cent less");
    film.takes(&mut s, row);
    if size.0 < 640.0 {
        let fold = s.one("#fold");
        let to = middle(&mut s, fold);
        film.moves(&mut s, to, 60);
        film.runs(&mut s, 100);
    }
    let to = if empty {
        empty_place(&mut s)
    } else {
        let named = |s: &Screen, it: &NodeId| s.window.ui.text_content(*it).contains("Receipt");
        let line = s.all(".session .what").into_iter().find(|it| named(&s, it)).unwrap();
        middle(&mut s, line)
    };
    film.moves(&mut s, to, 80);
    // As long as one reads what will happen, and shorter than it takes to open the session.
    film.runs(&mut s, 44);
    film.lets_go(&mut s, 70);
    // Away from the row, or one sees what one can press there and not what lies in its box.
    film.moves(&mut s, (size.0 * 0.6, size.1 * 0.7), 50);
    film.runs(&mut s, 70);
    assert_eq!(way(&s), Some("Reopen"));
}
