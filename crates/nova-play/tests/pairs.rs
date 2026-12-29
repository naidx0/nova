use std::{
    io::Write,
    process::{Command, Stdio},
};

fn score(text: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nova-play"))
        .arg("pairs")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("score process");
    child.stdin.take().expect("input").write_all(text.as_bytes()).expect("send actions");
    child.wait_with_output().expect("score")
}

#[test]
fn count_actual_neighbors_with_direction_refusal_and_day_boundaries() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("catalog").output().expect("catalog");
    let catalog = String::from_utf8(out.stdout).expect("names");
    let names: Vec<_> = catalog.lines().collect();
    let possible = names.len().pow(2);
    let (a, b, c) = (names[0], names[1], names[2]);
    let result = score(&format!("tried cut {a} {b} {a} !{c}\ntried cut {c} {a} {b}\ntried sleep {a} {a}\n"));
    let words = String::from_utf8(result.stdout).expect("summary");
    assert!(result.status.success(), "{words}");
    assert!(words.contains(&format!("cut tried=4/{possible} accepted=3/{possible}")), "{words}");
    assert!(words.contains(&format!("sleep tried=1/{possible} accepted=1/{possible}")), "{words}");
    assert!(words.contains(&format!("slow tried=0/{possible} accepted=0/{possible}")), "{words}");
    assert!(!score(&format!("tried cut {a} ParkThread\n")).status.success());
    assert!(!score(&format!("tried impossible {a} {a}\n")).status.success());
}

#[path = "../src/order.rs"]
mod order;

#[test]
fn every_shift_together_visits_all_pairs_even_for_a_composite_number_of_actions() {
    use std::collections::BTreeSet;
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("catalog").output().expect("catalog");
    let catalog = String::from_utf8(out.stdout).expect("names");
    let list: Vec<_> = catalog.lines().collect();
    for n in [list.len(), 1, 2, 6, 12] {
        let seen = |full: bool| {
            let mut pairs = BTreeSet::new();
            for shift in usize::from(!full)..n {
                let day = order::route(&list[..n], 17, shift);
                pairs.extend(day.windows(2).map(|pair| (pair[0], pair[1])));
            }
            pairs
        };
        assert_eq!(seen(true).len(), n * n);
        assert!(seen(false).len() < n * n, "no repeat presses without the first day");
    }
}
