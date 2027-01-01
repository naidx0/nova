//! An hour of a day with the browser, as a person has it and not by feature: what they see at each step, how many presses it
//! took, and what moved under their eyes. `NOVA_PICTURES=<folder>`, run with `--ignored`. `NOVA_SITES` names a folder with
//! pictures of made-up sites, for no engine for web pages is here: `mail.png` and `mail-icon.png` for `mail.example`.

use std::path::PathBuf;

use nova_desk::{Strip, View};
use nova_model::ThingId;
use nova_pages::{Dialog, Download, Form, Holder, May, News, PageId, Turn, Wish};
use stencil_ui::gfx::{Radii, Rect, Sampling};
use stencil_ui::{ImageKey, InputEvent, Key, Modifiers, NodeId, PaintCx, Painted, Pointer, PointerButton};

use super::tests::{awake, hears};
use super::{front, pixels, view, web};
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };
const SHIFT: Modifiers = Modifiers { primary: true, shift: true, ..PLAIN };

struct Site(ImageKey, f32);

impl Painted for Site {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let (room, corners): (Rect, _) = (cx.content.raw(), cx.radii());
        let Some(it) = cx.image(self.0) else { return };
        cx.scene.push_clip(room, corners);
        cx.scene.image(Rect::new(room.x, room.y, 1144.0, self.1), Radii::default(), it, 1.0, Sampling::Linear);
        cx.scene.pop_clip();
    }
}

/// The page in front says it.
fn says(s: &mut Screen, news: News) {
    let thing = front(&s.window.nova).expect("a page in front");
    hears(s, thing, news);
}

struct Hour {
    s: Screen,
    step: usize,
    wide: f32,
    presses: usize,
}

const SITES: [(&str, &str); 25] = [
    ("mail.example/inbox", "Inbox (3) - Harbour Mail"),
    ("calendar.example/january", "January - Weekplan"),
    ("tickets.example/week", "This week - Fieldwork"),
    ("tickets.example/FW-311", "FW-311 The export stops at 10,000 rows - Fieldwork"),
    ("docs.example/webhooks", "Webhooks - Paperclip Docs"),
    ("docs.example/errors", "Errors and retries - Paperclip Docs"),
    ("wiki.example/Tides", "Tides - The Open Book"),
    ("bank.example/accounts", "Accounts - Riverside Bank"),
    ("shop.example/lamps", "Lamps - Lamp and Linen"),
    ("shop.example/lamps/3", "Lamp 3 - Lamp and Linen"),
    ("news.example/", "The Morning Sheet"),
    ("news.example/harbour-bridge", "Harbour bridge opens a month early - The Morning Sheet"),
    ("video.example/lighthouse", "How a lighthouse is built - Longplay"),
    ("localhost:5107/orders", "Orders"),
    ("docs.example/keys", "Keys - Paperclip Docs"),
    ("wiki.example/Harbour", "Harbour - The Open Book"),
    ("shop.example/basket", "Basket - Lamp and Linen"),
    ("tickets.example/FW-309", "FW-309 Wrong total in the basket - Fieldwork"),
    ("tickets.example/FW-305", "FW-305 Print view cuts the last line - Fieldwork"),
    ("news.example/weather", "Weather - The Morning Sheet"),
    ("docs.example/limits", "Limits - Paperclip Docs"),
    ("video.example/oars", "Making an oar by hand - Longplay"),
    ("wiki.example/Oar", "Oar - The Open Book"),
    ("calendar.example/february", "February - Weekplan"),
    ("mail.example/sent", "Sent - Harbour Mail"),
];

fn sites() -> Option<PathBuf> {
    std::env::var_os("NOVA_SITES").map(PathBuf::from)
}

impl Hour {
    fn new(wide: f32) -> Self {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.window.nova.act(|d| _ = d.set("frame", "black"));
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.over_nothing();
        s.run(400.0);
        Self { s, step: 0, wide, presses: 0 }
    }

    /// The page in front looks like its site.
    fn draws(&mut self) {
        let Some(folder) = sites() else { return };
        for thing in web(&mut self.s.window.nova).open.keys().copied().collect::<Vec<_>>() {
            let Some(node) = self.s.window.ui.get_element_by_id(&view::node_id(thing)) else { continue };
            let Some(page) = super::page(&self.s.window.nova, thing).filter(|it| it.trouble.is_none()) else {
                continue;
            };
            let name = page.address.trim_start_matches("https://").trim_start_matches("http://");
            let name = name.split(['.', ':', '/']).next().unwrap_or_default().to_owned();
            let Ok(png) = std::fs::read(folder.join(format!("{name}.png"))) else { continue };
            let Some(dots) = pixels(&png) else { continue };
            let high = 1144.0 * dots.0.height as f32 / dots.0.width as f32;
            let key = self.s.window.ui.add_image_for(node, std::sync::Arc::unwrap_or_clone(dots.0));
            self.s.window.ui.set_painted(node, Site(key, high));
        }
    }

    /// What one sees now, and where the parts stand that a hand or an eye rests on.
    fn sees(&mut self, what: &str) {
        self.step += 1;
        self.s.run(500.0);
        self.draws();
        self.s.still(&format!("hour-{}-{:02}-{}", self.wide, self.step, what.replace([' ', ','], "-")));
        let mut at = |what: &str| {
            let all = self.s.all(what);
            let first = all.first().map(|it| self.s.rect(*it).map(|v| (v * 10.0).round() / 10.0));
            format!("{what} {} {first:?}", all.len())
        };
        let parts = [".tab", ".tab.on", ".page-lies", ".page-over", ".page-load", ".note"].map(&mut at).join(" | ");
        println!("STEP {:02} {what}: {} presses; {parts}", self.step, std::mem::take(&mut self.presses));
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.presses += 1;
        self.s.key(key, mods);
        self.s.run(120.0);
    }

    fn press(&mut self, what: &str) -> bool {
        let one =
            self.s.all(what).into_iter().find(|it| matches!(self.s.rect(*it), [_, _, w, h] if w > 0.0 && h > 0.0));
        let Some(one) = one else {
            println!("NOT THERE: {what}");
            return false;
        };
        self.on(one, PointerButton::Primary, PLAIN);
        true
    }

    fn on(&mut self, node: NodeId, button: PointerButton, mods: Modifiers) {
        self.presses += 1;
        self.s.press_modified(node, button, mods);
        self.s.run(250.0);
    }

    fn menu(&mut self) {
        println!("MENU {:?}", self.s.each(".pop:not(.closing) .mi"));
    }

    fn escape(&mut self) {
        self.s.key(Key::Escape, PLAIN);
        self.s.run(300.0);
    }

    fn goes(&mut self, address: &str) -> ThingId {
        self.s.window.nova.act(|d| _ = d.new_tab(Strip::Browser));
        self.s.window.nova.focus_box();
        self.s.run(64.0);
        self.s.say(address);
        self.s.run(64.0);
        front(&self.s.window.nova).unwrap_or_else(|| panic!("no page for {address}"))
    }

    /// It is there, as an engine would say it.
    fn came(&mut self, thing: ThingId, address: &str, title: &str) {
        awake(&mut self.s, thing);
        let whole =
            if address.starts_with("localhost") { format!("http://{address}") } else { format!("https://{address}") };
        let icon = sites().and_then(|it| {
            let name = address.split(['.', ':']).next().unwrap_or_default();
            std::fs::read(it.join(format!("{name}-icon.png"))).ok()
        });
        for it in [
            News::Loading,
            News::Address(whole),
            News::Title(title.into()),
            News::Icon(icon),
            News::Loaded { ok: true },
            News::CanGo { back: true, forward: false },
        ] {
            hears(&mut self.s, thing, it);
        }
    }

    fn tabs(&mut self, many: usize) -> Vec<ThingId> {
        let mut all = vec![];
        for (address, title) in &SITES[..many] {
            let thing = self.goes(address);
            self.came(thing, address, title);
            all.push(thing);
        }
        all
    }

    fn to(&mut self, thing: ThingId) {
        self.s.window.nova.act(|d| d.go(View::Thing(thing)));
        self.s.window.nova.focus_box();
        self.s.run(300.0);
    }
}

fn hour(wide: f32) {
    let mut h = Hour::new(wide);
    // Eight in the morning: what was open yesterday.
    let all = h.tabs(25);
    h.to(all[0]);
    h.sees("25 tabs of yesterday");
    // Where is the bank? The eye goes over the row, then a hand rests on one.
    if let Some(tab) = h.s.all(".tab").get(3).copied() {
        h.s.over(tab);
        h.s.run(1500.0);
        stencil_kit::TooltipLayer::default().sync(&mut h.s.window.ui);
        h.sees("a hand rests on a tab");
        h.s.all(".tooltip").into_iter().for_each(|it| h.s.window.ui.remove(it));
        h.s.over_nothing();
    }
    if h.press("#more-tabs") {
        h.menu();
        h.sees("the tabs that do not fit");
        h.escape();
    }
    h.key(Key::Char('k'), CTRL);
    h.sees("find anything, empty");
    h.s.types("bank");
    h.sees("the bank by its name");
    h.key(Key::Enter, PLAIN);
    h.sees("the bank is in front");
    // It signed one out in the night.
    let bank = all[7];
    h.came(bank, "signin.example/bank", "Sign in - Riverside Bank");
    says(&mut h.s, News::SignIn(Some(Form { origin: "https://signin.example".into(), names: vec!["ada".into()] })));
    h.sees("signed out in the middle");
    h.came(bank, "bank.example/accounts", "Accounts - Riverside Bank");
    h.sees("in again");
    // A new page.
    h.key(Key::Char('t'), CTRL);
    h.sees("a new tab");
    h.s.types("tid");
    h.sees("three letters of a page from yesterday");
    h.key(Key::Enter, PLAIN);
    h.sees("Enter after three letters");
    h.key(Key::Char('t'), CTRL);
    h.s.types("how high is the tide on friday");
    h.sees("a question in a new tab");
    h.escape();
    h.key(Key::Char('w'), CTRL);
    h.sees("the new tab is closed again");
    let mail = all[0];
    h.to(mail);
    h.key(Key::Char('l'), CTRL);
    h.sees("the address is to be typed");
    h.s.types("docs");
    h.sees("four letters over a page");
    h.escape();
    // A link from a letter goes behind, and is read later.
    let before = h.s.all(".tab").len();
    says(&mut h.s, News::Link { address: "https://shop.example/offer".into(), front: false });
    h.sees("a link opened behind");
    println!("TABS {before} -> {}", h.s.all(".tab").len());
    h.key(Key::Tab, CTRL);
    h.s.lets_go(Key::Char(' '), PLAIN);
    super::keys::on_key_up(&mut h.s.window.nova);
    h.sees("Ctrl Tab");
    // Loads for some time.
    let slow = h.goes("news.example/archive");
    awake(&mut h.s, slow);
    says(&mut h.s, News::Loading);
    h.sees("a page that loads slowly");
    says(&mut h.s, News::Failed("This site cannot be found.".into()));
    h.sees("a site that cannot be found");
    h.came(slow, "news.example/archive", "Archive - The Morning Sheet");
    h.key(Key::Char('f'), CTRL);
    h.sees("find in the page, empty");
    h.s.types("harbour");
    says(&mut h.s, News::Found { at: 3, of: 17 });
    h.sees("3 of 17");
    says(&mut h.s, News::Found { at: 0, of: 0 });
    h.sees("nothing found");
    h.escape();
    // It closes, and one lands somewhere.
    h.key(Key::Char('w'), CTRL);
    let lands = front(&h.s.window.nova).and_then(|it| h.s.window.nova.desk.thing(it).map(|t| t.name.clone()));
    println!("LANDS after closing: {lands:?}");
    h.sees("where one lands when a tab closes");
    if h.press("#closed-tabs") {
        h.menu();
        h.sees("what was closed");
        h.escape();
    }
    if h.press("#more-tabs") {
        h.menu();
        h.escape();
    }
    h.key(Key::Char('t'), SHIFT);
    h.sees("back with its key");
    // Everything one can do with a page and with a tab.
    let tab = h.s.one(".tab.on");
    h.on(tab, PointerButton::Secondary, PLAIN);
    h.menu();
    h.sees("the menu of a tab");
    h.escape();
    let line = h.s.all(".page-address").first().copied();
    if let Some(line) = line {
        h.on(line, PointerButton::Secondary, PLAIN);
        h.menu();
        h.sees("the menu of a page");
        h.escape();
    }
    // A file.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Offer 2041 for the windows on the harbour side.pdf");
    std::fs::write(&file, "words").unwrap();
    let docs = all[4];
    h.to(docs);
    let loads = |s: &mut Screen, state| hears(s, docs, News::Download { file: file.clone(), state });
    loads(&mut h.s, Download::Started);
    loads(&mut h.s, Download::Comes(40));
    h.sees("a download at 40");
    loads(&mut h.s, Download::Done);
    h.sees("the file is there");
    let two = folder.path().join("photos.zip");
    std::fs::write(&two, "words").unwrap();
    hears(&mut h.s, docs, News::Download { file: two, state: Download::Done });
    h.sees("a second file");
    h.to(mail);
    h.sees("another tab after the download");
    h.to(docs);
    h.sees("back at the page with the download");
    h.escape();
    // It asks, it hangs, it dies.
    hears(
        &mut h.s,
        docs,
        News::Asks(Some(Dialog { words: "Changes that you made may not be saved.".into(), choice: true, text: None })),
    );
    h.sees("a page asks whether one leaves");
    h.escape();
    says(&mut h.s, News::Hangs(true));
    h.sees("a page that hangs");
    says(&mut h.s, News::Hangs(false));
    says(&mut h.s, News::Died { words: "This page stopped.".into(), back: false });
    h.sees("a page that stopped");
    h.came(docs, "docs.example/webhooks", "Webhooks - Paperclip Docs");
    says(&mut h.s, News::Wishes(Some(Wish { origin: "https://docs.example".into(), what: May::Hear })));
    h.sees("it wants to hear");
    h.escape();
    says(&mut h.s, News::Wishes(None));
    says(&mut h.s, News::Zoom(1.25));
    h.sees("larger by a quarter");
    // Something plays in a tab at the back.
    let video = all[12];
    hears(&mut h.s, video, News::Sound { plays: true, silent: false });
    h.sees("something plays behind");
    h.to(video);
    h.sees("the page that plays");
    says(&mut h.s, News::Full(true));
    h.sees("the whole screen");
    h.s.run(4000.0);
    h.sees("the whole screen, later");
    says(&mut h.s, News::Full(false));
    h.sees("and back");
    // Kept.
    h.key(Key::Char('d'), CTRL);
    h.sees("Ctrl D on a page");
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_with_the_browser_wide() {
    hour(1440.0);
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_with_the_browser_narrow() {
    hour(860.0);
}

/// A page beside a talk, and an agent that works in one while one reads another.
#[test]
#[ignore = "pictures to look at"]
fn an_hour_beside_an_agent() {
    for wide in [1440.0, 860.0] {
        let mut h = Hour::new(wide);
        h.step = 60;
        let all = h.tabs(4);
        h.key(Key::Char('t'), CTRL);
        h.s.say("wait");
        h.s.run(200.0);
        let talk = h.s.window.nova.here().expect("a session");
        h.s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
        h.sees("an agent at work");
        hears(&mut h.s, all[1], News::Held(Holder::Agent(talk.0)));
        h.sees("it has a page");
        h.to(all[1]);
        h.sees("the page that it has");
        says(&mut h.s, News::Hand { at: [400.0, 300.0], presses: true });
        h.sees("its hand on the page");
        says(&mut h.s, News::Held(Holder::Person));
        says(&mut h.s, News::YourTurn { reason: Turn::SignIn, words: "Sign in to Weekplan, then I go on.".into() });
        h.sees("it wants me to sign in");
        h.to(all[2]);
        h.sees("one reads another meanwhile");
        h.to(talk);
        h.sees("back at the talk");
        h.key(Key::Char('d'), CTRL);
        h.sees("the talk is split");
        h.press("#new-page");
        h.sees("a page beside it, new");
        h.s.types("doc");
        h.sees("three letters beside it");
        h.key(Key::Enter, PLAIN);
        let beside = front(&h.s.window.nova);
        println!("BESIDE {beside:?} of {all:?}");
        h.sees("a page beside the talk");
    }
}

/// A small window for a sign-in, and a tab from yesterday.
#[test]
#[ignore = "pictures to look at"]
fn an_hour_signing_in() {
    let mut h = Hour::new(1440.0);
    h.step = 80;
    let all = h.tabs(3);
    says(
        &mut h.s,
        News::Opened { page: PageId(500), address: "https://accounts.example/sign-in".into(), behind: false },
    );
    h.sees("a small window for the sign-in");
    h.s.does(InputEvent::PointerMove { x: 700.0, y: 400.0, pointer: Pointer::MOUSE, mods: PLAIN });
    println!("FRONT {:?} of {all:?}", front(&h.s.window.nova));
    h.key(Key::Char('w'), CTRL);
    h.sees("it closed");
}

/// What the hour left open, each by itself and with its numbers.
#[test]
#[ignore = "numbers to read"]
fn an_hour_looked_at_again() {
    let mut h = Hour::new(1440.0);
    h.step = 90;
    let all = h.tabs(25);
    let row = |h: &Hour| h.s.window.nova.desk.tabs().iter().map(|t| t.look.name.to_string()).collect::<Vec<_>>();
    // A link that opens behind: which place has it, and does one see it?
    h.to(all[4]);
    says(&mut h.s, News::Link { address: "https://docs.example/signing".into(), front: false });
    h.s.run(500.0);
    let names = row(&h);
    println!(
        "BEHIND from place 5, now at place {} of {}",
        names.iter().position(|n| n.contains("docs.example")).map_or(0, |n| n + 1),
        names.len()
    );
    // And one that opens in front.
    says(&mut h.s, News::Link { address: "https://docs.example/front".into(), front: true });
    h.s.run(500.0);
    println!("IN FRONT, the tab stands at {:?}", h.s.rect(h.s.one(".tab.on")));
    h.sees("a link in front");
    // Sound that comes out of a tab one does not see.
    h.to(all[0]);
    hears(&mut h.s, all[14], News::Sound { plays: true, silent: false });
    h.s.run(500.0);
    println!(
        "SOUND of a hidden tab: {} signs in the row, {} in the list",
        h.s.all(".tab-sound").len(),
        h.s.all(".opened .tab-sound, .opened [class*=sound]").len()
    );
    h.press("#more-tabs");
    h.sees("which one plays");
    h.escape();
    // It loads: does anything move?
    let slow = h.goes("news.example/slow");
    awake(&mut h.s, slow);
    says(&mut h.s, News::Loading);
    h.s.run(1000.0);
    h.sees("loads, one second");
    h.s.run(700.0);
    h.sees("loads, two seconds");
    h.to(all[0]);
    h.sees("it loads behind");
    h.to(slow);
    h.came(slow, "news.example/slow", "Slow - The Morning Sheet");
    h.key(Key::Char('w'), CTRL);
    // Found again by its name.
    h.key(Key::Char('k'), CTRL);
    h.s.types("slow");
    h.sees("a closed one is looked for");
    println!("FOUND {:?}", h.s.each(".hit"));
    h.escape();
    for typed in ["slow", "news", "bank", "docs"] {
        h.key(Key::Char('w'), CTRL);
        h.key(Key::Char('t'), CTRL);
        h.s.types(typed);
        h.s.run(200.0);
        println!("NEW TAB {typed}: {:?}", h.s.each(".goes"));
    }
    h.sees("a site by its first letters");
    h.key(Key::Char('w'), CTRL);
    // Enter where the address says the open page.
    h.to(all[0]);
    let before = h.s.window.nova.desk.tabs().len();
    h.key(Key::Char('l'), CTRL);
    h.s.types("bank");
    println!("ADDRESS bank: {:?}", h.s.each(".page-offers .goes"));
    h.key(Key::Enter, PLAIN);
    let there = row(&h);
    println!(
        "ENTER: {before} -> {} tabs, the letter page is now {:?}",
        there.len(),
        super::page(&h.s.window.nova, all[0]).map(|p| p.address.clone())
    );
    // Three files one after the other, and then a link.
    let folder = tempfile::tempdir().unwrap();
    h.to(all[4]);
    for name in ["one.pdf", "two.pdf", "three.pdf"] {
        let file = folder.path().join(name);
        std::fs::write(&file, "words").unwrap();
        hears(&mut h.s, all[4], News::Download { file: file.clone(), state: Download::Started });
        hears(&mut h.s, all[4], News::Download { file, state: Download::Done });
    }
    h.s.run(500.0);
    println!("FILES {:?}", h.s.each(".page-load p"));
    says(&mut h.s, News::Loading);
    h.s.run(300.0);
    println!("FILES after the next page {:?}", h.s.each(".page-load p"));
    // Four closed with the cross at one place.
    h.to(all[2]);
    for n in 0..4 {
        let Some(cross) = h.s.all(".tab.on .shut, .tab.on [aria-label^='Close']").first().copied() else {
            println!("no cross");
            break;
        };
        let at = h.s.rect(cross);
        println!("CROSS {n}: {at:?} of {:?}", h.s.says(".tab.on"));
        h.on(cross, PointerButton::Primary, PLAIN);
        h.s.run(400.0);
    }
}

/// Two doubts of the hour.
#[test]
#[ignore = "numbers to read"]
fn an_hour_doubted() {
    let mut h = Hour::new(1440.0);
    h.step = 100;
    let all = h.tabs(5);
    h.to(all[2]);
    let place = |h: &Hour, end: &str| {
        let tabs = h.s.window.nova.desk.tabs();
        let at = tabs.iter().position(|t| {
            t.main.thing().and_then(|it| super::address_of(&h.s.window.nova, it)).is_some_and(|a| a.0.ends_with(end))
        });
        (at.map(|n| n + 1), tabs.len())
    };
    says(&mut h.s, News::Link { address: "https://a.example/new".into(), front: true });
    h.s.run(500.0);
    println!(
        "DOUBT link in front: front is it {}, place {:?}",
        front(&h.s.window.nova) != Some(all[2]),
        place(&h, "/new")
    );
    h.to(all[2]);
    says(&mut h.s, News::Link { address: "https://a.example/one".into(), front: false });
    says(&mut h.s, News::Link { address: "https://a.example/two".into(), front: true });
    h.s.run(500.0);
    println!("DOUBT one behind, then one in front: front is another {}", front(&h.s.window.nova) != Some(all[2]));
    h.to(all[2]);
    says(&mut h.s, News::Opened { page: PageId(900), address: "https://a.example/popup".into(), behind: false });
    println!(
        "DOUBT opened by the page: place {:?}, front {}",
        place(&h, "/popup"),
        front(&h.s.window.nova) != Some(all[2])
    );
    // An agent asks for my hand in a page while I read another.
    h.key(Key::Char('t'), CTRL);
    h.s.say("wait");
    h.s.run(200.0);
    let talk = h.s.window.nova.here().expect("a session");
    h.s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
    hears(&mut h.s, all[1], News::Held(Holder::Agent(talk.0)));
    hears(&mut h.s, all[1], News::Held(Holder::Person));
    hears(
        &mut h.s,
        all[1],
        News::YourTurn { reason: Turn::SignIn, words: "Sign in to Weekplan, then I go on.".into() },
    );
    h.to(all[2]);
    for ms in [500.0, 3000.0] {
        h.s.run(ms);
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.s.run(100.0);
        let tabs = h.s.window.nova.desk.tabs();
        let needs: Vec<_> = tabs.iter().filter(|t| t.needs_you).map(|t| t.look.name.to_string()).collect();
        println!("DOUBT after {ms}: tabs that need me {needs:?}, session row {:?}", h.s.each(".session"));
    }
    h.sees("it needs me while I read another");
    h.to(talk);
    println!("DOUBT in the talk {:?}", h.s.says(".talk-foot, .busy, .pane.on").chars().take(200).collect::<String>());
}
