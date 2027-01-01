//! A second computer, as a person has it: everything works on the Desk, and Nova comes onto the Laptop. From its first
//! window until one goes on there with a session of the Desk, and the evening with both. Two windows and two engines that
//! find each other, made-up programs of the makers, and nothing real. `NOVA_PICTURES=<folder>`, run with `--ignored`.

use std::path::Path;
use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::View;
use nova_model::ThingId;
use nova_pages::Secret;
use nova_pages::others::Login;
use serde_json::{Map, Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton, ScrollBlock};

use super::signed;
use crate::devices::tests::{TurnsOff, screen_and_engine};
use crate::first::round_tests::{Is, Makers};
use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };
const PHOTOS: &str = "The photos in the shop load slowly. Find out why and mend it.";
const PRICES: &str = "Put the spring prices into the shop.";
const NEWS: &str = "Write two lines for the shop's news.";
const SHOW: &str = "Show me the page before and now.";
const ON: &str = "Now do the same for the photos of the jars.";

fn plays(data: &Path) {
    let all = [
        (
            PHOTOS,
            "read src/photos.ts\nrun npm run measure\nran npm run measure => 6.8 s\nedit src/photos.ts export const FIRST = 3;\nsay The page asked for all 48 photos at once. Now it asks for three, and the rest come as one swipes. It opens in 2 seconds and not in 7.",
        ),
        (PRICES, "read prices.csv\nsay I put them in one after the other.\nwait"),
        (NEWS, "say The shop opens three times as fast on a phone.\\nThe photos come as you swipe."),
        (
            ON,
            "read src/jars.ts\nedit src/jars.ts export const FIRST = 3;\nsay The jars load the same way now: three at first.",
        ),
        ("And the footer?", "say The footer has no photos."),
        (SHOW, "say Before and now:\\n\\n```compare\\nwas.png | Before\\nis.png | Now\\n```"),
    ];
    let all: Map<_, _> = all.into_iter().map(|(said, does)| (said.to_owned(), json!(does))).collect();
    std::fs::write(data.join("plays.json"), Value::Object(all).to_string()).unwrap();
}

/// The agents of the Desk, all signed in.
fn desk(data: &Path) {
    let one = |(name, label, models): (&str, &str, &[&str])| {
        let models: Vec<_> =
            models.iter().map(|it| json!({"name": it, "efforts": ["low", "medium", "high"]})).collect();
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models, "says_who": true, "sign_in": "true"})
    };
    let all: Value = [
        ("claude", "Claude Code", &["Opus 5.6", "Sonnet 5.6"][..]),
        ("codex", "Codex", &["GPT-6.2 Sol"][..]),
        ("grok", "Grok Build", &["Grok 4.7"][..]),
    ]
    .map(one)
    .into();
    std::fs::write(data.join("agents.json"), all.to_string()).unwrap();
    std::fs::write(data.join("absent"), "").unwrap();
    plays(data);
    let shop = data.join("shop");
    std::fs::create_dir_all(shop.join("src")).unwrap();
    std::fs::write(shop.join("src/photos.ts"), "export const FIRST = 48;\n").unwrap();
    for (name, ground) in [("was.png", [90, 96, 120, 255]), ("is.png", [236, 190, 84, 255])] {
        let (wide, mut to) = (480, vec![]);
        let tone = |at: u32| stencil_ui::color::Rgba8(if at % wide / 40 == 3 { [40, 44, 58, 255] } else { ground });
        stencil_image::encode_png(wide, 300, &(0..wide * 300).map(tone).collect::<Vec<_>>(), &mut to).unwrap();
        std::fs::write(shop.join(name), to).unwrap();
    }
    std::fs::write(shop.join("prices.csv"), "honey,8.50\njam,4.20\n").unwrap();
}

/// A person at one of the computers. Each press counts, each picture has a number.
struct Seat {
    s: Screen,
    name: &'static str,
    wide: f32,
    presses: u32,
    log: String,
}

impl Seat {
    fn of(name: &'static str, mut s: Screen, wide: f32) -> Self {
        s.window.nova.act(|d| _ = d.set("frame", "black"));
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.over_nothing();
        s.run(600.0);
        Self { s, name, wide, presses: 0, log: String::new() }
    }

    fn seen(&mut self, what: &str) -> Option<NodeId> {
        self.s.all(what).into_iter().find(|it| matches!(self.s.rect(*it), [_, _, w, h] if w > 0.0 && h > 0.0))
    }

    fn press(&mut self, what: &str) {
        let Some(it) = self.seen(what) else { panic!("{}: no {what}: {}", self.name, self.s.text()) };
        self.s.window.ui.scroll_into_view(it, ScrollBlock::Nearest);
        self.s.run(250.0);
        self.s.press_with(it, PointerButton::Primary);
        self.s.run(300.0);
        self.presses += 1;
        self.says(&format!("PRESS {} {what}", self.presses));
    }

    fn tries(&mut self, what: &str) -> bool {
        let is = self.seen(what).is_some();
        if is {
            self.press(what);
        } else {
            self.says(&format!("NOT THERE {what}"));
        }
        is
    }

    fn says(&mut self, words: &str) {
        eprintln!("{}: {words}", self.name);
        self.log += words;
        self.log.push('\n');
    }

    fn escape(&mut self) {
        self.s.key(Key::Escape, Modifiers::default());
        self.s.run(400.0);
    }
}

struct Two {
    a: Seat,
    b: Seat,
    n: u32,
    part: &'static str,
}

impl Two {
    fn both(&mut self, what: &str, so: impl Fn(&Screen, &Screen) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(&self.a.s, &self.b.s) {
            if Instant::now() > end {
                eprintln!("NEVER {what}\n  there: {}\n  here: {}", self.a.s.text(), self.b.s.text());
                return false;
            }
            self.a.s.run(16.0);
            self.b.s.run(16.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    fn goes(&mut self, ms: f64) {
        for _ in 0..(ms / 50.0) as u32 {
            self.a.s.run(50.0);
            self.b.s.run(50.0);
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn shot(&mut self, laptop: bool, what: &str) {
        self.goes(500.0);
        self.n += 1;
        let it = if laptop { &mut self.b } else { &mut self.a };
        let name = format!("{}-{}-{:02}-{}-{what}", it.wide, self.part, self.n, it.name.to_lowercase());
        let words = it.s.text().split_whitespace().count();
        let presses = it.presses;
        it.says(&format!("PICTURE {name} words {words} presses {presses}"));
        it.s.still(&name);
    }

    fn here(&mut self, what: &str) {
        self.shot(true, what);
    }

    fn there(&mut self, what: &str) {
        self.shot(false, what);
    }
}

fn says(s: &mut Screen, words: &str, name: &str) -> ThingId {
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    s.say(words);
    s.until("it begins", |s| s.window.nova.here().is_some());
    let it = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.rename(it, name));
    s.run(300.0);
    it
}

/// Everything works on the Desk.
fn first(book: &MemoryLookup, wide: f32) -> (Seat, TurnsOff, ThingId) {
    let (mut s, engine) = screen_and_engine("Desk", book, desk);
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 2));
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    let folder = s.folder().join("shop");
    s.window.nova.act(|d| _ = d.make_project(0, "Shop", Some(folder.display().to_string())));
    s.run(800.0);
    let it = says(&mut s, PHOTOS, "Photos that load slowly");
    s.until("its answer", |s| s.says(".answer").contains("2 seconds"));
    says(&mut s, PRICES, "Spring prices");
    s.until("it works", |s| s.says(".answer").contains("one after"));
    (Seat::of("Desk", s, wide), engine, it)
}

/// Nothing is on the Laptop but Nova: no agent of any maker.
fn second(book: &MemoryLookup, wide: f32) -> (Seat, TurnsOff, Makers) {
    let all = [
        ("claude", "Claude Code", Is::None),
        ("codex", "Codex", Is::None),
        ("grok", "Grok Build", Is::None),
        ("antigravity", "Antigravity", Is::None),
        ("devin", "Devin", Is::None),
        ("omp", "OMP", Is::None),
    ];
    let mut makers = None;
    let (mut s, engine) = screen_and_engine("Laptop", book, |data| {
        makers = Some(Makers::new(data, &all));
        std::fs::write(data.join("absent"), "").unwrap();
        plays(data);
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5));
    (Seat::of("Laptop", s, wide), engine, makers.unwrap())
}

/// They are saved at the Desk, as if the person had kept each at its site.
fn saves(s: &mut Screen) {
    let all: Vec<_> = (0..180).map(|n| format!("https://shop-{n}.example")).collect();
    let all =
        all.iter().map(|it| &**it).chain(["https://bank.example", "https://mail.example", "https://bread.example"]);
    let new =
        all.map(|origin| Login { origin: origin.into(), name: "ada".into(), secret: Secret::new("made-up".into()) });
    let n = &mut s.window.nova;
    let (new, _) = signed::logins(n).keep_all(new.collect()).unwrap();
    signed::doors(n, &new);
}

/// Both as they are before the Laptop knows of the Desk, and what ends the engine of the Desk.
struct World {
    t: Two,
    far: TurnsOff,
    makers: Makers,
    photos: ThingId,
    _near: TurnsOff,
}

fn world(wide: f32, name: &'static str) -> World {
    let book = MemoryLookup::new();
    let (mut a, far, photos) = first(&book, wide);
    saves(&mut a.s);
    let (b, near, makers) = second(&book, wide);
    World { t: Two { a, b, n: 0, part: name }, far, makers, photos, _near: near }
}

/// What a person does for it, and with pictures or not. The link goes in a way that Nova has none for.
fn pairs(t: &mut Two, looks: bool) {
    let shot = |t: &mut Two, laptop: bool, what: &str| {
        if looks {
            t.shot(laptop, what)
        }
    };
    shot(t, false, "everything-works");
    shot(t, true, "first-window");
    t.b.press("[id^=\"setup-start-\"]");
    shot(t, true, "set-up-menu");
    t.b.press("#set-computer");
    shot(t, true, "link-wanted");
    t.a.press("#connections");
    shot(t, false, "connections");
    if t.a.s.all("#add-computer").is_empty() {
        t.a.press("#shop-every");
        shot(t, false, "show-all");
    }
    t.a.press("#add-computer");
    shot(t, false, "add-a-computer");
    t.a.press("#add-device");
    assert!(t.both("the digits", |a, _| !a.all("#device-digits").is_empty()));
    t.goes(200.0);
    let link = t.a.s.clipboard().expect("it is copied already");
    let digits: String = t.a.s.says("#device-digits").chars().filter(char::is_ascii_digit).collect();
    t.a.says(&format!("the link has {} letters", link.len()));
    shot(t, false, "link-and-digits");
    t.b.s.does(InputEvent::Paste(link));
    t.b.s.run(100.0);
    if looks {
        let wrong = format!("{}{}", &digits[..5], (digits.as_bytes()[5] - b'0' + 1) % 10);
        t.b.s.types(&wrong);
        t.both("a no", |_, b| !b.all(".device-trouble").is_empty());
        t.here("wrong-digits");
    }
    t.b.s.types(&digits);
    assert!(t.both("the question", |_, b| !b.all("#yes").is_empty()));
    shot(t, true, "may-the-desk");
    t.b.press("#yes");
    t.both("it is over", |_, b| b.says(".yes-done") == "Done");
    t.goes(2_500.0);
}

/// From the first window until one goes on there with a session of the Desk.
fn comes(wide: f32) {
    let World { mut t, photos, .. } = world(wide, "1-comes");
    pairs(&mut t, true);
    t.here("paired");
    t.there("paired-there");
    t.b.s.leaves();
    t.goes(400.0);
    t.here("first-page-after");
    t.there("list-there");
    let row = format!("[id$=\"{photos}\"].session, #row-{photos}, #thing-{photos}");
    if t.b.seen(&row).is_none() {
        for it in t.b.s.all(".session") {
            let id = t.b.s.window.ui.attr(it, "id").and_then(|it| it.text().map(|it| it.into_owned()));
            eprintln!("  SESSION {id:?} {}", t.b.s.window.ui.text_content(it));
        }
    }
    let it = t.b.s.all(".session").into_iter().find(|it| t.b.s.window.ui.text_content(*it).contains("Photos"));
    if let Some(it) = it {
        t.b.s.press_with(it, PointerButton::Primary);
        t.b.presses += 1;
    } else {
        t.b.says("NO ROW of the session");
        t.b.s.window.nova.act(|d| d.go(View::Thing(photos)));
    }
    t.both("the talk", |_, b| b.says(".answer").contains("2 seconds"));
    t.here("session-of-the-desk");
    t.b.s.window.nova.focus_box();
    t.b.s.run(64.0);
    t.b.s.say(ON);
    t.both("its answer", |_, b| b.says(".talk").contains("three at first"));
    t.here("goes-on");
    t.there("seen-at-the-desk");
}

/// The Desk is shut while one works, and comes back.
fn shut(wide: f32) {
    let World { mut t, far, photos, .. } = world(wide, "2-shut");
    pairs(&mut t, false);
    t.b.s.leaves();
    t.b.s.window.nova.act(|d| d.go(View::Thing(photos)));
    t.both("the talk", |_, b| b.says(".answer").contains("2 seconds"));
    far.off();
    t.both("that it is away", |_, b| b.text().contains("away"));
    t.here("desk-is-away");
    t.b.s.window.nova.focus_box();
    t.b.s.run(64.0);
    t.b.s.say("And the footer?");
    t.here("what-i-wrote-waits");
    t.b.s.key(Key::Char('t'), CTRL);
    t.goes(400.0);
    t.here("new-tab-while-away");
    t.b.press("#connections");
    t.here("connections-while-away");
    t.b.s.leaves();
    t.b.s.window.nova.act(|d| d.go(View::Thing(photos)));
    far.on();
    let on = Instant::now();
    t.both("it went", |_, b| b.says(".talk").contains("no photos"));
    t.b.says(&format!("back after {:?}", on.elapsed()));
    t.here("it-went");
}

/// What works at the Desk works here, too: passwords, agents, a project that is not on this disk.
fn fills(wide: f32) {
    let World { mut t, far, makers, photos, .. } = world(wide, "3-fills");
    pairs(&mut t, false);
    t.b.s.leaves();
    t.both("how many", |_, b| b.says("#whole-card").contains("passwords"));
    t.here("card");
    t.b.press("#over-0");
    t.both("the question", |a, _| !a.all("#yes-picks").is_empty());
    t.there("which-passwords");
    t.a.press("#yes");
    t.both("they came", |_, b| b.all("#over-0").is_empty());
    t.here("passwords-came");
    t.b.press("#sign-in-all");
    for name in ["claude", "codex", "grok"] {
        for _ in 0..800 {
            if makers.has(&format!("{name}.began")) {
                break;
            }
            t.b.s.jump(0.1);
            t.goes(50.0);
        }
        t.here(&format!("sign-in-{name}"));
        makers.yes(name);
    }
    for _ in 0..600 {
        if t.b.s.all("#round").is_empty() && !t.b.s.says("#whole-card").contains("need") {
            break;
        }
        t.b.s.jump(0.1);
        t.goes(50.0);
    }
    t.here("all-signed-in");
    t.b.tries("#whole-close");
    t.goes(300.0);
    t.here("new-tab-after");
    t.b.press(".box .word-computer");
    t.here("which-computer");
    t.b.escape();
    t.b.tries("#new-project");
    t.here("which-project");
    t.b.escape();
    t.b.press("#connections");
    t.here("connections-after");
    // Agents answer at both now. The Desk was used last, and then its lid closes.
    t.b.s.leaves();
    t.b.s.window.nova.act(|d| d.go(View::Thing(photos)));
    t.both("the talk", |_, b| b.says(".answer").contains("2 seconds"));
    t.b.s.window.nova.focus_box();
    t.b.s.run(64.0);
    t.b.s.say(ON);
    t.both("its answer", |_, b| b.says(".talk").contains("three at first"));
    t.b.s.key(Key::Char('t'), CTRL);
    t.here("new-tab-while-the-desk-is-on");
    far.off();
    t.both("that it is away", |_, b| b.text().contains("away") || !b.all(".foot-away").is_empty());
    t.b.s.key(Key::Char('t'), CTRL);
    t.here("new-tab-while-the-desk-is-away");
}

/// Before anything is paired one begins on the Laptop, and the same afterwards on the way through its settings.
fn alone(wide: f32) {
    let World { mut t, .. } = world(wide, "4-alone");
    t.b.press("#settings");
    t.here("settings");
    t.b.s.leaves();
    t.b.press("#connections");
    t.here("connections");
    t.b.s.leaves();
    t.b.press(".minute-later");
    t.here("later");
}

/// The evening with both: the lid of the Desk, a picture, a session that begins on the Laptop, and a newer Nova.
fn both(wide: f32) {
    let World { mut t, photos, .. } = world(wide, "5-both");
    crate::setup::here_for_a_test(&t.b.s);
    pairs(&mut t, false);
    t.b.s.leaves();
    t.goes(400.0);
    // The first number takes an agent of the Desk.
    t.b.s.key(Key::Char('1'), Modifiers::default());
    t.goes(600.0);
    t.here("used-with-1");
    t.b.s.window.nova.focus_box();
    t.b.s.run(64.0);
    t.b.s.say(NEWS);
    t.both("its answer", |_, b| b.says(".answer").contains("three times"));
    t.here("begun-here-runs-there");
    t.there("seen-from-the-desk");
    t.b.s.window.nova.act(|d| d.go(View::Thing(photos)));
    t.both("the talk", |_, b| b.says(".answer").contains("2 seconds"));
    t.b.s.window.nova.focus_box();
    t.b.s.run(64.0);
    t.b.s.say(SHOW);
    t.both("the pictures", |_, b| b.says(".talk").contains("Before and now:"));
    t.goes(2_000.0);
    t.here("a-picture-of-the-desk");
    t.b.press("[id^=\"more-\"], .pane-head .more, [aria-label=\"More\"]");
    t.here("menu-of-the-session");
    t.b.escape();
    let road = t.b.s.window.nova.roads().into_iter().find(|it| it != crate::nova::HERE).unwrap();
    // The line breaks as it does when a lid closes: nothing said goodbye.
    t.b.s.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    t.b.s.run(400.0);
    let name = format!("{wide}-5-both-90-laptop-lid-closed");
    t.b.s.still(&name);
    let host = nova_model::Host {
        id: t.b.s.window.nova.desk.host_on(&road).unwrap(),
        name: "Desk".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: "0.0.1".into(),
    };
    let (start, nova) = (nova_model::StartId::new(), ThingId::new());
    t.b.s.window.nova.act(|d| {
        d.hear(&road, nova_model::Down::Welcome { protocol: nova_model::PROTOCOL, host, start, nova });
    });
    t.b.s.sheet("computers");
    t.b.s.run(600.0);
    let name = format!("{wide}-5-both-91-laptop-an-older-nova-there");
    t.b.s.still(&name);
}

macro_rules! plays {
    ($($name:ident: $does:ident $wide:literal;)*) => { $(
        #[test]
        #[ignore = "pictures"]
        fn $name() {
            $does($wide);
        }
    )* };
}

plays! {
    second_comes_1440: comes 1440.0;
    second_comes_860: comes 860.0;
    second_shut_1440: shut 1440.0;
    second_fills_1440: fills 1440.0;
    second_alone_1440: alone 1440.0;
    second_both_1440: both 1440.0;
    second_fills_860: fills 860.0;
}
