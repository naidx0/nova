//! Every process one browser launch starts. Edge 156 on Windows hands the browser to a new process and exits the one that
//! was started (Chrome can do the same), so the launcher's handle neither says whether the browser runs nor ends it. On
//! Windows the launcher starts suspended and runs only once it is in a job object, which everything it starts joins;
//! elsewhere it leads a new process group. The browser runs while anything in that tree does, and ending the tree ends
//! it, whichever process the launcher handed it to. The tree ends with this app too, a crash included: on Windows the job
//! closes with the app's last handle, elsewhere a watcher ends the group when the app's end of its pipe closes. Nothing outside the tree is touched: not a browser the person
//! started, even on the same profile (a launch that hands its window to it leaves the tree empty), nor any other.
use std::io;
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};

pub struct Tree {
    child: Child,
    #[cfg(windows)]
    job: win::Job,
    #[cfg(unix)]
    pgid: i32,
    /// Unix: the group was seen empty, so its id may be someone else's now and is never signalled again.
    #[cfg(unix)]
    ended: bool,
    /// Unix: ends the group if this app dies first ([`watcher`]); stopped once the group has ended.
    #[cfg(unix)]
    watch: Option<std::process::Child>,
}

impl Tree {
    /// Start `cmd` as the root of a tree. On Windows this sets its creation flags: no console window, and suspended until
    /// it is in the job.
    pub fn spawn(cmd: &mut Command) -> io::Result<Tree> {
        #[cfg(windows)]
        {
            use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
            cmd.creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0);
            let mut child = cmd.spawn()?;
            match win::Job::new().and_then(|job| job.adopt(&child).map(|()| job)) {
                Ok(job) => Ok(Tree { child, job }),
                Err(e) => {
                    let _ = child.start_kill();
                    Err(e)
                }
            }
        }
        #[cfg(unix)]
        {
            cmd.process_group(0);
            let child = cmd.spawn()?;
            let pgid = child.id().map_or(0, |p| p as i32);
            Ok(Tree {
                child,
                pgid,
                ended: pgid <= 0,
                watch: (pgid > 0).then(|| watcher(pgid)).flatten(),
            })
        }
    }

    /// Whether any process of the tree is running.
    pub fn alive(&mut self) -> bool {
        // Reaps the launcher once it has exited (on Unix an unreaped one still counts as in its group).
        let _ = self.child.try_wait();
        #[cfg(windows)]
        {
            self.job.active() > 0
        }
        #[cfg(unix)]
        {
            if !self.ended {
                // Signal 0 sends nothing; ESRCH means no process is left in the group.
                let r = unsafe { libc::kill(-self.pgid, 0) };
                self.ended =
                    r == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
            }
            if self.ended {
                self.unwatch();
            }
            !self.ended
        }
    }

    /// End every process of the tree now (they go a moment later).
    pub fn kill(&mut self) {
        #[cfg(windows)]
        self.job.terminate();
        #[cfg(unix)]
        if self.alive() {
            unsafe { libc::killpg(self.pgid, libc::SIGKILL) };
        }
        let _ = self.child.start_kill();
    }

    /// Give the tree `grace` to exit on its own (the browser was asked to close), then end it; back once nothing of it
    /// runs, or after 5 s more if something will not go.
    pub async fn end(&mut self, grace: Duration) {
        let mut until = Instant::now() + grace;
        let mut killed = false;
        while self.alive() {
            if Instant::now() >= until {
                if killed {
                    return;
                }
                self.kill();
                killed = true;
                until = Instant::now() + Duration::from_secs(5);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// [`end`](Tree::end) with no grace, for where nothing can be awaited; back within `limit`.
    pub fn end_now(&mut self, limit: Duration) {
        self.kill();
        let until = Instant::now() + limit;
        while self.alive() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(unix)]
impl Tree {
    /// End the watcher before its pipe closes, so it never signals a group id that may be someone else's by then.
    fn unwatch(&mut self) {
        if let Some(mut w) = self.watch.take() {
            let _ = w.kill();
            let _ = w.wait();
        }
    }
}

/// Unix: a shell that waits on a pipe only this app writes to and, at its end, sends SIGTERM to group `pgid`. The kernel
/// closes the pipe however the app exits, a crash included, so the browser cannot outlive it. The shell leads its own group,
/// outside the tree, so it never counts as the browser running.
#[cfg(unix)]
fn watcher(pgid: i32) -> Option<std::process::Child> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let mut sh = std::process::Command::new("/bin/sh");
    sh.args(["-c", r#"read x; kill -TERM -"$1""#, "sh", &pgid.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    sequence_core::process::hide_console(&mut sh);
    sh.spawn().ok()
}

#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        if self.alive() {
            unsafe { libc::killpg(self.pgid, libc::SIGKILL) };
        }
        self.unwatch();
    }
}

/// Windows: a job object whose processes end when its handle closes, so a dropped tree ends too.
#[cfg(windows)]
pub(super) mod win {
    use std::io;
    use tokio::process::Child;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    pub struct Job(HANDLE);

    // The handle is only passed to the job functions, which any thread may call.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    /// A test can exit between creating a suspended child and assigning its per-command job.
    /// The outer job is inherited at creation. Only this process holds its kill-on-close handle.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn contain_test_children() {
        use std::sync::OnceLock;
        use windows::Win32::System::Threading::GetCurrentProcess;

        static JOB: OnceLock<Job> = OnceLock::new();
        JOB.get_or_init(|| {
            let job = Job::new().expect("create the test process job");
            // SAFETY: the job is live and the pseudo-handle refers to this test process.
            unsafe { AssignProcessToJobObject(job.0, GetCurrentProcess()) }
                .expect("contain the test process before it launches children");
            job
        });
    }

    impl Job {
        pub fn new() -> io::Result<Job> {
            let job = Job(unsafe { CreateJobObjectW(None, None)? });
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as _,
                    std::mem::size_of_val(&info) as u32,
                )?
            };
            Ok(job)
        }

        /// Put the suspended `child` in the job, then let it run: everything it starts joins the job.
        pub fn adopt(&self, child: &Child) -> io::Result<()> {
            let (Some(handle), Some(pid)) = (child.raw_handle(), child.id()) else {
                return Err(io::Error::other("the browser exited before it ran"));
            };
            unsafe { AssignProcessToJobObject(self.0, HANDLE(handle))? };
            resume(pid)
        }

        /// How many processes of the job are running; when it cannot be read, one (so it is not taken for gone).
        pub fn active(&self) -> u32 {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            let read = unsafe {
                QueryInformationJobObject(
                    Some(self.0),
                    JobObjectBasicAccountingInformation,
                    &mut info as *mut _ as _,
                    std::mem::size_of_val(&info) as u32,
                    None,
                )
            };
            if read.is_ok() {
                info.ActiveProcesses
            } else {
                1
            }
        }

        pub fn terminate(&self) {
            let _ = unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Run the threads of the suspended process `pid` (a new process has one).
    fn resume(pid: u32) -> io::Result<()> {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)? };
        let mut t = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut resumed = false;
        let mut more = unsafe { Thread32First(snap, &mut t) }.is_ok();
        while more {
            if t.th32OwnerProcessID == pid {
                if let Ok(h) = unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, t.th32ThreadID) } {
                    resumed |= unsafe { ResumeThread(h) } != u32::MAX;
                    let _ = unsafe { CloseHandle(h) };
                }
            }
            more = unsafe { Thread32Next(snap, &mut t) }.is_ok();
        }
        let _ = unsafe { CloseHandle(snap) };
        if resumed {
            Ok(())
        } else {
            Err(io::Error::other("could not run the browser it started"))
        }
    }
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn a_test_app_reaps_a_child_even_before_its_job_is_assigned() {
    use std::os::windows::process::CommandExt;
    use std::sync::Arc;
    use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

    const NAME: &str = "browser::tree::a_test_app_reaps_a_child_even_before_its_job_is_assigned";
    const DIR: &str = "NOVA_TEST_SUSPENDED_CHILD_DIR";
    let exe = std::env::current_exe().unwrap();
    if let Some(dir) = std::env::var_os(DIR) {
        let dir = std::path::PathBuf::from(dir);
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let _live = crate::live::Live::new_in(
            Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            hub,
            Arc::default(),
            dir.join("approvals.sock"),
            dir.join("no-seqd.exe"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        // process-wrap creates Git and fake CLIs suspended, then assigns their job and resumes them.
        let mut pending = std::process::Command::new(exe)
            .arg("--list")
            .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0)
            .spawn()
            .unwrap();
        assert!(pending.try_wait().unwrap().is_none());
        std::process::exit(42);
    }

    // An outer job counts survivors and cleans up even when this assertion fails.
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(exe);
    cmd.args([NAME, "--exact"]).env(DIR, dir.path());
    sequence_core::process::hide_console_tokio(&mut cmd);
    let mut tree = Tree::spawn(&mut cmd).unwrap();
    assert_eq!(tree.child.wait().await.unwrap().code(), Some(42));
    let until = Instant::now() + Duration::from_secs(2);
    while tree.alive() && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!tree.alive(), "a suspended child survived the test app");
}

/// An app that dies without ending its browser (a crash runs no destructor) still takes the browser with it.
#[cfg(all(test, unix))]
#[test]
fn a_tree_ends_when_the_app_that_started_it_dies() {
    const NAME: &str = "browser::tree::a_tree_ends_when_the_app_that_started_it_dies";
    const OUT: &str = "NOVA_TEST_TREE_PGID";
    if let Some(out) = std::env::var_os(OUT) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut cmd = Command::new("sleep");
            cmd.arg("30");
            sequence_core::process::hide_console_tokio(&mut cmd);
            let tree = Tree::spawn(&mut cmd).unwrap();
            std::fs::write(out, tree.pgid.to_string()).unwrap();
            std::process::exit(0);
        });
    }
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("pgid");
    let mut app = std::process::Command::new(std::env::current_exe().unwrap());
    app.args([NAME, "--exact"]).env(OUT, &out);
    sequence_core::process::hide_console(&mut app);
    assert!(app.status().unwrap().success());
    let pgid: i32 = std::fs::read_to_string(&out).unwrap().parse().unwrap();
    let gone = || unsafe { libc::killpg(pgid, 0) } == -1;
    let until = Instant::now() + Duration::from_secs(5);
    while !gone() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let survived = !gone();
    if survived {
        unsafe { libc::killpg(pgid, libc::SIGKILL) };
    }
    assert!(!survived, "the browser outlived the app that started it");
}
