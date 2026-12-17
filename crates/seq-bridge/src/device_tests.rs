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

    let code = call(&a, "devices_pair", json!({})).unwrap();
    let link = code["link"].as_str().unwrap();
    // The first use checks the code (the Join sheet's Check); the same code again joins.
    let offer = call(&b, "devices_link", json!({ "code": link })).unwrap();
    assert_eq!(offer["offer"]["target"]["into"], "device", "{offer}");
    let r = call(&b, "devices_link", json!({ "code": link })).unwrap();
    assert_eq!(r["reply"], "pending", "{r}");
    wait(|| {
        devices(&a)["waiting"]
            .as_array()
            .is_some_and(|w| w.len() == 1)
    });
    let request = devices(&a)["waiting"][0]["request"].clone();
    call(
        &a,
        "devices_answer",
        json!({ "request": request, "yes": true }),
    )
    .unwrap();
    wait(|| {
        devices(&b)["confirm"]
            .as_array()
            .is_some_and(|c| c.len() == 1)
    });
    let key = devices(&b)["confirm"][0]["request"].clone();
    call(&b, "devices_confirm", json!({ "key": key, "yes": true })).unwrap();
    wait(|| names(&a).len() == 2 && names(&b).len() == 2);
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
    let save = |app, name: &str| {
        call(
            app,
            "settings.save",
            json!({ "patch": { "profile": { "name": name } } }),
        )
        .unwrap();
    };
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
