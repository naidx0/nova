//! What a person sees of each change, for a true before and after: the same data and the same presses, built in the version
//! before and in the newest. So this file asks only for what both have. Where the version before lacks a thing, a test goes
//! to where one would have looked for it, and takes that.
//!
//! It is a part of `pages`, for the browsers beside Nova can be made up nowhere else. In `pages/mod.rs`:
//! `#[cfg(test)] #[path = "../look_tests.rs"] mod look_tests;`
//!
//! `NOVA_PICTURES=<folder>` and `look_tests:: --ignored`. The names are entry, thing, moment, look and width.

#[path = "look_agents_tests.rs"]
mod agents_page;
#[path = "look_icons_tests.rs"]
mod icons;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use nova_brain::{Brain, Came};
use nova_desk::{HERE, Lines, Strip, View};
use nova_model::{
    Body, Decided, Decision, DecisionId, Down, Ended, Host, HostId, Item, ItemId, Job, JobId, JobKind, JobState, Kind,
    Mark, Memory, MemoryId, Ms, PROTOCOL, Pick, Port, Row, Said, Sent, StartId, Thing, ThingId, Who, Work, Workspace,
    WorkspaceId,
};
use nova_pages::{Form, News};
use serde_json::{Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton, ScrollBlock, ScrollPhase};

use super::tests::{page, says};
use crate::control::{self, List};
use crate::nova::WALL;
use crate::talk::proof_tests::{Last, hears_work};
use crate::tests::Screen;
use crate::windows::tests::{all_gone, installed, lies_open, of, window};

pub(super) const LOOKS: [&str; 2] = ["night", "black"];
const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
pub(super) const PLAIN: Modifiers =
    Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };
const MINUTE: Ms = 60_000;

/// One window of one look and size, and what its pictures begin and end with.
struct Look {
    s: Screen,
    entry: &'static str,
    look: &'static str,
    wide: f32,
}

/// The same way in every look and size, each time in a window of its own: a menu that is open closes with another size.
fn each(entry: &'static str, makes: impl Fn() -> Screen, walks: impl Fn(&mut Look)) {
    each_of(&LOOKS, entry, makes, walks);
}

fn each_of(looks: &[&'static str], entry: &'static str, makes: impl Fn() -> Screen, walks: impl Fn(&mut Look)) {
    for look in looks {
        for (wide, high) in SIZES {
            let mut s = makes();
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(600.0);
            let clock = s.folder().join("clock");
            walks(&mut Look { s, entry, look, wide });
            // Its engine reads this file until all rounds are over, and the engines of all share one clock. On Windows its
            // folder stays as well, so the next round would have the clock of this one again and again.
            while clock.exists() {
                _ = std::fs::remove_file(&clock);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
}

impl Look {
    fn shot(&mut self, moment: &str) {
        self.s.run(700.0);
        self.s.still(&format!("{}-{moment}-{}-{}", self.entry, self.look, self.wide));
    }

    /// The first of these that is in sight is pressed. Whether there was one.
    fn press(&mut self, all: &[&str]) -> bool {
        let it = all.iter().find_map(|what| seen(&mut self.s, what));
        if let Some(it) = it {
            self.s.press_with(it, PointerButton::Primary);
            self.s.run(500.0);
        }
        it.is_some()
    }

    /// The first of these in the middle of the page.
    fn to(&mut self, all: &[&str]) {
        let it = all.iter().find_map(|what| self.s.all(what).first().copied()).unwrap_or_else(|| panic!("no {all:?}"));
        self.s.window.ui.scroll_into_view(it, ScrollBlock::Center);
        self.s.run(300.0);
    }

    fn opens(&mut self, list: List) {
        control::open(&mut self.s.window.nova, list);
        self.s.run(700.0);
    }

    /// The pointer lies on the first of these that is in sight, until it says what it is. The kit draws the words beside the
    /// window, so they are laid over it here.
    fn tells(&mut self, all: &[&str]) -> bool {
        self.s.run(400.0);
        let Some(it) = all.iter().find_map(|it| seen(&mut self.s, it)) else { return false };
        self.s.over(it);
        self.s.run(1500.0);
        stencil_kit::TooltipLayer::default().sync(&mut self.s.window.ui);
        true
    }

    fn leaves(&mut self) {
        for it in self.s.all(".tooltip") {
            self.s.window.ui.remove(it);
        }
        self.s.over_nothing();
        self.s.run(500.0);
    }

    /// The list of the sessions. In a narrow window it opens over the talk.
    fn list(&mut self, open: bool) {
        if self.wide < 700.0 {
            if open {
                assert!(self.press(&["#fold"]))
            } else {
                self.escape()
            }
            self.s.run(500.0);
        }
    }

    /// The sessions, where a narrow window shows them only when one asks.
    fn listed(&mut self, moment: &str) {
        if self.wide < 700.0 && self.press(&["#fold"]) {
            self.shot(moment);
            self.escape();
        }
    }

    fn escape(&mut self) {
        self.s.key(Key::Escape, PLAIN);
        self.s.run(400.0);
    }
}

fn seen(s: &mut Screen, what: &str) -> Option<NodeId> {
    s.all(what).into_iter().find(|it| matches!(s.rect(*it), [_, _, w, h] if w > 0.0 && h > 0.0))
}

/// Six agents are here, and the pretended one is not named.
pub fn starts(before: impl FnOnce(&Path)) -> Screen {
    let mut s = Screen::with(|data| {
        agents(data, &six());
        before(data);
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5 && all.iter().all(|it| !it.silent()))
    });
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    s
}

/// What stands in a talk: a question, the answer, and how long it took.
fn talk(of: ThingId, rev: u64, at: Ms, asked: &str, answer: &str) -> Down {
    let said = Said {
        by: Who::Me,
        text: asked.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    let all = [
        Body::Said(said),
        Body::Words { text: answer.into(), done: true },
        Body::Ended(Ended { took: 84_000, ..Ended::default() }),
    ];
    let item = |(body, n)| Item { id: ItemId::new(), thing: of, n, rev, at, run: None, stands: None, body };
    Down::Items { thing: of, rev, items: all.into_iter().zip(1..).map(item).collect(), older: Some(false), anew: true }
}

/// A session with a talk that somebody could have had, and three more in the list. The words are said here and not by the
/// pretended agent: that one is told what to do in its own language, and all of it would stand in the talk.
fn talks(s: &mut Screen) -> ThingId {
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let of = s.window.nova.here().unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(of).works);
    s.run(600.0);
    let now = crate::nova::now();
    WALL.set(Some(now));
    let mut it = s.window.nova.desk.thing(of).unwrap().clone();
    (it.rev, it.name, it.mark) = (it.rev + 1000, "Receipt one cent off".into(), Mark::Seen);
    let more = [
        ("Opening hours for the spring", "The page has the new hours", 25),
        ("Labels for the honey jars", "Twelve labels, ready to print", 130),
        ("Order form on the phone", "The button is large enough now", 1500),
    ];
    let more = more.into_iter().map(|(name, line, ago)| Thing {
        rev: it.rev,
        mark: Mark::Seen,
        line: line.into(),
        ..Thing::new(ThingId::new(), it.workspace, Kind::Thread { pick: None }, name.into(), now - ago * MINUTE)
    });
    let rows = more.collect::<Vec<_>>().into_iter().chain([it.clone()]).map(Row::Thing).collect();
    let answer = "The receipt rounds every line and adds then. The till adds first and rounds once. With three jars at 13.99 \
        that is enough for a cent.\n\n- **One place rounds now.** The till and the receipt both ask it.\n- The receipts of \
        last week are right when you print them anew.\n\nAll 48 tests pass.";
    let asked = "The total on the receipt is one cent less than at the till. Can you find out why?";
    let items = talk(of, it.rev, now - 6 * MINUTE, asked, answer);
    s.window.nova.act(|d| {
        d.hear(HERE, Down::Rows { rev: it.rev, rows, anew: false });
        d.hear(HERE, items);
    });
    s.run(500.0);
    of
}

const LETTERS: [(&str, &str, &str); 5] = [
    (
        "Paula",
        "Photos of the new shelf",
        "Hello,\n\nThe photos of the shelf by the window are done. The light in the third one is the best.\n\nPaula",
    ),
    (
        "Jonas",
        "Paper bags for February",
        "Hello,\n\nWe can deliver 500 bags in the week of 9 February. Is the smaller size still right for you?\n\nJonas",
    ),
    (
        "Lena",
        "Honey until March",
        "Hello,\n\nThere are 40 jars left, and the next ones come in March. Shall I keep all 40 for you?\n\nLena",
    ),
    (
        "Tom",
        "The card reader stops",
        "Hello,\n\nThe card reader stopped twice this morning. After a restart it worked again. Can you have a look at what it wrote down?\n\nTom",
    ),
    (
        "Mira",
        "Which day for the tasting?",
        "Hello,\n\nFor the tasting we could do Thursday or Saturday, both from 4 in the afternoon. Which day suits you?\n\nMira",
    ),
];

/// A mailbox with these, the newest last.
fn letters(data: &Path) {
    let mut it = Brain::open(&data.join("brain.db")).unwrap();
    let now = crate::nova::now();
    it.feed("shop", nova_model::brain::Kind::Mail, "shop@example.com", "").unwrap();
    let all = LETTERS.iter().enumerate().map(|(n, (who, title, text))| Came {
        ext: n.to_string(),
        talk: n.to_string(),
        title: (*title).into(),
        handle: format!("{}@example.com", who.to_lowercase()),
        name: (*who).into(),
        at: now - (LETTERS.len() - n) as Ms * 23 * MINUTE,
        text: (*text).into(),
        important: Some(true),
        ..Came::default()
    });
    it.put("shop", &all.collect::<Vec<_>>(), None, now).unwrap();
}

/// The Inbox, by its key. In the version before that key does nothing, and one presses its place at the top.
fn inbox(it: &mut Look) {
    inbox_of(it, LETTERS.len());
}

fn inbox_of(it: &mut Look, many: usize) {
    it.s.key(Key::Char('i'), CTRL);
    it.s.run(500.0);
    if seen(&mut it.s, ".mail-one").is_none() {
        assert!(it.press(&["#control"]));
    }
    it.s.until("the letters", |s| s.all(".mail-one").len() == many);
}

fn letter(s: &Screen, about: &str) -> NodeId {
    let all = s.all(".mail-one").into_iter();
    all.clone().find(|it| s.window.ui.text_content(*it).contains(about)).unwrap_or_else(|| panic!("no letter {about}"))
}

/// 8: it opens over the box of the session, a letter is read there, given to the session, and it can stay at the side.
#[test]
#[ignore = "pictures to look at"]
fn the_inbox() {
    let makes = || {
        let mut s = starts(letters);
        talks(&mut s);
        s
    };
    each("08-inbox", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        it.shot("0-session");
        inbox(it);
        it.shot("1-opens");
        let one = letter(&it.s, "The card reader");
        it.s.press_with(one, PointerButton::Primary);
        it.s.until("the letter", |s| s.says(".mail-open").contains("stopped twice"));
        it.shot("2-letter");
        // Before there was only a new session that gets it.
        assert!(
            it.press(&[".mail-open [data-does=\"give\"]", ".mail-open [data-does=\"agent\"]"]),
            "{}",
            it.s.says(".mail-open")
        );
        it.shot("3-given");
        it.escape();
        it.s.window.nova.act(|d| d.go(View::Thing(of)));
        it.s.run(500.0);
        inbox(it);
        it.press(&["#inbox-place"]);
        it.shot("4-side");
    });
}

pub(super) fn agents(data: &Path, all: &Value) {
    std::fs::write(data.join("absent"), "").unwrap();
    std::fs::write(data.join("agents.json"), all.to_string()).unwrap();
}

/// OMP, and whose models it has. Without any nobody is signed in.
fn omp(models: &[(&str, &str)]) -> Value {
    let all: Vec<_> = models.iter().map(|(name, label)| json!({"name": name, "label": label})).collect();
    json!([{"name": "omp", "label": "OMP", "version": "19.9.0", "signed_in": !all.is_empty(), "no_model": true, "models": all}])
}

/// 9: what OMP can use, before it uses anything and once it has the first plan.
#[test]
#[ignore = "pictures to look at"]
fn omp_and_its_plans() {
    let out = || {
        let mut s = Screen::with(|data| agents(data, &omp(&[])));
        s.until("the question", |s| !s.all(".minute").is_empty());
        s
    };
    each("09-omp", out, |it| {
        // Its page came first, and one goes back to all of them.
        assert!(it.press(&[".minute-other"]));
        it.shot("1-which-plan");
        assert!(it.press(&["#could-omp"]));
        // Before, that was a terminal, which only says again here what is typed.
        it.s.live(1500.0, |_, _| ());
        it.shot("2-what-it-uses");
    });
    let one = || {
        let mut s = Screen::with(|data| agents(data, &omp(&[("openai-codex/gpt-6.2-sol", "ChatGPT / GPT-6.2 Sol")])));
        s.until("who can answer", |s| s.says(".now-ready") == "OMP is ready");
        // The pretended one of the version before knows no names of models, and the real one said this.
        if s.says(".box").contains("openai-codex/") {
            agents(s.folder(), &omp(&[("GPT-6.2 Sol", "")]));
            s.window.nova.act(|d| d.look_again());
            s.until("its name", |s| !s.says(".box").contains("openai-codex/"));
        }
        s
    };
    each("09-omp", one, |it| {
        it.shot("3-one-plan");
        let menu = it.press(&["#adds-plan"]);
        it.shot("4-add-a-plan");
        if menu {
            it.escape();
        }
        it.opens(List::Connected);
        it.shot("5-connections");
        it.press(&["[id^=\"does-program-\"]"]);
        it.shot("6-connections-menu");
    });
}

/// Who answers here, each with its models.
pub(super) fn six() -> Value {
    let all: [(&str, &str, &[&str]); 6] = [
        ("claude", "Claude Code", &["Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"]),
        ("codex", "Codex", &["GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna"]),
        ("antigravity", "Antigravity", &["Gemini 4 Neon", "Gemini 4 Argon", "Gemini 4 Carbon"]),
        ("grok", "Grok Build", &["Grok 4.7", "Grok 4.7 Fast"]),
        ("omp", "OMP", &["Kimi K3", "Qwen 4 Coder", "GLM 5", "DeepSeek V4", "Mistral Large 4", "Llama 5 Scout"]),
        ("devin", "Devin", &["SWE-2", "SWE-2 Flash"]),
    ];
    let one = |(name, label, models): (&str, &str, &[&str])| {
        let models: Vec<_> =
            models.iter().map(|it| json!({"name": it, "efforts": ["low", "medium", "high", "xhigh"]})).collect();
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models,
            "forks": matches!(name, "claude" | "codex" | "omp"), "accounts": matches!(name, "claude" | "codex")})
    };
    all.map(one).into()
}

/// The six, three of whose models have answered already, and a session in front.
fn models() -> Screen {
    models_of(|_| ())
}

fn models_of(before: impl FnOnce(&Path)) -> Screen {
    let mut s = starts(before);
    let asked = [
        ("Kimi K3", "Labels for the honey jars", "Twelve labels are ready to print."),
        ("GPT-6.2 Sol", "Opening hours for the spring", "The page has the new hours."),
        ("Opus 5.6", "Receipt one cent off", "The receipt rounded twice. It rounds once now."),
    ];
    for (model, name, words) in asked {
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            d.choose_model(thing);
            let at = d.choosing().unwrap().all.iter().position(|it| it.name == model).unwrap();
            d.take_model(at);
            d.close_models();
        });
        s.say(&format!("say {words}"));
        let over = |it: &Thing| matches!(it.mark, Mark::Fresh | Mark::Seen);
        s.until("its answer", |s| s.window.nova.desk.thing(thing).is_some_and(over));
        s.window.nova.act(|d| d.rename(thing, name));
        s.until("its name", |s| s.window.nova.desk.thing(thing).is_some_and(|it| it.name == name));
    }
    s.key(Key::Char('t'), CTRL);
    s.run(500.0);
    s
}

/// 2: the list of who answers.
#[test]
#[ignore = "pictures to look at"]
fn the_list_of_models() {
    each("02-models", models, |it| {
        assert!(it.press(&[".pane.on .model"]));
        it.shot("1-opens");
        it.press(&[".models-part:last-child .models-opens"]);
        it.shot("2-last-agent");
        it.s.types("sol");
        it.shot("3-finds");
        it.escape();
        it.escape();
        // In a session that has a model already, and not the one that was used last.
        let labels = it.s.window.nova.desk.things().find(|it| it.name == "Labels for the honey jars").unwrap().id;
        it.s.window.nova.act(|d| d.go(View::Thing(labels)));
        // Its engine says once more what is in it, in the language of the pretended agent.
        it.s.live(500.0, |_, _| ());
        let (asked, answer) = ("Make labels for the twelve jars of honey.", "Twelve labels are ready to print.");
        let said = talk(labels, 1000, crate::nova::now() - 3 * MINUTE, asked, answer);
        it.s.window.nova.act(|d| d.hear(HERE, said));
        it.s.run(500.0);
        assert!(it.press(&[".pane.on .model"]));
        it.shot("4-in-a-session");
    });
}

/// 2: one of the six is signed out, and one is not on this computer.
#[test]
#[ignore = "pictures to look at"]
fn the_list_of_models_with_two_missing() {
    let missing = |data: &Path| {
        let mut all = six();
        for it in all.as_array_mut().unwrap() {
            match it["name"].as_str() {
                Some("grok") => it["signed_in"] = json!(false),
                Some("devin") => (it["version"], it["models"]) = (Value::Null, json!([])),
                _ => {}
            }
        }
        agents(data, &all);
    };
    each(
        "02-missing",
        move || models_of(missing),
        |it| {
            assert!(it.press(&[".pane.on .model"]));
            it.shot("1-opens");
            // Before there was no such line, and what is missing stood at the end.
            it.to(&[".models-add", ".models-part:last-child"]);
            it.press(&[".models-add"]);
            it.shot("2-end");
        },
    );
}

/// 4: with which model a new session begins, where one takes it and in the settings.
#[test]
#[ignore = "pictures to look at"]
fn the_model_of_new_sessions() {
    each("04-new-sessions", models, |it| {
        assert!(it.press(&[".pane.on .box .model"]));
        let all = it.s.all(".models-all .model-one").into_iter();
        let other = all
            .clone()
            .find(|one| it.s.window.ui.text_content(*one).starts_with("GPT-6.2 Sol"))
            .expect("another model");
        it.s.press_with(other, PointerButton::Primary);
        it.shot("1-another-model");
        it.escape();
        it.opens(List::Agents);
        it.to(&["#default-model", "#begins-with"]);
        it.shot("2-settings");
        assert!(it.press(&["#default-model", "#begins-with"]));
        it.shot("3-settings-menu");
    });
}

/// 6: a site asks who signs in, and Nova has two names for it.
#[test]
#[ignore = "pictures to look at"]
fn filling_in_a_password() {
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        page(&mut s);
        let door = "https://orders.example";
        says(
            &mut s,
            News::Signed { address: format!("{door}/home"), door: Some(door.into()), marks: vec!["sid".into()] },
        );
        says(&mut s, News::Address(format!("{door}/sign-in")));
        says(&mut s, News::Title("Sign in to your orders".into()));
        says(&mut s, News::Loaded { ok: true });
        let names = vec!["shop@example.com".into(), "orders@example.com".into()];
        says(&mut s, News::SignIn(Some(Form { origin: door.into(), names })));
        s
    };
    each("06-password", makes, |it| {
        it.shot("1-strip");
        // Escape without a menu would close the strip.
        let menu = it.press(&[".page-sign [aria-label=More]"]);
        it.shot("2-strip-menu");
        if menu {
            it.escape();
        }
        assert!(it.press(&[".pane.on button[id^=more-][aria-label=More]"]));
        it.shot("3-page-menu");
        it.escape();
        it.opens(List::Connected);
        it.to(&["#fills-on", "#bring-over"]);
        it.shot("4-switch");
    });
}

/// 6: the extension of a password manager that has nothing without its program, before it is added from a file.
#[test]
#[ignore = "pictures to look at"]
fn a_password_manager_that_needs_its_program() {
    let own = tempfile::tempdir().unwrap();
    let words = json!({
        "manifest_version": 3, "name": "KeePassXC-Browser", "version": "1", "host_permissions": ["<all_urls>"],
        "permissions": ["nativeMessaging", "notifications", "cookies"]
    });
    std::fs::write(own.path().join("manifest.json"), words.to_string()).unwrap();
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        page(&mut s);
        super::web(&mut s.window.nova).extensions.there = true;
        s
    };
    each("06-password", makes, |it| {
        it.opens(List::Connected);
        it.to(&["#extension"]);
        assert!(it.press(&["#extension"]));
        it.to(&["#extension-file"]);
        assert!(it.press(&["#extension-file"]));
        let (_, then) = it.s.window.nova.take_dialogs().pop().expect("a window for files");
        then(&mut it.s.window.nova, vec![own.path().into()]);
        it.s.until("it is read", |s| !s.all("[aria-label='Add it, KeePassXC-Browser']").is_empty());
        it.to(&["[aria-label='Add it, KeePassXC-Browser']"]);
        it.shot("5-manager");
    });
}

/// Chrome and Edge are here too. Their programs are not, so they have no sign.
fn with_browsers(s: &mut Screen) {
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
    std::fs::create_dir_all(home.join("programs")).unwrap();
    for it in ["Chrome", "Edge"] {
        std::fs::write(home.join("programs").join(it), "").unwrap();
    }
    super::web(&mut s.window.nova).brings.home = Some(home);
}

const JARS: &str = "How many jars are left in the stock list?";
const BOOKS: &str = "Is the rent for December in the books?";
const SUNDAYS: &str = "We open on Sundays from March on. Make a plan for that.";
const CLOSE: &str = "Is the stock list closed for this year?";
const ORDERS: &str = "Put this month's orders into the stock list.";

/// A session about the shop, and two windows of one program beside Nova.
fn two_windows() -> Screen {
    let hello = "Is the order form ready for the spring?";
    let borrow = |window| format!("call borrow {}", json!({"window": window, "why": "The numbers are only there."}));
    let does = [
        (hello, "say It is. All nine fields work on a phone, too.".to_owned()),
        (JARS, borrow("Stock list") + "\nsay There are 412 jars left."),
        (ORDERS, borrow("Order form") + "\nwait"),
        (BOOKS, borrow("Excel") + "\nsay Yes, the rent is paid."),
        (
            SUNDAYS,
            format!(
                "call plan {}\nsay Here is how I would do it.",
                json!({
                    "title": "Open the shop on Sundays too",
                    "why": "The hours stand in three places now, and the form takes no order for a Sunday.",
                    "steps": [
                        {"words": "Keep the hours in one file that all pages read"},
                        {"words": "Show Sunday on the page with the hours"},
                        {"words": "Let the order form take a Sunday"},
                        {"words": "Run the tests and try it on a phone"},
                    ],
                })
            ),
        ),
        (CLOSE, "call read {\"what\":\"Stock list\"}\nwait".to_owned()),
    ];
    let does: serde_json::Map<_, _> = does.into_iter().map(|(said, does)| (said.into(), json!(does))).collect();
    let mut s = Screen::with(|data| std::fs::write(data.join("plays.json"), Value::Object(does).to_string()).unwrap());
    s.say(hello);
    s.until("an answer", |s| s.says(".answer").contains("nine fields"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    lies_open(&mut s, vec![window(1, "Order form", None), window(3, "Stock list", None)]);
    s
}

/// 148: before a plan starts one says something about a single step of it.
#[test]
#[ignore = "pictures to look at"]
fn a_plan_is_offered_and_one_step_is_talked_about() {
    each("148-plan", two_windows, |it| {
        it.s.say(SUNDAYS);
        it.s.until("the plan", |s| !s.all(".plan-comes").is_empty() && s.window.nova.desk.running().is_empty());
        it.s.run(600.0);
        it.shot("1-offer");
        assert!(it.press(&[".plan-names li:nth-child(2) button"]));
        it.s.types("The time has to stand there in both languages");
        it.s.run(300.0);
        it.shot("2-one-step");
    });
}

/// 101: a program is lent, used and taken back.
#[test]
#[ignore = "pictures to look at"]
fn a_program_is_lent_and_taken_back() {
    let makes = || {
        let mut s = two_windows();
        let mut all = vec![window(1, "Order form", None), window(3, "Stock list", None)];
        all.iter_mut().for_each(|it| it.program = "Excel".into());
        lies_open(&mut s, all);
        s
    };
    each("101-program", makes, |it| {
        it.s.say(JARS);
        it.s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
        it.shot("1-question");
        assert!(it.press(&[".question .pill:nth-child(2)"]));
        it.s.until("it has it", |s| s.text().contains("412 jars left"));
        it.s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
        it.s.run(1100.0);
        // The machine that draws this shows no other programs, and that is no part of it.
        it.press(&[".lacks button:last-child"]);
        it.s.over_nothing();
        it.shot("2-lent");
        if it.press(&[".lent-pill button"]) {
            all_gone(&mut it.s);
            it.s.over_nothing();
            it.s.run(1100.0);
            it.shot("3-taken-back");
        }
    });
}

/// 35: an agent needs two windows of one program.
#[test]
#[ignore = "pictures to look at"]
fn two_windows_of_one_program() {
    each("35-program", two_windows, |it| {
        it.s.say(JARS);
        it.s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
        it.shot("1-question");
        // The version before has no word for the whole program.
        let whole = it.s.says(".question .pill").contains("session");
        assert!(it.press(&[if whole { ".question .pill:nth-child(2)" } else { ".question .pill" }]));
        it.s.until("it has it", |s| s.text().contains("412 jars left"));
        it.s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
        it.shot("2-lent");
        it.s.run(1100.0);
        it.s.say(ORDERS);
        it.s.until("it has it or asks", |s| {
            !s.all(".question .pill").is_empty() || s.text().contains("\"Order form\" of Shop")
        });
        it.shot("3-another");
    });
}

/// 35, second step: a program that is lent whole opens a window of its own while the agent works in it.
#[test]
#[ignore = "pictures to look at"]
fn a_window_that_a_lent_program_opens() {
    each("35-opens", two_windows, |it| {
        it.s.say(JARS);
        it.s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
        assert!(it.press(&[".question .pill:nth-child(2)"]));
        it.s.until("it has it", |s| s.text().contains("412 jars left"));
        it.s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
        lies_open(&mut it.s, vec![window(3, "Stock list", None), window(4, "Save changes?", None)]);
        it.s.run(1100.0);
        it.s.say(CLOSE);
        it.s.until("it worked there", |s| s.log().contains("tool read"));
        it.shot("1-opened");
    });
}

/// 35, third step: an agent needs a program that is not open.
#[test]
#[ignore = "pictures to look at"]
fn a_program_that_opens_after_the_question() {
    let made = || {
        let mut s = two_windows();
        installed(&mut s, "Excel", true);
        s
    };
    each("35-start", made, |it| {
        it.s.say(BOOKS);
        it.s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
        it.s.run(600.0);
        it.shot("1-question");
        assert!(it.press(&[".question .pill:nth-child(2)"]));
        it.s.run(300.0);
        it.shot("2-opens");
        lies_open(&mut it.s, vec![of(22, "Book of 2026", "Excel", 30)]);
        it.s.until("it has it", |s| s.text().contains("Nova can use this window") || s.text().contains("rent is paid"));
        it.s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
        it.shot("3-lent");
    });
}

/// 7: somebody is new here, with two other browsers.
#[test]
#[ignore = "pictures to look at"]
fn setting_up_this_computer() {
    let makes = || {
        let mut s = starts(|_| ());
        with_browsers(&mut s);
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s
    };
    each("07-set-up", makes, |it| {
        it.shot("1-new-tab");
        // Nova 0.0.10 offered it here. Since then a new tab stays empty, and the gear leads to the page that has it.
        assert!(it.press(&["#bring-first", "#settings"]));
        it.shot("2-new-tab-menu");
        it.escape();
        it.opens(List::Connected);
        it.shot("3-connections");
        it.to(&["#setup-here", "#bring-over"]);
        assert!(it.press(&["#setup-here", "#bring-over"]));
        it.shot("4-connections-menu");
    });
}

/// 86: what one press on the gear shows to who has nothing yet, and to who has an agent and their bookmarks.
#[test]
#[ignore = "pictures to look at"]
fn the_settings_of_who_sets_up_nova() {
    let new = || {
        let mut s = Screen::with(|data| {
            let all = six();
            let bare = all.as_array().unwrap().iter().map(|it| json!({"name": it["name"], "label": it["label"]}));
            agents(data, &bare.collect());
        });
        with_browsers(&mut s);
        s.until("the question", |s| !s.all(".minute-plan").is_empty());
        s
    };
    let half = || {
        let mut s = starts(|_| ());
        // They came over once.
        super::web(&mut s.window.nova).brings = super::brings::Brings::read(&[("brought-over".into(), b"1".to_vec())]);
        with_browsers(&mut s);
        for (address, title) in [("https://news.example/", "News"), ("https://recipes.example/", "Recipes")] {
            _ = super::web(&mut s.window.nova).known.marks(address, title, true);
        }
        s
    };
    let opens = |it: &mut Look, moment: &str| {
        // Nova looks at the disk two seconds after it began.
        it.s.run(3000.0);
        assert!(it.press(&["#settings"]));
        it.s.run(1500.0);
        it.shot(moment);
    };
    each("86-set-up", new, |it| opens(it, "1-new"));
    each("86-set-up", half, |it| opens(it, "2-half"));
}

pub(super) fn skill(base: &Path, name: &str, about: &str) {
    std::fs::create_dir_all(base.join(name)).unwrap();
    std::fs::write(
        base.join(name).join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {about}\n---\n{about}\n"),
    )
    .unwrap();
}

/// Two skills of the person, two of a project, of which git has one, and one that came with a plugin.
fn skills() -> Screen {
    const OWN: &str = ".agents/skills";
    let mut s = starts(|data| {
        skill(&data.join(OWN), "letters", "Answer a customer in a few friendly words.");
        skill(&data.join(OWN), "notes", "Keep what was decided in one list.");
        let shop = data.join("shop");
        skill(&shop.join(OWN), "labels", "Print labels for the jars, twelve on a page.");
        skill(&shop.join(OWN), "prices", "Change a price in the till and on the page.");
        let bundle = data.join("tea-time");
        skill(&bundle.join("skills"), "tasting", "Plan a tasting and write who comes.");
        std::fs::create_dir_all(bundle.join(".claude-plugin")).unwrap();
        std::fs::write(bundle.join(".claude-plugin/plugin.json"), json!({"name": "tea-time"}).to_string()).unwrap();
        for args in [&["init", "-q"][..], &["add", ".agents/skills/prices"]] {
            assert!(Command::new("git").args(args).current_dir(&shop).status().unwrap().success());
        }
    });
    let folder = |name: &str| s.folder().join(name).to_string_lossy().into_owned();
    let (shop, bundle) = (folder("shop"), folder("tea-time"));
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(shop)));
    control::open(&mut s.window.nova, List::Connected);
    s.until("the four", |s| s.all(".skill").len() == 4);
    s.every();
    s.press("#connect");
    s.types(&bundle);
    s.until("what it is", |s| s.says("#connect-go").contains("plugin"));
    s.press("#connect-go");
    s.until("the plugin", |s| !s.all("#plugin-add").is_empty());
    s.press("#plugin-add");
    s.until("its skill", |s| s.all(".skill").len() == 5);
    s
}

fn opens_skill(it: &mut Look, name: &str) {
    let row = it.s.all(".skill").into_iter().find(|row| it.s.window.ui.text_content(*row).starts_with(name));
    let entry = it.s.part(row.expect("its row"), ".entry");
    it.s.press_with(entry, PointerButton::Primary);
    it.s.run(500.0);
    it.to(&[".skill.open"]);
}

/// 12: a skill is taken away and brought back. Before, its row could only be opened.
#[test]
#[ignore = "pictures to look at"]
fn a_skill_that_goes_and_comes_back() {
    const REMOVE: &str = ".skill.open [data-does=\"remove\"]";
    let opens = opens_skill;
    each("12-skill", skills, |it| {
        it.to(&[".skill"]);
        it.s.over_nothing();
        it.shot("1-list");
        opens(it, "tasting");
        it.shot("2-of-a-plugin");
        opens(it, "prices");
        it.shot("3-in-git");
        opens(it, "letters");
        if let Some(button) = seen(&mut it.s, REMOVE) {
            it.s.over(button);
        }
        it.shot("4-its-press");
        let goes = it.press(&[REMOVE]);
        if goes {
            it.s.until("it is gone", |s| s.says(".need-chose") == "Removed");
        }
        it.s.over_nothing();
        it.shot("5-removed");
        if goes {
            assert!(it.press(&[".need-undo"]));
            it.s.until("it is back", |s| s.all(".need-just").is_empty() && s.all(".skill").len() == 5);
        }
        it.s.over_nothing();
        it.shot("6-back");
        // Another day: it went, and the page was left since.
        if goes {
            opens(it, "letters");
            it.press(&[REMOVE]);
            it.s.until("it is gone", |s| s.says(".need-chose") == "Removed");
        }
        it.opens(List::Appearance);
        it.opens(List::Connected);
        if goes {
            it.s.until("where it is found", |s| !s.all("#skills-gone").is_empty());
            it.to(&["#skills-gone"]);
            it.press(&["#skills-gone"]);
        } else {
            it.to(&[".skill"]);
        }
        it.s.over_nothing();
        it.shot("7-days-later");
    });
}

/// 12: the same skill lies on two computers. It goes from the other one, and then that one is away. Before, there were two
/// rows of one name, and what was on a computer that is away was not there.
#[test]
#[ignore = "pictures to look at"]
fn a_skill_on_two_computers() {
    use crate::devices::tests::{joined, screen};
    let desks = std::cell::RefCell::new(vec![]);
    let makes = || {
        let book = iroh::address_lookup::memory::MemoryLookup::new();
        let mut a = screen("Desk", &book);
        a.until("it is here", |s| s.window.nova.desk.nova().is_some());
        let begins = |s: &mut Screen, name: &str| {
            skill(&s.folder().join(".agents/skills"), "letters", "Answer a customer in a few friendly words.");
            let work = s.folder().join(name);
            skill(&work.join(".agents/skills"), &format!("{name}-hours"), "Write what is new about the hours.");
            s.window.nova.act(|d| d.make_project(0, name, Some(work.to_string_lossy().into_owned())));
            s.until("its project", |s| s.window.nova.desk.projects().iter().any(|it| it.name == name));
        };
        begins(&mut a, "till");
        let (mut b, road) = joined(&mut a, &book);
        // The newest asks whether the other one may use this computer, too.
        b.run(1_000.0);
        if !b.all("#yes-no").is_empty() {
            b.press("#yes-no");
            b.run(500.0);
        }
        begins(&mut b, "shop");
        control::open(&mut b.window.nova, List::Connected);
        // In the newest they stand behind one line.
        b.until("the skills", |s| !s.all(".skill, #skills-show").is_empty());
        if !b.all("#skills-show").is_empty() {
            b.press("#skills-show");
        }
        b.until("the skills of both", |s| {
            let all = s.each(".skill");
            ["letters", "shop-hours", "till-hours"].iter().all(|it| all.iter().any(|row| row.starts_with(it)))
        });
        desks.borrow_mut().push((a, road));
        b
    };
    each("12-skill", makes, |it| {
        opens_skill(it, "letters");
        let there = |s: &Screen| {
            let line =
                s.all(".skill.open .skill-on").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Desk"));
            line.and_then(|it| s.window.ui.query_all_in(it, "[data-does=\"remove\"]").unwrap().first().copied())
        };
        it.s.run(500.0);
        if let Some(button) = there(&it.s) {
            it.s.over(button);
        }
        it.shot("8-on-two-open");
        if let Some(button) = there(&it.s) {
            it.s.press_with(button, PointerButton::Primary);
            it.s.until("it is gone there", |s| s.says(".skill.open .need-chose") == "Removed");
        }
        it.s.over_nothing();
        it.shot("8-on-two-removed");
        if it.press(&[".need-undo"]) {
            it.s.until("it is back", |s| there(s).is_some());
        }
        let road = desks.borrow().last().unwrap().1.clone();
        it.s.window.nova.act(|d| d.hear(&road, Down::Bye { words: nova_model::AWAY.into() }));
        it.s.over_nothing();
        it.shot("8-on-two-away");
    });
}

/// 8: the signs and their boxes where things of many kinds stand together.

/// 8: the signs where things of many kinds stand together.
#[test]
#[ignore = "pictures to look at"]
fn the_signs_where_they_stand() {
    each(
        "08-signs",
        || starts(letters),
        |it| {
            let id = it.s.window.nova.here().unwrap();
            assert!(it.press(&[&format!("#plus-{id}")]));
            it.shot("1-plus");
            it.escape();
            it.opens(List::Connected);
            it.shot("2-connections");
            it.to(&[".plug-row:last-child"]);
            it.shot("3-connections-on");
            it.escape();
            it.opens(List::Appearance);
            it.shot("4-settings");
            it.to(&["#show-work"]);
            it.shot("5-settings-end");
            it.escape();
            inbox(it);
            it.shot("6-inbox");
        },
    );
}

/// 8: a skill in the list, and open.
#[test]
#[ignore = "pictures to look at"]
fn a_skill_that_is_open() {
    let makes = || {
        let mut s = Screen::with(|data| {
            let at = data.join(".agents/skills/notes");
            std::fs::create_dir_all(&at).unwrap();
            let says = "---\nname: notes\ndescription: Take notes in one list.\n---\nOnly the agent needs this.\n";
            std::fs::write(at.join("SKILL.md"), says).unwrap();
        });
        let work = s.folder().join("shop");
        std::fs::create_dir_all(&work).unwrap();
        s.window.nova.act(|d| d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned())));
        s
    };
    each("08-skill", makes, |it| {
        it.opens(List::Connected);
        it.s.until("the skill", |s| s.all(".skill .entry").len() == 1);
        assert!(it.press(&[".skill .entry"]));
        it.s.over_nothing();
        it.shot("open");
    });
}

/// 13: two sessions on another computer, one at work. Then it goes.
#[test]
#[ignore = "pictures to look at"]
fn a_computer_that_is_away() {
    const ROAD: &str = "ssh:studio";
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        let (now, space) = (crate::nova::now(), WorkspaceId::new());
        let new = |name: &str, mark, line: &str| Thing {
            mark,
            line: line.into(),
            ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - 40 * MINUTE)
        };
        let works = new("Prices for the summer", Mark::Working { work: Work::Run }, "Running npm test");
        let rests = new("Letter to all customers", Mark::Seen, "The letter is ready to send");
        let one = works.id;
        let rows =
            vec![Row::Workspace(Workspace::new(space, "Shop".into(), None, now)), Row::Thing(works), Row::Thing(rests)];
        let host = Host {
            id: HostId::new(),
            name: "Mac Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        s.window.nova.act(|d| {
            d.link(ROAD);
            d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            d.hear(ROAD, Down::Rows { rev: 9, rows, anew: true });
            d.go(View::Thing(one));
        });
        s.run(200.0);
        s.window.nova.act(|d| {
            let asked = "Put the prices for the summer into the page.";
            let answer = "All 34 prices are in the page. I run the tests once more, then it can go out.";
            d.hear(ROAD, talk(one, 9, now - 7 * MINUTE, asked, answer));
            d.time(now - 5 * MINUTE - 20_000);
            d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() });
            d.time(now);
            d.show_lines(Lines::Two);
        });
        s
    };
    each("13-away", makes, |it| {
        it.shot("1-session");
        // Under the pointer: in the talk, and on its line in the list, small and with all three lines.
        assert!(it.tells(&[".talk-relay b", ".talk-gone .gone", ".talk-gone"]));
        it.shot("4-under-the-pointer");
        it.leaves();
        for (lines, moment) in [(Lines::One, "5-small-line"), (Lines::Three, "6-large-line")] {
            it.s.window.nova.act(|d| d.show_lines(lines));
            it.list(true);
            let line = it.s.window.nova.desk.things().find(|it| it.name == "Letter to all customers").unwrap().id;
            assert!(it.tells(&[&format!("#side-{line}")]));
            it.shot(moment);
            it.leaves();
            it.list(false);
        }
        it.s.window.nova.act(|d| d.show_lines(Lines::Two));
        it.s.press("#new-tab");
        it.shot("2-new-tab");
        it.opens(List::Connected);
        it.shot("3-connections");
    });
}

const HONEY: &str = "Add the new honey to the order form.";
const JAR: &str = "And put a photo of the jar beside it.";

/// What the agents do when a person says this, from now on.
fn plays(data: &Path, all: &[(&str, &str)]) {
    let all: serde_json::Map<_, _> = all.iter().map(|(said, does)| ((*said).into(), json!(does))).collect();
    std::fs::write(data.join("plays.json"), Value::Object(all).to_string()).unwrap();
}

/// The clock of the engine and that of the window stand so far ahead, as after an evening away.
fn ahead(s: &Screen, by: Ms) {
    WALL.set(None);
    let now = crate::nova::now();
    std::fs::write(s.folder().join("clock"), by.to_string()).unwrap();
    WALL.set((by > 0).then_some(now + by));
}

/// So long after its beginning whoever waits has looked, which is every five seconds. The clock of the window stands still
/// meanwhile, so it is set once more.
fn later(s: &mut Screen, by: Ms) {
    ahead(s, by);
    s.live(8_000.0, |_, _| ());
    ahead(s, by);
    s.run(300.0);
}

/// Three sessions that are done, and the last one in front.
fn shop() -> Screen {
    shop_with(|_| ())
}

fn shop_with(before: impl FnOnce(&Path)) -> Screen {
    let all = [
        ("Opening hours for the spring", "Put the new hours into the page.", "The page has the new hours."),
        ("Labels for the honey jars", "Make labels for the jars.", "Twelve labels are ready to print."),
        ("Order form", "Is the order form ready for the spring?", "It is. All nine fields work on a phone, too."),
    ];
    let plain = |(_, said, answer): (&'static str, &'static str, &str)| (said, format!("say {answer}"));
    let does = all.map(plain);
    let mut s = starts(|data| {
        std::fs::write(data.join("clock"), "0").unwrap();
        before(data);
        plays(data, &does.each_ref().map(|(said, does)| (*said, does.as_str())));
    });
    ahead(&s, 0);
    for (name, said, _) in all {
        s.key(Key::Char('t'), CTRL);
        s.run(300.0);
        s.say(said);
        s.until("its answer", |s| {
            let here = s.window.nova.here().and_then(|it| s.window.nova.desk.thing(it));
            here.is_some_and(|it| matches!(it.mark, Mark::Fresh | Mark::Seen))
        });
        let thing = s.window.nova.here().unwrap();
        let at = s.window.nova.desk.thing(thing).unwrap().touched;
        assert!((at - crate::nova::now()).abs() < MINUTE, "its engine has the clock of another round");
        s.window.nova.act(|d| d.rename(thing, name));
        s.until("its name", |s| s.window.nova.desk.thing(thing).is_some_and(|it| it.name == name));
    }
    s
}

/// 117: something goes into the work and something waits for its end, and what the "+" offers for that.
#[test]
#[ignore = "pictures to look at"]
fn what_one_writes_while_an_agent_works() {
    const LETTER: &str = "Write to the oven maker about the new door.";
    each("117", shop, |it| {
        it.s.key(Key::Char('t'), CTRL);
        it.s.run(300.0);
        plays(
            it.s.folder(),
            &[(LETTER, "between\nsay I have the last two letters to them and begin with the offer.\nhold")],
        );
        it.s.say(LETTER);
        it.s.until("it works", |s| s.says(".answer").contains("the offer"));
        it.s.say("Ask for the price with the old door taken away");
        it.s.until("its agent has it", |s| s.text().contains("Sent"));
        let of = it.s.window.nova.here().unwrap();
        it.s.window.nova.act(|d| {
            d.typed(of, "Then put the offer into the folder of the bakery");
            d.send(of, Some(nova_model::How::Next));
        });
        it.s.until("both", |s| s.all(".waits-says").len() == 2);
        it.shot("1-sent-and-queued");
        it.s.window.nova.act(|d| d.typed(of, "And tell me when they open"));
        let plus = format!("#plus-{of}");
        if it.press(&[&plus]) {
            it.shot("2-plus");
            it.escape();
        }
    });
    // OpenCode hears nothing until it is done.
    let one = || {
        shop_with(|data| {
            let mut all = six();
            let last = all.as_array_mut().unwrap().last_mut().unwrap();
            (last["name"], last["label"]) = (json!("opencode"), json!("OpenCode"));
            last["models"] = json!([{"name": "GLM 5", "efforts": ["low", "medium", "high"]}]);
            last["can"]["steer"] = json!(false);
            agents(data, &all);
        })
    };
    each("117-cannot", one, |it| {
        it.s.window.nova.act(|d| d.begin_with(0, "opencode"));
        it.s.key(Key::Char('t'), CTRL);
        it.s.run(300.0);
        plays(it.s.folder(), &[(LETTER, "say I have the last two letters to them and begin with the offer.\nhold")]);
        it.s.say(LETTER);
        it.s.until("it works", |s| s.says(".answer").contains("the offer"));
        it.s.say("Ask for the price with the old door taken away");
        it.s.until("it waits", |s| s.all(".waits-says").len() == 1);
        let of = it.s.window.nova.here().unwrap();
        it.s.window.nova.act(|d| d.typed(of, "And tell me when they open"));
        it.shot("3-waits");
    });
}

/// The person has two accounts at the one that answers here.
fn with_two_accounts() -> Screen {
    let mut s = shop_with(|data| std::fs::create_dir(data.join("accounts")).unwrap());
    let new = || nova_model::DoAccount::New { agent: "claude".into(), account: "2".into() };
    s.window.nova.act(|d| d.do_account(0, new()));
    let home = s.folder().join("accounts/claude-2");
    s.until("its folder", |_| home.exists());
    std::fs::write(home.join("in"), "").unwrap();
    s.window.nova.act(|d| d.do_account(0, new()));
    s.until("signed in", |s| {
        let all = s.window.nova.desk.accounts(0, "claude").and_then(|it| it.get("2"));
        all.is_some_and(|it| it.signed_in == Some(true))
    });
    s
}

/// 24: a message meets the limit of the plan, one more is written, and then the limit is over. The agent refuses as a real
/// one does, until its plan is open again.
#[test]
#[ignore = "pictures to look at"]
fn a_plan_at_its_limit() {
    at_its_limit("24-limit", shop);
}

/// 24: the same for somebody with two accounts, and the way from one to the other.
#[test]
#[ignore = "pictures to look at"]
fn a_plan_at_its_limit_with_two_accounts() {
    at_its_limit("24-limit-accounts", with_two_accounts);
}

fn at_its_limit(entry: &'static str, makes: fn() -> Screen) {
    each(entry, makes, |it| {
        plays(it.s.folder(), &[(HONEY, "limit 90"), (JAR, "limit 89")]);
        it.s.say(HONEY);
        let of = it.s.window.nova.here().unwrap();
        let at_limit = |s: &Screen| s.window.nova.desk.thing(of).is_some_and(|it| it.limit.is_some());
        it.s.until("at its limit", at_limit);
        it.shot("1-refused");
        it.listed("1-refused-list");
        it.s.say(JAR);
        // The version before sends it into the same limit once more.
        it.s.live(1500.0, |_, _| ());
        it.s.until("at its limit", at_limit);
        it.shot("2-one-more");
        if it.press(&["[id^=\"other-account-\"]"]) {
            it.shot("2-one-more-switch");
            it.escape();
        }
        // Its maker opens late, and refuses once more.
        plays(it.s.folder(), &[(HONEY, "limit 0"), (JAR, "limit 0")]);
        later(&mut it.s, 91 * MINUTE);
        it.shot("3-late");
        plays(
            it.s.folder(),
            &[
                (HONEY, "say The new honey is in the form, between the lemon and the lavender."),
                (JAR, "say The photo of the jar stands beside it, small enough for a phone."),
            ],
        );
        later(&mut it.s, 93 * MINUTE);
        it.shot("3-over");
        it.listed("3-over-list");
    });
}

/// 24: it was to be open for three hours and refuses still, so the person decides.
#[test]
#[ignore = "pictures to look at"]
fn a_plan_that_does_not_open() {
    each("24-limit-closed", shop, |it| {
        plays(it.s.folder(), &[(HONEY, "limit 5"), (JAR, "limit 4")]);
        it.s.say(HONEY);
        let of = it.s.window.nova.here().unwrap();
        let at_limit = |s: &Screen| s.window.nova.desk.thing(of).is_some_and(|it| it.limit.is_some());
        it.s.until("at its limit", at_limit);
        it.s.say(JAR);
        it.s.live(1500.0, |_, _| ());
        plays(it.s.folder(), &[(HONEY, "limit 0"), (JAR, "limit 0")]);
        for minutes in [6, 6 + 3 * 60] {
            later(&mut it.s, minutes * MINUTE);
        }
        it.shot("1-given-up");
        it.listed("1-given-up-list");
    });
}

/// 24: a program that has the message and says nothing, after twelve seconds.
#[test]
#[ignore = "pictures to look at"]
fn an_agent_that_does_not_answer() {
    each("24-silent", shop, |it| {
        plays(it.s.folder(), &[(HONEY, "hush")]);
        it.s.say(HONEY);
        it.s.live(12_000.0, |_, _| ());
        it.shot("1-twelve-seconds");
        it.listed("1-twelve-seconds-list");
    });
}

/// What this version does not know of a row it leaves out.
fn with<T: serde::Serialize + serde::de::DeserializeOwned>(it: T, more: Value) -> T {
    let mut all = serde_json::to_value(it).unwrap();
    all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(all).unwrap()
}

/// 25: a helper on another computer has four of six prices when it is stopped and that computer goes away. Then one wants a
/// window that is only there.
#[test]
#[ignore = "pictures to look at"]
fn a_helper_that_goes_on_elsewhere() {
    const SHOPS: [&str; 6] = ["Ambach", "Birkenau", "Dorfplatz", "Eichhof", "Feldberg", "Gartenweg"];
    let list = |done: usize| {
        let step = |(at, it): (usize, &&str)| json!({"text": it, "state": if at < done { "done" } else { "todo" }});
        json!({"plan": {"phases": [{"name": "", "steps": SHOPS.iter().enumerate().map(step).collect::<Vec<_>>()}]}})
    };
    let desk = || Host {
        id: HostId(uuid::Uuid::from_u128(25)),
        name: "Desk".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        s
    };
    let hears = |s: &mut Screen, all: Vec<Down>| {
        s.window.nova.act(|d| all.into_iter().for_each(|it| d.hear(HERE, it)));
        s.run(300.0);
    };
    let rows =
        |rev, rows: Vec<Thing>| Down::Rows { rev, rows: rows.into_iter().map(Row::Thing).collect(), anew: false };
    // The engine says that it knows nothing of this one, and that may come after what is made up here. So it is heard again
    // until it stays.
    let goes = |s: &mut Screen, to: ThingId, items: Down, says: &str| {
        s.window.nova.act(|d| d.go(View::Thing(to)));
        for _ in 0..40 {
            hears(s, vec![items.clone()]);
            std::thread::sleep(std::time::Duration::from_millis(250));
            s.run(100.0);
            if s.says(".answer").contains(says) {
                return;
            }
        }
        panic!("the talk does not stay");
    };
    each("25-goes-on", makes, |it| {
        let boss = it.s.window.nova.here().unwrap();
        let own = it.s.window.nova.desk.thing(boss).unwrap().clone();
        let (now, rev) = (crate::nova::now(), own.rev + 1_000);
        let helper = |name: &str, mark, line: &str, more: Value| {
            let kind = Kind::Thread { pick: None };
            let new = Thing::new(ThingId::new(), own.workspace, kind, name.into(), now - 9 * MINUTE);
            with(Thing { rev, mark, line: line.into(), from: Some(boss), ..new }, more)
        };
        let on = |away: Option<Ms>| json!({"on": {"host": desk(), "away": away}});
        let of = |done: u32, next: &str| json!({"done": done, "of": 6, "next": next});

        // It works there.
        let works = Mark::Working { work: Work::Run };
        let old = helper("Honey at six shops", works, "Reading the page of Feldberg", on(None));
        let old = with(old, json!({"relay": of(4, SHOPS[4])}));
        let asked = "What does a jar of honey cost at each of the six shops in the list?";
        let answer = "Ambach takes 13.99, Birkenau 12.50, Dorfplatz 14.20 and Eichhof 13.40.";
        let mut items = talk(old.id, rev, now - 8 * MINUTE, asked, answer);
        if let Down::Items { items, .. } = &mut items {
            items.pop();
            let body = serde_json::from_value(list(4)).unwrap();
            items.push(Item { id: ItemId::new(), n: 3, body, ..items[1].clone() });
        }
        hears(&mut it.s, vec![rows(rev, vec![old.clone()])]);
        goes(&mut it.s, old.id, items, "Eichhof 13.40");
        it.shot("1-works");

        // It is stopped, and its computer goes away.
        let ends = Ended { why: nova_model::Why::Stopped, took: 84_000, ..Ended::default() };
        let end = Item {
            id: ItemId::new(),
            thing: old.id,
            n: 4,
            rev: rev + 1,
            at: now - 6 * MINUTE,
            run: None,
            stands: None,
            body: Body::Ended(ends),
        };
        let stopped = Thing { rev: rev + 1, mark: Mark::Seen, line: nova_model::STOPPED.into(), ..old.clone() };
        let stopped = with(stopped, on(Some(now - 5 * MINUTE)));
        let more = Down::Items { thing: old.id, rev: rev + 1, items: vec![end], older: None, anew: false };
        hears(&mut it.s, vec![rows(rev + 1, vec![stopped.clone()]), more]);
        it.shot("2-away");
        // With one more computer there are two to choose from.
        let host = Host { id: HostId(uuid::Uuid::from_u128(26)), name: "Studio".into(), ..desk() };
        let (start, nova) = (StartId::new(), ThingId::new());
        it.s.window.nova.act(|d| {
            d.link("ssh:studio");
            d.hear("ssh:studio", Down::Welcome { protocol: PROTOCOL, host, start, nova });
            d.hear("ssh:studio", Down::Rows { rev: 1, rows: vec![], anew: true });
        });
        it.s.run(300.0);
        it.press(&[".talk-relay [data-does=\"elsewhere\"]"]);
        it.shot("3-where");
        it.escape();

        // Another one did what was missing, here. A version that has no such press stays as it is.
        let new = helper("Honey at six shops 2", Mark::Fresh, "Feldberg takes 13.10 and Gartenweg 12.95", json!({}));
        let new = with(new, json!({"rev": rev + 2, "relay": {"from": old.id, "done": 6, "of": 6}}));
        let aside = json!({"settled": true, "relay": {"to": new.id, "done": 4, "of": 6, "next": SHOPS[4]}});
        if it.s.all(".talk-relay").len() == 1 {
            let aside = with(Thing { rev: rev + 2, ..stopped }, aside);
            hears(&mut it.s, vec![rows(rev + 2, vec![new, aside])]);
        }
        it.shot("4-after");

        // One wants a window of that computer.
        let asks = helper("Bills of last week", Mark::Asks, "Let this agent use the window \"Invoices\"?", on(None));
        let asks = Thing { rev: rev + 3, ..asks };
        let ask = json!({"ask": {
            "id": uuid::Uuid::from_u128(77),
            "kind": {"choice": {"options": [
                {"label": "Share window", "note": ""},
                {"label": "Not now", "note": ""},
            ], "many": false, "free": false}},
            "text": "Let this agent use the window \"Invoices\"?",
            "why": "The numbers of last week are only in there.",
            "window": "Invoices",
            "state": "open",
        }});
        let mut items = talk(asks.id, rev + 3, now - 2 * MINUTE, "Which bills of last week are still open?", "I look.");
        if let Down::Items { items, .. } = &mut items {
            items.pop();
            let body = serde_json::from_value(ask).unwrap();
            items.push(Item { id: ItemId(uuid::Uuid::from_u128(77)), n: 3, body, ..items[1].clone() });
        }
        hears(&mut it.s, vec![rows(rev + 3, vec![asks.clone()])]);
        goes(&mut it.s, asks.id, items, "I look.");
        it.shot("5-yes");
    });
}

/// What a person who works in six projects can have said or an agent noted in some months. All of it is made up.
pub const KNOWN: [(&str, usize); 55] = [
    ("Answers short, and in the order of what matters most to me", 0),
    ("When the till and the bank do not agree, look at the slips of that day first, and only then at the code", 1),
    ("Never deploy on a Friday after three", 0),
    ("Prices are whole cents everywhere, and rounding happens once, at the end of the receipt", 1),
    ("The word is \u{201c}guest\u{201d}, not \u{201c}customer\u{201d}", 0),
    ("Tests of the harbour map need the tide table from the folder data, else they are red for no fault", 2),
    ("Ask before you add a dependency", 0),
    ("The printer in the shop takes 42 letters in a line", 1),
    ("Dates in letters to guests are written out, like 3 May", 0),
    ("The map is drawn north up, also on the phone", 2),
    ("Commit messages in English, comments too", 0),
    ("Tea comes in tins of 100 grams, and a tin is one piece in the stock", 1),
    ("I read on a phone in the evening, so begin with one sentence that says it all", 0),
    ("The ferry times change on the first Sunday of April and the last one of October", 2),
    ("Show me two versions when it is about how something looks", 0),
    ("Refunds go back the way the money came, cash to cash and card to card", 1),
    ("No exclamation marks in anything a guest reads", 0),
    ("Depths are in metres below the lowest tide", 2),
    ("The old receipts stay as they were printed, even where they were wrong", 1),
    ("When you are not sure, say how sure you are", 0),
    ("The shop opens at nine, so nothing restarts between nine and six", 1),
    ("Write the test before the fix", 0),
    ("Boats longer than 14 metres lie at the outer pier", 2),
    ("My calendar is in Oslo time", 0),
    ("Cards are charged when the tea is packed, not when it is ordered", 1),
    ("Numbers with a space for the thousands", 0),
    ("The lamp at the harbour entrance is red on the left when you come in", 2),
    ("The stock is counted on the last evening of the month", 1),
    ("I would rather have less that works than more that nearly does", 0),
    ("Names of berths begin with the letter of the pier", 2),
    ("The first page loads without a picture above the text", 1),
    ("Pull requests stay under 300 lines", 0),
    ("Wind is shown in metres a second, with gusts behind it in brackets", 2),
    ("The key for the test shop is in the safe, never in the code", 1),
    ("Call me when something costs money", 0),
    ("Guests from last year get their old berth first", 2),
    ("Gift cards never run out", 1),
    ("In a table the numbers stand right", 0),
    ("The queue at the till may never wait for the network", 1),
    ("Say what you left out", 0),
    ("One colour for all that can be pressed, and no other thing has it", 3),
    ("The page has to be readable in the train, with one bar", 3),
    ("Every picture says in words what is on it", 3),
    ("No window that asks for an address", 3),
    ("Train rather than plane, and a seat at the window", 4),
    ("Dinner at seven, and one evening without a plan", 4),
    ("The hotel near the harbour, not the one at the station", 4),
    ("Three sentences, and the last one says how long it steeps", 5),
    ("Never the same region twice in a row", 5),
    ("The picture is taken by daylight, with the tin in it", 5),
    ("The year begins in July", 6),
    ("Net first, tax behind it, both with two places", 6),
    ("What has no receipt gets a note with the date", 6),
    ("Rent is of the shop, power of both", 6),
    ("The adviser gets it as a table, never as a picture", 6),
];
/// What each of them is about: the person, or one of these.
const ABOUT: [Option<&str>; 7] = [
    None,
    Some("/work/shop"),
    Some("/work/Harbour map"),
    Some("/work/New website"),
    Some("/work/Trip to Oslo"),
    Some("/work/Tea of the month"),
    Some("/work/Bookkeeping"),
];
const DAY: Ms = 24 * 60 * MINUTE;

/// Another computer of the person knows all of it, and one more that waits for a yes. Gives how often its sessions were
/// given each, which only a newer Nova asks for, so it is written as it goes over the wire.
pub fn remembers(s: &mut Screen) -> Value {
    const ROAD: &str = "studio";
    let (now, space) = (s.window.nova.desk.now(), WorkspaceId::new());
    let mut shop = Workspace::new(space, "Shop".into(), Some("/work/shop".into()), 1);
    shop.rev = 1;
    let mut rows = vec![Row::Workspace(shop)];
    let names = ["The till", "Receipt one cent off", "Tide table for April", "A page for the tea of the month"];
    let all = names.map(|name| {
        let mut it = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - 40 * DAY);
        (it.rev, it.settled) = (1, true);
        let id = it.id;
        rows.push(Row::Thing(it));
        id
    });
    let mut of = vec![];
    for (n, (text, about)) in KNOWN.iter().enumerate() {
        let ago = if n % 11 == 1 { (n as Ms + 1) * 270 * MINUTE } else { (9 + 3 * n as Ms) * DAY };
        let folder = ABOUT[*about].map(Into::into);
        let mut it = Memory::new(MemoryId::new(), (*text).into(), folder, None, now - ago);
        (it.rev, it.used, it.by) = (1, now - ago / 9, Some(all[(n + 1) % 4]));
        (it.from, it.learned) = if n % 4 == 3 { (None, false) } else { (Some(all[n % 3]), n % 4 != 1) };
        of.push(json!([it.id, (97 * (n + 3) % 41) * 3 / (about + 2)]));
        rows.push(Row::Memory(it));
    }
    let german = "Guests who write in German get their answer in German";
    let mut it =
        Memory::new(MemoryId::new(), german.into(), Some("/work/shop".into()), Some(all[1]), now - 26 * 60 * MINUTE);
    (it.rev, it.came) = (1, nova_model::Came::Outside { what: "a letter of a guest".into(), instead: None });
    rows.push(Row::Memory(it));
    let host = Host {
        id: HostId::new(),
        name: "Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 1, rows, anew: true });
    });
    let ahead = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1_000;
    let today = (now + ahead).div_euclid(DAY);
    let mut days = vec![];
    for (of, folder) in ABOUT.iter().enumerate() {
        for day in 0..28_i64 {
            // Less at the end of a week, and each in its own weeks.
            let work = [5, 6, 4, 7, 5, 1, 0][(day % 7) as usize];
            let wave = ((day as f64 / (3.0 + of as f64) + of as f64).sin() + 1.1) * 3.0;
            let times = (f64::from(work) * wave) as u64 / (of as u64 / 2 + 1);
            days.extend((times > 0).then(|| json!({"folder": folder, "day": today - 27 + day, "times": times})));
        }
    }
    json!({"given": {"of": of, "days": days}})
}

/// The page is there, and that computer says how often it was. A Nova that never asks for it hears nothing.
pub fn counted(s: &mut Screen, given: &Value) {
    control::to(&mut s.window.nova, nova_desk::Where::Memory);
    s.until("what it knows", |s| !s.all("#remember").is_empty());
    s.run(200.0);
    if let Ok(got) = serde_json::from_value::<nova_model::Got>(given.clone()) {
        s.window.nova.act(|d| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Ok(got.clone()) })));
        s.run(200.0);
    }
}

/// When what is about the person came: what one session noted within some days as one card. A version that knows of none
/// goes on without them.
fn came(s: &mut Screen) {
    let mut all: Vec<Value> = vec![];
    let mut known = s.window.nova.desk.memories();
    known.retain(|it| it.folder.is_none());
    known.sort_by_key(|it| std::cmp::Reverse(it.made));
    for it in known {
        let by = it.from.map_or(json!("person"), |id| json!({"session": id}));
        let line = |n: usize| json!({"n": n, "change": {"added": {"id": it.id, "text": it.text}}});
        let near = |one: &&mut Value| one["by"] == by && one["at"].as_i64().is_some_and(|at| at - it.made < 20 * DAY);
        if let Some(did) = all.iter_mut().find(near).and_then(|one| one["did"].as_array_mut()) {
            did.push(line(did.len()));
        } else {
            let id = nova_model::ItemId::new();
            all.push(json!({"id": id, "at": it.made, "by": by, "folder": null, "did": [line(0)], "until": null}));
        }
    }
    if let Ok(got) = serde_json::from_value::<nova_model::Got>(json!({"moments": all})) {
        s.window.nova.act(|d| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Ok(got.clone()) })));
        s.run(400.0);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn what_nova_remembers() {
    let given = std::cell::RefCell::new(Value::Null);
    let makes = || {
        let mut s = starts(|_| ());
        *given.borrow_mut() = remembers(&mut s);
        s
    };
    each("11-memory", makes, |it| {
        counted(&mut it.s, &given.borrow());
        it.shot("top");
        // What is about the person: its panel, or its first sentence.
        let you = [".of-you .panel-opens", "[id^=\"knows-\"] button"];
        it.to(&you);
        it.press(&you);
        came(&mut it.s);
        it.shot("open");
    });
}

/// 39: three helpers are at work and two wait, for this computer has no memory left. The talk of their session, all of them
/// over the box and beside it, each with the pointer on one that waits, and the talk of that one. Desk has room.
#[test]
#[ignore = "pictures"]
fn a_helper_that_waits_for_room() {
    let names = ["Honey at six shops", "Labels for the jars", "Letter to the beekeeper", "Prices of last year", "Jars"];
    let does = ["Reading the page of Feldberg", "Running npm test", "Editing letter.md"];
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        crate::talk::tests::job(&mut s, 5, 0);
        s
    };
    let desk = HostId(uuid::Uuid::from_u128(39));
    // Where one could begin is asked of the engine, which knows nothing of these.
    let answers = |s: &mut Screen| {
        // Before the engine can say no.
        for _ in 0..20 {
            let asks =
                |it: &nova_model::Up| serde_json::to_value(it).is_ok_and(|it| it["get"]["get"]["places"].is_string());
            if s.window.nova.asked.iter().any(asks) {
                break;
            }
            s.frame();
        }
        let asked: Vec<Value> = s.window.nova.asked.drain(..).filter_map(|it| serde_json::to_value(it).ok()).collect();
        for it in asked.iter().filter(|it| it["get"]["get"]["places"].is_string()) {
            let place = json!([{"host": desk, "name": "Desk"}]);
            let got = json!({"got": {"id": it["get"]["id"], "got": {"Ok": {"places": place}}}});
            if let Ok(got) = serde_json::from_value(got) {
                s.window.nova.act(|d| d.hear(HERE, got));
            }
        }
        s.run(100.0);
    };
    each("39-waits", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        let now = crate::nova::now();
        let mut all: Vec<Thing> = it.s.window.nova.desk.things().filter(|it| it.from == Some(of)).cloned().collect();
        all.sort_by_key(|it| it.id);
        let rev = all[0].rev + 1_000;
        for (n, one) in all.iter_mut().enumerate() {
            let pick = nova_model::Pick { agent: "claude".into(), model: None, effort: None };
            (one.rev, one.name, one.made) = (rev, names[n].into(), now - (4 - n as i64) * 10_000 - MINUTE);
            (one.kind, one.answers, one.touched) = (Kind::Thread { pick: Some(pick) }, None, now);
            if let Some(does) = does.get(n) {
                one.line = (*does).into();
                continue;
            }
            *one = with(one.clone(), json!({"waits": true, "lacks": "memory"}));
            // What the engine of each version says.
            one.line = match (serde_json::to_value(&*one).unwrap()["lacks"].is_null(), n) {
                (true, _) => "Waits, its computer is busy",
                (_, 3) => "Waiting for free memory",
                _ => "Waiting for free memory, 1 ahead",
            }
            .into();
            one.mark = Mark::Working { work: Work::Think };
        }
        let last = all[4].id;
        let host = Host {
            id: desk,
            name: "Desk".into(),
            system: "windows".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let rows = all.into_iter().map(Row::Thing).collect();
        it.s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
        // With each new line to Desk it is asked again, and sometimes the engine is quicker with its no.
        let knows = |it: &mut Look| {
            for _ in 0..12 {
                let (host, start, nova) = (host.clone(), StartId::new(), ThingId::new());
                it.s.window.nova.asked.clear();
                it.s.window.nova.act(|d| {
                    d.link("ssh:desk");
                    d.hear("ssh:desk", Down::Welcome { protocol: PROTOCOL, host, start, nova });
                    d.hear("ssh:desk", Down::Rows { rev: 1, rows: vec![], anew: true });
                });
                answers(&mut it.s);
                if !it.s.all("[data-does=\"elsewhere\"]").is_empty() {
                    break;
                }
            }
        };
        knows(it);
        it.shot("1-talk");
        let points = |it: &mut Look, all: &str| {
            let at = it.s.all(all).into_iter().rfind(|at| it.s.rect(*at)[2] > 0.0);
            at.into_iter().for_each(|at| it.s.over(at));
        };
        points(it, ".who-helps .helps");
        it.shot("2-talk-pointed");
        it.s.over_nothing();

        let id = crate::talk::crew::switch(of);
        if it.press(&[&format!("[id=\"{id}\"]")]) {
            knows(it);
            points(it, ".crew-list .helps");
            it.shot("3-over");
            it.escape();
        }
        crate::helpers::sees(&mut it.s.window.nova, of);
        it.s.run(400.0);
        knows(it);
        it.s.over_nothing();
        it.shot("4-page");
        points(it, ".helpers-row");
        it.shot("5-page-pointed");

        it.s.window.nova.act(|d| d.go(View::Thing(last)));
        let mut items = talk(last, rev, now - MINUTE, "How many jars are left in the cellar?", "");
        if let Down::Items { items, .. } = &mut items {
            items.truncate(1);
            if let Body::Said(said) = &mut items[0].body {
                said.sent = Sent::Waiting;
            }
        }
        for _ in 0..8 {
            it.s.window.nova.act(|d| d.hear(HERE, items.clone()));
            std::thread::sleep(std::time::Duration::from_millis(250));
            it.s.run(100.0);
            answers(&mut it.s);
        }
        knows(it);
        it.s.over_nothing();
        it.shot("6-own");
    });
}

/// Sixty pictures a second by a clock of its own, so a busy computer changes nothing. With `ffmpeg` it is a film, else the
/// pictures lie there by their numbers, for `ffmpeg -framerate 60 -i <name>-%04d.png -pix_fmt yuv420p <name>.mp4`.
pub struct Film {
    pub s: Screen,
    name: String,
    n: usize,
    to: Option<std::process::Child>,
}

impl Film {
    fn new(name: &str, s: Screen) -> Self {
        Self::of(name, s, "night", (1200, 760), 2)
    }

    /// In this look, so wide and so high, with so many points for one.
    pub fn of(name: &str, mut s: Screen, look: &str, (wide, high): (u16, u16), scale: u16) -> Self {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.window.ui.set_viewport(wide.into(), high.into(), scale.into());
        s.over_nothing();
        s.run(800.0);
        let mut makes = Command::new("ffmpeg");
        makes.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{}x{}", wide * scale, high * scale),
            "-r",
            "60",
            "-i",
            "-",
        ]);
        makes.args(["-c:v", "libx264", "-crf", "16", "-preset", "veryfast", "-pix_fmt", "yuv420p"]);
        let folder = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from);
        let to = folder.and_then(|folder| {
            std::fs::create_dir_all(&folder).unwrap();
            makes.arg(folder.join(format!("{name}.mp4"))).stdin(Stdio::piped()).spawn().ok()
        });
        Self { s, name: name.into(), n: 0, to }
    }

    pub fn rolls(&mut self, ms: f64) {
        for _ in 0..(ms * 0.06).round() as usize {
            self.s.pictures.invalidate();
            self.s.frame_at(self.s.now + 1000.0 / 60.0);
            match &mut self.to {
                Some(to) => {
                    let image = self.s.image();
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|it| it.0).collect();
                    to.stdin.as_mut().unwrap().write_all(&bytes).unwrap();
                }
                None => self.s.shot(&format!("{}-{:04}", self.name, self.n)),
            }
            self.n += 1;
        }
    }

    /// Of a press no picture is lost, as `Screen::press` would.
    pub fn taps(&mut self, node: NodeId) {
        let ((x, y), button, pointer, mods) = (self.s.middle(node), PointerButton::Primary, Pointer::default(), PLAIN);
        self.s.does(InputEvent::PointerMove { x, y, pointer, mods });
        self.rolls(150.0);
        self.s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        self.s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        let physical = Physical::default();
        self.s.does(InputEvent::KeyDown { key, mods, repeat: false, physical });
        self.s.does(InputEvent::KeyUp { key, mods, physical });
    }

    fn ends(self) {
        assert!((180..=360).contains(&self.n), "3 to 6 seconds, and not {} pictures", self.n);
        self.is_whole();
    }

    pub fn is_whole(self) {
        if let Some(mut to) = self.to {
            drop(to.stdin.take());
            assert!(to.wait().unwrap().success(), "ffmpeg");
        }
    }
}

/// A session with this name, once it works or asks.
fn begins(s: &mut Screen, name: &str, does: &str) -> ThingId {
    s.key(Key::Char('t'), CTRL);
    s.run(200.0);
    s.say(&format!("called {name}\n{does}"));
    let id = s.window.nova.here().unwrap();
    s.until(name, |s| {
        let d = &s.window.nova.desk;
        d.thing(id).is_some_and(|it| it.name == name)
            && if does == "wait" { d.running().contains(&id) } else { d.waits_for(id).is_some() }
    });
    id
}

fn left(n: u128, thing: ThingId, words: &str, port: Option<(u16, &str)>) -> Job {
    Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing,
        kind: if port.is_some() { JobKind::Server } else { JobKind::Command },
        words: words.into(),
        folder: "/home/shop".into(),
        call: None,
        terminal: None,
        ports: port.map(|(port, page)| Port { port, page: Some(page.into()) }).into_iter().collect(),
        since: crate::nova::now() - 3 * MINUTE * n as i64,
        state: JobState::Runs,
        settled: false,
        idle: None,
    }
}

/// What it is called, where it listens and the title there, and the number of the terminal that it runs in.
type Beside = (&'static str, Option<(u16, &'static str)>, Option<u128>);

/// What runs outside of a session. The version before does not know it.
fn beside(s: &mut Screen, all: &[Beside]) {
    let one = |(name, port, terminal): &Beside| nova_model::Running {
        name: (*name).into(),
        port: port.map(|(port, page)| Port { port, page: Some(page.into()) }),
        since: crate::nova::now() - 12 * MINUTE,
        terminal: terminal.map(|it| ThingId(uuid::Uuid::from_u128(it))),
        mega: 0,
    };
    crate::fresh::going::pretends(&mut s.window.nova, all.iter().map(one).collect());
}

/// 31: a new tab while three go on, and while thirteen do.
#[test]
#[ignore = "pictures to look at"]
fn what_runs_now_under_a_new_tab() {
    const GARDEN: Beside = ("garden", Some((4321, "Garden")), None);
    let shows = |s: &mut Screen, jobs: Vec<Job>, others: &[Beside]| {
        s.key(Key::Char('t'), CTRL);
        s.window.nova.act(|d| d.hear(HERE, Down::Jobs(jobs)));
        beside(s, others);
        s.run(500.0);
    };
    let three = || {
        let mut s = Screen::new();
        let tea = begins(&mut s, "Tea page", "wait");
        shows(&mut s, vec![left(1, tea, "npm run dev", Some((5173, "Shop")))], &[GARDEN]);
        s
    };
    let thirteen = || {
        let mut s = Screen::new();
        let tea = begins(&mut s, "Tea page", "wait");
        let cups = begins(&mut s, "Cups in the list", "wait");
        begins(&mut s, "Clean the builds", "choose Clean, Leave");
        begins(&mut s, "Which red is it", "choose Red, Green");
        begins(&mut s, "Prices of the winter", "wait");
        let long = "Docs of the shop with all that was written there";
        let jobs = vec![
            left(1, tea, "npm run dev", Some((5173, "Shop"))),
            left(2, cups, "cargo watch -x test", None),
            left(3, cups, "npm run docs", Some((4000, long))),
        ];
        let others = [
            GARDEN,
            ("letters", Some((8000, "")), None),
            ("api", Some((3000, "")), Some(71)),
            ("tail server.log", None, Some(70)),
            ("htop", None, Some(72)),
        ];
        shows(&mut s, jobs, &others);
        s
    };
    each("31-runs-now", three, |it| it.shot("3"));
    each("31-runs-now", thirteen, |it| {
        it.shot("13");
        // The rest of them, where there is a button for it.
        if it.press(&[".now-on-more"]) {
            it.s.over_nothing();
            it.shot("13-all");
        }
    });
}

/// 38: a model server of 1.8 GB that ran for four hours with two small ones beside it: under a new tab, in the side of its
/// session, and over the box of it. The version before says none of the numbers.
#[test]
#[ignore = "pictures to look at"]
fn what_stays_running() {
    const HOUR: i64 = 3_600_000;
    let scene = || {
        let mut s = Screen::new();
        s.say("called Words for the shop\nsay The model runs at **localhost:8000**, and the shop at **localhost:5173**. I leave both on for you.");
        s.until("it rests", |s| {
            s.says(".answer").contains("The model runs") && s.window.nova.desk.running().is_empty()
        });
        let talk = s.window.nova.here().unwrap();
        let hours = |job: Job| Job { since: crate::nova::now() - 4 * HOUR, ..job };
        let model = Job {
            words: "vllm serve small".into(),
            idle: Some(1_843),
            ..hours(left(1, talk, "", Some((8000, "Model server"))))
        };
        let jobs = vec![
            hours(left(2, talk, "npm run dev", Some((5173, "Shop")))),
            hours(left(3, talk, "npm run docs", Some((4000, "Docs of the shop")))),
            model,
        ];
        (s, talk, jobs)
    };
    let hears = |s: &mut Screen, jobs: &[Job]| {
        let now = crate::nova::now();
        let one = |(job, mega): (&Job, u32)| nova_model::Weight { job: job.id, mega, asked: now - 4 * HOUR };
        let weighs = jobs.iter().zip([90, 240, 1_843]).map(one).collect();
        s.window.nova.act(|d| {
            d.hear(HERE, Down::Jobs(jobs.to_vec()));
            d.pretends_weights(weighs);
        });
        s.run(700.0);
    };
    let session = || {
        let (mut s, _, jobs) = scene();
        hears(&mut s, &jobs);
        s
    };
    let tab = || {
        let (mut s, _, jobs) = scene();
        s.key(Key::Char('t'), CTRL);
        beside(&mut s, &[("garden", Some((4321, "Garden")), None)]);
        hears(&mut s, &jobs);
        s
    };
    each("38-stays-running", session, |it| {
        it.shot("session");
        if it.press(&["[id^=runs-on-]"]) {
            it.s.run(400.0);
            it.shot("list");
        }
    });
    each("38-stays-running", tab, |it| {
        it.shot("tab");
        if let Some(row) = it.s.all(".now-on .run-line").first().copied() {
            it.s.over(row);
            it.s.run(300.0);
            it.shot("tab-hand");
        }
    });
}

/// 8: it opens over the box, a letter is read, and it goes to the side.
#[test]
#[ignore = "a film"]
fn film_of_the_inbox() {
    let mut s = starts(letters);
    talks(&mut s);
    let mut film = Film::new("08-inbox-film", s);
    film.rolls(400.0);
    film.key(Key::Char('i'), CTRL);
    film.rolls(200.0);
    if seen(&mut film.s, ".mail-one").is_none() {
        let place = film.s.one("#control");
        film.taps(place);
    }
    film.rolls(1000.0);
    let one = letter(&film.s, "The card reader");
    film.taps(one);
    film.rolls(1300.0);
    if let Some(it) = seen(&mut film.s, "#inbox-place") {
        film.taps(it);
    }
    film.rolls(1600.0);
    film.ends();
}

/// 11: a panel is taken, the others make room, it is put down, and then Alt and an arrow do the same.
fn sorting(look: &str) {
    for size in SIZES {
        let mut s = starts(|_| ());
        let given = remembers(&mut s);
        counted(&mut s, &given);
        let mut film =
            Film::of(&format!("11-memory-film-{look}-{}", size.0), s, look, (size.0 as u16, size.1 as u16), 1);
        // The first that may be moved, and past its neighbours.
        let (from, to) = (2, if size.0 > 1000.0 { 4 } else { 3 });
        // In a narrow window they stand further down.
        let first = film.s.all(".panel-place")[from];
        film.s.window.ui.scroll_into_view(first, ScrollBlock::Center);
        film.rolls(500.0);
        let middle = |film: &mut Film, at: usize| {
            let it = film.s.all(".panel-place")[at];
            let [x, y, w, _] = film.s.rect(it);
            (x + w / 2.0, y + 30.0)
        };
        let ((x, y), to) = (middle(&mut film, from), middle(&mut film, to));
        let (button, pointer, mods) = (PointerButton::Primary, Pointer::default(), PLAIN);
        film.s.does(InputEvent::PointerMove { x, y, pointer, mods });
        film.rolls(200.0);
        film.s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        for step in 1..=48 {
            let way = f64::from(step) / 48.0;
            let way = (way * way * (3.0 - 2.0 * way)) as f32;
            let (x, y) = (x + (to.0 - x) * way, y + (to.1 - y) * way);
            film.s.does(InputEvent::PointerMove { x, y, pointer, mods });
            film.rolls(1000.0 / 60.0);
        }
        film.rolls(600.0);
        film.s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
        film.rolls(700.0);
        film.s.over_nothing();
        // The keys are at the one that was put down.
        for back in [true, true, false] {
            let key = if back { Key::Left } else { Key::Right };
            film.key(key, Modifiers { alt: true, ..PLAIN });
            film.rolls(500.0);
        }
        film.ends();
    }
}

#[test]
#[ignore = "a film"]
fn film_of_sorting_memory_in_night() {
    sorting("night");
}

#[test]
#[ignore = "a film"]
fn film_of_sorting_memory_in_black() {
    sorting("black");
}

/// 2: the list opens, an agent in it, and one finds a model.
#[test]
#[ignore = "a film"]
fn film_of_the_list_of_models() {
    let mut film = Film::new("02-models-film", models());
    film.rolls(400.0);
    let it = seen(&mut film.s, ".pane.on .model").unwrap();
    film.taps(it);
    film.rolls(1100.0);
    if let Some(it) = seen(&mut film.s, ".models-part:last-child .models-opens") {
        film.taps(it);
    }
    film.rolls(1100.0);
    for letter in ["s", "o", "l"] {
        film.s.does(InputEvent::Text(letter.into()));
        film.rolls(160.0);
    }
    film.rolls(800.0);
    film.ends();
}

// What #734 asked for after the first pairs: 19 to 22.

/// More rows, as the engine says them.
fn rows(s: &mut Screen, rows: Vec<Row>) {
    let rev = s.window.nova.desk.things().map(|it| it.rev).max().unwrap_or_default() + 1;
    let rows = rows.into_iter().map(|mut it| {
        match &mut it {
            Row::Thing(it) => it.rev = rev,
            Row::Decision(it) => it.rev = rev,
            _ => {}
        }
        it
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.run(300.0);
}

fn named(s: &Screen, name: &str) -> ThingId {
    s.window.nova.desk.things().find(|it| it.name == name).unwrap_or_else(|| panic!("no {name}")).id
}

/// 19: half a reply stands in the field, and the letter is answered on the phone. Then one's words are lost in the version
/// before, and what is left there is the picture.
#[test]
#[ignore = "pictures to look at"]
fn a_letter_that_is_answered_elsewhere() {
    let makes = || {
        let mut s = starts(letters);
        talks(&mut s);
        s
    };
    each("19-answered", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        for (side, half, after) in [(false, "1-half-a-reply", "2-over-the-box"), (true, "3-half-at-the-side", "4-side")]
        {
            let id = DecisionId::new();
            let now = crate::nova::now();
            let mut card = Decision::new(id, "mail", "Which day for the tasting?", "Nora wants to know the day.", now);
            (card.from, card.replies) = ("Nora".into(), true);
            card.whole =
                "Hello,\n\nFor the tasting we could do Thursday or Saturday, both from 4 in the afternoon. Which day \
                suits you?\n\nNora"
                    .into();
            rows(&mut it.s, vec![Row::Decision(card.clone())]);
            inbox_of(it, LETTERS.len() + 1);
            if side {
                it.press(&["#inbox-place"]);
            }
            let line = letter(&it.s, "Nora");
            it.s.press_with(line, PointerButton::Primary);
            it.s.run(500.0);
            assert!(it.press(&["[data-does=\"reply\"]"]), "{}", it.s.says(".inbox"));
            it.s.until("a field", |s| !s.all("#centre-words").is_empty());
            it.s.types("Saturday is better for us, and we");
            it.shot(half);
            card.state = Decided::Chosen { choice: 0, at: now };
            rows(&mut it.s, vec![Row::Decision(card)]);
            it.shot(after);
            it.escape();
            it.escape();
            it.s.window.nova.act(|d| d.go(View::Thing(of)));
            it.s.run(500.0);
        }
    });
}

/// A turn of a helper: when, at which computer, with which model, and where. The version before leaves it out.
fn ran(host: &Value, ago: Ms, model: &str, folder: &str, lies: &str) -> Value {
    json!({"at": crate::nova::now() - ago * MINUTE, "host": host, "folder": folder, "lies": lies, "rights": "asks",
        "pick": {"agent": "claude", "model": model, "effort": "high"}})
}

/// The row with this too, whether the version knows it or not.
fn and(it: &Thing, more: &Value) -> Row {
    let mut row = serde_json::to_value(it).unwrap();
    row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    Row::Thing(serde_json::from_value(row).unwrap())
}

/// Those who help this session: a name, what it said last, how it stands, and whether it is settled.
fn helpers(s: &mut Screen, of: ThingId, all: &[(&str, &str, Mark, bool)]) {
    let one = s.window.nova.desk.thing(of).unwrap().clone();
    let now = crate::nova::now();
    let helps = all.iter().zip(1..).map(|(&(name, line, mark, settled), n)| Thing {
        from: Some(of),
        inside: false,
        mark,
        line: line.into(),
        settled,
        settled_at: settled.then_some(now - n * 3 * MINUTE),
        touched: now - n * 3 * MINUTE,
        ..Thing::new(ThingId::new(), one.workspace, Kind::Thread { pick: None }, name.into(), now - 20 * MINUTE - n)
    });
    // They ran at this computer, as the engine wrote it of the turn that was real. The version before writes no such thing.
    let real = |it: &Thing| serde_json::to_value(it).unwrap().pointer("/ran/0/host").cloned();
    let more = s.window.nova.desk.things().find_map(real).map_or(json!({}), |mut host| {
        host["name"] = json!("MacBook Pro");
        json!({"ran": [ran(&host, 20, "claude-sonnet-5-6", "/work/shop", "project")]})
    });
    let helps = helps.map(|it| and(&it, &more)).collect();
    rows(s, helps);
}

/// 21: two of the sessions in the list have helpers, and some of these are done. Settled closed and opened, and the same
/// helpers where their session lists them.
#[test]
#[ignore = "pictures to look at"]
fn settled_and_those_who_help() {
    let works = Mark::Working { work: Work::Run };
    let makes = || {
        let mut s = starts(|_| ());
        let of = talks(&mut s);
        helpers(
            &mut s,
            of,
            &[
                ("Compares both totals", "Reading till.ts", works, false),
                ("Tries the old receipts", "Twelve of twelve are right", Mark::Seen, true),
                ("Looks for other places that round", "Only the receipt does", Mark::Seen, true),
            ],
        );
        let form = named(&s, "Order form on the phone");
        helpers(
            &mut s,
            form,
            &[
                ("Measures the button", "48 points high on every phone", Mark::Seen, true),
                ("Reads the form aloud", "Every field has a name", Mark::Seen, true),
            ],
        );
        let labels = named(&s, "Labels for the honey jars");
        let mut it = s.window.nova.desk.thing(labels).unwrap().clone();
        (it.settled, it.settled_at) = (true, Some(crate::nova::now() - 60 * MINUTE));
        rows(&mut s, vec![Row::Thing(it)]);
        s
    };
    each("21-settled", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        it.list(true);
        it.shot("1-closed");
        assert!(it.press(&["#settled"]));
        it.shot("2-opened");
        assert!(it.press(&["#settled"]));
        it.list(false);
        crate::helpers::sees(&mut it.s.window.nova, of);
        it.shot("3-under-their-session");
    });
}

/// 20: who helps, with the computer that each ran on, and the talk of one that went on with another model there.
#[test]
#[ignore = "pictures to look at"]
fn how_a_helper_ran() {
    const NAMES: [&str; 3] = ["Mends the rounding", "Watches the release", "Writes the letter"];
    let makes = || {
        let mut s = starts(|_| ());
        let of = talks(&mut s);
        let lines = ["Both ask the same place now", "The release is out", "The letter is ready to send"];
        helpers(&mut s, of, &[0, 1, 2].map(|n| (NAMES[n], lines[n], Mark::Seen, false)));
        let office =
            json!({"id": uuid::Uuid::from_u128(7), "name": "Office PC", "system": "windows", "version": "0.0.10"});
        let ran = |ago, model, folder, lies| ran(&office, ago, model, folder, lies);
        let (shop, copy) = ("C:\\work\\shop", "C:\\nova\\copies\\rounding");
        let more = [
            json!({"branch": "fix/rounding", "ran": [ran(18, "claude-opus-5-6", shop, "project"), ran(9, "claude-sonnet-5-6", copy, "copy")]}),
            json!({"follows": "Office PC", "ran": [ran(14, "claude-sonnet-5-6", shop, "project")]}),
            json!({"cloud": true, "ran": []}),
        ];
        let all = NAMES.into_iter().zip(more);
        let all = all.map(|(name, more)| and(s.window.nova.desk.thing(named(&s, name)).unwrap(), &more)).collect();
        rows(&mut s, all);
        s
    };
    // What it said in both runs. Its computer tells the talk anew when somebody opens it, so it is heard behind that.
    let tells = |s: &mut Screen| {
        let one = named(s, NAMES[0]);
        let asked = "Find every place that rounds a price, and let all of them ask the same one.";
        let first = "`receipt.ts` rounds every line, and `till.ts` rounds the sum. Both ask `total` in `money.ts` now.";
        let items = talk(one, 60, crate::nova::now() - 18 * MINUTE, asked, first);
        let Down::Items { mut items, .. } = items else { unreachable!() };
        let then = crate::nova::now() - 9 * MINUTE;
        let who = json!({"agent": "claude", "model": "claude-sonnet-5-6", "effort": null});
        let more = [
            Body::Speaks(serde_json::from_value(who).unwrap()),
            Body::Words { text: "The receipts of last week are right too: 48 of 48 tests pass.".into(), done: true },
        ];
        let from = items.last().unwrap().n;
        items.extend(more.into_iter().zip(1..).map(|(body, n)| Item {
            id: ItemId::new(),
            thing: one,
            n: from + n,
            rev: 60,
            at: then + n as Ms * 1000,
            run: None,
            stands: None,
            body,
        }));
        s.window.nova.act(|d| d.hear(HERE, Down::Items { thing: one, rev: 60, items, older: Some(false), anew: true }));
        s.run(400.0);
    };
    each("20-helper", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        crate::helpers::sees(&mut it.s.window.nova, of);
        it.shot("1-list");
        let line = |s: &Screen, name: &str| {
            let all = s.all(".helpers-line").into_iter();
            all.clone().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap_or_else(|| panic!("no {name}"))
        };
        for (name, moment) in NAMES.into_iter().zip(["3-ran-twice", "4-follows", "5-in-the-cloud"]) {
            let one = line(&it.s, name);
            if moment == "3-ran-twice" {
                it.s.over(one);
                it.s.run(1500.0);
                stencil_kit::TooltipLayer::default().sync(&mut it.s.window.ui);
                it.shot("2-under-the-pointer");
                it.leaves();
            }
            it.s.press_with(one, PointerButton::Primary);
            it.leaves();
            if moment == "3-ran-twice" {
                it.s.run(400.0);
                tells(&mut it.s);
            }
            it.shot(moment);
            assert!(it.press(&[".helpers-back"]));
            it.s.run(400.0);
        }
    });
}

/// 22: Page Down three times and End, in a talk of many turns that stands at its begin.
#[test]
#[ignore = "a film"]
fn film_of_the_keys_in_a_long_talk() {
    let mut s = starts(|_| ());
    let of = talks(&mut s);
    let now = crate::nova::now();
    const TURNS: [(&str, &str); 6] = [
        ("Where does the receipt round?", "In `receipt.ts`, for every line. The till does it once, at the end."),
        (
            "Which one is right?",
            "The till. The law asks for the sum of what is on the shelf, and rounds only what is paid.",
        ),
        ("Then let both ask the same place.", "They do now. `total` in `money.ts` adds in cents and rounds once."),
        (
            "What about the receipts of last week?",
            "214 of them were printed. 9 are a cent off, and all of these have three jars or more.",
        ),
        ("Can one print them anew?", "Yes, from the list of the day. The number and the date stay as they were."),
        (
            "Is there a test for it?",
            "Three: one jar, three jars, and a basket with a discount. All of them failed before.",
        ),
    ];
    let mut items = vec![];
    for n in 0..24usize {
        let (asked, short) = TURNS[n % TURNS.len()];
        let list = "- What is on the shelf stays as it is.\n- The till and the receipt show the same sum.\n- Nothing changes for \
            who pays with a card.";
        let answer = format!("{short}\n\nThis is what it means for the shop:\n\n{list}");
        let at = now - (30 - n as Ms) * 7 * MINUTE;
        let Down::Items { items: more, .. } = talk(of, 0, at, asked, &answer) else { unreachable!() };
        items.extend(more);
    }
    let rev = s.window.nova.desk.thing(of).unwrap().rev + 1;
    for (item, n) in items.iter_mut().zip(1..) {
        (item.n, item.rev) = (n, rev);
    }
    s.window.nova.act(|d| d.hear(HERE, Down::Items { thing: of, rev, items, older: Some(false), anew: true }));
    s.run(600.0);
    let mut film = Film::new("22-keys-film", s);
    // To its begin, as with the wheel.
    let talk = film.s.one(".pane.on .talk-scroll");
    for _ in 0..40 {
        let ((x, y), phase) = (film.s.middle(talk), ScrollPhase::default());
        film.s.does(InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy: -2000.0,
            precise: true,
            phase,
            momentum: phase,
            mods: PLAIN,
        });
        film.s.run(32.0);
    }
    film.s.over_nothing();
    film.s.run(800.0);
    film.rolls(400.0);
    for _ in 0..3 {
        film.key(Key::PageDown, PLAIN);
        film.rolls(700.0);
    }
    film.key(Key::End, PLAIN);
    film.rolls(1400.0);
    film.ends();
}

/// Three that nobody used, with ids that a link in a letter can name before they are there.
fn old(n: u8) -> ThingId {
    ThingId(format!("0199d5a0-0000-7000-8000-0000009f3ab{n}").parse().unwrap())
}

/// Three beside the one in front, each in a tab of its own.
fn three_that_rest(s: &mut Screen, front: ThingId) {
    let (space, now) = (s.window.nova.desk.thing(front).unwrap().workspace, crate::nova::now());
    let all = [(0, "Prices for the market"), (1, "Labels for the lids"), (2, "A sign for the door")];
    let rows = all.map(|(n, name)| {
        let it = Thing::new(old(n), space, Kind::Thread { pick: None }, name.into(), now - 200 * MINUTE);
        Row::Thing(Thing { rev: 5000, mark: Mark::Seen, line: "It is done".into(), ..it })
    });
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 5000, rows: rows.to_vec(), anew: false }));
    for (n, _) in all {
        let items = talk(
            old(n),
            5000,
            now - 200 * MINUTE,
            "Can you do that until Friday?",
            "It is done, and lies in the folder.",
        );
        s.window.nova.act(|d| {
            d.go(View::Thing(old(n)));
            d.keep_tab(View::Thing(old(n)));
            d.hear(HERE, items);
        });
        s.run(200.0);
    }
}

/// Those three have a tab each beside that of the session in front, and somebody has been here for a while.
fn forgotten() -> Screen {
    WALL.set(None);
    let mut s = starts(|data| {
        letters(data);
        let mut it = Brain::open(&data.join("brain.db")).unwrap();
        let letter = Came {
            ext: "link".into(),
            talk: "link".into(),
            title: "The labels".into(),
            handle: "nina@example.com".into(),
            name: "Nina".into(),
            at: crate::nova::now() - MINUTE,
            text: "Hello,\n\nthe labels are in nova://9f3ab1 from last week.\n\nNina".into(),
            important: Some(true),
            ..Came::default()
        };
        it.put("shop", &[letter], None, crate::nova::now()).unwrap();
    });
    let front = talks(&mut s);
    three_that_rest(&mut s, front);
    s.window.nova.act(|d| d.go(View::Thing(front)));
    sits(&mut s, 11);
    s
}

/// Somebody is here for so many minutes, and then their hands rest.
fn sits(s: &mut Screen, minutes: Ms) {
    for _ in 0..minutes {
        goes_on(s, MINUTE);
        s.over_nothing();
    }
    goes_on(s, 8_000);
}

fn goes_on(s: &mut Screen, ms: Ms) {
    WALL.set(Some(crate::nova::now() + ms));
    s.run(200.0);
}

/// Its engine put these away, or somebody at another computer. The version before never does that, and reads what it knows of it.
fn away(s: &mut Screen, who: &[ThingId], by_itself: bool) {
    let at = crate::nova::now();
    let rows = who.iter().map(|it| {
        let mut it = serde_json::to_value(s.window.nova.desk.thing(*it).unwrap()).unwrap();
        for (name, is) in [("rev", json!(6000)), ("settled", json!(true)), ("settled_at", json!(at))] {
            it[name] = is;
        }
        it["by_itself"] = json!(by_itself);
        Row::Thing(serde_json::from_value(it).unwrap())
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 6000, rows, anew: false }));
    goes_on(s, 8_000);
}

/// Where one looks for what was closed: beside the plus, or in the menu of the tabs that have no room.
const CLOSED: [&str; 2] = ["#closed-tabs", "#more-tabs"];

/// 673: after a night the tabs that nobody used are closed, and one press has them back. Somebody closes one, and looks for it.
#[test]
#[ignore = "pictures to look at"]
fn tabs_that_nobody_used() {
    each("673-tabs", forgotten, |it| {
        it.shot("1-evening");
        goes_on(&mut it.s, 13 * 60 * MINUTE);
        sits(&mut it.s, 12);
        it.shot("2-morning");
        it.press(&CLOSED);
        it.shot("3-looks-for-one");
    });
    each("673-by-hand", forgotten, |it| {
        let tab = it.s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(old(1))).unwrap().id;
        it.s.window.nova.act(|d| d.close_tab(tab));
        goes_on(&mut it.s, 20 * MINUTE);
        it.press(&CLOSED);
        it.shot("1-looks-for-it");
    });
    WALL.set(None);
}

/// 673: what is chosen for it, and what settled by itself in the list.
#[test]
#[ignore = "pictures to look at"]
fn sessions_that_nobody_used() {
    each("673-settings", forgotten, |it| {
        it.opens(List::Appearance);
        it.shot("1-general");
    });
    each("673-settled", forgotten, |it| {
        away(&mut it.s, &[old(0), old(2)], true);
        away(&mut it.s, &[old(1)], false);
        it.s.run(400.0);
        // In the small window the list comes over the talk.
        it.press(&["#fold"]);
        it.press(&["#settled"]);
        it.shot("1-list");
    });
    WALL.set(None);
}

/// 673: a link to a settled session, as Nova copies it, in one's own message and in a letter.
#[test]
#[ignore = "pictures to look at"]
fn a_link_to_a_settled_session() {
    let makes = || {
        let mut s = forgotten();
        away(&mut s, &[old(1)], true);
        let (of, now) = (s.window.nova.here().unwrap(), crate::nova::now());
        let asked = "Please take the size from nova://9f3ab1 and use it here too.";
        s.window
            .nova
            .act(|d| d.hear(HERE, talk(of, 9000, now, asked, "Good, the size is the one of nova://9f3ab1 now.")));
        s
    };
    const LINK: [&str; 3] = [".said [data-go^='nova:']", ".mail-open .nova-link", ".mail-open .need-read"];
    each("673-link", makes, |it| {
        it.shot("1-message");
        it.press(&LINK);
        it.shot("2-pressed");
    });
    each("673-letter", makes, |it| {
        it.s.key(Key::Char('i'), CTRL);
        it.s.run(500.0);
        if seen(&mut it.s, ".mail-one").is_none() {
            assert!(it.press(&["#control"]));
        }
        it.s.until("the letters", |s| s.all(".mail-one").len() > LETTERS.len());
        let one = letter(&it.s, "The labels");
        it.s.press_with(one, PointerButton::Primary);
        it.s.run(600.0);
        it.shot("1-read");
        it.press(&LINK);
        it.shot("2-pressed");
    });
    WALL.set(None);
}

/// 673: the tab of a session at work is closed, and it goes on.
#[test]
#[ignore = "pictures to look at"]
fn a_tab_at_work_that_is_closed() {
    each("673-works-on", forgotten, |it| {
        let mut works = it.s.window.nova.desk.thing(old(1)).unwrap().clone();
        (works.rev, works.mark) = (7000, Mark::Working { work: Work::Write });
        it.s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 7000, rows: vec![Row::Thing(works)], anew: false }));
        it.s.run(400.0);
        let tab = it.s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(old(1))).unwrap().id;
        it.s.window.nova.act(|d| d.close_tab(tab));
        it.shot("1-closed");
    });
    WALL.set(None);
}

/// Three that rest begin to work, one is done and one asks, while the one in front is at work all the time: the signs in the list
/// and in the tabs, and the one over the box.
#[test]
#[ignore = "a film"]
fn film_of_who_works() {
    for size in [(1440, 900), (480, 760)] {
        let mut s = starts(|_| ());
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        s.say("called Prices for the lids\nhold on\nsay Each label has its price now");
        s.until("the one in front works", |s| !s.all(".talk-now .talk-does .glyph").is_empty());
        let front = s.window.nova.here().unwrap();
        three_that_rest(&mut s, front);
        s.window.nova.act(|d| d.go(View::Thing(front)));
        let name = format!("works-{}", size.0);
        let mut film = Film::of(&name, s, "night", size, 2);
        let turns = |film: &mut Film, rev, all: &[(u8, Mark)]| {
            film.s.window.nova.act(|d| {
                let rows = all.iter().map(|(n, mark)| {
                    let it = d.thing(old(*n)).unwrap().clone();
                    Row::Thing(Thing { rev, mark: *mark, ..it })
                });
                let rows = rows.collect();
                d.hear(HERE, Down::Rows { rev, rows, anew: false });
            });
        };
        film.rolls(500.0);
        let works = |work| Mark::Working { work };
        turns(&mut film, 7000, &[(0, works(Work::Write)), (1, works(Work::Run)), (2, works(Work::Think))]);
        film.rolls(2600.0);
        film.s.shot(&format!("{name}-at-work"));
        turns(&mut film, 7001, &[(0, Mark::Fresh), (1, Mark::Asks)]);
        film.rolls(1400.0);
        film.s.shot(&format!("{name}-after"));
        film.ends();
    }
}

/// 673: in the morning the tabs go, and come back with one press.
#[test]
#[ignore = "a film"]
fn film_of_tabs_that_nobody_used() {
    let mut s = forgotten();
    goes_on(&mut s, 13 * 60 * MINUTE);
    for _ in 0..9 {
        goes_on(&mut s, MINUTE);
        s.over_nothing();
    }
    let mut film = Film::new("673-tabs-film", s);
    assert_eq!(film.s.window.nova.desk.tabs().len(), 4, "the film begins before they go");
    film.rolls(500.0);
    WALL.set(Some(crate::nova::now() + 3 * MINUTE));
    film.rolls(2000.0);
    if let Some(it) = seen(&mut film.s, "#tidied .act") {
        film.taps(it);
    }
    film.rolls(1500.0);
    film.ends();
    WALL.set(None);
}

/// 745: the head of the settings, in all four looks and three widths.
#[test]
#[ignore = "pictures to look at"]
fn the_head_of_the_settings() {
    for look in ["night", "ultra", "dusk", "black"] {
        for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
            let mut s = starts(|_| ());
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(600.0);
            let mut it = Look { s, entry: "745-ribbon", look, wide };
            it.opens(List::Appearance);
            crate::ribbon::tests::comes(&mut it.s);
            it.shot("1-settings");
            it.to(&["#show-work"]);
            it.shot("2-settings-end");
        }
    }
}

/// Memory, the Library and Nova's own page, as they stood in 0.0.10: the owner took back what they had become (42 and 82). Laid
/// beside those of that version they differ in nothing.
#[test]
#[ignore = "pictures to look at"]
fn memory_as_it_was() {
    let makes = || {
        let mut s = starts(|_| ());
        let given = remembers(&mut s);
        counted(&mut s, &given);
        s
    };
    each("42-memory", makes, |it| {
        it.shot("1-top");
        it.s.over(it.s.all("[id^=\"knows-\"]")[1]);
        it.shot("2-over");
        it.s.over_nothing();
        it.press(&["[id^=\"knows-\"] .entry"]);
        it.shot("3-open");
        it.press(&["[data-does=\"change\"]"]);
        it.shot("4-changes");
        it.escape();
        it.press(&["[data-does=\"forget\"]"]);
        it.s.over_nothing();
        it.shot("5-forgotten");
        // That was alone in its group. The next one is one of many.
        it.s.run(6_000.0);
        let one = it.s.all("[id^=\"knows-\"] .entry")[3];
        it.s.press_with(one, PointerButton::Primary);
        it.s.run(500.0);
        it.press(&["[data-does=\"forget\"]"]);
        it.s.over_nothing();
        it.shot("5-one-of-many");
        it.s.run(6_000.0);
        it.to(&["section[aria-label=\"Agent permissions\"]"]);
        it.shot("6-ways");
        it.to(&["#remember"]);
        it.press(&["#remember"]);
        it.s.types("harbour");
        it.shot("7-found");
    });
}

#[test]
#[ignore = "pictures to look at"]
fn the_library_as_it_was() {
    let makes = || {
        let mut s = Screen::new();
        for (name, words) in [
            (
                "What sold",
                r#"quiet autumn.md # What sold in October\n\nGreen tea sells best, 214 cups a day.\n
quiet front.svg <svg xmlns='http://www.w3.org/2000/svg' width='80' height='80'><rect width='80' height='80' fill='#38506e'/><circle cx='40' cy='40' r='20' fill='#d9b36c'/></svg>
say The [report](autumn.md) and a [front](front.svg) for it."#,
            ),
            (
                "The till",
                r#"quiet prices.csv Tea,Cup,Pot\nGreen,38,120\nBlack,34,105
quiet till.html <title>The till on one page</title><h1 style='font:700 60px sans-serif'>Till</h1>
tool show {"as": "bar", "title": "Cups by day", "columns": ["Day", "Cups"], "rows": [["Mon", 214], ["Tue", 198]]}
tool show {"as": "table", "title": "Hotels in Oslo", "columns": ["Hotel", "Price"], "rows": [["Nord", 900]]}
say All in [the prices](prices.csv) and [the till](till.html)."#,
            ),
        ] {
            if name != "What sold" {
                s.press("#new-tab");
                s.run(500.0);
            }
            s.say(words);
            s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
            if name == "What sold" {
                s.say("quiet autumn.md # What sold in October and November\\n\\nGreen tea still sells best.\\n\nsay November is in the [report](autumn.md).");
                s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
            }
            let it = s.window.nova.here().unwrap();
            s.window.nova.act(|d| d.rename(it, name));
        }
        control::to(&mut s.window.nova, nova_desk::Where::Library);
        s.until("all", |s| s.all(".library .piece").len() == 6);
        s.run(1_500.0);
        s
    };
    each("42-library", makes, |it| {
        it.shot("1-all");
        let first = it.s.all(".piece")[0];
        it.s.over(first);
        it.shot("2-over");
        it.s.over_nothing();
        it.press(&[".piece-older"]);
        it.shot("3-older");
        it.press(&["#made-kind"]);
        it.shot("4-kinds");
        it.s.choose("Table");
        it.shot("5-tables");
        it.press(&["#find-made"]);
        it.s.types("nothing of the kind");
        it.shot("6-nothing");
    });
}

#[test]
#[ignore = "pictures to look at"]
fn novas_own_page_as_it_was() {
    let makes = || {
        let mut s = starts(|_| ());
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        control::to(&mut s.window.nova, nova_desk::Where::Routines);
        s.until("its routines", |s| !s.all("#routines").is_empty());
        s
    };
    each("82-routines", makes, |it| {
        it.shot("1-none");
        it.press(&["#new-routine"]);
        it.shot("2-new");
        it.escape();
        control::to(&mut it.s.window.nova, nova_desk::Where::Routines);
        it.s.run(500.0);
        assert!(it.s.window.nova.act(|d| d.add_routine("Every day at 17: count what was sold")));
        it.s.until("the engine has it", |s| s.window.nova.desk.routines().first().is_some_and(|it| it.rev > 0));
        it.shot("3-one");
        it.press(&["[id^=\"itself-\"] .entry"]);
        it.shot("4-open");
        it.press(&["#nova-library"]);
        it.shot("5-library");
    });
}

/// The list of a day beside a talk that somebody could have had. Everyone in it has a real model, for the card says that.
fn day() -> Screen {
    let now = crate::nova::now();
    WALL.set(Some(now));
    let mut s = starts(|_| ());
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let of = s.window.nova.here().unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(of).works);
    crate::calm_tests::list_of_a_day(&mut s);
    let pick =
        |effort: &str| Pick { agent: "claude".into(), model: Some("Opus 5.6".into()), effort: Some(effort.into()) };
    let all: Vec<_> = s.window.nova.desk.things().filter(|it| it.is_thread()).cloned().collect();
    let all = all.into_iter().filter(|it| s.window.nova.desk.is_here(it.id)).map(|mut it| {
        it.kind = Kind::Thread { pick: Some(pick("high")) };
        if it.id == of {
            (it.name, it.mark, it.line) = ("Smaller pictures of the teas".into(), Mark::Seen, String::new());
            (it.touched, it.made) = (now - 26 * MINUTE, now - 26 * MINUTE);
            (it.moment, it.spoke) = (Some(it.touched), Some(it.touched));
        }
        Row::Thing(it)
    });
    let all = all.collect();
    rows(&mut s, all);
    let asked = "The page of the teas is slow on the phone. Are the pictures too large?";
    let answer = "They were. Each was 4,000 wide, and the page shows them at 640.\n\n- **All 48 pictures are smaller now.** \
        The page loads 3 MB and not 61.\n- The large ones are still in the folder, for print.";
    let rev = s.window.nova.desk.thing(of).unwrap().rev + 1000;
    s.window.nova.act(|d| d.hear(HERE, talk(of, rev, now - 26 * MINUTE, asked, answer)));
    s.run(500.0);
    s
}

/// 88: one line, two and three, and what the card says.
#[test]
#[ignore = "pictures to look at"]
fn a_calm_list_at_the_side() {
    each("88-list", day, |it| {
        for (lines, moment) in
            [(Lines::One, "1-one-line"), (Lines::Two, "2-two-lines"), (Lines::Three, "3-three-lines")]
        {
            it.s.window.nova.act(|d| d.show_lines(lines));
            it.list(true);
            it.shot(moment);
            if lines == Lines::Two && it.wide > 700.0 {
                for (name, moment) in
                    [("Receipt one cent off", "4-card-asks"), ("Search finds nothing", "5-card-helpers")]
                {
                    let row = crate::calm_tests::row(&it.s, name);
                    it.s.over(row);
                    it.s.run(900.0);
                    it.shot(moment);
                    it.leaves();
                }
            }
            it.list(false);
        }
    });
}

/// 88: with two lines, while one begins to ask, one is done and one begins to work.
#[test]
#[ignore = "a film"]
fn film_of_the_list_while_three_change() {
    let mut s = day();
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    let mut film = Film::new("88-list-film", s);
    film.rolls(700.0);
    let asks = "Shall the search also find teas that are sold out? There are 14 of them, and they come back in March.";
    for (name, mark, line) in [
        ("Search finds nothing", Mark::Asks, asks),
        ("Prices for the summer", Mark::Seen, ""),
        ("Labels for the honey jars", Mark::Working { work: Work::Write }, "Writing labels.svg"),
    ] {
        let mut it = film.s.window.nova.desk.thing(named(&film.s, name)).unwrap().clone();
        // As an engine writes it: this is a moment with the person (decided 131).
        it.moment = if mark == Mark::Asks { Some(crate::nova::now()) } else { it.moment };
        if mark != Mark::Seen {
            it.touched = crate::nova::now();
            it.times.note(&mark, it.touched);
        }
        (it.rev, it.mark, it.line) = (it.rev + 1000, mark, line.into());
        film.s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }));
        film.rolls(1300.0);
    }
    film.rolls(500.0);
    film.ends();
    WALL.set(None);
}

#[test]
#[ignore = "pictures to look at"]
fn what_proves_work_on_code() {
    for (name, last) in
        [("passed", Last::Passed), ("failed", Last::Failed), ("before", Last::Before), ("never", Last::Never)]
    {
        let makes = || {
            let mut s = starts(|_| ());
            let of = talks(&mut s);
            hears_work(&mut s, of, last);
            s
        };
        each_of(&["dusk", "night", "ultra", "black"], "61-proof", makes, |it| {
            it.shot(&format!("{name}-1-closed"));
            if !matches!(last, Last::Passed | Last::Failed) {
                return;
            }
            // Before 0.0.12 there was none of these, and the names of the files stood there.
            for (n, what) in ["tests", "numbers", "lines"].into_iter().enumerate() {
                if it.press(&[&format!(".proof-{what}")]) {
                    it.shot(&format!("{name}-{}-{what}", n + 2));
                }
            }
        });
    }
}

/// 125: over the box stands only the step that goes on, and the whole list at the right side of its talk.
#[test]
#[ignore = "pictures to look at"]
fn the_plan_at_the_right_side_of_its_talk() {
    let asked = "The total on the receipt is one cent less than at the till. Find out why, and make it right.";
    let play = "called Receipt one cent off\n\
        say The receipt rounds every line and adds then. The till adds first and rounds once. I change it in one place, and both ask it.\n\
        plan +Read how the till rounds, +Read how the receipt adds, Round in one place, Run the tests, Print the receipts of last week anew\n\
        read src/till.ts, src/receipt.ts\nran npm test => 46 passed\nedit src/till.ts export function total(lines: Line[]) {\\n    return round(sum(lines.map(cents)))\\n}\nrun npm run build\nhold";
    let makes = || {
        let plays = json!({ asked: play });
        let mut s = starts(|data| std::fs::write(data.join("plays.json"), plays.to_string()).unwrap());
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        s.say(asked);
        let of = s.window.nova.here().unwrap();
        // It comes to the right side by itself where there is room, else its step stands over the box.
        let line = format!("#doing-{of}");
        let stands = move |s: &Screen| [&line, ".plan-of-list"].iter().any(|it| !s.all(it).is_empty());
        s.until("its list", |s| stands(s) && s.text().contains("Building"));
        let (space, now) = (s.window.nova.desk.thing(of).unwrap().workspace, crate::nova::now());
        let more = [
            ("Opening hours for the spring", "The page has the new hours", 25),
            ("Labels for the honey jars", "Twelve labels, ready to print", 130),
            ("Order form on the phone", "The button is large enough now", 1500),
        ];
        let rows = more.map(|(name, line, ago)| {
            let it = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - ago * MINUTE);
            Row::Thing(Thing { rev: 5000, mark: Mark::Seen, line: line.into(), ..it })
        });
        s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 5000, rows: rows.to_vec(), anew: false }));
        s
    };
    each_of(&["night", "black"], "125-plan", makes, |it| {
        it.shot("1-as-it-comes");
        let of = it.s.window.nova.here().unwrap();
        if it.press(&[&format!("#doing-{of}")]) {
            it.shot("2-pressed");
        }
    });
}

/// 35: the person lends a whole program, and its next window comes without a question.
#[test]
#[ignore = "a film"]
fn film_of_a_program_that_is_lent() {
    let mut s = two_windows();
    s.say(JARS);
    s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
    let mut film = Film::new("35-program-film", s);
    film.rolls(700.0);
    let whole = film.s.all(".question .pill")[1];
    film.taps(whole);
    let comes = |film: &mut Film, words: &str| {
        for _ in 0..30 {
            if film.s.text().contains(words) {
                break;
            }
            film.rolls(50.0);
        }
        assert!(film.s.text().contains(words), "{}", film.s.text());
    };
    comes(&mut film, "412 jars left");
    film.rolls(1100.0);
    film.s.say(ORDERS);
    // The version before says "Took" of it.
    comes(&mut film, "\"Order form\" of Shop");
    film.rolls(1300.0);
    film.ends();
}

/// 115: fourteen tabs are open. Somebody looks for one with the small arrow, then sweeps, and has them back.
#[test]
#[ignore = "pictures to look at"]
fn tabs_are_not_sessions_and_a_sweep_closes_what_nobody_needs() {
    const NAMES: [&str; 15] = [
        "Stall at the harbour",
        "Beeswax wraps",
        "Boxes for the post",
        "Photos of the hives",
        "Letter to the mill",
        "Who waters the garden",
        "Bread for Saturday",
        "New sign for the van",
        "Glasses with a lid",
        "Taxes for the autumn",
        "Tour for the school",
        "Honey cake recipe",
        "Hours over the holidays",
        "Insurance for the van",
        "Plums from the neighbour",
    ];
    each("115-tabs", forgotten, |it| {
        let front = View::Thing(old(0));
        let (space, now) = (it.s.window.nova.desk.thing(old(0)).unwrap().workspace, crate::nova::now());
        let ids = NAMES.map(|_| ThingId::new());
        let id = |n: usize| ids[n];
        let rows = NAMES.iter().enumerate().map(|(n, name)| {
            let at = now - (300 + 45 * n as Ms) * MINUTE;
            let one = Thing::new(id(n), space, Kind::Thread { pick: None }, (*name).into(), at);
            Row::Thing(Thing { rev: 5000, mark: Mark::Seen, line: "It is done".into(), ..one })
        });
        let rows = rows.collect();
        it.s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 5000, rows, anew: false }));
        for n in 0..NAMES.len() {
            it.s.window.nova.act(|d| {
                d.go(View::Thing(id(n)));
                d.keep_tab(View::Thing(id(n)));
            });
            it.s.run(50.0);
        }
        let items = talk(
            old(0),
            5001,
            now - 200 * MINUTE,
            "What do the others ask for honey this year?",
            "Between 6 and 8 for a jar of 500 g. With 7 you are in the middle, and the list for Saturday is ready to print.",
        );
        it.s.window.nova.act(|d| {
            d.go(front);
            d.hear(HERE, items);
        });
        // Fourteen stay, and five were closed at some time.
        for n in 0..5 {
            let desk = &it.s.window.nova.desk;
            let shut = desk.tabs().iter().find(|it| it.main == View::Thing(id(n))).unwrap().id;
            it.s.window.nova.act(|d| d.close_tab(shut));
            goes_on(&mut it.s, 7 * MINUTE);
        }
        sits(&mut it.s, 2);
        it.shot("1-open");
        let arrow = |it: &mut Look| {
            let at = if it.s.all("#closed-tabs").is_empty() { "#more-tabs" } else { "#closed-tabs" };
            it.press(&[at]);
            // The place of `over_nothing` lies on one of the lines here.
            let (x, y) = (it.wide - 12.0, it.s.window.ui.viewport.h - 60.0);
            it.s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: PLAIN });
        };
        arrow(it);
        it.shot("2-arrow");
        it.s.key(Key::Escape, Modifiers::default());
        it.s.run(400.0);
        if it.s.all("#sweep").is_empty() {
            arrow(it);
            it.press(&["#sweep-here"]);
        } else {
            it.press(&["#sweep"]);
        }
        it.s.over_nothing();
        it.shot("3-swept");
        arrow(it);
        it.shot("4-bring-back");
        it.press(&["#bring-back"]);
        it.s.over_nothing();
        it.shot("5-back");
        it.s.key(Key::Escape, Modifiers::default());
    });
    WALL.set(None);
}

/// 47: somebody splits the view, and wants one of the open tabs beside their session.
#[test]
#[ignore = "pictures to look at"]
fn who_splits_the_view_is_offered_the_open_tabs() {
    let says_all = |s: &mut Screen| {
        let at = crate::nova::now() - 200 * MINUTE;
        let all = [
            (
                0,
                "What do we ask for a jar at the market?",
                "**7 euros**, and 13 for two. The other stalls ask 6.50 to 8.",
            ),
            (1, "Are the labels for the lids at the printer?", "Yes, 400 of them. They come on Thursday."),
        ];
        s.window.nova.act(|d| {
            all.into_iter().for_each(|(n, asked, answer)| d.hear(HERE, talk(old(n), 5001, at, asked, answer)))
        });
        s.run(400.0);
    };
    let talks = || {
        let mut s = forgotten();
        s.window.nova.act(|d| d.go(View::Thing(old(0))));
        s.run(400.0);
        says_all(&mut s);
        s
    };
    // The place of `over_nothing` lies on one of the lines here.
    let splits = |it: &mut Look| {
        it.s.key(Key::Char('d'), CTRL);
        let (x, y) = (it.wide - 12.0, it.s.window.ui.viewport.h - 60.0);
        it.s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: PLAIN });
        it.s.run(700.0);
    };
    each("47-split", talks, |it| {
        splits(it);
        it.shot("1-splits");
        it.s.types("labels");
        it.s.run(400.0);
        it.shot("2-looks-for-one");
    });
    let with_page = || {
        let mut s = forgotten();
        page(&mut s);
        says(&mut s, News::Address("https://orders.example/today".into()));
        says(&mut s, News::Title("Orders of today".into()));
        says(&mut s, News::Loaded { ok: true });
        s.window.nova.act(|d| d.go(View::Thing(old(0))));
        s.run(400.0);
        says_all(&mut s);
        s
    };
    each("47-page", with_page, |it| {
        splits(it);
        it.shot("1-splits");
    });
    each("47-comes", talks, |it| {
        splits(it);
        // In the version before the same session stands under the box.
        let all = it.s.all(".pane.on .goes");
        let row = all.into_iter().find(|row| it.s.window.ui.text_content(*row).starts_with("Labels for the lids"));
        if let Some(row) = row {
            it.s.press_with(row, PointerButton::Primary);
        }
        it.s.run(400.0);
        says_all(&mut it.s);
        it.s.over_nothing();
        it.shot("1-pressed");
    });
    WALL.set(None);
}

/// 755, 193: a card of four questions, put aside with two of them answered, and opened again. Then leave for a step, one
/// question, and a plan.
#[test]
#[ignore = "pictures to look at"]
fn what_waits_is_put_aside() {
    const WISH: &str = "Make the page for the spring market. We sell honey and candles there.";
    const AND: &str = "Put it online.";
    // The Nova before had this only at a card, and there it was an answer.
    let aside = |s: &mut Screen| {
        for what in ["[data-does=minimize]", "[data-does=not-now]"] {
            if let Some(it) = s.all(what).first().copied() {
                s.press_with(it, stencil_ui::PointerButton::Primary);
                return s.run(600.0);
            }
        }
    };
    each(
        "755-aside",
        || starts(|_| ()),
        |it| {
            let does = "say I have the photos and the prices. Four things are open before I begin.\n\
                    also Which days is the market? Saturday and Sunday, Only Saturday\n\
                    also What stands at the top? The honey, The candles, A photo of the stall\n\
                    also How many jars can one order at most? 6, 12, 24\n\
                    free Where do they pay? At the stall, On the page";
            plays(it.s.folder(), &[(WISH, does)]);
            it.s.asks_first();
            it.s.say(WISH);
            it.s.until("four questions", |s| s.window.nova.desk.questions(s.window.nova.here().unwrap()).len() == 4);
            it.s.run(600.0);
            it.shot("1-open");
            for moment in ["2-one-answered", "2-two-answered"] {
                let pick = it.s.all(".ask-body.is-open .ask-one")[0];
                it.s.press_with(pick, stencil_ui::PointerButton::Primary);
                it.s.run(500.0);
                it.shot(moment);
            }
            aside(&mut it.s);
            it.shot("3-aside");
            if let Some(line) = it.s.all(".aside-line").first().copied() {
                it.s.press_with(line, stencil_ui::PointerButton::Primary);
            }
            it.shot("4-again");
        },
    );
    let steps = ["Write the prices", "Make the page", "Put it online"].map(|it| json!({"words": it}));
    let plan = format!("tool plan {}", json!({"title": "The page for the market", "steps": steps}));
    for (entry, does) in [
        ("755-leave", "say The page is ready. Now I copy it to the server.\nask scp -r page shop:/srv/www"),
        ("755-one", "say The page is ready.\nfree Which photo stands at the top? The honey, The candles, The stall"),
        ("755-plan", &format!("say I would do it in three steps.\n{plan}")),
    ] {
        each(
            entry,
            || starts(|_| ()),
            |it| {
                plays(it.s.folder(), &[(AND, does)]);
                it.s.asks_first();
                it.s.say(AND);
                it.s.until("it asks", |s| !s.all(".question, .plan-comes").is_empty());
                it.s.run(600.0);
                it.shot("1-open");
                aside(&mut it.s);
                it.shot("2-aside");
            },
        );
    }
}

/// 755, 195: the list of the helpers is open over a small page that is alive, then a question comes, and then that waits below
/// the list. The page is made of an answer, black on white, and laid into the hole in the picture as the system does.
#[test]
#[ignore = "pictures to look at"]
fn what_opens_over_a_small_page() {
    use stencil_ui::color::Rgba8;
    const WISH: &str = "Plan three days in Oslo and show me the trip as a small page.";
    const HIGH: u32 = 420;
    let does = "help a asks Explore | Hotels near the harbor | Find three with a pool.\nhelp a behind\n\
                help b asks Explore | Ferries on Sunday | Read the timetable.\nhelp b behind\n\
                say Here is the trip so far.\\n\\n```page\\ntitle Three days in Oslo\\n<body><p>Oslo</p>\\n```\n\
                hold\nchoose Which hotel should I hold? Harbor House, The Old Mill";
    let about = "say ## Three days in Oslo\\n\\nFriday: the harbor and the opera.\\n\\nSaturday: the ferry to the islands.\\n\\n\
                 Sunday: the sculpture park.\\n\\n### What it costs\\n\\n- Two nights: 310\\n- Ferry for two: 24\\n- Museum: 36\\n\\n\
                 The train leaves on Friday at nine.";
    each(
        "755-over-page",
        || starts(|_| ()),
        |it| {
            plays(it.s.folder(), &[(WISH, does)]);
            it.s.asks_first();
            it.s.say(WISH);
            it.s.until("its page", |s| !s.all(".inlay").is_empty() && !s.all(".crew-switch").is_empty());
            it.s.run(600.0);
            let wide = (it.s.rect(it.s.one(".inlay"))[2] * 2.0) as u32;
            let mut from = starts(|_| ());
            from.window.ui.set_viewport(it.wide, 900.0, 2.0);
            from.say(about);
            from.until("the page", |s| s.says(".answer").contains("at nine"));
            from.over_nothing();
            from.run(900.0);
            let ([x, y, ..], image) = (from.rect(from.one(".answer")), from.image());
            let dot = |n: u32| {
                let (left, down) = (n % wide, n / wide);
                if left < 48 || down < 32 || left > wide - 48 {
                    return Rgba8([255; 4]);
                }
                let [r, g, b, _] = image.pixel((x * 2.0) as u32 + left - 48, (y * 2.0) as u32 + down - 32).0;
                Rgba8([255 - r, 255 - g, 255 - b, 255])
            };
            let page: Vec<Rgba8> = (0..wide * HIGH * 2).map(dot).collect();
            // The engine makes its picture in the corner of a larger one.
            let all = nova_pages::SMALL_OUT_OF_SIGHT.0 as u32 * 2;
            let corner = |n: u32| (n % all < wide).then(|| page[(n / all * wide + n % all) as usize]);
            let sheet: Vec<_> = (0..all * HIGH * 2).map(|n| corner(n).unwrap_or(Rgba8([255; 4]))).collect();
            let mut bytes = vec![];
            stencil_image::encode_png(all, HIGH * 2, &sheet, &mut bytes).unwrap();
            super::tiny::tests::looks_like(&mut it.s, [wide as f32 / 2.0, HIGH as f32], &bytes);
            it.s.wheel(".talk-scroll", 1e6);
            it.s.run(600.0);
            super::tiny::tests::goes_up(&mut it.s, 160.0);
            it.s.press(".crew-switch");
            super::tiny::tests::comes_alive(&mut it.s, HIGH as f64);
            over_page(it, "1-list", &page, wide);
            std::fs::write(it.s.folder().join("go"), "").unwrap();
            it.s.until("it asks", |s| !s.all(".question").is_empty());
            over_page(it, "2-question", &page, wide);
            // The Nova before had no such line.
            if it.press(&["[data-does=minimize]"]) {
                // The list was open when the question came, so it is there again.
                over_page(it, "3-list-over-line", &page, wide);
            }
        },
    );
}

/// What the system shows: the window, and in its hole the page below it, that is so wide.
fn over_page(it: &mut Look, moment: &str, page: &[stencil_ui::color::Rgba8], wide: u32) {
    it.s.run(700.0);
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let [left, top, w, h] = it.s.rect(it.s.one(".inlay-hole")).map(|it| (it * 2.0).round() as i32);
    let mut shown = it.s.image();
    for (n, dot) in shown.pixels.iter_mut().enumerate() {
        let (x, y) = ((n as u32 % shown.width) as i32 - left, (n as u32 / shown.width) as i32 - top);
        if x < 0 || y < 0 || x >= w.min(wide as i32) || y >= h {
            continue;
        }
        let [r, g, b, there] = dot.0;
        let below = page.get((y as u32 * wide + x as u32) as usize).map_or([255; 4], |it| it.0);
        let mix = |over: u8, n: usize| {
            ((u32::from(over) * u32::from(there) + u32::from(below[n]) * (255 - u32::from(there))) / 255) as u8
        };
        *dot = stencil_ui::color::Rgba8([mix(r, 0), mix(g, 1), mix(b, 2), 255]);
    }
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{}-{moment}-{}-{}.png", it.entry, it.look, it.wide));
    stencil_image::write_png(&file, shown.width, shown.height, &shown.pixels).unwrap();
}

/// What Nova did for somebody, as one sees it after a press on "Done in …" under its last words (181).
#[test]
#[ignore = "pictures for the owner"]
fn what_nova_did() {
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        let of = s.window.nova.desk.nova().unwrap();
        crate::reach::come(&mut s.window.nova);
        s.run(400.0);
        let (rev, now) = (s.window.nova.desk.thing(of).map_or(0, |it| it.rev) + 1000, crate::nova::now());
        let said = |asked: &str, answer: &str| {
            let Down::Items { items, .. } = talk(of, rev, now, asked, answer) else { unreachable!() };
            items.into_iter().map(|it| it.body).collect::<Vec<_>>()
        };
        let words = |text: &str| Body::Words { text: text.into(), done: true };
        let read = |file: &str| {
            let (tool, state) = (nova_model::Tool::Read, nova_model::CallState::Done);
            Body::Call(nova_model::Call {
                tool,
                state,
                target: file.into(),
                result: "48 lines".into(),
                took: Some(900),
                ..nova_model::Call::default()
            })
        };
        let mut all = said(
            "What needs me today?",
            "Two things. The plumber wants to know if 4 o'clock works, and the tax office needs a form by Friday. Everything else can wait until Monday.",
        );
        all.extend(said(
            "Tell the plumber that 4 is fine.",
            "I wrote the reply. Click Send when it looks right. It says 4 o'clock is fine and your neighbor has the key.",
        ));
        all.extend(said("Were the three invoices from December paid?", "").into_iter().take(1));
        all.extend([
            words("I'll check the bank statement first, then each invoice."),
            read("bank/december.csv"),
            read("invoices/2026-118.pdf"),
            read("invoices/2026-121.pdf"),
            read("invoices/2026-124.pdf"),
            words("Yes, all three are paid. The last one, 2026-124 from Harbour Print, arrived on December 30."),
            Body::Ended(Ended { took: 41_000, ..Ended::default() }),
        ]);
        let item =
            |(body, n)| Item { id: ItemId::new(), thing: of, n, rev, at: now - MINUTE, run: None, stands: None, body };
        let items = all.into_iter().zip(1..).map(item).collect();
        s.window.nova.act(|d| d.hear(HERE, Down::Items { thing: of, rev, items, older: Some(false), anew: true }));
        s.run(2_000.0);
        s
    };
    each_of(&["night"], "181", makes, |it| {
        it.shot("1-before");
        let line = *it.s.all(".from-nova .told .took").last().unwrap();
        it.s.press_with(line, PointerButton::Primary);
        it.s.run(900.0);
        it.shot("2-pressed");
    });
}

/// 754, part 3: Nova gives two things away, one leaves and comes back, and reads what came of them.
#[test]
#[ignore = "pictures to look at"]
fn who_worked_for_nova() {
    const WISH: &str = "Find a hotel in Oslo for three nights with a pool, and see what I owe the tax office.";
    let makes = || {
        let mut s = starts(|_| ());
        talks(&mut s);
        s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
        s
    };
    let over = |s: &Screen, name: &str| {
        s.window.nova.desk.errands().iter().any(|it| {
            it.what == name && it.thing.and_then(|it| s.window.nova.desk.thing(it)).is_none_or(|it| !it.busy())
        })
    };
    each("754", makes, |it| {
        let away = it.s.window.nova.desk.front();
        let start = |name: &str, does: &str| format!("call start {}", json!({"name": name, "words": does}));
        let does = [
            start("Hotel in Oslo", "sleep 2500\nsay Fjord has a pool and takes 1,200 kroner a night."),
            start("Tax letter", "run read the letters\nhold\nsay 4,200 kroner, due on 15 April."),
            "say Two are on it. I tell you what they find.".into(),
        ];
        plays(it.s.folder(), &[(WISH, &does.join("\n"))]);
        let came = [
            "say Fjord is free on those nights and has a pool. It takes 1,200 kroner a night.",
            "say You owe the tax office 4,200 kroner, due on 15 April.",
        ];
        std::fs::write(it.s.folder().join("left"), came.join("\n")).unwrap();
        crate::reach::page(&mut it.s.window.nova);
        it.s.run(300.0);
        it.s.say(WISH);
        it.s.until("both are sent", |s| s.window.nova.desk.errands().len() == 2);
        it.s.until("its words", |s| s.says(".talk").contains("Two are on it"));
        it.shot("1-sent");
        it.s.window.nova.act(|d| d.go(away));
        it.shot("2-elsewhere");
        it.s.until("the first is done", |s| over(s, "Hotel in Oslo"));
        crate::reach::page(&mut it.s.window.nova);
        it.s.until("what came of it", |s| s.says(".talk").contains("Fjord is free"));
        it.shot("3-one-is-done");
        it.s.window.nova.act(|d| d.go(away));
        std::fs::write(it.s.folder().join("go"), "").unwrap();
        it.s.until("the other, too", |s| over(s, "Tax letter"));
        crate::reach::page(&mut it.s.window.nova);
        it.s.until("what came of that", |s| s.says(".talk").contains("You owe the tax office"));
        it.s.until("Nova rests", |s| s.window.nova.desk.errands().iter().all(|it| it.state.over()));
        it.shot("4-both-are-done");
    });
    // Those that its agent sends within its own program.
    each("754-own", makes, |it| {
        let away = it.s.window.nova.desk.front();
        let does = "help a asks Explore | Hotels in Oslo | Find three with a pool.\nhelp a behind\n\
                    help b asks Explore | Letters of the tax office | Find what is owed.\nhelp b behind\n\
                    help a read hotels.md\nsay Two are on it. I tell you what they find.\nhold\n\
                    help a done Fjord has a pool.\nhelp b done 4,200 kroner.\n\
                    say Fjord has a pool and is free. You owe 4,200 kroner, due on 15 April.";
        plays(it.s.folder(), &[(WISH, does)]);
        crate::reach::page(&mut it.s.window.nova);
        it.s.run(300.0);
        it.s.say(WISH);
        it.s.until("its words", |s| s.says(".talk").contains("Two are on it"));
        it.shot("1-sent");
        it.s.window.nova.act(|d| d.go(away));
        it.shot("2-elsewhere");
        std::fs::write(it.s.folder().join("go"), "").unwrap();
        crate::reach::page(&mut it.s.window.nova);
        it.s.until("what came of them", |s| s.says(".talk").contains("Fjord has a pool and is free"));
        let nova = it.s.window.nova.desk.nova().unwrap();
        it.s.until("Nova rests", |s| !s.window.nova.desk.paper(nova).works);
        it.shot("3-both-are-done");
    });
    // The same in an ordinary session.
    each("754-session", makes, |it| {
        let of = it.s.window.nova.here().unwrap();
        let does = "help a asks Explore | Hotels in Oslo | Find three with a pool.\nhelp a behind\n\
                    help b asks Explore | Letters of the tax office | Find what is owed.\nhelp b behind\n\
                    help a read hotels.md\nsay Two are on it. I tell you what they find.\nhold\n\
                    help a done Fjord has a pool.\nhelp b done 4,200 kroner.\n\
                    say Fjord has a pool and is free. You owe 4,200 kroner, due on 15 April.";
        it.s.say(does);
        it.s.until("its words", |s| s.says(".talk").contains("I tell you what they find."));
        it.shot("1-sent");
        std::fs::write(it.s.folder().join("go"), "").unwrap();
        it.s.until("what came of them", |s| {
            s.says(".row-answer").contains("You owe") && !s.window.nova.desk.paper(of).works
        });
        it.shot("2-both-are-done");
    });
}

/// 197: another session begins with all that was said in one. Before, its menu and its box had nothing for that.
#[test]
#[ignore = "pictures to look at"]
fn a_session_that_is_forked() {
    let asked = "The total on the receipt is one cent less than at the till. Find out why.";
    let more = "Try it with whole cents instead.";
    let third = "And what of the tax?";
    let plays = json!({
        third: "say First the rates.\nsleep 60000",
        asked: "called Receipt one cent off\nread src/till.ts, src/receipt.ts\nsay The receipt rounds every line and adds then. \
            The till adds first and rounds once.\\n\\nSo a receipt of three lines can be **one cent** lower. I can change it in one \
            place, and both ask it.",
        more: "called Count in whole cents\nedit src/till.ts round(sum(lines)) => sum(lines.map(cents)) / 100\nran npm test => 46 passed\n\
            say Both count in whole cents now, and nothing is rounded twice.",
    });
    let makes = || {
        let mut s = starts(|data| std::fs::write(data.join("plays.json"), plays.to_string()).unwrap());
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        let at = s.folder().join("Shop");
        std::fs::create_dir_all(at.join("src")).unwrap();
        std::fs::write(at.join("src/till.ts"), "export const total = lines => round(sum(lines))\n").unwrap();
        std::fs::write(at.join("src/receipt.ts"), "export const total = lines => sum(lines.map(round))\n").unwrap();
        let own = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com"];
        for args in [&["init", "-q", "-b", "main"][..], &["add", "."], &["commit", "-qm", "First"]] {
            assert!(Command::new("git").args(own).args(args).current_dir(&at).status().unwrap().success());
        }
        let first = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            let project = d.make_project(0, "Shop", Some(at.display().to_string()));
            d.choose_project(first, project);
        });
        s.say(asked);
        s.until("an answer", |s| s.says(".answer").contains("one place") && !s.window.nova.desk.paper(first).works);
        s
    };
    each("197-fork", makes, |it| {
        let first = it.s.window.nova.here().unwrap();
        it.shot("1-before");
        let tab = it.s.one(".tab.on");
        it.s.press_with(tab, PointerButton::Secondary);
        it.shot("2-menu");
        let line = it.s.all(".pop:not(.closing) .mi");
        let line = line.into_iter().find(|one| it.s.window.ui.text_content(*one).trim() == "Fork");
        it.escape();
        it.s.types("/fo");
        it.shot("3-typed");
        it.s.window.nova.act(|d| d.typed(first, ""));
        it.s.run(300.0);
        if line.is_none() {
            return;
        }
        it.s.say("/fork");
        it.s.until("the other one", |s| s.window.nova.here().is_some_and(|it| it != first));
        let new = it.s.window.nova.here().unwrap();
        it.s.until("its line", |s| !s.all(".forked-from").is_empty());
        assert_eq!(it.s.says(".forked-from"), "Forked from The total on the receipt", "it keeps all of it");
        it.shot("4-forked");
        if it.tells(&[".forked-from"]) {
            it.shot("5-under-the-pointer");
        }
        it.leaves();
        it.listed("6-list");
        let chooses = |it: &mut Look, says: &str| {
            let all = it.s.all(".pop:not(.closing) .mi");
            let line = all.into_iter().find(|one| it.s.window.ui.text_content(*one).trim() == says).unwrap();
            it.s.press_with(line, PointerButton::Primary);
        };
        let under = format!("#says-folder-{new}");
        assert!(it.press(&[&under]));
        it.shot("7-folder");
        chooses(it, "Same folder");
        it.s.until("the same folder", |s| s.says(".forked-from").contains("same folder"));
        it.shot("8-same-folder");
        assert!(it.press(&[&under]));
        it.s.run(400.0);
        chooses(it, "Separate copy");
        it.s.until("its copy", |s| !s.says(".forked-from").contains("same folder"));
        it.s.say(more);
        it.s.until("its answer", |s| {
            s.says(".answer").contains("rounded twice") && !s.window.nova.desk.paper(new).works
        });
        it.s.until("what it changed", |s| !s.all(".crew-switch").is_empty());
        it.s.run(1_500.0);
        it.shot("9-went-on");
        assert!(it.press(&[".crew-switch"]));
        it.shot("10-its-changes");
        it.escape();
        let tab = it.s.one(".tab.on");
        it.s.press_with(tab, PointerButton::Secondary);
        it.s.run(300.0);
        chooses(it, "Delete");
        it.shot("11-delete-asks");
        it.escape();
        it.s.run(600.0);
        it.s.window.nova.act_then_type(|d| d.go(nova_desk::View::Thing(first)));
        it.s.run(600.0);
        it.s.say(third);
        it.s.until("it works", |s| s.says(".answer").contains("First the rates"));
        it.s.say("/fork");
        it.s.until("a third one", |s| s.window.nova.here().is_some_and(|it| it != first && it != new));
        it.s.until("its line", |s| s.says(".forked-from").contains("while it was working"));
        assert!(!it.s.says(".forked-from").contains("summary"), "its copy goes up to the last finished turn");
        it.shot("12-while-it-worked");
    });
}

/// 755: what a press opens. Before, all of these stood in the middle of the window.
#[test]
#[ignore = "pictures to look at"]
fn what_a_press_opens() {
    let makes = || {
        let mut s = starts(|data| {
            letters(data);
            let mut all = six();
            let it = all.as_array_mut().unwrap().iter_mut().find(|it| it["name"] == "antigravity").unwrap();
            (it["sign_in"], it["says_who"]) = ("echo login".into(), false.into());
            agents(data, &all);
        });
        talks(&mut s);
        s
    };
    each_of(&["black", "night"], "755", makes, |it| {
        for (name, says) in [("1-folder", "Open folder"), ("2-import", crate::left::bring::NAME)] {
            it.list(true);
            assert!(it.press(&["#list-more"]));
            it.s.choose(says);
            it.shot(name);
            it.escape();
            it.escape();
        }
        it.opens(List::Connected);
        let row =
            it.s.all(".shop-line").into_iter().find(|row| it.s.window.ui.text_content(*row).contains("Antigravity"));
        let row = it.s.window.ui.attr(row.expect("its row"), "id").and_then(|it| it.text()).unwrap().into_owned();
        it.s.opens(&format!("#{row}"));
        it.s.run(500.0);
        assert!(it.press(&[&format!("#open-{row} [data-does=\"more\"]")]), "{}", it.s.says(".set, .pane.on"));
        it.shot("3-sign-out-0-menu");
        it.s.choose("Sign out");
        it.shot("3-sign-out-1-asks");
        it.escape();
        it.s.every();
        it.to(&["#connect-linear"]);
        assert!(it.press(&["#connect-linear"]));
        it.shot("4-connect");
        it.escape();
    });
}
