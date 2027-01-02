//! One press brings the others along. The other computers are made up: they answer what a test has them say, and nothing is
//! fetched or changed anywhere.

use std::collections::HashMap;
use std::io;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use nova_link::{Ear, Follows, Later, Line as Wire, Out, Road, Stands, Stream, follow};
use nova_model::{Down, Get, Got, Host, HostId, HowFar, HowNew, Newest, PROTOCOL, StartId, ThingId, Up};
use nova_road::Control;
use nova_setup::Version;
use stencil_ui::{Key, Modifiers, ScrollBlock};

use super::both::{Behind, FILE, PRESSED, both, tells, will_do};
use super::engine::Runs;
use super::place::tests::here_for_a_test;
use super::{Line, Look, Said};
use crate::float::Ask;
use crate::nova::HERE;
use crate::tests::Screen;

/// Newer than any that is here.
const NEXT: Version = Version(9, 0, 0);

type Dials = mpsc::Sender<Box<dyn Stream>>;

/// Where a dial to a made-up computer goes. Without one it is away.
static ROADS: Mutex<Option<HashMap<String, Dials>>> = Mutex::new(None);

struct To(String);

impl Road for To {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let roads = ROADS.lock().unwrap();
            let to = roads.as_ref().and_then(|all| all.get(&self.0)).ok_or(io::ErrorKind::NotConnected)?;
            let (near, far) = tokio::io::duplex(1 << 16);
            to.send(Box::new(far)).map_err(|_| io::ErrorKind::NotConnected)?;
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

pub fn follows(_: &Control, road: &str) -> Option<Follows> {
    Some(follow(To(road.into()), PRESSED))
}

fn host(name: &str, version: &str) -> Host {
    Host {
        id: HostId::new(),
        name: name.into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: version.into(),
    }
}

/// Another computer of the person.
struct Other {
    road: String,
    host: Host,
    dials: mpsc::Receiver<Box<dyn Stream>>,
    work: tokio::runtime::Runtime,
    line: Option<(Ear, Wire)>,
}

impl Other {
    /// It is there, and this window talks with it.
    fn there(s: &mut Screen, n: u8, name: &str, version: &str) -> Self {
        let road = iroh::SecretKey::from_bytes(&[n; 32]).public().to_string();
        let work = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (to, dials) = mpsc::channel();
        ROADS.lock().unwrap().get_or_insert_default().insert(road.clone(), to);
        let mut it = Self { road, host: host(name, version), dials, work, line: None };
        it.greets(s, version);
        it
    }

    fn greets(&mut self, s: &mut Screen, version: &str) {
        self.host.version = version.into();
        let host = self.host.clone();
        s.window.nova.act(|d| {
            d.link(&self.road);
            d.hear(&self.road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        });
    }

    /// All of its list is there, so it is awake.
    fn lists(&self, s: &mut Screen) {
        s.window.nova.act(|d| {
            d.hear(&self.road, Down::Rows { rev: 1, rows: vec![], anew: true });
            for out in d.take() {
                if let nova_desk::Out::Say { up: Up::Get { id, get: Get::Older { .. } }, .. } = out {
                    d.hear(&self.road, Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
                }
            }
        });
    }

    fn leaves(&self, s: &mut Screen, words: &str) {
        s.window.nova.act(|d| d.hear(&self.road, Down::Bye { words: words.into() }));
    }

    /// It sleeps: nobody can dial it either.
    fn sleeps(&mut self, s: &mut Screen) {
        ROADS.lock().unwrap().get_or_insert_default().remove(&self.road);
        self.line = None;
        self.leaves(s, nova_model::AWAY);
    }

    /// The next dial, and what it is asked first.
    fn hears(&mut self) -> Newest {
        let stream = self.dials.recv_timeout(Duration::from_secs(15)).expect("nobody dials");
        let _here = self.work.enter();
        let (ear, line, send) = nova_link::open(stream);
        self.work.spawn(send);
        self.line = Some((ear, line));
        self.asked()
    }

    fn asked(&mut self) -> Newest {
        let (ear, _) = self.line.as_mut().expect("a line");
        self.work.block_on(async { tokio::time::timeout(Duration::from_secs(10), ear.next()).await }).unwrap().unwrap()
    }

    fn says(&self, far: HowNew) {
        let (_, line) = self.line.as_ref().expect("a line");
        line.send(Out::words(&HowFar { host: self.host.clone(), far }).unwrap());
    }

    fn hangs_up(&mut self) {
        let (_, line) = self.line.take().expect("a line");
        line.end(None);
    }
}

fn settings(s: &mut Screen) {
    super::both::shown(&s.window.nova);
    s.window.ui.set_viewport(1100.0, 900.0, 2.0);
    s.sheet("computers");
    s.until("the settings", |s| !s.all("#nova-news").is_empty());
}

/// It is near the end of the page.
fn presses(s: &mut Screen, what: &str) {
    s.window.ui.scroll_into_view(s.one(what), ScrollBlock::Center);
    s.run(350.0);
    s.press(what);
}

/// Nobody touches it any more, and the last time was so long ago.
fn rests(s: &mut Screen, ms: nova_model::Ms) {
    s.window.nova.hand = crate::nova::now() - ms;
    s.run(300.0);
}

/// In a test it has nothing to change over to and says so, which shows when it went.
fn went(s: &Screen) -> bool {
    s.window.nova.note().is_some_and(|it| it.contains("Nova couldn't update:"))
}

/// The others at which something goes on, each with that. What it has stands there all the same.
fn lines(s: &Screen) -> Vec<String> {
    let of = |node, what| s.window.ui.query_all_in(node, what).unwrap().first().map(|it| s.window.ui.text_content(*it));
    let all = s.all(".update-one").into_iter().filter(|it| {
        let says = |what| of(*it, what).is_some();
        says(".update-state") || !says(".update-has")
    });
    all.map(|it| s.window.ui.text_content(it).replacen(&of(it, ".update-has").unwrap_or_default(), "", 1)).collect()
}

/// What each of the others has.
fn have(s: &Screen) -> Vec<String> {
    s.each(".update-one:not(.update-mine) .update-has")
}

/// The line with the one press: of one computer, or the one over all of them.
fn offered(s: &Screen) -> String {
    s.says(".settings-line:has(#update-all)")
}

/// What the one press will do, under the pointer.
fn will(s: &Screen) -> String {
    let at = s.one("#update-all");
    s.window.ui.attr(at, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

/// What is known of one that does not answer, under the pointer.
fn known(s: &Screen) -> String {
    let at = s.one(".update-one .update-known");
    s.window.ui.attr(at, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

/// Nothing goes on at any of them, and nothing is to be pressed.
fn is_well(s: &Screen) -> bool {
    lines(s).is_empty() && s.all("#update-all").is_empty() && s.all(".update-last").is_empty()
}

fn kept(s: &Screen) -> Option<serde_json::Value> {
    std::fs::read(s.folder().join(FILE)).ok().map(|it| serde_json::from_slice(&it).unwrap())
}

fn waits(sessions: &[&str], terminals: u32) -> HowNew {
    HowNew::Waits { version: "9.0.0".into(), sessions: sessions.iter().map(|it| (*it).into()).collect(), terminals }
}

/// What is true of both is not said, and the press names what happens at which computer.
#[test]
fn the_press_is_there_only_while_another_one_is_older_and_says_what_it_will_do() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let here = super::place::built().whole();
    let mut mini = Other::there(&mut s, 1, "Mac mini", &here);
    s.run(48.0);
    assert!(is_well(&s), "all is well: {}", s.says(".update-others"));
    // That one is newer: this one goes, if it did not just look and find nothing.
    mini.greets(&mut s, "9.0.0");
    s.run(48.0);
    assert_eq!(s.says(".update-stands"), "Latest version: 9.0");
    assert!(offered(&s).ends_with(&format!("This computer{}Update", super::place::built())), "{}", offered(&s));
    assert!(s.all("#newer-look").is_empty(), "one press that brings it, and none beside it that only looks");
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    s.run(48.0);
    assert!(is_well(&s), "a button that does nothing");
    s.window.nova.my::<Said>().look = Look::Not;
    mini.greets(&mut s, &here);
    s.run(48.0);
    assert!(is_well(&s));
    mini.greets(&mut s, "0.0.1");
    s.run(48.0);
    assert_eq!(offered(&s), "Mac mini0.0.1Update", "in its own line");
    // This one has a newer one ready, and goes with it.
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    assert!(offered(&s).ends_with("Update all"), "{}", offered(&s));
    assert_eq!(s.each(".update-one button"), ["Update"; 2], "or only one of them");
    assert_eq!(will(&s), "Updates 1 computer now and this one last.");
    mini.greets(&mut s, &here);
    s.run(48.0);
    assert!(offered(&s).ends_with("Update all"), "{}", offered(&s));
    // It sleeps, and is known from before. What it had then is no news of today, and the press is for later.
    mini.sleeps(&mut s);
    s.run(48.0);
    assert_eq!(will(&s), "Updates 1 computer when it's back online and this one last.");
    assert_eq!(s.says(".update-one:not(.update-mine)"), "Mac miniOfflineUpdate");
    assert_eq!(known(&s), format!("Last seen just now, with Nova {}", super::place::built()));
    // The two do not speak the same words any more: it is there all the same.
    s.window.nova.my::<Said>().line = Line::Nothing;
    mini.leaves(&mut s, nova_model::STRANGE);
    s.run(48.0);
    assert!(s.says(".update-one:not(.update-mine)").starts_with("Mac miniVersions don't match"), "{}", s.text());
    assert_eq!(will(&s), "Updates 1 computer now and this one last.");
}

/// The press stands in the line of the one that is older. Two that are have one over them, and no name stands there twice. This
/// one has its line, too, and every line has a sign, a name and a version.
#[test]
fn each_computer_has_one_line_and_two_that_are_older_have_one_press_over_them() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    let here = super::place::built();
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    let mut air = Other::there(&mut s, 2, "MacBook Air", &here.whole());
    let shop = Other::there(&mut s, 3, "Mac Studio", &here.whole());
    s.run(48.0);
    let once = |s: &mut Screen| {
        let says = s.says(".update-others");
        for name in ["Mac mini", "MacBook Air", "Mac Studio"] {
            assert_eq!(says.matches(name).count(), 1, "{name}: {says}");
        }
        assert_eq!((s.all(".update-one").len(), s.all("#update-all").len()), (4, 1), "{says}");
        for what in [".update-sign", ".update-name", ".update-has"] {
            let all: Vec<_> = s.all(&format!(".update-one > {what}")).into_iter().map(|it| s.rect(it)).collect();
            assert_eq!(all.len(), 4, "{what}");
            // The versions end at one line, all else begins at one.
            let at = |it: &[f32; 4]| if what == ".update-has" { it[0] + it[2] } else { it[0] };
            assert!(all.iter().all(|it| (at(it) - at(&all[0])).abs() < 0.6), "{what}: {all:?}");
        }
        assert_eq!(s.each(".update-mine .update-this"), ["This computer"]);
    };
    once(&mut s);
    assert_eq!(s.says(".update-one:has(#update-all)"), "Mac mini0.0.1Update");
    // It is away: the press is for later.
    mini.sleeps(&mut s);
    s.run(48.0);
    once(&mut s);
    assert_eq!(s.says(".update-one:has(#update-all)"), "Mac miniOfflineUpdate");
    assert_eq!(will(&s), "Updates 1 computer when it's back online.");
    // It is back, and nothing of that stays under the pointer.
    mini.greets(&mut s, "0.0.1");
    s.run(48.0);
    let title = |s: &Screen| {
        let name = s.all(".update-one:not(.update-mine) .update-name > span")[0];
        assert_eq!(s.window.ui.text_content(name), "Mac mini");
        s.window.ui.attr(name, "title").and_then(|it| Some(it.text()?.into_owned()))
    };
    assert_eq!(title(&s).unwrap_or_default(), "", "{}", s.says(".update-others"));
    s.run(90_000.0);
    assert_eq!(title(&s).unwrap_or_default(), "", "it does not count on either");
    mini.sleeps(&mut s);
    // Two.
    air.greets(&mut s, "0.0.1");
    s.run(48.0);
    once(&mut s);
    assert!(s.all(".update-one:has(#update-all)").is_empty());
    assert_eq!(s.each(".update-one button"), ["Update"; 2], "or only one of them");
    assert!(offered(&s).ends_with("Update all"), "{}", offered(&s));
    assert_eq!(will(&s), "Updates 1 computer now and 1 computer when it's back online.");
    drop(shop);
}

/// At all times, in one column, also while one of them has a button. What is the newest is said once, over all of them.
#[test]
fn each_computer_says_its_version_and_the_newest_is_said_once() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    let here = super::place::built();
    let (mut mini, mut air) =
        (Other::there(&mut s, 1, "Mac mini", &here.whole()), Other::there(&mut s, 2, "MacBook Air", &here.whole()));
    s.run(48.0);
    assert_eq!(s.says(".update-stands"), format!("Latest version: {here}"));
    assert_eq!(s.each(".update-has"), vec![here.to_string(); 3]);
    let column = |s: &mut Screen| {
        let ends: Vec<_> = s.all(".update-has").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
        assert!(ends.iter().all(|it| (it - ends[0]).abs() < 0.6), "{ends:?}");
        let highs: Vec<_> = s.all(".update-one").into_iter().map(|it| s.rect(it)[3]).collect();
        assert!(highs.iter().all(|it| *it == highs[0]), "one line each: {highs:?}");
    };
    column(&mut s);
    // One is behind.
    mini.greets(&mut s, "0.0.1");
    s.run(48.0);
    assert_eq!(have(&s), ["0.0.1".into(), here.to_string()]);
    assert_eq!(s.says(".update-stands"), format!("Latest version: {here}"));
    column(&mut s);
    // One is newer than all the others, and one is away.
    mini.greets(&mut s, "9.0.0");
    air.sleeps(&mut s);
    s.run(48.0);
    assert_eq!(have(&s), ["9.0", ""]);
    assert_eq!(s.says(".update-stands"), "Latest version: 9.0", "and this one is not called the newest");
    // While it is on its way it still says what it has.
    mini.greets(&mut s, "0.0.1");
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    mini.says(HowNew::Getting { version: "9.0.0".into(), percent: 40 });
    s.until("how it stands", |s| lines(s).contains(&"Mac miniDownloading 9.0, 40%".to_owned()));
    assert_eq!(have(&s)[0], "0.0.1");
}

#[test]
fn a_press_is_followed_there_step_by_step_and_nothing_is_cut_off_without_a_yes() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.run(48.0);
    presses(&mut s, "#update-all");
    assert_eq!(mini.hears(), Newest { begins: true, now: false });
    assert_eq!(kept(&s).unwrap()["others"][0], mini.road.as_str());
    s.until("that it is asked", |s| lines(s) == ["Mac miniConnecting"]);
    assert!(s.all("#update-all").is_empty(), "it is pressed already");
    for (far, words) in [
        (HowNew::Looks, "Checking"),
        (HowNew::Getting { version: "9.0.0".into(), percent: 40 }, "Downloading 9.0, 40%"),
        (
            waits(&["Fix the login", "Prices", "Letters"], 1),
            "Waiting for Fix the login, 2 more and 1 terminalUpdate now",
        ),
        (waits(&["Fix the login"], 0), "Waiting for Fix the loginUpdate now"),
    ] {
        mini.says(far);
        s.until(words, |s| lines(s) == [format!("Mac mini{words}")]);
    }
    let about = s.one(".update-state");
    let tip = s.window.ui.attr(about, "title").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(tip.as_deref(), Some("Waiting for Fix the login. Updating now stops that."));
    presses(&mut s, ".update-other");
    assert_eq!(mini.asked(), Newest { begins: false, now: true });
    mini.says(HowNew::Changes { version: "9.0.0".into() });
    s.until("that it changes over", |s| lines(s) == ["Mac miniUpdating to 9.0"]);
    // The old engine goes and the new one answers. Nobody says away meanwhile, and nothing is cut off there again.
    mini.hangs_up();
    assert_eq!(mini.hears(), Newest { begins: true, now: false });
    assert_eq!(lines(&s), ["Mac miniUpdating to 9.0"]);
    // It has one that this window could not find a moment ago, so nothing is asked of this computer.
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    mini.greets(&mut s, "9.0.0");
    mini.says(HowNew::Newest);
    s.until("that nothing is left to say", is_well);
    assert_eq!(kept(&s), None, "nothing is left to do");
}

/// Two are older, and only one of them is to go.
#[test]
fn one_of_several_can_go_alone() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    let air = Other::there(&mut s, 2, "MacBook Air", "0.0.1");
    s.run(48.0);
    let first = s.all(".update-only")[0];
    // The page is longer on a Mac: at its end this line is under the head of it.
    s.window.ui.scroll_into_view(first, ScrollBlock::Center);
    s.run(350.0);
    s.press_with(first, stencil_ui::PointerButton::Primary);
    assert_eq!(mini.hears(), Newest { begins: true, now: false });
    s.until("that it is asked", |s| lines(s) == ["Mac miniConnecting"]);
    assert_eq!(kept(&s).unwrap()["others"].as_array().unwrap().len(), 1);
    assert!(air.dials.recv_timeout(Duration::from_millis(1500)).is_err(), "nobody asked for that one");
    assert_eq!(s.says(".update-one:has(#update-all)"), "MacBook Air0.0.1Update", "it is the only one left");
}

/// Its window closes for it. So it goes only when nothing moves at the others.
#[test]
fn this_computer_goes_last() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    let mut air = Other::there(&mut s, 2, "MacBook Air", "0.0.1");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    assert!(offered(&s).ends_with("Update all") && will(&s).ends_with("and this one last."), "{}", will(&s));
    presses(&mut s, "#update-all");
    mini.hears();
    air.hears();
    s.until("its own line", |s| s.each(".update-last") == ["Updates last"]);
    s.press("#settings-close");
    mini.says(HowNew::Newest);
    air.says(waits(&["Prices"], 0));
    s.run(300.0);
    rests(&mut s, 60_000);
    assert!(!went(&s) && kept(&s).unwrap()["this"] == true, "the other one still waits for its work");
    air.says(HowNew::Newest);
    s.until("that this one goes", went);
    // The window that opens next does not go again.
    assert_eq!(kept(&s), None);
}

/// It can be hours after the press, and then the window would close in the middle of a word.
#[test]
fn this_computer_goes_only_when_nobody_typed_or_pressed_for_ten_seconds() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    s.press("#settings-close");
    s.press(".pane.on .field");
    mini.says(HowNew::Newest);
    let over = |s: &mut Screen| s.until("that the other one is done", |_| both().others_rest());
    over(&mut s);
    // From here on the time of day goes on only when this says so.
    let passes = |s: &mut Screen, ms| {
        crate::nova::WALL.set(Some(crate::nova::now() + ms));
        s.run(300.0);
    };
    passes(&mut s, 0);
    s.press(".pane.on .field");
    passes(&mut s, 9_999);
    assert!(!went(&s) && kept(&s).unwrap()["this"] == true, "somebody pressed less than ten seconds ago");
    s.types("a");
    passes(&mut s, 9_999);
    assert!(!went(&s), "somebody typed since");
    s.press(".pane.on .field");
    passes(&mut s, 9_999);
    assert!(!went(&s), "somebody pressed since");
    passes(&mut s, 1);
    s.until("that this one goes", went);
    assert_eq!(kept(&s), None);
}

/// Without a picture nothing looks, and nobody has to come back for it.
#[test]
fn this_computer_goes_by_itself_once_the_ten_seconds_are_over() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    s.press("#settings-close");
    s.window.nova.hand = crate::nova::now() - 9_000;
    mini.says(HowNew::Newest);
    s.until("that the other one is done", |_| both().others_rest());
    // From here on there is no picture and no key, only what another thread says to the window.
    let until = Instant::now() + Duration::from_secs(5);
    while !went(&s) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        s.window.nova.listen();
    }
    assert!(went(&s));
}

#[test]
fn this_computer_does_not_go_while_something_is_open_over_the_talk() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    mini.says(HowNew::Newest);
    s.until("that the other one is done", |_| both().others_rest());
    s.press("#list-keys");
    rests(&mut s, 60_000);
    assert!(!went(&s), "another page of the settings is open, and somebody may be filling something in");
    s.press("#to-connections");
    rests(&mut s, 60_000);
    assert!(!went(&s), "somebody may be pasting a key on the page Connections");
    s.leaves();
    settings(&mut s);
    s.window.nova.yes_or_no(Ask { title: "Shop".into(), yes: "Connect", ..Ask::default() });
    rests(&mut s, 60_000);
    assert!(!went(&s), "a question is open over the page");
    s.key(Key::Escape, Modifiers::default());
    s.press("#settings-close");
    s.press("#find");
    rests(&mut s, 60_000);
    assert!(!went(&s), "the search is open");
    assert_eq!(kept(&s).unwrap()["this"], true, "it still goes last");
    s.key(Key::Escape, Modifiers::default());
    rests(&mut s, 60_000);
    s.until("that this one goes", went);
}

/// Whoever pressed and stays there to watch wants it to go.
#[test]
fn this_computer_goes_while_the_page_with_the_press_is_open() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    mini.says(HowNew::Newest);
    s.until("that the other one is done", |_| both().others_rest());
    assert!(!went(&s), "the press was a moment ago");
    assert_eq!(s.each(".update-mine .update-last"), ["Updates last"]);
    rests(&mut s, 60_000);
    s.until("that this one goes", went);
    assert_eq!(kept(&s), None);
}

#[test]
fn one_that_is_away_gets_it_when_it_is_back_also_from_the_next_window() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    mini.sleeps(&mut s);
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    s.run(48.0);
    presses(&mut s, "#update-all");
    s.until("what is to come", |s| lines(s) == ["Mac miniUpdates when it's back onlineCancel"]);
    // Nobody waits days for it: this one goes.
    s.press("#settings-close");
    rests(&mut s, 60_000);
    s.until("that this one goes", went);
    let kept_here = kept(&s).unwrap();
    assert_eq!((&kept_here["others"][0], &kept_here["this"]), (&mini.road.as_str().into(), &false.into()));
    // As in a new program.
    {
        let mut both = both();
        *both = super::both::Both::default();
    }
    let mut s = s.again();
    let mine = [mini.road.clone()];
    let control = Control::of(s.folder()).unwrap();
    let mut back = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    super::both::shown(&s.window.nova);
    super::knows(&s.window.nova, &control, &mine);
    assert_eq!(back.hears(), Newest { begins: true, now: false });
    back.says(HowNew::Newest);
    s.until("that nothing is left to do", |s| kept(s).is_none());
    drop(mini);
}

/// What was pressed for later can be taken back, and then it does not come.
#[test]
fn what_is_still_to_come_can_be_taken_back() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    mini.sleeps(&mut s);
    s.run(48.0);
    presses(&mut s, "#update-all");
    s.until("what is to come", |s| lines(s) == ["Mac miniUpdates when it's back onlineCancel"]);
    assert_eq!(kept(&s).unwrap()["others"][0], mini.road.as_str());
    presses(&mut s, ".update-other");
    s.until("the offer again", |s| lines(s).is_empty() && !s.all("#update-all").is_empty());
    assert_eq!(kept(&s), None);
    let back = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.run(48.0);
    // It dials after a second at the latest.
    assert!(back.dials.recv_timeout(Duration::from_millis(2500)).is_err(), "it was told all the same");
}

/// Somebody took it out of their computers: nothing of a press goes to it any more.
#[test]
fn one_that_is_no_longer_connected_is_told_nothing() {
    let s = Screen::new();
    let wish = serde_json::json!({"others": ["gone"], "this": false});
    std::fs::write(s.folder().join(FILE), wish.to_string()).unwrap();
    super::knows(&s.window.nova, &Control::of(s.folder()).unwrap(), &[]);
    assert_eq!(kept(&s), None);
}

/// 68: a computer that is awake was called away.
#[test]
fn one_that_this_window_talks_with_is_never_called_away() {
    assert_eq!(tells(&Stands::Away, true).words, "Connecting");
    assert_eq!(tells(&Stands::Away, false).words, "Updates when it's back online");
}

#[test]
fn an_older_one_that_cannot_be_told_is_updated_there_once_and_is_not_offered_again() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.run(48.0);
    presses(&mut s, "#update-all");
    for _ in 0..2 {
        mini.hears();
        mini.hangs_up();
    }
    s.until("what helps", |s| {
        lines(s) == ["Mac miniNova is too old there to update from here. Update it on that computer once"]
    });
    assert!(s.all("#update-all").is_empty(), "a button that does nothing");
    assert_eq!(kept(&s), None);
}

#[test]
fn one_that_fell_back_says_so_and_can_be_asked_again() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    s.run(48.0);
    presses(&mut s, "#update-all");
    mini.hears();
    mini.says(HowNew::Changes { version: "9.0.0".into() });
    mini.hangs_up();
    mini.hears();
    mini.says(HowNew::Bad { version: "9.0.0".into() });
    let words = "Mac mini9.0 didn't start there, so the previous version is backUpdate";
    s.until("that it fell back", |s| lines(s) == [words]);
    assert_eq!(kept(&s), None, "it is not tried again and again");
    presses(&mut s, "#update-all");
    assert_eq!(mini.hears(), Newest { begins: true, now: false });
}

/// A copy that cannot do it, and one that has what the source has while this window is newer still.
#[test]
fn a_computer_on_which_a_press_changes_nothing_is_not_offered_again() {
    for (far, words) in [
        (HowNew::Cannot, "Mac miniThat copy can't update itself. Download the latest version there"),
        (HowNew::Newest, "Mac miniUp to date"),
    ] {
        let mut s = Screen::new();
        both().forgets();
        here_for_a_test(&s);
        settings(&mut s);
        let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
        s.run(48.0);
        presses(&mut s, "#update-all");
        mini.hears();
        mini.says(far);
        s.until(words, |s| lines(s) == [words]);
        assert!(s.all("#update-all").is_empty(), "a button that does nothing");
        assert_eq!(kept(&s), None);
        // Now it is on the version of this one, and nothing is left to say.
        let here = super::place::built().whole();
        mini.greets(&mut s, &here);
        s.run(48.0);
        assert!(s.all("#update-all").is_empty());
        if words.ends_with("newest") {
            assert!(lines(&s).is_empty(), "all is well: {:?}", lines(&s));
        }
    }
}

/// What the engine beside this window says of itself is not said of another computer.
#[test]
fn the_foot_says_of_another_computer_that_the_two_do_not_fit() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    let mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    mini.leaves(&mut s, nova_model::STRANGE);
    s.run(400.0);
    let text = s.text();
    assert!(text.contains("Nova on Mac mini has an incompatible version"), "{text}");
    assert!(!text.contains("quit Nova"), "{text}");
}

fn each_state() -> Vec<(Stands, &'static str)> {
    let says = |far| Stands::Says(HowFar { host: host("Mac mini", "0.0.1"), far });
    let v = || "9.0.0".to_owned();
    vec![
        (Stands::Dials, "Connecting"),
        (Stands::NotBack, "Restarting to update"),
        (Stands::Old, "Nova is too old there to update from here. Update it on that computer once"),
        (says(HowNew::Looks), "Checking"),
        (says(waits(&[], 0)), "Finishing the update"),
        (says(waits(&[], 2)), "Waiting for 2 terminals; Update now"),
        (says(waits(&["One", "Two"], 0)), "Waiting for One and Two; Update now"),
        (says(HowNew::Opens { version: v() }), "Updating to 9.0"),
        (says(HowNew::Newest), "Up to date"),
        (says(HowNew::Unread { version: v() }), "9.0 can't open the data there. Nothing was stopped"),
        (says(HowNew::NoRoom), "The disk there is full. Free up space, then try again"),
        (says(HowNew::Away), "Couldn't check for updates there. Nova tries again automatically"),
        (says(HowNew::Refused { why: "why".into() }), "The update failed there. Nova tries again automatically"),
        (says(HowNew::Off), "Updates are off there. Turn them on in its settings"),
        (says(HowNew::Cannot), "That copy can't update itself. Download the latest version there"),
        (says(HowNew::Other), "Continues there"),
    ]
}

#[test]
fn what_is_said_of_each_state_is_short_and_plain() {
    for (stands, words) in each_state() {
        let it = tells(&stands, true);
        let said = it.does.map_or(it.words.clone(), |does| format!("{}; {}", it.words, does.word()));
        assert_eq!(said, words);
        assert!(!said.contains(['\u{b7}', '\u{2013}', '\u{2014}']), "{said}");
    }
}

#[test]
fn the_press_says_how_many_get_it_now_and_later() {
    let of = |here| Behind { road: String::new(), here, strange: false };
    for (all, this, says) in [
        (vec![of(true)], false, "Updates 1 computer now."),
        (vec![of(true), of(true)], false, "Updates 2 computers now."),
        (
            vec![of(true), of(false)],
            true,
            "Updates 1 computer now, 1 computer when it's back online and this one last.",
        ),
        (vec![of(false), of(false)], false, "Updates 2 computers when they're back online."),
        (vec![], true, "Updates this computer."),
    ] {
        assert_eq!(will_do(&all, this), says);
    }
}

/// The person pressed it at another computer, and here a window is open.
#[test]
fn a_window_that_is_open_does_it_itself_and_says_each_step() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    let looked = Look::Looked(crate::nova::now());
    let is = |s: &mut Screen, makes: &dyn Fn(&mut Said)| {
        let said = s.window.nova.my::<Said>();
        *said = Said { shown: true, listed: true, far: Some(HowNew::Looks), look: looked, ..Said::default() };
        makes(said);
        super::tells_far(&mut s.window.nova);
        let told = s.window.nova.queued_newest().pop();
        s.run(48.0);
        told
    };
    let v = Version(9, 0, 1);
    // The engine here is still the one of before: it is not over yet.
    let mine = super::place::built().whole();
    assert_eq!(is(&mut s, &|_| ()), Some(HowNew::Waits { version: mine, sessions: vec![], terminals: 0 }));
    assert_eq!(is(&mut s, &|it| it.fits = true), Some(HowNew::Newest));
    assert!(s.window.nova.see::<Said>().far.is_none(), "after the last word nothing more is said");
    assert_eq!(is(&mut s, &|it| it.look = Look::Looks), None, "it said so when it was asked");
    let comes = HowNew::Getting { version: v.whole(), percent: 40 };
    assert_eq!(is(&mut s, &|it| it.look = Look::Comes(v, 40)), Some(comes));
    let runs = || Runs { threads: 2, programs: vec![] };
    assert!(matches!(is(&mut s, &|it| it.engine = Some(runs())), Some(HowNew::Waits { .. })));
    assert_eq!(is(&mut s, &|it| it.look = Look::Away), Some(HowNew::Away));
    assert_eq!(is(&mut s, &|it| it.line = Line::Full("full".into())), Some(HowNew::NoRoom));
    let refused = |it: &mut Said| it.line = Line::Refused { why: "why".into(), long: false };
    assert_eq!(is(&mut s, &refused), Some(HowNew::Refused { why: "why".into() }));
    assert_eq!(is(&mut s, &|it| it.back = Some((v, true))), Some(HowNew::Bad { version: v.whole() }));
    // One that is ready is taken without a press here. In this test there is none, and the other one hears that.
    let told = is(&mut s, &|it| it.line = Line::Ready(v));
    assert!(matches!(&told, Some(HowNew::Refused { why }) if why.contains("Nova couldn't update:")), "{told:?}");
    *s.window.nova.my::<Said>() = Said { shown: true, listed: true, ..Said::default() };
    super::place::look_or_not();
    let end = Instant::now() + Duration::from_secs(5);
    while super::place::looks() != Some(false) {
        assert!(Instant::now() < end);
    }
    s.window.nova.hear(HERE, vec![Down::ComesNewest]);
    assert_eq!(s.window.nova.queued_newest().last(), Some(&HowNew::Off));
}

/// `NOVA_PICTURES=<folder>`: before the press and after it, with long names and many computers.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_other_computers() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    let mut mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    let shot = |s: &mut Screen, name: &str| {
        for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 700.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(200.0);
            s.window.ui.scroll_into_view(s.one("#newer"), ScrollBlock::Center);
            s.run(700.0);
            s.still(&format!("both-{name}-{wide}"));
        }
        s.window.ui.set_viewport(1100.0, 900.0, 2.0);
        s.run(200.0);
    };
    shot(&mut s, "01-one-older");
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    shot(&mut s, "02-ready-here-too");
    s.window.nova.my::<Said>().line = Line::Nothing;
    let long = "The large computer in the workshop behind the house, second floor";
    let mut studio = Other::there(&mut s, 2, long, "0.0.1");
    let mut air = Other::there(&mut s, 3, "MacBook Air", "0.0.1");
    air.sleeps(&mut s);
    s.window.nova.my::<Said>().line = Line::Ready(NEXT);
    shot(&mut s, "03-three-with-a-long-name");
    presses(&mut s, "#update-all");
    mini.hears();
    studio.hears();
    mini.says(HowNew::Getting { version: "9.0.0".into(), percent: 40 });
    studio.says(waits(&["Prices for the summer", "Letter to all customers", "One more"], 1));
    s.until("how they stand", |s| s.text().contains("Waiting for") && s.text().contains("40%"));
    shot(&mut s, "04-on-their-way");
    for look in ["black", "dusk"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        shot(&mut s, &format!("05-on-their-way-{look}"));
    }
    mini.says(HowNew::Bad { version: "9.0.0".into() });
    s.until("that it fell back", |s| s.text().contains("didn't start there, so the previous version is back"));
    shot(&mut s, "06-one-fell-back");
}

/// What a person sees of the press itself, of every state that another computer can be in, and of Connections.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_every_state() {
    let v = || "9.0.0".to_owned();
    let rounds = [
        vec![
            HowNew::Looks,
            HowNew::Getting { version: v(), percent: 72 },
            waits(&["Fix the login", "Prices"], 1),
            waits(&[], 0),
            HowNew::Changes { version: v() },
            HowNew::Newest,
        ],
        vec![
            HowNew::Bad { version: v() },
            HowNew::Unread { version: v() },
            HowNew::NoRoom,
            HowNew::Away,
            HowNew::Refused { why: "The signature does not fit.".into() },
            HowNew::Off,
            HowNew::Cannot,
        ],
    ];
    let names = ["Mac mini", "MacBook Air", "Studio", "Workshop", "Server", "Laptop", "Reception"];
    let wide = [(1440.0, 900.0), (860.0, 800.0), (480.0, 900.0)];
    let shot = |s: &mut Screen, what: &str, name: &str| {
        for look in ["night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for (wide, high) in wide {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(200.0);
                s.window.ui.scroll_into_view(s.one(what), ScrollBlock::Center);
                s.run(700.0);
                s.still(&format!("both-{name}-{look}-{wide}"));
            }
        }
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.window.ui.set_viewport(1100.0, 900.0, 2.0);
        s.run(200.0);
    };
    for (n, round) in rounds.into_iter().enumerate() {
        let mut s = Screen::new();
        both().forgets();
        here_for_a_test(&s);
        settings(&mut s);
        s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
        let mut all: Vec<_> =
            round.iter().zip(1..).map(|(_, k)| Other::there(&mut s, k, names[k as usize - 1], "0.0.1")).collect();
        let mut old = (n == 0).then(|| Other::there(&mut s, 9, "Old laptop", "0.0.1"));
        s.run(48.0);
        if n == 0 {
            // The pointer on the button, and the button held down.
            s.window.ui.scroll_into_view(s.one("#update-all"), ScrollBlock::Center);
            s.run(700.0);
            s.over(s.one("#update-all"));
            s.run(400.0);
            s.still("both-10-pointer-on-it");
            s.over_nothing();
            s.run(400.0);
        }
        presses(&mut s, "#update-all");
        s.still(&format!("both-11-just-pressed-{n}"));
        for (it, far) in all.iter_mut().zip(round) {
            it.hears();
            it.says(far);
        }
        if let Some(old) = &mut old {
            for _ in 0..2 {
                old.hears();
                old.hangs_up();
            }
        }
        let last = if n == 0 { "too old there to update from here" } else { "can't update itself" };
        s.until("how they stand", |s| s.text().contains(last) && !s.text().contains("Asking"));
        shot(&mut s, ".update-others", &format!("12-states-{n}"));
    }
    // The quiet line in the row of the computer, and the one that no longer fits.
    let mut s = Screen::new();
    both().forgets();
    here_for_a_test(&s);
    settings(&mut s);
    let mini = Other::there(&mut s, 1, "Mac mini", "0.0.1");
    mini.lists(&mut s);
    let air = Other::there(&mut s, 2, "MacBook Air", "0.0.1");
    air.leaves(&mut s, nova_model::STRANGE);
    shot(&mut s, "#update-all", "13-does-not-fit");
    s.press("#connections");
    s.run(700.0);
    for (wide, high) in wide {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(700.0);
        s.still(&format!("both-14-connections-{wide}"));
    }
}

/// The way of one press, as somebody with three computers sees it.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_press() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    let here = super::place::built();
    let next = Version(here.0, here.1, here.2 + 1);
    let mut studio = Other::there(&mut s, 1, "Studio", "0.0.9");
    let mut desk = Other::there(&mut s, 2, "Desk", "0.0.9");
    s.window.nova.my::<Said>().line = Line::Ready(next);
    let shot = |s: &mut Screen, name: &str| {
        s.over_nothing();
        s.window.ui.scroll_into_view(s.one(".update-others"), ScrollBlock::Center);
        s.run(700.0);
        s.still(&format!("one-press-{name}"));
    };
    shot(&mut s, "1-before");
    presses(&mut s, "#update-all");
    studio.hears();
    desk.hears();
    let version = next.whole();
    studio.says(HowNew::Getting { version: version.clone(), percent: 40 });
    desk.says(HowNew::Getting { version: version.clone(), percent: 65 });
    s.until("that both get it", |s| s.text().contains("40%") && s.text().contains("65%"));
    shot(&mut s, "2-they-get-it");
    let sessions = vec!["Prices for the summer".into()];
    studio.says(HowNew::Waits { version: version.clone(), sessions, terminals: 0 });
    desk.greets(&mut s, &version);
    desk.says(HowNew::Newest);
    s.until("that one waits", |s| s.text().contains("Waiting for") && s.text().contains("Up to date"));
    shot(&mut s, "3-one-waits-for-its-work");
    studio.greets(&mut s, &version);
    studio.says(HowNew::Newest);
    s.until("that both are done", |_| both().others_rest());
    shot(&mut s, "4-this-one-goes-last");
    // As it is once this one has changed over: all have the same.
    s.window.nova.my::<Said>().line = Line::Nothing;
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    both().forgets();
    std::fs::remove_file(s.folder().join(FILE)).unwrap();
    let here = here.whole();
    studio.greets(&mut s, &here);
    desk.greets(&mut s, &here);
    s.run(300.0);
    assert!(is_well(&s), "{}", s.says(".update-others"));
    s.window.ui.scroll_into_view(s.one("#nova-news"), ScrollBlock::Center);
    shot(&mut s, "5-after");
}

/// Which version each computer has: all the same, one behind, this one behind, and one that is away.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_version_of_each_computer() {
    let mut s = Screen::new();
    here_for_a_test(&s);
    settings(&mut s);
    s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
    let here = super::place::built().whole();
    let mut mini = Other::there(&mut s, 1, "Mac mini", &here);
    let mut air = Other::there(&mut s, 2, "MacBook Air", &here);
    let long = "The large computer in the workshop behind the house, second floor";
    let mut studio = Other::there(&mut s, 3, long, &here);
    for it in [&mini, &air, &studio] {
        it.lists(&mut s);
    }
    let shot = |s: &mut Screen, name: &str| {
        for look in ["night", "black", "dusk"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 700.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(200.0);
                s.window.ui.scroll_into_view(s.one("#other-computers"), ScrollBlock::Center);
                s.over_nothing();
                s.run(700.0);
                s.still(&format!("160-{name}-{look}-{wide}"));
            }
        }
    };
    shot(&mut s, "1-all-the-same");
    mini.greets(&mut s, "0.0.1");
    mini.lists(&mut s);
    air.sleeps(&mut s);
    shot(&mut s, "2-one-behind");
    studio.greets(&mut s, "9.0.0");
    studio.lists(&mut s);
    shot(&mut s, "3-this-one-behind");
}
