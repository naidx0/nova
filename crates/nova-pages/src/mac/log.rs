//! What the engine tells of a page's requests. Its own browser learns them this way, without a script in the page, so no
//! site can notice it. The names are not in Apple's papers, so each is asked for first.

use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, Sel};
use objc2::{Encode, msg_send, sel};
use objc2_foundation::{NSError, NSHTTPURLResponse, NSURLErrorCancelled, NSURLRequest, NSURLResponse};

use super::both::Page;
use super::page::{is_from_the_engine, trouble};
use super::view::{Ear, Sheet};
use crate::log::Sort;

/// Tells the ear of every request from now on, where this system can.
pub fn hears_loads(view: &Sheet, ear: Option<&Ear>) -> bool {
    let can = view.respondsToSelector(sel!(_setResourceLoadDelegate:));
    if can {
        // SAFETY: the view knows it and holds the ear weakly.
        unsafe {
            let _: () = msg_send![view, _setResourceLoadDelegate: ear];
        }
    }
    can
}

/// One value of the engine's note about a request, if it still has it.
fn of<T: Encode + 'static>(it: &AnyObject, what: Sel) -> Option<T> {
    // SAFETY: only what the object says that it knows, and each with the kind that the engine gives it.
    unsafe {
        let knows: Bool = msg_send![it, respondsToSelector: what];
        knows.as_bool().then(|| {
            let send: unsafe extern "C-unwind" fn() = objc2::ffi::objc_msgSend;
            let send: unsafe extern "C-unwind" fn(&AnyObject, Sel) -> T = std::mem::transmute_copy(&send);
            send(it, what)
        })
    }
}

fn number(it: &AnyObject) -> Option<u64> {
    of(it, sel!(resourceLoadID))
}

/// The numbers are measured, one page with one of each, on macOS 26: they are not those of WebKit's open source.
fn sort(it: &AnyObject) -> Sort {
    let above: Option<*const AnyObject> = of(it, sel!(parentFrame));
    match of::<isize>(it, sel!(resourceType)) {
        Some(3) if above.is_some_and(|it| it.is_null()) => Sort::Page,
        Some(3) => Sort::Frame,
        Some(1 | 2) => Sort::Beacon,
        Some(4) => Sort::Picture,
        Some(5 | 12) => Sort::Fetch,
        Some(6) => Sort::Font,
        Some(7) => Sort::Media,
        Some(10) => Sort::Script,
        Some(11) => Sort::Style,
        _ => Sort::Other,
    }
}

fn address(it: &NSURLRequest) -> String {
    it.URL().and_then(|url| url.absoluteString()).map(|it| it.to_string()).unwrap_or_default()
}

impl Page {
    pub fn load_sends(&self, it: &AnyObject, to: &NSURLRequest) {
        let Some(id) = number(it) else { return };
        let how = to.HTTPMethod().map(|it| it.to_string()).unwrap_or_default();
        self.shared.board().log.sends(id, sort(it), &how, &address(to));
    }

    pub fn load_moves(&self, it: &AnyObject, to: &NSURLRequest) {
        if let Some(id) = number(it) {
            self.shared.board().log.moves(id, &address(to));
        }
    }

    pub fn load_answers(&self, it: &AnyObject, with: &NSURLResponse) {
        let Some(id) = number(it) else { return };
        let status = with.downcast_ref::<NSHTTPURLResponse>().and_then(|it| u16::try_from(it.statusCode()).ok());
        let size = u64::try_from(with.expectedContentLength()).ok();
        let cached = of::<Bool>(it, sel!(loadedFromCache)).is_some_and(|it| it.as_bool());
        self.shared.board().log.answers(id, status, size, cached);
    }

    pub fn load_ends(&self, it: &AnyObject, why: Option<&NSError>) {
        let Some(id) = number(it) else { return };
        // Whoever leaves a page gives up what was on its way.
        let why = why
            .filter(|why| why.code() != NSURLErrorCancelled)
            .map(|why| if is_from_the_engine(why, 104) { "it lies elsewhere on this computer" } else { trouble(why) });
        self.shared.board().log.ends(id, why);
    }
}
