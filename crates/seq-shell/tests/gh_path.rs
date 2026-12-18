//! The PR panel, ship, merge and the GitHub station find `gh` on the app's own PATH (`seq_clis::app_path`: the login
//! shell's plus the install folders such as `~/.local/bin`), never the raw process PATH. A Finder launch gets a bare
//! PATH, so the raw one made the panel say "gh is not installed" for a `gh` in `~/.local/bin`.

use std::path::Path;

fn src(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn raw_path_reads(text: &str) -> usize {
    text.matches("env::var_os(\"PATH\")").count()
}

#[test]
fn gh_lookups_use_the_apps_path_not_the_raw_process_path() {
    // Positive control: the scan sees the one read that stays (the CLI detect cache compares the raw value on purpose).
    assert_eq!(raw_path_reads(&src("commands.rs")), 1, "commands.rs");
    for rel in ["live/worktree.rs", "v2_bridge/stations.rs"] {
        assert_eq!(
            raw_path_reads(&src(rel)),
            0,
            "{rel} reads the raw PATH for gh"
        );
    }
}
