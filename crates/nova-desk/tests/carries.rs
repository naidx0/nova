//! What one added on one computer comes to the other with one press: what the person sees before it, what is ticked, what
//! goes over the line, and how all of it is taken away again.
#![allow(clippy::unwrap_used)]

use crate::world::{App, Engine, Rng};
use nova_desk::{
    HERE,
    carry::{Fits, Head, Is},
};
use nova_model::{
    carry::{AskCarry, Beside, Carried, Carries, Coming},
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
    Coming { it, beside: Beside::Missing }
}

struct Two {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl Two {
    fn new() -> Self {
        let mut all = vec![Engine::new("Mac", 7), Engine::new("Studio", 8)];
        all.iter_mut().for_each(|it| {
            it.calm = true;
            it.make_nova();
        });
        let mut two = Self { app: App::here(2, 1), all, rng: Rng(1) };
        two.rest();
        two
    }

    fn rest(&mut self) {
        loop {
            self.app.act(&mut self.all);
            let mut more = false;
            for at in 0..2 {
                more |= self.app.step(&mut self.all, at, &mut self.rng);
            }
            if !more {
                return;
            }
        }
    }

    /// The person opens "Bring over from Studio", and this is there.
    fn looks(&mut self, all: Vec<Coming>) {
        self.all[MAC].carries = Ok(all);
        let road = self.app.road(1);
        self.app.desk.carry_from(&road, fits());
        assert_eq!(self.app.desk.carrying().unwrap().is, Is::Looks);
        self.rest();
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

    fn says(&self, key: &str) -> String {
        let all = self.app.desk.carrying().unwrap();
        self.app.desk.carry_says(all.lines().iter().find(|it| it.it.key == key).unwrap())
    }

    fn ticks(&self) -> Vec<String> {
        let all = self.app.desk.carrying().unwrap();
        all.lines().iter().filter(|it| it.ticked).map(|it| it.it.key.clone()).collect()
    }
}

fn fits() -> Fits {
    Fits { extends: true, offers: vec!["Dark Reader".into(), "Vimium".into()] }
}

/// The kinds with what is missing here, and what is not there at all has no head.
#[test]
fn one_list_by_kind_says_how_many_are_missing_and_ticks_only_those() {
    let mut two = Two::new();
    let now = two.app.now;
    let old = Carried { at: Some(now - 3 * DAY), ..carried(Carries::Skill, "tea") };
    let own = Carried { stays: Some("A key is in it: run.sh".into()), ..carried(Carries::Skill, "till") };
    two.looks(vec![
        missing(carried(Carries::Plugin, "lint")),
        missing(Carried { wants: vec!["TILL_KEY".into()], ..carried(Carries::Service, "till-api") }),
        missing(Carried { signs_in: true, ..carried(Carries::Service, "linear") }),
        Coming { it: carried(Carries::Plugin, "same"), beside: Beside::Same },
        missing(carried(Carries::Skill, "receipts")),
        Coming { it: old, beside: Beside::Other(Some(now - 2 * 3_600_000)) },
        Coming { beside: Beside::Stays(own.stays.clone().unwrap()), it: own },
        missing(setting("frame", "black")),
    ]);
    let all = two.app.desk.carrying().unwrap();
    assert_eq!(all.is, Is::There);
    let heads: Vec<_> = all.heads().into_iter().map(|it| (it.head, it.missing, it.lines.len())).collect();
    assert_eq!(heads, [(Head::Plugins, 3, 3), (Head::Skills, 1, 3), (Head::Settings, 1, 1)]);
    assert_eq!(all.ticked(), 5);
    assert_eq!(two.ticks(), ["linear", "lint", "till-api", "receipts", "frame"]);
    assert_eq!(two.says("till-api"), "Needs its key here");
    assert_eq!(two.says("linear"), "Sign in here afterwards");
    assert_eq!(two.says("till"), "A key is in it: run.sh");
    assert_eq!(two.says("tea"), "Different here");
    let names: Vec<_> = two.app.desk.carrying().unwrap().heads().iter().map(nova_desk::carry::Under::says).collect();
    let skills = "receipts. 1 is different here. 1 cannot come";
    assert_eq!(names, ["linear, lint and till-api", skills, "Theme"]);
    // Nothing was asked for but the list.
    assert!(matches!(&two.asked()[..], [AskCarry::From { .. }]));
}

/// What is here and different, and what cannot come, takes no tick.
#[test]
fn nothing_that_is_here_can_be_ticked() {
    let mut two = Two::new();
    let stays = Beside::Stays("tea-brew is not on this computer".into());
    two.looks(vec![
        Coming { it: carried(Carries::Skill, "tea"), beside: Beside::Other(None) },
        Coming { it: carried(Carries::Plugin, "brew"), beside: stays },
        missing(carried(Carries::Skill, "receipts")),
    ]);
    for (kind, key) in [(Carries::Skill, "tea"), (Carries::Plugin, "brew"), (Carries::Skill, "receipts")] {
        two.app.desk.carry_tick(kind, key);
    }
    assert_eq!(two.ticks(), Vec::<String>::new());
    two.app.desk.carry_bring();
    two.rest();
    assert_eq!(two.app.desk.carrying().unwrap().is, Is::There, "nothing is ticked, so there is no press");
    two.app.desk.carry_tick_all(Head::Skills);
    assert_eq!(two.ticks(), ["receipts"]);
    two.app.desk.carry_tick_all(Head::Skills);
    assert_eq!(two.ticks(), Vec::<String>::new());
}

/// What is left to do stands there at once, and is not behind another press.
#[test]
fn afterwards_it_says_what_came_and_what_wants_a_key_or_a_sign_in() {
    let mut two = Two::new();
    two.all[MAC].carry_fails = vec![("brew".into(), "brew is not on this computer".into())];
    two.looks(vec![
        missing(carried(Carries::Plugin, "lint")),
        missing(carried(Carries::Plugin, "brew")),
        missing(Carried { wants: vec!["TILL_KEY".into()], ..carried(Carries::Service, "till-api") }),
        missing(Carried { signs_in: true, ..carried(Carries::Service, "linear") }),
        missing(carried(Carries::Service, "left")),
    ]);
    two.app.desk.carry_tick(Carries::Service, "left");
    two.app.desk.carry_bring();
    two.rest();
    let says = two.app.desk.carrying().unwrap().heads()[0].says();
    assert_eq!(says, "linear, lint and till-api. till-api needs its key here. Sign in to linear here");
}

/// Settings that let agents do more are in the list, and the person ticks them by themselves.
#[test]
fn what_lets_agents_do_more_is_not_ticked() {
    let mut two = Two::new();
    two.looks(vec![
        missing(setting("visits", "on")),
        missing(setting("sign-ins", "everywhere")),
        missing(setting("size", "125")),
    ]);
    assert_eq!(two.ticks(), ["size"]);
    assert_eq!(two.says("visits"), "Agents may do more with it, so it is not ticked");
    // They stand by themselves at the end, and no press for many takes one of them along.
    let heads = |two: &Two| {
        let all = two.app.desk.carrying().unwrap().heads();
        all.iter().map(|it| (it.head, it.head.says(), it.missing)).collect::<Vec<_>>()
    };
    assert_eq!(heads(&two), [(Head::Settings, "Settings", 1), (Head::More, "What agents may do", 2)]);
    two.app.desk.carry_tick_all(Head::Settings);
    two.app.desk.carry_tick_all(Head::Settings);
    two.app.desk.carry_tick_all(Head::More);
    assert_eq!(two.ticks(), ["size"]);
    two.app.desk.carry_tick(Carries::Setting, "visits");
    assert_eq!(two.ticks(), ["size", "visits"], "only by its own");
    two.looks(vec![missing(setting("sign-ins", "never"))]);
    assert_eq!(two.ticks(), ["sign-ins"], "this one lets them do less");
}

/// Another one was set here: both stand there, each with its time, and nothing is ticked.
#[test]
fn a_setting_that_is_different_says_both() {
    let mut two = Two::new();
    let now = two.app.now;
    let slim = Carried { at: Some(now - 2 * DAY), ..setting("slim", "on") };
    let bar = setting("bookmarks-bar", "on");
    two.looks(vec![
        Coming { it: slim, beside: Beside::Other(Some(now - 3_600_000)) },
        Coming { it: bar, beside: Beside::Other(None) },
    ]);
    assert_eq!(two.says("slim"), "Here: Off. Studio: On.");
    let all = two.app.desk.carrying().unwrap().lines();
    let times = |key: &str| all.iter().find(|it| it.it.key == key).unwrap().times();
    assert_eq!(times("slim"), Some([Some(now - 3_600_000), Some(now - 2 * DAY)]), "the page has a clock for them");
    assert_eq!(times("bookmarks-bar"), Some([None, None]));
    assert_eq!(two.ticks(), Vec::<String>::new());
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
    let all = two.app.desk.carrying().unwrap();
    let can: Vec<_> = all.lines().iter().map(|it| (&*it.it.key, it.ticked)).collect();
    assert_eq!(can.iter().filter(|it| it.1).count(), 1, "{can:?}");
    assert_eq!(all.lines().iter().find(|it| it.it.key == "frame").unwrap().it.name, "Theme");
    assert_eq!(two.says("frame"), "Here: Night. Studio: Ultra black.");
    assert_eq!(two.says("agents-may"), "This Nova has no such setting to bring over");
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
        assert_eq!(!two.ticks().is_empty(), comes, "{way}");
    }
}

/// An extension comes from its maker, so this Nova has to know where.
#[test]
fn an_extension_comes_only_when_this_computer_can_have_it() {
    let mut two = Two::new();
    let list = || vec![missing(carried(Carries::Extension, "Vimium")), missing(carried(Carries::Extension, "Own"))];
    two.looks(list());
    assert_eq!(two.ticks(), ["Vimium"]);
    assert_eq!(two.says("Own"), "This Nova does not offer it. Add it here from its file");
    let road = two.app.road(1);
    two.app.desk.carry_from(&road, Fits { extends: false, offers: vec!["Vimium".into()] });
    two.rest();
    assert_eq!(two.ticks(), Vec::<String>::new());
    assert_eq!(two.says("Vimium"), "Extensions do not run on this computer");
}

/// The one press: only what was ticked, by the stamp that the person saw. What does not come says why, and keeps no other back.
#[test]
fn one_press_brings_what_is_ticked_and_nothing_else() {
    let mut two = Two::new();
    let (lint, tea) = (carried(Carries::Plugin, "lint"), carried(Carries::Skill, "tea"));
    two.all[MAC].carry_fails = vec![("tea".into(), "It changed on Studio since you looked".into())];
    two.looks(vec![
        missing(lint.clone()),
        missing(tea.clone()),
        missing(carried(Carries::Skill, "left")),
        missing(carried(Carries::Extension, "Vimium")),
        missing(setting("frame", "black")),
        missing(setting("lines", "3")),
    ]);
    two.app.desk.carry_tick(Carries::Skill, "left");
    two.asked();
    let frame = |two: &Two| two.app.desk.setting("frame").unwrap().now;
    assert_eq!(frame(&two), "night");
    assert_eq!(two.app.desk.carry_bring(), [("Vimium".to_owned(), true)], "the window gets these from their maker");
    assert_eq!(two.app.desk.carrying().unwrap().is, Is::Comes);
    // A second press while it comes does nothing.
    assert_eq!(two.app.desk.carry_bring(), Vec::<(String, bool)>::new());
    two.rest();
    let asked = two.asked();
    let brings: Vec<_> = asked.iter().filter(|it| matches!(it, AskCarry::Bring { .. })).collect();
    let [AskCarry::Bring { road, all }] = brings[..] else { panic!("{asked:?}") };
    assert_eq!(*road, two.app.road(1));
    let all: Vec<_> = all.iter().map(|it| (it.kind, &*it.key, it.stamp)).collect();
    assert_eq!(all, [(Carries::Plugin, "lint", lint.stamp), (Carries::Skill, "tea", tea.stamp)]);
    assert_eq!((frame(&two), two.app.desk.setting("lines").unwrap().now), ("black".into(), "3".into()));
    assert_eq!(two.app.desk.carrying().unwrap().is, Is::Comes, "one is still on its way");
    two.app.desk.carry_came(Carries::Extension, "Vimium", None, None);
    let now = two.app.desk.carrying().unwrap();
    assert_eq!((now.is.clone(), now.came(), now.failed()), (Is::Came, 4, 1));
    assert_eq!(two.says("tea"), "It changed on Studio since you looked");
    assert_eq!(two.says("left"), "", "it was not ticked, and nothing happened to it");
}

/// The Studio goes away in the middle. What is here stays, the rest waits for it, and comes when it is back.
#[test]
fn the_rest_waits_for_a_computer_that_went_away_and_comes_when_it_is_back() {
    let mut two = Two::new();
    let all = || vec![missing(carried(Carries::Plugin, "lint")), missing(carried(Carries::Skill, "tea"))];
    let brings = |two: &mut Two| {
        let all = two
            .asked()
            .into_iter()
            .filter_map(|it| if let AskCarry::Bring { all, .. } = it { Some(all) } else { None });
        all.map(|all| all.into_iter().map(|it| it.key).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    let how = |two: &Two| two.app.desk.carrying().map(|it| (it.is.clone(), it.came(), it.failed(), it.waiting()));
    two.all[MAC].carry_waits = vec!["tea".into()];
    two.looks(all());
    two.app.desk.carry_bring();
    two.rest();
    assert_eq!(how(&two), Some((Is::Waits, 1, 0, 1)));
    assert_eq!(two.says("tea"), "Waits for Studio");
    assert_eq!(brings(&mut two), [["lint", "tea"]]);
    let road = two.app.road(1);

    // It is seen away and comes back: only the rest is asked for, by the same stamp.
    two.app.cut(&mut two.all, 1);
    two.app.act(&mut two.all);
    assert!(brings(&mut two).is_empty());
    two.all[MAC].carry_waits.clear();
    two.rest();
    assert_eq!(how(&two), Some((Is::Came, 2, 0, 0)));
    assert_eq!(brings(&mut two), [["tea"]]);
    assert_eq!(two.app.desk.carried(&road), Some(2), "it is one press");

    // One that takes this computer no more is not waited for.
    two.all[MAC].carry_waits = vec!["tea".into()];
    two.looks(all());
    two.app.desk.carry_bring();
    two.rest();
    assert_eq!(how(&two).unwrap().0, Is::Waits);
    two.app.desk.hear(&road, Down::Bye { words: NO_ENTRY.into() });
    two.app.act(&mut two.all);
    assert_eq!(how(&two), Some((Is::Came, 1, 1, 0)));
    assert_eq!(two.says("tea"), NO_ENTRY);
    two.app.cut(&mut two.all, 1);
    two.rest();

    // Who closes the list while it waits wants no more of it.
    two.all[MAC].carry_waits = vec!["tea".into()];
    two.looks(all());
    two.app.desk.carry_bring();
    two.rest();
    two.app.desk.carry_shut();
    assert!(two.app.desk.carrying().is_none());
    brings(&mut two);
    two.app.cut(&mut two.all, 1);
    two.rest();
    assert!(brings(&mut two).is_empty());
    assert_eq!(two.app.desk.carried(&road), Some(1));
}

#[test]
fn the_whole_request_can_fail_and_says_so() {
    let mut two = Two::new();
    let words = "The other computer gave no answer. It may need the new Nova.";
    two.all[MAC].carries = Err(No { code: NoCode::Failed, words: words.into() });
    let road = two.app.road(1);
    two.app.desk.carry_from(&road, fits());
    two.rest();
    assert_eq!(two.app.desk.carrying().unwrap().is, Is::No(words.into()));
    // The engine here goes away in the middle: nobody waits for ever.
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    two.app.desk.carry_bring();
    two.new_engine();
    let now = two.app.desk.carrying().unwrap();
    assert_eq!((now.is.clone(), now.came(), now.failed()), (Is::Came, 0, 1));
    assert_eq!(two.says("tea"), "The connection broke. Look again");
    two.app.cut(&mut two.all, MAC);
    two.app.desk.carry_from(&road, fits());
    assert!(matches!(two.app.desk.carrying().unwrap().is, Is::No(_)), "there is nobody to ask");
}

/// The engine here makes its line anew, as when a new Nova begins. It is asked all the same, and answers when it is back.
#[test]
fn a_look_while_the_line_is_made_anew_waits_for_it() {
    let mut two = Two::new();
    let (home, road) = (two.app.road(MAC), two.app.road(1));
    two.app.desk.hear(&home, nova_model::Down::Bye { words: nova_model::COMING.into() });
    two.app.desk.carry_from(&road, fits());
    assert_eq!(two.app.desk.carrying().unwrap().is, Is::Looks);
}

/// The other computer, or a room of somebody else, is never this one, and an unknown road asks nobody.
#[test]
fn only_from_another_own_computer() {
    let mut two = Two::new();
    for road in [HERE, "nowhere"] {
        two.app.desk.carry_from(road, fits());
        assert!(two.app.desk.carrying().is_none(), "{road}");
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
    two.app.desk.carry_bring();
    two.app.desk.carry_came(Carries::Extension, "Vimium", None, None);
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
    let road = two.app.road(1);
    assert_eq!(two.app.desk.carried(&road), Some(7));
    two.app.ups.clear();
    assert_eq!(two.app.desk.carry_back(&road), ["Vimium"]);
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
    assert_eq!(two.app.notes, ["signed stays, for you signed in to it here since."]);
    assert_eq!(two.app.desk.carried(&road), None);
    assert_eq!(two.app.desk.carry_back(&road), Vec::<String>::new());
}

#[test]
fn after_thirty_days_nothing_offers_to_take_it_away() {
    let mut two = Two::new();
    two.looks(vec![missing(carried(Carries::Skill, "tea"))]);
    two.app.desk.carry_bring();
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
