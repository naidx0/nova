//! What a page asks and waits for: a question, a file to send, a name and a password. The engine counts on each answer
//! coming once, also when the page is closed over it.

use std::rc::Rc;

use block2::{DynBlock, RcBlock};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{Encoding, RefEncode, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSecureTextField, NSTextField,
    NSView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::*;
use objc2_web_kit::{WKOpenPanelParameters, WKPermissionDecision, WKSecurityOrigin};

use super::both::Page;
use super::page::named;
use crate::{Dialog, May, News, Profile, Turn, Wish};

pub type Say = RcBlock<dyn Fn(WKPermissionDecision)>;

/// The page's end of a question.
pub enum Waits {
    Read(RcBlock<dyn Fn()>),
    Choice(RcBlock<dyn Fn(Bool)>),
    /// With what stands there already.
    Words(RcBlock<dyn Fn(*mut NSString)>, String),
}

impl Waits {
    fn answer(self, yes: bool, text: Option<&str>) {
        match self {
            Self::Read(say) => say.call(()),
            Self::Choice(say) => say.call((yes.into(),)),
            Self::Words(say, there) => {
                let text = yes.then(|| NSString::from_str(text.unwrap_or(&there)));
                say.call((text.as_deref().map_or(std::ptr::null_mut(), |t| std::ptr::from_ref(t).cast_mut()),));
            }
        }
    }
}

/// What a site shows to prove who it is.
#[repr(C)]
struct Trust([u8; 0]);

// SAFETY: the name that the system has for it.
unsafe impl RefEncode for Trust {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__SecTrust", &[]));
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustCopyCertificateChain(trust: *mut Trust) -> *mut NSArray;
}

fn site_of(url: &NSURL) -> Option<String> {
    let port = url.port().map_or(443, |port| port.integerValue());
    Some(format!("{}:{port}", url.host()?))
}

type Files = DynBlock<dyn Fn(*mut NSArray<NSURL>)>;
pub type Credential = DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>;

/// Asks one of the system's objects that the engine only stands in for. Such a one passes on what it does not know, which
/// `msg_send!` takes for a mistake in a build with checks.
///
/// SAFETY: the object has to answer this with an `R`, and wants nothing beside it.
unsafe fn told<R>(who: &AnyObject, what: Sel) -> R {
    // SAFETY: the caller's word for it.
    unsafe {
        let send: unsafe extern "C-unwind" fn() = objc2::ffi::objc_msgSend;
        let send: unsafe extern "C-unwind" fn(&AnyObject, Sel) -> R = std::mem::transmute_copy(&send);
        send(who, what)
    }
}

impl Page {
    pub fn asks(&self, words: String, waits: Waits) {
        if self.closed.get() {
            return waits.answer(true, None);
        }
        // One that is still open has lost its page.
        self.answer(false, None);
        let text = if let Waits::Words(_, there) = &waits { Some(there.clone()) } else { None };
        let dialog = Dialog { words, choice: !matches!(waits, Waits::Read(_)), text };
        *self.dialog.borrow_mut() = Some(waits);
        self.shared.note(|board| board.dialog = Some(dialog.clone()));
        self.tell(News::Asks(Some(dialog)));
    }

    pub fn answer(&self, yes: bool, text: Option<&str>) {
        let Some(waits) = self.dialog.take() else { return };
        self.shared.note(|board| board.dialog = None);
        self.tell(News::Asks(None));
        waits.answer(yes, text);
        if self.leaving.take()
            && !yes
            && let Some(page) = self.up.upgrade().and_then(|inner| inner.page(self.id))
        {
            page.stays_here();
        }
    }

    pub fn leaves(&self, say: &DynBlock<dyn Fn(Bool)>) {
        if self.answers_to_go(false) {
            return say.call((false.into(),));
        }
        if self.lent() {
            // An agent that leaves means it.
            return say.call((true.into(),));
        }
        self.asks("Leave this page? What you typed may be lost.".into(), Waits::Choice(say.copy()));
        self.leaving.set(self.dialog.borrow().is_some());
    }

    /// The person has it before them. A window of the system comes only then.
    pub fn before_the_person(&self) -> bool {
        self.placed() && !self.lent()
    }

    pub fn wants_files(&self, how: &WKOpenPanelParameters, say: &Files) {
        let none = |say: &Files| say.call((std::ptr::null_mut(),));
        if let Some(files) = self.hand.files.take() {
            self.given();
            let urls: Vec<_> = files.iter().map(|file| NSURL::fileURLWithPath(&NSString::from_str(file))).collect();
            return say.call((Retained::as_ptr(&NSArray::from_retained_slice(&urls)).cast_mut(),));
        }
        let Some(inner) = self.up.upgrade().filter(|_| self.before_the_person()) else {
            self.wants_a_file();
            return none(say);
        };
        let panel = NSOpenPanel::openPanel(inner.main);
        // SAFETY: a live object of the engine's.
        unsafe {
            panel.setAllowsMultipleSelection(how.allowsMultipleSelection());
            panel.setCanChooseDirectories(how.allowsDirectories());
        }
        let (say, chosen, up, id) = (say.copy(), panel.clone(), self.up.now(), self.id);
        let done = RcBlock::new(move |how: NSModalResponse| {
            if how == NSModalResponseOK {
                // Many sites ask with a field that stands nowhere, and nothing in the page hears of that one.
                up.upgrade().and_then(|inner| inner.page(id)).iter().for_each(|page| page.given());
                say.call((Retained::as_ptr(&chosen.URLs()).cast_mut(),));
            } else {
                none(&say);
            }
        });
        panel.beginSheetModalForWindow_completionHandler(&inner.window, &done);
    }

    /// The site wants a name and a password before it shows anything. All else is the system's to judge.
    pub fn wants_name(self: &Rc<Self>, to: &NSURLAuthenticationChallenge, say: &Credential) {
        use NSURLSessionAuthChallengeDisposition as Goes;
        // SAFETY: the kinds that the header of the system names for each.
        let (space, kind) = unsafe {
            let space: Option<Retained<AnyObject>> = Retained::retain(told(to, sel!(protectionSpace)));
            let kind: *mut NSString =
                space.as_deref().map_or(std::ptr::null_mut(), |s| told(s, sel!(authenticationMethod)));
            (space, kind.as_ref().map(|kind| kind.to_string()).unwrap_or_default())
        };
        if kind == "NSURLAuthenticationMethodServerTrust" {
            return self.judges(space.as_deref(), say);
        }
        let ours = ["HTTPBasic", "HTTPDigest", "NTLM"].iter().any(|k| kind == format!("NSURLAuthenticationMethod{k}"));
        if !ours {
            return say.call((Goes::PerformDefaultHandling, std::ptr::null_mut()));
        }
        if self.lent()
            && let Some(inner) = self.up.upgrade()
        {
            say.call((Goes::CancelAuthenticationChallenge, std::ptr::null_mut()));
            return inner.your_turn(self, Turn::SignIn, "The site asks for a name and a password.".into());
        }
        // Without a name the site says itself what it has to say. Cancelled, the whole load is: an empty page, and no word why.
        let nobody = |say: &Credential| say.call((Goes::RejectProtectionSpace, std::ptr::null_mut()));
        let Some((inner, space)) = self.up.upgrade().filter(|_| self.before_the_person()).zip(space) else {
            return nobody(say);
        };
        let alert = NSAlert::new(inner.main);
        // SAFETY: as above.
        let (host, safe, failed) = unsafe {
            let host: *mut NSString = told(&space, sel!(host));
            let safe: Bool = told(&space, sel!(receivesCredentialSecurely));
            let failed: isize = told(to, sel!(previousFailureCount));
            (host.as_ref().map(|host| host.to_string()).unwrap_or_default(), safe.as_bool(), failed)
        };
        let again = if failed > 0 { " That was not right." } else { "" };
        alert.setMessageText(&NSString::from_str(&format!("{} asks for a name and a password.{again}", host)));
        if !safe {
            alert.setInformativeText(ns_string!("Others on the way there could read them."));
        }
        alert.addButtonWithTitle(ns_string!("Sign in"));
        alert.addButtonWithTitle(ns_string!("Cancel"));
        let rect = |y, height| CGRect { origin: CGPoint { x: 0.0, y }, size: CGSize { width: 240.0, height } };
        let both = NSView::initWithFrame(NSView::alloc(inner.main), rect(0.0, 56.0));
        let name = NSTextField::initWithFrame(NSTextField::alloc(inner.main), rect(32.0, 24.0));
        let password = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(inner.main), rect(0.0, 24.0));
        name.setPlaceholderString(Some(ns_string!("Name")));
        password.setPlaceholderString(Some(ns_string!("Password")));
        both.addSubview(&name);
        both.addSubview(&password);
        // SAFETY: a live view, the next one that Tab goes to.
        unsafe { name.setNextKeyView(Some(&password)) };
        alert.setAccessoryView(Some(&both));
        alert.window().setInitialFirstResponder(Some(&name));
        let say = say.copy();
        let done = RcBlock::new(move |how: NSModalResponse| {
            if how != NSAlertFirstButtonReturn {
                return nobody(&say);
            }
            let given = NSURLCredential::credentialWithUser_password_persistence(
                &name.stringValue(),
                &password.stringValue(),
                NSURLCredentialPersistence::ForSession,
            );
            say.call((Goes::UseCredential, Retained::as_ptr(&given).cast_mut()));
        });
        alert.beginSheetModalForWindow_completionHandler(&inner.window, Some(&done));
    }

    /// The system judges what a site shows of itself, but for the very thing the person opened it with. A site that said before
    /// that it only ever comes proven (HSTS) should not be opened like that, but the engine tells nobody which ones those are.
    fn judges(&self, space: Option<&AnyObject>, say: &Credential) {
        use NSURLSessionAuthChallengeDisposition as Goes;
        let system = || say.call((Goes::PerformDefaultHandling, std::ptr::null_mut()));
        let Some((inner, space)) = self.up.upgrade().filter(|_| self.profile == Profile::Mine).zip(space) else {
            return system();
        };
        // SAFETY: the kinds that the header of the system names for each. The list is ours from the call on.
        let (site, trust, shows) = unsafe {
            let host: *mut NSString = told(space, sel!(host));
            let port: isize = told(space, sel!(port));
            let trust: *mut Trust = told(space, sel!(serverTrust));
            let shows = if trust.is_null() { None } else { Retained::from_raw(SecTrustCopyCertificateChain(trust)) };
            (host.as_ref().map(|host| format!("{host}:{port}")).unwrap_or_default(), trust, shows)
        };
        let Some(shows) = shows else { return system() };
        if inner.anyway.borrow().get(&site).is_some_and(|was| was.isEqualToArray(&shows)) {
            // SAFETY: a live trust of this challenge.
            let given: Retained<NSURLCredential> =
                unsafe { msg_send![objc2::class!(NSURLCredential), credentialForTrust: trust] };
            return say.call((Goes::UseCredential, Retained::as_ptr(&given).cast_mut()));
        }
        // A picture of another site is not what the person would open.
        if NSURL::URLWithString(&NSString::from_str(&self.meant()))
            .is_some_and(|it| site_of(&it).as_deref() == Some(&*site))
        {
            *self.showed.borrow_mut() = Some((site, shows));
        }
        system();
    }

    /// Camera and microphone: the person is asked by the system wherever the page stands before them, also on one that an
    /// agent opened. Nobody can say yes where nobody looks.
    pub fn may_hear_and_see(&self) -> WKPermissionDecision {
        if self.placed() { WKPermissionDecision::Prompt } else { WKPermissionDecision::Deny }
    }

    /// Where the person is. The engine asks us, and only after a yes the system. An agent's page never gets it.
    pub fn wants_place(&self, from: &WKSecurityOrigin, say: &DynBlock<dyn Fn(WKPermissionDecision)>) {
        let inner = self.up.upgrade().filter(|_| self.profile == Profile::Mine && self.before_the_person());
        let Some((origin, inner)) = named(from).zip(inner) else { return say.call((WKPermissionDecision::Deny,)) };
        if inner.places.borrow().contains(&origin) {
            return say.call((WKPermissionDecision::Grant,));
        }
        self.places.borrow_mut().push((origin, say.copy()));
        if self.places.borrow().len() == 1 {
            self.places_now();
        }
    }

    fn places_now(&self) {
        let first = self.places.borrow().first().map(|it| Wish { origin: it.0.clone(), what: May::Place });
        self.tell(News::Wishes(first));
    }

    /// The person's answer to the first that waits, and to every other of the same site. The rest the system asks by itself.
    pub fn allow(&self, yes: bool) {
        let Some(who) = self.places.borrow().first().map(|it| it.0.clone()) else { return };
        let (same, rest): (Vec<_>, Vec<_>) = self.places.take().into_iter().partition(|it| it.0 == who);
        *self.places.borrow_mut() = rest;
        let says = if yes { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny };
        same.iter().for_each(|(_, say)| say.call((says,)));
        self.places_now();
    }

    /// Nobody is there to answer any more, or another document stands there.
    pub fn no_places(&self) {
        let all = self.places.take();
        all.iter().for_each(|(_, say)| say.call((WKPermissionDecision::Deny,)));
        if !all.is_empty() {
            self.places_now();
        }
    }
}
