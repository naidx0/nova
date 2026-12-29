use std::process::Command;

fn play(case: &str, status: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["plan", "331", case]).output().expect("shop plan");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(status), "{log}");
    log
}

#[test]
fn a_phone_answer_after_a_restart_releases_two_jobs_and_clears_the_laptop() {
    let day = play("answer", 0);
    assert!(day.contains("1 question, 2 steps behind it"), "{day}");
    assert!(day.contains("Five answered once, 3 done, 0 waits after wake"), "{day}");
    let changed = play("other", 1);
    assert!(changed.contains("wrong choice for the hours"), "{changed}");
    assert!(changed.contains("minimal="), "{changed}");
}

#[test]
fn the_step_remembers_the_failed_attempt_after_a_retry_on_another_desk() {
    let day = play("retry", 0);
    assert!(day.contains("1 stopped, 2 held, 1 retry, 3 done"), "{day}");
    let changed = play("past", 1);
    assert!(changed.contains("lost the previous attempt"), "{changed}");
}

#[test]
fn an_edit_to_running_work_needs_a_separate_press_and_stop_stays_stopped() {
    let day = play("tell", 0);
    assert!(day.contains("old words kept, 1 correction delivered, 0 helpers left running"), "{day}");
    let changed = play("quiet", 1);
    assert!(changed.contains("did not get the correction exactly once"), "{changed}");
}

#[test]
fn restart_during_a_plan_cannot_start_a_helper_twice() {
    let day = play("power", 0);
    assert!(day.contains("1 restart, 2 presses, starts [1, 1, 1]"), "{day}");
    let doubled = play("again", 1);
    assert!(doubled.contains("ran a helper more than once"), "{doubled}");
    assert!(doubled.contains("minimal="), "{doubled}");
}

#[test]
fn two_starts_after_an_edit_only_run_the_approved_steps_once() {
    let day = play("shop", 0);
    assert!(day.contains("2 ready together, 1 held for both"), "{day}");
    assert!(day.contains("2 presses, 3 helpers, starts [1, 1, 1], closes at five"), "{day}");
    let old = play("old", 1);
    assert!(old.contains("helper got different words"), "{old}");
    assert!(old.contains("minimal="), "{old}");
}

#[test]
fn two_apart_edits_keep_both_versions_on_every_computer() {
    let both = play("two", 0);
    assert!(both.contains("2 different edits, 2 still available after restart"), "{both}");
    assert!(both.contains("2 edits accepted"), "{both}");
    let unsent = play("unsent", 1);
    assert!(unsent.contains("edit never reached its host link"), "{unsent}");
    let lost = play("lose", 1);
    assert!(lost.contains("an edit disappeared"), "{lost}");
    assert!(lost.contains("minimal="), "{lost}");
}

#[test]
fn three_offline_edits_survive_until_the_person_picks_one() {
    let log = play("three", 0);
    assert!(log.contains("3 edits accepted"), "{log}");
    assert!(log.contains("3 different edits, 3 still available after restart"), "{log}");
}
