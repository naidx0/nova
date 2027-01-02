//! How an answer comes in a real window, by the real clock: how many letters a picture brings, how long none come, how long a
//! piece is on its way from its agent, and what a picture costs. As it is, and beside it as it was until 0.0.10, when what
//! waited was the same for every agent.

use std::time::{Duration, Instant};

use nova_model::{Body, Down, Mark, Row, Work};
use stencil_window::perf::thread_cpu_ms;

use stencil_ui::{Modifiers, Pointer, PointerButton};

use super::{InputEvent, Screen, notes};
use crate::talk::tests::hears;

const APART: f64 = 1000.0 / 60.0;

#[derive(Default)]
struct Came {
    /// Milliseconds since the first piece, and all letters by then.
    sent: Vec<(f64, usize)>,
    seen: Vec<(f64, usize)>,
    /// When each picture was done.
    drawn: Vec<f64>,
    /// Milliseconds of the window's thread, in all.
    works: f64,
    draws: f64,
    keys: Vec<f64>,
}

/// The one at this part of the way from the least to the most.
fn at(all: &[f64], part: f64) -> f64 {
    let mut all = all.to_vec();
    all.sort_by(f64::total_cmp);
    all.get(((all.len() as f64 * part) as usize).min(all.len().saturating_sub(1))).copied().unwrap_or_default()
}

impl Came {
    fn row(&self) -> String {
        let last = self.sent.last().unwrap().0;
        let apart = |all: &[f64]| all.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
        let sending: Vec<_> = self.seen.iter().filter(|it| it.0 <= last).copied().collect();
        let letters: Vec<_> = sending.windows(2).map(|w| (w[1].1 - w[0].1) as f64).collect();
        let stands = apart(&sending.iter().map(|it| it.0).collect::<Vec<_>>());
        let still: f64 = stands.iter().filter(|it| **it > 150.0).sum();
        // Of every piece: until its last letter is there.
        let way = |(when, all): &(f64, usize)| Some(self.seen.iter().find(|it| it.1 >= *all)?.0 - when);
        let ways: Vec<_> = self.sent.iter().filter_map(way).collect();
        let pictures = apart(&self.drawn);
        format!(
            "{:.0} | {:.0}, {:.0} | {:.0} %, {:.0} | {:.0}, {:.0} | {:.0} | {:.0}, {:.0}, {:.0} | {:.1}, {:.1} | {:.0}, {:.0}",
            self.seen.first().map_or(f64::NAN, |it| it.0),
            at(&letters, 0.5),
            at(&letters, 1.0),
            still / last * 100.0,
            at(&stands, 1.0),
            at(&ways, 0.5),
            at(&ways, 1.0),
            self.seen.last().unwrap().0 - last,
            at(&pictures, 0.5),
            at(&pictures, 0.95),
            at(&pictures, 1.0),
            self.works / last * 100.0,
            self.draws / last * 100.0,
            at(&self.keys, 0.5),
            at(&self.keys, 1.0),
        )
    }
}

/// One answer, and what one sees of it on a screen of 60 pictures a second.
fn comes(sends: &str, of: &str, steps: usize, others: usize, seconds: u64) -> Came {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    for n in 0..others {
        s.say(&format!("say Begun {n}.\nstream 600"));
        s.until("another works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    if steps > 0 {
        let all: String = (0..steps).map(|n| format!("ran npm test {n} => ok\n")).collect();
        s.does(InputEvent::Text(all));
        s.say("say All of them.");
        s.until("the steps", |s| s.says(".answer").contains("All of them."));
        s.until("it rests", |s| s.window.nova.desk.running().len() == others);
    }
    // The card and its letters are made with the first picture, which takes seconds.
    s.draw();
    let had = s.all(".answer").len();
    let sent = || nova_host::SENT.lock().unwrap_or_else(|it| it.into_inner());
    sent().clear();
    s.say(&format!("stream {seconds} {sends} {of}"));
    let (mut came, mut next, mut keys) = (Came::default(), s.now, 0);
    let (from, begins) = (Instant::now(), s.now);
    let ms = |it: Instant| it.saturating_duration_since(from).as_secs_f64() * 1000.0;
    loop {
        next = (next + APART).max(begins + ms(Instant::now()));
        std::thread::sleep(Duration::from_secs_f64((next - begins - ms(Instant::now())).max(0.0) / 1000.0));
        let (pressed, used) = (Instant::now(), thread_cpu_ms());
        let key = came.drawn.len() / 40 > keys;
        if key {
            keys += 1;
            s.does(InputEvent::Text("a".into()));
        }
        s.pictures.invalidate();
        s.goes_to_picture(next);
        let worked = thread_cpu_ms();
        came.works += worked - used;
        if s.window.ui.needs_paint() {
            s.draw();
            came.draws += thread_cpu_ms() - worked;
            came.drawn.push(ms(Instant::now()));
            came.keys.extend(key.then(|| pressed.elapsed().as_secs_f64() * 1000.0));
            let answers = s.all(".answer");
            let last = answers.last().filter(|_| answers.len() > had);
            let letters = last.map_or(0, |it| s.window.ui.text_content(*it).chars().count());
            if letters > came.seen.last().map_or(0, |it| it.1) {
                came.seen.push((ms(Instant::now()), letters));
            }
        }
        if s.window.nova.desk.running().len() == others && !came.seen.is_empty() {
            break;
        }
        assert!(from.elapsed() < Duration::from_secs(seconds + 60), "it never ends");
    }
    // The others stream too.
    let name = format!("{sends} {of}");
    let mine: Vec<_> = sent().iter().filter(|it| it.2 == name).map(|it| (ms(it.0), it.1)).collect();
    let (first, whole) = (mine[0].0, mine.iter().map(|it| it.1).sum::<usize>() as f64);
    // What stands there has no signs of Markdown, so each piece counts for its share of what was there at the end.
    let share = came.seen.last().unwrap().1 as f64 / whole;
    let mut all = 0;
    for (when, letters) in mine {
        all += letters;
        came.sent.push((when - first, (all as f64 * share) as usize));
    }
    came.seen.iter_mut().for_each(|it| it.0 -= first);
    came.drawn.iter_mut().for_each(|it| *it -= first);
    came.drawn.retain(|it| *it >= 0.0);
    if std::env::var_os("NOVA_EACH").is_some() {
        println!("sent {:.0?}\nseen {:.0?}", came.sent, came.seen);
    }
    came
}

/// An agent sends a line each second, so a second of its words waits. Who looks elsewhere meanwhile and comes back wants to read
/// and not to watch it come.
#[test]
fn who_comes_back_to_an_answer_that_grows_sees_all_that_is_there() {
    return_to_answer(false, false);
}

#[test]
fn the_first_picture_after_a_window_is_uncovered_has_the_whole_answer() {
    return_to_answer(true, false);
}

#[test]
fn words_posted_as_the_window_returns_are_in_the_first_picture() {
    return_to_answer(true, true);
}

fn return_to_answer(covered: bool, posted: bool) {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.flow.agent(thing), Some("pretend"), "it knows whose words these are");
    if !posted {
        s.window.nova.by_itself();
    }
    hears(&mut s, [Body::Words { text: "It begins. ".into(), done: false }]);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let line = "The reader takes a piece as soon as it is there and never waits for a second one of them. ";
    let mut long = "It begins. ".len();
    let mut sends = |s: &mut Screen, via_post: bool| {
        let down = Down::Grow { thing, item, at: long as u64, text: line.into() };
        if via_post {
            s.window.nova.post().send(move |n| n.hear(nova_desk::HERE, vec![down]));
        } else {
            s.window.nova.hear(nova_desk::HERE, vec![down]);
        }
        long += line.len();
        long
    };
    for _ in 0..4 {
        sends(&mut s, false);
        s.run(1000.0);
    }
    sends(&mut s, false);
    let whole = if covered {
        s.window.rate.covered = Some(|_| true);
        s.run(300.0);
        assert!(s.window.nova.unseen);
        s.jump(240.0);
        // A piece waiting for the very frame that brings this same chat back.
        let whole = sends(&mut s, posted);
        s.window.rate.covered = Some(|_| false);
        s.frame();
        assert!(!s.window.nova.unseen);
        whole
    } else {
        s.press("#new-tab");
        let whole = sends(&mut s, false);
        s.press(".tab:not(.on)");
        whole
    };
    let there = s.says(".answer").len();
    assert_eq!(there, whole - 1, "of {whole} letters {there} are there");
    // And from here on it comes as before.
    sends(&mut s, false);
    s.run(100.0);
    let there = s.says(".answer").len();
    assert!(there > whole && there < whole + line.len() / 2, "{there} after {whole}");
}

/// Nobody reads them, so they do not have to be written one by one. A session that one does not look at still worked in the list
/// for two seconds after it was through, with words that nobody saw.
#[test]
fn who_works_where_nobody_looks_is_through_when_it_is_through() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    s.window.nova.by_itself();
    hears(&mut s, [Body::Words { text: "It begins. ".into(), done: false }]);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let mark = |s: &Screen| s.window.nova.desk.thing(thing).unwrap().mark;
    let row = |s: &Screen, mark| {
        let mut it = s.window.nova.desk.thing(thing).unwrap().clone();
        (it.mark, it.rev) = (mark, it.rev + 1);
        Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }
    };
    let works = row(&s, Mark::Working { work: Work::default() });
    s.window.nova.hear(nova_desk::HERE, vec![works]);
    let line = "The reader takes a piece as soon as it is there and never waits for a second one of them. ";
    let mut at = "It begins. ".len() as u64;
    let mut ends = |s: &mut Screen| {
        let down = Down::Grow { thing, item, at, text: line.repeat(15) };
        at += 15 * line.len() as u64;
        let rests = row(s, Mark::Fresh);
        s.window.nova.hear(nova_desk::HERE, vec![down, rests]);
        s.run(50.0);
    };
    ends(&mut s);
    assert!(matches!(mark(&s), Mark::Working { .. }), "who reads it sees it being written first");
    s.run(2600.0);
    assert!(!matches!(mark(&s), Mark::Working { .. }));
    s.press("#new-tab");
    let works = row(&s, Mark::Working { work: Work::default() });
    s.window.nova.hear(nova_desk::HERE, vec![works]);
    s.run(50.0);
    assert!(matches!(mark(&s), Mark::Working { .. }));
    ends(&mut s);
    assert!(!matches!(mark(&s), Mark::Working { .. }), "nobody waits for words that nobody sees");
}

/// `NOVA_PICTURES=<folder> cargo nextest run --run-ignored all -E 'test(how_an_answer_comes)'` writes the table there.
/// `NOVA_SECONDS=8`, `NOVA_ONLY=large`: only rows in which that stands.
#[test]
#[ignore = "a measurement"]
fn how_an_answer_comes() {
    let set = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let (seconds, only) = (set("NOVA_SECONDS", "8").parse().unwrap(), set("NOVA_ONLY", ""));
    let mut table = "| Sends, of, steps before, others | | first letter, ms | letters in a picture: middle, most | stands: of the time, longest ms | a piece on its way, ms: middle, worst | the end after the last piece, ms | pictures apart, ms: middle, 19 of 20, worst | processor %: works, draws | a key, ms: middle, worst |\n|---|---|---|---|---|---|---|---|---|---|\n".to_owned();
    for (sends, of, steps, others) in [
        ("today", "words", 0, 0),
        ("large", "words", 0, 0),
        ("lines", "words", 0, 0),
        ("letters", "words", 0, 0),
        ("fours", "words", 0, 0),
        ("sixes", "words", 0, 0),
        ("once", "words", 0, 0),
        ("large", "list", 0, 0),
        ("large", "code", 0, 0),
        ("large", "table", 0, 0),
        ("large", "words", 1400, 0),
        ("large", "words", 0, 4),
        ("large", "code", 1400, 4),
    ] {
        let what = format!("| {sends}, {of}, {steps}, {others} |");
        if !what.contains(&only) {
            continue;
        }
        for (name, before) in [("before", true), ("now", false)] {
            crate::flow::AS_BEFORE.set(before);
            let row = format!("{what} {name} | {} |", comes(sends, of, steps, others, seconds).row());
            println!("{row}");
            table += &(row + "\n");
        }
    }
    notes("how-an-answer-comes", &table);
}

/// Its line is built anew with each word that comes, and whoever presses a link holds the button for a tenth of a second.
#[test]
fn a_link_in_an_answer_that_grows_is_pressed() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    s.window.nova.by_itself();
    let begins = "See [the notes](gone/notes.md) and [the hours](gone/hours.md) in `gone/till.md` and";
    hears(&mut s, [Body::Words { text: begins.into(), done: false }]);
    let thing = s.window.nova.here().unwrap();
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let mut at = begins.len();
    const LINKS: &str = ".answer a, .answer code[data-go]";
    for (n, name) in ["notes.md", "hours.md", "till.md"].into_iter().enumerate() {
        let links = s.all(LINKS);
        let link = links[n];
        let ((x, y), button) = (s.middle(link), PointerButton::Primary);
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        for more in [" the", " rest", " of", " it"] {
            s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at: at as u64, text: more.into() }]);
            at += more.len();
            s.run(200.0);
        }
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(64.0);
        let same = s.all(LINKS) == links;
        assert!(s.text().contains(&format!("Can't find gone/{name}")), "the press was lost; the same links: {same}");
    }
}

/// Whoever marks a word reads on meanwhile, and copies it a second later. (In the very line that grows it is lost with the next
/// word, as ever: the kit lets nobody else mark anything.)
#[test]
fn what_is_marked_stays_so_while_the_answer_grows() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    s.window.nova.by_itself();
    let begins = "Payments come first.\n\nThen";
    hears(&mut s, [Body::Words { text: begins.into(), done: false }]);
    let thing = s.window.nova.here().unwrap();
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let line = s.rect(s.all(".answer p")[0]);
    let (x, y, button) = (line[0] + 12.0, line[1] + 12.0, PointerButton::Primary);
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    for clicks in 1..=2 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }
    let text = " again and again, as a line that grows and is not over yet".into();
    s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at: begins.len() as u64, text }]);
    s.until("all of it", |s| s.says(".answer").contains("over yet"));
    assert_eq!(stencil_ui::input::selection_text(&s.window.ui), "Payments");
}

/// Of a link the first word of its name is there before the others, and its address comes last.
#[test]
fn a_link_that_is_not_whole_yet_is_pressed() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    s.window.nova.by_itself();
    let begins = "Not [the hours](gone/hours.md) but [the";
    hears(&mut s, [Body::Words { text: begins.into(), done: false }]);
    let thing = s.window.nova.here().unwrap();
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let ((x, y), button) = (s.middle(s.one(".answer a.link-comes")), PointerButton::Primary);
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    let text = " notes](gone/notes.md) and more".into();
    s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at: begins.len() as u64, text }]);
    s.until("its address", |s| s.all(".answer a.link-comes").is_empty() && s.says(".answer").contains("more"));
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(64.0);
    assert!(s.text().contains("Can't find gone/notes.md"), "the press was lost: {}", s.says(".answer"));
}
