use nova_desk::Is;
use nova_model::Body;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton, Tag};

use super::tests::{answer, says};
use crate::talk::rows::say;
use crate::talk::tests::{hears, thing};
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const WITH: Modifiers = Modifiers { primary: true, ..PLAIN };
const BACK: Modifiers = Modifiers { shift: true, ..PLAIN };

pub const EASTER: &str = "```ask\ntitle Before I begin\nWhich boxes? | any of *Small (€18), *Family (€32), Office (€58) | Nine of ten orders were for these two\nOrder until | a day, *2027-03-20 | The post needs four days before Easter\nHow many at most? | 20 to 130, *120 | You packed 104 last year\nHow do they get them? | Pick up, By post, *Both | Last year four of ten were picked up\nA picture for the top | a file | Without one I take last year's\n```\n";
/// What Send gives when nothing was touched.
const AGREES: &str = "Before I begin\nWhich boxes? | Small, Family | as you guessed\nOrder until | 2027-03-20 | as you guessed\nHow many at most? | 120 | as you guessed\nHow do they get them? | Both | as you guessed\nA picture for the top | | left open";

const SEND: &str = "[data-does=send-card]";
const NOT_NOW: &str = "[data-does=not-now]";
const SKIP: &str = "[data-does=skip]";
const NEXT: &str = "[data-does=next]";

/// The question that is open.
fn open(s: &Screen) -> String {
    s.each(".ask-body.is-open .ask-asks").join(" and ")
}

/// The others, each with what is filled in now.
fn lines(s: &Screen) -> Vec<String> {
    let all = s.all(".ask-line").into_iter();
    all.map(|it| ["b", ".ask-is"].map(|what| s.window.ui.text_content(s.part(it, what))).join(": ")).collect()
}

fn on(s: &Screen) -> Vec<String> {
    s.each(".ask-body.is-open .ask-one.on b")
}

/// All that the person said, as its agent reads it.
fn told(s: &Screen) -> Vec<String> {
    let (desk, thing) = (&s.window.nova.desk, thing(s));
    let all = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    all.filter_map(|it| if let Is::Said(it) = it.is { Some(it.text.to_owned()) } else { None }).collect()
}

/// This press says something: what.
fn said(s: &mut Screen, press: &str) -> String {
    let had = told(s);
    s.press(press);
    s.until("it was said", |s| told(s).last() != had.last());
    let says = told(s).pop().unwrap();
    s.run(400.0);
    says
}

/// What one reads in the bubble of that.
fn bubble(s: &Screen) -> String {
    s.each(".row-mine .bubble").pop().unwrap()
}

fn says_it(text: &str) -> Body {
    Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn wrote(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn hit(s: &mut Screen, what: &str, n: usize) {
    let node = s.all(what)[n];
    s.press_with(node, PointerButton::Primary);
    s.run(200.0);
}

fn asks() -> Screen {
    asked(EASTER)
}

/// An agent says this, so what is sent goes to it.
fn asked(text: &str) -> Screen {
    let mut s = Screen::new();
    s.say(&format!("say {}", text.replace('\n', "\\n")));
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    s
}

/// All of them stand there with what the agent guessed, and one has its control.
#[test]
fn one_question_is_open_and_the_others_say_what_is_filled_in() {
    let s = asks();
    assert_eq!(s.says(".ask-title"), "Before I begin");
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into(), "Family".into()]));
    assert_eq!(
        lines(&s),
        [
            "Order until: Sat 20 March",
            "How many at most?: 120",
            "How do they get them?: Both",
            "A picture for the top: Nothing yet"
        ]
    );
    assert!(s.text().contains("Nine of ten orders were for these two"), "one sees why it asks");
    assert!(s.all(".row-answer pre").is_empty(), "and none of it as it was written");
}

/// Who agrees presses once, and its agent hears what was meant and how it came to that.
#[test]
fn who_agrees_presses_once() {
    let mut s = asks();
    assert_eq!(said(&mut s, SEND), AGREES);
    // What stands there now is what was said, and nothing of it is pressed.
    assert!(s.all(".ask-card :is(button, input, textarea)").is_empty(), "{:?}", s.each(".ask-card button"));
    assert_eq!(lines(&s)[..2], ["Which boxes?: Small and Family", "Order until: Sat 20 March"]);
    assert_eq!(lines(&s)[4], "A picture for the top: Left open");
    assert_eq!(bubble(&s), "As you guessed");
}

/// The bubble says only what is not as it was guessed.
#[test]
fn what_was_changed_stands_in_the_bubble_and_the_rest_in_the_card() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 0);
    assert_eq!(open(&s), "Order until");
    hit(&mut s, ".ask-body.is-open .ask-day", 3);
    assert_eq!(said(&mut s, SEND), AGREES.replace("2027-03-20 | as you guessed", "2027-03-18 | changed"));
    assert_eq!(bubble(&s), "Order untilThu 18 MarchThe rest as you guessed");
}

/// One press answers a question of which one takes one, and "Next" the others. The card stays as high as it is, nothing beside
/// it moves, and what moves in it is laid out once.
#[test]
fn answered_it_closes_and_the_next_one_opens_and_nothing_else_moves() {
    let mut s = answer(&format!("{EASTER}\nThen I begin with the page.\n"));
    s.run(400.0);
    let stands = |s: &mut Screen| {
        [".ask-card", ".ask-foot", ".ask-head", ".row-answer p:last-child", ".dock"].map(|it| {
            let node = *s.all(it).last().unwrap();
            s.rect(node)
        })
    };
    let was = stands(&mut s);
    let mut goes = |s: &mut Screen, what: &str, to: &str| {
        let node = s.all(what)[0];
        let mut stood: Vec<_> = s.all(".ask-line").into_iter().map(|it| s.window.ui.text_content(it)).collect();
        s.press_with(node, PointerButton::Primary);
        s.pictures.invalidate();
        assert_eq!(open(s), to, "it is open with the press itself");
        let first = s.moment();
        for n in 0..24 {
            assert_eq!(stands(s), was, "{to}, picture {n}");
            let laid = s.moment().laid;
            assert_eq!(laid, 0, "{to}, picture {n}: laid out again on its way, after {}", first.laid);
        }
        stood.retain(|it| !it.starts_with(to));
        let now: Vec<_> = s.all(".ask-line").into_iter().map(|it| s.window.ui.text_content(it)).collect();
        assert!(stood.iter().all(|it| now.contains(it)), "the others say what they said");
        assert_eq!(now.len(), 4);
    };
    goes(&mut s, NEXT, "Order until");
    goes(&mut s, ".ask-body.is-open .ask-day", "How many at most?");
    goes(&mut s, NEXT, "How do they get them?");
    goes(&mut s, ".ask-body.is-open .ask-one", "A picture for the top");
    assert_eq!(s.each(".ask-line.is-done").len(), 4, "all of them were answered");
    assert!(s.all(NEXT).is_empty(), "behind the last one is only Send");
    // Any line opens again, also from the last one back to the first.
    goes(&mut s, ".ask-line", "Which boxes?");
    assert_eq!(on(&s), ["Small", "Family"]);
}

/// What moves comes from where it stood and goes one way to where it stands, the open one and the lines between.
#[test]
fn the_open_one_goes_down_and_the_lines_between_go_up() {
    let mut s = asks();
    let at = |s: &mut Screen| {
        let slot = s.one(".ask-slot");
        let mut all: Vec<_> = s.all(".ask-line").into_iter().collect();
        all.push(slot);
        all.into_iter().map(|it| s.window.ui.rect_now(it).raw().y).collect::<Vec<_>>()
    };
    let was = at(&mut s);
    let line = s.all(".ask-line")[2];
    s.press_with(line, PointerButton::Primary);
    s.pictures.invalidate();
    let mut ways = vec![];
    for _ in 0..30 {
        s.moment();
        ways.push(at(&mut s));
    }
    let end = ways.last().unwrap().clone();
    assert!(end[4] > was[4] + 60.0, "the open one stands three lines further down: {was:?} {end:?}");
    // The second and the third line are over it now.
    for (n, from, to) in [(1, was[0], end[1]), (2, was[1], end[2])] {
        let way: Vec<_> = ways.iter().map(|it| it[n]).collect();
        assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.1), "line {n} goes one way: {way:?}");
        assert!(way[0] > to + 8.0 && way[0] <= from + 0.5, "line {n} sets out where it stood: {from} {way:?} {to}");
    }
    let way: Vec<_> = ways.iter().map(|it| it[4]).collect();
    assert!(way.windows(2).all(|it| it[1] >= it[0] - 0.1), "{way:?}");
    assert!(way[0] < end[4] - 8.0, "{way:?}");
}

/// Tab goes from the empty box to the open question. A number or an arrow chooses, Enter takes it and goes on, Escape skips.
#[test]
fn it_is_answered_by_key_alone() {
    let mut s = asks();
    s.window.nova.focus_box();
    s.run(100.0);
    let key = |s: &mut Screen, key: Key| {
        s.key(key, PLAIN);
        s.run(48.0);
    };
    key(&mut s, Key::Tab);
    let here = s.window.ui.focused().unwrap();
    assert!(s.window.ui.closest(here, ".ask-body.is-open").is_some());
    key(&mut s, Key::Char('2'));
    assert_eq!(on(&s), ["Small"], "a number takes it away where one may take several");
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "Order until");
    key(&mut s, Key::Left);
    key(&mut s, Key::Left);
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "How many at most?");
    key(&mut s, Key::Down);
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "How do they get them?");
    key(&mut s, Key::Char('2'));
    assert_eq!((open(&s), on(&s)), ("How do they get them?".into(), vec!["By post".into()]), "a number only chooses");
    key(&mut s, Key::Left);
    assert_eq!(on(&s), ["Pick up"]);
    key(&mut s, Key::Escape);
    assert_eq!(open(&s), "A picture for the top");
    assert_eq!(
        lines(&s),
        [
            "Which boxes?: Small",
            "Order until: Thu 18 March",
            "How many at most?: 119",
            "How do they get them?: Skipped"
        ]
    );
    key(&mut s, Key::Escape);
    assert_eq!(s.window.ui.focused(), Some(s.one(SEND)), "behind the last one comes Send");
    let had = told(&s).len();
    key(&mut s, Key::Enter);
    s.until("it was said", |s| told(s).len() > had);
    assert_eq!(
        told(&s)[had],
        "Before I begin\nWhich boxes? | Small | changed\nOrder until | 2027-03-18 | changed\nHow many at most? | 119 | changed\nHow do they get them? | | left open\nA picture for the top | | left open"
    );
    s.run(200.0);
    s.types("And the ribbon");
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "And the ribbon", "and one goes on in the box");
}

#[test]
fn ctrl_and_enter_send_from_anywhere_in_it_and_the_box_keeps_its_words() {
    let mut s = asks();
    s.types("half a thought");
    s.run(100.0);
    hit(&mut s, ".ask-line", 1);
    let had = told(&s).len();
    s.key(Key::Enter, WITH);
    s.until("it was said", |s| told(s).len() > had);
    assert_eq!(told(&s)[had], AGREES);
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "half a thought");
}

/// Its agent hears that nothing was answered, one line is left of the card, and that line is the card again.
#[test]
fn not_now_puts_it_away_and_it_can_be_opened_again() {
    let mut s = asks();
    assert_eq!(said(&mut s, NOT_NOW), "Before I begin\nNot now. Go on with what you guessed, where you can.");
    assert_eq!(bubble(&s), "Not now");
    let card = s.one(".ask-card");
    assert!(s.rect(card)[3] <= 52.0 && s.all(SEND).is_empty(), "{:?}", s.rect(card));
    assert!(s.says(".ask-card").contains("Before I begin") && s.says(".ask-card").contains("5 questions"));
    s.press(".ask-away");
    s.run(400.0);
    assert_eq!((open(&s), lines(&s).len()), ("Which boxes?".into(), 4));
    assert_eq!(said(&mut s, SEND), AGREES);
    assert!(s.all(SEND).is_empty());
}

/// Words in the box go as always, and the card stays as it is, with what was chosen so far.
#[test]
fn who_writes_in_the_box_instead_leaves_the_card_as_it_is() {
    let mut s = asks();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    assert_eq!(on(&s), ["Small"]);
    hears(&mut s, [wrote(EASTER), says_it("What did the big one cost last year?"), wrote("It was 54 euros.")]);
    s.run(300.0);
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
    assert_eq!(said(&mut s, SEND), AGREES.replace("Small, Family | as you guessed", "Small | changed"));
}

/// Another window, another computer and one who comes back tomorrow see the same: it is in what was said.
#[test]
fn what_was_answered_is_there_on_every_window() {
    let mut s = answer("Good");
    let back = AGREES.replace("120 | as you guessed", "95 | changed");
    hears(&mut s, [wrote(EASTER), says_it("Wait."), says_it(&back), wrote("I begin.")]);
    s.run(300.0);
    assert!(s.all(SEND).is_empty() && s.all(".ask-card button").is_empty());
    assert_eq!(lines(&s)[2], "How many at most?: 95");
    assert_eq!(s.each(".row-mine .bubble"), ["Wait.", "How many at most?95The rest as you guessed"]);
    // It asks the very same once more: that one is open, and the first one stays answered.
    hears(&mut s, [wrote(EASTER), says_it(&back), wrote(EASTER)]);
    s.run(300.0);
    assert_eq!((s.all(".ask-card").len(), s.all(SEND).len()), (2, 1));
}

/// Scrolled away and back, narrower, and while more of the answer comes: which question is open and what was given stays, also
/// what is half written in a field, and one goes on writing there.
#[test]
fn what_was_given_and_not_sent_stays() {
    let text = "```ask\nWhat do you call it? | words\nWhat for? | words, *The shop | One line is enough\n```\n";
    let mut s = answer("Good");
    let thing = thing(&s);
    let (id, mut rev) = (nova_model::ItemId::new(), 60);
    let mut comes = |s: &mut Screen, text: &str, done: bool, more: usize| {
        rev += 1;
        let first = (id, Body::Words { text: text.into(), done });
        let rest = (0..more).map(|n| (nova_model::ItemId::new(), wrote(&format!("Line {n}\n\nand more."))));
        let items = std::iter::once(first).chain(rest).zip(1..);
        let items = items.map(|((id, body), n)| nova_model::Item {
            id,
            thing,
            n,
            rev,
            at: n as i64,
            run: None,
            stands: None,
            body,
        });
        let down = nova_model::Down::Items { thing, rev, items: items.collect(), older: Some(false), anew: true };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
        s.run(400.0);
    };
    comes(&mut s, text, false, 0);
    s.press(".ask-body.is-open .ask-words");
    s.types("The Easter");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), false, 0);
    s.types(" page");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), true, 0);
    s.types("s");
    let field = ".ask-body.is-open .ask-words";
    assert_eq!(s.typed(field), "The Easter pages", "nobody has to press into it again");
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(s.typed(field), "The Easter pages", "narrower");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), true, 60);
    let far = |s: &mut Screen, dy: f32| (0..60).for_each(|_| s.wheel(".talk-scroll", dy));
    far(&mut s, 900.0);
    assert!(s.all(".ask-card").is_empty(), "its row is gone");
    far(&mut s, -900.0);
    s.run(300.0);
    assert_eq!(s.typed(field), "The Easter pages", "and it is back");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!((open(&s), lines(&s)), ("What for?".into(), vec!["What do you call it?: The Easter pages".into()]));
}

/// A line of it stands as soon as it is whole, where it will stand, and what is not whole yet is not shown as something else.
#[test]
fn while_it_comes_nothing_that_stands_moves() {
    let mut s = answer("Good");
    let row = s.one(".row-answer");
    let at = s.window.ui.create(Tag::Div);
    s.window.ui.append(row, at);
    let (mut stood, mut most) = (std::collections::BTreeMap::new(), 0);
    for end in 1..=EASTER.len() {
        if !EASTER.is_char_boundary(end) {
            continue;
        }
        say(&mut s.window.ui, at, &EASTER[..end], Some(""));
        s.run(16.0);
        assert!(s.all(".row-answer pre").is_empty(), "never as code: {:?}", &EASTER[..end]);
        let cards = s.all(".ask-card");
        assert!(s.all(".ask-title").len() <= 1 && cards.len() <= 1);
        let mut now = s.all(".ask-line, .ask-body.is-open");
        now.retain(|it| !s.window.ui.text_content(*it).is_empty());
        assert!(now.len() >= most, "none goes again: {:?}", &EASTER[..end]);
        most = now.len();
        for node in now {
            let (name, [x, y, ..]) = (s.window.ui.text_content(s.part(node, "b")), s.rect(node));
            let was = *stood.entry(name.clone()).or_insert([x, y]);
            assert_eq!([x, y], was, "{name} moved with {:?}", &EASTER[..end]);
        }
        assert_eq!(s.all(SEND).is_empty(), end < EASTER.len() - 1, "one sends what is whole: {:?}", &EASTER[..end]);
    }
    assert_eq!(most, 5);
}

/// What the agent did not write as a question stands there as its words, and what is no card at all as all of them.
#[test]
fn nothing_that_was_written_is_lost() {
    let mut s = answer("```ask\ntitle Two things\nI could not find these:\nWho pays? | You, We\n```\n");
    s.run(300.0);
    assert_eq!((open(&s), s.each(".ask-says")), ("Who pays?".into(), vec!["I could not find these:".into()]));
    says(&mut s, "```ask\ntitle Nothing\n```\n");
    s.run(300.0);
    assert!(s.all(".row-answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains("title Nothing")));
}

/// Nova has no field for a password, a card or a key, whoever asks.
#[test]
fn nobody_types_a_password_into_it() {
    let mut s = asked("```ask\nPassword of the shop | words | I sign in for you\nWhich shop? | North, *South\n```\n");
    assert!(s.all(".ask-card :is(input, textarea):not(.ask-own)").is_empty());
    assert!(s.says(".ask-body.is-open").contains("Nova has no field for passwords, cards and keys"));
    assert_eq!(
        said(&mut s, SEND),
        "Password of the shop | | Nova has no field for this\nWhich shop? | South | as you guessed"
    );
}

/// Besides what it offers one can always say something else.
#[test]
fn something_else_is_an_answer_too() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 2);
    assert_eq!(open(&s), "How do they get them?");
    s.press(".ask-body.is-open .ask-own");
    s.types("A courier, in the evening");
    s.run(48.0);
    assert!(on(&s).is_empty(), "one of them, and it is this one");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(open(&s), "A picture for the top");
    assert_eq!(lines(&s)[3], "How do they get them?: A courier, in the evening");
    let says = said(&mut s, SEND);
    assert!(says.contains("How do they get them? | A courier, in the evening | changed"), "{says}");
}

/// By hand and by key it goes in steps and not past its ends, and a number that is typed is taken as it is.
#[test]
fn a_number_is_pulled_stepped_or_typed() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 1);
    assert_eq!(open(&s), "How many at most?");
    let is = |s: &Screen| s.typed(".ask-body.is-open .ask-number").to_owned();
    assert_eq!(is(&s), "120");
    for (key, to) in [(Key::Up, "121"), (Key::Down, "120"), (Key::PageDown, "109"), (Key::PageUp, "120")] {
        s.key(key, PLAIN);
        s.run(48.0);
        assert_eq!(is(&s), to, "{key:?}");
    }
    s.instead("95");
    s.run(48.0);
    let rail = s.one(".ask-body.is-open .ask-run");
    let ([x, y, w, h], (knob, _)) = (s.rect(rail), s.middle(s.one(".ask-body.is-open .ask-knob")));
    assert!((knob - x - w * 75.0 / 110.0).abs() < 2.0, "the knob goes along: {knob} in {x} {w}");
    s.pulls((knob, y + h / 2.0), (x + w + 80.0, y + h / 2.0));
    s.run(200.0);
    assert_eq!(is(&s), "130", "it ends where it ends");
    s.instead("7000");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(lines(&s)[2], "How many at most?: 130", "and what is typed past it, too");
    // No number at all is an answer all the same.
    hit(&mut s, ".ask-line", 2);
    s.instead("as many as last year");
    let says = said(&mut s, SEND);
    assert!(says.contains("\nHow many at most? | as many as last year | changed\n"), "{says}");
}

/// Any day, a week at a time: the arrows beside it turn the week, and by key it goes on over its end.
#[test]
fn any_day_can_be_taken() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 0);
    let days = |s: &Screen| s.each(".ask-body.is-open .ask-day");
    assert_eq!(days(&s), ["Mon15", "Tue16", "Wed17", "Thu18", "Fri19", "Sat20", "Sun21"]);
    assert_eq!(s.says(".ask-body.is-open .ask-when"), "March 2027");
    s.press("[data-does=later]");
    s.run(200.0);
    assert_eq!(days(&s)[0], "Mon22");
    assert!(s.each(".ask-day.on").is_empty(), "the one that is chosen is in the week before");
    s.press("[data-does=earlier]");
    s.run(200.0);
    assert_eq!(s.each(".ask-day.on"), ["Sat20"]);
    s.window.ui.focus(s.one(".ask-day.on"));
    s.key(Key::Right, PLAIN);
    s.key(Key::Right, PLAIN);
    s.run(200.0);
    assert_eq!((days(&s)[0].as_str(), s.each(".ask-day.on")), ("Mon22", vec!["Mon22".into()]));
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(lines(&s)[1], "Order until: Mon 29 March");
}

/// A file comes out of the system's own window: its name is the answer, and it goes along. What a browser saved with passwords
/// in it does not.
#[test]
fn a_file_is_chosen_and_goes_along() {
    let mut s = asks();
    let (hare, secret) = (s.window.nova.data.join("hare.png"), s.window.nova.data.join("saved.csv"));
    std::fs::write(&hare, "a picture").unwrap();
    std::fs::write(&secret, "name,url,username,password\nshop,https://a.example/,ada,made-up,").unwrap();
    hit(&mut s, ".ask-line", 3);
    assert_eq!(open(&s), "A picture for the top");
    let mut chooses = |s: &mut Screen, all: &[&std::path::Path]| {
        hit(s, "[data-does=choose-file]", 0);
        let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
        then(&mut s.window.nova, all.iter().map(|it| it.to_path_buf()).collect());
        s.run(200.0);
        s.says("[data-does=choose-file]")
    };
    assert_eq!(chooses(&mut s, &[]), "Choose a file", "closed without one nothing happens");
    assert_eq!(chooses(&mut s, &[&secret]), "Choose a file");
    assert_eq!(chooses(&mut s, &[&hare]), "hare.png");
    assert_eq!(s.window.ui.focused(), Some(s.one(SEND)));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(d.front().thing().unwrap())));
    let says = said(&mut s, SEND);
    assert!(says.ends_with("A picture for the top | hare.png | answered"), "{says}");
    let (desk, thing) = (&s.window.nova.desk, thing(&s));
    let all = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    let files = all.filter_map(|it| if let Is::Said(it) = it.is { Some(it.files.to_vec()) } else { None }).last();
    assert_eq!(files.unwrap(), [hare.to_string_lossy()]);
}

/// With less motion everything stands where it ends with the press itself.
#[test]
fn with_less_motion_nothing_slides() {
    let mut s = asks();
    s.window.ui.reduced_motion = true;
    let at = |s: &Screen| {
        s.all(".ask-line, .ask-slot").into_iter().map(|it| s.window.ui.rect_now(it).raw().y).collect::<Vec<_>>()
    };
    let line = s.all(".ask-line")[2];
    s.press_with(line, PointerButton::Primary);
    s.pictures.invalidate();
    s.moment();
    let first = at(&s);
    s.run(400.0);
    assert_eq!(first, at(&s));
}

/// Fifty of them in one talk: the first stands in under 100 ms, the others hold up no picture, and one that stands there costs
/// nothing.
#[test]
fn fifty_cards_stand_quickly_and_cost_nothing_while_they_stand() {
    let mut s = answer("Good");
    let begun = std::time::Instant::now();
    says(&mut s, EASTER);
    s.frame();
    let first = begun.elapsed();
    assert!(!s.all(".ask-card").is_empty() && first.as_millis() < 100, "the first took {first:?}");
    s.run(600.0);
    for n in 0..10 {
        let it = s.moment();
        assert_eq!((it.works, it.laid), (0, 0), "picture {n}");
    }
    // A busy computer holds up any picture, but not the same one in three new windows.
    let many: String =
        (0..50).map(|n| EASTER.replace("Before I begin", &format!("Card {n}")) + "\nAnd then.\n\n").collect();
    let mut all = [std::time::Duration::MAX; 100];
    for _ in 0..3 {
        let mut s = answer(&many);
        assert_eq!(s.all(".ask-card").len(), 50);
        let scroll = s.one(".talk-scroll");
        for (n, frame) in all.iter_mut().enumerate() {
            let begun = std::time::Instant::now();
            s.window.ui.set_scroll(scroll, 0.0, n as f32 * 40.0);
            s.frame();
            *frame = begun.elapsed().min(*frame);
        }
    }
    all.sort();
    println!(
        "the first card {first:?}; a picture of 100 while scrolling, middle and worst: {:?} {:?}",
        all[50], all[99]
    );
    assert!(all[99].as_millis() < 50, "{:?}", all[99]);
}

/// The round arrow of an empty box is not white beside the button of a card, and a card that one went past is not either.
#[test]
fn one_button_is_white_at_a_time_with_a_card_too() {
    let mut s = asks();
    let quiet = |s: &Screen| !s.all(".send.send-below").is_empty();
    assert!(quiet(&s) && !s.all(&format!("{SEND}.main")).is_empty());
    hears(&mut s, [wrote(EASTER), says_it("Something else first."), wrote("Good.")]);
    s.run(100.0);
    assert!(!quiet(&s) && s.all(&format!("{SEND}.main")).is_empty() && !s.all(SEND).is_empty());
}

/// Wide and at 400: nothing is cut, nothing stands over another, and what is pressed is large enough.
#[test]
fn it_fits_into_a_narrow_window() {
    for (wide, high) in [(400.0, 860.0), (860.0, 800.0), (1440.0, 900.0)] {
        let mut s = answer(EASTER);
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        for n in 0..5 {
            let card = s.rect(s.one(".ask-card"));
            let mut all =
                s.all(".ask-body.is-open :is(button, input, textarea), .ask-line, .ask-foot button, .ask-ways button");
            all.retain(|it| s.window.ui.box_size(*it).w > 0.0);
            assert!(all.len() > 5);
            let rects: Vec<_> = all.iter().map(|it| s.rect(*it)).collect();
            for (node, [x, y, w, h]) in all.iter().zip(&rects) {
                let is = s.window.ui.text_content(*node);
                assert!(*x >= card[0] && x + w <= card[0] + card[2] + 0.5, "{wide}, {n}, {is}: outside of the card");
                assert!(*h >= 27.0 && y + h <= card[1] + card[3] + 0.5, "{wide}, {n}, {is}: {h}");
            }
            for (a, one) in rects.iter().enumerate() {
                for (b, two) in rects.iter().enumerate().skip(a + 1) {
                    let apart = one[0] + one[2] <= two[0] + 0.5
                        || two[0] + two[2] <= one[0] + 0.5
                        || one[1] + one[3] <= two[1] + 0.5
                        || two[1] + two[3] <= one[1] + 0.5;
                    let says = [a, b].map(|n| s.window.ui.text_content(all[n]));
                    assert!(apart, "{wide}, {n}: {says:?} lie on each other: {one:?} {two:?}");
                }
            }
            if n < 4 {
                hit(&mut s, NEXT, 0);
            }
        }
    }
}

/// The first shift with Tab goes back into the box, and Escape behind the last question does, too.
#[test]
fn one_gets_out_of_it_by_key() {
    let mut s = asks();
    s.window.nova.focus_box();
    s.run(100.0);
    let in_box = |s: &Screen| s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, ".field"));
    s.key(Key::Tab, PLAIN);
    s.run(48.0);
    assert!(!in_box(&s));
    s.key(Key::Tab, BACK);
    s.run(48.0);
    s.window.ui.focus(s.one(SEND));
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert!(in_box(&s), "{:?}", s.window.ui.focused());
    assert_eq!(told(&s).len(), 1, "and nothing was sent");
}

/// What a screen reader hears: which question, what is filled in, and how it stands.
#[test]
fn it_can_be_heard() {
    let s = asks();
    let name = |node: NodeId, what: &str| s.window.ui.attr(node, what).and_then(|it| Some(it.text()?.into_owned()));
    let lines: Vec<_> = s.all(".ask-line").into_iter().filter_map(|it| name(it, "aria-label")).collect();
    assert_eq!(lines[0], "Order until: Sat 20 March");
    assert_eq!(lines[3], "A picture for the top: Nothing yet");
    let group = s.one(".ask-body.is-open [role=group]");
    assert_eq!(name(group, "aria-label").as_deref(), Some("Which boxes?, Nine of ten orders were for these two"));
    let ticks: Vec<_> =
        s.all(".ask-body.is-open .ask-one").into_iter().filter_map(|it| name(it, "aria-checked")).collect();
    assert_eq!(ticks, ["true", "true", "false"]);
    assert_eq!(name(s.one(".ask-card"), "aria-label").as_deref(), Some("Before I begin"));
}

/// `NOVA_PICTURES=<folder>`: each question open, sent, put away, wide and at 400, in Ultra black and in Night.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_card() {
    let wants = "Make a page where people can order our Easter boxes.";
    let asks = format!(
        "I looked at last year's orders and at the price sheet. Five things only you can say, so I filled in what I would take.\n\n{EASTER}"
    );
    for (frame, look) in [("black", "ultra-black"), ("night", "night")] {
        for (size, wide, high) in [("wide", 860.0, 760.0), ("400", 400.0, 760.0)] {
            let mut s = answer("Good");
            s.window.nova.act(|d| d.set("frame", frame));
            s.window.ui.set_viewport(wide, high, 2.0);
            let mut takes = |s: &mut Screen, name: &str| {
                s.over_nothing();
                s.shots(&format!("card-{look}-{size}-{name}"), &[(wide, high)], 500.0);
            };
            hears(&mut s, [says_it(wants), wrote(&asks)]);
            takes(&mut s, "1");
            for (n, what) in [(2, NEXT), (3, ".ask-body.is-open .ask-day"), (4, NEXT), (5, SKIP)] {
                hit(&mut s, what, 0);
                takes(&mut s, &n.to_string());
            }
            for (name, back) in [
                ("sent", AGREES.replace("2027-03-20 | as you guessed", "2027-03-18 | changed")),
                ("away", "Before I begin\nNot now. Go on with what you guessed, where you can.".into()),
            ] {
                hears(&mut s, [says_it(wants), wrote(&asks), says_it(&back), wrote("I begin with the page.")]);
                takes(&mut s, name);
            }
        }
    }
}
