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

#[test]
fn every_answer_is_seen_and_can_be_read_in_every_look_and_place() {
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
    it.types("2");
    it.s.key(Key::Enter, Modifiers::default());
    it.s.until("the second one", |s| s.log().contains("Picked([1])"));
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
        match it.name {
            "small" => {}
            "inbox" => it.s.window.ui.set_viewport(1240.0, 620.0, 2.0),
            _ => it.s.window.ui.set_viewport(1000.0, 560.0, 2.0),
        }
        for ground in [Ground::Black, Ground::Night] {
            wears(&mut it.s, ground);
            it.s.still(&format!("asks-{}-{}-rests", it.name, ground.key()));
            it.types(OWN);
            it.s.still(&format!("asks-{}-{}-types", it.name, ground.key()));
            it.clears(OWN);
        }
    }
}
