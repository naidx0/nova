//! Manual crash walk. Build nova-host with --features pretend beside this example.
#![allow(clippy::unwrap_used)]
#[path = "../tests/desk/mod.rs"]
mod desk;
use desk::*;
use nova_link::{Later, Local, Road, Stream};
use nova_model::*;
use std::{fs, io, path::Path, time::Instant};
use tokio::sync::oneshot;

struct Wire(Local, std::sync::Mutex<Option<oneshot::Sender<tokio::task::AbortHandle>>>);

impl Road for Wire {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let mut line = self.0.dial().await?;
            let Some(tx) = self.1.lock().unwrap().take() else { return Ok(line) };
            let (near, mut far) = tokio::io::duplex(65536);
            let pump = tokio::spawn(async move { tokio::io::copy_bidirectional(&mut line, &mut far).await });
            tx.send(pump.abort_handle()).unwrap();
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    Draft,
    Waiting,
    Starting,
    Taken,
    Words,
    Written,
    Open,
    Answered,
    Done,
}
use At::{Answered, Done, Draft, Open, Starting, Taken, Waiting, Words, Written};

fn once(w: &Window, t: ThingId, id: ItemId, text: &str, dir: &Path) {
    let messages =
        w.all(t).filter(|i| matches!(&i.body, Body::Said(s) if s.text == text)).map(|i| i.id).collect::<Vec<_>>();
    assert_eq!(messages, [id], "visible messages");
    assert_eq!(times_told(dir, &text.replace('\n', " / ")), 1, "agent deliveries");
}

async fn walk(at: At, faults: u8, warm: bool, retries: usize) {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    // A live agent reuses its session. To block startup after a prior turn, switch agents.
    let switch = warm && at == Waiting;
    if switch {
        fs::write(dir.join("agents.json"), r#"[{"name":"other","version":"1","signed_in":true}]"#).unwrap();
    }
    let mut host = Engine::start(dir);
    let (tx, rx) = oneshot::channel();
    let mut w = Window::by(Wire(Local::of(dir).unwrap(), std::sync::Mutex::new(Some(tx))));
    let t = w.thread().await;
    let cut = rx.await.unwrap();
    if warm {
        if switch {
            w.say_to(t, "say before", "other").await;
        } else {
            w.say(t, "say before").await;
        }
        w.ended(t, 1).await;
    }
    let n = usize::from(warm);
    let file = dir.join("effect");
    let edit = format!("edit {} result\nsay written\nwait", file.display());
    let text = match at {
        Draft | Waiting | Done => "say finish",
        Starting => "hush",
        Taken => "wait",
        Words => "say partial\nwait",
        Written => &edit,
        Open | Answered => "ask write",
    };
    let id = ActId::new();
    let (item, mut act) = say(t, text);
    if at == Waiting
        && let Act::Say { pick: choice, .. } = &mut act
    {
        *choice = Some(pick("slow"));
    }
    if at == Draft {
        let draft = DraftId::of(t, uuid::Uuid::new_v4());
        w.ok(Act::Draft(DoDraft {
            thing: t,
            draft,
            on: "one".into(),
            text: text.into(),
            again: false,
            over: vec![],
            last: None,
        }))
        .await;
        w.until("saved draft", |w| w.drafts.contains_key(&draft)).await;
    } else {
        assert_eq!(w.act_as(id, act.clone()).await, Outcome::Ok);
    }
    match at {
        Draft => (),
        Waiting => {
            w.until("kept", |w| {
                w.sent(item) == Some(Sent::Waiting) && told(dir).iter().any(|l| l.starts_with("start slow"))
            })
            .await
        }
        Starting => {
            w.until("handed over", |w| w.sent(item) == Some(Sent::Starting) && times_told(dir, text) == 1).await
        }
        Taken => w.until("begun", |w| w.sent(item) == Some(Sent::Taken)).await,
        Words | Written => w.until("words", |w| w.words(t).len() == n + 1).await,
        Open | Answered => {
            w.until("permission", |w| !w.asks(t).is_empty()).await;
            if at == Answered {
                w.ok(Act::Answer { ask: w.asks(t)[0].id, answer: Answer::Allow }).await;
                w.ended(t, n + 1).await;
            }
        }
        Done => w.ended(t, n + 1).await,
    }
    let seen = w.words(t).join("\n");
    let starts = w.starts.len();
    #[cfg(unix)]
    let signal = |how: &str| {
        assert!(
            std::process::Command::new("/bin/kill").args([how, &host.pid().to_string()]).status().unwrap().success()
        );
    };
    #[cfg(unix)]
    if faults & 8 != 0 {
        signal("-STOP");
    }
    if faults & 1 != 0 {
        cut.abort();
    }
    let kept = if faults & 4 != 0 {
        drop(w);
        None
    } else {
        Some(w)
    };
    #[cfg(unix)]
    if faults & 8 != 0 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        signal("-CONT");
    }
    if faults & 2 != 0 {
        host.kill_and_start();
    }
    let mut w = kept.unwrap_or_else(|| Window::open(dir));
    if faults & 4 != 0 {
        w.look_at(t).await;
        w.until("thread row", |w| w.things.contains_key(&t)).await;
    } else {
        w.until("reconnected", |w| w.starts.len() > starts).await;
    }
    if at == Draft {
        w.until("draft recovered", |w| w.drafts.values().any(|d| d.text == text)).await;
        assert_eq!(times_told(dir, text), 0);
        assert_eq!(w.act_as(id, act.clone()).await, Outcome::Ok);
    }
    for _ in 0..retries {
        assert_eq!(w.act_as(id, act.clone()).await, Outcome::Ok);
    }
    if at == Waiting {
        fs::write(dir.join("go"), "").unwrap();
    }
    let interrupted = matches!(at, Starting | Taken | Words | Written | Open);
    let why = if !interrupted {
        Why::Done
    } else if faults & 2 != 0 {
        Why::CutOff
    } else {
        w.ok(Act::Stop { thing: t }).await;
        Why::Stopped
    };
    w.ended(t, n + 1).await;
    assert_eq!(w.ends(t)[n], why);
    assert_eq!(w.sent(item), Some(if at == Starting { Sent::Unsure } else { Sent::Taken }));
    let mut expected = Vec::new();
    if warm {
        expected.push("before");
    }
    match at {
        Draft | Waiting | Done => expected.push("finish"),
        Words => expected.push("partial"),
        Written => expected.push("written"),
        Answered => expected.push("Heard Allow"),
        Open | Starting | Taken => (),
    }
    assert_eq!(w.words(t), expected);
    assert!(w.words(t).join("\n").starts_with(&seen));
    if at == Written {
        assert_eq!(fs::read_to_string(file).unwrap(), "result");
    }
    if at == Open {
        assert_eq!(w.asks(t)[0].state, AskState::Over);
    }
    if at == Answered {
        assert_eq!(w.asks(t)[0].state, AskState::Answered(Answer::Allow));
    }
    w.assert_closed(t);
    w.say(t, "say after").await;
    w.ended(t, n + 2).await;
    expected.push("after");
    assert_eq!(w.words(t), expected);
    assert_eq!(times_told(dir, "say after"), 1);
    if let Ok(control) = std::env::var("MATRIX_PLANT") {
        let rows = w.items.get_mut(&t).unwrap();
        let mut row = rows.values().find(|i| i.id == item).unwrap().clone();
        match control.as_str() {
            "lost" => {
                rows.remove(&row.n);
            }
            "double" => {
                row.n = rows.len() as u64 + 1;
                row.id = ItemId::new();
                rows.insert(row.n, row);
            }
            _ => panic!("plant lost or double"),
        }
    }
    once(&w, t, item, text, dir);
}

#[tokio::main(worker_threads = 6)]
async fn main() {
    let start = Instant::now();
    let mut seed = std::env::args().nth(1).map(|s| s.parse::<u64>().unwrap()).unwrap_or(251225);
    println!("seed {seed}, faults 1 wire, 2 engine, 4 client, 8 paused engine");
    if std::env::var_os("MATRIX_PLANT").is_some() {
        walk(Done, 6, false, 1).await;
        return;
    }
    // Zero: the agent dies and nothing else does.
    let mut dies = tokio::task::JoinSet::new();
    for at in ["starting", "words", "hold", "open", "answered"] {
        for fault in [0, 1, 2, 4] {
            dies.spawn(agent(at, fault));
        }
    }
    let lost = dies.join_all().await.len();
    println!("Summary: {lost} passed with an agent that dies");
    let mut cases = vec![];
    for at in [Draft, Waiting, Starting, Taken, Words, Written, Open, Answered, Done] {
        for faults in (1..7).chain([9, 12].into_iter().filter(|_| cfg!(unix))) {
            for warm in [false, true] {
                for retries in 0..=2 {
                    cases.push((at, faults, warm, retries));
                }
            }
        }
    }
    let count = cases.len();
    let mut jobs = tokio::task::JoinSet::new();
    while !cases.is_empty() || !jobs.is_empty() {
        while !cases.is_empty() && jobs.len() < 6 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let case = cases.swap_remove((seed >> 32) as usize % cases.len());
            jobs.spawn(async move {
                let (at, f, w, r) = case;
                let result = tokio::spawn(walk(at, f, w, r)).await;
                assert!(result.is_ok(), "{case:?}: {result:?}");
                let result = match at {
                    Starting => "delivery uncertain, no resend",
                    Taken | Words | Written | Open if f & 2 != 0 => "turn cut off, saved work retained",
                    Taken | Words | Written | Open => "turn survived, stopped on request",
                    _ => "completed once",
                };
                println!("ok {case:?} {result}, next reply complete");
            });
        }
        jobs.join_next().await.unwrap().unwrap();
    }
    println!("Summary: {count} passed in {:?}", start.elapsed());
}

// The built-in pretend agent lives in the engine. Use a separate ACP program to lose just the agent.
async fn agent(at: &str, fault: u8) {
    let folder = tempfile::tempdir().unwrap();
    let program = std::env::current_exe()
        .unwrap()
        .ancestors()
        .nth(2)
        .unwrap()
        .join(format!("fake-acp{}", std::env::consts::EXE_SUFFIX));
    assert!(program.is_file(), "build fake-acp first");
    let fake = || nova_agents::Acp {
        name: "fake".into(),
        label: "Fake".into(),
        program: program.clone(),
        args: vec![],
        held: None,
    };
    let options = || nova_host::Options {
        folder: folder.path().into(),
        name: "test".into(),
        agents: vec![std::sync::Arc::new(fake())],
        limits: Default::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let mut host = tokio::spawn(nova_host::run(options()));
    let (tx, rx) = oneshot::channel();
    let mut w = Window::by(Wire(Local::of(folder.path()).unwrap(), std::sync::Mutex::new(Some(tx))));
    let (workspace, t) = (WorkspaceId::new(), ThingId::new());
    let work = tempfile::tempdir().unwrap();
    let receipt = work.path().join("matrix-receipt");
    fs::write(&receipt, "").unwrap();
    w.ok(Act::MakeWorkspace { id: workspace, name: "Test".into(), folder: Some(work.path().display().to_string()) })
        .await;
    let kind = Kind::Thread { pick: Some(puppet::pick_of("fake")) };
    w.ok(Act::Make { workspace, id: t, kind, name: None }).await;
    w.look_at(t).await;
    let cut = rx.await.unwrap();
    let (item, act) = say(t, &format!("matrix {at}"));
    let id = ActId::new();
    w.send(Up::Do(Do { id, act: act.clone() }));
    match at {
        "words" => w.until("words", |w| w.words(t) == ["partial"]).await,
        "hold" => w.until("agent in the tool", |w| w.all(t).any(|i| matches!(i.body, Body::Call(_)))).await,
        "open" => w.until("permission", |w| !w.asks(t).is_empty()).await,
        "answered" => {
            w.until("permission", |w| !w.asks(t).is_empty()).await;
            w.ok(Act::Answer { ask: w.asks(t)[0].id, answer: Answer::Allow }).await;
            w.until("it goes on", |w| w.words(t) == ["heard"]).await;
        }
        _ => {
            w.until("handed over", |w| {
                w.sent(item) == Some(Sent::Starting) && fs::metadata(&receipt).unwrap().len() > 0
            })
            .await;
        }
    }
    let file = fs::File::open(&receipt).unwrap();
    assert!(matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)));
    let starts = w.starts.len();
    let mut next = match fault {
        0 => w,
        1 => {
            cut.abort();
            w
        }
        2 => {
            host.abort();
            let _ = host.await;
            host = tokio::spawn(nova_host::run(options()));
            w
        }
        _ => {
            drop(w);
            Window::open(folder.path())
        }
    };
    fs::write(work.path().join("matrix-release"), "").unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while file.try_lock().is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("agent left behind");
    file.unlock().unwrap();
    if fault == 4 {
        next.look_at(t).await;
    } else if fault != 0 {
        next.until("reconnected", |w| w.starts.len() > starts).await;
    }
    assert_eq!(next.act_as(id, act).await, Outcome::Ok);
    next.ended(t, 1).await;
    assert_eq!(next.ends(t), [Why::CutOff]);
    assert_eq!(
        next.all(t).filter(|i| matches!(&i.body, Body::Call(c) if c.state == CallState::CutOff)).count(),
        usize::from(at == "hold")
    );
    match at {
        "words" => assert_eq!(next.words(t), ["partial"]),
        "starting" => assert_eq!(next.sent(item), Some(Sent::Unsure)),
        "open" => assert_eq!(next.asks(t)[0].state, AskState::Over),
        "answered" => assert_eq!(next.asks(t)[0].state, AskState::Answered(Answer::Allow)),
        _ => {}
    }
    next.assert_closed(t);
    assert_eq!(next.all(t).filter(|i| i.id == item).count(), 1);
    next.say(t, "hello").await;
    next.ended(t, 2).await;
    if next.words(t).last() != Some(&"Hello there") {
        panic!(
            "fault {fault} at {at}: {:?} ends {:?}",
            next.words(t),
            next.all(t).map(|i| format!("{:?}", i.body)).collect::<Vec<_>>()
        );
    }
    assert_eq!(next.words(t).last(), Some(&"Hello there"));
    host.abort();
    let _ = host.await;
    assert_eq!(fs::read_to_string(receipt).unwrap(), "received\n");
    println!("ok agent exit and fault {fault} at {at}, one delivery, turn cut off, next reply complete");
}
