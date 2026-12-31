//! How it feels to take a letter to a list that is longer than the window: it scrolls at its edges, a closed group opens, and
//! no picture takes longer than with a few sessions.

use super::*;
use nova_desk::HERE;
use nova_model::{Down, Row, Thing, Workspace, WorkspaceId};
use stencil_ui::{InputEvent, NodeId, Pointer, PointerType};

/// So many sessions more in the list, the newest first, and in groups if they say so.
fn many(count: usize, group: impl Fn(usize) -> Option<String>) -> Screen {
    let mut s = beside_a_session();
    let now = s.window.nova.desk.now();
    let mut space = Workspace::new(WorkspaceId::new(), "Harbour".into(), None, now);
    space.rev = 1;
    let mut rows = vec![Row::Workspace(space.clone())];
    rows.extend((0..count).map(|n| {
        let kind = nova_model::Kind::Thread { pick: None };
        let mut it = Thing::new(ThingId::new(), space.id, kind, format!("Berth {n}"), now - 60_000 * (n as i64 + 1));
        (it.rev, it.mark, it.group) = (1, nova_model::Mark::Seen, group(n));
        Row::Thing(it)
    }));
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(600.0);
    s
}

/// All of them in one open group.
fn long(count: usize) -> Screen {
    let mut s = many(count, |_| Some("Pier".into()));
    s.window.nova.act(|d| d.fold_group("Pier"));
    s.run(600.0);
    s
}

/// The row of this one.
fn line_of(s: &Screen, name: &str) -> NodeId {
    let all = s.all(".session .what").into_iter();
    all.clone().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap_or_else(|| panic!("no {name}"))
}

fn list(s: &Screen) -> NodeId {
    s.one(".left .list")
}

fn down(s: &Screen) -> f32 {
    s.window.ui.node(list(s)).scroll.y
}

/// A letter is in the hand, over the list, so far from its upper or lower end.
fn held_at_the_end(s: &mut Screen, below: bool) -> (f32, f32) {
    let row = row_of(s, "The boat");
    let from = middle(s, row);
    let [x, y, w, h] = s.rect(list(s));
    let to = (x + w / 2.0, if below { y + h - 6.0 } else { y + 6.0 });
    s.carries(from, to);
    to
}

/// A session that is out of sight comes into it, and takes the letter there. The hand does not move for that.
#[test]
fn the_list_goes_on_under_a_hand_that_is_held_at_its_end() {
    let mut s = long(200);
    assert_eq!(down(&s), 0.0);
    let to = held_at_the_end(&mut s, true);
    s.run(1_000.0);
    let far = down(&s);
    assert!(far > 200.0, "{far}");
    for _ in 0..60 {
        assert_eq!((s.all(".gives-light").len(), s.all(".gives-to").len()), (1, 1), "nothing flickers");
        s.run(1000.0 / 60.0);
    }
    // What lights up is what is under the hand now.
    let says = s.says(".gives-to");
    let [x, y, w, h] = s.rect(s.one(".gives-light"));
    assert!(to.0 > x && to.0 < x + w && to.1 > y - 1.0 && to.1 < y + h + 1.0, "{to:?} in {:?}", [x, y, w, h]);
    lets_go(&mut s, to);
    let after = down(&s);
    s.run(400.0);
    assert_eq!(down(&s), after, "it stands still when the hand is empty");
    let name = says.strip_prefix("Give to ").unwrap();
    let id = s.window.nova.desk.things().find(|it| it.name == name).unwrap().id;
    assert_eq!(s.window.nova.desk.paper(id).files.len(), 1, "{name}");
}

/// It goes on the quicker the nearer to the end, back up as well, and not at all in the middle.
#[test]
fn the_list_stands_still_in_its_middle_and_goes_back_up() {
    let mut s = long(200);
    let at = held_at_the_end(&mut s, true);
    s.run(1_000.0);
    moves_to(&mut s, (at.0, 450.0));
    let there = down(&s);
    s.run(600.0);
    assert_eq!(down(&s), there);
    let [_, y, ..] = s.rect(list(&s));
    moves_to(&mut s, (at.0, y + 6.0));
    s.run(3_000.0);
    assert!(down(&s) < there, "{there}");
    s.key(Key::Escape, Modifiers::default());
    let after = down(&s);
    s.run(600.0);
    assert_eq!(down(&s), after);
}

fn head(s: &Screen, name: &str) -> NodeId {
    s.window.ui.get_element_by_id(&format!("group-{name}")).unwrap()
}

fn is_open(s: &Screen, name: &str) -> bool {
    s.window.ui.attr(head(s, name), "aria-expanded").unwrap().text().unwrap() == "true"
}

fn over_the_group(s: &mut Screen) -> (f32, f32) {
    let (row, group) = (row_of(s, "The boat"), head(s, "Pier"));
    let (from, to) = (middle(s, row), middle(s, group));
    s.carries(from, to);
    to
}

/// Half a second over a closed group, and one sees who is in it and can give it to one of them.
#[test]
fn a_closed_group_opens_under_a_hand_and_takes_what_is_given_to_one_in_it() {
    let mut s = many(6, |n| (n > 2).then(|| "Pier".into()));
    assert!(!is_open(&s, "Pier"));
    over_the_group(&mut s);
    s.run(300.0);
    assert!(!is_open(&s, "Pier"), "one passes there");
    s.run(400.0);
    assert!(is_open(&s, "Pier"));
    s.run(400.0);
    let id = s.window.nova.desk.things().find(|it| it.name == "Berth 4").unwrap().id;
    let line = line_of(&s, "Berth 4");
    let to = middle(&mut s, line);
    moves_to(&mut s, to);
    assert_eq!(s.says(".gives-to"), "Give to Berth 4");
    lets_go(&mut s, to);
    s.run(400.0);
    assert_eq!(s.window.nova.desk.paper(id).files.len(), 1);
    assert!(is_open(&s, "Pier"), "one sees where it went");
}

/// The two that everybody has open in the same way: those in no group, and those that are done.
#[test]
fn default_and_settled_open_under_a_hand_too() {
    for (id, settles) in [("default", false), ("settled", true)] {
        let mut s = many(3, |_| None);
        if settles {
            let mut done = s.window.nova.desk.things().find(|it| it.name == "Berth 1").unwrap().clone();
            (done.rev, done.settled) = (2, true);
            let rows = vec![Row::Thing(done)];
            s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 2, rows, anew: false }));
        } else {
            s.window.nova.act(|d| d.fold_default());
        }
        s.run(600.0);
        let open =
            |s: &Screen| s.window.ui.attr(s.one(&format!("#{id}")), "aria-expanded").unwrap().text().unwrap() == "true";
        assert!(!open(&s), "{id}");
        let (row, head) = (row_of(&s, "The boat"), s.one(&format!("#{id}")));
        let (from, to) = (middle(&mut s, row), middle(&mut s, head));
        s.carries(from, to);
        s.run(300.0);
        assert!(!open(&s), "one passes there");
        s.run(800.0);
        assert!(open(&s), "{id}");
        let line = line_of(&s, "Berth 1");
        let to = middle(&mut s, line);
        moves_to(&mut s, to);
        let back = if settles { ", back from Settled" } else { "" };
        assert_eq!(s.says(".gives-to"), format!("Give to Berth 1{back}"));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        assert!(!open(&s), "{id}: nothing went there");
    }
}

/// Who only came by finds it as it was.
#[test]
fn a_group_that_opened_for_a_hand_closes_when_nothing_went_there() {
    for lands in [false, true] {
        let mut s = many(6, |n| (n > 2).then(|| "Pier".into()));
        over_the_group(&mut s);
        s.run(700.0);
        assert!(is_open(&s, "Pier"));
        if lands {
            let line = line_of(&s, "Berth 0");
            let to = middle(&mut s, line);
            moves_to(&mut s, to);
            lets_go(&mut s, to);
        } else {
            s.key(Key::Escape, Modifiers::default());
        }
        s.run(400.0);
        assert!(!is_open(&s, "Pier"), "{lands}");
    }
}

/// Somebody closed it by another way while the hand was full, and nothing opens because of that.
#[test]
fn a_group_that_somebody_else_closed_meanwhile_stays_closed() {
    let mut s = many(6, |n| (n > 2).then(|| "Pier".into()));
    over_the_group(&mut s);
    s.run(700.0);
    assert!(is_open(&s, "Pier"));
    s.window.nova.act(|d| d.fold_group("Pier"));
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert!(!is_open(&s, "Pier"));
}

/// A press that moves less than five points is a press.
#[test]
fn a_hand_that_shakes_does_not_take_anything() {
    let mut s = beside_a_session();
    let row = row_of(&s, "The boat");
    let (x, y) = middle(&mut s, row);
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
    moves_to(&mut s, (x + 4.5, y));
    assert_eq!(s.all(".carried").len(), 0);
    moves_to(&mut s, (x + 5.0, y));
    assert_eq!(s.all(".carried").len(), 1);
    s.key(Key::Escape, Modifiers::default());
}

/// With a finger one scrolls. It takes hold only where it rested first.
#[test]
fn a_finger_scrolls_and_takes_hold_only_where_it_rests() {
    for (rests, held) in [(0.0, 0), (350.0, 1)] {
        let mut s = beside_a_session();
        let row = row_of(&s, "The boat");
        let (x, y) = middle(&mut s, row);
        let (pointer, mods) = (Pointer { kind: PointerType::Touch, ..Pointer::default() }, Modifiers::default());
        s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
        s.run(rests);
        for n in 1..6 {
            s.does(InputEvent::PointerMove { x: x + n as f32 * 8.0, y, pointer, mods });
            s.run(32.0);
        }
        assert_eq!(s.all(".carried").len(), held, "{rests}");
        s.does(InputEvent::PointerUp { x: x + 40.0, y, button: PointerButton::Primary, pointer, mods });
        s.run(500.0);
        assert_eq!(s.all(".carried").len(), 0);
    }
}

/// Two thousand sessions, all in the list, and a letter goes over them: a picture is there in time for the next.
#[test]
#[ignore = "measures a time, alone and optimized"]
fn two_thousand_sessions_do_not_hold_up_the_hand() {
    let mut s = long(2_000);
    assert_eq!(s.window.nova.desk.group(0).unwrap().count, 2_000);
    let to = held_at_the_end(&mut s, true);
    let mut took = Vec::new();
    for n in 0..120 {
        let y = to.1 - (n % 60) as f32 * 9.0;
        let from = std::time::Instant::now();
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x: to.0, y, pointer, mods });
        s.run(16.0);
        took.push(from.elapsed().as_secs_f64() * 1_000.0);
    }
    took.sort_by(f64::total_cmp);
    println!("a picture takes {:.2} ms, the slowest of a hundred {:.2} ms", took[60], took[118]);
    assert!(took[118] < 8.0, "{took:?}");
}
