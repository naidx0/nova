use std::process::Command;

fn play(case: &str, status: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["errand", "255", case])
        .output()
        .expect("run a pretend errand");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(status), "{log}");
    log
}

#[test]
fn use_another_assistant_while_away_then_finish_the_original_errand_once() {
    let log = play("second", 0);
    assert!(log.contains("2 talks present, 1 waiting errand, all computers Here"), "{log}");
    assert!(log.contains("Answer reaches original talk=true"), "{log}");
    assert!(log.contains("1 answer to the original talk, 0 waits after restart"), "{log}");
}

#[test]
fn the_wait_survives_a_restart_and_opens_the_right_talk_on_the_phone() {
    let log = play("phone", 0);
    assert!(log.contains("desktop needs=1, phone cards=1"), "{log}");
    assert!(log.contains("1 answer to the original talk, 0 waits after restart"), "{log}");
    let wrong = play("wrong", 1);
    assert!(wrong.contains("Answer opens the wrong talk"), "{wrong}");
    assert!(wrong.contains("minimal=1"), "{wrong}");
}

#[test]
fn an_errand_that_another_computer_finishes_is_finished_everywhere() {
    let log = play("done", 0);
    assert!(log.contains("1 waiting, 1 finished from another computer, the same after a restart"), "{log}");
    let stale = play("stale", 1);
    assert!(stale.contains("errand differs on window 2"), "{stale}");
    assert!(stale.contains("minimal=1"), "{stale}");
}
