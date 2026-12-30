//! The list of who answers: who does now, the same model in another agent, those used last, and what is in the way of each.
#![allow(clippy::unwrap_used)]

use crate::sees::World;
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

fn ways(c: &Choosing) -> Vec<String> {
    c.rows().into_iter().filter_map(|it| if let InList::Same(i) = it { Some(c.way(i)) } else { None }).collect()
}

/// Those used last, as one reads them.
fn last(c: &Choosing) -> Vec<String> {
    let one = |i| format!("{} {:?}", c.title_alone(i), c.effort_of_last(i).map(|step| &*c.all[i].efforts[step]));
    c.rows().into_iter().filter_map(|it| if let InList::Last(i) = it { Some(one(i)) } else { None }).collect()
}

#[test]
fn on_top_stands_who_answers_now_and_one_press_goes_to_the_same_model_in_another_agent() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    let d = &mut w.app.desk;
    takes(d, t, "codex", "gpt-6.2-sol", 2);
    d.choose_model(t);
    let c = d.choosing().unwrap();
    let now = c.now.clone().unwrap();
    assert_eq!(
        (&*now.agent, &*now.name, &*now.whose, &*now.effort, &*now.says),
        ("codex", "GPT-6.2 Sol", "Codex", "High", "")
    );
    assert_eq!(c.rows()[0], InList::Now);
    // OMP has it over two roads: the plan comes before what one pays by use, and it says which.
    assert_eq!(ways(c), ["OMP, ChatGPT", "OpenCode, OpenAI"]);
    let omp = at(c, "omp", "openai-codex/gpt-6.2-sol");
    assert_eq!(c.rows()[1], InList::Same(omp));
    d.take_model(omp);
    let pick = d.pick_of(t).unwrap();
    assert_eq!(
        (&*pick.agent, pick.model.as_deref(), pick.effort.as_deref()),
        ("omp", Some("openai-codex/gpt-6.2-sol"), Some("high"))
    );
    // It stays open, says who answers now, and the way back stands there.
    let c = d.choosing().unwrap();
    assert_eq!(
        (&*c.now.as_ref().unwrap().whose, ways(c)),
        ("OMP, ChatGPT", vec!["Codex".into(), "OpenCode, OpenAI".into()])
    );
    d.take_effort(0);
    assert_eq!(d.choosing().unwrap().now.as_ref().unwrap().effort, "Low");
    assert!(w.app.shows.contains(&Show::Models));
}

/// "Sonnet 5.6" of Antigravity has the label of the one in Claude Code and another name, and "auto" is in two agents.
#[test]
fn the_same_is_only_what_its_maker_calls_the_same() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    for (agent, id) in [("claude", "sonnet"), ("antigravity", "sonnet-5-6"), ("grok", "auto"), ("devin", "auto")] {
        w.app.desk.choose_model(t);
        let i = at(w.app.desk.choosing().unwrap(), agent, id);
        w.app.desk.take_model(i);
        assert!(ways(w.app.desk.choosing().unwrap()).is_empty(), "{agent} {id}");
    }
}

/// Half of a long talk is lost where the same model holds less.
#[test]
fn the_switch_says_where_the_room_for_a_talk_is_another() {
    let mut w = world(seven());
    let t = w.thread(0, "a");
    let d = &mut w.app.desk;
    takes(d, t, "claude", "opus[1m]", 0);
    d.choose_model(t);
    let c = d.choosing().unwrap();
    let omp = at(c, "omp", "anthropic/claude-opus-5-6");
    assert_eq!((ways(c), c.room_there(omp)), (vec!["OMP, Claude".into()], "maybe less than 1M memory".into()));
    d.take_model(omp);
    let c = d.choosing().unwrap();
    assert_eq!(c.room_there(at(c, "claude", "opus[1m]")), "1M memory");
    let i = at(c, "codex", "gpt-6.2-sol");
    d.take_model(i);
    let c = d.choosing().unwrap();
    assert_eq!(c.room_there(at(c, "omp", "openai-codex/gpt-6.2-sol")), "", "nothing to say");
}

#[test]
fn an_agent_that_would_not_answer_is_no_way_to_go_on() {
    let mut all = seven();
    all[4].signed_in = Some(false);
    let mut w = world(all);
    let t = w.thread(0, "a");
    takes(&mut w.app.desk, t, "codex", "gpt-6.2-sol", 0);
    let now = w.app.desk.now();
    let spans = vec![Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(now + 3_600_000) }];
    w.app
        .desk
        .hear(nova_desk::HERE, Down::Plans(vec![Used { agent: "codex".into(), at: now, spans, ..Used::default() }]));
    let road = w.app.road(0);
    let spans = vec![Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(now + 3_600_000) }];
    w.app.desk.hear(&road, Down::Plans(vec![Used { agent: "codex".into(), at: now, spans, ..Used::default() }]));
    w.app.desk.choose_model(t);
    let c = w.app.desk.choosing().unwrap();
    assert_eq!(ways(c), ["OpenCode, OpenAI"], "OMP is signed out");
    // It stands where one looks, on top and in its line, and one can choose it all the same.
    assert!(c.now.as_ref().unwrap().says.starts_with("at its limit until"), "{:?}", c.now);
    assert!(c.note(at(c, "codex", "gpt-6.2-luna")).starts_with("at its limit until"));
    assert_eq!(c.note(at(c, "claude", "sonnet")), "");
    let i = at(c, "opencode", "openai/gpt-6.2-sol");
    w.app.desk.take_model(i);
    assert!(ways(w.app.desk.choosing().unwrap()).is_empty(), "back to one at its limit");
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
    let three =
        [r#"Grok 5 Some("medium")"#, r#"GPT-6.2 Sol, Codex Some("high")"#, r#"Sonnet 5.6, Claude Code Some("low")"#];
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
    // With the keys too: from now over the two others that have it to the first of them.
    w.app.desk.close_models();
    w.app.desk.choose_model(t);
    let steps = ways(w.app.desk.choosing().unwrap()).len() + 1;
    (0..steps).for_each(|_| _ = w.app.desk.move_model(Move::Down));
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
    assert_eq!(last(w.app.desk.choosing().unwrap()), [r#"Grok 5 Some("low")"#]);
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
        assert!(all.len() == 1 && all[0].starts_with(only), "{all:?}");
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
    assert_eq!(c.lacks.as_deref(), Some("It works on Mini. Its models are chosen there."));
    assert_eq!(c.rows(), [InList::Now]);
    assert_eq!(c.now.as_ref().unwrap().says, "", "nobody here knows better");
    assert!(w.app.desk.wrong(t).is_none());
}

#[test]
fn what_is_gone_or_signed_out_is_said_on_top() {
    let mut all = seven();
    all[1].listed = Listed::Program;
    let mut w = world(all.clone());
    let t = w.thread(0, "a");
    takes(&mut w.app.desk, t, "codex", "gpt-6.2-luna", 0);
    says(&mut w, t);
    let now = |w: &mut World, all: &[AgentInfo]| {
        w.all[0].agents = all.to_vec();
        w.app.desk.look_again();
        w.rest();
        w.app.desk.choose_model(t);
        let now = w.app.desk.choosing().unwrap().now.clone().unwrap();
        (now.name, now.whose, now.says)
    };
    let gone = |says: &str| ("GPT-6.2 Luna".to_owned(), "Codex".to_owned(), says.to_owned());
    all[1].signed_in = Some(false);
    assert_eq!(now(&mut w, &all), gone("not signed in"));
    all[1].signed_in = Some(true);
    all[1].models.pop();
    let (_, whose, says) = now(&mut w, &all);
    assert!(whose == "Codex" && says.starts_with("does not list"), "{says}");
    all[1].version = None;
    assert_eq!(now(&mut w, &all).2, "is not on this computer");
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
    assert_eq!(c.rows(), [InList::Now]);
    w.rest();
    let c = w.app.desk.choosing().unwrap();
    assert!(!c.waits_for_list && c.rows()[0] == InList::Now && c.rows().len() > 5);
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

/// Whoever does not have OMP finds it at the end of the list.
#[test]
fn the_last_line_leads_to_the_agents_that_are_not_here() {
    let mut w = world(seven());
    let t = w.app.desk.new_tab(Strip::Agent);
    let ends = |w: &mut World| {
        w.app.desk.choose_model(t);
        *w.app.desk.choosing().unwrap().rows().last().unwrap()
    };
    let is = ends(&mut w);
    assert_ne!(is, InList::Add, "all of them are here: {:?}", w.app.desk.agents(t));
    w.all[0].agents[4].version = None;
    w.app.desk.look_again();
    w.rest();
    assert_eq!(ends(&mut w), InList::Add);
    w.app.desk.find_model("sol");
    assert_ne!(w.app.desk.choosing().unwrap().rows().last(), Some(&InList::Add), "one looks for a model");
}

/// Those at the end whose computer is away, each under its name, as one reads them.
fn asleep(d: &Desk) -> Vec<String> {
    let c = d.choosing().unwrap();
    let one = |it| match it {
        InList::Away(i) => Some(format!("{}:", c.asleep[i].nick)),
        InList::Asleep(i) => Some(format!("{} {}", c.asleep[i].label, c.needs(i)).trim().to_owned()),
        _ => None,
    };
    c.rows().into_iter().filter_map(one).collect()
}

#[test]
fn agents_of_a_computer_that_sleeps_stand_at_the_end_and_say_what_they_need() {
    let mut w = World::new(3);
    w.all[0].agents = seven();
    w.all[1].agents = vec![seven().remove(1), AgentInfo { signed_in: Some(false), ..seven().remove(0) }];
    w.all[2].agents = vec![seven().remove(3)];
    w.app.desk.look_again();
    w.rest();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    assert!(asleep(&w.app.desk).is_empty(), "all of them are awake");
    let (all, pick) = (w.app.desk.choosing().unwrap().rows(), w.app.desk.pick_of(t));
    let nick = w.app.desk.nick(1);

    // It goes while the list is open: what stands there stays where it is.
    w.away(1);
    let rows = w.app.desk.choosing().unwrap().rows();
    assert_eq!(rows[..all.len()], all);
    assert_eq!(
        asleep(&w.app.desk),
        [format!("{nick}:"), "Codex".into()],
        "one that is signed out there needs more than that"
    );

    // By the keys, and as a press does it: it says it there, the list stays, and nothing is chosen.
    w.app.desk.move_model(Move::Up);
    w.app.desk.move_model(Move::Enter);
    assert_eq!(asleep(&w.app.desk), [format!("{nick}:"), format!("Codex {nick} has to be on")]);
    assert_eq!(w.app.desk.pick_of(t), pick);
    w.app.desk.move_model(Move::Down);
    assert_eq!(
        w.app.desk.choosing().unwrap().at(),
        Some(InList::Now),
        "the name of the computer is no row for the keys"
    );

    // Who looks for one finds it, and it goes when its computer is back.
    w.app.desk.find_model("luna");
    assert!(asleep(&w.app.desk).is_empty());
    w.app.desk.find_model("codex");
    assert_eq!(asleep(&w.app.desk).len(), 2);
    w.app.desk.find_model("");
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    assert!(asleep(&w.app.desk).is_empty());
    assert_eq!(w.app.desk.choosing().unwrap().rows(), all);
}

#[test]
fn a_chat_that_is_there_and_a_computer_that_never_answered_say_nothing_of_sleep() {
    let mut w = World::new(2);
    w.all.iter_mut().for_each(|it| it.agents = seven());
    w.app.desk.look_again();
    w.rest();
    let talk = w.thread(0, "a");
    w.away(1);
    w.app.desk.choose_model(talk);
    assert!(asleep(&w.app.desk).is_empty(), "this chat stays on its computer");
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    assert_eq!(asleep(&w.app.desk).len(), 8);
    // One that is only a road so far.
    w.app.desk.link("never");
    w.app.desk.choose_model(t);
    assert_eq!(asleep(&w.app.desk).len(), 8);
}
