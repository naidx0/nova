//! A window's link: what goes in comes out whole, only its owner gets in, and a break loses nothing.
#![allow(clippy::unwrap_used)]

use nova_link::*;
use nova_model::*;
use std::time::Duration;
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(5);

fn folder() -> (tempfile::TempDir, Local) {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    (folder, local)
}

/// The host's end of one connection.
struct Host {
    ear: Ear,
    line: Line,
    start: StartId,
    send: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.send.abort();
    }
}

impl Host {
    async fn accept(door: &mut LocalDoor, id: HostId) -> Self {
        Self::on(timeout(SOON, door.next()).await.unwrap().unwrap(), id).await
    }

    async fn on(stream: Box<dyn Stream>, id: HostId) -> Self {
        Self::hello(stream, StartId::new()).await.welcome(id)
    }

    async fn hello(stream: Box<dyn Stream>, start: StartId) -> Self {
        let (mut ear, line, send) = open(stream);
        let send = tokio::spawn(send);
        assert!(matches!(ear.next::<Up>().await.unwrap(), Up::Hello { protocol: PROTOCOL, .. }));
        Host { ear, line, start, send }
    }

    fn welcome(self, id: HostId) -> Self {
        let host = nova_model::Host {
            id,
            name: "test".into(),
            system: "test".into(),
            laptop: false,
            made: None,
            version: "0".into(),
        };
        let start = self.start;
        self.say(Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId(id.0) })
    }

    fn say(self, down: Down) -> Self {
        self.line.send(Out::words(&down).unwrap());
        self
    }

    async fn hear(&mut self) -> Up {
        timeout(SOON, self.ear.next()).await.unwrap().unwrap()
    }
}

#[tokio::test]
async fn an_answer_that_crosses_the_end_of_its_thread_is_dropped() {
    let (_folder, local) = folder();
    let (mut door, id) = (local.listen().unwrap(), HostId::new());
    let (up, mut down) = connect(Local::of(_folder.path()).unwrap(), "test");
    up.send(Up::Watch { since: None }).unwrap();
    let mut host = Host::accept(&mut door, id).await;
    let (thing, other) = (ThingId::new(), ThingId::new());
    up.send(Up::Open { thing, since: None, last: 9 }).unwrap();
    while !matches!(host.hear().await, Up::Open { .. }) {}
    let gone = Down::Rows { rev: 5, rows: vec![Row::Gone(Gone::Thing(thing))], anew: false };
    let host = host.say(gone.clone()).say(items(thing, 5, Some(false)));
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    assert_eq!(down.recv().await, Some(gone));
    // Asked again by a window that has not looked yet, and after a break: also not.
    up.send(Up::Open { thing, since: None, last: 9 }).unwrap();
    up.send(Up::Open { thing: other, since: None, last: 9 }).unwrap();
    drop(host);
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(host.hear().await, Up::Open { thing, .. } if thing == other));
}

fn items(thing: ThingId, rev: Rev, older: Option<bool>) -> Down {
    Down::Items { thing, rev, items: vec![], older, anew: false }
}

/// A host that is newer says things that this window has no words for.
#[tokio::test]
async fn what_the_window_does_not_know_is_passed_over() {
    let (folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(Local::of(folder.path()).unwrap(), "test");
    up.send(Up::Watch { since: None }).unwrap();
    let mut host = Host::accept(&mut door, HostId::new()).await;
    // Rows that nobody has asked for yet are not for anyone.
    assert_eq!(host.hear().await, Up::Watch { since: None });
    host.line.send(Out::words(&serde_json::json!({ "weather": { "sun": true } })).unwrap());
    let _host = host.say(Down::Rows { rev: 5, rows: vec![], anew: false });
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    assert_eq!(down.recv().await, Some(Down::Rows { rev: 5, rows: vec![], anew: false }));
}

#[tokio::test]
async fn frames_arrive_whole_and_in_order_however_they_are_cut() {
    let (a, b) = tokio::io::duplex(7);
    let ((_ear, line, send), (mut ear, _line, _send)) = (open(Box::new(a)), open(Box::new(b)));
    tokio::spawn(send);
    let long = "Grüße ".repeat(20_000);
    line.send(Out::words(&long).unwrap());
    line.send(Out::words(&"end").unwrap());
    assert_eq!(ear.next::<String>().await.unwrap(), long);
    assert_eq!(ear.next::<String>().await.unwrap(), "end");
    line.send(Out::words(&"never read").unwrap());
    line.end(Some(Out::words(&"bye").unwrap()));
    assert_eq!(ear.next::<String>().await.unwrap(), "bye");
    assert!(ear.frame().await.is_err());
}

#[tokio::test]
async fn a_frame_that_is_too_big_is_refused_on_both_sides() {
    assert!(Out::words(&"x".repeat(MAX)).is_err());
    let (mut a, b) = tokio::io::duplex(64);
    let (mut ear, _line, _send) = open(Box::new(b));
    tokio::io::AsyncWriteExt::write_all(&mut a, &[255, 255, 255, 255]).await.unwrap();
    assert!(ear.frame().await.is_err());
}

#[tokio::test]
async fn after_a_break_it_asks_from_where_it_was_and_sends_unanswered_acts_again() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let id = HostId::new();
    let (up, mut down) = connect(local, "test");
    let thing = ThingId::new();
    let act = |id| Up::Do(Do { id, act: Act::Stop { thing } });
    let (answered, first, second) = (ActId::new(), ActId::new(), ActId::new());
    for it in
        [Up::Watch { since: None }, Up::Open { thing, since: None, last: 50 }, act(answered), act(first), act(second)]
    {
        up.send(it).unwrap();
    }
    let mut host = Host::accept(&mut door, id).await;
    let one = host.start;
    for _ in 0..5 {
        host.hear().await;
    }
    let host = host
        .say(Down::Rows { rev: 7, rows: vec![], anew: false })
        .say(items(thing, 9, Some(false)))
        .say(Down::Done { id: answered, outcome: Outcome::Ok });
    let mut next = async || timeout(SOON, down.recv()).await.unwrap().unwrap();
    assert!(matches!(next().await, Down::Welcome { .. }));
    assert!(matches!(next().await, Down::Rows { .. }));
    assert!(matches!(next().await, Down::Items { .. }));
    assert_eq!(next().await, Down::Done { id: answered, outcome: Outcome::Ok });
    drop(host);
    assert!(matches!(next().await, Down::Bye { .. }));

    let mut host = Host::accept(&mut door, id).await;
    assert_eq!(host.hear().await, act(first));
    assert_eq!(host.hear().await, act(second));
    let since = |start, rev| Some(Since { start, rev, half: None, tail: None });
    let two = host.start;
    // It has the whole page: from another start of the same engine too it asks only for what is new (tests/resume.rs has the engine that does not know the place).
    assert_eq!(host.hear().await, Up::Open { thing, since: since(one, 9), last: 0 });
    assert_eq!(host.hear().await, Up::Watch { since: since(one, 7) });
    // The same answer twice is one answer.
    let done = Down::Done { id: first, outcome: Outcome::Ok };
    let host = host.say(done.clone()).say(done.clone()).say(items(thing, 9, Some(false)));
    assert!(matches!(next().await, Down::Welcome { .. }));
    assert_eq!(next().await, done);
    assert!(matches!(next().await, Down::Items { .. }));
    drop(host);
    assert!(matches!(next().await, Down::Bye { .. }));

    // Each says from which start it is: only the thread was caught up with there.
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(next().await, Down::Welcome { .. }));
    assert_eq!(host.hear().await, act(second));
    assert_eq!(host.hear().await, Up::Open { thing, since: since(two, 9), last: 0 });
    assert_eq!(host.hear().await, Up::Watch { since: since(one, 7) });

    // A replacement has no claim on the old host's work, even on the same road.
    drop(host);
    let mut host = Host::accept(&mut door, HostId::new()).await;
    while !matches!(next().await, Down::Welcome { .. }) {}
    let fresh = act(ActId::new());
    up.send(fresh.clone()).unwrap();
    assert_eq!(host.hear().await, fresh);
}

/// Whoever asked need not know that the line broke: the same computer hears the question again, under its number.
#[tokio::test]
async fn a_question_without_an_answer_is_asked_again_after_a_break() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let owner = HostId::new();
    let mut one = Host::accept(&mut door, owner).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    let asks = Up::Get { id: 7, get: Get::Seen { thing: ThingId::new(), item: nova_model::ItemId::new() } };
    up.send(asks.clone()).unwrap();
    assert_eq!(one.hear().await, asks);
    drop(one);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    let mut again = Host::accept(&mut door, owner).await;
    assert_eq!(again.hear().await, asks);
}

/// Hours later the letter can say something else, or nobody wants it any more. Only the person sends it.
#[tokio::test]
async fn a_press_on_send_is_never_said_again_after_a_break() {
    use nova_model::{brain::AskBrain, wrote::DoLetter};
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let owner = HostId::new();
    let send = |id| {
        let it = DoLetter::Send { id: Default::default(), says: Default::default() };
        Up::Get { id, get: Get::Inbox(AskBrain::Letter(it)) }
    };
    let asks = |id| Up::Get { id, get: Get::Agents };
    let mut next = async || timeout(SOON, down.recv()).await.unwrap().unwrap();
    let mut one = Host::accept(&mut door, owner).await;
    assert!(matches!(next().await, Down::Welcome { .. }));
    up.send(send(1)).unwrap();
    up.send(asks(2)).unwrap();
    assert_eq!((one.hear().await, one.hear().await), (send(1), asks(2)));
    drop(one);
    // Whoever pressed hears of it at once, so that nothing waits in silence.
    assert!(matches!(next().await, Down::Got { id: 1, got: Err(_) }));
    assert!(matches!(next().await, Down::Bye { .. }));
    // Neither does one go that was pressed before the line was there again.
    up.send(send(3)).unwrap();
    assert!(matches!(next().await, Down::Got { id: 3, got: Err(_) }));
    let stream = timeout(SOON, door.next()).await.unwrap().unwrap();
    up.send(send(4)).unwrap();
    up.send(asks(5)).unwrap();
    let mut again = Host::on(stream, owner).await;
    assert_eq!((again.hear().await, again.hear().await), (asks(2), asks(5)));
    assert!(matches!(next().await, Down::Welcome { .. }));
    assert!(matches!(next().await, Down::Got { id: 4, got: Err(_) }));
    // On a line that holds it goes, once.
    up.send(send(6)).unwrap();
    assert_eq!(again.hear().await, send(6));
    let _again = again.say(Down::Got { id: 6, got: Ok(Got::Runs) });
    assert_eq!(next().await, Down::Got { id: 6, got: Ok(Got::Runs) });
}

#[tokio::test]
async fn a_replacement_gets_no_old_questions_pages_or_work_queued_during_hello() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let mut one = Host::accept(&mut door, HostId::new()).await;
    let thing = ThingId::new();
    for old in [
        Up::Get { id: 1, get: Get::Agents },
        Up::Pages(vec![thing]),
        Up::Keeps(vec![thing]),
        Up::Rests(vec![thing]),
        Up::Yours(vec![Yours { page: thing, by: thing, turn: None }]),
        Up::Lent(vec![Lent {
            id: LentId::new(),
            to: thing,
            name: "One".into(),
            program: "Office".into(),
            tab: false,
            whole: false,
            needs: None,
        }]),
    ] {
        up.send(old.clone()).unwrap();
        assert_eq!(one.hear().await, old);
    }
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    drop(one);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    // The client is waiting for Welcome. This is still for the first computer.
    let stream = timeout(SOON, door.next()).await.unwrap().unwrap();
    up.send(Up::Do(Do { id: ActId::new(), act: Act::Rights(Rights::Reads) })).unwrap();
    let mut two = Host::on(stream, HostId::new()).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    let fresh = Up::Get { id: 2, get: Get::Agents };
    up.send(fresh.clone()).unwrap();
    assert_eq!(two.hear().await, fresh);
}

#[tokio::test]
async fn a_receipt_before_the_host_introduces_itself_cannot_finish_an_act() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let owner = HostId::new();
    let mut one = Host::accept(&mut door, owner).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    let id = ActId::new();
    let act = Up::Do(Do { id, act: Act::Rights(Rights::Reads) });
    up.send(act.clone()).unwrap();
    assert_eq!(one.hear().await, act);
    drop(one);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    let (mut ear, line, send) = open(timeout(SOON, door.next()).await.unwrap().unwrap());
    let sending = tokio::spawn(send);
    assert!(matches!(ear.next::<Up>().await.unwrap(), Up::Hello { .. }));
    line.send(Out::words(&Down::Done { id, outcome: Outcome::Ok }).unwrap());
    let mut back = Host::accept(&mut door, owner).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    assert_eq!(back.hear().await, act);
    sending.abort();
}

#[tokio::test]
async fn a_save_completed_after_the_link_changed_hosts_still_belongs_to_the_first() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect_to(local, "test", Default::default());
    let (a, b) = (HostId::new(), HostId::new());
    let mut one = Host::accept(&mut door, a).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    let old = Up::Do(Do { id: ActId::new(), act: Act::Rights(Rights::Reads) });
    up.send((Some(a), old.clone())).unwrap();
    assert_eq!(one.hear().await, old);
    let Up::Do(it) = old else { unreachable!() };
    let one = one.say(Down::Done { id: it.id, outcome: Outcome::Ok });
    assert!(matches!(down.recv().await, Some(Down::Done { .. })));
    drop(one);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    let mut two = Host::accept(&mut door, b).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    // The link knows about the change before the window finishes saving.
    let late = Up::Do(Do { id: ActId::new(), act: Act::Rights(Rights::Reads) });
    up.send((Some(a), late)).unwrap();
    let fresh = Up::Get { id: 3, get: Get::Agents };
    up.send((Some(b), fresh.clone())).unwrap();
    assert_eq!(two.hear().await, fresh);
}

#[tokio::test]
async fn a_saved_host_can_receive_work_before_its_first_welcome() {
    for same in [true, false] {
        let (_folder, local) = folder();
        let (up, mut down) = connect_to(local.clone(), "test", Default::default());
        let owner = HostId::new();
        let act = Up::Do(Do { id: ActId::new(), act: Act::Rights(Rights::Reads) });
        up.send((Some(owner), act.clone())).unwrap();
        // The first dial failed. The link can already have taken the work off the channel.
        assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
        let mut door = local.listen().unwrap();
        let id = if same { owner } else { HostId::new() };
        let mut host = Host::accept(&mut door, id).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        let fresh = Up::Get { id: 1, get: Get::Agents };
        up.send((Some(id), fresh.clone())).unwrap();
        if same {
            assert_eq!(host.hear().await, act);
        }
        assert_eq!(host.hear().await, fresh);
    }
}

#[tokio::test]
async fn a_thread_closed_and_opened_again_does_not_hear_the_old_one() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let thing = ThingId::new();
    let mut host = Host::accept(&mut door, HostId::new()).await;
    let grow = |text: &str| Down::Grow { thing, item: ItemId::new(), at: 0, text: text.into() };
    up.send(Up::Open { thing, since: None, last: 5 }).unwrap();
    host.hear().await;
    let host = host.say(grow("too early")).say(items(thing, 3, Some(false))).say(grow("fine"));
    assert!(matches!(down.recv().await.unwrap(), Down::Welcome { .. }));
    assert!(matches!(down.recv().await.unwrap(), Down::Items { .. }));
    assert!(matches!(down.recv().await.unwrap(), Down::Grow { text, .. } if text == "fine"));
    drop(host);
}

/// Type, press Enter, close the window.
#[tokio::test]
async fn what_was_said_right_before_the_window_closed_arrives() {
    for connected in [true, false] {
        let (_folder, local) = folder();
        // The window can leave its last words for this host only.
        let id = HostId::new();
        let mut door = local.listen().unwrap();
        let (up, mut down) = connect(local.clone(), "test");
        if connected {
            let _there = Host::accept(&mut door, id).await;
            assert!(matches!(down.recv().await.unwrap(), Down::Welcome { .. }));
        }
        // The host goes away and comes back a moment later, or was never there so far.
        drop(door);
        let it = Do { id: ActId::new(), act: Act::Stop { thing: ThingId::new() } };
        up.send(Up::Do(it.clone())).unwrap();
        drop((down, up));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let mut door = local.listen().unwrap();
        let mut host = Host::accept(&mut door, id).await;
        assert_eq!(host.hear().await, Up::Do(it));
    }
}

#[tokio::test]
async fn a_window_can_wait_until_all_it_said_is_answered() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let mut host = Host::accept(&mut door, HostId::new()).await;
    let ids = [ActId::new(), ActId::new()];
    for id in ids {
        up.send(Up::Do(Do { id, act: Act::Stop { thing: ThingId::new() } })).unwrap();
    }
    drop(up);
    let mut answers = 0;
    let wait = async {
        while let Some(down) = down.recv().await {
            answers += usize::from(matches!(down, Down::Done { .. }));
        }
    };
    let answer = async {
        for _ in ids {
            let Up::Do(it) = host.hear().await else { panic!("not an act") };
            host.line.send(Out::words(&Down::Done { id: it.id, outcome: Outcome::Ok }).unwrap());
        }
    };
    timeout(Duration::from_secs(1), async { tokio::join!(wait, answer) }).await.expect("it never ended");
    assert_eq!(answers, 2);
}

#[tokio::test]
async fn a_window_with_nothing_left_to_say_lets_go_at_once() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let ends = connect(local, "test");
    let mut host = Host::accept(&mut door, HostId::new()).await;
    drop(ends);
    let end = timeout(Duration::from_secs(1), host.ear.frame()).await;
    assert!(end.expect("it still holds the line").is_err());
}

/// A window whose host never answers may close all the same.
#[tokio::test(start_paused = true)]
async fn a_window_does_not_wait_forever_for_a_host_that_is_not_there() {
    struct Nowhere;
    impl Road for Nowhere {
        fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
            Box::pin(async { Err(std::io::ErrorKind::NotFound.into()) })
        }
    }
    let (up, mut down) = connect(Nowhere, "test");
    up.send(Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: ThingId::new() } })).unwrap();
    drop(up);
    let start = tokio::time::Instant::now();
    while down.recv().await.is_some() {}
    let took = start.elapsed();
    assert!(took >= Duration::from_secs(3) && took < Duration::from_secs(10), "{took:?}");
}

/// Another program can find the door too, and say anything.
#[tokio::test]
async fn nonsense_at_the_door_is_dropped_and_the_next_window_gets_in() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let web = b"GET / HTTP/1.1\r\n\r\n".as_slice();
    for words in [web, &[0; 4], &[2, 0, 0, 0, b'{', b'x']] {
        let mut odd = local.dial().await.unwrap();
        let (mut ear, _line, _send) = open(timeout(SOON, door.next()).await.unwrap().unwrap());
        tokio::io::AsyncWriteExt::write_all(&mut odd, words).await.unwrap();
        assert!(timeout(SOON, ear.next::<Up>()).await.unwrap().is_err(), "{words:?}");
    }
    let (_up, mut down) = connect(local, "test");
    let _host = Host::accept(&mut door, HostId::new()).await;
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
}

/// A window that closes while it comes in has left before it is let in. A Mac then knows nobody any more on that line, and that
/// says nothing about the door: who comes next gets in.
#[tokio::test]
async fn who_leaves_before_they_are_let_in_does_not_shut_the_door() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    for _ in 0..3 {
        drop(local.dial().await.unwrap());
        // Some systems still hand over who has left.
        if let Ok(came) = timeout(Duration::from_millis(50), door.next()).await {
            came.map(drop).unwrap();
        }
    }
    let mut stays = local.dial().await.unwrap();
    let mut came = timeout(SOON, door.next()).await.unwrap().unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut stays, b"here").await.unwrap();
    let mut words = [0; 4];
    timeout(SOON, tokio::io::AsyncReadExt::read_exact(&mut came, &mut words)).await.unwrap().unwrap();
    assert_eq!(&words, b"here");
}

/// Not only that we may come in: that nobody else can. The nobody is the system's own anonymous person.
#[cfg(windows)]
#[tokio::test]
async fn nobody_else_on_this_computer_gets_in() {
    use std::io;
    use tokio::net::windows::named_pipe::ServerOptions;
    use windows_sys::Win32::{
        Security::{ImpersonateAnonymousToken, RevertToSelf},
        System::Threading::GetCurrentThread,
    };

    let nobody_opens = |name: String| {
        std::thread::spawn(move || {
            // SAFETY: only this thread, which ends right after.
            assert_ne!(unsafe { ImpersonateAnonymousToken(GetCurrentThread()) }, 0);
            let opened = std::fs::File::open(name).map(drop);
            unsafe { RevertToSelf() };
            opened
        })
        .join()
        .unwrap()
    };
    // A pipe made the usual way lets nobody read: the check can find what it looks for.
    let usual = r"\\.\pipe\nova-test-usual".to_owned() + &ActId::new().to_string();
    let _usual = ServerOptions::new().create(&usual).unwrap();
    nobody_opens(usual).unwrap();

    let (folder, local) = folder();
    let _door = local.listen().unwrap();
    let id: uuid::Uuid = std::fs::read_to_string(folder.path().join("host.door")).unwrap().parse().unwrap();
    let name = format!(r"\\.\pipe\nova-{}", id.simple());
    assert_eq!(nobody_opens(name).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    local.dial().await.unwrap();
}

/// Gives the client one end of a pipe in memory each time it dials.
struct Memory(std::sync::Mutex<Vec<Box<dyn Stream>>>);

impl Road for Memory {
    fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
        let next = self.0.lock().unwrap().pop();
        Box::pin(async move { next.ok_or_else(|| std::io::ErrorKind::NotFound.into()) })
    }
}

/// The window stands still, and news wait for room in it, when the line breaks.
#[tokio::test(start_paused = true)]
async fn a_line_that_breaks_while_the_window_stands_still_loses_nothing() {
    let (one, first) = tokio::io::duplex(4 << 20);
    let (two, second) = tokio::io::duplex(4 << 20);
    let (up, mut down) = connect(Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)])), "slow");
    up.send(Up::Watch { since: None }).unwrap();
    // A long act is on its way up, so the client notices at once when the line breaks.
    let act = Act::Rename { id: ThingId::new(), name: "x".repeat(8 << 20) };
    up.send(Up::Do(Do { id: ActId::new(), act })).unwrap();
    let id = HostId::new();
    let mut host = Host::on(Box::new(first), id).await;
    assert!(matches!(host.hear().await, Up::Watch { .. }));
    for rev in 1..=400 {
        host = host.say(Down::Rows { rev, rows: vec![], anew: false });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(host);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let asks = tokio::spawn(async move {
        let mut host = Host::on(Box::new(second), id).await;
        loop {
            if let Up::Watch { since } = host.hear().await {
                return since;
            }
        }
    });
    let mut last = 0;
    while let Ok(Some(down)) = timeout(Duration::from_secs(1), down.recv()).await {
        if let Down::Rows { rev, .. } = down {
            last = rev;
        }
    }
    assert!(last > 100, "nothing came");
    assert_eq!(
        asks.await.unwrap().map_or(0, |s| s.rev),
        last,
        "it asks for what came after something that the window never got"
    );
}

#[tokio::test(start_paused = true)]
async fn a_host_that_ends_the_line_at_once_is_asked_less_and_less_often() {
    // More than it may ask for, so that asking too often is seen. The last one goes first.
    let pipes = (0..20).map(|_| tokio::io::duplex(4096));
    let (near, far): (Vec<_>, Vec<_>) = pipes.map(|(near, far)| (Box::new(near) as Box<dyn Stream>, far)).unzip();
    let (up, mut down) = connect(Memory(std::sync::Mutex::new(near)), "test");
    up.send(Up::Do(Do { id: ActId::new(), act: Act::Seen { id: ThingId::new() } })).unwrap();
    tokio::spawn(async move { while down.recv().await.is_some() {} });
    let id = HostId::new();
    let mut times = 0;
    let _ = timeout(Duration::from_secs(3), async {
        for far in far.into_iter().rev() {
            let mut host = Host::on(Box::new(far), id).await;
            while !matches!(host.hear().await, Up::Do(_)) {}
            host.line.end(None);
            times += 1;
        }
    })
    .await;
    assert!((3..10).contains(&times), "it came {times} times in 3 s");
}

/// Whoever could work out the name of the door could take it first.
#[tokio::test]
async fn each_start_has_a_door_that_nobody_can_know_before() {
    let (folder, local) = folder();
    let _first = local.listen().unwrap();
    let mut second = local.listen().expect("the name was taken");
    let dial = local.dial();
    let (near, far) = tokio::join!(timeout(SOON, second.next()), dial);
    assert!(near.unwrap().is_ok() && far.is_ok(), "a window goes to the door of the last start");
    drop(folder);
}

#[cfg(windows)]
#[tokio::test]
async fn a_folder_with_two_names_has_one_door() {
    let place = tempfile::tempdir().unwrap();
    let (real, other) = (place.path().join("real"), place.path().join("other"));
    std::fs::create_dir(&real).unwrap();
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&other).arg(&real).output().unwrap();
    assert!(made.status.success());
    let mut door = Local::of(&real).unwrap().listen().unwrap();
    let road = Local::of(&other).unwrap();
    let (near, far) = tokio::join!(timeout(SOON, door.next()), road.dial());
    far.expect("not found by its other name");
    assert!(near.unwrap().is_ok());
}

/// It breaks all the time, but each time something got done.
#[tokio::test]
async fn a_line_that_gets_acts_done_is_tried_again_at_once() {
    let (folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(Local::of(folder.path()).unwrap(), "test");
    for _ in 0..30 {
        up.send(Up::Do(Do { id: ActId::new(), act: Act::Seen { id: ThingId::new() } })).unwrap();
    }
    tokio::spawn(async move { while down.recv().await.is_some() {} });
    let id = HostId::new();
    let all = async {
        for _ in 0..30 {
            let mut host = Host::accept(&mut door, id).await;
            let Up::Do(it) = host.hear().await else { panic!("not an act") };
            let host = host.say(Down::Done { id: it.id, outcome: Outcome::Ok });
            tokio::time::sleep(Duration::from_millis(5)).await;
            drop(host);
        }
    };
    timeout(SOON, all).await.expect("the pauses grew");
}

/// A yes that was not answered yet comes again after a break, and it lends nothing when the window it means comes later.
#[tokio::test]
async fn what_is_lent_is_said_again_before_the_acts() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let id = HostId::new();
    let (up, _down) = connect(local, "test");
    let to = ThingId::new();
    let lent = Up::Lent(vec![Lent {
        id: LentId::new(),
        to,
        name: "Till".into(),
        program: "Till".into(),
        tab: false,
        whole: false,
        needs: None,
    }]);
    let act = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: to } });
    up.send(act.clone()).unwrap();
    up.send(Up::Lent(vec![])).unwrap();
    up.send(lent.clone()).unwrap();
    let mut host = Host::accept(&mut door, id).await;
    for _ in 0..3 {
        host.hear().await;
    }
    drop(host);
    let mut host = Host::accept(&mut door, id).await;
    assert_eq!((host.hear().await, host.hear().await), (lent, act));
}

fn waiting_tab() -> Lent {
    let needs = LentNeeds { id: AskId::new(), what: Needs::Turn, text: "Check the total".into(), why: "Till".into() };
    Lent {
        id: LentId::new(),
        to: ThingId::new(),
        name: "Till".into(),
        program: "Chrome".into(),
        tab: true,
        whole: false,
        needs: Some(needs),
    }
}

#[tokio::test]
async fn only_a_live_window_keeps_its_tabs_while_the_last_actions_finish() {
    for close in [false, true] {
        let (one, first) = tokio::io::duplex(4096);
        let (two, second) = tokio::io::duplex(4096);
        let road = Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)]));
        let (mut window, mut down) = connect_window(road, "test", Default::default());
        let id = HostId::new();
        let mut host = timeout(SOON, Host::on(Box::new(first), id)).await.unwrap();
        let start = host.start;
        assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
        assert!(!window.welcomed());
        let mut tab = waiting_tab();
        let native = Lent { tab: false, ..waiting_tab() };
        let actions = [ActId::new(), ActId::new()];
        let seen = |id| Up::Do(Do { id, act: Act::Seen { id: native.to } });
        for word in [Up::Lent(vec![native.clone(), tab.clone()]), seen(actions[0])] {
            window.say(Some(id), word.clone());
            assert_eq!(host.hear().await, word);
        }
        drop(host);

        // Both the saved list and a buffered title change belong to the closing window.
        let back = timeout(SOON, Host::hello(Box::new(second), start)).await.unwrap();
        let changed = Lent { name: "New title".into(), ..tab.clone() };
        window.say(Some(id), Up::Lent(vec![native.clone(), changed.clone()]));
        window.say(Some(id), seen(actions[1]));
        let live = (!close).then_some(window);
        let mut back = back.welcome(id);
        tab.needs = None;
        for (action, loan) in actions.into_iter().zip([tab, Lent { needs: None, ..changed }]) {
            let mut expected = vec![native.clone()];
            if !close {
                expected.push(loan);
            }
            assert_eq!(back.hear().await, Up::Lent(expected));
            assert_eq!(back.hear().await, seen(action));
            back.line.send(Out::words(&Down::Done { id: action, outcome: Outcome::Ok }).unwrap());
        }
        drop(live);
        let mut receipts = Vec::new();
        while let Some(word) = timeout(SOON, down.recv()).await.unwrap() {
            if let Down::Done { id, outcome: Outcome::Ok } = word {
                receipts.push(id);
            }
        }
        assert_eq!(receipts, actions);
    }
}

#[tokio::test]
async fn an_empty_replacement_replays_before_the_act_without_the_old_tab() {
    let (one, first) = tokio::io::duplex(4096);
    let (two, second) = tokio::io::duplex(4096);
    let (up, _down) = connect(Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)])), "test");
    let id = HostId::new();
    let mut host = timeout(SOON, Host::on(Box::new(first), id)).await.unwrap();
    let tab = waiting_tab();
    let act = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: tab.to } });
    for report in [Up::Lent(vec![tab]), act.clone(), Up::Lent(vec![])] {
        up.send(report.clone()).unwrap();
        assert_eq!(host.hear().await, report);
    }
    drop(host);
    let mut host = timeout(SOON, Host::on(Box::new(second), id)).await.unwrap();
    assert_eq!((host.hear().await, host.hear().await), (Up::Lent(vec![]), act));
}

#[tokio::test]
async fn a_fast_welcome_cannot_reopen_a_tab_question_before_the_window_listens() {
    struct Quick(Memory);
    impl Road for Quick {
        fn patience(&self) -> Duration {
            Duration::from_secs(60)
        }

        fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
            self.0.dial()
        }
    }

    let (one, first) = tokio::io::duplex(4096);
    let (two, second) = tokio::io::duplex(4096);
    let road = Quick(Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)])));
    let (up, mut down) = connect(road, "test");
    let id = HostId::new();
    let mut host = timeout(SOON, Host::on(Box::new(first), id)).await.unwrap();
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    let mut tab = waiting_tab();
    let owner = Lent { tab: false, program: "Shop".into(), ..waiting_tab() };
    let old = Up::Lent(vec![tab.clone(), owner.clone()]);
    let act = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: tab.to } });
    up.send(old.clone()).unwrap();
    up.send(act.clone()).unwrap();
    assert_eq!(host.hear().await, old);
    assert_eq!(host.hear().await, act);
    drop(host);

    // The window has not read the new Welcome or sent a correction. Inspect the first replay before any act.
    let mut host = timeout(SOON, Host::on(Box::new(second), id)).await.unwrap();
    let Up::Lent(all) = host.hear().await else { panic!("the live owner must precede the act") };
    assert!(all.contains(&owner), "the native window still needs the person");
    assert!(all.iter().all(|it| !it.tab || it.needs.is_none()), "stale tab question replayed: {all:?}");
    assert_eq!(host.hear().await, act);
    let greeting = timeout(SOON, down.recv()).await.unwrap();
    assert!(matches!(greeting, Some(Down::Welcome { .. })), "no intervening Bye");

    // This same tab can still make a fresh handoff after the window hears the greeting.
    tab.needs.as_mut().unwrap().id = AskId::new();
    let fresh = Up::Lent(vec![tab, owner]);
    up.send(fresh.clone()).unwrap();
    assert_eq!(host.hear().await, fresh);
}

#[tokio::test(start_paused = true)]
async fn a_tab_question_queued_during_hello_cannot_return_on_the_same_host() {
    let (one, first) = tokio::io::duplex(4096);
    let (two, second) = tokio::io::duplex(4096);
    let road = Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)]));
    let (up, mut down) = connect_to(road, "window", Default::default());
    let id = HostId::new();
    let mut host = timeout(SOON, Host::on(Box::new(first), id)).await.unwrap();
    let start = host.start;
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    let mut tab = waiting_tab();
    let owner = Lent { tab: false, program: "Shop".into(), ..waiting_tab() };
    let pending = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: tab.to } });
    for word in [Up::Lent(vec![tab.clone(), owner.clone()]), pending.clone()] {
        up.send((Some(id), word.clone())).unwrap();
        assert_eq!(host.hear().await, word);
    }

    let (live, peer) = tokio::io::duplex(4096);
    let road = Memory(std::sync::Mutex::new(vec![Box::new(live)]));
    let (other_up, mut other_down) = connect_to(road, "window", Default::default());
    let other_id = HostId::new();
    let mut other = timeout(SOON, Host::on(Box::new(peer), other_id)).await.unwrap();
    assert!(matches!(timeout(SOON, other_down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    let mut theirs = waiting_tab();
    let before = Up::Lent(vec![theirs.clone()]);
    other_up.send((Some(other_id), before.clone())).unwrap();
    assert_eq!(other.hear().await, before);
    drop(host);

    // Read Hello but leave the client waiting for this same engine.
    let back = timeout(SOON, Host::hello(Box::new(second), start)).await.unwrap();

    // A title changed before the window heard Bye. Then Chrome closed the tab.
    tab.name = "Till receipt".into();
    up.send((Some(id), Up::Lent(vec![tab.clone(), owner.clone()]))).unwrap();
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Bye { .. })));
    up.send((Some(id), Up::Lent(vec![owner.clone()]))).unwrap();
    let fence = Up::Do(Do { id: ActId::new(), act: Act::Seen { id: owner.to } });
    up.send((Some(id), fence.clone())).unwrap();
    let mut back = back.welcome(id);

    let mut reports = Vec::new();
    let mut replayed = false;
    loop {
        match back.hear().await {
            Up::Lent(all) => reports.push(all),
            word if word == pending => {
                assert!(!reports.is_empty(), "the owner must precede the act");
                assert!(!replayed, "the pending act arrived twice");
                replayed = true;
            }
            word if word == fence => break,
            word => panic!("unexpected word before the fence: {word:?}"),
        }
    }
    assert!(replayed);
    assert_eq!(reports.last(), Some(&vec![owner.clone()]), "the tab is gone");
    for all in &reports {
        assert!(all.iter().filter(|it| !it.tab).eq([&owner]), "the native question changed: {all:?}");
    }

    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    let next = Lent { to: tab.to, ..waiting_tab() };
    assert_ne!(next.needs.as_ref().unwrap().id, tab.needs.as_ref().unwrap().id);
    let fresh = Up::Lent(vec![owner, next]);
    up.send((Some(id), fresh.clone())).unwrap();
    assert_eq!(back.hear().await, fresh);

    // The other road still carries its original question, even on a new report.
    theirs.name = "Order".into();
    let after = Up::Lent(vec![theirs]);
    other_up.send((Some(other_id), after.clone())).unwrap();
    assert_eq!(other.hear().await, after);

    for all in &reports {
        assert!(all.iter().all(|it| !it.tab || it.needs.is_none()), "stale tab question during Hello: {all:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_unseen_tab_turn_cannot_cross_a_same_host_welcome() {
    tab_turn_in_flight(true).await;
}

#[tokio::test(start_paused = true)]
async fn an_unseen_tab_turn_cannot_survive_the_retry_wait() {
    tab_turn_in_flight(false).await;
}

async fn tab_turn_in_flight(during_hello: bool) {
    let (one, first) = tokio::io::duplex(4096);
    let (two, second) = tokio::io::duplex(4096);
    let road = Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)]));
    let (up, mut down) = connect_to(road, "window", Default::default());
    let id = HostId::new();
    let mut tab = waiting_tab();
    let initial = Up::Lent(vec![tab.clone()]);
    // Before the first yield even the first dial is still ahead of us.
    up.send((Some(id), initial.clone())).unwrap();
    let mut host = timeout(SOON, Host::on(Box::new(first), id)).await.unwrap();
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    assert_eq!(host.hear().await, initial);
    let start = host.start;

    let mut unseen = tab.clone();
    unseen.name = "Till receipt".into();
    unseen.needs.as_mut().unwrap().id = AskId::new();
    assert_ne!(unseen.needs.as_ref().unwrap().id, tab.needs.as_ref().unwrap().id);
    drop(host);
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Bye { .. })));

    let wrong = HostId::new();
    let queue = || {
        up.send((Some(id), Up::Lent(vec![unseen.clone()]))).unwrap();
        up.send((Some(wrong), Up::Lent(vec![waiting_tab()]))).unwrap();
        up.send((Some(wrong), Up::Busy(true))).unwrap();
    };
    // With time paused the retry timer cannot win while the window has runnable work.
    if !during_hello {
        queue();
    }
    let back = timeout(SOON, Host::hello(Box::new(second), start)).await.unwrap();
    if during_hello {
        queue();
    }
    let mut back = back.welcome(id);
    assert!(matches!(timeout(SOON, down.recv()).await.unwrap(), Some(Down::Welcome { .. })));

    let fence = Up::Do(Do { id: ActId::new(), act: Act::Seen { id: tab.to } });
    up.send((Some(id), fence.clone())).unwrap();
    let mut next = tab.clone();
    next.needs.as_mut().unwrap().id = AskId::new();
    let fresh = Up::Lent(vec![next]);
    up.send((Some(id), fresh.clone())).unwrap();

    let mut last = None;
    loop {
        let word = back.hear().await;
        if word == fence {
            break;
        }
        let Up::Lent(all) = word else { panic!("unexpected word before Seen: {word:?}") };
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, tab.id, "another host's loan crossed the link");
        assert!(all[0].needs.is_none(), "a pre-Welcome Turn reached the host: {all:?}");
        last = Some(all);
    }
    assert_eq!(last, Some(vec![Lent { needs: None, ..unseen }]));
    assert_eq!(back.hear().await, fresh);

    // Even after Welcome a delayed title update can carry the original question.
    tab.name = "Till total".into();
    up.send((Some(id), Up::Lent(vec![tab.clone()]))).unwrap();
    assert_eq!(back.hear().await, Up::Lent(vec![Lent { needs: None, ..tab }]));
}

struct WindowLink {
    up: WindowSender,
    down: tokio::sync::mpsc::Receiver<Down>,
    id: HostId,
    start: StartId,
}

impl WindowLink {
    fn new(road: impl Road) -> Self {
        let (up, down) = connect_window(road, "window", Default::default());
        Self { up, down, id: HostId::new(), start: StartId::new() }
    }

    fn say(&self, word: Up) {
        self.up.say(Some(self.id), word);
    }

    async fn read(&mut self) -> Down {
        timeout(SOON, self.down.recv()).await.unwrap().unwrap()
    }

    fn process(&mut self, greeting: Down) {
        let Down::Welcome { host, start, .. } = greeting else { panic!("unexpected greeting: {greeting:?}") };
        assert_eq!((host.id, start), (self.id, self.start));
        self.up.welcomed();
    }
}

#[tokio::test(start_paused = true)]
async fn a_tab_turn_held_until_after_replay_cannot_cross_an_unread_welcome() {
    held_tab_turn(Waiting::Unread).await;
}

#[tokio::test(start_paused = true)]
async fn reading_a_welcome_without_processing_it_cannot_release_a_held_tab_turn() {
    held_tab_turn(Waiting::Posted).await;
}

#[tokio::test(start_paused = true)]
async fn processing_the_first_of_two_returns_cannot_release_a_held_tab_turn() {
    held_tab_turn(Waiting::SecondReturn).await;
}

enum Waiting {
    Unread,
    Posted,
    SecondReturn,
}

async fn held_tab_turn(waiting: Waiting) {
    struct Quick(Memory);
    impl Road for Quick {
        fn patience(&self) -> Duration {
            Duration::from_secs(60)
        }

        fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
            self.0.dial()
        }
    }

    let (one, first) = tokio::io::duplex(4096);
    let (two, second) = tokio::io::duplex(4096);
    let (three, third) = tokio::io::duplex(4096);
    let road = Quick(Memory(std::sync::Mutex::new(vec![Box::new(three), Box::new(two), Box::new(one)])));
    let mut window = WindowLink::new(road);
    let (id, start) = (window.id, window.start);
    let welcome = async |peer| timeout(SOON, Host::hello(Box::new(peer), start)).await.unwrap().welcome(id);

    // Before the first dial there is no previous handoff to retire.
    let initial = Up::Lent(vec![waiting_tab()]);
    window.say(initial.clone());
    let mut host = welcome(first).await;
    assert_eq!(host.hear().await, initial);
    let greeting = window.read().await;
    window.process(greeting);

    let tab = Lent { needs: None, ..waiting_tab() };
    let owner = Lent { tab: false, program: "Shop".into(), ..waiting_tab() };
    let mut mouse = waiting_tab();
    mouse.needs.as_mut().unwrap().what = Needs::Mouse;
    let report = |tab| Up::Lent(vec![tab, owner.clone(), mouse.clone()]);
    let before = report(tab.clone());
    let pending = Up::Do(Do { id: ActId::new(), act: Act::Stop { thing: tab.to } });
    for word in [before.clone(), pending.clone()] {
        window.say(word.clone());
        assert_eq!(host.hear().await, word);
    }

    // The save holds this report outside the link through each Welcome and replay.
    let held = Lent { name: "Receipt".into(), needs: waiting_tab().needs, ..tab };
    drop(host);
    let replay = async |peer| {
        let mut back = welcome(peer).await;
        assert_eq!(back.hear().await, before);
        assert_eq!(back.hear().await, pending);
        back
    };
    let mut back = replay(second).await;
    if matches!(waiting, Waiting::SecondReturn) {
        drop(back);
        back = replay(third).await;
        let earlier = window.read().await;
        window.process(earlier);
    }
    let posted = match waiting {
        Waiting::Unread => None,
        Waiting::Posted | Waiting::SecondReturn => Some(window.read().await),
    };

    let fence = Up::Do(Do { id: ActId::new(), act: Act::Seen { id: held.to } });
    window.say(report(held.clone()));
    window.say(fence.clone());
    let received = back.hear().await;
    assert_eq!(back.hear().await, fence);

    let latest = match posted {
        Some(greeting) => greeting,
        None => window.read().await,
    };
    window.process(latest);
    let fresh = Lent { needs: waiting_tab().needs, ..held.clone() };
    assert_ne!(fresh.needs.as_ref().unwrap().id, held.needs.as_ref().unwrap().id);
    let renamed = Lent { name: "Paid".into(), ..fresh.clone() };
    let withdrawn = Lent { needs: None, ..renamed.clone() };
    for word in [report(fresh), report(renamed), report(withdrawn), Up::Lent(vec![])] {
        window.say(word.clone());
        assert_eq!(back.hear().await, word);
    }
    assert_eq!(received, report(Lent { needs: None, ..held }), "a held Turn crossed the return before Seen");
}

/// Who looked at how busy the computer is still does after a break, and who stopped does not.
#[tokio::test]
async fn the_wish_to_hear_how_busy_it_is_outlives_a_break_and_ends_with_a_no() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let id = HostId::new();
    let (up, _down) = connect(local, "test");
    let watch = Up::Watch { since: None };
    up.send(watch.clone()).unwrap();
    up.send(Up::Busy(true)).unwrap();
    up.send(Up::Offers(true)).unwrap();
    let mut host = Host::accept(&mut door, id).await;
    assert_eq!((host.hear().await, host.hear().await, host.hear().await), (watch, Up::Busy(true), Up::Offers(true)));
    drop(host);
    let mut host = Host::accept(&mut door, id).await;
    assert_eq!(host.hear().await, Up::Offers(true));
    assert!(matches!(host.hear().await, Up::Watch { .. }));
    assert_eq!(host.hear().await, Up::Busy(true));
    up.send(Up::Busy(false)).unwrap();
    up.send(Up::Offers(false)).unwrap();
    assert_eq!((host.hear().await, host.hear().await), (Up::Busy(false), Up::Offers(false)));
    drop(host);
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(host.hear().await, Up::Watch { .. }));
    let end = Up::Close { thing: ThingId::new() };
    up.send(end.clone()).unwrap();
    assert_eq!(host.hear().await, end, "nobody looks any more");
}

/// The window itself says no to what no frame can hold. With no room for that no, a break must not take it away: the
/// words would be on their way for ever.
#[tokio::test]
async fn a_no_of_the_window_itself_outlives_a_break_while_nobody_reads() {
    let (one, first) = tokio::io::duplex(4 << 20);
    let (two, second) = tokio::io::duplex(4 << 20);
    let (up, mut down) = connect(Memory(std::sync::Mutex::new(vec![Box::new(two), Box::new(one)])), "slow");
    let act = |act| Do { id: ActId::new(), act };
    let rename = |bytes| act(Act::Rename { id: ThingId::new(), name: "x".repeat(bytes) });
    let (slow, long, next) = (rename(8 << 20), rename(MAX), act(Act::Stop { thing: ThingId::new() }));
    up.send(Up::Watch { since: None }).unwrap();
    // It is still on its way up, so the client notices at once when the line breaks.
    up.send(Up::Do(slow.clone())).unwrap();
    let id = HostId::new();
    let mut host = Host::on(Box::new(first), id).await;
    assert_eq!(host.hear().await, Up::Watch { since: None });
    // With the welcome these are all that the window has room for.
    for rev in 1..256 {
        host = host.say(Down::Rows { rev, rows: vec![], anew: false });
    }
    while down.len() < 256 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    up.send(Up::Do(long.clone())).unwrap();
    up.send(Up::Do(next.clone())).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(host);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let nos = async {
        let mut nos = vec![];
        loop {
            match down.recv().await.unwrap() {
                Down::Done { id, outcome } => nos.push((id, matches!(outcome, Outcome::No(_)))),
                Down::Welcome { .. } if !nos.is_empty() => return nos,
                Down::Bye { .. } | Down::Welcome { .. } | Down::Rows { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    };
    let again = async {
        let mut host = Host::on(Box::new(second), id).await;
        assert_eq!(
            [host.hear().await, host.hear().await],
            [Up::Do(slow), Up::Do(next)],
            "said again, without the long one"
        );
        host
    };
    let (nos, _host) = timeout(SOON, async { tokio::join!(nos, again) }).await.expect("the no never came");
    assert_eq!(nos, [(long.id, true)]);
}

/// Signing out, switching off, or dropping a server must prevent a pending SignIn from replaying on reconnect.
#[tokio::test]
async fn signing_out_drops_pending_sign_in_from_reconnect_replay() {
    use nova_model::servers::{AskServer, DoServer};

    for stop in [|id| DoServer::SignOut { id }, |id| DoServer::Switch { id, on: false }, |id| DoServer::Drop { id }] {
        let (_folder, local) = folder();
        let mut door = local.listen().unwrap();
        let (up, mut down) = connect(local, "test");
        let id = HostId::new();
        let mut host = Host::accept(&mut door, id).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));

        let server = ServerId::new();
        let sign_in = Up::Get { id: 1, get: Get::Server(AskServer::SignIn { server }) };
        let cancel = Up::Do(Do { id: ActId::new(), act: Act::Server(stop(server)) });
        up.send(sign_in.clone()).unwrap();
        assert_eq!(host.hear().await, sign_in);
        up.send(cancel.clone()).unwrap();
        assert_eq!(host.hear().await, cancel);

        drop(host);
        assert!(matches!(down.recv().await, Some(Down::Bye { .. })));

        let mut host = Host::accept(&mut door, id).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        let sentinel = Up::Get { id: 2, get: Get::Agents };
        up.send(sentinel.clone()).unwrap();
        assert_eq!(host.hear().await, cancel);
        assert_eq!(host.hear().await, sentinel, "cancelled SignIn must not replay on reconnect");
    }
}

/// It names no turn. The line broke right after the press, or the computer slept, and two hours later it ended what ran by then.
#[tokio::test]
async fn a_stop_that_was_pressed_long_ago_goes_nowhere() {
    let ago = |secs: u64| {
        let (now, nanos) = ActId::new().0.get_timestamp().unwrap().to_unix();
        ActId(uuid::Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, now - secs, nanos)))
    };
    let thing = ThingId::new();
    let stop = |secs| Up::Do(Do { id: ago(secs), act: Act::Stop { thing } });
    let halt = |secs| Up::Do(Do { id: ago(secs), act: Act::Halt { thing, task: 3, now: false, with: vec![] } });
    // Whatever ends something by its name can wait as long as a message does.
    let settles = Up::Do(Do { id: ago(7_200), act: Act::Settle { id: thing, settled: true, at: None } });
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect_to(local, "test", Default::default());
    let id = HostId::new();
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));

    let (young, soon_old) = (stop(5), stop(29));
    for it in [stop(7_200), stop(31), halt(31), young.clone(), soon_old.clone(), settles.clone()] {
        up.send((None, it)).unwrap();
    }
    for it in [&young, &soon_old, &settles] {
        assert_eq!(host.hear().await, *it, "those that are too old do not go out");
    }
    drop(host);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    let mut host = Host::accept(&mut door, id).await;
    for it in [&young, &settles] {
        assert_eq!(host.hear().await, *it, "nor does one that became too old while there was no line");
    }
}

/// "Start now" and "Go on at" were pressed as the line broke. Hours later an agent began that nobody waited for any more.
#[tokio::test]
async fn what_begins_something_and_was_pressed_long_ago_goes_nowhere() {
    let ago = |secs: u64| {
        let (now, nanos) = ActId::new().0.get_timestamp().unwrap().to_unix();
        ActId(uuid::Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, now - secs, nanos)))
    };
    let (thing, new, job) = (ThingId::new(), ThingId::new(), nova_model::JobId(uuid::Uuid::from_u128(7)));
    let pick = nova_model::Pick { agent: "claude".into(), model: None, effort: None };
    let starts = [
        Act::StartNow { thing, at: None },
        Act::StartNow { thing, at: Some(nova_model::StartAt { new, on: HostId::new() }) },
        Act::GoOn { thing, new, on: Some(HostId::new()) },
        Act::Job { thing, job, on: true, since: None },
        Act::Switch { thing, pick },
    ];
    let says = |secs, act: &Act| Up::Do(Do { id: ago(secs), act: act.clone() });
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect_to(local, "test", Default::default());
    let id = HostId::new();
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    for act in &starts {
        up.send((None, says(7_200, act))).unwrap();
        let young = says(5, act);
        up.send((None, young.clone())).unwrap();
        assert_eq!(host.hear().await, young, "the one that is too old does not go out");
    }
}

/// Sending an act with the same ActId twice keeps it only once in the client's replay queue.
#[tokio::test]
async fn an_act_with_the_same_id_is_kept_once_across_reconnects() {
    let (_folder, local) = folder();
    let mut door = local.listen().unwrap();
    let (up, mut down) = connect(local, "test");
    let id = HostId::new();
    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));

    let act_id = ActId::new();
    let act = Up::Do(Do { id: act_id, act: Act::Rights(Rights::Reads) });
    up.send(act.clone()).unwrap();
    assert_eq!(host.hear().await, act);
    up.send(act.clone()).unwrap();
    assert_eq!(host.hear().await, act);

    drop(host);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));

    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    let sentinel = Up::Get { id: 9, get: Get::Agents };
    up.send(sentinel.clone()).unwrap();
    assert_eq!(host.hear().await, act);
    assert_eq!(host.hear().await, sentinel, "duplicate ActId must be kept and replayed only once");

    // One Down::Done clears the act completely so a second reconnect replays nothing.
    let host = host.say(Down::Done { id: act_id, outcome: Outcome::Ok });
    assert_eq!(down.recv().await, Some(Down::Done { id: act_id, outcome: Outcome::Ok }));
    drop(host);
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));

    let mut host = Host::accept(&mut door, id).await;
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
    assert_eq!(host.hear().await, sentinel);
}
