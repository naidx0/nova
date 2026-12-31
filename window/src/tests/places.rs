//! What one reads stays where the hand takes it, while one goes up through a long talk: rows turn out higher than they were
//! taken for, older ones come, and an answer grows at the end.

use std::collections::HashMap;
use std::time::Duration;

use stencil_ui::{InputEvent, Key, Modifiers, NodeId, ScrollPhase};

use super::Screen;
use crate::talk::tests::page_png;

/// So many answers, each fifth with a picture, a table or code, as somebody finds them who opens Nova again. One more is
/// written at the end.
fn long(many: usize) -> Screen {
    let mut s = Screen::new();
    let pictures: Vec<_> =
        (0..6).map(|n| page_png(&s, &format!("shop-{n}.png"), [40 + 30 * n as u8, 90, 160, 255])).collect();
    let says = |n: usize| {
        let words = "The reader takes a piece as soon as it is there, and never waits for a second one. ";
        let words: Vec<_> = (0..1 + n % 4).map(|k| words.repeat(1 + (n * 7 + k * 3) % 6)).collect();
        let more = match (n % 5, n / 5 % 3) {
            (0, 0) => format!("\\n\\n![the shop]({})", pictures[n / 15 % pictures.len()]),
            (0, 1) => (0..12)
                .fold("\\n\\n| Part | After |\\n|---|---:|".into(), |all, k| format!("{all}\\n| part {k} | {k} ms |")),
            (0, _) => {
                (0..30).fold("\\n\\n```rust".into(), |all, k| format!("{all}\\nlet sum_{k} = total(&basket[{k}..]);"))
                    + "\\n```"
            }
            _ => String::new(),
        };
        format!("say Line {n}. {}{more}", words.join("\\n\\n"))
    };
    let all: Vec<_> = (0..many).map(says).collect();
    s.does(InputEvent::Text(all.join("\n")));
    s.key(Key::Enter, Modifiers::default());
    let last = format!("Line {}.", many - 1);
    s.until("the last line", |s| s.window.nova.desk.running().is_empty() && s.says(".answer").contains(&last));
    // The window opens again: only the end of the talk is here.
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("its end", |s| s.says(".answer").contains(&last));
    s.say("stream 900 large");
    s.until("it writes", |s| s.window.nova.desk.running().len() == 1);
    s.window.ui.blur();
    s.run(1000.0);
    s
}

/// The lines, pictures and rows of tables in sight, and where each stands. The head of a table stays while one goes past it.
fn lines(s: &mut Screen, talk: NodeId) -> HashMap<NodeId, f32> {
    let [_, from, _, high] = s.rect(talk);
    let all = s.all(".talk-rows :is(p, tbody tr, img, pre code > *)").into_iter().map(|it| (it, s.rect(it)));
    all.filter(|(_, r)| r[3] > 0.0 && r[1] + r[3] > from && r[1] < from + high).map(|(it, r)| (it, r[1])).collect()
}

/// Each line goes as far as the hand asked, in every picture: with two fingers, with a throw and in small steps. The wheel glides,
/// so there it is the whole way that counts, and that no picture goes back.
#[test]
fn what_one_reads_stays_under_the_hand_all_the_way_up_a_long_talk() {
    let mut s = long(160);
    let mut faults = vec![];
    for scale in [1.0, 1.5] {
        s.window.ui.set_viewport(1440.0, 900.0, scale);
        s.run(200.0);
        for (name, by, precise, every) in [
            ("two fingers", 45.0, true, 1),
            ("small steps", 7.0, true, 1),
            ("a wheel", 100.0, false, 6),
            ("a throw", 400.0, true, 1),
        ] {
            if !s.all(".looks-up .to-end").is_empty() {
                s.press(".to-end");
            }
            s.run(1500.0);
            let talk = s.one(".pane.on .talk-scroll");
            let ((x, y), phase, mods) = (s.middle(talk), ScrollPhase::default(), Modifiers::default());
            let (mut was, mut asked, mut went) = (lines(&mut s, talk), 0.0, 0.0);
            for n in 0..240 {
                let dy = if n % every == 0 && n < 200 { by } else { 0.0 };
                if dy > 0.0 {
                    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy: -dy, precise, phase, momentum: phase, mods });
                }
                s.frame();
                std::thread::sleep(Duration::from_millis(3));
                if s.window.ui.node(talk).scroll.y <= 0.0 {
                    break;
                }
                let now = lines(&mut s, talk);
                let ways: Vec<_> = now.iter().filter_map(|(it, y)| Some(y - was.get(it)?)).collect();
                let (least, most) = ways.iter().fold((f32::MAX, f32::MIN), |(a, b), it| (a.min(*it), b.max(*it)));
                (asked, went, was) = (asked + dy, went + most, now);
                let holds = if precise {
                    (least - dy).abs() < 1.0 && (most - dy).abs() < 1.0
                } else {
                    least > -0.5 && most - least < 1.0
                };
                if !holds {
                    faults.push(format!(
                        "{name}, scale {scale}, picture {n}: {least:.1} to {most:.1} of {dy}, {} lines",
                        ways.len()
                    ));
                }
            }
            if (went - asked).abs() > 1.0 && s.window.ui.node(talk).scroll.y > 0.0 {
                faults.push(format!("{name}, scale {scale}: the hand asked for {asked}, and it went {went}"));
            }
        }
    }
    assert!(faults.is_empty(), "{} times: {:#?}", faults.len(), &faults[..faults.len().min(20)]);
}
