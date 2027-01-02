//! Every test of this package in one program. One of them: `-E 'test(/^NAME::/)'`, with the name of its file.

/// So a test with an engine inside it can count the bytes that it holds. With nextest each has the program for itself.
#[global_allocator]
static HELD: peak_alloc::PeakAlloc = peak_alloc::PeakAlloc;

mod desk;
mod house;

mod accounts;
mod afar;
mod alive;
mod always;
mod answers;
mod asks;
mod awake;
mod back;
mod batches;
#[path = "../../nova-mcp/tests/between/mod.rs"]
#[allow(dead_code, reason = "the tests of the mailbox itself use more of it")]
mod between;
mod big;
mod brain;
mod bring;
mod browser;
mod builds;
mod busy;
mod by_word;
mod changes;
mod copies;
mod cuts;
mod decisions;
mod decisions_storm;
mod delete;
mod disk;
mod door;
mod door_calls;
mod door_faults;
mod door_storm;
mod drafts;
mod ended;
mod ended_read;
mod errands;
mod fits;
mod fork;
mod goals;
mod halts;
mod hands;
mod health;
mod held;
mod helpers;
mod jobs;
mod kill;
mod leave;
mod lends;
mod letters;
mod letters_tries;
mod library;
mod limits;
#[cfg(unix)]
mod logs;
mod loops;
mod meetings;
mod memory;
mod mends;
mod models;
mod newest;
mod now;
mod opened;
mod outside;
mod own;
mod pieces;
mod plans;
mod plans_storm;
mod ran;
mod reads;
mod remote;
mod rests;
mod rooms;
mod rooms_shared;
mod rooms_spaces;
mod rooms_storm;
mod routines;
mod routines_storm;
mod said;
mod servers;
mod signed;
mod signed_agents;
mod skills;
mod skills_gone;
mod skills_own;
mod soon;
mod sources;
mod speed;
mod starts;
mod straight;
mod swap;
mod swarm;
mod terminal;
mod thrift;
mod times;
mod tools;
mod tools_storm;
mod turns;
mod unused;
mod updates;
mod used_when;
mod waiting;
mod whereabouts;
mod windows;
mod works;
mod worn;

#[test]
fn every_file_is_in_it() {
    let (all, own): (&str, &[&str]) = (include_str!("all.rs"), &[]);
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")).expect("the tests") {
        let file = file.expect("a file").path();
        let name = file.file_stem().expect("a name").to_string_lossy().into_owned();
        if file.extension().is_some_and(|it| it == "rs") && name != "all" && !own.contains(&&*name) {
            assert!(
                all.contains(&format!("\nmod {name};")),
                "tests/{name}.rs never runs: it has no line in tests/all.rs"
            );
        }
    }
}

/// A pattern also fits what is somebody else's. What a test started it ends by its number, or with its group.
#[test]
fn nothing_ends_programs_by_their_name() {
    // In two parts, or this file would be one that does.
    let names = [concat!("p", "kill"), concat!("kill", "all")];
    let finds = |text: &str| {
        let mut words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        words.any(|it| names.contains(&it))
    };
    for planted in names.map(|it| format!("Command::new(\"/usr/bin/{it}\").args([\"-f\", at])")) {
        assert!(finds(&planted), "{planted}");
    }
    let native = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (mut left, mut read) = (vec![std::path::PathBuf::from(native)], 0);
    while let Some(folder) = left.pop() {
        for file in std::fs::read_dir(folder).expect("a folder").map(|it| it.expect("a file")) {
            let (path, kind) = (file.path(), file.file_type().expect("its kind"));
            let name = file.file_name().to_string_lossy().into_owned();
            // What was built lies in `target`, or in `target.noindex` where the system is not to look into it.
            if kind.is_dir() && !name.starts_with("target") && !name.starts_with('.') {
                left.push(path);
            } else if kind.is_file()
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                read += 1;
                assert!(!finds(&text), "{} ends programs by their name", path.display());
            }
        }
    }
    assert!(read > 500, "it read only {read} files");
}
