//! Two windows, each with its own engine, that find each other on this computer only: no relay, no key store.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr};
use nova_host::{Limits, Options, PretendKeys};
use nova_model::{
    AgentInfo, Down, Get, Got, Host, HostId, Kind, No, NoCode, PROTOCOL, Profile, Row, StartId, Thing, ThingId, Up,
    Workspace, WorkspaceId,
};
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
    let device = identity.bind(builder, RelayMode::Disabled).await.unwrap().in_book(book);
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
            _ = nova_host::run_with_door(its, Some(device.managed(&path))).await;
        })
    });
}

/// Where another computer is added, from the page Connections.
pub fn another(s: &mut Screen) {
    if s.all("#join").is_empty() {
        s.home();
        s.press("#add-computer");
        s.run(300.0);
    }
}

fn connected(s: &mut Screen) {
    if s.all(".shop").is_empty() {
        s.press("#settings");
        s.press("#to-connections");
    }
    another(s);
}

/// A MacBook that this window sees without an engine: a session of it, which is in front then, a web page and a file, and who
/// can answer there.
pub fn macbook(s: &mut Screen, agents: Vec<AgentInfo>) -> [ThingId; 3] {
    let (space, its) = (WorkspaceId::new(), [(); 3].map(|()| ThingId::new()));
    let page = |url: &str| Kind::Page { url: url.into(), profile: Profile::Mine };
    let kinds = [Kind::Thread { pick: None }, page("https://example.org"), page("file:///shop/week.txt")];
    s.window.nova.act(|d| {
        d.link("mac");
        let (name, system) = ("MacBook".into(), "macos".into());
        let host = Host { id: HostId::new(), name, system, laptop: true, made: None, version: "1".into() };
        d.hear("mac", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        let now = d.now();
        let all = its.into_iter().zip(kinds).zip(["Cart", "Example", "week.txt"]);
        let all = all.map(|((id, kind), name)| Row::Thing(Thing::new(id, space, kind, name.into(), now)));
        let shop = Row::Workspace(Workspace::new(space, "Shop".into(), Some("/shop".into()), now));
        d.hear("mac", Down::Rows { rev: 1, rows: [shop].into_iter().chain(all).collect(), anew: true });
        d.go(nova_desk::View::Thing(its[0]));
    });
    s.run(100.0);
    for up in std::mem::take(&mut s.window.nova.asked) {
        let (id, got) = match up {
            // With the answer to the empty question behind it that list is whole, and the computer is there.
            Up::Get { id, get: Get::Older { count: 0, .. } } => {
                (id, Err(No { code: NoCode::Missing, words: String::new() }))
            }
            Up::Get { id, get: Get::Agents } if !agents.is_empty() => (id, Ok(Got::Agents(agents.clone()))),
            _ => continue,
        };
        s.window.nova.hear("mac", vec![Down::Got { id, got }]);
    }
    s.run(100.0);
    its
}

/// Nobody can answer on this computer, and somebody can on the MacBook: a new tab is there by itself.
pub fn only_the_macbook_answers() -> (Screen, [ThingId; 3]) {
    let mut s = screen_with("Desktop", &MemoryLookup::new(), |data| {
        std::fs::write(data.join("absent"), "").unwrap();
        crate::control::places_tests::agents(data, &[("codex", "Codex", Some(false))]);
    });
    let (name, label) = ("claude".to_owned(), "Claude Code".to_owned());
    let version = Some("1".to_owned());
    let its = macbook(&mut s, vec![AgentInfo { name, label, version, signed_in: Some(true), ..AgentInfo::default() }]);
    let new = s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let there = s.window.nova.desk.host_of(its[0].0);
    s.until("a new tab is there", |s| Some(s.window.nova.desk.host_for(new)) == there);
    (s, its)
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
    // Those before were used, or their time was over.
    if !s.all("#add-device").is_empty() {
        s.press("#add-device");
    }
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
    b.until("its row", |s| s.says(".shop-yours [id^=\"computer-\"]") == "Desk");
    assert!(
        b.told("#this-computer").contains("This computer"),
        "among several it has its name: {}",
        b.told("#this-computer")
    );
    a.home();
    a.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    assert!(a.all("#device-digits").is_empty(), "the digits are gone once they are used");
    a.until("no offer any more", |s| s.all("#no-phone").is_empty());

    b.until("where each session is", |b| b.says(".session .far") == "Desk");

    // A short name that is given here holds there too, and none brings back its own.
    b.press("#yes-no");
    b.run(400.0);
    connected(&mut b);
    b.home();
    b.acts("[id^=\"computer-\"]");
    b.instead("Attic");
    b.key(Key::Enter, Modifiers::default());
    b.until("in the list", |b| b.says(".session .far") == "Attic");
    both(&mut a, &mut b, "there as well", "Attic");
    b.acts("[id^=\"computer-\"]");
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
    a.opens("[id^=\"phone-\"]");
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    assert!(a.window.nova.see::<Devices>().any(), "the first press only asks");
    assert_eq!(a.says("[data-does=\"remove\"]").trim(), "Confirm removal");
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    a.until("it is gone", |s| s.all("[id^=\"phone-\"]").is_empty());
    connected(&mut b);
    // Not "does not answer", as before: since the road brings the reason, it is not taken for one that is asleep.
    b.home();
    b.until("it says why", |s| {
        s.says(".shop-yours [id^=\"computer-\"]")
            .starts_with("DeskThe other computer refused the connection. Ask for a new code.")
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
        ("Let Desk use this computer?".into(), "It gets full access to this computer".into())
    );
    // It comes by itself, so an Enter that was meant for something else is no yes and no no.
    b.key(Key::Enter, Modifiers::default());
    b.run(600.0);
    assert_eq!(b.says(".yes-title"), "Let Desk use this computer?");
    b.shots("asks-computer", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    assert_eq!(a.window.nova.desk.own_computers().len(), 1, "nothing before that press");
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    a.until("the second one, without a press here", |s| s.window.nova.desk.own_computers().len() == 2);
    a.home();
    a.until("its name", |s| s.each(".shop-yours [id^=\"computer-\"]").iter().any(|it| it == "Laptop"));
    assert!(a.all("[id^=\"phone-\"]").is_empty(), "it is a computer now, and not one more device");

    b.say("say Written on the laptop");
    b.window.ui.set_viewport(1200.0, 700.0, 1.0);
    b.run(64.0);
    b.opens("[id^=\"computer-\"]");
    b.run(300.0);
    let (whole, button) = (b.rect(b.one(".shop")), b.rect(b.one("[data-does=\"remove\"]")));
    assert!(
        button[1] + button[3] <= whole[1] + whole[3],
        "what one can do with it is in sight: {button:?} in {whole:?}"
    );
    b.press("[id^=\"open-computer-\"] [data-does=\"remove\"]");
    b.press("[id^=\"open-computer-\"] [data-does=\"remove\"]");
    b.until("it is gone here", |s| s.window.nova.desk.own_computers().len() == 1);
    a.until("and says so there", |s| {
        s.each(".shop-yours [id^=\"computer-\"]")
            .iter()
            .any(|it| it.contains("The other computer refused the connection. Ask for a new code."))
    });
    a.opens("[id^=\"computer-\"]");
    a.press("[id^=\"open-computer-\"] [data-does=\"remove\"]");
    a.press("[id^=\"open-computer-\"] [data-does=\"remove\"]");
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
    b.leaves();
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
    b.leaves();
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
    b.until("a word when there is none", |s| s.text().contains("This folder doesn't exist."));
    b.window.ui.set_input_value(path, &there.join("Work").to_string_lossy());
    enter(&mut b);
    b.until("what is in it", |s| s.says(".elsewhere-one") == "shop");
    b.press(".elsewhere-one");
    b.shots("elsewhere", &[(900.0, 800.0), (1440.0, 800.0)], 400.0);
    b.until("one goes on into it", |s| s.says("#elsewhere-take") == "Use shop");
    b.press("#elsewhere-take");
    b.run(64.0);
    let paper = b.window.nova.desk.paper(thing);
    assert_eq!((paper.project, paper.computer), (Some("shop"), Some("Desk")));
    let shell = Some(if cfg!(windows) { "cmd" } else { "/bin/sh" }.into());
    b.window.nova.act(|d| d.start(thing, nova_model::Kind::Terminal { shell }, "Shop"));
    b.until("the terminal says where it is", |s| s.says(".pane-head h2").ends_with("/Work/shop on Desk"));

    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(300.0);
    assert_eq!(b.says(".foot-away"), "Desk is offline. Messages will be sent when it's back online");
}

/// A word for a folder stands in the box of a new session, under that of a tab for a page, and at the foot of one that has
/// begun. The folders of the other computer hang at the one that was pressed, and what one takes there counts.
#[test]
fn the_folders_of_the_other_computer_open_at_each_word_for_a_folder() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let there = tempfile::tempdir().unwrap();
    let there = nova_model::files::real(there.path()).unwrap();
    std::fs::create_dir(there.join("shop")).unwrap();
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.0);
    b.leaves();
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let at = b.window.nova.desk.own_computers().iter().find(|(_, it)| it.road == Some(&*road)).unwrap().0;
    let goes_there = |b: &mut Screen| {
        let thing = b.window.nova.desk.front().thing().unwrap();
        b.window.nova.act(|d| d.choose_computer(thing, at));
        b.run(200.0);
        thing
    };
    let opens = |b: &mut Screen, word: &str| {
        b.press(word);
        b.run(300.0);
        b.press(".folders-system .folder-one");
        b.until("its folders", |s| !s.all("#elsewhere-take").is_empty());
        b.run(400.0);
        let (sheet, node) = (b.one(".sheet:not(.bye)"), b.one(word));
        let (sheet, at) = (b.rect(sheet), b.rect(node));
        let beside = sheet[0] <= at[0] + at[2] && at[0] <= sheet[0] + sheet[2];
        let gap = (at[1] - sheet[1] - sheet[3]).max(sheet[1] - at[1] - at[3]);
        assert!(beside && (0.0..=12.0).contains(&gap), "{word} at {at:?}, and the sheet at {sheet:?}");
    };
    b.press("#new-page");
    goes_there(&mut b);
    opens(&mut b, "#new-project");
    b.key(Key::Escape, Modifiers::default());
    b.run(400.0);
    b.press("#new-tab");
    b.run(200.0);
    let thing = goes_there(&mut b);
    b.until("who can answer there", |s| s.all(".agents-come").is_empty());
    opens(&mut b, &format!("#project-{thing}"));
    b.key(Key::Escape, Modifiers::default());
    b.run(400.0);
    b.types("say Hello from there");
    enter(&mut b);
    b.until("an answer", |s| s.says(".answer").contains("Hello from there"));
    opens(&mut b, &format!("#says-folder-{thing}"));
    let path = b.one("#elsewhere-path");
    b.window.ui.focus(path);
    b.window.ui.set_input_value(path, &there.join("shop").to_string_lossy());
    enter(&mut b);
    b.until("one goes on into it", |s| s.says("#elsewhere-take") == "Use shop");
    b.press("#elsewhere-take");
    b.until("it works there", |s| s.says(&format!("#says-folder-{thing}")) == "shop");
}

#[test]
fn the_digits_go_with_the_list_with_cancel_and_with_their_time() {
    let mut s = screen("Desk", &MemoryLookup::new());
    let gone =
        |s: &Screen| matches!(s.window.nova.see::<Devices>().step, Step::No) && s.all("#device-digits").is_empty();
    let (_, digits) = shown(&mut s);
    assert_eq!(s.says("#device-digits"), digits);
    s.press("#shop-shut");
    assert!(gone(&s), "whoever closes it leaves the digits");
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
    s.press("#shop-shut");
    s.run(64.0);
    assert!(gone(&s), "whoever closes it leaves the digits");
    s.leaves();
    s.press("#connections");
    s.run(64.0);
    assert!(gone(&s), "and they do not come back");
    shown(&mut s);
    let until = s.window.nova.clock + DEVICE_CODE.as_secs_f64();
    s.jump(599.0);
    assert_eq!(s.all("#device-digits").len(), 1, "one second is left");
    s.jump(until - s.window.nova.clock + 0.1);
    s.run(64.0);
    assert!(gone(&s), "their time is over");
    assert!(s.says(".device-trouble").contains("This code has expired"));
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

/// "Add a computer" stands at the left with the computers and shows the link and the digits at once. The link and the digits
/// do the rest, and the one that showed them says who came, where they stood: it was back at the beginning as if nothing had
/// been done.
#[test]
fn add_a_computer_shows_the_link_and_the_digits_at_once_and_says_who_came() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    a.press("#connections");
    let (head, at) = (a.rect(a.one("#this-computer")), a.rect(a.one("#add-computer")));
    assert!(
        at[1] >= head[1] + head[3] && at[1] < head[1] + 2.0 * head[3],
        "right under the computers: {head:?} {at:?}"
    );
    a.press("#add-computer");
    a.until("the digits", |s| !s.all("#device-digits").is_empty());
    a.run(64.0);
    // Who wants to paste a link here, sent from the other one, still has it.
    assert_eq!(a.clipboard(), None, "nothing is copied before somebody asks for it");
    let place = a.rect(a.one("#device-digits"));
    a.press("#device-link");
    let link = a.clipboard().expect("the link is copied");
    let digits = a.says("#device-digits");
    b.press("#connections");
    b.press("#add-computer");
    b.press("#join");
    b.does(InputEvent::Paste(link));
    b.run(64.0);
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-digits")), "a whole link leads to the digits");
    b.types(&digits[..5]);
    b.run(64.0);
    assert!(matches!(b.window.nova.see::<Devices>().step, Step::Join { busy: false }), "five are not enough");
    b.types(&digits[5..]);
    b.until("the other computer", |s| s.window.nova.roads().len() == 2);
    a.until("that it worked", |s| !s.all(".device-came").is_empty());
    assert!(a.all("#device-digits").is_empty() && a.all("#join").is_empty(), "nothing is offered again");
    assert_eq!(a.says(".device-came"), "Another computer is connected", "it did not say its name yet");
    b.until("the question", |s| !s.all("#yes").is_empty());
    b.press("#yes");
    let end = Instant::now() + Duration::from_secs(20);
    while a.says(".device-came") != "Laptop is connected" {
        assert!(Instant::now() < end, "{}", a.says(".shop"));
        [&mut a, &mut b].map(|it| it.run(16.0));
        std::thread::sleep(Duration::from_millis(5));
    }
    let says = a.rect(a.one(".device-came"));
    assert!(says[1] < place[1] + place[3], "where the digits stood: {says:?} {place:?}");
    // Whoever has a third one goes on from there.
    a.press("#add-device");
    a.until("new digits", |s| !s.all("#device-digits").is_empty());
}

/// 110 letters had to get from one computer to the other, by a mail to oneself. Four words are read from one screen and typed
/// at the other. They stand in no clipboard, no title and no notice.
#[test]
fn four_words_and_six_digits_are_all_that_one_carries_over() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    a.press("#connections");
    a.press("#add-computer");
    a.until("the words", |s| !s.all("#device-words").is_empty());
    a.run(64.0);
    let (words, digits) = (a.says("#device-words"), a.says("#device-digits"));
    let all: Vec<_> = words.split(' ').collect();
    assert_eq!(all.len(), 4, "{words}");
    assert!(a.rect(a.one("#device-words"))[1] < a.rect(a.one("#device-digits"))[1]);
    assert_eq!((a.says("#device-link"), a.clipboard(), a.window.nova.note()), ("Copy the link".into(), None, None));
    assert!(!a.says(".shop").contains("nova://"), "{}", a.says(".shop"));

    b.press("#connections");
    b.press("#add-computer");
    b.press("#join");
    let (field, six) = (b.one("#join-link"), b.one("#join-digits"));
    // One that is not among them is named as soon as it is whole.
    b.types("mapel");
    b.run(64.0);
    assert!(b.all(".device-trouble").is_empty(), "it is still being typed");
    b.types(" ");
    b.run(64.0);
    assert_eq!(b.says(".device-trouble"), "\"mapel\" is none of these words");
    (0..6).for_each(|_| b.backspace());
    b.run(64.0);
    assert!(b.all(".device-trouble").is_empty());
    b.types(&all[..3].join(" "));
    b.types(" ");
    b.run(64.0);
    assert!(b.all(".device-trouble").is_empty() && b.window.ui.focused() == Some(field));
    let last = all[3];
    b.types(&last[..last.len() - 1]);
    b.run(64.0);
    assert_eq!(b.window.ui.focused(), Some(field), "the last one is not whole");
    b.types(&last[last.len() - 1..]);
    b.run(64.0);
    assert_eq!(b.window.ui.focused(), Some(six), "four words lead to the digits");
    b.types(&digits);
    b.until("the other computer", |s| s.window.nova.roads().len() == 2);
    a.until("that it worked", |s| !s.all(".device-came").is_empty());
    assert!(a.all("#device-words").is_empty() && a.all("#device-link").is_empty());
}

/// They are typed wrong, or nobody shows them any more. Then the words are what one looks at again, and not the digits.
#[test]
fn words_that_lead_nowhere_are_typed_again() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    connected(&mut a);
    a.until("the words", |s| !s.all("#device-words").is_empty());
    let (words, digits) = (a.says("#device-words"), a.says("#device-digits"));
    a.press("#shop-shut");
    a.run(300.0);
    connected(&mut b);
    b.press("#join");
    b.types("abandon ability able abandon");
    enter(&mut b);
    b.types("123456");
    enter(&mut b);
    b.run(64.0);
    assert_eq!(b.says(".device-trouble"), "One of these words is another one");
    b.press("#device-cancel");
    joins_with(&mut b, &words, &digits);
    b.until("a no", |s| s.says(".device-trouble") == "No computer is showing these words right now");
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-link")));
}

/// Without a relay, or with an engine from before, there are no words. Then the link stands there as it did.
#[test]
fn where_there_are_no_words_the_link_stands_in_their_place() {
    let mut a = screen("Desk", &MemoryLookup::new());
    let (link, digits) = shown(&mut a);
    a.until("the words", |s| !s.all("#device-words").is_empty());
    if let Step::Offer { words, .. } = &mut a.window.nova.my::<Devices>().step {
        *words = Lead::No;
    }
    a.run(64.0);
    assert!(a.says("#device-link").contains(&link) && a.all("#device-words").is_empty());
    assert_eq!(a.says("#device-digits"), digits);
}

/// What to do there is the head of it, and nothing explains the buttons.
#[test]
fn a_device_is_added_without_a_line_that_explains() {
    let mut s = screen("Desk", &MemoryLookup::new());
    connected(&mut s);
    step(&mut s.window.nova, Step::Sample);
    s.run(200.0);
    let head = "On the other computer, go to Connections, Add a computer, I have a code";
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
    s.press("#shop-shut");
    looked(&mut s.window.nova, Err(io::Error::new(io::ErrorKind::ResourceBusy, "Press Show a new link.")));
    s.run(300.0);
    // It is told first: with the link the system asks for the key, and nobody would know why.
    s.press("#add-computer");
    s.run(300.0);
    assert!(s.says(".device-trouble") == "Press Show a new link." && s.all("#device-digits").is_empty());
    shown(&mut s);
    assert!(s.all(".device-trouble").is_empty(), "it was pressed");
}

#[test]
fn words_that_are_no_link_are_sent_to_nobody() {
    let mut s = screen("Desk", &MemoryLookup::new());
    joins_with(&mut s, "https://example.com", "123456");
    assert_eq!(s.says(".device-trouble"), "Enter the words or link and the six-digit code");
    assert!(matches!(s.window.nova.see::<Devices>().step, Step::Join { busy: false }));
    let (says, link) = (s.one(".device-trouble"), s.one("#join-link"));
    assert!(s.rect(says)[1] < s.rect(link)[1], "in sight, over the fields that it is about");
    s.key(Key::Escape, Modifiers::default());
    s.run(64.0);
    assert!(s.all("#join-link").is_empty() && s.all(".device-trouble").is_empty());
}

/// What is wrong stands there in words: other digits help with the one, and only a new link with the other.
#[test]
fn whoever_joins_reads_whether_it_was_the_digits_or_the_link() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
    let (link, digits) = shown(&mut a);
    let first = if digits.starts_with('9') { "0" } else { "9" };
    joins_with(&mut b, &link, &[first, &digits[1..]].concat());
    b.until("why it was no", |s| !s.all(".device-trouble").is_empty());
    assert_eq!(b.says(".device-trouble"), "Wrong code");
    b.shots("devices-wrong-digits", &[(420.0, 800.0), (1440.0, 800.0)], 400.0);
    // The one who showed them takes them back.
    a.press("#shop-shut");
    a.until("no digits", |s| s.all("#device-digits").is_empty());
    a.run(400.0);
    b.types(&digits);
    b.until("why it was no this time", |s| s.says(".device-trouble").contains("link"));
    assert_eq!(b.says(".device-trouble"), "This link has expired. Ask for a new one");
    b.shots("devices-spent-link", &[(420.0, 800.0), (1440.0, 800.0)], 400.0);
}

/// Three minutes are long before a button that does nothing. So why nobody comes is said early, and it goes on behind that.
#[test]
fn whoever_joins_reads_early_that_nobody_answers_and_is_let_in_when_somebody_does() {
    let book = MemoryLookup::new();
    let ((mut a, engine), mut b) = (screen_and_engine("Desk", &book, |_| ()), screen("Laptop", &book));
    let (link, digits) = shown(&mut a);
    let who = Identity::open(engine.own.clone()).unwrap().id();
    let there = book.get_endpoint_info(who).unwrap();
    // Somebody is at this address, and never says a word.
    let mute = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    book.set_endpoint_info(EndpointAddr::new(who).with_ip_addr(mute.local_addr().unwrap()));
    let began = Instant::now();
    joins_with(&mut b, &link, &digits);
    b.until("why nobody comes", |s| !s.all(".device-trouble").is_empty());
    let took = began.elapsed().as_secs_f32();
    assert!((14.0..19.0).contains(&took), "it was said after {took} s");
    assert_eq!(b.says(".device-trouble"), "The other computer isn't responding");
    assert_eq!(b.says("#device-connect"), "Connecting", "it goes on");
    b.shots("devices-nobody-answers", &[(420.0, 800.0), (1440.0, 800.0)], 400.0);
    book.set_endpoint_info(there);
    b.until("it is let in", |s| s.all("#join-link").is_empty());
    b.until("both see each other", |s| s.window.nova.desk.own_computers().len() == 2);
    assert!(b.all(".device-trouble").is_empty());
}

/// Then it is not the other one that has to be looked at.
#[test]
fn whoever_joins_without_any_internet_reads_that() {
    let book = MemoryLookup::new();
    let ((mut a, engine), mut b) = (screen_and_engine("Desk", &book, |_| ()), screen("Laptop", &book));
    let (link, digits) = shown(&mut a);
    let mute = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let who = Identity::open(engine.own.clone()).unwrap().id();
    book.set_endpoint_info(EndpointAddr::new(who).with_ip_addr(mute.local_addr().unwrap()));
    joins_with(&mut b, &link, &digits);
    b.until("that the engine was asked", |s| s.window.nova.see::<Devices>().online.is_some());
    b.run(400.0);
    // Here no engine has a relay, so none can know. This is what one without any internet says.
    let id = b.window.nova.see::<Devices>().online.unwrap().0;
    hear(&mut b.window.nova, HERE, id, Ok(Got::Online(false)));
    b.until("why nobody comes", |s| !s.all(".device-trouble").is_empty());
    assert_eq!(b.says(".device-trouble"), "This computer is offline");
    assert_eq!(b.says("#device-connect"), "Connecting", "it goes on");
}

/// What was said of an earlier try is not said of the next one, and nobody hears of one that was given up.
#[test]
fn whoever_gives_up_hears_nothing_more_of_it() {
    let book = MemoryLookup::new();
    let ((mut a, engine), mut b) = (screen_and_engine("Desk", &book, |_| ()), screen("Laptop", &book));
    let (link, digits) = shown(&mut a);
    let mute = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let who = Identity::open(engine.own.clone()).unwrap().id();
    book.set_endpoint_info(EndpointAddr::new(who).with_ip_addr(mute.local_addr().unwrap()));
    joins_with(&mut b, &link, &digits);
    let began = Instant::now();
    b.press("#device-cancel");
    b.run(400.0);
    b.press("#join");
    b.until("seventeen seconds later", |s| {
        assert!(s.all(".device-trouble").is_empty());
        began.elapsed().as_secs() >= 17
    });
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
            n.my::<Devices>().trouble = Some("The other computer refused the connection. Ask for a new code.".into());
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
    c.home();
    c.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    c.opens("[id^=\"phone-\"]");
    c.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    c.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    b.until("only one asks", |s| s.window.nova.see::<Devices>().lets.len() == 1);
    assert_eq!(b.says(".yes-title"), "Let Desk use this computer?");

    a.home();
    a.until("who came", |s| !s.all("[id^=\"phone-\"]").is_empty());
    a.opens("[id^=\"phone-\"]");
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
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

/// Two real engines and two windows. Four of six parts are there when it is stopped and its computer goes away. In the
/// window of the other one a press goes on with it, with two parts more, and no answer comes twice.
#[test]
fn a_helper_that_was_stopped_goes_on_at_the_other_computer() {
    let book = MemoryLookup::new();
    let (mut a, desk) = screen_and_engine("Desk", &book, |_| ());
    let (mut b, _) = joined(&mut a, &book);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    b.leaves();
    b.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let six = "say One costs 1 euro\\nplan +One, Two, Three, Four, Five, Six\\nsay Two costs 2 euros\\nplan +One, +Two, \
               Three, Four, Five, Six\\nsay Three costs 3 euros\\nplan +One, +Two, +Three, Four, Five, Six\\nsay Four \
               costs 4 euros\\nplan +One, +Two, +Three, +Four, Five, Six\\nhold";
    b.say(&format!("tool start {{\"computer\": \"Desk\", \"name\": \"Prices\", \"words\": \"{six}\"}}"));
    let boss = b.window.nova.here().unwrap();
    let old = |s: &Screen| s.window.nova.desk.helpers_of(boss).first().and_then(|it| it.thing);
    b.until("it is there", |s| old(s).is_some());
    let first = old(&b).unwrap();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(first)));
    b.until("four are done", |s| s.window.nova.desk.thing(first).is_some_and(|it| it.relay.done == 4));
    b.run(400.0);
    assert!(b.all(".talk-relay").is_empty(), "while it works its own line says all");
    b.shots("relay-works", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);

    b.window.nova.act(|d| d.stop(first));
    b.until("it is stopped", |s| s.says(".talk-relay").contains("Stopped4 of 6 done, next: Five"));
    assert_eq!(b.each(".talk-relay button"), ["Continue here"], "at the Desk it goes on with a word in its box");
    b.in_all_looks("relay-stopped");
    desk.off();
    b.until("it is away", |s| s.says(".talk-relay").contains("Desk is offline4 of 6 done, next: Five"));
    b.window.ui.set_viewport(1440.0, 900.0, 1.0);
    b.run(400.0);
    assert_eq!(b.each(".talk-relay button"), ["Continue here"]);
    b.press(".talk-relay [data-does=\"elsewhere\"]");
    b.run(100.0);
    assert!(b.all(".pop:not(.closing) .mi").is_empty(), "there is nothing to choose");
    b.until("the next one is in front", |s| s.window.nova.here().is_some_and(|it| it != first && it != boss));
    let next = b.window.nova.here().unwrap();
    b.until("all six are there", |s| s.window.nova.desk.thing(next).is_some_and(|it| it.relay.done == 6 && !it.busy()));
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(first)));
    b.until("the first one leads there", |s| {
        s.says(".talk-relay").starts_with("Finished on LaptopPrices 2, 6 of 6 done")
    });
    assert!(b.all(".talk-settled").is_empty(), "one line says all");
    b.shots("relay-leads", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    b.press(".talk-relay [data-does=\"there\"]");
    b.run(300.0);
    assert_eq!(b.window.nova.here(), Some(next));

    // Its session has each part once.
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(boss)));
    // The list at the side has its last words before the talk does.
    let last = |s: &Screen| s.each(".row-answer").pop().unwrap_or_default();
    // The talk of the helper, in front until now, ends with these words too. Only its session says that it heard them.
    b.until("what came of it", |s| last(s).starts_with("Got: ") && last(s).contains("Now there is all: Five, Six"));
    b.run(1_000.0);
    b.shots("relay-session", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    // Before that it heard of the stop, with what was said last.
    let said = last(&b);
    assert_eq!(said.matches("costs 4 euros").count(), 1, "{said}");
    assert!(!said.contains("Five costs"), "{said}");
}

/// It wants a window of the computer on which it works. The other one says in one line that it waits for a yes there and has
/// no button that says one, only the way there: a press brings its session in front on that computer, where it is asked.
#[test]
fn a_yes_that_only_the_other_computer_can_give_is_led_to_and_not_given_here() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let (mut b, _) = joined(&mut a, &book);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    b.leaves();
    b.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let borrow = "tool borrow {\\\"window\\\": \\\"Invoices\\\", \\\"why\\\": \\\"The numbers are only there.\\\"}";
    b.say(&format!("tool start {{\"computer\": \"Desk\", \"name\": \"Clerk\", \"words\": \"{borrow}\"}}"));
    let boss = b.window.nova.here().unwrap();
    let helper = |s: &Screen| s.window.nova.desk.helpers_of(boss).first().and_then(|it| it.thing);
    b.until("it is there", |s| helper(s).is_some());
    let clerk = helper(&b).unwrap();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(clerk)));
    let waits = "Waiting for your approval on DeskLet this agent use the window \"Invoices\"?";
    b.until("one line says so", |s| s.says(".talk-relay").starts_with(waits));
    assert!(b.all(".question").is_empty(), "nothing here says yes");
    assert_eq!(b.each(".talk-relay button"), ["Open there"]);
    b.in_all_looks("yes-there");

    a.until("the session is known there", |s| s.window.nova.desk.thing(clerk).is_some());
    assert_ne!(a.window.nova.here(), Some(clerk));
    b.press(".talk-relay [data-does=\"shows\"]");
    for _ in 0..200 {
        a.run(16.0);
        b.run(16.0);
        if a.window.nova.here() == Some(clerk) && b.window.nova.note().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!((a.window.nova.here(), b.window.nova.note()), (Some(clerk), Some("Opened on Desk. Approve it there")));
    a.until("it is asked there", |s| s.each(".question .pill") == ["Share window", "Not now"]);
    a.in_all_looks("yes-here");
    // It is on its way into its place, and until then a press there meets the talk behind it.
    a.run(600.0);
    a.press(".question .pill:not(.main)");
    a.until("it is answered there", |s| s.all(".question").is_empty());
    // The answer leaves that window only with a later picture than the one that shows it: first it is on the disk.
    let on = |s: &Screen| s.all(".talk-relay").is_empty() && s.text().contains("Not now");
    for _ in 0..200 {
        a.run(16.0);
        b.run(16.0);
        if on(&b) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    b.until("it goes on by itself", on);
}

#[test]
fn setup_here_starts_on_the_paired_computer_and_keeps_the_local_draft() {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.);
    b.leaves();
    b.run(400.);
    let draft = b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.window.nova.act(|d| d.typed(draft, "Keep this here"));
    b.run(300.);
    connected(&mut b);
    b.run(400.);
    b.press("#shop-shut");
    b.adds("#setup-here");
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
            assert!(left >= 0.0 && (left - right).abs() <= 0.5, "{id} at {wide}: {left} and {right}");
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
    assert_eq!(b.says(".device-trouble"), "This link is incomplete. Copy it again");
    assert_eq!(b.window.ui.focused(), Some(b.one("#join-link")));

    // Pressed where it was made, it leaves the digits as they are.
    crate::setup::links(&mut a.window.nova, &[link.clone()]);
    a.run(64.0);
    assert_eq!(
        (a.says("#device-digits"), a.window.nova.note()),
        (digits.clone(), Some("Open this link on the other computer"))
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
    b.leaves();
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

/// One walk, with the same presses in each version of Nova: what a person sees when a helper on another computer is stopped,
/// that computer goes away and the work is to go on, when something there waits for a yes, and when they press on a step.
/// What a version does not have is not pressed, and the picture shows what stands there instead.
#[test]
fn pictures_of_a_helper_that_goes_on_elsewhere() {
    let looks = |s: &mut Screen, name: &str| {
        for look in ["night", "black"] {
            s.window.nova.act(|d| d.set("frame", look));
            s.shots(&format!("go-{name}-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 700.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(400.0);
    };
    let book = MemoryLookup::new();
    let (mut a, desk) = screen_and_engine("Desk", &book, |_| ());
    let (mut b, road) = joined(&mut a, &book);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    b.leaves();
    b.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let helper = |s: &Screen, of| s.window.nova.desk.helpers_of(of).first().and_then(|it| it.thing);

    // It waits for a window of the Desk.
    let borrow = "tool borrow {\\\"window\\\": \\\"Invoices\\\", \\\"why\\\": \\\"The numbers are only there.\\\"}";
    b.say(&format!("tool start {{\"computer\": \"Desk\", \"name\": \"Clerk\", \"words\": \"{borrow}\"}}"));
    let asks = b.window.nova.here().unwrap();
    b.until("it is there", |s| helper(s, asks).is_some());
    let clerk = helper(&b, asks).unwrap();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(clerk)));
    b.until("what it asks", |s| s.text().contains("Let this agent use the window \"Invoices\"?"));
    b.run(1_000.0);
    looks(&mut b, "yes");
    b.window.nova.act(|d| d.stop(clerk));
    b.run(1_000.0);

    // It has four of six parts.
    let six = "say One costs 1 euro\\nplan +One, Two, Three, Four, Five, Six\\nsay Two costs 2 euros\\nplan +One, +Two, \
               Three, Four, Five, Six\\nsay Three costs 3 euros\\nplan +One, +Two, +Three, Four, Five, Six\\nsay Four \
               costs 4 euros\\nplan +One, +Two, +Three, +Four, Five, Six\\nhold";
    b.press("#new-tab");
    b.run(400.0);
    b.say(&format!("tool start {{\"computer\": \"Desk\", \"name\": \"Prices\", \"words\": \"{six}\"}}"));
    let boss = b.window.nova.here().unwrap();
    b.until("it is there", |s| helper(s, boss).is_some());
    let first = helper(&b, boss).unwrap();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(first)));
    // Its task has these words, too. Here it is the helper who says them.
    b.until("four are done", |s| s.says(".answer").contains("Four costs 4 euros"));
    b.run(1_000.0);
    looks(&mut b, "works");
    b.window.nova.act(|d| d.stop(first));
    b.until("it is stopped", |s| s.text().contains("Stopped after"));
    // The window hears the Desk by itself, and the engine here a moment later. It knows then what is missing.
    b.until("how far it came", |s| s.says(".talk-relay").contains("4 of 6 done, next: Five"));
    b.run(1_000.0);
    looks(&mut b, "stopped");
    desk.off();
    b.until("the Desk is away", |s| s.text().contains("Desk is offline"));
    b.run(1_000.0);
    looks(&mut b, "away");
    if !b.all("[data-does=\"elsewhere\"]").is_empty() {
        b.press("[data-does=\"elsewhere\"]");
        b.until("the rest is done here", |s| {
            let next = s.window.nova.here().filter(|it| *it != first);
            next.and_then(|it| s.window.nova.desk.thing(it)).is_some_and(|it| !it.busy() && it.line.contains("Six"))
        });
        b.window.nova.act(|d| d.go(nova_desk::View::Thing(first)));
        b.run(1_000.0);
    }
    looks(&mut b, "after");
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(boss)));
    b.run(1_000.0);
    looks(&mut b, "session");
    drop(b);

    // Two steps on a computer that is there: a page with a sign-in, and a window that was lent there.
    _ = road;
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (space, talk, page) = ("2".repeat(8), "3".repeat(8), "4".repeat(8));
    let id = |it: &str| format!("{it}-0000-7000-8000-000000000000");
    let row = |it: &str, name: &str, kind: nova_model::Kind| {
        let [it, space] = [it, &space].map(|it| id(it).parse::<uuid::Uuid>().unwrap());
        let (it, space) = (nova_model::ThingId(it), nova_model::WorkspaceId(space));
        nova_model::Thing { rev: 1, ..nova_model::Thing::new(it, space, kind, name.into(), 1) }
    };
    let thread = row(&talk, "Review", nova_model::Kind::Thread { pick: None });
    let (talk, url) = (thread.id, "https://bank.example/".to_owned());
    let bank = row(&page, "Bank", nova_model::Kind::Page { url, profile: nova_model::Profile::Mine });
    let bank = nova_model::Thing { from: Some(talk), with: Some(talk), ..bank };
    let project = nova_model::Workspace::new(bank.workspace, "Shop".into(), None, 1);
    let rows = vec![
        nova_model::Row::Workspace(nova_model::Workspace { rev: 1, ..project }),
        nova_model::Row::Thing(thread),
        nova_model::Row::Thing(bank.clone()),
    ];
    let host = nova_model::Host {
        id: nova_model::HostId::new(),
        name: "Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let did = |name: &str, thing, leads: Option<String>| {
        nova_model::Body::Did(nova_model::tools::Did {
            what: nova_model::tools::What::Read,
            thing,
            name: name.into(),
            no: None,
            picture: None,
            sign_in: thing.map(|_| true),
            set: None,
            drew: None,
            said: None,
            sorted: None,
            leads,
            shown: false,
            url: None,
        })
    };
    let bodies = [
        did("Bank", Some(bank.id), None),
        did("Order form", None, Some(format!("window:{}", id("55555555")))),
        nova_model::Body::Words { text: "There it is.".into(), done: true },
        nova_model::Body::Ended(nova_model::Ended {
            why: nova_model::Why::Done,
            took: 34_000,
            ..nova_model::Ended::default()
        }),
    ];
    let (at, run) = (crate::nova::now() - 600_000, Some(nova_model::RunId::new()));
    let items = bodies.into_iter().zip(1..).map(|(body, n)| nova_model::Item {
        id: nova_model::ItemId::new(),
        thing: talk,
        n,
        rev: 5,
        at: at + n as i64,
        run,
        stands: None,
        body,
    });
    let items: Vec<_> = items.collect();
    s.window.nova.act(|d| {
        let (start, nova) = (nova_model::StartId::new(), nova_model::ThingId::new());
        d.link("other");
        d.hear("other", nova_model::Down::Welcome { protocol: nova_model::PROTOCOL, host, start, nova });
        d.hear("other", nova_model::Down::Rows { rev: 1, rows, anew: true });
        for id in 1..99 {
            let no = nova_model::No { code: nova_model::NoCode::Missing, words: String::new() };
            d.hear("other", nova_model::Down::Got { id, got: Err(no) });
        }
        d.go(nova_desk::View::Thing(talk));
    });
    s.run(48.0);
    s.window.nova.act(|d| {
        d.hear("other", nova_model::Down::Items { thing: talk, rev: 5, items, older: Some(false), anew: true });
        d.stand(talk, u64::MAX);
    });
    s.run(400.0);
    s.press(".took");
    s.run(400.0);
    for all in [".told-chapter[aria-expanded=\"false\"]", ".told-quiet"] {
        if let Some(it) = s.all(all).first().copied() {
            s.press_with(it, stencil_ui::PointerButton::Primary);
            s.run(400.0);
        }
    }
    for (step, name) in [("Bank", "page"), ("Order form", "window")] {
        let lines = s.all(":is(.work-line, .told-does)");
        let line = lines.into_iter().find(|it| s.window.ui.text_content(*it).contains(step));
        s.window.nova.asked.clear();
        s.press_with(line.unwrap_or_else(|| panic!("no {step} in {}", s.text())), stencil_ui::PointerButton::Primary);
        s.run(100.0);
        // Studio did it, where it was asked.
        let asked = s.window.nova.asked.iter().filter_map(|it| {
            let it = serde_json::to_value(it).unwrap();
            it["get"]["get"]["show"].is_object().then(|| it["get"]["id"].clone())
        });
        if let Some(id) = asked.last() {
            let got = serde_json::json!({"got": {"id": id, "got": {"Ok": {"shown": null}}}});
            s.window.nova.hear("other", vec![serde_json::from_value(got).unwrap()]);
        }
        s.run(300.0);
        for look in ["night", "black"] {
            s.window.nova.act(|d| d.set("frame", look));
            s.shots(&format!("go-step-{name}-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 200.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(400.0);
    }
}

/// Another window took it away while this one was shut, so what this one kept of it is of a computer that lets nobody in. What it
/// began here waits for it no more.
#[test]
fn a_computer_that_was_taken_away_in_another_window_is_waited_for_no_more() {
    let mut s = Screen::new();
    let [gone, mine] = [1, 2].map(|n| iroh::SecretKey::from_bytes(&[n; 32]).public());
    let bye = |words: &str| nova_model::Down::Bye { words: words.into() };
    s.window.nova.act(|d| {
        for road in [gone, mine] {
            d.link(&road.to_string());
            d.hear(&road.to_string(), bye(nova_model::AWAY));
        }
    });
    let peer = Peer { id: mine, outgoing: true, incoming: true };
    super::heard(&mut s.window.nova, vec![peer]);
    let words = |id: EndpointId| s.window.nova.desk.computer_at(&id.to_string()).map(|it| it.words);
    assert_eq!(words(gone).as_deref(), Some(nova_model::NO_ENTRY));
    assert_ne!(words(mine).as_deref(), Some(nova_model::NO_ENTRY));
    assert!(s.window.nova.desk.computer_at(HERE).is_some_and(|it| it.words != nova_model::NO_ENTRY));
}
