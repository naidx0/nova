//! What the window draws while agents work, and for what: how many pictures, which of them only move a sign or a light, and
//! what one costs the processor. It counts by the pictures themselves: whatever differs from the one before lies in some node,
//! and that says what it was drawn for.

use std::collections::BTreeMap;
use std::time::Instant;

use nova_model::{Body, Down};
use stencil_ui::gfx::Image;
use stencil_ui::{InputEvent, Modifiers, ScrollPhase};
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
    /// Milliseconds of the window's own thread, for one picture: what is worked out, and what drawing it takes.
    pub works: f64,
    pub draws: f64,
    pub why: BTreeMap<&'static str, f64>,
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
    let (from, begins) = (Instant::now(), s.now);
    let mut before = if looks { Some(s.image()) } else { None };
    let mut it = Seen::default();
    while s.now - begins < seconds * 1000.0 {
        let ahead = s.now + APART - begins - from.elapsed().as_secs_f64() * 1000.0;
        std::thread::sleep(std::time::Duration::from_secs_f64(ahead.max(0.0) / 1000.0));
        let used = thread_cpu_ms();
        it.woke += f64::from(s.window.ui.next_timer_due().is_some_and(|at| at <= s.now + APART));
        s.pictures.invalidate();
        s.goes_to_picture(s.now + APART);
        lends.iter_mut().for_each(|it| _ = it.looks(&mut s.window.ui));
        if !s.window.ui.needs_paint() || s.window.ui.occluded() {
            continue;
        }
        let worked = thread_cpu_ms();
        s.draw();
        it.draws += thread_cpu_ms() - worked;
        it.works += worked - used;
        it.drawn += 1.0;
        if let Some(was) = &mut before {
            let now = s.image();
            let why = differs(s, was, &now);
            if std::env::var_os("NOVA_EACH").is_some() {
                let what: Vec<_> = why.iter().map(|it| WHY[*it].0).collect();
                println!("{:.0} {what:?}", s.now - begins);
            }
            it.played += f64::from(!why.is_empty() && why.iter().all(|it| *it < PLAYED));
            it.same += f64::from(why.is_empty());
            for one in why {
                *it.why.entry(WHY[one].0).or_default() += 1.0;
            }
            *was = now;
        }
    }
    (it.works, it.draws) = (it.works / it.drawn.max(1.0), it.draws / it.drawn.max(1.0));
    let all = [&mut it.drawn, &mut it.woke, &mut it.played, &mut it.same].into_iter().chain(it.why.values_mut());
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

/// So many go from step to step, and in front one more does, under an answer that is longer than the window. `much`: how
/// long that is, and for how many half minutes they go.
pub fn agents_under_much(s: &mut Screen, others: usize, much: usize) {
    s.window.ui.set_viewport(1000.0, 500.0, 1.0);
    s.window.rate.screen = 60.0;
    let steps =
        |many: usize, long: usize| (0..many).map(|k| format!("read {k}.ts\nsleep {long}\n")).collect::<String>();
    for n in 0..others {
        s.say(&format!("say Begun {n}.\n{}wait", steps(12 * much, 2600)));
        s.until("it works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    s.say(&(0..24 * much).map(|n| format!("say Line {n} is not as the one before.\n")).collect::<String>());
    s.until("all is said", |s| {
        s.window.nova.desk.running().len() == others && s.text().contains(&format!("Line {} ", 24 * much - 1))
    });
    s.say(&format!("{}wait", steps(24 * much, 1200)));
    s.until("all at work", |s| s.window.nova.desk.running().len() == others + 1);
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

/// To give signs to the system the one who shows the pictures waits, a refresh or more. Somebody who scrolls at that moment
/// would see it.
#[test]
fn while_somebody_scrolls_no_sign_goes_to_the_system() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents_under_much(&mut s, 4, 1);
    let has = |lends: &Option<Lends>| !lends.as_ref().unwrap().out.is_empty();
    let begins = Instant::now();
    while !has(&lends) {
        assert!(begins.elapsed().as_secs() < 20, "the system never got any");
        seen(&mut s, &mut lends, 0.1, false);
    }
    // With each step the signs of the talk are others, and come back for that.
    let (mut went, mut came, mut nth) = (0, 0, 0);
    let begins = Instant::now();
    while came == 0 || begins.elapsed().as_secs() < 6 {
        assert!(begins.elapsed().as_secs() < 30, "it goes from step to step");
        let had = has(&lends);
        turns_the_wheel(&mut s, nth);
        nth += 1;
        seen(&mut s, &mut lends, 0.016, false);
        went += usize::from(!had && has(&lends));
        came += usize::from(had && !has(&lends));
    }
    assert_eq!(went, 0, "so often signs went to the system while somebody scrolled");
    let rests = Instant::now();
    while !has(&lends) {
        assert!(rests.elapsed().as_secs() < 20, "the hand rests, and the system never got them again");
        seen(&mut s, &mut lends, 0.1, false);
    }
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

/// Every 23 seconds a light goes over the titles of all that work, for two of them. With another tab in front that was most of
/// what the window drew.
#[test]
fn where_the_system_plays_the_signs_the_light_over_titles_is_not_drawn_either() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 2, "wait\n");
    s.press("#new-tab");
    s.window.ui.blur();
    // The rows of the list have come to their places.
    seen(&mut s, &mut lends, 2.0, false);
    s.jump((68_500.0 - s.now % 23_000.0) / 1000.0);
    let it = seen(&mut s, &mut lends, 3.0, true);
    println!("{:.1} pictures a second and woken {:.1} times, for {:.1?}", it.drawn, it.woke, it.why);
    // One picture in these three seconds may be the one with which a title goes to the system.
    let lights = it.why.get("the light over titles").copied().unwrap_or_default();
    assert!(lights < 0.7 && it.drawn <= 4.0, "{:.1}, for {:.1?}", it.drawn, it.why);
    assert!(it.woke <= 6.0, "woken {:.1} times a second for a light that the system has", it.woke);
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

/// Over Remote Desktop every step that the system plays goes over the line, and there Nova knows how to send fewer.
#[test]
fn somebody_who_sees_nova_from_another_computer_gets_the_signs_that_nova_draws() {
    let mut s = Screen::new();
    let mut lends = Some(played(&mut s));
    agents(&mut s, 1, "wait\n");
    for far in [false, true, false] {
        s.window.rate.far = far;
        seen(&mut s, &mut lends, 1.0, false);
        assert_eq!(lends.as_ref().unwrap().out.is_empty(), far, "seen from afar: {far}");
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
