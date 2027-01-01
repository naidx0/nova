use std::process::Command;

/// A failure that a replay does not show again is the player's problem, and no shorter day is made of it.
fn unstable(steps: &str, plant: &str, stage: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "17", "host", steps, plant])
        .output()
        .expect("trace of a fault that comes and goes");
    let log = String::from_utf8(out.stderr).expect("explanation");
    assert_eq!(out.status.code(), Some(2), "{log}");
    assert!(log.contains("FAIL silent"), "{log}");
    assert!(log.contains(&format!("player {stage} replay passed")), "{log}");
    assert!(log.contains(&format!("check nova-play trace 17 host 36:2:0:StopCall {plant}")), "{log}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("minimal="));
}

#[test]
fn two_matches_then_a_pass_are_never_a_short_incident() {
    unstable("36:2:0:StopCall", "mute-twice", "original");
}

#[test]
fn a_candidate_that_passes_its_replay_stops_the_search() {
    unstable("36:2:0:StopCall,37:0:1:Move", "flicker", "candidate");
}

#[test]
fn a_press_survives_a_change_to_the_catalog_and_a_late_one_has_a_notice() {
    let play = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["trace", "17", "host", "36:2:0:StopCall"])
            .args(extra)
            .output()
            .expect("trace replay")
    };
    let normal = play(&[]);
    assert!(normal.status.success(), "{}", String::from_utf8_lossy(&normal.stderr));
    assert!(String::from_utf8_lossy(&normal.stdout).contains("tried host !StopCall"));
    let hidden = play(&["mute"]);
    assert_eq!(hidden.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&hidden.stderr).contains("FAIL silent"));
    assert!(String::from_utf8_lossy(&hidden.stdout).contains("minimal=1"));
}

#[test]
fn a_one_off_failure_is_the_players_problem_and_keeps_both_results() {
    unstable("36:2:0:StopCall", "mute-once", "original");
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
    // The second thread is moved at its own computer, and the others hear of it when they are back.
    for (seed, step) in [("241", "170:0:1:Move"), ("17", "74:1:1:Move")] {
        for day in ["cut", "move"] {
            let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
                .args(["trace", seed, day, step])
                .output()
                .expect("move a thread");
            let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success(), "{log}");
            assert!(log.contains(&format!("tried {day} Move")), "{log}");
        }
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
const OPEN: &str = "FAIL answer StopCall: no proof of a command that is over";
const BEHIND: &str = "fell behind a memory carried by window";

#[test]
fn a_dead_engine_hides_no_open_turn_and_no_silence() {
    hides_no_fault("host", "1:2:0:StopCall", "", &[("alive", OPEN), ("mute", "FAIL silent")]);
}

#[test]
fn a_dead_engine_hides_no_open_turn_from_the_phone() {
    hides_no_fault("host", "1:3:0:PhoneStopCall", "", &[("alive", OPEN)]);
}

const UNHEARD: &str = "its agent did not hear it once";

/// The question stands there again. So the answer that was on its way holds, and its agent hears it once.
#[test]
fn an_answer_on_its_way_counts_once_after_a_new_start() {
    let gone = ("over", "FAIL answer");
    for step in ["1:2:0:Answer", "1:3:0:InboxPress", "1:3:0:InboxReply", "1:3:0:PhoneChoose", "1:3:0:PhonePicks"] {
        hides_no_fault("host", step, "", &[gone, ("unheard", UNHEARD), ("twice", UNHEARD)]);
    }
}

/// What is stopped is the work, not the program that did it before.
#[test]
fn a_stop_on_its_way_stops_what_went_on_after_a_new_start() {
    for step in ["1:2:0:Stop", "1:3:0:PhoneStop", "1:3:0:InboxHalt"] {
        hides_no_fault("host", step, "", &[("runs", "FAIL answer Stop: it was through")]);
    }
}

#[test]
fn a_message_taken_back_over_a_new_start_is_never_heard() {
    for step in ["1:2:0:TakeBack", "1:3:0:PhoneTakeBack"] {
        hides_no_fault("host", step, "", &[("twice", "it is neither taken back nor heard once")]);
    }
}

#[test]
fn a_message_sent_now_over_a_new_start_is_heard_once() {
    for step in ["1:2:0:SendNow", "1:3:0:PhoneNow"] {
        hides_no_fault("host", step, "", &[("unheard", UNHEARD), ("twice", UNHEARD)]);
    }
}

/// What went on can be through before the press arrives. That one is refused, and its window says so.
#[test]
fn what_comes_too_late_after_a_new_start_is_refused_and_said() {
    for verb in ["Stop", "TakeBack", "SendNow"] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["probe", "trace", "17", "host", &format!("1:2:0:{verb}"), "quick"])
            .output()
            .expect("a press that comes too late");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && log.contains(&format!("tried host !{verb}")), "{verb}: {log}");
    }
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
