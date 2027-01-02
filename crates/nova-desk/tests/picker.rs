//! The list of who answers: those used last with the one of this chat first, each agent, and what is in the way of each.
#![allow(clippy::unwrap_used)]

use crate::sees::World;
use crate::world::App;
use nova_desk::{Choosing, Desk, InList, Move, Show, Strip};
use nova_model::health::{Span, Used};
use nova_model::*;

fn model(id: &str, label: &str, is: Option<&str>) -> ModelInfo {
    let efforts = ["low", "medium", "high"].map(Into::into).into();
    ModelInfo { id: id.into(), label: label.into(), efforts, usual: None, is: is.map(Into::into) }
}

fn agent(name: &str, label: &str, models: Vec<ModelInfo>) -> AgentInfo {
    let version = Some("1.0.0".into());
    let (name, label) = (name.into(), label.into());
    AgentInfo { name, label, version, signed_in: Some(true), models, ..AgentInfo::default() }
}

/// As the seven say it: Claude Code has short names beside those of the maker, OMP and OpenCode put a road in front, and two have
/// a word of their own for "whatever is best".
fn seven() -> Vec<AgentInfo> {
    vec![
        agent(
            "claude",
            "Claude Code",
            vec![
                model("opus[1m]", "Opus 5.6 (1M context)", Some("claude-opus-5-6[1m]")),
                model("sonnet", "Sonnet 5.6", Some("claude-sonnet-5-6")),
                model("haiku", "Haiku 5.5", Some("claude-haiku-5-5")),
            ],
        ),
        agent(
            "codex",
            "Codex",
            vec![model("gpt-6.2-sol", "GPT-6.2 Sol", None), model("gpt-6.2-luna", "GPT-6.2 Luna", None)],
        ),
        agent(
            "antigravity",
            "Antigravity",
            vec![model("gemini-4-pro", "Gemini 4 Pro", None), model("sonnet-5-6", "Sonnet 5.6", None)],
        ),
        agent("grok", "Grok Build", vec![model("grok-5", "Grok 5", None), model("auto", "Auto", None)]),
        agent(
            "omp",
            "OMP",
            vec![
                model("openrouter/openai/gpt-6.2-sol", "OpenRouter / GPT-6.2 Sol", None),
                model("openai-codex/gpt-6.2-sol", "ChatGPT / GPT-6.2 Sol", None),
                model("anthropic/claude-opus-5-6", "Claude / Opus 5.6", None),
            ],
        ),
        agent("devin", "Devin", vec![model("swe-2", "SWE-2", None), model("auto", "Auto", None)]),
        agent("opencode", "OpenCode", vec![model("openai/gpt-6.2-sol", "OpenAI / GPT-6.2 Sol", None)]),
    ]
}

fn world(agents: Vec<AgentInfo>) -> World {
    let mut w = World::new(1);
    w.all[0].agents = agents;
    w.app.die();
    w.rest();
    w
}

fn at(c: &Choosing, agent: &str, id: &str) -> usize {
    let is = |m: &nova_desk::Model| m.agent == agent && m.id.as_deref() == Some(id);
    c.all.iter().position(is).unwrap_or_else(|| panic!("no {id} of {agent}"))
}

fn takes(d: &mut Desk, thing: ThingId, agent: &str, id: &str, step: usize) {
    d.choose_model(thing);
    let i = at(d.choosing().unwrap(), agent, id);
    d.take_model(i);
    d.take_effort(step);
    d.close_models();
}

fn says(w: &mut World, thing: ThingId) {
    w.app.desk.typed(thing, "Hello");
    w.app.desk.send(thing, None);
    w.app.now += 1000;
    w.app.desk.time(w.app.now);
    w.rest();
}

/// Those used last, as one reads them.
fn last(c: &Choosing) -> Vec<String> {
    let one = |i| format!("{} {:?}", c.title_alone(i), c.effort_of_last(i).map(|step| &*c.all[i].efforts[step]));
    c.rows().into_iter().filter_map(|it| if let InList::Last(i) = it { Some(one(i)) } else { None }).collect()
}

/// The owner did not know what a block "Now" over the list was for. The model one has is the first of those used last, and its
/// agent is open under them.
#[test]
fn the_list_begins_with_those_used_last_and_the_one_of_this_chat_is_the_first() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    let d = &mut w.app.desk;
    takes(d, t, "codex", "gpt-6.2-sol", 2);
    d.choose_model(t);
    let c = d.choosing().unwrap();
    let sol = at(c, "codex", "gpt-6.2-sol");
    let InList::Head(group) = c.rows()[0] else { panic!("{:?}", c.rows()) };
    assert_eq!((c.head(group), c.rows()[1], c.at()), ("Last used", InList::Last(sol), Some(InList::Last(sol))));
    assert_eq!(last(c), [r#"GPT-6.2 Sol, Codex Some("high")"#]);
    // It goes with the slider, and stays where it is when another one is chosen.
    d.take_effort(0);
    assert_eq!(last(d.choosing().unwrap()), [r#"GPT-6.2 Sol, Codex Some("low")"#]);
    let luna = at(d.choosing().unwrap(), "codex", "gpt-6.2-luna");
    let rows = d.choosing().unwrap().rows();
    d.take_model(luna);
    let c = d.choosing().unwrap();
    assert_eq!((c.rows(), c.at()), (rows, Some(InList::Model(luna))));
    assert!(w.app.shows.contains(&Show::Models));
}

/// It stands under each agent that has it, and who types its name sees all of them.
#[test]
fn the_same_model_in_another_agent_is_found_by_its_name() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    let d = &mut w.app.desk;
    takes(d, t, "codex", "gpt-6.2-sol", 2);
    d.choose_model(t);
    d.find_model("6.2 sol");
    let c = d.choosing().unwrap();
    let mut found: Vec<_> = c.shown().into_iter().map(|i| &*c.all[i].agent).collect();
    found.sort();
    assert_eq!(found, ["codex", "omp", "omp", "opencode"]);
    d.take_model(at(d.choosing().unwrap(), "omp", "openai-codex/gpt-6.2-sol"));
    let pick = d.pick_of(t).unwrap();
    assert_eq!((&*pick.agent, pick.effort.as_deref()), ("omp", Some("high")), "with the effort of before");
}

#[test]
fn one_at_its_limit_or_signed_out_says_so_on_its_line() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    takes(&mut w.app.desk, t, "codex", "gpt-6.2-sol", 0);
    let now = w.app.desk.now();
    let road = w.app.road(0);
    let spans = vec![Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(now + 3_600_000) }];
    w.app.desk.hear(&road, Down::Plans(vec![Used { agent: "codex".into(), at: now, spans, ..Used::default() }]));
    w.app.desk.choose_model(t);
    let c = w.app.desk.choosing().unwrap();
    assert!(c.note(at(c, "codex", "gpt-6.2-sol")).starts_with("limit reached until"));
    assert_eq!(c.note(at(c, "claude", "sonnet")), "");
    w.all[0].agents[1].signed_in = Some(false);
    w.app.desk.look_again();
    w.rest();
    w.app.desk.choose_model(t);
    let c = w.app.desk.choosing().unwrap();
    let sol = at(c, "codex", "gpt-6.2-sol");
    assert_eq!((c.rows()[1], c.note(sol)), (InList::Last(sol), "not signed in"));
    // That is its only line, also when it is a favourite.
    w.app.desk.star_model(sol);
    let shown = w.app.desk.choosing().unwrap().shown();
    assert_eq!(shown.iter().filter(|i| **i == sol).count(), 1);
}

/// One chat went through four of them. Its session knows only the one of now.
#[test]
fn the_last_three_pairs_that_i_used_come_back_with_one_press_and_their_effort() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    for (agent, id, step) in
        [("claude", "sonnet", 0), ("codex", "gpt-6.2-sol", 2), ("grok", "grok-5", 1), ("devin", "swe-2", 0)]
    {
        takes(&mut w.app.desk, t, agent, id, step);
        says(&mut w, t);
    }
    // Only looked at is not used.
    takes(&mut w.app.desk, t, "antigravity", "gemini-4-pro", 0);
    let three = [r#"SWE-2 Some("low")"#, r#"Grok 5 Some("medium")"#, r#"GPT-6.2 Sol, Codex Some("high")"#];
    takes(&mut w.app.desk, t, "devin", "swe-2", 0);
    for tomorrow in [false, true] {
        if tomorrow {
            w.app.close_and_open(&mut w.all);
            w.rest();
        }
        w.app.desk.choose_model(t);
        assert_eq!(last(w.app.desk.choosing().unwrap()), three, "tomorrow: {tomorrow}");
    }
    let sol = at(w.app.desk.choosing().unwrap(), "codex", "gpt-6.2-sol");
    w.app.desk.take_last(sol);
    let pick = w.app.desk.pick_of(t).unwrap();
    assert_eq!((&*pick.agent, pick.effort.as_deref()), ("codex", Some("high")));
    assert_eq!(last(w.app.desk.choosing().unwrap()), three, "nothing goes away under the hand");
    // With the keys too, one down from the one of now.
    w.app.desk.close_models();
    w.app.desk.choose_model(t);
    w.app.desk.move_model(Move::Down);
    w.app.desk.move_model(Move::Enter);
    let pick = w.app.desk.pick_of(t).unwrap();
    assert_eq!((&*pick.agent, pick.effort.as_deref()), ("devin", Some("low")));
    assert!(w.app.desk.choosing().is_none());
}

#[test]
fn a_pair_that_cannot_be_had_any_more_is_not_among_the_last_ones() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    for (agent, id) in [("claude", "sonnet"), ("codex", "gpt-6.2-luna"), ("grok", "grok-5"), ("devin", "swe-2")] {
        takes(&mut w.app.desk, t, agent, id, 0);
        says(&mut w, t);
    }
    takes(&mut w.app.desk, t, "devin", "swe-2", 0);
    let mut all = seven();
    all[0].signed_in = Some(false);
    all[1].models.pop();
    w.all[0].agents = all;
    w.app.desk.look_again();
    w.rest();
    w.app.desk.choose_model(t);
    assert_eq!(last(w.app.desk.choosing().unwrap()), [r#"SWE-2 Some("low")"#, r#"Grok 5 Some("low")"#]);
}

#[test]
fn each_computer_has_its_own_last_ones() {
    let mut w = World::new(2);
    w.all.iter_mut().for_each(|it| it.agents = seven());
    w.app.desk.look_again();
    w.rest();
    let (here, there) = (w.thread(0, "a"), w.thread(1, "b"));
    for (thing, agent, id) in [
        (here, "grok", "grok-5"),
        (here, "devin", "swe-2"),
        (there, "claude", "haiku"),
        (there, "codex", "gpt-6.2-luna"),
    ] {
        takes(&mut w.app.desk, thing, agent, id, 0);
        says(&mut w, thing);
    }
    takes(&mut w.app.desk, here, "devin", "swe-2", 0);
    takes(&mut w.app.desk, there, "codex", "gpt-6.2-luna", 0);
    for (thing, only) in [(here, "Grok 5"), (there, "Haiku 5.5")] {
        w.app.desk.choose_model(thing);
        let all = last(w.app.desk.choosing().unwrap());
        assert!(all.len() == 2 && all[1].starts_with(only), "{all:?}");
    }
}

/// Of one that works elsewhere a copy stands here. The models of this computer are not its own.
#[test]
fn a_helper_on_another_computer_never_shows_the_models_of_this_one() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    let there = Pick { agent: "codex".into(), model: Some("only-there-1".into()), effort: None };
    let id = HostId(uuid::Uuid::from_u128(9));
    let host =
        Host { id, name: "Mac mini".into(), system: "macos".into(), laptop: false, made: None, version: String::new() };
    w.all[0].change(t, |it| {
        it.kind = Kind::Thread { pick: Some(there.clone()) };
        it.on = Some(Box::new(afar::On { host, nick: None, away: None, lost: false }));
    });
    w.rest();
    w.app.desk.choose_model(t);
    let c = w.app.desk.choosing().unwrap();
    assert!(c.all.is_empty() && c.providers.is_empty(), "{:?}", c.all);
    assert_eq!(c.lacks.as_deref(), Some("This runs on another computer. Choose its model there."));
    assert_eq!(c.rows()[1..], [InList::Unlisted]);
    assert_eq!(c.unlisted.as_ref().unwrap().says, "", "nobody here knows better");
    assert!(w.app.desk.wrong(t).is_none());
}

/// This window knows both computers. What is wrong with a helper there is said of that one, nothing of this one is offered for
/// it, and what somebody takes in its list is no beginning for the sessions of this one.
#[test]
fn a_helper_on_another_computer_speaks_of_that_one() {
    let mut w = World::new(2);
    w.app = App::here(2, 1);
    w.all.iter_mut().for_each(|it| it.agents = seven());
    w.rest();
    let t = w.thread(0, "a");
    let there = Pick { agent: "codex".into(), model: Some("gpt-6.2-sol".into()), effort: None };
    let host = w.all[1].me.clone();
    w.all[0].change(t, |it| {
        it.kind = Kind::Thread { pick: Some(there) };
        it.on = Some(Box::new(afar::On { host, nick: None, away: None, lost: false }));
    });
    w.rest();
    let mut wrong = |here: bool, there: bool| {
        for (at, signed) in [here, there].into_iter().enumerate() {
            w.all[at].agents[1].signed_in = Some(signed);
        }
        w.app.desk.look_again();
        w.rest();
        w.app.desk.wrong(t).map(|it| (it.says, it.press, it.next.is_some()))
    };
    assert_eq!(wrong(true, true), None);
    assert_eq!(wrong(true, false), Some(("Codex isn't signed in on PC 1".into(), "Choose another", false)));
    assert_eq!(wrong(false, true), None, "nobody asks this one for it");
    let begins = w.app.desk.new_sessions_begin_with();
    takes(&mut w.app.desk, t, "claude", "haiku", 0);
    w.app.desk.choose_model(t);
    assert_eq!(w.app.desk.for_new(), None);
    w.app.desk.use_for_new();
    assert_eq!(w.app.desk.new_sessions_begin_with(), begins);
}

/// Whether it can be told what the person lets agents do, its own program says, and not the one of the same name here.
#[test]
fn a_helper_on_another_computer_is_held_by_the_program_of_that_one() {
    let mut w = World::new(2);
    w.app = App::here(2, 1);
    w.all.iter_mut().for_each(|it| it.agents = seven());
    w.rest();
    let t = w.thread(0, "a");
    let own = w.thread(0, "b");
    let pick = Pick { agent: "codex".into(), model: Some("gpt-6.2-sol".into()), effort: None };
    let host = w.all[1].me.clone();
    w.all[0].change(own, |it| it.kind = Kind::Thread { pick: Some(pick.clone()) });
    w.all[0].change(t, |it| {
        it.kind = Kind::Thread { pick: Some(pick.clone()) };
        it.on = Some(Box::new(afar::On { host, nick: None, away: None, lost: false }));
    });
    w.rest();
    for at in 0..2 {
        let road = w.app.road(at);
        w.app.desk.hear(&road, Down::Rights(Rights::Asks));
    }
    let mut held = |here: bool, there: bool| {
        for (at, can) in [here, there].into_iter().enumerate() {
            // Another one can, so its engine is one that tells.
            w.all[at].agents[0].can.holds_asks = true;
            w.all[at].agents[1].can.holds_asks = can;
        }
        w.app.desk.look_again();
        w.rest();
        let d = &w.app.desk;
        let of = |it| (d.held_back(it).map(|it| it.2), d.rests(it, "codex"), d.ways_of(it));
        (of(own), of(t))
    };
    let (goes, both) = (None, vec![Rights::Asks, Rights::All]);
    let (rests, all) = (Some(Rights::Asks), vec![Rights::All]);
    let (own, far) = held(false, true);
    assert_eq!(own, (Some(Some(Rights::All)), rests, all.clone()));
    assert_eq!(far, (None, goes, both.clone()), "it would answer there");
    let (own, far) = held(true, false);
    assert_eq!(own, (None, goes, both));
    assert_eq!(far, (Some(None), rests, all), "and no press changes this computer for it");
}

/// What the program of this computer does says nothing of the one that answers on another.
#[test]
fn a_helper_on_another_computer_is_not_told_what_the_program_here_does_not_know() {
    let mut w = World::new(2);
    w.app = App::here(2, 1);
    let slash = |writes: &str| Slash { writes: writes.into(), about: String::new() };
    w.all.iter_mut().for_each(|it| (it.agents, it.slashes) = (seven(), vec![slash("/review")]));
    w.rest();
    let t = w.thread(0, "a");
    w.all[0].change(t, |it| {
        it.kind = Kind::Thread { pick: Some(Pick { agent: "codex".into(), model: None, effort: None }) };
    });
    w.app.desk.go(nova_desk::View::Thing(t));
    w.app.now += 60_000;
    w.rest();
    w.app.desk.typed(t, "/");
    w.rest();
    assert!(w.app.desk.unknown(t, "/zzz").is_some());
    let host = w.all[1].me.clone();
    w.all[0].change(t, |it| it.on = Some(Box::new(afar::On { host, nick: None, away: None, lost: false })));
    w.rest();
    assert_eq!(w.app.desk.unknown(t, "/zzz"), None);
}

#[test]
fn what_is_gone_is_the_first_of_those_used_last_and_says_why() {
    let mut all = seven();
    all[1].listed = Listed::Program;
    let mut w = world(all.clone());
    let t = w.thread(0, "a");
    takes(&mut w.app.desk, t, "codex", "gpt-6.2-luna", 0);
    says(&mut w, t);
    let mut why = |all: &[AgentInfo]| {
        w.all[0].agents = all.to_vec();
        w.app.desk.look_again();
        w.rest();
        w.app.desk.choose_model(t);
        let c = w.app.desk.choosing().unwrap();
        assert_eq!(c.rows()[1], InList::Unlisted);
        c.unlisted.clone().unwrap().says
    };
    all[1].models.pop();
    let gone = why(&all);
    assert!(gone.starts_with("doesn't offer"), "{gone}");
    all[1].version = None;
    assert_eq!(why(&all), "isn't installed on this computer");
}

#[test]
fn before_the_list_is_known_the_top_stands_already() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    takes(&mut w.app.desk, t, "codex", "gpt-6.2-sol", 0);
    says(&mut w, t);
    let hush = |w: &mut World| {
        w.app.close_and_open(&mut w.all);
        // What this window kept of its computer says nothing of agents.
        for bytes in w.app.disk.values_mut() {
            let text = String::from_utf8_lossy(bytes).into_owned();
            let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
            let Ok(mut it) = serde_json::from_str::<serde_json::Value>(first) else { continue };
            if it.get("road").is_some() && it["agents"].is_array() {
                it["agents"] = serde_json::json!([]);
                *bytes = format!("{it}\n{rest}").into_bytes();
            }
        }
        w.app.die();
        w.app.desk.choose_model(t);
        w.app.desk.choosing().unwrap().clone()
    };
    let c = hush(&mut w);
    assert!(c.waits_for_list && c.lacks.is_none(), "{c:?}");
    assert_eq!(c.rows()[1..], [InList::Unlisted]);
    let top = w.app.desk.choosing().unwrap().rows().len();
    w.rest();
    let c = w.app.desk.choosing().unwrap();
    assert!(!c.waits_for_list && c.rows().len() > top);
    assert!(matches!(c.rows()[..2], [InList::Head(_), InList::Last(_)]), "the model that stood there stays there");
}

/// Thirty models of ten makers, and one maker with one.
#[test]
fn ten_makers_are_ten_lines_and_the_keys_go_through_all_of_them() {
    let of = |n: usize| {
        let models = (0..if n == 9 {
            1
        } else if n == 0 {
            11
        } else {
            3
        });
        let id = |m| model(&format!("made-{n}-{m}"), &format!("Made {n} {m}"), None);
        agent(&format!("maker-{n}"), &format!("Maker {n}"), models.map(id).collect())
    };
    let mut w = world((0..10).map(of).collect());
    let t = w.thread(0, "a");
    let d = &mut w.app.desk;
    d.choose_model(t);
    let c = d.choosing().unwrap();
    assert_eq!(c.rows().iter().filter(|it| matches!(it, InList::Provider(_))).count(), 10);
    d.open_provider(9);
    let c = d.choosing().unwrap();
    let rows = c.rows();
    let from = rows.iter().position(|it| *it == InList::Provider(9)).unwrap();
    assert!(
        matches!(rows[from + 1], InList::Model(_)) && !rows.iter().any(|it| matches!(it, InList::More(_))),
        "{rows:?}"
    );
    let steps: Vec<_> = rows.into_iter().filter(|it| !matches!(it, InList::Head(_))).collect();
    let mut seen = vec![];
    for _ in &steps {
        d.move_model(Move::Down);
        seen.push(d.choosing().unwrap().at().unwrap());
    }
    assert!(steps.iter().all(|it| seen.contains(it)), "{seen:?} of {steps:?}");
}

/// 58: OMP takes one more plan at any time, and that is nothing for the list. It stands in the settings, as a newer one does.
#[test]
fn no_agent_that_works_has_a_press_in_the_list() {
    let mut all = seven();
    all.iter_mut().for_each(|it| it.newer = "99.0.0".into());
    let mut w = here(all);
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    let c = w.app.desk.choosing().unwrap();
    assert!(c.providers.iter().any(|it| it.agent == "omp"));
    let presses: Vec<_> = c.providers.iter().filter_map(|it| Some((&it.label, it.does.as_ref()?.0))).collect();
    assert_eq!(presses, []);
}

/// Those under "Add or manage agents", with what is in the way and what the press on it says.
fn others(d: &Desk) -> Vec<(String, String, &'static str)> {
    let c = d.choosing().unwrap();
    let one = |it| match it {
        InList::Other(n) => Some(&c.others[n]),
        _ => None,
    };
    let says = |it: &nova_desk::Provider| {
        (it.label.clone(), it.says.clone(), it.does.as_ref().map(|it| it.0).unwrap_or_default())
    };
    c.rows().into_iter().filter_map(one).map(says).collect()
}

/// The same on the computer that the person sits at.
fn here(agents: Vec<AgentInfo>) -> World {
    let mut w = World::new(1);
    w.app = App::here(1, 1);
    w.all[0].agents = agents;
    w.app.die();
    w.rest();
    w
}

fn out(mut all: Vec<AgentInfo>) -> Vec<AgentInfo> {
    all[3].signed_in = Some(false);
    (all[4].version, all[4].models) = (None, vec![]);
    // One that nobody can get by a press is not offered.
    all.push(AgentInfo { version: None, ..agent("own-1", "One of my own", vec![]) });
    all
}

/// The owner wants only what they can use there: what they are signed in to.
#[test]
fn only_what_one_is_signed_in_to_stands_in_the_list_and_add_has_the_others() {
    let mut w = here(out(seven()));
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    // Also a favourite of somebody who is signed out now is none.
    let grok = at(w.app.desk.choosing().unwrap(), "grok", "grok-5");
    w.app.desk.star_model(grok);
    let c = w.app.desk.choosing().unwrap();
    assert!(c.providers.iter().all(|it| it.agent != "grok" && it.agent != "omp"));
    assert!(c.shown().iter().all(|i| c.all[*i].signed_in), "{:?}", c.rows());
    let closed = c.rows();
    assert_eq!((closed.last(), others(&w.app.desk)), (Some(&InList::Add), vec![]), "one quiet line at the end");

    // By the keys: up from the first to the last, which opens.
    while w.app.desk.choosing().unwrap().at() != Some(InList::Add) {
        w.app.desk.move_model(Move::Up);
    }
    w.app.desk.move_model(Move::Enter);
    let (grok, omp) = ("Grok Build".to_owned(), "OMP".to_owned());
    // What the button says stands nowhere else.
    let all = [(grok, String::new(), "Sign in"), (omp, "works with all your plans".into(), "Install")];
    assert_eq!(others(&w.app.desk), all);
    let rows = w.app.desk.choosing().unwrap().rows();
    assert_eq!(rows[..closed.len()], closed, "nothing over it moves");
    // Enter on one of them chooses nothing.
    let pick = w.app.desk.pick_of(t);
    w.app.desk.move_model(Move::Down);
    assert_eq!(w.app.desk.choosing().unwrap().at(), Some(InList::Other(0)));
    w.app.desk.move_model(Move::Enter);
    assert!(w.app.desk.choosing().is_some() && w.app.desk.pick_of(t) == pick);
    w.app.desk.open_others();
    assert_eq!(w.app.desk.choosing().unwrap().rows(), closed);

    // It is found by its name and by a model of it, and is one of the list as soon as somebody signed in.
    for find in ["grok", "grok 5"] {
        w.app.desk.find_model(find);
        assert_eq!(others(&w.app.desk), all[..1], "{find}");
    }
    w.app.desk.find_model("luna");
    assert!(others(&w.app.desk).is_empty());
    w.app.desk.find_model("");
    w.all[0].agents[3].signed_in = Some(true);
    w.app.desk.look_again();
    w.rest();
    let c = w.app.desk.choosing().unwrap();
    assert!(c.others.len() == 1 && c.providers.iter().any(|it| it.agent == "grok"));
    assert!(c.shown().iter().any(|i| c.all[*i].agent == "grok"), "and the favourite is there again");
    w.all[0].agents = seven();
    w.app.desk.look_again();
    w.rest();
    let c = w.app.desk.choosing().unwrap();
    assert!(c.rows().last() == Some(&InList::Add) && c.others.is_empty(), "the way to all of them stays");
}

#[test]
fn whoever_has_nothing_yet_sees_add_open() {
    let mut all = seven();
    all.iter_mut().for_each(|it| it.signed_in = Some(false));
    let mut w = here(all);
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    assert_eq!((w.app.desk.choosing().unwrap().rows()[0], others(&w.app.desk).len()), (InList::Add, 7));
}

/// From here nobody signs in on another computer, so there is no press that does nothing.
#[test]
fn of_another_computer_add_says_that_one_signs_in_there() {
    let mut w = World::new(2);
    w.all[0].agents = seven();
    w.all[1].agents = out(seven());
    w.app.desk.look_again();
    w.rest();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_computer(t, 1);
    w.app.desk.choose_model(t);
    w.app.desk.open_others();
    assert_eq!(others(&w.app.desk), [("Grok Build".into(), "sign in there".into(), "")]);
}

/// "We don't need a now, you're only going to see the models and providers on that device so no reason to specify that in the
/// model picker." So what sleeps on another computer is no line here either.
#[test]
fn no_computer_is_named_in_the_list_also_when_there_are_several() {
    let mut w = World::new(3);
    w.all.iter_mut().for_each(|it| it.agents = seven());
    w.app.desk.look_again();
    w.rest();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    let rows = w.app.desk.choosing().unwrap().rows();
    w.away(1);
    let c = w.app.desk.choosing().unwrap();
    assert_eq!(c.rows(), rows, "the list is that of the chosen one");
    let all = format!("{c:?}");
    for h in 0..3 {
        assert!(!all.contains(&w.app.desk.nick(h)), "{} in {all}", w.app.desk.nick(h));
    }
}

/// Told by a person, 1 January: the models of their other computer stood there as "Opus", "Fable" and "Sonnet" a whole day after
/// its Nova had learned to say "Opus 5.6". The window had asked the engine from before, and the new one nobody.
#[test]
fn a_computer_whose_nova_was_updated_is_asked_for_its_agents_anew() {
    let claude =
        |label: &str| vec![agent("claude", "Claude Code", vec![model("opus", label, Some("claude-opus-5-6"))])];
    let mut w = world(claude("Opus"));
    let t = w.thread(0, "a");
    let name = |w: &mut World| {
        w.app.desk.choose_model(t);
        let name = w.app.desk.choosing().unwrap().all[0].name.clone();
        w.app.desk.close_models();
        name
    };
    assert_eq!(name(&mut w), "Opus");
    let asked = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Agents, .. })).count();
    let before = asked(&w);
    // Its line broke, and the same engine is at the other end: there each of its programs would start for nothing.
    w.app.cut(&mut w.all, 0);
    w.rest();
    assert_eq!((name(&mut w), asked(&w)), ("Opus".into(), before));
    w.all[0].agents = claude("Opus 5.6");
    w.all[0].restart();
    w.rest();
    assert_eq!((name(&mut w), asked(&w)), ("Opus 5.6".into(), before + 1));
}

/// One press brings what is newer on every computer of the person. One that is away, one where something is in the way and
/// one that is on its way already are not asked.
#[test]
fn what_is_newer_is_found_on_every_computer_and_asked_only_where_a_press_brings_it() {
    let mut w = World::new(5);
    let newer = |mut it: AgentInfo| {
        it.newer = "1.1.0".into();
        it
    };
    w.all.iter_mut().for_each(|it| it.agents = seven());
    for at in [0, 1, 2, 3] {
        w.all[at].agents[1] = newer(w.all[at].agents[1].clone());
    }
    w.all[1].agents[0] = newer(w.all[1].agents[0].clone());
    w.all[2].agents[1].stuck = "Update it in its own app".into();
    w.app.desk.look_again();
    w.rest();
    w.away(3);
    assert_eq!(w.app.desk.updates_of("codex"), [0, 1]);
    assert_eq!(w.app.desk.updates_of("claude"), [1]);
    assert!(w.app.desk.updates_of("grok").is_empty());
    assert_eq!(w.app.desk.updates(), ["claude", "codex"]);

    w.app.ups.clear();
    w.app.desk.renew_everywhere("codex");
    w.rest();
    let asked = w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Renew(it), .. } if it == "codex"));
    assert_eq!(asked.count(), 2);
    let on_its_way = Renewal {
        agent: "codex".into(),
        version: "1.0.0".into(),
        newer: "1.1.0".into(),
        renewing: true,
        ..Renewal::default()
    };
    w.app.desk.hear(&crate::world::road(0), Down::Renewal(on_its_way));
    w.away(3);
    assert_eq!(w.app.desk.updates_of("codex"), [1]);
}
