use std::process::Command;

#[test]
fn two_matches_then_a_pass_are_never_a_short_incident() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "17", "host", "36:2:0:Answer", "mute-twice"])
        .output()
        .expect("two hits and one miss");
    let log = String::from_utf8(out.stderr).expect("explanation");
    assert_eq!(out.status.code(), Some(2), "{log}");
    assert!(log.contains("FAIL silent"), "{log}");
    assert!(log.contains("player original replay passed"), "{log}");
    assert!(log.contains("check nova-play trace 17 host 36:2:0:Answer mute-twice"), "{log}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("minimal="));
}

#[test]
fn a_candidate_that_passes_its_replay_stops_the_search() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "17", "host", "36:2:0:Answer,37:0:1:Move", "flicker"])
        .output()
        .expect("lost a warning once in the shorter day");
    let log = String::from_utf8(out.stderr).expect("explanation");
    assert_eq!(out.status.code(), Some(2), "{log}");
    assert!(log.contains("FAIL silent"), "{log}");
    assert!(log.contains("player candidate replay passed"), "{log}");
    assert!(log.contains("check nova-play trace 17 host 36:2:0:Answer flicker"), "{log}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("minimal="));
}

#[test]
fn a_press_survives_a_change_to_the_catalog_and_a_late_answer_has_a_notice() {
    let play = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["trace", "17", "host", "36:2:0:Answer"])
            .args(extra)
            .output()
            .expect("trace replay")
    };
    let normal = play(&[]);
    assert!(normal.status.success(), "{}", String::from_utf8_lossy(&normal.stderr));
    assert!(String::from_utf8_lossy(&normal.stdout).contains("tried host !Answer"));
    let hidden = play(&["mute"]);
    assert_eq!(hidden.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&hidden.stderr).contains("FAIL silent"));
    assert!(String::from_utf8_lossy(&hidden.stdout).contains("minimal=1"));
}

#[test]
fn a_one_off_failure_is_the_players_problem_and_keeps_both_results() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "17", "host", "36:2:0:Answer", "mute-once"])
        .output()
        .expect("trace of a one-off fault");
    let log = String::from_utf8(out.stderr).expect("explanation");
    assert_eq!(out.status.code(), Some(2), "{log}");
    assert!(log.contains("FAIL silent"), "{log}");
    assert!(log.contains("player original replay passed"), "{log}");
    assert!(log.contains("nova-play trace 17 host 36:2:0:Answer mute-once"), "{log}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("minimal="));
}

#[test]
fn an_inbox_question_stays_answerable_while_two_other_threads_wait_for_the_network() {
    let steps: Vec<_> =
        (0..13).map(|n| format!("{n}:3:0:{}", if n < 2 { "PhoneSteer" } else { "InboxPress" })).collect();
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["probe", "trace", "17", "cut", &steps.join(",")])
        .output()
        .expect("answer the open questions");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{log}");
    assert_eq!(log.matches("InboxPress").count(), 11, "{log}");
}

#[test]
fn while_i_am_away_i_move_a_thread_on_the_other_computer() {
    for day in ["cut", "move"] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["trace", "241", day, "170:0:1:Move"])
            .output()
            .expect("ask the other computer to move a thread");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        assert!(log.contains(&format!("tried {day} Move")), "{log}");
    }
}

#[test]
fn seeing_the_move_must_not_hide_a_rename_still_on_its_way_to_the_same_host() {
    let steps = "52:1:1:Move,80:1:1:Make,81:2:1:Rename,126:2:1:RenameWorkspace";
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["probe", "trace", "17", "move", steps])
        .output()
        .expect("change the project from both sides while the host moves");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{log}");
    assert!(log.contains("tried move Move Make Rename RenameWorkspace"), "{log}");
}

#[test]
fn the_phone_arranges_sessions_while_a_second_window_is_away() {
    let steps = "1:3:0:PhoneFold,2:3:0:PhoneMore,3:3:0:PhonePin,4:3:0:PhoneRename,5:3:0:PhoneGroup,6:3:0:PhoneSettle";
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["probe", "trace", "17", "cut", steps])
        .output()
        .expect("arrange the phone list");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{log}");
    assert!(log.contains("tried cut PhoneFold PhoneMore PhonePin PhoneRename PhoneGroup PhoneSettle"), "{log}");
}

/// Each rule of the judge lets the true day pass and still sees the fault it could hide. `true_day` is what the day is
/// called with when nothing is wrong, and each fault stands with what is said about it.
fn hides_no_fault(day: &str, step: &str, true_day: &str, faults: &[(&str, &str)]) {
    let walk = |plant: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["probe", "trace", "17", day, step])
            .args((!plant.is_empty()).then_some(plant))
            .output()
            .expect("a day with and without the fault");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        (out.status, log)
    };
    let (ended, log) = walk(true_day);
    assert!(ended.success(), "{day} {step} {true_day}: {log}");
    for (plant, why) in faults {
        let (ended, log) = walk(plant);
        assert!(ended.code() == Some(1) && log.contains(why), "{day} {step} {plant}: {log}");
    }
}

// The second window carries what the first computer learns, and is closed before the others hear of it.
const LEARN: &str = "1:1:1:Remember";
const OPEN: &str = "FAIL answer no proof of a closed turn";
const BEHIND: &str = "fell behind a memory carried by window";

#[test]
fn a_dead_engine_hides_no_open_turn_and_no_silence() {
    hides_no_fault("host", "1:2:0:StopCall", "", &[("alive", OPEN), ("mute", "FAIL silent")]);
}

#[test]
fn a_dead_engine_hides_no_open_turn_from_the_phone() {
    hides_no_fault("host", "1:3:0:PhoneStopCall", "", &[("alive", OPEN)]);
}

#[test]
fn a_closed_window_hides_no_older_memory() {
    hides_no_fault("window", LEARN, "", &[("older", BEHIND)]);
}

#[test]
fn a_closed_window_hides_no_lost_memory() {
    let why = "FAIL lost what window 1 learned before it closed is not on host 0";
    hides_no_fault("window", "1:1:0:Remember", "", &[("untold", why)]);
}

#[test]
fn a_clear_day_hides_no_older_memory_and_no_row_on_two_computers() {
    let travels = ("travels", "FAIL route one row on two computers");
    hides_no_fault("clear", LEARN, "", &[("older", BEHIND), travels]);
}

#[test]
fn a_clear_day_hides_no_memory_that_was_forgotten() {
    let why = "FAIL stale host 1 disagrees on a shared personal memory";
    hides_no_fault("clear", "1:2:0:Forget", "", &[("tombstone", why)]);
}

/// A true change just before the verdict is no fault, one that never comes is.
#[test]
fn a_clear_day_hides_no_change_that_never_comes() {
    let why = "FAIL stale window 1 disagrees with the host on At the last moment";
    hides_no_fault("clear", LEARN, "late", &[("stuck", why)]);
}
