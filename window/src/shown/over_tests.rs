//! A card of questions while its agent is at work: it stands over the box, and the work goes on behind it.

use nova_desk::{Ground, Is};
use nova_model::{Answer, AskState};
use stencil_ui::Key;

use super::card_tests::{
    AGREES, EASTER, MINIMIZE, PLAIN, SEND, SKIP, TWO, WITH, bubble, hit, lines, no_jump, on, open, said, told,
};
use super::over_look::{WORDS, away, helper_beside, plan_waits, two_beside};
use crate::talk::tests::thing;
use crate::tests::Screen;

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
    assert_eq!(bubble(&s), "Which boxes?SmallThe rest as guessed");
    assert_eq!((s.all(".talk-scroll .ask-card.is-over").len(), lines(&s)[0].as_str()), (1, "Which boxes?: Small"));
}

/// Put away it was said to its agent, and opened in the talk. Put aside nothing is said, and its line in the talk leads to the
/// card over the box, as the line there does.
#[test]
fn put_aside_its_line_in_the_talk_opens_it_over_the_box() {
    let mut s = works_on();
    let had = told(&s);
    s.press(MINIMIZE);
    s.run(400.0);
    assert!(s.all(".over-card").is_empty() && is_in(&s, ".box") && told(&s) == had);
    assert_eq!((s.says(LINE), s.says(".aside-line")), ("Before I beginAnswer below".into(), "Before I begin".into()));
    s.press(LINE);
    s.run(500.0);
    assert!(s.all(OVER).len() == 1 && s.all(".talk-scroll .ask-body.is-open").is_empty());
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

/// The stop takes it back before its agent heard it. Nothing in the talk leads to a card further up, so it is over the box again,
/// with what was given to it, also after a new start.
#[test]
fn after_a_stop_what_was_given_is_over_the_box_again() {
    let steps = format!("say {}\nran ls shop => 4 files\nhold\nsay Done.", EASTER.replace('\n', "\\n"));
    let mut s = agent(&steps, &["cannot-steer"]);
    stands(&mut s);
    hit(&mut s, ".over-card .ask-one", 1);
    s.press(SEND);
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    s.press(".box .send");
    s.until("it stopped", |s| s.window.nova.desk.running().is_empty());
    let is = |s: &mut Screen, when: &str| {
        stands(s);
        assert_eq!((open(s), on(s)), ("Which boxes?".into(), vec!["Small".into()]), "{when}");
        assert!(s.typed(".box .field").is_empty() && s.all(".waits-line").is_empty(), "{when}");
    };
    is(&mut s, "after the stop");
    let mut s = s.again();
    is(&mut s, "after a new start");
}

/// One that was put aside waits on as its line after a stop, and is the whole card when one wants it.
#[test]
fn after_a_stop_one_that_was_put_aside_waits_on() {
    let steps = format!("say {}\nran ls shop => 4 files\nhold\nsay Done.", EASTER.replace('\n', "\\n"));
    let mut s = agent(&steps, &["cannot-steer"]);
    stands(&mut s);
    s.press(MINIMIZE);
    s.run(400.0);
    assert!(s.all(".over-card").is_empty() && s.all(".waits-line").is_empty());
    s.press(".box .send");
    s.until("it stopped", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    assert_eq!((s.all(".over-card").len(), s.all(".aside-line").len()), (0, 1));
    s.press(".aside-line");
    stands(&mut s);
    assert_eq!((open(&s), s.all(&format!("{OVER} {SEND}")).len()), ("Which boxes?".into(), 1));
}

/// The same for the card of an answer before that: it was the last word there, and the person had begun something else since.
#[test]
fn after_a_stop_a_card_from_before_is_over_the_box_too() {
    let plays = serde_json::json!({
        "Easter": format!("say {}", EASTER.replace('\n', "\\n")),
        "The prices": "ran ls shop => 4 files\nhold\nsay Done.",
    });
    let mut s = Screen::with(|it| {
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
        std::fs::write(it.join("cannot-steer"), "").unwrap();
    });
    s.say("Easter");
    s.until("it asks", |s| !s.all(SEND).is_empty() && s.window.nova.desk.running().is_empty());
    s.say("The prices");
    s.until("it works", |s| s.text().contains("ls shop"));
    s.run(600.0);
    assert!(s.all(".over-card").is_empty(), "they began something else");
    hit(&mut s, ".talk-scroll .ask-one", 1);
    s.press(SEND);
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    s.press(".box .send");
    s.until("it stopped", |s| s.window.nova.desk.running().is_empty());
    stands(&mut s);
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
}

/// Not every agent hears words while it works. Then the card says beside "Send" when it reads the answer, and only as long as it works.
#[test]
fn a_card_says_when_its_agent_reads_the_answer_only_later() {
    let steps = format!("say {}\nran ls shop => 4 files\nhold\nsay Done.", EASTER.replace('\n', "\\n"));
    let mut hears = works_on();
    assert!(hears.each(".over-card .ask-later").is_empty());
    hears.goes_on("go");
    let mut s = agent(&steps, &["cannot-steer"]);
    stands(&mut s);
    assert_eq!(s.each(".over-card .ask-foot .ask-later"), ["Sends when the agent is done"]);
    s.goes_on("go");
    s.until("it is through", |s| s.window.nova.desk.running().is_empty());
    s.run(300.0);
    assert!(s.each(".over-card .ask-later").is_empty() && s.all(OVER).len() == 1);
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

/// Whatever is open, one can press what leads on from it without scrolling, also where the window is low and one answer was long.
#[test]
fn the_way_on_from_a_question_is_in_sight() {
    for (wide, high) in [(480.0, 700.0), (400.0, 760.0), (860.0, 460.0), (1440.0, 900.0)] {
        for mut s in [asks_three(), works_on()] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(600.0);
            for nth in 0..5 {
                let ways = s.all(".over-card .ask-ways .act");
                let (list, says) = (s.rect(s.one(".over-card .ask-list")), open(&s));
                for it in ways.clone() {
                    let is = s.rect(it);
                    assert!(
                        is[1] >= list[1] - 0.6 && is[1] + is[3] <= list[1] + list[3] + 0.6,
                        "{wide} by {high}, {nth}, {says}: {} at {is:?} in {list:?}",
                        s.window.ui.text_content(it)
                    );
                }
                if ways.len() < 2 {
                    break;
                }
                s.press(".over-card [data-does=next]");
                s.run(600.0);
            }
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
            let card = s.window.ui.rect_now(card).raw();
            [s.window.ui.rect_now(last(s)).raw().y, card.y, card.y + card.h]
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
        // A long one gets lower at its foot as it leaves the talk, and it is its head that one follows with the eye.
        no_jump(&way.iter().map(|it| [it[0], it[1]]).collect::<Vec<_>>(), &format!("{size:?}"));
        // Its foot goes up by what it got lower in the one picture in which it leaves, and from there on with it.
        let leaves = way.iter().position(|it| it[2] != was[2]).unwrap_or(0);
        no_jump(&way[leaves..].iter().map(|it| [it[2]]).collect::<Vec<_>>(), &format!("{size:?}, its foot"));
        assert!(way.windows(2).all(|it| it[1][0] <= it[0][0] + 0.6), "{size:?}: the words come down: {way:?}");
        let end = way.last().unwrap();
        assert!(
            end[2] >= was[2] - 0.6 && end[2] - was[2] < 80.0,
            "{size:?}: its foot was at {} and is at {}",
            was[2],
            end[2]
        );
    }
}

/// In each picture while one answers one question after the other, what is said and done over the card stands where it stood, and
/// so do the edges of the card.
#[test]
fn nothing_over_it_moves_while_one_answers() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 700.0)] {
        for mut s in [works_on(), asks_three()] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(900.0);
            let over = |s: &Screen| -> Vec<[f32; 4]> {
                let all = [".talk-scroll .talk-row", ".talk-now", OVER].into_iter().flat_map(|it| s.all(it));
                all.map(|it| s.seen(it)).map(|it| [it[0], it[1], it[2], it[3]]).collect()
            };
            let had = over(&s);
            for nth in 0..2 {
                s.press(".over-card [data-does=next]");
                for n in 0..40 {
                    s.moment();
                    assert_eq!(over(&s), had, "{wide} by {high}, answer {nth}, picture {n}");
                }
            }
        }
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

/// Three things that an agent asks in one moment. It stands still until it knows all of them, and "temporal" is what it would
/// take.
const THREE: &str = "also Which library? temporal (Recommended): Its types are those of the browser, date-fns: 13 KB and known to all, none: A page of our own code\nalso Who may change a day? Everybody, Only me\nfree From when on? Now, With the next release\nsay Good.\nhold";

fn asks_three() -> Screen {
    let mut s = agent(&format!("say The calendar uses a library that nobody works on any more.\n{THREE}"), &[]);
    s.until("three questions", |s| s.window.nova.desk.questions(thing(s)).len() == 3);
    stands(&mut s);
    s
}

/// All that it asked, in that order.
fn asked_ids(s: &Screen) -> Vec<nova_model::AskId> {
    let (desk, thing) = (&s.window.nova.desk, thing(s));
    let rows = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    rows.filter_map(|it| if let Is::Ask(q) = it.is { Some(q.id) } else { None }).collect()
}

/// What its agent heard to each of all that it asked.
fn heard(s: &Screen) -> Vec<String> {
    let (desk, thing) = (&s.window.nova.desk, thing(s));
    let says = |id| match desk.asked(thing, id) {
        Some(AskState::Answered(it)) => format!("{it:?}"),
        it => format!("{it:?}"),
    };
    asked_ids(s).into_iter().map(says).collect()
}

fn all_heard(s: &mut Screen) -> Vec<String> {
    s.until("its agent goes on", |s| s.window.nova.desk.questions(thing(s)).is_empty() && s.text().contains("Good."));
    // The card goes with the press. What was said to its agent is known here once the engine has it.
    s.until("it was heard", |s| heard(s).iter().all(|it| it != "Some(Open)"));
    s.run(500.0);
    assert!(s.all(".over-card").is_empty() && is_in(s, ".box"));
    heard(s)
}

/// All of them are seen from the first moment on. One is open, with what each answer means, and what its agent would take is
/// filled in.
#[test]
fn several_questions_of_one_moment_stand_on_one_card() {
    let mut s = asks_three();
    assert_eq!((s.all(OVER).len(), s.all(".question").len()), (1, 0));
    assert_eq!((s.says(".over-card .ask-title"), open(&s)), ("3 questions".into(), "Which library?".into()));
    assert_eq!(lines(&s), ["Who may change a day?: Not answered", "From when on?: Not answered"]);
    assert_eq!(s.each(".ask-body.is-open .ask-one b"), ["temporal", "date-fns", "none"]);
    assert_eq!(on(&s), ["temporal"]);
    let [first, second] = [0, 1].map(|n| s.rect(s.all(".ask-body.is-open .ask-one")[n]));
    assert!(first[1] + first[3] <= second[1], "what one has to read stands in lines: {first:?} {second:?}");
    let [name, note] = ["b", ".ask-note"].map(|it| s.rect(s.all(&format!(".ask-body.is-open .ask-one {it}"))[0]));
    assert!((name[0] - note[0]).abs() < 0.6 && name[1] + name[3] <= note[1] + 0.6, "{name:?} over {note:?}");
}

/// One answers one after the other, by hand or by key, and "Send" gives each of them its own answer.
#[test]
fn one_press_answers_all_of_them() {
    let mut s = asks_three();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    assert_eq!((open(&s), lines(&s)[0].as_str()), ("Who may change a day?".into(), "Which library?: date-fns"));
    s.key(Key::Char('2'), PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(300.0);
    assert_eq!(open(&s), "From when on?");
    s.press(".ask-body.is-open .ask-own");
    s.types("After Easter");
    s.press(SEND);
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([1])", "Words(\"After Easter\")"]);
}

/// Whoever agrees presses once. What nobody said anything to is left open, and nothing is made up for it.
#[test]
fn what_nobody_answered_is_left_open() {
    for (skips, first) in [(0, "Picked([0])"), (3, "Deny")] {
        let mut s = asks_three();
        for _ in 0..skips {
            s.press(SKIP);
            s.run(400.0);
        }
        s.press(SEND);
        assert_eq!(all_heard(&mut s), [first, "Deny", "Deny"], "{skips} skipped");
    }
}

/// Words in the box are the answer to the one that is open, and the next one that nobody touched opens. Only the last one sends:
/// a no to what one did not come to yet would be made up (#747).
#[test]
fn words_in_the_box_answer_the_open_one() {
    let mut s = asks_three();
    hit(&mut s, ".ask-body.is-open .ask-one", 2);
    s.window.nova.focus_box();
    s.run(48.0);
    s.types("Only the two of us");
    assert_eq!(s.says(".is-answer"), "Your answer to \"Who may change a day?\"");
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
    assert_eq!((open(&s), s.window.nova.desk.questions(thing(&s)).len()), ("From when on?".into(), 3));
    assert_eq!(lines(&s), ["Which library?: none", "Who may change a day?: Only the two of us"]);
    s.types("After Easter");
    s.key(Key::Enter, PLAIN);
    assert_eq!(all_heard(&mut s), ["Picked([2])", "Words(\"Only the two of us\")", "Words(\"After Easter\")"]);
}

/// By the keys alone, as fast as one types: a number, Enter, a number, Enter. The keyboard is in the box all the time.
#[test]
fn a_number_and_enter_answer_one_after_the_other() {
    let mut s = asks_three();
    for (number, next) in [("2", "Who may change a day?"), ("1", "From when on?")] {
        s.types(number);
        s.key(Key::Enter, PLAIN);
        s.run(400.0);
        assert_eq!((open(&s).as_str(), is_in(&s, ".box")), (next, true));
    }
    s.types("2");
    s.key(Key::Enter, PLAIN);
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([0])", "Picked([1])"]);
}

/// Who answers the last one first is asked for those before it, and what one skips by hand counts as looked at.
#[test]
fn the_ones_before_it_open_too_and_one_that_is_skipped_does_not() {
    let mut s = asks_three();
    hit(&mut s, ".over-card .ask-line", 1);
    s.run(300.0);
    s.window.nova.focus_box();
    s.run(48.0);
    s.types("1");
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
    assert_eq!(open(&s), "Which library?");
    s.press(".over-card [data-does=\"skip\"]");
    s.run(400.0);
    s.window.nova.focus_box();
    s.run(48.0);
    assert_eq!(open(&s), "Who may change a day?");
    s.types("2");
    s.key(Key::Enter, PLAIN);
    assert_eq!(all_heard(&mut s), ["Deny", "Picked([1])", "Picked([0])"]);
    // Nobody forbade anything, so nothing says so.
    let says = s.text();
    assert!(says.contains("Which library? Skipped") && !says.contains("Not allowed"), "{says}");
}

/// Before Enter one reads which of them the words are for, in the empty box and beside what one types, and it is always the one that
/// is open.
#[test]
fn the_box_says_which_of_them_its_words_answer() {
    let mut s = asks_three();
    let hint = |s: &Screen| s.window.ui.attr(s.one(".box .field"), "placeholder").unwrap().text().unwrap().to_string();
    let says = |s: &Screen| s.each(".is-answer").join("");
    assert_eq!((hint(&s).trim(), says(&s).as_str()), ("Your answer to \"Which library?\"", ""));
    hit(&mut s, ".over-card .ask-line", 1);
    s.run(300.0);
    assert_eq!(hint(&s).trim(), "Your answer to \"From when on?\"");
    s.window.nova.focus_box();
    s.run(48.0);
    s.types("After Easter");
    s.run(100.0);
    assert_eq!(says(&s), "Your answer to \"From when on?\"");
    hit(&mut s, ".over-card .ask-line", 1);
    s.run(300.0);
    assert_eq!(says(&s), "Your answer to \"Who may change a day?\"", "another one is open now");
    s.window.nova.focus_box();
    s.run(48.0);
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
    // It is taken, and nothing goes out before the others were looked at (#747).
    assert_eq!(
        (lines(&s)[1].as_str(), s.window.nova.desk.questions(thing(&s)).len()),
        ("Who may change a day?: After Easter", 3)
    );
    assert_eq!(hint(&s).trim(), "Your answer to \"From when on?\"");
}

/// Over the box while its agent works on, the words in it are for the agent and answer nothing, and it says nothing else.
#[test]
fn the_box_under_a_card_that_waits_is_as_always() {
    let mut s = works_on();
    s.types("And the prices");
    s.run(100.0);
    assert!(s.each(".is-answer").is_empty());
}

/// One looks something up in another tab, or Nova starts again, and all of it is still there.
#[test]
fn what_was_given_to_them_stays_until_it_is_sent() {
    let mut s = asks_three();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(".ask-body.is-open .ask-own");
    s.types("The two of us");
    let was = |s: &Screen| (open(s), lines(s), s.typed(".ask-body.is-open .ask-own").to_owned());
    let had = was(&s);
    assert_eq!((had.0.as_str(), had.2.as_str()), ("Who may change a day?", "The two of us"));
    let talk = thing(&s);
    s.key(Key::Char('t'), WITH);
    s.run(300.0);
    assert!(s.all(OVER).is_empty(), "another tab is in front");
    s.window.nova.act(|d| d.go_to(talk, None));
    stands(&mut s);
    assert_eq!(was(&s), had, "in another tab");
    let mut s = s.again();
    stands(&mut s);
    assert_eq!(was(&s), had, "after a new start");
    s.press(SEND);
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Words(\"The two of us\")", "Deny"]);
}

/// Answered on the phone or in another window, that one goes from the card, and the others keep what was given to them.
#[test]
fn one_that_is_answered_elsewhere_goes_from_the_card() {
    let mut s = asks_three();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    let talk = thing(&s);
    let second = s.window.nova.desk.questions(talk)[1].id;
    s.window.nova.act(|d| d.answer(talk, second, Answer::Picked(vec![0])));
    s.until("two are left", |s| s.window.nova.desk.questions(talk).len() == 2);
    s.run(400.0);
    assert_eq!((open(&s), lines(&s)), ("From when on?".into(), vec!["Which library?: date-fns".into()]));
    assert_eq!(s.says(".over-card .ask-title"), "2 questions");
}

/// The first of them was answered on the phone, and Nova starts again before anybody touches the card. What was filled in for the
/// others stood under that first one, and was gone.
#[test]
fn what_was_given_stays_when_one_is_answered_elsewhere_and_nova_starts_again() {
    let mut s = asks_three();
    hit(&mut s, ".ask-body.is-open .ask-one", 0);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    let talk = thing(&s);
    let first = s.window.nova.desk.questions(talk)[0].id;
    s.window.nova.act(|d| d.answer(talk, first, Answer::Picked(vec![0])));
    s.until("two are left", |s| s.window.nova.desk.questions(talk).len() == 2);
    let mut s = s.again();
    s.until("they stand there", |s| s.window.nova.desk.questions(thing(s)).len() == 2);
    stands(&mut s);
    assert_eq!((open(&s), lines(&s)), ("From when on?".into(), vec!["Who may change a day?: Only me".into()]));
    s.press(SEND);
    assert_eq!(all_heard(&mut s), ["Picked([0])", "Picked([1])", "Deny"]);
    // Nothing of it is kept for ever.
    assert!(
        asked_ids(&s).iter().all(|it| s.window.nova.desk.in_cards(talk, nova_model::ItemId(it.0)).next().is_none())
    );
}

/// Two questions or more, and somebody types an answer of their own to the second one.
fn types_to_the_second(more: &[&str]) -> Screen {
    types_after("Which library? temporal, date-fns", more)
}

fn types_after(first: &str, more: &[&str]) -> Screen {
    let two = format!("also {first}\nalso Who may change a day? Everybody, Only me");
    let mut s = agent(&format!("{}\nsay Good.\nhold", [&[&*two], more].concat().join("\n")), &[]);
    s.until("the questions", |s| s.window.nova.desk.questions(thing(s)).len() == 2 + more.len());
    stands(&mut s);
    hit(&mut s, ".ask-line", 0);
    s.press(".ask-body.is-open .ask-own");
    s.types("The two of us");
    s
}

/// This one is answered on another of their computers.
fn is_answered(s: &mut Screen, nth: usize) {
    let talk = thing(s);
    let id = s.window.nova.desk.questions(talk)[nth].id;
    s.window.nova.act(|d| d.answer(talk, id, Answer::Picked(vec![0])));
}

/// The card is drawn anew for that, once. If nothing else draws it again, who types goes on typing all the same.
#[test]
fn who_types_an_answer_keeps_the_keyboard_when_another_question_goes() {
    // Of three the second one takes the place of the first, and the last one its own.
    for more in [vec![], vec!["also Which colour? Red, Blue"]] {
        let mut s = types_to_the_second(&more);
        s.window.nova.by_itself();
        is_answered(&mut s, 0);
        s.run(600.0);
        assert_eq!((open(&s), lines(&s).len()), ("Who may change a day?".into(), more.len()));
        s.types(" and Bo");
        assert_eq!(s.typed(".ask-body.is-open .ask-own"), "The two of us and Bo", "{more:?}");
    }
}

/// The very question that somebody types an answer to is answered elsewhere. What they type next is no answer to another one.
#[test]
fn who_types_an_answer_to_a_question_that_goes_answers_no_other_one() {
    let mut s = types_to_the_second(&["also Which colour? Red, Blue"]);
    s.window.nova.by_itself();
    is_answered(&mut s, 1);
    s.run(600.0);
    assert_eq!((open(&s), lines(&s).len()), ("Which library?".into(), 1));
    s.types(" and Bo");
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "");
}

/// As a keyboard does it: the key first, and its letter when nothing took that.
fn writes(s: &mut Screen, words: &str) {
    for letter in words.chars() {
        let key = if letter == ' ' { Key::Space } else { Key::Char(letter) };
        if !s.takes_key(key, PLAIN) {
            s.types(&letter.to_string());
        }
    }
}

/// Found by a reader. A letter that nothing takes goes to the first field that Nova finds. That was the next question, when it
/// is one that is answered in words, and else the box, whose words answer that question too.
#[test]
fn who_types_on_to_a_question_that_went_writes_in_no_other_field() {
    for (first, field) in
        [("What is it called?", ".ask-body.is-open .ask-words"), ("Which library? temporal, date-fns", ".box .field")]
    {
        let mut s = types_after(first, &["also Which colour? Red, Blue"]);
        is_answered(&mut s, 1);
        s.run(200.0);
        assert_eq!((open(&s), lines(&s).len()), (first.split_inclusive('?').next().unwrap().into(), 1));
        writes(&mut s, " and 2 more");
        assert_eq!([field, ".box .field"].map(|it| s.typed(it).to_owned()), ["", ""], "{first}");
        // After a pause they begin something new, and that goes where it always goes.
        s.run(1500.0);
        writes(&mut s, "Easter");
        assert_eq!(s.typed(field), "Easter", "{first}");
    }
}

/// Only one is left, and something was filled in for it already. So it stays on its card with that, and becomes no other question.
#[test]
fn the_last_one_of_several_keeps_what_was_given_to_it() {
    let mut s = types_to_the_second(&[]);
    let talk = thing(&s);
    is_answered(&mut s, 0);
    s.until("one is left", |s| s.window.nova.desk.questions(talk).len() == 1);
    s.run(600.0);
    let is = |s: &Screen| (open(s), s.each(".over-card .ask-own").len(), s.all(".question").len());
    assert_eq!(is(&s), ("Who may change a day?".into(), 1, 0));
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "The two of us");
    s.types(" and Bo");
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "The two of us and Bo", "the keyboard stays in it");
    let mut s = s.again();
    stands(&mut s);
    assert_eq!(is(&s), ("Who may change a day?".into(), 1, 0), "after a new start");
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "The two of us and Bo");
    s.press(SEND);
    assert_eq!(all_heard(&mut s), ["Picked([0])", "Words(\"The two of us and Bo\")"]);
}

/// What gives a right stays a card of its own. It waits behind them, and one sees that there is more.
#[test]
fn a_right_is_never_one_of_several() {
    let mut s = with_agent("also Which one? Left, Right\nalso How many? One, Two\nask rm -r old\nsay Good.\nhold", &[]);
    s.asks_first();
    s.say("Easter");
    s.until("all three", |s| s.window.nova.desk.questions(thing(s)).len() == 3);
    stands(&mut s);
    let says = [".ask-title", ".ask-more"].map(|it| s.says(&format!(".over-card {it}")));
    assert_eq!(says, ["2 questions", "1 more"]);
    assert!(!s.says(OVER).contains("rm -r old"));
    // Put aside all of it waits in one line, the right too, and nothing of it is a no.
    s.press(MINIMIZE);
    s.run(400.0);
    assert_eq!((s.says(".aside-line"), s.window.nova.desk.questions(thing(&s)).len()), ("3 questions".into(), 3));
    s.press(".aside-line");
    stands(&mut s);
    s.press(SEND);
    s.until("the right", |s| s.says(".question").contains("rm -r old"));
    s.run(400.0);
    assert!(s.all(".over-card").is_empty() && !s.all(".question .pill.main").is_empty());
}

/// All that can be said over the box while a card stands there: what it does now, until when it waits, and that its computer is
/// away.
fn beside_a_line() -> [(&'static str, &'static str, Screen); 3] {
    let mut all =
        [("work", ".talk-now", works_on()), ("plan", ".talk-now", plan_waits()), ("away", ".talk-relay", away())];
    all.iter_mut().for_each(|it| stands(&mut it.2));
    all
}

/// The line is read whole over the card, the card stands on the box, some of the talk is left over both, and the way to stop the
/// agent is where it always is.
#[test]
fn it_stands_together_with_every_line_over_the_box() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 700.0)] {
        for (name, line, mut s) in beside_a_line() {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(600.0);
            let what = format!("{name}, {wide} by {high}");
            let [talk, says, card, send, around, stop] =
                [".talk-scroll", line, OVER, SEND, ".box", ".box .send"].map(|it| s.rect(s.one(it)));
            let ends = |it: [f32; 4]| it[1] + it[3];
            assert!(
                ends(says) <= card[1] && ends(card) <= around[1] && ends(send) <= ends(card),
                "{what}: {says:?} {card:?}"
            );
            assert!(says[1] - talk[1] >= 80.0, "{what}: of the talk {} is left", says[1] - talk[1]);
            assert!(stop[1] >= around[1] && ends(stop) <= high, "{what}: {stop:?}");
            if name != "away" {
                assert_eq!(s.all(".box .send.stops").len(), 1, "{what}: it can be stopped");
            }
        }
    }
}

/// Each card stands on its own box, as wide as that and near it, and what one does with one of them changes nothing at the other.
#[test]
fn each_card_belongs_to_its_own_box() {
    for (name, mut s) in [("two sessions", two_beside()), ("who helps it", helper_beside())] {
        s.until("both ask", |s| s.all(OVER).len() == 2);
        s.run(600.0);
        let near = |s: &mut Screen| {
            for card in s.all(OVER) {
                let talk = s.window.ui.closest(card, ".talk").unwrap();
                let around = s.part(talk, ".box");
                let [is, around] = [card, around].map(|it| s.rect(it));
                let by = [is[0] - around[0], around[0] + around[2] - is[0] - is[2], around[1] - is[1] - is[3]];
                assert!(by[..2].iter().all(|it| (0.0..=16.0).contains(it)), "{name}: {is:?} at {around:?}");
                assert!((4.0..=14.0).contains(&by[2]), "{name}: {is:?} over {around:?}");
            }
        };
        near(&mut s);
        let says = |s: &Screen| s.each(".over-card .ask-line .ask-is");
        let had = (says(&s), s.each(".over-card .ask-title"));
        assert_ne!(had.1[0], had.1[1], "{name}");
        let [first, second] = [0, 1].map(|n| s.all(OVER)[n]);
        let one = s.window.ui.query_all_in(second, ".ask-body.is-open .ask-one").unwrap()[1];
        s.press_with(one, stencil_ui::PointerButton::Primary);
        s.run(500.0);
        near(&mut s);
        let open = |s: &Screen, card| s.window.ui.text_content(s.part(card, ".ask-body.is-open .ask-asks"));
        assert_eq!(open(&s, first), "Which boxes?", "{name}: the other one stays");
        assert_ne!(open(&s, second), "Which paper?", "{name}");
        let send = s.part(second, SEND);
        s.press_with(send, stencil_ui::PointerButton::Primary);
        s.until("one is sent", |s| s.all(".over-card:not(.card-goes)").len() == 1);
        s.run(500.0);
        assert_eq!(s.each(".over-card .ask-title"), ["Before I begin"], "{name}");
    }
}

/// `NOVA_PICTURES=<folder>`: as it comes, after two answers, with words in the box, and one more that waits behind it.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_several_questions() {
    for ground in [Ground::Black, Ground::Night] {
        for (wide, high) in [(860.0, 900.0), (400.0, 860.0), (1440.0, 900.0), (480.0, 700.0)] {
            let name = format!("several-{}-{wide}x{high}", ground.key());
            let mut s = asks_three();
            s.window.nova.act(|d| d.set("frame", ground.key()));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(900.0);
            s.shot(&format!("{name}-0-asks"));
            hit(&mut s, ".ask-body.is-open .ask-one", 1);
            s.over_nothing();
            s.run(900.0);
            s.shot(&format!("{name}-1-second"));
            s.window.nova.focus_box();
            s.run(48.0);
            s.types("Only the two of us");
            s.run(300.0);
            s.shot(&format!("{name}-2-words-in-the-box"));
        }
    }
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

mod read;
