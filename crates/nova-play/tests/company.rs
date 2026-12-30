use std::process::Command;

#[test]
fn the_phone_and_guest_join_the_other_three_computers() {
    let result = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["company", "17"]).output().expect("company day");
    let words = String::from_utf8(result.stdout).expect("summary");
    assert!(result.status.success(), "{words}\n{}", String::from_utf8_lossy(&result.stderr));
    assert!(words.contains("hosts=3 desks=3 phone=1 guest=1"), "{words}");
    assert!(words.contains("PASS"), "{words}");
}

#[test]
fn each_plant_has_its_own_alarm_and_a_short_replay() {
    let result = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("controls").output().expect("check the checks");
    let words = String::from_utf8(result.stdout).expect("summary");
    assert!(result.status.success(), "{words}\n{}", String::from_utf8_lossy(&result.stderr));
    for kind in ["lost", "doubled", "stale", "hole", "guest", "writers", "wait", "returned"] {
        let line = words.lines().find(|line| line.starts_with(&format!("caught {kind} "))).expect("fault detected");
        assert!(line.contains("replay nova-play company "), "{line}");
        let size: usize = line
            .split("minimal=")
            .nth(1)
            .expect("size")
            .split_whitespace()
            .next()
            .expect("steps")
            .parse()
            .expect("number");
        assert!((1..=4).contains(&size), "{line}");
    }
    assert!(words.contains("8 controls passed"), "{words}");
}
#[test]
fn the_phone_knows_when_its_owner_wrote_the_line() {
    let run = |fault: &str| {
        Command::new(env!("CARGO_BIN_EXE_nova-play"))
            .args(["voices", "17", fault, "mine"])
            .output()
            .expect("check phone authorship")
    };
    let ok = run("clean");
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    assert!(String::from_utf8_lossy(&ok.stdout).contains("PASS"));
    let wrong = run("author");
    assert_eq!(wrong.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("FAIL author"));
    assert!(String::from_utf8_lossy(&wrong.stdout).contains("minimal=1"));
}
