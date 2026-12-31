//! A card of questions while its agent is at work: it stands over the box, and the work goes on behind it.

use nova_desk::Ground;
use stencil_ui::Key;

use super::card_tests::{
    AGREES, AWAY, EASTER, NOT_NOW, PLAIN, SEND, TWO, WITH, bubble, hit, lines, no_jump, on, open, said, told,
};
use crate::talk::tests::thing;
use crate::tests::Screen;

const WORDS: &str = "The orders of last year are here. I filled in what I would take.";
const OVER: &str = ".over-card .ask-card";
/// What is left of it in the talk.
const LINE: &str = ".talk-scroll .ask-away";

/// The person says one word, and their agent does this. What they send is heard, and it works on.
fn agent(steps: &str, files: &[&str]) -> Screen {
    let mut s = with_agent(steps, files);
    s.say("Easter");
    s
}

fn with_agent(steps: &str, files: &[&str]) -> Screen {
    let plays = serde_json::json!({
        "Easter": steps,
        "Another": "say Another thing.",
        AGREES: "think Good",
        AWAY: "think So I go on",
    });
    Screen::with(|it| {
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
        files.iter().for_each(|name| std::fs::write(it.join(name), "").unwrap());
    })
}

/// It asks this, and goes on so.
fn asks_and(card: &str, steps: &str) -> Screen {
    agent(&format!("say {}\n{steps}", format!("{WORDS}\n\n{card}").replace('\n', "\\n")), &[])
}

fn stands(s: &mut Screen) {
    s.until("the card is over the box", |s| !s.all(OVER).is_empty());
    s.run(600.0);
}

fn works_on() -> Screen {
    let mut s = asks_and(EASTER, "ran ls shop => 4 files\nhold\nsay Done.");
    stands(&mut s);
    s
}

fn is_in(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, what).is_some())
}

/// All of it is in sight and as wide as the words, under what its agent does now. One line is left where it stood.
#[test]
fn a_card_whose_agent_goes_on_stands_over_the_box() {
    let mut s = works_on();
    let [words, line, work, card, around] =
        [".row-answer p", LINE, ".talk-now", OVER, ".box"].map(|it| s.rect(s.all(it)[0]));
    let ends = |it: [f32; 4]| it[1] + it[3];
    assert_eq!([card[0], card[2]].map(f32::round), [line[0], line[2]].map(f32::round), "as wide as it was: {words:?}");
    assert!(ends(line) <= work[1] && ends(work) <= card[1], "{line:?} {work:?} {card:?}");
    assert!((4.0..=14.0).contains(&(around[1] - ends(card))), "a gap to the box: {card:?} {around:?}");
    assert_eq!((open(&s), lines(&s).len()), ("Which boxes?".into(), 4));
    assert_eq!(s.says(LINE), "Before I beginAnswer below");
    assert_eq!(s.all(".ask-card").len(), 2);
    assert!(s.text().contains("Ran ls shop") || s.text().contains("ls shop"), "the work is seen: {}", s.text());
}

/// It asked last, and is through: then it stands in the talk, as before.
#[test]
fn a_card_that_is_the_last_word_stands_in_the_talk() {
    let mut s = asks_and(EASTER, "more \\n\\nI begin when you say so.");
    s.until("it asks", |s| !s.all(SEND).is_empty() && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    assert!(s.all(".over-card").is_empty() && s.all(".talk-scroll .ask-card.is-asking").len() == 1);
}

/// Who types a word while its agent goes on types on in it.
#[test]
fn what_is_filled_in_and_the_keyboard_go_along() {
    let mut s = asks_and(TWO, "hold\nran ls shop => 4 files\nhold later\nsay Done.");
    s.until("it asks", |s| !s.all(SEND).is_empty());
    s.run(300.0);
    s.press(".ask-words");
    s.types("Happy");
    s.goes_on("go");
    stands(&mut s);
    s.types(" Easter");
    assert_eq!(s.typed(".over-card .ask-words"), "Happy Easter");
    assert_eq!(said(&mut s, SEND), "Two things\nA greeting? | Happy Easter | answered\nHow many? | 8 | as you guessed");
}

/// Whoever is in the box stays there.
#[test]
fn it_takes_the_keyboard_from_nobody_and_tab_leads_into_it() {
    let mut s = works_on();
    assert!(is_in(&s, ".box"));
    s.types("And ");
    assert_eq!(s.typed(".box .field"), "And ");
    s.takes_all();
    s.backspace();
    s.key(Key::Tab, PLAIN);
    assert!(is_in(&s, OVER));
    s.window.nova.focus_box();
    s.run(100.0);
    s.press(LINE);
    s.run(100.0);
    assert!(is_in(&s, OVER), "the line in the talk leads to it as well");
}

/// It is gone from the box with the press. What the person gave stands in the talk, and the card there says it too.
#[test]
fn sent_from_over_the_box_it_goes() {
    let mut s = works_on();
    hit(&mut s, ".over-card .ask-one", 1);
    let says = said(&mut s, SEND);
    assert_eq!(says, AGREES.replace("Small, Family | as you guessed", "Small | changed"));
    s.run(400.0);
    assert!(s.all(".over-card").is_empty() && is_in(&s, ".box"));
    assert_eq!(bubble(&s), "Which boxes?SmallThe rest as you guessed");
    assert_eq!((s.all(".talk-scroll .ask-card.is-over").len(), lines(&s)[0].as_str()), (1, "Which boxes?: Small"));
}

#[test]
fn put_away_it_is_a_line_in_the_talk_that_opens_there() {
    let mut s = works_on();
    assert_eq!(said(&mut s, NOT_NOW), AWAY);
    s.run(400.0);
    assert!(s.all(".over-card").is_empty() && is_in(&s, ".box"));
    assert_eq!(s.says(LINE), "Before I begin5 questions");
    s.press(LINE);
    s.run(500.0);
    assert!(s.all(".over-card").is_empty() && s.all(".talk-scroll .ask-body.is-open").len() == 1);
    assert_eq!(said(&mut s, SEND), AGREES, "and can be answered after all");
}

/// What waits for its agent is taken back, and the card is over the box again with all of it.
#[test]
fn taken_back_it_is_there_again_with_what_was_chosen() {
    let steps = format!("say {}\nran ls shop => 4 files\nhold\nsay Done.", EASTER.replace('\n', "\\n"));
    let mut s = agent(&steps, &["cannot-steer"]);
    stands(&mut s);
    hit(&mut s, ".over-card .ask-one", 1);
    s.press(SEND);
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    assert!(s.all(".over-card").is_empty());
    s.press(".waits-says");
    s.until("it asks again", |s| !s.all(OVER).is_empty());
    s.run(300.0);
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
    assert!(is_in(&s, OVER) && s.all(".waits-line").is_empty());
}

/// Its agent stands still for this one, and not for the card.
#[test]
fn a_question_that_stops_its_agent_goes_first_and_the_card_is_back_after_it() {
    let mut s = asks_and(TWO, "hold\nran ls shop => 4 files\nchoose Left, Right\nhold later\nsay Done.");
    s.until("it asks", |s| !s.all(SEND).is_empty());
    s.run(300.0);
    s.press(".ask-words");
    s.types("Happy Easter");
    s.goes_on("go");
    s.until("a question", |s| s.all(".question .pill").len() == 2);
    s.run(500.0);
    assert!(s.all(".over-card").is_empty() && s.all(SEND).is_empty(), "one at a time");
    hit(&mut s, ".question .pill", 0);
    stands(&mut s);
    assert_eq!(s.typed(".over-card .ask-words"), "Happy Easter");
}

/// The words in the box go to its agent as always, and the card stays as it is and says nothing.
#[test]
fn words_in_the_box_go_as_always_and_the_card_stays() {
    let mut s = works_on();
    hit(&mut s, ".over-card .ask-one", 1);
    s.window.nova.focus_box();
    s.run(48.0);
    s.types("think Look at the prices too");
    s.key(Key::Enter, PLAIN);
    s.until("it was said", |s| told(s).last().is_some_and(|it| it.contains("prices")));
    s.run(400.0);
    assert_eq!((s.all(OVER).len(), on(&s)), (1, vec!["Small".into()]));
    assert_eq!(told(&s).len(), 2);
}

/// Its agent is through, and nobody has answered yet: it stays where it is, until the person begins something else.
#[test]
fn it_stays_after_the_work_until_the_person_begins_something_else() {
    let mut s = works_on();
    s.goes_on("go");
    s.until("it is through", |s| s.window.nova.desk.running().is_empty() && s.text().contains("Done."));
    s.run(600.0);
    assert_eq!((s.all(OVER).len(), open(&s)), (1, "Which boxes?".into()));
    let mut s = s.again();
    stands(&mut s);
    assert_eq!(open(&s), "Which boxes?", "also when Nova starts again");
    s.say("Another");
    s.until("another turn", |s| s.text().contains("Another thing."));
    s.run(600.0);
    assert!(s.all(".over-card").is_empty());
}

/// Every line of it can be reached, and who it is from and "Send" are in sight, in a low window and in a narrow one.
#[test]
fn it_is_never_much_higher_than_half_of_the_talk() {
    for (wide, high) in [(860.0, 720.0), (400.0, 760.0), (860.0, 460.0)] {
        let mut s = works_on();
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(500.0);
        let [talk, card, send, title, around] =
            [".talk-scroll", OVER, SEND, ".over-card .ask-title", ".box"].map(|it| s.rect(s.one(it)));
        let on = format!("{wide} by {high}: {card:?} in {talk:?}");
        assert!(card[3] <= talk[3] * 0.6, "{on}");
        assert!(
            title[1] >= card[1] && send[1] + send[3] <= card[1] + card[3] && card[1] + card[3] <= around[1],
            "{on}"
        );
        for nth in 0..4 {
            hit(&mut s, ".over-card .ask-line", nth);
            let (open, list) = (s.rect(s.one(".over-card .ask-slot")), s.rect(s.one(".over-card .ask-list")));
            let fits = open[1] >= list[1] - 0.6 && open[1] + open[3] <= list[1] + list[3] + 0.6;
            assert!(fits || open[3] > list[3], "{on}: {nth} is at {open:?} in {list:?}");
        }
    }
}

/// The words over it stay and go up only by the lines that come, and the card goes down onto the box in one movement.
#[test]
fn nothing_jumps_when_its_agent_goes_on() {
    for size in [(860.0, 720.0), (400.0, 760.0)] {
        let long = "I looked at every order.\\n\\n".repeat(14);
        let card = format!("{WORDS}\n\n{EASTER}").replace('\n', "\\n");
        let mut s = agent(&format!("say {long}\nsay {card}\nhold\nran ls shop => 4 files\nhold later\nsay Done."), &[]);
        s.window.ui.set_viewport(size.0, size.1, 1.0);
        s.until("it asks", |s| !s.all(SEND).is_empty());
        s.run(900.0);
        let last =
            |s: &Screen| *s.all(".row-answer p").iter().rfind(|it| s.window.ui.text_content(**it) == WORDS).unwrap();
        let at = |s: &Screen| {
            let card =
                s.all(OVER).first().copied().or_else(|| s.all(".ask-card:not(.is-away)").first().copied()).unwrap();
            // Its foot, for a long one gets lower on its way.
            let foot = s.window.ui.rect_now(card).raw();
            [s.window.ui.rect_now(last(s)).raw().y, foot.y + foot.h]
        };
        let was = at(&s);
        s.goes_on("go");
        let mut way = vec![was];
        for _ in 0..600 {
            s.moment();
            way.push(at(&s));
            if !s.all(OVER).is_empty() && way.iter().rev().take(60).all(|it| it == way.last().unwrap()) {
                break;
            }
        }
        assert!(!s.all(OVER).is_empty(), "{size:?}: it stands in the talk");
        no_jump(&way, &format!("{size:?}"));
        assert!(way.windows(2).all(|it| it[1][0] <= it[0][0] + 0.6), "{size:?}: the words come down: {way:?}");
        let end = way.last().unwrap();
        assert!(
            end[1] >= was[1] - 0.6 && end[1] - was[1] < 80.0,
            "{size:?}: its foot was at {} and is at {}",
            was[1],
            end[1]
        );
    }
}

/// One button is white, and that is "Send". The other one stops the work, as always.
#[test]
fn one_button_is_white_while_it_works() {
    let mut s = works_on();
    assert_eq!((s.all(".send.stops.send-below").len(), s.all(&format!("{SEND}.main")).len()), (1, 1));
    s.key(Key::Tab, PLAIN);
    s.key(Key::Enter, WITH);
    s.until("it was said", |s| told(s).last().is_some_and(|it| it == AGREES));
    s.run(400.0);
    assert_eq!((s.all(".send.stops").len(), s.all(".send.send-below").len()), (1, 0));
    assert_eq!(s.window.nova.desk.running(), [thing(&s)]);
}

/// `NOVA_PICTURES=<folder>`: at rest, and picture by picture while its agent goes on.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_card_over_the_box() {
    for ground in [Ground::Black, Ground::Night] {
        for (wide, high) in [(860.0, 900.0), (400.0, 860.0), (1440.0, 900.0), (860.0, 560.0)] {
            let name = format!("over-{}-{wide}x{high}", ground.key());
            let card = format!("{WORDS}\n\n{EASTER}").replace('\n', "\\n");
            let steps = "ran ls shop => 4 files\nread shop/orders.csv, shop/boxes.csv\nhold later\nran npm test => 48 passed\nsay The page is there. It has the pictures of last year for now, and the prices of the three boxes.";
            let mut s = agent(&format!("say {card}\nhold\n{steps}"), &[]);
            s.window.nova.act(|d| d.set("frame", ground.key()));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.until("it asks", |s| !s.all(SEND).is_empty());
            s.over_nothing();
            s.run(900.0);
            s.shot(&format!("{name}-0-asks"));
            s.goes_on("go");
            for _ in 0..600 {
                s.moment();
                if !s.all(OVER).is_empty() {
                    break;
                }
            }
            for n in 0..if high == 900.0 && wide == 860.0 { 26 } else { 0 } {
                s.shot(&format!("{name}-1-way-{n:02}"));
                s.moment();
            }
            s.run(900.0);
            s.shot(&format!("{name}-2-works"));
            s.goes_on("later");
            s.until("it is through", |s| s.window.nova.desk.running().is_empty());
            s.run(900.0);
            s.shot(&format!("{name}-3-through"));
        }
    }
}
