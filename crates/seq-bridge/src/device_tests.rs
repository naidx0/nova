use crate::room_tests::{call, start, stop, wait};
use seq_shell::peers::{net::MemNetwork, testing::MemVault};
use serde_json::{json, Value};
use std::sync::Arc;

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

/// The fake codex that engine `dir` runs, through a wrapper that logs each turn it is given to `dir/turns.jsonl`: a
/// log of its own, so two engines in one test process tell apart which of them ran a turn.
fn logged_codex(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let fake = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-codex")
        .canonicalize()
        .unwrap();
    let fake = seq_clis::strip_verbatim(&fake);
    std::fs::create_dir_all(dir).unwrap();
    let log = dir.join("turns.jsonl");
    let (cli, body) = if cfg!(windows) {
        (
            dir.join("codex.cmd"),
            format!(
                "@echo off\r\nset \"FAKE_PROMPT_LOG={}\"\r\npython \"{}\" %*\r\n",
                log.display(),
                fake.display()
            ),
        )
    } else {
        (
            dir.join("codex"),
            format!(
                "#!/bin/sh\nFAKE_PROMPT_LOG='{}' exec '{}' \"$@\"\n",
                log.display(),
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

/// The turns an engine's codex was given that carry `text`, leaving out the chat-naming ask that quotes it.
fn turns_with(log: &std::path::Path, text: &str) -> usize {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["text"].as_str().map(str::to_owned))
        .filter(|t| t.contains(text) && !t.starts_with("Name this chat"))
        .count()
}

/// The composer's `send` with `machine` set (`v2_send_prompt` under it) starts a new thread's turn on that linked
/// computer and nowhere else. An unknown key, a computer that does not offer the agent and an offline computer are
/// refused with no thread made on either side and no turn run; a linked, online computer that offers it runs the turn
/// with its own codex, and this computer's codex never gets it.
#[test]
fn a_prompt_for_a_linked_computer_runs_there_or_is_refused_with_nothing_made() {
    let root = tempfile::tempdir().unwrap();
    // Canonical, so the folder Birch picks and the one Aster names are one spelling (macOS `/var` is `/private/var`).
    let root = seq_clis::strip_verbatim(&root.path().canonicalize().unwrap());
    let net = MemNetwork::new();
    let (codex_a, turns_a) = logged_codex(&root.join("a-bin"));
    let (codex_b, turns_b) = logged_codex(&root.join("b-bin"));
    let a = crate::room_tests::start_with_codex(
        &root.join("a"),
        &net,
        Arc::default(),
        "Aster",
        codex_a,
    );
    let b = crate::room_tests::start_with_codex(
        &root.join("b"),
        &net,
        Arc::default(),
        "Birch",
        codex_b,
    );
    // What a computer offers its links comes from the CLIs on PATH: pin it to codex, never this machine's own.
    for app in [&a, &b] {
        call(app, "devices_pair", json!({})).unwrap();
        let peers = app.api.live.get().unwrap().peers.get().unwrap();
        peers
            .with(|m| {
                m.set_device_agents(vec![("codex".into(), "codex".into(), "codex".into())]);
                Ok(())
            })
            .unwrap();
    }
    link(&a, &b);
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
    let threads = |app: &crate::boot::Booted| app.api.list_threads().unwrap().len();
    let refused = |r: Result<Value, String>, why: &str, text: &str| {
        let (here, there) = (threads(&a), threads(&b));
        assert!(r.as_ref().is_err_and(|e| e.contains(why)), "{why}: {r:?}");
        assert_eq!(threads(&a), here, "{why}: a thread was made here");
        assert_eq!(threads(&b), there, "{why}: a thread was made there");
        assert_eq!(
            turns_with(&turns_a, text) + turns_with(&turns_b, text),
            0,
            "{why}: a turn ran"
        );
    };
    let (here, there) = (threads(&a), threads(&b));
    refused(
        send(&"ab".repeat(32), "gpt-6-sol", "to nobody"),
        "unlinked",
        "to nobody",
    );
    refused(
        send(&key, "claude-sonnet-4-6[1m]", "to claude"),
        "does not offer claude",
        "to claude",
    );
    assert_eq!((threads(&a), threads(&b)), (here, there));

    // Positive control: the same send to a computer that is linked, online and offers codex runs there.
    let said = "Your task: say hi from Birch";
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
    // Whichever codex gets the turn first: it is Birch's, once, and never this computer's.
    wait(|| turns_with(&turns_a, said) + turns_with(&turns_b, said) > 0);
    assert_eq!(turns_with(&turns_a, said), 0, "this computer ran the turn");
    assert_eq!(turns_with(&turns_b, said), 1);
    assert!(threads(&b) > there, "Birch made the thread it ran");

    // Offline: the link drops, as a network fault would, and Birch keeps running.
    let id = |app: &crate::boot::Booted| {
        let peers = app.api.live.get().unwrap().peers.get().unwrap();
        peers.with(|m| Ok(m.key())).unwrap()
    };
    net.cut(id(&a), id(&b));
    wait(|| birch()["online"] == false);
    refused(
        send(&key, "gpt-6-sol", "while it sleeps"),
        "offline",
        "while it sleeps",
    );
    assert_eq!(turns_with(&turns_a, said), 0);
    stop(b);
    stop(a);
}
