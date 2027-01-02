//! What one added on one computer comes to the other with one press: what the person sees before it, what is ticked, what
//! goes over the line, and how all of it is taken away again.
#![allow(clippy::unwrap_used)]

use crate::world::{App, Engine, Rng};
use nova_desk::{
    HERE,
    carry::{Carrying, Fits, Head, Is, Next},
};
use nova_model::{
    carry::{AskCarry, Beside, Carried, Carries, Coming, Stays, Swapped, Ticked},
    servers::{AskServer, DoServer, Login, Plugin, Reach, Works},
    *,
};
use uuid::Uuid;

const MAC: usize = 0;
const DAY: Ms = 86_400_000;

fn carried(kind: Carries, key: &str) -> Carried {
    Carried {
        kind,
        key: key.into(),
        name: key.into(),
        about: String::new(),
        from: String::new(),
        does: vec![],
        wants: vec![],
        signs_in: false,
        starts: vec![],
        files: 0,
        off: false,
        value: None,
        at: None,
        stamp: Uuid::now_v7(),
        stays: None,
    }
}

fn setting(key: &str, value: &str) -> Carried {
    Carried { value: Some(value.into()), ..carried(Carries::Setting, key) }
}

fn missing(it: Carried) -> Coming {
    beside(it, Beside::Missing)
}

fn beside(it: Carried, beside: Beside) -> Coming {
    Coming { it, beside, here: None, decided: false }
}

struct Two {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl Two {
    fn new() -> Self {
        Self::with(2)
    }

    fn with(many: usize) -> Self {
        let mut all: Vec<_> =
            (7..).zip(["Mac", "Studio", "Attic"]).take(many).map(|(n, it)| Engine::new(it, n)).collect();
        all.iter_mut().for_each(|it| {
            it.calm = true;
            it.make_nova();
        });
        let mut two = Self { app: App::here(many, 1), all, rng: Rng(1) };
        two.rest();
        two
    }

    fn rest(&mut self) {
        loop {
            self.app.act(&mut self.all);
            let mut more = false;
            for at in 0..self.all.len() {
                more |= self.app.step(&mut self.all, at, &mut self.rng);
            }
            if !more {
                return;
            }
        }
    }

    /// Somebody comes by where it says what the other computers have, and this is there. What it said before, they had read.
    fn looks(&mut self, all: Vec<Coming>) {
        self.all[MAC].carries = Ok(all);
        let road = self.app.road(1);
        self.leaves();
        self.app.desk.carry_from(&road, fits(), false);
        self.rest();
    }

    /// It was in front of them for so many seconds, and they go somewhere else.
    fn looked(&mut self, long: f64) {
        self.app.desk.carry_reads(0.0);
        self.app.desk.carry_reads(long);
        self.app.desk.carry_seen(long);
    }

    fn leaves(&mut self) {
        self.looked(2.0);
    }

    fn brings(&mut self) -> Vec<(String, bool)> {
        let road = self.app.road(1);
        self.app.desk.carry_bring(&road, None)
    }

    /// Only these of them, as they stand there.
    fn picks(&mut self, keys: &[&str]) -> Vec<(String, bool)> {
        let road = self.app.road(1);
        let all: Vec<_> =
            self.now().lines().iter().filter(|it| keys.contains(&&*it.it.key)).map(|it| it.tick()).collect();
        self.app.desk.carry_bring(&road, Some(&all))
    }

    /// Its folder was put away, and it begins with an empty one.
    fn new_engine(&mut self) {
        self.app.cut(&mut self.all, MAC);
        self.all[MAC] = Engine::new("Mac", 9);
        self.all[MAC].calm = true;
        self.rest();
    }

    fn asked(&mut self) -> Vec<AskCarry> {
        std::mem::take(&mut self.all[MAC].carry_asked)
    }

    /// What each press asked for, by its keys.
    fn brought(&mut self) -> Vec<Vec<String>> {
        let brings = |it| if let AskCarry::Bring { all, .. } = it { Some(all) } else { None };
        let all = self.asked().into_iter().filter_map(brings);
        all.map(|all| all.into_iter().map(|it| it.key).collect()).collect()
    }

    fn now(&self) -> &Carrying {
        self.app.desk.carrying(&self.app.road(1)).unwrap()
    }

    fn says(&self, key: &str) -> String {
        self.app.desk.carry_says(self.now(), self.now().lines().iter().find(|it| it.it.key == key).unwrap())
    }

    /// The one line and its press. Nothing where it says nothing.
    fn line(&self) -> (String, Option<Next>) {
        self.app.desk.carry_line(&self.app.road(1)).map(|it| (it.words, it.next)).unwrap_or_default()
    }
}

fn fits() -> Fits {
    Fits { extends: true, offers: vec!["Dark Reader".into(), "Vimium".into()] }
}

fn bring(words: &str) -> (String, Option<Next>) {
    (words.into(), Some(Next::Bring))
}

/// One line says what is new there. What is here as well, what cannot come and what lets agents do more is not in it. Whoever
/// looks at all of it sees that by its kind, each with what one has to know before.
#[test]
fn one_line_says_what_is_new_there_and_the_list_says_all_of_it() {
    let mut two = Two::new();
    let now = two.app.now;
    let old = Carried { at: Some(now - 3 * DAY), ..carried(Carries::Skill, "tea") };
    let own = Carried { stays: Some("It contains a key: run.sh".into()), ..carried(Carries::Skill, "till") };
    two.looks(vec![
        missing(carried(Carries::Plugin, "lint")),
        missing(Carried { wants: vec!["TILL_KEY".into()], ..carried(Carries::Service, "till-api") }),
        missing(Carried { signs_in: true, ..carried(Carries::Service, "linear") }),
        beside(carried(Carries::Plugin, "same"), Beside::Same),
        missing(Carried { about: "Counts.\nAnd more.".into(), ..carried(Carries::Skill, "receipts") }),
        beside(old, Beside::Other(Some(now - 2 * 3_600_000))),
        beside(own.clone(), Beside::Stays(own.stays.unwrap())),
        missing(setting("frame", "black")),
        missing(setting("visits", "on")),
    ]);
    assert_eq!(two.line(), bring("3 plugins, 1 skill and 1 setting"));
    let heads = two.now().heads();
    let heads: Vec<_> = heads.iter().map(|it| (it.0, it.1.iter().map(|it| &*it.it.key).collect::<Vec<_>>())).collect();
    assert_eq!(
        heads,
        [
            (Head::Plugins, vec!["linear", "lint", "till-api"]),
            (Head::Skills, vec!["receipts"]),
            (Head::Settings, vec!["frame"]),
            (Head::More, vec!["visits"]),
            (Head::Stays, vec!["tea", "till"]),
        ]
    );
    assert_eq!((Head::More.says(), Head::Stays.says()), ("Agent permissions", "Not imported"));
    assert_eq!(two.says("till-api"), "Needs its key here");
    assert_eq!(two.says("linear"), "Sign in here afterwards");
    assert_eq!(two.says("receipts"), "Counts.");
    assert_eq!(two.says("till"), "It contains a key: run.sh");
    assert_eq!(two.says("tea"), "Different here");
    assert_eq!(two.says("frame"), "Here: Night. Studio: Ultra black.");
    // Nothing was asked for but the list.
    assert!(matches!(&two.asked()[..], [AskCarry::From { .. }]));
    // A few are said by their names.
    two.looks(vec![missing(carried(Carries::Skill, "stock")), missing(carried(Carries::Service, "Linear"))]);
    assert_eq!(two.line(), bring("Linear and stock"));
}

/// Whoever chooses reads of each what it starts, calls or reads, before it comes.
#[test]
fn whoever_chooses_reads_what_a_thing_starts_and_reads() {
    let mut two = Two::new();
    let all = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let starts = |words: &[&str]| vec![Reach::Program { command: words[0].into(), args: all(&words[1..]) }];
    let calls = |address: &str| vec![Reach::Address(address.into())];
    let parts = ["Skill /tidy", "Server rules: npx rules --all", "SessionStart: echo fetch-the-rules"];
    two.looks(vec![
        missing(Carried {
            does: all(&parts),
            starts: starts(&["npx", "rules", "--all"]),
            ..carried(Carries::Plugin, "lint")
        }),
        missing(Carried {
            starts: calls("https://mcp.linear.example/sse?team=7"),
            signs_in: true,
            ..carried(Carries::Service, "linear")
        }),
        missing(Carried { starts: starts(&["stock", "serve"]), ..carried(Carries::Service, "stock") }),
        missing(Carried { does: all(&["bin/pack.sh"]), ..carried(Carries::Skill, "pack") }),
        missing(Carried { does: all(&["a.sh", "b.sh", "c.sh", "d.sh", "e.sh"]), ..carried(Carries::Skill, "tools") }),
        missing(carried(Carries::Skill, "tea")),
        missing(Carried {
            does: all(&["Can read and change all websites you visit."]),
            ..carried(Carries::Extension, "Vimium")
        }),
        missing(setting("frame", "black")),
    ]);
    let does = |key: &str| two.now().lines().iter().find(|it| it.it.key == key).unwrap().does();
    for (key, says) in [
        ("lint", "Runs echo fetch-the-rules in each new session. Runs npx rules --all for agents."),
        ("linear", "Connects to mcp.linear.example."),
        ("stock", "Runs stock serve for agents."),
        ("pack", "Agents can run its bin/pack.sh."),
        ("tools", "Agents can run its 5 programs."),
        ("tea", ""),
        ("Vimium", "Can read and change all websites you visit."),
        ("frame", ""),
    ] {
        assert_eq!(does(key), says, "{key}");
    }
}

/// What one brought is here, so it is no news at the next visit, also after the person took it away again, and also where
/// another computer has it. The same is so for what is on both already, and for what the person did not want.
#[test]
fn what_is_settled_is_not_offered_again() {
    let mut two = Two::new();
    let all = || ["stock", "soup", "tea", "jam"].map(|it| missing(carried(Carries::Skill, it))).to_vec();
    two.looks(all());
    assert_eq!(two.line(), bring("4 skills"));
    // One of them is left out, and the rest comes.
    two.picks(&["stock", "soup", "jam"]);
    let jam = two.now().lines().iter().find(|it| it.it.key == "tea").unwrap().tick();
    let road = two.app.road(1);
    two.app.desk.carry_leaves(&road, vec![jam]);
    two.rest();
    assert_eq!(two.brought(), [["jam", "soup", "stock"]]);
    assert_eq!(two.line(), ("Imported jam, soup and stock".into(), Some(Next::Back)));
    two.leaves();
    assert_eq!(two.line(), (String::new(), None), "it was seen");
    // The person threw them away here, so they are missing. Nobody offers them, and the one that is new stands alone.
    two.looks(all());
    assert_eq!(two.line(), (String::new(), None));
    two.looks(all().into_iter().chain([missing(carried(Carries::Skill, "rice"))]).collect());
    assert_eq!(two.line(), bring("rice"));
    // What both have needs no press for that.
    let both = beside(carried(Carries::Skill, "salt"), Beside::Same);
    let other = beside(carried(Carries::Plugin, "lint"), Beside::Other(None));
    two.looks(vec![both, other]);
    two.looks(vec![missing(carried(Carries::Skill, "salt")), missing(carried(Carries::Plugin, "lint"))]);
    assert_eq!(two.line(), (String::new(), None));
    // Whoever wants one of them all the same finds it in the list, and it comes.
    two.picks(&["salt"]);
    two.rest();
    assert_eq!(two.line().0, "Imported salt");
    // A start of the window knows it, and so does the other window of this computer.
    let kept = two.app.disk["settled-carried"].clone();
    two.app.close_and_open(&mut two.all);
    two.rest();
    two.looks(all());
    assert_eq!(two.line(), (String::new(), None));
    let mut other = Two::new();
    other.looks(all());
    let own = Ticked { kind: Carries::Extension, key: "Own".into(), stamp: Uuid::nil(), over: None };
    let road = other.app.road(1);
    other.app.desk.carry_leaves(&road, vec![own]);
    let whole = other.app.desk.hear_shared("settled-carried", &kept);
    assert_eq!(other.line(), (String::new(), None));
    assert!(String::from_utf8(whole).unwrap().contains("Own"), "what this one settled stays");
}

/// What is here and different, and what cannot come, does not come whatever is asked for.
#[test]
fn nothing_that_is_here_can_be_brought() {
    let mut two = Two::new();
    let stays = Beside::Stays("tea-brew is not on this computer".into());
    two.looks(vec![
        beside(carried(Carries::Skill, "tea"), Beside::Other(None)),
        beside(carried(Carries::Plugin, "brew"), stays),
        missing(carried(Carries::Skill, "receipts")),
    ]);
    two.picks(&["tea", "brew"]);
    two.rest();
    assert!(two.brought().is_empty());
    assert_eq!(
        (&two.now().is, two.line()),
        (&Is::There, bring("receipts")),
        "there was nothing to bring, so there is no press"
    );
    // As the person saw it: this one is another one since.
    let seen = two.now().lines().iter().map(|it| it.tick()).collect::<Vec<_>>();
    two.looks(vec![missing(carried(Carries::Skill, "receipts"))]);
    let road = two.app.road(1);
    two.app.desk.carry_bring(&road, Some(&seen));
    two.rest();
    assert!(two.brought().is_empty());
    assert_eq!(two.line(), bring("receipts"));
}

/// Settings that let agents do more stand by themselves. No press for all takes one of them along.
#[test]
fn what_lets_agents_do_more_comes_only_when_it_is_picked() {
    let mut two = Two::new();
    let more = || vec![missing(setting("visits", "on")), missing(setting("sign-ins", "everywhere"))];
    two.looks(more());
    assert_eq!(two.line(), (String::new(), None));
    two.brings();
    let now = |two: &Two, key: &str| two.app.desk.setting(key).unwrap().now;
    assert_eq!(now(&two, "visits"), "off");
    two.looks(more().into_iter().chain([missing(setting("size", "125"))]).collect());
    assert_eq!(two.line(), bring("Interface size (%)"));
    two.brings();
    assert_eq!((now(&two, "size"), now(&two, "visits")), ("125".into(), "off".into()));
    two.looks(more());
    two.picks(&["visits"]);
    assert_eq!((now(&two, "visits"), now(&two, "sign-ins")), ("on".into(), "ask".into()), "only by its own");
    two.looks(vec![missing(setting("sign-ins", "never"))]);
    assert!(two.line().1 == Some(Next::Bring), "this one lets them do less: {:?}", two.line());
}

/// Another one was set here: both stand there, and it is not offered.
#[test]
fn a_setting_that_is_different_says_both() {
    let mut two = Two::new();
    two.looks(vec![beside(setting("slim", "on"), Beside::Other(Some(two.app.now - 3_600_000)))]);
    assert_eq!(two.says("slim"), "Here: Off. Studio: On.");
    assert_eq!(two.line(), (String::new(), None));
}

/// How clear the glass is comes as it was pulled there, also between the two that have a name.
#[test]
fn how_clear_the_glass_is_comes_along() {
    for (value, now) in [("tinted", "tinted"), ("40% tinted", "40% tinted")] {
        let mut two = Two::new();
        two.looks(vec![missing(setting("glass", value))]);
        assert_eq!(two.line(), bring("Glass"), "{value}");
        two.brings();
        assert_eq!(two.app.desk.setting("glass").unwrap().now, now);
    }
    let mut two = Two::new();
    two.looks(vec![missing(setting("glass", "900"))]);
    assert_eq!(two.says("glass"), "This version of Nova doesn't have this setting");
}

/// Only what this Nova knows, by its own words. What each computer has for itself never comes.
#[test]
fn a_setting_that_this_nova_does_not_know_stays() {
    let mut two = Two::new();
    two.looks(vec![
        missing(setting("frame", "black")),
        missing(setting("frame-of-tomorrow", "x")),
        missing(setting("size", "7000")),
        missing(setting("agents-may", "bypass")),
        missing(setting("begins-with", "Codex")),
        missing(setting("search-with", "https://find.example/?token=abc&q=%s")),
    ]);
    assert_eq!(two.line(), bring("Theme"));
    assert_eq!(two.says("agents-may"), "This version of Nova doesn't have this setting");
    for (way, comes) in [
        ("https://find.example/?q=%s", true),
        ("https://find.example/search/%s", true),
        ("Kagi", true),
        ("https://find.example/a81f09c2/?q=%s", false),
        ("https://me@find.example/?q=%s", false),
        ("https://find.example/?q=%s#key", false),
        ("no address", false),
    ] {
        two.looks(vec![missing(setting("search-with", way))]);
        assert_eq!(two.line().1.is_some(), comes, "{way}");
    }
}

/// An extension comes from its maker, so this Nova has to know where.
#[test]
fn an_extension_comes_only_when_this_computer_can_have_it() {
    let mut two = Two::new();
    let list = || vec![missing(carried(Carries::Extension, "Vimium")), missing(carried(Carries::Extension, "Own"))];
    two.looks(list());
    assert_eq!(two.line(), bring("Vimium"));
    assert_eq!(two.says("Own"), "Not offered in this version of Nova. Add it from its file");
    let road = two.app.road(1);
    two.app.desk.carry_from(&road, Fits { extends: false, offers: vec!["Vimium".into()] }, false);
    two.rest();
    assert_eq!(two.line(), (String::new(), None));
    assert_eq!(two.says("Vimium"), "Extensions don't work on this computer");
}

/// The one press: all that is new, by the stamp that the person saw. What does not come says why, keeps no other back, and is
/// offered again.
#[test]
fn one_press_brings_what_is_new_and_nothing_else() {
    let mut two = Two::new();
    let (lint, tea) = (carried(Carries::Plugin, "lint"), carried(Carries::Skill, "tea"));
    two.all[MAC].carry_fails = vec![("tea".into(), "It changed on Studio since you looked".into())];
    let all = vec![
        missing(lint.clone()),
        missing(tea.clone()),
        missing(carried(Carries::Extension, "Vimium")),
        missing(setting("frame", "black")),
        missing(setting("lines", "3")),
    ];
    two.looks(all.clone());
    two.asked();
    let frame = |two: &Two| two.app.desk.setting("frame").unwrap().now;
    assert_eq!(frame(&two), "night");
    assert_eq!(two.brings(), [("Vimium".to_owned(), true)], "the window gets these from their maker");
    assert_eq!(two.line(), ("Importing lint, tea and Vimium".into(), None));
    // A second press while it comes does nothing, and no look throws it away.
    assert_eq!(two.brings(), Vec::<(String, bool)>::new());
    two.looks(vec![]);
    let asked = two.asked();
    let [AskCarry::Bring { road, all: brings }] = &asked[..] else { panic!("{asked:?}") };
    assert_eq!(*road, two.app.road(1));
    let brings: Vec<_> = brings.iter().map(|it| (it.kind, &*it.key, it.stamp)).collect();
    assert_eq!(brings, [(Carries::Plugin, "lint", lint.stamp), (Carries::Skill, "tea", tea.stamp)]);
    assert_eq!((frame(&two), two.app.desk.setting("lines").unwrap().now), ("black".into(), "3".into()));
    assert_eq!(two.line(), ("Importing Vimium".into(), None), "one is still on its way");
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, None);
    let says = "Imported 4 items. Couldn't import tea. It changed on Studio since you looked.";
    assert_eq!(two.line(), (says.into(), Some(Next::Again)));
    let road = two.app.road(1);
    two.all[MAC].carries = Ok(all);
    two.app.desk.carry_from(&road, fits(), true);
    assert_eq!(two.line(), ("Searching".into(), None));
    two.rest();
    assert_eq!(two.line(), bring("tea"));
}

/// Whoever presses reads first what stands there. An answer to a look from before that does not change what comes.
#[test]
fn a_look_that_ends_after_the_press_changes_nothing_of_it() {
    let mut two = Two::new();
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    let road = two.app.road(1);
    two.all[MAC].carries = Ok(vec![missing(carried(Carries::Skill, "rice"))]);
    two.app.desk.carry_from(&road, fits(), false);
    assert_eq!(two.line(), bring("tea"), "what is known stands there until the answer comes");
    two.brings();
    two.rest();
    assert_eq!(two.line().0, "Imported tea");
}

/// Two other computers: each has its own line, and what came from one is no news of the other.
#[test]
fn each_computer_has_a_line_of_its_own() {
    let mut two = Two::with(3);
    let all = || vec![missing(carried(Carries::Skill, "tea")), missing(carried(Carries::Skill, "rice"))];
    two.all[MAC].carry_waits = vec!["rice".into()];
    two.looks(all());
    let third = two.app.road(2);
    two.app.desk.carry_from(&third, fits(), false);
    two.rest();
    let says = |two: &Two| two.app.desk.carry_line(&third).map(|it| it.words);
    assert_eq!((two.line(), says(&two)), (bring("rice and tea"), Some("rice and tea".into())));
    two.brings();
    two.rest();
    assert_eq!(two.line().0, "Imported tea, importing rice when Studio is back online");
    assert_eq!(says(&two).as_deref(), Some("rice"));
    two.app.desk.carry_bring(&third, None);
    assert_eq!(says(&two).as_deref(), Some("Importing rice"), "the other one waits all the same");
    assert!(two.line().0.starts_with("Imported tea"));
}

/// The Studio goes away in the middle. What is here stays, the rest waits for it, and comes when it is back.
#[test]
fn the_rest_waits_for_a_computer_that_went_away_and_comes_when_it_is_back() {
    let mut two = Two::new();
    let all = |more: &str| vec![missing(carried(Carries::Plugin, "lint")), missing(carried(Carries::Skill, more))];
    two.all[MAC].carry_waits = vec!["tea".into()];
    two.looks(all("tea"));
    two.brings();
    two.rest();
    assert_eq!(two.line(), ("Imported lint, importing tea when Studio is back online".into(), Some(Next::Cancel)));
    assert_eq!(two.brought(), [["lint", "tea"]]);
    let road = two.app.road(1);

    // It is seen away and comes back: only the rest is asked for, by the same stamp. Nobody has to look at it for that.
    two.leaves();
    two.app.cut(&mut two.all, 1);
    two.app.act(&mut two.all);
    assert!(two.brought().is_empty());
    assert!(two.line().0.ends_with("when Studio is back online"), "{:?}", two.line());
    two.all[MAC].carry_waits.clear();
    two.rest();
    assert_eq!(two.line(), ("Imported lint and tea".into(), Some(Next::Back)));
    assert_eq!(two.brought(), [["tea"]]);
    assert_eq!(two.app.desk.carried(&road), Some(2), "it is one press");

    // One that takes this computer no more is not waited for.
    two.all[MAC].carry_waits = vec!["rice".into()];
    two.looks(vec![missing(carried(Carries::Plugin, "milk")), missing(carried(Carries::Skill, "rice"))]);
    two.brings();
    two.rest();
    assert_eq!(two.now().is, Is::Waits);
    two.app.desk.hear(&road, Down::Bye { words: NO_ENTRY.into() });
    two.app.act(&mut two.all);
    assert_eq!(two.line(), (format!("Imported milk. Couldn't import rice. {NO_ENTRY}"), Some(Next::Again)));
    two.app.cut(&mut two.all, 1);
    two.rest();

    // Who cancels it wants no more of it now, and it is offered as before.
    two.looks(vec![missing(carried(Carries::Plugin, "salt")), missing(carried(Carries::Skill, "rice"))]);
    two.brings();
    two.rest();
    assert_eq!(two.now().is, Is::Waits);
    two.app.desk.carry_shut(&road);
    assert_eq!(two.line(), bring("rice"));
    two.brought();
    two.app.cut(&mut two.all, 1);
    two.app.act(&mut two.all);
    assert_eq!(two.line(), (String::new(), None), "nobody can bring it from a computer that is away");
    two.rest();
    assert!(two.brought().is_empty());
    assert_eq!(two.app.desk.carried(&road), Some(1));
}

/// Somebody presses and goes on with something else. What came of it is said when they come back, until they have read it.
#[test]
fn what_came_is_said_until_somebody_has_read_it() {
    let mut two = Two::new();
    let road = two.app.road(1);
    let vimium = || missing(carried(Carries::Extension, "Vimium"));
    two.looks(vec![missing(carried(Carries::Skill, "tea")), vimium()]);
    two.brings();
    two.leaves();
    two.rest();
    let why = || Some("Vimium is no longer available from its developer.".to_owned());
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, why());
    let says = ("Imported tea. Vimium is no longer available from its developer.".to_owned(), Some(Next::Again));
    assert_eq!(two.line(), says);
    // They come back to it, and nobody throws it away for a new look.
    two.all[MAC].carries = Ok(vec![vimium()]);
    two.app.desk.carry_from(&road, fits(), false);
    two.rest();
    assert_eq!(two.line(), says);
    // It was not in front of them so far.
    two.app.desk.carry_seen(60.0);
    assert_eq!(two.line(), says);
    // Nobody reads that in a moment, and two moments are no longer look.
    two.looked(0.5);
    assert_eq!(two.line(), says);
    two.app.desk.carry_reads(60.0);
    two.app.desk.carry_seen(60.5);
    assert_eq!(two.line(), says);
    two.app.desk.carry_reads(70.0);
    two.app.desk.carry_reads(75.0);
    assert_eq!(two.line(), says, "it stands there as long as they look at it");
    two.app.desk.carry_seen(75.0);
    assert_eq!(two.line(), (String::new(), None));
    two.app.desk.carry_from(&road, fits(), false);
    two.rest();
    assert_eq!(two.line(), bring("Vimium"));
    // A press looks anew, also where nobody has read it so far.
    two.brings();
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, why());
    two.app.desk.carry_from(&road, fits(), true);
    two.rest();
    assert_eq!(two.line(), bring("Vimium"));
}

/// Each that did not come says why, and its name stands there once. The same reason is said once for all that have it.
#[test]
fn each_that_did_not_come_says_why() {
    let mut two = Two::new();
    let road = two.app.road(1);
    for (why, says) in [
        (
            [
                "Dark Reader is no longer available from its developer.",
                "Vimium did not come: its maker isn't responding.",
            ],
            "Dark Reader is no longer available from its developer. Vimium did not come: its maker isn't responding.",
        ),
        (["Already added"; 2], "Couldn't import Dark Reader and Vimium. Already added."),
    ] {
        let all = ["Dark Reader", "Vimium"];
        two.looks(all.map(|it| missing(carried(Carries::Extension, it))).into());
        two.brings();
        for (name, why) in all.into_iter().zip(why) {
            two.app.desk.carry_came(&road, Carries::Extension, name, None, Some(why.into()));
        }
        assert_eq!(two.line(), (says.into(), Some(Next::Again)));
    }
    two.looks(vec![missing(carried(Carries::Extension, "Vimium"))]);
    two.brings();
    let why = "Vimium did not come: its maker isn't responding.";
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, Some(why.into()));
    assert_eq!(two.line(), (why.into(), Some(Next::Again)));
}

/// A look that nobody asked for says nothing when it goes wrong. After a press one hears it, and never waits for ever.
#[test]
fn what_goes_wrong_is_said_to_whoever_pressed() {
    let mut two = Two::new();
    let words = "The other computer didn't respond. It may need a Nova update.";
    let road = two.app.road(1);
    let no = || Err(No { code: NoCode::Failed, words: words.into() });
    two.all[MAC].carries = no();
    two.app.desk.carry_from(&road, fits(), false);
    two.rest();
    assert_eq!((&two.now().is, two.line()), (&Is::No(words.into()), (String::new(), None)));
    two.app.desk.carry_from(&road, fits(), true);
    two.rest();
    assert_eq!(two.line(), (words.into(), Some(Next::Again)));
    two.all[MAC].carries = Ok(vec![]);
    two.app.desk.carry_from(&road, fits(), true);
    two.rest();
    assert_eq!(two.line(), ("Nothing new".into(), None));
    // What is known stays when the next look goes wrong and nobody asked for it.
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    two.all[MAC].carries = no();
    two.app.desk.carry_from(&road, fits(), false);
    two.rest();
    assert_eq!(two.line(), bring("tea"));
    // The engine here goes away in the middle: nobody waits for ever.
    two.brings();
    two.new_engine();
    assert_eq!(two.line(), ("Couldn't import tea. Connection lost.".into(), Some(Next::Again)));
    two.app.cut(&mut two.all, MAC);
    two.app.desk.carry_from(&road, fits(), true);
    assert_eq!(two.line(), ("Nova isn't responding".into(), Some(Next::Again)), "there is nobody to ask");
}

/// The engine here makes its line anew, as when a new Nova begins. It is asked all the same, and answers when it is back.
#[test]
fn a_look_while_the_line_is_made_anew_waits_for_it() {
    let mut two = Two::new();
    let (home, road) = (two.app.road(MAC), two.app.road(1));
    two.app.desk.hear(&home, nova_model::Down::Bye { words: nova_model::COMING.into() });
    two.app.desk.carry_from(&road, fits(), true);
    assert_eq!(two.line(), ("Searching".into(), None));
}

/// The other computer, or a room of somebody else, is never this one, and an unknown road asks nobody.
#[test]
fn only_from_another_own_computer() {
    let mut two = Two::new();
    for road in [HERE, "nowhere"] {
        two.app.desk.carry_from(road, fits(), true);
        assert!(two.app.desk.carrying(road).is_none(), "{road}");
    }
    two.rest();
    assert!(two.asked().is_empty());
}

fn server(id: Uuid, name: &str, login: Option<Login>, keys: &[&str], works: Works) -> Server {
    let made = json(id, name);
    Server { login, keys: keys.iter().map(|it| (*it).into()).collect(), works, ..made }
}

fn json(id: Uuid, name: &str) -> Server {
    let reach = Reach::Address(format!("https://{name}.example/mcp"));
    serde_json::from_value(serde_json::json!({
        "id": id, "rev": 0, "made": 1, "name": name, "reach": reach, "on": true, "works": Works::Yes
    }))
    .unwrap()
}

/// One press takes away what came, also after a start of the window, for thirty days. A skill goes where all skills go.
#[test]
fn one_press_takes_away_again_what_came() {
    let mut two = Two::new();
    two.looks(vec![
        missing(carried(Carries::Plugin, "lint")),
        missing(carried(Carries::Service, "fruit")),
        missing(carried(Carries::Service, "signed")),
        missing(carried(Carries::Skill, "tea")),
        missing(carried(Carries::Extension, "Vimium")),
        missing(setting("frame", "black")),
        missing(setting("lines", "3")),
    ]);
    two.brings();
    let (road, vimium) = (two.app.road(1), Uuid::now_v7());
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", Some(vimium), None);
    two.rest();
    // As it lies on the disk, for a start of the window has to know it.
    let of = |two: &Two, name: &str| -> Uuid {
        let kept: serde_json::Value = serde_json::from_slice(&two.app.disk["carried"]).unwrap();
        let one = kept[0]["all"].as_array().unwrap().iter().find(|it| it["key"] == name).unwrap();
        one["id"].as_str().unwrap().parse().unwrap()
    };
    let (lint, fruit, signed) = (of(&two, "lint"), of(&two, "fruit"), of(&two, "signed"));
    two.all[MAC].plugins =
        vec![Plugin { id: lint, name: "lint".into(), parts: vec![], defaults: 0, issue: None, servers: vec![] }];
    two.all[MAC].space("Shop");
    let rows = vec![
        Row::Server(server(fruit, "fruit", None, &[], Works::Yes)),
        // The person signed in there since.
        Row::Server(server(signed, "signed", Some(Login::Saved), &[], Works::Yes)),
    ];
    two.all[MAC].write(rows, vec![]);
    two.app.desk.ask_server(AskServer::Plugins);
    // One setting they changed again since, so it is theirs.
    assert!(two.app.desk.set("lines", "1"));
    two.rest();
    two.app.close_and_open(&mut two.all);
    two.rest();
    assert_eq!(two.app.desk.carried(&road), Some(7));
    two.app.ups.clear();
    assert_eq!(two.app.desk.carry_back(&road, &[Uuid::now_v7(), vimium]), [vimium]);
    two.app.act(&mut two.all);
    let removes =
        |up: &Up| matches!(up, Up::Get { get: Get::Server(AskServer::RemovePlugin { id }), .. } if *id == lint);
    assert!(two.app.ups.iter().any(removes));
    let ups = format!("{:?}", two.app.ups);
    assert!(ups.contains(&format!("{:?}", DoServer::Drop { id: ServerId(fruit) })), "{ups}");
    assert!(!ups.contains(&format!("{signed}")), "{ups}");
    assert!(ups.contains("RemoveSkill") && ups.contains("Home(\"tea\")"), "{ups}");
    let now = |key: &str| two.app.desk.setting(key).unwrap().now;
    assert_eq!((now("frame"), now("lines")), ("night".into(), "1".into()));
    // Only what went is said to be gone, and that once the last of it is.
    let stays = [
        "Lines per session wasn't removed: you changed it here.",
        "signed wasn't removed: you've signed in to it here.",
    ];
    assert_eq!(two.app.notes, stays);
    two.rest();
    assert_eq!(two.app.notes, [stays[0], stays[1], "5 items were removed here. Still on Studio."]);
    assert_eq!(two.app.desk.carried(&road), None);
    assert_eq!(two.line(), (String::new(), None));
    assert_eq!(two.app.desk.carry_back(&road, &[vimium]), Vec::<Uuid>::new());
}

/// A skill that the person made their own since stays. Only the engine sees that, so it gets the stamp with which it came.
#[test]
fn a_skill_that_one_changed_since_stays_and_nobody_says_that_it_went() {
    let mut two = Two::new();
    let road = two.app.road(1);
    let (rice, tea) = (carried(Carries::Skill, "rice"), carried(Carries::Skill, "tea"));
    let came = [("rice".to_owned(), Some(rice.stamp)), ("tea".to_owned(), Some(tea.stamp))];
    two.looks(vec![missing(rice), missing(tea)]);
    two.brings();
    two.rest();
    two.app.close_and_open(&mut two.all);
    two.rest();
    two.all[MAC].skills_changed = vec!["tea".into()];
    two.app.ups.clear();
    two.app.desk.carry_back(&road, &[]);
    two.app.act(&mut two.all);
    let goes = |up: &Up| match up {
        Up::Do(Do { act: Act::RemoveSkill { skill: SkillId::Home(key), is, .. }, .. }) => Some((key.clone(), *is)),
        _ => None,
    };
    assert_eq!(two.app.ups.iter().filter_map(goes).collect::<Vec<_>>(), came);
    assert_eq!(two.app.notes, Vec::<String>::new(), "nobody knows yet");
    two.rest();
    let says = ["tea wasn't deleted because you changed it here.", "rice was removed here. Still on Studio."];
    assert_eq!(two.app.notes, says);
}

/// A look that is faster than the engine finds what goes still here. Once it has gone there is another look, so whoever took it
/// back can choose it again.
#[test]
fn what_one_took_back_can_be_chosen_again_once_it_has_gone() {
    let mut two = Two::new();
    let (road, tea) = (two.app.road(1), || missing(carried(Carries::Skill, "tea")));
    two.looks(vec![tea()]);
    two.brings();
    two.rest();
    two.asked();
    two.app.desk.carry_back(&road, &[]);
    two.app.desk.carry_from(&road, fits(), false);
    two.all[MAC].carries = Ok(vec![]);
    while two.all[MAC].carry_asked.is_empty() {
        two.app.act(&mut two.all);
        two.app.step(&mut two.all, MAC, &mut two.rng);
    }
    two.all[MAC].carries = Ok(vec![tea()]);
    two.rest();
    assert_eq!(two.app.notes, ["tea was removed here. Still on Studio."]);
    assert_eq!(two.now().lines().iter().map(|it| &*it.it.key).collect::<Vec<_>>(), ["tea"]);
    assert_eq!(two.line(), (String::new(), None), "and it is no news");
}

/// What the person took away themselves is not there any more, so it does not go a second time.
#[test]
fn what_one_took_away_oneself_is_not_said_to_go_again() {
    let mut two = Two::new();
    let road = two.app.road(1);
    two.looks(vec![missing(carried(Carries::Plugin, "lint")), missing(setting("frame", "black"))]);
    two.brings();
    two.rest();
    two.app.ups.clear();
    // No plugin is here by now, as the engine says.
    two.app.desk.carry_back(&road, &[]);
    two.rest();
    let removes = |up: &Up| matches!(up, Up::Get { get: Get::Server(AskServer::RemovePlugin { .. }), .. });
    assert!(!two.app.ups.iter().any(removes));
    assert_eq!(two.app.notes, ["Theme was removed here. Still on Studio."]);
}

/// Two computers have the same one, and the person presses at both. It belongs to the press that brought it.
#[test]
fn an_extension_belongs_to_the_press_that_asked_for_it() {
    let mut two = Two::with(3);
    let [studio, attic] = [1, 2].map(|at| two.app.road(at));
    two.all[MAC].carries = Ok(vec![missing(carried(Carries::Extension, "Vimium"))]);
    for road in [&studio, &attic] {
        two.app.desk.carry_from(road, fits(), false);
    }
    two.rest();
    for road in [&attic, &studio] {
        assert_eq!(two.app.desk.carry_bring(road, None), [("Vimium".to_owned(), true)]);
    }
    let line = |two: &Two, road: &str| two.app.desk.carry_line(road).unwrap().words;
    let id = Uuid::now_v7();
    two.app.desk.carry_came(&attic, Carries::Extension, "Vimium", Some(id), None);
    assert_eq!([line(&two, &attic), line(&two, &studio)], ["Imported Vimium", "Importing Vimium"]);
    two.app.desk.carry_came(&studio, Carries::Extension, "Vimium", None, Some("Already added".into()));
    assert_eq!(line(&two, &studio), "Couldn't import Vimium. Already added.");
    assert_eq!(two.app.desk.carried(&studio), None);
    assert_eq!(two.app.desk.carry_back(&attic, &[id]), [id]);
}

/// While one chooses, the other computer can say anew what it has. What is another one by then is not what they said yes to:
/// it stays there, and they hear of it.
#[test]
fn what_changed_while_one_chose_does_not_come_and_one_hears_of_it() {
    let mut two = Two::new();
    let road = two.app.road(1);
    let rice = carried(Carries::Skill, "rice");
    two.looks(vec![missing(rice.clone()), missing(carried(Carries::Skill, "tea")), missing(setting("frame", "black"))]);
    let ticks: Vec<_> = two.now().lines().iter().map(|it| it.tick()).collect();
    two.looks(vec![missing(rice), missing(carried(Carries::Skill, "tea")), missing(setting("frame", "black"))]);
    two.asked();
    two.app.desk.carry_bring(&road, Some(&ticks));
    two.rest();
    assert_eq!(two.brought(), [["rice"]]);
    assert_eq!(two.app.desk.setting("frame").unwrap().now, "night");
    let says = "tea and Theme changed on Studio since you looked and weren't imported.";
    assert_eq!(two.app.notes, [says]);
    // Nothing of it is as they saw it.
    two.app.notes.clear();
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    two.app.desk.carry_bring(&road, Some(&ticks[1..2]));
    two.rest();
    assert_eq!(two.brought(), Vec::<Vec<String>>::new());
    assert_eq!(two.app.notes, ["tea changed on Studio since you looked and wasn't imported."]);
}

/// What came with an older press goes again while the next one is on its way, and that one goes on: it says what came of it, and
/// can be taken back as well.
#[test]
fn an_older_press_is_taken_back_while_the_next_one_is_on_its_way() {
    let mut two = Two::new();
    let road = two.app.road(1);
    let brings = |two: &mut Two, all: &[(Carries, &str)]| {
        two.looks(all.iter().map(|(kind, key)| missing(carried(*kind, key))).collect());
        two.brings();
    };
    brings(&mut two, &[(Carries::Skill, "tea")]);
    two.rest();
    brings(&mut two, &[(Carries::Skill, "rice"), (Carries::Extension, "Vimium")]);
    two.app.desk.carry_back(&road, &[]);
    assert_eq!(two.line(), ("Importing rice and Vimium".into(), None));
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, None);
    two.rest();
    assert_eq!(two.line(), ("Imported rice and Vimium".into(), Some(Next::Back)));
    assert_eq!(two.app.desk.carried(&road), Some(2));

    // The same while it waits for the other computer.
    two.all[MAC].carry_waits = vec!["milk".into()];
    brings(&mut two, &[(Carries::Skill, "milk")]);
    two.rest();
    two.app.desk.carry_back(&road, &[]);
    assert_eq!(two.line(), ("Importing milk when Studio is back online".into(), Some(Next::Cancel)));
}

/// "Cancel" is about what waits for that computer. An extension comes from its maker meanwhile, and is no secret guest: the line
/// says it, and one press takes it back.
#[test]
fn what_its_maker_sends_comes_also_when_the_rest_is_cancelled() {
    let mut two = Two::new();
    let road = two.app.road(1);
    two.all[MAC].carry_waits = vec!["rice".into()];
    two.looks(vec![missing(carried(Carries::Skill, "rice")), missing(carried(Carries::Extension, "Vimium"))]);
    two.brings();
    two.rest();
    assert_eq!(two.line(), ("Importing rice when Studio is back online".into(), Some(Next::Cancel)));
    two.app.desk.carry_shut(&road);
    assert_eq!(two.line(), ("Importing Vimium".into(), None));
    two.app.desk.carry_came(&road, Carries::Extension, "Vimium", None, None);
    assert_eq!(two.line(), ("Imported Vimium".into(), Some(Next::Back)));
    assert_eq!(two.app.desk.carried(&road), Some(1));
    two.looks(vec![missing(carried(Carries::Skill, "rice"))]);
    assert_eq!(two.line(), bring("rice"));
}

#[test]
fn after_thirty_days_nothing_offers_to_take_it_away() {
    let mut two = Two::new();
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    two.brings();
    two.rest();
    let road = two.app.road(1);
    two.app.now += 29 * DAY;
    two.app.act(&mut two.all);
    assert_eq!(two.app.desk.carried(&road), Some(1));
    two.app.now += 2 * DAY;
    two.app.act(&mut two.all);
    assert_eq!(two.app.desk.carried(&road), None);
}

/// The engine of this computer hears what the window alone knows: only what the person set, and never a key.
#[test]
fn the_engine_here_hears_which_settings_and_extensions_there_are() {
    let mut two = Two::new();
    assert!(two.asked().is_empty(), "the window did not say yet which extensions there are");
    let dark = carried(Carries::Extension, "Dark Reader");
    two.app.desk.carry_extensions(vec![dark.clone()]);
    two.rest();
    assert_eq!(two.asked(), [AskCarry::Has(vec![dark.clone()])], "nothing is set, so there is no setting");
    assert!(two.app.desk.set("frame", "black"));
    assert!(two.app.desk.set("search-with", "https://find.example/?token=abcdef&q=%s"));
    two.rest();
    let asked = two.asked();
    let [AskCarry::Has(all)] = &asked[..] else { panic!("{asked:?}") };
    let of = |key: &str| all.iter().find(|it| it.key == key).unwrap();
    assert_eq!((all.len(), of("frame").value.as_deref()), (3, Some("black")));
    let search = of("search-with");
    assert_eq!(search.stays.as_deref(), Some("Its address may hold a key. Set it here"));
    assert!(!format!("{asked:?}").contains("token"), "{asked:?}");
    // The same is not said twice, and another engine at this computer hears all of it once more.
    two.app.desk.carry_extensions(vec![dark]);
    two.rest();
    assert!(two.asked().is_empty());
    two.new_engine();
    assert!(matches!(&two.asked()[..], [AskCarry::Has(all)] if all.len() == 3));
}

/// Both have it, and the two are not the same: changed here and there so many hours ago. None: nobody knows when.
fn differ(here: Carried, there: Carried, now: i64, hours: [Option<i64>; 2]) -> Coming {
    let at = hours.map(|it| it.map(|it| now - it * 3_600_000));
    let here = Carried { at: at[0], stamp: Uuid::now_v7(), ..here };
    Coming {
        it: Carried { at: at[1], stamp: Uuid::now_v7(), ..there },
        beside: Beside::Other(at[0]),
        here: Some(here),
        decided: false,
    }
}

fn twice(it: Carried, now: i64, hours: [Option<i64>; 2]) -> Coming {
    differ(it.clone(), it, now, hours)
}

/// What the engine was asked to do with each that both have.
fn sides(asked: Vec<AskCarry>) -> Vec<(String, Stays)> {
    let brings = |it| if let AskCarry::Bring { all, .. } = it { all } else { vec![] };
    let all = asked.into_iter().flat_map(brings);
    all.filter_map(|it| Some((it.key, it.over?.stays))).collect()
}

fn why(two: &Two, key: &str, stays: Option<Stays>) -> String {
    let line = two.now().lines().iter().find(|it| it.it.key == key).unwrap();
    two.app.desk.carry_why(line, stays.unwrap_or(line.stays))
}

/// The line says how many differ, each has a proposal with its reason by the one rule, and one press takes all of them. What
/// was replaced comes back with one press, at the computer where it was, and the two are not offered again.
#[test]
fn what_differs_is_counted_has_a_proposal_and_goes_with_the_one_press() {
    let mut two = Two::new();
    let now = two.app.now;
    let all = || {
        vec![
            missing(carried(Carries::Skill, "stock")),
            twice(carried(Carries::Skill, "tea"), now, [Some(72), Some(0)]),
            differ(setting("frame", "night"), setting("frame", "black"), now, [Some(0), Some(72)]),
            twice(carried(Carries::Plugin, "lint"), now, [None, Some(0)]),
        ]
    };
    two.looks(all());
    assert_eq!(two.line(), ("1 only on Studio, 3 different".into(), Some(Next::Sync)));
    assert_eq!(two.now().heads()[0].0, Head::Different);
    assert_eq!(why(&two, "tea", None), "Newer, changed today");
    assert_eq!(why(&two, "frame", None), "Newer, changed today");
    assert_eq!(why(&two, "lint", None), "Age unknown, both stay");
    assert_eq!(why(&two, "tea", Some(Stays::Here)), "Your choice");
    assert_eq!(why(&two, "tea", Some(Stays::Both)), "Both stay");
    let side = |key: &str| two.app.desk.carry_sides(two.now().lines().iter().find(|it| it.it.key == key).unwrap());
    assert_eq!(side("frame"), ["Night", "Ultra black"]);
    assert_eq!(side("lint"), ["Age unknown", "Changed today"]);

    two.asked();
    two.brings();
    two.rest();
    let mut went = sides(two.asked());
    went.sort_by(|a, b| a.0.cmp(&b.0));
    let want = [("frame", Stays::Here), ("lint", Stays::Both), ("tea", Stays::There)];
    assert_eq!(went, want.map(|it| (it.0.to_owned(), it.1)));
    assert_eq!(two.line(), ("Synced tea and stock from Studio, and Theme to Studio".into(), Some(Next::Back)));
    assert_eq!(two.app.desk.setting("frame").unwrap().now, "night", "what stays here is not touched");

    // Also after a start of the window.
    two.app.close_and_open(&mut two.all);
    two.rest();
    two.app.notes.clear();
    let road = two.app.road(1);
    assert_eq!(two.app.desk.carried(&road), Some(3), "both stayed of one, so nothing of it goes back");
    two.app.desk.carry_back(&road, &[]);
    two.rest();
    let undo = two.asked().into_iter().find_map(|it| match it {
        AskCarry::Undo { here, there, .. } => Some((here.len(), there.len())),
        _ => None,
    });
    assert_eq!(undo, Some((1, 1)));
    assert!(two.app.notes.contains(&"Undone. tea and Theme changed back.".to_owned()), "{:?}", two.app.notes);
    assert_eq!(two.app.desk.carried(&road), None);
}

/// Where the proposal is that both stay there is nothing to press for, and one still can choose. What one left stays left.
#[test]
fn where_nobody_knows_which_is_newer_one_only_chooses() {
    let mut two = Two::new();
    let now = two.app.now;
    let all = || vec![twice(carried(Carries::Skill, "tea"), now, [None, None])];
    two.looks(all());
    assert_eq!(two.line(), ("1 different on Studio".into(), None));
    let tea = two.now().lines()[0].tick();
    let road = two.app.road(1);
    two.app.desk.carry_leaves(&road, vec![tea]);
    assert_eq!(two.line(), (String::new(), None));
    two.rest();
    assert_eq!(sides(two.asked()), [("tea".to_owned(), Stays::Both)]);
    // The engines remember it, and say so with the next look.
    two.looks(all().into_iter().map(|it| Coming { decided: true, ..it }).collect());
    assert_eq!(two.line(), (String::new(), None));
    assert_eq!(why(&two, "tea", None), "Both stay");
    // Whoever thinks better of it takes one of them all the same.
    let mut tea = two.now().lines()[0].tick();
    tea.over.as_mut().unwrap().stays = Stays::There;
    two.app.desk.carry_bring(&road, Some(&[tea]));
    two.rest();
    assert_eq!(two.line(), ("Synced tea from Studio".into(), Some(Next::Back)));
}

/// No press for many lets agents do more, whichever of the two would stay.
#[test]
fn a_setting_with_which_agents_may_do_more_is_no_difference_to_settle() {
    let mut two = Two::new();
    let now = two.app.now;
    for (here, there) in [("on", "off"), ("off", "on")] {
        two.looks(vec![differ(setting("visits", here), setting("visits", there), now, [Some(9), Some(1)])]);
        assert_eq!(two.line(), (String::new(), None), "{here}");
        two.picks(&["visits"]);
        two.rest();
        assert!(sides(two.asked()).is_empty());
    }
}

/// What another computer changed here is said here, with the way back. A setting is set by the window, and never one with which
/// agents may do more, whatever that computer says.
#[test]
fn what_another_computer_changed_here_is_said_and_goes_back_from_here() {
    let mut two = Two::new();
    let now = two.app.now;
    let one = |key: &str, kind, sets: Option<&str>, at| Swapped {
        id: Uuid::now_v7(),
        kind,
        key: key.into(),
        name: key.into(),
        at,
        by: Some("Studio".into()),
        sets: sets.map(Into::into),
    };
    two.all[MAC].carry_swaps = vec![
        one("tea", Carries::Skill, None, now),
        one("frame", Carries::Setting, Some("black"), now),
        one("visits", Carries::Setting, Some("on"), now),
        one("old", Carries::Skill, None, now - 25 * 3_600_000),
    ];
    let may = two.app.desk.setting("visits").unwrap().now;
    two.app.desk.carry_extensions(vec![]);
    two.app.close_and_open(&mut two.all);
    two.app.desk.carry_extensions(vec![]);
    two.rest();
    assert_eq!(two.app.desk.setting("frame").unwrap().now, "black");
    assert_eq!(two.app.desk.setting("visits").unwrap().now, may);
    let said = two.app.desk.carry_changed(false);
    assert_eq!((said.len(), &*said[0].0), (1, "Studio"));
    assert!(said[0].1.starts_with("Studio changed tea, Theme and "), "{said:?}");
    // First what it is now, and then that it is set.
    let asked = two.asked();
    let set = asked.iter().position(|it| matches!(it, AskCarry::Set(all) if all.len() == 2)).expect("it is set");
    let has = |it: &AskCarry| matches!(it, AskCarry::Has(all) if all.iter().any(|it| it.key == "frame" && it.value.as_deref() == Some("black")));
    assert!(asked[..set].iter().any(has), "{asked:?}");
    // After a day it is no news, and goes back all the same.
    let said = two.app.desk.carry_changed(true);
    assert!(said[0].1.ends_with("changed 4 items"), "{said:?}");
    two.app.desk.carry_changed_back("Studio", false);
    two.rest();
    assert!(
        two.asked()
            .iter()
            .any(|it| matches!(it, AskCarry::Undo { here, there, .. } if here.len() == 3 && there.is_empty()))
    );
}

/// One thing came twice, and one press takes both back. It has one name, before and after.
#[test]
fn what_changed_twice_is_named_once() {
    let mut two = Two::new();
    let now = two.app.now;
    let tea = || {
        let (key, name, by) = ("tea".into(), "tea".into(), Some("Studio".into()));
        Swapped { id: Uuid::now_v7(), kind: Carries::Skill, key, name, at: now, by, sets: None }
    };
    two.all[MAC].carry_swaps = vec![tea(), tea()];
    two.app.desk.carry_extensions(vec![]);
    two.app.close_and_open(&mut two.all);
    two.app.desk.carry_extensions(vec![]);
    two.rest();
    let said = two.app.desk.carry_changed(false);
    assert_eq!((said.len(), said[0].1.matches("tea").count()), (1, 1), "{said:?}");
    two.app.notes.clear();
    two.app.desk.carry_changed_back("Studio", false);
    two.rest();
    assert_eq!((two.app.notes.len(), two.app.notes[0].matches("tea").count()), (1, 1), "{:?}", two.app.notes);
}

/// A file is open in another program, or the person changed it since. Nothing went, so the way back stays.
#[test]
fn what_could_not_go_back_can_be_tried_again() {
    let mut two = Two::new();
    let now = two.app.now;
    two.looks(vec![twice(carried(Carries::Skill, "tea"), now, [Some(72), Some(0)])]);
    two.brings();
    two.rest();
    let road = two.app.road(1);
    two.all[MAC].carry_stuck = Some("tea wasn't changed back because you changed it here.".into());
    two.app.notes.clear();
    two.app.desk.carry_back(&road, &[]);
    two.rest();
    assert_eq!(two.app.notes, ["tea wasn't changed back because you changed it here."]);
    assert_eq!(two.app.desk.carried(&road), Some(1));
    two.app.close_and_open(&mut two.all);
    two.rest();
    two.all[MAC].carry_stuck = None;
    two.app.notes.clear();
    two.app.desk.carry_back(&road, &[]);
    two.rest();
    assert_eq!(two.app.notes, ["Undone. tea changed back."]);
    assert_eq!(two.app.desk.carried(&road), None);
}

/// What no computer keeps any more is not offered once more.
#[test]
fn what_is_kept_no_more_does_not_stay_to_be_tried() {
    let mut two = Two::new();
    let now = two.app.now;
    two.looks(vec![twice(carried(Carries::Skill, "tea"), now, [Some(72), Some(0)])]);
    two.brings();
    two.rest();
    let road = two.app.road(1);
    (two.all[MAC].carry_stuck, two.all[MAC].carry_gone) = (Some("tea can no longer be brought back.".into()), true);
    two.app.desk.carry_back(&road, &[]);
    two.rest();
    assert_eq!(two.app.desk.carried(&road), None);
}

/// The window ended before it heard what came of the press. The engine has the one from before, so the page of this computer
/// offers it, and of what a press still knows it says nothing twice.
#[test]
fn what_no_press_knows_any_more_goes_back_from_the_page_of_this_computer() {
    let mut two = Two::new();
    let now = two.app.now;
    let of = |key: &str, id| {
        let (kind, name) = (Carries::Skill, key.into());
        Swapped { id, kind, key: key.into(), name, at: now, by: None, sets: None }
    };
    let tea = twice(carried(Carries::Skill, "tea"), now, [Some(72), Some(0)]);
    let known = Uuid::new_v5(&tea.here.as_ref().unwrap().stamp, b"swap");
    two.looks(vec![tea]);
    two.brings();
    two.rest();
    two.all[MAC].carry_swaps = vec![of("tea", known), of("soup", Uuid::now_v7())];
    two.app.desk.carry_extensions(vec![]);
    two.app.close_and_open(&mut two.all);
    two.app.desk.carry_extensions(vec![]);
    two.rest();
    assert!(two.app.desk.carry_changed(false).is_empty());
    assert_eq!(two.app.desk.carry_changed(true), [(String::new(), "You changed soup".to_owned())]);
    two.asked();
    two.app.desk.carry_changed_back("", true);
    two.rest();
    let back = two.asked().into_iter().any(|it| matches!(it, AskCarry::Undo { here, .. } if here.len() == 1));
    assert!(back);
}

/// Whoever opens the second one before the first has answered reads both, and when the engine is lost both say so.
#[test]
fn the_words_of_two_skills_come_for_both() {
    let mut two = Two::new();
    let now = two.app.now;
    let both = ["soup", "tea"].map(|key| twice(carried(Carries::Skill, key), now, [Some(72), Some(0)]));
    two.looks(both.to_vec());
    let road = two.app.road(1);
    let ticks: Vec<_> = two.now().lines().iter().map(|it| it.tick()).collect();
    for lost in [false, true] {
        ticks.iter().for_each(|it| two.app.desk.carry_compares(&road, it.clone()));
        if lost {
            two.new_engine()
        } else {
            two.rest()
        }
        let got: Vec<_> = std::iter::from_fn(|| two.app.desk.carry_compared()).collect();
        assert_eq!(got.iter().map(|it| it.0.clone()).collect::<Vec<_>>(), ticks);
        assert!(got.iter().all(|it| it.1.is_err() == lost), "{got:?}");
    }
}
