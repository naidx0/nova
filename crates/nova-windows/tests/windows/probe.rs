//! By hand on a hidden desktop. NOVA_TIMES sets the sample size and NOVA_LOAD adds up to six busy threads.

use std::time::{Duration, Instant};

use crate::world::{Specimen, World, hidden, ms, now};

fn trials() -> usize {
    let number = |name, default| std::env::var(name).map_or(default, |n| n.parse::<usize>().unwrap());
    // The hidden test process ends with the last trial.
    for _ in 0..number("NOVA_LOAD", 0).min(6) {
        std::thread::spawn(|| {
            let mut x = 0u64;
            loop {
                x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
            }
        });
    }
    number("NOVA_TIMES", 10)
}

fn heard(it: &Specimen) -> bool {
    let start = Instant::now();
    while it.did().is_empty() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let n = it.did().iter().filter(|l| *l == "busy").count();
    assert!(n < 2, "twice");
    n == 1
}

#[test]
#[ignore = "by hand"]
fn lost() {
    if !hidden("probe::lost") {
        return;
    }
    let times = trials();
    let (mut got, mut told) = (0, 0);
    for _ in 0..times {
        let it = Specimen::new("page", &[]);
        let w = World::new();
        let id = w.windows.lend(it.id()).unwrap();
        let from = now();
        let said = w.run(id, "press('Get busy')");
        let took = ms(now() - from);
        let busy = heard(&it);
        got += usize::from(busy);
        told += usize::from(!said.text.is_empty());
        println!("{} after {took:.0} ms {:?} {}", if busy { "heard" } else { "LOST" }, said.end, said.text);
    }
    let lost = times - got;
    println!("SUM {got} heard, {lost} lost, {told} told");
    assert_eq!((lost, told), (0, 0));
}

#[test]
#[ignore = "by hand"]
fn responding() {
    if !hidden("probe::responding") {
        return;
    }
    let it = Specimen::new("page", &[]);
    let w = World::new();
    let id = w.windows.lend(it.id()).unwrap();
    let start = now();
    w.look(id);
    println!("look {:.1}", ms(now() - start));
    std::thread::sleep(Duration::from_secs(1));
    for i in 1..=20 {
        let from = now();
        let said = w.run(id, "press('Save')");
        println!("press {i} {:.1} {:?} {}", ms(now() - from), said.end, said.text);
        assert_eq!(said.end, nova_windows::End::Done);
        assert!(said.text.is_empty());
    }
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(it.did(), vec!["save"; 20]);
}
