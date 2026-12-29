//! A person changes what an agent proposed. Follow the same page on all the desks,
//! its durable copy, the helpers that actually heard it and what they sent on.
mod follow;
mod power;
use crate::{
    Result,
    check::{self, Book},
    clock, company, guest, issue, play, setup,
    world::{GUEST, Paired, World},
};
use nova_desk::{Far, View};
use nova_model::{
    Act, Body, How, Mark, PlanId, Row, ThingId,
    plans::{DoPlan, Plan, Set, State, What},
    tools,
};
use serde_json::json;
use std::collections::BTreeSet;

const FOUR: &str = "sleep 1200\nsay The shop closes at four";
const FIVE: &str = "sleep 1200\nsay The shop closes at five";
const PAGE: &str = "sleep 1200\nsay The page is built";
const CHECK: &str = "say Checked";

async fn write(world: &mut World, home: ThingId) -> Result<()> {
    let words = json!({"title":"Open on Sundays","why":format!("More time for {}",guest::PRIVATE),"steps":[
        {"words":FOUR,"helper":true,"needs":[],"folder":"hours"},
        {"words":PAGE,"helper":true,"needs":[],"folder":"page"},
        {"words":CHECK,"helper":true,"needs":[1,2]},
    ]});
    let owner = &mut world.players[0];
    owner.desk.go(View::Thing(home));
    owner.desk.typed(home, &format!("tool plan {words}"));
    owner.desk.send(home, Some(How::Next));
    owner.flush("")?;
    tokio::time::resume();
    let written = world
        .prepare(10_000, "the agent did not offer the plan", |w| {
            let desk = &w.players[0].desk;
            desk.plan(home).is_some() && desk.thing(home).is_some_and(|t| matches!(t.mark, Mark::Fresh | Mark::Seen))
        })
        .await;
    tokio::time::pause();
    written?;
    world.pass(5_000).await
}

fn saved(book: &Book, home: ThingId) -> Result<&Plan> {
    match book.rows.get(&PlanId::of(home).0) {
        Some(Row::Plan(p)) if p.steps.len() == 3 => Ok(p),
        _ => Err(issue("plan", "the saved page is missing a step")),
    }
}

fn all(world: &World, home: ThingId) -> Result<Plan> {
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    let plan = saved(&books[0], home)?;
    for p in &world.players {
        check::received(p, &books)?;
        let expected = (p.who != GUEST).then_some(plan);
        if p.desk.plan(home) != expected {
            return Err(issue("plan", format!("window {} has the wrong plan", p.who)));
        }
    }
    world.guest_seen.check()?;
    Ok(plan.clone())
}

fn change(world: &mut World, who: usize, plan: &Plan, words: &str) -> Result<()> {
    let first = &plan.steps[0];
    let set = Set::Words { words: words.into(), was: first.words.clone() };
    let editor = &mut world.players[who];
    editor.desk.do_plan(DoPlan::Step { thing: plan.thing, step: first.id, set });
    editor.flush("")
}

async fn apart(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    world.net.cut();
    let mut wanted = BTreeSet::new();
    for (i, words) in ["say Close at five", "say Close at six", "say Close at seven"].into_iter().enumerate() {
        if !actions.contains(&(i + 1)) || (i == 2 && case != "three") {
            continue;
        }
        if case != "unsent" || i != 1 {
            change(world, (i + 1) % 3, plan, words)?;
        }
        wanted.insert(words.to_string());
    }
    world.pass(250).await?;
    world.net.restore();
    world.pass(5_000).await?;
    if actions.contains(&4) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
    }
    let after = all(world, plan.thing)?;
    if wanted.is_empty() {
        return Ok(());
    }
    // all() checked each sent id against both the desk receipt and the acts table.
    // Now prove every edit was in those sends, including the one that no longer shows.
    let mut sent: Vec<_> = world
        .players
        .iter()
        .flat_map(|p| p.sent.values())
        .filter_map(|(host, act)| match act {
            Act::Plan(DoPlan::Step { thing, step, set: Set::Words { words, was } })
                if *host == 0 && *thing == plan.thing && *step == plan.steps[0].id && *was == plan.steps[0].words =>
            {
                Some(words)
            }
            _ => None,
        })
        .collect();
    sent.sort();
    if !sent.iter().copied().eq(wanted.iter()) {
        return Err(issue("press", "an edit never reached its host link"));
    }
    let step = &after.steps[0];
    let mut found = BTreeSet::from([step.words.clone()]);
    found.extend(step.wishes.iter().filter_map(|wish| match &wish.what {
        What::Words { words, .. } => Some(words.clone()),
        _ => None,
    }));
    if case == "lose" {
        found.pop_first();
    }
    if tell {
        let when = if actions.contains(&4) { "after restart" } else { "after reconnect" };
        let papers = world.players[..GUEST].iter().filter(|p| !p.desk.paper(plan.thing).text.is_empty()).count();
        println!("{} edits accepted, {papers} drafts, {} earlier attempts", sent.len(), step.before.len());
        println!("{} different edits, {} still available {when}", wanted.len(), found.len());
    }
    if found != wanted {
        return Err(issue("plan", "an edit disappeared from the plan and its proposed changes"));
    }
    Ok(())
}

fn began(world: &World, plan: &Plan) -> Result<Vec<usize>> {
    let log = std::fs::read_to_string(world.hosts[0].dir.path().join("turns")).map_err(setup)?;
    Ok(plan
        .steps
        .iter()
        .map(|s| {
            let start = format!("began {}", tools::short(s.id.0));
            log.lines().filter(|l| *l == start).count()
        })
        .collect())
}

fn complete(world: &World, plan: &Plan, approved: &str) -> Result<Vec<usize>> {
    let book = Book::read(&world.hosts[0])?;
    let helpers = book
        .rows
        .values()
        .filter_map(|r| match r {
            Row::Thing(t) if t.from == Some(plan.thing) => Some(t.id),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    if helpers.len() != 3 || plan.starts != 1 || !plan.over() {
        return Err(issue("plan", "one Start did not finish three distinct helpers"));
    }
    let mut given = BTreeSet::new();
    for (step, wanted) in plan.steps.iter().zip([approved, PAGE, CHECK]) {
        let id = step.thing.ok_or_else(|| issue("plan", "a helper has no thread"))?;
        given.insert(id);
        let messages: Vec<_> = book
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Said(s) if i.thing == id => Some(s.text.as_str()),
                _ => None,
            })
            .collect();
        if messages != [wanted] {
            return Err(issue("plan", "helper got different words from the approved page"));
        }
        let came = wanted.rsplit_once("say ").expect("reply in script").1;
        if step.came != came || !book.talk(id).contains(&(false, came.into())) {
            return Err(issue("plan", "the result differs from the helper's reply"));
        }
    }
    let starts = began(world, plan)?;
    if given != helpers || starts != [1, 1, 1] {
        return Err(issue("plan", "each helper must begin exactly once"));
    }
    let log = std::fs::read_to_string(world.hosts[0].dir.path().join("turns")).map_err(setup)?;
    if !log.lines().any(|l| {
        l.starts_with("say This is step 3") && l.contains(&plan.steps[0].came) && l.contains(&plan.steps[1].came)
    }) {
        return Err(issue("plan", "the checks did not get both earlier results"));
    }
    Ok(starts)
}

async fn shop(world: &mut World, plan: &Plan, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let home = plan.thing;
    let edited = actions.contains(&1);
    let approved = if edited { FIVE } else { FOUR };
    if edited {
        change(world, 1, plan, FIVE)?;
        world.pass(5_000).await?;
    }
    let ready = all(world, home)?;
    if ready.steps[0].words != approved || ready.begun() || began(world, &ready)? != [0, 0, 0] {
        return Err(issue("plan", "the approved words did not reach every desk before Start"));
    }
    // Simulate a stale copy of the page reaching the agent after approval.
    if case == "old" && edited {
        change(world, 0, &ready, FOUR)?;
        world.pass(1_000).await?;
    }
    let mut count = 0;
    world.net.cut();
    for who in [1, 2] {
        if !actions.contains(&(who + 1)) {
            continue;
        }
        let p = &mut world.players[who];
        let before = p.presses.len();
        p.desk.start_plan(home);
        p.flush("")?;
        if !p.presses[before..].contains(&(0, crate::catalog::Verb::PlanBegin)) {
            return Err(issue("press", "Start did not leave the computer"));
        }
        count += 1;
    }
    world.pass(100).await?;
    world.net.restore();
    if count == 0 {
        world.pass(5_000).await?;
        return Ok(());
    }
    world.pass(700).await?;
    let book = Book::read(&world.hosts[0])?;
    let busy = saved(&book, home)?;
    if !busy.steps.iter().map(|s| &s.state).eq([&State::Works, &State::Works, &State::Todo])
        || began(world, busy)? != [1, 1, 0]
    {
        return Err(issue("plan", "the independent steps did not run together before the checks"));
    }
    for player in &world.players[..GUEST] {
        let line = player.desk.doing(home).ok_or_else(|| issue("plan", "the progress line is missing"))?;
        if !line.page || !line.steps.iter().map(|s| s.0).eq([Far::Works, Far::Works, Far::ToCome]) {
            return Err(issue("plan", "the progress line differs from the work in flight"));
        }
    }
    if tell {
        println!("2 ready together, 1 held for both");
    }
    world.pass(4_300).await?;
    let done = all(world, home)?;
    let starts = complete(world, &done, approved)?;
    if actions.contains(&4) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        let after = all(world, home)?;
        if after != done || complete(world, &after, approved)? != starts {
            return Err(issue("plan", "a finished plan changed on restart"));
        }
    }
    if tell {
        let hour = if edited { "five" } else { "four" };
        println!("{count} presses, 3 helpers, starts {starts:?}, closes at {hour}");
    }
    Ok(())
}

async fn day(world: &mut World, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    company::room(world, "clean").await?;
    let home = world.work[0].thread;
    write(world, home).await?;
    let plan = all(world, home)?;
    if plan.title != "Open on Sundays"
        || !plan.steps.iter().map(|s| s.words.as_str()).eq([FOUR, PAGE, CHECK])
        || plan.begun()
    {
        return Err(issue("plan", "the agent's proposal differs from the request"));
    }
    match case {
        "power" | "again" => power::run(world, &plan, seed, case, actions, tell).await,
        "answer" | "other" | "retry" | "past" | "tell" | "quiet" => {
            follow::run(world, &plan, case, actions, tell).await
        }
        "two" | "three" | "lose" | "unsent" => apart(world, &plan, case, actions, tell).await,
        _ => shop(world, &plan, case, actions, tell).await,
    }
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    clock(async {
        let mut world = World::open(paired, seed, play::clear(), true).await?;
        let result = day(&mut world, seed, case, actions, tell).await;
        world.close().await;
        result
    })
}
