//! What a mail server or a stranger can do to the second line to a mailbox and to the files of a letter. #743, 80.
#![allow(clippy::unwrap_used)]

mod between;

use between::{Between, Odd};
use nova_mcp::pretend_post::PostOffice;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::Ordering::SeqCst,
    thread,
    time::Duration,
};

const BANK: &str = "From: bank@example.com\nSubject: Letters\nMessage-ID: <bank@example.com>\n\nTwo are there.\n";

struct Program {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Program {
    fn start(imap: &str, smtp: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nova-mcp"))
            .args(["mailbox", imap, smtp])
            .env("NOVA_MAILBOX", "me@example.com")
            .env("PASSWORD", "abcd")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, to, from }
    }

    fn call(&mut self, name: &str, given: Value) -> (bool, String) {
        let ask = json!({"id": 1, "method": "tools/call", "params": {"name": name, "arguments": given}});
        writeln!(self.to.as_mut().unwrap(), "{ask}").unwrap();
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0, "it ended");
            let came: Value = serde_json::from_str(&line).unwrap();
            // What it says by itself is no answer.
            if came["id"] == 1 {
                let it = &came["result"];
                return (it["isError"] == false, it["content"][0]["text"].as_str().unwrap_or_default().into());
            }
        }
    }

    fn files(&mut self, id: &str) -> Vec<Value> {
        let (ok, words) = self.call("name_files", json!({"ids": [id]}));
        assert!(ok, "{words}");
        serde_json::from_str(&words).unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        drop(self.to.take());
        _ = self.child.wait();
    }
}

fn first_of(files: &[Value]) -> String {
    files[0]["name"].as_str().unwrap().into()
}

/// Whoever signs in again and again is shut out in the end, also from their mail on the phone.
#[test]
fn a_server_that_hangs_up_at_once_is_not_signed_in_to_again_and_again() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let odd = Between::open(&post, Odd::HangsUp);
    let mut it = Program::start(&odd.at, &post.smtp);
    assert!(it.call("hear_mail", json!({"on": true})).0);
    thread::sleep(Duration::from_secs(3));
    let many = odd.logins.load(SeqCst);
    assert!(many <= 3, "it signed in {many} times in 3 seconds");
}

#[test]
fn a_server_that_always_says_something_at_once_is_not_asked_without_a_pause() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let odd = Between::open(&post, Odd::SaysAtOnce);
    let mut it = Program::start(&odd.at, &post.smtp);
    assert!(it.call("hear_mail", json!({"on": true})).0);
    thread::sleep(Duration::from_secs(3));
    let many = odd.idles.load(SeqCst);
    assert!(many <= 10, "it began to listen {many} times in 3 seconds");
}

/// The password is right: the first line is open with it at that moment.
#[test]
fn a_second_line_that_is_refused_says_nothing_of_the_password() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let odd = Between::open(&post, Odd::Lines(1));
    let mut it = Program::start(&odd.at, &post.smtp);
    assert!(it.call("list_unread_mail", json!({})).0);
    let (ok, words) = it.call("hear_mail", json!({"on": true}));
    assert!(ok || !nova_mcp::mailbox::is_not_taken(&words), "{words}");
    assert!(it.call("list_unread_mail", json!({})).0, "the first line stays");
}

fn with(head: &str, body: &str) -> String {
    format!(
        "From: Ada <ada@example.com>\nSubject: The plans\nMessage-ID: <plans@example.com>\nMIME-Version: 1.0\n\
         Content-Type: multipart/mixed; boundary=\"x\"\n\n--x\nContent-Type: text/plain\n\nHere.\n--x\n{head}\n\n{body}\n--x--\n"
    )
}

fn named(name: &str) -> String {
    let all: String = name.bytes().map(|it| format!("%{it:02X}")).collect();
    let head = format!(
        "Content-Type: application/octet-stream\nContent-Disposition: attachment; filename*=UTF-8''{all}\n\
         Content-Transfer-Encoding: base64"
    );
    with(&head, "SGVsbG8=")
}

/// A name is all that a person sees before they press.
#[test]
fn a_name_holds_nothing_that_hides_a_part_of_it() {
    let mut through = vec![];
    for (what, sign) in [
        ("turns round", '\u{202e}'),
        ("the Arabic one that turns", '\u{61c}'),
        ("a soft hyphen", '\u{ad}'),
        ("an empty letter of Hangul", '\u{3164}'),
        ("another one", '\u{115f}'),
        ("an empty Braille letter", '\u{2800}'),
        ("a tag", '\u{e0041}'),
        ("a joiner", '\u{34f}'),
        ("the Mongolian one", '\u{180e}'),
    ] {
        let post = PostOffice::open("abcd", &[&named(&format!("offer{sign}.pdf"))]).unwrap();
        let name = first_of(&Program::start(&post.imap, &post.smtp).files("plans@example.com"));
        if name.contains(sign) {
            through.push(what);
        }
    }
    assert!(through.is_empty(), "these stay in a name: {through:?}");
}

/// Its ending stands many empty lines below its beginning.
#[test]
fn a_name_has_no_long_gap_before_its_ending() {
    for gap in [' ', '\u{a0}', '\u{2003}'] {
        let name = format!("offer.pdf{}.exe", gap.to_string().repeat(400));
        let post = PostOffice::open("abcd", &[&named(&name)]).unwrap();
        let name = first_of(&Program::start(&post.imap, &post.smtp).files("plans@example.com"));
        let gaps = name.chars().filter(|it| it.is_whitespace()).count();
        assert!(gaps < 4 && name.ends_with(".exe"), "{gaps} gaps in a name of {}", name.chars().count());
    }
}

#[test]
fn a_name_of_five_thousand_letters_is_cut_and_keeps_its_ending() {
    let post = PostOffice::open("abcd", &[&named(&format!("{}.exe", "offer.pdf ".repeat(500)))]).unwrap();
    let name = first_of(&Program::start(&post.imap, &post.smtp).files("plans@example.com"));
    assert!(name.ends_with(".exe"), "{name}");
    let many = name.chars().count();
    assert!(many <= 300, "{many} letters stand under the letter");
}

/// Mail programs of phones send a photo so. Nova shows only the words of a letter, so nobody would know of it.
#[test]
fn a_photo_that_lies_beside_the_words_is_a_file_also_when_it_has_a_number() {
    let head = "Content-Type: image/jpeg; name=\"IMG_0042.jpeg\"\nContent-Disposition: inline; filename=\"IMG_0042.jpeg\"\n\
                Content-ID: <1B2C@example.com>\nContent-Transfer-Encoding: base64";
    let post = PostOffice::open("abcd", &[&with(head, "/9j/4AAQ")]).unwrap();
    let files = Program::start(&post.imap, &post.smtp).files("plans@example.com");
    assert_eq!(files.iter().map(|it| it["name"].clone()).collect::<Vec<_>>(), ["IMG_0042.jpeg"]);
}

/// Who got a letter knows what it is called, and can send another one that is called the same.
#[test]
fn a_letter_that_takes_the_name_of_another_gives_it_no_files() {
    let ada = with(
        "Content-Type: text/plain\nContent-Disposition: attachment; filename=\"account.txt\"",
        "The account of Ada",
    );
    let other = ada.replace("Ada <ada@", "Eve <eve@").replace("The account of Ada", "The account of Eve");
    let folder = tempfile::tempdir().unwrap();
    let to = folder.path().join("it");
    let post = PostOffice::open("abcd", &[&ada]).unwrap();
    let mut it = Program::start(&post.imap, &post.smtp);
    let files = it.files("plans@example.com");
    post.comes(&other);
    let given = json!({"ids": ["plans@example.com"], "part": files[0]["part"], "to": to});
    // To give none is as good: then nobody takes the one for the other.
    if it.call("take_file", given).0 {
        assert_eq!(std::fs::read_to_string(&to).unwrap().trim(), "The account of Ada");
    }
}
