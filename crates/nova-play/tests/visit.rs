use std::process::Command;

fn walk(case: &str, expected: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["visit", "284", case]).output().expect("one visit");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(expected), "{log}");
    log
}

#[test]
fn a_guest_sees_the_shift_and_no_work_before_or_after_it() {
    for case in ["end", "leave", "sleep"] {
        let lines = walk(case, 0);
        assert!(lines.contains("1 public line, 0 private lines, 0 guests after restart"), "{lines}");
    }
}

#[test]
fn the_private_word_is_caught_on_both_sides_of_the_visit() {
    for case in ["before", "after"] {
        let lines = walk(case, 1);
        assert!(lines.contains("FAIL guest"), "{lines}");
        assert!(lines.contains("minimal=1"), "{lines}");
    }
}
