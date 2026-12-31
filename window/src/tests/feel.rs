//! How Nova feels, as one table: typing, opening a session, changing tabs, going through a long talk, Settings, the Inbox and
//! an answer that comes. Each at rest and while ten agents write, and for a screen of 60 pictures a second and of 120.
//!
//! `tools/feel.py` runs it for two versions by turns and compares them. One alone, on any computer:
//!
//!     cd window && NOVA_PICTURES=<folder> cargo nextest run --locked --run-ignored only -E 'test(how_nova_feels)'
//!
//! What the thread of the window works for a picture is counted by the processor, so whoever else runs there does not count. What
//! drawing takes stands beside it: without a graphics card it says nothing. A screen and what the system adds are not in it.

use std::time::{Duration, Instant};

use nova_desk::Command;
use serde_json::json;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, ScrollPhase};
use stencil_window::perf::thread_cpu_ms;

use super::{Screen, notes};

/// So many sessions stand in the list, each in a tab. While they work, each of them writes.
const AGENTS: usize = 10;
/// How long a moment is looked at: every hand is back where it began by then.
const SECONDS: f64 = 2.0;
/// A press lasts so many pictures of a screen of 60.
const HELD: usize = 4;

/// Whether what the hand asked for is there.
type Shows = Box<dyn Fn(&Screen) -> bool>;
enum Asks {
    For(Shows),
    /// The button came up. What did not come when it went down is waited for from here.
    Again,
}
/// What the hand does before the picture `n`, where `beat` of them come in the time of one at 60 a second.
type Hand = fn(&mut Screen, n: usize, beat: usize) -> Option<Asks>;

fn turn(n: usize) -> String {
    let steps: String =
        (0..8).map(|k| format!("read src/part-{n}/till-{k}.ts\nran npm test {n} {k} => ok\n")).collect();
    let code: String = (0..30)
        .map(|k| format!("    let sum_{k} = total(&basket[{k}..], Some(\"part {n}\"))?; // line {k}\\n"))
        .collect();
    let rows: String =
        (0..8).map(|k| format!("| part {n}.{k} | takes a piece as soon as it is there | {k} ms |\\n")).collect();
    let words =
        "The reader takes a piece as soon as it is there, and **never** waits for a second one, see `reader.rs`. "
            .repeat(4);
    format!(
        "{steps}say Part {n}. {words}\\n\\n```rust\\n{code}```\\n\\n{words}\\n\\n| Part | What it does | After |\\n|---|---|---:|\\n{rows}\\n- {words}\\n- {words}"
    )
}

/// The long talk is in front, a short one in the tab before it, and before that are the ten.
fn begins(work: bool) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    for n in 0..AGENTS {
        s.say(&format!("say Begun {n}.{}", if work { "\nstream 900" } else { "" }));
        s.until("one more began", |s| s.says(".pane.on .answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    let working = if work { AGENTS } else { 0 };
    s.say("say The short one.");
    s.until("the short one", |s| {
        s.says(".pane.on .answer").contains("The short one.") && s.window.nova.desk.running().len() == working
    });
    s.press("#new-tab");
    for n in 0..8 {
        s.does(InputEvent::Text(turn(n)));
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.until("a turn is over", |s| {
            s.window.nova.desk.running().len() == working && s.says(".pane.on .answer").contains(&format!("Part {n}. "))
        });
    }
    // The first one makes what all others draw with.
    s.draw();
    s
}

fn at(s: &mut Screen, node: NodeId, down: bool) {
    let ((x, y), pointer, mods, button) =
        (s.middle(node), Pointer::default(), Modifiers::default(), PointerButton::Primary);
    if down {
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    } else {
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }
}

/// Every `every` pictures of 60 a press, on these by turns, each until it `shows` what it is for.
fn presses(
    s: &mut Screen,
    n: usize,
    beat: usize,
    every: usize,
    all: &[((&str, &str), fn(&Screen) -> bool)],
) -> Option<Asks> {
    let (turn, part) = (n / (every * beat), n % (every * beat));
    let ((what, says), shows) = all[turn % all.len()];
    let (down, up) = (part == 0, part == HELD * beat);
    if down || up {
        let node = s.all(what).into_iter().find(|it| s.window.ui.text_content(*it).contains(says));
        let node = node.unwrap_or_else(|| panic!("no {what} with {says:?} in {}", s.text()));
        at(s, node, down);
    }
    if down { Some(Asks::For(Box::new(shows))) } else { up.then_some(Asks::Again) }
}

const SHORT: fn(&Screen) -> bool = |s| s.says(".pane.on .answer").contains("The short one.");
const LONG: fn(&Screen) -> bool = |s| s.says(".pane.on .answer").contains("Part ");

const MOMENTS: [(&str, Hand); 7] = [
    ("typing", |s, n, beat| {
        // Ten letters a second.
        n.is_multiple_of(6 * beat).then(|| {
            let had = s.window.nova.desk.paper(s.window.nova.here().unwrap()).text.len();
            s.does(InputEvent::Text(if n.is_multiple_of(30 * beat) { " " } else { "a" }.into()));
            Asks::For(Box::new(move |s| s.window.nova.desk.paper(s.window.nova.here().unwrap()).text.len() > had))
        })
    }),
    // The last tab that was closed comes back: nothing of it is there yet. `how_nova_feels` closes it first.
    ("opening a session", |s, n, beat| {
        let (turn, part) = (n / (20 * beat), n % (20 * beat));
        if turn % 2 == 1 {
            return presses(s, part, beat, 20, &[((".tab.on .cross", ""), LONG)]);
        }
        (part == HELD * beat).then(|| {
            s.window.nova.act_then_type(|d| d.run(Command::Reopen));
            Asks::For(Box::new(SHORT))
        })
    }),
    ("changing tabs", |s, n, beat| presses(s, n, beat, 15, &[((".tab", "Short"), SHORT), ((".tab", "till-0"), LONG)])),
    ("a long talk", |s, n, beat| {
        let talk = s.one(".pane.on .talk-scroll");
        let ((x, y), phase) = (s.middle(talk), ScrollPhase::default());
        let dy = if n / (30 * beat) % 2 == 0 { -60.0 } else { 60.0 } / beat as f32;
        let had = s.window.ui.node(talk).scroll.y;
        s.does(InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy,
            precise: true,
            phase,
            momentum: phase,
            mods: Modifiers::default(),
        });
        Some(Asks::For(Box::new(move |s| s.window.ui.node(talk).scroll.y != had)))
    }),
    ("Settings", |s, n, beat| {
        presses(
            s,
            n,
            beat,
            20,
            &[
                (("#settings", ""), |s| !s.all(".sheet:not(.bye) .set").is_empty()),
                (("#settings-close", ""), |s| s.all(".sheet:not(.bye) .set").is_empty()),
            ],
        )
    }),
    ("the Inbox", |s, n, beat| {
        presses(s, n, beat, 20, &[(("#control", ""), |s| !s.all("#control.on").is_empty()), ((".tab", "till-0"), LONG)])
    }),
    ("an answer that comes", |_, _, _| None),
];

#[derive(Default)]
struct Felt {
    works: Vec<f64>,
    draws: Vec<f64>,
    /// From the hand to the picture that shows what it asked for.
    ways: Vec<f64>,
}

fn of(all: &[f64], part: f64) -> f64 {
    let mut all = all.to_vec();
    all.sort_by(f64::total_cmp);
    all.get(((all.len() as f64 * part) as usize).min(all.len().saturating_sub(1))).copied().unwrap_or_default()
}

/// A screen that shows `hz` pictures a second, in real time, for the engine works in it as well.
fn feels(s: &mut Screen, hand: Hand, hz: usize) -> Felt {
    let (apart, beat, many) = (1000.0 / hz as f64, hz / 60, (SECONDS * hz as f64) as usize);
    s.window.rate.screen = hz as f64;
    let (from, begins, mut next, mut felt) = (Instant::now(), s.now, s.now, Felt::default());
    let ms = || from.elapsed().as_secs_f64() * 1000.0;
    let mut waits: Option<(f64, Shows)> = None;
    for n in 0..many {
        next = (next + apart).max(begins + ms());
        std::thread::sleep(Duration::from_secs_f64((next - begins - ms()).max(0.0) / 1000.0));
        let used = thread_cpu_ms();
        match (hand(s, n, beat), &mut waits) {
            // One that nobody waits for any more counts for as long as that was.
            (Some(Asks::For(shows)), _) => felt.ways.extend(waits.replace((next, shows)).map(|it| next - it.0)),
            (Some(Asks::Again), Some(since)) => since.0 = next,
            _ => {}
        }
        s.pictures.invalidate();
        s.goes_to_picture(next);
        let worked = thread_cpu_ms() - used;
        if s.window.ui.needs_paint() {
            let used = thread_cpu_ms();
            s.draw();
            felt.draws.push(thread_cpu_ms() - used);
            felt.works.push(worked);
        }
        if waits.as_ref().is_some_and(|it| (it.1)(s)) {
            felt.ways.extend(waits.take().map(|it| next - it.0 + worked));
        }
    }
    felt
}

#[test]
#[ignore = "a measurement"]
fn how_nova_feels() {
    let only = std::env::var("NOVA_ONLY").unwrap_or_default();
    let mut table = "| | | screen | pictures | late | work for one, ms: middle, 19 of 20, longest | from the hand to the picture, ms: middle, longest | drawing, ms: middle |\n|---|---|---|---|---|---|---|---|\n".to_owned();
    let mut all = vec![];
    for work in [false, true] {
        let mut s = begins(work);
        for (name, hand) in MOMENTS.into_iter().filter(|it| it.0.contains(&only)) {
            if name == "opening a session" {
                let short =
                    s.all(".tab").into_iter().find(|it| s.window.ui.text_content(*it).contains("Short")).unwrap();
                s.press_with(short, PointerButton::Primary);
                s.press(".tab.on .cross");
            }
            if name == "an answer that comes" {
                if !s.all(".pane.on .looks-up .to-end").is_empty() {
                    s.press(".pane.on .to-end");
                }
                // Instead of what was typed before.
                s.instead("stream 900");
                s.for_an_agent();
                s.key(Key::Enter, Modifiers::default());
                s.until("it comes", |s| s.window.nova.desk.running().len() == if work { AGENTS + 1 } else { 1 });
            }
            for hz in [60, 120] {
                s.live(400.0, |_, _| ());
                let felt = feels(&mut s, hand, hz);
                s.over_nothing();
                let late = felt.works.iter().filter(|it| **it > 1000.0 / hz as f64).count();
                let when = if work { "ten write" } else { "at rest" };
                table += &format!(
                    "| {name} | {when} | {hz} | {} | {late} | {:.2}, {:.2}, {:.2} | {:.1}, {:.1} | {:.1} |\n",
                    felt.works.len(),
                    of(&felt.works, 0.5),
                    of(&felt.works, 0.95),
                    of(&felt.works, 1.0),
                    of(&felt.ways, 0.5),
                    of(&felt.ways, 1.0),
                    of(&felt.draws, 0.5),
                );
                all.push(json!({ "moment": name, "when": when, "hz": hz, "late": late, "works": felt.works, "ways": felt.ways, "draws": felt.draws }));
            }
            if name == "opening a session" {
                s.window.nova.act_then_type(|d| d.run(Command::Reopen));
            }
        }
    }
    println!("{table}");
    notes("how-nova-feels", &table);
    if let Some(to) = std::env::var_os("NOVA_FEEL") {
        std::fs::write(to, json!(all).to_string()).unwrap();
    }
}
