//! The answers to a question: each can be read and is seen to be a button, and words of one's own put every light out. So it
//! is at the box of a session, in Nova's talk, in the small window over every program and in the Inbox.

use nova_desk::Ground;
use stencil_ui::color::Rgb8;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::tests::messenger;
use crate::tests::Screen;

const FOUR: &str = "Should I send the note and the 6 invitations? Send the note and all 6 invitations, Send all but the last one, Only send the note, Hold off";
const OWN: &str = "send a couple only";

/// Where a question stands: its rows, and the field for words of one's own.
struct Place {
    name: &'static str,
    s: Screen,
    rows: &'static str,
    field: &'static str,
}

const AT_BOX: [&str; 2] = [".question .pill", ".box .field"];

fn asks() -> Screen {
    let mut s = messenger();
    s.say(&format!("free {FOUR}"));
    rests(&mut s, AT_BOX[0]);
    s
}

fn rests(s: &mut Screen, rows: &str) {
    s.until("a question", |s| s.all(rows).len() == 4);
    s.over_nothing();
    s.run(600.0);
}

fn session() -> Screen {
    let mut s = Screen::new();
    s.say(&format!("free {FOUR}"));
    rests(&mut s, AT_BOX[0]);
    s
}

fn small() -> Screen {
    let mut s = crate::over::tests::small(&Screen::new());
    // The program below is white, which is the hardest for what lies on glass.
    _ = s.window.ui.add_sheet("below", "html, body:has(> .over) { background: #fff; }");
    s.say(&format!("free {FOUR}"));
    s.until("a question", |s| s.all(AT_BOX[0]).len() == 4);
    crate::over::tests::grown(&mut s);
    rests(&mut s, AT_BOX[0]);
    s
}

fn inbox() -> Screen {
    let mut s = session();
    crate::control::tests::inbox(&mut s);
    rests(&mut s, ".need-answer");
    s
}

fn places() -> [Place; 4] {
    let [rows, field] = AT_BOX;
    [
        Place { name: "session", s: session(), rows, field },
        Place { name: "nova", s: asks(), rows, field },
        Place { name: "small", s: small(), rows, field },
        Place { name: "inbox", s: inbox(), rows: ".need-answer", field: "#own-words" },
    ]
}

impl Place {
    fn types(&mut self, words: &str) {
        self.s.press(self.field);
        self.s.run(100.0);
        self.s.types(words);
        self.s.over_nothing();
        self.s.run(400.0);
    }

    fn clears(&mut self, words: &str) {
        for _ in words.chars() {
            self.s.backspace();
        }
        self.s.run(400.0);
    }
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

/// The ground of it, near its end, and what lies right over it.
fn grounds(s: &mut Screen, it: NodeId) -> (Rgb8, Rgb8) {
    let [x, y, w, h] = s.rect(it);
    (at(s, x + w - 5.0, y + h / 2.0), at(s, x + w / 2.0, y - 2.0))
}

/// The words of it as they are drawn: a part of them is what lies under the row while it has stepped back.
fn ink(s: &Screen, it: NodeId, seen: f32, under: Rgb8) -> Rgb8 {
    let full = s.window.ui.node(it).style().computed.color(Property::Color).to_rgba8().rgb();
    Rgb8([0, 1, 2].map(|n| (f32::from(full.0[n]) * seen + f32::from(under.0[n]) * (1.0 - seen)).round() as u8))
}

/// How well the edge of it stands out from what lies around it: the best of the points in and beside its upper line.
fn edge(s: &mut Screen, it: NodeId, page: Rgb8) -> f64 {
    let ([x, y, w, _], scale) = (s.rect(it), s.window.ui.scale);
    let (across, from) = (((x + w / 2.0) * scale) as u32, (y * scale).round() as i32);
    let image = s.image();
    (from - 1..=from + 2).map(|y| image.pixel(across, y as u32).rgb().contrast(page)).fold(0.0, f64::max)
}

/// What is wrong in this look, all of it at once: one run of the whole table says what to change.
#[test]
fn every_answer_is_seen_and_can_be_read_in_every_look_and_place() {
    let mut wrong = vec![];
    for mut it in places() {
        for ground in Ground::ALL {
            wears(&mut it.s, ground);
            for own in [false, true] {
                if own {
                    it.types(OWN);
                }
                let s = &mut it.s;
                let rows = s.all(it.rows);
                assert_eq!(rows.len(), 4);
                for (nth, row) in rows.iter().enumerate() {
                    let on = format!("{}, {}, {nth}, own words: {own}", it.name, ground.name());
                    assert!((s.rect(*row)[3] - 36.0).abs() < 0.6, "{on}: {:?}", s.rect(*row));
                    let (paper, page) = grounds(s, *row);
                    let stands = edge(s, *row, page);
                    if stands < 3.0 {
                        wrong.push(format!("{on}: its edge has {stands:.2} on {page:?}"));
                    }
                    assert!(paper.contrast(page) >= 1.1, "{on}: the row on the page has {:.2}", paper.contrast(page));
                    let seen = if own { 0.86 } else { 1.0 };
                    let words = ink(s, *row, seen, page).contrast(paper);
                    let kbd = s.part(*row, "kbd");
                    let [x, y, w, _] = s.rect(kbd);
                    let key = at(s, x + w / 2.0, y + 2.0);
                    let number = ink(s, kbd, seen, page).contrast(key);
                    assert!(words >= 4.5 && number >= 4.5, "{on}: words {words:.2}, number {number:.2}");
                }
                let [first, second] = [0, 1].map(|n| grounds(s, rows[n]).0);
                let is = first.0[0].cmp(&second.0[0]);
                assert_eq!(
                    is.is_gt(),
                    !own,
                    "{}: the likely one is lighter only at rest: {first:?} {second:?}",
                    it.name
                );
            }
            it.clears(OWN);
        }
        let rows: Vec<_> = it.s.all(it.rows).into_iter().map(|row| it.s.rect(row)).collect();
        let apart = rows.windows(2).all(|two| (two[1][1] - two[0][1] - two[0][3] - 4.0).abs() < 0.6);
        assert!(apart, "{}: {rows:?}", it.name);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What an answer means is quieter than the answer, and can be read as well.
#[test]
fn what_an_answer_means_can_be_read_in_every_look() {
    let days = "free Which day suits? Sunday: The shop closes at five, Monday: Nobody else is there then";
    let mut at_box = Screen::new();
    at_box.say(days);
    at_box.until("a question", |s| s.all(".question .pill .why").len() == 2);
    let mut read = Screen::new();
    read.say(days);
    read.until("a question", |s| s.all(".question .pill .why").len() == 2);
    crate::control::tests::inbox(&mut read);
    read.until("the same there", |s| s.all(".need-answer .need-note").len() == 2);
    for (mut s, rows, field, means) in
        [(at_box, ".question .pill", ".box .field", ".why"), (read, ".need-answer", "#own-words", ".need-note")]
    {
        s.over_nothing();
        for own in [false, true] {
            if own {
                s.press(field);
                s.types(OWN);
                s.over_nothing();
            }
            for ground in Ground::ALL {
                wears(&mut s, ground);
                for row in s.all(rows) {
                    let (paper, page) = grounds(&mut s, row);
                    let is = ink(&s, s.part(row, means), if own { 0.86 } else { 1.0 }, page).contrast(paper);
                    assert!(is >= 4.5, "{rows}, {}, own words: {own}: {is:.2}", ground.name());
                }
            }
        }
    }
}

/// The ground that each of these answers has, as its sheet says it.
fn worn(s: &Screen, rows: &str) -> Vec<[u8; 4]> {
    let of = |it| s.window.ui.node(it).style().computed.color(Property::BackgroundColor).to_rgba8().0;
    s.all(rows).into_iter().map(of).collect()
}

/// The pointer still lies where one read, and the keys can walk to an answer. Neither looks as if Enter gave that one, but one
/// sees where the keyboard is. Without the words it is as before.
#[test]
fn while_one_types_own_words_neither_the_pointer_nor_the_keys_light_an_answer() {
    for mut it in places() {
        let on = it.name;
        let rests = worn(&it.s, it.rows);
        assert!(rests.windows(2).all(|two| two[0] == two[1]), "{on}: {rests:?}");
        let third = it.s.all(it.rows)[2];
        it.s.over(third);
        it.s.run(400.0);
        assert_ne!(worn(&it.s, it.rows)[2], rests[2], "{on}: it answers the pointer");
        it.types(OWN);
        it.s.over(third);
        it.s.run(400.0);
        assert_eq!(worn(&it.s, it.rows), rests, "{on}: the pointer lights one beside the words");
        it.s.over_nothing();
        it.s.window.ui.focus(third);
        it.s.run(400.0);
        assert_eq!(worn(&it.s, it.rows), rests, "{on}: the keys light one beside the words");
        let ring = it.s.window.ui.node(third).style().computed.px(Property::OutlineWidth, 0.0);
        assert!(ring >= 2.0, "{on}: nobody sees where the keyboard is");
        it.s.press(it.field);
        it.clears(OWN);
        it.s.over(third);
        it.s.run(400.0);
        assert!(it.s.all(".writes-own").is_empty(), "{on}");
        assert_ne!(worn(&it.s, it.rows)[2], rests[2], "{on}: the light is back");
        it.s.over_nothing();
        it.s.run(400.0);
        assert!(it.s.all(&format!("{}.likely", it.rows)).len() == 1, "{on}");
        let [first, second] = [0, 1].map(|n| {
            let row = it.s.all(it.rows)[n];
            grounds(&mut it.s, row).0.0[0]
        });
        assert!(first > second, "{on}: the likely one is lighter again, {first} {second}");
    }
}

/// Of several one ticks. A tick stays when one writes own words, but nothing looks as if it were given with them, and an empty
/// box is seen.
#[test]
fn what_is_ticked_keeps_its_tick_beside_own_words_and_loses_its_light() {
    let mut s = Screen::new();
    s.say("say Hello.");
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let nova_model::Body::Ask(mut ask) = super::tests::asks_for_a_sign_in() else { unreachable!() };
    let options = ["The note", "The six invitations", "The list for the door"]
        .map(|label| nova_model::Choice { label: label.into(), note: String::new() });
    ask.kind = nova_model::AskKind::Choice { options: options.into(), many: true, free: true };
    (ask.text, ask.why, ask.wants) = ("What should go out?".into(), String::new(), nova_model::Wants::Word);
    super::tests::hears(&mut s, [nova_model::Body::Ask(ask)]);
    s.until("a question", |s| s.all(AT_BOX[0]).len() == 3);
    s.over_nothing();
    s.run(600.0);
    let rests = worn(&s, ".answers .pill");
    for ground in Ground::ALL {
        wears(&mut s, ground);
        let row = s.all(".answers .pill")[2];
        let ([x, y, _, _], scale, (paper, _)) = (s.rect(row), s.window.ui.scale, grounds(&mut s, row));
        let image = s.image();
        // Its upper line, 9 under the edge of the row, and 10 behind it.
        let across = ((x + 19.0) * scale) as u32;
        let from = ((y + 9.0) * scale).round() as i32;
        let is = (from - 1..=from + 2).map(|y| image.pixel(across, y as u32).rgb().contrast(paper)).fold(0.0, f64::max);
        assert!(is >= 3.0, "{}: the box to tick has {is:.2}", ground.name());
    }
    let second = s.all(".answers .pill")[1];
    s.press_with(second, PointerButton::Primary);
    s.over_nothing();
    s.run(400.0);
    assert_ne!(worn(&s, ".answers .pill")[1], rests[1], "what is ticked is lit");
    s.press(AT_BOX[1]);
    s.types(OWN);
    s.over_nothing();
    s.run(400.0);
    assert_eq!(worn(&s, ".answers .pill"), rests, "own words are the answer now");
    assert_eq!(s.all(".answers .pill[aria-checked=\"true\"]").len(), 1, "and the tick is still there");
}

/// The bubble ended before the rows under it, by a few points.
#[test]
fn what_nova_asks_and_its_answers_have_the_same_edges() {
    for mut s in [asks(), small()] {
        let ([x, _, w, _], [ax, _, aw, _]) = (s.rect(s.one(".question .asked")), s.rect(s.all(AT_BOX[0])[0]));
        assert!((x - ax).abs() < 0.6 && (w - aw).abs() < 0.6, "{x} {w}, and the rows {ax} {aw}");
        let [px, _, pw, _] = s.rect(s.one(".question-place"));
        assert!(ax >= px && ax + aw <= px + pw, "{ax} {aw} in {px} {pw}");
    }
}

/// The Inbox hears words, a number and the name of an answer as the box does.
#[test]
fn words_of_ones_own_in_the_inbox_put_every_light_out_and_a_number_there_is_its_answer() {
    let mut it = Place { name: "inbox", s: inbox(), rows: ".need-answer", field: "#own-words" };
    it.types("2");
    assert_eq!(it.s.each(".need-answer.lit-one .need-answer-words > span"), ["Send all but the last one"]);
    assert!(it.s.all(".need-is").is_empty(), "that is one of them");
    it.clears("2");
    assert!(it.s.all(".writes-own, .need-answer.lit-one, .need-is").is_empty(), "all is as before");
    it.types(OWN);
    assert!(it.s.all(".need-answer.lit-one").is_empty());
    assert_eq!((it.s.all(".writes-own").len(), it.s.says(".need-is")), (1, "Your answer".into()));
    it.clears(OWN);
    assert!(it.s.all(".writes-own, .need-is").is_empty(), "and nothing of it is left");
    it.types("2");
    it.s.key(Key::Enter, Modifiers::default());
    it.s.until("the second one", |s| s.log().contains("Picked([1])"));
}

/// Words that one began for one question are never those for another, and they are still there when one comes back.
#[test]
fn own_words_in_the_inbox_stay_with_their_question() {
    let mut s = session();
    s.press("#new-tab");
    s.say("free Which colour? Red, Green");
    s.until("the second one asks", |s| s.all(".pane.on .question .pill").len() == 2);
    crate::control::tests::inbox(&mut s);
    let to = |s: &mut Screen, n: usize, answers: usize| {
        let line = s.all("[id^=\"mail-need-\"]")[n];
        s.press_with(line, PointerButton::Primary);
        s.until("it is read", |s| s.all(".need-answer").len() == answers);
        s.over_nothing();
        s.run(600.0);
    };
    let first = s.all(".need-answer").len();
    let (one, other) = if first == 4 { ((0, 4), (1, 2)) } else { ((0, 2), (1, 4)) };
    s.press("#own-words");
    s.types(OWN);
    to(&mut s, other.0, other.1);
    assert_eq!((s.typed("#own-words"), s.all(".writes-own").len()), ("", 0), "that is another question");
    to(&mut s, one.0, one.1);
    assert_eq!((s.typed("#own-words"), s.all(".writes-own").len()), (OWN, 1), "it is where one left it");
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
    for mut it in places() {
        for ground in Ground::ALL {
            wears(&mut it.s, ground);
            // The small window has a width of its own.
            for wide in if it.name == "small" { &[0.0][..] } else { &[900.0, 1440.0] } {
                if *wide > 0.0 {
                    it.s.window.ui.set_viewport(*wide, 700.0, 2.0);
                    it.s.run(300.0);
                }
                let name = format!("asks-{}-{}-{wide}", it.name, ground.key());
                it.s.over_nothing();
                it.s.still(&format!("{name}-rests"));
                it.types(OWN);
                it.s.still(&format!("{name}-types"));
                it.clears(OWN);
            }
        }
    }
}
