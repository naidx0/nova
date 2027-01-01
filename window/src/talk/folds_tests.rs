//! The block of helpers folds when all of them are done, and never where that would be in somebody's way.

use nova_desk::{HERE, View};
use nova_model::{Body, Call, Down, Ended, Item, ItemId, Mark, Row, RunId, Thing, ThingId, Why};
use stencil_ui::{InputEvent, Modifiers, Pointer};

use super::stream_tests::{Told, ran, read, runs, words};
use super::tests::{job, job_after, thing};
use crate::tests::Screen;

/// All of them came to their end, and one needs so many milliseconds of the window to hear of it.
fn all_done(s: &mut Screen, who: &[ThingId], rev: u64) {
    let rows = who.iter().map(|it| {
        let it = s.window.nova.desk.thing(*it).unwrap().clone();
        Row::Thing(Thing { rev, mark: Mark::Seen, line: "Found it.".into(), ..it })
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
}

fn lines(s: &Screen) -> usize {
    s.all(".job .rolls.opens .helper").len()
}

fn moves_to(s: &mut Screen, x: f32, y: f32) {
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    s.frame();
}

/// Into the free place at the left: a line can stand where `over_nothing` goes.
fn away(s: &mut Screen) {
    moves_to(s, 120.0, 300.0);
}

/// In the head stand the icons of their providers then, each once, and how long it took.
#[test]
fn when_all_are_done_the_lines_go_into_the_head_after_a_moment() {
    let mut s = Screen::new();
    let (_, who) = job(&mut s, 5, 0);
    away(&mut s);
    assert_eq!((lines(&s), s.says(".job-name"), s.says(".job-done")), (5, "5 helpers".into(), "5 at work".into()));
    all_done(&mut s, &who, 700);
    s.run(600.0);
    assert_eq!((lines(&s), s.all(".job .sign-done").len()), (5, 5), "one sees that they are done");
    s.run(900.0);
    assert_eq!((lines(&s), s.says(".job-name")), (0, "5 helpers done".into()));
    assert_eq!((s.all(".job-pile .who").len(), s.all(".job .sign-done").len()), (1, 0), "all five are of one provider");
    assert!(s.says(".job-done").contains("min"), "{}", s.says(".job"));
    s.shot("folded");
}

/// With its head in sight all over it stands still while it folds, and what stands under it comes up in one movement: never
/// down, never back, and no jump. With its head out of sight nothing moves of what one reads under it.
#[test]
fn what_stands_under_the_block_comes_up_with_it_and_nothing_else_moves() {
    // Its head is out of sight, in sight of a talk that is longer than the window, and of one that is not.
    for high in [400.0, 620.0, 900.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(900.0, high, 1.0);
        s.window.rate.screen = 120.0;
        // Enough stands above it that the end of the talk can stay where it is.
        let before: String = (1..12).map(|n| format!("What was found before, part {n}.\n\n")).collect();
        let (_, who) = job_after(&mut s, &before, 5, 0);
        away(&mut s);
        s.run(600.0);
        // One typed last, which is so whenever somebody sent them. What a key does has no movement, and this is no key.
        assert!(s.window.ui.has_class(s.window.ui.root(), "by-key"));
        all_done(&mut s, &who, 700);
        s.run(300.0);
        let at = |s: &mut Screen| {
            let below =
                s.all(".row-answer").into_iter().find(|it| s.window.ui.text_content(*it).contains("They are at it"));
            (s.rect(s.one(".job .work-head"))[1], s.rect(below.unwrap())[1])
        };
        let from = at(&mut s);
        let room = s.window.ui.node(s.one(".talk-scroll")).scroll.y;
        assert!(high > 500.0 || from.0 < 0.0 && room > 200.0, "out of sight, with enough above: {from:?}, {room}");
        let (mut heads, mut below) = (vec![from.0], vec![from.1]);
        for _ in 0..180 {
            let next = s.now + 1000.0 / 120.0;
            s.frame_at(next);
            let now = at(&mut s);
            heads.push(now.0);
            below.push(now.1);
        }
        assert_eq!(lines(&s), 0, "{high}: it folded");
        let stands = if high > 500.0 { &heads } else { &below };
        assert!(stands.iter().all(|it| (it - stands[0]).abs() < 0.6), "{high}: this should stand: {stands:?}");
        if high < 500.0 {
            continue;
        }
        assert!(below.windows(2).all(|it| it[1] <= it[0] + 0.6), "{high}: never down: {below:?}");
        let whole = below[0] - below[below.len() - 1];
        assert!((whole - 150.0).abs() < 1.0, "{high}: by its five lines: {whole}");
        let largest = below.windows(2).map(|it| it[0] - it[1]).fold(0.0, f32::max);
        assert!(largest < 80.0, "{high}: in one movement and no jump: {largest} of {below:?}");
    }
}

/// Not under the pointer, not under the keyboard and not while one reads further up. When that is over it does.
#[test]
fn it_never_folds_where_somebody_is() {
    // The pointer rests on a line.
    let mut s = Screen::new();
    let (_, who) = job(&mut s, 5, 0);
    let [x, y, ..] = s.rect(s.all(".job .helper")[2]);
    moves_to(&mut s, x + 60.0, y + 10.0);
    all_done(&mut s, &who, 700);
    s.run(3_000.0);
    assert_eq!(lines(&s), 5, "under the pointer");
    away(&mut s);
    s.run(1_500.0);
    assert_eq!(lines(&s), 0, "the pointer left");
    // The keyboard is in it.
    let mut s = Screen::new();
    let (_, who) = job(&mut s, 5, 0);
    away(&mut s);
    let line = s.all(".job .helper")[2];
    s.window.ui.focus(line);
    all_done(&mut s, &who, 700);
    s.run(3_000.0);
    assert_eq!(lines(&s), 5, "under the keyboard");
    s.window.nova.focus_box();
    s.run(1_500.0);
    assert_eq!(lines(&s), 0, "the keyboard left");
    // One reads further up.
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 440.0, 1.0);
    let (_, who) = job(&mut s, 5, 0);
    away(&mut s);
    let end = s.rect(s.one(".job .work-head"))[1];
    s.wheel(".talk-scroll", -60.0);
    away(&mut s);
    s.run(300.0);
    let was = s.rect(s.one(".job .work-head"));
    assert!(was[1] > end + 40.0, "one reads further up: {was:?}, and at the end {end}");
    all_done(&mut s, &who, 700);
    s.run(3_000.0);
    assert_eq!((lines(&s), s.rect(s.one(".job .work-head"))), (5, was), "further up nothing moves");
    s.wheel(".talk-scroll", 900.0);
    away(&mut s);
    s.run(1_800.0);
    assert_eq!(lines(&s), 0, "back at the end");
}

/// What the person folded or opened by hand stays so: while they work, when the last is done and after a restart.
#[test]
fn what_the_person_chose_for_a_block_stays() {
    for open in [true, false] {
        let mut s = Screen::new();
        let (home, who) = job(&mut s, 5, 0);
        s.press(".job-head");
        s.run(300.0);
        assert_eq!(lines(&s), 0);
        if open {
            s.press(".job-head");
        }
        away(&mut s);
        s.run(300.0);
        let stands = if open { 5 } else { 0 };
        all_done(&mut s, &who[..2], 700);
        s.run(300.0);
        assert_eq!(lines(&s), stands, "one that is done changes nothing");
        all_done(&mut s, &who, 701);
        s.run(2_500.0);
        assert_eq!(lines(&s), stands, "and all of them neither");
        let chosen = s.window.nova.desk.chosen_blocks().to_vec();
        assert!(chosen.len() == 1 && chosen[0].1 == open);
        let s = s.again();
        assert_eq!(s.window.nova.desk.chosen_blocks(), chosen, "of {home:?} after a restart");
    }
}

/// They ended while another talk was in front. When one comes back it is folded, from the first picture on.
#[test]
fn an_older_talk_opens_with_the_block_folded_and_nothing_moves() {
    let mut s = Screen::new();
    let (home, who) = job(&mut s, 5, 0);
    s.press("#new-tab");
    s.run(300.0);
    all_done(&mut s, &who, 700);
    s.run(100.0);
    s.window.nova.act(|d| d.go(View::Thing(home)));
    s.run(34.0);
    let high = |s: &mut Screen| s.rect(s.one(".job"))[3];
    assert_eq!((thing(&s), lines(&s), high(&mut s)), (home, 0, 28.0));
    let pile = |s: &mut Screen| s.all(".job-pile > span").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let was = pile(&mut s);
    assert_eq!((was.len(), s.all(".job-folds, .job-opens").len()), (1, 0), "all five are of one provider");
    s.run(400.0);
    assert_eq!((pile(&mut s), high(&mut s)), (was, 28.0));
}

/// Whoever wants less motion has it at once.
#[test]
fn with_less_motion_the_lines_are_gone_in_one_picture() {
    let mut s = Screen::new();
    s.window.rate.screen = 120.0;
    s.window.ui.reduced_motion = true;
    let (_, who) = job(&mut s, 5, 0);
    away(&mut s);
    all_done(&mut s, &who, 700);
    let mut seen = vec![];
    for _ in 0..180 {
        let next = s.now + 1000.0 / 120.0;
        s.frame_at(next);
        let high = s.rect(s.one(".job"))[3].round() as i32;
        if seen.last() != Some(&high) {
            seen.push(high);
        }
    }
    assert_eq!(seen, [178, 28]);
}

/// So many in one block, all at work, called "Part 1" and so on as they were sent.
fn parts(s: &mut Screen, many: usize) -> Vec<ThingId> {
    let (_, who) = job(s, many, 0);
    let rows = who.iter().enumerate().map(|(n, it)| {
        let it = s.window.nova.desk.thing(*it).unwrap().clone();
        Row::Thing(Thing { rev: 650, name: format!("Part {}", n + 1), ..it })
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 650, rows, anew: false }));
    away(s);
    s.run(600.0);
    who
}

/// Who has a line, without one that is on its way out, and where each is seen.
fn has_line(s: &mut Screen) -> Vec<(usize, f32)> {
    let cards = s.all(".job-lines > .crew-card:not(.bye)");
    let number = |s: &Screen, it| {
        let name = s.window.ui.query_all_in(it, ".helper-name .fades").unwrap()[0];
        s.window.ui.text_content(name).trim_start_matches("Part ").parse().unwrap()
    };
    cards.into_iter().map(|it| (number(s, it), s.rect(it)[1])).collect()
}

/// What matters is who works. Of 36 of which fifteen end those at work have the lines: one that is done keeps its own for two
/// seconds, then the next at work comes in at the end, not more than once a second and all in one movement.
#[test]
fn of_many_those_at_work_have_the_lines() {
    let mut s = Screen::new();
    s.window.rate.screen = 120.0;
    let who = parts(&mut s, 36);
    let numbers = |all: &[(usize, f32)]| all.iter().map(|it| it.0).collect::<Vec<_>>();
    let mut last = has_line(&mut s);
    assert_eq!(numbers(&last), (1..=8).collect::<Vec<_>>());
    let more = |s: &mut Screen| s.rect(s.one(".job-more"))[1];
    let (under, start) = (more(&mut s), s.now);
    let (mut ended, mut changes) = (vec![], vec![]);
    while s.now < start + 14_000.0 {
        // One ends in each third of a second.
        if ended.len() < 15 && s.now >= start + 330.0 * ended.len() as f64 {
            all_done(&mut s, &who[ended.len()..=ended.len()], 700 + ended.len() as u64);
            ended.push(s.now);
        }
        let next = s.now + 1000.0 / 120.0;
        s.frame_at(next);
        let now = has_line(&mut s);
        assert!(now.len() == 8 && now.windows(2).all(|it| it[0].0 < it[1].0), "as they were sent: {now:?}");
        assert!((more(&mut s) - under).abs() < 0.6, "nothing under them moves");
        // The edge of what comes up covers the one that goes. Where it is seen and where it is can be a picture apart.
        if changes.last().is_some_and(|it: &(f64, Vec<usize>)| s.now - it.0 < 80.0) {
            for goes in s.all(".job-lines > .bye") {
                let y = s.rect(goes)[1];
                let ends = y + crate::glide::shown(&s.window.ui, goes, 30.0).clamp(0.0, 30.0);
                let mixes = now.iter().find(|it| it.1 + 30.0 > y + 1.0 && it.1 < ends - 16.0);
                assert!(mixes.is_none() || ends <= y, "{mixes:?} over one from {y} to {ends}");
            }
        }
        for (who, y) in &now {
            let Some((_, was)) = last.iter().find(|it| it.0 == *who) else { continue };
            assert!(*y <= was + 0.6, "{who} never goes down: {was} to {y}");
        }
        let gone: Vec<_> = numbers(&last).into_iter().filter(|it| !numbers(&now).contains(it)).collect();
        if !gone.is_empty() {
            // Those that stay are seen where they were, and set out from there.
            let jumps = now.iter().filter_map(|it| Some(last.iter().find(|was| was.0 == it.0)?.1 - it.1));
            let jumps = jumps.fold(0.0, f32::max);
            assert!(jumps < 0.5 * 30.0 * gone.len() as f32 + 1.0, "{gone:?} jump {jumps}");
            for it in &gone {
                assert!(s.now - ended[it - 1] >= 1_990.0, "{it} was seen done: {}", s.now - ended[it - 1]);
            }
            changes.push((s.now, gone));
        }
        last = now;
    }
    assert_eq!(numbers(&last), (16..=23).collect::<Vec<_>>());
    assert!(changes.windows(2).all(|it| it[1].0 - it[0].0 >= 990.0), "{changes:?}");
    assert!(changes.len() < 12 && changes.iter().any(|it| it.1.len() > 1), "several go together: {changes:?}");
    assert_eq!((s.says(".job-name"), s.says(".job-done")), ("36 helpers".into(), "21 at work, 15 done".into()));
    assert_eq!(s.says(".job-more"), "28 more");
}

/// Under the pointer no line changes. When it left all of it is caught up with at once.
#[test]
fn no_line_changes_where_somebody_is() {
    let mut s = Screen::new();
    let who = parts(&mut s, 36);
    let numbers = |s: &mut Screen| has_line(s).iter().map(|it| it.0).collect::<Vec<_>>();
    let [x, y, ..] = s.rect(s.all(".job .helper")[2]);
    moves_to(&mut s, x + 60.0, y + 10.0);
    all_done(&mut s, &who[..5], 700);
    s.run(5_000.0);
    assert_eq!(numbers(&mut s), (1..=8).collect::<Vec<_>>());
    away(&mut s);
    s.run(100.0);
    assert_eq!(numbers(&mut s), (6..=13).collect::<Vec<_>>());
}

/// 36 of which fifteen end one after the other, 120 pictures a second: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_the_lines_that_change() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 620.0, 2.0);
    s.window.rate.screen = 120.0;
    let who = parts(&mut s, 36);
    for n in 0..960_usize {
        if n.is_multiple_of(40) && n / 40 < 15 {
            all_done(&mut s, &who[n / 40..=n / 40], 700 + n as u64);
        }
        let next = s.now + 1000.0 / 120.0;
        s.frame_at(next);
        s.picture(&folder.join(format!("lines-{n:04}.png")));
    }
    assert_eq!(s.all(".job-lines > .crew-card:not(.bye)").len(), 8);
}

/// Five finish one after the other while the answer is being written below them, 120 pictures a second:
/// `NOVA_PICTURES=<folder>`, and `ffmpeg` makes a film of them.
#[test]
#[ignore = "a film to look at"]
fn film_of_the_block_that_folds() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 620.0, 2.0);
    s.window.rate.screen = 120.0;
    let (a, who) = job(&mut s, 5, 0);
    away(&mut s);
    s.run(900.0);
    // After the seven of `job`, which begin with the twentieth.
    let (run, at) = (Some(nova_model::RunId::new()), crate::nova::now());
    let id = ItemId::new();
    let words = "What holds in all five: answer the part that can be proven, put its source beside it, and say in one line \
        what is missing. Two readers that do not know each other find more than one who looks twice, and whoever wrote the \
        code should not be the one who writes its cases.";
    let words: Vec<&str> = words.split_inclusive(' ').collect();
    let ends = [40, 90, 130, 180, 230];
    for n in 0..520_usize {
        if let Some(at) = ends.iter().position(|it| *it == n) {
            all_done(&mut s, &who[at..=at], 700 + at as u64);
        }
        // Nine words a second.
        if n > 150 && n.is_multiple_of(13) && (n - 150) / 13 <= words.len() {
            let text = words[..(n - 150) / 13].concat();
            let done = (n - 150) / 13 == words.len();
            let body = nova_model::Body::Words { text, done };
            let rev = 800 + n as u64;
            let item = Item { id, thing: a, n: 27, rev, at, run, stands: None, body };
            let down = Down::Items { thing: a, rev, items: vec![item], older: None, anew: false };
            s.window.nova.act(|d| d.hear(HERE, down));
        }
        let next = s.now + 1000.0 / 120.0;
        s.frame_at(next);
        s.picture(&folder.join(format!("fold-{n:04}.png")));
    }
    assert_eq!(lines(&s), 0);
}

/// The end of its last row, how high its page is over the box, and how much of it is over the upper edge.
fn ends(t: &mut Told) -> [f32; 3] {
    let scroll = t.s.one(".talk-scroll");
    let ([_, top, ..], rows) = (t.s.rect(scroll), t.s.all(".talk-row"));
    let end = rows.into_iter().map(|it| t.s.rect(it)).map(|it| it[1] + it[3]).fold(f32::NEG_INFINITY, f32::max);
    [end - top, t.s.rect(t.s.one(".dock"))[1] - top, t.s.window.ui.node(scroll).scroll.y]
}

/// All of it is there, or it reaches down over a third of its page at the least, in each of so many pictures.
fn reaches_down(t: &mut Told, pictures: usize, when: &str) {
    for n in 0..pictures {
        let [end, page, over] = ends(t);
        assert!(
            over == 0.0 || end > page / 3.0 - 1.0,
            "{when}, picture {n}: it ends at {end} of {page}, {over} are over it"
        );
        t.s.run(1000.0 / 60.0);
    }
}

fn hears(t: &mut Told, body: Body) {
    t.n += 1;
    let n = t.n;
    t.hears(ItemId::new(), n, body, 0);
}

/// So many things that it set out to do, and then a step that runs and prints.
fn works_on(parts: usize) -> (Told, ItemId, u64) {
    let mut t = Told::new();
    for n in 0..parts {
        hears(&mut t, words(&format!("Let me go through part {n} of the shop.")));
        hears(&mut t, Body::Call(read(&format!("src/part-{n}.ts"))));
        hears(&mut t, Body::Call(ran(&format!("npm run part-{n}"), "9 passed")));
    }
    let (id, n) = t.puts(Body::Call(Call { out: "ok 1\nok 2\nok 3\n".into(), ..runs("npm test") }), 5_000);
    t.s.run(600.0);
    (t, id, n)
}

/// Its last step is over, it says what came of that, and the message that waited begins the next turn: all of it in a moment.
fn goes_on(t: &mut Told, (id, n): (ItemId, u64)) {
    t.hears(id, n, Body::Call(ran("npm test", "3 passed")), 0);
    t.s.run(32.0);
    hears(t, words("All of it works."));
    hears(t, Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
    t.run = Some(RunId::new());
    hears(t, super::film_tests::said("And now the next thing."));
}

/// A message waited and goes out as the turn before it ends. The last step of that had gone into the line over it a moment ago,
/// for which all stays where it stands. Then all of its work went into one line, nothing was left where it stood, and the page
/// was empty until the agent had filled another one.
#[test]
fn a_message_that_waited_goes_out_and_the_page_is_not_empty() {
    for parts in [30, 12, 8, 4] {
        let (mut t, id, n) = works_on(parts);
        goes_on(&mut t, (id, n));
        reaches_down(&mut t, 90, &format!("{parts} parts"));
        assert_eq!(t.s.all(".took").len(), 1, "it went into its line: {}", t.s.text());
        let [end, page, over] = ends(&mut t);
        assert!(over == 0.0 || page - end < 60.0, "{parts} parts: it ends at {end} of {page}, {over} are over it");
    }
}

/// The pointer lay over the steps, so they stood. They are put away once they are over the upper edge, and each step of the next
/// turn goes into the line over it meanwhile.
#[test]
fn what_is_put_away_over_the_page_takes_nothing_from_what_one_sees() {
    for parts in [30, 12, 8, 4] {
        let (mut t, id, n) = works_on(parts);
        let step = *t.steps().last().unwrap();
        t.s.over(step);
        goes_on(&mut t, (id, n));
        assert!(t.s.all(".took").is_empty(), "somebody is there");
        for n in 0..60 {
            hears(&mut t, Body::Call(read(&format!("src/next-{n}.ts"))));
            if n % 3 == 2 {
                hears(&mut t, words(&format!("Now part {n} of the next thing.")));
            }
            reaches_down(&mut t, 12, &format!("{parts} parts, step {n}"));
        }
    }
}

/// The last step had gone into its line a moment ago, for which all stays where it stands, and then the whole turn is put away in
/// one picture: somebody comes back to it, or wants less motion, as over Remote Desktop. The talk took the place where it had
/// stood for the one where it stands, and held that in the very same picture: nothing of it was there.
#[test]
fn a_turn_that_is_put_away_at_once_leaves_no_empty_page() {
    for parts in [30, 12, 8, 4] {
        for less in [false, true] {
            let (mut t, id, n) = works_on(parts);
            t.s.window.ui.reduced_motion = less;
            t.hears(id, n, Body::Call(ran("npm test", "3 passed")), 0);
            t.s.run(32.0);
            hears(&mut t, words("All of it works."));
            hears(&mut t, ended());
            if less {
                hears(&mut t, super::film_tests::said("And the next thing."));
            } else {
                let it = thing(&t.s);
                t.s.window.nova.act(|d| d.stand(it, u64::MAX));
            }
            let when = format!("{parts} parts, less motion {less}");
            reaches_down(&mut t, 90, &when);
            assert_eq!(t.s.all(".took").len(), 1, "it went into its line: {}", t.s.text());
            let [end, page, over] = ends(&mut t);
            assert!(over == 0.0 || page - end < 60.0, "{when}: it ends at {end} of {page}, {over} are over it");
        }
    }
}

fn ended() -> Body {
    Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() })
}

/// Whatever comes in one picture, and whatever ended, moved or was put away a moment before: who reads the end sees some of it.
/// `NOVA_STORMS=<how many>` for more of them.
#[test]
fn who_reads_the_end_always_sees_some_of_it() {
    let many = std::env::var("NOVA_STORMS").ok().and_then(|it| it.parse().ok()).unwrap_or(4);
    (1..=many).for_each(storm);
}

fn storm(seed: u64) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut any = move |of: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % of
    };
    let mut t = Told::new();
    let (mut run, mut thought, mut did) = (None, None, vec![]);
    for step in 0..90 {
        for _ in 0..=any(6) {
            let what = any(14);
            did.push(what);
            // What goes on is over before anything else comes, as its engine does it.
            if let Some((id, n)) = run.take_if(|_| what != 7) {
                t.hears(id, n, Body::Call(ran("npm test", "3 passed")), 0);
            }
            if let Some((id, n, text)) = thought.take_if(|_| what != 8) {
                t.hears(id, n, Body::Thought { text, took: Some(4_000) }, 0);
            }
            match what {
                0..=2 => hears(
                    &mut t,
                    words(&format!("Now part {step} of the shop.\n\n{}", "It is right. ".repeat(any(60) as usize))),
                ),
                3..=5 => hears(&mut t, Body::Call(read(&format!("src/part-{step}.ts")))),
                6 => hears(&mut t, Body::Call(ran(&format!("npm run part-{step}"), "9 passed"))),
                7 => {
                    let (id, n) = run.unwrap_or_else(|| {
                        t.n += 1;
                        (ItemId::new(), t.n)
                    });
                    let out = "ok\n".repeat(any(40) as usize);
                    t.hears(id, n, Body::Call(Call { out, ..runs("npm test") }), 5_000);
                    run = Some((id, n));
                }
                8 => {
                    let (id, n, was) = thought.take().unwrap_or_else(|| {
                        t.n += 1;
                        (ItemId::new(), t.n, String::new())
                    });
                    let text = was + &"The rows come twice, so somebody asks twice. ".repeat(any(90) as usize + 1);
                    t.hears(id, n, Body::Thought { text: text.clone(), took: None }, 0);
                    thought = Some((id, n, text));
                }
                9 | 10 => {
                    hears(&mut t, words("All of it works."));
                    hears(&mut t, ended());
                    t.run = Some(RunId::new());
                    if any(2) == 0 {
                        t.s.run(16.0 * any(30) as f64);
                    }
                    hears(&mut t, super::film_tests::said("And now the next thing."));
                }
                11 => {
                    let it = thing(&t.s);
                    t.s.window.nova.act(|d| d.stand(it, u64::MAX));
                }
                12 => t.s.window.ui.reduced_motion = any(2) == 0,
                _ => match t.steps().last().filter(|_| any(3) == 0) {
                    Some(it) => t.s.over(*it),
                    None => t.s.over_nothing(),
                },
            }
        }
        for picture in 0..any(9) {
            t.s.frame();
            let [end, page, over] = ends(&mut t);
            assert!(
                over == 0.0 || end >= 70.0,
                "storm {seed}, step {step}, picture {picture}: it ends at {end} of {page}, {over} are over it; {did:?}"
            );
        }
        did.clear();
    }
}

/// A step takes the place of a thought that was longer than its page (99, #743), and the page is never empty for it: the line of
/// that step is in sight in each picture, and what was said before comes back over it.
#[test]
fn a_step_after_a_thought_longer_than_the_page_leaves_no_empty_page() {
    let mut t = Told::new();
    for n in 0..12 {
        hears(&mut t, Body::Call(read(&format!("src/part-{n}.ts"))));
        hears(&mut t, words(&format!("Part {n} is right.")));
    }
    let text = "The rows come twice, so somebody asks twice. ".repeat(120);
    t.n += 1;
    let (id, n) = (ItemId::new(), t.n);
    t.says(id, n, Body::Thought { text: text.clone(), took: None }, 0);
    t.s.run(9_000.0);
    let place = |t: &mut Told| {
        let (top, [_, y, _, high]) = (t.s.rect(t.s.one(".talk-scroll"))[1], t.s.rect(t.s.one(".told-thinks")));
        [y - top, y - top + high]
    };
    let [begins, lower] = place(&mut t);
    assert!(begins < -300.0 && lower > 500.0, "longer than its page: from {begins} to {lower}");
    t.hears(id, n, Body::Thought { text, took: Some(9_000) }, 0);
    hears(&mut t, Body::Call(runs("npm test")));
    for n in 0..90 {
        t.s.run(1000.0 / 60.0);
        let (top, dock) = (t.s.rect(t.s.one(".talk-scroll"))[1], t.s.rect(t.s.one(".dock"))[1]);
        let step = t.s.all(".told-now:not(.bye)").into_iter().last().unwrap_or_else(|| panic!("{n}: {}", t.s.text()));
        let [_, y, _, high] = t.s.rect(step);
        assert!(y >= top && y + high <= dock + 1.0, "picture {n}: the step is at {y} of {top} to {dock}");
    }
    let said = t.s.all(".talk-rows .answer").into_iter().map(|it| t.s.rect(it)).collect::<Vec<_>>();
    let top = t.s.rect(t.s.one(".talk-scroll"))[1];
    assert!(said.iter().any(|it| it[1] >= top), "nothing of what was said is in sight: {said:?}");
}
