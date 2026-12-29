//! The thread that watches while a window is lent: for the person's hand on it, for its end, and for where it is, so
//! that the frame and the pill stay with it.
//!
//! It is a thread of its own, so that taking back works also when Nova's window is busy or the lent program hangs. It
//! hears the raw mouse and keys only while an agent has a window, asks only whether a key went down in that window, and
//! keeps nothing. What Nova does itself carries a mark (`OURS`); everything else is the person.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::sync::mpsc::channel;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Owned, PCWSTR};

use super::looks::Does;
use super::paint::Paper;
use super::show::Show;
use super::{finger, frame, list};
use crate::lend::Inner;
use crate::line::Shared;
use crate::{End, Holder, News};

/// What our own presses carry.
pub const OURS: usize = 0x4e6f_7661;
/// Something is held by somebody else now, lent or given back.
const CHANGED: u32 = WM_APP;
const ENDS: u32 = WM_APP + 1;
/// To the thread itself: a letter was written that no key made.
const WROTE: u32 = WM_APP + 2;
/// Something new for the pointer or the pill.
const STIRS: u32 = WM_APP + 3;
/// Now and then, only while an agent has a window: is its time over, is it still where it was.
const BEAT: u32 = 200;
/// So many ms the agent waits until the person is heard. On a computer that is full this thread comes late, and an agent
/// that waits is better than one that is told that nothing was done.
const HEARS: u32 = 10_000;
/// A window that comes to the front so soon after a finger was brought there by it.
const FINGER: Duration = Duration::from_millis(300);

/// Presses of any button, and the wheel in both directions.
const PRESSES: u32 = RI_MOUSE_LEFT_BUTTON_DOWN
    | RI_MOUSE_RIGHT_BUTTON_DOWN
    | RI_MOUSE_MIDDLE_BUTTON_DOWN
    | RI_MOUSE_BUTTON_4_DOWN
    | RI_MOUSE_BUTTON_5_DOWN
    | RI_MOUSE_WHEEL
    | RI_MOUSE_HWHEEL;

/// The way to the thread.
pub struct Watch(isize);

impl Watch {
    pub fn start(inner: Weak<Inner>) -> Option<Self> {
        let (tell, window) = channel();
        std::thread::spawn(move || live(inner, |window| _ = tell.send(window.0 as isize)));
        window.recv().ok().map(Self)
    }

    pub fn look_again(&self) {
        tell(self.0, CHANGED);
    }

    /// To be asked without holding anything that this thread may need for its answer.
    pub fn ear(&self) -> Ear {
        Ear(self.0)
    }
}

pub struct Ear(isize);

impl Ear {
    /// True once it hears the person. Nothing may be done in a window before that.
    pub fn hears(&self) -> bool {
        let mut hears = 0;
        // SAFETY: a question to our own window.
        unsafe {
            let (it, none) = (HWND(self.0 as *mut _), LPARAM(0));
            SendMessageTimeoutW(it, CHANGED, WPARAM(0), none, SMTO_BLOCK, HEARS, Some(&raw mut hears)).0 != 0
                && hears == 1
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        tell(self.0, ENDS);
    }
}

/// To the window of the thread that watches. It hears it with its next messages.
fn tell(window: isize, what: u32) {
    // SAFETY: a number to our own window.
    let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), what, WPARAM(0), LPARAM(0)) };
}

/// One lent window as this thread knows it.
struct Lent {
    shared: Arc<Shared>,
    root: HWND,
    _hooks: [Owned<HWINEVENTHOOK>; 3],
    process: Owned<HANDLE>,
    /// Only while an agent has it.
    show: Option<Show>,
    small: bool,
}

struct Here {
    inner: Weak<Inner>,
    window: HWND,
    lent: Vec<Lent>,
    /// The raw mouse and keys come to us.
    hears: bool,
    front: Option<Owned<HWINEVENTHOOK>>,
    letters: Option<Owned<HHOOK>>,
    /// When a finger or a pen lay on last.
    finger: Option<Instant>,
    /// A program with more rights is in front. While it is, Windows keeps the person's keys from us.
    high: bool,
    /// Rings for the next picture of the screen, only while something moves.
    clock: HANDLE,
    paper: Option<Paper>,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}

fn here(does: impl FnOnce(&mut Here)) {
    HERE.with(|here| {
        // Windows can call us while we are in one of its calls. What it tells then comes again with the next beat.
        if let Ok(mut here) = here.try_borrow_mut()
            && let Some(here) = here.as_mut()
        {
            does(here);
        }
    });
}

fn live(inner: Weak<Inner>, ready: impl FnOnce(HWND)) {
    let class = HSTRING::from("nova-windows-watch");
    // SAFETY: a window of this thread that is never shown; everything is given back below.
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hears),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        });
        let (style, none) = (WINDOW_STYLE(0), WINDOW_EX_STYLE(0));
        let window = CreateWindowExW(none, &class, None, style, 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None);
        let Ok(window) = window else { return };
        let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        // The usual clock of Windows is too coarse for pictures.
        let how = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        let clock = CreateWaitableTimerExW(None, None, how, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0));
        let Ok(clock) = clock else { return };
        let (hears, high) = (false, false);
        let (front, letters, finger, paper) = (None, None, None, None);
        HERE.set(Some(Here { inner, window, lent: vec![], hears, front, letters, finger, high, clock, paper }));
        ready(window);
        let mut message = MSG::default();
        'live: loop {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    break 'live;
                }
                match message.message {
                    WROTE => here(Here::typed),
                    _ => _ = DispatchMessageW(&message),
                }
            }
            // A program that is killed says nothing. Its handle does.
            let mut programs = vec![];
            here(|here| programs = here.lent.iter().map(|l| *l.process).filter(|p| !p.is_invalid()).collect());
            programs.push(clock);
            let woke = MsgWaitForMultipleObjects(Some(&programs), false, INFINITE, QS_ALLINPUT);
            match (woke.0 as usize + 1).cmp(&programs.len()) {
                Ordering::Less => here(Here::look_for_ends),
                Ordering::Equal => here(Here::tick),
                Ordering::Greater => {}
            }
        }
        here(|here| {
            here.lent.clear();
            here.listen(false);
        });
        HERE.set(None);
        let _ = CloseHandle(clock);
        let _ = WTSUnRegisterSessionNotification(window);
        let _ = DestroyWindow(window);
    }
}

unsafe extern "system" fn hears(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_INPUT => {
            here(|here| here.heard(HRAWINPUT(l.0 as *mut _)));
            // SAFETY: Windows wants its own part done, too.
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
        CHANGED => {
            let mut hears = false;
            here(|here| {
                here.look_again();
                hears = here.hears;
            });
            return LRESULT(isize::from(hears));
        }
        STIRS => here(Here::stirs),
        WM_TIMER => here(Here::beat),
        WM_WTSSESSION_CHANGE if w.0 as u32 == WTS_SESSION_LOCK => here(Here::locked),
        // SAFETY: ends this thread's own loop.
        ENDS => unsafe { PostQuitMessage(0) },
        // SAFETY: Windows calls this with a live window of this thread.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

/// The pill. It never takes the keyboard, so nothing changes for the window that one is in.
unsafe extern "system" fn presses(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
    match message {
        WM_MOUSEMOVE => {
            let mut leaves = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: it,
                ..Default::default()
            };
            // SAFETY: asks to hear when the pointer leaves our own window.
            let _ = unsafe { TrackMouseEvent(&mut leaves) };
            here(|here| here.hovers(it, Some(at)));
        }
        WM_MOUSELEAVE => here(|here| here.hovers(it, None)),
        // A mouse is heard before this. A finger or a pen is not.
        WM_LBUTTONDOWN => here(|here| here.pill_pressed(it, at)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            // SAFETY: a pointer of Windows itself.
            unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
            return LRESULT(1);
        }
        // SAFETY: Windows calls this with a live window of this thread.
        _ => return unsafe { DefWindowProcW(it, message, w, l) },
    }
    LRESULT(0)
}

unsafe extern "system" fn happened(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_DESKTOPSWITCH {
        if is_locked() {
            here(Here::locked);
        }
    } else if event == EVENT_SYSTEM_FOREGROUND {
        here(|here| here.in_front(window));
    } else if object == OBJID_WINDOW.0 && child == 0 {
        here(|here| {
            if event == EVENT_OBJECT_DESTROY {
                here.look_for_ends();
            }
            // A window as a whole, or a dialog that is not there any more.
            if event == EVENT_OBJECT_DESTROY || list::is_top(window) {
                here.follow(event != EVENT_OBJECT_LOCATIONCHANGE);
            }
        });
    }
}

/// The keyboard on the screen, dictation and the picker for signs write letters without a key. Of those there is no raw
/// input, and only here they can be heard. Every key passes, so this does next to nothing.
unsafe extern "system" fn passes(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    // SAFETY: Windows gives a live one of these with this kind of hook, and wants it passed on.
    unsafe {
        if code == HC_ACTION as i32 && what.0 as u32 == WM_KEYDOWN {
            let key = &*(about.0 as *const KBDLLHOOKSTRUCT);
            if key.vkCode == u32::from(VK_PACKET.0) && key.dwExtraInfo != OURS {
                let _ = PostThreadMessageW(GetCurrentThreadId(), WROTE, WPARAM(0), LPARAM(0));
            }
        }
        CallNextHookEx(None, code, what, about)
    }
}

impl Here {
    fn look_again(&mut self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let now = inner.all();
        self.lent.retain(|l| now.iter().any(|s| s.id == l.shared.id));
        for shared in now {
            if !self.lent.iter().any(|l| l.shared.id == shared.id) {
                self.lent.push(Lent::new(shared, self.window));
            }
        }
        // What the pill is drawn with takes longest, so it is there before the first thing that an agent wants.
        if self.paper.is_none() && !self.lent.is_empty() {
            self.paper = Paper::new(inner.letters.get().copied()).ok();
        }
        let mut any = false;
        for lent in &mut self.lent {
            let held = matches!(lent.shared.board().holder, Holder::Agent(_));
            any |= held;
            if !held {
                lent.show = None;
            } else if lent.show.is_none() {
                lent.show = Show::new(lent.root, Some(presses));
                if let (Some(show), Some(paper)) = (&mut lent.show, &self.paper) {
                    show.warms(paper);
                }
            }
        }
        self.follow(true);
        self.listen(any);
        self.look_for_ends();
    }

    /// The raw mouse, keys, fingers and pens come here, or not any more.
    fn listen(&mut self, on: bool) {
        // Asked for again each time: only one window of a program gets them, and a toolkit may have asked meanwhile.
        if !on && !self.hears {
            return;
        }
        let (how, to) = if on { (RIDEV_INPUTSINK, self.window) } else { (RIDEV_REMOVE, HWND::default()) };
        let one = |page, usage| RAWINPUTDEVICE { usUsagePage: page, usUsage: usage, dwFlags: how, hwndTarget: to };
        let all = [one(1, 2), one(1, 6), one(finger::PAGE, finger::TOUCH), one(finger::PAGE, finger::PEN)];
        let size = size_of::<RAWINPUTDEVICE>() as u32;
        // SAFETY: asks for the mouse (2) and the keys (6) of this session for our own window; hooks come to this thread.
        unsafe {
            self.hears = RegisterRawInputDevices(&all, size).is_ok() && on;
            if on {
                SetTimer(Some(self.window), 1, BEAT, None);
                self.front.get_or_insert_with(|| hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH, 0));
                if self.letters.is_none() {
                    let me = GetModuleHandleW(None).ok().map(Into::into);
                    self.letters = SetWindowsHookExW(WH_KEYBOARD_LL, Some(passes), me, 0).ok().map(|h| Owned::new(h));
                }
            } else {
                let _ = KillTimer(Some(self.window), 1);
                self.front = None;
                self.letters = None;
            }
        }
    }

    fn heard(&mut self, input: HRAWINPUT) {
        let (mut raw, mut about) = (RAWINPUT::default(), RAWINPUTHEADER::default());
        let head = size_of::<RAWINPUTHEADER>() as u32;
        let (mut size, mut long) = (size_of::<RAWINPUT>() as u32, head);
        // SAFETY: Windows fills the head, and one of the two that it names.
        unsafe {
            GetRawInputData(input, RID_HEADER, Some((&raw mut about).cast()), &mut long, head);
            if about.dwType == RIM_TYPEHID.0 {
                if finger::lies_on(input, &about) {
                    self.touched();
                }
                return;
            }
            if GetRawInputData(input, RID_INPUT, Some((&raw mut raw).cast()), &mut size, head) == u32::MAX {
                return;
            }
            if raw.header.dwType == RIM_TYPEMOUSE.0 {
                let mouse = raw.data.mouse;
                if mouse.ulExtraInformation as usize == OURS {
                    return;
                }
                if u32::from(mouse.Anonymous.Anonymous.usButtonFlags) & PRESSES != 0 {
                    self.pressed();
                } else if mouse.lLastX.abs() + mouse.lLastY.abs() > 2 {
                    self.lent.iter().for_each(|l| l.shared.person_moved());
                }
            } else if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                let key = raw.data.keyboard;
                if key.ExtraInformation as usize != OURS && u32::from(key.Flags) & RI_KEY_BREAK == 0 && works(key.VKey)
                {
                    self.typed();
                }
            }
        }
    }

    fn pressed(&mut self) {
        let mut at = POINT::default();
        // SAFETY: two questions about the person's pointer.
        let under = unsafe {
            let _ = GetCursorPos(&mut at);
            GetAncestor(WindowFromPoint(at), GA_ROOT)
        };
        for lent in self.held() {
            // While it asks for the mouse the pill has two answers, and hears itself which.
            let room = list::plain_room(under);
            let means = |show: &Show| {
                show.is_pill(under) && show.means((at.x - room.left, at.y - room.top)) == Some(Does::TakeBack)
            };
            let pill = lent.show.as_ref().is_some_and(means);
            if pill || list::belongs(under, lent.root) {
                self.take(lent);
            }
        }
    }

    fn typed(&mut self) {
        // SAFETY: a question.
        let front = unsafe { GetForegroundWindow() };
        self.held().filter(|l| list::belongs(front, l.root)).for_each(|l| self.take(l));
    }

    /// A finger does not say in which window it is. That comes to the front, or is there already. While the pill asks, a
    /// finger may be on its answer, and the agent waits.
    fn touched(&mut self) {
        self.finger = Some(Instant::now());
        // SAFETY: a question.
        let front = unsafe { GetForegroundWindow() };
        let asks = |l: &Lent| l.shared.board().asks_mouse.is_some();
        self.held().filter(|l| list::belongs(front, l.root) && !asks(l)).for_each(|l| self.take(l));
    }

    fn held(&self) -> impl Iterator<Item = &Lent> {
        self.lent.iter().filter(|l| l.show.is_some())
    }

    /// The agent hears it and nothing more is done, now. The frame goes with the next message.
    fn take(&self, lent: &Lent) {
        lent.shared.hold(Holder::Person, End::Taken);
        self.changed();
    }

    /// A press that brings the window to the front from behind a program with admin rights is one we may not have heard. And
    /// a finger that does was heard before.
    fn in_front(&mut self, window: HWND) {
        let person = self.high || self.finger.is_some_and(|at| at.elapsed() < FINGER);
        for lent in self.held().filter(|l| person && list::belongs(window, l.root) && !l.shared.is_stepping()) {
            self.take(lent);
        }
        self.follow(true);
        self.high = list::is_above_us(window);
    }

    fn locked(&mut self) {
        self.inner.upgrade().iter().for_each(|inner| inner.locks());
        self.changed();
    }

    fn look_for_ends(&mut self) {
        self.lent.retain(|l| list::is_there(l.root));
        self.inner.upgrade().iter().for_each(|inner| inner.beats(|it| list::is_there(list::window(it))));
    }

    fn beat(&mut self) {
        self.look_for_ends();
        self.follow(true);
    }

    /// Something is new on a board. An agent that asks the person to go on gives the window away by itself, without a word
    /// of the person that would come here.
    fn stirs(&mut self) {
        let agents = |lent: &Lent| matches!(lent.shared.board().holder, Holder::Agent(_));
        if self.lent.iter().any(|lent| agents(lent) != lent.show.is_some()) {
            self.look_again();
        } else {
            self.follow(false);
        }
    }

    /// Everything that belongs to the windows goes where they are now, and shows what is on their boards. `order`: another
    /// window may lie between, or a dialog has come or gone.
    fn follow(&mut self, order: bool) {
        let Some(inner) = self.inner.upgrade() else { return };
        let mut moves = false;
        for lent in &mut self.lent {
            let small = list::is_small(lent.root);
            if std::mem::replace(&mut lent.small, small) != small {
                lent.shared.tell(News::Small(small));
            }
            if let (Some(show), Some(paper)) = (&mut lent.show, &self.paper) {
                show.follow(paper, &lent.shared, &frame::screen(lent.root), order);
                moves |= !show.rests();
            }
            if let Some(stage) = inner.stages().get_mut(&lent.shared.id) {
                stage.hears(lent.show.as_ref().and_then(Show::work), lent.show.as_ref().map(Show::seen));
                stage.looks(false);
                moves |= !stage.rests();
            }
        }
        if moves {
            self.waits_for_a_picture();
        }
    }

    /// The next picture of what moves.
    fn tick(&mut self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let mut moves = false;
        for lent in &mut self.lent {
            if let (Some(show), Some(paper)) = (&mut lent.show, &self.paper)
                && !show.rests()
            {
                show.step(paper, &lent.shared);
                moves |= !show.rests();
            }
            if let Some(stage) = inner.stages().get_mut(&lent.shared.id) {
                stage.hears(lent.show.as_ref().and_then(Show::work), lent.show.as_ref().map(Show::seen));
                stage.step();
                moves |= !stage.rests();
            }
        }
        if moves {
            self.waits_for_a_picture();
        }
    }

    /// Right after the screen has shown one, so that the next has all of the time until then. A screen that is faster than
    /// one can see gets every second or third: each time a window goes, all of Windows waits for a moment, and with it the
    /// agent that reads.
    fn waits_for_a_picture(&self) {
        let mut about = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
        let (mut now, mut second) = (0, 0);
        // SAFETY: questions, and a clock of ours.
        unsafe {
            let _ = QueryPerformanceCounter(&mut now);
            let _ = QueryPerformanceFrequency(&mut second);
            let known = DwmGetCompositionTimingInfo(HWND::default(), &mut about).is_ok();
            let (last, each) = (about.qpcVBlank as i64, about.qpcRefreshPeriod as i64);
            let left = if known && each > 0 && second > 0 {
                let skips = (second - 1) / (110 * each);
                (each - (now - last).rem_euclid(each) + skips * each) * 10_000_000 / second + 3_000
            } else {
                160_000
            };
            let _ = SetWaitableTimer(self.clock, &-left, 0, None, None, false);
        }
    }

    fn hovers(&mut self, pill: HWND, at: Option<(i32, i32)>) {
        let show = self.lent.iter_mut().filter_map(|l| l.show.as_mut()).find(|show| show.is_pill(pill));
        if show.is_some_and(|show| show.hovers(at)) {
            self.follow(false);
        }
    }

    fn pill_pressed(&mut self, pill: HWND, at: (i32, i32)) {
        let of = |lent: &&Lent| lent.show.as_ref().is_some_and(|show| show.is_pill(pill));
        let Some(lent) = self.lent.iter().find(of) else { return };
        match lent.show.as_ref().and_then(|show| show.means(at)) {
            Some(Does::TakeBack) => self.take(lent),
            Some(Does::Mouse(yes)) => lent.shared.note(|board| board.mouse = Some(yes)),
            None => {}
        }
    }

    fn changed(&self) {
        tell(self.window.0 as isize, CHANGED);
    }
}

impl Lent {
    fn new(shared: Arc<Shared>, watch: HWND) -> Self {
        let root = list::window(shared.window);
        let of = list::process(root);
        // SAFETY: only to hear when it ends. Owned releases the handle with this lend.
        let process = unsafe { Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, of).unwrap_or_default()) };
        let watch = watch.0 as isize;
        let _ = shared.stir.set(Box::new(move || tell(watch, STIRS)));
        let hooks = [
            hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER, of),
            hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, of),
            hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, of),
        ];
        Self { shared, root, process, _hooks: hooks, show: None, small: false }
    }
}

fn hook(from: u32, to: u32, process: u32) -> Owned<HWINEVENTHOOK> {
    // SAFETY: what happens comes to this thread's own loop, not into the other program.
    unsafe { Owned::new(SetWinEventHook(from, to, None, Some(happened), process, 0, WINEVENT_OUTOFCONTEXT)) }
}

/// Keys that do something in a window. Those that are only held with others, or go to the system, do not.
fn works(key: u16) -> bool {
    // SAFETY: a question about keys that are held.
    let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    match VIRTUAL_KEY(key) {
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_CAPITAL | VK_NUMLOCK | VK_SCROLL | VK_SNAPSHOT => {
            false
        }
        VK_TAB if held(VK_MENU) => false,
        VIRTUAL_KEY(0 | 0xff | 0xad..=0xb7) => false,
        _ => !held(VK_LWIN) && !held(VK_RWIN),
    }
}

/// Another desktop has the screen: it is locked, or Windows itself asks for a password.
pub fn is_locked() -> bool {
    // SAFETY: opens the desktop only to see whether it lets us, and closes it.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(desktop) => {
                let _ = CloseDesktop(desktop);
                false
            }
            Err(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LentId, WindowId};

    /// A window comes to the front, with a finger so many ms before or none, and with a program before it that has admin
    /// rights or not. Who has it then?
    fn after(finger: Option<u64>, high: bool, agent: Holder) -> Holder {
        let class = HSTRING::from("nova-windows-test");
        let root = frame::small(&class, &class, Some(frame::nothing), true).expect("a window");
        let id = LentId(uuid::Uuid::now_v7());
        let shared = Arc::new(Shared::new(id, WindowId(root.0 as usize), Arc::new(|_, _| ())));
        shared.hold(agent, End::Done);
        let mut lent = Lent::new(shared.clone(), HWND::default());
        lent.show = Show::new(root, Some(frame::nothing));
        let mut here = Here {
            inner: Weak::new(),
            window: HWND::default(),
            lent: vec![lent],
            hears: true,
            front: None,
            letters: None,
            finger: finger.map(|ms| Instant::now() - Duration::from_millis(ms)),
            high,
            clock: HANDLE::default(),
            paper: None,
        };
        here.in_front(root);
        assert!(!here.high, "the lent window has no such rights");
        shared.board().holder
    }

    /// Without one of the two it is the agent's own doing, or a program's.
    #[test]
    fn a_finger_or_a_press_that_was_not_heard_brings_the_window_to_the_front_and_takes_it_back() {
        let agent = Holder::Agent(uuid::Uuid::now_v7());
        assert_eq!(after(Some(0), false, agent), Holder::Person, "a finger");
        assert_eq!(after(None, true, agent), Holder::Person, "a press on it from a program with admin rights");
        assert_eq!(after(Some(2000), false, agent), agent, "a finger long ago");
        assert_eq!(after(None, false, agent), agent, "nobody");
    }
}
