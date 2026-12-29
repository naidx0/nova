//! Every browser that a test, a walk or a proof starts keeps out of the system's store of passwords. One that does not
//! makes a Mac ask the person for a keychain that is not there.

use std::path::Path;
use std::process::Command;

const NEEDS: [&str; 2] = ["--use-mock-keychain", "--password-store=basic"];

/// A browser on a profile of its own is one of ours. The words are put together here, so that this file is none.
fn starts_without(text: &str) -> Vec<&'static str> {
    let ours = text.contains(concat!("--user-data", "-dir"));
    NEEDS.into_iter().filter(|it| ours && !text.contains(it)).collect()
}

#[test]
fn every_browser_of_ours_keeps_out_of_the_keychain() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let listed =
        Command::new("git").args(["ls-files", "*.rs", "*.py", "*.js", "*.mjs", "*.cjs"]).current_dir(&root).output();
    let listed = listed.expect("git");
    let files = String::from_utf8(listed.stdout).expect("names");
    let (mut starts, mut wrong) = (0, vec![]);
    for file in files.lines() {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        starts += usize::from(text.contains(concat!("--user-data", "-dir")));
        let without = starts_without(&text);
        if !without.is_empty() {
            wrong.push(format!("{file} starts a browser without {without:?}"));
        }
    }
    assert!(starts >= 4, "it found only {starts} of the places that start one");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn one_switch_alone_is_not_enough() {
    let start = concat!("chrome --user-data", "-dir=x");
    assert_eq!(starts_without(start), NEEDS);
    assert_eq!(starts_without(&format!("{start} --use-mock-keychain")), [NEEDS[1]]);
    assert!(starts_without(&format!("{start} {}", NEEDS.join(" "))).is_empty());
    assert!(starts_without("no browser").is_empty());
}
