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

async fn device(book: &MemoryLookup, own: Arc<Memory>) -> Device {
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let identity = Identity::open(own).unwrap();
    let device = identity.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

/// A window whose engine has a device of its own. Both end with the test.
pub fn screen(name: &str, book: &MemoryLookup) -> Screen {
    screen_with(name, book, |_| ())
}

pub fn screen_with(name: &str, book: &MemoryLookup, before: impl FnOnce(&std::path::Path)) -> Screen {
    screen_and_engine(name, book, before).0
}

/// The same, and with it the engine, which one can turn off and on again.
pub fn screen_and_engine(name: &str, book: &MemoryLookup, before: impl FnOnce(&std::path::Path)) -> (Screen, TurnsOff) {
    let data = tempfile::tempdir().unwrap();
    before(data.path());
    let engine = TurnsOff { path: data.path().into(), name: name.into(), book: book.clone(), own: Arc::default() };
    engine.on();
    (Screen::on(data), engine)
}

fn engine(data: &TempDir, name: &str, book: &MemoryLookup) {
    TurnsOff { path: data.path().into(), name: name.into(), book: book.clone(), own: Arc::default() }.on();
}

/// The engine of one computer. It keeps who it is, as a real one does in its key store.
pub struct TurnsOff {
    path: std::path::PathBuf,
    name: String,
    book: MemoryLookup,
    own: Arc<Memory>,
}

impl TurnsOff {
    /// As `nova stop` does it, whatever runs there.
    pub fn off(&self) {
        use nova_link::Road;
        Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let stream = nova_link::Local::of(&self.path).unwrap().dial().await.unwrap();
            let (mut ear, line, send) = nova_link::open(stream);
            let it = nova_model::MakeRoom { program: String::new(), now: true, idle: false, stops: true };
            line.send(nova_link::Out::words(&it).unwrap());
            tokio::select! {
                said = ear.next::<nova_model::Stays>() => assert_eq!(said.unwrap(), nova_model::Stays::Leaves),
                _ = send => panic!("the line ended before the engine said anything"),
            }
        });
    }

    pub fn on(&self) {
        runs(self.path.clone(), self.name.clone(), self.book.clone(), self.own.clone());
    }
}

fn runs(path: std::path::PathBuf, name: String, book: MemoryLookup, own: Arc<Memory>) {
    std::thread::spawn(move || {
        Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
            let device = device(&book, own).await;
            let agents = nova_host::pretend_agents(&path);
            let mut words = ["--exact", "--ignored", "tests::the_tools_of_an_agent", "mcp"].map(String::from).to_vec();
            words.push(path.display().to_string());
            let options = || Options {
                folder: path.clone(),
                name: name.clone(),
                limits: Limits::default(),
                agents: agents.clone(),
                tools: Some((std::env::current_exe().unwrap(), words.clone())),
                outside: vec![],
                keys: Some(Arc::new(PretendKeys { folder: path.clone(), all: Mutex::default() })),
            };
            let mut its = options();
            // It looks at a GitHub only where a test puts one: `gh.json`, or one that its installer will bring.
            if ["gh.json", "makers/gh.new"].iter().any(|it| path.join(it).is_file()) {
                let mut all = options();
                nova_host::pretends(&mut all, false);
                its.outside = all.outside;
            }
            nova_host::run_with_door(its, Some(device.managed(&path))).await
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
    // With two the box says which one it is, and in a narrow pane its sign does.
    let computer = |b: &mut Screen, wide: f32| {
        b.window.ui.set_viewport(wide, 900.0, 1.0);
        b.run(300.0);
        let (button, name) = (b.one(".box .word-computer"), b.one(".box .word-computer .fades"));
        assert_eq!(b.window.ui.attr(button, "title").unwrap().text().unwrap(), "Desk");
        (b.rect(button)[2] > 0.0, b.rect(name)[2] > 0.0)
    };
    assert_eq!([600.0, 1440.0].map(|wide| computer(&mut b, wide)), [(true, false), (true, true)]);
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
    assert_eq!((paper.project, paper.computer), (Some("shop"), Some("Desk")));
    let shell = Some(if cfg!(windows) { "cmd" } else { "/bin/sh" }.into());
    b.window.nova.act(|d| d.start(thing, nova_model::Kind::Terminal { shell }, "Shop"));
    b.until("the terminal says where it is", |s| s.says(".pane-head h2").ends_with("/Work/shop on Desk"));

    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(300.0);
    assert_eq!(b.says(".foot-away .gone"), "Desk");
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

#[test]
fn setup_here_starts_on_the_paired_computer_and_keeps_the_local_draft() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.);
    b.press("#settings-close");
    b.run(400.);
    let draft = b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.window.nova.act(|d| d.typed(draft, "Keep this here"));
    b.run(300.);
    connected(&mut b);
    b.run(400.);
    b.press("#setup-here");
    b.run(300.);
    assert!(b.says("#set-session-0").contains("New session on Desk"));
    b.press("#set-session-0");
    b.run(400.);
    let desk = &b.window.nova.desk;
    assert_eq!(desk.over(), nova_desk::Over::Nothing);
    assert_eq!(desk.paper(draft).text, "Keep this here");
    let new = desk.front().thing().unwrap();
    assert_ne!(new, draft);
    assert_eq!(desk.computer_for(new).unwrap().road, Some(road.as_str()));
    b.say("say Done on the desk");
    b.until("the answer", |s| s.says(".answer").contains("Done on the desk"));
    let session = b.window.nova.here().unwrap();
    a.until("the session ran there", |s| s.window.nova.desk.thing(session).is_some());
}

/// Both fields began well inside their card and ended at its very edge.
#[test]
fn the_fields_for_a_link_have_the_same_margin_on_both_sides() {
    let mut s = Screen::new();
    connected(&mut s);
    for (wide, high) in [(480.0, 700.0), (860.0, 700.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        super::join(&mut s.window.nova);
        s.until("the fields", |s| !s.all("#join-link").is_empty());
        s.run(400.0);
        let card = s.rect(s.window.ui.query_all(".connect").unwrap()[0]);
        for id in ["#join-link", "#join-digits"] {
            let it = s.rect(s.one(id));
            let [left, right] = [it[0] - card[0], card[0] + card[2] - it[0] - it[2]];
            assert!(left > 0.0 && (left - right).abs() <= 0.5, "{id} at {wide}: {left} and {right}");
        }
    }
}

/// It comes from anywhere, so it only fills in what one would paste. The digits and the yes stay with the person.
#[test]
fn a_pressed_link_opens_the_sheet_with_it_and_sends_nothing_before_the_sixth_digit() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    let (link, digits) = shown(&mut a);
    // In another program, as the system hands it on.
    crate::setup::links(&mut b.window.nova, &[link.clone()]);
    b.until("the sheet", |s| !s.all("#join-digits").is_empty());
    b.run(300.0);
    let value = |s: &Screen, id: &str| s.window.ui.input_value(s.one(id)).to_owned();
    assert_eq!((value(&b, "#join-link"), value(&b, "#join-digits")), (link.clone(), String::new()));
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-digits")));
    b.types(&digits[..5]);
    b.run(300.0);
    assert!(matches!(b.window.nova.see::<Devices>().step, Step::Join { busy: false }), "five are not enough");
    assert_eq!((b.window.nova.roads().len(), a.window.nova.see::<Devices>().any()), (1, false));

    // Pressed in a talk, it is the same, and what was typed for another link is gone.
    let thing = b.window.nova.desk.front().thing().unwrap_or_default();
    crate::talk::follow(&mut b.window.nova, thing, &super::tests::link());
    b.run(64.0);
    assert_eq!((value(&b, "#join-link"), value(&b, "#join-digits")), (super::tests::link(), String::new()));
    crate::setup::links(&mut b.window.nova, &["nova://join/#5d5d".into()]);
    b.run(64.0);
    assert_eq!(b.says(".device-trouble"), "This link is not whole. Copy it once more");
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-link")));

    // Pressed where it was made, it leaves the digits as they are.
    crate::setup::links(&mut a.window.nova, &[link.clone()]);
    a.run(64.0);
    assert_eq!(
        (a.says("#device-digits"), a.window.nova.note()),
        (digits.clone(), Some("This link is for the other computer"))
    );

    crate::setup::links(&mut b.window.nova, &[link]);
    b.run(64.0);
    b.types(&digits);
    b.until("the other computer", |s| s.window.nova.roads().len() == 2);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
}

/// Two talks of a real other computer, and a press in each on a file that lies only there, one right after the other. The first
/// press was forgotten with the second.
#[test]
fn files_that_two_talks_there_name_each_come_beside_their_own() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let mut talks = vec![];
    for it in ["One", "Two"] {
        if !talks.is_empty() {
            a.press("#new-tab");
        }
        a.say(&format!("say {it}"));
        a.until("its answer", |s| s.says(".pane.on .answer").contains(it));
        talks.push(a.window.nova.here().unwrap());
    }
    let there = tempfile::tempdir().unwrap();
    let lies = nova_model::files::real(there.path()).unwrap();
    // More than one piece goes over the line.
    let notes = format!("# Notes\n\nMilk first.\n\n{}", "One more line of the notes.\n\n".repeat(20_000));
    std::fs::write(lies.join("notes.md"), notes).unwrap();
    std::fs::write(lies.join("table.md"), "# Table\n\nTea second.\n").unwrap();

    let (mut b, _) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.press("#settings-close");
    b.until("both talks", |s| talks.iter().all(|it| s.window.nova.desk.thing(*it).is_some()));
    for (talk, file) in talks.iter().zip(["notes.md", "table.md"]) {
        b.window.nova.act(|d| d.go(nova_desk::View::Thing(*talk)));
        let path = lies.join(file).to_string_lossy().replace('\\', "/");
        assert!(crate::files::open(&mut b.window.nova, *talk, &path, false));
    }
    b.until("the file of the talk in front", |s| s.says(".file-room").contains("Tea second."));
    assert!(b.says(".file-line").contains("on Desk"), "{}", b.says(".file-line"));
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talks[0])));
    b.until("the file of the other one", |s| s.says(".file-room").contains("Milk first."));
    for (talk, file) in talks.iter().zip(["notes.md", "table.md"]) {
        b.window.nova.act(|d| d.go(nova_desk::View::Thing(*talk)));
        let d = &b.window.nova.desk;
        let beside: Vec<_> = d
            .tab()
            .unwrap()
            .panes()
            .iter()
            .filter_map(|it| d.thing(it.view.thing()?)?.kind.file())
            .filter_map(|it| Some(it.rsplit('/').next()?.to_owned()))
            .collect();
        assert_eq!(beside, [file]);
    }
}
