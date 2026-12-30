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
    _host: Engine,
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
        Self { _host: host, w, boss, folder }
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
