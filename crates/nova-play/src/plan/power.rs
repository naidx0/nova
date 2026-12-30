//! Start from a laptop and the phone Desk while the road is cut. The page does
//! not yet offer Start. Vary exactly when the owning engine dies after reconnect.
use super::{all, began};
use crate::{
    Result,
    catalog::Verb,
    check::Book,
    issue,
    world::{PHONE, World},
};
use nova_model::{Body, Row, Why, plans::Plan};
use std::collections::BTreeSet;

fn offset(seed: u64) -> u64 {
    // Over 200 successive seeds, cover delivery, two running steps and the join.
    let at = (seed / 10) % 20;
    match seed % 10 {
        n @ 0..=4 => 20 * n + at,
        5 => 150 + at * 50,
        n @ 6..=8 => 1190 + (n - 6) * 20 + at,
        _ => 1300 + at * 25,
    }
}

pub(super) async fn run(
    world: &mut World,
    plan: &Plan,
    seed: u64,
    case: &str,
    actions: &[usize],
    tell: bool,
) -> Result<()> {
    let home = plan.thing;
    world.net.cut();
    let mut presses = 0;
    for (at, who) in [(1, 1), (2, PHONE)] {
        if !actions.contains(&at) {
            continue;
        }
        let player = &mut world.players[who];
        let before = player.presses.len();
        player.desk.start_plan(home);
        player.flush("")?;
        if !player.presses[before..].contains(&(0, Verb::PlanBegin)) {
            return Err(issue("press", "Start did not leave its desk"));
        }
        presses += 1;
    }
    world.pass(100).await?;
    world.net.restore();
    let delay = offset(seed);
    world.pass(delay).await?;
    let mut restarts = 0;
    if actions.contains(&3) {
        let before = began(world, plan)?;
        world.hosts[0].restart(0).await?;
        restarts = 1;
        if tell {
            println!("restart at {delay}ms, starts before {before:?}");
        }
    }
    world.pass(5_000).await?;
    let done = all(world, home)?;
    if presses == 0 {
        if done.begun() || began(world, &done)? != [0, 0, 0] {
            return Err(issue("plan", "work began without a press"));
        }
        return Ok(());
    }
    if actions.contains(&4) && case == "again" {
        let owner = &mut world.players[0];
        owner.desk.step_again(home, done.steps[0].id);
        owner.flush("")?;
        world.pass(5_000).await?;
    }
    let starts = began(world, &done)?;
    if starts.iter().any(|n| *n > 1) {
        return Err(issue("plan", "the engine ran a helper more than once"));
    }
    if done.starts != 1 || starts != [1, 1, 1] || !done.over() {
        if tell {
            println!("starts {starts:?} states {:?}", done.steps.iter().map(|s| &s.state).collect::<Vec<_>>());
        }
        return Err(issue("plan", "a step did not finish after the interruption"));
    }
    let book = Book::read(&world.hosts[0])?;
    let helpers = book
        .rows
        .values()
        .filter_map(|r| match r {
            Row::Thing(t) if t.from == Some(home) => Some(t.id),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for (s, wanted) in done.steps.iter().zip(&plan.steps) {
        let id = s.thing.ok_or_else(|| issue("plan", "the step lost its helper"))?;
        seen.insert(id);
        let mut cut = 0;
        let mut original = 0;
        let mut resumed = 0;
        let mut words = vec![];
        for item in book.items.iter().filter(|i| i.thing == id) {
            match &item.body {
                Body::Ended(end) if end.why == Why::CutOff => cut += 1,
                Body::Said(m) if m.text == wanted.words => original += 1,
                Body::Said(m) if m.text == "Go on where you stopped." && cut > resumed => resumed += 1,
                Body::Said(_) => return Err(issue("plan", "the resumed helper got an unexpected message")),
                Body::Words { text, .. } => words.push(text),
                _ => {}
            }
        }
        if original != 1 || resumed != cut || cut > restarts || words.last().is_none_or(|text| **text != s.came) {
            return Err(issue("plan", "the finished step does not match its helper's saved talk"));
        }
    }
    if seen.len() != 3 || helpers != seen {
        return Err(issue("plan", "there are extra or missing helper threads after a restart"));
    }
    if tell {
        println!("{restarts} restart, {presses} presses, starts {starts:?}");
    }
    Ok(())
}
