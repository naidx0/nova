use std::process::Command;

fn play(case: &str, actions: &str, status: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .args(["draft", "253", case, actions])
        .output()
        .expect("carry an unsent message");
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(status), "{log}");
    log
}

#[test]
fn an_unfinished_sentence_reaches_the_phone_without_closing_the_laptop() {
    let day = play("carry", "0", 0);
    assert!(day.contains("1 drafts survived, 0 sends"), "{day}");
    let frozen = play("frozen", "0", 1);
    assert!(frozen.contains("phone opened the same room without the other draft"), "{frozen}");
}

#[test]
fn two_saves_need_two_answers_even_if_the_first_receipt_is_retired() {
    let day = play("revise", "0,1", 0);
    assert!(day.contains("1 drafts survived, 0 sends"), "{day}");
    assert!(day.contains("replaces=true stored=true heard=true row=true box=true"), "{day}");
    let unsaved = play("unsaved", "0,1", 1);
    assert!(unsaved.contains("no receipt on host"), "{unsaved}");
    let noack = play("noack", "0,1", 1);
    assert!(noack.contains("has no answer after five seconds"), "{noack}");
}
