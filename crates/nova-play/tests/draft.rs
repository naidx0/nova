use std::process::Command;

fn day(case: &str, expected: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["draft", "253", case])
        .output()
        .expect("draft on a second device");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(expected), "{log}");
    log
}

#[test]
fn a_phone_and_a_desktop_keep_their_words_through_a_cold_start() {
    assert!(day("both", 0).contains("2 drafts survived, 0 sends"));
    let lost = day("erase", 1);
    assert!(lost.contains("phone lost the unsent words"), "{lost}");
    assert!(lost.contains("minimal=2"), "{lost}");
}

#[test]
fn i_can_rescue_the_unsent_message_after_another_computer_deletes_the_thread() {
    assert!(day("desk", 0).contains("1 draft recovered, 0 sends"));
    let missing = day("hide", 1);
    assert!(missing.contains("no way to recover the unsent words"), "{missing}");
}

#[test]
fn deletion_elsewhere_keeps_the_draft_within_reach_on_the_phone() {
    for writer in ["desk", "phone"] {
        let log = day(writer, 0);
        assert!(log.contains("1 draft recovered, 0 sends"), "{log}");
    }
}
