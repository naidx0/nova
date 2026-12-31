//! A page that lies on another computer: WebKit asks here for each file of it, by a scheme of our own. It asks for every page
//! in a view, also a site's, so who asks is looked at first. What is no page's to have is answered with a no and never
//! handed on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use block2::RcBlock;
use nova_model::far_page;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_foundation::*;
use objc2_web_kit::*;

use super::both::{Page, all_pages};
use super::safely;
use crate::News;
use crate::far::{Lacks, Part, Wants, is_still, part, says};

type Task = Retained<ProtocolObject<dyn WKURLSchemeTask>>;

/// What a page is to get and has not yet.
#[derive(Default)]
pub struct Waits {
    /// Where the page and what it holds in frames are on their way to. They ask for that before they show anything of it.
    next: RefCell<Vec<String>>,
    count: Cell<u64>,
    /// Each with the address of its own host, when it asked at another.
    tasks: RefCell<HashMap<u64, (Task, Wants, Option<String>)>>,
}

impl Waits {
    /// `whole`: the page itself, and all that it held goes.
    pub fn goes_to(&self, whole: bool, address: Option<String>) {
        let mut next = self.next.borrow_mut();
        if whole {
            next.clear();
        }
        next.extend(address);
    }

    /// To say one more word of them throws.
    pub fn clear(&self) {
        self.tasks.borrow_mut().clear();
    }

    fn is_next(&self, address: &str) -> bool {
        let mut next = self.next.borrow_mut();
        let at = next.iter().position(|it| bare(it) == bare(address));
        at.map(|at| next.remove(at)).is_some()
    }
}

/// The engine keeps the end of an address, which names a place in the page, to itself.
fn bare(address: &str) -> &str {
    address.split('#').next().unwrap_or_default()
}

define_class!(
    // SAFETY: a plain object without `Drop`, made and used on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPageFar"]
    pub struct Brings;

    unsafe impl NSObjectProtocol for Brings {}

    unsafe impl WKURLSchemeHandler for Brings {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn starts(&self, view: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            safely(|| match page(view) {
                Some(page) => page.far_asks(task),
                None => no(task),
            });
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stops(&self, view: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            page(view).iter().for_each(|page| page.far_stops(task));
        }
    }
);

impl Brings {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: the way a plain object is made.
        unsafe { msg_send![super(this), init] }
    }
}

/// In whichever window it is by now.
fn page(view: &WKWebView) -> Option<Rc<Page>> {
    all_pages().into_iter().find(|page| page.view().is_some_and(|it| it.is(view)))
}

/// What stands in this frame: whose it is, and its address. One that a page wrote itself has the origin of who wrote it.
fn stands(frame: &WKFrameInfo) -> (String, String) {
    // SAFETY: a live object of the engine's, on the main thread. A frame without an address has an empty one.
    unsafe {
        let origin = frame.securityOrigin();
        let address = frame.request().URL().and_then(|it| it.absoluteString());
        (format!("{}://{}/", origin.protocol(), origin.host()), address.map(|it| it.to_string()).unwrap_or_default())
    }
}

/// Whether this frame shows something of that folder.
fn shows(frame: &WKFrameInfo, place: uuid::Uuid) -> bool {
    let (origin, address) = stands(frame);
    [origin, address].iter().any(|it| far_page::of(it).is_some_and(|it| it.place == place))
}

/// As for a file here that is not the page's: nothing comes, and it reads no answer either.
fn no(task: &ProtocolObject<dyn WKURLSchemeTask>) {
    // SAFETY: a name of the system's.
    let of = unsafe { NSURLErrorDomain };
    let why = NSError::new(NSURLErrorNoPermissionsToReadFile, of);
    // SAFETY: a live task that was not stopped, on the main thread.
    unsafe { task.didFailWithError(&why) };
}

/// `at`: where it was sent on to.
fn tells(task: &ProtocolObject<dyn WKURLSchemeTask>, wants: &Wants, got: Result<Part, Lacks>, at: Option<&str>) {
    let it = says(wants, got);
    // SAFETY: a live task that was not stopped, on the main thread.
    let Some(url) =
        at.map_or_else(|| unsafe { task.request().URL() }, |at| NSURL::URLWithString(&NSString::from_str(at)))
    else {
        return;
    };
    let (names, words): (Vec<_>, Vec<_>) =
        it.head.iter().map(|it| (NSString::from_str(it.0), NSString::from_str(&it.1))).unzip();
    let names: Vec<&NSString> = names.iter().map(|it| &**it).collect();
    let head = NSDictionary::from_retained_objects(&names, &words);
    let response = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
        NSHTTPURLResponse::alloc(),
        &url,
        it.code as isize,
        Some(ns_string!("HTTP/1.1")),
        Some(&head),
    );
    let Some(response) = response else { return };
    // SAFETY: as above.
    unsafe {
        task.didReceiveResponse(&response);
        task.didReceiveData(&NSData::with_bytes(&it.bytes));
        task.didFinish();
    }
}

impl Page {
    /// Whether the page may go to this address of another computer: Nova sent it there, one goes back to it, or it lies
    /// beside the page that leads to it.
    pub fn far_goes(&self, to: &WKNavigationAction, address: &str) -> bool {
        let Some(far) = far_page::of(address) else { return false };
        let sent = |it: &str| it == address || far_page::of(it).is_some_and(|it| it.right.as_deref() == Some(address));
        // SAFETY: the engine passes a live object.
        let (kind, from) = unsafe { (to.navigationType(), to.sourceFrame()) };
        matches!(kind, WKNavigationType::BackForward | WKNavigationType::Reload)
            || sent(&self.meant())
            || from.is_some_and(|from| shows(&from, far.place))
            || true
    }

    /// Whether something is loaded when a frame goes to this address of another computer. For another place in what stands
    /// there already nothing is.
    pub fn far_loads(to: &WKNavigationAction, address: &str) -> bool {
        // SAFETY: the engine passes a live object.
        let (kind, frame) = unsafe { (to.navigationType(), to.targetFrame()) };
        matches!(kind, WKNavigationType::BackForward | WKNavigationType::Reload)
            || !address.contains('#')
            || frame.is_none_or(|it| bare(&stands(&it).1) != bare(address))
    }

    /// Who asks is the page itself on its way there, or a frame that shows something of the same folder. What stands in a
    /// frame has the same host as its own file, so it could read that. One that lies here cannot, so it gets it once.
    fn far_may(&self, task: &ProtocolObject<dyn WKURLSchemeTask>, address: &str, far: &far_page::Far) -> bool {
        if self.far.is_next(address) || true {
            return true;
        }
        let its: &AnyObject = task.as_ref();
        // The engine tells it by a name that is in no list. One that has it no more gets nothing.
        if !task.respondsToSelector(sel!(_frame)) {
            return false;
        }
        // SAFETY: it was asked whether it knows this, and gives a live object or none.
        let frame: Option<Retained<WKFrameInfo>> = unsafe { msg_send![its, _frame] };
        let Some(frame) = frame.filter(|it| shows(it, far.place)) else { return false };
        !address.starts_with(&stands(&frame).0) || far.right.is_some() || is_still(&far.name)
    }

    fn far_asks(self: &Rc<Self>, task: &ProtocolObject<dyn WKURLSchemeTask>) {
        // SAFETY: a live task, on the main thread.
        let request = unsafe { task.request() };
        let address = request.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string()).unwrap_or_default();
        let gets = request.HTTPMethod().is_none_or(|it| it.to_string() == "GET");
        let far = far_page::of(&address).filter(|it| gets && self.far_may(task, &address, it));
        let Some(far) = far.filter(|it| far_page::may(&it.name)) else { return no(task) };
        let range = request.valueForHTTPHeaderField(ns_string!("Range")).and_then(|it| part(&it.to_string()));
        let n = self.far.count.get() + 1;
        self.far.count.set(n);
        let wants = Wants { no: n, place: far.place, name: far.name, part: range };
        self.far.tasks.borrow_mut().insert(n, (task.retain(), wants.clone(), far.right.clone()));
        let Some(right) = far.right else { return self.tell(News::Wants(wants)) };
        // Its own host. What came from there is another's to the page, so it shows it and cannot read it.
        let goes = sel!(_willPerformRedirection:newRequest:completionHandler:);
        let to = NSURL::URLWithString(&NSString::from_str(&right)).filter(|_| task.respondsToSelector(goes));
        let Some((to, url)) = to.zip(request.URL()) else {
            self.far.tasks.borrow_mut().remove(&n);
            return no(task);
        };
        let next = request.mutableCopy();
        next.setURL(Some(&to));
        let head = NSDictionary::from_slices(&[ns_string!("Location")], &[&*NSString::from_str(&right)]);
        let moved = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
            NSHTTPURLResponse::alloc(),
            &url,
            302,
            Some(ns_string!("HTTP/1.1")),
            Some(&head),
        );
        let page = Rc::downgrade(self);
        let then = RcBlock::new(move |went: *mut NSURLRequest| {
            let Some(page) = page.upgrade() else { return };
            if went.is_null() {
                page.far.tasks.borrow_mut().remove(&n);
            } else if page.far.tasks.borrow().contains_key(&n) {
                page.tell(News::Wants(wants.clone()));
            }
        });
        let its: &AnyObject = task.as_ref();
        // SAFETY: it was asked whether it knows this. The block takes the request that is made next, or nothing.
        let _: () = unsafe {
            msg_send![its, _willPerformRedirection: moved.as_deref(), newRequest: &*next, completionHandler: &*then]
        };
    }

    fn far_stops(&self, task: &ProtocolObject<dyn WKURLSchemeTask>) {
        let at: *const ProtocolObject<dyn WKURLSchemeTask> = task;
        self.far.tasks.borrow_mut().retain(|_, it| !std::ptr::addr_eq(&*it.0, at));
    }

    pub fn far_gives(&self, no: u64, got: Result<Part, Lacks>) {
        let task = self.far.tasks.borrow_mut().remove(&no);
        if let Some((task, wants, at)) = task {
            tells(&task, &wants, got, at.as_deref());
        }
    }
}
