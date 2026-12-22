//! Settings > Providers' sign-in half: Connect <provider> runs the CLI's own login, headless, on a new account
//! (`claude auth login`, `codex login --device-auth`, `grok login --device-auth`), drawn as one line of progress;
//! `Api::local_models` is Settings > Developer's list. The CLI keeps its own sign-in: nothing here reads, copies or
//! forwards a token (AGENTS.md "Vendor terms").
use crate::live::Guard;
use crate::{e, Api, R};
use sequence_core::sync::Mutex;
use serde::Serialize;
use std::path::PathBuf;

// ---- Connect <provider>: the CLI's own login, headless, one plain line of progress (Hermes' device-code way) ----

/// The CLI's own login with no terminal, from its `providers.json` row: Claude Code opens the
/// browser itself and prints the link for when it cannot; Codex and Grok print a link and a
/// one-time code (`--device-auth`). `None`: the row has no headless login (a key or the CLI's own
/// sign-in window instead).
pub fn login_args(provider: &str) -> Option<&'static [String]> {
    sequence_core::providers::registry()
        .provider(provider)
        .and_then(|p| p.login_args())
}

/// One line the login printed, with the link and the one-time code found in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoginLine {
    pub text: String,
    pub url: Option<String>,
    pub code: Option<String>,
}

/// A line without its terminal colours, with the first `https://` link and a one-time code (`ABCD-12345`) in it.
pub fn parse_login_line(raw: &str) -> LoginLine {
    let mut text = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if !c.is_control() || c == '\t' {
            text.push(c);
        }
    }
    let text = text.trim().to_string();
    let url = text
        .split_whitespace()
        .find(|w| w.starts_with("https://"))
        .map(|w| w.trim_end_matches(['.', ',', ')', '"', '\'']).to_string());
    let is_code = |w: &str| {
        let Some((a, b)) = w.split_once('-') else {
            return false;
        };
        let part = |s: &str, n: std::ops::RangeInclusive<usize>| {
            n.contains(&s.len())
                && s.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        };
        part(a, 4..=4) && part(b, 4..=5)
    };
    let code = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-'))
        .find(|w| is_code(w))
        .map(str::to_string);
    LoginLine { text, url, code }
}

/// Opens a browser only where there is a graphical one: never over SSH, and on Linux only with a display (Hermes).
pub fn has_browser() -> bool {
    browser_from(|k| std::env::var_os(k).filter(|v| !v.is_empty()).is_some())
}

fn browser_from(set: impl Fn(&str) -> bool) -> bool {
    if set("SSH_CONNECTION") || set("SSH_TTY") || set("SSH_CLIENT") {
        return false;
    }
    if cfg!(any(windows, target_os = "macos")) {
        return true;
    }
    set("DISPLAY") || set("WAYLAND_DISPLAY")
}

/// The longest a login may wait for the person (a device code expires after 15 minutes).
pub(crate) const LOGIN_CAP: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Runs the CLI's login headless (no console window, nothing on stdin) and hands every printed line to `on`. Ok when it
/// exits 0; else the reason: the last line it printed on stderr, or on stdout when stderr said nothing. Both streams
/// are read to their end first, each keeping its own last line, so the order the two readers ran in never decides it.
/// How long a sign-in may run before it shows a link or a code. A CLI that has shown neither by then is waiting on a
/// terminal it does not have: it is stopped, so the row never stays on "Starting the sign-in".
pub const LINK_WAIT: std::time::Duration = std::time::Duration::from_secs(45);

pub async fn login_run(
    program: PathBuf,
    args: Vec<String>,
    env: seq_providers::EnvVars,
    link_wait: std::time::Duration,
    on: impl Fn(LoginLine) + Send + Sync + 'static,
) -> Result<(), String> {
    let linked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let said = std::sync::Arc::new(Mutex::new(String::new()));
    let (l2, s2) = (linked.clone(), said.clone());
    let on = move |line: LoginLine| {
        if line.url.is_some() || line.code.is_some() {
            l2.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        *s2.lock().unwrap() = line.text.clone();
        on(line)
    };
    use tokio::io::AsyncBufReadExt;
    let mut c = tokio::process::Command::new(&program);
    c.args(&args);
    for v in seq_providers::HOME_VARS {
        c.env_remove(v);
    }
    c.envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    sequence_core::process::hide_console_tokio(&mut c);
    let mut child = c.spawn().map_err(|x| format!("could not start: {x}"))?;
    let on = std::sync::Arc::new(on);
    let read = |r: Option<Box<dyn tokio::io::AsyncRead + Send + Unpin>>| {
        let on = on.clone();
        tokio::spawn(async move {
            let mut last = String::new();
            let Some(r) = r else { return last };
            let mut lines = tokio::io::BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let line = parse_login_line(&l);
                if line.text.is_empty() {
                    continue;
                }
                last = line.text.clone();
                on(line);
            }
            last
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as _));
    let err = read(child.stderr.take().map(|s| Box::new(s) as _));
    let status = tokio::select! {
        s = tokio::time::timeout(LOGIN_CAP, child.wait()) => match s {
            Ok(s) => s.map_err(e)?,
            Err(_) => return Err("the code expired before the sign-in finished".into()),
        },
        _ = async {
            tokio::time::sleep(link_wait).await;
            if linked.load(std::sync::atomic::Ordering::Relaxed) {
                std::future::pending::<()>().await;
            }
        } => {
            let _ = child.kill().await;
            let last = said.lock().unwrap().clone();
            return Err(if last.is_empty() {
                "it showed no sign-in link (it printed nothing); sign in from Terminal instead".into()
            } else {
                format!("it showed no sign-in link; it said: {last}")
            });
        }
    };
    let out = out.await.unwrap_or_default();
    let err = err.await.unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    let said = if err.is_empty() { out } else { err };
    Err(if said.is_empty() {
        format!("the sign-in ended ({status})")
    } else {
        said
    })
}

/// Where a Connect stands, as the one line under the provider's row says it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Connect {
    Starting,
    /// The CLI opens the browser; the link is there for when it cannot. `host`: the sign-in page's host, named when it
    /// is not the connector's own (#720).
    Browser {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
    },
    /// A device code: open the link and enter the code.
    Code {
        url: String,
        code: String,
    },
    /// The CLI shows a code in the browser and asks for it pasted back: the row shows a field and Submit
    /// (`Api::accounts_submit_code`). `url` is the sign-in link it printed, empty when it printed none.
    AwaitingCode {
        url: String,
    },
    /// The pasted code is with the CLI, which is checking it.
    CodeSent,
    Connected {
        account_id: String,
        plan: Option<String>,
    },
    /// The CLI already holds a login as `name` on this computer. Nothing is added: "Add this account?" (Yes adds it,
    /// or sign in as someone else).
    Already {
        name: String,
    },
    Failed {
        reason: String,
    },
}

impl Connect {
    pub fn words(&self) -> String {
        match self {
            Connect::Starting => "Starting the sign-in".into(),
            Connect::Browser { host: Some(h), .. } => format!("Opening your browser at {h}"),
            Connect::Browser { .. } => "Opening your browser".into(),
            Connect::Code { .. } => "Enter this code".into(),
            Connect::AwaitingCode { .. } => "Needs your code".into(),
            Connect::CodeSent => "Checking the code".into(),
            Connect::Connected { plan: Some(p), .. } => format!("Connected: {p}"),
            Connect::Connected { .. } => "Connected".into(),
            Connect::Already { name } => {
                format!("Signed in on this computer as {name}. Add this account?")
            }
            Connect::Failed { reason } => format!("Did not finish: {reason}"),
        }
    }

    pub fn done(&self) -> bool {
        matches!(
            self,
            Connect::Connected { .. } | Connect::Already { .. } | Connect::Failed { .. }
        )
    }
}

/// A login the CLI already holds on this computer, found without adding anything the person did not add: the CLI's own
/// default home (when no account uses it yet), then a fresh home of its own (a login kept outside the home). Looking
/// checks each home without storing an account (`Accounts::probe`), so a reader lists nothing meanwhile; `keep` adds
/// each as an account and keeps the one that is signed in, which is the person's "add it" (`adopt_login`), taking the
/// others away again (an adopted home is never deleted). Claude Code keeps its default login in the OS keychain, so
/// the status command decides, not a file. Returns the account and the name the CLI reports.
fn find_login(
    db: &seq_accounts::Accounts,
    provider: &str,
    program: &std::path::Path,
    keep: bool,
) -> R<Option<(seq_accounts::Account, String)>> {
    let list = db.list().map_err(e)?;
    let adopted = list.iter().any(|a| a.provider == provider && a.imported);
    let has_home = db.detect().found.iter().any(|f| f.provider == provider);
    let n = list.iter().filter(|a| a.provider == provider).count() + 1;
    let mut tries = vec![];
    if !adopted && has_home {
        tries.push(true);
    }
    tries.push(false);
    for imported in tries {
        let label = if imported {
            "Default".to_string()
        } else {
            format!("Account {n}")
        };
        if !keep {
            match db.probe(provider, &label, imported, Some(program)) {
                Ok((a, st)) if st.state == seq_accounts::SignInState::SignedIn => {
                    let name = st
                        .identity
                        .or(st.plan.map(|p| p.name))
                        .unwrap_or_else(|| a.label.clone());
                    return Ok(Some((a, name)));
                }
                _ => continue,
            }
        }
        let a = if imported {
            db.add(provider, &label, None, true).map_err(e)?
        } else {
            crate::accounts::add(db, provider, &label, crate::accounts::NewAccount::CliSignIn)?
        };
        match db.status(&a.id, Some(program)) {
            Ok(st) if st.state == seq_accounts::SignInState::SignedIn => {
                if let Some(who) = st.identity.as_deref() {
                    let _ = db.rename(&a.id, who);
                }
                let name = st
                    .identity
                    .or(st.plan.map(|p| p.name))
                    .unwrap_or_else(|| a.label.clone());
                return Ok(Some((db.get(&a.id).map_err(e)?, name)));
            }
            _ => {
                let _ = db.remove_with_pins(&a.id);
            }
        }
    }
    Ok(None)
}

/// "Add it": the person's yes to a login the CLI already holds (`Connect::Already`). Only now does the account exist.
pub fn adopt_login(
    db: &seq_accounts::Accounts,
    provider: &str,
    program: &std::path::Path,
) -> R<seq_accounts::Account> {
    find_login(db, provider, program, true)?
        .map(|(a, _)| a)
        .ok_or_else(|| "It is no longer signed in on this computer.".to_string())
}

/// Connect `provider`: a new account with a home of its own, the CLI's login in it (every step to `on`), then the
/// account's sign-in status (its plan, and its email as the account's name). A login that does not finish takes its
/// new account away again. A login the CLI already holds on this computer is asked about (`Already`) and nothing is
/// added: it is the person's yes (`adopt_login`) that adds it, as T3 Code makes the person set an instance up.
/// `extra_env` goes to the CLI with the account's own (tests: the fake CLIs' switches).
/// `Ok(None)`: it asked, and nothing was added.
pub async fn connect(
    db: impl Fn() -> R<seq_accounts::Accounts>,
    provider: &str,
    program: PathBuf,
    extra_env: Vec<(String, String)>,
    on: impl Fn(Connect) + Send + Sync + 'static,
) -> R<Option<seq_accounts::Account>> {
    connect_with(db, provider, program, extra_env, true, on).await
}

/// [`connect`] that never offers a login the CLI already holds: "Sign in as someone else".
pub async fn connect_with(
    db: impl Fn() -> R<seq_accounts::Accounts>,
    provider: &str,
    program: PathBuf,
    extra_env: Vec<(String, String)>,
    offer_existing: bool,
    on: impl Fn(Connect) + Send + Sync + 'static,
) -> R<Option<seq_accounts::Account>> {
    let stop = Stop::default();
    connect_request(
        db,
        provider,
        program,
        extra_env,
        offer_existing,
        None,
        stop,
        on,
    )
    .await
}

/// The person's Cancel, heard whenever it comes: before the CLI starts, or while it waits.
type Stop = std::sync::Arc<tokio::sync::Notify>;

/// The newest sign-in of each provider that runs now.
static CONNECTS: Mutex<std::collections::BTreeMap<String, Stop>> =
    Mutex::new(std::collections::BTreeMap::new());

/// Ends `provider`'s sign-in: its CLI is stopped, the account made for it goes and it ends as `Connect::Failed`. Nothing
/// happens when none runs.
pub fn cancel_connect(provider: &str) {
    if let Some(stop) = CONNECTS.guard().get(provider) {
        stop.notify_one();
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_request(
    db: impl Fn() -> R<seq_accounts::Accounts>,
    provider: &str,
    program: PathBuf,
    extra_env: Vec<(String, String)>,
    offer_existing: bool,
    request: Option<&str>,
    stop: Stop,
    on: impl Fn(Connect) + Send + Sync + 'static,
) -> R<Option<seq_accounts::Account>> {
    login_args(provider).ok_or_else(|| format!("{provider} has no one-click sign-in"))?;
    let on = std::sync::Arc::new(on);
    on(Connect::Starting);
    if offer_existing {
        if let Some((_, name)) = find_login(&db()?, provider, &program, false)? {
            on(Connect::Already { name });
            return Ok(None);
        }
    }
    // Keep a new reservation out of recovery for the entire lifetime of its CLI.
    let _lease = crate::provider_install::sign_in_lease(provider);
    let account = {
        let db = db()?;
        let n = db
            .list()
            .map_err(e)?
            .iter()
            .filter(|a| a.provider == provider)
            .count()
            + 1;
        db.begin_login(provider, &format!("Account {n}"))
            .map_err(e)?
    };
    let reserved = account.clone();
    let login_db = move || db().map(|db| db.for_login(&reserved));
    login_account(
        login_db, account, true, request, program, extra_env, stop, on,
    )
    .await
    .map(Some)
}

/// One real provider run for Add provider's setup: a one-word prompt in a throwaway folder, with every tool off.
/// It proves the sign-in, the program and the model together before the account is saved as ready; it spends the one
/// small turn the person asked for and nothing else.
pub async fn test_run(
    program: PathBuf,
    account: seq_providers::AccountEnv,
    model: Option<&str>,
    cwd: PathBuf,
) -> R<()> {
    if !seq_providers::chat_runnable(&account.provider) {
        return Err(format!("{} cannot run a chat here", account.provider));
    }
    std::fs::create_dir_all(&cwd).map_err(e)?;
    let mut spec = seq_providers::SessionSpec::new(program, account);
    spec.cwd = cwd;
    spec.setup_tools = Some(vec![]);
    let extra = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .and_then(|m| {
            sequence_core::providers::registry()
                .provider(&spec.account.provider)
                .map(|p| p.args(m, None))
        })
        .unwrap_or_default();
    spec.args = seq_providers::start_args(&spec.account.provider, extra);
    let mut session = seq_providers::open(spec).await.map_err(|x| x.to_string())?;
    let result = async {
        session
            .prompt("Reply with exactly: ok")
            .await
            .map_err(|x| x.to_string())?;
        let wait = std::time::Duration::from_secs(45);
        loop {
            let ev = tokio::time::timeout(wait, session.events().recv())
                .await
                .map_err(|_| "the test run did not finish in 45 seconds".to_string())?
                .ok_or_else(|| "the test run ended before it answered".to_string())?;
            match ev {
                sequence_core::event::AgentEvent::Done { .. } => return Ok(()),
                sequence_core::event::AgentEvent::Error { message } => return Err(message),
                sequence_core::event::AgentEvent::Exit {
                    code, stderr_tail, ..
                } => {
                    return Err(format!(
                        "the test run exited{:?}{}",
                        code,
                        if stderr_tail.is_empty() {
                            String::new()
                        } else {
                            format!(": {stderr_tail}")
                        }
                    ))
                }
                _ => {}
            }
        }
    }
    .await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), session.close()).await;
    result
}

/// "Sign in as someone else": the CLI's own sign-out in the account's home, then its login again.
pub async fn sign_in_again(
    db: impl Fn() -> R<seq_accounts::Accounts>,
    account_id: &str,
    program: PathBuf,
    extra_env: Vec<(String, String)>,
    on: impl Fn(Connect) + Send + Sync + 'static,
) -> R<seq_accounts::Account> {
    let account = db()?.get(account_id).map_err(e)?;
    login_args(&account.provider)
        .ok_or_else(|| format!("{} has no one-click sign-in", account.provider))?;
    on(Connect::Starting);
    let _ = db()?.sign_out(account_id, &program);
    login_account(
        db,
        account,
        false,
        None,
        program,
        extra_env,
        Stop::default(),
        std::sync::Arc::new(on),
    )
    .await
}

/// The CLI's login on `account`. A login that does not finish takes the account away only when it was `new` (made for
/// this Connect): an account signed in again keeps its id, default and pinned chats, signed out until a login finishes.
#[allow(clippy::too_many_arguments)]
async fn login_account(
    db: impl Fn() -> R<seq_accounts::Accounts>,
    account: seq_accounts::Account,
    new: bool,
    request: Option<&str>,
    program: PathBuf,
    extra_env: Vec<(String, String)>,
    stop: Stop,
    on: std::sync::Arc<impl Fn(Connect) + Send + Sync + 'static>,
) -> R<seq_accounts::Account> {
    let _sign_in_lease = (!new).then(|| crate::provider_install::sign_in_lease(&account.provider));
    let args = login_args(&account.provider).ok_or("no one-click sign-in")?;
    let mut env = {
        let seq_providers::LoginFlow::Pty { env, .. } = db()?
            .login(&account.id, &program.to_string_lossy())
            .map_err(e)?;
        env
    };
    env.extend(extra_env);
    // A device-code login waits for its code before it says anything; Claude Code opens the browser itself.
    let device = args.iter().any(|a| a == "--device-auth");
    let seen = Mutex::new((None::<String>, None::<String>));
    let o2 = on.clone();
    let step = move |l: LoginLine| {
        let mut s = seen.lock().unwrap();
        let before = s.clone();
        if s.0.is_none() {
            s.0 = l.url;
        }
        if s.1.is_none() {
            s.1 = l.code;
        }
        if *s == before {
            return;
        }
        match s.clone() {
            (Some(url), Some(code)) => o2(Connect::Code { url, code }),
            (Some(url), None) if !device => o2(Connect::Browser { url, host: None }),
            _ => {}
        }
    };
    let args = args.iter().map(|s| s.to_string()).collect();
    let ran = if pasted_code_login(&account.provider) {
        let o3 = on.clone();
        let provider = account.provider.clone();
        let on = move |c| o3(c);
        crate::rt::spawn(pty_login(provider, program.clone(), args, env, stop, on))
            .await
            .map_err(e)?
    } else {
        let login = login_run(program.clone(), args, env, LINK_WAIT, step);
        crate::rt::spawn(async move {
            // Letting go of the login stops its CLI.
            tokio::select! {
                ran = login => ran,
                _ = stop.notified() => Err(crate::login_pty::CANCELLED.into()),
            }
        })
        .await
        .map_err(e)?
    };
    let db = db()?;
    match ran {
        Ok(()) => {
            let st = db.status(&account.id, Some(&program)).map_err(e)?;
            if let Some(who) = st.identity.as_deref() {
                let _ = db.rename(&account.id, who);
            }
            let account = db.get(&account.id).map_err(e)?;
            if new {
                db.finish_login(&account.id, request).map_err(e)?;
            }
            on(Connect::Connected {
                account_id: account.id.clone(),
                plan: st.plan.map(|p| p.name).or_else(|| account.plan.clone()),
            });
            Ok(account)
        }
        Err(reason) => {
            if new {
                let _ = db.remove_with_pins(&account.id);
            } else {
                let _ = db.status(&account.id, Some(&program));
            }
            on(Connect::Failed {
                reason: reason.clone(),
            });
            Err(reason)
        }
    }
}

/// A login that ends on a code pasted back from the browser (Claude Code), so it runs on a terminal: the link, then
/// `Connect::AwaitingCode`, then the code through `submit_sign_in_code`. Elsewhere than unix or Windows it stays headless.
pub fn pasted_code_login(provider: &str) -> bool {
    cfg!(any(unix, windows)) && provider == "claude"
}

pub use crate::login_pty::submit_sign_in_code;
pub use seq_providers::chat_runnable;

#[cfg(any(unix, windows))]
async fn pty_login(
    provider: String,
    program: PathBuf,
    args: Vec<String>,
    env: seq_providers::EnvVars,
    stop: Stop,
    on: impl Fn(Connect) + Send + Sync + 'static,
) -> Result<(), String> {
    use crate::login_pty::PtyStep;
    let step = move |step| {
        on(match step {
            PtyStep::Link(url) => Connect::Browser { url, host: None },
            PtyStep::WantsCode(url) => Connect::AwaitingCode { url },
            PtyStep::CodeSent => Connect::CodeSent,
        })
    };
    crate::login_pty::run(&provider, program, args, env, LINK_WAIT, &stop, step).await
}

#[cfg(not(any(unix, windows)))]
async fn pty_login(
    _provider: String,
    _program: PathBuf,
    _args: Vec<String>,
    _env: seq_providers::EnvVars,
    _stop: Stop,
    _on: impl Fn(Connect) + Send + Sync + 'static,
) -> Result<(), String> {
    Err("this sign-in needs a terminal".into())
}

/// Interactive code-paste login arguments for CLIs like Antigravity (`agy acp --login`), which print an OAuth URL and
/// wait for the pasted authorization code (or redirect URL) on stdin (T3 Code's `AntigravityDriver.ts:codeLogin`).
pub fn code_login_args(provider: &str) -> Option<&'static [&'static str]> {
    match provider {
        "antigravity" => Some(&["acp", "--login"]),
        _ => None,
    }
}

/// Progress of an interactive code-paste sign-in (`agy acp --login`).
#[derive(Debug, Clone, PartialEq)]
pub enum CodeLoginEvent {
    Starting,
    Url(String),
    Done,
    Failed(String),
}

/// Handle to a running code-paste login: send the pasted authorization code (or callback URL), or drop/cancel it.
#[derive(Clone)]
pub struct CodeLoginHandle {
    tx: async_channel::Sender<Option<String>>,
}

impl CodeLoginHandle {
    pub fn submit(&self, response: &str) -> R<()> {
        let trimmed = response.trim();
        if trimmed.is_empty() {
            return Err("paste the authorization code or callback URL first".into());
        }
        self.tx
            .try_send(Some(trimmed.to_string()))
            .map_err(|_| "the sign-in is no longer waiting for a code".to_string())
    }

    pub fn cancel(&self) {
        let _ = self.tx.try_send(None);
    }
}

/// Starts an interactive code-paste login process (`agy acp --login`), emitting its sign-in URL and waiting for
/// `handle.submit(code)` before finishing.
pub fn start_code_login(
    provider: &str,
    program: PathBuf,
    args: Vec<String>,
    env: seq_providers::EnvVars,
) -> (CodeLoginHandle, async_channel::Receiver<CodeLoginEvent>) {
    let (ev_tx, ev_rx) = async_channel::unbounded();
    let (in_tx, in_rx) = async_channel::bounded::<Option<String>>(1);
    let sign_in_lease = crate::provider_install::sign_in_lease(provider);
    crate::rt::spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let _sign_in_lease = sign_in_lease;
        let _ = ev_tx.try_send(CodeLoginEvent::Starting);
        let mut c = tokio::process::Command::new(&program);
        c.args(&args);
        for v in seq_providers::HOME_VARS {
            c.env_remove(v);
        }
        c.envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        sequence_core::process::hide_console_tokio(&mut c);
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(err) => {
                let _ = ev_tx.try_send(CodeLoginEvent::Failed(format!("could not start: {err}")));
                return;
            }
        };
        let mut stdin = child.stdin.take();
        let url_sent = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let said = std::sync::Arc::new(Mutex::new(String::new()));
        let read = |r: Option<Box<dyn tokio::io::AsyncRead + Send + Unpin>>,
                    tx: async_channel::Sender<CodeLoginEvent>,
                    sent: std::sync::Arc<std::sync::atomic::AtomicBool>,
                    said: std::sync::Arc<Mutex<String>>| {
            tokio::spawn(async move {
                let mut last = String::new();
                let Some(r) = r else { return last };
                let mut lines = tokio::io::BufReader::new(r).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let line = parse_login_line(&l);
                    if line.text.is_empty() {
                        continue;
                    }
                    last = line.text.clone();
                    *said.lock().unwrap() = line.text;
                    if let Some(url) = line.url {
                        if !sent.swap(true, std::sync::atomic::Ordering::SeqCst) {
                            let _ = tx.try_send(CodeLoginEvent::Url(url));
                        }
                    }
                }
                last
            })
        };
        let out = read(
            child.stdout.take().map(|s| Box::new(s) as _),
            ev_tx.clone(),
            url_sent.clone(),
            said.clone(),
        );
        let err = read(
            child.stderr.take().map(|s| Box::new(s) as _),
            ev_tx.clone(),
            url_sent.clone(),
            said.clone(),
        );
        let stdin_task = tokio::spawn(async move {
            match in_rx.recv().await {
                Ok(Some(code)) => {
                    if let Some(mut s) = stdin.take() {
                        let _ = s.write_all(format!("{code}\n").as_bytes()).await;
                        let _ = s.flush().await;
                        drop(s);
                    }
                    false
                }
                _ => {
                    drop(stdin);
                    true
                }
            }
        });
        let status = tokio::select! {
            s = tokio::time::timeout(LOGIN_CAP, child.wait()) => match s {
                Ok(Ok(st)) => Ok(st),
                Ok(Err(err)) => Err(err.to_string()),
                Err(_) => {
                    let _ = child.kill().await;
                    Err("sign-in timed out".into())
                }
            },
            _ = async {
                let c = stdin_task.await.unwrap_or(true);
                if !c {
                    std::future::pending::<()>().await;
                }
            } => {
                let _ = child.kill().await;
                Err("sign-in cancelled".into())
            }
        };
        let out = out.await.unwrap_or_default();
        let err = err.await.unwrap_or_default();
        match status {
            Ok(st) if st.success() => {
                let _ = ev_tx.try_send(CodeLoginEvent::Done);
            }
            Ok(st) => {
                let msg = if !err.is_empty() {
                    err
                } else if !out.is_empty() {
                    out
                } else {
                    format!("sign-in ended ({st})")
                };
                let _ = ev_tx.try_send(CodeLoginEvent::Failed(msg));
            }
            Err(reason) => {
                let _ = ev_tx.try_send(CodeLoginEvent::Failed(reason));
            }
        }
    });
    (CodeLoginHandle { tx: in_tx }, ev_rx)
}

/// What a provider command needs from the computer: the data folder (accounts), the person's home and the installed
/// CLI per provider.
pub struct Here<'a> {
    pub data: PathBuf,
    pub home: PathBuf,
    pub program: &'a (dyn Fn(&str) -> Option<PathBuf> + Sync),
}

pub use seq_providers::LocalModels;

impl Api {
    /// The models installed for a local provider (`ollama`, `lmstudio`): its port is asked with a 2 s timeout, and a
    /// closed port is an empty list with the reason `not running`.
    pub fn local_models(provider: &str) -> LocalModels {
        seq_providers::local_models(provider)
    }

    pub(crate) fn here(&self) -> Here<'static> {
        let (data, home) = match self.live.get() {
            Some(l) => (l.data.clone(), l.home.clone()),
            None => (crate::live::data_dir(), crate::live::user_home()),
        };
        Here {
            data,
            home,
            program: &crate::live::program_for,
        }
    }

    /// Interactive code-paste sign-in for a CLI that prints a Google/OAuth URL and reads the authorization code from
    /// stdin (Antigravity's `agy acp --login`). Runs in the provider's default-home environment.
    pub fn provider_code_login(
        &self,
        provider: &str,
    ) -> R<(CodeLoginHandle, async_channel::Receiver<CodeLoginEvent>)> {
        let args = code_login_args(provider)
            .ok_or_else(|| format!("{provider} does not use code sign-in"))?;
        let program = self
            .login_program(provider)
            .ok_or_else(|| format!("{provider} is not installed"))?;
        let env = match self.live.get() {
            Some(live) => live.account_for(0, provider).env,
            None => Default::default(),
        };
        Ok(start_code_login(
            provider,
            program,
            args.iter().map(|s| s.to_string()).collect(),
            env,
        ))
    }

    /// Connect `provider` (Settings > Providers): the CLI's own login, headless, on a new account; every step comes on
    /// the receiver, the last one `Connected` or `Failed`.
    pub fn accounts_connect(
        &self,
        provider: &str,
        request: String,
    ) -> R<async_channel::Receiver<Connect>> {
        self.connect_rx(provider, true, request)
    }

    /// "Sign in as someone else": Connect that does not offer the login the CLI already holds.
    pub fn accounts_connect_own(
        &self,
        provider: &str,
        request: String,
    ) -> R<async_channel::Receiver<Connect>> {
        self.connect_rx(provider, false, request)
    }

    /// "Add this account": the person's yes to the login the CLI already holds; only now is the account added.
    pub fn accounts_adopt_login(&self, provider: &str) -> R<seq_accounts::Account> {
        let program = self
            .login_program(provider)
            .ok_or_else(|| format!("{provider} is not installed"))?;
        let Here { data, home, .. } = self.here();
        adopt_login(
            &seq_accounts::Accounts::open(data, home).map_err(e)?,
            provider,
            &program,
        )
    }

    pub fn accounts_unfinished(&self) -> R<Vec<(String, String, String)>> {
        let mut attempts = crate::accounts::db(self)?.unfinished().map_err(e)?;
        attempts.retain(|(_, provider, _)| !crate::provider_install::signing_in(provider));
        Ok(attempts)
    }

    pub fn accounts_recover(&self, account_id: &str) -> R<()> {
        if !self
            .accounts_unfinished()?
            .iter()
            .any(|(id, _, _)| id == account_id)
        {
            return Err("Sign-in is not available for recovery.".into());
        }
        crate::accounts::db(self)?
            .recover_login(account_id)
            .map_err(e)
    }

    pub fn accounts_confirm_login(&self, account_id: &str, request: &str) -> R<()> {
        crate::accounts::db(self)?
            .confirm_login(account_id, request)
            .map_err(e)
    }

    fn connect_rx(
        &self,
        provider: &str,
        offer_existing: bool,
        request: String,
    ) -> R<async_channel::Receiver<Connect>> {
        login_args(provider).ok_or_else(|| format!("{provider} has no one-click sign-in"))?;
        let program = self
            .login_program(provider)
            .ok_or_else(|| format!("{provider} is not installed"))?;
        let Here { data, home, .. } = self.here();
        let (tx, rx) = async_channel::unbounded();
        let provider = provider.to_string();
        let stop = Stop::default();
        CONNECTS.guard().insert(provider.clone(), stop.clone());
        crate::rt::spawn(async move {
            let db = move || seq_accounts::Accounts::open(data.clone(), home.clone()).map_err(e);
            let _ = connect_request(
                db,
                &provider,
                program,
                vec![],
                offer_existing,
                Some(&request),
                stop.clone(),
                move |c| {
                    let _ = tx.try_send(c);
                },
            )
            .await;
            let mut connects = CONNECTS.guard();
            if (connects.get(&provider)).is_some_and(|s| std::sync::Arc::ptr_eq(s, &stop)) {
                connects.remove(&provider);
            }
        });
        Ok(rx)
    }

    /// Gives the code the person pasted to the sign-in that asked for it (`Connect::AwaitingCode`). The code goes to the
    /// CLI once and is never logged, stored or sent in an event.
    pub fn accounts_submit_code(&self, provider: &str, code: &str) -> R<()> {
        submit_sign_in_code(provider, code)
    }

    /// "Sign in as someone else" for an account the CLI was already signed in on: sign out, then the login again.
    pub fn accounts_sign_in_again(&self, account_id: &str) -> R<async_channel::Receiver<Connect>> {
        let Here { data, home, .. } = self.here();
        let a = seq_accounts::Accounts::open(data.clone(), home.clone())
            .map_err(e)?
            .get(account_id)
            .map_err(e)?;
        let program = self
            .login_program(&a.provider)
            .ok_or_else(|| format!("{} is not installed", a.provider))?;
        let (tx, rx) = async_channel::unbounded();
        let id = account_id.to_string();
        crate::rt::spawn(async move {
            let db = move || seq_accounts::Accounts::open(data.clone(), home.clone()).map_err(e);
            let _ = sign_in_again(db, &id, program, vec![], move |c| {
                let _ = tx.try_send(c);
            })
            .await;
        });
        Ok(rx)
    }

    /// The installed program of an agent CLI: the running app's detected list (the fakes in tests), else the PATH's.
    fn login_program(&self, provider: &str) -> Option<PathBuf> {
        match self.live.get() {
            Some(l) => l
                .detected()
                .into_iter()
                .find(|d| d.kind == provider)
                .map(|d| d.path),
            None => crate::live::program_for(provider),
        }
    }

    /// Settings > Providers: reads the plan back, off the caller's thread, for every CLI account that has none yet
    /// (see [`read_plans`]); the receiver gets how many accounts got one.
    pub fn accounts_read_plans(&self) -> R<async_channel::Receiver<usize>> {
        let found = self.detected();
        let Here { data, home, .. } = self.here();
        let (tx, rx) = async_channel::bounded(1);
        crate::rt::spawn_blocking(move || {
            let n = seq_accounts::Accounts::open(data, home)
                .map_err(e)
                .and_then(|db| {
                    read_plans(&db, |k| {
                        found.iter().find(|d| d.kind == k).map(|d| d.path.clone())
                    })
                })
                .unwrap_or(0);
            let _ = tx.try_send(n);
        });
        Ok(rx)
    }
}

/// The plan of every CLI account that has none yet, read back through its CLI's own status (`claude auth status`,
/// Codex's `account/read`) and kept on the account; never from a credential file. A CLI with no such read, or one
/// not installed, leaves the plan empty and the row says "Signed in". Returns how many accounts got a plan.
pub fn read_plans(
    db: &seq_accounts::Accounts,
    program: impl Fn(&str) -> Option<PathBuf>,
) -> R<usize> {
    let mut n = 0;
    for a in db.list().map_err(e)? {
        if a.kind != seq_accounts::AccountKind::Cli || a.plan.is_some() {
            continue;
        }
        if let Some(p) = program(&a.provider) {
            n += usize::from(db.status(&a.id, Some(&p)).map_err(e)?.plan.is_some());
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_models_passes_the_core_answer_through_and_refuses_an_unknown_provider() {
        let got = Api::local_models("nope");
        assert!(got.models.is_empty());
        assert_eq!(got.reason, Some("unknown provider"));
    }

    use super::*;

    fn fake(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
        if cfg!(windows) {
            dir.join(format!("{name}.cmd"))
        } else {
            dir.join(name)
        }
    }

    fn accounts_at(dir: &std::path::Path) -> impl Fn() -> R<seq_accounts::Accounts> + Send + Sync {
        let dir = dir.to_path_buf();
        move || {
            Ok(
                seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
                    .map_err(e)?
                    .with_store(Box::new(seq_vault::MemStore::default())),
            )
        }
    }

    fn fresh(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seqs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const NOTHING_ADDED: &str = "it asked and added nothing";

    /// Runs a Connect and keeps every step it showed.
    async fn connect_steps(
        dir: &std::path::Path,
        provider: &str,
        fake_bin: &str,
        env: &[(&str, &str)],
    ) -> (R<seq_accounts::Account>, Vec<Connect>) {
        let steps = std::sync::Arc::new(Mutex::new(vec![]));
        let s2 = steps.clone();
        let env = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let got = connect(accounts_at(dir), provider, fake(fake_bin), env, move |c| {
            s2.lock().unwrap().push(c)
        })
        .await
        .and_then(|a| a.ok_or_else(|| NOTHING_ADDED.to_string()));
        let steps = steps.lock().unwrap().clone();
        (got, steps)
    }

    /// Provider doctor setup: after sign-in the wizard proves the provider with one real prompt on the account and
    /// the default model it will save. The fake answers it; the spawn log shows the model was the one asked.
    #[tokio::test]
    async fn a_setup_test_run_prompts_the_picked_provider_once_with_its_default_model() {
        let dir = fresh("setup-test-run");
        let log = dir.join("spawns.jsonl");
        let home = dir.join("claude-home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".signed-in"), "").unwrap();
        let account = seq_providers::AccountEnv {
            account_id: "acc_setup".into(),
            provider: "claude".into(),
            config_dir: home.clone(),
            env: vec![
                ("CLAUDE_CONFIG_DIR".to_string(), home.display().to_string()),
                ("FAKE_SPAWN_LOG".to_string(), log.display().to_string()),
            ]
            .into(),
        };
        test_run(
            fake("fake-claude"),
            account,
            Some("sonnet"),
            dir.join("work"),
        )
        .await
        .unwrap();
        let spawns = std::fs::read_to_string(&log).unwrap();
        assert_eq!(spawns.lines().count(), 1, "one real test run: {spawns}");
        assert!(
            spawns.contains("--model") && spawns.contains("sonnet"),
            "{spawns}"
        );
    }

    /// Antigravity (and every ACP provider) must receive its ACP subcommand (`acp`) during setup's test run; without
    /// `seq_providers::start_args`, `test_run` spawned bare `agy` with no args and failed every time.
    #[tokio::test]
    async fn a_setup_test_run_passes_acp_start_args_for_antigravity() {
        let dir = fresh("setup-test-run-acp");
        let capture = dir.join("argv.txt");
        let set_log = dir.join("set.jsonl");
        let account = seq_providers::AccountEnv {
            account_id: "default-antigravity".into(),
            provider: "antigravity".into(),
            config_dir: dir.join("gemini"),
            env: vec![
                ("FAKE_ARG_CAPTURE".into(), capture.display().to_string()),
                ("FAKE_ACP_CONFIG".into(), "1".into()),
                ("FAKE_ACP_SET".into(), set_log.display().to_string()),
            ]
            .into(),
        };
        test_run(fake("fake-acp"), account, Some("swe-max"), dir.join("work"))
            .await
            .unwrap();
        let argv: Vec<String> = std::fs::read_to_string(&capture)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        assert_eq!(
            argv,
            ["acp"],
            "ACP start args reach the binary, seq-acp wire markers do not"
        );
        let set = std::fs::read_to_string(&set_log).unwrap();
        assert!(
            set.contains("swe-max"),
            "chosen model applied over ACP wire: {set}"
        );
    }

    /// Antigravity code-paste sign-in (`agy acp --login`): emits the Google OAuth URL, accepts the pasted code on
    /// stdin, and finishes with Done (or Failed on an invalid code).
    #[tokio::test]
    async fn code_login_emits_url_and_finishes_when_code_is_submitted() {
        let dir = fresh("code-login");
        let home = dir.join("gemini");
        let env: seq_providers::EnvVars = vec![
            ("GEMINI_HOME".into(), home.display().to_string()),
            (
                "FAKE_ACP_LOGIN_URL".into(),
                "https://accounts.google.com/o/oauth2/auth?state=test".into(),
            ),
        ]
        .into();
        let (handle, rx) = start_code_login(
            "antigravity",
            fake("fake-acp"),
            vec!["acp".into(), "--login".into()],
            env,
        );
        let mut saw_url = None;
        while let Ok(ev) = rx.recv().await {
            match ev {
                CodeLoginEvent::Starting => {}
                CodeLoginEvent::Url(u) => {
                    saw_url = Some(u);
                    handle.submit("4/0A-valid-code").unwrap();
                }
                CodeLoginEvent::Done => break,
                CodeLoginEvent::Failed(why) => panic!("unexpected failure: {why}"),
            }
        }
        assert_eq!(
            saw_url.as_deref(),
            Some("https://accounts.google.com/o/oauth2/auth?state=test")
        );
        assert!(
            home.join(".signed-in").is_file(),
            "fake-acp recorded the sign-in"
        );
    }

    /// A sign-in whose CLI prints no link or code is never left on "Starting the sign-in": after the
    /// link wait it is stopped, and the row says what the CLI last said.
    #[tokio::test]
    async fn a_login_that_shows_no_link_ends_with_the_clis_words_not_starting_forever() {
        let env: seq_providers::EnvVars =
            vec![("FAKE_LOGIN_SILENT".to_string(), "1".to_string())].into();
        let started = std::time::Instant::now();
        let got = login_run(
            fake("fake-claude"),
            vec!["auth".into(), "login".into()],
            env,
            std::time::Duration::from_millis(800),
            |_| {},
        )
        .await;
        let err = got.unwrap_err();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "stopped at the link wait, not the CLI's 30 s"
        );
        assert!(err.contains("Choose how to sign in"), "{err}");
        assert!(err.contains("no sign-in link"), "{err}");
        // Negative control: a login that shows its link is left to finish.
        let ok = login_run(
            fake("fake-claude"),
            vec!["auth".into(), "login".into()],
            Default::default(),
            std::time::Duration::from_millis(800),
            |_| {},
        )
        .await;
        assert!(ok.is_ok(), "{ok:?}");
    }

    /// Kiro and fx sign in with the catalog's `login` argument. Connect once spawned the bare CLI, which opened
    /// its terminal UI where no answer could be typed; the fake records the argv it was really given.
    #[tokio::test]
    async fn connect_kiro_and_fx_pass_the_catalog_login_argument() {
        for provider in ["kiro", "fx"] {
            assert_eq!(login_args(provider).unwrap(), ["login"], "{provider}");
            let dir = fresh(&format!("connect-{provider}-argv"));
            let capture = dir.join("argv.txt");
            let env = vec![
                (
                    "FAKE_ARG_CAPTURE".to_string(),
                    capture.display().to_string(),
                ),
                (
                    "CODEX_HOME".to_string(),
                    dir.join("cli-home").display().to_string(),
                ),
            ];
            let steps = std::sync::Arc::new(Mutex::new(vec![]));
            let s2 = steps.clone();
            let _ = connect(
                accounts_at(&dir),
                provider,
                fake("fake-codex"),
                env,
                move |c| s2.lock().unwrap().push(c),
            )
            .await;
            assert_eq!(
                std::fs::read_to_string(&capture)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                ["login"],
                "{provider}: Connect ran the catalog login argv"
            );
        }
    }

    #[tokio::test]
    async fn connect_codex_shows_the_link_and_the_one_time_code_then_lists_the_account_signed_in() {
        let dir = fresh("connect-codex");
        let (got, steps) = connect_steps(&dir, "codex", "fake-codex", &[]).await;
        let a = got.unwrap();
        assert_eq!(
            steps,
            [
                Connect::Starting,
                Connect::Code {
                    url: "https://auth.openai.com/codex/device".into(),
                    code: "ABCD-12345".into()
                },
                Connect::Connected {
                    account_id: a.id.clone(),
                    plan: Some("ChatGPT Pro".into())
                },
            ]
        );
        assert_eq!(steps[1].words(), "Enter this code");
        let db = accounts_at(&dir)().unwrap();
        let listed = crate::accounts::list(&db).unwrap();
        assert_eq!(listed[0].provider, "codex");
        assert_eq!(listed[0].accounts[0].id, a.id);
        let st = db.status(&a.id, Some(&fake("fake-codex"))).unwrap();
        assert_eq!(st.state, seq_accounts::SignInState::SignedIn);
    }

    /// Runs Claude's Connect against a fake whose sign-in ends on a pasted code (`FAKE_LOGIN_CODE`), and answers the
    /// prompt the way the row does: `answer` is what the person pastes once the row says it is waiting.
    #[cfg(unix)]
    async fn connect_pasting(
        dir: &std::path::Path,
        expect: &str,
        answer: &'static str,
    ) -> (R<seq_accounts::Account>, Vec<Connect>) {
        let steps = std::sync::Arc::new(Mutex::new(vec![]));
        let s2 = steps.clone();
        let env = vec![("FAKE_LOGIN_CODE".to_string(), expect.to_string())];
        let got = connect(
            accounts_at(dir),
            "claude",
            fake("fake-claude"),
            env,
            move |c| {
                if matches!(c, Connect::AwaitingCode { .. }) {
                    // Pasted with the line break a copy often carries.
                    submit_sign_in_code("claude", &format!("{answer}\n")).unwrap();
                }
                s2.lock().unwrap().push(c)
            },
        )
        .await
        .and_then(|a| a.ok_or_else(|| NOTHING_ADDED.to_string()));
        let steps = steps.lock().unwrap().clone();
        (got, steps)
    }

    /// Claude's sign-in shows a code in the browser to paste back into the CLI,
    /// and Nova ran it headless with stdin closed, so there was nowhere to type it and Claude could never be signed in.
    /// The CLI runs on a terminal now (the fake refuses a pipe, as Ink does): its prompt is seen, the code is written
    /// to it, and the account ends signed in.
    #[cfg(unix)]
    #[tokio::test]
    async fn claude_asks_for_the_pasted_code_takes_it_and_ends_signed_in() {
        let dir = fresh("connect-claude-code");
        let code = "CKM3tjXQ-test#G5t1wBCy";
        let (got, steps) = connect_pasting(&dir, code, code).await;
        let a = got.unwrap();
        let want = ["Browser", "AwaitingCode", "CodeSent", "Connected"];
        let names: Vec<_> = steps
            .iter()
            .map(|s| format!("{s:?}"))
            .map(|d| d.split([' ', '(']).next().unwrap().to_string())
            .collect();
        assert_eq!(names[0], "Starting");
        assert_eq!(&names[1..], &want, "{steps:?}");
        assert!(
            matches!(&steps[2], Connect::AwaitingCode { url } if url.starts_with("https://claude.ai/oauth/authorize")),
            "{steps:?}"
        );
        assert_eq!(steps[2].words(), "Needs your code");
        assert!(
            !format!("{steps:?}").contains("CKM3tj"),
            "the code is in no event: {steps:?}"
        );
        let st = accounts_at(&dir)()
            .unwrap()
            .status(&a.id, Some(&fake("fake-claude")))
            .unwrap();
        assert_eq!(st.state, seq_accounts::SignInState::SignedIn);
    }

    /// The cause, kept as a control: the headless login (stdin closed, no terminal) cannot take a pasted code at all.
    /// This is what Claude's sign-in ran as before, and why the code had nowhere to go.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_headless_login_cannot_take_a_pasted_code() {
        let env: seq_providers::EnvVars =
            vec![("FAKE_LOGIN_CODE".to_string(), "x".to_string())].into();
        let err = login_run(
            fake("fake-claude"),
            vec!["auth".into(), "login".into()],
            env,
            std::time::Duration::from_millis(800),
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(err.contains("Raw mode"), "{err}");
    }

    /// A refused code ends the sign-in with the CLI's reason, never with the code the CLI repeated in it (the fake
    /// prints it in its message, as a client must not), and the account that was tried is taken away again.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_pasted_code_fails_without_repeating_the_code() {
        let dir = fresh("connect-claude-refused");
        let (got, steps) = connect_pasting(&dir, "the-right-code", "WRONG-secret-code").await;
        assert!(got.is_err());
        let Some(Connect::Failed { reason }) = steps.last() else {
            panic!("{steps:?}")
        };
        assert!(
            reason.contains("invalid code"),
            "the CLI's own words: {reason}"
        );
        assert!(
            !format!("{steps:?}").contains("WRONG-secret-code"),
            "the code is in no event: {steps:?}"
        );
        let listed = crate::accounts::list(&accounts_at(&dir)().unwrap()).unwrap();
        assert!(
            listed.iter().all(|p| p.accounts.is_empty()),
            "no account left behind"
        );
    }

    /// A code with no sign-in waiting for it is refused plainly, and an empty paste is not sent.
    #[test]
    fn a_code_with_no_sign_in_waiting_is_refused() {
        assert!(submit_sign_in_code("claude", "   ")
            .unwrap_err()
            .contains("paste the code"));
        assert!(submit_sign_in_code("claude", "abc")
            .unwrap_err()
            .contains("not waiting"));
    }

    #[tokio::test]
    async fn connect_claude_opens_the_browser_and_the_account_comes_with_its_plan() {
        let dir = fresh("connect-claude");
        let plan = r#"{"subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#;
        let (got, steps) =
            connect_steps(&dir, "claude", "fake-claude", &[("FAKE_LOGIN_PLAN", plan)]).await;
        let a = got.unwrap();
        assert_eq!(steps[1].words(), "Opening your browser");
        assert!(
            matches!(&steps[1], Connect::Browser { url, .. } if url.starts_with("https://claude.ai/oauth/authorize")),
            "{steps:?}"
        );
        assert_eq!(
            steps.last(),
            Some(&Connect::Connected {
                account_id: a.id.clone(),
                plan: Some("Max 20x".into())
            })
        );
        assert_eq!(steps.last().unwrap().words(), "Connected: Max 20x");
        let listed = crate::accounts::list(&accounts_at(&dir)().unwrap()).unwrap();
        assert_eq!(listed[0].accounts[0].plan.as_deref(), Some("Max 20x"));
    }

    const WORK_PLAN: &str = r#"{"email": "dev@work.test", "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#;

    #[tokio::test]
    async fn a_connected_account_is_named_from_the_clis_email_and_a_rename_persists() {
        let dir = fresh("connect-name");
        let (got, _) = connect_steps(
            &dir,
            "claude",
            "fake-claude",
            &[("FAKE_LOGIN_PLAN", WORK_PLAN)],
        )
        .await;
        let a = got.unwrap();
        let db = accounts_at(&dir)().unwrap();
        assert_eq!(
            crate::accounts::list(&db).unwrap()[0].accounts[0].name,
            "dev@work.test"
        );
        crate::accounts::rename(&db, &a.id, "  Work  ").unwrap();
        let again = accounts_at(&dir)().unwrap();
        assert_eq!(
            crate::accounts::list(&again).unwrap()[0].accounts[0].name,
            "Work"
        );
        assert!(
            crate::accounts::rename(&again, &a.id, " ").is_err(),
            "a name is not empty"
        );
    }

    #[tokio::test]
    async fn two_accounts_list_under_their_provider_with_one_default_and_the_default_switch_persists(
    ) {
        let dir = fresh("two-accounts");
        let (first, _) = connect_steps(
            &dir,
            "claude",
            "fake-claude",
            &[("FAKE_LOGIN_PLAN", WORK_PLAN)],
        )
        .await;
        let (second, _) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        let (a, b) = (first.unwrap(), second.unwrap());
        let rows =
            |dir: &std::path::Path| crate::accounts::list(&accounts_at(dir)().unwrap()).unwrap();
        let list = rows(&dir);
        assert_eq!(list.len(), 1, "one provider row");
        assert_eq!(list[0].accounts.len(), 2, "both accounts under Claude");
        assert_eq!(list[0].accounts.iter().filter(|x| x.is_default).count(), 1);
        crate::accounts::set_default(&accounts_at(&dir)().unwrap(), &b.id).unwrap();
        let list = rows(&dir);
        let default = list[0].accounts.iter().find(|x| x.is_default).unwrap();
        assert_eq!(default.id, b.id, "the switch persisted across a fresh open");
        assert_ne!(a.id, b.id);
    }

    #[tokio::test]
    async fn remove_then_connect_runs_the_login_again_instead_of_adding_a_left_over_sign_in() {
        let dir = fresh("connect-again");
        let (got, _) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        let db = accounts_at(&dir)().unwrap();
        db.remove_with_pins(&got.unwrap().id).unwrap();
        let (got, steps) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        got.unwrap();
        assert!(
            steps.iter().any(|s| matches!(s, Connect::Browser { .. })),
            "the login ran: {steps:?}"
        );
        assert!(
            !steps.iter().any(|s| matches!(s, Connect::Already { .. })),
            "{steps:?}"
        );
    }

    /// The CLI already signed in on its own default home (Claude Code keeps that login in the OS keychain, so no file
    /// marks it): Add account says so and ASKS. Contract change (as on T3 Code, the person
    /// authenticates; a found login is not signed in automatically): nothing is added by looking; the account
    /// exists only after the person's yes (`adopt_login`), and the CLI's own login is the CLI's own state.
    #[tokio::test]
    async fn add_account_asks_before_it_adds_the_clis_own_signed_in_default_home() {
        let dir = fresh("connect-default");
        std::fs::create_dir_all(dir.join("home/.claude")).unwrap();
        std::fs::write(dir.join("home/.claude/.signed-in"), "").unwrap();
        let (got, steps) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        assert_eq!(got.unwrap_err(), NOTHING_ADDED);
        assert!(
            matches!(steps.last(), Some(Connect::Already { .. })),
            "{steps:?}"
        );
        assert!(
            !steps.iter().any(|s| matches!(s, Connect::Browser { .. })),
            "no login ran: {steps:?}"
        );
        assert!(
            accounts_at(&dir)().unwrap().list().unwrap().is_empty(),
            "looking added nothing"
        );
        // The person's yes adds it: the CLI's own home.
        let a = adopt_login(
            &accounts_at(&dir)().unwrap(),
            "claude",
            &fake("fake-claude"),
        )
        .unwrap();
        assert!(a.imported, "the CLI's own home, adopted");
        assert_eq!(a.home, dir.join("home/.claude"));
        assert_eq!(accounts_at(&dir)().unwrap().list().unwrap().len(), 1);
        // Negative control: a default home that is not signed in is left alone, and the login runs on a home of its own.
        let dir = fresh("connect-default-out");
        std::fs::create_dir_all(dir.join("home/.claude")).unwrap();
        let (got, steps) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        let a = got.unwrap();
        assert!(
            steps.iter().any(|s| matches!(s, Connect::Browser { .. })),
            "{steps:?}"
        );
        assert!(!a.imported);
        assert_eq!(
            accounts_at(&dir)().unwrap().list().unwrap().len(),
            1,
            "the tried default home is not kept"
        );
    }

    /// While Add account looks for a login the CLI already holds, a reader that lists the accounts (the first-run row,
    /// Settings > Providers) sees nothing: no tried home, no signed-in state for it. The first-run row drew "signed in"
    /// from a tried home's row, and the account it stood for was gone a moment later.
    #[tokio::test]
    async fn a_reader_lists_nothing_while_add_account_looks_for_a_cli_login() {
        let dir = fresh("connect-look-reader");
        std::fs::create_dir_all(dir.join("home/.claude")).unwrap();
        std::fs::write(dir.join("home/.claude/.signed-in"), "").unwrap();
        // The status command takes a while, as a cold start does, so the reader lists while the look runs.
        std::fs::write(dir.join("home/.claude/.fake-status-ms"), "1500").unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (db, done) = (accounts_at(&dir)().unwrap(), done.clone());
            std::thread::spawn(move || {
                let (mut reads, mut seen) = (vec![], vec![]);
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    let list = db.list().unwrap();
                    reads.push(std::time::Instant::now());
                    seen.extend(list.into_iter().map(|a| a.id));
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                (reads, seen)
            })
        };
        let start = std::time::Instant::now();
        let (got, steps) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        let end = std::time::Instant::now();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        let (reads, seen) = reader.join().unwrap();
        assert_eq!(got.unwrap_err(), NOTHING_ADDED);
        assert!(
            matches!(steps.last(), Some(Connect::Already { .. })),
            "it found the login: {steps:?}"
        );
        // The reader listed through the look: every 200 ms of it holds a read. Not a count of reads, which measured the
        // runner's sleeps (a macOS runner made 33 in a 1.87 s look, twice): a reader held off by the look shows as a gap.
        let gap = reads
            .windows(2)
            .map(|w| w[1] - w[0])
            .chain(reads.first().map(|f| f.saturating_duration_since(start)))
            .chain(reads.last().map(|l| end.saturating_duration_since(*l)))
            .max()
            .unwrap_or(end - start);
        assert!(
            end - start >= std::time::Duration::from_millis(1500)
                && gap < std::time::Duration::from_millis(200),
            "the reader listed through the look: {} reads in {:?}, the longest gap {gap:?}",
            reads.len(),
            end - start
        );
        assert!(seen.is_empty(), "listed while looking: {seen:?}");
    }

    /// A look leaves no folder behind: after one that finds nothing and one that finds the login, the accounts folder
    /// holds only the homes of accounts that exist (a left-over home would be the next account's with the same id).
    #[test]
    fn a_look_leaves_no_home_that_is_not_an_accounts() {
        let strays = |dir: &std::path::Path| {
            let db = accounts_at(dir)().unwrap();
            let homes: Vec<PathBuf> = db.list().unwrap().into_iter().map(|a| a.home).collect();
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("data/accounts"))
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|p| p.is_dir())
                        .collect()
                })
                .unwrap_or_default();
            v.retain(|p| !homes.contains(p));
            v
        };
        let dir = fresh("look-leaves-nothing");
        let db = accounts_at(&dir)().unwrap();
        assert!(
            find_login(&db, "claude", &fake("fake-claude"), false)
                .unwrap()
                .is_none(),
            "no login to find"
        );
        assert_eq!(
            strays(&dir),
            Vec::<PathBuf>::new(),
            "a look that found nothing"
        );
        std::fs::create_dir_all(dir.join("data/accounts")).unwrap();
        std::fs::write(dir.join("data/accounts/.shared-signed-in"), "").unwrap();
        assert!(
            find_login(&db, "claude", &fake("fake-claude"), false)
                .unwrap()
                .is_some(),
            "the login is found"
        );
        assert_eq!(
            strays(&dir),
            Vec::<PathBuf>::new(),
            "a look that found the login"
        );
        let a = adopt_login(&db, "claude", &fake("fake-claude")).unwrap();
        assert!(a.home.is_dir(), "the added account keeps its home");
        assert_eq!(
            strays(&dir),
            Vec::<PathBuf>::new(),
            "after the person's yes"
        );
    }

    #[tokio::test]
    async fn a_cli_already_signed_in_asks_and_sign_in_as_someone_else_runs_the_login() {
        let dir = fresh("connect-already");
        std::fs::create_dir_all(dir.join("data/accounts")).unwrap();
        std::fs::write(dir.join("data/accounts/.shared-signed-in"), "").unwrap();
        let (got, steps) = connect_steps(&dir, "claude", "fake-claude", &[]).await;
        assert_eq!(got.unwrap_err(), NOTHING_ADDED);
        let Some(Connect::Already { name }) = steps.last() else {
            panic!("{steps:?}")
        };
        assert_eq!(
            steps.last().unwrap().words(),
            format!("Signed in on this computer as {name}. Add this account?")
        );
        assert!(
            !steps.iter().any(|s| matches!(s, Connect::Browser { .. })),
            "no login ran yet"
        );
        assert!(
            accounts_at(&dir)().unwrap().list().unwrap().is_empty(),
            "nothing is listed until the person adds it"
        );
        // "Sign in as someone else": the login runs on a home of its own, and the existing login is not offered again.
        let seen = std::sync::Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        let env = vec![("FAKE_LOGIN_PLAN".to_string(), WORK_PLAN.to_string())];
        let got = connect_with(
            accounts_at(&dir),
            "claude",
            fake("fake-claude"),
            env,
            false,
            move |c| s2.lock().unwrap().push(c),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .any(|s| matches!(s, Connect::Browser { .. })),
            "the login ran"
        );
        assert!(
            !seen
                .lock()
                .unwrap()
                .iter()
                .any(|s| matches!(s, Connect::Already { .. })),
            "not asked again"
        );
        assert_eq!(got.label, "dev@work.test");
    }

    #[tokio::test]
    async fn a_login_that_does_not_finish_says_why_in_one_line_and_leaves_no_account() {
        let dir = fresh("connect-fail");
        let (got, steps) =
            connect_steps(&dir, "codex", "fake-codex", &[("FAKE_LOGIN_FAIL", "1")]).await;
        assert_eq!(got.unwrap_err(), "Login cancelled");
        assert_eq!(
            steps.last().unwrap().words(),
            "Did not finish: Login cancelled"
        );
        assert!(crate::accounts::list(&accounts_at(&dir)().unwrap())
            .unwrap()
            .is_empty());
        let (got, _) = connect_steps(&dir, "gemini", "fake-codex", &[]).await;
        assert!(got.is_err(), "Gemini CLI has no headless login");
    }

    /// Signing an existing account in again is not adding one: a login that does not finish leaves the account, its
    /// default and the chats pinned to it as they were. It used to take the account away like a new one's.
    #[tokio::test]
    async fn a_sign_in_again_that_does_not_finish_keeps_the_account_its_default_and_its_pins() {
        let dir = fresh("sign-in-again-fail");
        let (first, _) = connect_steps(&dir, "codex", "fake-codex", &[]).await;
        let (second, _) = connect_steps(&dir, "codex", "fake-codex", &[]).await;
        let (a, b) = (first.unwrap(), second.unwrap());
        let db = accounts_at(&dir)().unwrap();
        crate::accounts::set_default(&db, &b.id).unwrap();
        db.pin_thread(7, &b.id).unwrap();
        let steps = std::sync::Arc::new(Mutex::new(vec![]));
        let s2 = steps.clone();
        let got = sign_in_again(
            accounts_at(&dir),
            &b.id,
            fake("fake-codex"),
            vec![("FAKE_LOGIN_FAIL".to_string(), "1".to_string())],
            move |c| s2.lock().unwrap().push(c),
        )
        .await;
        assert_eq!(got.unwrap_err(), "Login cancelled");
        assert!(matches!(
            steps.lock().unwrap().last(),
            Some(Connect::Failed { .. })
        ));
        let db = accounts_at(&dir)().unwrap();
        assert_eq!(db.get(&b.id).unwrap().id, b.id, "the account stays");
        assert_eq!(db.get(&a.id).unwrap().id, a.id);
        let rows = crate::accounts::list(&db).unwrap();
        let default = rows[0].accounts.iter().find(|x| x.is_default).unwrap();
        assert_eq!(default.id, b.id, "its default stays");
        assert_eq!(
            db.pin(7).unwrap().unwrap().account_id,
            b.id,
            "its pin stays"
        );
    }

    /// The race forced: the failure goes to stderr first, and the code reaches stdout only after a pause, so the last
    /// line printed overall is the code. The reason is still stderr's.
    #[tokio::test]
    async fn a_failed_login_gives_stderrs_reason_even_when_stdout_prints_after_it() {
        let dir = fresh("connect-fail-late");
        let (got, steps) = connect_steps(
            &dir,
            "codex",
            "fake-codex",
            &[("FAKE_LOGIN_FAIL_EARLY", "1")],
        )
        .await;
        assert!(
            steps
                .iter()
                .any(|c| matches!(c, Connect::Code { code, .. } if code == "ABCD-12345")),
            "the late code was still shown: {steps:?}"
        );
        assert_eq!(got.unwrap_err(), "Login cancelled");
        assert!(crate::accounts::list(&accounts_at(&dir)().unwrap())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_login_line_gives_its_link_and_code_without_colours_and_a_browser_opens_only_where_one_is()
    {
        let l = parse_login_line("   \u{1b}[94mABCD-12345\u{1b}[0m");
        assert_eq!(
            (l.text.as_str(), l.code.as_deref()),
            ("ABCD-12345", Some("ABCD-12345"))
        );
        let l = parse_login_line("visit: https://claude.ai/oauth/authorize?code=true.");
        assert_eq!(
            l.url.as_deref(),
            Some("https://claude.ai/oauth/authorize?code=true")
        );
        assert_eq!(l.code, None);
        assert_eq!(
            parse_login_line("2. Enter this one-time code (expires in 15 minutes)").code,
            None
        );
        assert!(!browser_from(|k| k == "SSH_CONNECTION"));
        assert!(browser_from(|k| k == "DISPLAY"));
        assert_eq!(
            login_args("codex").map(|a| a.join(" ")).as_deref(),
            Some("login --device-auth")
        );
    }
}
