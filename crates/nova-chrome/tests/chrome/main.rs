//! A tab of a Chrome of our own, lent with the button of the real extension and through the real relay, and an agent
//! that works in it. The site is on this computer.
#![cfg(windows)]

mod browser;
#[allow(dead_code, reason = "the tests of the pages ask more of it")]
#[path = "../../../nova-pages/tests/pages/site.rs"]
mod site;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use browser::Browser;
use nova_chrome::{Door, What};
use nova_link::{Door as _, Local};
use nova_pages::chrome::Tab;
use nova_pages::{Answer, Ask, End, Holder, News, Uuid, Want};
use serde_json::{Value, json};
use site::Site;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ME: Uuid = Uuid::from_u128(7);

type Heard = Arc<Mutex<Vec<(u64, News)>>>;

struct World {
    browser: Browser,
    site: Site,
    tabs: Arc<Mutex<Vec<(u64, Tab)>>>,
    heard: Heard,
    door: Option<Door>,
    name: String,
    folder: tempfile::TempDir,
}

/// Goes last, whatever happens in between.
impl Drop for World {
    fn drop(&mut self) {
        let _ = nova_chrome::forget(&self.name);
    }
}

fn until<T>(what: &str, mut so: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(found) = so() {
            return found;
        }
        assert!(Instant::now() < end, "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

impl World {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        // A name of its own, so that nothing the person has is touched.
        let name = format!("work.nova.test{}", std::process::id());
        let program = env!("CARGO_BIN_EXE_chrome-relay");
        let extension = nova_chrome::introduce(folder.path(), program.as_ref(), &name).expect("Chrome knows it");
        let browser = Browser::new(folder.path(), &extension);
        assert_eq!(browser.extension, nova_chrome::ID);
        let mut it =
            Self { browser, site: Site::new(), tabs: Arc::default(), heard: Arc::default(), door: None, name, folder };
        it.nova_opens();
        it
    }

    fn nova_opens(&mut self) {
        let (tabs, heard) = (self.tabs.clone(), self.heard.clone());
        let door = Door::open(self.folder.path(), move |number, what| match what {
            What::Lent(tab) => tabs.lock().expect("the list").push((number, tab)),
            What::News(news) => heard.lock().expect("the list").push((number, news)),
        });
        self.door = Some(door.expect("a door"));
    }

    fn hears(&self, what: &str, so: impl Fn(&News) -> bool) {
        until(what, || self.heard.lock().expect("the list").iter().any(|(_, news)| so(news)).then_some(()));
    }

    /// Opens a page as the person does and lends it.
    fn lend(&mut self, path: &str) -> (String, Tab) {
        let tab = self.browser.open(&self.site.at(path));
        let before = self.tabs.lock().expect("the list").len();
        self.browser.press(&tab);
        let end = Instant::now() + Duration::from_secs(5);
        while self.tabs.lock().expect("the list").len() == before {
            assert!(Instant::now() < end, "it is not lent; the button says {:?}", self.browser.button());
            std::thread::sleep(Duration::from_millis(10));
        }
        let lent = self.tabs.lock().expect("the list")[before].1.clone();
        (tab, lent)
    }
}

fn start(tab: &Tab, want: Want) -> Arc<Mutex<Option<Answer>>> {
    let slot = Arc::new(Mutex::new(None));
    let into = slot.clone();
    tab.ask(Ask { by: ME, want, limit: Duration::from_secs(14), alone: None }, move |answer| {
        assert!(into.lock().expect("the list").replace(answer).is_none(), "answered twice");
    });
    slot
}

fn run(tab: &Tab, program: &str) -> Answer {
    let slot = start(tab, Want::Run { program: program.into(), folder: None });
    until("an answer", || slot.lock().expect("the list").take())
}

#[track_caller]
fn does(tab: &Tab, program: &str) -> String {
    let answer = run(tab, program);
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    answer.text
}

#[test]
fn an_agent_fills_in_a_form_in_the_tab_that_is_lent() {
    let mut w = World::new();
    let (tab, lent) = w.lend("/form");
    let slot = start(&lent, Want::Look { all: false, picture: true });
    let look = until("a look", || slot.lock().expect("the list").take());
    assert!(look.text.contains("field \"Name\"") && look.seen.is_some(), "{}", look.text);
    let said = does(
        &lent,
        r#"type("Name", "Ada"); type("Mail", "ada@example.org"); type("Password", "secret-1"); choose("Country", "Norway");
           press("I agree"); type("Day", "2026-12-24"); say(read("Password")); press("Send"); say(read("css=h1"));
           return read("css=#number")"#,
    );
    assert_eq!(said, "(hidden)\nThank you, Ada\n4711");
    assert_eq!(w.browser.asks(&tab, "document.querySelector('h1').innerText"), "Thank you, Ada");
    let at = w.site.at("/sent");
    w.hears("its new address", |n| *n == News::Address(at.clone()));
    w.hears("its new title", |n| matches!(n, News::Title(t) if t == "/sent"));
    w.hears("who has it", |n| *n == News::Held(Holder::Agent(ME)));
}

#[test]
fn the_agent_reaches_no_other_tab() {
    let mut w = World::new();
    let other = w.browser.open(&w.site.at("/form"));
    let (tab, lent) = w.lend("/links");
    assert_ne!(tab, other);
    does(&lent, &format!("goto('http://localhost:{}/form')", w.site.port));
    does(&lent, r#"type("Name", "Ada")"#);
    assert_eq!(w.browser.asks(&tab, "document.querySelector('[name=name]').value"), "Ada");
    assert_eq!(w.browser.asks(&other, "document.querySelector('[name=name]').value"), "");
}

#[test]
fn it_ends_with_one_press_wherever_the_person_is() {
    let mut w = World::new();
    let over = |lent: &Tab| {
        let answer = run(lent, "return read()");
        assert_eq!((answer.end, answer.text.as_str()), (End::Gone, "The person does not lend this tab any more."));
    };
    // In Chrome, in the middle of a program.
    let (tab, lent) = w.lend("/form");
    let slot = start(&lent, Want::Run { program: "while (true) pause(0.05)".into(), folder: None });
    w.hears("the agent has it", |n| *n == News::Held(Holder::Agent(ME)));
    w.browser.press(&tab);
    let answer = until("its end", || slot.lock().expect("the list").take());
    let said = "Stopped here. The person does not lend this tab any more.";
    assert_eq!((answer.end, answer.text.as_str()), (End::Gone, said));
    w.hears("the end", |n| *n == News::Failed("Sharing was stopped in Chrome.".into()));
    over(&lent);
    // In Nova.
    let (tab, lent) = w.lend("/form");
    assert!(w.browser.button().contains("take it back"));
    lent.end();
    over(&lent);
    until("the button", || (w.browser.button() == "Share this tab with Nova").then_some(()));
    // The same tab once more, and it is closed.
    let before = w.tabs.lock().expect("the list").len();
    w.browser.press(&tab);
    let lent = until("the tab again", || w.tabs.lock().expect("the list").get(before).map(|(_, tab)| tab.clone()));
    does(&lent, "return read()");
    w.browser.close(&tab);
    w.hears("the end", |n| *n == News::Failed("The tab was closed.".into()));
    over(&lent);
    // Nova is closed: the button says so, and nothing is lent.
    w.door = None;
    let tab = w.browser.open(&w.site.at("/links"));
    w.browser.press(&tab);
    until("the button", || w.browser.button().starts_with("Nova isn't open").then_some(()));
}

#[test]
fn the_person_takes_the_tab_and_gives_it_back() {
    let mut w = World::new();
    let (tab, lent) = w.lend("/form");
    let slot =
        start(&lent, Want::Run { program: r#"type("Name", "Ada"); while (true) pause(0.05)"#.into(), folder: None });
    until("the word", || (w.browser.asks(&tab, "document.querySelector('[name=name]').value") == "Ada").then_some(()));
    lent.take();
    assert_eq!(until("its end", || slot.lock().expect("the list").take()).end, End::Taken);
    assert_eq!(run(&lent, "return read()").end, End::Taken);
    lent.give_back();
    assert!(does(&lent, "return read()").contains("Name: Ada"));
}

#[test]
fn frames_dialogs_and_new_tabs_are_as_on_a_page_of_novas_own() {
    let mut w = World::new();
    let (_, lent) = w.lend("/around");
    let said = does(&lent, r#"type("Card number", "4242"); press("Pay"); return readAll("css=#out")"#);
    assert_eq!(said, r#"["Paid with 4242"]"#);
    let asks = w.site.at("/asks");
    let said = does(&lent, &format!(r#"goto("{asks}"); press("Greet"); answer(true, "Ada"); return read("css=#out")"#));
    assert_eq!(said, "Hello Ada");
    assert!(does(&lent, r#"press("Delete")"#).contains("Delete it?"));
    assert_eq!(does(&lent, r#"answer(false); return read("css=#out")"#), "Kept");
    let links = w.site.at("/links");
    let said = does(&lent, &format!(r#"goto("{links}"); press("Two")"#));
    assert!(said.contains("another tab, which is not lent to you") && said.contains("/two"), "{said}");
    // That new tab lies in front now. The one that is lent goes on behind it.
    let form = w.site.at("/form");
    let said = does(&lent, &format!(r#"goto("{form}"); type("Name", "Ada"); picture(); back(); return look()"#));
    assert!(said.contains("link \"Two\""), "{said}");
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let why = run(&lent, &format!(r#"goto("http://127.0.0.1:{shut}/")"#));
    assert!(why.end == End::Failed && why.text.contains("the site isn't responding"), "{}", why.text);
}

/// Whatever Nova asks for: here Nova itself says words that it never says.
#[test]
fn the_extension_refuses_what_is_not_lent() {
    let mut w = World::new();
    w.door = None;
    let other = w.browser.open(&w.site.at("/form"));
    let tab = w.browser.open(&w.site.at("/links"));
    let mut nova = Raw::new(w.folder.path());
    w.browser.press(&tab);
    nova.says(&json!({ "ready": true }));
    assert_eq!(nova.hears(), json!({ "lent": true }));
    let mut asks = |method: &str, params: Value, session: Option<&str>| {
        nova.says(&json!({ "id": 1, "method": method, "params": params, "session": session }));
        nova.hears()
    };
    assert_eq!(asks("Page.getFrameTree", json!({}), None)["result"]["frameTree"]["frame"]["url"], w.site.at("/links"));
    for method in
        ["Network.getCookies", "Storage.getCookies", "Target.getTargets", "Target.attachToTarget", "Page.close"]
    {
        assert_eq!(asks(method, json!({ "targetId": other }), None)["error"], "This is not lent.", "{method}");
    }
    for address in ["file:///C:/", "chrome://settings", "javascript:alert(1)", " file:///C:/"] {
        let no = asks("Page.navigate", json!({ "url": address }), None);
        assert_eq!(no["error"], "This address is not lent.", "{address}");
    }
    assert_eq!(asks("Page.getFrameTree", json!({}), Some(&other))["error"], "This frame is gone.");
}

/// The window's end of the line, by hand.
struct Raw {
    threads: tokio::runtime::Runtime,
    door: nova_link::LocalDoor,
    line: Option<Box<dyn nova_link::Stream>>,
}

impl Raw {
    fn new(folder: &std::path::Path) -> Self {
        let threads = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a session");
        let door = threads.block_on(async { Local::of(&folder.join("chrome")).and_then(|it| it.listen()) });
        Self { threads, door: door.expect("a door"), line: None }
    }

    fn says(&mut self, word: &Value) {
        let word = word.to_string();
        self.threads.block_on(async {
            if self.line.is_none() {
                self.line = Some(self.door.next().await.expect("the relay"));
            }
            let line = self.line.as_mut().expect("a line");
            line.write_u32_le(word.len() as u32).await.expect("it listens");
            line.write_all(word.as_bytes()).await.expect("it listens");
        });
    }

    /// The next answer. What the page does by itself is passed over.
    fn hears(&mut self) -> Value {
        let line = self.line.as_mut().expect("a line");
        self.threads.block_on(async {
            loop {
                let mut word = vec![0; line.read_u32_le().await.expect("a word") as usize];
                line.read_exact(&mut word).await.expect("a word");
                let word: Value = serde_json::from_slice(&word).expect("JSON");
                if word["event"].is_null() {
                    return word;
                }
            }
        })
    }
}

/// The list in the extension is what Nova says, no more and no less.
#[test]
fn the_extension_lets_through_only_what_nova_says() {
    let words = include_str!("../../extension/lend.js");
    let list = words.split("const WORDS = new Set([").nth(1).and_then(|w| w.split("]);").next()).expect("the list");
    let list: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
    assert_eq!(list, nova_pages::chrome::WORDS);
}

#[test]
fn only_our_extension_is_answered() {
    assert!(nova_chrome::is_call(&format!("chrome-extension://{}/", nova_chrome::ID)));
    for other in ["chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/", "host", "--data", ""] {
        assert!(!nova_chrome::is_call(other), "{other}");
    }
}
