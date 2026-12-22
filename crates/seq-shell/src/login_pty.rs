//! The CLI's own sign-in in a pseudo-terminal, for a login that ends on a code pasted back (Claude Code: the browser step
//! shows a code to paste into the CLI). That prompt is drawn with Ink, which needs a terminal: on a pipe it stops with
//! "Raw mode is not supported", and with stdin closed there is nowhere to type. The CLI runs here as the person's own
//! terminal would run it; nothing reads a token (AGENTS.md "Vendor terms"). The pasted code is a secret in transit: written once
//! to the terminal, never put in an event, a log or an error (`scrub`), and the terminal's own echo is off.
#[cfg(windows)]
#[path = "login_pty_windows.rs"]
mod windows;

use sequence_core::sync::Mutex;
use std::collections::HashMap;
use std::time::Duration;

/// What the sign-in reports while it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum PtyStep {
    /// The CLI printed its sign-in link.
    Link(String),
    /// The CLI is asking for the code the browser showed (`url`: the sign-in link it printed, empty when none).
    WantsCode(String),
    /// The code was written to the CLI; it is checking it.
    CodeSent,
}

/// Windows command-line quoting, following the rules `CreateProcessW` command lines use.
#[allow(dead_code)]
fn windows_quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.into();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

#[allow(dead_code)]
fn windows_command_line(program: &std::path::Path, args: &[String]) -> Vec<u16> {
    let mut parts = vec![windows_quote_arg(&program.to_string_lossy())];
    parts.extend(args.iter().map(|a| windows_quote_arg(a)));
    parts
        .join(" ")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// The Unicode environment block `CreateProcessW` takes: provider-home variables removed
/// case-insensitively, the account environment overlaid, and a double-NUL terminator.
#[allow(dead_code)]
fn windows_environment_block(env: &[(String, String)]) -> Vec<u16> {
    let mut vars: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| {
            !seq_providers::HOME_VARS
                .iter()
                .any(|home| k.eq_ignore_ascii_case(home))
        })
        .collect();
    for (key, value) in env {
        vars.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
        vars.push((key.clone(), value.clone()));
    }
    vars.sort_by_key(|a| a.0.to_lowercase());
    let mut out = Vec::new();
    for (k, v) in vars {
        out.extend(format!("{k}={v}").encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

/// The phrases a CLI's prompt for the pasted code uses (lower case).
const PROMPTS: &[&str] = &[
    "paste code",
    "paste the code",
    "paste your code",
    "paste the authorization code",
    "paste authorization code",
];

/// True when the (colour-free) terminal text ends in a prompt for the pasted code.
pub fn wants_code(text: &str) -> bool {
    let tail: String = text
        .chars()
        .rev()
        .take(400)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let tail = tail.to_lowercase();
    PROMPTS.iter().any(|p| tail.contains(p))
}

/// Terminal output as plain text: colours, cursor moves and hyperlink wrappers dropped, carriage returns as line breaks.
pub fn strip_terminal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\u{1b}' => match it.peek().copied() {
                Some('[') => {
                    it.next();
                    for c in it.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    it.next();
                    while let Some(c) = it.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            it.next();
                            break;
                        }
                    }
                }
                Some('(' | ')' | '#') => {
                    it.next();
                    it.next();
                }
                Some(_) => {
                    it.next();
                }
                None => {}
            },
            '\r' => {
                if it.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// `text` with every copy of a pasted code taken out, so a CLI that repeats it in a message never leaks it.
pub fn scrub(text: &str, codes: &[String]) -> String {
    codes
        .iter()
        .filter(|c| !c.is_empty())
        .fold(text.to_string(), |t, c| t.replace(c.as_str(), "(the code)"))
}

/// The first `https://` link in the text.
fn first_link(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|w| w.starts_with("https://"))
        .map(|w| w.trim_end_matches(['.', ',', ')', '"', '\'']).to_string())
}

/// Each waiting sign-in's ticket id and the channel its pasted code goes through.
type Waiting = HashMap<String, (u64, async_channel::Sender<String>)>;
/// Where the code the person pastes goes: one waiting sign-in per provider. Registered when the CLI asks for the code,
/// removed when the sign-in ends; a new sign-in for the same provider replaces (and so cancels) an older one.
static INBOX: Mutex<Option<Waiting>> = Mutex::new(None);
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// What the person pasted, as one token: a paste may wrap or carry a trailing newline.
fn clean_code(pasted: &str) -> String {
    pasted.split_whitespace().collect()
}

/// Gives the pasted `code` to `provider`'s sign-in, which asked for it (`Connect::AwaitingCode`).
pub fn submit_sign_in_code(provider: &str, pasted: &str) -> Result<(), String> {
    let code = clean_code(pasted);
    if code.is_empty() {
        return Err("paste the code from your browser first".into());
    }
    let inbox = INBOX.lock().unwrap();
    inbox
        .as_ref()
        .and_then(|m| m.get(provider))
        .ok_or_else(|| "the sign-in is not waiting for a code".to_string())?
        .1
        .try_send(code)
        .map_err(|_| "the sign-in is no longer waiting for a code".to_string())
}

fn register(provider: &str) -> (u64, async_channel::Receiver<String>) {
    let (tx, rx) = async_channel::bounded(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    INBOX
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(provider.to_string(), (id, tx));
    (id, rx)
}

fn unregister(provider: &str, id: u64) {
    let mut inbox = INBOX.lock().unwrap();
    if let Some(m) = inbox.as_mut() {
        // Only our own entry: a newer sign-in for the provider has already replaced it.
        if m.get(provider).is_some_and(|(n, _)| *n == id) {
            m.remove(provider);
        }
    }
}

/// Why a sign-in ended that the person cancelled.
pub(crate) const CANCELLED: &str = "the sign-in was cancelled";

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::path::Path;
    use std::process::Stdio;

    /// A running program on a pseudo-terminal: its output as chunks, and the terminal's input.
    pub struct Pty {
        pub child: tokio::process::Child,
        pub writer: File,
        pub output: async_channel::Receiver<Vec<u8>>,
    }

    fn ok(r: libc::c_int) -> std::io::Result<()> {
        if r == -1 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn spawn(
        program: &Path,
        args: &[String],
        env: &[(String, String)],
    ) -> std::io::Result<Pty> {
        let (mut master, mut slave) = (0, 0);
        // Wide, so a long sign-in link is never wrapped by the terminal.
        let mut size = libc::winsize {
            ws_row: 24,
            ws_col: 1000,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        ok(unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                // A raw pointer: the argument is `*mut` on macOS and `*const` on Linux.
                std::ptr::addr_of_mut!(size),
            )
        })?;
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        for fd in [&master, &slave] {
            ok(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
        }
        // The terminal does not echo what is typed: the pasted code never comes back out.
        let mut tio: libc::termios = unsafe { std::mem::zeroed() };
        ok(unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut tio) })?;
        tio.c_lflag &= !(libc::ECHO | libc::ECHONL);
        ok(unsafe { libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &tio) })?;

        let mut c = tokio::process::Command::new(program);
        c.args(args);
        sequence_core::process::hide_console_tokio(&mut c);
        for v in seq_providers::HOME_VARS {
            c.env_remove(v);
        }
        c.envs(env.iter().map(|(k, v)| (k, v)))
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave))
            .kill_on_drop(true);
        // Its own session with the terminal as its controlling one, as a shell would give it.
        unsafe {
            c.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = c.spawn()?;
        drop(c);

        let writer = File::from(master);
        let mut reader = writer.try_clone()?;
        let (tx, output) = async_channel::unbounded();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            // EIO (Linux) or 0 (macOS) once the program has closed its end.
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send_blocking(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(Pty {
            child,
            writer,
            output,
        })
    }
}

/// What the terminal has shown so far (colour-free), and what has been reported from it.
#[derive(Default)]
struct Seen {
    raw: Vec<u8>,
    text: String,
    link: Option<String>,
    asked: bool,
    last: String,
}

impl Seen {
    fn feed(&mut self, chunk: &[u8], on: &impl Fn(PtyStep)) {
        self.raw.extend_from_slice(chunk);
        if self.raw.len() > 16 * 1024 {
            let cut = self.raw.len() - 8 * 1024;
            self.raw.drain(..cut);
        }
        self.text = strip_terminal(&String::from_utf8_lossy(&self.raw));
        if let Some(l) = self
            .text
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
        {
            self.last = l.to_string();
        }
        if self.link.is_none() {
            if let Some(u) = first_link(&self.text) {
                on(PtyStep::Link(u.clone()));
                self.link = Some(u);
            }
        }
        if !self.asked && wants_code(&self.text) {
            self.asked = true;
            on(PtyStep::WantsCode(self.link.clone().unwrap_or_default()));
        }
    }

    /// After the code went in: what the CLI says next is a new answer, and it may ask again.
    fn after_code(&mut self) {
        self.raw.clear();
        self.text.clear();
        self.last.clear();
        self.asked = false;
    }
}

/// Runs `program args` on a terminal and reports `PtyStep`s to `on`. The code the person pastes arrives through
/// [`submit_sign_in_code`] for `provider`. Ok when the program exits 0; else the reason (its last words, with the code
/// taken out). No link and no prompt within `link_wait` stops it, as a headless login does.
#[cfg(unix)]
pub async fn run(
    provider: &str,
    program: std::path::PathBuf,
    args: Vec<String>,
    env: seq_providers::EnvVars,
    link_wait: Duration,
    stop: &tokio::sync::Notify,
    on: impl Fn(PtyStep) + Send + Sync + 'static,
) -> Result<(), String> {
    let mut pty =
        unix::spawn(&program, &args, &env).map_err(|x| format!("could not start: {x}"))?;
    let (ticket, inbox) = register(provider);
    let mut codes = vec![];
    let mut seen = Seen::default();
    let result = tokio::select! {
        ran = drive(&mut pty, &inbox, link_wait, &on, &mut seen, &mut codes) => ran,
        _ = stop.notified() => Err(CANCELLED.into()),
    };
    unregister(provider, ticket);
    let _ = pty.child.start_kill();
    result.map_err(|reason| scrub(&reason, &codes))
}

#[cfg(unix)]
async fn drive(
    pty: &mut unix::Pty,
    inbox: &async_channel::Receiver<String>,
    link_wait: Duration,
    on: &impl Fn(PtyStep),
    seen: &mut Seen,
    codes: &mut Vec<String>,
) -> Result<(), String> {
    use std::io::Write;
    let started = tokio::time::Instant::now();
    let deadline = started + super::providers::LOGIN_CAP;
    let mut open = true;
    let status = loop {
        tokio::select! {
            chunk = pty.output.recv(), if open => match chunk {
                Ok(c) => seen.feed(&c, on),
                Err(_) => open = false,
            },
            sent = inbox.recv(), if seen.asked => {
                let Ok(sent) = sent else {
                    return Err(CANCELLED.into());
                };
                // One line, then Enter; the terminal turns the carriage return into the CLI's newline.
                let line = format!("{sent}\r");
                codes.push(sent);
                pty.writer.write_all(line.as_bytes()).and_then(|_| pty.writer.flush())
                    .map_err(|_| "the sign-in ended before it took the code".to_string())?;
                seen.after_code();
                on(PtyStep::CodeSent);
            }
            status = pty.child.wait() => break status.map_err(|x| x.to_string())?,
            _ = tokio::time::sleep_until(deadline) => {
                return Err("the code expired before the sign-in finished".into());
            }
            _ = tokio::time::sleep_until(started + link_wait), if seen.link.is_none() && !seen.asked && codes.is_empty() => {
                return Err(if seen.last.is_empty() {
                    "it showed no sign-in link (it printed nothing); sign in from Terminal instead".to_string()
                } else {
                    format!("it showed no sign-in link; it said: {}", seen.last)
                });
            }
        }
    };
    // What it printed last may still be on its way.
    while let Ok(Ok(c)) = tokio::time::timeout(Duration::from_millis(200), pty.output.recv()).await
    {
        seen.feed(&c, on);
    }
    if status.success() {
        return Ok(());
    }
    Err(if seen.last.is_empty() {
        format!("the sign-in ended ({status})")
    } else {
        seen.last.clone()
    })
}

/// Windows backing for the same sign-in state machine. ConPTY cannot reliably disable echo, so the
/// boundary is strict: output remains raw inside this file and every error is scrubbed by `run`.
#[cfg(windows)]
pub async fn run(
    provider: &str,
    program: std::path::PathBuf,
    args: Vec<String>,
    env: seq_providers::EnvVars,
    link_wait: Duration,
    stop: &tokio::sync::Notify,
    on: impl Fn(PtyStep) + Send + Sync + 'static,
) -> Result<(), String> {
    let pty = windows::spawn(&program, &args, &env).map_err(|x| format!("could not start: {x}"))?;
    let (ticket, inbox) = register(provider);
    let mut codes = vec![];
    let mut seen = Seen::default();
    let result = tokio::select! {
        ran = drive_windows(&pty, &inbox, link_wait, &on, &mut seen, &mut codes) => ran,
        _ = stop.notified() => Err(CANCELLED.into()),
    };
    unregister(provider, ticket);
    pty.start_kill();
    let _ = pty.wait().await;
    result.map_err(|reason| scrub(&reason, &codes))
}

#[cfg(windows)]
async fn drive_windows(
    pty: &windows::Pty,
    inbox: &async_channel::Receiver<String>,
    link_wait: Duration,
    on: &impl Fn(PtyStep),
    seen: &mut Seen,
    codes: &mut Vec<String>,
) -> Result<(), String> {
    let started = tokio::time::Instant::now();
    let deadline = started + super::providers::LOGIN_CAP;
    let mut open = true;
    let status = loop {
        tokio::select! {
            chunk = pty.output.recv(), if open => match chunk {
                Ok(c) => seen.feed(&c, on),
                Err(_) => open = false,
            },
            sent = inbox.recv(), if seen.asked => {
                let Ok(sent) = sent else {
                    return Err(CANCELLED.into());
                };
                let line = format!("{sent}\r");
                codes.push(sent);
                pty.write_input(line.as_bytes())
                    .map_err(|_| "the sign-in ended before it took the code".to_string())?;
                seen.after_code();
                on(PtyStep::CodeSent);
            }
            status = pty.wait() => break status.map_err(|x| x.to_string())?,
            _ = tokio::time::sleep_until(deadline) => {
                return Err("the code expired before the sign-in finished".into());
            }
            _ = tokio::time::sleep_until(started + link_wait), if seen.link.is_none() && !seen.asked && codes.is_empty() => {
                return Err(if seen.last.is_empty() {
                    "it showed no sign-in link (it printed nothing); sign in from Terminal instead".to_string()
                } else {
                    format!("it showed no sign-in link; it said: {}", seen.last)
                });
            }
        }
    };
    while let Ok(Ok(c)) = tokio::time::timeout(Duration::from_millis(200), pty.output.recv()).await
    {
        seen.feed(&c, on);
    }
    if status.success {
        return Ok(());
    }
    Err(if seen.last.is_empty() {
        format!("the sign-in ended ({})", status.display)
    } else {
        seen.last.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_with_no_newline_and_colours_is_found() {
        let raw = "\u{1b}[2K\u{1b}[1mPaste code here if prompted >\u{1b}[0m ";
        assert!(wants_code(&strip_terminal(raw)));
        // Negative control: the sign-in link line alone is not a prompt.
        assert!(!wants_code(&strip_terminal(
            "Opening browser to sign in...\r\nIf the browser didn't open, visit: https://claude.ai/x\r\n"
        )));
    }

    #[test]
    fn terminal_wrappers_are_dropped_and_the_link_survives_a_hyperlink() {
        let raw = "visit: \u{1b}]8;;https://claude.ai/a?b=1\u{7}https://claude.ai/a?b=1\u{1b}]8;;\u{7}\r\n";
        assert_eq!(
            first_link(&strip_terminal(raw)).as_deref(),
            Some("https://claude.ai/a?b=1")
        );
    }

    #[test]
    fn a_scrubbed_message_holds_no_copy_of_the_code() {
        let codes = vec!["abc#123".to_string()];
        assert_eq!(
            scrub("invalid code abc#123 (abc#123)", &codes),
            "invalid code (the code) ((the code))"
        );
    }

    #[test]
    fn a_paste_is_one_token() {
        assert_eq!(clean_code("  AB\nCD \r\n"), "ABCD");
    }

    #[test]
    fn windows_command_line_quoting_handles_spaces_quotes_and_backslashes() {
        assert_eq!(windows_quote_arg("plain"), "plain");
        assert_eq!(windows_quote_arg("two words"), "\"two words\"");
        assert_eq!(windows_quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(windows_quote_arg("trail\\"), "trail\\");
        assert_eq!(windows_quote_arg("two words\\"), "\"two words\\\\\"");
        let chars: Vec<char> = windows_quote_arg("\\\"").chars().collect();
        assert_eq!(chars, vec!['"', '\\', '\\', '\\', '"', '"']);
    }

    #[test]
    fn windows_environment_block_removes_provider_homes_and_terminates_twice() {
        let block = windows_environment_block(&[
            ("CLAUDE_CONFIG_DIR".into(), "account".into()),
            ("ACCOUNT_VALUE".into(), "1".into()),
        ]);
        assert_eq!(block.last(), Some(&0));
        assert_eq!(block.get(block.len().saturating_sub(2)), Some(&0));
        let text = String::from_utf16_lossy(&block[..block.len().saturating_sub(2)]);
        assert!(text.contains("CLAUDE_CONFIG_DIR=account"));
        assert!(text.contains("ACCOUNT_VALUE=1"));
        let entries: Vec<&str> = text.split('\u{0}').collect();
        assert_eq!(
            entries
                .iter()
                .filter(|e| e.to_lowercase().starts_with("claude_config_dir="))
                .count(),
            1
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_conpty_round_trip_delivers_link_and_scrubs_failed_code() {
        let steps = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = steps.clone();
        let script = concat!(
            "Write-Host 'https://claude.ai/oauth/win-test'; ",
            "Write-Host 'Paste code here if prompted > ' -NoNewline; ",
            "$c = [Console]::ReadLine(); ",
            "if ($c -ne 'WINSECRET99') { Write-Host ('rejected code ' + $c); exit 2 }",
        );
        let args = vec!["-NoProfile".into(), "-Command".into(), script.into()];
        let stop = tokio::sync::Notify::new();
        let fut = run(
            "win-conpty-ok",
            std::path::PathBuf::from("powershell.exe"),
            args.clone(),
            seq_providers::EnvVars::from(vec![]),
            Duration::from_secs(10),
            &stop,
            move |step| {
                if let PtyStep::WantsCode(_) = &step {
                    let _ = submit_sign_in_code("win-conpty-ok", "  WINSECRET99 \n");
                }
                sink.lock().unwrap().push(step);
            },
        );
        let res = fut.await;
        assert_eq!(res, Ok(()));
        let recorded = steps.lock().unwrap().clone();
        assert!(recorded.contains(&PtyStep::Link("https://claude.ai/oauth/win-test".into())));
        assert!(recorded.contains(&PtyStep::WantsCode(
            "https://claude.ai/oauth/win-test".into()
        )));
        assert!(recorded.contains(&PtyStep::CodeSent));

        let err = run(
            "win-conpty-err",
            std::path::PathBuf::from("powershell.exe"),
            args,
            seq_providers::EnvVars::from(vec![]),
            Duration::from_secs(10),
            &tokio::sync::Notify::new(),
            |step| {
                if let PtyStep::WantsCode(_) = step {
                    let _ = submit_sign_in_code("win-conpty-err", "SECRETFAIL77");
                }
            },
        )
        .await
        .expect_err("wrong code must fail");
        assert!(
            !err.contains("SECRETFAIL77"),
            "error leaked pasted code: {err}"
        );
        assert!(
            err.contains("(the code)"),
            "error did not scrub code: {err}"
        );
    }
}
