//! The pages of one window, on Windows: WebView2, drawn into a place below the window's own picture.

mod ahead;
#[path = "../both.rs"]
mod both;
#[cfg(any(feature = "door", debug_assertions))]
mod by_hand;
mod ear;
mod extends;
mod far;
mod hello;
#[path = "../loading.rs"]
mod loading;
mod log;
mod mouse;
mod page;
mod screen;
#[path = "../signing.rs"]
mod signs;
mod wishes;

use std::cell::{Cell, RefCell};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_FAILED, COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL,
    COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY, CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Environment,
    ICoreWebView2Environment10, ICoreWebView2EnvironmentOptions,
};
use webview2_com::{BrowserProcessExitedEventHandler, CreateCoreWebView2EnvironmentCompletedHandler};
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SetFocus, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, w};

use crate::line::Jobs;
use crate::signs::Sites;
use crate::{
    Button, Chord, Does, Download, End, Free, Hear, Holder, Logins, May, Memory, Mouse, News, Ours, PageId, Profile,
    Watch,
};
use both::{Page, Timer};
pub use extends::extends;
pub use hello::{hello_goes, hello_signs, hello_there};
pub use page::Was;

/// Far from every screen.
const NOWHERE: i32 = -32000;

impl Chord {
    /// With what the person holds right now. Keys an agent sends are not held by anyone.
    fn now(key: u32) -> Self {
        // SAFETY: only reads the keyboard.
        let down = |k: u16| unsafe { GetAsyncKeyState(k.into()) } < 0;
        Self::with(key, down)
    }

    /// With what was held when the key was pressed. A quick hand has let go of it before a busy window gets to hear.
    fn heard(key: u32) -> Self {
        // SAFETY: as above.
        let down = |k: u16| unsafe { GetKeyState(k.into()) } < 0;
        Self::with(key, down)
    }

    fn with(key: u32, down: impl Fn(u16) -> bool) -> Self {
        Self { key, ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) }
    }
}

/// Engines of this program that begin or run, in all of its windows. They share the files of the sign-ins.
static UP: AtomicUsize = AtomicUsize::new(0);

struct Runs;

impl Runs {
    fn new() -> Self {
        UP.fetch_add(1, Relaxed);
        Self
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        UP.fetch_sub(1, Relaxed);
    }
}

/// So long a start waits at most for the files of the sign-ins, and so often it looks. An engine that ends lets go of them
/// after 0.2 s, measured on GitHub's Windows. Whoever holds them for longer, as a program that looks for viruses, holds up no page
/// for good.
const LETS_GO: Duration = Duration::from_secs(5);
const LOOKS: u32 = 20;
/// The timer for that. No page has this number.
const FREE: usize = 1;

/// Whether anybody has a hand on the sign-ins of a profile in here.
fn held(data: &Path) -> bool {
    let profiles = std::fs::read_dir(data.join("EBWebView")).into_iter().flatten().flatten();
    let hold = |path| std::fs::OpenOptions::new().read(true).share_mode(0).open(path).err();
    profiles
        .filter_map(|it| hold(it.path().join("Network").join("Cookies")))
        .any(|why| why.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32))
}

enum Engine {
    Off,
    /// Also while it waits until its files are free.
    Starting,
    On(ICoreWebView2Environment10),
    /// It died, and a part of it may still have its hand on the files of the sign-ins.
    Leaving(ICoreWebView2Environment10),
    Failed,
}

/// All pages of one window. Everything here happens on the window's own thread, which has to pump messages.
pub struct Pages(Rc<Inner>);

struct Inner {
    window: HWND,
    /// A window of our own that is never shown: it wakes this thread, and pages without a place live in it.
    own: HWND,
    data: PathBuf,
    hear: Hear,
    ours: Ours,
    engine: RefCell<Engine>,
    up: RefCell<Option<Runs>>,
    /// Since when a start waits for the files of the sign-ins.
    waits: Cell<Option<Instant>>,
    /// Nobody sees the window.
    covered: Cell<bool>,
    /// It has the keyboard of the person.
    front: Cell<bool>,
    pages: RefCell<Vec<Rc<Page>>>,
    runs: Cell<u64>,
    jobs: Arc<Jobs>,
    ear: RefCell<Option<ear::Ear>>,
    pointer: mouse::Pointer,
    /// The page that has the keyboard while the window is in front.
    keyboard: Cell<Option<PageId>>,
    /// Where the person's downloads go instead of the folder of the system.
    downloads: RefCell<Option<PathBuf>>,
    before_screen: screen::Before,
    /// The person's next page, made and without an address.
    spare: Cell<Option<PageId>>,
    /// The sites that the person signed out of while there was no page to do it with.
    leaves: RefCell<Vec<String>>,
<<<<<<< the-base
    memory: Cell<fn() -> crate::Memory>,
||||||| 912dc0e7d5
    room: Cell<fn() -> bool>,
=======
    /// See `moves_over`.
    moved: Cell<bool>,
    movers: RefCell<Vec<PageId>>,
    /// The pages that nobody sees and what each is to take away in its place.
    errands: RefCell<Vec<(PageId, String)>>,
    room: Cell<fn() -> bool>,
>>>>>>> as-it-was
    /// The place of the pages that are shut in was made ready for the engine.
    shut_began: Cell<bool>,
    /// Where names and passwords of the person lie.
    logins: RefCell<Option<Logins>>,
    /// What the person let a site do, until Nova is closed.
    allowed: RefCell<Vec<(String, May)>>,
    sites: RefCell<Sites>,
    /// What sites keep of somebody who did not sign in there.
    quiet: RefCell<crate::signs::Quiet>,
    /// Whose page makes passwords for programs. Another one only in a test.
    maker: RefCell<String>,
    extensions: extends::Extensions,
    ahead: ahead::Ahead,
    /// What rings for which page, and when. The system does not say how long a timer has left.
    rings: RefCell<Vec<(PageId, Timer, Instant)>>,
}

/// Windows 11 brings it. On a Windows 10 that never got it the system only says that it cannot find a file.
fn no_engine(why: &windows::core::Error) -> String {
    if why.code() != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.to_hresult() {
        return why.message();
    }
    "Pages need WebView2 by Microsoft, which is not on this computer. It is free at \
     developer.microsoft.com/microsoft-edge/webview2. Then open the page again."
        .into()
}

/// This engine says no and throws nothing.
pub fn safely<R>(does: impl FnOnce() -> R) -> Option<R> {
    Some(does())
}

/// How much the computer has, and how much of it is free. What nobody can say counts as little.
fn memory() -> Memory {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut is = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: it lives until the call returns, and says how large it is.
    let said = unsafe { GlobalMemoryStatusEx(&mut is) }.is_ok();
    let free = match (runs_out(), said && is.dwMemoryLoad <= 75) {
        (true, _) => Free::Critical,
        (_, true) => Free::Enough,
        _ => Free::Little,
    };
    Memory { all: is.ullTotalPhys, free }
}

/// The word of the system that its memory runs out.
fn runs_out() -> bool {
    use windows::Win32::System::Memory::{
        CreateMemoryResourceNotification, LowMemoryResourceNotification, QueryMemoryResourceNotification,
    };
    thread_local! {
        // SAFETY: it asks for nothing but the handle, which lives as long as the program.
        static LOW: Option<windows::Win32::Foundation::HANDLE> =
            unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) }.ok();
    }
    let mut low = windows::core::BOOL(0);
    // SAFETY: the handle from above, and room for the answer.
    LOW.with(|it| {
        it.is_some_and(|it| unsafe { QueryMemoryResourceNotification(it, &mut low) }.is_ok()) && low.as_bool()
    })
}

/// In the order of their numbers, for a number is all that the system gives back.
const TIMERS: [Timer; 9] = [
    Timer::Rest,
    Timer::LongRest,
    Timer::Limit,
    Timer::Taken,
    Timer::Fetched,
    Timer::Whole,
    Timer::Seen,
    Timer::Ends,
    Timer::Away,
];
const _: () = {
    let mut n = 0;
    while n < TIMERS.len() {
        assert!(TIMERS[n] as usize == n, "one is missing, and each after it would ring for another");
        n += 1;
    }
    assert!(Timer::Away as usize + 1 == TIMERS.len());
};

impl Pages {
    /// The person pressed at this point of the page before it was there: it feels that press now. `at` in the window's
    /// points from its own corner.
    pub fn press(&self, id: PageId, at: (f32, f32)) {
        let Some(place) = self.0.page(id).and_then(|page| page.place.get()) else { return };
        let dots = |it: f32| (f64::from(it) * place.scale).round() as i32;
        let mouse = |does, held| Mouse {
            does,
            at: (dots(at.0), dots(at.1)),
            held: [held, false, false],
            ctrl: false,
            shift: false,
        };
        for (does, held) in [(Does::Move, false), (Does::Down(Button::Left), true), (Does::Up(Button::Left), false)] {
            self.0.mouse(id, mouse(does, held));
        }
    }

    /// The engine chooses it by itself.
    pub fn icons(&self, _: u32) {}

    /// Nothing is said to be unproven here yet, so nobody can ask for it.
    pub fn anyway(&self, _: PageId) {}

    /// Costs nothing until the first page opens. `data` is where profiles are kept.
    pub fn new(window: isize, data: &Path, hear: Hear, ours: Ours) -> windows::core::Result<Self> {
        let window = HWND(window as _);
        // The engine refuses paths with forward slashes.
        let data = std::path::absolute(data).unwrap_or_else(|_| data.into());
        // SAFETY: the class and its procedure live as long as the program; the window is destroyed in `drop`.
        let own = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("nova-pages"),
                ..Default::default()
            };
            RegisterClassW(&class);
            // The engine keeps a window without a picture where a page is, also of one that is out of sight.
            CreateWindowExW(
                Default::default(),
                class.lpszClassName,
                None,
                WS_POPUP,
                NOWHERE,
                NOWHERE,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?
        };
        let door = own.0 as isize;
        let wake = move || {
            // SAFETY: posting to a window that is gone does nothing.
            let _ = unsafe { PostMessageW(Some(HWND(door as _)), WM_APP, WPARAM(0), LPARAM(0)) };
        };
        let inner = Rc::new(Inner {
            window,
            own,
            data,
            hear,
            ours,
            engine: RefCell::new(Engine::Off),
            up: RefCell::default(),
            waits: Cell::default(),
            covered: Cell::new(false),
            front: Cell::new(false),
            leaves: RefCell::default(),
            moved: Cell::new(false),
            movers: RefCell::default(),
            errands: RefCell::default(),
            pages: RefCell::default(),
            runs: Cell::new(1),
            jobs: Arc::new(Jobs::of_a_window(wake)),
            ear: RefCell::new(None),
            pointer: mouse::Pointer::default(),
            keyboard: Cell::new(None),
            downloads: RefCell::default(),
            before_screen: screen::Before::default(),
            spare: Cell::new(None),
            memory: Cell::new(memory),
            shut_began: Cell::new(false),
            logins: RefCell::default(),
            allowed: RefCell::default(),
            sites: RefCell::default(),
            quiet: RefCell::default(),
            maker: RefCell::new(crate::signs::MAKER.into()),
            extensions: extends::Extensions::default(),
            ahead: ahead::Ahead::default(),
            rings: RefCell::default(),
        });
        // SAFETY: both hold a pointer to `inner`, which `drop` takes away from them before `inner` goes.
        unsafe {
            SetWindowLongPtrW(own, GWLP_USERDATA, Rc::as_ptr(&inner) as isize);
            let _ = SetWindowSubclass(window, Some(on_window), door as usize, Rc::as_ptr(&inner) as usize);
        }
        Ok(Self(inner))
    }

    /// The window that they are in.
    pub fn window(&self) -> isize {
        self.0.window.0 as isize
    }

    /// For a window that hears its mouse in its own way. Else `under_pointer` is enough.
    pub fn mouse(&self, id: PageId, mouse: Mouse) {
        self.0.mouse(id, mouse);
    }

    /// The page that the pointer is over, with nothing of the window between. From now on the window's own mouse goes to
    /// it, and a button that was pressed there stays its until it is let go.
    pub fn under_pointer(&self, id: Option<PageId>) {
        self.0.pointer_over(id);
    }

    /// Whether the engine takes from this page what it can do without, for the tests.
    #[cfg(debug_assertions)]
    pub fn has_less(&self, id: PageId) -> Option<bool> {
        self.0.page(id)?.has_less()
    }

    /// The window fills its whole screen, or stands again where it was. It hears that after the caller is done.
    pub fn fill_screen(&self, on: bool) {
        // SAFETY: a live window of our own.
        let _ = unsafe { PostMessageW(Some(self.0.own), FILL, WPARAM(on.into()), LPARAM(0)) };
    }

    /// Pictures of the page as it changes, `News::Seen`, also while it is out of sight. `None` ends them.
    pub fn watch(&self, id: PageId, watch: Option<Watch>) {
        self.with(id, |page| page.watch(watch));
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        self.0.small_ends(None);
        self.0.no_lines();
        let quit = self.0.makes_last_now();
        self.close_all();
        self.0.up.take();
        // SAFETY: after this nobody holds the pointer to `Inner` any more.
        unsafe {
            let _ = RemoveWindowSubclass(self.0.window, Some(on_window), self.0.own.0 as usize);
            SetWindowLongPtrW(self.0.own, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.0.own);
            // Posting it inside the loop that keeps sign-ins would let that loop take it again.
            if let Some(code) = quit {
                PostQuitMessage(code);
            }
        }
    }
}

fn switches() -> ICoreWebView2EnvironmentOptions {
    let options = webview2_com::CoreWebView2EnvironmentOptions::default();
    // SAFETY: nobody else has it yet.
    unsafe {
        options.set_are_browser_extensions_enabled(true);
        // Thin and over the page, as on a Mac and in Edge. The old one takes 15 of its width and has arrows.
        options.set_scroll_bar_style(COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY);
        let all = shut().unwrap_or_default().to_owned();
        #[cfg(any(feature = "door", debug_assertions))]
        let all = all + &of_tests();
        options.set_additional_browser_arguments(all);
    }
    options.into()
}

/// A walk on the packed program says it: its pages reach this computer and nothing else, whatever is typed. The one name
/// that nobody has leads here, by which the walk sees that these words count.
fn shut() -> Option<&'static str> {
    std::env::var_os("NOVA_SHUT")?;
    Some("--host-resolver-rules=\"MAP nova.invalid 127.0.0.1 , MAP * ~NOTFOUND , EXCLUDE 127.0.0.1\" ")
}

/// What only a test tells the engine.
#[cfg(any(feature = "door", debug_assertions))]
fn of_tests() -> String {
    let mut all = vec![];
    if std::env::var_os("NOVA_PAGES_MADE_UP").is_some() {
        // The microphone and the camera are none of this computer.
        all.push("--use-fake-device-for-media-stream".to_owned());
    }
    if let Ok(list) = std::env::var("NOVA_PAGES_NET") {
        all.push(format!("--log-net-log={list}"));
    }
    if let Ok(words) = std::env::var("NOVA_PAGES_SWITCHES") {
        all.push(words);
    }
    #[cfg(feature = "door")]
    if let Some(port) = std::env::var("NOVA_PAGES_DOOR").ok().and_then(|it| it.parse::<u16>().ok()) {
        all.push(format!("--remote-debugging-port={port} --remote-allow-origins=*"));
    }
    all.join(" ")
}

#[cfg(debug_assertions)]
thread_local! {
    /// How often an engine of this thread was told more of a page's place than where it lies, for the tests.
    pub static TOLD: Cell<usize> = const { Cell::new(0) };
}

impl Inner {
    /// Takes away everything that the site of this address keeps for the person. The engine does it only through a page:
    /// false when there is none, and then the next one does it first.
    pub fn forgets(self: &Rc<Self>, address: &str) -> bool {
        // What lies of it with the agents too.
        for page in self.from_before().unwrap_or_default() {
            self.errands.borrow_mut().push((page.id, address.into()));
            self.start(&page);
        }
        let page = self.mine();
        match &page {
            Some(page) => page.forgets(address),
            None => self.leaves.borrow_mut().push(address.into()),
        }
        page.is_some()
    }

    /// A page that nobody sees for each place of agents in which a sign-in of the person can lie, not started yet. None where
    /// the folder cannot be read now.
    fn from_before(self: &Rc<Self>) -> Option<Vec<Rc<Page>>> {
        let all = match std::fs::read_dir(self.data.join("EBWebView")) {
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Some(vec![]),
            all => all.ok()?.collect::<std::io::Result<Vec<_>>>().ok()?,
        };
        let name = |it: std::fs::DirEntry| it.file_name().to_string_lossy().to_lowercase();
        let of = |name: String| name.strip_prefix("wv2profile_agent-")?.parse().ok();
        let all = all.into_iter().map(name).filter_map(of).filter(|it| crate::signs::is_from_before(*it));
        // It looks there, whoever gets which place now.
        Some(all.map(|it| self.add(Profile::Account(it), None)).inspect(|page| page.is_from_before.set(true)).collect())
    }

    /// Once: what the person signed in to on the page of an agent is theirs. Only a page of each can say what it has, so one
    /// of the person's asks for one of each that agents had, which nobody sees.
    pub fn moves_over(self: &Rc<Self>, begun: &Rc<Page>) {
        let mark = self.data.join(crate::signs::ONE_SET);
        let errand = self.errands.borrow().iter().position(|it| it.0 == begun.id);
        if let Some((id, address)) = errand.map(|at| self.errands.borrow_mut().remove(at)) {
            begun.forgets(&address);
            let (inner, page) = (Rc::downgrade(self), begun.clone());
            // Calls are answered in order: the first says what to take away, and when the next one is answered that is done.
            return begun.all_cookies(move |_| {
                page.all_cookies(move |_| inner.upgrade().iter().for_each(|it| it.closes_soon(id)));
            });
        }
        if self.movers.borrow().contains(&begun.id) {
            return self.brings_over(begun.clone(), mark);
        }
        // Who lets agents ask, or keeps them out, keeps both apart.
        let one = self.sites.borrow().rest == crate::Agents::May;
        if self.moved.get() || !one || begun.uses() != Profile::Mine {
            return;
        }
        self.moved.set(true);
        if mark.exists() {
            return;
        }
        // Where the folder cannot be read, the next start looks again.
        let Some(pages) = self.from_before() else { return };
        if pages.is_empty() {
            _ = nova_first::whole(&mark, b"1");
        }
        self.movers.borrow_mut().extend(pages.iter().map(|it| it.id));
        pages.iter().for_each(|it| self.start(it));
    }

    /// A page that is closed while the engine still tells it something takes the engine's view away under it.
    fn closes_soon(&self, id: PageId) {
        if let Some(page) = self.page(id) {
            page.closed.set(true);
            self.timer(id, Timer::Rest, Duration::ZERO);
        }
    }

    /// An engine that does not say or take it is asked again the next time.
    fn brings_over(self: &Rc<Self>, theirs: Rc<Page>, mark: PathBuf) {
        let Some(mine) = self.mine() else { return self.closes_soon(theirs.id) };
        let inner = Rc::downgrade(self);
        let closes = move |page: &Page, whole: bool| {
            let Some(inner) = inner.upgrade() else { return };
            if whole {
                inner.movers.borrow_mut().retain(|it| *it != page.id);
                if inner.movers.borrow().is_empty() {
                    _ = nova_first::whole(&mark, b"1");
                }
            }
            inner.closes_soon(page.id);
        };
        theirs.clone().all_cookies(move |all| {
            mine.clone().all_cookies(move |had| {
                if !(all["cookies"].is_array() && had["cookies"].is_array()) {
                    return closes(&theirs, false);
                }
                let moves = crate::signs::moves(&all, &had);
                if moves.is_empty() {
                    return closes(&theirs, true);
                }
                let took = json!({ "cookies": crate::signs::taken_over(&moves, signs::now()) });
                let done = move |took: std::result::Result<Value, String>| {
                    if took.is_err() {
                        return closes(&theirs, false);
                    }
                    for it in &moves {
                        let which = json!({ "name": it["name"], "domain": it["domain"], "path": it["path"] });
                        theirs.fire("", "Network.deleteCookies", &which);
                    }
                    theirs.up.upgrade().iter().for_each(|it| it.tell(PageId(0), News::OneSet));
                    // Calls are answered in order: when this one is, they are gone there.
                    let page = theirs.clone();
                    theirs.all_cookies(move |_| closes(&page, true));
                };
                mine.call("", "Network.setCookies", &took, Box::new(done));
            });
        });
    }

    /// Nova closes, and what a site renewed a moment ago is to last too. The engine answers in milliseconds, or never. A page
    /// that sleeps renewed nothing since, and answers nobody.
    fn makes_last_now(&self) -> Option<i32> {
        let mut quit = None;
        let (open, end) = (Rc::new(Cell::new(0)), Instant::now() + Duration::from_secs(1));
        let pages = self.pages.borrow();
        let mine = |it: &&Rc<Page>| it.uses() == Profile::Mine && it.asleep.get().is_none() && it.shared.board().open;
        // One can say it for all.
        if let Some(page) = pages.iter().find(mine).cloned() {
            open.set(1);
            let done = open.clone();
            page.clone().all_cookies(move |all| page.make_last(&all, "", done));
        }
        drop(pages);
        while open.get() > 0 && Instant::now() < end {
            // SAFETY: the plain message loop of this thread. The window itself hears nothing any more: it is about to go.
            unsafe {
                let mut message = MSG::default();
                MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_QUIT {
                        quit = Some(message.wParam.0 as i32);
                    } else if message.hwnd != self.window {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
        quit
    }

    fn gone(self: &Rc<Self>, id: PageId) {
        self.stop_timer(id, Timer::Seen);
        self.pointer.forget(id);
        self.listen();
    }

    /// This page goes into another window. Its timers go along.
    fn lets(&self, id: PageId) {
        self.pointer.forget(id);
        self.listen();
    }

    /// It came from another window. All windows have one engine, and this one hears from now on when that dies.
    fn takes(self: &Rc<Self>, page: &Rc<Page>) {
        // An engine tells its end only where it made a page, and here it has made none yet.
        let made = page.made_by();
        match made.filter(|_| matches!(&*self.engine.borrow(), Engine::Off | Engine::Failed)) {
            Some(engine) => self.engine_is(Ok(engine)),
            None => self.start_engine(),
        }
        if page.waits() {
            self.start(page);
        }
        self.listen();
    }

    fn window_has_keyboard(&self) {
        // SAFETY: the window belongs to this thread. In a program that is not in front this changes nothing in front.
        let _ = unsafe { SetFocus(Some(self.window)) };
    }

    fn start(self: &Rc<Self>, page: &Rc<Page>) {
        let engine = match &*self.engine.borrow() {
            Engine::On(engine) => Some(engine.clone()),
            _ => None,
        };
        match engine {
            Some(engine) => page.start(&engine),
            None => self.start_engine(),
        }
    }

    fn start_engine(self: &Rc<Self>) {
        match &*self.engine.borrow() {
            Engine::Off | Engine::Failed => {}
            _ => return,
        }
        *self.engine.borrow_mut() = Engine::Starting;
        self.waits.set(Some(Instant::now()));
        self.starts_when_free();
    }

    /// Nova was closed and opened again at once, as after an update: the last part of the old engine may still have its hand
    /// on the sign-ins. One that starts before that goes on without them, and everybody is signed out until the next start.
    fn starts_when_free(self: &Rc<Self>) {
        // It rings once more after the start, when it rang already.
        let Some(since) = self.waits.get() else { return };
        // Another window has the engine that holds them, and this one shares it.
        if UP.load(Relaxed) == 0 && since.elapsed() < LETS_GO && held(&self.data) {
            // SAFETY: a timer on our own window; it goes with it.
            unsafe { SetTimer(Some(self.own), FREE, LOOKS, None) };
            return;
        }
        self.waits.set(None);
        // SAFETY: as above; stopping one that is not there does nothing.
        let _ = unsafe { KillTimer(Some(self.own), FREE) };
        *self.up.borrow_mut() = Some(Runs::new());
        let folder = HSTRING::from(self.data.as_os_str());
        let weak = Rc::downgrade(self);
        let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            if let Some(inner) = weak.upgrade() {
                inner.engine_is(result.and_then(|()| ready(env)));
            }
            Ok(())
        }));
        // SAFETY: called on the window's own thread; every argument outlives the call.
        let asked = unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &switches(), &done) };
        if let Err(why) = asked {
            self.engine_is(Err(why));
        }
    }

    fn engine_is(self: &Rc<Self>, engine: windows::core::Result<ICoreWebView2Environment10>) {
        let engine = engine.and_then(|it| self.hears_its_end(&it).map(|()| it));
        *self.engine.borrow_mut() = match &engine {
            Ok(engine) => Engine::On(engine.clone()),
            Err(_) => Engine::Failed,
        };
        // It can be the one of another window, which goes before this one.
        let up = engine.is_ok().then(Runs::new);
        *self.up.borrow_mut() = up;
        let waiting: Vec<_> = self.pages.borrow().iter().filter(|p| p.waits()).cloned().collect();
        for page in waiting {
            match &engine {
                Ok(engine) => page.start(engine),
                Err(why) => self.tell(page.id, News::Failed(no_engine(why))),
            }
        }
    }

    /// Says it when the last part of a dead engine is gone and its files are free. One that starts before that finds the
    /// sign-ins locked, and goes on without them.
    fn hears_its_end(self: &Rc<Self>, engine: &ICoreWebView2Environment10) -> windows::core::Result<()> {
        let weak = Rc::downgrade(self);
        let gone = BrowserProcessExitedEventHandler::create(Box::new(move |engine, args| {
            let (Some(inner), Some(engine), Some(args)) = (weak.upgrade(), engine, args) else { return Ok(()) };
            let mut kind = COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL;
            // SAFETY: the engine passes live objects on this thread.
            unsafe { args.BrowserProcessExitKind(&mut kind)? };
            let engine = engine.cast()?;
            let ours = matches!(&*inner.engine.borrow(), Engine::On(it) | Engine::Leaving(it) if *it == engine);
            if ours && kind == COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_FAILED {
                inner.engine_left();
            }
            Ok(())
        }));
        // SAFETY: a live engine on its own thread.
        unsafe { engine.add_BrowserProcessExited(&gone, &mut 0) }
    }

    /// The program behind all pages died. They all start again where they were, as soon as the last of it is gone.
    fn engine_died(self: &Rc<Self>) {
        let engine = match &*self.engine.borrow() {
            Engine::On(engine) => engine.clone(),
            _ => return,
        };
        *self.engine.borrow_mut() = Engine::Leaving(engine);
        self.up.take();
        self.no_lines();
        self.extensions_die();
        let pages = self.pages.borrow().clone();
        for page in &pages {
            for (file, (_, part)) in page.loads.take() {
                let _ = std::fs::remove_file(part);
                self.tell(page.id, News::Download { file, state: Download::Stopped });
            }
            if page.closed.get() {
                self.close(page.id);
                continue;
            }
            page.shut();
            self.finish(page, End::Gone);
            self.tell(page.id, News::Died { words: "The browser engine stopped.".into(), back: true });
        }
    }

    fn engine_left(self: &Rc<Self>) {
        // A page does not always say it.
        self.engine_died();
        *self.engine.borrow_mut() = Engine::Off;
        let pages = self.pages.borrow().clone();
        for page in pages.iter().filter(|page| !page.closed.get()) {
            self.start(page);
        }
    }

    // The person's mouse.

    fn mouse(self: &Rc<Self>, id: PageId, mouse: Mouse) {
        let Some(page) = self.page(id) else { return };
        if page.lent() {
            match mouse.does {
                // Only a touch takes the page; the agent's own pointer is somewhere else.
                Does::Move | Does::Leave | Does::Up(_) => return,
                Does::Wheel(_) | Does::WheelAcross(_) => page.shared.rolls(),
                _ => self.take(&page),
            }
        }
        if matches!(mouse.does, Does::Down(_) | Does::Double(_)) {
            page.load_touched();
        }
        page.mouse(mouse);
        // As on a Mac: the press gives it the keys, whatever its script does.
        if matches!(mouse.does, Does::Down(_) | Does::Double(_)) && page.is_small() {
            page.tell(News::Focus(true));
        }
    }

    // Who has the page.

    /// The person touched a page that an agent holds.
    fn take(self: &Rc<Self>, page: &Rc<Page>) {
        self.hold(page, Holder::Person);
    }

    fn held(self: &Rc<Self>, page: &Rc<Page>, holder: Holder) {
        page.lend(page.lent());
        self.listen();
        self.tell(page.id, News::Held(holder));
    }

    /// Listens for keys only while an agent holds a page in front of the person.
    fn listen(&self) {
        let pages: Vec<_> =
            self.pages.borrow().iter().filter(|p| p.placed() && p.lent()).map(|p| p.shared.clone()).collect();
        ear::listen(&mut self.ear.borrow_mut(), self.window.0 as isize, self.ours, pages);
    }

    // What agents want.

    fn timer(&self, id: PageId, what: Timer, time: Duration) {
        let mut rings = self.rings.borrow_mut();
        rings.retain(|it| (it.0, it.1) != (id, what));
        rings.push((id, what, Instant::now() + time));
        let time = time.as_millis().min(i32::MAX as u128) as u32;
        // SAFETY: a timer on our own window; it goes with it.
        unsafe { SetTimer(Some(self.own), number(id, what), time, None) };
    }

    /// What was to ring for this page, and in how long. Here nothing does any more.
    fn timers_of(&self, id: PageId) -> Vec<(Timer, Duration)> {
        let its: Vec<_> = self.rings.borrow().iter().filter(|it| it.0 == id).copied().collect();
        let left = |(_, what, at): (PageId, Timer, Instant)| {
            self.stop_timer(id, what);
            (what, at.saturating_duration_since(Instant::now()))
        };
        its.into_iter().map(left).collect()
    }

    fn stop_timer(&self, id: PageId, what: Timer) {
        self.rings.borrow_mut().retain(|it| (it.0, it.1) != (id, what));
        // SAFETY: as above; stopping one that is not there does nothing.
        let _ = unsafe { KillTimer(Some(self.own), number(id, what)) };
    }
}

/// What the system calls this timer.
fn number(id: PageId, what: Timer) -> usize {
    id.0 as usize * TIMERS.len() + what as usize
}

fn ready(env: Option<ICoreWebView2Environment>) -> windows::core::Result<ICoreWebView2Environment10> {
    env.ok_or_else(windows::core::Error::empty)?.cast()
}

/// SAFETY: `inner` has to be what `Pages::new` handed out, or null.
unsafe fn borrow(inner: *const Inner) -> Option<Rc<Inner>> {
    // SAFETY: `Pages` keeps it alive until it has taken the pointer back.
    unsafe {
        (!inner.is_null()).then(|| {
            Rc::increment_strong_count(inner);
            Rc::from_raw(inner)
        })
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the pointer is set by `Pages::new` and taken away in its `drop`.
    unsafe {
        let Some(inner) = borrow(GetWindowLongPtrW(window, GWLP_USERDATA) as *const Inner) else {
            return DefWindowProcW(window, message, w, l);
        };
        match message {
            WM_TIMER if w.0 == ahead::ENDS => inner.no_lines(),
            WM_TIMER if w.0 == FREE => inner.starts_when_free(),
            WM_APP | WM_TIMER => {
                if message == WM_TIMER {
                    inner.rang(PageId((w.0 / TIMERS.len()) as u32), TIMERS[w.0 % TIMERS.len()]);
                }
                while let Some(job) = inner.jobs.next() {
                    inner.work(job);
                }
            }
            FILL => inner.before_screen.fill(inner.window, w.0 != 0),
            extends::ENDS => inner.small_ends(Some(w.0)),
            COME_BACK => {
                if let Some(page) = inner.keyboard.get().and_then(|id| inner.page(id)).filter(|p| p.placed()) {
                    page.focus();
                }
            }
            _ => return DefWindowProcW(window, message, w, l),
        }
        LRESULT(0)
    }
}

/// To our own window: the window has the keyboard again, and a page is to get it.
const COME_BACK: u32 = WM_APP + 1;
/// To our own window: the window is to fill its screen, or not any more.
const FILL: u32 = WM_APP + 2;

/// What the window hears, a page may need too: its mouse, that it moved, and who has the keyboard.
unsafe extern "system" fn on_window(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    inner: usize,
) -> LRESULT {
    // SAFETY: the pointer is taken away before `Inner` goes.
    unsafe {
        let Some(inner) = borrow(inner as *const Inner) else { return DefSubclassProc(window, message, w, l) };
        // A page has the keyboard in a window of the engine's. For the person this one is still in front.
        if message == WM_KILLFOCUS && inner.keyboard.get().is_some() && GetForegroundWindow() == window {
            return LRESULT(0);
        }
        // The window first: only it knows what lies over the page.
        let result = DefSubclassProc(window, message, w, l);
        match message {
            WM_MOVE => {
                let pages = inner.pages.borrow().clone();
                pages.iter().for_each(|page| page.moved());
            }
            WM_SETFOCUS if inner.keyboard.get().is_some() => {
                let _ = PostMessageW(Some(inner.own), COME_BACK, WPARAM(0), LPARAM(0));
            }
            WM_MOUSEFIRST..=WM_MOUSELAST | WM_MOUSELEAVE => inner.mouse_message(message, w, l),
            _ => {}
        }
        result
    }
}

type Up = Weak<Inner>;

#[cfg(test)]
mod profiles {
    use super::*;
    use crate::{Profile, Uuid};
    use serde_json::json;

    fn sleeping(as_person: bool) -> (tempfile::TempDir, Pages, Rc<Page>) {
        let data = tempfile::tempdir().expect("private page folder");
        let pages = Pages::new(0, data.path(), Rc::new(|_, _| {}), |_| false).expect("message window");
        // Hold starts before WebView2 consumes the restoration script. No engine or network.
        *pages.0.engine.borrow_mut() = Engine::Starting;
        let origin = "https://profile.test";
        let id = pages.open_for(Uuid::from_u128(1), true, Profile::Account(Uuid::nil()), origin);
        let page = pages.0.page(id).expect("agent page");
        pages.sites(vec![("profile.test".into(), as_person)]);
        assert_eq!(page.as_person.get(), as_person);
        page.keeps(json!({ "origin": origin, "all": { "marker": "sleep-sentinel" } }));
        page.sleeps();
        (data, pages, page)
    }

    #[test]
    fn revoking_a_put_away_page_drops_person_storage() {
        let (_data, pages, page) = sleeping(true);
        page.put_away();
        assert!(page.away.get());
        pages.sites(vec![("profile.test".into(), false)]);
        assert_eq!(page.uses(), Profile::Account(Uuid::nil()));
        assert!(!page.away.get());
        assert_eq!(page.storage_back(), None);
    }

    #[test]
    fn granting_a_sleeping_page_drops_account_storage() {
        let (_data, pages, page) = sleeping(false);
        pages.sites(vec![("profile.test".into(), true)]);
        assert_eq!(page.uses(), Profile::Mine);
        assert_eq!(page.storage_back(), None);
    }

    #[test]
    fn waking_in_the_same_profile_restores_once_for_the_origin() {
        let (_data, pages, page) = sleeping(true);
        page.put_away();
        assert!(page.away.get());
        pages.sites(vec![("profile.test".into(), true)]);
        page.wake();
        assert_eq!(page.uses(), Profile::Mine);
        let script = page.storage_back().expect("saved session storage");
        assert!(script.contains("sleep-sentinel"));
        assert!(script.contains("https://profile.test"));
        assert!(script.contains("origin === location.origin"));
        assert_eq!(page.storage_back(), None);
    }
}

#[cfg(test)]
mod starts {
    use super::*;

    #[test]
    fn the_first_engine_waits_for_the_sign_ins_and_one_beside_it_does_not() {
        let data = tempfile::tempdir().expect("a folder");
        let network = data.path().join("EBWebView").join("WV2Profile_mine").join("Network");
        std::fs::create_dir_all(&network).expect("a profile");
        let hold = std::fs::OpenOptions::new().create(true).append(true).share_mode(0).open(network.join("Cookies"));
        let _held = hold.expect("the sign-ins");
        let window = || Pages::new(0, data.path(), Rc::new(|_, _| {}), |_| false).expect("message window");
        let first = window();
        first.0.start_engine();
        assert!(first.0.waits.get().is_some());
        // Another window of this program has the engine that holds them.
        let _runs = Runs::new();
        let beside = window();
        beside.0.start_engine();
        assert!(beside.0.waits.get().is_none());
    }
}
