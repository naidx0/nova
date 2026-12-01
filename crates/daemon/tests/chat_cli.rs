//! `seqd chat`: the chat back ends' JSON commands round trip through the binary over a throwaway store
//! (docs/CORE-API.md "Chat back ends for the Pilots redesign").
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-chat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// One `seqd chat` call: whether it exited 0, and what it printed.
fn chat(data: &PathBuf, cmd: &str, args: Value) -> (bool, Value) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .args(["chat", cmd, &args.to_string(), "--data"])
        .arg(data)
        .env_remove("SEQUENCE_DB")
        .output()
        .unwrap();
    let out = serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!(
            "{cmd}: not JSON: {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    });
    (o.status.success(), out)
}

#[test]
fn pilots_round_trip_through_seqd_chat() {
    let data = tmpdir("pilots");
    let (ok, d) = chat(
        &data,
        "pilot_defaults_set",
        json!({ "agent": "claude", "permission": "ask_first" }),
    );
    assert!(ok, "{d}");
    let (ok, t) = chat(
        &data,
        "pilot_create",
        json!({ "draft": { "name": "Scout" } }),
    );
    assert!(ok, "{t}");
    assert_eq!(
        (t["id"].as_str(), t["permission"].as_str()),
        (Some("scout"), Some("ask_first"))
    );
    let (ok, t) = chat(
        &data,
        "pilot_set",
        json!({ "id": "scout", "pilot": { "permission": "act_then_tell" } }),
    );
    assert!(ok, "{t}");
    assert_eq!(
        (t["permission"].as_str(), t["approval"].as_str()),
        (Some("act_then_tell"), Some("auto"))
    );
    let (ok, p) = chat(&data, "pilots_pause_all", json!({ "paused": true }));
    assert!(ok, "{p}");
    assert_eq!(p["pilots"], json!(["scout"]));
    let (ok, e) = chat(&data, "pilot_set", json!({ "id": "ghost", "pilot": {} }));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "not_found");
    let (ok, e) = chat(&data, "no_such_command", json!({}));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "unknown_command");
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn threads_goals_queue_and_btw_round_trip_through_seqd_chat() {
    let data = tmpdir("threads");
    let (t, m) = {
        let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Build the pricing editor")
            .unwrap();
        (t, s.add_message(t, "agent", "text", "On it.").unwrap())
    };
    let (ok, u) = chat(&data, "thread_mark_seen", json!({ "thread_id": t }));
    assert!(ok, "{u}");
    assert_eq!(u, json!({ "thread_id": t, "unread": 0, "last_seen_id": m }));
    let (ok, g) = chat(
        &data,
        "goal_set",
        json!({ "thread_id": t, "title": "Pricing editor live", "steps": [{ "text": "Build editor" }] }),
    );
    assert!(ok, "{g}");
    assert_eq!(chat(&data, "goal_get", json!({ "thread_id": t })).1, g);
    let (ok, q) = chat(
        &data,
        "queue_add",
        json!({ "thread_id": t, "text": "Draft the launch email" }),
    );
    assert!(ok, "{q}");
    let (ok, next) = chat(&data, "queue_take_next", json!({ "thread_id": t }));
    assert!(ok);
    assert_eq!(next["text"], "Draft the launch email");
    let (ok, a) = chat(
        &data,
        "turn_aside",
        json!({ "thread_id": t, "prompt": "Is Notion cheaper?" }),
    );
    assert!(ok, "{a}");
    let (ok, r) = chat(
        &data,
        "thread_replies_summary",
        json!({ "message_ids": [m] }),
    );
    assert!(ok, "{r}");
    assert_eq!(r[0]["thread_ids"], json!([a["side_thread_id"]]));
    let (ok, e) = chat(&data, "goal_get", json!({ "thread_id": 4242 }));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "not_found");
    let _ = std::fs::remove_dir_all(data);
}
