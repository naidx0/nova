//! The helpers that one session started for one message: which they are, and what one press does with all of them.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{plans::DoPlan, routines::DoRoutine, *};
use serde_json::json;
use std::path::Path;

fn start(name: &str, words: &str) -> String {
    format!("tool start {}", json!({"name": name, "words": words}))
}

struct Shop {
    host: Engine,
    w: Window,
    boss: ThingId,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

impl Shop {
    async fn open() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        let boss = w.thread().await;
        Self { host, w, boss, folder }
    }

    fn at(&self) -> &Path {
        self.folder.path()
    }

    async fn helper(&mut self, name: &str) -> ThingId {
        called(&mut self.w, name).await
    }

    async fn rests(&mut self, name: &str) -> ThingId {
        let id = self.helper(name).await;
        self.w.until("it rests", |w| !w.thing(id).busy()).await;
        id
    }

    fn batch(&self, helper: ThingId) -> &Batch {
        &self.w.batches[&self.w.thing(helper).batch.expect("it is in no batch")]
    }

    async fn again(&mut self) {
        let starts = self.w.starts.len();
        self.host.kill_and_start();
        self.w.until("the engine again", |w| w.starts.len() > starts).await;
        let _ = self.w.act(Act::Stop { thing: ThingId::new() }).await;
    }
}

async fn called(w: &mut Window, name: &str) -> ThingId {
    let is = |it: &&Thing| it.name == name && it.is_thread();
    w.until(name, |w| w.things.values().any(|it| is(&it))).await;
    w.things.values().find(is).unwrap().id
}

/// The message with its first line and its place, once for all of them. The next message is another batch, and one that is
/// spoken to again stays where it was.
#[tokio::test]
async fn helpers_started_for_one_message_are_one_batch_and_those_of_the_next_another() {
    let mut p = Shop::open().await;
    let words = [start("One", "say 1"), start("Two", "say 2"), "say Both are at it".into()].join("\n");
    p.w.say(p.boss, &words).await;
    let (one, two) = (p.rests("One").await, p.rests("Two").await);
    p.w.until("the boss rests", |w| !w.thing(p.boss).busy()).await;
    p.w.say(p.boss, &start("Three", "say 3")).await;
    let three = p.rests("Three").await;

    let first = p.batch(one).clone();
    let said = p.w.all(p.boss).find(|it| matches!(&it.body, Body::Said(said) if said.text == words)).unwrap();
    let line = words.lines().next().unwrap().to_owned();
    assert_eq!(first.by, Some(StartedBy::Said { item: said.id, n: said.n, line }));
    assert_eq!((first.of, first.made, &first.away[..]), (p.boss, p.w.thing(one).made, &[][..]));
    assert_eq!(p.batch(two).id, first.id);
    assert_ne!(p.batch(three).id, first.id);
    assert_eq!(p.w.batches.len(), 2);

    p.w.say(p.boss, &format!("tool say {}", json!({"to": "One", "words": "say 1 again"}))).await;
    p.w.until("it did it again", |w| w.thing(one).line == "1 again").await;
    assert_eq!(p.batch(one).id, first.id, "it stays in its batch");
    p.again().await;
    p.w.until("all of it again", |w| w.batches.len() == 2 && w.things.contains_key(&three)).await;
    assert_eq!(p.batch(one), &first, "and nothing of it is lost with the engine");
}

/// Written while it worked, and read when that was over.
#[tokio::test]
async fn a_message_that_still_waits_started_nobody() {
    let mut p = Shop::open().await;
    p.w.say(p.boss, &format!("hold\n{}", start("One", "say 1"))).await;
    let next = Act::Say {
        thing: p.boss,
        item: ItemId::new(),
        text: start("Two", "say 2"),
        files: vec![],
        pick: None,
        how: How::Next,
        chosen: vec![],
    };
    p.w.ok(next).await;
    std::fs::write(p.at().join("go"), "").unwrap();
    let (one, two) = (p.rests("One").await, p.rests("Two").await);
    let line = |it: &Batch| if let Some(StartedBy::Said { line, .. }) = &it.by { line.clone() } else { String::new() };
    assert_eq!(line(p.batch(one)), "hold");
    assert!(line(p.batch(two)).starts_with("tool start"));
}

/// Within its program as beside it. What a helper starts is of the batch of that helper, and says nothing of its own.
#[tokio::test]
async fn a_helper_within_a_program_is_in_the_batch_and_one_of_a_helper_names_none() {
    let mut p = Shop::open().await;
    let inside = "help h asks Explore | Check | Count again\nhelp h say Two\nhelp h done Two";
    p.w.say(p.boss, &format!("{}\n{inside}", start("One", &start("Below", "say 1")))).await;
    let (one, below, check) = (p.rests("One").await, p.rests("Below").await, p.rests("Check").await);
    assert!(p.w.thing(check).inside);
    assert_eq!(p.batch(one).id, p.batch(check).id);
    assert_eq!((p.w.thing(below).from, p.w.thing(below).batch), (Some(one), None));
    assert_eq!(p.w.batches.len(), 1);
}

/// A session that an agent began, a plan and a routine: nobody said a word there, so the batch has the name of what did.
#[tokio::test]
async fn without_a_message_of_a_person_a_batch_has_the_name_of_what_started_it() {
    let mut p = Shop::open().await;
    let named = |it: &Batch| if let Some(StartedBy::Named(name)) = &it.by { name.clone() } else { format!("{it:?}") };
    p.w.ok(Act::Rename { id: p.boss, name: "Orders".into() }).await;
    let alone = json!({"name": "Alone", "words": start("Of alone", "say 1"), "alone": true});
    p.w.say(p.boss, &format!("tool start {alone}")).await;
    let it = p.rests("Of alone").await;
    assert_eq!(named(p.batch(it)), "Orders");

    let steps = json!([{"words": "say Of the plan", "helper": true, "needs": []}]);
    let plan = json!({"title": "Open on Sundays", "why": "People ask.", "steps": steps});
    p.w.say(p.boss, &format!("tool plan {plan}")).await;
    let id = PlanId::of(p.boss);
    p.w.until("the plan", |w| w.plans.contains_key(&id)).await;
    p.w.until("the boss rests", |w| !w.thing(p.boss).busy()).await;
    let begins: DoPlan = p.w.plans[&id].start();
    p.w.ok(Act::Plan(begins)).await;
    p.w.until("its step", |w| w.plans[&id].steps[0].thing.is_some()).await;
    let step = p.w.plans[&id].steps[0].thing.unwrap();
    p.w.until("its row", |w| w.things.contains_key(&step)).await;
    assert_eq!(named(p.batch(step)), "Open on Sundays");

    let routine = RoutineId::new();
    let text = format!("Every day at 8 {}", start("Of a run", "say 2"));
    p.w.ok(Act::Routine(DoRoutine::Put { id: routine, text, project: None, name: Some("Morning".into()) })).await;
    p.w.ok(Act::Routine(DoRoutine::Now { id: routine })).await;
    let it = p.rests("Of a run").await;
    assert_eq!(named(p.batch(it)), "Morning");
}

/// Nothing of it stays behind.
#[tokio::test]
async fn a_batch_goes_with_its_session() {
    let mut p = Shop::open().await;
    p.w.say(p.boss, &start("One", "say 1")).await;
    let one = p.rests("One").await;
    assert_eq!(p.batch(one).of, p.boss);
    p.w.until("the boss rests", |w| !w.thing(p.boss).busy()).await;
    p.w.ok(Act::Delete { id: p.boss }).await;
    p.w.until("its batch is gone too", |w| w.batches.is_empty()).await;
}
