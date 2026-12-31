//! Extensions of Chrome in the person's own pages, by the engine of macOS 15.4 and later. The pages of agents have none, so
//! an agent never meets one, nor what one writes into a page.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::ptr::{NonNull, null_mut};
use std::rc::{Rc, Weak};
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::NSPopoverDidCloseNotification;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSError, NSNotification, NSNotificationCenter, NSRectEdge, NSSet, NSString, NSTimer, NSURL,
};
use objc2_web_kit::*;

use super::both::Page;
use super::view::Ear;
use super::{Inner, Pages, Up, later, named};
use crate::extension::covers;
use crate::{News, PageId, Profile, site_of};

/// What the pages of extensions call themselves, for many ask which browser this is. Sites never hear it.
const CHROME: &str = "Chrome/143.0.0.0 Safari/537.36";
pub const SCHEME: &str = "webkit-extension";
/// So long at most a page waits for the worker of an extension. One that never comes costs nobody the page.
const WAKES: Duration = Duration::from_secs(3);

pub type Tab = ProtocolObject<dyn WKWebExtensionTab>;
pub type Window = ProtocolObject<dyn WKWebExtensionWindow>;

/// All windows of this program, for extensions one.
#[derive(Clone, Default)]
pub(super) struct Windows(Rc<RefCell<Vec<Up>>>);

impl Windows {
    /// The pages that they hear of. The one that waits for its first address is none yet.
    fn tabs(&self) -> Vec<Rc<Page>> {
        let all: Vec<_> = self.0.borrow().iter().filter_map(Up::upgrade).collect();
        let of = |inner: Rc<Inner>| {
            let (spare, pages) = (inner.spare.get(), inner.pages.borrow().clone());
            pages.into_iter().filter(move |page| page.extended() && Some(page.id) != spare)
        };
        all.into_iter().flat_map(of).collect()
    }

    /// The page that the person has, or had last. One of them always is: without it the engine knows none of the others.
    fn front(&self) -> Option<Rc<Page>> {
        let all = self.tabs();
        let last = all.first()?.up.upgrade()?.extended()?.front.get();
        all.into_iter().max_by_key(|page| (page.placed(), Some(page.id) == last))
    }
}

thread_local! {
    /// What an extension keeps belongs to one engine, so all windows on a folder have the same.
    static ALL: RefCell<Vec<(PathBuf, Weak<Extensions>)>> = const { RefCell::new(vec![]) };
}

/// Whether this system can run them.
pub fn extends() -> bool {
    objc2::available!(macos = 15.4)
}

pub(super) struct Extensions {
    controller: Retained<WKWebExtensionController>,
    pub host: Retained<Host>,
    windows: Windows,
    /// Those that are on, by their keys. `None` while one is read.
    on: RefCell<HashMap<String, Option<Retained<WKWebExtensionContext>>>>,
    /// Where each of them is off: the owners of sites (`site_of`), by its key.
    off: RefCell<HashMap<String, Vec<String>>>,
    /// Those whose worker begins. Until it listens nobody answers what the extension asks out of a page, and it asks once.
    wakes: RefCell<HashSet<String>>,
    /// Pages that were to load before all were read. They would be without them.
    waits: RefCell<Vec<(Weak<Page>, String)>>,
    /// The page that the person had last.
    front: Cell<Option<PageId>>,
}

impl Pages {
    /// The ones that are on, by their keys and folders. Those that are not among them end. `failed` hears of one that does
    /// not start.
    pub fn extensions(&self, all: &[(String, PathBuf)], failed: impl Fn(&str) + 'static) {
        let Some(them) = self.0.extended() else { return };
        them.on.borrow_mut().retain(|key, context| {
            let stays = all.iter().any(|(it, _)| it == key);
            // SAFETY: a live object on the main thread, as all here.
            context
                .iter()
                .filter(|_| !stays)
                .for_each(|it| _ = unsafe { them.controller.unloadExtensionContext_error(it) });
            stays || {
                them.wakes.borrow_mut().remove(key);
                false
            }
        });
        let failed = Rc::new(failed);
        for (key, folder) in all.iter().filter(|(key, _)| !them.on.borrow().contains_key(key)).collect::<Vec<_>>() {
            them.on.borrow_mut().insert(key.clone(), None);
            let (them, failed, key) = (Rc::downgrade(them), Rc::clone(&failed), key.clone());
            let read = RcBlock::new(move |it: *mut WKWebExtension, _: *mut NSError| {
                let Some(them) = them.upgrade() else { return };
                // SAFETY: the engine hands over a live object or nothing.
                let it = unsafe { Retained::retain(it) };
                let (again, failed, name) = (Rc::clone(&them), Rc::clone(&failed), key.clone());
                them.fresh(&key, move || {
                    if !again.read(&name, it.as_deref()) {
                        failed(&name);
                    }
                });
            });
            let folder = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
            // SAFETY: as above.
            unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&folder, &read, self.0.main) };
        }
    }

    /// On which sites each of them is off, by its key: there it reads nothing, writes nothing and keeps nothing out. A page
    /// that is open hears of it when it loads again.
    pub fn extensions_off(&self, all: HashMap<String, Vec<String>>) {
        let Some(them) = self.0.extended() else { return };
        let was = them.off.replace(all);
        let (on, off) = (them.on.borrow(), them.off.borrow());
        for (key, context) in on.iter().filter_map(|(key, it)| Some((key, it.as_ref()?))) {
            let sites = |of: &HashMap<String, Vec<String>>| of.get(key).cloned().unwrap_or_default();
            let (was, now) = (sites(&was), sites(&off));
            was.iter().filter(|it| !now.contains(it)).for_each(|it| shuts_out(context, it, false));
            now.iter().filter(|it| !was.contains(it)).for_each(|it| shuts_out(context, it, true));
        }
    }

    /// The person pressed its name at this page. Most open a small window of their own there.
    pub fn press_extension(&self, id: PageId, key: &str) {
        let page = self.0.page(id).filter(|page| page.extended());
        if let (Some(ear), Some(them)) = (page.and_then(|page| page.ear()), self.0.extended())
            && let Some(Some(context)) = them.on.borrow().get(key)
        {
            // SAFETY: as above.
            unsafe { context.performActionForTab(Some(ProtocolObject::from_ref(&*ear))) };
        }
    }

    /// What this one kept goes.
    pub fn forget_extension(&self, key: &str) {
        let Some(them) = self.0.extended() else { return };
        let (controller, key) = (them.controller.clone(), NSString::from_str(key));
        // SAFETY: as above; the engine hands over a live list.
        unsafe {
            let all = WKWebExtensionController::allExtensionDataTypes(self.0.main);
            let kinds = all.clone();
            let found = RcBlock::new(move |records: NonNull<NSArray<WKWebExtensionDataRecord>>| {
                let its: Vec<_> = records.as_ref().iter().filter(|it| it.uniqueIdentifier() == key).collect();
                let its = NSArray::from_retained_slice(&its);
                controller.removeDataOfTypes_fromDataRecords_completionHandler(&kinds, &its, &RcBlock::new(|| {}));
            });
            them.controller.fetchDataRecordsOfTypes_completionHandler(&all, &found);
        }
    }
}

impl Inner {
    pub fn extended(&self) -> Option<&Rc<Extensions>> {
        let one = || {
            let there = |all: &Vec<(PathBuf, Weak<Extensions>)>| {
                all.iter().find(|it| it.0 == self.data).and_then(|it| it.1.upgrade())
            };
            let them = ALL.with_borrow(there).or_else(|| {
                let new = Rc::new(Extensions::new(self)?);
                ALL.with_borrow_mut(|all| {
                    all.retain(|it| it.1.strong_count() > 0);
                    all.push((self.data.clone(), Rc::downgrade(&new)));
                });
                Some(new)
            })?;
            let mut windows = them.windows.0.borrow_mut();
            windows.retain(|it| it.strong_count() > 0);
            windows.push(self.me.clone());
            drop(windows);
            Some(them)
        };
        self.extensions.get_or_init(|| extends().then(one)?).as_ref()
    }

    /// How a page of an extension is made, which can show no others.
    pub fn own(&self, address: &str) -> Option<Retained<WKWebViewConfiguration>> {
        let key = address.strip_prefix(SCHEME)?.strip_prefix("://")?.split('/').next()?;
        // SAFETY: as above.
        unsafe { self.extended()?.on.borrow().get(key)?.as_ref()?.webViewConfiguration() }
    }

    pub fn how_of(&self, page: &Page) -> Result<Retained<WKWebViewConfiguration>, String> {
        let them = self.extended().filter(|_| page.extended());
        let own = them.and_then(|_| self.own(page.address.borrow().as_deref()?));
        page.own.set(own.is_some());
        let how = own.map_or_else(|| self.how(page.lies_in()), Ok)?;
        // SAFETY: made on the main thread before any page knows it.
        them.iter().for_each(|them| unsafe { how.setWebExtensionController(Some(&them.controller)) });
        Ok(how)
    }
}

/// What extensions hear of a page.
impl Page {
    /// Only the person's own can have any.
    pub fn extended(&self) -> bool {
        self.profile == Profile::Mine
    }

    /// One is on here, or about to be.
    pub fn has_extensions(&self) -> bool {
        let inner = self.up.upgrade().filter(|_| self.extended());
        inner.is_some_and(|inner| inner.extended().is_some_and(|them| !them.on.borrow().is_empty()))
    }

    fn tab(&self, says: impl Fn(&Extensions, &Tab)) {
        if let Some(inner) = self.up.upgrade()
            && let Some(them) = inner.extended().filter(|_| self.extended())
            && let Some(ear) = self.ear()
        {
            says(them, ProtocolObject::from_ref(&*ear));
        }
    }

    pub fn tab_opens(&self) {
        // SAFETY: live objects on the main thread, here and below.
        self.tab(|them, it| unsafe { them.controller.didOpenTab(it) });
    }

    pub fn tab_closes(&self) {
        self.tab(|them, it| unsafe { them.controller.didCloseTab_windowIsClosing(it, false) });
    }

    pub fn tab_in_front(&self) {
        self.tab(|them, it| {
            if them.front.replace(Some(self.id)) != Some(self.id) {
                unsafe { them.controller.didActivateTab_previousActiveTab(it, None) };
            }
        });
    }

    pub fn tab_changes(&self, news: &News) {
        type What = WKWebExtensionTabChangedProperties;
        let what = match news {
            News::Loading | News::Loaded { .. } => What::Loading,
            News::Address(_) => What::URL,
            News::Title(_) => What::Title,
            _ => return,
        };
        self.tab(|them, it| unsafe { them.controller.didChangeTabProperties_forTab(what, it) });
    }

    /// Before it goes to this address: what extensions keep out of pages is a list of the engine's own, which asks nobody
    /// where they are off.
    pub fn keeps_out(&self, address: &str, how: &WKWebpagePreferences) {
        let Some(inner) = self.up.upgrade().filter(|_| self.extended()) else { return };
        let (Some(them), Some(site)) = (inner.extended(), site_of(address)) else { return };
        let off = them.off.borrow();
        let keys = off.iter().filter(|it| it.1.iter().any(|it| covers(it, &site))).map(|it| NSString::from_str(it.0));
        let keys: Vec<Retained<NSString>> = keys.collect();
        // Not said in public, so another system may not have it.
        if !keys.is_empty() && how.respondsToSelector(sel!(_setContentRuleListsEnabled:exceptions:)) {
            let keys = NSSet::from_retained_slice(&keys);
            // SAFETY: it knows this message: whether all lists count, and the names of those that do not.
            let _: () = unsafe { msg_send![how, _setContentRuleListsEnabled: true, exceptions: &*keys] };
        }
    }

    /// True when it has to wait for the extensions. It loads when they are there.
    pub fn waits_for_extensions(self: &Rc<Self>, address: &str) -> bool {
        let Some(inner) = self.up.upgrade().filter(|_| self.extended()) else { return false };
        let Some(them) = inner.extended().filter(|them| !them.all_there()) else { return false };
        them.waits.borrow_mut().push((Rc::downgrade(self), address.into()));
        true
    }
}

impl Extensions {
    fn new(inner: &Inner) -> Option<Self> {
        let (main, windows) = (inner.main, Windows::default());
        let (store, name) = (inner.store(Profile::Mine).ok()?, named(&inner.data, Profile::Mine).ok()?);
        // SAFETY: made on the main thread, on a system that has all of it.
        unsafe {
            let how = WKWebExtensionControllerConfiguration::configurationWithIdentifier(&name, main);
            how.setDefaultWebsiteDataStore(Some(&store));
            let pages = how.webViewConfiguration();
            pages.setWebsiteDataStore(&store);
            pages.setApplicationNameForUserAgent(Some(&NSString::from_str(CHROME)));
            how.setWebViewConfiguration(Some(&pages));
            let controller =
                WKWebExtensionController::initWithConfiguration(WKWebExtensionController::alloc(main), &how);
            let host: Retained<Host> = msg_send![super(Host::alloc(main).set_ivars(windows.clone())), init];
            controller.setDelegate(Some(ProtocolObject::from_ref(&*host)));
            let (center, closed) = (NSNotificationCenter::defaultCenter(), NSPopoverDidCloseNotification);
            center.addObserver_selector_name_object(&host, sel!(closed:), Some(closed), None);
            Some(Self {
                controller,
                host,
                windows,
                on: RefCell::default(),
                off: RefCell::default(),
                wakes: RefCell::default(),
                waits: RefCell::default(),
                front: Cell::new(None),
            })
        }
    }

    /// The engine keeps on the disk that it knows the worker of an extension. After Nova was closed, macOS found it there at
    /// the next start, called the worker started and never ran it, so the extension answered no page any more. So that goes
    /// first, and nothing else that the extension keeps. A newer engine runs it again by itself and loses nothing by this.
    fn fresh(&self, key: &str, then: impl Fn() + 'static) {
        let (class, all) = (WKWebsiteDataStore::class(), sel!(_allowWebsiteDataRecordsForAllOrigins));
        // SAFETY: made with one, and asked on the main thread, where the answers come too; the engine hands over a live list.
        unsafe {
            let store = self.controller.configuration().defaultWebsiteDataStore();
            let Some(store) = store.filter(|_| class.class_method(all).is_some()) else { return then() };
            // Without that it tells only of sites, and nothing of extensions.
            let _: () = msg_send![class, _allowWebsiteDataRecordsForAllOrigins];
            let kinds = NSSet::from_slice(&[WKWebsiteDataTypeServiceWorkerRegistrations]);
            let (what, from, name) = (kinds.clone(), store.clone(), format!("{SCHEME} {key}"));
            let then = Rc::new(then);
            let there = RcBlock::new(move |all: NonNull<NSArray<WKWebsiteDataRecord>>| {
                let its: Vec<_> = all.as_ref().iter().filter(|it| it.displayName().to_string() == name).collect();
                let (its, then) = (NSArray::from_retained_slice(&its), Rc::clone(&then));
                from.removeDataOfTypes_forDataRecords_completionHandler(&what, &its, &RcBlock::new(move || then()));
            });
            store.fetchDataRecordsOfTypes_completionHandler(&kinds, &there);
        }
    }

    /// False when it does not start.
    fn read(self: &Rc<Self>, key: &str, it: Option<&WKWebExtension>) -> bool {
        // It may have been switched off meanwhile.
        if !self.on.borrow().contains_key(key) {
            return true;
        }
        let context = it.and_then(|it| self.begins(key, it));
        let starts = context.is_some();
        match context {
            Some(context) => {
                self.on.borrow_mut().insert(key.into(), Some(context.clone()));
                self.wakes(key, &context);
            }
            None => _ = self.on.borrow_mut().remove(key),
        }
        self.lets_go();
        starts
    }

    fn all_there(&self) -> bool {
        self.wakes.borrow().is_empty() && self.on.borrow().values().all(Option::is_some)
    }

    /// The pages that waited load, once nothing is left to wait for.
    fn lets_go(&self) {
        if self.all_there() {
            let waits = self.waits.take().into_iter().filter_map(|(page, address)| Some((page.upgrade()?, address)));
            waits.for_each(|(page, address)| page.go(&address));
        }
    }

    /// Its worker begins now, and not with the first page that asks it. One that has none says so at once.
    fn wakes(self: &Rc<Self>, key: &str, context: &WKWebExtensionContext) {
        self.wakes.borrow_mut().insert(key.into());
        let (them, key) = (Rc::downgrade(self), key.to_owned());
        let there = Rc::new(move || {
            if let Some(them) = them.upgrade()
                && them.wakes.borrow_mut().remove(&key)
            {
                them.lets_go();
            }
        });
        let late = Rc::clone(&there);
        later(WAKES, &RcBlock::new(move |_: NonNull<NSTimer>| late()));
        // SAFETY: a live object on the main thread, which is where it answers.
        unsafe { context.loadBackgroundContentWithCompletionHandler(&RcBlock::new(move |_: *mut NSError| there())) };
    }

    /// It gets what its manifest asks for, which the person was told, and nothing that it asks for later.
    fn begins(&self, key: &str, it: &WKWebExtension) -> Option<Retained<WKWebExtensionContext>> {
        let yes = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
        // SAFETY: as above.
        unsafe {
            let context = WKWebExtensionContext::contextForExtension(it);
            // What it keeps belongs to these two.
            context.setUniqueIdentifier(&NSString::from_str(key));
            let base = NSURL::URLWithString(&NSString::from_str(&format!("{SCHEME}://{key}")));
            base.iter().for_each(|base| context.setBaseURL(base));
            it.requestedPermissions().iter().for_each(|what| context.setPermissionStatus_forPermission(yes, &what));
            it.allRequestedMatchPatterns()
                .iter()
                .for_each(|what| context.setPermissionStatus_forMatchPattern(yes, &what));
            self.off.borrow().get(key).into_iter().flatten().for_each(|site| shuts_out(&context, site, true));
            self.controller.loadExtensionContext_error(&context).ok().map(|()| context)
        }
    }
}

/// All of a site with what stands before its name, and an address without one by itself.
fn shuts_out(context: &WKWebExtensionContext, site: &str, out: bool) {
    let host = site.split(':').next().unwrap_or(site);
    let plain = !host.contains('.') || host.parse::<std::net::Ipv4Addr>().is_ok();
    let sites = NSString::from_str(&if plain { format!("*://{host}/*") } else { format!("*://*.{host}/*") });
    type Status = WKWebExtensionContextPermissionStatus;
    let status = if out { Status::DeniedExplicitly } else { Status::Unknown };
    // SAFETY: live objects on the main thread.
    unsafe {
        let what =
            WKWebExtensionMatchPattern::initWithString_error(WKWebExtensionMatchPattern::alloc(context.mtm()), &sites);
        what.iter().for_each(|what| context.setPermissionStatus_forMatchPattern(status, what));
    }
}

define_class!(
    /// The windows as extensions see them, all as one, with the person's own pages and no others.
    // SAFETY: a plain object without `Drop`, made and used on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaExtensions"]
    #[ivars = Windows]
    pub(super) struct Host;

    impl Host {
        /// With its small window the engine gave the keyboard to nobody. Whoever had it before has it again.
        #[unsafe(method(closed:))]
        fn closed(&self, _: &NSNotification) {
            let Some(inner) = self.ivars().front().and_then(|page| page.up.upgrade()) else { return };
            match inner.keyboard.get().and_then(|id| inner.page(id)) {
                Some(page) => page.focus(),
                None => inner.window_has_keyboard(),
            }
        }
    }

    unsafe impl NSObjectProtocol for Host {}

    unsafe impl WKWebExtensionWindow for Host {
        #[unsafe(method_id(tabsForWebExtensionContext:))]
        fn tabs(&self, _: &WKWebExtensionContext) -> Retained<NSArray<Tab>> {
            let tabs: Vec<_> = self.ivars().tabs().iter().filter_map(|page| Some(tab(page.ear()?))).collect();
            NSArray::from_retained_slice(&tabs)
        }

        #[unsafe(method_id(activeTabForWebExtensionContext:))]
        fn active(&self, _: &WKWebExtensionContext) -> Option<Retained<Tab>> {
            self.ivars().front().and_then(|page| page.ear()).map(tab)
        }
    }

    unsafe impl WKWebExtensionControllerDelegate for Host {
        #[unsafe(method_id(webExtensionController:openWindowsForExtensionContext:))]
        fn windows(&self, _: &WKWebExtensionController, _: &WKWebExtensionContext) -> Retained<NSArray<Window>> {
            NSArray::from_slice(&[ProtocolObject::from_ref(self)])
        }

        #[unsafe(method_id(webExtensionController:focusedWindowForExtensionContext:))]
        fn focused(&self, _: &WKWebExtensionController, _: &WKWebExtensionContext) -> Option<Retained<Window>> {
            Some(ProtocolObject::from_retained(self.retain()))
        }

        /// Only beside a page that the person has in front of them: many open one to say hello when they are added.
        #[unsafe(method(webExtensionController:openNewTabUsingConfiguration:forExtensionContext:completionHandler:))]
        fn opens(
            &self,
            _: &WKWebExtensionController,
            how: &WKWebExtensionTabConfiguration,
            _: &WKWebExtensionContext,
            done: &DynBlock<dyn Fn(*mut Tab, *mut NSError)>,
        ) {
            // SAFETY: the engine passes a live object.
            let (url, behind) = unsafe { (how.url().and_then(|url| url.absoluteString()), !how.shouldBeActive()) };
            let page = self.seen().zip(url);
            let page = page.and_then(|(from, url)| Some(from.up.upgrade()?.another(&from, &url.to_string(), behind)));
            let tab = page.and_then(|page| page.ear()).map(tab);
            done.call((tab.map_or(null_mut(), |tab| Retained::as_ptr(&tab).cast_mut()), null_mut()));
        }

        /// Its own small window hangs at the upper right corner of the page, below the sign that was pressed.
        #[unsafe(method(webExtensionController:presentPopupForAction:forExtensionContext:completionHandler:))]
        fn shows(
            &self,
            _: &WKWebExtensionController,
            action: &WKWebExtensionAction,
            _: &WKWebExtensionContext,
            done: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            // SAFETY: as above.
            if let (Some(view), Some(window)) = (self.seen().and_then(|page| page.view()), unsafe { action.popupPopover() }) {
                let at = CGPoint { x: view.seat().bounds().size.width - 24.0, y: 0.0 };
                let at = CGRect { origin: at, size: CGSize { width: 1.0, height: 1.0 } };
                window.showRelativeToRect_ofView_preferredEdge(at, view.seat(), NSRectEdge::MaxY);
            }
            done.call((null_mut(),));
        }
    }
);

impl Host {
    /// The page that the person sees now.
    fn seen(&self) -> Option<Rc<Page>> {
        self.ivars().front().filter(|page| page.placed())
    }
}

/// The window that this page is in, for whoever sees it from outside.
pub fn window_of(page: &Page) -> Option<Retained<Window>> {
    Some(ProtocolObject::from_retained(page.up.upgrade()?.extended()?.host.clone()))
}

fn tab(ear: Retained<Ear>) -> Retained<Tab> {
    ProtocolObject::from_retained(ear)
}
