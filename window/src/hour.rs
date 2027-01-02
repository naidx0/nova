//! An hour with agents at work, as a person has it: six sessions, eight helpers, a long answer, three questions.
//! `NOVA_PICTURES=<folder>`, run with `--ignored`.

use std::path::Path;

use nova_desk::View;
use nova_model::{
    Down, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
};
use serde_json::{Map, Value, json};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };

const BIG: &str = "The checkout is slow on a phone. Find out why and mend it. Use helpers where it saves time.";
const REFUND: &str = "Refund the double charge of this morning.";
const PRICES: &str = "Put the spring prices into the shop.";
const OLD: &str = "Clean up the old order form.";
const PHOTOS: &str = "Make the photos of the jars small enough for a phone.";
const STEER: &str = "Leave the tablet as it is, please.";
const WHY: &str = "Why did the photos take so long?";
const LAST: &str = "Write two lines for the shop's news.";

fn plays(data: &Path) {
    let helps = [
        ("a", "Measure the first page", "Reading the numbers of last week"),
        ("b", "Read how the photos load", "photos.ts asks for all 48 at once"),
        ("c", "Check the payment form", "The form waits for the map"),
        ("d", "Try it on a slow phone", "9 seconds until one can press"),
        ("e", "Look for old scripts", "Three scripts nobody uses"),
        ("f", "Compare with January", "It was 3 seconds in January"),
        ("g", "Read the messages of guests", "Eleven guests wrote about it"),
        ("h", "Check the fonts", "Four fonts, two are used"),
    ];
    let mut big = String::from(
        "full 38\nplan Measure the page, Find what is slow, Mend the photos, Mend the form, Run the tests\n\
         say I look at what happens when a guest opens the checkout, and ask eight helpers to look at one part each.\n\
         read src/checkout.ts, src/photos.ts, src/pay.ts\nsearch loadAll\n",
    );
    for (n, about, _) in helps {
        big += &format!(
            "help {n} asks Explore | {about} | {about}, and say in one line what you found.\nhelp {n} behind\n"
        );
    }
    for (n, _, line) in helps {
        big += &format!("sleep 60\nhelp {n} run npm run measure\nhelp {n} say {line}\n");
    }
    big += "run npm run measure ## See how long the first page takes\nhold first\n\
        ran npm run measure => first page 9.1 s\\nphotos 6.8 s\\nform 1.2 s\n";
    for (n, _, line) in &helps[..5] {
        big += &format!("help {n} done {line}\n");
    }
    big += "say The photos are most of it: 48 of them load at once, though a phone shows three.\n\
        plan +Measure the page, +Find what is slow, Mend the photos, Mend the form, Run the tests\n\
        edit src/photos.ts export const FIRST = 3;\\nexport const later = (all) => all.slice(FIRST);\n\
        edit src/pay.ts export const map = 'later';\n\
        hold second\n\
        choose How many photos may load at first? Three: as many as a phone shows, Six: one swipe more, All of them\n\
        free Which phones matter to you? Phones of the last four years, Every phone that opens the shop\n\
        choose May the map load after the payment? Yes: the form is there 1 second sooner, No\n\
        say Good. Three photos at first, and the map comes after the payment.\n\
        run npm test ## Run the tests\nhold third\nran npm test => 212 passed\n\
        plan +Measure the page, +Find what is slow, +Mend the photos, +Mend the form, +Run the tests\n";
    for (n, _, line) in &helps[5..] {
        big += &format!("help {n} done {line}\n");
    }
    big += "stream 6\nused 300 71 95\noffers Put it online";
    let answer = "say The refund is ready: 24.00 euros back to the card that paid twice.";
    let all = [
        (BIG, big),
        (REFUND, format!("read src/till.ts\nsay The card was charged twice at 9:14. I can give one back.\nask till refund 24.00 --card 4411\n{answer}")),
        (PRICES, "read prices.csv\nsay I put them in one after the other.\nsleep 400\nlimit 90".into()),
        (OLD, "say I look for what still uses it.\nsearch orderForm\nrun npm run unused\nwait".into()),
        (PHOTOS, "say I make them smaller, one after the other.\nrun npm run shrink\nhold photos\nran npm run shrink => 48 photos, 31 MB to 4 MB\nedit photos.json small\nsay All 48 photos are small now: 4 MB in place of 31.".into()),
        (STEER, "say I leave the tablet alone.".into()),
        (WHY, "think The person asks about the photos. They were loaded all at once.\nsay They were 31 MB, and the phone asked for all of them before it showed the first one.".into()),
        (LAST, "sleep 500\nsay The shop opens three times as fast on a phone.\\nThe photos come as you swipe.".into()),
    ];
    let all: Map<_, _> = all.into_iter().map(|(said, does)| (said.to_owned(), json!(does))).collect();
    std::fs::write(data.join("plays.json"), Value::Object(all).to_string()).unwrap();
}

struct Hour {
    s: Screen,
    wide: f32,
    n: u32,
    /// Who has a tab, from the left.
    tabs: Vec<ThingId>,
}

impl Hour {
    fn shot(&mut self, what: &str) {
        self.n += 1;
        self.s.run(300.0);
        for part in [".talk-now .talk-says", ".talk-now .step-now .fades"] {
            for it in self.s.all(part) {
                let (is, whole) = (self.s.rect(it)[2], self.s.window.ui.scroll_size(it).w);
                eprintln!(
                    "SEEN {} {:02}-{what} {part}: {is:.0} of {whole:.0} {:?}",
                    self.wide,
                    self.n,
                    self.s.window.ui.text_content(it)
                );
            }
        }
        if !self.s.all("#about").is_empty() {
            eprintln!("ABOUT {} {:02}-{what}: {}", self.wide, self.n, self.s.says("#about"));
        }
        self.s.still(&format!("{}-{:02}-{what}", self.wide, self.n));
    }

    fn at(&mut self, what: &str, ms: f64) {
        self.s.live(ms, |_, _| ());
        self.shot(what);
    }

    fn goes(&self, file: &str) {
        std::fs::write(self.s.folder().join(file), "").unwrap();
    }

    fn new(&mut self) {
        self.s.key(Key::Char('t'), CTRL);
        self.s.run(400.0);
    }

    fn here(&self) -> ThingId {
        self.s.window.nova.here().unwrap()
    }

    fn mark(&self, of: ThingId) -> Mark {
        self.s.window.nova.desk.thing(of).map(|it| it.mark.clone()).unwrap_or_default()
    }

    /// By its line at the left, as a person does.
    fn opens(&mut self, of: ThingId) {
        let name = self.s.window.nova.desk.thing(of).unwrap().name.clone();
        let ui = &self.s.window.ui;
        let line = self
            .s
            .all(".list .line, #list .line, .lines .line")
            .into_iter()
            .find(|it| ui.text_content(*it).contains(&name));
        match line {
            Some(line) => self.s.press_with(line, PointerButton::Primary),
            None => {
                let at = self.tabs.iter().position(|it| *it == of).unwrap();
                let tab = self.s.all(".tab")[at];
                self.s.press_with(tab, PointerButton::Primary);
            }
        }
        self.s.run(500.0);
    }

    fn press(&mut self, what: &str) -> bool {
        let it = self.s.all(what).first().copied();
        match it {
            Some(it) => self.s.press_with(it, PointerButton::Primary),
            None => eprintln!("nothing to press: {what}"),
        }
        self.s.run(500.0);
        it.is_some()
    }

    fn studio(&mut self) {
        let host = Host {
            id: HostId(uuid::Uuid::from_u128(26)),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let now = crate::nova::now();
        let room = Workspace::new(WorkspaceId::new(), "Harbour map".into(), None, now);
        let kind = || Kind::Thread { pick: None };
        let mut one = Thing::new(ThingId::new(), room.id, kind(), "Tide times on the map".into(), now - 9 * 60_000);
        (one.mark, one.line) = (Mark::Working { work: Work::Run }, "Drawing the tides of April".into());
        let mut two = Thing::new(ThingId::new(), room.id, kind(), "Depths at the outer pier".into(), now - 50 * 60_000);
        (two.mark, two.line) = (Mark::Fresh, "The depths are in, in metres".into());
        let (start, nova) = (StartId::new(), ThingId::new());
        self.s.window.nova.act(|d| {
            d.link("ssh:studio");
            d.hear("ssh:studio", Down::Welcome { protocol: PROTOCOL, host, start, nova });
            let rows = vec![Row::Workspace(room), Row::Thing(one), Row::Thing(two)];
            d.hear("ssh:studio", Down::Rows { rev: 1, rows, anew: true });
        });
        self.s.run(400.0);
    }
}

fn hour(wide: f32, high: f32) {
    let mut s = crate::six::with("claude");
    plays(s.folder());
    s.window.nova.act(|d| _ = d.set("frame", "ultra"));
    s.asks_first();
    s.window.ui.set_viewport(wide, high, 1.0);
    s.run(500.0);
    let mut h = Hour { s, wide, n: 0, tabs: vec![] };
    h.studio();
    h.shot("begin");
    h.s.types(BIG);
    h.shot("typed");
    h.s.for_an_agent();
    h.s.key(Key::Enter, PLAIN);
    h.at("sent-300ms", 300.0);
    let big = h.here();
    h.tabs.push(big);
    h.at("sent-1500ms", 1200.0);
    h.at("eight-helpers", 3000.0);
    h.press("[id^=\"crew-\"]");
    h.shot("helpers-open");
    h.s.key(Key::Escape, PLAIN);
    h.s.run(400.0);
    h.shot("helpers-escape");
    // "See all" beside it, where there is room for both. In a small window its page would lie over the talk.
    if wide > 1000.0 {
        if h.s.all("#crew-see").is_empty() {
            h.press("[id^=\"crew-\"]");
        }
        h.press("#crew-see");
    }
    h.new();
    h.s.say(REFUND);
    let refund = h.here();
    h.tabs.push(refund);
    h.s.until("it asks", |s| s.window.nova.desk.thing(refund).is_some_and(|it| it.mark == Mark::Asks));
    h.at("refund-asks", 600.0);
    h.s.window.nova.act(|d| d.begin_with(0, "codex"));
    h.new();
    h.s.run(500.0);
    h.s.say(PRICES);
    let prices = h.here();
    h.tabs.push(prices);
    h.s.until("limit", |s| s.window.nova.desk.thing(prices).is_some_and(|it| it.limit.is_some()));
    h.at("prices-limit", 600.0);
    h.s.window.nova.act(|d| d.begin_with(0, "claude"));
    h.new();
    h.s.run(500.0);
    h.s.say(OLD);
    let old = h.here();
    h.tabs.push(old);
    h.at("old-works", 1500.0);
    h.s.key(Key::Escape, PLAIN);
    h.at("old-escape", 800.0);
    if matches!(h.mark(old), Mark::Working { .. }) {
        h.s.window.nova.act(|d| d.stop(old));
    }
    h.at("old-stopped", 1200.0);
    h.new();
    h.s.say(PHOTOS);
    let photos = h.here();
    h.tabs.push(photos);
    h.at("photos-work", 1500.0);
    h.opens(big);
    h.shot("back-to-big");
    h.goes("first");
    h.at("big-goes-on", 1500.0);
    // One ends while one types here.
    h.s.types("Leave the tab");
    h.goes("photos");
    let done = |s: &Screen| s.window.nova.desk.thing(photos).is_some_and(|it| it.mark == Mark::Fresh);
    h.s.until("the photos are done", done);
    h.at("photos-done-while-typing", 500.0);
    h.at("photos-done-later", 5000.0);
    h.s.types("let as it is, please.");
    h.s.key(Key::Enter, PLAIN);
    h.at("steered-300ms", 300.0);
    h.at("steered-2s", 1700.0);
    h.goes("second");
    let asks = |s: &Screen| s.window.nova.desk.thing(big).is_some_and(|it| it.mark == Mark::Asks);
    h.s.until("the first question", asks);
    h.at("question-1", 700.0);
    h.s.types("1");
    h.shot("typed-1");
    h.s.key(Key::Enter, PLAIN);
    h.at("question-1-key", 200.0);
    h.at("question-2", 1200.0);
    h.s.types("Phones of the last four years, and mine");
    h.shot("question-2-typed");
    h.s.key(Key::Enter, PLAIN);
    h.at("question-3", 1200.0);
    h.s.types("1");
    h.shot("typed-1");
    h.s.key(Key::Enter, PLAIN);
    h.at("questions-answered", 1500.0);
    // The refund still waits.
    h.opens(refund);
    h.shot("refund-again");
    h.s.key(Key::Enter, PLAIN);
    h.at("refund-enter", 1500.0);
    h.opens(photos);
    h.shot("photos-read");
    h.s.say(WHY);
    h.at("photos-why", 1500.0);
    h.opens(old);
    h.shot("old-again");
    h.opens(big);
    h.goes("third");
    h.at("answer-1s", 1500.0);
    h.at("answer-3s", 2000.0);
    h.s.wheel(".pane.on .talk", -500.0);
    h.at("reads-further-up", 700.0);
    h.at("reads-further-up-later", 2500.0);
    let rests =
        |s: &Screen| s.window.nova.desk.thing(big).is_some_and(|it| matches!(it.mark, Mark::Fresh | Mark::Seen));
    h.s.until("the answer is there", rests);
    h.at("answer-done-further-up", 700.0);
    h.s.key(Key::End, CTRL);
    h.at("answer-done-end", 700.0);
    h.opens(prices);
    h.shot("prices-again");
    h.new();
    h.s.say(LAST);
    h.at("news", 1500.0);
    h.new();
    h.at("new-tab-at-the-end", 700.0);
    h.s.key(Key::Char('k'), CTRL);
    h.at("ctrl-k", 700.0);
    eprintln!("done with {} pictures", h.n);
}

#[test]
#[ignore = "pictures"]
fn pictures_of_an_hour_with_agents() {
    hour(1440.0, 900.0);
}

#[test]
#[ignore = "pictures"]
fn pictures_of_an_hour_with_agents_in_a_small_window() {
    hour(860.0, 700.0);
}

fn of(name: f32, all: &[(&str, &str)], looks: impl Fn(&mut Hour)) {
    let s = crate::six::with("claude");
    let all: Map<_, _> = all.iter().map(|(said, does)| ((*said).to_owned(), json!(does))).collect();
    std::fs::write(s.folder().join("plays.json"), Value::Object(all).to_string()).unwrap();
    let mut s = s;
    s.window.nova.act(|d| _ = d.set("frame", "ultra"));
    s.asks_first();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(500.0);
    looks(&mut Hour { s, wide: name, n: 0, tabs: vec![] });
}

const TWO: &str = "help a asks Explore | Measure the first page | Go.\nhelp a behind\nhelp b asks Explore | Check the fonts | Go.\n\
    help b behind\nsay I measure it.\nrun npm run measure\n";

#[test]
#[ignore = "pictures"]
fn pictures_of_an_escape_from_the_helpers() {
    let does = format!("{TWO}wait");
    of(1.0, &[(BIG, &does)], |h| {
        h.s.say(BIG);
        h.at("works", 2000.0);
        h.press("[id^=\"crew-\"]");
        h.shot("card");
        h.s.key(Key::Escape, PLAIN);
        h.at("escape", 300.0);
        h.s.key(Key::Escape, PLAIN);
        h.at("escape-twice", 1500.0);
        eprintln!("after two: {:?}", h.mark(h.here()));
    });
}

#[test]
#[ignore = "pictures"]
fn pictures_of_a_question_while_one_types() {
    let does = "say I look at it.\nrun npm run measure\nhold ask\nchoose How many photos may load at first? Three: as many as a phone shows, Six: one swipe more\nsay Good.\nwait";
    let two = "say I look at it.\nhold two\nalso Which phones matter to you? The last four years, Every phone\nalso May the map load after the payment? Yes, No\nchoose How many photos at first? Three, Six, All of them\nsay Good.";
    of(2.0, &[(BIG, does), (OLD, two)], |h| {
        h.s.say(BIG);
        h.at("works", 1500.0);
        h.s.types("Leave the tablet as it is");
        let of = h.here();
        h.goes("ask");
        h.s.until("asks", |s| s.window.nova.desk.thing(of).is_some_and(|it| it.mark == Mark::Asks));
        h.at("asks-while-typing", 600.0);
        h.s.types(", please");
        h.shot("typed-on");
        h.s.key(Key::Enter, PLAIN);
        h.at("sent", 1200.0);
        h.new();
        h.s.say(OLD);
        h.s.run(800.0);
        let of = h.here();
        h.goes("two");
        h.s.until("asks", |s| s.window.nova.desk.thing(of).is_some_and(|it| it.mark == Mark::Asks));
        h.at("three-at-once", 1200.0);
        h.s.types("2");
        h.s.key(Key::Enter, PLAIN);
        h.at("three-one-answered", 1000.0);
        h.s.types("1");
        h.s.key(Key::Enter, PLAIN);
        h.at("three-two-answered", 1000.0);
        h.s.types("1");
        h.s.key(Key::Enter, PLAIN);
        h.at("three-all-answered", 1000.0);
    });
}

#[test]
#[ignore = "pictures"]
fn pictures_of_a_yes_by_keys_and_of_the_inbox() {
    let does = "say The card was charged twice.\nask till refund 24.00 --card 4411\nsay The refund is ready.";
    of(3.0, &[(REFUND, does), (OLD, "say Clean.\nlimit 90"), (PHOTOS, "say Small.")], |h| {
        h.s.say(REFUND);
        let of = h.here();
        h.s.until("asks", |s| s.window.nova.desk.thing(of).is_some_and(|it| it.mark == Mark::Asks));
        h.at("asks", 600.0);
        h.s.key(Key::Tab, PLAIN);
        h.shot("tab");
        h.s.key(Key::Enter, PLAIN);
        h.at("tab-enter", 1000.0);
        eprintln!("after tab and enter: {:?}", h.mark(of));
        h.new();
        h.s.say(OLD);
        h.s.live(1500.0, |_, _| ());
        h.shot("limit");
        h.press(".talk .act, .rows .act");
        h.at("go-on-then", 800.0);
        h.new();
        h.shot("new-while-limit");
        h.s.say(PHOTOS);
        h.at("held", 1200.0);
        h.press("[title=\"Inbox\"], #inbox, [aria-label=\"Inbox\"]");
        h.at("inbox", 800.0);
        eprintln!("{}", h.s.says(".inbox"));
    });
}

#[test]
#[ignore = "pictures"]
fn pictures_of_after_lunch() {
    let long = "say I look at the page.\nread a.ts, b.ts\nrun npm test\nhold lunch\nran npm test => 212 passed\nedit photos.ts small\nstream 5";
    of(4.0, &[(BIG, long), (OLD, "say It is clean."), (PHOTOS, "say Small.")], |h| {
        h.s.say(BIG);
        let big = h.here();
        h.at("works", 1500.0);
        h.new();
        h.s.say(OLD);
        h.s.live(1500.0, |_, _| ());
        h.goes("lunch");
        h.s.until("done", |s| s.window.nova.desk.thing(big).is_some_and(|it| it.mark == Mark::Fresh));
        std::fs::write(h.s.folder().join("clock"), (120 * 60_000).to_string()).unwrap();
        crate::nova::WALL.set(Some(crate::nova::now() + 120 * 60_000));
        h.at("after-lunch", 1500.0);
        h.opens(big);
        h.at("opened", 600.0);
        h.s.wheel(".pane.on .talk", -900.0);
        h.at("read", 600.0);
        h.s.key(Key::End, PLAIN);
        h.at("end", 900.0);
        h.new();
        h.at("new-tab", 600.0);
        crate::nova::WALL.set(None);
    });
}

/// One turn of each: a list, two helpers, a question, an answer. Every row that is moved by more than a step between two
/// pictures, or is gone in one and there in the next, is written down.
#[test]
#[ignore = "pictures"]
fn what_jumps_in_a_turn() {
    for agent in ["claude", "codex", "omp"] {
        let mut s = crate::six::with(agent);
        s.window.ui.set_viewport(1100.0, 760.0, 1.0);
        s.run(400.0);
        s.for_an_agent();
        s.say(
            "plan Measure the page, Mend the photos, Run the tests\nsay I look at what is slow, and ask two helpers.\n\
             read a.ts, b.ts\nhelp h1 asks Explore | Measure it | x\nhelp h2 asks Explore | Read it | x\n\
             help h1 run npm run measure\nrun npm run measure ## See how long it takes\nsleep 1500\n\
             ran npm run measure => 9 s\nhelp h1 done Nine seconds\nhelp h2 done All at once\n\
             say The photos are most of it.\nplan +Measure the page, Mend the photos, Run the tests\n\
             edit src/a.ts one\nedit src/b.ts two\nsleep 1200\nchoose How many at first? Three, Six\n\
             say Good, three it is.\nrun npm test ## Run the tests\nsleep 1500\nran npm test => 212 passed\n\
             plan +Measure the page, +Mend the photos, +Run the tests\nsleep 300\nstream 3\nused 300 71 95",
        );
        let mut was: Vec<(String, f32)> = vec![];
        let mut looks = |s: &mut Screen, at: f64| {
            let mut is: Vec<(String, f32)> = vec![];
            for it in s.all(".talk-rows .bubble, .told-says, .told-does, .told-end, .answer, .card-name, .talk-says, .step-now, .question, .crew-switch") {
                let [_, y, w, h] = s.rect(it);
                if w > 0.0 && h > 0.0 {
                    is.push((s.window.ui.text_content(it).chars().take(30).collect(), y));
                }
            }
            for (name, y) in &is {
                if let Some((_, old)) = was.iter().find(|it| it.0 == *name && !name.is_empty())
                    && (y - old).abs() > 12.0
                {
                    eprintln!("JUMP {agent} {at:.0} {name:?}: {old:.0} to {y:.0}");
                }
            }
            for (name, y) in &was {
                if !is.iter().any(|it| it.0 == *name) {
                    eprintln!("GONE {agent} {at:.0} {name:?} at {y:.0}");
                }
            }
            was = is;
        };
        s.live(5000.0, |s, at| looks(s, at));
        s.until("it asks", |s| !s.window.nova.desk.questions(s.window.nova.here().unwrap()).is_empty());
        s.live(1200.0, |s, at| looks(s, 10_000.0 + at));
        s.still(&format!("turn-{agent}-1-asks"));
        s.types("1");
        s.key(Key::Enter, PLAIN);
        s.live(1500.0, |s, at| looks(s, 20_000.0 + at));
        s.still(&format!("turn-{agent}-2-goes-on"));
        s.live(6000.0, |s, at| looks(s, 30_000.0 + at));
        s.still(&format!("turn-{agent}-3-over"));
    }
}
