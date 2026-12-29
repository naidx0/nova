use std::process::Command;
fn play(case: &str) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["stream", "371", case])
        .output()
        .expect("read a running reply");
    (out.status.code(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}
#[test]
fn a_short_cut_reports_every_stalled_reader_and_keeps_the_five_second_verdict() {
    let (code, log) = play("brief");
    assert_eq!(code, Some(0), "{log}");
    assert!(log.contains("240 numbers in order, 1 later reply on all four screens"), "{log}");
    let (code, log) = play("gaps");
    assert_eq!(code, Some(1), "{log}");
    assert!(log.contains("FAIL hole readers [1, 3]"), "{log}");
    assert!(log.contains("minimal=2 replay nova-play stream 371 gaps 0,1"), "{log}");
    for at in [5, 60] {
        for who in 0..4 {
            assert!(
                log.lines().any(|s| s.starts_with(&format!("+{at}s window={who} ")) && s.contains("items_ms=")),
                "{log}"
            );
        }
    }
}

#[test]
fn wake_in_the_middle_of_a_reply_without_gaps_before_the_next_message() {
    for case in ["tunnel", "cold"] {
        let (code, log) = play(case);
        assert_eq!(code, Some(0), "{log}");
        assert!(log.contains("240 numbers in order, 1 later reply on all four screens"), "{log}");
    }
    let (code, log) = play("hole");
    assert_eq!(code, Some(1), "{log}");
    assert!(log.contains("phone lost part of the reply"), "{log}");
    assert!(log.contains("minimal=2 replay nova-play stream 371 hole 0,1"), "{log}");
}

#[test]
fn a_disagreement_outside_the_starting_project_is_named_until_it_is_repaired() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["trace", "353", "window", "19:2:0:PlanTell", "shadow"])
        .output()
        .expect("play a stale helper");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{log}");
    assert!(log.contains("FAIL stale window 1 disagrees with the host on Basket 19"), "{log}");
    for at in [5, 60] {
        assert!(
            log.lines().any(|l| l.starts_with(&format!("+{at}s "))
                && l.contains("window=1")
                && l.ends_with("row=Basket 19 fields=line")),
            "{log}"
        );
    }
    assert!(log.contains("minimal=1"), "{log}");
}

#[test]
fn the_inbox_opens_the_right_talk_if_the_office_was_quiet() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["errand", "255", "second", "0"])
        .output()
        .expect("answer after the shift");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{log}");
    assert!(log.contains("Answer reaches original talk=true"), "{log}");
}

#[test]
fn the_running_talk_follows_its_owner_onto_a_new_network() {
    let (code, log) = play("owner");
    assert_eq!(code, Some(0), "{log}");
    assert!(log.contains("240 numbers in order, 1 later reply on all four screens"), "{log}");
}

#[test]
fn a_change_of_network_needs_no_later_message_to_finish_the_reply() {
    for (args, later) in [(&["371", "owner", "0,1"][..], 0), (&["17", "platform"][..], 1)] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("stream").args(args).output().expect("commute");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        assert!(log.contains(&format!("240 numbers in order, {later} later reply on all four screens")), "{log}");
    }
}
