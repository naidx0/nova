//! Agents see and switch models: which there are and how much of each plan is used, who works with which, and a helper that
//! goes on with another one.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    tools::{What, short},
    *,
};
use serde_json::{Value, json};

/// Every agent, by its inner name and by the one that people say.
const ALL: [(&str, &str); 7] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
    ("grok", "Grok Build"),
    ("omp", "OMP"),
    ("devin", "Devin"),
    ("opencode", "OpenCode"),
];

fn listed() -> Vec<Value> {
    let efforts = ["low", "medium", "high"];
    let models = json!([{"name": "opus", "efforts": efforts}, {"name": "sonnet", "efforts": efforts}, "haiku"]);
    let one =
        |(name, label)| json!({"name": name, "label": label, "version": "1", "signed_in": true, "models": models});
    ALL.into_iter().map(one).collect()
}

struct Desk {
    host: Engine,
    w: Window,
    boss: ThingId,
    folder: tempfile::TempDir,
}

impl Desk {
    async fn new(agents: &[Value]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("agents.json"), json!(agents).to_string()).unwrap();
        let (host, mut w) = (Engine::start(folder.path()), Window::open(folder.path()));
        // The first answer does not wait for all of them.
        let there = agents.iter().filter(|it| !it["version"].is_null()).count();
        let knows = |w: &Window| {
            let has =
                |all: &Vec<AgentInfo>| all.iter().filter(|it| it.name != "pretend" && !it.models.is_empty()).count();
            w.got.iter().any(|it| matches!(it, Got::Agents(all) if has(all) >= there))
        };
        while !knows(&w) {
            w.send(Up::Get { id: 1, get: Get::Agents });
            w.wait(50).await;
        }
        let boss = w.thread_with(pick("fine")).await;
        w.look_at(boss).await;
        Self { host, w, boss, folder }
    }

    /// The boss uses this tool. Gives what it heard, and not what came of a helper in between.
    async fn uses(&mut self, name: &str, given: Value) -> String {
        let (boss, item) = (self.boss, self.w.say(self.boss, &format!("tool {name} {given}")).await);
        let said = |w: &Window| {
            let asked = w.all(boss).find(|it| it.id == item)?;
            w.all(boss).filter(|it| it.run == asked.run && it.n > asked.n).find_map(|it| match &it.body {
                Body::Words { text, done: true } if !text.starts_with("Got: ") => Some(text.clone()),
                _ => None,
            })
        };
        let over = |w: &Window| {
            let run = w.all(boss).find(|it| it.id == item).and_then(|it| it.run);
            run.is_some() && w.all(boss).any(|it| it.run == run && matches!(it.body, Body::Ended(_)))
        };
        self.w.until("what the tool says", |w| over(w) && said(w).is_some()).await;
        said(&self.w).unwrap()
    }

    async fn starts(&mut self, name: &str, more: Value) -> ThingId {
        let mut given = json!({"name": name});
        given.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let said = self.uses("start", given).await;
        assert!(said.starts_with("Started"), "{said}");
        let its = |w: &Window| w.things.values().find(|it| it.name == name).map(|it| it.id);
        self.w.until("the helper", |w| its(w).is_some()).await;
        let id = its(&self.w).unwrap();
        self.w.look_at(id).await;
        id
    }

    fn chosen(&self, thing: ThingId) -> Pick {
        let Kind::Thread { pick: Some(pick) } = &self.w.thing(thing).kind else { panic!("nobody") };
        pick.clone()
    }

    /// Who was to answer each message there.
    fn asked(&self, thing: ThingId) -> Vec<Option<Pick>> {
        self.w
            .all(thing)
            .filter_map(|i| if let Body::Said(it) = &i.body { Some(it.pick.clone()) } else { None })
            .collect()
    }
}

fn of(agent: &str, model: &str, effort: Option<&str>) -> Pick {
    Pick { agent: agent.into(), model: Some(model.into()), effort: effort.map(Into::into) }
}

#[tokio::test]
async fn a_session_gives_its_helper_another_model_from_its_next_turn() {
    let mut d = Desk::new(&listed()).await;
    for (n, (agent, _)) in ALL.into_iter().enumerate() {
        let name = format!("Till {n}");
        let till =
            d.starts(&name, json!({"words": "say counted", "agent": agent, "model": "opus", "effort": "low"})).await;
        d.w.until("it is done", |w| !w.busy(till) && w.ends(till).len() == 1).await;
        let said = d.uses("say", json!({"to": short(till.0), "model": "sonnet high"})).await;
        assert_eq!(said, format!("{} \"{name}\" works with {agent} sonnet high from its next turn.", short(till.0)));
        let new = of(agent, "sonnet", Some("high"));
        d.w.until("the new one", |w| matches!(&w.thing(till).kind, Kind::Thread { pick: Some(it) } if *it == new))
            .await;
        assert_eq!((d.w.ends(till).len(), d.w.busy(till)), (1, false), "{agent}: nothing begins for it");
        // Only the effort, and the talk goes on: it hears what was said there.
        d.uses("say", json!({"to": short(till.0), "model": "low", "words": "say once more"})).await;
        d.w.until("it answers", |w| w.ends(till).len() == 2 && !w.busy(till)).await;
        assert_eq!(d.chosen(till), of(agent, "sonnet", Some("low")));
        assert_eq!(d.asked(till), [Some(of(agent, "opus", Some("low"))), Some(of(agent, "sonnet", Some("low")))]);
        assert_eq!(d.w.words(till), ["counted", "once more"]);
        let talk = |it: &&String| it.starts_with("start sonnet") && it.contains("resume=Some(");
        assert!(told(d.folder.path()).iter().rfind(talk).is_some(), "{agent}: its talk is lost");
    }
    let boss = d.boss;
    d.w.until("what it did", |w| {
        w.all(boss).filter(|i| matches!(&i.body, Body::Did(it) if it.what == What::Changed && it.no.is_none())).count()
            == 14
    })
    .await;
    assert_eq!(d.chosen(boss), pick("fine"), "its own stays");
}

/// What it works on it ends with the one that began. What waits there goes to the new one.
#[tokio::test]
async fn a_helper_at_work_ends_its_turn_before_another_model_answers() {
    let mut d = Desk::new(&listed()).await;
    let till = d.starts("Till", json!({"words": "hold\nsay counted", "agent": "claude", "model": "opus"})).await;
    d.w.until("it works", |w| w.thing(till).at_it.is_some()).await;
    d.uses("say", json!({"to": "Till", "words": "say again", "when": "next"})).await;
    d.uses("say", json!({"to": "Till", "model": "codex sonnet"})).await;
    let new = of("codex", "sonnet", None);
    d.w.until("the new one", |w| matches!(&w.thing(till).kind, Kind::Thread { pick: Some(it) } if *it == new)).await;
    d.w.wait(200).await;
    assert_eq!((d.w.thing(till).at_it.clone(), d.w.ends(till).len()), (Some(of("claude", "opus", None)), 0));
    std::fs::write(d.folder.path().join("go"), "").unwrap();
    d.w.until("both turns", |w| w.ends(till).len() == 2 && !w.busy(till)).await;
    assert_eq!(d.w.words(till), ["counted", "again"]);
    assert_eq!(d.asked(till), [Some(of("claude", "opus", None)), Some(new)]);
}

#[tokio::test]
async fn at_once_a_helper_goes_on_with_its_task_in_another_model() {
    let mut d = Desk::new(&listed()).await;
    for (n, (agent, _)) in ALL.into_iter().enumerate() {
        let name = format!("Till {n}");
        let till = d.starts(&name, json!({"words": "say begun\nwait", "agent": agent, "model": "opus"})).await;
        d.w.until("it works", |w| w.words(till) == ["begun"]).await;
        let said = d.uses("say", json!({"to": short(till.0), "model": "sonnet", "when": "instead"})).await;
        assert_eq!(said, format!("{} \"{name}\" goes on with {agent} sonnet.", short(till.0)));
        d.w.until("the other one ends it", |w| w.ends(till).len() == 2 && !w.busy(till)).await;
        let handed = d.w.all(till).filter(|i| matches!(&i.body, Body::Ended(it) if it.goes_on.is_some())).count();
        assert_eq!((handed, d.chosen(till)), (1, of(agent, "sonnet", None)));
    }
}

#[tokio::test]
async fn nobody_switches_the_model_of_a_session_that_is_no_helper_of_theirs() {
    let mut d = Desk::new(&listed()).await;
    let (other, workspace) = (ThingId::new(), d.w.thing(d.boss).workspace);
    let kind = Kind::Thread { pick: Some(of("claude", "opus", None)) };
    d.w.ok(Act::Make { id: other, workspace, kind, name: Some("Other".into()) }).await;
    let mine = d.starts("Mine", json!({"words": "say ok", "agent": "claude", "model": "opus"})).await;
    d.w.until("it is done", |w| !w.busy(mine) && w.ends(mine).len() == 1).await;
    let boss = short(d.boss.0);
    for to in [short(other.0), boss] {
        let said = d.uses("say", json!({"to": to, "model": "sonnet", "words": "say hello"})).await;
        assert!(said.contains("is no helper of yours, so its model stays."), "{said}");
    }
    let said = d.uses("say", json!({"to": "Mine", "model": "mistral", "words": "say hello"})).await;
    assert!(
        said.contains(
            "claude has no model mistral. It has: opus (low, medium, high); sonnet (low, medium, high); haiku."
        ),
        "{said}"
    );
    d.w.wait(200).await;
    assert_eq!((d.chosen(other), d.chosen(mine)), (of("claude", "opus", None), of("claude", "opus", None)));
    assert_eq!((d.w.ends(other).len(), d.w.ends(mine).len()), (0, 1), "nobody heard a word");
}

#[tokio::test]
async fn one_short_answer_says_which_agents_models_efforts_and_limits_there_are() {
    let mut agents = listed();
    agents[0]["models"] = json!([{"name": "claude-opus-5-6", "efforts": ["low", "high"]}, "haiku"]);
    agents[3]["signed_in"] = json!(false);
    agents[5]["version"] = Value::Null;
    let mut d = Desk::new(&agents).await;
    for (agent, model, used) in [("claude", "haiku", "used 300 42 125"), ("codex", "opus", "used 10080 100 125")] {
        let id = d
            .starts(
                &format!("Plan {model}"),
                json!({"words": format!("{used}\nsay ok"), "agent": agent, "model": model}),
            )
            .await;
        d.w.until("it is done", |w| !w.busy(id) && w.ends(id).len() == 1).await;
    }
    let said = d.uses("find", json!({"words": "agents and models"})).await;
    let models = "opus (low, medium, high); sonnet (low, medium, high); haiku";
    for line in [
        "claude (Claude Code), plan max: 42 % of 5 h used, new in 2 h",
        "claude-opus-5-6 (low, high) $4 in, $20 out; haiku",
        "codex (Codex), plan max: used up, new in 2 h",
        models,
        "antigravity (Antigravity): nobody knows what is used",
        "grok (Grok Build): signed out",
        "devin (Devin): not on this computer",
        "opencode (OpenCode): nobody knows what is used",
    ] {
        assert!(said.lines().any(|it| it == line), "{line} is not in\n{said}");
    }
    assert!(!said.contains("$0") && !said.contains(" 0 %"), "{said}");
    assert_eq!(said.lines().filter(|it| *it == models).count(), 4, "not of who cannot work: {said}");
    assert!(said.len() < 1_300, "{} letters: {said}", said.len());
    // Only one of them.
    let one = d.uses("find", json!({"words": "Claude Code models"})).await;
    assert!(one.contains("claude-opus-5-6") && !one.contains("codex"), "{one}");
    // A word that stands in many files and names is looked for, and it hears how to ask for the other.
    let all = d.uses("find", json!({"words": "models"})).await;
    assert!(!all.contains("(Claude Code)") && all.contains("`find` with \"agents and models\""), "{all}");
}

/// Its program is here, and Nova does not start it before the person has added it.
#[tokio::test]
async fn an_agent_that_the_person_has_not_added_says_so() {
    let mut agents = listed();
    agents[6]["waits"] = json!(true);
    let mut d = Desk::new(&agents).await;
    let said = d.uses("find", json!({"words": "opencode models"})).await;
    assert!(said.lines().any(|it| it == "opencode (OpenCode): the person has not added it"), "{said}");
    assert!(!said.contains("opus"), "{said}");
}

/// A long list is cut, and who asks for one agent gets all of its models.
#[tokio::test]
async fn an_agent_with_a_hundred_models_does_not_fill_the_answer() {
    let mut agents = listed();
    agents[6]["models"] = (0..100).map(|n| json!(format!("maker/model-{n}"))).collect();
    let mut d = Desk::new(&agents).await;
    let said = d.uses("find", json!({"words": "agents and models"})).await;
    assert!(said.contains("maker/model-11; and 88 more, `find` with \"opencode models\""), "{said}");
    let said = d.uses("find", json!({"words": "opencode models"})).await;
    assert!(said.contains("maker/model-99"), "{said}");
}

#[tokio::test]
async fn the_line_of_a_helper_and_the_answer_to_start_name_its_model() {
    let mut d = Desk::new(&listed()).await;
    let given = json!({"name": "Till", "words": "hold\nsay ok", "agent": "claude", "model": "opus", "effort": "low"});
    let said = d.uses("start", given).await;
    assert!(said.starts_with("Started ") && said.contains(" as your helper with claude opus low."), "{said}");
    let till = d.w.things.values().find(|it| it.name == "Till").unwrap().id;
    d.w.until("it works", |w| w.thing(till).at_it.is_some()).await;
    let row = |said: &str| said.lines().find(|it| it.contains("Till")).unwrap().to_owned();
    let said = d.uses("find", json!({})).await;
    assert!(row(&said).split(" | ").any(|it| it == "claude opus low"), "{said}");
    // One that waits for its end is named as well.
    d.uses("say", json!({"to": "Till", "model": "codex sonnet high"})).await;
    let said = d.uses("find", json!({})).await;
    assert!(row(&said).split(" | ").any(|it| it == "claude opus low, then codex sonnet high"), "{said}");
    std::fs::write(d.folder.path().join("go"), "").unwrap();
    d.w.until("it is done", |w| !w.busy(till)).await;
    let said = d.uses("find", json!({"words": "Till"})).await;
    assert!(row(&said).split(" | ").any(|it| it == "codex sonnet high"), "{said}");
}

/// `start` takes the names that people have for an agent and a model.
#[tokio::test]
async fn a_helper_starts_with_what_people_call_its_agent_and_model() {
    let mut agents = listed();
    agents[0]["models"] = json!([
        {"name": "claude-opus-5-6[1m]", "label": "Opus 5.6 (1M context)", "efforts": ["low", "high"]},
        {"name": "claude-opus-5-6", "label": "Opus 5.6", "efforts": ["low", "high"]},
        {"name": "claude-sonnet-5-6", "label": "Sonnet 5.6", "efforts": ["low", "high"]}
    ]);
    agents[2..].iter_mut().for_each(|it| it["models"] = json!(["sonnet", "haiku"]));
    agents[1]["models"] = json!([{"name": "gpt-6-sol", "label": "GPT 6 Sol", "efforts": ["low", "high"]}]);
    let mut d = Desk::new(&agents).await;
    let opus = |effort| of("claude", "claude-opus-5-6", effort);
    for (n, (given, is)) in [
        (json!({"agent": "Claude Code", "model": "Opus 5.6"}), opus(None)),
        (json!({"agent": "claude", "model": "opus high"}), opus(Some("high"))),
        (json!({"agent": "Claude Code", "model": "Opus", "effort": "High"}), opus(Some("high"))),
        (json!({"agent": "opus"}), opus(None)),
        (json!({"agent": "Codex CLI", "model": "sol"}), of("codex", "gpt-6-sol", None)),
        (json!({"model": "sol low"}), of("codex", "gpt-6-sol", Some("low"))),
        (json!({"agent": "Grok", "model": "Sonnet"}), of("grok", "sonnet", None)),
        (json!({"agent": "Open Code", "model": "haiku"}), of("opencode", "haiku", None)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut more = json!({"words": "say ok"});
        more.as_object_mut().unwrap().extend(given.as_object().unwrap().clone());
        let id = d.starts(&format!("Helper {n}"), more).await;
        assert_eq!(d.chosen(id), is, "{given}");
        d.w.until("it is done", |w| !w.busy(id) && w.ends(id).len() == 1).await;
    }
    let said = d.uses("start", json!({"name": "None", "words": "say ok", "agent": "Copilot"})).await;
    assert!(said.contains("There is no agent Copilot here. There are: pretend, claude, codex"), "{said}");
}

/// What its program called the model before is no name for the one that is chosen now.
#[tokio::test]
async fn who_answered_before_is_not_who_works_after_a_switch() {
    let mut d = Desk::new(&listed()).await;
    let given = json!({"words": "answers claude-opus-5-6\nsay ok", "agent": "claude", "model": "opus"});
    let till = d.starts("Till", given).await;
    d.w.until("it is done", |w| !w.busy(till) && w.ends(till).len() == 1).await;
    assert_eq!(d.w.thing(till).answers, Some(of("claude", "claude-opus-5-6", None)));
    d.uses("say", json!({"to": "Till", "model": "high"})).await;
    assert_eq!(d.w.thing(till).answers, Some(of("claude", "claude-opus-5-6", None)), "it is the same one");
    d.uses("say", json!({"to": "Till", "model": "sonnet"})).await;
    d.w.until("nobody answered yet", |w| w.thing(till).answers.is_none()).await;
    // The same while it is at work, from the next turn on.
    d.uses("say", json!({"to": "Till", "words": "answers claude-sonnet-5-6\nhold"})).await;
    d.w.until("its name", |w| w.thing(till).answers == Some(of("claude", "claude-sonnet-5-6", None))).await;
    d.uses("say", json!({"to": "Till", "model": "haiku"})).await;
    d.uses("say", json!({"to": "Till", "words": "say ok\nwait", "when": "next"})).await;
    assert_eq!(d.w.thing(till).answers, Some(of("claude", "claude-sonnet-5-6", None)));
    std::fs::write(d.folder.path().join("go"), "").unwrap();
    d.w.until("the next turn", |w| w.thing(till).at_it == Some(of("claude", "haiku", None))).await;
    assert_eq!(d.w.thing(till).answers, None);
}

/// Switches among all of them at any moment, while tools run and, from half of it on, while a stop is on its way and the
/// engine dies.
#[tokio::test]
async fn a_storm_of_switches_during_tools_and_stops_loses_nothing_and_ends_at_the_last_choice() {
    let mut d = Desk::new(&listed()).await;
    let (folder, thing) = (d.folder.path().to_owned(), d.w.thread_with(of("claude", "opus", None)).await);
    d.w.look_at(thing).await;
    let mut luck = std::env::var("STORM").map_or(7, |it| it.parse::<u64>().unwrap());
    let mut dice = |n: u64| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) % n
    };
    let (mut all, mut last, mut switches): (Vec<(ItemId, String)>, _, _) = (vec![], of("claude", "opus", None), 0);
    let calls = |w: &Window| {
        let of = |i: &Item| if let Body::Call(it) = &i.body { Some((it.target.clone(), it.state)) } else { None };
        w.all(thing).filter_map(of).collect::<Vec<_>>()
    };
    let open = |w: &Window, item| w.sent(item).is_none_or(|sent| matches!(sent, Sent::Waiting | Sent::Starting));
    let mut pressed = ActId::new();
    for hard in [false, true] {
        for round in 0..40 {
            let n = all.len();
            let act = match dice(if hard { 6 } else { 5 }) {
                0 | 1 => {
                    let (item, text) = (ItemId::new(), format!("say round {n}."));
                    let script = format!("{text}\nrun make {n}\nsleep 40\nran make {n} => made {n}\nsay over");
                    let how = if dice(2) == 0 { How::Now } else { How::Next };
                    all.push((item, text));
                    Act::Say {
                        thing,
                        item,
                        text: script,
                        files: vec![],
                        pick: Some(last.clone()),
                        how,
                        chosen: vec![],
                        by_hand: vec![],
                    }
                }
                5 => Act::Stop { thing },
                it => {
                    let model = ["opus", "sonnet"][dice(2) as usize];
                    last = of(ALL[dice(7) as usize].0, model, None);
                    if it == 2 {
                        Act::Pick { id: thing, pick: last.clone() }
                    } else {
                        switches += 1;
                        Act::Switch { thing, pick: last.clone() }
                    }
                }
            };
            pressed = ActId::new();
            d.w.send(Up::Do(Do { id: pressed, act }));
            d.w.wait(dice(80)).await;
            if hard && round % 13 == 12 {
                d.host.kill_and_start();
            }
        }
        // The next engine answers what was pressed before it gives its list. Behind one more answer the list is here as well.
        d.w.until("an answer to the last one", |w| w.done.iter().any(|(id, _)| *id == pressed)).await;
        d.w.workspace().await;
        d.w.until("rest", |w| !w.busy(thing) && all.iter().all(|(item, _)| !open(w, *item))).await;
        if !hard {
            let cut: Vec<_> = calls(&d.w).into_iter().filter(|it| it.1 != CallState::Done).collect();
            // Only one that began in the moment in which the stop was on its way to its program.
            assert!(cut.len() * 4 <= calls(&d.w).len(), "a switch ends tools: {cut:?}");
            // Of a message that was taken over before its tool began the next one goes on with what was said so far.
            assert!(calls(&d.w).len() > 5, "{}", all.len());
            assert!(all.iter().all(|(item, _)| d.w.sent(*item) == Some(Sent::Taken)), "nothing said is lost");
        }
        assert_eq!(d.chosen(thing), last);
    }
    d.w.assert_closed(thing);
    let mut ran: Vec<_> = calls(&d.w).into_iter().map(|it| it.0).filter(|it| it.starts_with("make ")).collect();
    let count = ran.len();
    ran.sort();
    ran.dedup();
    assert_eq!(ran.len(), count, "a tool ran twice");
    for (item, text) in &all {
        let into = |line: &String| line.starts_with(&format!("steer {text}"));
        let times = times_told(&folder, text) + told(&folder).iter().filter(|line| into(line)).count();
        let sent = d.w.sent(*item).unwrap();
        // On its way as an engine ended: it went along with what Nova said about that.
        let along =
            |i: &Item| matches!(&i.body, Body::Said(it) if it.by == Who::Agent(thing) && it.text.contains(text));
        let along = d.w.all(thing).filter(|i| along(i)).count();
        assert!(times <= 1 && along <= 1, "{text} {sent:?} was told {times} times, and went along {along} times");
        assert!(sent != Sent::Taken || times + along > 0, "{text} {sent:?} was told {times} times");
        assert!(sent != Sent::NotSent || times == 0, "{text}");
    }
    let took =
        d.w.all(thing).filter(|i| matches!(&i.body, Body::Said(it) if it.takes_over(thing) && it.sent == Sent::Taken));
    let took = took.count();
    println!("{} messages, {count} tools, {switches} pressed, {took} took over", all.len());
    assert!(took > 0 && took <= switches, "{took} of {switches}");
}

/// "Claude Haiku" is an agent and its model. Never the usual model without a word.
#[tokio::test]
async fn an_agent_and_its_model_in_one_name_start_that_model() {
    let mut d = Desk::new(&listed()).await;
    for (said, is) in [("Claude Haiku", "claude haiku"), ("codex sonnet high", "codex sonnet high")] {
        let heard = d.uses("start", json!({"words": "wait", "agent": said})).await;
        assert!(heard.contains(&format!(" with {is}.")), "{said}: {heard}");
    }
    let heard = d.uses("start", json!({"words": "wait", "agent": "Claude Mistral"})).await;
    assert!(heard.contains("claude has no model Mistral"), "{heard}");
}

/// The name in its list, letter for letter.
#[tokio::test]
async fn a_model_whose_name_ends_like_an_effort_is_taken_by_its_whole_name() {
    let mut agents = listed();
    agents[1]["models"] = json!([
        {"name": "gpt-6-codex", "label": "GPT 6 Codex", "efforts": ["low", "high"]},
        {"name": "gpt-6-codex-max", "label": "GPT 6 Codex Max", "efforts": ["low", "high"]}
    ]);
    let mut d = Desk::new(&agents).await;
    let till = d.starts("Till", json!({"words": "say ok", "agent": "codex", "model": "gpt-6-codex"})).await;
    d.w.until("it is done", |w| !w.busy(till) && w.ends(till).len() == 1).await;
    let heard = d.uses("say", json!({"to": "Till", "model": "GPT 6 Codex Max"})).await;
    assert!(heard.contains("codex gpt-6-codex-max from its next turn"), "{heard}");
}

/// These words stand in files and in what was remembered, too.
#[tokio::test]
async fn words_that_only_begin_like_an_agent_are_looked_for() {
    let mut d = Desk::new(&listed()).await;
    for words in ["code models", "open models", "price models"] {
        let heard = d.uses("find", json!({"words": words})).await;
        assert!(!heard.contains("list prices"), "{words}: {heard}");
    }
}

/// Whoever says "sonnet" has to know which one that became, also when words went along.
#[tokio::test]
async fn words_for_a_helper_and_its_new_model_are_both_answered() {
    let mut d = Desk::new(&listed()).await;
    let till = d.starts("Till", json!({"words": "say ok", "agent": "claude", "model": "opus"})).await;
    d.w.until("it is done", |w| !w.busy(till) && w.ends(till).len() == 1).await;
    let told = format!("Told {} \"Till\". It works with claude sonnet high from its next turn.", short(till.0));
    assert_eq!(d.uses("say", json!({"to": "Till", "model": "sonnet high", "words": "say more"})).await, told);
    d.w.until("it is done", |w| !w.busy(till) && w.ends(till).len() == 2).await;
    // What its copy changed and who works there are two things.
    let heard = d.uses("say", json!({"to": "Till", "model": "opus", "take": true})).await;
    assert!(heard.contains("take and model do not go together"), "{heard}");
    assert_eq!(d.chosen(till), of("claude", "sonnet", Some("high")));
}

/// It does not go on at once while a command runs, and its line still says so.
#[tokio::test]
async fn at_once_during_a_command_says_that_it_waits_for_that() {
    let mut d = Desk::new(&listed()).await;
    let words = "run make all\nhold\nran make all => made\nwait";
    let till = d.starts("Till", json!({"words": words, "agent": "claude", "model": "opus"})).await;
    let runs = |w: &Window| w.all(till).any(|i| matches!(&i.body, Body::Call(it) if it.state == CallState::Running));
    d.w.until("the command", runs).await;
    let heard = d.uses("say", json!({"to": "Till", "model": "sonnet", "when": "instead"})).await;
    assert_eq!(heard, format!("{} \"Till\" goes on with claude sonnet, after the step that runs now.", short(till.0)));
    std::fs::write(d.folder.path().join("go"), "").unwrap();
    d.w.until("the other one ends it", |w| w.ends(till).len() == 2 && !w.busy(till)).await;
}

/// It asks the person, and they give it another model before they answer. The question stays, and who goes on hears the answer.
#[tokio::test]
async fn an_answer_reaches_who_took_over_while_the_question_was_open() {
    let mut d = Desk::new(&listed()).await;
    let ask = json!({"question": "Which colour?"});
    let words = format!("tool ask {ask}\nsay done");
    let till = d.starts("Till", json!({"words": words, "agent": "claude", "model": "opus"})).await;
    d.w.until("the question", |w| w.asks(till).len() == 1).await;
    let question = d.w.asks(till)[0].id;
    let pick = of("codex", "sonnet", None);
    let pressed = std::time::Instant::now();
    d.w.ok(Act::Switch { thing: till, pick: pick.clone() }).await;
    d.w.until("the other one is through", |w| w.ends(till).len() == 2).await;
    println!("it went on after {:?}", pressed.elapsed());
    assert!(pressed.elapsed() < std::time::Duration::from_secs(20), "it waited for the answer");
    assert_eq!((d.w.asks(till).len(), d.w.asks(till)[0].state.clone()), (1, AskState::Open), "the question is gone");
    d.w.ok(Act::Answer { ask: question, answer: Answer::Words("Blue".into()) }).await;
    let heard = |w: &Window| {
        w.all(till)
            .any(|i| matches!(&i.body, Body::Said(it) if it.text.contains("My answer: Blue") && it.sent == Sent::Taken))
    };
    d.w.until("it hears it", |w| heard(w) && !w.busy(till)).await;
    assert_eq!(d.chosen(till), pick);
    let again = d.w.asks(till).len();
    assert_eq!(again, 1, "it asks once more");
}

/// The same while it waits for what another session answers.
#[tokio::test]
async fn an_answer_of_another_session_reaches_who_took_over() {
    let mut d = Desk::new(&listed()).await;
    let ada = d.starts("Ada", json!({"words": "say here", "agent": "grok", "model": "opus"})).await;
    d.w.until("it is done", |w| !w.busy(ada) && w.ends(ada).len() == 1).await;
    let say = json!({"to": short(ada.0), "words": "hold\nsay the sum is 42", "wait": true});
    let words = format!("tool say {say}\nsay done");
    let till = d.starts("Till", json!({"words": words, "agent": "claude", "model": "opus"})).await;
    d.w.until("it is asked", |w| w.busy(ada)).await;
    let pick = of("codex", "sonnet", None);
    let pressed = std::time::Instant::now();
    d.w.ok(Act::Switch { thing: till, pick: pick.clone() }).await;
    d.w.until("the other one is through", |w| w.ends(till).len() == 2).await;
    println!("it went on after {:?}", pressed.elapsed());
    std::fs::write(d.folder.path().join("go"), "").unwrap();
    let heard = |w: &Window| {
        w.all(till)
            .any(|i| matches!(&i.body, Body::Said(it) if it.text.contains("the sum is 42") && it.sent == Sent::Taken))
    };
    d.w.until("it hears it", |w| heard(w) && !w.busy(till)).await;
    assert_eq!(d.chosen(till), pick);
}
