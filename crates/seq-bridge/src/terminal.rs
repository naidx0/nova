//! One host worker serializes PTY operations. Each request reserves its own window's reply slot.
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use seq_shell::{e, Api, R};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};
use tokio::sync::mpsc::Sender;

struct Session {
    root: std::path::PathBuf,
    thread: Option<i64>,
    owner: Sender<Value>,
    device: Option<crate::phone::Session>,
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    input: mpsc::SyncSender<String>,
    /// Closed last: whatever the shell started and the pseudoconsole closing did not end, detached or not, ends here.
    #[cfg(windows)]
    _job: job::Job,
}

/// Windows: the shell and everything it starts in a job that ends them all when its handle closes, when the terminal
/// closes or the bridge exits, however it exits.
#[cfg(windows)]
pub(crate) mod job {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);

    // The handle is only passed to the job functions, which any thread may call.
    unsafe impl Send for Job {}

    impl Job {
        /// A kill-on-close job holding `process`. The shell is put in it as it starts, before it reads a keystroke,
        /// so everything it starts is inside.
        pub fn holding(process: std::os::windows::io::RawHandle) -> windows::core::Result<Job> {
            let job = Job(unsafe { CreateJobObjectW(None, None)? });
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as _,
                    std::mem::size_of_val(&info) as u32,
                )?;
                AssignProcessToJobObject(job.0, HANDLE(process))?;
            }
            Ok(job)
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn size(p: &Value) -> R<PtySize> {
    let dim = |name: &str| {
        p[name]
            .as_u64()
            .filter(|n| (1..=1000).contains(n))
            .map(|n| n as u16)
            .ok_or("Invalid terminal size")
    };
    Ok(PtySize {
        rows: dim("rows")?,
        cols: dim("cols")?,
        ..Default::default()
    })
}

pub(crate) fn stream(mut reader: impl Read, id: &str, tx: Sender<Value>) {
    let event = |topic: &str, data: &str| {
        tx.blocking_send(json!({
        "jsonrpc":"2.0","method":"event","params":{"topic":topic,"payload":{"id":id,"data":data}}
    })).is_ok()
    };
    let mut buf = [0; 16384];
    let mut carry = 0;
    loop {
        let n = match reader.read(&mut buf[carry..]) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(n) => n,
            Err(_) => 0,
        };
        let end = carry + n;
        // An incomplete UTF-8 sequence can span consecutive PTY reads.
        let mut used = end;
        if n > 0 {
            let mut at = end.saturating_sub(4);
            while at < end && buf[at] & 0xc0 == 0x80 {
                at += 1;
            }
            if let Err(err) = std::str::from_utf8(&buf[at..end]) {
                if err.error_len().is_none() {
                    used = at + err.valid_up_to();
                }
            }
        }
        if used > 0 {
            let text = String::from_utf8_lossy(&buf[..used]);
            // A guest of the thread this terminal runs in may watch its output (`session.terminal.*`), never type in it.
            seq_shell::peers::session_bench::terminal_output(id, &text);
            if !event("terminal://data", &text) {
                seq_shell::peers::session_bench::terminal_closed(id);
                return;
            }
        }
        if n == 0 {
            break;
        }
        buf.copy_within(used..end, 0);
        carry = end - used;
    }
    seq_shell::peers::session_bench::terminal_closed(id);
    event("terminal://exit", "");
}

fn open(
    sessions: &mut HashMap<String, Session>,
    api: &Api,
    p: &Value,
    id: String,
    tx: Sender<Value>,
    owner: &Sender<Value>,
    device: Option<crate::phone::Session>,
) -> R<Value> {
    let (root, _) = crate::files::command_scope(api, p)?;
    if !root.is_absolute() || !root.is_dir() {
        return Err("Project folder unavailable".into());
    }
    let size = size(p)?;
    let thread = p["thread"]
        .as_str()
        .map(str::parse)
        .transpose()
        .map_err(e)?;
    if device.is_none() && p["resume"] == true {
        if let Some((existing, session)) = sessions.iter_mut().find(|(_, s)| {
            s.device.is_none() && s.owner.is_closed() && s.thread == thread && s.root == root
        }) {
            session.master.resize(size).map_err(e)?;
            session.owner = owner.clone();
            return Ok(json!(existing));
        }
    }
    if sessions.len() >= 16
        || device.as_ref().is_some_and(|d| {
            sessions.len() >= 12
                || sessions
                    .values()
                    .filter_map(|s| s.device.as_ref())
                    .filter(|other| d.same_device(other))
                    .count()
                    >= 3
        })
    {
        return Err("Too many terminals".into());
    }
    if let Some(thread) = thread {
        seq_shell::peers::session_bench::terminal_opened(thread, &id);
    }
    // Device shells have no local resume. Their output cannot consume the shared event queue.
    let tx = if device.is_some() { owner.clone() } else { tx };
    let mut session = spawn(&root, size, id.clone(), tx, device)
        .inspect_err(|_| seq_shell::peers::session_bench::terminal_closed(&id))?;
    session.thread = thread;
    session.owner = owner.clone();
    sessions.insert(id, session);
    Ok(Value::Null)
}

/// The person's shell in `root` under a pseudoterminal of `size`, its output streamed as `id`'s events.
fn spawn(
    root: &std::path::Path,
    size: PtySize,
    id: String,
    tx: Sender<Value>,
    device: Option<crate::phone::Session>,
) -> R<Session> {
    let pair = native_pty_system().openpty(size).map_err(e)?;
    let reader = pair.master.try_clone_reader().map_err(e)?;
    let mut writer = pair.master.take_writer().map_err(e)?;
    #[cfg(windows)]
    let mut cmd = {
        let mut c =
            CommandBuilder::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()));
        c.arg("/d");
        c
    };
    #[cfg(unix)]
    let mut cmd =
        CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    cmd.cwd(root);
    cmd.env("TERM", "xterm-256color");
    let child = pair.slave.spawn_command(cmd).map_err(e)?;
    #[cfg(windows)]
    let (child, job) = {
        let mut child = child;
        match child.as_raw_handle().map(job::Job::holding) {
            Some(Ok(job)) => (child, job),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Terminal could not be contained".into());
            }
        }
    };
    drop(pair.slave);
    let (input, rx) = mpsc::sync_channel::<String>(32);
    let session = Session {
        root: root.to_owned(),
        thread: None,
        owner: tx.clone(),
        device: device.clone(),
        child,
        master: pair.master,
        input,
        #[cfg(windows)]
        _job: job,
    };
    thread::Builder::new()
        .spawn(move || stream(reader, &id, tx))
        .map_err(e)?;
    thread::Builder::new()
        .spawn(move || {
            for data in rx {
                if device.as_ref().is_some_and(|d| d.ended()) {
                    break;
                }
                if writer
                    .write_all(data.as_bytes())
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        })
        .map_err(e)?;
    Ok(session)
}

fn dispatch(
    sessions: &mut HashMap<String, Session>,
    api: &Api,
    method: &str,
    p: &Value,
    tx: &Sender<Value>,
    owner: &Sender<Value>,
    device: Option<crate::phone::Session>,
) -> R<Value> {
    let id = p["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 80)
        .ok_or("Invalid terminal id")?;
    if method != "terminal.open" {
        if let Some(session) = sessions.get_mut(id) {
            if !session.owner.same_channel(owner)
                && (device.is_some() || session.device.is_some() || !session.owner.is_closed())
            {
                return Err("Terminal belongs to another window".into());
            }
            session.owner = owner.clone();
        }
    }
    match method {
        "terminal.open" => {
            if sessions.contains_key(id) {
                return Err("Terminal already open".into());
            }
            return open(sessions, api, p, id.into(), tx.clone(), owner, device);
        }
        "terminal.close" => {
            sessions.remove(id);
        }
        "terminal.resize" => sessions
            .get(id)
            .ok_or("Terminal closed")?
            .master
            .resize(size(p)?)
            .map_err(e)?,
        "terminal.write" => {
            let data = p["data"]
                .as_str()
                .filter(|d| d.len() <= 262144)
                .ok_or("Invalid terminal input")?;
            let session = sessions.get(id).ok_or("Terminal closed")?;
            if let Some(thread) = session.thread {
                let (current, _) = seq_shell::peers::thread_files::command_folder(api, thread)?;
                if current != session.root {
                    return Err("Project folder changed. Open a new terminal.".into());
                }
            }
            session
                .input
                .try_send(data.into())
                .map_err(|_| "Terminal busy or closed")?;
        }
        _ => return Err("Unknown terminal method".into()),
    }
    Ok(Value::Null)
}

type Request = (
    u64,
    String,
    Value,
    Sender<Value>,
    Option<crate::phone::Session>,
    tokio::sync::mpsc::OwnedPermit<Value>,
    Option<tokio::sync::OwnedSemaphorePermit>,
);

type Queue = mpsc::SyncSender<Option<Request>>;

/// Wake an idle worker on revocation. A full queue already wakes it.
pub struct Wake(std::sync::Weak<Queue>);

impl Wake {
    pub fn wake(&self) {
        if let Some(queue) = self.0.upgrade() {
            let _ = queue.try_send(None);
        }
    }
}

pub struct Terminals {
    requests: Option<Arc<Queue>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Terminals {
    pub fn start(api: Arc<Api>, tx: Sender<Value>) -> R<Self> {
        let (requests, rx) = mpsc::sync_channel::<Option<Request>>(64);
        let worker = thread::Builder::new()
            .spawn(move || {
                let mut sessions = HashMap::<String, Session>::new();
                while !tx.is_closed() {
                    let request = if sessions.is_empty() {
                        match rx.recv() {
                            Ok(r) => r,
                            Err(_) => break,
                        }
                    } else {
                        match rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(r) => r,
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(_) => break,
                        }
                    };
                    sessions.retain(|_, s| {
                        !s.device.as_ref().is_some_and(|d| d.ended())
                            && matches!(s.child.try_wait(), Ok(None))
                    });
                    if let Some((id, method, p, owner, device, reply, _slot)) = request {
                        // A computer removed while its keystrokes waited here types nothing more.
                        let result = if device.as_ref().is_some_and(|d| d.ended()) {
                            Err(crate::phone::ELSEWHERE.into())
                        } else {
                            dispatch(&mut sessions, &api, &method, &p, &tx, &owner, device)
                        };
                        reply.send(crate::response(id, result));
                    }
                }
            })
            .map_err(e)?;
        Ok(Self {
            requests: Some(Arc::new(requests)),
            worker: Some(worker),
        })
    }
    /// `device` is the paired one that asks, none for a window of this computer.
    pub fn submit(
        &self,
        id: u64,
        method: String,
        params: Value,
        tx: Sender<Value>,
        device: Option<crate::phone::Session>,
    ) -> R<()> {
        let reply = tx
            .clone()
            .try_reserve_owned()
            .map_err(|_| "Window busy or closed")?;
        let queue = self.requests.as_ref().ok_or("Terminal closed")?;
        if let Some(d) = &device {
            d.terminals.get_or_init(|| Wake(Arc::downgrade(queue)));
        }
        let slot = device.as_ref().map(|d| d.terminal_call()).transpose()?;
        queue
            .try_send(Some((id, method, params, tx, device, reply, slot)))
            .map_err(|_| "Terminal busy or closed".into())
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    #[test]
    fn device_queue_leaves_room_for_local_input() {
        let (send, receive) = mpsc::sync_channel(64);
        let terminals = Terminals {
            requests: Some(Arc::new(send)),
            worker: None,
        };
        let (tx, _rx) = tokio::sync::mpsc::channel(100);
        let device = crate::phone::Session::default();
        let submit =
            |who| terminals.submit(1, "terminal.write".into(), Value::Null, tx.clone(), who);
        for _ in 0..8 {
            submit(Some(device.clone())).unwrap();
        }
        assert!(submit(Some(device.clone())).is_err());
        submit(None).unwrap();
        submit(Some(crate::phone::Session::default())).unwrap();
        drop(receive.recv().unwrap());
        submit(Some(device)).unwrap();
    }
}

/// Real processes: a terminal's shell starts a command that starts a detached grandchild (no console, like a dev server
/// that daemonizes), then the terminal closes. Nothing it started may outlive it.
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::time::Instant;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    const DIR_VAR: &str = "SEQ_BRIDGE_PTY_DIR";
    const ROLE_VAR: &str = "SEQ_BRIDGE_PTY_ROLE";
    const SLEEPER: &str = "terminal::tests::sleeper";
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Not a test of its own: the processes the real test starts from its terminal. Without the variables it does
    /// nothing.
    #[test]
    fn sleeper() {
        let (Some(dir), Ok(role)) = (std::env::var_os(DIR_VAR), std::env::var(ROLE_VAR)) else {
            return;
        };
        let dir = PathBuf::from(dir);
        if role == "fg" {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.args([SLEEPER, "--exact", "--nocapture"])
                .env(ROLE_VAR, "detached")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
            // Never waited for: this is the orphan under test, and Windows keeps no zombies.
            #[allow(clippy::zombie_processes)]
            let _detached = cmd.spawn().unwrap();
        }
        let tmp = dir.join(format!("{role}.tmp"));
        std::fs::write(&tmp, std::process::id().to_string()).unwrap();
        std::fs::rename(&tmp, dir.join(format!("{role}.pid"))).unwrap();
        // wait: it must outlive the teardown under test; 60 s bounds a leak if every cleanup fails.
        thread::sleep(Duration::from_secs(60));
    }

    /// The processes the test started, ended on drop whatever the test's outcome.
    struct Held(Vec<(&'static str, HANDLE)>);

    impl Drop for Held {
        fn drop(&mut self) {
            for (_, h) in self.0.drain(..) {
                unsafe {
                    let _ = TerminateProcess(h, 1);
                    let _ = CloseHandle(h);
                }
            }
        }
    }

    #[test]
    fn closing_a_terminal_ends_its_detached_grandchild() {
        let dir = std::env::temp_dir().join(format!("seq-bridge-pty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Value>(64);
        let size = PtySize {
            rows: 25,
            cols: 80,
            ..Default::default()
        };
        let session = spawn(&dir, size, "t".into(), tx, None).unwrap();
        // The pseudoconsole inherits the cursor: it asks where it is (ESC[6n) and waits, as the app's terminal answers.
        let answer = session.input.clone();
        thread::spawn(move || {
            while let Some(v) = rx.blocking_recv() {
                if v["params"]["payload"]["data"]
                    .as_str()
                    .is_some_and(|d| d.contains("\x1b[6n"))
                {
                    let _ = answer.try_send("\x1b[1;1R".into());
                }
            }
        });
        let exe = std::env::current_exe().unwrap();
        let line = format!(
            "set \"{DIR_VAR}={}\"&set \"{ROLE_VAR}=fg\"&\"{}\" {SLEEPER} --exact --nocapture\r",
            dir.display(),
            exe.display()
        );
        session.input.send(line).unwrap();

        let mut held = Held(vec![]);
        let deadline = Instant::now() + Duration::from_secs(30);
        for role in ["fg", "detached"] {
            let pid = loop {
                if let Ok(text) = std::fs::read_to_string(dir.join(format!("{role}.pid"))) {
                    break text.trim().parse::<u32>().unwrap();
                }
                assert!(Instant::now() < deadline, "{role} never started");
                thread::sleep(Duration::from_millis(50));
            };
            let access =
                PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
            let h = unsafe { OpenProcess(access, false, pid) }.unwrap_or_else(|err| {
                panic!("{role} ({pid}) ended before the terminal closed: {err}")
            });
            held.0.push((role, h));
        }

        drop(session);
        let deadline = Instant::now() + Duration::from_secs(5);
        let left: Vec<&str> = held
            .0
            .iter()
            .filter(|(_, h)| {
                let ms = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                unsafe { WaitForSingleObject(*h, ms) != WAIT_OBJECT_0 }
            })
            .map(|(role, _)| *role)
            .collect();
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(left.is_empty(), "outlived their terminal: {left:?}");
    }
}
