//! What the engine does in an hour in which nobody does anything, counted. The hour passes at once: the whole engine runs in the
//! test, on its clock. `tools/rest.py` counts the same in a real one.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_host::{LOOKED, Limits, Options};
use nova_model::{Act, JobState, Kind, ThingId, Up, WorkspaceId, terminal};
use std::{path::Path, sync::atomic::Ordering::SeqCst, time::Duration};
use tokio::time::{pause, resume, sleep};

/// The engine with the clocks that people have, and a window.
struct Rest {
    w: Window,
    space: WorkspaceId,
    session: ThingId,
    folder: tempfile::TempDir,
}

impl Rest {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in ["at-rest", "gh.asked"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        tokio::spawn(nova_host::run(options(folder.path())));
        while !folder.path().join("host.lock").exists() {
            sleep(Duration::from_millis(5)).await;
        }
        let mut w = Window::open(folder.path());
        let (space, session) = (WorkspaceId::new(), ThingId::new());
        w.ok(Act::MakeWorkspace { id: space, name: "shop".into(), folder: Some(folder.path().display().to_string()) })
            .await;
        w.ok(Act::Make { id: session, workspace: space, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None })
            .await;
        w.look_at(session).await;
        Self { w, space, session, folder }
    }

    /// A shell beside the session, in which nothing runs.
    async fn terminal(&mut self) -> ThingId {
        let id = ThingId::new();
        let shell = (!cfg!(windows)).then(|| "/bin/sh".to_owned());
        self.w.ok(Act::Make { id, workspace: self.space, kind: Kind::Terminal { shell }, name: None }).await;
        self.w.ok(Act::With { id, to: Some(self.session) }).await;
        let size = terminal::Size { cols: 80, rows: 24 };
        self.w.send(Up::Terminal { thing: id, up: terminal::TerminalUp::Open { size, front: true, pen: None } });
        self.w.until("its shell", |w| w.screens > 0).await;
        id
    }

    /// The agent leaves a server behind, and its turn ends.
    async fn server(&mut self) -> u16 {
        let site = self.folder.path().join("site");
        std::fs::create_dir(&site).unwrap();
        std::fs::write(site.join("page.html"), "<title>Shop</title>").unwrap();
        let nova = env!("CARGO_BIN_EXE_nova-host");
        self.w.say(self.session, &format!("serve {nova} pretend-server {} http\nsay It runs", site.display())).await;
        let runs = |w: &Window| w.jobs.iter().any(|it| it.state == JobState::Runs && !it.ports.is_empty());
        self.w.until("the server", |w| runs(w) && !w.busy(self.session)).await;
        self.w.jobs[0].ports[0].port
    }

    /// Nobody does anything for an hour. How often all programs were looked through in it.
    async fn hour(&mut self) -> usize {
        // What was only just begun is over.
        self.w.wait(1_500).await;
        let was = LOOKED.load(SeqCst);
        pause();
        sleep(Duration::from_secs(3_600)).await;
        resume();
        LOOKED.load(SeqCst) - was
    }
}

fn options(folder: &Path) -> Options {
    let mut all = Options {
        folder: folder.into(),
        name: "The computer".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: None,
    };
    nova_host::pretends(&mut all, false);
    all
}

/// Each look reads every program of the computer, and on Windows every port too: it was the most that a Nova at rest did.
#[tokio::test]
async fn an_hour_beside_a_terminal_that_waits_has_few_looks_at_the_programs() {
    let mut it = Rest::new().await;
    it.terminal().await;
    let looks = it.hour().await;
    assert!(looks <= 150, "{looks} looks in an hour in which nothing happened");
}

#[tokio::test]
async fn an_hour_beside_a_server_that_runs_has_few_looks_at_the_programs() {
    let mut it = Rest::new().await;
    it.server().await;
    let looks = it.hour().await;
    assert!(looks <= 150, "{looks} looks in an hour in which nothing happened");
}
