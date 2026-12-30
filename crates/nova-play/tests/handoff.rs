use std::process::Command;

fn run(case: &str, actions: &str, code: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["handoff", "419", case, actions])
        .output()
        .expect("press from the displayed page");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(code), "{log}");
    log
}

#[test]
fn use_the_visible_version_on_the_phone() {
    let ordinary = run("send", "0,2", 0);
    assert!(ordinary.contains("sent shown=true, sent replacement=false, guest read replacement=false"), "{ordinary}");
    let held = run("send", "0,1", 0);
    assert!(held.contains("replacement reached the worker=true, guest read replacement=false"), "{held}");
    let planted = run("substitute", "0,2", 1);
    assert!(planted.contains("sent shown=false, sent replacement=true, guest read replacement=true"), "{planted}");
    assert!(planted.contains("minimal=2 replay nova-play handoff 419 substitute 0,2"), "{planted}");
}

#[test]
fn choose_a_second_draft_from_its_phone_preview() {
    for choice in ["take", "both", "leave"] {
        let log = run(choice, "0,2", 0);
        assert!(log.contains("choice used the displayed words, guest saw no draft"), "{log}");
    }
    let planted = run("skip", "0,2", 1);
    assert!(planted.contains("the preview choice was lost"), "{planted}");
    assert!(planted.contains("minimal=2 replay nova-play handoff 419 skip 0,2"), "{planted}");
}

#[test]
fn a_late_send_never_publishes_the_replacement_from_another_device() {
    let log = run("send", "0,1,2", 0);
    assert!(log.contains("sent replacement=false, guest read replacement=false"), "{log}");
    assert!(log.contains("replacement still saved=true"), "{log}");
}

#[test]
fn a_choice_on_the_old_preview_leaves_the_later_revision_alone() {
    for way in ["take", "both", "leave"] {
        let log = run(way, "0,1,2", 0);
        assert!(log.contains("replacement still saved=true"), "{log}");
        assert!(log.contains("guest read replacement=false"), "{log}");
    }
}
