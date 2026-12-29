use std::process::Command;

#[test]
fn direct_traces_never_relay_and_lossy_traces_really_drop_packets() {
    let play = |day: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["trace", "431", day, "6:0:0:Rename,10:2:0:Say"])
            .output()
            .expect("try the two routes");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        let label = format!("line {day} ");
        let line = log.lines().find_map(|l| l.strip_prefix(&label)).expect("which line carried the press");
        let value = |what: &str| {
            line.split_whitespace()
                .find_map(|part| part.strip_prefix(what))
                .and_then(|n| n.parse::<usize>().ok())
                .expect("one measured counter")
        };
        let bytes = value("bytes=");
        assert!(bytes > 0, "{log}");
        (bytes, value("relay="), value("dropped="))
    };
    let (_, relay, drops) = play("direct");
    assert_eq!(relay, 0);
    assert_eq!(drops, 0);
    let (total, relay, drops) = play("loss");
    assert_eq!(relay, total);
    assert!(drops > 0);
}

#[test]
fn a_day_with_sleep_skew_and_two_kinds_of_restart() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["weather", "17"]).output().expect("changing line");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{log}");
    for day in ["clear", "cut", "slow", "sleep", "move", "skew", "window", "host"] {
        assert!(log.contains(&format!("{day} PASS")), "{log}");
    }
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("pairs").output().expect("route table");
    assert!(out.status.success());
    let table = String::from_utf8(out.stdout).expect("route names");
    let days: Vec<_> = table.lines().map(|l| l.split_once(' ').expect("day and count").0).collect();
    assert!(days.contains(&"direct") && days.contains(&"loss"), "{table}");
    let passed: Vec<_> = log.lines().filter_map(|s| s.strip_suffix(" PASS")).collect();
    assert_eq!(passed, days, "{log}");
    assert!(log.contains(&format!("{} days passed", days.len())), "{log}");
}

#[test]
fn the_other_screen_follows_a_move_when_the_host_changes_networks() {
    for day in ["cut", "move"] {
        let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["trace", "17", day, "74:1:1:Move"])
            .output()
            .expect("one move");
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        assert!(log.contains(&format!("tried {day} Move")), "{log}");
    }
}
