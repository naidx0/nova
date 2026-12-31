//! Each plan press gets its own page. Verify the effect in storage as well as its receipt.
use crate::{Result, catalog::Verb, check::Book, issue, storefront::Ready};
use nova_desk::Desk;
use nova_model::{
    Body, How, PlanId, Row, StepId, ThingId,
    plans::{By, DoPlan, Set, State, What},
};

const OPEN: &str = "say Open";
const CLOSED: &str = "say Closed";

pub fn prepare(desk: &mut Desk, thing: ThingId, verb: Verb) -> Option<DoPlan> {
    use Verb::*;
    if verb == PlanTake {
        desk.typed(thing, "plan Check, Polish");
        desk.send(thing, Some(How::Next));
        return None;
    }
    let first = desk.new_step(thing, None, if verb == PlanStop { "wait" } else { OPEN });
    let step = if verb == StepAfter { desk.new_step(thing, Some(first), CLOSED) } else { first };
    let change = |set| DoPlan::Step { thing, step, set };
    let edit = |was: &str| change(Set::Words { was: was.into(), words: CLOSED.into() });
    Some(match verb {
        PlanTitle => DoPlan::Title { thing, title: "Sunday".into() },
        PlanWhy => DoPlan::Why { thing, why: "Open the shop".into(), was: String::new() },
        PlanRules => DoPlan::Rules { thing, at_once: 2, together: true },
        PlanStart => return None, // The wire sends the unbound press from an older window.
        PlanBegin => desk.plan(thing)?.start(),
        PlanStop => {
            desk.start_plan(thing);
            DoPlan::Stop { thing, step: Some(step), seen: None }
        }
        PlanRemove => DoPlan::Remove { thing },
        PlanKeep => {
            desk.do_plan(DoPlan::Remove { thing });
            DoPlan::Keep { thing }
        }
        PlanPutOff => DoPlan::PutOff { thing, version: desk.plan(thing)?.version(), away: true },
        PlanAgain => {
            desk.do_plan(change(Set::Done));
            DoPlan::Again { thing, step, times: 0 }
        }
        PlanTell => {
            desk.start_plan(thing);
            DoPlan::Tell { thing, step }
        }
        PlanWish => {
            desk.do_plan(edit("say Earlier"));
            DoPlan::Wish { thing, step, what: What::Words { words: CLOSED.into(), done_when: None }, take: true }
        }
        StepNew => {
            DoPlan::Step { thing, step: StepId::new(), set: Set::New { words: CLOSED.into(), after: Some(first) } }
        }
        StepWords => edit(OPEN),
        StepDoneWhen => change(Set::DoneWhen { words: "The hours are up".into(), was: String::new() }),
        StepNeeds => change(Set::Needs(Some(vec![]))),
        StepBy => change(Set::By(By::Helper(None))),
        StepFolder => change(Set::Folder("shop".into())),
        StepAfter => change(Set::After(None)),
        StepDone => change(Set::Done),
        StepGone => change(Set::Gone),
        _ => unreachable!("a plan press"),
    })
}

pub fn finish(ready: &mut Ready, thing: ThingId, book: &Book, desk: &mut Desk) -> Result<()> {
    if let Some(DoPlan::Tell { step, .. }) = ready.plan {
        let set = Set::Words { was: OPEN.into(), words: CLOSED.into() };
        desk.do_plan(DoPlan::Step { thing, step, set });
    } else {
        let list = book
            .items
            .iter()
            .find(|i| i.thing == thing && matches!(i.body, Body::Plan(_)))
            .ok_or_else(|| issue("setup", "the agent gave no list to turn into a plan"))?
            .id;
        ready.plan = Some(DoPlan::Take { thing, list });
    }
    Ok(())
}

pub fn check(press: &DoPlan, book: &Book) -> Result<()> {
    let thing = press.thing();
    let Some(Row::Plan(plan)) = book.rows.get(&PlanId::of(thing).0) else {
        return Err(issue("plan", "the saved plan is missing"));
    };
    let held = match press {
        DoPlan::Take { .. } => {
            plan.steps.len() == 2
                && plan.steps[0].words == "Check"
                && plan.steps[0].state == State::Done
                && plan.steps[1].words == "Polish"
        }
        DoPlan::Title { title, .. } => plan.title == *title,
        DoPlan::Why { why, .. } => plan.why == *why,
        DoPlan::Rules { at_once, together, .. } => (plan.at_once, plan.together) == (*at_once, *together),
        DoPlan::Begin { .. } => plan.starts == 1 && plan.over(),
        DoPlan::Start { .. } => false,
        DoPlan::Stop { .. } => plan.starts == 1 && !plan.at_work() && plan.steps.iter().all(|s| !s.due),
        DoPlan::Remove { .. } => plan.gone && plan.blank(),
        DoPlan::Keep { .. } => !plan.blank() && plan.steps.len() == 1,
        DoPlan::PutOff { .. } => {
            matches!(book.rows.get(&thing.0), Some(Row::Thing(home)) if plan.is_put_off(home)) && plan.waits()
        }
        DoPlan::Again { step, .. } => plan.step(*step).is_some_and(|s| s.before.len() == 1 && s.state == State::Done),
        DoPlan::Tell { step, .. } => {
            plan.step(*step).is_some_and(|s| s.words == CLOSED && s.old.is_none())
                && book
                    .items
                    .iter()
                    .filter(|i| i.thing == thing && matches!(&i.body,Body::Said(words) if words.text.ends_with(CLOSED)))
                    .count()
                    == 1
        }
        DoPlan::Wish { step, .. } => plan.step(*step).is_some_and(|s| s.words == CLOSED && s.wishes.is_empty()),
        DoPlan::Step { step, set: Set::Gone, .. } => plan.step(*step).is_none(),
        DoPlan::Step { step, set, .. } => plan.step(*step).is_some_and(|s| match set {
            Set::New { words, .. } => s.words == *words && plan.steps.len() == 2 && plan.steps[1].id == *step,
            Set::Words { words, .. } => s.words == *words && s.wishes.is_empty(),
            Set::DoneWhen { words, .. } => s.done_when == *words,
            Set::Needs(ids) => s.needs == *ids,
            Set::By(by) => s.by == *by,
            Set::Folder(folder) => s.folder == *folder,
            Set::After(_) => plan.steps[0].id == *step,
            Set::Done => s.state == State::Done,
            Set::Gone => false,
        }),
    };
    if !held {
        return Err(issue("plan", format!("the saved plan differs after {:?}", Verb::doplan(press))));
    }
    Ok(())
}
