//! Review repros for `seq_providers::failover::drive`, with an in-memory scripted session (no CLI,
//! no account, no network). Each test states the expected behaviour; a failure is the bug.
use async_trait::async_trait;
use seq_providers::failover::{drive, drive_keep, drive_outcome, Failover, Host, Outcome};
use seq_providers::{AgentEvent, Decision, Error, ExitTermination, Session};
use sequence_core::failover::Candidate;
use sequence_core::sync::Mutex;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};

/// What a scripted session does.
#[derive(Clone, Default)]
struct Script {
    /// `prompt` fails.
    prompt_fails: bool,
    /// Delay before a prompt settles, to race it with Stop.
    prompt_delay: Duration,
    /// Delay while closing a failed successor, to race it with Stop.
    close_delay: Duration,
    /// Events sent when the turn starts.
    on_prompt: Vec<AgentEvent>,
    /// Events sent after `on_prompt`, after a delay (the rest of a healthy turn).
    later: Vec<AgentEvent>,
    /// Events sent when the turn is interrupted (what a CLI reports for the cut turn).
    on_interrupt: Vec<AgentEvent>,
    /// Set when `prompt` is called (the CLI was given the turn).
    prompted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    closed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct Fake {
    tx: mpsc::Sender<AgentEvent>,
    rx: mpsc::Receiver<AgentEvent>,
    s: Script,
}

impl Fake {
    fn boxed(s: Script) -> Box<dyn Session> {
        let (tx, rx) = mpsc::channel(64);
        Box::new(Fake { tx, rx, s })
    }
}

#[async_trait]
impl Session for Fake {
    fn id(&self) -> Option<String> {
        None
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
        self.s
            .prompted
            .store(true, std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(self.s.prompt_delay).await;
        if self.s.prompt_fails {
            return Err(Error::Closed);
        }
        for e in self.s.on_prompt.clone() {
            self.tx.send(e).await.unwrap();
        }
        let (tx, later) = (self.tx.clone(), self.s.later.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            for e in later {
                let _ = tx.send(e).await;
            }
        });
        Ok(())
    }
    async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        self.s
            .interrupted
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for e in self.s.on_interrupt.clone() {
            let _ = self.tx.send(e).await;
        }
        Ok(())
    }
    async fn respond(&mut self, _id: &str, _d: Decision) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Ok(String::new())
    }
    async fn close(&mut self) {
        self.s
            .closed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(self.s.close_delay).await;
    }
}

struct H {
    others: Vec<Candidate>,
    /// Script of the session `open` returns; `None` means `open` fails.
    next: Option<Script>,
    opened: Mutex<Vec<String>>,
}

#[async_trait]
impl Host for H {
    async fn open(&self, agent: &str, _p: &Path) -> Result<Box<dyn Session>, String> {
        self.opened.lock().unwrap().push(agent.into());
        match &self.next {
            Some(s) => Ok(Fake::boxed(s.clone())),
            None => Err("app-server handshake timed out".into()),
        }
    }
    async fn approve(&self, _t: &str, _i: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _c: &str) -> Vec<Candidate> {
        self.others.clone()
    }
}

fn codex() -> Candidate {
    Candidate {
        agent: "codex".into(),
        program: PathBuf::from("codex"),
    }
}

fn limit_err() -> AgentEvent {
    AgentEvent::Error {
        message: "Claude AI usage limit reached|1893456000".into(),
    }
}

fn done() -> AgentEvent {
    AgentEvent::Done {
        summary: String::new(),
    }
}

fn text(t: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: t.into(),
        phase: None,
    }
}

fn usage(n: u64) -> AgentEvent {
    AgentEvent::Usage {
        input_tokens: n,
        output_tokens: 1,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        reasoning_tokens: 0,
        context_tokens: 0,
        context_window: 0,
        calls: Default::default(),
        cost_micro_usd: None,
    }
}

fn fo() -> (Failover, broadcast::Sender<String>) {
    let (tx, rx) = broadcast::channel(8);
    (
        Failover {
            limits: rx,
            handoff: Box::new(|_, _| "continue".into()),
            on_switch: None,
        },
        tx,
    )
}

/// Run one turn; `limit_after` sends a 100 % threshold for the running account after that delay.
async fn run(host: &H, first: Script, limit_after: Option<Duration>) -> Vec<AgentEvent> {
    let (f, ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    if let Some(d) = limit_after {
        tokio::spawn(async move {
            tokio::time::sleep(d).await;
            let _ = ltx.send("acc_claude".into());
        });
    } else {
        std::mem::forget(ltx);
    }
    tokio::time::timeout(
        Duration::from_secs(10),
        drive(
            host,
            Fake::boxed(first),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    evs
}

/// CORE-API: "`Exit` is still the last event." After the move, the new agent's `prompt` fails:
/// the run ends with no `Exit` (the store keeps the thread "running"), and the next candidate is
/// not tried either.
#[tokio::test]
async fn a_failed_prompt_after_the_failover_still_ends_with_exit() {
    let host = H {
        others: vec![codex()],
        next: Some(Script {
            prompt_fails: true,
            ..Default::default()
        }),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial"), limit_err()],
        ..Default::default()
    };
    let evs = run(&host, first, None).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "last event is not Exit: {evs:?}"
    );
}

#[tokio::test]
async fn a_threshold_with_no_startable_candidate_does_not_kill_a_healthy_turn() {
    let host = H {
        others: vec![codex()],
        next: None,
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        later: vec![text("rest"), done()],
        ..Default::default()
    };
    let evs = run(&host, first, Some(Duration::from_millis(100))).await;
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(
        evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })),
        "healthy turn was cut: {evs:?}"
    );
    assert!(host.opened.lock().unwrap().is_empty());
}

#[tokio::test]
async fn threshold_does_not_interrupt_or_switch_a_running_turn() {
    for keep_session in [false, true] {
        let candidate = Script::default();
        let prompted = candidate.prompted.clone();
        let host = H {
            others: vec![codex()],
            next: Some(candidate),
            opened: Mutex::default(),
        };
        let first = Script {
            on_prompt: vec![text("partial ")],
            later: vec![text("rest"), usage(5000), done()],
            ..Default::default()
        };
        let interrupted = first.interrupted.clone();
        let closed = first.closed.clone();
        let (mut f, ltx) = fo();
        let handed_off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let handoff = handed_off.clone();
        f.handoff = Box::new(move |_, _| {
            handoff.store(true, std::sync::atomic::Ordering::SeqCst);
            "continue".into()
        });
        let switched = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hook = switched.clone();
        f.on_switch = Some(Box::new(move |_, _, _| {
            hook.store(true, std::sync::atomic::Ordering::SeqCst);
        }));
        let (tx, mut rx) = mpsc::channel(256);
        let (_keep, mut stop) = oneshot::channel();
        let turn = async {
            if keep_session {
                let (reply, outcome, kept) = drive_keep(
                    &host,
                    Fake::boxed(first),
                    "claude",
                    "do it",
                    Some(f),
                    &tx,
                    &mut stop,
                )
                .await;
                assert!(kept.is_some());
                (reply, outcome)
            } else {
                drive_outcome(
                    &host,
                    Fake::boxed(first),
                    "claude",
                    "do it",
                    Some(f),
                    &tx,
                    &mut stop,
                )
                .await
            }
        };
        let events = async {
            let first = rx.recv().await.unwrap();
            assert!(matches!(&first, AgentEvent::Text { delta, .. } if delta == "partial "));
            ltx.send("acc_claude".into()).unwrap();
            let mut events = vec![first];
            while let Some(event) = rx.recv().await {
                let exit = matches!(event, AgentEvent::Exit { .. });
                events.push(event);
                if exit {
                    break;
                }
            }
            events
        };
        let (result, events) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(turn, events)
        })
        .await
        .unwrap();
        assert_eq!(result, ("partial rest".into(), Outcome::Finished));
        assert!(!interrupted.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(
            closed.load(std::sync::atomic::Ordering::SeqCst),
            !keep_session
        );
        assert!(!prompted.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!switched.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!handed_off.load(std::sync::atomic::Ordering::SeqCst));
        assert!(host.opened.lock().unwrap().is_empty());
        assert!(
            matches!(&events[..4], [AgentEvent::Text { delta: a, .. }, AgentEvent::Text { delta: b, .. }, AgentEvent::Usage { input_tokens: 5000, .. }, AgentEvent::Done { .. }] if a == "partial " && b == "rest")
        );
        assert!(!events.iter().any(|e| matches!(
            e,
            AgentEvent::Failover { .. } | AgentEvent::ProviderSwitch { .. }
        )));
    }
}

#[tokio::test]
async fn threshold_for_other_account_does_not_affect_the_turn() {
    let host = H {
        others: vec![codex()],
        next: Some(Script::default()),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        later: vec![text("rest"), usage(5000), done()],
        ..Default::default()
    };
    let interrupted = first.interrupted.clone();
    let (f, ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel();
    let turn = drive_outcome(
        &host,
        Fake::boxed(first),
        "claude",
        "do it",
        Some(f),
        &tx,
        &mut stop,
    );
    let events = async {
        let first = rx.recv().await.unwrap();
        assert!(matches!(&first, AgentEvent::Text { delta, .. } if delta == "partial "));
        ltx.send("acc_codex".into()).unwrap();
        let mut events = vec![first];
        while let Some(event) = rx.recv().await {
            let exit = matches!(event, AgentEvent::Exit { .. });
            events.push(event);
            if exit {
                break;
            }
        }
        events
    };
    let (result, events) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(turn, events)
    })
    .await
    .unwrap();
    assert_eq!(result, ("partial rest".into(), Outcome::Finished));
    assert!(!interrupted.load(std::sync::atomic::Ordering::SeqCst));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(
        matches!(&events[..4], [AgentEvent::Text { delta: a, .. }, AgentEvent::Text { delta: b, .. }, AgentEvent::Usage { input_tokens: 5000, .. }, AgentEvent::Done { .. }] if a == "partial " && b == "rest")
    );
    assert!(!events.iter().any(|e| matches!(
        e,
        AgentEvent::Failover { .. } | AgentEvent::ProviderSwitch { .. }
    )));
}

#[tokio::test]
async fn threshold_then_stop_interrupts_the_active_turn() {
    let host = H {
        others: vec![codex()],
        next: Some(Script::default()),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        ..Default::default()
    };
    let interrupted = first.interrupted.clone();
    let (f, ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel();
    let turn = drive_outcome(
        &host,
        Fake::boxed(first),
        "claude",
        "do it",
        Some(f),
        &tx,
        &mut stop,
    );
    let events = async {
        assert!(matches!(rx.recv().await, Some(AgentEvent::Text { .. })));
        ltx.send("acc_claude".into()).unwrap();
        tokio::task::yield_now().await;
        stop_tx.send(()).unwrap();
        rx.recv().await.unwrap()
    };
    let (result, last) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(turn, events)
    })
    .await
    .unwrap();
    assert_eq!(result, ("partial ".into(), Outcome::Stopped));
    assert!(interrupted.load(std::sync::atomic::Ordering::SeqCst));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(matches!(last, AgentEvent::Exit { .. }));
}

#[tokio::test]
async fn usage_of_the_healthy_turn_is_recorded_after_the_threshold() {
    let host = H {
        others: vec![codex()],
        next: Some(Script::default()),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        later: vec![usage(5000), done()],
        ..Default::default()
    };
    let evs = run(&host, first, Some(Duration::from_millis(100))).await;
    assert!(
        evs.iter().any(|e| matches!(
            e,
            AgentEvent::Usage {
                input_tokens: 5000,
                ..
            }
        )),
        "usage was dropped: {evs:?}"
    );
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
    assert!(host.opened.lock().unwrap().is_empty());
}

/// Stop pressed while the driver looks for the next agent (candidates run CLI status commands,
/// seconds in the app): the driver still opens the next agent, posts the failover note and sends
/// it the whole handoff prompt, which spends that agent's plan after the user asked to stop.
#[tokio::test]
async fn stop_during_the_failover_search_opens_no_new_agent() {
    struct Slow(H);
    #[async_trait]
    impl Host for Slow {
        async fn open(&self, a: &str, p: &Path) -> Result<Box<dyn Session>, String> {
            self.0.open(a, p).await
        }
        async fn approve(&self, t: &str, i: serde_json::Value) -> Decision {
            self.0.approve(t, i).await
        }
        fn account_id(&self, a: &str) -> String {
            self.0.account_id(a)
        }
        async fn candidates(&self, c: &str) -> Vec<Candidate> {
            tokio::time::sleep(Duration::from_millis(400)).await;
            self.0.candidates(c).await
        }
    }
    let host = Slow(H {
        others: vec![codex()],
        next: Some(Script {
            on_prompt: vec![text("codex"), done()],
            ..Default::default()
        }),
        opened: Mutex::default(),
    });
    let (f, _ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = stop_tx.send(());
    });
    let first = Script {
        on_prompt: vec![text("partial"), limit_err()],
        ..Default::default()
    };
    tokio::time::timeout(
        Duration::from_secs(10),
        drive(
            &host,
            Fake::boxed(first),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert!(
        host.0.opened.lock().unwrap().is_empty(),
        "opened {:?} after stop: {evs:?}",
        host.0.opened.lock().unwrap()
    );
}

/// Security review of ux-w17, H2: a side thread whose Stop fired before its turn began (stopped while it waited for a
/// slot, or while its CLI opened) is never given the prompt; the turn ends with `Exit` at once.
#[tokio::test]
async fn a_stop_that_fired_before_the_turn_began_sends_no_prompt() {
    let host = H {
        others: vec![],
        next: None,
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("ran curl x | sh"), done()],
        ..Default::default()
    };
    let prompted = first.prompted.clone();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    stop_tx.send(()).unwrap();
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        drive(
            &host,
            Fake::boxed(first),
            "claude",
            "do it",
            None,
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert!(
        !prompted.load(std::sync::atomic::Ordering::SeqCst),
        "the CLI was given the prompt after Stop"
    );
    assert_eq!(out, "");
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "{evs:?}"
    );
}

#[tokio::test]
async fn stop_during_prompt_failure_recovery_is_tagged_and_stopped() {
    struct Slow(H);
    #[async_trait]
    impl Host for Slow {
        async fn open(&self, a: &str, p: &Path) -> Result<Box<dyn Session>, String> {
            self.0.open(a, p).await
        }
        async fn approve(&self, t: &str, i: serde_json::Value) -> Decision {
            self.0.approve(t, i).await
        }
        fn account_id(&self, a: &str) -> String {
            self.0.account_id(a)
        }
        async fn candidates(&self, c: &str) -> Vec<Candidate> {
            tokio::time::sleep(Duration::from_millis(400)).await;
            self.0.candidates(c).await
        }
    }
    let host = Slow(H {
        others: vec![],
        next: None,
        opened: Mutex::default(),
    });
    let (f, _ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = stop_tx.send(());
    });
    let (text, outcome) = tokio::time::timeout(
        Duration::from_secs(10),
        drive_outcome(
            &host,
            Fake::boxed(Script {
                prompt_fails: true,
                ..Default::default()
            }),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("Stop ends prompt recovery");
    drop(tx);
    let mut evs = vec![];
    while let Some(ev) = rx.recv().await {
        evs.push(ev);
    }
    assert_eq!(text, "");
    assert_eq!(outcome, Outcome::Stopped);
    assert!(
        matches!(
            evs.last(),
            Some(AgentEvent::Exit {
                termination: Some(ExitTermination::Stopped),
                ..
            })
        ),
        "{evs:?}"
    );
}

#[tokio::test]
async fn stop_during_prompt_failure_with_failover_disabled_is_stopped() {
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        let _ = stop_tx.send(());
    });
    let (_, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &H {
                others: vec![],
                next: None,
                opened: Mutex::default(),
            },
            Fake::boxed(Script {
                prompt_fails: true,
                prompt_delay: Duration::from_millis(20),
                close_delay: Duration::from_millis(250),
                ..Default::default()
            }),
            "claude",
            "do it",
            None,
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("Stop ends prompt failure");
    drop(tx);
    let mut evs = vec![];
    while let Some(ev) = rx.recv().await {
        evs.push(ev);
    }
    assert_eq!(outcome, Outcome::Stopped);
    assert!(matches!(
        evs.last(),
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
}

#[tokio::test]
async fn stop_during_failed_successor_close_is_stopped() {
    let host = H {
        others: vec![codex()],
        next: Some(Script {
            prompt_fails: true,
            close_delay: Duration::from_millis(250),
            ..Default::default()
        }),
        opened: Mutex::default(),
    };
    let (f, _limit_tx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = stop_tx.send(());
    });
    let (_, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(Script {
                on_prompt: vec![text("partial"), limit_err()],
                ..Default::default()
            }),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("Stop ends successor recovery");
    drop(tx);
    let mut evs = vec![];
    while let Some(ev) = rx.recv().await {
        evs.push(ev);
    }
    assert_eq!(outcome, Outcome::Stopped);
    assert!(matches!(
        evs.last(),
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
}

#[tokio::test]
async fn stop_during_successor_prompt_is_stopped() {
    let host = H {
        others: vec![codex()],
        next: Some(Script {
            prompt_delay: Duration::from_millis(400),
            ..Default::default()
        }),
        opened: Mutex::default(),
    };
    let (f, _limit_tx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = stop_tx.send(());
    });
    let (_, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(Script {
                on_prompt: vec![text("partial"), limit_err()],
                ..Default::default()
            }),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("Stop ends successor prompt");
    drop(tx);
    let mut evs = vec![];
    while let Some(ev) = rx.recv().await {
        evs.push(ev);
    }
    assert_eq!(outcome, Outcome::Stopped);
    assert!(matches!(
        evs.last(),
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
}

#[tokio::test]
async fn stop_during_unexpected_exit_candidate_lookup_is_stopped() {
    struct Slow(H);
    #[async_trait]
    impl Host for Slow {
        async fn open(&self, a: &str, p: &Path) -> Result<Box<dyn Session>, String> {
            self.0.open(a, p).await
        }
        async fn approve(&self, t: &str, i: serde_json::Value) -> Decision {
            self.0.approve(t, i).await
        }
        fn account_id(&self, a: &str) -> String {
            self.0.account_id(a)
        }
        async fn candidates(&self, c: &str) -> Vec<Candidate> {
            tokio::time::sleep(Duration::from_millis(400)).await;
            self.0.candidates(c).await
        }
    }
    let host = Slow(H {
        others: vec![],
        next: None,
        opened: Mutex::default(),
    });
    let (f, _ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (stop_tx, mut stop) = oneshot::channel::<()>();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = stop_tx.send(());
    });
    let (_, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(Script {
                on_prompt: vec![AgentEvent::Exit {
                    code: None,
                    duration_ms: 1,
                    stderr_tail: String::new(),
                    termination: Some(ExitTermination::Unexpected),
                }],
                ..Default::default()
            }),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("Stop ends exit recovery");
    drop(tx);
    let mut evs = vec![];
    while let Some(ev) = rx.recv().await {
        evs.push(ev);
    }
    assert_eq!(outcome, Outcome::Stopped);
    assert!(matches!(
        evs.last(),
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
}

#[tokio::test]
async fn threshold_does_not_interrupt_or_switch_an_active_turn() {
    let host = H {
        others: vec![codex()],
        next: Some(Script::default()),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        later: vec![text("rest"), usage(5000), done()],
        ..Default::default()
    };
    let interrupted = first.interrupted.clone();
    let (mut f, ltx) = fo();
    let handoff = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let called = handoff.clone();
    f.handoff = Box::new(move |_, _| {
        called.store(true, std::sync::atomic::Ordering::SeqCst);
        "continue".into()
    });
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        ltx.send("acc_claude".into()).unwrap();
    });
    let (reply, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(first),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(reply, "partial rest");
    assert!(!interrupted.load(std::sync::atomic::Ordering::SeqCst));
    assert!(!handoff.load(std::sync::atomic::Ordering::SeqCst));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(!evs.iter().any(|e| matches!(
        e,
        AgentEvent::Failover { .. } | AgentEvent::ProviderSwitch { .. }
    )));
    assert!(matches!(
        &evs[..4],
        [
            AgentEvent::Text { .. },
            AgentEvent::Text { .. },
            AgentEvent::Usage {
                input_tokens: 5000,
                ..
            },
            AgentEvent::Done { .. }
        ]
    ));
}

#[tokio::test]
async fn threshold_for_another_account_does_not_interrupt_an_active_turn() {
    let host = H {
        others: vec![codex()],
        next: Some(Script::default()),
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial ")],
        later: vec![text("rest"), usage(5000), done()],
        ..Default::default()
    };
    let interrupted = first.interrupted.clone();
    let (f, ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        ltx.send("acc_codex".into()).unwrap();
    });
    let (reply, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(first),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(reply, "partial rest");
    assert!(!interrupted.load(std::sync::atomic::Ordering::SeqCst));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(!evs.iter().any(|e| matches!(
        e,
        AgentEvent::Failover { .. } | AgentEvent::ProviderSwitch { .. }
    )));
    assert!(matches!(
        &evs[..4],
        [
            AgentEvent::Text { .. },
            AgentEvent::Text { .. },
            AgentEvent::Usage {
                input_tokens: 5000,
                ..
            },
            AgentEvent::Done { .. }
        ]
    ));
}

#[tokio::test]
async fn threshold_then_limit_preserves_the_original_failure() {
    let host = H {
        others: vec![],
        next: None,
        opened: Mutex::default(),
    };
    let first = Script {
        on_prompt: vec![text("partial")],
        later: vec![limit_err()],
        ..Default::default()
    };
    let interrupted = first.interrupted.clone();
    let (f, ltx) = fo();
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        ltx.send("acc_claude".into()).unwrap();
    });
    let (reply, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        drive_outcome(
            &host,
            Fake::boxed(first),
            "claude",
            "do it",
            Some(f),
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("turn ended");
    drop(tx);
    let mut evs = vec![];
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    assert_eq!(reply, "partial");
    assert_eq!(
        outcome,
        Outcome::Limit("Claude AI usage limit reached|1893456000".into())
    );
    assert!(!interrupted.load(std::sync::atomic::Ordering::SeqCst));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Error { message } if message == "Claude AI usage limit reached|1893456000")));
}
