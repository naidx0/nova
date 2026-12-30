//! Agents and models that only one of two computers has, by the names that people have for them.

use super::*;
use nova_agents::Agent;
use nova_model::tools::What;

/// An agent that only one of the two computers has.
struct Named {
    name: &'static str,
    label: &'static str,
    models: &'static [&'static str],
    works: Pretend,
}

impl Agent for Named {
    fn name(&self) -> &str {
        self.name
    }

    fn label(&self) -> String {
        self.label.into()
    }

    fn look(&self) -> nova_agents::Later<'_, AgentInfo> {
        let model = |id: &&str| ModelInfo {
            id: (*id).into(),
            label: (*id).into(),
            efforts: vec!["low".into(), "high".into()],
            usual: None,
            is: None,
        };
        Box::pin(async move {
            let models = self.models.iter().map(model).collect();
            AgentInfo { name: self.name.into(), label: self.label.into(), models, ..self.works.look().await }
        })
    }

    fn holds(&self, _: Rights) -> bool {
        true
    }

    fn start(&self, start: nova_agents::Start) -> nova_agents::Later<'_, nova_agents::Session> {
        self.works.start(start)
    }
}

/// Claude Code with these models on each of the two. None: it does not have it.
async fn with_claude(models: [&'static [&'static str]; 2]) -> (Two, Seat, Seat) {
    let claude = |which: usize, folder: &Path| {
        let works = Pretend { log: folder.join("pretend.log") };
        let it = Named { name: "claude", label: "Claude Code", models: models[which], works };
        if it.models.is_empty() { vec![] } else { vec![Arc::new(it) as Arc<dyn Agent>] }
    };
    let (it, mut near, mut far) = Two::called(["Laptop", "Desk"], claude).await;
    for (seat, models) in [&mut near, &mut far].into_iter().zip(models) {
        if !models.is_empty() {
            until_known(seat, "claude").await;
        }
    }
    (it, near, far)
}

async fn until_known(seat: &mut Seat, agent: &str) {
    let got = |s: &Seat| {
        s.heard.iter().any(|it| match it {
            Down::Got { got: Ok(Got::Agents(all)), .. } => {
                all.iter().any(|it| it.name == agent && !it.models.is_empty())
            }
            _ => false,
        })
    };
    // The first answer does not wait for all of them.
    let asks = async {
        while !got(seat) {
            seat.up(&Up::Get { id: 1, get: Get::Agents });
            let _ = timeout(Duration::from_millis(50), seat.hear()).await;
        }
    };
    timeout(LONG_ENOUGH, asks).await.unwrap_or_else(|_| panic!("nobody knows the models of {agent}"));
}

fn chosen(thing: &Thing) -> Option<Pick> {
    if let Kind::Thread { pick } = &thing.kind { pick.clone() } else { None }
}

/// Names as people say them count on the computer on which the helper begins.
#[tokio::test]
async fn a_helper_elsewhere_begins_with_what_people_call_its_agent() {
    let (it, mut near, mut far) = with_claude([&[], &["opus", "sonnet"]]).await;
    near.open(it.boss);
    let all = [
        (json!({"agent": "claude"}), None),
        (json!({"agent": "Claude Code"}), None),
        (json!({"agent": "Claude Code", "model": "Sonnet"}), Some("sonnet")),
        (json!({"agent": "opus"}), Some("opus")),
    ];
    for (n, (mut given, model)) in all.into_iter().enumerate() {
        let (name, said) = (format!("Till {n}"), given.to_string());
        for (key, is) in [("name", &*name), ("words", "say One"), ("computer", "desk")] {
            given[key] = json!(is);
        }
        asks(&mut near, it.boss, &tool("start", given)).await;
        let over = |s: &Seat| answers(s).contains("no agent") || answers(s).contains(&format!("\"{name}\" on Desk"));
        until(&mut near, "an answer", over).await;
        assert!(!answers(&near).contains("no agent"), "{said}: {}", answers(&near));
        let pick = chosen(&helper(&mut far, it.boss, &name).await).unwrap();
        assert_eq!((&*pick.agent, pick.model.as_deref()), ("claude", model), "{said}");
        until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
    }
}

/// Another model for a helper elsewhere: which there are, only that computer knows.
#[tokio::test]
async fn another_model_for_a_helper_elsewhere_is_one_of_that_computer() {
    let (it, mut near, mut far) = with_claude([&[], &["opus", "sonnet"]]).await;
    near.open(it.boss);
    let given = json!({"name": "Till", "words": "say One", "computer": "desk", "agent": "claude", "model": "opus"});
    asks(&mut near, it.boss, &tool("start", given)).await;
    let there = helper(&mut far, it.boss, "Till").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && it.line == "One").await;
    until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "model": "sonnet"}))).await;
    until_row(&mut near, it.boss, "the boss rests again", |it| !it.busy()).await;
    let is = |it: &Thing| chosen(it).and_then(|it| it.model).as_deref() == Some("sonnet");
    until_row(&mut far, there, &format!("its new model: {}", answers(&near)), is).await;
}

/// The other way round: a model that this computer has and that one lacks. Nobody may say that the helper works with it.
#[tokio::test]
async fn nobody_says_that_it_works_with_a_model_which_that_computer_lacks() {
    let (it, mut near, mut far) = with_claude([&["opus", "sonnet"], &["opus"]]).await;
    near.open(it.boss);
    let given = json!({"name": "Till", "words": "say One", "computer": "desk", "agent": "claude", "model": "opus"});
    asks(&mut near, it.boss, &tool("start", given)).await;
    let there = helper(&mut far, it.boss, "Till").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && it.line == "One").await;
    until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
    let before = answers(&near);
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "model": "sonnet"}))).await;
    until(&mut near, "an answer", |s| answers(s) != before).await;
    let said = answers(&near);
    assert!(!said.contains("works with claude sonnet"), "{said}");
    until(&mut near, "what came of it", |s| answers(s).contains("keeps its model: claude has no model sonnet")).await;
    // With words it is the same: they went to nobody, and whoever said them hears that.
    until_row(&mut near, it.boss, "the boss rests again", |it| !it.busy()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "words": "say Two", "model": "sonnet"}))).await;
    until(&mut near, "that nobody got the words", |s| answers(s).matches("It was told nothing").count() == 2).await;
    assert!(!it.told(1).contains("say Two"), "{}", it.told(1));
    assert!(chosen(&helper(&mut far, it.boss, "Till").await).is_some_and(|it| it.model.as_deref() == Some("opus")));
}

/// And a model that only that computer has is not refused here.
#[tokio::test]
async fn a_model_that_only_that_computer_has_is_not_refused_here() {
    let (it, mut near, mut far) = with_claude([&["opus"], &["opus", "sonnet"]]).await;
    near.open(it.boss);
    let given = json!({"name": "Till", "words": "say One", "computer": "desk", "agent": "claude", "model": "opus"});
    asks(&mut near, it.boss, &tool("start", given)).await;
    let there = helper(&mut far, it.boss, "Till").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && it.line == "One").await;
    until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
    let before = answers(&near);
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "model": "sonnet"}))).await;
    until(&mut near, "an answer", |s| answers(s) != before).await;
    assert!(!answers(&near).contains("no model"), "{}", answers(&near));
}

const BOTH: [&[&str]; 2] = [&["opus", "sonnet"], &["opus", "sonnet"]];

/// A helper on the other computer that works with opus, and whoever started it rests again.
async fn till(it: &Two, near: &mut Seat, far: &mut Seat, words: &str) -> ThingId {
    near.open(it.boss);
    let given = json!({"name": "Till", "words": words, "computer": "desk", "agent": "claude", "model": "opus"});
    asks(near, it.boss, &tool("start", given)).await;
    let there = helper(far, it.boss, "Till").await.id;
    until_row(near, it.boss, "the boss rests", |it| !it.busy() || it.line.starts_with("Waits for")).await;
    there
}

fn model(it: &Thing) -> Option<String> {
    chosen(it).and_then(|it| it.model)
}

/// What stands in this talk of another model.
fn changed(seat: &Seat, thing: ThingId) -> Vec<String> {
    let mut all = BTreeMap::new();
    for it in seat.items().into_iter().filter(|it| it.thing == thing) {
        if let Body::Did(did) = it.body
            && did.what == What::Changed
        {
            all.insert(it.id, did.name);
        }
    }
    all.into_values().collect()
}

/// That computer has just begun, or no window was open on it since: it has not asked its agents yet.
#[tokio::test]
async fn a_computer_that_has_just_begun_knows_the_names_of_its_models() {
    let (mut it, mut near, far) = with_claude(BOTH).await;
    near.open(it.boss);
    drop(far);
    let mut wrong = vec![];
    for (n, (mut given, (model, effort))) in [
        (json!({"agent": "claude", "model": "sonnet"}), ("sonnet", None)),
        (json!({"agent": "claude", "model": "sonnet high"}), ("sonnet", Some("high"))),
        (json!({"agent": "Claude Sonnet High"}), ("sonnet", Some("high"))),
        (json!({"agent": "sonnet"}), ("sonnet", None)),
    ]
    .into_iter()
    .enumerate()
    {
        it.ends(1);
        it.starts(1);
        let mut far = it.seat(1).await;
        let name = format!("Till {n}");
        let said = given.to_string();
        for (key, is) in [("name", &*name), ("words", "say One"), ("computer", "desk")] {
            given[key] = json!(is);
        }
        let refused = |s: &Seat| answers(s).matches("no agent").count() + answers(s).matches("has no model").count();
        let before = refused(&near);
        asks(&mut near, it.boss, &tool("start", given)).await;
        let over = |s: &Seat| refused(s) > before || answers(s).contains(&format!("\"{name}\" on Desk"));
        until(&mut near, "an answer", over).await;
        until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
        if refused(&near) > before {
            wrong.push(format!("{said}: refused: {}", answers(&near).lines().last().unwrap()));
            continue;
        }
        let pick = chosen(&helper(&mut far, it.boss, &name).await).unwrap();
        if (&*pick.agent, pick.model.as_deref(), pick.effort.as_deref()) != ("claude", Some(model), effort) {
            wrong.push(format!("{said}: {pick:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// There is no such model there, so who works goes on as before.
#[tokio::test]
async fn a_model_that_is_missing_there_stops_nobody() {
    let (it, mut near, mut far) = with_claude([&["opus", "sonnet"], &["opus"]]).await;
    let there = till(&it, &mut near, &mut far, "say begun\nwait").await;
    until_row(&mut near, there, "it works", |it| it.busy() && it.at_it.is_some()).await;
    let say = json!({"to": there.0, "words": "say more", "model": "sonnet", "when": "instead"});
    asks(&mut near, it.boss, &tool("say", say)).await;
    until(&mut near, "no", |s| answers(s).contains("keeps its model: claude has no model sonnet")).await;
    let row = until_row(&mut near, there, "it works on", |it| it.busy()).await;
    assert_eq!(model(&row).as_deref(), Some("opus"));
    assert_eq!(model(&rows(&far)[&there]).as_deref(), Some("opus"));
    assert!(!it.told(1).contains("say more"));
    until_row(&mut near, it.boss, "the boss rests", |it| !it.busy() || it.line.starts_with("Waits for")).await;
    // Nor does its talk say that something was changed.
    assert_eq!(changed(&near, it.boss), Vec::<String>::new());
}

/// Another model at once, in the middle of its work there.
#[tokio::test]
async fn at_once_another_model_goes_on_there() {
    let (it, mut near, mut far) = with_claude(BOTH).await;
    let there = till(&it, &mut near, &mut far, "say begun\nwait").await;
    until_row(&mut near, there, "it works", |it| it.busy() && it.at_it.is_some()).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": there.0, "model": "sonnet", "when": "instead"}))).await;
    until(&mut near, "what came of it", |s| answers(s).contains("goes on with sonnet")).await;
    until_row(&mut far, there, "sonnet goes on there", |it| model(it).as_deref() == Some("sonnet") && !it.busy()).await;
    until_row(&mut near, there, "and here", |it| model(it).as_deref() == Some("sonnet") && !it.busy()).await;
    until(&mut near, "the result", |s| came(s, it.boss).len() == 1).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    until_row(&mut near, it.boss, "the boss rests", |it| !it.busy()).await;
    assert_eq!(came(&near, it.boss).len(), 1);
    assert_eq!(changed(&near, it.boss), ["Till to sonnet"]);
}
