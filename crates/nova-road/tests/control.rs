//! A window has only its data folder. Both devices live in their engines.
#![allow(clippy::unwrap_used)]
#[path = "support/scan.rs"]
mod scan;
mod support;

use iroh::{Endpoint, EndpointAddr, RelayMode, address_lookup::memory::MemoryLookup, endpoint::presets};
use nova_host::{Limits, Options, Pretend, Within};
use nova_link::{Local, Road as _};
use nova_model::{Down, PROTOCOL, Up};
use nova_road::{Control, Device, Identity};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    time::{sleep, timeout},
};

/// Only so that nothing hangs for ever. On a busy computer a pairing alone can take seconds.
const HANGS: Duration = Duration::from_secs(20);

async fn device(book: &MemoryLookup) -> Device {
    let identity = Identity::open(support::Memory::new()).unwrap();
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let result = identity.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(result.id()).with_ip_addr(result.sockets()[0]));
    result
}

async fn start(path: &Path, device: &Device) -> (Control, Within) {
    let options = Options {
        folder: path.into(),
        name: "shared".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: path.join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let control = Control::of(path).unwrap();
    let host = Within::new(options, Some(device.managed(path)));
    timeout(HANGS, async {
        while control.devices().await.is_err() {
            assert!(!host.is_finished());
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("control listener");
    (control, host)
}

async fn hello(road: impl nova_link::Road) -> nova_model::HostId {
    let stream = road.dial().await.unwrap();
    let (mut ear, line, send) = nova_link::open(stream);
    line.send(nova_link::Out::words(&Up::Hello { protocol: PROTOCOL, window: "walk".into() }).unwrap());
    let task = tokio::spawn(send);
    let greeting = timeout(HANGS, ear.next::<Down>()).await.unwrap().unwrap();
    task.abort();
    let Down::Welcome { host, .. } = greeting else { panic!("no welcome") };
    host.id
}

#[tokio::test]
async fn the_picture_opens_the_phone_page_with_the_link_alone() {
    let dir = tempfile::tempdir().unwrap();
    let device = device(&MemoryLookup::new()).await;
    let (host, run) = start(dir.path(), &device).await;
    let offer = host.invite().await.unwrap();
    for base in ["https://example.test/phone/", "http://127.0.0.1:8117/site/", "http://localhost:8117/index.html"] {
        let picture = offer.squares(base).expect("a picture for the phone");
        let n = picture.len();
        assert!(n >= 29 && picture.iter().all(|row| row.len() == n));
        for (y, row) in picture.iter().enumerate() {
            for (x, &dark) in row.iter().enumerate() {
                if x < 4 || y < 4 || x >= n - 4 || y >= n - 4 {
                    assert!(!dark);
                }
            }
        }
        let scanned = scan::read(&picture).expect("one readable picture");
        let tail = offer.link().strip_prefix("nova://join/").unwrap();
        assert!(scanned == format!("{base}{tail}"), "only the link may be in the picture");
        assert!(scan::read(&vec![vec![false; n]; n]).is_none());
    }
    for bad in [
        "",
        "http://example.test/",
        "http://localhost.test/",
        "file:///index.html",
        "https://site.test/?old",
        "https://site.test/#old",
        "https://site.test@elsewhere.test/",
    ] {
        assert!(offer.squares(bad).is_err());
    }
    assert!(offer.squares(&format!("https://example.test/{}", "a".repeat(4096))).is_err());
    host.cancel().await.unwrap();
    drop(run);
    device.close().await;
}

#[tokio::test]
async fn two_engines_pair_their_windows_and_only_the_host_can_undo_the_grant() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    assert!(window.devices().await.unwrap().is_empty());
    assert!(window.road(left.id()).dial().await.is_err());
    let old = host.invite().await.unwrap();
    host.cancel().await.unwrap();
    assert!(window.pair(old.link(), old.digits()).await.is_err());
    let fresh = host.invite().await.unwrap();
    let id = window.pair(fresh.link(), fresh.digits()).await.unwrap();
    assert!(id == left.id());
    assert!(host.devices().await.unwrap().iter().any(|p| p.id == right.id() && p.incoming && !p.outgoing));
    assert!(window.devices().await.unwrap().iter().any(|p| p.id == left.id() && p.outgoing && !p.incoming));
    assert!(host.road(right.id()).dial().await.is_err());
    let original = hello(Local::of(a.path()).unwrap()).await;
    let other = hello(Local::of(b.path()).unwrap()).await;
    assert!(original != other);
    assert!(hello(window.road(id)).await == original);
    let reopened = Control::of(b.path()).unwrap();
    assert!(hello(reopened.road(id)).await == original);
    let (_up, mut news) = nova_link::connect(reopened.road(id), "walk");
    assert!(matches!(timeout(Duration::from_secs(2), news.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    host.remove(right.id()).await.unwrap();
    assert!(matches!(timeout(Duration::from_secs(2), news.recv()).await.unwrap(), Some(Down::Bye { .. })));
    assert!(host.devices().await.unwrap().is_empty());
    assert!(hello(Local::of(a.path()).unwrap()).await == original);
    window.remove(id).await.unwrap();
    assert!(reopened.road(id).dial().await.is_err());
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

#[tokio::test]
async fn the_window_distinguishes_a_refused_connection_from_no_answer() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let offer = host.invite().await.unwrap();
    let id = window.pair(offer.link(), offer.digits()).await.unwrap();
    let (_up, mut news) = nova_link::connect(window.road(id), "window");
    assert!(matches!(timeout(Duration::from_secs(2), news.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    host.remove(right.id()).await.unwrap();
    let refused = Down::Bye { words: "The other computer refused the connection. Ask for a new code.".into() };
    timeout(Duration::from_secs(2), async {
        while let Some(message) = news.recv().await {
            if message != (Down::Bye { words: nova_link::AWAY.into() }) {
                assert_eq!(message, refused);
                return;
            }
        }
        panic!("the window never heard the refusal")
    })
    .await
    .expect("removing the window left it asleep");
    let (_again, mut next) = nova_link::connect(window.road(id), "reopened");
    assert_eq!(timeout(Duration::from_secs(2), next.recv()).await.unwrap(), Some(refused.clone()));
    // It has heard that it was taken away, and keeps no way back.
    timeout(Duration::from_secs(2), async {
        while !window.devices().await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("it still has the other computer");
    assert_eq!(right.road(id).err().unwrap().kind(), std::io::ErrorKind::PermissionDenied);
    let (_later, mut later) = nova_link::connect(window.road(id), "later");
    assert_eq!(timeout(Duration::from_secs(2), later.recv()).await.unwrap(), Some(refused));
    let absent = tempfile::tempdir().unwrap();
    let (_up, mut none) = nova_link::connect(Control::of(absent.path()).unwrap().road(id), "absent");
    // Without an engine here nobody can know that the other computer is away, so nobody says it. That this engine is gone the
    // window says by itself.
    assert!(timeout(Duration::from_secs(2), none.recv()).await.is_err());
    let again = host.invite().await.unwrap();
    assert_eq!(window.pair(again.link(), again.digits()).await.unwrap(), id);
    assert!(matches!(timeout(HANGS, news.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

/// Comes to the door at which the windows of this computer ask for others, and leaves at once.
fn visits(folder: &Path) {
    #[cfg(unix)]
    drop(std::os::unix::net::UnixStream::connect(folder.join("road/host.sock")));
    #[cfg(windows)]
    {
        let id: uuid::Uuid = std::fs::read_to_string(folder.join("road/host.door")).unwrap().parse().unwrap();
        // It is busy while the one before is being let in.
        drop(std::fs::File::open(format!(r"\\.\pipe\nova-{}", id.simple())));
    }
}

/// All lines from here to other computers stand in the same program as that door. One window that closed while it came in
/// ended the door, and with it every line and each later try, until Nova was started anew.
#[tokio::test]
async fn who_leaves_at_the_door_cuts_no_line_to_another_computer() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let offer = host.invite().await.unwrap();
    let id = window.pair(offer.link(), offer.digits()).await.unwrap();
    let (up, mut news) = nova_link::connect(window.road(id), "stands");
    assert!(matches!(timeout(HANGS, news.recv()).await.unwrap(), Some(Down::Welcome { .. })));
    // Each leaves before the engine, which shares this thread, comes to the door. A Mac refuses who comes while 128 stand there.
    for _ in 0..20 {
        visits(b.path());
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    timeout(HANGS, window.devices()).await.unwrap().expect("the door is open for the next");
    up.send(Up::Watch { since: None }).unwrap();
    timeout(HANGS, async {
        loop {
            match news.recv().await.expect("its line") {
                Down::Rows { .. } => return,
                Down::Bye { words } => panic!("its line was cut: {words}"),
                Down::Welcome { .. } => panic!("its line was cut, and it came again"),
                _ => {}
            }
        }
    })
    .await
    .expect("the other computer answers on the line that stood there");
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

/// The other computer takes this one away while a window opens, and the engine here hears of it before that line is answered.
#[tokio::test]
async fn a_line_that_is_cut_because_this_computer_was_taken_away_says_why() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let offer = host.invite().await.unwrap();
    let id = window.pair(offer.link(), offer.digits()).await.unwrap();
    // It is open and has said nothing yet.
    let (mut ear, _line, _send) = nova_link::open(window.road(id).dial().await.unwrap());
    right.remove(id).await.unwrap();
    let heard = timeout(HANGS, ear.next::<Down>()).await.unwrap().unwrap();
    assert_eq!(heard, Down::Bye { words: "The other computer refused the connection. Ask for a new code.".into() });
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

/// The other computer cuts the line at once, and only then says over another one why.
#[tokio::test]
async fn a_line_that_the_other_computer_cuts_before_its_first_word_says_why() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let offer = host.invite().await.unwrap();
    let id = window.pair(offer.link(), offer.digits()).await.unwrap();
    let (mut ear, _line, _send) = nova_link::open(window.road(id).dial().await.unwrap());
    host.remove(right.id()).await.unwrap();
    let heard = timeout(HANGS, ear.next::<Down>()).await.unwrap().unwrap();
    assert_eq!(heard, Down::Bye { words: "The other computer refused the connection. Ask for a new code.".into() });
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

#[tokio::test]
async fn only_the_local_listener_understands_requests_for_an_invitation() {
    let dir = tempfile::tempdir().unwrap();
    let who = device(&MemoryLookup::new()).await;
    let (control, host) = start(dir.path(), &who).await;
    let mut broken = Local::of(&dir.path().join("road")).unwrap().dial().await.unwrap();
    broken.write_u16(u16::MAX).await.unwrap();
    use tokio::io::AsyncReadExt;
    assert!(timeout(Duration::from_secs(2), broken.read_u8()).await.unwrap().is_err());
    assert!(control.devices().await.unwrap().is_empty());
    assert!(control.invite().await.is_ok());
    drop(host);
    who.close().await;
}

#[tokio::test]
async fn the_same_wait_for_a_long_reply_through_a_local_pipe_or_directly() {
    let dir = tempfile::tempdir().unwrap();
    let book = MemoryLookup::new();
    let host = device(&book).await;
    let client = device(&book).await;
    let _door = host.door();
    let invitation = host.invite().await.unwrap();
    let first = client.pair(invitation.link(), invitation.digits()).await.unwrap();
    let again = client.road(host.id()).unwrap();
    let via = Control::of(dir.path()).unwrap().road(host.id());
    assert_eq!(first.welcome_in(), Duration::from_secs(30));
    assert_eq!(again.welcome_in(), first.welcome_in());
    assert_eq!(via.welcome_in(), first.welcome_in());
    tokio::join!(client.close(), host.close());
}

/// As while a key store waits for a password in a window of the system that nobody sees.
#[tokio::test(start_paused = true)]
async fn an_engine_that_never_answers_is_not_waited_for_for_ever() {
    use nova_link::Door as _;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("road")).unwrap();
    let mut door = Local::of(&dir.path().join("road")).unwrap().listen().unwrap();
    let silent = tokio::spawn(async move {
        let mut held = vec![];
        while let Ok(stream) = door.next().await {
            held.push(stream);
        }
    });
    let control = Control::of(dir.path()).unwrap();
    for _ in 0..2 {
        let why = timeout(Duration::from_secs(600), control.invite()).await.expect("an end").err().expect("no digits");
        assert_eq!(why.kind(), std::io::ErrorKind::TimedOut);
        assert!(why.to_string().contains("try again"), "{why}");
    }
    silent.abort();
}

#[tokio::test]
async fn only_the_issuing_engine_names_the_shared_thread_and_can_remove_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let book = MemoryLookup::new();
    let a = device(&book).await;
    let b = device(&book).await;
    let (owner, host) = start(dir.path(), &a).await;
    let (guest, client) = start(other.path(), &b).await;
    let thread = nova_model::ThingId::new();
    let invite = owner.invite_thread(thread).await.unwrap();
    assert!(guest.pair(invite.link(), invite.digits()).await.unwrap() == a.id());
    assert!(owner.guests().await.unwrap() == [(b.id(), thread)]);
    assert!(guest.guests().await.unwrap().is_empty());
    guest.remove(a.id()).await.unwrap();
    assert!(owner.guests().await.unwrap() == [(b.id(), thread)]);
    owner.remove(b.id()).await.unwrap();
    assert!(owner.guests().await.unwrap().is_empty());
    assert!(owner.devices().await.unwrap().is_empty());
    drop(host);
    drop(client);
    tokio::join!(a.close(), b.close());
}

async fn admission(thread: Option<nova_model::ThingId>) {
    let dir = tempfile::tempdir().unwrap();
    let book = MemoryLookup::new();
    let host = device(&book).await;
    let window = device(&book).await;
    let mut door = host.managed(dir.path());
    let offer = match thread {
        Some(thing) => host.invite_thread(thing).await.unwrap(),
        None => host.invite().await.unwrap(),
    };
    let (paired, admitted) =
        timeout(HANGS, async { tokio::join!(window.pair(offer.link(), offer.digits()), door.admit()) })
            .await
            .expect("the host heard the guest");
    let _road = paired.unwrap();
    let access = admitted.unwrap();
    assert!(access.thread == thread && (access.active)());
    host.remove(window.id()).await.unwrap();
    assert!(!(access.active)(), "a buffered act still has permission");
    tokio::join!(host.close(), window.close());
}

#[tokio::test]
async fn the_grant_of_a_full_window_can_end_too() {
    admission(None).await;
}

#[tokio::test]
async fn the_grant_of_a_guest_names_the_thread_after_the_control_pipe() {
    admission(Some(nova_model::ThingId::new())).await;
}

#[tokio::test]
async fn the_engine_checks_the_grant_again_on_a_stream_that_is_still_readable() {
    use nova_link::{Accepted, Door, Later, Out, Stream};
    use nova_model::{Act, ActId, Do, MemoryId, Outcome};
    use std::{
        io,
        sync::atomic::{AtomicBool, Ordering},
    };
    struct Ready(Option<Accepted>);
    impl Door for Ready {
        fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(std::future::pending())
        }
        fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
            Box::pin(async { self.0.take().ok_or(io::ErrorKind::NotConnected.into()) })
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (near, far) = tokio::io::duplex(8192);
    let granted = Arc::new(AtomicBool::new(true));
    let live = granted.clone();
    let door = Ready(Some(Accepted {
        stream: Box::new(far),
        thread: None,
        who: None,
        active: Box::new(move || live.load(Ordering::Acquire)),
    }));
    let options = Options {
        folder: dir.path().into(),
        name: "test".into(),
        limits: Limits::default(),
        agents: vec![],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let host = Within::new(options, Some(Box::new(door)));
    let (mut ear, line, send) = nova_link::open(Box::new(near));
    let task = tokio::spawn(send);
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL, window: "guest".into() }).unwrap());
    assert!(matches!(timeout(Duration::from_secs(2), ear.next()).await.unwrap(), Ok(Down::Welcome { .. })));
    let write = || {
        line.send(
            Out::words(&Up::Do(Do {
                id: ActId::new(),
                act: Act::Remember { id: MemoryId::new(), text: "A short note.".into(), folder: None, at: None },
            }))
            .unwrap(),
        )
    };
    write();
    assert!(matches!(ear.next().await, Ok(Down::Done { outcome: Outcome::Ok, .. })));
    granted.store(false, Ordering::Release);
    write();
    assert!(timeout(HANGS, ear.next::<Down>()).await.unwrap().is_err());
    drop(host);
    task.abort();
}

/// What the engine asks its door to say how the way out stands.
async fn way(device: &Device, folder: &Path) -> Option<nova_link::Way> {
    nova_link::Door::outside(&*device.managed(folder)).expect("a way out").look().await.unwrap()
}

#[tokio::test]
async fn the_engine_knows_which_phone_is_here_and_who_may_come() {
    let (dir, aside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (host, phone) = tokio::join!(device(&book), device(&book));
    assert!(way(&host, aside.path()).await.is_none(), "nobody may come, so nothing is asked outside");
    let (control, engine) = start(dir.path(), &host).await;
    let (_up, mut news) = nova_link::connect(Local::of(dir.path()).unwrap(), "window");
    _up.send(Up::Watch { since: None }).unwrap();
    let offer = control.invite().await.unwrap();
    let road = phone.pair(offer.link(), offer.digits()).await.unwrap();
    let (_line, mut hears) = nova_link::connect(road, "iPhone");
    let first = timeout(Duration::from_secs(5), hears.recv()).await.unwrap();
    assert!(matches!(first, Some(Down::Welcome { .. })));
    let seen = timeout(Duration::from_secs(5), async {
        loop {
            if let Some(Down::Devices(all)) = news.recv().await
                && let [one] = &all[..]
            {
                return one.clone();
            }
        }
    })
    .await
    .expect("the window hears of the phone");
    assert!(seen.id == phone.id().to_string() && seen.name == "iPhone" && seen.here);
    let stands = way(&host, aside.path()).await.expect("somebody may come");
    assert!(stands.may == [phone.id().to_string()] && stands.relays == 0 && stands.open);
    control.remove(phone.id()).await.unwrap();
    assert!(way(&host, aside.path()).await.is_none());
    drop(engine);
    tokio::join!(host.close(), phone.close());
}

/// A device that goes over this relay, and what it hears when it asks the relay.
async fn through(url: &str) -> bool {
    let relays = RelayMode::Custom(url.parse::<iroh::RelayUrl>().unwrap().into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(support::Memory::new()).unwrap().bind(builder, relays).await.unwrap();
    let answers = device.relay_answers().await.unwrap();
    device.close().await;
    answers
}

#[tokio::test]
async fn a_relay_that_nobody_runs_does_not_answer_and_the_engine_hears_it_in_time() {
    let began = std::time::Instant::now();
    assert!(!through("http://127.0.0.1:1").await);
    assert!(began.elapsed() < Duration::from_secs(10), "the engine has given up before");
}

/// Nobody waits three minutes to hear that there is no internet: a window asks its engine while that still calls.
#[tokio::test]
async fn a_window_hears_from_its_engine_whether_there_is_any_internet() {
    use nova_link::Road;
    let by_itself = device(&MemoryLookup::new()).await;
    let relays = RelayMode::Custom("http://127.0.0.1:1".parse::<iroh::RelayUrl>().unwrap().into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let cut = Identity::open(support::Memory::new()).unwrap().bind(builder, relays).await.unwrap();
    for (device, is) in [(by_itself, true), (cut, false)] {
        let dir = tempfile::tempdir().unwrap();
        let (_control, _run) = start(dir.path(), &device).await;
        let (mut ear, line, send) = nova_link::open(nova_link::Local::of(dir.path()).unwrap().dial().await.unwrap());
        let task = tokio::spawn(send);
        line.send(nova_link::Out::words(&Up::Hello { protocol: PROTOCOL, window: "walk".into() }).unwrap());
        let began = std::time::Instant::now();
        line.send(nova_link::Out::words(&Up::Get { id: 7, get: nova_model::Get::Online }).unwrap());
        let online = loop {
            match timeout(HANGS, ear.next::<Down>()).await.unwrap().unwrap() {
                Down::Got { id: 7, got } => break got,
                _ => {}
            }
        };
        assert!(matches!(online, Ok(nova_model::Got::Online(it)) if it == is), "{online:?}");
        assert!(began.elapsed() < Duration::from_secs(9), "the window waits no longer");
        task.abort();
        device.close().await;
    }
}

#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_relay_that_runs_answers_and_not_after_it_ended() {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    assert!(through(&url).await);
    relay.shutdown().await.unwrap();
    assert!(!through(&url).await);
}

/// What cannot be right is said at once. No engine runs here, and nobody is called.
#[tokio::test]
async fn six_digits_are_looked_at_before_anybody_is_called() {
    let empty = tempfile::tempdir().unwrap();
    let control = Control::of(empty.path()).unwrap();
    let link = format!("nova://join/#{}.{}", iroh::SecretKey::generate().public(), "0".repeat(32));
    let why = async |link: &str, digits: &str| control.pair(link, digits).await.unwrap_err().kind();
    for digits in ["", "12345", "1234567", "12345a"] {
        assert_eq!(why(&link, digits).await, std::io::ErrorKind::PermissionDenied, "{digits:?}");
    }
    assert_eq!(why(&link[..link.len() - 1], "123456").await, std::io::ErrorKind::PermissionDenied);
    assert_ne!(
        why(&link, "123456").await,
        std::io::ErrorKind::PermissionDenied,
        "these are good, so the engine is asked"
    );
}

#[tokio::test]
async fn whoever_joins_hears_whether_it_was_the_digits_or_the_link() {
    use nova_road::Unpaired;
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let why = async |link: &str, digits: &str| {
        let error = window.pair(link, digits).await.unwrap_err();
        Unpaired::of(&error).unwrap_or_else(|| panic!("{error:?}"))
    };
    let offer = host.invite().await.unwrap();
    let mut wrong = offer.digits().to_owned().into_bytes();
    wrong[0] = b'0' + (wrong[0] - b'0' + 1) % 10;
    let wrong = String::from_utf8(wrong).unwrap();
    for _ in 0..3 {
        assert_eq!(why(offer.link(), &wrong).await, Unpaired::Digits);
    }
    assert_eq!(why(offer.link(), offer.digits()).await, Unpaired::Spent, "three wrong ones were enough");
    let offer = host.invite().await.unwrap();
    host.cancel().await.unwrap();
    assert_eq!(why(offer.link(), offer.digits()).await, Unpaired::Spent, "it was taken back");
    // What was wrong before is not said of the next one, and one that works is used up.
    let offer = host.invite().await.unwrap();
    assert_eq!(window.pair(offer.link(), offer.digits()).await.unwrap(), left.id());
    host.remove(right.id()).await.unwrap();
    assert_eq!(why(offer.link(), offer.digits()).await, Unpaired::Spent);
    // Whoever is a guest there gets no more with other digits. It answered, so nobody says that it does not.
    let one = host.invite_thread(nova_model::ThingId::new()).await.unwrap();
    window.pair(one.link(), one.digits()).await.unwrap();
    let all = host.invite().await.unwrap();
    let error = window.pair(all.link(), all.digits()).await.unwrap_err();
    assert_eq!((Unpaired::of(&error), &*error.to_string()), (None, "Couldn't connect these devices."));
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}

/// What the page shows in place of 110 letters. They lead to the link of today, and from there on all is as it was.
#[tokio::test]
async fn four_words_lead_to_the_open_link_and_to_nothing_else() {
    use nova_road::{Unpaired, Words};
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = MemoryLookup::new();
    let (left, right) = tokio::join!(device(&book), device(&book));
    let (left, right) = (left.in_book(&book), right.in_book(&book));
    let (host, run_a) = start(a.path(), &left).await;
    let (window, run_b) = start(b.path(), &right).await;
    let why = async |words: &str, digits: &str| {
        let error = window.pair(words, digits).await.unwrap_err();
        Unpaired::of(&error).unwrap_or_else(|| panic!("{error:?}"))
    };
    assert!(host.words().await.is_err(), "no code is open");
    let one = host.invite_thread(nova_model::ThingId::new()).await.unwrap();
    assert!(host.words().await.is_err(), "a guest gets none");
    drop(one);

    let offer = host.invite().await.unwrap();
    let shown = host.words().await.unwrap();
    assert!(Words::read(shown.text()).is_ok());
    let mut wrong = offer.digits().to_owned().into_bytes();
    wrong[0] = b'0' + (wrong[0] - b'0' + 1) % 10;
    assert_eq!(why(shown.text(), std::str::from_utf8(&wrong).unwrap()).await, Unpaired::Digits);
    let text = shown.text().to_uppercase().replace(' ', "-");
    assert_eq!(window.pair(&text, offer.digits()).await.unwrap(), left.id());
    // The code is used, so nobody is there any more.
    assert_eq!(why(shown.text(), offer.digits()).await, Unpaired::Words);

    // Taken back.
    host.remove(right.id()).await.unwrap();
    let offer = host.invite().await.unwrap();
    let shown = host.words().await.unwrap();
    host.cancel().await.unwrap();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(why(shown.text(), offer.digits()).await, Unpaired::Words);
    // The page with them is closed, and the link is still good.
    let offer = host.invite().await.unwrap();
    let shown = host.words().await.unwrap();
    let text = shown.text().to_owned();
    drop(shown);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(why(&text, offer.digits()).await, Unpaired::Words);
    assert_eq!(window.pair(offer.link(), offer.digits()).await.unwrap(), left.id());
    drop(run_a);
    drop(run_b);
    tokio::join!(left.close(), right.close());
}
