//! The helpers of a session by the message that started them.

use crate::{
    sees::World,
    world::{App, Engine},
};
use nova_desk::{Batch, Desk, Show, words};
use nova_model::{
    Act, AgentInfo, BatchId, Can, DoBatch, ItemId, Kind, Mark, Pick, Row as Fact, STOPPED, StartedBy, StepId, Thing,
    ThingId, Work,
    plans::{self, Plan},
    times::Stretch,
};
use std::time::Instant;

const WORKS: Mark = Mark::Working { work: Work::Think };

fn opens(host: &mut Engine, of: ThingId, line: &str) -> BatchId {
    let item = ItemId::new();
    let (id, by) = (BatchId::of(of, item.0), Some(StartedBy::Said { item, n: 3, line: line.into() }));
    host.write(
        vec![Fact::Batch(nova_model::Batch { id, rev: 0, of, by, made: 40, away: vec![], settled: vec![] })],
        vec![],
    );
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

const MINUTE: i64 = 60_000;

/// Nobody knows the message of these. A new batch begins where nobody was started for half an hour, and it has the name of
/// its first helper. Also when they stand in the one row that their engine has for such ones, and each is pressed by itself.
#[test]
fn helpers_of_whom_nobody_knows_the_message_are_told_apart_by_when_they_were_started() {
    for row in [false, true] {
        let mut w = World::new(1);
        let boss = w.thread(0, "Boss");
        let space = w.all[0].spaces()[0];
        let host = &mut w.all[0];
        let batch = row.then(|| BatchId::of(boss, boss.0));
        for id in batch {
            let its = nova_model::Batch { id, rev: 0, of: boss, by: None, made: 1, away: vec![], settled: vec![] };
            host.write(vec![Fact::Batch(its)], vec![]);
        }
        let mut helper = |name: &str, from, at: i64| {
            let id = host.thread(space, name);
            host.change(id, |it| {
                (it.from, it.batch) = (Some(from), batch.filter(|_| from == boss));
                ended(it, Mark::Seen, at * MINUTE, (at + 1) * MINUTE);
            });
            id
        };
        let one = helper("One", boss, 0);
        let two = helper("Two", boss, 29);
        let three = helper("Three", boss, 58);
        let late = helper("Late", boss, 88);
        // Whoever one of them sent is with it, however late that was.
        let below = helper("Below", one, 300);
        w.rest();
        let all = w.app.desk.batches(boss);
        let is = |it: &Batch| (it.name.clone(), it.all.clone(), it.id);
        let first = ("One".to_owned(), vec![one, two, three, below], batch);
        assert_eq!(all.iter().map(is).collect::<Vec<_>>(), [("Late".to_owned(), vec![late], batch), first]);
        if row {
            w.app.desk.put_batch_away(&all[1]);
            w.rest();
            w.app.desk.put_batch_away(&all[0]);
            w.rest();
            assert!(w.app.desk.batches(boss).iter().all(|it| it.away));
            w.app.desk.bring_batch_back(&all[1]);
            w.rest();
            assert_eq!(w.app.desk.batches(boss).iter().map(|it| it.away).collect::<Vec<_>>(), [true, false]);
        }
    }
}

/// The page from top to bottom: who asks and who failed, the newest one, others at work, then the older ones by their day.
#[test]
fn the_page_of_helpers_has_its_batches_in_one_order() {
    const DAY: i64 = 24 * 60 * MINUTE;
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let now = 100 * DAY + 10 * 60 * MINUTE;
    (w.app.now, w.all[0].now) = (now, now);
    let host = &mut w.all[0];
    let mut helper = |batch: BatchId, name: &str, from: i64, mark: Mark, until: Option<i64>| {
        let id = host.thread(space, name);
        host.change(id, |it| {
            (it.from, it.batch, it.mark, it.made) = (Some(boss), Some(batch), mark, from);
            it.times.last = vec![Stretch { from, until, waits: mark == Mark::Asks }];
        });
        id
    };
    let names = ["Newest", "Still at it", "This morning", "Yesterday it was", "Last week", "Put away", "Long ago"];
    let ids = names.map(|name| BatchId::of(boss, uuid::Uuid::new_v5(&boss.0, name.as_bytes())));
    let [newest, still, morning, yesterday, week, gone, ago] = ids;
    let over = |at: i64| Some(at + MINUTE);
    let first = helper(newest, "First", now - 9 * MINUTE, Mark::Seen, over(now - 3 * MINUTE));
    let last = helper(newest, "Last", now - 8 * MINUTE, Mark::Seen, over(now - 2 * MINUTE));
    let short = helper(newest, "Asks since now", now - 7 * MINUTE, Mark::Asks, None);
    let works = helper(still, "Works", now - 60 * MINUTE, WORKS, None);
    let long = helper(still, "Asks for long", now - 50 * MINUTE, Mark::Asks, None);
    let failed = helper(morning, "Failed", now - 120 * MINUTE, Mark::Stopped, over(now - 120 * MINUTE));
    helper(yesterday, "Y", now - DAY, Mark::Seen, over(now - DAY));
    helper(week, "W", now - 5 * DAY, Mark::Seen, over(now - 5 * DAY));
    helper(ago, "A", now - 60 * DAY, Mark::Seen, over(now - 60 * DAY));
    helper(gone, "G", now - MINUTE, Mark::Seen, over(now - MINUTE));
    for (id, name) in ids.into_iter().zip(names) {
        let by = Some(StartedBy::Named(name.into()));
        host.write(
            vec![Fact::Batch(nova_model::Batch { id, rev: 0, of: boss, by, made: 1, away: vec![], settled: vec![] })],
            vec![],
        );
    }
    w.rest();
    let its = w.app.desk.batches(boss).into_iter().find(|it| it.id == Some(gone)).unwrap();
    w.app.desk.put_batch_away(&its);
    w.rest();

    let page = w.app.desk.helpers_by_batch(boss);
    assert_eq!(page.needs, [long, short, failed], "who waits longest is first, then who failed");
    let names = |all: &[Batch]| all.iter().map(|it| it.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&page.front), ["Newest", "Still at it"]);
    let older: Vec<_> = page.older.iter().map(|(day, all)| (&**day, names(all).join(", "))).collect();
    let day = page.older[2].0.clone();
    let is = [
        ("Today", "This morning"),
        ("Yesterday", "Yesterday it was"),
        (&*day, "Last week"),
        (&*page.older[3].0, "Long ago"),
    ];
    assert_eq!(older, is.map(|(day, name)| (day, name.to_owned())));
    assert!(day.ends_with("day") && page.older[3].0.contains(' '), "{:?}", page.older);
    assert_eq!(names(&page.away), ["Put away"]);
    let [new, old] = &page.front[..] else { panic!() };
    assert_eq!((&new.over[..], &new.works[..]), (&[last, first][..], &[][..]), "the last one done is on top");
    assert_eq!((&old.works[..], old.count()), (&[works][..], 2));
    assert_eq!(w.app.desk.needs_since(long), Some(now - 50 * MINUTE));

    // Everybody has a place, and only one.
    let mut all: Vec<_> = page.front.iter().chain(page.older.iter().flat_map(|it| &it.1)).chain(&page.away).collect();
    all.dedup_by_key(|it| it.id);
    assert_eq!(all.iter().map(|it| it.all.len()).sum::<usize>(), 10);
}

/// A word to one that is done adds only what it works for it, and what it waited for the person is no work.
#[test]
fn how_long_one_was_at_work_is_all_its_stretches_together() {
    let mut w = World::new(1);
    let id = w.thread(0, "Till");
    let mut stands = |mark: Mark, at: i64| {
        w.app.now = at * MINUTE;
        w.all[0].change(id, |it| {
            it.mark = mark;
            it.times.note(&mark, at * MINUTE);
        });
        w.rest();
        w.app.desk.thing(id).unwrap().worked(at * MINUTE)
    };
    assert_eq!(stands(Mark::Idle, 10), None, "it never began");
    assert_eq!(stands(WORKS, 20), Some(0));
    assert_eq!(stands(Mark::Asks, 25), Some(5 * MINUTE));
    assert_eq!(stands(WORKS, 40), Some(5 * MINUTE));
    assert_eq!(stands(Mark::Seen, 47), Some(12 * MINUTE));
    assert_eq!(stands(WORKS, 400), Some(12 * MINUTE));
    assert_eq!(stands(Mark::Seen, 401), Some(13 * MINUTE));
}

/// A plan says who begins when this one is done. One that needs several stands under the one at work that began last, and
/// one behind somebody who is not at work names that one. Nobody guesses it of a helper outside a plan.
#[test]
fn who_begins_next_comes_from_the_plan_and_from_nothing_else() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let mut plan = Plan::new(boss, 1);
    let words = ["Build the till", "Print receipts", "Try a whole day", "Tell people", "Not started", "Clean up"];
    plan.steps = words.iter().map(|it| plans::Step::new(StepId(w.all[0].id()), it)).collect();
    let ids: Vec<_> = plan.steps.iter().map(|it| it.id).collect();
    for (at, needs) in [vec![], vec![], vec![0, 1], vec![2], vec![], vec![0]].into_iter().enumerate() {
        let step = &mut plan.steps[at];
        step.needs = Some(needs.into_iter().map(|at: usize| ids[at]).collect());
        (step.by, step.due) = (plans::By::Helper(None), at != 4);
    }
    plan.starts = 1;
    let batch = BatchId::of_plan(&plan);
    let by = Some(StartedBy::Named("Open on Sundays".into()));
    let row = nova_model::Batch { id: batch, rev: 0, of: boss, by, made: 1, away: vec![], settled: vec![] };
    w.all[0].write(vec![Fact::Batch(row)], vec![]);
    let its = [0, 1].map(|at| {
        let id = w.all[0].thread(space, words[at]);
        w.all[0]
            .change(id, |it| (it.from, it.batch, it.mark, it.made) = (Some(boss), Some(batch), WORKS, 10 + at as i64));
        (plan.steps[at].thing, plan.steps[at].state) = (Some(id), plans::State::Works);
        id
    });
    let alone = w.all[0].thread(space, "Outside the plan");
    w.all[0].change(alone, |it| (it.from, it.mark, it.made) = (Some(boss), WORKS, 5));
    w.all[0].write(vec![Fact::Plan(plan.clone())], vec![]);
    w.rest();
    let next = |w: &World| {
        let all = w.app.desk.batches(boss);
        assert!(all.iter().all(|it| it.id == Some(batch) || it.next.is_empty()));
        let its = all.into_iter().find(|it| it.id == Some(batch)).unwrap();
        let count = its.count();
        (its.next.into_iter().map(|it| (it.name, it.under, it.after)).collect::<Vec<_>>(), count)
    };
    let is = |name: &str, under, after: &str| (name.to_owned(), under, after.to_owned());
    let whole = is("Try a whole day", Some(its[1]), "Print receipts");
    let clean = is("Clean up", Some(its[0]), "Build the till");
    let tell = is("Tell people", None, "Try a whole day");
    assert_eq!(next(&w), (vec![whole, tell.clone(), clean.clone()], 5), "what was not started waits for nobody");

    // The second is done, so the one that needs both stands under the first.
    w.all[0].change(its[1], |it| it.mark = Mark::Seen);
    plan.steps[1].state = plans::State::Done;
    w.all[0].write(vec![Fact::Plan(plan.clone())], vec![]);
    w.rest();
    let whole = is("Try a whole day", Some(its[0]), "Build the till");
    assert_eq!(next(&w).0, [whole, tell.clone(), clean.clone()]);
    // The first one failed: both wait, and say for whom.
    w.all[0].change(its[0], |it| it.mark = Mark::Stopped);
    plan.steps[0].state = plans::State::Stopped("No".into());
    w.all[0].write(vec![Fact::Plan(plan.clone())], vec![]);
    w.rest();
    assert_eq!(
        next(&w).0,
        [is("Try a whole day", None, "Build the till"), tell, is("Clean up", None, "Build the till")]
    );
    assert_eq!(w.app.desk.helpers_by_batch(boss).front.len(), 2, "it is not over while somebody is still to begin");
}

/// Chosen on one computer it holds on the other, and an earlier choice that comes later changes nothing.
#[test]
fn a_list_or_a_board_is_one_choice_for_all_computers() {
    for newer in [0, 1] {
        let mut w = World::new(2);
        let novas = [0, 1].map(|at| w.all[at].make_nova());
        (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
        w.rest();
        assert!(!w.app.desk.shows_board(), "a list, as long as nobody chose");
        w.app.desk.show_as_board(true);
        assert!(w.app.desk.shows_board(), "at once");
        w.rest();
        let kept = |w: &World| novas.map(|id| w.app.desk.thing(id).unwrap().board.map(|it| it.on));
        assert_eq!(kept(&w), [Some(true); 2]);

        let at = w.app.desk.thing(novas[0]).unwrap().board.unwrap().at;
        w.app.cut(&mut w.all, 1);
        let board = |on, at| Some(nova_model::Board { on, at });
        w.all[1 - newer].change(novas[1 - newer], |t| t.board = board(true, at + 1_000));
        w.all[newer].change(novas[newer], |t| t.board = board(false, at + 2_000));
        w.rest();
        assert_eq!((kept(&w), w.app.desk.shows_board()), ([Some(false); 2], false), "newer on {newer}");
        w.app.desk.show_as_board(true);
        assert!(w.app.desk.shows_board(), "the last press counts, whatever that clock said");
    }
}

/// An engine that is too old for that choice says no to it, and nobody has to read that.
#[test]
fn an_older_engine_is_not_told_off_for_the_board() {
    let mut w = World::new(1);
    w.all[0].make_nova();
    w.all[0].old = true;
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    w.app.shows.clear();
    w.app.desk.show_as_board(true);
    w.act();
    assert!(w.app.desk.shows_board());
    w.rest();
    assert!(!w.app.desk.shows_board(), "nobody there keeps it");
    assert!(!w.app.shows.iter().any(|it| matches!(it, Show::Note(_))), "{:?}", w.app.shows);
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
            it.task = if agent.is_none() { 7 } else { 0 };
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

    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.stop_batch(&its);
    assert!(w.app.desk.stopping(works), "it says so at once");
    w.rest();
    let pressed = std::mem::take(&mut w.all[0].batched);
    let act = |things: &[ThingId], does| (batch, things.to_vec(), does);
    let of = |it: &Act| {
        if let Act::Batch { batch, things, does, .. } = it { (*batch, things.clone(), *does) } else { panic!() }
    };
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[works, ends], DoBatch::Stop)]);
    let saw = |it: &Act| if let Act::Batch { tasks, .. } = it { tasks.clone() } else { vec![] };
    assert_eq!(saw(&pressed[0]), [7, 0], "the work of each that one saw, and of one within a program its call");
    assert!(w.app.desk.thing(stays).unwrap().busy() && w.app.desk.thing(works).unwrap().line == STOPPED);

    // The last one ends. Each of them was settled before, by the person or because nobody looked at it for long: that puts no
    // batch away.
    w.all[0].change(stays, |it| it.mark = Mark::Seen);
    w.app.desk.settle(done, true);
    w.app.desk.settle(works, true);
    w.rest();
    assert!(!w.app.desk.batches(boss)[0].away);
    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.put_batch_away(&its);
    w.rest();
    assert!(w.app.desk.batches(boss)[0].away);
    let pressed = std::mem::take(&mut w.all[0].batched);
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[done, works, ends, stays], DoBatch::PutAway)]);
    let Act::Batch { at: Some(_), .. } = pressed[0] else { panic!("without its time: {pressed:?}") };
    // One of them works again, so it is in sight.
    w.all[0].change(ends, |it| it.mark = WORKS);
    w.rest();
    assert!(!w.app.desk.batches(boss)[0].away);
    w.all[0].change(ends, |it| it.mark = Mark::Seen);
    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.bring_batch_back(&its);
    w.rest();
    let pressed = std::mem::take(&mut w.all[0].batched);
    assert_eq!(pressed.iter().map(of).collect::<Vec<_>>(), [act(&[done, works, ends, stays], DoBatch::BringBack)]);
    let settled = |id| w.app.desk.thing(id).unwrap().settled;
    assert_eq!((settled(works), settled(done), w.app.desk.batches(boss)[0].away), (true, true, false));
}

/// All of them were settled before one by one. The batch is in sight, one press puts it away, and one brings it back with each
/// of them as it was.
#[test]
fn only_the_press_puts_a_batch_away_and_not_that_its_helpers_are_settled() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let batch = opens(&mut w.all[0], boss, "Build the page");
    let its = ["One", "Two"].map(|name| w.all[0].thread(space, name));
    for id in its {
        w.all[0].change(id, |it| (it.from, it.batch, it.settled) = (Some(boss), Some(batch), true));
    }
    w.rest();
    let away = |w: &World| (w.app.desk.batches(boss)[0].away, its.map(|id| w.app.desk.thing(id).unwrap().settled));
    assert_eq!(away(&w), (false, [true; 2]));
    for (press, is) in [(Desk::put_batch_away as fn(&mut Desk, &Batch), true), (Desk::bring_batch_back, false)] {
        let it = w.app.desk.batches(boss).remove(0);
        press(&mut w.app.desk, &it);
        w.act();
        assert_eq!(away(&w), (is, [true; 2]), "at once");
        w.rest();
        assert_eq!(away(&w), (is, [true; 2]));
    }
}

/// What one asks for the page looks at the helpers of that session and at nobody else, a few times each. Half of them are on
/// another computer, which is away.
#[test]
fn a_page_with_five_hundred_helpers_looks_only_at_them() {
    for count in [3, 50, 500] {
        let mut w = World::new(2);
        let boss = w.thread(0, "Boss");
        let batches = [0, 1, 2].map(|n| opens(&mut w.all[0], boss, &format!("Part {n}")));
        for n in 0..count {
            let host = &mut w.all[n % 2];
            let space = host.spaces()[0];
            let id = host.thread(space, &format!("Helper {n}"));
            host.change(id, |it| {
                (it.from, it.batch) = (Some(boss), Some(batches[n % 3]));
                ended(it, if n % 7 == 0 { WORKS } else { Mark::Seen }, n as i64 + 1, 5_000);
            });
        }
        let space = w.all[0].spaces()[0];
        for _ in 0..1_000 {
            w.all[0].thread(space, "Somebody else");
        }
        w.rest();
        w.away(1);
        let desk: &Desk = &w.app.desk;
        let (seen, start) = (desk.rows_seen(), Instant::now());
        let page = desk.helpers_by_batch(boss);
        let (seen, took) = (desk.rows_seen() - seen, start.elapsed());
        println!("{count} helpers: {seen} rows, {took:?}");
        let all = page.front.iter().chain(page.older.iter().flat_map(|it| &it.1));
        assert_eq!(all.map(|it| it.all.len()).sum::<usize>(), count);
        assert!(seen <= 3 * count as u64 + 20, "{count} helpers, {seen} rows");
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
    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.put_batch_away(&its);
    w.act();
    assert!(away(&w), "it waits, and is out of sight");
    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.bring_batch_back(&its);
    w.act();
    assert!(!away(&w), "and back before anybody there heard of it");
    let its = w.app.desk.batches(boss).remove(0);
    w.app.desk.put_batch_away(&its);
    w.rest();
    assert!(away(&w));
    let does = |it: &Act| if let Act::Batch { does, .. } = it { *does } else { panic!("{it:?}") };
    let heard: Vec<_> = w.all[1].batched.iter().map(does).collect();
    assert_eq!(heard, [DoBatch::PutAway, DoBatch::BringBack, DoBatch::PutAway], "in the order of the presses");
}

/// The page hears that it has to look again: a press takes some away whose own rows stay as they are, and one is stopped
/// that ended by itself in that moment.
#[test]
fn the_page_hears_of_a_press_and_a_stop_that_came_too_late_leaves_nobody_stopping() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let batch = opens(&mut w.all[0], boss, "Build the page");
    let one = w.all[0].thread(space, "One");
    w.all[0].change(one, |it| (it.from, it.batch, it.mark) = (Some(boss), Some(batch), WORKS));
    w.rest();
    let its = w.app.desk.batches(boss).remove(0);
    w.all[0].no_batch = true;
    w.app.desk.stop_batch(&its);
    assert!(w.app.desk.stopping(one));
    w.rest();
    assert!(!w.app.desk.stopping(one), "it still works, and can be stopped once more");
    w.all[0].no_batch = false;
    w.app.shows.clear();
    let row = nova_model::Batch { id: batch, rev: 0, of: boss, by: None, made: 1, away: vec![one], settled: vec![] };
    w.all[0].write(vec![Fact::Batch(row)], vec![]);
    w.rest();
    assert!(w.app.shows.contains(&Show::Thing(boss)), "{:?}", w.app.shows);
}

/// As with the Stop of one: when no line comes in half a minute it goes nowhere, and the person hears that.
#[test]
fn a_stop_for_a_batch_that_no_line_came_for_is_given_up_too() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let batch = opens(&mut w.all[0], boss, "Build the page");
    let its = ["One", "Two"].map(|name| w.all[0].thread(space, name));
    for id in its {
        w.all[0].change(id, |it| (it.from, it.batch, it.mark) = (Some(boss), Some(batch), WORKS));
    }
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    let pressed = w.app.now;
    w.app.notes.clear();
    let it = w.app.desk.batches(boss).remove(0);
    w.app.desk.stop_batch(&it);
    w.act();
    assert_eq!(its.map(|id| w.app.desk.stopping(id)), [true; 2]);
    assert_eq!(its.map(|id| w.app.desk.stops_in(id)), [None; 2], "nobody there heard of it, so it is not slow");
    w.app.now = pressed + 30_000;
    w.act();
    assert_eq!(w.app.notes, [words::no_stop(words::COMPUTER_SILENT)], "once for all of them");
    assert_eq!(its.map(|id| w.app.desk.stopping(id)), [false; 2]);
    w.app.now += 2 * 60 * 60_000;
    w.rest();
    assert!(w.all[0].batched.is_empty(), "it ends what runs there now");
}

/// Each state that the page can show, and where it stands there.
#[test]
fn every_state_of_a_helper_has_its_place() {
    let mut w = World::new(2);
    let boss = w.thread(0, "Boss");
    let space = w.all[0].spaces()[0];
    let host = &mut w.all[0];
    let batch = opens(host, boss, "Build the page");
    let now = host.now.max(w.app.now) + 60 * MINUTE;
    (host.now, w.app.now) = (now, now);
    let mut at = 0;
    let mut helper = |change: &dyn Fn(&mut Thing)| {
        at += 1;
        let id = host.thread(space, &format!("Helper {at}"));
        host.change(id, |it| {
            (it.from, it.batch, it.mark) = (Some(boss), Some(batch), Mark::Seen);
            ended(it, Mark::Seen, now - 30 * MINUTE + at, now - 20 * MINUTE + at);
            change(it);
        });
        id
    };
    let on = |away| {
        let (id, name, system) = (nova_model::HostId::new(), "Office PC".into(), "windows".into());
        let host = nova_model::Host { id, name, system, laptop: false, made: None, version: String::new() };
        Some(Box::new(nova_model::afar::On { host, nick: None, away, lost: false }))
    };
    let copy = |stuck: Option<&str>| nova_model::Copied {
        is: nova_model::Copying::There,
        changed: 2,
        stuck: stuck.map(Into::into),
        ..Default::default()
    };
    let asks = helper(&|it| it.mark = Mark::Asks);
    let failed = helper(&|it| it.mark = Mark::Stopped);
    let copies = helper(&|it| it.copy = Some(Box::new(copy(None))));
    let quiet = helper(&|it| (it.mark, it.did) = (WORKS, Some(now - 50 * MINUTE)));
    let away = helper(&|it| (it.mark, it.on) = (WORKS, on(Some(now - 5 * MINUTE))));
    let cloud = helper(&|it| (it.mark, it.cloud, it.did) = (WORKS, true, Some(now)));
    let follows = helper(&|it| (it.mark, it.follows, it.did) = (WORKS, Some("The build".into()), Some(now)));
    let room = helper(&|it| (it.mark, it.waits) = (WORKS, true));
    let command = helper(&|it| it.commands = vec!["npm test".into()]);
    let limit = helper(&|it| (it.mark, it.limit) = (Mark::Stopped, Some(nova_model::AtLimit { until: Some(now) })));
    let stopped = helper(&|it| it.line = STOPPED.into());
    let aside = helper(&|it| (it.mark, it.settled, it.without) = (Mark::Stopped, true, true));
    let unknown = helper(&|_| {});
    w.rest();
    let desk = &w.app.desk;
    let page = desk.helpers_by_batch(boss);
    let set = |all: &[ThingId]| all.iter().copied().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(set(&page.needs), set(&[asks, failed, copies]));
    assert_eq!(page.needs[2], failed);
    let [it] = &page.front[..] else { panic!("{:?}", page.front) };
    assert_eq!(set(&it.works), set(&[quiet, away, cloud, follows]));
    assert_eq!(set(&it.waits), set(&[room, command]));
    assert_eq!(set(&it.over), set(&[limit, stopped, aside, unknown]));
    let word = |id| desk.word_of(&desk.helper(id).unwrap());
    let words = [quiet, away, room, command, limit, stopped, aside, unknown].map(word);
    assert_eq!(words, ["Quiet", "Offline", "Waiting", "Waiting", "Stopped", "Stopped", "Dismissed", "Done"]);
    assert_eq!(desk.helper(away).unwrap().away.unwrap().seen, now - 5 * MINUTE);
    let ran = |id| desk.where_it_ran(id).unwrap().says;
    assert_eq!([cloud, follows, unknown, away].map(ran), ["Cloud", "Follows The build", "Not known", "Office PC"]);
}
