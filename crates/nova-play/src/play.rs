use crate::{
    Result,
    catalog::Verb,
    check, issue,
    net::{Day, Router},
    world::{Paired, Work, World},
};
use nova_desk::{Desk, Strip, View};
use nova_model::{How, Kind, Profile, ThingId, WorkspaceId};
use rand::{RngExt, SeedableRng, rngs::SmallRng, seq::SliceRandom};
use std::time::Duration;

pub fn clear() -> Day {
    Day {
        delay: 8,
        loss: 0,
        rate: 1_000_000_000,
        break_for: Duration::from_secs(3),
        router: [Router::NoUdp; 2],
        relay: Some(10),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub index: usize,
    pub who: usize,
    pub home: usize,
    pub verb: Verb,
}

pub fn steps(seed: u64) -> Vec<Step> {
    use Verb::*;
    let mut random = SmallRng::seed_from_u64(seed);
    let mut deck = [MakeWorkspace, RenameWorkspace, CloseWorkspace, Make, Rename, Move, Went, Settle, Say, Remember];
    let mut all = vec![];
    for round in 0..2 {
        deck.shuffle(&mut random);
        for verb in deck {
            let who = if verb == Say { round } else { random.random_range(0..2) };
            let home = if verb == Say { 1 - who } else { random.random_range(0..2) };
            all.push(Step { index: all.len(), who, home, verb });
        }
    }
    all
}

pub fn make(desk: &mut Desk, project: WorkspaceId, kind: Kind, name: &str) -> ThingId {
    let id = desk.new_tab(Strip::Agent);
    desk.choose_project(id, project);
    desk.start(id, kind, name);
    id
}

pub async fn begin(world: &mut World) -> Result<()> {
    for (home, player) in world.players.iter_mut().enumerate() {
        let desk = &mut player.desk;
        let project = desk.make_project(home, "Shop", None);
        let other = desk.make_project(home, "Notes", None);
        let thread = make(desk, project, Kind::Thread { pick: None }, "Receipt");
        let page = make(desk, project, Kind::Page { url: "about:blank".into(), profile: Profile::Mine }, "Preview");
        world.work.push(Work { project, other, thread, page });
        player.flush("")?;
    }
    world.pass(1_000).await?;
    // Over a distant line it takes more than one round trip, and the computer can have more to do besides.
    for _ in 0..20 {
        let has =
            |desk: &Desk| world.work.iter().all(|w| [w.thread, w.page].iter().all(|it| desk.thing(*it).is_some()));
        if world.players.iter().all(|it| has(&it.desk)) {
            break;
        }
        world.pass(1_000).await?;
    }
    for (who, player) in world.players.iter_mut().enumerate() {
        if world.work.iter().any(|w| player.desk.thing(w.thread).is_none() || player.desk.thing(w.page).is_none()) {
            return Err(issue("setup", format!("window {who} did not receive the shared work")));
        }
        player.desk.go(View::Thing(world.work[(who + 1) % world.work.len()].thread));
        player.flush("")?;
        player.presses.clear();
    }
    world.pass(500).await
}

impl Step {
    pub fn words(self) -> String {
        format!("say keep 雨 word-{}", self.index)
    }

    fn press(self, world: &mut World) -> Result<()> {
        let Self { who, home, verb, index } = self;
        let Work { project, other, thread, page } = world.work[home];
        let player = &mut world.players[who];
        let desk = &mut player.desk;
        desk.time(1_750_000_000_000 + index as i64 * 35);
        let name = format!("Order {index}");
        match verb {
            Verb::MakeWorkspace => {
                desk.make_project(home, &name, None);
            }
            Verb::RenameWorkspace => desk.rename_project(project, &name),
            Verb::CloseWorkspace => desk.close_project(other, index.is_multiple_of(2)),
            Verb::Make => {
                make(desk, project, Kind::Thread { pick: None }, &name);
            }
            Verb::Rename => desk.rename(thread, &name),
            Verb::Move => desk.move_to(thread, if index.is_multiple_of(2) { project } else { other }),
            Verb::Went => desk.went(page, &format!("https://example.invalid/{index}"), &name),
            Verb::Settle => desk.settle(thread, index.is_multiple_of(2)),
            Verb::Say => {
                desk.go(View::Thing(thread));
                desk.typed(thread, &self.words());
                desk.send(thread, Some(How::Next));
            }
            Verb::Remember => {
                desk.remember(home, &name, None);
            }
            other => return Err(issue("setup", format!("{other:?} is outside the two-host day"))),
        }
        player.flush(&world.fault)
    }
}

async fn play(world: &mut World, steps: &[Step], fault: &str) -> Result<()> {
    begin(world).await?;
    world.fault = fault.into();
    let before = world.net.count().dropped;
    world.net.cut();
    for step in steps {
        step.press(world)?;
        world.pass(35).await?;
    }
    for (who, player) in world.players.iter_mut().enumerate() {
        player.desk.go(View::Thing(world.work[(who + 1) % world.work.len()].thread));
        player.flush(fault)?;
    }
    world.pass(80).await?;
    if steps.iter().any(|s| s.who != s.home) && world.net.count().dropped == before {
        return Err(issue("setup", "no packet crossed the cut"));
    }
    world.net.restore();
    world.pass(5_000).await?;
    check::after(world, steps).await
}

pub async fn run(paired: &Paired, seed: u64, steps: &[Step], fault: &str) -> Result<()> {
    let mut world = World::new(paired, seed).await?;
    let result = play(&mut world, steps, fault).await;
    world.close().await;
    result
}
