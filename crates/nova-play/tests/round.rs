use std::{collections::BTreeSet, process::Command};

fn run(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(args).output().expect("run play");
    let log = String::from_utf8(out.stdout).expect("output");
    assert!(out.status.success(), "{log}\n{}", String::from_utf8_lossy(&out.stderr));
    log
}

#[test]
fn both_reads_the_other_draft_from_the_open_phone_box_after_its_own_edit() {
    let step = "17:3:0:PhoneDraft";
    for day in ["clear", "cut", "window"] {
        let log = run(&["trace", "17", day, step]);
        assert!(log.contains(&format!("tried {day} PhoneDraft")), "{log}");
        assert!(log.contains("Both joined the phone edit and the displayed counter draft"), "{log}");
    }
    let bad = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "17", "clear", step, "early"])
        .output()
        .expect("read before opening");
    let log = format!("{}{}", String::from_utf8_lossy(&bad.stdout), String::from_utf8_lossy(&bad.stderr));
    assert_eq!(bad.status.code(), Some(1), "{log}");
    assert!(log.contains("FAIL draft Both needs the open phone box, the local edit and the other draft"), "{log}");
    assert!(log.contains("minimal=1"), "{log}");
}

#[test]
fn send_every_action_through_its_own_real_input() {
    let catalog = run(&["catalog"]);
    let expected: BTreeSet<_> = catalog.lines().collect();
    let log = run(&["round", "17", "clear", "1"]);
    let sent = log.lines().find_map(|line| line.strip_prefix("tried clear ")).expect("actual presses");
    let words: Vec<_> = sent.split_whitespace().map(|s| s.trim_start_matches(['!', '?'])).collect();
    assert_eq!(words.len(), expected.len() + 1);
    assert_eq!(words.first(), words.last());
    assert_eq!(words.into_iter().collect::<BTreeSet<_>>(), expected);
    assert!(log.contains("PASS"), "{log}");
}
