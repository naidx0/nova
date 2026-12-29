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
    Ok(frame(&desk, &granted))
}

fn frame(desk: &Desk, granted: &HashSet<String>) -> Option<String> {
    let mut rows = tab::threads(desk);
    rows.retain_mut(|row| {
        let Ok(id) = serde_json::from_value(row["id"].clone()) else { return false };
        let Some(road) = desk.road_of(id) else { return false };
        let Some(computer) = desk.computer_at(road) else { return false };
        if computer.room || !granted.contains(road) {
            return false;
        }
        row["agent"] = json!(desk.pick_of(id).map(|pick| pick.agent));
        row["computer"] = json!(super::computer_name(computer.name, computer.road));
        row["laptop"] = json!(computer.laptop);
        row["deviceSign"] = json!(super::sign::device(computer.name, computer.laptop));
        row["reach"] = json!("Connecting");
        true
    });
    if rows.is_empty() {
        return None;
    }
    Some(
        json!({
            "ack":0,"preview":true,"paired":true,"pairing":false,
            "view":{"threads":rows,"reach":"Connecting","saved":true}
        })
        .to_string(),
    )
}

#[test]
fn preview_keeps_the_list_without_building_the_rest_of_the_page() {
    use nova_desk::Strip;
    let mut desk = Desk::open(Vec::new(), 0, [1; 16]);
    desk.link("road");
    for _ in 0..2 {
        let id = desk.new_tab(Strip::Agent);
        desk.typed(id, "");
    }
    let mut live = tab::view(&desk);
    let rows = live["threads"].as_array_mut().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows.iter_mut() {
        row["agent"] = json!(null);
        row["computer"] = json!("Computer");
        row["laptop"] = json!(false);
        row["deviceSign"] = json!("desktop");
        row["reach"] = json!("Connecting");
    }
    let before = tab::FULL_VIEWS.get();
    let text = frame(&desk, &HashSet::from(["road".to_owned()])).unwrap();
    let preview: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(preview["view"], json!({"threads":rows, "reach":"Connecting", "saved":true}));
    assert!(frame(&desk, &HashSet::from(["other".to_owned()])).is_none());
    assert_eq!(tab::FULL_VIEWS.get(), before, "a saved list must not project a complete tab");
}
