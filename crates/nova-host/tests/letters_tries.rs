//! What a stranger, a mail server or time can do to the files of letters and to the second line to a mailbox. #743, 80.
#![allow(clippy::unwrap_used)]

use crate::{
    between::{Between, Odd},
    desk,
};

use desk::*;
use nova_mcp::pretend_post::PostOffice;
use nova_model::{
    brain::{AskBrain, Attached, GotBrain, Look, Talk, Which},
    servers::{AskServer, DoServer, Reach, Works},
    *,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Inbox {
    w: Window,
    asks: u64,
}

impl Inbox {
    fn open(at: &Path) -> Self {
        Self { w: Window::open(at), asks: 900 }
    }

    async fn asks(&mut self, ask: AskBrain) -> Result<GotBrain, String> {
        self.asks += 1;
        let (id, had) = (self.asks, (self.w.got.len(), self.w.no.len()));
        self.w.send(Up::Get { id, get: Get::Inbox(ask) });
        self.w.until("the inbox", |w| (w.got.len(), w.no.len()) != had).await;
        if self.w.no.len() > had.1 {
            return Err(self.w.no.last().unwrap().words.clone());
        }
        let Some(Got::Inbox(it)) = self.w.got.last() else { panic!("{:?}", self.w.got.last()) };
        Ok(it.clone())
    }

    async fn talks(&mut self) -> Vec<Talk> {
        let look = Look { which: Which::Open, count: 50, ..Look::default() };
        let Ok(GotBrain::Stream(it)) = self.asks(AskBrain::Look(look)).await else { panic!("no stream") };
        it.talks
    }

    /// The newest letter of this talk, as soon as it is there.
    async fn letter(&mut self, title: &str) -> i64 {
        let began = Instant::now();
        loop {
            let all = self.talks().await;
            if let Some(it) = all.iter().find(|it| it.title == title) {
                let Ok(GotBrain::Talk { entries, .. }) = self.asks(AskBrain::Talk(it.id)).await else { panic!() };
                return entries.last().unwrap().id;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "{title} never came: {all:?}");
            self.w.wait(100).await;
        }
    }

    async fn files(&mut self, letter: i64) -> Vec<Attached> {
        let Ok(GotBrain::Files { files, .. }) = self.asks(AskBrain::Files(letter)).await else { panic!("no files") };
        files
    }

    async fn takes(&mut self, letter: i64, file: &Attached) -> Result<PathBuf, String> {
        match self.asks(AskBrain::Attached { letter, file: file.clone() }).await? {
            GotBrain::Attached(it) => Ok(it.into()),
            it => panic!("{it:?}"),
        }
    }

    async fn connects(&mut self, imap: &str, smtp: &str) -> Option<ServerId> {
        let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", imap, smtp) else { return None };
        let text = json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
        let had = self.w.got.len();
        self.w.send(Up::Get { id: 7, get: Get::Server(AskServer::Add { text, mail: true }) });
        self.w.until("it was added", |w| w.got.len() > had).await;
        let Some(Got::Added(ids)) = self.w.got.last() else { panic!("{:?}", self.w.got.last()) };
        let id = ids[0];
        self.w.until("it works", |w| w.servers.get(&id).is_some_and(|it| it.works == Works::Yes)).await;
        Some(id)
    }
}

fn with(name: &str, words: &str) -> String {
    format!(
        "From: Ada <ada@example.com>\nTo: me@example.com\nSubject: The bill\nMessage-ID: <bill@example.com>\n\
         MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"x\"\n\n--x\nContent-Type: text/plain\n\nHere.\n\
         --x\nContent-Type: text/plain\nContent-Disposition: attachment; filename=\"{name}\"\n\n{words}\n--x--\n"
    )
}

/// The numbers of letters are given again when a mailbox went, and by these their files lie in Nova.
#[tokio::test]
async fn a_file_of_a_mailbox_that_went_never_stands_for_that_of_another_letter() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let first = PostOffice::open("abcd", &[&with("bill.txt", "The first bill")]).unwrap();
    let second = PostOffice::open("abcd", &[&with("bill.txt", "The second bill")]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(id) = s.connects(&first.imap, &first.smtp).await else { return };
    let letter = s.letter("The bill").await;
    let file = s.files(letter).await.remove(0);
    let path = s.takes(letter, &file).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "The first bill");

    s.w.ok(Act::Server(DoServer::Drop { id })).await;
    s.connects(&second.imap, &second.smtp).await.unwrap();
    let letter = s.letter("The bill").await;
    let file = s.files(letter).await.remove(0);
    let path = s.takes(letter, &file).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "The second bill", "{}", path.display());
}

/// Its letters go at once, and so does what came with them.
#[tokio::test]
async fn with_a_mailbox_go_the_files_of_its_letters() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[&with("bill.txt", "The first bill")]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(id) = s.connects(&post.imap, &post.smtp).await else { return };
    let letter = s.letter("The bill").await;
    let file = s.files(letter).await.remove(0);
    let path = s.takes(letter, &file).await.unwrap();
    assert!(path.exists());
    s.w.ok(Act::Server(DoServer::Drop { id })).await;
    s.asks(AskBrain::Now).await.unwrap();
    assert_eq!(s.talks().await.len(), 0);
    s.w.wait(2_000).await;
    assert!(!path.exists(), "the letter is gone and its file lies in {}", path.display());
}

/// On Windows these are no names of files, whatever ending they have.
#[tokio::test]
async fn a_file_that_is_called_like_a_device_can_be_had_and_a_long_name_keeps_its_beginning() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[&with("bill.txt", "The bill")]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(_) = s.connects(&post.imap, &post.smtp).await else { return };
    let letter = s.letter("The bill").await;
    let file = s.files(letter).await.remove(0);
    let mut wrong = vec![];
    for name in ["con.txt", "AUX.pdf", "nul", "COM1.csv", "lpt9.tar.gz"] {
        let named = Attached { name: name.into(), ..file.clone() };
        match s.takes(letter, &named).await {
            Ok(it) => {
                let its = it.file_name().unwrap().to_string_lossy().to_lowercase();
                let stem = its.split('.').next().unwrap_or_default().trim_end().to_owned();
                if ["con", "aux", "nul", "com1", "lpt9"].contains(&&*stem) {
                    wrong.push(format!("{name} is to lie there as {its}"));
                }
            }
            Err(why) => wrong.push(format!("{name}: {why}")),
        }
    }
    let long = "What the printer wants to know about the paper before Thursday, with all its sizes.txt";
    let it = s.takes(letter, &Attached { name: long.into(), ..file }).await.unwrap();
    let its = it.file_name().unwrap().to_string_lossy();
    if its != long {
        wrong.push(format!("{long} is to lie there as {its}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The cards and the Inbox have a line each. For a server that takes no more, the third one must not cost those two.
#[tokio::test]
async fn a_mailbox_that_takes_two_lines_and_no_third_brings_its_letters_as_before() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[&with("bill.txt", "The bill")]).unwrap();
    let odd = Between::open(&post, Odd::Lines(2));
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(id) = s.connects(&odd.at, &post.smtp).await else { return };
    s.letter("The bill").await;
    let its = |w: &Window| w.servers.get(&id).map(|it| it.works.clone());
    s.w.wait(3_000).await;
    assert_eq!(its(&s.w), Some(Works::Yes), "the password is right");
    post.comes("From: Bo <bo@example.com>\nSubject: Plums\nMessage-ID: <plums@example.com>\n\nRipe.\n");
    s.letter("Plums").await;
}

/// Who says a wrong password again and again is shut out in the end.
#[tokio::test]
async fn a_password_that_is_refused_is_not_said_again_and_again() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[&with("bill.txt", "The bill")]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(id) = s.connects(&post.imap, &post.smtp).await else { return };
    s.letter("The bill").await;
    let many = || post.heard().iter().filter(|it| *it == "LOGIN").count();
    post.password("another");
    post.goes_away(true);
    s.w.wait(300).await;
    post.goes_away(false);
    s.w.until("it is said", |w| w.servers.get(&id).is_some_and(|it| matches!(it.works, Works::No(_)))).await;
    s.w.wait(1_000).await;
    let had = many();
    s.w.wait(4_000).await;
    assert_eq!(many(), had, "nobody gave another password");
}

/// The words with which Nova asks its mailbox are in no list, so no agent can say them.
#[tokio::test]
async fn an_agent_gets_no_file_of_a_letter() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[&with("bill.txt", "The account of Ada")]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(id) = s.connects(&post.imap, &post.smtp).await else { return };
    s.letter("The bill").await;
    s.w.ok(Act::Server(DoServer::Agents { id, on: true })).await;
    let thing = s.w.thread().await;
    s.w.look_at(thing).await;
    let to = at.join("taken");
    let mut many = 0;
    for tool in ["list_unread_mail", "name_files", "take_file", "hear_mail"] {
        let given = json!({"ids": ["bill@example.com"], "part": "2", "to": to, "on": true});
        many += 1;
        s.w.say(thing, &format!("use mail {tool} {given}")).await;
        s.w.ended(thing, many).await;
        let said = s.w.words(thing).last().unwrap_or(&"").to_string();
        // The first one shows that these words lead there at all.
        assert_eq!(said.contains("The bill"), tool == "list_unread_mail", "{tool}: {said}");
        assert!(!said.contains("bill.txt") && !to.exists(), "{tool}: {said}");
        assert!(tool == "list_unread_mail" || said.starts_with("No: "), "{tool}: {said}");
    }
}

/// One wrote twice, and each letter asks something and brings a file. Under each question stands its own.
#[tokio::test]
async fn under_each_question_of_one_talk_stand_the_files_of_its_own_letter() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let second = with("second.txt", "Two")
        .replace("Message-ID: <bill@example.com>", "Message-ID: <again@example.com>\nReferences: <bill@example.com>");
    let post = PostOffice::open("abcd", &[&with("first.txt", "One"), &second]).unwrap();
    let _host = Engine::start(at);
    let mut s = Inbox::open(at);
    let Some(_) = s.connects(&post.imap, &post.smtp).await else { return };
    s.letter("The bill").await;
    assert_eq!(s.talks().await.len(), 1, "both are one talk");
    let mail = |w: &Window| {
        w.decisions.iter().filter(|it| it.source == MAIL).map(|it| (it.same.clone(), it.id)).collect::<Vec<_>>()
    };
    s.w.until("both questions", |w| mail(w).len() == 2).await;
    for (same, card) in mail(&s.w) {
        let Ok(GotBrain::Files { files, .. }) = s.asks(AskBrain::CardFiles(card)).await else { panic!("no files") };
        let own = if same.contains("again") { "second.txt" } else { "first.txt" };
        assert_eq!(files.iter().map(|it| &*it.name).collect::<Vec<_>>(), [own], "{same}");
    }
}
