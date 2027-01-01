//! The morning of somebody who works with agents all day: `docs/ideas/hour-agents.md`, step by step, a picture at each.
//! `NOVA_PICTURES=<folder>`, run with `--ignored`.

use std::path::{Path, PathBuf};
use std::process::Command;

use nova_model::{Mark, ThingId};
use serde_json::{Map, Value, json};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, PointerButton};

use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };
const MINUTE: i64 = 60_000;

const REFUND: &str = "Two guests paid twice yesterday. Give them their money back.";
const PHOTOS: &str = "Make the photos of the cakes small enough for a phone.";
const WORDS: &str = "Put the product texts into French.";
const PAY: &str = "A second press on Pay charges the card twice. Mend that. Make a plan first.";
const PRICES: &str = "Put the spring prices into the shop. They are in prices.csv.";
const SLOW: &str = "The first page takes nine seconds on a phone. Find out why. Use helpers.";
const STEER: &str = "Leave the tablet as it is.";
const NEXT: &str = "Then write two lines about it for the news.";
const WHY: &str = "Why is the id made when the cart opens?";

const STEPS: [&str; 6] = [
    "Read how a payment goes from the button to the bank",
    "Write a test that presses Pay twice",
    "Give each payment an id of its own",
    "Use the id for the card and the voucher",
    "Hold the button while it pays",
    "Run all the tests",
];

fn plays(data: &Path) {
    let plan = json!({"title": "Charge a card only once", "why": "Two guests paid twice yesterday",
        "steps": STEPS.map(|it| json!({"words": it}))});
    let helps = [
        ("a", "Measure the first page", "The photos take 6.8 of 9.1 seconds"),
        ("b", "Read how the photos load", "photos.ts asks for all 48 at once"),
        ("c", "Look for scripts nobody uses", "Three of them, 400 KB"),
        ("d", "Try it on a slow phone", "The phone farm did not answer"),
        ("e", "Compare with January", "It was 3 seconds in January"),
    ];
    let mut slow = String::from("full 31\nsay I ask five helpers to look at one part each.\n");
    for (n, about, _) in helps {
        slow += &format!(
            "help {n} asks Explore | {about} | {about}, and say in one line what you found.\nhelp {n} behind\n"
        );
    }
    for (n, _, line) in helps {
        slow += &format!("sleep 50\nhelp {n} run npm run measure\nhelp {n} say {line}\n");
    }
    slow += "read src/first.ts, src/photos.ts\nrun npm run measure ## See how long the first page takes\nhold slow-1\n\
        help a done The photos take 6.8 of 9.1 seconds\nhelp b done photos.ts asks for all 48 at once\n\
        help d fail The phone farm did not answer\nhold slow-2\nran npm run measure => first page 9.1 s\\nphotos 6.8 s\n\
        help c done Three of them, 400 KB\nhelp e done It was 3 seconds in January\n\
        say The photos are most of it.\\n\\n- All 48 load at once: 6.8 of 9.1 seconds\\n- Three scripts that nobody uses: 1.1 seconds\\n- In January it was 3 seconds, before the new gallery\\n\\nI would load three photos first. That alone brings it to about 3 seconds.\n\
        offers Load three photos first";
    let all = [
        (REFUND, "read src/till.ts\nsay Both were charged twice at 17:14. I can give the second one back.\nask till refund 24.00 --card 4411\nsay Done. 24.00 euros are on their way to the card that ends in 4411.".to_owned()),
        (PHOTOS, "say I make them smaller, and the page asks for the small ones.\nread src/photos.ts\nrun npm run shrink\nsleep 200\nran npm run shrink => 48 photos, 31 MB to 4 MB\nedit src/photos.ts 'large' => 'small'\nrun npm test\nsleep 200\nran npm test => 48 passed\nsay All 48 photos are small now: 4 MB in place of 31. The page asks for the small ones, and the large ones stay where they were.".into()),
        (WORDS, "say I begin with the breads.\nread texts/bread.md\nedit texts/fr/bread.md Pain de campagne\nlimit 300".into()),
        (PAY, format!("read src/pay.ts, src/cart.ts\ncall plan {plan}\nsay I wrote a plan with six steps. Nothing is changed before you start it.")),
        (STEPS[0], "read src/pay.ts, src/cart.ts, src/bank.ts\nsleep 300\nsay The button calls pay() at each press, and nobody asks whether it runs.".into()),
        (STEPS[1], "edit test/twice.test.ts test('pays once', () => press(pay, 2));\nrun npm test -- twice ## See it fail\nhold plan-1\nran npm test -- twice => 1 failed\nsay The test presses twice and is red.".into()),
        (STEPS[2], "edit src/payment.ts export const id = (cart) => cart.payment ??= crypto.randomUUID();\nedit src/pay.ts charge(cart.total) => charge(cart.total, { id: id(cart) })\nsay Each cart has one id now.".into()),
        ("Use the id for the card only, not the voucher", "edit src/card.ts export const card = (cart) => id(cart);\nsay The card sends it.".into()),
        (STEPS[4], "call plan {\"state\": \"stopped\", \"came\": \"src/button.ts is open in another session, which changes it too\"}\nsay It stopped.".into()),
        (STEPS[5], "run npm test ## Run all the tests\nsleep 400\nran npm test => 49 passed\nsay All 49 tests pass.".into()),
        (PRICES, "read prices.csv\nsay There are 62 prices. Before I write them I need to know three things.\nhold prices-1\n\
            also From when do they count? From today: the shop shows them at once, From 1 March\n\
            also What about the 4 cakes that are not in the list?\n\
            choose Round to 10 cents? Yes: 4.27 becomes 4.30, No\n\
            say Good. I put them in one after the other.\nedit src/prices.ts export const bread = 4.3;\nrun npm run prices\nhold prices-2\nran npm run prices => 31 of 62\nlimit 90".into()),
        ("goes-on", "say I go on where it stopped.\nedit src/prices.ts export const cake = 32;\nsay All 62 prices are in.".into()),
        (SLOW, slow),
        (WHY, "say So that a second press finds the same id. Made at the press, each press would have one of its own, and the bank would see two payments.".into()),
        (NEXT, "say The shop now charges once, however often you press.\\nAnd it will soon be three times as fast on a phone.".into()),
    ];
    let all: Map<_, _> = all.into_iter().map(|(said, does)| (said.to_owned(), json!(does))).collect();
    std::fs::write(data.join("plays.json"), Value::Object(all).to_string()).unwrap();
}

fn git(folder: &Path, args: &[&str]) {
    let said = Command::new("git").args(args).current_dir(folder).output().unwrap();
    assert!(said.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&said.stderr));
}

fn shop(room: &Path) -> PathBuf {
    let work = room.join("bakery-shop");
    for folder in ["src", "test", "texts/fr"] {
        std::fs::create_dir_all(work.join(folder)).unwrap();
    }
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    let pay = "import { charge } from './bank'\n\nexport async function pay(cart) {\n  const done = await charge(cart.total)\n  return done.receipt\n}\n";
    let photos = "export function photo(cake) {\n  return `/photos/${'large'}/${cake.id}.jpg`\n}\n";
    for (name, is) in [
        ("src/pay.ts", pay),
        ("src/photos.ts", photos),
        ("src/cart.ts", "export const cart = {}\n"),
        ("src/bank.ts", "export const charge = () => {}\n"),
        ("prices.csv", "bread,4.27\n"),
        ("texts/bread.md", "Country bread\n"),
    ] {
        std::fs::write(work.join(name), is).unwrap();
    }
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "First"]);
    work
}

struct Hour {
    s: Screen,
    wide: f32,
    /// Presses and keys since the last picture.
    does: u32,
    /// How far the clock is ahead.
    ahead: i64,
}

impl Hour {
    /// The picture of a step, and what it says in words: what is over the box, what is asked, and each line of the list.
    fn step(&mut self, step: &str) {
        self.s.run(500.0);
        eprintln!("STEP {} {step}: {} presses", self.wide, std::mem::take(&mut self.does));
        for part in [".list .line, #list .line, .lines .line", ".talk-now", ".question", ".plan-comes", ".tab"] {
            let all = self.s.sees(part);
            if !all.is_empty() {
                eprintln!("   {part}: {all:?}");
            }
        }
        self.s.still(&format!("{}-{step}", self.wide));
    }

    fn lives(&mut self, ms: f64) {
        self.clock();
        self.s.live(ms, |_, _| ());
    }

    /// The window's clock is as far ahead as the engine's.
    fn clock(&self) {
        if self.ahead > 0 {
            crate::nova::WALL.set(None);
            crate::nova::WALL.set(Some(crate::nova::now() + self.ahead));
        }
    }

    fn goes(&self, file: &str) {
        std::fs::write(self.s.folder().join(file), "").unwrap();
    }

    fn here(&self) -> ThingId {
        self.s.window.nova.here().unwrap()
    }

    fn mark(&self, of: ThingId) -> Mark {
        self.s.window.nova.desk.thing(of).map(|it| it.mark.clone()).unwrap_or_default()
    }

    fn until(&mut self, what: &str, of: ThingId, so: impl Fn(&Mark) -> bool) {
        let from = std::time::Instant::now();
        while !so(&self.mark(of)) {
            if from.elapsed().as_secs() > 15 {
                eprintln!("NEVER {what}: {:?}", self.mark(of));
                return;
            }
            self.s.frame();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        self.lives(500.0);
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.does += 1;
        self.s.key(key, mods);
        self.lives(500.0);
    }

    /// Whether there was something to press.
    fn press(&mut self, what: &str) -> bool {
        let there = self.s.all(what).into_iter().find(|it| self.s.window.ui.rect(*it).raw().w > 0.0);
        let Some(it) = there else {
            eprintln!("NOTHING TO PRESS {what}");
            return false;
        };
        self.does += 1;
        self.s.press_with(it, PointerButton::Primary);
        self.lives(600.0);
        true
    }

    /// The first of them that says this.
    fn press_says(&mut self, what: &str, says: &str) -> bool {
        let all = self.s.all(what);
        let it =
            all.into_iter().find(|it| self.s.rect(*it)[2] > 0.0 && self.s.window.ui.text_content(*it).contains(says));
        let Some(it) = it else {
            eprintln!("NOTHING SAYS {says} in {what}: {:?}", self.s.sees(what));
            return false;
        };
        self.does += 1;
        self.s.press_with(it, PointerButton::Primary);
        self.lives(600.0);
        true
    }

    fn says(&mut self, words: &str) {
        self.does += 1;
        self.s.say(words);
        self.lives(300.0);
    }

    /// By its line in the list, or by its tab where the window is too narrow for one.
    fn opens(&mut self, of: ThingId) {
        let name = self.s.window.nova.desk.thing(of).unwrap().name.clone();
        let has_list = !self.s.sees(".list .line, #list .line, .lines .line").is_empty();
        if !has_list || !self.press_says(".list .line, #list .line, .lines .line", &name) {
            // Its tab, which has a shorter name there.
            self.does += 1;
            self.s.window.nova.act(|d| d.go_to(of, None));
            self.lives(600.0);
        }
    }

    fn time_goes(&mut self, minutes: i64) {
        self.ahead += minutes * MINUTE;
        std::fs::write(self.s.folder().join("clock"), self.ahead.to_string()).unwrap();
        self.lives(2500.0);
    }

    /// What there is to press in the pane in front, for who reads the log.
    fn presses(&mut self, what: &str) {
        let all = self.s.sees(&format!("{what} button"));
        eprintln!("   presses in {what}: {all:?}");
    }
}

fn is_over(mark: &Mark) -> bool {
    matches!(mark, Mark::Fresh | Mark::Seen)
}

fn hour(wide: f32, high: f32) {
    let s = crate::six::with("claude");
    plays(s.folder());
    std::fs::write(
        s.folder().join("goes-on"),
        "say I go on where it stopped.\nedit src/prices.ts export const cake = 32;\nsay All 62 prices are in.",
    )
    .unwrap();
    let work = shop(s.folder()).to_string_lossy().into_owned();
    let mut h = Hour { s, wide, does: 0, ahead: 0 };
    h.s.window.nova.act(|d| _ = d.set("frame", "black"));
    h.s.asks_first();
    h.s.window.ui.set_viewport(wide, high, 1.0);
    let project = h.s.window.nova.act(|d| d.make_project(0, "Bakery shop", Some(work)));
    let of_shop = |h: &mut Hour| {
        let here = h.here();
        h.s.window.nova.act(|d| d.choose_project(here, project));
    };
    h.lives(500.0);

    // Yesterday evening.
    of_shop(&mut h);
    h.says(REFUND);
    let refund = h.here();
    h.until("the refund asks", refund, |it| *it == Mark::Asks);
    h.key(Key::Char('t'), CTRL);
    of_shop(&mut h);
    h.press_says("button", "Later");
    h.says(PHOTOS);
    let photos = h.here();
    h.key(Key::Char('t'), CTRL);
    of_shop(&mut h);
    h.until("the photos are done", photos, is_over);
    h.says(WORDS);
    let words = h.here();
    h.until("a limit", words, |it| !matches!(it, Mark::Working { .. } | Mark::Idle));
    h.key(Key::Char('t'), CTRL);
    h.step("00-evening");
    h.time_goes(9 * 60);

    h.step("01-morning");
    h.key(Key::Char('a'), CTRL_SHIFT);
    h.step("02-who-waits");
    h.presses(".pane.on");
    h.key(Key::Enter, NONE);
    h.step("03-enter-says");
    if h.mark(refund) == Mark::Asks {
        h.press_says(".question button", "Allow");
    }
    h.until("the refund is done", refund, is_over);
    h.step("04-yes");
    h.key(Key::Char('a'), CTRL_SHIFT);
    h.step("05-next-that-waits");
    h.opens(words);
    h.step("06-limit-of-the-night");
    h.presses(".pane.on");
    h.opens(photos);
    h.step("07-done-at-night");
    h.presses(".pane.on");
    h.press_says(".pane.on button", "in 1 file");
    h.step("08-its-lines");
    h.presses(".pane.on, .changes");
    h.press(".proof-file");
    h.step("08b-beside");
    h.presses("body");
    h.press_says("button", "Commit");
    h.lives(2500.0);
    h.presses("body");
    h.step("09-committed");
    h.opens(photos);
    h.key(Key::Char('e'), CTRL);
    h.step("10-put-away");

    h.key(Key::Char('t'), CTRL);
    h.step("11-new-tab");
    of_shop(&mut h);
    h.s.types(PAY);
    h.step("12-the-payment");
    h.s.for_an_agent();
    h.key(Key::Enter, NONE);
    let pay = h.here();
    h.step("13-sent");
    h.until("the plan is there", pay, is_over);
    h.step("14-the-plan");
    h.presses(".pane.on");
    h.press(&format!("#change-{pay}"));
    h.step("15-all-six");
    let fourth = h.s.all(".plan textarea").into_iter().find(|it| h.s.window.ui.input_value(*it).contains("voucher"));
    if let Some(fourth) = fourth {
        h.does += 1;
        h.s.press_with(fourth, PointerButton::Primary);
        h.s.does(InputEvent::Command(EditCommand::SelectAll));
        h.s.types("Use the id for the card only, not the voucher");
        h.lives(600.0);
    }
    h.step("16-one-changed");
    h.press("#start-plan");
    h.step("17-started");
    h.presses(".pane.on");

    h.key(Key::Char('t'), CTRL);
    h.press(".pane.on .model, .model");
    h.step("18-who-does-it");
    h.s.types("astra");
    h.step("18b-codex");
    h.key(Key::Enter, NONE);
    of_shop(&mut h);
    h.says(PRICES);
    let prices = h.here();
    h.step("19-second-sent");
    h.s.window.nova.act(|d| d.begin_with(0, "claude"));
    h.key(Key::Char('t'), CTRL);
    of_shop(&mut h);
    h.s.types(SLOW);
    h.step("20-the-third");
    h.s.for_an_agent();
    h.key(Key::Enter, NONE);
    let slow = h.here();
    h.lives(2500.0);
    h.step("21-five-helpers");
    h.presses(".pane.on");
    h.press("[id^=\"crew-\"]");
    h.step("22-what-they-do");
    h.press(".crew-glass .helper");
    h.step("23-one-of-them");
    h.key(Key::Escape, NONE);
    h.step("23b-escape");
    h.opens(slow);
    h.step("24-back");
    h.opens(pay);
    h.step("25-where-is-the-plan");
    h.presses(".pane.on");

    h.s.types(STEER);
    h.step("26-into-the-work");
    h.key(Key::Enter, NONE);
    h.step("27-was-it-heard");
    h.goes("prices-1");
    h.until("codex asks", prices, |it| *it == Mark::Asks);
    h.lives(800.0);
    h.step("28-codex-asks");
    h.key(Key::Char('a'), CTRL_SHIFT);
    h.step("29-there");
    if h.here() != prices {
        h.opens(prices);
        h.step("29b-there-by-hand");
    }
    h.presses(".pane.on");
    h.s.types("1");
    h.step("30-first-typed");
    h.key(Key::Enter, NONE);
    h.lives(900.0);
    h.step("30b-first-answered");
    h.s.types("Leave them at the old price");
    h.key(Key::Enter, NONE);
    h.lives(900.0);
    h.step("31-second-answered");
    h.s.types("1");
    h.key(Key::Enter, NONE);
    h.lives(900.0);
    h.step("33-goes-on");
    h.goes("prices-2");
    h.until("the limit", prices, |it| !matches!(it, Mark::Working { .. }));
    h.step("34-limit");
    h.presses(".pane.on");
    h.press_says(".pane.on .talk button, .pane.on button", "Go on");
    h.lives(1500.0);
    h.step("35-another-goes-on");
    h.presses(".pane.on");
    h.opens(slow);
    h.says(NEXT);
    h.step("36-for-later");
    h.goes("slow-1");
    h.lives(1500.0);
    h.step("37-one-failed");
    h.press("[id^=\"crew-\"]");
    h.step("37b-which");
    h.key(Key::Escape, NONE);
    h.goes("plan-1");
    h.lives(4000.0);
    h.step("38-seen-from-elsewhere");
    h.opens(pay);
    h.step("38b-a-step-stopped");
    h.presses(".pane.on");
    h.presses(".plan");
    let all: Map<String, Value> =
        serde_json::from_slice(&std::fs::read(h.s.folder().join("plays.json")).unwrap()).unwrap();
    let mut all = all;
    all.insert(STEPS[4].into(), json!("edit src/button.ts export const held = true;\nsay The button waits."));
    std::fs::write(h.s.folder().join("plays.json"), Value::Object(all).to_string()).unwrap();
    h.press_says("button", "Again");
    h.step("39-again");
    h.goes("slow-2");
    h.lives(5000.0);

    h.time_goes(25);
    h.key(Key::Char('t'), CTRL);
    h.step("40-after-a-coffee");
    h.opens(slow);
    h.step("41-what-the-helpers-found");
    h.opens(pay);
    h.step("42-what-came-of-the-plan");
    h.presses(".pane.on");
    h.press_says(".pane.on button", "Ran the tests");
    h.step("43-what-it-did");
    h.press_says(".pane.on button", "+1in 1 file");
    h.step("44-the-lines");
    h.press(".proof-file");
    h.step("45-take-back");
    h.presses("body");
    h.press_says("button", "Commit");
    h.lives(2500.0);
    h.presses("body");
    h.step("46-committed");
    h.opens(pay);
    h.says(WHY);
    h.lives(1500.0);
    h.step("47-why");
    h.key(Key::Char('e'), CTRL);
    h.step("48-first-away");
    h.opens(prices);
    h.step("49-second");
    h.key(Key::Char('e'), CTRL);
    h.step("49b-second-away");
    h.opens(slow);
    h.key(Key::Char('e'), CTRL);
    h.step("50-third-away");
    h.key(Key::Char('k'), CTRL);
    h.s.types("twice");
    h.step("51-find-it-again");
    crate::nova::WALL.set(None);
    for line in h.s.log().lines().filter(|it| it.starts_with("say ")) {
        eprintln!("TOLD {line}");
    }
}

#[test]
#[ignore = "pictures"]
fn pictures_of_a_morning_with_agents() {
    hour(1440.0, 900.0);
}

#[test]
#[ignore = "pictures"]
fn pictures_of_a_morning_with_agents_in_a_small_window() {
    hour(860.0, 700.0);
}

/// Somebody is asked whether a command may run, and answers with the hands on the keys: each way in a session of its own.
#[test]
#[ignore = "pictures"]
fn pictures_of_a_yes_that_is_typed() {
    for (n, words) in ["", "1", "yes", "allow", "ok, do it"].into_iter().enumerate() {
        let s = crate::six::with("claude");
        plays(s.folder());
        let mut h = Hour { s, wide: 9.0, does: 0, ahead: 0 };
        h.s.window.nova.act(|d| _ = d.set("frame", "black"));
        h.s.asks_first();
        h.says(REFUND);
        let of = h.here();
        h.until("it asks", of, |it| *it == Mark::Asks);
        h.s.types(words);
        h.step(&format!("{n}-typed"));
        h.key(Key::Enter, NONE);
        h.lives(1200.0);
        h.step(&format!("{n}-enter"));
        eprintln!("SAID {words:?}: {:?} {:?}", h.mark(of), h.s.each(".bubble, .answer"));
    }
}

/// A plan whose fourth step meets the limit of the agent, and beside it a session without a plan: both are told to go on then.
#[test]
#[ignore = "pictures"]
fn pictures_of_a_plan_at_its_limit() {
    at_its_limit(10.0, PAY);
}

#[test]
#[ignore = "pictures"]
fn pictures_of_a_session_at_its_limit() {
    at_its_limit(12.0, WORDS);
}

fn at_its_limit(wide: f32, words: &str) {
    let s = crate::six::with("claude");
    plays(s.folder());
    let file = s.folder().join("plays.json");
    let mut all: Map<String, Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    all.insert(STEPS[1].into(), json!("say The test presses twice and is red."));
    all.insert(STEPS[2].into(), json!("say Each cart has one id now."));
    all.insert(STEPS[3].into(), json!("say I look at the card first.\nlimit 12"));
    all.insert(WORDS.into(), json!("say I begin with the breads.\nlimit 12"));
    std::fs::write(&file, Value::Object(all).to_string()).unwrap();
    let mut h = Hour { s, wide, does: 0, ahead: 0 };
    h.s.window.nova.act(|d| _ = d.set("frame", "black"));
    h.says(words);
    let of = h.here();
    if words == PAY {
        h.until("the plan is there", of, is_over);
        h.press_says(".plan-comes button", "Start");
    }
    h.until("the limit", of, |it| *it == Mark::Stopped);
    h.lives(1500.0);
    h.step("the-limit");
    if words == PAY {
        h.press_says("button", "Use the id for the card and the voucher");
        h.step("its-steps");
    }
    h.press_says("button", "Go on at");
    h.lives(1500.0);
    h.step("told-to-go-on");
    h.time_goes(15);
    // The engine looks at what is due twice a minute.
    h.lives(34_000.0);
    h.step("the-plan-is-open");
    eprintln!("UNDER {:?} {:?}", h.mark(of), h.s.each(".bubble, .pl-quiet"));
}

/// Another session of the same agent meets the limit while a plan is at its third step.
#[test]
#[ignore = "pictures"]
fn pictures_of_a_plan_while_another_meets_the_limit() {
    let s = crate::six::with("claude");
    plays(s.folder());
    let mut h = Hour { s, wide: 11.0, does: 0, ahead: 0 };
    h.s.window.nova.act(|d| _ = d.set("frame", "black"));
    h.says(PAY);
    let of = h.here();
    h.until("the plan is there", of, is_over);
    h.press_says(".plan-comes button", "Start");
    h.lives(3000.0);
    h.key(Key::Char('t'), CTRL);
    h.says(WORDS);
    let words = h.here();
    h.until("the limit", words, |it| *it == Mark::Stopped);
    h.goes("plan-1");
    h.lives(3000.0);
    h.opens(of);
    h.press_says("button", STEPS[2]);
    h.step("another-at-its-limit");
    eprintln!("UNDER {:?}", h.s.each(".pl-quiet"));
}
