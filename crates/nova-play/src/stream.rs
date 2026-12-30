//! A commuter reads a reply as it is written. A later reply must not cover a
//! hole in the middle, even when the only page left at wake is a reading copy.
use crate::{
    Result,
    check::{self, Book},
    clock, company, issue,
    net::Day,
    play, pocket, tab,
    world::{GUEST, PHONE, Paired, World},
};
use nova_desk::View;
use nova_model::ThingId;
use serde_json::json;

const BEFORE: &str = "say Before the tunnel 雨";
const RUN: &str = "type 240";
const AFTER: &str = "say At the station 雪";

async fn open(world: &mut World) -> Result<ThingId> {
    company::room(world, "clean").await?;
    let thread = world.work[0].thread;
    for player in &mut world.players[..GUEST] {
        if player.who == PHONE {
            let press = json!({"action":"open","thread":thread});
            if !tab::act(&mut player.desk, &press.to_string()) {
                return Err(issue("setup", "the phone could not open the private talk"));
            }
        } else {
            player.desk.go(View::Thing(thread));
        }
        player.flush("")?;
    }
    world
        .prepare(5_000, "waiting for the commuter's page", |w| {
            w.players[..GUEST].iter().all(|p| p.desk.around(thread).loaded)
        })
        .await?;
    Ok(thread)
}

fn page(world: &World, cache: &mut Vec<u8>, expected: &[&str], cold: bool) -> Result<()> {
    let (screen, changed) = tab::whole_with_saved(&world.players[PHONE].desk, cache);
    if cold {
        if changed || screen["saved"] != true || screen["reach"] == "Here" {
            return Err(issue("stale", "the cold phone did not mark its reading copy as saved"));
        }
    } else if !changed || screen["reach"] != "Here" || screen["saved"] == true || screen["running"] != false {
        return Err(issue("wait", "the quiet phone did not finish and keep the new page"));
    }
    if pocket::lines(&screen)? != expected {
        return Err(issue("hole", "phone lost part of the reply"));
    }
    Ok(())
}

fn readers(world: &World, thread: ThingId, talk: &[(bool, String)], at: u64, tell: bool) -> Vec<usize> {
    let mut gaps = Vec::new();
    for p in &world.players[..GUEST] {
        let read = check::view(&p.desk, thread);
        if tell {
            let numbers = read.get(3).map_or(0, |(_, s)| s.split_whitespace().count().saturating_sub(1));
            println!(
                "+{at}s window={} here={} lines={} numbers={numbers} {}",
                p.who,
                p.here(),
                read.len(),
                p.arrivals.times(thread)
            );
        }
        if !p.desk.around(thread).loaded || read != talk {
            gaps.push(p.who);
        }
    }
    gaps
}

async fn trip(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let t = open(world).await?;
    let away = actions.contains(&1);
    let later = actions.contains(&2);
    let mut cache = Vec::new();
    let answer = format!("Typing: {}", (1..=240).map(|n| n.to_string()).collect::<Vec<_>>().join(" "));
    let mut expected = vec![BEFORE, "Before the tunnel 雨"];
    pocket::write(&mut world.players[0], t, BEFORE)?;
    world.pass(5_000).await?;
    page(world, &mut cache, &expected, false)?;
    pocket::write(&mut world.players[0], t, RUN)?;
    world.pass(400).await?;
    if case == "slow" {
        // A dropped first packet can leave only the question at 400 ms.
        // Start the cut on a live fragment. Keep the full checks below and
        // the separate five seconds after reconnect unchanged.
        world
            .prepare(4_600, "waiting for the first live number on the slow phone", |w| {
                check::view(&w.players[PHONE].desk, t).get(3).is_some_and(|(_, prefix)| prefix.len() > "Typing:".len())
            })
            .await?;
    }
    let (now, changed) = tab::whole_with_saved(&world.players[PHONE].desk, &mut cache);
    let lines = pocket::lines(&now)?;
    let Some([first, second, RUN, prefix]) = lines.get(..) else {
        return Err(issue("setup", format!("expected a live reply, got {} lines", lines.len())));
    };
    if [*first, *second] != expected[..]
        || !answer.starts_with(prefix)
        || prefix.len() <= "Typing:".len()
        || *prefix == answer
        || now["running"] != true
    {
        return Err(issue("setup", "the phone missed the start of the live reply"));
    }
    // The copy goes on with what is finished, also while the agent works. What is still being written is never in it.
    let holds = |words: &str| cache.windows(words.len()).any(|it| it == words.as_bytes());
    if !changed || !expected.iter().chain([&RUN]).all(|words| holds(words)) || holds("Typing:") {
        return Err(issue("stale", "the reading copy lacks what is finished, or has a live fragment in it"));
    }
    if tell {
        println!(
            "before departure: {} of 240 numbers on phone, none of them in the reading copy",
            prefix.split_whitespace().count() - 1
        );
    }
    expected.extend([RUN, answer.as_str()]);
    if away {
        world.net.cut();
        if case == "sleep" {
            world.asleep = Some(PHONE);
        }
    }
    // Also try a handover short enough for the very same reply to be
    // growing on the engine when the new address takes effect.
    let brief = matches!(case, "brief" | "platform" | "gaps");
    world.pass(if brief { 90 } else { 3_000 }).await?;
    if later {
        pocket::write(&mut world.players[0], t, AFTER)?;
        if !brief {
            world.pass(1_000).await?;
        }
        expected.extend([AFTER, "At the station 雪"]);
    }
    if away {
        match case {
            "cold" => {
                world.restart_window(PHONE).await?;
                // What was asked is there, and nothing of the reply that had only begun.
                page(world, &mut cache, &expected[..3], true)?;
            }
            "phone" => world.net.move_node(PHONE as u8),
            "laptop" => world.net.move_node(1),
            "owner" | "platform" => world.net.move_node(0),
            "gaps" => world.fault = "gaps".into(),
            "sleep" => {
                world.pass(90_000).await?;
                world.asleep = None;
            }
            _ => {}
        }
        world.restore();
    }
    world.pass(5_000).await?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    let talk = books[0].talk(t);
    let authored: Vec<_> = expected.iter().enumerate().map(|(i, text)| (i % 2 == 0, (*text).to_string())).collect();
    if authored != talk {
        return Err(issue("lost", "the host lacks the numbered reply or has a duplicate"));
    }
    world.guest_seen.check()?;
    if world.players[GUEST].desk.thing(t).is_some() {
        return Err(issue("guest", "the private train conversation reached a guest"));
    }
    let gaps = readers(world, t, &talk, 5, tell);
    for player in &world.players {
        check::received(player, &books)?;
    }
    if !gaps.is_empty() {
        // All missing readers form part of the failure. The five-second
        // decision stands even if a later sample sees the whole reply.
        if tell {
            let mut then = 5;
            for at in [6, 10, 30, 60] {
                world.pass((at - then) * 1000).await?;
                then = at;
                if readers(world, t, &talk, at, true).is_empty() {
                    break;
                }
            }
        }
        return Err(issue("hole", format!("readers {gaps:?} lack the numbered reply or its place in the talk")));
    }
    page(world, &mut cache, &expected, false)?;
    if case == "hole" && away {
        // Damage the saved page between visits and make a real cold reader use it.
        let word = b" 127 ";
        let at = cache
            .windows(word.len())
            .position(|s| s == word)
            .ok_or_else(|| issue("setup", "number 127 was not saved"))?;
        cache[at + 3] = b'8';
    }
    world.net.cut();
    world.restart_window(PHONE).await?;
    page(world, &mut cache, &expected, true)?;
    if tell {
        println!("240 numbers in order, {} later reply on all four screens", usize::from(later));
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    let day = if case == "slow" {
        Day { delay: 31, loss: 2, rate: 1_000_000, relay: Some(55), ..play::clear() }
    } else {
        play::clear()
    };
    clock(async {
        let mut world = World::with_day(paired, seed, day).await?;
        let result = trip(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
