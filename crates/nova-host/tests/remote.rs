//! A checked connection from another computer reaches the same engine as the local window.
#![allow(clippy::unwrap_used)]

use nova_host::{Limits, Options, Pretend, Within};
use nova_link::{Door, Later, Local, Road, Stream};
use nova_model::{Down, MakeRoom, PROTOCOL, Stays, Up};
use std::{io, sync::Arc, time::Duration};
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
    let options = Options {
        folder: folder.into(),
        name: "test".into(),
        agents: vec![],
        limits: Limits::default(),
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
