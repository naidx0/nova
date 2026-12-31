//! The pages of one window, on a Mac: the engine of the system, each page a view in the place that the window gives it.
//! Mouse, wheel, keys and the pointer's shape go to such a view by themselves.

mod asks;
mod beside;
#[path = "../both.rs"]
mod both;
mod cookies;
mod extensions;
pub(crate) mod files;
mod hello;
mod icon;
mod idle;
mod keys;
#[path = "../loading.rs"]
mod loading;
mod log;
mod page;
mod pane;
pub mod programs;
mod rest;
#[path = "../signing.rs"]
mod signs;
mod still;
mod tools;
mod view;
mod whose;
mod work;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, Message, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSEvent, NSEventMask, NSView, NSVisualEffectView, NSWindow, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSBundle, NSFileManager, NSObjectProtocol, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes,
    NSSearchPathDirectory, NSSearchPathDomainMask, NSString, NSTimer, NSURLSession, NSUUID,
};
use objc2_web_kit::{WKContentWorld, WKHTTPCookieStore, WKPreferences, WKWebViewConfiguration, WKWebsiteDataStore};

use crate::line::Jobs;
use crate::signs::Sites;
use crate::{Hear, Logins, May, Mouse, News, OUT_OF_SIGHT, Ours, PageId, Place, Profile, Watch};
use both::{Page, Timer};
pub use extensions::extends;
pub use hello::{hello_signs, hello_there};
pub use page::Was;

/// To make a view and to start its program each hold the window for some hundredths of a second. So long it may draw between
/// the two.
const BEGINS: Duration = Duration::from_millis(20);

/// All pages of one window. Everything here happens on the main thread.
pub struct Pages(Rc<Inner>);

type Up = Weak<Inner>;

struct Inner {
    main: MainThreadMarker,
    me: Weak<Inner>,
    window: Retained<NSWindow>,
    canvas: OnceCell<Retained<NSView>>,
    panes: RefCell<HashMap<PageId, pane::Pane>>,
    /// The blur between the pages and the canvas, from below to above.
    glass: RefCell<Vec<Retained<NSVisualEffectView>>>,
    /// Never shown. Pages without a place live in it.
    own: Retained<NSWindow>,
    no_echo: Option<Retained<AnyObject>>,
    data: PathBuf,
    hear: Hear,
    ours: Ours,
    pages: RefCell<Vec<Rc<Page>>>,
    /// The next program of an agent.
    runs: Cell<u64>,
    jobs: Arc<Jobs>,
    /// The page that has the keyboard while the window is in front.
    keyboard: Cell<Option<PageId>>,
    /// Where the person's downloads go instead of the folder of the system.
    downloads: RefCell<Option<PathBuf>>,
    /// The person's next page, made and without an address.
    spare: Cell<Option<PageId>>,
    memory: Cell<fn() -> crate::Memory>,
    /// Nobody sees the window.
    covered: Cell<bool>,
    /// It has the keyboard of the person.
    front: Cell<bool>,
    timers: RefCell<HashMap<(PageId, Timer), Retained<NSTimer>>>,
    /// Nova's own corner in every page: it sees the page's elements, the page sees nothing of it.
    world: Retained<WKContentWorld>,
    /// Fetches what belongs to no profile.
    nobody: Retained<NSURLSession>,
    /// So many dots an icon of a page needs.
    icons: Cell<u32>,
    /// The person's names and passwords, once the window has given them.
    logins: RefCell<Option<Logins>>,
    sites: RefCell<Sites>,
    /// What sites keep of somebody who did not sign in there.
    quiet: RefCell<crate::signs::Quiet>,
    /// Whose page makes passwords for programs. Another one only in a test.
    maker: RefCell<String>,
    /// None on a system that cannot run them.
    extensions: OnceCell<Option<Rc<extensions::Extensions>>>,
    /// The cookies of the person's own pages, once one was there.
    cookies: OnceCell<Retained<WKHTTPCookieStore>>,
    /// The sites the person opened though they proved nothing, each with what it showed. Until Nova ends.
    anyway: RefCell<HashMap<String, Retained<NSArray>>>,
    /// The sites that may know where the person is, until Nova ends.
    places: RefCell<Vec<String>>,
}

impl Pages {
    /// Costs nothing until the first page opens. `data` is where Nova keeps its things; the engine keeps its own in the
    /// person's Library, under names that belong to this folder.
    pub fn new(window: isize, data: &Path, hear: Hear, ours: Ours) -> Result<Self, &'static str> {
        let main = MainThreadMarker::new().ok_or("Pages live on the main thread.")?;
        std::thread::spawn(screens);
        // SAFETY: the caller hands over its own live window.
        let window = unsafe { (window as *const NSWindow).as_ref() }.ok_or("There is no window for pages.")?.retain();
        let (wide, high) = OUT_OF_SIGHT;
        let room = CGRect { origin: CGPoint::ZERO, size: CGSize { width: wide.into(), height: high.into() } };
        // SAFETY: made on the main thread, and kept by us alone.
        let own = unsafe {
            let own = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                room,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                // The system gives a window its number only when it is there.
                false,
            );
            own.setReleasedWhenClosed(false);
            own
        };
        own.setExcludedFromWindowsMenu(true);
        Ok(Self(Rc::new_cyclic(|inner| Inner {
            main,
            me: inner.clone(),
            window,
            canvas: OnceCell::new(),
            places: RefCell::default(),
            panes: RefCell::default(),
            glass: RefCell::default(),
            no_echo: no_echo(own.windowNumber()),
            own,
            data: data.into(),
            hear,
            ours,
            pages: RefCell::default(),
            runs: Cell::new(1),
            jobs: Arc::new(Jobs::of_a_window(work::bell(inner.clone(), main))),
            keyboard: Cell::new(None),
            downloads: RefCell::default(),
            spare: Cell::new(None),
            memory: Cell::new(rest::memory),
            covered: Cell::new(false),
            front: Cell::new(false),
            timers: RefCell::default(),
            // SAFETY: on the main thread.
            world: unsafe { WKContentWorld::worldWithName(&NSString::from_str("nova"), main) },
            nobody: icon::from_nobody(),
            icons: Cell::new(32),
            logins: RefCell::default(),
            sites: RefCell::default(),
            quiet: RefCell::default(),
            maker: RefCell::new(crate::signs::MAKER.into()),
            extensions: OnceCell::new(),
            cookies: OnceCell::new(),
            anyway: RefCell::default(),
        })))
    }

    /// Icons are shown in so many dots, and what is there already is drawn anew.
    pub fn icons(&self, side: u32) {
        if self.0.icons.replace(side) != side {
            self.0.pages.borrow().clone().iter().for_each(|page| page.icon_changes());
        }
    }

    /// The person pressed at this point of the page before it was there: it feels that press now. `at` in the window's
    /// points from its own corner.
    pub fn press(&self, id: PageId, at: (f32, f32)) {
        self.0.page(id).iter().for_each(|page| page.feels(at));
    }

    /// The system hands a page its mouse here.
    pub fn mouse(&self, _: PageId, _: Mouse) {}

    /// The person opens the site that proved nothing. Another proof than the one it showed is asked about again.
    pub fn anyway(&self, id: PageId) {
        let Some(page) = self.0.page(id).filter(|page| page.profile == Profile::Mine) else { return };
        if let Some((site, showed)) = page.showed.take() {
            self.0.anyway.borrow_mut().insert(site, showed);
            page.reload();
        }
    }

    /// The same.
    pub fn under_pointer(&self, _: Option<PageId>) {}

    /// The engine gives a video the whole screen by itself here.
    pub fn fill_screen(&self, _: bool) {}

    /// Only for where the person is. For the rest the system asks by itself.
    pub fn lets(&self, origin: &str, what: May, yes: bool) {
        if what == May::Place {
            let mut places = self.0.places.borrow_mut();
            places.retain(|it| it != origin);
            places.extend(yes.then(|| origin.to_owned()));
        }
    }

    pub fn watch(&self, _: PageId, _: Option<Watch>) {}
}

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLQueryRendererInfo(screens: u32, info: *mut *mut AnyObject, many: *mut i32) -> i32;
    fn CGLDestroyRendererInfo(info: *mut AnyObject) -> i32;
}

/// The first view asks OpenGL about every screen, and to load that takes the system 20 ms. It is asked here beside the
/// window, which goes on meanwhile, and has it when the view comes.
fn screens() {
    let (mut info, mut many) = (std::ptr::null_mut(), 0);
    // SAFETY: any thread may ask, and what is handed over is given back once.
    unsafe {
        if CGLQueryRendererInfo(u32::MAX, &mut info, &mut many) == 0 && !info.is_null() {
            CGLDestroyRendererInfo(info);
        }
    }
}

/// Does something with the engine. It throws where another would say no, and what is thrown ends the program when it comes
/// to a part of it that is not written for that. None: it threw, and the rest was not done.
pub fn safely<R>(does: impl FnOnce() -> R) -> Option<R> {
    objc2::exception::catch(AssertUnwindSafe(does))
        .inspect_err(|what| {
            eprintln!("The web engine threw: {}", what.as_ref().map_or("nothing".into(), |it| format!("{it}")))
        })
        .ok()
}

impl Drop for Pages {
    fn drop(&mut self) {
        safely(|| self.0.makes_last_now());
        self.close_all();
        self.0.own.close();
        if let Some(watch) = &self.0.no_echo {
            // SAFETY: what the system gave us for this.
            unsafe { NSEvent::removeMonitor(watch) };
        }
    }
}

/// The engine hands a key that a page had no use for to the whole program once more. An agent's, which names this window,
/// would then write where the person writes, or press a key of the menu.
fn no_echo(window: isize) -> Option<Retained<AnyObject>> {
    let watch = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: the system hands over a live event.
        if unsafe { event.as_ref() }.windowNumber() == window { std::ptr::null_mut() } else { event.as_ptr() }
    });
    // SAFETY: the block gives back the event it got, or nothing.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &watch) }
}

impl Inner {
    fn out_of_sight(&self) -> Retained<NSView> {
        self.own.contentView().unwrap_or_else(|| NSView::new(self.main))
    }

    fn start(self: &Rc<Self>, page: &Rc<Page>) {
        let shut = page.address.borrow().as_deref().is_some_and(crate::shut::is_shut);
        match self.how_of(page).and_then(|how| if shut { shuts(&how).map(|()| how) } else { Ok(how) }) {
            Ok(how) => {
                page.start(&how, self);
                if self.spare.get() == Some(page.id) {
                    self.timer(page.id, Timer::Begins, BEGINS);
                } else {
                    page.tab_opens();
                }
            }
            Err(why) => page.tell(News::Failed(why)),
        }
        if page.lent() {
            self.lend(page, true);
        }
    }

    fn timer(self: &Rc<Self>, id: PageId, what: Timer, time: Duration) {
        let inner = Rc::downgrade(self);
        let rings =
            RcBlock::new(move |_: NonNull<NSTimer>| inner.upgrade().iter().for_each(|inner| inner.rang(id, what)));
        let timer = later(time, &rings);
        if let Some(before) = self.timers.borrow_mut().insert((id, what), timer) {
            before.invalidate();
        }
    }

    /// What was to ring for this page, and in how long. Here nothing does any more.
    fn timers_of(&self, id: PageId) -> Vec<(Timer, Duration)> {
        let its = self.timers.borrow_mut().extract_if(|key, _| key.0 == id).collect::<Vec<_>>();
        let left = |timer: &NSTimer| Duration::from_secs_f64(timer.fireDate().timeIntervalSinceNow().max(0.0));
        its.into_iter()
            .map(|((_, what), timer)| {
                let left = left(&timer);
                timer.invalidate();
                (what, left)
            })
            .collect()
    }

    fn stop_timer(&self, id: PageId, what: Timer) {
        if let Some(timer) = self.timers.borrow_mut().remove(&(id, what)) {
            timer.invalidate();
        }
    }

    /// Nothing of this page is in the window any more.
    fn gone(&self, id: PageId) {
        self.panes.borrow_mut().remove(&id);
    }

    /// In a program that is not in front this changes nothing in front.
    fn window_has_keyboard(&self) {
        let view = self.canvas.get().cloned().or_else(|| self.window.contentView());
        self.window.makeFirstResponder(view.as_deref().map(|view| view.as_ref()));
    }

    /// How a page of this profile is made.
    fn how(&self, profile: Profile) -> Result<Retained<WKWebViewConfiguration>, String> {
        let store = self.store(profile)?;
        // SAFETY: made on the main thread before any page knows it.
        unsafe {
            let how = WKWebViewConfiguration::new(self.main);
            how.setWebsiteDataStore(&store);
            how.setApplicationNameForUserAgent(Some(&NSString::from_str(&browser())));
            let likes = how.preferences();
            likes.setElementFullscreenEnabled(true);
            // Only a press opens a window.
            likes.setJavaScriptCanOpenWindowsAutomatically(false);
            holds_its_place(&likes);
            Ok(how)
        }
    }

    /// Where the sign-ins of a profile are.
    fn store(&self, profile: Profile) -> Result<Retained<WKWebsiteDataStore>, String> {
        if !objc2::available!(macos = 14.0) {
            return match profile {
                // SAFETY: on the main thread.
                Profile::Mine => Ok(unsafe { WKWebsiteDataStore::defaultDataStore(self.main) }),
                Profile::Account(_) => Err("A page of its own for an agent needs macOS 14 or newer.".into()),
            };
        }
        let name = named(&self.data, profile).map_err(|why| format!("The sign-ins cannot be kept: {why}."))?;
        brings_along(&name.UUIDString().to_string());
        // SAFETY: on the main thread, on a system that has it.
        Ok(unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&name, self.main) })
    }
}

/// A page of `shut_in` calls nobody and looks up no name, for no policy of a page's own holds that. An engine that cannot be
/// told so does not get it.
fn shuts(how: &WKWebViewConfiguration) -> Result<(), String> {
    const OFF: [&str; 4] =
        ["LinkPreconnect", "LinkDNSPrefetchEnabled", "LinkPrefetchEnabled", "AsyncClipboardAPIEnabled"];
    // SAFETY: on the main thread, and the engine says of each call whether it knows it. It has given the list of what it
    // can since it takes the one about a part of it.
    unsafe {
        let likes = how.preferences();
        let knows = [sel!(_setPeerConnectionEnabled:), sel!(_setDNSPrefetchingEnabled:), sel!(_setEnabled:forFeature:)];
        if !knows.into_iter().all(|it| likes.respondsToSelector(it)) {
            return Err("This page cannot be shut in here.".into());
        }
        let _: () = msg_send![&*likes, _setPeerConnectionEnabled: false];
        let _: () = msg_send![&*likes, _setDNSPrefetchingEnabled: false];
        turns(&likes, &OFF, false);
    }
    Ok(())
}

/// What one reads stays where it is when something above it turns out higher, as in every other browser. Before Safari 27 the
/// engine has that and leaves it off, and in a long talk one was thrown down by hundreds of points for each turn of the wheel.
/// A site that holds its place itself says so with `overflow-anchor`, here as there.
fn holds_its_place(likes: &WKPreferences) {
    if likes.respondsToSelector(sel!(_setEnabled:forFeature:)) {
        // SAFETY: it was just asked.
        unsafe { turns(likes, &["CSSScrollAnchoringEnabled"], true) };
    }
}

/// # Safety
/// On the main thread, and only where the engine knows `_setEnabled:forFeature:`.
unsafe fn turns(likes: &WKPreferences, which: &[&str], on: bool) {
    // SAFETY: as above. It has given the list since it takes the other call.
    unsafe {
        let all: Retained<NSArray<AnyObject>> = msg_send![WKPreferences::class(), _features];
        for it in all.iter() {
            let name: Retained<NSString> = msg_send![&*it, key];
            if which.contains(&&*name.to_string()) {
                let _: () = msg_send![likes, _setEnabled: on, forFeature: &*it];
            }
        }
    }
}

/// Once, on the main thread, also while a menu is open or something is dragged.
fn later(time: Duration, rings: &DynBlock<dyn Fn(NonNull<NSTimer>)>) -> Retained<NSTimer> {
    // SAFETY: it rings on the main thread, where this was made; the mode is a name of the system's.
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(time.as_secs_f64(), false, rings);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        timer
    }
}

/// The name that the engine keeps a profile of this folder under. The list of them goes where the folder goes.
fn named(data: &Path, profile: Profile) -> std::io::Result<Retained<NSUUID>> {
    let whose = match profile {
        Profile::Mine => "mine".into(),
        Profile::Account(account) => account.to_string(),
    };
    let file = data.join("pages.txt");
    let mut all = match std::fs::read_to_string(&file) {
        Err(why) if why.kind() != std::io::ErrorKind::NotFound => return Err(why),
        read => read.unwrap_or_default(),
    };
    let known = all.lines().filter_map(|line| line.split_once(' ')).find(|(name, _)| *name == whose);
    if let Some(name) = known.and_then(|(_, name)| NSUUID::from_string(&NSString::from_str(name.trim()))) {
        return Ok(name);
    }
    let new = NSUUID::new();
    all.push_str(&format!("{whose} {}\n", new.UUIDString()));
    std::fs::create_dir_all(data)?;
    // Without the name of a store all that lies in it is lost.
    nova_first::whole(&file, all.as_bytes())?;
    Ok(new)
}

/// The engine keeps a store in a folder that is called as the program is. A Nova that was packed under another name would be
/// signed out of everything, so it brings its stores along from there, once.
fn brings_along(name: &str) {
    let (what, whose) = (NSSearchPathDirectory::LibraryDirectory, NSSearchPathDomainMask::UserDomainMask);
    let library = NSFileManager::defaultManager().URLsForDirectory_inDomains(what, whose).firstObject();
    let Some(library) = library.and_then(|it| it.path()) else { return };
    let program = NSBundle::mainBundle().bundleIdentifier();
    let program = program.unwrap_or_else(|| NSProcessInfo::processInfo().processName()).to_string();
    if let Err(why) = brings(&PathBuf::from(library.to_string()).join("WebKit"), &program, name) {
        eprintln!("The sign-ins could not be brought along: {why}");
    }
}

/// `all`: the folders of all programs. The one with the newest cookies has what the person did last.
fn brings(all: &Path, program: &str, name: &str) -> std::io::Result<()> {
    for (kind, name) in [("WebsiteDataStore", name.to_lowercase()), ("WebExtensions", name.to_uppercase())] {
        let ours = all.join(program).join(kind).join(&name);
        if ours.exists() || !all.exists() {
            continue;
        }
        let others = std::fs::read_dir(all)?.flatten().map(|it| it.path().join(kind).join(&name));
        let age = |it: &PathBuf| {
            let cookies = it.join("Cookies/Cookies.binarycookies");
            std::fs::metadata(cookies).or_else(|_| std::fs::metadata(it)).and_then(|it| it.modified()).ok()
        };
        let Some(from) = others.filter(|it| it.is_dir()).max_by_key(age) else { continue };
        // Whole or not at all: half a store would count as ours for ever.
        let half = ours.with_file_name(format!("{name}.half"));
        _ = std::fs::remove_dir_all(&half);
        std::fs::create_dir_all(ours.parent().unwrap_or(all))?;
        let path = |it: &Path| NSString::from_str(&it.to_string_lossy());
        NSFileManager::defaultManager()
            .copyItemAtPath_toPath_error(&path(&from), &path(&half))
            .map_err(|why| std::io::Error::other(why.localizedDescription().to_string()))?;
        std::fs::rename(half, ours)?;
    }
    Ok(())
}

#[test]
fn a_nova_of_another_name_has_the_sign_ins_of_the_one_before() {
    let all = tempfile::tempdir().expect("a folder");
    let (name, other) = ("DAB22496-DA55-4A2E-A1C0-2371011FC6EC", "E1A2A5C6-D82A-4B8A-B99A-1EE2F281393B");
    let store = |program: &str| all.path().join(program).join("WebsiteDataStore").join(name.to_lowercase());
    let keeps = |program: &str, what: &str| {
        std::fs::create_dir_all(store(program).join("Cookies")).expect("a folder");
        std::fs::write(store(program).join("Cookies/Cookies.binarycookies"), what).expect("a file");
    };
    let has = |program: &str| std::fs::read_to_string(store(program).join("Cookies/Cookies.binarycookies")).ok();
    brings(&all.path().join("nowhere"), "nova", name).expect("nothing to bring");
    keeps("app.old", "first");
    std::thread::sleep(Duration::from_millis(20));
    keeps("app.newer", "last");
    brings(all.path(), "nova", name).expect("it comes along");
    assert_eq!(has("nova").as_deref(), Some("last"), "what the person did last");
    assert_eq!((has("app.old").as_deref(), has("app.newer").as_deref()), (Some("first"), Some("last")), "nothing goes");
    // From now on it has its own.
    keeps("app.newer", "later");
    brings(all.path(), "nova", name).expect("nothing to do");
    assert_eq!(has("nova").as_deref(), Some("last"));
    // Another folder of Nova's brings nothing of this one.
    brings(all.path(), "nova", other).expect("nothing to bring");
    assert_eq!(std::fs::read_dir(all.path().join("nova/WebsiteDataStore")).expect("a folder").count(), 1);
}

/// Sites ask which browser this is, and give one they do not know an old page or none. The engine is that of Safari, in
/// the version that this Mac has.
fn browser() -> String {
    let safari = NSBundle::bundleWithPath(&NSString::from_str("/Applications/Safari.app"));
    let version = safari.and_then(|safari| {
        safari
            .objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString"))?
            .downcast::<NSString>()
            .ok()
    });
    format!("Version/{} Safari/605.1.15", version.map_or("17.0".into(), |version| version.to_string()))
}

/// What the system blurs behind Nova's windows is dark whatever the system is: in a light one it would be white. Only that,
/// so a page of the browser still hears how the system is.
pub fn stays_dark() {
    let Some(main) = MainThreadMarker::new() else { return };
    for window in NSApplication::sharedApplication(main).windows() {
        for view in window.contentView().iter().flat_map(|it| it.subviews()) {
            if let Ok(view) = view.downcast::<NSVisualEffectView>() {
                pane::dark(&view);
            }
        }
    }
}

/// The window that draws into this layer.
pub fn window_of(layer: NonNull<std::ffi::c_void>) -> Option<isize> {
    fn top(layer: Retained<AnyObject>) -> Retained<AnyObject> {
        let mut at = layer;
        // SAFETY: every layer answers this.
        while let Some(over) = unsafe { msg_send![&*at, superlayer] } {
            at = over;
        }
        at
    }
    let main = MainThreadMarker::new()?;
    // SAFETY: the caller hands over a live layer of its own.
    let ours = top(unsafe { layer.cast::<AnyObject>().as_ref() }.retain());
    let draws = |window: &Retained<NSWindow>| {
        // SAFETY: a view answers with its layer or nothing.
        let its: Option<Retained<AnyObject>> = window.contentView().and_then(|it| unsafe { msg_send![&*it, layer] });
        its.is_some_and(|its| Retained::as_ptr(&top(its)) == Retained::as_ptr(&ours))
    };
    let all = NSApplication::sharedApplication(main).windows();
    all.iter().find(draws).map(|it| Retained::as_ptr(&it) as isize)
}

/// The disk is full in the moment in which the first page of an agent gets its name.
#[test]
fn a_full_disk_takes_no_sign_in_away() {
    let data = tempfile::tempdir().expect("a folder");
    let name = |whose| named(data.path(), whose).map(|it| it.UUIDString().to_string());
    let mine = name(Profile::Mine).expect("a name");
    // SAFETY: plain calls, in a process of this test alone.
    let limit = |most: u64| unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
        let mut is: libc::rlimit = std::mem::zeroed();
        libc::getrlimit(libc::RLIMIT_FSIZE, &raw mut is);
        is.rlim_cur = most.min(is.rlim_max);
        assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &raw const is), 0);
    };
    limit(0);
    let other = name(Profile::Account(uuid::Uuid::from_u128(1)));
    limit(u64::MAX);
    assert!(other.is_err());
    assert_eq!(name(Profile::Mine).expect("a name"), mine, "all sign-ins of the person lie under the first one");
}
