//! A crash in one run ends that run, not the app: the boundary around a run (seq-shell `supervise.rs`) only sees a panic
//! that unwinds, and the tests that prove it run in debug builds, which always unwind. So the shipped app's release
//! profile says `unwind`. seqd keeps `abort`: unwinding costs it 35% and breaks its 6 MiB cap, and each seqd is already
//! one process per run.
use std::path::Path;

fn manifest(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The `panic` value of `[profile.release]`, or `None` when the section does not set it.
fn release_panic(toml: &str) -> Option<String> {
    let toml = format!("\n{toml}");
    let (_, section) = toml.split_once("\n[profile.release]\n")?;
    let section = section.split_once("\n[").map_or(section, |(s, _)| s);
    section.lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        (key.trim() == "panic").then(|| value.trim().trim_matches('"').to_string())
    })
}

#[test]
fn the_app_release_unwinds_and_seqd_aborts() {
    assert_eq!(
        release_panic(&manifest("native/Cargo.toml")).as_deref(),
        Some("unwind"),
        "native/Cargo.toml [profile.release] must say panic = \"unwind\": under abort no run's crash can be caught"
    );
    assert_eq!(
        release_panic(&manifest("Cargo.toml")).as_deref(),
        Some("abort"),
        "Cargo.toml [profile.release] keeps panic = \"abort\": seqd's size cap"
    );
}

#[test]
fn the_check_reads_the_release_section_only() {
    let toml = "[package]\nname = \"x\"\n\n[profile.release]\nlto = true\npanic = \"abort\"\n\n[profile.dev]\npanic = \"unwind\"\n";
    assert_eq!(release_panic(toml).as_deref(), Some("abort"));
    assert_eq!(
        release_panic("[profile.release]\nlto = true\n\n[profile.dev]\npanic = \"unwind\"\n"),
        None
    );
    assert_eq!(release_panic("[profile.dev]\npanic = \"abort\"\n"), None);
}
