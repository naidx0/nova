//! The box in which one writes a letter, with a real mailbox program and a server that only pretends.

use super::*;
use crate::gives::files_tests::{comes, drops};
use nova_mcp::pretend_post::PostOffice;
use nova_model::servers::Reach;
use std::fs;
use stencil_ui::{InputEvent, Physical, Pointer};

fn ctrl() -> Modifiers {
    Modifiers { primary: true, ..Modifiers::default() }
}

/// As a person sends it: they see the letter first. A press in the first half second after it came into the box is for the one
/// before, and how much of that second passes while a test waits for the mailbox is another one on every computer.
fn sends(s: &mut Screen) {
    s.run(600.0);
    s.key(Key::Enter, ctrl());
}

const PROOF: &str = "Message-ID: <proof@example.com>\nFrom: Ada Byron <ada@example.com>\nTo: me@example.com, Bo Ek <bo@example.com>\nCc: Cleo Marsh <cleo@example.com>\nSubject: The proof\n\nHello,\n\nhere is the proof of the spring list. The plums stand on page four now.\n\nAda\n";
const LUNCH: &str = "Message-ID: <lunch@example.com>\nFrom: Dan Oduya <dan@example.com>\nTo: me@example.com\nSubject: Lunch on Friday\n\nAt noon by the river? I bring the bread.\n";
/// Its answers go to all who read along, and not to who wrote it.
const LADDERS: &str = "Message-ID: <ladders@example.com>\nFrom: Ada Byron <ada@example.com>\nReply-To: The orchard <orchard@example.com>\nTo: me@example.com\nSubject: Who has ladders?\n\nWe need two more on Saturday. Who has one that is three metres high?\n";
/// With a file in it.
const LEASE: &str = "Message-ID: <lease@example.com>\nFrom: Bo Ek <bo@example.com>\nTo: me@example.com\nSubject: The lease\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"x\"\n\n--x\nContent-Type: text/plain\n\nIt is signed. The barn is ours until autumn.\n--x\nContent-Type: text/plain; name=\"lease.txt\"\nContent-Disposition: attachment; filename=\"lease.txt\"\n\nThe barn, from May to October.\n--x--\n";

/// A window with this mailbox, and a session.
fn with(letters: &[&str]) -> (PostOffice, Screen) {
    with_all(letters, false)
}

/// `all`: one looks at Everything, where also stands what no person wrote.
fn with_all(letters: &[&str], all: bool) -> (PostOffice, Screen) {
    let post = PostOffice::open("abcd", letters).unwrap();
    let mut s = Screen::with(|data| fs::write(data.join("kept-keys"), "{}").unwrap());
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else {
        panic!()
    };
    let server = serde_json::json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
    s.window.nova.act(|d| d.add_server(&server, true));
    opens(&mut s);
    if all {
        s.press("#way-everything");
    }
    // The first look at a mailbox shows them as questions, until all of it was read.
    s.until("the letters", |s| {
        s.window.nova.desk.came().talks().count() == letters.len() && s.all(".mail-one").len() == letters.len()
    });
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

/// What stands in it, past the way in which it is packed.
fn words(letter: &str) -> String {
    use base64::Engine as _;
    let plain = |it: &str| !it.is_empty() && it.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b));
    let lines: Vec<_> = letter.lines().collect();
    let packed = lines.split(|it| !plain(it)).map(|it| it.concat());
    let read = packed.filter_map(|it| base64::engine::general_purpose::STANDARD.decode(it).ok());
    read.map(|it| String::from_utf8_lossy(&it).into_owned()).collect()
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
    assert_eq!(s.each(".mail-one .mail-title").len(), 2, "one that is read stands there once");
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
    sends(&mut s);
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    assert!(s.all(".letter").is_empty(), "its box is over");
    assert!(post.sent().is_empty());
    // One goes on to the next letter, and can still take it back.
    let row = row_of(&s, "Lunch on Friday");
    s.press_with(row, PointerButton::Primary);
    s.until("the next one", |s| s.says(".mail-open").contains("by the river"));
    assert!(s.says(".letter-goes").contains("Undo"));
    s.until("it says how long that is so", |s| s.says(".letter-goes").contains("Goes in 5 s"));
    let letter = went(&mut s, &post);
    let said = words(&letter);
    assert!(said.contains("Page four is right.") && said.contains("Thank you."), "{said}");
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

/// A bank, whose address nobody reads, and a service that wrote from such a one and takes the answers at another.
const CODE: &str = "Message-ID: <code@example.com>\nFrom: Harbour Bank <no-reply@bank.example.com>\nTo: me@example.com\nSubject: Your code\n\n481 920 is your code. It works for ten minutes.\n";
const ISSUE: &str = "Message-ID: <issue@example.com>\nFrom: Bo Ek <notifications@code.example.com>\nReply-To: The fence <answers+7@code.example.com>\nTo: me@example.com\nSubject: The fence falls over\n\nIt did so again in the night.\n";

#[test]
fn under_a_letter_stands_only_what_does_something() {
    let (_post, mut s) = with_all(&[PROOF, LUNCH, CODE, ISSUE], true);
    let reads = |s: &mut Screen, title: &str, words: &str| {
        let row = row_of(s, title);
        s.press_with(row, PointerButton::Primary);
        s.until("its words", |s| s.says(".mail-open").contains(words));
        s.run(300.0);
        s.each(".letter-ways .act")
    };
    assert_eq!(reads(&mut s, "The proof", "page four"), ["AnswerR", "Answer allA", "ForwardF"]);
    assert_eq!(reads(&mut s, "The fence", "in the night"), ["AnswerR", "ForwardF"], "it takes answers elsewhere");
    assert_eq!(reads(&mut s, "Lunch on Friday", "by the river"), ["AnswerR", "ForwardF"], "nobody else got it");
    // The key for all is one for the only one there is.
    plain(&mut s, Key::Char('a'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("dan@example.com"));
    assert!(!s.all(".letter[aria-label=\"Your answer\"]").is_empty(), "it is no answer to all");
    plain(&mut s, Key::Escape);
    s.run(300.0);
    // Nobody reads an answer to a bank. What one can still do with it stands behind the dots.
    assert!(reads(&mut s, "Your code", "481 920").is_empty(), "{}", s.says(".letter-ways"));
    for key in ['r', 'a'] {
        plain(&mut s, Key::Char(key));
        s.run(300.0);
        assert!(s.all(".letter").is_empty(), "{key}");
        assert_eq!(s.window.nova.notes.pop().as_deref(), Some("Nobody reads an answer to this"), "it says why");
    }
    presses(&mut s, ".mail-bar [data-does=\"more\"]");
    s.run(300.0);
    s.choose("ForwardF");
    s.until("it goes on", |s| !s.all("#letter-subject").is_empty() && value(s, "#letter-subject") == "Fwd: Your code");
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
    sends(&mut s);
    let letter = went(&mut s, &post);
    for part in ["lease.txt", "prices.csv"] {
        assert!(letter.contains(part), "{part}: {letter}");
    }
    let said = words(&letter);
    for part in ["The barn is ours", "from May to October", "plums;2"] {
        assert!(said.contains(part), "{part}: {said}");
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
    // From field to field without the pointer.
    plain(&mut s, Key::Tab);
    s.types("The boxes");
    plain(&mut s, Key::Tab);
    s.types("Forty of them came today.");
    assert_eq!(value(&s, "#letter-subject"), "The boxes");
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
fn a_whole_address_stays_as_one_typed_it_also_when_a_known_one_begins_like_it() {
    let (_post, mut s) = with(&[PROOF]);
    let begins = |s: &mut Screen| {
        s.press("#new-letter");
        s.until("a box", |s| !s.all("#letter-to").is_empty());
        s.press("#letter-to");
    };
    begins(&mut s);
    for key in [Key::Tab, Key::Enter] {
        s.types("ada@example.co");
        s.until("the known one", |s| s.says(".letter-names").contains("Ada Byron"));
        plain(&mut s, key);
        s.run(300.0);
        assert_eq!(value(&s, "#letter-to"), "ada@example.co");
        assert_eq!(s.window.ui.focused(), Some(s.one("#letter-subject")), "one goes on to the next field");
        s.press("[data-does=throw-letter]");
        s.until("nobody wants it", |s| s.all(".letter").is_empty());
        begins(&mut s);
    }
    // Whoever chooses the known one with the arrow gets it.
    s.types("ada@example.co");
    s.until("the known one", |s| s.says(".letter-names").contains("Ada Byron"));
    plain(&mut s, Key::Down);
    s.run(100.0);
    plain(&mut s, Key::Enter);
    s.run(300.0);
    assert!(value(&s, "#letter-to").contains("<ada@example.com>"), "{}", value(&s, "#letter-to"));
}

#[test]
fn without_a_name_nothing_goes_and_a_refused_one_comes_back_with_the_reason() {
    let (post, mut s) = with(&[LUNCH]);
    post.refuses("nobody@example.com");
    s.press("#new-letter");
    s.until("a box", |s| !s.all(".letter").is_empty());
    s.press("#letter-text");
    s.types("Is somebody there?");
    sends(&mut s);
    s.run(300.0);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("to whom")), "{:?}", s.window.nova.note());
    assert!(s.all(".letter-goes").is_empty() && !s.all(".letter").is_empty());
    s.press("#letter-to");
    s.types("nobody@example.com");
    sends(&mut s);
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    s.until("it did not go", |s| s.says(".letter-goes, .letter-row").contains("Not sent"));
    let said = s.window.nova.note().map(str::to_owned).unwrap_or_default();
    assert!(said.contains("came back") && said.contains("nobody@example.com"), "{said}");
    assert_eq!(post.sent().len(), 0);
    s.press(".letter-row");
    s.until("why", |s| s.says(".letter-wrong").contains("nobody@example.com"));
}

#[test]
fn one_that_is_refused_is_said_also_in_a_session() {
    let (post, mut s) = with(&[LUNCH]);
    post.refuses("nobody@example.com");
    let d = &s.window.nova.desk;
    let talk = d.things().find(|it| it.is_thread() && Some(it.id) != d.nova()).unwrap().id;
    s.press("#new-letter");
    s.until("a box", |s| !s.all(".letter").is_empty());
    s.press("#letter-to");
    s.types("nobody@example.com");
    sends(&mut s);
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.run(300.0);
    assert!(s.all(".letter-goes").is_empty() && s.says(".answer").contains("The harbour is far"));
    s.until("it did not go", |s| s.window.nova.note().is_some_and(|it| it.contains("came back")));
    let said = s.window.nova.note().map(str::to_owned).unwrap_or_default();
    assert!(said.contains("nobody@example.com"), "{said}");
}

/// An answer to Bo is begun, and the same letter goes on to Dan. What stands in the box is always the letter that Send sends.
#[test]
fn the_box_shows_the_letter_that_it_sends() {
    let (post, mut s) = with(&[LEASE]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("until autumn"));
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("bo@example.com"));
    s.press("#letter-text");
    s.types("Half an answer");
    s.key(Key::Escape, Modifiers::default());
    s.until("it lies there", |s| s.says(".letter-row").contains("Half an answer"));
    plain(&mut s, Key::Char('f'));
    s.until("its file", |s| s.says(".letter-file").contains("lease.txt"));
    // For half a second after the box got this letter no press counts.
    s.run(600.0);
    s.press("#letter-to");
    s.types("dan@example.com");
    sends(&mut s);
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    s.run(300.0);
    if !s.all("#letter-to").is_empty() {
        assert!(value(&s, "#letter-to").contains("bo@example.com"), "{}", value(&s, "#letter-to"));
        assert_eq!((&*value(&s, "#letter-text"), &*value(&s, "#letter-subject")), ("Half an answer", "Re: The lease"));
    }
    let letter = went(&mut s, &post);
    assert!(letter.contains("RCPT TO:<dan@example.com>") && !letter.contains("RCPT TO:<bo@"), "{letter}");
}

/// Its answers go to another address than the one it came from. That is known only when its mailbox is there again.
#[test]
fn try_again_brings_the_address_for_its_answers_into_the_box() {
    let (post, mut s) = with(&[LADDERS]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("three metres"));
    post.goes_away(true);
    plain(&mut s, Key::Char('r'));
    s.until("whom one knows", |s| s.says(".letter-wrong").contains("does not answer"));
    assert!(value(&s, "#letter-to").contains("ada@example.com"));
    s.press("#letter-text");
    s.types("I have one.");
    post.goes_away(false);
    s.press("[data-does=again]");
    s.until("the other one", |s| s.says(".letter-elsewhere").contains("another address"));
    s.run(100.0);
    let there = (value(&s, "#letter-to"), value(&s, "#letter-text"));
    assert!(there.0.contains("orchard@example.com") && !there.0.contains("ada@example.com"), "{there:?}");
    assert_eq!(there.1, "I have one.");
}

/// What one writes stands beside the list already. Its line comes when one leaves it, so nothing moves under the pointer.
#[test]
fn what_one_begins_to_write_moves_nothing_in_the_list() {
    let (_post, mut s) = with(&[LUNCH, LEASE]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| !s.all(".mail-word").is_empty());
    s.run(300.0);
    let places = |s: &mut Screen| s.all(".mail-one").into_iter().map(|at| s.rect(at)[1]).collect::<Vec<_>>();
    let was = places(&mut s);
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && !value(s, "#letter-to").is_empty());
    s.types("Half an answer");
    s.until("it is kept", |s| s.window.nova.desk.writing().any(|it| it.is_kept()));
    s.run(900.0);
    assert_eq!((places(&mut s), s.all(".letter-row").len()), (was.clone(), 0));
    s.shot("letter-begun");
    s.press("[data-does=leave]");
    s.until("its line", |s| s.says(".letter-row").contains("Half an answer"));
    // One that had its line already keeps it.
    s.press(".letter-row");
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    s.run(300.0);
    assert_eq!(s.all(".letter-row").len(), 1);
}

#[test]
fn after_send_the_next_letter_opens_and_undo_brings_this_one_back() {
    let (_post, mut s) = with(&[LUNCH, LEASE, PROOF]);
    let order = |s: &Screen, when: &str| {
        let d = &s.window.nova.desk;
        let all: Vec<_> = d
            .came()
            .talks()
            .map(|it| format!("{} (waits {}, bulk {}, at {}, {:?}, card {:?})", it.title, it.waits, it.bulk, it.at, it.stand, it.card.and_then(|id| d.decision(id)).map(|it| it.state.clone())))
            .collect();
        eprintln!("TRACE {when}: {all:#?} drawn {:?}", s.each(".mail-one .mail-title"));
    };
    order(&s, "before the press");
    presses(&mut s, ".mail-one");
    s.until("its words", |s| !s.all(".mail-word").is_empty());
    let (first, all) = (s.says(".mail-open .mail-head"), s.each(".mail-one .mail-title"));
    order(&s, "it is open");
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && !value(s, "#letter-to").is_empty());
    order(&s, "the box is there");
    s.types("Gladly");
    order(&s, "before Send");
    sends(&mut s);
    order(&s, "after Send");
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    s.run(300.0);
    order(&s, "the next one");
    s.shot("letter-sent-next");
    assert_eq!(s.says(".mail-open .mail-head"), all[1], "the next one, and not {first}");
    assert!(s.all(".letter").is_empty() && s.all(".letter-row").is_empty());
    plain(&mut s, Key::Char('z'));
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    assert_eq!((s.says(".mail-open .mail-head"), &*value(&s, "#letter-text")), (first, "Gladly"));
}

/// #748, 5. The letter goes along as what it is and not as text, its session is called after it, and no person reads what is
/// only for the agent. What that says at the end stands at the letter, and becomes the answer with one press. It goes out with Send.
#[test]
fn what_an_agent_made_of_a_letter_stands_at_it_and_becomes_the_answer() {
    let (post, mut s) = with(&[LUNCH, PROOF]);
    let row = row_of(&s, "Lunch on Friday");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.says(".mail-open").contains("by the river"));
    s.press(".mail-side [data-does=more]");
    let all = s.all(".pop:not(.closing) .mi");
    let own = all.into_iter().find(|it| s.window.ui.text_content(*it).contains("Send with your own words")).unwrap();
    s.press_with(own, PointerButton::Primary);
    s.until("the chip", |s| s.all(".chip-letter").len() == 1);
    s.run(600.0);
    assert!(s.says(".chip-letter").contains("Lunch on Friday") && !s.says(".composer").contains("Others wrote"));
    s.shot("own-words-to-a-letter");
    s.say("say Yes, at noon by the river.");
    s.until("an answer", |s| s.says(".answer").contains("at noon by the river"));
    s.run(1_500.0);
    let names: Vec<_> = s.window.nova.desk.things().map(|it| it.name.clone()).collect();
    assert!(names.iter().any(|it| it == "Lunch on Friday"), "{names:?}");
    assert!(s.log().contains(nova_model::FROM_INBOX), "the agent knows whose words they are");
    let all = s.window.ui.text_content(s.window.ui.root());
    assert!(!all.contains("Others wrote"), "{all}");
    let tips =
        s.all("[title]").into_iter().filter_map(|it| s.window.ui.attr(it, "title")?.text().map(|it| it.to_string()));
    let tips = tips.collect::<Vec<_>>().join("\n");
    assert!(!tips.contains("Others wrote") && !tips.contains("Show on the drawing"), "{tips}");
    // What lies in the talk leads back to the letter.
    s.press(".given .along");
    s.until("what came of it", |s| s.says(".mail-agent").contains("Yes, at noon by the river."));
    assert!(s.says(".mail-agent").contains("Agent is done"));
    s.run(600.0);
    s.shot("an-agent-is-done-with-a-letter");
    s.press("[data-does=answer-with]");
    s.until("the box", |s| !s.all("#letter-text").is_empty());
    s.until("to whom", |s| value(s, "#letter-to").contains("dan@example.com"));
    assert_eq!(value(&s, "#letter-text"), "Yes, at noon by the river.");
    s.types(" Until then.");
    s.run(1_000.0);
    s.shot("the-words-of-an-agent-as-the-answer");
    assert_eq!(value(&s, "#letter-text"), "Yes, at noon by the river. Until then.", "the keys are at its end");
    assert!(post.sent().is_empty() && s.all(".letter-goes").is_empty(), "nothing goes by itself");
    // What one had written stays over it.
    s.press("[data-does=answer-with]");
    s.run(300.0);
    let twice = "Yes, at noon by the river. Until then.\n\nYes, at noon by the river.";
    assert_eq!(value(&s, "#letter-text"), twice);
    sends(&mut s);
    let letter = went(&mut s, &post);
    assert!(words(&letter).contains("Until then.") || letter.contains("Until then."), "{letter}");
}

/// As a person types who looks at their words and not at where the keys are: each key first, and its letter where nothing
/// took that.
fn strikes(s: &mut Screen, words: &str) {
    for letter in words.chars() {
        if !s.takes_key(Key::Char(letter), Modifiers::default()) {
            s.types(&letter.to_string());
        }
    }
}

/// No letter left the list, and no agent has one.
fn nothing_was_done(s: &Screen, lines: usize) {
    assert_eq!(s.all(".mail-one").len(), lines);
    assert!(!s.log().contains(nova_model::FROM_INBOX), "an agent has it");
}

/// Each letter that one types is a key of the list as well: S gives the letter to an agent and E clears it.
#[test]
fn what_one_types_on_after_undo_stands_at_the_end_of_the_letter() {
    for (by_key, far) in [(true, false), (false, false), (true, true)] {
        let (post, mut s) = with(&[LUNCH, LEASE, PROOF]);
        presses(&mut s, ".mail-one");
        s.until("its words", |s| !s.all(".mail-word").is_empty());
        let first = s.says(".mail-open .mail-head");
        plain(&mut s, Key::Char('r'));
        s.until("to whom", |s| !s.all("#letter-to").is_empty() && !value(s, "#letter-to").is_empty());
        s.types("Gladly");
        sends(&mut s);
        s.until("it waits", |s| s.says(".letter-goes").contains("Goes in"));
        s.run(300.0);
        // Its engine answers after a moment, as one with many letters does, or one on another computer.
        s.one_by_one(200);
        if by_key {
            s.does(InputEvent::KeyDown {
                key: Key::Char('z'),
                mods: Modifiers::default(),
                repeat: false,
                physical: Physical::default(),
            });
        } else {
            s.press(".letter-goes .need-undo");
        }
        // Some type on before its box is there again.
        if far {
            assert!(s.all("#letter-text").is_empty());
            strikes(&mut s, ", else");
        }
        s.until("its box", |s| !s.all("#letter-text").is_empty());
        s.one_by_one(0);
        s.run(100.0);
        strikes(&mut s, " see you");
        s.run(700.0);
        let words = if far { "Gladly, else see you" } else { "Gladly see you" };
        assert_eq!((s.says(".mail-open .mail-head"), &*value(&s, "#letter-text")), (first, words), "{by_key} {far}");
        nothing_was_done(&s, 3);
        sends(&mut s);
        let letter = went(&mut s, &post);
        assert!(letter.contains(words) || self::words(&letter).contains(words), "{letter}");
    }
}

/// A press beside the words takes the keys out of them, and nothing shows that.
#[test]
fn while_a_letter_stands_open_no_letter_key_does_anything_but_write() {
    let (_post, mut s) = with(&[LUNCH, LEASE, PROOF]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| !s.all(".mail-word").is_empty());
    let first = s.says(".mail-open .mail-head");
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && !value(s, "#letter-to").is_empty());
    s.types("Gladly");
    s.press(".mail-open .mail-head");
    s.run(100.0);
    let field = s.one("#letter-text");
    assert_ne!(s.window.ui.focused(), Some(field), "the press took the keys out");
    strikes(&mut s, ", else x1/zlg");
    assert_eq!(value(&s, "#letter-text"), "Gladly, else x1/zlg");
    s.press(".mail-open .mail-head");
    s.run(100.0);
    s.backspace();
    assert_eq!((s.says(".mail-open .mail-head"), &*value(&s, "#letter-text")), (first, "Gladly, else x1/zl"));
    nothing_was_done(&s, 3);
    // Who only walks by a draft of before goes on with the same keys.
    plain(&mut s, Key::Escape);
    plain(&mut s, Key::Escape);
    s.until("the list alone", |s| s.all("#letter-text").is_empty());
    let at = |s: &Screen| s.says(".mail-row.here");
    let (begins, draft) = (at(&s), "Gladly, else x1/zl");
    plain(&mut s, Key::Enter);
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    plain(&mut s, Key::Char('k'));
    assert_ne!(at(&s), begins);
    // All three came in the same second, so the next one is not always the same.
    let all = s.all(".mail-one");
    let lunch = all.into_iter().find(|it| s.window.ui.text_content(*it).contains("Lunch on Friday")).unwrap();
    s.press_with(lunch, PointerButton::Primary);
    s.until("the same one", |s| at(s).contains("Lunch on Friday"));
    // But there, too, nothing is given away and nothing cleared.
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    assert_eq!(value(&s, "#letter-text"), draft);
    strikes(&mut s, "sell");
    assert!(value(&s, "#letter-text").contains("sell"));
    nothing_was_done(&s, 3);
}

/// Ctrl Enter while "To" still says "One moment".
#[test]
fn send_before_the_address_is_there_goes_with_it_and_to_no_other_one() {
    for (letter, goes) in [(LUNCH, true), (LADDERS, false)] {
        let (post, mut s) = with(&[letter]);
        presses(&mut s, ".mail-one");
        s.until("its words", |s| !s.all(".mail-word").is_empty());
        post.holds(true);
        plain(&mut s, Key::Char('r'));
        s.until("its box", |s| !s.all("#letter-text").is_empty());
        s.types("Gladly");
        assert_eq!(value(&s, "#letter-to"), "");
        sends(&mut s);
        s.run(300.0);
        s.shot(&format!("letter-soon-{goes}"));
        let there = (s.says(".letter-goes"), s.all("#letter-text").len());
        assert!(there.0.contains("Undo") && there.1 == 0, "the press counts: {there:?}");
        post.holds(false);
        if goes {
            s.until("it waits", |s| s.says(".letter-goes").contains("Goes in"));
            assert!(went(&mut s, &post).contains("RCPT TO:<dan@example.com>"));
        } else {
            s.until("it says why", |s| s.window.nova.note().is_some_and(|it| it.contains("has not gone")));
            s.until("its line", |s| s.says(".letter-row").contains("Gladly"));
            s.press(".letter-row");
            s.until("its box", |s| s.says(".letter-elsewhere").contains("another address"));
            assert!(value(&s, "#letter-to").contains("orchard@example.com") && post.sent().is_empty());
        }
    }
}

/// Two presses at once on "Send", or its keys held down. Behind the letter that goes the half answer to somebody else comes
/// into the box, and that one stays.
#[test]
fn a_second_press_on_send_does_not_send_the_letter_that_came_into_the_box() {
    for how in ["double", "keys", "held"] {
        let (_post, mut s) = with(&[LEASE]);
        presses(&mut s, ".mail-one");
        s.until("its words", |s| s.says(".mail-open").contains("until autumn"));
        plain(&mut s, Key::Char('r'));
        s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("bo@example.com"));
        s.press("#letter-text");
        s.types("Half an answer");
        s.key(Key::Escape, Modifiers::default());
        s.until("it lies there", |s| s.says(".letter-row").contains("Half an answer"));
        plain(&mut s, Key::Char('f'));
        s.until("its file", |s| s.says(".letter-file").contains("lease.txt"));
        s.press("#letter-to");
        s.types("dan@example.com");
        s.run(900.0);
        let ((x, y), button) = (s.middle(s.one("[data-does=send-letter]")), PointerButton::Primary);
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        let goes = |s: &Screen| s.window.nova.desk.writing().filter(|it| !it.is_draft() || it.sends()).count();
        if how == "keys" {
            s.key(Key::Enter, ctrl());
            s.until("the other one", |s| {
                s.all("#letter-to").first().is_some() && value(s, "#letter-to").contains("bo@")
            });
            s.press("#letter-text");
            s.key(Key::Enter, ctrl());
        } else {
            let down = |s: &mut Screen, (x, y), clicks| {
                s.does(InputEvent::PointerMove { x, y, pointer, mods });
                s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
            };
            down(&mut s, (x, y), 1);
            if how == "held" {
                // The button is down still while the letter goes in another way.
                let of = |it: &&nova_desk::wrote::Letter| it.it.begins == nova_model::wrote::Begins::Forward;
                let id = s.window.nova.desk.writing().find(of).unwrap().it.id;
                assert!(s.window.nova.act(|d| d.send_letter(id)));
            } else {
                s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
            }
            s.until("the other one", |s| {
                s.all("#letter-to").first().is_some() && value(s, "#letter-to").contains("bo@")
            });
            let (x, y) = s.middle(s.one("[data-does=send-letter]"));
            if how == "held" {
                s.run(900.0);
            } else {
                down(&mut s, (x, y), 2);
            }
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        }
        s.run(200.0);
        assert_eq!(goes(&s), 1, "{how}: only the one to Dan");
        // And later a press on it counts.
        s.run(900.0);
        s.press("[data-does=send-letter]");
        s.until("both", |s| goes(s) == 2);
    }
}

/// Nobody knows whether it went, and its mailbox does not take it a second time.
#[test]
fn a_send_again_that_is_refused_says_why() {
    let (post, mut s) = with(&[LUNCH]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("the river"));
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("dan@example.com"));
    s.types("Gladly");
    post.cut(Some(nova_mcp::pretend_post::Cut::After));
    sends(&mut s);
    s.until("nobody knows", |s| s.says(".letter-row").contains("Perhaps sent"));
    post.cut(None);
    s.press(".letter-row");
    s.until("its box", |s| s.says(".letter-wrong").contains("Nobody knows"));
    let id = s.window.nova.desk.writing().next().unwrap().it.id;
    s.window.nova.act(|d| d.type_letter(id, |it| it.to = vec!["Dan".into()]));
    s.run(900.0);
    s.press("[data-does=send-letter]");
    s.until("one hears it also elsewhere", |s| s.window.nova.note().is_some_and(|it| it.contains("Dan is no address")));
    s.press(".letter-row");
    s.until("why", |s| s.says(".letter-wrong").contains("Dan is no address"));
}

#[test]
fn without_a_connection_a_letter_is_written_and_kept_and_gets_its_names_later() {
    let (post, mut s) = with(&[PROOF]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("page four"));
    post.goes_away(true);
    plain(&mut s, Key::Char('a'));
    s.until("why nobody stands there", |s| s.says(".letter-wrong").contains("does not answer"));
    assert_eq!(value(&s, "#letter-to"), "");
    s.press("#letter-text");
    s.types("Dear all");
    s.press("[data-does=leave]");
    s.until("it lies there as a draft", |s| s.says(".letter-row").contains("Dear all"));
    assert!(s.says(".letter-row").contains("Draft"), "{}", s.says(".letter-row"));
    s.press(".letter-row");
    s.until("its box", |s| !s.all("#letter-text").is_empty());
    post.goes_away(false);
    s.press("[data-does=again]");
    s.until("whom it names", |s| value(s, "#letter-to").contains("bo@example.com"));
    assert_eq!((&*value(&s, "#letter-text"), s.all(".letter-wrong").len()), ("Dear all", 0));
}

#[test]
fn an_answer_that_goes_to_another_address_says_so_before_one_writes() {
    let (_post, mut s) = with(&[LADDERS]);
    presses(&mut s, ".mail-one");
    s.until("its words", |s| s.says(".mail-open").contains("three metres"));
    plain(&mut s, Key::Char('r'));
    s.until("to whom", |s| !s.all("#letter-to").is_empty() && value(s, "#letter-to").contains("orchard@example.com"));
    let said = s.says(".letter-elsewhere");
    assert!(said.contains("ada@example.com") && said.contains("another address"), "{said}");
    assert!(!value(&s, "#letter-to").contains("ada@example.com"));
}

/// The box and what stands around it, wide and narrow, in all looks: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_letter_that_one_writes() {
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    let wide = |s: &mut Screen| {
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
    };
    let (post, mut s) = with(&[PROOF, LUNCH, LEASE, LADDERS]);
    post.refuses("nobody@example.com");
    let reads = |s: &mut Screen, title: &str, words: &str, key: char| {
        let row = row_of(s, title);
        s.press_with(row, PointerButton::Primary);
        s.until("its words", |s| s.says(".mail-open").contains(words));
        plain(s, Key::Char(key));
        s.until("its box", |s| !s.all("#letter-to").is_empty() && !value(s, "#letter-subject").is_empty());
    };
    let row = row_of(&s, "The proof");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.says(".mail-open").contains("page four"));
    both_looks(&mut s, "letter-ways", &sizes);
    wide(&mut s);
    reads(&mut s, "Who has ladders?", "three metres", 'r');
    s.types("I have one. It stands behind the barn.");
    both_looks(&mut s, "letter-answer", &sizes);
    wide(&mut s);
    plain(&mut s, Key::Escape);
    reads(&mut s, "The proof", "page four", 'a');
    s.types("Page four is right.");
    both_looks(&mut s, "letter-all", &sizes);
    wide(&mut s);
    sends(&mut s);
    s.until("it waits", |s| s.says(".letter-goes").contains("Undo"));
    both_looks(&mut s, "letter-goes", &sizes[..1]);
    wide(&mut s);
    reads(&mut s, "The lease", "until autumn", 'f');
    s.until("its file", |s| s.says(".letter-file").contains("lease.txt"));
    let file = s.folder().join("prices.csv");
    fs::write(&file, "plums;2\n").unwrap();
    let on = s.one(".letter");
    let at = s.middle(on);
    comes(&mut s, at, 1);
    both_looks(&mut s, "letter-takes", &sizes[..1]);
    drops(&mut s, at, &[&file]);
    s.until("both", |s| s.all(".letter-file").len() == 2);
    both_looks(&mut s, "letter-forward", &sizes);
    wide(&mut s);
    s.press("#letter-to");
    s.types("nobody@example.com");
    sends(&mut s);
    s.until("it did not go", |s| s.says(".letter-row").contains("Not sent"));
    both_looks(&mut s, "letter-not-sent", &sizes[..1]);
    wide(&mut s);
    let row = s.all(".letter-row").into_iter().find(|it| s.window.ui.text_content(*it).contains("Not sent")).unwrap();
    s.press_with(row, PointerButton::Primary);
    s.until("why", |s| s.says(".letter-wrong").contains("nobody@example.com"));
    both_looks(&mut s, "letter-why", &sizes);
    wide(&mut s);
    plain(&mut s, Key::Escape);
    s.press("#new-letter");
    s.until("a box", |s| s.window.ui.focused() == Some(s.one("#letter-to")));
    s.types("by");
    s.until("a name", |s| !s.all(".letter-name").is_empty());
    plain(&mut s, Key::Enter);
    s.types("b");
    s.until("another one", |s| !s.all(".letter-name").is_empty());
    both_looks(&mut s, "letter-new", &sizes);
    wide(&mut s);
    plain(&mut s, Key::Escape);
    post.goes_away(true);
    let row = row_of(&s, "Lunch on Friday");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.says(".mail-open").contains("by the river"));
    plain(&mut s, Key::Char('a'));
    s.until("why nobody stands there", |s| s.says(".letter-wrong").contains("does not answer"));
    s.press("#letter-text");
    s.types("Noon is fine. I bring the cheese.");
    both_looks(&mut s, "letter-without-names", &sizes);
}

/// A letter from the first key to "Sent": `NOVA_PICTURES=<folder>`, and
/// `ffmpeg -framerate 60 -i letter-film-%04d.png -pix_fmt yuv420p letter-film.mp4`.
#[test]
#[ignore = "a film"]
fn film_of_a_letter_from_the_first_key_to_sent() {
    let Some(mut film) = pulled::Film::new("letter-film-", (1440.0, 900.0), 2) else { return };
    let (_post, mut s) = with(&[PROOF, LUNCH, LEASE, LADDERS]);
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    let thing = s.window.nova.desk.things().next().map(|it| it.id).unwrap();
    s.window.nova.act(|d| d.rename(thing, "Plan the harvest"));
    film.begins(&mut s, "A letter, from the first key to Sent");
    film.runs(&mut s, 60);
    let writes = |s: &mut Screen, film: &mut pulled::Film, words: &str| {
        for letter in words.chars() {
            s.types(&letter.to_string());
            film.runs(s, 4);
        }
    };
    s.key(Key::Char('c'), Modifiers::default());
    film.runs(&mut s, 50);
    writes(&mut s, &mut film, "da");
    s.until("a name", |s| !s.all(".letter-name").is_empty());
    film.runs(&mut s, 40);
    s.key(Key::Enter, Modifiers::default());
    film.runs(&mut s, 30);
    s.key(Key::Tab, Modifiers::default());
    film.runs(&mut s, 20);
    writes(&mut s, &mut film, "Bread and plums");
    assert_eq!(value(&s, "#letter-subject"), "Bread and plums");
    s.key(Key::Tab, Modifiers::default());
    film.runs(&mut s, 20);
    writes(&mut s, &mut film, "Friday at noon is good. I bring the first plums.");
    film.runs(&mut s, 40);
    sends(&mut s);
    // Pictures are made slower than time goes by, so the ten seconds are shorter in it.
    for _ in 0..3_000 {
        film.runs(&mut s, 1);
        if s.says(".letter-goes").contains("Sent") {
            break;
        }
    }
    assert!(s.says(".letter-goes").contains("Sent"));
    film.runs(&mut s, 90);
}
