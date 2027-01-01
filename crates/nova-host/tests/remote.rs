//! A checked connection from another computer reaches the same engine as the local window.
#![allow(clippy::unwrap_used)]

use nova_host::{Limits, Options, Power, Pretend, Turn, Within};
use nova_link::{Accepted, Door, Later, Local, Outside, Road, Stream, Way};
use nova_model::{Down, MakeRoom, PROTOCOL, Stays, Up};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

struct Other(mpsc::Receiver<Box<dyn Stream>>);

impl Door for Other {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async { self.0.recv().await.ok_or(io::ErrorKind::NotConnected.into()) })
    }
}

async fn hello(stream: Box<dyn Stream>) -> Down {
    let (mut ear, line, send) = nova_link::open(stream);
    let up = Up::Hello { protocol: PROTOCOL, window: "test".into() };
    line.send(nova_link::Out::words(&up).unwrap());
    tokio::select! {
        _ = send => panic!("the line ended before the host answered"),
        down = ear.next() => down.unwrap(),
    }
}

#[tokio::test]
async fn both_doors_open_on_the_same_host() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let options = Options {
        folder: folder.path().into(),
        name: "test".into(),
        agents: vec![Arc::new(Pretend { log: folder.path().join("pretend.log") })],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let (put, take) = mpsc::channel(1);
    let (near, far) = tokio::io::duplex(4096);
    let _host = Within::new(options, Some(Box::new(Other(take))));
    put.send(Box::new(far) as Box<dyn Stream>).await.unwrap();
    let welcome = tokio::time::timeout(Duration::from_secs(3), hello(Box::new(near))).await.unwrap();
    assert!(matches!(welcome, Down::Welcome { protocol: PROTOCOL, .. }));
    assert_eq!(hello(local.dial().await.unwrap()).await, welcome);
}

fn start(folder: &std::path::Path, door: impl Door) -> Within {
    starts(folder, door, Limits::default())
}

fn starts(folder: &std::path::Path, door: impl Door, limits: Limits) -> Within {
    let options = Options {
        folder: folder.into(),
        name: "test".into(),
        agents: vec![],
        limits,
        tools: None,
        outside: vec![],
        keys: None,
    };
    Within::new(options, Some(Box::new(door)))
}

/// Whoever comes from far away can end no engine, whatever runs or does not.
#[tokio::test]
async fn only_a_window_of_this_computer_can_send_the_engine_away() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let (put, take) = mpsc::channel(1);
    let (near, far) = tokio::io::duplex(4096);
    let host = start(folder.path(), Other(take));
    put.send(Box::new(far) as Box<dyn Stream>).await.unwrap();
    let program = folder.path().join("other");
    std::fs::write(&program, "").unwrap();
    let ask = |stream: Box<dyn Stream>| async {
        let (mut ear, line, send) = nova_link::open(stream);
        line.send(
            nova_link::Out::words(&MakeRoom {
                program: program.display().to_string(),
                now: true,
                idle: false,
                stops: false,
            })
            .unwrap(),
        );
        tokio::select! {
            _ = send => None,
            answer = ear.next::<Stays>() => answer.ok(),
        }
    };
    assert_eq!(ask(Box::new(near)).await, None);
    assert!(matches!(hello(local.dial().await.unwrap()).await, Down::Welcome { .. }));
    assert_eq!(ask(local.dial().await.unwrap()).await, Some(Stays::Leaves));
    assert_eq!(host.over().await, Some(Ok(())));
}

struct Ended(mpsc::UnboundedSender<()>);

impl Door for Ended {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            self.0.send(()).unwrap();
            Err(io::ErrorKind::NotConnected.into())
        })
    }
}

#[tokio::test]
async fn an_ended_door_is_put_away_and_the_local_window_still_gets_in() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let (calls, mut heard) = mpsc::unbounded_channel();
    let _host = start(folder.path(), Ended(calls));
    tokio::time::timeout(Duration::from_secs(3), async {
        assert_eq!(heard.recv().await, Some(()));
        assert_eq!(heard.recv().await, None);
        assert!(matches!(hello(local.dial().await.unwrap()).await, Down::Welcome { .. }));
    })
    .await
    .unwrap();
}

type Pending = (oneshot::Sender<()>, oneshot::Receiver<Box<dyn Stream>>);
struct HalfOpen(Option<Pending>);

impl Door for HalfOpen {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let Some((began, finish)) = self.0.take() else { return std::future::pending().await };
            began.send(()).unwrap();
            finish.await.map_err(|_| io::ErrorKind::NotConnected.into())
        })
    }
}

#[tokio::test]
async fn accepting_a_local_window_does_not_cancel_a_half_open_door() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let (began, waiting) = oneshot::channel();
    let (give, take) = oneshot::channel();
    let _host = start(folder.path(), HalfOpen(Some((began, take))));
    tokio::time::timeout(Duration::from_secs(3), async {
        waiting.await.unwrap();
        let here = hello(local.dial().await.unwrap()).await;
        let (near, far) = tokio::io::duplex(4096);
        assert!(give.send(Box::new(far)).is_ok());
        assert_eq!(hello(Box::new(near)).await, here);
    })
    .await
    .unwrap();
}

/// What the system says of this computer, and what the others then hear of it.
#[derive(Default)]
struct Others(Mutex<Vec<&'static str>>);

impl Outside for Others {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }

    fn leaves(&self) {
        self.0.lock().unwrap().push("goodbye");
    }

    fn back(&self) -> Later<'_, ()> {
        Box::pin(async { self.0.lock().unwrap().push("back") })
    }
}

struct Knows(Arc<Others>);

impl Door for Knows {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(std::future::pending())
    }

    fn outside(&self) -> Option<Arc<dyn Outside>> {
        Some(self.0.clone())
    }
}

type Hears = Box<dyn Fn(Turn) + Send + Sync>;
static HEARS: Mutex<Option<Hears>> = Mutex::new(None);

struct Lid;

impl Power for Lid {
    fn on(&self) -> bool {
        false
    }

    fn hold(&self) -> Box<dyn Send> {
        Box::new(())
    }

    fn turns(&self, hears: Hears) {
        *HEARS.lock().unwrap() = Some(hears);
    }
}

async fn said(others: &Others, all: &[&str]) {
    let waits = async {
        while *others.0.lock().unwrap() != all {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let came = tokio::time::timeout(Duration::from_secs(5), waits).await;
    assert!(came.is_ok(), "{:?} and not {all:?}", others.0.lock().unwrap());
}

/// The other computers hear of sleep before the net goes, and of waking. One that is stopped says goodbye, and one that only
/// makes room for the next version is back in a moment, so nobody hears that it is away.
#[tokio::test]
async fn the_other_computers_hear_when_this_one_goes_and_when_it_is_back() {
    for stops in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let others = Arc::new(Others::default());
        let limits = Limits { awake: Some(&Lid), ..Limits::default() };
        let host = starts(folder.path(), Knows(others.clone()), limits);
        let local = Local::of(folder.path()).unwrap();
        let begins = async {
            loop {
                match local.dial().await {
                    Ok(it) => return it,
                    Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        };
        let it = tokio::time::timeout(Duration::from_secs(10), begins).await.unwrap();
        assert!(matches!(hello(it).await, Down::Welcome { .. }));
        let turn = |turn| HEARS.lock().unwrap().as_ref().expect("the engine listens")(turn);
        turn(Turn::Goes);
        // Whoever goes does not wait: it is said when this returns.
        assert_eq!(*others.0.lock().unwrap(), ["goodbye"]);
        turn(Turn::Back);
        said(&others, &["goodbye", "back"]).await;

        let program = folder.path().join("other");
        std::fs::write(&program, "").unwrap();
        let (mut ear, line, send) = nova_link::open(local.dial().await.unwrap());
        let ask = MakeRoom { program: program.display().to_string(), now: true, idle: false, stops };
        line.send(nova_link::Out::words(&ask).unwrap());
        let answer = tokio::select! {
            _ = send => None,
            answer = ear.next::<Stays>() => answer.ok(),
        };
        assert_eq!(answer, Some(Stays::Leaves));
        assert_eq!(host.over().await, Some(Ok(())));
        let all: &[&str] = if stops { &["goodbye", "back", "goodbye"] } else { &["goodbye", "back"] };
        said(&others, all).await;
    }
}

/// One stream of another computer of the same person.
struct Device(mpsc::Receiver<Box<dyn Stream>>);

impl Door for Device {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async { self.0.recv().await.ok_or(io::ErrorKind::NotConnected.into()) })
    }

    fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
        Box::pin(async {
            let stream = self.next().await?;
            Ok(Accepted { stream, thread: None, who: Some("the other one".into()), active: Box::new(|| true) })
        })
    }
}

/// The next version is there in a moment, so for a window on another computer it is a line that broke, and nobody calls this
/// computer away. The windows here say why they wait. One that is stopped tells both.
#[tokio::test]
async fn an_update_is_no_goodbye_to_a_window_on_another_computer() {
    for stops in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let local = Local::of(folder.path()).unwrap();
        let (put, take) = mpsc::channel(1);
        let (near, far) = tokio::io::duplex(4096);
        let host = start(folder.path(), Device(take));
        put.send(Box::new(far) as Box<dyn Stream>).await.unwrap();
        let begins = async {
            loop {
                match local.dial().await {
                    Ok(it) => return it,
                    Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        };
        let here = tokio::time::timeout(Duration::from_secs(10), begins).await.unwrap();
        // What each of them hears after its greeting, until its line ends.
        let hears = |stream: Box<dyn Stream>| {
            let (mut ear, line, send) = nova_link::open(stream);
            line.send(nova_link::Out::words(&Up::Hello { protocol: PROTOCOL, window: "test".into() }).unwrap());
            tokio::spawn(send);
            async move {
                assert!(matches!(ear.next().await, Ok(Down::Welcome { .. })));
                let bye = async move {
                    let _line = line;
                    while let Ok(down) = ear.next::<Down>().await {
                        if let Down::Bye { words } = down {
                            return Some(words);
                        }
                    }
                    None
                };
                tokio::spawn(bye)
            }
        };
        let (here, there) = tokio::join!(hears(here), hears(Box::new(near)));
        let program = folder.path().join("other");
        std::fs::write(&program, "").unwrap();
        let (mut ear, line, send) = nova_link::open(local.dial().await.unwrap());
        let ask = MakeRoom { program: program.display().to_string(), now: true, idle: false, stops };
        line.send(nova_link::Out::words(&ask).unwrap());
        let answer = tokio::select! {
            _ = send => None,
            answer = ear.next::<Stays>() => answer.ok(),
        };
        assert_eq!(answer, Some(Stays::Leaves));
        assert_eq!(host.over().await, Some(Ok(())));
        let ends = Duration::from_secs(10);
        let here = tokio::time::timeout(ends, here).await.unwrap().unwrap();
        let there = tokio::time::timeout(ends, there).await.unwrap().unwrap();
        assert!(here.is_some(), "the window here says why it waits");
        assert_eq!(there.is_some(), stops, "{there:?}");
    }
}
