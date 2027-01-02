//! The head of a group is taken and put elsewhere, by hand, by key and from its menu, and a session goes into a new group
//! that waits at the end of the list. Every name here is made up.

use nova_model::ThingId;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, PointerType};

use super::tests::with;
use crate::control::came::tests::pulled::Film;
use crate::table::tests::{row_of, sessions};
use crate::tests::Screen;

const HEADS: &str = ".left .list .line:not(.bye) :is(#default, .head.group)";
const SESSIONS: &str = ".left .list .line:not(.bye) .session";
const ALT: Modifiers = Modifiers { alt: true, primary: false, secondary: false, shift: false, alt_right: false };

fn id(s: &Screen, it: NodeId) -> String {
    s.window.ui.attr(it, "id").unwrap().text().unwrap().into_owned()
}

/// By where one sees them, from top to bottom.
fn heads(s: &mut Screen) -> Vec<String> {
    let mut all: Vec<_> = s.all(HEADS).into_iter().map(|it| (s.rect(it)[1], id(s, it))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|it| it.1.trim_start_matches("group-").to_owned()).collect()
}

fn head(s: &Screen, name: &str) -> NodeId {
    s.one(&format!(
        ".left .line:not(.bye) [id=\"{}\"]",
        if name == "default" { name.into() } else { format!("group-{name}") }
    ))
}

fn at(s: &mut Screen, name: &str) -> (f32, f32) {
    let node = head(s, name);
    s.middle(node)
}

/// Twelve sessions, three in each of four. All are open.
fn house() -> Screen {
    let of = [None, Some("Shop"), Some("Taxes"), Some("Website")];
    open(with(12, |n, it| it.group = of[n as usize % 4].map(Into::into)), 4)
}

fn open(mut s: Screen, many: usize) -> Screen {
    s.until("all heads", |s| s.all(HEADS).len() == many);
    for it in heads(&mut s).into_iter().filter(|it| it != "default") {
        if !s.window.nova.desk.is_unfolded(Some(&it)) {
            s.window.nova.act(|d| d.fold_group(&it));
        }
    }
    s.run(600.0);
    s
}

fn moves(s: &mut Screen, (x, y): (f32, f32)) {
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    s.frame();
}

fn lets_go(s: &mut Screen, (x, y): (f32, f32)) {
    let (button, pointer, mods) = (PointerButton::Primary, Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(600.0);
}

/// Whether any computer of the person heard of an order.
fn told(s: &Screen) -> Option<Vec<String>> {
    s.window.nova.desk.own_novas().find_map(|it| Some(it.1.heads.as_ref()?.hand.clone()))
}

/// Nobody would know where to let go between forty sessions, so all groups fold as soon as one goes.
#[test]
fn a_head_is_taken_to_the_top_and_all_groups_are_open_again() {
    let mut s = house();
    assert_eq!(heads(&mut s), ["default", "Shop", "Taxes", "Website"]);
    let (rows, from) = (s.all(SESSIONS).len(), at(&mut s, "Website"));
    assert_eq!(rows, 12);
    s.carries(from, (from.0, from.1 - 30.0));
    s.run(300.0);
    assert_eq!(s.all(SESSIONS).len(), 0, "they are folded");
    let (held, tops) = (at(&mut s, "Website"), heads(&mut s));
    assert!((held.1 - (from.1 - 30.0)).abs() < 1.5, "{held:?} is under the hand at {from:?}");
    assert_eq!(tops, ["default", "Shop", "Website", "Taxes"], "the others make room before one lets go");
    let top = at(&mut s, "default");
    moves(&mut s, (from.0, top.1 - 4.0));
    s.run(300.0);
    assert_eq!(heads(&mut s), ["Website", "default", "Shop", "Taxes"]);
    assert_eq!(told(&s), None, "not before one lets go");
    lets_go(&mut s, (from.0, top.1 - 4.0));
    assert_eq!(heads(&mut s), ["Website", "default", "Shop", "Taxes"]);
    assert_eq!(s.all(SESSIONS).len(), rows, "open again as they were");
    s.until("the engine has it", |s| told(s).is_some_and(|it| it == ["Website"]));
    // Nothing of it is left over, and a press is a press.
    assert!(s.all(".in-the-hand").is_empty() && !crate::moving::is_held(&s.window.nova));
    s.press("#group-Website");
    s.run(400.0);
    assert!(!s.window.nova.desk.is_unfolded(Some("Website")));
    assert_eq!(s.all(SESSIONS).len(), rows - 3);
}

/// Also Default goes, and behind the last one.
#[test]
fn default_goes_below_the_others() {
    let mut s = house();
    let from = at(&mut s, "default");
    s.carries(from, (from.0, from.1 + 12.0));
    s.run(300.0);
    let last = at(&mut s, "Website");
    moves(&mut s, (from.0, last.1 + 6.0));
    lets_go(&mut s, (from.0, last.1 + 6.0));
    assert_eq!(heads(&mut s), ["Shop", "Taxes", "Website", "default"]);
    assert_eq!(s.all(SESSIONS).len(), 12);
}

/// From the first picture on it does not leave the hand, also in a list that was scrolled and that folds over it.
#[test]
fn the_head_stays_under_the_hand_while_the_list_folds() {
    for many in [24, 400] {
        let of = ["Kitchen", "Shop", "Taxes", "Website"];
        let mut s = open(with(many, |n, it| it.group = Some(of[n as usize % 4].into())), 5);
        let list = s.one(".left .list");
        // Of a long list only what one sees is made.
        while s.all("[id=\"group-Shop\"]").is_empty() {
            let down = s.window.ui.node(list).scroll.y;
            s.window.ui.set_scroll(list, 0.0, down + 500.0);
            s.run(50.0);
            assert!(s.window.ui.node(list).scroll.y > down, "no Shop down to {down}");
        }
        let node = head(&s, "Shop");
        let down = s.window.ui.node(list).scroll.y + s.rect(node)[1] - s.rect(list)[1] - 200.0;
        s.window.ui.set_scroll(list, 0.0, down.max(0.0));
        s.run(200.0);
        let from = at(&mut s, "Shop");
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        moves(&mut s, from);
        s.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks: 1, pointer, mods });
        s.frame();
        for step in 1..24 {
            let y = from.1 + step as f32;
            moves(&mut s, (from.0, y));
            let now = at(&mut s, "Shop").1;
            assert!((now - y).abs() < 6.5, "{many}: {now} and the hand at {y}, step {step}");
        }
        s.run(200.0);
        assert!((at(&mut s, "Shop").1 - from.1 - 23.0).abs() < 1.5);
        assert_eq!(s.all(SESSIONS).len(), 0);
        // And it is not lost when all opens again around it.
        let below = at(&mut s, "Taxes");
        moves(&mut s, (from.0, below.1 + 4.0));
        s.run(200.0);
        let held = at(&mut s, "Shop").1;
        lets_go(&mut s, (from.0, below.1 + 4.0));
        let now = at(&mut s, "Shop").1;
        assert!((now - held).abs() < 40.0, "{many}: let go at {held} it stands at {now}");
    }
}

/// How far each head is from the one over it, as one sees them.
fn steps(s: &mut Screen) -> Vec<f32> {
    let all: Vec<_> = heads(s).iter().map(|it| at(s, it).1).collect();
    all.windows(2).map(|it| it[1] - it[0]).collect()
}

/// Folded they stand close together around the hand. Who goes on beyond all of them has it in the hand all the way, and the
/// others come along: between the hand and them nothing is empty.
#[test]
fn a_head_that_goes_further_than_all_others_takes_them_along() {
    let mut s = house();
    let (from, top) = (at(&mut s, "Website"), at(&mut s, "default"));
    s.carries(from, (from.0, from.1 - 10.0));
    s.run(300.0);
    let close = steps(&mut s)[0];
    assert!(close < 60.0, "{close}");
    let to = (from.0, top.1 + 60.0);
    for y in [from.1 - 200.0, to.1] {
        moves(&mut s, (from.0, y));
        s.run(300.0);
        let held = at(&mut s, "Website").1;
        assert!((held - y).abs() < 1.5, "{held} and the hand at {y}");
        assert_eq!(heads(&mut s), ["Website", "default", "Shop", "Taxes"]);
        let all = steps(&mut s);
        assert!(all.iter().all(|it| (it - close).abs() < 1.5), "{close} and {all:?} with the hand at {y}");
    }
    // Back again it is among them at once, and not only where they stood before.
    moves(&mut s, (from.0, to.1 + close));
    s.run(300.0);
    assert_eq!(heads(&mut s), ["default", "Website", "Shop", "Taxes"]);
    // Not out of the list, where one would not see it.
    moves(&mut s, (from.0, 20.0));
    s.run(300.0);
    let (held, list) = (at(&mut s, "Website").1, s.one(".left .list"));
    assert!(held > s.rect(list)[1], "{held}");
    lets_go(&mut s, (from.0, 20.0));
    assert_eq!(heads(&mut s), ["Website", "default", "Shop", "Taxes"]);
    assert!((at(&mut s, "Website").1 - top.1).abs() < 1.5);
    assert_eq!(s.all(SESSIONS).len(), 12);
}

/// The same the other way, and who changes their mind has all as it was.
#[test]
fn downwards_they_come_along_too_and_escape_puts_all_back() {
    let mut s = house();
    let (was, from) = (heads(&mut s), at(&mut s, "default"));
    let stood: Vec<_> = was.iter().map(|it| at(&mut s, it).1).collect();
    s.carries(from, (from.0, from.1 + 10.0));
    s.run(300.0);
    // Between two that are not in the hand.
    let close = steps(&mut s)[1];
    moves(&mut s, (from.0, from.1 + 500.0));
    s.run(300.0);
    assert_eq!(heads(&mut s), ["Shop", "Taxes", "Website", "default"]);
    let all = steps(&mut s);
    assert!(all.iter().all(|it| (it - close).abs() < 1.5), "{close} and {all:?}");
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    lets_go(&mut s, (from.0, from.1 + 500.0));
    assert_eq!((heads(&mut s), told(&s)), (was.clone(), None));
    for (name, y) in was.iter().zip(stood) {
        assert!((at(&mut s, name).1 - y).abs() < 1.5, "{name}");
    }
}

/// What is pinned stays over all groups, also for a hand that goes there.
#[test]
fn no_head_goes_over_what_is_pinned() {
    let of = [None, Some("Shop"), Some("Taxes"), Some("Website")];
    let pins =
        |n: i64, it: &mut nova_model::Thing| (it.group, it.pinned) = (of[n as usize % 4].map(Into::into), n == 4);
    let mut s = open(with(12, pins), 4);
    let from = at(&mut s, "Website");
    s.carries(from, (from.0, from.1 - 10.0));
    s.run(300.0);
    let pinned = s.all(SESSIONS);
    assert_eq!(pinned.len(), 1);
    let [_, y, _, h] = s.rect(pinned[0]);
    moves(&mut s, (from.0, y + 4.0));
    s.run(300.0);
    let all: Vec<_> = heads(&mut s).iter().map(|it| at(&mut s, it).1).collect();
    assert!(all[0] > y + h, "{all:?} and it ends at {}", y + h);
    let all = steps(&mut s);
    assert!(all.iter().all(|it| *it < 60.0 && *it > 20.0), "{all:?}");
    lets_go(&mut s, (from.0, y + 4.0));
    assert_eq!(heads(&mut s), ["Website", "default", "Shop", "Taxes"]);
}

/// Escape, the right button, a window that loses the keyboard, and its own place.
#[test]
fn a_head_that_is_not_put_elsewhere_leaves_all_as_it_was() {
    for how in ["Escape", "right", "away", "itself"] {
        let mut s = house();
        let (was, from) = (heads(&mut s), at(&mut s, "Website"));
        s.carries(from, (from.0, from.1 - 80.0));
        s.run(200.0);
        let mut to = (from.0, from.1 - 80.0);
        match how {
            "Escape" => s.key(Key::Escape, Modifiers::default()),
            "away" => crate::moving::breaks(&mut s.window.ui),
            "right" => {
                let (button, pointer, mods) = (PointerButton::Secondary, Pointer::default(), Modifiers::default());
                s.does(InputEvent::PointerDown { x: to.0, y: to.1, button, clicks: 1, pointer, mods });
                s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
            }
            _ => {
                to = from;
                moves(&mut s, to);
            }
        }
        s.run(300.0);
        lets_go(&mut s, to);
        assert_eq!((heads(&mut s), s.all(SESSIONS).len(), told(&s)), (was, 12, None), "{how}");
        assert!((at(&mut s, "Website").1 - from.1).abs() < 1.5, "{how}");
        assert!(s.all(".in-the-hand").is_empty() && s.all(".pop:not(.closing)").is_empty(), "{how}");
    }
}

/// As with a tab: less than five points are a press.
#[test]
fn a_press_that_moves_a_little_opens_and_folds_as_before() {
    let mut s = house();
    let from = at(&mut s, "Taxes");
    for open in [false, true] {
        s.pulls(from, (from.0 + 2.0, from.1 + 3.0));
        s.run(600.0);
        assert_eq!(s.window.nova.desk.is_unfolded(Some("Taxes")), open);
        assert_eq!(told(&s), None);
    }
}

/// A finger that goes on at once scrolls. One that rested takes hold.
#[test]
fn a_finger_rests_first() {
    for (rests, goes) in [(0.0, false), (400.0, true)] {
        let mut s = house();
        let (from, was) = (at(&mut s, "Website"), heads(&mut s));
        let pointer = Pointer { kind: PointerType::Touch, id: 7, pressure: 0.5, ..Pointer::default() };
        let (button, mods) = (PointerButton::Primary, Modifiers::default());
        s.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks: 1, pointer, mods });
        s.run(rests);
        for step in 1..=12 {
            s.does(InputEvent::PointerMove { x: from.0, y: from.1 - step as f32 * 4.0, pointer, mods });
            s.frame();
        }
        assert_eq!(s.all(SESSIONS).is_empty(), goes, "rested for {rests}");
        s.run(200.0);
        s.does(InputEvent::PointerUp { x: from.0, y: from.1 - 48.0, button, pointer, mods });
        s.run(600.0);
        assert_eq!(heads(&mut s) != was, goes);
    }
}

/// Nothing opens under the hand, and the menu of a head does not come from a pull.
#[test]
fn a_pull_opens_no_menu_and_folds_nothing_for_good() {
    let mut s = house();
    let open = |s: &Screen| ["Shop", "Taxes", "Website"].map(|it| s.window.nova.desk.is_unfolded(Some(it)));
    s.press("#group-Shop");
    s.run(600.0);
    let was = open(&s);
    let from = at(&mut s, "Taxes");
    s.pulls(from, (from.0, from.1 - 60.0));
    s.run(900.0);
    assert_eq!((open(&s), was), (was, [false, true, true]));
    assert!(s.all(".pop:not(.closing)").is_empty());
}

/// As in the list of the foot and with the panels of Memory. The keys stay on it.
#[test]
fn with_alt_and_an_arrow_a_head_goes_up_and_down() {
    let mut s = house();
    let node = head(&s, "Shop");
    s.window.ui.focus(node);
    s.key(Key::Up, ALT);
    s.run(400.0);
    assert_eq!(heads(&mut s), ["Shop", "default", "Taxes", "Website"]);
    s.key(Key::Up, ALT);
    s.run(400.0);
    assert_eq!(heads(&mut s)[0], "Shop", "there is nothing over it");
    for _ in 0..2 {
        s.key(Key::Down, ALT);
        s.run(400.0);
    }
    assert_eq!(heads(&mut s), ["default", "Taxes", "Shop", "Website"]);
    let here = s.window.ui.focused().unwrap();
    assert_eq!(id(&s, here), "group-Shop");
    let it = head(&s, "default");
    s.window.ui.focus(it);
    s.key(Key::Down, ALT);
    s.run(400.0);
    assert_eq!(heads(&mut s), ["Taxes", "default", "Shop", "Website"]);
    assert_eq!(s.all(SESSIONS).len(), 12, "nothing folds for that");
    // On a session the same keys are for nobody.
    let row = s.all(".left .session .what")[0];
    s.window.ui.focus(row);
    s.key(Key::Up, ALT);
    s.run(400.0);
    assert_eq!(heads(&mut s), ["Taxes", "default", "Shop", "Website"]);
}

/// By key it glides, as the cards over the foot do. With less motion it is there.
#[test]
fn by_key_both_glide_and_with_less_motion_they_are_there() {
    for less in [false, true] {
        let mut s = house();
        s.window.ui.set_reduced_motion(less);
        s.run(100.0);
        let node = head(&s, "Website");
        s.window.ui.focus(node);
        s.run(100.0);
        let was = at(&mut s, "Website").1;
        s.key(Key::Up, ALT);
        let way: Vec<_> = (0..6).map(|_| (s.frame(), at(&mut s, "Website").1).1).collect();
        s.run(400.0);
        let end = at(&mut s, "Website").1;
        assert!(was - end > 100.0, "{was} {end}");
        let between = way.iter().filter(|it| **it < was - 1.0 && **it > end + 1.0).count();
        assert_eq!(between >= 2, !less, "from {was} to {end}: {way:?}");
    }
}

fn menu(s: &mut Screen, name: &str) -> Vec<String> {
    let node = head(s, name);
    s.press_with(node, PointerButton::Secondary);
    s.run(300.0);
    let all = s.each(".pop:not(.closing) .mi");
    // Its keys stand behind it, and each system writes them in its own way.
    let says = |it: String| ["Move up", "Move down"].into_iter().find(|says| it.starts_with(says)).map(str::to_owned);
    all.into_iter().filter_map(says).collect()
}

fn chooses(s: &mut Screen, says: &str) {
    let all = s.all(".pop:not(.closing) .mi");
    let line = all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says)).unwrap();
    s.press_with(line, PointerButton::Primary);
    s.run(600.0);
}

#[test]
fn the_menu_of_a_head_moves_it_and_leaves_out_what_cannot_be() {
    let mut s = house();
    assert_eq!(menu(&mut s, "default"), ["Move down"]);
    chooses(&mut s, "Move down");
    assert_eq!(heads(&mut s), ["Shop", "default", "Taxes", "Website"]);
    assert_eq!(menu(&mut s, "Taxes"), ["Move up", "Move down"]);
    chooses(&mut s, "Move up");
    assert_eq!(heads(&mut s), ["Shop", "Taxes", "default", "Website"]);
    assert_eq!(menu(&mut s, "Website"), ["Move up"]);
}

/// With nothing but Default there is no order.
#[test]
fn a_head_that_is_alone_goes_nowhere() {
    let mut s = with(3, |_, _| {});
    s.run(400.0);
    assert_eq!(menu(&mut s, "default"), [""; 0]);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let from = at(&mut s, "default");
    s.carries(from, (from.0, from.1 + 60.0));
    assert_eq!(s.all(SESSIONS).len(), 3);
    assert!((at(&mut s, "default").1 - from.1).abs() < 0.5);
}

/// The other window of the person, and the same one after a restart.
#[test]
fn another_window_and_the_next_start_have_the_same_order() {
    let (mut s, all) = sessions(&["Till", "Receipt", "Berth"]);
    for (id, name) in all[..2].iter().zip(["Shop", "Taxes"]) {
        let rev = |s: &Screen| s.window.nova.desk.thing(*id).unwrap().rev;
        let was = rev(&s);
        s.window.nova.act(|d| d.put_in_group(*id, Some(name)));
        s.until("the engine has it", |s| rev(s) > was);
    }
    s.until("three heads", |s| s.all(HEADS).len() == 3);
    let mut two = s.second();
    two.until("three there", |s| s.all(HEADS).len() == 3);
    two.run(400.0);
    s.run(600.0);
    let (from, to) = (at(&mut s, "Taxes"), at(&mut s, "default"));
    let rev = |s: &Screen| s.window.nova.desk.own_novas().next().unwrap().1.rev;
    let was = rev(&s);
    s.pulls(from, (from.0, to.1 - 40.0));
    s.run(600.0);
    let order = heads(&mut s);
    assert_eq!(order[0], "Taxes");
    s.until("the engine has it", |s| rev(s) > was);
    two.until("the other one has it", |s| told(s).is_some());
    two.run(600.0);
    assert_eq!(heads(&mut two), order);
    drop(two);
    let mut s = s.again();
    s.until("three again", |s| s.all(HEADS).len() == 3);
    assert_eq!(heads(&mut s), order);
}

/// Only signs, and the list that lies over the page in a small window.
#[test]
fn a_head_is_taken_in_the_slim_list_and_in_the_one_over_the_page() {
    for small in [false, true] {
        let mut s = house();
        if small {
            s.window.ui.set_viewport(480.0, 800.0, 1.0);
            s.run(600.0);
            s.press("#fold");
        } else {
            s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
        }
        s.run(600.0);
        assert!(if small { s.all(".left.over").len() == 1 } else { s.window.nova.slim() });
        // An open group has no tile of its own where there are only signs.
        for name in ["Shop", "Taxes", "Website"] {
            s.window.nova.act(|d| d.fold_group(name));
        }
        s.run(600.0);
        let (from, to) = (at(&mut s, "Website"), at(&mut s, "Shop"));
        s.pulls(from, (from.0, to.1 - 4.0));
        s.run(600.0);
        assert_eq!(heads(&mut s), ["default", "Website", "Shop", "Taxes"], "small {small}");
        if small {
            assert_eq!(s.all(".left.over").len(), 1, "the list stays there");
        }
    }
}

/// So many that what is drawn is only what one sees. A head goes as it does with ten, and the list is not made for it again.
#[test]
fn with_two_thousand_sessions_a_head_goes_as_with_ten() {
    let mut s = open(with(2_000, |n, it| it.group = Some(format!("Group{}", n % 9))), 10);
    assert_eq!(s.all(".left-lines").len(), 1);
    let list = s.one(".left .list");
    let from = {
        s.window.ui.set_scroll(list, 0.0, 0.0);
        s.run(200.0);
        at(&mut s, "Group0")
    };
    s.carries(from, (from.0, from.1 + 30.0));
    s.run(300.0);
    assert_eq!((s.all(HEADS).len(), s.all(SESSIONS).len()), (10, 0));
    let (drawn, built) = (super::DRAWS.get(), super::BUILT.get());
    for step in 0..60 {
        moves(&mut s, (from.0, from.1 + 30.0 + step as f32 * 4.0));
    }
    assert_eq!((super::DRAWS.get(), super::BUILT.get()), (drawn, built), "the hand alone draws no line anew");
    lets_go(&mut s, (from.0, from.1 + 266.0));
    assert!(super::BUILT.get() - built < 200, "{} rows for one order", super::BUILT.get() - built);
    let all: Vec<_> = s.window.nova.desk.left().to_vec();
    let order = all.into_iter().filter_map(|it| match it {
        nova_desk::Left::Group(at) => s.window.nova.desk.group(at).map(|it| it.name.clone()),
        nova_desk::Left::Default { .. } => Some("default".into()),
        _ => None,
    });
    let order: Vec<_> = order.collect();
    let now = order.iter().position(|it| it == "Group0").unwrap();
    assert!(now > 3 && order.len() == 10, "{order:?}");
}

/// More heads than there is room for: at the edge the list goes on under the hand, and no further than to the last one.
#[test]
fn at_the_edge_the_list_goes_on_under_a_head() {
    let mut s = with(40, |n, it| it.group = Some(format!("Group{:02}", n)));
    s.until("all", |s| s.window.nova.desk.left().len() == 41);
    s.window.ui.set_viewport(1440.0, 600.0, 1.0);
    s.run(600.0);
    let (from, list) = (at(&mut s, "Group00"), s.one(".left .list"));
    let [_, y, _, h] = s.rect(list);
    s.carries(from, (from.0, y + h - 8.0));
    s.run(4_000.0);
    let down = s.window.ui.node(list).scroll.y;
    assert!(down > 300.0, "{down}");
    lets_go(&mut s, (from.0, y + h - 8.0));
    let all = s.window.nova.desk.left().len();
    let last = s.window.nova.desk.left()[all - 1];
    let nova_desk::Left::Group(it) = last else { panic!("{last:?}") };
    assert_eq!(s.window.nova.desk.group(it).unwrap().name, "Group00");
}

/// A group that somebody else removes while it is in the hand, and one that comes: nothing breaks.
#[test]
fn what_goes_while_it_is_in_the_hand_is_put_nowhere() {
    let mut s = house();
    s.window.nova.act(|d| _ = d.make_group("Kitchen"));
    s.run(600.0);
    let from = at(&mut s, "Kitchen");
    s.carries(from, (from.0, from.1 + 30.0));
    s.window.nova.act(|d| d.drop_group("Kitchen"));
    s.run(200.0);
    lets_go(&mut s, (from.0, from.1 + 30.0));
    assert_eq!(heads(&mut s), ["default", "Shop", "Taxes", "Website"]);
    assert_eq!((s.all(SESSIONS).len(), told(&s)), (12, None));
}

const NEW: &str = "#new-group";

/// It stands there only for a hand, and nothing moves for it.
#[test]
fn a_session_let_go_on_new_group_is_the_first_in_it_and_its_name_is_written() {
    let (mut s, all) = sessions(&["Till", "Receipt", "Berth"]);
    s.window.nova.act(|d| _ = d.make_group("Shop"));
    s.run(600.0);
    assert!(s.all(NEW).is_empty());
    let row = row_of(&s, all[0]);
    let stood: Vec<_> = s.all(".left .line").into_iter().map(|it| s.rect(it)).collect();
    let from = s.middle(row);
    s.carries(from, (from.0 + 40.0, from.1 + 2.0));
    s.run(200.0);
    assert_eq!(s.says(NEW), "New group");
    let now: Vec<_> = s.all(".left .line").into_iter().map(|it| s.rect(it)).collect();
    assert_eq!(now, stood, "nothing moves for it");
    let place = s.one(NEW);
    let to = s.middle(place);
    moves(&mut s, to);
    moves(&mut s, to);
    assert_eq!(s.says(".gives-to"), "Move to new group");
    // Nor does the list go on under a hand that rests there.
    let stood = s.rect(place);
    s.run(900.0);
    assert_eq!((s.rect(place), s.says(".gives-to")), (stood, "Move to new group".into()));
    lets_go(&mut s, to);
    let of = |s: &Screen, id: ThingId| s.window.nova.desk.thing(id).unwrap().group.clone();
    assert_eq!(of(&s, all[0]).as_deref(), Some("New group"));
    assert!(s.all(NEW).is_empty(), "the hand is empty");
    assert_eq!(s.all("#naming").len(), 1);
    assert!(s.window.ui.focused() == Some(s.one("#naming")), "one writes at once");
    s.window.nova.act(|d| d.rename_group("New group", "Taxes"));
    s.run(300.0);
    assert_eq!(of(&s, all[0]).as_deref(), Some("Taxes"));
}

/// Escape leaves no group. What cannot be in one has no such line: a page, and the head of a group.
#[test]
fn new_group_is_there_only_for_a_session() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| _ = d.make_group("Shop"));
    s.run(600.0);
    let row = row_of(&s, all[0]);
    let from = s.middle(row);
    s.carries(from, (from.0 + 40.0, from.1));
    s.run(100.0);
    let to = s.middle(s.one(NEW));
    moves(&mut s, to);
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    assert!(s.all(NEW).is_empty());
    assert_eq!(s.window.nova.desk.own_groups(), ["Shop"]);
    // Its tab is the session too.
    let tabs = s.window.nova.desk.tabs();
    let tab = tabs.iter().find(|it| it.main.thing() == Some(all[0])).unwrap().id;
    drop(tabs);
    let tab = s.one(&format!("#tab-{tab}"));
    let from = s.middle(tab);
    let list = s.one(".left .list");
    let to = s.middle(list);
    s.carries(from, to);
    s.run(100.0);
    assert_eq!(s.all(NEW).len(), 1);
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    let terminal = crate::terminal::tests::shell(&mut s);
    s.run(300.0);
    let tabs = s.window.nova.desk.tabs();
    let tab = tabs.iter().find(|it| it.main.thing() == Some(terminal)).unwrap().id;
    drop(tabs);
    let tab = s.one(&format!("#tab-{tab}"));
    let from = s.middle(tab);
    s.carries(from, to);
    s.run(100.0);
    assert!(s.all(NEW).is_empty());
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    let from = at(&mut s, "Shop");
    s.carries(from, (from.0, from.1 - 30.0));
    s.run(100.0);
    assert!(s.all(NEW).is_empty());
}

/// In a list that goes on below the window it is in sight all the same.
#[test]
fn new_group_is_in_sight_in_a_long_list_and_over_the_page() {
    let (mut s, all) = sessions(&["Till"]);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(600.0);
    s.press("#fold");
    s.run(400.0);
    let row = row_of(&s, all[0]);
    let from = s.middle(row);
    s.carries(from, (from.0 + 30.0, from.1 + 4.0));
    s.run(200.0);
    let to = s.middle(s.one(NEW));
    moves(&mut s, to);
    moves(&mut s, to);
    lets_go(&mut s, to);
    assert_eq!(s.window.nova.desk.thing(all[0]).unwrap().group.as_deref(), Some("New group"));
    assert_eq!(s.all(".left.over #naming").len(), 1);
}

/// One pane alone, and the pointer at the edge brought the list over it.
fn at_the_edge() -> Screen {
    let (mut s, _) = sessions(&["Till"]);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    for name in ["Shop", "Taxes"] {
        s.window.nova.act(|d| _ = d.make_group(name));
    }
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.run(400.0);
    for y in [400.0, 401.0] {
        moves(&mut s, (2.0, y));
        s.run(500.0);
    }
    assert!(s.window.nova.large() && wide(&mut s) > 200.0, "the list came");
    s
}

fn wide(s: &mut Screen) -> f32 {
    let list = s.one(".left");
    s.rect(list)[2]
}

/// It does not go with a head in the hand. Once that is empty it goes as it does for any pointer that left it.
#[test]
fn the_list_at_the_edge_goes_when_a_head_is_let_go_outside_of_it() {
    for how in ["let go", "Escape", "away"] {
        let mut s = at_the_edge();
        let from = at(&mut s, "Taxes");
        let to = (900.0, from.1 - 20.0);
        s.carries(from, to);
        s.run(600.0);
        assert!(crate::moving::is_held(&s.window.nova) && wide(&mut s) > 200.0, "{how}: it stays for the hand");
        match how {
            "Escape" => s.key(Key::Escape, Modifiers::default()),
            "away" => crate::moving::breaks(&mut s.window.ui),
            _ => lets_go(&mut s, to),
        }
        s.run(600.0);
        assert!(s.window.nova.large() && !crate::moving::is_held(&s.window.nova), "{how}");
        assert_eq!(wide(&mut s), 0.0, "{how}: nobody is there any more");
    }
}

/// Also when the hand was outside on its way.
#[test]
fn the_list_at_the_edge_stays_when_a_head_is_let_go_in_it() {
    let mut s = at_the_edge();
    let from = at(&mut s, "Taxes");
    s.carries(from, (900.0, from.1));
    s.run(300.0);
    let to = (from.0, from.1 - 20.0);
    moves(&mut s, to);
    lets_go(&mut s, to);
    s.run(600.0);
    assert!(wide(&mut s) > 200.0, "the pointer is over it");
    moves(&mut s, (900.0, 400.0));
    s.run(600.0);
    assert_eq!(wide(&mut s), 0.0);
}

fn group(s: &Screen, id: ThingId) -> Option<String> {
    s.window.nova.desk.thing(id).unwrap().group.clone()
}

/// Its group is closed, so it has no line that one sees. It is a session all the same.
#[test]
fn the_tab_of_a_session_in_a_closed_group_begins_a_new_one() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| {
        let name = d.make_group("Shop");
        d.put_in_group(all[0], Some(&name));
    });
    s.run(600.0);
    if s.window.nova.desk.is_unfolded(Some("Shop")) {
        s.window.nova.act(|d| d.fold_group("Shop"));
    }
    s.run(600.0);
    assert!(s.all(&format!("[id=\"in-{}\"]", all[0])).is_empty(), "nobody sees its line");
    let tabs = s.window.nova.desk.tabs();
    let tab = tabs.iter().find(|it| it.main.thing() == Some(all[0])).unwrap().id;
    drop(tabs);
    let (tab, list) = (s.one(&format!("#tab-{tab}")), s.one(".left .list"));
    let (from, to) = (s.middle(tab), s.middle(list));
    s.carries(from, to);
    s.run(100.0);
    assert!(!s.window.nova.desk.is_unfolded(Some("Shop")), "it is still closed");
    assert_eq!(s.all(NEW).len(), 1);
    let to = s.middle(s.one(NEW));
    moves(&mut s, to);
    moves(&mut s, to);
    lets_go(&mut s, to);
    assert_eq!(group(&s, all[0]).as_deref(), Some("New group"));
}

/// What is pinned stands in no group. Who puts it into a new one wants it there.
#[test]
fn a_pinned_session_goes_into_the_new_group_and_is_pinned_no_more() {
    let (mut s, all) = sessions(&["Till", "Receipt"]);
    s.window.nova.act(|d| d.pin(all[0], true));
    s.run(600.0);
    let row = row_of(&s, all[0]);
    let from = s.middle(row);
    s.carries(from, (from.0 + 40.0, from.1 + 2.0));
    s.run(200.0);
    let to = s.middle(s.one(NEW));
    moves(&mut s, to);
    moves(&mut s, to);
    lets_go(&mut s, to);
    assert_eq!(group(&s, all[0]).as_deref(), Some("New group"));
    assert!(!s.window.nova.desk.thing(all[0]).unwrap().pinned);
    assert_eq!(s.all(&format!(".left [id=\"in-{}\"]", all[0])).len(), 1, "it stands in it");
}

/// Somebody deletes it in another window, or in the same moment in which it is let go.
#[test]
fn a_session_that_is_gone_begins_no_group() {
    for at_once in [false, true] {
        let (mut s, all) = sessions(&["Till", "Receipt"]);
        let mut two = s.second();
        two.until("it is there too", |s| s.window.nova.desk.thing(all[0]).is_some());
        s.run(600.0);
        let row = row_of(&s, all[0]);
        let from = s.middle(row);
        s.carries(from, (from.0 + 40.0, from.1 + 2.0));
        s.run(200.0);
        let to = s.middle(s.one(NEW));
        moves(&mut s, to);
        moves(&mut s, to);
        assert_eq!(s.says(".gives-to"), "Move to new group");
        if at_once {
            s.window.nova.act(|d| d.delete(all[0]));
        } else {
            two.window.nova.act(|d| d.delete(all[0]));
            two.goes_out();
            s.until("it is gone", |s| s.window.nova.desk.thing(all[0]).is_none());
            s.run(200.0);
            assert!(s.all(NEW).is_empty(), "there is nothing to begin it with");
            assert_eq!(s.says(".gives-to"), "", "and nobody says so");
        }
        lets_go(&mut s, to);
        assert_eq!(s.window.nova.desk.own_groups(), [""; 0], "at once {at_once}");
        assert!(s.all("#naming").is_empty(), "at once {at_once}");
    }
}

const SAID: [&str; 12] = [
    "Plan for the week",
    "Receipt one cent off",
    "Letter to the tax office",
    "New photos for the start",
    "Notes of Monday",
    "Till on one page",
    "Receipts of last year",
    "Opening hours",
    "Ideas for the summer",
    "Labels for the shelf",
    "What can be deducted",
    "A page about bread",
];

fn to_look_at(many: i64) -> Screen {
    let of = [None, Some("Shop"), Some("Taxes"), Some("Website")];
    open(with(many, |n, it| (it.group, it.name) = (of[n as usize % 4].map(Into::into), SAID[n as usize].into())), 4)
}

/// `NOVA_PICTURES=<folder>`: before, with a head in the hand, after, and with a session in the hand.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_heads_by_hand() {
    for look in ["dusk", "night", "black"] {
        for how in ["1440", "480", "slim"] {
            // All heads are in sight.
            let mut s = to_look_at(if how == "480" { 8 } else { 12 });
            s.window.nova.act(|d| _ = d.set("frame", look));
            let size = if how == "480" { (480.0, 800.0) } else { (1440.0, 900.0) };
            s.window.ui.set_viewport(size.0, size.1, 2.0);
            s.run(600.0);
            match how {
                "480" => s.press("#fold"),
                "slim" => s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() }),
                _ => {}
            }
            s.run(600.0);
            if how == "slim" {
                for name in ["Shop", "Taxes", "Website"] {
                    s.window.nova.act(|d| d.fold_group(name));
                }
                s.window.nova.act(|d| d.fold_default());
                s.run(600.0);
            }
            let name = |step: &str| format!("heads-{look}-{how}-{step}");
            s.still(&name("1-before"));
            let (from, top) = (at(&mut s, "Website"), at(&mut s, "default"));
            s.carries(from, (from.0, top.1 + 50.0));
            s.run(300.0);
            s.still(&name("2-in-the-hand"));
            moves(&mut s, (from.0, top.1 - 4.0));
            lets_go(&mut s, (from.0, top.1 - 4.0));
            s.still(&name("3-after"));
            if how == "slim" {
                s.window.nova.act(|d| d.fold_group("Website"));
                s.run(600.0);
            }
            let row = s.all(SESSIONS)[0];
            let from = s.middle(row);
            s.carries(from, (from.0 + 12.0, from.1 + 30.0));
            let to = s.middle(s.one(NEW));
            s.still(&name("4-a-session-in-the-hand"));
            moves(&mut s, to);
            moves(&mut s, to);
            s.still(&name("5-over-new-group"));
            s.key(Key::Escape, Modifiers::default());
        }
    }
}

/// `NOVA_PICTURES=<folder>`, 60 pictures a second: a head from the bottom to the top, and a session into a new group.
#[test]
#[ignore = "pictures to look at"]
fn film_of_heads_by_hand() {
    let Some(mut film) = Film::new("heads-film-", (1120.0, 800.0), 2) else { return };
    let mut s = to_look_at(8);
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    film.begins(&mut s, "1  A group from the bottom to the top");
    film.runs(&mut s, 60);
    let it = head(&s, "Website");
    film.takes(&mut s, it);
    let from = film.hand;
    film.moves(&mut s, (from.0, from.1 - 40.0), 50);
    film.runs(&mut s, 30);
    let top = at(&mut s, "default");
    film.moves(&mut s, (from.0, top.1 - 4.0), 130);
    film.runs(&mut s, 50);
    film.lets_go(&mut s, 150);
    assert_eq!(heads(&mut s)[0], "Website");

    let (mut s, all) = sessions(&["Receipt one cent off", "Letter to the tax office", "Opening hours"]);
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.window.nova.act(|d| d.put_in_group(all[0], Some("Shop")));
    s.run(600.0);
    film.begins(&mut s, "2  A session into a new group");
    film.runs(&mut s, 60);
    let row = row_of(&s, all[1]);
    film.takes(&mut s, row);
    let from = film.hand;
    film.moves(&mut s, (from.0 + 10.0, from.1 + 30.0), 50);
    film.runs(&mut s, 30);
    let to = s.middle(s.one(NEW));
    film.moves(&mut s, to, 100);
    film.runs(&mut s, 50);
    film.lets_go(&mut s, 80);
    for c in "Taxes".chars() {
        s.types(&c.to_string());
        film.runs(&mut s, 14);
    }
    film.runs(&mut s, 20);
    s.key(Key::Enter, Modifiers::default());
    film.runs(&mut s, 120);
    assert_eq!(s.window.nova.desk.thing(all[1]).unwrap().group.as_deref(), Some("Taxes"));
}

/// `NOVA_PICTURES=<folder>`: what an order costs, and the list when nobody puts anything elsewhere, in milliseconds.
#[test]
#[ignore = "numbers to look at"]
fn what_an_order_costs() {
    let mut says = String::new();
    let middle = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    for many in [10, 2_000] {
        let mut s = open(with(many, |n, it| it.group = Some(format!("Group{}", n % 9))), 10);
        let thing = s.window.nova.desk.left().iter().find_map(|it| match it {
            nova_desk::Left::In(id) => Some(*id),
            _ => None,
        });
        let thing = thing.unwrap();
        s.moment();
        let of = |s: &mut Screen, says: &mut String, what: &str, does: &mut dyn FnMut(&mut Screen, usize)| {
            let mut all = vec![];
            // An even number: what was put first is the last one again.
            for n in 0..42 {
                let it = s.moment_of(|s| {
                    does(s, n);
                    s.pictures.invalidate();
                });
                all.push(it.works);
                s.run(400.0);
            }
            *says += &format!("{many} sessions, {what}: {:.2}\n", middle(all));
        };
        of(&mut s, &mut says, "a new name, nobody drags", &mut |s, n| {
            s.window.nova.act(|d| d.rename(thing, &format!("Name {n}")));
        });
        of(&mut s, &mut says, "one order by key", &mut |s, n| {
            let before = Some("Group0").filter(|_| n % 2 == 0);
            super::puts(&mut s.window.nova, "Group4", before, true);
        });
        let list = s.one(".left .list");
        s.window.ui.set_scroll(list, 0.0, 0.0);
        s.run(200.0);
        let from = at(&mut s, "Group0");
        let first = s.moment_of(|s| s.carries(from, (from.0, from.1 + 30.0)));
        says += &format!("{many} sessions, taken, folded and nine pictures: {:.2}\n", first.works);
        s.run(300.0);
        of(&mut s, &mut says, "one move of the hand", &mut |s, n| {
            let (x, y) = (from.0, from.1 + 30.0 + (n % 20) as f32 * 9.0);
            s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
        });
    }
    crate::tests::notes("what-an-order-costs", &says);
}

/// A collapsed browser bundle can carry sessions beside its pages. All eligible sessions go together.
#[test]
fn a_collapsed_bundle_begins_a_new_group_with_all_its_sessions() {
    use nova_desk::{Bundle, Hold, Onto, Side, Strip};
    use nova_model::{Kind, Profile};

    let (mut s, all) = sessions(&["Till", "Receipt", "Outside"]);
    let bundle = Bundle { name: "Receipts".into(), colour: 2 };
    let mut tabs = vec![];
    for n in 0..2 {
        let page = s.window.nova.act(|d| d.new_tab(Strip::Browser));
        s.window.nova.act(|d| {
            d.start(
                page,
                Kind::Page { url: format!("https://receipt{n}.example/"), profile: Profile::Mine },
                "Receipt page",
            );
        });
        s.until("the page tab", |s| s.window.nova.desk.tabs().iter().any(|t| t.main.thing() == Some(page)));
        let tab = s.window.nova.desk.tabs().iter().find(|t| t.main.thing() == Some(page)).unwrap().id;
        s.window.nova.act(|d| d.bundle(tab, Some(&bundle)));
        tabs.push(tab);
    }
    assert!(!super::can_begin(&s.window.nova, Some(Hold::Bundle(tabs[0]))), "pages alone cannot begin one");
    for (tab, session) in tabs.iter().zip(&all) {
        s.window.nova.act(|d| {
            d.go_tab(*tab);
            let pane = d.tab().unwrap().at;
            d.put_down(Hold::Thing(*session), Onto::Pane(pane, Side::Right));
        });
    }
    s.window.nova.act(|d| {
        d.pin(all[0], true);
        d.fold_bundle(&bundle);
    });
    s.run(600.0);
    assert!(super::can_begin(&s.window.nova, Some(Hold::Bundle(tabs[0]))), "sessions beside the pages are groupable");
    let head = s.one(".bundle.folded");
    let from = s.middle(head);
    let to = s.middle(s.one(".left .list"));
    s.carries(from, to);
    s.run(200.0);
    let to = s.middle(s.one(NEW));
    moves(&mut s, to);
    moves(&mut s, to);
    assert_eq!(s.says(".gives-to"), "Move to new group");
    lets_go(&mut s, to);
    for id in &all[..2] {
        let it = s.window.nova.desk.thing(*id).unwrap();
        assert_eq!(it.group.as_deref(), Some("New group"));
        assert!(!it.pinned);
    }
    assert_eq!(s.window.nova.desk.thing(all[2]).unwrap().group, None);
    assert_eq!(s.all("#naming").len(), 1);
    assert!(s.all(NEW).is_empty());
}
