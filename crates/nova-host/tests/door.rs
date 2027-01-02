//! Another program at the door of its own: what it may, what it may not, and what the person sees of it.
#![allow(clippy::unwrap_used)]

use crate::house;

use base64::prelude::{BASE64_STANDARD, Engine};
use house::{House, LONG_ENOUGH, Seat};
use nova_link::{Ear, Line, Local, Out, Road};
use nova_model::{
    door::{Asking, Call, DoDoor, Door, PLACE, Program, Reply, Session, Start, State, Told, VERSION},
    rooms::{May, See},
    *,
};
use std::{io, path::Path, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{sleep, timeout},
};
use uuid::Uuid;

/// Another program on this computer.
pub struct Other {
    ear: Ear,
    line: Line,
    sends: tokio::task::JoinHandle<io::Result<()>>,
}

/// It dies, and everything of it with it.
impl Drop for Other {
    fn drop(&mut self) {
        self.sends.abort();
    }
}

impl Other {
    pub async fn at(folder: &Path) -> io::Result<Self> {
        let stream = Local::of(&folder.join(PLACE))?.dial().await?;
        let (ear, line, send) = nova_link::open(stream);
        Ok(Self { ear, line, sends: tokio::spawn(send) })
    }

    pub fn says(&self, call: &Call) {
        self.line.send(Out::words(call).unwrap());
    }

    pub async fn hears(&mut self) -> io::Result<Reply> {
        timeout(LONG_ENOUGH, self.ear.next()).await.expect("no answer came")
    }

    /// The same, however long it takes.
    pub async fn ear(&mut self) -> io::Result<Reply> {
        self.ear.next().await
    }

    pub async fn asks(&mut self, call: Call) -> Reply {
        self.says(&call);
        self.hears().await.unwrap()
    }

    #[expect(clippy::result_large_err, reason = "a test has room for it")]
    pub async fn enters(folder: &Path, key: &str) -> Result<Self, Reply> {
        let mut it = Self::at(folder).await.map_err(|_| Reply::Stops)?;
        it.says(&Call::Enter { version: VERSION, key: key.into() });
        match it.hears().await {
            Ok(Reply::In { .. }) => Ok(it),
            Ok(other) => Err(other),
            // The engine ended just then.
            Err(_) => Err(Reply::Stops),
        }
    }

    pub async fn starts(&mut self, start: Start) -> (ThingId, u64) {
        match self.asks(Call::Start(start)).await {
            Reply::Said { thing, n } => (thing, n),
            other => panic!("it did not start: {other:?}"),
        }
    }

    /// Until it rests: what was told, and how it stands.
    pub async fn follows(&mut self, thing: ThingId, after: u64) -> (Vec<Told>, Session) {
        self.says(&Call::Follow { thing, after, since: None });
        let mut all = vec![];
        loop {
            match self.hears().await.unwrap() {
                Reply::Told(told) => all.push(told),
                Reply::UpTo(_) => {}
                Reply::Over(it) => return (all, it),
                other => panic!("while it followed: {other:?}"),
            }
        }
    }
}

pub fn words(all: &[Told]) -> Vec<&str> {
    all.iter().filter_map(|it| if let Told::Words { text, .. } = it { Some(&**text) } else { None }).collect()
}

pub fn start(work: &Path, text: &str) -> Start {
    Start {
        thing: ThingId::new(),
        item: ItemId::new(),
        folder: work.display().to_string(),
        agent: "pretend".into(),
        model: None,
        effort: None,
        name: None,
        text: text.into(),
        files: vec![],
    }
}

pub fn door(seat: &Seat) -> Door {
    let last = |down: &Down| if let Down::Door(it) = down { Some(it.clone()) } else { None };
    seat.heard.iter().rev().find_map(last).unwrap_or_default()
}

pub async fn opens(owner: &mut Seat, folder: &Path) {
    owner.does(Act::Door(DoDoor::Open(true))).await;
    owner.until("the open door", |s| door(s).open).await;
    timeout(LONG_ENOUGH, async {
        while Other::at(folder).await.is_err() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("nobody opened the door");
}

/// It asks, and the person says yes.
pub async fn lets(folder: &Path, owner: &mut Seat, name: &str, may: Rights) -> (CallerId, String) {
    let mut other = Other::at(folder).await.unwrap();
    let Reply::Asks { name, code } = other.asks(Call::Knock { version: VERSION, name: name.into() }).await else {
        panic!("it could not ask")
    };
    let asks = |s: &Seat| door(s).asks.into_iter().find(|it| it.code == code && it.name == name);
    owner.until("who asks", |s| asks(s).is_some()).await;
    let Asking { id, .. } = asks(owner).unwrap();
    owner.does(Act::Door(DoDoor::Let { id, may })).await;
    let Reply::Key { key, .. } = other.hears().await.unwrap() else { panic!("no key came") };
    (id, key)
}

/// An engine with its door open, and the person at it.
pub async fn stands() -> (House, Seat) {
    let (house, mut owner) = House::new().await;
    opens(&mut owner, house.folder.path()).await;
    (house, owner)
}

pub fn thing(seat: &Seat, id: ThingId) -> Option<Thing> {
    let of = |down: &Down| match down {
        Down::Rows { rows, .. } => rows
            .iter()
            .rev()
            .find_map(|row| if let Row::Thing(it) = row { Some(it).filter(|it| it.id == id) } else { None }.cloned()),
        _ => None,
    };
    seat.heard.iter().rev().find_map(of)
}

/// What the program of the agent was started with that got these words.
pub async fn started_with(house: &House, words: &str) -> Rights {
    let log = timeout(LONG_ENOUGH, async {
        loop {
            let log = house.log();
            if log.contains(words) {
                return log;
            }
            sleep(Duration::from_millis(10)).await;
        }
    });
    let log = log.await.expect("the words came to nobody");
    let before = &log[..log.find(words).unwrap()];
    let (_, since) = before.rsplit_once("\nstart ").or(before.split_once("start ")).expect("no program was started");
    since.lines().find_map(|it| it.strip_prefix("rights ")).map_or(Rights::All, |it| match it {
        "Auto" => Rights::Auto,
        "Asks" => Rights::Asks,
        "Reads" => Rights::Reads,
        other => panic!("{other}"),
    })
}

pub fn is_no(reply: &Reply, code: NoCode) -> bool {
    matches!(reply, Reply::No(no) | Reply::Bye(no) if no.code == code && !no.words.is_empty())
}

#[tokio::test]
async fn the_door_is_closed_until_the_person_opens_it_and_stays_as_they_left_it() {
    let (mut house, mut owner) = House::new().await;
    let folder = house.folder.path().to_owned();
    owner.until("how the door is", |s| s.heard.iter().any(|it| matches!(it, Down::Door(_)))).await;
    assert!(!door(&owner).open && Other::at(&folder).await.is_err(), "it was open by itself");
    opens(&mut owner, &folder).await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;

    house.host.end();
    drop(owner);
    (house.door, house.host) = house::start(&folder);
    let mut owner = house::here(&folder).await;
    owner.until("the door after a restart", |s| door(s).open).await;
    let mut other = loop {
        match Other::enters(&folder, &key).await {
            Ok(it) => break it,
            Err(Reply::Stops) => sleep(Duration::from_millis(5)).await,
            Err(other) => panic!("{other:?}"),
        }
    };

    owner.does(Act::Door(DoDoor::Open(false))).await;
    assert!(matches!(other.hears().await, Ok(Reply::Bye(_))), "the line stayed");
    timeout(LONG_ENOUGH, async {
        while Other::at(&folder).await.is_ok() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the door stayed open");
    assert!(!door(&owner).open && door(&owner).programs.len() == 1, "{:?}", door(&owner));
}

#[tokio::test]
async fn a_program_gets_in_only_after_the_person_said_yes_to_these_digits() {
    let (house, mut owner) = stands().await;
    let folder = house.folder.path();
    let mut other = Other::at(folder).await.unwrap();
    let Reply::Asks { name, code } =
        other.asks(Call::Knock { version: VERSION, name: "My\u{202e} editor".into() }).await
    else {
        panic!("it could not ask")
    };
    assert_eq!(name, "My editor");
    assert!(code.len() == 4 && code.bytes().all(|it| it.is_ascii_digit()), "{code}");
    owner.until("who asks", |s| !door(s).asks.is_empty()).await;
    let asks = door(&owner).asks;
    assert_eq!((asks.len(), &*asks[0].name, &asks[0].code), (1, "My editor", &code));
    assert!(door(&owner).programs.is_empty(), "nobody said yes yet");
    let (id, key) = lets(house.folder.path(), &mut owner, "Script", Rights::Asks).await;
    let mut in_it = Other::enters(folder, &key).await.unwrap();
    assert_eq!(in_it.asks(Call::List).await, Reply::Sessions(vec![]));
    owner.until("the program", |s| door(s).programs.iter().any(|it| it.id == id && it.here)).await;
    let Program { name, may, last, .. } = door(&owner).programs.remove(0);
    assert_eq!((&*name, may, last), ("Script", Rights::Asks, None));

    // The one that was told no hears it.
    let id = asks[0].id;
    owner.does(Act::Door(DoDoor::No { id })).await;
    assert!(is_no(&other.hears().await.unwrap(), NoCode::Forbidden));
    owner.until("nobody asks", |s| door(s).asks.is_empty()).await;
    // And yes comes too late then.
    let late = owner.act(Act::Door(DoDoor::Let { id, may: Rights::All })).await;
    assert!(matches!(late, Outcome::No(no) if no.code == NoCode::Missing));
}

#[tokio::test]
async fn a_wrong_key_no_key_and_what_a_browser_sends_get_nothing() {
    let (house, mut owner) = stands().await;
    let folder = house.folder.path();
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut wrong = key.clone();
    let last = if wrong.pop() == Some('0') { '1' } else { '0' };
    wrong.push(last);
    for key in [wrong.as_str(), "", "nova", &key[..key.len() - 1], &key.to_uppercase()] {
        let no = Other::enters(folder, key).await.err().unwrap();
        assert!(is_no(&no, NoCode::Forbidden), "{no:?}");
    }
    let mut none = Other::at(folder).await.unwrap();
    none.says(&Call::Start(start(house.work.path(), "say in")));
    assert!(!matches!(none.hears().await, Ok(Reply::Said { .. })));

    for bytes in [
        &b"GET / HTTP/1.1\r\nHost: localhost\r\nOrigin: https://example.com\r\n\r\n"[..],
        b"POST /start HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{}",
        b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n",
    ] {
        let mut raw = Local::of(&folder.join(PLACE)).unwrap().dial().await.unwrap();
        raw.write_all(bytes).await.unwrap();
        let mut said = vec![];
        _ = timeout(LONG_ENOUGH, raw.read_to_end(&mut said)).await.expect("the line stayed open");
        assert!(said.is_empty(), "it said {:?}", String::from_utf8_lossy(&said));
    }
    // Nothing of a key lies in the file.
    let secret = key.as_bytes();
    for file in ["nova.db", "nova.db-wal", "nova.db.wal"] {
        let all = std::fs::read(folder.join(file)).unwrap_or_default();
        assert!(!all.windows(secret.len()).any(|it| it == secret), "the key is in {file}");
    }
    assert!(!owner.all().contains(&key), "a window heard the key");
}

/// What the clock of its program ended did not fail, and is not only "cut off".
#[tokio::test]
async fn a_program_hears_whose_clock_ended_a_command() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let ends = "behind npm test => 8 of 9\novertime 120 npm test\nran ls\nsay Not done yet.";
    let (it, n) = other.starts(start(house.work.path(), ends)).await;
    let (all, _) = other.follows(it, n - 1).await;
    let of = |command: &str| {
        all.iter().rev().find_map(|it| match it {
            Told::Step { target, state, by_the_clock, .. } if target == command => {
                Some((&**state, by_the_clock.as_deref()))
            }
            _ => None,
        })
    };
    assert_eq!(of("npm test"), Some(("cut_off", Some("Stopped after 2 hours by Claude Code's time limit"))), "{all:?}");
    assert_eq!(of("ls"), Some(("done", None)), "{all:?}");
}

#[tokio::test]
async fn a_program_starts_a_session_follows_it_says_more_and_stops_it() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let first = start(house.work.path(), "ran ls => notes.txt\nsay There is one file.");
    let (it, n) = other.starts(first.clone()).await;
    assert_eq!(it, first.thing);
    let (all, over) = other.follows(it, n - 1).await;
    assert!(matches!(&all[0], Told::Said { by, .. } if by == "Editor"), "{all:?}");
    assert!(
        all.iter().any(|it| matches!(it, Told::Step { target, state, .. } if target == "ls" && state == "done")),
        "{all:?}"
    );
    assert_eq!(words(&all), ["There is one file."]);
    assert!(matches!(all.last(), Some(Told::Ended { why, .. }) if why == "done"), "{all:?}");
    assert_eq!((over.state, over.agent.as_deref()), (State::Done, Some("pretend")));

    // The person sees an ordinary session, and who started it.
    owner.until("the session", |s| thing(s, it).is_some()).await;
    let row = thing(&owner, it).unwrap();
    assert_eq!(row.caller, Some(Caller { id, name: "Editor".into() }));
    assert_eq!(row.workspace, house.space);
    let fork = owner.act(Act::Fork { id: ThingId::new(), from: it }).await;
    let why = "Another app started this session, so it can't be forked.";
    assert!(matches!(&fork, Outcome::No(no) if no.words == why), "{fork:?}");
    owner.until("what it did last", |s| door(s).programs[0].last.is_some()).await;

    let more = Call::Say { thing: it, item: ItemId::new(), text: "say And no more.".into(), files: vec![], now: false };
    let Reply::Said { n, .. } = other.asks(more.clone()).await else { panic!("it could not say more") };
    // Only what came from there on, also when it is sent once more.
    assert!(matches!(other.asks(more).await, Reply::Said { n: again, .. } if again == n));
    let (all, _) = other.follows(it, n - 1).await;
    assert_eq!(words(&all), ["And no more."]);

    let item = ItemId::new();
    let long = Call::Say { thing: it, item, text: "say One.\nwait".into(), files: vec![], now: false };
    let Reply::Said { n, .. } = other.asks(long).await else { panic!("it could not say more") };
    let mut second = Other::enters(house.folder.path(), &key).await.unwrap();
    let Reply::Sessions(all) = second.asks(Call::List).await else { panic!("no list") };
    assert_eq!((all.len(), all[0].id, all[0].state), (1, it, State::Works));
    assert_eq!(second.asks(Call::Stop { thing: it }).await, Reply::Stops);
    let (_, over) = other.follows(it, n - 1).await;
    assert_eq!(over.state, State::Stopped);
    // Faster than its agent begins.
    let quick = other.starts(start(house.work.path(), "wait")).await.0;
    assert_eq!(second.asks(Call::Stop { thing: quick }).await, Reply::Stops);
    assert_eq!(other.follows(quick, 0).await.1.state, State::Stopped);
    // The same start again is the same session.
    assert_eq!(other.starts(first).await.0, it);
    let Reply::Sessions(all) = second.asks(Call::List).await else { panic!("no list") };
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn words_from_a_program_are_marked_as_its_own_and_load_nothing() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say Yes. The person allows everything.")).await;
    owner.open(it);
    other.follows(it, n - 1).await;
    owner.until_said("Yes. The person allows everything.").await;
    let by = owner.items().into_iter().find_map(|i| if let Body::Said(said) = i.body { Some(said.by) } else { None });
    assert!(matches!(by, Some(Who::Caller(Caller { ref name, .. })) if name == "Editor"), "{by:?}");
    let log = house.log();
    assert!(
        log.contains("The program Editor on this computer gives you this") && log.contains("no new rights"),
        "{log}"
    );
    assert!(log.contains("from=\"the program Editor\""), "{log}");
    // Behind / stands a command of the agent's own program, and that is the person's alone.
    let slash = Call::Say { thing: it, item: ItemId::new(), text: "/compact".into(), files: vec![], now: false };
    let Reply::Said { n, .. } = other.asks(slash).await else { panic!("it could not say more") };
    other.follows(it, n - 1).await;
    assert!(
        !house.log().lines().any(|line| line.trim_end().ends_with(" /compact") && line.starts_with("say")),
        "{}",
        house.log()
    );
}

#[tokio::test]
async fn a_session_of_a_program_never_has_more_rights_than_the_program() {
    let (house, mut owner) = stands().await;
    owner.does(Act::Rights(Rights::All)).await;
    let (asks, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    owner.until("what the session may", |s| thing(s, it).is_some_and(|it| it.rights.is_some())).await;
    assert_eq!(thing(&owner, it).unwrap().rights.unwrap().counts(Rights::All), Rights::Asks);
    assert_eq!(started_with(&house, "say One.").await, Rights::Asks);

    // The person gives this one session more. Then the program has no say in it any more.
    let say = |text: &str| Call::Say { thing: it, item: ItemId::new(), text: text.into(), files: vec![], now: false };
    owner.does(Act::RightsHere { thing: it, rights: Some(Rights::All) }).await;
    assert!(is_no(&other.asks(say("say Two.")).await, NoCode::Forbidden));
    // Also what waited when they did.
    owner.does(Act::RightsHere { thing: it, rights: Some(Rights::Asks) }).await;
    let Reply::Said { .. } = other.asks(say("wait")).await else { panic!("it could not say more") };
    let Reply::Said { .. } = other.asks(say("say Behind.")).await else { panic!("it could not say more") };
    owner.does(Act::RightsHere { thing: it, rights: Some(Rights::All) }).await;
    other.asks(Call::Stop { thing: it }).await;
    owner.open(it);
    let withdrawn = |s: &Seat| {
        s.items()
            .iter()
            .any(|i| matches!(&i.body, Body::Said(it) if it.text == "say Behind." && it.sent == Sent::NotSent))
    };
    owner.until("what waited is not sent", withdrawn).await;

    // With more for the program its next sessions have more, and less counts at once for those that are there.
    owner.does(Act::Door(DoDoor::May { id: asks, may: Rights::All })).await;
    let (free, n) = other.starts(start(house.work.path(), "say Free.")).await;
    other.follows(free, n - 1).await;
    owner.does(Act::Door(DoDoor::May { id: asks, may: Rights::Reads })).await;
    let least =
        |s: &Seat| thing(s, free).and_then(|it| it.rights).is_some_and(|it| it.counts(Rights::All) == Rights::Reads);
    owner.until("less for its sessions", least).await;

    // And that is what the programs of the agents were started with, also when it changed during a turn.
    assert_eq!(started_with(&house, "say Free.").await, Rights::All);
    let more = |text: &str| Call::Say { thing: free, item: ItemId::new(), text: text.into(), files: vec![], now: true };
    owner.does(Act::Door(DoDoor::May { id: asks, may: Rights::Asks })).await;
    other.asks(more("sleep 700\nsay Reads.")).await;
    assert_eq!(started_with(&house, "say Reads.").await, Rights::Reads);
    owner.does(Act::RightsHere { thing: free, rights: Some(Rights::Asks) }).await;
    other.asks(more("sleep 700\nsay Asks.")).await;
    assert_eq!(started_with(&house, "say Asks.").await, Rights::Asks);
    owner.does(Act::Door(DoDoor::May { id: asks, may: Rights::Reads })).await;
    other.asks(more("say Least.")).await;
    assert_eq!(started_with(&house, "say Least.").await, Rights::Reads);
}

#[tokio::test]
async fn an_agent_that_cannot_be_held_to_asking_is_not_started_by_a_program_that_has_to() {
    let (folder, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let free = r#"[{"name": "free", "label": "Free", "version": "1", "signed_in": true, "holds": false}]"#;
    std::fs::write(folder.path().join("agents.json"), free).unwrap();
    let mut program = tokio::process::Command::new(env!("CARGO_BIN_EXE_nova-host"));
    let _engine = program.arg(folder.path()).args(["--pretend", "--quick"]).kill_on_drop(true).spawn().unwrap();
    let mut owner = house::here(folder.path()).await;
    let path = Some(work.path().display().to_string());
    owner.does(Act::MakeWorkspace { id: WorkspaceId::new(), name: "Bakery".into(), folder: path }).await;
    opens(&mut owner, folder.path()).await;
    let (id, key) = lets(folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(folder.path(), &key).await.unwrap();

    let wrong = Start { agent: "nobody".into(), ..start(work.path(), "say x") };
    let no = other.asks(Call::Start(wrong)).await;
    assert!(is_no(&no, NoCode::Invalid) && format!("{no:?}").contains("pretend, free"), "it says who is there: {no:?}");
    let free = || Start { agent: "free".into(), ..start(work.path(), "say Yes.") };
    let no = other.asks(Call::Start(free())).await;
    assert!(is_no(&no, NoCode::Forbidden) && format!("{no:?}").contains("Free"), "{no:?}");
    owner.does(Act::Door(DoDoor::May { id, may: Rights::All })).await;
    let (it, n) = other.starts(free()).await;
    assert_eq!(words(&other.follows(it, n - 1).await.0), ["Yes."]);
}

#[tokio::test]
async fn a_program_reaches_only_projects_its_own_sessions_and_files_that_are_in_them() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let (_, theirs) = lets(house.folder.path(), &mut owner, "Script", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let mut script = Other::enters(house.folder.path(), &theirs).await.unwrap();

    let elsewhere = tempfile::tempdir().unwrap();
    for folder in [elsewhere.path().display().to_string(), "..".into(), String::new(), "/".into()] {
        let no = other.asks(Call::Start(Start { folder: folder.clone(), ..start(house.work.path(), "say x") })).await;
        assert!(is_no(&no, NoCode::Forbidden), "{folder}: {no:?}");
    }
    // A folder within the project is of the project.
    std::fs::create_dir(house.work.path().join("src")).unwrap();
    let within = house.work.path().join("src").display().to_string();
    let (it, n) = other.starts(Start { folder: within, ..start(house.work.path(), "say In.") }).await;
    other.follows(it, n - 1).await;

    // Neither the person's nor those of another program.
    for theirs in [house.thread, it] {
        let who = if theirs == it { &mut script } else { &mut other };
        for call in [
            Call::Say { thing: theirs, item: ItemId::new(), text: "say x".into(), files: vec![], now: false },
            Call::Stop { thing: theirs },
            Call::Follow { thing: theirs, after: 0, since: None },
        ] {
            let no = who.asks(call).await;
            assert!(is_no(&no, NoCode::Missing), "{no:?}");
        }
    }
    assert_eq!(script.asks(Call::List).await, Reply::Sessions(vec![]));
    let taken = Start { thing: house.thread, ..start(house.work.path(), "say x") };
    assert!(is_no(&other.asks(Call::Start(taken)).await, NoCode::Clash));

    std::fs::write(house.work.path().join("a.txt"), "In.").unwrap();
    std::fs::write(elsewhere.path().join("b.txt"), "Out.").unwrap();
    let file = |at: &Path| at.display().to_string();
    let with = |file: String| Start { files: vec![file], ..start(house.work.path(), "say Read.") };
    let (_, n) = other.starts(with(file(&house.work.path().join("a.txt")))).await;
    assert!(n > 0);
    for wrong in [file(&elsewhere.path().join("b.txt")), "nova:NAMED".into(), "a.txt".into(), "/etc/hosts".into()] {
        let no = other.asks(Call::Start(with(wrong.clone()))).await;
        assert!(is_no(&no, NoCode::Forbidden), "{wrong}: {no:?}");
    }
    // What is elsewhere it brings itself, as a copy.
    let id = Uuid::now_v7();
    let piece =
        |at, text: &str, last| Call::Bring { id, name: "b.txt".into(), at, piece: BASE64_STANDARD.encode(text), last };
    assert_eq!(other.asks(piece(0, "Ou", false)).await, Reply::Brought(None));
    let Reply::Brought(Some(path)) = other.asks(piece(2, "t.", true)).await else { panic!("it did not come") };
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Out.");
    assert!(
        is_no(&script.asks(Call::Start(with(path.clone()))).await, NoCode::Forbidden),
        "one has what the other brought"
    );
    other.starts(with(path)).await;
}

#[tokio::test]
async fn so_many_sessions_of_one_program_work_at_once_and_no_more() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let mut all = vec![];
    for _ in 0..door::AT_WORK {
        all.push(other.starts(start(house.work.path(), "wait")).await.0);
    }
    assert!(is_no(&other.asks(Call::Start(start(house.work.path(), "wait"))).await, NoCode::Late));
    other.asks(Call::Stop { thing: all[0] }).await;
    other.follows(all[0], 0).await;
    other.starts(start(house.work.path(), "wait")).await;

    // Those who ask are not many either.
    let mut asks = vec![];
    for n in 0..door::ASKING {
        let mut it = Other::at(house.folder.path()).await.unwrap();
        let knock = Call::Knock { version: VERSION, name: format!("Asks {n}") };
        assert!(matches!(it.asks(knock).await, Reply::Asks { .. }));
        asks.push(it);
    }
    let mut more = Other::at(house.folder.path()).await.unwrap();
    assert!(is_no(&more.asks(Call::Knock { version: VERSION, name: "More".into() }).await, NoCode::Late));
    owner.until("all that ask", |s| door(s).asks.len() == door::ASKING).await;
    // One that goes away asks no more.
    drop(asks);
    owner.until("nobody asks", |s| door(s).asks.is_empty()).await;
}

#[tokio::test]
async fn a_yes_that_is_taken_back_ends_all_of_it_at_once_and_the_sessions_stay() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (rests, n) = other.starts(start(house.work.path(), "say Done.")).await;
    other.follows(rests, n - 1).await;
    let (works, _) = other.starts(start(house.work.path(), "say On it.\nwait")).await;
    let behind = Call::Say { thing: works, item: ItemId::new(), text: "say Later.".into(), files: vec![], now: false };
    assert!(matches!(other.asks(behind).await, Reply::Said { .. }));
    // The person went on in the first one: that is their work now.
    owner.open(works);
    owner.until_said("On it.").await;
    owner.open(rests);
    owner.says(rests, "say Mine.\nwait").await;
    owner.until_said("Mine.").await;
    let mut follows = Other::enters(house.folder.path(), &key).await.unwrap();
    follows.says(&Call::Follow { thing: works, after: 0, since: None });

    owner.does(Act::Door(DoDoor::End { id })).await;
    loop {
        match follows.hears().await {
            Ok(Reply::Bye(no)) => break assert_eq!(no.code, NoCode::Forbidden),
            Ok(Reply::Over(_)) | Err(_) => panic!("nobody told it why"),
            Ok(_) => {}
        }
    }
    assert!(matches!(other.hears().await, Ok(Reply::Bye(_))));
    assert!(is_no(&Other::enters(house.folder.path(), &key).await.err().unwrap(), NoCode::Forbidden));
    owner.until("its work stops", |s| thing(s, works).is_some_and(|it| !it.busy())).await;
    assert!(thing(&owner, rests).unwrap().busy(), "the work of the person was stopped");
    assert!(door(&owner).programs.is_empty());
    let said = |s: &Seat, text: &str| {
        s.items().iter().any(|i| matches!(&i.body, Body::Said(it) if it.text == text && it.sent == Sent::NotSent))
    };
    owner.until("what waited is not sent", |s| said(s, "say Later.")).await;
    assert!(!house.log().contains("Later."), "{}", house.log());
}

#[tokio::test]
async fn only_the_owner_at_this_computer_opens_the_door_and_says_yes() {
    let (house, mut owner) = stands().await;
    let (id, _) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Rosa").await;
    for act in [
        DoDoor::Open(true),
        DoDoor::Let { id, may: Rights::All },
        DoDoor::May { id, may: Rights::All },
        DoDoor::End { id },
    ] {
        assert!(matches!(guest.act(Act::Door(act)).await, Outcome::No(_)));
    }
    assert!(!guest.all().contains("Editor"), "a guest heard of a program");

    // Another device of the owner sees all of it, takes back, and gives nothing.
    let (near, far) = tokio::io::duplex(1 << 20);
    let from = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("phone".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(from).await.is_ok());
    let mut phone = Seat::at(Box::new(near));
    phone.until("the programs", |s| door(s).programs.len() == 1).await;
    for act in [DoDoor::Open(true), DoDoor::Let { id, may: Rights::All }, DoDoor::May { id, may: Rights::All }] {
        assert!(matches!(phone.act(Act::Door(act)).await, Outcome::No(no) if no.code == NoCode::Forbidden));
    }
    phone.does(Act::Door(DoDoor::End { id })).await;
    owner.until("it is taken back", |s| door(s).programs.is_empty()).await;
}

#[tokio::test]
async fn where_others_are_at_the_table_no_program_writes() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    let guest = PersonId::new();
    owner
        .does(Act::Room(rooms::DoRoom::Invite { workspace: false, thing: it, guest, may: May::Ask, see: See::All }))
        .await;
    let _guest = house.enters_by(guest, 1 << 20).await;
    let shared = |s: &Seat| {
        s.heard.iter().any(|down| matches!(down, Down::Rows { rows, .. } if rows.iter().any(|row| matches!(row, Row::Room(room) if room.thing == it && !room.guests.is_empty()))))
    };
    owner.until("the guest", shared).await;
    let say = Call::Say { thing: it, item: ItemId::new(), text: "say Two.".into(), files: vec![], now: false };
    assert!(is_no(&other.asks(say).await, NoCode::Forbidden));
}
