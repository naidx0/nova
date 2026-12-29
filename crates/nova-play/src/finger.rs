//! The Inbox of the phone, as a finger goes through it: a row gets large, and then its answers are there.
use crate::{Result, issue, world::Player};
use nova_desk::{
    Need,
    through::{At, Then},
};
use serde_json::{Value, json};

/// How the page calls the row of this.
pub fn at(need: Need) -> Value {
    json!(format!("{:?}", At::Need(need)))
}

pub fn rows(player: &mut Player) -> Vec<Value> {
    player.inbox.turn(&player.desk);
    let view = player.inbox.view(&player.desk);
    view.and_then(|it| it["rows"].as_array().cloned()).unwrap_or_default()
}

/// All that waits, each as one reads it when it is large.
pub fn cards(player: &mut Player) -> Result<Vec<Value>> {
    let waits = rows(player).into_iter().take_while(|it| it["at"] != "later").filter(|it| it["seen"].is_string());
    let waits: Vec<_> = waits.map(|it| it["at"].clone()).collect();
    let mut all = vec![];
    for at in waits {
        let large = |player: &mut Player| rows(player).into_iter().find(|it| it["at"] == at && it["card"].is_object());
        let mut card = large(player);
        if card.is_none() {
            press(player, &json!({"action":"turn", "at":at}));
            card = large(player);
        }
        all.push(card.ok_or_else(|| issue("inbox", format!("{at} does not open on the phone")))?);
    }
    Ok(all)
}

/// The names of its answers, and of its quiet buttons.
pub fn answers(card: &Value, quiet: bool) -> Vec<&str> {
    let all = card["card"]["buttons"].as_array().into_iter().flatten().filter(|it| it["quiet"] == quiet);
    all.filter_map(|it| it["words"].as_str()).collect()
}

/// The press of the button that is called so.
pub fn command(card: &Value, words: &str) -> Result<Value> {
    let all = card["card"]["buttons"].as_array().into_iter().flatten();
    let one = all.into_iter().find(|it| it["words"] == words);
    let one = one.ok_or_else(|| issue("inbox", format!("no {words} on the phone: {card}")))?;
    Ok(json!({"action":"press", "at":card["at"], "seen":card["seen"], "button":one["n"]}))
}

pub fn press(player: &mut Player, command: &Value) -> Option<Then> {
    player.inbox.act(&mut player.desk, &command.to_string())
}

/// What it says in the place of an answer: the question, and what was chosen.
pub fn chose(player: &mut Player) -> Vec<Value> {
    rows(player).into_iter().filter(|it| it["just"].is_u64()).collect()
}
