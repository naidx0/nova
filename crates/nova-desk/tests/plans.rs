//! A plan as a person changes it: it shows at once, waits for a computer that is away, and loses no words.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::{
    Row as Fact,
    plans::{By, DoPlan, Plan, Set, State, Then, What, Wish},
    *,
};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    home: ThingId,
}

impl World {
    /// A thread with a plan of these steps, open in the window.
    fn new(words: &[&str]) -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let space = c.space("Shop");
        let home = c.thread(space, "Open on Sundays");
        let mut world = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1), home };
        let mut plan = Plan::new(home, 1);
        plan.steps = words.iter().map(|words| plans::Step::new(StepId(world.all[0].id()), words)).collect();
        world.says(plan);
        world.app.desk.go(View::Thing(home));
        world.rest();
        world
    }

    fn says(&mut self, plan: Plan) {
        self.all[0].write(vec![Fact::Plan(plan)], vec![]);
        self.rest();
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn act(&mut self) {
        self.app.act(&mut self.all);
    }

    fn away(&mut self) {
        self.app.cut(&mut self.all, 0);
        self.act();
    }

    fn plan(&self) -> &Plan {
        self.app.desk.plan(self.home).unwrap()
    }

    fn words(&self) -> Vec<&str> {
        self.plan().steps.iter().map(|step| step.words.as_str()).collect()
    }

    /// As its computer has it.
    fn kept(&self) -> Plan {
        let Fact::Plan(it) = &self.all[0].file.rows[&PlanId::of(self.home).0].1 else { panic!("no plan") };
        it.clone()
    }

    fn writes(&mut self, at: usize, words: &str) {
        let (thing, step, was) = (self.home, self.plan().steps[at].id, self.plan().steps[at].words.clone());
        self.app.desk.do_plan(DoPlan::Step { thing, step, set: Set::Words { words: words.into(), was } });
        self.act();
    }

    fn sent(&self) -> usize {
        self.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Plan(_)))).count()
    }
}

#[test]
fn what_i_change_shows_at_once_and_is_kept() {
    let mut w = World::new(&["Ten to four", "Tell people"]);
    w.writes(0, "Ten to five");
    assert_eq!(w.words(), ["Ten to five", "Tell people"], "before the computer said a word");
    assert!(w.app.shows.contains(&Show::Plan(w.home)));
    let new = w.app.desk.new_step(w.home, Some(w.plan().steps[0].id), "Change the page");
    w.act();
    assert_eq!(w.words(), ["Ten to five", "Change the page", "Tell people"]);
    w.rest();
    assert_eq!(w.words(), ["Ten to five", "Change the page", "Tell people"]);
    assert_eq!(w.kept().steps[1].id, new);
    w.app.desk.start_plan(w.home);
    w.act();
    assert!(w.plan().steps.iter().all(|step| step.due));
    let sent = w.sent();
    w.app.desk.start_plan(w.home);
    w.act();
    assert_eq!(w.sent(), sent, "there is nothing more to start");
}

#[test]
fn what_i_write_while_its_computer_is_away_goes_out_once_with_the_last_words() {
    let mut w = World::new(&["Ten to four"]);
    // The list of last time is on the disk. What is written now has to get there by itself.
    w.app.flush();
    w.away();
    for words in ["Ten", "Ten to", "Ten to five"] {
        w.writes(0, words);
    }
    assert_eq!(w.words(), ["Ten to five"]);
    w.app.die();
    w.act();
    assert_eq!(w.words(), ["Ten to five"], "also after the window was gone");
    let sent = w.sent();
    w.rest();
    assert_eq!(
        (w.sent() - sent, w.kept().steps[0].words.as_str(), &*w.kept().steps[0].wishes),
        (1, "Ten to five", &[][..])
    );
}

#[test]
fn words_for_a_step_that_is_gone_come_back_into_the_box() {
    let mut w = World::new(&["Ten to four", "Tell people"]);
    w.away();
    w.writes(1, "Tell everybody, also those without the page");
    let mut plan = w.kept();
    plan.steps.remove(1);
    w.says(plan);
    assert_eq!(w.words(), ["Ten to four"]);
    let paper = w.app.desk.paper(w.home);
    assert_eq!(paper.text, "Tell everybody, also those without the page");
    assert!(w.app.notes.iter().any(|note| note.contains("in the message box")), "{:?}", w.app.notes);
}

#[test]
fn stop_goes_out_now_or_not_at_all() {
    let mut w = World::new(&["Ten to four"]);
    let stop = DoPlan::Stop { thing: w.home, step: None, seen: None };
    w.away();
    let sent = w.sent();
    w.app.desk.do_plan(stop.clone());
    w.rest();
    assert_eq!(w.sent(), sent);
    assert!(w.app.notes.iter().any(|note| note.contains("is offline")), "{:?}", w.app.notes);
    w.app.desk.do_plan(stop);
    w.rest();
    assert_eq!(w.sent(), sent + 1);
}

#[test]
fn a_step_that_waits_says_what_an_answer_sets_free() {
    let mut w = World::new(&["Ask for the hours", "Build the page", "Test it", "Tell people"]);
    let space = w.all[0].spaces()[0];
    let helper = w.all[0].thread(space, "Ask for the hours");
    let home = w.home;
    w.all[0].change(helper, |thing| thing.from = Some(home));
    let mut plan = w.kept();
    for step in &mut plan.steps[..3] {
        step.due = true;
    }
    (plan.steps[0].by, plan.steps[0].state, plan.steps[0].due) = (By::Helper(None), State::Waits, false);
    plan.steps[0].thing = Some(helper);
    w.says(plan);
    let free: Vec<_> = w.app.desk.frees(helper).iter().map(|step| step.words.clone()).collect();
    assert_eq!(free, ["Build the page", "Test it"], "the last one was not started");
    assert!(w.app.desk.frees(home).is_empty());
    assert_eq!(w.app.desk.step_of(helper).unwrap().1.words, "Ask for the hours");
}

/// The list puts first what most hangs on. The key goes by how long each waits, whatever hangs on it.
#[test]
fn the_key_goes_to_who_waited_longest_and_not_to_what_the_list_puts_first() {
    let mut w = World::new(&["Ask for the hours", "Build the page", "Test it", "Tell people"]);
    let space = w.all[0].spaces()[0];
    let asks = |w: &mut World, name: &str, from: Option<ThingId>| {
        let thing = w.all[0].thread(space, name);
        w.all[0].now += 1_000;
        w.all[0].change(thing, |it| (it.from, it.mark) = (from, Mark::Asks));
        thing
    };
    let longest = asks(&mut w, "Another session", None);
    let home = w.home;
    let helper = asks(&mut w, "Ask for the hours", Some(home));
    let mut plan = w.kept();
    plan.steps.iter_mut().for_each(|step| step.due = true);
    (plan.steps[0].by, plan.steps[0].state, plan.steps[0].due) = (By::Helper(None), State::Waits, false);
    plan.steps[0].thing = Some(helper);
    w.says(plan);
    w.rest();
    assert_eq!(w.app.desk.needs(), [Need::Asks(helper), Need::Asks(longest)]);
    let went = [(); 2].map(|()| {
        w.app.desk.run(Command::Waiting);
        w.rest();
        w.app.desk.front()
    });
    assert_eq!(went, [longest, helper].map(View::Thing));
}

#[test]
fn what_holds_up_most_comes_first_and_can_be_put_away_on_every_device() {
    let mut w = World::new(&["Ask for the hours", "Build the page", "Test it", "Tell people"]);
    let space = w.all[0].spaces()[0];
    let asks = |w: &mut World, name: &str, from: Option<ThingId>| {
        let thing = w.all[0].thread(space, name);
        w.all[0].now += 1_000;
        w.all[0].change(thing, |it| (it.from, it.mark) = (from, Mark::Asks));
        thing
    };
    // It has waited longest, and nothing waits for it.
    let other = asks(&mut w, "Another session", None);
    let home = w.home;
    let helper = asks(&mut w, "Ask for the hours", Some(home));
    let mut plan = w.kept();
    plan.steps.iter_mut().for_each(|step| step.due = true);
    (plan.steps[0].by, plan.steps[0].state, plan.steps[0].due) = (By::Helper(None), State::Waits, false);
    plan.steps[0].thing = Some(helper);
    w.app.desk.hold_needs(true);
    w.says(plan);
    let needs = |w: &World| w.app.desk.needs().to_vec();
    assert_eq!(needs(&w), [Need::Asks(other), Need::Asks(helper)], "nothing moves under the pointer");
    w.app.desk.hold_needs(false);
    w.rest();
    assert_eq!(needs(&w), [Need::Asks(helper), Need::Asks(other)]);
    assert_eq!(w.app.desk.goes_on(helper).as_deref(), Some("Then “Build the page”, “Test it” and 1 more continue"));
    assert_eq!(w.app.desk.goes_on(other), None);

    let now = w.app.desk.now();
    let until = now + 60_000;
    w.app.desk.put_off(helper, Some(until));
    w.act();
    assert_eq!(
        (needs(&w), w.app.desk.put_away()),
        (vec![Need::Asks(other)], &[(until, Need::Asks(helper))][..]),
        "at once"
    );
    assert_eq!(w.app.desk.due(), Some(until));
    w.rest();
    // The other device hears of it from the computer.
    let mut phone = App::new(1, 2);
    phone.settle(&mut w.all, &mut w.rng);
    assert_eq!(phone.desk.needs(), [Need::Asks(other)]);
    phone.now = until;
    phone.act(&mut w.all);
    assert_eq!((phone.desk.needs(), phone.desk.put_away()), (&[Need::Asks(helper), Need::Asks(other)][..], &[][..]));

    w.app.desk.put_off(helper, None);
    w.rest();
    assert_eq!(needs(&w), [Need::Asks(helper), Need::Asks(other)], "back when the person says so");
}

#[test]
fn later_is_some_hours_from_now_or_the_next_morning() {
    let at = |hour: Ms, minute: Ms| (100 * 24 * 60 + hour * 60 + minute) * 60_000;
    let here = 2 * 3_600_000;
    let mut desk = World::new(&[]).app.desk;
    desk.wall(here);
    for (now, until, name, said) in [
        (at(9, 10), at(13, 30), words::LATER_TODAY, "Later, 13:30"),
        (at(16, 59), at(21, 0), words::LATER_TODAY, "Later, 21:00"),
        (at(17, 0), at(33, 0), words::TOMORROW, "Later, tomorrow, 9:00"),
    ] {
        desk.time(now - here);
        assert_eq!(desk.later(), (until - here, name));
        assert_eq!(desk.later_until(until - here), said);
    }
}

/// A plan that opens on Friday was said to open tomorrow, and whoever came back then stood before a shut door.
#[test]
fn a_time_that_is_days_away_is_called_by_its_day() {
    let at = |day: Ms, hour: Ms| (day * 24 + hour) * 3_600_000;
    let mut desk = World::new(&[]).app.desk;
    // Tuesday, 23 December.
    desk.time(at(20_445, 17));
    for (when, said) in [
        (at(20_440, 9), "5 days ago, 9:00"),
        (at(20_444, 9), "yesterday, 9:00"),
        (at(20_445, 21), "21:00"),
        (at(20_446, 9), "tomorrow, 9:00"),
        (at(20_448, 9), "Friday, 9:00"),
        (at(20_452, 9), "30 December, 9:00"),
    ] {
        assert_eq!(desk.at_the_wall(when), said);
    }
}

#[test]
fn the_agents_own_list_can_be_taken() {
    let mut w = World::new(&[]);
    assert_eq!((w.app.desk.plan(w.home), w.app.desk.own_list(w.home)), (None, None));
    let list = |text: &str| {
        let steps = vec![nova_model::Step { text: text.into(), state: StepState::Now, at: None }];
        Body::Plan(nova_model::Plan { phases: vec![Phase { name: String::new(), steps }] })
    };
    w.all[0].add(w.home, list("Old"));
    let new = w.all[0].add(w.home, list("New"));
    w.rest();
    assert_eq!(w.app.desk.own_list(w.home).unwrap().0, new);
}

fn far(it: &Doing) -> Vec<Far> {
    it.steps.iter().map(|(far, _)| *far).collect()
}

#[test]
fn the_line_above_the_box_says_the_title_until_start_and_then_the_step_that_needs_the_person() {
    let mut world = World::new(&["Change the hours", "Change the page", "Tell the staff"]);
    let mut plan = world.kept();
    plan.title = "Open on Sundays too".into();
    world.says(plan.clone());
    let doing = world.app.desk.doing(world.home).unwrap();
    assert_eq!((&*doing.says, doing.page, far(&doing)), ("Open on Sundays too", true, vec![Far::ToCome; 3]));

    plan.steps.iter_mut().for_each(|step| step.due = true);
    plan.steps[0].state = State::Works;
    plan.steps[2].state = State::Waits;
    world.says(plan.clone());
    let doing = world.app.desk.doing(world.home).unwrap();
    assert_eq!((&*doing.says, doing.at), ("Tell the staff", 2), "not the one that works");
    assert_eq!(far(&doing), [Far::Works, Far::ToCome, Far::Waits]);

    plan.steps.iter_mut().for_each(|step| step.state = State::Done);
    world.says(plan);
    assert!(world.app.desk.doing(world.home).is_none(), "nothing to say, nothing there");
}

/// The small list over the line has seven lines, one of them for all that is done and one for how many more there are.
#[test]
fn of_many_steps_what_failed_what_runs_and_what_comes_is_near() {
    let names: Vec<String> = (0..14).map(|at| format!("Look at till {at}")).collect();
    let mut world = World::new(&names.iter().map(|it| &**it).collect::<Vec<_>>());
    let mut plan = world.kept();
    plan.steps.iter_mut().for_each(|step| step.due = true);
    world.says(plan.clone());
    let near = |world: &World| world.app.desk.doing(world.home).unwrap().near(7);
    assert_eq!(near(&world), (vec![0, 1, 2, 3, 4, 5], 8), "nothing is done, so six steps have a line");
    (plan.steps[0].state, plan.steps[2].state) = (State::Done, State::Done);
    plan.steps[1].state = State::Works;
    world.says(plan.clone());
    assert_eq!((near(&world), world.app.desk.doing(world.home).unwrap().done()), ((vec![1, 3, 4, 5, 6], 7), 2));
    // Of those that failed two, and the one that runs is there wherever it stands.
    for at in [3, 4, 5] {
        plan.steps[at].state = State::Stopped("It is locked".into());
    }
    (plan.steps[1].state, plan.steps[11].state) = (State::Done, State::Works);
    world.says(plan.clone());
    assert_eq!(near(&world), (vec![3, 4, 6, 7, 11], 6));
    // Only two that failed have a line where others need the room. What is left here has room, so nothing of it is left out.
    world.says(Plan { steps: plan.steps[2..9].to_vec(), ..plan.clone() });
    assert_eq!(near(&world), ((1..7).collect(), 0));
    // A line that says "1 more" would take the room of that one.
    plan.steps.iter_mut().take(8).for_each(|step| step.state = State::Done);
    world.says(plan);
    assert_eq!(near(&world), ((8..14).collect(), 0));
}

/// "Even though that one is done it is just like a plan": over the box stands only what goes on (125).
#[test]
fn a_plan_that_rests_says_how_much_is_left_and_not_the_name_of_a_step() {
    let mut world = World::new(&["Change the hours", "Change the page", "Tell the staff"]);
    let mut plan = world.kept();
    plan.steps.iter_mut().for_each(|step| step.due = true);
    plan.steps[0].state = State::Done;
    plan.steps[1].state = State::Works;
    world.says(plan.clone());
    assert_eq!(world.app.desk.doing(world.home).unwrap().says, "Change the page", "it is at work");

    plan.steps[1].state = State::Done;
    plan.steps[2].due = false;
    world.says(plan.clone());
    let doing = world.app.desk.doing(world.home).unwrap();
    assert_eq!((&*doing.says, doing.heard()), ("1 step left", "1 step left, a plan of 3 steps".into()));
    plan.steps[1].state = State::Todo;
    plan.steps[1].due = false;
    world.says(plan.clone());
    assert_eq!(world.app.desk.doing(world.home).unwrap().says, "2 steps left");

    plan.steps[1].state = State::Stopped("No page".into());
    world.says(plan);
    assert_eq!(world.app.desk.doing(world.home).unwrap().says, "Change the page", "what stopped has its name");
}

fn list(states: &[StepState]) -> Body {
    let step =
        |(at, state): (usize, &StepState)| nova_model::Step { text: format!("Step {at}"), state: *state, at: None };
    let steps = states.iter().enumerate().map(step).collect();
    Body::Plan(nova_model::Plan { phases: vec![Phase { name: String::new(), steps }] })
}

/// The line goes with the last tick, also while the agent still writes its answer. The list itself is kept.
#[test]
fn a_list_of_which_all_is_done_is_no_longer_what_goes_on() {
    let mut world = World::new(&[]);
    world.all[0].change(world.home, |it| it.mark = Mark::Working { work: Work::Think });
    for (states, there) in [
        ([StepState::Done, StepState::Now], true),
        ([StepState::Done, StepState::Todo], true),
        ([StepState::Done, StepState::Done], false),
    ] {
        world.all[0].add(world.home, list(&states));
        world.rest();
        let (doing, kept) = (world.app.desk.doing(world.home), world.app.desk.list_of(world.home));
        assert_eq!(doing.is_some(), there, "{states:?}");
        assert_eq!(kept.unwrap().steps.len(), 2, "{states:?}");
    }
}

#[test]
fn a_step_says_in_plain_words_what_holds_it_and_what_came_of_it() {
    let mut world = World::new(&["Change the hours", "Change the page", "Tell the staff", "Check it all"]);
    let mut plan = world.kept();
    let ids: Vec<StepId> = plan.steps.iter().map(|step| step.id).collect();
    let says = |world: &World| (0..4).map(|at| world.app.desk.step_says(world.plan(), at)).collect::<Vec<_>>();
    assert_eq!(says(&world), [None, None, None, None], "that one comes after the other is how one reads it");

    plan.steps[2].needs = Some(vec![]);
    plan.steps[3].needs = Some(vec![ids[1], ids[2]]);
    world.says(plan.clone());
    let after = "After “Change the page” and “Tell the staff”";
    assert_eq!(says(&world), [None, None, Some("Starts right away".into()), Some(after.into())]);
    plan.steps[1].needs = Some(vec![]);
    world.says(plan.clone());
    let same = || Some("At the same time".to_string());
    assert_eq!(says(&world)[..3], [None, same(), same()], "as the one above");
    plan.steps[1].needs = None;

    plan.steps.iter_mut().for_each(|step| (step.due, step.by) = (true, By::Helper(None)));
    plan.steps[0].state = State::Done;
    plan.steps[0].came = "Sunday 10 to 16".into();
    plan.steps[1].state = State::Works;
    world.says(plan.clone());
    let same = "After “Change the page”, which uses the same folder";
    let now = says(&world);
    assert_eq!(now[0].as_deref(), Some("Sunday 10 to 16"));
    assert_eq!((now[2].as_deref(), now[3].as_deref()), (Some(same), Some(after)));

    plan.steps[1].then = Some(Then::Stop);
    world.says(plan.clone());
    assert_eq!(says(&world)[1].as_deref(), Some("Stopping"));
    plan.steps[1].then = Some(Then::Again);
    world.says(plan.clone());
    assert_eq!(says(&world)[1].as_deref(), Some("Stopping, then restarting"));
    plan.steps[1].then = None;
    plan.steps[1].state = State::Stopped("The page is locked".into());
    (plan.together, plan.at_once) = (true, 1);
    plan.steps[3].state = State::Works;
    world.says(plan);
    let now = says(&world);
    assert_eq!(now[1].as_deref(), Some("The page is locked"));
    assert_eq!(now[2].as_deref(), Some("Next, when a slot is free"));
}

/// The window and the phone draw these lines. Which there are, and what each press does, is decided once.
#[test]
fn under_a_step_stands_all_that_can_be_said_and_done_about_it() {
    let mut world = World::new(&["Change the hours", "Ring the bell"]);
    let mut plan = world.kept();
    let (home, helper) = (world.home, ThingId(world.all[0].id()));
    let id = plan.steps[0].id;
    let last = |came: &str| plans::Past { thing: Some(helper), words: "Change the hours".into(), came: came.into() };
    plan.steps[0].state = State::Stopped("The page is locked".into());
    plan.steps[0].before = vec![last("No answer")];
    plan.steps[0].wishes = vec![Wish { what: What::Gone, from: None }];
    plan.steps[1].wishes = vec![Wish { what: What::New, from: Some(helper) }];
    world.says(plan.clone());
    let lines = |world: &World, at| world.app.desk.under(world.plan(), at);
    let short = |all: &[Under]| all.iter().map(|it| (it.of, it.says.clone(), it.acts.len())).collect::<Vec<_>>();
    let wish = |step, what: What, take| DoPlan::Wish { thing: home, step, what, take };
    let again = DoPlan::Again { thing: home, step: id, times: 1 };

    let all = lines(&world, 0);
    let past = ("past", "Tried once before: No answer".to_string(), 0);
    let gone = ("wish", "Also edited on another device: remove this step".to_string(), 2);
    assert_eq!(short(&all), [gone.clone(), ("now", "The page is locked".into(), 1), past.clone()]);
    assert_eq!(all[0].acts, [("Use it", wish(id, What::Gone, true)), ("Discard", wish(id, What::Gone, false))]);
    assert_eq!((&all[1].acts[..], all[2].to), (&[("Retry", again.clone())][..], Some(helper)));

    let all = lines(&world, 1);
    assert_eq!(short(&all), [("wish", "Proposed".to_string(), 2)], "of what is only proposed nothing else is said");
    assert_eq!(all[0].acts[0].1, wish(plan.steps[1].id, What::New, true));

    // It was tried with other words: then these can be tried, or whoever is at it can be told.
    (plan.steps[0].old, plan.steps[0].thing) = (Some("Change the days".into()), Some(helper));
    world.says(plan);
    let all = lines(&world, 0);
    let old = ("old", "Tried with the earlier text: Change the days".to_string(), 2);
    assert_eq!(short(&all), [gone, ("now", "The page is locked".into(), 0), old, past], "one word to try it again");
    assert_eq!(all[2].acts, [("Send a message", DoPlan::Tell { thing: home, step: id }), ("Retry", again)]);
}

/// The rest waits for the step that stopped, so nobody is at work and somebody has to look: the key leads there.
#[test]
fn the_key_leads_to_a_plan_that_stands_still_and_no_longer_once_it_goes_on() {
    let mut world = World::new(&["Change the hours", "Ring the bell"]);
    let mut plan = world.kept();
    let home = world.home;
    let space = world.app.desk.thing(home).unwrap().workspace;
    let other = world.all[0].thread(space, "Two ovens");
    plan.steps.iter_mut().for_each(|step| step.due = true);
    plan.steps[0].thing = Some(home);
    plan.steps[0].state = State::Works;
    world.says(plan.clone());
    world.app.desk.go(View::Thing(other));
    world.rest();
    assert_eq!(world.app.desk.key_leads(), None, "it is at work");

    plan.steps[0].state = State::Stopped("The page is locked".into());
    world.says(plan.clone());
    world.all[0].change(home, |it| it.mark = Mark::Stopped);
    world.rest();
    assert_eq!(world.app.desk.key_leads(), Some(Leads::On(1)));
    world.app.desk.run(Command::Waiting);
    assert_eq!(world.app.desk.front(), View::Thing(home));

    world.app.desk.go(View::Thing(other));
    plan.steps[0].state = State::Works;
    world.says(plan);
    world.rest();
    assert_eq!(world.app.desk.key_leads(), None);
}

/// At the limit of its agent a step says when that opens, and offers nothing that would only meet it again. Once it is open
/// one can have it again. What is done keeps what came of it, whatever its session waits for now.
#[test]
fn a_step_at_a_limit_says_when_it_opens_and_what_is_done_keeps_its_words() {
    let mut world = World::new(&["Change the hours", "Ring the bell"]);
    let mut plan = world.kept();
    let (home, now) = (world.home, world.all[0].now);
    plan.steps.iter_mut().for_each(|step| step.thing = Some(home));
    (plan.steps[0].state, plan.steps[0].came) = (State::Done, "Sunday 10 to 16".into());
    plan.steps[1].state = State::Stopped(nova_model::plans::AT_LIMIT.into());
    world.says(plan.clone());
    let limit = |until| Some(AtLimit { until: Some(until) });
    world.all[0].change(home, |it| (it.mark, it.limit) = (Mark::Stopped, limit(now + 3_600_000)));
    world.rest();
    let lines = |world: &World, at| {
        let it = world.app.desk.under(world.plan(), at).remove(0);
        (it.says, it.acts.into_iter().map(|it| it.0).collect::<Vec<_>>())
    };
    assert_eq!(lines(&world, 0), ("Sunday 10 to 16".into(), vec![]));
    let (says, acts) = lines(&world, 1);
    assert!(says.starts_with("Limit resets at "), "{says}");
    assert!(acts.is_empty(), "it would only meet the limit again: {acts:?}");
    let doing = world.app.desk.doing(home).unwrap();
    assert!(doing.heard().ends_with("waiting for the plan limit to reset"), "{}", doing.heard());

    world.all[0].change(home, |it| it.limit = limit(now - 1));
    world.rest();
    assert_eq!(lines(&world, 1), ("The agent's plan limit is reached.".into(), vec!["Retry"]));

    // Another session met the limit, and the next step waits for it as well.
    plan.steps[1].state = State::Works;
    world.says(plan);
    let waits = |it: &mut Thing| {
        (it.mark, it.waits, it.limit) = (Mark::Working { work: Work::Think }, true, limit(now + 3_600_000));
    };
    world.all[0].change(home, waits);
    world.rest();
    assert_eq!(lines(&world, 0), ("Sunday 10 to 16".into(), vec![]));
    assert!(lines(&world, 1).0.starts_with("Limit resets at "));
}

/// With the next message it was only a line over the box. Put aside it waits there, and opened again it is whole.
#[test]
fn a_plan_that_was_put_aside_waits_behind_the_next_message_too() {
    for aside in [false, true] {
        let mut world = World::new(&["List the prices", "Link the list"]);
        let home = world.home;
        let did = Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Plan,
            thing: Some(home),
            name: "Prices".into(),
            no: None,
            picture: None,
            set: None,
            said: None,
        });
        world.all[0].add(home, did);
        world.rest();
        let plan = AtBox::Plan(world.plan().version());
        let says = |world: &mut World, text: &str| {
            world.app.desk.typed(home, text);
            world.app.desk.send(home, None);
            world.act();
            world.rest();
        };
        let is = |world: &World| {
            let desk = &world.app.desk;
            (desk.plan_comes(home).is_some(), desk.is_put_aside(home, AtBox::Plan(world.plan().version())))
        };
        world.app.desk.puts_aside(home, &[plan], aside);
        says(&mut world, "And the prices?");
        assert_eq!(is(&world), (aside, aside));
        world.app.desk.puts_aside(home, &[plan], false);
        assert_eq!(is(&world), (aside, false), "opened it stands there whole");
        says(&mut world, "Never mind.");
        assert_eq!(is(&world), (false, false), "{aside}: who writes on past an open one is done with it");
        world.app.desk.puts_aside(home, &[plan], true);
        for (settled, there) in [(true, false), (false, true)] {
            world.app.desk.settle(home, settled);
            world.act();
            world.rest();
            assert_eq!(is(&world).0, there, "settled: {settled}");
        }
        world.writes(0, "List all prices");
        assert!(!is(&world).1, "what is written in it makes it another one, and nobody has seen that");
    }
}

/// It stood beside the talk by itself and over the box as well. Now it is at the box, once, as the last word of its agent,
/// and its page comes when one wants to change it.
#[test]
fn a_plan_that_waits_for_start_comes_at_the_box_until_the_talk_goes_on() {
    let mut world = World::new(&["List the prices", "Link the list"]);
    let home = world.home;
    let comes = |world: &World| world.app.desk.plan_comes(home).is_some();
    let beside = |world: &World| world.app.desk.tab().unwrap().panes().iter().any(|p| p.view == View::Plan(home));
    assert!(!comes(&world), "the person wrote it on its page");
    let did = |no: Option<&str>| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Plan,
            thing: Some(home),
            name: "Prices".into(),
            no: no.map(Into::into),
            picture: None,
            set: None,
            said: None,
        })
    };
    let writes = |world: &mut World, body| {
        world.all[0].add(home, body);
        world.rest();
    };
    writes(&mut world, did(Some("Step 1 has no words.")));
    assert!(!comes(&world), "one that was refused is none");
    writes(&mut world, did(None));
    writes(&mut world, Body::Words { text: "There it is.".into(), done: true });
    assert_eq!((comes(&world), beside(&world), world.app.desk.front()), (true, false, View::Thing(home)));
    let said = |by| {
        Body::Said(Said {
            by,
            text: "Later".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    writes(&mut world, said(Who::Agent(ThingId::new())));
    assert!(comes(&world), "another agent does not put it away");
    writes(&mut world, said(Who::Me));
    assert!(!comes(&world), "the person went on with something else");
    writes(&mut world, did(None));
    assert!(comes(&world), "it was written again");
    world.app.desk.start_plan(home);
    assert!(!comes(&world), "in the moment of the press");
}

/// Agents write whole paragraphs. Each place that names a step has its few words, and no mark of Markdown.
#[test]
fn a_step_has_one_short_name_wherever_it_is_named() {
    let long = "Add the web counter (`counter/serve.mjs`) beside `desk` (Rust `till-core`) inside `/srv/bakery/tills/bench/` and compare the two of them with the same orders.";
    let mut world = World::new(&[long, "Tell the staff"]);
    let mut plan = world.kept();
    plan.steps.iter_mut().for_each(|step| step.due = true);
    plan.steps[0].state = State::Works;
    plan.steps[1].needs = Some(vec![plan.steps[0].id]);
    plan.steps[1].wishes =
        vec![Wish { what: What::Words { words: "Tell `everybody`".into(), done_when: None }, from: None }];
    world.says(plan);
    let desk = &world.app.desk;
    assert_eq!(desk.doing(world.home).unwrap().says, "Add the web counter beside desk inside bench");
    assert_eq!(
        desk.doing(world.home).unwrap().heard(),
        "Add the web counter beside desk inside bench, step 1 of 2, running"
    );
    let said: Vec<_> = desk.under(world.plan(), 1).into_iter().map(|it| it.says).collect();
    assert_eq!(
        said,
        [
            "Also edited on another device: Tell everybody",
            "After \u{201c}Add the web counter beside desk inside bench\u{201d}"
        ]
    );
}

#[test]
fn a_plan_can_be_stopped_as_long_as_a_step_is_at_work() {
    let mut plan = Plan::new(ThingId::new(), 1);
    plan.steps = vec![plans::Step::new(StepId::new(), "Open the shop")];
    assert!(!nova_desk::goes(&plan));
    // The computer takes away that it is due when it begins.
    for (state, due, goes) in [
        (State::Todo, true, true),
        (State::Works, false, true),
        (State::Waits, false, true),
        (State::Done, false, false),
        (State::Stopped("You stopped it.".into()), false, false),
    ] {
        (plan.steps[0].state, plan.steps[0].due) = (state.clone(), due);
        assert_eq!(nova_desk::goes(&plan), goes, "{state:?}");
    }
}

#[test]
fn a_step_on_another_computer_says_where() {
    let world = World::new(&["Open the shop"]);
    let step = |on: Option<&str>, folder: &str| {
        let mut step = plans::Step::new(StepId::new(), "Count");
        (step.by, step.folder) = (plans::By::Helper(None), folder.into());
        step.on = on.map(|name| plans::Elsewhere { host: nova_model::HostId::new(), name: name.into() });
        step
    };
    let it = world.app.desk.plan(world.home).unwrap().clone();
    let says = |step| world.app.desk.step_by(&it, &step);
    assert_eq!(says(step(None, "")), ["A helper", "A helper"]);
    assert_eq!(says(step(Some("Mac mini"), "")), ["A helper on Mac mini", "A helper on Mac mini"]);
    let whole = ["A helper in api on Mac mini", "A helper in /srv/shop/api on Mac mini"];
    assert_eq!(says(step(Some("Mac mini"), "/srv/shop/api")), whole);
}

/// What the box offers: the person has not put it away.
fn offers(app: &App, home: ThingId) -> bool {
    app.desk.plan(home).is_some_and(|it| it.waits() && !app.desk.is_put_off(it))
}

/// It counted in the window where it was pressed, and the other computer went on asking.
#[test]
fn a_plan_that_was_put_away_is_so_everywhere_also_for_who_was_away() {
    let mut w = World::new(&["Measure", "Compare"]);
    let home = w.home;
    let mut other = App::new(1, 2);
    other.settle(&mut w.all, &mut w.rng);
    let rev = w.kept().rev;
    assert!(offers(&w.app, home) && offers(&other, home));

    // Nobody is told anything while its computer is away, and the window can go meanwhile.
    w.app.flush();
    w.away();
    let version = w.app.desk.put_plan_off(home).unwrap();
    w.act();
    assert!(!offers(&w.app, home), "at once");
    w.app.die();
    w.act();
    assert!(!offers(&w.app, home), "also after the window was gone");
    other.settle(&mut w.all, &mut w.rng);
    assert!(offers(&other, home), "nobody could know");
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    assert!(!offers(&w.app, home) && !offers(&other, home));
    assert_eq!(w.kept().rev, rev, "a window of 0.0.10 knows by this number what was put away in it");

    other.desk.plan_back(home, version);
    other.settle(&mut w.all, &mut w.rng);
    w.rest();
    assert!(offers(&w.app, home) && offers(&other, home), "Undo counts everywhere, too");

    w.app.desk.put_plan_off(home);
    w.rest();
    w.writes(0, "Measure twice");
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    assert!(offers(&w.app, home) && offers(&other, home), "what was changed is offered again");
}

/// The list of a computer was written down only when that one went or the window closed. After a crash the window offered
/// what was put away an hour before, until that computer answered, and with one that was off for as long as it was off.
#[test]
fn a_window_that_was_killed_offers_no_plan_that_was_put_away_before() {
    let mut w = World::new(&["Measure", "Compare"]);
    let home = w.home;
    let mut other = App::new(1, 2);
    other.settle(&mut w.all, &mut w.rng);
    w.rest();
    (w.app.flush(), other.flush());
    let version = w.app.desk.put_plan_off(home).unwrap();
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    // Nobody waits for the second within which the rest is written: the press itself is gone from the disk with the answer.
    for app in [&mut w.app, &mut other] {
        app.die();
        assert!(app.desk.plan(home).is_some_and(Plan::waits), "the plan is known without its computer");
        assert!(!offers(app, home), "and it was put away");
    }

    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    w.app.desk.plan_back(home, version);
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    for app in [&mut w.app, &mut other] {
        app.die();
        assert!(offers(app, home), "so is Undo");
    }

    // Whoever was away when that was pressed heard of it while it came back, which is another way in.
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    other.cut(&mut w.all, 0);
    other.act(&mut w.all);
    other.flush();
    w.app.desk.put_plan_off(home).unwrap();
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    assert!(!offers(&other, home));
    other.die();
    assert!(!offers(&other, home), "it is on the disk, too");
}

/// Whoever comes back with a press about an old version hides nothing that they have not seen.
#[test]
fn a_late_dismiss_leaves_a_newer_plan_and_one_that_was_started_alone() {
    let mut w = World::new(&["Measure", "Compare"]);
    let home = w.home;
    w.away();
    w.app.desk.put_plan_off(home);
    w.act();
    let mut newer = w.kept();
    newer.steps[0].words = "Measure on both".into();
    w.says(newer);
    assert!(offers(&w.app, home), "{:?}", w.plan());

    for start_first in [true, false] {
        let mut w = World::new(&["Measure", "Compare"]);
        let home = w.home;
        let mut other = App::new(1, 2);
        other.settle(&mut w.all, &mut w.rng);
        w.app.desk.start_plan(home);
        other.desk.put_plan_off(home);
        let (first, second) = if start_first { (&mut w.app, &mut other) } else { (&mut other, &mut w.app) };
        first.settle(&mut w.all, &mut w.rng);
        second.settle(&mut w.all, &mut w.rng);
        w.rest();
        other.settle(&mut w.all, &mut w.rng);
        let it = w.kept();
        assert_eq!((it.begun(), it.starts), (true, 1), "Start wins, first: {start_first}");
        assert!(!w.app.desk.is_put_off(&it) && !other.desk.is_put_off(&it));
        assert!(w.app.notes.is_empty() && other.notes.is_empty(), "{:?} {:?}", w.app.notes, other.notes);
    }
}

/// A computer with 0.0.10 cannot keep it. The window does, as it did, and nobody hears of a fault.
#[test]
fn a_computer_that_is_too_old_leaves_it_to_the_window() {
    let mut w = World::new(&["Measure"]);
    let (home, rev) = (w.home, w.kept().rev);
    w.all[0].old = true;
    w.app.desk.put_plan_off(home);
    w.rest();
    assert_eq!(w.app.desk.take_off_only_here(), [(home, rev)]);
    assert_eq!(w.app.desk.take_off_only_here(), []);
    let version = w.app.desk.put_plan_off(home).unwrap();
    w.app.desk.plan_back(home, version);
    w.rest();
    assert_eq!(w.app.desk.take_off_only_here(), [], "it was taken back before its computer answered");
    assert!(offers(&w.app, home) && w.app.notes.is_empty(), "{:?}", w.app.notes);
}

/// At the right side of its talk it is as narrow as the window lets it be, until something else comes there. The keyboard stays
/// with the talk.
#[test]
fn a_plan_beside_its_talk_takes_little_room_and_the_next_one_follows() {
    let mut world = World::new(&["Change the hours", "Change the page"]);
    let home = world.home;
    let share = |world: &World| world.app.desk.tab().unwrap().dividers()[0].share;
    assert!(!world.app.desk.wants_plan(home), "nobody put one there");
    world.app.desk.plan_beside(home);
    assert_eq!((world.app.desk.front(), share(&world)), (View::Thing(home), 0.9));
    let side = world.app.desk.tab().unwrap().pane_of(View::Plan(home)).unwrap();
    world.app.desk.open_tool(side, Opens::Page);
    assert_eq!(share(&world), 0.54, "a page has the room of one");

    // One that waits for Start stands at the box. The next one that goes on comes by itself.
    let space = world.all[0].spaces()[0];
    let next = world.all[0].thread(space, "Tell the staff");
    let mut plan = Plan::new(next, 1);
    plan.steps = vec![plans::Step::new(StepId(world.all[0].id()), "Write it")];
    world.says(plan.clone());
    world.app.desk.go(View::Thing(next));
    world.rest();
    assert!(world.app.desk.plans_follow() && !world.app.desk.wants_plan(next));
    plan.steps[0].due = true;
    world.says(plan);
    assert!(world.app.desk.wants_plan(next));
    world.app.desk.plan_follows(next);
    assert!(!world.app.desk.wants_plan(next), "it is there");
    assert_eq!(world.app.desk.front(), View::Thing(next));
    world.app.desk.shut_tool(View::Plan(next));
    assert!(!world.app.desk.plans_follow() && !world.app.desk.wants_plan(next), "closed, and it stays so");
}
