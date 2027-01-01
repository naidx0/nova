//! A window that is never shown, with pages in it, and a hand for an agent.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_pages::*;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::{CRYPT_STRING_BASE64, CryptStringToBinaryA};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, w};

use crate::site::{Site, Touch};

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

pub struct World {
    pub pages: Pages,
    pub news: Rc<RefCell<Vec<(PageId, News)>>>,
    /// When the engine was there.
    began: Rc<Cell<Option<Instant>>>,
    pub site: Site,
    pub window: HWND,
    pub agent: Uuid,
}

/// Room for a page in the window's picture, made the way Rune makes it.
pub struct Room {
    device: IDCompositionDevice,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
}

impl Room {
    pub fn new(window: HWND) -> Self {
        // SAFETY: one thread makes, uses and drops all of it.
        unsafe {
            let mut gpu = None;
            let (kind, none) = (D3D_DRIVER_TYPE_HARDWARE, HMODULE::default());
            let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            D3D11CreateDevice(None, kind, none, how, None, D3D11_SDK_VERSION, Some(&mut gpu), None, None)
                .expect("a gpu");
            let gpu: IDXGIDevice = gpu.expect("a gpu").cast().expect("a dxgi device");
            let device: IDCompositionDevice = DCompositionCreateDevice(&gpu).expect("a device");
            let target = device.CreateTargetForHwnd(window, true).expect("a target");
            let visual = device.CreateVisual().expect("a visual");
            target.SetRoot(&visual).expect("a root");
            device.Commit().expect("a commit");
            Self { device, visual, _target: target }
        }
    }

    pub fn place(&self, room: [i32; 4], scale: f64, small: bool) -> Option<Place> {
        Some(Place { visual: self.visual.as_raw(), device: self.device.as_raw(), room, scale, small })
    }
}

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

/// A computer without a screen has all movement switched off, and then a page of Nova rightly keeps still as well.
fn things_move() {
    const MOVES: &str = "--force-prefers-no-reduced-motion";
    let said = std::env::var("NOVA_PAGES_SWITCHES").unwrap_or_default();
    if !said.contains(MOVES) {
        // SAFETY: each test has its process for itself, and its engine has not begun.
        unsafe { std::env::set_var("NOVA_PAGES_SWITCHES", format!("{said} {MOVES}")) };
    }
}

/// A folder of Nova's.
pub struct Data(tempfile::TempDir);

impl Data {
    pub fn new() -> Self {
        Self(tempfile::tempdir().expect("a folder"))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

thread_local! { static WHEELS: Cell<usize> = const { Cell::new(0) }; static MOVES: Cell<usize> = const { Cell::new(0) }; }

/// How many turns of the wheel the window itself got to hear since the last look.
pub fn wheels() -> usize {
    WHEELS.take()
}

/// The same of the pointer's movements.
pub fn moves() -> usize {
    MOVES.take()
}

unsafe extern "system" fn plain(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_MOUSEWHEEL {
        WHEELS.set(WHEELS.get() + 1);
    }
    if message == WM_MOUSEMOVE {
        MOVES.set(MOVES.get() + 1);
    }
    // SAFETY: Windows calls this with a live window.
    unsafe { DefWindowProcW(window, message, w, l) }
}

impl World {
    pub fn new(data: &Path) -> Self {
        things_move();
        // SAFETY: a plain window of this thread, never shown.
        let window = unsafe {
            let class =
                WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("nova-pages-test"), ..Default::default() };
            RegisterClassW(&class);
            // Never shown by a test. Later Windows would not let a program in the background put it on top.
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
                class.lpszClassName,
                w!("test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1000,
                800,
                None,
                None,
                None,
                None,
            )
            .expect("a window")
        };
        let news: Rc<RefCell<Vec<(PageId, News)>>> = Rc::default();
        let hear = news.clone();
        let began: Rc<Cell<Option<Instant>>> = Rc::default();
        let begins = began.clone();
        let hear = Rc::new(move |id, what| {
            if what == News::Ready && begins.get().is_none() {
                begins.set(Some(Instant::now()));
            }
            hear.borrow_mut().push((id, what));
        });
        let ours = |c: Chord| c.ctrl && c.key == u32::from(b'T');
        let pages = Pages::new(window.0 as isize, data, hear, ours).expect("pages");
        // Never into the folder of the person whose computer it is.
        pages.downloads_into(&data.join("down"));
        Self { pages, news, began, site: Site::new(), window, agent: Uuid::from_u128(7) }
    }

    /// One in which a person can write.
    pub fn with_keyboard(data: &Path) -> Self {
        Self::new(data)
    }

    /// In front of the person, as far as the page can tell.
    pub fn looks(&self, page: PageId) {
        let watch = Watch { wide: 400, high: 300, every: Duration::from_secs(1) };
        self.pages.watch(page, Some(watch));
        self.wait(Duration::from_millis(200));
    }

    /// The person's own keys, in the page that they look at.
    pub fn touch(&self, page: PageId, touch: Touch) {
        match touch {
            Touch::Words(words) => self.pages.types(page, &words),
            Touch::Key(key) => self.pages.key(page, &key),
            Touch::Wheel { at: [x, y], by: [_, down] } => {
                let (does, at) = (Does::Wheel(-down as i32), (x as i32, y as i32));
                self.pages.mouse(page, Mouse { does, at, held: [false; 3], ctrl: false, shift: false });
            }
        }
    }

    /// Lets the window live until something is so.
    pub fn until(&self, what: &str, so: impl FnMut() -> bool) {
        self.until_within(Duration::from_secs(20), what, so);
    }

    pub fn until_within(&self, most: Duration, what: &str, mut so: impl FnMut() -> bool) {
        // The first engine of a computer takes up to half a minute to begin, and that is not what is tested.
        let from = Instant::now();
        while !so() {
            let over = match self.began.get() {
                Some(began) => from.max(began).elapsed() >= most,
                None => from.elapsed() >= Duration::from_secs(90),
            };
            if over {
                self.news.borrow_mut().retain(|(_, news)| !matches!(news, News::Seen { .. }));
                let asked: Vec<_> = self.site.asked().into_iter().rev().take(14).collect();
                panic!("waited for {what}; the site was asked last {asked:#?}; heard {:?}", self.news.borrow());
            }
            self.breathe();
        }
    }

    pub fn breathe(&self) {
        // SAFETY: the plain message loop of this thread.
        unsafe {
            let mut message = MSG::default();
            MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT);
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub fn wait(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.breathe();
        }
    }

    /// A message of the mouse as the window gets it.
    pub fn sends(&self, message: u32, held: usize, (x, y): (i32, i32)) {
        let at = (y as isize) << 16 | (x as isize & 0xffff);
        // SAFETY: a live window of this thread.
        unsafe { SendMessageW(self.window, message, Some(WPARAM(held)), Some(LPARAM(at))) };
    }

    pub fn on_screen(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let mut at = POINT { x, y };
        // SAFETY: a live window.
        let _ = unsafe { ClientToScreen(self.window, &mut at) };
        (at.x, at.y)
    }

    pub fn heard(&self, id: PageId, so: impl Fn(&News) -> bool) -> bool {
        self.news.borrow().iter().any(|(page, news)| *page == id && so(news))
    }

    /// Forgets what was heard so far.
    pub fn clear(&self) {
        self.news.borrow_mut().clear();
    }

    /// The pictures of a watched page so far.
    pub fn seen(&self, id: PageId) -> Vec<(String, [f64; 2])> {
        let news = self.news.borrow();
        let seen = news.iter().filter(|(page, _)| *page == id);
        seen.filter_map(|(_, n)| if let News::Seen { jpeg, size } = n { Some((jpeg.clone(), *size)) } else { None })
            .collect()
    }

    /// The colour in the middle of a picture, as near as a JPEG keeps it.
    pub fn colour(&self, jpeg: &str) -> Option<u32> {
        let (mut bytes, mut long) = (vec![0; jpeg.len()], jpeg.len() as u32);
        // SAFETY: the buffer is as long as we say.
        unsafe {
            CryptStringToBinaryA(jpeg.as_bytes(), CRYPT_STRING_BASE64, Some(bytes.as_mut_ptr()), &mut long, None, None)
                .ok()?;
        }
        self.colour_of(&bytes[..long as usize])
    }

    /// How wide and high a JPEG is.
    pub fn size_of(&self, jpeg: &[u8]) -> Option<(u32, u32)> {
        // SAFETY: the picture lives until the end.
        unsafe {
            let all: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = all.CreateStream().ok()?;
            stream.InitializeFromMemory(jpeg).ok()?;
            let decoder =
                all.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let (mut wide, mut high) = (0, 0);
            decoder.GetFrame(0).ok()?.GetSize(&mut wide, &mut high).ok()?;
            Some((wide, high))
        }
    }

    pub fn colour_of(&self, jpeg: &[u8]) -> Option<u32> {
        // SAFETY: every buffer is as long as we say.
        let [b, g, r] = unsafe {
            let all: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = all.CreateStream().ok()?;
            stream.InitializeFromMemory(jpeg).ok()?;
            let decoder =
                all.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let plain = WICConvertBitmapSource(&GUID_WICPixelFormat24bppBGR, &frame).ok()?;
            let (mut wide, mut high) = (0, 0);
            plain.GetSize(&mut wide, &mut high).ok()?;
            let middle = WICRect { X: wide as i32 / 2, Y: high as i32 / 2, Width: 1, Height: 1 };
            let mut one = [0; 3];
            plain.CopyPixels(&middle, 3, &mut one).ok()?;
            one
        };
        // JPEG is off by a little.
        let near = |c: u8| [0u8, 0x80, 0xc0, 0xff].into_iter().min_by_key(|n| n.abs_diff(c)).map(u32::from);
        Some(near(r)? << 16 | near(g)? << 8 | near(b)?)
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

    /// Makes the program that draws the page die.
    pub fn crash(&self, page: PageId) {
        self.pages.go(page, "edge://crash");
    }

    /// The engine's first program for the pages of this test, and no other.
    pub fn engine_processes(&self) -> Vec<u32> {
        // SAFETY: a snapshot of what runs, closed at the end.
        unsafe {
            let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).expect("a list");
            let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = Vec::new();
            let mut more = Process32FirstW(all, &mut one).is_ok();
            while more {
                let name = String::from_utf16_lossy(&one.szExeFile);
                if one.th32ParentProcessID == std::process::id() && name.starts_with("msedgewebview2") {
                    found.push(one.th32ProcessID);
                }
                more = Process32NextW(all, &mut one).is_ok();
            }
            let _ = CloseHandle(all);
            found
        }
    }

    /// Whether the engine of this test was started with that word.
    pub fn engine_says(&self, word: &str) -> bool {
        let which = format!("Name='msedgewebview2.exe' and ParentProcessId={}", std::process::id());
        let ask = format!("(Get-CimInstance Win32_Process -Filter \"{which}\").CommandLine");
        let said = std::process::Command::new("powershell").args(["-NoProfile", "-c", &ask]).output();
        said.is_ok_and(|it| String::from_utf8_lossy(&it.stdout).contains(word))
    }

    /// Windows of the engine and of this test that count as visible. An awake page has one of its own, in which nothing
    /// is ever drawn (`show screen` looks at that).
    pub fn windows(&self) -> usize {
        self.windows_that(|_| true)
    }

    /// Those that lie on a screen.
    pub fn windows_on_a_screen(&self) -> usize {
        // SAFETY: these only ask.
        self.windows_that(|window| unsafe {
            let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN]
                .map(|what| GetSystemMetrics(what));
            let mut at = RECT::default();
            let known = GetWindowRect(window, &mut at).is_ok();
            known && at.left < x + w && at.right > x && at.top < y + h && at.bottom > y
        })
    }

    fn windows_that(&self, so: fn(HWND) -> bool) -> usize {
        unsafe extern "system" fn count(window: HWND, engine: LPARAM) -> BOOL {
            // SAFETY: `engine` is the list below, alive during the call.
            unsafe {
                let (ids, so, found) = &mut *(engine.0 as *mut (Vec<u32>, fn(HWND) -> bool, usize));
                let mut id = 0;
                GetWindowThreadProcessId(window, Some(&mut id));
                *found += usize::from(ids.contains(&id) && IsWindowVisible(window).as_bool() && so(window));
            }
            BOOL(1)
        }
        let mut ids = self.engine_processes();
        ids.push(std::process::id());
        let mut state = (ids, so, 0usize);
        // SAFETY: as above.
        let _ = unsafe { EnumWindows(Some(count), LPARAM(&raw mut state as isize)) };
        state.2
    }

    /// From now on the engine gets no turn for so long, as on a computer that has its hands full.
    pub fn engine_waits(&self, long: Duration) {
        fn with_each(all: &[u32], does: unsafe extern "system" fn(HANDLE) -> i32) {
            for id in all {
                // SAFETY: one of our own children, and the handle is closed here.
                unsafe {
                    let it = OpenProcess(PROCESS_SUSPEND_RESUME, false, *id).expect("the engine");
                    assert_eq!(does(it), 0, "{id}");
                    let _ = CloseHandle(it);
                }
            }
        }
        let all = self.engine_processes();
        assert!(!all.is_empty(), "no engine");
        with_each(&all, NtSuspendProcess);
        std::thread::spawn(move || {
            std::thread::sleep(long);
            with_each(&all, NtResumeProcess);
        });
    }

    /// With the first of them the others begin to end by themselves. One that is gone needs no end, and one that is on its way
    /// lets nobody end it: that one has to be gone soon.
    pub fn kill(id: u32) {
        // SAFETY: one of our own children.
        unsafe {
            let it = match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) {
                Err(why) if why.code() == ERROR_INVALID_PARAMETER.to_hresult() => return,
                it => it.expect("the engine"),
            };
            if let Err(why) = TerminateProcess(it, 1) {
                assert_eq!(why.code(), ERROR_ACCESS_DENIED.to_hresult(), "its end");
                assert_eq!(WaitForSingleObject(it, 10_000), WAIT_OBJECT_0, "nobody can end it, and it goes on");
            }
            let _ = CloseHandle(it);
        }
    }
}
