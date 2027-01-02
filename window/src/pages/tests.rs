//! Pages without a screen, so without the engine that draws them: what the window does with keys, words and what a page
//! says of itself.

use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use nova_desk::{Command, Hold, Onto, Side, SignIns, Strip, View};
use nova_model::{Kind, Profile, SiteMay, Stands, ThingId};
use nova_pages::{
    Agents, Chord, Dialog, Download, Form, HELLO, Hello, Holder, Keys, Logins, May, News, Offer, PageId, Secret, Start,
    Turn, Wish,
};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use super::hits::Is;
use super::keys::ours;
use super::{Page, seen, web};
use crate::tests::Screen;

const ID: PageId = PageId(7);
const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };

#[test]
fn an_orphan_popup_is_closed_even_if_the_opener_was_a_thumbnail() {
    let mut s = Screen::new();
    let n = &mut s.window.nova;
    let popup = |id| News::Opened { page: PageId(id), address: "https://child.example".into(), behind: false };
    super::hear(n, ID, popup(11));
    web(n).small.insert(ID, Box::new(|_, _| panic!("the thumbnail is still loading")));
    super::hear(n, ID, popup(12));
    assert_eq!(seen(n).closed, [PageId(11), PageId(12)]);
    assert!(seen(n).small.contains_key(&ID));
}

fn new_page(s: &mut Screen) {
    s.window.nova.act(|d| _ = d.new_tab(Strip::Browser));
    s.window.nova.focus_box();
    s.run(64.0);
}

pub fn page(s: &mut Screen) -> ThingId {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#new-tab");
    s.press("#new-page");
    // Always another one, also where this address is open already.
    s.types("example.test/start");
    let again = s.says(".goes.at").contains("Already open");
    s.key(Key::Enter, if again { CTRL } else { PLAIN });
    s.run(48.0);
    let thing = front(s).expect("a page");
    awake(s, thing);
    thing
}

/// The engine gives each page a number of its own. The one that is spoken of here has `ID`, and whoever had it before gets
/// another: what the page says would go to one of the two by chance.
fn is_numbered(s: &mut Screen, thing: ThingId) -> &mut Page {
    let open = &mut web(&mut s.window.nova).open;
    let free = (100..).map(PageId).find(|id| open.values().all(|it| it.id != Some(*id)));
    open.iter_mut().filter(|(at, it)| **at != thing && it.id == Some(ID)).for_each(|(_, it)| it.id = free);
    let page = open.get_mut(&thing).expect("the window keeps it");
    page.id = Some(ID);
    page
}

/// It is one that loads, as far as the window knows.
pub fn awake(s: &mut Screen, thing: ThingId) {
    s.run(48.0);
    is_numbered(s, thing).mine = true;
    s.run(32.0);
}

/// The page in front is the one at this address, and it is mine.
pub fn has_page(s: &mut Screen, address: &str) -> ThingId {
    let thing = front(s).expect("a page");
    let at = super::address_of(&s.window.nova, thing).map(|(at, whose)| (at.to_owned(), whose));
    assert_eq!(at, Some((address.to_owned(), Profile::Mine)));
    awake(s, thing);
    thing
}

pub fn says_of(s: &mut Screen, thing: ThingId, news: News) {
    assert_eq!(it(s, thing).id, Some(ID));
    says(s, news);
}

pub fn title(s: &Screen, thing: ThingId) -> Option<String> {
    super::page(&s.window.nova, thing).map(|it| it.title.clone())
}

pub fn goes_back(s: &Screen, thing: ThingId) -> bool {
    super::page(&s.window.nova, thing).is_some_and(|it| it.back)
}

/// What the page has to give at the next press.
pub fn gives(s: &mut Screen, made: Secret) {
    web(&mut s.window.nova).makes.as_mut().expect("somebody makes one").gives = Some(made);
}

/// The page in front has the keyboard.
pub fn has_keys(s: &Screen) -> bool {
    keyboard(s).is_some() && keyboard(s) == front(s)
}

/// Its engine still has it.
pub fn is_there(s: &Screen, thing: ThingId) -> bool {
    super::page(&s.window.nova, thing).is_some_and(|it| it.id.is_some())
}

fn front(s: &Screen) -> Option<ThingId> {
    super::front(&s.window.nova)
}

pub(crate) struct Lies;
impl stencil_ui::NativeView for Lies {
    fn kind(&self) -> &'static str {
        "page"
    }
}

/// The table that `tests/page_keys.py` walks in the real window, for what the window does with each key: does it, or leaves
/// it to the page, the field and the menu of the system, without a word of its own on the clipboard.
#[test]
fn each_key_of_a_browser_has_one_owner() {
    let mac = cfg!(target_os = "macos");
    let mut wrong = vec![];
    for line in include_str!("../../tests/page_keys.txt").lines().filter(|line| !line.starts_with('#')) {
        let line = match line.strip_prefix("mac ") {
            Some(_) if !mac => continue,
            Some(line) => line,
            None => line,
        };
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let keys = cells[0].split(", ").next().unwrap();
        let (held, name) = keys.rsplit_once('+').unwrap();
        let key = match name {
            "Tab" => Key::Tab,
            "Left" => Key::Left,
            "Right" => Key::Right,
            "Up" => Key::Up,
            "Down" => Key::Down,
            letter => Key::Char(letter.chars().next().unwrap().to_ascii_lowercase()),
        };
        let mods = Modifiers { primary: true, shift: held.contains("Shift"), ..PLAIN };
        for (place, should) in [("page", cells[1]), ("address", cells[3])] {
            let mut s = Screen::new();
            let thing = page(&mut s);
            let node = s.one(".page-lies");
            s.window.ui.native_slot_or_embed(node, || Box::new(Lies));
            // Words of Nova's own are marked beside it.
            let title = s.one(".tab.on");
            crate::all::reads(&mut s.window.ui, title, |_| "Nova's own".into());
            if place == "address" {
                s.key(Key::Char('l'), CTRL)
            } else {
                s.run(64.0)
            }
            assert_eq!(keyboard(&s).is_some(), place == "page");
            web(&mut s.window.nova).did.clear();
            let first = place == "page" && ours(chord(key, mods));
            let took = if first {
                types(&mut s, key, mods);
                true
            } else {
                s.takes_key(key, mods)
            };
            s.run(64.0);
            let copied = s.clipboard().is_some();
            let did: Vec<_> =
                seen(&s.window.nova).did.iter().filter(|it| it.0 == thing).map(|it| it.1.as_str()).collect();
            let good = match should {
                "again" | "afresh" | "larger" | "smaller" | "own size" | "prints" | "saves" | "gives" => {
                    took && did == [should]
                }
                "back" | "forward" if name == "[" || name == "]" => took && did == [should],
                "find" => took && !s.all(".page-finds").is_empty(),
                "address" => took && !s.all(".page-types").is_empty(),
                "pastes" if mods.shift => took,
                "next" | "before" | "settings" | "last tab" | "tab 1" | "tab 3" | "new tab" | "closes" | "reopens"
                | "slims" | "waits" => took && did.is_empty(),
                // The page has it first. Whether it comes back is told by a real one.
                "bold" => !first,
                _ => !took && did.is_empty(),
            };
            if !good || copied {
                wrong.push(format!("{keys} in the {place}: {should}, and the window took it: {took}, {did:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Nova's own keys come first, so what a page has under the same one would never be done there. "Give it to an agent" and
/// "Next that waits for you" both were Ctrl+Shift+A.
#[test]
fn no_key_stands_for_two_things_on_a_page() {
    let named = [Key::Tab, Key::Enter, Key::Escape, Key::Left, Key::Right, Key::Up, Key::Down];
    let all = (' '..='~').map(Key::Char).chain(named).chain((1..=12).map(Key::F));
    let held = [(false, false), (true, false), (false, true), (true, true)];
    let all = all.flat_map(|key| held.map(|(shift, alt)| (key, Modifiers { primary: true, shift, alt, ..PLAIN })));
    let mut twice = vec![];
    let mut pages_own = 0;
    for (key, mods) in all {
        let Some(_) = super::keys::does(key, mods) else { continue };
        pages_own += 1;
        // There the page grows, and not the window.
        let grows = |it: &Command| matches!(it, Command::Size(_) | Command::Control);
        twice.extend(super::keys::command(key, mods).filter(|it| !grows(it)).map(|it| (key, mods.shift, it)));
    }
    assert!(pages_own > 20, "it looked at the keys of a page: {pages_own}");
    assert!(twice.is_empty(), "{twice:?}");
    // What its menu says is what the key does, and nothing in the menu of the window says the same.
    for (_, says, keys, _) in super::MENU.iter().filter(|it| !it.2.is_empty()) {
        let (held, name) = keys.rsplit_once('+').unwrap();
        let mods = Modifiers { primary: held.contains("Ctrl"), shift: held.contains("Shift"), ..PLAIN };
        let key = Key::Char(name.chars().next().unwrap().to_ascii_lowercase());
        assert!(super::keys::does(key, mods).is_some(), "{says}: {keys} does nothing");
        assert!(!nova_desk::KEYS.iter().any(|it| it.0 == *keys), "{says}: {keys} is Nova's");
    }
    let mut once: Vec<_> = nova_desk::KEYS.iter().map(|it| it.0).collect();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), nova_desk::KEYS.len());
}

fn chord(key: Key, mods: Modifiers) -> Chord {
    let key = match key {
        Key::Tab => 0x09,
        Key::Escape => 0x1b,
        Key::Enter => 0x0d,
        Key::Left => 0x25,
        Key::Up => 0x26,
        Key::Right => 0x27,
        Key::Down => 0x28,
        Key::Char('=') => 0xbb,
        Key::Char('-') => 0xbd,
        Key::Char(',') => 0xbc,
        // No number crosses for these.
        Key::Char('[' | ']') => 0,
        Key::Char(c) => c.to_ascii_uppercase().into(),
        _ => panic!("{key:?} has no number here"),
    };
    Chord { key, ctrl: mods.primary, shift: mods.shift, alt: mods.alt }
}

/// A key while the page has the keyboard: the window hears it when it is one of its own.
pub fn types(s: &mut Screen, key: Key, mods: Modifiers) {
    let it = chord(key, mods);
    if ours(it) {
        says(s, News::Chord { key: it.key, ctrl: it.ctrl, shift: it.shift, alt: it.alt });
        super::on_key_up(&mut s.window.nova);
    }
}

fn it(s: &Screen, thing: ThingId) -> &Page {
    seen(&s.window.nova).open.get(&thing).expect("a page")
}

fn keyboard(s: &Screen) -> Option<ThingId> {
    seen(&s.window.nova).keyboard
}

/// What the engine was asked to do with pages, of one kind.
pub(super) fn did(s: &Screen, kind: &str) -> Vec<(ThingId, String)> {
    let all = seen(&s.window.nova).did.iter();
    all.filter_map(|(at, what)| Some((*at, what.strip_prefix(kind)?.to_owned()))).collect()
}

/// The engine says this of the page of this thing.
pub fn hears(s: &mut Screen, thing: ThingId, news: News) {
    is_numbered(s, thing);
    says(s, news);
}

pub fn says(s: &mut Screen, news: News) {
    super::hear(&mut s.window.nova, ID, news);
    s.run(64.0);
}

fn address(s: &Screen) -> String {
    s.says(".pane.on .page-address")
}

/// As the window without a screen has it, after it loaded.
fn came(s: &mut Screen, title: &str) {
    says(s, News::Title(title.into()));
    says(s, News::Loaded { ok: true });
}

/// The same, and its tab has the name. That comes back from its computer in real time, and a fast machine plays seconds of pictures
/// before.
fn came_with_its_name(s: &mut Screen, title: &str) {
    came(s, title);
    s.until("its tab has the name", |s| s.says(".tab.on").contains(title));
}

fn go(s: &mut Screen, thing: ThingId) {
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.window.nova.focus_box();
    s.run(64.0);
}

/// Two pages are open, and one of them leads on. While both had the same number here, the other one heard it in 20 of 40 rounds,
/// and the test of the menu below was red as often.
#[test]
fn what_a_page_says_is_heard_of_that_page_and_of_no_other() {
    let mut wrong = vec![];
    for round in 0..40 {
        let mut s = Screen::new();
        let first = page(&mut s);
        new_page(&mut s);
        s.say("localhost:5107/orders");
        s.run(48.0);
        let shop = front(&s).unwrap();
        hears(&mut s, shop, News::Address("http://localhost:5107/orders/7".into()));
        let [one, other] = [first, shop].map(|at| it(&s, at).address.clone());
        if other != "http://localhost:5107/orders/7" {
            wrong.push(format!("{round}: the first is at {one}, the shop at {other}"));
        }
    }
    assert!(wrong.is_empty(), "{} of 40\n{}", wrong.len(), wrong.join("\n"));
}

/// "I tried to copy a link on a tab and even rebase it in the same Nova and it returns me Nova //nonsense."
#[test]
fn the_menu_of_a_tab_copies_the_address_that_one_sees_and_makes_a_second_one() {
    let mut s = Screen::new();
    page(&mut s);
    new_page(&mut s);
    s.say("localhost:5107/orders");
    s.run(48.0);
    let shop = front(&s).unwrap();
    let menu = |s: &mut Screen| {
        let tab = s.one(".tab.on");
        s.press_with(tab, PointerButton::Secondary);
        s.run(300.0);
    };
    menu(&mut s);
    assert!(!s.says(".pop:not(.closing)").contains("Copy link"), "{}", s.says(".pop:not(.closing)"));
    s.choose("Copy address");
    assert_eq!(s.clipboard().as_deref(), Some("http://localhost:5107/orders"));
    s.run(300.0);
    // It leads on while the menu is open: what counts is what one sees with the press.
    menu(&mut s);
    hears(&mut s, shop, News::Address("http://localhost:5107/orders/7".into()));
    s.choose("Copy address");
    assert_eq!(s.clipboard().as_deref(), Some("http://localhost:5107/orders/7"));
    s.run(300.0);
    let tabs = s.all(".tab").len();
    menu(&mut s);
    s.choose("Duplicate");
    s.run(300.0);
    let second = front(&s).unwrap();
    assert_eq!((s.all(".tab").len(), second == shop), (tabs + 1, false), "a tab of its own");
    assert_eq!(
        (&*it(&s, second).address, &*it(&s, shop).address),
        ("http://localhost:5107/orders/7", "http://localhost:5107/orders/7")
    );
}

/// The link of a session leads to it from wherever one types an address, and never to a search for its letters.
#[test]
fn a_link_of_nova_that_is_typed_in_goes_to_what_it_names() {
    let mut s = Screen::new();
    let web = page(&mut s);
    s.press("#new-tab");
    s.say("say Bake the bread");
    s.run(300.0);
    let talk = s.window.nova.here().unwrap();
    // As the menu of a tab copies it, and as a talk has it.
    let short = nova_model::tools::short(talk.0);
    let links = [format!("nova://{short}"), format!("nova:{short}")];
    // In the box of a new tab, and in that of a new page.
    for (browser, link) in [false, true].into_iter().flat_map(|it| links.iter().map(move |link| (it, link))) {
        go(&mut s, web);
        if browser {
            new_page(&mut s)
        } else {
            s.press("#new-tab")
        }
        s.say(link);
        s.run(300.0);
        assert_eq!(s.window.nova.here(), Some(talk), "browser: {browser}, {link}, {}", s.text());
    }
    // And in the address of a page that is there, which stays.
    let over = |s: &mut Screen, link: &str| {
        go(s, web);
        s.press(".pane.on .page-address");
        s.instead(link);
        assert!(s.all(".page-offers > *").is_empty(), "nothing else is offered: {}", s.says(".page-offers"));
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
    };
    for link in &links {
        over(&mut s, link);
        assert_eq!((s.window.nova.here(), &*it(&s, web).address), (Some(talk), "https://example.test/start"));
    }
    // One that names nothing is said to do so, and never looked for on the web or told to an agent.
    over(&mut s, "nova://abcdef");
    assert_eq!((front(&s), &*it(&s, web).address), (Some(web), "https://example.test/start"));
    assert!(s.text().contains(nova_desk::words::GONE_LINK), "{}", s.text());
    for browser in [false, true] {
        go(&mut s, web);
        if browser {
            new_page(&mut s)
        } else {
            s.press("#new-tab")
        }
        let (things, new) = (s.window.nova.desk.things().count(), s.window.nova.here());
        s.say("nova://abcdef");
        s.run(300.0);
        assert_eq!((s.window.nova.desk.things().count(), s.window.nova.here()), (things, new), "browser: {browser}");
    }
}

/// In a talk it is a message like any other: one tells an agent what one means.
#[test]
fn a_link_of_nova_in_a_talk_is_sent_to_its_agent() {
    let mut s = Screen::new();
    page(&mut s);
    s.press("#new-tab");
    s.say("say Bake the bread");
    s.run(300.0);
    let bread = s.window.nova.here().unwrap();
    s.press("#new-tab");
    s.say("say Sell the bread");
    s.run(300.0);
    let sells = s.window.nova.here().unwrap();
    let link = format!("nova://{}", nova_model::tools::short(bread.0));
    s.say(&link);
    s.run(300.0);
    assert_eq!(s.window.nova.here(), Some(sells));
    assert!(s.says(".pane.on .talk").contains(&link), "{}", s.text());
}

#[test]
fn nova_keeps_its_own_keys_and_the_page_gets_the_rest() {
    let key = |key: u32, held: &str| Chord {
        key,
        ctrl: held.contains('c'),
        shift: held.contains('s'),
        alt: held.contains('a'),
    };
    let letter = |c: char, held| key(u32::from(c), held);
    let all = [('T', "c"), ('T', "cs"), ('W', "c"), ('K', "c"), ('E', "c"), ('D', "cs"), ('1', "c"), ('0', "c")];
    for (c, held) in all.into_iter().chain([('L', "c"), ('R', "c"), ('F', "c")]) {
        assert!(ours(letter(c, held)), "{held} {c} is Nova's");
    }
    let pane = if cfg!(target_os = "macos") {
        assert!(!ours(key(0x25, "a")), "Option+Left moves by word in the page");
        key(0x25, "ca")
    } else {
        key(0x25, "a")
    };
    for k in [key(0x09, "c"), pane, key(0x74, "")] {
        assert!(ours(k), "{k:?} is Nova's");
    }
    // Copy, paste, what a site may print or save in its own way, a letter with AltGr, and Escape, which closes what a page has open.
    let not = [
        letter('A', "c"),
        letter('C', "c"),
        letter('V', "c"),
        letter('P', "c"),
        letter('S', "c"),
        letter('E', "ca"),
        letter('T', ""),
        key(0x1b, ""),
    ];
    for k in not {
        assert!(!ours(k), "{k:?} is the page's");
    }
}

#[test]
fn an_address_becomes_a_page_that_says_where_it_is() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    let tab = s.window.nova.desk.tabs().into_iter().find(|t| t.here).map(|t| t.strip);
    assert_eq!(tab, Some(Strip::Browser), "its tab stands with the pages");
    assert!(address(&s).starts_with("example.test/start"), "{}", address(&s));
    says(&mut s, News::Address("https://example.test/next".into()));
    assert!(address(&s).starts_with("example.test/next"));
    assert!(!it(&s, thing).back);
    says(&mut s, News::CanGo { back: true, forward: false });
    assert_eq!(s.all(".page-line-top .icon:disabled").len(), 1, "back, and not forward");
    says(&mut s, News::Failed("The site isn't responding.".into()));
    assert!(s.says(".page-trouble").contains("The site isn't responding."));
    assert_eq!(keyboard(&s), None, "Tab leads to Retry");
    s.press(".page-way:first-child");
    assert!(s.all(".page-trouble").is_empty(), "it is tried again");
}

#[test]
fn the_keyboard_is_where_the_person_pressed() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    assert_eq!(keyboard(&s), Some(thing), "a new page has it at once");
    s.key(Key::Char('l'), CTRL);
    assert_eq!(keyboard(&s), None, "the address is typed in the window");
    s.say("example.test/other");
    s.run(48.0);
    assert!(address(&s).starts_with("example.test/other"), "all of the old one was typed over: {}", address(&s));
    assert_eq!(keyboard(&s), Some(thing));
    s.key(Key::Char('l'), CTRL);
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert_eq!(keyboard(&s), Some(thing), "Escape gives it back");
    s.key(Key::Char('f'), CTRL);
    assert!(it(&s, thing).find.is_some());
    s.types("salt");
    assert_eq!(it(&s, thing).find.as_ref().map(|f| &*f.words), Some("salt"));
    s.key(Key::Escape, PLAIN);
    assert!(it(&s, thing).find.is_none(), "Escape ends the looking for words");
    s.key(Key::Char('k'), CTRL);
    s.run(64.0);
    assert_eq!(keyboard(&s), None, "what is looked for is typed in the window");
    // Nobody is led to where they are, so with one page there is only what was not found to press on.
    s.types("zzz");
    s.press(".find .none");
    assert_eq!(keyboard(&s), None, "a press beside the field gives it to no page that lies below");
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert_eq!(keyboard(&s), Some(thing));
    s.press(".pane.on .page-address");
    assert_eq!(keyboard(&s), None);
    s.press(".page-lies");
    s.run(48.0);
    assert_eq!(keyboard(&s), Some(thing), "a press into the page");
}

#[test]
fn a_new_page_is_a_place_of_its_own() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    new_page(&mut s);
    assert!(s.all(".goes").is_empty() && s.all(".model").is_empty(), "nothing is promised, and no agent is asked");
    s.types("example.test/start");
    assert!(s.says(".goes").starts_with("Open example.test/start"), "{}", s.says(".goes"));
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    assert!(address(&s).starts_with("example.test/start"));
}

#[test]
fn a_new_page_offers_where_one_was_and_what_was_closed_comes_back_with_its_key() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "The start of it");
    new_page(&mut s);
    // Since 29 December a site is a picture in one row, and what was closed comes back with its key alone.
    let offers = |s: &Screen| {
        let name = |it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        s.all(".site").into_iter().map(name).collect::<Vec<_>>()
    };
    assert_eq!(offers(&s), ["example.test"], "where I was, and its tab is open");
    // The computer hears a little later what the page calls itself.
    s.until("its name", |s| s.window.nova.desk.thing(thing).is_some_and(|t| t.name == "The start of it"));
    let tab = s.window.nova.desk.tabs().into_iter().find(|t| t.main == View::Thing(thing)).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(48.0);
    new_page(&mut s);
    assert_eq!(
        (offers(&s), s.all(".goes").len()),
        (vec!["example.test".to_owned()], 0),
        "and no list of what was closed"
    );
    s.key(Key::Char('t'), Modifiers { shift: true, ..CTRL });
    s.run(48.0);
    assert_eq!(front(&s), Some(thing));
}

#[test]
fn typing_in_a_new_page_leaves_what_fits() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Bread and salt");
    new_page(&mut s);
    let first = |s: &Screen| {
        let new = s.window.nova.here().unwrap();
        super::all(&s.window.nova, new).into_iter().next()
    };
    s.types("exam");
    // It is open already, so Enter goes there.
    assert!(first(&s).is_some_and(|it| it.is == Is::There(one)), "half its name means the site: {:?}", first(&s));
    s.instead("pepper");
    assert!(!s.says(".goes").contains("Bread and salt"), "what does not fit goes");
    s.instead("salt");
    assert!(first(&s).is_some_and(|it| it.is == Is::Look), "a word is looked for: {:?}", first(&s));
    assert!(s.says(".goes").contains("Bread and salt"), "and offers the page with that word");
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    // It stands in a tab already, so that very page comes and not another one at the same address.
    assert_eq!((front(&s), &*it(&s, one).address), (Some(one), "https://example.test/start"), "{}", s.text());
}

#[test]
fn the_box_of_a_new_page_stands_still_while_offers_come_and_go() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Bread and salt");
    new_page(&mut s);
    let place = |s: &mut Screen| {
        let node = s.one(".fresh .box");
        s.rect(node)
    };
    let first = place(&mut s);
    assert_eq!([first[2], first[3]], [592.0, 88.0]);
    s.types("salt");
    assert!(!s.all(".goes").is_empty());
    assert_eq!(place(&mut s), first, "typing moves nothing");
    s.press(".fresh .send");
    s.run(48.0);
    assert!(address(&s).starts_with("www.google.com"), "the button goes where Enter goes: {}", address(&s));
}

/// The sites that got a line ahead of the person.
fn lines(s: &Screen) -> Vec<&str> {
    let mut all: Vec<_> = seen(&s.window.nova).lines.keys().map(String::as_str).collect();
    all.sort();
    all
}

const FINDS: &str = "https://www.google.com";

#[test]
fn the_line_to_where_one_was_is_open_before_enter() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "The start of it");
    web(&mut s.window.nova).lines.clear();
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    assert_eq!(lines(&s), [FINDS], "words may come next");
    s.instead("example.test/other?mine=1");
    assert_eq!(lines(&s), ["https://example.test", FINDS], "the site, and no more of the address");
    s.key(Key::Escape, PLAIN);
    // While it is open Enter only goes to its tab, and no line is needed.
    s.key(Key::Char('w'), CTRL);
    new_page(&mut s);
    web(&mut s.window.nova).lines.clear();
    s.types("exam");
    assert_eq!(lines(&s), ["https://example.test"], "half its name means it");
    let at = seen(&s.window.nova).lines["https://example.test"];
    s.types("p");
    assert_eq!(seen(&s.window.nova).lines["https://example.test"], at, "one line is enough");
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    let went = front(&s).expect("a page");
    awake(&mut s, went);
    says(&mut s, News::Address("https://example.test/start".into()));
    assert!(lines(&s).is_empty(), "the page took the line, and the next one gets its own: {:?}", lines(&s));
    new_page(&mut s);
    web(&mut s.window.nova).lines.clear();
    let first = s.all(".pane.on .site")[0];
    s.over(first);
    s.run(48.0);
    assert_eq!(lines(&s), ["https://example.test"], "the pointer rests on it");
}

#[test]
fn no_other_site_hears_that_somebody_types_its_name() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "The start of it");
    web(&mut s.window.nova).lines.clear();
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    for typed in ["other.test", "an.example.test", "https://me@example.test", "/etc/hosts"] {
        s.instead(typed);
        assert_eq!(lines(&s), [FINDS], "{typed}");
    }
    s.key(Key::Escape, PLAIN);
    new_page(&mut s);
    s.types("other.test/page");
    assert_eq!(lines(&s), [FINDS]);
    // A page of agents has none of the person's sign-ins, nor their lines.
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(48.0);
    let web = web(&mut s.window.nova);
    web.lines.clear();
    web.open.get_mut(&thing).unwrap().mine = false;
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    s.instead("example.test");
    assert!(lines(&s).is_empty(), "{:?}", lines(&s));
}

#[test]
fn where_an_agent_was_is_not_offered() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    web(&mut s.window.nova).open.get_mut(&thing).unwrap().mine = false;
    came(&mut s, "Not mine");
    new_page(&mut s);
    assert!(!s.says(".fresh").contains("Not mine") && s.all(".goes").is_empty(), "{}", s.says(".fresh"));
}

#[test]
fn words_where_an_address_goes_are_looked_for() {
    let mut s = Screen::new();
    page(&mut s);
    s.key(Key::Char('l'), CTRL);
    s.say("sea & salt");
    s.run(48.0);
    let looks = "www.google.com/search?q=sea%20%26%20salt";
    assert!(address(&s).starts_with(looks), "{}", address(&s));
    s.key(Key::Char('l'), CTRL);
    s.say(" ");
    s.run(48.0);
    assert!(address(&s).starts_with(looks), "nothing leaves it where it is");
    // A file that is not there is no word to look for: its path would go out to whoever finds words.
    s.key(Key::Char('l'), CTRL);
    s.say("file:///no/such/map.html");
    s.run(48.0);
    assert!(address(&s).starts_with(looks), "{}", address(&s));
    assert!(s.text().contains("Can't find the file map.html."), "{}", s.text());
}

/// What stands in the field with the keyboard, and what of it is marked.
fn written(s: &Screen) -> (String, String) {
    let field = s.window.ui.focused().expect("a field has the keyboard");
    let input = s.window.ui.node(field).input();
    let (a, b) = (input.anchor().min(input.caret()), input.anchor().max(input.caret()));
    (input.value().to_owned(), input.value()[a..b].to_owned())
}

/// Where the person was before.
fn was_at(s: &mut Screen, all: &[(&str, &str)]) {
    for (address, title) in all {
        web(&mut s.window.nova).known.came(address, title, crate::nova::now());
    }
}

#[test]
fn the_rest_of_an_address_stands_there_while_one_types_and_enter_goes_there() {
    let mut s = Screen::new();
    page(&mut s);
    was_at(&mut s, &[("https://bread.example/", "Bread"), ("https://bread.example/white/loaf", "A loaf")]);
    let two: [&dyn Fn(&mut Screen); 2] = [&|s| s.key(Key::Char('l'), CTRL), &|s| new_page(s)];
    for opens in two {
        opens(&mut s);
        s.run(48.0);
        s.instead("br");
        assert_eq!(written(&s), ("bread.example".into(), "ead.example".into()));
        // The next letter goes over it, and what is taken away stays away.
        s.types("e");
        assert_eq!(written(&s), ("bread.example".into(), "ad.example".into()));
        s.backspace();
        s.run(48.0);
        assert_eq!(written(&s), ("bre".into(), String::new()));
        s.backspace();
        s.run(48.0);
        assert_eq!(written(&s), ("br".into(), String::new()));
        s.types("ead.example/w");
        assert_eq!(written(&s).1, "hite/loaf");
        // Another one is meant: only what was typed stands there.
        s.key(Key::Down, PLAIN);
        s.run(48.0);
        assert_eq!(written(&s), ("bread.example/w".into(), String::new()));
        s.key(Key::Up, PLAIN);
        s.instead("bre");
        s.key(Key::Enter, PLAIN);
        s.run(48.0);
        assert_eq!(address(&s).trim_end_matches('/'), "bread.example");
        let here = front(&s).unwrap();
        awake(&mut s, here);
    }
    // Words for an agent or for a search are left alone.
    new_page(&mut s);
    s.types("bread and");
    assert_eq!(written(&s), ("bread and".into(), String::new()));
}

/// Whoever takes away what was written for them says that they did not mean it.
#[test]
fn what_i_took_away_behind_the_caret_is_not_where_enter_goes() {
    let mut s = Screen::new();
    page(&mut s);
    was_at(&mut s, &[("https://github.example/", "Code")]);
    let two: [&dyn Fn(&mut Screen); 2] = [&|s| s.key(Key::Char('l'), CTRL), &|s| new_page(s)];
    for opens in two {
        opens(&mut s);
        s.run(48.0);
        s.instead("gi");
        s.types("t");
        assert_eq!(written(&s), ("github.example".into(), "hub.example".into()));
        s.backspace();
        s.run(48.0);
        assert_eq!(written(&s), ("git".into(), String::new()));
        assert_eq!(s.says(".goes.at .goes-first"), "Search Google");
        // Who types on means the site again.
        s.types("h");
        assert_eq!(s.says(".goes.at .goes-first"), "Code");
        s.backspace();
        s.backspace();
        s.run(48.0);
        s.key(Key::Enter, PLAIN);
        s.run(48.0);
        assert!(address(&s).contains("google.com/search?q=git"), "{}", address(&s));
        let here = front(&s).unwrap();
        awake(&mut s, here);
    }
}

#[test]
fn what_an_address_could_be_stands_under_the_line_of_a_page() {
    let mut s = Screen::new();
    let one = page(&mut s);
    was_at(&mut s, &[("https://bread.example/", "Bread"), ("https://salt.example/", "Bread and salt")]);
    let offers = |s: &Screen| s.each(".page-offers .goes-first");
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    assert!(offers(&s).is_empty(), "nothing lies over the page before one types");
    s.types("bread");
    assert_eq!(offers(&s), ["Bread", "Search Google", "Bread and salt"]);
    s.key(Key::Down, PLAIN);
    s.key(Key::Down, PLAIN);
    s.run(48.0);
    assert_eq!(s.says(".page-offers .goes.at .goes-first"), "Bread and salt");
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    assert_eq!((front(&s), offers(&s).len()), (Some(one), 0));
    assert!(address(&s).starts_with("salt.example"), "{}", address(&s));
    // A press on one does the same, and Escape gives the address back.
    s.key(Key::Char('l'), CTRL);
    s.types("bread");
    let first = s.all(".page-offers .goes")[0];
    s.press_with(first, stencil_ui::PointerButton::Primary);
    s.run(48.0);
    assert!(address(&s).starts_with("bread.example"), "{}", address(&s));
    s.key(Key::Char('l'), CTRL);
    s.types("salt");
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert!(offers(&s).is_empty() && address(&s).starts_with("bread.example"), "{}", address(&s));
}

#[test]
fn a_page_that_is_open_is_gone_to_and_not_opened_twice() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Bread and salt");
    s.until("its name", |s| s.window.nova.desk.thing(one).is_some_and(|t| t.name == "Bread and salt"));
    new_page(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    s.types("salt");
    let rows = s.each(".goes");
    assert!(rows.iter().any(|it| it.contains("Bread and salt") && it.contains("Switch to tab")), "{rows:?}");
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    assert_eq!((front(&s), s.window.nova.desk.tabs().len()), (Some(one), tabs - 1), "the empty tab is not left behind");
    // From the line of another page, and never to itself.
    s.key(Key::Char('l'), CTRL);
    s.types("salt");
    assert!(!s.says(".page-offers").contains("Bread and salt"), "{}", s.says(".page-offers"));
}

#[test]
fn a_site_is_as_large_as_i_made_it_wherever_it_opens() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Address("https://small.example/".into()));
    says(&mut s, News::Zoom(1.5));
    says(&mut s, News::Address("https://other.example/".into()));
    assert_eq!(did(&s, "zoom"), [(thing, " 1".to_owned())], "another site has its own size");
    says(&mut s, News::Zoom(1.0));
    says(&mut s, News::Address("https://small.example/more".into()));
    assert_eq!(did(&s, "zoom").last().unwrap().1, " 1.5");
    says(&mut s, News::Zoom(1.5));
    // An agent's page tells nothing of what the person likes.
    web(&mut s.window.nova).open.get_mut(&thing).unwrap().mine = false;
    says(&mut s, News::Zoom(2.0));
    assert_eq!(seen(&s.window.nova).zooms.of("https://small.example/"), 1.5);
}

#[test]
fn a_site_that_proves_nothing_is_opened_only_when_i_say_so() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Failed("Couldn't load the page: the site's identity couldn't be verified.".into()));
    assert!(s.all("[data-does=anyway]").is_empty());
    says(&mut s, News::Unproven);
    assert!(
        s.says(".page-trouble").contains("Someone could impersonate this site and read what you type."),
        "{}",
        s.says(".page-trouble")
    );
    s.press("[data-does=anyway]");
    s.run(48.0);
    assert_eq!(did(&s, "anyway"), [(thing, String::new())]);
    assert!(s.all(".page-trouble").is_empty());
    // Another trouble of the same page is no longer about that.
    says(&mut s, News::Loading);
    says(&mut s, News::Failed("The site isn't responding.".into()));
    assert!(s.all("[data-does=anyway]").is_empty());
}

#[test]
fn whatever_is_pasted_where_an_address_goes_is_understood() {
    let mut s = Screen::new();
    page(&mut s);
    for (pasted, goes) in [
        ("  example.test/other  ", "example.test/other"),
        ("localhost:3000", "localhost:3000"),
        ("127.0.0.1:8080/a", "127.0.0.1:8080/a"),
        ("192.168.1.20", "192.168.1.20"),
        ("how to bake bread", "www.google.com/search?q=how%20to%20bake%20bread"),
        ("what is example.test", "www.google.com/search?q=what%20is%20example.test"),
    ] {
        s.key(Key::Char('l'), CTRL);
        s.run(48.0);
        s.does(stencil_ui::InputEvent::Text(pasted.into()));
        s.key(Key::Enter, PLAIN);
        s.run(48.0);
        let at = &it(&s, front(&s).unwrap()).address;
        assert!(at.split_once("://").is_some_and(|it| it.1.starts_with(goes)), "{pasted:?} went to {at}");
    }
}

/// A letter in the line of a page, with ten thousand addresses behind it, until its picture is drawn.
#[test]
#[ignore = "a measurement"]
fn how_long_a_letter_takes_with_ten_thousand_addresses() {
    let mut s = Screen::new();
    page(&mut s);
    let all: Vec<_> = (0..9_900)
        .map(|n| {
            (format!("https://{}{}.example/page/{n}", char::from(b'a' + (n % 26) as u8), n % 900), format!("Page {n}"))
        })
        .collect();
    was_at(&mut s, &all.iter().map(|it| (&*it.0, &*it.1)).collect::<Vec<_>>());
    let mut took = vec![];
    for _ in 0..12 {
        s.key(Key::Char('l'), CTRL);
        s.run(48.0);
        let at = std::time::Instant::now();
        s.does(stencil_ui::InputEvent::Text("s".into()));
        s.run(16.0);
        took.push(at.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(s.all(".page-offers .goes").len(), 8);
        s.key(Key::Escape, PLAIN);
        s.run(48.0);
    }
    took.sort_by(f64::total_cmp);
    println!("a letter: {:.2} ms in the middle, {:.2} ms at worst", took[6], took[11]);
}

/// A new page, the line where the address goes, and words that are marked in a page.
#[test]
fn every_place_that_looks_for_words_does_it_with_what_was_chosen() {
    let mut s = Screen::new();
    let one = page(&mut s);
    for (name, way) in nova_desk::search::WAYS.into_iter().chain([("find.example", "https://find.example/in/%s")]) {
        assert!(s.window.nova.act(|d| d.search_with(way)));
        let looks = way.trim_start_matches("https://").replace("%s", "sea%20%26%20salt");
        new_page(&mut s);
        s.types("sea & salt");
        assert_eq!(s.says(".goes"), format!("Search {name}sea & saltEnter"));
        s.key(Key::Enter, PLAIN);
        s.run(48.0);
        assert_eq!(address(&s), looks, "from a new page");
        go(&mut s, one);
        s.key(Key::Char('l'), CTRL);
        s.say("sea & salt");
        s.run(48.0);
        assert_eq!((front(&s), address(&s)), (Some(one), looks.clone()), "from the line of a page");
        s.key(Key::Char('l'), CTRL);
        s.say("example.test/start");
        says(&mut s, News::Looks(" sea & salt".into()));
        assert_eq!(address(&s), looks, "from words that are marked");
        assert_ne!(front(&s), Some(one), "and one goes on with the page where one was");
        go(&mut s, one);
        assert!(address(&s).starts_with("example.test/start"));
    }
}

#[test]
fn a_page_whose_address_an_agent_opens_again_loads_anew() {
    let mut s = Screen::new();
    let one = page(&mut s);
    s.window.nova.hear(crate::nova::HERE, vec![nova_model::Down::Again { page: one }]);
    s.run(64.0);
    let it = &s.window.nova.desk.thing(one).expect("the page").kind;
    let Kind::Page { url, .. } = it else { panic!("{it:?}") };
    assert_eq!(did(&s, "anew "), [(one, url.clone())]);
}

/// What an agent opened goes away by itself, but never what the person has before them or what goes on.
#[test]
fn the_engine_hears_what_may_not_go_away_by_itself() {
    let mut s = Screen::new();
    let keeps = |s: &Screen| seen(&s.window.nova).keeps.clone().expect("said once at least");
    s.run(100.0);
    assert_eq!(seen(&s.window.nova).keeps, None, "with nothing here there is nothing to say");
    let one = page(&mut s);
    assert_eq!(keeps(&s), [one], "it stands in front");
    says(&mut s, News::Sound { plays: true, silent: false });
    new_page(&mut s);
    assert_eq!(keeps(&s), [one], "it is heard");
    says(&mut s, News::Sound { plays: false, silent: false });
    assert_eq!(keeps(&s), [], "nobody sees or hears it");
    says(&mut s, News::Listens(vec![("https://example.test".into(), nova_pages::May::Hear)]));
    assert_eq!(keeps(&s), [one], "a call");
    says(&mut s, News::Listens(vec![]));
    assert_eq!(keeps(&s), []);
    go(&mut s, one);
    assert_eq!(keeps(&s), [one]);
}

/// Such a one holds no session that was not used for long. One that is awake, heard or in a call does.
#[test]
fn the_engine_hears_which_pages_sleep_with_nothing_in_them() {
    let mut s = Screen::new();
    let rests = |s: &Screen| seen(&s.window.nova).rests.clone();
    let one = page(&mut s);
    new_page(&mut s);
    assert_eq!(rests(&s), [], "it is awake");
    hears(&mut s, one, News::Asleep(true));
    assert_eq!(rests(&s), [one]);
    says(&mut s, News::Sound { plays: true, silent: false });
    assert_eq!(rests(&s), [], "it is heard");
    says(&mut s, News::Sound { plays: false, silent: false });
    says(&mut s, News::Listens(vec![("https://example.test".into(), nova_pages::May::Hear)]));
    assert_eq!(rests(&s), [], "a call");
    says(&mut s, News::Listens(vec![]));
    assert_eq!(rests(&s), [one]);
    says(&mut s, News::Asleep(false));
    assert_eq!(rests(&s), []);
}

#[test]
fn nothing_that_was_looked_for_is_kept() {
    let mut s = Screen::new();
    page(&mut s);
    for (name, way) in nova_desk::search::WAYS {
        s.window.nova.act(|d| d.search_with(way));
        let found = s.window.nova.desk.search("something private").unwrap().0;
        says(&mut s, News::Address(found));
        came(&mut s, "something private");
        assert!(seen(&s.window.nova).known.sites(0, 9).is_empty(), "{name}");
    }
    says(&mut s, News::Address("https://news.example/".into()));
    came(&mut s, "News");
    assert_eq!(seen(&s.window.nova).known.sites(0, 9).len(), 1);
}

#[test]
fn ctrl_t_in_a_page_is_heard_by_the_window() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    let press = |key: u32| News::Chord { key, ctrl: true, shift: false, alt: false };
    says(&mut s, press(u32::from('T')));
    assert!(front(&s).is_none(), "an empty one is in front");
    assert_eq!(s.all(".pane.on .kinds").len(), 1, "the same one as from everywhere");
    assert_eq!(s.typed(".pane.on .field"), "");
    says(&mut s, press(0x09));
    assert_eq!(front(&s), Some(thing));
    assert_eq!(keyboard(&s), None, "Ctrl is still held, and the window has to hear when it is let go");
    super::on_key_up(&mut s.window.nova);
    s.run(48.0);
    assert_eq!(keyboard(&s), Some(thing));
}

#[test]
fn ctrl_let_go_while_the_page_still_has_the_keyboard_ends_the_walk_through_the_tabs() {
    let mut s = Screen::new();
    let _first = page(&mut s);
    s.key(Key::Char('t'), CTRL);
    let second = page(&mut s);
    // A quick hand: the page hears both before the window has the keyboard.
    let press = |key: u32, ctrl| News::Chord { key, ctrl, shift: false, alt: false };
    for _ in 0..2 {
        super::hear(&mut s.window.nova, ID, press(0x09, true));
        says(&mut s, press(0x11, false));
    }
    assert_eq!(front(&s), Some(second), "there and back");
    assert_eq!(keyboard(&s), Some(second), "and the page can be typed in");
}

#[test]
fn a_page_that_does_not_answer_says_so_and_i_wait_or_load_it_again() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Hangs(true));
    assert!(s.says(".page-hangs").contains("example.test isn't responding."), "{}", s.says(".page-hangs"));
    s.press(".page-hangs .act:not(.main)");
    assert!(s.all(".page-hangs").is_empty(), "I wait");
    says(&mut s, News::Hangs(false));
    says(&mut s, News::Hangs(true));
    s.shot("page-hangs");
    s.press(".page-hangs .main");
    assert_eq!(did(&s, "again"), [(thing, String::new())]);
    says(&mut s, News::Hangs(false));
    assert!(s.all(".page-hangs").is_empty(), "it answers again");
}

#[test]
fn a_small_window_for_the_sign_in_closes_itself_and_its_page_is_in_front_again() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    // Another tab that was used before does not come up instead.
    new_page(&mut s);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(64.0);
    let popup = PageId(8);
    says(&mut s, News::Opened { page: popup, address: "https://id.example/in".into(), behind: false });
    assert!(front(&s).is_some_and(|it| it != thing), "it is in front");
    super::hear(&mut s.window.nova, popup, News::WantsClose);
    s.run(64.0);
    assert_eq!(front(&s), Some(thing));
}

#[test]
fn twelve_tabs_are_all_there_after_a_restart_and_the_same_one_is_in_front() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let mut all = Vec::new();
    for n in 0..12 {
        new_page(&mut s);
        s.say(&format!("site{n}.example/a"));
        s.run(48.0);
        all.push(front(&s).expect("a page"));
    }
    s.window.nova.act(|d| d.go(View::Thing(all[4])));
    s.run(64.0);
    let addresses = |s: &Screen| -> Vec<_> {
        all.iter().map(|it| super::address_of(&s.window.nova, *it).map(|it| it.0.to_owned())).collect()
    };
    let there = |s: &Screen| all.iter().all(|it| s.window.nova.desk.has_tab(View::Thing(*it)));
    assert!(there(&s));
    let was = addresses(&s);
    let mut s = s.again();
    s.until("the tabs", |s| there(s) && addresses(s) == was);
    assert_eq!(front(&s), Some(all[4]));
}

#[test]
fn a_closed_tab_ends_its_page_and_opened_again_it_is_there() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    new_page(&mut s);
    s.run(48.0);
    assert!(seen(&s.window.nova).open.contains_key(&thing), "it stands in another tab");
    s.key(Key::Char('w'), CTRL);
    s.run(48.0);
    assert!(front(&s) == Some(thing) && seen(&s.window.nova).open.contains_key(&thing));
    // A film in it played on, and nobody could find it any more.
    s.key(Key::Char('w'), CTRL);
    s.run(48.0);
    assert!(front(&s).is_none() && !seen(&s.window.nova).open.contains_key(&thing));
    s.key(Key::Char('t'), Modifiers { shift: true, ..CTRL });
    s.run(48.0);
    assert!(front(&s) == Some(thing) && seen(&s.window.nova).open.contains_key(&thing));
    s.window.nova.act(|d| d.settle(thing, true));
    s.run(48.0);
    assert!(!seen(&s.window.nova).open.contains_key(&thing));
}

fn native_side(s: &mut Screen, profile: Profile) -> (ThingId, ThingId) {
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let talk = s.window.nova.here().unwrap();
    let kind = Kind::Page { url: "https://example.test/beside".into(), profile };
    let thing = s.window.nova.act(|d| d.start_beside(talk, kind, "Beside"));
    s.run(400.0);
    is_numbered(s, thing);
    let node = s.one(".page-lies");
    s.window.ui.native_slot_or_embed(node, || Box::new(Lies));
    s.press(".talk .field");
    s.run(64.0);
    assert_eq!(s.window.ui.focused(), Some(s.one(".talk .field")));
    assert_eq!((front(s), keyboard(s)), (None, None));
    (talk, thing)
}

#[test]
fn native_page_press_selects_the_displayed_pane_and_its_keyboard() {
    for profile in [Profile::Mine, Profile::Agents] {
        let mut s = Screen::new();
        let (talk, thing) = native_side(&mut s, profile);
        let field = s.window.ui.focused();
        let node = s.one(".page-lies");
        if profile == Profile::Agents {
            assert!(!it(&s, thing).mine);
            says(&mut s, News::Held(Holder::Agent(talk.0)));
            says(&mut s, News::Hand { at: [40.0, 50.0], presses: true });
            assert_eq!(s.window.ui.focused(), field);
            assert_eq!(front(&s), None);
            says(&mut s, News::Held(Holder::Person));
        }
        says(&mut s, News::Focus(false));
        assert_eq!(s.window.ui.focused(), field);
        assert_eq!(front(&s), None);
        // No Stencil pointer event reaches the window for a press in WebKit.
        says(&mut s, News::Focus(true));
        if !cfg!(target_os = "macos") {
            // WebView2 also says this after MoveFocus.
            assert_eq!((front(&s), keyboard(&s)), (None, None));
            assert_eq!(s.window.ui.focused(), field);
            assert!(!s.window.ui.native_slot(node).unwrap().keyboard);
            continue;
        }
        let check = |s: &Screen| {
            assert_eq!((front(s), keyboard(s)), (Some(thing), Some(thing)));
            assert_eq!(s.one(".pane.on .page-lies"), node);
            assert_eq!(s.window.ui.focused(), None);
            let slots = s.window.ui.native_slots();
            assert_eq!(slots.iter().filter(|it| it.keyboard).map(|it| it.node).collect::<Vec<_>>(), [node]);
        };
        check(&s);
        types(&mut s, Key::Char('l'), CTRL);
        assert_eq!(s.window.ui.focused(), Some(s.one(&format!("#{}", super::view::address_id(thing)))));
        assert_eq!(keyboard(&s), None);
        says(&mut s, News::Focus(true));
        assert!(!it(&s, thing).types);
        check(&s);
        s.key(Key::Char('k'), CTRL);
        s.run(64.0);
        assert!(s.window.ui.top_layer().is_some());
        says(&mut s, News::Focus(true));
        assert!(s.window.ui.top_layer().is_none());
        check(&s);
    }
}

#[test]
fn native_page_press_cannot_take_focus_from_a_modal_or_another_tab() {
    use stencil_ui::top_layer::{InputTrap, LayerTier};

    let mut s = Screen::new();
    let (_, thing) = native_side(&mut s, Profile::Mine);
    s.window.nova.act(|d| d.focus(false));
    says(&mut s, News::Focus(true));
    assert_eq!(front(&s), None);
    assert_eq!(s.window.ui.focused(), Some(s.one(".talk .field")));
    s.window.nova.act(|d| d.focus(true));
    let modal = s.one(".talk");
    s.window.ui.show_top_layer(modal, LayerTier::Modal, InputTrap::Modal);
    let field = s.window.ui.focused();
    says(&mut s, News::Focus(true));
    assert_eq!(s.window.ui.modal_root(), Some(modal));
    assert_eq!(s.window.ui.focused(), field);
    assert_eq!((front(&s), keyboard(&s)), (None, None));
    s.window.ui.hide_top_layer(modal);
    new_page(&mut s);
    assert_eq!(it(&s, thing).id, Some(ID));
    let field = s.window.ui.focused().unwrap();
    says(&mut s, News::Focus(true));
    assert_eq!(s.window.ui.focused(), Some(field));
    assert_eq!((front(&s), keyboard(&s)), (None, None));
}

#[test]
fn native_page_press_ignores_stale_ids_inactive_tools_and_panes_that_do_not_fit() {
    let mut s = Screen::new();
    let (talk, thing) = native_side(&mut s, Profile::Mine);
    super::hear(&mut s.window.nova, ID, News::Focus(true));
    web(&mut s.window.nova).open.get_mut(&thing).unwrap().id = Some(PageId(8));
    s.run(64.0);
    assert_eq!(s.window.ui.focused(), Some(s.one(".talk .field")));
    assert_eq!(front(&s), None);
    let kind = Kind::Page { url: "https://example.test/other".into(), profile: Profile::Mine };
    let other = s.window.nova.act(|d| d.start_beside(talk, kind, "Other"));
    awake(&mut s, other);
    s.run(400.0);
    let node = s.one(".page-lies");
    s.window.ui.native_slot_or_embed(node, || Box::new(Lies));
    s.press(".talk .field");
    s.run(64.0);
    let tab = s.window.nova.desk.tab().unwrap();
    assert_eq!(tab.tools(tab.tooled_panes()[0]).len(), 2);
    assert_eq!(it(&s, thing).id, Some(PageId(8)));
    super::hear(&mut s.window.nova, PageId(8), News::Focus(true));
    s.run(64.0);
    assert_eq!(s.window.ui.focused(), Some(s.one(".talk .field")));
    assert_eq!(front(&s), None);
    s.window.ui.set_viewport(600.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tab().unwrap().panes().len(), 2);
    assert!(s.all(".page-lies").iter().all(|node| !s.window.ui.visible(*node)));
    says(&mut s, News::Focus(true));
    assert_eq!(s.window.ui.focused(), Some(s.one(".talk .field")));
    assert_eq!((front(&s), keyboard(&s)), (None, None));
}

#[test]
fn a_page_stands_beside_its_talk_with_its_own_line() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#new-tab");
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.press(&format!("#more-{pane}"));
    s.choose("Open a page to the side");
    s.run(64.0);
    assert_eq!((s.all(".fresh").len(), s.all(".talk").len()), (1, 2), "{}", s.text());
    s.say("example.test/beside");
    s.run(64.0);
    assert!(s.says(".pane .page-address").starts_with("example.test/beside"), "{}", s.text());
    assert_eq!(s.all(".talk").len(), 1, "the talk stays where it was");
    s.press(".talk .field");
    let line = s.one(".pane .page-address");
    s.press_with(line, PointerButton::Secondary);
    s.run(200.0);
    s.choose("Find in page");
    s.run(64.0);
    assert_eq!(s.all(".page-finds").len(), 1, "a right press on its line, also when the talk was in front");
    s.key(Key::Escape, PLAIN);
    s.press(".tool.on .cross");
    assert_eq!((s.all(".page-address").len(), s.all(".talk").len()), (0, 1), "closed, and the talk stays");
}

/// A half of a talk that is split asks the same as a new tab, and what is chosen there stays beside the talk.
#[test]
fn a_page_that_is_chosen_in_a_half_stands_beside_the_talk() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let tabs = s.window.nova.desk.tabs().len();
    s.key(Key::Char('d'), Modifiers { primary: true, ..PLAIN });
    s.run(400.0);
    assert_eq!(s.all(".pane.on .kind").len(), 4, "a page, a terminal, a canvas and a project");
    s.press("#new-page");
    s.run(400.0);
    assert_eq!(
        (s.window.nova.desk.tabs().len(), s.all(".fresh").len(), s.all(".talk").len()),
        (tabs, 1, 2),
        "{}",
        s.text()
    );
    s.say("example.test/beside");
    s.run(64.0);
    assert!(s.says(".pane .page-address").starts_with("example.test/beside"), "{}", s.text());
    // Beside a page it asks the same.
    s.key(Key::Char('d'), Modifiers { primary: true, ..PLAIN });
    s.run(400.0);
    assert_eq!(s.all(".pane.on .kind").len(), 4, "{}", s.text());
    s.press("#new-page");
    s.run(400.0);
    assert_eq!((s.window.nova.desk.tabs().len(), s.all(".pane.on .fresh").len(), s.all(".pane").len()), (tabs, 1, 3));
}

/// A thread whose agent works until it is told to stop, and a page that it has.
fn at_work(s: &mut Screen) -> (ThingId, ThingId) {
    let page = page(s);
    s.press("#new-tab");
    s.say("wait");
    s.run(48.0);
    let thread = s.window.nova.here().expect("a session");
    s.until("its turn", |s| s.window.nova.desk.paper(thread).stops);
    says(s, News::Held(Holder::Agent(thread.0)));
    (thread, page)
}

/// What the engine tells of a page goes to the talk of the agent that has it, and to no other.
#[test]
fn what_an_agent_has_in_front_of_it_goes_to_its_talk() {
    use crate::talk::sees::Sees;
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    assert_eq!(did(&s, "follow "), [(page, "true".to_owned())], "its talk is in sight");
    // 16 by 10 dots of light grey.
    let jpeg =
        "iVBORw0KGgoAAAANSUhEUgAAABAAAAAKCAIAAAAy3EnLAAAAEklEQVR42mP4QCJgGNUwNDUAAMUcwhA0ASdIAAAAAElFTkSuQmCC".into();
    says(&mut s, News::Before { jpeg, size: [1280.0, 800.0] });
    s.until("the picture", |s| s.window.nova.see::<Sees>().shows(thread) == Some(1));
    go(&mut s, page);
    assert_eq!(did(&s, "follow ").last(), Some(&(page, "false".to_owned())), "nobody looks at its talk");
}

/// Beside Nova's talk stands what the page of a session that works for it shows, a new picture at most once a second, and
/// only while one can see it. None as long as the person has to do something there.
#[test]
fn what_nova_uses_now_is_seen_beside_its_talk() {
    use crate::talk::sees;
    let mut s = Screen::new();
    let page = page(&mut s);
    s.press("#nova-tile");
    s.say("tool start {\"words\": \"wait\", \"name\": \"Hotel\"}");
    s.until("it is at it", |s| s.all(".now-one").len() == 1);
    let by = s.window.nova.desk.errands()[0].thing.unwrap();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    came(&mut s, "Rooms in Oslo");
    says(&mut s, News::Held(Holder::Agent(by.0)));
    assert_eq!(did(&s, "follow "), [(page, "true".to_owned())], "nobody has its own talk open");
    s.until("the page", |s| s.says(".now-name") == "Rooms in Oslo");
    says(&mut s, News::Does("Compares prices".into()));
    assert_eq!(s.says(".now-does"), "Compares prices");
    // 16 by 10 dots of light grey.
    let jpeg = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAKCAIAAAAy3EnLAAAAEklEQVR42mP4QCJgGNUwNDUAAMUcwhA0ASdIAAAAAElFTkSuQmCC";
    let stands = |s: &Screen| s.all(".now-live").first().and_then(|at| sees::drawn(&s.window.ui, *at));
    let picture = |s: &mut Screen, n: u32| {
        says(s, News::Before { jpeg: jpeg.into(), size: [1280.0, 800.0] });
        s.until("it came", |s| s.window.nova.see::<sees::Sees>().shows(by) == Some(n));
    };
    picture(&mut s, 1);
    s.run(32.0);
    assert_eq!(stands(&s).as_deref(), Some("1"));
    picture(&mut s, 2);
    picture(&mut s, 3);
    s.run(100.0);
    assert_eq!(stands(&s).as_deref(), Some("1"), "not twice in a second");
    s.run(1_200.0);
    assert_eq!(stands(&s).as_deref(), Some("3"), "and then the last one");
    s.press("#nova-library");
    s.run(100.0);
    assert_eq!(did(&s, "follow ").last(), Some(&(page, "false".to_owned())), "nobody sees it");
    s.press("#nova-activity");
    s.run(100.0);
    assert_eq!((did(&s, "follow ").last().unwrap().1.as_str(), stands(&s).as_deref()), ("true", Some("3")));
    says(&mut s, News::Held(Holder::Person));
    assert_eq!((s.says(".now-does"), stands(&s)), ("Needs you".into(), None));
}

fn rests(s: &Screen, thread: ThingId) -> bool {
    !s.window.nova.desk.paper(thread).stops
}

#[test]
fn one_sees_which_agent_has_a_page_and_gives_it_back_with_one_press() {
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    assert_eq!(s.says(".over-sign"), "1");
    go(&mut s, page);
    assert_eq!(s.says(".page-yours"), "Nova is using this pageTake over");
    s.press(".page-yours .page-take");
    says(&mut s, News::Held(Holder::Person));
    assert!(s.says(".page-yours").contains("You're in control. The agent is paused."));
    s.press(".page-yours .page-take");
    assert!(it(&s, page).hand.is_none() && s.all(".page-yours").is_empty());
    go(&mut s, thread);
    s.until("the agent hears it", |s| s.text().contains(nova_desk::words::GO_ON));
}

/// The pill on the page and the line at the box say the same, so only one of them is there.
#[test]
fn a_page_in_sight_is_taken_back_in_one_place_only() {
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    s.run(64.0);
    assert_eq!((s.all(".page-yours .page-take").len(), s.all(".over-sign").len()), (1, 0));
    let tab = s.window.nova.desk.tab().unwrap();
    let beside = tab.panes().iter().find(|p| p.view == View::Thing(page)).unwrap().id;
    s.window.nova.act(|d| d.close_pane(beside));
    s.run(64.0);
    assert_eq!(s.window.nova.here(), Some(thread));
    assert_eq!((s.all(".page-yours").len(), s.all(".over-sign").len()), (0, 1), "it is out of sight");
}

/// By its address too, which is nearly all there is of its head. It is the same page all the time and loads nothing again.
#[test]
fn a_page_beside_the_talk_is_pulled_into_the_row_and_back_and_goes_on() {
    let mut s = Screen::new();
    let (_, page) = at_work(&mut s);
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    s.run(400.0);
    let tabs = s.window.nova.desk.tabs().len();
    let (name, plus) = (s.one(".tool-name"), s.one("#new-tab"));
    let (from, [x, y, ..]) = (s.middle(name), s.rect(plus));
    s.carries(from, (x + 40.0, y + 12.0));
    s.run(400.0);
    let gap = s.rect(plus)[0] - x;
    assert!(s.all(".carried.in-row").len() == 1 && gap > 90.0, "there is room for it: {gap}");
    assert_eq!((s.window.nova.desk.tabs().len(), s.all(".pane").len()), (tabs, 2), "not before it is let go");
    s.pulls(from, (x + 40.0, y + 12.0));
    s.run(400.0);
    let desk = &s.window.nova.desk;
    assert_eq!((desk.tabs().len(), desk.front(), s.all(".pane").len()), (tabs + 1, View::Thing(page), 1));
    assert_eq!(it(&s, page).id, Some(ID), "the same page");
    // The press on its tab brought it to the front, and over the talk that is there again.
    s.window.nova.act(|d| d.go_tab(d.tabs()[0].id));
    s.run(64.0);
    let (tab, room) = (s.all(".tab").len() - 1, s.one(".pane"));
    let (tab, [x, y, w, h]) = (s.all(".tab")[tab], s.rect(room));
    let from = s.middle(tab);
    s.pulls(from, (x + w * 0.9, y + h / 2.0));
    s.run(400.0);
    assert_eq!((s.window.nova.desk.tabs().len(), s.all(".pane").len(), it(&s, page).id), (tabs, 2, Some(ID)));
}

#[test]
fn an_agents_pointer_goes_where_it_presses_and_leaves_with_it() {
    let mut s = Screen::new();
    let (_, page) = at_work(&mut s);
    go(&mut s, page);
    assert!(s.all(".page-agent").is_empty(), "it was nowhere yet");
    says(&mut s, News::Zoom(1.5));
    says(&mut s, News::Hand { at: [200.0, 100.0], presses: false });
    says(&mut s, News::Hand { at: [200.0, 100.0], presses: true });
    s.run(400.0);
    let (pointer, room) = (s.one(".page-agent"), s.one(".pane.on .page-room"));
    let (at, room) = (s.rect(pointer), s.rect(room));
    // Its tip is 2 in from its corner, and the page is drawn half as large again.
    assert_eq!([at[0] - room[0] + 2.0, at[1] - room[1] + 2.0], [300.0, 150.0]);
    assert_eq!(s.says(".page-agent"), "Nova");
    assert_eq!(s.all(".page-agent-tip.presses").len(), 1);
    says(&mut s, News::Held(Holder::Person));
    assert!(s.all(".page-agent").is_empty(), "the page is mine, so nobody else points in it");
}

#[test]
fn the_address_is_typed_exactly_where_it_was_read() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Bread and salt");
    let place = |s: &mut Screen, what: &str| {
        let node = s.one(what);
        s.rect(node)
    };
    assert_eq!(s.says(".pane.on .page-address"), "example.testBread and salt", "its site and its name, on one line");
    let line = place(&mut s, ".pane.on .page-address");
    let room = place(&mut s, ".pane.on .page-room");
    s.press(".pane.on .page-address");
    assert_eq!(place(&mut s, ".pane.on .page-types"), line);
    assert_eq!(place(&mut s, ".pane.on .page-room"), room);
    let field = s.one(".pane.on .page-types");
    assert_eq!(s.window.ui.input_value(field), "https://example.test/start", "all of it, to copy or to change");
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert!(!it(&s, thing).types);
}

#[test]
fn a_page_is_free_after_the_turn_but_not_while_i_am_asked_to_go_on() {
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    let held = |s: &Screen| it(s, page).hand.is_some();
    says(&mut s, News::YourTurn { reason: Turn::SignIn, words: "Sign in here.".into() });
    says(&mut s, News::Held(Holder::Person));
    s.press(".pane.on .send");
    s.until("the end of the turn", |s| rests(s, thread));
    s.run(48.0);
    assert!(held(&s), "I am still signing in");
    // Whatever I say to the agent next, it may go on there.
    s.say("wait");
    s.until("the next turn", |s| !held(s));
    says(&mut s, News::Held(Holder::Agent(thread.0)));
    assert!(held(&s));
    s.press(".pane.on .send");
    s.until("free after the turn", |s| !held(s));
}

/// Its agent ends with "give it back, then I go on": there has to be a way to do that.
#[test]
fn a_page_that_i_took_stays_mine_after_the_turn_until_i_give_it_back() {
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    says(&mut s, News::Held(Holder::Person));
    s.press(".pane.on .send");
    s.until("the end of the turn", |s| rests(s, thread));
    s.run(48.0);
    assert!(it(&s, page).hand.is_some());
    s.press("[id^=pages-on-]");
    s.press(".act.going-end");
    assert!(it(&s, page).hand.is_none());
    s.until("the agent hears it", |s| s.text().contains(nova_desk::words::GO_ON));
}

/// Another agent, a routine or a goal gives it a turn, too, and I still type there.
#[test]
fn a_page_that_i_took_stays_mine_through_a_turn_that_i_did_not_begin() {
    let mut s = Screen::new();
    let (thread, page) = at_work(&mut s);
    says(&mut s, News::Held(Holder::Person));
    s.press(".pane.on .send");
    s.until("the end of the turn", |s| rests(s, thread));
    s.press("#new-tab");
    let to = nova_model::tools::short(thread.0);
    s.say(&format!("tool say {}", serde_json::json!({"to": to, "words": "wait"})));
    s.until("another turn", |s| !rests(s, thread));
    s.run(100.0);
    assert!(it(&s, page).hand.is_some());
    go(&mut s, thread);
    s.press(".pane.on .send");
    s.until("the end of that turn", |s| rests(s, thread));
    s.run(100.0);
    assert!(it(&s, page).hand.is_some());
    s.say("wait");
    s.until("mine to give", |s| it(s, page).hand.is_none());
}

/// Nova works on a page in the window as every agent does. What it is at waits while I have the page.
#[test]
fn what_nova_is_at_waits_while_i_have_its_page() {
    let mut s = Screen::new();
    let page = page(&mut s);
    let nova = s.window.nova.desk.nova().expect("Nova");
    go(&mut s, nova);
    s.say("tool errand {\"what\": \"Order the soap\"}\nwait");
    let is = |s: &Screen| s.window.nova.desk.errands().first().map(|it| it.state.clone());
    s.until("its errand", |s| is(s) == Some(Stands::AtIt));
    says(&mut s, News::Held(Holder::Agent(nova.0)));
    go(&mut s, page);
    s.press(".page-yours .page-take");
    says(&mut s, News::Held(Holder::Person));
    s.until("it to wait for me", |s| matches!(is(s), Some(Stands::Waits(why)) if why.starts_with("You have its page")));
    let words = "The site asks for a code.";
    says(&mut s, News::YourTurn { reason: Turn::Other, words: words.into() });
    s.until("it to say why", |s| is(s) == Some(Stands::Waits(words.into())));
    s.press(".page-yours .page-take");
    s.until("it to go on", |s| is(s) == Some(Stands::AtIt));
    assert_eq!(s.window.nova.desk.errands().len(), 1);
}

fn agents_side(s: &mut Screen) -> (ThingId, ThingId) {
    let (thread, _) = at_work(s);
    let kind = Kind::Page { url: "https://example.test/its".into(), profile: Profile::Agents };
    let n = &mut s.window.nova;
    let agent = n.act(|d| d.start_beside(thread, kind, "Its page"));
    web(n).open.values_mut().for_each(|p| p.id = None);
    web(n).open.insert(agent, Page { id: Some(ID), ..Page::new("https://example.test/its".into()) });
    go(s, agent);
    (thread, agent)
}

#[test]
fn my_address_beside_a_thread_uses_my_sign_in_and_keeps_the_agents_page_apart() {
    let mut s = Screen::new();
    let (thread, agent) = agents_side(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    let url = "https://shop.example/home";
    let mut first = None;
    for _ in 0..2 {
        go(&mut s, agent);
        super::go_to(&mut s.window.nova, agent, url);
        s.run(300.0);
        let mine = front(&s).unwrap();
        let desk = &s.window.nova.desk;
        assert_ne!(mine, agent);
        assert_eq!(mine, *first.get_or_insert(mine));
        assert_eq!(desk.tabs().len(), tabs);
        assert_eq!(desk.carrier(mine), Some(thread));
        assert!(matches!(&desk.thing(mine).unwrap().kind, Kind::Page { url: at, profile: Profile::Mine } if at == url));
        assert!(super::is_agents(&s.window.nova, agent));
    }
}

/// The agent has the same address open. What I press in its answer is mine all the same, and pulled into the row each of
/// both stays whose it was.
#[test]
fn a_link_that_i_press_in_an_answer_opens_as_mine_and_a_moved_page_stays_whose_it_is() {
    let mut s = Screen::new();
    let (thread, agent) = agents_side(&mut s);
    let whose = |s: &Screen, thing| super::address_of(&s.window.nova, thing).unwrap().1;
    for (n, how) in ["beside", "in the row"].into_iter().enumerate() {
        go(&mut s, thread);
        let its = "https://example.test/its";
        if n == 0 {
            s.window.nova.act(|d| assert!(d.follow(thread, its)));
        } else {
            let page = Kind::Page { url: its.into(), profile: Profile::Mine };
            s.window.nova.act(|d| d.page_as_tab(thread, page, "Its page"));
        }
        s.run(300.0);
        let mine = front(&s).unwrap();
        assert_ne!(mine, agent, "{how}");
        assert_eq!(whose(&s, mine), Profile::Mine, "{how}");
    }
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.put_down(Hold::Thing(agent), Onto::Pane(pane, Side::Right)));
    s.run(300.0);
    assert_eq!(whose(&s, agent), Profile::Agents);
}

/// Nova is not sure that I am signed in there, and asked nobody. I see the page signed out, and one press is my yes.
#[test]
fn use_my_sign_in_stands_at_an_agents_page_and_says_whose_it_has() {
    let mut s = Screen::new();
    let (thread, agent) = agents_side(&mut s);
    says(&mut s, News::Address("https://shop.example/home?code=5".into()));
    let line = |s: &Screen| s.each(".page-mine").join("");
    assert_eq!(line(&s), "");
    says(&mut s, News::HasMine(true));
    assert_eq!(line(&s), "Use my account");
    s.press(".page-mine .act");
    s.run(64.0);
    assert_eq!(did(&s, "uses "), [(thread, "shop.example true".to_owned())], "for this agent at this site");
    assert_eq!(super::signed::open_to(&s.window.nova), [("shop.example".to_owned(), Agents::Ask)], "and for no other");
    says(&mut s, News::AsPerson(true));
    assert_eq!(line(&s), "Using your account");
    s.press(".page-mine .act");
    s.run(64.0);
    assert_eq!(did(&s, "uses ").last(), Some(&(thread, "shop.example false".to_owned())));
    says(&mut s, News::AsPerson(false));
    assert_eq!(line(&s), "Use my account");
    // Where every agent may, there is nothing to press here.
    super::signed::said(&mut s.window.nova, thread, "shop.example", SiteMay::Always);
    says(&mut s, News::AsPerson(true));
    assert_eq!((line(&s), s.all(".page-mine .act").len()), ("Using your account".into(), 0));
    // Nothing of mine is there, or it is my own page.
    says(&mut s, News::AsPerson(false));
    says(&mut s, News::HasMine(false));
    assert_eq!(line(&s), "");
    assert!(super::is_agents(&s.window.nova, agent));
    let mut s = Screen::new();
    page(&mut s);
    says(&mut s, News::HasMine(true));
    assert_eq!(line(&s), "");
}

/// It asks for the very same sign-in while I press: it goes on at once, as me. About another site it goes on asking.
#[test]
fn use_my_sign_in_answers_what_the_agent_asks_about_this_site() {
    let mut s = Screen::new();
    s.asks_first();
    web(&mut s.window.nova).doors.push("shop.example".into());
    s.press("#new-tab");
    s.say("tool open {\"what\": \"https://shop.example/home\"}\ntool read {\"what\": \"$opened\"}\nsay I looked.");
    let thread = s.window.nova.here().unwrap();
    let asks =
        |s: &Screen| s.window.nova.desk.questions(thread).iter().map(|it| it.text.to_owned()).collect::<Vec<_>>();
    // The host asks only a window that has the page alive.
    s.until("its page", |s| !seen(&s.window.nova).open.is_empty());
    web(&mut s.window.nova).open.values_mut().for_each(|it| it.id = Some(ID));
    s.until("the question", |s| asks(s) == [nova_model::SIGN_INS]);
    assert_eq!(s.window.nova.desk.questions(thread)[0].why, "You're signed in to shop.example.");
    let page = *seen(&s.window.nova).open.keys().next().expect("its page");
    let goes = |s: &mut Screen, to: &str| {
        hears(s, page, News::Address(to.into()));
        hears(s, page, News::HasMine(true));
        s.press(".page-mine .act");
        s.run(64.0);
    };
    goes(&mut s, "https://bank.example/home");
    std::thread::sleep(std::time::Duration::from_millis(300));
    s.run(64.0);
    assert_eq!(asks(&s), [nova_model::SIGN_INS], "that is another site");
    goes(&mut s, "https://shop.example/home");
    s.until("it reads as me", |s| s.says(".answer").contains("2 loaves for you"));
    assert_eq!(asks(&s), [""; 0]);
    assert!(did(&s, "uses ").contains(&(thread, "shop.example true".to_owned())));
    assert_eq!(s.window.nova.desk.sign_ins(), SignIns::Ask, "my press there is for this agent, and sets nothing");
}

/// An agent comes to a site where I am signed in, and to the next one. `answer`: what I press at the first question.
fn comes_to_my_sites(s: &mut Screen, answer: &str) -> ThingId {
    s.asks_first();
    for site in ["shop.example", "bank.example"] {
        web(&mut s.window.nova).doors.push(site.into());
        super::signed::came(&mut s.window.nova, &format!("https://{site}/home"), None, vec!["sid".into()]);
    }
    s.press("#new-tab");
    let opens = |n: u32, site: &str| {
        format!(
            "tool open {{\"what\": \"https://{site}/home\"}}\ntool read {{\"what\": \"$opened\"}}\nsay I looked {n}."
        )
    };
    s.say(&opens(1, "shop.example"));
    let thread = s.window.nova.here().unwrap();
    alive(s, 1);
    s.until("the question", |s| s.window.nova.desk.questions(thread).len() == 1);
    s.run(300.0);
    assert_eq!(s.says(".question .why"), "You're signed in to shop.example.");
    presses(s, answer);
    s.until("the first is read", |s| s.says(".answer").contains("I looked 1."));
    s.say(&opens(2, "bank.example"));
    alive(s, 2);
    thread
}

/// One of the answers to a question.
fn presses(s: &mut Screen, answer: &str) {
    let node = s.all(".question button").into_iter().find(|it| s.window.ui.text_content(*it).contains(answer));
    s.press_with(node.expect("the answer"), PointerButton::Primary);
    s.run(64.0);
}

/// The host asks only a window that has the page alive.
fn alive(s: &mut Screen, many: usize) {
    s.until("its page", |s| seen(&s.window.nova).open.len() == many);
    for (n, it) in web(&mut s.window.nova).open.values_mut().enumerate() {
        it.id = it.id.or(Some(PageId(700 + n as u32)));
    }
}

/// The only question there is: with "Everywhere" no agent asks again, whatever site it comes to.
#[test]
fn one_yes_for_everywhere_is_the_last_question_about_my_sign_ins() {
    let mut s = Screen::new();
    let thread = comes_to_my_sites(&mut s, "Everywhere");
    s.until("the second is read", |s| s.says(".answer").contains("I looked 2."));
    assert!(s.window.nova.desk.questions(thread).is_empty());
    assert_eq!(s.window.nova.desk.sign_ins(), SignIns::Everywhere);
    let all = ["shop.example", "bank.example"].map(|it| (it.to_owned(), Agents::May));
    assert_eq!(super::signed::open_to(&s.window.nova), all);
    // It is the setting itself, so it is still so after a start, and is taken back there.
    let mut s = s.again();
    s.run(300.0);
    assert_eq!(s.window.nova.desk.sign_ins(), SignIns::Everywhere);
    assert!(s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "never")));
    s.run(100.0);
    let all = ["shop.example", "bank.example"].map(|it| (it.to_owned(), Agents::Never));
    assert_eq!(super::signed::open_to(&s.window.nova), all);
}

/// "This site" is for that one alone: at the next one they ask again, and the first keeps its answer.
#[test]
fn a_yes_for_this_site_opens_no_other() {
    let mut s = Screen::new();
    let thread = comes_to_my_sites(&mut s, "This site");
    s.until("the next question", |s| s.window.nova.desk.questions(thread).len() == 1);
    assert_eq!(s.window.nova.desk.questions(thread)[0].why, "You're signed in to bank.example.");
    assert_eq!(s.window.nova.desk.sign_ins(), SignIns::Ask);
    let all = [("shop.example".to_owned(), Agents::May), ("bank.example".to_owned(), Agents::Ask)];
    assert_eq!(super::signed::open_to(&s.window.nova), all);
}

/// What an earlier Nova kept has a yes for one site. It stands, and nothing else is open by it, also not where agents ask
/// before nothing: that yes was given for commands.
#[test]
fn a_yes_from_before_stands_and_widens_to_nothing() {
    let kept = r#"[{"site":"shop.example","address":"https://shop.example/","marks":["sid"],"signed":true,"agents":true},
        {"site":"bank.example","address":"https://bank.example/","marks":["sid"],"signed":true,"agents":false}]"#;
    let mut s = Screen::new();
    web(&mut s.window.nova).signed =
        super::signed::Signed::read(&[(super::signed::PIECE.to_owned(), kept.as_bytes().to_vec())]);
    s.until("the engine", |s| s.window.nova.desk.setting(nova_desk::settings::MAY).is_some());
    for may in ["Ask before commands", "Bypass"] {
        assert!(s.window.nova.act(|d| d.set(nova_desk::settings::MAY, may)));
        s.run(300.0);
        let all = [("shop.example".to_owned(), Agents::May), ("bank.example".to_owned(), Agents::Ask)];
        assert_eq!(super::signed::open_to(&s.window.nova), all, "{may}");
    }
    assert!(s.window.nova.desk.signed().is_empty(), "another window can have had another answer");
    // Taken back in any window, it does not come back by what this one kept.
    s.window.nova.act(|d| d.say_signed("shop.example", Some(false)));
    s.run(100.0);
    assert_eq!(super::signed::open_to(&s.window.nova)[0].1, Agents::Ask);
}

/// What I said of one site counts there, whatever the setting says of all.
#[test]
fn a_site_with_an_answer_of_its_own_keeps_it_whatever_the_setting_says() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for site in ["open.example", "shut.example", "other.example"] {
        super::signed::came(&mut s.window.nova, &format!("https://{site}/home"), None, vec!["sid".into()]);
    }
    websites(&mut s);
    s.run(64.0);
    s.press("#all-on");
    s.run(600.0);
    for (site, presses) in [("open.example", 1), ("shut.example", 2)] {
        s.press(&format!("[id='site-{site}'] .plug-entry"));
        for _ in 0..presses {
            s.press(&format!("[id='agents-{site}']"));
        }
    }
    let to = |s: &mut Screen, says: &str| {
        assert!(s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, says)));
        s.run(100.0);
        let all = super::signed::open_to(&s.window.nova);
        ["open.example", "shut.example", "other.example"].map(|site| all.iter().find(|it| it.0 == site).unwrap().1)
    };
    assert_eq!(to(&mut s, "Everywhere"), [Agents::May, Agents::Never, Agents::May]);
    assert!(s.says("[id='site-shut.example']").contains("Signed in, agents can't use it"));
    assert_eq!(to(&mut s, "Never"), [Agents::May, Agents::Never, Agents::Never]);
    assert_eq!(to(&mut s, "Ask"), [Agents::May, Agents::Ask, Agents::Ask]);
    // A yes for all at another site opens no closed one.
    let by = s.window.nova.desk.nova().unwrap();
    super::signed::said(&mut s.window.nova, by, "open.example", SiteMay::Everywhere);
    assert_eq!(to(&mut s, "Everywhere"), [Agents::May, Agents::Never, Agents::May]);
    // One press there takes a site back while all others stay open.
    to(&mut s, "Everywhere");
    s.press("[id='site-other.example'] .plug-entry");
    s.press("[id='agents-other.example']");
    assert_eq!(to(&mut s, "Everywhere"), [Agents::May, Agents::Never, Agents::Never]);
}

/// I let one agent in with a press though the setting says Never. It is in the list as long as it is so.
#[test]
fn what_i_let_one_agent_do_under_never_stays_when_another_site_changes() {
    let mut s = Screen::new();
    let by = page(&mut s);
    for site in ["shop.example", "bank.example"] {
        super::signed::came(&mut s.window.nova, &format!("https://{site}/home"), None, vec!["sid".into()]);
    }
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "never"));
    s.run(100.0);
    super::signed::said(&mut s.window.nova, by, "shop.example", SiteMay::Once);
    super::signed::let_agents(&mut s.window.nova, "bank.example", true);
    s.run(100.0);
    let may = |s: &Screen| super::signed::may_be(&s.window.nova, by, "shop.example");
    assert_eq!(may(&s), Agents::May);
    // The setting itself takes all of them back.
    for to in ["ask", "never"] {
        s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, to));
        s.run(100.0);
    }
    assert_eq!(may(&s), Agents::Never);
}

/// A window that was away hears all of it when it is back, and what it knew before counts no more.
#[test]
fn what_an_agent_has_with_bypass_ends_with_the_next_word_of_its_computer() {
    use nova_model::Down;
    let mut s = Screen::new();
    let by = page(&mut s);
    super::signed::came(&mut s.window.nova, "https://shop.example/home", None, vec!["sid".into()]);
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "ask"));
    s.run(100.0);
    let hears = |s: &mut Screen, road: &str, all| {
        s.window.nova.hear(road, vec![Down::Freely(all)]);
        super::signed::may_be(&s.window.nova, by, "shop.example")
    };
    let free = vec![(by, "shop.example".to_owned())];
    assert_eq!(hears(&mut s, crate::nova::HERE, free.clone()), Agents::May);
    assert_eq!(hears(&mut s, "elsewhere", vec![]), Agents::May, "another computer has no say in it");
    assert_eq!(hears(&mut s, crate::nova::HERE, vec![]), Agents::Ask);
    // What is closed to all agents stays closed.
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "never"));
    s.run(100.0);
    assert_eq!(hears(&mut s, crate::nova::HERE, free), Agents::Never);
}

/// The engine says of whoever asks whether my sign-ins are for them. Of one it says nothing of, they are not.
#[test]
fn an_agent_beside_others_or_alone_is_nobody_also_where_all_may() {
    use nova_model::{Down, PageAsk, PageWant, Up};
    let mut s = Screen::new();
    let (thread, agent) = agents_side(&mut s);
    super::signed::came(&mut s.window.nova, "https://shop.example/home", None, vec!["sid".into()]);
    web(&mut s.window.nova).doors.push("shop.example".into());
    says(&mut s, News::Address("https://shop.example/home".into()));
    assert!(s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "everywhere")));
    let mut reads = |setting: &str, person: bool, run: Option<bool>| {
        s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, setting));
        let id = uuid::Uuid::new_v4();
        let want = PageWant::Look;
        let alone = run.map(|person| nova_model::Alone { person, ..Default::default() });
        let ask =
            PageAsk { id, page: agent, by: thread, limit: 1_000, want, given: vec![], person, alone, signs_in: None };
        s.window.nova.hear(crate::nova::HERE, vec![Down::Page(ask)]);
        let answer = |s: &Screen| {
            s.window.nova.asked.iter().find_map(|up| match up {
                Up::Paged { id: of, answer } if *of == id => Some((answer.text.clone(), answer.signed.clone())),
                _ => None,
            })
        };
        s.until("an answer", |s| answer(s).is_some());
        answer(&s).unwrap()
    };
    let (you, nobody) = (("2 loaves for you".to_owned(), None), ("Loaves for nobody".to_owned(), None));
    assert_eq!(reads("everywhere", true, None), you);
    assert_eq!(reads("everywhere", false, None), nobody, "and nobody is asked");
    // Nobody sits at the run of a routine. It has what my setting gives to agents, and never stays never.
    assert_eq!(reads("everywhere", false, Some(true)), you);
    assert_eq!(reads("everywhere", false, Some(false)), nobody, "a guest is there");
    assert_eq!(reads("never", false, Some(true)), nobody);
    assert_eq!(
        reads("ask", false, Some(true)),
        (String::new(), Some("shop.example".into())),
        "the engine leaves it out"
    );
}

/// A routine reads a page of mine, begun by a press, with nobody at its session. Gives what Nova says of it.
fn a_routine_reads_my_page(s: &mut Screen, setting: &str) -> ThingId {
    s.asks_first();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    web(&mut s.window.nova).doors.push("shop.example".into());
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, setting));
    let words = "Every day at 8: tool open {\"what\": \"https://shop.example/home\"}\ntool read {\"what\": \"$opened\"}\n\
                 say Two loaves are on their way.";
    assert!(s.window.nova.act(|d| d.add_routine(words)));
    s.until("the engine has it", |s| s.window.nova.desk.routines().first().is_some_and(|it| it.rev > 0));
    let id = s.window.nova.desk.routines()[0].id;
    s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::AsYou { id, on: true }));
    s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::Now { id }));
    alive(s, 1);
    let over = |s: &Screen| s.window.nova.desk.routines()[0].runs.first().is_some_and(|it| it.took.is_some());
    s.until("the run is over", over);
    let nova = s.window.nova.desk.nova().unwrap();
    assert!(s.window.nova.desk.questions(nova).is_empty(), "nobody is asked");
    go(s, nova);
    s.until("its result", |s| s.says(".answer").contains("Two loaves are on their way."));
    nova
}

#[test]
fn a_routine_reads_my_page_as_me_or_says_that_it_did_not() {
    let mut s = Screen::new();
    a_routine_reads_my_page(&mut s, "everywhere");
    assert!(!s.says(".answer").contains("Left out"), "{}", s.says(".answer"));
    let mut s = Screen::new();
    a_routine_reads_my_page(&mut s, "ask");
    let left = "Left out: your sign-in at shop.example, because agents ask first there.";
    assert!(s.says(".answer").contains(left), "{}", s.says(".answer"));
}

/// What a run left out, in the talk with Nova and at its routine: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_a_routine_left_out() {
    for (look, name) in [("night", "night"), ("ultra", "ultra-dark")] {
        for wide in [1440.0, 480.0] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.window.nova.act(|d| d.set("frame", look));
            a_routine_reads_my_page(&mut s, "ask");
            s.run(2_500.0);
            s.still(&format!("routine-left-out-talk-{name}-{wide}"));
            crate::control::to(&mut s.window.nova, nova_desk::Where::Routines);
            s.run(1_500.0);
            s.still(&format!("routine-left-out-list-{name}-{wide}"));
        }
    }
}

/// What a person sees of a routine that stopped before "Answer", its switch, and the setting that keeps it from their sign-ins:
/// `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_routine_that_did_not_send() {
    let what = "Read my new orders at shop.example and answer the customers who wait.";
    let does = "tool open {\"what\": \"https://shop.example/orders\"}\n\
                tool read {\"what\": \"$opened\"}\n\
                tool run {\"page\": \"$opened\", \"program\": \"press(\\\"Answer\\\")\"}\n\
                say Three new orders since yesterday. Two can go out today. For the third a jar of honey is missing, \
                and the customer waits for your answer.";
    let mut s = super::look_tests::starts(|data| {
        std::fs::write(data.join("plays.json"), serde_json::json!({ what: does }).to_string()).unwrap();
    });
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.nova.act(|d| d.set("frame", "night"));
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    web(&mut s.window.nova).doors.push("shop.example".into());
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "everywhere"));
    assert!(s.window.nova.act(|d| d.add_routine(&format!("Every day at 8: {what}"))));
    s.until("the engine has it", |s| s.window.nova.desk.routines().first().is_some_and(|it| it.rev > 0));
    let id = s.window.nova.desk.routines()[0].id;
    s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::AsYou { id, on: true }));
    s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::Now { id }));
    alive(&mut s, 1);
    s.until("over", |s| s.window.nova.desk.routines()[0].runs.first().is_some_and(|it| it.took.is_some()));
    let nova = s.window.nova.desk.nova().unwrap();
    go(&mut s, nova);
    s.until("its result", |s| s.says(".answer").contains("Left out: press \"Answer\" at shop.example."));
    s.run(2_500.0);
    s.still("routine-1-message");
    crate::control::to(&mut s.window.nova, nova_desk::Where::Routines);
    s.run(1_500.0);
    s.press(&format!("#itself-{id}"));
    s.run(1_500.0);
    let row = s.one(&format!("#as-you-{id}"));
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.still("routine-2-routine");
    s.press("#settings");
    s.run(2_500.0);
    let row = s.one("#sign-ins-everywhere");
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.still("routine-3-setting");
}

/// The question and the setting: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_yes_for_my_sign_ins() {
    for (look, name) in [("night", "night"), ("ultra", "ultra-dark")] {
        for wide in [1440.0, 480.0] {
            let mut s = Screen::new();
            s.asks_first();
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.window.nova.act(|d| d.set("frame", look));
            web(&mut s.window.nova).doors.push("shop.example".into());
            s.press("#new-tab");
            s.say(
                "tool open {\"what\": \"https://shop.example/home\"}\ntool read {\"what\": \"$opened\"}\nsay I looked.",
            );
            let thread = s.window.nova.here().unwrap();
            alive(&mut s, 1);
            s.until("the question", |s| s.window.nova.desk.questions(thread).len() == 1);
            s.run(2_500.0);
            s.still(&format!("sign-ins-question-{name}-{wide}"));
            s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "everywhere"));
            s.sheet("browser");
            s.run(2_500.0);
            let row = s.one("#sign-ins-everywhere");
            s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
            s.run(300.0);
            s.still(&format!("sign-ins-setting-{name}-{wide}"));
        }
    }
}

/// An agent came to a form at which a password is kept, and wants to be signed in.
fn wants_to_sign_in(wide: f32) -> (Screen, ThingId) {
    let what = "Look whether there are new orders at Tidepool.";
    let does = "tool open {\"what\": \"https://tidepool.example/orders\"}\n\
                tool run {\"page\": \"$opened\", \"program\": \"signIn()\"}\n\
                say Two orders are new since yesterday. Both can go out today.";
    let mut s = super::look_tests::starts(|data| {
        std::fs::write(data.join("plays.json"), serde_json::json!({ what: does }).to_string()).unwrap();
    });
    s.window.ui.set_viewport(wide, 900.0, 2.0);
    s.asks_first();
    web(&mut s.window.nova).doors.push("tidepool.example".into());
    super::signed::logins(&mut s.window.nova)
        .keep("https://tidepool.example", "orders@honeyjar.example", Secret::new("made-up-word".into()))
        .unwrap();
    s.press("#new-tab");
    s.say(what);
    let thread = s.window.nova.here().unwrap();
    alive(&mut s, 1);
    s.until("the question", |s| s.window.nova.desk.questions(thread).len() == 1);
    s.run(2_500.0);
    (s, thread)
}

#[test]
fn i_say_in_the_talk_whether_an_agent_is_signed_in() {
    let (mut s, thread) = wants_to_sign_in(1440.0);
    let says = s.text();
    assert!(says.contains("Sign in to tidepool.example for Claude Code?"), "{says}");
    assert!(says.contains("As orders@honeyjar.example. It never sees the password."), "{says}");
    assert_eq!(s.each(".question-answers .act"), ["Once", "Always here", "No"]);
    let once = s.all(".question-answers .act")[0];
    s.press_with(once, stencil_ui::PointerButton::Primary);
    s.until("it goes on", |s| s.text().contains("Both can go out today"));
    s.run(1_000.0);
    // As whom is not in there, for others can read it.
    let says = s.text();
    assert!(says.contains("Signed in to tidepool.example.") && !says.contains("as orders@"), "{says}");
    assert!(s.window.nova.desk.questions(thread).is_empty() && !s.text().contains("made-up-word"));
}

/// The question, and the line that stays of it: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_sign_in_for_an_agent() {
    for look in ["night", "ultra"] {
        for wide in [1440.0, 480.0] {
            let (mut s, _) = wants_to_sign_in(wide);
            s.window.nova.act(|d| d.set("frame", look));
            s.run(1_000.0);
            s.still(&format!("vault-5-asks-{look}-{wide}"));
            let once = s.all(".question-answers .act")[0];
            s.press_with(once, stencil_ui::PointerButton::Primary);
            s.until("it goes on", |s| s.text().contains("Both can go out today"));
            s.run(2_500.0);
            s.still(&format!("vault-5-signed-in-{look}-{wide}"));

            // Their passwords are locked, and the yes came from a phone perhaps.
            let (mut s, _) = wants_to_sign_in(wide);
            s.window.nova.act(|d| d.set("frame", look));
            web(&mut s.window.nova).signed.hello_stands = Some(vec![]);
            s.press_with(s.all(".question-answers .act")[0], stencil_ui::PointerButton::Primary);
            s.until("where to go", |s| s.text().contains(&format!("Waiting for {HELLO} on ")));
            s.run(2_500.0);
            s.still(&format!("vault-5-locked-{look}-{wide}"));
        }
    }
}

#[test]
fn my_search_from_an_agents_page_opens_in_my_own_tab() {
    let mut s = Screen::new();
    let (_, agent) = agents_side(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    says(&mut s, News::Looks("sea salt".into()));
    let search = front(&s).expect("the search opened");
    let desk = &s.window.nova.desk;
    assert_ne!(agent, search);
    assert!(matches!(desk.thing(search).unwrap().kind, Kind::Page { profile: Profile::Mine, .. }));
    assert_eq!(desk.tabs().len(), tabs + 1);
    assert_eq!(desk.carrier(search), None);
    assert!(super::is_agents(&s.window.nova, agent));
}

#[test]
fn nothing_of_an_agents_page_comes_up_in_front_of_me() {
    let mut s = Screen::new();
    let (thread, _) = at_work(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    let opened = || News::Opened { page: PageId(8), address: "https://example.test/more".into(), behind: false };
    says(&mut s, opened());
    assert_eq!((s.window.nova.desk.tabs().len(), s.window.nova.here()), (tabs, Some(thread)));
    // Beside the thread, where its question can be seen while I type.
    let kind = Kind::Page { url: "https://example.test/its".into(), profile: Profile::Agents };
    let n = &mut s.window.nova;
    let beside = n.act(|d| d.start_beside(thread, kind, "Its page"));
    web(n).open.values_mut().for_each(|p| p.id = None);
    let page = Page { id: Some(ID), held: Holder::Agent(thread.0), ..Page::new("https://example.test/its".into()) };
    web(n).open.insert(beside, page);
    go(&mut s, thread);
    let asks = Dialog { words: "Your name?".into(), choice: true, text: Some(String::new()) };
    says(&mut s, News::Asks(Some(asks)));
    assert!(s.says(".page-asks").contains("Your name?") && s.window.nova.here() == Some(thread), "{}", s.text());
    s.types("mine");
    assert_eq!(s.window.nova.desk.paper(thread).text, "mine", "what I type stays in the box");
    let tools = |s: &Screen| {
        let tab = s.window.nova.desk.tab().unwrap();
        tab.tools(tab.tooled_panes()[0]).len()
    };
    says(&mut s, News::Held(Holder::Person));
    says(&mut s, opened());
    // Beside a talk its new window is the next of the tools there, and no tab on the strip.
    assert_eq!((tools(&s), s.window.nova.desk.tabs().len()), (2, tabs), "what I press opens as always");
}

#[test]
fn a_question_of_my_page_is_answered_with_the_keys() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Asks(Some(Dialog { words: "Your name?".into(), choice: true, text: Some("old".into()) })));
    assert_eq!(keyboard(&s), None);
    let field = s.one(".page-reply");
    assert_eq!(s.window.ui.input_value(field), "old", "what the page wrote there");
    s.types("new");
    assert_eq!(s.window.ui.input_value(field), "new", "what stood there is typed over");
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    assert!(it(&s, thing).asks.is_none() && s.all(".page-asks").is_empty());
    assert_eq!(keyboard(&s), Some(thing));
}

/// One that only wants a yes or a no has no field, so no key answers it.
#[test]
fn a_question_of_my_page_is_answered_with_a_press() {
    for button in ["#page-yes", "#page-no"] {
        let mut s = Screen::new();
        let thing = page(&mut s);
        says(&mut s, News::Asks(Some(Dialog { words: "Leave this page?".into(), choice: true, text: None })));
        s.press(button);
        s.run(48.0);
        assert!(it(&s, thing).asks.is_none() && s.all(".page-asks").is_empty(), "{button}: {}", s.text());
    }
}

#[test]
fn links_open_behind_the_page_one_after_the_other() {
    let mut s = Screen::new();
    let here = page(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    for i in 1..4 {
        let address = format!("https://example.test/{i}");
        says(&mut s, News::Opened { page: PageId(10 + i), address, behind: true });
        assert_eq!((s.window.nova.desk.tabs().len(), front(&s)), (tabs + i as usize, Some(here)));
    }
    says(&mut s, News::Opened { page: PageId(20), address: "https://example.test/9".into(), behind: false });
    assert_ne!(front(&s), Some(here), "a press without Ctrl goes there");
}

#[test]
fn a_link_in_a_page_uses_one_tab_and_shift_brings_it_in_front() {
    let mut s = Screen::new();
    let here = page(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    let address = "https://example.test/elsewhere";
    for _ in 0..2 {
        says(&mut s, News::Link { address: address.into(), front: false });
        assert_eq!((s.window.nova.desk.tabs().len(), front(&s)), (tabs + 1, Some(here)));
    }
    says(&mut s, News::Link { address: address.into(), front: true });
    assert_eq!(s.window.nova.desk.tabs().len(), tabs + 1);
    assert_eq!(super::address_of(&s.window.nova, front(&s).unwrap()).unwrap().0, address);
    assert!(super::address_of(&s.window.nova, here).unwrap().0.ends_with("/start"));
}

/// Cmd and Enter in the address, as in every browser.
#[test]
fn an_address_that_is_typed_opens_with_cmd_in_a_tab_behind() {
    let mut s = Screen::new();
    let here = page(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    s.press(".pane.on .page-address");
    s.run(48.0);
    s.key(Key::Char('a'), stencil_ui::Modifiers { primary: true, ..Default::default() });
    s.types("example.test/other");
    s.key(Key::Enter, stencil_ui::Modifiers { primary: true, ..Default::default() });
    s.run(100.0);
    assert_eq!((s.window.nova.desk.tabs().len(), front(&s)), (tabs + 1, Some(here)));
    assert!(
        super::address_of(&s.window.nova, here).unwrap().0.contains("example.test/start"),
        "the page stays where it was"
    );
}

#[test]
fn an_agent_gets_no_page_with_my_sign_ins() {
    let mut s = Screen::new();
    let mine = page(&mut s);
    assert!(super::address_of(&s.window.nova, mine).is_some() && !super::is_agents(&s.window.nova, mine));
}

#[test]
fn a_video_has_the_whole_screen_until_i_go_somewhere_else() {
    let mut s = Screen::new();
    let (_, page) = at_work(&mut s);
    go(&mut s, page);
    let whole = |s: &mut Screen| {
        let node = s.one(".pane.on .page-lies");
        s.rect(node) == [0.0, 0.0, 1440.0, 900.0]
    };
    says(&mut s, News::Full(true));
    assert!(!whole(&mut s), "an agent takes no screen");
    says(&mut s, News::Held(Holder::Person));
    says(&mut s, News::Full(true));
    assert!(whole(&mut s));
    says(&mut s, News::Full(false));
    assert!(!whole(&mut s));
    says(&mut s, News::Full(true));
    s.key(Key::Char('k'), CTRL);
    s.run(48.0);
    assert!(!whole(&mut s), "what is looked for needs the window");
}

/// A page could draw anything there itself, also the window of a bank.
#[test]
fn whose_page_fills_the_screen_stands_there_for_three_seconds() {
    let mut s = Screen::new();
    let page = page(&mut s);
    go(&mut s, page);
    says(&mut s, News::Address("blob:https://film.example/0b1c".into()));
    says(&mut s, News::Full(true));
    assert_eq!(s.says(".page-whose"), "film.example fills the screenPress Esc to leave");
    s.run(200.0);
    let [x, y, w, _] = s.rect(s.one(".page-whose .floats"));
    assert!(y == 16.0 && (x + w / 2.0 - 720.0).abs() < 1.0, "in the middle at the top: {x} {y} {w}");
    s.shots("page-whose", &[(1440.0, 900.0)], 200.0);
    s.run(2_300.0);
    assert_eq!(s.all(".page-whose:not(.goes)").len(), 1);
    s.run(800.0);
    assert!(s.all(".page-whose").is_empty());
    says(&mut s, News::Full(false));
    says(&mut s, News::Full(true));
    assert_eq!(s.all(".page-whose").len(), 1, "each time");
    says(&mut s, News::Full(false));
    assert!(s.all(".page-whose").is_empty());
}

// Where one is signed in.

pub(super) const DOOR: &str = "https://shop.example";

fn offers(s: &mut Screen, name: &str) {
    says(s, News::Offers(Some(Offer { origin: DOOR.into(), name: name.into(), other: false })));
}

pub(super) fn signed(s: &mut Screen) {
    says(
        s,
        News::Signed {
            address: "https://www.shop.example/home?me=ada".into(),
            door: Some(DOOR.into()),
            marks: vec!["sid".into()],
        },
    );
}

pub(super) fn forms(s: &mut Screen, names: &[&str]) {
    says(s, News::SignIn(Some(Form { origin: DOOR.into(), names: names.iter().map(|n| (*n).to_owned()).collect() })));
}

/// Six sites, and two of them threw the person out.
fn many_sites(s: &mut Screen) {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for site in ["bank", "bread", "mail", "news", "salt", "shop"] {
        super::signed::came(&mut s.window.nova, &format!("https://{site}.example/home"), None, vec!["sid".into()]);
    }
    for site in ["bank.example", "shop.example"] {
        super::signed::stands(&mut s.window.nova, site, false);
    }
}

/// Each site that has a picture in the folder of the pictures, as `bank.png`, has it as its sign.
fn have_signs(s: &mut Screen) {
    let Some(folder) = std::env::var_os("NOVA_PICTURES") else { return };
    let known = &mut web(&mut s.window.nova).known;
    for site in ["bank", "bread", "mail", "news", "salt", "shop"] {
        let Ok(png) = std::fs::read(std::path::Path::new(&folder).join(format!("{site}.png"))) else { continue };
        for address in [format!("https://{site}.example/home"), format!("https://www.{site}.example/orders")] {
            known.came(&address, site, crate::nova::now());
            known.has_icon(&address, &png);
        }
    }
}

/// "If it's on it's on, out of sight. It should be like login, bring my browser, keep it a check mark."
#[test]
fn the_list_of_sites_shows_what_needs_somebody_and_the_rest_is_one_line() {
    let mut s = Screen::new();
    many_sites(&mut s);
    s.press("#connections");
    s.run(300.0);
    assert!(s.says("#websites").contains("2 signed out"), "{}", s.says("#websites"));
    s.press("#websites");
    s.run(300.0);
    let rows = |s: &Screen| s.each(".plug-sites [id^='site-'] .plug-what b");
    assert_eq!(rows(&s), ["bank.example", "shop.example"]);
    assert_eq!(s.says("#all-on .plug-what"), "4 more are on");
    s.press("#all-on");
    s.run(600.0);
    assert_eq!(
        rows(&s),
        ["bank.example", "shop.example", "bread.example", "mail.example", "news.example", "salt.example"]
    );
    let on = "[id='site-mail.example']";
    assert_eq!(s.says(&format!("{on} .plug-line")), "mail.example", "a check mark, no button and no sentence");
    assert_eq!(s.all(&format!("{on} .plug-end.good .ico")).len(), 1);
    // Who wants to be out there is not told again.
    s.press("[id='site-bank.example'] .plug-entry");
    s.press("[id='site-bank.example'] [data-does=stays-out]");
    s.run(600.0);
    assert!(s.all("[id='site-bank.example']").is_empty());
    s.home();
    assert!(s.says("#websites").contains("1 signed out"), "{}", s.says("#websites"));
    s.press("#websites");
    s.run(300.0);
    // All are in again: one line.
    s.press("#all-on");
    s.run(600.0);
    for site in ["bank.example", "shop.example"] {
        super::signed::stands(&mut s.window.nova, site, true);
    }
    s.window.nova.act(|_| ());
    s.run(300.0);
    assert!(rows(&s).is_empty());
    assert_eq!(s.says("#all-on .plug-what"), "6 are on");
    s.home();
    assert!(!s.says("#websites").contains("signed out"));
}

/// "The UX isn't that easy for adding new websites and pasting something in simply." One field: paste or type, Enter, there.
#[test]
fn a_site_is_added_with_one_field() {
    const FIELD: &str = "#site-adds";
    let mut s = Screen::new();
    many_sites(&mut s);
    websites(&mut s);
    let goes = |s: &mut Screen, words: &str| {
        s.press(FIELD);
        s.types(words);
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
        let url = address_of(s, front(s).expect("its page is in front"));
        s.press("#connections");
        s.run(300.0);
        assert_eq!(s.typed(FIELD), "", "ready for the next one");
        url
    };
    assert_eq!(goes(&mut s, " https://shop.example/orders?page=2 "), "https://shop.example/orders?page=2");
    assert_eq!(goes(&mut s, "tea.example.com"), "https://tea.example.com");
    assert_eq!(goes(&mut s, "YouTube"), "https://youtube.com/");
    assert_eq!(goes(&mut s, "hugging face"), "https://huggingface.co/");
    // Here it is the name of a site and no word.
    assert_eq!(goes(&mut s, "box"), "https://box.com/");
    assert!(goes(&mut s, "bread near me").contains("bread"), "what is no site is looked for");
}

fn address_of(s: &Screen, thing: ThingId) -> String {
    match &s.window.nova.desk.thing(thing).unwrap().kind {
        Kind::Page { url, .. } => url.clone(),
        kind => panic!("{kind:?}"),
    }
}

/// The same where nobody has a site yet, and in the line of an address.
#[test]
fn the_name_of_a_well_known_site_leads_there_wherever_one_types_it() {
    let mut s = Screen::new();
    s.press("#connections");
    s.run(300.0);
    for (words, says) in [("tea.example.com", "Open tea.example.com"), ("youtube", "Open YouTube")] {
        s.every();
        s.press("#connect");
        s.instead(words);
        s.run(100.0);
        assert_eq!(s.says("#connect-go"), says);
    }
    s.press("#connect-go");
    s.run(300.0);
    let thing = front(&s).expect("its page is in front");
    assert_eq!(address_of(&s, thing), "https://youtube.com/");
    let said = |s: &Screen| s.each(".page-offers .goes-first");
    page(&mut s);
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    s.instead("reddit");
    s.run(48.0);
    assert_eq!(said(&s)[0], "Reddit");
    // A word that one also looks for stays one, and the site stands beside it.
    s.instead("monday");
    s.run(48.0);
    assert_eq!(said(&s)[..2], ["Search Google", "monday"]);
}

/// The press in the list is the same as the one on its page.
#[test]
fn sign_in_in_the_list_fills_in_what_is_kept() {
    let mut s = Screen::new();
    many_sites(&mut s);
    websites(&mut s);
    s.run(300.0);
    s.press("[id='site-shop.example'] [aria-label='Sign in to shop.example']");
    let thing = front(&s).unwrap();
    is_numbered(&mut s, thing);
    came(&mut s, "Sign in");
    forms(&mut s, &["ada"]);
    assert_eq!(super::did(&s.window.nova).last().unwrap(), &(thing, "fill ada".to_owned()));
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the list of sites with two that need somebody.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_the_list_of_sites() {
    let mut s = Screen::new();
    many_sites(&mut s);
    have_signs(&mut s);
    websites(&mut s);
    for look in ["ultra", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for name in ["folded", "open"] {
            s.over_nothing();
            s.shots(&format!("4-{name}-{look}"), &[(1440.0, 900.0), (600.0, 800.0)], 600.0);
            if !s.all("#all-on").is_empty() {
                s.press("#all-on");
            }
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the list where nothing seals what is kept, and one site of it.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_a_list_that_nothing_seals() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    hello(&mut s, [Hello::NotThere]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    websites(&mut s);
    let wide = [(1440.0, 900.0), (600.0, 800.0)];
    for look in ["ultra", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.over_nothing();
        s.shots(&format!("5-nothing-seals-{look}"), &wide, 600.0);
    }
    s.press("[id='site-shop.example'] .plug-entry");
    s.over_nothing();
    s.shots("5-nothing-seals-open", &wide, 600.0);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: where one adds a site.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_adding_a_site() {
    let mut s = Screen::new();
    many_sites(&mut s);
    have_signs(&mut s);
    let wide = [(1440.0, 900.0), (600.0, 800.0)];
    websites(&mut s);
    for look in ["ultra", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.press("#connections");
        s.run(300.0);
        s.press("#site-adds");
        s.instead("youtube");
        s.shots(&format!("3-list-{look}"), &wide, 600.0);
        s.instead("");
        new_page(&mut s);
        s.types("youtube");
        s.shots(&format!("3-new-{look}"), &wide, 600.0);
        s.instead("");
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: a site that threw the person out.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_a_site_that_wants_a_new_sign_in() {
    let mut s = Screen::new();
    page(&mut s);
    says(&mut s, News::Address("https://www.shop.example/orders".into()));
    signed(&mut s);
    came_with_its_name(&mut s, "Your orders");
    have_signs(&mut s);
    let sign = std::env::var_os("NOVA_PICTURES").map(|it| std::path::Path::new(&it).join("shop.png"));
    says(&mut s, News::Icon(sign.and_then(|it| std::fs::read(it).ok())));
    for quiet in [true, false] {
        thrown_out(&mut s);
        web(&mut s.window.nova).signed.all[0].quiet_for_a_test(quiet);
        for look in ["ultra", "night"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.over_nothing();
            s.shots(
                &format!("2-{}-{look}", if quiet { "before" } else { "after" }),
                &[(1440.0, 900.0), (600.0, 700.0)],
                600.0,
            );
        }
    }
}

/// The site threw the person out: what says that they are in is gone.
fn thrown_out(s: &mut Screen) {
    super::signed::stands(&mut s.window.nova, "shop.example", false);
    says(s, News::Loaded { ok: true });
    s.run(300.0);
}

fn went(s: &Screen) -> Vec<String> {
    super::did(&s.window.nova).iter().filter(|it| it.1.starts_with("go ")).map(|it| it.1.clone()).collect()
}

/// "The UX isn't that easy as well for relogging into websites." One heard of it only in Connections.
#[test]
fn a_site_that_wants_a_new_sign_in_says_so_on_its_page_and_in_its_tab_and_one_press_leads_there() {
    const AGAIN: &str = ".page-sign [aria-label='Sign in to shop.example again']";
    let mut s = Screen::new();
    page(&mut s);
    says(&mut s, News::Address("https://www.shop.example/login".into()));
    forms(&mut s, &[]);
    signed(&mut s);
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://www.shop.example/orders".into()));
    came(&mut s, "Orders");
    assert!(s.all(AGAIN).is_empty() && s.all(".tab-out").is_empty(), "one is in");
    thrown_out(&mut s);
    assert!(s.says(".page-sign").contains("You're signed out of shop.example"), "{}", s.says(".page-sign"));
    assert_eq!(s.all(".tab-out").len(), 1);
    s.press(AGAIN);
    assert_eq!(went(&s), ["go https://www.shop.example/login"], "where its form stood");
    // The form is there, and the one sign-in that is kept goes in with the same press.
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://www.shop.example/login".into()));
    came(&mut s, "Sign in");
    forms(&mut s, &["ada"]);
    assert_eq!(super::did(&s.window.nova).last().unwrap().1, "fill ada");
    assert!(s.all(".page-sign").is_empty(), "nothing to press while it goes in");
    signed(&mut s);
    s.run(300.0);
    assert!(s.all(AGAIN).is_empty() && s.all(".tab-out").is_empty(), "it goes by itself");
}

#[test]
fn with_two_sign_ins_one_chooses_and_without_one_the_form_is_enough() {
    let out = || {
        let mut s = Screen::new();
        page(&mut s);
        says(&mut s, News::Address("https://www.shop.example/orders".into()));
        signed(&mut s);
        thrown_out(&mut s);
        s.press(".page-sign [aria-label^='Sign in to '][aria-label$=' again']");
        says(&mut s, News::Loading);
        says(&mut s, News::Address("https://www.shop.example/home".into()));
        came(&mut s, "Sign in");
        s
    };
    let fills = |s: &Screen| super::did(&s.window.nova).iter().filter(|it| it.1.starts_with("fill")).count();
    let mut s = out();
    forms(&mut s, &["ada", "bob"]);
    assert_eq!((fills(&s), s.all(".page-sign [aria-label^='Sign in as']").len()), (0, 2));
    let mut s = out();
    forms(&mut s, &[]);
    assert_eq!((fills(&s), s.all(".page-sign").len()), (0, 0));
}

/// What is kept goes in only where the press leads to, and not wherever one goes afterwards.
#[test]
fn a_press_for_one_site_fills_in_nothing_at_another() {
    let mut s = Screen::new();
    page(&mut s);
    says(&mut s, News::Address("https://www.shop.example/orders".into()));
    signed(&mut s);
    thrown_out(&mut s);
    s.press(".page-sign [aria-label^='Sign in to '][aria-label$=' again']");
    // It has no form there any more, and the person goes on.
    for address in ["https://www.shop.example/home", "https://bread.example/"] {
        says(&mut s, News::Loading);
        says(&mut s, News::Address(address.into()));
        came(&mut s, "Hello");
    }
    let form = |origin: &str| News::SignIn(Some(Form { origin: origin.into(), names: vec!["ada".into()] }));
    says(&mut s, form("https://bread.example"));
    let fills = |s: &Screen| super::did(&s.window.nova).iter().filter(|it| it.1.starts_with("fill")).count();
    assert_eq!(
        (fills(&s), s.all(".page-sign [aria-label^='Sign in as']").len()),
        (0, 1),
        "one press more, for that site"
    );
    // Nor when they come back later.
    says(&mut s, News::SignIn(None));
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://www.shop.example/login".into()));
    came(&mut s, "Sign in");
    forms(&mut s, &["ada"]);
    assert_eq!(fills(&s), 0);
}

/// Who wants to be out there is not asked at each page, and the next sign-in begins anew.
#[test]
fn who_stays_signed_out_says_so_once() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Address("https://www.shop.example/orders".into()));
    signed(&mut s);
    thrown_out(&mut s);
    s.press(".page-sign [aria-label='Not now']");
    says(&mut s, News::Loading);
    came(&mut s, "Orders");
    s.run(300.0);
    assert!(s.all(".page-sign").is_empty() && s.all(".tab-out").is_empty());
    signed(&mut s);
    thrown_out(&mut s);
    assert_eq!(s.all(".page-sign").len(), 1);
    // Signed out in Nova itself, and a page of an agent.
    signed(&mut s);
    super::signed::signs_out(&mut s.window.nova, "shop.example");
    says(&mut s, News::Loading);
    came(&mut s, "Orders");
    assert!(s.all(".page-sign").is_empty(), "they pressed that");
    signed(&mut s);
    thrown_out(&mut s);
    is_numbered(&mut s, thing).held = Holder::Agent(uuid::Uuid::nil());
    says(&mut s, News::Title("Orders".into()));
    assert!(s.all(".page-sign").is_empty());
}

#[test]
fn a_sign_in_is_offered_once_and_no_is_no() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    signed(&mut s);
    offers(&mut s, "ada");
    assert!(s.says(".page-sign").contains("Save password for ada on shop.example?"), "{}", s.says(".page-sign"));
    says(&mut s, News::Held(Holder::Agent(uuid::Uuid::from_u128(1))));
    assert!(s.all(".page-sign").is_empty(), "an agent has the page: nothing is asked meanwhile");
    says(&mut s, News::Held(Holder::Nobody));
    s.press(".page-sign .page-does");
    assert!(s.all(".page-sign").is_empty());
    offers(&mut s, "bob");
    s.press(".page-sign .page-way:not(.page-does)");
    offers(&mut s, "bob");
    assert!(s.all(".page-sign").is_empty() && it(&s, thing).offer.is_none(), "it does not ask here again");
}

#[test]
fn a_key_fills_in_and_with_two_it_goes_to_them() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    forms(&mut s, &[]);
    assert!(s.all(".page-sign").is_empty(), "nobody is kept for it");
    forms(&mut s, &["ada", "bob"]);
    assert_eq!(s.all(".page-sign .page-way").len(), 2);
    assert_eq!(keyboard(&s), Some(thing), "the page keeps the keyboard");
    let shift = Modifiers { shift: true, ..CTRL };
    s.key(Key::Char('l'), shift);
    s.run(48.0);
    assert_eq!(keyboard(&s), None);
    assert!(s.all(".page-sign .page-way:focus").len() == 1);
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert!(s.all(".page-sign").is_empty());
    assert_eq!(keyboard(&s), Some(thing), "Escape gives it back");
    forms(&mut s, &["ada"]);
    s.key(Key::Char('l'), shift);
    s.run(48.0);
    assert!(s.all(".page-sign").is_empty(), "one is filled in at once");
    assert!(!s.window.ui.query_all(".page-types").is_ok_and(|all| !all.is_empty()), "and the address is not typed");
}

fn forms_at(s: &mut Screen, origin: &str) {
    says(s, News::SignIn(Some(Form { origin: origin.into(), names: vec!["ada".into()] })));
    s.run(300.0);
}

const MORE: &str = ".page-sign [aria-label=More]";
const PANE_MORE: &str = ".pane.on button[id^=more-][aria-label=More]";

/// One press, no question, and a way back for a moment.
#[test]
fn a_site_where_i_want_nothing_filled_in_offers_nothing_and_undo_has_it_back() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    forms_at(&mut s, DOOR);
    s.press(MORE);
    s.run(300.0);
    s.choose("Turn off for this site");
    s.run(300.0);
    assert!(s.all(".page-sign").is_empty());
    assert_eq!(s.window.nova.note(), Some("Autofill is off for shop.example"));
    // The key for it does nothing there either.
    s.key(Key::Char('l'), Modifiers { shift: true, ..CTRL });
    s.run(48.0);
    let filled = |s: &Screen| super::seen(&s.window.nova).did.iter().any(|it| it.1.starts_with("fill "));
    assert!(!filled(&s));
    s.press("#note-undo");
    s.run(300.0);
    assert_eq!(s.all(".page-sign").len(), 1, "it is there again");
    s.press(MORE);
    s.run(300.0);
    s.choose("Turn off for this site");
    // All of the site, in another page and after a start too.
    forms_at(&mut s, "https://mail.shop.example");
    assert!(s.all(".page-sign").is_empty());
    forms_at(&mut s, "https://other.example");
    assert_eq!(s.all(".page-sign").len(), 1);
    let file = s.window.nova.data.join("window/fills");
    s.until("it is written down", |_| std::fs::read_to_string(&file).is_ok_and(|it| it.contains("shop.example")));
    let mut s = s.again();
    page(&mut s);
    forms_at(&mut s, DOOR);
    assert!(s.all(".page-sign").is_empty());
    assert!(it(&s, thing).offer.is_none());
}

#[test]
fn one_address_of_a_site_can_be_left_out_alone() {
    let mut s = Screen::new();
    page(&mut s);
    forms_at(&mut s, DOOR);
    s.press(MORE);
    s.run(300.0);
    assert!(!s.says(".pop").contains("Turn off for shop.example"), "that is the same");
    s.key(Key::Escape, PLAIN);
    forms_at(&mut s, "https://mail.shop.example");
    s.press(MORE);
    s.run(300.0);
    s.choose("Turn off for mail.shop.example");
    s.run(300.0);
    assert!(s.all(".page-sign").is_empty());
    forms_at(&mut s, "https://www.shop.example");
    assert_eq!(s.all(".page-sign").len(), 1);
}

/// Hello can stand there for a while, and what it was asked for comes after that.
#[test]
fn nothing_is_filled_in_when_it_was_switched_off_while_hello_asked() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Address(format!("{DOOR}/in")));
    forms_at(&mut s, DOOR);
    super::fills::leaves_out(&mut s.window.nova, "shop.example");
    super::signed::sign_in(&mut s.window.nova, thing, "ada", |_, _| {});
    assert!(did(&s, "fill ").is_empty());
    says(&mut s, News::Address("https://other.example/in".into()));
    super::signed::sign_in(&mut s.window.nova, thing, "ada", |_, _| {});
    assert_eq!(did(&s, "fill ").len(), 1, "elsewhere it is");
}

/// The menu of the page has it, with its tick, so that it can be switched on where one is.
#[test]
fn the_menu_of_the_page_switches_it_off_and_on() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    says(&mut s, News::Address("https://mail.shop.example/in".into()));
    let line = |s: &Screen| super::fills::here(&s.window.nova, thing).is_some();
    assert!(!line(&s), "nothing is kept for it, so nothing can be filled in");
    for there in [0, 1, 0] {
        forms_at(&mut s, "https://mail.shop.example");
        assert!(line(&s));
        s.press(PANE_MORE);
        s.run(300.0);
        s.choose("Autofill on this site");
        s.run(300.0);
        assert_eq!(s.all(".page-sign").len(), there);
    }
}

#[test]
fn the_settings_have_one_switch_and_the_sites_that_are_left_out() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    offers(&mut s, "bob");
    s.press(".page-sign .page-way:not(.page-does)");
    websites(&mut s);
    s.run(300.0);
    // No to keeping is in the same list.
    assert_eq!(s.each(".fills-name"), ["shop.example Saving passwords off"]);
    let adds = |s: &mut Screen, words: &str| {
        s.press("#fills-adds");
        s.run(100.0);
        s.types(words);
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
    };
    adds(&mut s, "https://www.shop.example/in?x=1");
    adds(&mut s, "mail.other.example");
    let both = ["mail.other.example", "shop.example Autofill and saving off"];
    assert_eq!(s.each(".fills-name"), both);
    assert!(s.all("#fills-find").is_empty(), "few are found at a glance");
    s.press(".fills-one [aria-label='Remove shop.example']");
    s.run(300.0);
    assert_eq!(s.each(".fills-name"), [both[0]]);
    s.press("#note-undo");
    s.run(300.0);
    // A press on the note puts the settings away, as every press beside them.
    websites(&mut s);
    s.run(300.0);
    assert_eq!(s.each(".fills-name"), both, "each as it was");
    for n in 0..9 {
        adds(&mut s, &format!("site{n}.example"));
    }
    s.press("#fills-find");
    s.types("other");
    s.run(300.0);
    assert_eq!(s.each(".fills-name"), [both[0]]);
    // Off for all: nothing is offered anywhere, and the list is not needed.
    s.press("#fills-on");
    s.run(300.0);
    assert!(s.all(".fills-one").is_empty());
    let mut s = s.again();
    let thing = page(&mut s);
    forms_at(&mut s, "https://third.example");
    assert!(s.all(".page-sign").is_empty());
    assert!(super::fills::here(&s.window.nova, thing).is_none(), "nothing to choose for one page then");
}

/// `NOVA_PICTURES=<folder>`: the pill with its menu, the menu of the page and the settings, wide and narrow, in all looks.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_where_nothing_is_filled_in() {
    for wide in [1440.0, 900.0] {
        for ground in ["dusk", "night", "black", "ultra"] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", ground));
            page(&mut s);
            for (at, door) in [
                ("https://github.com/", "https://github.com"),
                ("https://www.figma.com/files", "https://www.figma.com"),
            ] {
                says(&mut s, News::Signed { address: at.into(), door: Some(door.into()), marks: vec!["sid".into()] });
            }
            says(&mut s, News::Address("https://gist.github.com/login".into()));
            came(&mut s, "Sign in to GitHub");
            let names = ["studio@harbour.example".into(), "harbour-builds".into()].into();
            says(&mut s, News::SignIn(Some(Form { origin: "https://gist.github.com".into(), names })));
            s.run(500.0);
            s.press(MORE);
            s.run(500.0);
            s.shot(&format!("fills-pill-{ground}-{wide}"));
            s.key(Key::Escape, PLAIN);
            s.run(300.0);
            s.press(PANE_MORE);
            s.run(500.0);
            s.shot(&format!("fills-page-{ground}-{wide}"));
            s.key(Key::Escape, PLAIN);
            s.run(300.0);
            for site in ["gist.github.com", "paypal.com", "github.com"] {
                super::fills::leaves_out(&mut s.window.nova, site);
            }
            super::signed::asks_never(&mut s.window.nova, "figma.com", true);
            super::signed::asks_never(&mut s.window.nova, "github.com", true);
            websites(&mut s);
            s.run(500.0);
            let line = s.one("#fills-on");
            s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
            s.run(500.0);
            s.shot(&format!("fills-settings-{ground}-{wide}"));
        }
    }
}

#[test]
fn a_site_has_a_row_in_connections_with_everything_in_it() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    super::web(&mut s.window.nova).signed.asked.clear();
    websites(&mut s);
    s.run(64.0);
    assert_eq!(super::seen(&s.window.nova).signed.asked, ["shop.example"], "one can have signed out there since");
    assert_eq!(s.says(".shop-open h2"), "Websites");
    let row = "[id='site-shop.example']";
    let heard = |s: &Screen| -> String { s.window.ui.attr(s.one(row), "aria-label").unwrap().text().unwrap().into() };
    assert_eq!((s.says(row), heard(&s)), ("shop.example".into(), "shop.example, Signed in, agents ask first".into()));
    s.press(&format!("{row} .plug-entry"));
    assert!(s.says(row).contains("ada") && !s.says(row).contains("first-word"));
    s.press("[id='agents-shop.example']");
    assert!(
        heard(&s).contains("Signed in, agents can use it") && s.says(row).contains("close accounts for this"),
        "{}",
        s.says(row)
    );
    assert_eq!(super::signed::open_to(&s.window.nova), [("shop.example".to_owned(), Agents::May)]);
    s.press(&format!("{row} [data-does=anew]"));
    s.types("second-word");
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert!(s.all("#site-password").is_empty());
    all.forget("https://other.example", "ada").unwrap();
    s.press(&format!("{row} [data-does=forget]"));
    assert_eq!(all.names(DOOR).unwrap(), Vec::<String>::new());
    // What lies in the file.
    let kept = serde_json::to_string(&super::signed::sites(&s.window.nova)).unwrap();
    assert!(kept.contains("sid") && !["ada", "word"].iter().any(|w| kept.contains(w)), "{kept}");
    s.press(&format!("{row} [data-does=sign-out]"));
    assert!(s.all(row).is_empty(), "nothing is left to say about it");
    // The browser knows only where one is signed in: there it asks before an agent comes in.
    assert_eq!(super::signed::open_to(&s.window.nova), []);
}

/// Connections, with the websites opened.
pub(super) fn websites(s: &mut Screen) {
    s.press("#connections");
    s.run(64.0);
    if s.all(".plug-sites").is_empty() {
        s.home();
        s.press("#websites");
    }
    s.run(300.0);
}

/// "Bring over from a browser" at the websites, or what leads there while there is none.
fn brings_over(s: &mut Screen) {
    if s.all("#bring-over").is_empty() {
        s.home();
    }
    if s.all("#bring-over").is_empty() && !s.all("#websites").is_empty() {
        s.press("#websites");
        s.run(300.0);
    }
    if !s.all("#bring-over").is_empty() {
        return s.press("#bring-over");
    }
    if s.all("#setup-here").is_empty() {
        s.home();
    }
    reach(s, "#setup-here");
}

/// The person saved this in another browser and chooses it here.
fn brings(s: &mut Screen, words: &str) -> std::path::PathBuf {
    let file = s.window.nova.data.join("saved by a browser");
    std::fs::write(&file, words).unwrap();
    brings_over(s);
    s.run(300.0);
    s.press("#set-file");
    let (_, then) = s.window.nova.take_dialogs().pop().expect("a window for files");
    then(&mut s.window.nova, vec![file.clone()]);
    s.until("it asks", |s| !s.all(ASKS).is_empty());
    s.run(300.0);
    file
}

const ASKS: &str = ".sheet:not(.bye) .yes-in";

pub(super) fn says_yes(s: &mut Screen) {
    s.press("#yes");
    s.until("the tick", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    assert!(s.all(ASKS).is_empty(), "it goes by itself");
}

#[test]
fn what_i_marked_in_another_browser_is_on_the_first_new_page() {
    let mut s = Screen::new();
    let home = s.window.nova.data.join("home");
    let at = if cfg!(target_os = "macos") {
        "Library/Application Support/Arc/User Data"
    } else {
        "AppData/Local/Microsoft/Edge/User Data"
    };
    std::fs::create_dir_all(home.join(at).join("Default")).unwrap();
    let marks = r#"{"roots": {"bookmark_bar": {"children": [{"type": "folder", "name": "Recipes", "children": [
        {"type": "url", "name": "A white loaf", "url": "https://bread.example/loaf"}]}]}}}"#;
    std::fs::write(home.join(at).join("Default/Bookmarks"), marks).unwrap();
    let from = if cfg!(target_os = "macos") { "Arc" } else { "Edge" };
    std::fs::create_dir_all(home.join("programs")).unwrap();
    std::fs::write(home.join("programs").join(from), "").unwrap();
    web(&mut s.window.nova).brings.home = Some(home);
    s.press("#connections");
    brings_over(&mut s);
    s.run(300.0);
    let line = format!("#set-{}", from.to_lowercase());
    assert!(!seen(&s.window.nova).known.is_marked("https://bread.example/loaf"), "nothing before I say so");
    s.press(&line);
    s.until("the tick", |s| !s.all(".set-tick").is_empty());
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(s.window.nova.note().is_none(), "{:?}", s.window.nova.note());
    assert!(!s.all(".shop").is_empty(), "the page is as it was");
    new_page(&mut s);
    let site = s.one(".pane.on .site");
    assert_eq!(s.window.ui.attr(site, "aria-label").unwrap().text().unwrap(), "A white loaf");
    // In its folder, as it was there.
    assert_eq!(seen(&s.window.nova).known.folder("https://bread.example/loaf"), Some("Recipes"));
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("recipes");
    assert!(s.each(".goes").iter().any(|it| it.contains("A white loaf")), "its folder finds it: {:?}", s.each(".goes"));
}

#[test]
fn passwords_come_out_of_a_file_into_the_key_store_and_nowhere_else() {
    let mut s = Screen::new();
    page(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("newer-word".into())).unwrap();
    s.press("#connections");
    let mut words = String::from("name,url,username,password\n");
    words += &format!("shop,{DOOR}/login,ada,older-word\nshop,{DOOR}/,bob,bobs-word\napp,android://x@y/,ada,no-site\n");
    (0..20).for_each(|n| words += &format!("s,https://site{n}.example/,ada,word-{n}\n"));
    let file = brings(&mut s, &words);
    assert_eq!(s.says(".yes-title"), "Import your passwords?");
    assert_eq!(s.says(".yes-line"), "saved by a browser, 22 passwords, 1 password without a website stays in the file");
    assert_eq!(all.names(DOOR).unwrap(), ["ada"], "nothing before I say so");
    says_yes(&mut s);
    assert_eq!(all.names(DOOR).unwrap(), ["ada", "bob"]);
    assert_eq!(all.names("https://site3.example").unwrap(), ["ada"]);
    // Twenty rows would bury the others.
    assert!(s.all("[id='site-site3.example']").is_empty());
    websites(&mut s);
    s.press("#all-kept");
    assert!(s.says("[id='site-site3.example']").contains("Password saved"));
    let kept = serde_json::to_string(&super::signed::sites(&s.window.nova)).unwrap();
    for word in ["older-word", "newer-word", "bobs-word", "word-3", "bob", "ada"] {
        assert!(!s.text().contains(word) && !kept.contains(word), "{word}");
    }
    // One yes for both, and nothing more of the file afterwards.
    assert!(!file.exists() && s.window.nova.note().is_none(), "{:?}", s.window.nova.note());
}

/// What each of them writes, see `nova_pages::others`, with one entry that is made up.
const MANAGERS: [(&str, &str); 10] = [
    (
        "KeePass",
        "\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\n\"Bread\",\"ada\",\"made-up-word\",\"bread.example\",\"\"\n",
    ),
    (
        "Bitwarden",
        "folder,type,name,login_uri,login_username,login_password,login_totp\n,login,Bread,bread.example,ada,made-up-word,\n",
    ),
    ("1Password", "Title,Url,Username,Password,OTPAuth\nBread,bread.example,ada,made-up-word,\n"),
    (
        "LastPass",
        "url,username,password,totp,extra,name,grouping,fav\nhttps://bread.example/in,ada,made-up-word,,,Bread,,0\n",
    ),
    (
        "Dashlane",
        "username,username2,username3,title,password,note,url,category,otpSecret\nada,,,Bread,made-up-word,,bread.example,,\n",
    ),
    (
        "Proton Pass",
        "type,name,url,autofillUrls,email,username,password,note,totp\nlogin,Bread,https://bread.example/,,ada,,made-up-word,,\n",
    ),
    (
        "KeePassXC",
        "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\"\n\"Root\",\"Bread\",\"ada\",\"made-up-word\",\"bread.example\"\n",
    ),
    (
        "NordPass",
        "name,url,additional_urls,username,password,type\nBread,https://bread.example,,ada,made-up-word,password\n",
    ),
    (
        "Firefox",
        "\"url\",\"username\",\"password\",\"httpRealm\"\r\n\"https://bread.example\",\"ada\",\"made-up-word\",\r\n",
    ),
    ("Apple", "Title,URL,Username,Password,Notes,OTPAuth\nBread,https://bread.example/,ada,made-up-word,,\n"),
];

#[test]
fn the_passwords_of_every_manager_come_into_the_key_store_and_nowhere_else() {
    fn files(at: &std::path::Path, all: &mut Vec<std::path::PathBuf>) {
        for it in std::fs::read_dir(at).unwrap().flatten().map(|it| it.path()) {
            if it.is_dir() { files(&it, all) } else { all.push(it) }
        }
    }
    for (who, words) in MANAGERS {
        let mut s = Screen::new();
        page(&mut s);
        let all = super::signed::logins(&mut s.window.nova);
        s.press("#connections");
        let file = brings(&mut s, words);
        assert_eq!(s.says(".yes-line"), "saved by a browser, 1 password", "{who}");
        assert!(!s.text().contains("made-up-word"), "{who}");
        says_yes(&mut s);
        assert_eq!(all.names("https://bread.example").unwrap(), ["ada"], "{who}");
        assert!(!file.exists() && !s.text().contains("made-up-word") && s.window.nova.note().is_none(), "{who}");
        let mut kept = vec![];
        files(&s.window.nova.data, &mut kept);
        // What was thrown away lies beside it here, for the Trash of whoever runs this is not touched.
        for it in kept.into_iter().filter(|it| *it != file.with_extension("thrown")) {
            let bytes = std::fs::read(&it).unwrap_or_default();
            assert!(!bytes.windows(12).any(|it| it == b"made-up-word"), "{who}: {it:?}");
        }
    }
}

/// The store waits before it takes a password.
#[derive(Default)]
struct Waits(super::signed::Memory, std::sync::atomic::AtomicBool);
impl Keys for Waits {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        while self.1.load(SeqCst) && of != "vault" {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.0.write(of, bytes)
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

/// Nova can end while they come. Where they are for is on the disk before the first of them, and the window goes on.
#[test]
fn where_passwords_are_for_is_known_before_they_come() {
    let mut s = Screen::new();
    page(&mut s);
    let keys = std::sync::Arc::new(Waits::default());
    web(&mut s.window.nova).signed.logins = Some(Logins::new(keys.clone()));
    s.press("#connections");
    let file = brings(&mut s, "url,username,password\nhttps://a.example/,ada,word\nhttps://b.example/,ada,word\n");
    keys.1.store(true, SeqCst);
    s.press("#yes");
    let list = s.window.nova.data.join("window").join(nova_desk::DOORS);
    s.until("the sites are there", |_| std::fs::read_to_string(&list).is_ok_and(|it| it.contains("a.example")));
    s.run(300.0);
    assert!(keys.read("https://a.example").unwrap().is_none() && file.exists());
    // Somebody looks how they lie meanwhile, and takes none off the list for that.
    super::signed::empty(&mut s.window.nova, vec!["https://a.example".into()]);
    assert_eq!(super::signed::kept_doors(&s.window.nova), ["https://a.example", "https://b.example"]);
    keys.1.store(false, SeqCst);
    s.until("they came", |_| !file.exists());
    assert_eq!(super::signed::logins(&mut s.window.nova).names("https://b.example").unwrap(), ["ada"]);
}

/// An import that was cut left one in the store and on no list. The next one lists it, and counts only what is new.
#[test]
fn what_an_import_left_behind_is_listed_by_the_next_one() {
    let mut s = Screen::new();
    page(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep("https://a.example", "ada", Secret::new("word".into())).unwrap();
    s.press("#connections");
    let file = brings(&mut s, "url,username,password\nhttps://a.example/,ada,word\nhttps://b.example/,ada,word\n");
    says_yes(&mut s);
    s.until("they came", |_| !file.exists());
    assert_eq!(super::signed::kept_doors(&s.window.nova), ["https://a.example", "https://b.example"]);
}

/// Without the lock of the key store nothing came, no page either, and the file is where it was.
#[test]
fn what_cannot_be_kept_is_said_in_the_same_place_and_nothing_came() {
    let mut s = Screen::new();
    page(&mut s);
    hello(&mut s, [Hello::Closed]);
    let file = s.window.nova.data.join("Safari.zip");
    std::fs::write(&file, archive(&SAVED)).unwrap();
    super::brings(&mut s.window.nova, file.clone());
    s.until("it asks", |s| !s.all(ASKS).is_empty());
    s.run(300.0);
    s.press("#yes");
    s.until("it says why", |s| !s.all("#yes-close").is_empty());
    assert!(s.says(".yes-title").contains("nothing was saved"), "{}", s.says(".yes-title"));
    assert!(s.all("#yes, #yes-no, #yes-along").is_empty());
    assert!(file.exists() && !seen(&s.window.nova).known.is_marked("https://bread.example/"));
    s.press("#yes-close");
    s.run(300.0);
    assert!(s.all(ASKS).is_empty());
}

#[test]
fn a_file_that_cannot_be_moved_is_said_in_a_few_words_and_the_passwords_came() {
    let mut s = Screen::new();
    page(&mut s);
    s.press("#connections");
    let file = brings(&mut s, "url,username,password\nhttps://a.example/,ada,word\n");
    std::fs::remove_file(&file).unwrap();
    says_yes(&mut s);
    assert_eq!(s.window.nova.note(), Some("saved by a browser wasn't moved."));
    assert_eq!(super::signed::logins(&mut s.window.nova).names("https://a.example").unwrap(), ["ada"]);
}

/// As Safari packs it, only that nothing in it is squeezed.
fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let (mut all, mut list) = (vec![], vec![]);
    for (name, words) in files {
        let mut sum = flate2::Crc::new();
        sum.update(words.as_bytes());
        let (long, name) = ((words.len() as u32).to_le_bytes(), name.as_bytes());
        let sum = sum.sum().to_le_bytes();
        let head = [&[20, 0, 0, 8, 0, 0, 0, 0, 0, 0][..], &sum, &long, &long, &[name.len() as u8, 0, 0, 0]].concat();
        list.extend([b"PK\x01\x02\x14\0", &head[..], &[0; 10], &(all.len() as u32).to_le_bytes(), name].concat());
        all.extend([b"PK\x03\x04", &head[..], name, words.as_bytes()].concat());
    }
    let (from, many) = ((all.len() as u32).to_le_bytes(), [files.len() as u8, 0]);
    all.extend(&list);
    all.extend([b"PK\x05\x06\0\0\0\0", &many[..], &many, &(list.len() as u32).to_le_bytes(), &from, &[0; 2]].concat());
    all
}

/// Somebody lets a file go over the box of a new tab.
fn lets_go(s: &mut Screen, file: &std::path::Path) {
    use stencil_ui::{DragData, DragKinds, DragOps, DropOp};
    let [x, y, wide, high] = s.rect(s.one("[id^=box-]"));
    let (x, y, allowed) = (x + wide / 2.0, y + high / 2.0, DragOps::COPY);
    let kinds = DragKinds { files: 1, text: false, urls: false };
    s.does(InputEvent::DragEnter { x, y, kinds, allowed, mods: PLAIN });
    s.does(InputEvent::DragOver { x, y, allowed, mods: PLAIN });
    s.run(32.0);
    let data = DragData { files: vec![file.into()], ..Default::default() };
    s.does(InputEvent::Drop { x, y, data, op: DropOp::Copy });
    s.run(64.0);
}

const SAVED: [(&str, &str); 3] = [
    ("Marken.html", "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://bread.example/\">Loaf</A></DL>"),
    (
        "Worte.csv",
        "Title,URL,Username,Password,Notes,OTPAuth\nBread,https://bread.example/,ada,made-up-word,,otpauth://totp?secret=AAAA\n",
    ),
    ("Karten.json", r#"{"payment_cards": [{"card_number": "0000111122223333"}]}"#),
];

fn at_the_box(s: &Screen) -> Vec<String> {
    s.window.nova.here().map(|it| s.window.nova.desk.paper(it).files.to_vec()).unwrap_or_default()
}

/// Where one would let it go. There it was a file for the agent, passwords and all.
#[test]
fn what_safari_saved_comes_over_when_i_let_it_go_and_no_agent_gets_it() {
    let mut s = Screen::new();
    page(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(300.0);
    let file = s.window.nova.data.join("Safari.zip");
    std::fs::write(&file, archive(&SAVED)).unwrap();
    lets_go(&mut s, &file);
    s.until("it asks", |s| !s.all(ASKS).is_empty());
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Import your passwords?");
    let says = s.says(".yes-line");
    assert_eq!(says, "Safari.zip, 1 password, 1 bookmark, 1 card and 1 code stay in the file");
    assert_eq!(at_the_box(&s), [""; 0]);
    assert!(all.names("https://bread.example").unwrap().is_empty(), "nothing before I say so");
    // The file may stay as well.
    s.press("#yes-along");
    s.run(64.0);
    says_yes(&mut s);
    assert_eq!(all.names("https://bread.example").unwrap(), ["ada"]);
    assert!(seen(&s.window.nova).known.is_marked("https://bread.example/") && file.exists());
    assert!(s.all(".sheet:not(.bye)").is_empty(), "nothing opens");
    for word in ["made-up-word", "0000111122223333", "AAAA"] {
        assert!(!s.text().contains(word), "{word}");
    }
    assert!(at_the_box(&s).is_empty());
}

/// Let go, chosen with the plus and pasted, over a talk that goes on, by what is in it and not by its name.
#[test]
fn a_file_with_my_passwords_goes_to_no_agent_however_i_give_it() {
    let mut s = Screen::new();
    page(&mut s);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(300.0);
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("say Hello");
    s.key(Key::Enter, PLAIN);
    s.until("a talk goes on", |s| s.window.nova.here().is_some_and(|it| s.window.nova.desk.thing(it).is_some()));
    s.run(600.0);
    let thing = s.window.nova.here().unwrap();
    let (saved, csv, letter) =
        ["holiday.zip", "holiday.txt", "letter.txt"].map(|it| s.window.nova.data.join(it)).into();
    std::fs::write(&saved, archive(&SAVED)).unwrap();
    std::fs::write(&csv, SAVED[1].1).unwrap();
    std::fs::write(&letter, "Dear Ada").unwrap();
    for file in [&saved, &csv] {
        for way in ["let go", "chosen"] {
            if way == "let go" {
                lets_go(&mut s, file);
            } else {
                s.press(&format!("#plus-{thing}"));
                s.run(300.0);
                s.choose("Add files");
                let (_, then) = s.window.nova.take_dialogs().pop().expect("a window for files");
                then(&mut s.window.nova, vec![file.clone(), letter.clone()]);
            }
            s.until("it asks", |s| !s.all(ASKS).is_empty());
            s.run(300.0);
            // What came with it is at the box, and it is not.
            let with: Vec<String> = if way == "chosen" { vec![letter.to_string_lossy().into_owned()] } else { vec![] };
            assert_eq!(at_the_box(&s), with, "{way} {file:?}");
            s.press("#yes-no");
            s.run(300.0);
            assert!(s.all(ASKS).is_empty() && file.exists());
            assert_eq!(at_the_box(&s), with, "{way} {file:?}");
            s.window.nova.act(|d| d.attach(thing, vec![]));
        }
    }
    for (who, words) in MANAGERS {
        std::fs::write(&csv, words).unwrap();
        lets_go(&mut s, &csv);
        s.until("it asks", |s| !s.all(ASKS).is_empty());
        s.run(300.0);
        assert!(at_the_box(&s).is_empty() && !s.text().contains("made-up-word"), "{who}");
        s.press("#yes-no");
        s.run(300.0);
    }
    // One that Nova does not read is not for an agent either.
    std::fs::write(&csv, "url,username,password,login_password\nhttps://a.example,ada,made-up-word,made-up-word\n")
        .unwrap();
    lets_go(&mut s, &csv);
    s.until("it is said", |s| s.text().contains("mixes two programs"));
    assert!(at_the_box(&s).is_empty() && s.all("#yes").is_empty(), "nothing to say yes to");
    assert!(!s.text().contains("made-up-word"));
}

/// Any other archive is what it was. The words that go with it wait until Nova has looked what it holds.
#[test]
fn an_archive_without_passwords_goes_to_the_agent_and_the_words_wait_for_it() {
    let mut s = Screen::new();
    page(&mut s);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(300.0);
    let file = s.window.nova.data.join("my site.zip");
    let html = "<html><a href=\"https://bread.example/\">Bread</a></html>";
    std::fs::write(&file, archive(&[("index.html", html), ("a letter", "to you")])).unwrap();
    let thing = s.window.nova.here().unwrap();
    crate::talk::put(&mut s.window.nova, thing, vec![file.clone()]);
    assert!(at_the_box(&s).is_empty(), "nobody has looked yet");
    s.window.nova.act(|d| d.typed(thing, "say What is in it?"));
    crate::talk::send(&mut s.window.nova, thing, None);
    assert!(s.window.nova.desk.thing(thing).is_none(), "it waits");
    s.until("it went", |s| s.window.nova.desk.thing(thing).is_some());
    s.run(300.0);
    assert!(s.text().contains("my site.zip"), "{}", s.text());
    assert!(!seen(&s.window.nova).known.is_marked("https://bread.example/"));
}

/// The file that a browser saved goes the same way as ever, and what comes stands on a new tab.
#[test]
fn bookmarks_out_of_a_file_stand_on_a_new_tab() {
    let mut s = Screen::new();
    page(&mut s);
    let file = s.window.nova.data.join("bookmarks.html");
    std::fs::write(
        &file,
        "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://bread.example/\">Loaf</A></DL>",
    )
    .unwrap();
    s.press("#connections");
    s.run(400.0);
    s.adds("#setup-here");
    s.run(300.0);
    s.press("#set-file");
    let (_, then) = s.window.nova.take_dialogs().pop().expect("a window for files");
    then(&mut s.window.nova, vec![file]);
    s.until("it asks", |s| !s.all(ASKS).is_empty());
    s.run(300.0);
    assert_eq!((s.says(".yes-title"), s.all("#yes-along").len()), ("Import your bookmarks?".into(), 0));
    says_yes(&mut s);
    let kept = s.window.nova.data.join("window/brought-over");
    s.until("it is written down", |_| kept.exists());
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(600.0);
    assert_eq!(s.all(".pane.on .site").len(), 1);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_what_comes_from_another_browser() {
    for frame in ["night", "ultra"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", frame));
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s.run(600.0);
        s.shot(&format!("bring-first-{frame}"));
        s.window.ui.set_viewport(480.0, 800.0, 2.0);
        s.run(600.0);
        s.shot(&format!("bring-first-narrow-{frame}"));
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        s.press("#connections");
        s.run(400.0);
        s.adds("#setup-here");
        s.run(400.0);
        s.shot(&format!("bring-first-menu-{frame}"));
        s.key(Key::Escape, PLAIN);
        s.run(300.0);
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://bread.example/\">Loaf</A></DL>";
        let words = "Title,URL,Username,Password,Notes,OTPAuth\nBread,https://bread.example/,ada,made-up-word,,otpauth://totp?secret=AAAA\n";
        let file = s.window.nova.data.join("Safari Export.zip");
        std::fs::write(&file, archive(&[("a", html), ("b", words)])).unwrap();
        lets_go(&mut s, &file);
        s.until("it asks", |s| !s.all(ASKS).is_empty());
        for (wide, high) in [(480.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("yes-file-{wide}-{frame}"));
        }
        s.press("#yes");
        s.until("the tick", |s| !s.all(".yes-done").is_empty());
        s.run(200.0);
        s.shot(&format!("yes-done-1440-{frame}"));
        s.run(1_500.0);
        s.press("#connections");
        s.run(600.0);
        s.shot(&format!("yes-after-1440-{frame}"));
        // From another browser, over the settings.
        let page = |n: usize| nova_pages::others::Page {
            address: format!("https://site{n}.example/"),
            folder: (n < 88).then(String::new),
            times: 1,
            ..Default::default()
        };
        let pages = (0..1_288).map(page).collect();
        let all = nova_pages::others::Brought { pages, ..Default::default() };
        super::brings::asks(&mut s.window.nova, "Import from Chrome?".into(), "Chrome".into(), None, all);
        for (wide, high) in [(480.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("yes-browser-{wide}-{frame}"));
        }
        s.press("#yes-no");
        s.run(300.0);
        let strange = s.window.nova.data.join("letter.html");
        std::fs::write(&strange, "a letter to you").unwrap();
        super::brings(&mut s.window.nova, strange);
        s.until("it says why", |s| !s.all("#yes-close").is_empty());
        for (wide, high) in [(480.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("yes-wrong-{wide}-{frame}"));
        }
    }
}

/// Any other archive is what it was: a file for the agent.
#[test]
fn an_archive_that_no_browser_saved_goes_to_the_agent_as_before() {
    let mut s = Screen::new();
    page(&mut s);
    s.window.nova.act(|d| _ = d.new_tab(nova_desk::Strip::Agent));
    s.run(300.0);
    let file = s.window.nova.data.join("my site.zip");
    let html = "<html><a href=\"https://bread.example/\">Bread</a></html>";
    std::fs::write(&file, archive(&[("index.html", html), ("a letter", "to you")])).unwrap();
    lets_go(&mut s, &file);
    let holds = |s: &Screen| s.window.nova.here().is_some_and(|it| !s.window.nova.desk.paper(it).files.is_empty());
    s.until("it lies in the box", holds);
    assert!(!seen(&s.window.nova).known.is_marked("https://bread.example/"));
    assert!(s.window.nova.note().is_none(), "{:?}", s.window.nova.note());
}

#[test]
fn a_file_that_i_leave_there_is_left_and_a_strange_one_is_said() {
    let mut s = Screen::new();
    page(&mut s);
    s.press("#connections");
    let file = brings(&mut s, "url,username,password\nhttps://a.example/,ada,word\n");
    s.press("#yes-no");
    s.run(300.0);
    assert!(file.exists() && s.all(ASKS).is_empty() && s.window.nova.note().is_none());
    assert!(super::signed::logins(&mut s.window.nova).names("https://a.example").unwrap().is_empty());
    brings(&mut s, "a letter to you");
    assert!(s.says(".yes-title").starts_with("This isn't a file with bookmarks"), "{}", s.says(".yes-title"));
    assert_eq!(s.each(".yes-ways button"), ["Close"]);
}

#[test]
fn agents_see_where_i_was_only_while_the_switch_is_on() {
    let mut s = Screen::new();
    page(&mut s);
    let file = s.window.nova.data.join("window/agents-see-visits");
    s.run(1_500.0);
    assert!(!file.exists(), "it begins closed");
    s.sheet("browser");
    // It stands further down than the window reaches.
    let row = s.one("#visits");
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    s.press("#visits");
    s.until("it is written down", |_| file.exists());
    // Off again, also where a file is left of an earlier time.
    s.press("#visits");
    s.until("it is gone", |_| !file.exists());
    let old = super::brings::Brings::read(&[("agents-see-visits".to_owned(), b"1".to_vec())]);
    web(&mut s.window.nova).brings = old;
    std::fs::write(&file, "1").unwrap();
    s.until("the old one is gone", |_| !file.exists());
}

/// Without a website there is no heading over nothing, and the button stands with what else one can add.
#[test]
fn bring_over_stands_at_the_websites_or_else_with_what_one_can_add() {
    let mut s = Screen::new();
    page(&mut s);
    s.press("#connections");
    assert!(s.all("#websites").is_empty());
    s.every();
    assert_eq!(s.all(".shop-in #setup-here").len(), 1);
    signed(&mut s);
    websites(&mut s);
    assert_eq!((s.all("#bring-over").len(), s.all(".plug-sites .plug-kind #bring-over").len()), (1, 1));
}

/// It hung over the right edge of what it stands in.
#[test]
fn the_menu_of_bring_over_stays_within_the_page() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    websites(&mut s);
    for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press("#bring-over");
        s.run(400.0);
        let line = s.one("#set-file");
        let menu = s.window.ui.closest(line, ".sheet").unwrap();
        let ([x, _, w, _], [left, _, room, _]) = (s.rect(menu), s.rect(s.one(".shop")));
        assert!(x >= left && x + w <= left + room, "at {wide}: {x} and {w} wide in {left} and {room}");
        s.key(Key::Escape, PLAIN);
        s.run(300.0);
    }
}

/// How long the window can draw nothing while all of another browser comes in. In a release build, with the real key store of
/// the system in a folder of its own.
#[test]
#[ignore = "a measurement"]
fn how_long_the_window_is_busy_with_what_comes_over() {
    use nova_pages::others::{Login, Page};
    let data = tempfile::tempdir().unwrap();
    let all = nova_pages::Logins::new(std::sync::Arc::new(nova_pages::SystemKeys::new("nova.test.v1", data.path())));
    all.opens(b"what Hello signs for me", &[]).unwrap();
    let timed = |does: &mut dyn FnMut()| {
        let at = std::time::Instant::now();
        does();
        at.elapsed().as_secs_f64() * 1000.0
    };
    let pages = || -> Vec<_> {
        let one = |n: u32| Page {
            address: format!("https://site{}.example/page/{n}", n % 900),
            title: format!("What page {n} says of itself"),
            folder: (n % 3 == 0).then(|| "Recipes".into()),
            times: n % 40,
            last: 5,
        };
        (0..10_000).map(one).collect()
    };
    for round in 0..3 {
        let (mut known, its) = (super::Known::default(), std::cell::Cell::new(pages()));
        let came = timed(&mut || drop(known.brought(its.take(), 9)));
        let one = |n: u32| Login {
            origin: format!("https://site{round}-{n}.example"),
            name: "ada".into(),
            secret: Secret::new(format!("word-{n}")),
        };
        let logins = std::cell::Cell::new((0..500).map(one).collect::<Vec<_>>());
        let kept = timed(&mut || assert_eq!(all.keep_all(logins.take(), false).unwrap().new.len(), 500));
        println!("10,000 addresses {came:.1} ms, 500 passwords {kept:.1} ms");
    }
}

/// Whoever wants to look like a bank writes its name into an address. Only where the engine goes is large.
#[test]
fn the_address_line_shows_the_site_and_no_other_name_in_the_address() {
    let mut s = Screen::new();
    page(&mut s);
    for (address, site) in [
        ("https://x.io/://bank.com/login", "x.io"),
        ("https://bank.com@evil.com/", "evil.com"),
        ("https://bank.com:443@evil.com:8443/a@b", "evil.com:8443"),
        ("https://bank.com\\@evil.com/", "bank.com"),
        ("https://x.io?at=https://bank.com/", "x.io"),
        ("https://x.io#://bank.com", "x.io"),
        ("http://localhost@evil.com/", "evil.com"),
        ("https://shop.example/cart", "shop.example"),
        ("http://localhost:3000/", "localhost:3000"),
        ("about:blank", "about:blank"),
    ] {
        says(&mut s, News::Address(address.into()));
        assert_eq!(s.says(".pane.on .page-address b"), site, "{address}");
        let rest = s.says(".pane.on .page-address");
        assert!(!rest.contains('@') || site == "bank.com" || address.ends_with("a@b"), "{rest}");
        if address.starts_with("http") {
            assert_eq!(super::known::site(address), site, "{address}");
            assert_eq!(nova_pages::origin_of(address).as_deref().and_then(|it| it.split_once("://")).unwrap().1, site);
        }
    }
    says(&mut s, News::Address("http://localhost@evil.com/".into()));
    assert!(s.says(".pane.on .page-address").starts_with("http://evil.com"), "nobody has shown who that is");
}

#[test]
fn a_page_is_marked_and_not_marked_any_more() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Bread");
    assert_eq!(super::marked(&s.window.nova, thing), Some(false));
    super::marks(&mut s.window.nova, thing, true);
    assert_eq!(super::marked(&s.window.nova, thing), Some(true));
    super::marks(&mut s.window.nova, thing, false);
    assert_eq!(super::marked(&s.window.nova, thing), Some(false));
    // A page of an agent is nothing of mine.
    web(&mut s.window.nova).open.get_mut(&thing).unwrap().mine = false;
    assert_eq!(super::marked(&s.window.nova, thing), None);
}

fn doing(talks: usize, kept_out: usize) -> nova_pages::Doing {
    let blocked =
        |n| (format!("https://shop{n}.example/a.png"), "the page's own rule img-src".to_owned(), n as u32 + 1);
    nova_pages::Doing {
        talks: (0..talks).map(|n| (format!("site{n}.example"), 90 - n as u32)).collect(),
        kept_out: (0..kept_out).map(blocked).collect(),
        hears: true,
    }
}

/// The menu of the pane in front has it.
fn looks_what_it_does(s: &mut Screen) {
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.press(&format!("#more-{pane}"));
    s.choose("Page info");
    s.run(64.0);
}

/// One had to wait for it: its menu says so quietly, and one press says what for. A quick one says nothing in the menu.
#[test]
fn the_menu_of_a_page_that_took_long_says_so_and_what_it_waited_for() {
    let mut s = Screen::new();
    page(&mut s);
    let menu = |s: &mut Screen| {
        let pane = s.window.nova.desk.tab().unwrap().at;
        s.press(&format!("#more-{pane}"));
        s.run(64.0);
        let says = s.each(".pop:not(.closing) .mi").join(" ");
        assert!(says.contains("Page info"), "the menu is open: {says}");
        says
    };
    says(&mut s, News::Took(Box::new(super::took::tests::load(900, 500, 300, 0.1))));
    assert!(!menu(&mut s).contains("to load"));
    s.key(Key::Escape, PLAIN);
    s.run(64.0);
    says(&mut s, News::Took(Box::new(super::took::tests::load(14_800, 900, 11_200, 0.95))));
    assert!(menu(&mut s).contains("Took 14.8 s to load"));
    s.choose("Took 14.8 s to load");
    s.run(64.0);
    let said = s.says(".page-does-now");
    assert!(said.contains("The page itself took 11.2"), "{said}");
    // The next one has nothing to say yet.
    says(&mut s, News::Loading);
    assert!(!s.says(".page-does-now").contains("to load"));
}

#[test]
fn what_a_page_does_is_one_press_away_and_nobody_looks_while_it_is_shut() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    let megabytes = |n: u64| Some(n * 1_000_000);
    let set = |s: &mut Screen, doing, takes, worked| {
        web(&mut s.window.nova).doing.insert(ID, (doing, takes, worked));
    };
    set(&mut s, doing(8, 2), megabytes(180), Some(std::time::Duration::from_secs(1)));
    assert!(s.all(".page-does-now").is_empty() && it(&s, thing).does_now.is_none(), "nothing shows by itself");
    super::signed::lets(&mut s.window.nova, "https://example.test", May::See, true);
    super::signed::lets(&mut s.window.nova, "https://other.test", May::Hear, true);
    looks_what_it_does(&mut s);
    let rows = |s: &Screen| s.each(".page-does-row .fades");
    let says = s.says(".page-does-now");
    assert!(says.contains("Contacts 8 other sites") && says.contains("Uses 180 MB"), "{says}");
    assert!(says.contains("example.test can use your camera") && !says.contains("other.test"), "{says}");
    let few = ["site0.example", "site1.example", "site2.example", "site3.example", "site4.example"];
    assert_eq!(rows(&s)[..5], few);
    assert_eq!(rows(&s)[5..], ["shop0.example/a.png", "shop1.example/a.png"]);
    s.press(".page-does-more");
    s.run(64.0);
    assert_eq!((rows(&s).len(), s.says(".page-does-more")), (10, "Show less".into()));
    // Half a second of work in the two seconds until the next look is a quarter of a core.
    set(&mut s, doing(1, 0), megabytes(200), Some(std::time::Duration::from_millis(1_500)));
    s.until("the next look", |s| s.says(".page-does-now").contains("200 MB"));
    let says = s.says(".page-does-takes");
    let share: u32 = says.split(", ").nth(1).unwrap().split('%').next().unwrap().parse().unwrap();
    assert!((15..=26).contains(&share), "{says}");
    assert!(s.says(".page-does-now").contains("Contacts 1 other site"));
    // A press on the switch takes the yes back.
    s.press(".page-does-now [role=switch]");
    assert!(did(&s, "lets ").iter().any(|it| it.1 == "https://example.test See false"));
    s.key(Key::Escape, PLAIN);
    s.run(64.0);
    assert!(s.all(".page-does-now").is_empty());
    assert_eq!(super::does::turn(&mut s.window.nova, |_| true), None, "and nobody looks any more");
}

/// What nobody knows is not said as if it was nothing.
#[test]
fn a_page_whose_engine_says_little_shows_little() {
    let mut s = Screen::new();
    page(&mut s);
    let quiet = nova_pages::Doing::default();
    web(&mut s.window.nova).doing.insert(ID, (quiet.clone(), None, None));
    looks_what_it_does(&mut s);
    let says = s.says(".page-does-now");
    assert!(says.contains("Can't see which sites it contacts") && !says.contains("nobody else"), "{says}");
    assert!(s.all(".page-does-takes").is_empty() && s.all(".page-does-row").is_empty());
    web(&mut s.window.nova).doing.insert(ID, (nova_pages::Doing { hears: true, ..quiet }, None, None));
    s.until("the next look", |s| s.says(".page-does-now").contains("Contacts no other sites"));
    // What is looked for in the page takes its place.
    s.key(Key::Char('f'), CTRL);
    s.run(64.0);
    assert!(s.all(".page-does-now").is_empty() && !s.all(".page-finds").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_a_page_does() {
    for (wide, high) in [(1440.0, 900.0), (860.0, 700.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, high, 2.0);
        page(&mut s);
        for (name, talks, kept) in [("none", 0, 0), ("one", 1, 1), ("many", 34, 12)] {
            let said = (doing(talks, kept), Some(180_000_000), Some(std::time::Duration::from_secs(1)));
            web(&mut s.window.nova).doing.insert(ID, said);
            super::signed::lets(&mut s.window.nova, "https://example.test", May::See, talks > 1);
            looks_what_it_does(&mut s);
            s.run(2_500.0);
            s.still(&format!("does-{name}-{wide}"));
            looks_what_it_does(&mut s);
        }
    }
}

/// Kept by a Nova that knew only a few hosts where strangers have a site each.
#[test]
fn a_yes_for_a_host_that_strangers_share_is_asked_again() {
    let kept = r#"[{"site":"onrender.com","address":"https://mine.onrender.com/in","marks":["room"],"signed":true,"agents":true},
        {"site":"shop.example","address":"https://www.shop.example/","marks":["room"],"signed":true,"agents":true}]"#;
    let all = super::signed::Signed::read(&[(super::signed::PIECE.to_owned(), kept.into())]).all;
    let all: Vec<_> = all.iter().map(|it| (&*it.site, it.signed, it.agents)).collect();
    assert_eq!(all, [("mine.onrender.com", true, false), ("shop.example", true, true)]);
}

/// They gave a page to an agent and went on in the same tab before it looked.
#[test]
fn a_page_that_i_gave_away_is_not_read_where_i_went_on() {
    use nova_model::{PageAsk, PageWant, Up, WENT_ON, place_of};
    let mut s = Screen::new();
    let thing = page(&mut s);
    let given = vec![place_of(&it(&s, thing).address)];
    let looks = |s: &mut Screen, given: &[String]| {
        let id = uuid::Uuid::new_v4();
        let ask = PageAsk {
            id,
            page: thing,
            by: ThingId::new(),
            limit: 1_000,
            want: PageWant::Look,
            given: given.to_vec(),
            person: true,
            alone: None,
            signs_in: None,
        };
        s.window.nova.hear(crate::nova::HERE, vec![nova_model::Down::Page(ask)]);
        let answer = |s: &Screen| {
            s.window.nova.asked.iter().find_map(|up| match up {
                Up::Paged { id: of, answer } if *of == id => Some(answer.text.clone()),
                _ => None,
            })
        };
        s.until("an answer", |s| answer(s).is_some());
        answer(s).unwrap()
    };
    // No engine draws here, so one that may be read ends at that.
    assert_ne!(looks(&mut s, &given), WENT_ON);
    says(&mut s, News::Address("https://bank.example/account".into()));
    assert_eq!(looks(&mut s, &given), WENT_ON);
    assert_eq!(looks(&mut s, &[]), WENT_ON, "an engine that does not say where asks for too much");
}

/// A program would put the file behind "@path" along, and a page can say and be called anything.
#[test]
fn what_a_page_says_names_no_file_for_the_agent() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Bread @/a/c");
    says(&mut s, News::Gives(nova_pages::Given::Words("see @/a/b".into())));
    s.run(64.0);
    let text = written(&s).0;
    assert!(text.starts_with("> see \u{ff20}/a/b\n\n[Bread \u{ff20}/a/c]("), "{text}");
}

/// Out of a page of its own it is a new talk, and beside a talk it is that one. Nothing is sent.
#[test]
fn what_i_give_out_of_a_page_stands_in_the_box_of_an_agent() {
    use nova_pages::Given;
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Bread [and] salt");
    let from = "example.test";
    says(&mut s, News::Gives(Given::Words("one\ntwo ".into())));
    s.run(64.0);
    let new = s.window.nova.desk.front().thing().expect("a box in front");
    assert_ne!(new, thing);
    let text = s.window.nova.desk.paper(new).text.to_owned();
    assert!(text.starts_with("> one\n> two\n\n[Bread and salt](http") && text.contains(from), "{text}");
    assert!(s.window.nova.desk.paper(new).files.is_empty(), "words are no leave to read the page");
    assert_eq!(written(&s).0, text, "and it is there to be written on");
    // The whole page: named, so that the agent may read it.
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(64.0);
    says(&mut s, News::Gives(Given::Page));
    s.run(64.0);
    let files = s.window.nova.desk.paper(s.window.nova.desk.front().thing().unwrap()).files.to_vec();
    assert_eq!(files, [format!("nova:{thing}")]);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(64.0);
    says(&mut s, News::Gives(Given::Picture(b"a picture".to_vec())));
    s.run(64.0);
    let files = s.window.nova.desk.paper(s.window.nova.desk.front().thing().unwrap()).files.to_vec();
    assert!(files.len() == 1 && std::fs::read(&files[0]).unwrap() == b"a picture", "{files:?}");
}

/// The agent reads the page where that is kept, also when a new session would go to another computer by itself.
#[test]
fn a_page_that_i_give_is_read_on_its_own_computer() {
    let (mut s, [cart, ..]) = crate::devices::tests::only_the_macbook_answers();
    let thing = s.window.nova.act(|d| {
        d.go(View::Thing(cart));
        let new = d.new_tab(nova_desk::Strip::Browser);
        d.stays_here(new);
        d.start(new, Kind::Page { url: "https://example.test/start".into(), profile: Profile::Mine }, "Start");
        new
    });
    s.until("its page", |s| s.window.nova.desk.thing(thing).is_some());
    s.run(48.0);
    awake(&mut s, thing);
    assert!(s.window.nova.desk.is_here(thing));
    came(&mut s, "Bread");
    says(&mut s, News::Gives(nova_pages::Given::Page));
    s.run(64.0);
    let (desk, new) = (&s.window.nova.desk, s.window.nova.desk.front().thing().unwrap());
    assert_eq!(desk.paper(new).files, [format!("nova:{thing}")]);
    assert!(desk.on_one_computer(thing, new));
}

#[test]
fn what_i_give_beside_a_talk_goes_to_that_talk_and_behind_what_i_wrote() {
    let mut s = Screen::new();
    let (thread, _) = agents_side(&mut s);
    s.window.nova.act(|d| d.typed(thread, "Look at this"));
    let tabs = s.window.nova.desk.tabs().len();
    says(&mut s, News::Gives(nova_pages::Given::Words("one".into())));
    s.run(64.0);
    let text = s.window.nova.desk.paper(thread).text;
    assert!(text.starts_with("Look at this\n\n> one\n\n["), "{text}");
    assert_eq!(s.window.nova.desk.tabs().len(), tabs);
}

/// An agent came to a site of mine, and I answered in the talk.
#[test]
fn what_i_said_to_one_agent_stands_in_connections_and_is_taken_back_there() {
    let mut s = Screen::new();
    let agent = page(&mut s);
    signed(&mut s);
    websites(&mut s);
    let row = "[id='site-shop.example']";
    s.press(&format!("{row} .plug-entry"));
    assert!(s.says(row).contains("agents ask first"), "{}", s.says(row));
    let says = |s: &mut Screen, may| {
        super::signed::said(&mut s.window.nova, agent, "shop.example", may);
        s.run(64.0);
        s.says(row)
    };
    assert!(!says(&mut s, SiteMay::No).contains("this time"));
    let all = says(&mut s, SiteMay::Once);
    assert!(all.contains("agents ask first") && all.contains("can use it this time"), "{all}");
    s.press(&format!("[id='once-{agent}']"));
    assert!(!s.says(row).contains("this time"), "{}", s.says(row));
    let told: Vec<_> = did(&s, "uses ").into_iter().map(|(by, what)| (by == agent, what)).collect();
    assert_eq!(told, ["false", "true", "false"].map(|it| (true, format!("shop.example {it}"))));
    // Every agent now, so nothing is left to say of this one.
    says(&mut s, SiteMay::Once);
    let all = says(&mut s, SiteMay::Always);
    assert!(all.contains("close accounts for this") && !all.contains("this time"), "{all}");
    assert_eq!(super::signed::open_to(&s.window.nova), [("shop.example".to_owned(), Agents::May)]);
    s.press("[id='agents-shop.example']");
    assert!(!s.says(row).contains("this time"), "{}", s.says(row));
}

/// It takes only so much for one place, as the key store of Windows.
#[derive(Default)]
struct Narrow(super::signed::Memory);
impl Keys for Narrow {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        if of.contains("many") { Err("It is full.".into()) } else { self.0.write(of, bytes) }
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

/// What had no room is still in the file alone, so it is not thrown away, although the person let Nova do that.
#[test]
fn a_file_stays_while_it_has_a_password_that_did_not_fit() {
    let mut s = Screen::new();
    page(&mut s);
    web(&mut s.window.nova).signed.logins = Some(Logins::new(std::sync::Arc::new(Narrow::default())));
    s.press("#connections");
    let words = "url,username,password\nhttps://a.example/,ada,word\nhttps://many.example/,ada,word\n";
    let file = brings(&mut s, words);
    says_yes(&mut s);
    assert!(file.exists(), "it has one that is nowhere else");
    let note = s.window.nova.notes.last().cloned().unwrap_or_default();
    assert!(note.contains("1 password couldn't be saved"), "{note}");
    let kept = |s: &mut Screen, site: &str| super::signed::logins(&mut s.window.nova).names(site).unwrap();
    assert_eq!(kept(&mut s, "https://a.example"), ["ada"]);
    assert!(kept(&mut s, "https://many.example").is_empty());
}

pub(super) fn hello(s: &mut Screen, says: impl IntoIterator<Item = Hello>) {
    super::web(&mut s.window.nova).signed.hello.0.extend(says);
}

/// What lay open is locked, and all of them are counted.
pub fn settles(s: &mut Screen) {
    s.until("they are counted", |s| seen(&s.window.nova).locks.is_done());
    s.run(64.0);
}

pub(super) fn me() -> Hello {
    Hello::Signed(zeroize::Zeroizing::new(b"what Hello signs for me".to_vec()))
}

/// How often it was asked, and what was filled in.
fn after(s: &Screen) -> (u32, usize) {
    let signed = &seen(&s.window.nova).signed;
    (signed.hello.1, did(s, "fill ").len())
}

#[test]
fn hello_is_asked_at_the_first_filling_in_and_not_again() {
    let (mut s, ada) = (Screen::new(), ".page-sign [aria-label='Sign in as ada']");
    let thing = page(&mut s);
    signed(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    hello(&mut s, [Hello::Closed, me()]);
    forms(&mut s, &["ada", "bob"]);
    assert_eq!(after(&s), (0, 0), "not before I press");
    s.press(ada);
    assert_eq!(after(&s), (1, 0), "I closed it");
    assert!(s.window.nova.note().is_some_and(|it| it.contains("nothing was filled in")));
    assert_eq!(s.all(".page-sign .page-way").len(), 2, "and can press again");
    s.press(ada);
    assert_eq!(after(&s), (2, 1));
    assert_eq!(did(&s, "fill "), [(thing, "ada".to_owned())]);
    assert!(all.can_seal() && s.all(".page-sign").is_empty(), "what was there is sealed now");
    assert_eq!(s.window.nova.note(), None, "and nobody says any more that nothing was filled in");
    forms(&mut s, &["ada", "bob"]);
    s.press(ada);
    assert_eq!(after(&s), (2, 2));
}

/// One press signs in, and one reads what came of it. What is a code, another address or a form for more is the person's.
#[test]
fn one_press_signs_in_and_says_what_came_of_it() {
    use nova_pages::{SignedIn, Stop};
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    hello(&mut s, [me()]);
    for (came, says) in [
        (Ok(SignedIn::In), "Signed in to shop.example as ada."),
        (Ok(SignedIn::Sent), "Sent. Check the page."),
        (Ok(SignedIn::Refused), "shop.example didn't accept this password."),
        (Ok(SignedIn::Unknown), "shop.example doesn't know ada."),
        (Err(Stop::Press), "Filled in. Press Sign in yourself."),
        (Err(Stop::Silent), "The site hasn't answered yet. Check the page."),
        (Ok(SignedIn::Code), "shop.example asks for a code. Enter it to finish signing in."),
        (Err(Stop::Robot), "The site wants to check that you're not a robot. Finish it yourself."),
        (
            Err(Stop::Elsewhere("https://other.example".into())),
            "The site asks at another address, https://other.example. Nothing was filled in there.",
        ),
    ] {
        web(&mut s.window.nova).signed.came.push_back(came);
        forms(&mut s, &["ada"]);
        s.press(".page-sign .page-way");
        assert_eq!(s.window.nova.note(), Some(says));
        assert!(s.all(".page-sign").is_empty());
    }
    assert_eq!((after(&s), did(&s, "write ").len()), ((1, 9), 0));
    // What Nova knows of it is written there, and nothing is sent.
    web(&mut s.window.nova).signed.came.push_back(Err(Stop::More));
    s.window.nova.untell();
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    assert_eq!((did(&s, "write ").len(), s.window.nova.note()), (1, None));
    // Where it goes to somebody else they are asked, and it is only written.
    for (answer, written) in [("#yes-no", 1), ("#yes", 2)] {
        web(&mut s.window.nova).signed.came.push_back(Err(Stop::Goes("https://auth.example".into())));
        forms(&mut s, &["ada"]);
        s.press(".page-sign .page-way");
        assert_eq!(s.says(".yes-title"), "This form goes to auth.example.");
        assert_eq!(did(&s, "write ").len(), 1);
        s.press(answer);
        s.run(600.0);
        assert_eq!((did(&s, "write ").len(), s.all("#yes").len()), (written, 0));
    }
}

/// The engine says that the person said yes, and hears what came of it.
fn signs_in_for(s: &mut Screen, it: (ThingId, ThingId), always: bool) -> nova_model::PageAnswer {
    let id = asks_in(s, it, Some(always), 1_000);
    hears_in(s, id)
}

/// `always`: as whom the person said yes to, or else a program of the same agent.
fn asks_in(s: &mut Screen, (by, page): (ThingId, ThingId), always: Option<bool>, limit: u32) -> uuid::Uuid {
    use nova_model::{Down, PageAsk, PageWant, SignsIn};
    let id = uuid::Uuid::new_v4();
    let signs_in = always.map(|always| SignsIn { origin: DOOR.into(), name: "ada".into(), always });
    let want = PageWant::Look;
    let ask = PageAsk { id, page, by, limit, want, given: vec![], person: true, alone: None, signs_in };
    s.window.nova.hear(crate::nova::HERE, vec![Down::Page(ask)]);
    id
}

fn heard_in(s: &Screen, id: uuid::Uuid) -> Option<nova_model::PageAnswer> {
    s.window.nova.asked.iter().find_map(|up| match up {
        nova_model::Up::Paged { id: of, answer } if *of == id => Some(answer.clone()),
        _ => None,
    })
}

fn hears_in(s: &mut Screen, id: uuid::Uuid) -> nova_model::PageAnswer {
    s.until("an answer", |s| heard_in(s, id).is_some());
    heard_in(s, id).unwrap()
}

/// What the talk hears of a sign-in that nobody waits for.
fn told_in(s: &Screen) -> Vec<(Option<String>, bool)> {
    let tells = |up: &nova_model::Up| match up {
        nova_model::Up::Paged { answer, .. } => answer.tells.clone().map(|it| (it.opens, it.signed_in)),
        _ => None,
    };
    s.window.nova.asked.iter().filter_map(tells).collect()
}

/// Its passwords are locked, and Hello stands on the screen until the test answers it.
fn locks_the_door(s: &mut Screen) {
    super::signed::logins(&mut s.window.nova).seals(&[DOOR.into()]);
    nova_pages::closes();
    web(&mut s.window.nova).signed.hello_stands = Some(vec![]);
}

fn hello_says(s: &mut Screen, says: Hello) {
    let mut all = web(&mut s.window.nova).signed.hello_stands.as_mut().map(std::mem::take).unwrap();
    assert_eq!(all.len(), 1, "one question, whoever waits for it");
    all.remove(0)(&mut s.window.nova, says);
    s.run(32.0);
}

/// An agent at the door of a shop, for which one password is kept, and nobody signed in.
fn at_the_door(s: &mut Screen) -> (ThingId, ThingId) {
    let it = agents_side(s);
    says(s, News::Address(format!("{DOOR}/in")));
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    hello(s, [me()]);
    it
}

/// It hears that it is signed in, that the site said no or that a code is needed, and never a name or a password. A yes for
/// once is for this agent alone.
#[test]
fn an_agent_hears_one_of_three_things_of_a_sign_in() {
    use nova_pages::{SignedIn, Stop};
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    let may = |s: &Screen, by| super::signed::may_be(&s.window.nova, by, "shop.example");
    for (came, ok, hears) in [
        (Ok(SignedIn::Refused), false, "said no"),
        (Ok(SignedIn::Unknown), false, "said no"),
        (Ok(SignedIn::Code), false, "A code is needed"),
        (Err(Stop::Press), false, "only the person can do"),
        (Err(Stop::Goes("https://other.example".into())), false, "only the person can do"),
        (Err(Stop::Robot), false, "only the person can do"),
        (Err(Stop::Elsewhere("https://other.example".into())), false, "only the person can do"),
        (Err(Stop::Locked("first-word".into())), false, "You aren't signed in. Continue without it"),
        (Err(Stop::Silent), false, "didn't respond"),
        (Ok(SignedIn::In), true, "You are signed in"),
    ] {
        web(&mut s.window.nova).signed.came.push_back(came);
        let answer = signs_in_for(&mut s, it, false);
        assert!(answer.ok == ok && answer.text.contains(hears), "{answer:?}");
        for secret in ["ada", "first-word", "other.example"] {
            assert!(!format!("{answer:?}").contains(secret), "{answer:?}");
        }
        assert_eq!(may(&s, it.0), if ok { Agents::May } else { Agents::Ask });
    }
    assert_eq!(may(&s, ThingId::new()), Agents::Ask);
    assert_eq!(did(&s, "fill ada at https://shop.example for ").len(), 10);
    let all = &seen(&s.window.nova).signed.all;
    assert!(all.iter().any(|it| it.site == "shop.example" && it.signed), "the person is signed in there");
}

/// Where a code was needed the person goes on, and the agent of that page has the yes that it got before.
#[test]
fn the_yes_for_an_agent_counts_once_i_entered_the_code() {
    use nova_pages::SignedIn;
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::Code));
    signs_in_for(&mut s, it, false);
    let may = |s: &Screen, by| super::signed::may_be(&s.window.nova, by, "shop.example");
    assert_eq!(may(&s, it.0), Agents::Ask);
    let signed = News::Signed { address: format!("{DOOR}/home"), door: None, marks: vec!["sid".into()] };
    says(&mut s, signed);
    assert_eq!((may(&s, it.0), may(&s, ThingId::new())), (Agents::May, Agents::Ask));
}

/// Nobody can tell whether it worked: the person looks first, and then the agent goes on with the yes that it got before.
#[test]
fn what_was_sent_for_an_agent_is_looked_at_by_me_first() {
    use nova_pages::SignedIn;
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    // The form is gone, as the page says it before that.
    says(&mut s, News::Signed { address: format!("{DOOR}/home"), door: Some(DOOR.into()), marks: vec![] });
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::Sent));
    let answer = signs_in_for(&mut s, it, false);
    assert!(
        !answer.ok && answer.text.contains("Nova can't tell") && answer.text.contains("End your turn"),
        "{answer:?}"
    );
    let may = |s: &Screen, by| super::signed::may_be(&s.window.nova, by, "shop.example");
    assert_eq!((may(&s, it.0), may(&s, ThingId::new())), (Agents::May, Agents::Ask));
}

/// Hello can take longer than an agent waits. The yes is not lost: it goes on, the talk says where somebody has to go, and the
/// next program on that page hears how it ends.
#[test]
fn a_yes_waits_for_hello_longer_than_the_agent_does() {
    use nova_pages::SignedIn;
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    locks_the_door(&mut s);
    let first = asks_in(&mut s, it, Some(false), 60);
    let here = s
        .window
        .nova
        .desk
        .computers()
        .into_iter()
        .find(|it| it.road == Some(crate::nova::HERE))
        .unwrap()
        .name
        .to_owned();
    let waits = (Some(format!("{HELLO} on {here}")), false);
    s.until("where to go", |s| !told_in(s).is_empty());
    assert_eq!(told_in(&s), [waits.clone()]);
    let heard = hears_in(&mut s, first);
    assert!(heard.signs_in_still && !heard.ok && heard.text.contains("still being signed in"), "{heard:?}");
    let second = asks_in(&mut s, it, None, 60);
    assert!(hears_in(&mut s, second).signs_in_still);
    let third = asks_in(&mut s, it, None, 60_000);
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::In));
    hello_says(&mut s, me());
    assert!(hears_in(&mut s, third).signed_in);
    assert_eq!(told_in(&s), [waits.clone()], "who waited hears it");

    // Nobody waits when it ends: then the talk hears it at once, and the agent when it looks again.
    locks_the_door(&mut s);
    let first = asks_in(&mut s, it, Some(false), 60);
    assert!(hears_in(&mut s, first).signs_in_still);
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::In));
    hello_says(&mut s, me());
    assert_eq!(told_in(&s), [waits.clone(), waits, (None, true)]);
    let second = asks_in(&mut s, it, None, 60_000);
    assert!(hears_in(&mut s, second).signed_in);
    assert_eq!(did(&s, "fill ada at ").len(), 2, "once for each yes");
}

/// The person stops the agent while Hello still asks. A late yes there signs nobody in.
#[test]
fn stop_reaches_a_sign_in_that_waits_for_hello() {
    use nova_model::{Down, Mark};
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    locks_the_door(&mut s);
    let id = asks_in(&mut s, it, Some(true), 60_000);
    s.window.nova.hear(crate::nova::HERE, vec![Down::PageCut { id }]);
    hello_says(&mut s, me());
    assert_eq!(did(&s, "fill ada at ").len(), 0);
    assert!(heard_in(&s, id).is_none());

    // It had waited for long enough, and its turn went on until it was stopped.
    locks_the_door(&mut s);
    let id = asks_in(&mut s, it, Some(true), 60);
    assert!(hears_in(&mut s, id).signs_in_still);
    let is = s.window.nova.desk.thing(it.0).unwrap().clone();
    let stopped = nova_model::Thing { rev: is.rev + 1_000, mark: Mark::Stopped, ..is };
    let rows = Down::Rows { rev: stopped.rev, rows: vec![nova_model::Row::Thing(stopped)], anew: false };
    s.window.nova.act(|d| d.hear(crate::nova::HERE, rows));
    assert_eq!(s.window.nova.desk.thing(it.0).unwrap().mark, Mark::Stopped);
    hello_says(&mut s, me());
    assert_eq!(did(&s, "fill ada at ").len(), 0);
    assert_eq!(told_in(&s).last(), Some(&(None, false)));
    assert!(!super::signed::wants_in(&mut s.window.nova, it.1).unwrap().free, "and nothing of it is for always");
}

/// Two agents at one site: one Hello is for both.
#[test]
fn a_second_yes_waits_for_the_hello_that_is_there() {
    use nova_pages::SignedIn;
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    locks_the_door(&mut s);
    let other = (ThingId::new(), it.1);
    for says in [me(), Hello::Closed] {
        let goes = matches!(says, Hello::Signed(_));
        let went = did(&s, "fill ada at ").len();
        let first = asks_in(&mut s, it, Some(false), 60_000);
        let page = ThingId::new();
        let opened = web(&mut s.window.nova).open.remove(&it.1).unwrap();
        web(&mut s.window.nova).open.insert(page, opened);
        let second = uuid::Uuid::new_v4();
        let who = super::signed::For { page, by: other.0, ask: second, limit: 60_000 };
        web(&mut s.window.nova).asked.insert(second, (PageId(7), u64::MAX));
        super::signed::signs_in_for(&mut s.window.nova, who, (DOOR, "ada".into()), false);
        let opened = web(&mut s.window.nova).open.remove(&page).unwrap();
        web(&mut s.window.nova).open.insert(it.1, opened);
        web(&mut s.window.nova).signed.came.extend([Ok(SignedIn::In), Ok(SignedIn::In)]);
        hello_says(&mut s, says);
        assert_eq!((hears_in(&mut s, first).signed_in, hears_in(&mut s, second).signed_in), (goes, goes));
        assert_eq!(did(&s, "fill ada at ").len() - went, if goes { 2 } else { 0 });
        locks_the_door(&mut s);
    }
}

/// It went to another address between the question and the yes. Nothing was tried, and nobody takes over.
#[test]
fn an_agent_hears_that_its_page_went_elsewhere() {
    use nova_pages::{SignedIn, Stop};
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::In));
    signs_in_for(&mut s, it, true);
    web(&mut s.window.nova).signed.came.push_back(Err(Stop::Moved("https://other.example".into())));
    let heard = signs_in_for(&mut s, it, false);
    assert!(heard.text.contains("at another address now. Look at the page again"), "{heard:?}");
    assert!(!heard.text.contains("takes over") && !heard.text.contains("other.example"), "{heard:?}");
    assert!(super::signed::wants_in(&mut s.window.nova, it.1).unwrap().free, "it did not fail");
}

/// Only a form that was filled in and sent makes it lasting, and it goes with the sign-in and with the password.
#[test]
fn always_here_begins_with_a_form_that_was_sent_and_ends_with_the_password() {
    use nova_pages::{SignedIn, Stop};
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    let keeps = |s: &mut Screen| {
        let logins = super::signed::logins(&mut s.window.nova);
        logins.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    };
    // What came of the last one does not count here.
    let free = |s: &mut Screen| {
        web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::In));
        signs_in_for(s, it, false);
        super::signed::wants_in(&mut s.window.nova, it.1).unwrap().free
    };
    let says = |s: &mut Screen, came| {
        web(&mut s.window.nova).signed.came.push_back(came);
        signs_in_for(s, it, true);
        free(s)
    };
    for came in [Ok(SignedIn::Refused), Err(Stop::NoForm), Err(Stop::Closed), Err(Stop::Press)] {
        assert!(!says(&mut s, came.clone()), "{came:?}");
    }
    for came in [Ok(SignedIn::In), Ok(SignedIn::Sent), Ok(SignedIn::Code), Ok(SignedIn::Unknown)] {
        assert!(says(&mut s, came.clone()), "{came:?}");
        super::signed::let_agents(&mut s.window.nova, "shop.example", false);
        super::signed::let_agents(&mut s.window.nova, "shop.example", true);
        assert!(!free(&mut s));
    }
    type Takes = fn(&mut Screen);
    let all: [(&str, Takes); 3] = [
        ("signed out", |s| super::signed::signs_out(&mut s.window.nova, "shop.example")),
        ("deleted", |s| super::signed::forget(&mut s.window.nova, DOOR, "ada")),
        // Another window or computer says it by what is known of the site.
        ("elsewhere", |s| {
            s.window.nova.act(|d| d.say_signed("shop.example", None));
            super::signed::follows(&mut s.window.nova);
        }),
    ];
    for (how, takes) in all {
        assert!(says(&mut s, Ok(SignedIn::In)), "{how}");
        takes(&mut s);
        keeps(&mut s);
        super::signed::let_agents(&mut s.window.nova, "shop.example", true);
        assert!(!free(&mut s), "{how}");
    }
}

/// "Always here" is for every agent at this very address. After a sign-in that failed they are asked again, and "Never" is for
/// all of them.
#[test]
fn always_here_asks_no_more_until_it_fails_or_is_taken_back() {
    use nova_pages::SignedIn;
    let mut s = Screen::new();
    let it = at_the_door(&mut s);
    let wants = |s: &mut Screen| super::signed::wants_in(&mut s.window.nova, it.1);
    let first = wants(&mut s).unwrap();
    assert_eq!((&*first.origin, &first.names[..], first.free), (DOOR, &["ada".to_owned()][..], false));
    for (came, free) in [(SignedIn::In, true), (SignedIn::Refused, false), (SignedIn::In, true)] {
        web(&mut s.window.nova).signed.came.push_back(Ok(came));
        signs_in_for(&mut s, it, true);
        settles(&mut s);
        assert_eq!(wants(&mut s).unwrap().free, free, "{came:?}");
    }
    // Two can sign in there, so somebody has to say who.
    super::signed::logins(&mut s.window.nova).keep(DOOR, "bob", Secret::new("other-word".into())).unwrap();
    assert!(!wants(&mut s).unwrap().free);
    super::signed::logins(&mut s.window.nova).forget(DOOR, "bob").unwrap();
    assert!(wants(&mut s).unwrap().free);
    // While it is closed Hello would ask, and nobody may sit there.
    nova_pages::closes();
    assert!(!wants(&mut s).unwrap().free);
    hello(&mut s, [me()]);
    web(&mut s.window.nova).signed.came.push_back(Ok(SignedIn::In));
    signs_in_for(&mut s, it, true);
    settles(&mut s);
    assert!(wants(&mut s).unwrap().free);
    // Taken back it stays taken back, also when agents may use the sign-in again: that says nothing of a password.
    for on in [false, true] {
        super::signed::let_agents(&mut s.window.nova, "shop.example", on);
        assert!(!wants(&mut s).unwrap().free, "{on}");
    }
    says(&mut s, News::Address("https://mail.shop.example/in".into()));
    assert!(wants(&mut s).unwrap_err().contains("no sign-in for this very address"));
    says(&mut s, News::Address(format!("{DOOR}/in")));
    s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "never"));
    assert!(wants(&mut s).is_ok(), "they said more of this site");
    super::signed::let_agents(&mut s.window.nova, "shop.example", false);
    assert!(wants(&mut s).unwrap_err().contains("doesn't let agents sign in"));
}

/// Its store takes everything but the lock with which passwords are sealed.
#[derive(Default)]
struct NoLock(super::signed::Memory, std::sync::atomic::AtomicBool);
impl Keys for NoLock {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        if of == "vault" && !self.1.load(SeqCst) { Err("The store is busy.".into()) } else { self.0.write(of, bytes) }
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

/// Hello said yes and the lock did not get into the store: the password would lie there open, and Nova would say it is kept.
#[test]
fn nothing_is_kept_when_what_seals_it_could_not_be_written() {
    let mut s = Screen::new();
    page(&mut s);
    let keys = std::sync::Arc::new(NoLock::default());
    web(&mut s.window.nova).signed.logins = Some(Logins::new(keys.clone()));
    s.press("#connections");
    hello(&mut s, [me(), me()]);
    let words = "url,username,password\nhttps://shop.example/,ada,first-word\n";
    brings(&mut s, words);
    s.press("#yes");
    s.until("why not", |s| !s.all("#yes-close").is_empty());
    assert!(keys.read("https://shop.example").unwrap().is_none(), "it is not kept");
    s.run(1_500.0);
    assert_eq!(s.says(".yes-title"), "The store is busy.", "and why not stays to be read");
    s.press("#yes-close");
    s.run(300.0);
    // The next time it works, and it is sealed.
    keys.1.store(true, SeqCst);
    brings(&mut s, words);
    says_yes(&mut s);
    let kept = keys.read("https://shop.example").unwrap().expect("it is kept");
    let kept = String::from_utf8_lossy(&kept).into_owned();
    assert!(kept.contains("sealed") && !kept.contains("first-word"), "{kept}");
}

#[test]
fn without_hello_it_is_as_before_and_the_row_says_so() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    for n in 1..=2 {
        forms(&mut s, &["ada"]);
        s.press(".page-sign .page-way");
        assert_eq!(after(&s), (1, n), "it is not looked for each time");
    }
    assert!(!all.can_seal() && s.window.nova.note().is_none());
    assert!(row(&mut s).contains(", not locked."));
    settles(&mut s);
    let says = s.says(".site-says");
    assert!(says.contains("to lock your saved passwords. Until then, other programs on this"), "{says}");
    assert!(!says.contains("Touch ID"), "a Mac without a password is not helped by that");
    s.press("#sets-up-hello");
    let page = if cfg!(target_os = "macos") { "x-apple.systempreferences:" } else { "ms-settings:signinoptions" };
    assert!(s.window.nova.went.last().is_some_and(|it| it.starts_with(page)), "{:?}", s.window.nova.went);
}

pub(super) fn row(s: &mut Screen) -> String {
    websites(s);
    s.run(64.0);
    s.press("[id='site-shop.example'] .plug-entry");
    s.says("[id='site-shop.example']")
}

#[test]
fn a_hello_that_cannot_seal_is_not_said_to_be_missing() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    hello(&mut s, [Hello::Unfit]);
    for n in 1..=2 {
        forms(&mut s, &["ada"]);
        s.press(".page-sign .page-way");
        assert_eq!(after(&s), (1, n), "it is filled in, and nobody is asked for nothing again");
    }
    let says = row(&mut s);
    assert!(says.contains(", not locked."), "{says}");
    settles(&mut s);
    assert_eq!(s.says(".site-says"), format!("This {HELLO} can't lock your saved passwords."));
}

/// How far down the words go that lie over the page.
fn ends(s: &mut Screen) -> f32 {
    let [_, y, _, h] = s.rect(s.one(".note:not(.bye)"));
    y + h
}

/// My Hello is the same, and still the half that seals is not ours.
#[test]
fn a_changed_lock_is_said_in_the_note_and_in_the_row() {
    let keys = std::sync::Arc::new(super::signed::Memory::default());
    let before = Logins::new(keys.clone());
    before.opens(b"what Hello signs for me", &[]).unwrap();
    before.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    let vault = |keys: &super::signed::Memory| -> serde_json::Value {
        serde_json::from_slice(&keys.read("vault").unwrap().unwrap()).unwrap()
    };
    // The one that somebody else puts there says that it is of my Hello.
    let (mut mine, theirs) = (vault(&keys), std::sync::Arc::new(super::signed::Memory::default()));
    Logins::new(theirs.clone()).opens(b"what Hello signs for them", &[]).unwrap();
    mine["lock"] = vault(&theirs)["lock"].take();
    keys.write("vault", &serde_json::to_vec(&mine).unwrap()).unwrap();
    let mut s = Screen::new();
    let thing = page(&mut s);
    signed(&mut s);
    super::web(&mut s.window.nova).signed.logins = Some(Logins::new(keys));
    hello(&mut s, [me()]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    assert_eq!(after(&s), (1, 1));
    let said = s.window.nova.note().unwrap_or_default().to_owned();
    assert!(said.contains("changed how passwords are protected") && !said.contains("reset"), "{said}");
    says(&mut s, News::SignIn(None));
    s.window.nova.tell("Copied");
    s.run(400.0);
    let ([_, y, _, h], [_, short, _, _]) = (s.rect(s.one(".pane.on")), s.rect(s.one(".note:not(.bye)")));
    assert!(short >= y + h, "{short} is over the page, whose pane ends at {}", y + h);
    s.run(8000.0);
    assert!(s.says(".note:not(.bye)").starts_with(&said), "it does not go by its time: {}", s.text());
    let long = ends(&mut s);
    assert!(long <= y + h - 16.0, "{long} is over the edge of the page, whose pane ends at {}", y + h);
    s.press(".note .page-way");
    s.run(400.0);
    assert!(
        s.all(".note").is_empty() && crate::control::connected::in_front(&s.window.nova),
        "seen, and there is more about it"
    );
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    websites(&mut s);
    assert!(s.says(".site-says").contains("Change them on their sites"), "a note goes, and this is to be read again");
}

#[test]
fn only_the_very_first_password_that_is_kept_asks_hello() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    signed(&mut s);
    hello(&mut s, [Hello::Closed, me()]);
    offers(&mut s, "ada");
    s.press(".page-sign .page-does");
    assert!(it(&s, thing).offer.is_some() && s.window.nova.note().is_some_and(|it| it.contains("nothing was saved")));
    s.press(".page-sign .page-does");
    assert!(it(&s, thing).offer.is_none());
    offers(&mut s, "bob");
    s.press(".page-sign .page-does");
    assert_eq!(after(&s).0, 2);

    // The next time Nova begins it can seal, and has to ask before it opens. No to a question asks nobody.
    let keys = std::sync::Arc::new(super::signed::Memory::default());
    Logins::new(keys.clone()).opens(b"what Hello signs for me", &[]).unwrap();
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    let all = Logins::new(keys);
    super::web(&mut s.window.nova).signed.logins = Some(all.clone());
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    offers(&mut s, "bob");
    s.press(".page-sign .page-does");
    assert_eq!(after(&s).0, 0);
    websites(&mut s);
    s.run(64.0);
    let row = "[id='site-shop.example']";
    s.press(&format!("{row} .plug-entry"));
    assert!(s.says(row).contains(&format!(", locked. {HELLO} opens them")), "{}", s.says(row));
    s.press(&format!("{row} [data-does=anew]"));
    s.types("second-word");
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert_eq!((after(&s).0, all.is_open()), (0, false));
}

#[test]
fn hello_is_asked_again_after_the_computer_was_locked() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    super::signed::doors(&mut s.window.nova, &[(DOOR.into(), "ada".into())]);
    hello(&mut s, [me(), Hello::Closed, me()]);
    let mut fills = |s: &mut Screen| {
        forms(s, &["ada"]);
        s.press(".page-sign .page-way");
        after(s)
    };
    assert_eq!([fills(&mut s), fills(&mut s)], [(1, 1), (1, 2)]);
    nova_pages::closes();
    assert_eq!([fills(&mut s), fills(&mut s), fills(&mut s)], [(2, 2), (3, 3), (3, 4)]);
    let says = row(&mut s);
    assert!(says.contains(&format!(", locked. {HELLO} opens them until this computer locks or sleeps.")), "{says}");
}

/// Its answer lay there while the computer was locked.
#[test]
fn a_yes_from_before_the_computer_was_locked_fills_in_nothing() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    web(&mut s.window.nova).signed.hello_stands = Some(vec![]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    let answers = web(&mut s.window.nova).signed.hello_stands.take().unwrap();
    nova_pages::closes();
    answers.into_iter().for_each(|then| then(&mut s.window.nova, me()));
    s.run(64.0);
    assert!(!super::signed::logins(&mut s.window.nova).is_open());
    assert_eq!(after(&s), (1, 0));
    assert!(s.window.nova.note().is_some_and(|it| it.contains("nothing was filled in")));
}

/// Nobody knows then whether it can be locked. The password was typed, so it is kept, says how it lies there, and is locked
/// the next time.
#[test]
fn what_is_kept_while_hello_does_not_answer_is_locked_the_next_time() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    signed(&mut s);
    let keys = std::sync::Arc::new(super::signed::Memory::default());
    web(&mut s.window.nova).signed.logins = Some(Logins::new(keys.clone()));
    let holds = |words: &str| String::from_utf8_lossy(&keys.read(DOOR).unwrap().unwrap()).contains(words);
    hello(&mut s, [Hello::NoAnswer]);
    offers(&mut s, "ada");
    s.press(".page-sign .page-does");
    assert!(it(&s, thing).offer.is_none() && s.window.nova.note().is_none(), "{:?}", s.window.nova.note());
    // The engine would have kept it.
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    super::signed::doors(&mut s.window.nova, &[(DOOR.into(), "ada".into())]);
    row(&mut s);
    s.press("[id='site-shop.example'] [data-does=anew]");
    s.types("second-word");
    hello(&mut s, [Hello::NoAnswer]);
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert!(holds("second-word"));
    settles(&mut s);
    assert!(s.says("[id='site-shop.example']").contains(", not locked."), "{}", s.says("[id='site-shop.example']"));
    hello(&mut s, [me()]);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    settles(&mut s);
    assert!(holds("sealed") && !holds("second-word"));
}

/// There was none at the first password. The second one is sealed, and the first with it.
#[test]
fn a_hello_that_is_set_up_meanwhile_seals_what_is_there_and_what_comes() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    let keys = std::sync::Arc::new(super::signed::Memory::default());
    web(&mut s.window.nova).signed.logins = Some(Logins::new(keys.clone()));
    let holds = |words: &str| String::from_utf8_lossy(&keys.read(DOOR).unwrap().unwrap()).contains(words);
    super::signed::logins(&mut s.window.nova).keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    super::signed::doors(&mut s.window.nova, &[(DOOR.into(), "ada".into())]);
    hello(&mut s, [Hello::NotThere, me()]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    assert_eq!((after(&s), holds("first-word")), ((1, 1), true));
    websites(&mut s);
    let line = format!("Set up {HELLO}");
    settles(&mut s);
    assert_eq!(s.says(".plug-sites").contains(&line), !cfg!(target_os = "macos"), "{}", s.says(".plug-sites"));
    row(&mut s);
    s.press("[id='site-shop.example'] [data-does=anew]");
    s.types("second-word");
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert_eq!(after(&s).0, 2, "it is asked again when something is to be kept");
    settles(&mut s);
    assert!(!holds("first-word") && !holds("second-word") && holds("sealed"));
    assert!(s.says("[id='site-shop.example']").contains(", locked. "));
    s.press("[id='site-shop.example'] .plug-entry");
    assert!(!s.says(".plug-sites").contains(&line), "{}", s.says(".plug-sites"));
}

/// As in Windows, whose store takes only so much for one site.
#[derive(Default)]
struct Tight(super::signed::Memory);
impl Keys for Tight {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > 400 { Err("No room.".into()) } else { self.0.write(of, bytes) }
    }
    fn room(&self) -> usize {
        400
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

#[test]
fn a_site_that_is_full_goes_on_beside_it_and_all_of_it_is_locked() {
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    let all = Logins::new(std::sync::Arc::new(Tight::default()));
    (0..8).for_each(|n| all.keep(DOOR, &format!("ada{n}"), Secret::new("first-word".into())).unwrap());
    web(&mut s.window.nova).signed.logins = Some(all.clone());
    hello(&mut s, [me()]);
    forms(&mut s, &["ada1"]);
    s.press(".page-sign .page-way");
    settles(&mut s);
    let says = row(&mut s);
    assert!(says.contains(", locked. ") && !all.lies_open(DOOR), "{says}");
    assert_eq!(all.names(DOOR).unwrap().len(), 8);
}

/// I set Windows up anew, and it has another key.
#[test]
fn another_hello_is_said_and_the_new_password_is_kept_with_it() {
    let keys = std::sync::Arc::new(super::signed::Memory::default());
    let before = Logins::new(keys.clone());
    before.opens(b"what Hello signed before", &[]).unwrap();
    before.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    // Nova was started anew since then.
    nova_pages::closes();
    let mut s = Screen::new();
    page(&mut s);
    signed(&mut s);
    super::web(&mut s.window.nova).signed.logins = Some(Logins::new(keys));
    super::signed::doors(&mut s.window.nova, &[(DOOR.into(), "ada".into())]);
    hello(&mut s, [me()]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    settles(&mut s);
    let says = if cfg!(target_os = "macos") { "can't open passwords you saved before." } else { "was reset." };
    assert!(s.window.nova.note().is_some_and(|it| it.contains(says)), "{:?}", s.window.nova.note());
    assert_eq!(after(&s), (1, 1), "the engine says what became of this one");
}

/// The picture of a site, one dot of it.
const DOT: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
    137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0,
    0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// "The GitHub icon in dark mode is really hard to see." A ring as dark as that one, and one in two dark colours.
#[test]
fn a_dark_picture_of_a_site_is_seen_on_the_tab_and_in_the_list() {
    use stencil_ui::color::Rgba8;
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let file = s.folder().join("dark.png");
    for (what, inside) in [("one", Rgba8([0; 4])), ("two", Rgba8([20, 30, 90, 255]))] {
        let dots: Vec<_> = (0..32 * 32_i32)
            .map(|n| match (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2) {
                0..36 => inside,
                36..225 => Rgba8([31, 35, 40, 255]),
                _ => Rgba8([0; 4]),
            })
            .collect();
        stencil_image::write_png(&file, 32, 32, &dots).unwrap();
        says(&mut s, News::Icon(Some(std::fs::read(&file).unwrap())));
        s.over_nothing();
        s.run(400.0);
        let image = s.image();
        if let Ok(folder) = std::env::var("NOVA_PICTURES") {
            for wide in [1440.0, 900.0] {
                s.window.ui.set_viewport(wide, 660.0, 2.0);
                s.run(300.0);
                s.picture(&std::path::Path::new(&folder).join(format!("icon-{what}-{wide}.png")));
            }
        }
        for at in [".tab.on .site-mark", ".opened.on .site-mark"] {
            let node = s.one(at);
            let [x, y, w, h] = s.rect(node).map(|it| it as usize * 2);
            let lit = (y..y + h)
                .flat_map(|y| (x..x + w).map(move |x| (x, y)))
                .filter(|(x, y)| image.pixels[y * image.width as usize + x].0[1] > 130)
                .count();
            assert!(lit * 4 > w * h, "{what} at {at}: {lit} of {} dots are light", w * h);
        }
    }
}

/// So many dots wide, each as this says, as a file.
fn icon_of(s: &Screen, side: i32, dot: impl Fn(i32, i32) -> [u8; 4]) -> Vec<u8> {
    let dots: Vec<_> = (0..side * side).map(|n| stencil_ui::color::Rgba8(dot(n % side, n / side))).collect();
    let file = s.folder().join("icon.png");
    stencil_image::write_png(&file, side as u32, side as u32, &dots).unwrap();
    std::fs::read(&file).unwrap()
}

/// Stripes of one dot each are stripes on the screen, and not one grey.
#[test]
fn each_dot_of_the_picture_of_a_site_is_one_of_the_screen() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let stripes = icon_of(&s, 32, |x, _| if x % 2 == 0 { [255; 4] } else { [200, 0, 0, 255] });
    says(&mut s, News::Icon(Some(stripes)));
    s.over_nothing();
    s.run(400.0);
    let image = s.image();
    for at in [".tab.on .site-mark", ".opened.on .site-mark"] {
        let [x, y, w, h] = s.rect(s.one(at)).map(|it| (it * 2.0).round() as usize);
        assert_eq!((w, h), (32, 32), "{at}");
        let row = &image.pixels[(y + h / 2) * image.width as usize + x..][..w];
        // Its corners are round, and its middle is whole.
        let green: Vec<_> = row[4..28].iter().map(|it| it.0[1]).collect();
        assert!(green.as_chunks::<2>().0.iter().all(|[a, b]| *a > 250 && *b < 5), "{at}: {green:?}");
    }
}

/// Google has papers and tables at one site. A count in the picture is of now, and the bookmark has the plain one.
#[test]
fn a_page_keeps_the_picture_it_came_with_and_shows_the_one_it_has_now() {
    let mut s = Screen::new();
    page(&mut s);
    let red = |s: &Screen, red: u8| icon_of(s, 32, |_, _| [red, 0, 0, 255]);
    let known = |s: &Screen, at: &str| seen(&s.window.nova).known.icon(at).map(|it| it.0.bytes[0]);
    let (paper, table) = ("https://docs.test/paper/1", "https://docs.test/table/1");
    for (at, dots) in [(paper, 100), (table, 200)] {
        let icon = red(&s, dots);
        says(&mut s, News::Loading);
        says(&mut s, News::Address(at.into()));
        // It names it before all of it is there.
        says(&mut s, News::Icon(Some(icon)));
        assert_eq!(known(&s, at).filter(|it| *it == dots), None, "nobody was there yet");
        says(&mut s, News::Loaded { ok: true });
        assert_eq!(known(&s, at), Some(dots));
    }
    let count = red(&s, 250);
    says(&mut s, News::Icon(Some(count)));
    let shown = web(&mut s.window.nova).open.values().find_map(|it| it.icon.as_ref().map(|it| it.0.bytes[0]));
    assert_eq!((shown, known(&s, table), known(&s, paper)), (Some(250), Some(200), Some(100)));
}

/// Before and after beside each other, eight times as large: `NOVA_PICTURES=<folder>`. Before, a page that names 16, 32 and
/// lines gave the one of 16.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_dots_of_an_icon() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let ring = |side: i32, ink: [u8; 3], ground: Option<[u8; 3]>| {
        move |x: i32, y: i32| {
            let (n, half) = (4, side as f32 / 2.0);
            let parts = (0..n * n).map(|k| ((k % n) as f32 / 4.0 + 0.125, (k / n) as f32 / 4.0 + 0.125));
            let inked = parts.filter(|(a, b)| {
                let (x, y) = ((x as f32 + a - half) / half, (y as f32 + b - half) / half);
                let away = x.hypot(y);
                (0.62..0.88).contains(&away) || away < 0.62 && (x - y).abs() < 0.16
            });
            let part = inked.count() as f32 / 16.0;
            match ground {
                Some(ground) => {
                    let mix = |c: usize| (f32::from(ground[c]) * (1.0 - part) + f32::from(ink[c]) * part) as u8;
                    [mix(0), mix(1), mix(2), 255]
                }
                None => [ink[0], ink[1], ink[2], (part * 255.0) as u8],
            }
        }
    };
    let kinds = [
        ("colour", [255, 255, 255], Some([94, 106, 210])),
        ("dark", [31, 35, 40], None),
        ("two-dark", [90, 40, 120], Some([24, 28, 40])),
    ];
    const LARGE: usize = 8;
    for look in ["night", "ultra"] {
        for (name, ink, ground) in kinds {
            let mut shots = vec![];
            for side in [16, 32] {
                let mut s = Screen::new();
                page(&mut s);
                came(&mut s, "Start");
                s.window.nova.act(|d| _ = d.set("frame", look));
                s.window.ui.set_viewport(1440.0, 900.0, 2.0);
                let icon = icon_of(&s, side, ring(side, ink, ground));
                says(&mut s, News::Icon(Some(icon)));
                s.over_nothing();
                s.run(500.0);
                let image = s.image();
                for at in [".tab.on .site-mark", ".opened.on .site-mark"] {
                    let [x, y, ..] = s.rect(s.one(at)).map(|it| (it * 2.0).round() as usize);
                    let part =
                        (0..48 * 48).map(|n| image.pixels[(y - 8 + n / 48) * image.width as usize + x - 8 + n % 48]);
                    shots.push(part.collect::<Vec<_>>());
                }
            }
            // Above the tab, below the list. Left before, right after.
            let wide = 96 * LARGE;
            let dots = (0..wide * wide).map(|n| {
                let (x, y) = (n % wide / LARGE, n / wide / LARGE);
                shots[x / 48 * 2 + y / 48][y % 48 * 48 + x % 48]
            });
            let file = folder.join(format!("dots-{name}-{look}.png"));
            stencil_image::write_png(&file, wide as u32, wide as u32, &dots.collect::<Vec<_>>()).unwrap();
        }
    }
}

/// With many tabs there is room for nothing but the picture.
#[test]
fn a_tab_has_the_picture_of_its_site() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Start");
    let tab = |s: &Screen| s.all(".tab.on .site-mark").len();
    assert_eq!((tab(&s), s.all(".tab.on .mark .ico").len()), (0, 1), "until the site has said its own");
    says(&mut s, News::Icon(Some(DOT.to_vec())));
    assert_eq!((tab(&s), s.all(".tab.on .mark .ico").len()), (1, 0));
    assert_eq!(
        (s.all(".opened.on .site-mark").len(), s.all(".opened.on .mark .ico").len()),
        (1, 0),
        "at the left as well"
    );
    says(&mut s, News::Address("https://other.test/".into()));
    says(&mut s, News::Icon(None));
    assert_eq!(tab(&s), 0, "another site has none");
    // One that sleeps since the last time has it before it is loaded again.
    says(&mut s, News::Address("https://example.test/start".into()));
    web(&mut s.window.nova).open.remove(&one);
    new_page(&mut s);
    assert_eq!(s.all(".tab .site-mark").len(), 1);
}

fn loads(s: &mut Screen, file: &std::path::Path, state: Download) {
    says(s, News::Download { file: file.to_owned(), state });
}

/// It says where the file is until I am done with it, and takes me there.
#[test]
fn a_download_says_where_it_is() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Start");
    let folder = tempfile::tempdir().unwrap();
    let (file, shows, opens) =
        (folder.path().join("report.pdf"), ".page-load [data-does=show]", ".page-load [data-does=open]");
    std::fs::write(&file, "words").unwrap();
    loads(&mut s, &file, Download::Started);
    assert!(s.says(".page-load").contains("Downloading report.pdf"), "{}", s.says(".page-load"));
    assert!(
        s.all(shows).is_empty() && s.all(".page-trouble").is_empty(),
        "it is not there yet, and the page stays in sight"
    );
    loads(&mut s, &file, Download::Done);
    s.run(60_000.0);
    assert!(s.says(".page-load").contains("report.pdf saved to "), "{}", s.says(".page-load"));
    s.press(shows);
    assert!(s.all(".page-load").is_empty());
    loads(&mut s, &file, Download::Done);
    s.press(opens);
    let at = file.display();
    assert_eq!(s.window.nova.went, [format!("show {at}"), format!("open {at}")]);
    // By key, and with the cross.
    loads(&mut s, &file, Download::Done);
    s.window.nova.focus_box();
    s.key(Key::Escape, PLAIN);
    assert!(s.all(".page-load").is_empty());
    // Somebody took it away meanwhile.
    loads(&mut s, &file, Download::Done);
    std::fs::remove_file(&file).unwrap();
    s.press(opens);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("no longer exists")) && s.window.nova.went.len() == 2);
    loads(&mut s, &file, Download::Stopped);
    assert!(s.says(".page-load").contains("Download stopped: report.pdf") && s.all(opens).is_empty());
    s.press(".page-load [data-does=again]");
    assert!(s.all(".page-load").is_empty());
    assert!(super::did(&s.window.nova).iter().any(|(_, it)| it.contains("again ") && it.contains("report.pdf")));
    loads(&mut s, &file, Download::Stopped);
    // The next page has nothing to do with it.
    says(&mut s, News::Loading);
    assert!(s.all(".page-load").is_empty());
    // What an agent loads is the agent's.
    says(&mut s, News::Held(Holder::Agent(uuid::Uuid::from_u128(1))));
    loads(&mut s, &file, Download::Done);
    assert!(s.all(".page-load").is_empty() && s.window.nova.note().is_some());
    assert_eq!(front(&s), Some(thing));
}

#[test]
fn a_download_on_a_disk_that_is_away_keeps_the_way_there() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    let disk = tempfile::tempdir().unwrap();
    let (folder, away) = (disk.path().join("stick"), disk.path().join("away"));
    let (file, shows) = (folder.join("report.pdf"), ".page-load [data-does=show]");
    std::fs::create_dir(&away).unwrap();
    std::fs::write(away.join("report.pdf"), "words").unwrap();
    loads(&mut s, &file, Download::Done);
    s.press(shows);
    assert_eq!(s.window.nova.note(), Some("Can't find the folder stick."));
    assert!(s.window.nova.went.is_empty() && s.all(shows).len() == 1);
    std::fs::rename(&away, &folder).unwrap();
    s.press(shows);
    assert_eq!(s.window.nova.went, [format!("show {}", file.display())]);
}

/// A large one takes a while: how far it is, and the way to end it.
#[test]
fn a_large_download_says_how_far_it_is_and_can_be_stopped() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Start");
    let (file, stop) = (std::env::temp_dir().join("film.zip"), ".page-load [data-does=stop]");
    loads(&mut s, &file, Download::Started);
    loads(&mut s, &file, Download::Comes(42));
    assert!(s.says(".page-load").contains("42% of film.zip"), "{}", s.says(".page-load"));
    // Put aside it stays aside until it is there.
    s.press(".page-load [aria-label=Close]");
    loads(&mut s, &file, Download::Comes(43));
    assert!(s.all(".page-load").is_empty() && s.window.nova.note().is_none());
    loads(&mut s, &file, Download::Done);
    assert_eq!((s.all(".page-load").len(), s.all(stop).len()), (1, 0));
    loads(&mut s, &file, Download::Started);
    s.press(stop);
    assert_eq!(did(&s, "stop "), [(thing, file.display().to_string())]);
    assert!(s.all(".page-load").is_empty());
    // One that is all there is of its page ends the same way, and can be begun again.
    says(&mut s, News::Address("https://example.test/film.zip".into()));
    super::page_mut(&mut s.window.nova, thing).unwrap().came = false;
    loads(&mut s, &file, Download::Started);
    s.press(stop);
    assert!(s.says(".page-trouble").contains("Download stopped: film.zip"));
    assert_eq!(s.all(".page-trouble [data-does=again]").len(), 1);
}

/// A page that is done with keeps nobody from their file, and says so.
#[test]
fn a_download_goes_on_when_its_page_is_done_with() {
    let mut s = Screen::new();
    let (thing, file) = (page(&mut s), std::env::temp_dir().join("film.zip"));
    came(&mut s, "Start");
    let note = |s: &Screen| s.window.nova.note().unwrap_or_default().to_owned();
    loads(&mut s, &file, Download::Started);
    loads(&mut s, &file, Download::Comes(42));
    s.window.nova.act(|d| d.settle(thing, true));
    s.run(48.0);
    assert!(!seen(&s.window.nova).open.contains_key(&thing));
    assert_eq!(note(&s), "Still downloading film.zip");
    loads(&mut s, &file, Download::Comes(43));
    assert_eq!(note(&s), "Still downloading film.zip", "how far it is keeps nobody from their work");
    loads(&mut s, &file, Download::Done);
    assert!(note(&s).starts_with("film.zip saved to "), "{}", note(&s));
    loads(&mut s, &file, Download::Stopped);
    assert_eq!(note(&s), "Download stopped: film.zip");
}

/// An address that is only a file leaves no empty page without a word.
#[test]
fn a_page_that_is_only_a_file_says_so_in_its_middle() {
    let mut s = Screen::new();
    page(&mut s);
    let file = std::env::temp_dir().join("tool.zip");
    loads(&mut s, &file, Download::Started);
    says(&mut s, News::Loaded { ok: false });
    assert!(s.says(".page-trouble").contains("Downloading tool.zip"), "{}", s.says(".page-trouble"));
    assert_eq!(keyboard(&s), None, "there is no page that could take Tab: it leads to Stop");
    loads(&mut s, &file, Download::Done);
    assert_eq!(s.all(".page-trouble [data-does=open]").len(), 1);
    assert!(s.all(".page-sign").is_empty(), "said once");
}

#[test]
fn a_page_that_loads_can_be_stopped() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    assert_eq!((s.all("[aria-label=Stop]").len(), s.all("[aria-label=Reload]").len()), (1, 0));
    s.press("[aria-label=Stop]");
    assert!(!it(&s, thing).loading);
    assert_eq!((s.all(".page-line-top [aria-label=Stop]").len(), s.all("[aria-label=Reload]").len()), (0, 1));
}

/// Which of many it comes from, and one press ends it without going there.
#[test]
fn a_tab_that_is_heard_says_so_and_is_silenced_by_a_press() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Music");
    assert!(s.all(".tab-sound, .page-sound").is_empty());
    says(&mut s, News::Sound { plays: true, silent: false });
    // Many tabs leave no room for it: in the line of its address it always stands.
    s.press(".page-sound[title=\"Mute\"]");
    assert_eq!(did(&s, "silence ").pop(), Some((one, "true".into())));
    s.shot("page-sound");
    new_page(&mut s);
    let two = front(&s);
    assert_ne!(two, Some(one));
    assert!(s.all(".tab-sound").len() == 1 && s.all(".tab-sound.silent").is_empty());
    s.press(".tab-sound");
    assert_eq!((front(&s), did(&s, "silence ").pop()), (two, Some((one, "true".into()))), "one stays where one is");
    says(&mut s, News::Sound { plays: true, silent: true });
    s.press(".tab-sound.silent");
    assert_eq!(did(&s, "silence ").pop(), Some((one, "false".into())));
    // Silenced for good, also between two songs.
    says(&mut s, News::Sound { plays: false, silent: true });
    assert_eq!(s.all(".tab-sound").len(), 1);
    says(&mut s, News::Sound { plays: false, silent: false });
    assert!(s.all(".tab-sound").is_empty());
}

/// It shows in the strip and in the list, also of a tab that nobody looks at, and one press ends it without going there.
#[test]
fn who_listens_or_sees_is_red_in_each_tab_and_ends_with_a_press() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Call");
    let call = |what| ("https://www.call.example".to_owned(), what);
    let live =
        |s: &Screen| (s.all(".tab .on-air").len(), s.all(".opened .on-air").len(), s.all(".session .on-air").len());
    new_page(&mut s);
    let two = front(&s);
    assert!(two != Some(one) && live(&s) == (0, 0, 0));
    says(&mut s, News::Listens(vec![call(May::Hear)]));
    assert_eq!(live(&s), (1, 1, 0));
    assert_eq!(s.all("[aria-label^='Microphone in use by call.example.']").len(), 3);
    says(&mut s, News::Listens(vec![call(May::Hear), call(May::See)]));
    assert_eq!(s.all("[aria-label^='Microphone and camera in use by call.example.']").len(), 3);
    let anyone = |s: &mut Screen| s.rect(s.one(".anyone .on-air"))[2];
    assert_eq!(anyone(&mut s), 0.0, "where the tabs are all in sight one sign for each is enough");
    // A hand that slips off the stop button must not pick up the tab behind it.
    let from = s.middle(s.one(".tab .on-air"));
    s.carries(from, (700.0, 400.0));
    assert!(s.all(".carried").is_empty());
    s.does(stencil_ui::InputEvent::PointerUp {
        x: 700.0,
        y: 400.0,
        button: PointerButton::Primary,
        pointer: Default::default(),
        mods: PLAIN,
    });
    s.run(100.0);
    for (n, button) in [".tab .on-air", ".opened .on-air", ".anyone .on-air"].into_iter().enumerate() {
        if n == 2 {
            // Without the list, and where the tabs scroll away, one stands beside the plus.
            s.window.ui.set_viewport(700.0, 800.0, 1.0);
            s.run(400.0);
            assert!(anyone(&mut s) > 0.0);
        }
        s.press(button);
        let ended: Vec<_> = did(&s, "lets ").into_iter().map(|(_, what)| what).skip(2 * n).collect();
        assert_eq!(ended, ["https://www.call.example Hear false", "https://www.call.example See false"]);
        assert_eq!(front(&s), two, "one stays where one is");
    }
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Stopped. The page reloads and has to ask again.")));
    says(&mut s, News::Listens(vec![]));
    assert_eq!(live(&s), (0, 0, 0));
}

/// A page that my session carries stands in no list by itself, and its tab can be closed while it goes on.
#[test]
fn who_listens_beside_a_talk_is_told_by_its_session() {
    let mut s = Screen::new();
    let (thread, _) = at_work(&mut s);
    let kind = Kind::Page { url: "https://call.example/".into(), profile: Profile::Mine };
    let n = &mut s.window.nova;
    let beside = n.act(|d| d.start_beside(thread, kind, "Call"));
    web(n).open.values_mut().for_each(|p| p.id = None);
    web(n).open.insert(beside, Page { id: Some(ID), mine: true, ..Page::new("https://call.example/".into()) });
    go(&mut s, thread);
    says(&mut s, News::Listens(vec![("https://call.example".into(), May::Hear)]));
    assert_eq!((s.all(".tab .on-air").len(), s.all(".session .on-air").len()), (1, 1));
    let tab = s.window.nova.desk.tab().unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(64.0);
    assert_eq!((s.all(".tab-place:not(.bye) .on-air").len(), s.all(".session .on-air").len()), (0, 1));
    says(&mut s, News::Listens(vec![]));
    s.run(64.0);
    assert!(!seen(&s.window.nova).open.contains_key(&beside), "the call is over, and nobody sees the page");
}

/// What I let a site do stands in its row in Connections until Nova is closed, with a switch for each.
#[test]
fn a_yes_to_a_site_can_be_taken_back_in_connections() {
    let mut s = Screen::new();
    let thing = page(&mut s);
    signed(&mut s);
    let wants = |s: &mut Screen, origin: &str, what, answer: &str| {
        s.window.nova.act(|d| d.go(View::Thing(thing)));
        says(s, News::Wishes(Some(Wish { origin: origin.into(), what })));
        s.run(600.0);
        s.press(answer);
        websites(s);
        s.run(64.0);
    };
    wants(&mut s, "https://no.example", May::Hear, "[data-does=no]");
    assert!(s.all("[id='site-no.example']").is_empty(), "a no is no row");
    wants(&mut s, "https://meet.call.example", May::Hear, "[data-does=allow]");
    let row = "[id='site-call.example']";
    s.press(&format!("{row} .plug-entry"));
    let says = s.says(row);
    assert!(says.contains("meet.call.example can use your microphone"), "{says}");
    assert!(
        !says.contains("Let agents search your browsing history")
            && !says.contains("Sign in")
            && !says.contains("Signed out"),
        "nobody was ever signed in there: {says}"
    );
    for on in ["false", "true"] {
        s.press(&format!("{row} [role=switch]"));
        assert_eq!(did(&s, "lets ").pop().unwrap().1, format!("https://meet.call.example Hear {on}"));
        assert_eq!(s.all(&format!("{row} [role=switch][aria-checked={on}]")).len(), 1);
    }
    // Where one is signed in it stands in the same row.
    wants(&mut s, "https://www.shop.example", May::See, "[data-does=allow]");
    let row = "[id='site-shop.example']";
    s.press(&format!("{row} .plug-entry"));
    let says = s.says(row);
    assert!(
        says.contains("shop.example can use your camera") && says.contains("Agents can use your account"),
        "{says}"
    );
}

/// A Mac that has the microphone shut for Nova asks nobody, and the page only says that it may not. Windows
/// has no such line in the settings, and its engine never says that it was refused.
#[cfg(target_os = "macos")]
#[test]
fn a_page_that_the_mac_refuses_the_microphone_leads_me_to_where_i_allow_it() {
    use crate::over::rights;
    use nova_windows::Right;
    let mut s = Screen::new();
    let thing = page(&mut s);
    came(&mut s, "Call");
    says(&mut s, News::Download { file: "C:/x/notes.txt".into(), state: Download::Done });
    says(&mut s, News::Refused(May::Hear));
    assert!(s.all(".page-refused").is_empty(), "I said no myself a moment ago, and the Mac has nothing shut");
    s.window.nova.my::<rights::Page>().pretend_shut = vec![Right::Listen, Right::Camera];
    says(&mut s, News::Refused(May::Hear));
    assert!(
        s.says(".page-refused").contains("macOS isn't letting Nova use the microphone."),
        "{}",
        s.says(".page-refused")
    );
    assert_eq!(
        (s.all(".page-sign").len(), keyboard(&s)),
        (1, Some(thing)),
        "one pill at a time, and it takes no keyboard"
    );
    let ask = News::Wishes(Some(Wish { origin: "https://call.example".into(), what: May::Place }));
    says(&mut s, ask);
    assert_eq!((s.all(".page-sign").len(), s.all(".page-wish").len()), (1, 1), "a question comes first");
    says(&mut s, News::Wishes(None));
    s.press(".page-refused [data-does=no]");
    s.run(64.0);
    assert_eq!((s.all(".page-refused").len(), s.all(".page-load").len()), (0, 1));
    // It goes with the page that was refused.
    says(&mut s, News::Refused(May::Hear));
    says(&mut s, News::Loading);
    assert!(s.all(".page-refused").is_empty());
    says(&mut s, News::Loaded { ok: true });

    for (what, line, name) in [(May::Hear, "listen", "microphone"), (May::See, "camera", "camera")] {
        says(&mut s, News::Refused(what));
        assert!(s.says(".page-refused").contains(&format!("macOS isn't letting Nova use the {name}.")));
        s.press(".page-refused [data-does=allow]");
        s.run(600.0);
        assert_eq!(s.all(&format!("#right-do-{line}:focus")).len(), 1, "to its very line");
        assert_eq!(s.says(&format!("#right-do-{line}")), "Open System Settings");
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
        assert!(s.all(".page-refused").is_empty());
    }
    // Whoever never met a shut camera is not bothered with it.
    s.window.nova.my::<rights::Page>().pretend_shut.clear();
    crate::control::open(&mut s.window.nova, crate::control::List::Computers);
    s.run(1_200.0);
    assert_eq!((s.all("#right-camera").len(), s.all("#right-listen").len()), (0, 1));
}

/// `NOVA_PICTURES=<folder>`: a page that the Mac refused, and where its button leads.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_page_that_the_mac_refused() {
    use crate::over::rights;
    use nova_windows::Right;
    let mut takes = crate::talk::tests::takes();
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Call");
    s.window.nova.my::<rights::Page>().pretend_shut = vec![Right::Camera, Right::Listen];
    for (wide, name) in [(1100.0, "wide"), (560.0, "narrow")] {
        s.window.ui.set_viewport(wide, 760.0, 2.0);
        says(&mut s, News::Refused(May::See));
        s.run(600.0);
        takes(&mut s, &format!("refused-{name}"));
    }
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.run(300.0);
    s.press(".page-refused [data-does=allow]");
    s.run(1_200.0);
    takes(&mut s, "refused-leads");
}

/// A page would wait for ever for an answer that nobody was asked for.
#[test]
fn a_site_that_wants_the_microphone_waits_for_my_word() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Call");
    let wish = |what| News::Wishes(Some(Wish { origin: "https://www.call.example".into(), what }));
    let told = |s: &Screen| did(s, "allow ").into_iter().map(|(at, yes)| (at, yes == "true")).collect::<Vec<_>>();
    let foot = News::Download { file: "C:/x/notes.txt".into(), state: Download::Done };
    says(&mut s, foot);
    assert_eq!(s.all(".page-sign").len(), 1);
    says(&mut s, wish(May::Hear));
    assert!(s.says(".page-sign").contains("call.example wants to use your microphone."), "{}", s.says(".page-sign"));
    assert_eq!(s.all(".page-sign").len(), 1, "one pill at a time");
    assert_eq!(keyboard(&s), Some(one), "it takes the keyboard from nobody");
    // A page may put its question under a pointer that is about to press. How long it stands there is told by the last
    // picture, so there has to be one when a yes counts.
    let (now, due) = (s.window.nova.clock, s.window.nova.turn());
    assert!(due.is_some_and(|at| at > now && at <= now + 0.5), "a press on Yes would do nothing: {due:?} of {now}");
    s.press(".page-wish [data-does=allow]");
    assert!(told(&s).is_empty() && s.all(".page-wish").len() == 1);
    s.run(600.0);
    s.press(".page-wish [data-does=allow]");
    assert_eq!(told(&s), [(one, true)]);
    assert!(s.all(".page-wish").is_empty() && s.all(".page-load").len() == 1, "what was there before comes back");
    assert_eq!(keyboard(&s), Some(one));

    // By key alone, and the first that has it is the no.
    says(&mut s, wish(May::See));
    s.key(Key::Char('l'), Modifiers { shift: true, ..CTRL });
    s.run(64.0);
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert_eq!(told(&s).last(), Some(&(one, false)));
    says(&mut s, wish(May::Place));
    s.key(Key::Char('l'), Modifiers { shift: true, ..CTRL });
    s.key(Key::Escape, PLAIN);
    s.run(64.0);
    assert_eq!(
        (told(&s).len(), s.all(".page-wish").len(), s.all(".page-load").len()),
        (3, 0, 1),
        "Escape is a no to the topmost"
    );

    // In a tab behind, its tab says so. What the site takes back is gone.
    new_page(&mut s);
    assert!(s.all(".tab .needs, .opened .needs").is_empty());
    says(&mut s, wish(May::Hear));
    assert_eq!((s.all(".tab .needs").len(), s.all(".opened .needs").len()), (1, 1), "and its line at the left");
    says(&mut s, News::Wishes(None));
    assert!(s.all(".tab .needs, .opened .needs").is_empty());
    // Nobody is asked while an agent has the page.
    go(&mut s, one);
    says(&mut s, wish(May::Hear));
    assert_eq!(s.all(".page-wish").len(), 1);
    says(&mut s, News::Held(Holder::Agent(one.0)));
    assert!(s.all(".page-wish").is_empty());
}

/// "Always" was said to a site where I am. An agent that comes there, or a page of its own, starts nothing with it.
#[test]
fn what_i_let_a_site_start_no_agent_starts() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Call");
    let it = Start {
        origin: "https://call.example".into(),
        address: "zoommtg://join?x=1".into(),
        program: Some("Zoom".into()),
    };
    super::signed::lets_start(&mut s.window.nova, &it);
    says(&mut s, News::Starts(it.clone()));
    assert_eq!(did(&s, "starts ").len(), 1, "for me it does");
    says(&mut s, News::Held(Holder::Agent(one.0)));
    says(&mut s, News::Starts(it.clone()));
    assert_eq!((did(&s, "starts ").len(), s.all(".page-wish").len()), (1, 0), "an agent has the page");
    // Its own page, which nobody has at the moment: that is asked, for it is not where I said it.
    says(&mut s, News::Held(Holder::Nobody));
    web(&mut s.window.nova).open.get_mut(&one).unwrap().mine = false;
    says(&mut s, News::Starts(it));
    assert_eq!((did(&s, "starts ").len(), s.all(".page-wish").len()), (1, 1));
}

/// A site that starts Zoom, or something worse, asks first, and says who it is.
#[test]
fn a_site_that_opens_another_program_asks_once_or_never_again() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Call");
    let start = |origin: &str, address: &str, program: Option<&str>| {
        News::Starts(Start { origin: origin.into(), address: address.into(), program: program.map(Into::into) })
    };
    let zoom = |s: &mut Screen, site: &str| says(s, start(site, "zoommtg://join?x=1", Some("Zoom")));
    let gone = |s: &Screen| did(s, "starts ").into_iter().map(|(_, it)| it).collect::<Vec<_>>();
    zoom(&mut s, "https://call.example");
    assert!(s.says(".page-wish").contains("Open this in Zoom? Requested by call.example."), "{}", s.says(".page-wish"));
    assert_eq!(keyboard(&s), Some(one), "it takes the keyboard from nobody");
    let (now, due) = (s.window.nova.clock, s.window.nova.turn());
    assert!(due.is_some_and(|at| at > now && at <= now + 0.5), "a press on Open would do nothing: {due:?} of {now}");
    s.press(".page-wish [data-does=allow]");
    assert!(gone(&s).is_empty(), "nobody read it yet");
    s.press(".page-wish [data-does=no]");
    assert!(gone(&s).is_empty() && s.all(".page-wish").is_empty());

    // Yes is for this once.
    zoom(&mut s, "https://call.example");
    s.run(600.0);
    s.press(".page-wish [data-does=allow]");
    assert_eq!(gone(&s), ["zoommtg://join?x=1"]);
    zoom(&mut s, "https://call.example");
    assert_eq!(s.all(".page-wish").len(), 1);

    // Always is for this site and this program, and can be taken back where the websites stand.
    s.press(".page-wish .centre-switch");
    s.run(600.0);
    s.press(".page-wish [data-does=allow]");
    zoom(&mut s, "https://call.example");
    assert_eq!((gone(&s).len(), s.all(".page-wish").len()), (3, 0));
    for other in ["https://evil.example", "http://call.example", "https://more.call.example"] {
        zoom(&mut s, other);
        assert_eq!((gone(&s).len(), s.all(".page-wish").len()), (3, 1), "{other}");
        s.press(".page-wish [data-does=no]");
    }
    says(&mut s, start("https://call.example", "vscode://file/x", Some("Code")));
    assert_eq!((gone(&s).len(), s.all(".page-wish").len()), (3, 1), "another program is another question");
    s.key(Key::Escape, PLAIN);
    s.run(64.0);
    assert!(s.all(".page-wish").is_empty(), "Escape is a no");
    let kept = serde_json::to_string(&super::signed::sites(&s.window.nova)).unwrap();
    assert!(kept.contains("zoommtg") && !kept.contains("join"), "what lies in the file: {kept}");
    websites(&mut s);
    s.press("[id='site-call.example'] .plug-entry");
    assert!(s.says("[id='site-call.example']").contains("call.example can open Zoom"));
    s.press("[id='starts-zoommtg-https://call.example']");
    go(&mut s, one);
    zoom(&mut s, "https://call.example");
    assert_eq!((gone(&s).len(), s.all(".page-wish").len()), (3, 1), "it asks again");

    // Who goes elsewhere is not asked for the site that they left, and an agent's page asks nobody.
    says(&mut s, News::Address("https://other.example/".into()));
    assert!(s.all(".page-wish").is_empty());
    says(&mut s, start("https://call.example", "nobody:x", None));
    assert!(s.all(".page-wish").is_empty());
    assert!(s.window.nova.note().is_some_and(|it| it.contains("\"nobody:\"")), "a press that does nothing says why");
    says(&mut s, News::Held(Holder::Agent(one.0)));
    zoom(&mut s, "https://call.example");
    assert!(s.all(".page-wish").is_empty() && gone(&s).len() == 3);
}

// Extensions.

const EVERY: &str = "Can read and change all websites you visit.";

/// A made-up one, as somebody has it in a folder.
fn hat(at: &std::path::Path) -> std::path::PathBuf {
    let words = r#"{ "manifest_version": 3, "name": "Paper Hat", "version": "1", "permissions": ["bookmarks"], "host_permissions": ["<all_urls>"] }"#;
    let folder = at.join("hat");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), words).unwrap();
    folder
}

/// Connections, on a computer that can run them.
fn extends(s: &mut Screen) {
    web(&mut s.window.nova).extensions.there = true;
    s.press("#connections");
    s.run(64.0);
}

/// Scrolls there and presses it.
fn reach(s: &mut Screen, what: &str) {
    if s.all(what).is_empty() {
        s.every();
    }
    let node = s.one(what);
    s.window.ui.scroll_into_view(node, stencil_ui::ScrollBlock::Center);
    s.run(32.0);
    s.press(what);
}

/// "From a file", and what the system's own window says then.
fn from_file(s: &mut Screen, file: &std::path::Path) {
    if s.all("#extension-file").is_empty() {
        s.home();
        s.run(300.0);
    }
    reach(s, "#extension-file");
    let (_, then) = s.window.nova.take_dialogs().pop().expect("a window for files");
    then(&mut s.window.nova, vec![file.into()]);
    s.until("it is read", |s| s.says(".yes-title") == "Add Paper Hat?");
    s.run(400.0);
}

fn adds_it(s: &mut Screen) {
    s.press("#yes");
    s.until("its line", |s| s.all(HAT).len() == 1);
    s.run(400.0);
}

/// What lies in Nova's folder of them.
fn lie(s: &Screen) -> Vec<String> {
    let all = std::fs::read_dir(s.window.nova.data.join("pages/extensions"));
    all.into_iter().flatten().flatten().map(|it| it.file_name().to_string_lossy().into_owned()).collect()
}

const PART: &str = ".shop";
/// Its line at the left, and what it says when it is open.
const HAT: &str = ".shop-yours [id^=extension-]";
const OPEN: &str = "#open-extension";

/// What is scrolled out of sight in Connections lies under the foot there, and is in nobody's way.
#[test]
fn that_an_extension_is_on_is_not_said_over_its_own_row() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    page(&mut s);
    let own = tempfile::tempdir().unwrap();
    let file = hat(own.path());
    extends(&mut s);
    from_file(&mut s, &file);
    adds_it(&mut s);
    s.press(HAT);
    s.run(400.0);
    assert!(s.says(".note").starts_with("Paper Hat is on."), "{}", s.text());
    let (note, more) = (s.rect(s.one(".note")), s.rect(s.one(".shop-open .shop-more")));
    assert!(note[1] >= more[1] + more[3], "{note:?} lies over {more:?}");
}

#[test]
fn an_extension_and_a_site_have_their_plain_signs_and_no_boxes() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    page(&mut s);
    let own = tempfile::tempdir().unwrap();
    let file = hat(own.path());
    extends(&mut s);
    from_file(&mut s, &file);
    s.over_nothing();
    s.run(600.0);
    adds_it(&mut s);
    s.over_nothing();
    s.run(600.0);
    let row = s.one(HAT);
    let ([x, _, w, h], words) = (s.bare_sign(row), s.part(row, "b"));
    assert_eq!(([w, h], s.rect(words)[0]), ([18.0, 18.0], x + 28.0));
}

/// What the page said of a sign-in comes to the engine as it was said, also when nobody knows it.
#[test]
fn whether_one_signs_in_goes_on_as_the_page_said_it() {
    let mut s = Screen::new();
    let at = page(&mut s);
    let said = |sign_in| {
        let it = nova_pages::Answer {
            end: nova_pages::End::Done,
            text: String::new(),
            now: None,
            pictures: vec!["AAAA".into()],
            seen: None,
            left: None,
            sign_in,
            read: vec![],
        };
        super::hand::said(&s.window.nova, at, it).sign_in
    };
    let all = [Some(true), Some(false), None];
    assert_eq!(all.map(said), all);
}

/// What a page did not press for a run comes to the engine, which names it in the result.
#[test]
fn what_a_page_left_out_goes_on_as_the_page_said_it() {
    let mut s = Screen::new();
    let at = page(&mut s);
    let left = Some(nova_model::Undone { does: "Press".into(), what: "Send".into(), site: "shop.example".into() });
    let it = nova_pages::Answer {
        end: nova_pages::End::Left,
        text: "Stopped".into(),
        now: None,
        pictures: vec![],
        seen: None,
        left: left.clone(),
        sign_in: None,
        read: vec![],
    };
    let said = super::hand::said(&s.window.nova, at, it);
    assert_eq!((said.ok, said.signed, said.left), (false, None, left));
}

#[test]
fn an_extension_says_what_it_may_do_before_it_is_added_and_goes_with_all_it_had() {
    let mut s = Screen::new();
    let at = page(&mut s);
    // An agent wants the person's sign-in there, and the question for it is to name the extensions while one is on.
    let named = |s: &Screen| {
        let stops = nova_pages::Answer {
            end: nova_pages::End::Signed,
            text: String::new(),
            now: None,
            pictures: vec![],
            seen: None,
            left: None,
            sign_in: None,
            read: vec![],
        };
        let it = super::hand::said(&s.window.nova, at, stops);
        assert!(it.signed.is_some() && !it.ok);
        it.extended
    };
    let own = tempfile::tempdir().unwrap();
    let file = hat(own.path());
    extends(&mut s);
    assert!(s.all(HAT).is_empty(), "there is none, and the four stand in the shop");
    for it in &nova_pages::extension::OFFERS {
        // The last one has a short name in the shop.
        reach(&mut s, &format!("#add-{}", it.name.to_lowercase().replace(' ', "-")));
        s.run(400.0);
        assert_eq!(s.says(".yes-title"), format!("Add {}?", it.name));
        let says = s.says(".yes-line");
        assert!([it.what(), it.may.into(), it.not()].iter().all(|words| says.contains(words.trim())), "{says}");
        s.press("#yes-no");
        s.run(400.0);
    }

    from_file(&mut s, &file);
    let says = s.says(".yes-line");
    assert!([EVERY, "Some features won't work: your bookmarks."].iter().all(|words| says.contains(words)), "{says}");
    assert!(s.all(HAT).is_empty() && s.all("[id^=extensions-]").is_empty(), "it is not there before I say so");
    s.press("#yes-no");
    s.run(400.0);
    assert!(!s.says(PART).contains("Paper Hat"));
    from_file(&mut s, &file);
    adds_it(&mut s);
    s.press(HAT);
    s.run(300.0);
    assert!(s.says(".shop-of").contains("Paper Hat") && s.says(OPEN).contains(EVERY), "{}", s.says(PART));
    let [key] = &lie(&s)[..] else { panic!("{:?}", lie(&s)) };
    assert!(!key.contains("hat"), "a site cannot guess its address: {key}");
    assert_eq!(named(&s), cfg!(windows));

    // It is still there tomorrow, and off is off.
    let mut s = s.again();
    extends(&mut s);
    s.press(HAT);
    s.run(300.0);
    assert!(s.says(OPEN).contains("Some features won't work: your bookmarks."));
    reach(&mut s, "[id^=uses-]");
    assert!(s.says(OPEN).contains("Off"), "{}", s.says(OPEN));
    // The page of that agent is loaded once one looks at it.
    s.window.nova.act(|d| d.go(View::Thing(at)));
    s.run(100.0);
    assert!(!named(&s));
    s.press("#connections");
    s.run(100.0);
    reach(&mut s, &format!("{OPEN} [data-does=remove]"));
    assert!(s.all(HAT).is_empty() && lie(&s).is_empty(), "{:?}", lie(&s));
    assert!(file.join("manifest.json").exists(), "my own folder is not touched");
}

#[test]
fn another_file_than_the_one_that_was_tried_is_not_added() {
    let mut s = Screen::new();
    page(&mut s);
    extends(&mut s);
    web(&mut s.window.nova).extensions.web = b"another one".to_vec();
    reach(&mut s, "#add-dark-reader");
    s.run(400.0);
    s.press("#yes");
    s.until("a word about it", |s| s.window.nova.note().is_some());
    assert_eq!(
        s.window.nova.note(),
        Some("The downloaded Dark Reader didn't match the tested version, so it wasn't added.")
    );
    s.run(64.0);
    assert!(s.all(HAT).is_empty() && lie(&s).is_empty(), "{:?}", lie(&s));
    assert!(s.all("#add-dark-reader").len() == 1, "one can try again");
}

#[cfg(target_os = "macos")]
/// My page, with a hat at its address that has a picture of its own.
fn hatted(s: &mut Screen, own: &std::path::Path) -> ThingId {
    let mine = page(s);
    let file = hat(own);
    let words = std::fs::read_to_string(file.join("manifest.json")).unwrap();
    let words = words.replacen('{', r#"{ "icons": { "32": "hat.png" },"#, 1);
    std::fs::write(file.join("manifest.json"), words).unwrap();
    stencil_image::write_png(&file.join("hat.png"), 32, 32, &[stencil_ui::color::Rgba8([200, 60, 60, 255]); 32 * 32])
        .unwrap();
    extends(s);
    from_file(s, &file);
    adds_it(s);
    s.press("#connections");
    go(s, mine);
    s.until("its own sign", |s| !s.all(".plug-sign .site-icon").is_empty());
    mine
}

#[cfg(target_os = "macos")]
#[test]
fn an_extension_has_its_own_sign_at_the_address_and_is_switched_off_for_one_site() {
    let mut s = Screen::new();
    let own = tempfile::tempdir().unwrap();
    let mine = hatted(&mut s, own.path());
    let key = lie(&s).remove(0);
    s.press(".plug-sign .icon");
    assert_eq!(did(&s, "extension "), [(mine, key.clone())], "a press opens its window");
    let sign = s.one(".plug-sign .icon");
    s.press_with(sign, stencil_ui::PointerButton::Secondary);
    s.choose("On for example.test");
    s.run(64.0);
    assert_eq!(s.all(".plug-off").len(), 1);
    // On another site it is on.
    says(&mut s, News::Address("https://other.example/".into()));
    assert!(s.all(".plug-sign").len() == 1 && s.all(".plug-off").is_empty());
    says(&mut s, News::Address("https://www.example.test/more".into()));
    assert_eq!(s.all(".plug-off").len(), 1, "all of the site");
    // A press on one that is off asks, and there it goes on again.
    s.run(400.0);
    s.press(".plug-sign .icon");
    assert_eq!(did(&s, "extension ").len(), 1);
    s.choose("On for example.test");
    s.run(64.0);
    assert!(s.all(".plug-off").is_empty());
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_extension_signs() {
    for frame in ["night", "ultra"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.window.nova.act(|d| _ = d.set("frame", frame));
        let own = tempfile::tempdir().unwrap();
        hatted(&mut s, own.path());
        s.shots(&format!("signs-{frame}"), &[(1440.0, 900.0), (480.0, 700.0)], 500.0);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(300.0);
        let sign = s.one(".plug-sign .icon");
        s.press_with(sign, stencil_ui::PointerButton::Secondary);
        s.run(400.0);
        s.shot(&format!("signs-menu-{frame}"));
        s.choose("On for example.test");
        s.run(400.0);
        s.shot(&format!("signs-off-{frame}"));
    }
}

#[test]
fn a_sign_on_my_page_opens_those_that_are_on_and_a_page_of_an_agent_has_none() {
    let mut s = Screen::new();
    let mine = page(&mut s);
    let sign = format!("[id='extensions-{mine}']");
    assert!(s.all(&sign).is_empty(), "nothing is on");
    let own = tempfile::tempdir().unwrap();
    let file = hat(own.path());
    extends(&mut s);
    from_file(&mut s, &file);
    adds_it(&mut s);
    s.press("#connections");
    go(&mut s, mine);
    s.press(&sign);
    s.run(320.0);
    // Below it stands the switch for this site, where the engine has one.
    let switch = if nova_pages::extension::BY_SITE { "Paper Hat on example.test" } else { "" };
    assert_eq!(s.says(".pop"), format!("Paper Hat{switch}"));
    s.press(".pop [role=menuitem]");
    let key = lie(&s).remove(0);
    assert_eq!(did(&s, "extension "), [(mine, key.clone())]);
    // A page of its own is called by its name.
    says(&mut s, News::Address(format!("{}options.html", nova_pages::extension::door(&key))));
    assert!(address(&s).contains("Paper Hat") && !address(&s).contains(&key), "{}", address(&s));
    // It brings a page of mine to the front.
    new_page(&mut s);
    says(&mut s, News::WantsFront);
    assert_eq!(front(&s), Some(mine));
    // The same page, were it an agent's.
    super::page_mut(&mut s.window.nova, mine).unwrap().mine = false;
    s.run(64.0);
    assert!(s.all(&sign).is_empty());
    // On a system that cannot run them nothing of all this shows.
    super::page_mut(&mut s.window.nova, mine).unwrap().mine = true;
    s.run(64.0);
    assert_eq!(s.all(&sign).len(), 1);
    web(&mut s.window.nova).extensions.there = false;
    s.press("#connections");
    s.run(64.0);
    assert!(
        s.all(&sign).is_empty() && s.all(HAT).is_empty() && s.all("#extension-file").is_empty(),
        "{}",
        s.says(PART)
    );
}

/// Of all that an agent can use nothing has a word for them. That none gets into a page of mine: `nova-pages`, extensions.
#[test]
fn no_tool_of_an_agent_knows_extensions() {
    let tools = nova_mcp::TOOLS.to_lowercase();
    assert!(tools.contains("page") && !tools.contains("extension"));
}

#[test]
fn matching_pages_take_back_the_one_with_the_hand() {
    let mut s = Screen::new();
    let twin = page(&mut s);
    web(&mut s.window.nova).open.get_mut(&twin).unwrap().id = Some(PageId(8));
    let (thread, chosen) = at_work(&mut s);
    assert_ne!(chosen, twin);
    says(&mut s, News::Hand { at: [40.0, 50.0], presses: true });
    assert_eq!(it(&s, chosen).hand.as_ref().unwrap().presses, 1);
    assert!(it(&s, twin).hand.is_none());
    go(&mut s, chosen);
    s.press(".page-yours .page-take");
    assert_eq!(did(&s, "take"), [(chosen, String::new())]);
    says(&mut s, News::Held(Holder::Person));
    assert!(s.says(".page-yours").contains("You're in control. The agent is paused."));
    assert!(it(&s, twin).hand.is_none());
    s.window.nova.act(|d| d.stop(thread));
}

/// The address box, a site that proves nothing and the sign-ins that are kept: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_addresses_and_sign_ins() {
    const WIDE: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (480.0, 900.0)];
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Bread and salt");
    was_at(
        &mut s,
        &[
            ("https://bread.example/", "Bread"),
            ("https://bread.example/white/loaf", "A white loaf"),
            ("https://salt.example/", "Salt for bread"),
        ],
    );
    s.key(Key::Char('l'), CTRL);
    s.run(48.0);
    s.instead("br");
    s.shots("address", &WIDE, 400.0);
    s.key(Key::Escape, PLAIN);
    for black in [false, true] {
        s.window.nova.act(|d| _ = d.set("frame", if black { "ultra" } else { "night" }));
        for (name, address) in [
            ("short", "https://x.io/://bank.com/login"),
            (
                "long",
                "https://signin.bank.com.accounts.secure.verify.customer.portal.session.login.of.an.evil.example/welcome",
            ),
            ("port", "http://localhost:3000/orders"),
        ] {
            says(&mut s, News::Address(address.into()));
            s.shots(
                &format!("line-{name}-{}", if black { "ultra" } else { "night" }),
                &[(1440.0, 300.0), (600.0, 300.0)],
                300.0,
            );
        }
    }
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    new_page(&mut s);
    s.types("br");
    s.shots("new-tab", &WIDE, 400.0);
    s.instead("");
    s.key(Key::Char('w'), CTRL);
    s.run(400.0);
    forms(&mut s, &["ada", "bob"]);
    s.shots("sign-in-as", &WIDE, 400.0);
    s.key(Key::Escape, PLAIN);
    says(&mut s, News::Failed("Couldn't load the page: the site's identity couldn't be verified.".into()));
    says(&mut s, News::Unproven);
    s.shots("unproven", &WIDE, 400.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.sheet("browser");
    let it = s.one("#visits");
    s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center);
    s.shots("visits", &WIDE, 600.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("#connections");
    s.every();
    let it = s.one("#setup-here");
    s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center);
    s.shots("no-website", &WIDE, 600.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    signed(&mut s);
    let all = super::signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("first-word".into())).unwrap();
    all.keep(DOOR, "bob", Secret::new("second-word".into())).unwrap();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    websites(&mut s);
    s.press("[id='site-shop.example'] .plug-entry");
    s.shots("websites", &WIDE, 600.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("[id='site-shop.example'] .plug-entry");
    // Another width closes a menu, so it is opened anew at each.
    for (wide, high) in WIDE {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(300.0);
        s.press("#bring-over");
        s.run(400.0);
        s.shot(&format!("bring-over-{wide}"));
        s.key(Key::Escape, PLAIN);
        s.run(300.0);
    }
    let mut words = String::from("url,username,password\n");
    (0..20).for_each(|n| words += &format!("https://site{n}.example/,ada,word-{n}\n"));
    brings(&mut s, &words);
    s.shots("brought", &WIDE, 600.0);
}

/// What stands over a page that does not come, or not yet: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_page_that_does_not_come() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut s = Screen::new();
    page(&mut s);
    let shot = |s: &mut Screen, name: &str| {
        for (wide, high) in [(1440.0, 900.0), (900.0, 700.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.picture(&folder.join(format!("state-page-{name}-{wide}.png")));
        }
    };
    shot(&mut s, "loads");
    says(&mut s, News::Failed("Couldn't load the page: there is no network.".into()));
    shot(&mut s, "failed");
    s.press(".page-way:first-child");
    shot(&mut s, "again");
    came(&mut s, "Start");
    loads(&mut s, std::path::Path::new("/tmp/an old film of the harbour in winter.zip"), Download::Started);
    shot(&mut s, "download");
}

const FIRST: u32 = 40;

/// The agent of this talk opened these to work on them, and has them in its hand. As the engine tells it.
pub(crate) fn works_on(s: &mut Screen, talk: ThingId, all: &[(&str, &str, &str)]) -> Vec<ThingId> {
    use nova_model::{Down, Row, Thing};
    let its: Vec<_> = all
        .iter()
        .zip(1..)
        .map(|((url, title, does), n)| {
            let desk = &s.window.nova.desk;
            let (of, id) = (desk.thing(talk).unwrap(), ThingId(uuid::Uuid::from_u128(n)));
            let kind = Kind::Page { url: (*url).into(), profile: Profile::Agents };
            let new = Thing {
                from: Some(talk),
                behind: true,
                rev: of.rev,
                ..Thing::new(id, of.workspace, kind, (*title).into(), crate::nova::now() - 95_000 + n as i64)
            };
            s.window
                .nova
                .act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(new)], anew: false }));
            s.run(100.0);
            let page = PageId(FIRST + n as u32);
            web(&mut s.window.nova).open.get_mut(&id).expect("an agent has it, so it is there").id = Some(page);
            for news in [
                News::Title((*title).into()),
                News::Loaded { ok: true },
                News::Held(Holder::Agent(talk.0)),
                News::Does((*does).into()),
            ] {
                super::hear(&mut s.window.nova, page, news);
            }
            id
        })
        .collect();
    s.run(64.0);
    its
}

/// The engine says this of one of those pages.
pub(crate) fn hears_its_own(s: &mut Screen, thing: ThingId, news: News) {
    let id = it(s, thing).id.expect("the engine has it");
    super::hear(&mut s.window.nova, id, news);
    s.run(64.0);
}

pub(crate) fn talk_at_work(s: &mut Screen) -> ThingId {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#new-tab");
    s.say("wait");
    s.run(48.0);
    let talk = s.window.nova.here().expect("a session");
    s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
    talk
}

/// Whoever opens no page has no engine of the browser in memory, and nobody who opens one waits for it.
#[test]
fn the_engine_is_made_ready_when_something_leads_to_a_page_and_not_before() {
    let begun = || {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.run(2_000.0);
        assert!(!seen(&s.window.nova).warmed, "nobody opened anything");
        s
    };
    let mut s = begun();
    s.over(s.one("#new-tab"));
    s.frame();
    assert!(seen(&s.window.nova).warmed, "the pointer is on what opens one");
    // It began before the picture in which the button answers, and that one came a tenth of a second later.
    let (at, now) = (seen(&s.window.nova).warm_at.unwrap(), s.window.nova.clock);
    assert!(at > now && at < now + 0.05, "it begins at {at}, and the picture is of {now}");
    let mut s = begun();
    s.key(Key::Char('t'), Modifiers { primary: true, ..Default::default() });
    s.run(32.0);
    assert!(seen(&s.window.nova).warmed, "a new tab, by its key");
    let mut s = begun();
    s.say("say See [the shop](https://www.shop.example/list) and [notes](notes.md).");
    s.until("its answer", |s| !s.all(".link-to").is_empty());
    // The box where that was typed looks for pages too. From here on there is only the talk.
    (web(&mut s.window.nova).warmed, web(&mut s.window.nova).warm_at) = (false, None);
    s.run(500.0);
    let links = s.all(".row-answer .link-to");
    assert_eq!((links.len(), seen(&s.window.nova).warmed), (2, false), "a talk alone opens none");
    s.over(links[1]);
    s.run(32.0);
    assert!(!seen(&s.window.nova).warmed, "a file is no page");
    s.over(links[0]);
    s.run(32.0);
    assert!(seen(&s.window.nova).warmed, "a link to a site");
}

/// So many dots of one colour, as the engine makes a picture of a page.
fn dots(wide: u32, high: u32, ink: [u8; 4]) -> crate::files::Seen {
    let mut it = stencil_image::PremulBitmap {
        width: wide,
        height: high,
        pixels: vec![Default::default(); (wide * high) as usize],
    };
    it.pixels.iter_mut().for_each(|dot| dot.0 = ink);
    crate::files::Seen::dots(it)
}

/// The page is one more of a number, and nothing of it is drawn. In the menu it has a line, resting on which shows it large.
#[test]
fn a_page_in_the_background_is_a_number_and_large_while_one_rests_on_its_line() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    let one = works_on(&mut s, talk, &[("https://www.shop.example/list?a=1", "All tables", "Compares prices")])[0];
    let asked = |s: &Screen| did(s, "rests ").into_iter().map(|it| it.1).collect::<Vec<_>>().join(" ");
    s.run(2_000.0);
    assert_eq!(
        (s.all(".pane").len(), s.all(".tool").len(), s.says(".over-sign"), asked(&s)),
        (1, 0, "1".into(), String::new())
    );
    s.press(".over-sign");
    assert_eq!((s.says(".going-name"), s.all(".going-end").len()), ("shop.example".into(), 1));
    assert!(
        s.says(".going .clock").starts_with(|it: char| ('0'..='3').contains(&it)),
        "since its agent has it, and not since it was opened: {}",
        s.says(".going")
    );
    // One goes past it. Resting there a moment is a look: from then on a picture comes when something changed there, without
    // a question each second, and it goes with the pointer.
    let line = s.one(".going-line");
    s.over(line);
    s.run(500.0);
    assert_eq!(asked(&s), "", "one goes past it");
    s.run(200.0);
    assert_eq!(asked(&s), "true");
    super::behind::came(&mut s.window.nova, one, dots(16, 10, [200, 200, 200, 255]));
    s.run(300.0);
    let (look, menu) = (s.rect(s.one(".page-look")), s.rect(s.one(".going")));
    assert!(look[2] == 480.0 && look[3] == 300.0 && look[1] + look[3] <= menu[1], "{look:?} over {menu:?}");
    s.run(3_000.0);
    assert_eq!(asked(&s), "true", "a page that rests is asked nothing");
    s.over_nothing();
    s.run(2_100.0);
    assert_eq!((s.all(".page-look").len(), asked(&s)), (0, "true false".into()));
    // A press: the same page stands beside, and nothing was opened or loaded anew. Its cross puts it back.
    let id = it(&s, one).id;
    s.press(".going-go");
    s.run(300.0);
    assert_eq!(
        (s.all(".pane").len(), s.all(".over-sign, .going").len(), s.window.nova.desk.front()),
        (2, 0, View::Thing(one))
    );
    assert_eq!((it(&s, one).id, it(&s, one).hand.is_some()), (id, true));
    s.press(".tool .cross");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.says(".over-sign"), it(&s, one).id), (1, "1".into(), id));
    assert!(did(&s, "take").is_empty() && did(&s, "close").is_empty(), "its agent notices nothing");
}

/// The large one has the line of the live picture in the talk, and no second one (decided 142). `NOVA_PICTURES=<folder>` gets it.
#[test]
fn one_thin_line_goes_round_the_large_page_over_the_box() {
    let page = include_bytes!("../talk/tests/live/black.jpg");
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        for look in nova_desk::Ground::ALL {
            let mut s = Screen::new();
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.window.ui.set_viewport(wide, high, 2.0);
            let talk = talk_at_work(&mut s);
            let one = works_on(&mut s, talk, &[("https://shop.example/orders", "Your orders", "Reads the orders")])[0];
            s.press(".over-sign");
            s.over(s.one(".going-line"));
            s.run(700.0);
            let dots = stencil_image::Limits::EMBEDDED.decode_premul(page).expect("a picture");
            super::behind::came(&mut s.window.nova, one, crate::files::Seen::dots(dots));
            s.run(600.0);
            s.still(&format!("large-{}-{wide}", look.key()));
            let [x, y, w, h] = s.rect(s.one(".page-look")).map(|it| (it * 2.0).round() as usize);
            let image = s.image();
            let row = (y + h * 7 / 8) * image.width as usize;
            let grey = |x: usize| image.pixels[row + x].rgb().0.iter().map(|it| u32::from(*it)).sum::<u32>() / 3;
            for (side, edge, inwards) in [("left", x, 1), ("right", x + w - 1, -1)] {
                let all: Vec<_> = (0..6).map(|n| grey(edge.saturating_add_signed(n * inwards))).collect();
                let bright = all.iter().filter(|it| **it > all[5] + 8).count();
                assert_eq!(bright, 1, "{wide}, {}, {side}, from its edge inwards: {all:?}", look.key());
            }
        }
    }
}

#[test]
fn a_page_in_the_background_that_needs_me_says_for_what_and_never_comes_up_by_itself() {
    let mut s = Screen::new();
    let talk = talk_at_work(&mut s);
    works_on(&mut s, talk, &[("https://shop.example", "Shop", "Compares prices")]);
    let front = s.window.nova.desk.front();
    let page = PageId(FIRST + 1);
    super::hear(&mut s.window.nova, page, News::YourTurn { words: "Sign in to the shop".into(), reason: Turn::SignIn });
    super::hear(&mut s.window.nova, page, News::Held(Holder::Person));
    s.run(100.0);
    assert_eq!((s.says(".over-sign.calls-you"), s.all(".going").len()), ("1 needs you".into(), 0));
    assert_eq!((s.all(".pane").len(), s.window.nova.desk.front()), (1, front));
    s.press(".over-sign");
    assert_eq!(
        (s.says(".calls-you .going-name"), s.says(".calls-you .going-says")),
        ("shop.example".into(), "Sign in to the shop".into())
    );
    s.over(s.one(".going-line"));
    s.run(500.0);
    assert!(did(&s, "rests ").is_empty(), "nothing of it is shown elsewhere");
    s.press(".going-go");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.all(".page-yours").len()), (2, 1));
}

/// Read an hour with 25 tabs: nine lines and none that closes the tab.
#[test]
fn the_menu_of_the_tab_of_a_page_closes_it() {
    let mut s = Screen::new();
    page(&mut s);
    came_with_its_name(&mut s, "Bread");
    let tab = s.one(".tab.on");
    s.press_with(tab, PointerButton::Secondary);
    s.run(300.0);
    let lines: Vec<_> = s.each(".pop:not(.closing) .mi").iter().map(|it| it.trim().to_owned()).collect();
    assert!(lines.last().is_some_and(|it| it.starts_with("Close tab") && it.ends_with('W')), "{lines:?}");
    assert!(!lines.iter().any(|it| it == "Delete" || it == "Lines per session"), "{lines:?}");
    s.choose("Close tab");
    s.run(300.0);
    assert!(!s.each(".tab").iter().any(|it| it.contains("Bread")));
    s.key(Key::Char('t'), Modifiers { shift: true, ..CTRL });
    s.run(100.0);
    assert!(s.says(".tab.on").contains("Bread"), "and it comes back as every closed one");
}

/// How much of the sign of the page in front one sees on its tab, which is all of one grey: from none to 1.
fn lit(s: &mut Screen, grey: f32) -> f32 {
    let sign = s.one(".tab.on .site-mark");
    let [x, y, w, h] = s.rect(sign).map(|it| it as usize);
    let image = s.image();
    let dot = |x: usize, y: usize| f32::from(image.pixels[y * image.width as usize + x].0[0]);
    let below = dot(x - 3, y + h / 2);
    (dot(x + w / 2, y + h / 2) - below) / (grey - below)
}

/// Read an hour with 25 tabs: the room was black, the tab stood still, and nothing said that the page comes.
#[test]
fn the_sign_of_a_page_that_comes_steps_back_and_is_whole_when_it_is_there() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 700.0, 1.0);
    let thing = page(&mut s);
    came(&mut s, "Bread");
    let icon = icon_of(&s, 32, |_, _| [250, 250, 250, 255]);
    says(&mut s, News::Icon(Some(icon.clone())));
    s.over_nothing();
    s.run(500.0);
    assert!(lit(&mut s, 250.0) > 0.95);
    let comes = |s: &Screen| (s.all(".tab .mark.comes").len(), s.all(".opened .mark.comes").len());
    assert_eq!(comes(&s), (0, 0));
    says(&mut s, News::Loading);
    s.run(100.0);
    assert!(lit(&mut s, 250.0) > 0.95, "a quick one does not flicker");
    s.run(400.0);
    let mut seen = vec![];
    for _ in 0..20 {
        seen.push(lit(&mut s, 250.0));
        s.run(130.0);
    }
    let (least, most) = (seen.iter().copied().fold(1.0, f32::min), seen.iter().copied().fold(0.0, f32::max));
    assert!((0.28..0.38).contains(&least) && (0.6..0.72).contains(&most), "{seen:?}");
    assert_eq!(comes(&s), (1, 1), "and its line in the list");
    // It says so also while somebody reads another one.
    new_page(&mut s);
    s.run(300.0);
    assert_eq!(comes(&s), (1, 1));
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.window.ui.set_reduced_motion(true);
    s.run(800.0);
    let still: Vec<_> = (0..4)
        .map(|_| {
            s.run(170.0);
            lit(&mut s, 250.0)
        })
        .collect();
    assert!(still.iter().all(|it| (0.28..0.38).contains(it)), "with less motion it only stands back: {still:?}");
    s.window.ui.set_reduced_motion(false);
    says(&mut s, News::Loaded { ok: true });
    s.over_nothing();
    assert!(lit(&mut s, 250.0) > 0.95, "it is there at once");
    assert_eq!(comes(&s), (0, 0));
    // One that never came says so itself.
    says(&mut s, News::Loading);
    says(&mut s, News::Failed("This site cannot be found.".into()));
    assert_eq!(comes(&s), (0, 0));
}

/// Half an hour picture by picture: after an address was typed the row jumped by up to 50 dots when the name of its page came.
#[test]
fn the_row_slides_when_a_name_comes_by_itself_also_after_a_key() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    page(&mut s);
    came(&mut s, "Bread");
    for n in 0..8 {
        new_page(&mut s);
        s.say(&format!("site-{n}.test"));
        s.run(100.0);
    }
    let all: Vec<_> = s.window.nova.desk.tabs().iter().filter_map(|it| it.main.thing()).collect();
    go(&mut s, all[4]);
    s.key(Key::Char('l'), CTRL);
    s.key(Key::Escape, PLAIN);
    s.run(1_500.0);
    let before = s.all("#tabs .tab").first().copied().unwrap();
    // The name comes back from its computer in real time. So the row is looked at from the first picture after the page said it,
    // and for forty more once the tab has it.
    is_numbered(&mut s, all[4]);
    super::hear(&mut s.window.nova, ID, News::Title("Lamp seven with a long name".into()));
    super::hear(&mut s.window.nova, ID, News::Loaded { ok: true });
    let (mut wide, mut left, end) = (vec![], 40, Instant::now() + Duration::from_secs(20));
    while left > 0 && Instant::now() < end {
        s.run(16.0);
        let [_, _, w, _] = s.rect(before);
        wide.push(crate::glide::shown(&s.window.ui, before, w));
        if s.says(".tab.on").contains("seven") {
            left -= 1;
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let steps: Vec<_> = wide.windows(2).map(|it| (it[1] - it[0]).abs()).filter(|it| *it > 0.05).collect();
    assert!(s.says(".tab.on").contains("seven"), "{}", s.says(".tab.on"));
    assert!(steps.len() > 3, "it jumped: {wide:?}");
}

/// Half an hour picture by picture: the address had the new name after a third of a second, and the tab the old one until all
/// pictures of the page were there.
#[test]
fn a_tab_has_the_name_of_its_page_as_soon_as_it_is_known() {
    let mut s = Screen::new();
    page(&mut s);
    came_with_its_name(&mut s, "Bread");
    s.run(3_000.0);
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://example.test/lamps".into()));
    s.run(1_000.0);
    assert!(s.says(".tab.on").contains("Bread"), "the old name is none of the new address");
    // An engine can give the address for a name until it has one.
    says(&mut s, News::Title("example.test/lamps".into()));
    s.run(1_000.0);
    assert!(s.says(".tab.on").contains("Bread"), "{}", s.says(".tab.on"));
    says(&mut s, News::Title("Lamps".into()));
    s.until("its tab", |s| s.says(".tab.on").contains("Lamps"));
    assert!(super::page(&s.window.nova, front(&s).unwrap()).unwrap().loading, "the rest still comes");
}

/// Half an hour picture by picture: for two seconds after a name came the tab took no other, also not of another page.
#[test]
fn back_and_forward_again_give_the_tab_its_name_at_once() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Bread");
    s.until("its tab", |s| s.says(".tab.on").contains("Bread"));
    s.run(3_000.0);
    for (at, name) in [("lamps", "Lamps"), ("bread", "Bread"), ("lamps", "Lamps")] {
        says(&mut s, News::Loading);
        says(&mut s, News::Address(format!("https://example.test/{at}")));
        says(&mut s, News::Title(name.into()));
        says(&mut s, News::Loaded { ok: true });
        // It comes back from its computer in real time, and the clock in here stands for that.
        s.comes("its name", |s| s.says(".tab.on").contains(name));
        s.run(200.0);
        // The engine gives the name back in real time, and next to nothing of the played one goes by in that.
        s.comes("the name in its tab", |s| s.says(".tab.on").contains(name));
    }
    // One page that counts in its title is told of as seldom as before.
    let before = s.says(".tab.on");
    for n in 1..5 {
        says(&mut s, News::Title(format!("Lamps ({n})")));
        s.run(100.0);
    }
    assert_eq!(s.says(".tab.on"), before);
}

/// Half an hour picture by picture: between two sites the new address stood beside the name of the old page, also at a sign-in.
#[test]
fn the_name_of_the_page_before_never_stands_beside_another_site() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Making an oar");
    let line = |s: &Screen| s.says(".pane.on .page-address");
    assert!(line(&s).contains("Making an oar"));
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://example.test/more".into()));
    assert!(line(&s).contains("Making an oar"), "on one site it stays until the next one comes, and nothing blinks");
    says(&mut s, News::Address("https://signin.example/bank".into()));
    assert!(line(&s).contains("signin.example") && !line(&s).contains("Making an oar"), "{}", line(&s));
    says(&mut s, News::Loaded { ok: true });
    assert!(line(&s).contains("Making an oar"), "an engine that says no other name means this one");
    says(&mut s, News::Loading);
    says(&mut s, News::Address("https://bank.example/".into()));
    says(&mut s, News::Title("Accounts".into()));
    assert!(line(&s).contains("Accounts"));
}

/// Seen in the pictures of an hour: of the light edge round a dark sign only the four corners were left while its page came.
#[test]
fn the_edge_round_a_dark_sign_steps_back_with_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 700.0, 2.0);
    s.window.ui.set_reduced_motion(true);
    page(&mut s);
    came(&mut s, "Bread");
    let icon = icon_of(&s, 32, |_, _| [10, 10, 10, 255]);
    says(&mut s, News::Icon(Some(icon)));
    s.over_nothing();
    let edge = |s: &mut Screen| {
        s.run(500.0);
        let [x, y, w, h] = s.rect(s.one(".tab.on .site-mark"));
        let image = s.image();
        let dot = |x: f32, y: f32| image.pixels[(y * 2.0) as usize * image.width as usize + (x * 2.0) as usize].0[0];
        [dot(x - 0.5, y + h / 2.0), dot(x + w + 0.5, y + h / 2.0), dot(x + w / 2.0, y - 0.5), dot(x - 3.0, y + h / 2.0)]
    };
    let [left, right, top, below] = edge(&mut s);
    assert!(left > 200 && right > 200 && top > 200 && below < 60, "{left} {right} {top} on {below}");
    says(&mut s, News::Loading);
    let [left, right, top, below] = edge(&mut s);
    assert!([left, right, top].iter().all(|it| (below + 50..160).contains(it)), "{left} {right} {top} on {below}");
}

/// Seen in the pictures of an hour: with 25 tabs a link that opened behind went from its place beside the page into "15 more".
#[test]
fn a_link_that_opens_behind_is_seen_beside_its_page_where_not_all_have_room() {
    let mut s = Screen::new();
    page(&mut s);
    for n in 0..14 {
        new_page(&mut s);
        s.say(&format!("site-{n}.test"));
        s.run(48.0);
    }
    let all = s.window.nova.desk.tabs().iter().filter_map(|it| it.main.thing()).collect::<Vec<_>>();
    go(&mut s, all[1]);
    s.window.ui.set_viewport(1100.0, 700.0, 1.0);
    s.run(600.0);
    let row = |s: &Screen| s.each(".tab-place:not(.bye) .tab");
    let (before, more) = (row(&s), s.says("#more-tabs"));
    for name in ["one", "two"] {
        hears(&mut s, all[1], News::Link { address: format!("https://{name}.example/"), front: false });
        s.run(600.0);
    }
    let now = row(&s);
    assert_eq!(before.len(), now.len(), "{before:?} {more} {now:?}");
    let at = now.iter().position(|it| it.contains("one.example")).unwrap_or_else(|| panic!("{now:?}"));
    assert!(at > 0 && now[at + 1].contains("two.example") && now[at - 1] == before[at - 1], "{now:?}");
    // Who goes to another one changes nothing about which stand here.
    go(&mut s, all[0]);
    s.run(600.0);
    assert_eq!(row(&s), now);
}

/// Read an hour with 25 tabs: Enter on the address of an open page made a second tab of it, and "Go to that tab" stood below.
#[test]
fn enter_in_a_new_tab_goes_to_the_tab_that_has_this_very_address() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Bread and salt");
    s.until("its name", |s| s.window.nova.desk.thing(one).is_some_and(|t| t.name == "Bread and salt"));
    let tabs = s.window.nova.desk.tabs().len();
    let pages = |s: &Screen| s.window.nova.desk.open_pages().count();
    for (at, typed) in [
        ("https://example.test/start", "example.test/start"),
        // Where in the page I am says nothing about which page I mean, unless I say it.
        ("https://example.test/start#salt", "https://example.test/start"),
        ("https://example.test/start#salt", "https://example.test/start#salt"),
    ] {
        hears(&mut s, one, News::Address(at.into()));
        new_page(&mut s);
        s.types(typed);
        s.run(48.0);
        s.shot("open-already");
        let first = s.each(".goes.at").join("");
        assert!(first.contains("Bread and salt") && first.contains("Already open. Switch to tab"), "{first}");
        assert!(first.contains(&crate::keys::here("Ctrl Enter")), "{first}");
        assert!(
            !s.each(".goes").iter().any(|it| it.contains("Switch to tab") && !it.contains("Already open")),
            "once is enough"
        );
        s.key(Key::Enter, PLAIN);
        s.run(200.0);
        assert_eq!((front(&s), s.window.nova.desk.tabs().len()), (Some(one), tabs), "{typed}: the empty one is closed");
    }
    // What stands behind `#` can be another letter or another part, so there I am not led to the one that is open.
    for (at, typed) in [
        ("https://example.test/start#inbox", "https://example.test/start#sent"),
        ("https://example.test/start", "https://example.test/start#sent"),
    ] {
        hears(&mut s, one, News::Address(at.into()));
        new_page(&mut s);
        s.types(typed);
        s.run(48.0);
        assert!(!s.says(".goes.at").contains("Already open"), "{typed} while {at} is open");
        s.key(Key::Char('w'), CTRL);
        s.run(200.0);
    }
    // Another page of the same site is another one.
    new_page(&mut s);
    s.types("example.test/start/more");
    assert!(!s.says(".goes.at").contains("Already open"));
    // Twice, because I say so.
    s.instead("example.test/start");
    s.run(48.0);
    assert!(s.says(".goes.at").contains("Already open"));
    s.key(Key::Enter, CTRL);
    s.run(200.0);
    assert_eq!((pages(&s), s.window.nova.desk.tabs().len()), (2, tabs + 1));
    assert!(front(&s).is_some_and(|it| it != one), "and there I am");
}

/// In the line of a page Enter goes on in this tab, as before.
#[test]
fn in_the_line_of_a_page_enter_stays_in_this_tab() {
    let mut s = Screen::new();
    let one = page(&mut s);
    came(&mut s, "Bread and salt");
    new_page(&mut s);
    s.say("other.test/a");
    s.run(48.0);
    let two = front(&s).unwrap();
    assert_ne!(one, two);
    awake(&mut s, two);
    s.key(Key::Char('l'), CTRL);
    s.types("example.test/start");
    assert!(!s.says(".page-offers").contains("Already open"));
    s.key(Key::Enter, PLAIN);
    s.run(48.0);
    assert_eq!(front(&s), Some(two));
}

/// Read an hour with 25 tabs: three files came, only the last one was told of, and none after the next page.
#[test]
fn files_that_came_are_counted_until_i_close_it() {
    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    let folder = tempfile::tempdir().unwrap();
    let [one, two, three] = ["one.pdf", "two.pdf", "three.pdf"].map(|it| folder.path().join(it));
    for file in [&one, &two, &three] {
        std::fs::write(file, "words").unwrap();
        loads(&mut s, file, Download::Started);
        loads(&mut s, file, Download::Done);
    }
    let says_so = |s: &Screen| s.says(".page-load p");
    assert!(says_so(&s).contains("three.pdf and 2 more saved in "), "{}", says_so(&s));
    // The same one again is no other one.
    loads(&mut s, &three, Download::Done);
    assert!(says_so(&s).contains("three.pdf and 2 more saved in "), "{}", says_so(&s));
    says(&mut s, News::Loading);
    came(&mut s, "The next page");
    assert!(says_so(&s).contains("three.pdf and 2 more saved in "), "{}", says_so(&s));
    // One that is stopped takes the others with it into no hole.
    let four = folder.path().join("four.zip");
    loads(&mut s, &four, Download::Started);
    assert!(says_so(&s).contains("Downloading four.zip"));
    s.press(".page-load [data-does=stop]");
    assert!(says_so(&s).contains("three.pdf and 2 more saved in "), "{}", says_so(&s));
    assert_eq!(
        (s.says(".page-load [data-does=show]"), s.all(".page-load [data-does=open]").len()),
        ("Show in folder".into(), 0)
    );
    s.press(".page-load [data-does=show]");
    assert_eq!(s.window.nova.went, [format!("show {}", three.display())]);
    assert!(s.all(".page-load").is_empty());
    loads(&mut s, &one, Download::Done);
    loads(&mut s, &two, Download::Done);
    assert!(says_so(&s).contains("two.pdf and 1 more saved in "), "{}", says_so(&s));
    s.press(".page-load [aria-label=Close]");
    loads(&mut s, &one, Download::Done);
    assert!(says_so(&s).contains("one.pdf saved to "), "closed is closed: {}", says_so(&s));
}

/// Read an hour with 25 tabs: music out of a tab that has no room in the row had no sign anywhere.
#[test]
fn music_out_of_a_tab_that_has_no_room_is_silenced_beside_the_plus_and_in_the_list_of_all() {
    let mut s = Screen::new();
    page(&mut s);
    let sites = |s: &mut Screen, of: std::ops::Range<usize>| {
        for n in of {
            new_page(s);
            s.say(&format!("site-{n}.test"));
            s.run(48.0);
        }
        front(s).unwrap()
    };
    // The first ones stand in the row, and the one in front.
    let one = sites(&mut s, 0..6);
    hears(&mut s, one, News::Title("Radio".into()));
    says(&mut s, News::Loaded { ok: true });
    s.until("its name", |s| s.window.nova.desk.thing(one).is_some_and(|t| t.name == "Radio"));
    sites(&mut s, 6..12);
    hears(&mut s, one, News::Sound { plays: true, silent: false });
    assert!(s.all(".out-plays").is_empty(), "its own tab says it");
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(600.0);
    let row = (s.each(".tab"), s.all("#more-tabs").len(), s.all(".tab .tab-sound").len());
    assert_eq!((row.1, row.2), (1, 0), "it has no room: {row:?}");
    assert_eq!(s.all(".out-plays .tab-sound[aria-label='Mute Radio']").len(), 1);
    let (sound, more) = (s.rect(s.one(".out-plays .tab-sound")), s.rect(s.one("#more-tabs")));
    let plus = s.rect(s.one("#new-tab"));
    assert!(more[0] + more[2] <= sound[0] + 0.5 && sound[0] + sound[2] <= plus[0] + 0.5, "{more:?} {sound:?} {plus:?}");
    let front_was = front(&s);
    s.press(".out-plays .tab-sound");
    assert_eq!(
        (front(&s), did(&s, "silence ").pop()),
        (front_was, Some((one, "true".into()))),
        "one stays where one is"
    );
    says(&mut s, News::Sound { plays: true, silent: true });
    assert_eq!(s.all(".out-plays .tab-sound.silent").len(), 1);
    s.press("#more-tabs");
    s.run(300.0);
    s.shot("music-in-the-list");
    let row = ".all-open .holds-one:has([title=Radio]) .tab-sound";
    assert_eq!((s.all(".all-open .tab-sound").len(), s.all(row).len()), (1, 1));
    s.press(row);
    assert_eq!(did(&s, "silence ").pop(), Some((one, "false".into())));
    assert_eq!(s.all(".all-tabs").len(), 1, "the list stays");
    says(&mut s, News::Sound { plays: false, silent: false });
    assert!(s.all(".out-plays, .all-open .tab-sound").is_empty());
}

/// Read an hour beside an agent: it waited for a sign-in, and its tab looked like all others.
#[test]
fn a_page_where_an_agent_needs_my_hand_says_so_on_its_tab_and_in_the_list() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for n in 0..4 {
        new_page(&mut s);
        s.say(&format!("first{n}.example/a"));
        s.run(48.0);
    }
    let (_, page) = at_work(&mut s);
    let calls = |s: &Screen| (s.all(".tab .needs").len(), s.all(".opened .needs").len());
    assert_eq!(calls(&s), (0, 0), "while it works there it needs nobody");
    says(&mut s, News::Held(Holder::Person));
    assert_eq!(calls(&s), (0, 0), "I have it, and nobody asked me for anything");
    says(&mut s, News::YourTurn { reason: Turn::SignIn, words: "Sign in to the shop".into() });
    assert_eq!(calls(&s), (1, 1));
    // Where its tab has no room it says so beside the number of those.
    for n in 0..14 {
        new_page(&mut s);
        s.say(&format!("site{n}.example/a"));
        s.run(48.0);
    }
    let hidden =
        |s: &Screen| s.window.nova.desk.tabs().iter().any(|it| it.main == View::Thing(page)) && calls(s).0 == 0;
    s.window.ui.set_viewport(700.0, 800.0, 1.0);
    s.run(400.0);
    assert!(hidden(&s), "{:?}", calls(&s));
    assert_eq!(s.all("#more-tabs .needs").len(), 1);
    assert!(super::needed(&s.window.nova).contains(&page), "a sweep of the tabs leaves it");
    s.window.nova.act(|d| d.go(View::Thing(page)));
    s.window.nova.focus_box();
    s.run(300.0);
    s.press(".page-yours .page-take");
    s.run(300.0);
    assert_eq!((calls(&s).0, s.all("#more-tabs .needs").len()), (0, 0), "it goes on");
}

/// Read an hour with 25 tabs: fourteen lines with the same sign, and one looks for the bank.
#[test]
fn where_pages_are_listed_each_has_the_sign_of_its_site() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for n in 0..4 {
        new_page(&mut s);
        s.say(&format!("first{n}.example/a"));
        s.run(48.0);
    }
    let one = page(&mut s);
    came(&mut s, "Bread");
    let icon = icon_of(&s, 32, |_, _| [200, 60, 30, 255]);
    says(&mut s, News::Icon(Some(icon)));
    for n in 0..14 {
        new_page(&mut s);
        s.say(&format!("site{n}.example/a"));
        s.run(48.0);
    }
    s.window.ui.set_viewport(700.0, 800.0, 1.0);
    s.run(400.0);
    s.press("#more-tabs");
    s.run(300.0);
    let line = |s: &Screen, what: &str| {
        let all = s.all(what);
        let one = all.iter().find(|it| s.window.ui.text_content(**it).starts_with("Bread")).copied();
        let one = one.unwrap_or_else(|| panic!("no Bread in {}", s.says(what)));
        s.window.ui.query_all_in(one, ".site-mark, .site-icon").unwrap().len()
    };
    assert_eq!(line(&s, ".all-go"), 1, "in the list of those that have no room");
    s.key(Key::Escape, PLAIN);
    s.run(300.0);
    s.key(Key::Char('k'), CTRL);
    s.types("bread");
    s.run(100.0);
    assert_eq!(line(&s, ".hit"), 1, "where one finds everything");
    s.key(Key::Escape, PLAIN);
    // Also when its tab is closed and only the address is known.
    let tab = s.window.nova.desk.tabs().into_iter().find(|t| t.main == View::Thing(one)).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(300.0);
    s.key(Key::Char('k'), CTRL);
    s.types("bread");
    s.run(100.0);
    assert_eq!(line(&s, ".hit"), 1);
}

#[test]
fn a_terminal_in_the_background_counts_with_the_commands() {
    use nova_model::{Down, Row, Thing};
    let mut s = Screen::new();
    let shell = crate::terminal::tests::shell(&mut s);
    let talk = talk_at_work(&mut s);
    let was = s.window.nova.desk.thing(shell).unwrap().clone();
    let its = Thing { from: Some(talk), rev: was.rev + 1_000, ..was };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(its)], anew: false }));
    s.window.nova.act(|d| d.put_behind(shell));
    s.run(100.0);
    works_on(&mut s, talk, &[("https://shop.example", "Shop", "Compares prices")]);
    assert_eq!(
        (s.says("[id^=pages-on-]"), s.says("[id^=runs-on-]")),
        ("1".into(), "1".into()),
        "each kind has its own"
    );
    s.press("[id^=runs-on-]");
    s.press(".going-go");
    s.run(300.0);
    assert_eq!((s.window.nova.desk.front(), s.all("[id^=runs-on-]").len()), (View::Thing(shell), 0));
}

/// A press that closes these pages. The engine never had the pages of these tests, and says no to it as soon as it can. So what
/// the press asked for is looked at before anybody can answer, and then what an engine that has them would say is told here.
fn press_closes(s: &mut Screen, node: stencil_ui::NodeId, its: &[ThingId]) {
    use nova_model::{Down, Row, Thing};
    let its: Vec<_> = its.iter().map(|it| s.window.nova.desk.thing(*it).unwrap().clone()).collect();
    // It comes with the pointer, and one sees it first.
    s.over(node);
    s.run(300.0);
    let (x, y) = s.middle(node);
    let (button, pointer, mods) = (PointerButton::Primary, Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.frame();
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    let open = |it: &&Thing| s.window.nova.desk.thing(it.id).is_some_and(|it| !it.settled);
    let open: Vec<_> = its.iter().filter(open).map(|it| &it.name).collect();
    assert!(open.is_empty(), "the engine is asked to close them, too: {open:?}");
    let rows =
        its.into_iter().map(|it| Row::Thing(Thing { settled: true, shut: true, rev: it.rev + 1, ..it })).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.frame();
}

/// Four pages that the agent opened in an earlier turn. As the engine tells them: nobody has them in its hand.
pub(crate) fn left_there(s: &mut Screen, talk: ThingId, all: &[&str]) -> Vec<ThingId> {
    use nova_model::{Down, Row, Thing};
    let of = s.window.nova.desk.thing(talk).unwrap().clone();
    let its: Vec<_> = all
        .iter()
        .zip(200..)
        .map(|(url, n)| Thing {
            from: Some(talk),
            behind: true,
            rev: of.rev,
            ..Thing::new(
                ThingId(uuid::Uuid::from_u128(n)),
                of.workspace,
                Kind::Page { url: (*url).into(), profile: Profile::Agents },
                "Pure".into(),
                crate::nova::now() - 43_200_000 + n as i64,
            )
        })
        .collect();
    let ids = its.iter().map(|it| it.id).collect();
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: its.into_iter().map(Row::Thing).collect(), anew: false })
    });
    s.run(100.0);
    ids
}

const LEFT: [&str; 5] = [
    "http://127.0.0.1:4012/",
    "http://127.0.0.1:4012/",
    "https://github.com/ada/shop",
    "https://docs.example/tills",
    "https://rooms.example/",
];

/// "12 h" stood four times over the box for pages that nobody had touched since. They are no activity: they have no number, and
/// one line at the end of the menu opens them, where each can be closed.
#[test]
fn pages_of_an_earlier_turn_are_no_activity_and_can_be_closed_there() {
    let mut s = Screen::new();
    let talk = talk_at_work(&mut s);
    let old = left_there(&mut s, talk, &LEFT);
    assert_eq!((s.each(".over-sign"), s.all(".over-sign.past").len()), (vec![String::new()], 1));
    works_on(
        &mut s,
        talk,
        &[("https://shop.example", "Shop", "Compares prices"), ("https://shop.example", "Shop", "Compares prices")],
    );
    assert_eq!(s.each(".over-sign"), ["1"], "the same address twice is one");
    s.press(".over-sign");
    assert_eq!(s.each(".going-go .going-name"), ["shop.example", "4 earlier pages"]);
    let fold = s.one(".going-go[aria-expanded]");
    let stood = s.rect(fold);
    s.press_with(fold, PointerButton::Primary);
    s.run(300.0);
    assert_eq!(
        s.each(".going-go .going-name"),
        ["shop.example", "127.0.0.1:4012", "github.com", "docs.example", "rooms.example", "4 earlier pages"]
    );
    assert!((s.rect(fold)[1] - stood[1]).abs() < 1.0, "it stays under the pointer");
    let end = s.all(".going-end")[1];
    // Both of that address.
    press_closes(&mut s, end, &old[..2]);
    s.until("they are out of the menu", |s| s.says(".going").contains("3 earlier pages"));
    assert!(!s.window.nova.desk.thing(old[2]).unwrap().settled);
}

/// How the engine knows that a page stands decides for how long it stays loaded.
pub fn stands(s: &Screen, page: ThingId) -> Option<nova_pages::Stands> {
    let web = seen(&s.window.nova);
    web.stands.get(&web.id(page)?).map(|it| it.0)
}

/// Here no engine takes over what came from another window.
pub fn has_arrived(s: &mut Screen) {
    web(&mut s.window.nova).comes.clear();
}

/// Two pages side by side are one tab to it, or the older one of them loads again while three tabs were to stay.
#[test]
fn the_engine_knows_which_pages_stand_in_one_tab() {
    let mut s = Screen::new();
    let page = page(&mut s);
    let tab = |s: &Screen| seen(&s.window.nova).stands[&ID].1;
    let own = s.window.nova.desk.tab().unwrap().id;
    assert_eq!(tab(&s), Some(own));
    s.press("#new-tab");
    s.say("say One is here");
    s.until("the answer", |s| s.says(".talk").contains("One is here"));
    let (other, pane) = s.window.nova.desk.tab().map(|it| (it.id, it.at)).unwrap();
    s.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    s.run(48.0);
    assert_ne!(own, other);
    assert_eq!(tab(&s), Some(other));
}

/// A desk begins as if one were at it, and a second window can open behind the first one.
#[test]
fn a_window_is_in_front_to_the_engine_as_soon_as_the_system_says_so_and_not_before() {
    use stencil_window::Doc as _;
    let mut s = Screen::new();
    page(&mut s);
    let front = |s: &Screen| seen(&s.window.nova).front;
    assert!(s.window.nova.desk.focused() && !front(&s), "nobody said it");
    // No turn between.
    s.window.window_focus(true);
    assert!(front(&s));
    s.window.window_focus(false);
    assert!(!front(&s));
}

/// Of ten links that were opened from a page beside a talk nine lie behind the last one. All ten were one tab, so not one of
/// them was put away.
#[test]
fn a_page_that_lies_behind_another_in_its_side_is_no_part_of_the_tab_to_the_engine() {
    let mut s = Screen::new();
    let first = page(&mut s);
    web(&mut s.window.nova).open.get_mut(&first).unwrap().id = Some(PageId(8));
    let second = page(&mut s);
    s.press("#new-tab");
    s.say("say One is here");
    s.until("the answer", |s| s.says(".talk").contains("One is here"));
    let (own, pane) = s.window.nova.desk.tab().map(|it| (it.id, it.at)).unwrap();
    for page in [first, second] {
        s.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    }
    s.run(48.0);
    let tab = |s: &Screen, id| seen(&s.window.nova).stands[&id].1;
    let all = s.window.nova.desk.tab().unwrap().views();
    assert!([first, second].iter().all(|it| all.contains(&View::Thing(*it))), "both are in the side of this tab");
    assert_eq!([tab(&s, PageId(8)), tab(&s, ID)], [None, Some(own)]);
    s.window.nova.act(|d| d.go(View::Thing(first)));
    s.run(48.0);
    assert_eq!([tab(&s, PageId(8)), tab(&s, ID)], [Some(own), None], "now it is the other one");
}

#[test]
fn a_page_in_the_bar_is_open_to_the_engine_wherever_one_is_and_a_pinned_one_is_pinned() {
    use nova_pages::Stands;
    let mut s = Screen::new();
    let mine = page(&mut s);
    s.until("the engine knows it", |s| stands(s, mine) == Some(Stands::Open));
    s.press("#new-tab");
    s.run(400.0);
    assert_eq!(stands(&s, mine), Some(Stands::Open), "another tab is in front");
    s.window.nova.act(|d| d.pin(mine, true));
    s.until("it is pinned", |s| stands(s, mine) == Some(Stands::Pinned));
    s.window.nova.act(|d| d.pin(mine, false));
    s.until("and not any more", |s| stands(s, mine) == Some(Stands::Open));
}

#[test]
fn a_page_beside_a_talk_is_open_to_the_engine_while_the_talk_is_in_sight() {
    use nova_pages::Stands;
    let mut s = Screen::new();
    let (talk, page) = at_work(&mut s);
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    s.until("it is beside", |s| stands(s, page) == Some(Stands::Open));
    s.press("#new-tab");
    s.until("the talk is out of sight", |s| stands(s, page) == Some(Stands::Aside));
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.until("the talk is back", |s| stands(s, page) == Some(Stands::Open));
}

/// "Web pages" was one sum that led nowhere.
#[test]
fn the_memory_of_web_pages_opens_to_each_page_where_one_goes_and_closes() {
    let mut s = Screen::new();
    let mine = page(&mut s);
    says(&mut s, News::Title("Plums and pears".into()));
    let talk = talk_at_work(&mut s);
    let its = works_on(&mut s, talk, &[("https://shop.example", "Shop", "Compares prices")])[0];
    web(&mut s.window.nova).weighs.insert(ID, 300 << 20);
    s.press("#says-memory");
    s.until("who takes it", |s| !s.all("#activity .foot-run").is_empty());
    // It takes more than the other programs here.
    let unfold = |s: &mut Screen| {
        let first = s.all("#activity button.foot-run")[0];
        s.window.ui.click(first);
    };
    let rows = |s: &Screen| s.each("#activity .foot-inner");
    assert_eq!((rows(&s).len(), s.all("#activity .foot-run[aria-expanded=false]").len()), (0, 2));
    unfold(&mut s);
    s.run(200.0);
    let named = s.window.nova.desk.look(View::Thing(talk)).name.to_owned();
    // The person's own first. A number that nobody knows is not there.
    assert_eq!(rows(&s), ["Plums and pears300 MB".to_owned(), format!("Shop{named}")]);
    s.shot("monitor-pages");
    let end = s.one("#activity [aria-label='Close Shop']");
    press_closes(&mut s, end, &[its]);
    assert!(s.window.nova.desk.paper(talk).stops, "its agent works on");
    s.until("it is closed", |s| rows(s) == ["Plums and pears300 MB"]);
    s.press("#activity button.foot-inner");
    s.run(300.0);
    assert_eq!((front(&s), s.all("#activity").len()), (Some(mine), 0));
    // Closed there, its tab goes as with the cross on it, and the row is only a sum again.
    s.press("#says-memory");
    s.until("who takes it", |s| !s.all("#activity .foot-run").is_empty());
    unfold(&mut s);
    s.run(200.0);
    s.press("#activity [aria-label^='Close Plums']");
    s.until("no page is left", |s| s.all("#activity .foot-run[aria-expanded]").len() == 1);
    assert_ne!(front(&s), Some(mine));
}

/// So many threads that help this talk, at work since a moment ago.
fn helped_by(s: &mut Screen, talk: ThingId, all: &[&str]) {
    use nova_model::{Down, Mark, Row, Thing, Work};
    let of = s.window.nova.desk.thing(talk).unwrap().clone();
    let rows = all.iter().zip(100..).map(|(name, n)| {
        let new = Thing::new(
            ThingId(uuid::Uuid::from_u128(n)),
            of.workspace,
            Kind::Thread { pick: None },
            (*name).into(),
            crate::nova::now(),
        );
        Row::Thing(Thing { from: Some(talk), rev: of.rev, mark: Mark::Working { work: Work::Think }, ..new })
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(200.0);
}

const HELP: [&str; 3] = ["Read the terms of delivery", "Ask for the height of the door", "Compare the wood"];

/// Pages, helpers, what the session does and a thing kept in sight: one line and one pill over it.
#[test]
fn three_things_over_one_box_do_not_pile_up() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    let high = |s: &mut Screen| s.rect(s.one(".box-above"))[3];
    let line = high(&mut s);
    helped_by(&mut s, talk, &HELP);
    works_on(
        &mut s,
        talk,
        &[("https://shop.example", "Shop", "Compares prices"), ("https://rooms.example", "Rooms", "Looks for a date")],
    );
    crate::files::kept::turn(
        &mut s.window.nova,
        talk,
        crate::files::kept::It { url: "http://localhost:5173".into(), name: "The shop".into() },
    );
    s.run(400.0);
    assert_eq!((s.each(".over-sign"), high(&mut s)), (vec!["2".into()], line), "{}", s.text());
    let over = |a: [f32; 4], b: [f32; 4]| a[1] + a[3] <= b[1];
    let [above, pill] = [".box-above", ".kept-pill"].map(|it| s.rect(s.one(it)));
    assert!(over(pill, above), "{pill:?} lies on {above:?}");
    // While one watches them a menu takes the place of the glass, and gives it back.
    s.watch();
    let there = |s: &mut Screen| {
        s.run(32.0);
        s.all(".crew-glass:not(.gives-way)").len() == 1
    };
    assert!(there(&mut s));
    s.press("[id^=pages-on-]");
    let open = (there(&mut s), s.all(".crew-switch[aria-expanded=true]").len(), s.each(".over-sign.on"));
    assert_eq!(open, (false, 1, vec!["2".into()]), "it lies under the menu");
    s.key(Key::Escape, Modifiers::default());
    assert!(there(&mut s));
    // The pill goes up with it.
    s.run(300.0);
    let [view, pill] = [".over-view", ".kept-pill"].map(|it| s.rect(s.one(it)));
    assert!(over(pill, view), "{pill:?} over {view:?}");
}

/// Who helps, the pages, the commands and what one prints come out of the box as a question does: as wide as it is, for
/// the line in it has the edges of the words (decided 64), down behind its round corners, and nothing that stood there before moves. They grow, and by key they are there.
#[test]
fn what_opens_over_the_line_is_one_piece_with_the_box() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    helped_by(&mut s, talk, &HELP);
    works_on(
        &mut s,
        talk,
        &[("https://shop.example", "Shop", "Compares prices"), ("https://rooms.example", "Rooms", "Looks for a date")],
    );
    s.run(400.0);
    let stood = |s: &mut Screen| -> Vec<_> {
        let all: Vec<_> = s.all(".talk-now, .box, .over-sign");
        all.into_iter().map(|it| s.rect(it)).collect()
    };
    let high = |s: &mut Screen| s.rect(s.one(".over-in"))[3];
    let was = stood(&mut s);
    assert_eq!(high(&mut s), 0.0);
    let opens = |s: &mut Screen, what: &str, is: &str| {
        let before = high(s);
        s.press(what);
        s.run(60.0);
        let half = high(s);
        s.run(400.0);
        let whole = high(s);
        assert!((half - before) * (whole - half) > 0.0, "{what}: it jumps from {before} over {half} to {whole}");
        let [view, paper, is] = [".over-view", ".box", is].map(|it| s.rect(s.one(it)));
        assert!(
            view[0] == paper[0] && view[2] == paper[2] && (view[1] + view[3] - paper[1] - 24.0).abs() < 0.5,
            "{what}: {view:?} on {paper:?}"
        );
        assert!(
            is[3] == whole && is[2] == view[2] && is[0] == view[0] && is[1] + is[3] <= was[0][1] + 0.5,
            "{what}: {is:?} in {view:?}"
        );
        assert_eq!(stood(s), was, "{what}: something moved");
    };
    opens(&mut s, ".crew-switch", ".crew-glass");
    opens(&mut s, "[id^=pages-on-]", ".going");
    assert_eq!(s.each(".over-sign.on"), ["2"], "the ground is under what is open");
    // It closes, and who helps is there again.
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert!(high(&mut s) == s.rect(s.one(".crew-glass"))[3] && s.all(".going").is_empty());
    s.watch();
    s.window.ui.focus(s.one(".crew-switch"));
    s.key(Key::Enter, Modifiers::default());
    s.run(34.0);
    assert_eq!((high(&mut s), stood(&mut s)), (0.0, was), "by key it is gone at once");
}

/// "1.9 to 1 over a white picture is a fault, not a price." What is bright behind the glass is dimmed, what is dark stays
/// as it is. The white ground stands for the picture, and the ground of the glass is read from what was drawn.
#[test]
fn what_lies_on_the_glass_is_read_over_a_white_picture_too() {
    use stencil_ui::css::Property;
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let talk = talk_at_work(&mut s);
    helped_by(&mut s, talk, &HELP);
    s.watch();
    let under = s.one(".talk");
    let lit = |it: f32| if it <= 0.04045 { it / 12.92 } else { ((it + 0.055) / 1.055).powf(2.4) };
    let of = |[r, g, b]: [f32; 3]| 0.2126 * lit(r) + 0.7152 * lit(g) + 0.0722 * lit(b);
    let ink = |s: &Screen, what: &str| {
        let it = s.window.ui.node(s.all(what)[0]).style().computed.color(Property::Color);
        of([it.r(), it.g(), it.b()])
    };
    let inks = [ink(&s, ".crew-glass .helper-name"), ink(&s, ".crew-glass .helper-time")];
    let over = |s: &mut Screen, ground: &str| {
        s.window.ui.set_style(under, format!("background: {ground}"));
        s.run(100.0);
        s.shot(&format!("over-{ground}"));
        let inside = s.one(".over-in");
        s.window.ui.set_style(inside, "visibility: hidden");
        s.run(32.0);
        let [x, y, w, h] = s.rect(s.one(".over-view")).map(|it| it as usize);
        let image = s.image();
        let dot = image.pixels[(y + h / 2) * image.width as usize + x + w / 2].0;
        s.window.ui.set_style(inside, "");
        let ground = of([0, 1, 2].map(|n| f32::from(dot[n]) / 255.0));
        (dot[0], inks.map(|it| (it + 0.05) / (ground + 0.05)))
    };
    let (white, [names, quiet]) = over(&mut s, "white");
    assert!(names >= 4.5 && quiet >= 3.0, "over white, which is {white} there: names {names}, quiet words {quiet}");
    crate::tests::notes(
        "over-white",
        &format!("over white, which is {white} there: names {names:.2}, quiet words {quiet:.2}"),
    );
    assert!(quiet >= 4.5, "quiet words over white: {quiet}");
    for (ground, behind) in [("black", 0.0), ("rgb(90 90 90)", 90.0)] {
        let (is, _) = over(&mut s, ground);
        // What opens is as clear on both systems, with the grey and the tint that it has where nobody chose.
        let y = behind / 255.0;
        let (own, part) = (0.05 * 40.4 + 0.95 * 0.14 * 120.0, 0.05 + 0.95 * 0.14);
        let clear = own + (1.0 - part) * 255.0 * (0.045 + 0.295 * y * (1.3 - 0.3 * y));
        assert!((f32::from(is) - clear).abs() < 3.0, "{ground} comes through as {is}, not as {clear}");
    }
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact pages::tests::pictures_over_the_box`
#[test]
#[ignore = "pictures to look at"]
fn pictures_over_the_box() {
    let sizes = [(1440.0, 900.0), (900.0, 900.0), (480.0, 900.0)];
    let shots = |s: &mut Screen, name: &str| {
        s.over_nothing();
        s.shots(name, &sizes, 500.0);
    };
    let run = |target: &str, behind: bool| nova_model::Call {
        tool: nova_model::Tool::Run,
        target: target.into(),
        state: nova_model::CallState::Running,
        behind,
        out: "Ready on port 3000".into(),
        ..Default::default()
    };
    let words = "The till charged twice because a second tap came before the bank had answered. I am locking the button now and looking at the other tills in the same go.\n\n".repeat(12);
    // The talk of an engine that knows these: so many of the last ones run on behind.
    let begins = |behind: usize| {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let talk = talk_at_work(&mut s);
        let mut all = vec![nova_model::Body::Words { text: words.clone(), done: true }];
        all.extend(["npm run dev", "npm run types"][..behind].iter().map(|it| nova_model::Body::Call(run(it, true))));
        all.push(nova_model::Body::Call(run("npm test", false)));
        let items = all
            .into_iter()
            .zip(2..)
            .map(|(body, n)| nova_model::Item {
                id: nova_model::ItemId::new(),
                thing: talk,
                n,
                rev: 1 << 30,
                at: crate::nova::now() - 90_000,
                run: None,
                stands: None,
                body,
            })
            .collect();
        s.window.nova.act(|d| {
            d.hear(
                nova_desk::HERE,
                nova_model::Down::Items { thing: talk, rev: 1 << 30, items, older: Some(false), anew: true },
            )
        });
        s.until("its words", |s| s.says(".answer").contains("The till charged"));
        (s, talk)
    };
    let (mut s, _) = begins(0);
    shots(&mut s, "1-alone");
    let (mut s, talk) = begins(2);
    helped_by(&mut s, talk, &HELP);
    let page = works_on(&mut s, talk, &[("https://colab.example/notebook", "Notebook", "Reads the notebook")])[0];
    shots(&mut s, "2-all");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press(".crew-switch");
    s.run(50.0);
    s.shot("3-half");
    shots(&mut s, "3-watched");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("[id^=pages-on-]");
    s.run(300.0);
    s.shot("4-pages");
    s.over(s.one(".going-line"));
    s.run(300.0);
    super::behind::came(&mut s.window.nova, page, dots(960, 600, [214, 196, 170, 255]));
    s.run(400.0);
    s.shot("4-pages-large");
    s.key(Key::Escape, Modifiers::default());
    s.press("[id^=runs-on-]");
    shots(&mut s, "5-runs");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press_with(s.all(".going-go")[0], PointerButton::Primary);
    shots(&mut s, "5-prints");
    let (mut s, talk) = begins(0);
    works_on(&mut s, talk, &[("https://shop.example", "Shop", "Compares prices")]);
    super::hear(
        &mut s.window.nova,
        PageId(FIRST + 1),
        News::YourTurn { words: "Sign in to the shop".into(), reason: Turn::SignIn },
    );
    super::hear(&mut s.window.nova, PageId(FIRST + 1), News::Held(Holder::Person));
    shots(&mut s, "6-needs");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("[id^=pages-on-]");
    s.run(300.0);
    s.shot("6-needs-open");
    let (mut s, talk) = begins(0);
    left_there(&mut s, talk, &LEFT);
    shots(&mut s, "7-old");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("[id^=pages-on-]");
    s.run(300.0);
    s.shot("7-old-open");
}

/// A site that asks for a sign-in first shows its start after it. Once one goes on from there to what one wanted.
#[test]
fn after_a_sign_in_one_is_where_one_wanted_to_and_not_at_the_start() {
    const AT: &str = "https://mail.example.com/mail/u/?authuser=me%40example.com#all/ff";
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let opens = |s: &mut Screen, url: &str| {
        // Only the one in front says something.
        web(&mut s.window.nova).open.values_mut().for_each(|it| it.id = None);
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: url.into(), profile: Profile::Mine }, "Boat");
        });
        s.run(48.0);
        let thing = front(s).expect("a page");
        awake(s, thing);
        super::bound(&mut s.window.nova, thing);
        thing
    };
    let went = |s: &Screen, thing: ThingId| {
        super::did(&s.window.nova).iter().filter(|it| it.0 == thing && it.1.starts_with("bound ")).count()
    };
    let thing = opens(&mut s, AT);
    says(&mut s, News::Address("https://accounts.example.com/signin".into()));
    says(&mut s, News::Loaded { ok: true });
    assert_eq!(went(&s, thing), 0);
    says(&mut s, News::Address("https://mail.example.com/mail/u/0/#inbox".into()));
    assert_eq!(super::did(&s.window.nova).last(), Some(&(thing, format!("bound {AT}"))));
    // Only once: whoever goes to the start of it later stays there.
    says(&mut s, News::Address("https://accounts.example.com/other".into()));
    says(&mut s, News::Address("https://mail.example.com/mail/u/0/#inbox".into()));
    assert_eq!(went(&s, thing), 1);

    // Who gives up there and goes somewhere else, by an address or back, wants to that letter no more.
    for typed in [true, false] {
        let thing = opens(&mut s, &AT.replace("ff", if typed { "fc" } else { "fd" }));
        says(&mut s, News::Address("https://accounts.example.com/signin".into()));
        says(&mut s, News::Loaded { ok: true });
        if typed {
            s.press(".pane.on .page-address");
            s.types("example.org/");
            s.key(Key::Enter, PLAIN);
            s.run(48.0);
        } else {
            super::back(&mut s.window.nova, thing);
        }
        says(&mut s, News::Address("https://example.org/".into()));
        says(&mut s, News::Address("https://mail.example.com/mail/u/0/#inbox".into()));
        assert_eq!(went(&s, thing), 0, "typed: {typed}");
    }

    // Who is signed in was there at once, and is led nowhere when they come back from another site.
    let other = opens(&mut s, &AT.replace("ff", "fe"));
    says(&mut s, News::Loaded { ok: true });
    says(&mut s, News::Address("https://example.org/".into()));
    says(&mut s, News::Address("https://mail.example.com/mail/u/0/#inbox".into()));
    assert_eq!(went(&s, other), 0);
}

#[test]
fn setup_here_finds_saved_passwords_and_pairs_a_computer() {
    for (look, width) in [("dusk", 480.), ("night", 1000.)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(width, 830., 1.);
        page(&mut s);
        s.window.nova.act(|d| {
            let _ = d.set("frame", look);
            let _ = d.new_tab(Strip::Agent);
        });
        s.run(400.);
        s.press("#connections");
        s.run(400.);
        s.every();
        reach(&mut s, "#setup-here");
        s.run(400.);
        s.shot(&format!("setup-menu-{look}"));
        // Without a browser there is only the file that one has.
        assert!(s.says("#set-passwords").contains("From a file"));
        s.press("#set-passwords");
        let (_, then) = s.window.nova.take_dialogs().pop().expect("choose the export");
        then(&mut s.window.nova, vec![]);
        s.run(400.);
        assert!(s.all(ASKS).is_empty() && !s.all(".set-up").is_empty());
        s.press("#set-computer");
        s.until("it asks for the link", |s| !s.all("#join-link").is_empty());
        s.run(500.);
        assert!(s.says(".device").contains("Add a computer"));
        assert_eq!(s.window.ui.focused(), Some(s.one("#join-link")));
        s.shot(&format!("setup-join-{look}"));
        s.press("#device-cancel");
        s.run(400.);
        assert!(s.all("#join-link").is_empty());
    }
}

#[test]
fn setup_here_reads_no_profile_before_i_press_and_says_what_stays_in_chrome() {
    let mut s = Screen::new();
    let home = s.window.nova.data.join("other browser");
    let chrome = if cfg!(target_os = "macos") {
        "Library/Application Support/Google/Chrome"
    } else {
        "AppData/Local/Google/Chrome/User Data"
    };
    let default = home.join(chrome).join("Default");
    std::fs::create_dir_all(&default).unwrap();
    let bookmarks = default.join("Bookmarks");
    std::fs::write(&bookmarks, "{}").unwrap();
    std::fs::create_dir_all(home.join("programs")).unwrap();
    std::fs::write(home.join("programs/Chrome"), "").unwrap();
    web(&mut s.window.nova).brings.home = Some(home);
    s.press("#connections");
    s.adds("#setup-here");
    s.run(400.);
    for look in ["dusk", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.run(400.);
        s.shot(&format!("setup-chrome-{look}"));
    }
    let leaf = serde_json::json!({"type":"url","name":"Orchard","url":"https://orchard.example/"});
    let all = serde_json::json!({"roots":{"bookmark_bar":{"children":[leaf]}}});
    // What is written only now comes, so nobody read it before.
    std::fs::write(bookmarks, all.to_string()).unwrap();
    assert!(!seen(&s.window.nova).known.is_marked("https://orchard.example/"));
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    assert!(s.says("#set-chrome").contains("You'll need to sign in to sites again"));
    assert!(seen(&s.window.nova).known.is_marked("https://orchard.example/"));
}

/// The same person on both sides: new here, with two other browsers. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn photos_of_setting_up_this_computer() {
    let mut s = Screen::new();
    let home = s.window.nova.data.join("home");
    let browsers = if cfg!(target_os = "macos") {
        ["Library/Application Support/Google/Chrome", "Library/Application Support/Microsoft Edge"]
    } else {
        ["AppData/Local/Google/Chrome/User Data", "AppData/Local/Microsoft/Edge/User Data"]
    };
    for it in browsers {
        std::fs::create_dir_all(home.join(it).join("Default")).unwrap();
        std::fs::write(home.join(it).join("Default/Bookmarks"), "{}").unwrap();
    }
    web(&mut s.window.nova).brings.home = Some(home);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(600.0);
    for frame in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("set-up-{frame}-{wide}"));
            s.press("#connections");
            s.run(400.0);
            s.adds("#setup-here");
            s.run(400.0);
            s.shot(&format!("set-up-{frame}-{wide}-menu"));
            s.key(Key::Escape, PLAIN);
            s.run(400.0);
        }
    }
}

/// Three pages came beside a session for its agent to work in: the first is in sight, in the second the person pressed.
#[test]
fn a_page_its_agent_is_done_with_closes_and_is_there_again_when_it_works_in_it_again() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    s.window.nova.act(|d| assert!(d.set("agents-pages", "on")));
    let sites = ["shop", "bank", "tea"].map(|it| (format!("https://{it}.example"), it));
    let its = works_on(&mut s, talk, &sites.each_ref().map(|(url, name)| (url.as_str(), *name, "Reads")));
    let open = |s: &Screen| its.iter().map(|it| s.window.nova.desk.has_tab(View::Thing(*it))).collect::<Vec<_>>();
    super::hear(&mut s.window.nova, PageId(FIRST + 2), News::Focus(true));
    super::hear(&mut s.window.nova, PageId(FIRST + 2), News::Focus(false));
    // Five seconds in which nobody does anything.
    let rests = |s: &mut Screen| {
        crate::nova::WALL.set(Some(crate::nova::now() + 5_000));
        s.jump(5.0);
    };
    for n in 1..4 {
        super::hear(&mut s.window.nova, PageId(FIRST + n), News::Held(Holder::Nobody));
        super::hear(&mut s.window.nova, PageId(FIRST + n), News::Asleep(true));
    }
    rests(&mut s);
    assert_eq!(open(&s), [true; 3], "its agent is at work");
    s.window.nova.act(|d| d.stop(talk));
    s.until("it stopped", |s| !s.window.nova.desk.thing(talk).unwrap().busy());
    rests(&mut s);
    assert_eq!(open(&s), [true, true, false]);
    assert!(super::page(&s.window.nova, its[2]).is_none(), "and its program ends");
    // The next message leads the agent there once more.
    s.say("wait");
    s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
    s.run(100.0);
    assert_eq!(open(&s), [true, true, false], "it did nothing there yet");
    let page = PageId(FIRST + 9);
    web(&mut s.window.nova).open.get_mut(&its[2]).expect("an agent has it, so it is there").id = Some(page);
    super::hear(&mut s.window.nova, page, News::Held(Holder::Agent(talk.0)));
    s.run(100.0);
    assert_eq!(open(&s), [true; 3]);
    // What the person puts away while it works stays away.
    s.window.nova.act(|d| d.put_behind(its[2]));
    super::hear(&mut s.window.nova, page, News::Held(Holder::Agent(talk.0)));
    s.run(100.0);
    assert_eq!(open(&s), [true, true, false]);
}

/// It went on a moment before the work was over. First it has to be there, and its row and its link lead to where it was last.
#[test]
fn a_page_that_loads_when_the_work_ends_closes_once_it_is_there_and_rests() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    s.window.nova.act(|d| assert!(d.set("agents-pages", "on")));
    let its = works_on(
        &mut s,
        talk,
        &[("https://shop.example", "Shop", "Reads"), ("https://bank.example/a", "Bank", "Reads")],
    );
    let bank = PageId(FIRST + 2);
    let hears = |s: &mut Screen, news| super::hear(&mut s.window.nova, bank, news);
    let rests = |s: &mut Screen| {
        crate::nova::WALL.set(Some(crate::nova::now() + 5_000));
        s.jump(5.0);
    };
    hears(&mut s, News::Loading);
    hears(&mut s, News::Address("https://bank.example/b".into()));
    hears(&mut s, News::Held(Holder::Nobody));
    s.window.nova.act(|d| d.stop(talk));
    s.until("it stopped", |s| !s.window.nova.desk.thing(talk).unwrap().busy());
    rests(&mut s);
    assert!(s.window.nova.desk.has_tab(View::Thing(its[1])), "it is on its way");
    hears(&mut s, News::Title("Accounts".into()));
    hears(&mut s, News::Loaded { ok: true });
    rests(&mut s);
    assert!(s.window.nova.desk.has_tab(View::Thing(its[1])), "nothing says yet that nothing is in it");
    let told = &super::page(&s.window.nova, its[1]).unwrap().told;
    assert_eq!(told.0, "https://bank.example/b", "its computer knows that before it goes");
    hears(&mut s, News::Asleep(true));
    rests(&mut s);
    assert!(!s.window.nova.desk.has_tab(View::Thing(its[1])));
}

/// Its work is over, and its pages rest.
fn is_done(s: &mut Screen, talk: ThingId, all: u32) {
    for n in 1..=all {
        super::hear(&mut s.window.nova, PageId(FIRST + n), News::Held(Holder::Nobody));
        super::hear(&mut s.window.nova, PageId(FIRST + n), News::Asleep(true));
    }
    s.window.nova.act(|d| d.stop(talk));
    s.until("it stopped", |s| !s.window.nova.desk.thing(talk).unwrap().busy());
}

/// Nobody does anything for five seconds.
fn still(s: &mut Screen) {
    crate::nova::WALL.set(Some(crate::nova::now() + 5_000));
    s.jump(5.0);
    s.run(600.0);
}

/// The pointer lies on a tab, and the person may press there any moment. None goes from under it, and no other comes there.
#[test]
fn no_tab_goes_while_the_pointer_is_on_the_tabs() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    s.window.nova.act(|d| assert!(d.set("agents-pages", "on")));
    let sites = ["shop", "bank", "tea"].map(|it| (format!("https://{it}.example"), it));
    let its = works_on(&mut s, talk, &sites.each_ref().map(|(url, name)| (url.as_str(), *name, "Reads")));
    let open = |s: &Screen| its.iter().map(|it| s.window.nova.desk.has_tab(View::Thing(*it))).collect::<Vec<_>>();
    let cross = s.one("[aria-label=\"Close bank\"]");
    let stood = s.middle(cross);
    s.over(cross);
    is_done(&mut s, talk, 3);
    for n in 0..8 {
        s.over(s.one(if n % 2 == 0 { "[aria-label=\"Close bank\"]" } else { "[aria-label=\"Close tea\"]" }));
        crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
        s.jump(1.0);
    }
    assert_eq!(open(&s), [true; 3]);
    assert_eq!(s.middle(s.one("[aria-label=\"Close bank\"]")), stood);
    s.over_nothing();
    still(&mut s);
    assert_eq!(open(&s).iter().filter(|it| **it).count(), 1, "the one in sight stays");
}

/// It plays, or a film of it runs: it is there until that ends, and then it goes as the others do.
#[test]
fn a_page_that_plays_sound_stays_until_it_is_quiet() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let talk = talk_at_work(&mut s);
    s.window.nova.act(|d| assert!(d.set("agents-pages", "on")));
    let sites = ["shop", "bank", "tea"].map(|it| (format!("https://{it}.example"), it));
    let its = works_on(&mut s, talk, &sites.each_ref().map(|(url, name)| (url.as_str(), *name, "Reads")));
    let open = |s: &Screen| its.iter().map(|it| s.window.nova.desk.has_tab(View::Thing(*it))).collect::<Vec<_>>();
    super::hear(&mut s.window.nova, PageId(FIRST + 2), News::Sound { plays: true, silent: false });
    is_done(&mut s, talk, 3);
    still(&mut s);
    let was = open(&s);
    super::hear(&mut s.window.nova, PageId(FIRST + 2), News::Sound { plays: false, silent: false });
    still(&mut s);
    assert_eq!((was, open(&s)), (vec![true, true, false], vec![true, false, false]), "the first one is in sight");
}

/// So many pages of the person's, or of this agent's, that no window has loaded yet.
fn not_loaded(s: &mut Screen, by: Option<ThingId>, many: u128) -> Vec<ThingId> {
    use nova_model::{Down, Row, Thing};
    let desk = &s.window.nova.desk;
    let space = desk.thing(desk.nova().unwrap()).unwrap().workspace;
    let ids: Vec<_> = (1..=many).map(|n| ThingId(uuid::Uuid::from_u128(n))).collect();
    let row = |id: &ThingId| {
        let profile = if by.is_some() { Profile::Agents } else { Profile::Mine };
        let kind = Kind::Page { url: format!("https://site-{}.example", id.0.as_u128()), profile };
        let new = Thing::new(*id, space, kind, "Site".into(), crate::nova::now() - 95_000);
        Row::Thing(Thing { from: by, behind: by.is_some(), ..new })
    };
    let rows = ids.iter().map(row).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
    ids
}

/// The pages that began to load, in the order in which they did.
fn begun(s: &Screen) -> Vec<u128> {
    super::did(&s.window.nova).iter().filter(|it| it.1 == "opens").map(|it| it.0.0.as_u128()).collect()
}

/// It is there, or it did not come.
fn came_or_not(s: &mut Screen, thing: ThingId, news: News) {
    is_numbered(s, thing);
    super::hear(&mut s.window.nova, ID, news);
    s.run(32.0);
}

/// Four pages side by side, as a window has them that opens again.
fn four_in_sight() -> (Screen, Vec<ThingId>) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1800.0, 1000.0, 1.0);
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let all = not_loaded(&mut s, None, 4);
    s.window.nova.act(|d| {
        d.go(View::Thing(all[0]));
        for it in &all[1..] {
            let pane = d.tab().unwrap().at;
            d.put_down(nova_desk::Hold::Thing(*it), nova_desk::Onto::Pane(pane, nova_desk::Side::Right));
        }
        d.go(View::Thing(all[2]));
    });
    s.run(300.0);
    (s, all)
}

/// "When you load a lot of websites in, they kind of shove-load so it's all at once." (110)
#[test]
fn of_many_pages_two_load_at_once_and_the_one_in_front_is_first() {
    let (mut s, all) = four_in_sight();
    let first = begun(&s);
    assert_eq!((first[0], first.len()), (3, 2), "{first:?}");
    came_or_not(&mut s, all[2], News::Loaded { ok: true });
    assert_eq!(begun(&s).len(), 3, "one is there, and the next one begins");
    let third = ThingId(uuid::Uuid::from_u128(begun(&s)[2]));
    came_or_not(&mut s, third, News::Failed("This site cannot be found.".into()));
    assert_eq!(begun(&s).len(), 4, "one that does not come holds up nobody");
}

/// Each says that it loads, also while it waits for its turn.
#[test]
fn a_page_that_waits_for_its_turn_looks_as_one_that_loads() {
    let (s, _) = four_in_sight();
    assert_eq!(begun(&s).len(), 2);
    assert_eq!(s.all(".page-address[aria-label$=loading]").len(), 4);
}

#[test]
fn one_that_is_stopped_before_its_turn_does_not_begin_until_it_is_asked_to() {
    let (mut s, all) = four_in_sight();
    let waits = *all.iter().find(|it| !begun(&s).contains(&it.0.as_u128())).unwrap();
    let press = |s: &mut Screen, name: &str| {
        let pane = s.window.nova.desk.tab().unwrap().panes().into_iter().find(|it| it.view == View::Thing(waits));
        s.press(&format!("#pane-{} [aria-label={name}]", pane.unwrap().id));
    };
    press(&mut s, "Stop");
    s.jump(5.0);
    assert_eq!(begun(&s).len(), 3, "all but this one");
    press(&mut s, "Reload");
    s.run(300.0);
    assert_eq!(begun(&s).len(), 4);
}

#[test]
fn one_that_hangs_does_not_hold_up_the_next_for_long() {
    let (mut s, _) = four_in_sight();
    assert_eq!(begun(&s).len(), 2);
    s.jump(4.5);
    assert_eq!(begun(&s).len(), 4);
}

/// Each tab that one only passed loaded as well, and the one that they wanted had to share with all of them.
#[test]
fn what_one_flips_past_does_not_load_and_what_one_stays_on_does() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.run(1_000.0);
    let all = not_loaded(&mut s, None, 12);
    s.window.nova.act(|d| d.go(View::Thing(all[0])));
    s.run(16.0);
    assert_eq!(begun(&s), [1], "one press, and it loads at once");
    for it in &all[1..] {
        s.window.nova.act(|d| d.go(View::Thing(*it)));
        s.run(80.0);
    }
    assert_eq!(begun(&s), [1]);
    s.run(300.0);
    assert_eq!(begun(&s), [1, 12]);
    // Two are on their way. Whoever goes to a third one does not wait for them.
    s.run(600.0);
    s.window.nova.act(|d| d.go(View::Thing(all[5])));
    s.run(16.0);
    assert_eq!(begun(&s), [1, 12, 6]);
}

/// Each page that comes tells its name and its sign. Its tab has both already, so nothing in the row goes anywhere.
#[test]
fn the_row_stands_still_while_the_pages_come() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let all = not_loaded(&mut s, None, 5);
    for it in &all {
        s.window.nova.act(|d| d.go(View::Thing(*it)));
        s.run(500.0);
    }
    let stand = |s: &mut Screen| s.all("#tabs .tab").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let before = stand(&mut s);
    assert_eq!((before.len(), begun(&s).len()), (5, 5));
    for it in &all {
        for news in [News::Loading, News::Title("Site".into()), News::Loaded { ok: true }] {
            came_or_not(&mut s, *it, news);
            assert_eq!(stand(&mut s), before);
        }
    }
}

/// Its window opens while it works on ten. It waits for the one that it asks for, and nobody waits for the others.
#[test]
fn the_pages_of_an_agent_at_work_come_one_after_the_other_and_the_one_it_asks_for_at_once() {
    use nova_model::{Down, PageAsk, PageWant};
    let mut s = Screen::new();
    let talk = talk_at_work(&mut s);
    let all = not_loaded(&mut s, Some(talk), 10);
    s.run(300.0);
    assert_eq!(begun(&s).len(), 2, "{:?}", begun(&s));
    let wants = *all.iter().find(|it| !begun(&s).contains(&it.0.as_u128())).unwrap();
    let ask = PageAsk {
        id: uuid::Uuid::from_u128(77),
        page: wants,
        by: talk,
        limit: 1_000,
        want: PageWant::Look,
        given: vec![],
        person: false,
        alone: None,
        signs_in: None,
    };
    s.window.nova.hear(crate::nova::HERE, vec![Down::Page(ask)]);
    assert_eq!(begun(&s).last(), Some(&wants.0.as_u128()));
    s.run(32.0);
    assert_eq!(begun(&s).len(), 3, "and no other one with it");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: a session while its agent reads five pages, and a moment after that.
#[test]
#[ignore = "it makes pictures"]
fn pages_of_an_agent_before_and_after_its_work() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    for wide in [1440, 860] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide as f32, 900.0, 1.0);
        let talk = talk_at_work(&mut s);
        s.window.nova.act(|d| assert!(d.set("agents-pages", "on")));
        let all = [
            ("https://lamps.example", "Lamps"),
            ("https://linen.example", "Linen prices"),
            ("https://wood.example", "Oak and ash"),
            ("http://localhost:3000/", "My shop"),
            ("https://paint.example", "Paint"),
        ];
        works_on(&mut s, talk, &all.map(|(url, name)| (url, name, "Reads")));
        s.run(600.0);
        s.picture(&folder.join(format!("{wide}-1-at-work.png")));
        for n in 1..6 {
            super::hear(&mut s.window.nova, PageId(FIRST + n), News::Held(Holder::Nobody));
            super::hear(&mut s.window.nova, PageId(FIRST + n), News::Asleep(true));
        }
        s.window.nova.act(|d| d.stop(talk));
        s.until("it stopped", |s| !s.window.nova.desk.thing(talk).unwrap().busy());
        crate::nova::WALL.set(Some(crate::nova::now() + 5_000));
        s.jump(5.0);
        s.run(600.0);
        s.picture(&folder.join(format!("{wide}-2-done.png")));
        s.press("#closed-tabs");
        s.run(600.0);
        s.picture(&folder.join(format!("{wide}-3-closed.png")));
        crate::nova::WALL.set(None);
    }
}

/// A page in front of a covered window falls asleep. Windows tells nobody that the others went away, and until the window saw it
/// the page stood still in front of the person. Nobody does anything here: the window finds out by itself.
#[test]
fn a_window_with_a_page_in_front_sees_by_itself_that_it_is_uncovered() {
    use crate::tests::asked;
    use stencil_window::Doc;

    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    s.window.ui.blur();
    asked(&mut s, 60_000.0);
    for drawn in [true, false] {
        s.window.rate.covered = Some(|_| true);
        if drawn {
            s.frame();
        } else {
            // No picture tells it, only what its engine says.
            std::thread::sleep(Duration::from_millis(1_100));
            s.window.refresh();
        }
        assert!(s.window.nova.unseen, "drawn {drawn}: somebody sees it");
        let looks = asked(&mut s, 60_000.0);
        assert!(s.window.nova.unseen && looks <= 300, "drawn {drawn}: {looks} looks in a minute");
        s.window.rate.covered = Some(|_| false);
        asked(&mut s, 1_000.0);
        assert!(!s.window.nova.unseen, "drawn {drawn}: the page sleeps on");
        asked(&mut s, 60_000.0);
    }
}

/// Where the system itself says that nobody sees the window, it also says when somebody does again. A picture in between would
/// wake the page for nobody.
#[test]
fn a_window_that_the_system_hides_is_not_woken_for_its_page() {
    use crate::tests::asked;
    use stencil_window::Doc;

    let mut s = Screen::new();
    page(&mut s);
    came(&mut s, "Start");
    s.window.ui.blur();
    s.window.rate.covered = Some(|_| false);
    asked(&mut s, 60_000.0);
    s.window.ui.set_occluded(true);
    s.window.refresh();
    assert!(s.window.nova.unseen, "somebody sees it");
    let due = s.window.ui.next_app_timer_due();
    assert!(due.is_none_or(|at| at > s.window.ui.now), "{due:?} at {}", s.window.ui.now);
}

/// On a desktop that nobody sees Windows calls a window covered, in its answer to the call that shows a picture. Who stands in for
/// that call there (`unseen.rs`), and the meter behind it, know only the calls that stand in their table.
#[test]
fn each_call_that_shows_a_picture_on_windows_is_known_to_who_stands_in_for_it() {
    let kit = include_str!("../../vendor/stencil-gfx/src/gpu/d3d11/surface.rs");
    let here = include_str!("unseen.rs");
    for call in ["Present", "Present1"].into_iter().filter(|it| kit.contains(&format!(".raw.{it}("))) {
        assert!(
            here.contains(&format!(".{call}), ")),
            "the kit shows pictures with {call}, and nobody stands in for it"
        );
    }
}
