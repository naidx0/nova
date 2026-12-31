//! The two objects that the system talks to: the page's view, which feels the person's hand first, and the one that hears
//! what the engine says.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSEvent, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSPasteboard,
    NSPasteboardTypeString, NSTrackingArea, NSUserInterfaceItemIdentification, NSWindow, NSWindowStyleMask,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::*;
use objc2_web_kit::*;

use super::asks::{Credential, Waits};
use super::both::Page;
use super::extensions::{Window, window_of};
use super::files::is_file;
use super::pane::Tracking;
use crate::Download;

define_class!(
    /// A page. A press in it takes it from an agent, and a chord of Nova's own never reaches it.
    // SAFETY: a view may be subclassed; it is made and used on the main thread and has no `Drop`.
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPage"]
    #[ivars = Tracking]
    pub struct Sheet;

    impl Sheet {
        #[unsafe(method(addTrackingArea:))]
        fn add_area(&self, area: &NSTrackingArea) {
            let filtered = self.ivars().add(area, self.mtm());
            let area = filtered.as_deref().unwrap_or(area);
            // SAFETY: this is the area AppKit will receive back on removal.
            unsafe { msg_send![super(self), addTrackingArea: area] }
        }

        #[unsafe(method(removeTrackingArea:))]
        fn remove_area(&self, area: &NSTrackingArea) {
            let filtered = self.ivars().remove(area);
            let area = filtered.as_ref().map_or(area, |pair| &*pair.0);
            // SAFETY: the observer stays alive until its area is removed.
            unsafe { msg_send![super(self), removeTrackingArea: area] }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.pressed();
            // SAFETY: what the view would have got without us, here and below.
            unsafe { msg_send![super(self), mouseDown: event] }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.pressed();
            // SAFETY: as above.
            unsafe { msg_send![super(self), rightMouseDown: event] }
        }

        /// The engine would look for marked words in another program and in its own way. Here they are Nova's to look for.
        #[unsafe(method(willOpenMenu:withEvent:))]
        fn menu_opens(&self, menu: &NSMenu, event: &NSEvent) {
            // SAFETY: as above.
            unsafe { msg_send![super(self), willOpenMenu: menu, withEvent: event] }
            let named = |name: &str| {
                let name = NSString::from_str(name);
                menu.itemArray().iter().find(|it| it.identifier().is_some_and(|its| *its == *name))
            };
            let looks = named("WKMenuItemIdentifierSearchWeb");
            if let Some(item) = &looks {
                item.setTitle(&NSString::from_str(crate::LOOKS));
                // SAFETY: the menu is gone before this view is.
                unsafe {
                    item.setTarget(Some(self));
                    item.setAction(Some(sel!(looksFor:)));
                }
            }
            // The engine knows only windows, and Nova has tabs. As in other browsers one stays where one is.
            for (name, says) in [
                ("WKMenuItemIdentifierOpenLinkInNewWindow", "Open Link in New Tab"),
                ("WKMenuItemIdentifierOpenImageInNewWindow", "Open Image in New Tab"),
            ] {
                let Some(item) = named(name) else { continue };
                item.setTitle(&NSString::from_str(says));
                // SAFETY: as above.
                unsafe {
                    self.ivars().opens.replace(item.target().zip(item.action()));
                    item.setTarget(Some(self));
                    item.setAction(Some(sel!(opensBehind:)));
                }
            }
            // First of all, and only one: what the press was on.
            let (words, does) = if looks.is_some() {
                ("Give these words to an agent", sel!(givesWords:))
            } else if named("WKMenuItemIdentifierCopyImage").is_some() {
                self.ivars().at.set(self.convertPoint_fromView(event.locationInWindow(), None));
                ("Give this picture to an agent", sel!(givesPicture:))
            } else {
                ("Give this page to an agent", sel!(givesPage:))
            };
            // SAFETY: as above, and this view knows all three.
            let gives = unsafe {
                let (words, none) = (NSString::from_str(words), NSString::new());
                let it = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(self.mtm()), &words, Some(does), &none);
                it.setTarget(Some(self));
                it
            };
            menu.insertItem_atIndex(&gives, 0);
            menu.insertItem_atIndex(&NSMenuItem::separatorItem(self.mtm()), 1);
        }

        #[unsafe(method(looksFor:))]
        fn looks_for(&self, _: Option<&AnyObject>) {
            if let (Some(words), Some(page)) = (self.marked(), self.page()) {
                page.tell(crate::News::Looks(words));
            }
        }

        #[unsafe(method(opensBehind:))]
        fn opens_behind(&self, item: Option<&AnyObject>) {
            let Some((to, does)) = self.ivars().opens.take() else { return };
            hears(self.page(), |page| page.behind.set(true));
            // SAFETY: the engine's own answer to this line, with the line.
            unsafe { NSApplication::sharedApplication(self.mtm()).sendAction_to_from(does, Some(&to), item) };
        }

        #[unsafe(method(givesWords:))]
        fn gives_words(&self, _: Option<&AnyObject>) {
            hears(self.page(), |page| page.gives());
        }

        #[unsafe(method(givesPicture:))]
        fn gives_picture(&self, _: Option<&AnyObject>) {
            hears(self.page(), |page| page.gives_picture(self.ivars().at.get()));
        }

        #[unsafe(method(givesPage:))]
        fn gives_page(&self, _: Option<&AnyObject>) {
            hears(self.page(), |page| page.tell(crate::News::Gives(crate::Given::Page)));
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            self.pressed();
            // The buttons on the side.
            match (self.page(), event.buttonNumber()) {
                (Some(page), 3) => page.step(-1),
                (Some(page), 4) => page.step(1),
                // SAFETY: as above.
                _ => unsafe { msg_send![super(self), otherMouseDown: event] },
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            self.page().iter().filter(|page| !page.hand.acts.get()).for_each(|page| page.shared.rolls());
            // SAFETY: as above.
            unsafe { msg_send![super(self), scrollWheel: event] }
        }

        #[unsafe(method(copy:))]
        fn copies(&self, by: Option<&AnyObject>) {
            // The keys and the menu both end here.
            let (Some(page), view, by) = (self.page(), self.retain(), by.map(Message::retain)) else { return };
            // SAFETY: as above.
            page.copies(move || unsafe { msg_send![super(&*view), copy: by.as_deref()] });
        }

        /// Everything with the command key or Ctrl comes here before the menu and the page get it.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            // SAFETY: as above.
            self.page().is_some_and(|page| page.key(event)) || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            // Either Control key or either Command key can start a tab walk.
            if matches!(event.keyCode(), 54 | 55 | 59 | 62)
                && !event.modifierFlags().intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Command)
                && let Some(page) = self.page()
            {
                page.tell(crate::News::Chord { key: 0x11, ctrl: false, shift: false, alt: false });
            }
            // SAFETY: pass the original modifier change through to WebKit.
            unsafe { msg_send![super(self), flagsChanged: event] }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.page().is_some_and(|page| page.key(event)) {
                // SAFETY: as above.
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn gets_keyboard(&self) -> bool {
            // SAFETY: as above.
            let got: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            hears(self.page(), |page| page.has_keyboard(got));
            got
        }

        #[unsafe(method(resignFirstResponder))]
        fn loses_keyboard(&self) -> bool {
            // SAFETY: as above.
            let lost: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            hears(self.page(), |page| page.has_keyboard(!lost));
            lost
        }
    }
);

impl Ear {
    /// What an extension wants of the page, which wakes for it.
    fn does(&self, done: &DynBlock<dyn Fn(*mut NSError)>, what: impl FnOnce(&Sheet)) {
        hears(self.page(), |page| _ = page.roused().map(|view| what(&view)));
        done.call((std::ptr::null_mut(),));
    }
}

impl Sheet {
    pub fn new(page: &Rc<Page>, room: CGRect, how: &WKWebViewConfiguration, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Tracking::new(page));
        // SAFETY: the way a page is made, on the main thread.
        unsafe { msg_send![super(this), initWithFrame: room, configuration: how] }
    }

    pub fn page(&self) -> Option<Rc<Page>> {
        self.ivars().page.upgrade()
    }

    /// The words that are marked in it. Whatever frame or field they are in, the engine gives them to a board. This one is
    /// nobody else's.
    pub fn marked(&self) -> Option<String> {
        let board = NSPasteboard::pasteboardWithUniqueName();
        // SAFETY: a name the system has, and a call that every web view answers.
        let words = unsafe {
            // It answers to the old name of plain text alone.
            let text = NSString::from_str("NSStringPboardType");
            let _: bool = msg_send![self, writeSelectionToPasteboard: &*board, types: &*NSArray::from_slice(&[&*text])];
            board.stringForType(NSPasteboardTypeString)
        };
        // SAFETY: nobody has it any more.
        let _: () = unsafe { msg_send![&*board, releaseGlobally] };
        words.map(|it| it.to_string())
    }

    fn pressed(&self) {
        hears(self.page(), |page| page.pressed());
    }
}

define_class!(
    /// Where an agent's page lies that nobody looks at, far from every screen. The engine passes the pointer on and lets
    /// a page have the keyboard only in a window that is in use, and this one says it is.
    // SAFETY: a window may be subclassed; it is made and used on the main thread and has no `Drop`.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPageAway"]
    pub struct Away;

    impl Away {
        #[unsafe(method(isKeyWindow))]
        fn is_key(&self) -> bool {
            true
        }

        #[unsafe(method(isMainWindow))]
        fn is_main(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeKeyWindow))]
        fn can_be_key(&self) -> bool {
            false
        }
    }
);

impl Away {
    pub fn new(room: CGRect, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: the way a window is made, on the main thread; we alone keep it.
        unsafe {
            let this: Retained<Self> = msg_send![
                super(this),
                initWithContentRect: room,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ];
            this.setReleasedWhenClosed(false);
            this.setExcludedFromWindowsMenu(true);
            // Nobody sees it, so nothing of it is worth a picture of the whole screen.
            this.setIgnoresMouseEvents(true);
            this
        }
    }
}

/// What of a page is heard as soon as it changes.
pub const WATCHED: [&str; 5] = ["title", "URL", "canGoBack", "canGoForward", "fullscreenState"];
/// The engine's own browser has these two; a system that has them no more shows no sign of sound.
pub const HEARD: &str = "_isPlayingAudio";

/// What of it is watched here.
pub fn watched(view: &WKWebView) -> impl Iterator<Item = &'static str> {
    WATCHED.into_iter().chain(view.respondsToSelector(sel!(_isPlayingAudio)).then_some(HEARD))
}

define_class!(
    // SAFETY: a plain object without `Drop`, made and used on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPageEar"]
    #[ivars = Weak<Page>]
    pub struct Ear;

    unsafe impl NSObjectProtocol for Ear {}

    impl Ear {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(&self, what: Option<&NSString>, _: Option<&AnyObject>, _: Option<&NSDictionary>, _: *mut c_void) {
            hears(self.page(), |page| what.iter().for_each(|what| page.changed(&what.to_string())));
        }

        /// A picture or what a link leads to, kept by the menu. The engine asks for this by name, and without it throws the
        /// file away.
        #[unsafe(method(_webView:contextMenuDidCreateDownload:))]
        fn kept(&self, _: &WKWebView, it: &WKDownload) {
            hears(self.page(), |page| page.comes_down(it, self));
        }
    }

    /// The engine asks for these by name. They stand in none of the protocols that it shows, and there the binding would not
    /// begin in a debug build.
    impl Ear {
        #[unsafe(method(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn wants_place(
            &self,
            _: &WKWebView,
            from: &WKSecurityOrigin,
            _: &WKFrameInfo,
            say: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            match self.page() {
                Some(page) => page.wants_place(from, say),
                None => say.call((WKPermissionDecision::Deny,)),
            }
        }

        /// It counts from what the person does there, about three seconds.
        #[unsafe(method(_webViewWebProcessDidBecomeUnresponsive:))]
        fn hangs(&self, _: &WKWebView) {
            hears(self.page(), |page| page.hangs(true));
        }

        #[unsafe(method(_webViewWebProcessDidBecomeResponsive:))]
        fn answers(&self, _: &WKWebView) {
            hears(self.page(), |page| page.hangs(false));
        }
    }

    /// What the page asks the web for, see `log.rs`.
    impl Ear {
        #[unsafe(method(webView:resourceLoad:didSendRequest:))]
        fn load_sends(&self, _: &WKWebView, it: &AnyObject, to: &NSURLRequest) {
            hears(self.page(), |page| page.load_sends(it, to));
        }

        #[unsafe(method(webView:resourceLoad:didPerformHTTPRedirection:newRequest:))]
        fn load_moves(&self, _: &WKWebView, it: &AnyObject, _: &NSURLResponse, to: &NSURLRequest) {
            hears(self.page(), |page| page.load_moves(it, to));
        }

        #[unsafe(method(webView:resourceLoad:didReceiveResponse:))]
        fn load_answers(&self, _: &WKWebView, it: &AnyObject, with: &NSURLResponse) {
            hears(self.page(), |page| page.load_answers(it, with));
        }

        #[unsafe(method(webView:resourceLoad:didCompleteWithError:response:))]
        fn load_ends(&self, _: &WKWebView, it: &AnyObject, why: Option<&NSError>, _: Option<&NSURLResponse>) {
            hears(self.page(), |page| page.load_ends(it, why));
        }
    }

    unsafe impl WKNavigationDelegate for Ear {
        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn begins(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            hears(self.page(), |page| page.begins());
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn draws(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            hears(self.page(), |page| page.new_document());
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn there(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            hears(self.page(), |page| page.loaded(None));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn never_came(&self, _: &WKWebView, _: Option<&WKNavigation>, why: &NSError) {
            hears(self.page(), |page| page.loaded(Some(why)));
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn broke_off(&self, _: &WKWebView, _: Option<&WKNavigation>, why: &NSError) {
            hears(self.page(), |page| page.loaded(Some(why)));
        }

        #[unsafe(method(webView:decidePolicyForNavigationAction:preferences:decisionHandler:))]
        fn may_go(
            &self,
            _: &WKWebView,
            to: &WKNavigationAction,
            how: &WKWebpagePreferences,
            say: &DynBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>,
        ) {
            let goes = self.page().and_then(|page| super::safely(|| page.goes(to, how)));
            say.call((goes.unwrap_or(WKNavigationActionPolicy::Cancel), NonNull::from(how)));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn may_show(&self, _: &WKWebView, it: &WKNavigationResponse, say: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            say.call((if is_file(it) { WKNavigationResponsePolicy::Download } else { WKNavigationResponsePolicy::Allow },));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn asked_for_file(&self, _: &WKWebView, _: &WKNavigationAction, it: &WKDownload) {
            hears(self.page(), |page| page.comes_down(it, self));
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn got_file(&self, _: &WKWebView, _: &WKNavigationResponse, it: &WKDownload) {
            hears(self.page(), |page| page.comes_down(it, self));
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn who(&self, _: &WKWebView, to: &NSURLAuthenticationChallenge, say: &Credential) {
            match self.page() {
                Some(page) => page.wants_name(to, say),
                None => say.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, std::ptr::null_mut())),
            }
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn died(&self, _: &WKWebView) {
            hears(self.page(), |page| page.died());
        }
    }

    unsafe impl WKDownloadDelegate for Ear {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn goes_where(&self, it: &WKDownload, from: &NSURLResponse, name: &NSString, say: &DynBlock<dyn Fn(*mut NSURL)>) {
            match self.page() {
                Some(page) => page.goes_where(it, from, name, say),
                None => say.call((std::ptr::null_mut(),)),
            }
        }

        #[unsafe(method(downloadDidFinish:))]
        fn came(&self, it: &WKDownload) {
            hears(self.page(), |page| page.came_down(|(_, (one, ..))| **one == *it, Download::Done));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn stopped(&self, it: &WKDownload, _: &NSError, rest: Option<&NSData>) {
            hears(self.page(), |page| page.keeps_half(it, rest));
            hears(self.page(), |page| page.came_down(|(_, (one, ..))| **one == *it, Download::Stopped));
        }
    }

    /// The page as extensions see it.
    unsafe impl WKWebExtensionTab for Ear {
        #[unsafe(method_id(windowForWebExtensionContext:))]
        fn window(&self, _: &WKWebExtensionContext) -> Option<Retained<Window>> {
            self.page().and_then(|page| window_of(&page))
        }

        #[unsafe(method_id(webViewForWebExtensionContext:))]
        fn web_view(&self, _: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
            self.page().and_then(|page| page.view()).map(|view| view.lent())
        }

        #[unsafe(method(activateForWebExtensionContext:completionHandler:))]
        fn comes(&self, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            hears(self.page(), |page| page.tell(crate::News::WantsFront));
            done.call((std::ptr::null_mut(),));
        }

        #[unsafe(method(closeForWebExtensionContext:completionHandler:))]
        fn goes(&self, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            hears(self.page(), |page| page.tell(crate::News::WantsClose));
            done.call((std::ptr::null_mut(),));
        }

        // Without these the engine tells the view itself, and throws when the tab sleeps: from within itself, where that ends
        // the program.

        #[unsafe(method(loadURL:forWebExtensionContext:completionHandler:))]
        fn sends(&self, to: &NSURL, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            // SAFETY: a live view on its own thread, here and below.
            self.does(done, |view| _ = unsafe { view.loadRequest(&NSURLRequest::requestWithURL(to)) });
        }

        #[unsafe(method(reloadFromOrigin:forWebExtensionContext:completionHandler:))]
        fn loads(&self, anew: bool, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            self.does(done, |view| _ = unsafe { if anew { view.reloadFromOrigin() } else { view.reload() } });
        }

        #[unsafe(method(goBackForWebExtensionContext:completionHandler:))]
        fn goes_back(&self, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            self.does(done, |view| _ = unsafe { view.goBack() });
        }

        #[unsafe(method(goForwardForWebExtensionContext:completionHandler:))]
        fn goes_forward(&self, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            self.does(done, |view| _ = unsafe { view.goForward() });
        }

        #[unsafe(method(setZoomFactor:forWebExtensionContext:completionHandler:))]
        fn grows(&self, zoom: f64, _: &WKWebExtensionContext, done: &DynBlock<dyn Fn(*mut NSError)>) {
            hears(self.page(), |page| page.zoom(zoom));
            done.call((std::ptr::null_mut(),));
        }

        /// The size in `how` is that of a view, and the engine has none when it asks here.
        #[unsafe(method(takeSnapshotUsingConfiguration:forWebExtensionContext:completionHandler:))]
        fn draws_for(
            &self,
            how: &WKSnapshotConfiguration,
            _: &WKWebExtensionContext,
            done: &DynBlock<dyn Fn(*mut NSImage, *mut NSError)>,
        ) {
            let Some(view) = self.page().and_then(|page| super::safely(|| page.roused())).flatten() else {
                return done.call((std::ptr::null_mut(), std::ptr::null_mut()));
            };
            // SAFETY: as above.
            unsafe {
                how.setRect(view.bounds());
                view.takeSnapshotWithConfiguration_completionHandler(Some(how), done);
            }
        }
    }

    unsafe impl WKScriptMessageHandler for Ear {
        /// From Nova's own corner.
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn says(&self, _: &WKUserContentController, what: &WKScriptMessage) {
            hears(self.page(), |page| page.corner_says(what));
        }
    }

    impl Ear {
        /// The engine has this question for whoever knows its name, and leaves without one for all others.
        #[unsafe(method(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn leaves(&self, _: &WKWebView, _: &NSString, _: &WKFrameInfo, say: &DynBlock<dyn Fn(Bool)>) {
            match self.page() {
                Some(page) => page.leaves(say),
                None => say.call((true.into(),)),
            }
        }
    }

    unsafe impl WKUIDelegate for Ear {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn opens(
            &self,
            _: &WKWebView,
            how: &WKWebViewConfiguration,
            to: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.page().and_then(|page| page.opens(how, to))
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn tells(&self, _: &WKWebView, words: &NSString, _: &WKFrameInfo, say: &DynBlock<dyn Fn()>) {
            match self.page() {
                Some(page) => page.asks(words.to_string(), Waits::Read(say.copy())),
                None => say.call(()),
            }
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn asks(&self, _: &WKWebView, words: &NSString, _: &WKFrameInfo, say: &DynBlock<dyn Fn(Bool)>) {
            match self.page() {
                Some(page) => page.asks(words.to_string(), Waits::Choice(say.copy())),
                None => say.call((false.into(),)),
            }
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn asks_for_words(
            &self,
            _: &WKWebView,
            words: &NSString,
            there: Option<&NSString>,
            _: &WKFrameInfo,
            say: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let there = there.map(|there| there.to_string()).unwrap_or_default();
            match self.page() {
                Some(page) => page.asks(words.to_string(), Waits::Words(say.copy(), there)),
                None => say.call((std::ptr::null_mut(),)),
            }
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn wants_files(
            &self,
            _: &WKWebView,
            how: &WKOpenPanelParameters,
            _: &WKFrameInfo,
            say: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            match self.page() {
                Some(page) => page.wants_files(how, say),
                None => say.call((std::ptr::null_mut(),)),
            }
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn may_hear_and_see(
            &self,
            _: &WKWebView,
            _: &WKSecurityOrigin,
            _: &WKFrameInfo,
            _: WKMediaCaptureType,
            say: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            say.call((self.page().map_or(WKPermissionDecision::Deny, |page| page.may_hear_and_see()),));
        }

        #[unsafe(method(webViewDidClose:))]
        fn closes(&self, _: &WKWebView) {
            hears(self.page(), |page| {
                if !page.answers_to_go(true) {
                    page.tell(crate::News::WantsClose);
                }
            });
        }
    }
);

impl Ear {
    pub fn new(page: &Rc<Page>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Rc::downgrade(page));
        // SAFETY: a plain object.
        unsafe { msg_send![super(this), init] }
    }

    fn page(&self) -> Option<Rc<Page>> {
        self.ivars().upgrade()
    }
}

/// The system and the engine call from within themselves: what is thrown at Nova there would end the program on its way back.
fn hears(page: Option<Rc<Page>>, does: impl FnOnce(&Rc<Page>)) {
    if let Some(page) = page {
        super::safely(|| does(&page));
    }
}
