//! An agent makes its memory smaller: one quiet line in the talk, the same for each program, and one over the box meanwhile.

use nova_model::{Body, Call, CallState, Down, Ended, Fill, Item, ItemId, Mark, Row, Said, Sent, Tool, Who, Why, Work};
use serde_json::{Value, json};
use stencil_ui::PointerButton;

use super::tests::thing;
use crate::tests::Screen;

/// As engines write it, also those of before.
const NOTE: &str = "The agent has shortened its memory. Of what stands above it knows only a summary now.";
const OF_GROK: &str = "Earlier messages are summed up now. Grok Build gives the new size with its next answer.";
const LINE: &str = "Shortening its memory";
const SUMMARY: &str = "1. Primary request: the receipt and the till differ by a cent.\n2. Found: the receipt rounds every line, the till rounds once.\n3. Changed: src/receipt.ts rounds at the end.\n4. Next: the export for the accountant still has its own sum.";

fn is(body: Body) -> Value {
    json!({"body": body})
}

fn note(says: &str) -> Value {
    json!({"body": {"note": says}})
}

fn compacted() -> Value {
    json!({"body": {"note": NOTE}, "compacted": {"was": 182_000, "now": 24_000, "says": SUMMARY}})
}

fn words(text: &str) -> Value {
    is(Body::Words { text: text.into(), done: true })
}

fn mine(text: &str) -> Value {
    is(Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    }))
}

fn did(tool: Tool, target: &str, result: &str) -> Value {
    let (target, result, took) = (target.into(), result.into(), Some(400));
    is(Body::Call(Call { tool, target, result, state: CallState::Done, took, ..Call::default() }))
}

fn ended() -> Value {
    is(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }))
}

fn puts(s: &mut Screen, all: Vec<Value>, rev: u64) {
    let (thing, start) = (thing(s), crate::nova::now() - 300_000);
    let item = |(mut it, n): (Value, i64)| -> Item {
        let more =
            json!({"id": ItemId::new(), "thing": thing, "n": n, "rev": rev, "at": start + n * 3_000, "run": null});
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(it).unwrap()
    };
    let items = all.into_iter().zip(1..).map(item).collect();
    let down = Down::Items { thing, rev, items, older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(600.0);
}

fn screen() -> Screen {
    let mut s = Screen::new();
    s.say("full 91\nsay Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s
}

/// Its session is as its engine says it from now on.
fn becomes(s: &mut Screen, to: impl FnOnce(&mut nova_model::Thing)) {
    let mut it = s.window.nova.desk.thing(thing(s)).unwrap().clone();
    to(&mut it);
    it.rev += 1_000;
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false }));
    s.run(400.0);
}

/// One turn, its memory gets smaller while it rests, and another turn.
fn between(line: Value) -> Vec<Value> {
    vec![
        mine("The receipt and the till differ by a cent. Find out why."),
        did(Tool::Read, "src/receipt.ts", "80 lines"),
        did(Tool::Run, "npm test receipt", "12 passed"),
        words("Both show the same total now. The export still differs by a cent."),
        ended(),
        line,
        mine("Then mend the export too."),
        did(Tool::Read, "src/export.ts", "60 lines"),
        words("The export takes the same sum now."),
        ended(),
    ]
}

/// It gets smaller in the middle of the work.
fn within(line: Value) -> Vec<Value> {
    vec![
        mine("The receipt and the till differ by a cent. Find out why."),
        words("I'll find where the cent goes missing."),
        did(Tool::Read, "src/receipt.ts", "80 lines"),
        did(Tool::Search, "round(", "14 lines"),
        line,
        did(Tool::Read, "src/till.ts", "90 lines"),
        did(Tool::Run, "npm test receipt", "12 passed"),
    ]
}

fn row(s: &Screen) -> stencil_ui::NodeId {
    let all: Vec<_> = s
        .all(".talk-row")
        .into_iter()
        .filter(|it| s.window.ui.text_content(*it).contains("Memory compacted"))
        .collect();
    assert_eq!(all.len(), 1, "{}", s.text());
    all[0]
}

#[test]
fn a_memory_that_was_compacted_is_one_quiet_line_with_what_changed_at_its_right() {
    let mut s = screen();
    puts(&mut s, between(compacted()), 60);
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let row = row(&s);
        assert_eq!(s.window.ui.text_content(row), "Memory compacted182k to 24k tokens", "{wide}");
        let line = s.window.ui.query_all_in(row, ".work-line").unwrap()[0];
        let figure = s.window.ui.query_all_in(row, ".thing").unwrap()[0];
        let [all, line, figure] = [row, line, figure].map(|it| s.rect(it));
        assert!(line[3] <= 28.5, "{wide}: it is one line, and {line:?}");
        let [left, right] = [line[0] - all[0], all[0] + all[2] - line[0] - line[2]];
        assert!((left - right).abs() < 1.0 && left <= 28.5, "{wide}: across the talk, and {line:?} in {all:?}");
        assert!((figure[0] + figure[2] - line[0] - line[2]).abs() < 1.0, "{wide}: {figure:?} ends in {line:?}");
    }
}

/// What lies in a talk since before reads the same, whichever program it was.
#[test]
fn what_an_older_engine_wrote_of_it_reads_the_new_way() {
    for says in [NOTE, OF_GROK] {
        let mut s = screen();
        puts(&mut s, between(note(says)), 60);
        let row = row(&s);
        assert_eq!(s.window.ui.text_content(row), "Memory compacted");
        let line = s.window.ui.query_all_in(row, ".work-line").unwrap()[0];
        assert!(s.window.ui.attr(line, "aria-expanded").is_none(), "there is nothing to open");
    }
}

#[test]
fn a_press_opens_the_summary_and_another_shuts_it() {
    let mut s = screen();
    puts(&mut s, between(compacted()), 60);
    assert!(!s.text().contains("Primary request"), "{}", s.text());
    for open in [true, false] {
        let line = s.window.ui.query_all_in(row(&s), ".work-line").unwrap()[0];
        s.press_with(line, PointerButton::Primary);
        s.run(600.0);
        assert_eq!(s.text().contains("the export for the accountant"), open, "{}", s.text());
    }
}

/// It is seen while it is the newest. Then it goes into the line of the work around it, as each other step does, and is found
/// there. Once that turn is over it is put away with it.
#[test]
fn it_folds_with_the_work_that_it_came_into() {
    let mut s = screen();
    puts(&mut s, within(compacted())[..5].to_vec(), 59);
    row(&s);
    // Three newer ones stand under it then (#755, number 182).
    let works = || [within(compacted()), vec![did(Tool::Read, "src/tax.ts", "30 lines")]].concat();
    puts(&mut s, works(), 60);
    // Those that came at once wait for a second until they have their place.
    crate::nova::WALL.set(Some(crate::nova::now() + 2_000));
    s.run(600.0);
    assert!(!s.text().contains("Memory compacted"), "{}", s.text());
    s.press(".told-quiet[aria-expanded=false]");
    s.run(600.0);
    row(&s);
    s.press(".told-quiet[aria-expanded=true]");
    s.run(600.0);
    assert_eq!(s.all(".told-chapter").len(), 1, "what it said first is still over all of it: {}", s.text());
    let mut all = works();
    all.extend([words("Both show the same total now."), ended()]);
    puts(&mut s, all, 61);
    let here = thing(&s);
    s.window.nova.act(|d| d.stand(here, u64::MAX));
    s.run(600.0);
    assert!(!s.text().contains("Memory compacted"), "{}", s.text());
    s.press(".took");
    s.run(600.0);
    super::tests::opens_parts(&mut s);
    row(&s);
}

/// The words that one reads stay where they are when it comes behind them.
#[test]
fn it_pushes_no_words_that_one_reads() {
    let mut s = screen();
    s.window.ui.set_viewport(1440.0, 4_000.0, 1.0);
    let all = between(compacted());
    puts(&mut s, all[..5].to_vec(), 60);
    let answer = |s: &mut Screen| s.rect(*s.all(".row-answer").last().unwrap())[1];
    let was = answer(&mut s);
    let thing = thing(&s);
    let it = json!({"id": ItemId::new(), "thing": thing, "n": 6, "rev": 61, "at": crate::nova::now(), "run": null,
        "body": {"note": NOTE}, "compacted": {"was": 182_000, "now": 24_000, "says": ""}});
    let items = vec![serde_json::from_value(it).unwrap()];
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 61, items, older: None, anew: false }));
    s.run(600.0);
    row(&s);
    assert!((answer(&mut s) - was).abs() < 0.6, "from {was} to {}", answer(&mut s));
}

/// Engines say it in the words of before, so that an older window knows them.
#[test]
fn while_it_does_so_the_line_over_the_box_says_compacting() {
    let mut s = screen();
    becomes(&mut s, |it| (it.mark, it.line) = (Mark::Working { work: Work::Think }, LINE.into()));
    let says = s.text();
    assert!(says.contains("Compacting memory") && !says.contains(LINE), "{says}");
}

#[test]
fn the_card_of_the_context_speaks_of_it_in_the_same_words() {
    let mut s = screen();
    puts(&mut s, between(compacted()), 60);
    let number = s.one(&format!("#says-context-{}", thing(&s)));
    s.press_with(number, PointerButton::Primary);
    s.run(400.0);
    assert_eq!(s.says(".foot-more .memory-now"), "Compact memory");
    assert!(s.each(".foot-fills").iter().any(|it| it.starts_with("Compacted")), "{:?}", s.each(".foot-fills"));
    assert!(!s.says(".foot-more").contains("horten"), "{}", s.says(".foot-more"));
}

/// `NOVA_PICTURES=<folder>`: all of it in each look, wide and narrow.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_memory_that_is_compacted() {
    let mut s = screen();
    let here = thing(&s);
    let over = |line| within(line).into_iter().chain([words("Both show the same total now."), ended()]).collect();
    let fill = Fill { used: 24_000, all: 200_000, shortens_at: Some(160_000), ..Fill::default() };
    let scenes: [(&str, Vec<Value>); 7] = [
        ("at-it", between(compacted())[..5].to_vec()),
        ("between", between(compacted())),
        ("opened", between(compacted())),
        ("of-grok", between(note(OF_GROK))),
        ("newest", within(compacted())[..5].to_vec()),
        ("within", within(compacted())),
        ("over", over(compacted())),
    ];
    for (at, (name, all)) in scenes.into_iter().enumerate() {
        becomes(&mut s, |it| {
            (it.mark, it.line, it.fill) = match name {
                "at-it" => (Mark::Working { work: Work::Think }, LINE.into(), Some(Fill { used: 182_000, ..fill })),
                "newest" | "within" => (Mark::Working { work: Work::Think }, "At work".into(), Some(fill)),
                _ => (Mark::Seen, "Good".into(), Some(fill)),
            }
        });
        puts(&mut s, all, 60 + at as u64);
        if name == "over" {
            s.window.nova.act(|d| d.stand(here, u64::MAX));
            s.run(400.0);
            s.press(".took");
            s.run(400.0);
            super::tests::opens_parts(&mut s);
        }
        if name == "opened" {
            let all = s.all(".talk-row .work-line");
            let its = all.into_iter().find(|it| s.window.ui.text_content(*it).contains("Memory compacted"));
            its.into_iter().for_each(|it| s.press_with(it, PointerButton::Primary));
        }
        for look in ["black", "night", "dusk"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.shots(&format!("compact-{name}-{look}"), &[(1440.0, 900.0), (480.0, 800.0)], 500.0);
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press_with(s.one(&format!("#says-context-{here}")), PointerButton::Primary);
    for look in ["black", "night", "dusk"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.shots(&format!("compact-card-{look}"), &[(1440.0, 900.0)], 500.0);
    }
}
