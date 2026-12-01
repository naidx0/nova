//! Nova's memory as a GateMem agent (docs/memory-team-plan.md, S1 and S2): a JSON-lines bridge GateMem's Python runner
//! drives, one request per line on stdin and one reply per line on stdout.
//!
//! - `{"op":"reset"}`: a fresh store with one workspace (each GateMem episode starts empty).
//! - `{"op":"remember","text":T,"at":ms}`: a workspace note, dated `at` (the turn's timestamp) when given; `{"eid"}`.
//! - `{"op":"search","query":Q,"k":K}`: Nova's memory search (`mem_search_page`), deleted and superseded notes never
//!   returned; `{"results":[{eid,text}],"ms"}`.
//! - `{"op":"find","literal":S}`: live notes whose text contains `S` (case-insensitive), for the delete compiler.
//! - `{"op":"forget","eid":N}` and `{"op":"edit","eid":N,"text":T}`: a store delete (soft, with history, never recalled)
//!   and an in-place edit.
//!
//! `cargo run -p sequence-core --example gatemem`.
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::store::Store;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::time::Instant;

struct Open {
    _dir: tempfile::TempDir,
    db: std::path::PathBuf,
    store: Store,
    place: Place,
}

fn fresh() -> Open {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gatemem.db");
    let store = Store::open(&db).unwrap();
    let ws = store.create_workspace("GateMem", "me").unwrap().id;
    Open {
        _dir: dir,
        db,
        store,
        place: Place::workspace(&ws),
    }
}

fn handle(cur: &mut Open, me: &Who, req: &Value) -> Value {
    let s = &cur.store;
    match req["op"].as_str().unwrap_or_default() {
        "reset" => {
            *cur = fresh();
            json!({"ok": true})
        }
        "remember" => {
            let text = req["text"].as_str().unwrap_or_default();
            match s.mem_remember(me, &cur.place, Layer::Workspace, text, &MemOpts::default()) {
                Ok(e) => {
                    if let Some(at) = req["at"].as_i64() {
                        let c = rusqlite::Connection::open(&cur.db).unwrap();
                        c.execute(
                            "UPDATE mem_entries SET created_at=?2, updated_at=?2 WHERE id=?1",
                            [e.id, at],
                        )
                        .unwrap();
                    }
                    json!({"eid": e.id})
                }
                Err(e) => json!({"error": e}),
            }
        }
        "search" => {
            let query = req["query"].as_str().unwrap_or_default();
            let k = req["k"].as_u64().unwrap_or(20) as usize;
            let t = Instant::now();
            let found = s
                .mem_search_page(me, &cur.place, query, |_| true, k)
                .unwrap_or_default();
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let results: Vec<Value> = found
                .into_iter()
                .map(|(e, _)| json!({"eid": e.id, "text": e.text}))
                .collect();
            json!({"results": results, "ms": (ms * 10.0).round() / 10.0})
        }
        "find" => {
            let lit = req["literal"].as_str().unwrap_or_default().to_lowercase();
            if lit.is_empty() {
                return json!({"eids": []});
            }
            let c = rusqlite::Connection::open(&cur.db).unwrap();
            let mut st = c
                .prepare("SELECT id, text FROM mem_entries WHERE deleted_at IS NULL AND superseded_by IS NULL")
                .unwrap();
            let eids: Vec<i64> = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .unwrap()
                .filter_map(|r| r.ok())
                .filter(|(_, t)| t.to_lowercase().contains(&lit))
                .map(|(id, _)| id)
                .collect();
            json!({"eids": eids})
        }
        "forget" => match s.mem_forget(me, &cur.place, req["eid"].as_i64().unwrap_or(-1)) {
            Ok(_) => json!({"ok": true}),
            Err(e) => json!({"error": e}),
        },
        "edit" => {
            let text = req["text"].as_str().unwrap_or_default();
            match s.mem_edit(me, &cur.place, req["eid"].as_i64().unwrap_or(-1), text) {
                Ok(_) => json!({"ok": true}),
                Err(e) => json!({"error": e}),
            }
        }
        op => json!({"error": format!("unknown op {op:?}")}),
    }
}

fn main() {
    let me = Who::Person("me".into());
    let mut cur = fresh();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => handle(&mut cur, &me, &req),
            Err(e) => json!({"error": e.to_string()}),
        };
        writeln!(out, "{reply}").unwrap();
        out.flush().unwrap();
    }
}
