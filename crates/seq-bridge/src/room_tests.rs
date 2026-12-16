use crate::{
    boot::{self, Booted, Paths},
    rpc,
};
use seq_shell::peers::{commands, net::MemNetwork, testing::MemVault};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn start(dir: &Path, net: &MemNetwork, vault: Arc<MemVault>, name: &'static str) -> Booted {
    let net = net.clone();
    boot::boot_with(
        Paths {
            store: dir.join("app"),
            data: dir.join("data"),
            home: dir.to_owned(),
            guard_id: None,
        },
        Some(Box::new(Vec::new)),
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

fn call(app: &Booted, method: &str, args: Value) -> Result<Value, String> {
    rpc::dispatch(
        &app.api,
        Default::default(),
        Default::default(),
        app.peer_start.clone(),
        method,
        args,
    )
}
fn state(app: &Booted) -> Value {
    call(app, "room.state", json!({})).unwrap()
}
fn wait(mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "room did not converge"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}
fn isolated(app: &Booted) {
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
fn stop(app: Booted) {
    app.api.live.get().unwrap().peers.get().unwrap().shutdown();
    drop(app);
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
