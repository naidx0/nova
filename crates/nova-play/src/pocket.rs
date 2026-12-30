//! In a tunnel. Read the last complete page, then queue a message at each
//! of two cold starts. Nobody borrows another desk's saved rows.
use crate::{
    Result,
    check::{self, Book},
    clock, company, issue, tab,
    world::{GUEST, PHONE, Paired, Player, World},
};
use nova_model::{How, ThingId};
use serde_json::{Value, json};

const FIRST: &str = "The sign is up 雨";
const HOME: &str = "The shop is open";
const ONE: &str = "Bring the flowers";
const TWO: &str = "Bring the bread";

pub fn write(player: &mut Player, thing: ThingId, words: &str) -> Result<()> {
    if player.who == PHONE {
        for action in ["edit", "send"] {
            let press = json!({"action":action,"thread":thing,"text":words});
            if !tab::act(&mut player.desk, &press.to_string()) {
                return Err(issue("pocket", "the phone declined a line in its open box"));
            }
        }
    } else {
        player.desk.typed(thing, words);
        player.desk.send(thing, Some(How::Next));
    }
    player.flush("")
}

pub fn lines(screen: &Value) -> Result<Vec<&str>> {
    let rows = screen["rows"].as_array().ok_or_else(|| issue("pocket", "no messages on the page"))?;
    Ok(rows.iter().filter_map(|r| r["text"].as_str()).collect())
}

fn cold(world: &World, cache: &mut Vec<u8>, expected: &[&str], case: &str, tell: bool) -> Result<()> {
    let (mut screen, changed) = tab::whole_with_saved(&world.players[PHONE].desk, cache);
    if case == "live" {
        screen["reach"] = json!("Here");
    }
    if tell {
        println!("cold saved={} reach={} rows={}", screen["saved"], screen["reach"], lines(&screen)?.len());
    }
    if changed || screen["saved"] != true {
        return Err(issue("pocket", "no copy of the finished conversation on the cold phone"));
    }
    if screen["reach"] == "Here" {
        return Err(issue("pocket", "a saved page is marked live"));
    }
    if lines(&screen)? != expected {
        return Err(issue("pocket", format!("offline expected {expected:?}, got {:?}", lines(&screen)?)));
    }
    let by = &screen["rows"][0]["by"];
    if (by == "you") == (case == "guest") {
        return Err(issue("author", format!("saved page credits the first line to {by}")));
    }
    Ok(())
}

async fn trip(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let t = company::room(world, "clean").await?;
    let first = if case == "guest" { GUEST } else { 0 };
    write(&mut world.players[first], t, FIRST)?;
    world.pass(5_000).await?;
    let mut cache = vec![];
    let (live, saved) = tab::whole_with_saved(&world.players[PHONE].desk, &mut cache);
    if !saved || cache.is_empty() || live["reach"] != "Here" || lines(&live)? != [FIRST] {
        return Err(issue("setup", "the first live page was not saved"));
    }
    world.net.cut();
    if case == "drop" {
        cache.clear();
    }
    let mut expected = vec![FIRST];
    let mut offline = expected.clone();
    if actions.contains(&1) {
        write(&mut world.players[0], t, HOME)?;
        expected.push(HOME);
    }
    for (action, words) in [(2, ONE), (3, TWO)] {
        if action == 3 && !actions.contains(&3) {
            continue;
        }
        world.restart_window(PHONE).await?;
        cold(world, &mut cache, &offline, case, tell)?;
        if actions.contains(&action) {
            write(&mut world.players[PHONE], t, words)?;
            if case == "repeat" && action == 2 {
                write(&mut world.players[PHONE], t, words)?;
            }
            expected.push(words);
            offline.push(words);
        }
    }
    world.net.restore();
    world.pass(5_000).await?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    let talk = books[0].talk(t);
    let saved: Vec<_> = talk.iter().map(|(_, line)| line.as_str()).collect();
    if saved != expected {
        return Err(issue("pocket", format!("host expected {expected:?}, got {saved:?}")));
    }
    for p in &world.players {
        check::received(p, &books)?;
        if !p.desk.around(t).loaded || check::view(&p.desk, t) != talk {
            return Err(issue("pocket", format!("window {} differs after the tunnel", p.who)));
        }
    }
    let (screen, _) = tab::whole_with_saved(&world.players[PHONE].desk, &mut cache);
    if screen["reach"] != "Here" || screen["saved"] == true || lines(&screen)? != expected {
        return Err(issue("pocket", "the live conversation differs from the host"));
    }
    if tell && actions.len() == 4 {
        println!("2 cold starts, 2 phone sends, 4 lines in order");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let result = trip(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
