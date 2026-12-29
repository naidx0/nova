use std::process::Command;

#[test]
fn the_counter_sees_one_line_and_both_screens_see_the_same_answer() {
    for (case, code, expected) in [
        ("close", 0, "1 order, 2 matching screens, 1 ended run"),
        ("twice", 1, "the counter received 2 orders"),
        ("skip", 1, "the counter received 0 orders"),
    ] {
        let out =
            Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["till", "265", case]).output().expect("shared till");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(code), "{log}");
        assert!(log.contains(expected), "{log}");
        if code != 0 {
            assert!(log.contains("minimal=1"), "{log}");
        }
    }
}
