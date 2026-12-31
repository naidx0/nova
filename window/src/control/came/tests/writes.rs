//! The box in which one writes a letter, with a real mailbox program and a server that only pretends.

use super::*;
use crate::gives::files_tests::{comes, drops};
use nova_mcp::pretend_post::PostOffice;
use nova_model::servers::Reach;
use std::fs;

fn ctrl() -> Modifiers {
    Modifiers { primary: true, ..Modifiers::default() }
}

const PROOF: &str = "Message-ID: <proof@example.com>\r\nFrom: Ada Byron <ada@example.com>\r\nTo: me@example.com, Bo Ek <bo@example.com>\r\nCc: Cleo Marsh <cleo@example.com>\r\nSubject: The proof\r\n\r\nHello,\r\n\r\nhere is the proof of the spring list. The plums stand on page four now.\r\n\r\nAda\r\n";
const LUNCH: &str = "Message-ID: <lunch@example.com>\r\nFrom: Dan Oduya <dan@example.com>\r\nTo: me@example.com\r\nSubject: Lunch on Friday\r\n\r\nAt noon by the river? I bring the bread.\r\n";
/// With a file in it.
const LEASE: &str = "Message-ID: <lease@example.com>\r\nFrom: Bo Ek <bo@example.com>\r\nTo: me@example.com\r\nSubject: The lease\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nIt is signed. The barn is ours until autumn.\r\n--x\r\nContent-Type: text/plain; name=\"lease.txt\"\r\nContent-Disposition: attachment; filename=\"lease.txt\"\r\n\r\nThe barn, from May to October.\r\n--x--\r\n";

/// A window with this mailbox, and a session.
fn with(letters: &[&str]) -> (PostOffice, Screen) {
    let post = PostOffice::open("abcd", letters).unwrap();
    let mut s = Screen::with(|data| fs::write(data.join("kept-keys"), "{}").unwrap());
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else { panic!() };
    let server = serde_json::json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
    s.window.nova.act(|d| d.add_server(&server, true));
    opens(&mut s);
    s.until("the letters", |s| s.all(".mail-one").len() == letters.len());
    s.run(300.0);
    (post, s)
}

fn value(s: &Screen, what: &str) -> String {
    s.window.ui.input_value(s.one(what)).to_owned()
}

/// What the lines of the sent letter say, those of its head.
fn head(letter: &str, name: &str) -> String {
    let line = letter.lines().find(|it| it.to_lowercase().starts_with(&format!("{}:", name.to_lowercase())));
    line.map(|it| it.split_once(':').unwrap().1.trim().to_owned()).unwrap_or_default()
}

fn went(s: &mut Screen, post: &PostOffice) -> String {
    s.until("it went", |s| s.says(".letter-goes").contains("Sent"));
    let all = post.sent();
    assert_eq!(all.len(), 1, "{all:?}");
    all[0].clone()
}

#[test]
fn a_letter_is_answered_from_the_keyboard_and_goes_after_a_moment() {
    let (post, mut s) = with(&[PROOF, LUNCH]);
    let row = row_of(&s, "The proof");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.says(".mail-open").contains("page four"));
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("ada@example.com"));
    assert_eq!(value(&s, "#letter-subject"), "Re: The proof");
    s.types("Page four is right.");
    // Enter alone is a line, and sends nothing.
    plain(&mut s, Key::Enter);
    s.types("Thank you.");
    plain(&mut s, Key::Enter);
    s.run(300.0);
    assert!(s.all(".letter-goes").is_empty());
    s.key(Key::Enter, ctrl());
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    assert!(s.all(".letter").is_empty(), "its box is over");
    assert!(post.sent().is_empty());
    // One goes on to the next letter, and can still take it back.
    let row = row_of(&s, "Lunch on Friday");
    s.press_with(row, PointerButton::Primary);
    s.until("the next one", |s| s.says(".mail-open").contains("by the river"));
    assert!(s.says(".letter-goes").contains("Undo"));
    let letter = went(&mut s, &post);
    assert!(letter.contains("Page four is right.") && letter.contains("Thank you."), "{letter}");
    assert_eq!(head(&letter, "In-Reply-To"), "<proof@example.com>");
    s.until("nobody says it for ever", |s| s.all(".letter-goes").is_empty());
}

#[test]
fn an_answer_to_all_names_each_of_them_and_undo_brings_the_box_back() {
    let (post, mut s) = with(&[PROOF]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("page four"));
    plain(&mut s, Key::Char('a'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("bo@example.com"));
    assert_eq!(value(&s, "#letter-to"), "Ada Byron <ada@example.com>, Bo Ek <bo@example.com>");
    assert_eq!(value(&s, "#letter-cc"), "Cleo Marsh <cleo@example.com>");
    s.types("Dear all");
    s.press("[data-does=send-letter]");
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    plain(&mut s, Key::Char('z'));
    s.until("it is back", |s| !s.all("#letter-text").is_empty());
    assert_eq!(value(&s, "#letter-text"), "Dear all");
    assert!(s.all(".letter-goes").is_empty() && post.sent().is_empty());
    s.press("[data-does=throw-letter]");
    s.until("nobody wants it", |s| s.all(".letter").is_empty());
}

#[test]
fn a_letter_goes_on_with_its_file_and_one_that_is_dropped_goes_along() {
    let (post, mut s) = with(&[LEASE]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("until autumn"));
    plain(&mut s, Key::Char('f'));
    s.until("its file", |s| s.says(".letter-file").contains("lease.txt"));
    assert_eq!(value(&s, "#letter-subject"), "Fwd: The lease");
    let text = value(&s, "#letter-text");
    assert!(text.contains("From: Bo Ek <bo@example.com>") && text.contains("The barn is ours"), "{text}");
    let file = s.folder().join("prices.csv");
    fs::write(&file, "plums;2\n").unwrap();
    let on = s.one(".letter");
    let at = s.middle(on);
    comes(&mut s, at, 1);
    assert_eq!(s.all(".letter.takes").len(), 1, "it says that it takes it");
    drops(&mut s, at, &[&file]);
    s.until("both", |s| s.all(".letter-file").len() == 2);
    assert!(s.says(".letter-file").contains("8 bytes"), "{}", s.says(".letter-file"));
    s.press("#letter-to");
    s.types("dan@example.com");
    s.key(Key::Enter, ctrl());
    let letter = went(&mut s, &post);
    for part in ["lease.txt", "prices.csv", "The barn is ours"] {
        assert!(letter.contains(part), "{part}: {letter}");
    }
    assert!(letter.contains("dan@example.com"));
}

#[test]
fn a_new_letter_finds_whom_one_knows_and_is_still_there_after_a_restart() {
    let (post, mut s) = with(&[PROOF, LUNCH]);
    plain(&mut s, Key::Char('c'));
    s.until("a box", |s| !s.all(".letter").is_empty());
    s.until("the keys are where one says to whom", |s| s.window.ui.focused() == Some(s.one("#letter-to")));
    s.types("by");
    s.until("a name", |s| s.says(".letter-name").contains("Ada Byron"));
    plain(&mut s, Key::Enter);
    assert_eq!(value(&s, "#letter-to"), "Ada Byron <ada@example.com>, ");
    s.types("da");
    s.until("another one", |s| s.says(".letter-name").contains("Dan Oduya"));
    assert!(!s.says(".letter-name").contains("Ada Byron"), "who is in it already is not named again");
    let all = s.all(".letter-name");
    s.press_with(all[0], PointerButton::Primary);
    s.run(100.0);
    assert_eq!(value(&s, "#letter-to"), "Ada Byron <ada@example.com>, Dan Oduya <dan@example.com>, ");
    s.press("#letter-subject");
    s.types("The boxes");
    s.press("#letter-text");
    s.types("Forty of them came today.");
    s.until("it is kept", |s| {
        let it = Brain::open(&s.folder().join("brain.db")).unwrap();
        it.wrote().unwrap().iter().any(|it| it.says.text.ends_with("today.") && it.says.to.len() == 2)
    });
    plain(&mut s, Key::Escape);
    s.until("it lies in the list", |s| s.says(".letter-row").contains("The boxes"));
    assert!(s.says(".letter-row").contains("Draft") && s.all(".letter").is_empty());
    // Another window finds it there.
    let mut s = s.again();
    opens(&mut s);
    s.until("the draft", |s| s.says(".letter-row").contains("The boxes"));
    s.press(".letter-row");
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    assert_eq!(value(&s, "#letter-text"), "Forty of them came today.");
    assert!(post.sent().is_empty(), "and nothing went by itself");
}

#[test]
fn without_a_name_nothing_goes_and_a_refused_one_comes_back_with_the_reason() {
    let (post, mut s) = with(&[LUNCH]);
    post.refuses("nobody@example.com");
    s.press("#new-letter");
    s.until("a box", |s| !s.all(".letter").is_empty());
    s.press("#letter-text");
    s.types("Is somebody there?");
    s.key(Key::Enter, ctrl());
    s.run(300.0);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("to whom")), "{:?}", s.window.nova.note());
    assert!(s.all(".letter-goes").is_empty() && !s.all(".letter").is_empty());
    s.press("#letter-to");
    s.types("nobody@example.com");
    s.key(Key::Enter, ctrl());
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    s.until("it did not go", |s| s.says(".letter-goes, .letter-row").contains("Not sent"));
    assert_eq!(post.sent().len(), 0);
    s.press(".letter-row");
    s.until("why", |s| s.says(".letter-wrong").contains("nobody@example.com"));
}
