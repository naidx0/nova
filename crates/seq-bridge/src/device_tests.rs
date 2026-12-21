use crate::room_tests::{call, fake_bin, start, start_with, stop, wait};
use seq_shell::peers::{net::MemNetwork, testing::MemVault};
use serde_json::{json, Value};
use std::sync::Arc;

#[test]
fn provider_choices_survive_restart_on_this_computer_only() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let boot = |path: &std::path::Path| start(path, &MemNetwork::new(), Arc::default(), "Aster");
    let models = |app: &crate::boot::Booted| call(app, "models", json!({})).unwrap();
    let prefs = |app: &crate::boot::Booted| call(app, "settings", json!({})).unwrap();
    let a = boot(root.path());
    assert_eq!(models(&a)["configured"], json!([]));
    assert!(!models(&a)["providers"].as_array().unwrap().is_empty());
    // Older versions silently imported the CLI's own sign-in. Keep the row without granting consent.
    call(
        &a,
        "account",
        json!({"provider":"codex","label":"CLI","model":"default"}),
    )
    .unwrap();
    a.api
        .store
        .lock()
        .unwrap()
        .set_kv("accounts.adopted", "codex")
        .unwrap();
    assert_eq!(models(&a)["configured"], json!([]));
    for label in ["Work", "Home"] {
        call(
            &a,
            "accounts_add",
            json!({"provider":"claude","label":label,"kind":"cli"}),
        )
        .unwrap();
    }
    assert_eq!(models(&a)["configured"], json!(["claude"]));
    let accounts = models(&a)["accounts"].clone();
    call(
        &a,
        "settings.save",
        json!({"patch":{"added":["codex"],"hidden":["removed:claude"]}}),
    )
    .unwrap();
    // No device operation started the peer service, so dropping the engine releases this profile.
    assert!(!started(&a));
    drop(a);
    let a = boot(root.path());
    assert_eq!(prefs(&a)["added"], json!(["codex"]));
    assert_eq!(prefs(&a)["hidden"], json!(["removed:claude"]));
    assert_eq!(models(&a)["accounts"], accounts);
    let b = boot(other.path());
    assert!(prefs(&b)["added"].is_null());
    assert_eq!(models(&b)["configured"], json!([]));
}

#[test]
fn an_unconfirmed_provider_login_stays_private_across_restarts() {
    let root = tempfile::tempdir().unwrap();
    let boot = || start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    let models = |app: &crate::boot::Booted| call(app, "models", json!({})).unwrap();
    let login = |app: &crate::boot::Booted, request: &str| {
        call(
            app,
            "accounts_connect_own",
            json!({"provider":"codex","request":request}),
        )
        .unwrap();
        let mut result = None;
        wait(|| {
            while let Ok((topic, event)) = app.events.try_recv() {
                if topic != "accounts://connect" {
                    continue;
                }
                let step = &event["progress"];
                assert_ne!(step["step"], "failed", "{step}");
                if step["step"] == "connected" {
                    result = Some(step["account_id"].clone());
                    return true;
                }
            }
            false
        });
        result.unwrap()
    };

    let first = boot();
    let cancelled = login(&first, "cancelled");
    assert_eq!(models(&first)["configured"], json!([]));
    assert_eq!(models(&first)["accounts"], json!([]));
    drop(first);
    let second = boot();
    assert_eq!(models(&second)["configured"], json!([]));
    let accepted = login(&second, "accepted");
    assert_ne!(accepted, cancelled);
    assert!(call(
        &second,
        "accounts_confirm_login",
        json!({"account_id":cancelled,"request":"accepted"})
    )
    .is_err());
    assert_eq!(models(&second)["accounts"], json!([]));
    call(
        &second,
        "accounts_confirm_login",
        json!({"account_id":accepted,"request":"accepted"}),
    )
    .unwrap();
    drop(second);
    let third = boot();
    let saved = models(&third);
    assert_eq!(saved["configured"], json!(["codex"]));
    assert_eq!(
        saved["accounts"][0]["accounts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(saved["accounts"][0]["accounts"][0]["id"], accepted);

    let db = seq_accounts::Accounts::open(root.path().join("data"), root.path()).unwrap();
    let id = cancelled.as_str().unwrap();
    assert!(
        db.get(id).is_err(),
        "a stale pin cannot select an unfinished account"
    );
    assert!(db.run_env(id).is_err());
    let pending = call(&third, "accounts_unfinished", json!({})).unwrap();
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["id"], cancelled);
    assert!(call(&third, "accounts_recover", json!({"account_id":accepted})).is_err());
    call(&third, "accounts_recover", json!({"account_id":cancelled})).unwrap();
    assert!(db.get(id).is_ok());
    assert_eq!(
        models(&third)["accounts"][0]["accounts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        call(&third, "accounts_unfinished", json!({})).unwrap(),
        json!([])
    );
}

fn devices(app: &crate::boot::Booted) -> Value {
    call(app, "devices_list", json!({})).unwrap()
}

fn names(app: &crate::boot::Booted) -> Vec<String> {
    devices(app)["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_string())
        .collect()
}

fn started(app: &crate::boot::Booted) -> bool {
    app.api.live.get().unwrap().peers.get().is_some()
}

fn save_name(app: &crate::boot::Booted, name: &str) {
    call(
        app,
        "settings.save",
        json!({ "patch": { "profile": { "name": name } } }),
    )
    .unwrap();
}

/// `a` makes a code, `b` checks and uses it, `a` says yes, `b` confirms: both list two computers.
fn link(a: &crate::boot::Booted, b: &crate::boot::Booted) {
    let code = call(a, "devices_pair", json!({})).unwrap();
    let link = code["link"].as_str().unwrap();
    // Check previews the code; Link asks with it.
    let offer = call(b, "devices_link", json!({ "code": link, "submit": false })).unwrap();
    assert_eq!(offer["offer"]["target"]["into"], "device", "{offer}");
    let r = call(b, "devices_link", json!({ "code": link, "submit": true })).unwrap();
    assert_eq!(r["reply"], "pending", "{r}");
    wait(|| {
        devices(a)["waiting"]
            .as_array()
            .is_some_and(|w| w.len() == 1)
    });
    let request = devices(a)["waiting"][0]["request"].clone();
    call(
        a,
        "devices_answer",
        json!({ "request": request, "yes": true }),
    )
    .unwrap();
    wait(|| {
        devices(b)["confirm"]
            .as_array()
            .is_some_and(|c| c.len() == 1)
    });
    let key = devices(b)["confirm"][0]["request"].clone();
    call(b, "devices_confirm", json!({ "key": key, "yes": true })).unwrap();
    wait(|| names(a).len() == 2 && names(b).len() == 2);
}

/// Link computer on two fresh engines whose peer nodes never started (no yes to the notice, no linked computer, no
/// room): the code is made, used, answered and confirmed through the bridge, and both still list each other after a
/// restart, so the clicks were the yes the next start reads.
#[test]
fn linking_two_fresh_computers_starts_their_peers_on_demand() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let (av, bv) = (Arc::new(MemVault::default()), Arc::new(MemVault::default()));
    let boot = || {
        (
            start(&root.path().join("a"), &net, av.clone(), "Aster"),
            start(&root.path().join("b"), &net, bv.clone(), "Birch"),
        )
    };
    let (a, b) = boot();
    assert!(!started(&a) && !started(&b), "control: nothing started yet");
    link(&a, &b);
    stop(b);
    stop(a);

    let (a, b) = boot();
    assert!(
        started(&a) && started(&b),
        "a linked computer starts its peers"
    );
    assert_eq!(names(&a).len(), 2);
    assert_eq!(names(&b).len(), 2);
    stop(b);
    stop(a);
}

/// The display name Settings saves is the name friends, rooms and the person's other computers see: saved before the
/// node runs, it is the node's name once it starts; saved while it runs, at once; and it outlives a restart.
#[test]
fn the_display_name_is_the_name_peers_see() {
    let root = tempfile::tempdir().unwrap();
    let (net, vault) = (MemNetwork::new(), Arc::new(MemVault::default()));
    let boot = || start(root.path(), &net, vault.clone(), "Aster");
    let save = save_name;
    let name = |app: &crate::boot::Booted| {
        let peers = app.api.live.get().unwrap().peers.get().unwrap();
        peers.with(|m| Ok(m.me().name.clone())).unwrap()
    };
    let a = boot();
    save(&a, "Ada");
    call(&a, "devices_pair", json!({})).unwrap();
    assert_eq!(name(&a), "Ada", "saved before the node started");
    save(&a, "Ada Lovelace");
    assert_eq!(name(&a), "Ada Lovelace", "saved while it runs");
    stop(a);
    let a = boot();
    call(&a, "devices_pair", json!({})).unwrap();
    assert_eq!(name(&a), "Ada Lovelace", "after a restart");
    stop(a);
}

/// Every device action that needs the node starts it instead of answering that peer chats are not started: an answer
/// to a request that is not there is that refusal, not the node's absence.
#[test]
fn device_actions_on_a_fresh_engine_never_say_peers_are_not_started() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    let not_started = |r: Result<Value, String>| r.is_err_and(|e| e.contains("not started"));
    for (method, args) in [
        ("devices_answer", json!({ "request": "nope", "yes": false })),
        ("devices_confirm", json!({ "key": "00", "yes": false })),
        ("devices_link_again", json!({})),
    ] {
        assert!(!not_started(call(&a, method, args)), "{method}");
    }
    assert!(started(&a));
    stop(a);
}

/// Settings takes up to 64 characters; a card carries at most 80 bytes. A name of 27 CJK characters (81 bytes) still
/// links two computers: the card carries the most of it that fits.
#[test]
fn a_display_name_of_wide_characters_still_links_computers() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    let long = char::from_u32(0x4e2d).unwrap().to_string().repeat(27);
    save_name(&a, &long);
    save_name(&b, &long);
    link(&a, &b);
    stop(b);
    stop(a);
}

/// Asking for a code or checking one says yes to the peer notice, but only for input that could be one: a malformed
/// pairing code or an unsafe SSH host is refused before anything is recorded, and a restart still finds no yes.
#[test]
fn malformed_link_input_never_records_the_yes_to_the_peer_notice() {
    let root = tempfile::tempdir().unwrap();
    let (net, vault) = (MemNetwork::new(), Arc::new(MemVault::default()));
    let boot = || start(root.path(), &net, vault.clone(), "Aster");
    // Starts the node without a yes (answering a link needs none), then reads the yes it loaded.
    let consented = |app: &crate::boot::Booted| {
        let _ = call(app, "devices_link_again", json!({}));
        let peers = app.api.live.get().unwrap().peers.get().unwrap();
        peers.with(|m| Ok(m.consented())).unwrap()
    };
    let a = boot();
    for (method, args) in [
        ("devices_link", json!({ "code": "not a code" })),
        ("devices_link", json!({ "code": "x".repeat(300) })),
        (
            "devices_link_over_ssh",
            json!({ "host": "-oProxyCommand=calc" }),
        ),
        ("devices_link_over_ssh", json!({ "host": "box; rm -rf /" })),
    ] {
        assert!(call(&a, method, args.clone()).is_err(), "{method} {args}");
    }
    assert!(!consented(&a), "no yes for malformed input");
    stop(a);
    let a = boot();
    assert!(!consented(&a), "nor after a restart");
    // Positive control: asking for a code is the yes, and it is on record.
    call(&a, "devices_pair", json!({})).unwrap();
    stop(a);
    let a = boot();
    assert!(consented(&a), "a code asked for is the yes");
    stop(a);
}

/// A code asked for while this computer is still reaching its relay waits for it, as a room link does, instead of
/// failing at once with "Still reaching the relay".
#[test]
fn a_pairing_code_asked_for_before_the_relay_answers_waits_for_it() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    net.set_relay(Some(0));
    let a = start(root.path(), &net, Arc::default(), "Aster");
    let later = net.clone();
    let reach = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        later.set_relay(Some(3));
    });
    let code = call(&a, "devices_pair", json!({}));
    reach.join().unwrap();
    assert!(code.is_ok_and(|c| c["link"].is_string()));
    stop(a);
}

/// A rename shows in a room already shared: the room's roster keeps the name the person joined with, and the snapshot
/// the host and its guest read shows the name the person goes by now.
#[test]
fn a_rename_shows_in_a_room_already_shared() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let tid = (a.api.store.lock().unwrap())
        .create_thread("Review", "codex", None)
        .unwrap();
    let thread = tid.to_string();
    let guest = crate::room_tests::join_session(&a, &b, &thread);
    let host = |app: &crate::boot::Booted, thread: &Value| {
        call(app, "session.snapshot", json!({ "thread": thread })).unwrap()["host"].clone()
    };
    let thread = json!(thread);
    assert_eq!(
        host(&a, &thread),
        "Aster",
        "control: the name it joined with"
    );
    save_name(&a, "Ada Lovelace");
    assert_eq!(host(&a, &thread), "Ada Lovelace");
    assert_eq!(host(&b, &guest), "Ada Lovelace");
    stop(b);
    stop(a);
}

/// A name peer chats could not take is said, not dropped: the save answers why (here the node has stopped). A save
/// that leaves the profile alone is not asked about it.
#[test]
fn a_rename_peer_chats_could_not_take_is_reported() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    call(&a, "devices_pair", json!({})).unwrap();
    a.api.live.get().unwrap().peers.get().unwrap().shutdown();
    let save = |patch: Value| call(&a, "settings.save", json!({ "patch": patch }));
    let renamed = save(json!({ "profile": { "name": "Ada" } }));
    assert!(renamed.is_err_and(|e| e.contains("not connected")));
    save(json!({ "theme": "dark" })).unwrap();
}

/// Under Computers, Check only previews and Link asks only with a device code it previewed: a room invitation or a
/// friend code is refused at Check, however often, and Link with it never asks to join.
#[test]
fn a_room_or_friend_code_under_computers_is_refused_and_never_joins() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let tid = (a.api.store.lock().unwrap())
        .create_thread("Review", "codex", None)
        .unwrap();
    let room = call(
        &a,
        "room.invite.create",
        json!({ "thread": tid.to_string(), "consent": true }),
    )
    .unwrap();
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let friend = seq_shell::peers::commands::create_invite(
        &a.api,
        peers,
        "friend".into(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    for made in [room, friend] {
        let code = made["link"].as_str().unwrap();
        for submit in [false, false, true] {
            let r = call(
                &b,
                "devices_link",
                json!({ "code": code, "submit": submit }),
            );
            assert!(r.is_err(), "{code} submit {submit}: {r:?}");
            if !submit {
                assert!(r.is_err_and(|e| e.contains("not a pairing code")));
            }
        }
    }
    // A join would wait on the host for its yes.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        call(&a, "room.state", json!({})).unwrap()["pending"],
        json!([])
    );
    let joins = peers.with(|m| Ok(m.pending_joins())).unwrap();
    assert!(joins.is_empty(), "{joins:?}");
    let guest = b.api.live.get().unwrap().peers.get().unwrap();
    assert!(
        !guest.with(|m| Ok(m.consented())).unwrap(),
        "a code only checked is no yes"
    );
    stop(b);
    stop(a);
}

/// The agent kinds `app` lists for itself (`this`) or for the computer linked to it.
fn agents(app: &crate::boot::Booted, this: bool) -> Vec<String> {
    devices(app)["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["this"] == this)
        .expect("the computer is still linked")["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["provider"].as_str().unwrap().to_string())
        .collect()
}

fn choices(app: &crate::boot::Booted, patch: Value) {
    call(app, "settings.save", json!({"patch":patch})).unwrap();
}

#[test]
fn headless_connect_offers_all_shipped_visible_providers_and_respects_limits() {
    let ids: Vec<_> = sequence_core::providers::builtin_registry()
        .shown()
        .providers
        .into_iter()
        .map(|p| p.id)
        .collect();
    let mut expected = ids.clone();
    expected.sort();
    for restricted in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let detected = ids.clone();
        let app = crate::room_tests::start_detecting(
            root.path(),
            &MemNetwork::new(),
            Arc::default(),
            "Server",
            move || {
                detected
                    .iter()
                    .map(|id| sequence_core::detect::DetectedCli {
                        kind: id.clone(),
                        name: id.clone(),
                        path: fake_bin("fake-codex"),
                    })
                    .collect()
            },
        );
        let live = app.api.live.get().unwrap();
        if restricted {
            live.headless_providers.set(vec!["pi".into()]).unwrap();
        }
        crate::boot::start_peers(
            live,
            app.peer_start.clone().unwrap(),
            crate::connect::Client::headless().mode,
        )
        .unwrap();
        let mut actual = agents(&app, true);
        actual.sort();
        if restricted {
            assert_eq!(actual, ["pi"]);
        } else {
            assert_eq!(actual, expected);
        }
        stop(app);
    }
}

#[test]
fn headless_connect_keeps_detected_offers_without_desktop_settings() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let server = start(&root.path().join("server"), &net, Arc::default(), "Server");
    let desktop = start(&root.path().join("desktop"), &net, Arc::default(), "Desk");
    use crate::connect::Client;
    for (app, mode) in [
        (&server, Client::headless().mode),
        (&desktop, Client::default().mode),
    ] {
        crate::boot::start_peers(
            app.api.live.get().unwrap(),
            app.peer_start.clone().unwrap(),
            mode,
        )
        .unwrap();
    }
    assert!(agents(&desktop, true).is_empty());
    assert_eq!(agents(&server, true), ["codex"]);
    stop(desktop);
    stop(server);
}

#[test]
fn a_slow_cli_scan_never_keeps_a_removed_provider_available() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    use std::time::Duration;
    let root = tempfile::tempdir().unwrap();
    let pause = Arc::new(AtomicBool::new(false));
    let armed = pause.clone();
    let (entered, scan) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = sequence_core::sync::Mutex::new(wait);
    let app = crate::room_tests::start_detecting(
        root.path(),
        &MemNetwork::new(),
        Arc::default(),
        "Desk",
        move || {
            if armed.swap(false, Ordering::SeqCst) {
                entered.send(()).unwrap();
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
            }
            vec![sequence_core::detect::DetectedCli {
                kind: "codex".into(),
                name: "codex".into(),
                path: fake_bin("fake-codex"),
            }]
        },
    );
    choices(&app, json!({"added":["codex","claude"]}));
    call(&app, "devices_pair", json!({})).unwrap();
    assert_eq!(agents(&app, true), ["codex"]);
    pause.store(true, Ordering::SeqCst);
    let api = app.api.clone();
    let removal = std::thread::spawn(move || {
        crate::views::settings(&api, Some(&json!({"hidden":["removed:codex"]}))).unwrap();
    });
    scan.recv_timeout(Duration::from_secs(10)).unwrap();
    let during = agents(&app, true);
    release.send(()).unwrap();
    removal.join().unwrap();
    assert!(agents(&app, true).is_empty());
    assert!(
        during.is_empty(),
        "still offered during detection: {during:?}"
    );
    stop(app);
}

#[test]
fn completing_a_managed_install_reoffers_an_already_selected_provider() {
    let root = tempfile::tempdir().unwrap();
    let app = start(root.path(), &MemNetwork::new(), Arc::default(), "Desk");
    choices(&app, json!({"added":["codex"]}));
    call(&app, "devices_pair", json!({})).unwrap();
    assert_eq!(agents(&app, true), ["codex"]);
    // The previously missing CLI is now detectable. No preference changed during reinstall.
    let live = app.api.live.get().unwrap();
    live.peers
        .get()
        .unwrap()
        .with(|m| {
            m.set_device_agents(vec![]);
            Ok(())
        })
        .unwrap();
    let progress = |phase: &str| {
        let payload = json!({"provider":"codex","phase":phase});
        let frame = crate::event_frame(
            &app.api,
            seq_shell::provider_install::INSTALL_PROGRESS_TOPIC,
            payload.clone(),
        );
        assert_eq!(frame["params"]["payload"], payload);
    };
    progress("failed");
    assert!(agents(&app, true).is_empty());
    progress("succeeded");
    wait(|| agents(&app, true) == ["codex"]);
    stop(app);
}

#[test]
fn linked_offers_follow_provider_choices_on_both_sides() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    call(
        &b,
        "account",
        json!({"provider":"codex","label":"CLI","model":"default"}),
    )
    .unwrap();
    b.api
        .store
        .lock()
        .unwrap()
        .set_kv("accounts.adopted", "codex")
        .unwrap();
    assert!(!started(&a) && !started(&b));
    link(&a, &b);
    for app in [&a, &b] {
        assert!(agents(app, true).is_empty());
    }
    for (local, remote) in [(&a, &b), (&b, &a)] {
        choices(local, json!({"added":["codex"],"hidden":["codex"]}));
        wait(|| agents(remote, false) == ["codex"]);
        choices(local, json!({"hidden":["removed:codex"]}));
        assert!(agents(local, true).is_empty());
        wait(|| agents(remote, false).is_empty());
        choices(local, json!({"hidden":[]}));
        wait(|| agents(remote, false) == ["codex"]);
        choices(local, json!({"added":[]}));
        wait(|| agents(remote, false).is_empty());
    }
    let account = call(
        &a,
        "accounts_add",
        json!({"provider":"codex","label":"Work","kind":"cli"}),
    )
    .unwrap();
    wait(|| agents(&b, false) == ["codex"]);
    choices(&b, json!({"added":["codex"]}));
    wait(|| agents(&a, false) == ["codex"]);
    // Even with an explicit account, an unreadable removal list must withdraw the offer.
    a.api
        .store
        .lock()
        .unwrap()
        .set_kv("desktop.preferences", r#"{"hidden":false}"#)
        .unwrap();
    choices(&a, json!({"added":[]}));
    wait(|| agents(&b, false).is_empty());
    assert_eq!(agents(&a, false), ["codex"]);
    choices(&a, json!({"hidden":[]}));
    wait(|| agents(&b, false) == ["codex"]);
    call(&a, "accounts_remove", json!({"account_id":account["id"]})).unwrap();
    wait(|| agents(&b, false).is_empty());
    assert_eq!(agents(&a, false), ["codex"]);
    stop(b);
    stop(a);
}

/// A linked computer offers the agent CLIs its app detected (fakes here), never what the machine running it has on
/// PATH: each side lists only its own fake, on a computer with every CLI installed or with none (CI).
#[test]
fn a_linked_computer_offers_the_agents_its_app_detected() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let (a, b) = (
        start_with(
            &root.path().join("a"),
            &net,
            Arc::default(),
            "Aster",
            "gemini",
            fake_bin("fake-acp"),
        ),
        start(&root.path().join("b"), &net, Arc::default(), "Birch"),
    );
    for app in [&a, &b] {
        choices(app, json!({"added":["codex","gemini"]}));
    }
    link(&a, &b);
    assert_eq!(agents(&a, true), ["gemini"]);
    assert_eq!(agents(&b, true), ["codex"]);
    wait(|| agents(&a, false) == ["codex"] && agents(&b, false) == ["gemini"]);
    stop(b);
    stop(a);
}

/// The other computer's key as `a` lists it.
fn other_key(a: &crate::boot::Booted) -> String {
    devices(a)["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["this"] == false)
        .unwrap()["key"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The approvals Home shows on `app` that a linked computer's run raised.
fn remote_pending(app: &crate::boot::Booted) -> Vec<Value> {
    call(app, "home", json!({})).unwrap()["pending"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| {
            q["item"]["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("device:"))
        })
        .cloned()
        .collect()
}

/// Every event `app` said since the last call, kept in `seen`.
fn heard(app: &crate::boot::Booted, seen: &mut Vec<(String, Value)>) {
    while let Ok(e) = app.events.try_recv() {
        seen.push(e);
    }
}

/// How many `peers://device_question` events `seen` holds (Home reloads on each).
fn said(seen: &[(String, Value)]) -> usize {
    seen.iter()
        .filter(|(t, _)| t == "peers://device_question")
        .count()
}

/// `a` asks the linked computer's fake Gemini (ACP) in Ask mode for a run that asks to delete a file, bound to a fresh thread on `a`.
fn ask_remote(a: &crate::boot::Booted) -> i64 {
    let tid = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread("Remote", "gemini", None)
        .unwrap();
    let key = other_key(a);
    // The linked computer's roster says which agents it runs; an ask before it is refused.
    wait(|| {
        devices(a)["devices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["key"] == key && d["agents"].as_array().is_some_and(|g| !g.is_empty()))
    });
    let peers = a.api.live.get().unwrap().peers.get().unwrap().clone();
    peers
        .with(|m| {
            m.device_ask(
                &key,
                "gemini",
                "approve leaving plan mode",
                sequence_core::approval::Mode::Ask,
                Some((tid, "task-remote".into())),
                None,
                seq_shell::peers::commands::now_ms(),
            )
        })
        .unwrap();
    tid
}

/// B2: a question a linked computer's run raises reaches this computer's Home in `pending`, bound to the thread
/// that asked, with only Deny and a one-time Approve; an answer from another thread, a choice it cannot carry or a
/// forged id sends nothing and leaves it waiting; Approve answers it once, and it leaves Home.
#[test]
fn a_linked_computers_question_reaches_home_and_is_answered_once() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let (a, b) = (
        start_with(
            &root.path().join("a"),
            &net,
            Arc::default(),
            "Aster",
            "gemini",
            fake_bin("fake-acp"),
        ),
        start_with(
            &root.path().join("b"),
            &net,
            Arc::default(),
            "Birch",
            "gemini",
            fake_bin("fake-acp"),
        ),
    );
    choices(&a, json!({"added":["gemini"]}));
    link(&a, &b);
    // `b` joined with `a`'s code, so `a` runs what `b` asks.
    let (a, b) = (b, a);
    let work = root.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    call(&b, "devices_set_folder", json!({ "folder": work })).unwrap();
    assert!(remote_pending(&a).is_empty(), "control: nothing asked yet");
    call(&b, "settings.save", json!({"patch":{"added":["gemini"]}})).unwrap();
    let tid = ask_remote(&a);
    // Control: the engine holds the question (`device_questions`); Home must show the same one.
    wait(|| {
        call(&a, "device_questions", json!({}))
            .unwrap()
            .as_array()
            .is_some_and(|q| !q.is_empty())
    });
    wait(|| !remote_pending(&a).is_empty());
    let pending = remote_pending(&a);
    assert_eq!(pending.len(), 1, "{pending:?}");
    let q = &pending[0];
    let id = q["item"]["id"].as_str().unwrap().to_string();
    assert_eq!(q["item"]["thread_id"], json!(tid), "{q}");
    assert_eq!(q["vendor"], false, "{q}");
    assert!(
        q["once"].is_string(),
        "no Always allow for a linked computer: {q}"
    );
    assert_eq!(
        q["device"]["name"],
        devices(&a)["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["this"] == false)
            .unwrap()["name"],
        "{q}"
    );
    assert!(
        q["item"]["label"].as_str().is_some_and(|l| !l.is_empty()),
        "{q}"
    );
    // The desktop sends the thread as a string.
    let answer = |thread: i64, id: &str, decision: &str| {
        call(
            &a,
            "answer",
            json!({ "thread": thread.to_string(), "id": id, "decision": decision }),
        )
    };
    // Fail closed: another thread, a choice it cannot carry, a forged id.
    assert!(answer(tid + 1, &id, "allow").is_err());
    for decision in ["always", "reply", "decline", "maybe"] {
        assert!(answer(tid, &id, decision).is_err(), "{decision}");
    }
    assert!(answer(tid, &format!("{id}x"), "allow").is_err());
    assert!(answer(tid, "device:forged:r:q", "deny").is_err());
    assert_eq!(
        remote_pending(&a).len(),
        1,
        "still waiting after refused answers"
    );
    // Local control: the same route still answers nothing that is not open here.
    assert!(answer(tid, "q-not-here", "allow").is_err());
    let mut seen = Vec::new();
    heard(&a, &mut seen);
    let arrived = said(&seen);
    assert!(arrived >= 1, "its arrival is said, so Home reloads");
    answer(tid, &id, "allow").unwrap();
    wait(|| remote_pending(&a).is_empty());
    // The yes reached the run on the other computer: its agent left plan mode.
    wait(|| {
        heard(&a, &mut seen);
        seen.iter().any(|(t, v)| {
            t == "peers://device_run" && v["events"].to_string().contains("Left plan mode.")
        })
    });
    assert!(said(&seen) > arrived, "its answer is said, so Home reloads");
    // The desktop withdraws a resolved card by thread and id even when Home cannot reload.
    for kind in ["approval_resolved", "approval"] {
        let (_, payload) = seen
            .iter()
            .find(|(topic, v)| {
                topic == "thread://event" && v["thread_id"] == tid && v["event"]["type"] == kind
            })
            .expect(kind);
        assert_eq!(payload["event"]["id"], id, "{kind} must match Home");
    }
    assert!(
        answer(tid, &id, "allow").is_err(),
        "a late answer sends nothing"
    );
    stop(b);
    stop(a);
}

/// B2: unlinking the computer a question came from withdraws it from Home, and its answer is refused.
#[test]
fn unlinking_withdraws_a_linked_computers_question_from_home() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let (a, b) = (
        start_with(
            &root.path().join("a"),
            &net,
            Arc::default(),
            "Aster",
            "gemini",
            fake_bin("fake-acp"),
        ),
        start_with(
            &root.path().join("b"),
            &net,
            Arc::default(),
            "Birch",
            "gemini",
            fake_bin("fake-acp"),
        ),
    );
    choices(&a, json!({"added":["gemini"]}));
    link(&a, &b);
    // `b` joined with `a`'s code, so `a` runs what `b` asks.
    let (a, b) = (b, a);
    let work = root.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    call(&b, "devices_set_folder", json!({ "folder": work })).unwrap();
    call(&b, "settings.save", json!({"patch":{"added":["gemini"]}})).unwrap();
    let tid = ask_remote(&a);
    wait(|| !remote_pending(&a).is_empty());
    let id = remote_pending(&a)[0]["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&a, "devices_remove", json!({ "key": other_key(&a) })).unwrap();
    wait(|| remote_pending(&a).is_empty());
    assert!(call(
        &a,
        "answer",
        json!({ "thread": tid.to_string(), "id": id, "decision": "deny" })
    )
    .is_err());
    stop(b);
    stop(a);
}

/// The fake codex that engine `dir` runs, through a wrapper of its own: plain (`FAKE_CODEX_PLAIN`: every turn answers and
/// completes, so no word of a prompt the app built sets off a fixture hook), logging each turn it is given to
/// `dir/turns.jsonl` (two engines in one test process tell apart which of them ran a turn), and holding each turn for
/// the seconds in `dir/hold` while that file exists.
fn logged_codex(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let fake = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-codex")
        .canonicalize()
        .unwrap();
    let fake = seq_clis::strip_verbatim(&fake);
    std::fs::create_dir_all(dir).unwrap();
    let (log, hold) = (dir.join("turns.jsonl"), dir.join("hold"));
    let (cli, body) = if cfg!(windows) {
        (
            dir.join("codex.cmd"),
            format!(
                "@echo off\r\nset \"FAKE_CODEX_PLAIN=1\"\r\nset \"FAKE_PROMPT_LOG={}\"\r\nif exist \"{}\" set /p FAKE_EXEC_HOLD=<\"{}\"\r\npython \"{}\" %*\r\n",
                log.display(),
                hold.display(),
                hold.display(),
                fake.display()
            ),
        )
    } else {
        (
            dir.join("codex"),
            format!(
                "#!/bin/sh\nexport FAKE_CODEX_PLAIN=1 FAKE_PROMPT_LOG='{}'\n[ -f '{}' ] && export FAKE_EXEC_HOLD=\"$(cat '{}')\"\nexec '{}' \"$@\"\n",
                log.display(),
                hold.display(),
                hold.display(),
                fake.display()
            ),
        )
    };
    std::fs::write(&cli, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    (cli, log)
}

/// What an engine's codex was given about one prompt, from its turn log.
#[derive(Debug, Default, PartialEq)]
struct Turns {
    /// Turns that run the prompt: the person's own text on this computer, or a linked computer's peer message of it.
    runs: usize,
    /// The chat-naming asks that quote it: never a run of the work.
    naming: usize,
}

fn turns_with(log: &std::path::Path, text: &str) -> Turns {
    let mut seen = Turns::default();
    let peer = format!(">\n{text}\n</peer-message>");
    for line in std::fs::read_to_string(log).unwrap_or_default().lines() {
        let Some(t) = serde_json::from_str::<Value>(line)
            .ok()
            .and_then(|v| v["text"].as_str().map(str::to_owned))
        else {
            continue;
        };
        if t.starts_with("Name this chat") {
            seen.naming += usize::from(t.contains(&format!("<request>{text}</request>")));
        } else if t == text || t.contains(&peer) {
            seen.runs += 1;
        }
    }
    seen
}

#[test]
fn removing_a_provider_while_waiting_for_slots_stops_both_the_turn_and_its_namer() {
    // Agent slots belong to the whole process. No parallel test may return a slot mid-assertion.
    const CHILD: &str = "NOVA_TEST_ISOLATED_PROVIDER_SLOTS";
    if std::env::var_os(CHILD).is_none() {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        sequence_core::process::hide_console(&mut cmd);
        let out = cmd.args(["--exact", "device_tests::removing_a_provider_while_waiting_for_slots_stops_both_the_turn_and_its_namer"])
            .env(CHILD, "1")
            .output().unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && log.contains("1 passed"),
            "{log}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (cli, log) = logged_codex(&root.path().join("bin"));
    let app = start_with(
        root.path(),
        &MemNetwork::new(),
        Arc::default(),
        "Aster",
        "codex",
        cli,
    );
    let pick = |added: &[&str]| {
        call(&app, "settings.save", json!({"patch":{"added":added}})).unwrap();
    };
    let send = |text: &str| -> i64 {
        call(
            &app,
            "send",
            json!({"project":root.path(),"model":"gpt-6-sol","effort":"high","text":text}),
        )
        .unwrap()
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
    };
    let status = |id| {
        app.api
            .store
            .lock()
            .unwrap()
            .thread(id)
            .unwrap()
            .unwrap()
            .status
    };
    pick(&["codex"]);
    let pool = sequence_core::agent_slots::global();
    let held: Vec<_> = std::iter::from_fn(|| pool.try_acquire(u32::MAX)).collect();
    let denied = "Check spacing after removal";
    let tid = send(denied);
    // The turn waits under its thread id and the standalone title session under zero.
    wait(|| pool.is_waiting(tid) && pool.is_waiting(0));
    pick(&[]);
    drop(held);
    let mut events = Vec::new();
    wait(|| {
        heard(&app, &mut events);
        matches!(status(tid).as_str(), "done" | "failed")
            && events
                .iter()
                .any(|(topic, row)| topic == "thread://renamed" && row["thread_id"] == tid)
    });
    assert!(!log.exists(), "neither session received a prompt");
    assert_eq!(status(tid), "failed");
    pick(&["codex"]);
    let allowed = "Check spacing after adding again";
    let next = send(allowed);
    wait(|| status(next) == "done" && turns_with(&log, allowed).naming == 1);
    // A local turn can prepend packed context. The linked-run counter matches bare or peer-wrapped text only.
    let prompts = std::fs::read_to_string(&log).unwrap();
    let texts: Vec<Value> = prompts
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(
        texts
            .iter()
            .filter(|p| p["text"].as_str().unwrap().ends_with(allowed))
            .count(),
        1,
        "{texts:?}"
    );
}

/// The composer's `send` with `machine` set (`v2_send_prompt` under it) starts a new thread's turn on that linked
/// computer and nowhere else. An unknown key, a computer that does not offer the agent and an offline computer are
/// refused with no thread made on either side and no turn run; a linked, online computer that offers it runs the turn
/// once with its own codex, in a member run of its own that ends done, and its terminal receipt settles this computer's
/// task and its thread as completed. A receipt the link drops on the way arrives once the link is back.
#[test]
fn a_prompt_for_a_linked_computer_runs_there_or_is_refused_with_nothing_made() {
    let root = tempfile::tempdir().unwrap();
    // Canonical, so the folder Birch picks and the one Aster names are one spelling (macOS `/var` is `/private/var`).
    let root = seq_clis::strip_verbatim(&root.path().canonicalize().unwrap());
    let net = MemNetwork::new();
    let (codex_a, turns_a) = logged_codex(&root.join("a-bin"));
    let (codex_b, turns_b) = logged_codex(&root.join("b-bin"));
    let a = start_with(
        &root.join("a"),
        &net,
        Arc::default(),
        "Aster",
        "codex",
        codex_a,
    );
    let b = start_with(
        &root.join("b"),
        &net,
        Arc::default(),
        "Birch",
        "codex",
        codex_b,
    );
    for app in [&a, &b] {
        choices(app, json!({"added":["codex"]}));
    }
    link(&a, &b);
    // Only the computer that executes the prompt needs a local provider.
    call(&b, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
    call(
        &a,
        "settings.save",
        json!({"patch":{"hidden":["removed:codex"]}}),
    )
    .unwrap();
    // Birch runs what its links send in a folder it picked: without one it holds the prompt.
    let work = root.join("b").join("work");
    std::fs::create_dir_all(&work).unwrap();
    call(
        &b,
        "devices_set_folder",
        json!({ "folder": work.to_string_lossy() }),
    )
    .unwrap();
    let birch = || {
        devices(&a)["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["this"] == false)
            .cloned()
            .unwrap()
    };
    wait(|| {
        let row = birch();
        row["online"] == true
            && row["pair_number"].is_null()
            && row["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    let key = birch()["key"].as_str().unwrap().to_owned();
    let send = |machine: &str, model: &str, text: &str| {
        call(
            &a,
            "send",
            json!({
                "project": work.to_string_lossy(),
                "machine": machine,
                "model": model,
                "effort": "high",
                "text": text,
                "worktree": false,
            }),
        )
    };
    let threads = |app: &crate::boot::Booted| app.api.store.lock().unwrap().threads().unwrap();
    // Each count is taken before the send it guards, so a refusal that made something fails here.
    let refused = |why: &str, text: &str, go: &dyn Fn() -> Result<Value, String>| {
        let before = (threads(&a).len(), threads(&b).len());
        assert_eq!(before, (0, 0), "{why}: earlier threads could still sync");
        let r = go();
        assert!(r.as_ref().is_err_and(|e| e.contains(why)), "{why}: {r:?}");
        // Room for anything the refused send would have started on its own.
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(threads(&a).len(), before.0, "{why}: a thread was made here");
        assert_eq!(
            threads(&b).len(),
            before.1,
            "{why}: a thread was made there"
        );
        assert_eq!(
            turns_with(&turns_a, text),
            Turns::default(),
            "{why}: a turn ran here"
        );
        assert_eq!(
            turns_with(&turns_b, text),
            Turns::default(),
            "{why}: a turn ran there"
        );
    };
    refused("unlinked", "to nobody", &|| {
        send(&"ab".repeat(32), "gpt-6-sol", "to nobody")
    });
    refused("does not offer claude", "to claude", &|| {
        send(&key, "claude-sonnet-4-6[1m]", "to claude")
    });

    // Check offline refusal before an accepted turn can leave sync frames queued across the cut.
    let id = |app: &crate::boot::Booted| {
        let peers = app.api.live.get().unwrap().peers.get().unwrap();
        peers.with(|m| Ok(m.key())).unwrap()
    };
    net.cut(id(&a), id(&b));
    wait(|| birch()["online"] == false);
    refused("offline", "while it sleeps", &|| {
        send(&key, "gpt-6-sol", "while it sleeps")
    });
    assert!(net.mend(id(&a), id(&b)));
    wait(|| birch()["online"] == true);

    // This computer's record of a task it sent: the new thread's one child, and the task that child carries.
    let task_of = |tid: i64| {
        let kids: Vec<_> = threads(&a)
            .into_iter()
            .filter(|t| t.parent_id == Some(tid))
            .collect();
        assert!(kids.len() <= 1, "one task thread under {tid}: {kids:?}");
        let kid = kids.into_iter().next()?;
        let task = a
            .api
            .store
            .lock()
            .unwrap()
            .remote_task(&format!("remote-{}", kid.id))
            .unwrap()
            .expect("the task thread carries its task");
        Some((kid, task))
    };
    let state = |tid: i64| task_of(tid).map(|(_, t)| t.state);
    let settled = |tid: i64, said: &str| {
        let (mirror, task) = task_of(tid).expect("a task thread");
        assert_eq!(
            (task.state.as_str(), task.terminal_outcome.as_deref()),
            ("completed", Some("completed")),
            "the receipt settles the task as completed"
        );
        assert_eq!(task.peer_key.as_deref(), Some(key.as_str()));
        assert_eq!(mirror.status, "done");
        let rows = a
            .api
            .store
            .lock()
            .unwrap()
            .messages(mirror.id, 0, 200)
            .unwrap();
        assert!(
            rows.iter().all(|m| m.kind != "error"),
            "the task thread holds an error: {rows:?}"
        );
        assert!(
            rows.iter().any(|m| m.role == "agent"
                && m.kind == "text"
                && m.body.contains("got: ")
                && m.body.contains(said)),
            "the task thread holds Birch's answer: {rows:?}"
        );
    };
    // Birch's member runs: one per prompt its links send, in the folder it picked.
    let members = || -> Vec<sequence_core::store::Thread> {
        threads(&b)
            .into_iter()
            .filter(|t| t.kind == "member")
            .collect()
    };
    let new_member = |before: &[i64]| {
        let fresh: Vec<_> = members()
            .into_iter()
            .filter(|t| !before.contains(&t.id))
            .collect();
        assert_eq!(fresh.len(), 1, "one member run on Birch: {fresh:?}");
        assert_eq!(fresh[0].project.as_deref(), Some(&*work.to_string_lossy()));
        fresh[0].clone()
    };

    // Positive control: the same send to a computer that is linked, online and offers codex runs there, to the end.
    let said = "Your task: say hi from Birch";
    let before: Vec<i64> = members().iter().map(|t| t.id).collect();
    let tid: i64 = send(&key, "gpt-6-sol", said)
        .unwrap()
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        matches!(
            a.api.run_route(tid),
            seq_shell::peers::devices::RunRoute::Machine(d) if d.key == key
        ),
        "the new thread is not pinned to Birch"
    );
    wait(|| state(tid).is_some_and(|s| s != "pending"));
    settled(tid, said);
    let run = new_member(&before);
    assert_eq!(
        run.status, "done",
        "Birch's member run ended {}",
        run.status
    );
    assert_eq!(
        turns_with(&turns_b, said).runs,
        1,
        "Birch's codex ran the turn once"
    );
    assert_eq!(
        turns_with(&turns_a, said).runs,
        0,
        "this computer ran the turn"
    );
    // Naming is the sender's own chat, never work Birch runs.
    assert_eq!(turns_with(&turns_b, said).naming, 0);

    // Recovery: the link drops while Birch runs a turn, so its receipt cannot cross; it settles once the link is back.
    std::fs::write(root.join("b-bin").join("hold"), "1.5").unwrap();
    let again = "Your task: say bye from Birch";
    let before: Vec<i64> = members().iter().map(|t| t.id).collect();
    let tid = send(&key, "gpt-6-sol", again)
        .unwrap()
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    wait(|| turns_with(&turns_b, again).runs == 1);
    net.cut(id(&a), id(&b));
    wait(|| {
        members()
            .iter()
            .any(|t| !before.contains(&t.id) && t.status == "done")
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    let (mirror, task) = task_of(tid).expect("a task thread");
    assert_eq!(task.state, "pending", "a receipt crossed a cut link");
    assert_eq!(mirror.status, "running");
    assert!(net.mend(id(&a), id(&b)));
    wait(|| state(tid).is_some_and(|s| s != "pending"));
    settled(tid, again);
    assert_eq!(new_member(&before).status, "done");
    assert_eq!(
        turns_with(&turns_b, again).runs,
        1,
        "the receipt reran the turn"
    );
    assert_eq!(
        turns_with(&turns_a, again).runs,
        0,
        "this computer ran the turn"
    );
    assert_eq!(turns_with(&turns_a, said).runs, 0);
    stop(b);
    stop(a);
}

#[test]
fn desktop_profile_changes_and_clears_wake_linked_windows() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    link(&a, &b);
    let photo = "data:image/png;base64,AAAA";
    choices(&b, json!({"profile":{"photo":photo}}));
    let mut events = Vec::new();
    heard(&b, &mut events);
    events.clear();
    choices(&a, json!({"profile":{"name":"River","portrait":"black"}}));
    wait(|| {
        call(&b, "settings", json!({})).unwrap()["profile"]
            == json!({"name":"River","portrait":"black","photo":photo})
    });
    heard(&b, &mut events);
    assert!(events
        .iter()
        .any(|(t, p)| t == "settings://changed" && p["kind"] == "settings"));
    choices(&b, json!({"profile":{"photo":photo,"portrait":"purple"}}));
    wait(|| call(&a, "settings", json!({})).unwrap()["profile"] == json!({"portrait":"purple"}));
    stop(b);
    stop(a);
}

#[test]
fn desktop_profile_updates_the_live_peer_and_its_room_card() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    let guest = start(&root.path().join("guest"), &net, Arc::default(), "Cedar");
    link(&a, &b);
    let peers = b.api.live.get().unwrap().peers.get().unwrap();
    let name = || peers.with(|m| Ok(m.me().name.clone())).unwrap();
    let thread = call(&b, "channel", json!({"name":"Planning"})).unwrap();
    let card = || room_card_name(&b, &guest, &thread);
    assert_eq!(card(), "Birch");
    for expected in ["River", "Lake", "Birch"] {
        if expected == "Birch" {
            choices(&a, json!({"profile":{}}));
        } else {
            save_name(&a, expected);
        }
        wait(|| name() == expected);
        assert_eq!(card(), expected);
    }
    let db = b.api.store.lock().unwrap();
    assert!(!db
        .mem_ops_since(&db.mem_device().unwrap(), 0)
        .unwrap()
        .iter()
        .any(|op| op.body.contains("desktop.profile")));
    drop(db);
    stop(guest);
    stop(b);
    stop(a);
}

#[test]
fn desktop_profile_matching_public_name_before_first_link_keeps_the_peer_choice() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    save_name(&a, "Aster");
    save_name(&a, "River");
    assert!(!started(&a));
    call(&a, "devices_pair", json!({})).unwrap();
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let name = || peers.with(|m| Ok(m.me().name.clone())).unwrap();
    assert_eq!(name(), "River");
    choices(&a, json!({"profile":{}}));
    assert_eq!(name(), "Aster");
    stop(a);
}

#[test]
fn desktop_profile_local_name_never_becomes_a_peer_name() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    save_name(&a, "A/B");
    call(&a, "devices_pair", json!({})).unwrap();
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let name = || peers.with(|m| Ok(m.me().name.clone())).unwrap();
    assert_eq!(name(), "Aster");
    save_name(&a, "River");
    assert_eq!(name(), "River");
    save_name(&a, "A/B");
    assert_eq!(name(), "Aster");
    assert_eq!(
        call(&a, "settings", json!({})).unwrap()["profile"]["name"],
        "A/B"
    );
    stop(a);
}

#[test]
fn desktop_profile_clear_restores_the_local_peer_choice_across_restart() {
    let root = tempfile::tempdir().unwrap();
    let (net, vault) = (MemNetwork::new(), Arc::new(MemVault::default()));
    let boot = || {
        let app = start(root.path(), &net, vault.clone(), "Aster");
        call(&app, "devices_pair", json!({})).unwrap();
        app
    };
    let a = boot();
    a.api
        .live
        .get()
        .unwrap()
        .peers
        .get()
        .unwrap()
        .with(|m| m.set_name("Willow", 1))
        .unwrap();
    save_name(&a, "River");
    stop(a);
    let a = boot();
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let name = || peers.with(|m| Ok(m.me().name.clone())).unwrap();
    assert_eq!(name(), "River");
    choices(&a, json!({"profile":{}}));
    assert_eq!(name(), "Willow");
    stop(a);
}

fn room_card_name(b: &crate::boot::Booted, guest: &crate::boot::Booted, thread: &Value) -> Value {
    let invite = call(
        b,
        "room.invite.create",
        json!({"thread":thread,"consent":true}),
    )
    .unwrap();
    let offer = call(
        guest,
        "room.invite.preview",
        json!({"code":invite["code"],"consent":true}),
    )
    .unwrap();
    call(b, "room.invite.revoke", json!({"id":invite["id"]})).unwrap();
    offer["maker"]["name"].clone()
}

#[test]
fn desktop_profile_unreadable_on_upgrade_cannot_publish_a_private_name() {
    for raw in ["{", r#"{"profile":false}"#, r#"{"profile":{"name":42}}"#] {
        unreadable_profile(raw);
    }
}

#[test]
fn desktop_profile_invalid_strings_are_not_evidence_of_an_independent_peer_name() {
    for name in ["", " A/B ", "A\nB"] {
        unreadable_profile(&json!({"profile":{"name":name}}).to_string());
    }
}

fn unreadable_profile(raw: &str) {
    let root = tempfile::tempdir().unwrap();
    let (net, vault) = (MemNetwork::new(), Arc::new(MemVault::default()));
    let boot = || start(&root.path().join("a"), &net, vault.clone(), "Aster");
    let guest = start(&root.path().join("guest"), &net, Arc::default(), "Cedar");
    let a = boot();
    let thread = call(&a, "channel", json!({"name":"Planning"})).unwrap();
    assert_eq!(room_card_name(&a, &guest, &thread), "Aster");
    // An older desktop copied a local name before its preferences became unreadable.
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    peers.with(|m| m.set_name("A/B", 1)).unwrap();
    a.api
        .store
        .lock()
        .unwrap()
        .set_kv("desktop.preferences", raw)
        .unwrap();
    stop(a);

    let a = boot();
    assert!(!started(&a), "automatic startup exposed the legacy peer");
    let result = call(
        &a,
        "room.invite.create",
        json!({"thread":thread,"consent":true}),
    );
    assert!(
        result.is_err(),
        "a new invitation must wait for profile repair"
    );
    assert!(!started(&a));
    {
        let db = a.api.store.lock().unwrap();
        assert_eq!(db.kv("desktop.preferences").unwrap().as_deref(), Some(raw));
        if raw == "{" {
            db.set_kv("desktop.preferences", r#"{"profile":{"name":"A/B"}}"#)
                .unwrap();
        }
    }
    let profile = call(&a, "settings", json!({})).unwrap()["profile"].clone();
    if raw == r#"{"profile":false}"# {
        choices(&a, json!({"profile":{"portrait":"black"}}));
    } else if raw != "{" {
        save_name(&a, "River");
        assert_eq!(room_card_name(&a, &guest, &thread), "River");
        choices(&a, json!({"profile":{}}));
    }
    assert_eq!(room_card_name(&a, &guest, &thread), "Me");
    assert!(profile.is_null() || profile.is_object());
    assert!(profile["name"].is_null() || profile["name"].is_string());
    stop(a);
    stop(guest);
}

#[test]
fn desktop_profile_upgrade_repairs_room_cards_before_the_first_invitation() {
    upgrade_peer(None, json!({"name":"A/B","portrait":"black"}), "Me");
}

#[test]
fn desktop_profile_clear_before_upgrade_cannot_restore_the_old_private_name() {
    // A clear used to leave the old name on the peer. Check both the first invite and a later clear.
    for profile in [json!({}), json!({"portrait":"black"})] {
        upgrade_peer(None, profile.clone(), "Me");
        upgrade_peer(Some("River"), profile.clone(), "Me");
        upgrade_peer(Some("C/D"), profile, "Me");
    }
}

#[test]
fn desktop_profile_upgrade_rename_before_peer_start_cannot_capture_a_private_fallback() {
    upgrade_peer(
        Some("River"),
        json!({"name":"A/B","portrait":"black"}),
        "Me",
    );
}

#[test]
fn desktop_profile_private_edit_cannot_erase_a_distinct_preexisting_peer_alias() {
    upgrade_peer(Some("A/B"), json!({"name":"C/D"}), "A/B");
    upgrade_peer(Some("A/B"), json!({"name":"River"}), "A/B");
}

fn upgrade_peer(before: Option<&str>, profile: Value, fallback: &str) {
    let root = tempfile::tempdir().unwrap();
    let (net, vault) = (MemNetwork::new(), Arc::new(MemVault::default()));
    let dir = root.path().join("a");
    let boot = || start(&dir, &net, vault.clone(), "Aster");
    let prefs = json!({"profile":profile,"theme":"dark"});
    // Main wrote the raw preferences and called set_name without recording a fallback.
    let old = boot();
    old.api
        .store
        .lock()
        .unwrap()
        .set_kv("desktop.preferences", &prefs.to_string())
        .unwrap();
    let path = dir.join("data/peers");
    let peers = old.peer_start.as_ref().unwrap()(&path);
    peers.with(|m| m.set_name("A/B", 1)).unwrap();
    peers.shutdown();
    drop(old);
    let persisted = |name: &str| {
        let db = seq_shell::peers::store::PeerDb::open(&path.join("peers.db")).unwrap();
        for key in ["me", "profile"] {
            assert_eq!(db.get::<Value>(key).unwrap().unwrap()["name"], name);
        }
        assert_eq!(db.get::<String>("desktop.fallback").unwrap(), None);
    };
    persisted("A/B");
    let a = boot();
    assert!(!started(&a));
    let mut expected = prefs["profile"].clone();
    if let Some(name) = before {
        save_name(&a, name);
        expected = json!({"name":name});
    }
    call(&a, "devices_pair", json!({})).unwrap();
    let guest = start(&root.path().join("guest"), &net, Arc::default(), "Cedar");
    let thread = call(&a, "channel", json!({"name":"Planning"})).unwrap();
    let first = if before == Some("River") {
        "River"
    } else {
        fallback
    };
    assert_eq!(room_card_name(&a, &guest, &thread), first);
    stop(a);
    let a = boot();
    call(&a, "devices_pair", json!({})).unwrap();
    let card = || room_card_name(&a, &guest, &thread);
    if before != Some("River") {
        assert_eq!(card(), fallback);
        persisted(fallback);
        let settings = call(&a, "settings", json!({})).unwrap();
        assert_eq!(settings["profile"], expected);
        assert_eq!(settings["theme"], "dark");
        save_name(&a, "River");
    }
    assert_eq!(card(), "River");
    save_name(&a, "Lake");
    assert_eq!(card(), "Lake");
    choices(&a, json!({"profile":{}}));
    assert_eq!(card(), fallback);
    stop(a);
    persisted(fallback);
    stop(guest);
}

#[test]
fn desktop_profile_private_name_survives_first_link_and_boot() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let vault = Arc::new(MemVault::default());
    let boot = || start(&root.path().join("a"), &net, vault.clone(), "Aster");
    let a = boot();
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    let profile =
        |app: &crate::boot::Booted| call(app, "settings", json!({})).unwrap()["profile"].clone();
    save_name(&a, "River");
    save_name(&a, "A/B");
    assert!(!started(&a));
    link(&a, &b);
    wait(|| profile(&b)["name"] == "River");
    assert_eq!(profile(&a)["name"], "A/B");
    choices(&b, json!({"profile":{"name":"Lake","portrait":"black"}}));
    wait(|| profile(&a)["portrait"] == "black");
    assert_eq!(profile(&a)["name"], "A/B");
    stop(a);
    let a = boot();
    assert!(started(&a));
    choices(&b, json!({"profile":{"name":"Pond","portrait":"purple"}}));
    wait(|| profile(&a)["portrait"] == "purple");
    assert_eq!(profile(&a)["name"], "A/B");
    save_name(&a, "Brook");
    wait(|| profile(&b)["name"] == "Brook");
    stop(b);
    stop(a);
}

#[test]
fn shared_project_edits_reach_linked_windows_without_provider_changes() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    link(&a, &b);
    choices(&a, json!({"added":["codex"]}));
    let mark = json!({"pattern":"cube","tone":"--mark-azure"});
    choices(&a, json!({"projectStyles":{"marks":{"name:nova":mark}}}));
    let read = |app: &crate::boot::Booted| call(app, "settings", json!({})).unwrap();
    wait(|| read(&b)["projectStyles"]["marks"]["name:nova"] == mark);
    assert!(read(&b)["added"].is_null());
    choices(
        &b,
        json!({"projectStyles":{"names":{"name:nova":"Nova Studio"}}}),
    );
    wait(|| read(&a)["projectStyles"]["names"]["name:nova"] == "Nova Studio");
    assert_eq!(read(&a)["projectStyles"]["marks"]["name:nova"], mark);
    for bad in [
        json!({"names":{"folder:/private/nova":"Nova"}}),
        json!({"marks":{"name:nova":{"pattern":"cube","tone":"red"}}}),
    ] {
        assert!(call(&a, "settings.save", json!({"patch":{"projectStyles":bad}})).is_err());
    }
    stop(b);
    stop(a);
}
