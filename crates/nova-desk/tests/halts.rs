//! A Stop says what it saw, and what no line took is never gone without a word.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::{Job, plans::DoPlan, *};
use uuid::Uuid;

use crate::{sees::World, world::road};

const ENDED: &str = "It had ended. What runs there now goes on.";

/// A session at work, for the seventh time.
fn works(w: &mut World, name: &str) -> ThingId {
    let t = w.thread(0, name);
    w.all[0].change(t, |it| (it.mark, it.task) = (Mark::Working { work: Work::Run }, 7));
    w.rest();
    t
}

/// What went out, but for what a window says about itself.
fn sent(w: &World) -> Vec<Do> {
    let all = w.app.ups.iter().filter_map(|up| if let Up::Do(it) = up { Some(it.clone()) } else { None });
    all.filter(|it| !matches!(it.act, Act::Seen { .. } | Act::Know(_))).collect()
}

fn acts(w: &World) -> Vec<Act> {
    sent(w).into_iter().map(|it| it.act).collect()
}

/// The line is given up for a new one, and nobody has greeted at its end.
fn anew(w: &mut World) {
    w.app.link_anew(&mut w.all, 0);
    w.act();
}

fn job(thing: ThingId, since: Ms, state: JobState) -> Job {
    Job {
        id: JobId(Uuid::from_u128(since as u128)),
        thing,
        kind: JobKind::Command,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: None,
        ports: vec![Port { port: 3000, page: Some("Shop".into()) }],
        since,
        state,
        settled: false,
    }
}

#[test]
fn a_stop_names_the_work_that_one_sees() {
    let mut w = World::new(1);
    let t = works(&mut w, "Payments");
    w.app.ups.clear();
    w.app.desk.stop(t);
    w.app.desk.stop(t);
    w.act();
    assert_eq!(acts(&w), [Act::Halt { thing: t, task: 7, now: false }], "once, however often it is pressed");
    assert!(w.app.desk.stopping(t));
    w.app.desk.end_now(t);
    w.act();
    assert_eq!(acts(&w)[1..], [Act::Halt { thing: t, task: 7, now: true }]);
}

/// An engine of before counts nothing, and has no word for the new press.
#[test]
fn an_engine_that_does_not_count_gets_the_stop_that_it_knows() {
    let mut w = World::new(1);
    let t = works(&mut w, "Payments");
    w.all[0].change(t, |it| it.task = 0);
    w.rest();
    w.app.ups.clear();
    w.app.desk.stop(t);
    w.act();
    w.app.desk.end_now(t);
    w.act();
    assert_eq!(acts(&w), [Act::Stop { thing: t }, Act::End { thing: t }]);
}

/// The message is on its way, and its computer still says how it was before. The Stop is for that message.
#[test]
fn a_stop_right_behind_a_message_is_for_the_work_that_it_begins() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.all[0].change(t, |it| it.task = 7);
    w.rest();
    w.app.ups.clear();
    w.app.desk.typed(t, "Pay them");
    w.app.desk.send(t, None);
    w.app.desk.stop(t);
    w.act();
    assert_eq!(acts(&w).last(), Some(&Act::Halt { thing: t, task: 8, now: false }));
    // Into a turn that runs it is part of that.
    let t = works(&mut w, "Stock");
    w.app.ups.clear();
    w.app.desk.typed(t, "Count them");
    w.app.desk.send(t, None);
    w.app.desk.stop(t);
    w.act();
    assert_eq!(acts(&w).last(), Some(&Act::Halt { thing: t, task: 7, now: false }));
}

#[test]
fn the_person_sees_that_it_had_ended_by_itself() {
    let mut w = World::new(1);
    let t = works(&mut w, "Payments");
    w.app.notes.clear();
    w.app.desk.stop(t);
    let id = w.app.desk.take().into_iter().find_map(|out| match out {
        Out::Say { up: Up::Do(Do { id, act: Act::Halt { .. } }), .. } => Some(id),
        _ => None,
    });
    let no = No { code: NoCode::Late, words: ENDED.into() };
    w.app.desk.hear(&road(0), Down::Done { id: id.unwrap(), outcome: Outcome::No(no) });
    w.act();
    assert_eq!(w.app.notes, [ENDED]);
    assert_eq!((w.app.desk.stopping(t), w.app.desk.button(t)), (false, Round::Stop), "what runs now has its Stop");
}

/// A server that somebody started again meanwhile is another one.
#[test]
fn a_stop_for_a_server_says_which_start_it_saw() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    let it = job(t, 5, JobState::Runs);
    w.app.desk.hear(&road(0), Down::Jobs(vec![it.clone()]));
    w.act();
    w.app.ups.clear();
    w.app.desk.turn_job(t, it.id, false);
    w.app.desk.turn_job(t, it.id, true);
    w.act();
    let press = |on, since| Act::Job { thing: t, job: it.id, on, since };
    assert_eq!(acts(&w), [press(false, Some(5)), press(true, None)]);
}

/// The link took it, and it is given up before anybody answered. Said once more with the same name it is done once.
#[test]
fn a_stop_that_nobody_answered_goes_out_once_more_with_a_new_link() {
    let mut w = World::new(1);
    let t = works(&mut w, "Payments");
    let press = |w: &mut World| {
        w.app.ups.clear();
        w.app.notes.clear();
        w.app.desk.stop(t);
        w.act();
        let first = sent(w);
        anew(w);
        assert!(w.app.desk.stopping(t), "what it said is gone");
        (first, w.app.now)
    };
    let (first, _) = press(&mut w);
    w.rest();
    let all = sent(&w);
    assert_eq!((all.len(), &all[1]), (2, &first[0]));
    assert_eq!(w.app.notes, Vec::<String>::new());
    // No line comes about. Nobody knows whether that one arrived.
    let t = works(&mut w, "Stock");
    w.app.notes.clear();
    w.app.ups.clear();
    w.app.desk.stop(t);
    w.act();
    anew(&mut w);
    w.app.now += 30_000;
    w.act();
    assert_eq!(w.app.notes, [words::nobody_knows(words::COMPUTER_SILENT)]);
    assert!(!w.app.desk.stopping(t));
    w.rest();
    assert_eq!(sent(&w).len(), 1, "too late");
}

/// They start, switch or name something, and by the time of the next line that could be wrong.
#[test]
fn what_no_link_took_says_that_it_did_not_go() {
    type Press = fn(&mut Desk, ThingId, JobId);
    let all: [(&str, Press); 2] =
        [("a server", |d, t, job| d.turn_job(t, job, true)), ("a name", |d, t, _| d.name_anew(t))];
    for (what, press) in all {
        for left in [false, true] {
            let mut w = World::new(1);
            let t = w.thread(0, "Payments");
            w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Stopped)]));
            w.rest();
            (w.app.ups.clear(), w.app.notes.clear());
            if !left {
                // What its agent may do goes first, and has no answer yet.
                w.app.desk.let_here(t, Rights::Reads);
            }
            press(&mut w.app.desk, t, JobId(Uuid::from_u128(5)));
            w.act();
            let before = sent(&w).len();
            assert_eq!(before, 1, "{what}");
            anew(&mut w);
            let who = words::COMPUTER_SILENT;
            let says = if left { words::nobody_knows(who) } else { words::no_change(who) };
            assert_eq!(w.app.notes, [says], "{what}, and it had left: {left}");
            w.rest();
            let again = sent(&w).split_off(before);
            assert!(again.iter().all(|it| matches!(it.act, Act::RightsHere { .. })), "{what}: {again:?}");
        }
    }
}

/// Several at once are one thing to say, and what the window says by itself is none.
#[test]
fn several_that_did_not_go_say_so_once() {
    let mut w = World::new(1);
    let all = ["Payments", "Stock", "Till"].map(|name| w.thread(0, name));
    w.rest();
    w.app.notes.clear();
    w.app.desk.go(View::Thing(all[0]));
    all.iter().for_each(|t| w.app.desk.name_anew(*t));
    w.act();
    anew(&mut w);
    assert_eq!(w.app.notes, [words::nobody_knows(words::COMPUTER_SILENT)]);
}

/// Pressed while the line is made or gone it says so there, and does not wait for a day when that is wrong.
#[test]
fn what_begins_something_says_at_once_that_there_is_no_line() {
    for away in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Payments");
        w.all[0].change(t, |it| it.limit = Some(AtLimit { until: None }));
        w.rest();
        if away {
            w.away(0)
        } else {
            anew(&mut w)
        }
        w.act();
        let who = if away { words::COMPUTER_AWAY } else { words::COMPUTER_SILENT };
        let presses: [fn(&mut Desk, ThingId); 2] = [|d, t| d.name_anew(t), |d, t| d.goes_on_with_account(t)];
        for press in presses {
            (w.app.ups.clear(), w.app.notes.clear());
            press(&mut w.app.desk, t);
            w.act();
            assert_eq!(w.app.notes, [words::no_change(who)]);
        }
        w.app.now += 2 * 60 * 60_000;
        w.rest();
        assert_eq!(acts(&w), []);
    }
}

/// While the line is made they stand there as they were last known, also in a window that was just opened.
#[test]
fn servers_stand_there_while_the_line_is_made_and_their_stop_waits() {
    for opened in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Payments");
        w.rest();
        let it = job(t, 5, JobState::Runs);
        w.app.desk.hear(&road(0), Down::Jobs(vec![it.clone()]));
        w.act();
        if opened {
            w.app.close_and_open(&mut w.all);
        } else {
            w.app.link_anew(&mut w.all, 0);
        }
        assert_eq!(w.app.desk.computers()[0].reach, Reach::Coming);
        assert_eq!(w.app.desk.jobs_of(t), [&it], "opened: {opened}");
        assert_eq!(w.app.desk.jobs_running(), [&it]);
        (w.app.ups.clear(), w.app.notes.clear());
        w.app.desk.turn_job(t, it.id, false);
        w.act();
        assert_eq!((acts(&w), &w.app.notes), (vec![], &vec![]));
        w.rest();
        assert_eq!(acts(&w), [Act::Job { thing: t, job: it.id, on: false, since: Some(5) }]);
        // Its computer says what is so now.
        w.app.desk.hear(&road(0), Down::Jobs(vec![]));
        assert_eq!(w.app.desk.jobs_of(t), Vec::<&Job>::new());
        // Of one that is away nobody knows.
        w.app.desk.hear(&road(0), Down::Jobs(vec![it]));
        w.away(0);
        assert_eq!(w.app.desk.jobs_of(t), Vec::<&Job>::new());
    }
}

/// A step that is begun anew is another try, and so is a plan.
#[test]
fn a_stop_for_a_step_says_which_try_it_saw() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.rest();
    let step = w.app.desk.new_step(t, None, "Look");
    w.rest();
    let plan = w.app.desk.plan(t).unwrap().clone();
    w.app.ups.clear();
    for step in [Some(step), None] {
        w.app.desk.do_plan(DoPlan::Stop { thing: t, step, seen: None });
    }
    w.act();
    let says = |step| Act::Plan(DoPlan::Stop { thing: t, step, seen: Some(plan.run(step)) });
    assert_eq!(acts(&w), [says(Some(step)), says(None)]);
}
