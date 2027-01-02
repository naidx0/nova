//! Every test of this package in one program. One of them: `-E 'test(/^NAME::/)'`, with the name of its file.

mod world;

mod accounts;
mod addresses;
mod ahead;
mod aside;
mod batches;
mod beside;
mod bundles;
mod came;
mod carries;
mod chapters;
mod does;
mod door;
mod drafts;
mod folds_tries;
mod fork;
mod gives;
mod habits;
mod halts;
mod heads;
mod health;
mod helpers;
mod hints;
mod inbox;
mod learns;
mod leaving;
mod letters_tries;
mod library;
mod listed;
mod moments;
mod names;
mod never;
mod notice;
mod opens;
mod panels;
mod picker;
mod plans;
mod proof;
mod proof_storm;
mod read_proof;
mod real;
mod saw;
mod sees;
mod shots;
mod signed;
mod skills;
mod sources;
mod storm;
mod swap;
mod turns;
mod unused;
mod uses;
mod waits;
mod weighs;
mod whence;
mod works;
mod wrote;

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
