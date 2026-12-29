//! One owner on four screens, one guest on a fifth screen and three independent hosts.
use crate::{
    Result,
    catalog::Verb,
    check, guest, issue,
    play::{Step, begin, make},
    tab,
    weather::Weather,
    world::{GUEST, PHONE, Paired, World},
};
use nova_desk::View;
use nova_model::{
    Act, ActId, Do, How, Kind, ThingId, Up,
    rooms::{DoRoom, May, See},
};
use rand::{SeedableRng, rngs::SmallRng, seq::SliceRandom};
use serde_json::json;

pub const FAULTS: [&str; 8] = ["lost", "doubled", "stale", "hole", "guest", "writers", "wait", "returned"];

pub fn steps(seed: u64) -> Vec<Step> {
    use Verb::*;
    let mut deck = [
        (0, Say),
        (1, Say),
        (GUEST, Say),
        (PHONE, PhoneSend),
        (GUEST, RoomName),
        (0, Rename),
        (1, Rename),
        (0, Remember),
        (0, Delete),
        (2, MakeWorkspace),
    ];
    deck.shuffle(&mut SmallRng::seed_from_u64(seed));
    deck.into_iter().enumerate().map(|(index, (who, verb))| Step { index, who, home: 0, verb }).collect()
}

pub async fn room(world: &mut World, fault: &str) -> Result<ThingId> {
    begin(world).await?;
    let owner = &mut world.players[0];
    let project = world.work[0].project;
    let kind = Kind::Thread { pick: None };
    make(&mut owner.desk, project, kind.clone(), guest::PRIVATE);
    let thing = make(&mut owner.desk, project, kind, "Shared work");
    owner.flush("")?;
    invite(world, thing, May::Ask, See::FromNow, fault).await?;
    Ok(thing)
}

pub async fn invite(world: &mut World, thing: ThingId, may: May, see: See, fault: &str) -> Result<()> {
    let act = Act::Room(DoRoom::Invite { workspace: false, thing, guest: guest::VISITOR, may, see });
    world.players[0].send(0, Up::Do(Do { id: ActId::new(), act }), "")?;
    world.pass(1_000).await?;
    world.join_room(thing, fault).await?;
    for player in &mut world.players {
        if player.desk.room(thing).is_none() {
            return Err(issue("setup", format!("window {} did not get the room", player.who)));
        }
        if player.who == PHONE {
            if !tab::act(&mut player.desk, &json!({"action":"open","thread":thing}).to_string()) {
                return Err(issue("setup", "the phone could not open the room"));
            }
        } else {
            player.desk.go(View::Thing(thing));
        }
        player.flush("")?;
    }
    // Retain the original warm-up. A slow reader may still be on its first round trip.
    world.pass(500).await?;
    world
        .prepare(4_500, "a window could not open the room in five seconds", |world| {
            world.players.iter().all(|p| p.desk.around(thing).loaded)
        })
        .await?;
    for player in &mut world.players {
        player.presses.clear();
        player.writes.clear();
    }
    world.fault = fault.into();
    Ok(())
}

fn press(world: &mut World, step: Step, thing: ThingId) -> Result<()> {
    let player = &mut world.players[step.who];
    let desk = &mut player.desk;
    let work = world.work[0];
    match step.verb {
        Verb::Say => {
            desk.typed(thing, &step.words());
            desk.send(thing, Some(How::Next));
        }
        Verb::PhoneSend => {
            let edit = json!({"action":"edit","thread":thing,"text":step.words()});
            let send = json!({"action":"send","thread":thing,"text":step.words()});
            if !tab::act(desk, &edit.to_string()) || !tab::act(desk, &send.to_string()) {
                return Err(issue("press", "phone could not send to the room"));
            }
        }
        Verb::RoomName => desk.call_me(thing, guest::PUBLIC),
        Verb::Rename => desk.rename(work.thread, &format!("Writer {}", step.index)),
        Verb::Remember => {
            desk.remember(0, "No delivery on Sundays", None);
        }
        Verb::MakeWorkspace => {
            desk.make_project(0, "Winter", None);
        }
        Verb::Delete => desk.delete(work.page),
        other => return Err(issue("setup", format!("unexpected room press {other:?}"))),
    }
    player.flush(&world.fault)
}

async fn play(world: &mut World, steps: &[Step], fault: &str, voices: bool, day: Weather) -> Result<()> {
    let thing = room(world, fault).await?;
    day.start(world);
    for step in steps {
        press(world, *step, thing)?;
        world.pass(35).await?;
    }
    day.settle(world).await?;
    check::company(world, steps, thing).await?;
    if voices {
        check::authors(world, steps, thing)?;
    }
    Ok(())
}

pub async fn run(paired: &Paired, seed: u64, steps: &[Step], fault: &str, voices: bool, day: Weather) -> Result<()> {
    let mut world = World::with_day(paired, seed, day.line()).await?;
    let result = play(&mut world, steps, fault, voices, day).await;
    world.close().await;
    result
}
