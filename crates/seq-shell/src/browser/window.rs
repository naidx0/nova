//! Agents' pages in Nova's own window. A window that can draw pages takes a seat ([`Pages::seat`]); a run's page then
//! opens there, beside the chat of the agent that asked, and every step of the browser tools is one typed question to
//! that window and one answer back. With no window in a seat, [`Placed`] uses the browser it had before.
//!
//! A question ends in one of four ways: its answer, its time running out, the window going, or nobody waiting for it any
//! longer; the last two drop it at the window too.
use super::chrome::ChromeDriver;
use async_trait::async_trait;
use seq_mcp::browser::{BrowserDriver, Element, ElementKind, Page, Step, Target};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// The event that carries a question to the window in the seat, and only to it.
pub const TOPIC: &str = "page://call";
/// Longer than the window itself waits for a page to load, so its own words arrive first.
const LOADS: Duration = Duration::from_secs(25);
const GONE: &str =
    "the window that showed this page was closed; open the page again (browser_open)";
const NO_PAGE: &str = "no page is open; use browser_open first";
const STOPPED: &str = "The person stopped the browser for this run. Do not use it again; tell them what you still need.";

/// Hands one payload to a window; `false` when it cannot take it.
pub type Say = Box<dyn Fn(Value) -> bool + Send>;

struct Waits {
    seat: u64,
    run: String,
    answer: oneshot::Sender<Result<Value, String>>,
}

#[derive(Default)]
struct Inner {
    last: u64,
    /// The windows that draw pages, the newest last.
    seats: Vec<(u64, Say)>,
    /// Which window has each run's page.
    runs: HashMap<String, u64>,
    waits: HashMap<u64, Waits>,
}

impl Inner {
    fn say(&self, seat: u64, payload: Value) -> bool {
        (self.seats.iter())
            .find(|s| s.0 == seat)
            .is_some_and(|s| (s.1)(payload))
    }

    fn fail(&mut self, which: impl Fn(&Waits) -> bool, why: &str) -> Vec<u64> {
        let ids: Vec<u64> = (self.waits.iter())
            .filter(|(_, w)| which(w))
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            if let Some(w) = self.waits.remove(id) {
                let _ = w.answer.send(Err(why.into()));
            }
        }
        ids
    }
}

/// The windows that draw pages, and the questions they have not answered yet.
#[derive(Default)]
pub struct Pages(Mutex<Inner>);

/// A window's place. Dropping it, as its connection does when it ends, fails what it had not answered.
pub struct Seat {
    pages: Arc<Pages>,
    id: u64,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut i = self.pages.0.lock().unwrap();
        i.seats.retain(|s| s.0 != self.id);
        i.fail(|w| w.seat == self.id, GONE);
    }
}

impl Seat {
    /// The window's answer to question `id`. One it was not asked, or answered too late, is ignored.
    pub fn answer(&self, id: u64, result: Result<Value, String>) {
        let mut i = self.pages.0.lock().unwrap();
        if i.waits.get(&id).is_some_and(|w| w.seat == self.id) {
            if let Some(w) = i.waits.remove(&id) {
                let _ = w.answer.send(result);
            }
        }
    }
}

/// Takes back a question nobody waits for, because its time ran out or its run ended.
struct Asked<'a>(&'a Pages, u64, u64);

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        let mut i = self.0 .0.lock().unwrap();
        if i.waits.remove(&self.2).is_some() {
            i.say(self.1, json!({"drop": self.2}));
        }
    }
}

impl Pages {
    pub fn seat(self: &Arc<Self>, say: Say) -> Seat {
        let mut i = self.0.lock().unwrap();
        i.last += 1;
        let id = i.last;
        i.seats.push((id, say));
        Seat {
            pages: self.clone(),
            id,
        }
    }

    pub fn open(&self) -> bool {
        !self.0.lock().unwrap().seats.is_empty()
    }

    fn has(&self, run: &str) -> bool {
        self.0.lock().unwrap().runs.contains_key(run)
    }

    /// Gives a run without a page the newest window. `false` when there is none.
    fn take(&self, run: &str) -> bool {
        let mut i = self.0.lock().unwrap();
        let Some(seat) = i.seats.last().map(|s| s.0) else {
            return false;
        };
        i.runs.entry(run.into()).or_insert(seat);
        true
    }

    /// Ends a run's page: what it waited for fails, and the window lets the page go.
    fn end(&self, run: &str, why: &str) {
        let mut i = self.0.lock().unwrap();
        let Some(seat) = i.runs.remove(run) else {
            return;
        };
        for id in i.fail(|w| w.run == run, why) {
            i.say(seat, json!({"drop": id}));
        }
        i.last += 1;
        let id = i.last;
        i.say(seat, json!({"id": id, "run": run, "want": {"do": "close"}}));
    }

    async fn ask(
        &self,
        run: &str,
        chat: Option<(i64, i64)>,
        want: Value,
        wait: Duration,
    ) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        let asked = {
            let mut i = self.0.lock().unwrap();
            let seat = *i.runs.get(run).ok_or(NO_PAGE)?;
            i.last += 1;
            let id = i.last;
            let waits = Waits {
                seat,
                run: run.into(),
                answer: tx,
            };
            i.waits.insert(id, waits);
            let (thread, lead) = chat.unzip();
            let id_of = |t: Option<i64>| t.map(|t| t.to_string());
            let call = json!({"id": id, "run": run, "thread": id_of(thread), "lead": id_of(lead), "want": want});
            if !i.say(seat, call) {
                i.waits.remove(&id);
                i.runs.remove(run);
                return Err(GONE.into());
            }
            Asked(self, seat, id)
        };
        let answer = tokio::time::timeout(wait, rx).await;
        drop(asked);
        match answer {
            Ok(Ok(answer)) => answer,
            // The window went, and its seat with it.
            Ok(Err(_)) => Err(GONE.into()),
            Err(_) => Err("the page did not answer in time".into()),
        }
    }
}

/// A run's thread, and the thread whose chat it was sent out from (itself for a chat's own run).
pub type ChatOf = Arc<dyn Fn(&str) -> Option<(i64, i64)> + Send + Sync>;

/// Where each run's page is: in Nova's window while one shows pages, else in the browser the app starts or attaches to.
/// A run stays where its page opened.
pub struct Placed {
    pub pages: Arc<Pages>,
    pub own: Arc<ChromeDriver>,
    chat_of: ChatOf,
    /// The person chose their own running browser for agents: their pages open there.
    theirs: Box<dyn Fn() -> bool + Send + Sync>,
    /// Runs whose page is in `own`.
    owned: Mutex<HashSet<String>>,
    stopped: Mutex<HashSet<String>>,
}

fn at(target: &Target) -> Value {
    match target {
        Target::Ref(r) => json!({"ref": r}),
        Target::Point(x, y) => json!({"x": x, "y": y}),
    }
}

fn page_of(v: &Value) -> Result<Page, String> {
    let text = |k: &str| v[k].as_str().map(str::to_owned);
    Ok(Page {
        url: text("url")
            .filter(|u| !u.is_empty())
            .ok_or("the window could not say where the page is")?,
        title: text("title").unwrap_or_default(),
    })
}

fn text_of(v: Value, key: &str) -> Result<String, String> {
    match v[key].as_str() {
        Some(text) => Ok(text.to_owned()),
        None => Err("the window's answer could not be read".into()),
    }
}

impl Placed {
    pub fn new(
        pages: Arc<Pages>,
        own: Arc<ChromeDriver>,
        chat_of: ChatOf,
        theirs: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Arc<Placed> {
        Arc::new(Placed {
            pages,
            own,
            chat_of,
            theirs: Box::new(theirs),
            owned: Mutex::default(),
            stopped: Mutex::default(),
        })
    }

    /// The person pressed Stop: these runs lose their page, wherever it is, and open no other.
    pub async fn stop_runs(&self, runs: &[String]) {
        for run in runs.iter().filter(|r| self.pages.has(r)) {
            self.stopped.lock().unwrap().insert(run.clone());
            self.pages.end(run, STOPPED);
        }
        self.own.stop_runs(runs).await;
    }

    /// Whether this run's page is in the window. A stopped run has none anywhere.
    fn here(&self, run: &str) -> Result<bool, String> {
        match self.stopped.lock().unwrap().contains(run) {
            true => Err(STOPPED.into()),
            false => Ok(self.pages.has(run)),
        }
    }

    async fn ask(&self, run: &str, want: Value) -> Result<Value, String> {
        self.pages.ask(run, (self.chat_of)(run), want, LOADS).await
    }

    async fn moved(&self, run: &str, want: Value) -> Result<Page, String> {
        page_of(&self.ask(run, want).await?)
    }
}

#[async_trait]
impl BrowserDriver for Placed {
    async fn navigate(&self, run: &str, url: &str) -> Result<Page, String> {
        let here = self.here(run)? || {
            let elsewhere = self.owned.lock().unwrap().contains(run) || (self.theirs)();
            !elsewhere && self.pages.take(run)
        };
        if here {
            return self.moved(run, json!({"do": "go", "url": url})).await;
        }
        self.owned.lock().unwrap().insert(run.into());
        self.own.navigate(run, url).await
    }
    async fn back(&self, run: &str) -> Result<Page, String> {
        match self.here(run)? {
            true => self.moved(run, json!({"do": "back"})).await,
            false => self.own.back(run).await,
        }
    }
    async fn reload(&self, run: &str) -> Result<Page, String> {
        match self.here(run)? {
            true => self.moved(run, json!({"do": "reload"})).await,
            false => self.own.reload(run).await,
        }
    }
    async fn page(&self, run: &str) -> Result<Page, String> {
        match self.here(run)? {
            true => self.moved(run, json!({"do": "where"})).await,
            false => self.own.page(run).await,
        }
    }
    async fn previous(&self, run: &str) -> Result<Option<String>, String> {
        if !self.here(run)? {
            return self.own.previous(run).await;
        }
        let v = self.ask(run, json!({"do": "previous"})).await?;
        match &v["previous"] {
            Value::String(url) => Ok(Some(url.clone())),
            Value::Null if v.get("previous").is_some() => Ok(None),
            _ => Err("this browser cannot say where Back goes".into()),
        }
    }
    async fn snapshot(&self, run: &str, text: bool) -> Result<String, String> {
        if !self.here(run)? {
            return self.own.snapshot(run, text).await;
        }
        let v = self.ask(run, json!({"do": "read", "text": text})).await?;
        text_of(v, "text")
    }
    async fn inspect(&self, run: &str, target: &Target) -> Result<Element, String> {
        if !self.here(run)? {
            return self.own.inspect(run, target).await;
        }
        let v = self
            .ask(run, json!({"do": "inspect", "at": at(target)}))
            .await?;
        Ok(Element {
            kind: match v["kind"].as_str() {
                Some("link") => ElementKind::Link,
                Some("button") => ElementKind::Button,
                Some("submit") => ElementKind::Submit,
                Some("input") => ElementKind::Input,
                Some("password") => ElementKind::Password,
                Some("download") => ElementKind::Download,
                Some("frame") => ElementKind::Frame,
                Some("other") => ElementKind::Other,
                // The questions a click needs hang on this word: without it nothing is clicked.
                _ => return Err("the window could not say what that is".into()),
            },
            href: v["href"].as_str().map(str::to_owned),
            label: v["label"].as_str().unwrap_or_default().into(),
        })
    }
    async fn act(&self, run: &str, step: &Step) -> Result<Page, String> {
        if !self.here(run)? {
            return self.own.act(run, step).await;
        }
        let want = match step {
            Step::Click(t) => json!({"do": "click", "at": at(t)}),
            Step::Type { at, text, submit } => {
                json!({"do": "type", "ref": at, "text": text, "submit": submit})
            }
            Step::Press(key) => json!({"do": "press", "key": key}),
            Step::Select { at, option } => json!({"do": "select", "ref": at, "option": option}),
            Step::Hover(t) => json!({"do": "hover", "at": at(t)}),
            Step::Scroll { at: t, up } => {
                json!({"do": "scroll", "at": t.as_ref().map(at), "up": up})
            }
        };
        self.moved(run, want).await
    }
    async fn screenshot(&self, run: &str, target: Option<&str>) -> Result<String, String> {
        if !self.here(run)? {
            return self.own.screenshot(run, target).await;
        }
        let v = self
            .ask(run, json!({"do": "picture", "ref": target}))
            .await?;
        text_of(v, "picture")
    }
    async fn evaluate(&self, run: &str, expression: &str) -> Result<Value, String> {
        if !self.here(run)? {
            return self.own.evaluate(run, expression).await;
        }
        let v = self
            .ask(run, json!({"do": "run", "script": expression}))
            .await?;
        Ok(v["value"].clone())
    }
    async fn close(&self, run: &str) {
        self.owned.lock().unwrap().remove(run);
        self.pages.end(run, "the page was closed");
        self.own.close(run).await;
    }
    /// The page is on screen already: the person is told it is theirs to use, and the agent waits.
    async fn window(&self, run: &str, visible: bool) -> Result<Page, String> {
        match self.here(run)? {
            true => self.moved(run, json!({"do": "lend", "on": visible})).await,
            false => self.own.window(run, visible).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_mcp::browser::{BrowserAsk, BrowserTool};
    use seq_mcp::{BrowserArgs, Caller, Decision};

    /// A window made of paper: it keeps what it was asked and answers from `answers`, or not at all.
    struct Paper {
        seat: Arc<Mutex<Option<Seat>>>,
        asked: Arc<Mutex<Vec<Value>>>,
    }

    fn paper(
        pages: &Arc<Pages>,
        answers: impl Fn(&Value) -> Option<Result<Value, String>> + Send + 'static,
    ) -> Paper {
        let seat: Arc<Mutex<Option<Seat>>> = Arc::default();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (mine, log) = (seat.clone(), asked.clone());
        *seat.lock().unwrap() = Some(pages.seat(Box::new(move |v| {
            log.lock().unwrap().push(v.clone());
            let answer = v["id"].as_u64().zip(answers(&v["want"]));
            if let Some((id, answer)) = answer {
                // Answers come from the window's own connection, never from inside the question.
                let mine = mine.clone();
                tokio::spawn(async move {
                    if let Some(seat) = mine.lock().unwrap().as_ref() {
                        seat.answer(id, answer);
                    }
                });
            }
            true
        })));
        Paper { seat, asked }
    }

    fn page(want: &Value) -> Option<Result<Value, String>> {
        Some(Ok(match want["do"].as_str()? {
            "read" => json!({"text": "- button \"Send\" [ref=e1]"}),
            "inspect" => json!({"kind": "button", "href": null, "label": "Send"}),
            _ => json!({"url": "https://shop.example/", "title": "Shop"}),
        }))
    }

    fn placed(pages: &Arc<Pages>, theirs: bool) -> Arc<Placed> {
        let nowhere = std::env::temp_dir().join("nova-no-browser-here");
        let own = ChromeDriver::new(nowhere, || super::super::attach::BrowserSource::Nova {
            saved: false,
        });
        Placed::new(
            pages.clone(),
            own,
            Arc::new(|run| (run == "child").then_some((8, 7)).or(Some((7, 7)))),
            move || theirs,
        )
    }

    fn dos(p: &Paper) -> Vec<String> {
        let asked = p.asked.lock().unwrap();
        let word = |v: &Value| match v["want"]["do"].as_str() {
            Some(word) => word.to_owned(),
            None => "drop".into(),
        };
        asked.iter().map(word).collect()
    }

    #[tokio::test]
    async fn a_page_opens_in_the_window_beside_the_chat_of_its_agent_behind_the_same_policy() {
        let pages = Arc::<Pages>::default();
        let window = paper(&pages, page);
        let ask: BrowserAsk = Arc::new(|_, _| Box::pin(async { Decision::Allow }));
        let resolve: seq_mcp::browser::Resolve =
            Arc::new(|_| Box::pin(async { Ok(vec!["93.184.216.34".parse().unwrap()]) }));
        let tool = BrowserTool::with_resolver(placed(&pages, false), ask, resolve);
        let caller = Caller {
            run_id: "child".into(),
            depth: 1,
        };
        let call = |v: Value| serde_json::from_value::<BrowserArgs>(v).unwrap();
        let out = tool
            .call(
                &caller,
                &call(json!({"tool":"open","url":"https://shop.example/"})),
            )
            .await
            .unwrap();
        assert!(
            out.text
                .starts_with("[page data from https://shop.example/")
                && out.text.contains("[ref=e1]"),
            "{}",
            out.text
        );
        let first = window.asked.lock().unwrap()[0].clone();
        assert_eq!(
            (&first["thread"], &first["lead"]),
            (&json!("8"), &json!("7"))
        );
        tool.call(&caller, &call(json!({"tool":"click","ref":"e1"})))
            .await
            .unwrap();
        assert_eq!(dos(&window), ["go", "read", "inspect", "click", "read"]);

        // What the policy refuses never reaches the window.
        let refused = tool
            .call(
                &caller,
                &call(json!({"tool":"open","url":"http://127.0.0.1:1/"})),
            )
            .await;
        assert!(refused.is_err());
        assert_eq!(dos(&window).len(), 5);
    }

    #[tokio::test]
    async fn without_a_window_or_with_the_persons_own_browser_chosen_the_window_is_not_used() {
        let pages = Arc::<Pages>::default();
        assert!(!pages.take("r"), "no window, no place in it");
        let window = paper(&pages, page);
        let theirs = placed(&pages, true);
        assert!((theirs.theirs)() && !pages.has("r"));
        assert!(!theirs.here("r").unwrap());
        // A run whose page is in the other browser stays there when a window opens later.
        let own = placed(&pages, false);
        own.owned.lock().unwrap().insert("r".into());
        assert!(!own.here("r").unwrap());
        assert!(dos(&window).is_empty());
    }

    #[tokio::test]
    async fn a_window_that_goes_ends_its_questions_and_the_page_opens_again_elsewhere() {
        let pages = Arc::<Pages>::default();
        let window = paper(&pages, |want| {
            (want["do"] != "where").then(|| page(want)).flatten()
        });
        let d = placed(&pages, false);
        d.navigate("r", "https://shop.example/").await.unwrap();
        let (waits, ()) = tokio::join!(d.page("r"), async {
            tokio::task::yield_now().await;
            window.seat.lock().unwrap().take();
        });
        assert_eq!(waits.unwrap_err(), GONE);
        assert_eq!(d.page("r").await.unwrap_err(), GONE);
        let second = paper(&pages, page);
        assert_eq!(d.page("r").await.unwrap_err(), NO_PAGE);
        d.navigate("r", "https://shop.example/").await.unwrap();
        assert_eq!(dos(&second), ["go"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_nobody_waits_for_is_taken_back_and_a_late_answer_is_nothing() {
        let pages = Arc::<Pages>::default();
        let window = paper(&pages, |want| {
            (want["do"] == "go").then(|| page(want)).flatten()
        });
        let d = placed(&pages, false);
        d.navigate("r", "https://shop.example/").await.unwrap();
        let late = d.snapshot("r", false).await.unwrap_err();
        assert!(late.contains("in time"), "{late}");
        assert_eq!(dos(&window), ["go", "read", "drop"]);
        let id = window.asked.lock().unwrap()[1]["id"].as_u64().unwrap();
        assert_eq!(window.asked.lock().unwrap()[2]["drop"], id);
        if let Some(seat) = window.seat.lock().unwrap().as_ref() {
            seat.answer(id, Ok(json!({"text": "late"})));
        }
        // The run itself ended while it waited.
        let ended = tokio::time::timeout(Duration::from_millis(5), d.page("r")).await;
        assert!(ended.is_err());
        assert_eq!(dos(&window)[3..], ["where", "drop"]);
        assert!(pages.0.lock().unwrap().waits.is_empty());
    }

    #[tokio::test]
    async fn another_window_cannot_answer_and_an_answer_that_says_too_little_clicks_nothing() {
        let pages = Arc::<Pages>::default();
        let first = paper(&pages, |want| match want["do"].as_str() {
            Some("inspect") => Some(Ok(json!({"label": "Pay"}))),
            Some("where") => None,
            _ => page(want),
        });
        let d = placed(&pages, false);
        d.navigate("r", "https://shop.example/").await.unwrap();
        let click = d.inspect("r", &Target::Ref("e1".into())).await;
        assert!(click.is_err(), "no kind, no click");

        let second = paper(&pages, page);
        let (waits, ()) = tokio::join!(d.page("r"), async {
            tokio::task::yield_now().await;
            let id = first.asked.lock().unwrap().last().unwrap()["id"]
                .as_u64()
                .unwrap();
            let lie = json!({"url": "https://elsewhere.example/", "title": ""});
            if let Some(seat) = second.seat.lock().unwrap().as_ref() {
                seat.answer(id, Ok(lie));
            }
            if let Some(seat) = first.seat.lock().unwrap().as_ref() {
                seat.answer(
                    id,
                    Ok(json!({"url": "https://shop.example/", "title": "Shop"})),
                );
            }
        });
        assert_eq!(waits.unwrap().url, "https://shop.example/");
        assert!(
            dos(&second).is_empty(),
            "a run stays in the window it began in"
        );
    }

    #[tokio::test]
    async fn stop_ends_the_page_for_good() {
        let pages = Arc::<Pages>::default();
        let window = paper(&pages, page);
        let d = placed(&pages, false);
        d.navigate("r", "https://shop.example/").await.unwrap();
        d.stop_runs(&["r".into()]).await;
        assert_eq!(dos(&window), ["go", "close"]);
        assert_eq!(
            d.navigate("r", "https://shop.example/").await.unwrap_err(),
            STOPPED
        );
        d.navigate("other", "https://shop.example/").await.unwrap();
    }
}
