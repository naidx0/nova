//! The line about what went by itself, and that nothing moves while somebody has their hands on something.

use nova_desk::{Command, Ground, HERE, Hold, Onto, Side, Strip, View};
use nova_model::{Down, Kind, Profile, Row, ThingId, Tidy};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::nova::{WALL, now};
use crate::tests::Screen;

const LINE: &str = "#tidied:not(.bye)";

/// They chose once for both, before each had a choice of its own. As it comes only tabs close.
fn settles(s: &mut Screen) {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let id = s.window.nova.desk.nova().unwrap();
    let mut it = s.window.nova.desk.thing(id).unwrap().clone();
    it.tidy = Some(Tidy { hours: 12, tabs: None, at: now() });
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false }));
}

/// Three sessions with a tab each, the last one in front, and somebody has been here for eleven minutes.
fn three(s: &mut Screen) -> Vec<ThingId> {
    settles(s);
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
        (it.rev, it.settled, it.settled_at) = (it.rev + 1, true, Some(at));
        (it.tidied, it.by_itself) = (true, true);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(100.0);
}

/// The engine of the test never heard that they went, so what it does with the press is said here too.
fn comes_back(s: &mut Screen, who: &[ThingId]) {
    let rows = who.iter().map(|it| {
        let mut it = s.window.nova.desk.thing(*it).unwrap().clone();
        (it.rev, it.settled, it.settled_at) = (it.rev + 1, false, None);
        (it.tidied, it.by_itself) = (false, false);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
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
    assert!(says.starts_with("Nova settled 2 sessions you hadn't used for 12 hours and closed 2 tabs."), "{says}");
    assert!(!has_tab(&s, all[0]) && !has_tab(&s, all[1]) && has_tab(&s, all[2]));
    // Words that go by themselves stand there for a moment, and then the line again.
    s.window.nova.tell("Pushed");
    s.run(400.0);
    assert!(s.all(LINE).is_empty() && s.says(".note:not(.bye)") == "Pushed");
    s.run(20_000.0);
    assert_eq!(s.all(LINE).len(), 1);
    let back = s.all(&format!("{LINE} .act"))[0];
    s.press_with(back, PointerButton::Primary);
    comes_back(&mut s, &all[..2]);
    s.run(400.0);
    assert!(all.iter().all(|it| has_tab(&s, *it)) && s.all(LINE).is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]), "whoever is somewhere stays there");
    s.over_nothing();
    later(&mut s, 5_000);
    s.run(400.0);
    assert!(all.iter().all(|it| has_tab(&s, *it)) && s.all(LINE).is_empty(), "and they stay");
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
    s.general();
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
    s.press(&format!("{LINE} [aria-label=\"Never settle sessions or close tabs\"]"));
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
/// session in front once a minute. `at`: how far both are ahead, in minutes. `long`: what such a minute really takes at least.
fn sits(s: &mut Screen, begun: i64, at: &mut i64, minutes: i64, long: u64) {
    for _ in 0..minutes {
        *at += 1;
        WALL.set(Some(begun + *at * 60_000));
        s.over_nothing();
        s.say(&format!("clock {at}\nsay It is minute {at}."));
        // What is said leaves once the disk has it, with another picture, and here none is drawn any more. A minute that its
        // engine hears late comes together with the next one, and both are one leap.
        let minute = format!("It is minute {at}.");
        s.until("its engine has that minute, and it rests", |s| {
            let last = s.all(".pane.on .answer").last().map(|it| s.window.ui.text_content(*it));
            last.is_some_and(|it| it.contains(&minute)) && s.window.nova.desk.running().is_empty()
        });
        // This engine looks each 200 ms. More than one of these minutes between two looks is a leap of its clock.
        std::thread::sleep(std::time::Duration::from_millis(long));
    }
}

/// So many sessions, each opened once, and then a night in which only the last one is used.
fn a_night(s: &mut Screen, many: usize, more: &str) -> (Vec<ThingId>, i64, i64) {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(|d| d.settle_after(12));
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
    sits(s, begun, &mut at, 12, 250);
    at += 13 * 60;
    sits(s, begun, &mut at, 1, 250);
    (all, begun, at)
}

/// Nothing here is played: the engine decides, tells the window, and hears what the person does with it.
#[test]
fn an_engine_puts_away_what_lay_there_for_a_night_and_brings_it_back() {
    let mut s = Screen::new();
    let (all, begun, mut at) = a_night(&mut s, 3, "");
    assert!(all.iter().all(|it| has_tab(&s, *it)), "in the morning all of it stands there");
    // A busy computer sees several of these minutes as one leap of its clock, and then it waits anew. So they become longer
    // until it keeps up.
    let away = |s: &Screen| all[..2].iter().all(|it| s.window.nova.desk.thing(*it).unwrap().settled);
    for long in [250, 500, 1_000, 2_000].into_iter().flat_map(|it| [it; 15]) {
        if away(&s) {
            break;
        }
        sits(&mut s, begun, &mut at, 1, long);
    }
    assert!(away(&s), "they never went");
    // Whoever comes back sees what stood there first, and then hands have to rest.
    for _ in 0..5 {
        later(&mut s, 5_000);
    }
    assert!(!has_tab(&s, all[0]) && !has_tab(&s, all[1]) && has_tab(&s, all[2]));
    // Whoever chose that needs no more words.
    assert!(s.says(LINE).starts_with("Settled 2 sessions and closed 2 tabs"), "{}", s.says(LINE));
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

/// The first line of the talk in this pane that one sees, and how far down it stands.
fn first_line(s: &mut Screen, pane: usize) -> (String, f32) {
    let scroll = s.all(".talk-scroll")[pane];
    let top = s.rect(scroll)[1];
    let all = s.window.ui.query_all_in(scroll, ".answer p").unwrap();
    let mut all: Vec<_> = all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1] - top)).collect();
    all.retain(|it| it.1 >= 0.0);
    all.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// Decided 81: one stands where one stood. Who looks into another tab and comes back reads on at the same line, also in the middle
/// of one long answer, and in both of two that stand side by side. It stood at its end.
#[test]
fn a_talk_that_one_comes_back_to_from_another_tab_stands_at_the_same_line() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    let mut talks = vec![];
    for name in ["Plums", "Pears"] {
        s.press("#new-tab");
        let lines: String = (0..90).map(|n| format!("{name}, line {n}.\\n\\n")).collect();
        s.say(&format!("say {lines}"));
        s.until("its answer", |s| {
            s.says(".answer").contains(&format!("{name}, line 89")) && s.window.nova.desk.running().is_empty()
        });
        s.run(600.0);
        talks.push(s.window.nova.desk.front().thing().unwrap());
    }
    s.wheel(".talk-scroll", -1_300.0);
    s.run(600.0);
    let was = first_line(&mut s, 0);
    assert!(was.0.starts_with("Pears, line") && !s.all(".talk.before-the-end").is_empty(), "{was:?}");
    let leaves_and_comes = |s: &mut Screen| {
        s.press("#new-tab");
        s.run(400.0);
        assert!(s.all(".answer").is_empty());
        s.window.nova.act(|d| d.go(View::Thing(talks[1])));
        // Nobody sees it on its way there.
        s.frame();
    };
    for _ in 0..3 {
        leaves_and_comes(&mut s);
        let now = first_line(&mut s, 0);
        assert!(now.0 == was.0 && (now.1 - was.1).abs() < 1.0, "{now:?}, and it was {was:?}");
        s.run(600.0);
        let now = first_line(&mut s, 0);
        assert!(now.0 == was.0 && (now.1 - was.1).abs() < 1.0, "it stays there: {now:?}, and it was {was:?}");
    }
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(talks[1])).unwrap();
    s.window.nova.act(|d| d.put_down(Hold::Thing(talks[0]), Onto::Pane(pane, Side::Left)));
    s.until("both", |s| s.all(".talk-scroll").len() == 2);
    s.run(600.0);
    for talk in &talks {
        s.window.nova.act(|d| d.go(View::Thing(*talk)));
        s.run(100.0);
        s.wheel(".pane.on .talk-scroll", -700.0);
        s.run(600.0);
    }
    assert_eq!(s.all(".talk.before-the-end").len(), 2);
    let was = [0, 1].map(|pane| first_line(&mut s, pane));
    leaves_and_comes(&mut s);
    s.run(600.0);
    let now = [0, 1].map(|pane| first_line(&mut s, pane));
    let same = |(a, b): (&(String, f32), &(String, f32))| a.0 == b.0 && (a.1 - b.1).abs() < 1.0;
    assert!(was.iter().zip(&now).all(same), "{now:?}, and it was {was:?}");
    // And when one of them goes to the other side, where it is drawn anew.
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(talks[1])).unwrap();
    s.window.nova.act(|d| d.put_down(Hold::Thing(talks[0]), Onto::Pane(pane, Side::Right)));
    s.run(900.0);
    let now = [1, 0].map(|pane| first_line(&mut s, pane));
    assert!(was.iter().zip(&now).all(same), "at the other side: {now:?}, and it was {was:?}");
    // Who went to the end is there again.
    s.window.nova.act(|d| d.go(View::Thing(talks[1])));
    s.run(300.0);
    s.press(".pane.on .to-end");
    s.run(900.0);
    leaves_and_comes(&mut s);
    s.run(600.0);
    assert!(s.all(".pane.on .talk.before-the-end").is_empty());
}

/// Who is led to a row of a short talk, by Find or a link, sees all of it. There is nothing to scroll, so one is at its end, and
/// what comes next is followed. The talk stood still, and the new words came in out of sight.
#[test]
fn a_short_talk_that_one_was_led_to_is_followed() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    s.say("say Plums are in.");
    s.until("its answer", |s| s.says(".answer").contains("Plums are in.") && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let talk = s.window.nova.desk.front().thing().unwrap();
    let said = s.window.nova.desk.row_ids(talk).next().unwrap().0.item;
    s.window.nova.act(|d| d.go_to(talk, Some(said)));
    s.run(900.0);
    let rev = s.window.nova.desk.thing(talk).unwrap().rev + 1;
    let n = s.window.nova.desk.below(talk, said).map(|it| it.n).max().unwrap() + 1;
    let item = nova_model::Item {
        id: nova_model::ItemId::new(),
        thing: talk,
        n,
        rev,
        at: crate::nova::now(),
        run: None,
        stands: None,
        body: nova_model::Body::Words { text: "Another line.\n\n".repeat(80), done: true },
    };
    let down = nova_model::Down::Items { thing: talk, rev, items: vec![item], older: None, anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(1_500.0);
    let scroll = s.one(".talk-scroll");
    let (y, most) = (s.window.ui.node(scroll).scroll.y, s.window.ui.max_scroll(scroll).y);
    assert!(most > 500.0 && most - y < 2.0, "it stands at {y} of {most}");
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
    sits(&mut s, begun, &mut at, 30, 250);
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
    // As it comes.
    s.window.nova.act(|d| d.settle_after(0));
    s.sheet("appearance");
    s.run(600.0);
    for look in Ground::ALL {
        crate::looks_tests::wears(&mut s, look);
        let row = s.all("*").into_iter().rfind(|it| s.window.ui.text_content(*it) == "Close tabs not used for");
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

/// A session called "Till", settled by hand with its tab gone, and another one in front.
pub fn settled_one(s: &mut Screen) -> (ThingId, ThingId) {
    s.say("say Till is right");
    s.until("its answer", |s| s.says(".answer").contains("is right") && s.window.nova.desk.running().is_empty());
    let till = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.settle(till, true));
    s.press("#new-tab");
    s.say("say Go on");
    s.until("the other", |s| s.says(".answer").contains("Go on") && s.window.nova.desk.running().is_empty());
    let other = s.window.nova.here().unwrap();
    assert!(!has_tab(s, till) && s.window.nova.desk.thing(till).unwrap().settled && other != till);
    (till, other)
}

/// One press on this, and one is there without a question.
pub fn leads(s: &mut Screen, link: stencil_ui::NodeId, to: ThingId, from: &str) {
    s.press_with(link, PointerButton::Primary);
    s.until(from, |s| s.window.nova.here() == Some(to));
    assert!(s.all(".sheet:not(.bye), .pop:not(.closing), .note:not(.bye)").is_empty(), "{from}: {}", s.text());
}

#[test]
fn a_link_in_an_answer_or_in_a_message_leads_to_a_settled_session() {
    let mut s = Screen::new();
    let (till, other) = settled_one(&mut s);
    let end = nova_model::tools::short(till.0);
    for says in [format!("It is in [the till](nova:{end})."), format!("It is in nova://{end} now.")] {
        s.window.nova.act_then_type(|d| d.go(View::Thing(other)));
        s.run(200.0);
        let link = ".row-answer :is([href^='nova:'], [data-href^='nova:'], [data-go^='nova:'])";
        let many = s.all(link).len();
        s.say(&format!("say {says}"));
        s.until(&says, |s| s.window.nova.desk.running().is_empty() && s.all(link).len() > many);
        let last = *s.all(link).last().unwrap();
        leads(&mut s, last, till, &says);
    }
    s.window.nova.act(|d| d.go(View::Thing(other)));
    s.run(200.0);
    let own = *s.all(".pane.on .said [data-go^='nova:']").last().expect("a link in what the person wrote");
    leads(&mut s, own, till, "the message");
    // A word there, and it is back in the list.
    assert!(s.window.nova.desk.thing(till).unwrap().settled);
    s.say("say Once more");
    s.until("it is back", |s| !s.window.nova.desk.thing(till).unwrap().settled);
}

#[test]
fn a_link_in_a_plan_leads_to_a_settled_session_and_the_plan_stays_as_it_is() {
    let mut s = Screen::new();
    let (till, other) = settled_one(&mut s);
    let step = format!("Go on as in [the till](nova:{})", nova_model::tools::short(till.0));
    let plan = serde_json::json!({"title": "Taxes", "why": "It is due.", "steps": [{"words": step}]});
    s.say(&format!("tool plan {plan}"));
    s.until("the plan", |s| s.window.nova.desk.plan(other).is_some() && s.window.nova.desk.running().is_empty());
    s.window.nova.act(|d| d.go(View::Plan(other)));
    s.run(300.0);
    // Its line has the words alone. Whoever opens it to read has the link.
    s.press(".pl-name");
    s.run(300.0);
    let link = s.one(".plan [href^='nova:'], .plan [data-href^='nova:'], .plan [data-go^='nova:']");
    leads(&mut s, link, till, "the plan");
    assert_eq!(s.window.nova.desk.plan(other).unwrap().steps[0].words, step);
}

#[test]
fn the_menu_at_the_tabs_has_what_was_closed_and_opens_it_where_it_stood() {
    let mut s = Screen::new();
    assert!(s.all("#closed-tabs").is_empty(), "one tab, and nothing was closed");
    let all = three(&mut s);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[1])).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    later(&mut s, 3 * 60 * 60_000);
    went(&mut s, &all[..1]);
    for _ in 0..12 {
        later(&mut s, 60_000);
        s.window.nova.act(|d| d.hands_are_here());
    }
    later(&mut s, 5_000);
    assert!(!has_tab(&s, all[0]) && !has_tab(&s, all[1]));
    s.press("#closed-tabs");
    s.run(300.0);
    let name = |id: ThingId| s.window.nova.desk.thing(id).unwrap().name.clone();
    let lines = s.each(".all-tabs > .all-go");
    assert_eq!(lines, [format!("{}automatically, 1 min", name(all[0])), format!("{}3 h", name(all[1]))]);
    s.press_with(s.all(".all-tabs > .all-go")[1], PointerButton::Primary);
    s.until("it is there", |s| s.window.nova.here() == Some(all[1]));
    let tabs: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.main).collect();
    assert_eq!(tabs, [View::Thing(all[1]), View::Thing(all[2])]);
    WALL.set(None);
}

#[test]
fn what_settled_by_itself_says_so_in_the_list_and_all_of_today_comes_back() {
    let mut s = Screen::new();
    let all = three(&mut s);
    went(&mut s, &all[..2]);
    later(&mut s, 5_000);
    s.until("both are away", |s| s.window.nova.desk.settled().len() == 2);
    s.press("#settled");
    s.run(400.0);
    let rows = s.each(".rest .end");
    // What is settled is one line, also with two (decided 88).
    assert_eq!(rows, ["automatically, today", "automatically, today"]);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(400.0);
    if s.all(".rest .end").is_empty() {
        s.press("#fold");
        s.run(400.0);
    }
    for it in s.all(".rest .end") {
        assert!(s.rect(it)[3] < 20.0, "in one line, however narrow: {:?}", s.rect(it));
    }
    assert_eq!(s.all(".rest .end").len(), 2);
    let heard =
        s.window.ui.attr(s.one(&format!("#side-{}", all[0])), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("settled automatically"), "{heard}");
    s.press("#settled-today");
    s.until("both are back", |s| s.window.nova.desk.settled().is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Thing(all[2]));
    WALL.set(None);
}

#[test]
fn where_a_list_of_tabs_stands_what_was_closed_is_in_it() {
    let mut s = Screen::new();
    let all = three(&mut s);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[0])).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    for _ in 0..20 {
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s.window.nova.act(|d| d.typed(d.front().thing().unwrap(), "Later"));
    }
    s.run(400.0);
    assert!(s.all("#closed-tabs").is_empty(), "one menu at the tabs, and not two");
    s.press("#more-tabs");
    s.run(300.0);
    let last = *s.all(".all-tabs > .all-go").last().unwrap();
    assert!(s.window.ui.text_content(last).starts_with("Say Till is right"), "{:?}", s.each(".all-go"));
    s.press_with(last, PointerButton::Primary);
    s.until("it is there", |s| s.window.nova.here() == Some(all[0]));
    WALL.set(None);
}

/// The two choices, the menu of what was closed, and one that settled by itself. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_was_closed_and_what_settled() {
    let mut s = Screen::new();
    let all = three(&mut s);
    let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(all[1])).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    later(&mut s, 3 * 60 * 60_000);
    went(&mut s, &all[..2]);
    for _ in 0..12 {
        later(&mut s, 60_000);
        s.window.nova.act(|d| d.hands_are_here());
    }
    later(&mut s, 5_000);
    s.press("#settled");
    s.run(600.0);
    for look in Ground::ALL {
        let name = look.key();
        crate::looks_tests::wears(&mut s, look);
        s.over_nothing();
        s.run(600.0);
        s.still_at(&format!("settled-{name}"), 1200.0, 700.0);
        s.press("#closed-tabs");
        s.run(600.0);
        s.still_at(&format!("closed-{name}"), 1200.0, 700.0);
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
    WALL.set(None);
}
