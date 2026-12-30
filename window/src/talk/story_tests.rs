//! The work of an agent as it goes on: the newest five things that it does, and all that came before them in one line. They
//! were three in a place that was as high from the first one on, until the owner said what is wrong with it: "the tools you
//! see, how they appear and all of that the folds and workstream" (#730).

use nova_model::{Body, Call, CallState, Down, Ended, Item, ItemId, Tool, Why};

use super::tests::{hears, thing};
use crate::tests::{Screen, notes};

fn read(n: usize) -> Body {
    let (tool, target) = (Tool::Read, format!("src/part-{n}.ts"));
    Body::Call(Call { tool, target, state: CallState::Done, ..Call::default() })
}

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

/// One more from its engine, as the `n`th.
fn comes(s: &mut Screen, n: usize, body: Body) {
    let (thing, n) = (thing(s), n as u64);
    let item = Item { id: ItemId::new(), thing, n, rev: 50 + n, at: n as i64, run: None, stands: None, body };
    let down = Down::Items { thing, rev: 50 + n, items: vec![item], older: None, anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
}

/// Days of talk, a sentence, and so many steps that nothing was said behind.
fn works(steps: usize) -> (Screen, usize) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    s.window.rate.screen = 120.0;
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let before = (0..30).map(|n| words(&format!("Thought {n} of the days before.")));
    hears(&mut s, before.chain([words("I look.")]).chain((0..steps).map(read)));
    s.run(1200.0);
    (s, 32 + steps)
}

/// Where the newest row with these words is seen.
fn high(s: &mut Screen, what: &str, says: &str) -> f32 {
    let all = s.all(what);
    let node = all.into_iter().rfind(|it| s.window.ui.text_content(*it).contains(says));
    let node = node.unwrap_or_else(|| panic!("no {says} in {what}: {}", s.text()));
    s.window.ui.rect_now(node).raw().y
}

const PICTURES: usize = 48;

/// The line for all that came before, and the lines of what it does now.
fn shown(s: &Screen) -> (String, usize) {
    (s.says(".told-quiet"), s.all(".told-now:not(.bye)").len())
}

/// What failed is red in the line over the newest five while it works on, and stays so until the same goes well.
#[test]
fn what_failed_is_red_while_it_works_until_the_same_goes_well() {
    let (mut s, mut n) = works(9);
    let ran = |target: &str, state, result: &str| {
        let (target, result) = (target.into(), result.into());
        Body::Call(Call { tool: Tool::Run, target, state, result, ..Call::default() })
    };
    let mut goes = |s: &mut Screen, body| {
        comes(s, n, body);
        n += 1;
        s.run(400.0);
    };
    goes(&mut s, ran("npm run deploy", CallState::Failed, "exit 2"));
    (20..26).for_each(|n| goes(&mut s, read(n)));
    s.run(1200.0);
    assert_eq!(s.each(".told-quiet.wrong .told-result"), ["exit 2"], "{}", s.text());
    let colour =
        |s: &Screen, it: &str| s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::Color);
    assert_ne!(colour(&s, ".told-quiet.wrong .told-result"), colour(&s, ".told-quiet.wrong .fades"));
    let high = high(&mut s, ".told-now:not(.bye)", "part-25.ts");
    goes(&mut s, ran("npm run deploy --silent", CallState::Done, ""));
    goes(&mut s, read(26));
    s.run(1200.0);
    assert!(s.all(".told-quiet.wrong").is_empty(), "{}", s.text());
    assert!((self::high(&mut s, ".told-now:not(.bye)", "part-26.ts") - high).abs() < 1.0, "nothing one reads moved");
}

/// Who opened the line and reads it goes on when the turn ends, also with the hand off it and back in the box. What it did is
/// put away once that is shut.
#[test]
fn what_one_opened_and_reads_stays_open_when_the_turn_ends() {
    let (mut s, n) = works(9);
    s.press(".told-quiet");
    s.press(".pane.on textarea");
    s.over_nothing();
    s.run(1200.0);
    let is = |s: &Screen, it| s.window.ui.text_content(it).contains("part-2.ts");
    let read = |s: &Screen| s.all(".in-story").into_iter().filter(|it| is(s, *it)).count();
    assert_eq!(read(&s), 1, "{}", s.text());
    comes(&mut s, n, words("Now I know."));
    comes(&mut s, n + 1, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    s.run(2400.0);
    assert_eq!((read(&s), s.all(".took").len()), (1, 0), "{}", s.text());
    s.press(".told-quiet");
    s.press(".pane.on textarea");
    s.over_nothing();
    s.run(2400.0);
    assert_eq!((s.all(".in-story").len(), s.all(".took").len()), (0, 1), "{}", s.text());
}

/// Its five lines stay as high for the hundredth step, and the line over them does not move while they pass.
#[test]
fn one_more_step_moves_the_others_up_and_not_the_line_over_them() {
    let (mut s, mut n) = works(9);
    assert_eq!((s.all(".row-live").len(), shown(&s)), (1, ("Read 4 files".into(), 5)));
    let head = high(&mut s, ".told-quiet", "Read");
    let mut from = high(&mut s, ".told-now:not(.bye)", "part-8.ts");
    for step in 9..12 {
        comes(&mut s, n, read(step));
        n += 1;
        let mut way = vec![];
        for _ in 0..PICTURES {
            s.moment();
            assert!((high(&mut s, ".told-quiet", "Read") - head).abs() < 0.6);
            way.push(high(&mut s, ".told-now:not(.bye)", &format!("part-{}.ts", step - 1)));
        }
        println!("{from} {way:?}");
        assert!((way[0] - from).abs() < 8.0, "it sets out from where it stood: {from} {way:?}");
        assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6 && it[0] - it[1] < 12.0), "in one movement: {way:?}");
        assert!(from - way[PICTURES - 1] > 20.0);
        // A line stands for a moment before the next one comes.
        s.run(400.0);
        assert_eq!(shown(&s), (format!("Read {} files", step - 4), 5));
        from = high(&mut s, ".told-now:not(.bye)", &format!("part-{step}.ts"));
    }
}

/// It speaks: the five go into their one line, and the words come up into the room in one movement.
#[test]
fn a_run_that_is_over_gives_its_room_back_in_one_movement() {
    let (mut s, n) = works(9);
    let head = high(&mut s, ".told-quiet", "Read 4 files");
    comes(&mut s, n, words("Now I know."));
    let mut way = vec![];
    for _ in 0..PICTURES {
        s.moment();
        assert!((high(&mut s, ".told-quiet", "Read 9 files") - head).abs() < 0.6, "the line stands where it stood");
        way.push(high(&mut s, ".answer", "Now I know."));
    }
    println!("{head} {way:?}");
    assert!(way[0] - way[PICTURES - 1] > 60.0, "it comes from below: {way:?}");
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6), "in one movement: {way:?}");
    assert_eq!(s.all(".row-live, .row-work").len(), 0);
}

/// No empty place waits for steps ("An empty place of 84 points stands under the first step until there are three", #730): each
/// comes under the one before it. A talk that does not fill its page stands still for that. In a long one what is over it goes
/// up by that line, in one movement and never in a jump. So it is over a message that waits under them, a bubble at the end of
/// the talk (LEAD, 30 December). With the sixth step the first one goes up into a line over the rest.
#[test]
fn each_step_comes_under_the_one_before_it_and_nothing_jumps() {
    for (long, bubble) in [(true, false), (true, true), (false, false)] {
        let (mut s, mut n) = if long {
            works(1)
        } else {
            let mut s = Screen::new();
            s.window.ui.set_viewport(1000.0, 700.0, 1.0);
            s.window.rate.screen = 120.0;
            s.say("say Good");
            s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
            hears(&mut s, [words("I look."), read(0)]);
            s.run(1200.0);
            (s, 3)
        };
        if bubble {
            let ends = "padding-bottom: calc(var(--air, 106px) + var(--room, 0px) + 72px)";
            s.window.ui.add_sheet("bubble", &format!(".talk-on-glass .talk-end, .talk-end {{ {ends}; }}"));
            s.run(1200.0);
        }
        for step in 1..6 {
            let said = high(&mut s, ".answer", "I look.");
            comes(&mut s, n, read(step));
            n += 1;
            let mut way = vec![said];
            for _ in 0..PICTURES * 2 {
                s.moment();
                way.push(high(&mut s, ".answer", "I look."));
            }
            println!("long {long}, step {step}: {way:.1?}");
            let most = way.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
            assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6) && most < 12.0, "{most}: {way:?}");
            let up = if !long {
                0.0
            } else if step < 5 {
                28.0
            } else {
                26.0
            };
            assert!((said - way[way.len() - 1] - up).abs() < 1.0, "long {long}, step {step}: {way:?}");
        }
        assert_eq!(shown(&s), ("Read part-0.ts".into(), 5));
        let mut at = |what: &str, says: &str| high(&mut s, what, says);
        let (line, first, last) = (
            at(".told-quiet", "part-0.ts"),
            at(".told-now:not(.bye)", "part-1.ts"),
            at(".told-now:not(.bye)", "part-5.ts"),
        );
        assert!(
            (last - first - 4.0 * 28.0).abs() < 0.6 && first - line > 20.0 && first - line < 40.0,
            "{line} {first} {last}"
        );
        let free = s.rect(s.one(".dock"))[1] - last - 28.0;
        assert!(!bubble || free >= 60.0, "{free} under the last step");
    }
}

/// Who reads further up sees nothing move while it works, and none when it is over.
#[test]
fn nothing_moves_for_who_reads_further_up() {
    let (mut s, mut n) = works(9);
    s.wheel(".talk-scroll", -500.0);
    s.run(800.0);
    let was = high(&mut s, ".answer", "Thought 12 ");
    let mut stands = |s: &mut Screen| {
        for _ in 0..PICTURES {
            s.moment();
            let now = high(s, ".answer", "Thought 12 ");
            assert!((now - was).abs() < 0.6, "{was} {now}");
        }
    };
    for step in 9..12 {
        comes(&mut s, n, read(step));
        n += 1;
        stands(&mut s);
    }
    comes(&mut s, n, words("Now I know."));
    stands(&mut s);
}

/// Whoever wants less movement has it at once.
#[test]
fn with_less_movement_a_run_changes_in_one_picture() {
    let (mut s, n) = works(9);
    s.window.ui.set_reduced_motion(true);
    s.run(100.0);
    comes(&mut s, n, read(9));
    let way: Vec<_> = (0..12).map(|_| (s.moment(), high(&mut s, ".told-now:not(.bye)", "part-9.ts")).1).collect();
    assert!(way[1..].iter().all(|it| (it - way[1]).abs() < 0.6), "{way:?}");
    comes(&mut s, n + 1, words("Now I know."));
    // Nothing moves, so nothing but the news itself asks for a picture, and the list builds what comes into sight one later.
    (0..2).for_each(|_| s.frame());
    let way: Vec<_> = (0..12).map(|_| (s.moment(), high(&mut s, ".answer", "Now I know.")).1).collect();
    assert!(way[1..].iter().all(|it| (it - way[1]).abs() < 0.6), "{way:?}");
}

/// Who helped is a step as the others: what stands at the right ends where theirs does.
#[test]
fn a_helper_ends_where_the_other_steps_end() {
    let (mut s, n) = works(3);
    let (tool, target) = (Tool::Agent, "Check the prices".into());
    comes(&mut s, n, Body::Call(Call { tool, target, state: CallState::Done, ..Call::default() }));
    // Those before it are in their line now, and this one stands under it.
    comes(&mut s, n + 1, read(9));
    s.run(600.0);
    // In a narrow window the steps leave the buttons in the corner their room, and so does it.
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(600.0);
        let mut ends = |what: &str| {
            let it = s.rect(s.all(what)[0]);
            it[0] + it[2]
        };
        let (helper, step) = (ends(".row-work .helped"), ends(".told-now:not(.bye)"));
        assert!((helper - step).abs() < 0.6, "{wide}: {helper} and {step}");
    }
}

/// The line opens into all steps that it counts, and what goes on stands under them. The next press is as before.
#[test]
fn a_press_shows_all_steps_before_the_last_ones_and_the_next_puts_them_away() {
    let (mut s, _) = works(9);
    for _ in 0..2 {
        s.press(".told-quiet");
        s.run(500.0);
        assert_eq!((s.all(".told-step").len(), shown(&s)), (4, ("Read 4 files".into(), 5)));
        s.press(".told-quiet");
        s.run(500.0);
        assert_eq!((s.all(".told-step").len(), shown(&s)), (0, ("Read 4 files".into(), 5)));
    }
}

/// A turn of a thousand steps, and so many more. What does not change is not drawn again. How long each picture took, sorted.
fn after_a_thousand(steps: usize) -> Vec<f64> {
    let (mut s, mut n) = works(1_000);
    let rows = |s: &Screen| -> std::collections::HashMap<_, _> {
        s.window.nova.desk.row_ids(thing(s)).collect::<std::collections::HashMap<_, _>>()
    };
    let (mut took, mut parts) = (vec![], vec![]);
    for step in 0..steps {
        let was = rows(&s);
        let began = std::time::Instant::now();
        comes(&mut s, n, read(1_000 + step));
        let hears = began.elapsed().as_secs_f64() * 1000.0;
        n += 1;
        let new = rows(&s).iter().filter(|(id, version)| was.get(id) != Some(version)).count();
        assert_eq!(new, 2, "the step, and how many came before");
        let first = s.moment();
        parts.push([hears, first.works, first.lays]);
        took.push(hears + first.works);
        for _ in 0..5 {
            took.push(s.moment().works);
        }
    }
    println!("heard, made, laid out: {:?}", &parts[steps - 10..]);
    took.sort_by(f64::total_cmp);
    took
}

#[test]
fn a_step_of_a_turn_of_a_thousand_draws_two_rows() {
    after_a_thousand(20);
}

/// Each step fits into one picture of a screen that shows 120 a second.
#[test]
#[ignore = "a measurement, for a machine that is still"]
fn a_step_of_a_turn_of_a_thousand_fits_into_a_picture() {
    let took = after_a_thousand(200);
    let [half, most] = [0.5, 0.95].map(|part| took[(took.len() as f64 * part) as usize]);
    let says = format!("1,000 steps: p50 {half:.2} ms, p95 {most:.2} ms");
    println!("{says}");
    notes("story-speed", &says);
    assert!(most < 8.3, "{says}");
}
