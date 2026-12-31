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
        let asks = helper("Bills of last week", Mark::Asks, "May I use the window \"Invoices\"?", on(None));
        let asks = Thing { rev: rev + 3, ..asks };
        let ask = json!({"ask": {
            "id": uuid::Uuid::from_u128(77),
            "kind": {"choice": {"options": [
                {"label": "Lend it", "note": ""},
                {"label": "Do not lend it", "note": ""},
            ], "many": false, "free": false}},
            "text": "May I use the window \"Invoices\"?",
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
                (_, 3) => "Waits for memory",
                _ => "Waits for memory, 1 before it",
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
