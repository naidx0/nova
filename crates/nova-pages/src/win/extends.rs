//! Extensions of Chrome in the person's own pages. The engine is Chrome's and runs them as they come. This says which are on, and
//! gives the small window of one its place at the page: `docs/proof/extensions.md`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, Result, w};

use super::both::Page;
use super::page::{ask, profile_name, read};
use super::{COME_BACK, Engine, Inner, NOWHERE, Pages};
use crate::extension::{door, id_of};
use crate::{PageId, Profile};

/// The largest that the small window of one gets, as in Chrome.
const MOST: (f64, f64) = (800.0, 600.0);
/// To our own window: this small window goes. By the time it hears that, another one may stand there.
pub const ENDS: u32 = WM_APP + 3;

/// Whether this system can run them.
pub fn extends() -> bool {
    true
}

type Failed = Rc<dyn Fn(&str)>;

#[derive(Default)]
pub struct Extensions {
    /// Those that are to be on, by their keys, with their folders.
    pub on: RefCell<Vec<(String, PathBuf)>>,
    failed: RefCell<Option<Failed>>,
    /// Where the person's pages live, from the first of them on. Nobody else has any.
    profile: RefCell<Option<ICoreWebView2Profile7>>,
    /// What the engine was asked and did not answer yet. A page that began before would be without them.
    owes: Cell<usize>,
    waits: RefCell<Vec<Weak<Page>>>,
    small: RefCell<Option<Small>>,
}

/// The window of its own that one opens at a page.
struct Small {
    window: HWND,
    controller: Option<ICoreWebView2Controller3>,
    /// Its upper right corner on the screen, and how large a point is there.
    at: POINT,
    scale: f64,
}

impl Drop for Small {
    fn drop(&mut self) {
        // SAFETY: both are ours and nobody has them any more.
        unsafe {
            self.controller.take().into_iter().for_each(|it| _ = it.Close());
            _ = DestroyWindow(self.window);
        }
    }
}

impl Pages {
    /// The ones that are on, by their keys and folders. The others end. `failed` hears of one that does not start.
    pub fn extensions(&self, all: &[(String, PathBuf)], failed: impl Fn(&str) + 'static) {
        self.0.extensions.on.replace(all.to_vec());
        if !all.is_empty() {
            self.0.jobs.have_extensions();
        }
        self.0.extensions.failed.replace(Some(Rc::new(failed)));
        self.0.settles(None);
        super::idle::looks();
    }

    /// The engine of Windows has no such switch, and nobody is offered one (`extension::BY_SITE`).
    pub fn extensions_off(&self, _: HashMap<String, Vec<String>>) {}

    /// What this one kept goes, and it with it.
    pub fn forget_extension(&self, key: &str) {
        self.0.settles(Some(id_of(key)));
    }

    /// The person pressed its name at this page. Most open a small window of their own there.
    pub fn press_extension(&self, id: PageId, key: &str) {
        let on = self.0.extensions.on.borrow();
        let Some((page, (_, folder))) =
            self.0.page(id).filter(|it| it.profile == Profile::Mine).zip(on.iter().find(|it| it.0 == key))
        else {
            return;
        };
        let manifest = std::fs::read(folder.join("manifest.json")).ok();
        let manifest: Value = manifest.and_then(|it| serde_json::from_slice(&it).ok()).unwrap_or_default();
        let own = ["action", "browser_action"].iter().find_map(|it| manifest[it]["default_popup"].as_str());
        if let Some(own) = own {
            self.0.opens_small(&page, &format!("{}{}", door(key), own.trim_start_matches('/')));
        }
    }
}

impl Page {
    /// A page of the person's own, and one is on here, or about to be.
    pub fn has_extensions(&self) -> bool {
        self.profile == Profile::Mine && self.up.upgrade().is_some_and(|inner| !inner.extensions.on.borrow().is_empty())
    }

    /// True when the page has to wait for them. It begins when they are there. All that has the person's sign-ins has them too,
    /// also the page of an agent that may use those.
    pub fn waits_for_extensions(self: &Rc<Self>, view: &ICoreWebView2_11) -> bool {
        let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) else { return false };
        let them = &inner.extensions;
        if them.profile.borrow().is_none() {
            // SAFETY: a live view on its own thread.
            let profile = unsafe { view.cast::<ICoreWebView2_13>().and_then(|it| it.Profile()?.cast()) };
            them.profile.replace(profile.ok());
            inner.settles(None);
        }
        let waits = them.owes.get() > 0;
        if waits {
            them.waits.borrow_mut().push(Rc::downgrade(self));
        }
        waits
    }
}

impl Inner {
    /// Everything of ours that was ever added, by the name that the engine has for it.
    fn known(&self) -> Vec<String> {
        let all = std::fs::read_dir(self.data.join("extensions")).into_iter().flatten().flatten();
        all.map(|it| id_of(&it.file_name().to_string_lossy())).collect()
    }

    /// The engine has those that are on, and no others of ours. `gone` ends for good.
    fn settles(self: &Rc<Self>, gone: Option<String>) {
        let Some(profile) = self.extensions.profile.borrow().clone() else { return };
        if gone.is_none() && self.extensions.on.borrow().is_empty() && self.known().is_empty() {
            return;
        }
        let (up, its) = (Rc::downgrade(self), profile.clone());
        let done = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, all| {
            let Some(inner) = up.upgrade() else { return Ok(()) };
            let sorted = all.map_or(Ok(()), |all| inner.sorts(&its, &all, gone.as_deref()));
            inner.answered();
            sorted
        }));
        // SAFETY: a live profile on its own thread, here and below.
        self.asks(unsafe { profile.GetBrowserExtensions(&done) });
    }

    fn asks(self: &Rc<Self>, asked: Result<()>) {
        self.extensions.owes.update(|it| it + 1);
        if asked.is_err() {
            self.answered();
        }
    }

    fn answered(&self) {
        self.extensions.owes.update(|it| it.saturating_sub(1));
        if self.extensions.owes.get() == 0 {
            self.extensions.waits.take().iter().filter_map(Weak::upgrade).for_each(|page| page.begin());
        }
    }

    fn sorts(
        self: &Rc<Self>,
        profile: &ICoreWebView2Profile7,
        all: &ICoreWebView2BrowserExtensionList,
        gone: Option<&str>,
    ) -> Result<()> {
        let mut there = HashMap::new();
        let answer = || {
            let up = Rc::downgrade(self);
            move || {
                up.upgrade().iter().for_each(|inner| inner.answered());
                Ok(())
            }
        };
        // SAFETY: as above.
        unsafe {
            for n in 0..ask(|m| all.Count(m)) {
                let it = all.GetValueAtIndex(n)?;
                there.insert(read(|p| it.Id(p)), it);
            }
            if let Some(it) = gone.and_then(|id| there.get(id)) {
                let done = answer();
                self.asks(it.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_| done()))));
            }
            let on: Vec<_> = self
                .extensions
                .on
                .borrow()
                .iter()
                .map(|(key, folder)| (id_of(key), key.clone(), folder.clone()))
                .collect();
            for id in self.known() {
                let (Some(it), on) = (there.get(&id), on.iter().any(|it| it.0 == id)) else { continue };
                if ask(|is| it.IsEnabled(is)).as_bool() != on && gone != Some(&*id) {
                    let done = answer();
                    self.asks(
                        it.Enable(on, &BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| done()))),
                    );
                }
            }
            for (_, key, folder) in on.into_iter().filter(|it| !there.contains_key(&it.0)) {
                let (up, folder) = (Rc::downgrade(self), HSTRING::from(folder.as_os_str()));
                let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |why, _| {
                    let Some(inner) = up.upgrade() else { return Ok(()) };
                    if why.is_err() {
                        inner.extensions.on.borrow_mut().retain(|it| it.0 != key);
                        let failed = inner.extensions.failed.borrow().clone();
                        failed.iter().for_each(|failed| failed(&key));
                    }
                    inner.answered();
                    Ok(())
                }));
                self.asks(profile.AddBrowserExtension(&folder, &done));
            }
        }
        Ok(())
    }

    /// The engine died: another one has to be asked again.
    pub fn extensions_die(&self) {
        let them = &self.extensions;
        (_, _) = (them.profile.take(), them.small.take());
        them.owes.set(0);
        them.waits.take();
    }

    /// Whether a new page is an extension's wish. The engine tells it to any page with the person's sign-ins, and in the same
    /// words as when that page wanted it. It is one at a page that nobody sees, and while the small window of one is open.
    pub fn wants_beside(&self, page: &Page) -> bool {
        let small = page.uses() == Profile::Mine && self.extensions.small.borrow().is_some();
        small || page.has_extensions() && !page.placed()
    }

    /// Another page, which one wants. It stands beside the one that they have in
    /// front of them, and without one it is nothing: many want to say hello when they are added.
    pub fn beside(self: &Rc<Self>, address: &str) {
        let from = self.pages.borrow().iter().find(|page| page.profile == Profile::Mine && page.placed()).cloned();
        // Not the pages of the engine itself, which open in a window of Edge.
        if let Some(from) = from.filter(|_| ["http", "chrome-extension"].iter().any(|it| address.starts_with(it))) {
            self.another(&from, address, false);
        }
        self.small_ends(None);
    }

    // The small window of one.

    pub fn small_ends(&self, which: Option<usize>) {
        let is = |it: &Small| which.is_none_or(|which| which == it.window.0 as usize);
        let small = self.extensions.small.borrow_mut().take_if(|it| is(it));
        if small.is_some() && self.keyboard.get().is_some() {
            // SAFETY: posting to our own window.
            _ = unsafe { PostMessageW(Some(self.own), COME_BACK, WPARAM(0), LPARAM(0)) };
        }
    }

    fn opens_small(self: &Rc<Self>, page: &Page, address: &str) {
        let engine = match &*self.engine.borrow() {
            Engine::On(engine) => engine.clone(),
            _ => return,
        };
        let (Some([x, y, wide, _]), scale) = (page.room(), page.scale()) else { return };
        // SAFETY: windows of this thread and objects of the engine on their own thread, here and below.
        unsafe {
            let class =
                WNDCLASSW { lpfnWndProc: Some(on_small), lpszClassName: w!("nova-extension"), ..Default::default() };
            RegisterClassW(&class);
            let mut at = POINT { x: x + wide - (8.0 * scale) as i32, y: y + (4.0 * scale) as i32 };
            _ = ClientToScreen(self.window, &mut at);
            let made = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.lpszClassName,
                None,
                WS_POPUP,
                NOWHERE,
                NOWHERE,
                1,
                1,
                Some(self.window),
                None,
                None,
                None,
            );
            let Ok(window) = made else { return };
            SetWindowLongPtrW(window, GWLP_USERDATA, self.own.0 as isize);
            let round = DWMWCP_ROUND;
            _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            self.extensions.small.replace(Some(Small { window, controller: None, at, scale }));
            let (up, address) = (Rc::downgrade(self), address.to_owned());
            let front = page.address.borrow().clone().unwrap_or_default();
            let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, by| {
                let (Some(inner), Some(by)) = (up.upgrade(), by) else { return Ok(()) };
                if inner.extensions.small.borrow().as_ref().is_none_or(|it| it.window != window) {
                    return by.Close();
                }
                inner.small_is(window, by.cast()?, &front, &address)
            }));
            let asked = engine.CreateCoreWebView2ControllerOptions().and_then(|options| {
                options.SetProfileName(&HSTRING::from(profile_name(Profile::Mine)))?;
                engine.CreateCoreWebView2ControllerWithOptions(window, &options, &done)
            });
            if asked.is_err() {
                self.small_ends(None);
            }
        }
    }

    unsafe fn small_is(
        self: &Rc<Self>,
        window: HWND,
        by: ICoreWebView2Controller3,
        front: &str,
        address: &str,
    ) -> Result<()> {
        // SAFETY: as above.
        unsafe {
            let view = by.CoreWebView2()?;
            by.SetShouldDetectMonitorScaleChanges(false)?;
            // Else the engine never hears that its window came up, and draws nothing.
            by.SetIsVisible(false)?;
            if let Some(small) = &mut *self.extensions.small.borrow_mut() {
                by.SetRasterizationScale(small.scale)?;
                let [wide, high] = [MOST.0, MOST.1].map(|it| (it * small.scale) as i32);
                by.SetBounds(RECT { left: 0, top: 0, right: wide, bottom: high })?;
                small.controller = Some(by.clone());
            }
            let (mut token, own, window) = (0, self.own.0 as isize, window.0 as usize);
            let ends = move || PostMessageW(Some(HWND(own as _)), ENDS, WPARAM(window), LPARAM(0));
            let up = Rc::downgrade(self);
            let sizes = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let said = args.map(|it| read(|p| it.WebMessageAsJson(p))).unwrap_or_default();
                if let (Some(inner), Ok(size)) = (up.upgrade(), serde_json::from_str(&said)) {
                    inner.small_shows(size);
                }
                Ok(())
            }));
            view.add_WebMessageReceived(&sizes, &mut token)?;
            view.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| ends())),
                &mut token,
            )?;
            let up = Rc::downgrade(self);
            let opens = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (up.upgrade(), args) else { return Ok(()) };
                args.SetHandled(true)?;
                inner.beside(&read(|p| args.Uri(p)));
                Ok(())
            }));
            view.add_NewWindowRequested(&opens, &mut token)?;
            let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if args.is_some_and(|a| ask(|k| a.VirtualKey(k)) == u32::from(VK_ESCAPE.0)) { ends() } else { Ok(()) }
            }));
            by.add_AcceleratorKeyPressed(&keys, &mut token)?;
            let script = format!("{}({})", include_str!("small.js").trim_end(), Value::from(front));
            let (its, address) = (view.clone(), HSTRING::from(address));
            let ready = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, _| {
                its.Navigate(&address)
            }));
            view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &ready)
        }
    }

    /// It said how large it is. The first time it comes up, when somebody can see the page at which it hangs.
    fn small_shows(&self, [wide, high]: [f64; 2]) {
        let small = self.extensions.small.borrow();
        let Some((it, by)) = small.as_ref().and_then(|it| Some((it, it.controller.as_ref()?))) else { return };
        let [wide, high] =
            [(wide, MOST.0), (high, MOST.1)].map(|(size, most)| (size.clamp(25.0, most) * it.scale) as i32);
        // SAFETY: as above.
        unsafe {
            _ = by.SetBounds(RECT { left: 0, top: 0, right: wide, bottom: high });
            let before = IsWindowVisible(it.window).as_bool();
            let shows = if IsWindowVisible(self.window).as_bool() { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | shows;
            _ = SetWindowPos(it.window, None, it.at.x - wide, it.at.y, wide, high, flags);
            if !before && IsWindowVisible(it.window).as_bool() {
                _ = by.SetIsVisible(true);
                _ = SetForegroundWindow(it.window);
                _ = by.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }
}

/// It goes as soon as the person does something else.
unsafe extern "system" fn on_small(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: a live window of ours, which knows our other one.
    unsafe {
        if message == WM_ACTIVATE && w.0 & 0xffff == WA_INACTIVE as usize {
            _ = PostMessageW(
                Some(HWND(GetWindowLongPtrW(window, GWLP_USERDATA) as _)),
                ENDS,
                WPARAM(window.0 as usize),
                LPARAM(0),
            );
        }
        DefWindowProcW(window, message, w, l)
    }
}
