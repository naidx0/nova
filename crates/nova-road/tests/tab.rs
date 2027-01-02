//! The small browser view drives the same desk, keep order and engine as the native application.
#![allow(clippy::unwrap_used)]
#[path = "tab/room.rs"]
mod room;
mod support;
#[path = "../src/tab.rs"]
mod tab;

use nova_desk::{Desk, Out};
use nova_host::{Limits, Options, Pretend, Within};
use nova_link::Local;
use nova_model::{
    Down, Errand, ErrandId, Row, Stands, ThingId, Up,
    plans::{By, DoPlan, Set},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::timeout};

type Saved = BTreeMap<String, Vec<u8>>;
struct Window {
    desk: Desk,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    saved: Saved,
    inbox: tab::Inbox,
    last: tab::Pictures,
}

/// The button of the large card that is called so, as the page presses it.
fn button(row: &Value, words: &str) -> Value {
    let all = row["card"]["buttons"].as_array().unwrap_or_else(|| panic!("no large card: {row}"));
    let one = all.iter().find(|it| it["words"] == words).unwrap_or_else(|| panic!("no {words} in {all:?}"));
    json!({"action":"press", "at":row["at"], "seen":row["seen"], "button":one["n"]})
}

fn why(row: &Value) -> String {
    row["card"]["why"].as_array().unwrap().iter().filter_map(Value::as_str).collect()
}

/// What waits, without the heads and what was just answered.
fn waits(screen: &Value) -> Vec<&Value> {
    screen["inbox"]["rows"].as_array().map_or(vec![], |all| all.iter().filter(|row| row["seen"].is_string()).collect())
}

impl Window {
    fn new(dir: &Path, saved: Saved, luck: u8) -> Self {
        Self::on(Local::of(dir).unwrap(), saved, luck)
    }
    fn on(road: impl nova_link::Road, saved: Saved, luck: u8) -> Self {
        let mut desk = Desk::open(saved.clone(), 1_750_000_000_000, [luck; 16]);
        desk.link("web");
        let (up, down) = nova_link::connect(road, "tab");
        Self { desk, up, down, saved, inbox: tab::Inbox::default(), last: tab::Pictures::default() }
    }
    fn flush(&mut self) {
        self.inbox.asks(&mut self.desk);
        let outputs = tab::takes(&mut self.desk);
        self.deliver(outputs);
    }
    fn deliver(&mut self, outputs: Vec<Out>) {
        for output in outputs {
            match output {
                Out::Keep { name, bytes, .. } => {
                    if let Some(piece) = bytes {
                        self.saved.insert(name, piece);
                    } else {
                        self.saved.remove(&name);
                    }
                }
                Out::Say { up, .. } => self.up.send(up).unwrap(),
                Out::Show(_) => {}
            }
        }
    }
    fn screen(&mut self) -> Value {
        self.inbox.turn(&self.desk);
        let mut screen = tab::view(&self.desk);
        assert_eq!(tab::picture(&self.desk, &mut self.last).whole(), screen, "what is kept is what stands there");
        screen["inbox"] = json!(self.inbox.view(&self.desk));
        screen
    }
    fn takes(&mut self, command: &Value) -> bool {
        let command = command.to_string();
        tab::act(&mut self.desk, &command) || self.inbox.act(&mut self.desk, &command).is_some()
    }
    fn press(&mut self, mut command: Value) {
        // As the page does: what stands in the box goes along.
        if command["action"] == "send" || command["action"] == "steer" {
            command["text"] = tab::view(&self.desk)["draft"].clone();
        }
        assert!(self.takes(&command), "the tab rejected its own control: {command}");
        self.flush();
    }
    async fn until(&mut self, label: &str, check: impl Fn(&Value) -> bool) -> Value {
        timeout(Duration::from_secs(20), async {
            loop {
                self.flush();
                let screen = self.screen();
                if check(&screen) {
                    return screen;
                }
                let down = self.down.recv().await.unwrap();
                self.desk.hear("web", down);
            }
        })
        .await
        .unwrap_or_else(|_| panic!("still waiting for {label}: {}", self.screen()["inbox"]))
    }
}

/// As the worker makes it when it begins.
fn with_saved(desk: &Desk, page: &mut Vec<u8>) -> (Value, bool) {
    let (screen, new) = tab::with_saved(desk, &mut tab::Pictures::default(), page);
    (screen.whole(), new)
}

fn shows(screen: &Value, text: &str) -> bool {
    screen["rows"].as_array().unwrap().iter().any(|row| row["text"] == text)
}

#[tokio::test]
async fn a_tab_can_answer_steer_stop_and_reopen_its_work() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("turns");
    let options = Options {
        folder: dir.path().into(),
        name: "Here".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: log.clone() })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    assert!(thread.is_string());
    win.press(json!({"action":"edit","thread":thread,"text":"choose North, South\nsay The gate is open\nwait"}));
    assert!(tab::view(&win.desk)["draft"].as_str().unwrap().contains("South"));
    win.press(json!({"action":"send","thread":thread}));
    let view = win.until("choices", |v| v["rows"].as_array().unwrap().iter().any(|r| r["choices"][1] == "South")).await;
    let ask = &view["rows"].as_array().unwrap().iter().find(|r| r["choices"][1] == "South").unwrap()["ask"];
    assert!(!tab::act(&mut win.desk, &json!({"action":"choose","thread":thread,"ask":ask,"index":2}).to_string()));
    win.press(json!({"action":"choose","thread":thread,"ask":ask,"index":1}));
    win.until("reply", |v| shows(v, "The gate is open")).await;
    win.press(json!({"action":"edit","thread":thread,"text":"Follow the river"}));
    win.press(json!({"action":"steer","thread":thread}));
    win.until("change", |v| shows(v, "And: Follow the river") && v["running"] == true).await;
    win.press(json!({"action":"stop","thread":thread}));
    win.until("stop", |v| v["running"] == false && shows(v, "And: Follow the river")).await;
    win.press(json!({"action":"edit","thread":thread,"text":"A draft"}));
    let saved = std::mem::take(&mut win.saved);
    drop(win);
    let mut reopened = Window::new(dir.path(), saved, 2);
    let screen = reopened
        .until("a fresh list", |v| {
            v["reach"] == "Here" && v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)
        })
        .await;
    assert_eq!(screen["draft"], "A draft");
    reopened.press(json!({"action":"new"}));
    assert!(!tab::act(&mut reopened.desk, &json!({"action":"send","thread":thread,"text":"A draft"}).to_string()));
    reopened.press(json!({"action":"open","thread":thread}));
    let final_view = reopened.until("history", |v| shows(v, "And: Follow the river")).await;
    assert!(shows(&final_view, "The gate is open"));
    assert_eq!(final_view["draft"], "A draft");
    let log = std::fs::read_to_string(log).unwrap();
    // How it was started is three lines: the model, what its tools hear, and what it was told about the place.
    let mut lines =
        log.lines().filter(|l| !l.starts_with("start ") && !l.starts_with("about ") && !l.starts_with("who "));
    assert_eq!(lines.next(), Some("say choose North, South / say The gate is open / wait"));
    assert!(lines.next().is_some_and(|l| l.starts_with("answer ") && l.ends_with(" Picked([1])")));
    assert_eq!(lines.next(), Some("steer Follow the river"));
    assert_eq!(lines.next(), Some("stop"));
    assert!(lines.next().is_none());
}

/// Own words under a question are its answer, as in the window. What was begun before the question came is a message.
#[tokio::test]
async fn own_words_answer_the_question_that_stands_over_the_box() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    win.until("the first list", |v| v["reach"] == "Here").await;
    // With Bypass nobody is asked for a command.
    win.desk.let_agents(0, nova_model::Rights::Asks);
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    let asks = "free How many days? Seven, Thirty\nask rm -r old\nsay Over";
    win.press(json!({"action":"edit","thread":thread,"text":asks}));
    win.press(json!({"action":"send","thread":thread}));
    let open = |v: &Value| v["rows"].as_array().unwrap().iter().find(|r| r["choices"][0].is_string()).cloned();
    let days = open(&win.until("a question", |v| open(v).is_some()).await).unwrap();
    assert_eq!(days["own"], "Or type your own answer");
    win.press(json!({"action":"edit","thread":thread,"text":"Fourteen"}));
    win.press(json!({"action":"send","thread":thread,"ask":days["ask"]}));
    let view = win.until("leave for a command", |v| open(v).is_some_and(|it| it["wants"] == "rm -r old")).await;
    assert!(view["rows"].as_array().unwrap().iter().any(|r| r["answer"] == "Fourteen"), "{}", view["rows"]);
    assert_eq!(view["draft"], "");
    let leave = open(&view).unwrap();
    assert_eq!(leave["own"], "Or tell it what to do instead");
    win.press(json!({"action":"edit","thread":thread,"text":"Move"}));
    assert!(
        !tab::act(&mut win.desk, &json!({"action":"send","thread":thread,"text":"Move","ask":days["ask"]}).to_string()),
        "that one is answered"
    );
    win.press(json!({"action":"send","thread":thread,"ask":leave["ask"]}));
    win.until("a no, and the words", |v| shows(v, "Move") && open(v).is_none()).await;
}

/// Two pages of one person. What one says is heard while one waits for the other.
struct Two {
    desk: Window,
    phone: Window,
    thread: Value,
    now: i64,
}

impl Two {
    async fn until(&mut self, label: &str, check: impl Fn(&Value, &Value) -> bool) -> (Value, Value) {
        for _ in 0..800 {
            for window in [&mut self.desk, &mut self.phone] {
                while let Ok(down) = window.down.try_recv() {
                    window.desk.hear("web", down);
                }
                window.flush();
            }
            let (desk, phone) = (tab::view(&self.desk.desk), tab::view(&self.phone.desk));
            if check(&desk, &phone) {
                return (desk, phone);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("still waiting for {label}")
    }

    /// A second passes behind it, so it is written.
    fn types(&mut self, phone: bool, was: &str, text: &str) {
        let window = if phone { &mut self.phone } else { &mut self.desk };
        window.press(json!({"action":"edit","thread":self.thread,"text":text,"was":was}));
        self.now += 2_000;
        self.desk.desk.time(self.now);
        self.phone.desk.time(self.now);
    }
}

#[tokio::test]
async fn a_draft_sent_from_the_phone_stays_sent_when_the_desks_list_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 68);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    let id = serde_json::from_value(thread.clone()).unwrap();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello")).await;
    let mut desk = Window::new(dir.path(), Saved::new(), 69);
    desk.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
    desk.press(json!({"action":"open","thread":thread}));
    let mut two = Two { desk, phone, thread: thread.clone(), now: 1_750_000_000_000 };
    let text = "say Sunday hours";
    two.types(true, "", text);
    two.until("the copy", |desk, _| desk["draft"] == text).await;
    let Two { mut desk, mut phone, .. } = two;
    let mut saved = std::mem::take(&mut desk.saved);
    drop(desk);
    saved.retain(|name, _| !name.starts_with("host-"));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Sunday hours")).await;
    let mut again = Window::new(dir.path(), saved.clone(), 70);
    assert_eq!(again.desk.paper(id).text, text);
    again.until("the sent copy to leave the box", |v| shows(v, "Sunday hours") && v["draft"] == "").await;

    // Open the very same saved state after the whole session is gone.
    phone.desk.delete(id);
    phone.flush();
    again.until("deleted", |v| v["current"] != thread).await;
    drop(again);
    let mut again = Window::new(dir.path(), saved, 71);
    let cold = again.until("the full list", |v| v["reach"] == "Here").await;
    assert!(waits(&cold).is_empty());
    assert_eq!(again.desk.paper(id).text, text);
}

#[tokio::test]
async fn the_phone_recovers_the_last_edit_after_the_thread_is_already_gone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut desk = Window::new(dir.path(), Saved::new(), 65);
    desk.until("the first list", |v| v["reach"] == "Here").await;
    desk.press(json!({"action":"new"}));
    let thread = desk.screen()["current"].clone();
    desk.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    desk.press(json!({"action":"send","thread":thread}));
    desk.until("the answer", |v| shows(v, "Hello")).await;
    let mut phone = Window::new(dir.path(), Saved::new(), 66);
    phone.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
    phone.press(json!({"action":"new"}));
    let other = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":other,"text":"Other draft"}));
    phone.press(json!({"action":"open","thread":thread}));
    let mut draft = tab::Draft::default();
    draft.shown(&phone.desk);
    let words = "Sunday 雨\nKeep the last line.";
    let recover = json!({"action":"recover","thread":thread,"text":words}).to_string();
    assert!(!draft.finish(&mut phone.desk, &recover), "still open");
    desk.desk.delete(serde_json::from_value(thread.clone()).unwrap());
    desk.flush();
    let before = phone.until("deleted", |v| v["current"] != thread).await;
    assert!(waits(&before).is_empty());
    draft.shown(&phone.desk);
    draft.shown(&phone.desk); // A redraw may precede the acknowledgement.
    for message in [
        json!({"action":"recover","thread":ThingId::new(),"text":"Never shown"}),
        json!({"action":"recover","thread":other,"text":"Another session"}),
        json!({"action":"edit","thread":thread,"text":"Sunday"}),
        json!({"action":"send","thread":thread,"text":words}),
    ] {
        assert!(!phone.takes(&message));
        assert!(!draft.finish(&mut phone.desk, &message.to_string()));
    }
    assert!(draft.finish(&mut phone.desk, &recover));
    assert!(!draft.finish(&mut phone.desk, &recover), "already recovered");
    phone.flush();
    let screen = phone.screen();
    assert_eq!(screen["current"], before["current"]);
    assert_eq!(screen["draft"], before["draft"]);
    assert_eq!(screen["threads"], before["threads"]);
    assert_eq!(waits(&screen).len(), 1);
    assert_eq!(waits(&screen)[0]["card"]["shows"]["words"], words);
    let saved = std::mem::take(&mut phone.saved);
    drop(phone);
    let mut reopened = Window::new(dir.path(), saved, 67);
    let cold = reopened.until("reconnected", |v| v["reach"] == "Here").await;
    let put = button(waits(&cold)[0], "Open draft");
    reopened.press(put);
    assert_eq!(reopened.screen()["draft"], words);
    reopened.press(json!({"action":"open","thread":other}));
    assert_eq!(reopened.screen()["draft"], "Other draft");
    assert!(!std::fs::read_to_string(dir.path().join("turns")).unwrap().contains("Keep the last line."));
}

/// No line came about for a minute, and nobody knows why. The phone says that, and not that the computer is away.
#[tokio::test]
async fn a_computer_that_only_does_not_answer_is_not_called_away() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    let now = phone.desk.now();
    let stands = |phone: &mut Window| {
        let it = phone.screen();
        json!([it["reach"], it["silent"], it["status"]])
    };
    phone.desk.hear("web", Down::Bye { words: nova_link::COMING.into() });
    assert_eq!(stands(&mut phone), json!(["Connecting", false, ""]));
    phone.desk.time(now + 60_000);
    assert_eq!(stands(&mut phone), json!(["Away", true, "Not responding"]));
    // Now it is known.
    phone.desk.hear("web", Down::Bye { words: nova_link::AWAY.into() });
    assert_eq!(stands(&mut phone), json!(["Away", false, nova_link::AWAY]));
}

#[tokio::test]
async fn the_phone_can_keep_a_deleted_threads_words_once_or_explicitly_throw_them_away() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut desk = Window::new(dir.path(), Saved::new(), 67);
    desk.until("the first list", |v| v["reach"] == "Here").await;
    for discard in [false, true] {
        desk.press(json!({"action":"new"}));
        let thread = tab::view(&desk.desk)["current"].clone();
        desk.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
        desk.press(json!({"action":"send","thread":thread}));
        desk.until("the first answer", |v| shows(v, "Hello")).await;
        let mut phone = Window::new(dir.path(), Saved::new(), 68);
        phone.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
        phone.press(json!({"action":"open","thread":thread}));
        let words = "Close at six on Sunday 雨\nKeep both lines.";
        phone.press(json!({"action":"edit","thread":thread,"text":words}));
        assert!(waits(&phone.screen()).is_empty(), "not a deleted session");
        desk.desk.delete(serde_json::from_value(thread.clone()).unwrap());
        desk.flush();
        let screen = phone.until("gone", |v| !v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
        let row = waits(&screen)[0];
        assert_eq!(row["card"]["shows"], json!({"words":words, "by":nova_desk::words::TYPED_BEFORE_IT_WENT}));
        assert_eq!(row["who"], "Saved draft");
        let mut press = button(row, if discard { "Discard draft" } else { "Open draft" });
        let mut old = press.clone();
        old["seen"] = json!("what stood there before");
        assert!(!phone.takes(&old), "the words changed");
        if discard {
            assert!(!phone.takes(&press), "nobody said that they are sure");
            press["sure"] = json!(true);
        }
        phone.press(press.clone());
        assert!(!phone.takes(&press), "already answered");
        let after = phone.screen();
        assert!(waits(&after).is_empty());
        assert_ne!(after["current"], thread);
        assert_eq!(after["draft"], if discard { "" } else { words });
        let saved = std::mem::take(&mut phone.saved);
        drop(phone);
        let mut reopened = Window::new(dir.path(), saved, 69);
        let cold = reopened.until("fresh list", |v| v["reach"] == "Here").await;
        assert!(waits(&cold).is_empty());
        assert_eq!(cold["draft"], after["draft"]);
        assert!(!std::fs::read_to_string(dir.path().join("turns")).unwrap().contains("Keep both lines."));
    }
}

#[tokio::test]
async fn half_a_sentence_from_the_desk_is_finished_on_the_phone_and_nothing_is_lost_in_between() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut desk = Window::new(dir.path(), Saved::new(), 51);
    desk.until("the first list", |v| v["reach"] == "Here").await;
    desk.press(json!({"action":"new"}));
    let thread = tab::view(&desk.desk)["current"].clone();
    desk.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    desk.press(json!({"action":"send","thread":thread}));
    desk.until("the answer", |v| shows(v, "Hello")).await;
    let mut phone = Window::new(dir.path(), Saved::new(), 52);
    phone.desk.called("Phone");
    phone.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
    phone.press(json!({"action":"open","thread":thread}));
    let mut two = Two { desk, phone, thread: thread.clone(), now: 1_750_000_000_000 };
    two.types(false, "", "say Half");
    two.until("the words of the desk", |_, phone| phone["draft"] == "say Half").await;
    // The desk goes on while a finger is still on the phone, whose page has not drawn it yet.
    two.types(false, "say Half", "say Half a loaf");
    two.until("the words of the desk", |_, phone| phone["draft"] == "say Half a loaf").await;
    two.types(true, "say Half", "say Half a sentence");
    let both = |desk: &Value, phone: &Value| desk["also"].is_object() && phone["also"].is_object();
    let (there, here) = two.until("both say so", both).await;
    assert_eq!((&here["draft"], &here["also"]["text"]), (&json!("say Half a sentence"), &json!("say Half a loaf")));
    assert_eq!((&there["draft"], &there["also"]["text"]), (&json!("say Half a loaf"), &json!("say Half a sentence")));
    assert_eq!(
        (&here["also"]["on"], &there["also"]["on"]),
        (&json!("Also edited on Workshop"), &json!("Also edited on Phone"))
    );
    assert_eq!(here["also"]["ways"], json!([["take", "Use it"], ["both", "Both"], ["leave", "Not now"]]));
    let take = json!({"action":"draft","thread":thread,"draft":there["also"]["draft"],"rev":there["also"]["rev"],"with":"take"});
    two.desk.press(json!({"action":"new"}));
    let other = two.desk.screen()["current"].clone();
    assert_ne!(other, thread);
    two.desk.press(json!({"action":"edit","thread":other,"text":"Other draft"}));
    for way in ["take", "both", "leave"] {
        let mut late = take.clone();
        late["with"] = json!(way);
        assert!(!two.desk.takes(&late), "accepted {way} after switching threads");
        let visible = two.desk.screen();
        assert_eq!(visible["current"], other);
        assert_eq!(visible["draft"], "Other draft");
        assert!(visible["also"].is_null());
    }
    two.desk.press(json!({"action":"open","thread":thread}));
    let back = two.desk.screen();
    assert_eq!(back["draft"], there["draft"]);
    assert_eq!(back["also"], there["also"]);
    // The press belongs to the version that was shown, and to no other.
    let old = json!({"action":"draft","thread":thread,"draft":there["also"]["draft"],"rev":"1","with":"take"});
    assert!(!tab::act(&mut two.desk.desk, &old.to_string()), "it took a version nobody saw");
    // The other device did not type again, but this box changed after the press.
    let newer = "say Half a loaf tomorrow";
    two.desk.press(json!({"action":"edit","thread":thread,"was":there["draft"],"text":newer}));
    let edited = two.desk.screen();
    assert_eq!(edited["draft"], newer);
    assert_eq!(edited["also"]["draft"], take["draft"]);
    assert_eq!(edited["also"]["text"], there["also"]["text"]);
    for way in ["take", "both", "leave"] {
        let mut late = take.clone();
        late["with"] = json!(way);
        assert!(!two.desk.takes(&late), "accepted {way} after typing more");
        let visible = two.desk.screen();
        assert_eq!(visible["draft"], newer);
        assert_eq!(visible["also"], edited["also"]);
    }
    two.desk.press(json!({"action":"edit","thread":thread,"was":newer,"text":there["draft"]}));
    assert_eq!(two.desk.screen()["also"], there["also"]);
    two.desk.press(take.clone());
    assert!(!tab::act(&mut two.desk.desk, &take.to_string()), "pressed twice");
    let one = |v: &Value| v["also"].is_null() && v["draft"] == "say Half a sentence";
    two.until("one", |desk, phone| one(desk) && one(phone)).await;
    let seen = json!({"action":"send","thread":thread,"text":"say Half"});
    assert!(!tab::act(&mut two.phone.desk, &seen.to_string()), "it sent words that were not on the screen");
    two.phone.press(json!({"action":"send","thread":thread}));
    two.until("the answer", |desk, phone| shows(phone, "Half a sentence") && desk["draft"] == "").await;
}

#[tokio::test]
async fn on_the_phone_the_agents_own_list_is_told_apart_from_a_plan() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 63);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = tab::view(&phone.desk)["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"plan say Swept, say Mopped\nwait"}));
    phone.press(json!({"action":"send","thread":thread}));
    let screen = phone.until("its list", |v| !v["plan"].is_null()).await;
    assert_eq!(screen["plan"]["title"], "The agent's list");
    phone.press(offered(&screen["plan"], "Make it a plan"));
    let named = |v: &Value| !v["plan"].is_null() && v["plan"]["title"] != "The agent's list";
    let screen = phone.until("a plan", named).await;
    assert_eq!(states(&screen).len(), 2);
    offered(&screen["plan"], "Start");
}

/// The press that is called so, of the whole plan or of a step.
fn offered(plan: &Value, name: &str) -> Value {
    let steps = plan["steps"].as_array().unwrap().iter().flat_map(|step| step["lines"].as_array().unwrap());
    let all = steps.chain([&plan["foot"]]).flat_map(|line| line["acts"].as_array().unwrap());
    let found: Vec<_> = all.filter(|act| act[0] == name).collect();
    assert_eq!(found.len(), 1, "{name}: {plan}");
    json!({"action":"plan","act":found[0][1]})
}

fn states(screen: &Value) -> Vec<&str> {
    screen["plan"]["steps"].as_array().unwrap().iter().map(|step| step["state"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a_plan_from_the_desk_is_started_once_on_the_phone_and_seen_there_to_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut desk = Window::new(dir.path(), Saved::new(), 61);
    desk.until("the first list", |v| v["reach"] == "Here").await;
    desk.press(json!({"action":"new"}));
    let thread = tab::view(&desk.desk)["current"].clone();
    desk.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    desk.press(json!({"action":"send","thread":thread}));
    assert!(desk.until("the answer", |v| shows(v, "Hello")).await["plan"].is_null(), "a session without one");
    let thing = serde_json::from_value(thread.clone()).unwrap();
    let mut after = None;
    for words in ["choose Four, Five\nsay Written", "fail The bank is closed", "say Told"] {
        after = Some(desk.desk.new_step(thing, after, words));
    }
    desk.desk.do_plan(DoPlan::Title { thing, title: "Open on Sundays".into() });
    desk.flush();

    let mut phone = Window::new(dir.path(), Saved::new(), 62);
    phone.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|r| r["id"] == thread)).await;
    phone.press(json!({"action":"open","thread":thread}));
    let screen = phone.until("the plan", |v| v["plan"]["title"] == "Open on Sundays").await;
    assert_eq!(states(&screen), ["", "", ""]);
    assert_eq!(screen["plan"]["line"], "Open on Sundays");
    assert_eq!(screen["plan"]["foot"]["text"], "");
    let stale = offered(&screen["plan"], "Start");
    desk.desk.do_plan(DoPlan::Title { thing, title: "Open on Mondays".into() });
    desk.flush();
    let revised = phone.until("the revised offer", |v| v["plan"]["title"] == "Open on Mondays").await;
    assert!(!tab::act(&mut phone.desk, &stale.to_string()), "a press from the previous screen");
    let start = offered(&revised["plan"], "Start");
    phone.press(start.clone());
    assert!(!tab::act(&mut phone.desk, &start.to_string()), "the same press again");
    let screen = phone.until("its question", |v| states(v)[0] == "needs you").await;
    assert_eq!(screen["plan"]["foot"]["text"], "0 of 3 done");
    phone.press(button(waits(&screen)[0], "Five"));

    let screen = phone.until("what stopped it", |v| states(v)[1] == "stopped").await;
    assert_eq!(states(&screen), ["done", "stopped", ""]);
    let lines = |at: usize| screen["plan"]["steps"][at]["lines"][0]["text"].clone();
    assert_eq!((lines(0), lines(1)), (json!("Written"), json!("The bank is closed")));
    let again = offered(&screen["plan"], "Retry");
    let step = serde_json::from_value(screen["plan"]["steps"][1]["id"].clone()).unwrap();
    let was = "fail The bank is closed".into();
    desk.until("it, too", |v| states(v)[1] == "stopped").await;
    desk.desk.do_plan(DoPlan::Step { thing, step, set: Set::Words { words: "say Paid".into(), was } });
    desk.flush();
    phone.until("the other words", |v| v["plan"]["steps"][1]["words"] == "say Paid").await;
    phone.press(again.clone());
    let screen = phone.until("the end", |v| states(v) == ["done", "done", "done"]).await;
    assert_eq!(screen["plan"]["foot"]["text"], "3 of 3 done", "one can still read what came of it");
    assert!(!tab::act(&mut phone.desk, &again.to_string()), "a press that comes late");
}

#[tokio::test]
async fn on_the_phone_a_step_at_work_is_told_the_new_words_and_the_plan_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 63);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("the answer", |v| shows(v, "Hello")).await;
    let thing = serde_json::from_value(thread.clone()).unwrap();
    let step = win.desk.new_step(thing, None, "sleep 60000");
    win.desk.new_step(thing, Some(step), "say After");
    win.flush();
    let start = offered(&tab::view(&win.desk)["plan"], "Start");
    win.press(start);
    win.until("it works", |v| states(v)[0] == "running").await;
    let set = Set::Words { words: "sleep 50000".into(), was: "sleep 60000".into() };
    win.desk.do_plan(DoPlan::Step { thing, step, set });
    let old =
        |v: &Value| v["plan"]["steps"][0]["lines"].to_string().contains("Working with the earlier text: sleep 60000");
    let screen = win.until("the old words", old).await;
    win.press(offered(&screen["plan"], "Send a message"));
    let screen = win.until("it has heard them", |v| !old(v)).await;
    win.press(offered(&screen["plan"], "Stop"));
    let screen = win.until("it is stopped", |v| states(v) == ["stopped", ""]).await;
    offered(&screen["plan"], "Start");
    // Nobody can have the page do what it does not offer.
    let title = json!({"action":"plan","act":DoPlan::Title { thing, title: "Mine".into() }});
    assert!(!tab::act(&mut win.desk, &title.to_string()));
}

fn workshop(dir: &Path) -> Within {
    let log = dir.join("turns");
    let options = Options {
        folder: dir.into(),
        name: "Workshop".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    Within::new(options, None)
}

const SEVEN: [(&str, &str); 7] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
    ("grok", "Grok Build"),
    ("omp", "OMP"),
    ("devin", "Devin"),
    ("opencode", "OpenCode"),
];

/// They are not real either, and each has two models and two efforts. `without`: this one is signed out.
fn list_seven(dir: &Path, without: &str) {
    let one = |(name, label): (&str, &str)| {
        let model = |n| json!({"name":format!("{label} {n}"), "efforts":["low", "high"], "usual":"high"});
        json!({"name":name, "label":label, "version":"1.0.0", "signed_in":name != without, "models":[model(1), model(2)]})
    };
    // In one step, so that nobody reads half of it.
    std::fs::write(dir.join("agents.new"), json!(SEVEN.map(one)).to_string()).unwrap();
    std::fs::rename(dir.join("agents.new"), dir.join("agents.json")).unwrap();
}

/// The engine dies before it hears the window. A new database at its address belongs to another host.
#[tokio::test]
async fn only_the_original_engine_gets_the_project_its_memory_and_the_rights() {
    use nova_link::{Later, Road, Stream};
    use nova_model::{Get, Outcome, Rights};
    use std::sync::Mutex;

    struct Switch(Arc<Mutex<Local>>);
    impl Road for Switch {
        fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
            let here = self.0.lock().unwrap().clone();
            Box::pin(async move { here.dial().await })
        }
    }

    let [a, b] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let first = workshop(a.path());
    let here = Arc::new(Mutex::new(Local::of(a.path()).unwrap()));
    let mut w = Window::on(Switch(here.clone()), Saved::new(), 8);
    let next = async |w: &mut Window| timeout(Duration::from_secs(10), w.down.recv()).await.unwrap().unwrap();
    // A zero-length read follows every earlier act and the whole list.
    let through = async |w: &mut Window| {
        let mut receipts = vec![];
        loop {
            let down = next(w).await;
            let welcome = matches!(down, Down::Welcome { .. });
            if matches!(down, Down::Got { id: u64::MAX, .. }) {
                break;
            }
            if let Down::Done { id, outcome } = &down {
                assert_eq!(*outcome, Outcome::Ok);
                receipts.push(*id);
            }
            w.desk.hear("web", down);
            if welcome {
                w.flush();
                let get = Get::Older { thing: ThingId(Default::default()), before: 0, count: 0, light: false };
                w.up.send(Up::Get { id: u64::MAX, get }).unwrap();
            }
        }
        receipts
    };
    assert!(through(&mut w).await.is_empty());
    drop(first);
    // The link already knows the line broke. The window still sees the first computer.
    loop {
        let down = next(&mut w).await;
        if matches!(down, Down::Bye { .. }) {
            break;
        }
        w.desk.hear("web", down);
    }
    let project = w.desk.make_project(0, "Only here", None);
    let memory = w.desk.remember(0, "Test in this project.", Some(a.path().display().to_string()));
    w.desk.let_agents(0, Rights::Reads);
    let outputs = w.desk.take();
    let ids = outputs
        .iter()
        .filter_map(|out| match out {
            Out::Say { up: Up::Do(it), .. } => Some(it.id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 3);
    w.deliver(outputs);

    let mut other = None;
    for (dir, owner) in [(&b, false), (&a, true)] {
        let _host = workshop(dir.path());
        *here.lock().unwrap() = Local::of(dir.path()).unwrap();
        let receipts = through(&mut w).await;
        // A window without the outbox sees only what the engine really kept.
        let mut reader = Window::new(dir.path(), Saved::new(), 9);
        assert!(through(&mut reader).await.is_empty());
        let desk = &reader.desk;
        assert_eq!(desk.project(project).is_some(), owner);
        assert_eq!(desk.memory_of(memory).is_some(), owner);
        assert_eq!(desk.rights_at(0), Some(if owner { Rights::Reads } else { Rights::All }));
        assert_eq!(receipts.as_slice(), if owner { &ids[..] } else { &[] });
        if !owner {
            other = w.desk.nova();
        }
    }
    // The page can still show a talk from the other computer after the worker has switched back.
    let old = other.unwrap();
    for (thread, present) in [(w.desk.nova().unwrap(), true), (old, false)] {
        w.desk.go(nova_desk::View::Thing(thread));
        assert_eq!(w.desk.front().thing(), Some(thread));
        let files = json!({"thread":thread, "files":[["row","example.png"]]}).to_string();
        let calls = json!({"action":"prints","thread":thread,"calls":[nova_model::ItemId::new()]}).to_string();
        let look = json!({"action":"look","thread":thread,"file":"notes.md","request":7}).to_string();
        let small = tab::Small::default().act(&w.desk, &files);
        let prints = tab::Prints::default().act(&w.desk, &calls);
        let read = tab::Reading::default().ask(&w.desk, &look).is_some();
        assert_eq!([small, prints, read], [present; 3]);
    }
}

#[tokio::test]
async fn the_phone_folds_the_same_groups_and_edits_the_row_that_was_shown() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut window = Window::new(dir.path(), Saved::new(), 41);
    window.until("a list", |v| v["reach"] == "Here").await;
    let id = window.desk.new_tab(nova_desk::Strip::Agent);
    window.press(json!({"action":"edit","thread":id,"text":"say Open the market"}));
    window.press(json!({"action":"send","thread":id}));
    window.until("a reply", |v| shows(v, "Open the market") && v["running"] == false).await;
    let mut phone = Window::new(dir.path(), Saved::new(), 42);
    let thread = json!(id);
    let listed = |v: &Value| v["threads"].as_array().unwrap().iter().any(|t| t["id"] == thread);
    let list = phone.until("the session", listed).await;
    let name = &list["threads"][0]["name"];
    assert_eq!(list["left"][0]["default"], true);
    assert_eq!(list["left"][1]["thread"], thread);
    assert_eq!(list["threads"][0]["pinned"], false);
    let rename = json!({"action":"rename","thread":id,"was":name,"name":"Morning market"});
    phone.press(rename.clone());
    window.until("the new name on the other screen", |v| v["threads"][0]["name"] == "Morning market").await;
    phone.until("the saved name", |v| v["threads"][0]["name"] == "Morning market").await;
    assert!(!tab::act(&mut phone.desk, &rename.to_string()), "an old editor must not replace the new title");
    phone.press(json!({"action":"pin","thread":id,"pinned":true}));
    let pinned = window.until("pinned on the computer", |v| v["threads"][0]["pinned"] == true).await;
    assert_eq!(pinned["left"][0]["thread"], thread);
    assert_eq!(pinned["left"][1]["default"], true);
    phone.until("pinned on the phone", |v| v["left"][0]["thread"] == thread).await;
    phone.press(json!({"action":"pin","thread":id,"pinned":false}));
    window.until("unpinned on the computer", |v| v["threads"][0]["pinned"] == false).await;
    phone.until("back below Default", |v| v["left"][1]["thread"] == thread).await;
    phone.press(json!({"action":"group","thread":id,"was":null,"group":"Weekend"}));
    let grouped = window.until("in Weekend", |v| v["threads"][0]["in"] == "Weekend").await;
    assert_eq!(grouped["left"][1]["group"], "Weekend");
    assert_eq!(grouped["left"][1]["open"], false);
    let shown = phone.until("visible after moving", |v| v["left"][2]["thread"] == thread).await;
    assert_eq!(shown["left"][1]["group"], "Weekend");
    phone.press(json!({"action":"fold","group":"Weekend"}));
    assert_eq!(tab::view(&phone.desk)["left"][1]["open"], false);
    phone.press(json!({"action":"fold","group":"Weekend"}));
    let back = json!({"action":"group","thread":id,"was":"Weekend","group":null});
    phone.press(back.clone());
    phone.until("back in Default", |v| v["left"][1]["thread"] == thread).await;
    assert!(!tab::act(&mut phone.desk, &back.to_string()), "already moved");
    phone.press(json!({"action":"pin","thread":id,"pinned":true}));
    phone.until("above Default again", |v| v["left"][0]["thread"] == thread).await;
    phone.press(json!({"action":"settle","thread":id,"settled":true}));
    phone.until("in Settled", |v| v["threads"][0]["settled"] == true).await;
    // It is open there, and looks as before: a line over the box says it.
    let away =
        window.until("settled on the other screen", |v| v["threads"][0]["settled"] == true).await["away"].clone();
    assert_eq!(away, json!({"back":id, "is":"Settled", "says":"A new message reopens it"}));
    phone.press(json!({"action":"settle","thread":id,"settled":false}));
    let restored = phone.until("on top again", |v| v["left"][0]["thread"] == thread).await;
    assert_eq!(restored["left"][1]["default"], true);
    window.until("no line over the box", |v| v["current"] == thread && v["away"].is_null()).await;
    assert_eq!(restored["threads"][0]["pinned"], true);
    assert_eq!(restored["threads"][0]["name"], "Morning market");
}

/// The person puts a group over Default on their computer. The phone has the same order, without a word of its own.
#[tokio::test]
async fn the_phone_has_the_groups_where_the_person_put_them() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut window = Window::new(dir.path(), Saved::new(), 44);
    window.until("a list", |v| v["reach"] == "Here").await;
    let id = window.desk.new_tab(nova_desk::Strip::Agent);
    window.press(json!({"action":"edit","thread":id,"text":"say Open the market"}));
    window.press(json!({"action":"send","thread":id}));
    window.until("a reply", |v| shows(v, "Open the market") && v["running"] == false).await;
    window.press(json!({"action":"group","thread":id,"was":null,"group":"Weekend"}));
    window.until("below Default", |v| v["left"][0]["default"] == true && v["left"][1]["group"] == "Weekend").await;
    let mut phone = Window::new(dir.path(), Saved::new(), 45);
    phone.until("the same there", |v| v["left"][1]["group"] == "Weekend").await;
    window.desk.put_head("Weekend", Some(""));
    window.until("over Default there", |v| v["left"][0]["group"] == "Weekend").await;
    phone.until("over Default", |v| v["left"][0]["group"] == "Weekend" && v["left"][1]["default"] == true).await;
}

#[tokio::test]
async fn a_new_session_gets_its_project_and_model_and_one_looks_into_what_was_done() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 43);
    phone.until("a list", |v| v["reach"] == "Here").await;
    for name in ["Shop", "Print"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
        let id = phone.desk.make_project(0, name, Some(dir.path().join(name).display().to_string()));
        phone.until(name, |_| true).await;
        while !phone.desk.projects().iter().any(|it| it.id == id) {
            let down = phone.down.recv().await.unwrap();
            phone.desk.hear("web", down);
        }
    }
    phone.press(json!({"action":"new"}));
    let screen = phone.screen();
    let (id, places) = (&screen["current"], &screen["places"]);
    let print = places["projects"].as_array().unwrap().iter().find(|it| it["name"] == "Print").unwrap();
    assert!(print["folder"].as_str().unwrap().ends_with("Print"), "{places}");
    let choose = json!({"action":"project","thread":id,"project":print["id"]});
    phone.press(choose.clone());
    assert_eq!(phone.screen()["places"]["project"], "Print");

    let was = phone.until("who can answer", |v| v["model"][1] != "").await["model"].clone();
    phone.press(json!({"action":"models","thread":id}));
    let screen = phone.screen();
    let rows = screen["choosing"]["rows"].as_array().unwrap();
    let other = rows.iter().find(|it| it["n"].is_number() && it["on"] == false).unwrap();
    let take = json!({"action":"model","n":other["n"],"name":other["name"]});
    let wrong = json!({"action":"model","n":other["n"],"name":"another list"});
    assert!(!phone.takes(&wrong), "the list has changed under the finger");
    phone.press(take);
    assert_ne!(phone.screen()["model"], was);
    // The one that answers as a person would expect.
    let fine = rows.iter().find(|it| it["title"] == "fine").unwrap();
    phone.press(json!({"action":"model","n":fine["n"],"name":fine["name"]}));

    phone.press(json!({"action":"edit","thread":id,"text":"ran npm test => 2 failed\nbehind npm run dev => Ready\nsay It is **done**"}));
    phone.press(json!({"action":"send","thread":id}));
    let screen = phone
        .until("done, and one that runs on", |v| v["running"] == false && v["runs"]["behind"][0]["call"].is_string())
        .await;
    assert_eq!(
        (&screen["runs"]["says"], &screen["helping"]),
        (&json!("1 runs"), &Value::Null),
        "a command helps nobody"
    );
    assert!(!phone.takes(&choose), "a session that began stays where it is");
    assert_eq!(screen["places"], Value::Null);
    let here = screen["threads"].as_array().unwrap().iter().find(|it| it["id"] == *id).unwrap();
    assert_eq!(here["project"], "Print", "what stands under its name: {here}");
    let fold = screen["rows"].as_array().unwrap().iter().find(|it| it["fold"].is_string()).unwrap();
    phone.press(json!({"action":"unfold","thread":id,"row":fold["id"]}));
    // What failed has a line of its own, in the words that it had while it ran, and says how (182, #755).
    let of = |v: &Value| v["rows"].as_array().unwrap().iter().find(|it| it["thing"] == "Run tests").cloned();
    let step = of(&phone.screen()).unwrap();
    assert_eq!((&step["result"], &step["wrong"], &step["inside"]), (&json!("2 failed"), &json!(true), &json!(2)));
    assert_eq!((&step["open"], &step["out"]), (&json!(false), &Value::Null));
    phone.press(json!({"action":"unfold","thread":id,"row":step["id"]}));
    assert_eq!(of(&phone.screen()).unwrap()["out"], "2 failed");
    assert!(!phone.takes(&json!({"action":"unfold","thread":id,"row":"nobody"})));

    let stop = json!({"action":"stop_call","thread":id,"call":screen["runs"]["behind"][0]["call"]});
    phone.press(stop.clone());
    std::fs::write(dir.path().join("Print/notes.md"), "# What to print").unwrap();
    let mut reading = tab::Reading::default();
    for (file, has) in [("notes.md:1", "<h1>What to print</h1>"), ("none.md", "File not found: none.md.")] {
        let look = json!({"action":"look","thread":id,"file":file,"request":7}).to_string();
        phone.up.send(reading.ask(&phone.desk, &look).unwrap()).unwrap();
        let reply = loop {
            let down = phone.down.recv().await.unwrap();
            if !reading.hear(&down) {
                phone.desk.hear("web", down);
            }
            if let Some(reply) = reading.take(&phone.desk) {
                break reply;
            }
        };
        assert!(reply.to_string().contains(has) && reply["request"] == 7, "{reply}");
    }
    phone.until("nothing runs on", |v| v["runs"].is_null()).await;
    assert!(!phone.takes(&stop), "once is enough");
}

/// It is larger than a file may be that one reads there, and stands small in its answer. So a press shows it, too.
#[tokio::test]
async fn a_press_on_a_picture_of_an_answer_shows_it_large_whatever_it_weighs() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 41);
    phone.until("a list", |v| v["reach"] == "Here").await;
    let id = phone.desk.new_tab(nova_desk::Strip::Agent);
    phone.press(json!({"action":"edit","thread":id,"text":"say Here it is"}));
    phone.press(json!({"action":"send","thread":id}));
    phone.until("a reply", |v| shows(v, "Here it is") && v["running"] == false).await;
    let (at, mut n) = (dir.path().join("large.png"), 7u32);
    let next = |_, _| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8])
    };
    image::RgbImage::from_fn(1_800, 1_700, next).save(&at).unwrap();
    assert!(at.metadata().unwrap().len() > 8 << 20);
    let look = json!({"action":"look","thread":id,"file":at,"request":7,"shot":true}).to_string();
    let mut reading = tab::Reading::default();
    phone.up.send(reading.ask(&phone.desk, &look).unwrap()).unwrap();
    let reply = loop {
        let down = phone.down.recv().await.unwrap();
        if !reading.hear(&down) {
            phone.desk.hear("web", down);
        }
        if let Some(reply) = reading.take(&phone.desk) {
            break reply;
        }
    };
    let picture = reply["picture"].as_str().unwrap_or_else(|| panic!("{reply}"));
    assert!(picture.len() > 100 << 10 && picture.len() < 800 << 10, "{}", picture.len());
}

/// A press in the list on the phone is for that chat, at once and after the page was closed. "Use for new chats on this phone" is there, too:
/// the computer keeps its own.
#[tokio::test]
async fn a_model_chosen_on_the_phone_is_for_that_chat_until_one_press_makes_it_mine() {
    let dir = tempfile::tempdir().unwrap();
    list_seven(dir.path(), "");
    let options = Options {
        folder: dir.path().into(),
        name: "Workshop".into(),
        limits: Limits::default(),
        agents: nova_host::pretend_agents(dir.path()),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut phone = Window::new(dir.path(), Saved::new(), 44);
    phone.until("who can answer", |v| v["reach"] == "Here").await;
    let new = |phone: &mut Window| {
        phone.press(json!({"action":"new"}));
        let screen = phone.screen();
        (screen["current"].clone(), screen["model"].clone())
    };
    let takes = |phone: &mut Window, thread: &Value, name: &str, effort: usize| {
        phone.press(json!({"action":"models","thread":thread}));
        let all = &phone.desk.choosing().unwrap().all;
        let n = all.iter().position(|it| it.name == name).unwrap();
        phone.press(json!({"action":"model","n":n,"name":name}));
        phone.press(json!({"action":"effort","step":effort}));
        phone.screen()
    };
    let mut luck = 45;
    // The first one is mine, because nobody said another one.
    let (first, _) = new(&mut phone);
    // Each program says its models by itself, and one of them is the last.
    let all_said = async |phone: &mut Window| {
        let said = |it: &nova_model::AgentInfo| !it.models.is_empty();
        while !phone.desk.agents_at(0).is_some_and(|all| all.len() > SEVEN.len() && all.iter().all(said)) {
            let down = phone.down.recv().await.unwrap();
            phone.desk.hear("web", down);
            phone.flush();
        }
    };
    timeout(Duration::from_secs(20), all_said(&mut phone)).await.expect("the models of all seven");
    let mut own = json!(["Claude Code 1", "High"]);
    takes(&mut phone, &first, "Claude Code 1", 1);
    phone.press(json!({"action":"edit","thread":first,"text":"say Good morning"}));
    phone.press(json!({"action":"send","thread":first}));
    phone.until("an answer", |v| shows(v, "Good morning") && v["running"] == false).await;
    for (_, label) in SEVEN {
        let (chat, begins) = new(&mut phone);
        assert_eq!(begins, own, "{label}: a new one begins with mine");
        let (name, chosen) = (format!("{label} 2"), json!([format!("{label} 2"), "Low"]));
        let screen = takes(&mut phone, &chat, &name, 0);
        assert_eq!(
            (&screen["model"], &screen["choosing"]["for_new"]),
            (&chosen, &json!("Set as default on this phone"))
        );
        phone.press(json!({"action":"edit","thread":chat,"text":format!("say Hello {label}")}));
        assert_eq!(new(&mut phone).1, own, "{label}: only that chat has the other one");
        // The page is closed and opened again, before the first message and after it.
        for sent in [false, true] {
            if sent {
                phone.press(json!({"action":"open","thread":chat}));
                phone.press(json!({"action":"send","thread":chat}));
                let said = format!("Hello {label}");
                phone.until("an answer", |v| shows(v, &said) && v["running"] == false).await;
            }
            phone.desk.leave();
            phone.flush();
            phone = Window::new(dir.path(), phone.saved, luck);
            luck += 1;
            phone.until("the list again", |v| v["reach"] == "Here").await;
            phone.press(json!({"action":"open","thread":chat}));
            phone.until("its model", |v| v["model"] == chosen).await;
            assert_eq!(new(&mut phone).1, own, "{label}: also tomorrow, sent: {sent}");
        }
        // One press, and it is mine. Then there is nothing to press.
        phone.press(json!({"action":"open","thread":chat}));
        phone.press(json!({"action":"models","thread":chat}));
        phone.press(json!({"action":"for_new"}));
        assert_eq!(phone.screen()["choosing"]["for_new"], Value::Null, "{label}: it is");
        assert!(!phone.takes(&json!({"action":"for_new"})));
        own = chosen;
        assert_eq!(new(&mut phone).1, own, "{label}");
    }
    // Mine is signed out: the box says so, and takes no other one.
    let lacks = phone.screen()["lacks"].clone();
    assert_eq!(lacks, Value::Null);
    list_seven(dir.path(), "opencode");
    // While one of them is slow the answer is that of the look before: a window asks again, and so does this one.
    let wrong = async |phone: &mut Window| {
        loop {
            phone.desk.look_again();
            phone.flush();
            let came = tokio::time::sleep(Duration::from_millis(50));
            tokio::pin!(came);
            while let Some(down) = tokio::select! { it = phone.down.recv() => it, () = &mut came => None } {
                phone.desk.hear("web", down);
                phone.flush();
            }
            let screen = phone.screen();
            if screen["lacks"].is_string() {
                return screen;
            }
        }
    };
    let screen = timeout(Duration::from_secs(20), wrong(&mut phone)).await.expect("what is wrong");
    assert_eq!((&screen["lacks"], &screen["model"]), (&json!("OpenCode isn't signed in on that computer"), &own));
    // Nobody signs in from the phone, so what waits under "Add or manage agents" only says where.
    let chat = screen["current"].clone();
    phone.press(json!({"action":"models","thread":chat}));
    let says = |phone: &mut Window| phone.screen()["choosing"]["rows"].to_string().contains("OpenCode, sign in there");
    assert!(!says(&mut phone));
    phone.desk.open_others();
    assert!(says(&mut phone), "{}", phone.screen()["choosing"]["rows"]);
}

/// The rows on top of the list, as the phone presses them: the one of this chat first, and then one used last, which brings
/// the effort that it had.
#[tokio::test]
async fn a_press_on_the_phone_brings_one_used_last_back_with_its_effort() {
    let dir = tempfile::tempdir().unwrap();
    let agent = |name: &str, label: &str, all: &[&str]| {
        let models: Vec<_> = all.iter().map(|it| json!({"name":it, "efforts":["low", "high"]})).collect();
        json!({"name":name, "label":label, "version":"1.0.0", "signed_in":true, "models":models})
    };
    let all = json!([
        agent("claude", "Claude Code", &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"]),
        agent("codex", "Codex", &["gpt-6.2-sol", "gpt-6.2-luna"]),
        agent("omp", "OMP", &["openai-codex/gpt-6.2-sol", "openai-codex/gpt-6.2-luna"]),
    ]);
    std::fs::write(dir.path().join("agents.json"), all.to_string()).unwrap();
    let options = Options {
        folder: dir.path().into(),
        name: "Workshop".into(),
        limits: Limits::default(),
        agents: nova_host::pretend_agents(dir.path()),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut phone = Window::new(dir.path(), Saved::new(), 44);
    phone.until("the computer", |v| v["reach"] == "Here").await;
    let all_said = async |phone: &mut Window| {
        let said = |all: &[nova_model::AgentInfo]| {
            ["claude", "codex", "omp"].iter().all(|name| all.iter().any(|it| it.name == *name && !it.models.is_empty()))
        };
        while !phone.desk.agents_at(0).is_some_and(said) {
            let down = phone.down.recv().await.unwrap();
            phone.desk.hear("web", down);
            phone.flush();
        }
    };
    timeout(Duration::from_secs(20), all_said(&mut phone)).await.expect("the models of all three");
    // The row whose words begin so.
    let row = |phone: &mut Window, begins: &str| {
        let rows = phone.screen()["choosing"]["rows"].as_array().unwrap().clone();
        let says = |it: &Value| it["title"].as_str().or(it["head"].as_str()).is_some_and(|it| it.starts_with(begins));
        rows.iter().find(|it| says(it)).cloned().unwrap_or_else(|| panic!("no {begins}: {rows:?}"))
    };
    let press = |phone: &mut Window, it: &Value| {
        phone.press(json!({"action":"model", "n":it["n"], "name":it["name"], "last":it["last"] == true}));
    };
    phone.desk.begin_with(0, "claude");
    phone.press(json!({"action":"new"}));
    let chat = phone.screen()["current"].clone();
    phone.press(json!({"action":"models","thread":chat}));
    let luna = row(&mut phone, "gpt-6.2-luna");
    press(&mut phone, &luna);
    phone.press(json!({"action":"effort","step":0}));
    phone.press(json!({"action":"edit","thread":chat,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":chat}));
    phone.until("an answer", |v| shows(v, "Hello") && v["running"] == false).await;

    phone.press(json!({"action":"new"}));
    let chat = phone.screen()["current"].clone();
    phone.press(json!({"action":"models","thread":chat}));
    let rows = phone.screen()["choosing"]["rows"].clone();
    assert_eq!((&rows[0]["head"], &rows[1]["title"]), (&json!("Last used"), &json!("claude-opus-5-6")));
    let last = row(&mut phone, "gpt-6.2-luna, Codex");
    assert_eq!(last["last"], true);
    // Somebody tries it with more effort first and goes back: the line used last still means what it says.
    let opus = row(&mut phone, "claude-opus-5-6");
    press(&mut phone, &luna);
    phone.press(json!({"action":"effort","step":1}));
    assert_eq!(phone.screen()["model"], json!(["gpt-6.2-luna", "High"]));
    press(&mut phone, &opus);
    press(&mut phone, &last);
    assert_eq!(phone.screen()["model"], json!(["gpt-6.2-luna", "Low"]));
}

/// Its program lists "default" only until another line is the same model.
#[tokio::test]
async fn whoever_has_the_default_sees_the_line_of_that_model_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let lists = |first: &str| {
        let models = [first, "Sonnet"].map(|it| json!({"name":it, "efforts":["low", "high"]}));
        let all = json!([{"name":"claude", "label":"Claude Code", "version":"1.0.0", "signed_in":true, "can":{"own_first":true}, "models":models}]);
        std::fs::write(dir.path().join("agents.new"), all.to_string()).unwrap();
        std::fs::rename(dir.path().join("agents.new"), dir.path().join("agents.json")).unwrap();
    };
    lists("default");
    let options = Options {
        folder: dir.path().into(),
        name: "Workshop".into(),
        limits: Limits::default(),
        agents: nova_host::pretend_agents(dir.path()),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut phone = Window::new(dir.path(), Saved::new(), 44);
    let first = async |phone: &mut Window, name: &str| {
        loop {
            let is =
                |all: &[nova_model::AgentInfo]| all.iter().any(|it| it.models.first().is_some_and(|it| it.id == name));
            if phone.desk.agents_at(0).is_some_and(is) {
                return;
            }
            phone.desk.look_again();
            phone.flush();
            while let Ok(Some(down)) = timeout(Duration::from_millis(50), phone.down.recv()).await {
                phone.desk.hear("web", down);
                phone.flush();
            }
        }
    };
    phone.until("the computer", |v| v["reach"] == "Here").await;
    timeout(Duration::from_secs(20), first(&mut phone, "default")).await.expect("its list");
    phone.desk.begin_with(0, "claude");
    phone.press(json!({"action":"new"}));
    assert_eq!(phone.screen()["model"], json!(["default", "High"]));
    lists("Opus 5.6");
    timeout(Duration::from_secs(20), first(&mut phone, "Opus 5.6")).await.expect("its other list");
    let screen = phone.screen();
    assert_eq!((&screen["model"], &screen["lacks"]), (&json!(["Opus 5.6", "High"]), &Value::Null));
    phone.press(json!({"action":"models","thread":screen["current"]}));
    let screen = phone.screen();
    let on: Vec<_> = screen["choosing"]["rows"].as_array().unwrap().iter().filter(|it| it["on"] == true).collect();
    assert_eq!(on.iter().map(|it| &it["name"]).collect::<Vec<_>>(), ["Opus 5.6"]);
    assert_eq!(screen["choosing"]["for_new"], Value::Null, "new chats begin with it already");
}

#[tokio::test]
async fn what_came_out_of_a_turn_is_live_once_on_the_phone_too() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 47);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    let made = |v: &Value| -> Vec<Value> {
        v["rows"].as_array().unwrap().iter().filter(|it| it["made"].is_array()).map(|it| it["made"].clone()).collect()
    };
    for n in 1..=2 {
        win.press(json!({"action":"edit","thread":thread,"text":format!("quiet report.md # Tea {n}\nsay It is in report.md.")}));
        win.press(json!({"action":"send","thread":thread}));
        win.until("what it made", |v| made(v).len() == n && v["running"] != true).await;
    }
    let all = made(&win.screen());
    let is = |it: &Value| (it[0]["name"].clone(), it[0]["old"].clone(), it[0]["fact"].clone());
    assert_eq!(
        all.iter().map(is).collect::<Vec<_>>(),
        [(json!("report.md"), json!(true), json!(null)), (json!("report.md"), json!(false), json!("1 change"))]
    );
}

/// What a turn was for is known to the phone, and only that of what it made.
#[tokio::test]
async fn the_result_of_a_turn_is_told_apart_on_the_phone_too() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 47);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    let text = "quiet notes.md # Tea\nquiet tea.html <h1>Tea</h1>\nsay The page is tea.html, and notes.md says why.";
    win.press(json!({"action":"edit","thread":thread,"text":text}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("what it made", |v| v["rows"].as_array().unwrap().iter().any(|it| it["made"].is_array())).await;
    let screen = win.screen();
    let made = screen["rows"].as_array().unwrap().iter().find(|it| it["made"].is_array()).unwrap()["made"].clone();
    let main = |it: &Value| (it["name"].clone(), it["main"].clone());
    let all: Vec<_> = made.as_array().unwrap().iter().map(main).collect();
    assert_eq!(all, [(json!("tea.html"), json!(true)), (json!("notes.md"), json!(false))]);
}

/// A picture of more than a megabyte is a few kilobytes in the talk.
#[tokio::test]
async fn what_was_made_comes_small_and_one_after_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 73);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"say Done"}));
    phone.press(json!({"action":"send","thread":id}));
    phone.until("a reply", |v| shows(v, "Done") && v["running"] == false).await;
    let at = |name: &str| dir.path().join(name).display().to_string().replace('\\', "/");
    image::RgbImage::from_fn(1200, 900, |x, y| image::Rgb([(x * y % 251) as u8, (x % 240) as u8, (y % 230) as u8]))
        .save(at("shop.png"))
        .unwrap();
    std::fs::write(at("shop.html"), "<h1>Sold</h1>").unwrap();
    std::fs::write(at("till.bin"), [0; 9]).unwrap();

    let mut small = tab::Small::default();
    let names = [at("shop.png"), at("shop.html"), at("gone.png"), at("till.bin")];
    let files: Vec<_> = names.iter().map(|it| json!(["row 1", it])).collect();
    assert!(!small.act(&phone.desk, &json!({"thread":ThingId::new(),"files":files}).to_string()), "another talk");
    assert!(small.ask().is_none(), "nothing came into sight");
    assert!(small.act(&phone.desk, &json!({"thread":id,"files":files}).to_string()));
    let (mut all, mut bytes) = (vec![], vec![]);
    while all.len() < 4 {
        phone.up.send(small.ask().unwrap()).unwrap();
        assert!(small.ask().is_none(), "one at a time");
        let had = all.len();
        while all.len() == had {
            let down = timeout(Duration::from_secs(20), phone.down.recv()).await.unwrap().unwrap();
            if small.hear(&down) {
                bytes.push(serde_json::to_vec(&down).unwrap().len());
            } else {
                phone.desk.hear("web", down);
            }
            all.extend(small.take());
        }
    }
    let whole = std::fs::metadata(at("shop.png")).unwrap().len();
    println!("bytes: the picture {whole}, its first look {}", bytes[0]);
    assert!(bytes[0] < 60_000 && whole > 1_000_000, "{bytes:?} of {whole}");
    assert!(all[0]["picture"].is_string() && all[1]["page"] == "<h1>Sold</h1>", "{}", all[1]);
    assert!(
        all[2..].iter().all(|it| ["picture", "page", "text", "says"].iter().all(|is| it[is].is_null())),
        "one without a look keeps its sign"
    );
    assert!(
        all.iter()
            .zip(&names)
            .all(|(it, name)| it["file"] == json!(name) && it["row"] == "row 1" && it["thread"] == id)
    );
    assert!(small.ask().is_none());
}

#[tokio::test]
async fn a_message_that_a_command_holds_up_is_sent_now_from_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 43);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"between\nrun npm test\nhold"}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("that it works", |v| v["running"] == true).await;
    win.press(json!({"action":"edit","thread":thread,"text":"say Also the docs"}));
    win.press(json!({"action":"steer","thread":thread}));
    let of = |v: &Value| v["rows"].as_array().unwrap().iter().find(|it| it["text"] == "say Also the docs").cloned();
    let says = |v: &Value, note: &str| of(v).is_some_and(|it| it["note"] == note && it["back"] == true);
    let screen = win.until("that its program has it", |v| says(v, "Sent")).await;
    assert_eq!(of(&screen).unwrap()["now"], false, "the command may still make way");
    // The page's clock goes on by itself: what it knows of the command and of the message may still be on its way.
    let mut screen = win.screen();
    for _ in 0..40 {
        win.desk.time(win.desk.now() + 3_000);
        screen = win.screen();
        if says(&screen, "Sends after npm test") {
            break;
        }
        if let Ok(down) = timeout(Duration::from_millis(500), win.down.recv()).await {
            win.desk.hear("web", down.unwrap());
        }
        win.flush();
    }
    assert!(says(&screen, "Sends after npm test"), "for what it waits: {:?}", of(&screen));
    let row = of(&screen).unwrap();
    assert_eq!(row["now"], true);
    let id = row["id"].as_str().unwrap().rsplit_once('-').unwrap().0;
    let now = json!({"action":"now","thread":thread,"item":id});
    win.press(now.clone());
    win.until("that it was stopped for it and answers", |v| shows(v, "Also the docs")).await;
    assert!(!win.takes(&now), "once is enough");
}

/// A phone shows what an agent asks in a card as words, and has no fields for it. So an answer that was given at the computer
/// and is taken back on the phone comes into its box, as all other words do: it was in no card and in no box.
#[tokio::test]
async fn an_answer_from_a_card_that_is_taken_back_on_the_phone_comes_into_its_box() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    std::fs::write(dir.path().join("cannot-steer"), "").unwrap();
    let mut phone = Window::new(dir.path(), Saved::new(), 44);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    let asks = "say ```ask\\nWhich one? | Rye, Wheat\\n```\\n\nhold";
    phone.press(json!({"action":"edit","thread":thread,"text":asks}));
    phone.press(json!({"action":"send","thread":thread}));
    let asks = |v: &Value| {
        let mut all = v["rows"].as_array().unwrap().iter().filter_map(|it| it["text"].as_str());
        all.any(|it| it.starts_with("```ask"))
    };
    phone.until("it asks and works", |v| asks(v) && v["running"] == true).await;
    let given = "Which one? | Wheat | changed";
    phone.desk.say_back(serde_json::from_value(thread.clone()).unwrap(), given, vec![]);
    let of = |v: &Value| v["rows"].as_array().unwrap().iter().find(|it| it["text"] == given).cloned();
    let page = phone.until("it waits", |v| of(v).is_some_and(|it| it["back"] == true && it["now"] == true)).await;
    let id = of(&page).unwrap()["id"].as_str().unwrap().rsplit_once('-').unwrap().0.to_owned();
    phone.press(json!({"action":"take_back","thread":thread,"item":id}));
    phone.until("it is back in the box", |v| of(v).is_none() && v["draft"] == given).await;
}

#[tokio::test]
async fn an_answer_says_what_was_chosen_in_its_place_and_can_be_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 41);
    win.until("the first list", |v| v["reach"] == "Here").await;
    let all = [
        ("choose Sea, Lake\nsay Chosen", "Lake", "Lake"),
        ("fail The tide turned", "Remove from this list", "Removed from this list"),
    ];
    for (words, press, says) in all {
        win.press(json!({"action":"new"}));
        let thread = win.screen()["current"].clone();
        win.press(json!({"action":"edit","thread":thread,"text":words}));
        win.press(json!({"action":"send","thread":thread}));
        let page = win.until("one question", |v| waits(v).len() == 1).await;
        win.press(button(waits(&page)[0], press));
        let page = win.screen();
        assert_eq!(page["inbox"]["count"][0], 0);
        let just = page["inbox"]["rows"].as_array().unwrap().iter().rfind(|row| row["chose"] == says).unwrap().clone();
        assert_eq!(just["undo"], true);
        let undo = json!({"action":"undo", "just":just["just"]});
        win.press(undo.clone());
        assert!(!win.takes(&undo), "taken back twice");
        let page = win.until("it asks again", |v| waits(v).len() == 1).await;
        let again = button(waits(&page)[0], press);
        win.press(again.clone());
        assert!(!win.takes(&again), "answered twice");
        win.until("nothing waits", |v| v["inbox"]["count"][0] == 0).await;
    }
}

#[tokio::test]
async fn a_card_can_answer_another_thread_without_moving_this_draft() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let log = dir.path().join("turns");
    let mut tab = Window::new(dir.path(), Saved::new(), 27);
    let listed = tab.until("a fresh list", |v| v["reach"] == "Here").await;
    assert_eq!(listed["computer"], "Workshop");
    tab.press(json!({"action":"new"}));
    let first = tab::view(&tab.desk)["current"].clone();
    tab.press(json!({"action":"edit","thread":first,"text":"choose Morning, Afternoon\nsay All set\nwait"}));
    tab.press(json!({"action":"send","thread":first}));
    let screen = tab.until("a real question", |v| waits(v).len() == 1).await;
    let question = waits(&screen)[0].clone();
    assert_eq!((&question["who"], &question["what"]), (&json!("Choose Morning"), &json!("Which one?")));
    let row = &screen["threads"][0];
    assert_eq!(row["name"], "Choose Morning");
    assert_eq!(row["state"], "asks");
    assert_eq!(row["line"], "Which one?");
    tab.press(json!({"action":"new"}));
    let second = tab::view(&tab.desk)["current"].clone();
    assert_ne!(first, second);
    tab.press(json!({"action":"edit","thread":second,"text":"A different draft"}));
    // Put away it is in no list of what needs the person, and there again when they say so.
    // Folded it is the same notice as on a card and in a message. The first one is open by itself.
    if question["notice"].is_null() {
        tab.press(json!({"action":"turn", "at":question["at"]}));
    }
    let screen = tab.until("one line of it", |v| waits(v).iter().any(|row| row["notice"].is_object())).await;
    let question = waits(&screen)[0].clone();
    let said = &question["notice"];
    let is = tab.desk.notice(nova_desk::notice::About::Need(tab.desk.needs()[0])).unwrap();
    let words: Vec<_> = said["answers"].as_array().unwrap().iter().map(|it| it["words"].clone()).collect();
    assert_eq!(words, ["Morning", "Afternoon", "Later"]);
    assert_eq!(words, is.answers.iter().map(|it| it.words.clone()).collect::<Vec<_>>());
    for (name, own) in [("who", &is.who), ("place", &is.place), ("what", &is.what), ("more", &is.more)] {
        assert_eq!(said[name], **own, "{name}");
    }
    let later = &said["answers"][2];
    let later = json!({"action":"press", "at":question["at"], "seen":question["seen"], "button":later["n"]});
    tab.press(later.clone());
    assert!(!tab.takes(&later), "pressed twice");
    assert!(tab.inbox.is_over(&tab.desk, &later.to_string()), "and that is what one reads");
    let gone = tab.until("put away", |v| v["inbox"]["count"][0] == 0).await;
    let said = gone["inbox"]["rows"].as_array().unwrap().iter().find(|row| row["undo"] == true).unwrap().clone();
    tab.press(json!({"action":"undo", "just":said["just"]}));
    let screen = tab.until("back", |v| waits(v).len() == 1).await;
    assert_eq!(screen["current"], second);

    let mut wrong = button(waits(&screen)[0], "Afternoon");
    let valid = wrong.clone();
    wrong["button"] = json!(9);
    assert!(!tab.takes(&wrong), "no such button");
    tab.press(valid.clone());
    let screen = tab
        .until("the card to clear", |v| {
            waits(v).is_empty()
                && v["threads"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| row["id"] == first && row["state"] == "working"))
        })
        .await;
    assert_eq!(screen["current"], second);
    assert_eq!(screen["draft"], "A different draft");
    assert!(!tab.takes(&valid));
    tab.press(json!({"action":"open","thread":first}));
    tab.until("the selected answer", |v| shows(v, "All set")).await;
    tab.press(json!({"action":"stop","thread":first}));
    tab.until("the stop", |v| v["running"] == false).await;
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(log.lines().filter(|line| line.starts_with("answer ")).count(), 1);
    assert!(log.lines().any(|line| line.ends_with(" Picked([1])")));
}

#[tokio::test]
async fn a_press_names_the_card_as_it_was_seen() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let log = dir.path().join("turns");
    let mut win = Window::new(dir.path(), Saved::new(), 35);
    win.until("the list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"fail The branch moved"}));
    win.press(json!({"action":"send","thread":thread}));
    let view = win.until("the broken turn card", |v| waits(v).len() == 1).await;
    let row = waits(&view)[0];
    assert!(why(row).starts_with("The branch moved"), "{row}");
    let mut press = button(row, "Remove from this list");
    let valid = press.clone();
    button(row, "Retry");
    press["seen"] = json!("0");
    assert!(!win.takes(&press), "another card was read");
    win.press(valid.clone());
    win.until("the answered card to leave", |v| waits(v).is_empty()).await;
    assert!(!win.takes(&valid));
    let turns = std::fs::read_to_string(log).unwrap();
    assert_eq!(turns.lines().filter(|l| l.starts_with("say ")).count(), 1);
}

#[tokio::test]
async fn a_cold_tab_can_read_its_last_messages_without_claiming_it_is_live() {
    let dir = tempfile::tempdir().unwrap();
    let host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 17);
    win.until("list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"say The ferry is here"}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("a finished reply", |v| shows(v, "The ferry is here") && v["running"] == false).await;
    let mut kept = Vec::new();
    let (live, save) = with_saved(&win.desk, &mut kept);
    assert!(save && !kept.is_empty() && kept.len() <= 128 << 10, "no bounded copy");
    assert_eq!(live["reach"], "Here");
    assert!(shows(&live, "The ferry is here") && live["saved"] != true);
    win.press(json!({"action":"edit","thread":thread,"text":"say The bridge is open\nran make\nwait"}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("a reply in a turn that goes on", |v| {
        v["running"] == true
            && v["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["line"] == "The bridge is open" && row["head"] == true)
    })
    .await;
    assert!(with_saved(&win.desk, &mut kept).1, "what it said is lost until it is done");
    win.press(json!({"action":"edit","thread":thread,"text":"Still writing"}));
    assert!(!with_saved(&win.desk, &mut kept).1, "typing rewrote a finished reply");
    assert!(!kept.windows(13).any(|w| w == b"Still writing"));
    drop(host);
    let mut offline = Desk::open(std::mem::take(&mut win.saved), 1_750_000_001_000, [18; 16]);
    offline.link("web");
    let _ = offline.take();
    let (cold, changed) = with_saved(&offline, &mut kept);
    assert_eq!(cold["current"], thread, "return to the same session even on a hard close");
    assert_eq!(cold["computer"], "Workshop");
    assert_eq!(offline.nova(), win.desk.nova(), "the saved host must still own the copy");
    assert_eq!(cold["threads"][0]["id"], thread, "the open session disappeared from the list");
    assert_eq!(cold["threads"][0]["name"], live["threads"][0]["name"]);
    assert!(!changed && cold["saved"] == true && cold["reach"] != "Here");
    assert!(shows(&cold, "The ferry is here") && shows(&cold, "The bridge is open"));
    assert_eq!(cold["draft"], "Still writing");
    assert!(cold["rows"].as_array().unwrap().iter().all(|row| row["choices"].is_null()));
    let mut damaged = kept.clone();
    damaged.truncate(damaged.len() / 2);
    assert!(!shows(&with_saved(&offline, &mut damaged).0, "The ferry is here"));
    offline.new_tab(nova_desk::Strip::Agent);
    let switched = with_saved(&offline, &mut kept).0;
    assert_ne!(switched["current"], thread);
    assert!(!shows(&switched, "The ferry is here"));
}

#[tokio::test]
async fn memory_belongs_to_one_thread_and_a_turn_waiting_for_an_answer_can_stop() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut tab = Window::new(dir.path(), Saved::new(), 46);
    tab.until("list", |v| v["reach"] == "Here").await;
    tab.press(json!({"action":"new"}));
    let blank = tab::view(&tab.desk);
    let thread = &blank["current"];
    assert!(blank["memory"].is_null(), "a new tab guessed at its memory");
    tab.press(json!({"action":"edit","thread":thread,"text":"say At the pier"}));
    tab.press(json!({"action":"send","thread":thread}));
    let done = tab.until("completed turn", |v| shows(v, "At the pier") && v["running"] == false).await;
    assert_eq!(done["memory"], json!([1280, 200_000]));
    tab.press(json!({"action":"edit","thread":thread,"text":"choose Ferry, Train\nwait"}));
    tab.press(json!({"action":"send","thread":thread}));
    let ask = tab.until("a question", |v| waits(v).len() == 1).await;
    assert_eq!(ask["memory"], done["memory"]);
    assert_eq!(ask["running"], true, "the stop button went away while the agent waited");
    tab.press(json!({"action":"stop","thread":thread}));
    tab.until("stopped", |v| v["running"] == false && waits(v).is_empty()).await;
    tab.press(json!({"action":"new"}));
    assert!(tab::view(&tab.desk)["memory"].is_null());
    let log = std::fs::read_to_string(dir.path().join("turns")).unwrap();
    assert_eq!(log.lines().filter(|line| *line == "stop").count(), 1);
    assert!(!log.lines().any(|line| line.starts_with("answer ")));
}

#[tokio::test]
async fn a_phone_can_set_a_routine_and_pause_exactly_the_one_it_saw() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 71);
    let list = win.until("list", |v| v["reach"] == "Here").await;
    assert_eq!(list["routines"], json!([]), "an owner can see By itself");
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"The pier"}));
    let add = |text: &str| json!({"action":"routine","text":text});
    assert!(!tab::act(&mut win.desk, &add("Check the tide").to_string()));
    assert!(tab::declined(&add("Check the tide").to_string()).contains("time"));
    win.press(add("Every hour check the tide"));
    let seen = win.until("a time from the engine", |v| v["routines"][0]["next"].is_number()).await;
    let row = &seen["routines"][0];
    assert_eq!(row["what"], "Check the tide");
    assert_eq!((&row["name"], &row["when"]), (&json!("Check the tide"), &json!("Every hour")));
    assert_eq!(row["runs"], json!([]));
    assert_eq!(row["paused"], false);
    let pause = |rev: &Value, paused| json!({"action":"pause","routine":row["id"],"revision":rev,"paused":paused});
    assert!(!tab::act(&mut win.desk, &pause(&json!("0"), true).to_string()));
    let revision = &row["revision"];
    win.press(pause(revision, true));
    let saved = win
        .until("the engine to pause it", |v| {
            let row = &v["routines"][0];
            row["revision"] != *revision && row["paused"] == true && row["next"].is_null()
        })
        .await;
    assert_eq!(saved["current"], thread);
    assert_eq!(saved["draft"], "The pier");
    assert!(!tab::act(&mut win.desk, &pause(revision, false).to_string()), "a late press");
    let mut other = Window::new(dir.path(), Saved::new(), 72);
    let fresh = other.until("the other list", |v| v["reach"] == "Here").await;
    assert_eq!(fresh["routines"], saved["routines"]);
    other.press(pause(&fresh["routines"][0]["revision"], false));
    let resumed = win.until("the first window to follow", |v| v["routines"][0]["next"].is_number()).await;
    assert_eq!(resumed["routines"][0]["paused"], false);
    assert_eq!(resumed["draft"], "The pier");
}

#[tokio::test]
async fn an_errand_that_waits_is_a_card_that_leads_to_nova() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 73);
    win.until("Nova", |v| v["reach"] == "Here").await;
    let nova = win.desk.nova().unwrap();
    // The engine here has no program for tools, so the row comes by hand.
    let id = ErrandId(uuid::Uuid::from_u128(9));
    let state = Stands::Waits("Over the old one?".into());
    let errand = Errand { id, rev: 900, what: "December back".into(), thing: None, state, made: 1, touched: 1 };
    win.desk.hear("web", Down::Rows { rev: 900, rows: vec![Row::Errand(errand)], anew: false });
    win.flush();
    let seen = win.screen();
    let row = waits(&seen)[0];
    assert_eq!((&row["what"], why(row)), (&json!("Over the old one?"), "December back".into()));
    win.press(button(row, "Answer"));
    assert_eq!(tab::view(&win.desk)["current"], json!(nova));
}

/// A plan's limit is no error on the phone either: the time when it goes on, in the grey of what rests.
#[tokio::test]
async fn a_session_at_its_limit_says_when_it_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        folder: dir.path().into(),
        name: "Here".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: dir.path().join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"say I begin\nlimit 95"}));
    win.press(json!({"action":"send","thread":thread}));
    // The desk of these tests lives on a day long ago, and the limit is an hour and a half from now.
    win.desk.time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let of = |v: &Value| v["threads"].as_array().unwrap().iter().find(|it| it["id"] == thread).cloned();
    let view = win
        .until("the limit", |v| of(v).is_some_and(|it| it["stands"].as_str().is_some_and(|it| !it.is_empty())))
        .await;
    let row = of(&view).unwrap();
    assert_eq!(row["state"], "limit", "{row}");
    assert!(row["stands"].as_str().unwrap().contains(':'), "{row}");
}

/// It goes on by itself when its plan opens, and on the phone one can say no to that as well.
#[tokio::test]
async fn what_goes_on_by_itself_says_so_on_the_phone_and_can_be_told_not_to() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = win.screen()["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"say I begin\nlimit 95"}));
    win.press(json!({"action":"send","thread":thread}));
    win.desk.time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let says = |v: &Value| v["later"][1].as_str().unwrap_or_default().to_owned();
    let view = win.until("when it goes on", |v| says(v).starts_with("Resumes automatically ")).await;
    assert_eq!((&view["later"][2], &view["inbox"]["count"][0]), (&json!("Cancel"), &json!(0)), "nobody is asked");
    win.press(json!({"action":"stays","thread":thread,"decision":view["later"][0]}));
    let view = win.until("it asks", |v| v["inbox"]["count"][0] == 1).await;
    assert_eq!(view["later"], Value::Null);
}

/// Only what the person wrote is their bubble. What Nova wrote for them says so, and that a step of a plan was tried before.
#[tokio::test]
async fn what_nova_wrote_for_the_person_is_no_bubble_of_theirs_on_the_phone() {
    use nova_model::{Body, Item, ItemId, Said, Sent, ThingId, Who};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let thing: ThingId = serde_json::from_value(thread).unwrap();
    let said = |text: &str, files: &[&str]| {
        let files = files.iter().map(|it| it.to_string()).collect();
        let (pick, answers, chosen) = (None, vec![], vec![]);
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files,
            pick,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen,
        })
    };
    let all = [
        said("Begin", &[]),
        said("Hold the button", &["nova:wrote/0"]),
        said("Hold the button", &["nova:wrote/1"]),
        said("Go on where you stopped.", &["nova:wrote/0"]),
    ];
    let item = |(n, body): (u64, Body)| {
        let at = n as i64 * 10_000;
        Item { id: ItemId::new(), thing, n, rev: 900, at, run: None, stands: None, body }
    };
    let items = (1..).zip(all).map(item).collect();
    phone.desk.hear("web", Down::Items { thing, rev: 900, items, older: Some(false), anew: true });
    let rows = phone.screen()["rows"].as_array().unwrap().clone();
    let all: Vec<_> = rows.iter().map(|it| json!([it["text"], it["by"], it["step"], it["files"]])).collect();
    assert_eq!(
        all,
        [
            json!(["Begin", "you", null, []]),
            json!(["Hold the button", null, "", []]),
            json!(["Hold the button", null, "once before", []]),
            json!(["Continues where it stopped.", null, "", []]),
        ]
    );
}

/// A session whose next message waits for its plan, and all that the phone shows then.
async fn at_its_limit(win: &mut Window) -> (Value, Value) {
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = win.screen()["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"limit 95"}));
    win.press(json!({"action":"send","thread":thread}));
    // The desk of these tests lives on a day long ago, and the limit is an hour and a half from now: late in the day, tomorrow.
    win.desk.time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let opens = |says: &str| says.starts_with("Limit resets ") && says.contains(" at ");
    let waits = |v: &Value| v["now"][1].as_str().is_some_and(opens);
    (thread, win.until("that it waits", waits).await)
}

/// Its next message waits for its plan, which can take days, and nothing works. A sign moved over the box and a clock counted
/// beside it.
#[tokio::test]
async fn a_message_that_waits_for_its_plan_is_nobody_at_work_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    let (thread, view) = at_its_limit(&mut win).await;
    assert_eq!(view["now"][2], "limit", "no sign that moves, and no clock");
    assert_eq!(view["running"], true, "it can be stopped");
    win.press(json!({"action":"halt","thread":thread}));
    win.until("it is taken back", |v| v["now"].is_null()).await;
}

/// The Inbox of the phone counted it among those at work, with a clock beside it.
#[tokio::test]
async fn one_that_waits_for_its_plan_is_not_counted_at_work_in_the_inbox_of_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    let (thread, view) = at_its_limit(&mut win).await;
    let (inbox, row) = (&view["inbox"], &view["inbox"]["works"][0]);
    assert_eq!(inbox["count"][1], 0, "nobody is at work");
    assert_eq!(inbox["through"], json!([]), "and nobody goes on");
    assert_eq!((&row["thread"], &row["state"], &row["since"]), (&thread, &json!("limit"), &Value::Null));
    assert!(row["stands"].as_str().is_some_and(|it| it.starts_with("Until ")), "{row}");
    win.press(json!({"action":"halt","thread":thread}));
    win.until("it is taken back", |v| v["inbox"]["works"] == json!([])).await;
}

/// A step whose helper waits for its plan had a sign that moves.
#[tokio::test]
async fn a_step_whose_helper_waits_for_its_plan_is_not_at_work_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut win = Window::new(dir.path(), Saved::new(), 64);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    win.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    win.press(json!({"action":"send","thread":thread}));
    win.until("the answer", |v| shows(v, "Hello")).await;
    let thing = serde_json::from_value(thread).unwrap();
    let step = win.desk.new_step(thing, None, "limit 95");
    win.desk.do_plan(DoPlan::Step { thing, step, set: Set::By(By::Helper(None)) });
    win.flush();
    let screen = win.until("the plan", |v| !v["plan"].is_null()).await;
    win.press(offered(&screen["plan"], "Start"));
    let screen = win.until("it waits", |v| lines_of(v).contains("Limit resets ")).await;
    assert_eq!(states(&screen), ["waiting for the plan limit to reset"]);
}

fn lines_of(screen: &Value) -> String {
    screen["plan"]["steps"][0]["lines"].to_string()
}

/// In a turn that is over the phone says why a command failed, and names what was looked at: a press shows one.
#[tokio::test]
async fn an_opened_turn_on_the_phone_shows_what_counts_of_a_tool() {
    use nova_model::{Body, Call, CallState, Did, Ended, Item, ItemId, RunId, Tool, What};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 71);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran = |target: &str, state, result: &str, out: &str| {
        Body::Call(Call {
            tool: Tool::Run,
            target: target.into(),
            state,
            result: result.into(),
            out: out.into(),
            ..Call::default()
        })
    };
    let looked = |name: &str, n: u32| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Looked,
            thing: None,
            name: name.into(),
            no: None,
            picture: Some(format!("/seen/{n}.png")),
            set: None,
            said: None,
        })
    };
    let all = [
        words("Let me build it."),
        ran(
            "npm run build",
            CallState::Failed,
            "exit 1",
            "> build\nsrc/pay.ts:41:9 error TS2345: a word is no number\nFound 1 error.\nnpm ERR! code 1",
        ),
        words("Let me look at the page."),
        looked("The till", 1),
        looked("The list of the day", 2),
        looked("The till", 3),
        looked("Charged twice", 4),
        words("It is charged once now."),
        Body::Ended(Ended { took: 90_000, ..Ended::default() }),
    ];
    let (thing, run) = (serde_json::from_value(thread.clone()).unwrap(), Some(RunId::new()));
    let items = (1..)
        .zip(all)
        .map(|(n, body)| Item { id: ItemId::new(), thing, n, rev: 900, at: n as i64 * 10_000, run, stands: None, body })
        .collect();
    phone.desk.hear("web", Down::Items { thing, rev: 900, items, older: Some(false), anew: true });
    let rows = |phone: &mut Window| phone.screen()["rows"].as_array().unwrap().clone();
    let open = |phone: &mut Window, is: &dyn Fn(&Value) -> bool| {
        let row = rows(phone).into_iter().find(|it| is(it)).unwrap();
        phone.press(json!({"action":"unfold","thread":thread,"row":row["id"]}));
    };
    open(&mut phone, &|it| it["fold"].is_string());
    // Each part is shut until one opens it (99, #743), under the words that it had while it went on (182, #755).
    open(&mut phone, &|it| it["line"] == "Let me build it.");
    open(&mut phone, &|it| it["line"] == "Let me look at the page.");
    let rows = rows(&mut phone);
    println!("ROWS {}", json!(rows));
    let step = rows.iter().find(|it| it["thing"] == "Build the project").unwrap();
    assert_eq!((&step["result"], &step["wrong"]), (&json!("exit 1"), &json!(true)));
    assert_eq!(
        step["last"],
        "> build\nsrc/pay.ts:41:9 error TS2345: a word is no number\nFound 1 error.\nnpm ERR! code 1"
    );
    let made = rows.iter().find(|it| it["made"].is_array()).unwrap()["made"].as_array().unwrap();
    let is = |name: &str, n: u32| json!({"name":name, "kind":"Picture", "file":format!("/seen/{n}.png")});
    assert_eq!(made[..], [is("The list of the day", 2), is("The till, 50 s", 3), is("Charged twice", 4)]);
}

/// While the turn goes on what failed is as red as it is in the window, until the same goes well.
#[tokio::test]
async fn what_failed_is_red_on_the_phone_while_it_works() {
    use nova_model::{Body, Call, CallState, Item, ItemId, RunId, Tool};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 73);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let (thing, run) = (serde_json::from_value(thread.clone()).unwrap(), Some(RunId::new()));
    let ran = |target: &str, state, result: &str| {
        let (target, result) = (target.into(), result.into());
        Body::Call(Call { tool: Tool::Run, target, state, result, ..Call::default() })
    };
    let mut all = vec![ran("npm run deploy", CallState::Failed, "exit 2")];
    all.extend(["rg a", "npm ci", "git status", "npm test"].map(|it| ran(it, CallState::Done, "")));
    all.push(Body::Words { text: "I go on.".into(), done: true });
    let item = |(n, body): (u64, Body)| Item {
        id: ItemId::new(),
        thing,
        n,
        rev: 900 + n,
        at: n as i64 * 10_000,
        run,
        stands: None,
        body,
    };
    let items: Vec<_> = (1..).zip(all).map(item).collect();
    phone.desk.hear("web", Down::Items { thing, rev: 906, items, older: Some(false), anew: true });
    let red = |phone: &mut Window| {
        let rows = phone.screen()["rows"].as_array().unwrap().clone();
        rows.into_iter().filter(|it| it["wrong"] == true).map(|it| it["result"].clone()).collect::<Vec<_>>()
    };
    // It is in the line that counts what is done, and that says so (99, #743).
    assert_eq!(red(&mut phone), ["1 failed"]);
    let again = vec![item((7, ran("npm run deploy --silent", CallState::Done, "")))];
    phone.desk.hear("web", Down::Items { thing, rev: 907, items: again, older: Some(false), anew: false });
    assert_eq!(red(&mut phone), Vec::<Value>::new());
}

#[tokio::test]
async fn reader_what_one_opens_on_the_phone_shows_what_is_in_it() {
    use nova_model::{Body, Call, CallState, Did, Ended, Item, ItemId, RunId, Tool, What};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 71);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran = |target: &str, state, result: &str, out: &str| {
        Body::Call(Call {
            tool: Tool::Run,
            target: target.into(),
            state,
            result: result.into(),
            out: out.into(),
            ..Call::default()
        })
    };
    let mut change = ran("src/pay.ts", CallState::Done, "", "@@ -1,2 +1,2 @@\n-const old = 1\n+const cents = 100\n");
    if let Body::Call(it) = &mut change {
        (it.tool, it.changes) = (Tool::Write, Some(nova_model::Changes { added: 1, removed: 1, ..Default::default() }));
    }
    let long =
        "The price is a word there. It comes from the till, and the till sends it with a comma. So the sum is wrong.";
    let all = [
        words("Let me mend it."),
        Body::Thought { text: long.into(), took: Some(900) },
        change,
        words("It is mended."),
        Body::Ended(Ended { took: 90_000, ..Ended::default() }),
    ];
    let (thing, run) = (serde_json::from_value(thread.clone()).unwrap(), Some(RunId::new()));
    let items = (1..)
        .zip(all)
        .map(|(n, body)| Item { id: ItemId::new(), thing, n, rev: 900, at: n as i64 * 10_000, run, stands: None, body })
        .collect();
    phone.desk.hear("web", Down::Items { thing, rev: 900, items, older: Some(false), anew: true });
    let rows = |phone: &mut Window| phone.screen()["rows"].as_array().unwrap().clone();
    let open = |phone: &mut Window, is: &dyn Fn(&Value) -> bool| {
        let row = rows(phone).into_iter().find(|it| is(it)).unwrap();
        phone.press(json!({"action":"unfold","thread":thread,"row":row["id"]}));
    };
    open(&mut phone, &|it| it["fold"].is_string());
    open(&mut phone, &|it| it["line"] == "Let me mend it.");
    let row =
        rows(&mut phone).into_iter().find(|it| it["thing"].as_str().is_some_and(|it| it.ends_with("pay.ts"))).unwrap();
    let before = rows(&mut phone).len();
    phone.press(json!({"action":"unfold","thread":thread,"row":row["id"]}));
    let after = rows(&mut phone);
    println!("READER {}", serde_json::to_string_pretty(&after).unwrap());
    assert!(after.iter().any(|it| it["id"] == row["id"] && it["open"] == true), "it says that it is open");
    assert!(
        after.len() > before || json!(after).to_string().contains("const cents"),
        "it opened, and nothing more is there"
    );
    // A thought is cut in its line, and all of it is there once one opens it.
    let thought = after.iter().find(|it| it["line"].as_str().is_some_and(|it| it.starts_with("The price is"))).unwrap();
    assert_eq!((&thought["open"], &thought["whole"]), (&json!(false), &Value::Null));
    phone.press(json!({"action":"unfold","thread":thread,"row":thought["id"]}));
    let thought = rows(&mut phone).into_iter().find(|it| it["id"] == thought["id"]).unwrap();
    assert_eq!((&thought["open"], &thought["whole"]), (&json!(true), &json!(long)));
}

/// Under an answer that was looked up on the web the phone says how many pages that was, and one tap lists them.
#[tokio::test]
async fn an_answer_from_the_web_says_on_the_phone_which_pages_it_comes_from() {
    use nova_model::{Body, Ended, Item, ItemId, RunId, sources};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let page = |n, address: &str, title: &str, no| sources::Page {
        n,
        address: address.into(),
        title: title.into(),
        no,
        ..serde_json::from_value(json!({"address":"", "at":1})).unwrap()
    };
    let read = |stands| sources::Read {
        pages: vec![
            page(1, "https://harbour.example/ferry", "The ferry to the island", None),
            page(2, "https://town.example/old", "", Some(sources::Unread::NotThere)),
        ],
        own: sources::Own { many: 2, what: vec!["ferry prices".into(), "https://sea.example/boats".into()] },
        stands,
        ..Default::default()
    };
    let (thing, run) = (serde_json::from_value(thread.clone()).unwrap(), Some(RunId::new()));
    let hears = |phone: &mut Window, rev, read| {
        let all = [
            Body::Words { text: "It costs 4 euros.".into(), done: true },
            Body::Ended(Ended { took: 90_000, read: Some(Box::new(read)), ..Ended::default() }),
        ];
        let one = |(n, body)| Item { id: ItemId::new(), thing, n, rev, at: n as i64 * 10_000, run, stands: None, body };
        let items = (1..).zip(all).map(one).collect();
        phone.desk.hear("web", Down::Items { thing, rev, items, older: Some(false), anew: true });
        phone.screen()["rows"].as_array().unwrap().clone()
    };
    let none = hears(&mut phone, 900, read(false));
    assert!(none.iter().all(|it| it["pages"].is_null()), "work on code has no such line: {none:?}");
    let rows = hears(&mut phone, 901, read(true));
    let line = rows.last().unwrap().clone();
    assert_eq!(
        (&line["pages"], &line["open"], &line["all"]),
        (&json!("2 pages"), &json!(false), &Value::Null),
        "{rows:?}"
    );
    phone.press(json!({"action":"unfold","thread":thread,"row":line["id"]}));
    let line = phone.screen()["rows"].as_array().unwrap().last().unwrap().clone();
    let all = json!([
        {"name":"The ferry to the island", "site":"harbour.example", "url":"https://harbour.example/ferry"},
        {"name":"sea.example/boats", "site":null, "url":"https://sea.example/boats"}
    ]);
    assert_eq!((&line["open"], &line["all"]), (&json!(true), &all), "{line}");
    assert_eq!(line["rest"], "Couldn't read 1, 1 search");
    assert_eq!(line["not"], json!(["town.example/old: Not found", "ferry prices"]));
}

/// What agents say to each other is the same line on the phone: the arrow, who to whom, and the words.
#[tokio::test]
async fn what_agents_say_to_each_other_is_one_line_on_the_phone() {
    use nova_model::{Answered, Body, Did, Item, ItemId, Said, Sending, Sent, ThingId, What, Who, Why};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let (thing, till): (ThingId, _) = (serde_json::from_value(thread.clone()).unwrap(), ThingId::new());
    let id = ItemId::new();
    let did = Did {
        sign_in: None,
        drew: None,
        sorted: None,
        leads: None,
        shown: false,
        url: None,
        what: What::Asked,
        thing: Some(till),
        name: "Reads the till".into(),
        no: None,
        picture: None,
        set: None,
        said: Some(Sending { id, line: "Say where it charges twice".into(), waits: true }),
    };
    let answers =
        vec![Answered { to: id, from: till, last: None, why: Some(Why::Done), line: "In pay.ts, line 41".into() }];
    let all = [
        Body::Words { text: "I ask the one at the till.".into(), done: true },
        Body::Did(did),
        Body::Said(Said {
            by: Who::Agent(thing),
            text: "It is done.".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        }),
        Body::Said(Said {
            by: Who::Me,
            text: nova_model::for_helpers(&["Till", "Prices", "Letter"], true, "Leave out the tea"),
            files: vec![],
            pick: None,
            sent: Sent::Unsure,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    ];
    let items = (1..)
        .zip(all)
        .map(|(n, body)| Item {
            id: ItemId::new(),
            thing,
            n,
            rev: 900,
            at: n as i64 * 10_000,
            run: None,
            stands: None,
            body,
        })
        .collect();
    phone.desk.hear("web", Down::Items { thing, rev: 900, items, older: Some(false), anew: true });
    let rows = phone.screen()["rows"].as_array().unwrap().clone();
    println!("ROWS {}", json!(rows));
    let passed: Vec<_> = rows.iter().filter_map(|it| it["passed"].as_array()).flatten().cloned().collect();
    assert_eq!(
        passed,
        [
            // What it asked and the answer are one line with the newest of the two. It is gone, and still has its name.
            json!({"answer":true, "between":"Reads the till", "says":"In pay.ts, line 41", "stands":"2 messages"}),
            json!({"answer":false, "between":"To Till, Prices", "more":"and 1 more", "says":"Leave out the tea"}),
        ]
    );
    let mine = rows.iter().find(|it| it["again"] == true).unwrap();
    assert_eq!((&mine["note"], &mine["text"]), (&json!("May not have been sent"), &Value::Null));
    assert!(!json!(rows).to_string().contains("Pass this on"));
    // Two that one turn starts are one block.
    let starts = |n: u64, name: &str| Item {
        id: ItemId::new(),
        thing,
        n,
        rev: 901,
        at: n as i64 * 10_000,
        run: None,
        stands: None,
        body: Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Helper,
            thing: Some(ThingId::new()),
            name: name.into(),
            no: None,
            picture: None,
            set: None,
            said: Some(Sending { id: ItemId::new(), line: format!("Look at {name}"), waits: false }),
        }),
    };
    phone.desk.hear(
        "web",
        Down::Items {
            thing,
            rev: 901,
            items: vec![starts(5, "the till"), starts(6, "the prices")],
            older: None,
            anew: false,
        },
    );
    let rows = phone.screen()["rows"].as_array().unwrap().clone();
    println!("ROWS {}", json!(rows));
    let job = rows.iter().find(|it| it["job"].is_string()).unwrap();
    assert_eq!((&job["job"], &job["sign"], &job["result"]), (&json!("2 helpers done"), &json!("check"), &json!("")));
    // Not "All messages": it opens those of this block, and not of the whole session.
    assert_eq!((&job["follows"], job["among"]["who"].as_array().unwrap().len()), (&json!("Their messages"), 2));
    // One that nobody heard yet says so, and can be cancelled from here.
    let late = |rev, sent| Item {
        id,
        thing,
        n: 7,
        rev,
        at: 70_000,
        run: None,
        stands: None,
        body: Body::Said(Said {
            by: Who::Agent(till),
            text: "Look in till.ts too".into(),
            files: vec![],
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    };
    for (rev, sent, stands, cancels) in
        [(902, Sent::Waiting, "Not delivered yet", json!(id)), (903, Sent::TakenBack, "Canceled", Value::Null)]
    {
        phone.desk.hear("web", Down::Items { thing, rev, items: vec![late(rev, sent)], older: None, anew: false });
        // In the row of all that this one wrote in the turn.
        let rows = phone.screen()["rows"].as_array().unwrap().clone();
        let row = rows.iter().find(|it| it["passed"][0]["between"] == "Reads the till").unwrap();
        assert_eq!((&row["passed"][0]["stands"], &row["passed"][0]["cancels"]), (&json!(stands), &cancels), "{row}");
        // The press on it is heard only as long as there is one.
        assert_eq!(phone.takes(&json!({"action":"take_back","thread":thread,"item":id})), !cancels.is_null());
    }
    // Of two each has its own.
    let two = [(8, "And in cart.ts"), (9, "Or leave it")].map(|(n, text)| {
        let mut it = late(904, Sent::Waiting);
        (it.id, it.n) = (ItemId::new(), n);
        if let Body::Said(said) = &mut it.body {
            said.text = text.into();
        }
        it
    });
    let each: Vec<_> = two
        .iter()
        .zip(["And in cart.ts", "Or leave it"])
        .map(|(it, says)| json!({"says":says, "cancels":it.id}))
        .collect();
    phone.desk.hear("web", Down::Items { thing, rev: 904, items: two.into(), older: None, anew: false });
    let rows = phone.screen()["rows"].as_array().unwrap().clone();
    let row = rows.iter().find(|it| it["passed"][0]["between"] == "Reads the till").unwrap();
    assert_eq!((&row["passed"][0]["late"], &row["passed"][0]["cancels"]), (&json!(each), &Value::Null), "{row}");
    // One message with what two came back with is two rows in one, and opens into the words of both.
    let who = [(ThingId::new(), "Yes, up."), (ThingId::new(), "Not found")];
    let answers = who.map(|(from, line)| Answered {
        to: ItemId::new(),
        from,
        last: None,
        why: Some(Why::Done),
        line: line.into(),
    });
    let mut both = late(905, Sent::Taken);
    (both.id, both.n) = (ItemId::new(), 10);
    if let Body::Said(said) = &mut both.body {
        (said.by, said.answers) = (Who::Agent(thing), answers.into());
        said.text = who
            .map(|(id, says)| format!("{} \"One\" is done. It says:\n\n{says}", nova_model::tools::short(id.0)))
            .join("\n\n");
    }
    phone.desk.hear("web", Down::Items { thing, rev: 905, items: vec![both], older: None, anew: false });
    let row = |phone: &mut Window| {
        let is = |it: &&Value| it["passed"].as_array().is_some_and(|all| all.len() == 2 && all[0]["answer"] == true);
        phone.screen()["rows"].as_array().unwrap().iter().find(is).unwrap().clone()
    };
    let id = row(&mut phone)["id"].clone();
    phone.press(json!({"action":"unfold","thread":thread,"row":id}));
    let row = row(&mut phone);
    // Each with who says it, as on the desk.
    let gone = "a deleted session";
    assert_eq!(row["out"], format!("{gone}\nYes, up.\n\n{gone}\nNot found"), "{row}");
}

/// A message that comes in the middle of steps parts them on the phone no more than on the desk: while it works, when the turn
/// is over and shut, and when that is opened. One that waits can be cancelled in each of these.
#[tokio::test]
async fn on_the_phone_a_message_in_the_middle_of_steps_is_one_row_beside_them() {
    use nova_model::{Body, Call, CallState, Ended, Item, ItemId, RunId, Said, Sent, ThingId, Tool, Who, Why};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 74);
    phone.until("the first list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let (thing, till, run): (ThingId, _, _) =
        (serde_json::from_value(thread.clone()).unwrap(), ThingId::new(), Some(RunId::new()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let read = |target: &str| {
        Body::Call(Call { tool: Tool::Read, target: target.into(), state: CallState::Done, ..Call::default() })
    };
    let said = |text: &str, sent| {
        let by = Who::Agent(till);
        Body::Said(Said {
            by,
            text: text.into(),
            files: vec![],
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let work = vec![
        words("I look at the prices."),
        read("a.ts"),
        said("It is in pay.ts", Sent::Taken),
        read("b.ts"),
        said("Leave the tea", Sent::Waiting),
        read("c.ts"),
        read("d.ts"),
        read("e.ts"),
    ];
    let over =
        [work.clone(), vec![words("Done."), Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() })]]
            .concat();
    let mut hears = |phone: &mut Window, rev: u64, all: Vec<Body>| {
        let one = |(n, body)| Item { id: ItemId::new(), thing, n, rev, at: n as i64 * 10_000, run, stands: None, body };
        let items = (1..).zip(all).map(one).collect();
        phone.desk.hear("web", Down::Items { thing, rev, items, older: Some(false), anew: true });
    };
    let sees = |phone: &mut Window| {
        let rows = phone.screen()["rows"].as_array().unwrap().clone();
        let passed: Vec<_> = rows.iter().filter(|it| it["passed"].is_array()).collect();
        assert_eq!(passed.len(), 1, "{rows:?}");
        let it = &passed[0]["passed"][0];
        assert_eq!((&it["says"], &it["stands"]), (&json!("Leave the tea"), &json!("Not delivered yet")), "{it}");
        assert!(it["cancels"].is_string(), "{it}");
        rows
    };
    hears(&mut phone, 900, work);
    let rows = sees(&mut phone);
    let lines = rows.iter().filter(|it| it["line"].is_string()).count();
    // The last three have a line each, and what was before them is one, which opens into its steps (182, #755).
    assert_eq!((lines, rows.iter().filter(|it| it["verb"].is_string()).count()), (2, 3), "{rows:?}");
    let line = |it: &Value| it["line"] == "Read 2 files" && it["folds"] == true;
    // And it is the head of that, which folds as it does in the window (99, #743).
    let head = |it: &Value| it["line"] == "I look at the prices." && it["head"] == true && it["open"] == true;
    assert!(rows.iter().any(line) && rows.iter().any(head), "{rows:?}");
    hears(&mut phone, 901, over);
    phone.desk.stand(thing, u64::MAX);
    let rows = sees(&mut phone);
    let fold = rows.iter().find(|it| it["fold"].is_string()).unwrap_or_else(|| panic!("{rows:?}"));
    phone.press(json!({"action":"unfold","thread":thread,"row":fold["id"]}));
    let rows = sees(&mut phone);
    // Its part is shut until one opens it (99, #743).
    let part = rows.iter().find(|it| it["head"] == true).unwrap_or_else(|| panic!("{rows:?}"));
    phone.press(json!({"action":"unfold","thread":thread,"row":part["id"]}));
    let rows = sees(&mut phone);
    let line = |it: &&Value| it["line"] == "Read 5 files";
    assert_eq!(rows.iter().filter(line).count(), 1, "{rows:?}");
}

/// Who helps is one line on the phone. Each has a page of its own, where it is told something, and is stopped there.
#[tokio::test]
async fn a_helper_has_its_page_on_the_phone_and_is_told_and_stopped_there() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 45);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let script = "help t asks Explore | Look at the till | Look at pay.ts.\nhelp p asks general-purpose | Check all prices | Check them.\nhelp t run npm test\nhold\nhelp p done Fine.\nsay That is all.";
    phone.press(json!({"action":"edit","thread":id,"text":script}));
    phone.press(json!({"action":"send","thread":id}));
    let runs = |v: &Value| {
        v["helping"]["all"]
            .as_array()
            .is_some_and(|all| all.len() == 2 && all.iter().any(|it| it["says"] == "Running npm test"))
    };
    let screen = phone.until("two at work", runs).await;
    assert_eq!((&screen["helping"]["says"], &screen["helping"]["asks"]), (&json!("2 working"), &json!(false)));
    assert_eq!(screen["now"], Value::Null, "one line says it, not two");
    let till = screen["helping"]["all"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["name"] == "Look at the till")
        .unwrap()
        .clone();
    assert_eq!((&till["role"], &till["state"]), (&json!("Explore"), &json!("working")));
    let on = phone.desk.computers()[0].name.to_owned();
    assert_eq!((&screen["helping"]["ran"], &till["ran"]), (&json!(format!("All on {on}")), &Value::Null), "said once");

    phone.press(json!({"action":"open","thread":till["thread"]}));
    let page = phone.until("its page", |v| v["current"] == till["thread"] && v["helper"].is_object()).await;
    assert_eq!((&page["helper"]["from"], &page["running"]), (&id, &json!(true)));
    assert_eq!(page["how"], Value::Null, "nothing of it stands over its talk");
    assert!(
        page["threads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["id"] == till["thread"] && it["name"] == "Look at the till")
    );
    phone.press(json!({"action":"edit","thread":till["thread"],"text":"Only the card"}));
    phone.press(json!({"action":"steer","thread":till["thread"],"text":"Only the card"}));
    let told = phone.until("it waits there", |v| v["helper"]["told"][0]["says"] == "Only the card").await;
    assert_eq!(told["draft"], "");
    phone.press(json!({"action":"take_back","thread":id,"item":told["helper"]["told"][0]["item"]}));
    phone
        .until("taken back, into the box of the helper", |v| {
            v["helper"]["told"] == json!([]) && v["draft"] == "Only the card"
        })
        .await;
    // From the talk they go there too, and words for both stand in the box of their session with whom they are for.
    phone.press(json!({"action":"edit","thread":till["thread"],"text":""}));
    phone.press(json!({"action":"open","thread":id}));
    let both: Vec<_> = screen["helping"]["all"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| serde_json::from_value(it["thread"].clone()).unwrap())
        .collect();
    for (to, there, draft) in [
        (&both[..], &id, "To Look at the till, Check all prices: Leave out the tea"),
        (&both[..1], &screen["helping"]["all"][0]["thread"], "Leave out the tea"),
    ] {
        phone.desk.say_to_all(to, "Leave out the tea");
        let waits = |v: &Value| v["rows"].as_array().unwrap().iter().find(|it| it["back"] == true).cloned();
        let item = waits(&phone.until("it waits in the talk", |v| waits(v).is_some()).await).unwrap()["id"]
            .as_str()
            .unwrap()
            .rsplit_once('-')
            .unwrap()
            .0
            .to_owned();
        phone.press(json!({"action":"take_back","thread":id,"item":item}));
        phone.until("it is back", |v| v["current"] == *there && v["draft"] == draft).await;
        if there == &id {
            phone.press(json!({"action":"edit","thread":id,"text":""}));
        }
    }
    phone.press(json!({"action":"open","thread":till["thread"]}));
    phone.press(json!({"action":"stop","thread":till["thread"]}));
    phone.until("it stopped", |v| v["running"] == false).await;
    // It is not done: the phone says that beside those who work.
    phone.press(json!({"action":"open","thread":id}));
    let screen = phone.until("the line says so", |v| v["helping"]["halted"] == "1 stopped").await;
    assert_eq!((&screen["helping"]["says"], &screen["helping"]["broke"]), (&json!("1 working"), &Value::Null));
    // Also when the turn is over: the person has not decided what now.
    std::fs::write(dir.path().join("go"), "").unwrap();
    let over = phone.until("the turn is over", |v| shows(v, "That is all.") && v["running"] == false).await;
    assert_eq!(
        over["helping"]["all"].as_array().map(|all| all.iter().map(|it| it["name"].clone()).collect::<Vec<_>>()),
        Some(vec![till["name"].clone()])
    );
    // One that I stopped goes on with one press, and its session hears it.
    assert_eq!(over["helping"]["all"][0]["next"], json!(["Resume"]));
    let goes_on = |it: &Value| json!({"action":"goes_on","thread":id,"helper":it["thread"],"without":false});
    phone.press(goes_on(&till));
    phone
        .until("its session has it", |v| {
            v["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|it| it["passed"][0]["between"] == "To Look at the till" && it["passed"][0]["says"] == "Resume")
        })
        .await;
    phone.until("that is decided", |v| v["helping"].is_null() && v["running"] == false).await;
}

/// Who failed offers both on the phone, and a press on either decides it.
#[tokio::test]
async fn a_helper_that_failed_can_try_again_or_be_left_out_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let script = "help t asks Explore | The till | Look.\nhelp p asks Explore | The prices | Look.\nhelp t fail It is shut.\nhelp p fail No answer.\nsay That is all.";
    phone.press(json!({"action":"edit","thread":id,"text":script}));
    phone.press(json!({"action":"send","thread":id}));
    let names = |v: &Value| {
        v["helping"]["all"]
            .as_array()
            .map(|all| all.iter().map(|it| it["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    let screen =
        phone.until("both failed", |v| shows(v, "That is all.") && v["running"] == false && names(v).len() == 2).await;
    let all = screen["helping"]["all"].as_array().unwrap();
    assert!(all.iter().all(|it| it["next"] == json!(["Restart", "Skip"])), "{all:?}");
    phone.press(json!({"action":"goes_on","thread":id,"helper":all[0]["thread"],"without":true}));
    let left = phone.until("without that one", |v| names(v).len() == 1).await;
    assert_eq!(left["helping"]["all"][0]["name"], all[1]["name"]);
    // What the talk says of that turn counts one failure less, too.
    let failed = |v: &Value, many: &str| v["rows"].to_string().contains(many);
    assert!(failed(&screen, "2 failed"), "{}", screen["rows"]);
    phone.until("one failure in the talk", |v| failed(v, "1 failed") && !failed(v, "2 failed")).await;
    let again = json!({"action":"goes_on","thread":id,"helper":all[1]["thread"],"without":false});
    phone.press(again.clone());
    phone
        .until("tried again", |v| {
            names(v).is_empty() && v["rows"].as_array().unwrap().iter().any(|it| it["passed"][0]["says"] == "Retry")
        })
        .await;
    assert!(!tab::act(&mut phone.desk, &again.to_string()), "a late press is no second one");
}

/// Who was set aside starts again, once: from its own page, which leads to its session then. One that is done offers nothing.
#[tokio::test]
async fn a_helper_that_was_set_aside_starts_again_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let script = "help t asks Explore | The till | Look.\nhelp p asks Explore | The prices | Look.\nhelp t fail It is shut.\nhelp p done Fine.\nsay That is all.";
    phone.press(json!({"action":"edit","thread":id,"text":script}));
    phone.press(json!({"action":"send","thread":id}));
    let one = |v: &Value| v["helping"]["all"].as_array().is_some_and(|it| it.len() == 1);
    let screen = phone.until("one failed", |v| shows(v, "That is all.") && v["running"] == false && one(v)).await;
    let helper = screen["helping"]["all"][0]["thread"].clone();
    let goes_on = |on: &Value, without: bool| json!({"action":"goes_on","thread":on,"helper":helper,"without":without});
    phone.press(goes_on(&id, true));
    phone.until("without it", |v| v["helping"].is_null()).await;
    assert!(!tab::act(&mut phone.desk, &goes_on(&id, true).to_string()), "it is set aside already");
    phone.press(json!({"action":"open","thread":helper}));
    let page = phone.until("its page", |v| v["current"] == helper && v["helper"].is_object()).await;
    assert_eq!((&page["away"]["is"], &page["away"]["again"]), (&json!("Dismissed"), &json!("Restart")));
    assert_eq!(page["away"]["back"], Value::Null, "it is not settled, so nothing brings it back");
    phone.press(goes_on(&helper, false));
    phone
        .until("its session was told, and is in front", |v| {
            v["current"] == id && v["rows"].as_array().unwrap().iter().any(|it| it["passed"][0]["says"] == "Retry")
        })
        .await;
    assert!(!tab::act(&mut phone.desk, &goes_on(&id, false).to_string()), "a late press is no second one");
    phone.press(json!({"action":"open","thread":helper}));
    let page = phone.until("its page", |v| v["current"] == helper).await;
    assert_eq!(page["away"], Value::Null, "it was told");
    let all = phone.desk.helpers_of(serde_json::from_value(id).unwrap());
    let done = json!(all.iter().find(|it| it.does == "The prices").unwrap().thing);
    phone.press(json!({"action":"open","thread":done}));
    assert_eq!(phone.until("the other page", |v| v["current"] == done).await["away"], Value::Null);
}

/// It failed, and one wrote something else since: over the box of its session it stands no more. Its own page has both ways.
#[tokio::test]
async fn a_helper_that_failed_has_both_ways_on_its_page_after_the_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let says = |text: &str| json!({"action":"edit","thread":id,"text":text});
    phone.press(says("help t asks Explore | The till | Look.\nhelp t fail It is shut.\nsay That is all."));
    phone.press(json!({"action":"send","thread":id}));
    let one = |v: &Value| v["helping"]["all"].as_array().is_some_and(|it| it.len() == 1);
    let screen = phone.until("it failed", |v| shows(v, "That is all.") && v["running"] == false && one(v)).await;
    let helper = screen["helping"]["all"][0]["thread"].clone();
    phone.press(says("say Something else."));
    phone.press(json!({"action":"send","thread":id}));
    phone.until("gone from the box", |v| shows(v, "Something else.") && v["helping"].is_null()).await;
    phone.press(json!({"action":"open","thread":helper}));
    let page = phone.until("its page", |v| v["current"] == helper && v["away"].is_object()).await;
    assert_eq!(page["away"], json!({"back":null, "is":"Failed", "says":"", "again":"Restart", "without":"Skip"}));
    phone.press(json!({"action":"goes_on","thread":helper,"helper":helper,"without":true}));
    let page = phone.until("it is decided", |v| v["away"]["is"] == "Dismissed").await;
    assert_eq!((&page["current"], &page["away"]["without"]), (&helper, &Value::Null));
    phone.press(json!({"action":"goes_on","thread":helper,"helper":helper,"without":false}));
    phone.until("its session was told, and is in front", |v| v["current"] == id).await;
}

/// A helper with a session of its own is settled by that. Its line over the box has the way back and the way on.
#[tokio::test]
async fn a_helper_with_its_own_session_that_was_set_aside_starts_again_on_the_phone() {
    use nova_model::{Mark, Row, ThingId};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    let mut all = vec![];
    for name in ["The shop", "The bank"] {
        phone.press(json!({"action":"new"}));
        let id = phone.screen()["current"].clone();
        phone.press(json!({"action":"edit","thread":id,"text":format!("say {name}")}));
        phone.press(json!({"action":"send","thread":id}));
        phone.until("it answered", |v| shows(v, name) && v["running"] == false).await;
        all.push(id);
    }
    let [of, bank]: [ThingId; 2] = [0, 1].map(|at| serde_json::from_value(all[at].clone()).unwrap());
    let mut it = phone.desk.thing(bank).unwrap().clone();
    (it.rev, it.from, it.mark, it.settled) = (it.rev + 1, Some(of), Mark::Stopped, true);
    phone.desk.hear("web", Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false });
    let page = phone.until("its page", |v| v["current"] == all[1] && v["away"].is_object()).await;
    assert_eq!((&page["away"]["back"], &page["away"]["again"]), (&all[1], &json!("Restart")));
    phone.press(json!({"action":"goes_on","thread":all[1],"helper":all[1],"without":false}));
    let page = phone.screen();
    assert_eq!((&page["current"], &page["away"]), (&all[1], &Value::Null), "it is at it again");
}

/// As in the window: who writes yes means yes, and no message follows it.
#[tokio::test]
async fn a_yes_in_words_allows_on_the_phone_too() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.desk.let_agents(0, nova_model::Rights::Asks);
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"ask rm -r builds"}));
    phone.press(json!({"action":"send","thread":id}));
    let open = |v: &Value| v["rows"].as_array().unwrap().iter().find(|it| it["always"].is_string()).cloned();
    let ask = open(&phone.until("it asks", |v| open(v).is_some()).await).unwrap()["ask"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"Yes"}));
    phone.press(json!({"action":"send","thread":id,"text":"Yes","ask":ask}));
    phone.until("it heard that", |v| shows(v, "Heard Allow") && v["running"] == false).await;
}

/// Leave can be given for more than once on the phone, and of several answers one can take more than one.
#[tokio::test]
async fn a_question_on_the_phone_takes_a_yes_for_always_and_several_answers() {
    use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Item, ItemId, ThingId};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.desk.let_agents(0, nova_model::Rights::Asks);
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"ask rm -r builds"}));
    phone.press(json!({"action":"send","thread":id}));
    let open = |v: &Value| {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|it| it["choices"].as_array().is_some_and(|all| !all.is_empty()))
            .cloned()
            .collect::<Vec<_>>()
    };
    let asks = open(&phone.until("it asks", |v| open(v).len() == 1).await);
    assert_eq!((&asks[0]["always"], &asks[0]["why"]), (&json!("Always allow this"), &json!("")), "{}", asks[0]);
    phone.press(json!({"action":"picks","thread":id,"ask":asks[0]["ask"],"picks":[2]}));
    phone.until("it heard that", |v| shows(v, "Heard AllowAlways") && v["running"] == false).await;

    let thing: ThingId = serde_json::from_value(id.clone()).unwrap();
    let ask = |n: u64, many| {
        let id = ItemId::new();
        let options = ["Blue", "Green", "Red"].map(|it| Choice { label: it.into(), note: String::new() }).into();
        let ask = Ask {
            id: AskId(id.0),
            kind: AskKind::Choice { options, many, free: false },
            text: format!("Question {n}"),
            why: "To go on".into(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Open,
        };
        Item { id, thing, n, rev: 900 + n, at: n as i64 * 10_000, run: None, stands: None, body: Body::Ask(ask) }
    };
    phone.desk.hear(
        "web",
        Down::Items { thing, rev: 912, items: vec![ask(11, true), ask(12, false)], older: None, anew: false },
    );
    let asks = open(&phone.screen());
    assert_eq!(
        asks.iter().map(|it| (it["text"].as_str().unwrap(), it["many"] == true)).collect::<Vec<_>>(),
        [("Question 11", true), ("Question 12", false)]
    );
    let picks = |at: usize, picks: Value| json!({"action":"picks","thread":id,"ask":asks[at]["ask"],"picks":picks});
    assert!(
        !phone.takes(&picks(0, json!([]))) && !phone.takes(&picks(0, json!([0, 3]))),
        "nothing, and one that is not there"
    );
    assert!(!phone.takes(&picks(1, json!([0, 2]))), "this one takes a single answer");
    phone.press(picks(0, json!([0, 2])));
    let rows = phone.screen()["rows"].clone();
    let row =
        rows.as_array().unwrap().iter().find(|it| it["asked"] == "Question 11").unwrap_or_else(|| panic!("{rows}"));
    assert_eq!(row["answer"], "Blue, Red");
}

/// Put aside on the phone they wait there as a line, with what was ticked, and no word and no answer goes to anybody.
#[tokio::test]
async fn a_question_that_is_put_aside_on_the_phone_waits_and_nobody_hears_of_it() {
    use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Item, ItemId, ThingId};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 46);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":id}));
    phone.until("its words", |v| shows(v, "Hello") && v["running"] == false).await;
    let thing: ThingId = serde_json::from_value(id.clone()).unwrap();
    let ask = |n: u64, many| {
        let id = ItemId::new();
        let options = ["Blue", "Green", "Red"].map(|it| Choice { label: it.into(), note: String::new() }).into();
        let ask = Ask {
            id: AskId(id.0),
            kind: AskKind::Choice { options, many, free: false },
            text: format!("Question {n}"),
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Open,
        };
        Item { id, thing, n, rev: 900 + n, at: n as i64 * 10_000, run: None, stands: None, body: Body::Ask(ask) }
    };
    let comes = |phone: &mut Window, rev, item| {
        phone.desk.hear("web", Down::Items { thing, rev, items: vec![item], older: None, anew: false });
    };
    let asks = |phone: &mut Window| -> Vec<Value> {
        let rows = phone.screen()["rows"].as_array().unwrap().clone();
        rows.into_iter().filter(|it| it["choices"].as_array().is_some_and(|all| !all.is_empty())).collect()
    };
    comes(&mut phone, 912, ask(11, true));
    let one = asks(&mut phone)[0]["ask"].clone();
    let aside =
        |aside: bool, ticks: Value| json!({"action":"aside","thread":id,"asks":[one],"aside":aside,"ticks":ticks});
    phone.press(aside(true, json!([0, 2, 7])));
    let now = asks(&mut phone);
    assert_eq!((now.len(), &now[0]["aside"], &now[0]["ticks"]), (1, &json!(true), &json!([0, 2])), "{}", now[0]);
    assert_eq!(phone.desk.questions(thing).len(), 1, "it is still asked");
    comes(&mut phone, 913, ask(12, false));
    let now = asks(&mut phone);
    assert_eq!((&now[0]["aside"], &now[1]["aside"]), (&json!(true), &json!(false)), "nobody has seen that one");
    phone.press(aside(false, Value::Null));
    let now = asks(&mut phone);
    assert_eq!((&now[0]["aside"], &now[0]["ticks"]), (&json!(false), &json!([0, 2])), "and back with all of it");
    let gone = json!({"action":"aside","thread":id,"asks":[AskId(ItemId::new().0)],"aside":true});
    assert!(!phone.takes(&gone), "one that is asked no more");
}

/// The list of old sessions opens only on the computer where they are. The phone says so, and "Not now" is what it can answer.
#[tokio::test]
async fn an_agent_that_asks_for_old_sessions_gets_only_a_no_from_the_phone() {
    use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Item};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 47);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.desk.let_agents(0, nova_model::Rights::Asks);
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":id,"text":"ask rm -r builds"}));
    phone.press(json!({"action":"send","thread":id}));
    let asks = |v: &Value| {
        let rows = v["rows"].as_array().unwrap().iter();
        rows.filter(|it| it["ask"].is_string()).cloned().collect::<Vec<_>>()
    };
    let stands = |v: &Value| asks(v).len() == 1 && waits(v).iter().any(|row| row["card"].is_object());
    // The agents of these tests have no tools of Nova, so what one of them asks is put there instead.
    let mut item = None;
    while item.is_none() {
        phone.flush();
        let down = timeout(Duration::from_secs(20), phone.down.recv()).await.unwrap().unwrap();
        if let Down::Items { items, .. } = &down {
            item = items.iter().find(|it| matches!(it.body, Body::Ask(_))).cloned();
        }
        phone.desk.hear("web", down);
    }
    phone.until("it asks", stands).await;
    let item = item.unwrap();
    let (thing, ask) = (item.thing, AskId(item.id.0));
    let options = ["Choose sessions", "Not now"].map(|it| Choice { label: it.into(), note: String::new() }).into();
    let body = Body::Ask(Ask {
        id: ask,
        kind: AskKind::Choice { options, many: false, free: false },
        text: "Bring old sessions of other programs into Nova?".into(),
        why: "checkout".into(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Sessions,
        state: AskState::Open,
    });
    let rev = 1 << 40;
    let item = Item { rev, body, ..item };
    phone.desk.hear("web", Down::Items { thing, rev, items: vec![item], older: None, anew: false });
    let screen = phone.screen();
    let it = asks(&screen).remove(0);
    assert_eq!(it["choices"], json!(["Not now"]), "{it}");
    assert_eq!(it["why"], "Choose them in Nova on the computer they're on.");
    // In the Inbox it stands with where it can be done.
    let card = waits(&screen)[0];
    let choose = button(card, "Choose sessions");
    let is_elsewhere = |press: &Value| {
        card["card"]["buttons"].as_array().unwrap().iter().find(|it| it["n"] == press["button"]).unwrap()["elsewhere"]
            == true
    };
    assert!(is_elsewhere(&choose) && !is_elsewhere(&button(card, "Not now")), "{card}");
    assert!(!phone.takes(&choose), "nothing here can open it");
    phone.press(json!({"action":"picks","thread":id,"ask":it["ask"],"picks":[0]}));
    let rows = phone.screen()["rows"].clone();
    let row = rows.as_array().unwrap().iter().find(|it| it["asked"].is_string()).unwrap_or_else(|| panic!("{rows}"));
    assert_eq!(row["answer"], "Not now");
}

/// What runs is looked at on the phone, in the turn and behind it. What it prints is asked for while it is open, and never else.
#[tokio::test]
async fn what_a_command_prints_is_asked_for_while_one_looks_at_it() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 71);
    phone.up.send(Up::Prints(false)).unwrap();
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let lines = |from: u32| (from..from + 30).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\\n");
    let says = format!(
        "behind npm run dev => Ready on port 3000\nbehind npm run mail => \nrun npm test => {}\nrun npm run lint\nhold\nprints npm test => {}\nwait",
        lines(1),
        lines(31)
    );
    phone.press(json!({"action":"edit","thread":id,"text":says}));
    phone.press(json!({"action":"send","thread":id}));
    let screen = phone
        .until("all three", |v| {
            v["runs"]["says"] == "2 run" && v["runs"]["front"].as_array().is_some_and(|all| all.len() == 2)
        })
        .await;
    assert_eq!(screen["helping"], Value::Null);
    let shown = json!([
        screen["runs"],
        screen["rows"].as_array().unwrap().iter().filter(|it| it["by"].is_null()).collect::<Vec<_>>()
    ])
    .to_string();
    assert!(!shown.contains("Ready on port") && !shown.contains("line 30"), "nobody asked: {shown}");
    let front = screen["runs"]["front"].as_array().unwrap().iter().find(|it| it["is"] == "npm test").unwrap();
    let [front, dev] = [front, &screen["runs"]["behind"][0]].map(|it| it["call"].as_str().unwrap().to_owned());

    let mut prints = tab::Prints::default();
    let open = |calls: &[&String]| json!({"action":"prints","thread":id,"calls":calls}).to_string();
    assert!(
        !prints.act(&phone.desk, &json!({"action":"prints","thread":ThingId::new(),"calls":[front]}).to_string()),
        "another talk"
    );
    assert!(prints.act(&phone.desk, &open(&[&front, &dev])));
    assert!(prints.asks(&phone.desk, false).is_empty(), "the phone lies in a pocket");
    for (what, call, has) in [
        ("what it said", &front, "line 30"),
        ("the other", &dev, "Ready on port 3000"),
        ("what it says then", &front, "line 60"),
    ] {
        timeout(Duration::from_secs(4), async {
            while !prints.view()[call].as_str().unwrap().ends_with(has) {
                prints.asks(&phone.desk, true).into_iter().for_each(|up| phone.up.send(up).unwrap());
                let down = phone.down.recv().await.unwrap();
                if !prints.hear(&down) {
                    phone.desk.hear("web", down);
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("never: {what}, {}", prints.view()));
        let next = prints.asks(&phone.desk, true);
        assert!(next.len() <= 2 && prints.asks(&phone.desk, true).is_empty(), "one question at a time");
        next.into_iter().for_each(|up| phone.up.send(up).unwrap());
        std::fs::write(dir.path().join("go"), "").unwrap();
    }
    assert!(prints.act(&phone.desk, &open(&[])));
    assert_eq!(prints.view(), json!({}));
    assert!(prints.asks(&phone.desk, true).is_empty(), "it is shut");
    // Each is stopped by itself.
    phone.press(json!({"action":"stop_call","thread":id,"call":dev}));
    let screen = phone.until("one less", |v| v["runs"]["says"] == "1 runs").await;
    assert_eq!(screen["runs"]["front"].as_array().unwrap().len(), 2);
}

/// Bytes over the line while a command prints for two seconds: to a window that gets all, to a phone that does not look, and
/// to one that does.
#[tokio::test]
async fn a_command_that_prints_costs_a_phone_nothing_until_one_looks() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let lines =
        |to: u32| (1..=to).map(|n| format!("{n} of 90 passed, tests/till-{n}.ts")).collect::<Vec<_>>().join("\\n");
    let goes: Vec<_> = (1..=90).map(|n| format!("prints npm test => {}\nsleep 20", lines(n))).collect();
    phone.press(json!({"action":"edit","thread":id,"text":format!("run npm test\nhold\n{}\nwait", goes.join("\n"))}));
    phone.press(json!({"action":"send","thread":id}));
    let screen = phone.until("it runs", |v| v["runs"]["front"].as_array().is_some_and(|all| all.len() == 1)).await;
    let (thing, item) = (
        serde_json::from_value(id.clone()).unwrap(),
        serde_json::from_value(screen["runs"]["front"][0]["call"].clone()).unwrap(),
    );
    let line = async |all: bool| {
        let (up, mut down) = nova_link::connect(Local::of(dir.path()).unwrap(), "line");
        up.send(Up::Prints(all)).unwrap();
        up.send(Up::Open { thing, since: None, last: 30 }).unwrap();
        // A long talk comes in parts, and only the last one says how far it goes.
        while !matches!(down.recv().await.unwrap(), Down::Items { rev: 1.., .. }) {}
        (up, down)
    };
    let size = |it: &Down| serde_json::to_vec(it).unwrap().len();
    let counts = async {
        let (all, none, (up, mut down)) = (line(true).await, line(false).await, line(false).await);
        std::fs::write(dir.path().join("go"), "").unwrap();
        let ask = |id, had| up.send(Up::Get { id, get: nova_model::Get::Prints { thing, item, had } }).unwrap();
        ask(1, 0);
        let (mut looks, mut last, mut id) = (0, String::new(), 1);
        while !last.ends_with("90 of 90 passed, tests/till-90.ts") {
            let it = down.recv().await.unwrap();
            looks += size(&it);
            if let Down::Got { got: Ok(nova_model::Got::Prints { text, had, .. }), .. } = it {
                (last, id) = (text, id + 1);
                ask(id, had);
            }
        }
        // The last line is out. So the other two have all that is for them before the answer to this.
        let rest = async |(up, mut down): (mpsc::UnboundedSender<Up>, mpsc::Receiver<Down>)| {
            up.send(Up::Get { id: 1, get: nova_model::Get::Older { thing, before: 0, count: 0, light: false } })
                .unwrap();
            let mut bytes = 0;
            loop {
                match down.recv().await.unwrap() {
                    Down::Got { .. } => break bytes,
                    it => bytes += size(&it),
                }
            }
        };
        (rest(all).await, rest(none).await, looks)
    };
    let (all, none, looks) = timeout(Duration::from_secs(60), counts).await.expect("the last line");
    println!("bytes: all of it {all}, nobody looks {none}, somebody looks {looks}");
    assert!(none < 1_000 && looks < all / 10, "all of it {all}, nobody looks {none}, somebody looks {looks}");
}

/// The box of the phone had no `@` at all.
#[tokio::test]
async fn the_phone_offers_what_nova_can_do_behind_at() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        folder: dir.path().into(),
        name: "Here".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: dir.path().join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut win = Window::new(dir.path(), Saved::new(), 1);
    win.until("the first list", |v| v["reach"] == "Here").await;
    win.press(json!({"action":"new"}));
    let thread = tab::view(&win.desk)["current"].clone();
    let edit = |text: &str| json!({"action":"edit", "thread":thread, "text":text});
    win.press(edit("Draw it on @canv"));
    let names = tab::view(&win.desk)["names"].clone();
    // The last is when it was touched, which only a session or a page has.
    assert_eq!(names, json!([["canvas", "Canvas", "Draw beside the session", "Tool", null]]), "in a new session");
    let put = |text: &str| json!({"action":"put", "thread":thread, "text":text, "n":0, "name":"Canvas"});
    assert!(!win.takes(&put("Draw it on @can")), "other words stand there now");
    win.press(put("Draw it on @canv"));
    let view = tab::view(&win.desk);
    assert_eq!((&view["draft"], &view["names"]), (&json!("Draw it on @Canvas "), &Value::Null));
    let id: ThingId = serde_json::from_value(thread.clone()).unwrap();
    assert_eq!(win.desk.named(id, "Draw it on @Canvas "), [(11..18, "nova:tool/canvas".to_owned())]);
    win.press(edit("/"));
    assert!(tab::view(&win.desk)["names"].is_null(), "what it does with a window is not for a phone");

    // What Nova puts along is a name beside the words on the phone too, and no word of theirs.
    let points = nova_model::Along {
        from: ThingId::new(),
        says: "Frame Basket".into(),
        tells: "This is about the frame \"Basket\".".into(),
        points: true,
        shapes: vec![],
        only: true,
        letter: None,
    };
    win.press(edit("Make it wider"));
    win.desk.attach(id, vec![points.file()]);
    win.press(json!({"action":"send", "thread":thread}));
    let mine = |v: &Value| v["rows"].as_array().and_then(|all| all.iter().find(|it| it["by"] == "you").cloned());
    let view = win.until("the message", |v| mine(v).is_some()).await;
    let row = mine(&view).unwrap();
    assert_eq!((&row["text"], &row["files"]), (&json!("Make it wider"), &json!(["Frame Basket"])));
}

/// Where the person wrote last a talk is in no list of what came. On the phone it is one press away, those that nobody
/// answered first.
#[tokio::test]
async fn what_the_person_sent_is_there_on_the_phone_too() {
    use nova_brain::{Brain, Came};
    use nova_model::brain::Kind;
    let dir = tempfile::tempdir().unwrap();
    const HOUR: i64 = 3_600_000;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let one = |ext: &str, talk: &str, mine: bool, ago: i64, text: &str| Came {
        ext: ext.into(),
        talk: talk.into(),
        title: talk.into(),
        handle: if mine { String::new() } else { "ada@example.com".into() },
        name: if mine { String::new() } else { "Ada".into() },
        to: if mine { vec!["ada@example.com".into()] } else { vec![] },
        mine,
        at: now - ago * HOUR,
        text: text.into(),
        url: mine.then(|| format!("https://mail.example.com/{ext}")),
        ..Came::default()
    };
    {
        let mut it = Brain::open(&dir.path().join("brain.db")).unwrap();
        it.feed("post", Kind::Mail, "Post", "").unwrap();
        let all = [
            one("1", "Paper", false, 9, "Is 300 g right?"),
            one("2", "Paper", true, 8, "Yes. When does it come?"),
            one("3", "Plums", false, 5, "Twelve crates."),
            one("4", "Plums", true, 4, "Thank you."),
            one("5", "Labels", false, 3, "The green is darker now."),
        ];
        it.put("post", &all, None, now).unwrap();
    }
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 61);
    let screen = phone.until("the computer", |v| v["reach"] == "Here").await;
    assert_eq!(screen["inbox"]["sent"], Value::Null, "nobody asked for it");
    phone.desk.time(now);
    phone.press(json!({"action":"sent", "on":true}));
    let screen =
        phone.until("what was sent", |v| v["inbox"]["sent"]["rows"].as_array().is_some_and(|it| !it.is_empty())).await;
    let sent = &screen["inbox"]["sent"];
    let rows: Vec<_> =
        sent["rows"].as_array().unwrap().iter().map(|it| (&it["title"], &it["to"], &it["due"])).collect();
    assert_eq!(
        rows,
        [(&json!("Paper"), &json!("To Ada"), &json!(true)), (&json!("Plums"), &json!("To Ada"), &json!(false))]
    );
    assert_eq!(
        (&sent["rows"][0]["url"], &sent["more"], &sent["note"]),
        (&json!("https://mail.example.com/2"), &json!(false), &Value::Null)
    );
    // One press says that it needs no answer, and it is still there.
    let first = json!({"action":"settled", "talk":sent["rows"][0]["talk"]});
    phone.press(first.clone());
    let screen = phone
        .until("no answer needed", |v| {
            v["inbox"]["sent"]["rows"].as_array().unwrap().iter().all(|it| it["due"] == false)
        })
        .await;
    assert_eq!(screen["inbox"]["sent"]["rows"].as_array().unwrap().len(), 2);
    assert!(!phone.takes(&first), "pressed twice");
    phone.press(json!({"action":"sent", "on":false}));
    assert_eq!(phone.screen()["inbox"]["sent"], Value::Null);
    // What needs the person does not hang on that look.
    assert_eq!(screen["inbox"]["count"][0], 0);
    let page = include_str!("../web/index.html");
    let places = page.split_once("id=\"counts\"").unwrap().1.split_once("</div>").unwrap().0;
    assert!(places.contains("<button>Sent<"), "{places}");
}

/// What runs stands there without its key, in the turn and behind it.
#[tokio::test]
async fn a_command_that_runs_shows_no_key() {
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 72);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let id = phone.screen()["current"].clone();
    let says = "behind serve --token made-up-9f8e7d => Ready\nrun deploy --token made-up-9f8e7d\nhold";
    phone.press(json!({"action":"edit","thread":id,"text":says}));
    phone.press(json!({"action":"send","thread":id}));
    let of = |v: &Value, what: &str| v["runs"][what][0]["is"].as_str().unwrap_or_default().to_owned();
    let screen = phone.until("both", |v| !of(v, "front").is_empty() && !of(v, "behind").is_empty()).await;
    assert_eq!([of(&screen, "front"), of(&screen, "behind")], ["deploy --token ***", "serve --token ***"]);
}

/// The phone has one clock for the whole turn, as the window does, also while it thinks. A finger on the talk is not somebody who reads
/// further up, so the line over the box does not name the step for it. And a step that read another session leads there, also once the turn
/// is over and opened (LEAD, 2 January, #755).
#[tokio::test]
async fn the_phone_has_one_clock_for_a_turn_and_knows_a_finger_from_who_reads_further_up() {
    use nova_model::{Body, Call, CallState, Ended, Item, ItemId, Mark, RunId, Tool, Work, tools};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 48);
    phone.until("a list", |v| v["reach"] == "Here").await;
    let mut talks = vec![];
    for _ in 0..2 {
        phone.press(json!({"action":"new"}));
        let thread = phone.screen()["current"].clone();
        phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
        phone.press(json!({"action":"send","thread":thread}));
        phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
        talks.push(serde_json::from_value::<nova_model::ThingId>(thread).unwrap());
    }
    let (other, thing, run) = (talks[0], talks[1], Some(RunId::new()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let read = Body::Did(tools::Did {
        what: tools::What::Read,
        name: "Receipts".into(),
        thing: Some(other),
        sign_in: None,
        drew: None,
        sorted: None,
        leads: None,
        shown: false,
        url: None,
        no: None,
        picture: None,
        set: None,
        said: None,
    });
    let mut rev = phone.desk.thing(thing).unwrap().rev + 1_000;
    let mut hears = |phone: &mut Window, all: &[Body], works: bool| {
        rev += 1;
        let mut row = phone.desk.thing(thing).unwrap().clone();
        (row.mark, row.rev) = (if works { Mark::Working { work: Work::Run } } else { Mark::Seen }, rev);
        phone.desk.hear("web", Down::Rows { rev, rows: vec![nova_model::Row::Thing(row)], anew: false });
        let one = |(n, body)| Item { id: ItemId::new(), thing, n, rev, at: n as i64 * 10_000, run, stands: None, body };
        let items = (1..).zip(all.iter().cloned()).map(one).collect();
        phone.desk.hear("web", Down::Items { thing, rev, items, older: Some(false), anew: true });
    };
    let mut all = vec![words("I look."), read, Body::Thought { text: "Where is it?".into(), took: None }];
    hears(&mut phone, &all, true);
    tab::reads(&mut phone.desk, thing, false, false, None);
    let now = phone.screen()["now"].clone();
    assert_eq!((&now[0], &now[1]), (&json!(10_000), &json!("Thinking")), "since the turn began");
    let runs = |state| Body::Call(Call { tool: Tool::Run, target: "npm test".into(), state, ..Call::default() });
    all[2] = runs(CallState::Running);
    hears(&mut phone, &all, true);
    let says = |phone: &mut Window, above, held| {
        tab::reads(&mut phone.desk, thing, above, held, None);
        phone.screen()["now"][1].as_str().unwrap().to_owned()
    };
    assert_eq!(says(&mut phone, false, true), "Working", "under a finger");
    assert_eq!(says(&mut phone, true, false), "Run tests", "where one reads further up");
    assert_eq!(says(&mut phone, true, true), "Run tests", "and there with a finger on it");
    all[2] = runs(CallState::Done);
    all.extend([words("It is there."), Body::Ended(Ended { took: 90_000, ..Ended::default() })]);
    hears(&mut phone, &all, false);
    tab::reads(&mut phone.desk, thing, false, false, None);
    let rests = phone.screen()["over"][0].as_f64();
    tab::reads(&mut phone.desk, thing, false, false, rests);
    let fold =
        phone.screen()["rows"].as_array().unwrap().iter().find(|it| it["fold"].is_string()).unwrap()["id"].clone();
    phone.press(json!({"action":"unfold","thread":thing,"row":fold}));
    let head = phone.screen()["rows"].as_array().unwrap().iter().find(|it| it["head"] == true).unwrap()["id"].clone();
    phone.press(json!({"action":"unfold","thread":thing,"row":head}));
    let rows = phone.screen()["rows"].clone();
    let step =
        rows.as_array().unwrap().iter().find(|it| it["thing"].as_str().is_some_and(|it| it.contains("Receipts")));
    assert_eq!(step.unwrap_or_else(|| panic!("{rows}"))["thread"], json!(other), "{rows}");
}

/// "After a step is done it should be folded, right?" (99, #743): a second after the end the work of a turn is one line on the
/// phone as well, and not under a finger or where somebody reads further up. The page knows the second, and says so.
#[tokio::test]
async fn a_turn_that_is_over_folds_on_the_phone_and_not_under_a_finger() {
    use nova_model::{Body, Call, CallState, Ended, Item, ItemId, RunId, Tool};
    let dir = tempfile::tempdir().unwrap();
    let _host = workshop(dir.path());
    let mut phone = Window::new(dir.path(), Saved::new(), 47);
    phone.until("a list", |v| v["reach"] == "Here").await;
    phone.press(json!({"action":"new"}));
    let thread = phone.screen()["current"].clone();
    phone.press(json!({"action":"edit","thread":thread,"text":"say Hello"}));
    phone.press(json!({"action":"send","thread":thread}));
    phone.until("the answer", |v| shows(v, "Hello") && v["running"] == false).await;
    let (thing, run) = (serde_json::from_value(thread.clone()).unwrap(), Some(RunId::new()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran =
        |target: &str, state| Body::Call(Call { tool: Tool::Run, target: target.into(), state, ..Call::default() });
    let mut all = vec![words("Let me build it."), ran("make", CallState::Done), ran("npm test", CallState::Running)];
    let hears = |phone: &mut Window, rev: u64, all: &[Body]| {
        let one = |(n, body)| Item { id: ItemId::new(), thing, n, rev, at: n as i64 * 10_000, run, stands: None, body };
        let items = (1..).zip(all.iter().cloned()).map(one).collect();
        phone.desk.hear("web", Down::Items { thing, rev, items, older: Some(false), anew: true });
    };
    hears(&mut phone, 900, &all);
    tab::reads(&mut phone.desk, thing, false, false, None);
    all[2] = ran("npm test", CallState::Done);
    all.extend([words("It is built."), Body::Ended(Ended { took: 90_000, ..Ended::default() })]);
    hears(&mut phone, 901, &all);
    let folds = |phone: &mut Window| phone.screen()["rows"].as_array().unwrap().iter().any(|it| it["fold"].is_string());
    let over = phone.screen()["over"].clone();
    assert!(!folds(&mut phone) && over[0].is_u64() && over[1] == false, "it waits for its second: {over}");
    let rests = over[0].as_f64();
    tab::reads(&mut phone.desk, thing, false, true, None);
    assert!(!folds(&mut phone), "under a finger");
    tab::reads(&mut phone.desk, thing, true, false, None);
    assert!(!folds(&mut phone), "where one reads further up");
    tab::reads(&mut phone.desk, thing, false, false, rests);
    assert!(folds(&mut phone), "{}", phone.screen()["rows"]);
    assert!(phone.screen()["over"].is_null());
}
