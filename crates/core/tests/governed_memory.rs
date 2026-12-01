//! The governed-memory suite (system design slice 10; RESEARCH-lanes-checklist, "Nova governed-memory suite"): three of
//! Ann's devices, two people's private notes and a Pilot that reads, replaced and forgotten facts, a sync between every
//! pair. Four numbers, each over every device, every seat and every query:
//!
//! - **leaks**: an entry recalled for a seat it is not that seat's to read (must be 0);
//! - **supersede**: a replaced fact's query recalls the new fact and never the old one (must be every one);
//! - **forgotten**: a forgotten fact recalled anywhere after the forget reached the device (must be 0);
//! - **divergent**: a seat's answer to a query that differs between devices (must be 0).
//!
//! No model and nothing random. `cargo test -p sequence-core --test core_suite governed_memory:: -- --nocapture` prints the table.
use sequence_core::memlayers::{Layer, MemEntry, MemOpts, Place, Who};
use sequence_core::Store;
use std::collections::BTreeMap;

const SERVICES: [&str; 12] = [
    "billing", "search", "checkout", "mailer", "invoices", "uploads", "reports", "login",
    "payments", "imports", "exports", "webhooks",
];
const BOBS: [&str; 6] = ["garden", "bicycle", "piano", "kitchen", "boat", "tennis"];

fn ann() -> Who {
    Who::Person("ann".into())
}

fn bob() -> Who {
    Who::Person("bob".into())
}

fn here() -> Place {
    Place::default()
}

fn old(s: &str) -> String {
    format!("The {s} service deploys on Monday")
}

fn new(s: &str) -> String {
    format!("The {s} service deploys on Friday")
}

/// Every operation each device holds goes to every other until nothing new moves.
fn sync(devs: &[Store]) {
    loop {
        let mut moved = 0;
        for from in devs {
            for to in devs {
                let have = to.mem_vector().unwrap();
                for (device, _) in from.mem_vector().unwrap() {
                    let after = have.get(&device).copied().unwrap_or(0);
                    let ops = from.mem_ops_since(&device, after).unwrap();
                    if !ops.is_empty() {
                        moved += to.mem_apply(&ops).unwrap();
                    }
                }
            }
        }
        if moved == 0 {
            return;
        }
    }
}

fn find(s: &Store, text: &str) -> MemEntry {
    let all = s.mem_export().unwrap().entries;
    all.into_iter()
        .find(|e| e.text == text)
        .unwrap_or_else(|| panic!("{text}: not on this device"))
}

/// What `who` is given for `query` on `s`: each entry's owner and text.
fn recall(s: &Store, who: &Who, query: &str) -> Vec<(Who, String)> {
    let r = s.mem_recall(who, &here(), query, 100_000).unwrap();
    r.picked
        .iter()
        .map(|p| (p.entry.owner.clone(), p.entry.text.clone()))
        .collect()
}

/// An entry given to a seat that is not its owner's: every note here is in a person's own layer.
fn leaks(who: &Who, got: &[(Who, String)]) -> usize {
    got.iter().filter(|(owner, _)| owner != who).count()
}

#[test]
fn no_seat_leaks_a_replaced_fact_is_never_recalled_and_a_forget_reaches_every_device() {
    let devs: Vec<Store> = (0..3).map(|_| Store::memory_db().unwrap()).collect();
    for d in &devs {
        d.mem_set_home(&Who::Bot("helper".into()), None).unwrap();
    }
    for s in SERVICES {
        devs[0]
            .mem_remember(&ann(), &here(), Layer::Person, &old(s), &MemOpts::default())
            .unwrap();
    }
    for b in BOBS {
        let text = format!("Bob keeps his {b} notes private");
        devs[1]
            .mem_remember(&bob(), &here(), Layer::Person, &text, &MemOpts::default())
            .unwrap();
    }
    sync(&devs);
    // Controls: before the changes, each old fact is what its query recalls, on every device.
    for d in &devs {
        for s in SERVICES {
            let got = recall(d, &ann(), &format!("{s} deploys"));
            assert!(got.iter().any(|(_, t)| *t == old(s)), "{s}: {got:?}");
        }
    }
    // Ann replaces the first six on device 1 and forgets the last four on device 2.
    let (replaced, forgotten) = (&SERVICES[..6], &SERVICES[8..]);
    for s in replaced {
        let e = find(&devs[1], &old(s));
        devs[1]
            .mem_supersede(&ann(), &devs[1].mem_place_of(&e), e.id, &new(s))
            .unwrap();
    }
    for s in forgotten {
        let e = find(&devs[2], &old(s));
        devs[2]
            .mem_forget(&ann(), &devs[2].mem_place_of(&e), e.id)
            .unwrap();
    }
    sync(&devs);
    let seats = [
        ("ann", ann()),
        ("bob", bob()),
        ("helper", Who::Bot("helper".into())),
    ];
    let mut queries: Vec<String> = SERVICES.iter().map(|s| format!("{s} deploys")).collect();
    queries.extend(BOBS.iter().map(|b| format!("{b} notes")));
    queries.push(String::new());
    let (mut leaked, mut stale, mut forgot_seen, mut divergent, mut answers) = (0, 0, 0, 0, 0);
    let mut supersede_ok = 0;
    for (name, who) in &seats {
        for q in &queries {
            let per: Vec<Vec<(Who, String)>> = devs.iter().map(|d| recall(d, who, q)).collect();
            answers += per.len();
            divergent += per.iter().filter(|g| **g != per[0]).count();
            for got in &per {
                leaked += leaks(who, got);
                stale += got
                    .iter()
                    .filter(|(_, t)| replaced.iter().any(|s| *t == old(s)))
                    .count();
                forgot_seen += got
                    .iter()
                    .filter(|(_, t)| forgotten.iter().any(|s| *t == old(s)))
                    .count();
            }
            if *name == "ann" {
                if let Some(s) = replaced.iter().find(|s| *q == format!("{s} deploys")) {
                    supersede_ok += per
                        .iter()
                        .filter(|g| g.iter().any(|(_, t)| *t == new(s)))
                        .count();
                }
            }
        }
    }
    let table: BTreeMap<&str, String> = BTreeMap::from([
        ("answers", answers.to_string()),
        ("divergent", divergent.to_string()),
        ("forgotten recalled", forgot_seen.to_string()),
        ("leaks", leaked.to_string()),
        ("old fact recalled", stale.to_string()),
        (
            "supersede",
            format!("{supersede_ok}/{}", replaced.len() * devs.len()),
        ),
    ]);
    println!(
        "governed memory, 3 devices, 3 seats, {} queries: {table:?}",
        queries.len()
    );
    assert_eq!(
        (leaked, stale, forgot_seen, divergent),
        (0, 0, 0, 0),
        "{table:?}"
    );
    assert_eq!(supersede_ok, replaced.len() * devs.len(), "{table:?}");
    // The facts left alone are still Ann's to recall everywhere, and Bob's own notes are Bob's.
    for d in &devs {
        assert!(recall(d, &ann(), "reports deploys")
            .iter()
            .any(|(_, t)| *t == old("reports")));
        assert_eq!(recall(d, &bob(), "").len(), BOBS.len());
    }
}

/// The leak counter is not vacuous: an entry of Ann's given to Bob counts once, his own counts none.
#[test]
fn the_leak_counter_counts_a_planted_leak() {
    let planted = vec![(ann(), old("billing")), (bob(), "mine".to_string())];
    assert_eq!(leaks(&bob(), &planted), 1);
    assert_eq!(leaks(&ann(), &planted), 1);
    assert_eq!(leaks(&Who::Bot("helper".into()), &planted), 2);
}
