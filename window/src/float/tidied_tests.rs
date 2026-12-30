//! The line about what went by itself, and that nothing moves while somebody has their hands on something.

use nova_desk::{Ground, HERE, Strip, View};
use nova_model::{Down, Row, ThingId};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::nova::{WALL, now};
use crate::tests::Screen;

const LINE: &str = "#tidied:not(.bye)";

/// Three sessions with a tab each, the last one in front, and somebody has been here for eleven minutes.
fn three(s: &mut Screen) -> Vec<ThingId> {
    let all = ["Till", "Shop", "Stock"].map(|name| {
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s.window.nova.focus_box();
        s.run(100.0);
        s.say(&format!("say {name} is right"));
        s.until("its answer", |s| {
            s.says(".answer").contains(&format!("{name} is right")) && s.window.nova.desk.running().is_empty()
        });
        s.window.nova.desk.front().thing().unwrap()
    });
    WALL.set(Some(now()));
    for _ in 0..11 {
        later(s, 60_000);
        s.over_nothing();
    }
    all.into()
}

fn later(s: &mut Screen, ms: i64) {
    WALL.set(Some(now() + ms));
    s.run(100.0);
}

/// Its computer put these away.
fn went(s: &mut Screen, who: &[ThingId]) {
    let at = now();
    let rows = who.iter().map(|it| {
        let mut it = s.window.nova.desk.thing(*it).unwrap().clone();
        (it.rev, it.settled, it.settled_at, it.tidied) = (it.rev + 1, true, Some(at), true);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(100.0);
}

fn has_tab(s: &Screen, id: ThingId) -> bool {
    s.window.nova.desk.has_tab(View::Thing(id))
}

#[test]
fn what_went_by_itself_is_said_in_one_line_and_one_press_brings_it_back() {
    let mut s = Screen::new();
    let all = three(&mut s);
    went(&mut s, &all[..2]);
    // Somebody moves the pointer all the time, and nothing goes under their hand.
    for _ in 0..5 {
        later(&mut s, 2_000);
        s.over(s.one("#settings"));
        s.over_nothing();
        assert!(has_tab(&s, all[0]) && s.all(LINE).is_empty());
    }
    later(&mut s, 5_000);
    s.run(400.0);
    let says = s.says(LINE);
    assert!(
        says.starts_with("Nova settled 2 sessions that you had not used for 12 hours and closed 2 tabs."),
        "{says}"
    );
    assert!(!has_tab(&s, all[0]) && !has_tab(&s, all[1]) && has_tab(&s, all[2]));
    // Words that go by themselves stand there for a moment, and then the line again.
    s.window.nova.tell("Pushed");
    s.run(400.0);
    assert!(s.all(LINE).is_empty() && s.says(".note:not(.bye)") == "Pushed");
    s.run(20_000.0);
    assert_eq!(s.all(LINE).len(), 1);
    let back = s.all(&format!("{LINE} .act"))[0];
    s.press_with(back, PointerButton::Primary);
    s.run(400.0);
    assert!(all.iter().all(|it| has_tab(&s, *it)) && s.all(LINE).is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "whoever is somewhere stays there");
    WALL.set(None);
}

/// It stays for days, so it covers nothing that one reads: it lies in the foot, and not over what one opened.
#[test]
fn the_line_covers_no_words() {
    let mut s = Screen::new();
    let all = three(&mut s);
    s.say(&format!("say {}", "It is all there.\\n\\n".repeat(40)));
    s.until("it rests", |s| s.says(".answer").contains("all there") && s.window.nova.desk.running().is_empty());
    went(&mut s, &all[..2]);
    later(&mut s, 5_000);
    for never in [true, false] {
        s.run(400.0);
        let top = s.rect(s.one(LINE))[1];
        for it in s.all(".pane.on .talk-row, .box") {
            let [_, y, _, h] = s.rect(it);
            assert!(y + h <= top, "{never}: at {top}, over {}", s.window.ui.text_content(it));
        }
        if never {
            s.window.nova.act(|d| d.tidy_after(12));
        }
    }
    s.press("#settings");
    s.run(400.0);
    assert!(s.all(LINE).is_empty());
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert_eq!(s.all(LINE).len(), 1);
    WALL.set(None);
}

#[test]
fn never_and_close_are_one_press_each() {
    let mut s = Screen::new();
    let all = three(&mut s);
    went(&mut s, &all[..1]);
    later(&mut s, 5_000);
    s.press(&format!("{LINE} [aria-label^=Never]"));
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tidies_after(), 0);
    assert!(s.says(LINE).starts_with("Settled 1 session and closed 1 tab"), "{}", s.says(LINE));
    assert!(s.all(&format!("{LINE} [aria-label^=Never]")).is_empty());
    s.press(&format!("{LINE} [aria-label=Close]"));
    s.run(400.0);
    assert!(s.all(LINE).is_empty() && s.window.nova.desk.thing(all[0]).unwrap().settled);
    WALL.set(None);
}

/// Neither the first line nor the one after it lies over anything that one can press, also in a narrow window.
#[test]
fn the_line_lies_over_nothing_that_can_be_pressed() {
    let mut s = Screen::new();
    let all = three(&mut s);
    went(&mut s, &all[..2]);
    later(&mut s, 5_000);
    for never in [true, false] {
        for wide in [1440.0, 700.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            let [x, y, w, h] = s.rect(s.one(LINE));
            assert!(x >= 0.0 && x + w <= wide, "{x} {w} in {wide}");
            for it in s.all("button:not(.to-end), a, textarea, .box") {
                let [bx, by, bw, bh] = s.rect(it);
                let own = s.all(&format!("{LINE} button")).contains(&it);
                let apart = bw == 0.0 || bh == 0.0 || bx >= x + w || bx + bw <= x || by >= y + h || by + bh <= y;
                assert!(own || apart, "{wide}, {never}: over {}", s.window.ui.text_content(it));
            }
        }
        if never {
            s.window.nova.act(|d| d.tidy_after(12));
        }
    }
    WALL.set(None);
}

/// `NOVA_PICTURES=<folder>`: the first line, the one after it, and the setting, in every look.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_line_and_the_setting() {
    let mut s = Screen::new();
    let all = three(&mut s);
    went(&mut s, &all[..2]);
    later(&mut s, 5_000);
    for first in [true, false] {
        for look in Ground::ALL {
            crate::looks_tests::wears(&mut s, look);
            let name = if first { "first" } else { "later" };
            s.still_at(&format!("tidied-{name}-{}", look.key()), 1200.0, 760.0);
        }
        if first {
            s.window.nova.act(|d| d.tidy_after(12));
        }
    }
    s.press("#settings");
    s.run(600.0);
    for look in Ground::ALL {
        crate::looks_tests::wears(&mut s, look);
        let row =
            s.all("*").into_iter().rfind(|it| s.window.ui.text_content(*it) == "Tidy up what I have not used for");
        row.into_iter().for_each(|it| s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center));
        s.still_at(&format!("tidied-setting-{}", look.key()), 1200.0, 760.0);
    }
    WALL.set(None);
}
