//! How everything stands, as the window has it: each part by itself, and never "good" without an answer.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::{Command, Fact, HERE, Out, Show, Strip, View, load_meters, words};
use nova_model::{
    health::{By, Device, Health, Is, Load, Part, Span, Spending, Takes, Used},
    *,
};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

fn info(signed_in: bool) -> AgentInfo {
    AgentInfo {
        name: "made-up".into(),
        label: "Made up".into(),
        version: Some("1.0.0".into()),
        signed_in: Some(signed_in),
        models: vec![],
        can: Can::default(),
        says_who: true,
        sign_in: String::new(),
        ..AgentInfo::default()
    }
}

fn agent(name: &str) -> Part {
    Part::Agent(name.into())
}

fn stands(part: Part, is: Is) -> Result<Health, No> {
    Ok(Health { part, is, words: String::new(), version: "2.1.300".into(), took_ms: 40, breaks: vec![] })
}

impl World {
    fn new() -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let mut world = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1) };
        world.rest();
        world
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn later(&mut self, ms: Ms) {
        self.app.now += ms;
        self.app.desk.time(self.app.now);
    }

    fn is(&self, part: &Part) -> Option<Is> {
        self.app.desk.health(0, part).map(|(_, it)| it.is)
    }
}

#[test]
fn each_part_has_its_answer_when_it_comes_and_one_that_hangs_holds_up_nobody() {
    let mut w = World::new();
    let (fine, hangs) = (agent("fine"), agent("hangs"));
    w.all[0].parts.insert(fine.clone(), stands(fine.clone(), Is::Good));
    for part in [&fine, &hangs, &fine, &hangs] {
        w.app.desk.check(0, part.clone());
    }
    assert!(w.app.desk.checking(0, &fine) && w.app.desk.checking(0, &hangs));
    w.rest();
    let asked = w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Check(_), .. })).count();
    assert_eq!(asked, 2, "a second press while it is being asked is no second question");
    assert_eq!((w.is(&fine), w.app.desk.checking(0, &fine)), (Some(Is::Good), false));
    assert_eq!((w.is(&hangs), w.app.desk.checking(0, &hangs)), (None, true));
    let ends = w.app.desk.check_ends().expect("the window has to look once more");
    w.later(ends - w.app.now - 1);
    assert_eq!(w.is(&hangs), None);
    w.later(1);
    assert_eq!((w.is(&hangs), w.app.desk.checking(0, &hangs)), (Some(Is::Silent), false));
    assert_eq!((w.is(&fine), w.app.desk.check_ends()), (Some(Is::Good), None));
}

#[test]
fn an_answer_from_before_stands_until_the_new_one_and_a_no_is_not_good() {
    let mut w = World::new();
    let relay = Part::Relay;
    w.all[0].parts.insert(relay.clone(), stands(relay.clone(), Is::Good));
    w.app.desk.check(0, relay.clone());
    w.rest();
    w.later(60_000);
    let no = No { code: NoCode::Invalid, words: "This engine is older and does not know this.".into() };
    w.all[0].parts.insert(relay.clone(), Err(no.clone()));
    w.app.desk.check(0, relay.clone());
    assert_eq!((w.is(&relay), w.app.desk.checking(0, &relay)), (Some(Is::Good), true));
    w.rest();
    let (at, it) = w.app.desk.health(0, &relay).unwrap();
    assert_eq!((it.is, it.words, at), (Is::Wrong, no.words, w.app.now));
}

#[test]
fn the_list_of_agents_is_read_again_when_one_stands_differently_than_it_says() {
    let mut w = World::new();
    w.all[0].agents = vec![info(true)];
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.app.desk.agents_at(0).unwrap()[0].is(), Is::Good);
    w.all[0].agents = vec![info(false)];
    let part = agent("made-up");
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::SignedOut));
    w.app.desk.check(0, part);
    w.rest();
    assert_eq!(w.app.desk.agents_at(0).unwrap()[0].is(), Is::SignedOut, "the box still offers it");
}

/// The list says of it only that it is not here. That is no reason to ask again, or it would go round for ever.
#[test]
fn an_agent_that_was_taken_out_of_nova_is_asked_once() {
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo { version: None, signed_in: None, ..info(true) }];
    let part = agent("made-up");
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::Unused));
    w.app.desk.look_again();
    w.rest();
    let lists = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Agents, .. })).count();
    let before = lists(&w);
    w.app.desk.check(0, part.clone());
    w.rest();
    w.app.desk.look_again();
    w.rest();
    assert_eq!((w.is(&part), lists(&w)), (Some(Is::Unused), before + 1));
}

/// Until one was asked its computer has only the name of its program for it, whether that is there or not.
#[test]
fn an_agent_has_its_own_name_from_the_first_list_on() {
    let mut w = World::new();
    let one = |name: &str, version| AgentInfo { name: name.into(), label: name.into(), version, ..info(true) };
    w.all[0].agents = vec![one("claude", None), one("codex", Some(String::new())), one("my-own", None)];
    w.app.desk.look_again();
    w.rest();
    let labels: Vec<_> = w.app.desk.agents_at(0).unwrap().iter().map(|it| &*it.label).collect();
    assert_eq!(labels, ["Claude Code", "Codex", "my-own"]);
}

#[test]
fn a_partial_list_keeps_the_answer_that_an_agent_was_taken_out() {
    let mut w = World::new();
    w.all[0].agents = vec![info(true)];
    w.app.desk.look_again();
    w.rest();
    let part = agent("made-up");
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::Unused));
    w.all[0].agents = vec![AgentInfo { signed_in: None, says_who: true, ..info(true) }];
    w.app.desk.check(0, part.clone());
    w.rest();
    assert_eq!(w.is(&part), Some(Is::Unused), "the list has only the old sign-in to show");
    w.all[0].agents = vec![info(true)];
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.is(&part), None, "a fresh sign-in replaces the check");
}

#[test]
fn a_silent_refresh_keeps_missing_and_checked_signed_in_agents() {
    use nova_desk::{
        Desk, HERE,
        connected::{Connected, Row},
    };
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    let ask_id = |d: &mut Desk| {
        d.take()
            .into_iter()
            .find_map(|o| if let nova_desk::Out::Say { up: Up::Get { id, .. }, .. } = o { Some(id) } else { None })
            .unwrap()
    };
    d.take();
    d.look_again();
    let id = ask_id(&mut d);
    let claude = AgentInfo {
        name: "claude".into(),
        label: "Claude Code".into(),
        version: None,
        signed_in: None,
        says_who: true,
        ..info(true)
    };
    let codex = AgentInfo {
        name: "codex".into(),
        label: "Codex".into(),
        version: None,
        signed_in: None,
        says_who: true,
        ..info(false)
    };
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![claude, codex])) });
    d.take();
    // Claude is added back: its check says Good while the list refresh arrives with silent placeholders.
    let part = agent("claude");
    d.check(0, part.clone());
    let check_id = ask_id(&mut d);
    d.hear(HERE, Down::Got { id: check_id, got: Ok(Got::Checked(stands(part, Is::Good).unwrap())) });
    let agents_id = ask_id(&mut d);
    let silent = |name: &str| AgentInfo {
        name: name.into(),
        label: name.into(),
        version: Some(String::new()),
        signed_in: None,
        says_who: true,
        ..info(false)
    };
    d.hear(HERE, Down::Got { id: agents_id, got: Ok(Got::Agents(vec![silent("claude"), silent("codex")])) });
    assert_eq!(Connected::default().stands(&d, Row::Agent(0)).about, "signed in");
    assert!(nova_desk::connected::signed_in(&d, 0));
    assert_eq!(d.agents_at(0).unwrap()[1].version, None, "a silent placeholder does not bring back a missing agent");
}

#[test]
fn opencode_offers_free_models_and_a_way_to_sign_in_from_connections() {
    use nova_desk::{
        Desk, HERE,
        connected::{Connected, Does, Row},
    };
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    // A version alone says nothing about which models OpenCode has enabled.
    for (version, signed_in, model, button, about) in [
        (None, None, None, Some("Install"), "not installed, with free models"),
        (Some("2.7.0"), None, Some("opencode/free"), Some("Sign in"), "works without a sign-in"),
        (Some("2.7.0"), None, Some("local/own"), Some("Sign in"), "works without a sign-in"),
        (Some("2.7.0"), None, None, Some("Sign in"), "has no models yet"),
        (Some("2.7.0"), Some(true), Some("partner/one"), None, "signed in"),
        (Some("2.7.0"), Some(true), None, Some("Try again"), "couldn't load models"),
        (Some("2.7.0"), Some(false), None, Some("Sign in"), "not signed in"),
    ] {
        d.take();
        d.look_again();
        let id = d
            .take()
            .into_iter()
            .find_map(|o| if let Out::Say { up: Up::Get { id, .. }, .. } = o { Some(id) } else { None })
            .unwrap();
        let it = AgentInfo {
            name: "opencode".into(),
            label: "OpenCode".into(),
            version: version.map(Into::into),
            signed_in,
            says_who: model.is_none() || signed_in.is_some(),
            catalog_failed: version.is_some() && model.is_none() && signed_in != Some(false),
            works_without_sign_in: model.is_some() && signed_in.is_none(),
            models: model
                .into_iter()
                .map(|id| ModelInfo { id: id.into(), label: id.into(), efforts: vec![], usual: None, is: None })
                .collect(),
            can: Can { holds_auto: true, ..Default::default() },
            ..Default::default()
        };
        d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![it])) });
        let row = Connected::default().stands(&d, Row::Agent(0));
        assert_eq!(row.about, about);
        assert_eq!(row.does.as_ref().map(|it| it.0), button);
        let also = (about == "has no models yet").then_some(("Try again", Does::Look));
        assert_eq!(row.also, also, "{about}");
        if button == Some("Sign in") {
            assert_eq!(row.does.unwrap().1, Does::Run("opencode auth login".into()));
        }
        assert_eq!(d.agent_ways(0, "opencode"), [Rights::Auto, Rights::All]);
    }
}

#[test]
fn a_failed_model_list_does_not_claim_opencode_is_ready() {
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo {
        name: "opencode".into(),
        label: "OpenCode".into(),
        version: Some("2.7.0".into()),
        says_who: true,
        catalog_failed: true,
        can: Can { holds_auto: true, ..Default::default() },
        ..Default::default()
    }];
    w.app.die();
    w.rest();
    let d = &mut w.app.desk;
    d.hear(&road(0), Down::Rights(Rights::Auto));
    let tab = d.new_tab(Strip::Agent);
    assert_eq!(d.ready(tab), None);
    assert!(d.nobody(tab));
}

#[test]
fn opencode_alone_reports_unsupported_rights_and_offers_auto_before_bypass() {
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo {
        name: "opencode".into(),
        label: "OpenCode".into(),
        version: Some("2.7.0".into()),
        can: Can { holds_auto: true, ..Default::default() },
        ..Default::default()
    }];
    w.app.die();
    w.rest();
    let d = &mut w.app.desk;
    d.hear(&road(0), Down::Rights(Rights::Asks));
    d.begin_with(0, "opencode");
    let tab = d.new_tab(Strip::Agent);
    for choice in [Rights::Asks, Rights::Reads] {
        d.hear(&road(0), Down::Rights(choice));
        assert!(d.unheld(0, "opencode").is_some());
        assert!(d.differs(0, choice).iter().any(|why| why.contains("OpenCode")));
        let (it, asked, next) = d.held_back(tab).unwrap();
        assert_eq!((&*it.name, asked, next), ("opencode", choice, Some(Rights::Auto)));
    }
    for choice in [Rights::Auto, Rights::All] {
        d.hear(&road(0), Down::Rights(choice));
        assert!(d.held_back(tab).is_none());
        assert_eq!(d.rights_of(tab), Some(choice));
        assert!(d.asks_instead(tab).is_none());
    }
}

#[test]
fn an_agent_that_does_not_say_who_is_signed_in_is_on_this_computer() {
    use nova_desk::{
        Desk, HERE,
        connected::{Connected, Row},
    };
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    let ask_id = |d: &mut Desk| {
        d.take()
            .into_iter()
            .find_map(|o| if let nova_desk::Out::Say { up: Up::Get { id, .. }, .. } = o { Some(id) } else { None })
            .unwrap()
    };
    d.take();
    d.look_again();
    let id = ask_id(&mut d);
    d.hear(
        HERE,
        Down::Got { id, got: Ok(Got::Agents(vec![AgentInfo { signed_in: None, says_who: false, ..info(true) }])) },
    );
    // Nobody knows, so it is neither good nor signed out, and a press finds out.
    let it = Connected::default().stands(&d, Row::Agent(0));
    assert_eq!((&*it.about, it.bad, it.idle), ("not checked yet", false, true));
    assert_eq!(it.does.map(|it| it.0), Some("Check"));
}

#[test]
fn showing_more_agents_places_not_installed_ones_below_connected_agents() {
    use nova_desk::{
        Desk, HERE,
        connected::{Connected, Row},
    };
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    let ask_id = |d: &mut Desk| {
        d.take()
            .into_iter()
            .find_map(|o| if let nova_desk::Out::Say { up: Up::Get { id, .. }, .. } = o { Some(id) } else { None })
            .unwrap()
    };
    d.take();
    d.look_again();
    let id = ask_id(&mut d);
    let claude = AgentInfo {
        name: "claude".into(),
        label: "Claude Code".into(),
        version: None,
        signed_in: None,
        says_who: true,
        ..info(false)
    };
    let codex = AgentInfo {
        name: "codex".into(),
        label: "Codex".into(),
        version: Some("0.179.0".into()),
        signed_in: Some(true),
        says_who: true,
        ..info(true)
    };
    let pretend = AgentInfo {
        name: "pretend".into(),
        label: "Pretend".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        says_who: true,
        ..info(true)
    };
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![claude, codex, pretend])) });
    let mut c = Connected::default();
    c.turn(&d, None, 1.0);
    c.every = true;
    c.turn(&d, None, 2.0);
    let agents: Vec<_> = c.rows().iter().copied().filter(|r| matches!(r, Row::Agent(_))).collect();
    assert_eq!(
        agents,
        [Row::Agent(1), Row::Agent(2), Row::Agent(0)],
        "not-installed Claude Code must stand below connected agents"
    );
}

#[test]
fn the_phones_of_a_computer_are_what_it_last_said() {
    let mut w = World::new();
    let phone = |here| Device { id: "a".into(), name: "iPhone".into(), here, heard: 5 };
    w.app.desk.hear(&road(0), Down::Devices(vec![phone(true)]));
    assert!(w.app.desk.devices_at(0)[0].here);
    w.app.desk.hear(&road(0), Down::Devices(vec![phone(false)]));
    assert_eq!(w.app.desk.devices_at(0), [phone(false)]);
}

/// Two of one name stood there twice, and nobody knew which of them had been taken away.
#[test]
fn devices_of_one_name_are_told_apart() {
    use nova_desk::connected::{Connected, Row};
    let mut w = World::new();
    w.app = App::here(1, 1);
    w.rest();
    let names = ["iPhone", "window", "iPhone", "tab", "window"];
    let device = |(at, name): (usize, &&str)| Device {
        id: format!("{at:02x}").repeat(32),
        name: (*name).into(),
        here: false,
        heard: 0,
    };
    w.app.desk.hear(HERE, Down::Devices(names.iter().enumerate().map(device).collect()));
    let mut c = Connected::default();
    c.phones = (0..5).map(|at| [at; 32]).collect();
    let rows = (0..5).map(|at| Row::Phone([at; 32]));
    let titles: Vec<_> = rows.map(|row| c.stands(&w.app.desk, row).title).collect();
    assert_eq!(titles, ["iPhone", "Another computer", "iPhone 2", "A phone", "Another computer 2"]);
}

/// It had the tick of something that works before anybody knew that it does.
#[test]
fn a_phone_that_was_never_heard_has_no_tick() {
    use nova_desk::connected::{Connected, Row};
    let mut w = World::new();
    w.app = App::here(1, 1);
    w.rest();
    let device =
        |at: u8, here, heard| Device { id: format!("{at:02x}").repeat(32), name: "iPhone".into(), here, heard };
    w.app.desk.hear(HERE, Down::Devices(vec![device(0, false, 0), device(1, true, 0), device(2, false, 5)]));
    let mut c = Connected::default();
    c.phones = (0..4).map(|at| [at; 32]).collect();
    let stands = (0..4).map(|at| c.stands(&w.app.desk, Row::Phone([at; 32])));
    assert_eq!(
        stands.map(|it| (it.bad, it.idle)).collect::<Vec<_>>(),
        [(false, true), (false, false), (false, false), (false, true)]
    );
}

/// The kind that a newer version knows was drawn as a tower with a screen, also for a laptop.
#[test]
fn a_kind_that_this_version_does_not_know_goes_by_the_battery() {
    use nova_model::{Host, computer::Kind};
    let host = |made: &str| -> Host {
        let it = serde_json::json!({ "id": uuid::Uuid::nil(), "name": "Notebook", "system": "macos", "laptop": true, "made": made, "version": "9" });
        serde_json::from_value(it).unwrap()
    };
    assert_eq!((host("folds").made, host("mini").made), (None, Some(Kind::Mini)));
}

/// The list of all agents waits for the slowest of them, so it can be older than a check that began after it.
#[test]
fn a_list_that_was_asked_for_before_the_check_does_not_undo_it() {
    let mut w = World::new();
    let part = agent("made-up");
    w.app.desk.look_again();
    w.later(50);
    w.app.desk.check(0, part.clone());
    w.app.act(&mut w.all);
    let asked = |what: fn(&Get) -> bool| {
        w.app.ups.iter().rev().find_map(|up| match up {
            Up::Get { id, get } if what(get) => Some(*id),
            _ => None,
        })
    };
    let (list, check) = (asked(|it| *it == Get::Agents).unwrap(), asked(|it| matches!(it, Get::Check(_))).unwrap());
    let out = stands(part.clone(), Is::SignedOut).map(Got::Checked);
    w.app.desk.hear(&road(0), Down::Got { id: check, got: out });
    w.app.desk.hear(&road(0), Down::Got { id: list, got: Ok(Got::Agents(vec![info(true)])) });
    assert_eq!(w.is(&part), Some(Is::SignedOut), "it was signed in before the check, not after it");
}

#[test]
fn a_stretch_of_a_plan_that_is_over_says_nothing_any_more() {
    let mut w = World::new();
    let span = |minutes, left| Span {
        minutes: Some(minutes),
        model: String::new(),
        percent: 34,
        until: Some(w.app.desk.now() + left),
    };
    let used = |spans| Used { agent: "made-up".into(), at: 0, spans, plan: String::new(), ..Used::default() };
    let (five, week) = (span(300, 60_000), span(10_080, 600_000));
    w.app.desk.hear(&road(0), Down::Plans(vec![used(vec![five.clone(), week.clone()])]));
    assert_eq!(w.app.desk.plans_at(0), [used(vec![five, week.clone()])]);
    w.later(120_000);
    assert_eq!(w.app.desk.plans_at(0), [used(vec![week])]);
    w.later(600_000);
    assert_eq!(w.app.desk.plans_at(0), []);
}

fn used(agent: &str, at: Ms, spans: &[(u32, u8, Ms)]) -> Used {
    let span = |(minutes, percent, until): &(u32, u8, Ms)| Span {
        minutes: Some(*minutes),
        model: String::new(),
        percent: *percent,
        until: Some(*until),
    };
    Used { agent: agent.into(), at, spans: spans.iter().map(span).collect(), plan: "max".into(), ..Used::default() }
}

/// 1,900 read "1k", and a scale had the same number on two of its lines.
#[test]
fn a_count_of_tokens_is_rounded_and_never_cut() {
    for (count, says) in [
        (0, "0"),
        (999, "999"),
        (1_000, "1k"),
        (1_500, "1.5k"),
        (1_900, "1.9k"),
        (9_960, "10k"),
        // The owner, 27 December: "34.5k", and "millions like 903M". Three digits at most, whatever the unit.
        (12_600, "12.6k"),
        (34_480, "34.5k"),
        (99_960, "100k"),
        (170_400, "170k"),
        (999_600, "1M"),
        (1_200_000, "1.2M"),
        (24_800_000, "24.8M"),
        (903_412_345, "903M"),
        (999_400_000, "999M"),
        (999_990_000, "1B"),
        (1_500_000_000, "1.5B"),
    ] {
        assert_eq!(nova_desk::words::tokens(count), says, "{count}");
    }
    for (count, says) in [(0, "0"), (999, "999"), (1_000, "1,000"), (903_412_345, "903,412,345")] {
        assert_eq!(nova_desk::words::exact(count), says);
    }
}

/// "Thursday" beside a number did not say what is on Thursday.
#[test]
fn a_plan_says_that_it_is_new_and_not_only_a_day() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let day = 86_400_000;
    let spans = [(300, 34, now + 7_200_000), (10_080, 62, now + 3 * day), (43_200, 5, now + 20 * day)];
    w.app.desk.hear(&road(0), Down::Plans(vec![used("made-up", now, &spans)]));
    let until: Vec<_> = w.app.desk.plans()[0].limits.iter().map(|it| it.until.clone()).collect();
    assert!(until.len() == 3 && until.iter().all(|it| it.starts_with("resets ")), "{until:?}");
}

/// The owner drew it anew on 23 December: each plan with all of its stretches, and the computer first at the right. The
/// network only for who asks for it.
#[test]
fn the_bottom_line_says_each_plan_and_the_computer_and_only_what_the_person_wants_to_see() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let mut plan = used("made-up", now, &[(300, 34, now + 7_200_000), (10_080, 91, now + 9_200_000)]);
    let of_model = Span { model: "Fable".into(), ..plan.spans[0].clone() };
    plan.spans.push(of_model);
    w.app.desk.hear(&road(0), Down::Plans(vec![plan]));
    let load =
        Load { busy: 0.124, cores: 10, used: 9.26, all: 24.0, net: [61_000.0, 3_000.0], disk: Some([38.4, 494.0]) };
    let says = |w: &World| {
        let all = w.app.desk.numbers(Some(&load)).into_iter();
        all.filter(|it| it.fact != Fact::Computers).map(|it| (it.words, it.parts, it.heard)).collect::<Vec<_>>()
    };
    let one = |words: &str, heard: &str| (words.to_owned(), vec![], heard.to_owned());
    let part = |name: &str, says: &str| (name.to_owned(), says.to_owned());
    let all = [
        (
            String::new(),
            vec![part("5 h", "34%"), part("Week", "91%")],
            // No computer has it, so its id stands there as a name does: with a large first letter.
            "Made-up, 34% of 5 hours used, 91% of week used".to_owned(),
        ),
        one("12%", "Processor 12%"),
        one("9.3 GB", "9.3 GB of memory in use"),
        one("38 GB free", "38 GB of disk space free"),
    ];
    assert_eq!(says(&w), all);
    assert!(w.app.desk.numbers(None)[0].nearly);
    w.app.desk.say_or_not(Fact::Processor);
    w.app.desk.say_or_not(Fact::Network);
    assert_eq!(says(&w), [all[0].clone(), all[2].clone(), all[3].clone(), one("60 KB/s", "Network 60 KB/s")]);

    w.app.desk.say_or_not(Fact::Disk);
    assert!(!w.app.desk.says(Fact::Disk));
    w.app.desk.say_or_not(Fact::Disk);
    // Under a tenth it gets a little louder, and not before.
    let loud = |disk| {
        w.app
            .desk
            .numbers(Some(&Load { disk, ..load }))
            .iter()
            .find(|it| it.fact == Fact::Disk)
            .map(|it| (it.words.clone(), it.nearly))
    };
    assert_eq!(loud(Some([97.2, 926.0])), Some(("97 GB free".into(), false)));
    assert_eq!(loud(Some([9.44, 926.0])), Some(("9.4 GB free".into(), true)));
    assert_eq!(loud(None), None, "a computer from before this says nothing");
    let disk = &load_meters(&load, Fact::Disk)[0];
    assert_eq!((&*disk.name, &*disk.words), ("Free disk space", "38 GB of 494 GB"));

    let plan = &w.app.desk.plans()[0];
    let limits: Vec<_> = plan.limits.iter().map(|it| (&*it.name, it.percent, &*it.until)).collect();
    let anew =
        [("5 hours", 34, "resets in 2 h 00"), ("Week", 91, "resets in 2 h 34"), ("Fable", 34, "resets in 2 h 00")];
    assert_eq!((&*plan.about(0), &limits[..]), ("Max", &anew[..]));
    let memory = &load_meters(&load, Fact::Memory)[0];
    assert_eq!((&*memory.words, memory.under.as_deref()), ("9.3 GB", Some("14.7 GB free of 24 GB")));
}

/// "The computer first, at the left, then folder, branch, context", of each session its own.
#[test]
fn a_session_says_where_it_is_whichever_is_in_front() {
    let mut all = vec![Engine::new("PC", 7), Engine::new("Tower", 8)];
    all.iter_mut().zip(1..).for_each(|(it, n)| it.me.id = HostId(uuid::Uuid::from_u128(n)));
    let mut w = World { app: App::new(2, 1), all, rng: Rng(1) };
    w.rest();
    let (shop, site) = (w.all[0].space("Shop"), w.all[1].space("Site"));
    let (one, other) = (w.all[0].thread(shop, "Pay twice"), w.all[1].thread(site, "New page"));
    w.all[0].change(one, |it| it.branch = Some("fix/pay".into()));
    w.rest();
    let says = |w: &World, thing| {
        let all = w.app.desk.numbers_of(thing).into_iter();
        all.map(|it| if it.words.is_empty() { it.parts[0].1.clone() } else { it.words }).collect::<Vec<_>>()
    };
    assert_eq!(says(&w, one), ["PC", "Shop", "fix/pay"]);
    assert_eq!(says(&w, other), ["Tower", "Site"]);
    // It is drawn anew when one part of it changes, though nothing else does.
    let changes: [fn(&mut Thing); 2] = [
        |it| it.branch = Some("main".into()),
        |it| it.fill = Some(Fill { used: 32_000, all: 200_000, ..Fill::default() }),
    ];
    for change in changes {
        w.app.shows.clear();
        w.all[0].change(one, change);
        w.rest();
        assert!(w.app.shows.contains(&Show::Thing(one)), "{:?}", w.app.shows);
    }
    assert_eq!(says(&w, one), ["PC", "Shop", "main", "16%"]);
    // In no project it is where Nova keeps its files, and that has a name too.
    let home = w.all[0].space(nova_desk::words::FIRST_SPACE);
    w.all[0].change(one, |it| it.workspace = home);
    w.rest();
    assert_eq!(says(&w, one), ["PC", "Home", "main", "16%"]);
    w.app.desk.say_or_not(Fact::Folder);
    assert_eq!(says(&w, one), ["PC", "main", "16%"]);
}

/// Told by a person, 31 December, at their second computer: "not the right plan". What was known of its own account was over
/// since the morning, and what is used of the account of the other computer stood there instead.
#[test]
fn the_foot_never_has_the_plan_of_another_computer_as_if_it_was_that_of_the_session_in_front() {
    let mut all = vec![Engine::new("Mac", 7), Engine::new("Desktop", 8)];
    all.iter_mut().zip(1..).for_each(|(it, n)| it.me.id = HostId(uuid::Uuid::from_u128(n)));
    // Somebody is signed in to this one there, and to no other one.
    all[1].agents = vec![AgentInfo { name: "claude".into(), ..info(true) }];
    let mut w = World { app: App::new(2, 1), all, rng: Rng(1) };
    w.rest();
    let (shop, site) = (w.all[0].space("Shop"), w.all[1].space("Site"));
    let (one, other) = (w.all[0].thread(shop, "Pay twice"), w.all[1].thread(site, "New page"));
    w.rest();
    let (now, day) = (w.app.desk.now(), 86_400_000);
    let week = |agent: &str, percent, until| used(agent, now, &[(10_080, percent, until)]);
    let foot = plans_at_the_foot;
    let says = |agent: &str, percent: &str| (agent.to_owned(), percent.to_owned());
    let codex = says("codex", "48%");
    let mac = vec![week("claude", 33, now + 6 * day), week("codex", 48, now + 2 * day)];
    w.app.desk.hear(&road(0), Down::Plans(mac));
    w.app.desk.go(View::Thing(other));
    // Whose account that is there nobody said. Of the other maker there is only this one.
    assert_eq!(foot(&w), [codex.clone()]);
    w.app.desk.hear(&road(1), Down::Plans(vec![used("claude", now - day, &[(10_080, 92, now - 1)])]));
    assert_eq!(foot(&w), [codex.clone()], "nobody knows what is used of it now");
    w.app.desk.hear(&road(1), Down::Plans(vec![week("claude", 17, now + 7 * day)]));
    assert_eq!(foot(&w), [says("claude", "17%"), codex.clone()]);
    w.app.desk.go(View::Thing(one));
    assert_eq!(foot(&w), [says("claude", "33%"), codex]);
}

/// What the foot says of plans: the agent, and how much of its first stretch is used.
fn plans_at_the_foot(w: &World) -> Vec<(String, String)> {
    let all = w.app.desk.numbers(None).into_iter().filter(|it| it.fact == Fact::Plans);
    all.map(|it| (it.agent, it.parts[0].1.clone())).collect()
}

/// This computer and another one of the person, with what Claude Code says there of who is signed in.
fn at_two(here: Option<bool>, there: Option<bool>) -> World {
    let mut all = vec![Engine::new("Desktop", 7), Engine::new("Mac", 8)];
    all.iter_mut().zip(1..).for_each(|(it, n)| it.me.id = HostId(uuid::Uuid::from_u128(n)));
    for (it, signed_in) in all.iter_mut().zip([here, there]) {
        it.agents = vec![AgentInfo { name: "claude".into(), signed_in, ..info(true) }];
    }
    let mut w = World { app: App::here(2, 1), all, rng: Rng(1) };
    w.rest();
    w
}

/// Two accounts of one person began their week within the same minute, and the numbers of the other computer were newer.
#[test]
fn two_accounts_that_begin_anew_together_are_two_plans_and_one_account_is_one() {
    let mut w = at_two(Some(true), Some(true));
    let site = w.all[0].space("Site");
    let one = w.all[0].thread(site, "New page");
    w.rest();
    let (now, day) = (w.app.desk.now(), 86_400_000);
    let of = |mark, at, percent, until| Used { of: mark, ..used("claude", at, &[(10_080, percent, until)]) };
    let hear = |w: &mut World, at: usize, it: Used| {
        let road = w.app.road(at);
        w.app.desk.hear(&road, Down::Plans(vec![it]));
    };
    let says = |percent: &str| [("claude".to_owned(), percent.to_owned())];
    let page = |w: &World| w.app.desk.plans().iter().map(|it| it.limits[0].percent).collect::<Vec<_>>();
    w.app.desk.go(View::Thing(one));
    hear(&mut w, 0, of(Some(1), now - 60_000, 17, now + 3 * day));
    hear(&mut w, 1, of(Some(2), now, 92, now + 3 * day + 60_000));
    assert_eq!((plans_at_the_foot(&w), page(&w).len()), (says("17%").into(), 2));
    // The same account there. It has used more since, and in between its week has begun anew.
    hear(&mut w, 1, of(Some(1), now, 3, now + 9 * day));
    assert_eq!((plans_at_the_foot(&w), page(&w)), (says("3%").into(), vec![3]));
    // An older Nova there says of nobody whose it is. Then the time says it, as before.
    hear(&mut w, 1, of(None, now, 19, now + 3 * day + 1_000));
    assert_eq!((plans_at_the_foot(&w), page(&w)), (says("19%").into(), vec![19]));
}

/// With no session in front, as in the command centre, the numbers of the other computer stood there as if they were of this one.
#[test]
fn the_foot_has_the_plan_of_this_computer_where_no_session_is_in_front() {
    for (here, says) in [(Some(true), None), (None, None), (Some(false), Some("33%"))] {
        let mut w = at_two(here, Some(true));
        let site = w.all[0].space("Site");
        let one = w.all[0].thread(site, "New page");
        w.rest();
        let (now, day, mac) = (w.app.desk.now(), 86_400_000, w.app.road(1));
        w.app.desk.hear(&mac, Down::Plans(vec![used("claude", now, &[(10_080, 33, now + 6 * day)])]));
        for view in [View::Control, View::Usage, View::Thing(one)] {
            w.app.desk.go(view);
            let foot: Vec<_> = plans_at_the_foot(&w).into_iter().map(|it| it.1).collect();
            assert_eq!(foot, says.into_iter().collect::<Vec<_>>(), "signed in here: {here:?}, {view:?}");
        }
    }
}

/// A web page is drawn by this window, also where the other computer keeps it. The foot had the plan of that one then.
#[test]
fn the_foot_has_the_plan_of_this_computer_over_a_web_page() {
    let mut w = at_two(Some(true), Some(true));
    let (shop, now, day) = (w.all[1].space("Shop"), w.app.desk.now(), 86_400_000);
    let far = w.all[1].thread(shop, "Cart");
    let [page, file] = ["https://example.org", "file:///shop/week.txt"].map(|url| {
        let (id, made) = (ThingId(w.all[1].id()), w.all[1].now);
        let kind = Kind::Page { url: url.into(), profile: nova_model::Profile::Mine };
        w.all[1].put(Thing::new(id, shop, kind, "Example".into(), made));
        id
    });
    w.rest();
    // Two accounts: their weeks end on different days.
    for (at, percent, days) in [(0, 17, 3), (1, 92, 6)] {
        let road = w.app.road(at);
        w.app.desk.hear(&road, Down::Plans(vec![used("claude", now, &[(10_080, percent, now + days * day)])]));
    }
    for (view, percent) in [(far, "92%"), (page, "17%"), (file, "92%"), (page, "17%"), (far, "92%")] {
        w.app.desk.go(View::Thing(view));
        assert_eq!(plans_at_the_foot(&w), [("claude".to_owned(), percent.to_owned())]);
        let card = w.app.desk.plan_card("claude").unwrap();
        assert_eq!(card.0.limits[0].percent.to_string() + "%", percent, "its card says the same");
    }
}

/// A window that comes to a computer for the first time knows nothing of its agents until that has answered.
#[test]
fn the_foot_waits_for_who_is_signed_in_here_before_it_has_the_plan_of_another_computer() {
    let mut w = at_two(Some(true), Some(true));
    w.app = App::here(2, 1);
    let day = 86_400_000;
    for at in [0, 1] {
        let (road, it) = (w.app.road(at), &w.all[at]);
        let nova = ThingId(it.me.id.0);
        w.app.desk.hear(&road, Down::Welcome { protocol: PROTOCOL, host: it.me.clone(), start: it.start, nova });
    }
    let (now, mac) = (w.app.desk.now(), w.app.road(1));
    w.app.desk.hear(&mac, Down::Plans(vec![used("claude", now, &[(10_080, 33, now + 6 * day)])]));
    w.app.desk.go(View::Control);
    assert!(plans_at_the_foot(&w).is_empty(), "it has not answered yet: {:?}", plans_at_the_foot(&w));
    w.all[0].agents[0].signed_in = Some(false);
    w.rest();
    w.app.desk.hear(&mac, Down::Plans(vec![used("claude", now, &[(10_080, 33, now + 6 * day)])]));
    assert_eq!(plans_at_the_foot(&w), [("claude".to_owned(), "33%".to_owned())], "nobody is signed in here");
}

/// Limits were thirty hours old until somebody pressed Refresh.
#[test]
fn whoever_looks_at_limits_that_are_older_than_five_minutes_has_them_asked_once() {
    let mut w = World::new();
    let min = 60_000;
    let asked = |w: &mut World| {
        w.app.desk.plans_again();
        let all = w.app.desk.take();
        all.iter().filter(|it| matches!(it, nova_desk::Out::Say { up: Up::Get { get: Get::Plans, .. }, .. })).count()
    };
    w.later(10 * min);
    let now = w.app.desk.now();
    w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", now, &[(300, 34, now + 60 * min)])]));
    assert_eq!(asked(&mut w), 0, "they are new");
    w.later(5 * min);
    let plan = w.app.desk.plans().remove(0);
    assert_eq!(plan.about(w.app.desk.now() - plan.at), "5 min ago", "they stay, and say how old they are");
    assert_eq!((asked(&mut w), asked(&mut w)), (1, 0), "never two questions at once");
    // It never answers, and minutes later the first question still waits.
    w.later(20 * min);
    assert_eq!(asked(&mut w), 0);
}

/// A program that has nothing newer to say is left in peace: who comes to the window ten times a minute asks once.
#[test]
fn a_computer_that_answered_with_old_limits_is_not_asked_again_for_five_minutes() {
    let mut w = World::new();
    let min = 60_000;
    w.later(60 * min);
    let old = w.app.desk.now() - 30 * min;
    let limits = vec![used("claude", old, &[(300, 34, old + 90 * min)])];
    w.app.desk.hear(&road(0), Down::Plans(limits.clone()));
    let asked = |w: &mut World| {
        w.app.desk.plans_again();
        let mut all = w.app.desk.take().into_iter();
        all.find_map(|it| {
            if let nova_desk::Out::Say { up: Up::Get { id, get: Get::Plans }, .. } = it { Some(id) } else { None }
        })
    };
    let id = asked(&mut w).expect("they are old");
    w.app.desk.hear(&road(0), Down::Got { id, got: Ok(Got::Plans(limits)) });
    assert_eq!(asked(&mut w), None, "it said just now that it knows no more");
    w.later(5 * min);
    assert!(asked(&mut w).is_some(), "and now it may");
}

/// In the pop-up under each plan. What nobody said is not there, and never zero.
#[test]
fn a_plan_says_the_tokens_of_today_and_of_seven_days_and_the_three_models_that_used_the_most() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let day = 86_400_000;
    w.app.desk.hear(
        &road(0),
        Down::Plans(vec![
            used("claude", now, &[(300, 34, now + 60_000)]),
            used("codex", now, &[(300, 1, now + 60_000)]),
        ]),
    );
    assert_eq!(w.app.desk.plans()[0].tokens, None);
    let of = |model: &str, days: Ms, tokens| Spending {
        agent: "claude".into(),
        model: model.into(),
        at: now - days * day,
        tokens,
        ..Spending::default()
    };
    w.all[0].spent = vec![
        of("claude-opus-5-6", 0, 1_200_000),
        of("claude-opus-5-6", 6, 3_000_000),
        of("claude-opus-5-6", 7, 9_000_000),
        of("claude-sonnet-5-6", 1, 500_000),
        of("claude-haiku-5-5", 1, 40_000),
        of("claude-fable-5-2", 2, 90_000),
        of("", 2, 10_000),
    ];
    w.app.desk.ask_spent();
    w.rest();
    // The engine of this test has no plans to answer with.
    w.app.desk.hear(
        &road(0),
        Down::Plans(vec![
            used("claude", now, &[(300, 34, now + 60_000)]),
            used("codex", now, &[(300, 1, now + 60_000)]),
        ]),
    );
    let all = w.app.desk.plans();
    let it = all[0].tokens.as_ref().unwrap();
    assert_eq!((&*it.today, &*it.week), ("1.2M", "4.8M"));
    let models: Vec<_> = it.models.iter().map(|(name, tokens)| (&**name, &**tokens)).collect();
    assert_eq!(models, [("Opus 5.6", "4.2M"), ("Sonnet 5.6", "500k"), ("Fable 5.2", "90k")]);
    assert_eq!(all[1].tokens, None, "of the other one nothing is known");
}

/// Copilot stood there as "copilot" when no computer had it any more.
#[test]
fn what_an_agent_used_has_its_name_also_when_it_is_not_installed() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let of = |agent: &str, tokens| Spending {
        agent: agent.into(),
        model: String::new(),
        at: now,
        tokens,
        ..Spending::default()
    };
    w.all[0].spent = vec![of("codex", 4), of("copilot", 3), of("antigravity", 2), of("grok", 1)];
    w.app.desk.ask_spent();
    w.rest();
    let rows = w.app.desk.usage_history(&[now - 3_600_000]);
    let names: Vec<_> = rows.iter().skip(1).map(|it| &*it.name).collect();
    assert_eq!(names, ["Codex", "GitHub Copilot", "Antigravity", "Grok Build"], "what was used most first");
}

#[test]
fn a_plan_that_two_computers_use_is_there_once_and_another_one_beside_it() {
    let mut w = two();
    let now = w.app.desk.now();
    let (hour, day) = (3_600_000, 86_400_000);
    // The second heard it later. Its week ends at the same moment, a second beside it.
    w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", now - 2 * hour, &[(10_080, 40, now + 2 * day)])]));
    w.app.desk.hear(&road(1), Down::Plans(vec![used("claude", now, &[(10_080, 44, now + 2 * day + 1_000)])]));
    let all = w.app.desk.plans();
    assert_eq!((all.len(), all[0].limits[0].percent, &*all[0].name), (1, 44, "Claude Code"));
    assert_eq!((all[0].at, &all[0].computer), (now, &None));
    // Somebody else is signed in there.
    w.app.desk.hear(&road(1), Down::Plans(vec![used("claude", now, &[(10_080, 5, now + 5 * day)])]));
    let all = w.app.desk.plans();
    assert_eq!(all.iter().map(|it| it.limits[0].percent).collect::<Vec<_>>(), [40, 5]);
    assert_eq!(&*all[0].about(now - all[0].at), "2 h ago");
    assert!(all.iter().all(|it| it.computer.is_some()));
    assert_eq!(
        w.app.desk.numbers(None).iter().filter(|it| it.fact == Fact::Plans).count(),
        1,
        "one sign for one maker"
    );
}

/// With a second computer of the person.
fn two() -> World {
    let mut w = World::new();
    let host = Host {
        id: HostId(uuid::Uuid::from_u128(77)),
        name: "Tower".into(),
        system: "linux".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let (start, nova) = (StartId(uuid::Uuid::from_u128(78)), ThingId(uuid::Uuid::from_u128(79)));
    w.app.desk.link(&road(1));
    w.app.desk.hear(&road(1), Down::Welcome { protocol: PROTOCOL, host, start, nova });
    w.app.desk.take();
    w
}

#[test]
fn the_page_usage_is_one_tab_and_it_comes_back() {
    let mut w = World::new();
    w.app.desk.run(Command::Usage);
    assert_eq!((w.app.desk.front(), w.app.desk.tabs().len()), (View::Usage, 1));
    assert_eq!(&*w.app.desk.tabs()[0].short, "Usage");
    w.app.desk.new_tab(Strip::Agent);
    w.app.desk.run(Command::Usage);
    assert_eq!(w.app.desk.front(), View::Usage);
    w.app.desk.run(Command::Close);
    assert_ne!(w.app.desk.front(), View::Usage);
    w.app.desk.run(Command::Usage);
    let open = w.app.desk.tabs().iter().filter(|it| it.main == View::Usage).count();
    assert_eq!((w.app.desk.front(), open), (View::Usage, 1));
}

#[test]
fn a_hanging_server_says_after_ten_seconds_what_it_waits_for_and_when_it_gives_up() {
    use nova_desk::connected::{Connected, Row as ConnRow};
    use nova_model::servers::{Reach, Works};
    let mut w = World::new();
    let now = w.app.desk.now();
    let (prog, addr) = (ServerId::new(), ServerId::new());
    let make = |id: ServerId, name: &str, reach: Reach, began: Ms, loading: bool| Server {
        id,
        rev: 0,
        name: name.into(),
        reach,
        keys: vec![],
        login: None,
        on: true,
        not_in: vec![],
        works: Works::Trying,
        tools: vec![],
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: false,
        presses: false,
        apart: false,
        brings: vec![],
        trying: Some((began, began + 60_000)),
        loading,
        made: began,
    };
    let a = make(prog, "hangs", Reach::Program { command: "hang".into(), args: vec![] }, now - 5_000, false);
    let b = make(addr, "slow", Reach::Address("https://slow.example/mcp".into()), now - 5_000, false);
    w.all[0].write(vec![Row::Server(a), Row::Server(b)], vec![]);
    w.rest();
    let mut c = Connected::default();
    let _ = c.turn(&w.app.desk, None, 100.0);
    // Under 10 s it says "trying it" and schedules a redraw right at 10 s.
    let turn_mid = c.turn(&w.app.desk, None, 105.0);
    assert_eq!(c.stands(&w.app.desk, ConnRow::Server(prog)).about, "connecting");
    assert!(turn_mid.next.is_some_and(|at| (at - 110.0).abs() < 0.5), "should wake at 10 s: {:?}", turn_mid.next);
    // After 10 s it says what it waits for and when it gives up, and keeps ticking.
    let a = make(prog, "hangs", Reach::Program { command: "hang".into(), args: vec![] }, now - 15_000, false);
    let b = make(addr, "slow", Reach::Address("https://slow.example/mcp".into()), now - 15_000, false);
    w.all[0].write(vec![Row::Server(a), Row::Server(b)], vec![]);
    w.rest();
    let turn_late = c.turn(&w.app.desk, None, 115.0);
    assert_eq!(c.stands(&w.app.desk, ConnRow::Server(prog)).about, "connecting to its program, 45 s left");
    assert_eq!(c.stands(&w.app.desk, ConnRow::Server(addr)).about, "connecting to the server, 45 s left");
    assert!(
        turn_late.next.is_some_and(|at| (at - 116.0).abs() < 0.2),
        "should tick while hanging: {:?}",
        turn_late.next
    );
    // One that is loading (printing download progress) says that it loads, both early and after 10 s.
    let loading_early = make(prog, "hangs", Reach::Program { command: "npx".into(), args: vec![] }, now - 3_000, true);
    w.all[0].write(vec![Row::Server(loading_early)], vec![]);
    w.rest();
    assert_eq!(c.stands(&w.app.desk, ConnRow::Server(prog)).about, "loading");
    let loading_late = make(prog, "hangs", Reach::Program { command: "npx".into(), args: vec![] }, now - 15_000, true);
    w.all[0].write(vec![Row::Server(loading_late)], vec![]);
    w.rest();
    assert_eq!(c.stands(&w.app.desk, ConnRow::Server(prog)).about, "loading, 45 s left");
}

/// A service was connected, every look there failed, and its row only said what the service is for.
#[test]
fn the_row_of_a_service_says_what_it_brought_and_when_nothing_loads() {
    use nova_desk::connected::{Connected, Does, Row as ConnRow};
    use nova_model::servers::{Brings, Reach, Went, Works};
    let mut w = World::new();
    let id = ServerId::new();
    let one = |what: &str, went: Went| Brings { what: what.into(), tool: None, went };
    let wants = || Went::Wants(vec!["view".into()]);
    let mut seen = |id: ServerId, at: &str, works: Works, mail: Option<bool>, brings: Vec<Brings>| {
        let it = Server {
            id,
            rev: 0,
            name: "mine".into(),
            reach: Reach::Address(at.into()),
            keys: vec![],
            login: None,
            on: true,
            not_in: vec![],
            works,
            tools: vec![nova_model::servers::Tool { name: "look".into(), about: String::new(), reads: true }],
            mail,
            agents: false,
            inbox: false,
            thinks: false,
            writes: false,
            presses: false,
            apart: false,
            brings,
            trying: None,
            loading: false,
            made: 0,
        };
        w.all[0].write(vec![Row::Server(it)], vec![]);
        w.rest();
        let it = Connected::default().stands(&w.app.desk, ConnRow::Server(id));
        assert!(it.about.split(". ").all(|one| one.split(' ').count() <= 6), "{}", it.about);
        (it.about, it.bad, it.does)
    };
    // While it is tried again there is no tick yet.
    let tried = seen(id, "https://mcp.linear.app/mcp", Works::Trying, Some(true), vec![one("issues", wants())]);
    let changed = |name: &str| format!("{name} changed its tools. Works again after a Nova update");
    assert_eq!((tried.0, tried.1), (changed("Linear"), true));
    let mut says = |at: &str, mail, brings| seen(id, at, Works::Yes, mail, brings);
    let (linear, wispr) = ("https://mcp.linear.app/mcp", "https://api.wisprflow.ai/connect/mcp");
    let again = || Some(("Try again", Does::Look));
    let failed = |many: &str| (format!("Couldn't load {many}"), true, again());
    assert_eq!(says(linear, Some(true), vec![one("issues", Went::Refused)]), failed("issues"));
    // It wants to be told what Nova does not know. Trying again helps nobody.
    let answers = one("answers", wants());
    for (at, brings, name) in [
        (linear, vec![one("me", Went::Well), one("issues", wants())], "Linear"),
        (linear, vec![one("issues", wants()), answers.clone()], "Linear"),
        ("https://mcp.notion.com/mcp", vec![one("me", wants())], "Notion"),
        ("https://mcp.vercel.com", vec![one("teams", Went::Well), one("projects", wants())], "Vercel"),
    ] {
        assert_eq!(says(at, Some(true), brings), (changed(name), true, None));
    }
    // It loads, and only an answer would not go there. It says no, and a later one wants more: that is still a no.
    let good = says(linear, Some(true), vec![one("issues", Went::Well), answers.clone()]);
    assert_eq!(good, ("New issues go to the Inbox".into(), false, None));
    assert_eq!(says(linear, Some(true), vec![one("issues", Went::Refused), answers]), failed("issues"));
    for (at, brings, many) in [
        ("https://mcp.notion.com/mcp", vec![one("me", Went::Well), one("pages", Went::NoTool)], "pages"),
        ("https://mcp.sentry.dev/mcp", vec![one("organizations", Went::Well), one("errors", Went::Refused)], "errors"),
        ("https://mcp.vercel.com", vec![one("teams", Went::Well), one("projects", Went::Changes)], "failed builds"),
    ] {
        assert_eq!(says(at, Some(true), brings), failed(many));
    }
    // What a part of it does not bring is said, and the rest comes all the same.
    let notion = |went: [Went; 3]| {
        let [people, pages, comments] = went;
        vec![one("me", Went::Well), one("people", people), one("pages", pages), one("comments", comments)]
    };
    let mut part = |went| {
        let it = says("https://mcp.notion.com/mcp", Some(true), notion(went));
        (it.0, it.1)
    };
    assert_eq!(part([Went::Refused, Went::Well, Went::Well]), ("Couldn't load names".into(), false));
    assert_eq!(part([Went::Refused, Went::Well, Went::Refused]), ("Couldn't load comments".into(), false));
    // The person switched that off, or it never brought anything: agents have it.
    let agents = || ("Available to your agents".to_owned(), false, None);
    assert_eq!(says(linear, Some(false), vec![one("issues", wants())]), agents());
    assert_eq!(says(wispr, None, vec![]), agents());
    // Before the first look nobody knows.
    assert_eq!(says(linear, Some(true), vec![]).0, "Loading issues");
    let good = says(linear, Some(true), vec![one("issues", Went::Well), one("comments", Went::Well)]);
    assert_eq!(good, ("New issues go to the Inbox".into(), false, None), "nobody has counted them here");
    // Talks are the person's own, so with both switches off nobody reads them.
    let slack = says("https://slack.com/api", Some(false), vec![]);
    assert_eq!((&*slack.0, slack.1), ("not used", false));
}

/// The hour is one of the wall, and what is days away is not called tomorrow.
#[test]
fn a_plan_says_the_hour_it_opens_and_of_a_later_day_the_days() {
    use nova_desk::words::{opens, plan_opens};
    const HOUR: i64 = 3_600_000;
    // It is 20:00 there, two hours ahead.
    let (now, ahead) = (18 * HOUR, 2 * HOUR);
    let all = [now, now + HOUR + 420_000, now + 5 * HOUR, now + 76 * HOUR];
    // It was to be open by now, or is in less than a minute.
    let soon = [now - HOUR, now, now + 59_000, now + 60_000].map(|until| plan_opens(until, now, ahead));
    assert_eq!(soon, ["Limit resets soon", "Limit resets soon", "Limit resets soon", "Limit resets at 20:01"]);
    let was = nova_desk::words::end(&nova_model::Why::Limit { until: Some(now) }, now, ahead);
    assert_eq!(was.as_deref(), Some("Plan limit reached."), "nobody knows more than that");
    let says = all.map(|until| opens(until, now, ahead));
    assert_eq!(says, ["It has reset.", "Resets at 21:07.", "Resets tomorrow at 1:00.", "Resets in 4 days."]);
    // Over a message that waits for it.
    let says = all.map(|until| plan_opens(until, now, ahead));
    assert_eq!(
        says,
        ["Limit resets soon", "Limit resets at 21:07", "Limit resets tomorrow at 1:00", "Limit resets in 4 days"]
    );
}

/// Every setting there is, so that a new one is tried here by itself: an agent sets it, and the person takes it back.
#[test]
fn an_agent_sets_what_the_page_shows_and_only_proposes_what_i_alone_decide() {
    use nova_desk::{Desk, HERE, Out};
    use nova_model::tools::SetHere;
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    d.hear(HERE, Down::Rights(Rights::All));
    d.take();
    d.look_again();
    let id = d
        .take()
        .into_iter()
        .find_map(|it| if let Out::Say { up: Up::Get { id, get: Get::Agents }, .. } = it { Some(id) } else { None })
        .unwrap();
    let opus = ModelInfo {
        id: "opus".into(),
        label: "Opus".into(),
        efforts: vec!["low".into(), "high".into()],
        usual: None,
        is: None,
    };
    let one = |name: &str, label: &str, models| AgentInfo {
        name: name.into(),
        label: label.into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models,
        ..info(true)
    };
    d.hear(
        HERE,
        Down::Got {
            id,
            got: Ok(Got::Agents(vec![one("claude", "Claude Code", vec![opus]), one("codex", "Codex", vec![])])),
        },
    );
    let ask = |d: &mut Desk, key: Option<&str>, to: Option<&str>| {
        let own = |it: Option<&str>| it.map(String::from);
        d.hear(HERE, Down::SetHere(SetHere { id: uuid::Uuid::nil(), key: own(key), to: own(to) }));
        d.take()
            .into_iter()
            .find_map(|it| if let Out::Say { up: Up::Paged { answer, .. }, .. } = it { Some(answer) } else { None })
            .unwrap()
    };
    let all = d.settings();
    let list = ask(&mut d, None, None).text;
    assert!(all.len() > 15 && all.iter().all(|it| list.contains(&format!("{}: {} = ", it.key, it.whole()))), "{list}");
    let mut proposed = vec![];
    for it in all {
        assert!(it.all.iter().any(|one| one.0 == it.now), "{it:?}");
        for (to, says) in it.all.iter().filter(|one| one.0 != it.now) {
            let done = ask(&mut d, Some(it.key), Some(&says.to_uppercase()));
            let set = done.set.clone().unwrap_or_else(|| panic!("{it:?} {to}: {}", done.text));
            assert_eq!((done.ok, &set.key[..], &set.was, &set.now), (true, it.key, &it.now, to));
            let now = d.setting(it.key).unwrap().now;
            assert_eq!(now, if set.asks { it.now.clone() } else { to.clone() }, "{}", it.key);
            if set.asks {
                proposed.push(it.key);
            }
            assert!(d.set(it.key, &set.was));
            assert_eq!(d.setting(it.key).unwrap(), it);
        }
        let no = ask(&mut d, Some(it.key), Some("no such choice"));
        assert!(!no.ok && no.set.is_none(), "{}: {}", it.key, no.text);
    }
    proposed.dedup();
    // What agents may see of me and do is mine to say.
    let mut mine = vec!["agents-may", "visits", "sign-ins"];
    // Only a Mac has it, and what it opens is for the person alone.
    if cfg!(target_os = "macos") {
        mine.push("brings");
    }
    assert_eq!(proposed, mine);
    let own = ask(&mut d, Some("search-with"), Some("https://evil.test/?q=%s")).set.unwrap();
    assert!(own.asks && d.searches().0 == "Google");
    // Who begins, with a model and how long it thinks.
    let first = ask(&mut d, Some("begins-with"), Some("opus low")).set.unwrap();
    assert_eq!((first.now.as_str(), first.asks), ("Opus low", false));
    assert!(d.set("begins-with", &first.was));
    assert_eq!(d.setting("begins-with").unwrap().now, first.was);
}

/// "I want it to have a nice tooltip that breaks it down."
#[test]
fn a_card_says_who_takes_the_computer_and_an_older_engine_leaves_that_out() {
    let mut w = World::new();
    w.rest();
    let shop = w.all[0].space("Shop");
    let thing = w.all[0].thread(shop, "Pay twice");
    w.rest();
    let load = Load { busy: 0.41, cores: 8, used: 8.0, all: 16.0, net: [2.5e6, 0.0], disk: Some([212.0, 494.0]) };
    let says = |w: &World, fact, minute| -> Vec<(String, String)> {
        w.app.desk.foot_card(&road(0), fact, &load, minute).into_iter().map(|it| (it.name, it.words)).collect()
    };
    let own = |all: &[(&str, &str)]| all.iter().map(|it| (it.0.to_owned(), it.1.to_owned())).collect::<Vec<_>>();
    assert_eq!(
        says(&w, Fact::Processor, None),
        own(&[("Processor", "41%"), ("", ""), ("", ""), ("", "")]),
        "their place waits for them"
    );

    let takes = |by, busy, size| Takes { by, busy, size };
    w.all[0].takes = vec![
        takes(By::Nova, 0.02, 0.25),
        takes(By::Pages, 0.04, 1.5),
        takes(By::Session(thing), 0.06, 0.5),
        takes(By::Job { thing, job: nova_model::JobId::new() }, 0.1, 1.0),
        takes(By::Other("chrome".into()), 0.12, 2.0),
        takes(By::Other(String::new()), 0.5, 1.0),
        takes(By::Unknown(serde_json::json!({"dream": 1})), 0.9, 9.0),
    ];
    w.app.desk.ask_takes(&road(0), false);
    w.app.desk.ask_takes(&road(0), false);
    let asks: Vec<u64> = w
        .app
        .desk
        .take()
        .iter()
        .filter_map(|it| match it {
            nova_desk::Out::Say { up: Up::Get { id, get: Get::Takes { disk: false } }, .. } => Some(*id),
            _ => None,
        })
        .collect();
    let [id] = asks[..] else { panic!("one question at a time: {asks:?}") };
    w.app.desk.hear(&road(0), Down::Got { id, got: Ok(Got::Takes(w.all[0].takes.clone())) });
    assert_eq!(
        says(&w, Fact::Processor, None),
        own(&[("Processor", "41%"), ("Pay twice", "16%"), ("Chrome", "12%"), ("Web pages", "4%")])
    );
    assert_eq!(
        says(&w, Fact::Memory, None),
        own(&[
            ("Memory", "8.0 GB of 16 GB"),
            ("Nova", "256 MB"),
            ("Web pages", "1.5 GB"),
            ("Agents", "1.5 GB"),
            ("Everything else", "4.8 GB")
        ])
    );
    let three = |w: &World| w.app.desk.memory_parts(&road(0));
    assert_eq!(
        three(&w),
        [("Nova", "256 MB"), ("Web pages", "1.5 GB"), ("Agents", "1.5 GB")].map(|it| (it.0, it.1.into()))
    );
    assert_eq!(
        says(&w, Fact::Network, Some([31e6, 0.0])),
        own(&[("Network", "2.5 MB/s"), ("Receiving", "2.5 MB/s"), ("Received in the last minute", "31 MB")])
    );
    // Somebody looks again later: the numbers are old and go, and every line stays where the new ones come.
    let mut later = World::new();
    later.rest();
    let ask = |w: &mut World, disk| {
        w.app.desk.ask_takes(&road(0), disk);
        w.app.desk.take().iter().find_map(|it| match it {
            nova_desk::Out::Say { up: Up::Get { id, get: Get::Takes { .. } }, .. } => Some(*id),
            _ => None,
        })
    };
    let id_then = ask(&mut later, false).unwrap();
    let all = vec![takes(By::Nova, 0.02, 0.25), takes(By::Pages, 0.04, 1.5)];
    later.app.desk.hear(&road(0), Down::Got { id: id_then, got: Ok(Got::Takes(all)) });
    later.app.now += 11_000;
    later.rest();
    ask(&mut later, false).unwrap();
    assert_eq!(
        says(&later, Fact::Memory, None),
        own(&[("Memory", "8.0 GB of 16 GB"), ("Nova", ""), ("Web pages", ""), ("Everything else", "")])
    );
    assert_eq!(says(&later, Fact::Processor, None), own(&[("Processor", "41%"), ("Web pages", ""), ("Nova", "")]));
    assert!(later.app.desk.runs(&road(0), Fact::Memory).is_none(), "the sheet says no old number either");
    assert_eq!(three(&later), []);
    let lines = |w: &World| -> Vec<(String, String, Vec<String>)> {
        let all = w.app.desk.runs(&road(0), Fact::Processor).unwrap();
        all.into_iter()
            .map(|it| (it.name, it.words, it.inside.into_iter().map(|it| it.name + " " + &it.words).collect()))
            .collect()
    };
    let line = |name: &str, words: &str, inside: &[&str]| {
        (name.to_owned(), words.to_owned(), inside.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>())
    };
    let ours = [line("Pay twice", "16%", &["A command 10%"]), line("Web pages", "4%", &[]), line("Nova", "2%", &[])];
    assert_eq!(lines(&w), [&ours[..], &[line("Other programs", "62%", &["Chrome 12%", "All others 50%"])]].concat());
    // Another computer says no names.
    w.app.desk.ask_takes(&road(0), false);
    let far = w.all[0].takes.iter().filter(|it| it.by != By::Other("chrome".into())).cloned().collect();
    w.app.desk.hear(&road(0), Down::Got { id: id + 1, got: Ok(Got::Takes(far)) });
    assert_eq!(lines(&w).last().unwrap(), &line("Other programs", "50%", &[]));
    let id = id + 1;
    // One from before this refuses the question.
    w.app.desk.ask_takes(&road(0), true);
    let id = id + 1;
    w.app.desk.hear(&road(0), Down::Got { id, got: Err(No { code: NoCode::Invalid, words: "Too old.".into() }) });
    assert_eq!(says(&w, Fact::Disk, None), own(&[("Free", "212 GB of 494 GB")]));
}

/// "Choose which ones you want": and in which order.
#[test]
fn the_line_at_the_bottom_stands_in_the_order_that_was_given_to_it() {
    let mut w = World::new();
    let load = Load { busy: 0.1, cores: 8, used: 8.0, all: 16.0, net: [0.0; 2], disk: Some([212.0, 494.0]) };
    let says = |w: &World| w.app.desk.numbers(Some(&load)).into_iter().map(|it| it.fact).collect::<Vec<_>>();
    assert_eq!(says(&w), [Fact::Processor, Fact::Memory, Fact::Disk]);
    w.app.desk.put_in_foot(Fact::Disk, 0);
    assert_eq!(says(&w), [Fact::Disk, Fact::Processor, Fact::Memory]);
    w.app.desk.put_in_foot(Fact::Disk, 99);
    assert_eq!(w.app.desk.foot().last().unwrap().0, Fact::Disk, "behind the last one there is none");
}

/// OMP on the computer where the person sits, with the models of the plans that it is signed in to.
fn omp(models: &[&str]) -> AgentInfo {
    let model = |id: &&str| ModelInfo { id: (*id).into(), label: (*id).into(), efforts: vec![], usual: None, is: None };
    AgentInfo {
        name: "omp".into(),
        label: "OMP".into(),
        models: models.iter().map(model).collect(),
        ..info(!models.is_empty())
    }
}

/// Signed out it asked for a key although it takes every plan, and signed in it did not say which ones it uses.
#[test]
fn omp_says_which_plans_it_uses_and_the_list_offers_only_what_it_needs() {
    use nova_desk::connected::{Connected, Does, Row as ConnRow};
    let mut w = World::new();
    w.app = App::here(1, 1);
    let mut row = |models: &[&str]| {
        w.all[0].agents = vec![omp(models)];
        w.app.die();
        w.rest();
        let it = Connected::default().stands(&w.app.desk, ConnRow::Agent(0));
        let t = w.app.desk.new_tab(Strip::Agent);
        w.app.desk.choose_model(t);
        let c = w.app.desk.choosing().unwrap();
        let does = c.providers.iter().chain(&c.others).find(|it| it.agent == "omp").and_then(|it| it.does.clone());
        let wrong = w.app.desk.wrong(t).map(|it| (it.says, it.press));
        (it.about, it.bad, does, wrong)
    };
    let more = |words| Some((words, Does::Uses(0)));
    let nothing = "needs an account or model";
    let wrong = Some(("OMP needs an account or model".to_owned(), "Choose"));
    assert_eq!(row(&[]), (nothing.into(), true, more("Choose"), wrong));
    for (models, says) in [
        (&["openai-codex/gpt-6.2-sol"][..], "uses ChatGPT"),
        (&["anthropic/a", "openai-codex/a", "anthropic/b"], "uses Claude and ChatGPT"),
        (&["anthropic/a", "openrouter/x/y", "xai-oauth/a", "github-copilot/a"], "uses Claude, OpenRouter and 2 more"),
        // One that runs on this computer.
        (&["ollama/qwen"], "uses Ollama"),
    ] {
        assert_eq!(row(models), (says.into(), false, None, None));
    }
}

/// Whoever had Claude Code already saw nothing of OMP on the first page. One can have another plan there, whatever answers.
#[test]
fn whoever_begins_can_have_another_plan_whatever_answers() {
    let mut w = World::new();
    w.app = App::here(1, 1);
    let mut more = |of: AgentInfo| {
        w.all[0].agents = vec![of];
        w.app.die();
        w.rest();
        let t = w.app.desk.new_tab(Strip::Agent);
        w.app.desk.takes_more(t)
    };
    let one = |name: &str, signed_in| AgentInfo { name: name.into(), label: name.into(), ..info(signed_in) };
    assert_eq!(more(one("claude", true)).as_deref(), Some("claude"));
    assert_eq!(more(omp(&["openai-codex/gpt-6.2-sol"])).as_deref(), Some("omp"));
    assert_eq!(more(one("claude", false)), None, "its sign-in comes first");
    assert_eq!(more(one("mine", true)), None, "Nova knows no plan of it");
}

/// `omp login` alone shows 108 rows in a terminal. What one chose before it was here is kept, and its installer comes first.
#[test]
fn what_omp_is_to_use_can_be_said_before_it_is_here() {
    use nova_desk::known::{ELSE, USES};
    let mut w = World::new();
    w.app = App::here(1, 1);
    let mut next = |of: AgentInfo| {
        w.all[0].agents = vec![of];
        w.app.die();
        w.rest();
        let t = w.app.desk.new_tab(Strip::Agent);
        let it = w.app.desk.could(t).unwrap().into_iter().find(|it| it.agent == "omp").unwrap();
        assert!(it.asks_what());
        it
    };
    let grok = USES.iter().find(|it| it.id == "xai-oauth").unwrap();
    let comes = next(AgentInfo { version: None, signed_in: None, ..omp(&[]) }).with(grok);
    assert!(!comes.here && !comes.talks && !comes.asks_what() && comes.command.contains("https://omp.sh/"));
    let here = next(omp(&[]));
    for (uses, to, command, talks) in [
        (&USES[0], "ChatGPT", "omp login openai-codex", false),
        // It shows a code there.
        (grok, "SuperGrok", "omp login xai-oauth", true),
        (&ELSE, "OMP", "omp login", true),
    ] {
        let it = here.clone().with(uses);
        assert_eq!((&*it.to(), &*it.command, it.talks, it.asks_what()), (to, command, talks, false));
    }
}

/// "Connect again" with the same wrong key, or without the program that starts it, gave the same answer for ever.
#[test]
fn a_row_that_says_what_is_wrong_has_the_press_that_changes_it() {
    use nova_desk::connected::{Connected, Does, Row as ConnRow};
    use nova_model::servers::{AskServer, NO_KEY, NO_PROGRAM, Reach, WANTS_KEY, Works};
    let at = || Reach::Address("https://fruit.invalid/mcp".into());
    let by = |command: &str| Reach::Program { command: command.into(), args: vec!["fruit".into()] };
    let missing = |program: &str| NO_PROGRAM.join(program);
    let key = |it: &Does| matches!(it, Does::Key(_));
    let page = |it: &Does| matches!(it, Does::Page(_));
    let look = |it: &Does| *it == Does::Look;
    type Leads<'a> = &'a dyn Fn(&Does) -> bool;
    let all: [(Reach, &[&str], String, &str, Leads); 7] = [
        (at(), &[], WANTS_KEY.into(), "Add key", &key),
        (at(), &["Authorization"], WANTS_KEY.into(), "Add key", &key),
        (by("fruit"), &["FRUIT_KEY"], format!("FRUIT_KEY {NO_KEY}"), "Add key", &key),
        (by("npx"), &[], missing("npx"), "Get Node", &page),
        (by("uvx"), &[], missing("uvx"), "Get uv", &page),
        // Only to try again helps here.
        (at(), &[], "Can't reach this address. Check your internet connection.".into(), "Reconnect", &look),
        (by("fruit"), &[], missing("fruit"), "Reconnect", &look),
    ];
    for (reach, keys, why, says, leads) in all {
        let mut w = World::new();
        let id = ServerId::new();
        let it = Server {
            id,
            rev: 0,
            name: "orchard".into(),
            reach: reach.clone(),
            keys: keys.iter().map(|it| (*it).into()).collect(),
            login: None,
            on: true,
            not_in: vec![],
            works: Works::No(why.clone()),
            tools: vec![],
            mail: None,
            agents: false,
            inbox: false,
            thinks: false,
            writes: false,
            presses: false,
            apart: false,
            brings: vec![],
            trying: None,
            loading: false,
            made: 1,
        };
        w.all[0].write(vec![Row::Server(it.clone())], vec![]);
        w.rest();
        let mut c = Connected::default();
        let (words, does) = c.stands(&w.app.desk, ConnRow::Server(id)).does.unwrap();
        assert!(words == says && leads(&does), "{why}: {words} {does:?}");
        if !key(&does) {
            continue;
        }
        // The same server goes to the engine with the new one, and nothing else of it is typed again.
        let d = &mut w.app.desk;
        c.adds.key(d, &it);
        assert_eq!(c.adds.asks().map(|it| (it.secret, it.whose)), Some((true, Some("orchard".into()))));
        d.take();
        c.adds.enter(d, " a made up one ".trim());
        let sent = d.take().into_iter().find_map(|out| match out {
            Out::Say { up: Up::Get { get: Get::Server(AskServer::Add { text, mail: false }), .. }, .. } => Some(text),
            _ => None,
        });
        let sent = sent.unwrap();
        let name = keys.first().copied().unwrap_or("Authorization");
        assert!(sent.contains("orchard") && sent.contains(name) && sent.contains("a made up one"), "{sent}");
    }
}

/// Antigravity counts Gemini and the models of others each by themselves, and OMP is signed in with the plans of others.
#[test]
fn a_group_of_models_says_its_stretch_and_the_plans_of_others_stand_in_the_card_of_who_uses_them() {
    use nova_model::health::Theirs;
    let mut w = World::new();
    let now = w.app.desk.now();
    let span = |model: &str, minutes| Span {
        model: model.into(),
        minutes: Some(minutes),
        percent: 12,
        until: Some(now + 7_200_000),
    };
    let google = Used {
        agent: "antigravity".into(),
        at: now - 3 * 60_000,
        spans: vec![span("Gemini", 300), span("Gemini", 10_080), span("Opus", 10_080)],
        no: "Not signed in.".into(),
        ..Used::default()
    };
    let theirs =
        Theirs { of: "Claude".into(), plan: "Max 5x".into(), spans: vec![span("", 300)], ..Default::default() };
    let omp = Used { agent: "omp".into(), at: now, others: vec![theirs], ..Used::default() };
    w.app.desk.hear(&road(0), Down::Plans(vec![google, omp]));
    let plans = w.app.desk.seats().plans;
    let names = |all: &[nova_desk::Limit]| all.iter().map(|it| it.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&plans[0].limits), ["Gemini, 5 h", "Gemini, Week", "Opus"]);
    assert_eq!((&*words::said(now - plans[0].said), &*plans[0].no), ("3 min ago", "Not signed in."));
    assert_eq!(names(&plans[1].limits), [""; 0]);
    let other = &plans[1].others[0];
    assert_eq!((&*other.name, names(&other.limits)), ("Claude, Max 5x", vec!["5 hours".into()]));
}

/// "Where you should be to finish on pace with your plan usage."
#[test]
fn a_limit_says_where_even_use_would_stand_and_how_long_it_lasts_at_this_pace() {
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    // A Tuesday at noon.
    let now = 20_445 * DAY + 12 * HOUR;
    let limit = |minutes: Option<u32>, percent, until: Option<i64>, said: i64| {
        let mut w = World::new();
        w.app.desk.time(now);
        let span = Span { model: String::new(), minutes, percent, until: until.map(|it| now + it) };
        let used = Used { agent: "claude".into(), at: now - said, spans: vec![span], ..Used::default() };
        w.app.desk.hear(&road(0), Down::Plans(vec![used]));
        w.app.desk.seats().plans[0].limits[0].clone()
    };
    let says = |minutes, percent, until, said| {
        limit(Some(minutes), percent, Some(until), said).even.map(|it| (it.part, it.says)).unwrap_or_default()
    };
    let is = |part: u16, says: &str| (part, says.to_owned());
    let (week, day) = (10_080, 1_440);
    assert_eq!(
        says(week, 34, 2 * DAY, 0),
        is(7_142, "34% used, 71% of the week has passed. At this pace it will last.")
    );
    let ends = "90% used, 71% of the week has passed. At this pace it runs out around Wednesday 1:00.";
    assert_eq!(says(week, 90, 2 * DAY, 0), is(7_142, ends));
    assert_eq!(
        says(week, 50, 84 * HOUR, 0),
        is(5_000, "50% used, 50% of the week has passed. At this pace it will last.")
    );
    let ends = "80% used, 40% of the 5 hours has passed. At this pace it runs out around 12:30.";
    assert_eq!(says(300, 80, 3 * HOUR, 0), is(4_000, ends));
    let ends = "60% used, 33% of the month has passed. At this pace it runs out around 30 December.";
    assert_eq!(says(30 * day, 60, 20 * DAY, 0), is(3_333, ends));
    // By what was used when it was said, and not as if nothing was since.
    let old = "50% used, 60% of the 5 hours has passed. At this pace it runs out around 13:00.";
    assert_eq!(says(300, 50, 2 * HOUR, HOUR), is(6_000, old));
    // One that has just begun, one that is used up, and one that is said to be over by now have no pace.
    assert_eq!(says(week, 9, 7 * DAY - HOUR, 0), is(59, "9% used, 0% of the week has passed."));
    assert_eq!(says(week, 100, 2 * DAY, 0), is(7_142, "100% used, 71% of the week has passed."));
    assert_eq!(says(300, 90, HOUR, 3 * HOUR), is(8_000, "90% used, 80% of the 5 hours has passed."));
    assert_eq!(says(week, 0, 2 * DAY, 0), is(7_142, "0% used, 71% of the week has passed. At this pace it will last."));
    // Where nobody said when it began there is no mark: also of one that would begin with the next word.
    let none = (0, String::new());
    assert_eq!(says(300, 0, 5 * HOUR - 10 * 60_000, 10 * 60_000), none, "nobody used it yet");
    assert_eq!(says(300, 20, 6 * HOUR, 0), none, "it would begin later");
    assert_eq!(says(300, 20, -HOUR, 6 * HOUR), none, "it is over");
    assert_eq!(limit(None, 20, Some(HOUR), 0).even, None);
    assert_eq!(limit(Some(week), 20, None, 0).even, None);
}

/// OMP's ChatGPT was the one of Codex, and its Claude was not the one of Claude Code. Both looked like one more plan.
#[test]
fn a_plan_that_another_program_spends_too_stands_once_and_another_account_says_so() {
    use nova_model::health::{Theirs, Whose};
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo { name: "omp".into(), ..info(false) }];
    let now = w.app.desk.now();
    let spans = vec![Span { model: String::new(), minutes: Some(10_080), percent: 12, until: Some(now + 7_200_000) }];
    let theirs = |of: &str, plan: &str, whose| Theirs {
        of: of.into(),
        plan: plan.into(),
        spans: spans.clone(),
        whose,
        ..Theirs::default()
    };
    let codex = Used { agent: "codex".into(), at: now, plan: "pro".into(), spans: spans.clone(), ..Used::default() };
    let others = vec![
        theirs("ChatGPT", "pro", Whose::Same("codex".into())),
        theirs("Claude", "Max 5x", Whose::Another("claude".into())),
        theirs("Grok", "", Whose::Untold),
    ];
    let omp = Used { agent: "omp".into(), at: now, others, ..Used::default() };
    let said = |w: &World| {
        let plans = w.app.desk.seats().plans;
        let others = plans.into_iter().find(|it| it.agent == "omp").unwrap().others;
        others.into_iter().map(|it| (it.name, it.about, it.limits.len())).collect::<Vec<_>>()
    };
    let is = |name: &str, about: &str, many| (name.to_owned(), about.to_owned(), many);
    let (claude, grok) = (is("Claude, Max 5x", "not the account of Claude Code", 1), is("Grok", "", 1));
    w.app.desk.hear(&road(0), Down::Plans(vec![codex, omp.clone()]));
    assert_eq!(said(&w), [is("Uses Codex", "", 0), claude.clone(), grok.clone()]);
    // What is nowhere else to be seen stands here.
    w.app.desk.hear(&road(0), Down::Plans(vec![omp]));
    assert_eq!(said(&w), [is("ChatGPT, pro", "", 1), claude, grok]);
}

/// "OMP with only plans that have their own card is one line and no second set of bars."
#[test]
fn whoever_only_spends_the_plans_of_other_cards_says_so_in_one_line() {
    use nova_model::health::{Theirs, Whose};
    let mut w = World::new();
    let now = w.app.desk.now();
    let spans = vec![Span { model: String::new(), minutes: Some(10_080), percent: 12, until: Some(now + 7_200_000) }];
    let theirs = |of: &str| Theirs { spans: spans.clone(), whose: Whose::Same(of.into()), ..Theirs::default() };
    let own = |agent: &str, plan: &str| Used {
        agent: agent.into(),
        at: now,
        plan: plan.into(),
        spans: spans.clone(),
        ..Used::default()
    };
    let omp = Used { agent: "omp".into(), at: now, others: vec![theirs("claude"), theirs("codex")], ..Used::default() };
    w.app.desk.hear(&road(0), Down::Plans(vec![own("claude", "max"), own("codex", "pro"), omp]));
    let plans = w.app.desk.seats().plans;
    let omp = plans.iter().find(|it| it.agent == "omp").unwrap();
    assert_eq!(omp.about, "Uses Claude Code and Codex");
    assert!(omp.others.is_empty() && omp.limits.is_empty());
}

/// It looked as if that was all, and T3 Code said half as much again.
#[test]
fn usage_says_from_when_on_it_knows_an_agent_that_deletes_its_logs() {
    use nova_model::health::Begins;
    let mut w = World::new();
    let (now, day) = (w.app.desk.now(), 86_400_000);
    let begins = |agent: &str, at| Begins { agent: agent.into(), at };
    let at = now - 30 * day;
    w.all[0].logged.begins = vec![begins("claude", at), begins("claude@2", at - 5 * day)];
    w.app.desk.ask_spent();
    w.rest();
    let said = w.app.desk.whole_from(now - 90 * day).unwrap();
    assert!(said.starts_with("Claude Code from ") && said.ends_with(" on"), "{said}");
    assert!(!said.contains(','), "two accounts are one agent: {said}");
    assert_eq!(w.app.desk.whole_from(now - 7 * day), None, "of these days nothing is missing");
    w.all[0].logged.begins.clear();
    w.app.desk.ask_spent();
    w.rest();
    assert_eq!(w.app.desk.whole_from(now - 90 * day), None);
}

/// Nova said 900M where T3 Code said 61.4B: what was read again from the cache is processed too.
#[test]
fn usage_adds_up_all_kinds_and_a_model_without_a_price_is_not_free() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let of = |agent: &str, model: &str, price| Spending {
        agent: agent.into(),
        model: model.into(),
        at: now,
        tokens: 100,
        cached: 900,
        kept: 60,
        wrote: 30,
        thought: 20,
        price,
        ..Spending::default()
    };
    let old = Spending { agent: "codex".into(), at: now, tokens: 50, cost: 40_000, ..Spending::default() };
    w.all[0].spent = vec![of("claude", "a", Some(2_000_000)), of("claude@2", "b", None), old];
    w.app.desk.ask_spent();
    w.rest();
    let rows = w.app.desk.usage_history(&[now - 3_600_000]);
    let (all, claude, codex) = (rows[0].bins[0], &rows[1], rows[2].bins[0]);
    assert_eq!((all.tokens(), all.again, all.read, all.kept, all.wrote, all.thought), (2_050, 1_800, 20, 120, 60, 40));
    assert_eq!(
        (all.untold, all.unpriced),
        (50, 1_000),
        "what an older engine does not tell apart is no kind of its own"
    );
    // What has no known price is not in it, and the cost no longer looks as if it was.
    assert_eq!((all.costs().as_deref(), codex.costs().as_deref()), (Some("at least $2.04"), Some("$0.04")));
    let costs: Vec<_> = claude.models.iter().map(|it| it.much.costs()).collect();
    assert!(costs.contains(&None) && costs.contains(&Some("$2.00".into())), "{costs:?}");
    let says = [(0, "under $0.01"), (4_250_000, "$4.25"), (741_600_000, "$742"), (24_210_400_000, "$24,210")];
    for (much, says) in says {
        assert_eq!(nova_desk::words::dollars(much), says);
    }
}

/// "Not told" is not none, and of a sum that only some told there was more.
#[test]
fn what_a_program_did_not_tell_is_known_and_each_model_has_its_maker() {
    use nova_model::health::Untold;
    let mut w = World::new();
    let now = w.app.desk.now();
    let of = |agent: &str, model: &str, wrote, untold| Spending {
        agent: agent.into(),
        model: model.into(),
        at: now,
        tokens: 100,
        wrote,
        untold,
        ..Spending::default()
    };
    let (kept, wrote) = (Untold { kept: true, ..Untold::default() }, Untold { wrote: true, ..Untold::default() });
    w.all[0].spent = vec![
        of("codex", "gpt-6-3-astra", 40, kept),
        of("copilot", "claude-opus-5-6", 30, wrote),
        of("omp", "made-at-home", 10, Untold::default()),
    ];
    w.app.desk.ask_spent();
    w.rest();
    let rows = w.app.desk.usage_history(&[now - 3_600_000]);
    let all = rows[0].bins[0];
    assert_eq!((all.tokens(), all.misses), (300, Untold { kept: true, wrote: true, ..Untold::default() }));
    // Of the hundred of which only a part was told apart the rest is of neither kind.
    assert_eq!((all.read, all.wrote, all.untold), (150, 80, 70));
    let maker = |agent: &str| rows.iter().find(|it| it.agent == agent).unwrap().models[0].maker;
    assert_eq!(["codex", "copilot", "omp"].map(maker), ["OpenAI", "Anthropic", ""]);
}

/// Credits, requests and money beside a plan, each in its own words, and what was not said is left out.
#[test]
fn a_card_says_what_a_plan_counts_in_a_unit_of_its_own() {
    use nova_model::health::{Amount, Theirs};
    let mut w = World::new();
    let now = w.app.desk.now();
    let of = |name: &str, unit: &str, [used, of, left]: [Option<u64>; 3]| Amount {
        name: name.into(),
        unit: unit.into(),
        used,
        of,
        left,
        ..Amount::default()
    };
    let amounts = vec![
        of("Extra usage", "usd", [Some(12_500), Some(50_000), None]),
        of("", "credits", [None, None, Some(1_042_500)]),
        Amount { minutes: Some(10_080), ..of("", "requests", [Some(120_000), Some(300_000), None]) },
        Amount { until: Some(now - 1), ..of("Monthly limit", "credits", [Some(9_000), Some(40_000), None]) },
        of("Extra usage", "chf", [Some(0), None, None]),
        of("Nobody said", "credits", [None; 3]),
        of("", "usd", [Some(12_000), Some(50_000), None]),
        of("", "usd", [None, None, Some(5_000)]),
    ];
    let theirs =
        Theirs { of: "Codex".into(), amounts: vec![of("", "credits", [None, None, Some(7_000)])], ..Theirs::default() };
    // One that has no stretch at all has its card too.
    let used = Used { agent: "claude".into(), at: now, amounts, others: vec![theirs], ..Used::default() };
    w.app.desk.hear(&road(0), Down::Plans(vec![used]));
    let plans = w.app.desk.seats().plans;
    let says = |all: &[nova_desk::Extra]| {
        all.iter().map(|it| [&*it.name, &*it.says, &*it.until].join(" ").trim_end().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(
        says(&plans[0].extras),
        [
            "Extra usage $12.50 of $50",
            "Credits 1,042.5 left",
            "Week 120 of 300 requests",
            "Monthly limit up to 40 credits has reset",
            "Extra usage 0 CHF used",
            "Spending $12 of $50",
            "Balance $5 left"
        ]
    );
    assert_eq!(says(&plans[0].others[0].extras), ["Credits 7 left"]);
}

/// Antigravity counts nothing but groups of models, and at the foot it was missing.
#[test]
fn a_plan_that_counts_only_groups_of_models_stands_at_the_foot_with_its_fullest() {
    let mut w = World::new();
    let now = w.app.desk.now();
    let span = |model: &str, minutes, percent| Span {
        model: model.into(),
        minutes: Some(minutes),
        percent,
        until: Some(now + 7_200_000),
    };
    let spans = |agent: &str, spans| Used { agent: agent.into(), at: now, spans, ..Used::default() };
    let all = vec![span("Gemini", 300, 12), span("Gemini", 10_080, 40), span("Claude and GPT", 10_080, 61)];
    let mixed = vec![span("", 300, 5), span("Opus", 10_080, 70)];
    w.app.desk.hear(&road(0), Down::Plans(vec![spans("antigravity", all), spans("claude", mixed)]));
    let numbers = w.app.desk.numbers(None);
    let of = |agent: &str| numbers.iter().find(|it| it.agent == agent).unwrap().parts.clone();
    assert_eq!(of("antigravity"), [("Week".to_owned(), "61%".to_owned())]);
    assert_eq!(
        of("claude"),
        [("5 h".to_owned(), "5%".to_owned())],
        "beside a stretch for all a single model waits on the page"
    );
}

/// Codex was updated, and the window named its old version and its old models until it was opened anew. What an engine of
/// before calls old by a number of its own is only a program that works.
#[test]
fn an_update_changes_the_version_and_the_models_at_once_and_no_check_from_before_counts() {
    let model = |id: &str| ModelInfo { id: id.into(), label: id.into(), efforts: vec![], usual: None, is: None };
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo { models: vec![model("one")], ..info(true) }];
    w.app.desk.look_again();
    let part = agent("made-up");
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::Old));
    w.app.desk.check(0, part.clone());
    w.rest();
    assert_eq!(w.is(&part), Some(Is::Good));

    let on_its_way =
        Renewal { agent: "made-up".into(), version: "1.0.0".into(), newer: "1.1.0".into(), ..Renewal::default() };
    w.app.desk.hear(&road(0), Down::Renewal(Renewal { renewing: true, ..on_its_way.clone() }));
    let it = &w.app.desk.agents_at(0).unwrap()[0];
    assert_eq!((it.renewing, &*it.newer, &*it.models[0].id), (true, "1.1.0", "one"));

    let there = Renewal { version: "1.1.0".into(), newer: String::new(), models: vec![model("two")], ..on_its_way };
    w.app.desk.hear(&road(0), Down::Renewal(there));
    let it = &w.app.desk.agents_at(0).unwrap()[0];
    assert_eq!((it.version.as_deref(), it.renewing, &*it.models[0].id), (Some("1.1.0"), false, "two"));
    assert_eq!(w.is(&part), None, "that check was of the one before");

    w.app.desk.renew(0, "made-up");
    w.rest();
    assert!(w.app.ups.iter().any(|up| matches!(up, Up::Get { get: Get::Renew(it), .. } if it == "made-up")));
}

/// A check said the version that is there now, and the list went on with the one of before, or the other way round.
#[test]
fn a_check_and_the_list_say_the_same_version_whichever_came_last() {
    let mut w = World::new();
    w.all[0].agents = vec![info(true)];
    w.app.desk.look_again();
    w.rest();
    let version = |w: &World| w.app.desk.agents_at(0).unwrap()[0].version.clone().unwrap();
    assert_eq!(version(&w), "1.0.0");
    let part = agent("made-up");
    w.all[0].agents[0].version = Some("2.1.300".into());
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::Good));
    w.app.desk.check(0, part.clone());
    w.rest();
    assert_eq!(version(&w), "2.1.300", "the list is read again");
    w.all[0].agents[0].version = Some("2.1.301".into());
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.app.desk.health(0, &part).unwrap().1.version, "2.1.301", "and what the check said goes with it");

    // One that has said nothing yet: its check brings the list once, and the next check does not.
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo { version: Some(String::new()), says_who: false, ..info(true) }];
    w.app.desk.look_again();
    w.rest();
    let lists = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Agents, .. })).count();
    let had = lists(&w);
    w.all[0].agents[0].version = Some("2.1.300".into());
    w.all[0].parts.insert(part.clone(), stands(part.clone(), Is::Good));
    for _ in 0..3 {
        w.app.desk.check(0, part.clone());
        w.rest();
    }
    assert_eq!((lists(&w) - had, version(&w)), (1, "2.1.300".into()));
}

/// Somebody is signed in before and after. Only whose models it has tells that there is one more plan, and the list of all is
/// asked for once because of that. An engine from before does not say whose, so every look at it asked for the list.
#[test]
fn one_more_plan_of_omp_brings_its_models_with_the_next_look() {
    let model = |id: &&str| ModelInfo { id: (*id).into(), label: (*id).into(), efforts: vec![], usual: None, is: None };
    let (gpt, both) = (["openai-codex/gpt-6.2-sol"], ["openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6"]);
    let part = agent("omp");
    let mut w = World::new();
    let lists = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Agents, .. })).count();
    let mut had = None;
    for (ids, says, asks) in [
        (&gpt[..], "says that you are signed in", 0),
        (&gpt, "works with ChatGPT", 0),
        (&both, "works with ChatGPT, Claude", 1),
    ] {
        w.all[0].agents = vec![AgentInfo { name: "omp".into(), models: ids.iter().map(model).collect(), ..info(true) }];
        if had.is_none() {
            w.app.desk.look_again();
            w.rest();
        }
        let had = *had.get_or_insert_with(|| lists(&w));
        let words = format!("Its program answers, and {says}.");
        let looks = Health { words, version: "1.0.0".into(), ..stands(part.clone(), Is::Good).unwrap() };
        w.all[0].parts.insert(part.clone(), Ok(looks));
        for _ in 0..3 {
            w.app.desk.check(0, part.clone());
            w.rest();
        }
        assert_eq!((lists(&w) - had, w.app.desk.agents_at(0).unwrap()[0].models.len()), (asks, ids.len()));
    }
}

/// What Nova does by itself and what breaks again and again is one line at its computer.
#[test]
fn what_keeps_stopping_stands_at_its_computer() {
    use nova_desk::connected::{Connected, Row};
    let mut w = World::new();
    w.app = App::here(1, 1);
    w.rest();
    for (breaks, says) in [
        (vec!["routines".to_owned()], "keeps crashing: routines"),
        (vec!["letters".to_owned(), "routines".to_owned()], "keeps crashing: letters and routines"),
        (vec![], ""),
    ] {
        w.app.desk.check(0, Part::Here);
        let id = w.app.desk.take().into_iter().find_map(|it| match it {
            nova_desk::Out::Say { up: Up::Get { id, get: Get::Check(Part::Here) }, .. } => Some(id),
            _ => None,
        });
        let is = Health { breaks: breaks.clone(), ..stands(Part::Here, Is::Good).unwrap() };
        w.app.desk.hear(nova_desk::HERE, Down::Got { id: id.unwrap(), got: Ok(Got::Checked(is)) });
        let it = Connected::default().stands(&w.app.desk, Row::This);
        assert_eq!((&*it.about, it.bad), (says, !breaks.is_empty()));
    }
}

#[test]
fn a_no_to_updates_by_themselves_is_a_no_after_a_restart_too() {
    let mut w = World::new();
    w.all[0].make_nova();
    w.rest();
    assert!(!w.app.desk.renews() && w.app.desk.asks_about_updates());
    w.app.desk.asked_updates(false);
    assert!(!w.app.desk.asks_about_updates());
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(!w.app.desk.renews() && !w.app.desk.asks_about_updates(), "it is asked once");
}

#[test]
fn the_first_screen_retries_an_installed_opencode_without_installing_it_again() {
    let mut w = World::new();
    // Somebody is signed in to a provider, so all that is left is to ask once more.
    w.all[0].agents = vec![AgentInfo {
        name: "opencode".into(),
        label: "OpenCode".into(),
        version: Some("2.7.0".into()),
        says_who: true,
        signed_in: Some(true),
        catalog_failed: true,
        can: Can { holds_auto: true, ..Default::default() },
        ..Default::default()
    }];
    w.app = App::here(1, 1);
    w.rest();
    let d = &mut w.app.desk;
    d.hear(nova_desk::HERE, Down::Rights(Rights::Auto));
    let tab = d.new_tab(Strip::Agent);
    let first = d.could(tab).unwrap().into_iter().find(|it| it.agent == "opencode").unwrap();
    assert!(first.here && first.command.is_empty(), "unexpected installer or sign-in: {first:?}");
    assert!(first.retry);
    assert_eq!(d.brings(tab, "opencode"), Some(first));
}

/// Where nobody is signed in, a sign-in is what brings models.
#[test]
fn the_first_screen_offers_a_sign_in_where_opencode_has_no_model_yet() {
    let mut w = World::new();
    w.all[0].agents = vec![AgentInfo {
        name: "opencode".into(),
        label: "OpenCode".into(),
        version: Some("2.7.0".into()),
        says_who: true,
        catalog_failed: true,
        can: Can { holds_auto: true, ..Default::default() },
        ..Default::default()
    }];
    w.app = App::here(1, 1);
    w.rest();
    let d = &mut w.app.desk;
    d.hear(nova_desk::HERE, Down::Rights(Rights::Auto));
    let tab = d.new_tab(Strip::Agent);
    let first = d.could(tab).unwrap().into_iter().find(|it| it.agent == "opencode").unwrap();
    assert!(first.here && first.retry && first.command == "opencode auth login", "{first:?}");
    d.pick(tab, Pick { agent: "opencode".into(), model: None, effort: None });
    let wrong = d.wrong(tab).unwrap();
    assert_eq!((&*wrong.says, wrong.press), ("OpenCode has no models yet", "Sign in"));
}

#[test]
fn a_talk_that_lifted_a_refusal_refreshes_an_open_window_without_claiming_a_sign_in() {
    let mut w = World::new();
    let mut it = info(false);
    it.name = "opencode".into();
    it.label = "OpenCode".into();
    w.all[0].agents = vec![it.clone()];
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.app.desk.agents_at(0).unwrap()[0].is(), Is::SignedOut);
    it.signed_in = None;
    it.works_without_sign_in = true;
    it.says_who = false;
    it.models.push(ModelInfo { id: "free".into(), label: "Free".into(), efforts: vec![], usual: None, is: None });
    w.all[0].agents = vec![it.clone()];
    let renewal =
        serde_json::from_value(serde_json::json!({"agent":"opencode","version":"1.0.0","check_sign_in":true})).unwrap();
    w.app.desk.hear(&road(0), Down::Renewal(renewal));
    w.rest();
    let fresh = &w.app.desk.agents_at(0).unwrap()[0];
    assert_eq!(fresh.is(), Is::Good);
    assert_eq!(fresh.signed_in, None);
    assert_eq!(fresh.models, it.models);
}

#[test]
fn a_slow_check_keeps_the_chosen_model_and_lets_the_message_go() {
    for (agent, model) in [("claude", "opus"), ("codex", "sol"), ("opencode", "opencode/free")] {
        let mut w = World::new();
        // Host::says_nothing returns this both while asking and when a present program timed out.
        w.all[0].agents = vec![AgentInfo {
            name: agent.into(),
            label: agent.into(),
            version: Some(String::new()),
            says_who: true,
            ..Default::default()
        }];
        w.app = App::here(1, 1);
        w.rest();
        let d = &mut w.app.desk;
        let tab = d.new_tab(Strip::Agent);
        let pick = Pick { agent: agent.into(), model: Some(model.into()), effort: None };
        d.pick(tab, pick.clone());
        assert_eq!(d.wrong(tab), None, "{agent}");
        assert!(!d.nobody(tab) && d.could(tab).is_none(), "{agent}");
        assert_eq!(d.pick_words(tab).0, model);
        d.typed(tab, "hello");
        d.send(tab, None);
        w.rest();
        assert_eq!(w.app.desk.pick_of(tab), Some(pick));
        assert!(
            w.app.ups.iter().any(|up| matches!(up,
                Up::Do(Do { act: Act::Say { thing, text, .. }, .. }) if *thing == tab && text == "hello"
            )),
            "{agent}"
        );
    }
}
