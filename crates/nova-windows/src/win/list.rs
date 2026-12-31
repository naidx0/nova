//! Which windows are open, whose they are, and whether they can be lent.

use std::ffi::c_void;
use std::process::id as own;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Owned, PWSTR, w};

use crate::line::{Line, No, Step};
use crate::{Open, Program, Room, WindowId, one_by_one};

impl From<RECT> for Room {
    fn from(r: RECT) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

pub fn window(id: WindowId) -> HWND {
    HWND(id.0 as *mut c_void)
}

pub fn is_there(window: HWND) -> bool {
    // SAFETY: Windows checks the number.
    unsafe { IsWindow(Some(window)).as_bool() }
}

/// The windows a person would call open, in the order they lie on each other, without Nova's own.
pub fn open() -> Vec<Open> {
    inside(None).into_iter().filter(|it| is_worth(*it)).map(about).collect()
}

pub fn about(it: HWND) -> Open {
    let room = room(it);
    let no = is_above_us(it).then_some("It runs with admin rights, so Nova cannot reach it.");
    let size = (room.wide(), room.high());
    Open { id: WindowId(it.0 as usize), name: name(it), program: program(it), of: runs(it), size, no }
}

/// What a console shows belongs by its number to whatever runs in it, and the apps of the Store stand in windows of one
/// program of Windows: there the kind of the window tells.
fn runs(it: HWND) -> Option<Program> {
    let process = process(it);
    let path = path(process)?;
    let kind = ["ApplicationFrameWindow", "ConsoleWindowClass"].contains(&class(it).as_str());
    if kind || one_by_one(path.rsplit(['\\', '/']).next()?) {
        return None;
    }
    let mut times = [FILETIME::default(); 4];
    let [made, ended, kernel, user] = &mut times;
    // SAFETY: opens a process to ask when it began, and closes it.
    unsafe {
        let it = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        GetProcessTimes(*it, made, ended, kernel, user).ok()?;
    }
    Some(Program { process, since: u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime) })
}

/// It may more than we do, so Windows keeps us out of it.
pub fn is_above_us(it: HWND) -> bool {
    rank(process(it)) > rank(own())
}

/// All windows in this one, the outer before the inner. Without one: those on the desktop, from the top.
pub fn inside(root: Option<HWND>) -> Vec<HWND> {
    unsafe extern "system" fn one(it: HWND, all: LPARAM) -> BOOL {
        // SAFETY: the list lives until the call below returns.
        unsafe { (*(all.0 as *mut Vec<HWND>)).push(it) };
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    // SAFETY: the list lives until this returns.
    let _ = unsafe { EnumChildWindows(root, Some(one), LPARAM(&raw mut all as isize)) };
    all
}

fn is_worth(it: HWND) -> bool {
    // SAFETY: questions about a window that may be gone.
    unsafe {
        let outer = WINDOW_EX_STYLE(GetWindowLongW(it, GWL_EXSTYLE) as u32);
        let owner = GetWindow(it, GW_OWNER).unwrap_or_default();
        IsWindowVisible(it).as_bool()
            && !is_cloaked(it)
            && !outer.contains(WS_EX_TOOLWINDOW)
            && (!IsWindowVisible(owner).as_bool() || outer.contains(WS_EX_APPWINDOW))
            && process(it) != own()
            && !matches!(class(it).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
            && !name(it).is_empty()
    }
}

/// The window itself and what it owns: its dialogs, menus and lists that hang from a field. Another window of the same
/// program is none of ours.
pub fn family(root: HWND) -> Vec<HWND> {
    // SAFETY: questions about windows that may be gone.
    let thread = |it: HWND| unsafe { GetWindowThreadProcessId(it, None) };
    let mine = thread(root);
    let mut all = vec![root];
    for it in inside(None) {
        // SAFETY: as above.
        let shown = unsafe { IsWindowVisible(it).as_bool() };
        let hangs = || (class(it) == "ComboLBox" || is_menu(&class(it))) && thread(it) == mine;
        if it != root && shown && (belongs(it, root) || hangs()) {
            all.push(it);
        }
    }
    all
}

/// The second is a menu of Windows Forms: the only windows there that keep what lies below them.
pub fn is_menu(class: &str) -> bool {
    class == "#32768" || class.starts_with("WindowsForms10.Window.808.")
}

/// The one of them that lies on top.
pub fn highest(root: HWND) -> HWND {
    let all = family(root);
    // The window itself comes first there, and then the others from the top.
    let above = |it: &&HWND| {
        let mut next = root;
        // SAFETY: questions about the order of windows.
        while let Ok(at) = unsafe { GetWindow(next, GW_HWNDPREV) }
            && !at.is_invalid()
        {
            if at == **it {
                return true;
            }
            next = at;
        }
        false
    };
    all.iter().skip(1).find(above).copied().unwrap_or(root)
}

pub fn is_top(it: HWND) -> bool {
    // SAFETY: a question about a window that may be gone.
    !it.is_invalid() && unsafe { GetAncestor(it, GA_ROOT) } == it
}

/// Whether a window is the lent one, in it, or owned by it.
pub fn belongs(it: HWND, root: HWND) -> bool {
    // SAFETY: questions about windows that may be gone.
    unsafe {
        let mut it = GetAncestor(it, GA_ROOT);
        for _ in 0..8 {
            if it == root {
                return true;
            }
            it = match GetWindow(it, GW_OWNER) {
                Ok(owner) if !owner.is_invalid() => owner,
                _ => return false,
            };
        }
        false
    }
}

pub fn name(it: HWND) -> String {
    let mut buffer = [0; 300];
    // SAFETY: Windows keeps the names of top windows of other programs itself, so this does not wait for them.
    let length = unsafe { GetWindowTextW(it, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..length]).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn class(it: HWND) -> String {
    let mut buffer = [0; 256];
    // SAFETY: the buffer is ours.
    let length = unsafe { GetClassNameW(it, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

/// What one sees of it, without the shadow that Windows counts as a part of it.
pub fn room(it: HWND) -> Room {
    let mut r = RECT::default();
    // SAFETY: writes one rectangle.
    let bounds =
        unsafe { DwmGetWindowAttribute(it, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of_val(&r) as u32) };
    if bounds.is_ok() && r.right > r.left { r.into() } else { plain_room(it) }
}

/// Windows does not show it: it is on another desktop, or its program sleeps.
pub fn is_cloaked(it: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: writes one number.
    let _ = unsafe { DwmGetWindowAttribute(it, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
    cloaked != 0
}

/// Made small: on the bar of Windows only.
pub fn is_small(it: HWND) -> bool {
    // SAFETY: a question about a window that may be gone.
    unsafe { IsIconic(it) }.as_bool()
}

/// The same with all that Windows counts as a part of it, which is right for our own.
pub fn plain_room(it: HWND) -> Room {
    let mut r = RECT::default();
    // SAFETY: writes one rectangle.
    let _ = unsafe { GetWindowRect(it, &mut r) };
    r.into()
}

pub fn process(it: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: writes the number.
    unsafe { GetWindowThreadProcessId(it, Some(&mut process)) };
    process
}

/// An old field for a password says so itself, also when nobody else does.
pub fn is_password(it: HWND) -> bool {
    const ES_PASSWORD: i32 = 0x20;
    !it.is_invalid() && kind(it) == Kind::Field && super::old::style(it) & ES_PASSWORD != 0
}

/// Controls of Windows itself, also under the names that .NET gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button,
    Field,
    Choice,
    List,
    Other,
}

pub fn kind(it: HWND) -> Kind {
    let class = class(it).to_lowercase();
    let class = class.strip_prefix("windowsforms10.").and_then(|c| c.split('.').next()).unwrap_or(&class);
    match class {
        "button" => Kind::Button,
        "edit" => Kind::Field,
        rich if rich.starts_with("richedit") => Kind::Field,
        "combobox" => Kind::Choice,
        "listbox" => Kind::List,
        _ => Kind::Other,
    }
}

/// How the program calls itself, or the name of its file.
fn program(it: HWND) -> String {
    let Some(path) = path(process(it)) else { return String::new() };
    let file = path.rsplit(['\\', '/']).next().unwrap_or(&path);
    described(&path).unwrap_or_else(|| file.trim_end_matches(".exe").to_owned())
}

pub fn path(process: u32) -> Option<String> {
    let mut buffer = [0; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: opens a process to ask for its name only, and closes it.
    unsafe {
        let it = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        QueryFullProcessImageNameW(*it, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length).ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

fn described(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: reads what stands about itself in a program's file; every pointer is into `data`, which lives on.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut words, mut count) = (std::ptr::null_mut(), 0);
        let languages = w!("\\VarFileInfo\\Translation");
        if !VerQueryValueW(data.as_ptr().cast(), languages, &mut words, &mut count).as_bool() || count < 4 {
            return None;
        }
        let (language, page) = (*words.cast::<u16>(), *words.cast::<u16>().add(1));
        let name = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &name, &mut words, &mut count).as_bool() || count < 2 {
            return None;
        }
        let words = String::from_utf16_lossy(std::slice::from_raw_parts(words.cast::<u16>(), count as usize - 1));
        let words = words.trim_end_matches('\0').trim();
        (!words.is_empty()).then(|| words.to_owned())
    }
}

/// How much a program may: 0x2000 for a usual one, 0x3000 with admin rights. One that does not say is above us.
fn rank(process: u32) -> u32 {
    let mut label = [0u64; 16];
    let mut token = Owned::<HANDLE>::default();
    // SAFETY: opens a process and its rights to ask, closes both; the label points into our own buffer.
    unsafe {
        let Ok(it) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return u32::MAX };
        let it = Owned::new(it);
        let (size, mut used) = (size_of_val(&label) as u32, 0);
        if OpenProcessToken(*it, TOKEN_QUERY, &mut *token).is_err()
            || GetTokenInformation(*token, TokenIntegrityLevel, Some(label.as_mut_ptr().cast()), size, &mut used)
                .is_err()
        {
            return u32::MAX;
        }
        let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        if count == 0 { u32::MAX } else { *GetSidSubAuthority(sid, u32::from(count) - 1) }
    }
}

pub fn answers(it: HWND, ms: u32) -> bool {
    // SAFETY: an empty message that nobody acts on.
    unsafe {
        let how = SMTO_ABORTIFHUNG | SMTO_BLOCK;
        !IsHungAppWindow(it).as_bool() && SendMessageTimeoutW(it, WM_NULL, WPARAM(0), LPARAM(0), how, ms, None).0 != 0
    }
}

/// How much the thread of this window has worked so far.
fn worked(it: HWND) -> Option<u64> {
    let mut cycles = 0;
    // SAFETY: opens a thread to ask for one number, and closes it.
    unsafe {
        let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, GetWindowThreadProcessId(it, None)).ok()?;
        QueryThreadCycleTime(*Owned::new(thread), &mut cycles).ok()?;
    }
    Some(cycles)
}

/// Waits until the program can hear at all. A step into one that hangs would happen much later, when nobody expects it.
/// One that works does not hang: it opens a dialog, say, on a computer that is full.
pub fn wait_for(it: HWND, line: &Line) -> Step<()> {
    const WORKS: Duration = Duration::from_secs(20);
    let (until, mut before, mut idle) = (Instant::now() + WORKS, worked(it), 0);
    while idle < 12 && Instant::now() < until {
        line.go()?;
        if answers(it, 400) {
            return Ok(());
        }
        if !is_there(it) {
            return Err("The window is closed.".into());
        }
        line.pause(Duration::from_millis(100))?;
        let now = worked(it);
        idle = if now > before { 0 } else { idle + 1 };
        before = now;
    }
    Err(No::Why("The program does not answer: it hangs or is very busy. Nothing was done. Wait and look again.".into()))
}
