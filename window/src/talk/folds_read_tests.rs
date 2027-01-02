//! What moves, hides or shuts itself while an agent works: read by one who did not build it (99 and 130, #743).

use nova_desk::View;
use nova_model::{Ask, AskId, AskKind, AskState, Body, Call, CallState, Choice, Ended, ItemId, RunId, Tool, Why};
use stencil_ui::{NodeId, PointerButton};

use super::film_tests::said;
use super::rows::line_of;
use super::stands_tests::{dump, goes_on};
use super::stream_tests::{Told, call, ran, read, runs, words};
use super::tests::thing;

const HOW: [(&str, f32, f32, bool, usize); 5] = [
    ("long", 860.0, 1.0, false, 12),
    ("short", 860.0, 1.0, false, 0),
    ("long, scale 1.5", 860.0, 1.5, false, 12),
    ("long, less motion", 860.0, 1.0, true, 12),
    ("long, narrow", 480.0, 1.0, false, 12),
];

fn hears(t: &mut Told, body: Body) -> (ItemId, u64) {
    t.n += 1;
    let (id, n) = (ItemId::new(), t.n);
    t.hears(id, n, body, 0);
    (id, n)
}

fn ends(t: &mut Told, why: Why) {
    hears(t, Body::Ended(Ended { why, took: 90_000, ..Ended::default() }));
}

fn asks(text: &str) -> Body {
    let options = ["Keep", "Delete"].map(|it| Choice { label: it.into(), note: String::new() }).to_vec();
    Body::Ask(Ask {
        id: AskId::new(),
        kind: AskKind::Choice { options, many: false, free: true },
        text: text.into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Open,
    })
}

fn follows(t: &Told) -> bool {
    let scroll = t.s.one(".talk-scroll");
    t.s.window.ui.max_scroll(scroll).y - t.s.window.ui.node(scroll).scroll.y < 2.0
}

/// The rows in sight, by what they are and how high they stand.
fn sees(t: &mut Told) -> Vec<(NodeId, f32, f32)> {
    let ([_, top, ..], dock) = (t.s.rect(t.s.one(".talk-scroll")), t.s.rect(t.s.one(".dock"))[1]);
    let rows: Vec<_> = t.s.all(".talk-row").into_iter().map(|it| (it, t.s.rect(it))).collect();
    let mut whole: Vec<_> = rows
        .into_iter()
        .filter(|(_, it)| it[3] > 4.0 && it[1] >= top - 0.5 && it[1] + it[3] <= dock + 0.5)
        .map(|(node, it)| (node, it[1], it[3]))
        .collect();
    whole.sort_by(|a, b| a.1.total_cmp(&b.1));
    whole
}

/// How far the end of the last row is under the upper edge of the box.
fn hides(t: &mut Told) -> f32 {
    let rows = t.s.all(".talk-row");
    let end = rows.into_iter().map(|it| t.s.rect(it)).map(|it| it[1] + it[3]).fold(f32::NEG_INFINITY, f32::max);
    end - t.s.rect(t.s.one(".dock"))[1]
}

const RULES: [&str; 5] = [
    "who reads the end has it over the box",
    "who reads further up keeps the row they read",
    "who presses a line keeps it under the pointer",
    "who comes back finds it so in the first picture",
    "nothing of the page is empty over the box",
];

type Worst = [(f32, String); 5];

fn saw(worst: &mut Worst, rule: usize, by: f32, when: &str) {
    if by > worst[rule].0 {
        worst[rule] = (by, when.to_owned());
    }
}

/// The storm of `stands_tests` with what that one leaves out: steps that fail, steps and helpers side by side that end in any order,
/// questions, turns that are stopped or cut off, a talk that is shorter than its page, a narrow one, a larger one, less motion.
/// `NOVA_STORMS=<how many>`, `NOVA_FROM=<the first>`, `NOVA_HOW=<0 to 4>` for one of `HOW`. The largest jump of each rule is said.
#[test]
#[ignore = "five seconds for each storm"]
fn what_one_reads_stands_still_whatever_fails_helps_or_stops() {
    let of = |it: &str| std::env::var(it).ok().and_then(|it| it.parse::<u64>().ok());
    let (from, many) = (of("NOVA_FROM").unwrap_or(1), of("NOVA_STORMS").unwrap_or(4));
    let mut most = 0.0_f32;
    for (at, how) in HOW.iter().enumerate() {
        if of("NOVA_HOW").is_some_and(|it| it != at as u64) {
            continue;
        }
        let mut worst = Worst::default();
        for seed in from..from + many {
            storm(seed, how, &mut worst);
        }
        for (rule, (by, when)) in RULES.iter().zip(&worst) {
            println!("{}: {rule}: {by:.1}, {when}", how.0);
        }
        // How much may be empty over the box is the last one, and the others have none.
        most = most.max(worst[..4].iter().fold(0.0, |most, it| most.max(it.0)));
    }
    assert!(most <= 1.0, "something jumped by {most} points");
}

fn storm(seed: u64, how: &(&str, f32, f32, bool, usize), worst: &mut Worst) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut any = move |of: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % of
    };
    let mut t = Told::new();
    t.s.window.ui.set_viewport(how.1, 620.0, how.2);
    t.s.window.ui.reduced_motion = how.3;
    t.s.window.rate.screen = 60.0;
    for part in 0..how.4 {
        hears(&mut t, words(&format!("Part {part} of the days before is right.")));
    }
    t.s.run(1_000.0);
    let mut run: Vec<(ItemId, u64, Tool)> = vec![];
    // An open question lies over the end, and how far that is from the box says nothing then.
    let mut asked = false;
    // The line that was opened while one read the end: the talk goes on with both, as in the storm of `stands_tests`.
    let mut opened: Option<NodeId> = None;
    let others = [nova_model::ThingId::new(), nova_model::ThingId::new()];
    for step in 0..50_u64 {
        let what = any(17);
        let when = format!("storm {seed}, step {step}, did {what}");
        t.s.over_nothing();
        dump(&mut t, &when, &format!("before, {opened:?} open"));
        match what {
            0..=11 => {
                let (above, stood) = (!follows(&t), sees(&mut t).first().copied());
                let led = super::by_page::follows(&t.s.window.ui, t.s.one(".talk-scroll"));
                let along = opened.filter(|_| led && !asked);
                let mut went = 0.0_f32;
                match what {
                    0 | 1 => _ = hears(&mut t, Body::Call(read(&format!("src/part-{step}.ts")))),
                    2 => {
                        let it = Call {
                            out: "no\n".repeat(any(9) as usize),
                            ..call(Tool::Run, "npm run lint", CallState::Failed, "2 failed")
                        };
                        hears(&mut t, Body::Call(it));
                    }
                    3 | 4 => {
                        for part in 0..any(5) + 1 {
                            let it = Call {
                                out: "ok\n".repeat(any(20) as usize),
                                ..runs(&format!("npm run p{step}-{part}"))
                            };
                            let (id, n) = hears(&mut t, Body::Call(it));
                            run.push((id, n, Tool::Run));
                        }
                    }
                    5 => {
                        for _ in 0..any(3) + 1 {
                            let it = call(Tool::Agent, "Who else rounds", CallState::Running, "");
                            let (id, n) = hears(&mut t, Body::Call(it));
                            run.push((id, n, Tool::Agent));
                        }
                    }
                    6 => {
                        for _ in 0..any(4) + 1 {
                            if run.is_empty() {
                                break;
                            }
                            let (id, n, tool) = run.remove(any(run.len() as u64) as usize);
                            let state = if any(3) == 0 { CallState::Failed } else { CallState::Done };
                            t.hears(id, n, Body::Call(call(tool, "npm run it", state, "")), 0);
                        }
                    }
                    7 => {
                        let text = "The rows come twice. ".repeat(any(30) as usize + 1);
                        hears(&mut t, Body::Thought { text, took: Some(900) });
                    }
                    8 | 9 => {
                        let text = format!("Now part {step}.\n\n{}", "It is right. ".repeat(any(60) as usize));
                        hears(&mut t, words(&text));
                    }
                    10 => {
                        asked = true;
                        hears(&mut t, asks(&format!("Which of the two for {step}?")));
                    }
                    _ => {
                        for (id, n, tool) in std::mem::take(&mut run) {
                            t.hears(id, n, Body::Call(call(tool, "npm run it", CallState::CutOff, "")), 0);
                        }
                        let why = match any(3) {
                            0 => Why::Done,
                            1 => Why::Stopped,
                            _ => Why::CutOff,
                        };
                        ends(&mut t, why);
                        if any(2) == 0 {
                            t.run = Some(RunId::new());
                            hears(&mut t, said("And now the next thing."));
                        }
                    }
                }
                // Two other sessions write to this one meanwhile (#756).
                if (step + seed) % 4 == 0 {
                    let text = format!("Part {step} is right.\n\n{}", "The till says so. ".repeat(step as usize % 40));
                    hears(&mut t, super::passed_tests::from(others[step as usize / 8 % 2], &text));
                }
                for picture in 0..90 {
                    t.s.frame();
                    if let Some((node, was, _)) = stood.filter(|it| above && !asked && t.s.window.ui.is_attached(it.0))
                    {
                        let by = (t.s.rect(node)[1] - was).abs();
                        went = went.max(by);
                        if along.is_none() {
                            saw(worst, 1, by, &format!("{when}, picture {picture}"));
                        }
                    }
                }
                if let Some(line) = along {
                    t.s.run(2_500.0);
                    let went = stood
                        .filter(|it| t.s.window.ui.is_attached(it.0))
                        .map_or(went, |it| went.max((t.s.rect(it.0)[1] - it.1).abs()));
                    dump(&mut t, &when, "after");
                    let (goes, by) = goes_on(&mut t, line, went);
                    saw(worst, 0, by, &format!("{when}, with a line open, went {went}"));
                    opened = opened.filter(|_| !goes);
                } else if !above {
                    t.s.run(2_500.0);
                    let by = hides(&mut t);
                    // Who opened a line reads that, and is not led to the end.
                    if t.s.all(".talk-scroll :is(.told-does, .told-quiet, .took)[aria-expanded=true]").is_empty()
                        && !asked
                    {
                        saw(worst, 0, by, &when);
                    }
                    let scroll = t.s.one(".talk-scroll");
                    if t.s.window.ui.max_scroll(scroll).y > 2.0 {
                        saw(worst, 4, -by, &when);
                    }
                }
            }
            12 | 13 => {
                let ([_, top, ..], dock) = (t.s.rect(t.s.one(".talk-scroll")), t.s.rect(t.s.one(".dock"))[1]);
                let all = t.s.all(".talk-scroll :is(.told-quiet, .told-does, .told-head, .took)");
                let all: Vec<_> = all
                    .into_iter()
                    .filter(|it| {
                        let [_, y, _, high] = t.s.rect(*it);
                        y >= top && y + high <= dock && high > 10.0
                    })
                    .collect();
                if !all.is_empty() {
                    let line = all[any(all.len() as u64) as usize];
                    let open = |t: &Told| t.s.all(".talk-scroll [aria-expanded=true]").len();
                    let was = open(&t);
                    presses(&mut t, line, worst, &when);
                    opened = Some(line).filter(|_| open(&t) > was);
                }
            }
            14 => {
                t.s.wheel(".talk-scroll", -(any(600) as f32));
                t.s.run(600.0);
            }
            15 => {
                let scroll = t.s.one(".talk-scroll");
                let end = t.s.window.ui.max_scroll(scroll).y - t.s.window.ui.node(scroll).scroll.y < 1.0;
                opened = opened.filter(|_| end);
                t.s.wheel(".talk-scroll", 100_000.0);
                t.s.run(600.0);
            }
            _ => {
                let end = follows(&t);
                let id = thing(&t.s);
                opened = None;
                t.s.window.nova.act(|d| d.go(View::Control));
                t.s.run(300.0);
                t.s.window.nova.act(|d| d.go(View::Thing(id)));
                t.s.frame();
                let first = sees(&mut t).first().copied();
                for picture in 0..100 {
                    t.s.frame();
                    if let Some((node, was, _)) = first.filter(|it| t.s.window.ui.is_attached(it.0)) {
                        saw(
                            worst,
                            3,
                            (t.s.rect(node)[1] - was).abs(),
                            &format!("{when}, at the end: {end}, picture {picture}"),
                        );
                    }
                }
            }
        }
    }
}

fn presses(t: &mut Told, line: NodeId, worst: &mut Worst, when: &str) {
    let [_, was, _, high] = t.s.rect(line);
    let room = t.s.rect(t.s.one(".dock"))[1] - was - high;
    let row = t.s.window.ui.closest(line, ".talk-row").and_then(|it| line_of(&t.s.window.ui, it));
    let says = t.s.window.ui.text_content(line);
    t.s.press_with(line, PointerButton::Primary);
    for picture in 0..40 {
        let same =
            t.s.all(".talk-row")
                .into_iter()
                .find(|it| line_of(&t.s.window.ui, *it).map(|it| it.0) == row.map(|it| it.0));
        let now = if t.s.window.ui.is_attached(line) { Some(line) } else { same };
        if let Some(now) = now {
            let way = (t.s.rect(now)[1] - was).abs();
            let may = if room < 24.0 { 72.0 - room + 1.0 } else { 0.0 };
            saw(worst, 2, way - may, &format!("{when}, picture {picture}: \"{says}\" with {room} under it"));
        }
        t.s.frame();
    }
}

/// So many short parts of a talk stand there, and the agent begins with the next one: three steps, each with thirty lines to read.
fn works(t: &mut Told, high: f32) {
    t.s.window.ui.set_viewport(860.0, high, 1.0);
    for part in 0..12 {
        hears(t, words(&format!("Part {part} of the days before is right.")));
    }
    hears(t, words("I look at how both round."));
    for n in 0..3 {
        hears(t, Body::Call(Call { out: "one line of it\n".repeat(30), ..ran(&format!("npm run a{n}"), "ok") }));
    }
    t.s.run(1_000.0);
}

/// The row of this line, and how high it stands.
fn row(t: &mut Told, line: NodeId) -> (NodeId, f32) {
    let row = t.s.window.ui.closest(line, ".talk-row").unwrap();
    (row, t.s.rect(row)[1])
}

fn opens(t: &mut Told, line: NodeId) {
    t.s.press_with(line, PointerButton::Primary);
    t.s.over_nothing();
    t.s.run(1_000.0);
}

fn folded(t: &Told) -> usize {
    t.s.all(".row-fold").len()
}

/// A helper that runs stands at the end of its talk, and what comes next stands over it. To who had opened a line that was nothing
/// new, so all of it went under the box for as long as the helper worked.
#[test]
fn who_opened_a_line_sees_what_comes_over_a_helper_that_runs() {
    let mut t = Told::new();
    t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
    for part in 0..12 {
        hears(&mut t, words(&format!("Part {part} of the days before is right.")));
    }
    hears(&mut t, Body::Call(call(Tool::Agent, "Who else rounds", CallState::Running, "")));
    hears(&mut t, Body::Call(Call { out: "one line of it\n".repeat(6), ..ran("npm run a", "ok") }));
    t.s.run(1_000.0);
    let line = *t.s.all(".told-now .told-does").last().unwrap();
    opens(&mut t, line);
    let (top, row) = (t.s.rect(t.s.one(".talk-scroll"))[1], row(&mut t, line).0);
    for step in 0..3 {
        hears(&mut t, Body::Call(ran(&format!("npm run b{step}"), "ok")));
        t.s.run(4_500.0);
        let under = hides(&mut t);
        assert!(under <= 1.0, "step {step}: what came is {under} under the box");
        let at = t.s.rect(row)[1];
        assert!(at >= top, "step {step}: what they opened is in sight too, at {at} of a page that begins at {top}");
    }
}

/// "Who reads further up keeps the row they read, to the pixel, also when something above it folds or opens" (130). Somebody opens
/// a step, turns the wheel a little and reads what it said, with the end of the talk far under the box. The agent begins with the
/// next part.
#[test]
fn what_one_opened_and_reads_stays_when_the_next_part_begins() {
    let mut t = Told::new();
    works(&mut t, 620.0);
    let line = *t.s.all(".told-now .told-does").last().unwrap();
    opens(&mut t, line);
    // Without it they would see what comes too, as long as it has room beside what they opened.
    t.s.wheel(".talk-scroll", -80.0);
    t.s.run(600.0);
    let ((row, was), under) = (row(&mut t, line), hides(&mut t));
    assert!(under > 200.0 && !follows(&t), "they read further up, the end is {under} under the box");
    hears(&mut t, words("Now I mend it."));
    t.s.run(1_000.0);
    assert!((t.s.rect(row)[1] - was).abs() <= 1.0, "its words leave it where it is");
    hears(&mut t, Body::Call(read("src/a.ts")));
    let mut far = 0.0_f32;
    for _ in 0..90 {
        t.s.frame();
        assert!(t.s.window.ui.is_attached(row), "what they read is not in the page any more, it went by {far}");
        let by = t.s.rect(row)[1] - was;
        far = if by.abs() > far.abs() { by } else { far };
    }
    assert!(far.abs() <= 1.0, "what they read went by {far} points");
}

/// "Who presses a line keeps that line under the pointer. What it opens comes below it" (130). The first turn of a new talk is over,
/// all that it did is one line over the answer, and that is pressed. What it opens is in sight.
#[test]
fn the_line_of_a_short_talk_stays_under_the_pointer() {
    let mut went = vec![];
    for parts in [3, 5, 8] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        for part in 0..parts {
            hears(&mut t, words(&format!("Now part {part}. {}", "It is right. ".repeat(20))));
            hears(&mut t, Body::Call(ran(&format!("npm run {part}"), "ok")));
            t.s.run(300.0);
        }
        hears(&mut t, words("All of it works."));
        ends(&mut t, Why::Done);
        t.s.run(4_000.0);
        let line = t.s.one(".took");
        let (row, was) = row(&mut t, line);
        let room = t.s.rect(t.s.one(".dock"))[1] - was - t.s.rect(row)[3];
        // It may go up only where not one line of it has room.
        assert!(room >= 24.0, "one line of it has room: {room}");
        t.s.press_with(line, PointerButton::Primary);
        t.s.run(1_000.0);
        went.push((parts, t.s.rect(row)[1] - was));
    }
    assert!(went.iter().all(|it| it.1.abs() <= 1.0), "the line went from under the pointer, by parts: {went:?}");
}

/// "One second after the end of a turn all of its work is one line" (99). Somebody opened the line of the turn before, and left it so.
#[test]
fn a_turn_folds_also_when_the_one_before_it_is_open() {
    let mut t = Told::new();
    hears(&mut t, Body::Call(ran("npm run a", "ok")));
    hears(&mut t, words("That is right."));
    ends(&mut t, Why::Done);
    t.s.run(3_000.0);
    let line = t.s.one(".took");
    opens(&mut t, line);
    let mut seen = vec![];
    for turn in 0..3 {
        t.run = Some(RunId::new());
        hears(&mut t, said("And now the next thing."));
        for n in 0..4 {
            hears(&mut t, Body::Call(ran(&format!("npm run {turn}-{n}"), "ok")));
            t.s.run(300.0);
        }
        hears(&mut t, words("That as well."));
        ends(&mut t, Why::Done);
        t.s.run(4_000.0);
        seen.push(folded(&t));
    }
    assert_eq!(seen, [2, 3, 4], "so many turns are in their line after each");
}

/// "Never under a hand" (99). The pointer was put down before the turn began and nobody touches it: what the agent does comes under
/// it by itself. That is no hand at its work, and else "nothing folds after finishing" for whoever has the pointer over the talk.
#[test]
fn a_pointer_that_nobody_moves_holds_nothing_open() {
    let mut seen = vec![];
    for high in [0.2, 0.3, 0.4, 0.5] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        for part in 0..12 {
            hears(&mut t, words(&format!("Part {part} of the days before is right.")));
        }
        t.s.run(500.0);
        let (x, y) = (430.0, 620.0 * high);
        let (pointer, mods) = (stencil_ui::Pointer::default(), stencil_ui::Modifiers::default());
        t.s.does(stencil_ui::InputEvent::PointerMove { x, y, pointer, mods });
        for part in 0..4 {
            hears(&mut t, words(&format!("Now part {part}.")));
            for n in 0..5 {
                hears(&mut t, Body::Call(ran(&format!("npm run {part}-{n}"), "ok")));
                t.s.run(500.0);
            }
        }
        hears(&mut t, words("All of it works."));
        ends(&mut t, Why::Done);
        t.s.run(10_000.0);
        seen.push((high, folded(&t), t.s.all(".talk-row").len()));
    }
    assert!(seen.iter().all(|it| it.1 == 1), "where it lies, how many turns are folded, and all rows: {seen:?}");
}

/// The first turn of a new talk, right before its work goes into its line and after that: the answer stays where it is.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_turn_of_a_talk() {
    let mut t = Told::new();
    t.s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    // What stood there is no more: it begins with the message.
    t.n = 0;
    hears(&mut t, said("The total on the receipt is one cent less than at the till. Can you find out why?"));
    let parts = [
        ("I'll look where the two totals part.", ["src/till.ts", "src/receipt.ts", "src/basket.ts"], "git log -3"),
        ("Now the receipt rounds once, at the end.", ["src/money.ts", "src/tax.ts", "src/total.ts"], "npm test"),
        ("The whole shop has to agree with it.", ["src/shop.ts", "src/day.ts", "src/week.ts"], "npm run build"),
    ];
    for (says, files, runs) in parts {
        hears(&mut t, words(says));
        for file in files {
            hears(&mut t, Body::Call(read(file)));
            t.s.run(300.0);
        }
        hears(&mut t, Body::Call(ran(runs, "")));
        t.s.run(600.0);
    }
    hears(
        &mut t,
        words("The receipt rounded twice. It rounds once at the end now, and is the same as what the till prints."),
    );
    ends(&mut t, Why::Done);
    t.works(false);
    t.s.run(700.0);
    t.s.shot("first-turn-1-before");
    assert_eq!(folded(&t), 0);
    t.s.run(2_500.0);
    t.s.shot("first-turn-2-after");
    assert_eq!(folded(&t), 1);
}
