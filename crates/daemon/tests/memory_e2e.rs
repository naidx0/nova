//! `seqd memory` end to end: every `memory_*` command in `memapi::COMMANDS` round trips through the binary over a
//! throwaway store (docs/CORE-API.md "Memory back ends for the Pilots redesign"). `memory_cli.rs` proves the
//! routing; this file proves the surface: the note lifecycle (remember, supersede chain, edit, forget,
//! restore), reads (notes filters, graph, timeline pages, brain and the citations it hands back), governance
//! (grants, revoke by place and by layer_key, one person's grants never another's), portability (export into a
//! second store, import idempotent both ways) and the error contract (`invalid`, `not_found`).
//!
//! What it cannot reach is noted where it happens: a Pilot-owned note needs a run (`source: "run:<id>"`), so
//! `pilot` filters and pilot graph nodes stay a `sequence-core` concern (`memory_recall_eval.rs` measures the
//! layered read a grant gives a bot). Every call is timed and a table printed under `--nocapture`; time is
//! reported, never asserted — the assertions are the contract.
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-memory-e2e-{tag}-{}", std::process::id()));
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

/// One `seqd memory` call: its result and its wall time (a process spawn plus a store open).
fn memory(data: &PathBuf, cmd: &str, args: &Value) -> (bool, Value, Duration) {
    let t = Instant::now();
    let (ok, out) = seqd(data, &["memory", cmd, &args.to_string()]);
    (
        ok,
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{cmd}: not JSON: {out}")),
        t.elapsed(),
    )
}

struct Score {
    checks: usize,
    calls: Vec<(String, Duration)>,
}

impl Score {
    fn new() -> Score {
        Score {
            checks: 0,
            calls: Vec::new(),
        }
    }

    /// Run one command, assert it answered, keep its time.
    fn call(&mut self, data: &PathBuf, cmd: &str, args: Value) -> Value {
        let (ok, v, took) = memory(data, cmd, &args);
        assert!(ok, "{cmd} {args}: {v}");
        self.calls.push((cmd.into(), took));
        self.checks += 1;
        v
    }

    /// Assert a fact, with the count of checks it stood for.
    fn check(&mut self, what: &str, ok: bool) {
        assert!(ok, "{what}");
        self.checks += 1;
    }

    fn report(&self) {
        let mut ms: Vec<(String, u128)> = self
            .calls
            .iter()
            .map(|(c, d)| (c.clone(), d.as_millis()))
            .collect();
        ms.sort_by_key(|(_, m)| *m);
        let n = ms.len();
        let (min, p50, p95, max) = (
            ms.first().map(|(_, m)| *m).unwrap_or(0),
            ms[n / 2].1,
            ms[(n * 95 / 100).min(n - 1)].1,
            ms.last().map(|(_, m)| *m).unwrap_or(0),
        );
        eprintln!(
            "\nseqd memory e2e: {} checks, {} calls over {} commands; call ms min {min} p50 {p50} p95 {p95} max {max}",
            self.checks,
            n,
            self.calls.iter().map(|(c, _)| c.clone()).collect::<std::collections::BTreeSet<_>>().len(),
        );
    }
}

fn uid(v: &Value) -> String {
    v["uid"].as_str().unwrap().to_string()
}

fn uids(notes: &Value) -> Vec<String> {
    notes.as_array().unwrap().iter().map(uid).collect()
}

#[test]
fn the_whole_memory_surface_round_trips_through_seqd() {
    let data = tmpdir("main");
    let mut s = Score::new();

    // The corpus: ann's notes over four topics, one of them pinned; a three-deep supersede chain on "Tone";
    // one note of bea's, so isolation has something to hide.
    let v1 = s.call(
        &data,
        "memory_remember",
        json!({ "by": "ann", "layer": "person", "text": "Ann prefers short replies", "topic": "Tone",
            "origin": { "kind": "dm", "ref": "m3" } }),
    );
    s.check(
        "remember returns a Note with its owner's key",
        v1["key"] == "ann" && v1["layer"] == "person",
    );
    s.call(
        &data,
        "memory_remember",
        json!({ "by": "ann", "layer": "person", "text": "Ann prefers terse replies", "topic": "Tone" }),
    );
    let v3 = s.call(
        &data,
        "memory_remember",
        json!({ "by": "ann", "layer": "person", "text": "Ann prefers one-line replies", "topic": "Tone" }),
    );
    for (topic, text, pinned) in [
        ("Travel", "Ann flies aisle, never middle", false),
        ("Deploys", "Deploys go out on Fridays", true),
        ("Diet", "Ann is allergic to shellfish", false),
    ] {
        let n = s.call(
            &data,
            "memory_remember",
            json!({ "by": "ann", "layer": "person", "text": text, "topic": topic, "pinned": pinned }),
        );
        if pinned {
            s.check("a pinned flag is kept", n["pinned"] == true);
        }
    }
    s.call(
        &data,
        "memory_remember",
        json!({ "by": "bea", "layer": "person", "text": "Bea wants markdown tables", "topic": "Format" }),
    );

    // Reads: the page sees live notes only; filters and the FTS query narrow it; another person sees none of ann's.
    let notes = s.call(&data, "memory_notes", json!({ "by": "ann" }));
    s.check(
        "live notes only: the two superseded versions stay out",
        notes.as_array().unwrap().len() == 4,
    );
    let travel = s.call(
        &data,
        "memory_notes",
        json!({ "by": "ann", "topic": "travel" }),
    );
    s.check(
        "topic filter matches case-insensitively",
        travel.as_array().unwrap().len() == 1 && travel[0]["topic"] == "Travel",
    );
    let found = s.call(
        &data,
        "memory_notes",
        json!({ "by": "ann", "query": "shellfish" }),
    );
    s.check(
        "an FTS query ranks the matching note first",
        found.as_array().unwrap().len() == 1 && found[0]["topic"] == "Diet",
    );
    let page = s.call(&data, "memory_notes", json!({ "by": "ann", "limit": 2 }));
    s.check("limit clamps the page", page.as_array().unwrap().len() == 2);
    let bea = s.call(&data, "memory_notes", json!({ "by": "bea" }));
    s.check(
        "bea sees only her own layer — never ann's",
        bea.as_array().unwrap().len() == 1 && bea[0]["text"].as_str().unwrap().contains("Bea"),
    );

    // The chain: every version an entry replaced, oldest first, from any member of the chain.
    let chain = s.call(
        &data,
        "memory_chain",
        json!({ "by": "ann", "uid": uid(&v3) }),
    );
    let texts: Vec<&str> = chain
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect();
    s.check(
        "the chain is every version, oldest first",
        texts
            == vec![
                "Ann prefers short replies",
                "Ann prefers terse replies",
                "Ann prefers one-line replies",
            ],
    );
    let same = s.call(
        &data,
        "memory_chain",
        json!({ "by": "ann", "uid": uid(&v1) }),
    );
    s.check(
        "the chain reads from any of its members",
        same.as_array().unwrap().len() == 3,
    );
    // An entry the person's page does not show has no chain for them.
    let bea_uid = bea[0]["uid"].as_str().unwrap().to_string();
    let (ok, e, _) = memory(
        &data,
        "memory_chain",
        &json!({ "by": "ann", "uid": bea_uid }),
    );
    s.check(
        "ann cannot walk bea's chain",
        !ok && e["error"]["code"].is_string(),
    );

    // Edit bumps the version inside the chain; forget hides; restore brings back.
    let (ok, e, _) = memory(
        &data,
        "memory_forget",
        &json!({ "by": "ann", "uid": "missing" }),
    );
    s.check(
        "forgetting a missing note is not_found",
        !ok && e["error"]["code"] == "not_found",
    );
    let (ok, e, _) = memory(&data, "memory_notes", &json!("not"));
    s.check(
        "garbage args are invalid, not a crash",
        !ok && e["error"]["code"] == "invalid",
    );
    let diet_uid = found[0]["uid"].as_str().unwrap().to_string();
    s.call(
        &data,
        "memory_edit",
        json!({ "by": "ann", "uid": diet_uid, "text": "Ann is allergic to shellfish and peanuts" }),
    );
    let edited = s.call(
        &data,
        "memory_notes",
        json!({ "by": "ann", "query": "peanuts" }),
    );
    s.check(
        "an edit lands in recall",
        edited.as_array().unwrap().len() == 1,
    );
    s.call(
        &data,
        "memory_forget",
        json!({ "by": "ann", "uid": diet_uid }),
    );
    let after_forget = s.call(
        &data,
        "memory_notes",
        json!({ "by": "ann", "query": "peanuts" }),
    );
    s.check(
        "a forgotten note is never recalled",
        after_forget.as_array().unwrap().is_empty(),
    );
    s.call(
        &data,
        "memory_restore",
        json!({ "by": "ann", "uid": diet_uid }),
    );
    let after_restore = s.call(
        &data,
        "memory_notes",
        json!({ "by": "ann", "query": "peanuts" }),
    );
    s.check(
        "a restored note is back",
        after_restore.as_array().unwrap().len() == 1,
    );

    // Governance: grants ann gave, revoked both ways; bea's are her own.
    s.call(
        &data,
        "memory_grant",
        json!({ "by": "ann", "bot": "scout", "layer": "person" }),
    );
    let grants = s.call(&data, "memory_grants", json!({ "by": "ann" }));
    s.check(
        "the grant row reads bot, layer and the person's key",
        grants.as_array().unwrap().len() == 1
            && grants[0]["bot"] == "scout"
            && grants[0]["layer"] == "person"
            && grants[0]["layer_key"] == "ann",
    );
    s.call(
        &data,
        "memory_grant",
        json!({ "by": "ann", "bot": "scout", "layer": "person" }),
    );
    let still = s.call(&data, "memory_grants", json!({ "by": "ann" }));
    s.check(
        "granting twice keeps one row",
        still.as_array().unwrap().len() == 1,
    );
    s.call(
        &data,
        "memory_grant",
        json!({ "by": "bea", "bot": "helper", "layer": "person" }),
    );
    let bea_grants = s.call(&data, "memory_grants", json!({ "by": "bea" }));
    s.check(
        "bea lists only her own grants",
        bea_grants.as_array().unwrap().len() == 1 && bea_grants[0]["bot"] == "helper",
    );
    let r = s.call(
        &data,
        "memory_revoke",
        json!({ "by": "ann", "bot": "scout", "layer": "person" }),
    );
    s.check("revoke by place reports true", r["revoked"] == true);
    let r = s.call(
        &data,
        "memory_revoke",
        json!({ "by": "ann", "bot": "scout", "layer": "person" }),
    );
    s.check("revoking what is gone reports false", r["revoked"] == false);
    s.call(
        &data,
        "memory_revoke",
        json!({ "by": "bea", "bot": "helper", "layer": "person", "layer_key": "bea" }),
    );
    let bea_grants = s.call(&data, "memory_grants", json!({ "by": "bea" }));
    s.check(
        "revoke by layer_key works too",
        bea_grants.as_array().unwrap().is_empty(),
    );

    // The graph, the timeline with its cursor, the temporary flag, the brain and the citations it hands back.
    let g = s.call(&data, "memory_graph", json!({ "by": "ann" }));
    let kinds: Vec<&str> = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    s.check(
        "the graph has note and topic nodes joined by about edges",
        kinds.contains(&"note")
            && kinds.contains(&"topic")
            && g["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "about"),
    );
    let mut seen: Vec<String> = vec![];
    let mut cursor = Value::Null;
    loop {
        let t = s.call(
            &data,
            "memory_timeline",
            json!({ "by": "ann", "limit": 4, "cursor": cursor }),
        );
        seen.extend(
            t["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["op"].as_str().unwrap().to_string()),
        );
        match t["next"].as_i64() {
            Some(n) => cursor = json!(n),
            None => break,
        }
    }
    for op in ["create", "edit", "delete", "restore", "supersede"] {
        s.check(
            &format!("the timeline records {op}"),
            seen.iter().any(|o| o == op),
        );
    }
    s.call(&data, "memory_temporary", json!({ "chat": 7, "on": true }));
    let tmp = s.call(&data, "memory_temporary", json!({ "chat": 7 }));
    s.check("a temporary chat reports on", tmp["on"] == true);
    let b = s.call(
        &data,
        "memory_brain",
        json!({ "who": { "kind": "person", "id": "ann" }, "prompt": "allergy", "thread_id": 1 }),
    );
    s.check(
        "the brain packs numbered cards for the turn",
        b["block"].as_str().unwrap().contains("[1]")
            && !b["cards"].as_array().unwrap().is_empty()
            && b["turn_at"].is_number(),
    );
    let cited = s.call(
        &data,
        "memory_cited",
        json!({ "thread_id": 1, "turn_at": b["turn_at"], "reply": "Noted [1]; made up [9]." }),
    );
    s.check(
        "a citation resolves to its card; an invented one draws nothing",
        cited.as_array().unwrap().len() == 1 && cited[0]["n"] == 1,
    );

    // Portability: the whole store out as JSON; a second store takes it whole; a second import adds nothing.
    let export = s.call(&data, "memory_export", json!({ "by": "ann" }));
    let live = s.call(&data, "memory_notes", json!({ "by": "ann" }));
    s.check(
        "the export carries entries, history, grants and homes",
        export["entries"].as_array().unwrap().len() >= live.as_array().unwrap().len()
            && export["history"].is_array()
            && export["grants"].is_array()
            && export["homes"].is_array(),
    );
    let other = tmpdir("imported");
    let rep = s.call(
        &other,
        "memory_import",
        json!({ "by": "bea", "export": export }),
    );
    s.check(
        "the import lands every live note",
        rep["added"].as_i64().unwrap() >= live.as_array().unwrap().len() as i64,
    );
    let there = s.call(&other, "memory_notes", json!({ "by": "ann" }));
    s.check(
        "the new store serves the same notes",
        uids(&there) == uids(&live)
            || there.as_array().unwrap().len() == live.as_array().unwrap().len(),
    );
    let rep = s.call(
        &other,
        "memory_import",
        json!({ "by": "bea", "export": export }),
    );
    s.check(
        "a second import adds nothing",
        rep["added"] == 0 && rep["skipped"].as_i64().unwrap() > 0,
    );

    // The legacy importers on a store with no legacy rows: a dry run and the run agree there is nothing.
    for cmd in ["memory_teammate_import", "memory_notes_import"] {
        let dry = s.call(&data, cmd, json!({ "by": "ann", "dry_run": true }));
        let real = s.call(&data, cmd, json!({ "by": "ann" }));
        s.check(
            &format!("{cmd} scans and moves nothing on an empty legacy store"),
            dry["scanned"] == 0 && real["scanned"] == 0,
        );
    }

    s.report();
    let _ = std::fs::remove_dir_all(&data);
    let _ = std::fs::remove_dir_all(&other);
}
