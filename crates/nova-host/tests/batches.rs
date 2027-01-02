//! The helpers that one session started for one message: which they are, and what one press does with all of them.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{plans::DoPlan, routines::DoRoutine, *};
use nova_store::{Keep, Store};
use serde_json::json;
use std::{path::Path, time::Instant};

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
        by_hand: vec![],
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

fn press(batch: BatchId, things: &[ThingId], does: DoBatch) -> Act {
    Act::Batch { batch, things: things.to_vec(), does, at: None, tasks: vec![], with: vec![] }
}

fn stopped(w: &Window, id: ThingId) -> bool {
    let it = w.thing(id);
    !it.busy() && it.line == STOPPED
}

/// Those that were in sight, and nobody else: not the one that began in that moment, and none of another batch. One that is
/// done by then holds nothing up.
#[tokio::test]
async fn one_stop_ends_exactly_those_it_was_pressed_for() {
    let mut p = Shop::open().await;
    let waits = start("Above", &format!("{}\nwait", start("Below", "wait")));
    p.w.say(p.boss, &[start("Done", "say 1"), waits, start("Late", "wait")].join("\n")).await;
    let (done, late) = (p.rests("Done").await, p.helper("Late").await);
    let (above, below) = (p.helper("Above").await, p.helper("Below").await);
    p.w.until("its turn is over", |w| w.thing(p.boss).line.starts_with("Waiting for")).await;
    p.w.say(p.boss, &start("Other", "wait")).await;
    let other = p.helper("Other").await;
    p.w.until("all are at it", |w| [above, below, late, other].iter().all(|id| w.thing(*id).busy())).await;
    let batch = p.batch(done).id;

    p.w.ok(press(batch, &[done, above, below, other], DoBatch::Stop)).await;
    p.w.until("both ended", |w| stopped(w, above) && stopped(w, below)).await;
    assert_eq!(p.w.thing(done).line, "1");
    assert!(p.w.thing(late).busy() && p.w.thing(other).busy());
    assert_eq!(p.w.no(press(batch, &[done, above], DoBatch::Stop)).await, NoCode::Late, "nothing runs of them");
    assert_eq!(p.w.no(press(BatchId::new(), &[late], DoBatch::Stop)).await, NoCode::Missing);
    // What was pressed is so after a kill in the next moment, and the others were cut off and not stopped.
    p.w.ok(press(batch, &[late], DoBatch::Stop)).await;
    p.again().await;
    p.w.until("it is stopped", |w| w.things.contains_key(&late) && !w.thing(late).busy()).await;
    assert!(!p.at().join("go").exists() && p.w.thing(late).mark != Mark::Fresh);
}

/// The press was long on its way. One of them ended meanwhile, and the person gave it something else.
#[tokio::test]
async fn one_stop_for_several_leaves_what_began_since_and_says_so() {
    let mut p = Shop::open().await;
    p.w.say(p.boss, &[start("One", "say 1"), start("Two", "wait")].join("\n")).await;
    let (one, two) = (p.rests("One").await, p.helper("Two").await);
    p.w.until("it is at it", |w| w.thing(two).busy()).await;
    let batch = p.batch(one).id;
    let tasks = [one, two].map(|id| p.w.thing(id).task).to_vec();
    p.w.say(one, "wait").await;
    p.w.until("at something else", |w| w.thing(one).busy()).await;
    let press = |things: &[ThingId], tasks: &[u32]| {
        let (things, tasks) = (things.to_vec(), tasks.to_vec());
        Act::Batch { batch, things, does: DoBatch::Stop, tasks, with: vec![], at: None }
    };
    p.w.look_at(p.boss).await;
    p.w.ok(press(&[one, two], &tasks)).await;
    p.w.until("the other one ended", |w| stopped(w, two)).await;
    assert!(p.w.thing(one).busy(), "it goes on");
    let says = "One had stopped. What runs there now continues.";
    p.w.until("the person reads it", |w| w.notes(p.boss).contains(&says)).await;
    let only = p.w.act(press(&[one], &tasks[..1])).await;
    let Outcome::No(no) = only else { panic!("{only:?}") };
    assert_eq!((no.code, &*no.words), (NoCode::Late, HAD_ENDED_GOES_ON));
    // What stands there now, and a window that says no numbers.
    p.w.ok(press(&[one], &[p.w.thing(one).task])).await;
    p.w.until("it ended", |w| stopped(w, one)).await;
}

/// Within an agent's program that is the call, and the turn goes on.
#[tokio::test]
async fn a_helper_within_a_program_is_stopped_and_put_away_with_the_others() {
    let mut p = Shop::open().await;
    let inside = "help h asks Explore | Check | Count again\nhelp h behind\nhelp h say Two";
    p.w.say(p.boss, &format!("{}\n{inside}\nsay Both are at it", start("One", "wait"))).await;
    let (one, check) = (p.helper("One").await, p.helper("Check").await);
    p.w.until("both are at it", |w| w.thing(one).busy() && w.thing(check).busy()).await;
    let batch = p.batch(one).id;
    assert_eq!(p.batch(check).id, batch);
    p.w.ok(press(batch, &[one, check], DoBatch::Stop)).await;
    p.w.until("both ended", |w| stopped(w, one) && !w.thing(check).busy()).await;
    p.w.ok(press(batch, &[one, check], DoBatch::PutAway)).await;
    p.w.until("they are away", |w| w.batches[&batch].away.len() == 2).await;
    assert!(p.w.thing(one).settled);
}

/// One press brings back those that one press took. One that was away before stays away.
#[tokio::test]
async fn what_one_press_puts_away_one_press_brings_back() {
    let mut p = Shop::open().await;
    p.w.say(p.boss, &["One", "Two", "Three", "Late"].map(|it| start(it, &format!("say {it}"))).join("\n")).await;
    let mut all = vec![];
    for name in ["One", "Two", "Three", "Late"] {
        all.push(p.rests(name).await);
    }
    let [one, two, three, late] = all[..] else { panic!() };
    let batch = p.batch(one).id;
    p.w.ok(Act::Settle { id: one, settled: true, at: None }).await;
    let at = p.w.thing(three).touched + 5;
    p.w.ok(Act::Batch {
        batch,
        things: vec![one, two, three],
        does: DoBatch::PutAway,
        at: Some(at),
        tasks: vec![],
        with: vec![],
    })
    .await;
    let is = |w: &Window, away: &[ThingId]| all.iter().all(|id| w.thing(*id).settled == away.contains(id));
    p.w.until("they are away", |w| is(w, &[one, two, three])).await;
    let its = p.batch(one);
    assert_eq!((&its.away[..], &its.settled[..]), (&[one, two, three][..], &[one][..]));
    assert_eq!(p.w.thing(two).settled_at, Some(at));
    p.again().await;
    p.w.until("the same after a kill", |w| w.things.contains_key(&late) && is(w, &[one, two, three])).await;

    // One of them was spoken to meanwhile. It is back already, and that is no fault.
    p.w.ok(say(two, "say again").1).await;
    p.w.until("it is back", |w| !w.thing(two).settled && !w.thing(two).busy()).await;
    p.w.ok(press(batch, &[], DoBatch::BringBack)).await;
    p.w.until("the others too", |w| is(w, &[one])).await;
    assert!(p.batch(one).away.is_empty());
}

/// A file from before batches has the talk, and in it which helper was started in which turn. Where that stands the batch is
/// the same as if it had been written then. Where it does not, nobody makes up a message.
#[tokio::test]
async fn helpers_from_before_are_put_into_their_batches_once_from_what_stands_in_the_talk() {
    let mut p = Shop::open().await;
    let inside = "help h asks Explore | Check | Count again\nhelp h done Two";
    p.w.say(p.boss, &format!("{}\n{}\n{inside}", start("One", "say 1"), start("Two", "wait"))).await;
    let (one, two, check) = (p.rests("One").await, p.helper("Two").await, p.rests("Check").await);
    p.w.until("its turn is over", |w| w.thing(p.boss).line.starts_with("Waiting for")).await;
    // Written while nobody was started, and between two that were.
    p.w.say(p.boss, "say Nothing to do").await;
    p.w.until("it said so", |w| w.words(p.boss).contains(&"Nothing to do")).await;
    p.w.say(p.boss, &start("Three", "say 3")).await;
    let three = p.rests("Three").await;
    let all = [one, two, check, three];
    let before = all.map(|id| p.batch(id).clone());
    assert_eq!(before.iter().map(|it| it.id).collect::<std::collections::BTreeSet<_>>().len(), 2);

    p.host.kill();
    let db = rusqlite::Connection::open(p.at().join("nova.db")).unwrap();
    let old = "UPDATE rows SET json = json_remove(json, '$.thing.batch') WHERE json LIKE '{\"thing\"%'";
    assert!(db.execute(old, []).unwrap() >= 4);
    db.execute("DELETE FROM rows WHERE json LIKE '{\"batch\"%'", []).unwrap();
    db.execute("DELETE FROM kept WHERE kind = 'at-message'", []).unwrap();
    // Of this one the talk says nothing any more.
    let line = "DELETE FROM items WHERE json LIKE '%\"what\":\"helper\"%' AND json LIKE '%' || ? || '%'";
    assert_eq!(db.execute(line, [two.to_string()]).unwrap(), 1);
    drop(db);
    let mut w = Window::open(p.at());
    p.host.start_again();
    w.until("all have one", |w| {
        all.iter().all(|id| w.things.get(id).is_some_and(|it| it.batch.is_some_and(|it| w.batches.contains_key(&it))))
    })
    .await;
    let after = all.map(|id| w.batches[&w.thing(id).batch.unwrap()].clone());
    let what = |it: &Batch| (it.id, it.of, it.by.clone(), it.made);
    for at in [0, 2, 3] {
        assert_eq!(what(&after[at]), what(&before[at]));
    }
    assert_eq!((after[1].of, &after[1].by), (p.boss, &None));

    let rows = |w: &Window| all.map(|id| (w.thing(id).rev, w.thing(id).batch));
    let was = rows(&w);
    drop(w);
    p.host.kill_and_start();
    let mut w = Window::open(p.at());
    w.until("all of it again", |w| all.iter().all(|id| w.things.contains_key(id))).await;
    called(&mut w, "Three").await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(rows(&w)[3], was[3], "it is done once");
}

/// One session with so many helpers in one batch, all of them done. `before`: as they lie there from before batches.
fn fill(folder: &Path, count: usize, before: bool) -> (ThingId, BatchId, Vec<ThingId>) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let (workspace, boss) = (WorkspaceId::new(), ThingId::new());
    let item = ItemId::new();
    let batch = BatchId::of(boss, item.0);
    let by = Some(StartedBy::Said { item, n: 1, line: "Look at every part".into() });
    let kind = || Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
    let all: Vec<_> = (0..count).map(|_| ThingId::new()).collect();
    store
        .write(Keep::Soon, |w| {
            w.put_workspace(Workspace::new(workspace, "Work".into(), None, 1))?;
            w.put_thing(Thing::new(boss, workspace, kind(), "Boss".into(), 1))?;
            if !before {
                w.put_batch(Batch { id: batch, rev: 0, of: boss, by, made: 1, away: vec![], settled: vec![] })?;
            }
            let run = Some(RunId(uuid::Uuid::now_v7()));
            let (text, sent) = ("Look at every part".into(), Sent::Taken);
            let (files, answers, chosen) = (vec![], vec![], vec![]);
            let said = Said { by: Who::Me, text, files, pick: None, sent, answers, left_out: false, chosen };
            w.add(boss, item, run, Body::Said(said))?;
            for (n, id) in all.iter().enumerate() {
                let new = Thing::new(*id, workspace, kind(), format!("Part {n}"), 1);
                w.put_thing(Thing { from: Some(boss), batch: (!before).then_some(batch), ..new })?;
                let did = json!({"did": {"what": "helper", "thing": id, "name": format!("Part {n}"), "no": null}});
                w.add(boss, ItemId::new(), run, serde_json::from_value(did).unwrap())?;
            }
            Ok(())
        })
        .unwrap();
    (boss, batch, all)
}

/// A window hears of each helper once when it opens. After that one change costs the same with 3 and with 500, and a press
/// says each of them once.
#[tokio::test]
async fn only_what_is_new_goes_over_the_line_with_three_and_with_five_hundred_helpers() {
    let mut one_change = vec![];
    for count in [3, 50, 500] {
        let folder = tempfile::tempdir().unwrap();
        let (_, batch, all) = fill(folder.path(), count, false);
        let _engine = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        w.received = Some(0);
        let start = Instant::now();
        w.until("all of them", |w| all.iter().all(|id| w.things.contains_key(id))).await;
        let (opens, took) = (w.received.replace(0).unwrap(), start.elapsed());
        // What the start itself still says is not of this.
        w.act(Act::Stop { thing: ThingId::new() }).await;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        w.act(Act::Stop { thing: ThingId::new() }).await;

        let mut costs = |w: &mut Window| (w.received.replace(0).unwrap(), std::mem::take(&mut w.came));
        costs(&mut w);
        assert_eq!(w.act(Act::Rename { id: all[0], name: "Another name".into() }).await, Outcome::Ok);
        w.until("its name", |w| w.thing(all[0]).name == "Another name").await;
        let change = costs(&mut w);
        let put =
            Act::Batch { batch, things: all.clone(), does: DoBatch::PutAway, at: None, tasks: vec![], with: vec![] };
        assert_eq!(w.act(put).await, Outcome::Ok);
        w.until("all away", |w| all.iter().all(|id| w.thing(*id).settled)).await;
        let away = costs(&mut w);
        let back =
            Act::Batch { batch, things: vec![], does: DoBatch::BringBack, at: None, tasks: vec![], with: vec![] };
        assert_eq!(w.act(back).await, Outcome::Ok);
        w.until("all back", |w| all.iter().all(|id| !w.thing(*id).settled)).await;
        let back = costs(&mut w);
        println!("| {count} | opens {opens} in {took:?} | one change {change:?} | away {away:?} | back {back:?} |");
        assert!(opens < 12_000 + count * 700, "{count}: {opens}");
        for (bytes, _) in [away, back] {
            assert!(bytes < 3_000 + count * 700, "{count}: {bytes}");
        }
        one_change.push(change.0);
    }
    assert!(one_change[2] < one_change[0] + 300, "{one_change:?}");
}

/// An agent that starts some, waits for them and starts more for the same message has one batch. A message that comes while
/// that one is still at work begins another, and each counts only its own.
#[tokio::test]
async fn several_rounds_for_one_message_are_one_batch_and_a_message_in_between_is_another() {
    let mut p = Shop::open().await;
    // What a helper brings back wakes the session, and it starts the next one then.
    let more = format!("tool say {}", json!({"to": p.boss, "words": start("Three", "wait")}));
    p.w.say(p.boss, &[start("One", "say 1"), start("Two", &more)].join("\n")).await;
    let (one, two, three) = (p.rests("One").await, p.rests("Two").await, p.helper("Three").await);
    let first = p.batch(one).id;
    assert_eq!([two, three].map(|id| p.batch(id).id), [first; 2]);
    p.w.until("its turn is over", |w| w.thing(p.boss).line.starts_with("Waiting for")).await;
    p.w.say(p.boss, &start("Four", "say 4")).await;
    let four = p.rests("Four").await;
    let second = p.batch(four).id;
    assert_ne!(second, first);
    assert!(p.w.thing(three).busy(), "the first one still works");
    let of = |batch| p.w.things.values().filter(|it| it.batch == Some(batch)).count();
    assert_eq!((of(first), of(second)), (3, 1));
}

/// Those of before share a row, and the page shows them in parts. Each part comes back by itself.
#[tokio::test]
async fn only_those_of_the_press_come_back() {
    let folder = tempfile::tempdir().unwrap();
    let (_, batch, all) = fill(folder.path(), 3, false);
    let _engine = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.until("all of them", |w| all.iter().all(|id| w.things.contains_key(id))).await;
    let act = |things: &[ThingId], does| Act::Batch {
        batch,
        things: things.to_vec(),
        does,
        at: None,
        tasks: vec![],
        with: vec![],
    };
    w.ok(act(&all, DoBatch::PutAway)).await;
    w.ok(act(&all[..1], DoBatch::BringBack)).await;
    w.until("one is back", |w| !w.thing(all[0]).settled && w.batches[&batch].away.len() == 2).await;
    assert!(all[1..].iter().all(|id| w.thing(*id).settled));
    w.ok(act(&[], DoBatch::BringBack)).await;
    w.until("and the others", |w| all.iter().all(|id| !w.thing(*id).settled)).await;
}

/// Five hundred of before the update, once behind the start and in parts: the window has its list as soon as with a file that
/// has them all in their batches.
#[tokio::test]
async fn five_hundred_helpers_from_before_do_not_hold_up_the_start() {
    let mut lists = vec![];
    for before in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (_, batch, all) = fill(folder.path(), 500, before);
        let start = Instant::now();
        let _engine = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        w.until("the list", |w| all.iter().all(|id| w.things.contains_key(id))).await;
        lists.push(start.elapsed());
        w.until("all in it", |w| all.iter().all(|id| w.thing(*id).batch == Some(batch))).await;
        println!(
            "| from before: {before} | list {:?} | all in their batch {:?} |",
            lists.last().unwrap(),
            start.elapsed()
        );
        assert_eq!((w.batches.len(), &w.batches[&batch].by.is_some()), (1, &true));
    }
    assert!(lists[1] < lists[0] * 3 + std::time::Duration::from_secs(1), "{lists:?}");
}

/// The engine is killed at some moment of a press. In its file either every one of them is put away, or nobody.
#[tokio::test]
async fn a_kill_in_the_middle_of_a_press_leaves_all_of_it_or_nothing() {
    let (mut none, mut whole) = (0, 0);
    for wait in 0..24 {
        let folder = tempfile::tempdir().unwrap();
        let (_, batch, all) = fill(folder.path(), 100, false);
        let mut engine = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        w.until("all of them", |w| all.iter().all(|id| w.things.contains_key(id))).await;
        let act =
            Act::Batch { batch, things: all.clone(), does: DoBatch::PutAway, at: None, tasks: vec![], with: vec![] };
        w.send(Up::Do(Do { id: ActId(uuid::Uuid::new_v4()), act }));
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        engine.kill();
        drop(w);
        let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
        let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, usize>(0)).unwrap();
        let settled =
            count("SELECT count(*) FROM rows WHERE json LIKE '{\"thing\"%' AND json LIKE '%\"settled\":true%'");
        let away =
            "SELECT coalesce(json_array_length(json, '$.batch.away'), 0) FROM rows WHERE json LIKE '{\"batch\"%'";
        assert_eq!(settled, count(away), "after {wait} ms");
        assert!([0, 100].contains(&settled), "{settled} after {wait} ms");
        *(if settled == 0 { &mut none } else { &mut whole }) += 1;
    }
    println!("killed before it was written: {none}, after: {whole}");
}
