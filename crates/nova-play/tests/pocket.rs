use std::process::Command;

fn play(case: &str, code: i32) -> String {
    let out =
        Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["pocket", "291", case]).output().expect("offline phone");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(code), "{log}");
    log
}

#[test]
fn two_unsent_lines_and_a_change_at_home_come_together_once() {
    let log = play("tunnel", 0);
    assert!(log.contains("2 cold starts, 2 phone sends, 4 lines in order"), "{log}");
}

#[test]
fn a_cold_page_does_not_call_yesterdays_copy_live() {
    for (case, problem) in [("drop", "no copy"), ("live", "marked live")] {
        let log = play(case, 1);
        assert!(log.contains(problem), "{log}");
        assert!(log.contains("minimal=1"), "{log}");
    }
}
