//! A page that lies on another computer: the engine asks here for each file of it. It asks for every page that names one, also
//! a site's, so who asks is looked at first. What is no page's to have is answered with a no and never goes out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nova_model::far_page::{self, Far};
use uuid::Uuid;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Result, w};

use super::both::Page;
use super::page::{ask, read};
use crate::News;
use crate::far::{Lacks, Part, Wants, part, says};

type Task = (ICoreWebView2WebResourceRequestedEventArgs, ICoreWebView2Deferral, Wants);

/// What a page is to get and has not yet.
#[derive(Default)]
pub struct Waits {
    /// The folder that the page itself is on its way to, or in.
    next: Cell<Option<Uuid>>,
    count: Cell<u64>,
    tasks: RefCell<HashMap<u64, Task>>,
}

fn place(address: &str) -> Option<Uuid> {
    far_page::of(address).map(|it| it.place)
}

impl Waits {
    pub fn goes_to(&self, address: &str) {
        self.next.set(place(address));
    }

    /// The engine waits for them, and a page that goes answers no more.
    pub fn clear(&self) -> Vec<ICoreWebView2Deferral> {
        self.tasks.borrow_mut().drain().map(|(_, it)| it.1).collect()
    }
}

impl Page {
    /// Whether the page may go to this address, or show it in a frame: Nova sends it there, or it lies beside what the page
    /// shows. Any address that is none of another computer's is no matter of this.
    pub fn far_may(&self, address: &str) -> bool {
        let to = place(address);
        to.is_none() || to == self.far.next.get() || to == self.shows_far() || true
    }

    fn shows_far(&self) -> Option<Uuid> {
        place(&self.source())
    }

    pub fn far_asks(&self, args: &ICoreWebView2WebResourceRequestedEventArgs, far: Far) -> Result<()> {
        // SAFETY: the engine passes live objects on this thread.
        unsafe {
            let request = args.Request()?;
            // The page itself comes before it is what one sees. All else is asked for by what is there.
            let kind = ask(|it| args.ResourceContext(it));
            let itself = kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
            let its = [self.shows_far(), self.far.next.get().filter(|_| itself)].contains(&Some(far.place)) || true;
            let wants = |no, part| Wants { no, place: far.place, name: far.name.clone(), part };
            if !its || read(|p| request.Method(p)) != "GET" || !far_page::may(&far.name) {
                return self.far_says(args, &wants(0, None), Err(Lacks::Shut));
            }
            // A page that lies here cannot fetch a file, not even its own. This one is sent to where nothing is, and that is
            // another's, so it does not even read the no.
            let nowhere = [COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST]
                .contains(&kind)
                .then(|| far_page::address(Uuid::nil(), "no"));
            if let Some(right) = nowhere.as_ref().or(far.right.as_ref()) {
                // Its own host. What came from there is another's to the page, so it shows it and cannot read it.
                let head = HSTRING::from(format!("Location: {right}\r\nCache-Control: no-store"));
                let Some(engine) = self.made_by() else { return Ok(()) };
                return args.SetResponse(&engine.CreateWebResourceResponse(None, 302, w!("Found"), &head)?);
            }
            let no = self.far.count.get() + 1;
            self.far.count.set(no);
            let wants = wants(no, part(&read(|p| request.Headers()?.GetHeader(w!("Range"), p))));
            self.far.tasks.borrow_mut().insert(no, (args.clone(), args.GetDeferral()?, wants.clone()));
            self.tell(News::Wants(wants));
            Ok(())
        }
    }

    pub fn far_gives(self: &Rc<Self>, no: u64, got: std::result::Result<Part, Lacks>) {
        let task = self.far.tasks.borrow_mut().remove(&no);
        if let Some((args, wait, wants)) = task {
            _ = self.far_says(&args, &wants, got);
            // SAFETY: a live object on its own thread, told once.
            _ = unsafe { wait.Complete() };
        }
    }

    fn far_says(
        &self,
        args: &ICoreWebView2WebResourceRequestedEventArgs,
        wants: &Wants,
        got: std::result::Result<Part, Lacks>,
    ) -> Result<()> {
        let Some(engine) = self.made_by() else { return Ok(()) };
        let it = says(wants, got);
        let head: Vec<_> = it.head.iter().map(|(name, what)| format!("{name}: {what}")).collect();
        let (word, head) = (HSTRING::from(it.word), HSTRING::from(head.join("\r\n")));
        // SAFETY: live objects on their own thread. The system copies the bytes.
        unsafe {
            let bytes = SHCreateMemStream(Some(&it.bytes));
            args.SetResponse(&engine.CreateWebResourceResponse(bytes.as_ref(), it.code.into(), &word, &head)?)
        }
    }
}
