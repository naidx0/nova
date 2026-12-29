//! The work of an agent as one run: a head, its last five steps, and what came before them in one line.

use nova_model::{Body, Call, CallState, Down, Item, ItemId, Tool};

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

/// Its five lines stay as high for the hundredth step, and the head does not move while they pass.
#[test]
fn one_more_step_moves_the_others_up_and_not_the_head() {
    let (mut s, mut n) = works(9);
    assert_eq!((s.all(".row-run").len(), s.says(".row-older"), s.all(".row-work").len()), (1, "+4".into(), 5));
    let head = high(&mut s, ".row-run", "Working");
    let mut from = high(&mut s, ".row-work", "part-8.ts");
    for step in 9..12 {
        comes(&mut s, n, read(step));
        n += 1;
        let mut way = vec![];
        for _ in 0..PICTURES {
            s.moment();
            assert!((high(&mut s, ".row-run", "Working") - head).abs() < 0.6);
            way.push(high(&mut s, ".row-work", &format!("part-{}.ts", step - 1)));
        }
        println!("{from} {way:?}");
        assert!((way[0] - from).abs() < 8.0, "it sets out from where it stood: {from} {way:?}");
        assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6 && it[0] - it[1] < 12.0), "in one movement: {way:?}");
        assert!(from - way[PICTURES - 1] > 20.0);
        from = high(&mut s, ".row-work", &format!("part-{step}.ts"));
    }
}

/// It speaks: the five go into their one line, and the words come up into the room in one movement.
#[test]
fn a_run_that_is_over_gives_its_room_back_in_one_movement() {
    let (mut s, n) = works(9);
    let head = high(&mut s, ".row-run", "Working");
    comes(&mut s, n, words("Now I know."));
    let mut way = vec![];
    for _ in 0..PICTURES {
        s.moment();
        assert!((high(&mut s, ".row-rest", "Read 9 files") - head).abs() < 0.6, "its line stands where the head stood");
        way.push(high(&mut s, ".answer", "Now I know."));
    }
    println!("{head} {way:?}");
    assert!(way[0] - way[PICTURES - 1] > 100.0, "it comes from below: {way:?}");
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6), "in one movement: {way:?}");
    assert_eq!(s.all(".row-run, .row-older, .row-work").len(), 0);
}

/// The second step gives the first one a head. What is over both goes up for it, and the first step never goes down.
#[test]
fn the_first_step_stays_where_it_is_when_it_gets_a_head() {
    let (mut s, n) = works(1);
    let was = high(&mut s, ".row-work", "part-0.ts");
    comes(&mut s, n, read(1));
    let mut way = vec![];
    for _ in 0..PICTURES {
        s.moment();
        let scroll = s.one(".talk-scroll");
        way.push([
            high(&mut s, ".row-work", "part-0.ts"),
            high(&mut s, ".row-run", "Working"),
            s.window.ui.node(scroll).scroll.y,
        ]);
    }
    println!("{was} {way:?}");
    assert!((way[0][0] - was).abs() < 4.0, "{was} {way:?}");
    assert!(way.windows(2).all(|it| it[1][0] <= it[0][0] + 0.6), "it goes up and never down: {way:?}");
    s.run(600.0);
    let (head, first) = (high(&mut s, ".row-run", "Working"), high(&mut s, ".row-work", "part-0.ts"));
    assert!(first - head > 20.0 && first - head < 40.0, "{head} {first}");
}

/// A talk that does not fill its page has nowhere to go up to. What was said stays, and the step goes down once, in one
/// movement, as its head comes.
#[test]
fn in_a_short_talk_the_first_step_goes_down_for_its_head_and_nothing_else_moves() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    s.window.rate.screen = 120.0;
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    hears(&mut s, [words("I look."), read(0)]);
    s.run(1200.0);
    let (said, was) = (high(&mut s, ".answer", "I look."), high(&mut s, ".row-work", "part-0.ts"));
    let edge = |s: &mut Screen| {
        let line = s.all(".row-work .work-line")[0];
        s.window.ui.rect_now(line).raw().x
    };
    let mut aside = edge(&mut s);
    comes(&mut s, 3, read(1));
    let mut way = vec![was];
    for _ in 0..PICTURES {
        s.moment();
        assert!((high(&mut s, ".answer", "I look.") - said).abs() < 0.6, "what was said stays");
        way.push(high(&mut s, ".row-work", "part-0.ts"));
        let x = edge(&mut s);
        assert!(x > aside - 0.6 && x - aside < 13.0, "it goes in under its head, and does not jump: {aside} {x}");
        aside = x;
    }
    let far = way[PICTURES] - was;
    assert!(far > 20.0 && far < 40.0, "{way:?}");
    assert!(way.windows(2).all(|it| it[1] > it[0] - 0.6 && it[1] - it[0] < far / 2.0), "in one movement: {way:?}");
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
    let way: Vec<_> = (0..12).map(|_| (s.moment(), high(&mut s, ".row-work", "part-9.ts")).1).collect();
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
    s.run(600.0);
    let mut ends = |what: &str| {
        let it = s.rect(s.all(what)[0]);
        it[0] + it[2]
    };
    let (helper, step) = (ends(".row-work .helped"), ends(".row-work .work-head"));
    assert!((helper - step).abs() < 0.6, "{helper} and {step}");
}

/// The head opens into all steps, and so does what came before the last ones. The next press is as before.
#[test]
fn a_press_shows_all_steps_and_the_next_the_last_ones() {
    let (mut s, _) = works(9);
    for what in [".row-run .took", ".row-older .work-line"] {
        s.press(what);
        s.run(500.0);
        assert_eq!((s.all(".row-work").len(), s.all(".row-older").len()), (9, 0), "{what}");
        s.press(".row-run .took");
        s.run(500.0);
        assert_eq!((s.all(".row-work").len(), s.says(".row-older")), (5, "+4".into()), "{what}");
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
