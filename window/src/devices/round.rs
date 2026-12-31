//! Two computers, once all the way round, by what a person sees and presses: added, named, seen, signed in to, worked on,
//! handed work, asleep and back, brought up to date, removed and added again. Both ways round.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::Reach;
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, PointerButton};
use tempfile::TempDir;

use super::tests::{Memory, runs};
use crate::tests::Screen;

/// One of the two: its engine sleeps and wakes, and what it is stays the same.
struct Computer {
    name: &'static str,
    data: Rc<TempDir>,
    keys: Arc<Memory>,
    book: MemoryLookup,
    stop: Option<mpsc::Sender<()>>,
    screen: Screen,
}

impl Computer {
    fn new(name: &'static str, book: &MemoryLookup) -> Self {
        let (data, keys) = (Rc::new(tempfile::tempdir().unwrap()), Arc::new(Memory::default()));
        // Its own agent is signed in, and a second one is not.
        let other = serde_json::json!([{
            "name": "second", "label": "Second", "version": "1.0", "signed_in": false, "sign_in": "echo Welcome"
        }]);
        std::fs::write(data.path().join("agents.json"), other.to_string()).unwrap();
        let stop = Some(runs(data.path(), name, book, keys.clone()));
        Self { name, keys, book: book.clone(), stop, screen: Screen::on(data.clone()), data }
    }

    fn sleeps(&mut self) {
        self.stop.take();
    }

    fn wakes(&mut self) {
        self.stop = Some(runs(self.data.path(), self.name, &self.book, self.keys.clone()));
    }

    /// To the page of the computers, from wherever one is.
    fn page(&mut self) {
        if self.screen.all("#add-computer").is_empty() {
            self.screen.press("#settings");
            self.screen.press("#list-computers");
        }
    }

    fn row(&self) -> String {
        self.screen.says(ROW)
    }

    fn log(&self) -> String {
        self.screen.log()
    }
}

const ROW: &str = "[id^=\"computer-\"]";

/// Both go on, for each hears the other only while it draws.
fn until(a: &mut Computer, b: &mut Computer, what: &str, within: f32, so: impl Fn(&Computer, &Computer) -> bool) {
    let end = Instant::now() + Duration::from_secs_f32(within);
    while !so(a, b) {
        assert!(
            Instant::now() < end,
            "never: {what}\n{}: {}\n{}: {}",
            a.name,
            a.screen.text(),
            b.name,
            b.screen.text()
        );
        a.screen.run(16.0);
        b.screen.run(16.0);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn is_here(it: &Computer) -> bool {
    it.screen.window.nova.desk.own_computers().iter().filter(|(_, it)| it.reach == Reach::Here).count() == 2
}

/// Shows a link here and takes it there. Gives both.
fn offers(a: &mut Computer) -> (String, String) {
    a.page();
    a.screen.press("#add-computer");
    a.screen.until("the digits", |s| !s.all("#device-digits").is_empty());
    (a.screen.clipboard().expect("the link is copied already"), a.screen.says("#device-digits"))
}

fn takes(b: &mut Computer, link: &str) {
    b.page();
    b.screen.press("#add-computer");
    b.screen.press("#have-link");
    b.screen.does(InputEvent::Paste(link.into()));
    b.screen.run(64.0);
}

/// 1. Link, digits, Allow.
fn adds(a: &mut Computer, b: &mut Computer) {
    let (link, digits) = offers(a);
    takes(b, &link);
    b.screen.types(&digits);
    until(a, b, "whether the other one may, too", 20.0, |_, b| !b.screen.all("#yes").is_empty());
    assert_eq!(b.screen.says(".yes-title"), format!("Let {} use this computer?", a.name));
    until(a, b, "that only Allow is missing", 20.0, |a, b| {
        a.screen.text().contains(&format!("Press Allow on {}", b.name))
    });
    b.screen.press("#yes");
    until(a, b, "both see each other", 20.0, |a, b| is_here(a) && is_here(b));
    until(a, b, "it says so by itself", 5.0, |a, b| a.screen.text().contains(&format!("{} is here", b.name)));
    a.screen.press("#added-done");
    a.screen.run(400.0);
}

/// 1. What goes wrong on the way, each with a way on.
fn adding_goes_wrong(a: &mut Computer, b: &mut Computer) {
    let (link, digits) = offers(a);
    let wrong = format!("{}{}", &digits[..5], (digits.as_bytes()[5] - b'0' + 1) % 10);
    takes(b, &link);
    b.screen.types(&wrong);
    until(a, b, "a no", 20.0, |_, b| !b.screen.all(".device-trouble").is_empty());
    assert!(b.screen.says(".device-trouble").contains("digits"), "{}", b.screen.says(".device-trouble"));
    assert_eq!(b.screen.window.nova.desk.own_computers().len(), 1, "nobody is let in with other digits");
    assert_eq!(b.screen.window.ui.focused(), Some(b.screen.one("#join-digits")), "one types them again at once");
    // The one that shows them takes them back: the link is no good any more, and says that and not something else.
    a.screen.press("#device-cancel");
    a.screen.run(400.0);
    b.screen.types(&digits);
    until(a, b, "that the link is over", 20.0, |_, b| b.screen.says(".device-trouble").contains("new link"));
    b.screen.press("#device-cancel");
    b.screen.run(400.0);
    // The other one goes away in the middle.
    let (link, digits) = offers(a);
    a.sleeps();
    takes(b, &link);
    b.screen.types(&digits);
    b.screen.until("that nobody answers", |s| s.says(".device-trouble").contains("not answer"));
    b.screen.press("#device-cancel");
    a.wakes();
    until(a, b, "it is back", 20.0, |a, _| {
        a.screen.window.nova.desk.own_computers().first().is_some_and(|(_, it)| it.reach == Reach::Here)
    });
    if !a.screen.all("#device-cancel").is_empty() {
        a.screen.press("#device-cancel");
    }
    a.screen.run(400.0);
}

/// 2. Its word, in the row itself, and the same one on both.
fn names(a: &mut Computer, b: &mut Computer, word: &str) {
    a.page();
    a.screen.press(&format!("{ROW} .computer-name"));
    a.screen.does(InputEvent::Command(EditCommand::SelectAll));
    a.screen.types(word);
    a.screen.key(Key::Enter, Modifiers::default());
    b.page();
    until(a, b, "the word on both", 5.0, |a, b| {
        a.row().starts_with(word) && b.screen.says("#this-computer").starts_with(word)
    });
}

/// 3. Who is signed in there, the room, the version, and that it is here.
fn sees(a: &mut Computer, b: &mut Computer) {
    a.page();
    until(a, b, "what is there", 5.0, |a, _| a.row().contains("free") && a.row().contains("Here"));
    a.screen.press(ROW);
    a.screen.run(400.0);
    let open = a.screen.says(&format!("{ROW} .computer-more"));
    assert!(open.contains(&format!("Nova {}", env!("CARGO_PKG_VERSION"))), "{open}");
    assert!(open.contains("Second"), "{open}");
}

/// 4. The agent that is signed out there, from here.
fn signs_in(a: &mut Computer, b: &mut Computer) {
    a.page();
    let button = format!("{ROW} [data-does=\"sign-in\"]");
    until(a, b, "that one is signed out", 5.0, |a, _| !a.screen.all(&button).is_empty());
    a.screen.press(&button);
    // The maker's own sign-in, in a terminal of that computer that is shown here and says where it is.
    until(a, b, "its command ran there", 20.0, |a, b| {
        a.screen.text().contains("Welcome") && a.screen.says(".pane-head h2").ends_with(&format!("on {}", b.name))
    });
    let list = std::fs::read_to_string(b.data.path().join("agents.json")).unwrap();
    std::fs::write(b.data.path().join("agents.json"), list.replace("false", "true")).unwrap();
    a.page();
    until(a, b, "it is signed in", 20.0, |a, _| a.screen.all(&button).is_empty());
}

/// Out of the settings, and a new session on the other computer.
fn begins_there(a: &mut Computer) {
    if !a.screen.all("#settings-close").is_empty() {
        a.screen.press("#settings-close");
        a.screen.run(400.0);
    }
    a.screen.press("#new-tab");
    a.screen.run(200.0);
    a.screen.press(".box .word-computer");
    a.screen.run(400.0);
    let all = a.screen.all("[role=menuitemradio][aria-checked=false]");
    assert_eq!(all.len(), 1, "only the other one is not chosen: {}", a.screen.text());
    a.screen.press_with(all[0], PointerButton::Primary);
    a.screen.run(400.0);
}

/// 5. A session over there: begun, steered, stopped, and what it changed.
fn works_there(a: &mut Computer, b: &mut Computer) {
    begins_there(a);
    a.screen.say("edit bread.txt Rye\nsay The bread is written\nwait");
    until(a, b, "its answer", 20.0, |a, _| a.screen.says(".answer").contains("The bread is written"));
    assert!(b.log().contains("The bread is written") && !a.log().contains("The bread is written"), "it runs there");
    a.screen.say("Rather wheat");
    until(a, b, "it was told", 20.0, |_, b| b.log().contains("Rather wheat"));
    let thing = a.screen.window.nova.here().unwrap();
    if a.screen.window.nova.desk.paper(thing).stops {
        a.screen.press(".send.stops");
    }
    until(a, b, "it stopped", 20.0, |a, _| !a.screen.window.nova.desk.paper(thing).stops);
    until(a, b, "what it changed", 20.0, |a, _| a.screen.text().contains("bread.txt"));
}

/// 6. An agent here gives work to one there, and hears the end of it once.
fn hands_over(a: &mut Computer, b: &mut Computer) {
    a.screen.press("#new-tab");
    a.screen.run(200.0);
    let task = "say The till is counted";
    let start = serde_json::json!({ "words": task, "name": "Till", "on": b.name });
    a.screen.say(&format!("tool start {start}"));
    until(a, b, "it runs there", 20.0, |_, b| b.log().contains("The till is counted"));
    until(a, b, "the answer came back", 20.0, |a, _| a.log().contains("The till is counted"));
    let hears = |it: &Computer| it.log().matches("What you waited for").count();
    let once = hears(a);
    a.screen.run(1_000.0);
    assert_eq!((once, hears(a)), (1, 1), "and once");
}

/// 7. It sleeps in the middle. What was said meanwhile waits here, and is said once.
fn sleeps(a: &mut Computer, b: &mut Computer) {
    begins_there(a);
    a.screen.say("say Before it slept");
    until(a, b, "its answer", 20.0, |a, _| a.screen.says(".answer").contains("Before it slept"));
    b.sleeps();
    until(a, b, "that it is away", 20.0, |a, b| a.screen.says(".foot-away").contains(&format!("{} is away", b.name)));
    a.page();
    assert!(a.row().contains("Does not answer") && a.row().contains("Away"), "{}", a.row());
    a.screen.press("#settings-close");
    a.screen.run(400.0);
    a.screen.say("say After it slept");
    a.screen.run(300.0);
    assert!(!b.log().contains("After it slept"));
    b.wakes();
    until(a, b, "what waited was said", 30.0, |a, _| a.screen.says(".answer").contains("After it slept"));
    a.screen.run(1_000.0);
    let words = |of: &str| a.screen.each(".answer").iter().filter(|it| it.contains(of)).count();
    assert_eq!((words("Before it slept"), words("After it slept")), (1, 1), "nothing is lost, and nothing came twice");
    a.page();
    until(a, b, "it is here again", 1.0, |a, _| a.row().contains("Here"));
}

/// 8. The newer Nova over there, from here, with a session at work.
fn updates(a: &mut Computer, b: &mut Computer) {
    begins_there(a);
    a.screen.say("say Counting\nwait");
    until(a, b, "it works", 20.0, |a, _| a.screen.says(".answer").contains("Counting"));
    a.page();
    let button = format!("{ROW} [data-does=\"update\"]");
    until(a, b, "that it is behind", 5.0, |a, _| !a.screen.all(&button).is_empty());
    a.screen.press(&button);
    until(a, b, "it waits for the session", 20.0, |a, _| a.row().contains("Waits for 1 session"));
    a.screen.press(&format!("{ROW} [data-does=\"finish\"]"));
    a.screen.run(300.0);
    a.screen.press("#yes");
    until(a, b, "it is on the new one", 60.0, |a, _| a.row().contains("On "));
}

/// 9. Cut off at once and with a way back. Then gone on both, and nothing asks for it any more.
fn removes(a: &mut Computer, b: &mut Computer) {
    a.page();
    let button = format!("{ROW} [data-does=\"remove\"]");
    let press = |a: &mut Computer| {
        if a.screen.all(&button).is_empty() {
            a.screen.press(ROW);
            a.screen.run(400.0);
        }
        a.screen.press(&button);
        a.screen.run(300.0);
    };
    press(a);
    until(a, b, "it is cut off at once", 2.0, |a, _| !is_here(a) && !a.screen.all("#computer-undo").is_empty());
    a.screen.press("#computer-undo");
    until(a, b, "it is back without a link", 20.0, |a, b| is_here(a) && is_here(b));
    press(a);
    b.page();
    let alone = |it: &Computer| it.screen.all(ROW).is_empty() && it.screen.window.nova.desk.own_computers().len() == 1;
    until(a, b, "gone on both", 30.0, |a, b| alone(a) && alone(b));
    assert!(a.screen.all("#computer-undo").is_empty(), "the way back is over with it");
    a.screen.run(1_000.0);
    assert!(a.screen.all("#yes").is_empty() && b.screen.all("#yes").is_empty(), "nothing asks for it");
}

fn round(a: &mut Computer, b: &mut Computer) {
    let steps: [(&str, &dyn Fn(&mut Computer, &mut Computer)); 10] = [
        ("adding goes wrong", &adding_goes_wrong),
        ("add", &adds),
        ("name", &|a, b| {
            let own = b.name;
            names(a, b, "Attic");
            names(a, b, own);
        }),
        ("see", &sees),
        ("sign in there", &signs_in),
        ("a session there", &works_there),
        ("work handed over", &hands_over),
        ("asleep and back", &sleeps),
        ("update", &updates),
        ("remove, and add again", &|a, b| {
            removes(a, b);
            adds(a, b);
            removes(a, b);
        }),
    ];
    for (step, does) in steps {
        eprintln!("{} and {}: {step}", a.name, b.name);
        does(a, b);
    }
}

#[test]
fn two_computers_go_once_all_the_way_round() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (Computer::new("Desk", &book), Computer::new("Laptop", &book));
    round(&mut a, &mut b);
    round(&mut b, &mut a);
}
