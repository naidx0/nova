//! One page: a view of the system's engine, which lies in the view that the window gives it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine;
use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use nova_model::far_page;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBitmapImageFileType, NSEvent, NSEventModifierFlags, NSImage, NSPrintInfo, NSView,
    NSVisualEffectView, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::*;
use objc2_web_kit::*;
use serde_json::Value;

use super::asks::{Say, Waits};
use super::both::{Page, Timer, lies_in};
use super::extensions::SCHEME;
use super::files::Half;
use super::log::hears_loads;
use super::still::Still;
use super::tools::Tools;
use super::view::{Away, Ear, HEARD, Sheet, watched};
use super::{Inner, cookies, icon, keys};
use crate::line::{Board, Job};
use crate::{Given, Holder, News, OUT_OF_SIGHT, Place, Profile, origin_of};

/// What a page has on a Mac beside what each has.
#[derive(Default)]
pub struct Own {
    /// Where the last file lies that it was sent to.
    folder: RefCell<Option<Retained<NSURL>>>,
    /// Whose it is, while that stands over it.
    pub whose: RefCell<Option<Retained<NSVisualEffectView>>>,
    control: RefCell<Option<Control>>,
    /// Where it was sent last. The engine forgets that when nothing comes from there.
    meant: RefCell<String>,
    /// The page that was to come did not. The one before it is still there, below the words about it.
    failed: Cell<bool>,
    /// The site that proved nothing just now, and what it showed.
    pub showed: RefCell<Option<(String, Retained<NSArray>)>>,
    /// Something loads and none of it is there yet: what still comes from the document before does not count.
    awaited: Cell<bool>,
    /// The person or Nova just sent it somewhere, and that did not begin yet.
    sends: Cell<bool>,
    /// What loads was sent by them, and not by the page itself.
    ours: Cell<bool>,
    /// The person ended it, so nobody has to tell them.
    stopped: Cell<bool>,
    /// The question that stands there is whether to leave.
    pub leaving: Cell<bool>,
    pub dialog: RefCell<Option<Waits>>,
    /// Who wants to know where the person is, and waits.
    pub places: RefCell<Vec<(String, Say)>>,
    /// Where it was when it was put away, with the way back and forward, in the engine's own words.
    pub state: RefCell<Option<Retained<AnyObject>>>,
    /// It is made for the pages of an extension, and can show no others.
    pub own: Cell<bool>,
    /// How often it was not let sleep because it still loads. Asleep: how often it got more time for its last picture.
    pub waited: Cell<u8>,
    /// The document whose icon was asked for, and where it named some.
    icon: RefCell<Option<(u64, Vec<String>)>>,
    /// The script that brings back what the site kept.
    gives: RefCell<Option<Retained<WKUserScript>>>,
    /// What stands there came as the answer to something that was sent. Loading it again would send that twice.
    sent: Cell<bool>,
    /// The person silenced it.
    pub silent: Cell<bool>,
    /// What it opens next was asked for in its menu, and one stays here.
    pub behind: Cell<bool>,
    /// Where Nova sent it, as the engine writes it, until something came of that. Only this runs ahead of what one sees.
    chosen: RefCell<Option<String>>,
    /// When the person last pressed or typed in it.
    used: Cell<Option<Instant>>,
    /// The time on the last key. One that the page had no use for comes a second time, and is no new one.
    last_key: Cell<f64>,
    pub hand: Tools,
    /// What is here of files that broke off.
    pub halves: RefCell<HashMap<PathBuf, Half>>,
    /// The window it lies in while an agent has it and the person does not look.
    pub away_in: RefCell<Option<Retained<Away>>>,
    pub far: super::brings::Waits,
}

/// After a load that was given up another one begins within this time, or none.
const NOTHING_COMES: Duration = Duration::from_millis(500);
/// So many milliseconds a page may take to be as large again as it was in the window, before what it drew is kept.
const LAYS_OUT: u32 = 100;

/// A file on its way, and how much of it was told.
pub type File = (Retained<WKDownload>, u8, PathBuf);

/// Goes with its page.
#[derive(Clone)]
struct Control {
    view: Still,
    ear: Retained<Ear>,
}

/// The folder of a file. No other address has one.
fn folder(url: &NSURL) -> Option<Retained<NSURL>> {
    if url.isFileURL() { url.URLByDeletingLastPathComponent() } else { None }
}

/// The same place, also when the engine asks for it over https.
fn same(one: &str, other: &str) -> bool {
    let bare = |it: &str| it.strip_prefix("https://").or(it.strip_prefix("http://")).map(str::to_owned);
    one == other || bare(one).is_some() && bare(one) == bare(other)
}

/// Whether there is something to copy: marked words, also in a field, a frame or a part that is closed to us, or a page that
/// is no page. A site that draws its own marks says so itself when it is asked with a copy that goes nowhere.
const MARKED: &str = "(() => {
    let at = document.activeElement, marked = getSelection(), by = marked?.anchorNode;
    if (!document.contentType.includes('html') || !marked?.isCollapsed || at?.localName === 'iframe') return true;
    if (at?.shadowRoot || by?.shadowRoot || by?.childNodes[marked.anchorOffset]?.shadowRoot) return true;
    if (at?.selectionStart === null || at?.selectionStart < at?.selectionEnd) return true;
    return !(at ?? document).dispatchEvent(new ClipboardEvent('copy', { bubbles: true, cancelable: true, composed: true, clipboardData: new DataTransfer() }));
})()";

/// When the system has the microphone shut the engine says no to the page and asks nobody, us neither. So the page's own
/// question is followed, and Nova's corner hears of a no. Nothing that the page says here is taken for more than that.
const REFUSED: &str = "(() => {
    const all = globalThis.MediaDevices?.prototype, was = all?.getUserMedia;
    if (!was) return;
    all.getUserMedia = new Proxy(was, { apply(was, who, args) {
        const given = Reflect.apply(was, who, args);
        given.catch((why) => {
            if (why?.name !== 'NotAllowedError') return;
            if (args[0]?.audio) dispatchEvent(new Event('nova-refused-hear'));
            if (args[0]?.video) dispatchEvent(new Event('nova-refused-see'));
        });
        return given;
    } });
})()";

impl Page {
    /// To ask it something. See `still.rs` for telling it something.
    pub fn view(&self) -> Option<Still> {
        self.control.borrow().as_ref().map(|c| c.view.clone())
    }

    pub fn has_ground(&self) {
        self.view().iter().for_each(|view| super::pane::wall(view.seat()));
    }

    pub fn ear(&self) -> Option<Retained<Ear>> {
        self.control.borrow().as_ref().map(|c| c.ear.clone())
    }

    // Coming and going.

    /// `how` belongs to its profile, or comes from the page that opened this one.
    pub fn start(self: &Rc<Self>, how: &WKWebViewConfiguration, inner: &Inner) -> Retained<Sheet> {
        let main = inner.main;
        let (wide, high) = self.out_of_sight();
        let room = CGRect { origin: CGPoint::ZERO, size: CGSize { width: wide.into(), height: high.into() } };
        let ear = Ear::new(self, main);
        // SAFETY: live objects on their own thread. A window that a page opens comes with what its opener hears; it gets its
        // own.
        unsafe {
            let hears = WKUserContentController::new(main);
            how.setUserContentController(&hears);
            hears.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*ear),
                &inner.world,
                ns_string!("nova"),
            );
            let inside = concat!(
                "globalThis.novaTyped = (what) => webkit.messageHandlers.nova.postMessage(what || 'typed');",
                "globalThis.novaSigns = (what) => webkit.messageHandlers.nova.postMessage(what);",
                "for (const it of ['hear', 'see']) addEventListener('nova-refused-' + it, () => webkit.messageHandlers.nova.postMessage(JSON.stringify({ refused: it })));",
                "globalThis.novaIcons = () => webkit.messageHandlers.nova.postMessage('{\"icons\":true}');",
                "globalThis.novaLogs = (what) => webkit.messageHandlers.nova.postMessage('{\"log\":' + what + '}');",
                include_str!("../log.js"),
                include_str!("../inside.js")
            );
            hears.addUserScript(&script(inside, false, &inner.world, main));
            let its = WKContentWorld::pageWorld(main);
            hears.addUserScript(&script(REFUSED, false, &its, main));
            hears.addUserScript(&script(include_str!("passkeys.js"), false, &its, main));
            hears.addUserScript(&script(include_str!("../console.js"), false, &its, main));
            hears.addUserScript(&script(include_str!("tools.js"), false, &inner.world, main));
            if self.address.borrow().as_deref().is_some_and(crate::shut::is_shut) {
                hears.addUserScript(&script(crate::shut::TAKEN, false, &WKContentWorld::pageWorld(main), main));
            }
            // One that could not be taken out again would give it to every document after the first one.
            let once = hears.respondsToSelector(sel!(_removeUserScript:));
            if let Some(back) = once.then(|| self.storage_back()).flatten() {
                let back = script(&format!("{back}; globalThis.novaTyped?.('back')"), true, &inner.world, main);
                hears.addUserScript(&back);
                *self.gives.borrow_mut() = Some(back);
            }
        }
        let view = Sheet::new(self, room, how, main);
        // SAFETY: live objects on their own thread. The page takes the ear away again in `shut`. The engine has known this
        // one name since the first version and paints nothing of its own where it is off.
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*ear)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*ear)));
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            view.setPageZoom(self.zoom.get());
            for what in watched(&view) {
                let (what, new) = (NSString::from_str(what), NSKeyValueObservingOptions::New);
                view.addObserver_forKeyPath_options_context(&ear, &what, new, std::ptr::null_mut());
            }
        }
        let still = Still::new(view.clone());
        still.has_white(false);
        let hears = hears_loads(&view, Some(&ear));
        self.shared.note(|board| board.log.hears = hears);
        super::pane::wall(&view);
        *self.control.borrow_mut() = Some(Control { view: still, ear });
        if self.silent.get() {
            self.silence(true);
        }
        self.sit();
        self.shared.note(|board| board.open = true);
        self.tell(News::Ready);
        let (state, address) = (self.state.take(), self.address.borrow().clone());
        let file = address.as_deref().is_some_and(|at| at.starts_with("file:") || far_page::is(at));
        if let Some(state) = state.filter(|_| !file) {
            // An agent that wants it waits for what comes.
            self.shared.note(|board| board.loading = true);
            self.sends.set(true);
            // SAFETY: what a view of the same kind gave when it was put away.
            let back = move |view: &Sheet| unsafe { view.setInteractionState(Some(&state)) };
            // On the way back from here may lie a file.
            match self.folder.borrow().clone() {
                Some(folder) => self.keeps_beside(&view, folder, move |_, view| back(view)),
                None => back(&view),
            }
        } else if let Some(address) = address {
            self.load(&address);
        }
        self.rest();
        view
    }

    /// The others stay as they are.
    pub fn gives_no_more(&self) {
        if let (Some(it), Some(view)) = (self.gives.take(), self.view()) {
            // SAFETY: `start` looked whether it is there. Live objects on their own thread.
            super::safely(|| unsafe {
                let _: () = msg_send![&*view.controller(), _removeUserScript: &*it];
            });
        }
    }

    /// Nothing of the engine's reaches the page after this. `loading` as in `empties`.
    pub fn closes(&self, loading: bool) {
        self.answer(false, None);
        self.no_places();
        self.far.clear();
        let view = self.resumed();
        self.empties(loading);
        self.hand.docs.borrow_mut().clear();
        self.promised_nothing();
        self.tab_closes();
        let Some((view, Control { ear, .. })) = view.zip(self.control.take()) else { return };
        // SAFETY: live objects on their own thread; each name was watched since `start`.
        unsafe {
            for what in watched(&view) {
                view.removeObserver_forKeyPath(&ear, &NSString::from_str(what));
            }
            hears_loads(&view, None);
            view.setNavigationDelegate(None);
            view.setUIDelegate(None);
            super::safely(|| view.stopLoading());
            // Whoever still holds it: nobody hears it any more.
            // The engine throws for one that slept when the system ended its program.
            super::safely(|| view.setAllMediaPlaybackSuspended_completionHandler(true, None));
            // It keeps the ear alive.
            view.configuration().userContentController().removeAllScriptMessageHandlers();
        }
        view.removeFromSuperview();
        self.away_in.take().iter().for_each(|window| window.close());
    }

    pub fn place(self: &Rc<Self>, place: Option<Place>) {
        let was = self.place.replace(place);
        if was == place {
            return;
        }
        if place.is_none() && was.is_some_and(|was| !was.small) && self.is_persons() && !self.lent() {
            // It is asked before its size changes, and answers in that order.
            let (page, kept) = (self.same_profile(), self.let_go.get());
            self.corner("nova.place()", move |at| page().iter().for_each(|page| page.leaves_at(kept, at.clone())));
        }
        if let Some(view) = self.view().filter(|_| place.is_none()) {
            let size = view.seat().frame().size;
            self.sat.set(Some((size.width, size.height)));
        }
        self.shared.note(|board| board.seen = place.is_some());
        if place.is_some() {
            self.wake();
        }
        self.sit();
        self.rest();
        match self.up.upgrade() {
            Some(inner) if place.is_none() => inner.gone(self.id),
            _ => self.tab_in_front(),
        }
        if self.lent()
            && let Some(inner) = self.up.upgrade()
        {
            inner.lend(self, true);
        }
    }

    /// Nobody waits for an answer in it, and it does not fill the screen.
    pub fn is_free(&self) -> bool {
        let fills = |view: Still| view.fills() != WKFullscreenState::NotInFullscreen;
        !self.lent()
            && !self.busy()
            && self.dialog.borrow().is_none()
            && self.places.borrow().is_empty()
            && !self.view().is_some_and(fills)
    }

    pub fn sit(&self) {
        let (Some(view), Some(inner)) = (self.view(), self.up.upgrade()) else { return };
        // The engine has taken it to a window of its own, and brings it back.
        if view.fills() != WKFullscreenState::NotInFullscreen {
            return;
        }
        let view = view.seat();
        // SAFETY: the window hands out a live view of this thread and takes the place back before that view goes.
        let room = self.place.get().and_then(|place| unsafe { place.visual.cast::<NSView>().as_ref() });
        let under = room.map(|room| room.retain()).unwrap_or_else(|| {
            let away = self.away_in.borrow().as_ref().and_then(|window| window.contentView());
            away.unwrap_or_else(|| inner.out_of_sight())
        });
        // SAFETY: a live view.
        let sits = unsafe { view.superview() }.is_some_and(|now| now == under);
        if !sits {
            under.addSubview(view);
        }
        let (wide, high) = self.out_of_sight();
        let away = CGRect { origin: CGPoint::ZERO, size: CGSize { width: wide.into(), height: high.into() } };
        view.setFrame(room.map_or(away, NSView::bounds));
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    }

    // The person's hand.

    pub fn focus(&self) {
        if self.is_behind_its_picture() {
            return;
        }
        self.tab_in_front();
        if let Some(view) = self.view()
            && let Some(window) = view.seat().window()
        {
            window.makeFirstResponder(Some(view.seat()));
        }
    }

    pub fn has_keyboard(&self, on: bool) {
        if self.shared.note(|board| std::mem::replace(&mut board.focused, on)) && !on {
            self.tell(News::Focus(false));
        }
    }

    /// The person pressed in it. The window hears nothing of that by itself.
    pub fn pressed(self: &Rc<Self>) {
        if self.hand.acts.get() {
            return;
        }
        self.touched();
        self.behind.set(false);
        self.tell(News::Focus(true));
    }

    fn touched(self: &Rc<Self>) {
        self.used.set(Some(Instant::now()));
        self.load_touched();
        if let Some(inner) = self.up.upgrade()
            && self.lent()
        {
            inner.hold(self, Holder::Person);
        }
        if let Some(inner) = self.up.upgrade() {
            inner.signs_in_there(self, false, true);
            if self.uses() == Profile::Mine {
                inner.looks_in(cookies::LATER);
            }
        }
    }

    /// True when the page is not to have this key.
    pub fn key(self: &Rc<Self>, event: &NSEvent) -> bool {
        let Some(inner) = self.up.upgrade().filter(|_| !self.hand.acts.get()) else { return false };
        let chord = keys::chord(event);
        if let Some(chord) = chord.filter(|chord| (inner.ours)(*chord)) {
            self.tell(News::Chord { key: chord.key, ctrl: chord.ctrl, shift: chord.shift, alt: chord.alt });
            return true;
        }
        if self.last_key.replace(event.timestamp()) != event.timestamp() {
            self.touched();
            return false;
        }
        // The site had no use for it, nor a field in it: then it is what it is in every browser of a Mac.
        use NSEventModifierFlags as Held;
        let held = event.modifierFlags() & (Held::Command | Held::Control | Held::Option | Held::Shift);
        let letter = event.charactersByApplyingModifiers(Held::empty()).map(|l| l.to_string()).unwrap_or_default();
        match (letter.as_str(), event.keyCode()) {
            ("[", _) | (_, 0x7b) if held == Held::Command => self.step(-1),
            ("]", _) | (_, 0x7c) if held == Held::Command => self.step(1),
            // SAFETY: a call that every web view answers, on its own thread.
            ("v", _) if held == Held::Command | Held::Shift => self
                .roused()
                .iter()
                .for_each(|view| unsafe { msg_send![&**view, pasteAsPlainText: None::<&AnyObject>] }),
            _ => return false,
        }
        true
    }

    /// What is marked goes to the clipboard. With nothing marked the engine would empty it.
    pub fn copies(self: &Rc<Self>, does: impl Fn() + 'static) {
        self.evaluate(MARKED, move |may| {
            if may != Value::Bool(false) {
                does();
            }
        });
    }

    // Going places.

    /// It was made before anybody had an address for it.
    pub fn gets(self: &Rc<Self>, address: &str) {
        self.tell(News::Ready);
        self.tab_opens();
        self.go(address);
    }

    pub fn go(self: &Rc<Self>, address: &str) {
        self.asks_to_go.take();
        *self.address.borrow_mut() = Some(address.into());
        self.load(address);
    }

    fn load(self: &Rc<Self>, address: &str) {
        let Some(view) = self.roused() else { return };
        if self.waits_for_keys(address) || self.waits_for_extensions(address) {
            return self.tell(News::Loading);
        }
        if let Some(inner) = self.up.upgrade().filter(|inner| inner.own(address).is_some() != self.own.get()) {
            return inner.elsewhere(self, address.into());
        }
        let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) else {
            return self.trouble("this is not an address");
        };
        self.awaited.set(true);
        self.sends.set(true);
        self.shared.note(|board| board.loading = true);
        // The engine says it only when its program runs.
        self.tell(News::Loading);
        *self.meant.borrow_mut() = address.into();
        match folder(&url) {
            Some(folder) => self.load_file(&view, url, folder),
            None => {
                // SAFETY: a live view on its own thread.
                _ = unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
                self.runs_ahead();
            }
        }
    }

    /// Where the person sent it is shown at once. Where a page sends itself is shown when that is what one sees.
    fn runs_ahead(self: &Rc<Self>) {
        *self.chosen.borrow_mut() = self.view().and_then(|view| view.goes_to());
        self.changed("URL");
    }

    fn is_ahead(&self, next: &str) -> bool {
        self.chosen.borrow().as_ref().is_some_and(|it| same(it, next))
    }

    /// The engine wants to be told what it may read, and shows nothing otherwise. But it holds only whole pages to that.
    fn load_file(self: &Rc<Self>, view: &Sheet, url: Retained<NSURL>, folder: Retained<NSURL>) {
        *self.folder.borrow_mut() = Some(folder.clone());
        self.keeps_beside(view, folder.clone(), move |page, view| {
            // SAFETY: a live view on its own thread.
            unsafe { view.loadFileURL_allowingReadAccessToURL(&url, &folder) };
            page.runs_ahead();
        });
    }

    /// From then on scripts, pictures and styles come only from this folder, as `beside` says. It is looked through away from
    /// the window.
    fn keeps_beside(
        self: &Rc<Self>,
        view: &Sheet,
        folder: Retained<NSURL>,
        then: impl Fn(&Rc<Self>, &Sheet) + 'static,
    ) {
        let Some(inner) = self.up.upgrade() else { return };
        let its = folder.absoluteString().map(|it| it.to_string()).unwrap_or_default();
        let at = folder.path().map(|it| PathBuf::from(it.to_string())).unwrap_or_default();
        let (page, meant, on) = (Rc::downgrade(self), self.meant.borrow().clone(), view.retain());
        let ready = RcBlock::new(move |rules: *mut WKContentRuleList, _: *mut NSError| {
            // It may have been sent somewhere else meanwhile.
            let Some(page) = page.upgrade().filter(|page| *page.meant.borrow() == meant) else { return };
            // It fell asleep over it perhaps, or was put away: then it comes again with a view of its own.
            if !page.view().is_some_and(|view| std::ptr::eq::<NSView>(view.seat(), &***on)) {
                return;
            }
            let goes_on = || {
                let Some(view) = page.roused() else { return };
                // SAFETY: the engine hands over a live list or none, on the main thread.
                unsafe {
                    let Some(rules) = rules.as_ref() else {
                        return page.trouble("it cannot be kept to its own folder");
                    };
                    let hears = view.configuration().userContentController();
                    hears.removeAllContentRuleLists();
                    hears.addContentRuleList(rules);
                }
                then(&page, &view);
            };
            super::safely(goes_on);
        });
        let store = NSURL::fileURLWithPath(&NSString::from_str(&inner.data.join("rules").to_string_lossy()));
        let bound = MainThreadBound::new((store, ready), inner.main);
        std::thread::spawn(move || {
            let rules = super::beside::rules(&at, &its).to_string();
            DispatchQueue::main().exec_async(move || {
                let Some(main) = MainThreadMarker::new() else { return };
                let (store, ready) = bound.get(main);
                // SAFETY: on the main thread, where the answer comes too.
                unsafe {
                    if let Some(store) = WKContentRuleListStore::storeWithURL(Some(store), main) {
                        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                            Some(ns_string!("beside")),
                            Some(&NSString::from_str(&rules)),
                            Some(ready),
                        );
                    }
                }
            });
        });
    }

    /// Where it was sent last.
    pub fn meant(&self) -> String {
        self.meant.borrow().clone()
    }

    pub fn step(self: &Rc<Self>, by: i32) {
        let Some(view) = self.roused() else { return };
        // SAFETY: as above.
        unsafe {
            if by > 0 {
                view.goForward();
            } else if self.failed.get() && view.URL().is_some() {
                // The one before the one that did not come is still there.
                view.reload();
            } else if view.canGoBack() {
                view.goBack();
            } else if let Some(address) = self.goes_older() {
                self.load(&address);
            }
        }
    }

    pub fn reload(self: &Rc<Self>) {
        let Some(view) = self.roused() else { return };
        // An address that was only a file left nothing here that could be loaded again.
        // SAFETY: as above.
        let nothing = self.failed.get() || unsafe { view.URL() }.is_none();
        let again = self.address.borrow().clone().filter(|_| nothing);
        match again {
            Some(address) => self.load(&address),
            // SAFETY: as above.
            None => {
                self.sends.set(true);
                _ = unsafe { view.reload() };
            }
        }
    }

    pub fn afresh(self: &Rc<Self>) {
        // SAFETY: as above.
        let there =
            !self.failed.get() && self.roused().is_some_and(|view| unsafe { view.reloadFromOrigin() }.is_some());
        if !there {
            self.reload();
        }
    }

    /// Ends the program that draws it. The engine says that it is gone, and it loads again.
    pub fn ends(self: &Rc<Self>) {
        let Some(view) = self.roused() else { return };
        if view.respondsToSelector(sel!(_killWebContentProcessAndResetState)) {
            // SAFETY: the view knows it.
            let _: () = unsafe { msg_send![&*view, _killWebContentProcessAndResetState] };
        }
    }

    pub fn was(&self) -> Option<Was> {
        if self.failed.get() || self.sent.get() {
            return None;
        }
        let kept = self.state.borrow().clone();
        kept.or_else(|| self.view()?.state()).map(Was)
    }

    pub fn comes_as(&self, was: Was) {
        *self.state.borrow_mut() = Some(was.0);
    }

    pub fn print(self: &Rc<Self>) {
        let (Some(view), Some(inner)) = (self.roused(), self.up.upgrade()) else { return };
        // SAFETY: as above. The system brings its sheet up over the window and keeps what it needs.
        unsafe {
            let work = view.printOperationWithPrintInfo(&NSPrintInfo::sharedPrintInfo());
            // Without a size of its own nothing would be on the paper.
            if let Some(paper) = work.view() {
                paper.setFrame(view.bounds());
            }
            work.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                &inner.window,
                None,
                None,
                std::ptr::null_mut(),
            );
        }
    }

    pub fn save(self: &Rc<Self>) {
        let (Some(view), Some(ear)) = (self.roused(), self.ear()) else { return };
        // SAFETY: as above.
        let Some(address) = (unsafe { view.URL() }) else { return };
        let page = Rc::downgrade(self);
        let comes = RcBlock::new(move |it: NonNull<WKDownload>| {
            // SAFETY: the engine hands over a live download.
            page.upgrade().iter().for_each(|page| page.comes_down(unsafe { it.as_ref() }, &ear));
        });
        // SAFETY: as above.
        unsafe { view.startDownloadUsingRequest_completionHandler(&NSURLRequest::requestWithURL(&address), &comes) };
    }

    /// A page that is put away has its sound no more, and is silent again when it comes back. One that sleeps when it wakes.
    pub fn silence(&self, on: bool) {
        self.silent.set(on);
        self.if_awake().iter().for_each(|view| self.settles(view));
        self.heard_now();
    }

    fn heard_now(&self) {
        if let Some(plays) = self.view().and_then(|view| view.plays()) {
            self.tell(News::Sound { plays, silent: self.silent.get() });
        }
    }

    /// Opens the line to this site and asks for nothing. False when it cannot.
    pub fn near(&self, site: &str) -> bool {
        let url = NSURL::URLWithString(&NSString::from_str(site));
        let Some((view, url)) = self.if_awake().zip(url) else { return false };
        // Not said in public, so another system may not have it.
        let can = view.respondsToSelector(sel!(_preconnectToServer:));
        if can {
            // SAFETY: the view knows it, and it wants one address.
            let _: () = unsafe { msg_send![&*view, _preconnectToServer: &*url] };
        }
        can
    }

    pub fn stop(&self) {
        self.stopped.set(true);
        // SAFETY: as above.
        self.if_awake().iter().for_each(|view| unsafe { view.stopLoading() });
    }

    pub fn zoom(&self, zoom: f64) {
        self.zoomed(zoom.clamp(0.25, 5.0));
        self.if_awake().iter().for_each(|view| self.settles(view));
    }

    pub fn find(self: &Rc<Self>, words: &str) {
        self.finds(&format!("novaFind.look({})", serde_json::json!(words)));
    }

    pub fn gives(self: &Rc<Self>) {
        let words = self.roused().and_then(|view| view.marked()).filter(|it| !it.trim().is_empty());
        self.tell(News::Gives(words.map_or(Given::Page, Given::Words)));
    }

    /// The picture at this place of the view, as it stands there. Without one it is the whole page.
    pub fn gives_picture(self: &Rc<Self>, at: CGPoint) {
        let Some(view) = self.view() else { return };
        let zoom = view.page_zoom();
        let (page, room) = (Rc::downgrade(self), view.seat().bounds());
        let ask = format!("({})({}, {}, {zoom})", include_str!("picture.js").trim_end(), at.x, at.y);
        self.evaluate(&ask, move |it| {
            let Some(page) = page.upgrade() else { return };
            let number = |n: usize| it[n].as_f64().unwrap_or_default();
            // Only what is in sight of it can be drawn.
            let (left, top) = (number(0).max(0.0), number(1).max(0.0));
            let right = (number(0) + number(2)).min(room.size.width);
            let below = (number(1) + number(3)).min(room.size.height);
            let (Some(inner), true) = (page.up.upgrade(), right - left >= 1.0 && below - top >= 1.0) else {
                return page.tell(News::Gives(Given::Page));
            };
            // SAFETY: made on the main thread.
            let how = unsafe {
                let how = WKSnapshotConfiguration::new(inner.main);
                how.setRect(CGRect::new(CGPoint::new(left, top), CGSize::new(right - left, below - top)));
                how
            };
            let to = Rc::downgrade(&page);
            page.shot(NSBitmapImageFileType::PNG, Some(&how), move |bytes| {
                if let Some(page) = to.upgrade() {
                    page.tell(News::Gives(bytes.map_or(Given::Page, Given::Picture)));
                }
            });
        });
    }

    pub fn find_next(self: &Rc<Self>, back: bool) {
        self.finds(&format!("novaFind.next({back})"));
    }

    fn finds(self: &Rc<Self>, what: &str) {
        let (up, id) = (self.up.now(), self.id);
        self.evaluate(
            &format!("({}, {what})", include_str!("find.js").trim_end().trim_end_matches(';')),
            move |found| {
                let number = |n: usize| found[n].as_u64().unwrap_or_default() as u32;
                if let Some(inner) = up.upgrade() {
                    inner.tell(id, News::Found { at: number(0), of: number(1) });
                }
            },
        );
    }

    /// Asks the page from Nova's own corner. Null when it cannot answer.
    pub fn evaluate(self: &Rc<Self>, ask: &str, done: impl Fn(Value) + 'static) {
        let (Some(view), Some(inner)) = (self.roused(), self.up.upgrade()) else { return };
        let (ask, answer) = (NSString::from_str(&format!("JSON.stringify({ask})")), answers(done));
        // SAFETY: a live view on its own thread; the answer comes there too.
        unsafe {
            view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&ask, None, &inner.world, Some(&answer));
        }
    }

    /// In the page around the frame of a small page.
    pub fn runs_around(self: &Rc<Self>, does: &str) {
        self.evaluate(does, |_| {});
    }

    /// The same, and it answers so many milliseconds later. Nova may be about to have it sleep, so it does not wake for that.
    pub fn says_after(&self, view: &Sheet, wait: u32, ask: &str, done: impl Fn(Value) + 'static) {
        let Some(inner) = self.up.upgrade() else { return };
        let ask = format!("await new Promise((done) => setTimeout(done, {wait})); return JSON.stringify({ask})");
        let (ask, answer) = (NSString::from_str(&ask), answers(done));
        // SAFETY: as above.
        unsafe {
            view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &ask,
                None,
                None,
                &inner.world,
                Some(&answer),
            );
        }
    }

    // Pictures.

    pub fn picture(self: &Rc<Self>, done: Box<dyn FnOnce(Option<String>)>) {
        self.shot(NSBitmapImageFileType::PNG, None, move |bytes| {
            done(bytes.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)));
        });
    }

    pub fn still(self: &Rc<Self>, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        self.shot(NSBitmapImageFileType::JPEG, None, done);
    }

    /// What it drew last is what one saw, and costs no new picture.
    pub fn last_look(self: &Rc<Self>, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let Some(inner) = self.up.upgrade() else { return done(None) };
        // SAFETY: made on the main thread.
        let how = unsafe {
            let how = WKSnapshotConfiguration::new(inner.main);
            how.setAfterScreenUpdates(false);
            how
        };
        // Its width is said in points, and the picture has the dots of the screen.
        let scale = inner.window.backingScaleFactor();
        let by = self.sat.get().map_or(1.0, |(wide, high)| crate::rests::fits(wide * scale, high * scale));
        if let Some((wide, _)) = self.sat.get().filter(|_| by < 1.0) {
            // SAFETY: as above.
            unsafe { how.setSnapshotWidth(Some(&NSNumber::new_f64(wide * by))) };
        }
        // For Nova it sleeps on.
        let (Some(view), Some((width, height))) = (self.resumed(), self.sat.get()) else {
            return self.shot_of(self.resumed(), NSBitmapImageFileType::JPEG, Some(&how), done);
        };
        view.setFrame(CGRect { origin: CGPoint::ZERO, size: CGSize { width, height } });
        let (page, done) = (self.same_profile(), Cell::new(Some(done)));
        self.says_after(&view, LAYS_OUT, "0", move |_| {
            if let (Some(page), Some(done)) = (page(), done.take()) {
                page.shot_of(page.resumed(), NSBitmapImageFileType::JPEG, Some(&how), done);
            }
        });
    }

    pub fn glance(self: &Rc<Self>, wide: u32, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let Some(inner) = self.up.upgrade() else { return done(None) };
        // SAFETY: made on the main thread. What it drew last is good enough and costs no new picture.
        let how = unsafe {
            let how = WKSnapshotConfiguration::new(inner.main);
            how.setSnapshotWidth(Some(&NSNumber::new_f64(wide.into())));
            how.setAfterScreenUpdates(false);
            how
        };
        self.shot(NSBitmapImageFileType::JPEG, Some(&how), done);
    }

    /// `how`: a part of it, or smaller.
    pub fn shot(
        self: &Rc<Self>,
        kind: NSBitmapImageFileType,
        how: Option<&WKSnapshotConfiguration>,
        done: impl FnOnce(Option<Vec<u8>>) + 'static,
    ) {
        self.shot_of(self.roused(), kind, how, done);
    }

    fn shot_of(
        &self,
        view: Option<Retained<Sheet>>,
        kind: NSBitmapImageFileType,
        how: Option<&WKSnapshotConfiguration>,
        done: impl FnOnce(Option<Vec<u8>>) + 'static,
    ) {
        let Some(view) = view else { return done(None) };
        let done = Cell::new(Some(done));
        let answer = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: the engine hands over a live picture or nothing.
            let bytes = unsafe { image.as_ref() }.and_then(|image| icon::as_file(image, kind));
            if let Some(done) = done.take() {
                super::safely(|| done(bytes));
            }
        });
        // SAFETY: a live view on its own thread; the answer comes there too.
        unsafe { view.takeSnapshotWithConfiguration_completionHandler(how, &answer) };
    }

    // What the engine tells.

    pub fn changed(self: &Rc<Self>, what: &str) {
        let Some(view) = self.view() else { return };
        match what {
            "title" => self.is_called(view.title()),
            "URL" if !self.failed.get() => {
                let Some(next) = view.goes_to() else { return };
                let there = view.shows();
                if there.as_ref() == Some(&next) || there.is_none() && self.is_ahead(&next) {
                    self.is_at(next);
                } else if self.is_ahead(&next) {
                    // Only the line for the address runs ahead. Whatever is decided by it goes by the page that is there.
                    let told = self.shared.board().clean(&next);
                    self.tell(News::Address(told));
                }
            }
            "canGoBack" | "canGoForward" => self.can_go(&view),
            "fullscreenState" => {
                self.sit();
                self.says_whose();
            }
            HEARD => self.heard_now(),
            _ => {}
        }
    }

    fn can_go(&self, view: &Still) {
        let [back, forward] = view.can_go();
        let back = back || self.failed.get() && view.goes_to().is_some();
        self.tell(News::CanGo { back: back || !self.older.borrow().is_empty(), forward });
    }

    pub fn begins(self: &Rc<Self>) {
        let failed = self.failed.replace(false);
        self.awaited.set(true);
        self.stopped.set(false);
        self.up.upgrade().iter().for_each(|inner| inner.stop_timer(self.id, Timer::Cancelled));
        self.starts_to_load();
        let (next, there) = self.view().map(|view| (view.goes_to(), view.shows())).unwrap_or_default();
        let ahead = next.is_some_and(|next| self.is_ahead(&next));
        self.ours.set(self.sends.take() || ahead && self.ours.get());
        if ahead {
            self.changed("URL");
        } else if let Some(there) = there.filter(|_| failed || self.chosen.borrow().is_some()) {
            // What did not come is not in front any more, and what was typed is not on its way: the page sent itself on.
            self.is_at(there);
        }
        if failed {
            self.changed("canGoBack");
        }
    }

    pub fn is_awaited(&self) -> bool {
        self.awaited.get()
    }

    /// An agent need not wait for the rest.
    pub fn has_words(self: &Rc<Self>) {
        if !self.awaited.get() {
            self.shared.note(|board| board.loading = false);
            // The engine brings the page itself back to its place, and no column of it.
            self.has_first_words();
        }
    }

    pub fn new_document(self: &Rc<Self>) {
        self.awaited.set(false);
        self.ours.set(false);
        self.chosen.take();
        self.no_places();
        self.shared.note(Board::next_document);
        let address = self.view().and_then(|view| view.goes_to());
        if let Some(address) = address.filter(|it| *it != self.shared.board().address) {
            self.is_at(address);
        }
        self.no_form();
        self.up.upgrade().iter().for_each(|inner| inner.at_the_door(self));
        self.typed.set((false, self.typed.get().0 && self.sent.get()));
        self.begins_anew(self.sent.get());
        self.has_document();
        self.hand.docs.borrow_mut().clear();
        self.promised_nothing();
        // What was there before stays until the page draws, so nothing flashes. From here on a site that says nothing
        // about its background gets the white it counts on.
        self.view().iter().for_each(|view| view.has_white(true));
    }

    pub fn loaded(self: &Rc<Self>, why: Option<&NSError>) {
        if self.moving.get() {
            return;
        }
        // A film or a sound is there, and what plays it reads the rest by itself: the engine calls that a failure too.
        let Some(why) = why.filter(|why| !is_from_the_engine(why, 204)) else {
            self.shared.note(|board| board.loading = false);
            self.stays();
            self.waits_for_site();
            self.tell(News::Loaded { ok: true });
            return self.look_for_icon();
        };
        let Some(view) = self.view() else { return };
        if harmless(why) {
            // Something else loads instead, or it became a download.
            if !view.loads() {
                let cancelled = !is_from_the_engine(why, 102) && self.awaited.get() && !self.stopped.get();
                if let Some(inner) = self.up.upgrade().filter(|_| cancelled) {
                    // Another one can begin right after it.
                    return inner.timer(self.id, Timer::Cancelled, NOTHING_COMES);
                }
                self.chosen.take();
                self.shared.note(|board| board.loading = false);
                self.tell(News::Loaded { ok: false });
            }
            return;
        }
        // The engine goes back to the address before; the person means the one that did not come.
        self.failed.set(true);
        self.chosen.take();
        self.is_at(self.meant.borrow().clone());
        self.can_go(&view);
        self.trouble(trouble(why));
        if (-1204..=-1201).contains(&why.code()) && self.showed.borrow().is_some() {
            self.tell(News::Unproven);
        }
    }

    /// It was given up on the way, not by the person, and nothing came in its place. Who sent it there or has nothing before
    /// them is told so. A site that thinks again keeps its page, as in every browser.
    pub fn did_not_come(self: &Rc<Self>) {
        let Some(view) = self.view().filter(|view| self.awaited.get() && !view.loads()) else { return };
        self.load_cancelled(&self.meant.borrow());
        if !self.ours.take() && view.shows().is_some_and(|it| it != "about:blank") {
            return self.stays_here();
        }
        self.awaited.set(false);
        self.failed.set(true);
        self.chosen.take();
        self.is_at(self.meant.borrow().clone());
        self.can_go(&view);
        self.shared.note(|board| {
            board.loading = false;
            board.trouble = Some("it was cancelled on the way".into());
        });
        self.tell(News::Loaded { ok: false });
        self.tell(News::Failed("This page did not come.".into()));
    }

    /// The person would rather not leave.
    pub fn stays_here(self: &Rc<Self>) {
        self.awaited.set(false);
        self.chosen.take();
        if let Some(there) = self.view().and_then(|view| view.shows()) {
            self.is_at(there);
        }
        self.shared.note(|board| board.loading = false);
        self.tell(News::Loaded { ok: false });
    }

    fn trouble(&self, why: &str) {
        self.failed.set(true);
        self.shared.note(|board| {
            board.loading = false;
            board.trouble = Some(why.into());
        });
        self.tell(News::Loaded { ok: false });
        self.tell(News::Failed(format!("The page could not be loaded: {why}.")));
    }

    /// Asks for its icon again where there is a page to ask.
    pub fn icon_changes(self: &Rc<Self>) {
        self.icon.take();
        if self.view().is_some() && self.asleep.get().is_none() {
            self.look_for_icon();
        }
    }

    pub fn look_for_icon(self: &Rc<Self>) {
        let (Some(inner), at) = (self.up.upgrade(), self.address.borrow().clone().unwrap_or_default()) else { return };
        // Nothing goes out for a page that has no way out.
        if crate::shut::is_shut(&at) {
            return self.tell(News::Icon(None));
        }
        let (weak, document, side) = (Rc::downgrade(self), self.shared.board().document, inner.icons.get());
        self.evaluate(&crate::icon::wanted(side), move |all| {
            let Some((page, inner)) = weak.upgrade().and_then(|page| page.up.upgrade().map(|inner| (page, inner)))
            else {
                return;
            };
            let all: Vec<_> =
                all.as_array().into_iter().flatten().filter_map(|it| Some(it.as_str()?.to_owned())).collect();
            // It may be somewhere else by now, or these were asked for already.
            let its = Some((document, all.clone()));
            if page.shared.board().document != document || *page.icon.borrow() == its {
                return;
            }
            page.icon.replace(its.clone());
            let weak = weak.clone();
            let done = Box::new(move |png| {
                if let Some(page) = weak.upgrade().filter(|page| *page.icon.borrow() == its) {
                    page.tell(News::Icon(png));
                }
            });
            icon::fetch(&inner.nobody, icon::Search { page: at.clone(), all, side, done });
        });
    }

    /// A file that lies where the one lies that the person sent it to. Nothing else of this computer is a page's to see.
    fn beside(&self, url: &NSURL) -> bool {
        let path = |url: &NSURL| url.path().map(|path| PathBuf::from(path.to_string()));
        let at = self.folder.borrow().as_deref().and_then(path);
        url.isFileURL() && path(url).zip(at).is_some_and(|(it, at)| lies_in(&it, &at))
    }

    fn tab_front(to: &WKNavigationAction) -> Option<bool> {
        // SAFETY: WebKit supplies the action for the duration of the navigation callback.
        let (kind, download, held, button) =
            unsafe { (to.navigationType(), to.shouldPerformDownload(), to.modifierFlags(), to.buttonNumber()) };
        // WebKit reports a mask here. Left is 1 and middle is 4, unlike AppKit's button numbers.
        let tab = kind == WKNavigationType::LinkActivated
            && !download
            && !held.contains(NSEventModifierFlags::Control)
            && (button == 1 && held.contains(NSEventModifierFlags::Command) || button == 4);
        tab.then_some(held.contains(NSEventModifierFlags::Shift))
    }

    pub fn goes(&self, to: &WKNavigationAction, how: &WKWebpagePreferences) -> WKNavigationActionPolicy {
        // SAFETY: the engine passes a live object.
        let url = unsafe { to.request().URL() };
        let Some(url) = url else { return WKNavigationActionPolicy::Cancel };
        let scheme = url.scheme().map(|s| s.to_string().to_ascii_lowercase()).unwrap_or_default();
        let far = scheme == far_page::SCHEME
            && self.far_goes(to, &url.absoluteString().map(|it| it.to_string()).unwrap_or_default());
        if ["http", "https", "about", "blob", "data", SCHEME].contains(&scheme.as_str()) || self.beside(&url) || far {
            // SAFETY: as above. Without a frame it is for a new window.
            let whole = unsafe { to.targetFrame().map(|frame| frame.isMainFrame()) };
            let address = url.absoluteString().map(|address| address.to_string()).unwrap_or_default();
            // SAFETY: as above.
            let how_sent = unsafe { to.request().HTTPMethod() };
            let posts = how_sent.is_some_and(|how| !how.to_string().eq_ignore_ascii_case("GET"));
            let may = match whole {
                Some(true) => self.may_go(&address, posts),
                Some(false) => self.may_hold(&address),
                None => true,
            };
            if !may {
                self.shared.board().log.blocks(&address, "Nova keeps the person's sign-ins from agents");
            }
            if !may || Self::tab_front(to).is_some_and(|front| self.link(&address, front)) {
                return WKNavigationActionPolicy::Cancel;
            }
            // Its files come only to a page that Nova sent there.
            if far && whole.is_none() {
                self.link(&address, true);
                return WKNavigationActionPolicy::Cancel;
            }
            self.far.goes_to(whole == Some(true), (far && Self::far_loads(to, &address)).then(|| address.clone()));
            if whole == Some(true) {
                // From a page of an extension to a site, for that is another kind of page.
                if let Some(inner) = self.up.upgrade().filter(|_| self.own.get() && scheme.starts_with("http")) {
                    inner.jobs.push(Job::Elsewhere { page: self.id, address });
                    return WKNavigationActionPolicy::Cancel;
                }
                self.keeps_out(&address, how);
                *self.meant.borrow_mut() = address;
                self.sent.set(posts);
            }
            // SAFETY: as above.
            let keeps = unsafe { to.shouldPerformDownload() };
            return if keeps { WKNavigationActionPolicy::Download } else { WKNavigationActionPolicy::Allow };
        }
        // Mail, calls and other programs of this computer are the person's to start, by a press, and one press starts one.
        // A link that a script of the page presses looks the same to the engine.
        let just = self.used.get().is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        if just && self.profile == Profile::Mine && self.before_the_person() {
            self.used.set(None);
            self.starts(origin(to), url.absoluteString().map(|it| it.to_string()).unwrap_or_default());
        }
        WKNavigationActionPolicy::Cancel
    }

    /// Nothing is asked for here before `may_go` has spoken, not even where a site leads on.
    pub fn watches(&self) {}

    pub fn opens(&self, how: &WKWebViewConfiguration, to: &WKNavigationAction) -> Option<Retained<WKWebView>> {
        // Nobody sits there who asked for a window.
        let inner = self.up.upgrade().filter(|_| !self.shared.board().only_reads())?;
        // SAFETY: the engine passes a live object.
        let address = unsafe { to.request().URL() }.and_then(|url| url.absoluteString());
        let address = address.map(|a| a.to_string()).unwrap_or_default();
        let tab = Self::tab_front(to);
        let tab = if self.behind.take() { Some(false) } else { tab };
        if far_page::is(&address) || tab.is_some_and(|front| self.link(&address, front)) {
            return None;
        }
        if self.own.get() {
            inner.another(self, &address, false);
            return None;
        }
        let new = inner.window_of(self);
        let view = new.start(how, &inner);
        new.tab_opens();
        self.opened(&new, address, tab == Some(false));
        Some(Retained::into_super(view))
    }
}

/// Who wants it, a frame of the page too.
fn origin(to: &WKNavigationAction) -> String {
    // SAFETY: a live object of the engine's, which has no frame for what no page asked for.
    unsafe {
        let from: Option<Retained<WKFrameInfo>> = msg_send![to, sourceFrame];
        from.and_then(|from| named(&from.securityOrigin())).unwrap_or_default()
    }
}

/// As the person reads it.
pub fn named(who: &WKSecurityOrigin) -> Option<String> {
    // SAFETY: a live object of the engine's.
    unsafe {
        let door = Some(who.port()).filter(|door| *door > 0).map_or_else(String::new, |door| format!(":{door}"));
        origin_of(&format!("{}://{}{door}", who.protocol(), who.host()))
    }
}

/// What the system would open it with.
pub fn program_for(address: &str) -> Option<String> {
    let url = NSURL::URLWithString(&NSString::from_str(address))?;
    let program = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url)?;
    Some(PathBuf::from(program.path()?.to_string()).file_stem()?.to_string_lossy().into_owned())
}

pub fn start(address: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// A page that was closed, in the engine's own words. In memory only.
pub struct Was(Retained<AnyObject>);

pub fn cancel((it, _, file): File, _: PathBuf) {
    // What came so far lies there already.
    let gone = RcBlock::new(move |_: *mut NSData| _ = std::fs::remove_file(&file));
    // SAFETY: a live object on its own thread, where the answer comes too.
    unsafe { it.cancel(Some(&gone)) };
}

fn script(source: &str, whole: bool, world: &WKContentWorld, main: MainThreadMarker) -> Retained<WKUserScript> {
    // SAFETY: made on the main thread.
    unsafe {
        WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(main),
            &NSString::from_str(source),
            WKUserScriptInjectionTime::AtDocumentStart,
            whole,
            world,
        )
    }
}

/// What a page said, for the one who asked.
fn answers(done: impl Fn(Value) + 'static) -> RcBlock<dyn Fn(*mut AnyObject, *mut NSError)> {
    RcBlock::new(move |found: *mut AnyObject, _: *mut NSError| {
        // SAFETY: the engine hands over a live object or nothing.
        let found = unsafe { found.as_ref() }.and_then(|f| f.downcast_ref::<NSString>()).map(|f| f.to_string());
        // Behind this stands the engine's own program, which cannot take anything thrown at it.
        super::safely(|| done(found.and_then(|found| serde_json::from_str(&found).ok()).unwrap_or_default()));
    })
}

/// Not a failure: the load made way for another one, or for a download.
fn harmless(why: &NSError) -> bool {
    (why.domain().to_string() == "NSURLErrorDomain" && why.code() == -999) || is_from_the_engine(why, 102)
}

pub fn is_from_the_engine(why: &NSError, code: isize) -> bool {
    why.domain().to_string() == "WebKitErrorDomain" && why.code() == code
}

pub fn trouble(why: &NSError) -> &'static str {
    match why.code() {
        -1003 | -1006 => "there is no site by that name",
        -1004 => "the site does not answer",
        -1001 => "it took too long",
        -1009 => "this computer is offline",
        -1005 => "the connection broke",
        -1206..=-1200 => "the site cannot prove who it is",
        -1022 => "this Mac lets Nova open only safe addresses, with https",
        _ => "something went wrong on the way",
    }
}

#[test]
fn https_of_an_address_is_the_same_place_and_another_site_is_not() {
    assert!(same("http://shop.example/a", "https://shop.example/a"));
    assert!(same("about:blank", "about:blank"));
    assert!(!same("http://shop.example/a", "https://shop.example/b"));
    assert!(!same("file:///a", "about:blank"));
}
