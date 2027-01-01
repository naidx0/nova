//! A room may still receive queued words after silence. A computer can also answer and say no.
use nova_link::{AWAY, Door, Local, Out, connect, open};
use nova_model::{Down, Up};
use std::time::Duration;
use tokio::time::timeout;

#[tokio::test(start_paused = true)]
async fn a_full_window_still_gets_the_reason_when_its_own_write_breaks() {
    use nova_link::{Later, Road, Stream};
    use nova_model::{Host, HostId, PROTOCOL, StartId, ThingId};
    use std::{io, sync::Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

    struct Once(Mutex<Option<DuplexStream>>);
    impl Road for Once {
        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                let stream = self.0.lock().expect("lock").take().ok_or(io::ErrorKind::NotConnected)?;
                Ok(Box::new(stream) as Box<dyn Stream>)
            })
        }
    }
    async fn say(pipe: &mut DuplexStream, down: &Down) {
        let words = serde_json::to_vec(down).expect("message");
        pipe.write_u32_le(words.len() as u32).await.expect("size");
        pipe.write_all(&words).await.expect("message");
    }
    let (mut pipe, stream) = duplex(256);
    let (up, mut down) = connect(Once(Mutex::new(Some(stream))), "full");
    let n = pipe.read_u32_le().await.expect("hello");
    let mut bytes = vec![0; n as usize];
    pipe.read_exact(&mut bytes).await.expect("hello");
    let host = Host {
        id: HostId::new(),
        name: "far".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "0".into(),
    };
    let welcome = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
    say(&mut pipe, &welcome).await;
    let filled = down.max_capacity();
    for _ in 1..filled {
        say(&mut pipe, &Down::Devices(vec![])).await;
    }
    up.send(Up::Pages(vec![ThingId::new(); 100])).expect("the window speaks");
    assert!(pipe.read_u32_le().await.expect("a pending write") > 256);
    let bye = Down::Bye { words: "This visit has ended.".into() };
    say(&mut pipe, &bye).await;
    // All runnable tasks must yield before the paused clock advances.
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(down.capacity(), 0);
    drop(pipe);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(down.recv().await, Some(welcome));
    for _ in 1..filled {
        assert_eq!(down.recv().await, Some(Down::Devices(vec![])));
    }
    assert_eq!(timeout(Duration::from_secs(1), down.recv()).await.expect("missing Bye"), Some(bye));
}

#[tokio::test]
async fn a_cut_and_an_explicit_refusal_reach_the_window_separately() {
    let folder = tempfile::tempdir().expect("test folder");
    let local = Local::of(folder.path()).expect("address");
    let (_up, mut down) = connect(local.clone(), "tab");
    timeout(Duration::from_secs(4), async {
        assert_eq!(down.recv().await, Some(Down::Bye { words: AWAY.into() }));
        let mut host = local.listen().expect("door");
        let (mut ear, line, send) = open(host.next().await.expect("reconnect"));
        let task = tokio::spawn(send);
        assert!(matches!(ear.next::<Up>().await, Ok(Up::Hello { .. })));
        let refused = Down::Bye { words: "This visit has ended.".into() };
        line.send(Out::words(&refused).expect("refusal"));
        assert_eq!(down.recv().await, Some(refused));
        task.abort();
    })
    .await
    .expect("both reports");
}

#[tokio::test(start_paused = true)]
async fn returning_to_the_window_interrupts_backoff_and_a_stalled_dial() {
    use nova_link::{Later, Road, Stream};
    use std::{io, sync::Arc};
    use tokio::sync::{Notify, mpsc};

    struct Away(mpsc::UnboundedSender<()>, std::sync::atomic::AtomicBool);
    impl Road for Away {
        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                self.0.send(()).expect("attempt");
                if self.1.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    return Err(io::ErrorKind::NotConnected.into());
                }
                std::future::pending().await
            })
        }
    }
    let (tx, mut attempts) = mpsc::unbounded_channel();
    let wake = Arc::new(Notify::new());
    let (_up, mut down) = nova_link::connect_waking(Away(tx, true.into()), "window", wake.clone());
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    assert_eq!(attempts.try_recv(), Ok(()));
    for _ in 0..2 {
        tokio::task::yield_now().await;
        assert!(attempts.is_empty());
        wake.notify_waiters();
        tokio::task::yield_now().await;
        assert_eq!(attempts.try_recv(), Ok(()));
    }
}

/// A window whose host answers each dial with the next pipe, and nobody when there is none.
mod breaks {
    use super::*;
    use nova_link::{Later, Road, Stream, connect_waking};
    use nova_model::{Host, HostId, PROTOCOL, StartId, ThingId};
    use std::{io, sync::Arc};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex},
        sync::{Mutex, Notify, mpsc},
        time::{Instant, sleep},
    };

    const PATIENCE: Duration = Duration::from_secs(2);

    struct Pipes(Mutex<mpsc::UnboundedReceiver<DuplexStream>>, mpsc::UnboundedSender<()>);
    impl Road for Pipes {
        fn patience(&self) -> Duration {
            PATIENCE
        }

        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                let _ = self.1.send(());
                let stream = self.0.lock().await.recv().await.ok_or(io::ErrorKind::NotConnected)?;
                Ok(Box::new(stream) as Box<dyn Stream>)
            })
        }
    }

    struct Far {
        pipes: mpsc::UnboundedSender<DuplexStream>,
        dials: mpsc::UnboundedReceiver<()>,
        down: mpsc::Receiver<Down>,
        wake: Arc<Notify>,
        _up: mpsc::UnboundedSender<Up>,
    }

    impl Far {
        fn new() -> Self {
            let ((pipes, rx), (tx, dials), wake) =
                (mpsc::unbounded_channel(), mpsc::unbounded_channel(), Arc::default());
            let (_up, down) = connect_waking(Pipes(Mutex::new(rx), tx), "window", Arc::clone(&wake));
            Self { pipes, dials, down, wake, _up }
        }

        async fn welcomes(&self) -> DuplexStream {
            let (mut pipe, stream) = duplex(4096);
            self.pipes.send(stream).expect("the window dials");
            let n = pipe.read_u32_le().await.expect("hello");
            pipe.read_exact(&mut vec![0; n as usize]).await.expect("hello");
            let host = Host {
                id: HostId::new(),
                name: "far".into(),
                system: "test".into(),
                laptop: false,
                made: None,
                version: "0".into(),
            };
            let words = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
            let words = serde_json::to_vec(&words).expect("message");
            pipe.write_u32_le(words.len() as u32).await.expect("size");
            pipe.write_all(&words).await.expect("message");
            pipe
        }
    }

    fn away(down: Option<Down>) -> bool {
        down == Some(Down::Bye { words: AWAY.into() })
    }

    #[tokio::test(start_paused = true)]
    async fn a_break_shorter_than_the_patience_is_never_called_away() {
        let mut far = Far::new();
        let pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })));
        drop(pipe);
        sleep(PATIENCE - Duration::from_millis(100)).await;
        assert!(far.down.is_empty(), "nothing is said while it may be back at once");
        let _pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })), "it came back before anybody was told");
        sleep(2 * PATIENCE).await;
        assert!(far.down.is_empty());
    }

    /// A piece of a row that is not here, or of another state of it: the window sees no row, and the line begins again.
    #[tokio::test(start_paused = true)]
    async fn a_piece_that_does_not_fit_is_no_row_for_a_moment_either() {
        let mut far = Far::new();
        far._up.send(Up::Watch { since: None }).expect("the window asks");
        let mut pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })));
        let kind = nova_model::Kind::Thread { pick: None };
        let mut thing = nova_model::Thing::new(ThingId::new(), nova_model::WorkspaceId::new(), kind, "One".into(), 1);
        thing.rev = 4;
        let mut told = nova_link::Told::default();
        let mut next = |line: &str, rev| {
            (thing.line, thing.rev) = (line.into(), rev);
            let rows = vec![nova_model::Row::Thing(thing.clone())];
            told.tell(&Down::Rows { rev, rows, anew: false }).expect("rows").expect("words")
        };
        // The second of three never arrives.
        let (first, _lost, third) = (next("Reads", 4), next("Runs", 5), next("Writes", 6));
        for out in [first, third] {
            let (near, other) = duplex(1 << 16);
            let (mut ear, _line, _send) = open(Box::new(near));
            let (_ear, line, send) = open(Box::new(other));
            line.send(out);
            let send = tokio::spawn(send);
            let words = ear.frame().await.expect("frame");
            send.abort();
            pipe.write_u32_le(words.len() as u32).await.expect("size");
            pipe.write_all(&words).await.expect("message");
        }
        let line = |down: Option<Down>| match down {
            Some(Down::Rows { rows, .. }) => match &rows[..] {
                [nova_model::Row::Thing(it)] => it.line.clone(),
                other => format!("{other:?}"),
            },
            other => format!("{other:?}"),
        };
        assert_eq!(line(far.down.recv().await), "Reads");
        while far.dials.try_recv().is_ok() {}
        timeout(Duration::from_secs(5), far.dials.recv()).await.expect("the line begins again");
        let _pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })), "and nothing was shown in between");
    }

    #[tokio::test(start_paused = true)]
    async fn who_stays_away_is_called_away_once_when_the_patience_ends() {
        let mut far = Far::new();
        let pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })));
        let broke = Instant::now();
        drop(pipe);
        assert!(away(far.down.recv().await));
        let late = broke.elapsed();
        assert!(late >= PATIENCE && late < PATIENCE + Duration::from_millis(100), "after {late:?}");
        sleep(Duration::from_secs(120)).await;
        assert!(far.down.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_on_which_nobody_answers_is_away_after_the_same_time() {
        let mut far = Far::new();
        let pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })));
        drop(pipe);
        let (_silent, stream) = duplex(4096);
        far.pipes.send(stream).expect("the window dials");
        let broke = Instant::now();
        assert!(away(far.down.recv().await));
        assert!(broke.elapsed() < PATIENCE + Duration::from_millis(100), "after {:?}", broke.elapsed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_press_dials_anew_also_before_anybody_was_told() {
        let mut far = Far::new();
        let pipe = far.welcomes().await;
        assert!(matches!(far.down.recv().await, Some(Down::Welcome { .. })));
        drop(pipe);
        sleep(PATIENCE / 2).await;
        while far.dials.try_recv().is_ok() {}
        far.wake.notify_waiters();
        sleep(Duration::from_millis(1)).await;
        assert_eq!(far.dials.try_recv(), Ok(()));
        assert!(far.down.is_empty());
    }
}

/// Another computer: that it is away has to be certain before anybody says so.
mod unsure {
    use nova_link::{AWAY, COMING, Later, Missed, Road, Stream, connect, connect_window, until_known};
    use nova_model::{Down, Get, Host, HostId, InFront, PROTOCOL, StartId, ThingId, Up, terminal::TerminalUp};
    use std::{io, sync::Arc, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex},
        sync::{Mutex, Notify, mpsc, watch},
        time::{Instant, sleep, timeout},
    };

    const PATIENCE: Duration = Duration::from_secs(2);

    #[derive(Clone)]
    struct There {
        pipes: Arc<Mutex<mpsc::UnboundedReceiver<DuplexStream>>>,
        dials: mpsc::UnboundedSender<Instant>,
        gone: watch::Sender<bool>,
        calls: Arc<Notify>,
    }

    impl Road for There {
        fn patience(&self) -> Duration {
            PATIENCE
        }

        fn gone(&self) -> Later<'_, ()> {
            Box::pin(async {
                let _ = self.gone.subscribe().wait_for(|gone| *gone).await;
            })
        }

        fn calls(&self) -> Later<'_, ()> {
            Box::pin(self.calls.notified())
        }

        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                let _ = self.dials.send(Instant::now());
                let stream = self.pipes.lock().await.try_recv().map_err(|_| io::ErrorKind::NotConnected)?;
                Ok(Box::new(stream) as Box<dyn Stream>)
            })
        }
    }

    fn there() -> (There, mpsc::UnboundedSender<DuplexStream>, mpsc::UnboundedReceiver<Instant>) {
        let ((pipes, rx), (dials, dialled)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        let road =
            There { pipes: Arc::new(Mutex::new(rx)), dials, gone: watch::Sender::new(false), calls: Arc::default() };
        (road, pipes, dialled)
    }

    async fn welcomes(pipes: &mpsc::UnboundedSender<DuplexStream>) -> DuplexStream {
        welcomes_as(pipes, HostId::new()).await
    }

    async fn welcomes_as(pipes: &mpsc::UnboundedSender<DuplexStream>, id: HostId) -> DuplexStream {
        let (mut pipe, stream) = duplex(4096);
        pipes.send(stream).expect("the window dials");
        greets(&mut pipe, id).await;
        pipe
    }

    async fn greets(pipe: &mut DuplexStream, id: HostId) {
        let n = pipe.read_u32_le().await.expect("hello");
        pipe.read_exact(&mut vec![0; n as usize]).await.expect("hello");
        let host =
            Host { id, name: "far".into(), system: "test".into(), laptop: false, made: None, version: "0".into() };
        let words = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
        let words = serde_json::to_vec(&words).expect("message");
        pipe.write_u32_le(words.len() as u32).await.expect("size");
        pipe.write_all(&words).await.expect("message");
    }

    /// The number of the next question that comes there.
    async fn asked(pipe: &mut DuplexStream) -> u64 {
        loop {
            let mut words = vec![0; pipe.read_u32_le().await.expect("size") as usize];
            pipe.read_exact(&mut words).await.expect("message");
            if let Ok(Up::Get { id, .. }) = serde_json::from_slice(&words) {
                return id;
            }
        }
    }

    fn says(words: &str) -> Option<Down> {
        Some(Down::Bye { words: words.into() })
    }

    #[tokio::test(start_paused = true)]
    async fn a_break_is_called_away_only_once_that_is_certain() {
        let (road, pipes, _dials) = there();
        let (_up, mut down) = connect(road.clone(), "window");
        let pipe = welcomes(&pipes).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        let broke = Instant::now();
        drop(pipe);
        assert_eq!(down.recv().await, says(COMING), "nobody knows yet");
        assert!(broke.elapsed() >= PATIENCE, "a short break is nobody's business");
        sleep(Duration::from_secs(600)).await;
        assert!(down.is_empty(), "it is said once, and nothing that is not known");
        road.gone.send_replace(true);
        assert_eq!(timeout(Duration::from_millis(100), down.recv()).await.expect("at once"), says(AWAY));
        road.gone.send_replace(false);
        let _pipe = welcomes(&pipes).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        sleep(Duration::from_secs(60)).await;
        assert!(down.is_empty());
    }

    fn show() -> Get {
        Get::Show { thing: ThingId::new(), what: InFront::Page(ThingId::new()) }
    }

    /// Somebody pressed there where a step leads to, and the line broke. With this computer without a net nobody ever knows
    /// whether the other one is away, and hours later its page came in front there. How long a press counts only the window
    /// knows, and it asks once more by itself. What one wanted to know is asked for in any case.
    #[tokio::test(start_paused = true)]
    async fn what_was_to_come_in_front_there_is_never_asked_again_by_the_link() {
        for away in [false, true] {
            let ((road, pipes, _dials), host) = (there(), HostId::new());
            let (up, mut down) = connect(road.clone(), "window");
            let mut pipe = welcomes_as(&pipes, host).await;
            assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
            for (id, get) in [(1, show()), (2, Get::Agents)] {
                up.send(Up::Get { id, get }).expect("the link");
                assert_eq!(asked(&mut pipe).await, id);
            }
            drop(pipe);
            assert_eq!(down.recv().await, says(COMING));
            // The line is still being made.
            up.send(Up::Get { id: 3, get: show() }).expect("the link");
            sleep(Duration::from_secs(3_600)).await;
            if away {
                road.gone.send_replace(true);
                assert_eq!(down.recv().await, says(AWAY));
                road.gone.send_replace(false);
            }
            let mut pipe = welcomes_as(&pipes, host).await;
            assert_eq!(asked(&mut pipe).await, 2, "away: {away}");
            assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
            up.send(Up::Get { id: 4, get: show() }).expect("the link");
            assert_eq!(asked(&mut pipe).await, 4, "away: {away}");
        }
    }

    /// The lid was closed while the first dial still ran, so the link had not even taken it. That was before the greeting too.
    #[tokio::test(start_paused = true)]
    async fn what_was_to_come_in_front_there_and_was_said_before_the_greeting_does_not_go_out_after_it() {
        for first in [true, false] {
            let ((road, pipes, _dials), host) = (there(), HostId::new());
            let (mut up, mut down) = connect_window(road.clone(), "window", Arc::default());
            let (mut pipe, stream) = duplex(4096);
            pipes.send(stream).expect("the window dials");
            if !first {
                greets(&mut pipe, host).await;
                assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
                up.welcomed();
                drop(pipe);
                assert_eq!(down.recv().await, says(COMING));
                let (next, stream) = duplex(4096);
                pipes.send(stream).expect("the window dials");
                pipe = next;
            }
            // Its dial has come through, and the greeting has not.
            sleep(Duration::from_secs(3)).await;
            up.say(None, Up::Get { id: 1, get: show() });
            up.say(None, Up::Get { id: 2, get: Get::Agents });
            greets(&mut pipe, host).await;
            assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
            up.welcomed();
            assert_eq!(asked(&mut pipe).await, 2, "the first greeting: {first}");
            up.say(None, Up::Get { id: 3, get: show() });
            assert_eq!(asked(&mut pipe).await, 3, "the first greeting: {first}");
        }
    }

    /// The window says again what still counts, once it knows that the line is back.
    #[tokio::test(start_paused = true)]
    async fn what_one_types_into_a_terminal_goes_there_while_its_line_stands() {
        let ((road, pipes, _dials), host) = (there(), HostId::new());
        let (mut up, mut down) = connect_window(road.clone(), "window", Arc::default());
        let mut pipe = welcomes_as(&pipes, host).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        up.welcomed();
        drop(pipe);
        assert_eq!(down.recv().await, says(COMING));
        let (next, stream) = duplex(4096);
        pipes.send(stream).expect("the window dials");
        pipe = next;
        // Its dial has come through, and the greeting has not.
        sleep(Duration::from_secs(3)).await;
        let (pen, run) = (uuid::Uuid::now_v7(), nova_model::RunId::new());
        let types = |at, bytes: &[u8]| Up::Terminal {
            thing: ThingId::new(),
            up: TerminalUp::Type { pen, run, at, bytes: bytes.to_vec() },
        };
        up.say(None, types(0, b"one"));
        greets(&mut pipe, host).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        up.welcomed();
        up.say(None, types(3, b"two"));
        let first = loop {
            let mut words = vec![0; pipe.read_u32_le().await.expect("size") as usize];
            pipe.read_exact(&mut words).await.expect("message");
            if let Ok(Up::Terminal { up: TerminalUp::Type { bytes, .. }, .. }) = serde_json::from_slice(&words) {
                break bytes;
            }
        };
        assert_eq!(String::from_utf8_lossy(&first), "two");
    }

    /// It said goodbye, so nobody has to wait for anything but the patience.
    #[tokio::test(start_paused = true)]
    async fn who_said_goodbye_is_away_when_the_patience_ends() {
        let (road, pipes, _dials) = there();
        let (_up, mut down) = connect(road.clone(), "window");
        let pipe = welcomes(&pipes).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        road.gone.send_replace(true);
        let broke = Instant::now();
        drop(pipe);
        assert_eq!(down.recv().await, says(AWAY));
        assert!(broke.elapsed() < PATIENCE + Duration::from_millis(100), "after {:?}", broke.elapsed());
    }

    /// The first dials fail while the net of this computer comes up.
    #[tokio::test(start_paused = true)]
    async fn who_was_never_reached_is_not_called_away_before_that_is_certain() {
        let (road, pipes, _dials) = there();
        let (_up, mut down) = connect(road.clone(), "window");
        sleep(Duration::from_secs(60)).await;
        assert!(down.is_empty(), "the window says by itself that it is connecting");
        let _pipe = welcomes(&pipes).await;
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));

        let (road, _pipes, _dials) = there();
        road.gone.send_replace(true);
        let (_up, mut down) = connect(road, "window");
        assert_eq!(timeout(Duration::from_millis(100), down.recv()).await.expect("at once"), says(AWAY));
    }

    #[tokio::test(start_paused = true)]
    async fn a_computer_that_calls_is_dialled_at_once() {
        let (road, _pipes, mut dials) = there();
        let (_up, _down) = connect(road.clone(), "window");
        sleep(Duration::from_secs(60)).await;
        while dials.try_recv().is_ok() {}
        // Two seconds lie between two dials by now, and this is right behind one.
        dials.recv().await.expect("a dial");
        sleep(Duration::from_millis(100)).await;
        let called = Instant::now();
        road.calls.notify_waiters();
        let at = dials.recv().await.expect("a dial");
        assert!(at - called < Duration::from_millis(10), "after {:?}", at - called);
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_waits_as_long_as_it_is_not_known() {
        let (least, most) = (Duration::from_secs(3), Duration::from_secs(45));
        let begun = Instant::now();
        let (road, ..) = there();
        let answers = || async { (begun.elapsed() > Duration::from_secs(20)).then_some("yes") };
        assert_eq!(until_known(&road, least, most, answers).await, Ok("yes"), "one that was slow is not away");

        let begun = Instant::now();
        assert_eq!(until_known(&road, least, most, || async { None::<()> }).await, Err(Missed::Unknown));
        assert_eq!(begun.elapsed().as_secs(), most.as_secs());

        // Known for long. It can be back since, so it is asked all the same.
        road.gone.send_replace(true);
        let begun = Instant::now();
        let silent = std::future::pending::<Option<()>>;
        assert_eq!(until_known(&road, least, most, silent).await, Err(Missed::Away));
        assert_eq!(begun.elapsed().as_secs(), least.as_secs());
        // Where every try fails at once three of them do.
        let begun = Instant::now();
        assert_eq!(until_known(&road, least, most, || async { None::<()> }).await, Err(Missed::Away));
        assert!(begun.elapsed() < Duration::from_secs(1), "after {:?}", begun.elapsed());
        let answers = || async {
            sleep(Duration::from_secs(1)).await;
            Some("back")
        };
        assert_eq!(until_known(&road, least, most, answers).await, Ok("back"));
    }

    /// It was away when the question came, and calls while the first try is still on its way.
    #[tokio::test(start_paused = true)]
    async fn one_that_wakes_while_it_is_asked_is_away_no_more() {
        let (least, most) = (Duration::from_secs(3), Duration::from_secs(45));
        let (road, ..) = there();
        road.gone.send_replace(true);
        let wakes = async {
            sleep(Duration::from_secs(1)).await;
            road.gone.send_replace(false);
        };
        let slow = || async {
            sleep(Duration::from_secs(5)).await;
            Some("awake")
        };
        let (known, ()) = tokio::join!(until_known(&road, least, most, slow), wakes);
        assert_eq!(known, Ok("awake"));
    }

    /// Who asks for one short time only gives the same for both, and the clock of the whole question starts a moment earlier.
    #[tokio::test(start_paused = true)]
    async fn one_that_is_away_is_called_so_also_when_all_the_time_is_over_at_once() {
        let (least, most) = (Duration::from_millis(3_001), Duration::from_secs(3));
        let silent = std::future::pending::<Option<()>>;
        let (road, ..) = there();
        assert_eq!(until_known(&road, least, most, silent).await, Err(Missed::Unknown));
        road.gone.send_replace(true);
        assert_eq!(until_known(&road, least, most, silent).await, Err(Missed::Away));
    }
}

/// Whoever taps again and again while a slow relay works must still get there.
#[tokio::test(start_paused = true)]
async fn presses_never_end_a_dial_that_is_on_its_way() {
    use nova_link::{Later, Road, Stream};
    use std::{
        io,
        sync::{Arc, Mutex},
    };
    use tokio::{
        io::{AsyncReadExt, duplex},
        sync::{Notify, mpsc},
        time::{Instant, sleep},
    };

    struct Slow(Mutex<bool>, mpsc::UnboundedSender<tokio::io::DuplexStream>);
    impl Road for Slow {
        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                if std::mem::take(&mut *self.0.lock().expect("lock")) {
                    return Err(io::ErrorKind::NotConnected.into());
                }
                sleep(Duration::from_secs(8)).await;
                let (far, near) = duplex(4096);
                let _ = self.1.send(far);
                Ok(Box::new(near) as Box<dyn Stream>)
            })
        }
    }
    let ((tx, mut there), wake) = (mpsc::unbounded_channel(), Arc::new(Notify::new()));
    let (_up, mut down) = nova_link::connect_waking(Slow(true.into(), tx), "window", wake.clone());
    assert!(matches!(down.recv().await, Some(Down::Bye { .. })));
    let began = Instant::now();
    let taps = tokio::spawn(async move {
        loop {
            sleep(Duration::from_secs(1)).await;
            wake.notify_waiters();
        }
    });
    let mut far = timeout(Duration::from_secs(60), there.recv()).await.expect("nobody got there").expect("a line");
    let hello = timeout(Duration::from_secs(1), far.read_u32_le()).await.expect("it is used at once");
    assert!(hello.is_ok_and(|n| n > 0));
    assert!(began.elapsed() <= Duration::from_secs(11), "there after {:?}", began.elapsed());
    taps.abort();
}

/// The other computer wakes and calls in the moment in which a dial to it comes to its end. That counts for the rest after the
/// dial, also on a road that hears a call only while somebody waits for it, as that of a window does.
#[tokio::test(start_paused = true)]
async fn who_calls_at_the_end_of_a_dial_is_dialled_at_once() {
    use nova_link::{Later, Road, Stream};
    use std::{
        io,
        sync::atomic::{AtomicBool, Ordering},
    };
    use tokio::{
        sync::{broadcast, mpsc},
        time::{Instant, sleep},
    };

    struct Asleep {
        awake: broadcast::Sender<()>,
        calls: AtomicBool,
        dials: mpsc::UnboundedSender<Instant>,
        waited_for: bool,
    }
    #[derive(Clone)]
    struct To(std::sync::Arc<Asleep>);
    impl Road for To {
        fn calls(&self) -> Later<'_, ()> {
            let early = (!self.0.waited_for).then(|| self.0.awake.subscribe());
            Box::pin(async move { drop(early.unwrap_or_else(|| self.0.awake.subscribe()).recv().await) })
        }

        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                let _ = self.0.dials.send(Instant::now());
                sleep(Duration::from_secs(1)).await;
                if self.0.calls.swap(false, Ordering::Relaxed) {
                    let _ = self.0.awake.send(());
                }
                Err(io::ErrorKind::TimedOut.into())
            })
        }
    }

    for waited_for in [false, true] {
        let (dials, mut dialled) = mpsc::unbounded_channel();
        let (awake, calls) = (broadcast::Sender::new(8), AtomicBool::new(false));
        let road = To(std::sync::Arc::new(Asleep { awake, calls, dials, waited_for }));
        let (_up, _down) = connect(road.clone(), "sleeps");
        // By now it rests for two seconds after each.
        for _ in 0..12 {
            dialled.recv().await.expect("a dial");
        }
        let began = dialled.recv().await.expect("a dial");
        road.0.calls.store(true, Ordering::Relaxed);
        let next = dialled.recv().await.expect("one more") - began;
        assert!(
            next < Duration::from_millis(1100),
            "{waited_for}: it was awake, and the next dial came after {next:?}"
        );
        // It called once, so the one after that waits as before.
        let after = dialled.recv().await.expect("one more") - began - next;
        assert!(
            after >= Duration::from_secs(3),
            "{waited_for}: one call is one dial, and the next came after {after:?}"
        );
    }
}

/// While the line stands nobody waits for a call: each that waits holds a place at the engine. One that came meanwhile is one
/// dial too many at most when the line ends.
#[tokio::test(start_paused = true)]
async fn a_call_while_the_line_stands_is_not_kept_for_later() {
    use nova_link::{Later, Road, Stream};
    use nova_model::{Host, HostId, PROTOCOL, StartId, ThingId};
    use std::{
        io,
        sync::{Arc, Mutex},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex},
        sync::broadcast,
        time::sleep,
    };

    struct Stood {
        first: Mutex<Option<DuplexStream>>,
        awake: broadcast::Sender<()>,
        dials: Mutex<usize>,
    }
    #[derive(Clone)]
    struct To(Arc<Stood>);
    impl Road for To {
        fn calls(&self) -> Later<'_, ()> {
            let mut awake = self.0.awake.subscribe();
            Box::pin(async move { drop(awake.recv().await) })
        }

        fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
            Box::pin(async {
                *self.0.dials.lock().expect("lock") += 1;
                let stream = self.0.first.lock().expect("lock").take().ok_or(io::ErrorKind::NotConnected)?;
                Ok(Box::new(stream) as Box<dyn Stream>)
            })
        }
    }

    let mut all = vec![];
    for calls in [false, true] {
        let (mut pipe, stream) = duplex(4096);
        let road = To(Arc::new(Stood {
            first: Mutex::new(Some(stream)),
            awake: broadcast::Sender::new(8),
            dials: Mutex::new(0),
        }));
        let (_up, mut down) = connect(road.clone(), "stands");
        let n = pipe.read_u32_le().await.expect("hello");
        pipe.read_exact(&mut vec![0; n as usize]).await.expect("hello");
        let (id, name, version) = (HostId::new(), "far".into(), "0".into());
        let host = Host { id, name, system: "test".into(), laptop: false, made: None, version };
        let welcome = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
        let words = serde_json::to_vec(&welcome).expect("message");
        pipe.write_u32_le(words.len() as u32).await.expect("size");
        pipe.write_all(&words).await.expect("message");
        assert!(matches!(down.recv().await, Some(Down::Welcome { .. })));
        sleep(Duration::from_secs(3600)).await;
        assert_eq!(road.0.awake.receiver_count(), 0, "it holds a place at the engine for as long as the line stands");
        if calls {
            let _ = road.0.awake.send(());
            sleep(Duration::from_secs(3600)).await;
        }
        drop(pipe);
        sleep(Duration::from_secs(20)).await;
        all.push(*road.0.dials.lock().expect("lock"));
    }
    assert!(all[1] <= all[0] + 1, "dials without and with a call: {all:?}");
}
