use std::process::Command;

#[test]
fn a_developer_answers_one_of_two_waits_on_the_phone_with_a_sleeping_laptop() {
    let run = |case: &str| {
        let out =
            Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["inbox", "249", case]).output().expect("developer day");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        (out.status.code(), log)
    };
    let bad = [
        ("swapped", "receipt disagrees"),
        ("hide", "missing question"),
        ("wrong", "wrong answer"),
        ("return", "answered question came back"),
    ];
    // Each day has its own process and folder. One after the other they take minutes.
    std::thread::scope(|all| {
        for (case, why) in bad {
            all.spawn(move || {
                let (status, log) = run(case);
                assert_eq!(status, Some(1), "{log}");
                assert!(log.contains(why), "{log}");
            });
        }
        let (status, day) = run("clean");
        assert_eq!(status, Some(0), "{day}");
        assert!(day.contains("4 agents, 2 questions, 1 running, 1 finished"), "{day}");
        assert!(day.contains("1 answer saved, 1 question left, 0 duplicate answers"), "{day}");
        assert!(day.contains("phone receipt matches the question and choice"), "{day}");
        assert!(day.contains("PASS"), "{day}");
    });
}

#[test]
fn both_sundays_keep_their_closing_times_and_the_second_gets_one_receipt() {
    for actions in ["0", "0,4"] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["inbox", "251", "details", actions])
            .output()
            .expect("the phone's two choices");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        assert!(log.contains(r#"["Sunday","Sunday"]"#), "{log}");
        if actions == "0,4" {
            assert!(log.contains("phone receipt matches the question and choice"), "{log}");
            assert!(log.contains("1 answer saved, 0 question left, 0 duplicate answers"), "{log}");
        }
    }
}

#[test]
fn use_the_inbox_even_when_a_round_trip_takes_more_than_half_a_second() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["inbox", "245", "distant"])
        .output()
        .expect("long round trip");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{log}");
    assert!(log.contains("1 answer saved, 1 question left"), "{log}");
}

#[test]
fn two_closing_times_must_be_distinguishable_before_the_person_answers() {
    for (case, status, message) in [("stated", 0, "Closes at five"), ("flatten", 1, "question or choices changed")] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["inbox", "251", case, "0"])
            .output()
            .expect("read a choice from the phone");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(status), "{log}");
        assert!(log.contains(message), "{log}");
    }
}
