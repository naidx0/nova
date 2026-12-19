use crate::{SessionSpec, HOME_VARS};
#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::tokio::{CreationFlags, JobObject};
use sequence_core::sync::Mutex;
use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::watch;
#[cfg(windows)]
use windows::Win32::System::Threading::PROCESS_CREATION_FLAGS;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The most of a CLI's stderr kept: enough for the error it died on.
pub(crate) const TAIL_MAX: usize = 4096;

/// The end of what a CLI wrote to stderr (at most [`TAIL_MAX`] bytes), so a CLI that dies can say why: in a start
/// error and in the `Exit` event. Read from its own task, so a chatty CLI never blocks on a full pipe.
#[derive(Clone)]
pub(crate) struct StderrTail {
    buf: Arc<Mutex<VecDeque<u8>>>,
    closed: watch::Receiver<bool>,
}

impl StderrTail {
    /// The text so far, trimmed (lossy UTF-8; a character cut at the front is dropped).
    pub(crate) fn text(&self) -> String {
        let b = self.buf.lock().unwrap();
        let bytes: Vec<u8> = b.iter().copied().skip_while(|c| c & 0xC0 == 0x80).collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    /// The text once the CLI has closed stderr, waiting at most `wait` for it (a process it started may hold it open).
    pub(crate) async fn settled(&self, wait: Duration) -> String {
        let mut closed = self.closed.clone();
        let _ = tokio::time::timeout(wait, closed.wait_for(|c| *c)).await;
        self.text()
    }
}

/// Append `chunk` and keep only the last [`TAIL_MAX`] bytes.
fn keep(buf: &mut VecDeque<u8>, chunk: &[u8]) {
    buf.extend(chunk);
    let over = buf.len().saturating_sub(TAIL_MAX);
    buf.drain(..over);
}

/// Read `stderr` to its end on a task of its own, keeping its tail.
fn tail(mut stderr: tokio::process::ChildStderr) -> StderrTail {
    let (done, closed) = watch::channel(false);
    let buf: Arc<Mutex<VecDeque<u8>>> = Arc::default();
    let b = buf.clone();
    tokio::spawn(async move {
        let mut chunk = [0u8; 1024];
        while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
            keep(&mut b.lock().unwrap(), &chunk[..n]);
        }
        let _ = done.send(true);
    });
    StderrTail { buf, closed }
}

/// Register a nonblocking process-death probe on the slot in `spec`, when the caller supplied one. The probe treats a
/// busy child lock as alive: prompt/close code may hold it briefly, and only a positive `try_wait` reaps a slot.
pub(crate) fn watch_dead(
    spec: &SessionSpec,
    child: &Arc<tokio::sync::Mutex<Box<dyn ChildWrapper>>>,
) {
    let Some(slot) = spec
        .keepalive
        .iter()
        .find_map(|k| (**k).downcast_ref::<sequence_core::agent_slots::Slot>())
    else {
        return;
    };
    let weak = Arc::downgrade(child);
    slot.watch_dead(Box::new(move || {
        let Some(child) = weak.upgrade() else {
            return true;
        };
        let dead = match child.try_lock() {
            Ok(mut child) => matches!(child.try_wait(), Ok(Some(_))),
            Err(_) => false,
        };
        dead
    }));
}

/// [`spawn`], with stderr read into a [`StderrTail`] instead of discarded.
pub(crate) fn spawn_tailed(
    spec: &SessionSpec,
    transport_args: &[String],
) -> std::io::Result<(Box<dyn ChildWrapper>, StderrTail)> {
    let mut child = spawn_with(spec, transport_args, Stdio::piped())?;
    let stderr = child
        .stderr()
        .take()
        .ok_or_else(|| std::io::Error::other("no stderr pipe"))?;
    Ok((child, tail(stderr)))
}

/// Spawn with piped stdin and stdout (stderr discarded), the account env applied explicitly, and kill-on-drop.
pub(crate) fn spawn(
    spec: &SessionSpec,
    transport_args: &[String],
) -> std::io::Result<Box<dyn ChildWrapper>> {
    spawn_with(spec, transport_args, Stdio::null())
}

/// Drop Windows' `\\?\` verbatim prefix (`\\?\C:\...` -> `C:\...`, `\\?\UNC\s\h` -> `\\s\h`)
/// so spawned CLIs, `.cmd` shims, wire `cwd` fields, and Claude's project slug see the plain folder.
pub(crate) fn plain_path(p: &std::path::Path) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(unc) => std::path::PathBuf::from(format!(r"\\{unc}")),
            None => std::path::PathBuf::from(rest),
        },
        None => p.to_path_buf(),
    }
}

/// A friend's run inherits only what a process needs to start and find its home ([`FRIEND_ENV`]), never the person's
/// tokens, proxies or the agent's own switches from the app's environment; the account's sign-in variables are added
/// after. Auto-memory is off whatever the app was started with (its folder is the run's own anyway). `FAKE_*` are the
/// repo's fake agents' knobs (tests/fixtures/fake-bins), which no real CLI reads.
fn keep_friend_env(cmd: &mut tokio::process::Command) {
    cmd.env_clear();
    for (k, v) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| {
            k.starts_with("FAKE_") || FRIEND_ENV.iter().any(|f| f.eq_ignore_ascii_case(k))
        }) {
            cmd.env(k, v);
        }
    }
    cmd.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
}

/// The app's environment a friend's run keeps: what a process, a Windows `.cmd` launcher and a shell need to start, and
/// nothing that names a person's token, proxy or agent switch.
const FRIEND_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "TERM",
    "TZ",
    "XDG_RUNTIME_DIR",
    "__CF_USER_TEXT_ENCODING",
    "USERNAME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
];

fn spawn_with(
    spec: &SessionSpec,
    transport_args: &[String],
    stderr: Stdio,
) -> std::io::Result<Box<dyn ChildWrapper>> {
    let cwd = plain_path(&spec.cwd);
    // The person's launch arguments are their own agent's: a friend's run starts without them, so a saved approval
    // flag never switches its asks off.
    let launch_args: &[String] = if spec.asks { &[] } else { &spec.launch_args };
    let mut c = CommandWrap::with_new(
        sequence_core::detect::resolve_program(&spec.program, &spec.account.env),
        |cmd| {
            // A speed ask is the driver's to send its own way, never an argument ([`crate::SPEED_MARK`]).
            let args = spec
                .args
                .iter()
                .filter(|a| !a.starts_with(crate::SPEED_MARK));
            cmd.args(transport_args)
                .args(args)
                .args(launch_args)
                .current_dir(&cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(stderr);
            if spec.asks {
                keep_friend_env(cmd);
            }
            for v in HOME_VARS {
                cmd.env_remove(v);
            }
            // A caller's ambient or account-configured harness credential must never reach the
            // provider process (and then all of its arbitrary connector/shell children).
            cmd.env_remove("SEQ_RUN_TOKEN");
            cmd.env_remove("CLAUDE_CODE_ENTRYPOINT");
            for (k, v) in &spec.account.env {
                if !crate::is_run_token_key(k)
                    && (k != "CLAUDE_CODE_ENTRYPOINT" || spec.account.provider == "claude")
                {
                    cmd.env(k, v);
                }
            }
        },
    );
    #[cfg(unix)]
    c.wrap(ProcessGroup::leader());
    #[cfg(windows)]
    {
        c.wrap(CreationFlags(PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW)));
        c.wrap(JobObject);
    }
    c.wrap(KillOnDrop);
    #[cfg(unix)]
    return c
        .spawn()
        .map(|ch| Box::new(GroupKillOnDrop(Some(ch))) as Box<dyn ChildWrapper>);
    #[cfg(windows)]
    c.spawn()
}

/// Unix: dropping the child kills its whole process group, as closing the job object does on Windows.
/// KillOnDrop alone only kills the CLI itself, so a tool process it started lived on after a session was dropped.
#[cfg(unix)]
#[derive(Debug)]
struct GroupKillOnDrop(Option<Box<dyn ChildWrapper>>);

#[cfg(unix)]
impl ChildWrapper for GroupKillOnDrop {
    fn inner(&self) -> &dyn ChildWrapper {
        self.0.as_deref().expect("child present until into_inner")
    }
    fn inner_mut(&mut self) -> &mut dyn ChildWrapper {
        self.0
            .as_deref_mut()
            .expect("child present until into_inner")
    }
    fn into_inner(mut self: Box<Self>) -> Box<dyn ChildWrapper> {
        self.0.take().expect("child present until into_inner")
    }
}

#[cfg(unix)]
impl Drop for GroupKillOnDrop {
    fn drop(&mut self) {
        if let Some(c) = self.0.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                let _ = c.start_kill();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tail keeps the last [`TAIL_MAX`] bytes of a long stderr, and a character its cut splits is dropped, not shown
    /// as garbage.
    #[test]
    fn the_tail_keeps_the_last_bytes_and_whole_characters() {
        let mut buf = VecDeque::new();
        keep(&mut buf, "\u{e9}".repeat(TAIL_MAX).as_bytes());
        keep(&mut buf, b"x");
        keep(&mut buf, b"\nError: unknown variant\n");
        assert_eq!(buf.len(), TAIL_MAX);
        let (_, closed) = watch::channel(false);
        let t = StderrTail {
            buf: Arc::new(Mutex::new(buf)),
            closed,
        };
        let text = t.text();
        assert!(text.ends_with("x\nError: unknown variant"), "{text:?}");
        assert!(text.starts_with('\u{e9}'), "{text:?}");
        assert!(!text.contains('\u{fffd}'), "{text:?}");
        // Control: a short stderr is kept whole.
        let mut short = VecDeque::new();
        keep(&mut short, b"boom\n");
        assert_eq!(short.len(), 5);
    }
}
