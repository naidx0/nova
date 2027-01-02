//! What a reader tried who did not build it (#747): does Enter answer something that the person did not mean?

use super::*;

fn asks(all: &str) -> Screen {
    let many = all.lines().count();
    let mut s = agent(&format!("say I need to know a few things.\n{all}\nsay Good.\nhold"), &[]);
    s.until("the questions", |s| s.window.nova.desk.questions(thing(s)).len() == many);
    stands(&mut s);
    s
}

fn says(s: &mut Screen, words: &str) {
    s.types(words);
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
}

/// Two answers can be called the same and mean two things. The number says which.
#[test]
fn a_number_means_the_answer_that_stands_there_also_when_two_are_called_the_same() {
    let mut s = asks("also Where does it go? Yes: in the shop, Yes: on the phone\nalso Today? Yes, No");
    says(&mut s, "2");
    says(&mut s, "1");
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([0])"]);
}

/// Enter once more by habit, or held down, answers nothing and sends nothing.
#[test]
fn enter_in_the_empty_box_answers_nothing() {
    let mut s = asks_three();
    s.types("2");
    for _ in 0..4 {
        s.key(Key::Enter, PLAIN);
        s.run(60.0);
    }
    s.run(400.0);
    assert_eq!(open(&s), "Who may change a day?");
    assert_eq!(lines(&s), ["Which library?: date-fns", "From when on?: Not answered"]);
    assert_eq!(s.window.nova.desk.questions(thing(&s)).len(), 3);
}

/// All of it as fast as keys can come, without a picture between them.
#[test]
fn three_answers_in_one_moment_are_each_for_their_own_question() {
    let mut s = asks_three();
    for it in ["2", "1", "2"] {
        s.types(it);
        s.key(Key::Enter, PLAIN);
    }
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([0])", "Picked([1])"]);
}

/// What was answered in the box and is not sent yet is there in the next Nova, and nothing went off alone.
#[test]
fn escape_and_a_look_at_another_session_send_nothing() {
    let mut s = asks_three();
    says(&mut s, "2");
    let talk = thing(&s);
    for _ in 0..3 {
        s.key(Key::Escape, PLAIN);
        s.run(200.0);
    }
    assert!(s.window.nova.desk.paper(talk).works && s.window.nova.desk.questions(talk).len() == 3);
    s.key(Key::Char('t'), WITH);
    s.run(600.0);
    assert_ne!(s.window.nova.here(), Some(talk));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    s.run(900.0);
    assert_eq!(s.window.nova.desk.questions(talk).len(), 3);
    assert_eq!((open(&s), lines(&s)[0].clone()), ("Who may change a day?".into(), "Which library?: date-fns".into()));
}

/// The same with a press on it.
#[test]
fn a_press_means_the_answer_that_stands_there_also_when_two_are_called_the_same() {
    let mut s = asks("also Where does it go? Yes: in the shop, Yes: on the phone\nalso Today? Yes, No");
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.run(400.0);
    s.window.nova.focus_box();
    s.run(48.0);
    if open(&s) != "Today?" {
        hit(&mut s, ".over-card .ask-line", 0);
        s.window.nova.focus_box();
        s.run(48.0);
    }
    says(&mut s, "1");
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([0])"]);
}

/// The first is answered here and not sent, and the other one is answered on the phone meanwhile: the first is not lost, and
/// one sees that it still waits.
#[test]
fn what_was_answered_here_goes_when_the_last_one_is_answered_elsewhere() {
    let mut s = asks("also Which library? temporal, date-fns\nalso Today? Yes, No");
    says(&mut s, "2");
    let talk = thing(&s);
    let last = asked_ids(&s)[1];
    s.window.nova.act(|d| d.answer(talk, last, Answer::Picked(vec![0])));
    s.run(1500.0);
    assert!(s.text().contains("Which library?"));
    if !s.window.nova.desk.questions(talk).is_empty() {
        s.window.nova.focus_box();
        s.run(48.0);
        says(&mut s, "2");
    }
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([0])"]);
}

/// One has typed the answer to the open one, and in that moment it is answered on the phone. What stands in the box was not
/// written for the next one.
#[test]
fn what_was_typed_for_one_question_does_not_answer_the_next() {
    let mut s = asks_three();
    says(&mut s, "2");
    assert_eq!(open(&s), "Who may change a day?");
    s.types("1");
    let talk = thing(&s);
    let second = asked_ids(&s)[1];
    s.window.nova.act(|d| d.answer(talk, second, Answer::Picked(vec![1])));
    s.until("the other one is known here", |s| s.window.nova.desk.questions(talk).len() == 2);
    s.run(100.0);
    s.key(Key::Enter, PLAIN);
    s.run(900.0);
    assert_eq!(s.window.nova.desk.questions(talk).len(), 2, "{:?}", heard(&s));
}

/// Also when only one is left, which stands on the edge of the box then. Once the box was cleared, its words are for that one.
#[test]
fn what_was_typed_for_one_question_does_not_answer_the_only_one_that_is_left() {
    let mut s = asks("also Which library? temporal, date-fns\nalso Today? Yes, No");
    says(&mut s, "2");
    assert_eq!(open(&s), "Today?");
    s.types("1");
    let (talk, last) = (thing(&s), asked_ids(&s)[1]);
    s.window.nova.act(|d| d.answer(talk, last, Answer::Picked(vec![1])));
    s.until("the other one is known here", |s| s.window.nova.desk.questions(talk).len() == 1);
    s.run(100.0);
    s.key(Key::Enter, PLAIN);
    s.run(900.0);
    assert_eq!(s.window.nova.desk.questions(talk).len(), 1, "{:?}", heard(&s));
    s.backspace();
    s.run(100.0);
    says(&mut s, "2");
    assert_eq!(all_heard(&mut s), ["Picked([1])", "Picked([1])"]);
}
