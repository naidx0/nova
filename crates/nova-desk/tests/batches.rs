//! The helpers of a session by the message that started them.

use crate::{
    sees::World,
    world::{App, Engine, Rng},
};
use nova_desk::{Batch, Desk};
use nova_model::{
    Act, AgentInfo, BatchId, Can, DoBatch, ItemId, Kind, Mark, Pick, Row as Fact, STOPPED, StartedBy, Thing, ThingId,
    Work, times::Stretch,
};
use std::time::Instant;

const WORKS: Mark = Mark::Working { work: Work::Think };

fn opens(host: &mut Engine, of: ThingId, line: &str) -> BatchId {
    let item = ItemId::new();
    let (id, by) = (BatchId::of(of, item.0), Some(StartedBy::Said { item, n: 3, line: line.into() }));
    host.write(vec![Fact::Batch(nova_model::Batch { id, rev: 0, of, by, made: 40, away: vec![] })], vec![]);
    id
}

/// One that was started then and ended then.
fn ended(it: &mut Thing, mark: Mark, from: i64, until: i64) {
    (it.mark, it.made) = (mark, from);
    it.times.last = vec![Stretch { from, until: Some(until), waits: false }];
}

fn said(it: &Batch) -> &str {
    if let Some(StartedBy::Said { line, .. }) = &it.by { line } else { "" }
}

#[test]
fn a_batch_says_what_started_it_how_its_helpers_stand_and_when_the_last_one_ended() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let host = &mut w.all[0];
    let (old, now) = (opens(host, boss, "Look at the till"), opens(host, boss, "Build the page"));
    let mut helper = |name: &str, from, batch, change: &dyn Fn(&mut Thing)| {
        let id = host.thread(space, name);
        host.change(id, |it| {
            (it.from, it.batch) = (Some(from), batch);
            change(it);
        });
        id
    };
    let one = helper("One", boss, Some(old), &|it| ended(it, Mark::Seen, 100, 900));
    // It was looked at and put away long after it had ended.
    let two = helper("Two", boss, Some(old), &|it| {
        ended(it, Mark::Seen, 110, 700);
        it.touched = 5_000;
    });
    let failed = helper("Three", boss, Some(now), &|it| ended(it, Mark::Stopped, 1_000, 1_500));
    let above = helper("Four", boss, Some(now), &|it| (it.mark, it.made) = (WORKS, 1_010));
    let below = helper("Below", above, None, &|it| (it.mark, it.made, it.waits) = (WORKS, 1_020, true));
    let asks = helper("Five", boss, Some(now), &|it| (it.mark, it.made) = (Mark::Asks, 1_030));
    w.rest();

    let all = w.app.desk.batches(boss);
    assert_eq!(all.iter().map(said).collect::<Vec<_>>(), ["Build the page", "Look at the till"]);
    let [first, last] = &all[..] else { panic!("{all:?}") };
    assert_eq!((first.id, &first.all[..]), (Some(now), &[failed, above, below, asks][..]));
    assert_eq!((first.began, first.ended), (1_000, None), "some still work");
    let it = first.stand;
    assert_eq!((it.ends.all, it.ends.done(), it.ends.failed, it.works, it.waits, it.needs), (4, 0, 1, 1, 1, 1));
    assert_eq!((&last.all[..], last.began, last.ended), (&[one, two][..], 100, Some(900)));
    assert_eq!((last.stand.ends.done(), last.stand.ends.all, last.away), (2, 2, false));
    // On the page of a helper stand its own, and they are of the same batch.
    let its = w.app.desk.batches(above);
    assert_eq!((its.len(), its[0].id, &its[0].all[..]), (1, Some(now), &[below][..]));

    // What nobody wrote down is empty.
    w.all[0].change(one, |it| it.times.last.clear());
    w.all[0].change(two, |it| it.times.last.clear());
    w.rest();
    assert_eq!(w.app.desk.batches(boss)[1].ended, None);
}

/// An engine from before batches: they stand together, and nothing is offered for all of them.
#[test]
fn helpers_that_name_no_batch_are_one_without_a_name() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let its = ["One", "Two"].map(|name| w.all[0].thread(space, name));
    its.iter().for_each(|id| w.all[0].change(*id, |it| it.from = Some(boss)));
    w.rest();
    let all = w.app.desk.batches(boss);
    assert_eq!((all.len(), all[0].id, &all[0].by, all[0].all.len()), (1, None, &None, 2));
    assert!(w.app.desk.batches(its[0]).is_empty());
}

/// Each is one act, with exactly those that were there.
#[test]
fn one_press_is_one_act_for_exactly_those_in_sight() {
    let mut w = World::new(1);
    let agent = |name: &str, ends_helper| AgentInfo {
        name: name.into(),
        version: Some("1".into()),
        can: Can { ends_helper, ..Can::default() },
        ..AgentInfo::default()
    };
    w.all[0].agents = vec![agent("claude", true), agent("devin", false)];
    w = {
        let World { mut all, mut rng, .. } = w;
        let mut app = App::new(1, 1);
        app.settle(&mut all, &mut rng);
        World { app, all, rng }
    };
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let batch = opens(&mut w.all[0], boss, "Build the page");
    let mut helper = |name: &str, agent: Option<&str>, mark: Mark| {
        let id = w.all[0].thread(space, name);
        w.all[0].change(id, |it| {
            (it.from, it.batch, it.mark, it.inside, it.settled) =
                (Some(boss), Some(batch), mark, agent.is_some(), agent.is_some());
            it.call = agent.map(|_| ItemId::new());
            if let Some(agent) = agent {
                it.kind = Kind::Thread { pick: Some(Pick { agent: agent.into(), model: None, effort: None }) };
            }
        });
        id
    };
    let (done, works) = (helper("Done", None, Mark::Seen), helper("Works", None, WORKS));
    let (ends, stays) = (helper("Ends", Some("claude"), WORKS), helper("Stays", Some("devin"), WORKS));
    w.rest();
    assert_eq!(w.app.desk.batches(boss)[0].stays, 1);

    w.app.desk.stop_batch(batch);
    assert!(w.app.desk.stopping(works), "it says so at once");
    w.rest();
    let pressed = std::mem::take(&mut w.all[0].batched);
    let act = |things: &[ThingId], does| (batch, things.to_vec(), does);
    let of = |it: &Act| {
        if let Act::Batch { batch, things, does, .. } = it { (*batch, things.clone(), *does) } else { panic!() }
    };
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[works, ends], DoBatch::Stop)]);
    assert!(w.app.desk.thing(stays).unwrap().busy() && w.app.desk.thing(works).unwrap().line == STOPPED);

    // The last one ends, and one of them was put away before by itself.
    w.all[0].change(stays, |it| it.mark = Mark::Seen);
    w.app.desk.settle(done, true);
    w.rest();
    assert!(!w.app.desk.batches(boss)[0].away);
    w.app.desk.put_batch_away(batch);
    w.rest();
    assert!(w.app.desk.batches(boss)[0].away);
    let pressed = std::mem::take(&mut w.all[0].batched);
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[works, ends, stays], DoBatch::PutAway)]);
    let Act::Batch { at: Some(_), .. } = pressed[0] else { panic!("without its time: {pressed:?}") };
    // One of them works again, so it is in sight.
    w.all[0].change(ends, |it| it.mark = WORKS);
    w.rest();
    assert!(!w.app.desk.batches(boss)[0].away);
    w.all[0].change(ends, |it| it.mark = Mark::Seen);
    w.app.desk.bring_batch_back(batch);
    w.rest();
    let pressed = std::mem::take(&mut w.all[0].batched);
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[], DoBatch::BringBack)]);
    let settled = |id| w.app.desk.thing(id).unwrap().settled;
    assert_eq!((settled(works), settled(done), w.app.desk.batches(boss)[0].away), (false, true, false));
}

/// What one asks for the page looks at the helpers of that session and at nobody else, once each.
#[test]
fn a_session_with_five_hundred_helpers_is_looked_at_once_for_each() {
    for count in [3, 50, 500] {
        let mut host = Engine::new("PC", 7);
        host.calm = true;
        let space = host.space("Shop");
        let boss = host.thread(space, "Boss");
        let batches = [0, 1, 2].map(|n| opens(&mut host, boss, &format!("Part {n}")));
        for n in 0..count {
            let id = host.thread(space, &format!("Helper {n}"));
            host.change(id, |it| {
                (it.from, it.batch) = (Some(boss), Some(batches[n % 3]));
                ended(it, Mark::Seen, n as i64 + 1, 5_000);
            });
        }
        for _ in 0..1_000 {
            host.thread(space, "Somebody else");
        }
        let mut app = App::new(1, 1);
        app.settle(&mut [host], &mut Rng(1));
        let desk: &Desk = &app.desk;
        let (seen, start) = (desk.rows_seen(), Instant::now());
        let all = desk.batches(boss);
        let (seen, took) = (desk.rows_seen() - seen, start.elapsed());
        println!("{count} helpers: {seen} rows, {took:?}");
        assert_eq!((all.len(), all.iter().map(|it| it.all.len()).sum::<usize>()), (3, count));
        assert!(seen <= 3 * count as u64 + 10, "{count} helpers, {seen} rows");
    }
}

/// Like a single one that is put away: it is so at once, and its computer hears of it when it is back.
#[test]
fn a_batch_is_put_away_at_once_also_when_its_computer_is_away() {
    let mut w = World::new(2);
    let boss = w.thread(1, "Boss");
    let space = w.all[1].spaces()[0];
    let batch = opens(&mut w.all[1], boss, "Build the page");
    for name in ["One", "Two"] {
        let id = w.all[1].thread(space, name);
        w.all[1].change(id, |it| (it.from, it.batch) = (Some(boss), Some(batch)));
    }
    w.rest();
    w.away(1);
    let away = |w: &World| w.app.desk.batches(boss)[0].away;
    w.app.desk.put_batch_away(batch);
    w.act();
    assert!(away(&w), "it waits, and is out of sight");
    w.app.desk.bring_batch_back(batch);
    w.act();
    assert!(!away(&w), "and back before anybody there heard of it");
    w.app.desk.put_batch_away(batch);
    w.rest();
    assert!(away(&w));
    let does = |it: &Act| if let Act::Batch { does, .. } = it { *does } else { panic!("{it:?}") };
    let heard: Vec<_> = w.all[1].batched.iter().map(does).collect();
    assert_eq!(heard, [DoBatch::PutAway, DoBatch::BringBack, DoBatch::PutAway], "in the order of the presses");
}
