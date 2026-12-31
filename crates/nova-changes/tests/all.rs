//! Every test of this package in one program. One of them: `-E 'test(/^NAME::/)'`, with the name of its file.

mod world;

<<<<<<< the-base
mod books;
||||||| 0ab364b94b
=======
mod big;
>>>>>>> as-it-was
mod both;
mod clears;
mod clears_storm;
mod copies;
mod folder;
mod goes;
mod index;
mod odd;
mod out;
mod pull;
mod speed;
mod storm;
mod turns;
mod walk;

#[test]
fn every_file_is_in_it() {
    let (all, own): (&str, &[&str]) = (include_str!("all.rs"), &["calls", "held", "steps"]);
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
