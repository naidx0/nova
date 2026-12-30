//! Two windows, each with its own engine, that find each other on this computer only: no relay, no key store.

use std::sync::{Arc, Mutex};

use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr};
use nova_host::{Limits, Options, PretendKeys};
use nova_road::{Device, Identity, KeyStore, RelayMode};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers};
use tempfile::TempDir;
use zeroize::Zeroizing;

use super::*;
use crate::tests::Screen;

#[derive(Default)]
struct Memory(Mutex<Option<Zeroizing<Vec<u8>>>>);

impl KeyStore for Memory {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock().unwrap() = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

/// One that nobody made and nobody can use.
pub fn link() -> String {
    format!("nova://join/#{}.{}", "5d".repeat(32), "a0".repeat(16))
}

async fn device(book: &MemoryLookup) -> Device {
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let identity = Identity::open(Arc::new(Memory::default())).unwrap();
    let device = identity.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

/// A window whose engine has a device of its own. Both end with the test.
pub fn screen(name: &str, book: &MemoryLookup) -> Screen {
    screen_with(name, book, |_| ())
}

pub fn screen_with(name: &str, book: &MemoryLookup, before: impl FnOnce(&std::path::Path)) -> Screen {
    let data = tempfile::tempdir().unwrap();
    before(data.path());
    engine(&data, name, book);
    Screen::on(data)
}

fn engine(data: &TempDir, name: &str, book: &MemoryLookup) {
    let (path, name, book) = (data.path().to_path_buf(), name.to_string(), book.clone());
    std::thread::spawn(move || {
        Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
            let device = device(&book).await;
            let agents: Vec<Arc<dyn nova_agents::Agent>> = nova_host::pretend_agents(&path);
            let mut words = ["--exact", "--ignored", "tests::the_tools_of_an_agent", "mcp"].map(String::from).to_vec();
            words.push(path.display().to_string());
            let options = Options {
                folder: path.clone(),
                name,
                limits: Limits::default(),
                agents,
                tools: Some((std::env::current_exe().unwrap(), words)),
                outside: vec![],
                keys: Some(Arc::new(PretendKeys { folder: path.clone(), all: Mutex::default() })),
            };
            nova_host::run_with_door(options, Some(device.managed(&path))).await
        })
    });
}

fn connected(s: &mut Screen) {
    if s.all("#join").is_empty() {
        s.press("#settings");
        s.press("#list-connected");
    }
}

/// The window of a second computer, after it joined the first, and the road to that.
pub fn joined(a: &mut Screen, book: &MemoryLookup) -> (Screen, String) {
    let mut b = screen("Laptop", book);
    let (link, digits) = shown(a);
    joins_with(&mut b, &link, &digits);
    b.until("the other computer", |s| s.window.nova.roads().len() == 2);
    let road = b.window.nova.roads().into_iter().find(|it| it != HERE).unwrap();
    (b, road)
}

/// What the first window shows: the link and the digits.
pub fn shown(s: &mut Screen) -> (String, String) {
    connected(s);
    s.press("#add-device");
    s.until("the digits", |s| !s.all("#device-digits").is_empty());
    let Step::Offer { made: Some(it), .. } = &s.window.nova.see::<Devices>().step else { panic!("no digits") };
    (it.link().into(), it.digits().into())
}

fn enter(s: &mut Screen) {
    s.key(Key::Enter, Modifiers::default());
}

pub fn joins_with(s: &mut Screen, link: &str, digits: &str) {
    connected(s);
    s.press("#join");
    s.does(InputEvent::Paste(link.into()));
    enter(s);
    s.types(digits);
    enter(s);
}

fn log(s: &Screen) -> String {
    s.log()
}

/// The computer of the first session has this short name in the first window. The second one sends only while it runs.
fn both(a: &mut Screen, b: &mut Screen, what: &str, nick: &str) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while a.says(".session .far") != nick {
        assert!(std::time::Instant::now() < end, "never: {what}: {}", a.says(".session .far"));
        a.run(16.0);
        b.run(16.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_link_and_six_digits_bring_the_work_of_one_computer_into_the_window_of_another() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let mut b = screen("Laptop", &book);
    a.say("say Written on the desk\nwait");
    a.until("the answer", |s| s.says(".answer").contains("Written on the desk"));
    let thing = a.window.nova.here().unwrap();
    crate::control::tests::phones_go_to(&mut a, "https://phone.example/");
    connected(&mut a);
    a.until("the offer for a phone", |s| !s.all("#no-phone").is_empty());
    let (link, digits) = shown(&mut a);

    // Digits that are wrong by one, as people type them.
    let wrong = format!("{}{}", &digits[..5], (digits.as_bytes()[5] - b'0' + 1) % 10);
    joins_with(&mut b, &link, &wrong);
    b.until("a no", |s| !s.all(".device-trouble").is_empty());
    assert_eq!(b.window.nova.roads(), [HERE], "nobody is let in with other digits");
    b.run(64.0);
    let field = b.one("#join-digits");
    assert_eq!(b.window.ui.input_value(field), "", "wrong digits do not stay");
    assert_eq!(b.window.ui.focused(), Some(field), "one types them again at once");
    b.types(&format!("{} {}", &digits[..3], &digits[3..]));
    b.press("#device-connect");
    b.until("the session of the other computer", |s| s.window.nova.desk.thing(thing).is_some());
    b.until("its row", |s| s.says(".set [id^=\"computer-\"]") == "DeskShort name");
    assert!(
        b.says("#this-computer").contains("This one"),
        "among several it has its name: {}",
        b.says("#this-computer")
    );
    a.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    assert!(a.all("#device-digits").is_empty(), "the digits are gone once they are used");
    a.until("no offer any more", |s| s.all("#no-phone").is_empty());

    b.until("where each session is", |b| b.says(".session .far") == "Desk");

    // A short name that is given here holds there too, and none brings back its own.
    connected(&mut b);
    b.press("[id^=\"computer-\"] [data-does=\"does\"]");
    b.instead("Attic");
    b.key(Key::Enter, Modifiers::default());
    b.until("in the list", |b| b.says(".session .far") == "Attic");
    both(&mut a, &mut b, "there as well", "Attic");
    b.press("[id^=\"computer-\"] [data-does=\"does\"]");
    b.does(InputEvent::Command(EditCommand::SelectAll));
    b.backspace();
    b.key(Key::Enter, Modifiers::default());
    both(&mut a, &mut b, "its own again", "Desk");

    // What is said in the second window goes to the agent on the first computer.
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    b.window.nova.focus_box();
    b.until("what was said there", |s| s.says(".answer").contains("Written on the desk"));
    b.say("Said on the laptop");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !log(&a).contains("Said on the laptop") {
        assert!(std::time::Instant::now() < end, "its agent never hears it");
        b.run(16.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!log(&b).contains("Said on the laptop"), "and no agent here");

    // Another window of the second computer finds it again by itself.
    let mut b = b.again();
    b.until("the other computer again", |s| s.window.nova.roads().len() == 2);

    // Taken away on the first, it is over on the second.
    a.press("[id^=\"phone-\"] .entry");
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    assert!(a.window.nova.see::<Devices>().any(), "the first press only asks");
    assert_eq!(a.says("[data-does=\"remove\"]").trim(), "Remove it now");
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    a.until("it is gone", |s| s.all("[id^=\"phone-\"]").is_empty());
    connected(&mut b);
    // Not "does not answer", as before: since the road brings the reason, it is not taken for one that is asleep.
    b.until("it says why", |s| {
        s.says(".set [id^=\"computer-\"]").starts_with("DeskThe other computer did not let you in. Ask for a new code.")
    });
}

#[test]
fn both_computers_see_each_other_after_one_press_and_neither_after_one_is_taken_away() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let (mut b, _) = joined(&mut a, &book);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    assert_eq!(
        (b.says(".yes-title"), b.says(".yes-line")),
        ("Let Desk use this computer?".into(), "It can do everything here".into())
    );
    // It comes by itself, so an Enter that was meant for something else is no yes.
    assert_eq!(b.window.ui.focused(), Some(b.one("#yes-no")));
    b.shots("asks-computer", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    assert_eq!(a.window.nova.desk.own_computers().len(), 1, "nothing before that press");
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    a.until("the second one, without a press here", |s| s.window.nova.desk.own_computers().len() == 2);
    a.until("its name", |s| s.says(".set [id^=\"computer-\"]") == "LaptopShort name");
    assert!(a.all("[id^=\"phone-\"]").is_empty(), "it is a computer now, and not one more device");

    b.say("say Written on the laptop");
    b.window.ui.set_viewport(1200.0, 700.0, 1.0);
    b.run(64.0);
    b.press("[id^=\"computer-\"] .entry");
    b.run(300.0);
    let (whole, button) = (b.rect(b.one(".set")), b.rect(b.one("[data-does=\"remove\"]")));
    assert!(
        button[1] + button[3] <= whole[1] + whole[3],
        "what one can do with it is in sight: {button:?} in {whole:?}"
    );
    b.press("[id^=\"computer-\"] [data-does=\"remove\"]");
    b.press("[id^=\"computer-\"] [data-does=\"remove\"]");
    b.until("it is gone here", |s| s.window.nova.desk.own_computers().len() == 1);
    a.until("and says so there", |s| s.says(".set [id^=\"computer-\"]").contains("did not let you in"));
    a.press("[id^=\"computer-\"] .entry");
    a.press("[id^=\"computer-\"] [data-does=\"remove\"]");
    a.press("[id^=\"computer-\"] [data-does=\"remove\"]");
    a.until("and goes there, too", |s| s.window.nova.desk.own_computers().len() == 1);
}

#[test]
fn of_two_computers_with_one_name_only_the_chosen_one_has_the_mark() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Desk", &book));
    let (link, digits) = shown(&mut a);
    joins_with(&mut b, &link, &digits);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let thing = b.window.nova.desk.front().thing().unwrap();
    crate::talk::projects::computers(&mut b.window.nova, thing);
    b.run(64.0);
    assert_eq!(b.all("[role=menuitemradio]").len(), 2, "{}", b.text());
    assert_eq!(b.all("[role=menuitemradio][aria-checked=true]").len(), 1);
}

/// The computer is chosen by itself, in the line of the box, with a press or with the keys. The list of models is then that
/// of this one, and says no computer's name. Once a session has begun it is a word.
#[test]
fn a_press_on_the_computer_chooses_another_one_and_the_models_are_those() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.run(200.0);
    let thing = b.window.nova.here().unwrap();
    assert_eq!(b.says(".pane.on .word-computer .fades"), "Laptop");
    b.press(".pane.on .word-computer");
    b.run(300.0);
    let lines = b.each("[role=menuitemradio]");
    assert_eq!(lines, ["Laptop", "Desk"], "{}", b.text());
    // The list stands under the box and covers none of its buttons.
    let (menu, of) = (b.rect(b.one(".pop:not(.closing)")), b.rect(b.one(".pane.on .box")));
    assert!((menu[1] - of[1] - of[3] - 8.0).abs() < 1.0, "{menu:?} under {of:?}");
    // Each has its sign before its name, and the one that is chosen the tick at the other end.
    assert_eq!(b.all(".pop:not(.closing) .mi-lead .ico").len(), 3, "two computers, and what adds one");
    for (n, line) in b.all("[role=menuitemradio]").into_iter().enumerate() {
        let [x, _, w, _] = b.rect(line);
        let sign = b.rect(b.part(line, ".mi-lead .ico"));
        assert!(sign[0] - x < 14.0 && sign[2] > 10.0, "{sign:?} in {x}");
        let tick = b.window.ui.query_all_in(line, ".mi-ck .ico").unwrap();
        let tick: Vec<_> = tick.into_iter().map(|it| b.rect(it)).filter(|it| it[2] > 0.0).collect();
        assert_eq!(tick.len(), usize::from(n == 0), "{tick:?}");
        assert!(tick.iter().all(|it| x + w - it[0] - it[2] < 14.0), "{tick:?} in {x} {w}");
    }
    // With the keys, as in every menu.
    b.key(Key::Down, Modifiers::default());
    if b.each("[role=menuitemradio].on, [role=menuitemradio].hi, [role=menuitemradio]:focus") == ["Laptop"] {
        b.key(Key::Down, Modifiers::default());
    }
    enter(&mut b);
    b.until("the other one", |s| s.window.nova.desk.computer_for(thing).unwrap().road == Some(&*road));
    b.run(200.0);
    assert_eq!(b.says(".pane.on .word-computer .fades"), "Desk");
    b.until("who answers there", |s| !s.all(".pane.on .box .model").is_empty());
    b.press(".pane.on .box .model");
    b.run(500.0);
    let list = b.says(".models");
    assert!(!list.contains("Desk") && !list.contains("Laptop"), "{list}");
    b.key(Key::Escape, Modifiers::default());
    b.run(300.0);
    b.press(".pane.on textarea");
    b.say("say Hello");
    b.until("an answer", |s| s.says(".pane.on .answer").contains("Hello"));
    assert!(b.all(".pane.on .word-computer").is_empty(), "it stays where it began");
}

/// What each model did, so that the chart stands beside the list.
fn measured(data: &std::path::Path) {
    std::fs::create_dir_all(data.join("window")).unwrap();
    let table = include_bytes!("../../../crates/nova-desk/tests/synthetic-comparison.csv");
    std::fs::write(data.join("window/intelligence.csv"), table).unwrap();
}

/// "Chart always stays." The list went from wide to narrow when one chose a computer whose models nobody measured.
#[test]
fn decided_the_chart_stays_beside_the_models_of_every_computer() {
    let book = MemoryLookup::new();
    let agents = |model: &str| {
        let one = serde_json::json!([{"name": "claude", "label": "Claude Code", "version": "1.0.0", "signed_in": true,
            "models": [{"name": model, "efforts": ["low", "high"]}]}]);
        move |data: &std::path::Path| {
            measured(data);
            std::fs::write(data.join("agents.json"), one.to_string()).unwrap();
        }
    };
    let mut a = screen_with("Desk", &book, agents("Unknown 1"));
    let mut b = screen_with("Laptop", &book, agents("Opus 5.6"));
    let (link, digits) = shown(&mut a);
    joins_with(&mut b, &link, &digits);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let there = b.window.nova.desk.own_computers().into_iter().find(|it| it.1.name == "Desk").unwrap().0;
    b.until("its agents", |s| s.window.nova.desk.agents_at(there).is_some_and(|all| !all.is_empty()));
    b.window.ui.set_viewport(1440.0, 900.0, 1.0);
    b.run(400.0);
    let thing = b.window.nova.here().unwrap();
    let mut stood = vec![];
    for (computer, dots) in [(0, 1), (there, 0)] {
        b.window.nova.act(|d| d.choose_computer(thing, computer));
        b.run(300.0);
        b.press(".pane.on .box .model");
        b.run(500.0);
        assert_eq!((b.all(".chart").len(), b.all(".chart-dot").len()), (1, dots), "{}", b.says(".models"));
        assert_eq!(b.says(".chart-none"), if dots == 0 { "No numbers for these models" } else { "" });
        let sheet = b.rect(b.one(".models"));
        stood.push((sheet[0], sheet[2]));
        b.key(Key::Escape, Modifiers::default());
        b.run(300.0);
    }
    assert_eq!(stood[0], stood[1], "the sheet is another one");
}

/// "Give them one word, one name. So it's easy to say." One stands on a desk and the other one is a laptop: at the box and in
/// the list each has its own sign and its word, and the whole name is under the pointer.
#[test]
fn decided_a_computer_has_its_own_sign_and_one_word() {
    let book = MemoryLookup::new();
    let mut a = screen_with("Mac Studio", &book, |data| std::fs::write(data.join("stands"), "").unwrap());
    let (mut b, _) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.run(200.0);
    let signs = |s: &Screen, what: &str| {
        let is = |root| stencil_icons::IconHandle { root }.current(&s.window.ui);
        s.all(what).into_iter().map(is).collect::<Vec<_>>()
    };
    let (laptop, stands) = (Some(Icon::Laptop.any()), Some(Icon::Monitor.any()));
    assert_eq!(signs(&b, ".pane.on .word-computer > svg"), [laptop]);
    b.press(".pane.on .word-computer");
    b.run(300.0);
    assert_eq!(signs(&b, "[role=menuitemradio] .mi-lead svg"), [laptop, stands]);
    assert_eq!(b.each("[role=menuitemradio]"), ["Laptop", "Studio"]);
    b.press_with(b.all("[role=menuitemradio]")[1], stencil_ui::PointerButton::Primary);
    b.run(300.0);
    assert_eq!(signs(&b, ".pane.on .word-computer > svg"), [stands]);
    let button = b.one(".pane.on .word-computer");
    let whole = b.window.ui.attr(button, "title").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!((b.says(".pane.on .word-computer .fades").as_str(), whole.as_deref()), ("Studio", Some("Mac Studio")));
}

/// "Give them one word, one name. So it's easy to say." That holds wherever one is named: nobody reads or hears its whole name,
/// which is for a tooltip.
#[test]
fn decided_a_computer_is_one_word_wherever_it_is_named() {
    use crate::control::List;
    let spots = |s: &Screen, wher: &str| {
        let said = |name: &str| {
            let all = s.all(&format!("[{name}]")).into_iter();
            all.filter_map(|it| Some(s.window.ui.attr(it, name)?.text()?.into_owned())).collect::<Vec<_>>()
        };
        let all = [vec![s.text()], said("aria-label"), said("placeholder")].concat();
        let whole: Vec<_> = all.iter().filter(|it| it.contains("Mac Studio") || it.contains("MacBook Pro")).collect();
        assert!(whole.is_empty(), "{wher}: {whole:?}");
        all.iter().filter(|it| it.contains("Studio")).count()
    };
    let named = |s: &Screen, wher: &str| assert!(spots(s, wher) > 0, "{wher} does not name it: {}", s.text());
    let book = MemoryLookup::new();
    let mut a = screen_with("Mac Studio", &book, |data| std::fs::write(data.join("stands"), "").unwrap());
    let shop = tempfile::tempdir().unwrap();
    let shop = nova_model::files::real(shop.path()).unwrap().join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    a.window.nova.act(|d| d.make_project(0, "shop", Some(shop.to_string_lossy().into_owned())));
    a.say("say Written there");
    a.until("the answer", |s| s.says(".answer").contains("Written there"));
    let there = a.window.nova.here().unwrap();

    let mut b = screen_with("MacBook Pro", &book, |_| ());
    let (link, digits) = shown(&mut a);
    joins_with(&mut b, &link, &digits);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    named(&b, "the question whether it may");
    b.press("#yes-no");
    b.until("its session", |s| s.window.nova.desk.thing(there).is_some());
    b.run(400.0);
    named(&b, "the connections");
    for list in [List::General, List::Connected, List::Keys, List::Nova, List::Inbox] {
        crate::control::open(&mut b.window.nova, list);
        b.run(400.0);
        if !b.all("#may-each").is_empty() {
            b.press("#may-each");
            b.run(300.0);
            named(&b, "what agents may do on each");
        }
        spots(&b, &format!("{list:?}"));
    }
    b.window.nova.act(|d| d.go(nova_desk::View::Control));
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.run(300.0);
    named(&b, "the list at the left");

    // A new session, first here and then there.
    b.press("#new-project");
    b.run(300.0);
    assert!(b.each(".folder-one").iter().any(|it| it.contains("on Studio")), "{:?}", b.each(".folder-one"));
    named(&b, "the projects");
    b.key(Key::Escape, Modifiers::default());
    b.run(300.0);
    let thing = b.window.nova.here().unwrap();
    let far = b.window.nova.desk.own_computers().into_iter().find(|it| it.1.name == "Studio").unwrap().0;
    b.press(".pane.on .word-computer");
    b.run(300.0);
    named(&b, "the computers");
    b.key(Key::Escape, Modifiers::default());
    b.window.nova.act(|d| d.choose_computer(thing, far));
    b.run(300.0);
    b.press("#new-project");
    b.run(300.0);
    assert_eq!(b.says(".folders-system .folder-name"), "Folders on Studio");
    b.press(".folders-system .folder-one");
    b.until("its folders", |s| !s.all("#elsewhere-take").is_empty());
    assert!(b.text().contains("A folder on Studio"), "{}", b.text());
    named(&b, "its folders");
    b.key(Key::Escape, Modifiers::default());
    b.run(300.0);

    b.window.nova.act(|d| d.run(nova_desk::Command::Find));
    b.run(300.0);
    b.types("shop");
    b.until("the project", |s| s.text().contains("New session in shop"));
    named(&b, "what one finds");
    b.key(Key::Escape, Modifiers::default());
    b.run(300.0);

    b.window.nova.act(|d| d.go(nova_desk::View::Thing(there)));
    b.until("its talk", |s| s.says(".pane.on .answer").contains("Written there"));
    named(&b, "its session");
    // It goes away, and what is said waits for it.
    let road = b.window.nova.desk.computer_for(there).unwrap().road.unwrap().to_owned();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.window.nova.focus_box();
    b.run(100.0);
    b.types("And then?");
    b.key(Key::Enter, Modifiers::default());
    b.until("that it waits", |s| s.text().contains("Goes out when Studio is back"));
    assert_eq!(b.says(".foot-away"), "Studio is away. Your words wait here");
    named(&b, "one that is away");
    crate::control::open(&mut b.window.nova, List::Connected);
    b.run(400.0);
    named(&b, "the connections while it is away");
    // Its whole name is there for whoever wants it.
    let row = b.one(".plug-row[id^=\"computer-\"]");
    assert_eq!(b.window.ui.attr(row, "title").unwrap().text().unwrap(), "Mac Studio");
}

/// To be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_two_computers_and_their_models() {
    let book = MemoryLookup::new();
    let agents = |change: fn(&mut serde_json::Value)| {
        let all = crate::talk::models_tests::agents(change).to_string();
        move |data: &std::path::Path| {
            std::fs::write(data.join("absent"), "").unwrap();
            std::fs::write(data.join("agents.json"), all).unwrap();
            measured(data);
        }
    };
    let mut a = screen_with("Mac Studio", &book, |data| {
        agents(|_| ())(data);
        std::fs::write(data.join("stands"), "").unwrap();
    });
    let mut b = screen_with("MacBook Pro", &book, agents(|_| ()));
    let (link, digits) = shown(&mut a);
    joins_with(&mut b, &link, &digits);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| _ = d.set("frame", "gray"));
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let there = b.window.nova.desk.own_computers().into_iter().find(|it| it.1.name == "Studio").unwrap().0;
    b.until("its agents", |s| s.window.nova.desk.agents_at(there).is_some_and(|all| all.len() > 5));
    let looks = |b: &mut Screen, name: &str| {
        for (wide, high) in [(1440.0, 900.0), (480.0, 900.0)] {
            b.window.ui.set_viewport(wide, high, 2.0);
            b.run(400.0);
            b.shot(&format!("computers-{name}-{wide}"));
            b.press(".pane.on .word-computer");
            b.run(400.0);
            b.shot(&format!("computers-{name}-{wide}-list"));
            b.key(Key::Escape, Modifiers::default());
            b.run(300.0);
            b.press(".pane.on .box .model");
            b.run(500.0);
            b.shot(&format!("computers-{name}-{wide}-models"));
            let omp = b.window.nova.desk.choosing().unwrap().providers.iter().position(|it| it.agent == "omp").unwrap();
            b.window.nova.act(|d| d.open_provider(omp));
            b.run(500.0);
            b.shot(&format!("computers-{name}-{wide}-open"));
            b.press(".models-more");
            b.run(500.0);
            b.shot(&format!("computers-{name}-{wide}-more"));
            b.key(Key::Escape, Modifiers::default());
            b.run(300.0);
        }
    };
    looks(&mut b, "here");
    let thing = b.window.nova.here().unwrap();
    b.window.nova.act(|d| d.choose_computer(thing, there));
    b.run(400.0);
    looks(&mut b, "there");
    drop(a);
    // The line itself finds that out only after a while.
    let road = b
        .window
        .nova
        .desk
        .own_computers()
        .into_iter()
        .find_map(|it| it.1.road.map(str::to_owned).filter(|_| it.0 == there))
        .unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.until("it is away", |s| s.window.nova.desk.rests(there).is_some());
    b.window.ui.set_viewport(1440.0, 900.0, 2.0);
    b.press(".pane.on .word-computer");
    b.run(400.0);
    b.shot("computers-away-list");
}

#[test]
fn a_session_begins_in_any_folder_of_the_other_computer() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let there = tempfile::tempdir().unwrap();
    let there = nova_model::files::real(there.path()).unwrap();
    std::fs::create_dir_all(there.join("Work/shop")).unwrap();
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let thing = b.window.nova.desk.front().thing().unwrap();
    let at = b.window.nova.desk.own_computers().iter().find(|(_, it)| it.road == Some(&*road)).unwrap().0;
    b.window.nova.act(|d| d.choose_computer(thing, at));
    b.run(64.0);
    // With two the box says which one it is.
    let computer = |b: &mut Screen, wide: f32| {
        b.window.ui.set_viewport(wide, 900.0, 1.0);
        b.run(300.0);
        let (button, name) = (b.one(".box .word-computer"), b.one(".box .word-computer .fades"));
        assert_eq!(b.window.ui.attr(button, "title").unwrap().text().unwrap(), "Desk");
        assert_eq!(b.window.ui.text_content(name), "Desk");
        (b.rect(button)[2] > 0.0, b.rect(name)[2] > 0.0)
    };
    // The models are those of this computer, so its name is there in every room.
    assert_eq!([600.0, 1440.0].map(|wide| computer(&mut b, wide)), [(true, true); 2]);
    b.press("#new-project");
    // A folder of the computer one sits at is nothing to the other one.
    let own = tempfile::tempdir().unwrap();
    b.types(&own.path().to_string_lossy());
    b.run(64.0);
    assert!(b.all(".folders-all .folder-one").is_empty(), "{}", b.text());
    assert_eq!(b.says(".folders-system .folder-name"), "Folders on Desk");
    b.press(".folders-system .folder-one");
    b.until("its folders", |s| !s.all("#elsewhere-take").is_empty());
    assert!(b.text().contains("A folder on Desk"), "{}", b.text());
    let path = b.one("#elsewhere-path");
    b.window.ui.focus(path);
    b.window.ui.set_input_value(path, "/no/such/folder");
    enter(&mut b);
    b.until("a word when there is none", |s| s.text().contains("This folder is not there."));
    b.window.ui.set_input_value(path, &there.join("Work").to_string_lossy());
    enter(&mut b);
    b.until("what is in it", |s| s.says(".elsewhere-one") == "shop");
    b.press(".elsewhere-one");
    b.shots("elsewhere", &[(900.0, 800.0), (1440.0, 800.0)], 400.0);
    b.until("one goes on into it", |s| s.says("#elsewhere-take") == "Work in shop");
    b.press("#elsewhere-take");
    b.run(64.0);
    let paper = b.window.nova.desk.paper(thing);
    assert_eq!((paper.project, paper.computer.as_deref()), (Some("shop"), Some("Desk")));
    let shell = Some(if cfg!(windows) { "cmd" } else { "/bin/sh" }.into());
    b.window.nova.act(|d| d.start(thing, nova_model::Kind::Terminal { shell }, "Shop"));
    b.until("the terminal says where it is", |s| s.says(".pane-head h2").ends_with("/Work/shop on Desk"));

    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(300.0);
    assert_eq!(b.says(".foot-away"), "Desk is away. Your words wait here");
}

#[test]
fn the_digits_go_with_the_list_with_cancel_and_with_their_time() {
    let mut s = screen("Desk", &MemoryLookup::new());
    let gone =
        |s: &Screen| matches!(s.window.nova.see::<Devices>().step, Step::No) && s.all("#device-digits").is_empty();
    let (_, digits) = shown(&mut s);
    assert_eq!(s.says("#device-digits"), digits);
    s.press("#device-cancel");
    assert!(gone(&s), "Cancel leaves the digits");
    let (_, next) = shown(&mut s);
    assert_ne!(digits, next);
    // Somebody who changes their mind quickly still gets digits that are good.
    for _ in 0..100 {
        step(&mut s.window.nova, Step::No);
        offer(&mut s.window.nova, None);
        s.until("digits, and no trouble", |s| {
            let it = s.window.nova.see::<Devices>();
            assert_eq!(it.trouble, None);
            matches!(it.step, Step::Offer { made: Some(_), .. })
        });
    }
    s.press("#list-general");
    s.run(64.0);
    assert!(gone(&s), "another list leaves the digits");
    s.press("#list-connected");
    assert!(gone(&s), "and they do not come back");
    shown(&mut s);
    let until = s.window.nova.clock + DEVICE_CODE.as_secs_f64();
    s.jump(599.0);
    assert_eq!(s.all("#device-digits").len(), 1, "one second is left");
    s.jump(until - s.window.nova.clock + 0.1);
    s.run(64.0);
    assert!(gone(&s), "their time is over");
    assert!(s.says(".device-trouble").contains("These digits are over"));
}

/// The row led to a link for another computer, which no camera reads.
#[test]
fn a_phone_gets_squares_for_its_camera_and_six_digits_once_its_page_has_an_address() {
    const PAGE: &str = "https://phone.example/";
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    s.run(200.0);
    assert!(s.all("#no-phone").is_empty(), "without an address it leads nowhere");
    crate::control::tests::phones_go_to(&mut s, PAGE);
    s.until("the way for a phone", |s| !s.all("#no-phone").is_empty());
    s.press("#no-phone [data-does=\"does\"]");
    s.until("the squares", |s| !s.all("#device-squares").is_empty());
    let Step::Offer { made: Some(it), .. } = &s.window.nova.see::<Devices>().step else { panic!("nothing is offered") };
    let (link, digits, squares) = (it.link().to_owned(), it.digits().to_owned(), it.squares(PAGE).unwrap());
    assert_eq!(s.says("#device-digits"), digits);
    assert!(!s.text().contains(&link) && s.clipboard().is_none_or(|it| it != link), "a phone reads it from the screen");
    // What is drawn is what the camera shall read, square by square.
    let path =
        s.window.ui.attr(s.one("#device-squares path"), "d").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    let mut drawn = vec![vec![false; squares.len()]; squares.len()];
    for run in path.split('M').skip(1) {
        let (at, wide) = run.split_once('h').unwrap();
        let (x, y) = at.split_once(' ').unwrap();
        let [x, y, wide] = [x, y, wide.split_once('v').unwrap().0].map(|it| it.parse::<usize>().unwrap());
        drawn[y][x..x + wide].fill(true);
    }
    assert!(drawn == squares);
    let side = s.rect(s.one("#device-squares"));
    assert!(side[2] == side[3] && side[2] % squares.len() as f32 == 0.0, "no edge is grey: {side:?}");
    s.shots("phone", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
    s.press("#device-cancel");
    assert!(s.all("#device-squares").is_empty());
}

#[test]
fn an_offer_that_no_engine_makes_says_so() {
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    s.window.nova.data = Default::default();
    offer(&mut s.window.nova, None);
    s.until("no moment that never ends", |s| matches!(s.window.nova.see::<Devices>().step, Step::No));
    s.run(64.0);
    assert!(!s.says(".device-trouble").is_empty());
}

/// Two presses on each side: the plug and one more. The link and the digits do the rest.
#[test]
fn a_second_computer_joins_with_two_presses_on_each_side() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    a.press("#connections");
    a.press("#add-device");
    a.until("the digits", |s| !s.all("#device-digits").is_empty());
    a.run(64.0);
    let link = a.clipboard().expect("the link is copied already");
    let digits = a.says("#device-digits");
    b.press("#connections");
    b.press("#join");
    b.does(InputEvent::Paste(link));
    b.run(64.0);
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-digits")), "a whole link leads to the digits");
    b.types(&digits[..5]);
    b.run(64.0);
    assert!(matches!(b.window.nova.see::<Devices>().step, Step::Join { busy: false }), "five are not enough");
    b.types(&digits[5..]);
    b.until("the other computer", |s| s.window.nova.roads().len() == 2);
}

/// What to do there is the head of it, and nothing explains the buttons.
#[test]
fn a_device_is_added_without_a_line_that_explains() {
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    step(&mut s.window.nova, Step::Sample);
    s.run(200.0);
    let head = "On the other computer: Connections, I have a link";
    assert_eq!((s.says(".connect-whose").as_str(), s.all(".connect-words").len()), (head, 0));
}

/// Else all other computers would be gone from the list without a word.
#[test]
fn a_key_that_waits_for_me_is_told_where_my_devices_stand() {
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    looked(&mut s.window.nova, Err(io::ErrorKind::ConnectionRefused.into()));
    s.run(64.0);
    assert!(s.all(".device-trouble").is_empty(), "no way outside is no news");
    looked(&mut s.window.nova, Err(io::Error::new(io::ErrorKind::ResourceBusy, "Press Add a device.")));
    s.run(64.0);
    assert_eq!(s.says(".device-trouble"), "Press Add a device.");
    shown(&mut s);
    assert!(s.all(".device-trouble").is_empty(), "it was pressed");
}

#[test]
fn words_that_are_no_link_are_sent_to_nobody() {
    let mut s = screen("Desk", &MemoryLookup::new());
    joins_with(&mut s, "https://example.com", "123456");
    assert_eq!(s.says(".device-trouble"), "Paste the link and all six digits");
    assert!(matches!(s.window.nova.see::<Devices>().step, Step::Join { busy: false }));
    let (says, link) = (s.one(".device-trouble"), s.one("#join-link"));
    assert!(s.rect(says)[1] < s.rect(link)[1], "in sight, over the fields that it is about");
    s.key(Key::Escape, Modifiers::default());
    s.run(64.0);
    assert!(s.all("#join-link").is_empty() && s.all(".device-trouble").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    type PictureStep = (&'static str, fn(&mut Nova));
    // A picture must never have real digits in it.
    let steps: [PictureStep; 5] = [
        ("list", |_| ()),
        ("offer", |n| step(n, Step::Sample)),
        ("join", join),
        ("joining", |n| step(n, Step::Join { busy: true })),
        ("refused", |n| {
            step(n, Step::Join { busy: false });
            n.my::<Devices>().trouble = Some("The other computer did not let you in. Ask for a new code.".into());
        }),
    ];
    for (name, go) in steps {
        go(&mut s.window.nova);
        s.shots(&format!("devices-{name}"), &[(420.0, 800.0), (900.0, 800.0), (1440.0, 800.0)], 400.0);
    }
}

/// Another one that joined, without the list in front: a question may lie over that.
fn joins_too(b: &mut Screen, a: &mut Screen, name: &str) {
    let (link, digits) = shown(a);
    step(&mut b.window.nova, Step::Join { busy: false });
    connect(&mut b.window.nova, &link, &digits);
    b.until("the other one", |s| {
        s.window.nova.desk.own_computers().iter().any(|(_, it)| it.name == name && it.reach == Reach::Here)
    });
    b.until("that it asks", |s| s.window.nova.see::<Devices>().lets.len() == 2);
}

#[test]
fn a_computer_that_gave_up_asks_no_longer() {
    let book = MemoryLookup::new();
    let (mut a, mut c) = (screen("Desk", &book), screen("Attic", &book));
    let (mut b, _) = joined(&mut a, &book);
    b.until("the question", |s| s.says(".yes-title") == "Let Desk use this computer?");
    joins_too(&mut b, &mut c, "Attic");
    assert_eq!(b.says(".yes-title"), "Let Desk use this computer?", "one after the other");

    // The one that waits behind it goes, and nothing moves for that.
    c.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    c.press("[id^=\"phone-\"] .entry");
    c.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    c.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    b.until("only one asks", |s| s.window.nova.see::<Devices>().lets.len() == 1);
    assert_eq!(b.says(".yes-title"), "Let Desk use this computer?");

    a.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    a.press("[id^=\"phone-\"] .entry");
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    b.until("nobody asks", |s| s.window.nova.see::<Devices>().lets.is_empty());
    b.run(600.0);
    assert!(b.all("#yes").is_empty(), "and the question went by itself: {}", b.text());
}

#[test]
fn a_yes_is_for_the_computer_that_was_asked_about_also_when_another_one_asks() {
    let book = MemoryLookup::new();
    let (mut a, mut c) = (screen("Desk", &book), screen("Attic", &book));
    let (mut b, _) = joined(&mut a, &book);
    b.until("the question", |s| s.says(".yes-title") == "Let Desk use this computer?");
    joins_too(&mut b, &mut c, "Attic");
    b.press("#yes");
    b.until("the tick", |s| s.says(".yes-done") == "Done");
    a.until("it may", |s| s.window.nova.desk.own_computers().len() == 2);
    assert_eq!(c.window.nova.desk.own_computers().len(), 1, "that yes was not for this one");
    b.until("the next question", |s| s.says(".yes-title") == "Let Attic use this computer?");
    b.press("#yes-no");
    b.run(600.0);
    assert!(b.window.nova.see::<Devices>().lets.is_empty(), "a no is an answer, too");
    assert_eq!(c.window.nova.desk.own_computers().len(), 1);
}

#[test]
fn only_the_computer_that_got_the_link_answers_for_it() {
    let one = |road: &str, sent| Let { road: road.into(), asks: 0, yes: None, sent };
    let mut s = Screen::new();
    s.window.nova.my::<Devices>().lets =
        vec![one("desk", Some(MINE + 1)), one("attic", Some(MINE + 2)), one("loft", None)];
    let left = |s: &Screen| s.window.nova.see::<Devices>().lets.iter().map(|it| it.road.clone()).collect::<Vec<_>>();
    let ok = || Ok(Got::Older { items: vec![], older: false });
    hear(&mut s.window.nova, "attic", MINE + 1, ok());
    hear(&mut s.window.nova, "loft", MINE + 2, ok());
    assert_eq!(left(&s), ["desk", "attic", "loft"], "the number of another one");
    hear(&mut s.window.nova, "attic", MINE + 2, ok());
    assert_eq!(left(&s), ["desk", "loft"]);
}
