//! One tab of the person's own Chrome, lent to an agent. The extension in `nova-chrome` attaches to that tab and hands
//! DevTools words on, both ways; here the words become the same board and the same hand as for a page of Nova's own.
//! It can be used from any thread.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};

use serde_json::{Value, json};

use crate::hand::may;
use crate::line::{Job, Jobs, Shared};
use crate::look::INSIDE;
use crate::{Answer, Ask, Dialog, End, Holder, News, PageId, program};

/// Every word that Nova says to a lent tab. The extension lets no other one through; a test holds the two together.
pub const WORDS: [&str; 21] = [
    "Accessibility.getFullAXTree",
    "Accessibility.getPartialAXTree",
    "DOM.getFrameOwner",
    "DOM.resolveNode",
    "DOM.setFileInputFiles",
    "DOMSnapshot.captureSnapshot",
    "Input.dispatchKeyEvent",
    "Input.dispatchMouseEvent",
    "Input.insertText",
    "Page.addScriptToEvaluateOnNewDocument",
    "Page.captureScreenshot",
    "Page.createIsolatedWorld",
    "Page.enable",
    "Page.getFrameTree",
    "Page.getLayoutMetrics",
    "Page.handleJavaScriptDialog",
    "Page.navigate",
    "Runtime.callFunctionOn",
    "Runtime.evaluate",
    "Runtime.releaseObjectGroup",
    "Target.setAutoAttach",
];

/// Calls of our own. Those of a program begin above them, see `Line`.
const NOTHING: u64 = 0;
const WENT: u64 = 1;
const TREE: u64 = 2;
const TITLE: u64 = 3;

const NOT_HERE: &str = "Nova signs in only in its own browser. In this tab the person does it: yourTurn(\"why\").";
const OVER: &str = "The person does not lend this tab any more.";

type Done = Box<dyn FnOnce(Answer) + Send>;

/// `News::Failed` says that the lend is over, and why. Nothing comes after it.
#[derive(Clone)]
pub struct Tab(Arc<Inner>);

struct Inner {
    shared: Arc<Shared>,
    out: Box<dyn Fn(Value) + Send + Sync>,
    hear: Box<dyn Fn(News) + Send + Sync>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    run: u64,
    asked: Option<(u64, Done)>,
    /// The frame that is the page itself.
    main: String,
    over: bool,
    change: u64,
    pending: VecDeque<News>,
    announcing: bool,
}

impl State {
    fn changed(&mut self) -> u64 {
        self.change += 1;
        self.pending.clear();
        self.change
    }

    // Keep the slot until the answer has cleared this run's board.
    fn complete(&mut self, shared: &Shared, end: End) -> Option<(Done, Answer)> {
        let (_, done) = self.asked.take()?;
        Some((done, program::answer(shared, end)))
    }
}

impl Tab {
    /// `out` carries words to the extension, `hear` is told what happens. Both can be called on any thread.
    pub fn new(out: impl Fn(Value) + Send + Sync + 'static, hear: impl Fn(News) + Send + Sync + 'static) -> Self {
        let inner = Arc::new_cyclic(|me: &Weak<Inner>| {
            let me = me.clone();
            // Only the thread of the program that runs brings jobs, so they are done in their order right here.
            let jobs = Jobs::new(move || {
                while let Some((inner, job)) =
                    me.upgrade().and_then(|inner| Some((inner.clone(), inner.shared.jobs().next()?)))
                {
                    inner.work(job);
                }
            });
            Inner {
                shared: Arc::new(Shared::new(PageId(0), Arc::new(jobs))),
                out: Box::new(out),
                hear: Box::new(hear),
                state: Mutex::default(),
            }
        });
        inner.attach("");
        inner.call(TREE, "", "Page.getFrameTree", json!({}));
        Self(inner)
    }

    /// Something the extension says: an answer, an event, or that it is over.
    pub fn heard(&self, word: &Value) {
        let session = word["session"].as_str().unwrap_or_default();
        if let Some(why) = word["ended"].as_str() {
            self.0.gone(why);
        } else if let Some(name) = word["event"].as_str() {
            self.0.event(session, name, &word["params"]);
        } else if let Some(call) = word["id"].as_u64() {
            self.0.answer(call, word);
        }
    }

    pub fn ask(&self, ask: Ask, done: impl FnOnce(Answer) + Send + 'static) {
        let _ = self.ask_run(ask, done);
    }

    /// The run to cancel, or None when the request was refused.
    pub fn ask_run(&self, ask: Ask, done: impl FnOnce(Answer) + Send + 'static) -> Option<u64> {
        self.0.ask(ask, Box::new(done))
    }

    /// The person has it now.
    pub fn take(&self) {
        self.0.hold(Holder::Person, None);
    }

    pub fn give_back(&self) {
        self.0.hold(Holder::Nobody, None);
    }

    /// Whoever asked does not wait any more.
    pub fn cut(&self) {
        self.0.finish(None, End::Cut);
    }

    pub fn cut_run(&self, run: u64) {
        self.0.finish(Some(run), End::Cut);
    }

    /// The person does not lend it any more.
    pub fn end(&self) {
        (self.0.out)(json!({ "end": true }));
        self.0.gone("You do not lend it any more.");
    }
}

impl Inner {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn call(&self, id: u64, session: &str, method: &str, params: Value) {
        debug_assert!(WORDS.contains(&method), "{method}");
        let mut word = json!({ "id": id, "method": method, "params": params });
        if !session.is_empty() {
            word["session"] = session.into();
        }
        (self.out)(word);
    }

    /// Nova's corner in every document of this conversation, and the frames of other sites.
    fn attach(&self, session: &str) {
        self.call(NOTHING, session, "Page.enable", json!({}));
        let inside = json!({ "source": INSIDE, "worldName": "nova", "runImmediately": true });
        self.call(NOTHING, session, "Page.addScriptToEvaluateOnNewDocument", inside);
        let frames = json!({
            "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true, "filter": [{ "type": "iframe" }],
        });
        self.call(NOTHING, session, "Target.setAutoAttach", frames);
    }

    fn ask(&self, ask: Ask, done: Done) -> Option<u64> {
        let refuse = |end, words: &str| Answer {
            end,
            text: words.into(),
            now: None,
            pictures: Vec::new(),
            seen: None,
            left: None,
            sign_in: None,
            read: Vec::new(),
        };
        let by = ask.by;
        let (run, change) = {
            let mut state = self.state();
            let holder = self.shared.board().holder;
            let no = match may(holder, by) {
                _ if state.over => Some((End::Gone, OVER)),
                Err(why) => Some((if holder == Holder::Person { End::Taken } else { End::Failed }, why)),
                Ok(()) if state.asked.is_some() => Some((End::Failed, "A program is still running in this tab.")),
                Ok(()) => None,
            };
            if let Some((end, why)) = no {
                drop(state);
                done(refuse(end, why));
                return None;
            }
            state.run += 1;
            state.asked = Some((state.run, done));
            let run = state.run;
            let fresh = self.shared.note(|board| {
                let fresh = board.begin(run, Holder::Agent(by));
                board.nobody.clone_from(&ask.alone);
                fresh
            });
            (run, fresh.then(|| state.changed()))
        };
        if let Some(change) = change {
            self.announce(change, [News::Held(Holder::Agent(by))]);
        }
        if !program::start(self.shared.clone(), run, ask) {
            self.finish(Some(run), End::Failed);
        }
        Some(run)
    }

    fn finish(&self, run: Option<u64>, end: End) {
        let mut state = self.state();
        if state.over || run.is_some_and(|run| run != state.run) {
            return;
        }
        let completed = state.complete(&self.shared, end);
        drop(state);
        if let Some((done, answer)) = completed {
            done(answer);
        }
    }

    fn hold(&self, holder: Holder, turn: Option<(u64, News)>) {
        let mut state = self.state();
        if state.over {
            return;
        }
        let (end, question) = match turn {
            Some((run, news)) if state.asked.as_ref().is_some_and(|(r, _)| *r == run) => (End::YourTurn, Some(news)),
            Some(_) => return,
            None if holder == Holder::Person => (End::Taken, None),
            None => (End::Cut, None),
        };
        let before = self.shared.note(|board| std::mem::replace(&mut board.holder, holder));
        let change = (before != holder).then(|| state.changed());
        let completed = state.complete(&self.shared, end);
        drop(state);
        if let Some((done, answer)) = completed {
            done(answer);
        }
        if let Some(change) = change {
            self.announce(change, std::iter::once(News::Held(holder)).chain(question));
        }
    }

    // Both done and hear can change hands. Only one caller delivers news, even across threads.
    fn announce(&self, change: u64, news: impl IntoIterator<Item = News>) {
        let mut state = self.state();
        if change != state.change {
            return;
        }
        state.pending.extend(news);
        if state.announcing {
            return;
        }
        state.announcing = true;
        while let Some(next) = state.pending.pop_front() {
            drop(state);
            (self.hear)(next);
            state = self.state();
        }
        state.announcing = false;
    }

    fn gone(&self, why: &str) {
        let mut state = self.state();
        if std::mem::replace(&mut state.over, true) {
            return;
        }
        let change = state.changed();
        self.shared.note(|board| (board.open, board.dialog) = (false, None));
        let asked = state.asked.take();
        drop(state);
        if let Some((_, done)) = asked {
            let cut = program::answer(&self.shared, End::Cut);
            done(Answer { end: End::Gone, text: format!("{} {OVER}", cut.text), ..cut });
        }
        self.announce(change, [News::Failed(why.into())]);
    }

    fn work(&self, job: Job) {
        let lives = |run: u64| {
            let board = self.shared.board();
            board.run == run && board.cut.is_none()
        };
        match job {
            Job::Call { run, call, session, method, params, .. } if lives(run) => {
                self.call(call, &session, method, params);
            }
            Job::Reply { run, yes, text, .. } if lives(run) => {
                let mut params = json!({ "accept": yes });
                if let Some(text) = text {
                    params["promptText"] = text.into();
                }
                self.call(NOTHING, "", "Page.handleJavaScriptDialog", params);
            }
            Job::Go { run, address: Some(address), .. } if lives(run) => {
                self.call(WENT, "", "Page.navigate", json!({ "url": address }));
            }
            Job::Go { run, .. } if lives(run) => {
                self.call(NOTHING, "", "Runtime.evaluate", json!({ "expression": "history.back()" }));
            }
            Job::YourTurn { run, reason, words, .. } if lives(run) => {
                self.hold(Holder::Person, Some((run, News::YourTurn { reason, words })));
            }
            Job::SignIn { run, .. } if lives(run) => {
                self.shared.note(|board| board.say(NOT_HERE.into()));
                self.finish(Some(run), End::Failed);
            }
            Job::Over { run, end, .. } => {
                self.finish(Some(run), end);
            }
            _ => {}
        }
    }

    fn answer(&self, call: u64, word: &Value) {
        let (result, error) = (&word["result"], word["error"].as_str());
        match call {
            NOTHING => {}
            WENT => {
                let trouble = error.or(result["errorText"].as_str());
                if let Some(why) = trouble {
                    self.shared.note(|board| board.trouble = Some(plain(why).into()));
                }
            }
            TREE => {
                let frame = &result["frameTree"]["frame"];
                self.is_at(frame);
                self.shared.note(|board| board.open = true);
                self.title();
            }
            TITLE => {
                let title = result["result"]["value"].as_str().unwrap_or_default();
                let other = self.shared.note(|board| std::mem::replace(&mut board.title, title.into()) != title);
                if other {
                    (self.hear)(News::Title(title.into()));
                }
            }
            call => self.shared.note(|board| {
                if board.run == call >> 32 {
                    let answer = error.map_or_else(|| Ok(result.clone()), |why| Err(why.into()));
                    board.answers.insert(call, answer);
                }
            }),
        }
    }

    fn title(&self) {
        let title = json!({ "expression": "document.title", "returnByValue": true });
        self.call(TITLE, "", "Runtime.evaluate", title);
    }

    fn is_at(&self, frame: &Value) {
        let text = |name: &str| frame[name].as_str().unwrap_or_default().to_owned();
        self.state().main = text("id");
        let address = text("url") + &text("urlFragment");
        self.shared.note(|board| board.address = address.clone());
        (self.hear)(News::Address(address));
    }

    fn event(&self, session: &str, name: &str, params: &Value) {
        let of_page = session.is_empty() && params["frameId"].as_str().is_some_and(|id| id == self.state().main);
        match name {
            "Page.frameStartedLoading" if of_page => {
                self.shared.note(|board| {
                    (board.begun, board.loading, board.acted) =
                        (board.begun + 1, true, Some(std::time::Instant::now()));
                });
                (self.hear)(News::Loading);
            }
            "Page.frameNavigated" if session.is_empty() && params["frame"]["parentId"].is_null() => {
                self.shared.note(|board| board.document += 1);
                self.is_at(&params["frame"]);
            }
            "Page.navigatedWithinDocument" if of_page => {
                let address = params["url"].as_str().unwrap_or_default().to_owned();
                self.shared.note(|board| board.address = address.clone());
                (self.hear)(News::Address(address));
            }
            // Pictures and advertisements may come late or never.
            "Page.domContentEventFired" if session.is_empty() => self.shared.note(|board| board.loading = false),
            "Page.frameStoppedLoading" if of_page => {
                self.title();
                let ok = self.shared.note(|board| {
                    board.loading = false;
                    board.trouble.is_none()
                });
                (self.hear)(News::Loaded { ok });
            }
            "Page.javascriptDialogOpening" => {
                let text = |name: &str| params[name].as_str().unwrap_or_default().to_owned();
                let (kind, words) = (text("type"), text("message"));
                let leave = kind == "beforeunload";
                let dialog = Dialog {
                    words: if leave { "What was written here may be lost. Leave the page?".into() } else { words },
                    choice: kind != "alert",
                    text: (kind == "prompt").then(|| text("defaultPrompt")),
                };
                self.shared.note(|board| board.dialog = Some(dialog.clone()));
                (self.hear)(News::Asks(Some(dialog)));
            }
            "Page.javascriptDialogClosed" => {
                self.shared.note(|board| board.dialog = None);
                (self.hear)(News::Asks(None));
            }
            "Page.windowOpen" => {
                let address = params["url"].as_str().unwrap_or_default();
                let words = format!("It opened another tab, which is not lent to you: {address}");
                self.shared.note(|board| board.say(words));
            }
            "Target.attachedToTarget" => {
                let Some(new) = params["sessionId"].as_str() else { return };
                self.shared.note(|board| board.sessions.push(new.into()));
                self.attach(new);
            }
            "Target.detachedFromTarget" => {
                let old = params["sessionId"].as_str().unwrap_or_default();
                self.shared.note(|board| board.sessions.retain(|s| s != old));
            }
            _ => {}
        }
    }
}

/// Why a load went wrong, in the words of `win`.
fn plain(why: &str) -> &'static str {
    let is = |all: &[&str]| all.iter().any(|part| why.contains(part));
    if is(&["NAME_NOT_RESOLVED"]) {
        "there is no site by that name"
    } else if is(&["CONNECTION_REFUSED", "ADDRESS_UNREACHABLE", "EMPTY_RESPONSE"]) {
        "the site does not answer"
    } else if is(&["TIMED_OUT"]) {
        "it took too long"
    } else if is(&["DISCONNECTED"]) {
        "this computer is offline"
    } else if is(&["CERT_"]) {
        "the site cannot prove who it is"
    } else {
        "something went wrong on the way"
    }
}

#[cfg(test)]
mod holder;

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use uuid::Uuid;

    use super::*;
    use crate::{Turn, Want};

    // Drive the queue here so we can inspect all the news after work returns, even when no question is due.
    #[derive(Clone, Copy)]
    enum Change {
        None,
        InDone,
        InHeld,
    }

    fn handoff(change: Change) -> Vec<News> {
        let (wake, ready) = channel();
        let jobs = Arc::new(Jobs::new(move || {
            let _ = wake.send(());
        }));
        let (tell, heard) = channel();
        let tab = Tab(Arc::new_cyclic(|me: &Weak<Inner>| {
            let me = me.clone();
            Inner {
                shared: Arc::new(Shared::new(PageId(0), jobs.clone())),
                out: Box::new(|_| panic!("no browser calls expected")),
                hear: Box::new(move |news| {
                    let back = matches!(change, Change::InHeld) && news == News::Held(Holder::Person);
                    tell.send(news).expect("news receiver");
                    if back {
                        Tab(me.upgrade().expect("tab still open")).give_back();
                    }
                }),
                state: Mutex::default(),
            }
        }));
        tab.0.shared.board().open = true;

        let limit = Duration::from_secs(10);
        let by = Uuid::nil();
        let want = Want::Run { program: "yourTurn('A')".into(), folder: None };
        let next = tab.clone();
        let (done, result) = channel();
        let finish = move |answer: Answer| {
            assert_eq!(answer.end, End::YourTurn);
            let second = matches!(change, Change::InDone).then(|| {
                next.give_back();
                let want = Want::Look { all: false, picture: false };
                next.ask_run(Ask { by, want, limit, alone: None }, |answer| assert_eq!(answer.end, End::Cut))
                    .expect("the same agent can start B")
            });
            done.send(second).expect("completion receiver");
        };
        let first = tab.ask_run(Ask { by, want, limit, alone: None }, finish).expect("A starts");
        ready.recv_timeout(limit).expect("A asks for the person");
        let job = jobs.next().expect("first job");
        assert!(matches!(job, Job::YourTurn { run, .. } if run == first));
        tab.0.work(job);

        let second = result.try_recv().expect("A completed");
        let news = heard.try_iter().collect();
        if let Some(run) = second {
            // No further jobs were dispatched, so B's look cannot have an answer.
            assert_ne!(run, first);
            let board = tab.0.shared.board();
            assert_eq!((board.run, board.holder, board.cut), (run, Holder::Agent(by), None));
            drop(board);
            tab.cut_run(run);
        } else if matches!(change, Change::InHeld) {
            assert_eq!(tab.0.shared.board().holder, Holder::Nobody);
        } else {
            assert_eq!(tab.0.shared.board().holder, Holder::Person);
        }
        news
    }

    #[test]
    fn a_current_handoff_shows_the_person_and_the_question() {
        assert_eq!(
            handoff(Change::None),
            [
                News::Held(Holder::Agent(Uuid::nil())),
                News::Held(Holder::Person),
                News::YourTurn { reason: Turn::Other, words: "A".into() },
            ]
        );
    }

    #[test]
    fn an_old_handoff_cannot_replace_the_next_run() {
        let news = handoff(Change::InDone);
        let agent = News::Held(Holder::Agent(Uuid::nil()));
        assert_eq!(news.first(), Some(&agent));
        let back = news.iter().position(|n| *n == News::Held(Holder::Nobody)).expect("given back");
        assert_eq!(&news[back + 1..], &[agent], "only B owns the tab after give-back: {news:?}");
    }

    #[test]
    fn returning_the_tab_during_handoff_discards_the_question() {
        assert_eq!(
            handoff(Change::InHeld),
            [News::Held(Holder::Agent(Uuid::nil())), News::Held(Holder::Person), News::Held(Holder::Nobody),]
        );
    }
}
