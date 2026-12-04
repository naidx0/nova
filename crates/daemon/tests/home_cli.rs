//! `seqd home`: the Home and Factory back ends' JSON commands round trip through the binary over a throwaway store, with
//! the spend read from the data folder's `usage.db` (docs/CORE-API.md "Home and Factory back ends for the Pilots
//! redesign").
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const NOW: &str = "2026-11-05T16:00:00Z";

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-home-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// One `seqd home` call at [`NOW`] in UTC: whether it exited 0, and what it printed.
fn home(data: &Path, cmd: &str, args: Value) -> (bool, Value) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .args([
            "home",
            cmd,
            &args.to_string(),
            "--now",
            NOW,
            "--tz",
            "UTC",
            "--data",
        ])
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

fn spent(data: &Path, usd: f64) {
    spent_at(
        data,
        usd,
        NOW.parse::<jiff::Timestamp>().unwrap().as_millisecond() - 60_000,
    );
}

fn spent_at(data: &Path, usd: f64, ts: i64) {
    let u = seq_usage::Usage::open(data.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
    let e = seq_usage::UsageEvent {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: "s".into(),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts,
        input: 10,
        output: 10,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        cost_usd: Some(usd),
        cost_source: seq_usage::CostSource::Log,
        dedupe_key: format!("k{usd}"),
        sidechain: false,
        agent_id: String::new(),
        source: seq_usage::Source::Log,
        request_id: String::new(),
        task_class: seq_usage::RunClass::Unknown,
    };
    assert!(u.insert(&e).unwrap());
}

#[test]
fn home_and_waiting_round_trip_through_seqd_home() {
    let data = tmpdir("waiting");
    let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
    let t = s.create_thread("nova-pricing", "claude", None).unwrap();
    s.set_status(t, "waiting").unwrap();
    drop(s);
    spent(&data, 9.4);
    let (ok, o) = home(&data, "home_overview", json!({}));
    assert!(ok, "{o}");
    assert_eq!(o["stats"]["spend_today_usd"], 9.4);
    assert_eq!(o["usage"]["month_usd"], 9.4);
    assert_eq!(o["waiting"][0]["id"], format!("chat:{t}"));
    let (ok, a) = home(
        &data,
        "waiting_act",
        json!({ "id": format!("chat:{t}"), "action": "open" }),
    );
    assert!(ok, "{a}");
    assert_eq!(
        a["route"],
        json!({ "command": "open", "args": { "thread_id": t } })
    );
    let (ok, e) = home(
        &data,
        "waiting_act",
        json!({ "id": "chat:999", "action": "open" }),
    );
    assert!(!ok);
    assert_eq!(e["error"]["code"], "not_found");
    let (ok, e) = home(&data, "no_such", json!({}));
    assert!(!ok);
    assert_eq!(e["error"]["code"], "unknown_command");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_ticket_filed_into_later_through_seqd_home_is_seen_by_seqd_ticket_and_starts() {
    let data = tmpdir("tickets");
    let (ok, t) = home(
        &data,
        "ticket_create",
        json!({ "title": "Coupon codes", "later": true, "priority": "med" }),
    );
    assert!(ok, "{t}");
    assert_eq!(
        (t["status"].as_str(), t["priority"].as_str()),
        (Some("later"), Some("med"))
    );
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .args(["ticket", "list", "--status", "later", "--json", "--data"])
        .arg(&data)
        .env_remove("SEQUENCE_DB")
        .output()
        .unwrap();
    let listed: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(listed[0]["id"], t["id"], "{listed}");
    let (ok, b) = home(&data, "factory_board", json!({}));
    assert!(ok, "{b}");
    assert_eq!(b["later"][0]["ticket"]["id"], t["id"]);
    let (ok, s) = home(&data, "ticket_start", json!({ "id": t["id"] }));
    assert!(ok, "{s}");
    assert_eq!(s["status"], "queued");
    let _ = std::fs::remove_dir_all(&data);
}

fn fake_agent() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
        .to_string_lossy()
        .into()
}

/// `seqd run <fake agent> [args]` with the store in `data`: exit status, and the JSON lines it printed.
fn run(data: &Path, args: &[&str]) -> (bool, Vec<Value>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .arg("run")
        .arg(fake_agent())
        .args(args)
        .env("SEQUENCE_DATA", data)
        .env("FAKE_AGENT_DELAY", "0")
        .env_remove("SEQUENCE_DB")
        .output()
        .unwrap();
    let lines = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    (o.status.success(), lines)
}

fn exits(lines: &[Value]) -> usize {
    lines.iter().filter(|l| l["type"] == "exit").count()
}

#[test]
fn seqd_run_keeps_to_retries_parallel_runs_and_the_spend_cap() {
    let data = tmpdir("run");
    let (_, failed) = run(&data, &["--fail"]);
    assert_eq!(
        exits(&failed),
        2,
        "a failed run starts once more by default: {failed:?}"
    );
    assert!(home(&data, "runtime_settings_set", json!({ "retry_failed": 0 })).0);
    let (_, once) = run(&data, &["--fail"]);
    assert_eq!(exits(&once), 1, "{once:?}");
    let (ok, done) = run(&data, &[]);
    assert!(ok && exits(&done) == 1, "{done:?}");
    let threads = || {
        sequence_core::Store::open(data.join("sequence.db"))
            .unwrap()
            .threads()
            .unwrap()
            .len()
    };
    let before = threads();
    assert!(home(&data, "runtime_settings_set", json!({ "parallel_runs": 1 })).0);
    let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
    let busy = s.create_thread("busy", "claude", None).unwrap();
    s.set_status(busy, "running").unwrap();
    drop(s);
    let (ok, refused) = run(&data, &[]);
    assert!(!ok);
    assert_eq!(refused[0]["error"]["code"], "busy", "{refused:?}");
    let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
    s.set_status(busy, "done").unwrap();
    drop(s);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    spent_at(&data, 9.4, now - 60_000);
    let (ok, cap) = home(
        &data,
        "spend_cap_set",
        json!({ "usd": 5, "period": "month" }),
    );
    assert!(ok, "{cap}");
    let (ok, refused) = run(&data, &[]);
    assert!(!ok);
    assert_eq!(refused[0]["error"]["code"], "over_cap", "{refused:?}");
    assert_eq!(
        threads(),
        before + 1,
        "a refused run makes no thread (the one more is the busy marker)"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn sandboxes_are_added_changed_and_removed_through_seqd_home() {
    let data = tmpdir("sandboxes");
    let site = data.join("site");
    std::fs::create_dir_all(&site).unwrap();
    let (ok, added) = home(
        &data,
        "sandbox_add",
        json!({ "name": "Site", "folder": site, "setup_script": "pnpm install" }),
    );
    assert!(ok, "{added}");
    assert_eq!(
        (
            added["id"].as_str(),
            added["state"].as_str(),
            added["added"].as_bool()
        ),
        (Some("Site"), Some("needs_setup"), Some(true))
    );
    let (ok, dup) = home(&data, "sandbox_add", json!({ "name": "site" }));
    assert!(!ok);
    assert_eq!(dup["error"]["code"], "conflict", "{dup}");
    let (ok, set) = home(
        &data,
        "sandbox_set",
        json!({ "id": "Site", "name": "Site box", "setup_script": null }),
    );
    assert!(ok, "{set}");
    assert_eq!(
        (set["name"].as_str(), set["state"].as_str()),
        (Some("Site box"), Some("ready"))
    );
    let (_, list) = home(&data, "sandboxes_list", json!({}));
    let ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["local", "Site"], "kept in the store across processes");
    let (ok, left) = home(&data, "sandbox_remove", json!({ "id": "Site" }));
    assert!(ok, "{left}");
    assert_eq!(left.as_array().unwrap().len(), 1);
    let (ok, refused) = home(&data, "sandbox_remove", json!({ "id": "local" }));
    assert!(!ok);
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    let _ = std::fs::remove_dir_all(&data);
}

/// `seqd run` on Skip in a folder of a workspace on Ask runs on Ask: the agent's `cargo test` is asked on stdout and
/// refused on stdin, so it does not run. Control: in a folder of no workspace it runs with no question. (With the default
/// internet setting a run here is held at Auto already, so the workspace's narrower Ask is what shows.)
#[test]
fn seqd_run_in_a_workspace_on_ask_runs_on_ask_whatever_mode_it_was_started_in() {
    use std::io::{BufRead, Write};
    for (tag, held) in [("run-ws-ask", true), ("run-ws-none", false)] {
        let data = tmpdir(tag);
        // Beside the data folder: a run in a folder that holds Nova's own data is refused.
        let folder = tmpdir(&format!("{tag}-project"));
        if held {
            let s = sequence_core::Store::open(data.join("sequence.db")).unwrap();
            let ws = s.create_workspace("Studio", "me").unwrap().id;
            let at = std::fs::canonicalize(&folder).unwrap();
            let at = at.to_string_lossy();
            let at = at.strip_prefix("\\\\?\\").unwrap_or(&at);
            s.workspace_link(&ws, "me", sequence_core::workspaces::LinkKind::Project, at)
                .unwrap();
            s.app_settings_set(Some(&ws), &json!({ "permission": "ask_first" }))
                .unwrap();
        }
        let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut c);
        let mut child = c
            .args(["run", "--mode", "skip", "--rpc"])
            .arg(fake_agent())
            .args(["--approval", "stdio", "--ask", "cargo test"])
            .current_dir(&folder)
            .env("SEQUENCE_DATA", &data)
            .env("FAKE_AGENT_DELAY", "0")
            .env_remove("SEQUENCE_DB")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut answer = child.stdin.take().unwrap();
        let (mut asked, mut ran) = (false, false);
        for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines() {
            let Ok(v) = serde_json::from_str::<Value>(&line.unwrap()) else {
                continue;
            };
            if v["type"] == "approval" {
                asked = true;
                writeln!(answer, "{} deny", v["id"].as_str().unwrap()).unwrap();
            }
            ran |= v["type"] == "step" && v["target"] == "cargo test";
        }
        drop(answer);
        child.wait().unwrap();
        assert_eq!((asked, ran), (held, !held), "{tag}");
    }
}
