//! The app closed by itself three times in one afternoon (crash.log, 2026-12-02, 0.2.2): "RefCell already borrowed:
//! attempted mutable App borrow at async_context.rs:66 (and :178); existing mutable borrow group began at
//! window.rs:2073", under `NtUserDispatchMessage`. The Preview creates its WebView2 child inside a frame draw, which holds
//! the app (window.rs:2073); WebView2's creation pumps messages, and that nested loop ran a queued foreground task, which
//! took the app the draw still held. Any message loop nested in app code does this (a COM call, a native child window, a
//! modal loop), and not only for tasks: every message the platform answers by calling into the app.
//!
//! A real GPUI app. Each case holds the app (the launch closure does, as a draw does), delivers one such message the
//! way a nested loop would, checks nothing took the app meanwhile, and then that what waited ran once the holder let go.
//! One app per process, so each case runs in a process of its own.
#[cfg(windows)]
fn main() {
    // The runner lists a test program before it runs it (`--list --format terse`, then again with `--ignored`):
    // answer with the case names and start no app. It then runs each by name.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            for (name, _) in win::CASES {
                println!("{name}: test");
            }
        }
        return;
    }
    match args.iter().find_map(|a| win::CASES.iter().find(|(name, _)| *name == a.as_str())) {
        Some((_, case)) => win::run(*case),
        // `cargo test` names no case: each runs in a process of its own.
        None => win::run_all(),
    }
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gpui::{AppContext, App, IntoElement, PowerMode, Render, Styled, WindowOptions};
    use nova_surfaces::webview::{Source, Web};
    use windows::core::{BOOL, GUID};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EnumThreadWindows, GetClassNameW, PeekMessageW, SendMessageW, TranslateMessage, MSG,
        PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, PM_REMOVE, WM_DISPLAYCHANGE, WM_INPUTLANGCHANGE,
        WM_POWERBROADCAST, WM_TIMER,
    };

    /// Whether what waited for the app has run, asked once the holder let go.
    type Done = Box<dyn Fn(&App) -> bool>;
    type Case = fn(&mut App) -> Done;

    pub const CASES: [(&str, Case); 8] = [
        ("webview_in_draw", webview_in_draw),
        ("queued_task", queued_task),
        ("size_move_timer", size_move_timer),
        ("keyboard_layout", keyboard_layout),
        ("displays_changed", displays_changed),
        ("sleep_and_wake", sleep_and_wake),
        ("power_saving", power_saving),
        ("window_display_change", window_display_change),
    ];

    /// Dispatches this thread's messages for `time`, as a COM call waiting for its answer does.
    fn pump(time: Duration) {
        let end = Instant::now() + time;
        let mut msg = MSG::default();
        while Instant::now() < end {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// This thread's window of class `class`: GPUI's hidden platform window ("Zed::PlatformWindow") or an app window
    /// ("Zed::Window").
    fn thread_window(class: &str) -> HWND {
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
            let found = unsafe { &mut *(found.0 as *mut (Vec<u16>, HWND)) };
            let mut name = [0u16; 64];
            let n = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
            if name[..n] == found.0[..] {
                found.1 = hwnd;
                return false.into();
            }
            true.into()
        }
        let mut found = (class.encode_utf16().collect::<Vec<u16>>(), HWND::default());
        unsafe {
            let _ = EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(&mut found as *mut _ as isize));
        }
        assert!(!found.1.is_invalid(), "no {class} window on this thread");
        found.1
    }

    fn send(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) {
        unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) };
    }

    struct Blank;
    impl Render for Blank {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            gpui::Empty
        }
    }

    /// A hidden window that never takes focus: the gate can run beside someone typing.
    fn open_window(cx: &mut App) -> HWND {
        let options = WindowOptions { show: false, focus: false, ..WindowOptions::default() };
        cx.open_window(options, |_, cx| cx.new(|_| Blank)).expect("a window opens");
        thread_window("Zed::Window")
    }

    /// What the Preview does: a canvas makes the WebView2 child as its frame draws, with a task queued.
    struct Preview {
        first: bool,
        web: Rc<RefCell<Option<Web>>>,
        made: Rc<Cell<Option<bool>>>,
        ran: Rc<Cell<bool>>,
    }
    impl Render for Preview {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let (web, made, ran) = (self.web.clone(), self.made.clone(), self.ran.clone());
            let first = std::mem::replace(&mut self.first, false);
            gpui::canvas(
                move |bounds, window, cx| {
                    // Opening the window draws its first frame inside `open_window`; the Preview's comes later,
                    // from the platform asking for a frame (window.rs:2073 in the crash).
                    if first {
                        window.request_animation_frame();
                        return;
                    }
                    if made.get().is_some() {
                        return;
                    }
                    let flag = ran.clone();
                    cx.spawn(async move |cx| cx.update(|_| flag.set(true))).detach();
                    let view = Web::new(&*window, Source::Html("<p>Preview</p>".into()), bounds);
                    made.set(Some(view.is_ok()));
                    *web.borrow_mut() = view.ok();
                },
                |_, _, _, _| {},
            )
            .size_full()
        }
    }

    /// The crash as it happened: WebView2's creation runs a message loop of its own inside the draw.
    fn webview_in_draw(cx: &mut App) -> Done {
        let (made, ran) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(false)));
        let preview = Preview { first: true, web: Rc::default(), made: made.clone(), ran: ran.clone() };
        // Shown, so it draws, but never focused.
        let options = WindowOptions { focus: false, ..WindowOptions::default() };
        cx.open_window(options, |_, cx| cx.new(|_| preview)).expect("a window opens");
        Box::new(move |_| {
            assert_ne!(made.get(), Some(false), "WebView2 makes its child (is the WebView2 runtime installed?)");
            made.get() == Some(true) && ran.get()
        })
    }

    /// A task that takes the app, queued: it must not run while the app is held.
    fn queued_task_flag(cx: &mut App) -> Rc<Cell<bool>> {
        let ran = Rc::new(Cell::new(false));
        let flag = ran.clone();
        cx.spawn(async move |cx| cx.update(|_| flag.set(true))).detach();
        ran
    }

    /// The crash: a nested loop dispatches the platform's "a task is queued" message.
    fn queued_task(cx: &mut App) -> Done {
        let ran = queued_task_flag(cx);
        pump(Duration::from_millis(300));
        assert!(!ran.get(), "a task that takes the app waits while the app is held");
        Box::new(move |_| ran.get())
    }

    /// A window's size-move timer runs the queued tasks itself (a drag's modal loop starves the platform's message), and
    /// a nested loop can deliver it too.
    fn size_move_timer(cx: &mut App) -> Done {
        let window = open_window(cx);
        let ran = queued_task_flag(cx);
        // Not pumped: only the timer message arrives.
        send(window, WM_TIMER, 1, 0);
        assert!(!ran.get(), "the size-move timer leaves a task that takes the app while the app is held");
        Box::new(move |_| ran.get())
    }

    /// A window hears of a new input language and tells the platform, which tells the app's observers.
    fn keyboard_layout(cx: &mut App) -> Done {
        let window = open_window(cx);
        let changed = Rc::new(Cell::new(0));
        let seen = changed.clone();
        cx.on_keyboard_layout_change(move |_| seen.set(seen.get() + 1)).detach();
        send(window, WM_INPUTLANGCHANGE, 0, 0);
        pump(Duration::from_millis(200));
        assert_eq!(changed.get(), 0, "the keyboard layout change waits while the app is held");
        Box::new(move |_| changed.get() == 1)
    }

    /// The hidden platform window hears of a display change (a broadcast) and posts it to itself for the app.
    fn displays_changed(_: &mut App) -> Done {
        send(thread_window("Zed::PlatformWindow"), WM_DISPLAYCHANGE, 0, 0);
        pump(Duration::from_millis(200));
        // Nothing to see when no display changed: the app reading the displays again must not have taken it.
        Box::new(|_| true)
    }

    /// Power broadcasts are sent, not posted: any loop, or a cross-thread send, can deliver them.
    fn sleep_and_wake(cx: &mut App) -> Done {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (sleep, wake) = (heard.clone(), heard.clone());
        cx.on_system_sleep(move |_| sleep.borrow_mut().push("sleep")).detach();
        cx.on_system_wake(move |_| wake.borrow_mut().push("wake")).detach();
        let platform = thread_window("Zed::PlatformWindow");
        send(platform, WM_POWERBROADCAST, PBT_APMSUSPEND as usize, 0);
        send(platform, WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize, 0);
        assert!(heard.borrow().is_empty(), "sleep and wake wait while the app is held");
        Box::new(move |_| *heard.borrow() == ["sleep", "wake"])
    }

    /// Battery saver turning over, in the shape `RegisterPowerSettingNotification` delivers it.
    fn power_saving(cx: &mut App) -> Done {
        #[repr(C)]
        struct Setting {
            guid: GUID,
            len: u32,
            on: u32,
        }
        let before = cx.power_mode();
        let on = before != PowerMode::LowPower;
        // Registering for the setting makes Windows send its current value once; take that first, or it lands after
        // ours and turns the mode back.
        pump(Duration::from_millis(200));
        let setting = Setting { guid: GUID_POWER_SAVING_STATUS, len: 4, on: on as u32 };
        let platform = thread_window("Zed::PlatformWindow");
        send(platform, WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE as usize, &setting as *const Setting as isize);
        assert_eq!(cx.power_mode(), before, "the power mode change waits while the app is held");
        Box::new(move |cx| (cx.power_mode() == PowerMode::LowPower) == on)
    }

    /// A window that hears of a display change tells its own observers through the app.
    fn window_display_change(cx: &mut App) -> Done {
        send(open_window(cx), WM_DISPLAYCHANGE, 0, 0);
        Box::new(|_| true)
    }

    pub fn run(case: Case) {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(30));
            eprintln!("nested_pump: the case never finished");
            std::process::exit(2);
        });
        gpui_platform::application().run(move |cx| {
            // This closure holds the app, as a frame draw does.
            let done = case(cx);
            cx.spawn(async move |cx| {
                let end = Instant::now() + Duration::from_secs(10);
                while !cx.update(|cx| done(&*cx)) && Instant::now() < end {
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                }
                assert!(cx.update(|cx| done(&*cx)), "what waited for the app runs once the holder lets go");
                println!("nested_pump: ok");
                std::process::exit(0);
            })
            .detach();
        });
    }

    pub fn run_all() {
        let exe = std::env::current_exe().expect("this test program's path");
        let failed: Vec<&str> = CASES
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| {
                let ok = std::process::Command::new(&exe).arg(name).status().is_ok_and(|s| s.success());
                println!("nested_pump {name}: {}", if ok { "ok" } else { "FAILED" });
                !ok
            })
            .collect();
        assert!(failed.is_empty(), "nested_pump cases failed: {failed:?}");
    }
}
