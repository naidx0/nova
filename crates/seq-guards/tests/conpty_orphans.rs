//! Real processes, not a source scan: what a terminal's teardown leaves behind on Windows (docs/formal/BridgeSession.tla,
//! "Reap"). A shell runs under a real pseudoconsole the way crates/seq-bridge/src/terminal.rs starts one (cmd.exe /d via
//! CreatePseudoConsole), with three descendants, each this test binary running `sleeper`:
//!   fg        the command the shell waits on, attached to the pseudoconsole
//!   bg        `start /b`, attached to the pseudoconsole, the shell does not wait
//!   detached  started by fg with DETACHED_PROCESS: no console at all, like a dev server that daemonizes
//! Teardown is Session::drop's order: kill the shell, wait for it, close the pseudoconsole.
//! No dependency: seq-guards builds without one, so this calls kernel32 directly.
#![cfg(windows)]

use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Handle = *mut c_void;

#[repr(C)]
struct Coord {
    x: i16,
    y: i16,
}

#[repr(C)]
struct StartupInfoEx {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    geometry: [u32; 7],
    flags: u32,
    show_window: u16,
    reserved2_len: u16,
    reserved2: *mut u8,
    std_input: Handle,
    std_output: Handle,
    std_error: Handle,
    attributes: *mut c_void,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    pid: u32,
    tid: u32,
}

#[repr(C)]
struct JobLimits {
    per_process_user_time: i64,
    per_job_user_time: i64,
    limit_flags: u32,
    min_working_set: usize,
    max_working_set: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
    io: [u64; 6],
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreatePipe(read: *mut Handle, write: *mut Handle, attrs: *mut c_void, size: u32) -> i32;
    fn CreatePseudoConsole(
        size: Coord,
        input: Handle,
        output: Handle,
        flags: u32,
        pc: *mut Handle,
    ) -> i32;
    fn ClosePseudoConsole(pc: Handle);
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        count: u32,
        flags: u32,
        size: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *mut c_void,
        size: usize,
        previous: *mut c_void,
        returned: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        app: *const u16,
        cmdline: *mut u16,
        process_attrs: *mut c_void,
        thread_attrs: *mut c_void,
        inherit: i32,
        flags: u32,
        env: *mut c_void,
        cwd: *const u16,
        startup: *mut StartupInfoEx,
        info: *mut ProcessInformation,
    ) -> i32;
    fn ResumeThread(thread: Handle) -> u32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn ReadFile(
        file: Handle,
        buf: *mut u8,
        len: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CreateJobObjectW(attrs: *mut c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: u32, info: *mut c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
}

const PSEUDOCONSOLE: usize = 0x0002_0016;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
const CREATE_SUSPENDED: u32 = 0x4;
const DETACHED_PROCESS: u32 = 0x8;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const PROCESS_TERMINATE: u32 = 0x1;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const WAIT_OBJECT_0: u32 = 0;
const INFINITE: u32 = u32::MAX;
const JOB_EXTENDED_LIMITS: u32 = 9;
const KILL_ON_JOB_CLOSE: u32 = 0x2000;

const DIR_VAR: &str = "SEQ_GUARDS_CONPTY_DIR";
const ROLE_VAR: &str = "SEQ_GUARDS_CONPTY_ROLE";
const ROLES: [&str; 3] = ["fg", "bg", "detached"];
const SLEEPER: &str = "conpty_orphans::sleeper";

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Not a test of its own: the descendant the real tests start. Without the variables it does nothing.
#[test]
fn sleeper() {
    let (Some(dir), Ok(role)) = (std::env::var_os(DIR_VAR), std::env::var(ROLE_VAR)) else {
        return;
    };
    let dir = PathBuf::from(dir);
    if role == "fg" {
        // The daemon-like grandchild: no console, so the pseudoconsole closing tells it nothing.
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([SLEEPER, "--exact", "--nocapture"])
            .env(ROLE_VAR, "detached")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        std::os::windows::process::CommandExt::creation_flags(
            &mut cmd,
            DETACHED_PROCESS | CREATE_NO_WINDOW,
        );
        // Deliberately never waited for: this is the orphan under test, and Windows keeps no zombies.
        #[allow(clippy::zombie_processes)]
        let _detached = cmd.spawn().unwrap();
    }
    let tmp = dir.join(format!("{role}.tmp"));
    std::fs::write(&tmp, std::process::id().to_string()).unwrap();
    std::fs::rename(&tmp, dir.join(format!("{role}.pid"))).unwrap();
    // wait: a real descendant must outlive the teardown under test; 60 s bounds a leak if every cleanup fails.
    std::thread::sleep(Duration::from_secs(60));
}

/// A shell under a pseudoconsole, its descendants, and the job when one is asked for. Dropping it kills
/// everything it still holds, so a failed assertion leaves nothing running.
struct Terminal {
    pc: Handle,
    shell: Handle,
    job: Handle,
    input: Handle,
    drain: Option<std::thread::JoinHandle<()>>,
    descendants: Vec<(&'static str, Handle)>,
    dir: PathBuf,
}

struct SendHandle(Handle);
unsafe impl Send for SendHandle {}

impl Terminal {
    fn start(dir: &Path, job: bool) -> Terminal {
        unsafe {
            let (mut in_read, mut in_write, mut out_read, mut out_write) = (
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert!(CreatePipe(&mut in_read, &mut in_write, std::ptr::null_mut(), 0) != 0);
            assert!(CreatePipe(&mut out_read, &mut out_write, std::ptr::null_mut(), 0) != 0);
            let mut pc = std::ptr::null_mut();
            let hr = CreatePseudoConsole(Coord { x: 80, y: 25 }, in_read, out_write, 0, &mut pc);
            assert_eq!(hr, 0, "CreatePseudoConsole");
            CloseHandle(in_read);
            CloseHandle(out_write);
            // The pseudoconsole writes to its output pipe; someone must read it or the shell blocks.
            let out = SendHandle(out_read);
            let drain = std::thread::spawn(move || {
                let out = out;
                let mut buf = [0u8; 4096];
                let mut n = 0u32;
                while ReadFile(
                    out.0,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut n,
                    std::ptr::null_mut(),
                ) != 0
                    && n > 0
                {}
                CloseHandle(out.0);
            });

            let mut size = 0usize;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            let mut list = vec![0u8; size];
            let list = list.as_mut_ptr().cast::<c_void>();
            assert!(InitializeProcThreadAttributeList(list, 1, 0, &mut size) != 0);
            assert!(
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PSEUDOCONSOLE,
                    pc,
                    size_of::<Handle>(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ) != 0
            );
            let mut startup: StartupInfoEx = std::mem::zeroed();
            startup.cb = size_of::<StartupInfoEx>() as u32;
            startup.attributes = list;

            let exe = std::env::current_exe().unwrap();
            let exe = exe.display();
            let run = format!("\"{exe}\" {SLEEPER} --exact --nocapture");
            let comspec = std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into());
            let line = format!(
                "\"{}\" /d /s /c \"set \"{DIR_VAR}={}\"&set \"{ROLE_VAR}=bg\"&start \"\" /b {run}&set \"{ROLE_VAR}=fg\"&{run}\"",
                comspec.to_string_lossy(),
                dir.display()
            );
            let mut line = wide(OsStr::new(&line));
            let mut info: ProcessInformation = std::mem::zeroed();
            let flags = EXTENDED_STARTUPINFO_PRESENT | if job { CREATE_SUSPENDED } else { 0 };
            let ok = CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                flags,
                std::ptr::null_mut(),
                std::ptr::null(),
                &mut startup,
                &mut info,
            );
            DeleteProcThreadAttributeList(list);
            assert!(
                ok != 0,
                "CreateProcessW: {}",
                std::io::Error::last_os_error()
            );

            let mut handle = std::ptr::null_mut();
            if job {
                handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                assert!(!handle.is_null());
                let mut limits: JobLimits = std::mem::zeroed();
                limits.limit_flags = KILL_ON_JOB_CLOSE;
                let len = size_of::<JobLimits>() as u32;
                assert!(
                    SetInformationJobObject(
                        handle,
                        JOB_EXTENDED_LIMITS,
                        (&raw mut limits).cast(),
                        len
                    ) != 0
                );
                assert!(AssignProcessToJobObject(handle, info.process) != 0);
                ResumeThread(info.thread);
            }
            CloseHandle(info.thread);
            Terminal {
                pc,
                shell: info.process,
                job: handle,
                input: in_write,
                drain: Some(drain),
                descendants: Vec::new(),
                dir: dir.to_path_buf(),
            }
        }
    }

    /// Holds a handle to each descendant as soon as it names itself, so a reused PID can never be mistaken for it.
    fn hold_descendants(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        for role in ROLES {
            let file = self.dir.join(format!("{role}.pid"));
            let pid = loop {
                if let Ok(text) = std::fs::read_to_string(&file) {
                    break text.trim().parse::<u32>().unwrap();
                }
                assert!(Instant::now() < deadline, "{role} never started");
                std::thread::sleep(Duration::from_millis(50));
            };
            let access = SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
            let handle = unsafe { OpenProcess(access, 0, pid) };
            assert!(!handle.is_null(), "{role} ({pid}) ended before teardown");
            self.descendants.push((role, handle));
        }
    }

    /// Session::drop, then the pseudoconsole and pipes going with the master; with a job, closing it too.
    /// The output drain ends only once the pseudoconsole has closed, so Drop joins it.
    fn teardown(&mut self) {
        unsafe {
            TerminateProcess(self.shell, 1);
            WaitForSingleObject(self.shell, INFINITE);
            ClosePseudoConsole(std::mem::replace(&mut self.pc, std::ptr::null_mut()));
            CloseHandle(std::mem::replace(&mut self.input, std::ptr::null_mut()));
            if !self.job.is_null() {
                CloseHandle(std::mem::replace(&mut self.job, std::ptr::null_mut()));
            }
        }
    }

    /// The descendants still running once each has had `grace` to end.
    fn survivors(&self, grace: Duration) -> Vec<&'static str> {
        let deadline = Instant::now() + grace;
        self.descendants
            .iter()
            .filter(|(_, h)| {
                let left = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                unsafe { WaitForSingleObject(*h, left) != WAIT_OBJECT_0 }
            })
            .map(|(role, _)| *role)
            .collect()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        unsafe {
            for (_, h) in self.descendants.drain(..) {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
            TerminateProcess(self.shell, 1);
            CloseHandle(self.shell);
            if !self.pc.is_null() {
                ClosePseudoConsole(self.pc);
            }
            if !self.input.is_null() {
                CloseHandle(self.input);
            }
            if !self.job.is_null() {
                CloseHandle(self.job);
            }
        }
        if let Some(drain) = self.drain.take() {
            let _ = drain.join();
        }
    }
}

fn survivors_after_teardown(job: bool) -> Vec<&'static str> {
    let dir = std::env::temp_dir().join(format!("seq-conpty-{}-{job}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let left = {
        let mut terminal = Terminal::start(&dir, job);
        terminal.hold_descendants();
        terminal.teardown();
        terminal.survivors(Duration::from_secs(5))
    };
    let _ = std::fs::remove_dir_all(&dir);
    left
}

#[test]
fn closing_a_terminal_ends_what_is_attached_to_it() {
    // Today's teardown (no job): the pseudoconsole closing sends CTRL_CLOSE to every attached process.
    // A detached descendant has no console and outlives it: the gap a kill-on-close job closes.
    let left = survivors_after_teardown(false);
    assert!(
        !left.contains(&"fg") && !left.contains(&"bg"),
        "attached descendants outlived their terminal: {left:?}"
    );
    eprintln!("conpty without a job: survivors {left:?}");
}

#[test]
fn a_kill_on_close_job_leaves_no_descendant() {
    let left = survivors_after_teardown(true);
    assert!(
        left.is_empty(),
        "descendants outlived the terminal's job: {left:?}"
    );
}
