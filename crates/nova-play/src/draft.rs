//! Finish a thought elsewhere. A cold start gets only what that desk already
//! asked its owner to keep. It does not get a final save or another desk's files.
use crate::{
    Result,
    check::{self, Book},
    clock, company, finger, guest, issue, tab,
    world::{GUEST, PHONE, Paired, Player, World},
};
use nova_desk::{Need, View};
use nova_model::{Act, Outcome, Row, ThingId};
use serde_json::{Value, json};

fn tap(player: &mut Player, command: Value) -> Result<()> {
    if !tab::act(&mut player.desk, &command.to_string()) {
        return Err(issue("draft", "the phone declined a press on its open thread"));
    }
    player.flush("")
}

pub(crate) fn recover(player: &mut Player, t: ThingId, text: &str, hide: bool, tell: bool) -> Result<()> {
    let before = player.presses.len();
    if player.desk.thing(t).is_some() {
        return Err(issue("returned", "deleted thread still listed at the writing desk"));
    }
    let waiting = player.desk.needs().contains(&Need::Typed(t));
    if player.desk.paper(t).text != text || !waiting {
        return Err(issue("draft", "the desk lost the unsent words after a deletion"));
    }
    if player.who == PHONE {
        let (screen, cards) = (tab::view(&player.desk), finger::cards(player)?);
        if tell {
            println!(
                "after deletion: desk has the draft, phone cards={}, box has draft={}",
                cards.len(),
                screen["draft"] == text
            );
        }
        let Some(card) = cards.iter().find(|c| c["at"] == finger::at(Need::Typed(t))) else {
            return Err(issue("draft", "phone has no way to recover the unsent words"));
        };
        // The recovery view keeps the text in the preview and explains how the draft opens.
        if card["card"]["shows"]["words"] != text
            || card["who"] != "Saved draft"
            || finger::answers(card, false) != ["Open draft", "Discard draft"]
        {
            return Err(issue("draft", "the phone did not show my words and both choices"));
        }
        finger::press(player, &finger::command(card, "Open draft")?)
            .ok_or_else(|| issue("draft", "the phone declined to put my words into a new session"))?;
        player.flush("")?;
    } else {
        let mut offered = player.desk.needs().to_vec();
        if hide {
            offered.retain(|n| !matches!(n, Need::Typed(_)));
        }
        let Some(&Need::Typed(which)) = offered.iter().find(|need| **need == Need::Typed(t)) else {
            return Err(issue("draft", "desktop has no way to recover the unsent words"));
        };
        player.desk.rescue(which);
        player.flush("")?;
    }
    let View::New(new) = player.desk.front() else {
        return Err(issue("draft", "no new thread for my draft"));
    };
    if player.desk.paper(new).text != text || player.desk.needs().contains(&Need::Typed(t)) {
        return Err(issue("draft", "the new thread did not get the text exactly once"));
    }
    if player.presses[before..].iter().any(|(_, verb)| *verb == crate::catalog::Verb::Say) {
        return Err(issue("draft", "recovering a draft sent it"));
    }
    if tell {
        println!("1 draft recovered, 0 sends");
    }
    Ok(())
}

async fn play(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let room = company::room(world, "clean").await?;
    let losing = matches!(case, "desk" | "phone" | "hide");
    let t = if losing { world.work[0].thread } else { room };
    let computer = actions.contains(&0) && case != "phone";
    let phone = actions.contains(&1) && (matches!(case, "both" | "erase" | "phone"));
    let mut desktop_words = format!("Open on Sunday from ten 雨 {}", guest::PRIVATE);
    let mobile_words = format!("Close at six on Sunday 雨 {}", guest::PRIVATE);
    world.players[1].desk.go(View::Thing(t));
    world.players[1].flush("")?;
    tap(&mut world.players[PHONE], json!({"action":"open", "thread":t}))?;
    world
        .prepare(5_000, "a screen is not ready to type", |w| {
            [1, PHONE].iter().all(|&who| w.players[who].desk.around(t).loaded)
        })
        .await?;

    if case == "frozen" {
        world.fault = "frozen".into();
    }
    world.net.cut();
    if computer {
        let laptop = &mut world.players[1];
        laptop.desk.typed(t, &desktop_words);
        laptop.flush("")?;
    }
    if phone {
        let tab = &mut world.players[PHONE];
        tap(tab, json!({"action":"edit","thread":t,"text":mobile_words}))?;
        if tab::view(&tab.desk)["draft"] != mobile_words {
            return Err(issue("draft", "the phone did not show what I typed"));
        }
    }
    // Remove the local slip before the first sync. After the timer fires the host
    // can recover even this deliberately erased copy.
    world.pass(if case == "erase" { 500 } else { 1_500 }).await?;
    if actions.contains(&2) && matches!(case, "both" | "erase") {
        if case == "erase" && phone {
            world.players[PHONE].saved.remove(&format!("slip-{}", t.0));
        }
        world.restart_window(PHONE).await?;
        world.restart_window(1).await?;
    }
    let deleted = losing && actions.contains(&3);
    if deleted {
        let owner = &mut world.players[0];
        owner.desk.delete(t);
        owner.flush("")?;
        world.pass(500).await?;
    }
    world.net.restore();
    world.pass(5_000).await?;
    let revise = matches!(case, "revise" | "noack" | "unsaved") && computer && actions.contains(&1);
    if revise {
        desktop_words.push_str(" except the first Sunday");
        let laptop = &mut world.players[1];
        laptop.desk.typed(t, &desktop_words);
        laptop.flush("")?;
        world.pass(5_000).await?;
    }
    world.guest_seen.check()?;
    let mut books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    for player in &mut world.players {
        for (id, (home, act)) in &player.sent {
            let Act::Draft(d) = act else { continue };
            let book = &mut books[*home];
            let row = matches!(book.rows.get(&d.draft.0), Some(Row::Draft(row)) if row.thing==t && row.text==d.text);
            if row && revise && case == "noack" {
                player.done.remove(id);
            }
            if row && revise && case == "unsaved" {
                book.receipts.remove(id);
            }
            if tell {
                println!(
                    "save {}: closed={} replaces={} stored={} heard={} row={} box={}",
                    player.who,
                    player.at_close.contains(id),
                    d.last.is_some(),
                    book.receipts.get(id) == Some(&Outcome::Ok),
                    player.done.get(id) == Some(&Outcome::Ok),
                    row,
                    player.desk.paper(t).text == d.text
                );
            }
        }
    }
    for player in &world.players {
        check::received(player, &books)?;
        if player.sent.values().any(|(_, a)| matches!(a, Act::Say { .. })) {
            return Err(issue("draft", "typing alone sent a message"));
        }
    }
    if !books[0].talk(t).is_empty() || !world.players[GUEST].desk.paper(t).text.is_empty() {
        return Err(issue("guest", "an unsent draft turned up in a talk or the guest box"));
    }
    if deleted && (computer || phone) {
        let (who, text) = if phone { (PHONE, &mobile_words) } else { (1, &desktop_words) };
        return recover(&mut world.players[who], t, text, case == "hide", tell);
    }
    if computer && world.players[1].desk.paper(t).text != desktop_words {
        return Err(issue("draft", "desktop lost the unsent words"));
    }
    let screen = tab::view(&world.players[PHONE].desk);
    if phone && (screen["current"] != json!(t) || screen["draft"] != mobile_words) {
        return Err(issue("draft", "phone lost the unsent words"));
    }
    if matches!(case, "carry" | "frozen" | "revise" | "noack" | "unsaved")
        && computer
        && screen["draft"] != desktop_words
    {
        return Err(issue("draft", "phone opened the same room without the other draft"));
    }
    let mut expected = Vec::new();
    if computer {
        expected.push(desktop_words.as_str());
    }
    if phone {
        expected.push(mobile_words.as_str());
    }
    let mut drafts: Vec<_> = books[0]
        .rows
        .values()
        .filter_map(|r| match r {
            Row::Draft(d) if d.thing == t => Some(d.text.as_str()),
            _ => None,
        })
        .collect();
    expected.sort_unstable();
    drafts.sort_unstable();
    if drafts != expected {
        return Err(issue("draft", "stored drafts do not match the separate edits exactly once"));
    }
    if tell {
        println!("{} drafts survived, 0 sends", usize::from(computer) + usize::from(phone));
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let result = play(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
