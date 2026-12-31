//! What a very long talk of work on code costs: as it opens, as one scrolls it, and as its newest answer comes.

use nova_model::{Body, Call, CallState, Changes, Down, Ended, Item, ItemId, RunId, Said, Sent, Tool, Who};

use super::tests::{talk, thing};
use crate::tests::Screen;

const TURNS: u64 = 2_000;

/// The turns `from..to`, each with tests before and after a change of two files.
fn turns(of: nova_model::ThingId, rev: u64, from: u64, to: u64) -> Vec<Item> {
    let ran = |result: &str, out: &str, state| {
        let (target, result, out) = ("npm test".into(), result.into(), out.into());
        Body::Call(Call { tool: Tool::Run, target, result, out, state, took: Some(900), ..Call::default() })
    };
    let wrote = |target: &str| {
        let changes = Some(Changes { files: 1, added: 2, removed: 1 });
        let out = "@@ +12\n-  return a\n+  const b = a\n+  return b\n".into();
        Body::Call(Call {
            tool: Tool::Write,
            target: target.into(),
            out,
            changes,
            state: CallState::Done,
            ..Call::default()
        })
    };
    let turn = |n: u64| {
        let said = Said {
            by: Who::Me,
            text: format!("Please do number {n}"),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        [
            Body::Said(said),
            ran(
                "1 failed, 47 passed",
                "✕ a week adds up (4 ms)\nTests: 1 failed, 47 passed, 48 total\nTook 612 ms",
                CallState::Failed,
            ),
            wrote("src/a.ts"),
            wrote("src/b.ts"),
            ran("48 passed", "Tests: 48 passed, 48 total\nTook 214 ms", CallState::Done),
            Body::Words { text: format!("Number {n} is done, and both places ask the same one."), done: true },
            Body::Ended(Ended { took: 9_000, ..Ended::default() }),
        ]
    };
    let mut all = vec![];
    for n in from..to {
        let run = Some(RunId::new());
        for (i, body) in turn(n).into_iter().enumerate() {
            let n = n * 7 + i as u64 + 1;
            all.push(Item { id: ItemId::new(), thing: of, n, rev, at: n as i64 * 1_000, run, stands: None, body });
        }
    }
    all
}

/// In milliseconds: in the middle, and of 95 in 100.
fn took(s: &mut Screen, times: usize, mut does: impl FnMut(&mut Screen, usize)) -> String {
    let mut all: Vec<f64> = (0..times)
        .map(|n| {
            let began = std::time::Instant::now();
            does(s, n);
            s.frame();
            began.elapsed().as_secs_f64() * 1_000.0
        })
        .collect();
    all.sort_by(f64::total_cmp);
    format!("{:.2} in the middle, {:.2} of 95 in 100", all[times / 2], all[times * 95 / 100])
}

/// `cargo test -- --ignored --exact --nocapture`, in turns with the version before.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_a_talk_of_two_thousand_turns_takes() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let of = thing(&s);
    let rev = s.window.nova.desk.thing(of).unwrap().rev + 10;
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let items = turns(of, rev, 0, TURNS);
    let down = Down::Items { thing: of, rev, items, older: Some(false), anew: true };
    let began = std::time::Instant::now();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.frame();
    let opens = began.elapsed().as_secs_f64() * 1_000.0;
    s.run(500.0);
    let up = took(&mut s, 400, |s, n| s.wheel(".talk-scroll", if n / 20 % 4 < 3 { -400.0 } else { 400.0 }));
    // A turn more, thing by thing, as it comes.
    let mut more = turns(of, rev + 1, TURNS, TURNS + 12).into_iter();
    let comes = took(&mut s, 80, |s, _| {
        let items = more.next().into_iter().collect();
        s.window
            .nova
            .act(|d| d.hear(nova_desk::HERE, Down::Items { thing: of, rev: rev + 1, items, older: None, anew: false }));
    });
    println!("TOOK ms, {TURNS} turns: opens {opens:.1}; scrolls {up}; one more thing {comes}");
}
