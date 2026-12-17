//! `delegate {machine}`: which computer a lead's name or key means, judged on the live device list, failing closed.
use super::{pick_machine, MachinePick};
use crate::peers::devices::{DeviceAgent, DeviceRow};

fn row(name: &str, key: char, this: bool, online: bool) -> DeviceRow {
    DeviceRow {
        key: key.to_string().repeat(64),
        name: name.into(),
        this,
        online,
        seen_at: None,
        path: None,
        memory: None,
        synced_at: None,
        folder: None,
        pair_number: None,
        agents: vec![DeviceAgent {
            id: "claude".into(),
            name: "Claude Code".into(),
            provider: "claude".into(),
        }],
        remote: false,
        account: false,
        form: None,
    }
}

fn rows() -> Vec<DeviceRow> {
    vec![
        row("Laptop", 'f', true, true),
        row("Home PC", 'a', false, true),
        row("Old Mac", 'b', false, false),
        row("Lab box", 'c', false, true),
    ]
}

fn on(_: &str) -> bool {
    false
}

fn there(p: Result<MachinePick, String>) -> String {
    match p {
        Ok(MachinePick::There(r)) => r.name,
        other => panic!("not another computer: {other:?}"),
    }
}

#[test]
fn a_linked_computer_is_named_by_its_name_in_any_case_or_by_its_key() {
    assert_eq!(there(pick_machine(&rows(), on, "Home PC")), "Home PC");
    assert_eq!(there(pick_machine(&rows(), on, "  home pc ")), "Home PC");
    assert_eq!(there(pick_machine(&rows(), on, &"a".repeat(64))), "Home PC");
    assert_eq!(there(pick_machine(&rows(), on, &"A".repeat(10))), "Home PC");
    // A key's start shorter than eight characters names nothing.
    assert!(pick_machine(&rows(), on, "aaaa").is_err());
}

#[test]
fn omitted_local_or_this_computers_own_name_is_the_local_delegate() {
    for here in [
        "",
        "  ",
        "local",
        "Local",
        "this computer",
        "here",
        "Laptop",
        "laptop",
    ] {
        assert_eq!(
            pick_machine(&rows(), on, here),
            Ok(MachinePick::Here),
            "{here:?}"
        );
    }
    assert_eq!(
        pick_machine(&rows(), on, &"f".repeat(64)),
        Ok(MachinePick::Here)
    );
}

#[test]
fn an_unknown_name_is_refused_and_the_refusal_lists_the_linked_computers() {
    let why = pick_machine(&rows(), on, "Desktop").unwrap_err();
    assert!(why.contains("Desktop"), "{why}");
    for name in ["Home PC", "Old Mac", "Lab box"] {
        assert!(why.contains(name), "{why}");
    }
    assert!(
        !why.contains("Laptop"),
        "this computer is not a linked one: {why}"
    );
    // With none linked the refusal says so.
    let why = pick_machine(&rows()[..1], on, "Home PC").unwrap_err();
    assert!(why.contains("no linked computer"), "{why}");
}

#[test]
fn an_offline_or_turned_off_computer_is_refused() {
    let why = pick_machine(&rows(), on, "Old Mac").unwrap_err();
    assert!(why.contains("Old Mac") && why.contains("offline"), "{why}");
    let off = |k: &str| k == "c".repeat(64);
    let why = pick_machine(&rows(), off, "Lab box").unwrap_err();
    assert_eq!(why, sequence_core::settings::device_off_line("Lab box"));
    // Control: the switch is per computer.
    assert_eq!(there(pick_machine(&rows(), off, "Home PC")), "Home PC");
}

#[test]
fn a_computer_still_waiting_for_its_pairing_yes_is_not_linked() {
    let mut list = rows();
    list[1].pair_number = Some("123 456".into());
    let why = pick_machine(&list, on, "Home PC").unwrap_err();
    assert!(why.contains("Home PC"), "{why}");
}

#[test]
fn two_computers_with_one_name_are_refused_and_told_apart_by_key() {
    let mut list = rows();
    list.push(row("home pc", 'd', false, true));
    let why = pick_machine(&list, on, "Home PC").unwrap_err();
    assert!(
        why.contains(&"a".repeat(8)) && why.contains(&"d".repeat(8)),
        "{why}"
    );
    assert_eq!(there(pick_machine(&list, on, &"d".repeat(8))), "home pc");
    // A linked computer that shares this computer's name is ambiguous too, never quietly here.
    let mut list = rows();
    list.push(row("Laptop", 'e', false, true));
    assert!(pick_machine(&list, on, "Laptop").is_err());
}

#[test]
fn a_local_alias_must_not_hide_a_linked_computer() {
    let mut list = rows();
    list.push(row("Local", 'e', false, true));
    assert!(pick_machine(&list, on, "local").is_err());
    assert_eq!(there(pick_machine(&list, on, &"e".repeat(8))), "Local");
}
