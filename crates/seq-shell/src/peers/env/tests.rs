use super::*;
use crate::peers::commands::{now_ms, PeersApp};
use crate::peers::machine::{Machine, NetFactory};
use crate::peers::net::{MemNetwork, Net};
use crate::peers::testing::MemVault;
use seq_peer::circle::Circle;
use seq_peer::social::Friend;
use serde_json::json;
use std::path::{Path, PathBuf};

const WAIT: Duration = Duration::from_secs(10);

/// One throwaway computer: a peer store and a chat store in a temp folder, a key in memory (never the OS store), and a
/// home of its own with a project in it, a secret folder, and a folder outside the home that is shared with nobody.
struct Pc {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    key: KeyId,
    home: PathBuf,
    app: PathBuf,
    elsewhere: PathBuf,
    _dir: tempfile::TempDir,
}

fn mem(net: &MemNetwork) -> NetFactory {
    let net = net.clone();
    Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
}

fn pc(name: &str, net: &MemNetwork) -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Machine::open(
        &dir.path().join("peers"),
        &MemVault::default(),
        name,
        mem(net),
        now_ms(),
    )
    .unwrap();
    m.set_device_name(name);
    let key = m.key();
    let home = dir.path().join("home");
    let app = home.join("code").join("app");
    let elsewhere = dir.path().join("elsewhere");
    for d in [&app, &elsewhere, &home.join(".ssh")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(app.join("README.md"), "# App\n").unwrap();
    std::fs::write(home.join(".ssh").join("id_ed25519"), "planted").unwrap();
    Pc {
        peers: Arc::new(PeersApp::on(m)),
        store: Arc::new(Mutex::new(
            Store::open(dir.path().join("sequence.db")).unwrap(),
        )),
        key,
        home,
        app,
        elsewhere,
        _dir: dir,
    }
}

/// The computer's shared folders as the app reads them: its home, its projects from the store.
fn roots_of(home: &Path) -> RootsOf {
    let home = home.to_path_buf();
    Box::new(move |s: &Store| {
        let projects: Vec<PathBuf> = (s.projects().unwrap().into_iter())
            .map(|p| PathBuf::from(p.path))
            .collect();
        Roots::new(Some(&home), &projects, &[])
    })
}

fn start(p: &Pc) -> EnvHandle {
    spawn(p.store.clone(), p.peers.clone(), roots_of(&p.home)).expect("the node runs")
}

/// The first computer founds the circle and admits the others; each starts its network with the circle known.
fn circle(pcs: &[&Pc]) {
    let id = |p: &Pc| p.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let first = id(pcs[0]);
    let mut c = Circle::found(&first, "Laptop", 1);
    for p in &pcs[1..] {
        c.add(&first, p.key, "Studio", 2).unwrap();
    }
    for p in pcs {
        p.peers
            .with_quiet(|m| {
                assert!(m.social.set_circle(c.entries()));
                m.go_online()?;
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
}

fn befriend(p: &Pc, other: &Pc, name: &str) {
    p.peers
        .with_quiet(|m| {
            m.social.add_friend(Friend {
                key: other.key,
                person_id: name.to_lowercase(),
                name: name.into(),
                since: 1,
                addr: None,
            });
            m.go_online()?;
            m.sync_links();
            Ok(())
        })
        .unwrap();
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The laptop sees the studio's threads with their status and its projects, browses a project folder there and reads a
/// file in it; a folder the studio does not share is refused, and so is a secret.
#[test]
fn your_computers_list_each_others_threads_and_projects_and_browse_a_folder() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    {
        let st = studio.store.lock().unwrap();
        let t = st.create_thread("Fix the build", "claude", None).unwrap();
        st.set_status(t, "running").unwrap();
        assert!(st.add_project("app", "app", &s(&studio.app)).unwrap());
    }
    let here = start(&laptop);
    let there = start(&studio);
    let ask = |method: &str, args: Value| here.call(studio.key, method, args, WAIT);

    let me = ask("env_describe", json!({})).unwrap();
    assert_eq!(
        (me["name"].as_str(), me["online"].as_bool()),
        (Some("Studio"), Some(true))
    );
    let threads = ask("threads_list", json!({})).unwrap();
    let fix = (threads["threads"].as_array().unwrap().iter())
        .find(|t| t["title"] == "Fix the build")
        .unwrap_or_else(|| panic!("the studio's thread is listed: {threads}"));
    assert_eq!(fix["status"], "running");
    let projects = ask("projects_list", json!({})).unwrap();
    assert_eq!(projects["projects"][0]["path"], s(&studio.app).as_str());

    let top = ask("dir_list", json!({})).unwrap();
    let listed: Vec<&str> = (top["entries"].as_array().unwrap().iter())
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        listed,
        ["home"],
        "the studio's home; its project is inside it"
    );
    let home = ask("dir_list", json!({ "path": s(&studio.home) })).unwrap();
    let entries = home["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "no .ssh: {home}");
    assert_eq!(
        (entries[0]["name"].as_str(), entries[0]["dir"].as_bool()),
        (Some("code"), Some(true))
    );
    let app = ask("dir_list", json!({ "path": s(&studio.app) })).unwrap();
    assert_eq!(app["entries"][0]["name"], "README.md");
    let readme = ask(
        "file_read",
        json!({ "path": s(&studio.app.join("README.md")) }),
    )
    .unwrap();
    assert_eq!(readme["text"], "# App\n");

    for path in [studio.elsewhere.clone(), studio.home.join(".ssh")] {
        let no = ask("dir_list", json!({ "path": s(&path) })).unwrap_err();
        assert_eq!(no.code, "refused", "{}: {no:?}", path.display());
    }
    assert_eq!(
        there.served.load(SeqCst),
        9,
        "the studio answered every call"
    );
    // The laptop's own folders were never asked for.
    assert_eq!(here.served.load(SeqCst), 0);
}

/// A friend's key is refused before any method runs: the studio's node keeps the channel to its circle, and when a
/// frame gets past that, the channel's own gate refuses it. The circle computer is still answered.
#[test]
fn a_friend_is_refused_before_any_method_runs() {
    let net = MemNetwork::new();
    let (laptop, studio, friend) = (pc("Laptop", &net), pc("Studio", &net), pc("Ana", &net));
    circle(&[&laptop, &studio]);
    befriend(&studio, &friend, "Ana");
    befriend(&friend, &studio, "Rae");
    let asks = start(&friend);
    let there = start(&studio);
    let _here = start(&laptop);
    // Rewritten when the asking side began to ask and hear only its own circle: a friend that does not claim the
    // studio now has its ask end on its own side, so the studio's two gates below are reached by one that does.
    // A friend whose node claims the studio (a circle of its own naming it) and does not keep the channel to a circle
    // (as an honest one does) still reaches nothing.
    let me = friend
        .peers
        .with_quiet(|m| Ok(m.identity().clone()))
        .unwrap();
    let mut claim = Circle::found(&me, "Ana", 1);
    claim.add(&me, studio.key, "Studio", 2).unwrap();
    friend
        .peers
        .with_quiet(|m| {
            assert!(m.social.set_circle(claim.entries()));
            m.net.restrict(seq_peer::env::CHANNEL, vec![studio.key]);
            Ok(())
        })
        .unwrap();
    let no = asks
        .call(
            studio.key,
            "threads_list",
            json!({}),
            Duration::from_secs(2),
        )
        .unwrap_err();
    assert_eq!(no.code, "offline", "the studio's node dropped it: {no:?}");
    // With the studio's node letting the friend's frames through, the channel's own gate refuses them.
    studio
        .peers
        .with_quiet(|m| {
            m.net
                .restrict(seq_peer::env::CHANNEL, vec![laptop.key, friend.key]);
            Ok(())
        })
        .unwrap();
    let no = asks
        .call(studio.key, "threads_list", json!({}), WAIT)
        .unwrap_err();
    assert_eq!(
        (no.code.as_str(), no.message.as_str()),
        ("forbidden", seq_peer::env::NOT_YOURS)
    );
    assert_eq!(there.served.load(SeqCst), 0, "no method ran for the friend");
    // Control: the laptop, in the circle, is answered.
    let yes = _here
        .call(studio.key, "env_describe", json!({}), WAIT)
        .unwrap();
    assert_eq!(yes["name"], "Studio");
    assert_eq!(there.served.load(SeqCst), 1);
}

/// The app's Api on this computer: its chat store and its peer node.
fn api_of(p: &Pc) -> crate::Api {
    let hub = sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto).0;
    let dir = p._dir.path().to_path_buf();
    let live = crate::live::Live::new_in(
        p.store.clone(),
        hub.clone(),
        Default::default(),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(crate::NoEvents),
        dir.clone(),
        dir,
        Box::new(Vec::new),
    );
    assert!(live.peers.set(p.peers.clone()).is_ok());
    let api = crate::Api {
        store: p.store.clone(),
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Default::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    assert!(api.live.set(live).is_ok());
    api
}

/// The app asks another of the person's computers through its Api, by that computer's key: the studio's projects come
/// back. Before this computer's channel runs, and for a key that is none of the person's computers, it says so in words
/// and nothing is asked.
#[test]
fn the_app_asks_another_of_your_computers_through_its_api() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    assert!(studio
        .store
        .lock()
        .unwrap()
        .add_project("app", "app", &s(&studio.app))
        .unwrap());
    let there = start(&studio);
    let api = api_of(&laptop);
    let studio_key = studio.key.to_hex();
    let early = api.env_call(&studio_key, "projects_list", json!({}));
    assert_eq!(early.unwrap_err(), NOT_READY);
    let _here = start(&laptop);
    let projects = api
        .env_call(&studio_key, "projects_list", json!({}))
        .unwrap();
    assert_eq!(projects["projects"][0]["path"], s(&studio.app).as_str());
    let no = api.env_call("not a computer", "projects_list", json!({}));
    assert_eq!(no.unwrap_err(), NOT_A_COMPUTER);
    assert_eq!(
        there.served.load(SeqCst),
        1,
        "only the studio's key was asked"
    );
}

/// A link that takes every frame and delivers none.
struct Nowhere;

impl Transport for Nowhere {
    fn local(&self) -> KeyId {
        KeyId([0; 32])
    }
    fn send(
        &mut self,
        _: &seq_peer::transport::Route,
        _: Vec<u8>,
    ) -> Result<(), seq_peer::transport::TransportError> {
        Ok(())
    }
    fn try_recv(&mut self) -> Option<seq_peer::transport::Received> {
        None
    }
    fn status(&self) -> seq_peer::transport::LinkStatus {
        seq_peer::transport::LinkStatus::Online
    }
}

fn a_store() -> (tempfile::TempDir, Mutex<Store>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Mutex::new(Store::open(dir.path().join("sequence.db")).unwrap());
    (dir, store)
}

fn shell_of(uid: &str, seq: u64) -> ShellItem {
    ShellItem {
        seq,
        full: true,
        threads: vec![sequence_core::envapi::ShellThread {
            uid: uid.into(),
            title: "Fix the form".into(),
            status: "running".into(),
            updated_at: 0,
            ..Default::default()
        }],
        ..ShellItem::default()
    }
}

#[test]
fn optional_shell_push_does_not_negotiate_ping_support() {
    let pc = pc("Laptop", &MemNetwork::new());
    let key = KeyId([9; 32]);
    for (item, supports_ping) in [
        (json!({"capabilities":["future"]}), false),
        (json!({}), true),
    ] {
        let mut view = Viewing::default();
        let sh = view.shells.entry(key).or_default();
        sh.w.watch = Some(1);
        go(&mut sh.w, WatchEvent::Answered { at: 0 });
        let due = sh.w.keep.unwrap();
        go(&mut sh.w, WatchEvent::Probe { at: due });
        assert!(sh.w.ping.is_some());
        note(
            &mut Hosting::default(),
            &mut view,
            &mut Endpoint::new(),
            &mut Nowhere,
            &pc.store,
            None,
            &pc.peers,
            Note::Pushed { id: 1, item },
            due + 1,
        );
        let w = &mut view.shells.get_mut(&key).unwrap().w;
        if let Some(at) = w.ping {
            go(w, WatchEvent::Probe { at });
            assert_eq!(w.watch, Some(1));
        }
        let at = w.keep.unwrap();
        go(w, WatchEvent::Probe { at });
        go(w, WatchEvent::Probe { at: at + PING_MS });
        assert_eq!(w.watch.is_none(), supports_ping);
        assert_eq!(w.up, !supports_ping);
    }
}

/// An answer to a shell watch this computer cannot read keeps the view it had, which is not trusted, says so, and is
/// let go and asked again; it is never an empty shell. Control: one it can read replaces the view and is trusted.
#[test]
fn a_shell_answer_this_computer_cannot_read_keeps_the_old_view_and_is_asked_again() {
    let (_dir, store) = a_store();
    let k = KeyId([9; 32]);
    let mut view = Viewing::default();
    let sh = view.shells.entry(k).or_default();
    sh.view.accept(shell_of("old", 1));
    sh.w.watch = Some(1);
    let uids = |v: &Viewing| -> Vec<String> {
        v.shells[&k].view.threads().map(|t| t.uid.clone()).collect()
    };

    let read = view_started(
        &mut view,
        &mut Endpoint::new(),
        &mut Nowhere,
        &store,
        1,
        Answer::Value(json!("?")),
        5_000,
    );
    assert!(!read);
    assert_eq!(uids(&view), ["old"], "the view it had stays");
    let w = view.shells[&k].w;
    assert!(!w.up && w.watch.is_none(), "not trusted, let go: {w:?}");
    assert_eq!(w.retry(true), Some(20_000), "asked again");
    assert_eq!(view.unreadable, 1, "said");

    view.shells.get_mut(&k).unwrap().w.watch = Some(2);
    let item = serde_json::to_value(shell_of("new", 1)).unwrap();
    assert!(view_started(
        &mut view,
        &mut Endpoint::new(),
        &mut Nowhere,
        &store,
        2,
        Answer::Value(item),
        25_000
    ));
    assert_eq!(uids(&view), ["new"], "control: read, it replaces the view");
    assert!(view.shells[&k].w.up);
    assert_eq!(view.unreadable, 1);
}

/// The page a thread's watch starts with names the messages a run's end waits for. One this computer cannot read, or
/// one with more after it, does not name them all: a run's end then waits out HOLD_MS, even when the store has every
/// message it named. Control: a whole page lets the end go as soon as the store has its messages.
#[test]
fn a_thread_page_unread_or_with_more_keeps_a_runs_end_till_hold_ms() {
    let (_dir, store) = a_store();
    let pages = [
        (json!({ "messages": [], "more": false }), false, 0),
        (json!({ "messages": [], "more": true }), true, 0),
        (json!(17), true, 1),
    ];
    for (page, unsure, unreadable) in pages {
        let mut view = Viewing::default();
        let mut o = opened_for_test(5);
        o.w.watch = Some(1);
        view.threads.insert(5, o);
        view_started(
            &mut view,
            &mut Endpoint::new(),
            &mut Nowhere,
            &store,
            1,
            Answer::Value(page.clone()),
            0,
        );
        let o = &view.threads[&5];
        assert_eq!((o.unsure, view.unreadable), (unsure, unreadable), "{page}");
        let end = Held {
            run: "r".into(),
            events: vec![],
            uids: BTreeSet::new(),
            since: 0,
        };
        let s = store.lock().unwrap();
        assert_eq!(
            end.due(1, o.unsure, &s),
            !unsure,
            "{page}: told before HOLD_MS"
        );
        assert!(end.due(HOLD_MS, o.unsure, &s), "{page}: told at HOLD_MS");
    }
}

fn opened_for_test(copy: i64) -> Opened {
    Opened {
        copy,
        owner: KeyId([9; 32]),
        uid: "u".into(),
        after: None,
        w: Watched::default(),
        view: ThreadView::default(),
        missing: BTreeSet::new(),
        unsure: false,
        held: vec![],
        holds: BTreeSet::new(),
        out: vec![],
    }
}

/// A feed is pushed an empty item [`IDLE_MS`] after it last sent something, on the tick after, wherever that falls
/// among the other feeds' times: so a watcher served hears from it before it asks ([`KEEP_MS`]).
#[test]
fn a_feed_quiet_for_idle_ms_is_pushed_on_the_tick_after_whenever_it_last_sent() {
    let k = (KeyId([1; 32]), 1);
    let mut q = Quiet::default();
    q.sent(k, 10_001);
    let due = on_tick(10_001 + IDLE_MS);
    assert!(
        due + TICK_MS <= on_tick(10_001 + KEEP_MS),
        "pushed before its watcher asks"
    );
    assert_eq!(q.due(due - 1, [k].into_iter()), [], "not before");
    assert_eq!(q.due(due, [k].into_iter()), [k], "pushed at {due}");
    assert_eq!(
        q.next(due),
        Some(on_tick(due + IDLE_MS)),
        "and timed again from then"
    );
    q.sent(k, 100_000);
    assert_eq!(
        q.due(50_000, [k].into_iter()),
        [k],
        "a clock set back holds no feed silent"
    );
    q.sent(k, 100_000);
    assert_eq!(q.next(50_000), Some(50_000), "nor waits for it");
}

mod live;

/// The person makes the studio the host: the laptop's chat goes there over this channel, its save in several parts,
/// and runs there; the laptop's copy is retired.
#[test]
fn a_hosted_chat_moves_to_the_host_over_the_channel_in_parts() {
    use seq_peer::HostState;
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    for p in [&laptop, &studio] {
        p.peers
            .with_quiet(|m| {
                m.acknowledge(now_ms())?;
                m.set_device_host(Some(studio.key));
                Ok(())
            })
            .unwrap();
    }
    let mode = sequence_core::approval::Mode::Ask;
    laptop
        .peers
        .with(|m| {
            m.host_chat("c1", "Docs", None, &[], mode, None, now_ms())?;
            for i in 0..40 {
                let text = format!("note {i} for the shared doc");
                m.with_host("c1", |s, sink| s.local_text(&text, &[], sink, now_ms()))?
                    .map_err(|e| format!("{e:?}"))?;
            }
            Ok(())
        })
        .unwrap();
    let parts = (laptop.peers)
        .with_quiet(|m| m.host_move_parts("c1"))
        .unwrap();
    assert!(parts.len() > 1, "the save goes in parts: {}", parts.len());
    let here = start(&laptop);
    let _there = start(&studio);
    crate::peers::host_move::move_hosts(&laptop.peers, &mut |to, method, args| {
        here.call(to, method, args, WAIT)
    });
    let state = |p: &Pc| {
        p.peers
            .with_quiet(|m| Ok(m.hosted("c1").map(|s| (s.state().clone(), s.head()))))
            .unwrap()
    };
    let (moved, head) = state(&laptop).unwrap();
    assert_eq!(moved, HostState::Retired { host: studio.key });
    assert_eq!(state(&studio), Some((HostState::Active, head)));
}

/// The person runs a team on the laptop and hosts a chat in it there. The studio becomes the host: the chat goes there
/// over this channel with the team's chain, then the person's place in the team (and with it the team host) goes too,
/// the laptop handing the chain over, and from then on the studio changes the team and the laptop does not.
#[test]
fn a_team_chat_moves_to_the_host_over_the_channel_with_its_team() {
    use seq_peer::team::TeamRole;
    use seq_peer::HostState;
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    for p in [&laptop, &studio] {
        p.peers
            .with_quiet(|m| {
                m.acknowledge(now_ms())?;
                m.set_device_host(Some(studio.key));
                Ok(())
            })
            .unwrap();
    }
    let mode = sequence_core::approval::Mode::Ask;
    laptop
        .peers
        .with(|m| {
            m.team_create("acme", "Acme", now_ms())?;
            m.host_chat("c1", "Docs", None, &[], mode, Some("acme"), now_ms())?;
            for i in 0..40 {
                let text = format!("note {i} for the team");
                m.with_host("c1", |s, sink| s.local_text(&text, &[], sink, now_ms()))?
                    .map_err(|e| format!("{e:?}"))?;
            }
            Ok(())
        })
        .unwrap();
    let due = laptop.peers.with_quiet(|m| Ok(m.host_moves())).unwrap();
    assert_eq!(due, vec![("c1".to_string(), studio.key)]);
    let here = start(&laptop);
    let _there = start(&studio);
    crate::peers::host_move::move_hosts(&laptop.peers, &mut |to, method, args| {
        here.call(to, method, args, WAIT)
    });
    let state = |p: &Pc| {
        p.peers
            .with_quiet(|m| Ok(m.hosted("c1").map(|s| (s.state().clone(), s.head()))))
            .unwrap()
    };
    let (moved, head) = state(&laptop).unwrap();
    assert_eq!(moved, HostState::Retired { host: studio.key });
    assert_eq!(state(&studio), Some((HostState::Active, head)));
    // The studio holds the team and runs it, and its chat has the team as it stands; the laptop is out of it.
    let role = |p: &Pc| {
        p.peers
            .with_quiet(|m| Ok(m.team_view().map(|v| v["me"].clone())))
            .unwrap()
    };
    for _ in 0..500 {
        if role(&studio) == Some(json!("owner")) {
            break;
        }
        for p in [&laptop, &studio] {
            p.peers.with_quiet(|m| m.pump(now_ms())).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(role(&studio), Some(json!("owner")));
    assert_eq!(role(&laptop), None);
    let in_chat = (studio.peers)
        .with_quiet(|m| Ok(m.hosted("c1").unwrap().team_role(&studio.key)))
        .unwrap();
    assert_eq!(in_chat, Some(TeamRole::Owner));
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    assert!(
        laptop.peers.with(|m| m.team_op(&rename, now_ms())).is_err(),
        "the laptop no longer changes the team"
    );
    studio.peers.with(|m| m.team_op(&rename, now_ms())).unwrap();
    let name = (studio.peers)
        .with_quiet(|m| Ok(m.team_view().unwrap()["name"].clone()))
        .unwrap();
    assert_eq!(name, "Acme Inc");
}

/// Over the sealed env channel, `host_move_drop` is refused to a friend outside the circle and to another circle
/// computer that did not move the chat here, while the old host that took the move back drops the stale copy and
/// completes the move.
#[test]
fn a_stale_copy_drops_over_the_channel_only_for_the_old_host() {
    use crate::peers::host_move::{move_hosts, DROP};
    use seq_peer::HostState;
    let net = MemNetwork::new();
    let (laptop, studio, desk, bo) = (
        pc("Laptop", &net),
        pc("Studio", &net),
        pc("Desk", &net),
        pc("Bo", &net),
    );
    circle(&[&laptop, &studio, &desk]);
    befriend(&studio, &bo, "Bo");
    befriend(&bo, &studio, "Studio");
    for p in [&laptop, &studio, &desk] {
        p.peers
            .with_quiet(|m| {
                m.acknowledge(now_ms())?;
                m.set_device_host(Some(studio.key));
                Ok(())
            })
            .unwrap();
    }
    let mode = sequence_core::approval::Mode::Ask;
    laptop
        .peers
        .with(|m| m.host_chat("c1", "Docs", None, &[], mode, None, now_ms()))
        .unwrap();
    let here = start(&laptop);
    let _there = start(&studio);
    let desk_env = start(&desk);
    let bo_env = start(&bo);
    // Studio takes c1 up, but its done answer is lost; laptop takes the move back.
    move_hosts(
        &laptop.peers,
        &mut |to, method, args| match here.call(to, method, args, WAIT) {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            other => other,
        },
    );
    laptop.peers.with(|m| m.host_move_back("c1")).unwrap();
    let state = |p: &Pc| {
        p.peers
            .with_quiet(|m| Ok(m.hosted("c1").map(|s| s.state().clone())))
            .unwrap()
    };
    assert_eq!(state(&laptop), Some(HostState::Active));
    assert_eq!(state(&studio), Some(HostState::Active));
    // A friend outside the circle cannot drop the copy: dropped at the network gate, and forbidden at the channel gate
    // even if a hostile node claims studio in its own circle and studio's network lets its frames through.
    let bo_id = bo.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let mut claim = Circle::found(&bo_id, "Bo", 1);
    claim.add(&bo_id, studio.key, "Studio", 2).unwrap();
    bo.peers
        .with_quiet(|m| {
            assert!(m.social.set_circle(claim.entries()));
            m.net.restrict(seq_peer::env::CHANNEL, vec![studio.key]);
            Ok(())
        })
        .unwrap();
    let err = bo_env
        .call(
            studio.key,
            DROP,
            json!({ "chat": "c1" }),
            Duration::from_secs(1),
        )
        .unwrap_err();
    assert_eq!(err.code, "offline");
    studio
        .peers
        .with_quiet(|m| {
            m.net
                .restrict(seq_peer::env::CHANNEL, vec![laptop.key, desk.key, bo.key]);
            Ok(())
        })
        .unwrap();
    let err = bo_env
        .call(studio.key, DROP, json!({ "chat": "c1" }), WAIT)
        .unwrap_err();
    assert_eq!(err.code, "forbidden");
    assert_eq!(state(&studio), Some(HostState::Active));
    // Another circle computer that did not move the chat here cannot drop it either.
    let err = desk_env
        .call(studio.key, DROP, json!({ "chat": "c1" }), WAIT)
        .unwrap_err();
    assert_eq!(err.code, "already_hosted");
    assert_eq!(state(&studio), Some(HostState::Active));
    // The old host drops the stale copy and moves the chat to studio over the env channel.
    move_hosts(&laptop.peers, &mut |to, method, args| {
        here.call(to, method, args, WAIT)
    });
    assert_eq!(
        state(&laptop),
        Some(HostState::Retired { host: studio.key })
    );
    assert_eq!(state(&studio), Some(HostState::Active));
}

#[test]
fn connect_requires_both_admissions_and_transfers_a_thread_and_loopback_bytes() {
    use crate::peers::connect;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let _there = start(&b);
    let _here = start(&a);
    let api = api_of(&a);
    let key = b.key.to_hex();
    let id = {
        let store = a.store.lock().unwrap();
        let id = store.create_thread("project", "pilot", None).unwrap();
        store.add_message(id, "user", "text", "carry me").unwrap();
        store
            .add_message(id, "assistant", "text", "answer")
            .unwrap();
        store
            .add_text_events(id, &["streamed".into(), " x".repeat(70000)])
            .unwrap();
        id
    };
    assert!(connect::handoff(&api, &key, id).is_err());
    a.peers.connect.update(&[b.key]);
    assert!(connect::handoff(&api, &key, id).is_err());
    b.peers.connect.update(&[a.key]);
    let info = connect::info(&api, b.key).unwrap();
    assert_eq!(info["os"], std::env::consts::OS);
    assert!(info["rtt_ms"].is_u64() && info["providers"].is_array());
    let reply = connect::handoff(&api, &key, id).unwrap();
    let tid = reply["thread"].as_str().unwrap().parse::<i64>().unwrap();
    assert_eq!(
        b.store.lock().unwrap().messages(tid, 0, 10).unwrap()[1].body,
        "answer"
    );
    let rows = b.store.lock().unwrap().messages(tid, 0, 10).unwrap();
    assert!(rows
        .iter()
        .any(|m| m.role == "agent" && m.body.contains("streamed") && m.body.len() > 128 * 1024));
    assert_eq!(connect::handoff(&api, &key, id).unwrap(), reply);
    assert!(connect::port_forward(&api, &key, 80).is_err());
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = service.local_addr().unwrap().port();
    // A port the serving computer never announced as a preview is not reachable, though it listens: the forward is
    // refused with the reason, and a client that skips asking is refused at the stream itself.
    let why = connect::port_forward(&api, &key, port).unwrap_err();
    assert!(why.contains("not a preview"), "{why}");
    let env = a.peers.env().unwrap();
    let refused = env
        .call(b.key, "connect.open", json!({ "port": port }), WAIT)
        .unwrap_err();
    assert!(
        refused.message.contains("not a preview"),
        "{}",
        refused.message
    );
    service.set_nonblocking(true).unwrap();
    assert!(
        service.accept().is_err(),
        "the unannounced port was reached"
    );
    service.set_nonblocking(false).unwrap();
    announce(&b, port);
    let url = connect::port_forward(&api, &key, port).unwrap();
    let mut browser = TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
    browser.set_read_timeout(Some(WAIT)).unwrap();
    browser.write_all(b"ping").unwrap();
    let (mut server, _) = service.accept().unwrap();
    server.set_read_timeout(Some(WAIT)).unwrap();
    let mut buf = [0; 4];
    server.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"ping");
    server.write_all(b"pong").unwrap();
    browser.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"pong");
    b.peers.connect.update(&[]);
    assert!(connect::handoff(&api, &key, id).is_err());
    assert_eq!(browser.read(&mut buf).unwrap(), 0);
}

/// A thread on `pc` announces a dev server on `port`, as an agent's `App:` line does: the computer's preview list.
fn announce(pc: &Pc, port: u16) {
    let store = pc.store.lock().unwrap();
    let id = store.create_thread("app", "pilot", None).unwrap();
    store
        .set_kv(
            &crate::live::app_url_key(&store, id).unwrap(),
            &format!("http://localhost:{port}/"),
        )
        .unwrap();
}

#[test]
fn room_placement_without_a_copy_cannot_authorize_a_preview() {
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let key = b.key.to_hex();
    let id = {
        let db = a.store.lock().unwrap();
        let id = db.create_thread("Placed", "codex", None).unwrap();
        db.resolve_or_create_room(
            id,
            None,
            sequence_core::ids::RoomKind::CodeThread,
            Some(&key),
            None,
        )
        .unwrap();
        assert!(db.thread_owner(id).unwrap().is_none());
        id
    };
    let api = api_of(&a);
    let mesh = api.v2_mesh_threads(None).unwrap();
    let placed = mesh
        .projects
        .iter()
        .flat_map(|p| &p.threads)
        .find(|t| t.thread_id == id.to_string())
        .unwrap();
    assert!(!placed.this_machine);
    assert_eq!(placed.machine_key, key);
    assert_eq!(
        crate::peers::connect::thread_port_forward(
            &api,
            &key,
            4321,
            id,
            placed.preview_uid.as_deref().unwrap()
        )
        .unwrap_err(),
        crate::peers::thread_files::HOST_OFFLINE
    );
}

#[test]
fn replacing_a_thread_cannot_inherit_its_preview_port() {
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let here = start(&a);
    let _there = start(&b);
    a.peers.connect.update(&[b.key]);
    b.peers.connect.update(&[a.key]);
    here.call(b.key, "env_describe", json!({}), WAIT).unwrap();
    let service = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = service.local_addr().unwrap().port();
    let preview = |uid: &str| {
        here.call(
            b.key,
            "connect.preview",
            json!({"thread":uid,"thread_port":port}),
            WAIT,
        )
    };
    let make = |title| {
        let db = b.store.lock().unwrap();
        let id = db.create_thread(title, "codex", None).unwrap();
        db.add_message(id, "user", "text", "go").unwrap();
        (id, db.thread_uid(id).unwrap().unwrap())
    };
    let (old, uid) = make("Old");
    let announce = |id| {
        let db = b.store.lock().unwrap();
        db.set_kv(
            &crate::live::app_url_key(&db, id).unwrap(),
            &format!("http://localhost:{port}/"),
        )
        .unwrap();
    };
    announce(old);
    assert_eq!(preview(&uid).unwrap(), uid);
    assert!(b.store.lock().unwrap().discard_thread(old).unwrap());
    let (new, replacement) = make("New");
    assert_eq!(old, new);
    assert_ne!(uid, replacement);
    assert!(preview(&uid).is_err());
    assert!(
        preview(&replacement).is_err(),
        "new thread inherited the deleted thread's preview"
    );
    // An upgrade can leave a numeric announcement from before the deletion.
    b.store
        .lock()
        .unwrap()
        .set_kv(
            &format!("thread.app_url.{new}"),
            &format!("http://localhost:{port}/"),
        )
        .unwrap();
    assert!(preview(&replacement).is_err());
    announce(new);
    assert_eq!(preview(&replacement).unwrap(), replacement);
}

#[test]
fn cached_thread_preview_cannot_dial_a_legacy_host_after_reconnect() {
    use crate::peers::{connect, thread_files};
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};

    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let copy = studio_thread_copied(&a, &b);
    let here = start(&a);
    let there = start(&b);
    a.peers.connect.update(&[b.key]);
    b.peers.connect.update(&[a.key]);
    here.call(b.key, "env_describe", json!({}), WAIT).unwrap();
    let api = api_of(&a);
    let host = thread_files::host_of(&api, copy).unwrap().unwrap();
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    service.set_nonblocking(true).unwrap();
    let port = service.local_addr().unwrap().port();
    let set_port = |port| {
        let db = b.store.lock().unwrap();
        let id = db.thread_with_uid(&host.uid).unwrap().unwrap();
        db.set_kv(
            &crate::live::app_url_key(&db, id).unwrap(),
            &format!("http://localhost:{port}/"),
        )
        .unwrap();
    };
    set_port(port);
    let key = b.key.to_hex();
    assert!(connect::thread_port_forward(&api, &key, port, copy, "previous-thread").is_err());
    let url = connect::thread_port_forward(&api, &key, port, copy, &host.uid).unwrap();
    let browser = |url: &str| {
        let tcp = TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        tcp
    };
    let serves = |url: &str| {
        let mut client = browser(url);
        let start = std::time::Instant::now();
        let mut server = loop {
            match service.accept() {
                Ok((tcp, _)) => break tcp,
                Err(e) if e.kind() == ErrorKind::WouldBlock && start.elapsed() < WAIT => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("preview did not dial: {e}"),
            }
        };
        server.write_all(b"x").unwrap();
        let mut byte = [0];
        client.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"x");
    };
    serves(&url);
    // Even a still-admitted peer cannot serve a dropped copy.
    assert_eq!(
        a.store
            .lock()
            .unwrap()
            .drop_thread_owners(|_| false)
            .unwrap(),
        1
    );
    assert!(connect::thread_port_forward(&api, &key, port, copy, &host.uid).is_err());
    assert_eq!(browser(&url).read(&mut [0]).unwrap(), 0);
    assert_eq!(service.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(
        a.store
            .lock()
            .unwrap()
            .drop_thread_owners(|_| true)
            .unwrap(),
        1
    );
    net.cut(a.key, b.key);
    assert!(!thread_files::online(&api, &host));
    set_port(port - 1);
    announce(&b, port);
    there.old.store(true, SeqCst);
    assert!(net.mend(a.key, b.key));
    here.call(b.key, "env_describe", json!({}), WAIT).unwrap();
    // The old receiver really does dial this other thread's port despite the supplied uid.
    let id = here
        .call(
            b.key,
            "connect.open",
            json!({"thread":host.uid,"port":port}),
            WAIT,
        )
        .unwrap();
    drop(service.accept().unwrap());
    here.call(b.key, "connect.close", json!({"id":id}), WAIT)
        .unwrap();
    assert!(connect::thread_port_forward(&api, &key, port, copy, &host.uid).is_err());
    let before = there.served.load(SeqCst);
    let mut cached = browser(&url);
    let closed = cached.read(&mut [0]);
    assert_eq!(
        service.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock,
        "cached URL dialed another thread"
    );
    assert_eq!(closed.unwrap(), 0);
    assert!(there.served.load(SeqCst) > before);
    serves(&connect::port_forward(&api, &key, port).unwrap());
}

/// An idle preview stream asks the other computer less and less often, down to about once a second, and the first
/// bytes either way bring it back to full speed.
#[test]
fn an_idle_preview_stream_backs_off_and_wakes_on_data() {
    use crate::peers::connect;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let _there = start(&b);
    let _here = start(&a);
    a.peers.connect.update(&[b.key]);
    b.peers.connect.update(&[a.key]);
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = service.local_addr().unwrap().port();
    announce(&b, port);
    let url = connect::port_forward(&api_of(&a), &b.key.to_hex(), port).unwrap();
    let mut browser = TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
    browser.set_read_timeout(Some(WAIT)).unwrap();
    browser.write_all(b"ping").unwrap();
    let (mut server, _) = service.accept().unwrap();
    server.set_read_timeout(Some(WAIT)).unwrap();
    let mut buf = [0; 4];
    server.read_exact(&mut buf).unwrap();
    let before = b.peers.connect.io_answered();
    std::thread::sleep(Duration::from_secs(2)); // wait: the forward polls a real idle socket on its own clock
    let idle = b.peers.connect.io_answered() - before;
    assert!(idle <= 8, "an idle stream asked {idle} times in 2 s");
    let sent = Instant::now();
    server.write_all(b"pong").unwrap();
    browser.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"pong");
    assert!(
        sent.elapsed() < Duration::from_millis(1500),
        "{:?}",
        sent.elapsed()
    );
    let sent = Instant::now();
    browser.write_all(b"more").unwrap();
    server.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"more");
    assert!(
        sent.elapsed() < Duration::from_millis(500),
        "{:?}",
        sent.elapsed()
    );
}

/// The desktop answers calls in parallel: two threads handed from one computer to another at once both arrive.
#[test]
fn two_handoffs_from_one_computer_at_once_both_arrive() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let _there = start(&b);
    let _here = start(&a);
    a.peers.connect.update(&[b.key]);
    b.peers.connect.update(&[a.key]);
    const PART: usize = 128 * 1024;
    let snapshot = |title: &str| {
        let lines = json!([["user", "x".repeat(PART)]]);
        serde_json::to_vec(&json!({"source":1,"title":title,"agent":"pilot","lines":lines}))
            .unwrap()
    };
    let take = |data: &[u8], i: usize| {
        let end = ((i + 1) * PART).min(data.len());
        let part = json!({"hash":seq_peer::id::sha256_hex(&[data]),"offset":i * PART,
            "bytes":STANDARD.encode(&data[i * PART..end]),"last":end == data.len()});
        let env = a.peers.env().unwrap();
        env.call(b.key, "connect.take", part, seq_peer::env::TIMEOUT)
            .map_err(|r| r.message)
    };
    let (one, two) = (snapshot("one"), snapshot("two"));
    take(&one, 0).unwrap();
    take(&two, 0).unwrap();
    let first = take(&one, 1).unwrap();
    let second = take(&two, 1).unwrap();
    let titles = [&first, &second].map(|r| {
        let id = r["thread"].as_str().unwrap().parse::<i64>().unwrap();
        b.store.lock().unwrap().thread(id).unwrap().unwrap().title
    });
    assert_eq!(titles, ["one", "two"]);
}

#[test]
fn connect_job_is_picked_up_from_mail_with_a_resumable_receipt() {
    use crate::peers::mailbox::MemPost;
    use sequence_core::jobs::{Job, State};
    let net = MemNetwork::new();
    let post = MemPost::default();
    let a = pc("sender", &net);
    let b = pc("worker", &net);
    circle(&[&a, &b]);
    let git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut command);
        let o = command
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&b.app)
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{:?}", o.stderr);
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    };
    git(&["init", "-q"]);
    git(&["add", "README.md"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    ]);

    let now = now_ms();
    for (p, other, url) in [(&a, &b, "https://a.example"), (&b, &a, "https://b.example")] {
        p.peers
            .with(|m| {
                m.set_mailboxes(Box::new(post.client()));
                m.set_mailbox(Some(url), now)?;
                assert!(m.social.link_device(seq_peer::social::DeviceLink {
                    key: other.key,
                    name: "Linked".into(),
                    since: now,
                    host: false,
                    kind: Default::default(),
                    expires_at: None
                }));
                m.sync_links();
                m.choose_device_folder(p.app.clone(), now)?;
                for _ in 0..5 {
                    m.pump(now)?;
                }
                Ok(())
            })
            .unwrap();
    }
    for _ in 0..20 {
        for p in [&a, &b] {
            p.peers.with(|m| m.pump(now)).unwrap();
        }
    }
    assert_eq!(
        a.peers
            .with(|m| Ok(m.mail.addrs.get(&b.key).cloned()))
            .unwrap()
            .as_deref(),
        Some("https://b.example")
    );
    net.cut(a.key, b.key);
    let repo = b
        .peers
        .with(|m| Ok(m.capabilities(a.key, false).shared_repos[0].clone()))
        .unwrap();
    let job = Job {
        repo,
        revision: git(&["rev-parse", "HEAD"]),
        idempotency_key: "pickup".into(),
        expires_ms: now + 60000,
        check_argv: vec!["git".into(), "status".into()],
    };
    let id = a
        .peers
        .with(|m| {
            let id = m.dispatch_job(b.key, job.clone())?;
            assert_eq!(id, m.dispatch_job(b.key, job.clone())?);
            let mut bad = job.clone();
            bad.repo = "0".repeat(64);
            assert!(m.dispatch_job(b.key, bad).is_err());
            m.pump(now)?;
            Ok(id)
        })
        .unwrap();
    assert_eq!(post.kept("https://b.example", &b.key), 1);
    let until = std::time::Instant::now() + WAIT;
    loop {
        b.peers.with(|m| m.pump(now_ms() + 100)).unwrap();
        if b.peers
            .with(
                |m| Ok(m.job_events(&id, 0).unwrap_or_default().last() == Some(&State::Completed)),
            )
            .unwrap()
        {
            break;
        }
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    a.peers
        .with(|m| {
            for _ in 0..8 {
                m.pump(now + 200)?;
            }
            assert_eq!(
                m.job_events(&id, 2)?,
                [State::Running, State::Verifying, State::Completed]
            );
            assert!(m.job_events(&id, 5)?.is_empty());
            assert!(m.job_events(&id, 6).is_err());
            assert!(!m.job_review(&id)?.what_passed.is_empty());
            Ok(())
        })
        .unwrap();
    assert_eq!(
        git(&["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        2
    );
    net.mend(a.key, b.key);
    let mut checked = job.clone();
    checked.check_argv = ["git", "ls-files", "--error-unmatch", "private-specimen"]
        .map(String::from)
        .to_vec();
    assert!(a
        .peers
        .with(|m| m.dispatch_job(b.key, checked.clone()))
        .is_err());
    checked.idempotency_key = "bad-check".into();
    let failed = a.peers.with(|m| m.dispatch_job(b.key, checked)).unwrap();
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        for p in [&a, &b] {
            p.peers.with(|m| m.pump(now_ms())).unwrap();
        }
        if a.peers
            .with(|m| Ok(m.job_events(&failed, 0)?.last().unwrap().terminal()))
            .unwrap()
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    for p in [&a, &b] {
        p.peers
            .with(|m| {
                assert_eq!(m.job_events(&failed, 4)?, [State::Failed]);
                let review = m.job_review(&failed)?;
                assert!(review.needs_decision);
                assert!(review.next_action.contains("exit 1"));
                assert!(!json!(review).to_string().contains("private-specimen"));
                Ok(())
            })
            .unwrap();
    }
    let h = start(&a);
    start(&b);
    let mut samples = [vec![], vec![]];
    for n in 0..41 {
        for i in [n % 2, 1 - n % 2] {
            let after = i * 4;
            let t = std::time::Instant::now();
            let reply = h
                .call(b.key, "job_events", json!({"id":id,"after":after}), WAIT)
                .unwrap();
            let elapsed = t.elapsed().as_micros();
            let events = reply["events"].as_array().unwrap();
            assert_eq!(events.len(), 5 - after);
            assert_eq!(events.last().unwrap(), "completed");
            if n > 0 {
                samples[i].push((elapsed, crate::json_to_vec(&reply).unwrap().len()));
            }
        }
    }
    for (i, mut times) in samples.into_iter().enumerate() {
        times.sort();
        println!(
            "reconnect cursor={} median={} us reply={} bytes",
            4 * i,
            (times[19].0 + times[20].0) / 2,
            times[19].1
        );
    }
}

/// One job, two machines and arbitrary copies of every prefix sent. Exhaust to a fixed point.
#[test]
fn connect_job_exhaustive() {
    use sequence_core::jobs::{History, State::*};
    use std::collections::HashSet;
    #[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
    struct Model {
        asleep: bool,
        mail: u8,
        worker: Option<History>,
        claimed: bool,
        effects: u8,
        with_check: bool,
        checks: u8,
        sender: History,
        consumed: Vec<sequence_core::jobs::State>,
    }
    let mut start = Model::default();
    start.sender.advance(Dispatched);
    let checked = Model {
        with_check: true,
        ..start.clone()
    };
    let mut seen = HashSet::from([start.clone(), checked.clone()]);
    let mut queue = VecDeque::from([start, checked]);
    let mut edges = 0;
    let mut resumes = 0;
    while let Some(m) = queue.pop_front() {
        let mut edge = |n: Model| {
            edges += 1;
            assert!(n.effects <= 1);
            assert!(n.checks <= n.effects);
            if n.sender.state() == Completed {
                assert_eq!(n.checks, u8::from(n.with_check));
            }
            if let Some(h) = &m.worker {
                if h.state().terminal() {
                    assert_eq!(n.worker, m.worker);
                }
            }
            assert!(n.sender.events().starts_with(&m.consumed));
            if m.sender.state().terminal() {
                assert_eq!(m.sender, n.sender);
            }
            if let Some(h) = &n.worker {
                // A successful reconnect from every reachable cursor reconstructs the exact journal.
                resumes += 1;
                let mut resumed = n.sender.clone();
                resumed.merge(h);
                let mut read = n.consumed.clone();
                read.extend_from_slice(resumed.after(read.len()).unwrap());
                assert_eq!(read, h.events());
                assert!(resumed.after(read.len()).unwrap().is_empty());
            }
            if seen.insert(n.clone()) {
                queue.push_back(n);
            }
        };
        for packet in [1, 2] {
            let mut n = m.clone();
            n.mail |= packet;
            edge(n);
            let mut n = m.clone();
            n.mail &= !packet;
            edge(n);
            if !m.asleep && m.mail & packet != 0 {
                let mut n = m.clone();
                let h = n.worker.get_or_insert_with(|| m.sender.clone());
                if packet == 2 {
                    h.advance(Cancelled);
                }
                edge(n);
            }
        }
        let mut n = m.clone();
        n.asleep = !m.asleep;
        edge(n);
        // Crash on either side of the effect. The durable claim survives,
        // but the in-process permission to start Git is gone.
        let mut n = m.clone();
        n.claimed = false;
        if let Some(h) = &mut n.worker {
            h.recover();
        }
        edge(n);
        for cursor in m.consumed.len()..=m.sender.events().len() {
            let mut n = m.clone();
            n.consumed
                .extend_from_slice(&m.sender.events()[m.consumed.len()..cursor]);
            edge(n);
        }
        if let Some(h) = &m.worker {
            let mut prefix = History::default();
            for &event in h.events().iter().skip(1) {
                prefix.advance(event);
                let mut n = m.clone();
                n.sender.merge(&prefix);
                edge(n);
            }
            if !m.asleep {
                if m.claimed {
                    let mut n = m.clone();
                    n.effects += 1;
                    n.claimed = false;
                    edge(n);
                }
                if m.with_check && h.state() == Verifying && m.checks == 0 {
                    let mut n = m.clone();
                    n.checks += 1;
                    edge(n);
                }
                for event in [Running, Verifying, Completed, Failed, Blocked, Cancelled] {
                    if event == Completed && m.with_check && m.checks == 0 {
                        continue;
                    }
                    if m.claimed && event == Verifying {
                        continue;
                    }
                    let mut n = m.clone();
                    if n.worker.as_mut().unwrap().advance(event) {
                        n.claimed = event == Running;
                    }
                    edge(n);
                }
            }
        }
    }
    assert!(seen
        .iter()
        .any(|m| m.sender.state() == Completed && m.consumed.len() == 5 && m.effects == 1));
    assert!(seen
        .iter()
        .any(|m| m.sender.state() == Cancelled && m.effects == 0));
    for outcome in [Completed, Failed, Blocked] {
        assert!(seen
            .iter()
            .any(|m| m.checks == 1 && m.sender.state() == outcome));
    }
    println!(
        "connect fixed point: {} states, {edges} edges, {resumes} resumes",
        seen.len()
    );
}

#[test]
fn connect_job_direct_cancel_expiry_and_review() {
    use sequence_core::jobs::{Job, State};
    let net = MemNetwork::new();
    let a = pc("sender", &net);
    let b = pc("worker", &net);
    circle(&[&a, &b]);
    b.peers
        .with(|m| {
            m.choose_device_folder(b.app.clone(), now_ms())?;
            m.set_device_agents(vec![("fake".into(), "Fake".into(), "fake".into())]);
            Ok(())
        })
        .unwrap();
    let h = start(&a);
    start(&b);
    let card = h.call(b.key, "capabilities", json!({}), WAIT).unwrap();
    assert_eq!(card["installed_clis"], json!(["fake"]));
    assert_eq!(card["transport_rung"], "lan");
    let api = api_of(&a);
    let job = Job {
        repo: card["shared_repos"][0].as_str().unwrap().into(),
        revision: "0".repeat(40),
        idempotency_key: "expired".into(),
        expires_ms: 1,
        check_argv: vec![],
    };
    let expired = api.dispatch_job(&b.key.to_hex(), job.clone()).unwrap();
    let cancelled = api
        .dispatch_job(
            &b.key.to_hex(),
            Job {
                idempotency_key: "cancel".into(),
                ..job
            },
        )
        .unwrap();
    api.cancel_job(&cancelled).unwrap();
    for i in 0..15 {
        for p in [&a, &b] {
            p.peers.with(|m| m.pump(now_ms() + i * 16000)).unwrap();
        }
        if api.job_events(&expired, 2).unwrap() == [State::Blocked]
            && api.job_events(&cancelled, 2).unwrap() == [State::Cancelled]
        {
            break;
        }
    }
    assert_eq!(api.job_events(&cancelled, 2).unwrap(), [State::Cancelled]);
    let review = h
        .call(b.key, "job_review", json!({"id":expired}), WAIT)
        .unwrap();
    assert_eq!(review["needs_decision"], true);
    assert_eq!(review, json!(api.job_review(&expired).unwrap()));
    assert_eq!(
        h.call(b.key, "job_events", json!({"id":expired,"after":2}), WAIT)
            .unwrap(),
        json!({"events":["blocked"],"cursor":3})
    );

    let target = b.key.to_hex();
    let live = api.device_capabilities(&target).unwrap();
    assert_eq!(live.installed_clis, ["fake"]);
    net.cut(a.key, b.key);
    let cached = api.device_capabilities(&target).unwrap();
    assert_eq!(cached.shared_repos, live.shared_repos);
    assert_eq!(cached.online_state, "offline");
    assert_eq!(
        api.env_call(&target, "capabilities", json!({})).unwrap(),
        json!(cached)
    );
    assert_eq!(cached.transport_rung, seq_peer::env::TransportRung::Mailbox);
}

/// Test connection (`connect.ping`) always comes back within its wait, as a report and never an error: the path and
/// round trip with the agent CLIs that computer runs, or what is wrong and what the person can do about it.
#[test]
fn test_connection_reports_the_path_round_trip_and_clis_or_what_to_do() {
    use crate::peers::connect::{self, PING_WAIT};
    use seq_peer::env::TransportRung;
    use std::time::Instant;
    let net = MemNetwork::new();
    let (air, studio, tower) = (pc("Air", &net), pc("Studio", &net), pc("Tower", &net));
    circle(&[&air, &studio, &tower]);
    let api = api_of(&air);
    let down = |p: &connect::Ping, problem: &str, hint: &str| {
        assert!(!p.reachable, "{p:?}");
        assert!(p.rtt_ms.is_none() && p.providers.is_empty(), "{p:?}");
        assert!(
            p.problem.as_deref().is_some_and(|s| s.contains(problem)),
            "{p:?}"
        );
        assert!(p.hint.as_deref().is_some_and(|s| s.contains(hint)), "{p:?}");
    };
    // Before admission or a running channel, nothing about the link is told: not even whether one is live.
    let hidden = |p: &connect::Ping| serde_json::to_value(p).unwrap()["transport"].is_null();
    // This computer has not admitted Studio for Connect.
    let p = connect::ping(&api, studio.key, "Studio", PING_WAIT);
    down(&p, "Studio is not admitted", "Machines");
    assert!(hidden(&p), "{p:?}");
    air.peers.connect.update(&[studio.key, tower.key]);
    // Admitted, but this computer's channel to its others is not running yet.
    let p = connect::ping(&api, studio.key, "Studio", PING_WAIT);
    down(&p, super::NOT_READY, "test again");
    assert!(hidden(&p), "{p:?}");
    let _here = start(&air);
    let _there = start(&studio);
    // Studio runs, but has not admitted this computer: its own refusal, and where to fix it.
    let p = connect::ping(&api, studio.key, "Studio", PING_WAIT);
    down(&p, "Studio refused", "On Studio");
    assert!(hidden(&p), "{p:?}");
    studio.peers.connect.update(&[air.key]);
    // Reachable with no agent CLI: it answers, but cannot run a thread, and says so.
    let p = connect::ping(&api, studio.key, "Studio", PING_WAIT);
    assert!(p.reachable, "{p:?}");
    assert_eq!(p.transport, Some(TransportRung::Lan));
    assert!(
        p.rtt_ms.is_some() && p.os.as_deref() == Some(std::env::consts::OS),
        "{p:?}"
    );
    assert!(
        p.problem
            .as_deref()
            .is_some_and(|s| s.contains("no agent CLI")),
        "{p:?}"
    );
    assert!(
        p.hint.as_deref().is_some_and(|s| s.contains("Install")),
        "{p:?}"
    );
    studio
        .peers
        .with_quiet(|m| {
            m.set_device_agents(vec![(
                "claude".into(),
                "Claude Code".into(),
                "claude".into(),
            )]);
            Ok(())
        })
        .unwrap();
    let p = connect::ping(&api, studio.key, "Studio", PING_WAIT);
    assert!(
        p.reachable && p.problem.is_none() && p.hint.is_none(),
        "{p:?}"
    );
    assert_eq!(p.providers, ["claude"]);
    // Tower is linked but its Nova never answers: the report comes back once the wait is over, not later.
    let t = Instant::now();
    let p = connect::ping(&api, tower.key, "Tower", PING_WAIT);
    assert!(
        t.elapsed() < PING_WAIT + Duration::from_secs(2),
        "{:?}",
        t.elapsed()
    );
    down(&p, "did not answer", "restart Nova");
    assert_eq!(p.transport, Some(TransportRung::Lan));
    // The report is what the desktop reads: the path in the words of a capability card.
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["transport"], "lan");
    assert_eq!(v["reachable"], false);
}

/// A computer whose admission ends while Test connection waits on it gets no diagnostics: the report says it is not
/// admitted, with no path, whatever the wait brought back.
#[test]
fn a_computer_revoked_while_its_ping_waits_gets_no_diagnostics() {
    use crate::peers::connect::{self, PING_WAIT};
    let net = MemNetwork::new();
    let (air, tower) = (pc("Air", &net), pc("Tower", &net));
    circle(&[&air, &tower]);
    let api = api_of(&air);
    air.peers.connect.update(&[tower.key]);
    let _here = start(&air);
    // Tower never answers, so the ping is still waiting when this computer revokes it.
    let peers = air.peers.clone();
    let revoke = std::thread::spawn(move || {
        // wait: revokes the peer mid-ping while the 3s ping wait is in flight
        std::thread::sleep(Duration::from_millis(300));
        peers.connect.update(&[]);
    });
    let p = connect::ping(&api, tower.key, "Tower", PING_WAIT);
    revoke.join().unwrap();
    assert!(!p.reachable, "{p:?}");
    assert!(
        p.problem.as_deref() == Some("Tower is not admitted on this computer."),
        "{p:?}"
    );
    assert!(
        serde_json::to_value(&p).unwrap()["transport"].is_null(),
        "{p:?}"
    );
}

/// A thread the studio runs, with a picture, a page, a secret and an HTML artifact, copied to the laptop by the device
/// sync: the laptop's id of the copy.
fn studio_thread_copied(laptop: &Pc, studio: &Pc) -> i64 {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    std::fs::create_dir_all(studio.app.join("shots")).unwrap();
    std::fs::write(studio.app.join("shots").join("home.png"), PNG).unwrap();
    std::fs::write(studio.app.join("index.html"), "<h1>Hello</h1>").unwrap();
    std::fs::write(studio.app.join("fake.png"), "<script>alert(1)</script>").unwrap();
    std::fs::write(studio.elsewhere.join("plans.png"), PNG).unwrap();
    let device = {
        let mut st = studio.store.lock().unwrap();
        st.set_auto_thread_backfill(true);
        let t =
            (st.create_thread_as("Site", "claude", None, "chat", Some(&s(&studio.app)))).unwrap();
        st.add_message(t, "user", "text", "Make a page").unwrap();
        st.add_artifact(
            t,
            "index.html",
            "Index",
            "index.html",
            "html",
            "html",
            "<h1>Artifact</h1>",
        )
        .unwrap();
        st.mem_device().unwrap()
    };
    let ops = studio
        .store
        .lock()
        .unwrap()
        .mem_ops_since(&device, 0)
        .unwrap();
    let lt = laptop.store.lock().unwrap();
    assert!(lt.mem_apply(&ops).unwrap() > 0);
    let key = studio.key.to_hex();
    lt.key_thread_owners(|d| (d == device).then(|| key.clone()))
        .unwrap();
    (lt.threads().unwrap().into_iter())
        .find(|t| t.title == "Site")
        .expect("the studio's thread is copied here")
        .id
}

#[test]
fn linked_dev_actions_require_admission_and_a_reporting_host() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let copy = studio_thread_copied(&laptop, &studio);
    let _there = start(&studio);
    let here = start(&laptop);
    let api = api_of(&laptop);
    let host = crate::peers::thread_files::host_of(&api, copy)
        .unwrap()
        .unwrap();
    laptop.peers.connect.update(&[studio.key]);
    let read = || {
        here.call(
            studio.key,
            "connect.thread_dev_actions",
            json!({"thread":host.uid}),
            WAIT,
        )
    };
    assert!(read().unwrap_err().message.contains("admitted"));
    studio.peers.connect.update(&[laptop.key]);
    // A headless owner has no desktop action registry. Unknown must not look idle.
    assert_eq!(read().unwrap(), Value::Null);
    crate::peers::connect::report_dev_actions(&studio.peers, |_| Some(2));
    let count = |key: &str, path: &str| {
        crate::peers::thread_files::owner_dev_actions(&api, copy, key, path)
    };
    let key = studio.key.to_hex();
    assert_eq!(
        read().unwrap(),
        json!({"folder":s(&studio.app),"running":2})
    );
    assert_eq!(count(&key, &s(&studio.app)), Some(2));
    assert_eq!(count(&key, &s(&laptop.app)), None);
    assert_eq!(count(&laptop.key.to_hex(), &s(&studio.app)), None);
    studio.peers.connect.update(&[]);
    assert_eq!(count(&key, &s(&studio.app)), None);
    studio.peers.connect.update(&[laptop.key]);
    laptop.peers.connect.update(&[]);
    assert_eq!(count(&key, &s(&studio.app)), None);
}

/// A copy's picker reads the owner's catalog: only what the owner offers (and the thread's own agent), each model with its
/// efforts and recommendation, the seat the owner runs the thread on, and nothing about how the CLI starts.
#[test]
fn linked_model_catalog_needs_admission_and_names_the_owners_seat() {
    use sequence_core::context_handoff::{Seat, Side};
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let copy = studio_thread_copied(&laptop, &studio);
    let side = Side {
        agent: "claude".into(),
        model: "opus".into(),
        effort: Some("high".into()),
    };
    let uid = {
        let st = studio.store.lock().unwrap();
        let t = (st.threads().unwrap().into_iter())
            .find(|t| t.title == "Site")
            .unwrap()
            .id;
        let msg = st.add_message(t, "user", "text", "Again").unwrap();
        let seat = Seat {
            agent: "claude".into(),
            account: "home".into(),
        };
        st.handoff_begin(t, &seat, &side, msg).unwrap();
        st.thread_uid(t).unwrap().unwrap()
    };
    (studio.peers)
        .with(|m| {
            m.set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
            Ok(())
        })
        .unwrap();
    let _there = start(&studio);
    let here = start(&laptop);
    let api = api_of(&laptop);
    let key = studio.key.to_hex();
    let read = || crate::peers::thread_files::owner_models(&api, copy, &key);
    laptop.peers.connect.update(&[studio.key]);
    assert_eq!(read(), None, "the owner has not admitted this computer");
    studio.peers.connect.update(&[laptop.key]);
    let got = read().expect("the owner reports its catalog");
    assert_eq!(got.current, Some(side));
    let ids: Vec<_> = got.providers.iter().map(|p| p.id.as_str()).collect();
    // The ledger still says Claude, but this host now offers only Codex.
    assert_eq!(ids, ["codex"]);
    let reg = crate::Api::list_models();
    for p in &got.providers {
        assert_eq!(p.models, reg.provider(&p.id).unwrap().models, "{}", p.id);
    }
    assert!(got.providers[0]
        .models
        .iter()
        .any(|m| !m.efforts.is_empty()));
    assert_eq!(got.effort_labels, reg.effort_labels);
    let machine = here
        .call(studio.key, "connect.models", json!({}), WAIT)
        .unwrap();
    assert_eq!(machine["providers"], json!(got.providers));
    assert!(machine["current"].is_null());
    let wire = here
        .call(
            studio.key,
            "connect.thread_models",
            json!({"thread":uid}),
            WAIT,
        )
        .unwrap();
    for p in wire["providers"].as_array().unwrap() {
        for private in [
            "bin",
            "acp",
            "login",
            "model_args",
            "effort_args",
            "version",
            "plan",
        ] {
            assert!(p.get(private).is_none(), "{private} crossed");
        }
    }
    {
        let st = studio.store.lock().unwrap();
        let t = sequence_core::envapi::thread::owned(&st, &uid).unwrap();
        let ws = st.create_workspace("Studio", "me").unwrap().id;
        st.set_thread_workspace(t, &ws).unwrap();
        st.set_workspace_policy(
            &ws,
            "me",
            &sequence_core::workspace_policy::WorkspacePolicy::closed(),
        )
        .unwrap();
    }
    assert!(read().unwrap().providers.is_empty(), "workspace bars Codex");
    let wrong = laptop.key.to_hex();
    assert_eq!(
        crate::peers::thread_files::owner_models(&api, copy, &wrong),
        None
    );
    studio.peers.connect.update(&[]);
    assert_eq!(read(), None);
}

#[test]
fn linked_file_reads_wait_for_the_owner_even_after_the_writers_key_arrives() {
    use crate::peers::thread_files::{self as files, HOST_OFFLINE, NOT_LOCAL};
    let net = MemNetwork::new();
    let (laptop, studio, writer) = (pc("Laptop", &net), pc("Studio", &net), pc("Writer", &net));
    circle(&[&laptop, &studio, &writer]);
    let theirs = studio_thread_copied(&writer, &studio);
    let (uid, device, replies) = {
        let w = writer.store.lock().unwrap();
        w.add_message(theirs, "user", "text", "Review the page")
            .unwrap();
        let device = w.mem_device().unwrap();
        let replies = w.mem_ops_since(&device, 0).unwrap();
        (w.thread_uid(theirs).unwrap().unwrap(), device, replies)
    };
    let copy = {
        let l = laptop.store.lock().unwrap();
        assert!(l.mem_apply(&replies).unwrap() > 0);
        let id = l.thread_with_uid(&uid).unwrap().unwrap();
        for _ in 0..2 {
            l.key_thread_owners(|d| (d == device).then(|| writer.key.to_hex()))
                .unwrap();
        }
        let owner = l.thread_owner(id).unwrap().unwrap();
        assert!(!owner.confirmed);
        assert_eq!(owner.key, Some(writer.key.to_hex()));
        assert_eq!(files::local_folder(&l, id).unwrap_err(), NOT_LOCAL);
        id
    };
    let here = start(&laptop);
    let there = start(&studio);
    let other = start(&writer);
    laptop.peers.connect.update(&[writer.key, studio.key]);
    for p in [&writer, &studio] {
        p.peers.connect.update(&[laptop.key]);
        here.call(p.key, "env_describe", json!({}), WAIT).unwrap();
    }
    let api = api_of(&laptop);
    let preview_key = || {
        api.v2_mesh_threads(None)
            .unwrap()
            .projects
            .into_iter()
            .flat_map(|p| p.threads)
            .find(|t| t.thread_id == copy.to_string())
            .unwrap()
            .machine_key
    };
    assert_ne!(preview_key(), writer.key.to_hex());
    assert!(preview_key().is_empty());
    let service = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = service.local_addr().unwrap().port();
    let preview = |id, key: KeyId| {
        crate::peers::connect::thread_port_forward(&api, &key.to_hex(), port, id, &uid)
    };
    announce(&writer, port);
    // A refusal at the receiving end would still disclose the thread id to the writer.
    let before = other.served.load(SeqCst);
    assert_eq!(before, 1);
    assert!(preview(copy, writer.key).is_err());
    assert!(preview(copy, studio.key).is_err());
    assert_eq!(files::owner_folder(&api, copy, &writer.key.to_hex()), None);
    assert_eq!(
        files::owner_dev_actions(&api, copy, &writer.key.to_hex(), &s(&studio.app)),
        None
    );
    assert_eq!(other.served.load(SeqCst), before);
    assert_eq!(files::host_of(&api, copy).unwrap_err(), HOST_OFFLINE);

    let (home, first) = {
        let st = studio.store.lock().unwrap();
        let home = st.mem_device().unwrap();
        let first = st.mem_ops_since(&home, 0).unwrap();
        (home, first)
    };
    {
        let l = laptop.store.lock().unwrap();
        assert!(l.mem_apply(&first).unwrap() > 0);
        l.key_thread_owners(|d| (d == home).then(|| studio.key.to_hex()))
            .unwrap();
        assert_eq!(l.thread_with_uid(&uid).unwrap(), Some(copy));
    }
    let host = files::host_of(&api, copy).unwrap().unwrap();
    assert_eq!(host.key, studio.key);
    assert_eq!(preview_key(), studio.key.to_hex());
    assert!(preview(copy, writer.key).is_err());
    assert!(preview(i64::MAX, writer.key).is_err());
    // A different thread announced this port. Its machine listener must not authorize this copy.
    announce(&studio, port);
    let machine = crate::peers::connect::port_forward(&api, &studio.key.to_hex(), port).unwrap();
    assert!(preview(copy, studio.key).is_err());
    let set_preview = |port| {
        let st = studio.store.lock().unwrap();
        let id = st.thread_with_uid(&uid).unwrap().unwrap();
        st.set_kv(
            &crate::live::app_url_key(&st, id).unwrap(),
            &format!("http://localhost:{port}/"),
        )
        .unwrap();
    };
    set_preview(port);
    let url = preview(copy, studio.key).unwrap();
    assert_ne!(url, machine);
    assert_eq!(preview(copy, studio.key).unwrap(), url);
    // A cached listener must also send the thread on connect.open.
    set_preview(port - 1);
    let mut browser = std::net::TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
    browser.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(std::io::Read::read(&mut browser, &mut [0]).unwrap(), 0);
    service.set_nonblocking(true).unwrap();
    assert!(service.accept().is_err());
    assert!(preview(copy, studio.key).is_err());
    assert!(here
        .call(
            studio.key,
            "connect.open",
            json!({"thread":uid,"port":port}),
            WAIT
        )
        .unwrap_err()
        .message
        .contains("not a preview"));
    assert!(here
        .call(
            studio.key,
            "connect.open",
            json!({"thread":uid,"thread_port":port}),
            WAIT
        )
        .unwrap_err()
        .message
        .contains("not a preview"));
    assert!(here
        .call(
            studio.key,
            "connect.open",
            json!({"thread_port":port,"port":port}),
            WAIT
        )
        .is_err());
    assert_eq!(
        service.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    set_preview(port);
    studio.peers.connect.update(&[]);
    assert!(preview(copy, studio.key).is_err());
    studio.peers.connect.update(&[laptop.key]);
    assert_eq!(
        files::owner_folder(&api, copy, &studio.key.to_hex()),
        Some(s(&studio.app))
    );
    let artifacts = files::thread_artifacts(&api, &host).unwrap();
    let id = artifacts[0]["id"].as_i64().unwrap();
    assert_eq!(
        files::thread_artifact(&api, &host, id).unwrap(),
        "<h1>Artifact</h1>"
    );
    let served = there.served.load(SeqCst);
    laptop.peers.connect.update(&[writer.key]);
    assert!(preview(copy, studio.key).is_err());
    laptop.peers.connect.update(&[writer.key, studio.key]);
    net.cut(laptop.key, studio.key);
    assert_eq!(preview(copy, studio.key).unwrap_err(), HOST_OFFLINE);
    assert_eq!(there.served.load(SeqCst), served);
    assert_eq!(other.served.load(SeqCst), before);
}

/// A thread that runs on the studio, open on the laptop: its picture, page and artifact come from the studio over
/// Connect, never from the laptop's own disk. Only a file inside the thread's folder that is what its name says comes;
/// each end refuses a computer it has not admitted; a studio that is off reads as the host being offline.
#[test]
fn a_thread_from_another_computer_shows_its_pictures_pages_and_artifacts_from_there() {
    use crate::peers::thread_files::{self as files, HOST_OFFLINE};
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let copy = studio_thread_copied(&laptop, &studio);
    let _there = start(&studio);
    let _here = start(&laptop);
    let api = api_of(&laptop);
    let host = files::host_of(&api, copy)
        .unwrap()
        .expect("the copy's host");
    assert_eq!(host.key, studio.key);
    // A thread the laptop runs itself has no host to ask.
    let own = laptop
        .store
        .lock()
        .unwrap()
        .create_thread_as("Site", "claude", None, "chat", Some(&s(&laptop.app)))
        .unwrap();
    assert!(files::host_of(&api, own).unwrap().is_none());
    assert_eq!(files::owner_folder(&api, own, &studio.key.to_hex()), None);
    let folder = || files::owner_folder(&api, copy, &studio.key.to_hex());
    assert_eq!(folder(), None);

    let refused = files::thread_file(&api, &host, "shots/home.png").unwrap_err();
    assert!(refused.contains("admitted"), "{refused}");
    // Linked but not admitted here: the thread's view shows its host offline, not empty results.
    let linked = std::time::Instant::now();
    while !crate::peers::env::links(&laptop.peers).contains_key(&studio.key) {
        assert!(linked.elapsed() < WAIT, "the studio links");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!files::online(&api, &host), "linked, not admitted");
    laptop.peers.connect.update(&[studio.key]);
    assert!(files::online(&api, &host), "linked and admitted");
    assert_eq!(folder(), None, "no admission on the studio");
    let refused = files::thread_file(&api, &host, "shots/home.png").unwrap_err();
    assert!(
        refused.contains("admitted"),
        "the studio has not admitted the laptop: {refused}"
    );
    studio.peers.connect.update(&[laptop.key]);

    assert_eq!(files::owner_folder(&api, copy, &laptop.key.to_hex()), None);
    assert_eq!(folder(), Some(s(&studio.app)));
    let id = studio
        .store
        .lock()
        .unwrap()
        .thread_with_uid(&host.uid)
        .unwrap()
        .unwrap();
    let worktree = |path: &Path| {
        studio
            .store
            .lock()
            .unwrap()
            .set_thread_worktree(id, Some((&s(path), &s(&studio.app))))
            .unwrap();
    };
    worktree(&studio.elsewhere);
    assert_eq!(folder(), Some(s(&studio.elsewhere)));
    worktree(&studio.home.join(".ssh"));
    assert_eq!(folder(), None);
    worktree(&studio.home.join("missing"));
    assert_eq!(folder(), None);
    studio
        .store
        .lock()
        .unwrap()
        .set_thread_worktree(id, None)
        .unwrap();

    let (mime, bytes) = files::thread_file(&api, &host, "shots/home.png").unwrap();
    assert_eq!((mime.as_str(), bytes.len()), ("image/png", 16));
    let (mime, bytes) =
        files::thread_file(&api, &host, &s(&studio.app.join("index.html"))).unwrap();
    assert_eq!(
        (mime.as_str(), bytes.as_slice()),
        ("text/html", &b"<h1>Hello</h1>"[..])
    );
    use sequence_core::envapi::thread::{NOT_A_PICTURE, NOT_IN_THREAD};
    for path in [
        "../../../elsewhere/plans.png".to_string(),
        s(&studio.elsewhere.join("plans.png")),
    ] {
        let no = files::thread_file(&api, &host, &path).unwrap_err();
        assert_eq!(no, NOT_IN_THREAD, "{path}");
    }
    assert_eq!(
        files::thread_file(&api, &host, "fake.png").unwrap_err(),
        NOT_A_PICTURE
    );
    assert!(files::thread_file(&api, &host, "../../.ssh/id_ed25519").is_err());

    let artifacts = files::thread_artifacts(&api, &host).unwrap();
    assert_eq!(artifacts.len(), 1, "{artifacts:?}");
    let prompt = laptop.store.lock().unwrap().messages(copy, 0, 1).unwrap()[0].id;
    assert_eq!(
        artifacts[0]["turn_id"], prompt,
        "the prompt's id on the laptop"
    );
    let id = artifacts[0]["id"].as_i64().unwrap();
    assert_eq!(
        files::thread_artifact(&api, &host, id).unwrap(),
        "<h1>Artifact</h1>"
    );

    // The studio takes back its admission: it answers nothing more.
    studio.peers.connect.update(&[]);
    assert_eq!(folder(), None, "admission withdrawn");
    let no = files::thread_file(&api, &host, "shots/home.png").unwrap_err();
    assert!(no.contains("admitted"), "{no}");
    studio.peers.connect.update(&[laptop.key]);
    net.cut(laptop.key, studio.key);
    let asked = std::time::Instant::now();
    assert_eq!(
        files::thread_file(&api, &host, "shots/home.png").unwrap_err(),
        HOST_OFFLINE
    );
    assert_eq!(
        files::thread_artifacts(&api, &host).unwrap_err(),
        HOST_OFFLINE
    );
    assert_eq!(folder(), None);
    assert!(asked.elapsed() < WAIT, "an unlinked host is told at once");
    assert!(net.mend(laptop.key, studio.key));
    while !files::online(&api, &host) {
        assert!(asked.elapsed() < WAIT, "the studio reconnects");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(folder(), Some(s(&studio.app)));
    laptop.peers.connect.update(&[]);
    assert_eq!(folder(), None);
}

/// A picture the person pasted into a thread the studio runs, open on the laptop: it comes from the studio's
/// attachments folder over Connect, only when a prompt of that very thread pasted it and its bytes are a picture; a
/// computer either end has not admitted gets nothing, and a studio that is off reads as the host being offline.
#[test]
fn a_picture_pasted_into_another_computers_thread_comes_from_there() {
    use crate::peers::thread_files::{self as files, HOST_OFFLINE};
    use sequence_core::envapi::thread::{NOT_A_PICTURE, NOT_PASTED};
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let pasted_dir = studio._dir.path().join("Nova").join("attachments");
    std::fs::create_dir_all(&pasted_dir).unwrap();
    let name = |n: u8| format!("17343000000{n:02}-0123456789abcdef01234567.png");
    let path = |n: u8| s(&pasted_dir.join(name(n)));
    std::fs::write(pasted_dir.join(name(1)), PNG).unwrap();
    std::fs::write(pasted_dir.join(name(2)), PNG).unwrap();
    std::fs::write(pasted_dir.join(name(3)), "<script>alert(1)</script>").unwrap();
    // The same picture sits on the laptop at the very same path: it is never read in the studio's place.
    let device = {
        let mut st = studio.store.lock().unwrap();
        st.set_auto_thread_backfill(true);
        let t = st
            .create_thread_as("Bug", "claude", None, "chat", None)
            .unwrap();
        let body = format!("Why?\n@{}\n@{}", json!(path(1)), json!(path(3)));
        st.add_message(t, "user", "text", &body).unwrap();
        let other = st
            .create_thread_as("Other", "claude", None, "chat", None)
            .unwrap();
        let body = format!("@{}", json!(path(2)));
        st.add_message(other, "user", "text", &body).unwrap();
        st.mem_device().unwrap()
    };
    let ops = (studio.store.lock().unwrap().mem_ops_since(&device, 0)).unwrap();
    let copy = {
        let lt = laptop.store.lock().unwrap();
        assert!(lt.mem_apply(&ops).unwrap() > 0);
        let key = studio.key.to_hex();
        lt.key_thread_owners(|d| (d == device).then(|| key.clone()))
            .unwrap();
        (lt.threads().unwrap().into_iter())
            .find(|t| t.title == "Bug")
            .unwrap()
            .id
    };
    studio
        .peers
        .connect
        .set_attachments(Some(pasted_dir.clone()));
    let _there = start(&studio);
    let _here = start(&laptop);
    let api = api_of(&laptop);
    let host = files::host_of(&api, copy).unwrap().unwrap();
    let linked = std::time::Instant::now();
    while !crate::peers::env::links(&laptop.peers).contains_key(&studio.key) {
        assert!(linked.elapsed() < WAIT, "the studio links");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Neither end has admitted the other yet; then only the laptop has.
    let no = files::pasted_picture(&api, &host, &path(1)).unwrap_err();
    assert!(no.contains("admitted"), "{no}");
    laptop.peers.connect.update(&[studio.key]);
    let no = files::pasted_picture(&api, &host, &path(1)).unwrap_err();
    assert!(no.contains("admitted"), "{no}");
    studio.peers.connect.update(&[laptop.key]);

    let (mime, bytes) = files::pasted_picture(&api, &host, &path(1)).unwrap();
    assert_eq!((mime.as_str(), bytes.as_slice()), ("image/png", PNG));
    // Pasted into the studio's other thread, not this one.
    assert_eq!(
        files::pasted_picture(&api, &host, &path(2)).unwrap_err(),
        NOT_PASTED
    );
    assert_eq!(
        files::pasted_picture(&api, &host, &path(3)).unwrap_err(),
        NOT_A_PICTURE
    );
    for out in [
        format!("{}/../../../home/.ssh/id_ed25519", s(&pasted_dir)),
        s(&studio.home.join(".ssh").join("id_ed25519")),
    ] {
        assert_eq!(
            files::pasted_picture(&api, &host, &out).unwrap_err(),
            NOT_PASTED,
            "{out}"
        );
    }

    net.cut(laptop.key, studio.key);
    assert_eq!(
        files::pasted_picture(&api, &host, &path(1)).unwrap_err(),
        HOST_OFFLINE
    );
}

#[test]
fn imported_threads_cannot_be_shared_or_handed_off() {
    use sequence_core::history_import::{Line, Session};
    let net = MemNetwork::new();
    let (a, b) = (pc("Air", &net), pc("Studio", &net));
    circle(&[&a, &b]);
    let _there = start(&b);
    let _here = start(&a);
    a.peers.connect.update(&[b.key]);
    b.peers.connect.update(&[a.key]);
    let api = api_of(&a);
    let session = Session {
        key: "claude:outside".into(),
        title: "Local".into(),
        at: 1,
        lines: vec![Line {
            role: "user",
            at: 1,
            text: "private".into(),
        }],
        long_lines: 0,
    };
    let id = a
        .store
        .lock()
        .unwrap()
        .import_project_session("claude", &session, "claude:file", "", "", None)
        .unwrap()
        .unwrap();
    let sent = crate::peers::connect::handoff(&api, &b.key.to_hex(), id);
    let shared = crate::peers::commands::share_session(&api, &a.peers, id);
    for result in [sent, shared] {
        assert_eq!(
            result.unwrap_err(),
            "Imported threads stay on this computer"
        );
    }
    assert!(a
        .store
        .lock()
        .unwrap()
        .shared_session_for(id)
        .unwrap()
        .is_none());
    assert!(b.store.lock().unwrap().threads().unwrap().is_empty());
}
