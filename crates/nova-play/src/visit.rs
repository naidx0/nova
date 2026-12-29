//! Share the middle of a working day. Old orders and the closing note belong
//! only to the shop. Check the invitation, the guest's open screen and the bytes.
use crate::{
    Result,
    check::{self, Book},
    clock, company,
    guest::{PRIVATE, PUBLIC, VISITOR},
    issue, play,
    world::{GUEST, Paired, World},
};
use nova_desk::View;
use nova_model::{
    How, RoomId, Row, ThingId,
    rooms::{May, See},
};
use std::sync::atomic::Ordering;

fn say(world: &mut World, who: usize, thing: ThingId, text: &str) -> Result<()> {
    let writer = &mut world.players[who];
    writer.desk.go(View::Thing(thing));
    writer.desk.typed(thing, text);
    writer.desk.send(thing, Some(How::Next));
    writer.flush("")
}

fn alone(world: &World, thing: ThingId, expected: &[String]) -> Result<()> {
    world.guest_seen.check()?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    let Some(Row::Room(room)) = books[0].rows.get(&RoomId::of(thing).0) else {
        return Err(issue("room", "the owner's room is missing"));
    };
    if !room.alone() {
        return Err(issue("room", "the owner still has a guest"));
    }
    let talk = books[0].talk(thing);
    if !talk.iter().filter_map(|(said, text)| said.then_some(text)).eq(expected) {
        return Err(issue("room", "the store lost, repeated or reordered a line"));
    }
    for owner in &world.players[..GUEST] {
        check::received(owner, &books)?;
        if owner.desk.room(thing) != Some(room) || check::view(&owner.desk, thing) != talk {
            return Err(issue("room", format!("window {} differs on the visit", owner.who)));
        }
    }
    let visitor = &world.players[GUEST];
    check::receipts(visitor, &books)?;
    if visitor.here() {
        return Err(issue("room", "the guest still sees Here after the visit ended"));
    }
    Ok(())
}

async fn visit(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    play::begin(world).await?;
    let thing = world.work[0].thread;
    let mut words = vec![];
    if actions.contains(&0) {
        let old = format!("say morning {PRIVATE}");
        say(world, 0, thing, &old)?;
        world.pass(2_000).await?;
        words.push(old);
    }
    // Controls share too much history, or leave the visit open through the closing note.
    let see = if case == "before" { See::All } else { See::FromNow };
    company::invite(world, thing, May::Read, see, "").await?;
    world.guest_seen.check()?;
    if !check::view(&world.players[GUEST].desk, thing).is_empty() {
        return Err(issue("room", "the guest can see earlier orders"));
    }
    if actions.contains(&1) {
        say(world, 2, thing, PUBLIC)?;
        world.pass(5_000).await?;
        words.push(PUBLIC.into());
        if world.guest_seen.public.load(Ordering::Relaxed) == 0
            || check::view(&world.players[GUEST].desk, thing) != [(true, PUBLIC.to_owned())]
        {
            return Err(issue("room", "the guest did not see exactly the public line"));
        }
    }
    let asleep = case == "sleep";
    if asleep {
        world.net.cut();
        world.asleep = Some(GUEST);
    }
    if case == "leave" {
        world.players[GUEST].desk.leave_room(thing);
        world.players[GUEST].flush("")?;
    } else if case != "after" || !actions.contains(&2) {
        let owner = &mut world.players[if asleep { 0 } else { 1 }];
        owner.desk.end_guest(thing, VISITOR);
        owner.flush("")?;
    }
    world.pass(1_000).await?;
    if actions.contains(&2) {
        let last = format!("say evening {PRIVATE}");
        say(world, 0, thing, &last)?;
        words.push(last);
    }
    if asleep {
        world.pass(90_000).await?;
        world.net.restore();
        world.asleep = None;
    }
    world.pass(5_000).await?;
    alone(world, thing, &words)?;
    if actions.contains(&3) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        alone(world, thing, &words)?;
    }
    if tell && actions.len() == 4 {
        println!("1 public line, 0 private lines, 0 guests after restart");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let result = visit(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
