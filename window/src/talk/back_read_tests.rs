//! The way back to a talk, read by one who did not build it (130, #743): what the storm of `back_tests` leaves out. Away for
//! longer than a minute, another width, a line that one opened, and a hand that is there.

use nova_desk::{RowId, View};

use super::rows::line_of;
use super::tests::thing;
use crate::nova::{WALL, now};
use crate::tests::Screen;

/// What stands in the talk and can be seen: which row, and how far under the upper edge it begins.
fn sight(s: &mut Screen) -> Vec<(RowId, f32)> {
    let scroll = s.one(".pane.on .talk-scroll");
    let [_, top, _, high] = s.rect(scroll);
    let all = s.window.ui.query_all_in(scroll, ".talk-rows > *").unwrap();
    let mut all: Vec<_> = all
        .into_iter()
        .filter_map(|it| Some((line_of(&s.window.ui, it)?.0, s.rect(it))))
        .filter(|(_, it)| it[1] + it[3] > top + 1.0 && it[1] < top + high)
        .map(|(id, it)| (id, it[1] - top))
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

fn rests(s: &Screen) -> bool {
    s.window.nova.desk.running().is_empty()
}

/// A talk of so many turns, each of so many steps and some words.
fn talks(turns: usize, steps: usize) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    for turn in 0..turns {
        let all: String = (0..steps)
            .map(|n| match n % 3 {
                0 => format!("read src/part-{turn}-{n}.ts\n"),
                1 => format!("ran npm test {turn}-{n} => 46 passed\n"),
                _ => format!("say I look at {turn}-{n}. It takes a piece as soon as it is there, and never waits for a second one. It takes a piece as soon as it is there.\n"),
            })
            .collect();
        s.press(".pane.on .field");
        s.does(stencil_ui::InputEvent::Text(format!("{all}say Turn {turn} is over.")));
        s.for_an_agent();
        s.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
        s.until_written("a turn is over", |s| s.says(".answer").contains(&format!("Turn {turn} is over.")) && rests(s));
    }
    s.window.ui.blur();
    s.run(1_000.0);
    s
}

/// Goes up by hand until this stands in sight.
fn goes_up_to(s: &mut Screen, words: &str) {
    for _ in 0..200 {
        let (top, seen) = (s.rect(s.one(".pane.on .talk-scroll")), s.all(".pane.on .talk-row"));
        let there = seen.into_iter().any(|it| {
            let r = s.rect(it);
            s.window.ui.text_content(it).contains(words) && r[1] > top[1] && r[1] < top[1] + top[3] / 2.0
        });
        let scroll = s.one(".pane.on .talk-scroll");
        // At the end one reads the end: what is free under the last words is gone when one comes back, and no line is looked for.
        let ends = s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y < 2.0;
        if there && !ends {
            s.run(1_500.0);
            return;
        }
        s.wheel(".pane.on .talk-scroll", -250.0);
        s.run(100.0);
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    panic!("never in sight: {words}\n{}", s.says(".pane.on .talk-rows"));
}

/// How far the first whole row that one read stands from its place, for so many pictures after the way back.
fn comes_back(s: &mut Screen, talk: nova_model::ThingId, was: &[(RowId, f32)], pictures: usize) -> Vec<f32> {
    let read = *was.iter().find(|it| it.1 >= 0.0).unwrap();
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    let mut all = vec![];
    for _ in 0..pictures {
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(4));
        let now = sight(s).into_iter().find(|it| it.0 == read.0);
        all.push(now.map_or(9_999.0, |it| it.1 - read.1));
    }
    all
}

fn worst(all: &[f32]) -> f32 {
    all.iter().map(|it| it.abs()).fold(0.0, f32::max)
}

fn leaves(s: &mut Screen) {
    s.press("#new-tab");
    s.run(400.0);
}

/// Time passes while one is away, and Nova looks at its clock now and then.
fn away(s: &mut Screen, minutes: i64) {
    let from = now();
    for n in 1..=minutes * 6 {
        WALL.set(Some(from + n * 10_000));
        s.window.nova.act(|_| ());
        s.run(32.0);
    }
}

#[test]
fn who_was_away_for_longer_than_a_minute_finds_what_they_read() {
    let mut red = vec![];
    for (minutes, up_to) in [
        (0, "Turn 1 is over"),
        (2, "Turn 1 is over"),
        (7, "Turn 1 is over"),
        (2, "Turn 6 is over"),
        (7, "Turn 6 is over"),
    ] {
        let mut s = talks(8, 30);
        let talk = thing(&s);
        goes_up_to(&mut s, up_to);
        let was = sight(&mut s);
        leaves(&mut s);
        away(&mut s, minutes);
        let all = comes_back(&mut s, talk, &was, 120);
        WALL.set(None);
        let right = all.iter().position(|it| it.abs() < 1.0);
        println!(
            "{minutes} minutes, at {up_to}: first {:.1}, right from picture {right:?}, last {:.1}",
            all[0], all[119]
        );
        if worst(&all) > 1.0 {
            red.push((minutes, up_to, all[0], all[119]));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}

#[test]
fn who_comes_back_in_a_window_of_another_width_finds_what_they_read() {
    let mut red = vec![];
    for (wide, high, scale) in
        [(1000.0, 800.0, 1.0), (700.0, 800.0, 1.0), (1440.0, 900.0, 1.0), (1000.0, 500.0, 1.0), (1000.0, 800.0, 1.5)]
    {
        let mut s = talks(4, 30);
        let talk = thing(&s);
        goes_up_to(&mut s, "Turn 1 is over");
        let was = sight(&mut s);
        leaves(&mut s);
        s.window.ui.set_viewport(wide, high, scale);
        s.run(300.0);
        let all = comes_back(&mut s, talk, &was, 90);
        let last = all[89];
        // What stood whole at the top stands there again, a little higher or lower for the row that is cut over it.
        let moves = all.iter().map(|it| (it - last).abs()).fold(0.0, f32::max);
        println!("{wide} by {high} at {scale}: first {:.1}, moves by {moves:.1}, last {last:.1}", all[0]);
        if moves > 1.0 || last.abs() > 150.0 {
            red.push((wide, high, scale, all[0], moves, last));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}

/// The place is kept as so many points into the row. In an answer of many pages that is another line once its lines are longer.
#[test]
fn who_reads_a_long_answer_finds_the_same_line_in_a_pane_of_another_width() {
    let points = |s: &mut Screen| {
        let scroll = s.one(".pane.on .talk-scroll");
        let [_, top, _, _] = s.rect(scroll);
        let all = s.window.ui.query_all_in(scroll, ".talk-rows li").unwrap();
        all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1] - top)).collect::<Vec<_>>()
    };
    let mut red = vec![];
    for (from, to) in [(640.0, 1_000.0), (1_000.0, 640.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(from, 800.0, 1.0);
        let line = "The jars of the market are counted twice, and then once more by hand. ";
        let all: String = (0..80).map(|it| format!("- Point {it}. {}\\n", line.repeat(2 + it % 9))).collect();
        s.does(stencil_ui::InputEvent::Text(format!("say These are they:\\n\\n{all}\\nThat is all.")));
        s.for_an_agent();
        s.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
        s.until("it is over", |s| s.says(".answer").contains("That is all.") && rests(s));
        s.run(1_500.0);
        let talk = thing(&s);
        s.window.ui.blur();
        s.wheel(".pane.on .talk-scroll", -1_500.0);
        s.run(1_000.0);
        let (read, at) = points(&mut s).into_iter().find(|it| it.1 >= 0.0).expect("a point in sight");
        leaves(&mut s);
        s.window.ui.set_viewport(to, 800.0, 1.0);
        s.run(300.0);
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        s.run(600.0);
        let is = points(&mut s).into_iter().find(|it| it.0 == read).map_or(9_999.0, |it| it.1);
        println!("{from} to {to}: {} was at {at:.0}, is at {is:.0}", &read[..8]);
        // About four lines of eighty points: nobody has to look for it.
        if (is - at).abs() > 100.0 {
            red.push((from, to, at, is));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}

#[test]
fn a_line_that_one_opened_and_reads_is_open_when_one_comes_back() {
    let mut s = talks(4, 30);
    let talk = thing(&s);
    goes_up_to(&mut s, "Turn 1 is over");
    let line = s.all(".pane.on .row-fold .took").into_iter().find(|it| {
        let r = s.window.ui.rect(*it).raw();
        r.y > 60.0 && r.y < 500.0
    });
    let line = line.expect("a line of work in sight");
    s.press_with(line, stencil_ui::PointerButton::Primary);
    s.run(1_500.0);
    let was = sight(&mut s);
    let open = s.window.nova.desk.rows(talk);
    println!("{open} rows, sees {}", was.len());
    for late in [false, true] {
        leaves(&mut s);
        if late {
            away(&mut s, 7);
        }
        let all = comes_back(&mut s, talk, &was, 90);
        WALL.set(None);
        println!("late {late}: first {:.1}, worst {:.1}, {} rows", all[0], worst(&all), s.window.nova.desk.rows(talk));
        assert!(worst(&all) < 1.0 && s.window.nova.desk.rows(talk) == open, "{late}: {all:?}");
    }
}

#[test]
fn the_hand_that_goes_on_reading_as_one_comes_back_is_not_pulled_back() {
    let mut red = vec![];
    // In the very first picture a turn of the wheel is lost, before this piece as well.
    for after in 2..6 {
        let mut s = talks(4, 30);
        let talk = thing(&s);
        goes_up_to(&mut s, "Turn 1 is over");
        leaves(&mut s);
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        for _ in 0..after {
            s.frame();
        }
        let scroll = s.all(".pane.on .talk-scroll");
        if scroll.is_empty() {
            continue;
        }
        let y = |s: &Screen| s.window.ui.node(s.one(".pane.on .talk-scroll")).scroll.y;
        let from = y(&s);
        s.wheel(".pane.on .talk-scroll", -300.0);
        s.run(1_000.0);
        println!("after {after} pictures: from {from} to {}", y(&s));
        if (from - y(&s)).abs() < 100.0 {
            red.push((after, from, y(&s)));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}

/// As above, with an agent that goes on in the meantime, and with a talk of a whole day.
#[test]
fn who_was_away_while_its_agent_went_on_finds_what_they_read() {
    let mut red = vec![];
    for (turns, minutes, at_end) in
        [(3, 2, false), (3, 7, false), (3, 2, true), (3, 7, true), (30, 2, false), (30, 7, false)]
    {
        let mut s = talks(turns, 30);
        let talk = thing(&s);
        let steps: String = (0..90)
            .map(|n| {
                format!("ran npm test late-{n} => 46 passed\nsay Late {n}. It takes a piece as soon as it is there.\n")
            })
            .collect();
        s.press(".pane.on .field");
        s.does(stencil_ui::InputEvent::Text(format!("say It is held.\nhold go\n{steps}say All is over.")));
        s.for_an_agent();
        s.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
        s.until("it holds", |s| s.says(".answer").contains("It is held."));
        s.window.ui.blur();
        s.run(1_000.0);
        if !at_end {
            goes_up_to(&mut s, "Turn 1 is over");
        }
        let was = sight(&mut s);
        leaves(&mut s);
        away(&mut s, minutes);
        s.goes_on("go");
        s.until("all is over", rests);
        away(&mut s, 2);
        let begun = std::time::Instant::now();
        let (all, saw) = if at_end {
            s.window.nova.act(|d| d.go(View::Thing(talk)));
            let all: Vec<_> = (0..150)
                .map(|_| {
                    s.frame();
                    std::thread::sleep(std::time::Duration::from_millis(4));
                    let scroll = s.one(".pane.on .talk-scroll");
                    s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y
                })
                .collect();
            (all, String::new())
        } else {
            s.window.nova.act(|d| d.go(View::Thing(talk)));
            s.frame();
            let saw: String = s.says(".pane.on .talk-rows").chars().take(80).collect();
            (comes_back(&mut s, talk, &was, 150), saw)
        };
        WALL.set(None);
        let right = all.iter().position(|it| it.abs() < 1.0);
        println!(
            "{turns} turns, {minutes} minutes, at the end {at_end}: first {:.1}, right from picture {right:?}, worst {:.1}, last {:.1}, {} ms in all, first saw {saw:?}",
            all[0],
            worst(&all),
            all[149],
            begun.elapsed().as_millis()
        );
        if worst(&all) > 1.0 {
            red.push((turns, minutes, at_end, all[0], right, all[149]));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}

/// The hand is at the end, and a little further up each time.
#[test]
fn a_hand_at_the_end_of_a_talk_that_grows_is_not_carried_along() {
    let mut red = vec![];
    for up in [2.0_f32, 6.0, 20.0, 60.0] {
        let mut s = talks(2, 20);
        let many: String = (0..60)
            .map(|n| format!("sleep 30\nsay Piece {n} is there. It takes a piece as soon as it is there.\n"))
            .collect();
        s.press(".pane.on .field");
        s.does(stencil_ui::InputEvent::Text(format!("{many}say All is over.")));
        s.for_an_agent();
        s.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
        s.until("it works", |s| s.says(".answer").contains("Piece 6 is there"));
        s.wheel(".pane.on .talk-scroll", -up);
        let was = sight(&mut s);
        let read = *was.iter().find(|it| it.1 >= 0.0).unwrap();
        let mut most = 0.0_f32;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !rests(&s) && std::time::Instant::now() < end {
            s.frame();
            std::thread::sleep(std::time::Duration::from_millis(4));
            let now = sight(&mut s).into_iter().find(|it| it.0 == read.0).map_or(9_999.0, |it| it.1 - read.1);
            most = most.max(now.abs());
        }
        println!("{up} up: {most:.1}");
        if most > 1.0 {
            red.push((up, most));
        }
    }
    assert!(red.is_empty(), "{red:?}");
}
