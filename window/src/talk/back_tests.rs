//! The way back to a talk: who reads further up finds the line that they read, and who reads the end sees the end, from the first
//! picture on, also when its agent worked on and its work went into lines meanwhile.
//!
//! `NOVA_SEED=7`: that talk alone. `NOVA_ROUNDS=200`: so many talks. `NOVA_EACH=1` says what each way back did.

use std::time::{Duration, Instant};

use nova_desk::{RowId, View};

use stencil_ui::{InputEvent, Key, Modifiers};

use super::rows::line_of;
use super::tests::thing;
use crate::pages::storm::Luck;
use crate::tests::Screen;

/// What stands in the talk and can be seen: which row, how far under the upper edge it begins, and how high it is.
pub(super) fn sight(s: &mut Screen) -> Vec<(RowId, f32, f32)> {
    let scroll = s.one(".pane.on .talk-scroll");
    let [_, top, _, high] = s.rect(scroll);
    let all = s.window.ui.query_all_in(scroll, ".talk-rows > *").unwrap();
    let mut all: Vec<_> = all
        .into_iter()
        .filter_map(|it| Some((line_of(&s.window.ui, it)?.0, s.rect(it))))
        .map(|(id, it)| (id, it[1] - top, it[3]))
        .filter(|it| it.1 + it.2 > 1.0 && it.1 < high)
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

/// How far under the lower edge the talk ends, or over it.
pub(super) fn under(s: &mut Screen) -> f32 {
    let (scroll, end) = (s.one(".pane.on .talk-scroll"), s.one(".pane.on .talk-end"));
    let ([_, top, _, high], [_, y, _, h]) = (s.rect(scroll), s.rect(end));
    y + h - top - high
}

/// So many steps of an agent, each with a number of its own.
pub(super) fn steps(luck: &mut Luck, n: &mut usize, many: usize) -> String {
    let mut all = String::new();
    for _ in 0..many {
        *n += 1;
        let long = "It takes a piece as soon as it is there, and never waits for a second one. ".repeat(1 + luck.to(9));
        all += &match luck.to(6) {
            0 | 1 => format!("read src/part-{n}.ts\n"),
            2 | 3 => format!("ran npm test {n} => 46 passed\n"),
            4 => format!("think Thought {n}. {long}\n"),
            // One that is higher than the page, and hard to guess.
            _ if luck.to(6) == 0 => {
                let lines = (0..20 + luck.to(60)).map(|it| format!("- point {it} of {n}\\n")).collect::<String>();
                format!("say These are all of them:\\n\\n{lines}\\n```rust\\nlet a = {n};\\n```\n")
            }
            _ => format!("say I look at {n}. {long}\n"),
        };
    }
    all
}

/// All of it at once: typed letter by letter a long script takes most of the time.
pub(super) fn says(s: &mut Screen, script: String) {
    s.does(InputEvent::Text(script));
    s.for_an_agent();
    s.key(Key::Enter, Modifiers::default());
}

pub(super) fn rests(s: &Screen) -> bool {
    s.window.nova.desk.running().is_empty()
}

/// One goes away and comes back so often. Gives how far the most what one read stood from its place, in points, and what did.
fn storm(seed: u64) -> (f32, Vec<String>) {
    let each = std::env::var_os("NOVA_EACH").is_some();
    let mut luck = Luck((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    let mut n = 0;
    for turn in 0..3 {
        let many = 3 + luck.to(20);
        let script = steps(&mut luck, &mut n, many);
        says(&mut s, format!("{script}say Turn {turn} is over."));
        s.until("a turn is over", |s| s.says(".answer").contains(&format!("Turn {turn} is over.")) && rests(s));
    }
    let talk = thing(&s);
    let (mut most, mut faults) = (0.0_f32, vec![]);
    for round in 0..6 {
        let before = 1 + luck.to(20);
        let many = [0, 3, 10, 40, 120, 300][luck.to(6)];
        let (first, then) = (steps(&mut luck, &mut n, before), steps(&mut luck, &mut n, many));
        s.press(".pane.on .field");
        says(&mut s, format!("{first}say Round {round} is held.\nhold go-{round}\n{then}say Round {round} is over."));
        s.until("it holds", |s| s.says(".answer").contains(&format!("Round {round} is held.")));
        s.window.ui.blur();
        if luck.to(4) > 0 {
            let far = 100 + luck.to(3_500);
            s.wheel(".pane.on .talk-scroll", -(far as f32));
        }
        s.run(1_500.0);
        let was = sight(&mut s);
        let reads_end = under(&mut s) < 2.0;
        s.press("#new-tab");
        s.run(300.0);
        let late = luck.to(3);
        if late < 2 {
            s.goes_on(&format!("go-{round}"));
        }
        if late == 0 {
            s.until("all of it is over", rests);
            s.run(300.0);
        }
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        let mut worst = (0.0_f32, String::new());
        let mut picture = 0;
        // As much time goes by in here as at the engine, or its answer comes late by the clock of the pictures.
        let (from, start) = (Instant::now(), s.now);
        while picture < 90 || !rests(&s) {
            let told = picture > 0 && !s.window.nova.desk.catches_up(talk);
            s.keeps_time(from, start);
            std::thread::sleep(Duration::from_millis(4));
            if late == 2 && picture == 2 {
                s.goes_on(&format!("go-{round}"));
            }
            assert!(picture < 5_000, "it never comes to its end");
            // What comes while one is there is news, and it glides up as ever.
            let off = if reads_end && late > 0 && told {
                (0.0, String::new())
            } else if reads_end {
                (under(&mut s).abs(), "the end".to_owned())
            } else {
                let now = sight(&mut s);
                let ids: Vec<_> = s.window.nova.desk.row_ids(talk).map(|it| it.0).collect();
                // The first row that one saw and that is still there.
                match was.iter().find(|it| ids.contains(&it.0)) {
                    Some(it) => {
                        let is = now.iter().find(|now| now.0 == it.0);
                        (is.map_or(9_999.0, |is| (is.1 - it.1).abs()), format!("{:?}", it.0.part))
                    }
                    None => (9_999.0, "all of it went".into()),
                }
            };
            if off.0 > worst.0 {
                worst = (off.0, format!("{} in picture {picture}", off.1));
            }
            picture += 1;
        }
        let says = format!(
            "seed {seed}, round {round}: {many} came {}, {}: {:.1} at {}, {} rows, saw {:?}",
            ["meanwhile", "with the press", "after it"][late],
            if reads_end { "at the end" } else { "further up" },
            worst.0,
            worst.1,
            s.window.nova.desk.rows(talk),
            was.iter().map(|it| it.0.part).collect::<Vec<_>>(),
        );
        if each {
            println!("{says}");
        }
        if worst.0 > 1.0 {
            faults.push(says);
        }
        most = most.max(worst.0);
        s.wheel(".pane.on .talk-scroll", 100_000.0);
        s.run(1_000.0);
    }
    (most, faults)
}

/// An answer of many pages is being written. One reads at its beginning, leaves, and it is twice as long when one comes back.
#[test]
fn an_answer_that_is_written_on_meanwhile_moves_nothing_that_one_reads_in_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    let lines = |from: usize| (from..from + 60).map(|n| format!("- point {n}\\n")).collect::<String>();
    says(&mut s, format!("say These are all:\\n\\n{}\nhold go\nmore {}\nhold end\n", lines(0), lines(60)));
    s.until("the first half is there", |s| s.says(".answer").contains("point 59"));
    s.run(1_500.0);
    let talk = thing(&s);
    s.wheel(".pane.on .talk-scroll", -700.0);
    s.run(500.0);
    let at = |s: &mut Screen| sight(s).first().map(|it| (it.0, it.1)).unwrap();
    let was = at(&mut s);
    assert!(was.1 < -200.0 && under(&mut s) > 300.0, "one reads inside of it: {was:?}");
    s.press("#new-tab");
    s.run(300.0);
    s.goes_on("go");
    s.run(600.0);
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    let mut all = vec![];
    for _ in 0..90 {
        s.frame();
        std::thread::sleep(Duration::from_millis(4));
        all.push(at(&mut s));
    }
    assert!(s.says(".answer").contains("point 119"), "it was written on");
    let off = all.iter().map(|it| if it.0 == was.0 { (it.1 - was.1).abs() } else { 9_999.0 }).fold(0.0, f32::max);
    assert!(off < 1.0, "{off} points off: {was:?}, {:?}", all.iter().step_by(15).collect::<Vec<_>>());
}

#[test]
fn who_comes_back_finds_what_they_read_in_the_first_picture() {
    let number = |name: &str| std::env::var(name).ok().and_then(|it| it.parse::<u64>().ok());
    // In the sixth a row that one reads gets higher meanwhile, in a pane as wide as before.
    let seeds: Vec<_> = match (number("NOVA_SEED"), number("NOVA_ROUNDS")) {
        (Some(own), _) => vec![own],
        (None, Some(many)) => (0..many).collect(),
        (None, None) => vec![0, 1, 2, 5],
    };
    let all: Vec<_> = seeds.into_iter().map(storm).collect();
    let most = all.iter().map(|it| it.0).fold(0.0, f32::max);
    let faults: Vec<_> = all.into_iter().flat_map(|it| it.1).collect();
    println!("the largest jump: {most:.1} points, {} faults", faults.len());
    assert!(faults.is_empty(), "{faults:#?}");
}
