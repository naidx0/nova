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
    Body, Decided, Decision, DecisionId, Down, Ended, Host, HostId, Item, ItemId, Job, JobId, JobKind, JobState, Kind, Mark, Ms, PROTOCOL, Port, Row, Said,
    Sent, StartId, Thing, ThingId, Who, Work, Workspace, WorkspaceId,
};
use nova_pages::{Form, News};
use serde_json::{Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton, ScrollBlock, ScrollPhase};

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
            walks(&mut Look { s, entry, look, wide });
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
        // Under the pointer: in the talk, and on its line in the list, small and with all three lines.
        assert!(it.tells(&[".talk-gone .gone", ".talk-gone"]));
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
        plays(
            it.s.folder(),
            &[
                (HONEY, "say The new honey is in the form, between the lemon and the lavender."),
                (JAR, "say The photo of the jar stands beside it, small enough for a phone."),
            ],
        );
        ahead(&it.s, 91 * MINUTE);
        // Whoever waits looks every five seconds.
        it.s.live(8_000.0, |_, _| ());
        it.shot("3-over");
        it.listed("3-over-list");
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
    }
}

/// What it is called, where it listens and the title there, and the number of the terminal that it runs in.
type Beside = (&'static str, Option<(u16, &'static str)>, Option<u128>);

/// What runs outside of a session. 0.0.10 does not know it.
fn beside(_: &mut Screen, _: &[Beside]) {}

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
/// session, and over the box of it. 0.0.10 says none of the numbers.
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
        s.window.nova.act(|d| {
            d.hear(HERE, Down::Jobs(jobs.to_vec()));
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

/// 20: under the name of a helper stands how it ran each time. The version before does not know that and leaves it out.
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
