//! Windows orders threads by a number: the class of their program and their own place in it. What a program is given here
//! below the usual is also given to all that it starts. Memory has a number too, which is left alone: with a full computer
//! Windows takes it from what stands low while that is using it, and a compiler then did a tenth.

use std::cell::Cell;
use std::time::Duration;

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH, D3DKMTSetProcessSchedulingPriorityClass,
};
use windows_sys::Wdk::System::Threading::{PROCESSINFOCLASS, ProcessIoPriority};
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, NTSTATUS, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgnIndirect, DeleteObject, GetWindowRgnBox, NULLREGION, RGN_DIFF, RGN_ERROR,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Memory::{
    QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, QUOTA_LIMITS_HARDWS_MIN_ENABLE,
    SetProcessWorkingSetSizeEx,
};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, AvSetMmThreadCharacteristicsW, BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess,
    GetCurrentProcessId, GetCurrentThread, GetThreadPriority, OpenProcess, POWER_REQUEST_CONTEXT_SIMPLE_STRING,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION,
    ProcessPowerThrottling, REASON_CONTEXT, REASON_CONTEXT_0, SetPriorityClass, SetProcessInformation,
    SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_NORMAL,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
};

use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    GW_HWNDPREV, GWL_EXSTYLE, GetMessageW, GetSystemMetrics, GetWindow, GetWindowLongW, IsIconic, IsWindowVisible,
    KillTimer, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, RegisterClassW, SM_REMOTESESSION, SetTimer,
    WINEVENT_OUTOFCONTEXT, WM_ENDSESSION, WM_POWERBROADCAST, WNDCLASSW, WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_POPUP,
};

#[link(name = "ntdll")]
unsafe extern "system" {
    /// In no header, but the only way to say this of another program.
    fn NtSetInformationProcess(it: HANDLE, what: PROCESSINFOCLASS, value: *const u32, long: u32) -> NTSTATUS;
    /// In no header either. What is in one asks for every thread of the computer, thousands of them.
    fn NtGetNextThread(of: HANDLE, last: HANDLE, ask: u32, how: u32, flags: u32, next: *mut HANDLE) -> NTSTATUS;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    /// Its header is one more feature for a single line. The usual clocks of Windows go on while it sleeps.
    fn QueryUnbiasedInterruptTime(time: *mut u64) -> i32;
}

pub fn awake_for() -> Duration {
    let mut time = 0;
    // SAFETY: it writes one number, in steps of 100 ns.
    unsafe { QueryUnbiasedInterruptTime(&raw mut time) };
    Duration::from_nanos(time.saturating_mul(100))
}

/// All that run: number, who started it, name in small letters without its end.
pub fn programs() -> Option<Vec<(u32, u32, String)>> {
    let mut all = vec![];
    each(|id, parent, name| {
        all.push((id, parent, called(name)));
        true
    })?;
    Some(all)
}

/// Whether one runs that this one started and that counts, by its number and its name. Of all the others nobody reads the
/// name.
pub fn started(by: u32, counts: impl Fn(u32, &str) -> bool) -> bool {
    let mut found = false;
    let looked = each(|id, parent, name| {
        found = parent == by && counts(id, &called(name));
        !found
    });
    looked.is_some() && found
}

fn called(name: &[u16]) -> String {
    let long = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..long]).to_lowercase().trim_end_matches(".exe").into()
}

/// Shows each program that runs, as long as `goes_on` wants more: its number, who started it and its name.
fn each(mut goes_on: impl FnMut(u32, u32, &[u16]) -> bool) -> Option<()> {
    // SAFETY: plain numbers and letters, for which zero is a value; the size is said as the call wants it, and the handle is
    // closed once.
    unsafe {
        let now = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if now == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut it: PROCESSENTRY32W = std::mem::zeroed();
        it.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(now, &raw mut it);
        while more != 0 && goes_on(it.th32ProcessID, it.th32ParentProcessID, &it.szExeFile) {
            more = Process32NextW(now, &raw mut it);
        }
        CloseHandle(now);
    }
    Some(())
}

pub fn behind(pid: u32) {
    // SAFETY: the handle is checked and closed; each value has the size and type its call asks for.
    unsafe {
        let it = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if it.is_null() {
            return;
        }
        SetPriorityClass(it, BELOW_NORMAL_PRIORITY_CLASS);
        // `IoPriorityLow`: behind the usual, but not only when the disk has nothing else to do.
        NtSetInformationProcess(it, ProcessIoPriority, &1, 4);
        CloseHandle(it);
    }
}

/// What a window with a few talks uses. It is not taken when the window uses less.
const SHARE: usize = 192 << 20;

/// The program that draws asks the graphics card first, too. The highest class but one, which needs no rights. And what
/// it has in memory stays there up to its share, so that it is there at once after a rest.
pub fn draws() {
    // SAFETY: this program and this thread, which need no handle of their own; the name ends with a zero.
    unsafe {
        full_speed();
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH);
        keeps(true);
        let name: Vec<u16> = "Playback\0".encode_utf16().collect();
        if AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut 0).is_null() {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }
}

/// Whether Windows leaves the program its share when memory is short.
fn keeps(it: bool) {
    let least = if it { QUOTA_LIMITS_HARDWS_MIN_ENABLE } else { QUOTA_LIMITS_HARDWS_MIN_DISABLE };
    // SAFETY: this program, which needs no handle of its own.
    unsafe {
        SetProcessWorkingSetSizeEx(GetCurrentProcess(), SHARE, 2 * SHARE, least | QUOTA_LIMITS_HARDWS_MAX_DISABLE);
    }
}

thread_local! {
    /// How long a window is small before others may have its share, and the clock that waits for that.
    static SMALL: Cell<(u32, usize)> = const { Cell::new((0, 0)) };
}

/// Windows says it to the thread that asked, and until then nothing wakes the program.
pub fn lends(after: Duration) {
    SMALL.set((after.as_millis() as u32, 0));
    // SAFETY: a function of this program that stays, for the windows of this program only.
    unsafe {
        let (from, to) = (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND);
        let ours = GetCurrentProcessId();
        SetWinEventHook(from, to, std::ptr::null_mut(), Some(small), ours, 0, WINEVENT_OUTOFCONTEXT);
    }
}

unsafe extern "system" fn small(_: HWINEVENTHOOK, what: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let (after, waits) = SMALL.get();
    // SAFETY: a clock of this thread that belongs to no window; one that is gone is no harm.
    let next = unsafe {
        if waits != 0 {
            KillTimer(std::ptr::null_mut(), waits);
        }
        if what == EVENT_SYSTEM_MINIMIZESTART { SetTimer(std::ptr::null_mut(), 0, after, Some(long)) } else { 0 }
    };
    SMALL.set((after, next));
    if what == EVENT_SYSTEM_MINIMIZEEND {
        keeps(true);
    }
}

unsafe extern "system" fn long(_: HWND, _: u32, clock: usize, _: u32) {
    // SAFETY: the clock that calls this.
    unsafe { KillTimer(std::ptr::null_mut(), clock) };
    SMALL.set((SMALL.get().0, 0));
    keeps(false);
}

pub fn brings() {
    // SAFETY: as above.
    unsafe {
        full_speed();
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

pub fn lifts() -> usize {
    const ASK: u32 = THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_LIMITED_INFORMATION;
    let (mut last, mut many): (HANDLE, _) = (std::ptr::null_mut(), 0);
    // SAFETY: only this program is asked for; each handle is closed after the next one was found from it.
    unsafe {
        loop {
            let mut next = std::ptr::null_mut();
            let found = NtGetNextThread(GetCurrentProcess(), last, ASK, 0, 0, &mut next) >= 0;
            if !last.is_null() {
                CloseHandle(last);
            }
            if !found {
                return many;
            }
            if GetThreadPriority(next) == THREAD_PRIORITY_IDLE {
                SetThreadPriority(next, THREAD_PRIORITY_NORMAL);
                many += 1;
            }
            last = next;
        }
    }
}

/// Windows slows down a program whose window is not in front, and makes its clocks coarse. Not this one.
unsafe fn full_speed() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    // SAFETY: the value has the size and type the call asks for.
    unsafe {
        let long = size_of_val(&state) as u32;
        SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const state).cast(), long);
    }
}

pub fn saves_power() -> bool {
    // SAFETY: zeros are a valid value, and the system fills it in.
    unsafe {
        let mut now: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut now) != 0 && now.SystemStatusFlag == 1
    }
}

/// A computer that does not know it has no battery.
pub fn on_power() -> bool {
    // SAFETY: zeros are a valid value, and the system fills it in.
    unsafe {
        let mut now: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut now) == 0 || now.ACLineStatus != 0
    }
}

/// Windows tells windows only, so this is one that nobody sees. One for words alone would hear neither.
pub fn turns() {
    let hears = || {
        let name: Vec<u16> = "NovaTurns\0".encode_utf16().collect();
        // SAFETY: zeros are a valid class and a valid message, the name lives as long as the loop, and all is of this thread.
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(turned), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&class);
            let (none, no) = (std::ptr::null_mut(), std::ptr::null());
            if CreateWindowExW(0, name.as_ptr(), no, WS_POPUP, 0, 0, 0, 0, none, none, none, no.cast()).is_null() {
                return;
            }
            let mut said: MSG = std::mem::zeroed();
            while GetMessageW(&mut said, none, 0, 0) > 0 {
                DispatchMessageW(&said);
            }
        }
    };
    let _ = std::thread::Builder::new().name("turns".into()).spawn(hears);
}

unsafe extern "system" fn turned(window: HWND, what: u32, how: WPARAM, more: LPARAM) -> LRESULT {
    match (what, how as u32) {
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => crate::turned(crate::Turn::Goes),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => crate::turned(crate::Turn::Back),
        // Zero: somebody kept the computer from ending.
        (WM_ENDSESSION, 1..) => crate::turned(crate::Turn::Goes),
        _ => {}
    }
    // SAFETY: what the system called this with.
    unsafe { DefWindowProcW(window, what, how, more) }
}

pub struct Awake(HANDLE);

// SAFETY: a request belongs to the program and to none of its threads.
unsafe impl Send for Awake {}

pub fn awake() -> Option<Awake> {
    let mut why: Vec<u16> = "An agent is working in Nova\0".encode_utf16().collect();
    let why = REASON_CONTEXT {
        Version: 0,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() },
    };
    // SAFETY: the words live until the call returns, and end with a zero.
    let it = unsafe { PowerCreateRequest(&why) };
    if it.is_null() || it == INVALID_HANDLE_VALUE {
        return None;
    }
    let it = Awake(it);
    // SAFETY: the request that was just made.
    (unsafe { PowerSetRequest(it.0, PowerRequestSystemRequired) } != 0).then_some(it)
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: what `awake` made, closed once. What was asked with it ends then.
        unsafe { CloseHandle(self.0) };
    }
}

/// Windows answers the plain question wrongly where the session has a graphics card of its own. There it counts whether the
/// session is the one that the screen of this computer shows, as Microsoft says it.
pub fn remote() -> bool {
    // SAFETY: a plain question.
    if unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0 {
        return true;
    }
    let (mut ours, mut shown, mut long) = (0u32, 0u32, size_of::<u32>() as u32);
    let names = [r"SYSTEM\CurrentControlSet\Control\Terminal Server", "GlassSessionId"]
        .map(|it| it.encode_utf16().chain([0]).collect::<Vec<_>>());
    let [folder, name] = &names;
    // SAFETY: both names end with a zero, and the system writes no more than the size it is told.
    let known = unsafe {
        let (shown, kind) = ((&raw mut shown).cast(), std::ptr::null_mut());
        ProcessIdToSessionId(GetCurrentProcessId(), &mut ours) != 0
            && RegGetValueW(
                HKEY_LOCAL_MACHINE,
                folder.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                kind,
                shown,
                &mut long,
            ) == 0
    };
    elsewhere(ours, known.then_some(shown))
}

/// Whether this session is another than the one on the screen here. The one of the services has no screen at all.
fn elsewhere(ours: u32, shown: Option<u32>) -> bool {
    ours != 0 && shown.is_some_and(|shown| ours != shown)
}

/// What the person chose themselves lies here. What Remote Desktop makes of it for a session lies in a place of its own.
fn chosen() -> Option<[u8; 8]> {
    let (mut mask, mut long) = ([0u8; 8], 8u32);
    let names =
        [r"Control Panel\Desktop", "UserPreferencesMask"].map(|it| it.encode_utf16().chain([0]).collect::<Vec<_>>());
    let [folder, name] = &names;
    // SAFETY: both names end with a zero, and the system writes no more than the size it is told.
    let no = unsafe {
        let (mask, kind) = ((&raw mut mask).cast(), std::ptr::null_mut());
        RegGetValueW(HKEY_CURRENT_USER, folder.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, kind, mask, &mut long)
    };
    (no == 0 && long == 8).then_some(mask)
}

pub fn less_motion(system: bool) -> bool {
    less(system, chosen())
}

/// `SPI_GETCLIENTAREAANIMATION` is bit 33 of the mask. When nobody knows what they chose, what the system says counts.
fn less(system: bool, chosen: Option<[u8; 8]>) -> bool {
    system && chosen.is_none_or(|it| it[4] & 2 == 0)
}

/// Windows tells nobody that others lie over a window, so this looks at each one above it. What may let something
/// through counts as nothing.
pub fn covered(window: isize) -> bool {
    let window = window as HWND;
    // SAFETY: plain questions about windows, which say no when one is gone. Both regions are given back.
    unsafe {
        if IsIconic(window) != 0 {
            return true;
        }
        let Some(ours) = room(window) else { return false };
        let left = CreateRectRgnIndirect(&ours);
        let (mut above, mut open) = (GetWindow(window, GW_HWNDPREV), true);
        while open && !above.is_null() {
            if let Some(its) = room(above).filter(|_| hides(above)) {
                let its = CreateRectRgnIndirect(&its);
                open = CombineRgn(left, left, its, RGN_DIFF) != NULLREGION;
                DeleteObject(its);
            }
            above = GetWindow(above, GW_HWNDPREV);
        }
        DeleteObject(left);
        !open
    }
}

/// Without the invisible edge.
unsafe fn room(window: HWND) -> Option<RECT> {
    let mut room = RECT::default();
    let long = size_of_val(&room) as u32;
    // SAFETY: the value has the size and type the call asks for.
    let no = unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut room).cast(), long) };
    (no == 0 && room.right > room.left && room.bottom > room.top).then_some(room)
}

unsafe fn hides(window: HWND) -> bool {
    let (mut cloaked, mut shape) = (0u32, RECT::default());
    // SAFETY: as above.
    unsafe {
        IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == 0
            && GetWindowRgnBox(window, &mut shape) == RGN_ERROR
            && DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4) == 0
            && cloaked == 0
    }
}

pub struct Work;

pub fn work() -> Work {
    Work
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both as they lay on a computer on 29 December 2026, while somebody sat at it over Remote Desktop.
    const CHOSEN: [u8; 8] = [0x9e, 0x1e, 0x03, 0x80, 0x12, 0, 0, 0];
    const OF_THE_SESSION: [u8; 8] = [0x90, 0x04, 0x03, 0x80, 0x10, 0, 0, 0];

    #[test]
    fn a_session_that_the_screen_here_does_not_show_is_seen_from_another_computer() {
        assert!(elsewhere(2, Some(1)));
        assert!(!elsewhere(1, Some(1)) && !elsewhere(0, Some(1)) && !elsewhere(1, None));
        // Whoever runs this one, the question has an answer.
        remote();
    }

    #[test]
    fn remote_desktop_does_not_choose_less_movement_for_the_person() {
        assert!(!less(true, Some(CHOSEN)), "the session says it, and the person did not");
        assert!(less(true, Some(OF_THE_SESSION)), "who chose it keeps it");
        assert!(less(true, None), "nobody knows what they chose");
        // At the screen itself, before and after: the same answer.
        assert!(!less(false, Some(CHOSEN)) && !less(false, None));
    }

    #[test]
    fn what_the_person_chose_can_be_read() {
        assert!(chosen().is_some());
    }
}
