//! The line about what went by itself, and that nothing moves while somebody has their hands on something.

use nova_desk::{Command, Ground, HERE, Strip, View};
use nova_model::{Down, Kind, Profile, Row, ThingId};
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
            s.window.nova.act(|d| d.close_tabs_after(12));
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
    assert_eq!((s.window.nova.desk.closes_tabs_after(), s.window.nova.desk.settles_after()), (0, 0));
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
            s.window.nova.act(|d| d.close_tabs_after(12));
        }
    }
    WALL.set(None);
}

/// Somebody sits there for so many minutes, by the clocks of the window and of its engine, and says something in the
/// session in front once a minute. `at`: how far both are ahead, in minutes.
fn sits(s: &mut Screen, begun: i64, at: &mut i64, minutes: i64) {
    for _ in 0..minutes {
        *at += 1;
        WALL.set(Some(begun + *at * 60_000));
        s.over_nothing();
        s.say(&format!("clock {at}"));
        s.run(100.0);
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        // This engine looks each 200 ms. More than one of these minutes between two looks is a leap of its clock.
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// So many sessions, each opened once, and then a night in which only the last one is used.
fn a_night(s: &mut Screen, many: usize, more: &str) -> (Vec<ThingId>, i64, i64) {
    let mut all = vec![];
    for n in 0..many {
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s.window.nova.focus_box();
        s.run(100.0);
        s.say(&format!("say Order {n} is paid{more}"));
        s.until("its answer", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
        all.push(s.window.nova.desk.front().thing().unwrap());
    }
    let (begun, mut at) = (now(), 0);
    sits(s, begun, &mut at, 12);
    at += 13 * 60;
    sits(s, begun, &mut at, 1);
    (all, begun, at)
}

/// Nothing here is played: the engine decides, tells the window, and hears what the person does with it.
#[test]
fn an_engine_puts_away_what_lay_there_for_a_night_and_brings_it_back() {
    let mut s = Screen::new();
    let (all, begun, mut at) = a_night(&mut s, 3, "");
    assert!(all.iter().all(|it| has_tab(&s, *it)), "in the morning all of it stands there");
    // A busy computer may see several of these minutes as one leap of its clock, and then it waits anew.
    let away = |s: &Screen| all[..2].iter().all(|it| s.window.nova.desk.thing(*it).unwrap().settled);
    for _ in 0..60 {
        if away(&s) {
            break;
        }
        sits(&mut s, begun, &mut at, 1);
    }
    assert!(away(&s), "they never went");
    // Whoever comes back sees what stood there first, and then hands have to rest.
    for _ in 0..5 {
        later(&mut s, 5_000);
    }
    assert!(!has_tab(&s, all[0]) && !has_tab(&s, all[1]) && has_tab(&s, all[2]));
    assert!(s.says(LINE).starts_with("Nova settled 2 sessions"), "{}", s.says(LINE));
    // The window is closed, and opened again.
    let mut s = s.again();
    s.until("the line", |s| !s.all(LINE).is_empty());
    let back = s.all(&format!("{LINE} .act"))[0];
    s.press_with(back, PointerButton::Primary);
    s.until("the engine has them back", |s| {
        all.iter().all(|it| s.window.nova.desk.thing(*it).is_some_and(|it| !it.settled && !it.tidied))
    });
    s.run(400.0);
    assert!(all.iter().all(|it| has_tab(&s, *it)) && s.all(LINE).is_empty());
    WALL.set(None);
}

/// Its way back is only in its engine, and on Windows it gives that to nobody.
#[test]
fn a_page_whose_tab_went_by_itself_is_as_it_was_until_the_person_heard_of_it() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let page = crate::pages::tests::page(&mut s);
    crate::pages::tests::hears(&mut s, page, nova_pages::News::Asleep(true));
    s.press("#new-tab");
    let there = |s: &Screen| crate::pages::tests::is_there(s, page);
    // It plays, though nobody saw that window for a night.
    crate::pages::tests::hears(&mut s, page, nova_pages::News::Sound { plays: true, silent: false });
    let night = |s: &mut Screen| {
        later(s, 13 * 60 * 60_000);
        for _ in 0..12 {
            later(s, 60_000);
            s.window.nova.act(|d| d.hands_are_here());
        }
        later(s, 10_000);
        s.run(200.0);
    };
    night(&mut s);
    assert!(has_tab(&s, page), "it is heard");
    crate::pages::tests::hears(&mut s, page, nova_pages::News::Sound { plays: false, silent: false });
    night(&mut s);
    assert!(!has_tab(&s, page) && there(&s));
    s.window.nova.act(|d| d.bring_back_tidied());
    s.run(200.0);
    assert!(has_tab(&s, page) && there(&s));
    night(&mut s);
    assert!(!has_tab(&s, page) && there(&s));
    s.window.nova.act(|d| d.heard_of_tidied());
    s.run(200.0);
    assert!(!there(&s), "it is a closed one as every other");
}

/// The first row of the talk in front that one sees.
fn on_top(s: &Screen) -> usize {
    s.window.ui.visible_items(s.one(".talk-rows")).start
}

#[test]
fn a_talk_that_was_closed_opens_again_where_one_read() {
    let mut s = Screen::new();
    for n in 0..24 {
        s.say(&format!("say Line {n}"));
        s.until("its answer", |s| {
            s.says(".talk-rows").contains(&format!("Line {n}")) && s.window.nova.desk.running().is_empty()
        });
    }
    let talk = s.window.nova.desk.front().thing().unwrap();
    s.wheel(".talk-scroll", -900.0);
    s.run(600.0);
    let read = on_top(&s);
    assert!(read > 5, "{read}");
    // However often, it does not go up a bit each time. The edge of the row before may show.
    for _ in 0..4 {
        s.window.nova.act(|d| d.run(Command::Close));
        s.run(400.0);
        assert!(!has_tab(&s, talk));
        s.window.nova.act(|d| d.run(Command::Reopen));
        s.run(900.0);
        assert!((read - 1..=read).contains(&on_top(&s)), "{} and not {read}", on_top(&s));
    }
    // The end is not in sight, and one press goes there.
    assert!(!s.all(".talk.before-the-end").is_empty());
}

/// `cargo nextest run --run-ignored all -E 'test(what_twenty_sessions_hold)' --no-capture`: what is alive in the heap of this
/// program, which is the window and its engine, before and after twenty sessions went. Nothing is drawn, so there is nothing
/// of the graphics in it.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement"]
fn what_twenty_sessions_hold() {
    let holds = || {
        // SAFETY: it only counts.
        let it = unsafe { libc::mallinfo2() };
        (it.uordblks + it.hblkhd) as f64 / 1_000_000.0
    };
    let mut s = Screen::new();
    let begins = holds();
    let (all, begun, mut at) = a_night(&mut s, 21, "\nflood 40");
    let before = holds();
    println!("empty {begins:.1} MB, a night later with 21 sessions {before:.1} MB");
    // Three in each look, and the window takes three at once.
    sits(&mut s, begun, &mut at, 30);
    for _ in 0..20 {
        later(&mut s, 5_000);
    }
    let left = all.iter().filter(|it| has_tab(&s, **it)).count();
    println!("{left} tab is left: {:.1} MB, {}", holds(), s.says(LINE));
    assert_eq!(left, 1);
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
            s.window.nova.act(|d| d.close_tabs_after(12));
        }
    }
    s.press("#settings");
    s.run(600.0);
    for look in Ground::ALL {
        crate::looks_tests::wears(&mut s, look);
        let row =
            s.all("*").into_iter().rfind(|it| s.window.ui.text_content(*it) == "Close tabs I have not used for");
        row.into_iter().for_each(|it| s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center));
        s.still_at(&format!("tidied-setting-{}", look.key()), 1200.0, 760.0);
    }
    WALL.set(None);
}

#[test]
#[ignore = "it only makes pictures"]
fn pictures_of_a_session_that_is_settled_by_hand() {
    let mut s = Screen::new();
    let all = three(&mut s);
    let site = Kind::Page { url: "https://example.com/shop".into(), profile: Profile::Mine };
    s.window.nova.act(|d| {
        d.go(View::Thing(all[0]));
        d.page_beside(all[0], site, "Shop");
    });
    s.run(900.0);
    s.still_at("settled-by-hand-1-before", 1200.0, 760.0);
    s.window.nova.act(|d| d.settle(all[0], true));
    s.run(900.0);
    s.still_at("settled-by-hand-2-after", 1200.0, 760.0);
}
