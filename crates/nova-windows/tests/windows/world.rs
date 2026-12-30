//! Windows of our own to work in, on a desktop of their own, so that nothing shows on the real screen and no other
//! window is there. A test starts itself again on that desktop and passes on what became of it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nova_windows::*;
use tempfile::TempDir;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

/// Says that a test runs on a hidden desktop, and how that is called.
const HIDDEN: &str = "NOVA_HIDDEN";

/// The hidden desktop this test runs on.
pub fn desktop() -> String {
    std::env::var(HIDDEN).expect("a hidden desktop")
}

/// On GitHub's machines everything runs as an administrator. For such a one Windows' own browser has a service start it, and
/// what a service starts stands on the desktop of the screen: there the window on the hidden one is none, and no page comes.
/// So the test goes on as people run Nova, with the rights of an ordinary user. `None`: it has no others anyway.
/// With it comes who may use what is made for that one, as Windows writes it.
unsafe fn ordinary() -> windows::core::Result<Option<(HANDLE, HSTRING)>> {
    // SAFETY: tokens of this process and copies of them; each buffer has the size that is said, and all of it lives until the end.
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own)?;
        let (mut above, mut long) = (TOKEN_ELEVATION::default(), 0);
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        GetTokenInformation(own, TokenElevation, Some((&raw mut above).cast()), size, &mut long)?;
        if above.TokenIsElevated == 0 {
            CloseHandle(own)?;
            return Ok(None);
        }
        let mut user = [0u64; 16];
        GetTokenInformation(own, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&user) as u32, &mut long)?;
        let mut name = PWSTR::null();
        ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut name)?;
        let may = HSTRING::from(format!("D:(A;;GA;;;{})(A;;GA;;;SY)", name.display()));

        let mut less = HANDLE::default();
        CreateRestrictedToken(own, LUA_TOKEN, None, None, None, &mut less)?;
        CloseHandle(own)?;
        // What it makes would belong to administrators alone, and it could not open that itself.
        let gives = allows(&may)?;
        let (mut is, mut dacl, mut usual) = (BOOL::default(), std::ptr::null_mut(), BOOL::default());
        GetSecurityDescriptorDacl(gives, &mut is, &mut dacl, &mut usual)?;
        let gives = TOKEN_DEFAULT_DACL { DefaultDacl: dacl };
        SetTokenInformation(less, TokenDefaultDacl, (&raw const gives).cast(), size_of_val(&gives) as u32)?;
        let mut middle = PSID::default();
        ConvertStringSidToSidW(w!("S-1-16-8192"), &mut middle)?;
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: middle, Attributes: 0x20 } };
        SetTokenInformation(less, TokenIntegrityLevel, (&raw const label).cast(), size_of_val(&label) as u32)?;
        Ok(Some((less, may)))
    }
}

/// These words as Windows wants them. They stay until the program ends.
unsafe fn allows(words: &HSTRING) -> windows::core::Result<PSECURITY_DESCRIPTOR> {
    let mut it = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a place for the answer.
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(words, SDDL_REVISION_1, &mut it, None)? };
    Ok(it)
}

/// Runs the rest of a test on the hidden desktop: true there, false in the one that started it, which is done then.
pub fn hidden(test: &str) -> bool {
    // SAFETY: only for this process.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // Tests of one program share what it says to the ones it starts.
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if std::env::var_os(HIDDEN).is_some() || std::env::var_os("NOVA_SCREEN").is_some() {
        return true;
    }
    // Each its own: two that make the same one at the same moment refuse each other.
    let name = format!("nova-{}-{}", std::process::id(), test.replace("::", "-"));
    let program = std::env::current_exe().expect("this test");
    let mut line: Vec<u16> =
        format!("\"{}\" {test} --exact --nocapture --include-ignored\0", program.display()).encode_utf16().collect();
    let mut desktop_name: Vec<u16> = format!("{name}\0").encode_utf16().collect();
    // SAFETY: a desktop and a process of our own; the names live until they are made, and the handles are given back.
    let code = unsafe {
        std::env::set_var(HIDDEN, &name);
        std::env::set_var("NOVA_MOVES", "1");
        let all =
            DESKTOP_CREATEWINDOW.0 | DESKTOP_READOBJECTS.0 | DESKTOP_WRITEOBJECTS.0 | DESKTOP_ENUMERATE.0 | 0x000f_01ff;
        let ordinary = ordinary().expect("the rights of an ordinary user");
        let may = ordinary.as_ref().map(|(_, may)| SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: allows(may).expect("who may use the desktop").0,
            bInheritHandle: false.into(),
        });
        let may = may.as_ref().map(|it| &raw const *it);
        let desktop = CreateDesktopW(&HSTRING::from(&name), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), all, may)
            .expect("a desktop");
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop_name.as_mut_ptr()),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        // What the test started ends with it, also when it is ended here. Else its programs go on and hold what they write to,
        // and whoever reads that waits for them for ever.
        let job = CreateJobObjectW(None, PCWSTR::null()).expect("a job");
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)
            .expect("its limits");
        CreateProcessAsUserW(
            ordinary.as_ref().map(|(token, _)| *token),
            None,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_SUSPENDED,
            None,
            None,
            &start,
            &mut process,
        )
        .expect("the test again");
        AssignProcessToJobObject(job, process.hProcess).expect("the test in its job");
        ResumeThread(process.hThread);
        std::env::remove_var(HIDDEN);
        drop(one);
        if let Some((token, _)) = ordinary {
            let _ = CloseHandle(token);
        }
        let limit = if test.starts_with("probe::") { 1_500_000 } else { 100_000 };
        let ended = WaitForSingleObject(process.hProcess, limit);
        let mut code = 1;
        if ended == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(process.hProcess, &mut code);
        } else {
            let _ = TerminateProcess(process.hProcess, 1);
        }
        let _ = CloseHandle(process.hProcess);
        let _ = CloseHandle(process.hThread);
        let _ = CloseHandle(job);
        let _ = CloseDesktop(desktop);
        code
    };
    assert_eq!(code, 0, "it went wrong on the hidden desktop, see above");
    false
}

/// A program of our own with one window. It ends with the test.
pub struct Specimen {
    child: Child,
    pub hwnd: HWND,
    log: PathBuf,
    pub title: String,
    _folder: TempDir,
}

impl Specimen {
    pub fn new(kind: &str, more: &[&str]) -> Self {
        let mut command = Command::new(built().join("specimen.exe"));
        command.arg(kind);
        Self::start(command, more)
    }

    /// The same, but nobody can say that this test started it: its parent is gone.
    pub fn stranger(kind: &str, more: &[&str]) -> Self {
        let mut command = Command::new("cmd");
        command.args(["/d", "/c", "start", "", "/b"]).arg(built().join("specimen.exe")).arg(kind);
        let mut it = Self::start(command, more);
        let _ = it.child.wait();
        it
    }

    /// One of `modern.cs`: `wpf`, `forms` or `xaml`.
    pub fn modern(kind: &str) -> Self {
        let mut command = Command::new(modern());
        command.arg(kind);
        Self::start(command, &[])
    }

    /// One of the made-up programs of the twenty tasks, `window/tests/twenty/programs.cs`.
    pub fn made(kind: &str, file: &Path) -> Self {
        let words = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\window\tests\twenty\programs.cs");
        let program = built().join(format!("made-{}.exe", Uuid::now_v7().simple()));
        let mut compiler = Command::new(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe");
        compiler.args(["/nologo", "/target:winexe"]).arg(format!("/out:{}", program.display())).arg(words);
        assert!(compiler.status().expect("the compiler of Windows").success());
        let mut command = Command::new(&program);
        command.arg(kind);
        Self::start(command, &["--file", file.to_str().expect("a path")])
    }

    /// The page once more, in Electron. That is no part of Windows and none of ours, so `NOVA_ELECTRON` says where one is.
    pub fn electron() -> Self {
        let mut command = Command::new(std::env::var_os("NOVA_ELECTRON").expect("NOVA_ELECTRON: an electron.exe"));
        command.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("windows").join("electron"));
        Self::start(command, &[])
    }

    fn start(mut command: Command, more: &[&str]) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let log = folder.path().join("log");
        let title = format!("Specimen {}", Uuid::now_v7().simple());
        command.arg(&log).args(["--title", &title]).args(more).stdin(Stdio::null());
        let child = command.spawn().expect("the specimen");
        let mut it = Self { child, hwnd: HWND::default(), log, title, _folder: folder };
        // On a computer that is full a program of .NET or a browser takes long to open. That is not what is tested.
        it.hwnd = within(Duration::from_secs(60), "its window", || {
            // SAFETY: looks for our own window by its name.
            let found = unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(&it.title)) };
            found.ok().filter(|_| it.log().iter().any(|(_, l)| l == "ready"))
        });
        it
    }

    pub fn id(&self) -> WindowId {
        WindowId(self.hwnd.0 as usize)
    }

    /// Everything that was really done to it, with the time in ticks.
    pub fn log(&self) -> Vec<(i64, String)> {
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        text.lines().filter_map(|l| l.split_once(' ')).filter_map(|(t, l)| Some((t.parse().ok()?, l.into()))).collect()
    }

    pub fn did(&self) -> Vec<String> {
        let words = |l: &String| !matches!(l.as_str(), "ready" | "active" | "inactive");
        self.log().into_iter().map(|(_, l)| l).skip_while(|l| l != "ready").filter(words).collect()
    }

    pub fn hangs(&self, ms: usize) {
        self.away(ms, 0);
    }

    /// It hears nothing either, but it works.
    pub fn works(&self, ms: usize) {
        self.away(ms, 1);
    }

    fn away(&self, ms: usize, how: isize) {
        let before = self.log().iter().filter(|(_, l)| l == "hangs").count();
        // SAFETY: tells our own window.
        unsafe { PostMessageW(Some(self.hwnd), WM_APP, WPARAM(ms), LPARAM(how)) }.expect("it hears");
        until("it hangs", || (self.log().iter().filter(|(_, l)| l == "hangs").count() > before).then_some(()));
    }

    /// Its button "Delete..." is pressed, and not by Nova.
    pub fn asks_to_delete(&self) {
        // SAFETY: tells our own window.
        unsafe { PostMessageW(Some(self.hwnd), WM_COMMAND, WPARAM(110), LPARAM(0)) }.expect("it hears");
    }

    pub fn close(&self) {
        // SAFETY: tells our own window.
        unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.expect("it hears");
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // A stranger is no child, so it is asked to go.
        // SAFETY: tells our own window, if it is still there.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Specimen {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Where the examples are. `cargo test -p nova-windows` and `nextest` build them, too, but not with `--test windows`: then
/// an old one would lie there and say nothing about it.
fn built() -> PathBuf {
    let test = std::env::current_exe().expect("this test");
    let there = test.ancestors().map(|p| p.join("examples")).find(|p| p.join("specimen.exe").exists());
    let there = there.expect("the specimen: build it with `cargo build -p nova-windows --examples`");
    let when = |path: &Path| std::fs::metadata(path).and_then(|about| about.modified()).expect("a time");
    let made = when(&there.join("specimen.exe"));
    let words = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/specimen");
    for file in std::fs::read_dir(words).expect("its words").flatten() {
        assert!(when(&file.path()) <= made, "the specimen is older than {}", file.path().display());
    }
    there
}

/// Makes `modern.cs` with the compiler that is a part of Windows, once for each version of it.
fn modern() -> PathBuf {
    let words = include_str!("modern.cs");
    let mut hash = DefaultHasher::new();
    words.hash(&mut hash);
    let folder = built();
    let program = folder.join(format!("modern-{:x}.exe", hash.finish()));
    if program.exists() {
        return program;
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/windows");
    let net = Path::new(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319");
    // Another test may do the same at this moment.
    let own = folder.join(format!("modern-{}.exe", std::process::id()));
    let mut command = Command::new(net.join("csc.exe"));
    command.args(["/nologo", "/target:winexe"]).arg(format!("/out:{}", own.display()));
    command.arg(format!("/win32manifest:{}", here.join("modern.manifest").display()));
    for part in ["PresentationFramework", "PresentationCore", "WindowsBase"] {
        command.arg(format!("/r:{}", net.join("WPF").join(format!("{part}.dll")).display()));
    }
    for part in ["System.Xaml", "System.Windows.Forms", "System.Drawing", "System.Runtime"] {
        command.arg(format!("/r:{}", net.join(format!("{part}.dll")).display()));
    }
    for part in ["InteropServices.WindowsRuntime", "WindowsRuntime", "WindowsRuntime.UI.Xaml"] {
        command.arg(format!("/r:{}", net.join(format!("System.Runtime.{part}.dll")).display()));
    }
    for part in ["Foundation", "UI", "UI.Xaml"] {
        command.arg(format!(r"/r:C:\Windows\System32\WinMetadata\Windows.{part}.winmd"));
    }
    let made = command.arg(here.join("modern.cs")).output().expect("the compiler of Windows");
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
    let _ = std::fs::rename(&own, &program);
    let _ = std::fs::remove_file(&own);
    program
}

pub fn until<T>(what: &str, look: impl FnMut() -> Option<T>) -> T {
    within(Duration::from_secs(20), what, look)
}

fn within<T>(limit: Duration, what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let from = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(from.elapsed() < limit, "waited in vain for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// In the same ticks as the log of a specimen.
pub fn now() -> i64 {
    let mut now = 0;
    // SAFETY: only writes the number.
    let _ = unsafe { QueryPerformanceCounter(&mut now) };
    now
}

pub fn ms(ticks: i64) -> f64 {
    let mut per = 0;
    // SAFETY: only writes the number.
    let _ = unsafe { QueryPerformanceFrequency(&mut per) };
    ticks as f64 * 1000.0 / per as f64
}

/// Nova's side: what it lends, what it hears, and an agent.
pub struct World {
    pub windows: Windows,
    news: Receiver<(LentId, News)>,
    pub agent: Uuid,
}

impl World {
    pub fn new() -> Self {
        let (tell, news) = channel();
        let tell = std::sync::Mutex::new(tell);
        let windows = Windows::new(move |id, news| {
            let _ = tell.lock().expect("one at a time").send((id, news));
        });
        Self { windows, news, agent: Uuid::now_v7() }
    }

    pub fn news(&self) -> Vec<News> {
        self.news.try_iter().map(|(_, news)| news).collect()
    }

    pub fn wait_for(&self, what: impl Fn(&News) -> bool) -> News {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let (_, news) = self.news.recv_timeout(left).expect("this news never came");
            if what(&news) {
                return news;
            }
        }
    }

    pub fn ask(&self, id: LentId, want: Want, limit: Duration) -> Receiver<Answer> {
        let (tell, answer) = channel();
        self.windows.ask(id, Ask { by: self.agent, want, limit }, move |a| {
            let _ = tell.send(a);
        });
        answer
    }

    pub fn start(&self, id: LentId, program: &str) -> Receiver<Answer> {
        self.ask(id, Want::Run { program: program.into() }, Duration::from_secs(20))
    }

    pub fn run(&self, id: LentId, program: &str) -> Answer {
        self.start(id, program).recv_timeout(Duration::from_secs(25)).expect("an answer")
    }

    /// It has to work.
    pub fn does(&self, id: LentId, program: &str) -> String {
        let answer = self.run(id, program);
        assert_eq!(answer.end, End::Done, "{}\nThe window now:\n{}", answer.text, self.look(id));
        answer.text
    }

    /// It has to fail, and says why.
    pub fn fails(&self, id: LentId, program: &str) -> String {
        let answer = self.run(id, program);
        assert_eq!(answer.end, End::Failed, "{}", answer.text);
        answer.text
    }

    pub fn look(&self, id: LentId) -> String {
        let answer = self.ask(id, Want::Look { all: false }, Duration::from_secs(20));
        let answer = answer.recv_timeout(Duration::from_secs(25)).expect("an answer");
        assert_eq!(answer.end, End::Done, "{}", answer.text);
        answer.text
    }
}

/// Every window that shows on the hidden desktop, for looking around by hand. Never on the real one: what is open there is
/// nobody's business.
pub fn all_windows() -> Vec<String> {
    assert!(std::env::var_os("NOVA_HIDDEN").is_some(), "only on the hidden desktop");
    unsafe extern "system" fn one(it: HWND, all: LPARAM) -> windows::core::BOOL {
        let (mut class, mut room) = ([0; 100], Default::default());
        // SAFETY: the list lives until the call below returns.
        unsafe {
            let length = GetClassNameW(it, &mut class) as usize;
            let _ = GetWindowRect(it, &mut room);
            if IsWindowVisible(it).as_bool() {
                let owner = GetWindow(it, GW_OWNER).unwrap_or_default();
                let words =
                    format!("{it:?} {} owned by {owner:?} {room:?}", String::from_utf16_lossy(&class[..length]));
                (*(all.0 as *mut Vec<String>)).push(words);
            }
        }
        true.into()
    }
    let mut all: Vec<String> = vec![];
    // SAFETY: the list lives until this returns.
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&raw mut all as isize)) };
    all
}
