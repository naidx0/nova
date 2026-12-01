//! Walk 1739 K1: after a click in the Preview's web view, typing in the chat box beeped and no letter arrived while
//! the caret stayed in the box and paste worked. The page (a WKWebView child) kept macOS first responder: GPUI's view
//! never took it back on a click, and a web view hidden or dropped while it held it left the window itself as first
//! responder, which beeps at every key. A real GPUI window with the real web view child; every event is sent to this
//! window only (`-[NSWindow sendEvent:]`), never through the system.
#[cfg(target_os = "macos")]
fn main() {
    // The runner lists a test program before it runs it (`--list --format terse`, then again with `--ignored`):
    // answer with the one name and open no window.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            println!("webview_keys: test");
        }
        return;
    }
    mac::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ffi::CString;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{div, point, px, size, AppContext, Bounds, Entity, IntoElement, ParentElement, Render, Styled, WindowBounds, WindowOptions};
    use nova_kit::controls::{AreaStyle, TextArea};
    use nova_surfaces::webview::{Source, Web};
    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct P {
        x: f64,
        y: f64,
    }
    unsafe impl Encode for P {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    const W: f32 = 600.;
    const H: f32 = 500.;
    /// The box is the top 60 px; the page sits below it.
    const PAGE: (f32, f32, f32, f32) = (0., 100., 600., 300.);

    struct Root {
        area: Entity<TextArea>,
    }
    impl Render for Root {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(div().h(px(60.)).w_full().child(self.area.clone()))
        }
    }

    fn nsstring(s: &str) -> *mut AnyObject {
        let c = CString::new(s).unwrap();
        unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
    }

    unsafe fn window_number(win: *mut AnyObject) -> isize {
        msg_send![win, windowNumber]
    }

    /// A click at (x, y) from the window's top left, sent to this window only.
    unsafe fn click(win: *mut AnyObject, x: f32, y: f32) {
        let at = P { x: x as f64, y: (H - y) as f64 };
        let n = window_number(win);
        for kind in [1usize, 2] {
            let e: *mut AnyObject = msg_send![class!(NSEvent), mouseEventWithType: kind, location: at, modifierFlags: 0usize, timestamp: 0f64, windowNumber: n, context: std::ptr::null_mut::<AnyObject>(), eventNumber: 0isize, clickCount: 1isize, pressure: 1f32];
            let _: () = msg_send![win, sendEvent: e];
        }
    }

    /// A key press of `ch` (key code `code`), sent to this window only.
    unsafe fn key(win: *mut AnyObject, ch: &str, code: u16) {
        let n = window_number(win);
        for kind in [10usize, 11] {
            let e: *mut AnyObject = msg_send![class!(NSEvent), keyEventWithType: kind, location: P { x: 0., y: 0. }, modifierFlags: 0usize, timestamp: 0f64, windowNumber: n, context: std::ptr::null_mut::<AnyObject>(), characters: nsstring(ch), charactersIgnoringModifiers: nsstring(ch), isARepeat: false, keyCode: code];
            let _: () = msg_send![win, sendEvent: e];
        }
    }

    /// What AppKit does on a real click in the page: the web view becomes first responder (a synthesized click does
    /// not reach WebKit's own handling).
    unsafe fn click_page(win: *mut AnyObject) {
        let content: *mut AnyObject = msg_send![win, contentView];
        let mut stack = vec![content];
        while let Some(v) = stack.pop() {
            let name = (*v).class().name().to_string_lossy().into_owned();
            if name.contains("WryWebView") {
                let ok: bool = msg_send![win, makeFirstResponder: v];
                assert!(ok, "the page takes the keys on a click");
                return;
            }
            let subs: *mut AnyObject = msg_send![v, subviews];
            let n: usize = msg_send![subs, count];
            for i in 0..n {
                let s: *mut AnyObject = msg_send![subs, objectAtIndex: i];
                stack.push(s);
            }
        }
        panic!("no web view in the window");
    }

    unsafe fn responder_class(win: *mut AnyObject) -> String {
        let r: *mut AnyObject = msg_send![win, firstResponder];
        if r.is_null() {
            return "nil".into();
        }
        (*r).class().name().to_string_lossy().into_owned()
    }

    pub fn run() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(60));
            eprintln!("FAIL the run did not finish in 60 s");
            std::process::exit(2);
        });
        gpui_platform::application().run(|cx| {
            nova_kit::init(cx);
            let bounds = Bounds::new(point(px(200.), px(200.)), size(px(W), px(H)));
            let opts = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: true, show: true, ..Default::default() };
            let area: Rc<RefCell<Option<Entity<TextArea>>>> = Rc::default();
            let a2 = area.clone();
            let handle = cx
                .open_window(opts, move |window, cx| {
                    let ta = cx.new(|cx| TextArea::new("Message", AreaStyle::MESSAGE, cx));
                    window.focus(&ta.read(cx).focus_handle_ref().clone(), cx);
                    *a2.borrow_mut() = Some(ta.clone());
                    cx.new(|_| Root { area: ta })
                })
                .expect("open a window");
            cx.spawn(async move |cx| {
                let ex = cx.background_executor().clone();
                let wait = |ms: u64| ex.timer(Duration::from_millis(ms));
                wait(600).await;
                let web: Rc<RefCell<Option<Web>>> = Rc::default();
                let mut win = std::ptr::null_mut::<AnyObject>();
                handle
                    .update(cx, |_, window, _| {
                        if let RawWindowHandle::AppKit(h) = window.window_handle().unwrap().as_raw() {
                            let view = h.ns_view.as_ptr() as *mut AnyObject;
                            win = unsafe { msg_send![view, window] };
                        }
                        let (x, y, w, h) = PAGE;
                        let page = "<html><body style='margin:0'><input style='width:100%;height:280px'></body></html>";
                        *web.borrow_mut() = Some(Web::new(window, Source::Html(page.into()), Bounds::new(point(px(x), px(y)), size(px(w), px(h)))).expect("web view"));
                    })
                    .unwrap();
                assert!(!win.is_null(), "the window");
                wait(1500).await;
                let text = |cx: &mut gpui::AsyncApp| cx.update(|cx| area.borrow().as_ref().unwrap().read(cx).text().to_string());
                let mut fails = Vec::new();
                let step = |cx: &mut gpui::AsyncApp, what: &str, want: &str, fails: &mut Vec<String>| {
                    let got = text(cx);
                    let fr = unsafe { responder_class(win) };
                    println!("{what}: text {got:?}, first responder {fr}");
                    if got != want {
                        fails.push(format!("{what}: the box holds {got:?}, not {want:?} (first responder {fr})"));
                    }
                };

                unsafe { key(win, "a", 0) };
                wait(200).await;
                step(cx, "typed before the page was touched", "a", &mut fails);

                unsafe { click_page(win) };
                wait(300).await;
                unsafe { click(win, 300., 30.) };
                wait(200).await;
                unsafe { key(win, "b", 11) };
                wait(300).await;
                step(cx, "a click in the page, then the box, then a key", "ab", &mut fails);

                unsafe { click_page(win) };
                wait(300).await;
                web.borrow_mut().as_mut().unwrap().show(false);
                wait(200).await;
                unsafe { click(win, 300., 30.) };
                wait(200).await;
                unsafe { key(win, "c", 8) };
                wait(300).await;
                step(cx, "a click in the page, the page hidden, a click in the box, a key", "abc", &mut fails);

                web.borrow_mut().as_mut().unwrap().place(Bounds::new(point(px(PAGE.0), px(PAGE.1)), size(px(PAGE.2), px(PAGE.3))));
                wait(300).await;
                unsafe { click_page(win) };
                wait(300).await;
                drop(web.borrow_mut().take());
                wait(200).await;
                unsafe { key(win, "d", 2) };
                wait(300).await;
                step(cx, "a click in the page, the page closed, a key (the box kept its focus)", "abcd", &mut fails);

                let focusing = "<html><body style='margin:0'><input autofocus style='width:100%;height:280px'></body></html>";
                handle
                    .update(cx, |_, window, _| {
                        let (x, y, w, h) = PAGE;
                        *web.borrow_mut() = Some(Web::new(window, Source::Html(focusing.into()), Bounds::new(point(px(x), px(y)), size(px(w), px(h)))).expect("web view"));
                    })
                    .unwrap();
                wait(1500).await;
                unsafe { click(win, 300., 30.) };
                wait(200).await;
                unsafe { key(win, "e", 14) };
                wait(300).await;
                step(cx, "a page that focuses its own field on load, then a click in the box, a key", "abcde", &mut fails);

                if fails.is_empty() {
                    println!("test webview_keys ... ok");
                    std::process::exit(0);
                }
                for f in &fails {
                    eprintln!("FAIL {f}");
                }
                std::process::exit(1);
            })
            .detach();
        });
    }
}
