use std::process::Command;

fn run(case: &str, expected: i32) -> String {
    let out =
        Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["home", "286", case]).output().expect("switch computers");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(expected), "{log}");
    log
}

#[test]
fn one_thread_can_be_resumed_from_another_computers_own_desk() {
    for case in ["thread", "same", "direct"] {
        let log = run(case, 0);
        assert!(log.contains("same talk, 1 request, 1 reply"), "{log}");
    }
    let log = run("hole", 1);
    assert!(log.contains("FAIL handoff"), "{log}");
    assert!(log.contains("minimal=1"), "{log}");
}
