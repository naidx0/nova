use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::{Fact, Out, View, load_words};
use nova_model::health::{By, Load, Span, Takes, Used};
use nova_model::{Down, Get, Got, Up};
use stencil_effects::glyph::DocumentGlyphEffects;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};
use stencil_window::Doc;

use super::{Busy, Foot, looks_with};
use crate::areas::Area;
use crate::devices::tests::{joined, screen};
use crate::nova::WALL;
use crate::press;
use crate::tests::Screen;

/// How often another computer said how busy it is, in so many real seconds.
fn came(s: &mut Screen, seconds: u64) -> usize {
    let before = s.window.nova.see::<Busy>().came;
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        s.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    s.window.nova.see::<Busy>().came - before
}

/// A second computer with the talk of the first in front, and the road between them.
fn beside() -> (Screen, Screen, String) {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    a.say("say Written on the desk");
    a.until("the answer", |s| s.says(".answer").contains("Written on the desk"));
    let thing = a.window.nova.here().unwrap();
    let (mut b, road) = joined(&mut a, &book);
    b.until("its list", |s| s.window.nova.desk.thing(thing).is_some());
    assert_eq!(came(&mut b, 3), 0, "its talk is not in front");
    b.window.nova.act(|d| d.go(View::Thing(thing)));
    b.until("its number", |s| s.window.nova.see::<Busy>().of(&road).is_some());
    (a, b, road)
}

/// It stops, though one can be on its way already.
fn stops(s: &mut Screen, seconds: u64, why: &str) {
    came(s, 1);
    assert_eq!(came(s, seconds), 0, "{why}");
}

#[test]
fn another_computer_says_how_busy_it_is_at_most_every_two_seconds_and_nothing_to_a_hidden_window() {
    let (_a, mut b, road) = beside();
    let times = came(&mut b, 5);
    assert!((2..=3).contains(&times), "{times} times in 5 seconds");
    let says = load_words(b.window.nova.see::<Busy>().of(&road).unwrap());
    assert_eq!(
        [b.heard("#says-processor"), b.heard("#says-memory")],
        [format!("Processor {}", says[0]), format!("{} of memory in use", says[1])]
    );
    assert_eq!(b.heard(".says-computers"), "Runs on Desk");
    b.window.rate.covered = Some(|_| true);
    stops(&mut b, 10, "others lie over the window");
    b.window.rate.covered = Some(|_| false);
    assert!(came(&mut b, 5) >= 2, "it is seen again");
}

/// It waits as long as Windows wants, so the one who draws only takes what came of it.
#[test]
fn the_first_look_at_this_computer_is_made_by_nobody_who_draws() {
    static BY: Mutex<Vec<ThreadId>> = Mutex::new(vec![]);
    let me = std::thread::current().id();
    let mut look = looks_with(|_| {
        BY.lock().unwrap().push(std::thread::current().id());
        Some(Load { busy: 0.2, cores: 8, used: 8.0, all: 16.0, net: [0.0; 2], disk: None })
    });
    let until = Instant::now() + Duration::from_secs(20);
    while look().is_none() {
        assert!(Instant::now() < until, "no number came");
        std::thread::sleep(Duration::from_millis(1));
    }
    let by = BY.lock().unwrap().clone();
    assert!(by.len() == 2 && by[0] != me && by[1] == me, "{by:?}, and {me:?} draws");
}

/// Then it gets no pictures any more, and only what arrives wakes it.
#[test]
fn a_window_that_is_made_small_asks_no_other_computer_how_busy_it_is() {
    let (_a, mut b, _) = beside();
    b.window.rate.covered = Some(|_| true);
    std::thread::sleep(Duration::from_millis(2500));
    b.window.refresh();
    assert_eq!(b.window.nova.see::<Busy>().from, None, "nobody sees it");
    b.window.rate.covered = Some(|_| false);
    assert!(came(&mut b, 5) >= 1, "it is there again");
}

#[test]
fn another_computer_is_silent_when_the_line_shows_none_of_its_numbers() {
    let (_a, mut b, road) = beside();
    let thing = b.window.nova.here().unwrap();
    // What is in the line then is about this computer.
    b.window.nova.act(|d| d.go(View::Control));
    stops(&mut b, 5, "the Inbox is in front");
    b.window.nova.act(|d| d.go(View::Thing(thing)));
    assert!(came(&mut b, 5) >= 1, "its talk is in front again");
    for fact in [Fact::Processor, Fact::Memory, Fact::Disk, Fact::Network] {
        if b.window.nova.desk.says(fact) {
            b.window.nova.act(|d| d.say_or_not(fact));
        }
    }
    stops(&mut b, 5, "the person wants none of these numbers");
    // Whoever opens the sheet wants to know after all, and it says how many processors that one has.
    b.press(".says-computers");
    assert!(came(&mut b, 5) >= 1, "the sheet is open");
    let cores = b.window.nova.see::<Busy>().of(&road).unwrap().cores;
    assert!(b.says(".foot-more").contains(&format!("{cores} cores")), "{}", b.says(".foot-more"));
}

/// Goes from one look to the next, as the window does. After how many seconds there is a number, and when it looks again.
fn looks(says: impl FnMut() -> Option<Load> + 'static) -> (Option<f64>, f64) {
    let mut s = Screen::new();
    s.window.nova.my::<Busy>().all.clear();
    let (from, mut looks) = (s.window.nova.clock, 0);
    let mut foot = Foot::new(s.one("#foot"));
    foot.look = Box::new(says);
    foot.next = from;
    loop {
        let next = foot.beat(&mut s.window.ui, &s.window.nova).expect("the line says how busy it is");
        press::take(&mut s.window.ui).into_iter().for_each(|job| job(&mut s.window.nova));
        let after = s.window.nova.clock - from;
        looks += 1;
        if !s.window.nova.see::<Busy>().all.is_empty() || looks == 50 {
            return ((looks < 50).then_some(after), next - s.window.nova.clock);
        }
        s.window.nova.clock = next;
    }
}

/// The system counts in steps: two looks can fall into the same one, and the second has no number then, either.
#[test]
fn a_look_without_a_number_is_made_again_soon_and_not_for_ever() {
    let mut left = 4;
    let (after, _) = looks(move || {
        left -= 1;
        (left < 0).then_some(Load { busy: 0.5, cores: 8, used: 4.0, all: 16.0, net: [0.0; 2], disk: None })
    });
    assert!(after.is_some_and(|after| after <= 1.5), "a number only after {after:?} s");
    let (never, next) = looks(|| None);
    assert!(never.is_none() && next >= 4.0, "a system that says nothing is asked again after {next} s");
}

#[test]
fn the_line_says_how_busy_the_computer_is_and_a_press_says_more() {
    let mut s = Screen::new();
    s.until("the computer was looked at twice", |s| !s.all("#says-memory").is_empty());
    assert_eq!((&*s.says("#says-memory"), &*s.heard("#says-memory")), ("", "8.0 GB of memory in use"));
    s.press("#says-memory");
    assert!(s.says(".foot-more").contains("8.0 GB of 16 GB"), "{}", s.says(".foot-more"));
    assert!(s.all("[id^=shows-]").is_empty(), "what the line shows is chosen in one place");
    s.press("#says-processor");
    assert!(s.says(".foot-more").contains("8 cores"), "another number, the same sheet");
    s.press("#says-processor");
    s.run(200.0);
    assert!(s.all(".foot-more").is_empty(), "the same press again closes it");
}

/// "If I want to hover it I don't want to click it. I want it to have a nice tooltip that breaks it down."
#[test]
fn the_pointer_on_a_number_says_what_it_is_made_of_and_the_next_one_at_once() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("its numbers", |s| {
        !s.all("#says-disk").is_empty()
            && !s.all("#says-plan-pretend").is_empty()
            && s.window.nova.desk.running().is_empty()
    });
    let on = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.over(it);
    };
    on(&mut s, "#says-processor");
    s.run(150.0);
    assert!(s.all(".foot-card").is_empty(), "not while it only passes");
    s.run(100.0);
    s.until("who takes it", |s| s.says(".foot-card").contains("Photos"));
    assert_eq!(s.each(".foot-card p"), ["Processor20%", "Photos8%", "Web pages4%", "Music2%"]);
    assert_eq!(s.all(".foot-card .plot").len(), 1);
    let (card, number) = (s.rect(s.one(".foot-card")), s.rect(s.one("#says-processor")));
    assert!(
        card[1] + card[3] <= number[1] && card[0] >= 0.0 && card[0] + card[2] <= s.window.ui.viewport.w,
        "{card:?} over {number:?}"
    );
    // The next one does not wait.
    let foot = |s: &Screen| {
        let glass = s.window.ui.rect_now(s.one(".foot-card .foot-glass")).raw();
        glass.y + glass.h
    };
    let stands = foot(&s);
    on(&mut s, "#says-memory");
    s.run(48.0);
    // What was there goes the way of the pointer while the next comes, and the glass keeps its foot.
    let at = |s: &Screen, what: &str| s.window.ui.rect_now(s.one(what)).raw().x;
    assert!(at(&s, ".foot-body.bye") < at(&s, ".foot-body:not(.bye)"));
    assert!((foot(&s) - stands).abs() < 1.5, "{} from {stands}", foot(&s));
    let says = s.says(".foot-body:not(.bye)");
    assert!(says.starts_with("Memory8.0 GB of 16 GB"), "{says}");
    assert_eq!(s.each(".foot-body:not(.bye) p")[1..], ["Nova210 MB", "Web pages640 MB", "Everything else7.2 GB"]);
    s.run(250.0);
    assert!(s.all(".foot-body.bye").is_empty());
    on(&mut s, "#says-plan-pretend");
    s.run(48.0);
    let plan = s.each(".foot-body:not(.bye) p");
    assert!(plan[1].starts_with("5 hoursnew in 1 h 4") && plan[1].ends_with("34%") && plan.len() == 2, "{plan:?}");
    on(&mut s, "#says-disk");
    s.until("its folders", |s| s.says(".foot-body:not(.bye)").contains("Sessions and files"));
    assert!(s.says(".foot-body:not(.bye)").starts_with("Free212 GB of 494 GB"));
    // It goes with the pointer, and a press takes it away for good.
    s.over_nothing();
    s.run(48.0);
    assert!(s.all(".foot-card:not(.bye)").is_empty());
    s.press("#says-memory");
    s.run(500.0);
    assert_eq!((s.all(".foot-card").len(), s.all(".foot-more").len()), (0, 1));
}

/// "Kind of like our own activity monitor area where we break it down very nicely."
#[test]
fn a_press_opens_the_activity_with_a_tab_for_each_number_and_what_is_novas_first() {
    let mut s = Screen::new();
    s.window.nova.desk.say_or_not(Fact::Network);
    s.say("used 300 34 108\nserve ping -n 60 127.0.0.1\nsay There");
    s.until("its numbers", |s| {
        !s.all("#says-disk").is_empty()
            && !s.all("#says-plan-pretend").is_empty()
            && s.window.nova.desk.running().is_empty()
    });
    let runs = |s: &mut Screen| s.each("#activity .foot-run");
    s.press("#says-processor");
    s.until("who takes it", |s| !s.all("#activity .foot-run").is_empty());
    assert_eq!(runs(&mut s), ["Web pages4%", "Nova1%", "Other programs10%"]);
    assert!(s.says("#activity").starts_with("Processor20% of 8 cores"), "{}", s.says("#activity"));
    let others = s.all("#activity button.foot-run").pop().unwrap();
    s.press_with(others, PointerButton::Primary);
    s.run(100.0);
    assert_eq!(runs(&mut s)[3..], ["Photos8%", "Music2%", "Clock0%"]);
    assert!(s.all("#activity [aria-label^=Stop]").is_empty(), "nothing of others can be ended");
    // What the folders take comes a moment after the first look at them. The sheet has room for all kinds until then and gets
    // lower once more, which on a slow computer was still on its way when the ways below were over.
    s.press("#activity-disk");
    s.until("what the folders take", |s| s.says(".foot-in:not(.bye)").contains(" MB"));
    s.press("#activity-processor");
    s.run(400.0);
    // Another number leads to its tab, and the same one closes it. The tabs stay where they are, and what stands over them
    // goes the way of their plate, by key as by press.
    for (by_key, to, sign) in [(false, "disk", 1.0), (true, "memory", -1.0)] {
        if by_key {
            let tab = s.one("#activity-disk");
            s.window.ui.focus(tab);
            s.key(Key::Left, Modifiers::default());
            s.key(Key::Enter, Modifiers::default());
        } else {
            s.press(&format!("#activity-{to}"));
        }
        s.run(32.0);
        let at = |s: &Screen, what: &str| s.window.ui.rect_now(s.one(what)).raw();
        let (goes, comes) = (at(&s, ".foot-in.bye"), at(&s, ".foot-in:not(.bye)"));
        assert!(sign * comes.x > sign * goes.x, "{to}: {comes:?} comes after {goes:?}");
        let glass = at(&s, ".foot-glass");
        let mut way = vec![glass];
        for _ in 0..12 {
            s.run(16.0);
            way.push(at(&s, ".foot-glass"));
        }
        assert!(s.all(".foot-in.bye").is_empty());
        let (sheet, rests) = (at(&s, ".foot-all"), at(&s, ".foot-glass"));
        assert!((rests.h - sheet.h).abs() < 1.0 && (rests.y - sheet.y).abs() < 1.0, "{rests:?} under {sheet:?}");
        assert!((glass.h - rests.h).abs() > 1.0, "it is still on its way: {glass:?} to {rests:?}");
        let foot = rests.y + rests.h;
        assert!(way.iter().all(|it| (it.y + it.h - foot).abs() < 1.5), "{to}: its foot stays at {foot}: {way:#?}");
    }
    // From one number at the foot to the next the glass goes there with its words, and does not jump.
    let left = |s: &Screen, what: &str| s.window.ui.rect_now(s.one(what)).raw().x;
    let from = left(&s, ".foot-glass");
    s.press("#says-network");
    s.run(32.0);
    let (glass, words) = (left(&s, ".foot-glass"), left(&s, ".foot-all"));
    s.run(200.0);
    let to = left(&s, ".foot-glass");
    assert!((from - to).abs() > 4.0, "the numbers stand apart: {from} {to}");
    assert!((glass - from) * (glass - to) < 0.0, "on its way from {from} to {to}: {glass}");
    assert!((glass - words).abs() < 1.5, "the words go with it: {words} {glass}");
    s.press("#activity-processor");
    s.run(200.0);
    let tabs = s.rect(s.one("#activity-memory"));
    s.window.nova.act(|d| d.say_or_not(Fact::Network));
    s.press("#activity-network");
    s.run(200.0);
    assert_eq!(s.rect(s.one("#activity-memory")), tabs);
    let lit = |s: &mut Screen| s.each("#foot-says [aria-expanded=true]").len();
    assert_eq!(lit(&mut s), 0, "the line does not show the network");
    s.press("#activity-disk");
    s.run(200.0);
    assert_eq!((lit(&mut s), s.all("#says-disk[aria-expanded=true]").len()), (1, 1), "the line says which one is open");
    s.press("#says-plan-pretend");
    s.until("only the limit", |s| s.says("#activity").contains("34% used"));
    assert!(s.all(".foot-spent, .foot-tokens").is_empty());
    s.press("#says-plan-pretend");
    s.run(300.0);
    assert!(s.all("#activity").is_empty() && lit(&mut s) == 0);
}

/// The engine says that this session works with a server of its own.
fn busy_with(s: &mut Screen, thing: nova_model::ThingId, job: nova_model::JobId) {
    use nova_model::{
        Down, Got, Job, JobKind, JobState,
        health::{By, Takes},
    };
    let one = Job {
        id: job,
        thing,
        kind: JobKind::Server,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: None,
        ports: vec![],
        since: 1,
        state: JobState::Runs,
        settled: false,
    };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Jobs(vec![one]));
        d.ask_takes(nova_desk::HERE, false);
    });
    let takes = |by, size| Takes { by, busy: size / 10.0, size };
    let all = vec![takes(By::Session(thing), 0.5), takes(By::Job { thing, job }, 1.5), takes(By::Nova, 0.25)];
    for id in s.window.nova.desk.asks_for_takes() {
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Got { id, got: Ok(Got::Takes(all.clone())) }));
    }
    s.run(16.0);
}

/// A session leads to itself, and what runs for it can be stopped there.
#[test]
fn a_session_in_the_activity_opens_and_what_it_runs_is_stopped() {
    use nova_model::JobId;
    let mut s = Screen::new();
    s.say("say There");
    s.until("it rests", |s| {
        !s.all("#says-memory").is_empty() && !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty()
    });
    let (thing, job) = (s.window.nova.here().unwrap(), JobId::new());
    s.window.nova.act(|d| d.go(View::Usage));
    s.press("#says-memory");
    s.until("the engine said it", |s| !s.all("#activity .foot-run").is_empty());
    let says = |s: &mut Screen| busy_with(s, thing, job);
    says(&mut s);
    let runs = s.each("#activity .foot-run");
    assert!(runs[0].ends_with("2.0 GB") && runs[1] == "npm run dev1.5 GB" && runs[2] == "Nova256 MB", "{runs:?}");
    s.press("#activity [aria-label^='Stop npm']");
    s.until("the engine heard it", |s| s.text().contains("does not run here any more"));
    assert_eq!(s.all("#activity").len(), 1, "who stops one may want to stop another");
    // While it works it can be stopped with one press, and one leads there.
    s.press("#says-memory");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(300.0);
    s.press(&format!("#paper-{thing}"));
    s.say("hold");
    s.until("it works", |s| s.window.nova.desk.running().contains(&thing));
    s.window.nova.act(|d| d.go(View::Usage));
    s.press("#says-memory");
    says(&mut s);
    s.press("#activity .foot-with [aria-label^=Stop]");
    s.until("it stopped", |s| s.window.nova.desk.running().is_empty());
    says(&mut s);
    assert!(s.all("#activity .foot-with [aria-label^=Stop]").is_empty(), "there is nothing to stop");
    s.press("#activity button.foot-run");
    s.run(300.0);
    assert_eq!((s.window.nova.desk.front(), s.all("#activity").len()), (View::Thing(thing), 0));
}

/// The bar of a session that could be stopped stood 36 further left than the others.
#[test]
fn all_bars_and_numbers_stand_under_each_other_and_a_stop_comes_with_the_pointer() {
    use nova_model::JobId;
    use stencil_ui::css::Property;
    let mut s = Screen::new();
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty() && !s.all("#says-memory").is_empty());
    let thing = s.window.nova.here().unwrap();
    s.press("#says-memory");
    for wide in [860.0, 1440.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        busy_with(&mut s, thing, JobId::new());
        s.over_nothing();
        s.run(100.0);
        assert_eq!(s.all("#activity [aria-label^=Stop]").len(), 2, "the session and its server");
        let bars: Vec<_> = s.all("#activity .foot-share").into_iter().map(|it| s.rect(it)).collect();
        assert!(bars.len() == 2 && bars[0][0] == bars[1][0] && bars[0][2] == bars[1][2], "{wide}: {bars:?}");
        let ends: Vec<_> = s.all("#activity .foot-run > b").into_iter().map(|it| s.rect(it)).collect();
        let end = |it: &[f32; 4]| it[0] + it[2];
        assert!(ends.len() == 3 && ends.iter().all(|it| (end(it) - end(&ends[0])).abs() < 0.6), "{wide}: {ends:?}");
        let seen = |s: &Screen| {
            let all = s.all("#activity [aria-label^=Stop]").into_iter();
            all.map(|it| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(&s), [0.0, 0.0]);
        let row = s.all("#activity button.foot-run")[0];
        s.over(row);
        s.run(100.0);
        assert_eq!(seen(&s), [1.0, 0.0]);
    }
}

/// What takes most changes every two seconds. A press or a key that was meant for one row never stops the next one.
#[test]
fn a_stop_stays_with_its_command_when_another_one_takes_more() {
    use nova_model::{
        Down, Got, JobId,
        health::{By, Takes},
    };
    let mut s = Screen::new();
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty() && !s.all("#says-memory").is_empty());
    let (thing, jobs) = (s.window.nova.here().unwrap(), [JobId::new(), JobId::new()]);
    s.press("#says-memory");
    let says = |s: &mut Screen, sizes: [f32; 2]| {
        s.window.nova.act(|d| d.ask_takes(nova_desk::HERE, false));
        let one = |n: usize| Takes { by: By::Job { thing, job: jobs[n] }, busy: 0.1, size: sizes[n] };
        for id in s.window.nova.desk.asks_for_takes() {
            s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Got { id, got: Ok(Got::Takes(vec![one(0), one(1)])) }));
        }
        s.run(32.0);
    };
    says(&mut s, [2.0, 1.0]);
    let stops = s.all("#activity .foot-inner [aria-label^=Stop]");
    assert_eq!(stops.len(), 2);
    s.window.ui.focus(stops[0]);
    says(&mut s, [1.0, 2.0]);
    let now = s.all("#activity .foot-inner [aria-label^=Stop]");
    assert_eq!(s.each("#activity .foot-inner > b"), ["2.0 GB", "1.0 GB"], "the other one takes more");
    assert_eq!((now[1], s.window.ui.focused()), (stops[0], Some(stops[0])), "it went along with its command");
}

/// Names that no sheet has the room for, sixty commands and a plan that is all used: nothing leaves the sheet, and the sheet
/// does not leave the window.
#[test]
fn the_sheets_hold_with_nothing_and_with_very_many() {
    use nova_model::{
        Down, Got, Job, JobId, JobKind, JobState,
        health::{By, Takes},
    };
    let long = "a-command-that-somebody-gave-very-many-words-so-that-no-sheet-has-the-room-for-all-of-them --with=more";
    let mut s = Screen::new();
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty() && !s.all("#says-memory").is_empty());
    let thing = s.window.nova.here().unwrap();
    let now = crate::nova::now();
    let span =
        |minutes, percent| Span { minutes: Some(minutes), model: String::new(), percent, until: Some(now + 60_000) };
    let plan = |plan: &str| Used {
        agent: "claude".into(),
        at: now,
        spans: vec![span(300, 0), span(10_080, 100)],
        plan: plan.into(),
        ..Used::default()
    };
    let jobs: Vec<_> = (0..60)
        .map(|n| Job {
            id: JobId::new(),
            thing,
            kind: JobKind::Server,
            words: format!("{n} {long}"),
            folder: String::new(),
            call: None,
            terminal: None,
            ports: vec![],
            since: 1,
            state: JobState::Runs,
            settled: false,
        })
        .collect();
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Jobs(jobs.clone()));
        d.hear(nova_desk::HERE, Down::Plans(vec![plan("max")]));
    });
    s.press("#says-memory");
    for (much, all) in [
        ("none", vec![]),
        (
            "many",
            jobs.iter()
                .map(|it| By::Job { thing, job: it.id })
                .chain([By::Session(thing), By::Nova, By::Other(long.into()), By::Other(String::new())])
                .map(|by| Takes { by, busy: 1.0, size: 1023.9 })
                .collect(),
        ),
    ] {
        for (w, h) in [(860.0, 480.0), (860.0, 900.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(w, h, 1.0);
            for tab in ["processor", "memory", "disk", "network", "plans"] {
                s.press(&format!("#activity-{tab}"));
                s.window.nova.act(|d| d.ask_takes(nova_desk::HERE, false));
                for id in s.window.nova.desk.asks_for_takes() {
                    let all = all.clone();
                    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Got { id, got: Ok(Got::Takes(all)) }));
                }
                s.run(200.0);
                let sheet = s.rect(s.one(".foot-all"));
                assert!(sheet[1] >= 0.0 && sheet[1] + sheet[3] <= h, "{tab}, {much}, {w} by {h}: {sheet:?}");
                for it in s.all("#activity .foot-run, #activity .foot-run > *, #activity h3 > *, #activity .foot-meter")
                {
                    let it = s.rect(it);
                    let within = it[0] >= sheet[0] && it[0] + it[2] <= sheet[0] + sheet[2] + 0.6;
                    assert!(within, "{tab}, {much}, {w} by {h}: {it:?} in {sheet:?}");
                }
                if h > 500.0 && (tab == "memory" || tab == "plans") {
                    s.shot(&format!("holds-{much}-{tab}-{w}"));
                }
            }
        }
    }
}

/// "One press to clear what is safe to clear, with what it frees."
#[test]
fn the_disk_says_what_there_is_to_clear_and_one_press_clears_it() {
    let files = ["previews/ab12/state.glb", "previews/both/one-0.png", "small/ab"];
    let mut s = Screen::with(|data| {
        for file in files {
            std::fs::create_dir_all(data.join(file).parent().unwrap()).unwrap();
            std::fs::write(data.join(file), vec![0; 40_000_000]).unwrap();
        }
    });
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    s.press("#says-disk");
    s.until("what lies there", |s| !s.all("#clears").is_empty());
    assert_eq!(s.says("#clears"), "Clear previews, 40 MB");
    s.press("#clears");
    s.until("it is gone", |s| s.all("#clears").is_empty() && !s.folder().join(files[0]).exists());
    assert_eq!(files.map(|it| s.folder().join(it).exists()), [false, true, true]);
    s.until("counted anew", |s| !s.says("#activity").contains("Previews"));
    // The two that stay, and Nova's own store, which has another size with everything that it learns to keep.
    let says = s.says("#activity");
    let left = says.split("Sessions and files").nth(1).and_then(|it| it.split(" MB").next()?.parse::<u32>().ok());
    assert!(left.is_some_and(|it| (80..=82).contains(&it)), "{says}");
}

/// From the second start on it is as high in its first picture as when the computer has answered.
#[test]
fn the_card_of_the_disk_keeps_the_height_that_it_had() {
    let mut s = Screen::with(|data| {
        for file in ["copies/one", "previews/ab12/state.glb"] {
            std::fs::create_dir_all(data.join(file).parent().unwrap()).unwrap();
            std::fs::write(data.join(file), vec![0; 40_000_000]).unwrap();
        }
    });
    let looks = |s: &mut Screen| {
        let number = s.one("#says-disk");
        s.over(number);
        s.until("the card", |s| !s.all(".foot-card").is_empty());
    };
    let high = |s: &Screen| s.window.ui.box_size(s.one(".foot-card")).h;
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    looks(&mut s);
    s.until("its numbers", |s| s.says(".foot-card").contains("40 MB"));
    let (first, own) = (high(&s), s.says(".foot-card").contains("Sessions and files"));
    s.run(300.0);
    let mut s = s.again();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    // The question does not reach the computer: a small folder is counted before the card is there.
    let held = s.window.nova.act(|d| {
        d.ask_takes(nova_desk::HERE, true);
        d.take().into_iter().find_map(|it| match it {
            Out::Say { up: Up::Get { id, get: Get::Takes { disk: true } }, .. } => Some(id),
            _ => None,
        })
    });
    looks(&mut s);
    s.run(300.0);
    assert!(!s.says(".foot-card").contains("40 MB"), "nobody answered yet: {}", s.says(".foot-card"));
    let before = high(&s);
    let takes = |by, size| Takes { by, busy: 0.0, size };
    let mut all = vec![takes(By::Copies, 0.04), takes(By::Previews, 0.04)];
    // Its own store is said only from half a megabyte on.
    all.extend(own.then(|| takes(By::Nova, 0.001)));
    let id = held.expect("the question");
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Got { id, got: Ok(Got::Takes(all)) }));
    s.run(300.0);
    assert!(s.says(".foot-card").contains("40 MB"), "{}", s.says(".foot-card"));
    assert_eq!([before, high(&s)], [first; 2], "{}", s.says(".foot-card"));
}

/// The names of what else runs on a computer stay on its own screen.
#[test]
fn the_activity_of_another_computer_names_no_other_program() {
    let (_a, mut b, _) = beside();
    b.press("#says-memory");
    b.until("who takes it", |s| !s.all("#activity .foot-run").is_empty());
    let runs = b.each("#activity .foot-run");
    assert!(
        runs.last().unwrap().starts_with("Other programs") && runs.iter().any(|it| it.starts_with("Nova")),
        "{runs:?}"
    );
    assert!(b.all("#activity button.foot-run").is_empty() && !b.text().contains("Photos"), "{}", b.text());
}

/// Whoever has no pointer reaches it with Tab.
#[test]
fn a_number_that_the_keyboard_is_on_says_the_same() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    let number = s.one("#says-memory");
    s.window.ui.focus(number);
    s.key(Key::Tab, Modifiers::default());
    s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
    s.run(300.0);
    assert!(s.says(".foot-card").starts_with("Memory"), "{:?}", s.says(".foot-card"));
    s.key(Key::Tab, Modifiers::default());
    s.run(300.0);
    assert!(!s.says(".foot-card").starts_with("Memory"));
}

/// At rest nothing of it may cost anything.
#[test]
fn programs_are_asked_for_only_while_somebody_looks_at_them() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    let next = |s: &mut Screen, foot: &mut Foot| foot.asks(&mut s.window.ui, &s.window.nova);
    let mut foot = Foot::new(s.one("#foot"));
    assert_eq!(next(&mut s, &mut foot), None, "nobody looks");
    let it = s.one("#says-processor");
    s.over(it);
    s.run(300.0);
    let clock = s.window.nova.clock;
    assert_eq!(next(&mut s, &mut foot), Some(clock + super::EVERY));
    s.window.nova.unseen = true;
    assert_eq!(next(&mut s, &mut foot), None, "nobody sees the window");
    s.window.nova.unseen = false;
    let it = s.one("#says-disk");
    s.over(it);
    s.run(48.0);
    assert_eq!(next(&mut s, &mut foot), None, "folders are asked once");
    assert!(foot.takes.is_some());
    s.over_nothing();
    s.run(48.0);
    assert_eq!((next(&mut s, &mut foot), foot.takes), (None, None));
    // The same with the large one, which stays without a pointer.
    s.press("#says-memory");
    s.over_nothing();
    s.run(300.0);
    let clock = s.window.nova.clock;
    assert_eq!(next(&mut s, &mut foot), Some(clock + super::EVERY));
    s.window.nova.unseen = true;
    assert_eq!(next(&mut s, &mut foot), None, "nobody sees the window");
    s.window.nova.unseen = false;
    s.press("#activity-plans");
    s.run(48.0);
    assert_eq!(next(&mut s, &mut foot), None, "plans are no programs");
}

#[test]
fn the_activity_shows_recent_cpu_and_memory_ranges_without_extra_samples() {
    let mut s = Screen::new();
    s.until("the meter", |s| !s.all("#says-memory").is_empty());
    let clock = s.window.nova.clock;
    let busy = s.window.nova.see::<Busy>();
    busy.past.take();
    for n in 0..=30 {
        let high = (8..15).contains(&n);
        let load = Load {
            busy: if high { 0.75 } else { 0.2 },
            cores: 8,
            used: if high { 10.0 } else { 8.0 },
            all: 16.0,
            net: [0.0; 2],
            disk: None,
        };
        // Who takes it was asked only at the end of that time.
        let ours = (n > 20).then_some([0.15, 2.5]);
        busy.note(nova_desk::HERE, clock - 300.0 + f64::from(n) * 10.0, load, ours);
    }
    for (fact, much, peak, ours, gone, beside) in [
        // 1.3 of its own and 4.3 of its web pages, each of which stands rounded in the list below.
        ("processor", "20% of 8 cores", "75%", "15%", "80% idle", &["Nova and its agents6%", "Highest75%"][..]),
        // The highest one is read from the line, below.
        ("memory", "8.0 GB of 16 GB", "10 GB", "2.5 GB", "8.0 GB free", &["Nova210 MB", "Web pages640 MB"]),
    ] {
        s.press(&format!("#says-{fact}"));
        s.run(400.0);
        s.until("the process breakdown", |s| !s.all("#activity .foot-run").is_empty());
        s.run(180.);
        assert_eq!(s.all("#activity .foot-share").len(), 3);
        s.shot(&format!("monitor-{fact}"));
        assert_eq!(s.all("#activity .plot").len(), 1);
        assert_eq!(s.all("#activity .plot-ink:not(.was) .plot-line:not(.part)").len(), 1);
        assert_eq!(s.all("#activity .plot-ink:not(.was) .plot-line.part").len(), 1, "what Nova took of it");
        let says = s.says("#activity .foot-now");
        assert!(says.contains(much), "{fact}: {says}");
        assert_eq!(
            s.each("#activity .foot-now dl > div"),
            beside,
            "how much memory Nova takes is three numbers and not one"
        );
        assert!(!says.contains(gone), "that follows from what is there: {says}");
        // The pointer reads it, and what nobody asked for then is not there.
        let [x, y, w, h] = s.rect(s.one("#activity .plot-field"));
        let mut at = |part: f32| {
            let (pointer, mods) = (Pointer::default(), Modifiers::default());
            s.does(InputEvent::PointerMove { x: x + w * part, y: y + h / 2.0, pointer, mods });
            s.run(200.0);
            (s.says(".plot-when"), s.says(".plot-says"), s.each(".plot-part"))
        };
        // The engine says a new number every two seconds, and all others are older by so much then.
        let (when, says, parts) = at(1.0 / 3.0);
        assert!(when.starts_with("3 min 2") && when.ends_with(" s ago"), "{when}");
        assert_eq!((&*says, parts), (peak, vec![]));
        let (when, says, parts) = at(0.9);
        assert!(["30 s ago", "31 s ago", "32 s ago", "33 s ago", "34 s ago"].contains(&&*when), "{when}");
        assert_eq!((&*says, parts), (much.split(" of ").next().unwrap(), vec![format!("Nova and its agents{ours}")]));
        let mut left = |what: &str| s.all(what).into_iter().map(|it| s.rect(it)[0]).collect::<Vec<_>>();
        let (part, when) = (left(".plot-part .fades")[0], left(".plot-when")[0]);
        assert!((part - when).abs() < 0.6, "no sign, and no place for one: {part} under {when}");
        let names = left("#activity .foot-run > .fades");
        assert!(names.len() == 3 && names.iter().all(|it| (it - names[0]).abs() < 0.6), "{names:?}");
        s.shot(&format!("monitor-{fact}-read"));
        s.over_nothing();
    }
}

#[test]
fn the_last_minutes_are_a_line_and_a_sum_only_when_a_whole_one_was_seen() {
    let busy = Busy::default();
    let load = |busy, net| Load { busy, cores: 8, used: 8.0, all: 16.0, net: [net, 0.0], disk: None };
    let line = |of: &str, fact| {
        let plot = busy.plot(of, fact, true)?;
        Some((plot.at.clone(), plot.lines[0].values.iter().map(|it| it.map(|it| it / plot.top)).collect::<Vec<_>>()))
    };
    busy.note("a", 0.0, load(0.0, 1e6), None);
    assert_eq!((line("a", Fact::Processor), line("a", Fact::Disk)), (Some((vec![1.0], vec![Some(0.0)])), None));
    busy.note("a", 30.0, load(1.0, 1e6), None);
    assert_eq!(
        line("a", Fact::Processor),
        Some((vec![0.9, 1.0], vec![Some(0.0), Some(1.0)])),
        "it begins where it was seen"
    );
    assert_eq!(line("a", Fact::Memory).unwrap().1, [Some(0.5), Some(0.5)]);
    assert_eq!(busy.minute("a"), None, "half of it");
    busy.note("a", 60.0, load(0.5, 2e6), None);
    busy.note("a", 70.0, load(0.5, 2e6), None);
    assert_eq!(busy.minute("a"), Some([20e6 + 80e6, 0.0]));
    assert_eq!(busy.minute("b"), None);
    assert_eq!(busy.plot("a", Fact::Processor, true).unwrap().lines.len(), 1, "nobody asked what Nova took");
    // The window was away for two minutes, and nobody knows what was then.
    busy.note("a", 190.0, load(0.5, 0.0), Some([0.25, 2.0]));
    let plot = busy.plot("a", Fact::Processor, true).unwrap();
    assert_eq!(plot.lines[0].values, [Some(0.0), Some(1.0), Some(0.5), Some(0.5), None, Some(0.5)]);
    assert_eq!(plot.lines[1].values, [None, None, None, None, None, Some(0.25)]);
    busy.note("a", 400.0, load(0.5, 0.0), None);
    assert_eq!(busy.plot("a", Fact::Processor, true).unwrap().at.len(), 3, "what is older than five minutes is gone");
    busy.note("b", 401.0, load(0.5, 0.0), None);
    assert_eq!(line("a", Fact::Processor), None, "another computer begins anew");
}

/// This screen shows 120 pictures a second.
#[test]
fn the_card_goes_from_number_to_number_a_bit_in_each_picture() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    for (from, to, zoom) in [("processor", "disk", 1.0), ("disk", "processor", 2.0)] {
        s.window.ui.set_viewport(1100.0, 800.0, zoom);
        s.over_nothing();
        s.run(400.0);
        let [first, next] = [from, to].map(|it| s.one(&format!("#says-{it}")));
        s.over(first);
        s.run(600.0);
        s.over(next);
        let at = |s: &Screen, what: &str| s.window.ui.rect_now(s.one(what)).raw().x;
        let mut way = vec![];
        for _ in 0..30 {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            way.push((at(&s, ".foot-card .foot-glass"), at(&s, ".foot-card .foot-slides")));
        }
        assert!(way.iter().all(|it| (it.0 - it.1).abs() < 0.3), "the words are in the glass: {way:?}");
        let steps: Vec<_> = way.windows(2).map(|it| (it[1].0 - it[0].0).abs()).collect();
        assert!(steps.iter().sum::<f32>() > 10.0, "{from} to {to}: {way:?}");
        assert!(steps.windows(2).all(|it| it[1] <= it[0] + 0.05), "it only gets slower: {steps:?}");
        assert!(steps[..12].iter().all(|it| *it > 0.0), "and stands in no picture: {steps:?}");
    }
}

/// One picture of what hangs over a number, as it is drawn.
#[derive(Clone, Copy, Debug)]
struct Seen {
    x: f32,
    wide: f32,
    top: f32,
    /// Where it stands on the ground.
    foot: f32,
    part: f32,
}

/// `what`: the card or the sheet. Its glass is never stretched, its corners are round, and its words end where it does.
fn seen(s: &Screen, what: &str) -> Option<Seen> {
    use stencil_ui::css::Property;
    let glass = s.all(&format!("{what} .foot-glass")).pop()?;
    let last = |of: &str| s.all(&format!("{what} {of}")).pop();
    let words = last(".foot-all").or(last(".foot-slides"))?;
    let (r, laid, all, stands) = {
        let ui = &s.window.ui;
        (ui.rect_now(glass).raw(), ui.box_size(glass), ui.rect_now(words).raw(), ui.box_size(words))
    };
    let style = |it, of| s.window.ui.node(it).style().computed.get(of).to_string();
    assert!((r.h - laid.h).abs() < 0.1 && (r.w - laid.w).abs() < 0.1, "the glass is stretched: {r:?} of {laid:?}");
    assert!((all.h - stands.h).abs() < 0.1 && (all.w - stands.w).abs() < 0.1, "the words are squeezed: {all:?}");
    assert_eq!(style(glass, Property::BorderTopLeftRadius), "16px");
    let clip = style(words, Property::ClipPath);
    // At its end all four are the same and stand there once.
    let sides = clip.strip_prefix("inset(").and_then(|it| it.split_once(" round ")).map_or("", |it| it.0);
    let sides: Vec<f32> = sides.split_whitespace().map(|it| it.trim_end_matches("px").parse().unwrap()).collect();
    let cut = |n: usize| sides.get(n).or(sides.first()).copied().unwrap_or(0.0);
    assert!(clip.ends_with("round 16px)"), "{clip}");
    let apart = [all.x - r.x, all.y + cut(0) - r.y, all.x + all.w - cut(1) - r.x - r.w, all.y + all.h - r.y - r.h];
    assert!(apart.iter().all(|it| it.abs() < 0.6), "words and glass come apart by {apart:?}");
    let part = s.window.ui.node(glass).style().computed.number(Property::Opacity).unwrap_or(1.0);
    Some(Seen { x: r.x, wide: r.w, top: r.y, foot: r.y + r.h, part })
}

/// So many pictures of a screen that shows 120 a second.
fn films(s: &mut Screen, what: &str, many: usize) -> Vec<Option<Seen>> {
    let one = |_| {
        s.pictures.invalidate();
        s.frame_at(s.now + 1000.0 / 120.0);
        seen(s, what)
    };
    (0..many).map(one).collect()
}

/// Nothing was there: it rises from under its number, a short way and with a fade, and never sideways.
fn rises(all: &[Option<Seen>], from: &str) -> Seen {
    let all: Vec<Seen> = all.iter().flatten().copied().collect();
    let last = *all.last().unwrap_or_else(|| panic!("{from}: it never came"));
    assert!(all[0].part < 1.0 && last.part == 1.0, "{from}: it fades in: {all:?}");
    assert!(all[0].foot > last.foot + 1.0, "{from}: it comes from below: {all:?}");
    for two in all.windows(2) {
        assert!((two[0].x - last.x).abs() < 0.1, "{from}: it came sideways: {all:#?}");
        assert!((0.0..=8.1).contains(&(two[0].foot - last.foot)), "{from}: a short way: {all:#?}");
        assert!(two[1].foot <= two[0].foot + 0.1, "{from}: only upwards: {all:#?}");
    }
    last
}

/// One is there: the same goes along the ground from where it was drawn to where it ends, and never anywhere else.
fn goes(was: Seen, all: &[Option<Seen>], way: &str) -> Seen {
    let all: Vec<Seen> =
        all.iter().map(|it| it.unwrap_or_else(|| panic!("{way}: it was gone for a picture"))).collect();
    let (last, mut before) = (*all.last().unwrap(), was);
    for (n, it) in all.iter().enumerate() {
        assert!((it.foot - last.foot).abs() < 0.1 && it.part == 1.0, "{way} {n}: it left the ground: {it:?}");
        let sides: [fn(&Seen) -> f32; 3] = [|it| it.x, |it| it.x + it.wide, |it| it.top];
        for of in sides {
            let (from, now, to) = (of(&before), of(it), of(&last));
            let back = (now - from) * (to - from).signum();
            assert!(back > -0.1 && (now - from).abs() <= (to - from).abs() + 0.1, "{way} {n}: not straight: {all:#?}");
            // At its fastest it goes a quarter of its way in a picture.
            let whole = (to - of(&was)).abs();
            assert!((now - from).abs() <= whole * 0.25 + 1.0, "{way} {n}: it leapt: {was:?} {all:#?}");
        }
        before = *it;
    }
    last
}

/// Told by a person, 28 December: "it pulls all the way from the side rail". What came was measured before it had a place, at
/// the left edge of the window, and went from there. The rule: from under its number when nothing is there, else along the
/// ground from where it is.
#[test]
fn what_hangs_over_a_number_rises_there_and_goes_only_along_the_ground() {
    const ALL: [&str; 5] = ["plan-pretend", "processor", "memory", "disk", "network"];
    let mut s = Screen::new();
    s.window.nova.desk.say_or_not(Fact::Network);
    s.say("used 300 34 108\nsay There");
    s.until("its numbers", |s| {
        ALL.iter().all(|it| !s.all(&format!("#says-{it}")).is_empty()) && s.window.nova.desk.running().is_empty()
    });
    let on = |s: &mut Screen, what: &str| {
        let it = s.one(&format!("#says-{what}"));
        let (x, y) = s.middle(it);
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    };
    let leaves = |s: &mut Screen| {
        let (x, y, pointer, mods) = (700.0, 300.0, Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
    };
    let over = |s: &mut Screen, what: &str, it: Seen| {
        let number = s.rect(s.one(&format!("#says-{what}")));
        let middle = number[0] + number[2] / 2.0 - it.wide / 2.0;
        let middle = middle.min(s.window.ui.viewport.w - 8.0 - it.wide);
        assert!((it.x - middle).abs() <= 1.0, "{what}: it stands over its number: {it:?}, {number:?}");
    };
    const CARD: &str = ".foot-card";
    // The first of all for each number. What it is made of comes a moment later, and can be fewer lines than there was room for.
    for (a, known) in ALL.into_iter().zip(["34%", "Photos", "210 MB", " MB", "Network"]) {
        on(&mut s, a);
        let there = rises(&films(&mut s, CARD, 60), &format!("the first on {a}"));
        over(&mut s, a, there);
        s.until(known, |s| s.says(CARD).contains(known));
        leaves(&mut s);
        s.run(400.0);
    }
    for (wide, scale) in [(1440.0, 2.0), (1000.0, 1.0)] {
        s.window.ui.set_viewport(wide, 900.0, scale);
        s.run(400.0);
        for a in ALL {
            // The first one after the window got its size, the first of all, and each after a while.
            on(&mut s, a);
            let mut stands = rises(&films(&mut s, CARD, 60), &format!("{a} at {wide}"));
            over(&mut s, a, stands);
            for b in ALL.into_iter().filter(|b| *b != a) {
                on(&mut s, b);
                let there = goes(stands, &films(&mut s, CARD, 40), &format!("{a} to {b}"));
                over(&mut s, b, there);
                // Turned round half way it goes back from where it is.
                on(&mut s, a);
                let part = films(&mut s, CARD, 5);
                let part = part[4].expect("it is on its way");
                assert!((part.x - there.x).abs() > 1.0 || (part.top - there.top).abs() > 1.0);
                on(&mut s, b);
                // It turns in the first picture after that, which still shows it where it had come to.
                let turns = films(&mut s, CARD, 1)[0].expect("it is on its way");
                assert!((turns.x - part.x).abs() <= (stands.x - there.x).abs() * 0.25 + 1.0, "{part:?} {turns:?}");
                goes(turns, &films(&mut s, CARD, 40), &format!("{b} to {a} and back"));
                on(&mut s, a);
                stands = goes(there, &films(&mut s, CARD, 40), &format!("{b} to {a}"));
            }
            leaves(&mut s);
            let gone: Vec<Seen> = films(&mut s, CARD, 14).into_iter().map_while(|it| it).collect();
            assert!((3..12).contains(&gone.len()), "{a}: it goes soon and is seen going: {gone:?}");
            for two in gone.windows(2) {
                assert!(
                    (two[0].x - stands.x).abs() < 0.1 && two[1].foot >= two[0].foot && two[1].part <= two[0].part,
                    "{gone:#?}"
                );
            }
            assert!(gone.last().unwrap().foot <= stands.foot + 8.1);
            // Somebody comes back before it would wait again: nothing is there, so it rises.
            on(&mut s, a);
            rises(&films(&mut s, CARD, 40), &format!("{a} once more"));
            leaves(&mut s);
            s.run(400.0);
        }
    }
    // The sheet, by the same rule.
    const SHEET: &str = ".foot-sheet";
    let press = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        let ((x, y), pointer, mods, button) =
            (s.middle(it), Pointer::default(), Modifiers::default(), PointerButton::Primary);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    };
    for a in ALL {
        press(&mut s, &format!("#says-{a}"));
        s.until("the sheet", |s| !s.all(".foot-sheet").is_empty());
        let first = films(&mut s, SHEET, 60);
        let mut stands = first[59].expect("it is open");
        assert!(first.iter().flatten().all(|it| (it.x - stands.x).abs() < 0.1), "{a}: it came sideways: {first:#?}");
        for b in ALL.into_iter().filter(|b| *b != a) {
            for to in [b, a] {
                press(&mut s, &format!("#says-{to}"));
                stands = goes(stands, &films(&mut s, SHEET, 40), &format!("the sheet from {a}, {b}: to {to}"));
            }
        }
        press(&mut s, &format!("#says-{a}"));
        s.run(600.0);
        assert!(s.all(SHEET).is_empty());
    }
}

/// Whoever wants less movement sees it at its place from the first picture on, and only the fade.
#[test]
fn with_less_movement_a_card_only_fades() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    s.window.ui.reduced_motion = true;
    s.run(300.0);
    let on = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        let (x, y) = s.middle(it);
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    };
    on(&mut s, "#says-processor");
    let all: Vec<Seen> = films(&mut s, ".foot-card", 60).into_iter().flatten().collect();
    let last = *all.last().expect("it came");
    assert!(all[0].part < 1.0 && last.part == 1.0, "it fades: {all:?}");
    for of in [|it: &Seen| it.x, |it: &Seen| it.foot, |it: &Seen| it.wide] {
        assert!(all.iter().all(|it| (of(it) - of(&last)).abs() < 0.1), "it moves: {all:#?}");
    }
    on(&mut s, "#says-memory");
    let next: Vec<Seen> = films(&mut s, ".foot-card", 30).into_iter().flatten().collect();
    let end = *next.last().expect("it stays");
    assert!((end.x - last.x).abs() > 1.0, "it is another place");
    // The first may still be the one before.
    assert!(next.iter().all(|it| [last.x, end.x].iter().any(|x| (it.x - x).abs() < 0.1)), "it travels: {next:#?}");
}

/// Its numbers count for ten seconds. Whoever came back later saw empty lines that went, and all words fell by as much.
#[test]
fn nothing_in_a_card_falls_when_its_numbers_come() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    let on = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.over(it);
    };
    on(&mut s, "#says-memory");
    s.until("its parts", |s| s.says(".foot-card").contains("210 MB"));
    on(&mut s, "#says-disk");
    s.until("its folders", |s| s.says(".foot-body:not(.bye)").contains("Sessions and files"));
    s.over_nothing();
    s.run(700.0);
    crate::nova::WALL.set(Some(crate::nova::now() + 20_000));
    s.jump(20.0);
    for (what, head) in [("#says-memory", "Memory"), ("#says-disk", "Free")] {
        on(&mut s, what);
        let mut stood: Option<Vec<f32>> = None;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let whole = |s: &Screen| {
            let ends: Vec<_> =
                s.all(".foot-body:not(.bye) b").into_iter().map(|it| s.window.ui.text_content(it)).collect();
            s.says(".foot-body:not(.bye)").starts_with(head) && ends.last().is_some_and(|it| !it.is_empty())
        };
        // They may be there with the first picture.
        let mut pictures = 0;
        while pictures < 30 || !whole(&s) {
            pictures += 1;
            assert!(std::time::Instant::now() < end, "never: {}", s.text());
            s.frame();
            std::thread::sleep(std::time::Duration::from_millis(2));
            // From the ground up, which rises a little with all that is on it.
            let foot =
                s.all(".foot-card:not(.bye) .foot-glass").pop().map(|it| s.rect(it)).map_or(0.0, |it| it[1] + it[3]);
            let words = s.all(".foot-body:not(.bye) p");
            let stands: Vec<f32> = words.into_iter().map(|it| (s.rect(it)[1] - foot).round()).collect();
            if !stands.is_empty() {
                assert_eq!(*stood.get_or_insert(stands.clone()), stands, "{what}: {}", s.says(".foot-body:not(.bye)"));
            }
        }
        assert!(stood.is_some_and(|it| it.len() > 1), "{what}");
    }
}

/// `NOVA_PICTURES=<folder>`: each picture of the card and the sheet on their ways, 120 a second, with its case written on it.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_card_and_the_sheet() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Screen::new();
    s.window.nova.desk.say_or_not(Fact::Network);
    s.say("used 300 34 108\nsay There is some tea.");
    s.until("its numbers", |s| {
        !s.all("#says-disk").is_empty()
            && !s.all("#says-plan-pretend").is_empty()
            && s.window.nova.desk.running().is_empty()
    });
    s.window.ui.set_viewport(1240.0, 460.0, 1.5);
    s.run(700.0);
    let (label, body) = (s.window.ui.create(stencil_ui::Tag::Div), s.window.ui.body());
    s.window.ui.set_style(label, "position: fixed; z-index: 99; left: 260px; top: 60px; padding: 6px 12px; font: 600 16px sans-serif; color: #000; background: #ffd34d; border-radius: 8px");
    let says = s.window.ui.append_text(label, "");
    s.window.ui.append(body, label);
    let mut n = 0;
    let mut films = |s: &mut Screen, words: &str, many: usize| {
        s.window.ui.set_text(says, words);
        for _ in 0..many {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    let on = |s: &mut Screen, what: &str| {
        let it = s.one(&format!("#says-{what}"));
        let (x, y) = s.middle(it);
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    };
    let leaves = |s: &mut Screen| {
        let (x, y, pointer, mods) = (700.0, 200.0, Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
    };
    let waits = |s: &mut Screen| (0..22).for_each(|_| s.frame_at(s.now + 1000.0 / 120.0));
    on(&mut s, "plan-pretend");
    waits(&mut s);
    films(&mut s, "1  The first of all, on the plan", 34);
    on(&mut s, "processor");
    films(&mut s, "2  From the plan to the processor", 32);
    leaves(&mut s);
    films(&mut s, "3  It leaves", 14);
    on(&mut s, "processor");
    films(&mut s, "4  And comes back at once", 32);
    on(&mut s, "disk");
    films(&mut s, "5  To the disk, a smaller one", 32);
    for it in ["plan-pretend", "network", "memory"] {
        on(&mut s, it);
        films(&mut s, "6  Fast to and fro", 6);
    }
    films(&mut s, "6  Fast to and fro", 24);
    leaves(&mut s);
    (0..60).for_each(|_| s.frame_at(s.now + 1000.0 / 120.0));
    on(&mut s, "processor");
    waits(&mut s);
    films(&mut s, "7  After a while, on the processor", 34);
    let it = s.one("#says-processor");
    s.press_with(it, PointerButton::Primary);
    films(&mut s, "8  Pressed: the sheet", 34);
    s.press("#says-disk");
    films(&mut s, "9  The sheet goes to the disk", 34);
    s.press("#says-plan-pretend");
    films(&mut s, "10  And to the plan, a narrower one", 34);
}

/// Between two numbers lie six points that belong to none.
#[test]
fn the_card_stays_between_two_numbers_and_goes_with_the_line() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    let [a, b] = ["#says-processor", "#says-memory"].map(|it| s.rect(s.one(it)));
    let to = |s: &mut Screen, x: f32, y: f32, ms: f64| {
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
        s.run(ms);
    };
    let y = a[1] + a[3] / 2.0;
    to(&mut s, a[0] + a[2] - 2.0, y, 300.0);
    assert!(s.says(".foot-card").starts_with("Processor"));
    // Where it is drawn: laid out it is there at once.
    let at = |s: &Screen| s.window.ui.rect_now(s.one(".foot-card .foot-glass")).raw().x;
    let from = at(&s);
    let gap = (a[0] + a[2] + b[0]) / 2.0;
    assert!(b[0] - a[0] - a[2] > 2.0, "there is a gap");
    to(&mut s, gap, y, 400.0);
    assert!(s.says(".foot-card").starts_with("Processor"), "it stays: {:?}", s.says(".foot-card"));
    to(&mut s, b[0] + 2.0, y, 48.0);
    assert!(s.says(".foot-card").starts_with("Memory"));
    let passing = at(&s);
    s.run(300.0);
    let end = at(&s);
    assert!(from < passing && passing < end, "it slides: {from}, {passing}, {end}");
    // It goes at once, and is still seen going down.
    to(&mut s, b[0], y - 200.0, 48.0);
    assert!(s.all(".foot-card:not(.bye)").is_empty());
}

/// "62%" as if it were so now, and the last word on it was three hours old.
#[test]
fn a_card_over_a_plan_says_when_its_numbers_are_old() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(500.0);
    let now = s.window.nova.desk.now();
    let plan = |agent: &str, percent, ago: i64| Used {
        agent: agent.into(),
        at: now - ago * 60_000,
        plan: "max".into(),
        spans: vec![Span { minutes: Some(300), percent, until: Some(now + 3_600_000), model: String::new() }],
        ..Used::default()
    };
    for (ago, says) in [(0, "Max"), (180, "3 h ago")] {
        let plans = vec![plan("claude", 62, ago), plan("claude@2", 10, ago)];
        s.window.nova.desk.hear(nova_desk::HERE, nova_model::Down::Plans(plans));
        s.over_nothing();
        s.until("that plan", |s| !s.all("#says-plan-claude").is_empty());
        s.run(300.0);
        let node = s.one("#says-plan-claude");
        s.over(node);
        s.run(300.0);
        let heads: Vec<_> = s.each(".foot-card p").into_iter().filter(|it| it.starts_with("Claude")).collect();
        assert!(heads.len() == 2 && heads.iter().all(|it| it.ends_with(says)), "{ago} minutes: {heads:?}");
    }
}

/// The mark of the pace is in the card over a number and in the list behind it, as it is in Usage.
#[test]
fn the_limits_at_the_foot_have_the_mark_of_the_pace_too() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty() && s.window.nova.desk.running().is_empty());
    let now = s.window.nova.desk.now();
    let half = Some(now + 5_040 * 60_000);
    let week = Span { minutes: Some(10_080), percent: 34, until: half, model: String::new() };
    let unknown = Span { minutes: None, ..week.clone() };
    let plan = Used { agent: "claude".into(), at: now, spans: vec![week, unknown], ..Used::default() };
    s.window.nova.desk.hear(nova_desk::HERE, nova_model::Down::Plans(vec![plan]));
    s.until("that plan", |s| !s.all("#says-plan-claude").is_empty());
    let node = s.one("#says-plan-claude");
    let marked = |s: &mut Screen, of: &str| {
        let (bars, marks) = (s.all(&format!("{of} .foot-line")), s.all(&format!("{of} .pace-mark")));
        assert_eq!((bars.len(), marks.len()), (2, 1), "{of}");
        let (bar, mark) = (s.rect(bars[0]), s.rect(marks[0]));
        assert!((mark[0] + mark[2] / 2.0 - bar[0] - bar[2] / 2.0).abs() < 1.0, "{of}: {mark:?} in {bar:?}");
    };
    s.over(node);
    s.run(400.0);
    marked(&mut s, ".foot-card");
    s.over_nothing();
    s.press("#says-plan-claude");
    s.run(600.0);
    marked(&mut s, "#activity");
    let bar = s.all("#activity .pace")[0];
    let says = s.window.ui.attr(bar, "title").unwrap().text().unwrap().into_owned();
    assert_eq!(says, "34% used, 50% of the week is over: at this pace it lasts.");
}

/// "When you right-click anywhere in the footer bar, it could open up the actual editing system."
#[test]
fn a_right_press_anywhere_on_the_line_chooses_what_it_shows_and_in_which_order() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    let foot = s.rect(s.one("#foot"));
    // Where nothing is.
    s.press_at(foot[0] + foot[2] / 2.0 - 60.0, foot[1] + foot[3] / 2.0, PointerButton::Secondary);
    s.run(200.0);
    let shows = |s: &Screen| s.all(".foot-shows").iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>();
    assert_eq!(shows(&s), ["Plans", "Processor", "Memory", "Disk", "Network"]);
    s.press("#shows-memory");
    s.press("#shows-network");
    s.run(48.0);
    let there = |s: &Screen| ["#says-memory", "#says-network"].map(|it| s.all(it).len());
    assert_eq!((there(&s), s.all(".foot-list").len()), ([0, 1], 1), "at once, and it stays for the next");
    let (from, to) = (s.middle(s.one("#shows-disk")), s.middle(s.one("#shows-processor")));
    s.pulls(from, to);
    assert_eq!(shows(&s), ["Plans", "Disk", "Processor", "Memory", "Network"]);
    assert!(s.window.nova.desk.says(Fact::Disk), "that was no press");
    let [disk, processor] = ["#says-disk", "#says-processor"].map(|it| s.rect(s.one(it))[0]);
    assert!(disk < processor);
    let line = s.one("#shows-disk");
    s.window.ui.focus(line);
    s.key(Key::Down, Modifiers { alt: true, ..Modifiers::default() });
    s.run(48.0);
    assert_eq!(shows(&s)[..3], ["Plans", "Processor", "Disk"]);
    // By key, from any button of the line.
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let gear = s.one("#settings");
    s.window.ui.focus(gear);
    s.key(Key::F(10), Modifiers { shift: true, ..Modifiers::default() });
    s.run(200.0);
    assert_eq!(s.all(".foot-list").len(), 1);
}

/// `NOVA_PICTURES=<folder>`, as below.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_cards_and_the_list() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut s = Screen::with(|data| {
        std::fs::create_dir_all(data.join("previews/ab")).unwrap();
        std::fs::write(data.join("previews/ab/state.glb"), vec![0; 40_000_000]).unwrap();
    });
    s.window.nova.desk.say_or_not(Fact::Network);
    s.say("say The shop opens at nine, and on Mondays it stays shut.");
    s.until("it rests", |s| {
        !s.all("#says-disk").is_empty() && !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty()
    });
    s.say("burn claude-opus-5-6 1000 900 100 5\nhold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    let works = s.window.nova.here().unwrap();
    let now = crate::nova::now();
    let span = |minutes, percent, left: i64| Span {
        minutes: Some(minutes),
        model: String::new(),
        percent,
        until: Some(now + left * 60_000),
    };
    let plan = Used {
        agent: "claude".into(),
        at: now - 7 * 60_000,
        spans: vec![span(300, 34, 108), span(10_080, 62, 5_000)],
        plan: "max".into(),
        ..Used::default()
    };
    s.window.nova.desk.hear(nova_desk::HERE, nova_model::Down::Plans(vec![plan]));
    for (w, h, frame, named) in [
        (860.0, 900.0, "night", "night"),
        (860.0, 900.0, "ultra", "ultra"),
        (1440.0, 900.0, "night", "night"),
        (1440.0, 900.0, "ultra", "ultra"),
    ] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        s.window.ui.set_viewport(w, h, 2.0);
        s.run(400.0);
        let clock = s.window.nova.clock;
        let busy = |n: f64| 0.2 + 0.12 * (n * 0.7).sin() as f32 + 0.2 * (-(n - 18.0).powi(2) / 6.0).exp() as f32;
        s.window.nova.my::<Busy>().past.take();
        for n in 0..31 {
            let n = f64::from(n);
            let load = Load {
                busy: busy(n),
                cores: 8,
                used: 8.0,
                all: 16.0,
                net: [busy(n) * 4e6, 2e4],
                disk: Some([212.0, 494.0]),
            };
            let ours = Some([busy(n) * 0.4, 2.6 + n as f32 * 0.05]);
            s.window.nova.see::<Busy>().note(nova_desk::HERE, clock - 300.0 + n * 10.0, load, ours);
        }
        for what in ["plan-claude", "processor", "memory", "disk", "network"] {
            if s.all(&format!("#says-{what}")).is_empty() {
                continue;
            }
            let it = s.one(&format!("#says-{what}"));
            s.over(it);
            s.run(300.0);
            s.until("all of it", |s| s.each(".foot-card p > b").iter().all(|it| !it.is_empty()));
            s.run(200.0);
            s.picture(&folder.join(format!("card-{what}-{w}-{named}.png")));
        }
        s.over_nothing();
        for tab in ["processor", "memory", "disk", "network", "plans"] {
            if s.all("#activity").is_empty() {
                s.press("#says-processor");
            }
            s.press(&format!("#activity-{tab}"));
            s.run(1500.0);
            if tab == "processor" {
                s.until("who takes it", |s| !s.all("#activity button.foot-run[aria-expanded]").is_empty());
                s.press("#activity button.foot-run[aria-expanded]");
                s.run(300.0);
            }
            s.picture(&folder.join(format!("sheet-{tab}-{w}-{named}.png")));
        }
        s.press("#activity-memory");
        s.run(300.0);
        busy_with(&mut s, works, nova_model::JobId::new());
        s.run(48.0);
        s.picture(&folder.join(format!("sheet-works-{w}-{named}.png")));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        let foot = s.rect(s.one("#foot"));
        s.press_at(w - 330.0, foot[1] + 14.0, PointerButton::Secondary);
        s.run(400.0);
        s.picture(&folder.join(format!("list-{w}-{named}.png")));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

#[test]
fn the_gear_opens_the_settings() {
    let mut s = Screen::new();
    let front = s.window.nova.desk.front();
    s.press("#settings");
    assert_eq!((s.window.nova.desk.front(), s.all("#settings.on").len(), s.all(".set").len()), (front, 1, 1));
    // The same press again, and one beside it.
    s.press("#settings");
    s.run(200.0);
    assert_eq!((s.all("#settings.on").len(), s.all(".set").len()), (0, 0));
    s.press("#settings");
    s.press("#usage");
    s.run(200.0);
    assert!(s.all("#settings.on").is_empty() && s.all(".set").is_empty(), "one is not there any more");
    assert_eq!((s.window.nova.desk.front(), s.all("#usage.on").len()), (View::Usage, 1));
}

/// Whoever wants to connect something finds it with the first press, from wherever they are.
#[test]
fn the_plug_opens_the_connections() {
    let mut s = Screen::new();
    s.press("#connections");
    s.run(100.0);
    assert_eq!(s.all("#connect-linear").len(), 1, "{}", s.text());
    let lit = |s: &mut Screen| ["#settings.on", "#connections.on", "#usage.on"].map(|it| s.all(it).len());
    assert_eq!(lit(&mut s), [0, 1, 0], "one of them says where one is");
    s.press("#settings");
    s.run(100.0);
    assert_eq!(lit(&mut s), [1, 0, 0], "the gear leads to the other settings");
    assert!(s.all("#connect-linear").is_empty());
    s.press("#connections");
    s.press("#usage");
    s.run(100.0);
    assert_eq!(lit(&mut s), [0, 0, 1]);
}

#[test]
fn the_foot_says_the_plans_and_how_busy_the_computer_is_and_nothing_of_a_session() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    s.say("full 16\nused 300 34 108\nburn claude-opus-5-6 1000 900 100 5\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty());
    let mut at = |what: &str| {
        let node = s.one(what);
        s.rect(node)
    };
    let [gear, plug, usage] = ["#settings", "#connections", "#usage"].map(&mut at);
    assert_eq!((gear[0], plug[0], usage[0]), (12.0, 42.0, 72.0));
    assert_eq!(gear[1..], plug[1..], "as large as the gear beside it");
    let [plan, processor, memory, disk] =
        ["#says-plan-pretend", "#says-processor", "#says-memory", "#says-disk"].map(&mut at);
    assert!(plan[0] < processor[0] && processor[0] < memory[0] && memory[0] < disk[0]);
    // What is seen of a number ends 8 inside it.
    let wide = s.window.ui.viewport.w;
    assert_eq!(disk[0] + disk[2] - 8.0, wide - 20.0);
    // Each is its sign and a ring, and is heard whole.
    for (what, heard) in [
        ("plan-pretend", "34% of 5 hours used"),
        ("processor", "Processor 20%"),
        ("memory", "8.0 GB of memory in use"),
        ("disk", "212 GB free on the disk"),
    ] {
        let number = format!("#says-{what}");
        let has = [".ico", ".full-ring"].map(|it| s.all(&format!("{number} {it}")).len());
        assert_eq!((has, &*s.says(&number)), ([1, 1], ""), "{what}");
        assert!(s.heard(&number).ends_with(heard), "{}", s.heard(&number));
    }
}

/// What is nearly used up says its number by itself. The processor and the memory go up and down all day, so their number
/// stays on the card and nothing beside them moves.
#[test]
fn in_the_foot_a_number_stands_only_where_something_is_nearly_used_up() {
    let mut s = Screen::new();
    s.say("used 300 93 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty() && s.window.nova.desk.running().is_empty());
    let mut looks = |disk: f32| {
        let load = Load { busy: 0.99, cores: 8, used: 63.0, all: 64.0, net: [0.0; 2], disk: Some([disk, 494.0]) };
        s.window.nova.my::<Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
        s.run(32.0);
        ["plan-pretend", "processor", "memory", "disk"].map(|it| s.says(&format!("#says-{it}")).trim().to_owned())
    };
    assert_eq!(looks(212.0), ["5 h93%", "", "", ""]);
    assert_eq!(looks(20.0), ["5 h93%", "", "", "20 GB free"]);
}

/// The detailed breakdown belongs to Usage. A press on a plan stays with its provider.
#[test]
fn pressing_a_plan_follows_its_provider_without_tokens_or_sessions() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty() && s.window.nova.desk.running().is_empty());
    s.press("#says-plan-pretend");
    s.run(400.0);
    s.shot("plan-detail");
    assert_eq!(s.all("#activity section").len(), 1);
    assert!(s.says("#activity").contains("34% used"));
    assert!(!s.says("#activity").contains("Tokens"));
    assert!(s.all("#activity .foot-run, #activity .foot-tokens").is_empty());
    let now = s.window.nova.desk.now();
    let plan = |agent: &str, percent| Used {
        agent: agent.into(),
        at: now,
        plan: "pro".into(),
        spans: vec![Span { minutes: Some(300), percent, until: None, model: String::new() }],
        ..Used::default()
    };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Plans(vec![plan("claude", 6), plan("codex", 83)])));
    s.run(400.0);
    for (id, percent) in [("claude", 6), ("codex", 83)] {
        s.press(&format!("#says-plan-{id}"));
        s.run(300.0);
        assert_eq!(s.all("#activity section").len(), 1);
        let [x, _, w, _] = s.rect(s.one(&format!("#says-plan-{id}")));
        let [left, _, width, _] = s.rect(s.one(".foot-all"));
        let target = (x + (w - width) / 2.).min(s.window.ui.viewport.w - width - 8.);
        assert!((left - target).abs() < 3., "{id}: sheet is at {left}, expected {target}");
        assert!(s.says("#activity").contains(&format!("{percent}% used")), "{}", s.says("#activity"));
        assert_eq!(s.all("#foot-says [aria-expanded=true]").len(), 1);
    }
}

/// The window comes to the front, and what is old is asked again without a press.
#[test]
fn a_window_that_comes_to_the_front_asks_for_old_limits_again() {
    // Behind another program it asks nothing, also when its engine comes.
    let mut s = Screen::new().again_with(|window| window.nova.desk.focus(false));
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.say("used 300 34 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty() && s.window.nova.desk.running().is_empty());
    let old = |s: &Screen| {
        let it = s.window.nova.desk.plans().remove(0);
        it.about(crate::nova::now() - it.at)
    };
    let mut all = s.window.nova.desk.plans_at(0);
    all[0].at -= 30 * 3_600_000;
    all[0].spans[0].until = Some(crate::nova::now() + 3_600_000);
    s.window.nova.desk.hear(nova_desk::HERE, nova_model::Down::Plans(all));
    assert_eq!(old(&s), "30 h ago");
    s.window.window_focus(true);
    s.until("the engine said them again", |s| !old(s).ends_with("ago"));
}

/// A new session in a folder of this name, on this branch.
fn session(s: &mut Screen, name: &str, branch: &str) -> nova_model::ThingId {
    let place = s.folder().join(name);
    std::fs::create_dir_all(place.join(".git")).unwrap();
    std::fs::write(place.join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
    let thing = s.window.nova.here().unwrap();
    assert!(s.all(".foot-under-box").is_empty(), "a new tab says it in its box");
    s.window.nova.act(|d| {
        let project = d.make_project(0, name, Some(place.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.say("full 16\nused 300 34 108\nsay There");
    let line = format!("#under-{thing}");
    s.until("all of its line", |s| {
        s.all(&line).len() == 1
            && s.says(&line).contains(branch)
            && s.context(&format!("#says-context-{thing}")) == "16%"
    });
    thing
}

/// "The folder first, at the left, then branch, context. Side by side each pane has its own." With one computer nothing says
/// which one it is.
#[test]
fn each_session_says_under_its_own_box_where_it_is() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let one = session(&mut s, "shop", "fix/pay");
    s.press("#new-tab");
    let two = session(&mut s, "site", "main");
    let line = s.one(&format!("#side-{one}"));
    s.press_with(line, stencil_ui::PointerButton::Secondary);
    s.choose("Open beside");
    s.run(400.0);
    for (thing, all) in [(one, ["shop", "fix/pay"]), (two, ["site", "main"])] {
        let line = s.one(&format!("#under-{thing}"));
        let mut parts = vec![];
        for what in [".says-folder", ".says-branch", ".says-context"] {
            let node = s.part(line, what);
            parts.push((s.rect(node), s.window.ui.text_content(node)));
        }
        assert_eq!([&*parts[0].1, &*parts[1].1, &*parts[2].1], [all[0], all[1], ""]);
        assert!(parts.windows(2).all(|it| it[0].0[0] + it[0].0[2] <= it[1].0[0]), "from left to right: {parts:?}");
        let paper = s.one(&format!("#paper-{thing}"));
        let (paper, line) = (s.rect(paper), s.rect(line));
        assert!(
            line[1] >= paper[1] + paper[3] && line[0] >= paper[0] && line[0] + line[2] <= paper[0] + paper[2],
            "{line:?} under {paper:?}"
        );
        let pane = s.window.ui.viewport.h - 32.0;
        assert!(line[1] + line[3] <= pane, "{line:?} over the foot");
    }
    assert!(s.all(".says-computers").is_empty(), "there is one computer");
    assert!(!s.says("#foot").contains("Context"), "{}", s.says("#foot"));
    // More of it opens over its own line, and with it the other one stays as it is.
    s.press(&format!("#says-context-{one}"));
    s.run(300.0);
    let open = |s: &Screen, thing| {
        s.window
            .ui
            .attr(s.one(&format!("#says-context-{thing}")), "aria-expanded")
            .and_then(|it| it.text().map(|it| it.into_owned()))
    };
    assert_eq!((open(&s, one).as_deref(), open(&s, two).as_deref()), (Some("true"), Some("false")));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let line = s.one(&format!("#under-{one}"));
    s.press_with(line, PointerButton::Secondary);
    s.run(100.0);
    s.choose("Show branch");
    s.run(100.0);
    assert!(s.all(".says-branch").is_empty() && s.all(".says-folder").len() == 2);
}

/// "A small ring that fills, with its number under the pointer, and says it by itself from 70 % on."
#[test]
fn the_context_is_a_ring_that_says_its_number_from_seventy_percent_on() {
    let mut s = Screen::new();
    let thing = session(&mut s, "shop", "main");
    let ring = format!("#says-context-{thing}");
    let title = |s: &Screen| s.window.ui.attr(s.one(&ring), "title").and_then(|it| it.text().map(|it| it.to_string()));
    assert_eq!((&*s.says(&ring), s.all(&format!("{ring} .full-ring")).len()), ("", 1), "one ring, and no words");
    assert_eq!(s.all(&format!("{ring} .ico")).len(), 1, "what it counts has its sign before it");
    let [sign, fills] = [".ico", ".full-ring"].map(|it| s.rect(s.one(&format!("{ring} {it}"))));
    assert_eq!(fills[2..], [14.0, 14.0]);
    let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
    assert!((middle(sign) - middle(fills)).abs() < 0.6, "on one line: {sign:?} and {fills:?}");
    assert!(title(&s).unwrap().starts_with("Context 16%, 32k of 200k"), "{:?}", title(&s));
    // Nobody rests a pointer there who has none: with the keys its words come beside it.
    let wide = |s: &mut Screen| s.rect(s.one(&ring))[2];
    let rests = wide(&mut s);
    let it = s.one(&ring);
    s.window.ui.focus(it);
    s.key(Key::Tab, Modifiers::default());
    s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
    s.run(100.0);
    let now = wide(&mut s);
    assert!(now > rests + 50.0, "with the keys it says its words: {now} and {rests}");
    s.press(".pane.on textarea");
    s.say("full 74\nsay More");
    s.until("fuller", |s| s.context(&ring) == "74%");
    assert_eq!(s.says(&ring), "74%");
    assert!(s.all(&format!("{ring}.nearly")).is_empty(), "it is said, and is no warning yet");
}

/// From the first session on a second computer on both have their sign, so that nobody has to know what nothing means.
#[test]
fn under_the_box_a_computer_is_its_sign_and_has_a_name_where_two_look_the_same() {
    use nova_model::computer::Kind;
    let mut s = Screen::new();
    let thing = session(&mut s, "shop", "main");
    assert!(s.all(".says-computers").is_empty(), "there is one computer");
    let look = |s: &Screen, thing| {
        let it = s.one(&format!("#says-computers-{thing}"));
        let label = s.window.ui.attr(it, "aria-label").and_then(|it| it.text().map(|it| it.to_string())).unwrap();
        let drawn = s.window.ui.query_all_in(it, ".ico").unwrap().len();
        (s.window.ui.text_content(it).trim().to_owned(), label, drawn)
    };
    let own = s.window.nova.desk.computer_at(nova_desk::HERE).map(|it| (it.name.to_owned(), it.made)).unwrap();
    let [other, third] = if own.1 == Kind::Mini { [Kind::Studio, Kind::Tower] } else { [Kind::Mini, Kind::Studio] };
    let cellar = s.other_computer("Cellar", other);
    assert_eq!(look(&s, thing), (String::new(), format!("Runs on {}", own.0), 1));
    s.window.nova.act(|d| d.go(View::Thing(cellar)));
    s.run(300.0);
    assert_eq!(look(&s, cellar), (String::new(), "Runs on Cellar".into(), 1));
    // One of another kind changes nothing, and one of the same kind does.
    s.other_computer("Attic", third);
    assert_eq!(look(&s, cellar).0, "");
    s.other_computer("Garage", other);
    assert_eq!(look(&s, cellar), ("Cellar".into(), "Runs on Cellar".into(), 1));
}

/// "It should be folder/branch." A press on either opens what one can choose there.
#[test]
fn folder_and_branch_are_one_name_and_each_opens_its_choice() {
    let mut s = Screen::new();
    let git = |at: &std::path::Path, words: &[&str]| {
        let one = std::process::Command::new("git")
            .current_dir(at)
            .args(["-c", "user.name=A", "-c", "user.email=a@example.com"])
            .args(words)
            .output()
            .unwrap();
        assert!(one.status.success(), "{words:?}: {one:?}");
    };
    let (shop, site) = (s.folder().join("shop"), s.folder().join("site"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&shop).unwrap();
    git(&shop, &["init", "-q", "-b", "main"]);
    git(&shop, &["commit", "-q", "--allow-empty", "-m", "one"]);
    git(&shop, &["branch", "fix/pay"]);
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.make_project(0, "site", Some(site.to_string_lossy().into_owned()));
        let project = d.make_project(0, "shop", Some(shop.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.say("say There");
    let (folder, branch) = (format!("#says-folder-{thing}"), format!("#says-branch-{thing}"));
    s.until("where it is", |s| !s.all(&branch).is_empty() && !s.window.nova.desk.paper(thing).works);
    s.run(200.0);
    let [left, right] = [&folder, &branch].map(|it| s.rect(s.one(it)));
    assert!((left[0] + left[2] - right[0]).abs() < 0.6, "one name: {left:?} {right:?}");
    let ink = |s: &Screen, it: &str| {
        s.window.ui.node(s.one(&format!("{it} .fades"))).style().computed.color(stencil_ui::css::Property::Color).r()
    };
    assert!(ink(&s, &folder) > ink(&s, &branch) + 0.2, "the folder is brighter");
    s.press(&branch);
    s.until("the branches", |s| s.text().contains("fix/pay"));
    s.choose("fix/pay");
    s.until("the other branch", |s| s.says(&branch) == "fix/pay");
    s.press(&folder);
    s.run(100.0);
    s.takes_folder("site");
    s.until("the other folder", |s| s.says(&folder) == "site");
}

/// Who had switched all of it off found no way back but the settings.
#[test]
fn a_right_press_on_the_box_brings_back_the_line_under_it() {
    let mut s = Screen::new();
    let thing = session(&mut s, "shop", "main");
    for fact in Fact::UNDER {
        s.window.nova.act(|d| d.say_or_not(fact.0));
    }
    s.run(100.0);
    assert_eq!(s.says(&format!("#under-{thing}")), "");
    for name in ["Show folder", "Show branch"] {
        let paper = s.one(&format!("#paper-{thing}"));
        s.press_with(paper, stencil_ui::PointerButton::Secondary);
        s.run(100.0);
        s.choose(name);
        s.run(100.0);
    }
    assert_eq!(s.says(&format!("#under-{thing}")), "shopmain");
}

/// It opened over the computer, at the other end of the line.
#[test]
fn what_fills_the_context_opens_over_its_number() {
    let mut s = Screen::new();
    let thing = session(&mut s, "nova", "main");
    for wide in [1440.0, 900.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        let number = s.one(&format!("#says-context-{thing}"));
        s.press_with(number, stencil_ui::PointerButton::Primary);
        s.run(300.0);
        let more = s.one(".foot-more");
        let [number, more] = [number, more].map(|it| s.rect(it));
        assert!(
            (number[0] + number[2] - more[0] - more[2]).abs() < 9.0 && more[1] + more[3] <= number[1],
            "{more:?} over {number:?} at {wide}"
        );
        assert!(!s.says(".foot-more").contains("Shortened"), "nobody did that");
        s.key(stencil_ui::Key::Escape, Default::default());
        s.run(300.0);
    }
    // Its talk no longer says that the agent made its memory shorter, so it stands here.
    let run = Some(nova_model::RunId::new());
    let body = nova_model::Body::Note(nova_model::SHORTENED.into());
    let at = crate::nova::now() - 5 * 60_000;
    let note = nova_model::Item { id: nova_model::ItemId::new(), thing, n: 1, rev: 90, at, run, stands: None, body };
    let down = nova_model::Down::Items { thing, rev: 90, items: vec![note], older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(200.0);
    s.press_with(s.one(&format!("#says-context-{thing}")), stencil_ui::PointerButton::Primary);
    s.run(300.0);
    assert!(s.each(".foot-fills").iter().any(|it| it.starts_with("Shortened5")), "{:?}", s.each(".foot-fills"));
}

/// Long names give way, and how full the context is stays. In the foot the memory of the computer goes first.
#[test]
fn in_a_small_window_both_lines_have_room() {
    let mut s = Screen::new();
    let thing =
        session(&mut s, "A folder with quite a long name", "feature/a-branch-that-somebody-named-with-many-words");
    let [line, context, folder] = ["under", "says-context", "says-folder"].map(|it| format!("#{it}-{thing}"));
    s.until("all numbers of the computer", |s| s.all("#foot-says .foot-number").len() == 4);
    for (wide, seen) in [(1200.0, 4), (700.0, 1)] {
        s.window.ui.set_viewport(wide, 700.0, 1.0);
        s.run(200.0);
        let [line, context, rest] = [&*line, &*context, "#foot-says"].map(|it| s.rect(s.one(it)));
        assert!(context[0] + context[2] <= line[0] + line[2] + 0.6, "{wide}: {context:?} in {line:?}");
        assert!(rest[0] + rest[2] <= wide);
        let there =
            s.all("#foot-says .foot-number").into_iter().filter(|it| s.rect(*it)[1] < rest[1] + rest[3]).count();
        assert_eq!(there, seen, "{wide} wide");
        assert!(s.rect(s.one(&format!("{folder} .fades")))[2] > 60.0, "the folder can still be read");
    }
    // Words before them take their room. However many are left, the last one ends where the line does.
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    for wide in (600..1200).step_by(40) {
        s.window.ui.set_viewport(wide as f32, 700.0, 1.0);
        s.run(50.0);
        let rest = s.rect(s.one("#foot-says"));
        let ends = s
            .all("#foot-says .foot-number")
            .into_iter()
            .map(|it| s.rect(it))
            .filter(|it| it[1] < rest[1] + rest[3])
            .map(|it| it[0] + it[2])
            .fold(0.0, f32::max);
        assert!((ends - rest[0] - rest[2]).abs() < 1.0, "{wide}: a hole at the right, {ends} in {rest:?}");
    }
}

/// What stands beside a number does not move when that changes, also when it gets one digit more. Room for the rare "100%"
/// would stand empty all day, and the pills looked crooked.
#[test]
fn another_number_moves_nothing() {
    let mut s = Screen::new();
    s.window.nova.desk.say_or_not(Fact::Network);
    s.until("the computer was looked at twice", |s| !s.all("#says-memory").is_empty());
    let mut stand = |busy: f32, used: f32, net: f32| {
        let load = Load { busy, cores: 8, used, all: 96.0, net: [net, 0.0], disk: None };
        s.window.nova.my::<Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
        s.run(16.0);
        let says = if used < 10.0 { format!("{used:.1} GB") } else { format!("{used:.0} GB") };
        assert!(s.heard("#says-memory").starts_with(&says), "{}", s.heard("#says-memory"));
        ["#says-processor", "#says-memory", "#says-network"].map(|it| s.rect(s.one(it))[0])
    };
    let first = stand(0.09, 9.1, 0.0);
    for (busy, used, net) in [(0.1, 11.1, 60e3), (0.44, 48.4, 950e3), (0.99, 96.0, 44.4e6)] {
        assert_eq!(stand(busy, used, net), first, "{busy} {used} {net}");
    }
}

/// It looks every four seconds for ever, and each roll was fifteen pictures.
#[test]
fn a_number_rolls_for_somebody_and_changes_in_one_picture_when_nobody_touched_nova_for_long() {
    let mut s = Screen::new();
    s.window.nova.desk.say_or_not(Fact::Network);
    s.until("the computer was looked at twice", |s| !s.all("#says-network").is_empty());
    let rolls = |s: &mut Screen, down: f32| {
        let load = Load { busy: 0.2, cores: 8, used: 8.0, all: 16.0, net: [down * 1e3, 0.0], disk: None };
        // The window's own look may fall into the same picture, and then the next one has this number.
        let said = (0..2).any(|_| {
            s.window.nova.my::<Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
            s.run(16.0);
            s.says("#says-network").contains(&format!("{down:.0} KB/s"))
        });
        assert!(said, "{}", s.says(".foot"));
        s.all("#says-network .rolling-value").iter().any(|it| s.window.ui.glyph_effects_active(*it))
    };
    s.does(InputEvent::PointerMove { x: 400.0, y: 300.0, pointer: Pointer::MOUSE, mods: Modifiers::default() });
    rolls(&mut s, 40.0);
    assert!(rolls(&mut s, 80.0), "somebody is there");
    s.run(31_000.0);
    assert!(!rolls(&mut s, 50.0), "nobody is there");
    s.does(InputEvent::PointerMove { x: 420.0, y: 300.0, pointer: Pointer::MOUSE, mods: Modifiers::default() });
    assert!(rolls(&mut s, 60.0), "somebody is there again");
}

/// Each look wakes the window and draws.
#[test]
fn a_window_that_nobody_touches_looks_seldom_and_soon_again_when_somebody_comes() {
    let mut s = Screen::new();
    let waits = |s: &mut Screen| {
        let mut foot = Foot::new(s.one("#foot"));
        foot.next = s.window.nova.clock;
        (foot.beat(&mut s.window.ui, &s.window.nova).unwrap() - s.window.nova.clock).round()
    };
    s.run(500.0);
    let soon = waits(&mut s);
    s.run(31_000.0);
    assert!(waits(&mut s) >= 5.0 * soon, "nobody is there");
    s.does(InputEvent::PointerMove { x: 400.0, y: 300.0, pointer: Pointer::MOUSE, mods: Modifiers::default() });
    s.run(16.0);
    assert_eq!(waits(&mut s), soon, "somebody is there again");
}

/// One picture takes 90 MB for a moment, also for a number.
#[test]
fn in_a_window_at_rest_the_numbers_go_along_with_the_times_and_a_full_disk_comes_at_once() {
    let mut s = Screen::new();
    s.run(31_000.0);
    WALL.set(Some(1_800_000_000_000));
    let place = s.one("#foot");
    crate::clock::brief(&mut s.window.ui, place, 1_800_000_000_000);
    crate::clock::turn(&mut s.window.ui);
    // Each look finds another number.
    let (looks, free) = (Rc::new(Cell::new(0_u8)), Rc::new(Cell::new(212.0)));
    let mut foot = Foot::new(s.one("#foot"));
    foot.look = Box::new({
        let (looks, free) = (looks.clone(), free.clone());
        move || {
            looks.set(looks.get() + 1);
            let used = 20.0 + f32::from(looks.get());
            Some(Load { busy: 0.2, cores: 8, used, all: 64.0, net: [0.0; 2], disk: Some([free.get(), 494.0]) })
        }
    });
    let from = s.window.nova.clock;
    // The number that stands there after a picture at that second, and when it wakes the window next.
    let mut after = |s: &mut Screen, seconds: f64| {
        s.window.nova.clock = from + seconds;
        let next = foot.beat(&mut s.window.ui, &s.window.nova).unwrap() - from;
        press::take(&mut s.window.ui).into_iter().for_each(|job| job(&mut s.window.nova));
        (s.window.nova.see::<Busy>().of(nova_desk::HERE).unwrap().used, next.round())
    };
    assert_eq!(after(&mut s, 0.0), (21.0, 20.0));
    assert_eq!(after(&mut s, 20.0), (21.0, 40.0), "it looks, and draws nothing for that alone");
    assert_eq!(after(&mut s, 30.0), (21.0, 40.0), "something else woke the window");
    WALL.set(Some(1_800_000_000_000 + 60_000));
    assert_eq!(after(&mut s, 30.0), (23.0, 50.0), "a time changes, and it goes along");
    crate::clock::turn(&mut s.window.ui);
    assert_eq!(after(&mut s, 50.0), (23.0, 70.0));
    assert_eq!(after(&mut s, 70.0), (23.0, 90.0));
    assert_eq!(after(&mut s, 90.0), (26.0, 110.0), "no time changed for a minute");
    free.set(20.0);
    assert_eq!(after(&mut s, 110.0), (27.0, 130.0), "it is nearly full");
    s.does(InputEvent::PointerMove { x: 400.0, y: 300.0, pointer: Pointer::MOUSE, mods: Modifiers::default() });
    s.stands();
    assert_eq!(after(&mut s, 115.0), (28.0, 119.0), "somebody is there, and sees them right at once");
    WALL.set(None);
}

/// "Make sure the little pill sections are all properly spaced and symmetric": as much before the sign as behind the words, and
/// the same between any two.
#[test]
fn every_pill_has_the_same_air_at_both_ends_and_between_two() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let thing = session(&mut s, "shop", "main");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty());
    for (busy, used) in [(0.2, 8.0), (0.07, 13.0), (0.99, 48.4)] {
        let load = Load { busy, cores: 8, used, all: 64.0, net: [0.0; 2], disk: Some([212.0, 494.0]) };
        s.window.nova.my::<Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
        s.run(700.0);
        for line in ["#foot-says".to_owned(), format!("#under-{thing}")] {
            let drawn = s.all(".foot-number > :is(.ico, .full-ring, .machine, span)");
            let all: Vec<_> = s
                .all(&format!("{line} .foot-number"))
                .into_iter()
                .map(|it| {
                    let [x, _, w, _] = s.rect(it);
                    // What only holds the room to the next one is no part of what is seen.
                    let mut inside = s.window.ui.children(it).to_vec();
                    inside.retain(|it| drawn.contains(it));
                    let (first, last) = (s.rect(inside[0]), s.rect(*inside.last().unwrap()));
                    let fades =
                        if s.all(".foot-number > .fades").contains(inside.last().unwrap()) { 14.0 } else { 0.0 };
                    (s.window.ui.text_content(it), x, x + w, first[0] - x, x + w - (last[0] + last[2] - fades))
                })
                .collect();
            assert!(all.len() >= 3, "{all:?}");
            println!("{all:?}");
            for (name, _, _, before, behind) in &all {
                // Folder and branch are one name in two parts.
                if ["shop", "main"].contains(&name.as_str()) {
                    continue;
                }
                assert!(
                    (before - behind).abs() <= 0.6 && (8.0..=12.5).contains(before),
                    "{name}: {before} and {behind}"
                );
            }
            let gaps: Vec<_> = all.windows(2).filter(|it| it[0].0 != "shop").map(|it| it[1].1 - it[0].2).collect();
            // Under the box how full the context is stands at the far right, by itself.
            let (alone, near) = if line == "#foot-says" {
                (None, &gaps[..])
            } else {
                gaps.split_last().map(|(it, all)| (Some(*it), all)).unwrap()
            };
            assert!(near.iter().all(|it| (it - 6.0).abs() < 0.6) && alone.is_none_or(|it| it > 6.0), "{gaps:?}");
        }
    }
}

/// The room for longer numbers stood behind the last one, so that the line ended 20 before everything above it.
#[test]
fn the_last_number_ends_where_the_panes_do_their_words() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-disk").is_empty());
    s.run(100.0);
    let it = s.one("#says-disk .full-ring");
    let [x, _, w, _] = s.rect(it);
    assert_eq!(x + w, s.window.ui.viewport.w - 20.0);
    let sign = s.one("#says-disk .ico");
    let [sign, _, wide, _] = s.rect(sign);
    assert_eq!(x - sign - wide, 6.0, "its sign stands beside it");
}

#[test]
fn covered_monitors_do_no_sampling_until_they_return() {
    use std::cell::Cell;
    use std::rc::Rc;
    let mut s = Screen::new();
    s.until("the meter", |s| !s.all("#says-memory").is_empty());
    s.press("#says-memory");
    s.run(300.0);
    let mut foot = Foot::new(s.one("#foot"));
    let samples = Rc::new(Cell::new(0));
    let count = Rc::clone(&samples);
    let mut look = super::looks();
    foot.look = Box::new(move || {
        count.set(count.get() + 1);
        look()
    });
    let now = s.window.nova.clock;
    let mut deadlines = 0;
    for i in 0..60 {
        s.window.nova.clock = now + f64::from(i);
        s.window.nova.unseen = true;
        deadlines += usize::from(foot.beat(&mut s.window.ui, &s.window.nova).is_some());
    }
    println!("hidden monitor in 60 ticks: {} samples, {deadlines} deadlines", samples.get());
    assert_eq!((samples.get(), deadlines), (0, 0));
    s.window.nova.unseen = false;
    // The OS can mark the surface occluded independently of Nova's own coverage check.
    s.window.ui.set_occluded(true);
    for i in 60..120 {
        s.window.nova.clock = now + f64::from(i);
        deadlines += usize::from(foot.beat(&mut s.window.ui, &s.window.nova).is_some());
    }
    println!("occluded monitor in 60 ticks: {} samples, {deadlines} deadlines", samples.get());
    assert_eq!((samples.get(), deadlines), (0, 0));
    s.window.ui.set_occluded(false);
    assert!(foot.beat(&mut s.window.ui, &s.window.nova).is_some());
    assert_eq!(samples.get(), 1);
}

#[test]
fn hidden_load_numbers_set_no_timer() {
    let mut s = Screen::new();
    let mut foot = Foot::new(s.one("#foot"));
    for width in [super::ROOMY, super::ROOMY - 1.0, super::ROOMY] {
        s.window.ui.set_viewport(width, 700.0, 1.0);
        s.frame();
        let seen = !s.all("#says-processor").is_empty();
        assert_eq!(seen, width >= super::ROOMY);
        assert_eq!(foot.beat(&mut s.window.ui, &s.window.nova).is_some(), seen);
    }
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact foot::tests::pictures_of_the_line_and_its_choices`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_line_and_its_choices() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut s = Screen::new();
    let thing = session(&mut s, "nova", "main");
    let takes = |s: &mut Screen, name: &str, free: f32| {
        for (w, h) in [(900.0, 640.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(300.0);
            let load = Load { busy: 0.2, cores: 8, used: 8.0, all: 24.0, net: [0.0; 2], disk: Some([free, 494.0]) };
            s.window.nova.my::<Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
            s.run(30.0);
            s.picture(&folder.join(format!("line-{name}-{w}.png")));
        }
    };
    takes(&mut s, "calm", 212.0);
    s.press(&format!("#says-context-{thing}"));
    takes(&mut s, "context", 38.0);
    s.window.ui.set_viewport(900.0, 640.0, 2.0);
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(300.0);
    let paper = s.one(&format!("#paper-{thing}"));
    s.press_with(paper, stencil_ui::PointerButton::Secondary);
    takes(&mut s, "right", 212.0);
}

/// The box stood sharp behind the words of the sheet for its first four pictures. `Screen` looks at every glass in each picture.
#[test]
fn the_card_and_the_sheet_are_blurred_from_their_first_picture_to_their_last() {
    use stencil_ui::css::Property;
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-processor").is_empty());
    let part = |s: &Screen, what: &str| {
        let it = s.all(what).pop();
        it.map(|it| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0))
    };
    let films = |s: &mut Screen, what: &str| {
        let mut all = vec![];
        for _ in 0..30 {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            all.extend(part(s, &format!("{what} .foot-glass")).zip(part(s, &format!("{what} .foot-slides"))));
        }
        all
    };
    let first = s.one("#says-processor");
    s.over(first);
    s.until("its card", |s| !s.all(".foot-card").is_empty());
    let card = films(&mut s, ".foot-card");
    assert_eq!(card.last(), Some(&(1.0, 1.0)));
    s.tap("#says-processor");
    let comes = films(&mut s, ".foot-sheet");
    assert!(comes[0].0 < 1.0 && comes.last() == Some(&(1.0, 1.0)), "{comes:?}");
    s.tap("#says-processor");
    let goes = films(&mut s, ".foot-sheet");
    assert!(goes.iter().any(|it| it.0 < 1.0) && goes.len() < 30, "it fades and is gone: {goes:?}");
}
