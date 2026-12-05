//! Connect, usage and CLI-update screens (sequence-next-flows) wired to the core through `seqd`.
//!
//! Every CORE-API command the flows UI calls maps to one `seqd` invocation (`seqd_args`), and
//! `seqd` prints the CORE-API JSON. `seqd clis update` and `seqd watch` print event lines that
//! are forwarded to the webview as Tauri events with the same name and payload, as they arrive.
//! The app never reads credentials or runs a CLI itself: login is the CLI's own PTY flow
//! (returned as a LoginFlow for the UI's terminal), status is the CLI's status command.
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// CORE-API command names the flows UI invokes. Must equal `COMMANDS` in flows/contracts.ts (tested).
pub const COMMANDS: &[&str] = &[
    "accounts_list",
    "accounts_add",
    "accounts_remove",
    "accounts_status",
    "accounts_login",
    "accounts_login_cancel",
    "accounts_detect",
    "accounts_run_env",
    "accounts_pin_thread",
    "accounts_switch_thread",
    "accounts_rename",
    "accounts_sign_out",
    "accounts_defaults",
    "accounts_set_default",
    "accounts_add_endpoint",
    "accounts_test_endpoint",
    "accounts_pin_get",
    "usage_summary",
    "usage_blocks",
    "usage_limits",
    "usage_rescan",
    "usage_hold_chat",
    "usage_release_chat",
    "clis_scan",
    "clis_latest",
    "clis_plan_update",
    "clis_update",
    "clis_pin",
    "clis_unpin",
    "clis_release",
    "clis_check",
    "clis_history",
    "clis_policy_get",
    "clis_policy_set",
    "clis_platform",
    "clis_auth_status",
    "clis_resolve_plan",
    "clis_resolve",
];

/// Event names from CORE-API.md. Must equal `EVENTS` in flows/contracts.ts (tested).
pub const EVENTS: &[&str] = &[
    "accounts://status",
    "accounts://changed",
    "usage://ingested",
    "usage://limits",
    "usage://threshold",
    "usage://limit_hit",
    "clis://update_available",
    "clis://update_progress",
    "clis://updated",
    "clis://update_failed",
    "clis://update_skipped",
];
const OUTCOME_EVENTS: &[&str] = &[
    "clis://updated",
    "clis://update_failed",
    "clis://update_skipped",
];

fn s(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::String(x) => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn need(v: &Value, k: &str) -> Result<String, String> {
    s(v, k).ok_or_else(|| format!("missing argument `{k}`"))
}
const POLICY: &[&str] = &["auto", "ask", "never"];

/// Whether a read's args ask for fresh data (CORE-API: the optional `fresh` on the account and CLI reads).
pub fn wants_fresh(a: &Value) -> bool {
    a.get("fresh").and_then(Value::as_bool) == Some(true)
}

/// CORE-API command + its JSON args -> `seqd` argv (without the binary).
pub fn seqd_args(cmd: &str, a: &Value) -> Result<Vec<String>, String> {
    let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let mut out = match cmd {
        "accounts_list" => v(&["accounts", "list"]),
        "accounts_add" => {
            let mut x = v(&["accounts", "add", &need(a, "provider")?, &need(a, "label")?]);
            if let Some(c) = s(a, "color") {
                x.extend(["--color".into(), c]);
            }
            if a.get("import_default").and_then(Value::as_bool) == Some(true) {
                x.push("--import".into());
            }
            x
        }
        "accounts_remove" => v(&["accounts", "remove", &need(a, "id")?]),
        "accounts_status" => match s(a, "id") {
            Some(id) => v(&["accounts", "status", &id]),
            None => v(&["accounts", "status"]),
        },
        "accounts_login" => v(&["accounts", "login", &need(a, "id")?, "--launch"]),
        "accounts_login_cancel" => v(&["accounts", "login-cancel", &need(a, "id")?]),
        "accounts_detect" => v(&["accounts", "detect"]),
        "accounts_run_env" => v(&["accounts", "env", &need(a, "id")?]),
        "accounts_pin_thread" => v(&[
            "accounts",
            "pin",
            &need(a, "thread_id")?,
            &need(a, "account_id")?,
        ]),
        // Manual, user-confirmed only. Nothing calls this without the confirm sheet.
        "accounts_switch_thread" => v(&[
            "accounts",
            "switch",
            &need(a, "thread_id")?,
            &need(a, "account_id")?,
        ]),
        "accounts_rename" => v(&["accounts", "rename", &need(a, "id")?, &need(a, "label")?]),
        // The CLI's own sign-out (`claude auth logout`, `codex logout`) in that account's home.
        "accounts_sign_out" => v(&["accounts", "sign-out", &need(a, "id")?]),
        "accounts_defaults" => v(&["accounts", "defaults"]),
        // No account clears the scope's default.
        "accounts_set_default" => {
            let mut x = v(&[
                "accounts",
                "default",
                &need(a, "scope")?,
                &need(a, "provider")?,
            ]);
            if let Some(id) = s(a, "account_id") {
                x.push(id);
            }
            x
        }
        // The key never goes here: `add_endpoint` writes it to seqd's stdin (`--key-stdin`).
        "accounts_add_endpoint" => v(&[
            "accounts",
            "add-endpoint",
            &need(a, "provider")?,
            &need(a, "label")?,
            &need(a, "base_url")?,
            "--key-stdin",
        ]),
        "accounts_test_endpoint" => v(&["accounts", "test-endpoint", &need(a, "id")?]),
        "accounts_pin_get" => v(&["accounts", "pin-get", &need(a, "thread_id")?]),
        "usage_summary" => {
            let d = a.get("days").and_then(Value::as_u64).unwrap_or(7);
            if !matches!(d, 7 | 30 | 90) {
                return Err(format!("days must be 7, 30 or 90, got {d}"));
            }
            v(&["usage", "summary", "--days", &d.to_string(), "--no-scan"])
        }
        "usage_blocks" => v(&["usage", "blocks", "--no-scan"]),
        "usage_limits" => v(&["usage", "limits", "--no-scan"]),
        "usage_rescan" => v(&["usage", "rescan"]),
        "usage_hold_chat" => v(&[
            "usage",
            "hold",
            &need(a, "account_id")?,
            &need(a, "thread_id")?,
        ]),
        "usage_release_chat" => v(&["usage", "release", &need(a, "thread_id")?]),
        "clis_scan" => v(&["clis", "scan"]),
        "clis_latest" => match s(a, "tool") {
            Some(t) => v(&["clis", "latest", &t]),
            None => v(&["clis", "latest"]),
        },
        "clis_plan_update" | "clis_update" => {
            let sub = if cmd == "clis_update" {
                "update"
            } else {
                "plan"
            };
            let mut x = v(&["clis", sub, &need(a, "tool")?]);
            if let Some(to) = s(a, "to") {
                x.extend(["--to".into(), to]);
            }
            x
        }
        "clis_resolve_plan" | "clis_resolve" => {
            let mut x = v(&["clis", "resolve", &need(a, "tool")?]);
            if cmd == "clis_resolve_plan" {
                x.push("--plan".into());
            }
            if let Some(to) = s(a, "to") {
                x.extend(["--to".into(), to]);
            }
            x
        }
        "clis_release" => {
            let mut x = v(&["clis", "release", &need(a, "tool")?]);
            if let Some(ver) = s(a, "version") {
                x.extend(["--version".into(), ver]);
            }
            x
        }
        "clis_check" => v(&["clis", "check"]),
        "clis_history" => {
            let mut x = v(&["clis", "history"]);
            if let Some(t) = s(a, "tool") {
                x.push(t);
            }
            if let Some(l) = s(a, "limit") {
                x.extend(["--limit".into(), l]);
            }
            x
        }
        "clis_policy_get" => v(&["clis", "policy"]),
        "clis_policy_set" => {
            let mut x = v(&["clis", "policy"]);
            for k in ["tested", "untested"] {
                if let Some(m) = s(a, k) {
                    if !POLICY.contains(&m.as_str()) {
                        return Err(format!("{k} must be auto, ask or never"));
                    }
                    x.extend([format!("--{k}"), m]);
                }
            }
            x
        }
        "clis_platform" => v(&["clis", "platform"]),
        "clis_auth_status" => {
            let t = need(a, "tool")?;
            if t != "gh" {
                return Err(format!("{t} has no CLI auth status"));
            }
            v(&["clis", "auth", "gh"])
        }
        "clis_pin" => {
            let mut x = vec![
                "clis".to_string(),
                "pin".into(),
                need(a, "tool")?,
                need(a, "version")?,
            ];
            if let Some(r) = s(a, "reason") {
                x.extend(["--reason".into(), r]);
            }
            x
        }
        "clis_unpin" => v(&["clis", "unpin", &need(a, "tool")?]),
        _ => return Err(format!("unknown command {cmd}")),
    };
    for x in &out {
        if x.contains('\0') {
            return Err("bad argument".into());
        }
    }
    out.shrink_to_fit();
    Ok(out)
}

/// Parse one event line into (event, payload). `None` for blanks, junk and unknown events.
pub fn parse_line(line: &str) -> Option<(&'static str, Value)> {
    let v: Value = crate::json_from_str(line.trim()).ok()?;
    let name = v.get("event")?.as_str()?;
    let ev = EVENTS.iter().find(|e| **e == name)?;
    v.get("at")?.as_i64()?;
    Some((ev, v.get("payload")?.clone()))
}

/// Forward every event line as it is read; returns the payload of the last outcome event.
pub fn forward<R: BufRead>(r: R, emit: &mut impl FnMut(&'static str, Value)) -> Option<Value> {
    let mut out = None;
    for line in r.lines().map_while(Result::ok) {
        if let Some((e, p)) = parse_line(&line) {
            if OUTCOME_EVENTS.contains(&e) {
                out = Some(p.clone());
            }
            emit(e, p);
        }
    }
    out
}

/// Runs `seqd <args>` and parses its JSON stdout.
pub fn run_json(seqd: &str, args: &[String]) -> Result<Value, String> {
    run_json_input(seqd, args, None)
}

/// [`run_json`] with `input` written to seqd's stdin (then closed): how a secret reaches seqd, never on its command
/// line, where any process on the machine can read it.
pub fn run_json_input(seqd: &str, args: &[String], input: Option<&str>) -> Result<Value, String> {
    use std::io::Write;
    let mut command = Command::new(seqd);
    sequence_core::process::hide_console(&mut command);
    command
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start seqd: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("seqd did not answer: {e}"))?;
    if !out.status.success() {
        return Err(failure_reason(&out.stderr, &out.stdout, out.status.code()));
    }
    crate::json_from_slice(&out.stdout).map_err(|e| e.to_string())
}

/// Why a `seqd` command failed. `seqd` prints a failure as `{"error": "..."}` on stdout and leaves stderr empty, so
/// reading only stderr gave an empty reason ("Could not start the sign-in:" with nothing after it).
pub fn failure_reason(stderr: &[u8], stdout: &[u8], code: Option<i32>) -> String {
    let err = String::from_utf8_lossy(stderr).trim().to_string();
    if !err.is_empty() {
        return err;
    }
    if let Some(msg) = crate::json_from_slice::<Value>(stdout)
        .ok()
        .and_then(|v| v.get("error")?.as_str().map(str::to_string))
        .filter(|m| !m.is_empty())
    {
        return msg;
    }
    match code {
        Some(c) => format!("seqd stopped with exit code {c} and no message"),
        None => "seqd was stopped before it answered".to_string(),
    }
}

// ---------- one cache for every read the pages share ----------
//
// Every flows command is a `seqd` process. The Settings, Accounts, CLIs, Usage and Control plane pages ask for the
// same reads (accounts_status, clis_scan, clis_latest, usage_summary) and asked again on every visit and after every
// chat turn: about nine spawns per page, 2 to 4.7 s on the owner's machine. Now a read that is still fresh is answered
// from memory, two callers asking for the same read at once share one process, and a write drops the reads it changes.

/// How long a read stays fresh. None: never cached (writes, logins, streams).
pub fn ttl(cmd: &str) -> Option<std::time::Duration> {
    use std::time::Duration as D;
    Some(match cmd {
        "clis_platform" => D::from_secs(24 * 3600),
        "clis_latest" | "clis_release" => D::from_secs(600),
        "clis_scan" | "clis_plan_update" | "clis_resolve_plan" | "clis_history"
        | "clis_policy_get" | "clis_auth_status" | "accounts_detect" => D::from_secs(60),
        "accounts_status" | "accounts_list" | "accounts_defaults" | "accounts_pin_get" => {
            D::from_secs(20)
        }
        "usage_summary" | "usage_limits" | "usage_blocks" => D::from_secs(5),
        _ => return None,
    })
}

/// The reads a command makes stale (by prefix).
pub fn invalidates(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "accounts_add"
        | "accounts_remove"
        | "accounts_login"
        | "accounts_login_cancel"
        | "accounts_pin_thread"
        | "accounts_switch_thread"
        | "accounts_rename"
        | "accounts_sign_out"
        | "accounts_set_default"
        | "accounts_add_endpoint" => &["accounts_", "usage_", "clis_auth"],
        "clis_update" | "clis_resolve" | "clis_pin" | "clis_unpin" | "clis_policy_set"
        | "clis_check" => &["clis_", "accounts_"],
        "usage_rescan" => &["usage_", "accounts_status"],
        "usage_hold_chat" | "usage_release_chat" => &["usage_"],
        _ => &[],
    }
}

/// The reads a live event says are stale (by prefix): `seqd watch` lines and the CLI job's outcomes.
pub fn invalidated_by(event: &str) -> &'static [&'static str] {
    match event {
        "accounts://status" => &["accounts_"],
        "accounts://changed" => &["accounts_", "usage_"],
        "usage://ingested" | "usage://limits" | "usage://threshold" | "usage://limit_hit" => {
            &["usage_"]
        }
        "clis://updated" | "clis://update_failed" | "clis://update_skipped" => {
            invalidates("clis_update")
        }
        _ => &[],
    }
}

type Shared = std::sync::Arc<(
    sequence_core::sync::Mutex<Option<Result<Value, String>>>,
    sequence_core::sync::Condvar,
)>;
enum Slot {
    Ready(Value, std::time::Instant),
    /// A read in flight, with the generation it started in.
    Running(Shared, u64),
}

/// Fresh reads by key (the command and its argv), and the reads being made right now.
#[derive(Default)]
pub struct ReadCache {
    slots: sequence_core::sync::Mutex<std::collections::HashMap<String, Slot>>,
    /// Each read in flight gets the next generation; a write that drops its key also detaches it, so a read started
    /// before the write is answered to the callers that were waiting for it but never stored after the write.
    generation: std::sync::atomic::AtomicU64,
    /// seqd processes started through this cache (for the timing tests and the report).
    pub spawned: std::sync::atomic::AtomicUsize,
}

impl ReadCache {
    /// Answer `cmd` from memory when fresh, else run it once (callers that ask meanwhile wait for that run). Errors
    /// are returned to everyone waiting and never kept. A command that writes runs every time and drops what it changes.
    pub fn call(
        &self,
        cmd: &str,
        key: &str,
        run: impl FnOnce() -> Result<Value, String>,
    ) -> Result<Value, String> {
        self.call_fresh(cmd, key, false, run)
    }
    /// [`call`](Self::call), except that a caller who wants fresh data never takes the copy in memory: it starts a read
    /// and stores the answer for everyone after it. A read already in flight is shared as usual (it began a moment ago,
    /// and the caller's next poll starts a new one), so fresh callers never run more than one process per key at a time.
    pub fn call_fresh(
        &self,
        cmd: &str,
        key: &str,
        want_fresh: bool,
        run: impl FnOnce() -> Result<Value, String>,
    ) -> Result<Value, String> {
        let Some(fresh_for) = ttl(cmd) else {
            let r = run();
            self.forget(invalidates(cmd));
            return r;
        };
        let (mine, generation) = {
            let mut slots = self.slots.lock().unwrap();
            match slots.get(key) {
                Some(Slot::Ready(v, at)) if !want_fresh && at.elapsed() < fresh_for => {
                    return Ok(v.clone())
                }
                Some(Slot::Running(s, _)) => {
                    let s = s.clone();
                    drop(slots);
                    let (lock, cv) = &*s;
                    let mut got = lock.lock().unwrap();
                    while got.is_none() {
                        got = cv.wait(got).unwrap();
                    }
                    return got.clone().unwrap();
                }
                _ => {
                    let s = Shared::default();
                    let g = self
                        .generation
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    slots.insert(key.to_string(), Slot::Running(s.clone(), g));
                    (s, g)
                }
            }
        };
        self.spawned
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let r = run();
        let mut slots = self.slots.lock().unwrap();
        // Stored only if no write detached this read meanwhile (its slot is still this generation's).
        if matches!(slots.get(key), Some(Slot::Running(_, g)) if *g == generation) {
            slots.remove(key);
            if let Ok(v) = &r {
                slots.insert(
                    key.to_string(),
                    Slot::Ready(v.clone(), std::time::Instant::now()),
                );
            }
        }
        drop(slots);
        *mine.0.lock().unwrap() = Some(r.clone());
        mine.1.notify_all();
        r
    }
    /// `seqd <args>` for a flows command through this cache.
    pub fn read_json(
        &self,
        seqd: &str,
        cmd: &str,
        args: &[String],
        fresh: bool,
    ) -> Result<Value, String> {
        let key = format!("{cmd} {}", args.join("\u{1f}"));
        self.call_fresh(cmd, &key, fresh, || run_json(seqd, args))
    }
    /// Drop reads whose key starts with one of `prefixes`. A read in flight is detached: the callers already waiting
    /// for it get its answer, a caller that comes after this starts a new read, and the old answer is never stored.
    pub fn forget(&self, prefixes: &[&str]) {
        if prefixes.is_empty() {
            return;
        }
        self.slots
            .lock()
            .unwrap()
            .retain(|k, _| !prefixes.iter().any(|p| k.starts_with(p)));
    }
    /// Forward `seqd watch` lines (see [`forward`]), dropping the reads each event makes stale before it is emitted, so
    /// a page that reloads on the event reads fresh data.
    pub fn forward_watch<R: BufRead>(
        &self,
        r: R,
        emit: &mut impl FnMut(&'static str, Value),
    ) -> Option<Value> {
        forward(r, &mut |e, p| {
            self.forget(invalidated_by(e));
            emit(e, p)
        })
    }
}

/// `accounts_add_endpoint`: the person's own proxy (opt-in). The key, if any, goes to seqd on stdin only: never in the
/// argv, a cache key or a log line. A write, so it is never cached and drops the account reads.
pub fn add_endpoint(seqd: &str, a: &Value) -> Result<Value, String> {
    let mut plain = a.clone();
    let key = plain
        .as_object_mut()
        .and_then(|m| m.remove("key"))
        .and_then(|k| k.as_str().map(str::to_string))
        .unwrap_or_default();
    let args = seqd_args("accounts_add_endpoint", &plain)?;
    let r = run_json_input(seqd, &args, Some(key.trim()));
    READS.forget(invalidates("accounts_add_endpoint"));
    r
}

/// The app's one cache.
pub static READS: std::sync::LazyLock<ReadCache> = std::sync::LazyLock::new(ReadCache::default);

/// Unit tests that use [`READS`] take this, one at a time (here and in the app crate): a write drops every `clis_` and
/// `accounts_` key.
pub static READS_SERIAL: sequence_core::sync::Mutex<()> = sequence_core::sync::Mutex::new(());

/// `seqd <args>` for a flows command, through [`READS`].
pub fn cached_json(seqd: &str, cmd: &str, args: &[String], fresh: bool) -> Result<Value, String> {
    READS.read_json(seqd, cmd, args, fresh)
}

/// Runs a streaming `seqd` command (`clis update`, `watch`), forwarding lines live.
pub fn run_stream(
    seqd: &str,
    args: &[String],
    mut emit: impl FnMut(&'static str, Value),
) -> Result<Option<Value>, String> {
    let mut command = Command::new(seqd);
    sequence_core::process::hide_console(&mut command);
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start seqd: {e}"))?;
    let out = child.stdout.take().ok_or("no stdout")?;
    let r = forward(BufReader::new(out), &mut emit);
    let _ = child.wait();
    Ok(r)
}

/// A streaming write (`clis update`, `clis resolve`): the reads it changes are dropped before its outcome event is
/// emitted (the pages reload on that event) and again when the stream ends (a read made meanwhile is not kept).
fn write_stream(
    cmd: &'static str,
    seqd: &str,
    a: &Value,
    mut emit: impl FnMut(&'static str, Value),
) -> Result<Value, String> {
    let args = seqd_args(cmd, a)?;
    let r = run_stream(seqd, &args, |e, p| {
        if OUTCOME_EVENTS.contains(&e) {
            READS.forget(invalidates(cmd));
        }
        emit(e, p)
    });
    READS.forget(invalidates(cmd));
    r?.ok_or_else(|| format!("seqd {} ended without an outcome", args[..2].join(" ")))
}

/// `clis_update` and `clis_resolve` replace or remove a CLI's files under a running turn otherwise: they are refused
/// while `gate` counts a run of the tool (seqd's own `wait_idle` cannot see the app's runs, so it never waits).
pub fn when_idle(tool: &str, gate: &dyn seq_clis::TurnGate) -> Result<(), String> {
    let name = seq_clis::tool_name(tool);
    match gate.running(tool) {
        0 => Ok(()),
        1 => Err(format!("{name} is running a turn. Try again when it ends.")),
        n => Err(format!(
            "{name} is running {n} turns. Try again when they end."
        )),
    }
}

/// [`update`], refused while a run of the tool is in flight ([`when_idle`]).
pub fn update_when_idle(
    seqd: &str,
    a: &Value,
    gate: &dyn seq_clis::TurnGate,
    emit: impl FnMut(&'static str, Value),
) -> Result<Value, String> {
    when_idle(&need(a, "tool")?, gate)?;
    update(seqd, a, emit)
}

/// [`resolve`], refused while a run of the tool is in flight ([`when_idle`]).
pub fn resolve_when_idle(
    seqd: &str,
    a: &Value,
    gate: &dyn seq_clis::TurnGate,
    emit: impl FnMut(&'static str, Value),
) -> Result<Value, String> {
    when_idle(&need(a, "tool")?, gate)?;
    resolve(seqd, a, emit)
}

/// `clis_update`: progress events while seqd runs the installer, then the UpdateOutcome.
pub fn update(
    seqd: &str,
    a: &Value,
    emit: impl FnMut(&'static str, Value),
) -> Result<Value, String> {
    write_stream("clis_update", seqd, a, emit)
}

/// `clis_resolve`: one install of a tool kept, the others removed, with progress events while it runs.
pub fn resolve(
    seqd: &str,
    a: &Value,
    emit: impl FnMut(&'static str, Value),
) -> Result<Value, String> {
    write_stream("clis_resolve", seqd, a, emit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(windows)]
    const FAKE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/fake-bins/fake-seqd-flows.cmd"
    );
    #[cfg(not(windows))]
    const FAKE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/fake-bins/fake-seqd-flows"
    );

    #[test]
    fn a_usage_rescan_drops_the_plan_status_the_usage_page_draws_its_limits_from() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        assert!(invalidates("usage_rescan").contains(&"accounts_status"));
        let c = ReadCache::default();
        let runs = AtomicUsize::new(0);
        let read = || {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(json!([]))
        };
        c.call("accounts_status", "accounts_status", read).unwrap();
        c.call("accounts_status", "accounts_status", read).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        let _ = c.call("usage_rescan", "usage_rescan", || {
            Ok(json!({"ingested": 0}))
        });
        c.call("accounts_status", "accounts_status", read).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn reads_are_shared_cached_and_dropped_by_the_writes_that_change_them() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        let c = ReadCache::default();
        let runs = AtomicUsize::new(0);
        let slow = || {
            runs.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            Ok(json!(["claude"]))
        };
        // Timing fixture: five pages ask for clis_scan at once. Before: five processes, run one after another by each
        // page's await chain (about 5 x 300 ms here, 5 x 2 s on the owner's machine). Now: one, about 300 ms for all.
        let t0 = Instant::now();
        std::thread::scope(|sc| {
            for _ in 0..5 {
                sc.spawn(|| {
                    assert_eq!(
                        c.call("clis_scan", "clis_scan", slow).unwrap(),
                        json!(["claude"])
                    )
                });
            }
        });
        let first = t0.elapsed();
        assert_eq!(
            runs.load(Ordering::SeqCst),
            1,
            "one process for five callers"
        );
        assert!(first < Duration::from_millis(900), "{first:?}");
        // A second visit inside the fresh window is answered from memory.
        let t1 = Instant::now();
        assert_eq!(
            c.call("clis_scan", "clis_scan", slow).unwrap(),
            json!(["claude"])
        );
        assert!(
            t1.elapsed() < Duration::from_millis(50),
            "{:?}",
            t1.elapsed()
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(c.spawned.load(Ordering::SeqCst), 1);
        // An update changes what is installed: the next scan runs again.
        let _ = c.call("clis_update", "clis_update x", || {
            Ok(json!({"status": "updated"}))
        });
        c.call("clis_scan", "clis_scan", slow).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        // Negative controls: an error is never kept, and a write is never answered from memory.
        let bad = AtomicUsize::new(0);
        for _ in 0..2 {
            assert!(c
                .call("accounts_status", "accounts_status", || {
                    bad.fetch_add(1, Ordering::SeqCst);
                    Err("seqd failed".into())
                })
                .is_err());
        }
        assert_eq!(bad.load(Ordering::SeqCst), 2);
        let writes = AtomicUsize::new(0);
        for _ in 0..2 {
            c.call("accounts_add", "accounts_add claude", || {
                writes.fetch_add(1, Ordering::SeqCst);
                Ok(json!(true))
            })
            .unwrap();
        }
        assert_eq!(writes.load(Ordering::SeqCst), 2);
        assert!(
            ttl("accounts_login").is_none()
                && ttl("clis_update").is_none()
                && ttl("clis_resolve").is_none()
        );
        for c in COMMANDS {
            // accounts_test_endpoint is a live network check of the person's proxy: never answered from memory, and
            // it changes nothing.
            assert!(
                ttl(c).is_some()
                    || !invalidates(c).is_empty()
                    || matches!(*c, "accounts_run_env" | "accounts_test_endpoint"),
                "{c} is neither a cached read nor a write that invalidates"
            );
        }
        assert!(ttl("accounts_test_endpoint").is_none());
        for w in [
            "accounts_rename",
            "accounts_sign_out",
            "accounts_set_default",
            "accounts_add_endpoint",
        ] {
            assert!(
                ttl(w).is_none() && invalidates(w).contains(&"accounts_"),
                "{w}"
            );
        }
    }

    #[test]
    fn an_endpoint_key_reaches_seqd_on_stdin_never_in_argv_or_a_cache_key() {
        let _one = READS_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let key = "sk-test-proxy-key-flows";
        let a = json!({"provider": "claude", "label": "My proxy", "base_url": "http://127.0.0.1:8317", "key": key});
        let argv = seqd_args("accounts_add_endpoint", &a).unwrap();
        assert_eq!(
            argv,
            [
                "accounts",
                "add-endpoint",
                "claude",
                "My proxy",
                "http://127.0.0.1:8317",
                "--key-stdin"
            ]
        );
        assert!(!argv.iter().any(|x| x.contains(key)));
        let before = READS.spawned.load(std::sync::atomic::Ordering::SeqCst);
        // The fake seqd echoes what it read on stdin and the argv it was given.
        let out = add_endpoint(FAKE, &a).unwrap();
        assert_eq!(out["stdin"], key, "the key went to seqd on stdin");
        assert!(!out["argv"].as_str().unwrap().contains(key), "{out}");
        assert!(out["argv"].as_str().unwrap().contains("--key-stdin"));
        // A write: never a cached read, so no cache key ever holds the key.
        assert_eq!(
            READS.spawned.load(std::sync::atomic::Ordering::SeqCst),
            before
        );
        assert!(!READS.slots.lock().unwrap().keys().any(|k| k.contains(key)));
        // No key: stdin is empty, seqd stores none.
        let out = add_endpoint(
            FAKE,
            &json!({"provider": "codex", "label": "P", "base_url": "http://127.0.0.1:1"}),
        )
        .unwrap();
        assert_eq!(out["stdin"], "");
        // A failure names seqd's reason, never the key.
        let err = add_endpoint(
            FAKE,
            &json!({"provider": "claude", "label": "P", "base_url": "http://fail", "key": key}),
        )
        .unwrap_err();
        assert!(!err.contains(key) && err.contains("refused"), "{err}");
    }

    #[test]
    fn a_fresh_read_bypasses_the_cache_and_refreshes_it() {
        use std::sync::atomic::Ordering;
        let c = ReadCache::default();
        let args = seqd_args("clis_scan", &json!({})).unwrap();
        let pid = |v: &Value| v[0]["pid"].as_u64().unwrap();
        let first = c.read_json(FAKE, "clis_scan", &args, false).unwrap();
        // A cached read returns the old value, without a process.
        let again = c.read_json(FAKE, "clis_scan", &args, false).unwrap();
        assert_eq!(pid(&again), pid(&first));
        assert_eq!(c.spawned.load(Ordering::SeqCst), 1);
        // A fresh read starts seqd again (a new process, a new pid) ...
        let fresh = c.read_json(FAKE, "clis_scan", &args, true).unwrap();
        assert_eq!(c.spawned.load(Ordering::SeqCst), 2);
        assert_ne!(pid(&fresh), pid(&first), "a new seqd answered");
        // ... and stores its answer: the next plain read is that answer, still without a process.
        let after = c.read_json(FAKE, "clis_scan", &args, false).unwrap();
        assert_eq!(pid(&after), pid(&fresh));
        assert_eq!(c.spawned.load(Ordering::SeqCst), 2);
        // A failed fresh read is an error to its caller and leaves nothing stale behind.
        assert!(c
            .read_json(FAKE, "clis_scan", &["nope".into()], true)
            .is_err());
    }

    #[test]
    fn concurrent_fresh_reads_share_one_seqd() {
        use std::sync::atomic::Ordering;
        let c = ReadCache::default();
        let args = seqd_args("clis_scan", &json!({})).unwrap();
        let pids = sequence_core::sync::Mutex::new(vec![]);
        // A warm cache, so the fresh reads have an old answer to bypass (and one process already counted).
        c.read_json(FAKE, "clis_scan", &args, false).unwrap();
        std::thread::scope(|sc| {
            for _ in 0..2 {
                sc.spawn(|| {
                    let v = c.read_json(FAKE, "clis_scan", &args, true).unwrap();
                    pids.lock().unwrap().push(v[0]["pid"].as_u64().unwrap());
                });
            }
        });
        assert_eq!(
            c.spawned.load(Ordering::SeqCst),
            2,
            "one more seqd for two fresh reads"
        );
        let pids = pids.into_inner().unwrap();
        assert_eq!(pids.len(), 2);
        assert_eq!(pids[0], pids[1]);
        // Negative control: reads that do not overlap each start their own.
        c.read_json(FAKE, "clis_scan", &args, true).unwrap();
        assert_eq!(c.spawned.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn fresh_is_a_read_option_and_never_reaches_seqd() {
        assert!(wants_fresh(&json!({"fresh": true})));
        for a in [
            json!({}),
            json!({"fresh": false}),
            json!({"fresh": "yes"}),
            json!({"fresh": 1}),
        ] {
            assert!(!wants_fresh(&a), "{a}");
        }
        for cmd in [
            "accounts_list",
            "accounts_status",
            "accounts_detect",
            "clis_scan",
        ] {
            assert_eq!(
                seqd_args(cmd, &json!({"fresh": true})).unwrap(),
                seqd_args(cmd, &json!({})).unwrap(),
                "{cmd}"
            );
        }
    }

    #[test]
    fn every_event_that_changes_a_read_names_it() {
        // Each live event drops what it changes, and only that.
        let drops = |ev: &str, key: &str| invalidated_by(ev).iter().any(|p| key.starts_with(p));
        assert!(drops("usage://ingested", "usage_summary 7"));
        assert!(!drops("usage://ingested", "accounts_list"));
        assert!(drops("accounts://changed", "accounts_list"));
        assert!(drops("accounts://changed", "usage_limits"));
        assert!(drops("accounts://status", "accounts_status"));
        for outcome in OUTCOME_EVENTS {
            assert!(drops(outcome, "clis_scan"), "{outcome}");
        }
        assert!(!drops("clis://update_progress", "clis_scan"));
        assert!(
            !drops("clis://update_available", "clis_scan"),
            "a notice changes nothing"
        );
        for ev in EVENTS {
            let named = !invalidated_by(ev).is_empty();
            let notice = matches!(*ev, "clis://update_progress" | "clis://update_available");
            assert!(named != notice, "{ev}");
        }
    }

    #[test]
    fn a_read_detached_by_a_write_still_answers_the_callers_waiting_for_it() {
        // Two pages ask for the scan; an update lands while it runs. Both get the old answer (they asked before the
        // write), a page asking after the write starts its own read, and the old answer is never stored.
        let c = ReadCache::default();
        let c = &c;
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|s| {
            let first = s.spawn(move || {
                c.call("clis_scan", "clis_scan", move || {
                    started_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    Ok(json!("old"))
                })
            });
            started_rx.recv().unwrap();
            let second = s.spawn(|| c.call("clis_scan", "clis_scan", || Ok(json!("unused"))));
            // The second caller joined the read in flight: its slot is held by the slot, the runner and that caller.
            let joined = || match c.slots.lock().unwrap().get("clis_scan") {
                Some(Slot::Running(shared, _)) => std::sync::Arc::strong_count(shared) == 3,
                _ => false,
            };
            while !joined() {
                std::thread::yield_now();
            }
            c.forget(&["clis_"]);
            let (after_tx, after_rx) = std::sync::mpsc::channel();
            s.spawn(move || {
                let _ = after_tx.send(c.call("clis_scan", "clis_scan", || Ok(json!("new"))));
            });
            let after = after_rx.recv_timeout(std::time::Duration::from_secs(5));
            go_tx.send(()).unwrap();
            let after = after
                .expect("a caller after the write waited for the read started before it")
                .unwrap();
            assert_eq!(after, json!("new"), "a caller after the write reads again");
            assert_eq!(first.join().unwrap().unwrap(), json!("old"));
            assert_eq!(second.join().unwrap().unwrap(), json!("old"));
        });
        assert_eq!(
            c.call("clis_scan", "clis_scan", || Ok(json!("newer")))
                .unwrap(),
            json!("new"),
            "the detached read did not overwrite the fresh one"
        );
    }

    #[test]
    fn commands_and_events_match_flows_contracts_ts() {
        let ts = include_str!("../../../tests/fixtures/flows-contracts.ts");
        let names = |marker: &str| {
            let b = ts
                .split(marker)
                .nth(1)
                .unwrap()
                .split("} as const")
                .next()
                .unwrap();
            let mut v: Vec<String> = b
                .lines()
                .filter(|l| !l.trim_start().starts_with("/") && !l.trim_start().starts_with("*"))
                .filter_map(|l| l.split('"').nth(1).map(str::to_string))
                .collect();
            v.sort();
            v
        };
        let sorted = |x: &[&str]| {
            let mut v: Vec<String> = x.iter().map(|s| s.to_string()).collect();
            v.sort();
            v
        };
        assert_eq!(names("export const COMMANDS"), sorted(COMMANDS));
        assert_eq!(names("export const EVENTS"), sorted(EVENTS));
    }

    #[test]
    fn a_failed_seqd_says_why() {
        // seqd prints {"error": ...} on stdout and nothing on stderr: that text is the reason.
        let out = br#"{"error": "unknown account claude-detected"}"#;
        assert_eq!(
            failure_reason(b"", out, Some(1)),
            "unknown account claude-detected"
        );
        // Negative controls: stderr wins when there is some; no text at all still says something.
        assert_eq!(
            failure_reason(
                b" boom 
",
                out,
                Some(1)
            ),
            "boom"
        );
        assert!(failure_reason(b"", b"", Some(3)).contains("exit code 3"));
        assert!(failure_reason(b"", b"not json", None).contains("stopped"));
    }

    #[test]
    fn every_command_is_in_core_api_md() {
        let doc = include_str!("../../../docs/CORE-API.md");
        for c in COMMANDS {
            assert!(
                doc.contains(&format!("`{c}`")),
                "{c} missing from CORE-API.md"
            );
        }
    }

    #[test]
    fn seqd_argv_per_command() {
        let a = |c: &str, v: Value| seqd_args(c, &v).unwrap().join(" ");
        assert_eq!(
            a("usage_summary", json!({"days": 30})),
            "usage summary --days 30 --no-scan"
        );
        assert!(seqd_args("usage_summary", &json!({"days": 14})).is_err());
        assert_eq!(
            a("accounts_login", json!({"id": "acc_claude"})),
            "accounts login acc_claude --launch"
        );
        assert_eq!(
            a(
                "accounts_switch_thread",
                json!({"thread_id": 42, "account_id": "acc_codex"})
            ),
            "accounts switch 42 acc_codex"
        );
        assert_eq!(
            a(
                "usage_hold_chat",
                json!({"thread_id": 42, "account_id": "acc_claude"})
            ),
            "usage hold acc_claude 42"
        );
        assert_eq!(
            a("clis_update", json!({"tool": "claude", "to": "2.5.0"})),
            "clis update claude --to 2.5.0"
        );
        assert_eq!(
            a("clis_policy_set", json!({"untested": "never"})),
            "clis policy --untested never"
        );
        assert!(seqd_args("clis_policy_set", &json!({"untested": "sometimes"})).is_err());
        assert_eq!(a("clis_auth_status", json!({"tool": "gh"})), "clis auth gh");
        assert_eq!(
            a("clis_resolve_plan", json!({"tool": "claude"})),
            "clis resolve claude --plan"
        );
        assert_eq!(
            a("clis_resolve", json!({"tool": "claude", "to": "2.1.308"})),
            "clis resolve claude --to 2.1.308"
        );
        assert!(seqd_args("clis_resolve", &json!({})).is_err());
        assert!(seqd_args("clis_auth_status", &json!({"tool": "claude"})).is_err());
        assert_eq!(
            a(
                "accounts_add",
                json!({"provider": "codex", "label": "Work", "import_default": true})
            ),
            "accounts add codex Work --import"
        );
        // The Accounts screen (PLAN-account-pool step 1): seqd's own subcommands, one argument per value.
        assert_eq!(
            seqd_args(
                "accounts_rename",
                &json!({"id": "acc_1", "label": "Client work"})
            )
            .unwrap(),
            ["accounts", "rename", "acc_1", "Client work"]
        );
        assert_eq!(
            a("accounts_sign_out", json!({"id": "acc_1"})),
            "accounts sign-out acc_1"
        );
        assert_eq!(a("accounts_defaults", json!({})), "accounts defaults");
        assert_eq!(
            a(
                "accounts_set_default",
                json!({"scope": "global", "provider": "claude", "account_id": "acc_2"})
            ),
            "accounts default global claude acc_2"
        );
        assert_eq!(
            a(
                "accounts_set_default",
                json!({"scope": "project:p1", "provider": "codex"})
            ),
            "accounts default project:p1 codex",
            "no account clears the default"
        );
        assert!(seqd_args("accounts_set_default", &json!({"provider": "claude"})).is_err());
        assert_eq!(
            a("accounts_test_endpoint", json!({"id": "acc_ep"})),
            "accounts test-endpoint acc_ep"
        );
        assert_eq!(
            a("accounts_pin_get", json!({"thread_id": 42})),
            "accounts pin-get 42"
        );
        for c in COMMANDS {
            let args = json!({"version": "1.0.0", "id": "x", "thread_id": 1, "account_id": "y", "tool": "gh", "provider": "claude", "label": "L", "days": 7, "scope": "global", "base_url": "http://127.0.0.1:8317"});
            assert!(seqd_args(c, &args).is_ok(), "{c}");
        }
        // Never sudo, never a vendor CLI: every argv starts with a seqd subcommand.
        for c in COMMANDS {
            if let Ok(x) = seqd_args(
                c,
                &json!({"id": "x", "thread_id": 1, "account_id": "y", "tool": "gh", "provider": "claude", "label": "L"}),
            ) {
                assert!(
                    ["accounts", "usage", "clis"].contains(&x[0].as_str()),
                    "{c}"
                );
                assert!(!x.iter().any(|s| s == "sudo"));
            }
        }
    }

    #[test]
    fn update_and_resolve_refuse_while_a_run_of_the_tool_is_in_flight() {
        // seqd runs `clis update` and `clis resolve` with an Idle gate (it cannot see the app's runs), so its
        // wait_idle never waited: the installer replaced a CLI's files under a running turn.
        let _one = READS_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let active = &*crate::live::ACTIVE;
        let tool = "w6-busy-cli";
        let mut seen = 0;
        let first = active.begin(tool);
        assert_eq!(
            update_when_idle(FAKE, &json!({ "tool": tool }), active, |_, _| seen += 1),
            Err("w6-busy-cli is running a turn. Try again when it ends.".into())
        );
        let second = active.begin(tool);
        assert_eq!(
            resolve_when_idle(FAKE, &json!({ "tool": tool }), active, |_, _| seen += 1),
            Err("w6-busy-cli is running 2 turns. Try again when they end.".into())
        );
        assert_eq!(seen, 0, "seqd never started");
        // A tool name no other test runs: live tests start real `claude` runs on the same global registry.
        assert_eq!(
            when_idle("w6-idle-cli", active),
            Ok(()),
            "another tool's runs do not count"
        );
        drop(first);
        assert!(when_idle(tool, active).is_err(), "one run is still going");
        drop(second);
        assert_eq!(active.count(tool), 0);
        // Positive control: with no run in flight both go to seqd.
        let o = update_when_idle(FAKE, &json!({ "tool": tool }), active, |_, _| seen += 1).unwrap();
        assert_eq!(o["status"], "rolled_back");
        let o =
            resolve_when_idle(FAKE, &json!({ "tool": tool }), active, |_, _| seen += 1).unwrap();
        assert_eq!(o["status"], "updated");
        assert_eq!(seen, 5);
    }

    #[test]
    fn json_and_stream_through_fake_seqd() {
        let _one = READS_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let v = run_json(FAKE, &seqd_args("clis_platform", &json!({})).unwrap()).unwrap();
        assert_eq!(v, json!("linux"));
        let t0 = std::time::Instant::now();
        let mut seen = vec![];
        let o = update(FAKE, &json!({"tool": "claude"}), |e, p| {
            seen.push((e, p, t0.elapsed()))
        })
        .unwrap();
        assert_eq!(o["status"], "rolled_back");
        assert_eq!(seen.len(), 3, "junk line dropped");
        assert_eq!(seen[0].0, "clis://update_progress");
        assert_eq!(seen[2].0, "clis://update_failed");
        assert!(
            seen[2].2 - seen[0].2 >= std::time::Duration::from_millis(150),
            "lines arrive live"
        );
        assert!(run_json(FAKE, &["nope".into()]).is_err());
    }
}
