//! The main agent is one key away. What does the same key bring back at a
//! different desk, where the first connection is to its own engine?
use crate::{
    Result,
    check::{self, Book},
    clock, issue, play,
    world::{Paired, World},
};
use nova_desk::{Command, View};
use nova_model::How;

async fn handoff(world: &mut World, case: &str, tell: bool) -> Result<()> {
    play::begin(world).await?;
    let writer = &mut world.players[0];
    let ordinary = case == "thread";
    if ordinary {
        writer.desk.go(View::Thing(world.work[0].thread));
    } else {
        writer.desk.run(Command::Nova);
    }
    let original = writer.desk.front().thing().ok_or_else(|| issue("setup", "no talk at the first desk"))?;
    let reply = "The sign is ready for Sunday";
    let message = format!("say {reply}");
    writer.desk.typed(original, &message);
    writer.desk.send(original, Some(How::Next));
    writer.flush("")?;
    world.pass(5_000).await?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    check::received(&world.players[0], &books)?;
    // The main key can choose a different engine even for the first talk.
    // Exactly one computer should own it. Find that one before reading its words.
    let owners: Vec<_> =
        books.iter().enumerate().filter_map(|(i, b)| b.rows.contains_key(&original.0).then_some(i)).collect();
    let &[home] = owners.as_slice() else {
        return Err(issue("handoff", "the talk must belong to exactly one computer"));
    };
    let talk = books[home].talk(original);
    if talk != [(true, message), (false, reply.into())] || check::view(&world.players[0].desk, original) != talk {
        return Err(issue("setup", "the first desk did not finish the talk"));
    }
    // No shared Saved map or final save. Link the local engine first, as app::init does.
    let other = if home == 2 && case != "hole" { 1 } else { 2 };
    let first = if case == "same" { home } else { other };
    world.fresh_window(other, first).await?;
    if tell {
        println!("talk on {home}, new desk {other}, first link {first}");
    }
    world.pass(5_000).await?;
    if case == "hole" {
        world.fault = "hole".into();
    }
    let reader = &mut world.players[other];
    if reader.desk.thing(original).is_none() {
        return Err(issue("handoff", "the original talk is absent from the new desk's rows"));
    }
    if ordinary || matches!(case, "direct" | "hole") {
        reader.desk.go(View::Thing(original));
    } else {
        reader.desk.run(Command::Nova);
    }
    reader.flush("")?;
    world.pass(5_000).await?;
    let reader = &world.players[other];
    check::received(reader, &books)?;
    let opened = reader.desk.front().thing().ok_or_else(|| issue("handoff", "no talk on the other computer"))?;
    let seen = check::view(&reader.desk, opened);
    if tell {
        println!(
            "original row present=true same thread={} saved lines={} opened lines={}",
            opened == original,
            talk.len(),
            seen.len()
        );
    }
    if opened != original {
        return Err(issue("handoff", "the Nova key opened a different talk on the other computer"));
    }
    if !reader.desk.around(opened).loaded || seen != talk {
        return Err(issue("handoff", "the new desk missed part of the talk"));
    }
    if tell {
        println!("same talk, 1 request, 1 reply");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if actions.is_empty() {
        return Ok(());
    }
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let result = handoff(&mut world, case, tell).await;
        world.close().await;
        result
    })
}
