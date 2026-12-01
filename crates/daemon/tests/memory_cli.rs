//! `seqd memory`: the memory back ends' JSON commands round trip through the binary over a throwaway store
//! (docs/CORE-API.md "Memory back ends for the Pilots redesign"); any other word keeps the old note list.
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-memory-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn seqd(data: &PathBuf, args: &[&str]) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .args(args)
        .arg("--data")
        .arg(data)
        .env_remove("SEQUENCE_DB")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

fn memory(data: &PathBuf, cmd: &str, args: Value) -> (bool, Value) {
    let (ok, out) = seqd(data, &["memory", cmd, &args.to_string()]);
    (
        ok,
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{cmd}: not JSON: {out}")),
    )
}

#[test]
fn a_note_round_trips_through_seqd_memory() {
    let data = tmpdir("notes");
    let (ok, n) = memory(
        &data,
        "memory_remember",
        json!({ "by": "ann", "layer": "person", "text": "Ann prefers short replies", "topic": "Tone",
            "origin": { "kind": "dm", "ref": "m3" } }),
    );
    assert!(ok, "{n}");
    assert_eq!(
        (n["source_label"].as_str(), n["layer"].as_str()),
        (Some("DM"), Some("person"))
    );
    let (ok, notes) = memory(
        &data,
        "memory_notes",
        json!({ "by": "ann", "query": "replies" }),
    );
    assert!(ok, "{notes}");
    assert_eq!(notes[0]["uid"], n["uid"]);
    let (ok, e) = memory(
        &data,
        "memory_forget",
        json!({ "by": "ann", "uid": "missing" }),
    );
    assert!(!ok);
    assert_eq!(e["error"]["code"], "not_found");
    let (ok, e) = seqd(&data, &["memory", "memory_notes", "{not json"]);
    assert!(!ok && e.contains("\"invalid\""), "{e}");
    // A word that is no command is still the old note list (here: none match).
    let (ok, out) = seqd(&data, &["memory", "replies"]);
    assert!(ok && out.trim().is_empty(), "{out}");
    let _ = std::fs::remove_dir_all(&data);
}
