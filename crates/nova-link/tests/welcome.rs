//! A long trip can finish after the ordinary ten-second wait for the host's first words.
use nova_link::{Later, Out, Road, Stream, connect, open};
use nova_model::{Down, Host, HostId, PROTOCOL, StartId, ThingId, Up};
use std::{io, time::Duration};
use tokio::{io::duplex, time::sleep};

struct Slow;
impl Road for Slow {
    fn welcome_in(&self) -> Duration {
        Duration::from_secs(20)
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async move {
            let (server, client) = duplex(2048);
            tokio::spawn(async move {
                let (mut ear, line, send) = open(Box::new(server));
                let send = tokio::spawn(send);
                assert!(matches!(ear.next::<Up>().await, Ok(Up::Hello { .. })));
                sleep(Duration::from_secs(12)).await;
                let host = Host {
                    id: HostId::new(),
                    name: "far".into(),
                    system: "test".into(),
                    laptop: false,
                    made: None,
                    version: "0".into(),
                };
                let down = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
                line.send(Out::words(&down).expect("reply"));
                let _ = ear.next::<Up>().await;
                send.abort();
            });
            Ok(Box::new(client) as Box<dyn Stream>)
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_reply_can_arrive_on_the_original_road() {
    let dir = tempfile::tempdir().expect("own folder");
    let local = nova_link::Local::of(dir.path()).expect("local");
    assert_eq!(local.welcome_in(), Duration::from_secs(10));
    let (_up, mut down) = connect(Slow, "test");
    assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
}
