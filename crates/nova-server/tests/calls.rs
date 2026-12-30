//! Another program at a Nova without a window: the same words as beside a window, and they find the Nova that runs here.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use std::{process::Stdio, thread::sleep, time::Duration};

const WORDS: [&str; 7] = ["ask", "new", "list", "follow", "say", "cancel", "door"];

#[test]
fn the_help_has_the_words_for_programs_once_and_all_are_known() {
    let it = Try::new();
    let help = it.well("help");
    for word in WORDS {
        assert!(help.lines().any(|line| line.starts_with(&format!("nova {word}"))), "nothing about {word}:\n{help}");
        let (_, said) = it.nova(word);
        assert!(!said.contains("Nova does not know this"), "nova {word}: {said}");
    }
    assert_eq!(help.matches("nova ask NAME").count(), 1, "{help}");
}

#[test]
fn one_that_does_not_run_is_said_with_the_way_to_start_it() {
    let it = Try::new();
    let (code, said) = it.nova("list --key none");
    assert!(code != 0, "{said}");
    let (code, said) = it.nova("ask Editor");
    assert!(code == 3 && said.contains("nova start"), "{code}: {said}");
}

/// The person opens it and says yes in the terminal, as there is no window.
#[test]
fn a_program_is_let_in_without_a_window_and_until_the_yes_is_taken_back() {
    let mut it = Try::new();
    it.env.push(("NOVA_DOOR_BY_SCRIPT", "1".into()));
    it.well("start");
    assert_eq!(it.nova("ask Editor").0, 3, "it is closed until the person opens it");
    it.well("door open");
    let key = it.at.path().join("key");
    let mut asks = it.run(&format!("ask Editor --key {}", key.display()));
    let asks = asks.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let digits = (0..200).find_map(|_| {
        sleep(Duration::from_millis(50));
        let said = it.well("door");
        said.split(|c: char| !c.is_ascii_digit()).find(|it| it.len() == 4).map(ToOwned::to_owned)
    });
    it.well(&format!("door yes {} --may ask", digits.expect("nobody asks")));
    let done = asks.wait_with_output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    let list = format!("list --key {}", key.display());
    it.well(&list);
    it.well("door end Editor");
    let (code, said) = it.nova(&list);
    assert_eq!(code, 4, "{said}");
}
