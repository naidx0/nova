//! A run another of the person's computers placed in a folder here (New on another computer) starts its agent only in
//! a folder this computer still shares, as that folder is when the agent is about to start: after the wait for an agent
//! slot, and on every start for that thread, the resume after a usage limit too. Driven through `start_run`, the
//! runner's own door, with the fake claude CLI logging each process it starts.
#![cfg(unix)]
use super::*;
use sequence_core::threadstatus::ThreadStatus;
use std::path::PathBuf;

/// The reset `fake-claude` reports with `FAKE_LIMIT` (epoch seconds), in the epoch ms `turn_next` keeps.
const RESET_MS: i64 = 1_893_456_000_000;

/// This computer as a linked computer's runs reach it: the app with the fake claude CLI (each process it starts is a
/// line in `spawns`, with its working folder), peer chats on a machine of its own, a project folder `proj` holding
/// `site`, the link's work folder `work` and a folder `elsewhere` that this computer does not share.
struct Host {
    live: Arc<crate::live::Live>,
    api: Arc<Api>,
    peers: Peers,
    spawns: PathBuf,
    site: PathBuf,
    work: PathBuf,
    elsewhere: PathBuf,
    /// The test's own folder, as the processes find it.
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn host(env: &[(&str, &str)]) -> Host {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let real = |p: PathBuf| {
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(p).unwrap()
    };
    let proj = real(dir.path().join("proj"));
    let (site, work, elsewhere) = (
        real(proj.join("site")),
        real(dir.path().join("work")),
        real(dir.path().join("elsewhere")),
    );
    let spawns = dir.path().join("spawns.log");
    // Each agent CLI: its fake, logging every process it starts with its working folder, with `env` for Claude.
    let fake = |name: &str, env: &[(&str, &str)]| {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(format!("fake-{name}"));
        let cli = dir.path().join(name);
        let mut body = format!(
            "#!/bin/sh\nexport FAKE_SPAWN_LOG='{}'\nexport FAKE_ENV_NAMES=PWD\n",
            spawns.display()
        );
        for (k, v) in env {
            body.push_str(&format!("export {k}='{v}'\n"));
        }
        body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
        std::fs::write(&cli, body).unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        cli
    };
    let (cli, codex) = (fake("claude", env), fake("codex", &[]));
    // `seqd`: its harness server answers every tool call with nothing (a run's prompt names a word the fake agent
    // answers with a harness call), and its other commands do nothing.
    let seqd = dir.path().join("seqd");
    std::fs::write(
        &seqd,
        "#!/usr/bin/env python3\nimport json, sys\nif sys.argv[1:2] != ['mcp']: sys.exit(0)\nfor line in sys.stdin:\n    m = json.loads(line)\n    if 'id' in m:\n        r = {'tools': []} if m['method'] == 'tools/list' else {'content': [{'type': 'text', 'text': '{}'}]}\n        print(json.dumps({'jsonrpc': '2.0', 'id': m['id'], 'result': r}), flush=True)\n",
    )
    .unwrap();
    std::fs::set_permissions(&seqd, std::fs::Permissions::from_mode(0o755)).unwrap();
    let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
    store
        .lock()
        .unwrap()
        .add_project("p1", "proj", &proj.to_string_lossy())
        .unwrap();
    let (hub, _) = sequence_core::approval::ApprovalHub::new(Mode::Skip);
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let d = dir.path();
    let live = crate::live::Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        d.join("approvals.sock"),
        seqd,
        Arc::new(crate::NoEvents),
        d.join("data"),
        d.join("home"),
        Box::new(move || {
            vec![
                sequence_core::detect::DetectedCli {
                    kind: "claude".into(),
                    name: "claude".into(),
                    path: cli.clone(),
                },
                sequence_core::detect::DetectedCli {
                    kind: "codex".into(),
                    name: "codex".into(),
                    path: codex.clone(),
                },
            ]
        }),
    );
    let api = Arc::new(Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: d.join("approvals.sock"),
        runs,
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    });
    assert!(api.live.set(live.clone()).is_ok());
    assert!(live.api.set(Arc::downgrade(&api)).is_ok());
    let net = super::super::net::MemNetwork::new();
    let f: super::super::machine::NetFactory =
        Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn super::super::net::Net>));
    let m = Machine::with_db(
        super::super::store::PeerDb::memory().unwrap(),
        &super::super::testing::MemVault::default(),
        "Home",
        f,
        now_ms(),
    )
    .unwrap();
    let peers = Arc::new(PeersApp::on(m));
    assert!(live.peers.set(peers.clone()).is_ok());
    Host {
        live,
        api,
        peers,
        spawns,
        site,
        work,
        elsewhere,
        root: real(dir.path().to_path_buf()),
        _dir: dir,
    }
}

/// Run `run` of the linked computer's thread `u1` in `folder`: placed there (picked on that computer), or in the link's
/// work folder when `placed` is false.
fn ask(run: &str, folder: &Path, placed: bool) -> RunRequest {
    let id = seq_peer::id::Identity::from_seed(&[2; 32]).key();
    let f = folder.to_string_lossy().into_owned();
    RunRequest {
        chat_id: "dev-1".into(),
        run: run.into(),
        provider: "claude".into(),
        pilot: None,
        envelope: None,
        prompt: seq_peer::PeerPrompt {
            chat_id: "dev-1".into(),
            message_id: format!("m-{run}"),
            agent: "claude".into(),
            from: "bo".into(),
            from_name: "Bo".into(),
            from_key: id,
            billed_to: "bo".into(),
            text: format!("say hi ({run})"),
            hops: 0,
            own: true,
            chain: vec!["bo".into()],
            origin_unknown: false,
            root_run: String::new(),
            settings: RunSettings::default(),
            pilot_envelope: None,
        },
        project: Some(folder.to_path_buf()),
        place: seq_peer::social::DevicePlace {
            thread: Some("u1".into()),
            folder: placed.then_some(f),
            repo: None,
            title: Some("Site".into()),
        },
        fetch: FetchConfig::default(),
        hosted: true,
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..600 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("never happened: {what}");
}

impl Host {
    fn start(&self, req: RunRequest) {
        start_run(&self.live, self.peers.clone(), req);
    }

    /// The thread here for the linked computer's thread `u1`, once a run made it.
    fn thread(&self) -> i64 {
        self.thread_in("dev-1")
    }

    fn thread_in(&self, chat: &str) -> i64 {
        let mut t = None;
        until("the run has its thread", || {
            t = (self.peers)
                .with_quiet(|m| m.thread_asked(chat, "claude", Some("u1")))
                .unwrap();
            t.is_some()
        });
        t.unwrap()
    }

    fn status(&self, t: i64) -> String {
        let s = self.api.store.lock().unwrap();
        s.thread(t).unwrap().unwrap().status
    }

    fn settled(&self, t: i64) {
        until("the thread's run ended", || {
            !ThreadStatus::parse(&self.status(t)).is_some_and(ThreadStatus::is_working)
        });
    }

    /// The working folder of each agent process a run started so far, as the process found it then (its shell's `PWD`).
    /// The namer's cheap call and a probe of an agent's plan start outside this test's folder, and are not counted.
    fn spawned_in(&self) -> Vec<PathBuf> {
        let log = std::fs::read_to_string(&self.spawns).unwrap_or_default();
        (log.lines())
            .map(|l| {
                let v: Value = serde_json::from_str(l).unwrap();
                PathBuf::from(v["env"]["PWD"].as_str().unwrap())
            })
            .filter(|p| p.starts_with(&self.root))
            .collect()
    }

    /// `req` starts while every agent slot is taken (a warm agent's too); `meanwhile` runs once its turn waits for one,
    /// then the slots free.
    fn start_while_slots_are_full(&self, req: RunRequest, meanwhile: impl FnOnce()) {
        let pool = sequence_core::agent_slots::global();
        // A finished turn's session parks warm (holding its slot) after its thread reads settled: close what is parked
        // until nothing holds a slot, not once.
        until("no agent holds a slot", || {
            self.live.close_sessions();
            pool.running() == 0
        });
        let held: Vec<_> = std::iter::from_fn(|| pool.try_acquire(0)).collect();
        self.start(req);
        until("the run waits for a slot", || pool.has_waiters());
        meanwhile();
        drop(held);
    }

    /// `site` is now a link to `elsewhere`, a folder this computer does not share.
    fn swap_site(&self) {
        std::fs::remove_dir_all(&self.site).unwrap();
        std::os::unix::fs::symlink(&self.elsewhere, &self.site).unwrap();
    }

    fn unswap_site(&self) {
        std::fs::remove_file(&self.site).unwrap();
        std::fs::create_dir_all(&self.site).unwrap();
    }

    /// The person stops sharing the project that holds `site` (its folder stays as it is).
    fn unshare(&self) {
        assert!(self.api.store.lock().unwrap().remove_project("p1").unwrap());
    }

    fn reshare(&self) {
        let proj = self.site.parent().unwrap().to_string_lossy().into_owned();
        (self
            .api
            .store
            .lock()
            .unwrap()
            .add_project("p1", "proj", &proj))
        .unwrap();
    }

    fn placed(&self, t: i64) -> bool {
        self.api.store.lock().unwrap().placed_run(t).unwrap()
    }
}

/// [`ask`] in the chat of a thread this computer shares (`n<id>`), whose runs take turns in their folder.
fn in_chat(chat: &str, mut r: RunRequest) -> RunRequest {
    (r.chat_id, r.prompt.chat_id) = (chat.into(), chat.into());
    r
}

/// The placed folder is swapped for a link out of what this computer shares while the run waits for an agent slot: the
/// agent never starts, the thread settles as failed (never left running), and the next run on it starts.
#[test]
fn a_placed_folder_swapped_while_its_run_waits_for_a_slot_never_starts() {
    let h = host(&[]);
    h.start_while_slots_are_full(ask("r1", &h.site, true), || h.swap_site());
    let t = h.thread();
    h.settled(t);
    assert_eq!(h.spawned_in(), Vec::<PathBuf>::new(), "nothing started");
    assert_eq!(h.status(t), "failed");
    h.unswap_site();
    h.start(ask("r2", &h.site, true));
    until("the next run starts", || h.spawned_in().len() == 1);
    h.settled(t);
    assert_eq!(h.spawned_in(), vec![h.site.clone()]);
}

/// A placed run a usage limit ended starts again by itself at the reset (`resume_due`), not through the runner's door:
/// that start is vetted too, so a folder swapped meanwhile starts nothing. The run is the person's own, from their linked
/// computer (the Device seat): a friend's limited run sets no resume, as the resume is the owner's own held turn
/// (`limit_resume::a_friends_limited_turn_is_never_resumed_as_the_owners`).
#[test]
fn a_placed_run_resumed_after_a_usage_limit_is_vetted_again() {
    let h = host(&[("FAKE_LIMIT", "1")]);
    let asker = seq_peer::id::Identity::from_seed(&[2; 32]).key();
    let chat = (h.peers.with(|m| {
        m.social.link_device(seq_peer::social::DeviceLink {
            key: asker,
            name: "Laptop".into(),
            since: now_ms(),
            host: false,
            kind: Default::default(),
            expires_at: None,
        });
        Ok(m.device_chat(&asker))
    }))
    .unwrap();
    h.start(in_chat(&chat, ask("r1", &h.site, true)));
    let t = h.thread_in(&chat);
    until("the limited run started", || h.spawned_in().len() == 1);
    h.settled(t);
    until("the reset is kept", || {
        h.api.turn_next_get(t).unwrap().resume_at == Some(RESET_MS)
    });
    h.swap_site();
    crate::rt::block_on(h.api.resume_due(RESET_MS)).unwrap();
    h.settled(t);
    assert_eq!(
        h.spawned_in(),
        vec![h.site.clone()],
        "the resume started nothing"
    );
}

/// The negative control of the test above: the same placed request from a key no computer of the person's is linked
/// with is a friend's run (the Peer seat), so a usage limit ending it arms no resume, which would send its words again
/// as the owner's own held turn.
#[test]
fn a_placed_request_from_a_key_not_linked_arms_no_resume() {
    let h = host(&[("FAKE_LIMIT", "1")]);
    h.start(ask("r1", &h.site, true));
    let t = h.thread();
    until("the limited run started", || h.spawned_in().len() == 1);
    h.settled(t);
    until("the run settled", || {
        !(h.api.store.lock().unwrap().turn_outcomes(t).unwrap()).is_empty()
    });
    assert_eq!(h.api.turn_next_get(t).unwrap().resume_at, None);
}

/// A placed run that fails before its agent opens leaves nothing behind: the thread's next run, not placed, runs in the
/// link's work folder unvetted as before (that folder is not one this computer shares), and a placed run after it is
/// still vetted when its agent is about to start.
#[test]
fn a_placed_run_that_fails_early_leaves_nothing_behind() {
    let h = host(&[]);
    let off = json!({ "local_runs": false });
    (h.api.store.lock().unwrap().app_settings_set(None, &off)).unwrap();
    h.start(ask("r1", &h.site, true));
    let t = h.thread();
    until("the run was refused", || {
        let s = h.api.store.lock().unwrap();
        let said = s.messages(t, 0, 100).unwrap();
        said.iter()
            .any(|m| m.body.contains("Agents are turned off"))
    });
    let on = json!({ "local_runs": true });
    (h.api.store.lock().unwrap().app_settings_set(None, &on)).unwrap();
    h.start(ask("r2", &h.work, false));
    until("the run in the work folder starts", || {
        h.spawned_in().len() == 1
    });
    h.settled(t);
    assert_eq!(h.spawned_in(), vec![h.work.clone()]);
    h.start_while_slots_are_full(ask("r3", &h.site, true), || h.swap_site());
    h.settled(t);
    assert_eq!(h.status(t), "failed");
    assert_eq!(
        h.spawned_in(),
        vec![h.work.clone()],
        "the swapped placed run started nothing"
    );
}

/// A placed run refused once its turn has begun settles its thread as a failed start does: never left running, and the
/// next run on it starts. Here the turn first waits for its folder's turn (a chat of a shared thread takes turns in
/// its folder) and the folder is swapped meanwhile.
#[test]
fn a_refused_placed_run_settles_its_thread_and_the_next_run_starts() {
    let h = host(&[]);
    let chat = "n424242";
    let held = crate::rt::block_on(folder_turn(&h.site));
    h.start(in_chat(chat, ask("r1", &h.site, true)));
    let t = h.thread_in(chat);
    h.swap_site();
    drop(held);
    let mut status = String::new();
    for _ in 0..200 {
        status = h.status(t);
        if status == "failed" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(status, "failed", "the refused run settles its thread");
    assert_eq!(h.spawned_in(), Vec::<PathBuf>::new(), "nothing started");
    h.unswap_site();
    h.start(in_chat(chat, ask("r2", &h.site, true)));
    until("the next run starts", || h.spawned_in().len() == 1);
    h.settled(t);
    assert_eq!(h.spawned_in(), vec![h.site.clone()]);
}

/// A side thread a placed run's thread starts works in its lead's folder and is vetted as its lead is, as its agent is
/// about to start: with that folder swapped for a link out of what this computer shares, it starts nothing.
#[test]
fn a_side_thread_of_a_placed_run_is_vetted_as_its_lead() {
    let h = host(&[]);
    h.start(ask("r1", &h.site, true));
    let t = h.thread();
    until("the run started", || h.spawned_in().len() == 1);
    h.settled(t);
    h.swap_site();
    let (side, _) = (h.live)
        .spawn_side(crate::live::SideSpawn {
            parent: t,
            agent: "claude".into(),
            run: Default::default(),
            prompt: "check the page".into(),
            title: None,
            depth: 1,
            judge: crate::live::Judge::Mode(Mode::Skip),
            teammate: None,
            capped: false,
        })
        .unwrap();
    h.settled(side);
    assert_eq!(
        h.spawned_in(),
        vec![h.site.clone()],
        "the side thread started nothing"
    );
}

/// A placed run takes the thread's warm agent only in a folder this computer still shares: the person stopped sharing
/// its project after the run was taken, so the warm agent never takes the run, it is closed, and the thread settles as
/// failed. (Before that, a second placed run there takes the warm agent: nothing new starts.)
#[test]
fn a_warm_agent_never_takes_a_placed_run_whose_folder_is_no_longer_shared() {
    let h = host(&[]);
    let chat = "n424243";
    h.start(in_chat(chat, ask("r1", &h.site, true)));
    let t = h.thread_in(chat);
    until("the first run started", || h.spawned_in().len() == 1);
    h.settled(t);
    h.start(in_chat(chat, ask("r2", &h.site, true)));
    until("the second run ran", || {
        let s = h.api.store.lock().unwrap();
        (s.messages(t, 0, 100).unwrap().iter()).any(|m| m.role == "user" && m.body.contains("(r2)"))
    });
    h.settled(t);
    assert_eq!(
        h.spawned_in().len(),
        1,
        "the warm agent took the second run"
    );
    // The third run is taken (it waits for its folder's turn, past its mark), then the project stops being shared.
    let held = crate::rt::block_on(folder_turn(&h.site));
    (h.api.store.lock().unwrap().set_placed_run(t, false)).unwrap();
    h.start(in_chat(chat, ask("r3", &h.site, true)));
    until("the third run was taken", || h.placed(t));
    h.unshare();
    drop(held);
    until("the third run was refused", || h.status(t) == "failed");
    h.reshare();
    h.start(in_chat(chat, ask("r4", &h.site, true)));
    until("the next run starts its own agent", || {
        h.spawned_in().len() == 2
    });
    h.settled(t);
}

/// The person's own turn in a thread a placed run made is the person's: it runs in the thread's folder whether or not
/// this computer still shares it, and the thread's runs are no longer placed ones.
#[test]
fn the_persons_own_turn_in_a_placed_thread_is_not_vetted() {
    let h = host(&[]);
    h.start(ask("r1", &h.site, true));
    let t = h.thread();
    until("the run started", || h.spawned_in().len() == 1);
    h.settled(t);
    h.unshare();
    let ran = crate::rt::block_on(h.api.run_agent(
        t,
        "and the footer?".into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(h.site.to_string_lossy().into_owned()),
        None,
        None,
        None,
        Arc::new(|_| true),
    ));
    assert_eq!(ran, Ok(()));
    h.settled(t);
    assert_ne!(h.status(t), "failed");
    assert!(!h.placed(t), "no longer a placed run");
}

/// A placed run whose agent a usage limit ends mid-turn goes on with the next agent in the failover order only in a
/// folder this computer still shares: with its folder swapped during the turn, the agent that would take over never
/// starts (its open is refused as it is about to start).
#[test]
fn a_placed_runs_failover_take_over_is_vetted() {
    let h = host(&[("FAKE_LIMIT", "1")]);
    let home = h.live.home.join(".codex");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("auth.json"), "{}").unwrap();
    std::fs::write(home.join(".signed-in"), "").unwrap();
    (h.api.accounts_use_default("codex", "Work", "default")).unwrap();
    let site = h.site.to_string_lossy().into_owned();
    h.api.project_failover_set(true, Some(site)).unwrap();
    (h.api
        .agent_failover_set("claude".into(), vec!["codex".into()]))
    .unwrap();
    let mut req = ask("r1", &h.site, true);
    req.prompt.text = "STREAM 100 20".into();
    h.start(req);
    let t = h.thread();
    until("the run started", || h.spawned_in().len() == 1);
    h.swap_site();
    h.settled(t);
    assert_eq!(
        h.spawned_in(),
        vec![h.site.clone()],
        "the agent taking over started nothing"
    );
}

/// A writing side thread of a placed run works in its own worktree, this computer's copy in its own data, which is never
/// shared: it is vetted by the folder its worktree was made from, so it starts while that folder is shared and not once
/// it is swapped out; anywhere else is vetted as it is.
#[test]
fn a_placed_runs_writing_side_thread_is_vetted_by_the_folder_its_worktree_came_from() {
    let h = host(&[]);
    let store = &h.api.store;
    let side = {
        let s = store.lock().unwrap();
        let lead = s.create_thread("placed", "claude", None).unwrap();
        s.set_placed_run(lead, true).unwrap();
        s.create_thread("side", "claude", Some(lead)).unwrap()
    };
    let copy = h.root.join("data").join("worktrees").join("side");
    std::fs::create_dir_all(&copy).unwrap();
    let (at, from) = (copy.to_string_lossy(), h.site.to_string_lossy());
    (store.lock().unwrap())
        .set_thread_worktree(side, Some((&at, &from)))
        .unwrap();
    assert_eq!(vet_placed_open(store, side, &copy, None), Ok(()));
    assert!(vet_placed_open(store, side, &h.elsewhere, None).is_err());
    h.swap_site();
    assert!(
        vet_placed_open(store, side, &copy, None).is_err(),
        "its folder swapped out"
    );
}
