use std::process::Command;

fn play(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).args(args).output().expect("run nova-play");
    let words = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), words)
}

#[test]
fn two_computers_and_a_cut_lose_no_words() {
    let (ok, words) = play(&["day", "17"]);
    assert!(ok && words.contains("hosts=2 desks=2") && words.contains("kinds=10") && words.contains("PASS"), "{words}");
}

#[test]
fn one_missing_word_is_red_and_replays_alone() {
    let (ok, words) = play(&["day", "17", "lost"]);
    assert!(!ok && words.contains("FAIL lost") && words.contains("minimal=1"), "{words}");
    let again = words.lines().find_map(|line| line.strip_prefix("replay nova-play ")).expect("replay command");
    let (ok, words) = play(&again.split_whitespace().collect::<Vec<_>>());
    assert!(!ok && words.contains("FAIL lost") && words.contains("minimal=1"), "{words}");
}
