//! The first, read-only frame. Only paired host lists are eligible, never pending
//! edits, saved transcripts, permission prompts or the outbox.
use super::{now, tab};
use nova_desk::Desk;
use nova_road::Identity;
use serde_json::json;
use std::{collections::HashSet, fs, io, path::Path};

pub fn list(root: &Path, identity: &Identity) -> io::Result<Option<String>> {
    let granted: HashSet<_> = identity.outgoing().map(|id| id.to_string()).collect();
    if granted.is_empty() || !root.is_dir() {
        return Ok(None);
    }
    let mut lists = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        // The same open-tab order as the full desk avoids a jump on reconnect.
        if (name.starts_with("host-") || name == "places") && entry.file_type()?.is_file() {
            lists.push((name, fs::read(entry.path())?));
        }
    }
    if lists.is_empty() {
        return Ok(None);
    }
    // This desk never sends or saves. The live desk will open all pieces after binding.
    let mut seed = [0; 16];
    getrandom::fill(&mut seed).map_err(|_| io::ErrorKind::Other)?;
    let mut desk = Desk::open(lists, now(), seed);
    desk.focus(false);
    for road in &granted {
        desk.link(road);
    }
    drop(desk.take());
    let mut view = tab::view(&desk);
    let Some(rows) = view["threads"].as_array_mut() else { return Ok(None) };
    rows.retain_mut(|row| {
        let Ok(id) = serde_json::from_value(row["id"].clone()) else { return false };
        let Some(road) = desk.road_of(id) else { return false };
        let Some(computer) = desk.computer_at(road) else { return false };
        if computer.room || !granted.contains(road) {
            return false;
        }
        row["agent"] = json!(desk.pick_of(id).map(|pick| pick.agent));
        row["computer"] = json!(super::computer_name(computer.name, computer.road));
        row["reach"] = json!("Connecting");
        true
    });
    if rows.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        json!({
            "ack":0,"preview":true,"paired":true,"pairing":false,
            "view":{"threads":rows,"reach":"Connecting","saved":true}
        })
        .to_string(),
    ))
}
