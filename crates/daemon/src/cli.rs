//! JSON subcommands over the core crates: `accounts`, `usage`, `clis`, `mcp`, `demo`.
//! Output shapes are the ones in docs/CORE-API.md.
use futures::FutureExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) fn opt(args: &[String], k: &str) -> Option<String> {
    args.iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
fn opts(args: &[String], k: &str) -> Vec<String> {
    args.windows(2)
        .filter(|w| w[0] == k)
        .map(|w| w[1].clone())
        .collect()
}
/// One live event line: `{ "event", "at", "payload" }` (docs/CORE-API.md "v2 Live events").
pub fn emit(event: &str, payload: impl serde::Serialize) {
    println!(
        "{}",
        json!({"event": event, "at": seq_accounts::now_ms(), "payload": payload})
    );
}
fn program_for(args: &[String], provider: &str) -> PathBuf {
    match opt(args, "--bin-dir") {
        Some(d) => PathBuf::from(d).join(format!("fake-{provider}")),
        None => PathBuf::from(provider),
    }
}
fn print(v: impl serde::Serialize) {
    println!("{}", crate::json_to_string_pretty(&v).unwrap());
}
fn fail(msg: impl std::fmt::Display) -> ! {
    print(json!({"error": msg.to_string()}));
    std::process::exit(1);
}
fn user_home() -> PathBuf {
    sequence_core::fakeguard::user_home().unwrap_or_else(|e| {
        eprintln!("seqd: {e}");
        std::process::exit(2);
    })
}

/// The v2 git-hook entry point. It runs only a gate id already present in this repository's saved config, writes the
/// bounded result to the spool, and exits nonzero for every non-passing result so a blocking push fails closed.
pub fn gate_hook(args: &[String]) -> ! {
    let get = |key: &str| {
        args.iter()
            .position(|arg| arg == key)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let required = |key: &str| get(key).filter(|s| !s.is_empty());
    let result = (|| {
        let project = required("--project").ok_or("Missing --project")?;
        let event = required("--event").ok_or("Missing --event")?;
        let branch = required("--branch").ok_or("Missing --branch")?;
        let sha = required("--sha").ok_or("Missing --sha")?;
        if let Some(id) = required("--gate") {
            sequence_core::gatehook::run_hook_gate(
                std::path::Path::new(&project),
                &id,
                &event,
                &branch,
                &sha,
            )
            .map(|run| (run.blocked, run.output))
        } else {
            sequence_core::gatehook::run_hook_event(
                std::path::Path::new(&project),
                &event,
                &branch,
                &sha,
            )
        }
    })();
    match result {
        Ok((blocked, output)) => {
            if !output.is_empty() {
                eprintln!("{}", output);
            }
            std::process::exit(if blocked { 1 } else { 0 });
        }
        Err(error) => {
            eprintln!("Sequence gate could not run: {error}");
            std::process::exit(1);
        }
    }
}

pub fn data_dir(args: &[String]) -> PathBuf {
    // Fake agent CLIs answer into the store: never the person's.
    sequence_core::fakeguard::data_dir(opt(args, "--data").map(PathBuf::from)).unwrap_or_else(|e| {
        eprintln!("seqd: {e}");
        std::process::exit(2);
    })
}
fn now(args: &[String]) -> i64 {
    opt(args, "--now")
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .map(|t| t.as_millisecond())
        .unwrap_or_else(seq_accounts::now_ms)
}
fn tz(args: &[String]) -> jiff::tz::TimeZone {
    opt(args, "--tz")
        .and_then(|z| jiff::tz::TimeZone::get(&z).ok())
        .unwrap_or_else(jiff::tz::TimeZone::system)
}

pub async fn accounts(args: &[String]) {
    let s = seq_accounts::Accounts::open(data_dir(args), user_home()).unwrap_or_else(|e| fail(e));
    let pos: Vec<&String> = args
        .iter()
        .skip(1)
        .take_while(|a| !a.starts_with("--"))
        .collect();
    let r: Result<Value, seq_accounts::Error> = match pos.first().map(|s| s.as_str()) {
        Some("list") | None => s.list().map(|v| json!(v)),
        Some("add") if pos.len() >= 3 => s
            .add(pos[1], pos[2], opt(args, "--color").as_deref(), args.iter().any(|a| a == "--import"))
            .map(|a| json!(a)),
        Some("status") => {
            let ids: Vec<String> = match pos.get(1) {
                Some(id) => vec![id.to_string()],
                None => s.list().unwrap_or_default().into_iter().map(|a| a.id).collect(),
            };
            ids.iter()
                .map(|id| {
                    let a = s.get(id)?;
                    s.status(id, Some(&program_for(args, &a.provider)))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|v| json!(v))
        }
        // Printed for a person or the app: a custom endpoint's key is masked (the spawn reads it in-process).
        Some("env") if pos.len() >= 2 => s.run_env(pos[1]).map(|e| json!(seq_accounts::redacted(e))),
        Some("rename") if pos.len() >= 3 => s
            .rename(pos[1], &pos[2..].iter().map(|x| x.as_str()).collect::<Vec<_>>().join(" "))
            .map(|a| json!(a)),
        Some("sign-out") if pos.len() >= 2 => s
            .get(pos[1])
            .and_then(|a| s.sign_out(&a.id, &program_for(args, &a.provider)))
            .map(|st| json!(st)),
        Some("defaults") => s.defaults().map(|d| json!(d)),
        Some("default") if pos.len() == 3 => s.clear_default(pos[1], pos[2]).map(|b| json!(b)),
        Some("default") if pos.len() >= 4 => s.set_default(pos[1], pos[2], pos[3]).map(|d| json!(d)),
        // The key (if any) comes on stdin, never on the command line where any process could read it.
        Some("add-endpoint") if pos.len() >= 4 => {
            let key = if args.iter().any(|a| a == "--key-stdin") {
                read_key(std::io::stdin()).unwrap_or_else(|e| fail(e))
            } else {
                None
            };
            s.add_endpoint(pos[1], pos[2], pos[3], key).map(|a| json!(a))
        }
        Some("test-endpoint") if pos.len() >= 2 => s.get(pos[1]).map(|a| {
            let base = a.base_url.clone().unwrap_or_default();
            // The key is in a wiping buffer for as long as the test runs (#959).
            let key = s.endpoint_key(&a.id);
            json!(test_endpoint(&base, key.as_ref().map(|k| k.expose())))
        }),
        Some("pin-get") if pos.len() >= 2 => s.pin(pos[1].parse().unwrap_or(0)).map(|p| json!(p)),
        // The GitHub CLI is not an agent account: its own `gh auth login --web` runs in a window of its own.
        Some("login") if pos.len() >= 2 && pos[1] == "gh-default" => {
            let installs = seq_clis::scan_path(&seq_clis::app_path(), &["gh"]);
            let gh = installs
                .iter()
                .find(|i| i.shadowed_by.is_none())
                .unwrap_or_else(|| fail("gh is not installed, or not on PATH"));
            let flow = seq_accounts::LoginFlow::Pty {
                argv: vec![
                    gh.path.to_string_lossy().into_owned(),
                    "auth".into(),
                    "login".into(),
                    "--web".into(),
                ],
                env: vec![].into(),
            };
            if args.iter().any(|x| x == "--launch") {
                seq_accounts::launch_login(&flow, "Sign in to GitHub")
                    .unwrap_or_else(|e| fail(e));
            }
            print(flow);
            return;
        }
        Some("login") if pos.len() >= 2 => {
            login_flow(&s, pos[1], args.iter().any(|x| x == "--launch"))
                .await
                .map(|f| json!(f))
        }
        Some("pin") if pos.len() >= 3 => s.pin_thread(pos[1].parse().unwrap_or(0), pos[2]).map(|p| json!(p)),
        Some("switch") if pos.len() >= 3 => s.switch_thread(pos[1].parse().unwrap_or(0), pos[2]).map(|p| json!(p)),
        Some("remove") if pos.len() >= 2 => s.remove_with_pins(pos[1]).map(|r| json!(r)),
        Some("detect") => Ok(json!(s.detect())),
        Some("login-cancel") if pos.len() >= 2 => s
            .get(pos[1])
            .and_then(|a| s.login_cancel(&a.id, Some(&program_for(args, &a.provider))))
            .map(|st| json!(st)),
        _ => fail("usage: seqd accounts list|add <provider> <label> [--import]|status [id] [--bin-dir D]|env <id>|login <id>|login-cancel <id>|detect|pin <thread> <id>|switch <thread> <id>|remove <id>|rename <id> <label>|sign-out <id>|defaults|default <scope> <provider> [id]|add-endpoint <provider> <label> <base-url> [--key-stdin]|test-endpoint <id>|pin-get <thread> [--data DIR]"),
    };
    print(r.unwrap_or_else(|e| fail(e)));
}

/// `seqd accounts login <id>`: the sign-in flow for the account — the first method an ACP agent
/// advertised at `initialize`, else the provider's default. `signing_in` is marked only once a flow
/// exists, so a dead agent fails plainly instead of holding a mark it never used.
async fn login_flow(
    s: &seq_accounts::Accounts,
    id: &str,
    launch: bool,
) -> Result<seq_accounts::LoginFlow, seq_accounts::Error> {
    let a = s.resolve_for_login(id)?;
    let flow = match seq_providers::acp_args(&a.provider) {
        Some(_) => {
            let env = s.run_env(&a.id)?;
            let cwd = env.config_dir.clone();
            let flow = seq_providers::preferred_login_flow(&PathBuf::from(&a.provider), &env, &cwd)
                .await
                .map_err(|e| seq_accounts::Error::Invalid(e.to_string()))?;
            let _ = s.login(&a.id, &a.provider)?;
            flow
        }
        None => s.login(&a.id, &a.provider)?,
    };
    // `--launch`: the app asks for the CLI's own sign-in window; the core tests only read the flow.
    if launch {
        seq_accounts::launch_login(&flow, &format!("Sign in to {}", a.provider))?;
    }
    Ok(flow)
}

/// The most of `--key-stdin` that is taken, in bytes, with the white space around the key: no key is near this long.
const KEY_ROOM: usize = 4096;

/// The key on `input`, trimmed; `None` when it is empty. Read into one buffer that never grows (growing would free a
/// part-read key as it is) and is wiped when it drops; what is handed back is a wiping, never-printing `Key` (#959).
/// Refused, so that the caller stores nothing: more than `KEY_ROOM` bytes (one byte more is read to tell; a longer key
/// was once kept cut short), input that cannot be read or is not UTF-8, and a control character inside the key (a line
/// break there would add a line to curl's config in `test_endpoint`). The refusal says which, never the key.
fn read_key(input: impl std::io::Read) -> Result<Option<seq_accounts::Key>, String> {
    let mut buf = seq_accounts::Zeroizing::new(Vec::<u8>::with_capacity(KEY_ROOM + 1));
    std::io::Read::read_to_end(&mut input.take(KEY_ROOM as u64 + 1), &mut buf)
        .map_err(|_| "the key on stdin could not be read")?;
    if buf.len() > KEY_ROOM {
        return Err(format!("the key on stdin is longer than {KEY_ROOM} bytes"));
    }
    let key = std::str::from_utf8(&buf)
        .map_err(|_| "the key on stdin is not UTF-8 text")?
        .trim();
    if key.chars().any(char::is_control) {
        return Err("the key on stdin holds a line break or another control character".into());
    }
    Ok(Some(key.to_string())
        .filter(|k| !k.is_empty())
        .map(Into::into))
}

/// Why a connection test is refused before curl starts: a control character (all of C0, DEL and C1: a line break, a
/// carriage return and a NUL among them) in the address or in the key. A line break would add a line to curl's
/// config, an option of the writer's choosing (an output file, another address, a proxy). It names the field and never
/// its value (#959). A `"` or a backslash is not refused: `curl_config` escapes both inside its quoted values.
fn refused(base: &str, key: Option<&str>) -> Option<&'static str> {
    let odd = |v: &str| v.chars().any(char::is_control);
    if odd(base) {
        Some("The address holds a line break or another control character")
    } else if key.is_some_and(odd) {
        Some("The key holds a line break or another control character")
    } else {
        None
    }
}

/// curl's `-K` config for the connection test: the address, then the key (if any) as a bearer token and `x-api-key`.
/// Written into one wiping buffer sized before the key goes in, so no part-built copy is freed, and handed back as a
/// `Key`: wiped when it drops, never printed (#959).
fn curl_config(url: &str, key: Option<&str>) -> seq_accounts::Key {
    fn quoted(out: &mut String, v: &str) {
        for c in v.chars() {
            if matches!(c, '\\' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    let room = 2 * url.len() + 4 * key.map_or(0, str::len) + 96;
    let mut config = seq_accounts::Zeroizing::new(String::with_capacity(room));
    config.push_str("url = \"");
    quoted(&mut config, url);
    config.push_str("\"\n");
    for header in ["Authorization: Bearer ", "x-api-key: "] {
        if let Some(k) = key {
            config.push_str("header = \"");
            config.push_str(header);
            quoted(&mut config, k);
            config.push_str("\"\n");
        }
    }
    debug_assert!(config.len() <= room, "the config outgrew its buffer");
    config.into()
}

/// "Test connection" for a custom endpoint: one GET of the proxy's models list (`<base>/v1/models`, what CLIProxyAPI
/// serves) through the system curl, the key (if any) as a bearer token and `x-api-key`, both written to curl's stdin
/// config so no command line carries them. Never prints the key.
pub fn test_endpoint(base: &str, key: Option<&str>) -> Value {
    test_endpoint_with(base, key, run_curl)
}

/// curl's command line for the connection test. `-q` comes first (curl honours it only there) so the person's
/// `.curlrc` is not read: a proxy or a header set there would see the key. `--globoff` keeps `{a,b}` or `[1-9]` in
/// the address from becoming several requests, each with the key. `--proto` allows http and https only; there is no
/// `-L`, so a redirect is never followed and `--proto-redir` has nothing to restrict (#959).
const CURL_ARGS: [&str; 13] = [
    "-q",
    "--globoff",
    "--proto",
    "=http,https",
    "-sS",
    "--max-time",
    "10",
    "-o",
    "-",
    "-w",
    "\n%{http_code}",
    "-K",
    "-",
];

/// The system curl, with `config` on its stdin: the sign-in's ([`seq_accounts::oauth::curl_command`], #1051), never a
/// `curl` found on PATH, where a planted one would get the key; its environment cleared but for the proxy and CA ones.
fn run_curl(config: &seq_accounts::Key) -> std::io::Result<std::process::Output> {
    use std::io::Write;
    let mut c = seq_accounts::oauth::curl_command()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
    c.args(CURL_ARGS)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    c.spawn().and_then(|mut child| {
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(config.expose().as_bytes());
        }
        child.wait_with_output()
    })
}

/// [`test_endpoint`] with the curl run handed in, so a test can see whether curl was started and with which config.
fn test_endpoint_with(
    base: &str,
    key: Option<&str>,
    run: impl FnOnce(&seq_accounts::Key) -> std::io::Result<std::process::Output>,
) -> Value {
    if let Some(why) = refused(base, key) {
        return json!({"ok": false, "url": null, "status": null, "models": null, "detail": why});
    }
    let url = seq_accounts::models_url(base);
    let config = curl_config(&url, key);
    let out = match run(&config) {
        Ok(o) => o,
        Err(e) => {
            return json!({"ok": false, "url": url, "status": null, "models": null, "detail": format!("could not run curl: {e}")})
        }
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    let status: Option<u16> = code.trim().parse().ok().filter(|c| *c > 0);
    let models = crate::json_from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("data").and_then(Value::as_array).map(|a| a.len()));
    let ok = status.is_some_and(|c| (200..300).contains(&c)) && models.is_some();
    let detail = match (status, models) {
        (Some(c), Some(n)) if ok => format!("{c}: {n} models"),
        (Some(401 | 403), _) => "The proxy refused the key".to_string(),
        (Some(c), _) => format!("The proxy answered {c} without a models list"),
        (None, _) => {
            let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if e.is_empty() {
                "No answer from that address".to_string()
            } else {
                e
            }
        }
    };
    json!({"ok": ok, "url": url, "status": status, "models": models, "detail": detail})
}

/// `accounts` plus each default CLI home no account already reads, so the Usage page has the person's own sessions
/// before any account is added in the app.
fn with_default_roots(
    mut accounts: Vec<seq_usage::LogRoot>,
    defaults: Vec<seq_usage::LogRoot>,
) -> Vec<seq_usage::LogRoot> {
    for d in defaults {
        if !accounts.iter().any(|a| a.dir == d.dir) {
            accounts.push(d);
        }
    }
    accounts
}

/// Log roots: every claude/codex account's config dir, then either `--claude-dir ID=DIR` / `--codex-dir ID=DIR` when
/// any is named, or else the default CLI homes (`~/.claude`, `~/.codex`, or `$CLAUDE_CONFIG_DIR` / `$CODEX_HOME`) no
/// account covers.
fn roots(args: &[String]) -> Vec<seq_usage::LogRoot> {
    let mut v = vec![];
    if let Ok(s) = seq_accounts::Accounts::open(data_dir(args), user_home()) {
        for a in s.list().unwrap_or_default() {
            match a.provider.as_str() {
                "claude" => v.push(seq_usage::LogRoot::claude(&a.id, &a.home)),
                "codex" => v.push(seq_usage::LogRoot::codex(&a.id, &a.home)),
                _ => {}
            }
        }
    }
    // Roots named on the command line are the exact set (scripts, tests): no default home is added to them.
    let named = flag_roots(args);
    if named.is_empty() {
        with_default_roots(v, seq_usage::habits::default_roots(&user_home()))
    } else {
        v.extend(named);
        v
    }
}

/// The roots named on the command line: `--claude-dir ID=DIR` and `--codex-dir ID=DIR` (a bare DIR is account `default`).
fn flag_roots(args: &[String]) -> Vec<seq_usage::LogRoot> {
    let mut v = vec![];
    let split = |s: &str| {
        s.split_once('=')
            .map(|(a, d)| (a.to_string(), PathBuf::from(d)))
            .unwrap_or(("default".into(), PathBuf::from(s)))
    };
    for d in opts(args, "--claude-dir") {
        let (id, p) = split(&d);
        v.push(seq_usage::LogRoot::claude(&id, &p));
    }
    for d in opts(args, "--codex-dir") {
        let (id, p) = split(&d);
        v.push(seq_usage::LogRoot::codex(&id, &p));
    }
    v
}

/// `seqd usage check [--json] [--now RFC3339] [--data DIR]`: audits the person's real usage data
/// (`seq_usage::check`): each account of the usage set with the windows the surfaces may draw, then any limit read for
/// an account outside the set, a stale reading after an Ok probe, or a window left over from an earlier probe's answer.
/// Exit 1 when any is found. Read-only: nothing is created or written.
pub fn usage_check(args: &[String]) {
    let r = seq_usage::check::check(&data_dir(args), now(args)).unwrap_or_else(|e| fail(e));
    let bad = !r.problems.is_empty();
    if args.iter().any(|a| a == "--json") {
        print(&r);
    } else {
        for a in &r.accounts {
            let probe = a
                .probe
                .map(|(p, _)| format!("{p:?}"))
                .unwrap_or_else(|| "never probed".into());
            println!("{} {} ({}): {probe}", a.provider, a.label, a.id);
            for w in &a.windows {
                println!("  {w}");
            }
        }
        for p in &r.problems {
            println!("{p}");
        }
        println!("{}", if bad { "FAIL" } else { "ok" });
    }
    if bad {
        std::process::exit(1);
    }
}

/// `seqd usage habits [--days 7] [--json] [--now RFC3339] [--claude-dir ID=DIR] [--codex-dir ID=DIR] [--data DIR]`: the
/// habits that burned the most tokens in the window, measured in code (`seq_usage::habits`), for the weekly habit review.
/// Reads the person's default homes (`$CLAUDE_CONFIG_DIR` or `~/.claude`, `$CODEX_HOME` or `~/.codex`), every account
/// Nova knows and the named roots, plus the run rows of Nova's usage database. Read-only: nothing is created or written,
/// not even the data folder, and Nova's databases are opened read-only.
pub fn usage_habits(args: &[String]) {
    let data = data_dir(args);
    let mut roots = seq_usage::habits::default_roots(&user_home());
    roots.extend(seq_usage::habits::account_roots(&data.join("accounts.db")));
    roots.extend(flag_roots(args));
    let days = opt(args, "--days")
        .and_then(|d| d.parse().ok())
        .unwrap_or(7);
    let r = seq_usage::habits::scan(&roots, Some(&data.join("usage.db")), days, now(args))
        .unwrap_or_else(|e| fail(e));
    if args.iter().any(|a| a == "--json") {
        return print(r);
    }
    let usd = |u: f64| format!("${u:.2}");
    println!(
        "Habits, last {} days: {} requests in {} sessions, {} ({} files read)",
        r.days,
        r.totals.requests,
        r.totals.sessions,
        usd(r.totals.usd),
        r.read.files
    );
    if r.habits.is_empty() {
        println!("No habit crossed its threshold.");
    }
    for (i, h) in r.habits.iter().enumerate() {
        let share = h
            .share
            .map(|s| format!(", {:.1}% of the window", 100.0 * s))
            .unwrap_or_default();
        println!(
            "{}. {}: {}{share}, {} tokens, {} times in {} sessions",
            i + 1,
            h.title,
            usd(h.usd),
            h.tokens,
            h.instances,
            h.sessions
        );
        for e in &h.examples {
            println!(
                "   {} {} ({}): {}, {}",
                e.provider,
                e.session_id,
                e.project,
                usd(e.usd),
                e.detail
            );
        }
    }
}

pub fn usage(args: &[String]) {
    let dir = data_dir(args);
    std::fs::create_dir_all(&dir).ok();
    let u = seq_usage::Usage::open(dir.join("usage.db"), tz(args)).unwrap_or_else(|e| fail(e));
    let mut ingested = 0;
    // `--no-scan` answers from the database as it is (the app's reads: its watcher and `rescan` keep it filled), so a
    // cold database never makes a page wait behind a full ingest. `rescan` itself always scans.
    // A database that never read a log has nothing to show, so its first read takes in the newest logs (up to a second
    // and a half per root) and the watcher reads the rest.
    let rescan = args.get(1).map(String::as_str) == Some("rescan");
    let no_scan = args.iter().any(|a| a == "--no-scan");
    if rescan || !no_scan {
        for r in roots(args) {
            ingested += u.scan(&r).unwrap_or(0);
        }
    } else if !u.has_scanned().unwrap_or(true) {
        for r in roots(args) {
            ingested += u
                .scan_budget(&r, Some(std::time::Duration::from_millis(1500)))
                .unwrap_or(0);
        }
    }
    let (n, acct) = (now(args), opt(args, "--account"));
    let acct = acct.as_deref();
    let days: u32 = opt(args, "--days")
        .and_then(|d| d.parse().ok())
        .unwrap_or(7);
    match args.get(1).map(String::as_str) {
        Some("summary") => {
            let mut s = u.summary(days, n, acct).unwrap_or_else(|e| fail(e));
            if let Ok(accts) = seq_accounts::Accounts::open(data_dir(args), user_home()) {
                let known: Vec<(String, String)> = accts.list().unwrap_or_default().into_iter().map(|a| (a.id, a.provider)).collect();
                drop_stale_accounts(&mut s, &known);
            }
            print(s)
        }
        Some("matrix") => {
            // Rows from `since` on, by the kind of run that wrote them (the cost matrix, docs/research/nightly/2026-10-30/cost.md).
            let since = n - i64::from(days) * 86_400_000;
            let rows = seq_usage::by_class(&u.events(since, acct).unwrap_or_else(|e| fail(e)));
            if args.iter().any(|a| a == "--json") {
                print(json!({"days": days, "classes": rows}))
            } else {
                print!("{}", matrix_table(days, &rows))
            }
        }
        Some("blocks") => print(u.blocks(acct, n).unwrap_or_else(|e| fail(e))),
        Some("limits") => print(u.limits(acct, n).unwrap_or_else(|e| fail(e))),
        Some("rescan") => print(json!({"ingested": ingested})),
        Some("hold") if args.len() > 3 => {
            let thread: i64 = args[3].parse().unwrap_or_else(|_| fail("thread id must be a number"));
            u.hold_chat(&args[2], thread, n).unwrap_or_else(|e| fail(e));
            print(u.limit_hits(Some(&args[2]), n).unwrap_or_else(|e| fail(e)))
        }
        Some("release") if args.len() > 2 => {
            let thread: i64 = args[2].parse().unwrap_or_else(|_| fail("thread id must be a number"));
            print(u.release_chat(thread).unwrap_or_else(|e| fail(e)))
        }
        _ => fail("usage: seqd usage summary [--days 7|30|90] [--no-scan] | matrix [--days 7] [--json] [--no-scan] | blocks | limits | rescan | hold <account> <thread> | release <thread> [--account ID] [--now RFC3339] [--tz ZONE] [--claude-dir ID=DIR] [--codex-dir ID=DIR] [--data DIR]"),
    }
}

/// `seqd usage matrix` as text: one line per kind of run, every kind listed so an empty cell shows as empty. "Runs" are
/// the reports of Nova's own runs; "Log" rows are requests a CLI's own log recorded under the class (the unknown row holds
/// every log request no run claimed). Cache hit is cache reads over the context sent (input + cache read + cache write).
pub fn matrix_table(days: u32, rows: &[seq_usage::ClassRow]) -> String {
    use seq_usage::ClassStatus;
    let usd = |u: Option<f64>| match u {
        None => "-".to_string(),
        Some(u) if u >= 1.0 => format!("${u:.2}"),
        Some(u) => format!("${u:.4}"),
    };
    let mut out = format!("Cost matrix by kind of run, last {days} days\n");
    out.push_str(&format!(
        "{:<17}{:>6}{:>6}{:>14}{:>10}{:>11}  {}\n",
        "Class", "Runs", "Log", "Tokens", "USD", "Cache hit", "Status"
    ));
    for r in rows {
        let status = match r.status {
            ClassStatus::Measured => "measured",
            ClassStatus::Empty => "empty",
            ClassStatus::Unattributed => "unattributed",
        };
        let unpriced = if r.unpriced > 0 {
            format!(" ({} unpriced)", r.unpriced)
        } else {
            String::new()
        };
        out.push_str(&format!(
            "{:<17}{:>6}{:>6}{:>14}{:>10}{:>11}  {status}{unpriced}\n",
            r.class.label(),
            r.runs,
            r.log_rows,
            r.tokens,
            usd(r.usd),
            r.cache_hit
                .map(|h| format!("{:.1}%", h * 100.0))
                .unwrap_or_else(|| "-".into()),
        ));
    }
    let total = |f: &dyn Fn(&seq_usage::ClassRow) -> u64| rows.iter().map(f).sum::<u64>();
    out.push_str(&format!(
        "{:<17}{:>6}{:>6}{:>14}\n",
        "All",
        rows.iter().map(|r| r.runs).sum::<usize>(),
        rows.iter().map(|r| r.log_rows).sum::<usize>(),
        total(&|r| r.tokens)
    ));
    out
}

/// A reading kept under an account id that is no longer registered (an older id such as `default-claude`) showed as a
/// second, unlabeled "Session (5h)" and "Weekly" row next to the account that replaced it. When a provider has
/// registered accounts, only their readings are kept; a provider with none keeps what it has (fixture ids, one-off runs).
pub fn drop_stale_accounts(s: &mut seq_usage::UsageSummary, known: &[(String, String)]) {
    let keep = |provider: &str, account: &str| {
        !known.iter().any(|(_, p)| p == provider) || known.iter().any(|(id, _)| id == account)
    };
    s.limits.retain(|l| keep(&l.provider, &l.account_id));
    s.limit_hits.retain(|h| keep(&h.provider, &h.account_id));
}

pub fn clis(args: &[String]) {
    let path = opt(args, "--path").unwrap_or_else(|| {
        seq_clis::Shell::default()
            .path_var()
            .unwrap_or_else(|e| fail(e))
    });
    let dir = data_dir(args);
    std::fs::create_dir_all(&dir).ok();
    let c = seq_clis::Clis::open(dir.join("clis.db"))
        .or_else(|_| seq_clis::Clis::memory())
        .unwrap_or_else(|e| fail(e));
    let registry = opt(args, "--registry").unwrap_or_else(|| "https://registry.npmjs.org".into());
    let github = opt(args, "--github").unwrap_or_else(|| "https://api.github.com".into());
    let http: Box<dyn seq_clis::Http + Sync> = match opt(args, "--http-fixtures") {
        Some(dir) => Box::new(FileHttp(PathBuf::from(dir))),
        None => Box::new(seq_clis::CurlHttp),
    };
    let tools: Vec<&str> = seq_clis::TOOLS.to_vec();
    match args.get(1).map(String::as_str) {
        Some("scan") => print(
            c.annotate(c.scan(&path, &tools, seq_clis::VERSION_TIMEOUT).unwrap_or_else(|e| fail(e)))
                .unwrap_or_else(|e| fail(e)),
        ),
        Some("latest") => {
            let want: Vec<&str> = match args.get(2).filter(|a| !a.starts_with("--")) {
                Some(t) => vec![t.as_str()],
                None => tools.clone(),
            };
            // Side by side: one request per tool, so the page waits for the slowest, not the sum.
            let v: Vec<Value> = seq_clis::latest_many(http.as_ref(), &want, &registry, &github)
                .into_iter()
                .map(|(t, r)| match r {
                    Ok(l) => json!(l),
                    Err(e) => json!({"tool": t, "error": e.to_string()}),
                })
                .collect();
            print(v)
        }
        Some("plan") if args.len() > 2 => {
            let tool = &args[2];
            let installs = seq_clis::scan_path(&path, &[tool.as_str()]);
            let i = installs.iter().find(|i| i.shadowed_by.is_none()).unwrap_or_else(|| fail(format!("{tool} not found on PATH")));
            let to = opt(args, "--to").unwrap_or_else(|| {
                seq_clis::latest(http.as_ref(), tool, &registry, &github).map(|l| l.version).unwrap_or_else(|e| fail(e))
            });
            print(seq_clis::plan(i, &to, vec![]))
        }
        Some("release") if args.len() > 2 => {
            let tool = &args[2];
            let v = opt(args, "--version").unwrap_or_else(|| {
                seq_clis::latest(http.as_ref(), tool, &registry, &github).map(|l| l.version).unwrap_or_else(|e| fail(e))
            });
            print(seq_clis::release(http.as_ref(), tool, &v, &registry, &github).unwrap_or_else(|e| fail(e)))
        }
        Some("check") => {
            let installs = seq_clis::scan_path(&path, &tools);
            let latest: Vec<seq_clis::LatestInfo> = installs
                .iter()
                .filter(|i| i.shadowed_by.is_none())
                .filter_map(|i| seq_clis::latest(http.as_ref(), &i.tool, &registry, &github).ok())
                .collect();
            print(c.check(&installs, &latest).unwrap_or_else(|e| fail(e)))
        }
        Some("pin") if args.len() > 3 => {
            let reason = opt(args, "--reason").unwrap_or_else(|| "pinned by user".into());
            c.pin(&args[2], &args[3], &reason).unwrap_or_else(|e| fail(e));
            print(c.pinned(&args[2]).unwrap_or_else(|e| fail(e)))
        }
        Some("unpin") if args.len() > 2 => {
            c.unpin(&args[2]).unwrap_or_else(|e| fail(e));
            print(json!(true))
        }
        Some("history") => {
            let tool = args.get(2).filter(|a| !a.starts_with("--")).map(String::as_str);
            let limit = opt(args, "--limit").and_then(|l| l.parse().ok()).unwrap_or(50);
            print(c.history_entries(tool, limit).unwrap_or_else(|e| fail(e)))
        }
        Some("policy") => {
            let mode = |k: &str| {
                opt(args, k).map(|m| {
                    serde_json::from_value::<seq_clis::PolicyMode>(json!(m))
                        .unwrap_or_else(|_| fail(format!("{k} must be auto, ask or never")))
                })
            };
            print(c.set_policy(mode("--tested"), mode("--untested")).unwrap_or_else(|e| fail(e)))
        }
        Some("platform") => print(seq_clis::platform()),
        Some("auth") if args.len() > 2 => {
            let tool = &args[2];
            let installs = seq_clis::scan_path(&path, &[tool.as_str()]);
            let i = installs.iter().find(|i| i.shadowed_by.is_none()).unwrap_or_else(|| fail(format!("{tool} not found on PATH")));
            let env = vec![("PATH".to_string(), path.clone())];
            print(seq_clis::auth_status(tool, &i.path, &env).unwrap_or_else(|| fail(format!("{tool} has no auth status; agent CLIs use `seqd accounts status`"))))
        }
        // Two or more installs of one tool: `--plan` prints the ResolvePlan (null when there is no conflict); without it
        // a safe plan runs and its progress streams as clis://update_progress, ending in clis://updated or update_failed.
        Some("resolve") if args.len() > 2 => {
            let tool = &args[2];
            let installs = c.annotate(seq_clis::scan_path(&path, &[tool.as_str()])).unwrap_or_else(|e| fail(e));
            let latest = opt(args, "--to").or_else(|| seq_clis::latest(http.as_ref(), tool, &registry, &github).ok().map(|l| l.version));
            let plan = seq_clis::resolve_plan(&installs, tool, latest.as_deref(), seq_clis::platform());
            if args.iter().any(|a| a == "--plan") {
                return print(plan);
            }
            let plan = plan.unwrap_or_else(|| fail(format!("{tool} has only one install")));
            let env = vec![("PATH".to_string(), path.clone())];
            let o = c
                .resolve_with_progress(&installs, &plan, &seq_clis::Idle, &env, &seq_clis::UpdateOptions::default(), &mut |p| emit("clis://update_progress", p))
                .unwrap_or_else(|e| fail(e));
            emit(if o.status == seq_clis::UpdateStatus::Updated { "clis://updated" } else { "clis://update_failed" }, o)
        }
        Some("update") if args.len() > 2 => {
            let tool = &args[2];
            let installs = c.annotate(seq_clis::scan_path(&path, &[tool.as_str()])).unwrap_or_else(|e| fail(e));
            let i = installs.iter().find(|i| i.shadowed_by.is_none()).unwrap_or_else(|| fail(format!("{tool} not found on PATH")));
            let to = opt(args, "--to").unwrap_or_else(|| {
                seq_clis::latest(http.as_ref(), tool, &registry, &github).map(|l| l.version).unwrap_or_else(|e| fail(e))
            });
            let plan = seq_clis::plan(i, &to, vec![]);
            let env = vec![("PATH".to_string(), path.clone())];
            let o = c
                .update_with_progress(i, &plan, &seq_clis::Idle, &env, &seq_clis::UpdateOptions::default(), &mut |p| {
                    emit("clis://update_progress", p)
                })
                .unwrap_or_else(|e| fail(e));
            let event = match o.status {
                seq_clis::UpdateStatus::Updated => "clis://updated",
                seq_clis::UpdateStatus::Failed | seq_clis::UpdateStatus::RolledBack => "clis://update_failed",
                _ => "clis://update_skipped",
            };
            emit(event, o)
        }
        _ => fail("usage: seqd clis scan | latest [tool] | pin <tool> <version> [--reason R] | unpin <tool> | plan <tool> [--to V] | release <tool> [--version V] | check | history [tool] [--limit N] | policy [--tested M] [--untested M] | platform | auth gh | resolve <tool> [--plan] [--to V] | update <tool> [--to V] [--path PATH] [--registry URL] [--github URL] [--http-fixtures DIR] [--data DIR]"),
    }
}

/// `seqd statusline --account ID`: Claude Code's statusLine command. Reads the statusline JSON on
/// stdin, stores its `rate_limits` (via "statusline") and prints a short line for Claude's footer.
pub fn statusline(args: &[String]) {
    use std::io::Read;
    let account = opt(args, "--account").unwrap_or_else(|| fail("--account required"));
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let dir = data_dir(args);
    std::fs::create_dir_all(&dir).ok();
    let line = match seq_usage::Usage::open(dir.join("usage.db"), tz(args))
        .and_then(|u| u.ingest_claude_live(&input, &account, now(args)))
    {
        Ok(v) => v
            .iter()
            .map(|l| {
                let w = match l.window {
                    seq_usage::WindowKind::FiveHour => "5h",
                    seq_usage::WindowKind::Weekly => "7d",
                    seq_usage::WindowKind::Monthly => "30d",
                    seq_usage::WindowKind::Other => "quota",
                };
                format!("{w} {:.0}%", l.used_pct)
            })
            .collect::<Vec<_>>()
            .join("  "),
        Err(_) => String::new(),
    };
    println!("{line}");
}

/// `seqd watch`: live event lines. Each poll rescans usage roots and re-checks account status;
/// only changes are emitted (see docs/CORE-API.md "v2 Live events").
pub fn watch(args: &[String]) {
    use std::collections::HashMap;
    let dir = data_dir(args);
    std::fs::create_dir_all(&dir).ok();
    let accounts = seq_accounts::Accounts::open(&dir, user_home()).unwrap_or_else(|e| fail(e));
    let u = seq_usage::Usage::open(dir.join("usage.db"), tz(args)).unwrap_or_else(|e| fail(e));
    let interval = opt(args, "--interval")
        .and_then(|i| i.parse().ok())
        .unwrap_or(2000u64);
    let once = args.iter().any(|a| a == "--once");
    // The CLI status command is a process start per account: ask on this period, not on every poll.
    let status_every = std::time::Duration::from_millis(
        opt(args, "--status-every")
            .and_then(|i| i.parse().ok())
            .unwrap_or(300_000u64),
    );
    let mut last_status_check: Option<std::time::Instant> = None;
    // New log lines are ingested when the files change; a full rescan is only the safety net.
    let rescan_every = std::time::Duration::from_millis(
        opt(args, "--rescan-every")
            .and_then(|i| i.parse().ok())
            .unwrap_or(600_000u64),
    );
    let mut last_rescan = std::time::Instant::now();
    let (wake_tx, wake_rx) = std::sync::mpsc::channel::<usize>();
    let mut watched: Vec<PathBuf> = vec![];
    let mut stop_tail: Option<std::sync::mpsc::Sender<()>> = None;
    let mut pending_wake = 0usize;
    let mut last_status: HashMap<String, Value> = HashMap::new();
    let mut last_limit: HashMap<(String, String), (i64, f64)> = HashMap::new();
    loop {
        let n = now(args);
        if last_status_check.is_none_or(|t| t.elapsed() >= status_every) {
            last_status_check = Some(std::time::Instant::now());
            for a in accounts.list().unwrap_or_default() {
                let Ok(st) = accounts.status(&a.id, Some(&program_for(args, &a.provider))) else {
                    continue;
                };
                let key = json!([st.state, st.identity, st.plan.as_ref().map(|p| &p.name)]);
                if last_status.get(&a.id) != Some(&key) {
                    last_status.insert(a.id.clone(), key);
                    emit("accounts://status", &st);
                }
            }
        }
        let now_roots = roots(args);
        let mut count = 0usize;
        if once {
            count = now_roots.iter().map(|r| u.scan(r).unwrap_or(0)).sum();
        } else {
            let dirs: Vec<PathBuf> = now_roots.iter().map(|r| r.dir.clone()).collect();
            if dirs != watched {
                // First pass, or an account was added or removed: watch the new set of folders.
                if let Some(s) = stop_tail.take() {
                    let _ = s.send(());
                }
                watched = dirs;
                let (stop_tx, stop_rx) = std::sync::mpsc::channel();
                stop_tail = Some(stop_tx);
                let tx = wake_tx.clone();
                let db = dir.join("usage.db");
                let zone = tz(args);
                let rs = now_roots.clone();
                std::thread::spawn(move || {
                    let Ok(u) = seq_usage::Usage::open(db, zone) else {
                        return;
                    };
                    let _ = seq_usage::watch::tail(&u, &rs, stop_rx, |n| {
                        let _ = tx.send(n);
                    });
                });
                last_rescan = std::time::Instant::now();
            } else if last_rescan.elapsed() >= rescan_every {
                last_rescan = std::time::Instant::now();
                count += now_roots
                    .iter()
                    .map(|r| u.scan(r).unwrap_or(0))
                    .sum::<usize>();
            }
            count += std::mem::take(&mut pending_wake);
            while let Ok(n) = wake_rx.try_recv() {
                count += n;
            }
        }
        if count > 0 {
            emit("usage://ingested", json!({"count": count}));
        }
        let hits = u.limit_hits(None, n).unwrap_or_default();
        for l in u.limits(None, n).unwrap_or_default() {
            let k = (l.account_id.clone(), seq_usage_window(&l.window));
            let prev = last_limit.get(&k).copied();
            if prev.is_some_and(|(at, _)| at >= l.observed_at) {
                continue;
            }
            emit("usage://limits", &l);
            if let Some(pct) = seq_usage::crossed_threshold(prev.map(|p| p.1), l.used_pct) {
                emit(
                    "usage://threshold",
                    json!({"account_id": l.account_id, "window": l.window, "pct": pct}),
                );
            }
            if let Some(h) = hits
                .iter()
                .find(|h| h.account_id == l.account_id && h.window == l.window)
            {
                emit("usage://limit_hit", h);
            }
            last_limit.insert(k, (l.observed_at, l.used_pct));
        }
        if once {
            return;
        }
        // Sleep until the next poll, or until the tail thread ingested something: limits follow it at once.
        if let Ok(n) = wake_rx.recv_timeout(std::time::Duration::from_millis(interval)) {
            pending_wake = n;
        }
    }
}
fn seq_usage_window(w: &seq_usage::WindowKind) -> String {
    serde_json::to_value(w)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// Serves `<dir>/<url with / replaced by _>.json` for offline runs against fixtures.
struct FileHttp(PathBuf);
impl seq_clis::Http for FileHttp {
    fn get(&self, url: &str) -> seq_clis::Result<String> {
        let name = url
            .split("://")
            .nth(1)
            .unwrap_or(url)
            .replace(['/', '@'], "_");
        std::fs::read_to_string(self.0.join(format!("{name}.json")))
            .map_err(|e| seq_clis::Error::Http(format!("{url}: {e}")))
    }
}

pub async fn mcp(args: &[String]) {
    if args.get(1).map(String::as_str) == Some("thread") {
        return mcp_thread(args).await;
    }
    if args.get(1).map(String::as_str) == Some("http") {
        return mcp_http(args).await;
    }
    let socket = opt(args, "--socket").unwrap_or_else(|| fail("--socket required"));
    let caller = seq_mcp::Caller {
        run_id: opt(args, "--run").unwrap_or_default(),
        depth: opt(args, "--depth")
            .and_then(|d| d.parse().ok())
            .unwrap_or(0),
    };
    let max = opt(args, "--max-depth")
        .and_then(|d| d.parse().ok())
        .unwrap_or(seq_mcp::DEFAULT_MAX_DEPTH);
    let h = Arc::new(seq_mcp::SocketHarness {
        path: socket.into(),
    });
    let mut server = seq_mcp::HarnessServer::new(h.clone(), caller.clone(), max);
    // Ticket 1053: a run in a thread gets that thread's tools here too, instead of a second `seqd mcp thread` server.
    if let Ok(scope) = sequence_core::threadtools::Scope::from_env(|k| std::env::var(k).ok()) {
        let db = std::env::var("SEQUENCE_DB").unwrap_or_else(|_| {
            data_dir(args)
                .join("sequence.db")
                .to_string_lossy()
                .into_owned()
        });
        match sequence_core::Store::open(&db) {
            Ok(mut store) => {
                store.set_steps_shown_here(steps_here());
                let thread = seq_mcp::thread::ThreadServer::new(
                    Arc::new(sequence_core::sync::Mutex::new(store)),
                    scope,
                )
                .with_app(h, caller);
                server = server.with_thread(thread);
            }
            Err(e) => eprintln!("seqd mcp: no thread tools, cannot open the store at {db}: {e}"),
        }
    }
    if let Err(e) = seq_mcp::serve_stdio(server).await {
        eprintln!("seqd mcp: {e}");
        std::process::exit(1);
    }
}

/// `seqd mcp thread`: Sequence's own MCP server for a Pilot inside one thread (Nova MCP slice 1). The thread and the
/// Pilot come from env (`SEQUENCE_THREAD_ID`, `SEQUENCE_PILOT_ID`, `SEQUENCE_THREAD_READ_ONLY`), set when the CLI is
/// launched for a turn; the store is `$SEQUENCE_DB`, else the data dir's; the app's socket `$SEQUENCE_SOCKET` (slice 2).
async fn mcp_thread(args: &[String]) {
    // stdout is the MCP channel: a refusal goes to stderr, in one line.
    let stop = |e: String| -> ! {
        eprintln!("seqd mcp thread: {e}");
        std::process::exit(2)
    };
    let scope = sequence_core::threadtools::Scope::from_env(|k| std::env::var(k).ok())
        .unwrap_or_else(|e| stop(e));
    let db = std::env::var("SEQUENCE_DB").unwrap_or_else(|_| {
        data_dir(args)
            .join("sequence.db")
            .to_string_lossy()
            .into_owned()
    });
    let mut store = sequence_core::Store::open(&db)
        .unwrap_or_else(|e| stop(format!("cannot open the store at {db}: {e}")));
    store.set_steps_shown_here(steps_here());
    let mut server =
        seq_mcp::thread::ThreadServer::new(Arc::new(sequence_core::sync::Mutex::new(store)), scope);
    // Started by the app: its harness socket hears each write and starts the agents `agent_spawn` asks for.
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let Some(socket) = env(seq_mcp::thread::ENV_SOCKET) {
        let caller = seq_mcp::Caller {
            run_id: env(seq_mcp::thread::ENV_RUN).unwrap_or_default(),
            depth: 0,
        };
        server = server.with_app(
            Arc::new(seq_mcp::SocketHarness {
                path: socket.into(),
            }),
            caller,
        );
    }
    if let Err(e) = seq_mcp::thread::serve_thread_stdio(server).await {
        eprintln!("seqd mcp thread: {e}");
        std::process::exit(1);
    }
}

/// `seqd mcp http --port <p>`: the thread tools over HTTP on 127.0.0.1 (Nova MCP slice 3), each connection scoped by its
/// `X-Sequence-Thread` and `X-Sequence-Pilot` headers; the store as for `seqd mcp thread`.
async fn mcp_http(args: &[String]) {
    let port = opt(args, "--port").unwrap_or_else(|| fail("--port required"));
    let db = std::env::var("SEQUENCE_DB").unwrap_or_else(|_| {
        data_dir(args)
            .join("sequence.db")
            .to_string_lossy()
            .into_owned()
    });
    let store = sequence_core::Store::open(&db)
        .unwrap_or_else(|e| fail(format!("cannot open the store at {db}: {e}")));
    let l = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}"))
        .await
        .unwrap_or_else(|e| fail(format!("127.0.0.1:{port}: {e}")));
    eprintln!(
        "seqd mcp http on {}",
        l.local_addr().map(|a| a.to_string()).unwrap_or(port)
    );
    if let Err(e) =
        seq_mcp::thread::serve_thread_http(l, Arc::new(sequence_core::sync::Mutex::new(store)))
            .await
    {
        eprintln!("seqd mcp http: {e}");
        std::process::exit(1);
    }
}

/// `seqd demo delegation --bins DIR`: a fake lead agent talks MCP to `seqd mcp`, which reaches this
/// process's harness over a socket. The lead delegates to a fake Codex sub-agent; approvals go to
/// a scripted human (allow everything except push). Prints one JSON line per step.
pub async fn demo(args: &[String]) {
    let bins =
        PathBuf::from(opt(args, "--bins").unwrap_or_else(|| "tests/fixtures/fake-bins".into()));
    let bins = std::fs::canonicalize(&bins).unwrap_or(bins);
    let dir = std::env::temp_dir().join(format!("seqd-demo-{}", std::process::id()));
    if let Err(e) = crate::brief::private_dir(&dir) {
        eprintln!("seqd demo: {e}");
        return;
    }
    let sock = dir.join("harness.sock");
    let t0 = std::time::Instant::now();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<(String, Value)>();

    let approver: seq_mcp::Approver = {
        let out = out_tx.clone();
        Arc::new(move |a: seq_mcp::ApprovalAsk| {
            let d = if a.label.contains("push") {
                seq_mcp::Decision::Deny
            } else {
                seq_mcp::Decision::Allow
            };
            let out = out.clone();
            async move {
                // Let the harness log line for the ask print first.
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                let _ = out.send((
                    "human".into(),
                    json!({"approval_for": a.run_id, "label": a.label, "decision": d}),
                ));
                d
            }
            .boxed()
        })
    };
    let exe = std::env::current_exe().unwrap_or_else(|e| fail(e));
    let spawner: seq_mcp::Spawner = {
        let (bins, exe, sock) = (bins.clone(), exe.clone(), sock.clone());
        Arc::new(move |sp: seq_mcp::Spawn| {
            let bins = bins.clone();
            // A Claude child gets the harness tools as itself: its own run id and depth, known before it starts.
            let mcp = (sp.agent == "claude").then(|| {
                seq_mcp::claude_mcp_config(
                    &exe.to_string_lossy(),
                    &sock.to_string_lossy(),
                    &sp.run_id,
                    sp.depth,
                )
            });
            async move {
                let (agent, account) = (sp.agent, sp.account_id);
                let bin = match agent.as_str() {
                    "codex" => "fake-codex",
                    "claude" => "fake-claude",
                    _ => "fake-acp",
                };
                let id = account.unwrap_or_else(|| format!("acc_{agent}"));
                let home = std::env::temp_dir().join(format!("seqd-demo-home-{id}"));
                let var = if agent == "codex" {
                    "CODEX_HOME"
                } else {
                    "CLAUDE_CONFIG_DIR"
                };
                let acct = seq_providers::AccountEnv {
                    account_id: id,
                    provider: agent,
                    config_dir: home.clone(),
                    env: vec![(var.into(), home.to_string_lossy().into())].into(),
                };
                let mut spec = seq_providers::SessionSpec::new(
                    bins.join(format!("{bin}{}", if cfg!(windows) { ".cmd" } else { "" })),
                    acct,
                );
                spec.args = sp.args;
                if let Some(cfg) = mcp {
                    spec.args.extend(["--mcp-config".into(), cfg]);
                }
                // A helper's slot at its real depth (ticket 1054), so its own helpers keep their reserve.
                let slot = sequence_core::agent_slots::global()
                    .acquire(0, sp.depth)
                    .await;
                spec.keepalive.push(std::sync::Arc::new(slot));
                seq_providers::open(spec).await.map_err(|e| e.to_string())
            }
            .boxed()
        })
    };
    let (log_tx, mut log_rx) = tokio::sync::mpsc::unbounded_channel();
    let store = sequence_core::Store::memory_db().unwrap_or_else(|e| fail(e));
    let h = seq_mcp::LocalHarness::with_log(
        store,
        approver,
        spawner,
        seq_mcp::DEFAULT_MAX_DEPTH,
        log_tx,
    );
    let hd: Arc<dyn seq_mcp::Harness> = Arc::new(h);
    {
        let sock = sock.clone();
        tokio::spawn(async move { seq_mcp::serve_socket(&sock, hd).await });
    }
    {
        let out = out_tx.clone();
        tokio::spawn(async move {
            while let Some(l) = log_rx.recv().await {
                let _ = out.send((
                    "harness".into(),
                    serde_json::to_value(l).unwrap_or_default(),
                ));
            }
        });
    }
    for _ in 0..50 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let mcp_argv = json!([exe, "mcp", "--socket", sock, "--run", "lead", "--depth", "0"]);
    let mut lead = tokio::process::Command::new(bins.join(if cfg!(windows) {
        "fake-lead.cmd"
    } else {
        "fake-lead"
    }));
    sequence_core::process::hide_console_tokio(&mut lead);
    lead.env("SEQ_MCP", mcp_argv.to_string())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut lead = lead.spawn().unwrap_or_else(|e| fail(e));
    let stdout = lead.stdout.take().unwrap_or_else(|| fail("no stdout"));
    {
        let out = out_tx.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = tokio::io::BufReader::new(stdout).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let v: Value = crate::json_from_str(&l).unwrap_or(Value::String(l));
                let _ = out.send(("lead".into(), v));
            }
            let _ = out.send(("lead".into(), json!({"lead": "exit"})));
        });
    }
    drop(out_tx);
    while let Some((who, v)) = out_rx.recv().await {
        let exit = v.get("lead") == Some(&json!("exit"));
        if !exit {
            println!(
                "{}",
                json!({"t_ms": t0.elapsed().as_millis() as u64, "from": who, "msg": v})
            );
        }
        if exit {
            break;
        }
    }
    let _ = lead.wait().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The words of a command that are not `--flag value` pairs.
fn words(args: &[String]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i < args.len() {
        if args[i].starts_with("--") {
            i += 2;
        } else {
            out.push(args[i].clone());
            i += 1;
        }
    }
    out
}

fn open_store(args: &[String]) -> sequence_core::Store {
    let db = std::env::var("SEQUENCE_DB").unwrap_or_else(|_| {
        let d = data_dir(args);
        let _ = std::fs::create_dir_all(&d);
        d.join("sequence.db").to_string_lossy().into_owned()
    });
    sequence_core::Store::open(&db).unwrap_or_else(|e| fail(e))
}

/// The factory's tickets: `$SEQUENCE_DB` (explicit), else `--data DIR/sequence.db`, else the path in `factory.json`.
/// An unset factory uses the default store for ordinary runs and isolated fake runs; an explicit factory data folder
/// needs a setting. Nothing is created in the cwd (T-184).
fn open_ticket_store(
    args: &[String],
) -> Result<sequence_core::Store, sequence_core::tickets::TicketError> {
    use sequence_core::factorystore;
    use sequence_core::tickets::TicketError;
    fn store_err(e: impl std::fmt::Display) -> TicketError {
        TicketError::Store {
            message: e.to_string(),
        }
    }
    if let Ok(db) = std::env::var("SEQUENCE_DB") {
        return sequence_core::Store::open(&db).map_err(store_err);
    }
    if opt(args, "--data").is_some() {
        let d = data_dir(args);
        let _ = std::fs::create_dir_all(&d);
        return sequence_core::Store::open(d.join("sequence.db")).map_err(store_err);
    }
    let data = data_dir(args);
    let setting = factorystore::setting_path(&data);
    match factorystore::load(&setting) {
        Ok(Some(path)) => {
            factorystore::check(&path).map_err(store_err)?;
            sequence_core::Store::open(&path).map_err(store_err)
        }
        Ok(None)
            if std::env::var_os("SEQUENCE_DATA").is_none()
                || sequence_core::fakeguard::env_signal().is_some() =>
        {
            std::fs::create_dir_all(&data).map_err(store_err)?;
            sequence_core::Store::open(data.join("sequence.db")).map_err(store_err)
        }
        Ok(None) => Err(store_err(
            "No factory store is set. Run `seqd factory use <path>`.",
        )),
        Err(e) => Err(store_err(e)),
    }
}

/// A structured refusal (`{"error":{code,...}}`) and exit 1.
fn refuse(e: impl serde::Serialize) -> ! {
    print(json!({ "error": e }));
    std::process::exit(1);
}

/// An invite asked for without `--relay` would stay on this computer and reach nobody: refused as the app refuses it,
/// `not_sent` (reason `no_relay`) with the app's sentence, and exit 1.
fn invite_not_sent() -> ! {
    use sequence_core::members::{MemberError, NotSent, NO_RELAY_SENTENCE};
    let mut e = serde_json::to_value(MemberError::NotSent(NotSent::NoRelay)).unwrap_or_default();
    e["message"] = NO_RELAY_SENTENCE.into();
    refuse(e)
}

/// `seqd members <init|invite|accept|list|invites|remove|agents> ...` (docs/CORE-API.md "D2 project members").
/// An invite goes only through a member relay (`--relay`); an accept with none is recorded on this computer.
pub fn members(args: &[String]) {
    use sequence_core::members::{Loopback, Role};
    let w = words(args);
    let arg = |i: usize, what: &str| -> String {
        w.get(i)
            .cloned()
            .unwrap_or_else(|| fail(format!("missing {what}")))
    };
    let s = open_store(args);
    // `--relay host:port --box <my box>`: deliver through a member relay (`seqd member-relay`) to the boxes on the
    // contacts list; without them an accept stays on this machine (the loopback) and an invite is refused.
    let net: Box<dyn sequence_core::members::MemberTransport> = match relay_of(&s, args) {
        Some(r) => Box::new(r),
        None => Box::new(Loopback::default()),
    };
    let net = net.as_ref();
    let me = |k: &str| opt(args, k).unwrap_or_else(|| fail(format!("missing {k}")));
    match w.get(1).map(String::as_str) {
        Some("init") => {
            let by = me("--by");
            let name = opt(args, "--name").unwrap_or_else(|| by.clone());
            match s.ensure_owner(&arg(2, "project"), &by, &name) {
                Ok(m) => print(json!({ "owner": m })),
                Err(e) => refuse(e),
            }
        }
        Some("invite") => {
            if opt(args, "--relay").is_none() {
                invite_not_sent();
            }
            let role = Role::parse(&opt(args, "--role").unwrap_or_else(|| "member".into()))
                .unwrap_or_else(|e| refuse(e));
            match s.invite(
                net,
                &arg(2, "project"),
                &me("--by"),
                &arg(3, "invitee"),
                role,
            ) {
                Ok(i) => print(i),
                Err(e) => refuse(e),
            }
        }
        Some("accept") => {
            let who = me("--as");
            let name = opt(args, "--name").unwrap_or_else(|| who.clone());
            // `--share a,b`: the person's own teammates to share with the project.
            let mut agents = vec![];
            for id in opt(args, "--share")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
            {
                match s.teammate(id) {
                    Ok(Some(t)) => agents.push(t),
                    _ => fail(format!("no teammate {id}")),
                }
            }
            match s.accept_invite(net, &arg(2, "code"), &who, &name, &agents) {
                Ok((m, shared)) => print(json!({ "member": m, "shared": shared })),
                Err(e) => refuse(e),
            }
        }
        Some("list") => match s.members(&arg(2, "project")) {
            Ok(v) => print(v),
            Err(e) => refuse(e),
        },
        Some("invites") => match s.invites(&arg(2, "project")) {
            Ok(v) => print(v),
            Err(e) => refuse(e),
        },
        Some("remove") => match s.remove_member(&arg(2, "project"), &me("--by"), &arg(3, "member"))
        {
            Ok(m) => print(json!({ "removed": m })),
            Err(e) => refuse(e),
        },
        Some("agents") => match s.shared_agents(&arg(2, "project")) {
            Ok(v) => print(v),
            Err(e) => refuse(e),
        },
        Some("access") => match s.access(&arg(2, "project"), &arg(3, "person")) {
            Ok(r) => print(json!({ "role": r })),
            Err(e) => refuse(e),
        },
        // Take what waits in my relay box and apply it: invites to accept, accepts of my invites.
        Some("sync") => {
            let Some(r) = relay_of(&s, args) else {
                fail("sync needs --relay host:port --box <my box>")
            };
            let mut out = vec![];
            for env in r.poll().unwrap_or_else(|e| fail(e)) {
                if let sequence_core::people::Envelope::Invite { invite, from_box } = &env {
                    // The inviter becomes a contact (with their box) so the accept can reach them.
                    if s.contact(&invite.invited_by).ok().flatten().is_none() {
                        let _ =
                            s.add_contact(&invite.invited_by, &invite.invited_by, Some(from_box));
                    }
                }
                let res = s.apply_envelope(&env);
                out.push(
                    json!({ "envelope": env, "applied": res.as_ref().is_ok(), "error": res.err() }),
                );
            }
            print(out)
        }
        _ => fail(
            "usage: seqd members <init|invite|accept|list|invites|remove|agents|access|sync> ...",
        ),
    }
}

fn relay_of(
    s: &sequence_core::Store,
    args: &[String],
) -> Option<sequence_core::memberrelay::RelayTransport> {
    let addr = opt(args, "--relay")?;
    let my_box = opt(args, "--box").unwrap_or_else(|| fail("--relay needs --box <my box>"));
    let contacts = s.contacts().unwrap_or_default();
    let boxes = contacts
        .iter()
        .filter_map(|c| Some((c.id.clone(), c.relay_box.clone()?)))
        .collect();
    let keys = contacts
        .into_iter()
        .filter_map(|c| Some((c.id, c.key?)))
        .collect();
    Some(sequence_core::memberrelay::RelayTransport {
        addr,
        my_box,
        boxes,
        keys,
        http: None,
        seal: None,
    })
}

/// `seqd contacts <add <id> [--name N] [--box B]|list|remove <id>|new-box>`: the global people list. A contact
/// grants no access; project membership does (`seqd members`).
pub fn contacts(args: &[String]) {
    let w = words(args);
    let s = open_store(args);
    let id = || w.get(2).cloned().unwrap_or_else(|| fail("missing id"));
    match w.get(1).map(String::as_str) {
        Some("add") => {
            let id = id();
            let name = opt(args, "--name").unwrap_or_else(|| id.clone());
            match s.add_contact(&id, &name, opt(args, "--box").as_deref()) {
                Ok(c) => print(c),
                Err(e) => refuse(e),
            }
        }
        Some("list") => match s.contacts() {
            Ok(v) => print(v),
            Err(e) => refuse(e),
        },
        Some("remove") => match s.remove_contact(&id()) {
            Ok(b) => print(json!({ "removed": b })),
            Err(e) => refuse(e),
        },
        // `box` is the read secret (keep it, pass it as `--box`); `post` is what to hand out (`contacts add --box`).
        Some("new-box") => {
            let b = sequence_core::memberrelay::new_box();
            print(json!({ "post": sequence_core::memberrelay::post_address(&b), "box": b }))
        }
        _ => fail("usage: seqd contacts <add|list|remove|new-box> ..."),
    }
}

/// `seqd workspaces <list [--for P]|create <name>|rename <id> <name>|link <id> <project|repo|workspace> <target>|
/// unlink <id> <kind> <target>|invite <id> <invitee> [--role R]|members <id>> --by <me>`: workspaces hold many projects
/// and repos (many-to-many) and reference each other. Invites accept with `seqd members accept`.
pub fn workspaces(args: &[String]) {
    use sequence_core::members::Role;
    use sequence_core::workspaces::LinkKind;
    let w = words(args);
    let s = open_store(args);
    let arg = |i: usize, what: &str| {
        w.get(i)
            .cloned()
            .unwrap_or_else(|| fail(format!("missing {what}")))
    };
    let by = || opt(args, "--by").unwrap_or_else(|| fail("missing --by"));
    let kind = |i: usize| LinkKind::parse(&arg(i, "kind")).unwrap_or_else(|e| refuse(e));
    let r = match w.get(1).map(String::as_str) {
        Some("list") => s
            .workspaces(opt(args, "--for").as_deref())
            .map(|v| json!(v)),
        Some("create") => s.create_workspace(&arg(2, "name"), &by()).map(|v| json!(v)),
        Some("rename") => s
            .rename_workspace(&arg(2, "workspace"), &by(), &arg(3, "name"))
            .map(|v| json!(v)),
        Some("link") => s
            .workspace_link(&arg(2, "workspace"), &by(), kind(3), &arg(4, "target"))
            .map(|v| json!(v)),
        Some("unlink") => s
            .workspace_unlink(&arg(2, "workspace"), &by(), kind(3), &arg(4, "target"))
            .map(|b| json!({ "unlinked": b })),
        Some("invite") => {
            let role = Role::parse(&opt(args, "--role").unwrap_or_else(|| "member".into()))
                .unwrap_or_else(|e| refuse(e));
            let net = relay_of(&s, args).unwrap_or_else(|| invite_not_sent());
            s.workspace_invite(&net, &arg(2, "workspace"), &by(), &arg(3, "invitee"), role)
                .map(|v| json!(v))
        }
        Some("members") => s.workspace_members(&arg(2, "workspace")).map(|v| json!(v)),
        _ => fail("usage: seqd workspaces <list|create|rename|link|unlink|invite|members> ..."),
    };
    match r {
        Ok(v) => print(v),
        Err(e) => refuse(e),
    }
}

/// `seqd member-relay [--listen 127.0.0.1:7790]`: run the mailbox relay for invites between machines (put TLS in
/// front of it; docs/TEAMMATES_SERVER.md).
pub fn member_relay(args: &[String]) {
    let at = opt(args, "--listen").unwrap_or_else(|| "127.0.0.1:7790".into());
    let l = std::net::TcpListener::bind(&at).unwrap_or_else(|e| fail(format!("{at}: {e}")));
    eprintln!(
        "member relay on {}",
        l.local_addr().map(|a| a.to_string()).unwrap_or(at)
    );
    sequence_core::memberrelay::serve(l)
}

/// `seqd memory <command> ['<json args>']`: one memory back-end command (docs/CORE-API.md "Memory back ends for the
/// Pilots redesign"). Prints the result, or `{"error":{code,message}}` and exits 1.
pub fn memory(args: &[String]) {
    use sequence_core::memapi::{call, ApiError, COMMANDS};
    let w = words(args);
    let Some(cmd) = w.get(1) else {
        fail(format!(
            "usage: seqd memory <command> ['<json args>'] ({})",
            COMMANDS.join(", ")
        ))
    };
    let a = match w.get(2) {
        Some(text) => crate::json_from_str(text).unwrap_or_else(|e| {
            refuse(ApiError {
                code: "invalid",
                message: format!("the arguments are not JSON: {e}"),
            })
        }),
        None => json!({}),
    };
    match call(&open_store(args), cmd, &a) {
        Ok(v) => print(v),
        Err(e) => refuse(e),
    }
}

/// `seqd session location <thread> [local|cloud]`: read or set where a session runs. Cloud: `coming_soon`.
/// `seqd chat <command> ['<json args>']`: one chat back-end command (docs/CORE-API.md "Chat back ends for the Pilots
/// redesign"). Prints the result, or `{"error":{code,message}}` and exits 1.
pub fn chat(args: &[String]) {
    use sequence_core::chatapi::{call, COMMANDS};
    let (cmd, a) = json_command(args, "chat", COMMANDS);
    match call(&open_store(args), &cmd, &a) {
        Ok(v) => print(v),
        Err(e) => refuse(e),
    }
}

/// The command name and JSON arguments of `seqd <area> <command> ['<json args>']`.
fn json_command(args: &[String], area: &str, commands: &[&str]) -> (String, Value) {
    use sequence_core::chatapi::ApiError;
    let w = words(args);
    let Some(cmd) = w.get(1) else {
        fail(format!(
            "usage: seqd {area} <command> ['<json args>'] ({})",
            commands.join(", ")
        ))
    };
    let a = match w.get(2) {
        Some(text) => crate::json_from_str(text).unwrap_or_else(|e| {
            refuse(ApiError::invalid(format!(
                "the arguments are not JSON: {e}"
            )))
        }),
        None => json!({}),
    };
    (cmd.clone(), a)
}

/// `seqd home <command> ['<json args>']`: one Home or Factory back-end command (docs/CORE-API.md "Home and Factory back
/// ends for the Pilots redesign") over the store, the factory store (`factory.json`, else the store) and the spend in
/// `usage.db`. Prints the result, or `{"error":{code,message}}` and exits 1.
pub fn home(args: &[String]) {
    use sequence_core::chatapi::ApiError;
    use sequence_core::homeapi::{call, Ctx, COMMANDS};
    let (cmd, a) = json_command(args, "home", COMMANDS);
    let store = open_store(args);
    let factory = home_factory(args).unwrap_or_else(|e| {
        refuse(ApiError {
            code: "store",
            message: e,
        })
    });
    let ctx = Ctx {
        store: &store,
        factory: &factory,
        now: now(args),
        tz: tz(args),
        spend: spend(args),
    };
    match call(&ctx, &cmd, &a) {
        Ok(v) => print(v),
        Err(e) => refuse(e),
    }
}

/// The factory's tickets for `seqd home`, as the app finds them: the store `factory.json` names, else the store itself.
fn home_factory(args: &[String]) -> Result<sequence_core::Store, String> {
    use sequence_core::factorystore;
    if std::env::var_os("SEQUENCE_DB").is_some() {
        return Ok(open_store(args));
    }
    match factorystore::load(&factorystore::setting_path(&data_dir(args)))? {
        Some(path) => {
            factorystore::check(&path)?;
            sequence_core::Store::open(&path).map_err(|e| e.to_string())
        }
        None => Ok(open_store(args)),
    }
}

/// Today's and this month's spend from the usage store, or why it could not be read.
pub(crate) fn spend(args: &[String]) -> Result<sequence_core::home::Spend, String> {
    let u = seq_usage::Usage::open(data_dir(args).join("usage.db"), tz(args))
        .map_err(|e| e.to_string())?;
    let s = u.spend(now(args)).map_err(|e| e.to_string())?;
    Ok(sequence_core::home::Spend {
        today_usd: s.today_usd,
        month_usd: s.month_usd,
        unpriced_tokens: s.unpriced_tokens,
        pilots: s.pilots,
    })
}

/// `seqd settings <command> ['<json args>']`: one settings, search or notifications command (docs/CORE-API.md "Settings,
/// search and notifications for the Pilots redesign"). Prints the result, or `{"error":{code,message}}` and exits 1.
pub fn settings(args: &[String]) {
    use sequence_core::chatapi::ApiError;
    use sequence_core::settingsapi::{call, COMMANDS};
    let w = words(args);
    let Some(cmd) = w.get(1) else {
        fail(format!(
            "usage: seqd settings <command> ['<json args>'] ({})",
            COMMANDS.join(", ")
        ))
    };
    let a = match w.get(2) {
        Some(text) => crate::json_from_str(text).unwrap_or_else(|e| {
            refuse(ApiError::invalid(format!(
                "the arguments are not JSON: {e}"
            )))
        }),
        None => json!({}),
    };
    match call(&open_store(args), cmd, &a) {
        Ok(v) => print(v),
        Err(e) => refuse(e),
    }
}

pub fn session(args: &[String]) {
    let w = words(args);
    if w.get(1).map(String::as_str) != Some("location") {
        fail("usage: seqd session location <thread> [local|cloud]");
    }
    let t: i64 = w
        .get(2)
        .and_then(|x| x.parse().ok())
        .unwrap_or_else(|| fail("missing thread id"));
    let s = open_store(args);
    match w.get(3) {
        Some(l) => match s.set_session_location(t, l) {
            Ok(l) => print(json!({ "thread": t, "location": l })),
            Err(e) => refuse(e),
        },
        None => match s.session_location(t) {
            Ok(Some(l)) => print(json!({ "thread": t, "location": l })),
            Ok(None) => fail(format!("there is no session {t}")),
            Err(e) => fail(e),
        },
    }
}

const TICKET_USAGE: &str = "usage: seqd ticket new --type <ui|backend|test|docs|security|bench> --title T --spec S [--check C]... [--acceptance id:text]... [--parent ID] [--role R] [--agent A] [--model M]
       seqd ticket list [--status S]
       seqd ticket show <id>
       seqd ticket move <id> <status> [--note N] [--link key=value]... [--cost USD] [--agent A] [--model M] [--repo DIR]
       seqd ticket fail <id> --reason R [--link key=value]... [--cost USD]
       seqd ticket hygiene [--apply] [--repo DIR]
       every command: [--by WHO] [--json] [--data DIR]";

/// A refused ticket call: `{"error":{code,message,...}}` on stdout with `--json`, else `error: ...` on stderr; exit 1.
fn ticket_refuse(as_json: bool, e: &sequence_core::tickets::TicketError) -> ! {
    if as_json {
        let mut v = serde_json::to_value(e).unwrap_or_else(|_| json!({}));
        v["message"] = json!(e.to_string());
        print(json!({ "error": v }));
    } else {
        eprintln!("error: {e}");
    }
    std::process::exit(1);
}
fn ticket_usage(as_json: bool, msg: &str) -> ! {
    if as_json {
        print(json!({ "error": { "code": "usage", "message": format!("{msg}\n{TICKET_USAGE}") } }));
    } else {
        eprintln!("{msg}\n{TICKET_USAGE}");
    }
    std::process::exit(1);
}

fn ticket_text(t: &sequence_core::tickets::Ticket, tz: &jiff::tz::TimeZone) -> String {
    use sequence_core::tickets::{next_moves, Status, MAX_FAILED_ROUNDS};
    use std::fmt::Write as _;
    let or_dash = |s: &str| {
        if s.is_empty() {
            "-".to_string()
        } else {
            s.to_string()
        }
    };
    let mut o = String::new();
    let _ = writeln!(
        o,
        "ticket {}  {}  {}  retries {}/{}",
        t.id,
        t.status,
        t.kind.as_str(),
        t.retries,
        MAX_FAILED_ROUNDS
    );
    let _ = writeln!(o, "title: {}", t.title);
    if !t.spec.is_empty() {
        let _ = writeln!(o, "spec: {}", t.spec.replace('\n', "\n  "));
    }
    if !t.checks.is_empty() {
        let _ = writeln!(o, "checks:");
        for c in &t.checks {
            let _ = writeln!(o, "  - {c}");
        }
    }
    if !t.acceptance.is_empty() {
        let _ = writeln!(o, "acceptance:");
        for item in &t.acceptance {
            let mark = if item.passes { "x" } else { " " };
            let _ = writeln!(o, "  - {}: {} [{}]", item.id, item.text, mark);
        }
    }
    let _ = writeln!(
        o,
        "role: {}  agent: {}  model: {}",
        or_dash(&t.role),
        or_dash(&t.agent),
        or_dash(&t.model)
    );
    let cost = match t.cost_usd {
        None => "unpriced".to_string(),
        Some(c) if c > 0.0 && c < 0.01 => format!("${c:.4}"),
        Some(c) => format!("${c:.2}"),
    };
    let _ = writeln!(o, "cost: {cost}");
    if let Some(p) = t.parent {
        let _ = writeln!(o, "parent: {p}");
    }
    if !t.links.is_empty() {
        let _ = writeln!(o, "links:");
        for l in &t.links {
            let _ = writeln!(o, "  {} = {}", l.key, l.value);
        }
    }
    let next: Vec<&str> = next_moves(t.status).iter().map(|s| s.as_str()).collect();
    if !next.is_empty() {
        let fail = matches!(t.status, Status::Checking | Status::Gates | Status::Review);
        let _ = writeln!(
            o,
            "next: {}{}",
            next.join(", "),
            if fail { "; or fail" } else { "" }
        );
    }
    let _ = writeln!(o, "history:");
    for e in &t.history {
        let at = jiff::Timestamp::from_millisecond(e.at)
            .map(|ts| {
                ts.to_zoned(tz.clone())
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|_| e.at.to_string());
        let from = e.from.map(|f| format!("{f} -> ")).unwrap_or_default();
        let mut line = format!("  {at}  {}  {}  {from}{}", e.actor, e.kind.as_str(), e.to);
        if matches!(
            e.kind,
            sequence_core::tickets::MoveKind::Return | sequence_core::tickets::MoveKind::Escalate
        ) && e.retries > 0
        {
            let _ = write!(line, "  (round {})", e.retries);
        }
        if !e.note.is_empty() {
            let _ = write!(line, "  {}", e.note);
        }
        let _ = writeln!(o, "{line}");
    }
    o
}

/// What `--by`, `--note`, `--link key=value`, `--cost USD`, `--agent` and `--model` add to a move or a failure.
fn ticket_step(
    args: &[String],
) -> Result<sequence_core::tickets::Step, sequence_core::tickets::TicketError> {
    use sequence_core::tickets::{Link, Step, TicketError};
    let bad = |field: &str, reason: String| TicketError::Invalid {
        field: field.into(),
        reason,
    };
    let mut links = vec![];
    for l in opts(args, "--link") {
        let Some((k, v)) = l.split_once('=') else {
            return Err(bad("link", format!("{l:?}: use key=value")));
        };
        links.push(Link::new(k.trim(), v));
    }
    let cost_usd = match opt(args, "--cost") {
        None => None,
        Some(c) => {
            let usd = c.trim().trim_start_matches('$').parse::<f64>();
            Some(usd.map_err(|_| bad("cost", format!("{c:?} is not an amount in US dollars")))?)
        }
    };
    Ok(Step {
        actor: opt(args, "--by").unwrap_or_else(|| "cli".into()),
        note: opt(args, "--note").unwrap_or_default(),
        links,
        cost_usd,
        agent: opt(args, "--agent"),
        model: opt(args, "--model"),
    })
}

/// `seqd ticket <new|list|show|move|fail|hygiene> ...`: the software factory's tickets (docs/plans/PLAN-software-factory.md,
/// docs/CORE-API.md "Tickets"). Without `--data` or `$SEQUENCE_DB` this is the configured factory store. Plain text by
/// default, `--json` for machines.
pub fn ticket(args: &[String]) {
    use sequence_core::tickets::{AcceptanceItem, NewTicket, Status, TicketError, TicketType};
    let as_json = args.iter().any(|a| a == "--json");
    let apply = args.iter().any(|a| a == "--apply");
    // `--json` and `--apply` take no value; every other flag does, which is what `words` and `opt` expect.
    let args: Vec<String> = args
        .iter()
        .filter(|a| *a != "--json" && *a != "--apply")
        .cloned()
        .collect();
    let args = &args[..];
    let w = words(args);
    let bad = |field: &str, reason: String| -> TicketError {
        TicketError::Invalid {
            field: field.into(),
            reason,
        }
    };
    let names = |all: &[&str]| all.join(", ");
    let status_of = |s: &str| {
        Status::parse(s).ok_or_else(|| {
            let all: Vec<&str> = Status::ALL.iter().map(|s| s.as_str()).collect();
            bad("status", format!("{s:?} is not one of {}", names(&all)))
        })
    };
    let id_at = |i: usize| -> i64 {
        match w.get(i) {
            None => ticket_usage(as_json, "missing ticket id"),
            Some(x) => x
                .parse()
                .unwrap_or_else(|_| ticket_usage(as_json, &format!("{x:?} is not a ticket id"))),
        }
    };
    let step = || ticket_step(args).unwrap_or_else(|e| ticket_refuse(as_json, &e));
    let need =
        |k: &str| opt(args, k).unwrap_or_else(|| ticket_usage(as_json, &format!("missing {k}")));
    let tz = tz(args);
    match w.get(1).map(String::as_str) {
        Some("new" | "list" | "show" | "move" | "fail" | "hygiene") => {}
        _ => ticket_usage(as_json, "seqd ticket: what to do?"),
    }
    let store = match open_ticket_store(args) {
        Ok(s) => s,
        Err(e) => ticket_refuse(as_json, &e),
    };
    let one = |r: Result<sequence_core::tickets::Ticket, TicketError>| match r {
        Ok(t) if as_json => print(&t),
        Ok(t) => print!("{}", ticket_text(&t, &tz)),
        Err(e) => ticket_refuse(as_json, &e),
    };
    match w.get(1).map(String::as_str) {
        Some("new") => {
            let kind = need("--type");
            let (title, spec) = (need("--title"), need("--spec"));
            let parent = opt(args, "--parent").map(|p| {
                p.parse::<i64>()
                    .unwrap_or_else(|_| ticket_usage(as_json, &format!("{p:?} is not a ticket id")))
            });
            let Some(kind) = TicketType::parse(&kind) else {
                let all: Vec<&str> = TicketType::ALL.iter().map(|t| t.as_str()).collect();
                ticket_refuse(
                    as_json,
                    &bad("type", format!("{kind:?} is not one of {}", names(&all))),
                )
            };
            let acceptance = opts(args, "--acceptance")
                .into_iter()
                .map(|value| {
                    let Some((id, text)) = value.split_once(':') else {
                        return Err(bad("acceptance", format!("{value:?}: use id:text")));
                    };
                    Ok(AcceptanceItem {
                        id: id.into(),
                        text: text.into(),
                        passes: false,
                    })
                })
                .collect::<Result<Vec<_>, _>>()
                .unwrap_or_else(|e| ticket_refuse(as_json, &e));
            let new = NewTicket {
                kind,
                title,
                spec,
                checks: opts(args, "--check"),
                acceptance,
                role: opt(args, "--role"),
                agent: opt(args, "--agent").unwrap_or_default(),
                model: opt(args, "--model").unwrap_or_default(),
                parent,
                actor: opt(args, "--by").unwrap_or_else(|| "cli".into()),
            };
            one(store.file_ticket(&new))
        }
        Some("list") => {
            let status = opt(args, "--status")
                .map(|s| status_of(&s).unwrap_or_else(|e| ticket_refuse(as_json, &e)));
            match store.tickets(status) {
                Ok(v) if as_json => print(v),
                Ok(v) if v.is_empty() => println!("no tickets"),
                Ok(v) => {
                    for t in v {
                        println!(
                            "{:>4}  {:<12}  {:<8}  {}",
                            t.id,
                            t.status.as_str(),
                            t.kind.as_str(),
                            t.title
                        );
                    }
                }
                Err(e) => ticket_refuse(as_json, &e),
            }
        }
        Some("show") => {
            let id = id_at(2);
            match store.ticket(id) {
                Ok(Some(t)) => one(Ok(t)),
                Ok(None) => ticket_refuse(as_json, &TicketError::NoSuchTicket { id }),
                Err(e) => ticket_refuse(as_json, &e),
            }
        }
        Some("move") => {
            let id = id_at(2);
            let to = match w.get(3) {
                None => ticket_usage(as_json, "missing the status to move to"),
                Some(s) => status_of(s).unwrap_or_else(|e| ticket_refuse(as_json, &e)),
            };
            let step = step();
            if to == Status::Done {
                if let Ok(Some(t)) = store.ticket(id) {
                    if sequence_core::tickets::transition(t.status, Status::Done).is_some() {
                        let repo = opt(args, "--repo")
                            .map(std::path::PathBuf::from)
                            .or_else(|| std::env::current_dir().ok())
                            .unwrap_or_else(|| std::path::PathBuf::from("."));
                        if let Err(e) =
                            sequence_core::factory::refuse_done_off_main(&t, &step.links, &repo)
                        {
                            ticket_refuse(as_json, &e);
                        }
                    }
                }
            }
            one(store.move_ticket(id, to, &step))
        }
        Some("fail") => {
            let id = id_at(2);
            let reason = need("--reason");
            let mut step = step();
            step.note = reason;
            one(store.fail_ticket(id, &step))
        }
        Some("hygiene") => {
            use sequence_core::factory::{apply_hygiene, plan_hygiene, NOVA_RESET};
            let repo = opt(args, "--repo").map(std::path::PathBuf::from);
            let tickets = match store.tickets(None) {
                Ok(v) => v,
                Err(e) => ticket_refuse(as_json, &e),
            };
            if repo.is_none() && tickets.iter().any(|t| t.status == Status::Done) {
                ticket_refuse(
                    as_json,
                    &sequence_core::tickets::TicketError::Invalid {
                        field: "repo".into(),
                        reason: "--repo is required for ticket hygiene".into(),
                    },
                );
            }
            let plan = plan_hygiene(&tickets, repo.as_deref(), NOVA_RESET)
                .unwrap_or_else(|e| ticket_refuse(as_json, &e));
            if apply {
                if let Err(e) = apply_hygiene(
                    &store,
                    &plan,
                    &opt(args, "--by").unwrap_or_else(|| "orchestrator".into()),
                ) {
                    ticket_refuse(as_json, &e);
                }
            }
            if as_json {
                print(json!({
                    "applied": apply,
                    "steps": plan.iter().map(|p| json!({
                        "id": p.id,
                        "from": p.from.as_str(),
                        "to": p.to.as_str(),
                        "note": p.note,
                    })).collect::<Vec<_>>(),
                }));
            } else if plan.is_empty() {
                println!("no hygiene steps");
            } else {
                if !apply {
                    println!("hygiene (dry run; pass --apply to write):");
                }
                for p in &plan {
                    println!(
                        "{:>4}  {:<12} -> {:<12}  {}",
                        p.id,
                        p.from.as_str(),
                        p.to.as_str(),
                        p.note
                    );
                }
            }
        }
        _ => ticket_usage(as_json, "seqd ticket: what to do?"),
    }
}

const BRAIN_USAGE: &str = "seqd brain import [--from DIR]   the person's Claude Code transcripts and memory files under DIR (default ~/.claude/projects) into <data dir>/brain.db; a second run reads only what is new
seqd brain query --question TEXT [--keyword WORD]... [--project DIR] [--any] [--since DATE] [--max N]   what query_user_brain answers the person's own seat (project: the current folder)
every command: [--json] [--data DIR]";

/// `seqd brain`: import the person's history into the brain beside the store, or ask it what `query_user_brain` would
/// answer the person's own seat. Reads only the folder named; writes only `<data dir>/brain.db`.
pub fn brain(args: &[String]) {
    use sequence_core::brain::{self, BrainAsk, BrainStore, Here};
    let as_json = args.iter().any(|a| a == "--json");
    let any = args.iter().any(|a| a == "--any");
    // The flags that take no value go first, so `opt` reads every other flag's value.
    let args: Vec<String> = args
        .iter()
        .filter(|a| *a != "--json" && *a != "--any")
        .cloned()
        .collect();
    let args = &args[..];
    let data = data_dir(args);
    let db = brain::db_path(&data);
    let refuse = |code: &str, message: &str| -> ! {
        if as_json {
            print(json!({ "error": { "code": code, "message": message } }));
        } else {
            eprintln!("error: {message}");
        }
        std::process::exit(1);
    };
    match words(args).get(1).map(String::as_str) {
        Some("import") => {
            let from = opt(args, "--from")
                .map(PathBuf::from)
                .unwrap_or_else(|| user_home().join(".claude").join("projects"));
            if !from.is_dir() {
                refuse("no_source", &format!("{} is not a folder", from.display()));
            }
            if let Err(e) = std::fs::create_dir_all(&data) {
                refuse("store", &e.to_string());
            }
            let mut store =
                BrainStore::open(&db).unwrap_or_else(|e| refuse("store", &e.to_string()));
            let report = brain::import(&mut store, &from)
                .unwrap_or_else(|e| refuse("store", &e.to_string()));
            let (sources, chunks) = store.counts().unwrap_or_default();
            drop(store);
            let bytes = ["", "-wal"]
                .iter()
                .filter_map(|x| std::fs::metadata(format!("{}{x}", db.display())).ok())
                .map(|m| m.len())
                .sum::<u64>();
            if as_json {
                print(json!({
                    "db": db, "from": from, "report": report, "sources": sources, "chunks": chunks, "bytes": bytes,
                }));
            } else {
                println!(
                    "Imported {} new chunks from {} files ({} unchanged, {} redactions) in {:.1} s.\n{} holds {chunks} chunks from {sources} files, {bytes} bytes.",
                    report.chunks_added,
                    report.files,
                    report.unchanged,
                    report.redactions,
                    report.millis as f64 / 1000.0,
                    db.display(),
                );
            }
        }
        Some("query") => {
            if !db.is_file() {
                refuse(
                    "no_brain",
                    &format!("no brain at {}: run seqd brain import first", db.display()),
                );
            }
            let project = opt(args, "--project").or_else(|| {
                std::env::current_dir()
                    .ok()
                    .map(|d| d.to_string_lossy().into_owned())
            });
            let ask = BrainAsk {
                question: opt(args, "--question").unwrap_or_default(),
                keywords: opts(args, "--keyword"),
                kind: None,
                project: Some(if any { "any" } else { "this" }.into()),
                since: opt(args, "--since"),
                max_quotes: opt(args, "--max").and_then(|n| n.parse().ok()),
            };
            let here = Here {
                project,
                now_ms: seq_accounts::now_ms(),
            };
            let store =
                BrainStore::open_read_only(&db).unwrap_or_else(|e| refuse("store", &e.to_string()));
            let reply = match store.ask(&ask, &here) {
                Ok(a) => a.reply,
                Err(e) => refuse("usage", &e),
            };
            if as_json {
                println!("{}", reply.to_json());
            } else {
                let v = reply.to_value();
                let s = |x: &Value| x.as_str().unwrap_or("").to_string();
                println!("{} ({})", s(&v["status"]), s(&v["confidence"]));
                for q in v["quotes"].as_array().into_iter().flatten() {
                    println!(
                        "{} {}:{} {}: {}",
                        s(&q["date"]),
                        s(&q["path"]),
                        q["line"],
                        s(&q["author"]),
                        s(&q["text"])
                    );
                }
            }
        }
        _ => refuse("usage", &format!("seqd brain: what to do?\n{BRAIN_USAGE}")),
    }
}

const CORPUS_USAGE: &str = "seqd corpus add --kind folder|transcripts|slack_export --path DIR --name NAME [--acl TAG]   register a source (nothing is read yet)
seqd corpus add --kind connector --connector ID --tool NAME [--args JSON] --name NAME [--acl TAG]   a live source: one read-only tool of a connector from Settings > Connectors
seqd corpus list   the sources, when each last synced and its last error
seqd corpus sync [--name NAME]   pull every source (or one), summarize what is new, embed what has no vector; a second run with nothing new does no work
seqd corpus search --query TEXT [--tag TAG]... [--all] [--budget TOKENS]   the best passages the tags may read, with citations (--all: every tag, for the owner)
seqd corpus read --id N [--tag TAG]... [--all]   a whole document the tags may read
seqd corpus grant --key HEX --tag TAG...   the tags a computer's key may read over the corpus channel ([]: the public documents); a granted computer's corpus channel opens to this one
seqd corpus grant --key HEX --revoke   take the grant away
seqd corpus grants   the grants as stored
seqd corpus remove --name NAME   the source and everything it brought
seqd corpus setup [--yes]   what this computer needs for search by meaning (a local embedding model); with --yes it installs and downloads it, without it only says what it would do
every command: [--json] [--data DIR]";

/// Connector rows the app's store holds, for `connector` sources: none when the store is absent (a corpus-only data
/// dir) — a connector source is then refused by name at sync.
fn connector_rows(data: &std::path::Path) -> Vec<sequence_core::connectors::Connector> {
    let db = data.join("sequence.db");
    if !db.is_file() {
        return vec![];
    }
    seq_mcp::plugins::runnable(
        sequence_core::Store::open_read_only(&db)
            .and_then(|s| s.connectors())
            .unwrap_or_default(),
    )
}

/// The OS credential store for `connector` sources, same as the app's (seq-shell's `connectors::Vault`).
struct CorpusVault;

impl sequence_core::connectors::Secrets for CorpusVault {
    fn put(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        seq_vault::connector_store(id, key, value).map_err(|e| e.to_string())
    }
    fn get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        seq_vault::connector_load(id, key).map_err(|e| e.to_string())
    }
    fn delete(&self, id: &str, key: &str) -> Result<(), String> {
        seq_vault::connector_delete(id, key).map_err(|e| e.to_string())
    }
}

/// `seqd corpus`: the company corpus (`<data dir>/corpus.db`): register sources, keep them current, search them.
pub fn corpus(args: &[String]) {
    use sequence_core::corpus::{
        self, auto,
        summarize::{Extractive, Or},
        CorpusStore, Reader,
    };
    let as_json = args.iter().any(|a| a == "--json");
    let all = args.iter().any(|a| a == "--all");
    let yes = args.iter().any(|a| a == "--yes");
    let args: Vec<String> = args
        .iter()
        .filter(|a| *a != "--json" && *a != "--all" && *a != "--yes")
        .cloned()
        .collect();
    let args = &args[..];
    let data = data_dir(args);
    let db = corpus::db_path(&data);
    let refuse = |code: &str, message: &str| -> ! {
        if as_json {
            print(json!({ "error": { "code": code, "message": message } }));
        } else {
            eprintln!("error: {message}");
        }
        std::process::exit(1);
    };
    let open = || -> CorpusStore {
        if let Err(e) = std::fs::create_dir_all(&data) {
            refuse("store", &e.to_string());
        }
        CorpusStore::open(&db).unwrap_or_else(|e| refuse("store", &e.to_string()))
    };
    let reader = |s: &CorpusStore| -> Reader {
        if all {
            Reader::new(s.all_tags().unwrap_or_default())
        } else {
            Reader::new(opts(args, "--tag"))
        }
    };
    let when = |ms: i64| {
        if ms == 0 {
            "never".to_string()
        } else {
            ms.to_string()
        }
    };
    match words(args).get(1).map(String::as_str) {
        Some("add") => {
            let (Some(kind), Some(name)) = (opt(args, "--kind"), opt(args, "--name")) else {
                refuse(
                    "usage",
                    &format!("seqd corpus add needs --kind and --name\n{CORPUS_USAGE}"),
                );
            };
            let config = if kind == "connector" {
                let (Some(id), Some(tool)) = (opt(args, "--connector"), opt(args, "--tool")) else {
                    refuse(
                        "usage",
                        &format!("a connector source needs --connector and --tool\n{CORPUS_USAGE}"),
                    );
                };
                let args_v = match opt(args, "--args") {
                    Some(a) => crate::json_from_str::<Value>(&a)
                        .unwrap_or_else(|e| refuse("usage", &format!("--args is not JSON: {e}"))),
                    None => json!({}),
                };
                let config = json!({ "connector": id, "tool": tool, "args": args_v }).to_string();
                // Refuse here what a sync would refuse later, with the app's rows live.
                use sequence_core::corpus::adapters::connector::ConnectorSource;
                ConnectorSource::for_config(&config, &connector_rows(&data), &CorpusVault)
                    .unwrap_or_else(|e| refuse("usage", &e));
                config
            } else {
                let Some(path) = opt(args, "--path") else {
                    refuse(
                        "usage",
                        &format!("seqd corpus add needs --path\n{CORPUS_USAGE}"),
                    );
                };
                let path = std::fs::canonicalize(&path)
                    .unwrap_or_else(|e| refuse("no_source", &format!("{path}: {e}")));
                let config = json!({ "path": path }).to_string();
                if let Err(e) = auto::adapter_for(&kind, &config) {
                    refuse("usage", &e);
                }
                config
            };
            let s = open();
            let row = s
                .source(
                    &kind,
                    &name,
                    &config,
                    opt(args, "--acl").as_deref().unwrap_or(""),
                )
                .unwrap_or_else(|e| refuse("store", &e.to_string()));
            if as_json {
                print(json!({ "source": row.name, "kind": row.kind, "acl": row.acl }));
            } else {
                println!(
                    "Registered {} ({}). Run: seqd corpus sync",
                    row.name, row.kind
                );
            }
        }
        Some("grant") | Some("grants") => {
            let s = open();
            if words(args).get(1).map(String::as_str) == Some("grants") {
                let rows = s
                    .corpus_grants()
                    .unwrap_or_else(|e| refuse("store", &e.to_string()));
                if as_json {
                    let list: Vec<Value> = rows
                        .iter()
                        .map(|(k, t)| json!({ "key": k, "tags": t }))
                        .collect();
                    print(json!({ "grants": list }));
                } else if rows.is_empty() {
                    println!("No grants: only this person's computers may ask.");
                } else {
                    for (k, t) in &rows {
                        let what = if t.is_empty() {
                            "public documents".to_string()
                        } else {
                            t.join(", ")
                        };
                        println!("{k}   {what}");
                    }
                }
                return;
            }
            let Some(key) = opt(args, "--key") else {
                refuse(
                    "usage",
                    &format!("seqd corpus grant needs --key\n{CORPUS_USAGE}"),
                );
            };
            if !(key.len() == 64
                && key
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
            {
                refuse(
                    "usage",
                    "--key is a computer's 64-character lowercase hex key",
                );
            }
            let tags = opts(args, "--tag");
            let revoke = args.iter().any(|a| a == "--revoke");
            if !revoke && tags.is_empty() {
                refuse(
                    "usage",
                    "give --tag at least once, or --revoke (a grant with no tags reads the public documents: give it --tag public)",
                );
            }
            if revoke {
                let had = s
                    .revoke_grant(&key)
                    .unwrap_or_else(|e| refuse("store", &e.to_string()));
                if as_json {
                    print(json!({ "key": key, "revoked": had }));
                } else {
                    println!("{}", if had { "Revoked." } else { "It had no grant." });
                }
            } else {
                s.set_grant(&key, &tags)
                    .unwrap_or_else(|e| refuse("store", &e.to_string()));
                if as_json {
                    print(json!({ "key": key, "tags": tags }));
                } else {
                    println!("Granted {key}: {}", tags.join(", "));
                }
            }
        }
        Some("list") => {
            let s = open();
            let rows = s
                .sources()
                .unwrap_or_else(|e| refuse("store", &e.to_string()));
            let (sources, docs, chunks, vectors) = s.counts().unwrap_or_default();
            if as_json {
                let list: Vec<Value> = rows
                    .iter()
                    .map(|r| json!({ "name": r.name, "kind": r.kind, "acl": r.acl, "last_sync": r.last_sync, "last_error": r.last_error }))
                    .collect();
                print(
                    json!({ "sources": list, "documents": docs, "chunks": chunks, "vectors": vectors }),
                );
            } else {
                for r in &rows {
                    println!(
                        "{} ({}) last sync {} {}",
                        r.name,
                        r.kind,
                        when(r.last_sync),
                        r.last_error
                    );
                }
                println!("{sources} sources, {docs} documents, {chunks} chunks, {vectors} vectors");
            }
        }
        Some("sync") => {
            let mut s = open();
            let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
            // A running Ollama with a chat model writes the summary; the extractive writer answers when it cannot.
            let writer = seq_providers::ollama_summary::OllamaSummarizer::detect();
            let only = opt(args, "--name");
            let emb = embedder
                .as_ref()
                .map(|e| e as &dyn sequence_core::memembed::Embedder);
            let now = seq_accounts::now_ms();
            let rows = connector_rows(&data);
            let round = match writer {
                Some(m) => s.sync_all_live(
                    only.as_deref(),
                    &Or(m, Extractive),
                    emb,
                    &rows,
                    &CorpusVault,
                    now,
                ),
                None => {
                    s.sync_all_live(only.as_deref(), &Extractive, emb, &rows, &CorpusVault, now)
                }
            }
            .unwrap_or_else(|e| refuse("store", &e.to_string()));
            let failed = round
                .sources
                .iter()
                .any(|(_, r)| r.as_ref().map_or(true, |r| !r.error.is_empty()));
            if as_json {
                let list: Vec<Value> = round
                    .sources
                    .iter()
                    .map(|(n, r)| match r {
                        Ok(r) => json!({ "source": n, "new": r.new, "changed": r.changed, "same": r.same, "error": r.error }),
                        Err(e) => json!({ "source": n, "error": e }),
                    })
                    .collect();
                print(
                    json!({ "sources": list, "summarized": round.summarized, "embedded": round.embedded, "embedder": embedder.is_some() }),
                );
            } else {
                for (n, r) in &round.sources {
                    match r {
                        Ok(r) if r.error.is_empty() => {
                            println!(
                                "{n}: {} new, {} changed, {} unchanged",
                                r.new, r.changed, r.same
                            )
                        }
                        Ok(r) => println!("{n}: stopped: {}", r.error),
                        Err(e) => println!("{n}: {e}"),
                    }
                }
                println!(
                    "{} summarized, {} embedded{}",
                    round.summarized,
                    round.embedded,
                    if embedder.is_some() {
                        ""
                    } else {
                        " (no local embedding model: searching by words)"
                    }
                );
            }
            if failed {
                std::process::exit(1);
            }
        }
        Some("search") => {
            let Some(q) = opt(args, "--query") else {
                refuse(
                    "usage",
                    &format!("seqd corpus search needs --query\n{CORPUS_USAGE}"),
                );
            };
            let s = open();
            let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
            let budget = opt(args, "--budget")
                .and_then(|n| n.parse().ok())
                .unwrap_or(1500);
            let found = s
                .search(
                    &q,
                    &reader(&s),
                    embedder
                        .as_ref()
                        .map(|e| e as &dyn sequence_core::memembed::Embedder),
                    budget,
                )
                .unwrap_or_else(|e| refuse("store", &e.to_string()));
            if as_json {
                let hits: Vec<Value> = found
                    .hits
                    .iter()
                    .map(|h| json!({ "id": h.doc_id, "source": h.source, "title": h.title, "author": h.author, "ts": h.ts, "url": h.url, "summary": h.summary, "text": h.text, "why": h.why }))
                    .collect();
                print(
                    json!({ "hits": hits, "left_out": found.left_out, "semantic": found.semantic }),
                );
            } else {
                for h in &found.hits {
                    println!("[{}] {} ({}, id {})", h.source, h.title, h.why, h.doc_id);
                    if !h.summary.is_empty() {
                        println!("  summary: {}", h.summary);
                    }
                    for l in h.text.lines() {
                        println!("  {l}");
                    }
                }
                println!("{} passages, {} left out", found.hits.len(), found.left_out);
            }
        }
        Some("read") => {
            let Some(id) = opt(args, "--id").and_then(|n| n.parse::<i64>().ok()) else {
                refuse(
                    "usage",
                    &format!("seqd corpus read needs --id\n{CORPUS_USAGE}"),
                );
            };
            let s = open();
            match s.read_doc(id, &reader(&s)) {
                Ok(Some(d)) if as_json => print(
                    json!({ "id": d.id, "source": d.source, "title": d.title, "author": d.author, "ts": d.ts, "url": d.url, "summary": d.summary, "text": d.text }),
                ),
                Ok(Some(d)) => println!("{} ({})\n{}", d.title, d.source, d.text),
                Ok(None) => refuse("not_found", "no such document, or no tag that may read it"),
                Err(e) => refuse("store", &e.to_string()),
            }
        }
        Some("setup") => {
            use seq_providers::embed_setup::{plan, Found, Os, Step, MODEL};
            let on_path = |program: &str| {
                std::env::var_os("PATH").is_some_and(|p| {
                    std::env::split_paths(&p).any(|d| {
                        d.join(program).is_file() || d.join(format!("{program}.exe")).is_file()
                    })
                })
            };
            let models = seq_providers::local::local_models("ollama");
            let os = Os::here();
            let found = Found {
                running: models.reason.is_none(),
                has_model: models.models.iter().any(|m| m.starts_with(MODEL)),
                has_binary: on_path("ollama"),
                os,
                has_installer: match os {
                    Os::Mac => on_path("brew"),
                    Os::Windows => on_path("winget"),
                    Os::Linux => false,
                },
            };
            let steps = plan(found);
            let describe = |s: &Step| match s {
                Step::Run { why, program, args } => format!("{why}: {program} {}", args.join(" ")),
                Step::Tell(t) => (*t).to_string(),
            };
            if as_json {
                let list: Vec<String> = steps.iter().map(describe).collect();
                print(
                    json!({ "ready": steps.is_empty(), "running": found.running, "has_model": found.has_model, "steps": list, "applied": yes }),
                );
            } else if steps.is_empty() {
                println!("Ready: {MODEL} answers on this computer. Search by meaning is on.");
            } else {
                for s in &steps {
                    println!("{}", describe(s));
                }
            }
            if yes {
                for s in &steps {
                    match s {
                        Step::Run { program, args, .. } => {
                            let mut c = std::process::Command::new(program);
                            sequence_core::process::hide_console(&mut c);
                            let ok = c.args(args).status().is_ok_and(|st| st.success());
                            if !ok {
                                refuse(
                                    "setup",
                                    &format!(
                                        "{program} {} did not finish; fix that and run setup again",
                                        args.join(" ")
                                    ),
                                );
                            }
                        }
                        // Something only the person can do: stop here, they run setup again after.
                        Step::Tell(_) => std::process::exit(2),
                    }
                }
            } else if !steps.is_empty() && !as_json {
                println!("Nothing was changed. Run again with --yes to do this.");
            }
        }
        Some("remove") => {
            let Some(name) = opt(args, "--name") else {
                refuse(
                    "usage",
                    &format!("seqd corpus remove needs --name\n{CORPUS_USAGE}"),
                );
            };
            let mut s = open();
            match s.remove_source(&name) {
                Ok(true) => println!("Removed {name}."),
                Ok(false) => refuse("not_found", &format!("no source called {name}")),
                Err(e) => refuse("store", &e.to_string()),
            }
        }
        _ => refuse(
            "usage",
            &format!("seqd corpus: what to do?\n{CORPUS_USAGE}"),
        ),
    }
}

const IMPORT_USAGE: &str ="seqd import setup --scan --from claude|codex --workspace ID   what the import would read, redacted (nothing is written)
seqd import setup --from claude|codex --workspace ID|NAME [--sections memory,instructions,skills,agents] [--dry-run]   carry them into the workspace (default: memory, instructions; skills and agents are copied into the first linked folder only when named)
seqd import setup --history   past imports, newest first
seqd import setup --undo ID   take back what that import added and nobody changed since
every command: [--home DIR] [--data DIR]   (--home stands for the person's home folder; Codex reads $CODEX_HOME unless --home is given)";

/// `seqd import setup` (ticket 143): bring a Claude Code or Codex setup into one workspace
/// (`sequence_core::setup_import`). Reads only the named files in the tool's folder; writes the store, the ledger in
/// `<data dir>/imports` and, for skills and agents, the linked folder's `.claude`; nothing at all with `--scan` or
/// `--dry-run`. There is no default workspace.
pub fn import(args: &[String]) {
    use sequence_core::setup_import::{self as si, apply};
    let flag = |f: &str| args.iter().any(|a| a == f);
    let (dry, scan, hist) = (flag("--dry-run"), flag("--scan"), flag("--history"));
    let args: Vec<String> = args
        .iter()
        .filter(|a| !matches!(a.as_str(), "--dry-run" | "--scan" | "--history" | "--json"))
        .cloned()
        .collect();
    let args = &args[..];
    if words(args).get(1).map(String::as_str) != Some("setup") {
        refuse(
            json!({ "code": "usage", "message": format!("seqd import: what to import?
{IMPORT_USAGE}") }),
        );
    }
    let data = data_dir(args);
    if hist {
        return print(apply::history(&data));
    }
    if let Some(id) = opt(args, "--undo") {
        let s = open_store(args);
        match apply::undo(&s, &data, &id) {
            Ok(u) => return print(u),
            Err(e) => refuse(json!({ "code": "undo", "message": e })),
        }
    }
    let home_given = opt(args, "--home").map(PathBuf::from);
    let home = home_given.clone().unwrap_or_else(user_home);
    let source = opt(args, "--from")
        .and_then(|f| apply::parse_source(&f))
        .unwrap_or_else(|| fail("--from is claude or codex"));
    let set = home_given
        .is_none()
        .then(|| std::env::var_os(apply::home_var(source)).map(PathBuf::from))
        .flatten();
    let root = apply::source_root(source, &home, set.as_deref());
    let name = opt(args, "--workspace").unwrap_or_else(|| fail("missing --workspace"));
    let store = open_store(args);
    let ws = apply::find_workspace(&store, &name)
        .unwrap_or_else(|e| refuse(json!({ "code": "workspace", "message": e })));
    if scan {
        match si::scan(&store, &root, source, &ws.id) {
            Ok(r) => return print(r),
            Err(e) => refuse(json!({ "code": "scan", "message": e })),
        }
    }
    let sections: Vec<String> = opt(args, "--sections")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    match apply::run(&store, &data, source, &root, &ws, &sections, dry) {
        Ok(o) => print(o),
        Err(e) => refuse(json!({ "code": "import", "message": e })),
    }
}

const FACTORY_USAGE: &str = "seqd factory use <path>       the factory's tickets live in this Sequence database (checked, not changed)
seqd factory use --clear      the default store is the factory again
seqd factory show             the setting
seqd factory profiles [--repo DIR]   the agent profiles in effect: the built-in nine and the repo's .claude/agents files (default repo: the current folder)
every command: [--json] [--data DIR]   (the setting is <data dir>/factory.json; seqd ticket without --data or $SEQUENCE_DB reads that store, or errors)";

/// `seqd factory <use <path> | use --clear | show>`: which database the app reads the software factory's tickets and moves
/// them in (docs/CORE-API.md "Factory store"). Without a setting the factory is the default store. `use` checks that the
/// path is a readable Sequence store (read-only, never migrated); the app migrates it when it opens it.
pub fn factory(args: &[String]) {
    use sequence_core::factorystore;
    let as_json = args.iter().any(|a| a == "--json");
    let clear = args.iter().any(|a| a == "--clear");
    // `--json` and `--clear` take no value; every other flag does, which is what `words` and `opt` expect.
    let args: Vec<String> = args
        .iter()
        .filter(|a| *a != "--json" && *a != "--clear")
        .cloned()
        .collect();
    let args = &args[..];
    let w = words(args);
    let setting = factorystore::setting_path(&data_dir(args));
    let refuse = |code: &str, message: &str| -> ! {
        if as_json {
            print(json!({ "error": { "code": code, "message": message } }));
        } else {
            eprintln!("error: {message}");
        }
        std::process::exit(1);
    };
    let usage = |msg: &str| -> ! { refuse("usage", &format!("{msg}\n{FACTORY_USAGE}")) };
    match (w.get(1).map(String::as_str), w.get(2)) {
        (Some("use"), None) if clear => match factorystore::clear(&setting) {
            Ok(was_set) if as_json => print(json!({ "configured": false, "cleared": was_set })),
            Ok(true) => println!("Factory store cleared; the default store is the factory."),
            Ok(false) => println!("No factory store was set; the default store is the factory."),
            Err(e) => refuse("store", &e),
        },
        (Some("use"), Some(_)) if clear => usage("--clear takes no path"),
        (Some("use"), Some(path)) => match factorystore::save(&setting, std::path::Path::new(path))
        {
            Ok(p) if as_json => print(json!({ "configured": true, "path": p })),
            Ok(p) => println!("Factory store set to {}.", p.display()),
            Err(e) => refuse("invalid_factory_store", &e),
        },
        (Some("use"), None) => usage("seqd factory use: which path?"),
        (Some("profiles"), None) => {
            let repo = opt(args, "--repo")
                .map(PathBuf::from)
                .or_else(|| std::env::current_dir().ok());
            profiles_list(&sequence_core::profiles::load(repo.as_deref()), as_json);
        }
        (Some("show"), None) => {
            let shown = match factorystore::load(&setting) {
                Ok(p) => p,
                Err(e) => refuse("invalid_factory_setting", &e),
            };
            // A path that stopped working is shown with why; the exit stays 0 because the setting itself was read.
            let problem = shown.as_ref().and_then(|p| factorystore::check(p).err());
            if as_json {
                print(json!({
                    "configured": shown.is_some(),
                    "path": shown,
                    "error": problem,
                }));
            } else {
                match (&shown, &problem) {
                    (None, _) => {
                        println!("No factory store is set; the default store is the factory.")
                    }
                    (Some(p), None) => println!("{}", p.display()),
                    (Some(p), Some(e)) => {
                        println!("{}", p.display());
                        eprintln!("warning: {e}");
                    }
                }
            }
        }
        _ => usage("seqd factory: what to do?"),
    }
}

/// `seqd factory profiles`: one row per profile, a profile file that cannot be used on stderr (exit stays 0: the others are fine).
fn profiles_list(p: &sequence_core::profiles::Profiles, as_json: bool) {
    if as_json {
        return print(p);
    }
    let budget = |x: &sequence_core::profiles::Profile| match (x.budget_min, x.budget_usd) {
        (Some(m), Some(u)) => format!("{m} min, ${u}"),
        (Some(m), None) => format!("{m} min"),
        (None, Some(u)) => format!("${u}"),
        (None, None) => "-".to_string(),
    };
    let width = p
        .profiles
        .iter()
        .map(|x| x.name.len())
        .max()
        .unwrap_or(4)
        .max(4);
    println!(
        "{:<width$}  {:<7}  {:<6}  {:<14}  source",
        "name", "model", "effort", "budget"
    );
    for x in &p.profiles {
        let source = match x.source {
            sequence_core::profiles::Source::BuiltIn => "built-in",
            sequence_core::profiles::Source::Repo => "repo",
        };
        println!(
            "{:<width$}  {:<7}  {:<6}  {:<14}  {source}",
            x.name,
            x.model,
            x.effort.as_deref().unwrap_or("-"),
            budget(x)
        );
    }
    for pr in &p.problems {
        eprintln!("warning: {}: {}", pr.file, pr.message);
    }
}

#[cfg(test)]
mod tests {
    /// The Usage page fills from the CLIs' own logs before any account is added (Usage must not show
    /// nothing while ~/.claude and ~/.codex hold sessions). A default home an account already covers is read once.
    #[test]
    fn usage_reads_the_default_cli_homes_unless_an_account_covers_them() {
        use std::path::Path;
        let defaults = || {
            vec![
                seq_usage::LogRoot::claude("default", Path::new("/h/.claude")),
                seq_usage::LogRoot::codex("default", Path::new("/h/.codex")),
            ]
        };
        let none = super::with_default_roots(vec![], defaults());
        assert_eq!(none.len(), 2, "no account: both default homes are read");
        let acct = vec![seq_usage::LogRoot::claude("a1", Path::new("/h/.claude"))];
        let got = super::with_default_roots(acct, defaults());
        let dirs: Vec<_> = got
            .iter()
            .map(|r| (r.account_id.as_str(), r.dir.clone()))
            .collect();
        assert_eq!(dirs.len(), 2, "{dirs:?}");
        assert!(
            dirs.contains(&("a1", Path::new("/h/.claude/projects").to_path_buf())),
            "the account keeps its own id"
        );
        assert!(dirs.contains(&("default", Path::new("/h/.codex/sessions").to_path_buf())));
    }

    use super::*;

    #[test]
    fn readings_of_an_account_id_that_is_gone_are_dropped_when_the_provider_has_accounts() {
        // QA on the owner's machine: Claude Pro showed Session and Weekly twice, once for the legacy id default-claude.
        let u = seq_usage::Usage::open(":memory:", jiff::tz::TimeZone::UTC).unwrap();
        let mut s = u.summary(7, 1_792_600_000_000, None).unwrap();
        let snap = |provider: &str, account: &str| -> seq_usage::LimitSnapshot {
            serde_json::from_value(json!({"provider": provider, "account_id": account, "window": "five_hour", "used_pct": 0.0, "resets_at": null, "source": "server", "observed_at": 1, "freshness": "live"})).unwrap()
        };
        s.limits = vec![
            snap("claude", "acc_claude_default"),
            snap("claude", "default-claude"),
            snap("codex", "acc_codex"),
        ];
        drop_stale_accounts(&mut s, &[("acc_claude_default".into(), "claude".into())]);
        let left: Vec<&str> = s.limits.iter().map(|l| l.account_id.as_str()).collect();
        assert_eq!(
            left,
            ["acc_claude_default", "acc_codex"],
            "codex has no registered account, so its reading stays"
        );
        // Negative control: with no accounts at all nothing is dropped.
        s.limits.push(snap("claude", "default-claude"));
        drop_stale_accounts(&mut s, &[]);
        assert_eq!(s.limits.len(), 3);
    }
}

#[cfg(test)]
mod key_959_tests {
    use super::*;
    const FAKE: &str = "sk-test-FAKE-959\"q\\b";

    #[test]
    fn the_curl_config_carries_the_key_escaped_and_never_prints_it() {
        let config = curl_config("http://127.0.0.1:8317/v1/models", Some(FAKE));
        assert_eq!(
            config.expose(),
            "url = \"http://127.0.0.1:8317/v1/models\"\nheader = \"Authorization: Bearer sk-test-FAKE-959\\\"q\\\\b\"\n\
             header = \"x-api-key: sk-test-FAKE-959\\\"q\\\\b\"\n"
        );
        assert_eq!(format!("{config:?}"), "<redacted>");
        // The buffer's worst case, every character escaped: `curl_config`'s debug assertion fails if it grew.
        let worst = "\"\\".repeat(200);
        assert_eq!(
            curl_config(&worst, Some(&worst)).expose().len(),
            66 + 6 * worst.len()
        );
        assert_eq!(
            curl_config("http://h", None).expose(),
            "url = \"http://h\"\n"
        );
    }

    #[test]
    fn curl_starts_with_q_and_allows_only_http_and_https_without_globbing() {
        assert_eq!(
            CURL_ARGS[0], "-q",
            "curl reads -q only as its first argument"
        );
        assert!(CURL_ARGS
            .windows(2)
            .any(|w| w == ["--proto", "=http,https"]));
        assert!(CURL_ARGS.contains(&"--globoff"));
        // No redirect is followed, so no --proto-redir is needed; the config still arrives on stdin.
        assert!(!CURL_ARGS.iter().any(|a| matches!(*a, "-L" | "--location")));
        assert_eq!(CURL_ARGS[11..], ["-K", "-"]);
    }

    #[test]
    fn a_key_on_stdin_is_trimmed_and_never_prints() {
        let key = read_key(&b"  sk-test-FAKE-959\n"[..]).unwrap().unwrap();
        assert_eq!(key.expose(), "sk-test-FAKE-959");
        assert_eq!(format!("{key:?}"), "<redacted>");
        assert!(read_key(&b" \n"[..]).unwrap().is_none());
        // One line end is not part of the key, written either way.
        for line in ["sk-test-FAKE-959\n", "sk-test-FAKE-959\r\n"] {
            let key = read_key(line.as_bytes()).unwrap().unwrap();
            assert_eq!(key.expose(), "sk-test-FAKE-959", "{line:?}");
        }
    }

    #[test]
    fn a_key_on_stdin_that_overfills_the_buffer_or_holds_a_line_break_is_refused() {
        // The cap is on what stdin carries: `KEY_ROOM` bytes are taken whole, one more is refused.
        let whole = "k".repeat(KEY_ROOM);
        assert_eq!(read_key(whole.as_bytes()).unwrap().unwrap().expose(), whole);
        // The last: a cut at the cap would split the two-byte letter, which once added the endpoint with no key.
        for long in [
            format!("{whole}k"),
            format!("{whole}\n"),
            "k".repeat(KEY_ROOM + 50),
            format!("{}\u{e9}", "k".repeat(KEY_ROOM - 1)),
        ] {
            let why = read_key(long.as_bytes()).unwrap_err();
            assert_eq!(
                why,
                "the key on stdin is longer than 4096 bytes",
                "{} bytes",
                long.len()
            );
        }
        for odd in [
            "sk-test-FAKE-959\noutput = \"FAKE-OUT\"\n",
            "sk-test\rFAKE",
            "sk-test\0FAKE",
            "sk-test\tFAKE",
        ] {
            let why = read_key(odd.as_bytes()).unwrap_err();
            assert!(why.contains("control character"), "{odd:?}: {why}");
            assert!(
                !why.contains("FAKE") && !why.contains("sk-test"),
                "the refusal holds no part of the key: {why}"
            );
        }
        assert_eq!(
            read_key(&b"sk-test-\xff\xfe"[..]).unwrap_err(),
            "the key on stdin is not UTF-8 text"
        );
    }

    type Ran = std::cell::RefCell<Vec<String>>;
    /// A stand-in for the curl run: it notes each config it was started with and answers 200 with one model.
    fn curl(
        ran: &Ran,
    ) -> impl FnOnce(&seq_accounts::Key) -> std::io::Result<std::process::Output> + '_ {
        move |config: &seq_accounts::Key| {
            ran.borrow_mut().push(config.expose().to_string());
            Ok(std::process::Output {
                status: Default::default(),
                stdout: b"{\"data\":[{\"id\":\"m\"}]}\n200".to_vec(),
                stderr: vec![],
            })
        }
    }

    #[test]
    fn a_control_character_in_the_address_or_the_key_is_refused_before_curl_starts() {
        const BASE: &str = "http://user:FAKEPASS@127.0.0.1:8317/?token=FAKEQUERY";
        let cases = [
            (BASE, "sk-test-FAKE-959\noutput = \"FAKE-OUT\"", "key"),
            (
                BASE,
                "sk-test-FAKE-959\r\nproxy = \"http://FAKE-PROXY\"",
                "key",
            ),
            (BASE, "sk-test\0FAKE", "key"),
            (BASE, "sk-test\tFAKE", "key"),
            (BASE, "sk-test\u{7f}FAKE", "key"),
            (BASE, "sk-test\u{85}FAKE", "key"),
            (
                "http://user:FAKEPASS@127.0.0.1:8317\nurl = \"http://FAKE-OTHER\"",
                FAKE,
                "address",
            ),
            ("http://user:FAKEPASS@127.0.0.1:8317\rFAKE", FAKE, "address"),
            ("http://user:FAKEPASS@127.0.0.1:8317\0FAKE", FAKE, "address"),
            ("http://user:FAKEPASS@127.0.0.1:8317\n", FAKE, "address"),
        ];
        for (base, key, field) in cases {
            let ran = Ran::default();
            let t = test_endpoint_with(base, Some(key), curl(&ran));
            assert!(
                ran.borrow().is_empty(),
                "curl was started for {base:?} {key:?}"
            );
            assert_eq!(
                (&t["ok"], &t["url"], &t["status"]),
                (&json!(false), &Value::Null, &Value::Null),
                "{t}"
            );
            let said = t.to_string();
            assert!(
                t["detail"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("The {field} holds")),
                "{said}"
            );
            for part in [
                "FAKE", "sk-test", "user", "8317", "token", "output", "proxy",
            ] {
                assert!(!said.contains(part), "the refusal holds {part:?}: {said}");
            }
        }
    }

    #[test]
    fn a_plain_address_and_a_key_with_a_quote_and_a_backslash_reach_curl_as_before() {
        let ran = Ran::default();
        let t = test_endpoint_with("http://127.0.0.1:8317/v1/", Some(FAKE), curl(&ran));
        assert_eq!(
            *ran.borrow(),
            ["url = \"http://127.0.0.1:8317/v1/models\"\nheader = \"Authorization: Bearer sk-test-FAKE-959\\\"q\\\\b\"\n\
              header = \"x-api-key: sk-test-FAKE-959\\\"q\\\\b\"\n"]
        );
        assert_eq!(
            (&t["ok"], &t["detail"]),
            (&json!(true), &json!("200: 1 models")),
            "{t}"
        );
        assert!(!t.to_string().contains("sk-test"), "{t}");
        // No key: the address alone, and a space inside a key is no control character.
        let t = test_endpoint_with("http://127.0.0.1:8317", None, curl(&ran));
        assert_eq!(
            ran.borrow()[1],
            "url = \"http://127.0.0.1:8317/v1/models\"\n",
            "{t}"
        );
        let _ = test_endpoint_with("http://127.0.0.1:8317", Some("sk test"), curl(&ran));
        assert_eq!(ran.borrow().len(), 3);
    }
}

/// The run's own steps show in the thread its tools act in (`ENV_STEPS_HERE`), so they write no activity row there.
fn steps_here() -> bool {
    std::env::var(sequence_core::threadtools::ENV_STEPS_HERE).is_ok_and(|v| v == "1")
}
