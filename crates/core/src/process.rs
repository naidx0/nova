//! Process configuration shared by crates that launch helper commands.

/// Prevent a child process from opening a console window on Windows.
pub fn hide_console(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Whether process `pid` still runs on this computer. Unix: `kill(pid, 0)` succeeds or is refused for rights (it
/// exists); Windows: the process opens and has no exit code yet. A pid the system reused reads as running, so a
/// caller that settles work on "not running" errs on the side of leaving it alone.
pub fn pid_running(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        if pid <= 0 {
            return false;
        }
        // SAFETY: signal 0 only checks that the process exists and may be signalled.
        let r = unsafe { libc::kill(pid, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: the handle is closed before return; the exit code is written into a local.
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut code = 0u32;
            let live = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
            let _ = CloseHandle(h);
            live
        }
    }
}

/// Prevent a Tokio child process from opening a console window on Windows.
pub fn hide_console_tokio(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// What [`run_bounded`] saw.
#[derive(Debug, Default)]
pub struct BoundedOutput {
    /// Exit code; `None` when the command was stopped or ended by a signal.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Cut short: the deadline passed, or the caller stopped it ([`run_bounded_until`]).
    pub timed_out: bool,
    /// Output reached `max_out` and the command was stopped.
    pub truncated: bool,
}

impl BoundedOutput {
    pub fn success(&self) -> bool {
        self.code == Some(0) && !self.timed_out && !self.truncated
    }
}

/// How long [`run_bounded`] still reads a pipe held by a process outside the command's group once the group is gone.
pub const GONE_DRAIN: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether nothing is left of the process group led by `leader` (unix); elsewhere `false`, so the deadline rules.
fn group_gone(leader: &u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: killpg with signal 0 sends nothing; it only asks whether the group has a member.
        let r = unsafe { libc::killpg(*leader as libc::pid_t, 0) };
        r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = leader;
        false
    }
}

/// What [`run_bounded`]'s helper threads report: a pipe reached its end (`over` when it hit `max_out`), or the command
/// exited.
enum Seen {
    Pipe { over: bool },
    Exit,
}

/// A thread that blocks until the command exits and then says so, leaving it to be reaped by `try_wait`. `None` where
/// it cannot wait that way, and the caller checks every [`TICK`] instead.
fn exit_waiter(
    child: &dyn process_wrap::std::ChildWrapper,
    tx: std::sync::mpsc::Sender<Seen>,
) -> Option<std::thread::JoinHandle<()>> {
    #[cfg(unix)]
    {
        let pid = child.id() as libc::id_t;
        Some(std::thread::spawn(move || {
            loop {
                // SAFETY: waitid writes only into the local siginfo; WNOWAIT leaves the child unreaped, so its pid
                // stays its own until `try_wait`, which runs only after this send.
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                let r = unsafe {
                    libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT)
                };
                if r == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                    break;
                }
            }
            let _ = tx.send(Seen::Exit);
        }))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
        let handle = child.process_handle()?.try_clone_to_owned().ok()?;
        Some(std::thread::spawn(move || {
            // SAFETY: the handle is this thread's own duplicate, open until it returns.
            let _ = unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), INFINITE) };
            let _ = tx.send(Seen::Exit);
        }))
    }
}

/// How often [`run_bounded`] looks again while it cannot be told: the command exited but its group still holds a pipe.
const TICK: std::time::Duration = std::time::Duration::from_millis(10);

/// Run a command with no stdin, stopping it (and everything it started) at `timeout` or once either output stream
/// reaches `max_out` bytes. `Command::output` waits for ever on a hung command and keeps all of a huge output.
/// Once the command and its whole group have exited, a pipe still held from outside it is read for [`GONE_DRAIN`].
pub fn run_bounded(
    command: std::process::Command,
    timeout: std::time::Duration,
    max_out: usize,
) -> std::io::Result<BoundedOutput> {
    run_bounded_input(command, None, timeout, max_out)
}

/// [`run_bounded`], with `input` (when given) written to the command's stdin, which is then closed.
pub fn run_bounded_input(
    command: std::process::Command,
    input: Option<&[u8]>,
    timeout: std::time::Duration,
    max_out: usize,
) -> std::io::Result<BoundedOutput> {
    run(command, input, timeout, max_out, None, None)
}

/// [`run_bounded`], stopped with everything it started once `stop` is set, as at its deadline: a read whose asker is
/// gone leaves nothing running (on Windows a folder a command runs in cannot be deleted).
pub fn run_bounded_until(
    command: std::process::Command,
    timeout: std::time::Duration,
    max_out: usize,
    stop: &std::sync::atomic::AtomicBool,
) -> std::io::Result<BoundedOutput> {
    run(command, None, timeout, max_out, Some(stop), None)
}

/// Keep only the start of stdout but drain the rest to learn the command's exit status.
/// Stderr and the deadline still stop the command as in [`run_bounded`].
pub(crate) fn run_with_stdout_prefix(
    command: std::process::Command,
    timeout: std::time::Duration,
    prefix: usize,
    max_err: usize,
) -> std::io::Result<BoundedOutput> {
    run(command, None, timeout, max_err, None, Some(prefix))
}

tokio::task_local! {
    static CANCEL: tokio::sync::watch::Receiver<bool>;
}

/// Cancel all bounded commands in a synchronous operation, including the command in flight.
/// The scope ends before the blocking worker can be reused.
pub fn cancellable<T>(stop: tokio::sync::watch::Receiver<bool>, work: impl FnOnce() -> T) -> T {
    CANCEL.sync_scope(stop, work)
}

fn run(
    mut command: std::process::Command,
    input: Option<&[u8]>,
    timeout: std::time::Duration,
    max_out: usize,
    stop: Option<&std::sync::atomic::AtomicBool>,
    stdout_prefix: Option<usize>,
) -> std::io::Result<BoundedOutput> {
    use crate::sync::Mutex;
    use process_wrap::std::CommandWrap;
    use std::io::{Read, Write};
    use std::process::Stdio;
    use std::sync::Arc;
    let cancel = CANCEL.try_with(Clone::clone).ok();
    let stopped = || {
        stop.is_some_and(|s| s.load(std::sync::atomic::Ordering::SeqCst))
            || cancel.as_ref().is_some_and(|rx| *rx.borrow())
    };
    if stopped() {
        return Err(std::io::ErrorKind::Interrupted.into());
    }
    hide_console(&mut command);
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut wrap = CommandWrap::from(command);
    #[cfg(unix)]
    wrap.wrap(process_wrap::std::ProcessGroup::leader());
    #[cfg(windows)]
    {
        wrap.wrap(process_wrap::std::CreationFlags(
            windows::Win32::System::Threading::PROCESS_CREATION_FLAGS(0x0800_0000),
        ));
        wrap.wrap(process_wrap::std::JobObject);
    }
    let mut child = wrap.spawn()?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin().take()) {
        // On its own thread: a command that never reads would block the write, and the deadline must still hold.
        let bytes = bytes.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut readers = vec![];
    let mut sinks = vec![];
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout().take().map(|p| Box::new(p) as _),
        child.stderr().take().map(|p| Box::new(p) as _),
    ];
    for (pipe, prefix) in pipes.into_iter().zip([stdout_prefix, None]) {
        let sink = Arc::new(Mutex::new(Vec::new()));
        sinks.push(sink.clone());
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut over = false;
            if let Some(mut p) = pipe {
                let mut chunk = [0u8; 16 * 1024];
                while let Ok(n @ 1..) = p.read(&mut chunk) {
                    let mut s = sink.lock().unwrap_or_else(|e| e.into_inner());
                    let room = prefix.unwrap_or(max_out).saturating_sub(s.len());
                    s.extend_from_slice(&chunk[..n.min(room)]);
                    if n > room && prefix.is_none() {
                        over = true;
                        break;
                    }
                }
            }
            let _ = tx.send(Seen::Pipe { over });
        }));
    }
    let mut waiter = exit_waiter(child.as_ref(), tx.clone());
    let mut poll = waiter.is_none();
    let mut open = readers.len();
    let start = std::time::Instant::now();
    let mut out = BoundedOutput::default();
    let mut exited = false;
    let group = child.id();
    let mut gone_at: Option<std::time::Instant> = None;
    loop {
        if !exited && poll {
            if let Some(status) = child.try_wait()? {
                out.code = status.code();
                exited = true;
            }
        }
        // Descendants can keep a pipe open after the direct child exits. The deadline
        // applies until both readers finish, not just until the parent exits.
        if exited && open == 0 {
            break;
        }
        // Once nothing of the command's process group is left, whatever still holds a pipe is not
        // the command's: a process another thread started at that moment, which picked up the pipe
        // before it was marked close-on-exec (macOS has no pipe2), or a descendant that left the
        // group. Its output is read for a short while, and the command counts as finished.
        if exited && group_gone(&group) {
            let drained = gone_at.get_or_insert_with(std::time::Instant::now);
            if drained.elapsed() >= GONE_DRAIN {
                break;
            }
        }
        if out.truncated || stopped() || start.elapsed() >= timeout {
            out.timed_out = !out.truncated;
            let _ = child.start_kill();
            if !exited {
                // The waiter's waitid must not outlive the pid it names, so it ends before the reap.
                if let Some(w) = waiter.take() {
                    let _ = w.join();
                }
                let _ = child.wait();
            }
            break;
        }
        let mut wait = timeout.saturating_sub(start.elapsed());
        if let Some(drained) = gone_at {
            wait = wait.min(GONE_DRAIN.saturating_sub(drained.elapsed()));
        } else if exited || poll || stop.is_some() || cancel.is_some() {
            wait = wait.min(TICK);
        }
        match rx.recv_timeout(wait) {
            Ok(Seen::Pipe { over }) => {
                open -= 1;
                out.truncated |= over;
            }
            Ok(Seen::Exit) => match child.try_wait()? {
                Some(status) => {
                    out.code = status.code();
                    exited = true;
                }
                None => poll = true,
            },
            Err(_) => {}
        }
    }
    for r in readers {
        // A descendant that escaped the process group may still hold a pipe. Do not
        // let joining its reader defeat the deadline; the bounded buffer is shared.
        if r.is_finished() {
            let _ = r.join();
        }
    }
    out.truncated |= rx
        .try_iter()
        .any(|s| matches!(s, Seen::Pipe { over: true }));
    let take =
        |s: &Arc<Mutex<Vec<u8>>>| std::mem::take(&mut *s.lock().unwrap_or_else(|e| e.into_inner()));
    out.stdout = take(&sinks[0]);
    out.stderr = take(&sinks[1]);
    Ok(out)
}
