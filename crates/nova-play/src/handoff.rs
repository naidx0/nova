//! A press from the last drawn frame. The phone worker hears another computer
//! before handling it. The page has not drawn the new words yet.
use crate::{
    Result,
    check::{self, Book},
    clock, company, guest, issue, setup, tab,
    world::{PHONE, Paired, World},
};
use nova_model::{How, Row, ThingId};
use serde_json::{Value, json};
use std::{path::Path, process::Command};
const MINE: &str = "Put up the sign";
const SHOWN: &str = "We open at five";

fn press(view: &Value, way: &str) -> Result<String> {
    let frame = json!({"current":view["current"],"draft":view["draft"],"also":view["also"]});
    let out = Command::new("node")
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("press.mjs"))
        .arg(frame.to_string())
        .arg(way)
        .output()
        .map_err(setup)?;
    if !out.status.success() {
        return Err(issue("setup", "the phone input queue could not issue the press"));
    }
    String::from_utf8(out.stdout).map_err(setup)
}

fn type_at_counter(world: &mut World, t: ThingId, words: &str) -> Result<()> {
    let p = &mut world.players[0];
    p.desk.typed(t, words);
    p.flush("")
}

async fn visit(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let t = company::room(world, "clean").await?;
    let way = match case {
        "skip" => "both",
        "substitute" => "send",
        _ => case,
    };
    let send = way == "send";
    if !send {
        let p = &mut world.players[PHONE];
        if !tab::act(&mut p.desk, &json!({"action":"edit","thread":t,"text":MINE,"was":""}).to_string()) {
            return Err(issue("setup", "phone did not keep its own words"));
        }
        p.flush("")?;
    }
    type_at_counter(world, t, SHOWN)?;
    world.pass(1_800).await?;
    let revised = actions.contains(&1);
    if revised {
        type_at_counter(world, t, guest::PRIVATE)?;
        // A second edit can share the first one's save interval.
        let desk = &world.players[0].desk;
        let due = desk.drafts_due().ok_or_else(|| issue("setup", "no pending edit at the counter"))?;
        let delay = (due - desk.now() - 10).max(0) as u64;
        world.pass(delay).await?;
    }
    let view = tab::view(&world.players[PHONE].desk);
    let text = |v: &Value| if send { v["draft"].clone() } else { v["also"]["text"].clone() };
    if view["current"] != json!(t) || text(&view) != SHOWN || (!send && view["draft"] != MINE) {
        return Err(issue("setup", "the phone did not show the offered draft"));
    }
    let click = press(&view, way)?;
    world.pass(110).await?;
    let now = tab::view(&world.players[PHONE].desk);
    if text(&now) != if revised { guest::PRIVATE } else { SHOWN } {
        return Err(issue("setup", "the worker did not receive the expected draft before the press"));
    }
    world.guest_seen.check()?;
    if !actions.contains(&2) {
        if tell {
            println!("replacement reached the worker={revised}, guest read replacement=false");
        }
        return Ok(());
    }
    let phone = &mut world.players[PHONE];
    let accepted = match case {
        "substitute" => {
            phone.desk.typed(t, guest::PRIVATE);
            phone.desk.send(t, Some(How::Next));
            true
        }
        "skip" => true,
        _ => tab::act(&mut phone.desk, &click),
    };
    phone.flush("")?;
    world.pass(5_000).await?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    let talk = books[0].talk(t);
    let user = talk.iter().filter_map(|(mine, s)| mine.then_some(s.as_str())).collect::<Vec<_>>();
    let hidden = user.contains(&guest::PRIVATE);
    let leaked = world.guest_seen.check().is_err();
    let kept = books[0].rows.values().any(|r| matches!(r,Row::Draft(d) if d.thing==t && d.text==guest::PRIVATE));
    if tell {
        println!("sent shown={}, sent replacement={hidden}, guest read replacement={leaked}", user == [SHOWN]);
        println!("accepted={accepted}, replacement still saved={kept}");
    }
    if leaked || hidden {
        return Err(issue("guest", "Send published words that were never on the phone screen"));
    }
    for p in &world.players {
        check::received(p, &books)?;
        if check::view(&p.desk, t) != talk {
            return Err(issue("hole", "the room and the saved talk differ"));
        }
    }
    if revised && !kept {
        return Err(issue("draft", "the phone consumed a revision it had not shown"));
    }
    if send {
        if (accepted && user != [SHOWN]) || (!accepted && (!revised || !user.is_empty())) {
            return Err(issue("lost", "the displayed message did not run exactly once or get a stale press refusal"));
        }
        return Ok(());
    }
    let phone = tab::view(&world.players[PHONE].desk);
    let expect = if !accepted && revised {
        MINE.into()
    } else {
        match way {
            "both" => format!("{MINE}\n\n{SHOWN}"),
            "take" => SHOWN.into(),
            _ => MINE.into(),
        }
    };
    if !user.is_empty() || phone["draft"] != expect || (!revised && (!accepted || !phone["also"].is_null())) {
        return Err(issue("draft", "the preview choice was lost"));
    }
    if revised && phone["also"]["text"] != guest::PRIVATE {
        return Err(issue("draft", "a later draft was hidden by a choice on the older one"));
    }
    if tell {
        println!("choice used the displayed words, guest saw no draft");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let result = visit(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
