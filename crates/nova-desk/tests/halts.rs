//! A Stop says what it saw, and what no line took is never gone without a word.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::{Job, plans::DoPlan, *};
use uuid::Uuid;

use crate::{sees::World, world::road};

const ENDED: &str = "It had stopped. What runs there now continues.";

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

/// The line broke and is given up for a new one, and nobody has greeted at its end.
fn anew(w: &mut World) {
    w.app.breaks(&mut w.all, 0);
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
        idle: None,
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
    assert_eq!(
        acts(&w),
        [Act::Halt { thing: t, task: 7, now: false, with: vec![] }],
        "once, however often it is pressed"
    );
    assert!(w.app.desk.stopping(t));
    w.app.desk.end_now(t);
    w.act();
    assert_eq!(acts(&w)[1..], [Act::Halt { thing: t, task: 7, now: true, with: vec![] }]);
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
    assert_eq!(acts(&w).last(), Some(&Act::Halt { thing: t, task: 8, now: false, with: vec![] }));
    // Into a turn that runs it is part of that.
    let t = works(&mut w, "Stock");
    w.app.ups.clear();
    w.app.desk.typed(t, "Count them");
    w.app.desk.send(t, None);
    w.app.desk.stop(t);
    w.act();
    assert_eq!(acts(&w).last(), Some(&Act::Halt { thing: t, task: 7, now: false, with: vec![] }));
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
    assert_eq!(w.app.notes, ["No response: stopped Stock"]);
    assert!(!w.app.desk.stopping(t));
    w.rest();
    assert_eq!(sent(&w).len(), 1, "too late");
}

/// By the time of the next line it could be wrong. So the person hears which it was, and decides.
#[test]
fn what_went_away_with_its_link_says_so_and_can_be_done_then() {
    for left in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Payments");
        w.rest();
        (w.app.ups.clear(), w.app.notes.clear());
        if !left {
            // What its agent may do goes first, and has no answer yet.
            w.app.desk.let_here(t, Rights::Reads);
        }
        w.app.desk.name_anew(t);
        w.act();
        assert_eq!(sent(&w).len(), 1);
        anew(&mut w);
        assert_eq!(w.app.notes, Vec::<String>::new(), "nobody can do it before there is a line");
        w.rest();
        let says = if left { "No response" } else { "Not sent" };
        assert_eq!(w.app.notes, [format!("{says}: renamed Payments [Do it now]")]);
        let mine = |w: &World| sent(w).into_iter().filter(|it| !matches!(it.act, Act::RightsHere { .. }));
        assert_eq!(mine(&w).count(), usize::from(left), "it goes nowhere by itself");
        w.app.desk.do_missed();
        w.app.desk.do_missed();
        w.act();
        let all: Vec<_> = mine(&w).collect();
        assert_eq!(all.len(), 1 + usize::from(left), "once");
        assert!(!left || all[0].act == all[1].act && all[0].id != all[1].id, "it is a press of now");
    }
}

/// A start goes out with the next line as a Stop does, for half a minute. Without an answer by then the person decides, and
/// that press is a new one: what has the name of the old one is let go by the link, for its age and without a word.
#[test]
fn a_start_goes_out_with_the_next_line_and_without_an_answer_it_can_be_pressed_again() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Stopped)]));
    w.rest();
    (w.app.ups.clear(), w.app.notes.clear());
    let press = |w: &mut World| {
        w.app.desk.turn_job(t, JobId(Uuid::from_u128(5)), true);
        w.act();
    };
    press(&mut w);
    let first = sent(&w);
    anew(&mut w);
    assert_eq!(w.app.notes, Vec::<String>::new());
    w.rest();
    assert_eq!(sent(&w), [&first[..], &first[..]].concat(), "the same once more, so that it is done once");
    (w.app.ups.clear(), w.app.notes.clear());
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Stopped)]));
    press(&mut w);
    w.app.now += 30_000;
    w.act();
    assert_eq!(w.app.notes, ["No response: started Shop [Do it now]"]);
    w.app.desk.do_missed();
    w.act();
    let all = sent(&w);
    assert_eq!(all.len(), 2);
    assert!(all[0].act == all[1].act && all[0].id != all[1].id);
}

/// Meanwhile somebody started it, or did more there. Then nothing is offered that does something else than it was.
#[test]
fn what_cannot_be_done_as_it_was_is_only_told() {
    for (gone, says) in [(true, "No response: started Shop"), (false, "Not sent: renamed Payments")] {
        let mut w = World::new(1);
        let t = w.thread(0, "Payments");
        w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Stopped)]));
        w.rest();
        w.app.notes.clear();
        if gone {
            w.app.desk.turn_job(t, JobId(Uuid::from_u128(5)), true);
            w.act();
            w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Runs)]));
        } else {
            w.app.desk.let_here(t, Rights::Reads);
            w.app.desk.name_anew(t);
            w.act();
            // No line comes about.
            anew(&mut w);
        }
        assert!(w.app.desk.due().is_some_and(|at| at <= w.app.now + 30_000), "the window sleeps through it");
        w.app.now += 30_000;
        w.act();
        assert_eq!(w.app.notes, [says]);
        w.app.desk.do_missed();
        w.act();
        assert_eq!(w.app.notes.len(), 1);
    }
}

/// Several at once are one thing to say, and what the window says by itself is none.
#[test]
fn several_that_did_not_go_say_so_once() {
    let mut w = World::new(1);
    let all = ["Payments", "Stock", "Till"].map(|name| w.thread(0, name));
    w.rest();
    (w.app.ups.clear(), w.app.notes.clear());
    w.app.desk.go(View::Thing(all[0]));
    all.iter().for_each(|t| w.app.desk.name_anew(*t));
    w.act();
    anew(&mut w);
    w.rest();
    assert_eq!(w.app.notes, ["No response to 3 actions [Do it now]"]);
    let first = sent(&w);
    w.app.desk.do_missed();
    w.act();
    let acts = |all: &[Do]| all.iter().map(|it| it.act.clone()).collect::<Vec<_>>();
    assert_eq!(acts(&sent(&w)[3..]), acts(&first));
}

/// Pressed while the line is made or gone it says so there, and does not wait for a day when that is wrong.
#[test]
fn what_begins_something_says_at_once_that_there_is_no_line() {
    for away in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Payments");
        let pick = Pick { agent: "claude".into(), model: Some("opus".into()), effort: None };
        w.all[0].change(t, |it| {
            (it.limit, it.kind) = (Some(AtLimit { until: None }), Kind::Thread { pick: Some(pick) });
        });
        w.rest();
        if away {
            w.away(0)
        } else {
            anew(&mut w)
        }
        w.act();
        let who = if away { words::COMPUTER_AWAY } else { words::COMPUTER_SILENT };
        let presses: [fn(&mut Desk, ThingId); 2] = [|d, t| d.name_anew(t), |d, t| d.goes_on_with_account(t)];
        for (starts, press) in [false, true].into_iter().zip(presses) {
            (w.app.ups.clear(), w.app.notes.clear());
            press(&mut w.app.desk, t);
            w.act();
            if starts && !away {
                // What begins something waits for the line, for half a minute.
                assert_eq!(w.app.notes, Vec::<String>::new());
                w.app.now += 30_000;
                w.act();
                assert_eq!(w.app.notes, [words::no_start(who)]);
            } else {
                assert_eq!(w.app.notes, [words::no_change(who)], "away: {away}");
            }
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
            w.app.breaks(&mut w.all, 0);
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

/// What the same press takes back can begin in that moment. The Stop names it, so that it is for that too.
#[test]
fn a_stop_names_what_the_same_press_takes_back() {
    let mut w = World::new(1);
    w.app.die();
    let t = works(&mut w, "Payments");
    let run = Some(RunId(w.all[0].id()));
    let first = w.all[0].item(t, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    w.app.desk.typed(t, "Count them");
    w.app.desk.send(t, None);
    w.act();
    w.rest();
    let item = w.app.desk.said_waiting(t)[0].item;
    w.app.ups.clear();
    w.app.desk.stop(t);
    w.act();
    let halt = Act::Halt { thing: t, task: 7, now: false, with: vec![item] };
    assert_eq!(acts(&w), [Act::TakeBack { item }, halt]);
}

/// It has left, and its computer has not said yet that it has it. The Stop is for that one as well, or it stands there as "Not
/// sent", and what it answered does not ask again.
#[test]
fn a_stop_takes_back_what_has_only_just_left() {
    let mut w = World::new(1);
    w.app.die();
    let t = works(&mut w, "Payments");
    let run = Some(RunId(w.all[0].id()));
    let first = w.all[0].item(t, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    w.app.ups.clear();
    w.app.desk.typed(t, "Count them");
    w.app.desk.send(t, None);
    w.act();
    let [Act::Say { item, .. }] = acts(&w)[..] else { panic!("{:?}", acts(&w)) };
    w.app.desk.stop(t);
    w.act();
    let halt = Act::Halt { thing: t, task: 7, now: false, with: vec![item] };
    assert_eq!(acts(&w)[1..], [Act::TakeBack { item }, halt]);
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "Count them");
}

/// One that the person cannot do any more, because somebody else did it, says that, and nothing is gone without a word.
#[test]
fn what_somebody_did_meanwhile_is_told_at_the_press() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Stopped)]));
    w.rest();
    w.app.desk.turn_job(t, JobId(Uuid::from_u128(5)), true);
    w.act();
    w.app.now += 30_000;
    w.act();
    assert_eq!(w.app.notes.last().unwrap(), "No response: started Shop [Do it now]");
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Runs)]));
    w.app.notes.clear();
    (w.app.desk.do_missed(), w.act());
    assert_eq!(w.app.notes, ["Something changed in the meantime. Not done: started Shop"]);
}

/// A step is no plan, and what is kept or begun is not stopped.
#[test]
fn each_press_that_did_not_go_is_called_what_it_was() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(t, 5, JobState::Runs)]));
    w.rest();
    let step = w.app.desk.new_step(t, None, "Look");
    w.rest();
    type Press = Box<dyn Fn(&mut Desk)>;
    let stop = move |step| -> Press { Box::new(move |d| d.do_plan(DoPlan::Stop { thing: t, step, seen: None })) };
    let all: [(Press, &str); 3] = [
        (stop(Some(step)), "stopped a step of the plan of Payments"),
        (stop(None), "stopped the plan of Payments"),
        (Box::new(move |d| d.keep_job(t, JobId(Uuid::from_u128(5)))), "kept Shop"),
    ];
    for (press, says) in all {
        w.app.notes.clear();
        press(&mut w.app.desk);
        w.act();
        anew(&mut w);
        w.app.now += 30_000;
        w.act();
        w.rest();
        assert!(w.app.notes.iter().any(|it| it.ends_with(says)), "{says}: {:?}", w.app.notes);
    }
}
