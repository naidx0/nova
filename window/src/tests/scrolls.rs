//! What it takes to go through a long talk while agents write: for each way of scrolling, how long a picture is worked on from
//! what the hand did until it is drawn, how many of them come too late for a screen of 60 a second, and how even they come.

use std::time::{Duration, Instant};

use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, ScrollPhase};
use stencil_window::perf::thread_cpu_ms;

use super::{Screen, notes};
use crate::talk::tests::page_png;

const APART: f64 = 1000.0 / 60.0;

/// One turn of a day of work: words, steps, a long piece of code, a table, a picture.
fn turn(n: usize, steps: usize, picture: &str) -> String {
    let steps: String = (0..steps)
        .map(|k| format!("read src/part-{n}/till-{k}.ts\nran npm test {n} {k} => ok, {k} of {k}\n"))
        .collect();
    let code: String = (0..60)
        .map(|k| format!("    let sum_{k} = total(&basket[{k}..], Some(\"part {n}\"))?; // what line {k} comes to\\n"))
        .collect();
    let rows: String =
        (0..20).map(|k| format!("| part {n}.{k} | takes a piece as soon as it is there | {k}.{n} ms |\\n")).collect();
    let words =
        "The reader takes a piece as soon as it is there, and **never** waits for a second one, see `src/reader.rs`. "
            .repeat(5);
    format!(
        "{steps}say Part {n}. {words}\\n\\n```rust\\n{code}```\\n\\n{words}\\n\\n| Part | What it does | After |\\n|---|---|---:|\\n\
         {rows}\\n![the shop]({picture})\\n\\n- {words}\\n- {words}"
    )
}

/// A talk of so many turns, and in it an agent that writes at its end. `others` write in other sessions.
fn long(turns: usize, others: usize) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    for n in 0..others {
        s.say(&format!("say Begun {n}.\nstream 900 large"));
        s.until("another works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    for n in 0..turns {
        let picture = page_png(&s, &format!("shop-{n}.png"), [40 + 7 * n as u8, 90, 160, 255]);
        s.does(InputEvent::Text(turn(n, 25, &picture)));
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.until("a turn is over", |s| {
            s.window.nova.desk.running().len() == others && s.says(".answer").contains(&format!("Part {n}. "))
        });
    }
    s.say("stream 900 large");
    s.until("all write", |s| s.window.nova.desk.running().len() == others + 1);
    s.window.ui.blur();
    s.draw();
    s
}

/// What the hand does before the picture `n`.
type Hand = fn(&mut Screen, NodeId, usize);

fn wheel(s: &mut Screen, talk: NodeId, dy: f32, precise: bool) {
    let ((x, y), phase, mods) = (s.middle(talk), ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise, phase, momentum: phase, mods });
}

/// Up for four seconds, down for two, and up again.
fn way(n: usize) -> f32 {
    if n / 120 % 3 == 2 { 1.0 } else { -1.0 }
}

const HANDS: [(&str, Hand); 5] = [
    ("nothing, it stands at the end", |_, _, _| {}),
    ("a wheel, ten steps a second", |s, talk, n| {
        if n.is_multiple_of(6) {
            wheel(s, talk, 100.0 * way(n), false);
        }
    }),
    ("a touchpad", |s, talk, n| wheel(s, talk, 45.0 * way(n), true)),
    ("a throw", |s, talk, n| wheel(s, talk, 400.0 * way(n), true)),
    ("the bar at its side", |s, talk, n| {
        let [x, y, w, h] = s.rect(talk);
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        let at = (x + w - 5.0, y + h * (0.95 - 0.9 * ((n % 240) as f32 / 120.0 - 1.0).abs()));
        s.does(InputEvent::PointerMove { x: at.0, y: at.1, pointer, mods });
        if n == 0 {
            s.does(InputEvent::PointerDown { x: at.0, y: at.1, button, clicks: 1, pointer, mods });
        }
    }),
];

/// `NOVA_PICTURES=<folder> cargo nextest run --run-ignored all -E 'test(how_a_long_talk_scrolls)'` writes the table there.
/// `NOVA_TURNS=28`: of 50 steps each. `NOVA_OTHERS=4`, `NOVA_SECONDS=12`, `NOVA_ONLY=wheel`.
#[test]
#[ignore = "a measurement"]
fn how_a_long_talk_scrolls() {
    let set = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let number = |name, or| set(name, or).parse::<usize>().unwrap();
    let (turns, others, seconds, only) =
        (number("NOVA_TURNS", "28"), number("NOVA_OTHERS", "4"), number("NOVA_SECONDS", "12"), set("NOVA_ONLY", ""));
    let mut s = long(turns, others);
    let mut table = "| The hand | pictures a second | worked out, ms: middle, 19 of 20, worst | drawn, ms: middle, 19 of 20, worst | from the hand to the picture, ms: middle, 19 of 20, worst | of so many worked on for more than 8 ms, 16.7 ms | points gone |\n|---|---|---|---|---|---|---|\n".to_owned();
    for (name, hand) in HANDS.into_iter().filter(|it| it.0.contains(&only)) {
        if !s.all(".looks-up .to-end").is_empty() {
            s.press(".to-end");
        }
        s.run(1500.0);
        let (mut works, mut draws, mut whole, mut went) = (vec![], vec![], vec![], 0.0);
        let (from, begins, mut next) = (Instant::now(), s.now, s.now);
        let ms = || from.elapsed().as_secs_f64() * 1000.0;
        let (talk, list) = (s.one(".pane.on .talk-scroll"), s.one(".pane.on .talk-rows"));
        let each = std::env::var_os("NOVA_EACH").is_some();
        for n in 0..seconds * 60 {
            next = (next + APART).max(begins + ms());
            std::thread::sleep(Duration::from_secs_f64((next - begins - ms()).max(0.0) / 1000.0));
            let (at, used, y) = (Instant::now(), thread_cpu_ms(), s.window.ui.node(talk).scroll.y);
            let had = s.window.ui.mounted_items(list);
            hand(&mut s, talk, n);
            s.pictures.invalidate();
            s.goes_to_picture(next);
            let worked = thread_cpu_ms();
            if s.window.ui.needs_paint() {
                s.draw();
                works.push(worked - used);
                draws.push(thread_cpu_ms() - worked);
                whole.push(at.elapsed().as_secs_f64() * 1000.0);
                let has = s.window.ui.mounted_items(list);
                let new = has.clone().filter(|it| !had.contains(it)).count();
                if each && (new > 0 || worked - used > 4.0) {
                    let gone = had.clone().filter(|it| !has.contains(it)).count();
                    println!(
                        "{name} {n}: {:.1} ms, {new} rows came, {gone} went, {} are there",
                        worked - used,
                        has.len()
                    );
                }
            }
            went += (s.window.ui.node(talk).scroll.y - y).abs();
        }
        let (long, button) = (ms() / 1000.0, PointerButton::Primary);
        s.does(InputEvent::PointerUp {
            x: 700.0,
            y: 300.0,
            button,
            pointer: Pointer::default(),
            mods: Modifiers::default(),
        });
        let all = |all: &mut Vec<f64>| {
            all.sort_by(f64::total_cmp);
            let at = |part: f64| all[((all.len() as f64 * part) as usize).min(all.len() - 1)];
            format!("{:.2}, {:.2}, {:.2}", at(0.5), at(0.95), at(1.0))
        };
        let late = [8.0, APART].map(|most| works.iter().zip(&draws).filter(|it| it.0 + it.1 > most).count());
        let row = format!(
            "| {name} | {:.1} | {} | {} | {} | {}: {}, {} | {went:.0} |",
            whole.len() as f64 / long,
            all(&mut works),
            all(&mut draws),
            all(&mut whole),
            whole.len(),
            late[0],
            late[1],
        );
        println!("{row}");
        table += &(row + "\n");
    }
    notes("how-a-long-talk-scrolls", &table);
}
