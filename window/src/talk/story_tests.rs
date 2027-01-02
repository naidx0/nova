//! The work of an agent as it goes on. It was the newest few steps with one line for all before them, until the owner chose:
//! "Every step stays, and everything that happens streams" (#730).

use nova_model::{Body, Call, CallState, Down, Ended, Item, ItemId, Tool, Why};

use super::tests::{hears, thing};
use crate::tests::{Screen, notes};

/// A step that is a row of its own. Files read one after the other are one row (LEAD, 30 December, #730).
fn step(n: usize) -> Body {
    let (tool, target) = (Tool::Write, format!("src/part-{n}.ts"));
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
    // Each step stands a second before it makes way for the next, so the clock at the wall goes on with what comes.
    crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
}

/// Days of talk, a sentence, and so many steps that nothing was said behind.
fn works(steps: usize) -> (Screen, usize) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    s.window.rate.screen = 120.0;
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let before = (0..30).map(|n| words(&format!("Thought {n} of the days before.")));
    hears(&mut s, before.chain([words("I look.")]).chain((0..steps).map(step)));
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

/// "What failed and nobody put right is folded too, with its red sign" (99, #743). When the same goes well it is put right, and
/// nothing that one reads moves.
#[test]
fn what_failed_is_red_until_it_is_put_right() {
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
    s.run(1200.0);
    assert_eq!(s.each(".told-now .told-wrong"), ["exit 2"], "{}", s.text());
    let colour =
        |s: &Screen, it: &str| s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::Color);
    let line = s.window.ui.closest(s.one(".told-now .told-wrong"), ".told-does").unwrap();
    let says = s.window.ui.query_all_in(line, ".told-what").unwrap()[0];
    assert_ne!(
        colour(&s, ".told-now .told-wrong"),
        s.window.ui.node(says).style().computed.color(stencil_ui::css::Property::Color)
    );
    // "What failed and nobody put right is folded too, with its red sign" (99, #743).
    (22..26).for_each(|n| goes(&mut s, step(n)));
    s.run(1200.0);
    assert_eq!(
        (s.all(".told-now .told-wrong").len(), s.each(".told-quiet.wrong .told-result")),
        (0, vec!["1 failed".into()]),
        "{}",
        s.text()
    );
    let high = high(&mut s, ".told-quiet", "files");
    goes(&mut s, ran("npm run deploy --silent", CallState::Done, ""));
    s.run(1200.0);
    // It is put right, and the line is calm again.
    assert_eq!((s.all(".told-quiet.wrong").len(), s.all(".told-now .told-wrong").len()), (0, 0), "{}", s.text());
    let now = self::high(&mut s, ".told-quiet", "files");
    assert!((now - high).abs() < 1.0, "nothing over the step that runs moves: {high} {now}");
}

/// Who opened a step and reads it goes on when the turn ends, also with the hand off it and back in the box.
#[test]
fn what_one_opened_and_reads_stays_open_when_the_turn_ends() {
    let (mut s, n) = works(9);
    let step = s.all(".told-now").into_iter().find(|it| s.window.ui.text_content(*it).contains("part-8.ts")).unwrap();
    let line = s.window.ui.query_all_in(step, "button").unwrap()[0];
    s.press_with(line, stencil_ui::PointerButton::Primary);
    s.press(".pane.on textarea");
    s.over_nothing();
    s.run(1200.0);
    assert_eq!(s.all(".told-now.told-open").len(), 1, "{}", s.text());
    comes(&mut s, n, words("Now I know."));
    comes(&mut s, n + 1, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    s.run(2400.0);
    assert_eq!((s.all(".told-now.told-open").len(), s.all(".took").len()), (1, 0), "{}", s.text());
}

/// "Nothing above the running step moves when the step changes" (99, #743). Until then all that is over it went up by its line.
#[test]
fn one_more_step_moves_nothing_over_it() {
    let (mut s, mut n) = works(9);
    assert_eq!((s.all(".told-now").len(), s.each(".told-quiet")), (3, vec!["Changed 6 files".to_owned()]));
    for at in 9..11 {
        let from = high(&mut s, ".told-quiet", "files");
        comes(&mut s, n, step(at));
        n += 1;
        for picture in 0..PICTURES * 2 {
            s.moment();
            let now = high(&mut s, ".told-quiet", "files");
            assert!((now - from).abs() < 0.6, "step {at}, picture {picture}: from {from} to {now}");
        }
        assert_eq!((s.all(".told-now").len(), s.says(".told-quiet")), (3, format!("Changed {} files", at - 2)));
    }
}

/// It speaks: every step stays where it is, and its words come under them.
#[test]
fn its_words_come_under_its_steps_and_no_step_goes() {
    let (mut s, n) = works(9);
    let mut was = high(&mut s, ".told-now", "part-8.ts");
    comes(&mut s, n, words("Now I know."));
    for _ in 0..PICTURES * 2 {
        s.moment();
        let now = high(&mut s, ".told-now", "part-8.ts");
        assert!(now <= was + 0.6 && was - now < 12.0, "in one movement: {was} {now}");
        was = now;
    }
    assert_eq!((s.all(".told-now").len(), s.each(".told-quiet")), (3, vec!["Changed 6 files".to_owned()]));
    assert!(high(&mut s, ".answer", "Now I know.") > was + 28.0);
}

/// No empty place waits for steps ("An empty place of 84 points stands under the first step until there are three", #730): each
/// comes under the one before it. A talk that does not fill its page stands still for that. In a long one what is over it goes
/// up by that line, in one movement and never in a jump. So it is over a message that waits under them, a bubble at the end of
/// the talk (LEAD, 30 December).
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
            hears(&mut s, [words("I look."), step(0)]);
            s.run(1200.0);
            (s, 3)
        };
        if bubble {
            let ends = "padding-bottom: calc(var(--air, 106px) + var(--room, 0px) + 72px)";
            s.window.ui.add_sheet("bubble", &format!(".talk-on-glass .talk-end, .talk-end {{ {ends}; }}"));
            s.run(1200.0);
        }
        for at in 1..6 {
            let said = high(&mut s, ".answer", "I look.");
            comes(&mut s, n, step(at));
            n += 1;
            let mut way = vec![said];
            for _ in 0..PICTURES * 2 {
                s.moment();
                way.push(high(&mut s, ".answer", "I look."));
            }
            println!("long {long}, step {at}: {way:.1?}");
            let most = way.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
            assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6) && most < 12.0, "{most}: {way:?}");
            // The line that counts comes with the fourth one, and after that nothing moves for a step (#755, number 182).
            let up = if long && at <= 3 { 30.0 } else { 0.0 };
            assert!((said - way[way.len() - 1] - up).abs() < 1.0, "long {long}, step {at}: {way:?}");
        }
        let (first, last) = (high(&mut s, ".told-quiet", "files"), high(&mut s, ".told-now", "part-5.ts"));
        assert!((last - first - 90.0).abs() < 0.6, "{first} {last}");
        let free = s.rect(s.one(".dock"))[1] - last - 30.0;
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
    for at in 9..12 {
        comes(&mut s, n, step(at));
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
    comes(&mut s, n, step(9));
    let way: Vec<_> = (0..12).map(|_| (s.moment(), high(&mut s, ".told-now", "part-9.ts")).1).collect();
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
    comes(&mut s, n + 1, step(9));
    s.run(600.0);
    // Who helped is in the line that counts, as the steps are (99, #743).
    s.press(".told-quiet[aria-expanded=false]");
    s.run(600.0);
    // In a narrow window the steps leave the buttons in the corner their room, and so does it.
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(600.0);
        let mut ends = |what: &str| {
            let it = s.rect(s.all(what)[0]);
            it[0] + it[2]
        };
        let (helper, step) = (ends(".row-work .helped"), ends(".told-now"));
        assert!((helper - step).abs() < 0.6, "{wide}: {helper} and {step}");
    }
}

/// A turn of a thousand steps, and so many more. What does not change is not drawn again. How long each picture took, sorted.
fn after_a_thousand(steps: usize) -> Vec<f64> {
    let (mut s, mut n) = works(1_000);
    let rows = |s: &Screen| -> std::collections::HashMap<_, _> {
        s.window.nova.desk.row_ids(thing(s)).collect::<std::collections::HashMap<_, _>>()
    };
    let (mut took, mut parts) = (vec![], vec![]);
    for at in 0..steps {
        let was = rows(&s);
        let began = std::time::Instant::now();
        comes(&mut s, n, step(1_000 + at));
        let hears = began.elapsed().as_secs_f64() * 1000.0;
        n += 1;
        let new = rows(&s).iter().filter(|(id, version)| was.get(id) != Some(version)).count();
        assert_eq!(new, 2, "the step, and the line that counts those before (99, #743)");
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
fn a_step_of_a_turn_of_a_thousand_draws_one_row() {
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
