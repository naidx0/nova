//! Without a graphics card small programs draw what the large ones draw with a card. Nobody sees which of them it was.

use std::time::Duration;

use nova_desk::{Ground, View};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::looks_tests::wears;
use crate::tests::Screen;

/// All that an answer can hold.
const SAYS: &str = "used 300 34 108\nplan Read the hours, Ask when it shuts, Mend the page\nread orders.csv\nsay # The shop\\n\\nIt is **open** until `six`, as [the page](https://example.com) says.\\n\\n> Ask first.\\n\\n| Day | Orders |\\n|---|---|\\n| Monday | 214 |\\n| Tuesday | 198 |\\n\\n- [x] A copy\\n- [ ] Your yes\\n\\n```sh\\nnpm test\\n```\\n\\n```mermaid\\nflowchart LR\\n  A[Shop] -->|pays| B{Paid once?}\\n  B -->|yes| C[Oven]\\n  B -->|no| D[Money back]\\n```\\n\\nThat is all.";

/// In each dot of each picture two of 255 are between them at most, in the looks where one would see it first.
#[test]
fn what_small_programs_draw_looks_as_what_a_card_draws() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1240.0, 900.0, 1.25);
    s.say("say There");
    s.until("an answer", |s| s.says(".answer").contains("There"));
    s.press("#new-tab");
    s.say(SAYS);
    s.until("all of it", |s| s.says(".answer").contains("That is all") && s.window.nova.desk.running().is_empty());
    s.until("its diagram", |s| s.all(".mmd-wait").is_empty());
    let thing = s.window.nova.here().unwrap();
    s.press("#new-tab");
    s.say("say Begun\nsleep 600000");
    s.until("one at work", |s| s.says(".pane.on .answer").contains("Begun"));
    let works = s.window.nova.here().unwrap();
    let nothing: &dyn Fn(&mut Screen) = &|_| ();
    let scenes: [(&str, &dyn Fn(&mut Screen)); 7] = [
        ("a talk", nothing),
        ("one at work", &|s| s.window.nova.act(|d| d.go(View::Thing(works)))),
        ("the menu of a session", &|s| s.press_with(s.all(".session.on")[0], PointerButton::Secondary)),
        ("its card", &|s| {
            s.over_nothing();
            s.run(200.0);
            s.over(s.all(".session.on")[0]);
        }),
        ("the settings", &|s| s.general()),
        ("what is sought", &|s| {
            s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
            s.types("sh");
        }),
        ("the numbers of a plan", &|s| s.press("#usage")),
    ];
    let mut wrong = vec![];
    for ground in [Ground::Black, Ground::Night, Ground::Dusk] {
        wears(&mut s, ground);
        for (name, opens) in scenes {
            s.window.nova.act(|d| d.go(View::Thing(thing)));
            s.run(400.0);
            opens(&mut s);
            s.run(1200.0);
            // A diagram is drawn beside the pictures, and is in the next one.
            let mut small = s.image();
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(60));
                let was = std::mem::replace(&mut small, s.image());
                if was.pixels == small.pixels {
                    break;
                }
            }
            let large = s.image_of_a_card();
            assert_eq!(small.pixels.len(), large.pixels.len());
            let by = |n: usize| {
                let (small, large) = (small.pixels[n].0, large.pixels[n].0);
                small.iter().zip(large).map(|(a, b)| a.abs_diff(b)).max().unwrap()
            };
            let most = (0..small.pixels.len()).max_by_key(|&n| by(n)).unwrap();
            if by(most) > 2 {
                let (x, y) = (most % small.width as usize, most / small.width as usize);
                wrong.push(format!("{name} in {}: {} at {x} {y}", ground.name(), by(most)));
            }
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
