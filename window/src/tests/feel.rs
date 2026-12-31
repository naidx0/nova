//! How Nova feels, as one table: what a person does all day, each at rest and while ten agents write, and for a screen of 60
//! pictures a second and of 120. And what it holds in memory after each, and after thirty times the same.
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

use super::{Screen, notes, renders};

/// So many sessions stand in the list, each in a tab. While they work, each of them writes.
const AGENTS: usize = 10;
/// How long a moment is looked at: every hand is back where it began by then.
const SECONDS: f64 = 4.0 / 3.0;
/// A press lasts so many pictures of a screen of 60.
const HELD: usize = 4;

// Nobody waits for a picture where only what stays is counted.
thread_local!(static HURRIES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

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
    let code: String = (0..60)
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

const MOMENTS: [(&str, Hand); 10] = [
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
    ("changing tabs", |s, n, beat| presses(s, n, beat, 20, &[((".tab", "Short"), SHORT), ((".tab", "till-0"), LONG)])),
    ("a long talk", |s, n, beat| {
        let talk = s.one(".pane.on .talk-scroll");
        let ((x, y), phase) = (s.middle(talk), ScrollPhase::default());
        let dy = if n / (20 * beat) % 2 == 0 { -60.0 } else { 60.0 } / beat as f32;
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
    // One takes the tab in front from one end of the row to the other, and back.
    ("a tab across the row", |s, n, beat| {
        const LEG: usize = 40;
        const GOES: usize = 32;
        let (leg, part) = (n / (LEG * beat), n % (LEG * beat));
        let places = s.all(".tab-place:not(.bye)");
        let [x, top, wide, high] = s.rect(s.one("#tabs"));
        let y = top + high / 2.0;
        let each = s.rect(places[0])[2].min(wide / places.len() as f32);
        let ends = [x + each * (places.len() as f32 - 0.5), x + each * 0.5];
        let way = (part as f32 / (GOES * beat) as f32).min(1.0);
        let x = ends[leg % 2] + (ends[1 - leg % 2] - ends[leg % 2]) * way;
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        // What the hand holds lies over the row.
        let lies = |s: &Screen| s.all(".carried").first().map(|it| s.seen(*it)[0]);
        let had = lies(s);
        if part <= GOES * beat {
            s.does(InputEvent::PointerMove { x, y, pointer, mods });
        }
        if part == 0 {
            s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        } else if part == GOES * beat {
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        }
        (had.is_some() && part < GOES * beat).then(|| Asks::For(Box::new(move |s| lies(s) != had)))
    }),
    ("the list of sessions", |s, n, beat| {
        let part = n % (20 * beat);
        let opened = |s: &Screen| {
            s.window.ui.attr(s.one("#default"), "aria-expanded").and_then(|it| it.text().map(|it| it == "true"))
        };
        let (head, had) = (s.one("#default"), opened(s));
        if part == 0 || part == HELD * beat {
            at(s, head, part == 0);
        }
        (part == HELD * beat).then(|| Asks::For(Box::new(move |s| opened(s) != had)))
    }),
    (COMES, |_, _, _| None),
    (UNDER_CODE, |_, _, _| None),
];

/// In a talk of its own, and at the end of one with 480 lines of code.
const COMES: &str = "an answer that comes";
const UNDER_CODE: &str = "an answer under much code";

/// What has to be there for this moment.
fn readies(s: &mut Screen, name: &str, working: usize) {
    if name == "opening a session" {
        let short = s.all(".tab").into_iter().find(|it| s.window.ui.text_content(*it).contains("Short")).unwrap();
        s.press_with(short, PointerButton::Primary);
        s.press(".tab.on .cross");
    }
    if ![COMES, UNDER_CODE].contains(&name) {
        return;
    }
    if name == COMES {
        s.press("#new-tab");
    } else if !s.all(".pane.on .looks-up .to-end").is_empty() {
        s.press(".pane.on .to-end");
    }
    s.press(".pane.on .field");
    // Instead of what was typed before.
    s.instead("stream 900");
    s.for_an_agent();
    s.key(Key::Enter, Modifiers::default());
    s.until("it comes", |s| s.window.nova.desk.running().len() == working + 1);
}

/// And what has to be there for the next one.
fn over(s: &mut Screen, name: &str, working: usize) {
    if name == "opening a session" {
        s.window.nova.act_then_type(|d| d.run(Command::Reopen));
        s.run(400.0);
        let long = s.all(".tab").into_iter().find(|it| s.window.ui.text_content(*it).contains("till-0")).unwrap();
        s.press_with(long, PointerButton::Primary);
    }
    if name == COMES || name == UNDER_CODE {
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.stop(thing));
        s.until("it stopped", |s| s.window.nova.desk.running().len() == working);
    }
    if name == COMES {
        s.press(".tab.on .cross");
    }
}

/// What this program holds, in MB. The engine is in it, and on Linux what stands in for a graphics card.
fn holds() -> f64 {
    #[cfg(target_os = "linux")]
    let bytes = {
        let said = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = said.lines().find_map(|it| it.strip_prefix("RssAnon:")).unwrap();
        line.trim().trim_end_matches(" kB").parse::<u64>().unwrap() << 10
    };
    #[cfg(not(target_os = "linux"))]
    let bytes = {
        let own = std::process::id();
        nova_host::takes::programs().into_iter().find(|it| it.id == own).unwrap().bytes
    };
    bytes as f64 / 1e6
}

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

/// Where no graphics card is, a processor makes each dot, and that takes longer than all that is asked here. So it gets a small
/// piece to make, and all that Nova does for it stays.
fn draws(s: &mut Screen) {
    if !cfg!(target_os = "linux") {
        s.draw();
        return;
    }
    let (gpu, renderer) = s.draws.get_or_insert_with(renders);
    let ui = &mut s.window.ui;
    let (scale, ground) = (ui.scale, ui.canvas_color());
    let (scene, fonts) = ui.frame(gpu, renderer);
    renderer.render_offscreen(gpu, scene, fonts, 64, 64, scale, ground);
    gpu.wait_idle();
}

/// A screen that shows `hz` pictures a second, in real time, for the engine works in it as well.
fn feels(s: &mut Screen, hand: Hand, hz: usize, seconds: f64) -> Felt {
    let (apart, beat, many) = (1000.0 / hz as f64, hz / 60, (seconds * hz as f64).round() as usize);
    s.window.rate.screen = hz as f64;
    let (from, begins, mut next, mut felt) = (Instant::now(), s.now, s.now, Felt::default());
    let ms = || from.elapsed().as_secs_f64() * 1000.0;
    let mut waits: Option<(f64, Shows)> = None;
    let hurries = HURRIES.get();
    // Held back on purpose, to see that it is noticed.
    let back = std::env::var("NOVA_FEEL_BACK").ok().and_then(|it| it.parse().ok()).unwrap_or(0.0);
    for n in 0..many {
        if hurries {
            next += apart;
        } else {
            next = (next + apart).max(begins + ms());
            std::thread::sleep(Duration::from_secs_f64((next - begins - ms()).max(0.0) / 1000.0));
        }
        let used = thread_cpu_ms();
        match (hand(s, n, beat), &mut waits) {
            // One that nobody waits for any more counts for as long as that was.
            (Some(Asks::For(shows)), _) => felt.ways.extend(waits.replace((next, shows)).map(|it| next - it.0)),
            (Some(Asks::Again), Some(since)) => since.0 = next,
            _ => {}
        }
        while back > 0.0 && thread_cpu_ms() - used < back {
            std::hint::spin_loop();
        }
        s.pictures.invalidate();
        s.goes_to_picture(next);
        let worked = thread_cpu_ms() - used;
        if s.window.ui.needs_paint() && !(hurries && n % 8 > 0) {
            let used = thread_cpu_ms();
            draws(s);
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
        let working = if work { AGENTS } else { 0 };
        for (name, hand) in MOMENTS.into_iter().filter(|it| it.0.contains(&only)) {
            println!("{name}");
            readies(&mut s, name, working);
            for hz in [60, 120] {
                s.live(200.0, |_, _| ());
                let felt = feels(&mut s, hand, hz, SECONDS);
                s.over_nothing();
                let late = felt.works.iter().filter(|it| **it > 1000.0 / hz as f64).count();
                let when = if work { "ten write" } else { "at rest" };
                let way = if felt.ways.is_empty() {
                    String::new()
                } else {
                    format!("{:.1}, {:.1}", of(&felt.ways, 0.5), of(&felt.ways, 1.0))
                };
                table += &format!(
                    "| {name} | {when} | {hz} | {} | {late} | {:.2}, {:.2}, {:.2} | {way} | {:.1} |\n",
                    felt.works.len(),
                    of(&felt.works, 0.5),
                    of(&felt.works, 0.95),
                    of(&felt.works, 1.0),
                    of(&felt.draws, 0.5),
                );
                all.push(json!({ "moment": name, "when": when, "hz": hz, "late": late, "works": felt.works, "ways": felt.ways, "draws": felt.draws }));
            }
            over(&mut s, name, working);
        }
    }
    println!("{table}");
    notes("how-nova-feels", &table);
    tells("NOVA_FEEL", &all);
}

fn tells(to: &str, all: &[serde_json::Value]) {
    if let Some(to) = std::env::var_os(to) {
        std::fs::write(to, json!(all).to_string()).unwrap();
    }
}

/// What comes and goes must not add up. Once is until each hand is back where it began, and then thirty times that.
#[test]
#[ignore = "a measurement"]
fn what_nova_holds_after_it() {
    let only = std::env::var("NOVA_ONLY").unwrap_or_default();
    let mut table = "| | after it, MB | after thirty times, MB |\n|---|---|---|\n".to_owned();
    let mut all = vec![];
    let mut s = begins(false);
    for (name, hand) in MOMENTS.into_iter().filter(|it| it.0.contains(&only)) {
        readies(&mut s, name, 0);
        // An answer comes as fast as its agent says it.
        let (hurries, once) = if [COMES, UNDER_CODE].contains(&name) { (false, 0.4) } else { (true, SECONDS) };
        HURRIES.set(hurries);
        feels(&mut s, hand, 60, once);
        let first = holds();
        (1..30).for_each(|_| _ = feels(&mut s, hand, 60, once));
        let last = holds();
        HURRIES.set(false);
        s.over_nothing();
        over(&mut s, name, 0);
        table += &format!("| {name} | {first:.1} | {last:.1} |\n");
        all.push(json!({ "moment": name, "once": first, "thirty": last }));
    }
    println!("{table}");
    notes("what-nova-holds", &table);
    tells("NOVA_HOLDS", &all);
}
