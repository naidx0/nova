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
            .args(["mailbox", &post.imap, &post.smtp])
            .env("NOVA_MAILBOX", "me@example.com")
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

/// Nova looks every two minutes, and with each look all that was unread came over the line once more.
#[test]
fn an_unread_letter_is_fetched_once_however_often_somebody_looks() {
    let long = format!("From: a@example.com\nSubject: Long\n\n{}\n", "word ".repeat(600));
    let post = PostOffice::open("abcd", &[&long]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let alone = it.unread();
    assert_eq!(alone[0]["whole"], true);
    for _ in 0..9 {
        assert_eq!(it.unread(), alone);
    }
    // Beside another one there is less room for it.
    post.comes(BANK);
    let both = it.unread();
    assert!(both[0]["subject"] == "Letters" && both[1]["whole"] == false, "{both:?}");
    // The line to it was cut, and is there again.
    post.goes_away(true);
    assert!(!it.call("list_unread_mail", json!({})).0);
    post.goes_away(false);
    assert_eq!(it.unread(), both);
    let fetched = |it: &&String| it.contains("BODY.PEEK");
    assert_eq!(
        post.heard().iter().filter(fetched).collect::<Vec<_>>(),
        ["UID FETCH 1 (UID BODY.PEEK[]<0.32768>)", "UID FETCH 2 (UID BODY.PEEK[]<0.32768>)"]
    );
}

#[test]
fn a_fetched_letter_is_forgotten_when_it_is_read_and_when_its_number_means_another() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let mut it = Program::start(&post, "abcd");
    assert_eq!(it.unread()[0]["subject"], "Letters");
    for (seen, many) in [(true, 0), (false, 1)] {
        assert!(it.call("mark_mail", json!({"ids": ["7-1"], "seen": seen})).0);
        assert_eq!(it.unread().len(), many);
    }
    assert_eq!(post.heard().iter().filter(|it| it.contains("BODY.PEEK")).count(), 2);
    post.begins_anew(8, &[PRINTER]);
    let all = it.unread();
    assert!(all[0]["id"] == "8-1" && all[0]["subject"] == "Papier für die Küche", "{all:?}");
}

/// Without an era nobody can tell whether a number still means the same letter.
#[test]
fn a_letter_that_came_empty_is_fetched_again_and_without_an_era_each_one_is() {
    let post = PostOffice::open("abcd", &[""]).unwrap();
    let mut it = Program::start(&post, "abcd");
    assert!(it.unread().is_empty());
    for (era, letter, subject) in [(7, BANK, "Letters"), (0, BANK, "Letters"), (0, PRINTER, "Papier für die Küche")] {
        post.begins_anew(era, &[letter]);
        let all = it.unread();
        assert!(all.len() == 1 && all[0]["subject"] == subject, "era {era}: {all:?}");
    }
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

/// What the person cleared in Nova is read in their mailbox. Nothing else is ever changed there.
#[test]
fn what_was_cleared_is_marked_as_read_and_nothing_else_goes_out() {
    let post = PostOffice::open("abcd", &[PRINTER, BANK, BANK]).unwrap();
    post.reads(1);
    let mut it = Program::start(&post, "abcd");
    let named = it.ask("tools/list", json!({}))["result"].to_string();
    assert!(!named.contains("mark_mail"), "{named}");
    let mut marks = |ids: &[&str], seen: bool| {
        let (ok, words) = it.call("mark_mail", json!({"ids": ids, "seen": seen}));
        assert!(ok, "{words}");
        serde_json::from_str::<Value>(&words).unwrap()["changed"].clone()
    };
    // The first one they had read themselves, so it is nothing that Nova turns back. One is another inbox's.
    assert_eq!(marks(&["one@example.com", "7-2", "6-3", "nobody@example.com"], true), json!(["7-2"]));
    assert_eq!(post.is_read(), [1, 2]);
    assert_eq!(marks(&["7-2"], false), json!(["7-2"]));
    assert_eq!(post.is_read(), [1]);
    // By its name, wherever it stands.
    post.reads(0);
    assert_eq!(marks(&["one@example.com"], true), json!(["one@example.com"]));
    assert_eq!(post.is_read(), [1]);
    assert_eq!(
        post.changes(),
        [
            "UID STORE 2 +FLAGS.SILENT (\\Seen)",
            "UID STORE 2 -FLAGS.SILENT (\\Seen)",
            "UID STORE 1 +FLAGS.SILENT (\\Seen)"
        ]
    );
    assert_eq!(post.heard().last().unwrap(), "EXAMINE INBOX", "from then on it only looks");
    let (ok, _) = it.call("mark_mail", json!({"ids": ["7-2"]}));
    assert!(!ok && post.changes().len() == 3, "it has to be said which of the two");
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
    assert_eq!(said, "Wrong email address or password.");
    // The same one by an address that is not this computer's own: it cannot prove who it is.
    let mut far = post.clone();
    far.imap = post.imap.replace("127.0.0.1", "0.0.0.0");
    let before = post.heard().len();
    let said = Program::start(&far, "abcd").ask("initialize", json!({}))["error"]["message"].to_string();
    assert!(said.contains("Couldn't verify the identity") || said.contains("isn't responding"), "{said}");
    assert!(!post.heard()[before..].contains(&"LOGIN".to_owned()), "{:?}", post.heard());
}

fn brought(it: &mut Program, name: &str, given: Value) -> Value {
    let (ok, words) = it.call(name, given);
    assert!(ok, "{words}");
    serde_json::from_str(&words).unwrap()
}

/// Seven letters about one thing, two of them by the person. The first answers name only what they answer.
fn seven(post: &PostOffice) {
    let letter = |n: u32, from: &str, before: &str| {
        format!(
            "From: {from}\nTo: all@example.com\nSubject: Re: Boat\nMessage-ID: <n{n}@example.com>\n{before}Date: Mon, {n} Dec 2026 10:00:00 +0000\n\nWord {n}.\n"
        )
    };
    post.archives(&letter(1, "Ada <ada@example.com>", ""));
    post.writes(&letter(2, "me@example.com", "In-Reply-To: <n1@example.com>\n"));
    post.archives(&letter(3, "Bo <bo@example.com>", "In-Reply-To: <n2@example.com>\n"));
    post.archives(&letter(4, "Ada <ada@example.com>", "References: <n1@example.com> <n3@example.com>\n"));
    // Written from another address of theirs.
    post.writes(&letter(5, "other@example.com", "References: <n1@example.com> <n4@example.com>\n"));
    post.comes(&letter(6, "Bo <bo@example.com>", "References: <n1@example.com> <n5@example.com>\n"));
    post.comes(&letter(7, "Ada <ada@example.com>", "References: <n1@example.com> <n6@example.com>\n"));
}

#[test]
fn a_letter_of_gmail_says_with_the_same_question_where_its_conversation_is() {
    let post = PostOffice::open("abcd", &[PRINTER, BANK]).unwrap();
    post.thread("one@example.com", 0x18c_2f00_ab12);
    let mut it = Program::start(&post, "abcd");
    let all = brought(&mut it, "bring_mail", json!({"sent": false, "era": "", "after": 0}));
    let at = "https://mail.google.com/mail/u/?authuser=me%40example.com#all/18c2f00ab12";
    assert_eq!(all["mail"][0]["url"], at, "{all}");
    let asked = |it: &&String| it.contains("X-GM-LABELS") || it.contains("X-GM-THRID");
    assert_eq!(post.heard().iter().filter(asked).collect::<Vec<_>>(), ["UID FETCH 1,2 (UID X-GM-LABELS X-GM-THRID)"]);

    // No Gmail: it says of no letter where it is, and nobody asks it for a number.
    let plain = PostOffice::open("abcd", &[PRINTER]).unwrap();
    let mut it = Program::start(&plain, "abcd");
    let all = brought(&mut it, "bring_mail", json!({"sent": false, "era": "", "after": 0}));
    assert_eq!(all["mail"][0]["url"], Value::Null, "{all}");
    assert_eq!(brought(&mut it, "place_mail", json!({"ids": ["one@example.com"]}))["url"], Value::Null);
    assert!(!plain.heard().iter().any(|it| it.contains("X-GM")), "{:?}", plain.heard());
}

#[test]
fn where_a_letter_is_that_nova_has_no_number_of_is_asked_by_its_name() {
    let post = PostOffice::open("abcd", &[PRINTER, BANK]).unwrap();
    post.thread("one@example.com", 255);
    post.thread("bank@example.com", 254);
    let mut it = Program::start(&post, "abcd");
    let mut place = |ids: &[&str]| brought(&mut it, "place_mail", json!({"ids": ids}))["url"].clone();
    let at = |end: &str| format!("https://mail.google.com/mail/u/?authuser=me%40example.com#{end}");
    assert_eq!(place(&["one@example.com"]), at("all/ff"));
    // The first that is there says it, and one without a name has its place in the inbox.
    assert_eq!(place(&["gone@example.com", "one@example.com"]), at("all/ff"));
    assert_eq!(place(&["7-2"]), at("all/fe"));
    // None is there: Gmail looks for it, and never shows only the mailbox.
    assert_eq!(place(&["gone&x#y@example.com"]), at("search/rfc822msgid%3Agone%26x%23y%40example.com"));
    assert_eq!(place(&["6-2"]), Value::Null);
    assert_eq!(post.changes(), [""; 0], "to look where it is changes nothing");
}

#[test]
fn a_whole_conversation_comes_with_what_the_person_wrote_and_put_away() {
    for gmail in [true, false] {
        let post = PostOffice::open("abcd", &[BANK]).unwrap();
        seven(&post);
        if gmail {
            post.thread("Subject: Re: Boat", 77);
        }
        let mut it = Program::start(&post, "abcd");
        let named = it.ask("tools/list", json!({}))["result"].to_string();
        assert!(!named.contains("bring_talk") && !named.contains("place_mail"), "{named}");
        let all = brought(&mut it, "bring_talk", json!({"ids": ["n7@example.com", "n6@example.com"]}));
        let mut all: Vec<_> = all["mail"].as_array().unwrap().iter().collect();
        all.sort_by_key(|it| it["at"].as_i64());
        let said: Vec<_> = all.iter().map(|it| (it["text"].as_str().unwrap().trim(), it["mine"] == true)).collect();
        // Those that are here already are not fetched again.
        let five = [("Word 1.", false), ("Word 2.", true), ("Word 3.", false), ("Word 4.", false), ("Word 5.", true)];
        assert_eq!(said, five, "Gmail: {gmail}");
        let whole = |it: &&String| it.contains("BODY.PEEK[]");
        assert!(post.heard().iter().filter(whole).count() <= 5, "{:?}", post.heard());
        assert_eq!(post.changes(), [""; 0], "nothing is marked");
        let again = brought(
            &mut it,
            "bring_talk",
            json!({"ids": (1..8).map(|n| format!("n{n}@example.com")).collect::<Vec<_>>()}),
        );
        assert_eq!(again["mail"], json!([]), "{again}");
    }
}

#[test]
fn mail_ways_a_copy_to_self_makes_no_unread_card() {
    let address = PRINTER.lines().find_map(|line| line.strip_prefix("To: ")).unwrap();
    let own = format!("From: {}\nSubject: A copy\n\nReady?", address.to_uppercase());
    let post = PostOffice::open("abcd", &[BANK, &own]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let unread = it.unread();
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0]["subject"], "Letters");
    assert!(post.changes().is_empty());
}

/// To the person alone: nobody else stands there, they stand under To, and Gmail has it not with what programs send.
#[test]
fn whether_it_went_to_the_person_alone_is_said() {
    let heads =
        ["To: me@example.com", "To: me@example.com\nCc: bo@example.com", "To: bo@example.com", "Cc: me@example.com"];
    let all = heads.map(|to| format!("From: ada@example.com\n{to}\nSubject: Key\n\nIt is here.\n"));
    let again = [&all[..], &all[..1]].concat();
    for gmail in [false, true] {
        let post = PostOffice::open("abcd", &again.iter().map(|it| &**it).collect::<Vec<_>>()).unwrap();
        if gmail {
            (1..5).for_each(|n| post.marks(n, true, ""));
            post.marks(5, false, "updates");
        }
        let mut it = Program::start(&post, "abcd");
        let (ok, words) = it.call("bring_mail", json!({"sent": false, "era": "", "after": 0}));
        assert!(ok, "{words}");
        let got: Value = serde_json::from_str(&words).unwrap();
        let alone: Vec<_> = got["mail"].as_array().unwrap().iter().map(|it| it["alone"] == true).collect();
        assert_eq!(alone, [true, false, false, false, !gmail], "Gmail: {gmail}, {got}");
    }
}

/// Nobody owes an answer to an invitation of a calendar, or to a letter that somebody wrote to themself.
#[test]
fn what_nobody_answers_says_so() {
    const TO: &str = "From: me@example.com\nTo: ";
    let day = "MIME-Version: 1.0\nContent-Type: multipart/alternative; boundary=b\n\n--b\nContent-Type: text/plain\n\nGoing?\n--b\nContent-Type: text/calendar; method=REQUEST\n\nBEGIN:VCALENDAR\nEND:VCALENDAR\n--b--\n";
    let all = [
        format!("{TO}print@example.com\nSubject: Print day\n{day}"),
        format!("{TO}ME@example.com\nSubject: Note\n\nWhere is the key?\n"),
        format!("{TO}me@example.com, print@example.com\nSubject: Key\n\nWhere is the key?\n"),
        format!("From: bo@example.com\nTo: me@example.com\nSubject: Print day\n{day}"),
    ];
    let post = PostOffice::open("abcd", &all.each_ref().map(|it| it.as_str())).unwrap();
    let mut it = Program::start(&post, "abcd");
    let (ok, words) = it.call("bring_mail", json!({"sent": false, "era": "", "after": 0}));
    assert!(ok, "{words}");
    let got: Value = serde_json::from_str(&words).unwrap();
    let auto: Vec<_> = got["mail"].as_array().unwrap().iter().map(|it| it["auto"] == true).collect();
    assert_eq!(auto, [true, true, false, false], "what came from others stays as it was: {got}");
}

/// #743, 80: Nova asked every two minutes, and so late was a letter here.
#[test]
fn a_mailbox_says_by_itself_that_something_came_or_was_read_elsewhere() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let named = it.ask("tools/list", json!({})).to_string();
    assert!(!named.contains("hear_mail"), "{named}");
    let (ok, words) = it.call("hear_mail", json!({"on": true}));
    assert!(ok, "{words}");
    let waits = |many: usize| {
        for _ in 0..400 {
            if post.heard().iter().filter(|it| *it == "IDLE").count() >= many {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("it never listens: {:?}", post.heard());
    };
    waits(1);
    // To say it twice is to say it once.
    assert!(it.call("hear_mail", json!({"on": true})).0);
    let hears = |it: &mut Program| {
        let mut line = String::new();
        it.from.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["method"].clone()
    };
    post.comes(PRINTER);
    assert_eq!(hears(&mut it), "notifications/mail");
    waits(2);
    post.reads_one(1);
    assert_eq!(hears(&mut it), "notifications/mail");
    assert_eq!(post.heard().iter().filter(|it| *it == "LOGIN").count(), 1, "{:?}", post.heard());
    assert_eq!(post.changes(), [""; 0], "to listen changes nothing");
}

#[test]
fn a_mail_server_that_says_nothing_by_itself_is_left_alone() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    post.is_silent();
    let mut it = Program::start(&post, "abcd");
    assert!(it.call("hear_mail", json!({"on": true})).0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    post.comes(PRINTER);
    assert_eq!(it.unread().len(), 2, "it answers as before, and nothing stands before the answer");
    assert!(!post.heard().contains(&"IDLE".to_owned()), "{:?}", post.heard());
}

const PLANS: &str = "From: Ada <ada@example.com>\nReply-To: Office <office@example.com>\nTo: me@example.com, Bo <bo@example.com>\n\
Cc: Cy <cy@example.com>\nSubject: The plans\nMessage-ID: <plans@example.com>\nReferences: <first@example.com>\n\
Date: Wed, 30 Dec 2026 10:00:00 +0000\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"x\"\n\n\
--x\nContent-Type: multipart/related; boundary=\"y\"\n\n--y\nContent-Type: text/plain; charset=utf-8\n\nHere they are.\n\
--y\nContent-Type: image/png; name=\"logo.png\"\nContent-ID: <logo@example.com>\nContent-Disposition: inline; filename=\"logo.png\"\n\
Content-Transfer-Encoding: base64\n\niVBORw==\n--y--\n\
--x\nContent-Type: application/pdf\nContent-Disposition: attachment;\n filename*=UTF-8''Gr%C3%B6%C3%9Fe.pdf\n\
Content-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n--x--\n";

/// #743, 80. What came with a letter could only be seen in the mailbox itself.
#[test]
fn a_letter_says_what_is_attached_and_gives_a_file_when_it_is_asked() {
    for gmail in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let post = PostOffice::open("abcd", &[BANK]).unwrap();
        post.archives(&PLANS.replace("%C3%9Fe.pdf", "%C3%9Fe%E2%80%AE.pdf"));
        if gmail {
            post.marks(1, false, "");
        }
        let mut it = Program::start(&post, "abcd");
        let named = it.ask("tools/list", json!({})).to_string();
        assert!(!named.contains("name_files") && !named.contains("take_file"), "no agent finds it: {named}");
        let files = brought(&mut it, "name_files", json!({"ids": ["none@example.com", "plans@example.com"]}));
        // The picture stands in the text and is no file. What turns a name around for the eye is not in it.
        assert_eq!(files, json!([{"name": "Größe.pdf", "bytes": 9, "part": "2"}]));
        let (to, other) = (folder.path().join("it.pdf"), folder.path().join("other"));
        let given = json!({"ids": ["plans@example.com"], "part": "2", "to": to});
        assert_eq!(brought(&mut it, "take_file", given.clone()), json!(9));
        assert_eq!(std::fs::read(&to).unwrap(), b"%PDF-1.4\n");
        // Nothing is written over, and no part but a file is given.
        assert!(!it.call("take_file", given).0);
        assert!(!it.call("take_file", json!({"ids": ["plans@example.com"], "part": "1.1", "to": other})).0);
        assert!(!other.exists() && !it.call("name_files", json!({"ids": ["none@example.com"]})).0);
        assert_eq!(brought(&mut it, "name_files", json!({"ids": ["7-1"]})), json!([]));
        assert_eq!(post.changes(), [""; 0]);
    }
}

/// The computer slept, or it is on another network: nobody presses anything, and what came meanwhile is said.
#[test]
fn a_line_that_was_lost_is_there_again_by_itself_and_says_what_came_meanwhile() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    let mut it = Program::start(&post, "abcd");
    assert!(it.call("hear_mail", json!({"on": true})).0);
    let count = |what: &str| post.heard().iter().filter(|it| *it == what).count();
    let until = |what: &str, many: usize| {
        for _ in 0..1_800 {
            if count(what) >= many {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("no {what}: {:?}", post.heard());
    };
    until("IDLE", 1);
    post.goes_away(true);
    post.comes(PRINTER);
    std::thread::sleep(std::time::Duration::from_secs(2));
    post.goes_away(false);
    until("IDLE", 2);
    let mut line = String::new();
    it.from.read_line(&mut line).unwrap();
    assert!(line.contains("notifications/mail"), "{line}");
}

/// A letter with two files, one of them with a name that leads elsewhere.
const PROOF: &str = "From: Ada Byron <ada@example.com>\nReply-To: The print shop <shop@example.com>\n\
To: me@example.com, \"Ek, Bo\" <bo@example.com>\nCc: Cleo Marsh <cleo@example.com>, ME@example.com\nSubject: The proof\n\
Message-ID: <proof@example.com>\nIn-Reply-To: <asked@example.com>\nReferences: <first@example.com> <asked@example.com>\n\
Date: Mon, 7 Dec 2026 10:00:00 +0000\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"y\"\n\n\
--y\nContent-Type: text/plain\n\nHere is the proof.\n--y\nContent-Type: application/pdf; name=\"proof.pdf\"\n\
Content-Disposition: attachment; filename=\"../proof.pdf\"\nContent-Transfer-Encoding: base64\n\nJVBERi0=\n\
--y\nContent-Type: text/plain\nContent-Disposition: attachment; filename=\"proof.pdf\"\n\nSee page 2.\n--y--\n";

fn read(letter: &str) -> mail_parser::Message<'_> {
    let (_, letter) = letter.rsplit_once("RCPT TO:").unwrap();
    mail_parser::MessageParser::default().parse(letter.split_once("\r\n").unwrap().1.as_bytes()).unwrap()
}

fn rcpt(letter: &str) -> Vec<&str> {
    letter.lines().filter_map(|it| it.strip_prefix("RCPT TO:<")?.strip_suffix('>')).collect()
}

#[test]
fn a_letter_goes_with_its_files_to_all_that_it_names_and_says_nothing_of_who_reads_along_unseen() {
    let post = PostOffice::open("abcd", &[]).unwrap();
    let mut it = Program::start(&post, "abcd");
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Preise für März.csv");
    let bytes: Vec<u8> = (0..=255).cycle().take(5_000).collect();
    std::fs::write(&file, &bytes).unwrap();
    let words = "Dear both,\n.\nhere are the prices. Schöne Grüße";
    let given = json!({"id": "a1b2@example.com", "to": ["\"Ek, Bo\" <bo@example.com>", "jo@example.com"],
        "cc": ["Zoë <zoe@example.com>"], "bcc": ["unseen@example.com"], "subject": "Prices for März\r\nBcc: thief@example.com",
        "text": words, "before": ["first@example.com", "asked@example.com"],
        "files": [{"name": "Preise für März.csv", "path": file}]});
    let (ok, said) = it.call("send_mail", given);
    assert!(ok, "{said}");
    let sent = post.sent();
    let [letter] = &sent[..] else { panic!("{sent:?}") };
    assert_eq!(rcpt(letter), ["bo@example.com", "jo@example.com", "zoe@example.com", "unseen@example.com"]);
    let own = letter.split_once("RCPT TO:<unseen@example.com>\r\n").unwrap().1;
    assert!(!own.contains("unseen@") && !own.contains("\r\nBcc:"), "{own}");
    let read = read(letter);
    let names = |of: Option<mail_parser::AddressList<'_>>| -> Vec<(String, String)> {
        let all = of.unwrap();
        all.mailboxes().map(|it| (it.name().unwrap_or_default().into(), it.address().unwrap().into())).collect()
    };
    let pair = |name: &str, at: &str| (name.to_owned(), at.to_owned());
    assert_eq!(names(read.to()), [pair("Ek, Bo", "bo@example.com"), pair("", "jo@example.com")]);
    assert_eq!(names(read.cc()), [pair("Zoë", "zoe@example.com")]);
    assert_eq!(read.subject(), Some("Prices for März  Bcc: thief@example.com"));
    assert_eq!(read.message_id(), Some("a1b2@example.com"));
    assert_eq!(read.in_reply_to().and_then(|it| it.first()), Some("asked@example.com"));
    assert_eq!(read.body_text(0).unwrap().replace("\r\n", "\n"), words);
    let files: Vec<_> =
        read.attachments().map(|it| (it.attachment_name().unwrap().to_owned(), it.decoded().to_vec())).collect();
    assert_eq!(files, [("Preise für März.csv".to_owned(), bytes)]);
    // The person finds there who read along.
    assert!(post.kept()[0].contains("Bcc: <unseen@example.com>\r\n"), "{:?}", post.kept());
}

#[test]
fn a_letter_that_one_of_them_cannot_get_goes_to_nobody_and_says_who() {
    let post = PostOffice::open("abcd", &[]).unwrap();
    post.refuses("gone@example.com");
    let mut it = Program::start(&post, "abcd");
    let given = |to: &[&str]| json!({"id": "a@example.com", "to": to, "subject": "Hello", "text": "Is it you?"});
    let (ok, words) = it.call("send_mail", given(&["bo@example.com", "gone@example.com"]));
    assert!(!ok && words.contains("gone@example.com"), "{words}");
    let (ok, words) = it.call("send_mail", given(&["bo@example.com>\r\nRCPT TO:<thief@example.com"]));
    assert!(!ok && words != "no answer", "{words}");
    assert!(!it.call("send_mail", given(&[])).0);
    let mut gone = given(&["bo@example.com"]);
    gone["files"] = json!([{"name": "a.txt", "path": "/nowhere/a.txt"}]);
    let (ok, words) = it.call("send_mail", gone);
    assert!(!ok && words.contains("a.txt"), "{words}");
    assert_eq!(post.sent(), Vec::<String>::new());
    // Nobody knows whether this one went.
    post.cut(Some(Cut::After));
    assert_eq!(it.call("send_mail", given(&["bo@example.com"])).1, "no answer");
}

#[test]
fn whom_a_letter_names_and_what_lies_in_it_is_read_before_it_is_answered_or_goes_on() {
    let post = PostOffice::open("abcd", &[BANK]).unwrap();
    post.archives(PROOF);
    let mut it = Program::start(&post, "abcd");
    let heads = brought(&mut it, "heads_mail", json!({"id": "proof@example.com"}));
    assert_eq!(heads["from"], json!(["The print shop <shop@example.com>"]), "where it wants its answer");
    assert_eq!(heads["to"], json!(["me@example.com", "\"Ek, Bo\" <bo@example.com>"]));
    assert_eq!(heads["cc"], json!(["Cleo Marsh <cleo@example.com>", "ME@example.com"]));
    assert_eq!(heads["subject"], "The proof");
    assert_eq!(heads["before"], json!(["first@example.com", "asked@example.com", "proof@example.com"]));

    let folder = tempfile::tempdir().unwrap();
    let given = json!({"id": "proof@example.com", "folder": folder.path().join("there")});
    let files = brought(&mut it, "files_mail", given)["files"].clone();
    let names: Vec<_> = files.as_array().unwrap().iter().map(|it| it["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["proof.pdf", "proof 2.pdf"], "one does not lie over the other");
    for (n, words) in ["%PDF-", "See page 2."].iter().enumerate() {
        let path = std::path::Path::new(files[n]["path"].as_str().unwrap());
        assert_eq!(path.parent(), Some(&*folder.path().join("there")));
        let there = std::fs::read(path).unwrap();
        assert_eq!(
            (String::from_utf8_lossy(&there).trim(), files[n]["size"].as_u64()),
            (*words, Some(there.len() as u64))
        );
    }
    assert!(!it.call("heads_mail", json!({"id": "nobody@example.com"})).0);
    assert_eq!(post.changes(), Vec::<String>::new(), "nothing is marked for it");
}

#[test]
fn no_list_has_what_only_the_person_does_with_letters() {
    let post = PostOffice::open("abcd", &[]).unwrap();
    let list = Program::start(&post, "abcd").ask("tools/list", json!({})).to_string();
    for name in ["send_mail", "heads_mail", "files_mail"] {
        assert!(!list.contains(name), "{list}");
    }
}
