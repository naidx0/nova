//! What Nova knows as panels, one of them opened, and how often sessions were given it.

use nova_desk::table::MemoryAs;
use nova_model::{Down, Given, GivenDay, Got, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms};
use stencil_ui::{Key, PointerButton};

use crate::tests::Screen;

const DAY: Ms = 24 * 3_600_000;
const SHOP: [&str; 4] = [
    "Green tea sells best, 214 cups a day",
    "Order again when fewer than 12 are left",
    "The supplier delivers on Tuesdays",
    "Mint is out of season until April",
];

/// What is known in these folders, each sentence given so many times today and half as often a week ago.
fn knows(all: &[(Option<&str>, &str, u64)]) -> (Screen, Vec<MemoryId>) {
    let mut s = Screen::new();
    let ids: Vec<_> = all
        .iter()
        .map(|(folder, text, _)| s.window.nova.act(|d| d.remember(0, text, folder.map(str::to_owned))))
        .collect();
    s.until("all is known", |s| s.window.nova.desk.memories().len() == all.len());
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    super::super::itself::knows(&mut s.window.nova);
    // What the engine says of anything else is here before its answers are made up.
    let said = |s: &Screen| !s.window.nova.desk.given_due() && s.window.nova.desk.tidies().is_some();
    s.until("the page", |s| !s.all("#remember").is_empty() && said(s));
    s.run(300.0);
    let today = (crate::nova::now() + super::super::wall()).div_euclid(DAY);
    let mut given = Given::default();
    for (id, (folder, _, times)) in ids.iter().zip(all).filter(|it| it.1.2 > 0) {
        given.of.push((*id, times + times / 2));
        for (day, agent, times) in [(today, "claude", *times), (today - 7, "codex", times / 2)] {
            given.days.push(GivenDay { folder: folder.map(str::to_owned), day, agent: agent.into(), times });
        }
    }
    let nova = s.window.nova.desk.nova().unwrap();
    let road = s.window.nova.road_for(nova).unwrap().to_owned();
    // It is asked for again when a sentence was used, and this is what the engine would say then.
    s.window.nova.act(|d| {
        let mut it = d.memory_of(ids[0]).unwrap().clone();
        (it.used, it.rev) = (it.used + 1, it.rev + 1);
        d.hear(&road, Down::Rows { rev: it.rev, rows: vec![nova_model::Row::Memory(it)], anew: false });
        d.ask_given();
        (1..5_000).for_each(|id| d.hear(&road, Down::Got { id, got: Ok(Got::Given(given.clone())) }));
    });
    s.run(300.0);
    (s, ids)
}

fn shop() -> Vec<(Option<&'static str>, &'static str, u64)> {
    let mut all: Vec<_> = SHOP.iter().zip([2, 9, 0, 0]).map(|(it, n)| (Some("/work/shop"), *it, n)).collect();
    all.extend([(None, "Short answers, the result first", 20), (Some("/work/oslo"), "Three nights in Oslo", 1)]);
    all
}

#[test]
fn what_sessions_were_given_most_stands_first_and_a_press_opens_it() {
    let (mut s, _) = knows(&shop());
    assert_eq!(s.each(".memory-name"), ["You", "shop", "oslo"]);
    assert!(s.says("#panel-1").starts_with("shopOrder again when fewer"), "{}", s.says("#panel-1"));
    s.press("#panel-1");
    s.run(300.0);
    let there = s.each(".memory-said .entry-title");
    assert_eq!((there.len(), &*there[0]), (4, SHOP[1]));
    // A press on a line changes it, and its Forget has an Undo.
    let first = s.all(".memory-said .entry")[0];
    s.press_with(first, PointerButton::Primary);
    s.instead("Order again when fewer than 20 are left");
    super::key(&mut s, Key::Enter);
    s.until("other words", |s| s.says(".memory-said").contains("fewer than 20"));
    s.press("[data-does=\"forget\"]");
    s.until("it is forgotten", |s| s.window.nova.desk.memories().len() == 5);
    s.press(".need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().len() == 6);
    s.press("#panel-back");
    s.run(300.0);
    assert_eq!(s.each(".memory-name").len(), 3);
}

/// What was found is not remembered a second time, and what nobody knew is.
#[test]
fn enter_opens_the_panel_that_has_it_and_the_keys_lead_there_and_back() {
    let (mut s, _) = knows(&shop());
    s.press("#remember");
    s.types("oslo");
    super::key(&mut s, Key::Enter);
    s.run(300.0);
    assert_eq!(s.each(".memory-said .entry-title"), ["Three nights in Oslo"]);
    assert_eq!(s.window.nova.desk.memories().len(), 6);
    super::key(&mut s, Key::Escape);
    s.press("#panel-back");
    s.press("#remember");
    s.instead("The door is green");
    super::key(&mut s, Key::Enter);
    s.until("it is known", |s| s.window.nova.desk.memories().len() == 7);
    s.window.ui.blur();
    super::key(&mut s, Key::Down);
    s.run(100.0);
    assert!(s.window.ui.focused().is_some_and(|it| s.window.ui.text_content(it).starts_with("shop")));
    super::key(&mut s, Key::Enter);
    s.run(300.0);
    assert_eq!(s.all(".memory-open").len(), 1);
    super::key(&mut s, Key::Escape);
    s.run(100.0);
    assert!(s.all(".memory-open").is_empty());
    assert!(s.window.ui.focused().is_some_and(|it| s.window.ui.text_content(it).starts_with("shop")));
}

/// All waves have one measure, and only what was given has one.
#[test]
fn use_says_how_often_sessions_were_given_it_and_how_it_is_seen_is_kept() {
    let (mut s, _) = knows(&shop());
    s.press("#memory-use");
    s.run(300.0);
    let there = s.each(".memory-wave:not(.memory-when) > :first-child");
    assert_eq!(there, ["You30 times", "shop16 times", "oslo1 time"]);
    assert_eq!(s.each(".memory-agent p"), ["Claude Code32", "Codex15"]);
    let last = *s.all(".memory-wave .plot-field").first().unwrap();
    s.window.ui.focus(last);
    super::key(&mut s, Key::End);
    s.run(300.0);
    let today = crate::nova::now() + super::super::wall();
    let day = chrono::DateTime::from_timestamp_millis(today).unwrap().format("20 on %A, %-d %B").to_string();
    assert!(s.says(".memory-wave .plot-read").contains(&day), "{day}: {}", s.says(".plot-read"));
    let s = s.again();
    assert_eq!(s.window.nova.desk.memory_as(), MemoryAs::Use);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_nova_knows() {
    let mut all = shop();
    let more = [
        (None, "Never send a letter without asking", 14),
        (None, "Prices with tax, always", 11),
        (None, "Tests before a page goes online", 6),
        (None, "Dates as 4 January, not 01/04", 3),
        (None, "No exclamation marks in letters", 0),
        (Some("/work/The till"), "Built with Rust, the page with plain HTML", 12),
        (Some("/work/The till"), "Every sale is written down before it is shown", 7),
        (Some("/work/The till"), "Runs on the Studio, port 8080", 0),
        (Some("/work/New website"), "Four words at most in a heading", 6),
        (Some("/work/New website"), "The front is dark blue with a gold sun", 2),
        (Some("/work/Taxes"), "Quarterly, the next one is due 10 January", 4),
        (Some("/work/Letters"), "Suppliers get an answer the same day", 3),
        (Some("/work/New counter"), "Oak, oiled, 3.20 m long", 1),
        (Some("/work/Garden"), "The herbs stand in the shade", 0),
    ];
    all.extend(more);
    let (mut s, _) = knows(&all);
    for (wide, name) in [(1440.0, "1440"), (900.0, "900"), (480.0, "480")] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        s.still(&format!("memory-{name}"));
        s.press("#panel-1");
        s.run(400.0);
        s.still(&format!("memory-{name}-open"));
        s.press("#panel-back");
        s.press("#memory-use");
        s.run(400.0);
        s.still(&format!("memory-{name}-use"));
        s.press("#memory-picture");
        s.run(300.0);
    }
}

/// Beside the sentences stands when they came. A line of it is taken away by itself, or all of it, and both come back.
#[test]
fn what_came_is_taken_away_from_its_moment_and_comes_back() {
    let (mut s, _) = knows(&shop());
    let at = s.each(".memory-name").iter().position(|it| it == "shop").unwrap();
    s.press(&format!("#panel-{at}"));
    s.until("its moment", |s| s.all(".moment.first .moment-did li").len() == SHOP.len());
    assert!(s.says(".moment.first .moment-says").starts_with("Today"), "{}", s.says(".moment.first"));
    assert_eq!(s.says("#moment-all"), "Remove all 4");
    let there = |s: &Screen| s.window.nova.desk.memories().iter().filter(|it| it.folder.is_some()).count();
    let had = there(&s);
    let gone = s.each(".moment.first .moment-words")[0].clone();
    s.press_with(s.all(".moment-goes")[0], PointerButton::Primary);
    s.until("one is gone", |s| there(s) == had - 1);
    assert!(!s.window.nova.desk.memories().iter().any(|it| it.text == gone));
    s.until("it can come back", |s| !s.all(".moment [data-does=again]").is_empty());
    assert_eq!(s.says("#moment-all"), "Remove all 3");
    s.press(".moment [data-does=again]");
    s.until("it is there again", |s| there(s) == had);
    s.until("and its line", |s| s.says("#moment-all") == "Remove all 4");
    s.press("#moment-all");
    s.until("all are gone", |s| there(s) == had - SHOP.len());
    // The panel stays, or nothing could be undone.
    s.until("the way back", |s| s.says("#moment-all") == "Undo");
    s.still("moments-undo");
    s.press("#moment-all");
    s.until("all are there again", |s| there(s) == had);
}

/// The front one goes and the next one is there, by key and by wheel.
#[test]
fn older_moments_lie_behind_the_first_one() {
    let (mut s, _) = knows(&shop());
    let at = s.each(".memory-name").iter().position(|it| it == "shop").unwrap();
    s.press(&format!("#panel-{at}"));
    s.until("its moment", |s| !s.all(".moment.first").is_empty());
    let road = s.window.nova.road_for(s.window.nova.desk.nova().unwrap()).unwrap().to_owned();
    let now = crate::nova::now();
    let by = [MomentBy::Person, MomentBy::Night, MomentBy::Person, MomentBy::Night];
    let words = ["Sundays sell twice as much", "The shop opens at nine", "Oolong is new", "Cakes come from next door"];
    let all: Vec<_> = (0..4i64)
        .map(|n| Moment {
            id: MomentId::new(),
            at: now - n * DAY,
            by: by[n as usize].clone(),
            folder: Some("/work/shop".into()),
            did: vec![MomentLine {
                n: 0,
                change: match n {
                    1 => MomentChange::Changed {
                        id: MemoryId::new(),
                        was: "The shop opens at ten".into(),
                        text: words[1].into(),
                    },
                    3 => MomentChange::Slept { id: MemoryId::new(), text: words[3].into() },
                    _ => MomentChange::Added { id: MemoryId::new(), text: words[n as usize].into(), until: None },
                },
                back: false,
            }],
            until: Some(now + DAY),
        })
        .collect();
    s.window.nova.act(|d| {
        let mut it = (*d.memories()[0]).clone();
        (it.used, it.rev) = (it.used + 1, it.rev + 1);
        d.hear(&road, Down::Rows { rev: it.rev, rows: vec![nova_model::Row::Memory(it)], anew: false });
        d.ask_moments(&[Some("/work/shop".into())]);
        (1..5_000).for_each(|id| d.hear(&road, Down::Got { id, got: Ok(Got::Moments(all.clone())) }));
    });
    s.run(300.0);
    let front = |s: &Screen| s.says(".moment.first .moment-words");
    assert_eq!((s.all(".moment").len(), front(&s)), (4, words[0].into()));
    for (wide, name) in [(1440.0, "moments-1440"), (900.0, "moments-900"), (480.0, "moments-480")] {
        s.still_at(name, wide, 900.0);
    }
    super::key(&mut s, Key::Right);
    s.run(300.0);
    assert_eq!(front(&s), words[1]);
    assert_eq!(s.says(".moment.first .moment-was"), "The shop opens at ten");
    assert_eq!(s.says("#moment-all"), "Take back");
    s.still("moments-night");
    s.wheel(".moment.first .moment-words", -80.0);
    s.run(300.0);
    let turned = front(&s);
    assert!([words[0], words[2]].contains(&&*turned), "{turned}");
    super::key(&mut s, Key::Escape);
    s.until("all panels", |s| !s.all(".memory-panel").is_empty());
}

/// It stands under the others, and in no panel that is shut. A press wakes it.
#[test]
fn one_that_sleeps_is_found_and_can_be_woken() {
    let (mut s, ids) = knows(&shop());
    let road = s.window.nova.road_for(s.window.nova.desk.nova().unwrap()).unwrap().to_owned();
    s.window.nova.act(|d| {
        let mut it = d.memory_of(ids[1]).unwrap().clone();
        (it.asleep, it.rev) = (Some(1), it.rev + 1);
        d.hear(&road, Down::Rows { rev: it.rev, rows: vec![nova_model::Row::Memory(it)], anew: false });
    });
    s.run(200.0);
    let at = s.each(".memory-name").iter().position(|it| it == "shop").unwrap();
    assert!(!s.says(&format!("#panel-{at}")).contains(SHOP[1]));
    s.press(&format!("#panel-{at}"));
    s.run(300.0);
    assert_eq!(s.each(".memory-said .entry-title").last().unwrap(), SHOP[1]);
    let last = *s.all(".memory-said .entry").last().unwrap();
    assert!(s.window.ui.text_content(last).contains("asleep"));
    s.press_with(last, PointerButton::Primary);
    s.run(200.0);
    s.still("memory-asleep");
    s.press("[data-does=\"wake\"]");
    s.until("it is awake", |s| s.window.nova.desk.memory_of(ids[1]).is_some_and(|it| it.asleep.is_none()));
    assert_eq!(s.each(".memory-said .entry-title")[0], SHOP[1]);
}

/// The engine keeps it: the next window has heard so from there.
#[test]
fn one_switch_says_whether_nova_tidies_at_night() {
    let (mut s, _) = knows(&shop());
    s.until("it has said so", |s| s.window.nova.desk.tidies() == Some(true));
    s.run(100.0);
    s.still("memory-tidy");
    s.press("#tidy-memory");
    s.run(300.0);
    assert_eq!(s.window.nova.desk.tidies(), Some(false));
    let mut s = s.again();
    super::super::itself::knows(&mut s.window.nova);
    s.until("the engine says so", |s| s.window.nova.desk.tidies() == Some(false));
}
