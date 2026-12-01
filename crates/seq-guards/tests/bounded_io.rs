//! Reads of files and commands that can be hostile go through the bounded helpers (docs/reviews perf W7, W8).
fn src(rel: &str) -> String {
    std::fs::read_to_string(format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The production part of a file: everything before its first test module.
fn production(s: &str) -> &str {
    s.split("#[cfg(test)]").next().unwrap_or(s)
}

#[test]
fn git_runs_through_run_bounded() {
    let g = src("crates/seq-shell/src/peers/git.rs");
    assert!(
        !production(&g).contains(".output()"),
        "peers/git.rs: use run_bounded"
    );
    // The shell's projects.rs (the one allowed `.output()`, the folder dialog) went with the
    // retired app (issue #230); if the native app grows the same call it needs this check back.
}

#[test]
fn project_files_are_read_through_read_capped() {
    for f in [
        "crates/core/src/projectfiles.rs",
        "crates/core/src/artifacts.rs",
    ] {
        let s = src(f);
        let p = production(&s);
        for bad in ["fs::read(", "fs::read_to_string("] {
            assert!(
                !p.contains(bad),
                "{f}: use sequence_core::fsx::read_capped, not {bad}"
            );
        }
    }
}
