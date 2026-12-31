//! What the window draws while agents work, and for what: how many pictures, which of them only move a sign or a light, and
//! what one costs the processor. It counts by the pictures themselves: whatever differs from the one before lies in some node,
//! and that says what it was drawn for.

use std::collections::BTreeMap;
use std::time::Instant;

use nova_model::{Body, Call, CallState, Down, Item, Tool};
use stencil_ui::gfx::Image;
use stencil_ui::{InputEvent, Modifiers, Pointer, ScrollPhase};
use stencil_window::perf::thread_cpu_ms;

use super::{Screen, notes};
use crate::signs::Face;
use crate::signs::lent::Lends;
use crate::talk::tests::hears;

/// In this order: what lies in the first of them was drawn for that.
const WHY: [(&str, &str); 8] = [
    ("the light over words", ".talk-says, .step-lit"),
    ("the light along the line", ".edge-light"),
    ("a sign", ".glyph, .gleam"),
    ("Nova's face", ".glyph"),
    ("a clock", ".clock, .digits"),
    ("the light over titles", ".session.busy .name, .session.busy .name-begins, .shines"),
    ("words", ".answer, .talk-scroll"),
    ("something else", "*"),
];
/// Those that a system can play by itself.
const PLAYED: usize = 3;

/// What one situation came to, each for one second.
#[derive(Debug, Default)]
pub struct Seen {
    pub drawn: f64,
    /// How often the window asks to be woken for one, drawn or not.
    pub woke: f64,
    /// Of these, the ones in which nothing but what `PLAYED` says is another than before.
    pub played: f64,
    /// Nothing in them is another.
    pub same: f64,
    /// Nova's face looked about or blinked, and nothing else is another.
    pub face: f64,
    /// Milliseconds of the window's own thread, for one picture: what is worked out, and what drawing it takes.
    pub works: f64,
    pub draws: f64,
    pub why: BTreeMap<&'static str, f64>,
    /// When each was drawn, by the clock on the wall.
    pub at: Vec<i64>,
}

/// A window of a system that plays the signs, as `signs::lent::Signs` does it: with no picture of its own while it has them.
pub fn played(s: &mut Screen) -> Lends {
    s.window.rate.plays = true;
    Lends::default()
}

/// A screen of 60 pictures a second, for so long. The engine works in real time, so this waits for it. `looks`: also what each
/// picture was for, which reads all of them back.
pub fn seen(s: &mut Screen, lends: &mut Option<Lends>, seconds: f64, looks: bool) -> Seen {
    const APART: f64 = 1000.0 / 60.0;
    let mut before = if looks { Some(s.image()) } else { None };
    let (from, begins) = (Instant::now(), s.now);
    let mut it = Seen::default();
    while s.now - begins < seconds * 1000.0 {
        let ahead = |s: &Screen| s.now - begins - from.elapsed().as_secs_f64() * 1000.0;
        // The screen goes on while a picture takes longer than one of it. Without that a slow computer caught up afterwards,
        // with pictures that came sooner than the clocks at the wall. Once in a while one takes a second beside other tests:
        // nothing of what goes on in the window is over because of that.
        let next = s.now + APART * (-ahead(s) / APART).ceil().clamp(1.0, 6.0);
        std::thread::sleep(std::time::Duration::from_secs_f64((next - s.now + ahead(s)).max(0.0) / 1000.0));
        let used = thread_cpu_ms();
        it.woke += f64::from(s.window.ui.next_timer_due().is_some_and(|at| at <= next));
        s.pictures.invalidate();
        s.goes_to_picture(next);
        lends.iter_mut().for_each(|it| _ = it.looks(&mut s.window.ui));
        if !s.window.ui.needs_paint() || s.window.ui.occluded() {
            continue;
        }
        let worked = thread_cpu_ms();
        s.draw();
        it.draws += thread_cpu_ms() - worked;
        it.works += worked - used;
        it.drawn += 1.0;
        it.at.push(crate::nova::now());
        if let Some(was) = &mut before {
            let now = s.image();
            let why = differs(s, was, &now);
            if std::env::var_os("NOVA_EACH").is_some() {
                let what: Vec<_> = why.iter().map(|it| WHY[*it].0).collect();
                println!("{:.0} {what:?}", s.now - begins);
            }
            it.played += f64::from(!why.is_empty() && why.iter().all(|it| *it < PLAYED));
            it.same += f64::from(why.is_empty());
            it.face += f64::from(matches!(why[..], [one] if WHY[one].0 == "Nova's face"));
            for one in why {
                *it.why.entry(WHY[one].0).or_default() += 1.0;
            }
            *was = now;
        }
    }
    (it.works, it.draws) = (it.works / it.drawn.max(1.0), it.draws / it.drawn.max(1.0));
    let all = [&mut it.drawn, &mut it.woke, &mut it.played, &mut it.same, &mut it.face]
        .into_iter()
        .chain(it.why.values_mut());
    all.for_each(|it| *it /= seconds);
    it
}

/// For what the second picture was drawn: places in `WHY`.
fn differs(s: &Screen, was: &Image, now: &Image) -> Vec<usize> {
    let doc = &s.window.ui;
    let places = |(why, what): &(&str, &str)| {
        let all = s.all(what).into_iter();
        let all = all.filter(|it| *why != "a sign" || doc.painted::<Face>(*it).is_none());
        all.map(|it| doc.rect_now(it).raw()).filter(|it| it.w > 0.0).collect::<Vec<_>>()
    };
    let places: Vec<_> = WHY[..WHY.len() - 1].iter().map(places).collect();
    let (wide, dots) = (now.width as usize, doc.scale);
    let mut found = [false; WHY.len()];
    for (i, (a, b)) in was.pixels.iter().zip(&now.pixels).enumerate() {
        if a == b {
            continue;
        }
        let [x, y] = [i % wide, i / wide].map(|it| (it as f32 + 0.5) / dots);
        // What is painted at an edge reaches a dot beyond it.
        let within = |r: &stencil_ui::gfx::Rect| {
            (r.x - 1.5..r.x + r.w + 1.5).contains(&x) && (r.y - 1.5..r.y + r.h + 1.5).contains(&y)
        };
        found[places.iter().position(|all| all.iter().any(within)).unwrap_or(WHY.len() - 1)] = true;
    }
    (0..WHY.len()).filter(|it| found[*it]).collect()
}

/// So many sessions in which an agent goes from step to step, each in a tab of its own, and the last of them in front.
pub fn agents(s: &mut Screen, many: usize, last: &str) {
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    for n in 0..many {
        if n > 0 {
            s.press("#new-tab");
        }
        let steps =
            |k: usize| format!("read till-{k}.ts\nsleep 2600\nrun npm test {k}\nsleep 2900\nran npm test {k} => ok\n");
        let script =
            if n + 1 == many && !last.is_empty() { last.into() } else { (0..60).map(steps).collect::<String>() };
        s.say(&format!("say Begun {n}.\n{script}wait"));
        s.until("it works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
    }
    s.until("all at work", |s| s.window.nova.desk.running().len() == many);
    s.window.ui.blur();
}

/// One turn of the wheel over the talk in front, up for a while and then down again.
pub fn turns_the_wheel(s: &mut Screen, nth: usize) {
    let talk = s.one(".pane.on .talk-scroll");
    let (x, y) = s.middle(talk);
    let dy = if nth / 40 % 2 == 0 { -24.0 } else { 24.0 };
    let phase = ScrollPhase::default();
    let mods = Modifiers::default();
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods });
}

/// To give signs to the system the one who shows the pictures waits, a refresh or more. Somebody who scrolls or writes at that
/// moment would see it. Who only moves the pointer would not.
#[test]
fn while_a_hand_is_at_work_no_sign_goes_to_the_system() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    let has = |lends: &Option<Lends>| !lends.as_ref().unwrap().out.is_empty();
    // The pictures of the letters come from a thread of their own.
    let until_has = |s: &mut Screen, lends: &mut Option<Lends>| {
        let begins = s.now;
        while !has(lends) {
            assert!(s.now - begins < 20_000.0, "the hand rests, and the system never got them");
            seen(s, lends, 0.1, false);
        }
    };
    let hands: [(&str, bool, fn(&mut Screen, usize)); 3] = [
        ("scrolls", false, turns_the_wheel),
        ("writes", false, |s, _| s.does(InputEvent::Text("a".into()))),
        ("moves the pointer", true, |s, nth| {
            let (x, y, pointer, mods) = (700.0 + nth as f32, 300.0, Pointer::default(), Modifiers::default());
            s.does(InputEvent::PointerMove { x, y, pointer, mods });
        }),
    ];
    for (what, goes, hand) in hands {
        until_has(&mut s, &mut lends);
        if what == "writes" {
            s.press(".pane.on .field");
            seen(&mut s, &mut lends, 0.5, false);
        }
        // Whatever takes them back.
        s.window.rate.far = true;
        seen(&mut s, &mut lends, 0.05, false);
        assert!(!has(&lends));
        s.window.rate.far = false;
        let mut went = false;
        for nth in 0..45 {
            hand(&mut s, nth);
            seen(&mut s, &mut lends, 0.016, false);
            went |= has(&lends);
        }
        assert_eq!(went, goes, "while somebody {what}");
    }
    until_has(&mut s, &mut lends);
}

/// An agent that works on one step, and nothing else happens. The number that goes up beside it is one picture a second.
#[test]
fn where_the_system_plays_the_signs_only_the_clock_is_drawn_for_an_agent_at_work() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    for what in ["its talk in front", "another tab in front"] {
        // Nova's face has looked about, and the light has just gone over the title. Then all has settled.
        seen(&mut s, &mut lends, 0.1, false);
        s.jump((48_200.0 - s.now % 23_000.0) / 1000.0);
        seen(&mut s, &mut lends, 2.0, false);
        let it = seen(&mut s, &mut lends, 6.0, true);
        println!("{what}: {:.1} pictures a second and woken {:.1} times, for {:.1?}", it.drawn, it.woke, it.why);
        assert!(it.drawn <= 1.6, "{what}: {:.1} pictures a second, for {:.1?}", it.drawn, it.why);
        assert!(it.woke <= 4.0, "{what}: woken {:.1} times a second", it.woke);
        s.press("#new-tab");
        s.window.ui.blur();
    }
}

/// What a step prints stands under it, and comes with the picture that its clock needs: a thousand lines a second cost no more
/// pictures than none.
#[test]
fn a_step_that_prints_a_thousand_lines_a_second_costs_no_more_pictures_than_one_that_prints_nothing() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    let thing = s.window.nova.desk.running()[0];
    let (id, began, first) =
        (nova_model::ItemId::new(), crate::nova::now(), s.window.nova.desk.thing(thing).unwrap().rev);
    let mut rev = first + 1_000;
    let mut prints = |s: &mut Screen, lines: usize| {
        rev += 1;
        let out = (0..lines).map(|n| format!("ok {n}\n")).collect();
        let (tool, target, state) = (Tool::Run, "npm test".to_owned(), CallState::Running);
        let body = Body::Call(Call { tool, target, state, out, ..Call::default() });
        let item = Item { id, thing, n: 900, rev, at: began, run: None, stands: None, body };
        let down = Down::Items { thing, rev, items: vec![item], older: None, anew: false };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    };
    prints(&mut s, 0);
    seen(&mut s, &mut lends, 0.1, false);
    s.jump((48_200.0 - s.now % 23_000.0) / 1000.0);
    seen(&mut s, &mut lends, 2.0, false);
    let nothing = seen(&mut s, &mut lends, 4.0, false).drawn;
    prints(&mut s, 5);
    seen(&mut s, &mut lends, 1.5, false);
    let (mut at, mut stood) = (vec![], std::collections::HashSet::new());
    let from = Instant::now();
    for tenth in 1..=40 {
        prints(&mut s, tenth * 100);
        at.append(&mut seen(&mut s, &mut lends, 0.1, false).at);
        stood.insert(s.says(".told-says"));
    }
    // The clock beside it is that of the computer, and one with too much to do needs longer for these four seconds.
    let drawn = at.len() as f64 / from.elapsed().as_secs_f64().max(4.0);
    println!("{nothing:.1} pictures a second, and {drawn:.1} while it prints: {stood:?}");
    assert!(stood.len() >= 4, "one sees it go on: {stood:?}");
    assert!(
        drawn <= 1.6 && drawn <= nothing + 0.3,
        "{drawn:.1} pictures a second, and {nothing:.1} for one that prints nothing, at {:?}",
        at.iter().map(|it| it % 100_000).collect::<Vec<_>>()
    );
}

/// Every 23 seconds a light goes over the titles of all that work, for two of them. With another tab in front that was most of
/// what the window drew.
#[test]
fn where_the_system_plays_the_signs_the_light_over_titles_is_not_drawn_either() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 2, "wait\n");
    s.press("#new-tab");
    s.window.ui.blur();
    // The rows of the list have come to their places, and the system has the signs and the titles of both. On a busy computer
    // that is later, and the quarter of a second before it takes any would be counted here.
    let has = |lends: &Option<Lends>| lends.as_ref().unwrap().out.len();
    seen(&mut s, &mut lends, 2.0, false);
    let end = Instant::now() + std::time::Duration::from_secs(20);
    while has(&lends) < 4 {
        assert!(Instant::now() < end, "the system never had them: {}", has(&lends));
        seen(&mut s, &mut lends, 0.5, false);
    }
    s.jump((68_500.0 - s.now % 23_000.0) / 1000.0);
    let it = seen(&mut s, &mut lends, 3.0, true);
    println!("{:.1} pictures a second and woken {:.1} times, for {:.1?}", it.drawn, it.woke, it.why);
    // One picture in these three seconds may be the one with which a title goes to the system.
    let lights = it.why.get("the light over titles").copied().unwrap_or_default();
    // When Nova's face looks about is its own matter.
    assert!(lights < 0.7 && it.drawn - it.face <= 4.0, "{:.1}, for {:.1?}", it.drawn, it.why);
    assert!(it.woke - it.face <= 6.0, "woken {:.1} times a second for a light that the system has", it.woke);
}

/// While words come Nova draws 60 pictures a second for those, and the system would save it nothing. To know in each of them
/// what lies over which sign cost more than to paint the signs. Once the words rest the system has them again.
#[test]
fn while_words_come_nova_paints_the_signs_and_the_system_has_them_after_that() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    // By the clock of the pictures: the engine's words come in real time, and on a busy computer later than the pictures.
    const HEAD: &str = "So it begins.";
    hears(&mut s, [Body::Words { text: HEAD.into(), done: false }]);
    let thing = s.window.nova.desk.running()[0];
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let mut at = HEAD.len() as u64;
    let mut comes = |s: &mut Screen, lends: &mut Option<Lends>| {
        let text = " And some more words.".to_owned();
        let long = text.len() as u64;
        s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at, text }]);
        at += long;
        seen(s, lends, 0.1, false);
        !lends.as_ref().unwrap().out.is_empty()
    };
    for _ in 0..15 {
        comes(&mut s, &mut lends);
    }
    let words = s.says(".answer").len();
    let had = (0..20).filter(|_| comes(&mut s, &mut lends)).count();
    assert!(s.says(".answer").len() > words + 300, "words came all the time: {:?}", s.says(".answer"));
    assert_eq!(had, 0, "of 20 times that somebody looked the system had them");
    seen(&mut s, &mut lends, 3.0, false);
    assert!(lends.unwrap().out.len() >= 3, "the words rest");
}

/// Who does not work any more asks for no light, and nobody has to look at its title in each picture.
#[test]
fn a_title_is_looked_at_only_while_its_session_works() {
    let mut s = Screen::new();
    let _lends = played(&mut s);
    agents(&mut s, 1, "wait\n");
    let title = s.one(".session .name");
    assert!(s.window.ui.native_slot(title).is_some());
    s.press(".send.stops");
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".session.busy").is_empty());
    assert!(s.window.ui.native_slot(title).is_none(), "it rests");
}

/// Who saves power had 29 pictures a second of an agent at one long step, and who does not one or two.
#[test]
fn while_the_system_saves_power_it_plays_the_signs_as_well() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    s.window.rate.saves = true;
    agents(&mut s, 1, "wait\n");
    // As in the test above it: Nova's face and the light over the title have just been.
    seen(&mut s, &mut lends, 0.1, false);
    s.jump((48_200.0 - s.now % 23_000.0) / 1000.0);
    seen(&mut s, &mut lends, 2.0, false);
    let it = seen(&mut s, &mut lends, 4.0, true);
    assert!(it.drawn <= 1.6, "{:.1} pictures a second, for {:.1?}", it.drawn, it.why);
}

/// Over Remote Desktop every step that the system plays goes over the line, and there Nova knows how to send fewer.
#[test]
fn somebody_who_sees_nova_from_another_computer_gets_the_signs_that_nova_draws() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    let has = |lends: &Option<Lends>| !lends.as_ref().unwrap().out.is_empty();
    for far in [false, true, false] {
        s.window.rate.far = far;
        seen(&mut s, &mut lends, 1.0, false);
        // Before the system takes any the agent has begun, and that is by the clock on the wall.
        let end = Instant::now() + std::time::Duration::from_secs(20);
        while !far && !has(&lends) && Instant::now() < end {
            seen(&mut s, &mut lends, 0.5, false);
        }
        assert_eq!(has(&lends), !far, "seen from afar: {far}");
    }
}

/// `NOVA_PICTURES=<folder> cargo nextest run --run-ignored all -E 'test(what_the_window_draws_while_agents_work)'` writes the
/// table there. `NOVA_AGENTS=1,5,10`, `NOVA_SECONDS=12`, `NOVA_PLAYS=1`: with a system that plays the signs.
/// `NOVA_ONLY="words come"`: only what ends so.
#[test]
#[ignore = "a measurement"]
fn what_the_window_draws_while_agents_work() {
    let number = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let seconds: f64 = number("NOVA_SECONDS", "12").parse().unwrap();
    let mut table = "| Agents | Seen | Pictures a second | woken | only a sign or a light | the same as before | ms for one: worked out, drawn | drawn for |\n|---|---|---|---|---|---|---|---|\n".to_owned();
    for many in number("NOVA_AGENTS", "1,5,10").split(',').map(|it| it.parse::<usize>().unwrap()) {
        for (what, last) in [
            ("their talk in front, they go from step to step", ""),
            ("their talk in front, one step that goes on", "wait\n"),
            ("their talk in front, words come", "stream 600\n"),
        ]
        .into_iter()
        .filter(|it| it.0.ends_with(&number("NOVA_ONLY", "")))
        {
            let mut s = Screen::new();
            let mut lends = std::env::var_os("NOVA_PLAYS").map(|_| played(&mut s));
            agents(&mut s, many, last);
            let mut row = |s: &mut Screen, what: &str| {
                // Until it has settled.
                seen(s, &mut lends, 2.0, false);
                let it = seen(s, &mut lends, seconds, false);
                let why = if it.drawn > 0.0 { seen(s, &mut lends, seconds, true) } else { Seen::default() };
                let mut all: Vec<_> = why.why.iter().collect();
                all.sort_by(|a, b| b.1.total_cmp(a.1));
                let all: Vec<_> = all.iter().map(|(what, many)| format!("{what} {many:.1}")).collect();
                table += &format!(
                    "| {many} | {what} | {:.1} | {:.1} | {:.1} | {:.1} | {:.2}, {:.2} | {} |\n",
                    it.drawn,
                    it.woke,
                    why.played,
                    why.same,
                    it.works,
                    it.draws,
                    all.join(", ")
                );
                println!("{}", table.lines().last().unwrap());
            };
            row(&mut s, what);
            if !last.is_empty() {
                continue;
            }
            s.press("#new-tab");
            s.window.ui.blur();
            row(&mut s, "another tab in front");
            s.window.rate.covered = Some(|_| true);
            row(&mut s, "behind other windows");
            s.window.rate.covered = Some(|_| false);
            s.window.ui.set_occluded(true);
            row(&mut s, "put away");
        }
    }
    println!("{table}");
    notes("agents-at-work", &table);
}
