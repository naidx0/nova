//! The answers to a question: each can be read and is seen to be a button, and words of one's own put every light out.

use nova_desk::Ground;
use stencil_ui::color::Rgb8;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::tests::messenger;
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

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

/// Twelve, of which two begin alike.
const TWELVE: &str = "Which town first? Aachen, Berlin, Bremen, Cologne, Dresden, Essen, Freiburg, Goslar, Hamburg, Jena, Kassel, Leipzig";

fn asks_twelve() -> Screen {
    let mut s = messenger();
    s.say(&format!("free {TWELVE}"));
    s.until("a question", |s| s.all(".question .pill").len() == 12);
    s.over_nothing();
    s.run(600.0);
    s
}

/// "The double digits, it just gets difficult to actually write and use." So the tenth has no number, in sight or typed.
#[test]
fn of_more_than_nine_answers_the_others_are_typed_by_their_first_letters() {
    let mut s = asks_twelve();
    assert_eq!(s.each(".question .pill kbd"), ["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    let lit = |s: &mut Screen, words: &str| {
        s.types(words);
        s.run(200.0);
        let lit = s.each(".question .pill.lit-one span:first-child");
        for _ in words.chars() {
            s.backspace();
        }
        s.run(100.0);
        lit
    };
    assert!(lit(&mut s, "12").is_empty(), "two digits are words");
    assert_eq!(lit(&mut s, "9"), ["Hamburg"]);
    assert_eq!(lit(&mut s, "k"), ["Kassel"]);
    assert!(lit(&mut s, "b").is_empty(), "two begin so");
    assert_eq!(lit(&mut s, "br"), ["Bremen"]);
    assert!(lit(&mut s, "brx").is_empty(), "none begins so any more");
    assert!(lit(&mut s, "leipzig is too far").is_empty(), "these are words of one's own");
    s.types("lei");
    s.run(300.0);
    let (lit, all) = (s.rect(s.one(".question .pill.lit-one")), s.rect(s.one(".question .answers")));
    assert!(lit[1] >= all[1] - 1.0 && lit[1] + lit[3] <= all[1] + all[3] + 1.0, "it is in sight: {lit:?} in {all:?}");
    s.backspace();
    s.backspace();
    s.backspace();
    s.types("go");
    s.run(300.0);
    let lit = s.rect(s.one(".question .pill.lit-one"));
    let room = (lit[1] - all[1]).min(all[1] + all[3] - lit[1] - lit[3]);
    assert!(room >= lit[3] * 0.5, "not in the soft end of the list: {lit:?} in {all:?}");
    s.backspace();
    s.backspace();
    s.types("lei");
    s.key(Key::Enter, PLAIN);
    s.until("it is given", |s| s.all(".question .pill").is_empty());
    s.until("it is said", |s| s.text().contains("Leipzig"));
}

/// Tab comes to the first answer, as before, and from there the arrows go on.
#[test]
fn the_arrows_go_through_the_answers_over_a_box() {
    let mut s = asks_twelve();
    s.key(Key::Tab, PLAIN);
    let here = |s: &Screen| s.window.ui.text_content(s.window.ui.focused().unwrap());
    assert!(here(&s).starts_with("Aachen"), "{}", here(&s));
    for _ in 0..9 {
        s.key(Key::Down, PLAIN);
    }
    assert_eq!(here(&s), "Jena");
    s.key(Key::Up, PLAIN);
    assert!(here(&s).starts_with("Hamburg"), "{}", here(&s));
    s.key(Key::End, PLAIN);
    assert_eq!(here(&s), "Leipzig");
    s.key(Key::Enter, PLAIN);
    s.until("it is given", |s| s.all(".question .pill").is_empty());
}

/// Four answers are as they were: what one types has to be the whole name.
#[test]
fn of_a_few_answers_first_letters_are_words() {
    let mut s = asks();
    s.types("hol");
    s.run(200.0);
    assert!(s.all(".question .pill.lit-one").is_empty());
}

/// A letter is what one feels most. It looks for no answer where all have a number, and where some have none not in the whole talk.
#[test]
fn a_letter_goes_through_nothing_for_the_answers() {
    for mut s in [messenger(), asks(), asks_twelve()] {
        let looks = |s: &mut Screen| {
            s.types("g");
            s.run(300.0);
            crate::press::LOOKED.set(0);
            s.types("o");
            s.run(300.0);
            let looked = crate::press::LOOKED.get();
            s.backspace();
            s.backspace();
            looked
        };
        // A row that comes from the engine in the same moment draws the lists anew, and that looks. A letter would do it each time.
        let all: Vec<_> = (0..5).map(|_| looks(&mut s)).collect();
        assert!(all.contains(&0), "{all:?} with {} answers", s.each(".question .pill").len());
    }
}

/// `NOVA_PICTURES=<folder>`: twelve answers, as they come and with the first letters of one typed.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_twelve_answers() {
    let mut s = asks_twelve();
    for (look, wide) in [("night", 1440.0), ("dusk", 480.0)] {
        s.window.nova.act(|d| d.set("frame", look));
        s.shots(&format!("twelve-answers-{look}"), &[(wide, 900.0)], 600.0);
        s.types("ka");
        s.shots(&format!("twelve-answers-{look}-typed"), &[(wide, 900.0)], 600.0);
        s.backspace();
        s.backspace();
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
