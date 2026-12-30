//! What Windows says itself about a program that stands behind the window, and about the threads that come first.
#![cfg(windows)]

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH, D3DKMTGetProcessSchedulingPriorityClass,
};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS, ProcessIoPriority};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Memory::{GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MIN_ENABLE};
use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, GetCurrentProcess, GetCurrentThread,
    GetPriorityClass, GetProcessInformation, GetThreadPriority, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_NORMAL,
    NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_INFORMATION, ProcessMemoryPriority,
    SetPriorityClass, SetProcessInformation, SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_LOWEST,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, SW_HIDE, SW_SHOWMINNOACTIVE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// A shell that waits for lines, and its end.
struct Shell(Child);

impl Shell {
    fn new() -> Self {
        let mut shell = Command::new("cmd.exe");
        shell.args(["/q", "/k"]).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::null());
        Self(shell.spawn().expect("a shell"))
    }

    /// It starts a program that lives for a while. Which one.
    fn starts(&mut self) -> u32 {
        self.0.stdin.as_mut().expect("its input").write_all(b"ping -n 20 127.0.0.1 >nul\r\n").expect("it reads");
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            // Windows gives a shell without a window a `conhost.exe` too.
            if let Some(id) = below(self.0.id(), "ping") {
                return id;
            }
            assert!(Instant::now() < end, "it started nothing");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = Command::new("taskkill").args(["/t", "/f", "/pid", &self.0.id().to_string()]).output();
        let _ = self.0.wait();
    }
}

fn below(parent: u32, name: &str) -> Option<u32> {
    // SAFETY: a picture of what runs, closed at the end; the size is said.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut one: PROCESSENTRY32W = std::mem::zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut more, mut found) = (Process32FirstW(all, &mut one) != 0, None);
        while more && found.is_none() {
            let its = String::from_utf16_lossy(&one.szExeFile).to_lowercase();
            found = (one.th32ParentProcessID == parent && its.starts_with(name)).then_some(one.th32ProcessID);
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
        found
    }
}

/// Its class, and how it stands for memory and for the disk.
fn stands(pid: u32) -> (u32, u32, u32) {
    // SAFETY: the handle is checked and closed; each value has the size and type its call asks for.
    unsafe {
        let it = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
        assert!(!it.is_null(), "it runs");
        let mut memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: 0 };
        let long = size_of_val(&memory) as u32;
        assert_ne!(GetProcessInformation(it, ProcessMemoryPriority, (&raw mut memory).cast(), long), 0);
        let mut disk = 9u32;
        let told = NtQueryInformationProcess(it, ProcessIoPriority, (&raw mut disk).cast(), 4, std::ptr::null_mut());
        assert_eq!(told, 0);
        let class = GetPriorityClass(it);
        CloseHandle(it);
        (class, memory.MemoryPriority, disk)
    }
}

/// Our own builds stand behind, and with them all that they start: this one is to begin like any other program.
fn as_usual(pid: u32) {
    // SAFETY: the handle is checked and closed; each value has the size and type its call asks for.
    unsafe {
        let it = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        assert!(!it.is_null(), "it runs");
        let memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: MEMORY_PRIORITY_NORMAL };
        SetProcessInformation(it, ProcessMemoryPriority, (&raw const memory).cast(), size_of_val(&memory) as u32);
        NtSetInformationProcess(it, ProcessIoPriority, &2, 4);
        SetPriorityClass(it, NORMAL_PRIORITY_CLASS);
        CloseHandle(it);
    }
    let (_, memory, disk) = stands(pid);
    assert_eq!((memory, disk), (MEMORY_PRIORITY_NORMAL, 2));
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetInformationProcess(it: HANDLE, what: PROCESSINFOCLASS, value: *const u32, long: u32) -> i32;
}

/// It keeps its memory: with a full computer Windows took it from a compiler that was using it, and that did a tenth.
#[test]
fn what_an_agent_starts_stands_behind_and_so_does_all_that_it_starts() {
    let low = (BELOW_NORMAL_PRIORITY_CLASS, MEMORY_PRIORITY_NORMAL, 1);
    let mut shell = Shell::new();
    as_usual(shell.0.id());
    nova_first::behind(shell.0.id());
    assert_eq!(stands(shell.0.id()), low);
    assert_eq!(stands(shell.starts()), low);
}

#[test]
fn a_program_that_is_gone_is_no_trouble() {
    nova_first::behind(0);
    nova_first::behind(u32::MAX);
}

/// Nobody waits here: with every core busy such a thread stands still for seconds, and a program cannot end before each of its
/// threads has run.
#[test]
fn a_thread_that_somebody_put_lowest_gets_its_turn_and_no_other_is_touched() {
    let (tell, told) = std::sync::mpsc::channel();
    let (end, ends) = std::sync::mpsc::channel::<()>();
    let one = |place: i32, tell: std::sync::mpsc::Sender<usize>, ends: std::sync::mpsc::Receiver<()>| {
        std::thread::spawn(move || {
            // SAFETY: this thread, which needs no handle of its own.
            unsafe { SetThreadPriority(GetCurrentThread(), place) };
            tell.send(0).expect("somebody hears it");
            let _ = ends.recv();
            // SAFETY: as above.
            unsafe { GetThreadPriority(GetCurrentThread()) }
        })
    };
    let (stop, stops) = std::sync::mpsc::channel::<()>();
    let (lowest, low) = (one(THREAD_PRIORITY_IDLE, tell.clone(), ends), one(THREAD_PRIORITY_LOWEST, tell, stops));
    told.recv().expect("one");
    told.recv().expect("two");
    assert_eq!(nova_first::lifts(), 1);
    drop((end, stop));
    assert_eq!((lowest.join().expect("it ends"), low.join().expect("it ends")), (0, THREAD_PRIORITY_LOWEST));
}

/// This program is in a job that sets the class of all in it: Windows then says yes and changes nothing.
fn held_down() -> bool {
    let probe = std::thread::spawn(|| {
        // SAFETY: this thread, which needs no handle of its own.
        unsafe { SetThreadPriority(GetCurrentThread(), 2) != 0 && GetThreadPriority(GetCurrentThread()) != 2 }
    });
    probe.join().expect("a thread")
}

#[test]
fn the_threads_of_the_picture_and_of_the_words_come_first() {
    if held_down() {
        // Our own builds run in a job like that. `tools/turn.py alone` runs this without one.
        return println!("NOT CHECKED: whoever started this lets none of its threads stand higher");
    }
    // SAFETY: only asks about this thread.
    let mine = || unsafe { GetThreadPriority(GetCurrentThread()) };
    std::thread::spawn(move || {
        nova_first::brings();
        assert_eq!(mine(), 1);
    })
    .join()
    .expect("the words");
    std::thread::spawn(move || {
        nova_first::draws();
        // SAFETY: only asks about this program.
        assert_eq!(unsafe { GetPriorityClass(GetCurrentProcess()) }, ABOVE_NORMAL_PRIORITY_CLASS);
        // Windows gives it a place of its own above all usual ones.
        assert!(mine() > 1, "{}", mine());
        let mut card = 0;
        // SAFETY: as above.
        assert_eq!(unsafe { D3DKMTGetProcessSchedulingPriorityClass(GetCurrentProcess(), &mut card) }, 0);
        assert_eq!(card, D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH);
    })
    .join()
    .expect("the picture");
}

/// Far outside of every screen, so that nobody sees them: which one lies over which is the same there.
const FAR: i32 = -20_000;

struct Pane(HWND);

impl Pane {
    /// Above all that were made before it.
    fn new([x, wide]: [i32; 2], more: u32) -> Self {
        let class: Vec<u16> = "Static\0".encode_utf16().collect();
        let (style, none) = (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | more, std::ptr::null_mut());
        // SAFETY: a plain window of this thread, of a class that Windows has.
        unsafe {
            let it = CreateWindowExW(
                style,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                FAR + x,
                FAR,
                wide,
                300,
                none,
                none,
                none,
                std::ptr::null(),
            );
            assert!(!it.is_null());
            ShowWindow(it, SW_SHOWNOACTIVATE);
            Self(it)
        }
    }

    fn goes_to(&self, x: i32) {
        // SAFETY: a live window of this thread.
        unsafe {
            SetWindowPos(self.0, std::ptr::null_mut(), FAR + x, FAR, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER)
        };
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { DestroyWindow(self.0) };
    }
}

/// Session 0 is that of services, where a program started from another computer lands. It never has a screen.
fn has_screen() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(process: u32, session: *mut u32) -> i32;
    }
    let mut session = 0;
    // SAFETY: this program itself, and a place for the answer.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) != 0 && session != 0 }
}

/// Without a screen Windows does not say where a window lies, and one of which nothing is known is never covered.
#[test]
fn a_window_is_covered_only_when_nothing_of_it_can_be_seen() {
    let ours = Pane::new([0, 400], 0);
    let covered = || nova_first::covered(ours.0 as isize);
    assert!(!covered(), "nothing lies over it");
    let left = Pane::new([0, 250], 0);
    assert!(!covered(), "the right of it can be seen");
    let right = Pane::new([200, 250], 0);
    assert_eq!(covered(), has_screen(), "two of them hide it together");
    right.goes_to(251);
    assert!(!covered(), "a line of one dot is free");
    right.goes_to(200);
    // SAFETY: a live window of this thread.
    unsafe { ShowWindow(left.0, SW_HIDE) };
    assert!(!covered(), "one of them is hidden");
    drop((left, right));
    let glass = Pane::new([0, 400], WS_EX_LAYERED);
    assert!(!covered(), "one may see through that one");
    drop(glass);
    assert!(!nova_first::covered(0), "no window at all");
    if !has_screen() {
        println!("NOT CHECKED: there is no screen here on which one window can hide another");
    }
}

/// How much of its memory stays whatever others need, in MiB, and whether Windows holds to that.
fn share() -> (usize, bool) {
    let (mut least, mut most, mut how) = (0, 0, 0);
    // SAFETY: this program itself, and three places for the answer.
    unsafe { GetProcessWorkingSetSizeEx(GetCurrentProcess(), &mut least, &mut most, &mut how) };
    (least >> 20, how & QUOTA_LIMITS_HARDWS_MIN_ENABLE != 0)
}

/// When memory is short the window that rests is there at once, whatever agents do. Only one that has been small for long
/// gives its share away, and has it again when it comes back.
#[test]
fn the_program_that_draws_keeps_its_share_of_memory_until_its_window_is_small_for_long() {
    std::thread::spawn(nova_first::draws).join().expect("a thread");
    assert_eq!(share(), (192, true));
    nova_first::lends(Duration::from_millis(600));
    let ours = Pane::new([0, 400], 0);
    let goes = |how, ms| {
        // SAFETY: a live window of this thread, and a place for each message.
        unsafe {
            ShowWindow(ours.0, how);
            let (end, mut said) = (Instant::now() + Duration::from_millis(ms), std::mem::zeroed::<MSG>());
            while Instant::now() < end {
                while PeekMessageW(&mut said, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&said);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        share().1
    };
    assert!(goes(SW_SHOWMINNOACTIVE, 200), "small for a moment");
    assert!(goes(SW_SHOWNOACTIVATE, 900), "it came back before");
    assert!(!goes(SW_SHOWMINNOACTIVE, 1500), "small for long");
    assert!(goes(SW_SHOWNOACTIVATE, 200), "it is there again");
}

/// Others may hold the computer awake too, so only this side can be asked.
#[test]
fn the_computer_stays_awake_as_long_as_it_is_held() {
    use windows_sys::Win32::System::Power::{CallNtPowerInformation, ES_SYSTEM_REQUIRED, SystemExecutionState};
    let _awake = nova_first::awake();
    let mut state = 0u32;
    // SAFETY: the value has the size the call asks for.
    let no = unsafe { CallNtPowerInformation(SystemExecutionState, std::ptr::null(), 0, (&raw mut state).cast(), 4) };
    assert_eq!((no, state & ES_SYSTEM_REQUIRED), (0, ES_SYSTEM_REQUIRED));
}

/// Remote Desktop switches the animations of its session off and leaves alone what the person chose. This does the same, and
/// then what the person does in the settings, also from within such a session. It is a setting of the whole computer, so only
/// those of GitHub are asked.
#[test]
fn a_session_without_animations_is_told_from_a_person_without_them() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        println!("NOT CHECKED: this would change how this computer is set");
        return;
    }
    let set = |on: bool, keeps| {
        // SAFETY: this one takes its value in place of a pointer.
        let done = unsafe { SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, usize::from(on) as *mut _, keeps) };
        assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
    };
    let less = || {
        let mut on = 1i32;
        // SAFETY: a place for the answer.
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        (on == 0, nova_first::less_motion(on == 0))
    };
    set(true, SPIF_UPDATEINIFILE);
    assert_eq!(less(), (false, false), "at the screen");
    set(false, 0);
    assert_eq!(less(), (true, false), "the session says it, and the person did not");
    set(false, SPIF_UPDATEINIFILE);
    assert_eq!(less(), (true, true), "the person chose it within the session");
    set(true, SPIF_UPDATEINIFILE);
    assert_eq!(less(), (false, false), "and took it back");
}

/// Of the second reader: Nova asks this before each picture while the system says less movement. 120 a second for one window.
#[test]
fn reader_to_ask_what_the_person_chose_costs_next_to_nothing() {
    const TIMES: u32 = 12_000;
    let from = std::time::Instant::now();
    let less = (0..TIMES).filter(|_| nova_first::less_motion(true)).count();
    let each = from.elapsed().as_secs_f64() * 1e6 / f64::from(TIMES);
    println!("READER: {each:.2} microseconds each, {less} of {TIMES} say less");
    assert!(each < 83.0, "one hundredth of a picture at 120 a second: {each:.2}");
}
