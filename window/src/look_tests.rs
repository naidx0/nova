//! What a person sees of each change, for a true before and after: the same data and the same presses, built in the version
//! before and in the newest. So this file asks only for what both have. Where the version before lacks a thing, a test goes
//! to where one would have looked for it, and takes that.
//!
//! It is a part of `pages`, for the browsers beside Nova can be made up nowhere else. In `pages/mod.rs`:
//! `#[cfg(test)] #[path = "../look_tests.rs"] mod look_tests;`
//!
//! `NOVA_PICTURES=<folder>` and `look_tests:: --ignored`. The names are entry, thing, moment, look and width.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use nova_brain::{Brain, Came};
use nova_desk::{HERE, Lines, Strip, View};
use nova_model::{
    Body, Down, Ended, Host, HostId, Item, ItemId, Kind, Mark, Ms, PROTOCOL, Row, Said, Sent, StartId, Thing, ThingId,
    Who, Work, Workspace, WorkspaceId,
};
use nova_pages::{Form, News};
use serde_json::{Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton, ScrollBlock};

use super::tests::{page, says};
use crate::control::{self, List};
use crate::nova::WALL;
use crate::tests::Screen;

const LOOKS: [&str; 2] = ["night", "black"];
const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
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
    for look in LOOKS {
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

    /// The sessions, where a narrow window shows them only when one asks.
    fn list(&mut self, moment: &str) {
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
fn starts(before: impl FnOnce(&Path)) -> Screen {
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
    it.s.key(Key::Char('i'), CTRL);
    it.s.run(500.0);
    if seen(&mut it.s, ".mail-one").is_none() {
        assert!(it.press(&["#control"]));
    }
    it.s.until("the letters", |s| s.all(".mail-one").len() == LETTERS.len());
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

fn agents(data: &Path, all: &Value) {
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
fn six() -> Value {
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
            "accounts": matches!(name, "claude" | "codex")})
    };
    all.map(one).into()
}

/// The six, three of whose models have answered already, and a session in front.
fn models() -> Screen {
    let mut s = starts(|_| ());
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
    });
}

/// 4: with which model a new session begins, where one takes it and in the settings.
#[test]
#[ignore = "pictures to look at"]
fn the_model_of_new_sessions() {
    each("04-new-sessions", models, |it| {
        assert!(it.press(&[".pane.on .box .model"]));
        let all = it.s.all(".models-all .model-one").into_iter();
        let other = all.clone().find(|one| it.s.window.ui.text_content(*one) == "GPT-6.2 Sol").expect("another model");
        it.s.press_with(other, PointerButton::Primary);
        it.shot("1-another-model");
        it.escape();
        it.opens(List::General);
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

/// 7: somebody is new here, with two other browsers.
#[test]
#[ignore = "pictures to look at"]
fn setting_up_this_computer() {
    let makes = || {
        let mut s = starts(|_| ());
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
        super::web(&mut s.window.nova).brings.home = Some(home);
        s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
        s
    };
    each("07-set-up", makes, |it| {
        it.shot("1-new-tab");
        assert!(it.press(&["#bring-first"]));
        it.shot("2-new-tab-menu");
        it.escape();
        it.opens(List::Connected);
        it.shot("3-connections");
        it.to(&["#setup-here", "#bring-over"]);
        assert!(it.press(&["#setup-here", "#bring-over"]));
        it.shot("4-connections-menu");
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
        it.list("1-refused-list");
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
        it.list("3-over-list");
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
        it.list("1-given-up-list");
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
        it.list("1-twelve-seconds-list");
    });
}

/// Sixty pictures a second by a clock of its own, so a busy computer changes nothing. With `ffmpeg` it is a film, else the
/// pictures lie there by their numbers, for `ffmpeg -framerate 60 -i <name>-%04d.png -pix_fmt yuv420p <name>.mp4`.
struct Film {
    s: Screen,
    name: &'static str,
    n: usize,
    to: Option<std::process::Child>,
}

impl Film {
    fn new(name: &'static str, mut s: Screen) -> Self {
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.window.ui.set_viewport(1200.0, 760.0, 2.0);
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
            "2400x1520",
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
        Self { s, name, n: 0, to }
    }

    fn rolls(&mut self, ms: f64) {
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
    fn taps(&mut self, node: NodeId) {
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
        if let Some(mut to) = self.to {
            drop(to.stdin.take());
            assert!(to.wait().unwrap().success(), "ffmpeg");
        }
    }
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
