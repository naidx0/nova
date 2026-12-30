use std::process::Command;
fn run(case: &str, actions: &str, status: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .env_remove("TOKEN")
        .args(["shelf", "401", case, actions])
        .output()
        .expect("try a private tool");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(status), "{log}");
    log
}

#[test]
fn newly_published_tools_and_the_master_switch_reach_every_owned_window() {
    let log = run("restock", "0,1,2,3", 0);
    assert!(log.contains("3 tools became 4, none while off, 4 in the other project after restart"), "{log}");
    let missed = run("old", "0,1", 1);
    assert!(missed.contains("the new tool is missing after refresh"), "{missed}");
    assert!(missed.contains("minimal=2 replay nova-play shelf 401 old 0,1"), "{missed}");
}

#[test]
fn a_project_switch_survives_a_cut_and_restart_without_leaking_to_other_projects() {
    let log = run("shop", "0,1,2,3", 0);
    assert!(log.contains("1 lookup, 1 project off, 1 still on, 0 servers after removal"), "{log}");
    let stale = run("lefton", "0,1", 1);
    assert!(stale.contains("project switch differs from the press"), "{stale}");
    assert!(stale.contains("minimal=2 replay nova-play shelf 401 lefton 0,1"), "{stale}");
}

#[test]
fn count_what_the_tool_ran_independently_of_the_chat() {
    let log = run("twice", "0", 1);
    assert!(log.contains("expected one lookup, saw 2"), "{log}");
    assert!(log.contains("minimal=1 replay nova-play shelf 401 twice 0"), "{log}");
}
