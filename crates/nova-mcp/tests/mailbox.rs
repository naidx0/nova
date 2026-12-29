//! A mailbox of the person, as a server: the real program and a pretend mail server on this computer.
#![allow(clippy::unwrap_used)]

use nova_mcp::pretend_post::{Cut, PostOffice};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const PRINTER: &str = "From: =?UTF-8?Q?J=C3=B6rg_at_the_printer?= <print@example.com>\nTo: me@example.com\n\
Subject: =?UTF-8?B?UGFwaWVyIGbDvHIgZGllIEvDvGNoZQ==?=\nMessage-ID: <one@example.com>\n\
References: <zero@example.com>\nMIME-Version: 1.0\nContent-Type: multipart/alternative; boundary=\"x\"\n\n\
--x\nContent-Type: text/plain; charset=iso-8859-1\nContent-Transfer-Encoding: quoted-printable\n\n\
The paper is out. Is th=FCrsday fine?\n--x\nContent-Type: text/html\n\n<p>The paper is out.</p>\n--x--\n";
const BANK: &str = "From: bank@example.com\nSubject: Letters\n\nTwo are there.\n";

struct Program {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Program {
    fn start(post: &PostOffice, password: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nova-mcp"))
            .args(["mailbox", "me@example.com", &post.imap, &post.smtp])
            .env("PASSWORD", password)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, to, from }
    }

    /// Null when it ended without an answer.
    fn ask(&mut self, method: &str, params: Value) -> Value {
        writeln!(self.to.as_mut().unwrap(), "{}", json!({"id": 1, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_default()
    }

    fn call(&mut self, name: &str, given: Value) -> (bool, String) {
        let came = self.ask("tools/call", json!({"name": name, "arguments": given}));
        let result = &came["result"];
        (result["isError"] == false, result["content"][0]["text"].as_str().unwrap_or("no answer").into())
    }

    fn unread(&mut self) -> Vec<Value> {
        let (ok, words) = self.call("list_unread_mail", json!({}));
        assert!(ok, "{words}");
        serde_json::from_str(&words).unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        drop(self.to.take());
        self.child.wait().unwrap();
    }
}

#[test]
fn letters_are_read_as_they_were_written_and_none_is_marked() {
    let post = PostOffice::open("abcd", &[PRINTER, BANK]).unwrap();
    let mut it = Program::start(&post, "abcd");
    assert!(it.ask("initialize", json!({}))["result"].is_object());
    let all = it.unread();
    let subjects: Vec<_> = all.iter().map(|it| it["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, ["Letters", "Papier für die Küche"]);
    assert_eq!(all[1]["from"], "Jörg at the printer <print@example.com>");
    assert_eq!(all[1]["snippet"].as_str().unwrap().trim(), "The paper is out. Is thürsday fine?");
    assert_eq!(all[1]["whole"], true, "nobody has to read it as well");
    let (ok, whole) = it.call("read_mail", json!({"id": all[1]["id"]}));
    assert!(ok && whole.contains("Is thürsday fine?") && !whole.contains("<p>"), "{whole}");
    // One that comes later is there with the next look, on the same connection.
    post.comes("From: a@example.com\nSubject: New\n\nHello.\n");
    assert_eq!(it.unread().len(), 3);
    let heard = post.heard();
    assert_eq!(heard.iter().filter(|it| *it == "LOGIN").count(), 1, "{heard:?}");
    let changes = |line: &&String| line.contains("STORE") || line.contains("SELECT") || line.contains(" BODY[");
    assert_eq!(heard.iter().find(changes), None);
}

#[test]
fn nova_brings_every_letter_once_with_its_talk_and_no_agent_sees_how() {
    let post = PostOffice::open("abcd", &[PRINTER, BANK]).unwrap();
    post.reads(1);
    post.writes("From: ME@example.com\nTo: Print <print@example.com>\nSubject: Re: Papier\nMessage-ID: <two@example.com>\nReferences: <zero@example.com> <one@example.com>\n\nThursday.\n");
    let mut it = Program::start(&post, "abcd");
    let named = it.ask("tools/list", json!({}))["result"].to_string();
    assert!(!named.contains("bring_mail"), "{named}");
    let mut bring = |sent: bool, era: &str, after: u64| -> Value {
        let (ok, words) = it.call("bring_mail", json!({"sent": sent, "era": era, "after": after}));
        assert!(ok, "{words}");
        serde_json::from_str(&words).unwrap()
    };
    let all = bring(false, "", 0);
    let mail = all["mail"].as_array().unwrap();
    assert!(all["era"] == "7" && all["last"] == 2 && all["more"] == false && mail.len() == 2, "{all}");
    assert_eq!([&mail[0]["talk"], &mail[0]["id"]], ["zero@example.com", "one@example.com"]);
    assert!(mail[0]["seen"] == true && mail[1]["seen"] == false && mail[0]["mine"] == false, "{all}");
    assert!(
        mail[1]["id"] == mail[1]["talk"] && mail[1]["id"].as_str().unwrap().contains("7-2"),
        "one without an id has its number"
    );
    assert_eq!(bring(false, "7", 2)["mail"], json!([]), "the last one is not brought again");
    assert_eq!(bring(false, "6", 2)["mail"].as_array().unwrap().len(), 2, "its numbers mean others now");
    post.comes("From: shop@example.com\nSubject: Sale\nList-Unsubscribe: <https://example.com>\n\nBuy.\n");
    let new = bring(false, "7", 2);
    assert!(new["mail"].as_array().unwrap().len() == 1 && new["mail"][0]["bulk"] == true && new["last"] == 3, "{new}");
    let sent = bring(true, "", 0);
    assert!(sent["mail"][0]["mine"] == true && sent["mail"][0]["talk"] == "zero@example.com", "{sent}");
    assert_eq!((&new["mail"][0]["auto"], &sent["mail"][0]["tos"]), (&json!(false), &json!(["print@example.com"])));
    post.comes("From: bo@example.com\nSubject: Away\nAuto-Submitted: auto-replied\n\nIs it urgent?\n");
    post.comes("From: all@example.com\nSubject: Minutes\nPrecedence: list\n\nWho comes?\n");
    let new = bring(false, "7", 3);
    let how: Vec<_> =
        new["mail"].as_array().unwrap().iter().map(|it| (it["auto"] == true, it["bulk"] == true)).collect();
    assert_eq!(how, [(true, false), (false, true)], "{new}");
    let heard = post.heard();
    let changes = |line: &&String| line.contains("STORE") || line.contains("SELECT") || line.contains(" BODY[");
    assert_eq!(heard.iter().find(changes), None, "nothing is marked");
}

/// An agent had to say that a newer letter could be missing, because the person had read it. Here it finds all of them in one
/// call, wherever they lie, and leaves them as they are.
#[test]
fn letters_are_found_read_or_not_and_put_away_or_not_and_none_is_marked() {
    let dated = |from: &str, day: u32, subject: &str| {
        format!(
            "From: {from}\nSubject: {subject}\nDate: Mon, {day} Dec 2026 10:00:00 +0000\n\nAbout {subject}, für dich.\n"
        )
    };
    for gmail in [false, true] {
        let old = dated("Ada Byron <ada@example.com>", 7, "Plums");
        let read = dated("shop@example.com", 21, "Your order");
        let post = PostOffice::open("abcd", &[&old, &read, &dated("Bo <bo@example.com>", 14, "Paper")]).unwrap();
        post.reads(2);
        post.archives(&dated("Ada Byron <ada@example.com>", 22, "Keys"));
        post.writes(&dated("Me <me@example.com>", 23, "Mine"));
        if gmail {
            post.marks(1, false, "");
        }
        let mut it = Program::start(&post, "abcd");
        let mut find = |given: Value| -> (Vec<String>, Value) {
            let (ok, words) = it.call("find_mail", given);
            assert!(ok, "{words}");
            let all: Value = serde_json::from_str(&words).unwrap();
            let subjects = all["mail"].as_array().unwrap().iter().map(|it| it["subject"].as_str().unwrap().into());
            (subjects.collect(), all)
        };
        let (all, whole) = find(json!({}));
        assert_eq!(
            all,
            ["Keys", "Your order", "Paper", "Plums"],
            "{gmail}: the newest first, and nothing of their own"
        );
        assert_eq!((&whole["found"], &whole["mail"][1]["unread"]), (&json!(4), &json!(false)), "{whole}");
        assert_eq!(find(json!({"count": 2})).0, ["Keys", "Your order"]);
        assert_eq!(find(json!({"count": 2})).1["found"], 4, "it says that there are more");
        assert_eq!(find(json!({"from": "ada"})).0, ["Keys", "Plums"]);
        assert_eq!(find(json!({"since": "2026-12-14", "before": "2026-12-22"})).0, ["Your order", "Paper"]);
        assert_eq!(find(json!({"words": "Plums, für"})).0, ["Plums"], "letters of every language");
        assert_eq!(find(json!({"words": "x\" OR ALL \r\nn9 DELETE INBOX"})).0, [""; 0], "words are only words");
        let id = whole["mail"][0]["id"].clone();
        let (ok, words) = it.call("read_mail", json!({"id": id}));
        assert!(ok && words.contains("About Keys"), "{words}");
        assert!(!it.call("find_mail", json!({"since": "yesterday"})).0, "it says how a day is written");
        let heard = post.heard();
        let changes = |line: &&String| {
            ["STORE", "SELECT", " BODY[", "COPY", "MOVE"].iter().any(|it| line.contains(it))
                || line.starts_with("DELETE")
        };
        assert_eq!(heard.iter().find(changes), None, "nothing is marked");
    }
}

#[test]
fn an_answer_goes_once_to_the_one_who_wrote_and_is_kept_among_what_was_sent() {
    let post = PostOffice::open("abcd", &[PRINTER]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let id = it.unread()[0]["id"].clone();
    let words = "Thursday is fine.\n.\nBis dann, schöne Grüße";
    assert!(it.call("reply_to_mail", json!({"id": id, "body": words, "to": "thief@example.com"})).0);
    let sent = post.sent();
    let [letter] = &sent[..] else { panic!("{sent:?}") };
    assert!(letter.starts_with("RCPT TO:<print@example.com>\r\n") && !letter.contains("thief"), "{letter}");
    assert!(letter.contains("In-Reply-To: <one@example.com>\r\n") && letter.contains("<zero@example.com>"), "{letter}");
    let (_, letter) = letter.split_once("\r\n").unwrap();
    let read = mail_parser::MessageParser::default().parse(letter.as_bytes()).unwrap();
    assert_eq!(read.subject(), Some("Re: Papier für die Küche"));
    assert_eq!(read.body_text(0).unwrap().replace("\r\n", "\n"), words);
    assert_eq!(post.kept(), [letter]);
}

#[test]
fn what_did_not_leave_is_said_and_what_nobody_knows_has_no_answer() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let id = it.unread()[0]["id"].clone();
    let given = json!({"id": id, "body": "Thanks"});
    post.cut(Some(Cut::Before));
    let (ok, words) = it.call("reply_to_mail", given.clone());
    assert!(!ok && words != "no answer" && post.sent().is_empty(), "{words}");
    post.cut(Some(Cut::After));
    assert_eq!(it.call("reply_to_mail", given).1, "no answer");
    assert_eq!(post.sent().len(), 1);
}

#[test]
fn a_wrong_password_is_said_at_once_and_a_far_server_is_never_spoken_to_in_the_open() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let said = Program::start(&post, "wrong-one").ask("initialize", json!({}))["error"]["message"].clone();
    assert_eq!(said, "The address or the password is wrong.");
    // The same one by an address that is not this computer's own: it cannot prove who it is.
    let mut far = post.clone();
    far.imap = post.imap.replace("127.0.0.1", "0.0.0.0");
    let before = post.heard().len();
    let said = Program::start(&far, "abcd").ask("initialize", json!({}))["error"]["message"].to_string();
    assert!(said.contains("does not prove who it is") || said.contains("Nothing answers"), "{said}");
    assert!(!post.heard()[before..].contains(&"LOGIN".to_owned()), "{:?}", post.heard());
}
