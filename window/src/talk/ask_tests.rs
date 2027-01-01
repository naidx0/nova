//! The answers to a question: each can be read and is seen to be a button, and words of one's own put every light out.

use nova_desk::Ground;
use stencil_ui::color::Rgb8;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::tests::messenger;
use crate::tests::Screen;

const FOUR: &str = "Should I send the note and the 6 invitations? Send the note and all 6 invitations, Send all but the last one, Only send the note, Hold off";
const OWN: &str = "send a couple only";

fn asks() -> Screen {
    let mut s = messenger();
    s.say(&format!("free {FOUR}"));
    s.until("a question", |s| s.all(".question .pill").len() == 4);
    s.over_nothing();
    s.run(600.0);
    s
}

fn wears(s: &mut Screen, ground: Ground) {
    s.window.nova.act(|d| d.set("frame", ground.key()));
    s.run(400.0);
}

/// What is drawn at this place.
fn at(s: &mut Screen, x: f32, y: f32) -> Rgb8 {
    let scale = s.window.ui.scale;
    s.image().pixel((x * scale) as u32, (y * scale) as u32).rgb()
}

/// The ground of it, near its end, and the one beside it.
fn grounds(s: &mut Screen, it: NodeId) -> (Rgb8, Rgb8) {
    let [x, y, w, h] = s.rect(it);
    (at(s, x + w - 5.0, y + h / 2.0), at(s, x + w + 8.0, y + h / 2.0))
}

/// The words of it as they are drawn: a part of them is what lies under the row while it has stepped back.
fn ink(s: &Screen, it: NodeId, seen: f32, under: Rgb8) -> Rgb8 {
    let full = s.window.ui.node(it).style().computed.color(Property::Color).to_rgba8().rgb();
    Rgb8([0, 1, 2].map(|n| (f32::from(full.0[n]) * seen + f32::from(under.0[n]) * (1.0 - seen)).round() as u8))
}

#[test]
fn every_answer_is_seen_and_can_be_read_in_every_look() {
    let mut s = asks();
    for ground in Ground::ALL {
        wears(&mut s, ground);
        for own in [false, true] {
            if own {
                s.types(OWN);
                s.run(400.0);
            }
            let rows = s.all(".question .pill");
            for (nth, row) in rows.iter().enumerate() {
                let on = format!("{}, {nth}, own words: {own}", ground.name());
                assert!((s.rect(*row)[3] - 36.0).abs() < 0.6, "{on}: {:?}", s.rect(*row));
                let (paper, page) = grounds(&mut s, *row);
                assert!(paper.contrast(page) >= 1.1, "{on}: the row on the page has {:.2}", paper.contrast(page));
                let seen = if own { 0.72 } else { 1.0 };
                let words = ink(&s, *row, seen, page).contrast(paper);
                let kbd = s.all(".question .pill kbd")[nth];
                let [x, y, w, _] = s.rect(kbd);
                let key = at(&mut s, x + w / 2.0, y + 2.0);
                let number = ink(&s, kbd, seen, page).contrast(key);
                assert!(words >= 4.5 && number >= 4.5, "{on}: words {words:.2}, number {number:.2}");
            }
            let [first, second] = [0, 1].map(|n| grounds(&mut s, rows[n]).0);
            let is = first.0[0].cmp(&second.0[0]);
            assert_eq!(is.is_gt(), !own, "the likely one is lighter only at rest: {first:?} {second:?}");
        }
        for _ in OWN.chars() {
            s.backspace();
        }
        s.run(400.0);
    }
    let rows: Vec<_> = s.all(".question .pill").into_iter().map(|it| s.rect(it)).collect();
    assert!(rows.windows(2).all(|two| (two[1][1] - two[0][1] - two[0][3] - 4.0).abs() < 0.6), "{rows:?}");
}

/// Enter gives what is typed, so nothing else may look as if it were given.
#[test]
fn words_of_ones_own_put_every_light_out_and_are_what_is_sent() {
    let mut s = asks();
    assert!(s.all(".is-answer").is_empty());
    s.types("2");
    assert_eq!(s.each(".question .lit-one > span:first-child"), ["Send all but the last one"]);
    assert!(s.all(".is-answer").is_empty(), "that is one of them");
    s.backspace();
    assert!(s.all(".writes-own, .question .lit-one, .is-answer").is_empty(), "all is as before");
    s.types(OWN);
    assert!(s.all(".question .lit-one").is_empty());
    assert_eq!((s.all(".writes-own").len(), s.says(".is-answer")), (1, "Your answer".into()));
    s.key(Key::Enter, Modifiers::default());
    s.until("it is answered", |s| s.all(".question").is_empty() && s.says(".answered").contains(OWN));
    assert!(s.all(".is-answer").is_empty());
}

/// What an agent writes for the app of its maker is a quiet line here, and what it offers only comes into the box.
#[test]
fn a_signal_for_another_app_is_a_quiet_line_and_an_offer_waits_in_the_box() {
    let mut s = messenger();
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let all = [
        "It is all there.",
        r#"::browser-complete{title="Checked the shop in Finder"}"#,
        r#"::git-push{cwd="/work" branch="main"}"#,
        r#"::code-comment{title="Never ends" body="It tries again for ever." file="src/net/dial.ts" start="42"}"#,
        r#":codex-followup[Print it]{prompt="Print the letter."}"#,
        r#"::archive{reason="over"}"#,
    ];
    super::tests::hears(&mut s, [nova_model::Body::Words { text: all.join("\n\n"), done: true }]);
    assert_eq!(s.each(".answer .did-line"), ["It says: Checked the shop in Finder", "It says: Pushed main"]);
    assert!(!s.text().contains("::") && !s.text().contains("prompt="), "{}", s.text());
    s.shot("signals");
    let quiet = s.all(".answer .did-line")[0];
    s.press_with(quiet, PointerButton::Primary);
    s.run(200.0);
    assert_eq!(s.typed(".box .field"), "", "nothing opens there");
    let said = s.all(".row-mine").len();
    s.window.nova.focus_box();
    s.run(100.0);
    s.types("First this.");
    s.press(".answer .offered");
    s.run(200.0);
    assert_eq!(s.typed(".box .field"), "First this.\nPrint the letter.");
    assert_eq!(s.all(".row-mine").len(), said, "the person sends it");
}

/// `NOVA_PICTURES=<folder>`, and `NOVA_LOOK` for another look over ours.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_question() {
    let mut s = asks();
    s.window.ui.set_viewport(1000.0, 560.0, 2.0);
    for ground in [Ground::Black, Ground::Night] {
        wears(&mut s, ground);
        s.still(&format!("asks-{}-rests", ground.key()));
        s.types(OWN);
        s.run(400.0);
        s.still(&format!("asks-{}-types", ground.key()));
        for _ in OWN.chars() {
            s.backspace();
        }
        s.run(300.0);
    }
}

/// One under the other they have their number before the words. Side by side it stood behind them.
#[test]
fn the_number_of_an_answer_stands_before_its_words_also_side_by_side() {
    let mut s = Screen::new();
    s.say("free Which one? Red, Blue");
    s.until("a question", |s| s.all(".question .answers.line .pill kbd").len() == 2);
    s.run(600.0);
    for pill in s.all(".question .pill") {
        let [key, words] = ["kbd", ".fades"].map(|it| s.rect(s.window.ui.query_all_in(pill, it).unwrap()[0]));
        assert!(key[0] + key[2] <= words[0], "{key:?} {words:?}");
    }
}
