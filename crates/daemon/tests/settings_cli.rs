//! `seqd settings`: the settings, search and notifications commands round trip through the binary over a throwaway
//! store (docs/CORE-API.md "Settings, search and notifications for the Pilots redesign").
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-settings-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// One `seqd settings` call: whether it exited 0, and what it printed.
fn settings(data: &PathBuf, cmd: &str, args: Value) -> (bool, Value) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .args(["settings", cmd, &args.to_string(), "--data"])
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
fn app_settings_round_trip_through_seqd_settings() {
    let data = tmpdir("app");
    let w = {
        let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
        s.create_workspace("Naid Labs", "me").unwrap().id
    };
    let (ok, m) = settings(
        &data,
        "app_settings_set",
        json!({ "patch": { "daily_spend_limit": 40, "tools_enabled": { "github": true, "gmail": true } } }),
    );
    assert!(ok, "{m}");
    let (ok, a) = settings(
        &data,
        "app_settings_set",
        json!({ "workspace": w, "patch": { "tools_enabled": { "gmail": false } } }),
    );
    assert!(ok, "{a}");
    assert_eq!(a["values"]["daily_spend_limit"], 40);
    assert_eq!(
        a["source"]["tools_enabled"],
        json!({ "github": "main", "gmail": "workspace" })
    );
    let (ok, e) = settings(
        &data,
        "app_settings_set",
        json!({ "patch": { "theme": "sepia" } }),
    );
    assert!(!ok);
    assert_eq!(e["error"]["code"], "invalid");
    let (ok, e) = settings(&data, "app_settings_get", json!({ "workspace": "ghost" }));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "not_found");
    let (ok, e) = settings(&data, "no_such_command", json!({}));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "unknown_command");
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn search_round_trips_through_seqd_settings() {
    let data = tmpdir("search");
    let t = {
        let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Free tier stays small, 3 seats max")
            .unwrap();
        s.remember("global", "tiers", "Keep a free tier", "claude")
            .unwrap();
        t
    };
    let (ok, f) = settings(&data, "search", json!({ "query": "free tier" }));
    assert!(ok, "{f}");
    assert_eq!(f["total"], 2);
    let (ok, f) = settings(
        &data,
        "search",
        json!({ "query": "free", "scope": { "thread_id": t }, "kinds": ["message"] }),
    );
    assert!(ok, "{f}");
    assert_eq!(
        (f["total"].as_u64(), f["items"][0]["title"].as_str()),
        (Some(1), Some("You"))
    );
    let (ok, e) = settings(&data, "search", json!({ "query": "x", "kinds": ["runs"] }));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "invalid");
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn notifications_round_trip_through_seqd_settings() {
    let data = tmpdir("notify");
    {
        let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
        s.put_held(
            "a1",
            "r1",
            None,
            "scout",
            "merge",
            "Merge pricing-editor to main",
            &json!(null),
            0,
        )
        .unwrap();
    }
    let (ok, page) = settings(&data, "notifications_list", json!({}));
    assert!(ok, "{page}");
    assert_eq!(
        (page["unread"].as_u64(), page["items"][0]["kind"].as_str()),
        (Some(1), Some("waiting"))
    );
    let (ok, r) = settings(&data, "notifications_mark_read", json!({ "all": true }));
    assert!(ok, "{r}");
    assert_eq!(r, json!({ "unread": 0 }));
    let (ok, n) = settings(
        &data,
        "notify_settings_set",
        json!({ "routes": { "run_finished": "off" } }),
    );
    assert!(ok, "{n}");
    assert_eq!(settings(&data, "notify_settings_get", json!({})).1, n);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn export_all_writes_a_zip_through_seqd_settings() {
    let data = tmpdir("export");
    let zip = data.join("export.zip");
    {
        let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Draft the tiers").unwrap();
    }
    let (ok, e) = settings(
        &data,
        "export_all",
        json!({ "path": zip.to_string_lossy() }),
    );
    assert!(ok, "{e}");
    let bytes = std::fs::read(&zip).unwrap();
    assert_eq!(e["bytes"].as_u64(), Some(bytes.len() as u64));
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert_eq!(e["files"], 8);
    let (ok, e) = settings(
        &data,
        "export_all",
        json!({ "path": data.join("x.txt").to_string_lossy() }),
    );
    assert!(!ok);
    assert_eq!(e["error"]["code"], "invalid");
    let _ = std::fs::remove_dir_all(data);
}
