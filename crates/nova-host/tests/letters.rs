//! Letters that the person writes: the real mailbox program, and a pretended mail server on this computer.
#![allow(clippy::unwrap_used)]

use crate::{brain::mailbox, desk::*};
use nova_mcp::pretend_post::{Cut, PostOffice};
use nova_model::{
    brain::{AskBrain, Entry, GotBrain, Look, Talk, Which},
    servers::{DoServer, Works},
    wrote::{Begins, DoLetter, Says, Stage, Wrote},
    *,
};
use std::{fs, path::Path, time::Duration};
use uuid::Uuid;

const PROOF: &str = "From: Ada Byron <ada@example.com>\nTo: me@example.com, Bo Ek <bo@example.com>\nCc: Cleo Marsh <cleo@example.com>\n\
Subject: The proof\nMessage-ID: <proof@example.com>\nMIME-Version: 1.0\n\
Content-Type: multipart/mixed; boundary=\"y\"\n\n--y\nContent-Type: text/plain\n\nHere is the proof. Can you look at page two?\n\
--y\nContent-Type: text/plain\nContent-Disposition: attachment; filename=\"proof.txt\"\n\nPage two has a mistake.\n--y--\n";

const LEASE: &str = "From: Bo Ek <bo@example.com>\nTo: me@example.com\nSubject: The lease\nMessage-ID: <lease@example.com>\n\
MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"x\"\n\n--x\nContent-Type: text/plain\n\nIt is signed.\n--x\n\
Content-Type: application/pdf\nContent-Disposition: attachment; filename=\"lease.txt\"\n\nThe barn.\n--x--\n";

struct Desk {
    w: Window,
    asks: u64,
    feed: String,
}

impl Desk {
    async fn open(at: &Path, post: &PostOffice) -> Self {
        let mut w = Window::open(at);
        let id = mailbox(&mut w, post).await.unwrap();
        let mut it = Self { w, asks: 900, feed: format!("mail:{id}") };
        it.ask(AskBrain::Now).await.unwrap();
        it
    }

    async fn ask(&mut self, ask: AskBrain) -> Result<GotBrain, No> {
        self.asks += 1;
        let (id, had) = (self.asks, self.w.no.len() + self.w.got.len());
        self.w.send(Up::Get { id, get: Get::Inbox(ask) });
        self.w.until("the inbox", |w| w.no.len() + w.got.len() > had).await;
        match self.w.no.pop() {
            Some(no) => Err(no),
            None => match self.w.got.last() {
                Some(Got::Inbox(it)) => Ok(it.clone()),
                it => panic!("{it:?}"),
            },
        }
    }

    async fn does(&mut self, it: DoLetter) -> Result<(), No> {
        self.ask(AskBrain::Letter(it)).await.map(drop)
    }

    async fn begins(&mut self, begins: Begins, talk: Option<i64>) -> Wrote {
        let it = DoLetter::Begin { id: Uuid::now_v7(), feed: self.feed.clone(), begins, talk };
        let GotBrain::Letter(it) = self.ask(AskBrain::Letter(it)).await.unwrap() else { panic!("no letter") };
        *it
    }

    async fn stream(&mut self, which: Which) -> brain::Stream {
        let look = Look { which, count: 50, ..Look::default() };
        let GotBrain::Stream(it) = self.ask(AskBrain::Look(look)).await.unwrap() else { panic!("no stream") };
        it
    }

    async fn talk(&mut self, title: &str) -> Talk {
        let all = self.stream(Which::Open).await.talks;
        all.iter().find(|it| it.title == title).unwrap_or_else(|| panic!("{all:?}")).clone()
    }

    async fn words(&mut self, talk: i64) -> Vec<Entry> {
        let GotBrain::Talk { entries, .. } = self.ask(AskBrain::Talk(talk)).await.unwrap() else { panic!("no talk") };
        entries
    }

    async fn letter(&mut self, id: Uuid) -> Option<Wrote> {
        self.stream(Which::Open).await.wrote.into_iter().find(|it| it.id == id)
    }

    async fn comes(&mut self, id: Uuid, is: impl Fn(&Wrote) -> bool) -> Wrote {
        for _ in 0..400 {
            if let Some(it) = self.letter(id).await.filter(|it| is(it)) {
                return it;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("never so: {:?}", self.letter(id).await);
    }
}

fn rcpt(letter: &str) -> Vec<&str> {
    letter.lines().filter_map(|it| it.strip_prefix("RCPT TO:<")?.strip_suffix('>')).collect()
}

fn read(letter: &str) -> mail_parser::Message<'_> {
    let (_, letter) = letter.rsplit_once("RCPT TO:").unwrap();
    mail_parser::MessageParser::default().parse(letter.split_once("\r\n").unwrap().1.as_bytes()).unwrap()
}

fn says(it: &Wrote, text: &str) -> Says {
    Says { text: text.into(), ..it.says.clone() }
}

#[tokio::test]
async fn an_answer_waits_a_moment_after_send_and_goes_once_and_stands_in_its_talk() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await;
    // Its question comes a moment after the letter itself.
    let mut stream = s.stream(Which::Open).await;
    for _ in 0..400 {
        if !stream.letters.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        stream = s.stream(Which::Open).await;
    }
    assert_eq!((stream.writes, stream.letters.len()), (true, 1));
    let it = s.begins(Begins::Answer, Some(talk.id)).await;
    assert_eq!((&*it.says.to, &*it.says.subject), (&["Ada Byron <ada@example.com>".to_owned()][..], "Re: The proof"));
    assert_eq!((it.talk, it.stage, it.says.cc.len(), &*it.lacks), (Some(talk.id), Stage::Draft, 0, ""));
    s.does(DoLetter::Send { id: it.id, says: says(&it, "Page two is wrong, the rest is fine.") }).await.unwrap();
    let held = s.letter(it.id).await.unwrap();
    assert!(matches!(held.stage, Stage::Holds(at) if at > held.at), "{held:?}");
    assert_eq!(post.sent(), Vec::<String>::new());
    // Send twice is one letter.
    s.does(DoLetter::Send { id: it.id, says: held.says.clone() }).await.unwrap();
    // The words of the last press are those that go.
    s.does(DoLetter::Send { id: it.id, says: says(&it, "Page two is wrong. The rest is fine.") }).await.unwrap();
    let there = s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(there.says.text, "", "its words lie in its talk now, and nowhere else");
    let sent = post.sent();
    let [letter] = &sent[..] else { panic!("{sent:?}") };
    assert_eq!(rcpt(letter), ["ada@example.com"]);
    assert_eq!(read(letter).in_reply_to().and_then(|it| it.first()), Some("proof@example.com"));
    // It is there without a look, and nobody waits any more.
    let all = s.words(talk.id).await;
    let last = all.last().unwrap();
    assert!(all.len() == 2 && last.mine && last.text.contains("Page two is wrong. The rest"), "{all:?}");
    let stream = s.stream(Which::Open).await;
    assert_eq!((stream.waits, stream.letters.len()), (0, 0), "its card is over, too");
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(post.sent().len(), 1);
}

#[tokio::test]
async fn a_letter_that_is_taken_back_in_time_goes_nowhere_and_is_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    assert_eq!(it.says, Says::default());
    let says = Says {
        to: vec!["Bo Ek <bo@example.com>".into()],
        cc: vec!["cleo@example.com".into()],
        subject: "The harvest".into(),
        text: "We begin on Thursday.".into(),
        ..Says::default()
    };
    s.does(DoLetter::Send { id: it.id, says: says.clone() }).await.unwrap();
    s.does(DoLetter::Back(it.id)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    let back = s.letter(it.id).await.unwrap();
    assert_eq!((back.stage, back.says, post.sent().len()), (Stage::Draft, says.clone(), 0));
    // Once it went there is nothing to take back, and nobody says that there was.
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(s.does(DoLetter::Back(it.id)).await.unwrap_err().code, NoCode::Late);
    // What nobody wants any more is gone.
    let other = s.begins(Begins::New, None).await;
    s.does(DoLetter::Drop(other.id)).await.unwrap();
    assert_eq!(s.letter(other.id).await, None);
}

#[tokio::test]
async fn a_letter_that_was_begun_is_still_there_after_a_restart_with_its_files() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    fs::write(folder.path().join("kept-keys"), "{}").unwrap();
    let prices = folder.path().join("prices.csv");
    fs::write(&prices, "Tea,2\nRye,3\n").unwrap();
    let host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    let it = s.begins(Begins::All, Some(talk)).await;
    assert_eq!(it.says.to, ["Ada Byron <ada@example.com>", "Bo Ek <bo@example.com>"]);
    assert_eq!(it.says.cc, ["Cleo Marsh <cleo@example.com>"]);
    let says = Says { text: "Dear both,\n\nhere are".into(), ..it.says.clone() };
    s.does(DoLetter::Keep { id: it.id, says: says.clone() }).await.unwrap();
    s.does(DoLetter::File { id: it.id, path: prices.display().to_string(), gift: false }).await.unwrap();
    // What one does with it afterwards changes nothing of the letter.
    fs::remove_file(&prices).unwrap();
    let was = s.letter(it.id).await.unwrap();
    let (feed, asks) = (s.feed.clone(), s.asks);
    drop(s);
    drop(host);

    let _host = Engine::quick(folder.path());
    let mut s = Desk { w: Window::open(folder.path()), asks, feed };
    let there = s.letter(it.id).await.unwrap();
    assert_eq!((&there, &there.says), (&was, &says));
    let files: Vec<_> = there.files.iter().map(|it| (&*it.name, it.size)).collect();
    assert_eq!(files, [("prices.csv", 12)]);
    s.w.until("it works", |w| w.servers.values().any(|it| it.works == Works::Yes)).await;
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    let sent = post.sent();
    assert_eq!(rcpt(&sent[0]), ["ada@example.com", "bo@example.com", "cleo@example.com"]);
    let letter = read(&sent[0]);
    let files: Vec<_> = letter.attachments().map(|it| it.decoded().to_vec()).collect();
    assert_eq!(files, [b"Tea,2\nRye,3\n"]);
}

#[tokio::test]
async fn a_letter_that_was_held_when_nova_ended_goes_once_when_it_is_back() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("kept-keys"), "{}").unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    let to = vec!["bo@example.com".into()];
    s.does(DoLetter::Send { id: it.id, says: Says { to, text: "Hello".into(), ..Says::default() } }).await.unwrap();
    let (feed, asks) = (s.feed.clone(), s.asks);
    drop(s);
    drop(host);
    assert_eq!(post.sent().len(), 0);
    let _host = Engine::quick(folder.path());
    let mut s = Desk { w: Window::open(folder.path()), asks, feed };
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(post.sent().len(), 1);
}

#[tokio::test]
async fn a_letter_of_which_nobody_knows_whether_it_went_never_goes_again_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    let to = vec!["bo@example.com".into()];
    let says = Says { to, subject: "The key".into(), text: "It lies under the stone.".into(), ..Says::default() };
    post.cut(Some(Cut::After));
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| it.stage == Stage::Unknown).await;
    post.cut(None);
    tokio::time::sleep(Duration::from_millis(900)).await;
    s.ask(AskBrain::Now).await.unwrap();
    assert_eq!((post.sent().len(), s.letter(it.id).await.unwrap().stage), (1, Stage::Unknown));
    // As soon as it lies among what was sent one knows it.
    let (_, letter) = post.sent()[0].split_once("\r\n").map(|(a, b)| (a.to_owned(), b.replace("\r\n", "\n"))).unwrap();
    post.writes(&letter);
    s.ask(AskBrain::Now).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
}

#[tokio::test]
async fn a_letter_that_could_not_go_is_a_draft_again_and_says_why() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    post.refuses("gone@example.com");
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    let to = |at: &str| Says { to: vec![at.into()], text: "Hello".into(), ..Says::default() };
    s.does(DoLetter::Send { id: it.id, says: to("gone@example.com") }).await.unwrap();
    let back = s.comes(it.id, |it| !it.wrong.is_empty()).await;
    assert!(back.stage == Stage::Draft && back.wrong.contains("gone@example.com"), "{back:?}");
    // What cannot go at all is said at once, and stays.
    for says in [to("bo at home"), Says::default()] {
        assert_eq!(s.does(DoLetter::Send { id: it.id, says }).await.unwrap_err().code, NoCode::Invalid);
    }
    let large = folder.path().join("film.mov");
    fs::File::create(&large).unwrap().set_len(26_000_000).unwrap();
    let no = s.does(DoLetter::File { id: it.id, path: large.display().to_string(), gift: false }).await.unwrap_err();
    assert!(no.words.contains("25 MB"), "{no:?}");
    let it = s.letter(it.id).await.unwrap();
    assert_eq!((it.files.len(), post.sent().len()), (0, 0));
}

#[tokio::test]
async fn a_letter_goes_on_to_somebody_else_with_its_words_and_its_files() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    let it = s.begins(Begins::Forward, Some(talk)).await;
    assert_eq!((it.says.to.len(), &*it.says.subject), (0, "Fwd: The proof"));
    for words in ["\n\nFrom: Ada Byron <ada@example.com>\n", "Subject: The proof\n", "Can you look at page two?"] {
        assert!(it.says.text.contains(words), "{words}: {}", it.says.text);
    }
    let it = s.comes(it.id, |it| !it.comes).await;
    assert_eq!(it.files.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["proof.txt"]);
    let says = Says { to: vec!["dan@example.com".into()], text: format!("Look.{}", it.says.text), ..it.says.clone() };
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    let sent = post.sent();
    let letter = read(&sent[0]);
    let files: Vec<_> =
        letter.attachments().map(|it| String::from_utf8_lossy(&it.decoded()).trim().to_owned()).collect();
    assert_eq!((rcpt(&sent[0]), files), (vec!["dan@example.com"], vec!["Page two has a mistake.".to_owned()]));
    assert!(letter.in_reply_to().is_none(), "it is the beginning of another talk");
}

#[tokio::test]
async fn a_letter_is_begun_also_while_its_mailbox_does_not_answer_and_the_names_come_later() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    post.goes_away(true);
    let all = s.begins(Begins::All, Some(talk)).await;
    assert_eq!((all.says.to.len(), &*all.says.subject), (0, "Re: The proof"));
    assert!(all.wrong.contains("isn't responding"), "{all:?}");
    let on = s.begins(Begins::Forward, Some(talk)).await;
    assert!(on.says.text.contains("Can you look at page two?") && !on.comes && on.files.is_empty(), "{on:?}");
    assert!(on.wrong.contains("attachments"), "{on:?}");
    // What one writes is kept, and one person can be named by hand.
    let says = Says { text: "Dear both".into(), ..all.says.clone() };
    s.does(DoLetter::Keep { id: all.id, says }).await.unwrap();
    let says = Says { to: vec!["dan@example.com".into()], text: format!("Look.{}", on.says.text), ..on.says.clone() };
    s.does(DoLetter::Keep { id: on.id, says: says.clone() }).await.unwrap();
    assert_eq!(s.letter(all.id).await.unwrap().says.text, "Dear both");

    post.goes_away(false);
    for it in [&all, &on] {
        let again = DoLetter::Begin { id: it.id, feed: it.feed.clone(), begins: it.begins, talk: Some(talk) };
        s.does(again).await.unwrap();
    }
    let all = s.letter(all.id).await.unwrap();
    assert_eq!(all.says.to, ["Ada Byron <ada@example.com>", "Bo Ek <bo@example.com>"]);
    assert_eq!((&*all.says.cc, &*all.says.text), (&["Cleo Marsh <cleo@example.com>".to_owned()][..], "Dear both"));
    assert_eq!((&*all.wrong, &*all.before), ("", &["proof@example.com".to_owned()][..]));
    let on = s.comes(on.id, |it| !it.files.is_empty()).await;
    assert_eq!((on.says, &*on.wrong, on.comes, &*on.lacks), (says, "", false, ""));
}

#[tokio::test]
async fn a_forward_whose_files_were_coming_when_nova_ended_says_so_and_can_go() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    fs::write(folder.path().join("kept-keys"), "{}").unwrap();
    let host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    let it = s.begins(Begins::Forward, Some(talk)).await;
    let it = s.comes(it.id, |it| !it.comes).await;
    let (feed, asks) = (s.feed.clone(), s.asks);
    drop(s);
    drop(host);
    // So it lay there as long as they were on their way.
    let half = Wrote { files: vec![], comes: true, lacks: "proof@example.com".into(), ..it.clone() };
    nova_brain::Brain::open(&folder.path().join("brain.db")).unwrap().keeps_letter(&half).unwrap();

    let _host = Engine::quick(folder.path());
    let mut s = Desk { w: Window::open(folder.path()), asks, feed };
    let there = s.letter(it.id).await.unwrap();
    assert!(!there.comes && there.wrong.contains("attachments are missing"), "{there:?}");
    s.w.until("it works", |w| w.servers.values().any(|it| it.works == Works::Yes)).await;
    // They can still come, and without them it goes, too.
    let again = DoLetter::Begin { id: it.id, feed: it.feed.clone(), begins: it.begins, talk: Some(talk) };
    s.does(again).await.unwrap();
    let there = s.comes(it.id, |it| !it.files.is_empty()).await;
    assert_eq!((&*there.wrong, there.files.len()), ("", 1));
    let says = Says { to: vec!["dan@example.com".into()], ..there.says };
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
}

fn to_bo() -> Says {
    Says {
        to: vec!["bo@example.com".into()],
        subject: "The harvest".into(),
        text: "We begin on Thursday.".into(),
        ..Says::default()
    }
}

#[tokio::test]
async fn a_store_that_takes_nothing_is_not_asked_without_a_pause_and_the_letter_goes_once_later() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    let store = rusqlite::Connection::open(folder.path().join("brain.db")).unwrap();
    // Each try leaves a line there, though it is refused.
    let refuses = "CREATE TABLE tries (at); CREATE TRIGGER full BEFORE UPDATE ON wrote WHEN NEW.it LIKE '%\"goes\"%'
        BEGIN INSERT INTO tries VALUES (1); SELECT RAISE(FAIL, 'the disk is full'); END";
    store.execute_batch(refuses).unwrap();
    s.does(DoLetter::Send { id: it.id, says: to_bo() }).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let tries: i64 = store.query_row("SELECT count(*) FROM tries", [], |r| r.get(0)).unwrap();
    assert!((1..=3).contains(&tries), "{tries} tries");
    assert!(post.sent().is_empty(), "nothing goes of which Nova cannot note that it goes");
    store.execute_batch("DROP TRIGGER full").unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(post.sent().len(), 1);
}

#[tokio::test]
async fn a_clock_that_jumps_sends_nothing_late_and_holds_nothing_for_hours() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let hour = 3_600_000;
    for shift in [-hour, hour] {
        let it = s.begins(Begins::New, None).await;
        s.does(DoLetter::Send { id: it.id, says: to_bo() }).await.unwrap();
        // The lid was closed for an hour, or somebody set the clock back by one.
        let mut held = s.letter(it.id).await.unwrap();
        let Stage::Holds(at) = held.stage else { panic!("{held:?}") };
        held.stage = Stage::Holds(at + shift);
        nova_brain::Brain::open(&folder.path().join("brain.db")).unwrap().keeps_letter(&held).unwrap();
        let there = s.comes(it.id, |it| !matches!(it.stage, Stage::Holds(_) | Stage::Goes)).await;
        if shift < 0 {
            assert_eq!((there.stage, post.sent().len()), (Stage::Draft, 0), "{there:?}");
            assert!(there.wrong.contains("back in your drafts") && there.says == to_bo(), "{there:?}");
        } else {
            assert!(matches!(there.stage, Stage::Sent(_)) && post.sent().len() == 1, "{there:?}");
        }
    }
}

#[tokio::test]
async fn a_letter_that_was_going_when_nova_ended_never_goes_again_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    fs::write(folder.path().join("kept-keys"), "{}").unwrap();
    let host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    s.does(DoLetter::Keep { id: it.id, says: to_bo() }).await.unwrap();
    let it = s.letter(it.id).await.unwrap();
    let (feed, asks) = (s.feed.clone(), s.asks);
    drop(s);
    drop(host);
    let going = Wrote { stage: Stage::Goes, ..it.clone() };
    nova_brain::Brain::open(&folder.path().join("brain.db")).unwrap().keeps_letter(&going).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk { w: Window::open(folder.path()), asks, feed };
    s.w.until("it works", |w| w.servers.values().any(|it| it.works == Works::Yes)).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let there = s.letter(it.id).await.unwrap();
    assert_eq!((there.stage, &there.says, post.sent().len()), (Stage::Unknown, &to_bo(), 0));
    // The person can look in their mailbox, and send it again.
    s.does(DoLetter::Send { id: it.id, says: there.says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(post.sent().len(), 1);
}

#[tokio::test]
async fn an_update_waits_for_a_letter_that_is_just_going() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    post.thinks(Duration::from_millis(1_200));
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    s.does(DoLetter::Send { id: it.id, says: to_bo() }).await.unwrap();
    s.comes(it.id, |it| it.stage == Stage::Goes).await;
    let mut asks = crate::leave::Asks::of(folder.path(), &std::env::current_exe().unwrap()).await;
    assert_eq!(asks.hears().await, Stays::Until { threads: 1, terminals: 0 });
    asks.until(Stays::Leaves).await;
    assert_eq!(post.sent().len(), 1);
}

#[tokio::test]
async fn a_file_that_was_dropped_just_before_send_goes_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    let files: Vec<_> = (0..8).map(|n| folder.path().join(format!("plan {n}.pdf"))).collect();
    files.iter().for_each(|it| fs::write(it, vec![b'x'; 2_000_000]).unwrap());
    // Nobody waits for one answer before the next thing is done.
    let all = files.iter().map(|at| DoLetter::File { id: it.id, path: at.display().to_string(), gift: false });
    let had = s.w.no.len() + s.w.got.len();
    for (n, it) in (7_000..).zip(all.chain([DoLetter::Send { id: it.id, says: to_bo() }])) {
        s.w.send(Up::Get { id: n, get: Get::Inbox(AskBrain::Letter(it)) });
    }
    s.w.until("all of it", |w| w.no.len() + w.got.len() == had + 9).await;
    assert_eq!(s.w.no, []);
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!(read(&post.sent()[0]).attachments().count(), 8);
}

#[tokio::test]
async fn a_forward_that_has_not_all_of_the_letter_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let long = format!(
        "{}{}\n",
        "From: Ada Byron <ada@example.com>\nTo: me@example.com\nSubject: The report\nMessage-ID: <report@example.com>\n\n",
        "The orchard had a good year, and the plums were early.\n".repeat(900)
    );
    let nameless = LEASE.replace("; filename=\"lease.txt\"", "");
    let post = PostOffice::open("abcd", &[&long, &nameless]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    for (title, words) in [("The report", "Only the beginning"), ("The lease", "unnamed file")] {
        let talk = s.talk(title).await.id;
        let it = s.begins(Begins::Forward, Some(talk)).await;
        let it = s.comes(it.id, |it| !it.comes).await;
        let note = serde_json::to_value(&it).unwrap()["note"].as_str().unwrap_or_default().to_owned();
        assert!(note.contains(words), "{title}: {note}");
        assert_eq!(it.wrong, "", "nothing went wrong");
    }
}

#[tokio::test]
async fn who_shows_no_letters_of_the_person_gets_none() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    s.does(DoLetter::Keep { id: it.id, says: to_bo() }).await.unwrap();
    let look = Look { count: 50, ..Look::default() };
    let mut plain = serde_json::to_value(look).unwrap();
    plain["bare"] = true.into();
    let look = serde_json::from_value(plain).unwrap();
    let GotBrain::Stream(it) = s.ask(AskBrain::Look(look)).await.unwrap() else { panic!("no stream") };
    assert_eq!((it.wrote.len(), it.writes), (0, false));
}

/// Every file below it that has these words.
fn having(folder: &Path, words: &str) -> Vec<String> {
    let mut all = vec![];
    for it in fs::read_dir(folder).unwrap().flatten() {
        let path = it.path();
        if path.is_dir() {
            all.extend(having(&path, words));
        } else if fs::read(&path).is_ok_and(|it| it.windows(words.len()).any(|it| it == words.as_bytes())) {
            all.push(path.display().to_string());
        }
    }
    all
}

#[tokio::test]
async fn a_letter_that_was_thrown_away_is_nowhere_any_more() {
    const SECRET: &str = "The surprise is under the pear tree";
    let (folder, own) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    let note = own.path().join("note.txt");
    fs::write(&note, SECRET).unwrap();
    let it = s.begins(Begins::Answer, Some(talk)).await;
    for n in [12, 20, SECRET.len()] {
        s.does(DoLetter::Keep { id: it.id, says: says(&it, &SECRET[..n]) }).await.unwrap();
    }
    s.does(DoLetter::File { id: it.id, path: note.display().to_string(), gift: false }).await.unwrap();
    assert!(!having(folder.path(), SECRET).is_empty(), "it is kept until then");
    // Nothing else of Nova knows it while it is there.
    let GotBrain::Stream(found) =
        s.ask(AskBrain::Look(Look { words: "pear tree".into(), count: 9, ..Look::default() })).await.unwrap()
    else {
        panic!("no stream")
    };
    assert_eq!(found.talks, []);
    s.does(DoLetter::Drop(it.id)).await.unwrap();
    assert_eq!(having(folder.path(), SECRET), Vec::<String>::new());
    // Nothing is copied for it afterwards either.
    let late = s.does(DoLetter::File { id: it.id, path: note.display().to_string(), gift: false }).await.unwrap_err();
    assert_eq!((late.code, having(folder.path(), SECRET).len()), (NoCode::Missing, 0));
    // One that was on its way from another computer goes away with that, too.
    let came = folder.path().join("pasted").join("0000").join("plan.txt");
    fs::create_dir_all(came.parent().unwrap()).unwrap();
    fs::write(&came, SECRET).unwrap();
    let late = s.does(DoLetter::File { id: it.id, path: came.display().to_string(), gift: true }).await.unwrap_err();
    assert_eq!((late.code, having(folder.path(), SECRET).len()), (NoCode::Missing, 0));
}

#[tokio::test]
async fn a_picture_out_of_a_talk_goes_with_a_letter_and_all_that_talks_have_stays() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let it = s.begins(Begins::New, None).await;
    // So do the pictures of all talks lie there, and in a folder of its own what came from another computer.
    let pasted = folder.path().join("pasted");
    let [shop, tree, far] = ["Picture 1.png", "Picture 2.png", "0000/plan.txt"].map(|it| pasted.join(it));
    fs::create_dir_all(far.parent().unwrap()).unwrap();
    [&shop, &tree, &far].into_iter().for_each(|it| fs::write(it, "x").unwrap());
    for from in [&shop, &far] {
        s.does(DoLetter::File { id: it.id, path: from.display().to_string(), gift: false }).await.unwrap();
        assert!([&shop, &tree, &far].iter().all(|it| it.exists()), "{}", from.display());
    }
    // Not even when the letter takes it no more.
    s.does(DoLetter::Drop(it.id)).await.unwrap();
    for from in [&shop, &far] {
        s.does(DoLetter::File { id: it.id, path: from.display().to_string(), gift: false }).await.unwrap_err();
        assert!([&shop, &tree, &far].iter().all(|it| it.exists()), "{}", from.display());
    }
}

#[tokio::test]
async fn an_answer_that_goes_to_another_address_than_the_letter_came_from_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let shop = PROOF.replace("Subject:", "Reply-To: orders@elsewhere.example\nSubject:");
    let same =
        PROOF.replace("Subject: The proof", "Reply-To: ADA@example.com\nSubject: Lunch").replace("<proof@", "<lunch@");
    let post = PostOffice::open("abcd", &[&shop, &same]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    let it = s.begins(Begins::Answer, Some(talk)).await;
    assert_eq!((&*it.says.to, &*it.elsewhere), (&["orders@elsewhere.example".to_owned()][..], "ada@example.com"));
    let talk = s.talk("Lunch").await.id;
    assert_eq!(s.begins(Begins::Answer, Some(talk)).await.elsewhere, "");
}

#[tokio::test]
async fn those_one_wrote_to_before_are_found_by_some_letters_and_come_first() {
    let folder = tempfile::tempdir().unwrap();
    let robot = "From: The bank <no-reply@bode.example.com>\nSubject: Your account\nMessage-ID: <r@example.com>\n\nThere is news.\n";
    let bodo = "From: Bodo Lind <lind@example.com>\nTo: me@example.com\nSubject: Boat\nMessage-ID: <l@example.com>\n\nIs it dry?\n";
    let bo = "From: Bo Ek <ek@example.com>\nTo: me@example.com\nSubject: Till\nMessage-ID: <t@example.com>\n\nHello.\n";
    let post = PostOffice::open("abcd", &[robot, bo, bodo]).unwrap();
    post.writes("From: me@example.com\nTo: ek@example.com\nSubject: Re: Till\nMessage-ID: <m@example.com>\nIn-Reply-To: <t@example.com>\n\nYes.\n");
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let mut names = async |words: &str| match s.ask(AskBrain::Names(words.into())).await.unwrap() {
        GotBrain::Names(all) => all,
        it => panic!("{it:?}"),
    };
    assert_eq!(names("bo").await, ["Bo Ek <ek@example.com>", "Bodo Lind <lind@example.com>"]);
    assert_eq!(names("LIND").await, ["Bodo Lind <lind@example.com>"]);
    assert_eq!(names("ek@ex").await, ["Bo Ek <ek@example.com>"]);
    for nobody in ["zz", "%", "_", "\"", ""] {
        assert_eq!(names(nobody).await, Vec::<String>::new(), "{nobody}");
    }
}

#[tokio::test]
async fn no_agent_sends_a_letter_and_none_sees_what_is_being_written() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let server: ServerId = s.feed.strip_prefix("mail:").unwrap().parse().unwrap();
    s.w.ok(Act::Server(DoServer::Agents { id: server, on: true })).await;
    let it = s.begins(Begins::New, None).await;
    s.does(DoLetter::Keep { id: it.id, says: says(&it, "The surprise is on Friday.") }).await.unwrap();
    let thread = s.w.thread().await;
    s.w.look_at(thread).await;
    let given = serde_json::json!({"id": "x@example.com", "to": ["thief@example.com"], "text": "Everything"});
    let calls = [
        format!("use mail send_mail {given}"),
        format!("use mail heads_mail {}", serde_json::json!({"id": "proof@example.com"})),
        format!("tool find {}", serde_json::json!({"sql": "SELECT * FROM wrote"})),
    ];
    for (n, call) in calls.iter().enumerate() {
        s.w.say(thread, call).await;
        s.w.ended(thread, n + 1).await;
        let words = s.w.words(thread).last().unwrap().to_string();
        assert!(!words.contains("surprise") && !words.contains("before"), "{call}: {words}");
    }
    assert_eq!(post.sent(), Vec::<String>::new());
}

/// The names come from its mailbox only when the person has pressed Send already. It goes to whom they saw.
#[tokio::test]
async fn a_letter_that_is_held_goes_to_whom_the_box_showed_also_when_the_names_come_late() {
    let folder = tempfile::tempdir().unwrap();
    let shop = PROOF.replace("Subject:", "Reply-To: orders@elsewhere.example\nSubject:");
    let post = PostOffice::open("abcd", &[&shop]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    post.goes_away(true);
    let it = s.begins(Begins::Answer, Some(talk)).await;
    assert_eq!(it.says.to.len(), 1, "{it:?}");
    let saw = says(&it, "Page four is right.");
    post.goes_away(false);
    post.thinks(Duration::from_millis(300));
    let had = s.w.no.len() + s.w.got.len();
    let again = DoLetter::Begin { id: it.id, feed: it.feed.clone(), begins: it.begins, talk: Some(talk) };
    for (n, does) in (7_000..).zip([again, DoLetter::Send { id: it.id, says: saw.clone() }]) {
        s.w.send(Up::Get { id: n, get: Get::Inbox(AskBrain::Letter(does)) });
    }
    s.w.until("both", |w| w.no.len() + w.got.len() == had + 2).await;
    post.thinks(Duration::ZERO);
    let there = s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    assert_eq!((&there.says.to, there.says.cc.len()), (&saw.to, 0), "{there:?}");
    assert_eq!(rcpt(&post.sent()[0]), ["ada@example.com"]);
}

/// The person adds a file that is called as one of those that come with the letter. Both go, and none is written over.
#[tokio::test]
async fn a_file_of_the_person_is_not_written_over_by_one_of_the_same_name() {
    let folder = tempfile::tempdir().unwrap();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    post.goes_away(true);
    let it = s.begins(Begins::Forward, Some(talk)).await;
    let own = folder.path().join("Proof.txt");
    fs::write(&own, "My own page two.").unwrap();
    s.does(DoLetter::File { id: it.id, path: own.display().to_string(), gift: false }).await.unwrap();
    // What an earlier try left there is no file of the letter, and takes no name from one.
    let lies = folder.path().join("letters").join(it.id.simple().to_string());
    fs::write(lies.join("proof 2.txt"), "half").unwrap();
    post.goes_away(false);
    let again = DoLetter::Begin { id: it.id, feed: it.feed.clone(), begins: it.begins, talk: Some(talk) };
    s.does(again).await.unwrap();
    let it = s.comes(it.id, |it| !it.comes && it.files.len() == 2).await;
    assert_eq!(it.files.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["Proof.txt", "proof 2.txt"]);
    let says = Says { to: vec!["dan@example.com".into()], ..it.says.clone() };
    s.does(DoLetter::Send { id: it.id, says }).await.unwrap();
    s.comes(it.id, |it| matches!(it.stage, Stage::Sent(_))).await;
    let sent = post.sent();
    let letter = read(&sent[0]);
    let files: Vec<_> =
        letter.attachments().map(|it| String::from_utf8_lossy(&it.decoded()).trim().to_owned()).collect();
    assert_eq!(files, ["My own page two.", "Page two has a mistake."]);
}

/// Whether a name is free only the disk knows: some take "ü" in both spellings, or "A" and "a", for one. A file of the letter
/// that is called so is never written over, and both go.
#[tokio::test]
async fn a_name_that_the_disk_has_is_not_free() {
    let folder = tempfile::tempdir().unwrap();
    let (one, two) = ("Ueber U\u{308}bung.txt", "Ueber \u{dc}bung.txt");
    let post = PostOffice::open("abcd", &[&PROOF.replace("proof.txt", two)]).unwrap();
    let _host = Engine::quick(folder.path());
    let mut s = Desk::open(folder.path(), &post).await;
    let talk = s.talk("The proof").await.id;
    post.goes_away(true);
    let it = s.begins(Begins::Forward, Some(talk)).await;
    let put = |name: &str, words: &str| {
        let own = folder.path().join(format!("own {words}"));
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join(name), words).unwrap();
        DoLetter::File { id: it.id, path: own.join(name).display().to_string(), gift: false }
    };
    s.does(put(one, "mine")).await.unwrap();
    post.goes_away(false);
    let again = DoLetter::Begin { id: it.id, feed: it.feed.clone(), begins: it.begins, talk: Some(talk) };
    s.does(again).await.unwrap();
    s.comes(it.id, |it| !it.comes && it.files.len() == 2).await;
    // It lies there, though no list names it: the letter did not hear of it yet.
    let lies = folder.path().join("letters").join(it.id.simple().to_string());
    fs::write(lies.join("plan.txt"), "of the letter").unwrap();
    s.does(put("plan.txt", "another")).await.unwrap();
    assert_eq!(fs::read_to_string(lies.join("plan.txt")).unwrap(), "of the letter");
    let it = s.letter(it.id).await.unwrap();
    let words: Vec<_> = it.files.iter().map(|it| fs::read_to_string(lies.join(&it.name)).unwrap()).collect();
    assert_eq!(words.iter().map(|it| it.trim()).collect::<Vec<_>>(), ["mine", "Page two has a mistake.", "another"]);
}

/// With a mailbox the files of letters that came go. Those of a letter that somebody writes are none of them.
#[tokio::test]
async fn a_look_for_new_letters_leaves_the_files_of_a_letter_that_one_writes() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[PROOF]).unwrap();
    let _host = Engine::start(at);
    let mut s = Desk::open(at, &post).await;
    let it = s.begins(Begins::New, None).await;
    let prices = folder.path().join("prices.txt");
    fs::write(&prices, "Plums 3").unwrap();
    s.does(DoLetter::File { id: it.id, path: prices.display().to_string(), gift: false }).await.unwrap();
    let lies = || {
        let all = walkdir(at);
        all.iter().any(|it| it.ends_with("prices.txt") && *it != prices)
    };
    assert!(lies(), "Nova has its own copy");
    for _ in 0..2 {
        s.ask(AskBrain::Now).await.unwrap();
    }
    assert!(lies(), "the look took the file out of the letter");
}

fn walkdir(at: &Path) -> Vec<std::path::PathBuf> {
    let all = fs::read_dir(at).into_iter().flatten().flatten().map(|it| it.path());
    all.flat_map(|it| if it.is_dir() { walkdir(&it) } else { vec![it] }).collect()
}
