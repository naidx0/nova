use std::{collections::BTreeSet, process::Command};
fn play(args: &[&str], status: i32) -> String {
    let r = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(args).output().expect("play");
    let log = format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
    assert_eq!(r.status.code(), Some(status), "{log}");
    log
}

#[test]
fn a_short_run_has_one_complete_round_on_every_route_and_only_one_seed() {
    let table = play(&["pairs"], 0);
    let days: BTreeSet<_> = table.lines().map(|l| l.split_whitespace().next().unwrap()).collect();
    let runs = play(&["cases", "431"], 0);
    let rounds: BTreeSet<_> =
        runs.lines().filter_map(|l| l.strip_prefix("ok round 431 ")).map(|l| l.strip_suffix(" 1").unwrap()).collect();
    assert_eq!(days, rounds);
    assert_eq!(runs.lines().collect::<BTreeSet<_>>().len(), runs.lines().count());
    assert!(runs.lines().all(|l| l.split_whitespace().nth(2) == Some("431")));
    assert!(runs.contains("ok budget 431"));
    assert!(runs.contains("ok handoff 431 send"));
    assert!(runs.contains("guest handoff 431 substitute"));
    assert!(runs.contains("ok plan 431 three"));
}

#[test]
fn a_probe_keeps_the_failure_but_does_not_spend_the_short_run_shrinking() {
    let good = play(&["probe", "trace", "17", "host", "36:2:0:StopCall"], 0);
    assert!(good.contains("PASS"), "{good}");
    let bad = play(&["probe", "trace", "17", "host", "36:2:0:StopCall", "mute"], 1);
    assert!(bad.contains("FAIL silent"), "{bad}");
    assert!(!bad.contains("minimal="), "{bad}");
}

#[test]
fn putting_off_a_question_holds_also_over_a_new_start() {
    let steps = "19:2:0:Later,83:3:0:InboxUndo,84:3:0:PhoneAside";
    let live = play(&["probe", "trace", "17", "clear", steps], 0);
    assert!(live.contains("tried clear Later InboxUndo PhoneAside"), "{live}");
    let again = play(&["probe", "trace", "17", "host", steps], 0);
    assert!(again.contains("tried host Later InboxUndo PhoneAside"), "{again}");
    for step in steps.split(',') {
        let gone = play(&["probe", "trace", "17", "host", step, "over"], 1);
        assert!(gone.contains("FAIL answer"), "{gone}");
    }
}

#[test]
fn start_the_slow_trip_only_once_the_phone_has_a_live_fragment() {
    let slow = play(&["probe", "stream", "17", "slow"], 0);
    assert!(slow.contains("before departure:"), "{slow}");
    assert!(slow.contains("240 numbers in order, 1 later reply on all four screens"), "{slow}");
}

#[test]
fn a_shared_copy_a_personal_name_and_a_guest_leaving_have_independent_checks() {
    for (step, plant, alarm) in [
        ("20:4:0:PhoneRead", "misread", "copy"),
        ("21:3:0:PhoneName", "misname", "name"),
        ("22:4:0:PhoneLeave", "stay", "leave"),
    ] {
        let good = play(&["probe", "trace", "17", "clear", step], 0);
        assert!(good.contains("tried clear Phone"), "{good}");
        let bad = play(&["probe", "trace", "17", "clear", step, plant], 1);
        assert!(bad.contains(&format!("FAIL {alarm} ")), "{bad}");
    }
}

#[test]
fn a_closed_reader_needs_a_fresh_press_and_the_right_copy() {
    for day in ["host", "sleep", "cut"] {
        let steps = "20:4:0:PhoneRead,21:4:0:PhoneRead";
        let log = play(&["probe", "trace", "17", day, steps], 0);
        assert!(log.contains("read again"), "{log}");
        assert!(log.contains("?PhoneRead"), "{log}");
        let damaged = play(&["probe", "trace", "17", day, steps, "misread"], 1);
        assert!(damaged.contains("FAIL copy"), "{damaged}");
    }
}
