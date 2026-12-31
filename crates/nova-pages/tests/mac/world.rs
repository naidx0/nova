//! A window that is never shown, with room for pages in it, and a hand for the person.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use nova_pages::*;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, class, sel};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGEvent, CGEventField, CGScrollEventUnit};
use objc2_foundation::*;
use objc2_web_kit::{WKContentWorld, WKWebView, WKWebsiteDataStore};

use crate::site::{Site, Touch};

/// A computer with memory to spare, and one that has none for sleeping tabs.
pub fn roomy() -> Memory {
    Memory { all: 24 << 30, free: Free::Enough }
}

pub fn full() -> Memory {
    Memory { all: 0, free: Free::Little }
}

thread_local! { static SHORT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; }

/// Since when the system says that its memory runs out. None: nobody asked it yet.
pub fn ran_out() -> Option<Instant> {
    SHORT.get()
}

pub fn runs_out() -> Memory {
    SHORT.set(SHORT.get().or_else(|| Some(Instant::now())));
    Memory { all: 24 << 30, free: Free::Critical }
}

/// The same, and what the first tab gave back is enough: a system needs a moment to say so.
pub fn runs_out_for_a_moment() -> Memory {
    let it = runs_out();
    if ran_out().is_some_and(|at| at.elapsed() < Duration::from_secs(3)) { it } else { roomy() }
}

pub const ACCOUNT: Profile = Profile::Account(Uuid::from_u128(1));

pub struct World {
    /// Who asks.
    pub agent: Uuid,
    pub pages: Pages,
    pub news: Rc<RefCell<Vec<(PageId, News)>>>,
    pub site: Site,
    pub window: Retained<NSWindow>,
    /// Where the pages lie that the person looked at.
    rooms: RefCell<Vec<Room>>,
}

pub fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("the first session")
}

pub fn rect([x, y, width, height]: [f64; 4]) -> CGRect {
    CGRect { origin: CGPoint { x, y }, size: CGSize { width, height } }
}

/// Room for a page, as the window makes it.
pub struct Room(pub Retained<NSView>);

impl Room {
    pub fn new(w: &World, room: [f64; 4]) -> Self {
        let view = NSView::initWithFrame(NSView::alloc(main_thread()), rect(room));
        view.setAutoresizesSubviews(true);
        w.window.contentView().expect("its view").addSubview(&view);
        Self(view)
    }

    pub fn place(&self) -> Option<Place> {
        let visual = Retained::as_ptr(&self.0).cast_mut().cast();
        Some(Place { visual, device: visual, room: [0; 4], scale: 1.0, small: false })
    }

    /// A computer at GitHub has all movement switched off, and then a page of Nova rightly keeps still as well. So here Nova's own
    /// corner of the page hears that things move, whatever the computer says.
    fn moves(&self) {
        let says = "{ const asks = matchMedia; globalThis.matchMedia = (what) => \
                    /prefers-reduced-motion/.test(what) ? { matches: false } : asks.call(window, what); }";
        // SAFETY: a live view on its own thread, and the corner that Nova's words run in.
        unsafe {
            let its = WKContentWorld::worldWithName(ns_string!("nova"), main_thread());
            let page = self.page().expect("a page in its room");
            page.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(says),
                None,
                &its,
                None,
            );
        }
    }

    /// The page that lies in it.
    pub fn page(&self) -> Option<Retained<WKWebView>> {
        self.0.subviews().iter().find_map(|view| view.downcast::<WKWebView>().ok())
    }
}

objc2::define_class!(
    // SAFETY: a test-only window, made and used on the main thread, never ordered on screen.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPointerTestWindow"]
    struct PointerWindow;

    impl PointerWindow {
        #[unsafe(method(isKeyWindow))]
        fn key(&self) -> bool { true }

        #[unsafe(method(isMainWindow))]
        fn main(&self) -> bool { true }

        #[unsafe(method(canBecomeKeyWindow))]
        fn cannot_take_focus(&self) -> bool { false }
    }
);

impl World {
    /// A background window gets no hover, even if sent a move directly.
    pub fn with_pointer(data: &Path) -> Self {
        let main = main_thread();
        NSApplication::sharedApplication(main).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        // SAFETY: a new NSWindow, owned only by the test.
        let window: Retained<PointerWindow> = unsafe {
            let this = PointerWindow::alloc(main).set_ivars(());
            objc2::msg_send![super(this),
                initWithContentRect: rect([0.0,0.0,1000.0,800.0]),
                styleMask: NSWindowStyleMask::Titled,
                backing: NSBackingStoreType::Buffered, defer: false]
        };
        // SAFETY: kept by this world alone.
        unsafe { window.setReleasedWhenClosed(false) };
        Self::inside(data, Retained::into_super(window))
    }

    pub fn new(data: &Path) -> Self {
        let main = main_thread();
        // Never in the Dock, never in front.
        NSApplication::sharedApplication(main).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        // SAFETY: made on the main thread and kept by us alone.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                rect([0.0, 0.0, 1000.0, 800.0]),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        Self::inside(data, window)
    }

    fn inside(data: &Path, window: Retained<NSWindow>) -> Self {
        let news: Rc<RefCell<Vec<(PageId, News)>>> = Rc::default();
        let hear = news.clone();
        let hear = Rc::new(move |id, what| hear.borrow_mut().push((id, what)));
        let ours = |c: Chord| c.ctrl && [u32::from(b'T'), 0xbc].contains(&c.key);
        let pages = Pages::new(Retained::as_ptr(&window) as isize, data, hear, ours).expect("pages");
        // Never into the folder of the person whose computer it is.
        pages.downloads_into(&data.join("down"));
        Self { agent: Uuid::from_u128(7), pages, news, site: Site::new(), window, rooms: RefCell::default() }
    }

    /// One in which a person can write. It draws, as every window does that has the keyboard: without that the engine
    /// answers some movements of a pointer never.
    pub fn with_keyboard(data: &Path) -> Self {
        let it = Self::with_pointer(data);
        it.draws();
        it
    }

    /// In front of the person, as far as the page can tell.
    pub fn looks(&self, page: PageId) {
        // In a window that nobody sees the engine tells a page nothing of its scrolling.
        self.draws();
        let room = Room::new(self, [0.0, 0.0, 1000.0, 800.0]);
        self.pages.place(page, room.place());
        self.pages.keyboard(Some(page));
        room.moves();
        self.rooms.borrow_mut().push(room);
        self.wait(Duration::from_millis(200));
    }

    /// The person's own keys, in the page that they look at.
    pub fn touch(&self, _: PageId, touch: Touch) {
        let none = NSEventModifierFlags::empty();
        match touch {
            Touch::Words(words) => words.chars().for_each(|c| _ = self.key(&c.to_string(), 0, none)),
            // Without Option it passes over links, as in every program of a Mac.
            Touch::Key(key) if key == "Tab" => _ = self.key("\t", 48, NSEventModifierFlags::Option),
            Touch::Key(key) if key == "Enter" => _ = self.key("\r", 36, none),
            Touch::Wheel { at, by } => {
                let rooms = self.rooms.borrow();
                self.wheel(rooms.last().expect("a page that they look at"), (at[0], at[1]), -by[1] as i32);
            }
            Touch::Key(key) => panic!("no such key here: {key}"),
        }
    }

    /// From now on the window draws, far from every screen. It never has the keyboard of the system, as one behind others.
    pub fn draws(&self) {
        self.window.setFrameOrigin(CGPoint { x: -30000.0, y: -30000.0 });
        self.window.orderBack(None);
    }

    /// Lets the window live until something is so.
    pub fn until(&self, what: &str, mut so: impl FnMut() -> bool) {
        // A page sleeps after 15 s, and later when others build on this computer.
        let end = Instant::now() + Duration::from_secs(60);
        while !so() {
            assert!(Instant::now() < end, "waited for {what}; heard {:?}", self.news.borrow());
            breathe();
        }
    }

    /// The window's loop goes round once.
    pub fn breathe(&self) {
        breathe();
    }

    pub fn wait(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            breathe();
        }
    }

    /// How often something reached the window's loop in this time.
    pub fn woken(&self, time: Duration) -> usize {
        let end = Instant::now() + time;
        let left = || end.checked_duration_since(Instant::now()).filter(|left| !left.is_zero());
        let turns = std::iter::from_fn(|| {
            let end = NSDate::dateWithTimeIntervalSinceNow(left()?.as_secs_f64());
            // SAFETY: the plain loop of this thread. It comes back when it did something, or at the end.
            Some(autoreleasepool(|_| {
                NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &end)
            }))
        });
        turns.count()
    }

    pub fn heard(&self, id: PageId, so: impl Fn(&News) -> bool) -> bool {
        self.news.borrow().iter().any(|(page, news)| *page == id && so(news))
    }

    /// Waits for news that come from now on, or came since the last `clear`.
    pub fn hears(&self, id: PageId, news: &News) {
        self.until(&format!("{news:?}"), || self.heard(id, |n| n == news));
    }

    pub fn clear(&self) {
        self.news.borrow_mut().clear();
    }

    pub fn open(&self, path: &str) -> PageId {
        self.open_as(ACCOUNT, path)
    }

    /// As the window does it: a page of an agent is opened for that one, and it may have the sign-ins of the person.
    pub fn opens(&self, profile: Profile, address: &str) -> PageId {
        match profile {
            Profile::Mine => self.pages.open(profile, address),
            _ => self.pages.open_for(self.agent, true, profile, address),
        }
    }

    pub fn open_as(&self, profile: Profile, path: &str) -> PageId {
        let id = self.opens(profile, &self.site.at(path));
        self.until("the page to load", || self.heard(id, |n| matches!(n, News::Loaded { .. })));
        id
    }

    /// Asks the page itself, past Nova.
    pub fn js(&self, room: &Room, ask: &str) -> String {
        let view = room.page().expect("a page in its room");
        let answer: Rc<RefCell<Option<String>>> = Rc::default();
        let into = answer.clone();
        let done = RcBlock::new(move |value: *mut AnyObject, why: *mut NSError| {
            // SAFETY: the engine hands over live objects or nothing.
            let said = unsafe {
                value.as_ref().map_or_else(
                    || format!("{:?}", why.as_ref()),
                    |v| v.downcast_ref::<NSString>().map_or_else(|| format!("{v:?}"), |v| v.to_string()),
                )
            };
            *into.borrow_mut() = Some(said);
        });
        let ask = NSString::from_str(&format!("String({ask})"));
        // SAFETY: a live view on its own thread.
        unsafe { view.evaluateJavaScript_completionHandler(&ask, Some(&done)) };
        self.until("the page's answer", || answer.borrow().is_some());
        answer.take().expect("an answer")
    }

    /// The same without waiting, for what makes the page stop and ask.
    pub fn start_js(&self, room: &Room, what: &str) {
        let what = NSString::from_str(&format!("setTimeout(() => {{ {what} }}, 0)"));
        // SAFETY: a live view on its own thread.
        unsafe { room.page().expect("a page in its room").evaluateJavaScript_completionHandler(&what, None) };
    }

    /// Ends the program that draws the page. It belongs to this test alone.
    pub fn kill(&self, room: &Room) {
        let view = room.page().expect("a page in its room");
        // SAFETY: the engine's own way to say which program that is; only this test asks.
        let id: i32 = unsafe { objc2::msg_send![&*view, _webProcessIdentifier] };
        Self::end(id);
    }

    /// Ends the program of a page as the system does it, also when the page lies in no room any more.
    pub fn end(program: i32) {
        assert!(program > 0);
        let done = std::process::Command::new("kill").args(["-9", &program.to_string()]).status();
        assert!(done.is_ok_and(|done| done.success()));
    }

    /// The person's mouse, at a place in the room of a page counted from its upper left corner.
    pub fn pointer(&self, room: &Room, kind: NSEventType, point: (f64, f64)) -> Retained<NSEvent> {
        self.pointer_with(room, kind, point, NSEventModifierFlags::empty())
    }

    fn pointer_with(
        &self,
        room: &Room,
        kind: NSEventType,
        (x, y): (f64, f64),
        held: NSEventModifierFlags,
    ) -> Retained<NSEvent> {
        let high = room.0.bounds().size.height;
        let at = room.0.convertPoint_toView(CGPoint { x, y: high - y }, None);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, held, now(), self.window.windowNumber(), None, 0, 1, 1.0,
        );
        event.expect("an event")
    }

    pub fn mouse(&self, room: &Room, kind: NSEventType, point: (f64, f64)) {
        self.mouse_with(room, kind, point, NSEventModifierFlags::empty());
    }

    pub fn mouse_with(&self, room: &Room, kind: NSEventType, point: (f64, f64), held: NSEventModifierFlags) {
        let mut event = self.pointer_with(room, kind, point, held);
        if matches!(kind, NSEventType::OtherMouseDown | NSEventType::OtherMouseUp) {
            // AppKit's mouse event constructor gives even OtherMouseDown button zero.
            let cg = event.CGEvent().expect("a mouse event");
            CGEvent::set_integer_value_field(Some(&cg), CGEventField::MouseEventButtonNumber, 2);
            event = NSEvent::eventWithCGEvent(&cg).expect("the middle button");
            assert_eq!(event.buttonNumber(), 2, "the test pressed the middle button");
        }
        let at = event.locationInWindow();
        // A window that is not shown hands on no mouse by itself.
        let there = self.window.contentView().and_then(|all| all.hitTest(at)).expect("a view there");
        match kind {
            NSEventType::LeftMouseDown => there.mouseDown(&event),
            NSEventType::LeftMouseUp => there.mouseUp(&event),
            NSEventType::OtherMouseDown => there.otherMouseDown(&event),
            NSEventType::OtherMouseUp => there.otherMouseUp(&event),
            _ => there.mouseMoved(&event),
        }
    }

    /// The person's wheel, at such a place. Below nothing it goes down.
    pub fn wheel(&self, room: &Room, point: (f64, f64), by: i32) {
        self.wheel_in(room, point, by, 0);
    }

    /// Two fingers on a trackpad: they begin with 1, go on with 2 and lift off with 4.
    pub fn wheel_in(&self, room: &Room, point: (f64, f64), by: i32, phase: i64) {
        let at = self.pointer(room, NSEventType::MouseMoved, point).locationInWindow();
        let there = self.window.contentView().and_then(|all| all.hitTest(at)).expect("a view there");
        let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, by, 0, 0).expect("an event");
        CGEvent::set_integer_value_field(Some(&event), CGEventField::ScrollWheelEventScrollPhase, phase);
        // It belongs to no window, so its place on the screen is read as one in the window, from the top of the first.
        let high = NSScreen::screens(main_thread()).firstObject().map_or(0.0, |screen| screen.frame().size.height);
        CGEvent::set_location(Some(&event), CGPoint { x: at.x, y: high - at.y });
        there.scrollWheel(&NSEvent::eventWithCGEvent(&event).expect("an event"));
    }

    /// The person's keyboard, in the order the system asks: chords first, then whoever has the keyboard. True when a view
    /// took it as a chord.
    pub fn key(&self, letters: &str, code: u16, held: NSEventModifierFlags) -> bool {
        let letters = NSString::from_str(letters);
        let event = |kind| {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, CGPoint::ZERO, held, now(), self.window.windowNumber(), None, &letters, &letters, false, code,
            )
            .expect("an event")
        };
        let (down, up) = (event(NSEventType::KeyDown), event(NSEventType::KeyUp));
        let chord = held.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
        if chord && self.window.performKeyEquivalent(&down) {
            return true;
        }
        self.window.sendEvent(&down);
        self.window.sendEvent(&up);
        false
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.window.close();
    }
}

/// A folder of Nova's. The engine keeps what belongs to it in the person's Library, and that goes with it.
pub struct Data(tempfile::TempDir);

impl Data {
    pub fn new() -> Self {
        Self(tempfile::tempdir().expect("a folder"))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let main = main_thread();
        // The engine has to run before it can forget, and here only other processes may have used it.
        // SAFETY: on the main thread.
        unsafe { WKWebsiteDataStore::nonPersistentDataStore(main) };
        let all = std::fs::read_to_string(self.path().join("pages.txt")).unwrap_or_default();
        for name in all.lines().filter_map(|l| NSUUID::from_string(&NSString::from_str(l.split_once(' ')?.1))) {
            // One that a page still used a moment ago is refused.
            for _ in 0..20 {
                let said: Rc<RefCell<Option<bool>>> = Rc::default();
                let into = said.clone();
                let done = RcBlock::new(move |why: *mut NSError| *into.borrow_mut() = Some(why.is_null()));
                // SAFETY: on the main thread.
                unsafe { WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&name, &done, main) };
                let end = Instant::now() + Duration::from_secs(2);
                while said.borrow().is_none() && Instant::now() < end {
                    breathe();
                }
                if said.take() == Some(true) {
                    break;
                }
                (0..10).for_each(|_| breathe());
            }
            // Its program may write once more after that.
            let _ = std::fs::remove_dir_all(library().join(name.UUIDString().to_string().to_lowercase()));
            let _ =
                std::fs::remove_dir_all(library().with_file_name("WebExtensions").join(name.UUIDString().to_string()));
        }
    }
}

/// Where the engine keeps the stores of this test program, see the name in `main`.
fn library() -> std::path::PathBuf {
    std::env::home_dir().expect("a home").join("Library/WebKit/nova-pages-test/WebsiteDataStore")
}

thread_local! { static LEFT: RefCell<Vec<String>> = const { RefCell::new(vec![]) }; }

/// From here on no other program is started from this test; the answer has the addresses that one would have got.
pub fn nothing_leaves() -> impl Fn() -> Vec<String> {
    extern "C-unwind" fn kept(_: &AnyObject, _: Sel, url: &NSURL) -> Bool {
        LEFT.with_borrow_mut(|left| left.extend(url.absoluteString().map(|url| url.to_string())));
        true.into()
    }
    let open = class!(NSWorkspace).instance_method(sel!(openURL:)).expect("the way out");
    // SAFETY: the same shape as the method that it stands for, in this process alone.
    unsafe {
        open.set_implementation(std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &NSURL) -> Bool, Imp>(
            kept,
        ));
    }
    || LEFT.with_borrow(Clone::clone)
}

/// What a run that broke off left behind. A run beside this one is younger.
pub fn sweep() {
    let all = [library(), library().with_file_name("WebExtensions")];
    for old in all.iter().flat_map(std::fs::read_dir).flatten().flatten() {
        let age = old.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > Duration::from_secs(600)) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
}

fn now() -> f64 {
    NSProcessInfo::processInfo().systemUptime()
}

pub fn breathe() {
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(main_thread());
        let soon = NSDate::dateWithTimeIntervalSinceNow(0.005);
        // SAFETY: the plain loop of this thread.
        let event = unsafe {
            app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&soon),
                NSDefaultRunLoopMode,
                true,
            )
        };
        if let Some(event) = event {
            app.sendEvent(&event);
        }
    });
}
