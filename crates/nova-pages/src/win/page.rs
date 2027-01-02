//! One page: a WebView2 control without a window of its own, drawn into a visual that the window gives it.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use nova_model::far_page;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{E_FAIL, HGLOBAL, HWND, POINT, RECT};
use windows::Win32::Graphics::DirectComposition::{IDCompositionDevice, IDCompositionVisual};
use windows::Win32::Storage::FileSystem::MoveFileW;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, Owned, PWSTR, Result, w};

use super::both::{DRAWS, IS_PAPER, Page, Timer, any_renews, lies_in};
use super::{Chord, Engine, wishes};
use crate::line::Board;
use crate::times::{FIRST_SEEN, Worked};
use crate::{
    Button, Dialog, Does, Download, May, Mouse, News, OUT_OF_SIGHT, Place, Profile, Turn, Watch, origin_of, site_of,
};

/// The background of a page before it has drawn, so a new page never flashes white.
fn before_first_paint() -> COREWEBVIEW2_COLOR {
    let grey = crate::ground();
    COREWEBVIEW2_COLOR { A: 255, R: grey, G: grey, B: grey }
}

/// So long after its first no Windows is asked once more whether a page may sleep.
const ASKS_AGAIN: Duration = Duration::from_secs(3);

/// So long after a page began to come it is asked whether it is there, when the engine has not said so, and then again.
const ASKS_WHETHER_THERE: Duration = Duration::from_secs(5);

/// What a site counts on when it says nothing about its background.
const PAPER: COREWEBVIEW2_COLOR = COREWEBVIEW2_COLOR { A: 255, R: 255, G: 255, B: 255 };

/// A field for a file need not stand anywhere in a document, or stands in a part that nobody sees into. Then only who reads
/// what was chosen shows that something was. The two at the end hand files over without a field.
const TAKES_A_FILE: &str = "(() => { const seen = new WeakSet(), tells = (it) => { if (it?.length && !seen.has(it)) { seen.add(it); globalThis.novaTakes?.(''); } return it; };
  const field = globalThis.HTMLInputElement?.prototype, files = field && Object.getOwnPropertyDescriptor(field, 'files'); if (!files?.get) return;
  Object.defineProperty(field, 'files', { ...files, get: new Proxy(files.get, { apply: (does, on, args) => tells(Reflect.apply(does, on, args)) }) });
  for (const name of ['showOpenFilePicker', 'showDirectoryPicker']) if (globalThis[name]) globalThis[name] = new Proxy(globalThis[name], { apply(does, on, args) {
    const all = Reflect.apply(does, on, args); all.then((it) => tells([it].flat()), () => {}); return all } }) })()";
/// Says when a site wants a passkey or a security key. This one has to stand in the page's own world.
const ASKS_FOR_A_KEY: &str = "(() => { const all = globalThis.CredentialsContainer?.prototype; if (!all) return;
  for (const name of ['get', 'create']) all[name] = new Proxy(all[name], { apply(does, on, args) {
    if (args[0]?.publicKey && args[0].mediation !== 'conditional') globalThis.novaKey?.('');
    return Reflect.apply(does, on, args) } }) })()";

pub type Reply = Box<dyn FnOnce(std::result::Result<Value, String>)>;
/// Called once all that a site kept is gone.
pub type Gone = Box<dyn FnOnce()>;

/// What a page has on Windows beside what each has.
#[derive(Default)]
pub struct Own {
    pub watch: Cell<Option<Watch>>,
    /// The picture that was seen last, until the engine hears that the next one may come.
    pub frame: Cell<Option<i64>>,
    /// The next picture is the one of a page that came to rest.
    pub last: Cell<bool>,
    /// Where the file lies that it shows. A page that shows none has an empty one.
    folder: RefCell<String>,
    /// What it goes to now is the answer to something that is sent.
    posts: Cell<bool>,
    /// The addresses where something was sent to.
    answers: RefCell<HashSet<String>>,
    /// The name that the engine gave to the script which brings back what the site kept.
    gives: RefCell<Option<String>>,
    /// It asked for its control and has none yet.
    starting: Cell<bool>,
    control: RefCell<Option<Rc<Control>>>,
    /// The page that wants this one as its new window, and waits for it.
    opener: RefCell<Option<(ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2Deferral)>>,
    dialog: RefCell<Option<(ICoreWebView2ScriptDialogOpeningEventArgs, ICoreWebView2Deferral)>>,
    /// What it wants of the person and waits for, and what they did not let it do.
    pub wishes: RefCell<Vec<wishes::Asked>>,
    pub refused: RefCell<Vec<(String, May)>>,
    /// The engine's name of the page's own frame.
    pub main: RefCell<String>,
    /// Its loads wait for a word of `goes_there`.
    watched: Cell<bool>,
    /// Where it was not let go, until the engine has given up that very load, by its number. A page that is closed before then lets
    /// the request go on, so a run hears of it only afterwards.
    stops: RefCell<Option<(u64, String, bool)>>,
    /// Where it starts again with other sign-ins, as soon as the engine has given up the load that led there, by its number if
    /// that one is known.
    next: RefCell<Option<(Option<u64>, String)>>,
    /// What it was let do since this document came, each site in it with its own.
    pub given: RefCell<Vec<(String, May)>>,
    /// The person silenced it.
    silent: Cell<bool>,
    /// What loads now is only the engine's word that it could not.
    broken: Cell<bool>,
    /// The button, whether to open in front, and when the person last pressed or released it.
    in_tab: Cell<Option<(Button, bool, Instant)>>,
    /// The addresses it came by, the last one first to go back to. The engine knows them until the page is put away, then
    /// they are `older`.
    past: RefCell<Vec<String>>,
    /// The same for the way forward again, the last one first to go to, and `newer` once it was put away.
    coming: RefCell<Vec<String>>,
    pub newer: RefCell<Vec<String>>,
    /// It goes to one of those now.
    beyond: RefCell<Option<Beyond>>,
    /// The engine is told that what it shows is the only one it knows: the others stand in the two lists.
    forgets: Cell<bool>,
    /// What its program had in memory when it fell asleep.
    weight: Cell<u64>,
    /// It was sent away to hear whether it would go, and stopped at the door.
    stopped: Cell<bool>,
    /// The engine was told that it needs less now.
    less: Cell<bool>,
    pub far: super::brings::Waits,
    /// Windows did not let it sleep the last time.
    stayed: Cell<bool>,
    /// A document came, and nobody has said yet that it is loaded.
    comes: Cell<bool>,
    /// The page itself said that it is. The engine can say it a moment later.
    said_itself: Cell<bool>,
    /// Where it went last, and whether that did not come. The engine then tries again by itself, and nobody is told of it
    /// until something comes.
    missed: RefCell<(String, bool)>,
    /// It loads once more for the engine's own page about a site that proves nothing: only there can one go on.
    warns: Cell<bool>,
}

/// And under which name it comes down, which is no other's.
pub type File = (ICoreWebView2DownloadOperation, PathBuf);

struct Control {
    by: ICoreWebView2CompositionController,
    controller: ICoreWebView2Controller3,
    view: ICoreWebView2_11,
    engine: ICoreWebView2Environment10,
    /// The page has let go of it, and hears nothing of it any more, also where it stays for a moment.
    cut: Rc<Cell<bool>>,
    seat: RefCell<Option<Seat>>,
    /// It is as large as its place in the window is or was.
    fits: Cell<bool>,
    find: RefCell<Option<ICoreWebView2Find>>,
}

/// A page's place in the window's picture.
struct Seat {
    device: IDCompositionDevice,
    under: IDCompositionVisual,
    own: IDCompositionVisual,
    /// How large its points are, and how much smaller all of it is drawn. Nothing before it was told.
    told: Option<(f64, f64)>,
}

impl Page {
    fn control(&self) -> Option<Rc<Control>> {
        self.control.borrow().clone()
    }

    pub fn view(&self) -> Option<ICoreWebView2_11> {
        Some(self.control()?.view.clone())
    }

    /// The engine that it lives in.
    pub fn made_by(&self) -> Option<ICoreWebView2Environment10> {
        Some(self.control()?.engine.clone())
    }

    /// What one sees in it, whatever is on its way.
    pub fn source(&self) -> String {
        // SAFETY: a live view on its own thread.
        self.control().map(|c| read(|p| unsafe { c.view.Source(p) })).unwrap_or_default()
    }

    /// It has no control and wants one.
    pub fn waits(&self) -> bool {
        self.control.borrow().is_none() && !self.starting.get() && !self.away.get()
    }

    /// Nobody waits for an answer in it, it does not fill the screen, and the engine is not making it just now.
    pub fn is_free(&self) -> bool {
        // SAFETY: a live view on its own thread.
        let fills = |c: &Control| ask(|is| unsafe { c.view.ContainsFullScreenElement(is) }).as_bool();
        !self.lent()
            && !self.busy()
            && !self.starting.get()
            && self.opener.borrow().is_none()
            && self.dialog.borrow().is_none()
            && self.wishes.borrow().is_empty()
            && !self.control().is_some_and(|control| fills(&control))
    }

    /// Where it is in the window.
    pub fn room(&self) -> Option<[i32; 4]> {
        self.place.get().map(|p| p.room)
    }

    /// How large a point is there.
    pub fn scale(&self) -> f64 {
        self.place.get().map_or(1.0, |p| p.scale)
    }

    // Coming and going.

    pub fn start(self: &Rc<Self>, engine: &ICoreWebView2Environment10) {
        let Some(inner) = self.up.upgrade().filter(|_| self.waits()) else { return };
        let shut = self.address.borrow().as_deref().is_some_and(crate::shut::is_shut);
        if shut && !shuts(&inner.data, &inner.shut_began) {
            return self.tell(News::Failed(NOT_SHUT.into()));
        }
        self.apart.set(shut);
        let profile = if shut { SHUT.into() } else { profile_name(self.uses()) };
        self.starting.set(true);
        let (page, made_by) = (self.same_profile(), engine.clone());
        let done = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, by| {
            let made = result.and_then(|()| by.ok_or_else(windows::core::Error::empty));
            let Some(page) = page().filter(|page| page.starting.get()) else {
                // It was closed meanwhile.
                if let Ok(by) = made {
                    // SAFETY: a live controller on its own thread.
                    unsafe { by.cast::<ICoreWebView2Controller>()?.Close()? };
                }
                return Ok(());
            };
            page.starting.set(false);
            if let Err(why) = made.and_then(|by| page.made(by, made_by)) {
                page.tell(News::Failed(why.message()));
            }
            Ok(())
        }));
        // SAFETY: the engine lives on this thread.
        let asked = unsafe {
            engine.CreateCoreWebView2ControllerOptions().and_then(|options| {
                options.SetProfileName(&HSTRING::from(profile))?;
                engine.CreateCoreWebView2CompositionControllerWithOptions(inner.own, &options, &done)
            })
        };
        if let Err(why) = asked {
            self.starting.set(false);
            self.tell(News::Failed(why.message()));
        }
    }

    fn made(self: &Rc<Self>, by: ICoreWebView2CompositionController, engine: ICoreWebView2Environment10) -> Result<()> {
        // SAFETY: everything is made and used on the window's thread.
        unsafe {
            let controller: ICoreWebView2Controller3 = by.cast()?;
            let view: ICoreWebView2_11 = controller.CoreWebView2()?.cast()?;
            let shut = self.address.borrow().as_deref().is_some_and(crate::shut::is_shut);
            if shut {
                // Only the engine knows where it really is.
                let place = view.cast::<ICoreWebView2_13>()?.Profile()?;
                if !is_off(Path::new(&read(|to| place.ProfilePath(to)))) {
                    return Err(windows::core::Error::new(E_FAIL, NOT_SHUT));
                }
            }
            controller.SetDefaultBackgroundColor(before_first_paint())?;
            controller.SetShouldDetectMonitorScaleChanges(false)?;
            controller.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
            let settings: ICoreWebView2Settings3 = view.Settings()?.cast()?;
            // The window shows what a page asks; nothing of ours is offered to a page.
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            // Nova says itself why a page did not come, and that of the engine is the one of Edge.
            settings.SetIsBuiltInErrorPageEnabled(false)?;
            // Else the engine would write down names and what else is typed. Nova keeps them itself, in the key store.
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
                settings.SetIsPasswordAutosaveEnabled(false)?;
                settings.SetIsGeneralAutofillEnabled(false)?;
            }
            let control = Rc::new(Control {
                by,
                controller,
                view,
                engine,
                cut: Rc::default(),
                seat: RefCell::new(None),
                fits: Cell::new(false),
                find: RefCell::new(None),
            });
            *self.control.borrow_mut() = Some(control.clone());
            self.less.set(false);
            self.listen(&control)?;
            if shut {
                let ready = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
                control.view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(crate::shut::TAKEN), &ready)?;
            }
            self.sit();
            // A small one says how high it is before it has a place, and the engine lays out only what it takes for seen. It
            // rests like any other.
            control.controller.SetIsVisible(self.awake() || shut)?;
            control.controller.SetZoomFactor(self.zoom.get())?;
        }
        self.attach("");
        self.gives.take();
        if let Some(source) = self.storage_back() {
            let page = Rc::downgrade(self);
            let made = move |made: std::result::Result<Value, String>| {
                if let (Some(page), Ok(made)) = (page.upgrade(), made) {
                    *page.gives.borrow_mut() = made["identifier"].as_str().map(str::to_owned);
                }
            };
            self.call("", "Page.addScriptToEvaluateOnNewDocument", &json!({ "source": source }), Box::new(made));
        }
        if self.lent() {
            self.lend(true);
        } else {
            self.believes();
        }
        // Calls are answered in order, so everything above is in force before the page starts.
        let page = Rc::downgrade(self);
        self.call(
            "",
            "Page.enable",
            &json!({}),
            Box::new(move |_| {
                if let Some(page) = page.upgrade() {
                    page.begin()
                }
            }),
        );
        Ok(())
    }

    pub fn gives_no_more(&self) {
        if let Some(it) = self.gives.take() {
            self.fire("", "Page.removeScriptToEvaluateOnNewDocument", &json!({ "identifier": it }));
        }
    }

    pub fn begin(self: &Rc<Self>) {
        let Some(control) = self.control() else { return };
        if self.waits_for_extensions(&control.view) {
            return;
        }
        if let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) {
            let leaves = inner.leaves.take();
            if !leaves.is_empty() {
                self.forgets_all(leaves);
            }
        }
        // SAFETY: live objects on their own thread.
        unsafe {
            if let Some((args, wait)) = self.opener.take() {
                let _ = args.SetNewWindow(&control.view);
                let _ = args.SetHandled(true);
                let _ = wait.Complete();
                self.asks_its_name();
            } else if let Some(address) = self.address.borrow().clone() {
                self.shared.note(|board| board.loading = true);
                self.navigate(&control, &address);
            }
        }
        self.shared.note(|board| board.open = true);
        self.cast();
        if !self.awake() {
            self.rest();
        }
        self.tell(News::Ready);
    }

    /// Sets up one DevTools conversation: Nova's corner in every new document, and the frames of other sites.
    fn attach(self: &Rc<Self>, session: &str) {
        self.fire(session, "Page.enable", &json!({}));
        let inside = concat!("globalThis.novaComes = true;", include_str!("../inside.js"));
        let inside = json!({ "source": inside, "worldName": "nova", "runImmediately": true });
        self.fire(session, "Page.addScriptToEvaluateOnNewDocument", &inside);
        self.hears_loads(session);
        let frames = json!({
            "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true, "filter": [{ "type": "iframe" }],
        });
        self.fire(session, "Target.setAutoAttach", &frames);
        self.signals(session);
        if session.is_empty() {
            self.watched.set(false);
            // A new engine has another name for it. With the old one every document here would count as one within the page.
            self.main.take();
            // A window that a page opened gets another document of its own in `begin`, with another name.
            if self.opener.borrow().is_none() {
                self.asks_its_name();
            }
            if self.profile != Profile::Mine || self.shared.board().nobody.is_some() {
                self.watches();
            }
        } else if self.watched.get() {
            self.asks_first(session);
        }
        self.fire(
            session,
            "Page.addScriptToEvaluateOnNewDocument",
            &json!({ "source": ASKS_FOR_A_KEY, "runImmediately": true }),
        );
        self.fire(
            session,
            "Page.addScriptToEvaluateOnNewDocument",
            &json!({ "source": TAKES_A_FILE, "runImmediately": true }),
        );
    }

    /// Without it a frame that loads before the page itself has loaded anything would count as the page.
    fn asks_its_name(self: &Rc<Self>) {
        let page = Rc::downgrade(self);
        let is_called = move |tree: std::result::Result<Value, String>| {
            let id = tree.ok().and_then(|it| it["frameTree"]["frame"]["id"].as_str().map(str::to_owned));
            if let (Some(page), Some(id)) = (page.upgrade(), id)
                && page.main.borrow().is_empty()
            {
                *page.main.borrow_mut() = id;
            }
        };
        self.call("", "Page.getFrameTree", &json!({}), Box::new(is_called));
    }

    /// Whatever a page of an agent loads as a document, and each frame in it, waits until `goes_there` has spoken. The engine
    /// asks a site already while `NavigationStarting` is being answered, a site that it is sent on to as well, and an address
    /// that does something has done so then.
    pub fn watches(&self) {
        if self.control().is_some() && !self.watched.replace(true) {
            self.asks_first("");
            let frames = self.shared.board().sessions.clone();
            frames.iter().for_each(|it| self.asks_first(it));
        }
    }

    fn asks_first(&self, session: &str) {
        let documents = json!([{ "urlPattern": "*", "resourceType": "Document", "requestStage": "Request" }]);
        self.fire(session, "Fetch.enable", &json!({ "patterns": documents }));
    }

    /// `next` of a load that is not to be: it starts again there, once.
    fn gives_way(&self, address: String, load: Option<u64>) {
        if !self.moving.get() {
            self.sets_out();
        } else if self.next.borrow().is_none() {
            // It is on its way already.
            return;
        }
        *self.next.borrow_mut() = Some((load, address));
    }

    fn starts_again(&self) {
        if let (Some((_, address)), Some(inner)) = (self.next.take(), self.up.upgrade()) {
            inner.jobs.push(crate::line::Job::Elsewhere { page: self.id, address });
        }
    }

    fn goes_there(self: &Rc<Self>, session: &str, what: &Value) {
        let (id, request) = (&what["requestId"], &what["request"]);
        let whole = session.is_empty()
            && what["frameId"].as_str().is_none_or(|it| self.main.borrow().is_empty() || *self.main.borrow() == it);
        let posts = request["method"] != "GET";
        // The engine keeps apart what stands behind the `#`.
        let to = [&request["url"], &request["urlFragment"]].map(|it| it.as_str().unwrap_or_default()).concat();
        let to = &*to;
        if whole && self.shared.board().stops(to, posts) {
            let (shared, to) = (self.shared.clone(), to.to_owned());
            let fails = json!({ "requestId": id, "errorReason": "Aborted" });
            // As in `stops`: heard of once the request is gone.
            let gone = move |_| drop(shared.note(|board| board.may_go(&to, posts)));
            self.call("", "Fetch.failRequest", &fails, Box::new(gone));
        } else if whole && self.is_elsewhere(to) {
            self.gives_way(to.to_owned(), None);
            let page = Rc::downgrade(self);
            let fails = json!({ "requestId": id, "errorReason": "Aborted" });
            // A page that is closed before then lets the request go on.
            let gone = move |_| page.upgrade().iter().for_each(|page| page.starts_again());
            self.call("", "Fetch.failRequest", &fails, Box::new(gone));
        } else if !whole && site_of(to).is_some() && !self.may_hold(to) {
            // What is of no site asks nobody, and `FrameNavigationStarting` has the word there.
            self.fire(session, "Fetch.failRequest", &json!({ "requestId": id, "errorReason": "Aborted" }));
        } else {
            self.fire(session, "Fetch.continueRequest", &json!({ "requestId": id }));
        }
    }

    /// What was typed can stand in the next address, and on a busy computer that comes here before the word of it. The engine
    /// answers behind what it had to say, so this address is told then. Any other one at once.
    pub fn after_a_form(self: &Rc<Self>, address: String, told: String) -> Option<String> {
        if !self.shared.board().may_hold_more(&address, self.signing.borrow().form) {
            return Some(told);
        }
        let page = Rc::downgrade(self);
        let tells = move |_| {
            // Where it went on since, that address is told by itself.
            if let Some(page) = page.upgrade().filter(|page| page.at() == address) {
                let told = page.shared.board().clean(&address);
                page.tell(News::Address(told));
            }
        };
        self.call("", "Page.getNavigationHistory", &json!({}), Box::new(tells));
        None
    }

    /// What Nova's scripts in the page can say to us. The engine forgets these when a page moves to another process, so
    /// each new document gets them again; the scripts look for them only when they have something to say.
    fn signals(&self, session: &str) {
        for signal in [
            json!({ "name": "novaTyped", "executionContextName": "nova" }),
            json!({ "name": "novaSigns", "executionContextName": "nova" }),
            json!({ "name": "novaLogs", "executionContextName": "nova" }),
            json!({ "name": "novaKey" }),
            json!({ "name": "novaTakes" }),
        ] {
            self.fire(session, "Runtime.addBinding", &signal);
        }
    }

    /// `loading` as in `empties`.
    pub fn closes(&self, loading: bool) {
        self.starting.set(false);
        self.next.take();
        self.forgets_wishes();
        self.empties(loading);
        // SAFETY: live objects on their own thread, or ones that say no.
        unsafe {
            let waits = self.opener.take().map(|o| o.1).into_iter().chain(self.dialog.take().map(|d| d.1));
            for wait in waits.chain(self.far.clear()) {
                let _ = wait.Complete();
            }
            // What still waits would go on without us.
            if self.watched.get() {
                self.fire("", "Page.stopLoading", &json!({}));
            }
            self.renews_no_more();
            if let Some(control) = self.control.take() {
                control.stand_up();
                control.cut.set(true);
                match self.up.upgrade().filter(|_| self.has_my_store() && !any_renews()) {
                    Some(inner) => inner.closes_last(&control.view, &control.controller),
                    None => _ = control.controller.Close(),
                }
            }
        }
    }

    fn died(self: &Rc<Self>, words: &str) {
        self.loses();
        self.shared.note(|board| {
            board.sessions.clear();
            board.document += 1;
            board.dialog = None;
        });
        self.dialog.take();
        self.forgets_wishes();
        if let Some(inner) = self.up.upgrade() {
            inner.finish(self, crate::End::Gone);
        }
        self.comes_back(words);
    }

    // Being seen, and sleeping.

    /// Nobody asks for it here yet.
    pub fn program(&self) -> Option<i32> {
        None
    }

    pub fn worked(&self) -> Option<std::time::Duration> {
        None
    }

    pub fn has_program(&self) -> bool {
        self.control().is_some()
    }

    /// What its program has worked since it was asked for the first time.
    pub fn work_so_far(self: &Rc<Self>, done: impl Fn(&Rc<Self>, Worked) + 'static) {
        self.fire("", "Performance.enable", &json!({}));
        let page = self.clone();
        let reply = move |all: std::result::Result<Value, String>| {
            let all = all.unwrap_or_default();
            let all = all["metrics"].as_array().into_iter().flatten();
            let time = all.filter(|it| it["name"] == "TaskDuration").find_map(|it| it["value"].as_f64());
            let time = Duration::try_from_secs_f64(time.unwrap_or_default()).unwrap_or_default();
            done(&page, Worked { program: 0, time });
        };
        self.call("", "Performance.getMetrics", &json!({}), Box::new(reply));
    }

    /// When there was something to see, from the beginning of its document on.
    pub fn first_seen(self: &Rc<Self>, done: impl Fn(&Rc<Self>, Option<Duration>) + 'static) {
        self.fire("", "Performance.disable", &json!({}));
        let page = self.clone();
        let reply = move |at: std::result::Result<Value, String>| {
            let at = at.unwrap_or_default()["result"]["value"].as_f64();
            done(&page, at.and_then(|at| Duration::try_from_secs_f64(at / 1000.0).ok()));
        };
        let ask = json!({ "expression": FIRST_SEEN, "returnByValue": true });
        self.call("", "Runtime.evaluate", &ask, Box::new(reply));
    }

    /// What its program had in memory when it fell asleep. The engine takes a moment to say which one that is.
    pub fn weighs(&self) -> u64 {
        self.weight.get()
    }

    /// Asks for it. An engine that is too old to know gives none, and then only the number of pages counts.
    fn weigh(self: &Rc<Self>) {
        self.weight.set(0);
        let Some(control) = self.control() else { return };
        let (Ok(engine), Ok(view)) =
            (control.engine.cast::<ICoreWebView2Environment13>(), control.view.cast::<ICoreWebView2_20>())
        else {
            return;
        };
        // SAFETY: a live view on its own thread, here and below.
        let frame = ask(|id| unsafe { view.FrameId(id) });
        let page = self.same_profile();
        let done = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |_, all| {
            if let (Some(page), Some(all)) = (page(), all)
                && page.asleep.get().is_some()
            {
                page.weight.set(unsafe { weight_of(&all, frame) }.unwrap_or_default());
                page.up.upgrade().iter().for_each(|inner| inner.slept());
            }
            Ok(())
        }));
        let _ = unsafe { engine.GetProcessExtendedInfos(&done) };
    }

    /// Someone sees it, or an agent works with it, also while that thinks.
    pub fn needed(&self) -> bool {
        self.in_sight() || self.at_hand() || self.brings() || self.watch.get().is_some()
    }

    pub fn place(self: &Rc<Self>, place: Option<Place>) {
        let was = self.place.replace(place);
        if was == place {
            return;
        }
        // It only lies elsewhere: it is awake, and who listens is the same.
        if was.is_some() && place.is_some() && !self.away.get() {
            return self.sit();
        }
        self.shared.note(|board| board.seen = place.is_some() || self.watch.get().is_some());
        if place.is_some() && self.away.get() {
            return self.wake();
        }
        let Some(control) = self.control() else { return };
        if place.is_some() {
            self.sit();
            self.wake();
        } else {
            // SAFETY: a live controller on its own thread.
            let drawn = ask(|it| unsafe { control.controller.IsVisible(it) }).as_bool();
            let sat = was.is_some_and(|was| !was.small);
            if let Some(inner) = self.up.upgrade().filter(|_| drawn && sat && self.has_last_look()) {
                let _ = control.leaves(inner.own);
                inner.timer(self.id, Timer::Left, DRAWS);
                self.looks_once_more();
            } else {
                self.goes_out_of_sight();
            }
            self.rest();
        }
        if let Some(inner) = self.up.upgrade() {
            inner.listen();
        }
    }

    /// Nobody has it in the window any more, and what they saw is kept or never comes.
    pub fn goes_out_of_sight(&self) {
        let (Some(control), Some(inner)) = (self.control().filter(|_| !self.placed()), self.up.upgrade()) else {
            return;
        };
        inner.stop_timer(self.id, Timer::Left);
        self.sit();
        // SAFETY: a live controller on its own thread.
        let _ = unsafe { control.controller.SetIsVisible(self.awake()) };
        if !self.awake() {
            self.needs_less(true);
        }
    }

    pub fn sit(&self) {
        let (Some(control), Some(inner)) = (self.control(), self.up.upgrade()) else { return };
        let sat = match self.place.get() {
            Some(place) => control.sit(&place, inner.window, inner.own),
            // One that somebody left keeps its size. In another one it may be shorter, and that cuts how far it was scrolled.
            None if control.fits.get() && self.is_persons() && !self.lent() => control.leaves(inner.own),
            None => control.stay_out_of_sight(inner.own, self.out_of_sight()),
        };
        if let Err(why) = sat {
            self.tell(News::Failed(why.message()));
        }
    }

    /// The engine takes from a page out of sight what it can do without: 200 MB of five heavy ones, seconds before they
    /// sleep, and the way back is as quick (`tests/pages/rest.rs`, 27 December).
    fn needs_less(&self, on: bool) {
        if self.less.replace(on) != on
            && let Some(control) = self.control()
            && let Ok(view) = control.view.cast::<ICoreWebView2_19>()
        {
            let level = if on {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            // SAFETY: a live view on its own thread.
            let _ = unsafe { view.SetMemoryUsageTargetLevel(level) };
        }
    }

    /// What the engine itself says of that, for the tests.
    #[cfg(debug_assertions)]
    pub fn has_less(&self) -> Option<bool> {
        let view = self.control()?.view.cast::<ICoreWebView2_19>().ok()?;
        // SAFETY: as above.
        Some(ask(|level| unsafe { view.MemoryUsageTargetLevel(level) }) == COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)
    }

    pub fn wakes(&self, slept: bool) {
        let Some(control) = self.control() else { return };
        // SAFETY: a live controller on its own thread.
        unsafe {
            if slept {
                let _ = control.view.Resume();
            }
            self.needs_less(false);
            let _ = control.controller.SetIsVisible(true);
        }
        if slept {
            self.waits_until_there();
        }
        #[cfg(debug_assertions)]
        super::TOLD.set(super::TOLD.get() + 1);
    }

    fn waits_until_there(&self) {
        if let Some(inner) = self.up.upgrade().filter(|_| self.comes.get()) {
            inner.timer(self.id, Timer::There, ASKS_WHETHER_THERE);
        }
    }

    /// Now and then the engine shows a page and never says that it is loaded (30 December, WebView2 on Windows Server). So
    /// the page itself is asked, and until it is whole again and again. One that sleeps is asked when it wakes.
    pub fn asks_whether_there(self: &Rc<Self>) {
        if !self.comes.get() || self.asleep.get().is_some() {
            return;
        }
        let (page, document) = (self.same_profile(), self.shared.board().document);
        let ask = json!({ "expression": "document.readyState", "returnByValue": true });
        self.call(
            "",
            "Runtime.evaluate",
            &ask,
            Box::new(move |found| {
                let Some(page) = page().filter(|it| it.comes.get() && it.shared.board().document == document) else {
                    return;
                };
                if cfg!(debug_assertions) {
                    eprintln!("{:?} is not said to be loaded, and says {found:?}", page.id);
                }
                match found {
                    Ok(it) if it["result"]["value"] == "complete" => {
                        page.said_itself.set(true);
                        page.is_there(!page.broken.get());
                    }
                    Ok(_) => page.waits_until_there(),
                    // Its program is gone, and with the next one it begins anew.
                    Err(_) => {}
                }
            }),
        );
    }

    /// All of it is loaded, or what failed is said.
    fn is_there(self: &Rc<Self>, ok: bool) {
        self.comes.set(false);
        if let Some(inner) = self.up.upgrade() {
            inner.stop_timer(self.id, Timer::There);
        }
        self.shared.note(|board| board.loading = false);
        self.stays();
        self.waits_for_site();
        self.tell(News::Loaded { ok });
    }

    pub fn sleep(self: &Rc<Self>) {
        let Some(control) = self.control() else { return };
        if self.awake() || self.asleep.get().is_some() {
            return;
        }
        // SAFETY: a live view on its own thread.
        unsafe {
            let playing =
                control.view.cast::<ICoreWebView2_8>().is_ok_and(|v| ask(|p| v.IsDocumentPlayingAudio(p)).as_bool());
            // An agent is in the middle of something where it typed and did not send.
            let writes = self.lent() && self.typed.get().0;
            let (listens, loading) = (!self.listens().is_empty(), self.shared.board().loading);
            if playing || writes || listens || loading {
                if cfg!(debug_assertions) {
                    let id = self.id;
                    eprintln!(
                        "{id:?} stays awake: sound {playing}, words {writes}, listens {listens}, loads {loading}"
                    );
                }
                return self.rest();
            }
        }
        let page = self.same_profile();
        self.keep(move |small| {
            let Some(page) = page().filter(|page| !page.awake() && page.asleep.get().is_none()) else { return };
            if small { page.rest() } else { page.suspends() }
        });
    }

    fn suspends(self: &Rc<Self>) {
        let Some(control) = self.control() else { return };
        #[cfg(debug_assertions)]
        if let Some(left) = super::SAYS_NO.get().checked_sub(1) {
            super::SAYS_NO.set(left);
            return self.stays_awake("said by a test");
        }
        // SAFETY: a live view on its own thread.
        unsafe {
            let _ = control.controller.SetIsVisible(false);
            self.needs_less(true);
            let page = self.same_profile();
            let asked = control.view.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(move |how, done| {
                if let Some(page) = page() {
                    if page.awake() {
                        page.wake();
                    } else if done {
                        page.stayed.set(false);
                        page.sleeps();
                        page.weigh();
                    } else {
                        page.stays_awake(&format!("{how:?}"));
                    }
                }
                Ok(())
            })));
            // Then nobody calls back.
            if let Err(why) = asked {
                self.stays_awake(&why.message());
            }
        }
    }

    /// Windows says no. Something is going on there, or it was only a bad moment: so it is asked once more soon, and after
    /// that as late as ever.
    fn stays_awake(&self, why: &str) {
        if cfg!(debug_assertions) {
            eprintln!("Windows does not let {:?} sleep: {why}", self.id);
        }
        if self.stayed.replace(!self.stayed.get()) {
            self.rest();
        } else if let Some(inner) = self.up.upgrade() {
            inner.timer(self.id, Timer::Rest, ASKS_AGAIN);
        }
    }

    /// Remembers what a page would lose when it is put away. `then` hears whether a film of it stands in the small picture
    /// over other windows.
    pub fn keep(self: &Rc<Self>, then: impl FnOnce(bool) + 'static) {
        let page = self.same_profile();
        self.call(
            "",
            "Page.getNavigationHistory",
            &json!({}),
            Box::new(move |history| {
                let (Some(page), Ok(history)) = (page(), history) else { return };
                let (past, _, mut coming) = ways(&history);
                coming.reverse();
                (*page.past.borrow_mut(), *page.coming.borrow_mut()) = (past, coming);
            }),
        );
        let (page, kept) = (self.same_profile(), self.let_go.get());
        let ask = format!(
            "({{ origin: location.origin, all: {{ ...sessionStorage }}, small: !!document.pictureInPictureElement, \
             paper: {IS_PAPER} }})"
        );
        self.call(
            "",
            "Runtime.evaluate",
            &json!({ "expression": ask, "returnByValue": true }),
            Box::new(move |found| {
                let found = found.map(|mut found| found["result"]["value"].take()).unwrap_or_default();
                let small = found["small"] == true;
                let Some(page) = page() else { return then(small) };
                page.paper.set(page.paper.get() || found["paper"] == true);
                if page.let_go.get() == kept {
                    page.keeps(found);
                }
                let its = page.same_profile();
                page.corner("nova.place()", move |place| {
                    let its = its().filter(|page| page.let_go.get() == kept);
                    its.iter().for_each(|page| page.sleeps_at(place.clone()));
                    then(small);
                });
            }),
        );
    }

    pub fn forget_position(&self) {
        self.past.take();
        self.coming.take();
    }

    /// An agent that leaves means it. For the person the engine asks the site first.
    pub fn put_away(self: &Rc<Self>) {
        if !self.may_be_put_away() {
            return;
        }
        if self.is_persons() {
            self.asks_to_go();
        } else {
            self.ends();
        }
    }

    /// `done` when it runs again, for this and for nothing else, with whether the computer has a connection.
    pub fn stirs(self: &Rc<Self>, done: impl FnOnce(bool) + 'static) {
        let Some(control) = self.control() else { return };
        // SAFETY: a live view on its own thread.
        let _ = unsafe { control.view.cast::<ICoreWebView2_3>().and_then(|view| view.Resume()) };
        let online = move |said: std::result::Result<Value, String>| {
            done(said.unwrap_or_default()["result"]["value"] != json!(false));
        };
        self.call("", "Runtime.evaluate", &json!({ "expression": "navigator.onLine" }), Box::new(online));
    }

    /// It is sent away, and stopped at the door when its site lets it go.
    pub fn asks_its_site(&self) -> bool {
        // SAFETY: as above.
        self.control().is_some_and(|control| unsafe { control.view.Navigate(w!("about:blank")) }.is_ok())
    }

    pub fn gone(self: &Rc<Self>) {
        if self.may_be_put_away() {
            self.ends();
        } else {
            self.sleeps_on();
        }
    }

    /// It asked back or cannot go now, and sleeps on as it is.
    pub fn sleeps_on(&self) {
        if self.asleep.get().is_some()
            && let Some(control) = self.control().filter(|_| !self.awake())
        {
            let ready = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            // SAFETY: as above.
            unsafe {
                let _ = control.controller.SetIsVisible(false);
                let _ = control.view.TrySuspend(&ready);
            }
        }
    }

    /// The engine of Windows gives its way back to nobody.
    pub fn was(&self) -> Option<Was> {
        None
    }

    pub fn comes_as(&self, was: Was) {
        match was {}
    }

    /// Ends the program that draws it. It stays where it is and loads again when someone wants it, or now if someone does.
    pub fn ends(self: &Rc<Self>) {
        self.loses();
        self.away.set(true);
        self.takes_back();
        self.older.borrow_mut().extend(self.past.take());
        self.newer.borrow_mut().extend(self.coming.take());
        self.shut();
        if self.awake() {
            self.wake();
        }
    }

    pub fn moved(&self) {
        if self.placed() {
            // SAFETY: a live controller on its own thread.
            self.with(|c| drop(unsafe { c.controller.NotifyParentWindowPositionChanged() }));
        }
    }

    // The person's hand.

    pub fn mouse(&self, mouse: Mouse) {
        if let Does::Down(button) | Does::Double(button) = mouse.does {
            let tab = button == Button::Middle || button == Button::Left && mouse.ctrl;
            self.in_tab.set(tab.then(|| (button, mouse.shift, Instant::now())));
        } else if let Some((button, front, _)) = self.in_tab.get()
            && mouse.does == Does::Up(button)
        {
            // A link can open on release, however long the person held the button.
            self.in_tab.set(Some((button, front, Instant::now())));
        }
        let shrink = self.place.get().filter(|p| p.small).map_or(1.0, |p| shrink(&p));
        let point = POINT { x: (f64::from(mouse.at.0) / shrink) as i32, y: (f64::from(mouse.at.1) / shrink) as i32 };
        let mut keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE.0;
        for (on, key) in [
            (mouse.held[0], COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON),
            (mouse.held[1], COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_RIGHT_BUTTON),
            (mouse.held[2], COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_MIDDLE_BUTTON),
            (mouse.ctrl, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL),
            (mouse.shift, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT),
        ] {
            keys |= if on { key.0 } else { 0 };
        }
        let (down, double, up, side) = match mouse.does {
            Does::Down(b) | Does::Double(b) | Does::Up(b) => match b {
                Button::Left => (
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                    0,
                ),
                Button::Right => (
                    COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOWN,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOUBLE_CLICK,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP,
                    0,
                ),
                Button::Middle => (
                    COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOWN,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOUBLE_CLICK,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_UP,
                    0,
                ),
                Button::Back => (
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOWN,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOUBLE_CLICK,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_UP,
                    1,
                ),
                Button::Forward => (
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOWN,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOUBLE_CLICK,
                    COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_UP,
                    2,
                ),
            },
            _ => (
                COREWEBVIEW2_MOUSE_EVENT_KIND(0),
                COREWEBVIEW2_MOUSE_EVENT_KIND(0),
                COREWEBVIEW2_MOUSE_EVENT_KIND(0),
                0,
            ),
        };
        let (kind, data) = match mouse.does {
            Does::Move => (COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, 0),
            Does::Leave => (COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, 0),
            Does::Wheel(by) => (COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL, by as u32),
            Does::WheelAcross(by) => (COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL, by as u32),
            Does::Down(_) => (down, side),
            Does::Double(_) => (double, side),
            Does::Up(_) => (up, side),
        };
        // SAFETY: a live controller on its own thread.
        self.with(|c| {
            drop(unsafe { c.by.SendMouseInput(kind, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys), data, point) })
        });
    }

    pub fn focus(self: &Rc<Self>) {
        if self.is_behind_its_picture() {
            return;
        }
        // SAFETY: a live controller on its own thread.
        self.with(|c| drop(unsafe { c.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) }));
    }

    /// An agent works on a page that believes it has the keyboard, and gets no windows of the system in its way.
    pub fn lend(&self, on: bool) {
        self.believes();
        if on {
            self.no_wishes();
        }
        // As large as an agent counts on, and not as somebody left it. A picture of what they saw that is still on its way would
        // be of that.
        if on && !self.placed() {
            self.looks.set(self.looks.get() + 1);
            self.sit();
        }
        self.fire("", "Page.setInterceptFileChooserDialog", &json!({ "enabled": on }));
        // The system's window for a security key comes only for a person.
        self.fire("", if on { "WebAuthn.enable" } else { "WebAuthn.disable" }, &json!({}));
    }

    /// Without a window of its own in front it takes keys only when it believes it has the keyboard. One that stands in the
    /// window knows by itself, and shall not take a message for read because glass came over it.
    pub fn believes(&self) {
        let far = self.watch.get().is_some() && !self.placed();
        self.fire("", "Emulation.setFocusEmulationEnabled", &json!({ "enabled": far || self.lent() }));
    }

    // Going places.

    /// It was made before anybody had an address for it.
    pub fn gets(self: &Rc<Self>, address: &str) {
        self.wake();
        self.shared.note(|board| board.loading = true);
        self.go(address);
    }

    pub fn go(self: &Rc<Self>, address: &str) {
        self.asks_to_go.take();
        *self.address.borrow_mut() = Some(address.into());
        self.with(|c| self.navigate(c, address));
    }

    fn navigate(&self, control: &Control, address: &str) {
        self.missed.borrow_mut().1 = false;
        *self.folder.borrow_mut() = folder(address);
        self.far.goes_to(address);
        // SAFETY: a live view on its own thread.
        if let Err(why) = unsafe { control.view.Navigate(&HSTRING::from(address)) } {
            self.shared.note(|board| {
                board.begun += 1;
                board.loading = false;
                board.trouble = Some(why.message());
            });
            self.tell(News::Loaded { ok: false });
        }
    }

    pub fn step(self: &Rc<Self>, by: i32) {
        let back = by < 0;
        let Some(control) = self.control() else { return };
        // SAFETY: a live view on its own thread.
        let went = unsafe {
            if back && ask(|b| control.view.CanGoBack(b)).as_bool() {
                control.view.GoBack().is_ok()
            } else {
                !back && ask(|b| control.view.CanGoForward(b)).as_bool() && control.view.GoForward().is_ok()
            }
        };
        let list = if back { &self.older } else { &self.newer };
        let Some(to) = list.borrow().last().filter(|_| !went).cloned() else { return };
        let page = self.same_profile();
        let goes = move |history: std::result::Result<Value, String>| {
            let Some(page) = page() else { return };
            let (before, now, after) = ways(&history.unwrap_or_default());
            let now = now.or_else(|| page.address.borrow().clone()).unwrap_or_default();
            *page.beyond.borrow_mut() = Some(Beyond { back, to: to.clone(), before, now, after });
            page.steps_back.set(true);
            page.with(|c| page.navigate(c, &to));
        };
        self.call("", "Page.getNavigationHistory", &json!({}), Box::new(goes));
    }

    /// Where it went to one that the engine does not know any more, that one is here now.
    fn went_beyond(self: &Rc<Self>) {
        let Some(Beyond { back, before, now, mut after, .. }) = self.beyond.take() else { return };
        let (mut older, mut newer) = (self.older.borrow_mut(), self.newer.borrow_mut());
        if back {
            older.pop();
            after.reverse();
            newer.extend(after);
            newer.push(now);
        } else {
            newer.pop();
            older.extend(before);
            older.push(now);
        }
        drop((older, newer));
        self.forgets.set(true);
        let page = self.same_profile();
        let done = move |_| {
            if let Some(page) = page() {
                page.forgets.set(false);
                page.can_go();
            }
        };
        self.call("", "Page.resetNavigationHistory", &json!({}), Box::new(done));
    }

    fn can_go(&self) {
        let Some(control) = self.control().filter(|_| !self.forgets.get() && self.beyond.borrow().is_none()) else {
            return;
        };
        // SAFETY: a live view on its own thread.
        let (back, forward) =
            unsafe { (ask(|b| control.view.CanGoBack(b)).as_bool(), ask(|b| control.view.CanGoForward(b)).as_bool()) };
        if back {
            // It went on from where it came back to, and what lay before it then does not any more.
            self.newer.take();
        }
        let (back, forward) = (back || !self.older.borrow().is_empty(), forward || !self.newer.borrow().is_empty());
        self.tell(News::CanGo { back, forward });
    }

    /// No file, or one that lies where the one lies that this page shows. Nothing else of this computer is a page's to see.
    fn beside(&self, address: &str) -> bool {
        plain(address).is_none_or(|file| {
            let at = self.folder.borrow();
            !at.is_empty() && file.starts_with(&*at) && lies_in(on_disk(&file), on_disk(&at))
        })
    }

    /// Whether the engine draws its own pages, which are those of Edge, where one does not come. It counts from the next load.
    fn own_errors(&self, on: bool) {
        // SAFETY: as above.
        self.with(|c| drop(unsafe { c.view.Settings().and_then(|it| it.SetIsBuiltInErrorPageEnabled(on)) }));
    }

    pub fn reload(self: &Rc<Self>) {
        self.missed.borrow_mut().1 = false;
        self.with(|c| {
            // An address that was only a file left nothing here that could be loaded again.
            // SAFETY: as above.
            let blank = read(|p| unsafe { c.view.Source(p) }) == "about:blank";
            match self.address.borrow().clone().filter(|_| blank) {
                Some(address) => self.navigate(c, &address),
                // SAFETY: as above.
                None => drop(unsafe { c.view.Reload() }),
            }
        });
    }

    pub fn afresh(self: &Rc<Self>) {
        self.missed.borrow_mut().1 = false;
        self.with(|c| {
            // SAFETY: as above.
            match read(|p| unsafe { c.view.Source(p) }) == "about:blank" {
                true => self.reload(),
                false => self.fire("", "Page.reload", &json!({ "ignoreCache": true })),
            }
        });
    }

    pub fn print(&self) {
        // SAFETY: as above.
        self.with(|c| {
            drop(unsafe {
                c.view
                    .cast::<ICoreWebView2_16>()
                    .and_then(|view| view.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER))
            })
        });
    }

    pub fn save(&self) {
        let done = ShowSaveAsUICompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: as above.
        self.with(|c| drop(unsafe { c.view.cast::<ICoreWebView2_25>().and_then(|view| view.ShowSaveAsUI(&done)) }));
    }

    pub fn silence(self: &Rc<Self>, on: bool) {
        // A page that is put away has its sound no more, and is silent again when it comes back.
        self.silent.set(on);
        // SAFETY: as above.
        self.with(|c| drop(unsafe { c.view.cast::<ICoreWebView2_8>().and_then(|view| view.SetIsMuted(on)) }));
    }

    fn heard_now(&self, view: &ICoreWebView2) {
        // SAFETY: a live view on its own thread.
        if let Ok(view) = view.cast::<ICoreWebView2_8>() {
            let (plays, silent) = unsafe { (ask(|p| view.IsDocumentPlayingAudio(p)), ask(|s| view.IsMuted(s))) };
            self.tell(News::Sound { plays: plays.as_bool(), silent: silent.as_bool() });
        }
    }

    pub fn stop(self: &Rc<Self>) {
        // SAFETY: as above.
        self.with(|c| drop(unsafe { c.view.Stop() }));
    }

    pub fn zoom(self: &Rc<Self>, zoom: f64) {
        self.zoomed(zoom.clamp(0.25, 5.0));
        // SAFETY: as above.
        self.with(|c| drop(unsafe { c.controller.SetZoomFactor(self.zoom.get()) }));
    }

    pub fn find(self: &Rc<Self>, words: &str) {
        self.with(|c| {
            if let Err(why) = self.start_find(c, words) {
                self.tell(News::Failed(why.message()));
            }
        });
    }

    fn start_find(self: &Rc<Self>, control: &Control, words: &str) -> Result<()> {
        // SAFETY: live objects on their own thread.
        unsafe {
            let find = match &*control.find.borrow() {
                Some(find) => find.clone(),
                None => control.view.cast::<ICoreWebView2_28>()?.Find()?,
            };
            if control.find.borrow().is_none() {
                let count = |page: Weak<Self>| {
                    move |find: Option<ICoreWebView2Find>, _| {
                        if let (Some(find), Some(page)) = (find, page.upgrade()) {
                            let (at, of) = (ask(|v| find.ActiveMatchIndex(v)), ask(|v| find.MatchCount(v)));
                            page.tell(News::Found { at: at.max(0) as u32, of: of.max(0) as u32 });
                        }
                        Ok(())
                    }
                };
                let mut token = 0;
                let news = FindMatchCountChangedEventHandler::create(Box::new(count(Rc::downgrade(self))));
                find.add_MatchCountChanged(&news, &mut token)?;
                let news = FindActiveMatchIndexChangedEventHandler::create(Box::new(count(Rc::downgrade(self))));
                find.add_ActiveMatchIndexChanged(&news, &mut token)?;
                *control.find.borrow_mut() = Some(find.clone());
            }
            if words.is_empty() {
                return find.Stop();
            }
            let options = control.engine.cast::<ICoreWebView2Environment15>()?.CreateFindOptions()?;
            options.SetFindTerm(&HSTRING::from(words))?;
            options.SetSuppressDefaultFindDialog(true)?;
            options.SetShouldHighlightAllMatches(true)?;
            find.Start(&options, &FindStartCompletedHandler::create(Box::new(|_| Ok(()))))
        }
    }

    pub fn gives(&self) {
        self.tell(News::Gives(crate::Given::Page));
    }

    pub fn find_next(self: &Rc<Self>, back: bool) {
        self.with(|c| {
            if let Some(find) = &*c.find.borrow() {
                // SAFETY: as above.
                let _ = unsafe { if back { find.FindPrevious() } else { find.FindNext() } };
            }
        });
    }

    pub fn answer(self: &Rc<Self>, yes: bool, text: Option<&str>) {
        let Some((args, wait)) = self.dialog.take() else { return };
        self.shared.note(|board| board.dialog = None);
        // SAFETY: the dialog waits for exactly this.
        unsafe {
            if yes {
                if let Some(text) = text {
                    let _ = args.SetResultText(&HSTRING::from(text));
                }
                let _ = args.Accept();
            }
            let _ = wait.Complete();
        }
        self.tell(News::Asks(None));
    }

    /// In the page around the frame of a small page.
    pub fn runs_around(self: &Rc<Self>, does: &str) {
        self.wake();
        self.rest();
        self.fire("", "Runtime.evaluate", &json!({ "expression": does }));
    }

    pub fn picture(self: &Rc<Self>, done: Box<dyn FnOnce(Option<String>)>) {
        let shot = json!({ "format": "png" });
        self.call(
            "",
            "Page.captureScreenshot",
            &shot,
            Box::new(move |answer| done(answer.ok().and_then(|v| v["data"].as_str().map(Into::into)))),
        );
    }

    pub fn still(self: &Rc<Self>, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        // The engine draws nothing for a page that sleeps, and never says so.
        self.wake();
        self.rest();
        let done = Rc::new(Cell::new(Some(done)));
        let answer = done.clone();
        self.with(|c| {
            // SAFETY: a live view on its own thread; the stream lives until the answer is there.
            let asked = unsafe {
                CreateStreamOnHGlobal(HGLOBAL::default(), true).and_then(|to| {
                    let from = to.clone();
                    let ready = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                        let bytes = result.and_then(|()| {
                            from.Seek(0, STREAM_SEEK_SET, None)?;
                            drain(&from, 64 << 20)
                        });
                        answer.take().into_iter().for_each(|done| done(bytes.as_ref().ok().cloned()));
                        Ok(())
                    }));
                    c.view.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &to, &ready)
                })
            };
            if asked.is_err() {
                done.take().into_iter().for_each(|done| done(None));
            }
        });
    }

    /// As large as it is in the window, and packed well: it is kept for a while.
    pub fn last_look(self: &Rc<Self>, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let mut room = RECT::default();
        // SAFETY: a live controller on its own thread, and there is room for the answer.
        self.with(|c| drop(unsafe { c.controller.Bounds(&raw mut room) }));
        let by = crate::rests::fits(f64::from(room.right - room.left), f64::from(room.bottom - room.top));
        if by == 1.0 {
            return self.looks_like(&json!({ "format": "jpeg", "quality": 60 }), done);
        }
        let page = Rc::downgrade(self);
        self.call(
            "",
            "Page.getLayoutMetrics",
            &json!({}),
            Box::new(move |is| {
                let is = is.unwrap_or_default();
                let n = |name: &str| is["cssVisualViewport"][name].as_f64().unwrap_or_default();
                let Some(page) = page.upgrade().filter(|_| n("clientWidth") > 0.0) else { return done(None) };
                let clip = json!({
                    "x": n("pageX"), "y": n("pageY"), "width": n("clientWidth"), "height": n("clientHeight"), "scale": by,
                });
                page.looks_like(&json!({ "format": "jpeg", "quality": 60, "clip": clip }), done);
            }),
        );
    }

    fn looks_like(&self, how: &Value, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        self.call(
            "",
            "Page.captureScreenshot",
            how,
            Box::new(move |it| {
                if cfg!(debug_assertions)
                    && let Err(why) = &it
                {
                    eprintln!("the engine gives no picture: {why}");
                }
                done(it.ok().and_then(|it| it["data"].as_str().map(crate::bytes)));
            }),
        );
    }

    /// Asks Nova's corner of the page itself.
    pub fn corner(self: &Rc<Self>, ask: &str, done: impl FnOnce(Value) + 'static) {
        let (page, ask) = (Rc::downgrade(self), crate::signs::asks(ask));
        self.call(
            "",
            "Page.getFrameTree",
            &json!({}),
            Box::new(move |tree| {
                let (Some(at), Ok(tree)) = (page.upgrade(), tree) else { return done(Value::Null) };
                let world = json!({ "frameId": tree["frameTree"]["frame"]["id"], "worldName": "nova" });
                at.call("", "Page.createIsolatedWorld", &world, Box::new(move |world| {
                let (Some(at), Ok(world)) = (page.upgrade(), world) else { return done(Value::Null) };
                let ask = json!({ "expression": ask, "contextId": world["executionContextId"], "returnByValue": true });
                at.call("", "Runtime.evaluate", &ask, Box::new(move |said| {
                    done(said.map(|said| said["result"]["value"].clone()).unwrap_or_default());
                }));
            }));
            }),
        );
    }

    /// The cookies that go to this address.
    pub fn cookies(&self, address: &str, done: impl FnOnce(Value) + 'static) {
        let ask = json!({ "urls": [address] });
        self.call("", "Network.getCookies", &ask, Box::new(move |all| done(all.unwrap_or_default())));
    }

    /// Takes away everything that the sites of these addresses keep here, reading cookies once, and says for each when it is
    /// gone.
    pub fn forgets_all(self: &Rc<Self>, all: Vec<(String, Gone)>) {
        let targets: Vec<_> = all
            .into_iter()
            .filter_map(|(address, gone)| Some((origin_of(&address)?, cookie_site(&address)?, gone)))
            .collect();
        if targets.is_empty() {
            return;
        }
        let weak = Rc::downgrade(self);
        let done = move |all: std::result::Result<Value, String>| {
            // An engine that does not say which there are is not one that has none.
            let (Some(page), Ok(all)) = (weak.upgrade(), all) else { return };
            let Some(cookies) = cookies_in(&all) else { return };
            let which = |it: &Value| {
                let mut what = json!({ "name": it["name"], "domain": it["domain"], "path": it["path"] });
                if it["partitionKey"].is_object() {
                    what["partitionKey"] = it["partitionKey"].clone();
                }
                what
            };
            let kinds = "local_storage,indexeddb,service_workers,cache_storage";
            for (origin, site, gone) in targets {
                let mut does: Vec<_> = cookies
                    .iter()
                    .filter(|it| domain_belongs(it["domain"].as_str().unwrap_or_default(), &site))
                    .map(|it| ("Network.deleteCookies", which(it)))
                    .collect();
                does.push(("Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": kinds })));
                let (open, gone) = (Rc::new(Cell::new(does.len())), Rc::new(Cell::new(Some(gone))));
                for (method, what) in does {
                    let (open, gone) = (open.clone(), gone.clone());
                    // With one that failed it never comes to none.
                    let did = move |said: std::result::Result<Value, String>| {
                        open.set(open.get() - usize::from(said.is_ok()));
                        if open.get() == 0 {
                            gone.take().into_iter().for_each(|gone| gone());
                        }
                    };
                    page.call("", method, &what, Box::new(did));
                }
            }
        };
        // Storage.clearDataForOrigin skips Domain cookies in Chromium; read the cookie jar once for the whole batch.
        self.call("", "Network.getAllCookies", &json!({}), Box::new(done));
    }

    pub fn fire(&self, session: &str, method: &str, params: &Value) {
        self.call(session, method, params, Box::new(|_| {}));
    }

    /// One DevTools call. `reply` is called once.
    pub fn call(&self, session: &str, method: &str, params: &Value, reply: Reply) {
        let Some(control) = self.control() else { return reply(Err("This page isn't open.".into())) };
        // Keys sent through DevTools bypass AcceleratorKeyPressed.
        if method == "Input.dispatchKeyEvent" {
            self.in_tab.set(None);
        }
        let cut = control.cut.clone();
        let reply = move |said| reply(if cut.get() { Err("This page isn't open.".into()) } else { said });
        ask_view(&control.view, session, method, params, Box::new(reply));
    }

    /// Only the one that waits for its first address has drawn nothing yet.
    pub fn has_ground(&self) {
        if self.address.borrow().is_none() {
            // SAFETY: the control lives on this thread.
            self.with(|c| drop(unsafe { c.controller.SetDefaultBackgroundColor(before_first_paint()) }));
        }
    }

    fn with(&self, f: impl FnOnce(&Control)) {
        if let Some(control) = self.control() {
            f(&control);
        }
    }

    // What the engine tells.

    fn listen(self: &Rc<Self>, control: &Control) -> Result<()> {
        let view = &control.view;
        let mut token = 0;
        // Every handler finds the page again by itself, and does nothing once it is closed.
        macro_rules! on {
            ($by:expr, $add:ident, $handler:ident, |$page:ident, $from:pat_param, $args:pat_param| $body:expr) => {{
                let (weak, cut) = (Rc::downgrade(self), control.cut.clone());
                let handler = $handler::create(Box::new(move |$from, $args| {
                    let Some($page) = weak.upgrade().filter(|_| !cut.get()) else { return Ok(()) };
                    $body
                }));
                $by.$add(&handler, &mut token)?;
            }};
        }
        // SAFETY: the engine calls every handler on this thread and drops them with the page.
        unsafe {
            on!(view, add_DocumentTitleChanged, DocumentTitleChangedEventHandler, |page, view, _| {
                page.is_called(view.map(|v| read(|p| v.DocumentTitle(p))).unwrap_or_default());
                Ok(())
            });
            on!(view, add_SourceChanged, SourceChangedEventHandler, |page, view, _| {
                page.is_at(view.map(|v| read(|p| v.Source(p))).unwrap_or_default());
                page.up.upgrade().iter().for_each(|inner| inner.at_the_door(&page));
                Ok(())
            });
            on!(view, add_HistoryChanged, HistoryChangedEventHandler, |page, _, _| {
                page.can_go();
                Ok(())
            });
            on!(view, add_NavigationStarting, NavigationStartingEventHandler, |page, _, args| {
                if let Some(args) = args {
                    let address = read(|p| args.Uri(p));
                    if address == "about:blank" && page.answers_to_go(true) {
                        page.stopped.set(true);
                        return args.SetCancel(true);
                    }
                    let kind = ask(|k| args.cast::<ICoreWebView2NavigationStartingEventArgs3>()?.NavigationKind(k));
                    // Only what hands something over says of which kind that is.
                    let posts = ask(|p| args.RequestHeaders()?.Contains(w!("Content-Type"), p)).as_bool();
                    if page.watched.get() && page.shared.board().stops(&address, posts) {
                        *page.stops.borrow_mut() = Some((ask(|id| args.NavigationId(id)), address, posts));
                        return args.SetCancel(true);
                    }
                    let was_there = kind != COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                    // Who goes back to an answer sees it out of what the engine kept.
                    if posts {
                        page.answers.borrow_mut().insert(address.clone());
                    }
                    page.posts.set(posts || was_there && page.answers.borrow().contains(&address));
                    let near = was_there || page.beside(&address) && page.far_may(&address);
                    if near && page.watched.get() && page.is_elsewhere(&address) {
                        page.gives_way(address, Some(ask(|id| args.NavigationId(id))));
                        return args.SetCancel(true);
                    }
                    if !near || !page.may_go(&address, posts) {
                        return args.SetCancel(true);
                    }
                    page.far.goes_to(&address);
                    *page.folder.borrow_mut() = folder(&address);
                    if !ask(|is| args.IsRedirected(is)).as_bool() {
                        page.beyond.borrow_mut().take_if(|it| it.to != address);
                    }
                    let tries_again = *page.missed.borrow() == (address.clone(), true);
                    if tries_again {
                        return Ok(());
                    }
                    *page.missed.borrow_mut() = (address, false);
                }
                page.said_itself.set(false);
                page.starts_to_load();
                Ok(())
            });
            on!(view, add_FrameNavigationStarting, NavigationStartingEventHandler, |page, _, args| {
                match args {
                    Some(args) => {
                        let address = read(|p| args.Uri(p));
                        if page.may_hold(&address) && page.far_may(&address) { Ok(()) } else { args.SetCancel(true) }
                    }
                    None => Ok(()),
                }
            });
            // The engine itself lets a file have scripts and pictures from everywhere on this computer.
            view.AddWebResourceRequestedFilter(w!("file://*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            view.AddWebResourceRequestedFilter(&HSTRING::from(far_page::ALL), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            on!(view, add_WebResourceRequested, WebResourceRequestedEventHandler, |page, view, args| {
                let (Some(view), Some(args)) = (view, args) else { return Ok(()) };
                let address = read(|p| args.Request()?.Uri(p));
                if let Some(far) = far_page::of(&address) {
                    return page.far_asks(&args, far);
                }
                if page.beside(&address) {
                    return Ok(());
                }
                let engine = view.cast::<ICoreWebView2_2>()?.Environment()?;
                args.SetResponse(&engine.CreateWebResourceResponse(None, 403, w!("Not beside it"), w!(""))?)
            });
            on!(view, add_ContentLoading, ContentLoadingEventHandler, |page, _, args| {
                page.broken.set(args.is_some_and(|a| ask(|b| a.IsErrorPage(b)).as_bool()));
                if !page.broken.get() {
                    if std::mem::take(&mut page.missed.borrow_mut().1) {
                        page.starts_to_load();
                    }
                    page.gave_back();
                }
                page.went_beyond();
                page.typed.set((false, page.typed.get().0));
                page.begins_anew(page.posts.get());
                if !page.broken.get() {
                    page.has_document();
                }
                page.no_form();
                page.forgets_wishes();
                page.signals("");
                page.cast();
                page.shared.note(Board::next_document);
                page.said_itself.set(false);
                page.comes.set(true);
                page.waits_until_there();
                // What was drawn before stays until the page draws, so nothing flashes.
                page.with(|c| drop(c.controller.SetDefaultBackgroundColor(PAPER)));
                Ok(())
            });
            on!(view, add_DOMContentLoaded, DOMContentLoadedEventHandler, |page, _, _| {
                // The engine's own page about a failure; what failed is said at the end.
                if !page.broken.get() {
                    page.shared.note(|board| board.loading = false);
                    page.has_first_words();
                }
                Ok(())
            });
            on!(view, add_NavigationCompleted, NavigationCompletedEventHandler, |page, _, args| {
                let id = args.as_ref().map(|args| ask(|id| args.NavigationId(id)));
                let stopped = page.stops.borrow_mut().take_if(|it| id == Some(it.0));
                if let Some((_, address, posts)) = stopped {
                    page.shared.note(|board| board.may_go(&address, posts));
                }
                if id.is_some() && page.next.borrow().as_ref().is_some_and(|it| it.0 == id) {
                    page.starts_again();
                }
                if page.moving.get() {
                    return Ok(());
                }
                #[cfg(debug_assertions)]
                if let Some(left) = super::LOSES_THE_END.get().checked_sub(1) {
                    super::LOSES_THE_END.set(left);
                    return Ok(());
                }
                if page.said_itself.take() {
                    return Ok(());
                }
                let ok = args.as_ref().is_some_and(|a| ask(|v| a.IsSuccess(v)).as_bool());
                let why = args.as_ref().map(|a| ask(|v| a.WebErrorStatus(v))).unwrap_or_default();
                // It was only asked whether it would go.
                if why == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED && page.stopped.take() {
                    return Ok(());
                }
                // Something else that loads instead, a download, or a page with a bad code that is there all the same.
                let code = args
                    .map_or(0, |a| ask(|c| a.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?.HttpStatusCode(c)));
                let harmless = why == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                    || code != 0
                    || why == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED;
                let warns = page.warns.take();
                if warns {
                    page.own_errors(false);
                    page.missed.borrow_mut().1 = false;
                }
                if !ok && page.missed.borrow().1 {
                    return Ok(());
                }
                let trouble = (!ok && !harmless).then(|| trouble(why));
                if trouble == Some(UNPROVEN) && !warns {
                    page.missed.borrow_mut().1 = true;
                    page.warns.set(true);
                    page.own_errors(true);
                    // SAFETY: as above.
                    page.with(|c| drop(unsafe { c.view.Reload() }));
                    return Ok(());
                }
                if let Some(why) = trouble {
                    page.shared.note(|board| board.trouble = Some(why.into()));
                }
                page.is_there(ok);
                // Where a site proves nothing the page of the engine has the only way on, so Nova lays nothing over it.
                if let Some(why) = trouble.filter(|it| *it != UNPROVEN) {
                    page.missed.borrow_mut().1 = true;
                    page.tell(News::Failed(format!("Couldn't load the page: {why}.")));
                }
                Ok(())
            });
            on!(view, add_NewWindowRequested, NewWindowRequestedEventHandler, |page, _, args| {
                let (Some(args), Some(inner)) = (args, page.up.upgrade()) else { return Ok(()) };
                // WebView2 does not say which press opened the window. A press on empty space opens nothing.
                let tab = page
                    .in_tab
                    .take()
                    .and_then(|(_, front, at)| (at.elapsed() < Duration::from_millis(500)).then_some(front));
                let wanted = ask(|w| args.IsUserInitiated(w)).as_bool();
                args.SetHandled(true)?;
                let address = read(|p| args.Uri(p));
                if inner.wants_beside(&page) {
                    inner.beside(&address);
                    return Ok(());
                }
                // Nobody asked for it.
                if !wanted || !page.is_for(&address) {
                    return Ok(());
                }
                // The files of another computer come only to a page that Nova sent there.
                if far_page::is(&address) {
                    _ = page.far_may(&address) && page.link(&address, tab != Some(false));
                    return Ok(());
                }
                if tab.is_some_and(|front| page.link(&address, front)) {
                    return Ok(());
                }
                let new = inner.window_of(&page);
                if let Engine::On(engine) = &*inner.engine.borrow() {
                    *new.address.borrow_mut() = Some(address.clone());
                    new.folder.replace(page.folder.borrow().clone());
                    *new.opener.borrow_mut() = Some((args.clone(), args.GetDeferral()?));
                    new.start(engine);
                }
                page.opened(&new, address, tab == Some(false));
                Ok(())
            });
            on!(
                view,
                add_ContainsFullScreenElementChanged,
                ContainsFullScreenElementChangedEventHandler,
                |page, view, _| {
                    page.tell(News::Full(view.is_some_and(|v| ask(|f| v.ContainsFullScreenElement(f)).as_bool())));
                    Ok(())
                }
            );
            on!(view, add_WindowCloseRequested, WindowCloseRequestedEventHandler, |page, _, _| {
                page.tell(News::WantsClose);
                Ok(())
            });
            on!(view, add_ProcessFailed, ProcessFailedEventHandler, |page, _, args| {
                match args.map(|a| ask(|k| a.ProcessFailedKind(k))).unwrap_or_default() {
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                        page.up.upgrade().iter().for_each(|inner| inner.engine_died());
                    }
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => page.died("This page stopped."),
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => {
                        page.hangs(true);
                        // The engine does not say when it answers again, so it is asked.
                        let weak = Rc::downgrade(&page);
                        let answers = move |_| weak.upgrade().iter().for_each(|page| page.hangs(false));
                        page.call("", "Runtime.evaluate", &json!({ "expression": "1" }), Box::new(answers));
                    }
                    // The engine mends the others by itself.
                    _ => {}
                }
                Ok(())
            });
            on!(view, add_ScriptDialogOpening, ScriptDialogOpeningEventHandler, |page, _, args| {
                let Some(args) = args else { return Ok(()) };
                if page.closed.get() {
                    return args.Accept();
                }
                let kind = ask(|k| args.Kind(k));
                let leave = kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD;
                if leave && page.answers_to_go(false) {
                    // Nobody accepts it, and that is a no.
                    return Ok(());
                }
                if leave && page.lent() {
                    // An agent that leaves means it.
                    return args.Accept();
                }
                let words = if leave {
                    "Leave this page? What you typed may be lost.".into()
                } else {
                    read(|p| args.Message(p))
                };
                let dialog = Dialog {
                    words,
                    choice: kind != COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT,
                    text: (kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT).then(|| read(|p| args.DefaultText(p))),
                };
                *page.dialog.borrow_mut() = Some((args.clone(), args.GetDeferral()?));
                page.shared.note(|board| board.dialog = Some(dialog.clone()));
                page.tell(News::Asks(Some(dialog)));
                Ok(())
            });
            on!(view, add_PermissionRequested, PermissionRequestedEventHandler, |page, _, args| {
                args.map_or(Ok(()), |args| page.wants(&args))
            });
            on!(view, add_BasicAuthenticationRequested, BasicAuthenticationRequestedEventHandler, |page, _, args| {
                if let (Some(args), Some(inner), true) = (args, page.up.upgrade(), page.lent()) {
                    args.SetCancel(true)?;
                    inner.your_turn(&page, Turn::SignIn, "The site asks for a name and a password.".into());
                }
                Ok(())
            });
            let engine = control.engine.clone();
            on!(view, add_ContextMenuRequested, ContextMenuRequestedEventHandler, |page, _, args| {
                let Some(args) = args else { return Ok(()) };
                if page.lent() {
                    return args.SetHandled(true);
                }
                let words = read(|p| args.ContextMenuTarget()?.SelectionText(p));
                if words.trim().is_empty() {
                    return Ok(());
                }
                let menu = args.MenuItems()?;
                let looks = engine.CreateContextMenuItem(
                    &HSTRING::from(crate::LOOKS),
                    None,
                    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                )?;
                let does = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    page.tell(News::Looks(words.clone()));
                    Ok(())
                }));
                looks.add_CustomItemSelected(&does, &mut 0)?;
                let many = ask(|m| menu.Count(m));
                // Beside "Copy", where one looks for it, and not under what is for those who build pages.
                let copy = (0..many).find(|n| menu.GetValueAtIndex(*n).is_ok_and(|it| read(|p| it.Name(p)) == "copy"));
                menu.InsertValueAtIndex(copy.map_or(many, |n| n + 1), &looks)
            });
            if let Ok(view) = view.cast::<ICoreWebView2_18>() {
                on!(view, add_LaunchingExternalUriScheme, LaunchingExternalUriSchemeEventHandler, |page, _, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetCancel(true)?;
                    // Mail, calls and other programs of this computer are the person's to start, by a press.
                    let pressed = ask(|it| args.IsUserInitiated(it)).as_bool();
                    if pressed && page.profile == Profile::Mine && page.placed() && !page.lent() {
                        let origin = origin_of(&read(|p| args.InitiatingOrigin(p))).unwrap_or_default();
                        page.starts(origin, read(|p| args.Uri(p)));
                    }
                    Ok(())
                });
            }
            if let Ok(view) = view.cast::<ICoreWebView2_8>() {
                on!(
                    view,
                    add_IsDocumentPlayingAudioChanged,
                    IsDocumentPlayingAudioChangedEventHandler,
                    |page, view, _| {
                        view.iter().for_each(|view| page.heard_now(view));
                        Ok(())
                    }
                );
                on!(view, add_IsMutedChanged, IsMutedChangedEventHandler, |page, view, _| {
                    view.iter().for_each(|view| page.heard_now(view));
                    Ok(())
                });
                if self.silent.get() {
                    view.SetIsMuted(true)?;
                }
            }
            on!(view, add_DownloadStarting, DownloadStartingEventHandler, |page, _, args| match args {
                Some(args) => page.download(&args),
                None => Ok(()),
            });
            if let Ok(view) = view.cast::<ICoreWebView2_15>() {
                on!(view, add_FaviconChanged, FaviconChangedEventHandler, |page, view, _| {
                    let Some(view) = view else { return Ok(()) };
                    let weak = Rc::downgrade(&page);
                    let got = GetFaviconCompletedHandler::create(Box::new(move |_, icon: Option<IStream>| {
                        if let Some(page) = weak.upgrade() {
                            page.tell(News::Icon(
                                icon.and_then(|icon| drain(&icon, 1 << 20).ok()).filter(|b| !b.is_empty()),
                            ));
                        }
                        Ok(())
                    }));
                    view.cast::<ICoreWebView2_15>()?.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &got)
                });
            }

            let controller = &control.controller;
            on!(controller, add_ZoomFactorChanged, ZoomFactorChangedEventHandler, |page, by, _| {
                page.zoomed(by.map_or(1.0, |by| ask(|z| by.ZoomFactor(z))));
                Ok(())
            });
            on!(controller, add_GotFocus, FocusChangedEventHandler, |page, _, _| {
                // Its script asked for the keys, and somebody may be writing in the window.
                if page.is_small()
                    && let Some(inner) = page.up.upgrade().filter(|it| it.keyboard.get() != Some(page.id))
                {
                    inner.window_has_keyboard();
                    return Ok(());
                }
                page.shared.note(|board| board.focused = true);
                page.tell(News::Focus(true));
                Ok(())
            });
            on!(controller, add_LostFocus, FocusChangedEventHandler, |page, _, _| {
                page.shared.note(|board| board.focused = false);
                page.tell(News::Focus(false));
                Ok(())
            });
            on!(controller, add_AcceleratorKeyPressed, AcceleratorKeyPressedEventHandler, |page, _, args| {
                let (Some(args), Some(inner)) = (args, page.up.upgrade()) else { return Ok(()) };
                let (kind, key) = (ask(|k| args.KeyEventKind(k)), ask(|k| args.VirtualKey(k)));
                let down =
                    [COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN].contains(&kind);
                if down {
                    page.in_tab.set(None);
                }
                let chord = Chord::heard(key);
                if key == 0x11 && !down && !chord.ctrl {
                    page.tell(News::Chord { key, ctrl: false, shift: chord.shift, alt: chord.alt });
                } else if down && (inner.ours)(chord) {
                    args.SetHandled(true)?;
                    page.tell(News::Chord { key, ctrl: chord.ctrl, shift: chord.shift, alt: chord.alt });
                }
                Ok(())
            });
            on!(control.by, add_CursorChanged, CursorChangedEventHandler, |page, by, _| {
                let shape = by.map_or(0, |by| ask(|s| by.SystemCursorId(s)));
                page.tell(News::Cursor(if shape == 0 { 32512 } else { shape }));
                Ok(())
            });

            for name in [
                "Target.attachedToTarget",
                "Target.detachedFromTarget",
                "Page.fileChooserOpened",
                "Runtime.bindingCalled",
                "Page.screencastFrame",
                "Fetch.requestPaused",
            ]
            .into_iter()
            .chain(super::log::TOLD)
            {
                let events = view.GetDevToolsProtocolEventReceiver(&HSTRING::from(name))?;
                on!(
                    events,
                    add_DevToolsProtocolEventReceived,
                    DevToolsProtocolEventReceivedEventHandler,
                    |page, _, args| {
                        let text = args.as_ref().map(|a| read(|p| a.ParameterObjectAsJson(p))).unwrap_or_default();
                        let what = serde_json::from_str(&text).unwrap_or_default();
                        if name == "Fetch.requestPaused" {
                            let from = args
                                .and_then(|a| a.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>().ok());
                            let from = from.map(|a| read(|p| a.SessionId(p))).unwrap_or_default();
                            page.goes_there(&from, &what);
                        } else {
                            page.heard(name, &what);
                        }
                        Ok(())
                    }
                );
            }
        }
        Ok(())
    }

    fn heard(self: &Rc<Self>, name: &str, what: &Value) {
        if name == "Page.screencastFrame" {
            return self.seen(what);
        }
        if name.starts_with("Network.") {
            return self.loads(name, what);
        }
        let session = what["sessionId"].as_str().unwrap_or_default().to_owned();
        match name {
            "Target.attachedToTarget" if what["targetInfo"]["type"] == "iframe" => {
                self.attach(&session);
                self.shared.note(|board| board.sessions.push(session));
            }
            "Target.detachedFromTarget" => self.shared.note(|board| board.sessions.retain(|s| *s != session)),
            "Runtime.bindingCalled" if what["name"] == "novaTyped" => {
                self.hears_of_words(what["payload"].as_str().unwrap_or_default());
            }
            "Runtime.bindingCalled" if what["name"] == "novaTakes" => self.given(),
            // Only the page itself: what a frame in it asks for is another site's.
            "Runtime.bindingCalled" if what["name"] == "novaSigns" && session.is_empty() => {
                self.signs(&serde_json::from_str(what["payload"].as_str().unwrap_or_default()).unwrap_or_default());
            }
            "Runtime.bindingCalled" if what["name"] == "novaLogs" => {
                let said = what["payload"].as_str().unwrap_or_default();
                self.shared.board().log.hears_of(&serde_json::from_str(said).unwrap_or_default());
            }
            "Runtime.bindingCalled" if what["name"] == "novaKey" => {
                if let Some(inner) = self.up.upgrade().filter(|_| self.lent()) {
                    inner.your_turn(self, Turn::Key, "The site asks for a passkey or a security key.".into());
                }
            }
            "Page.fileChooserOpened" => self.wants_a_file(),
            _ => {}
        }
    }

    /// The engine makes a download of it as it did before, and the page stays.
    pub fn begins_again(self: &Rc<Self>, from: &str, _: &Path) {
        self.go(from);
    }

    /// The person's downloads go where the system puts them, an agent's into a folder of its own.
    fn download(self: &Rc<Self>, args: &ICoreWebView2DownloadStartingEventArgs) -> Result<()> {
        // SAFETY: the engine passes live objects on this thread.
        unsafe {
            let download = args.DownloadOperation()?;
            if !self.may_keep(&read(|p| download.Uri(p))) {
                return args.SetCancel(true);
            }
            // The engine takes a broken one up again by itself, as a new one. The old one goes on for ever, with a reason.
            let uri = read(|p| download.Uri(p));
            let broke = |(it, _): &File| ask(|r| it.InterruptReason(r)).0 != 0 && read(|p| it.Uri(p)) == uri;
            let again = self.no_more(|(_, it)| broke(it));
            let mut file =
                again.as_ref().map_or_else(|| read(|p| args.ResultFilePath(p)).into(), |(file, _)| file.clone());
            if again.is_none() {
                let folder = self.downloads().or_else(|| file.parent().map(Path::to_path_buf)).unwrap_or_default();
                let _ = std::fs::create_dir_all(&folder);
                file = self.free_name(folder.join(file.file_name().unwrap_or_default()));
            }
            // Under its own name it would look whole. Its kind stays, for whoever checks files by that. Each try has one of its
            // own, so what the engine still says of an old one is not about this.
            let Some(part) = self.part(&file, file.extension()) else { return args.SetCancel(true) };
            args.SetResultFilePath(&HSTRING::from(part.as_os_str()))?;
            args.SetHandled(true)?;
            self.from.borrow_mut().insert(file.clone(), uri);
            self.loads.borrow_mut().push((file.clone(), (download.clone(), part.clone())));
            if again.is_none() {
                self.tell(News::Download { file: file.clone(), state: Download::Started });
            }
            let (page, name, its, told) = (Rc::downgrade(self), file, part.clone(), Cell::new(0));
            let news = BytesReceivedChangedEventHandler::create(Box::new(move |download, _| {
                let (came, all) =
                    download.map_or((0, 0), |d| (ask(|v| d.BytesReceived(v)), ask(|v| d.TotalBytesToReceive(v))));
                let part = if all > 0 { (came * 100 / all).clamp(0, 99) as u8 } else { 0 };
                if let Some(page) = page.upgrade().filter(|page| part > told.get() && page.awaits(&its)) {
                    told.set(part);
                    page.tell(News::Download { file: name.clone(), state: Download::Comes(part) });
                }
                Ok(())
            }));
            download.add_BytesReceivedChanged(&news, &mut 0)?;
            let page = Rc::downgrade(self);
            let news = StateChangedEventHandler::create(Box::new(move |download, _| {
                // It lives as long as this: without the old one nobody hears how the new one ends.
                let old = again.as_ref().map(|(_, (_, part))| part);
                let state = match download.map(|d| ask(|s| d.State(s))).unwrap_or_default() {
                    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => Download::Done,
                    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => Download::Stopped,
                    _ => return Ok(()),
                };
                // The engine need not say anything of the old one any more.
                old.into_iter().for_each(|it| _ = std::fs::remove_file(it));
                let page = page.upgrade();
                match page.filter(|page| page.awaits(&part)) {
                    Some(page) => page.came_down(|(_, (_, it))| *it == part, state),
                    None => _ = std::fs::remove_file(&part),
                }
                Ok(())
            }));
            download.add_StateChanged(&news, &mut 0)
        }
    }

    /// Whether what comes down under this name is still wanted.
    fn awaits(&self, part: &Path) -> bool {
        self.loads.borrow().iter().any(|(_, (_, it))| it == part)
    }
}

impl Control {
    fn sit(&self, place: &Place, window: HWND, own: HWND) -> Result<()> {
        // SAFETY: the window hands out live objects of this thread; both are kept alive while the page is drawn there.
        unsafe {
            let (Some(under), Some(device)) = (
                IDCompositionVisual::from_raw_borrowed(&place.visual),
                IDCompositionDevice::from_raw_borrowed(&place.device),
            ) else {
                return self.stay_out_of_sight(own, OUT_OF_SIGHT);
            };
            if self.seat.borrow().as_ref().is_none_or(|s| s.under != *under || s.device != *device) {
                self.stand_up();
                let own = device.CreateVisual()?;
                under.AddVisual(&own, true, None)?;
                self.controller.SetParentWindow(window)?;
                self.by.SetRootVisualTarget(&own)?;
                *self.seat.borrow_mut() = Some(Seat { device: device.clone(), under: under.clone(), own, told: None });
            }
            let [left, top, width, height] = place.room;
            let grown = if place.small { shrink(place) } else { 1.0 };
            let size = if place.small { OUT_OF_SIGHT } else { (width.max(1), height.max(1)) };
            self.fits.set(!place.small);
            self.controller.SetBounds(RECT { left, top, right: left + size.0, bottom: top + size.1 })?;
            // A hand that pulls an edge changes only where it lies, up to 144 times a second.
            if let Some(seat) = &mut *self.seat.borrow_mut() {
                let is = (if place.small { 1.0 } else { place.scale }, grown);
                if seat.told != Some(is) {
                    #[cfg(debug_assertions)]
                    super::TOLD.set(super::TOLD.get() + 1);
                    self.controller.SetRasterizationScale(is.0)?;
                    let turn = seat.device.CreateScaleTransform()?;
                    turn.SetScaleX2(grown as f32)?;
                    turn.SetScaleY2(grown as f32)?;
                    seat.own.SetTransform(&turn)?;
                    seat.told = Some(is);
                }
                seat.device.Commit()?;
            }
            Ok(())
        }
    }

    /// Out of its window, and still as large as it was there.
    fn leaves(&self, own: HWND) -> Result<()> {
        self.stand_up();
        // SAFETY: a live controller on its own thread.
        unsafe { self.controller.SetParentWindow(own) }
    }

    /// Out of every window, always as large.
    fn stay_out_of_sight(&self, own: HWND, (right, bottom): (i32, i32)) -> Result<()> {
        self.leaves(own)?;
        self.fits.set(false);
        // SAFETY: a live controller on its own thread.
        unsafe {
            self.controller.SetRasterizationScale(1.0)?;
            self.controller.SetBounds(RECT { left: 0, top: 0, right, bottom })
        }
    }

    fn stand_up(&self) {
        if let Some(seat) = self.seat.take() {
            // SAFETY: as above.
            unsafe {
                let _ = self.by.SetRootVisualTarget(None);
                let _ = seat.under.RemoveVisual(&seat.own);
                let _ = seat.device.Commit();
            }
        }
    }
}

/// One DevTools call. `reply` is called once.
pub fn ask_view(view: &ICoreWebView2_11, session: &str, method: &str, params: &Value, reply: Reply) {
    let reply = Rc::new(Cell::new(Some(reply)));
    let answer = reply.clone();
    let refused = format!("The engine did not do {method}");
    let why = |refused: &str, why: windows::core::Error| format!("{refused}: {}", why.message());
    let said = refused.clone();
    let is_tree = method == crate::look::TREE;
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, text| {
        if let Some(reply) = answer.take() {
            reply(match result {
                Ok(()) => crate::look::answer(is_tree, &text),
                Err(no) => Err(reason(&text).unwrap_or_else(|| why(&said, no))),
            });
        }
        Ok(())
    }));
    let (method, params) = (HSTRING::from(method), HSTRING::from(params.to_string()));
    // SAFETY: a live view on its own thread; the strings outlive the call.
    let asked = unsafe {
        if session.is_empty() {
            view.CallDevToolsProtocolMethod(&method, &params, &done)
        } else {
            view.CallDevToolsProtocolMethodForSession(&HSTRING::from(session), &method, &params, &done)
        }
    };
    if let Err(no) = asked
        && let Some(reply) = reply.take()
    {
        reply(Err(why(&refused, no)));
    }
}

/// What the system would open it with.
pub fn program_for(address: &str) -> Option<String> {
    let mut name = [0; 260];
    let mut long = name.len() as u32;
    let scheme = HSTRING::from(crate::scheme(address));
    // SAFETY: the buffer is as long as we say.
    let found = unsafe {
        let name = PWSTR(name.as_mut_ptr());
        AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, &scheme, None, Some(name), &mut long)
    };
    let name = String::from_utf16_lossy(name.split(|it| *it == 0).next()?);
    (found.is_ok() && !name.is_empty()).then_some(name)
}

pub fn start(address: &str) {
    let address = HSTRING::from(crate::starts::one_word(address));
    // SAFETY: plain strings, and no window that it belongs to.
    unsafe { ShellExecuteW(None, w!("open"), &address, None, None, SW_SHOWNORMAL) };
}

/// A page that was closed, as it was. Nobody has one here.
pub enum Was {}

/// Unlike rename, this leaves a file that appeared meanwhile alone.
pub fn moved(part: &Path, file: &Path) -> bool {
    // SAFETY: both names outlive the call.
    unsafe { MoveFileW(&HSTRING::from(part.as_os_str()), &HSTRING::from(file.as_os_str())) }.is_ok()
}

pub fn cancel((download, _): File, _: PathBuf) {
    // SAFETY: a live download on its own thread.
    let _ = unsafe { download.Cancel() };
}

/// How much smaller a page is drawn to be watched whole.
fn shrink(place: &Place) -> f64 {
    let [_, _, width, height] = place.room.map(|n| f64::from(n.max(1)));
    (width / f64::from(OUT_OF_SIGHT.0)).min(height / f64::from(OUT_OF_SIGHT.1))
}

/// The address of a file, the same whether the person wrote it or the engine. Nothing for all other addresses.
fn plain(address: &str) -> Option<String> {
    let address = address.split(['?', '#']).next()?;
    address.get(..5).filter(|it| it.eq_ignore_ascii_case("file:"))?;
    let mut parts = address.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let letter = part.get(..2).and_then(|it| u8::from_str_radix(it, 16).ok());
        bytes.push(letter.unwrap_or(b'%'));
        bytes.extend(&part.as_bytes()[if letter.is_some() { 2 } else { 0 }..]);
    }
    Some(String::from_utf8_lossy(&bytes).replace('\\', "/").to_lowercase())
}

/// `file:///c:/work/one.html` is `c:/work/one.html`, and `file://server/all` is `//server/all`.
fn on_disk(plain: &str) -> &Path {
    let path = plain.strip_prefix("file:").unwrap_or(plain);
    Path::new(path.strip_prefix("///").unwrap_or(path))
}

/// A step to a page that the engine forgot when this one was put away, with what stands before and after it in the engine.
struct Beyond {
    back: bool,
    to: String,
    before: Vec<String>,
    now: String,
    after: Vec<String>,
}

/// What the engine says of `Page.getNavigationHistory`: the addresses before the one that is there, that one, and those after.
fn ways(history: &Value) -> (Vec<String>, Option<String>, Vec<String>) {
    let at = history["currentIndex"].as_u64().unwrap_or_default() as usize;
    let mut before: Vec<String> = history["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|it| it["url"].as_str().unwrap_or_default().to_owned())
        .collect();
    let after = before.split_off((at + 1).min(before.len()));
    let now = before.pop();
    (before, now, after)
}

/// With the stroke at its end, so that no folder with a longer name is taken for it.
fn folder(address: &str) -> String {
    plain(address).and_then(|file| Some(file[..=file.rfind('/')?].to_owned())).unwrap_or_default()
}

/// A uuid, because the engine takes names without regard to case and refuses many letters.
pub fn profile_name(profile: Profile) -> String {
    match profile {
        Profile::Mine => "mine".into(),
        Profile::Account(account) => format!("agent-{account}"),
    }
}

/// Where a page of `shut_in` lives. No policy of a page's own holds what the engine does ahead of time: a line to another
/// computer, and the look for its name, which can carry words. This place has that switched off, and should anything be asked
/// after all, it goes to a port of this computer where nobody is.
const SHUT: &str = "shut";
const NOT_SHUT: &str = "This page can't be isolated on this computer.";

fn off() -> Value {
    json!({
        "net": { "network_prediction_options": 2 },
        "proxy": { "mode": "fixed_servers", "server": "127.0.0.1:9", "bypass_list": "<-loopback>" },
    })
}

fn is_off(place: &Path) -> bool {
    let is = std::fs::read(place.join("Preferences")).ok().and_then(|it| serde_json::from_slice::<Value>(&it).ok());
    let has = ["/net/network_prediction_options", "/proxy/mode", "/proxy/server", "/proxy/bypass_list"];
    is.is_some_and(|is| has.iter().all(|it| is.pointer(it) == off().pointer(it)))
}

/// The engine reads this when the first page there begins, and keeps what it finds. Written after that it would only say so.
fn shuts(data: &Path, began: &Cell<bool>) -> bool {
    // The engine puts these letters before the name of every place.
    let place = data.join("EBWebView").join(format!("WV2Profile_{SHUT}"));
    let write = || {
        std::fs::create_dir_all(&place)?;
        std::fs::write(place.join("Preferences"), off().to_string())
    };
    is_off(&place) || !began.replace(true) && write().is_ok()
}

/// What DevTools says went wrong, from its whole answer.
fn reason(text: &str) -> Option<String> {
    let it: Value = serde_json::from_str(text).ok()?;
    Some(it["error"]["message"].as_str().or(it["message"].as_str())?.into())
}

const UNPROVEN: &str = "the site's identity couldn't be verified";

fn trouble(why: COREWEBVIEW2_WEB_ERROR_STATUS) -> &'static str {
    match why {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "the site doesn't exist",
        // The engine says "unknown" when nothing listens at the other end.
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
        | COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN => "the site isn't responding",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "it took too long",
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => "this computer is offline",
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => "the connection was lost",
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => UNPROVEN,
        _ => "the connection failed",
    }
}

/// Reads one out-parameter from a COM getter, defaulting on failure.
pub fn ask<T: Default>(get: impl FnOnce(&mut T) -> Result<()>) -> T {
    let mut value = T::default();
    let _ = get(&mut value);
    value
}

/// Reads a string the engine allocated for us.
pub fn read(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut text = PWSTR::null();
    if get(&mut text).is_ok() { take_pwstr(text) } else { String::new() }
}

fn drain(from: &IStream, most: u64) -> Result<Vec<u8>> {
    let mut about = STATSTG::default();
    // SAFETY: the buffer is as long as we say.
    unsafe {
        from.Stat(&mut about, STATFLAG_NONAME)?;
        let mut bytes = vec![0; about.cbSize.min(most) as usize];
        let mut got = 0;
        from.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut got)).ok()?;
        bytes.truncate(got as usize);
        Ok(bytes)
    }
}

/// What the program that draws this frame has in memory. Pages of one site can share one: each has its part.
unsafe fn weight_of(all: &ICoreWebView2ProcessExtendedInfoCollection, frame: u32) -> Result<u64> {
    // SAFETY: the engine hands over live objects on this thread, and the numbers live until each call returns.
    unsafe {
        for at in 0..ask(|n| all.Count(n)) {
            let it = all.GetValueAtIndex(at)?;
            // The way through it does not hold the list itself. The engine 158 reads what is gone when we let go of it.
            let list = it.AssociatedFrameInfos()?;
            let frames = list.GetIterator()?;
            let mut pages = vec![];
            while ask(|on| frames.HasCurrent(on)).as_bool() {
                let one: ICoreWebView2FrameInfo2 = frames.GetCurrent()?.cast()?;
                if ask(|kind| one.FrameKind(kind)) == COREWEBVIEW2_FRAME_KIND_MAIN_FRAME {
                    pages.push(ask(|id| one.FrameId(id)));
                }
                let _ = ask(|more| frames.MoveNext(more));
            }
            if !pages.contains(&frame) {
                continue;
            }
            let id = ask(|id| it.ProcessInfo()?.ProcessId(id));
            let program = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id as u32)?);
            let mut takes = PROCESS_MEMORY_COUNTERS_EX::default();
            GetProcessMemoryInfo(*program, (&raw mut takes).cast(), size_of_val(&takes) as u32)?;
            return Ok(takes.PrivateUsage as u64 / pages.len() as u64);
        }
        Ok(0)
    }
}

/// Cookies returned by `Network.getAllCookies`. A missing `cookies` array means the engine did not report the jar.
fn cookies_in(all: &Value) -> Option<&[Value]> {
    all.get("cookies").and_then(Value::as_array).map(Vec::as_slice)
}

/// The owner of a site without its port, because cookies carry no port.
fn cookie_site(address: &str) -> Option<String> {
    let site = site_of(address)?;
    let host = if site.starts_with('[') {
        site.find("]:").map_or(site.as_str(), |end| &site[..=end])
    } else {
        site.split(':').next().unwrap_or(&site)
    };
    (!host.is_empty()).then(|| host.to_owned())
}

/// Whether a cookie's domain belongs to the site being signed out, matching subdomains like Mac's data store.
fn domain_belongs(domain: &str, site: &str) -> bool {
    let host = domain.trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    let url = if host.contains(':') && !host.starts_with('[') {
        format!("https://[{host}]")
    } else {
        format!("https://{host}")
    };
    site_of(&url).as_deref() == Some(site)
        || (site.ends_with(".localhost") && host.strip_suffix(site).is_some_and(|prefix| prefix.ends_with('.')))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{cookie_site, cookies_in, domain_belongs, reason};

    #[test]
    fn what_devtools_says_went_wrong_is_what_an_agent_hears() {
        let whole = r#"{"error":{"code":-32000,"message":"Cannot find context with specified id"},"id":101}"#;
        assert_eq!(reason(whole).as_deref(), Some("Cannot find context with specified id"));
        assert_eq!(reason(r#"{"message":"No such node"}"#).as_deref(), Some("No such node"));
        assert_eq!((reason(""), reason(r#"{"id":101}"#)), (None, None));
    }

    #[test]
    fn signed_out_cookie_domains_match_site_and_subdomains_only() {
        let shop = cookie_site("http://shop.localhost:8080/").unwrap();
        assert_eq!(shop, "shop.localhost");
        assert!(domain_belongs("shop.localhost", &shop));
        assert!(domain_belongs(".shop.localhost", &shop));
        assert!(domain_belongs("api.shop.localhost", &shop));
        assert!(!domain_belongs("other.localhost", &shop));
        assert!(!domain_belongs("evilshop.localhost", &shop));
        assert!(!domain_belongs("localhost", &shop));

        let local = cookie_site("http://localhost:8080/").unwrap();
        assert_eq!(local, "localhost");
        assert!(domain_belongs("localhost", &local));
        assert!(!domain_belongs("shop.localhost", &local));

        let github = cookie_site("https://gist.github.com/").unwrap();
        assert_eq!(github, "github.com");
        assert!(domain_belongs(".github.com", &github));
        assert!(domain_belongs("api.github.com", &github));
        assert!(!domain_belongs("evilgithub.com", &github));

        let ip6 = cookie_site("http://[::1]:9000/").unwrap();
        assert_eq!(ip6, "[::1]");
        assert!(domain_belongs("::1", &ip6));
        assert!(!domain_belongs("127.0.0.1", &ip6));

        assert!(cookies_in(&json!({})).is_none());
        assert_eq!(cookies_in(&json!({ "cookies": [] })).map(<[_]>::len), Some(0));
    }
}
