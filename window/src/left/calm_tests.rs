//! The signs of the list: who helps, one line for each, and a computer that is away.

use nova_desk::{Lines, words};
use stencil_ui::NodeId;
use stencil_ui::css::Property;

use super::tests::ends;
use crate::calm_tests::{list_of_a_day, row};
use crate::tests::Screen;

const LONG: &str = "Opening hours for the spring and the summer holidays";
const ALL: [Lines; 3] = [Lines::One, Lines::Two, Lines::Three];

fn day() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1200.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    list_of_a_day(&mut s);
    s
}

fn within(s: &Screen, row: NodeId, what: &str) -> Vec<NodeId> {
    s.window.ui.query_all_in(row, what).unwrap()
}

fn heard(s: &Screen, row: NodeId) -> String {
    let label = s.window.ui.attr(s.part(row, ".what"), "aria-label");
    label.and_then(|it| it.text()).unwrap_or_default().into_owned()
}

/// Whether one sees all of it: nothing around it is let through, and no line that fades has begun to where it stands.
fn whole(s: &mut Screen, node: NodeId) -> bool {
    let around: Vec<_> = s.window.ui.inclusive_ancestors(node).collect();
    let [x, _, w, h] = s.rect(node);
    let seen = |it: &NodeId| s.window.ui.node(*it).style().computed.number(Property::Opacity).unwrap_or(1.0) == 1.0;
    let all = around.iter().all(seen);
    let lines: Vec<_> = around.into_iter().filter(|it| s.window.ui.matches(*it, ".first, .works-in")).collect();
    all && w > 0.0
        && h > 0.0
        && lines.into_iter().all(|it| {
            let [from, _, wide, _] = s.rect(it);
            let end = ends(s, it);
            x + w <= if end < from + wide { end - 14.0 } else { end + 4.0 }
        })
}

/// "I like the icons for helpers": their signs lie one over the edge of the other instead of "4 helpers", four at most, and how
/// many more there are. What one hears still says it in words.
#[test]
fn who_helps_has_signs_in_every_kind_of_list() {
    let mut s = day();
    for lines in ALL {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for (name, count, more) in [("Order form on the phone", 4, ""), ("Search finds nothing", 7, "+3")] {
            let row = row(&s, name);
            let signs = within(&s, row, ".crew-signs .who");
            assert_eq!(signs.len(), 4, "{name} with {lines:?}: {}", s.window.ui.text_content(row));
            let at: Vec<_> = signs.into_iter().map(|it| s.rect(it)).collect();
            assert!(at.windows(2).all(|it| it[1][0] > it[0][0] && it[1][0] < it[0][0] + it[0][2]), "{at:?}");
            let says = within(&s, row, ".crew-signs").into_iter().map(|it| s.window.ui.text_content(it));
            assert_eq!(says.collect::<String>().trim(), more);
            assert!(!s.window.ui.text_content(row).contains("helpers"), "{lines:?} says it twice");
            assert!(heard(&s, row).contains(&format!("{count} helpers")), "{}", heard(&s, row));
        }
        // Nobody helps this one.
        let alone = row(&s, "Letter to all customers");
        assert!(within(&s, alone, ".crew-signs").is_empty());
    }
}

/// One of them needs the person: with two lines the words for that stay, and where there is no room for words its own sign is
/// the first of them.
#[test]
fn a_helper_that_needs_me_is_told_from_the_others_in_every_kind_of_list() {
    let mut s = day();
    for lines in ALL {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        let row = row(&s, "Till for the market");
        assert!(heard(&s, row).contains("1 needs you"), "{}", heard(&s, row));
        if lines == Lines::Two {
            let says = within(&s, row, ".how-many").into_iter().map(|it| s.window.ui.text_content(it));
            assert_eq!(says.collect::<Vec<_>>(), ["1 needs you"]);
        } else {
            let signs = within(&s, row, ".crew-signs .helper-is, .crew-signs .who");
            assert_eq!(signs.len(), 3, "{lines:?}");
            assert!(s.window.ui.matches(signs[0], ".needs"), "{lines:?}: who needs the person is the first");
        }
    }
}

/// "Single line, it's hard to fit everything": its name, who helps, and a computer only while that is away. A second line comes
/// for what it asks or why it failed, and for nothing else.
#[test]
fn one_line_has_the_name_and_a_second_line_only_for_what_it_asks_or_why_it_failed() {
    let mut s = day();
    s.window.nova.act(|d| d.show_lines(Lines::One));
    s.run(400.0);
    for (name, second) in [
        ("Receipt one cent off", "May I change the till too?"),
        ("Send the invoices", "No room left on the disk"),
        ("Prices for the summer", ""),
        ("Letter to all customers", ""),
        ("Labels for the honey jars", ""),
        ("Tax for the last quarter", ""),
    ] {
        let row = row(&s, name);
        let says = within(&s, row, ".works-in").into_iter().map(|it| s.window.ui.text_content(it)).collect::<String>();
        assert_eq!(says, second, "{name}");
        assert_eq!(s.rect(row)[3], if second.is_empty() { 36.0 } else { 54.0 }, "{name}");
        // No time, and no computer that is there.
        assert_eq!(s.window.ui.text_content(row), format!("{name}{second}"));
        assert!(within(&s, row, ".end, .far, .clock").is_empty(), "{name}");
    }
    // What the line leaves out is on its card.
    let row = row(&s, "Tax for the last quarter");
    s.over(row);
    s.run(700.0);
    let facts = s.each(".about-says");
    assert!(["Accounts", "Mac mini", "3 h"].iter().all(|it| facts.contains(&(*it).to_owned())), "{facts:?}");
}

/// With so many that only those in sight are drawn each has the room that it needs, too.
#[test]
fn in_a_long_list_of_one_line_nothing_lies_over_a_question() {
    let mut s = day();
    let (now, space) = (s.window.nova.desk.now(), nova_model::WorkspaceId::new());
    let more = (0..60).map(|n| {
        let kind = nova_model::Kind::Thread { pick: None };
        let mut it = nova_model::Thing::new(nova_model::ThingId::new(), space, kind, format!("Jar {n}"), now - n);
        (it.rev, it.mark) = (2, nova_model::Mark::Asks);
        it.line = "Which lid?".into();
        nova_model::Row::Thing(it)
    });
    let rows = more.collect();
    s.window.nova.act(|d| {
        d.show_lines(Lines::One);
        d.hear("ssh:mini", nova_model::Down::Rows { rev: 2, rows, anew: false });
    });
    s.until("many", |s| !s.all(".left-lines").is_empty());
    s.run(400.0);
    let at: Vec<_> = s.all(".list .session").into_iter().map(|it| s.rect(it)).collect();
    assert!(at.iter().filter(|it| it[3] == 54.0).count() > 5, "{at:?}");
    assert!(at.windows(2).all(|it| it[1][1] >= it[0][1] + it[0][3]), "{at:?}");
}

/// "If the computer is away then maybe the icon should probably float and persist": beside a long name, under the pointer, by
/// the keys, among what is settled and in the narrowest list.
#[test]
fn nothing_pushes_out_the_sign_of_a_computer_that_is_away() {
    let mut s = day();
    s.press("#settled");
    s.run(500.0);
    let mut lacks = vec![];
    for lines in ALL {
        for wide in [200, 272] {
            s.window.nova.act(|d| {
                d.show_lines(lines);
                d.make_left(Some(wide));
            });
            for name in
                [LONG, "Photos for the catalogue", "Names for the new teas and their labels", "Move the old letters"]
            {
                for how in ["alone", "pointer", "keys"] {
                    s.over_nothing();
                    let row = row(&s, name);
                    match how {
                        "pointer" => s.over(row),
                        "keys" => {
                            let tick = s.part(row, ".tick");
                            s.window.ui.focus(tick);
                            s.key(stencil_ui::Key::F(13), Default::default());
                        }
                        _ => {}
                    }
                    s.run(300.0);
                    let place = format!("{name}, {lines:?}, {wide} wide, {how}");
                    let [sign] = within(&s, row, ".gone-is")[..] else {
                        lacks.push(format!("{place}: no sign"));
                        continue;
                    };
                    let [x, _, w, _] = s.rect(sign);
                    let can = s.part(row, ".can");
                    let buttons = s.window.ui.node(can).style().computed.number(Property::Opacity).unwrap_or(1.0);
                    let from = s.rect(can)[0];
                    if !whole(&mut s, sign) {
                        lacks.push(format!("{place}: it is not seen"));
                    } else if buttons > 0.0 && x + w > from + 0.5 {
                        lacks.push(format!("{place}: a button lies over it"));
                    }
                    s.window.ui.blur();
                }
            }
        }
    }
    assert!(lacks.is_empty(), "{lacks:#?}");
}

/// In the column of tiles it has its corner, across from how the session stands.
#[test]
fn a_tile_has_the_sign_of_a_computer_that_is_away_too() {
    let mut s = day();
    s.window.nova.act(|d| d.make_slim(true));
    s.run(500.0);
    let photos = row(&s, "Photos for the catalogue");
    let [sign] = within(&s, photos, ".gone-is")[..] else { panic!("no sign on the tile") };
    let ([x, y, w, _], [rx, ry, rw, _]) = (s.rect(sign), s.rect(photos));
    assert!(x + w > rx + rw / 2.0 && y < ry + 10.0 && whole(&mut s, sign), "{:?}", [x, y, w]);
    // Two look the same here, and a tile has no room for the name that tells them apart.
    let far = s.part(photos, ".far");
    assert!(s.rect(far)[2] < 24.0, "the sign alone: {:?}", s.rect(far));
    let labels = row(&s, "Labels for the honey jars");
    assert!(within(&s, labels, ".gone-is, .far").is_empty(), "one that is there has none");
}

/// "Groups don't need the icons on the groups."
#[test]
fn the_head_of_a_group_is_its_name_alone() {
    let mut s = day();
    for lines in ALL {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(300.0);
        let heads = s.all(".list .head:not(.pins)");
        assert!(heads.len() > 2, "{:?}", s.each(".list .head"));
        for head in heads {
            assert!(within(&s, head, ".letters, .ico:not(.turns-open .ico), .glyph").is_empty());
        }
    }
    assert!(s.each(".list .head").iter().any(|it| it.starts_with(words::DEFAULT)));
}

/// Over a small window the list is at its narrowest, and "4 helpers" lay over the computer there.
#[test]
fn over_a_small_window_no_sign_lies_over_another() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    list_of_a_day(&mut s);
    super::come(&mut s.window.nova);
    s.run(800.0);
    for name in ["Order form on the phone", "Search finds nothing", "Till for the market"] {
        let row = row(&s, name);
        let [count, far] = [".how-many", ".far"].map(|it| s.part(row, it)).map(|it| s.rect(it));
        assert!(count[0] + count[2] <= far[0], "{name}: {count:?} {far:?}");
    }
}
