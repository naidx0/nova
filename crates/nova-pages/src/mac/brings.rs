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
use crate::far::{Lacks, Part, Wants, part, says};

type Task = Retained<ProtocolObject<dyn WKURLSchemeTask>>;

/// What a page is to get and has not yet.
#[derive(Default)]
pub struct Waits {
    /// Where the page itself is on its way to. It asks for that before it shows anything of it.
    next: RefCell<Option<String>>,
    count: Cell<u64>,
    /// Each with the address of its own host, when it asked at another.
    tasks: RefCell<HashMap<u64, (Task, Wants, Option<String>)>>,
}

impl Waits {
    pub fn goes_to(&self, address: Option<String>) {
        *self.next.borrow_mut() = address;
    }

    /// To say one more word of them throws.
    pub fn clear(&self) {
        self.tasks.borrow_mut().clear();
    }

    fn is_next(&self, address: &str) -> bool {
        // The engine keeps the end of an address, which names a place in the page, to itself.
        let bare = |it: &str| it.split('#').next().map(str::to_owned);
        self.next.borrow_mut().take_if(|it| bare(it) == bare(address)).is_some()
    }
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

/// Whether this frame shows something of that folder. One that a page wrote itself has the origin of who wrote it.
fn shows(frame: &WKFrameInfo, place: uuid::Uuid) -> bool {
    // SAFETY: a live object of the engine's, on the main thread. A frame without an address has an empty one.
    let (origin, address) = unsafe {
        let origin = frame.securityOrigin();
        let address = frame.request().URL().and_then(|it| it.absoluteString());
        (format!("{}://{}/", origin.protocol(), origin.host()), address.map(|it| it.to_string()).unwrap_or_default())
    };
    [origin, address].iter().any(|it| far_page::of(it).is_some_and(|it| it.place == place))
}

fn no(task: &ProtocolObject<dyn WKURLSchemeTask>) {
    let wants = Wants { no: 0, place: uuid::Uuid::nil(), name: String::new(), part: None };
    tells(task, &wants, Err(Lacks::Shut), None);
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
    }

    /// Who asks is the page itself on its way there, or a frame that shows something of the same folder.
    fn far_may(&self, task: &ProtocolObject<dyn WKURLSchemeTask>, address: &str, place: uuid::Uuid) -> bool {
        if self.brings.is_next(address) {
            return true;
        }
        let its: &AnyObject = task.as_ref();
        // The engine tells it by a name that is in no list. One that has it no more gets nothing.
        if !task.respondsToSelector(sel!(_frame)) {
            return false;
        }
        // SAFETY: it was asked whether it knows this, and gives a live object or none.
        let frame: Option<Retained<WKFrameInfo>> = unsafe { msg_send![its, _frame] };
        frame.is_some_and(|frame| shows(&frame, place))
    }

    fn far_asks(self: &Rc<Self>, task: &ProtocolObject<dyn WKURLSchemeTask>) {
        // SAFETY: a live task, on the main thread.
        let request = unsafe { task.request() };
        let address = request.URL().and_then(|it| it.absoluteString()).map(|it| it.to_string()).unwrap_or_default();
        let gets = request.HTTPMethod().is_none_or(|it| it.to_string() == "GET");
        let far = far_page::of(&address).filter(|it| gets && self.far_may(task, &address, it.place));
        let Some(far) = far.filter(|it| far_page::may(&it.name)) else { return no(task) };
        let range = request.valueForHTTPHeaderField(ns_string!("Range")).and_then(|it| part(&it.to_string()));
        let n = self.brings.count.get() + 1;
        self.brings.count.set(n);
        let wants = Wants { no: n, place: far.place, name: far.name, part: range };
        self.brings.tasks.borrow_mut().insert(n, (task.retain(), wants.clone(), far.right.clone()));
        let Some(right) = far.right else { return self.tell(News::Wants(wants)) };
        // Its own host. What came from there is another's to the page, so it shows it and cannot read it.
        let goes = sel!(_willPerformRedirection:newRequest:completionHandler:);
        let to = NSURL::URLWithString(&NSString::from_str(&right)).filter(|_| task.respondsToSelector(goes));
        let Some((to, url)) = to.zip(request.URL()) else {
            self.brings.tasks.borrow_mut().remove(&n);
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
                page.brings.tasks.borrow_mut().remove(&n);
            } else if page.brings.tasks.borrow().contains_key(&n) {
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
        self.brings.tasks.borrow_mut().retain(|_, it| !std::ptr::addr_eq(&*it.0, at));
    }

    pub fn brings(&self, no: u64, got: Result<Part, Lacks>) {
        let task = self.brings.tasks.borrow_mut().remove(&no);
        if let Some((task, wants, at)) = task {
            tells(&task, &wants, got, at.as_deref());
        }
    }
}
