//! A question, a failure and a correction each leave two other jobs waiting.
use super::{all, began, change};
use crate::{
    Result,
    check::Book,
    finger, issue,
    world::{GUEST, PHONE, World},
};
use nova_desk::{Far, Need};
use nova_model::{
    Answer, AskId, AskState, Body,
    plans::{DoPlan, Plan, Set, State},
};
use serde_json::json;

const QUESTION: &str = "When do we close?";
const CLOSED: &str = "The shop is closed";
const NEW: &str = "say We close at five";

pub(super) async fn run(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&1) {
        return Ok(());
    }
    let home = plan.thing;
    let ask = json!({"question":QUESTION,"answers":["Four","Five"]});
    let text = match case {
        "retry" | "past" => format!("fail {CLOSED}"),
        "tell" | "quiet" => "wait\nsay Four".into(),
        _ => format!("tool ask {ask}\nsay Hours confirmed"),
    };
    change(world, 1, plan, &text)?;
    let editor = &mut world.players[1];
    let set = Set::Needs(Some(vec![plan.steps[0].id]));
    editor.desk.do_plan(DoPlan::Step { thing: home, step: plan.steps[1].id, set });
    editor.flush("")?;
    world.pass(5_000).await?;
    let ready = all(world, home)?;
    if ready.steps[0].words != text || ready.needs(1) != [ready.steps[0].id] {
        return Err(issue("plan", "the hours or the order changed before starting"));
    }
    let starter = &mut world.players[2];
    starter.desk.start_plan(home);
    starter.flush("")?;
    let question = matches!(case, "answer" | "other");
    if question {
        // A tool request crosses a process boundary. Give it real time to start.
        tokio::time::resume();
        let heard = world
            .prepare(10_000, "the helper did not ask", |w| {
                w.players[0].desk.plan(home).is_some_and(|p| p.steps[0].state == State::Waits)
            })
            .await;
        tokio::time::pause();
        heard?;
    }
    world.pass(5_000).await?;
    let started = all(world, home)?;
    if began(world, &started)? != [1, 0, 0]
        || started.steps[1..].iter().any(|s| s.state != State::Todo || s.thing.is_some())
    {
        return Err(issue("plan", "work began before the hours were ready"));
    }
    let helper = started.steps[0].thing.ok_or_else(|| issue("plan", "no helper for the hours"))?;
    for reader in &world.players[..GUEST] {
        let Some((page, step)) = reader.desk.step_of(helper) else {
            return Err(issue("plan", "no way back from the helper to its step"));
        };
        if page.thing != home || step.id != started.steps[0].id {
            return Err(issue("plan", "the helper leads to the wrong step"));
        }
    }
    match case {
        "retry" | "past" => retry(world, &started, case, actions, tell).await,
        "tell" | "quiet" => correct(world, &started, case, actions, tell).await,
        _ => answer(world, &started, case, actions, tell).await,
    }
}

fn waiting(world: &mut World, plan: &Plan) -> Result<AskId> {
    let step = &plan.steps[0];
    let helper = step.thing.expect("checked helper");
    if step.state != State::Waits {
        return Err(issue("plan", "the hours no longer wait for the person"));
    }
    for p in &world.players[..GUEST] {
        if p.desk.needs() != [Need::Asks(helper)]
            || !p.desk.doing(plan.thing).is_some_and(|d| d.page && d.at == 0 && d.steps[0].0 == Far::Waits)
        {
            return Err(issue("plan", format!("window {} lost the wait or the progress line", p.who)));
        }
    }
    let book = Book::read(&world.hosts[0])?;
    let open: Vec<_> = book
        .items
        .iter()
        .filter_map(|i| match &i.body {
            Body::Ask(q) if q.state == AskState::Open && i.thing == helper && q.text == QUESTION => Some(q.id),
            _ => None,
        })
        .collect();
    let [ask] = open.as_slice() else {
        return Err(issue("plan", "expected one open question on the helper"));
    };
    let cards = finger::cards(&mut world.players[PHONE])?;
    if !matches!(cards.as_slice(), [c] if c["at"] == finger::at(Need::Asks(helper)) && c["card"]["title"] == QUESTION && finger::answers(c, false) == ["Four", "Five"])
    {
        return Err(issue("inbox", "the question did not reach the phone intact"));
    }
    Ok(*ask)
}

async fn answer(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let ask = waiting(world, plan)?;
    if tell {
        println!("1 question, 2 steps behind it");
    }
    if actions.contains(&2) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        let after = all(world, plan.thing)?;
        if waiting(world, &after)? != ask {
            return Err(issue("plan", "the question changed identity after restart"));
        }
    }
    if !actions.contains(&3) {
        return Ok(());
    }
    let helper = plan.steps[0].thing.expect("checked helper");
    world.asleep = Some(1);
    let phone = &mut world.players[PHONE];
    let card = finger::cards(phone)?.remove(0);
    let said = if case == "other" { "Four" } else { "Five" };
    let cmd = finger::command(&card, said)?;
    finger::press(phone, &cmd).ok_or_else(|| issue("inbox", "cannot answer from the phone"))?;
    if !matches!(&*finger::chose(phone), [it] if it["title"] == QUESTION && it["chose"] == said) {
        return Err(issue("inbox", "the phone does not say what was chosen"));
    }
    phone.flush("")?;
    world.pass(90_000).await?;
    world.asleep = None;
    world.pass(5_000).await?;
    let done = all(world, plan.thing)?;
    let phone = &mut world.players[PHONE];
    let book = Book::read(&world.hosts[0])?;
    let state = book.items.iter().find_map(|i| match &i.body {
        Body::Ask(q) if q.id == ask => Some(&q.state),
        _ => None,
    });
    if state != Some(&AskState::Answered(Answer::Picked(vec![1]))) {
        return Err(issue("plan", "wrong choice for the hours"));
    }
    if finger::press(phone, &cmd).is_some() {
        return Err(issue("doubled", "the old question still takes answers"));
    }
    if !done.over() || began(world, &done)? != [1, 1, 1] || done.steps[0].thing != Some(helper) {
        return Err(issue("plan", "the answer did not release both waiting steps exactly once"));
    }
    if actions.contains(&2) && done.steps[0].came != "The answer: Five" {
        return Err(issue("plan", "the restarted helper did not get the answer"));
    }
    if world.players.iter().any(|p| !p.desk.needs().is_empty()) || !finger::cards(&mut world.players[PHONE])?.is_empty()
    {
        return Err(issue("plan", "the question came back after wake"));
    }
    if actions.contains(&4) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        if all(world, plan.thing)? != done
            || began(world, &done)? != [1, 1, 1]
            || world.players.iter().any(|p| !p.desk.needs().is_empty())
        {
            return Err(issue("plan", "the answer changed after restart"));
        }
    }
    if tell {
        println!("Five answered once, 3 done, 0 waits after wake");
    }
    Ok(())
}

async fn retry(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let step = &plan.steps[0];
    let home = plan.thing;
    if step.state != State::Stopped(CLOSED.into())
        || world.players[..GUEST].iter().any(|p| p.desk.step_says(plan, 0).as_deref() != Some(CLOSED))
    {
        return Err(issue("plan", "the reason for stopping is missing"));
    }
    if !actions.contains(&2) {
        return Ok(());
    }
    change(world, 2, plan, NEW)?;
    world.pass(5_000).await?;
    let edited = all(world, home)?;
    if edited.steps[0].old.as_deref() != Some(step.words.as_str()) {
        return Err(issue("plan", "the first set of words is gone before retrying"));
    }
    if !actions.contains(&3) {
        return Ok(());
    }
    let other = &mut world.players[1];
    other.desk.step_again(home, step.id);
    other.flush("")?;
    world.pass(5_000).await?;
    if actions.contains(&4) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
    }
    let mut done = all(world, home)?;
    if !done.over()
        || began(world, &done)? != [2, 1, 1]
        || done.steps[0].thing == step.thing
        || done.steps[0].came != "We close at five"
    {
        return Err(issue("plan", "the retry did not run exactly once in its own thread"));
    }
    if case == "past" {
        done.steps[0].before.clear();
    }
    if !matches!(done.steps[0].before.as_slice(),[old] if old.thing==step.thing && old.words==step.words && old.came==CLOSED)
    {
        return Err(issue("plan", "the retry lost the previous attempt"));
    }
    if world.players.iter().any(|p| !p.desk.needs().is_empty()) {
        return Err(issue("inbox", "the retry left the old decision open"));
    }
    if tell {
        println!("1 stopped, 2 held, 1 retry, 3 done");
    }
    Ok(())
}

async fn correct(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let step = &plan.steps[0];
    let helper = step.thing.expect("checked helper");
    let home = plan.thing;
    let heard = |w: &World| -> Result<usize> {
        let book = Book::read(&w.hosts[0])?;
        Ok(book.talk(helper).iter().filter(|(user, s)| *user && s.ends_with(NEW)).count())
    };
    if step.state != State::Works {
        return Err(issue("plan", "the helper did not start the original work"));
    }
    if !actions.contains(&2) {
        return Ok(());
    }
    change(world, 2, plan, NEW)?;
    world.pass(5_000).await?;
    let edit = all(world, home)?;
    if edit.steps[0].old.as_deref() != Some(step.words.as_str()) || edit.steps[0].words != NEW || heard(world)? != 0 {
        return Err(issue("plan", "changing the page changed the running request before Tell"));
    }
    if !actions.contains(&3) {
        return Ok(());
    }
    if case != "quiet" {
        let other = &mut world.players[1];
        other.desk.do_plan(DoPlan::Tell { thing: home, step: step.id });
        other.flush("")?;
    }
    world.pass(5_000).await?;
    let told = all(world, home)?;
    if heard(world)? != 1 || told.steps[0].old.is_some() {
        return Err(issue("plan", "the helper did not get the correction exactly once"));
    }
    if !actions.contains(&4) {
        return Ok(());
    }
    let owner = &mut world.players[0];
    owner.desk.do_plan(DoPlan::Stop { thing: home, step: None, seen: None });
    owner.flush("")?;
    world.pass(5_000).await?;
    let stopped = all(world, home)?;
    if stopped.at_work() || stopped.steps.iter().any(|s| s.due) || !matches!(stopped.steps[0].state, State::Stopped(_))
    {
        return Err(issue("plan", "a step is still at work after Stop"));
    }
    world.hosts[0].restart(0).await?;
    world.pass(5_000).await?;
    if all(world, home)? != stopped || began(world, &stopped)? != [1, 0, 0] || heard(world)? != 1 {
        return Err(issue("plan", "a stopped plan started again"));
    }
    if tell {
        println!("old words kept, 1 correction delivered, 0 helpers left running");
    }
    Ok(())
}
