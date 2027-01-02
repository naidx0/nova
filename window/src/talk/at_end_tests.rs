//! Who presses "Done in …" under what Nova said sees what it did. That line stands at the very end of its talk, right over the
//! box, and what it opened came under the box: one saw an arrow over the line that one had pressed, and nothing else (181, #755).

use nova_model::{Body, Call, Ended, Why};
use stencil_ui::PointerButton;

use super::film_tests::said;
use super::stream_tests::{ran, words};
use super::tests::hears_in;
use crate::tests::Screen;

/// Nova's own talk with turns that are over, in its glass or on its page. Each did so many things, and said something between them.
fn nova_did(page: bool, turns: usize, steps: usize) -> (Screen, &'static str) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    s.say("say Good");
    s.until("Nova is there", |s| s.says(".answer").contains("Good") && s.window.nova.desk.nova().is_some());
    if page {
        crate::reach::page(&mut s.window.nova)
    } else {
        crate::reach::come(&mut s.window.nova)
    };
    s.run(400.0);
    let nova = s.window.nova.desk.nova().unwrap();
    let mut all = vec![];
    for turn in 0..turns {
        all.push(said(&format!("Question {turn}: what do we owe, and to whom?")));
        for step in 0..steps {
            if step % 3 == 0 {
                all.push(words(&format!("Now part {}. {}", step / 3, "It is right. ".repeat(12))));
            }
            let out = "one line of it\n".repeat(8);
            all.push(Body::Call(Call { out, ..ran(&format!("npm run {turn}-{step}"), "ok") }));
        }
        all.push(words(&format!("Answer {turn}: nothing that is due this month.")));
        all.push(Body::Ended(Ended { why: Why::Done, took: 77_000, ..Ended::default() }));
    }
    hears_in(&mut s, nova, all);
    s.run(4_000.0);
    (s, if page { ".messenger" } else { ".from-nova" })
}

/// Where the line of this one of the three turns stands, and each thing that it opened. Of a long talk only the end is drawn.
fn sees(s: &mut Screen, at: &str, turn: usize) -> (f32, Vec<[f32; 2]>) {
    let lines = s.all(&format!("{at} .told .took"));
    let line = s.rect(lines[lines.len() + turn - 3])[1];
    let steps = s.all(&format!("{at} .talk-row"));
    let steps = steps.into_iter().filter(|it| s.window.ui.text_content(*it).contains(&format!("npm run {turn}-")));
    let steps: Vec<_> = steps.collect();
    (line, steps.into_iter().map(|it| s.rect(it)).map(|it| [it[1], it[1] + it[3]]).collect())
}

/// Six things have room under the line, and all of them are seen. Of forty one sees as many as half of the page holds, and what
/// Nova said last still stands over them, so one knows where one is. The line goes up for that in one movement, and it stands still
/// when it is shut.
#[test]
fn what_nova_did_comes_into_sight_when_one_presses_done() {
    let mut wrong = vec![];
    for page in [false, true] {
        for steps in [1, 6, 40] {
            let how = format!("on its page: {page}, {steps} steps");
            let (mut s, at) = nova_did(page, 3, steps);
            let line = *s.all(&format!("{at} .told .took")).last().unwrap();
            let (scroll, box_) = (s.one(&format!("{at} .talk-scroll")), s.one(&format!("{at} .dock")));
            let (top, dock) = (s.rect(scroll)[1], s.rect(box_)[1]);
            let was = s.rect(line)[1];
            assert!(was > top + (dock - top) * 0.7 && was < dock, "{how}: it stands at {was}, over the box at {dock}");
            s.press_with(line, PointerButton::Primary);
            let picture = |s: &mut Screen| {
                s.moment();
                let line = *s.all(&format!("{at} .told .took")).last().unwrap();
                s.window.ui.rect_now(line).raw().y
            };
            let way: Vec<_> = (0..40).map(|_| picture(&mut s)).collect();
            s.run(600.0);
            let (now, did) = sees(&mut s, at, 2);
            let seen = did.iter().filter(|it| it[0] >= now && it[1] <= dock + 1.0).count();
            let (middle, far) = (top + (dock - top) * 0.5, was - now);
            if steps < 10 && seen != steps {
                wrong.push(format!("{how}: {seen} of it are seen, the line at {now}, {did:?} over {dock}"));
            }
            if steps < 10 && !s.all(".messenger.looks-up").is_empty() {
                wrong.push(format!("{how}: a button leads to the end, and nothing is left to go down to"));
            }
            if steps > 10 && (seen < 9 || now < middle - 30.0) {
                wrong.push(format!(
                    "{how}: {seen} of it are seen, the line at {now}, {middle} is the middle over {dock}"
                ));
            }
            // A twentieth of a second after the press it is still on its way, and no picture is a jump.
            let jump = way.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
            if way[0] - now < far * 0.05 || jump > far * 0.3 {
                wrong.push(format!("{how}: it went {far} up, {jump} of it in one picture: {way:?}"));
            }
            let line = *s.all(&format!("{at} .told .took")).last().unwrap();
            s.press_with(line, PointerButton::Primary);
            s.run(800.0);
            let (shut, left) = sees(&mut s, at, 2);
            if !left.is_empty() || (shut - now).abs() > 1.0 {
                wrong.push(format!("{how}: shut it stands at {shut}, it was at {now}, and {} are left", left.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Further up there is room under it, and the line that one presses stays where it is.
#[test]
fn the_line_of_an_earlier_turn_stays_where_it_is() {
    for page in [false, true] {
        let (mut s, at) = nova_did(page, 3, 6);
        let line = s.all(&format!("{at} .told .took"))[1];
        let was = s.rect(line)[1];
        let (top, dock) = (s.rect(s.one(&format!("{at} .talk-scroll")))[1], s.rect(s.one(&format!("{at} .dock")))[1]);
        if was < top {
            s.wheel(&format!("{at} .talk-scroll"), was - top - 200.0);
            s.run(600.0);
        }
        let line = s.all(&format!("{at} .told .took"))[1];
        let was = s.rect(line)[1];
        assert!(was > top && was < dock - 100.0, "it is in sight: {was} between {top} and {dock}");
        s.press_with(line, PointerButton::Primary);
        s.run(800.0);
        let (now, did) = sees(&mut s, at, 1);
        assert!((now - was).abs() < 1.0 && did.len() > 1, "on its page: {page}, from {was} to {now}, {did:?}");
    }
}

fn raced(page: bool, turns: usize, steps: usize, early: bool) -> (Screen, &'static str) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    s.say("say Good");
    s.until("Nova is there", |s| s.says(".answer").contains("Good") && s.window.nova.desk.nova().is_some());
    if page {
        crate::reach::page(&mut s.window.nova)
    } else {
        crate::reach::come(&mut s.window.nova)
    };
    s.frame();
    if !early { std::thread::sleep(std::time::Duration::from_millis(1_500)); s.run(400.0); }
    let nova = s.window.nova.desk.nova().unwrap();
    let mut all = vec![];
    for turn in 0..turns {
        all.push(said(&format!("Question {turn}: what do we owe, and to whom?")));
        for step in 0..steps {
            if step % 3 == 0 {
                all.push(words(&format!("Now part {}. {}", step / 3, "It is right. ".repeat(12))));
            }
            let out = "one line of it\n".repeat(8);
            all.push(Body::Call(Call { out, ..ran(&format!("npm run {turn}-{step}"), "ok") }));
        }
        all.push(words(&format!("Answer {turn}: nothing that is due this month.")));
        all.push(Body::Ended(Ended { why: Why::Done, took: 77_000, ..Ended::default() }));
    }
    hears_in(&mut s, nova, all);
    std::thread::sleep(std::time::Duration::from_millis(1_500));
    s.run(4_000.0);
    (s, if page { ".messenger" } else { ".from-nova" })
}

#[test]
fn diag_raced() {
    let mut all = vec![];
    for early in [true, false] {
        for n in 0..6 {
            let (s, at) = raced(n % 2 == 1, 3, 6, early);
            all.push(format!("turns put in {}: {} lines", if early { "before the answer" } else { "after the answer" }, s.all(&format!("{at} .told .took")).len()));
        }
    }
    panic!("{all:#?}");
}
