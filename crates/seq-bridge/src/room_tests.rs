use crate::{
    boot::{self, Booted, Paths},
    rpc,
};
use seq_shell::peers::{commands, net::MemNetwork, testing::MemVault};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) fn start(
    dir: &Path,
    net: &MemNetwork,
    vault: Arc<MemVault>,
    name: &'static str,
) -> Booted {
    start_with(dir, net, vault, name, "codex", fake_bin("fake-codex"))
}

/// The fake agent CLI `bin` in tests/fixtures/fake-bins, as this platform starts it.
pub(crate) fn fake_bin(bin: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(bin)
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// [`start`] with the program `path` detected as this engine's `kind` agent CLI.
pub(crate) fn start_with(
    dir: &Path,
    net: &MemNetwork,
    vault: Arc<MemVault>,
    name: &'static str,
    kind: &'static str,
    path: PathBuf,
) -> Booted {
    start_detecting(dir, net, vault, name, move || {
        vec![sequence_core::detect::DetectedCli {
            kind: kind.into(),
            name: kind.into(),
            path: path.clone(),
        }]
    })
}

pub(crate) fn start_detecting(
    dir: &Path,
    net: &MemNetwork,
    vault: Arc<MemVault>,
    name: &'static str,
    detect: impl Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync + 'static,
) -> Booted {
    let net = net.clone();
    boot::boot_with(
        boot::open_store(Paths {
            store: dir.join("app"),
            data: dir.join("data"),
            home: dir.to_owned(),
            guard_id: None,
        })
        .unwrap(),
        Some(Box::new(detect)),
        Arc::new(move |dir| {
            let net = net.clone();
            commands::start_with(
                dir,
                &*vault,
                Box::new(move |id, _| Ok(Box::new(net.join(id.key())))),
                name,
                None,
            )
        }),
        false,
    )
    .unwrap()
}

pub(crate) fn call(app: &Booted, method: &str, args: Value) -> Result<Value, String> {
    rpc::dispatch(
        &app.api,
        Default::default(),
        Default::default(),
        app.peer_start.clone(),
        method,
        args,
    )
}
pub(crate) fn state(app: &Booted) -> Value {
    call(app, "room.state", json!({})).unwrap()
}
#[track_caller]
pub(crate) fn wait(mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "room did not converge"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}
pub(crate) fn isolated(app: &Booted) {
    app.api
        .live
        .get()
        .unwrap()
        .peers
        .get()
        .unwrap()
        .with(|m| {
            assert!(m.circle_keys().is_empty());
            assert!(m.answering_keys().is_empty());
            Ok(())
        })
        .unwrap()
}
fn messages(app: &Booted, thread: &Value) -> Vec<String> {
    app.api
        .store
        .lock()
        .unwrap()
        .transcript(thread.as_str().unwrap().parse().unwrap(), 100)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect()
}
pub(crate) fn stop(app: Booted) {
    let peers = app.api.live.get().unwrap().peers.get().unwrap();
    peers.shutdown();
    assert!(
        !peers.running(),
        "shutdown must release the machine before reopening"
    );
    drop(app);
}
#[test]
fn room_review_owner_can_post_after_sharing_a_coding_thread() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    let thread = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread_as("Code", "codex", None, "project", None)
        .unwrap()
        .to_string();
    call(
        &a,
        "room.invite.create",
        json!({"thread":thread,"consent":true}),
    )
    .unwrap();
    call(&a, "post", json!({"thread":thread,"text":"hello"})).unwrap();
    assert_eq!(messages(&a, &json!(thread)), ["hello"]);
    stop(a);
}

#[test]
fn room_review_immediate_acceptance_binds_the_guest_channel() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("a"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("b"), &net, Arc::default(), "Birch");
    let tid = call(&a, "channel", json!({"name":"Planning"})).unwrap();
    let link = call(
        &a,
        "room.invite.create",
        json!({"thread":tid,"consent":true}),
    )
    .unwrap();
    let code = link["code"].as_str().unwrap();
    let offer = call(
        &b,
        "room.invite.preview",
        json!({"code":code,"consent":true}),
    )
    .unwrap();
    // Lose the first response after the maker receives the request.
    b.api
        .live
        .get()
        .unwrap()
        .peers
        .get()
        .unwrap()
        .with(|m| {
            let now = commands::now_ms();
            let seq_shell::peers::Redeemed::Again(ticket) = m.redeem_start(code, true, now)? else {
                panic!("expected a network request")
            };
            assert!(m
                .redeem_finish(ticket, Err("lost reply".into()), now)
                .is_err());
            Ok(())
        })
        .unwrap();
    wait(|| state(&a)["pending"][0]["request"].is_string());
    let request = state(&a)["pending"][0]["request"].clone();
    call(
        &a,
        "room.join.answer",
        json!({"request":request,"yes":true}),
    )
    .unwrap();
    let accepted = call(&b, "room.invite.redeem", json!({"code":code})).unwrap();
    assert_eq!(accepted["reply"], "accepted");
    assert_eq!(state(&b)["rooms"][0]["chat_id"], offer["target"]["chat_id"]);
    stop(b);
    stop(a);
}

#[test]
fn room_link_without_accounts_survives_restart() {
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
    let channel = |app, name| call(app, "channel", json!({"name":name})).unwrap();
    let tid = channel(&a, "Planning");
    assert_eq!(tid, channel(&b, "Private"));
    assert!(state(&a)["notice"].is_string());
    assert!(a.api.live.get().unwrap().peers.get().is_none());
    assert!(call(&a, "room.invite.create", json!({"thread":tid})).is_err());
    let create = || {
        call(
            &a,
            "room.invite.create",
            json!({"thread":tid,"consent":true}),
        )
        .unwrap()
    };
    let revoked = create();
    assert_eq!(
        call(&a, "room.invite.revoke", json!({"id":revoked["id"]})).unwrap(),
        true
    );
    let preview = |link: &Value| {
        call(
            &b,
            "room.invite.preview",
            json!({"code":link,"consent":true}),
        )
    };
    assert!(preview(&revoked["link"]).is_err());
    let device =
        commands::peer_device_code(a.api.live.get().unwrap().peers.get().unwrap(), None).unwrap();
    assert!(preview(&device["link"]).is_err());
    let redeem = |code: &Value| call(&b, "room.invite.redeem", json!({"code":code}));
    assert!(redeem(&device["code"]).is_err());
    assert_eq!(
        call(&a, "room.invite.revoke", json!({"id":device["id"]})).unwrap(),
        false
    );
    let link = call(
        &a,
        "chat_invite_person",
        json!({"chat_id":format!("n{}",tid.as_str().unwrap()),"consent":true}),
    )
    .unwrap();
    assert!(link["link"]
        .as_str()
        .unwrap()
        .starts_with("sequence://join/"));
    assert!(redeem(&link["code"]).is_err());
    let offer = preview(&link["link"]).unwrap();
    assert_eq!(offer["target"]["title"], "Planning");
    assert_ne!(
        offer["target"]["chat_id"],
        format!("n{}", tid.as_str().unwrap())
    );
    assert_eq!(redeem(&link["code"]).unwrap()["reply"], "pending");
    assert!(redeem(&link["code"]).is_err());
    let request = state(&a)["pending"][0]["request"].clone();
    assert!(request.is_string());
    call(
        &a,
        "room.join.answer",
        json!({"request":request,"yes":true}),
    )
    .unwrap();
    wait(|| state(&b)["rooms"][0]["link"] == "online");
    assert!(redeem(&link["code"]).is_err());
    let guest = state(&b)["rooms"][0]["thread"].clone();
    assert_ne!(guest, tid);
    let post = |app: &Booted, thread: &Value, text: &str| {
        call(app, "post", json!({"thread":thread,"text":text})).unwrap()
    };
    post(&a, &tid, "first");
    wait(|| messages(&b, &guest) == ["first"]);
    post(&b, &guest, "second");
    wait(|| messages(&a, &tid) == ["first", "second"]);
    isolated(&a);
    isolated(&b);
    stop(b);
    stop(a);
    let (a, b) = boot();
    wait(|| state(&b)["rooms"][0]["link"] == "online");
    assert_eq!(state(&b)["rooms"].as_array().unwrap().len(), 1);
    assert_eq!(state(&b)["rooms"][0]["thread"], guest);
    post(&b, &guest, "third");
    wait(|| messages(&a, &tid) == ["first", "second", "third"]);
    post(&a, &tid, "fourth");
    wait(|| messages(&b, &guest) == ["first", "second", "third", "fourth"]);
    assert!(messages(&b, &tid).is_empty());
    isolated(&a);
    isolated(&b);
    stop(b);
    stop(a);
}

pub(crate) fn identity(app: &Booted) -> seq_shell::peers::KeyId {
    app.api
        .live
        .get()
        .unwrap()
        .peers
        .get()
        .unwrap()
        .with(|m| Ok(m.key()))
        .unwrap()
}

pub(crate) fn join_session(a: &Booted, b: &Booted, thread: &str) -> Value {
    let link = call(a, "session.share", json!({"thread":thread,"consent":true})).unwrap();
    call(
        b,
        "room.invite.preview",
        json!({"code":link["code"],"consent":true}),
    )
    .unwrap();
    call(b, "room.invite.redeem", json!({"code":link["code"]})).unwrap();
    wait(|| state(a)["pending"][0]["request"].is_string());
    call(
        a,
        "room.join.answer",
        json!({"request":state(a)["pending"][0]["request"],"yes":true}),
    )
    .unwrap();
    wait(|| state(b)["rooms"][0]["link"] == "online");
    state(b)["rooms"][0]["thread"].clone()
}

#[test]
fn coding_snapshot_survives_a_slow_host_and_a_lost_read_during_reconnect() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let tid = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread("Review", "codex", None)
        .unwrap();
    let guest = join_session(&a, &b, &tid.to_string());
    for op in [
        "history.list",
        "history.import",
        "history.batches",
        "history.undo",
    ] {
        let id = guest.as_str().unwrap().parse().unwrap();
        let result = seq_shell::peers::session::dispatch(&b.api, id, op, json!({}));
        assert_eq!(
            result.unwrap_err(),
            "Project history is local to this computer"
        );
    }
    let snapshot = || call(&b, "session.snapshot", json!({"thread":guest}));

    // Simulate a cold store taking longer than a signed control frame stays valid.
    let first = std::thread::scope(|scope| {
        let db = a.api.store.lock().unwrap();
        let read = scope.spawn(snapshot);
        std::thread::sleep(Duration::from_millis(4500));
        db.add_message(tid, "user", "text", "Ready").unwrap();
        drop(db);
        read.join().unwrap()
    });
    assert_eq!(first.unwrap()["messages"][0]["body"], "Ready");

    let (host, member) = (identity(&a), identity(&b));
    net.cut(host, member);
    a.api
        .store
        .lock()
        .unwrap()
        .add_message(tid, "agent", "text", "Back online")
        .unwrap();
    let recovered = std::thread::scope(|scope| {
        let read = scope.spawn(snapshot);
        std::thread::sleep(Duration::from_millis(300));
        assert!(net.mend(host, member));
        read.join().unwrap()
    });
    assert_eq!(recovered.unwrap()["messages"][1]["body"], "Back online");
    stop(b);
    stop(a);
}

#[test]
fn coding_snapshot_merges_later_reads_into_the_same_messages_the_host_sees() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let tid = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread("Review", "codex", None)
        .unwrap();
    let append = |role: &str, body: &str| {
        a.api
            .store
            .lock()
            .unwrap()
            .add_message(tid, role, "text", body)
            .unwrap()
    };
    append("user", "First prompt");
    append("agent", "First reply");
    let thread = tid.to_string();
    let guest = join_session(&a, &b, &thread);
    let same = || {
        let mine = call(&b, "session.snapshot", json!({"thread":guest})).unwrap();
        let host = call(&a, "session.snapshot", json!({"thread":thread})).unwrap();
        assert_eq!(mine["messages"], host["messages"]);
        assert!(mine.get("omitted").is_none());
        mine["messages"].as_array().unwrap().len()
    };
    assert_eq!(same(), 2);
    append("user", "Second prompt");
    append("agent", "Working");
    assert_eq!(same(), 4);
    // The reply grows in place and a third prompt follows it.
    append("agent", " and done");
    append("user", "Third prompt");
    assert_eq!(same(), 5);
    assert_eq!(same(), 5);
    stop(b);
    stop(a);
}

#[test]
fn shared_guest_named_me_cannot_send_owner_chips() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Host");
    call(&a, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
    let b = start(&root.path().join("guest"), &net, Arc::default(), "me");
    let (tid, target, uid) = {
        let db = a.api.store.lock().unwrap();
        let t = db
            .create_thread_as("Review", "codex", None, "chat", root.path().to_str())
            .unwrap();
        let other = db.create_thread("Target", "codex", None).unwrap();
        (
            t,
            other,
            db.room_by_thread_id(other).unwrap().unwrap().room_uid,
        )
    };
    let thread = tid.to_string();
    let guest = join_session(&a, &b, &thread);
    let snapshot = || call(&b, "session.snapshot", json!({"thread":guest})).unwrap();
    call(
        &a,
        "session.member.set_access",
        json!({"thread":thread,"member":snapshot()["me"],"access":"control"}),
    )
    .unwrap();
    let text = format!("settle @thread:{target}");
    let chips = json!([{"thread_uid":uid}]);
    call(
        &b,
        "session.send",
        json!({"thread":guest,"text":text,"mentions":chips}),
    )
    .unwrap();
    wait(|| {
        let view = snapshot();
        view["run_id"].is_null()
            && view["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["body"] == text)
    });
    {
        let db = a.api.store.lock().unwrap();
        assert!(!db.owner_mentions_thread(tid, target).unwrap());
        assert!(db.turn_retry(tid).is_err());
    }
    call(
        &a,
        "send",
        json!({"thread_id":thread,"text":"settle this","model":"","effort":"","mentions":chips}),
    )
    .unwrap();
    wait(|| {
        a.api
            .store
            .lock()
            .unwrap()
            .owner_mentions_thread(tid, target)
            .unwrap()
    });
    // The chip is stored before the run registers. Only trust idle after seeing its reply.
    let owner_replied = |view: &Value| {
        view["messages"].as_array().unwrap().iter().any(|row| {
            row["role"] == "agent" && row["body"].as_str().unwrap().contains("settle this")
        })
    };
    wait(|| owner_replied(&snapshot()));
    wait(|| snapshot()["run_id"].is_null());
    seq_shell::rt::block_on(a.api.live.get().unwrap().close_thread_session(tid));
    let view = snapshot();
    assert!(view["run_id"].is_null(), "the owner turn is still running");
    assert!(owner_replied(&view));
    stop(b);
    stop(a);
}

#[test]
fn coding_session_attaches_mid_turn_and_checks_the_current_seat() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    call(&a, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let tid = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Review",
            "codex",
            None,
            "chat",
            Some(root.path().to_str().unwrap()),
        )
        .unwrap();
    let thread = tid.to_string();
    let append = |role: &str, body: &str| {
        a.api
            .store
            .lock()
            .unwrap()
            .add_message(tid, role, "text", body)
            .unwrap()
    };
    append("user", "Review this change");
    append("agent", "First");
    append("agent", " part");
    call(
        &a,
        "send",
        json!({"thread_id":thread,"text":"hold","model":"","effort":"","permission_mode":"auto"}),
    )
    .unwrap();
    wait(|| {
        let db = a.api.store.lock().unwrap();
        let rows = db.messages(tid, 0, 100).unwrap();
        assert!(
            !rows.iter().any(|m| m.kind == "error" || m.kind == "exit"),
            "{rows:?}"
        );
        rows.iter().filter(|r| r.kind == "text").count() >= 5
    });
    let api = a.api.clone();
    let run = api
        .live
        .get()
        .unwrap()
        .runs
        .lock()
        .unwrap()
        .iter()
        .find(|(_, t)| **t == tid)
        .unwrap()
        .0
        .clone();
    let answered = seq_shell::rt::spawn(async move {
        api.hub
            .ask_person(&run, "Write", json!({"path":"sample.txt"}))
            .await
    });
    wait(|| !a.api.approvals_pending().is_empty());
    let guest = join_session(&a, &b, &thread);
    let snapshot = || call(&b, "session.snapshot", json!({"thread":guest})).unwrap();
    let first = snapshot();
    for field in ["machine", "git", "connectors"] {
        assert!(first["execution"].get(field).is_none(), "{field}");
    }
    assert_eq!(first["messages"][0]["host"], true);
    assert_eq!(first["messages"][1]["body"], "First part");
    assert!(first["run_id"].is_string());
    assert!(first["approvals"][0]["id"].is_string());
    assert!(first["messages"][3]["body"].is_string());
    let last = snapshot();
    assert_eq!(last["messages"], snapshot()["messages"]);
    assert_eq!(
        last["messages"],
        call(&a, "session.snapshot", json!({"thread":thread})).unwrap()["messages"]
    );
    assert_eq!(last["messages"][1]["body"], "First part");
    assert_eq!(last["access"], "view");
    let key = &last["me"];
    let change = |access: &str| {
        call(
            &a,
            "session.member.set_access",
            json!({"thread":thread,"member":key,"access":access}),
        )
        .unwrap()
    };
    let control = |method: &str| {
        call(
            &b,
            method,
            json!({"thread":guest,"text":"Next","run_id":"expired","approval_id":"old","decision":"always"}),
        )
    };
    assert!(control("session.send").is_err());
    assert!(control("session.stop").is_err());
    assert!(control("session.answer").is_err());
    let answer = |decision: &str| {
        call(
            &b,
            "session.answer",
            json!({"thread":guest,"run_id":first["run_id"],"approval_id":first["approvals"][0]["id"],"decision":decision}),
        )
    };
    let halt = || {
        call(
            &b,
            "session.stop",
            json!({"thread":guest,"run_id":first["run_id"]}),
        )
    };
    assert!(answer("allow").is_err());
    assert!(halt().is_err());
    change("control");
    assert!(snapshot()["execution"]["machine"].is_string());
    let queued = || {
        call(
            &a,
            "session.presence",
            json!({"thread":thread,"state":"viewing"}),
        )
        .unwrap()["queue"]
            .clone()
    };
    let retry = || {
        call(
            &b,
            "session.send",
            json!({"thread":guest,"text":"Cancel this", "client_id":"retry-one"}),
        )
        .unwrap()
    };
    retry();
    retry();
    let pending = queued();
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["text"], "Cancel this");
    assert_eq!(pending[0]["author"], "Birch");
    assert!(call(
        &b,
        "session.cancel",
        json!({"thread":guest,"id":pending[0]["id"]})
    )
    .is_err());
    call(
        &a,
        "session.cancel",
        json!({"thread":thread,"id":pending[0]["id"]}),
    )
    .unwrap();
    assert_eq!(snapshot()["receipts"]["retry-one"], "cancelled");
    assert!(queued().as_array().unwrap().is_empty());
    assert!(answer("always").is_err());
    std::thread::scope(|scope| {
        let left = scope.spawn(|| answer("allow"));
        let right = call(
            &a,
            "answer",
            json!({"thread":thread,"id":first["approvals"][0]["id"],"decision":"deny"}),
        );
        assert_ne!(left.join().unwrap().is_ok(), right.is_ok());
    });
    let _ = seq_shell::rt::block_on(answered).unwrap();
    assert!(snapshot()["approvals"].as_array().unwrap().is_empty());
    let api = a.api.clone();
    let run = first["run_id"].as_str().unwrap().to_string();
    let other = seq_shell::rt::spawn(async move {
        api.hub
            .ask_person(&run, "Write", json!({"path":"another.txt"}))
            .await
    });
    wait(|| !a.api.approvals_pending().is_empty());
    let next = snapshot()["approvals"][0]["id"].clone();
    assert!(answer("deny").is_err());
    assert_eq!(
        call(
            &b,
            "session.answer",
            json!({"thread":guest,"run_id":first["run_id"],"approval_id":next,"decision":"allow"})
        )
        .unwrap(),
        true
    );
    assert_eq!(
        seq_shell::rt::block_on(other).unwrap(),
        sequence_core::approval::Decision::Allow
    );
    append("agent", " continued");
    assert!(snapshot()["messages"][3]["body"]
        .as_str()
        .unwrap()
        .ends_with(" continued"));
    std::thread::scope(|scope| {
        let guest_send = scope.spawn(|| {
            call(
                &b,
                "session.send",
                json!({"thread":guest,"text":"Review spacing"}),
            )
        });
        call(
            &a,
            "send",
            json!({"thread_id":thread,"text":"Review labels","model":"","effort":"","permission_mode":"read-only","project":root.path()}),
        )
        .unwrap();
        guest_send.join().unwrap().unwrap();
    });
    halt().unwrap();
    wait(|| {
        let s = snapshot();
        s["messages"].as_array().unwrap().len() >= 8 && s["run_id"].is_null()
    });
    assert_eq!(
        a.api
            .store
            .lock()
            .unwrap()
            .thread_permission_mode(tid)
            .unwrap()
            .1,
        "read-only"
    );
    let final_view = snapshot();
    for prompt in ["Review spacing", "Review labels"] {
        assert_eq!(
            final_view["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["body"] == prompt)
                .count(),
            1
        );
    }
    assert_eq!(
        final_view["messages"],
        call(&a, "session.snapshot", json!({"thread":thread})).unwrap()["messages"]
    );
    call(
        &a,
        "send",
        json!({"thread_id":thread,"text":"hold","model":"","effort":""}),
    )
    .unwrap();
    wait(|| snapshot()["run_id"].is_string());
    assert!(halt().is_err());
    call(
        &b,
        "session.stop",
        json!({"thread":guest,"run_id":snapshot()["run_id"]}),
    )
    .unwrap();
    // Stop acknowledges the interrupt before the previous turn writes its final status.
    // Let it finish before reserving the thread for the queued-turn check below.
    wait(|| snapshot()["run_id"].is_null());
    assert_eq!(snapshot()["access"], "control");
    assert!(control("session.stop").is_err());
    assert!(control("session.answer").is_err());
    call(
        &b,
        "session.presence",
        json!({"thread":guest,"state":"typing"}),
    )
    .unwrap();
    assert_eq!(
        call(&a, "session.snapshot", json!({"thread":thread})).unwrap()["presence"]
            [key.as_str().unwrap()],
        "typing"
    );
    let (host_key, guest_key) = (identity(&a), identity(&b));
    net.cut(host_key, guest_key);
    assert!(
        call(&a, "session.snapshot", json!({"thread":thread})).unwrap()["presence"]
            [key.as_str().unwrap()]
        .is_null()
    );
    append("user", "While away");
    assert!(net.mend(host_key, guest_key));
    let recovered = snapshot();
    assert_eq!(recovered["messages"], snapshot()["messages"]);
    assert_eq!(
        recovered["messages"],
        call(&a, "session.snapshot", json!({"thread":thread})).unwrap()["messages"]
    );
    assert_eq!(
        recovered["messages"].as_array().unwrap().last().unwrap()["body"],
        "While away"
    );
    assert!(call(&a, "home", json!({})).unwrap()["channels"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        call(&b, "home", json!({})).unwrap()["workbench"]["sessions"][guest.as_str().unwrap()],
        "member"
    );
    let authored = call(&a, "detail", json!({"thread":thread})).unwrap();
    assert!(authored["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["author"] == "Birch" && row["body"] == "Review spacing"));
    a.api
        .store
        .lock()
        .unwrap()
        .set_status(tid, "queued")
        .unwrap();
    call(
        &b,
        "session.send",
        json!({"thread":guest,"text":"Wait in line","client_id":"paused"}),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(240));
    assert_eq!(queued()[0]["text"], "Wait in line");
    assert!(snapshot()["run_id"].is_null());
    change("view");
    assert_eq!(snapshot()["receipts"]["paused"], "cancelled");
    a.api.store.lock().unwrap().set_status(tid, "done").unwrap();
    assert!(control("session.send").is_err());
    call(&a, "session.unshare", json!({"thread":thread})).unwrap();
    assert!(control("session.send").is_err());
    assert_eq!(
        a.api
            .store
            .lock()
            .unwrap()
            .thread(tid)
            .unwrap()
            .unwrap()
            .kind,
        "chat"
    );
    stop(b);
    stop(a);
}

#[test]
fn coding_session_host_can_send_and_unshare_when_peers_are_gone() {
    let root = tempfile::tempdir().unwrap();
    let a = start(root.path(), &MemNetwork::new(), Arc::default(), "Aster");
    call(&a, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
    let tid = a
        .api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Review",
            "codex",
            None,
            "chat",
            Some(root.path().to_str().unwrap()),
        )
        .unwrap();
    let thread = tid.to_string();
    call(&a, "session.share", json!({"thread":thread,"consent":true})).unwrap();
    a.api.live.get().unwrap().peers.get().unwrap().shutdown();
    call(
        &a,
        "send",
        json!({"thread_id":thread,"text":"Review","model":"","effort":""}),
    )
    .unwrap();
    call(&a, "session.unshare", json!({"thread":thread})).unwrap();
    assert_eq!(
        a.api.store.lock().unwrap().shared_session_for(tid).unwrap(),
        None
    );
    // The local turn owns a checkpoint subprocess until it finishes.
    wait(|| {
        let row = a.api.store.lock().unwrap().thread(tid).unwrap().unwrap();
        sequence_core::threadstatus::ThreadStatus::Done.is(&row.status)
    });
    stop(a);
}
