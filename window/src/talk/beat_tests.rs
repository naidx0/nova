//! One left edge and one beat (decided 64): where every kind of line in a talk begins, and how far it stands from the one
//! above it, as the window draws it. Nothing here is read from the sheet. `beat.md` has the numbers of today beside this file,
//! and a line that begins elsewhere or takes another distance is red. `NOVA_PICTURES=<folder>` writes what is so now.

use std::collections::HashMap;

use nova_model::rooms::{Shared, SharedIs};
use nova_model::tools::{Did, What};
use nova_model::{
    Ask, AskId, AskKind, AskState, Body, Call, CallState, Changes, Choice, Ended, ItemId, Person, PersonId, Phase,
    Plan, RunId, Said, Sent, Step, StepState, ThingId, Tool, Wants, Who, Why,
};
use stencil_ui::css::Property;
use stencil_ui::{NodeId, TextPos};

use super::stream_tests::{Told, words};
use super::tests::{later, opens_work, page_png};
use crate::tests::Screen;

const WIDE: [(f32, f32); 3] = [(480.0, 4000.0), (860.0, 4000.0), (1440.0, 4000.0)];

/// What one sees of something: its edges at the left, above, at the right and below.
type Ink = [f32; 4];

fn both(a: Ink, b: Ink) -> Ink {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// All that is seen under this node: its words, its signs, and whatever has a ground of its own as a whole.
fn inks(s: &mut Screen, from: NodeId, but: &str) -> Vec<Ink> {
    let (mut all, mut next) = (vec![], vec![from]);
    while let Some(node) = next.pop() {
        let ui = &mut s.window.ui;
        if ui.node(node).is_text() {
            let says = ui.text_content(node);
            if !says.trim().is_empty() {
                let [a, b] = [0, says.len()].map(|at| TextPos::new(ui, node, at));
                all.extend(ui.text_rects(a, b).iter().map(|it| [it.x, it.y, it.x + it.w, it.y + it.h]));
            }
            continue;
        }
        if !ui.visible(node) || node != from && !but.is_empty() && ui.matches(node, but) {
            continue;
        }
        let style = &ui.node(node).style().computed;
        if style.number(Property::Opacity).is_some_and(|it| it < 0.05) {
            continue;
        }
        let ground = style.color(Property::BackgroundColor).a() > 0.0 && !ui.matches(node, ".talk-row");
        let it = ui.rect(node).raw();
        if (ground || ui.matches(node, ".ico, .seen-stage, .dots")) && it.w > 1.0 && it.h > 1.0 {
            all.push([it.x, it.y, it.x + it.w, it.y + it.h]);
            continue;
        }
        let children: Vec<_> = ui.children(node).iter().copied().collect();
        // A sign that is painted has nothing under it.
        if children.is_empty() && (8.0..40.0).contains(&it.w) && (8.0..40.0).contains(&it.h) {
            all.push([it.x, it.y, it.x + it.w, it.y + it.h]);
        }
        next.extend(children);
    }
    all
}

/// One line of the table.
struct Line {
    what: String,
    /// What a person says stands at the right, and nobody asks where it begins.
    mine: bool,
    ink: Ink,
}

/// What each kind is called for a person, by the class of its row.
const KINDS: [(&str, &str); 25] = [
    ("row-mine", "Your message"),
    ("row-said", "Message of somebody else"),
    ("row-answer", "Words of the agent"),
    ("row-work", "Step"),
    ("row-hops", "Messages between agents"),
    ("row-job", "Those who help"),
    ("row-fold", "All work of a turn"),
    ("row-rest", "Steps in one line"),
    ("row-live", "Step while it works"),
    ("row-chapter", "Chapter"),
    ("row-heads", "What it set out to do"),
    ("row-thinks", "Thought"),
    ("row-service", "Service"),
    ("row-change", "Changed file"),
    ("row-quiet", "All else in one line"),
    ("row-made", "What came out"),
    ("row-saw", "Pictures that it saw"),
    ("row-files", "Files of a turn"),
    ("row-plan", "Its list"),
    ("row-asked", "Answered question"),
    ("row-shared", "Put into the room"),
    ("row-ended", "Line of Nova's own"),
    ("row-speaks", "Who speaks from here"),
    ("waits-box", "Message that waits"),
    ("row-", "Other"),
];

/// The first words of a row, by which one finds it. No number: some of them are a time.
fn begins(s: &Screen, row: NodeId) -> String {
    let ui = &s.window.ui;
    let (mut texts, mut next) = (String::new(), vec![row]);
    while let Some(node) = next.pop() {
        if ui.node(node).is_text() {
            texts += &format!(" {}", ui.text_content(node));
        } else {
            next.extend(ui.children(node).iter().rev().copied());
        }
    }
    let words =
        texts.split_whitespace().filter(|it| !it.starts_with(|c: char| c.is_ascii_digit() || "+\u{2212}".contains(c)));
    words.take(4).collect::<Vec<_>>().join(" ")
}

/// Every line of the talk from top to bottom. A row that has several lines gives each: what stands at one height is one.
/// The left and the right edge of the words, and the lines.
fn lines(s: &mut Screen) -> ([f32; 2], Vec<Line>) {
    let mut all: Vec<Line> = vec![];
    let mut column = None;
    for row in s.all(".talk-row") {
        let it = s.window.ui.rect(row).raw();
        if it.h < 1.0 {
            continue;
        }
        column = column.or(Some([it.x + 28.0, it.x + it.w - 28.0]));
        let is = |of: &&(&str, &str)| s.window.ui.matches(row, &format!(".{}, [class*=\"{}\"]", of.0, of.0));
        let name = KINDS.iter().find(is).map_or("Other", |it| it.1);
        let deeper = s.window.ui.matches(row, ".in-story, .inside-2, .inside-3");
        let name = if deeper { format!("{name}, inside") } else { name.to_owned() };
        // The lines on one ground are one thing.
        if s.window.ui.query_all_in(row, ".told-step:not(.first)").is_ok_and(|it| !it.is_empty())
            && let Some(last) = all.last_mut()
        {
            last.ink = inks(s, row, "").into_iter().fold(last.ink, both);
            continue;
        }
        // An answer and a message are one, however many lines they have.
        let whole = s.window.ui.matches(row, ".row-answer, .row-mine, .row-said");
        let mine = s.window.ui.matches(row, ".row-mine, .waits-box");
        let says = begins(s, row);
        let mut parts: Vec<Ink> = vec![];
        // Where a line says how the turn ended, it stands in that one.
        let ended = s.window.ui.matches(row, ".row-ended");
        let mut inks = inks(s, row, if ended { "" } else { ".told" });
        inks.sort_by(|a, b| a[1].total_cmp(&b[1]));
        for ink in inks {
            // Lines of one text, one under the other, are one thing.
            match parts.last_mut().filter(|it| whole || ink[1] < it[3] + 5.5) {
                Some(last) => *last = both(*last, ink),
                None => parts.push(ink),
            }
        }
        for (n, ink) in parts.into_iter().enumerate() {
            let what = if n == 0 { format!("{name}: {says}") } else { format!("Under it, {n}") };
            all.push(Line { what, mine, ink });
        }
        for told in s.window.ui.query_all_in(row, ".told").unwrap_or_default().into_iter().filter(|_| !ended) {
            if let Some(ink) = self::inks(s, told, "").into_iter().reduce(both) {
                all.push(Line { what: UNDER.into(), mine: false, ink });
            }
        }
    }
    let column = column.expect("a row");
    if let Some(node) = s.all(".talk-now").first().copied()
        && let Some(ink) = inks(s, node, "").into_iter().reduce(both)
    {
        all.push(Line { what: OVER.into(), mine: false, ink });
    }
    (column, all)
}

fn call(tool: Tool, target: &str, result: &str) -> Call {
    let (target, result) = (target.into(), result.into());
    Call { tool, target, result, state: CallState::Done, took: Some(1_200), ..Call::default() }
}

fn mine(text: &str, sent: Sent) -> Body {
    said(Who::Me, text, sent)
}

fn said(by: Who, text: &str, sent: Sent) -> Body {
    let (files, answers, chosen) = (vec![], vec![], vec![]);
    Body::Said(Said { by, text: text.into(), files, pick: None, sent, answers, left_out: false, chosen })
}

fn looked(name: &str, picture: String) -> Body {
    Body::Did(Did {
        what: What::Looked,
        thing: None,
        name: name.into(),
        no: None,
        picture: Some(picture),
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    })
}

fn asked(answer: &str) -> Body {
    let options = ["At the end", "Each line"].map(|it| Choice { label: it.into(), note: String::new() }).into();
    Body::Ask(Ask {
        id: AskId::new(),
        kind: AskKind::Choice { options, many: false, free: false },
        text: "Where shall it round?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Wants::Word,
        state: AskState::Answered(nova_model::Answer::Words(answer.into())),
    })
}

fn ended(why: Why) -> Body {
    Body::Ended(Ended { why, took: 84_000, ..Ended::default() })
}

/// A long talk with every kind of line in it. The last turn still goes on.
fn long() -> Told {
    let mut it = Told::new();
    let other = ThingId::new();
    let (before, after) =
        (page_png(&it.s, "before.png", [244, 241, 234, 255]), page_png(&it.s, "after.png", [236, 244, 238, 255]));
    let turn = |it: &mut Told| it.run = Some(RunId::new());
    turn(&mut it);
    for body in [
        mine("Is the order form ready for the spring?", Sent::Taken),
        words("It is. All nine fields work on a phone, too."),
        Body::Ended(Ended {
            why: Why::Done,
            took: 84_000,
            made: vec![nova_model::files::file_url(&before)],
            ..Ended::default()
        }),
    ] {
        it.puts(body, 9_000);
    }
    turn(&mut it);
    for body in [mine("Print it.", Sent::Taken), words("I print the first page."), ended(Why::Stopped)] {
        it.puts(body, 8_500);
    }
    let pick = serde_json::json!({"agent": "claude", "model": "second", "effort": null});
    it.puts(Body::Speaks(serde_json::from_value(pick).unwrap()), 8_200);
    turn(&mut it);
    for body in [
        mine("Add the new honey to it.", Sent::Taken),
        words("I look at the form first."),
        ended(Why::Limit { until: Some(crate::nova::now() + 3_600_000) }),
    ] {
        it.puts(body, 8_000);
    }
    turn(&mut it);
    let changes = Some(Changes { files: 1, added: 2, removed: 1 });
    let out = "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price)\n+    total += line.price\n+    count += 1";
    let failed = Call {
        state: CallState::Failed,
        out: "1 failed\nexpected 10.00, got 9.99".into(),
        ..call(Tool::Run, "npm test receipt", "1 failed")
    };
    let running = Call {
        state: CallState::Running,
        took: None,
        out: "12 passed\n14 passed".into(),
        ..call(Tool::Run, "npm test", "")
    };
    let steps = [("Find the cent", StepState::Done), ("Round once", StepState::Now)];
    let steps = steps.map(|(text, state)| Step { text: text.into(), state, at: None }).into();
    for body in [
        mine("The receipt is one cent less than the till. Find out why.", Sent::Taken),
        words("I'll find where the cent goes missing."),
        Body::Thought {
            text: "The till adds the parts up and rounds at the end. The receipt rounds every line.".into(),
            took: Some(4_000),
        },
        Body::Call(call(Tool::Other("claude_ai_Linear get_issue".into()), "Receipt is one cent short", "In progress")),
        Body::Call(call(Tool::Read, "src/till.ts", "80 lines")),
        Body::Call(call(Tool::Read, "src/tax.ts", "40 lines")),
        Body::Call(call(Tool::Search, "round(", "14 lines")),
        Body::Call(failed),
        Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] }),
        asked("At the end"),
        words("Now I'll round once, at the end."),
        Body::Call(Call { changes, out: out.into(), ..call(Tool::Write, "src/receipt.ts", "") }),
        said(Who::Agent(other), "The letters to the shops use the same sum.", Sent::Taken),
        Body::Note("Its memory was full, so it made it shorter".into()),
        words("Let me look at the receipt."),
        looked("The receipt before", before),
        looked("The receipt after", after),
        Body::Call(running),
    ] {
        it.puts(body, 3_000);
    }
    it
}

/// What stands in a room, in a talk with helpers of an agent's own, and where it looked at pages.
fn others(out: &mut String) -> Told {
    let mut it = Told::new();
    let page = page_png(&it.s, "page.png", [236, 244, 238, 255]);
    let guest = Who::Person(Person { id: PersonId::new(), name: "Somebody".into() });
    it.run = Some(RunId::new());
    let shared = Shared { id: ItemId::new(), is: SharedIs::File, name: "prices.csv".into(), from: None, open: true };
    for body in [said(guest, "Which price is right?", Sent::Taken), Body::Shared(shared), words("The one in the file.")]
    {
        it.puts(body, 9_000);
    }
    it.puts(ended(Why::Done), 9_000);
    it.run = Some(RunId::new());
    it.puts(mine("Compare it with the page.", Sent::Taken), 8_000);
    it.puts(words("I let two of my own look."), 7_500);
    it.puts(Body::Call(call(Tool::Agent, "Read the file", "done")), 7_000);
    let runs = Call { state: CallState::Running, took: None, ..call(Tool::Agent, "Read the page", "") };
    let helper = it.puts(Body::Call(runs), 7_000);
    *out += "\n## In a room, while a helper of its own works\n\n";
    *out += &at_all(&mut it.s, "64-others-streams");
    it.says(helper.0, helper.1, Body::Call(call(Tool::Agent, "Read the page", "done")), 7_000);
    let Body::Did(did) = looked("The page", page) else { unreachable!() };
    it.puts(Body::Did(Did { sign_in: Some(false), ..did }), 6_000);
    it.puts(words("Both have the same price."), 5_000);
    it.puts(ended(Why::Done), 5_000);
    it.works(false);
    it
}

/// It stands where the box does, and no distance to the talk is its own.
const OVER: &str = "Line over the box";
const UNDER: &str = "Line under an answer";

/// The rows of the table for one state: left edge from the column, then the distance to what stands above it and below it.
fn measured(s: &mut Screen) -> Vec<(String, [Option<f32>; 3])> {
    let ([column, right], all) = lines(s);
    // What it says at the end of a line ends where the words do. Prose ends where its last word does.
    let prose = ["Words", "Thought", "Line", "Answered", "Under it", "Message of"];
    for it in all.iter().filter(|it| !it.mine && it.what != OVER) {
        let far = it.ink[2] - right;
        let short = (-30.0..-1.0).contains(&far) && !prose.iter().any(|of| it.what.starts_with(of));
        assert!(!short && far <= 1.0, "{} ends {far} from the edge of the words", it.what);
    }
    // It lies in the room between an answer and what comes after it, and takes none of its own.
    let under = |it: &Line| it.what == UNDER;
    let gap = |a: usize, b: usize| Some(all[b].ink[1] - all[a].ink[3]).filter(|_| all[b].what != OVER);
    (0..all.len())
        .map(|n| {
            let above = (0..n).rev().find(|it| !under(&all[*it])).and_then(|it| gap(it, n));
            let below = (n + 1..all.len()).find(|it| !under(&all[*it])).filter(|_| !under(&all[n]));
            let below = below.and_then(|it| gap(n, it));
            (all[n].what.clone(), [Some(all[n].ink[0] - column).filter(|_| !all[n].mine), above, below])
        })
        .collect()
}

/// Three widths beside each other, one number where all are the same.
fn table(all: &[Vec<(String, [Option<f32>; 3])>; 3]) -> String {
    let mut out = String::from("| Line | Left edge | Above | Below |\n|---|---|---|---|\n");
    let one = |it: Option<f32>| it.map_or("".into(), |it| format!("{}", (it * 2.0).round() / 2.0));
    for n in 0..all[0].len() {
        let cell = |at: usize| {
            let each = all.each_ref().map(|it| it.get(n).map_or("gone".into(), |it| one(it.1[at])));
            if each.iter().all(|it| *it == each[0]) { each[0].clone() } else { each.join(" / ") }
        };
        out += &format!("| {} | {} | {} | {} |\n", all[0][n].0, cell(0), cell(1), cell(2));
    }
    out
}

/// The same talk at the three widths, and what comes of it in the table.
fn at_all(s: &mut Screen, name: &str) -> String {
    let all = WIDE.map(|(wide, high)| {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(900.0);
        if std::env::var_os("NOVA_PICTURES").is_some() {
            s.shots(name, &[(wide, 1700.0)], 300.0);
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(300.0);
        }
        measured(s)
    });
    table(&all)
}

#[test]
fn every_line_of_a_talk_begins_and_stands_where_the_table_says() {
    let mut it = long();
    let mut out = String::new();
    out += "## While it streams\n\n";
    out += &at_all(&mut it.s, "64-streams");
    it.puts(mine("And look at the letters, too.", Sent::Waiting), 0);
    let last = Body::Words { text: "The receipt and the till now show".into(), done: false };
    let (id, n) = it.puts(last, 0);
    out += "\n## While its last words come\n\n";
    out += &at_all(&mut it.s, "64-words");
    let last = "The receipt and the till now show the same total. The receipt rounded each line, now it rounds once.";
    it.says(id, n, words(last), 0);
    it.puts(ended(Why::Done), 0);
    it.works(false);
    out += "\n## When it is over\n\n";
    out += &at_all(&mut it.s, "64-over");
    later(&mut it.s);
    out += "\n## Over, and put away\n\n";
    out += &at_all(&mut it.s, "64-away");
    opens_work(&mut it.s);
    out += "\n## Over, and opened again\n\n";
    out += &at_all(&mut it.s, "64-opened");
    let mut s = Screen::new();
    super::tests::job(&mut s, 3, 2);
    out += "\n## With helpers\n\n";
    out += &at_all(&mut s, "64-helpers");
    let mut it = others(&mut out);
    later(&mut it.s);
    out += "\n## The same, over, with a page it looked at\n\n";
    out += &at_all(&mut it.s, "64-others");
    opens_work(&mut it.s);
    out += "\n## The same, opened\n\n";
    out += &at_all(&mut it.s, "64-others-opened");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join("beat.md"), &out).unwrap();
    }
    for (_, kind) in KINDS.iter().filter(|it| it.0 != "row-") {
        assert!(out.contains(&format!("| {kind}")), "no line of this kind was measured: {kind}");
    }
    let was = include_str!("beat.md").replace('\r', "");
    let (now, was): (Vec<_>, Vec<_>) = (out.trim().lines().collect(), was.trim().lines().collect());
    let other = now.iter().zip(&was).filter(|(now, was)| !is_same(now, was));
    let other: Vec<_> = other.map(|(now, was)| format!("now {now}\nwas {was}")).collect();
    assert!(other.is_empty() && now.len() == was.len(), "{} and {} lines\n{}", now.len(), was.len(), other.join("\n"));
}

/// The same words, and numbers that are no more than a dot apart: not every system rounds alike.
fn is_same(now: &str, was: &str) -> bool {
    let parts = |line: &str| line.split(['|', '/']).map(|it| it.trim().to_owned()).collect::<Vec<_>>();
    let (now, was) = (parts(now), parts(was));
    let near = |a: &String, b: &String| match (a.parse::<f32>(), b.parse::<f32>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 1.0,
        _ => a == b,
    };
    // One number where the three widths are alike, and three where a dot parts them.
    now == was || now.len() == was.len() && now.iter().zip(&was).all(|(a, b)| near(a, b))
}

/// Decided 64: all that is the agent's begins at one left edge, and between two things there are three distances and no other:
/// inside a step, between steps, between question and answer. Two lines keep theirs whatever goes on, opens or closes.
#[test]
fn a_talk_has_one_left_edge_and_three_distances() {
    let table = include_str!("beat.md").replace('\r', "");
    let (mut wrong, mut last, mut pairs) = (vec![], None::<String>, HashMap::<_, String>::new());
    for line in table.lines() {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let [_, what, left, above, ..] = cells[..] else {
            last = None;
            continue;
        };
        if what == "Line" || what.starts_with("---") {
            continue;
        }
        let is_one = |it: &str, of: &[f32]| {
            it.is_empty()
                || it
                    .split('/')
                    .all(|it| it.trim().parse::<f32>().is_ok_and(|n| of.iter().any(|it| (it - n).abs() <= 1.0)))
        };
        if !is_one(left, &[0.0]) || !is_one(above, &[6.0, 12.0, 24.0]) {
            wrong.push(format!("{what}: begins at {left}, {above} under what stands before it"));
        }
        if let Some(last) = last.take().filter(|_| !above.is_empty()) {
            let was = pairs.entry((last.clone(), what.to_owned())).or_insert_with(|| above.into());
            if !is_same(was, above) {
                wrong.push(format!("{what} after {last}: {was}, and {above} at another time"));
            }
        }
        if what != UNDER {
            last = Some(what.into());
        }
    }
    assert!(wrong.is_empty(), "{} lines\n{}", wrong.len(), wrong.join("\n"));
}
