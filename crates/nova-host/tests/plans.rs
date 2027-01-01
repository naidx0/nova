//! A plan that an agent writes, a person changes and starts, and that goes on by itself. The words of a step are the
//! script that the pretend agent plays.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    plans::{By, DoPlan, Plan, Set, State, Step, What, Wish},
    *,
};
use serde_json::{Value, json};

struct Shop {
    host: Engine,
    w: Window,
    home: ThingId,
    /// Goes last: what still runs writes into it.
    _folder: tempfile::TempDir,
}

impl Shop {
    async fn open() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        let home = w.thread().await;
        Self { _folder: folder, host, w, home }
    }

    fn at(&self) -> &std::path::Path {
        self._folder.path()
    }

    /// The agent of the thread writes it, with its own tool.
    async fn written(&mut self, plan: Value) {
        let ends = self.w.ends(self.home).len();
        self.w.say(self.home, &format!("tool plan {plan}")).await;
        self.w.ended(self.home, ends + 1).await;
    }

    fn plan(&self) -> &Plan {
        &self.w.plans[&PlanId::of(self.home)]
    }

    fn step(&self, at: usize) -> &Step {
        &self.plan().steps[at]
    }

    async fn does(&mut self, act: DoPlan) {
        self.w.ok(Act::Plan(act)).await;
    }

    async fn set(&mut self, at: usize, set: Set) {
        let (thing, step) = (self.home, self.step(at).id);
        self.does(DoPlan::Step { thing, step, set }).await;
    }

    async fn words(&mut self, at: usize, words: &str) {
        let was = self.step(at).words.clone();
        self.set(at, Set::Words { words: words.into(), was }).await;
    }

    async fn start(&mut self) {
        self.does(self.plan().start()).await;
    }

    async fn until(&mut self, what: &str, is: impl Fn(&Plan) -> bool) {
        let id = PlanId::of(self.home);
        self.w.until(what, |w| w.plans.get(&id).is_some_and(&is)).await;
    }

    async fn over(&mut self) {
        self.until("the plan is done", Plan::over).await;
    }

    async fn thread_of(&mut self, at: usize) -> ThingId {
        self.until("its session", |it| it.steps[at].thing.is_some()).await;
        let thing = self.step(at).thing.unwrap();
        self.w.until("the row of it", |w| w.things.contains_key(&thing)).await;
        self.w.look_at(thing).await;
        thing
    }

    /// Until the agents of the first two are in the middle of their steps.
    async fn both_began(&mut self) {
        self.until("both work", |it| it.steps[..2].iter().all(|step| step.state == State::Works)).await;
        let began = [0, 1].map(|at| format!("began {}", tools::short(self.step(at).id.0)));
        let at = self.at().to_owned();
        self.w.until("both began", |_| began.iter().all(|line| told(&at).contains(line))).await;
    }

    /// How often an agent began with a step, as it wrote down itself. One that was cut off and goes on does not.
    fn began(&self, at: usize) -> usize {
        let began = format!("began {}", tools::short(self.step(at).id.0));
        told(self.at()).iter().filter(|line| **line == began).count()
    }
}

fn side_by_side() -> Value {
    json!({"title": "Open on Sundays", "why": "People ask for it.", "steps": [
        {"words": "sleep 300\nsay The hours are ten to four", "helper": true, "needs": [], "folder": "hours"},
        {"words": "sleep 300\nsay The page is built", "helper": true, "needs": [], "folder": "page"},
        {"words": "say Checked", "helper": true, "needs": [1, 2]},
    ]})
}

#[tokio::test]
async fn a_plan_is_written_changed_started_and_done() {
    let mut shop = Shop::open().await;
    shop.written(side_by_side()).await;
    let it = shop.plan().clone();
    assert_eq!((&*it.title, it.steps.len(), it.begun()), ("Open on Sundays", 3, false));
    assert!(shop.w.words(shop.home)[0].contains("Do not begin yourself"), "{:?}", shop.w.words(shop.home));
    // Nothing begins before it is started.
    shop.w.wait(200).await;
    assert_eq!(shop.w.things.values().filter(|thing| thing.from == Some(shop.home)).count(), 0);
    shop.words(0, "sleep 300\nsay The hours are ten to five").await;
    shop.start().await;
    shop.until("both at work", |it| it.steps[..2].iter().all(|step| step.state == State::Works)).await;
    assert_eq!(shop.step(2).state, State::Todo, "it needs both");
    let (first, second) = (shop.thread_of(0).await, shop.thread_of(1).await);
    let home = shop.w.thing(shop.home).clone();
    assert_eq!((home.mark, home.line), (Mark::Working { work: Work::Help }, "sleep 300".into()));
    shop.over().await;
    let said = |w: &Window, thing| match &w.all(thing).next().unwrap().body {
        Body::Said(said) => (said.by.clone(), said.text.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(said(&shop.w, first), (Who::Me, "sleep 300\nsay The hours are ten to five".into()));
    assert_eq!(said(&shop.w, second), (Who::Me, "sleep 300\nsay The page is built".into()));
    assert_eq!(shop.w.thing(first).from, Some(shop.home));
    let came: Vec<_> = shop.plan().steps.iter().map(|step| step.came.as_str()).collect();
    assert_eq!(came, ["The hours are ten to five", "The page is built", "Checked"]);
    // The third one was told what the others gave.
    let told = told(shop.at()).into_iter().find(|line| line.starts_with("say This is step 3")).unwrap();
    assert!(told.contains("The hours are ten to five") && told.contains("The page is built"), "{told}");
    let home = shop.home;
    shop.w.until("the session says so", |w| w.thing(home).mark == Mark::Fresh).await;
    assert_eq!(shop.w.thing(home).line, "The plan is done");
    assert_eq!([0, 1, 2].map(|at| shop.began(at)), [1, 1, 1]);
}

#[tokio::test]
async fn a_delayed_start_cannot_run_a_rewritten_offer() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "say Read the menu"}]})).await;
    let old = shop.plan().start();
    shop.written(json!({"steps": [{"words": "say Write a menu"}]})).await;
    assert_eq!(shop.step(0).words, "say Write a menu");
    assert_ne!(shop.w.act(Act::Plan(old)).await, Outcome::Ok);
    assert_eq!(shop.plan().starts, 0);
    assert!(!shop.step(0).due);
    shop.start().await;
    shop.over().await;
    assert_eq!(shop.began(0), 1);
}

#[tokio::test]
async fn start_on_two_devices_at_once_starts_each_step_once() {
    let mut shop = Shop::open().await;
    shop.written(side_by_side()).await;
    let mut phone = Window::open(shop.at());
    let press = shop.plan().start();
    let start = || Act::Plan(press.clone());
    let (one, two) = tokio::join!(shop.w.act(start()), phone.act(start()));
    assert_eq!((one, two), (Outcome::Ok, Outcome::Ok));
    shop.over().await;
    assert_eq!([0, 1, 2].map(|at| shop.began(at)), [1, 1, 1]);
    assert_eq!(shop.w.things.values().filter(|thing| thing.from == Some(shop.home)).count(), 3);
    // One that wakes much later and still has its press.
    phone.ok(start()).await;
    phone.wait(200).await;
    assert_eq!(phone.things.values().filter(|thing| thing.from == Some(shop.home)).count(), 3);
}

#[tokio::test]
async fn the_thread_itself_does_one_step_after_the_other() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [
        {"words": "sleep 200\nsay One"}, {"words": "say Two", "needs": []}, {"words": "say Three"},
    ]}))
    .await;
    shop.start().await;
    shop.until("the first", |it| it.steps[0].state == State::Works).await;
    assert_eq!(shop.step(1).state, State::Todo, "one session does one thing");
    // What the person says in between is no step, and what comes of it is not what came of one.
    shop.w.say(shop.home, "say By the way").await;
    shop.over().await;
    let came: Vec<_> = shop.plan().steps.iter().map(|step| step.came.as_str()).collect();
    assert_eq!(came, ["One", "Two", "Three"]);
    assert!(shop.plan().steps.iter().all(|step| step.thing == Some(shop.home)));
    let home = shop.home;
    shop.w.until("it was said", |w| w.words(home).contains(&"By the way")).await;
    crate::drafts::check_generated(&mut shop.w, home, "say Tw").await;
}

#[tokio::test]
async fn what_works_in_one_folder_does_not_run_at_the_same_time() {
    let mut shop = Shop::open().await;
    let step = |folder: &str| json!({"words": "sleep 200\nsay Done", "helper": true, "needs": [], "folder": folder});
    shop.written(json!({"steps": [step("shop"), step("shop/hours"), step("site")]})).await;
    shop.start().await;
    shop.until("two of them", |it| it.steps[0].state == State::Works && it.steps[2].state == State::Works).await;
    assert_eq!(shop.step(1).state, State::Todo);
    shop.until("the other one", |it| it.steps[1].state == State::Works).await;
    assert_eq!(shop.step(0).state, State::Done);
    shop.over().await;
}

#[tokio::test]
async fn a_step_waits_for_the_person_and_goes_on_with_the_answer() {
    let mut shop = Shop::open().await;
    let ask = json!({"question": "When do you close?", "answers": ["Four", "Five"]});
    shop.written(json!({"steps": [
        {"words": format!("tool ask {ask}\nsay Then until then"), "helper": true}, {"words": "say Built", "helper": true},
    ]}))
    .await;
    shop.start().await;
    shop.until("it waits", |it| it.steps[0].state == State::Waits).await;
    let (thing, home) = (shop.thread_of(0).await, shop.home);
    shop.w.until("the session says for what", |w| w.thing(home).line.starts_with("Needs you: ")).await;
    shop.w.until("the question", |w| !w.asks(thing).is_empty()).await;
    // The engine ends while it waits: the question stays, and the answer comes as a message.
    shop.host.kill_and_start();
    shop.w.until("it is back", |w| w.starts.len() == 2).await;
    shop.until("it still waits", |it| it.steps[0].state == State::Waits).await;
    let ask = shop.w.asks(thing)[0].id;
    shop.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![1]) }).await;
    shop.over().await;
    assert_eq!(shop.step(0).came, "The answer: Five");
    assert_eq!([shop.began(0), shop.began(1)], [1, 1]);
}

#[tokio::test]
async fn a_question_that_is_put_away_stays_so_for_every_device_until_it_is_answered() {
    let mut shop = Shop::open().await;
    let ask = json!({"question": "When do you close?", "answers": ["Four", "Five"]});
    shop.written(json!({"steps": [{"words": format!("tool ask {ask}"), "helper": true}]})).await;
    shop.start().await;
    let thing = shop.thread_of(0).await;
    let later = |until| Act::Later { thing, until };
    shop.until("it waits", |it| it.steps[0].state == State::Waits).await;
    shop.w.ok(later(Some(i64::MAX))).await;
    shop.w.until("this window hears of it", |w| w.thing(thing).times.later == Some(i64::MAX)).await;
    shop.host.kill_and_start();
    shop.w.until("it is back", |w| w.starts.len() == 2).await;
    shop.w.until("and has it still", |w| w.thing(thing).times.later == Some(i64::MAX)).await;
    let ask = shop.w.asks(thing)[0].id;
    shop.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    shop.w.until("answered", |w| w.thing(thing).times.later.is_none()).await;
    let home = Act::Later { thing: shop.home, until: Some(9) };
    assert_eq!(shop.w.no(home).await, NoCode::Late, "that one asks nothing");
}

#[tokio::test]
async fn a_step_at_work_keeps_its_words_until_it_is_told() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "wait\nsay Four", "helper": true}]})).await;
    shop.start().await;
    let thing = shop.thread_of(0).await;
    shop.until("it works", |it| it.steps[0].state == State::Works).await;
    shop.words(0, "say Five").await;
    shop.until("both words", |it| it.steps[0].old.is_some()).await;
    assert_eq!(shop.step(0).old.as_deref(), Some("wait\nsay Four"));
    let step = shop.step(0).id;
    shop.does(DoPlan::Tell { thing: shop.home, step }).await;
    shop.until("told", |it| it.steps[0].old.is_none()).await;
    shop.w
        .until("its session got it", |w| {
            w.all(thing).any(|item| matches!(&item.body, Body::Said(said) if said.text.contains("say Five")))
        })
        .await;
    assert_eq!(shop.w.no(Act::Plan(DoPlan::Tell { thing: shop.home, step })).await, NoCode::Late, "only once");
    crate::drafts::check_generated(&mut shop.w, thing, "I changed the words").await;
}

// Pretend plays the marked lines, without performing its default show for Tell's introduction.
// The question holds the new turn open. Only its answer produces the result the next step needs.
async fn tell_helper(original: &str, before: State) {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [
        {"words": original, "helper": true}, {"words": "say Checked", "helper": true, "needs": [1]},
    ]}))
    .await;
    shop.start().await;
    let thing = shop.thread_of(0).await;
    match before {
        State::Works => shop.w.until("the original turn", |w| w.words(thing).contains(&"Working")).await,
        State::Done => shop.over().await,
        _ => shop.until("the original attempt stopped", |it| matches!(it.steps[0].state, State::Stopped(_))).await,
    }
    assert_eq!(shop.step(0).state, before);
    let step = shop.step(0).id;
    let words = "<message edit>\nchoose Four, Five\nsay Until\nmore \\sfive\n</message edit>";
    shop.words(0, words).await;
    shop.until("the edit", |it| it.steps[0].old.is_some()).await;
    assert_eq!(shop.step(0).old.as_deref(), Some(original));
    let tell = DoPlan::Tell { thing: shop.home, step };
    shop.does(tell.clone()).await;
    if before == State::Works {
        std::fs::write(shop.at().join("go"), "").unwrap();
    }

    shop.w.until("the edited turn", |w| !w.asks(thing).is_empty() || w.ends(thing).len() >= 2).await;
    let text = format!("I changed the words of what you do here. Now they are:\n\n{words}");
    let sent: Vec<_> = shop
        .w
        .all(thing)
        .filter_map(|item| match &item.body {
            Body::Said(s) if s.by == Who::Me && s.sent == Sent::Taken && s.text == text => item.run,
            _ => None,
        })
        .collect();
    let question = shop.w.all(thing).find(|item| matches!(item.body, Body::Ask(_))).unwrap();
    assert_eq!(sent, [question.run.unwrap()]);
    assert_eq!(shop.w.ends(thing).len(), 1);
    assert!(shop.w.all(thing).any(|item| matches!(item.body, Body::Ended(_)) && item.run != question.run));
    assert_eq!(shop.step(0).old, None);
    if before != State::Done {
        assert_eq!((&shop.step(1).state, shop.step(1).thing, shop.began(1)), (&State::Todo, None, 0));
    }
    assert!(shop.step(0).at_work(), "the edited turn is still asking: {:?}", shop.step(0));

    let ask = shop.w.asks(thing)[0].id;
    shop.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![1]) }).await;
    shop.w.ended(thing, 2).await;
    assert_eq!(shop.w.no(Act::Plan(tell)).await, NoCode::Late);
    assert_eq!((shop.step(0).id, shop.step(0).thing), (step, Some(thing)));
    assert!(shop.step(0).before.is_empty(), "Tell continues the same attempt");
    assert_eq!((&shop.step(0).state, &*shop.step(0).came), (&State::Done, "Until five"));
    assert!(shop.step(1).thing.is_some());
    shop.over().await;
    assert_eq!([shop.began(0), shop.began(1)], [1, 1]);
    if before != State::Done {
        let next = told(shop.at()).into_iter().find(|line| line.starts_with("say This is step 2")).unwrap();
        assert!(next.contains("Until five"), "{next}");
    }
}

#[tokio::test]
async fn tell_resumes_a_stopped_helper_before_its_dependent() {
    tell_helper("fail Closed", State::Stopped("Closed".into())).await;
}

#[tokio::test]
async fn tell_updates_a_completed_helper_without_repeating_its_dependent() {
    tell_helper("say Four", State::Done).await;
}

#[tokio::test]
async fn tell_that_misses_the_first_turn_holds_the_dependent() {
    tell_helper("misses\nsay Working\nhold\nsay Four", State::Works).await;
}

#[tokio::test]
async fn tell_keeps_its_only_place_through_a_late_refusal() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [
        {"words": "misses\nsay Working\nhold\nsay Four", "helper": true},
        {"words": "say Other\nwait", "helper": true, "needs": []},
    ]}))
    .await;
    let (thing, step) = (shop.home, shop.step(0).id);
    shop.does(DoPlan::Rules { thing, at_once: 1, together: false }).await;
    shop.until("one place", |it| it.at_once == 1).await;
    shop.start().await;
    let first = shop.thread_of(0).await;
    shop.w.until("the original turn", |w| w.words(first).contains(&"Working")).await;
    assert!(shop.step(1).due && shop.step(1).thing.is_none());
    shop.words(0, "<message edit>\nsay Correcting\nwait\n</message edit>").await;
    shop.does(DoPlan::Tell { thing, step }).await;
    shop.w
        .until("the steer went out", |w| {
            w.all(first)
                .any(|i| matches!(&i.body, Body::Said(s) if s.sent == Sent::Starting && s.text.contains("Correcting")))
        })
        .await;
    std::fs::write(shop.at().join("go"), "").unwrap();
    shop.w.until("the correction started its own turn", |w| w.words(first).contains(&"Correcting")).await;
    assert_eq!(shop.w.ends(first), [Why::Done]);
    assert!(shop.step(0).at_work());
    assert_eq!(shop.plan().steps.iter().filter(|s| s.at_work()).count(), 1, "{:?}", shop.plan().steps);
    assert_eq!((&shop.step(1).state, shop.step(1).thing), (&State::Todo, None));
}

enum AfterTell {
    Replay,
    Timeout,
    Restart,
    Resend,
    Cancel,
    BeforeResult { again: bool, taken: bool },
    StopBeforeReplay,
    AgainBeforeReplay,
    StopBeforeRefusal,
    StopBeforeIdleConfirmation,
    StopBeforeExpiry,
}

async fn pending_tell(case: AfterTell) {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::{Event, Tell};

    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let (plan, step, other) = (PlanId::of(thing), StepId::new(), StepId::new());
    let change = |step, set| Act::Plan(DoPlan::Step { thing, step, set });
    w.ok(change(step, Set::New { words: "Four".into(), after: None })).await;
    w.ok(change(step, Set::By(By::Helper(None)))).await;
    w.ok(change(other, Set::New { words: "Other".into(), after: Some(step) })).await;
    w.ok(change(other, Set::Needs(Some(vec![])))).await;
    w.ok(Act::Plan(DoPlan::Rules { thing, at_once: 1, together: false })).await;
    w.until("one slot", |w| w.plans[&plan].at_once == 1 && w.plans[&plan].needs(1).is_empty()).await;
    w.ok(Act::Plan(w.plans[&plan].start())).await;
    w.until("a single helper", |w| w.plans[&plan].steps[0].thing.is_some()).await;
    assert!(w.plans[&plan].steps[1].due && w.plans[&plan].steps[1].thing.is_none());
    let helper = w.plans[&plan].steps[0].thing.unwrap();
    w.look_at(helper).await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    p.words("first", "Old result").await;
    w.until("original is live", |w| w.words(helper).contains(&"Old result")).await;
    w.ok(change(step, Set::Words { words: "Five".into(), was: "Four".into() })).await;
    w.ok(Act::Plan(DoPlan::Tell { thing, step })).await;
    let Tell::Steer { key, text, .. } = p.hear().await else { panic!("expected a steer") };
    assert!(text.contains("Five"));
    let item = key.parse::<ItemId>().unwrap();
    w.until("claimed", |w| w.sent(item) == Some(Sent::Starting)).await;

    if matches!(case, AfterTell::Cancel) {
        w.ok(Act::Plan(DoPlan::Stop { thing, step: None, seen: None })).await;
        assert!(matches!(p.hear().await, Tell::Stop));
        p.tell(Event::Steered { key, taken: true }).await;
        p.end(first, Why::Stopped).await;
        w.until("stopped", |w| matches!(w.plans[&plan].steps[0].state, State::Stopped(_))).await;
        assert_eq!(w.sent(item), Some(Sent::Taken), "the driver confirmed delivery before the end");
        return;
    }

    if let AfterTell::BeforeResult { again, taken } = case {
        let act = if again {
            DoPlan::Again { thing, step, times: 0 }
        } else {
            DoPlan::Stop { thing, step: Some(step), seen: None }
        };
        w.ok(Act::Plan(act)).await;
        assert!(matches!(p.hear().await, Tell::Stop), "the original turn must hear Stop first");
        // The program reports success after hearing Stop. Its own start and receipt arrive together.
        p.end(first, Why::Done).await;
        if taken {
            p.tell(Event::Began(None)).await;
        }
        p.tell(Event::Steered { key, taken }).await;

        // Check every plan update, including one between the original end and the receipt.
        let held = |w: &Window| {
            let steps = &w.plans[&plan].steps;
            assert!(steps[0].at_work() && steps[0].thing == Some(helper), "{steps:?}");
            assert!(steps[0].before.is_empty() && steps[1].thing.is_none(), "{steps:?}");
        };
        w.until("the original result", |w| {
            held(w);
            !w.ends(helper).is_empty()
        })
        .await;
        assert_eq!(w.ends(helper), [Why::Stopped]);
        assert_eq!(w.sent(item), Some(Sent::Unsure));
        let correction_run = |w: &Window| w.all(helper).find(|i| i.id == item).unwrap().run.unwrap();
        let original = correction_run(&w);
        let receipt = if taken { Sent::Taken } else { Sent::NotSent };
        w.until("the late receipt", |w| {
            held(w);
            w.sent(item) == Some(receipt)
        })
        .await;
        if taken {
            let replay = correction_run(&w);
            assert_ne!(replay, original);
            assert!(matches!(p.hear().await, Tell::Stop), "the replay needs its own Stop");
            assert!(programs.none(), "a successor started before the replay ended");
            p.tell(Event::Ended(None, Why::Stopped)).await;
            w.until("the replay ended", |w| {
                held(w);
                w.ends(helper).len() == 2
            })
            .await;
            assert_eq!(w.ends(helper), [Why::Stopped, Why::Stopped]);
            assert!(w.all(helper).any(|i| i.run == Some(replay) && matches!(i.body, Body::Ended(_))));
        } else {
            // Drain through retirement so a queued resend cannot escape the check.
            p.gone().await;
        }

        w.until("the successor has the place", |w| {
            let steps = &w.plans[&plan].steps;
            if again {
                steps[0].thing.is_some_and(|id| id != helper) && steps[0].before.len() == 1 && steps[1].thing.is_none()
            } else {
                matches!(steps[0].state, State::Stopped(_)) && steps[1].thing.is_some()
            }
        })
        .await;
        let mut next = programs.next().await;
        let Tell::Say { text, .. } = next.hear().await else { panic!("expected the successor") };
        let (number, expected) = if again { (1, step) } else { (2, other) };
        assert!(text.contains(&format!("This is step {number} ({})", tools::short(expected.0))), "{text}");
        assert!(text.contains(if again { "Five" } else { "Other" }), "{text}");
        assert_eq!(w.sent(item), Some(receipt));
        return;
    }

    p.end(first, Why::Done).await;
    w.ended(helper, 1).await;
    assert_eq!(w.sent(item), Some(Sent::Unsure));
    assert!(w.plans[&plan].steps[0].at_work());
    match case {
        AfterTell::StopBeforeRefusal | AfterTell::StopBeforeIdleConfirmation | AfterTell::StopBeforeExpiry => {
            w.ok(Act::Plan(DoPlan::Stop { thing, step: Some(step), seen: None })).await;
            let idle = matches!(case, AfterTell::StopBeforeIdleConfirmation);
            if !matches!(case, AfterTell::StopBeforeExpiry) {
                p.tell(Event::Steered { key, taken: idle }).await;
            }
            w.until("no replay to stop", |w| {
                let steps = &w.plans[&plan].steps;
                matches!(steps[0].state, State::Stopped(_)) && steps[1].thing.is_some()
            })
            .await;
            if idle && !p.is_gone() {
                w.until("the idle receipt", |w| w.sent(item) == Some(Sent::Taken)).await;
            } else {
                assert!(matches!(w.sent(item), Some(Sent::NotSent | Sent::Unsure | Sent::TakenBack)));
            }
            while let Ok(told) = p.told.try_recv() {
                assert!(matches!(told, Tell::Name(_)), "unexpected instruction after cancellation: {told:?}");
            }
        }
        AfterTell::StopBeforeReplay | AfterTell::AgainBeforeReplay => {
            let again = matches!(case, AfterTell::AgainBeforeReplay);
            let act = if again {
                DoPlan::Again { thing, step, times: 0 }
            } else {
                DoPlan::Stop { thing, step: Some(step), seen: None }
            };
            w.ok(Act::Plan(act)).await;
            // The result came first. The same Claude program can still accept the steer.
            p.tell(Event::Began(None)).await;
            p.tell(Event::Steered { key, taken: true }).await;
            w.until("delivery or retirement", |w| p.is_gone() || w.sent(item) == Some(Sent::Taken)).await;
            if !p.is_gone() {
                let steps = &w.plans[&plan].steps;
                assert!(steps[0].at_work() && steps[0].thing == Some(helper), "{steps:?}");
                assert!(steps[0].before.is_empty() && steps[1].thing.is_none(), "{steps:?}");
                assert!(matches!(p.hear().await, Tell::Stop));
                p.tell(Event::Ended(None, Why::Stopped)).await;
            }
            w.until("a place after cancellation", |w| {
                let steps = &w.plans[&plan].steps;
                if again {
                    steps[0].thing.is_some_and(|id| id != helper) && steps[0].before.len() == 1
                } else {
                    matches!(steps[0].state, State::Stopped(_)) && steps[1].thing.is_some()
                }
            })
            .await;
        }
        AfterTell::Replay => {
            // Claude reports a replay after the result in this order.
            p.tell(Event::Began(None)).await;
            p.tell(Event::Steered { key, taken: true }).await;
            p.words("replay", "Corrected result").await;
            w.until("replay is live", |w| w.words(helper).contains(&"Corrected result")).await;
            assert_eq!(w.sent(item), Some(Sent::Taken));
            assert!(w.plans[&plan].steps[0].at_work(), "{:?}", w.plans[&plan].steps);
            assert_eq!(w.plans[&plan].steps[1].thing, None);
            p.tell(Event::Ended(None, Why::Done)).await;
            w.until("next step", |w| w.plans[&plan].steps[1].thing.is_some()).await;
            assert_eq!(w.plans[&plan].steps[0].came, "Corrected result");
        }
        AfterTell::Timeout | AfterTell::Restart => {
            let _restarted = if matches!(case, AfterTell::Restart) {
                drop(_host);
                Some(Here::start(folder.path(), &[&agent]))
            } else {
                None
            };
            w.until("the receipt expired", |w| w.plans[&plan].steps[1].thing.is_some()).await;
            let second = w.plans[&plan].steps[1].thing.unwrap();
            w.look_at(second).await;
            let mut b = programs.next().await;
            let second_key = b.begin().await;
            b.words("other", "Busy").await;
            w.until("second helper running", |w| w.words(second).contains(&"Busy")).await;
            assert!(matches!(w.plans[&plan].steps[0].state, State::Stopped(_)));
            let _ = w.act(Act::SendAgain { item }).await;
            assert_eq!(w.plans[&plan].steps.iter().filter(|s| s.at_work()).count(), 1);
            assert!(matches!(w.sent(item), Some(Sent::Unsure | Sent::NotSent)));
            // Rejection must not consume the edit. A free place lets the person retry it.
            b.end(second_key, Why::Done).await;
            w.until("a free place", |w| w.plans[&plan].steps[1].state == State::Done).await;
            w.ok(Act::SendAgain { item }).await;
            w.until("the retry", |w| w.plans[&plan].steps[0].at_work()).await;
            assert_eq!(w.plans[&plan].steps[0].thing, Some(helper));
        }
        AfterTell::Resend => assert_eq!(w.no(Act::SendAgain { item }).await, NoCode::Late),
        AfterTell::Cancel | AfterTell::BeforeResult { .. } => unreachable!(),
    }
}

#[tokio::test]
async fn an_accepted_replay_holds_the_only_place_until_its_own_result() {
    pending_tell(AfterTell::Replay).await;
}

#[tokio::test]
async fn resending_a_timed_out_correction_needs_a_free_place() {
    pending_tell(AfterTell::Timeout).await;
}

#[tokio::test]
async fn resending_a_correction_after_restarting_needs_a_free_place() {
    pending_tell(AfterTell::Restart).await;
}

#[tokio::test]
async fn resending_a_correction_during_the_receipt_wait_is_refused() {
    pending_tell(AfterTell::Resend).await;
}

#[tokio::test]
async fn stop_keeps_a_delivery_confirmed_before_the_end() {
    pending_tell(AfterTell::Cancel).await;
}

#[tokio::test]
async fn stop_before_the_result_holds_the_place_until_the_confirmed_replay_ends() {
    pending_tell(AfterTell::BeforeResult { again: false, taken: true }).await;
}

#[tokio::test]
async fn again_before_the_result_waits_for_the_confirmed_replay_to_end() {
    pending_tell(AfterTell::BeforeResult { again: true, taken: true }).await;
}

#[tokio::test]
async fn stop_before_the_result_never_resends_a_refused_correction() {
    pending_tell(AfterTell::BeforeResult { again: false, taken: false }).await;
}

#[tokio::test]
async fn again_before_the_result_replaces_the_helper_without_resending_a_refused_correction() {
    pending_tell(AfterTell::BeforeResult { again: true, taken: false }).await;
}

#[tokio::test]
async fn stop_during_the_receipt_wait_still_reaches_a_confirmed_replay() {
    pending_tell(AfterTell::StopBeforeReplay).await;
}

#[tokio::test]
async fn again_during_the_receipt_wait_does_not_overlap_a_confirmed_replay() {
    pending_tell(AfterTell::AgainBeforeReplay).await;
}

#[tokio::test]
async fn stop_during_the_receipt_wait_never_resends_a_refused_correction() {
    pending_tell(AfterTell::StopBeforeRefusal).await;
}

#[tokio::test]
async fn stop_during_the_receipt_wait_accepts_an_idle_confirmation() {
    pending_tell(AfterTell::StopBeforeIdleConfirmation).await;
}

#[tokio::test]
async fn stop_during_the_receipt_wait_releases_a_place_on_expiry() {
    pending_tell(AfterTell::StopBeforeExpiry).await;
}

async fn second_step_here() -> Shop {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "say First"}, {"words": "say Working\nhold\nsay Second"}]})).await;
    shop.start().await;
    let home = shop.home;
    shop.w.until("the second step began", |w| w.words(home).contains(&"Working")).await;
    assert_eq!([0, 1].map(|at| shop.step(at).thing), [Some(home); 2]);
    assert_eq!((&shop.step(0).state, &shop.step(1).state), (&State::Done, &State::Works));
    shop
}

#[tokio::test]
async fn tell_reaches_the_step_currently_working_here() {
    let mut shop = second_step_here().await;
    let (thing, step) = (shop.home, shop.step(1).id);
    shop.words(1, "say New second").await;
    shop.does(DoPlan::Tell { thing, step }).await;
    shop.w
        .until("the same turn heard it", |w| {
            w.words(thing)
                .iter()
                .any(|line| line.starts_with("And: I changed the words") && line.contains("say New second"))
        })
        .await;
    assert_eq!(shop.step(1).old, None);
    std::fs::write(shop.at().join("go"), "").unwrap();
    shop.over().await;
    assert_eq!(shop.w.ends(thing), [Why::Done, Why::Done, Why::Done]);
    assert_eq!([0, 1].map(|at| shop.step(at).came.as_str()), ["First", "Second"]);
}

#[tokio::test]
async fn tell_cannot_send_an_earlier_edit_to_another_step_working_here() {
    let mut shop = second_step_here().await;
    let (thing, step) = (shop.home, shop.step(0).id);
    shop.words(0, "say New first").await;
    shop.until("the unsent edit", |it| it.steps[0].old.is_some()).await;
    let before = shop.plan().clone();
    let outcome = shop.w.act(Act::Plan(DoPlan::Tell { thing, step })).await;
    assert_eq!(shop.step(0).old.as_deref(), Some("say First"), "{outcome:?}");
    assert_eq!(shop.plan().steps, before.steps);
    assert!(matches!(outcome, Outcome::No(_)), "{outcome:?}");
    assert!(
        !shop.w.all(thing).any(|item| matches!(&item.body, Body::Said(s) if s.text.contains("I changed the words")))
    );
    std::fs::write(shop.at().join("go"), "").unwrap();
    shop.over().await;
    assert_eq!(shop.w.ends(thing), [Why::Done, Why::Done, Why::Done]);
    assert_eq!([0, 1].map(|at| shop.step(at).came.as_str()), ["First", "Second"]);
    assert_eq!(shop.step(0).old.as_deref(), Some("say First"));
    assert!(!told(shop.at()).iter().any(|line| line.starts_with("steer ")));
}

#[tokio::test]
async fn a_step_that_fails_holds_up_the_rest_and_can_be_tried_again() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [
        {"words": "fail The bank is closed", "helper": true}, {"words": "say Paid", "helper": true},
    ]}))
    .await;
    shop.start().await;
    shop.until("it stopped", |it| it.steps[0].state == State::Stopped("The bank is closed".into())).await;
    let (first, home) = (shop.thread_of(0).await, shop.home);
    shop.w.until("the session says so", |w| w.thing(home).mark == Mark::Stopped).await;
    shop.w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
    assert_eq!(shop.step(1).state, State::Todo);
    shop.words(0, "say Open again").await;
    let again = DoPlan::Again { thing: home, step: shop.step(0).id, times: 0 };
    shop.does(again.clone()).await;
    shop.over().await;
    let step = shop.step(0);
    assert_ne!(step.thing, Some(first), "in a session of its own");
    let before = &step.before[0];
    assert_eq!(
        (before.thing, &*before.words, &*before.came),
        (Some(first), "fail The bank is closed", "The bank is closed")
    );
    assert_eq!(shop.w.no(Act::Plan(again)).await, NoCode::Late, "the other device pressed for the time before");
    shop.w.until("nobody has to help any more", |w| w.decisions.iter().all(|it| it.state != Decided::Open)).await;
}

#[tokio::test]
async fn what_the_card_of_its_thread_sets_going_the_step_goes_on_with() {
    let mut shop = Shop::open().await;
    std::fs::write(shop.at().join("signed-out"), "").unwrap();
    shop.w.until("nothing", |_| true).await;
    let (thing, step) = (shop.home, StepId::new());
    let new = |step, words: &str, after| DoPlan::Step { thing, step, set: Set::New { words: words.into(), after } };
    shop.does(new(step, "say Paid", None)).await;
    shop.does(DoPlan::Step { thing, step, set: Set::By(By::Helper(None)) }).await;
    shop.until("two changes", |it| it.steps.first().is_some_and(|step| step.by == By::Helper(None))).await;
    shop.start().await;
    shop.until("it stopped", |it| matches!(it.steps[0].state, State::Stopped(_))).await;
    shop.w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
    std::fs::remove_file(shop.at().join("signed-out")).unwrap();
    let card = shop.w.decisions.iter().find(|it| it.state == Decided::Open).unwrap().clone();
    let again = card.choices.iter().position(|way| way.label == "Try again").unwrap() as u32;
    shop.w.ok(card.press(again).unwrap()).await;
    shop.over().await;
    assert_eq!((&*shop.step(0).came, shop.began(0)), ("Paid", 1));
}

/// The limit of its agent is no fault. The session stands at it like any other, and is not called failed.
#[tokio::test]
async fn a_step_at_the_limit_of_its_agent_has_not_failed() {
    for helper in [false, true] {
        let mut shop = Shop::open().await;
        shop.written(json!({"steps": [
            {"words": "say Read"}, {"words": "say I begin\nlimit 60", "helper": helper}, {"words": "say Last"},
        ]}))
        .await;
        shop.start().await;
        shop.until("it stands", |it| matches!(it.steps[1].state, State::Stopped(_))).await;
        let (home, at) = (shop.home, shop.thread_of(1).await);
        shop.w.until("nobody works", |w| !w.thing(home).busy() && !w.thing(at).busy()).await;
        shop.w.wait(100).await;
        for thing in [home, at] {
            let it = shop.w.thing(thing);
            assert!(it.limit.is_some() || it.mark != Mark::Stopped, "{helper}: {:?} {}", it.mark, it.line);
        }
        assert!(shop.w.thing(at).limit.is_some(), "its own session says until when");
        assert_eq!(shop.step(2).state, State::Todo);
    }
}

/// It goes on by itself once its limit is over. Who stops the plan meant that, too.
#[tokio::test]
async fn a_plan_that_is_stopped_at_its_limit_does_not_go_on_by_itself() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "say I begin\nlimit 60"}, {"words": "say Last"}]})).await;
    shop.start().await;
    shop.until("it stands", |it| it.steps[0].state.at_limit()).await;
    let goes_on = |w: &Window| w.decisions.iter().any(|it| matches!(it.state, Decided::Chosen { .. }));
    shop.w.until("it goes on by itself", goes_on).await;
    shop.does(DoPlan::Stop { thing: shop.home, step: None, seen: None }).await;
    shop.w.until("it does not any more", |w| !goes_on(w)).await;
    assert!(shop.w.decisions.iter().all(|it| it.state != Decided::Open), "and nobody is asked about it");
}

#[tokio::test]
async fn stop_ends_what_runs_and_what_would_come() {
    let mut shop = Shop::open().await;
    let step = |folder: &str| json!({"words": "wait\nsay Done", "helper": true, "needs": [], "folder": folder});
    shop.written(json!({"steps": [step("a"), step("b"), {"words": "say Last", "helper": true}]})).await;
    shop.start().await;
    shop.both_began().await;
    let (thing, one) = (shop.home, shop.step(0).id);
    shop.does(DoPlan::Stop { thing, step: Some(one), seen: None }).await;
    let by_you = State::Stopped("You stopped it.".into());
    shop.until("the first", |it| it.steps[0].state == by_you).await;
    assert_eq!((&shop.step(1).state, shop.step(2).due), (&State::Works, true), "only that one");
    // The thread itself has a stop, too, and nothing of its own runs.
    shop.w.ok(Act::Stop { thing }).await;
    shop.until("all of it", |it| it.steps[1].state == by_you && !it.at_work()).await;
    assert!(!shop.step(2).due);
    shop.w.until("the session rests", |w| !w.busy(thing)).await;
    let again = DoPlan::Again { thing, step: one, times: 0 };
    shop.does(again).await;
    shop.until("it works again", |it| it.steps[0].state == State::Works).await;
    // Again, for one that is at work: it stops first.
    shop.words(0, "say Better").await;
    shop.does(DoPlan::Again { thing, step: one, times: 1 }).await;
    shop.until("the third time", |it| it.steps[0].state == State::Done).await;
    assert_eq!((&*shop.step(0).came, shop.step(0).before.len()), ("Better", 2));
}

#[tokio::test]
async fn a_step_that_is_cut_off_goes_on_by_itself_and_is_told_once() {
    let mut shop = Shop::open().await;
    let step = |folder: &str| json!({"words": "wait\nsay Done", "helper": true, "needs": [], "folder": folder});
    shop.written(json!({"steps": [step("a"), step("b"), {"words": "say Last", "helper": true, "needs": [1, 2]}]}))
        .await;
    shop.start().await;
    let first = shop.thread_of(0).await;
    shop.both_began().await;
    shop.host.kill_and_start();
    shop.over().await;
    assert_eq!([0, 1, 2].map(|at| shop.began(at)), [1, 1, 1]);
    let on = "Nova or your program was ended in the middle of this. See what is done already, do nothing a second time";
    assert_eq!(times_told(shop.at(), on), 2, "each of the two is told so, once: {:?}", told(shop.at()));
    assert_eq!(shop.step(0).thing, Some(first), "in the same session");
    shop.w.wait(200).await;
    assert!(shop.w.decisions.iter().all(|it| it.state != Decided::Open), "nobody has to help: {:?}", shop.w.decisions);
    crate::drafts::check_generated_go_on(&mut shop.w, first).await;
}

/// A Stop that was pressed before is for what goes on by itself then.
#[tokio::test]
async fn a_step_that_was_cut_off_is_still_the_same_work() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "wait", "helper": true}]})).await;
    shop.start().await;
    let first = shop.thread_of(0).await;
    shop.w.until("it is at it", |w| w.thing(first).busy() && w.thing(first).task > 0).await;
    let id = tools::short(shop.step(0).id.0);
    let at = shop.at().to_owned();
    shop.w.until("it began", |_| told(&at).contains(&format!("began {id}"))).await;
    let press = shop.w.thing(first).halt(false);
    let began = shop.w.starts.len();
    shop.host.kill();
    // So that its agent waits again.
    std::fs::remove_file(at.join("pretend.log")).unwrap();
    shop.host.start_again();
    shop.w.until("the engine again", |w| w.starts.len() > began).await;
    shop.w.until("it is at it again", |_| told(&at).contains(&format!("began {id}"))).await;
    shop.w.ok(press).await;
    shop.w.until("it stopped", |w| !w.thing(first).busy()).await;
}

#[tokio::test]
async fn a_step_that_is_cut_off_again_and_again_stops_and_says_so() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "wait", "helper": true}, {"words": "say Two"}]})).await;
    shop.start().await;
    let id = tools::short(shop.step(0).id.0);
    for _ in 0..4 {
        let at = shop.at().to_owned();
        shop.w.until("it is at it", |_| told(&at).contains(&format!("began {id}"))).await;
        shop.host.kill();
        // So that its agent does not know that it was at it before, and waits again.
        std::fs::remove_file(at.join("pretend.log")).unwrap();
        shop.host.start_again();
    }
    let stopped = State::Stopped("It was cut off again and again in the middle.".into());
    shop.until("it stops", |it| it.steps[0].state == stopped).await;
    assert_eq!(shop.step(1).state, State::Todo);
    // From its card it goes on after all.
    std::fs::write(shop.at().join("pretend.log"), format!("began {id}\n")).unwrap();
    shop.w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
    let decision = shop.w.decisions.iter().find(|it| it.state == Decided::Open).unwrap().id;
    shop.w.ok(shop.w.press(decision, 0)).await;
    shop.over().await;
}

#[tokio::test]
async fn an_agent_says_itself_that_its_step_stopped() {
    let mut shop = Shop::open().await;
    let stopped = json!({"state": "stopped", "came": "There is no page for the hours."});
    shop.written(json!({"steps": [{"words": format!("tool plan {stopped}\nsay So I stopped"), "helper": true}, {"words": "say Two"}]})).await;
    shop.start().await;
    shop.until("it stopped", |it| it.steps[0].state == State::Stopped("There is no page for the hours.".into())).await;
    let thing = shop.thread_of(0).await;
    // The person goes on with it there. Only its agent knows whether that did the step.
    shop.w.say(thing, "say There is one now").await;
    shop.w.ended(thing, 2).await;
    assert!(matches!(shop.step(0).state, State::Stopped(_)));
    shop.w.say(thing, &format!("tool plan {}", json!({"came": "The hours are there."}))).await;
    shop.over().await;
    assert_eq!(shop.step(0).came, "The hours are there.");
}

#[tokio::test]
async fn what_an_agent_writes_after_the_start_only_stands_beside_it() {
    let mut shop = Shop::open().await;
    shop.written(json!({"title": "One", "steps": [{"words": "wait", "helper": true}, {"words": "say Two"}]})).await;
    shop.start().await;
    shop.until("it works", |it| it.steps[0].state == State::Works).await;
    let (one, two) = (tools::short(shop.step(0).id.0), tools::short(shop.step(1).id.0));
    let home = shop.home;
    // The thread works for its plan, but its agent can be talked to.
    let write = |plan: Value| format!("tool plan {plan}");
    let ends = shop.w.ends(home).len();
    shop.w.say(home, &write(json!({"title": "Other", "steps": [{"words": "say All anew"}]}))).await;
    shop.w.until("refused", |w| w.words(home).iter().any(|it| it.contains("has started"))).await;
    shop.w.say(home, &write(json!({"change": true, "steps": [
        {"step": two, "words": "say Better"}, {"after": one, "words": "say Between"}, {"step": one, "drop": true},
    ]})))
    .await;
    shop.w.until("both turns", |w| w.ends(home).len() == ends + 2).await;
    let words: Vec<_> = shop.plan().steps.iter().map(|step| step.words.clone()).collect();
    assert_eq!(words, ["wait", "say Between", "say Two"]);
    let what: Vec<_> = shop.plan().steps.iter().flat_map(|step| step.wishes.clone()).collect();
    let better = What::Words { words: "say Better".into(), done_when: None };
    assert_eq!(what, [What::Gone, What::New, better.clone()].map(|what| Wish { from: Some(home), what }));
    assert_eq!(shop.plan().title, "One");
    // What it only proposed it can write anew, and it is still no part of the plan.
    let between = tools::short(shop.step(1).id.0);
    let anew = json!({"change": true, "steps": [{"step": between, "words": "say In between", "helper": true}]});
    shop.w.say(home, &write(anew)).await;
    shop.until("written anew", |it| it.steps[1].words == "say In between").await;
    assert!(shop.step(1).proposed() && shop.step(1).by == By::Helper(None), "{:?}", shop.step(1));
    let wish = |at: usize, what, take| DoPlan::Wish { thing: home, step: shop.step(at).id, what, take };
    let (gone, new, better) = (wish(0, What::Gone, false), wish(1, What::New, true), wish(2, better, true));
    for act in [gone, new, better] {
        shop.does(act).await;
    }
    shop.until("taken", |it| it.steps[2].words == "say Better").await;
    assert!(shop.plan().steps.iter().all(|step| step.wishes.is_empty()));
    // A new step waits for a press of its own.
    assert!(!shop.step(1).due);
}

#[tokio::test]
async fn the_persons_own_words_stay_when_the_agent_writes_anew() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "One"}, {"words": "Two"}]})).await;
    let (thing, step, after) = (shop.home, StepId::new(), Some(shop.step(0).id));
    shop.does(DoPlan::Step { thing, step, set: Set::New { words: "Mine".into(), after } }).await;
    shop.until("a new one", |it| it.steps.len() == 3).await;
    shop.words(2, "Two, but slowly").await;
    shop.until("both", |it| it.steps.iter().filter(|step| step.yours).count() == 2).await;
    shop.written(json!({"steps": [{"words": "One and a half"}, {"words": "Three", "needs": [1]}]})).await;
    let words: Vec<_> = shop.plan().steps.iter().map(|step| step.words.as_str()).collect();
    assert_eq!(words, ["One and a half", "Mine", "Two, but slowly", "Three"]);
    assert_eq!(shop.step(3).needs, Some(vec![shop.step(0).id]), "a number is one of what was written");
    let two = tools::short(shop.step(2).id.0);
    shop.written(json!({"steps": [{"step": &two, "words": "Two, fast"}]})).await;
    let step = shop.plan().steps.iter().find(|step| tools::is(step.id.0, &two)).unwrap();
    let what = What::Words { words: "Two, fast".into(), done_when: None };
    assert_eq!((&*step.words, &*step.wishes), ("Two, but slowly", &[Wish { from: Some(shop.home), what }][..]));
    // The same when it changes only this one, and then the newer proposal is the one that stands there.
    shop.written(json!({"change": true, "steps": [{"step": &two, "words": "Two, at night"}]})).await;
    let step = shop.plan().steps.iter().find(|step| tools::is(step.id.0, &two)).unwrap();
    let what = What::Words { words: "Two, at night".into(), done_when: None };
    assert_eq!((&*step.words, &*step.wishes), ("Two, but slowly", &[Wish { from: Some(shop.home), what }][..]));
}

#[tokio::test]
async fn the_agents_own_list_becomes_a_plan() {
    let mut shop = Shop::open().await;
    let home = shop.home;
    shop.w.say(home, "plan Look, Mend it, Test").await;
    shop.w.ended(home, 1).await;
    let list = shop.w.all(home).find(|item| matches!(item.body, Body::Plan(_))).unwrap().id;
    shop.does(DoPlan::Take { thing: home, list }).await;
    shop.until("a plan", |it| it.steps.len() == 3).await;
    assert_eq!(shop.w.no(Act::Plan(DoPlan::Take { thing: home, list })).await, NoCode::Late, "it would be lost");
}

#[tokio::test]
async fn a_thread_that_is_deleted_takes_its_plan_with_it() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "wait", "helper": true}, {"words": "say Two", "helper": true}]})).await;
    shop.start().await;
    let thing = shop.thread_of(0).await;
    shop.w.ok(Act::Delete { id: thing }).await;
    shop.until("it has nobody", |it| it.steps[0].state == State::Stopped("Its session was deleted.".into())).await;
    assert_eq!((shop.step(0).thing, &shop.step(1).state), (None, &State::Todo));
    let home = shop.home;
    shop.w.until("it rests", |w| !w.busy(home)).await;
    shop.w.ok(Act::Delete { id: home }).await;
    shop.w.until("no plan", |w| w.plans.is_empty()).await;
    shop.host.kill_and_start();
    let mut anew = Window::open(shop.at());
    anew.until("all of it", |w| w.nova.is_some()).await;
    anew.wait(200).await;
    assert!(anew.plans.is_empty() && !anew.things.contains_key(&home));
}

#[tokio::test]
async fn what_two_devices_write_at_once_is_both_there() {
    let mut shop = Shop::open().await;
    shop.written(json!({"steps": [{"words": "Ten to four"}]})).await;
    let mut phone = Window::open(shop.at());
    let (thing, step) = (shop.home, shop.step(0).id);
    let set = |words: &str| {
        Act::Plan(DoPlan::Step { thing, step, set: Set::Words { words: words.into(), was: "Ten to four".into() } })
    };
    let (one, two) = tokio::join!(shop.w.act(set("Ten to five")), phone.act(set("Ten to six")));
    assert_eq!((one, two), (Outcome::Ok, Outcome::Ok));
    shop.until("both", |it| it.steps[0].wishes.len() == 1).await;
    let step = shop.step(0);
    let [Wish { from: None, what: What::Words { words, .. } }] = &*step.wishes else { panic!("{step:?}") };
    let mut both = [words.as_str(), step.words.as_str()];
    both.sort();
    assert_eq!(both, ["Ten to five", "Ten to six"]);
}

async fn stop_after_refused_tell(withdraw: bool) {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::{Event, Tell};

    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let (plan, step) = (PlanId::of(thing), StepId::new());
    let change = |set| Act::Plan(DoPlan::Step { thing, step, set });
    w.ok(change(Set::New { words: "Four".into(), after: None })).await;
    w.ok(change(Set::By(By::Helper(None)))).await;
    w.until("a helper step", |w| w.plans.get(&plan).is_some_and(|it| it.steps[0].by == By::Helper(None))).await;
    w.ok(Act::Plan(w.plans[&plan].start())).await;
    w.until("its session", |w| w.plans[&plan].steps[0].thing.is_some()).await;
    let helper = w.plans[&plan].steps[0].thing.unwrap();
    assert_ne!(helper, thing);
    w.look_at(helper).await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    let run = first.parse::<RunId>().unwrap();
    let original = w.all(helper).find(|i| matches!(i.body, Body::Said(_))).unwrap().id;
    w.until("the original turn", |w| w.sent(original) == Some(Sent::Taken)).await;
    assert!(w.all(helper).any(|i| i.id == original && i.run == Some(run)));

    w.ok(change(Set::Words { words: "Five".into(), was: "Four".into() })).await;
    w.ok(Act::Plan(DoPlan::Tell { thing, step })).await;
    let Tell::Steer { key, text, .. } = p.hear().await else { panic!("expected the correction") };
    assert!(text.contains("Five"), "{text}");
    let item = key.parse::<ItemId>().unwrap();
    assert_ne!(item, original);
    // The correction also starts out Waiting, before the driver sees it.
    w.until("the claimed correction", |w| w.sent(item) == Some(Sent::Starting)).await;
    assert!(w.all(helper).any(|i| i.id == item && i.run == Some(run)));
    p.tell(Event::Steered { key, taken: false }).await;
    w.until("the refused correction", |w| w.sent(item) == Some(Sent::Waiting)).await;
    if withdraw {
        w.ok(Act::TakeBack { item }).await;
        w.until("only the correction was withdrawn", |w| w.sent(item) == Some(Sent::TakenBack)).await;
    }

    // Read past the plan updates from TakeBack before checking which step still works.
    p.words("progress", "Still working").await;
    w.until("progress from the original turn", |w| w.words(helper).contains(&"Still working")).await;
    assert_eq!(w.sent(original), Some(Sent::Taken));
    assert!(w.ends(helper).is_empty());
    let current = w.plans[&plan].step(step).unwrap();
    assert_eq!((current.thing, &current.state), (Some(helper), &State::Works));
    assert!(current.before.is_empty());

    w.ok(Act::Plan(DoPlan::Stop { thing, step: None, seen: None })).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(first, Why::Stopped).await;
    w.ended(helper, 1).await;
    assert_eq!(w.ends(helper), [Why::Stopped]);
    assert_eq!(w.sent(item), Some(Sent::TakenBack));
    let stopped = State::Stopped("You stopped it.".into());
    w.until("the plan saw the stop", |w| w.plans[&plan].steps[0].state == stopped).await;
}

#[tokio::test]
async fn plan_stop_withdraws_a_refused_correction_and_stops_the_helper() {
    stop_after_refused_tell(false).await;
}

#[tokio::test]
async fn taking_back_a_refused_correction_keeps_the_helper_under_plan_stop() {
    stop_after_refused_tell(true).await;
}

/// The agent woke by itself just as the step was handed to it.
#[tokio::test]
async fn stop_reaches_a_step_that_waits_behind_a_turn_of_its_agents_own() {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::{Event, Tell};

    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let (plan, step) = (PlanId::of(thing), StepId::new());
    let change = |set| Act::Plan(DoPlan::Step { thing, step, set });
    w.ok(change(Set::New { words: "Check the order".into(), after: None })).await;
    w.ok(change(Set::By(By::Here))).await;
    w.ok(Act::Plan(w.plans[&plan].start())).await;
    let mut p = programs.next().await;
    let Tell::Say { key, .. } = p.hear().await else { panic!("expected the step") };
    p.tell(Event::Began(None)).await;
    p.words("w", "The build is through").await;
    w.until("the agent's own turn", |w| w.words(thing) == ["The build is through"]).await;

    w.ok(Act::Plan(DoPlan::Stop { thing, step: Some(step), seen: None })).await;
    p.words("w", ".").await;
    w.until("its own turn goes on", |w| w.words(thing) == ["The build is through."]).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    assert_eq!(p.hear().await, Tell::Stop);
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Stopped).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Stopped]);
    let stopped = State::Stopped("You stopped it.".into());
    w.until("the plan saw the stop", |w| w.plans[&plan].steps[0].state == stopped).await;
}

async fn stop_step_during_resend(by: By) {
    use desk::puppet::{Puppet, pick_of};
    use nova_agents::Event;
    use std::{sync::atomic::Ordering::SeqCst, time::Duration};

    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let (_host, pause) = crate::swarm::gated(folder.path(), agent.clone());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let (plan, step) = (PlanId::of(thing), StepId::new());
    let change = |set| Act::Plan(DoPlan::Step { thing, step, set });
    w.ok(change(Set::New { words: "Check the order".into(), after: None })).await;
    w.ok(change(Set::By(by.clone()))).await;
    w.ok(Act::Plan(DoPlan::Rules { thing, at_once: 1, together: false })).await;
    agent.broken.store(true, SeqCst);
    w.ok(Act::Plan(w.plans[&plan].start())).await;
    w.until("the failed start", |w| matches!(w.plans[&plan].steps[0].state, State::Stopped(_))).await;
    let worker = w.plans[&plan].steps[0].thing.unwrap();
    assert_eq!(worker == thing, by == By::Here);
    if worker != thing {
        w.look_at(worker).await;
    }
    let item = w.all(worker).find(|i| matches!(i.body, Body::Said(_))).unwrap().id;
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    let ends = w.ends(worker);
    assert!(matches!(ends.as_slice(), [Why::Failed(_)]), "{ends:?}");

    agent.broken.store(false, SeqCst);
    let go = pause();
    w.ok(Act::SendAgain { item }).await;
    let mut retry = programs.next().await;
    w.until("the retry holds the place", |w| w.plans[&plan].steps[0].state == State::Works).await;
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    assert!(w.plans[&plan].holds(0).is_some() && !w.thing(worker).waits);
    w.ok(Act::Stop { thing: worker }).await;
    go.send(()).unwrap();
    // The home thread keeps an idle program. Retire it too, draining every Tell before asking for Again.
    retry.tell(Event::Gone(Why::Done)).await;
    retry.gone().await;

    // Read the settled plan even if Stop produced no new plan row.
    let mut w = Window::open(folder.path());
    w.look_at(worker).await;
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    assert_eq!(w.ends(worker), ends);
    let stopped = &w.plans[&plan].steps[0];
    assert!(matches!(stopped.state, State::Stopped(_)), "{stopped:?}");
    assert_eq!(stopped.then, None);
    assert_eq!(w.plans[&plan].holds(0), None);
    assert!(!w.busy(thing) && !w.busy(worker) && programs.none());

    w.ok(Act::Plan(DoPlan::Again { thing, step, times: 0 })).await;
    let mut again = programs.next().await;
    again.answer("Checked").await;
    w.until("Again finished", |w| w.plans[&plan].over()).await;
    let done = &w.plans[&plan].steps[0];
    assert_eq!((&done.state, done.came.as_str(), done.before.len()), (&State::Done, "Checked", 1));
    assert_eq!(done.before[0].thing, Some(worker));
    assert_eq!(w.sent(item), Some(Sent::NotSent));
}

#[tokio::test]
async fn stopping_a_resend_here_releases_the_plan_place() {
    stop_step_during_resend(By::Here).await;
}

#[tokio::test]
async fn stopping_a_resend_on_the_helper_releases_the_plan_place() {
    stop_step_during_resend(By::Helper(None)).await;
}

/// "Getting rid of the plan is super hard": one press stops what works on it and takes it away, and Undo brings it back.
#[tokio::test]
async fn a_plan_that_is_removed_stops_and_stays_away_until_that_is_taken_back() {
    let mut shop = Shop::open().await;
    let thing = shop.home;
    let steps = json!([{"words": "say One\nwait", "helper": true}, {"words": "say Two", "helper": true}]);
    shop.written(json!({"title": "Sundays", "steps": steps})).await;
    shop.start().await;
    let helper = shop.thread_of(0).await;
    shop.w.until("it works", |w| w.words(helper).contains(&"One")).await;
    shop.does(DoPlan::Remove { thing }).await;
    shop.until("it stops", |it| it.blank() && !it.at_work()).await;
    assert!(shop.plan().steps.iter().all(|it| !it.due) && shop.step(1).thing.is_none(), "{:?}", shop.plan().steps);
    // Its agent knows of none.
    shop.written(json!({})).await;
    assert!(shop.w.words(thing).iter().any(|it| it.contains("no plan yet")), "{:?}", shop.w.words(thing));
    shop.does(DoPlan::Keep { thing }).await;
    shop.until("it is there again", |it| !it.blank() && it.title == "Sundays" && it.steps.len() == 2).await;
    // The next one has nothing of it, and then there is nothing to bring back.
    shop.does(DoPlan::Remove { thing }).await;
    shop.until("it is gone", Plan::blank).await;
    shop.written(json!({"title": "Mondays", "steps": [{"words": "say Three"}]})).await;
    assert_eq!((shop.plan().title.as_str(), shop.plan().steps.len()), ("Mondays", 1));
    assert!(!shop.plan().begun(), "it waits for the person");
    assert_eq!(shop.w.no(Act::Plan(DoPlan::Keep { thing })).await, NoCode::Late);
}

/// "I couldn't delete it: Nova won't let me clear a plan that has already started." Its agent takes it away in the middle of
/// a step of its own, goes on with its turn, and can write the next one.
#[tokio::test]
async fn an_agent_takes_a_plan_away_that_has_begun_and_its_turn_goes_on() {
    let mut shop = Shop::open().await;
    let thing = shop.home;
    shop.w.say(thing, "tool plan {\"state\": \"removed\"}").await;
    shop.w.ended(thing, 1).await;
    assert_eq!(shop.w.words(thing), ["This session has no plan."]);
    // Each in a folder of its own, else the one waits for the other.
    let here = "tool plan {\"state\": \"removed\"}\nsay And I go on";
    let steps = json!([{"words": "say One\nwait", "helper": true, "needs": [], "folder": "hours"}, {"words": here, "needs": [], "folder": "page"}, {"words": "say Three"}]);
    shop.written(json!({"title": "Sundays", "steps": steps})).await;
    let ends = shop.w.ends(thing).len();
    shop.start().await;
    let helper = shop.thread_of(0).await;
    shop.until("it is gone, and nothing works on it", |it| it.gone && !it.at_work()).await;
    // It was stopped in its work, or its words were taken back before it had begun: both begin in the same moment.
    let back = |w: &Window| w.all(helper).any(|it| matches!(&it.body, Body::Said(it) if it.sent == Sent::TakenBack));
    shop.w.until("the helper rests", |w| !w.busy(helper) && (back(w) || !w.ends(helper).is_empty())).await;
    assert_eq!(shop.w.ends(helper), if back(&shop.w) { vec![] } else { vec![Why::Stopped] });
    shop.w.ended(thing, ends + 1).await;
    assert_eq!(shop.w.ends(thing).last(), Some(&Why::Done), "its own turn was not cut off");
    assert_eq!(shop.w.words(thing).last(), Some(&"And I go on"));
    let did = |w: &Window| {
        let all = w.all(thing).filter_map(|it| if let Body::Did(did) = &it.body { Some(did.clone()) } else { None });
        all.last().unwrap()
    };
    assert_eq!((did(&shop.w).what, &*did(&shop.w).name), (tools::What::Removed, "the plan Sundays"));
    // The person has it back with one press, and it waits for them.
    shop.does(DoPlan::Keep { thing }).await;
    shop.until("it is there again", |it| !it.blank() && it.steps.len() == 3).await;
    assert!(!shop.plan().at_work());
    shop.w.say(thing, "tool plan {\"state\": \"removed\"}").await;
    shop.w.ended(thing, ends + 2).await;
    shop.written(json!({"title": "Mondays", "steps": [{"words": "say Four"}]})).await;
    assert_eq!((shop.plan().title.as_str(), shop.plan().steps.len(), shop.plan().begun()), ("Mondays", 1, false));
}

/// It is kept with the session, for every window and after a restart, and the plan stays as it was.
#[tokio::test]
async fn an_offer_that_was_put_away_stays_so_for_every_window_until_it_is_written_anew() {
    let mut shop = Shop::open().await;
    shop.written(side_by_side()).await;
    let (home, before) = (shop.home, shop.plan().clone());
    let put = |version, away| DoPlan::PutOff { thing: home, version, away };
    shop.does(put(before.version(), true)).await;
    let mut other = Window::open(shop.at());
    other.until("the other window has it", |w| w.things.get(&home).is_some_and(|it| before.is_put_off(it))).await;
    assert_eq!(shop.plan(), &before, "its number stays, by which a window of 0.0.10 knows it");

    // A press about another version comes too late, and Undo takes back only its own.
    shop.does(put(uuid::Uuid::new_v4(), true)).await;
    shop.does(put(uuid::Uuid::new_v4(), false)).await;
    assert!(before.is_put_off(shop.w.thing(home)));
    shop.does(put(before.version(), false)).await;
    shop.w.until("it is offered again", |w| w.thing(home).plan_off.is_none()).await;

    shop.does(put(before.version(), true)).await;
    shop.words(0, "say Ten to six").await;
    assert!(!shop.plan().is_put_off(shop.w.thing(home)), "it is another one now");
    let now = shop.plan().version();
    shop.does(put(now, true)).await;
    shop.start().await;
    shop.over().await;
    assert_eq!(shop.plan().starts, 1);
    assert!(!shop.plan().is_put_off(shop.w.thing(home)), "Start wins");
    // Whoever pressed Dismiss at the same moment changes nothing any more.
    shop.does(put(now, true)).await;
    assert!(!shop.plan().is_put_off(shop.w.thing(home)));
}
