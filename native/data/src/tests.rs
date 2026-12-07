use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{AppContext, TestAppContext};
use seq_shell::peers::machine::{Machine, NetFactory};
use seq_shell::peers::net::{MemNetwork, Net};
use seq_shell::peers::store::PeerDb;
use seq_shell::peers::testing::MemVault;

use super::testing::{boot_temp, isolate};
use super::*;

struct Heard(Vec<AppEvent>);

/// A test boot runs the real back end on seq-shell's tokio workers, which wake the test's tasks: installing one tells
/// GPUI's test scheduler so, or a loaded run panics "Detected activity on thread tokio-rt-worker" (first_run's real
/// runs booted without it). Every test that installs a boot is covered, not only those that remember to ask.
#[gpui::test]
fn installing_a_test_boot_allows_parking(cx: &mut TestAppContext) {
    let parking = |cx: &mut TestAppContext| cx.executor().dispatcher().as_test().expect("a test dispatcher").scheduler().parking_allowed();
    assert!(!parking(cx), "precondition: a test starts deterministic");
    cx.update(|cx| install(boot_temp("parking"), cx));
    assert!(parking(cx), "a test boot tells the scheduler that real threads wake its tasks");
}

/// Both fakes of a signed-in boot stay signed in when their own status is read (the plan read Settings starts asks
/// each CLI, and Codex's default home had no login marker, so a loaded run saw Codex drop out of every model
/// menu between two opens).
#[test]
fn a_signed_in_boot_stays_signed_in_after_each_cli_reads_its_status() {
    use sequence_core::accounts::SignIn;
    let booted = super::testing::boot_fakes_added("signed-in-status");
    let rx = booted.api.accounts_read_plans().expect("the plan read starts");
    rx.recv_blocking().expect("the plan read ends");
    let signs: Vec<(String, SignIn)> = booted.api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts.into_iter().map(move |a| (p.provider.clone(), a.sign_in))).collect();
    assert_eq!(signs.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["claude", "codex"], "both fakes are added");
    assert!(signs.iter().all(|(_, s)| *s == SignIn::SignedIn), "each CLI's own status says signed in: {signs:?}");
}

/// The Usage refresh waits for [`limits_probe_now`]: on a test's data it ends without asking a CLI (no
/// `usage://limits`), and with no data installed too.
#[gpui::test]
fn a_waited_limits_probe_on_a_tests_data_ends_and_asks_nothing(cx: &mut TestAppContext) {
    let ends = |cx: &mut TestAppContext| {
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let mark = done.clone();
        cx.update(|cx| {
            let probe = limits_probe_now(cx);
            cx.spawn(async move |_| {
                probe.await;
                mark.set(true);
            })
            .detach();
        });
        cx.run_until_parked();
        done.get()
    };
    assert!(ends(cx), "no data: it ends");
    cx.update(|cx| install(boot_temp("probe-now"), cx));
    let heard = cx.new(|cx| {
        let bus = bus(cx).unwrap();
        cx.subscribe(&bus, |this: &mut Heard, _, ev: &AppEvent, _| this.0.push(ev.clone())).detach();
        Heard(Vec::new())
    });
    assert!(ends(cx), "a test boot: it ends");
    heard.read_with(cx, |h, _| assert!(h.0.iter().all(|e| e.topic != "usage://limits"), "no probe ran"));
}

#[gpui::test]
fn the_app_reads_its_own_store_and_hears_its_events(cx: &mut TestAppContext) {
    cx.update(|cx| assert!(matches!(source(cx), Source::Sample), "nothing installed: sample data"));
    let booted = boot_temp("boot");
    assert!(booted.paths.store.join("sequence.db").exists(), "the store opens in the run's own folder");
    assert!(booted.paths.store.starts_with(std::env::temp_dir()));
    cx.update(|cx| install(booted, cx));
    cx.update(|cx| assert!(matches!(source(cx), Source::Real(_))));
    assert!(current().is_some(), "the foreground thread holds the Api");
    assert!(std::thread::spawn(current).join().unwrap().is_none(), "no other thread does");

    let heard = cx.new(|cx| {
        let bus = bus(cx).unwrap();
        cx.subscribe(&bus, |this: &mut Heard, _, ev: &AppEvent, _| this.0.push(ev.clone())).detach();
        Heard(Vec::new())
    });
    let api = cx.update(|cx| api(cx).unwrap());
    let id = api.create_thread("Plan".into(), "claude".into(), None, None, None).unwrap();
    assert!(api.list_threads().unwrap().iter().any(|t| t.id == id));
    // A store write reaches the bus through the chat change hook; an emit reaches it as sent.
    api.thread_mark_seen(id, None).unwrap();
    api.events.emit("notifications://new", serde_json::json!({ "id": 7 }));
    cx.run_until_parked();
    heard.read_with(cx, |h, _| {
        let topics: Vec<&str> = h.0.iter().map(|e| e.topic.as_str()).collect();
        assert_eq!(topics, ["thread://unread", "notifications://new"], "in the order they were sent");
        assert_eq!(h.0[0].payload["thread_id"], id);
    });
}

#[test]
fn the_app_opens_the_tauri_apps_store() {
    isolate();
    if std::env::var_os("SEQUENCE_DEBUG_PROFILE").is_some() {
        return;
    }
    let store = dirs::data_dir().unwrap().join("app.sequence.next");
    // A gate or QA run marks itself a fake-CLI run (SEQUENCE_FAKE_AGENT, fake CLIs on PATH): the person's store is then
    // refused, never opened.
    if let Some(why) = sequence_core::fakeguard::env_signal() {
        let e = Paths::app().expect_err("a fake-CLI run never opens the person's store");
        assert!(e.starts_with("Refusing to start") && e.contains(&why) && e.contains(&store.display().to_string()), "{e}");
        return;
    }
    let p = Paths::app().unwrap();
    assert_eq!(p.store, store);
    assert_eq!(p.data, isolate());
}

fn fresh(tag: &str) -> testing::TestDir {
    isolate();
    testing::TestDir::new(format!("nova-data-{tag}-{}", std::process::id()))
}

fn no_clis() -> Option<Box<dyn Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync>> {
    Some(Box::new(Vec::new))
}

/// #562: a `providers.proxy` switch a past version saved is a no-op now: boot and start_services never open a
/// listener for it, and the store keeps the value (only the feature is gone).
#[test]
fn a_saved_providers_proxy_switch_is_ignored_and_nothing_listens() {
    let root = fresh("proxy-gone");
    let paths = Paths::under(&root);
    std::fs::create_dir_all(&paths.store).unwrap();
    // The port a past launch's proxy had, as its saved switch records it.
    let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    {
        let store = sequence_core::Store::open(paths.store.join("sequence.db")).unwrap();
        store
            .set_kv("providers.proxy", &format!("{{\"claude\": {{\"on\": true, \"port\": {port}}}}}"))
            .unwrap();
    }
    let booted = boot(paths, no_clis()).unwrap();
    start_services(&booted, false);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < end {
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", port)).is_err(),
            "a saved providers.proxy switch starts no listener"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        booted.api.store.lock().unwrap().kv("providers.proxy").unwrap().is_some(),
        "the saved value is left alone"
    );
}

#[test]
fn a_second_copy_on_the_same_store_is_refused_and_settles_nothing() {
    let root = fresh("twice");
    let first = boot(Paths::under(&root), no_clis()).expect("the first copy opens the store");
    let id = first.api.create_thread("Live run".into(), "claude".into(), None, None, None).unwrap();
    first.api.store.lock().unwrap().set_status(id, "running").unwrap();

    let second = boot(Paths::under(&root), no_clis());
    assert_eq!(second.err(), Some(BootError::AlreadyOpen));
    let status = first.api.store.lock().unwrap().thread(id).unwrap().unwrap().status;
    assert_eq!(status, "running", "the first copy's run in flight is not settled by the second");

    drop(first);
    assert!(boot(Paths::under(&root), no_clis()).is_ok(), "once the first copy closes, the next one opens");
}

/// The Tauri app's single-instance plugin on start: the guard it takes (tauri-plugin-single-instance 2.5).
#[cfg(windows)]
fn tauri_app_running(id: &str) -> impl Drop {
    seq_shell::instance::win::Guard::create(id, true).unwrap().expect("no app holds the test guard yet")
}

#[cfg(target_os = "macos")]
fn tauri_app_running(id: &str) -> impl Drop {
    struct Listening(std::path::PathBuf, #[allow(dead_code)] std::os::unix::net::UnixListener);
    impl Drop for Listening {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let path = seq_shell::instance::mac::socket(id);
    let _ = std::fs::remove_file(&path);
    Listening(path.clone(), std::os::unix::net::UnixListener::bind(&path).unwrap())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_running_tauri_app_on_the_store_is_refused_and_kept_out_while_this_app_runs() {
    let root = fresh("tauri");
    let id = format!("nova.data.test-{}", std::process::id());
    let paths = Paths { tauri_id: Some(id.clone()), ..Paths::under(&root) };

    let tauri = tauri_app_running(&id);
    assert_eq!(boot(paths.clone(), no_clis()).err(), Some(BootError::AlreadyOpen));
    assert!(!paths.store.exists(), "nothing of the store is touched");

    drop(tauri);
    let booted = boot(paths.clone(), no_clis()).expect("opens once the Tauri app has quit");
    // The Tauri app started now finds its guard taken and exits before it opens the store.
    #[cfg(windows)]
    assert!(seq_shell::instance::win::Guard::create(&id, true).unwrap().is_none());
    drop(booted);
    #[cfg(windows)]
    assert!(seq_shell::instance::win::Guard::create(&id, true).unwrap().is_some(), "released when this app closes");
}

/// A peer store as a past run left it in `<root>/data/peers`: the notice accepted or not, a computer paired or not.
/// Returns this computer's key.
fn recorded(root: &std::path::Path, net: &MemNetwork, vault: &MemVault, consent: bool, paired: bool) -> String {
    let dir = Paths::under(root).data.join("peers");
    let mem = |net: &MemNetwork| -> NetFactory {
        let net = net.clone();
        Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
    };
    let mut m = Machine::open(&dir, vault, "Ana", mem(net), now_ms()).unwrap();
    if consent {
        m.acknowledge(now_ms()).unwrap();
    }
    let me = m.key().to_hex();
    drop(m);
    if paired {
        let laptop = Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Ana", mem(&MemNetwork::new()), now_ms()).unwrap();
        let link = serde_json::json!([{ "key": laptop.key().to_hex(), "name": "Laptop", "since": now_ms(), "host": true }]);
        PeerDb::open(&dir.join("peers.db")).unwrap().write(|t| t.put("devices", &link)).unwrap();
    }
    me
}

/// The peer node (key, store, network, pump) starts at boot only for a person who accepted the notice and has a
/// computer paired, on the first page that needs it once they accepted, and never twice; without the notice nothing
/// starts, not even when a page asks (no node joins the network, no peer folder is made).
#[test]
fn peer_chats_start_at_boot_only_with_the_notice_accepted_and_a_computer_paired() {
    for (tag, consent, paired) in [("peers-none", false, false), ("peers-consent", true, false), ("peers-paired", false, true), ("peers-both", true, true)] {
        let root = fresh(tag);
        let (net, vault, starts) = (MemNetwork::new(), Arc::new(MemVault::default()), Arc::new(AtomicUsize::new(0)));
        let me = (consent || paired).then(|| recorded(&root, &net, &vault, consent, paired));
        let start = super::testing::mem_peers(&net, vault, starts.clone());
        let booted = boot_with(Paths::under(&root), no_clis(), start.clone(), false).unwrap();
        let live = booted.api.live.get().unwrap().clone();
        let at_boot = consent && paired;
        assert_eq!(starts.load(Ordering::SeqCst), at_boot as usize, "{tag}: started at boot");
        assert_eq!(live.peers.get().is_some(), at_boot, "{tag}");
        let joined = |me: &Option<String>| me.as_ref().is_some_and(|k| net.knows(&machine_key(k)));
        assert_eq!(joined(&me), at_boot, "{tag}: on the network");

        // Opening Devices (or a peer chat): started once the notice was accepted, else still nothing.
        let page = super::boot::wake_peers(&booted.api, &booted.paths.data, &start, super::boot::Need::Page, false).unwrap();
        assert_eq!(page.is_some(), consent, "{tag}: a page starts it");
        assert_eq!(starts.load(Ordering::SeqCst), consent as usize, "{tag}: once");
        assert_eq!(joined(&me), consent, "{tag}: on the network after the page");
        if !consent {
            assert!(live.peers.get().is_none(), "{tag}: no node");
            assert_eq!(booted.paths.data.join("peers").exists(), paired, "{tag}: nothing made");
            continue;
        }
        let p = page.unwrap();
        assert!(Arc::ptr_eq(&p, live.peers.get().unwrap()) && p.running(), "{tag}");
        assert!(p.with(|m| Ok(m.consented() && m.is_online())).unwrap(), "{tag}");
        let names: Vec<String> = booted.api.devices_list().unwrap().devices.into_iter().map(|d| d.name).collect();
        assert_eq!(names.len(), 1 + paired as usize, "{tag}: {names:?}");
        assert_eq!(names.last().map(|n| n == "Laptop"), Some(paired), "{tag}: {names:?}");
        p.shutdown();
    }
}

/// A computer signed in to GitHub starts its node at boot like one with an account session: the person's other
/// computers on that GitHub account link to it (github_link) with no page opened. A computer not signed in to GitHub
/// starts nothing more.
///
/// Contract change: the sign-in is the yes. Signing in anywhere in the app now accepts the peer-chats notice (the first
/// run always did), so a computer that holds a GitHub session but no recorded yes signed in from Profile on an older
/// build, where that sign-in did not link. It starts at boot and records the yes, instead of waiting for a page.
#[test]
fn a_machine_signed_in_to_github_starts_its_node_at_boot() {
    for (tag, consent, github) in [("gh-boot", true, true), ("gh-none", true, false), ("gh-no-notice", false, true)] {
        let net = MemNetwork::new();
        let root = fresh(tag);
        let vault = Arc::new(MemVault::default());
        let me = recorded(&root, &net, &vault, consent, false);
        let start = super::testing::mem_peers(&net, vault, Arc::default());
        let booted = boot_with(Paths::under(&root), no_clis(), start, false).unwrap();
        let live = booted.api.live.get().unwrap().clone();
        assert!(live.peers.get().is_none(), "{tag}: nothing else starts it");
        let woke = super::boot::wake_if_github(&booted, move || github).join().unwrap();
        assert_eq!(woke, github, "{tag}");
        assert_eq!(live.peers.get().is_some(), github, "{tag}");
        assert_eq!(net.knows(&machine_key(&me)), github, "{tag}: on the network");
        if let Some(p) = live.peers.get() {
            assert!(p.with(|m| Ok(m.consented())).unwrap(), "{tag}: the sign-in recorded the yes");
            p.shutdown();
        }
    }
}

/// A computer the account linked before this launch and the person was not yet told of is said once the node is up,
/// even when the node starts after the window first looked for it (a GitHub session starts it on its own thread at
/// launch): the start says the devices changed, and the record is there to read.
#[test]
fn a_joined_record_kept_from_before_launch_is_said_once_the_node_is_up() {
    let net = MemNetwork::new();
    let root = fresh("gh-joined-kept");
    let vault = Arc::new(MemVault::default());
    recorded(&root, &net, &vault, false, true);
    let mut db = PeerDb::open(&Paths::under(&root).data.join("peers").join("peers.db")).unwrap();
    let rows: serde_json::Value = db.get("devices").unwrap().unwrap();
    let laptop = rows[0]["key"].as_str().unwrap().to_string();
    db.write(|t| t.put("account_joined", &serde_json::json!([laptop]))).unwrap();
    drop(db);
    let start = super::testing::mem_peers(&net, vault, Arc::default());
    let booted = boot_with(Paths::under(&root), no_clis(), start, false).unwrap();
    assert!(booted.api.devices_joined().is_empty(), "no node yet: nothing to read");
    while booted.events.try_recv().is_ok() {}
    assert!(super::boot::wake_if_github(&booted, || true).join().unwrap());
    let said: Vec<String> = std::iter::from_fn(|| booted.events.try_recv().ok()).map(|(t, _)| t).collect();
    assert!(said.iter().any(|t| t == "devices://changed"), "the start says the devices changed: {said:?}");
    let keys: Vec<String> = booted.api.devices_joined().into_iter().map(|j| j.key).collect();
    assert_eq!(keys, [laptop], "and the record is there to read");
    booted.api.live.get().unwrap().peers.get().unwrap().shutdown();
}

/// A GitHub session from an older build, whose launch records the yes and starts the node, says so once
/// (`devices://account_start`); a launch whose yes is recorded already (the next one: a launch is its own process, so
/// a store the last one wrote stands in for it) says nothing.
#[test]
fn an_older_sign_in_that_starts_linking_at_launch_says_so_once() {
    let launch = |tag: &str, consent: bool| {
        let (net, root, vault) = (MemNetwork::new(), fresh(tag), Arc::new(MemVault::default()));
        recorded(&root, &net, &vault, consent, false);
        let start = super::testing::mem_peers(&net, vault, Arc::default());
        let booted = boot_with(Paths::under(&root), no_clis(), start, false).unwrap();
        while booted.events.try_recv().is_ok() {}
        assert!(super::boot::wake_if_github(&booted, || true).join().unwrap(), "{tag}");
        let said: Vec<String> = std::iter::from_fn(|| booted.events.try_recv().ok()).map(|(t, _)| t).collect();
        let p = booted.api.live.get().unwrap().peers.get().unwrap().clone();
        assert!(p.with(|m| Ok(m.consented())).unwrap(), "{tag}: the yes is recorded for the next launch");
        p.shutdown();
        said.iter().filter(|t| *t == "devices://account_start").count()
    };
    assert_eq!(launch("gh-start-first", false), 1, "the launch that starts it linking says so");
    assert_eq!(launch("gh-start-next", true), 0, "the next one does not");
}

/// The launch that records a GitHub sign-in's yes keeps the notice that says so in the same write, and says it
/// (`devices://account_start`) at every launch until the person reads it: a launch with no window, or one quit first,
/// does not lose it. A launch is its own process, so the next one here opens a copy of the store the last one wrote.
#[test]
fn the_launch_notice_of_an_older_sign_in_is_kept_until_read() {
    let vault = Arc::new(MemVault::default());
    let launch = |root: &testing::TestDir, read: bool| {
        let start = super::testing::mem_peers(&MemNetwork::new(), vault.clone(), Arc::default());
        let booted = boot_with(Paths::under(root), no_clis(), start, false).unwrap();
        while booted.events.try_recv().is_ok() {}
        assert!(super::boot::wake_if_github(&booted, || true).join().unwrap());
        let said = std::iter::from_fn(|| booted.events.try_recv().ok()).filter(|(t, _)| t == "devices://account_start").count();
        let kept = booted.api.devices_account_start();
        if read {
            booted.api.devices_account_start_seen().unwrap();
        }
        booted.api.live.get().unwrap().peers.get().unwrap().shutdown();
        (said, kept)
    };
    let next = |from: &testing::TestDir, tag: &str| {
        let to = fresh(tag);
        let (src, dst) = (Paths::under(from).data.join("peers"), Paths::under(&to).data.join("peers"));
        std::fs::create_dir_all(&dst).unwrap();
        for e in std::fs::read_dir(&src).unwrap() {
            let e = e.unwrap();
            if e.file_name().to_string_lossy().starts_with("peers.db") {
                std::fs::copy(e.path(), dst.join(e.file_name())).unwrap();
            }
        }
        to
    };
    let first = fresh("gh-notice-first");
    assert_eq!(launch(&first, false), (1, true), "the launch that starts it linking says so, and keeps it");
    let second = next(&first, "gh-notice-unread");
    assert_eq!(launch(&second, true), (1, true), "not read: the next launch says it again");
    let third = next(&second, "gh-notice-read");
    assert_eq!(launch(&third, false), (0, false), "read: never again");
}

/// A signed-in machine that accepted the notice but never paired starts its node at boot too: an approval on another
/// computer may have left a circle waiting on the registry, and only a running node can take it. Consent still gates
/// the start, and the boot record's answers without a session are unchanged.
#[test]
fn a_signed_in_machine_starts_its_node_at_boot_without_pairings() {
    use super::boot::{starts, Need::*};
    let net = MemNetwork::new();
    let root = fresh("acctboot");
    let vault = Arc::new(MemVault::default());
    let me = recorded(&root, &net, &vault, true, false);
    let start = super::testing::mem_peers(&net, vault, Arc::default());
    let booted = boot_with(Paths::under(&root), no_clis(), start, true).unwrap();
    let p = booted.api.live.get().unwrap().peers.get().expect("the node started for the account session").clone();
    assert!(p.running() && net.knows(&machine_key(&me)), "on the network");
    p.shutdown();

    let on = |consent, devices| seq_shell::peers::store::OnRecord { consent, devices };
    assert!(starts(&on(true, true), Boot, false));
    assert!(!starts(&on(true, false), Boot, false));
    assert!(starts(&on(true, false), Boot, true));
    assert!(!starts(&on(false, true), Boot, true));
    assert!(starts(&on(true, false), Page, false));
    assert!(starts(&on(false, false), Accept, false));
}

/// Two computers of one person, each with its own throwaway profile, the notice accepted and the same device circle
/// on record: both peer nodes start at boot with the device sync beside them, and a note remembered on one appears in
/// the other's store, which says `memory://changed` with the note's uid (the Memory page reads it again on that).
#[test]
fn a_note_remembered_on_one_computer_reaches_the_other_through_the_sync_started_with_the_node() {
    use seq_peer::circle::Circle;
    use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
    let net = MemNetwork::new();
    let roots = [fresh("sync-laptop"), fresh("sync-studio")];
    let vaults = [Arc::new(MemVault::default()), Arc::new(MemVault::default())];
    let keys: Vec<String> = roots.iter().zip(&vaults).map(|(r, v)| recorded(r, &net, v, true, false)).collect();
    let laptop = seq_peer::id::machine_identity(&*vaults[0]).unwrap();
    let mut c = Circle::found(&laptop, "Laptop", now_ms());
    c.add(&laptop, machine_key(&keys[1]), "Studio", now_ms()).unwrap();
    for r in &roots {
        PeerDb::open(&Paths::under(r).data.join("peers").join("peers.db")).unwrap().write(|t| t.put("circle", &c.entries())).unwrap();
    }
    let booted: Vec<Booted> = roots
        .iter()
        .zip(&vaults)
        .map(|(r, v)| boot_with(Paths::under(r), no_clis(), super::testing::mem_peers(&net, v.clone(), Arc::default()), false).unwrap())
        .collect();
    assert!(booted.iter().all(|b| b.api.live.get().unwrap().peers.get().is_some()), "both nodes started at boot");
    let note = booted[0]
        .api
        .store
        .lock()
        .unwrap()
        .mem_remember(&Who::Person("me".into()), &Place::default(), Layer::Person, "The spare key is in the shed", &MemOpts::default())
        .unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut heard = false;
    while !heard && std::time::Instant::now() < end {
        while let Ok((topic, payload)) = booted[1].events.try_recv() {
            heard |= topic == "memory://changed" && payload["uids"].as_array().is_some_and(|u| u.iter().any(|x| *x == note.uid));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(heard, "the studio heard memory://changed for the note");
    let there = booted[1].api.store.lock().unwrap().mem_by_uid(&note.uid).unwrap();
    assert_eq!(there.map(|e| e.text).as_deref(), Some("The spare key is in the shed"));
}

/// A chat message written on one computer reaches the other's store through the same device sync that carries
/// notes: the writer logs a `msg` op, the peer channel offers it, and the fold lands it with its thread materialized.
#[test]
fn a_message_sent_on_one_computer_reaches_the_other_through_the_sync() {
    use seq_peer::circle::Circle;
    let net = MemNetwork::new();
    let roots = [fresh("msg-laptop"), fresh("msg-studio")];
    let vaults = [Arc::new(MemVault::default()), Arc::new(MemVault::default())];
    let keys: Vec<String> = roots.iter().zip(&vaults).map(|(r, v)| recorded(r, &net, v, true, false)).collect();
    let laptop = seq_peer::id::machine_identity(&*vaults[0]).unwrap();
    let mut c = Circle::found(&laptop, "Laptop", now_ms());
    c.add(&laptop, machine_key(&keys[1]), "Studio", now_ms()).unwrap();
    for r in &roots {
        PeerDb::open(&Paths::under(r).data.join("peers").join("peers.db")).unwrap().write(|t| t.put("circle", &c.entries())).unwrap();
    }
    let booted: Vec<Booted> = roots
        .iter()
        .zip(&vaults)
        .map(|(r, v)| boot_with(Paths::under(r), no_clis(), super::testing::mem_peers(&net, v.clone(), Arc::default()), false).unwrap())
        .collect();
    let t = booted[0].api.create_thread("Inbox".into(), "claude".into(), None, None, None).unwrap();
    booted[0].api.store.lock().unwrap().add_message(t, "user", "text", "hi from the laptop").unwrap();

    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut landed = false;
    while !landed && std::time::Instant::now() < end {
        let s = booted[1].api.store.lock().unwrap();
        landed = s
            .threads()
            .unwrap_or_default()
            .iter()
            .find(|t| t.title == "Inbox")
            .is_some_and(|t| s.messages(t.id, 0, 50).unwrap_or_default().iter().any(|m| m.body == "hi from the laptop"));
        drop(s);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(landed, "the studio has the laptop's thread and message");
    for b in &booted {
        b.api.live.get().unwrap().peers.get().unwrap().shutdown();
    }
}

/// A thread running on one computer streams to the other's window through what boot starts: the node, the device sync
/// that copies the thread and names its owner, and the channel with the run engine attached. Nothing else is wired here.
#[test]
fn a_run_on_one_computer_streams_to_the_others_window_through_what_boot_starts() {
    use seq_peer::circle::Circle;
    let net = MemNetwork::new();
    let roots = [fresh("live-laptop"), fresh("live-studio")];
    let vaults = [Arc::new(MemVault::default()), Arc::new(MemVault::default())];
    let keys: Vec<String> = roots.iter().zip(&vaults).map(|(r, v)| recorded(r, &net, v, true, false)).collect();
    let laptop = seq_peer::id::machine_identity(&*vaults[0]).unwrap();
    let mut c = Circle::found(&laptop, "Laptop", now_ms());
    c.add(&laptop, machine_key(&keys[1]), "Studio", now_ms()).unwrap();
    for r in &roots {
        PeerDb::open(&Paths::under(r).data.join("peers").join("peers.db")).unwrap().write(|t| t.put("circle", &c.entries())).unwrap();
    }
    let booted: Vec<Booted> = roots
        .iter()
        .zip(&vaults)
        .map(|(r, v)| boot_with(Paths::under(r), no_clis(), super::testing::mem_peers(&net, v.clone(), Arc::default()), false).unwrap())
        .collect();
    let t = booted[0].api.create_thread("Fix the form".into(), "claude".into(), None, None, None).unwrap();
    booted[0].api.store.lock().unwrap().add_message(t, "user", "text", "fix the form").unwrap();
    let uid = booted[0].api.store.lock().unwrap().sync_uid("thread", &t.to_string()).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let studio = &booted[1].api;
    let copy = loop {
        let s = studio.store.lock().unwrap();
        let copy = s.thread_with_uid(&uid).unwrap().filter(|c| s.thread_owner(*c).ok().flatten().is_some_and(|o| o.key.is_some()));
        drop(s);
        if let Some(c) = copy {
            break c;
        }
        assert!(std::time::Instant::now() < end, "the studio has the laptop's thread and knows whose it is");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let _open = super::peers::env(studio).expect("the studio's channel runs").watch_thread(copy);
    let live = booted[0].api.live.get().unwrap();
    booted[0].api.store.lock().unwrap().set_status(t, "running").unwrap();
    let there = super::peers::env(&booted[0].api).expect("the laptop's channel runs");
    while there.watched.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        assert!(std::time::Instant::now() < end, "the laptop serves the studio's watch");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Told once: a first event lost on the way is not hidden by telling it again.
    live.taps.tell(t, &sequence_core::AgentEvent::Text { delta: "Reading the form.".into() }, None, Some("run-1"));
    let mut words = String::new();
    while !words.contains("Reading the form.") {
        while let Ok((topic, payload)) = booted[1].events.try_recv() {
            if topic == "thread://event" && payload["thread_id"] == copy {
                words.push_str(payload["event"]["delta"].as_str().unwrap_or_default());
            }
        }
        assert!(std::time::Instant::now() < end, "the studio's window heard the laptop's run");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for b in &booted {
        b.api.live.get().unwrap().peers.get().unwrap().shutdown();
    }
}

fn machine_key(hex: &str) -> seq_peer::id::KeyId {
    seq_peer::id::KeyId::from_hex(hex).unwrap()
}

#[test]
fn a_raw_cause_reads_as_one_plain_line_with_the_raw_text_as_its_detail() {
    let sql = "no such column: reviewed in SELECT id, owner_kind, owner_id FROM mem_entries WHERE id=?1 at offset 164";
    assert_eq!(plain_error(sql), (PLAIN_ERROR.to_string(), Some(sql.to_string())));
    for raw in ["database is locked", "Access is denied. (os error 5)", "UNIQUE constraint failed: tickets.id", "near \"FROM\": syntax error", "INSERT INTO goals VALUES(1)"] {
        assert_eq!(plain_error(raw), (PLAIN_ERROR.to_string(), Some(raw.to_string())), "{raw}");
    }
    for plain in ["That pilot is gone.", "Could not update the board, set it again.", "Select a ticket from the list."] {
        assert_eq!(plain_error(plain), (plain.to_string(), None), "{plain}");
    }
}

/// 1063: the toast line is always a plain sentence. Every raw sample (SQLite, an OS error, a bare path) reads as one
/// plain line holding no path, no "os error" and no SQL word, and the raw text is kept whole for the detail.
#[test]
fn a_raw_database_or_os_error_never_reaches_the_toast_line() {
    const RAW: &[&str] = &[
        "unable to open database file",
        "attempt to write a readonly database",
        "readonly database",
        "/Users/someone/.sequence/store.db",
        "/Users/someone/.sequence/store.db: permission denied",
        "C:\\Users\\someone\\.sequence\\store.db",
        "~/.sequence/store.db",
        "Permission denied (os error 13)",
        "database is locked",
        "UNIQUE constraint failed: teammates.id",
        "SELECT id FROM teammates WHERE name = ?1",
    ];
    const SQL: &[&str] = &["select", "insert", "update", "delete", "from", "where", "database", "constraint", "sqlite", "table", "column"];
    for raw in RAW {
        let (line, detail) = plain_error(raw);
        let l = line.to_ascii_lowercase();
        assert!(!line.contains(['/', '\\']) && !l.contains("store.db"), "{raw:?}: a path in the line {line:?}");
        assert!(!l.contains("os error"), "{raw:?}: an OS error in the line {line:?}");
        assert!(!l.split(|c: char| !c.is_ascii_alphabetic()).any(|w| SQL.contains(&w)), "{raw:?}: SQL in the line {line:?}");
        assert_eq!(detail.as_deref(), Some(*raw), "the detail keeps the raw text");
    }
}

/// 932: an error that is only a Debug-printed enum (a peer refusal like `BadRequest`, or `Io("...")`) never reaches a
/// toast as that word: it reads as one plain sentence, the raw word kept for the detail.
#[test]
fn a_debug_enum_word_never_reaches_a_toast() {
    for raw in ["BadRequest", "Forbidden", "InviteExpired", "Io(\"broken pipe\")", "Closed { code: 3 }"] {
        let (text, detail) = plain_error(raw);
        let word = raw.split(['(', ' ']).next().unwrap();
        assert!(!text.contains(word) && text.contains(' ') && text.ends_with('.'), "{raw} reads as {text:?}");
        assert_eq!(detail.as_deref(), Some(raw));
    }
}

#[test]
fn a_kept_read_runs_once_per_version_and_warms_in_the_background() {
    static KEPT: Kept<u32, u32> = Kept::new();
    static READS: AtomicUsize = AtomicUsize::new(0);
    let read = |n: u32| {
        move || {
            READS.fetch_add(1, Ordering::SeqCst);
            n
        }
    };
    let a = std::path::Path::new("usage-a");
    assert_eq!(KEPT.get(a, 1, read(10)), 10, "nothing kept: read now");
    assert_eq!(KEPT.get(a, 1, read(11)), 10, "the same version: kept, not read");
    assert_eq!(READS.load(Ordering::SeqCst), 1);
    assert_eq!(KEPT.kept(a, &2).map(|k| (k.0, k.1)), Some((10, false)), "a newer version: the kept value is from before it");
    KEPT.warm(a, 2, read(20));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while KEPT.kept(a, &2).map(|k| (k.0, k.1)) != Some((20, true)) {
        assert!(std::time::Instant::now() < until, "the newer version is read in the background");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    KEPT.warm(a, 2, read(21));
    assert_eq!(KEPT.get(a, 2, read(22)), 20, "a warmed version is not read again");
    assert_eq!(READS.load(Ordering::SeqCst), 2);
    assert!(KEPT.kept(std::path::Path::new("usage-b"), &2).is_none(), "another source never sees this one's value");
    let (early, late) = (std::time::Instant::now(), std::time::Instant::now() + std::time::Duration::from_millis(1));
    KEPT.keep(a, 3, 30, late);
    KEPT.keep(a, 2, 25, early);
    assert_eq!(KEPT.kept(a, &3).map(|k| (k.0, k.1)), Some((30, true)), "a read begun earlier never replaces a later one");
}

/// 1115: the test data folder is new and private, never a guessable name another user could make first on a shared
/// temp root.
#[test]
fn the_test_data_folder_is_fresh_and_private() {
    let d = isolate();
    let pid_only = format!("nova-data-env-{}", std::process::id());
    assert_ne!(d.file_name().and_then(|n| n.to_str()), Some(pid_only.as_str()), "not a pid-only name");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700, "only this user opens it");
    }
    let there = fresh("private-there");
    let e = testing::create_private(&there).expect_err("a path already there is refused");
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
    let gone = there.join("a").join("b");
    assert!(testing::create_private(&gone).is_err(), "no parent is made");
}

/// 1134: a test's own dir is new and private too. A path someone made first under the guessable name is neither
/// reused nor emptied (no remove_dir_all of a planted dir), and two guards with one name never share a dir.
/// A test named by its `module_path!()` ("integration::providers_page") gets a dir on Windows too.
#[test]
fn a_test_dir_named_by_a_module_path_is_made() {
    let d = testing::TestDir::new(format!("integration::nova-data-{}", std::process::id()));
    assert!(d.path().is_dir(), "made: {}", d.path().display());
}

#[test]
fn a_test_dir_is_fresh_private_and_never_a_planted_one() {
    let name = format!("nova-data-planted-{}", std::process::id());
    let planted = std::env::temp_dir().join(&name);
    let _ = std::fs::create_dir(&planted);
    std::fs::write(planted.join("theirs"), "kept").unwrap();
    let a = testing::TestDir::new(&name);
    let b = testing::TestDir::new(&name);
    assert_ne!(a.path(), planted.as_path(), "never the guessable path");
    assert_ne!(a.path(), b.path(), "one dir per guard");
    assert!(planted.join("theirs").exists(), "a planted dir is never emptied");
    assert!(a.path().read_dir().unwrap().next().is_none(), "created empty");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(a.path()).unwrap().permissions().mode() & 0o777, 0o700, "only this user opens it");
    }
    let _ = std::fs::remove_dir_all(&planted);
}

/// Waits (bounded) until a client can connect to the approvals socket a boot serves.
#[cfg(unix)]
fn connects(sock: &std::path::Path) -> bool {
    (0..100).any(|_| {
        let ok = std::os::unix::net::UnixStream::connect(sock).is_ok();
        if !ok {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        ok
    })
}

/// A boot whose store path is past the socket limit while its data folder stays short, as the app's are
/// (`~/Library/Application Support/app.sequence.next` beside `~/.sequence`).
#[cfg(unix)]
fn boot_long_store(tag: &str) -> (crate::Booted, testing::TestDir) {
    isolate();
    let root = testing::TestDir::new("s");
    let paths = Paths { store: root.join(tag).join("app"), ..Paths::under(&root) };
    (boot(paths, no_clis()).expect("boots"), root)
}

/// 1145: a test boot with a long tag puts `<store>/approvals.sock` past the 103-byte macOS sun_path limit; the
/// socket still binds, at a path whose length does not depend on the store, and a client reaches it.
#[cfg(unix)]
#[test]
fn a_long_store_path_still_binds_its_approvals_socket() {
    let (b, _root) = boot_long_store(&"long-approvals-socket-tag-".repeat(3));
    assert!(b.paths.store.join("approvals.sock").as_os_str().len() >= 104, "the store path is long enough to matter");
    let sock = b.api.socket.clone();
    assert!(sock.as_os_str().len() < 104, "{} fits sun_path", sock.display());
    assert!(sock.starts_with(&b.paths.data), "1162: {} is in the app's own data folder, not temp", sock.display());
    assert!(connects(&sock), "a client connects to the approvals socket at {}", sock.display());
    assert_eq!(b.api.live.get().unwrap().socket, sock, "agents are handed the socket that is served");
    drop(b);
    let _ = std::fs::remove_file(&sock);
}

/// 1145: two long stores never share one approvals socket (a second app would answer the first one's agents).
#[cfg(unix)]
#[test]
fn two_long_stores_get_their_own_approvals_sockets() {
    let tag = "two-long-stores-approvals-socket-".repeat(2);
    let ((a, _ra), (b, _rb)) = (boot_long_store(&tag), boot_long_store(&tag));
    assert_ne!(a.api.socket, b.api.socket);
    assert!(connects(&a.api.socket) && connects(&b.api.socket), "both bind");
    let socks = [a.api.socket.clone(), b.api.socket.clone()];
    drop((a, b));
    socks.iter().for_each(|s| drop(std::fs::remove_file(s)));
}

/// 1145: a store path that fits keeps its socket beside the store, where it always was.
#[test]
fn a_short_store_path_keeps_its_socket_in_the_store() {
    let store = std::path::Path::new("/Users/someone/Library/Application Support/app.sequence.next");
    assert_eq!(super::boot::approvals_socket(store, std::path::Path::new("/Users/someone/.sequence")), store.join("approvals.sock"));
}

/// 1162: the short socket is never where an agent sandbox can write. The writable roots come from the sandboxes the
/// code runs Codex in, for every kind of run: read-only grants nothing, and full auto turns the sandbox off, so nothing
/// there holds the socket or anything else. Changed contract (friend boundary): a friend's run no longer reaches Codex
/// (`seq_providers::refusal_for`), so no run gets workspace-write, which was the friend's and grants the run's folder
/// plus `$TMPDIR` and `/tmp` (Codex's defaults; Sequence sets no extra `writable_roots`). Those roots are still checked,
/// whether or not a run uses that sandbox, so a run given it again cannot reach the socket.
#[test]
fn the_short_approvals_socket_is_never_where_an_agent_sandbox_writes() {
    let home = std::path::PathBuf::from(format!("/Users/{}", "a-long-user-name-".repeat(3)));
    let paths = super::Paths { store: home.join("Library/Application Support/app.sequence.next"), data: home.join(".sequence"), home: home.clone(), tauri_id: None };
    assert!(paths.store.join("approvals.sock").as_os_str().len() >= 104, "the store path is long enough to matter");
    let sock = super::boot::short_socket_path(&paths.store, &paths.data);
    assert!(sock.as_os_str().len() < 104, "{} fits sun_path", sock.display());
    let project = home.join("code/project");
    let tmp = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let workspace_write = vec![project.clone(), std::env::temp_dir(), tmp(&std::env::temp_dir().to_string_lossy()), "/tmp".into(), tmp("/tmp")];
    for r in &workspace_write {
        assert!(!sock.starts_with(r) && !tmp(&sock.to_string_lossy()).starts_with(r), "{} is under writable {}", sock.display(), r.display());
    }
    // Every kind of run Codex takes: the person's own (full auto), and only reading.
    for ro in [false, true] {
        let mut spec = seq_providers::SessionSpec::new("codex", seq_providers::AccountEnv::default());
        spec.codes_elsewhere = ro;
        match seq_providers::codex::policy_for(&spec).1 {
            "workspace-write" | "read-only" | "danger-full-access" => {}
            other => panic!("reads only {ro}: sandbox {other} has no known writable roots"),
        }
    }
}

/// A test that points a variable somewhere of its own hands it back as it was, set or unset, when its guard drops,
/// even when the test panics (the 8 reds under `cargo test --test-threads=1` inherited a swept HOME).
#[test]
fn an_env_guard_puts_each_variable_back_as_it_was() {
    let (set, unset) = ("NOVA_ENV_GUARD_SET", "NOVA_ENV_GUARD_UNSET");
    std::env::set_var(set, "before");
    std::env::remove_var(unset);
    {
        let _g = crate::testing::EnvGuard::new(&[set, unset]);
        std::env::set_var(set, "during");
        std::env::set_var(unset, "during");
    }
    assert_eq!((std::env::var(set).ok().as_deref(), std::env::var(unset).ok()), (Some("before"), None));
    let r = std::panic::catch_unwind(|| {
        let _g = crate::testing::EnvGuard::new(&[set]);
        std::env::set_var(set, "panicked");
        panic!("the test fails");
    });
    assert!(r.is_err());
    assert_eq!(std::env::var(set).ok().as_deref(), Some("before"), "a panic still restores");
    std::env::remove_var(set);
}

/// A test boot opens its own copy of one built store (a fresh open parses and migrates the whole schema per test),
/// and what one test writes stays in its own copy.
#[test]
fn a_test_boot_opens_its_own_copy_of_one_built_store() {
    let (a, b) = (boot_temp("template-a"), boot_temp("template-b"));
    let template = super::testing::store_template().expect("the built store");
    let (pa, pb) = (a.paths.store.join("sequence.db"), b.paths.store.join("sequence.db"));
    assert!(pa != pb && pa != template, "each boot has its own file");
    a.api.create_thread("Only in a".into(), "claude".into(), None, None, None).unwrap();
    let count = |p: &std::path::Path| sequence_core::Store::open_read_only(p).unwrap().threads().unwrap().len();
    assert_eq!(count(&pa), 1);
    assert_eq!(count(&pb), 0, "the other test's copy never sees it");
    assert_eq!(count(&template), 0, "the template stays empty");
}

/// The folder a chat works in when nobody picked one has a plain name of its own, never the
/// product's, so it reads as the person's work in Documents and in every thread's folder label.
#[test]
fn the_default_folder_has_a_neutral_name() {
    let _g = crate::testing::EnvGuard::new(&["HOME", "SEQUENCE_DEBUG_PROFILE"]);
    let home = crate::testing::TestDir::new(format!("nova-default-folder-{}", std::process::id()));
    std::env::set_var("HOME", &*home);
    // The person's own app: no debug profile.
    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    let path = super::default_folder_path().expect("a home has a Documents folder");
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    assert_eq!(path.parent(), dirs::document_dir().as_deref(), "it sits in Documents");
    // Windows reads Documents from its known folders, never from HOME: there the person's home is their profile folder.
    let home = if cfg!(windows) { dirs::home_dir().expect("a profile folder") } else { home.to_path_buf() };
    assert!(path.starts_with(&home), "under the person's home: {}", path.display());
    assert!(!name.is_empty(), "it has a name");
    assert!(!name.contains(sequence_core::brand::PRODUCT) && !name.contains("Sequence"), "no product name: {name}");
}

/// A debug profile (a verify run, a lane's capture) keeps a chat's default folder in the home its environment names,
/// as the run's world sets it: on Windows Documents is a known folder that no HOME or USERPROFILE moves, so a Pilot's
/// DM would otherwise work in the person's real Documents (a debug build opens only a throwaway profile).
#[test]
fn a_debug_profile_keeps_the_default_folder_inside_it() {
    let _g = crate::testing::EnvGuard::new(&["SEQUENCE_DEBUG_PROFILE", "HOME", "USERPROFILE"]);
    let profile = crate::testing::TestDir::new(format!("nova-default-folder-profile-{}", std::process::id()));
    // The person's Documents, read before HOME moves (on Linux and macOS it follows HOME; on Windows it never does).
    let docs = dirs::document_dir();
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", &*profile);
    std::env::set_var("HOME", profile.join("home"));
    std::env::set_var("USERPROFILE", profile.join("home"));
    let path = super::default_folder_path().expect("a debug profile has a default folder");
    assert!(path.starts_with(profile.join("home")), "inside the debug profile's home: {}", path.display());
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(super::DEFAULT_FOLDER_NAME));
    let made = super::default_folder().expect("it is made on the first ask");
    assert!(std::path::Path::new(&made).is_dir() && std::path::Path::new(&made).starts_with(&*profile), "{made}");
    if let Some(docs) = docs {
        assert!(!path.starts_with(docs), "never the person's Documents: {}", path.display());
    }
}

/// The app's boot starts computer use ([`boot`] runs [`start_computer`] with `seq_shell::computer::start`): on Windows and
/// macOS the harness `computer` tool (asking per app) and the top bar's take-over have this computer's screen, and
/// a take-over goes out on the app's events. A test boot starts with none, and nothing here asks the screen anything.
#[test]
fn the_boot_starts_computer_use_on_windows_and_macos() {
    let booted = boot_temp("computer");
    assert_eq!(booted.api.computer_state()["available"], false, "a test boot has no screen of its own");
    let here = cfg!(any(windows, target_os = "macos"));
    assert_eq!(start_computer(&booted, seq_shell::computer::start), here);
    assert_eq!(booted.api.computer_state()["available"], here);
    if !here {
        return;
    }
    assert_eq!(booted.api.computer_pause(true).unwrap()["paused"], true);
    let said = std::iter::from_fn(|| booted.events.try_recv().ok()).find(|(topic, _)| topic == "computer://state");
    assert_eq!(said.map(|(_, p)| p["paused"].clone()), Some(serde_json::json!(true)), "the take-over is told to the app");
    assert_eq!(booted.api.computer_pause(false).unwrap()["paused"], false);
    assert!(!start_computer(&booted, seq_shell::computer::start), "started once");
}

/// A member's chat says once that its host moved: the first read keeps the host, the same host again says nothing, a
/// new one says so once, and that new one read again is no news.
#[test]
fn a_chats_new_host_is_news_once() {
    let booted = boot_temp("host-changed");
    let api = &booted.api;
    assert!(!peers::host_changed(api, "c1", "aa"), "the first read only keeps it");
    assert!(!peers::host_changed(api, "c1", "aa"), "the same host");
    assert!(!peers::host_changed(api, "c2", "bb"), "another chat keeps its own");
    assert!(peers::host_changed(api, "c1", "bb"), "the owner moved it");
    assert!(!peers::host_changed(api, "c1", "bb"), "said once");
    assert!(!peers::host_changed(api, "c1", ""), "no host read (the node is down) is no move");
    assert!(!peers::host_changed(api, "c1", "bb"), "and does not forget the host");
}

/// Who the owner's app tells about: a teammate still behind the team's last host move once its hand-over has ended.
/// Not one who caught up, not the owner, not before the end, and nobody on a computer that is not the owner's (its view
/// says nothing of who caught up).
#[test]
fn a_teammate_is_behind_only_once_the_hand_over_ended_without_them() {
    let view = serde_json::json!({ "id": "acme", "name": "Acme", "me": "owner", "hand_over_ends_at": 1_000,
        "people": [
            { "key": "a1", "name": "Alex", "role": "owner", "caught_up": true },
            { "key": "b2", "name": "Bo Chen", "role": "member", "caught_up": false },
            { "key": "c3", "name": "Cy", "role": "admin", "caught_up": true } ] });
    let bo = peers::Behind { key: "b2".into(), name: "Bo Chen".into(), role: "member".into() };
    assert_eq!(peers::behind_in(&view, 1_000), vec![bo]);
    assert_eq!(peers::behind_in(&view, 999), vec![], "the hand-over still runs");
    let mut never = view.clone();
    never["hand_over_ends_at"] = serde_json::Value::Null;
    assert_eq!(peers::behind_in(&never, 1_000), vec![], "a team that never moved");
    let mut theirs = view.clone();
    for p in theirs["people"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("caught_up");
    }
    theirs["me"] = "member".into();
    assert_eq!(peers::behind_in(&theirs, 1_000), vec![], "not the owner's computer");
}
