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

/// Run a command with no stdin, stopping it (and everything it started) at `timeout` or once either output stream
/// reaches `max_out` bytes. `Command::output` waits for ever on a hung command and keeps all of a huge output.
/// Once the command and its whole group have exited, a pipe still held from outside it is read for [`GONE_DRAIN`].
pub fn run_bounded(
    mut command: std::process::Command,
    timeout: std::time::Duration,
    max_out: usize,
) -> std::io::Result<BoundedOutput> {
    use crate::sync::Mutex;
    use process_wrap::std::CommandWrap;
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    hide_console(&mut command);
    command
        .stdin(Stdio::null())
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
    let over = Arc::new(AtomicBool::new(false));
    let mut readers = vec![];
    let mut sinks = vec![];
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout().take().map(|p| Box::new(p) as _),
        child.stderr().take().map(|p| Box::new(p) as _),
    ];
    for pipe in pipes {
        let sink = Arc::new(Mutex::new(Vec::new()));
        sinks.push(sink.clone());
        let over = over.clone();
        readers.push(std::thread::spawn(move || {
            let Some(mut p) = pipe else { return };
            let mut chunk = [0u8; 16 * 1024];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        let mut s = sink.lock().unwrap_or_else(|e| e.into_inner());
                        let room = max_out.saturating_sub(s.len());
                        s.extend_from_slice(&chunk[..n.min(room)]);
                        if n > room {
                            over.store(true, Ordering::SeqCst);
                            return;
                        }
                    }
                }
            }
        }));
    }
    let start = std::time::Instant::now();
    let mut out = BoundedOutput::default();
    let mut exited = false;
    let group = child.id();
    let mut gone_at: Option<std::time::Instant> = None;
    loop {
        if !exited {
            if let Some(status) = child.try_wait()? {
                out.code = status.code();
                exited = true;
            }
        }
        // Descendants can keep a pipe open after the direct child exits. The deadline
        // applies until both readers finish, not just until the parent exits.
        if exited && readers.iter().all(|r| r.is_finished()) {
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
        if over.load(Ordering::SeqCst) {
            out.truncated = true;
        }
        if out.truncated || start.elapsed() >= timeout {
            out.timed_out = !out.truncated;
            let _ = child.start_kill();
            if !exited {
                let _ = child.wait();
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for r in readers {
        // A descendant that escaped the process group may still hold a pipe. Do not
        // let joining its reader defeat the deadline; the bounded buffer is shared.
        if r.is_finished() {
            let _ = r.join();
        }
    }
    out.truncated |= over.load(Ordering::SeqCst);
    let take =
        |s: &Arc<Mutex<Vec<u8>>>| std::mem::take(&mut *s.lock().unwrap_or_else(|e| e.into_inner()));
    out.stdout = take(&sinks[0]);
    out.stderr = take(&sinks[1]);
    Ok(out)
}
