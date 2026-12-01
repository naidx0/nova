//! Source guards: tests that scan the tree for repo rules (no U+00B7, no token reads, ToS lint, no console windows, no
//! network code in seqd). They read files as text and need no other crate, so they live here, in a crate with no
//! dependencies. `cargo test -p seq-guards` runs all of them. Keep this crate free of dependencies.

use std::path::{Path, PathBuf};

/// Repo root for source scans: honors `SEQ_GUARDS_ROOT` so a single compiled binary can scan any worktree.
pub fn repo_root() -> PathBuf {
    if let Ok(v) = std::env::var("SEQ_GUARDS_ROOT") {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_root_defaults_to_workspace_root() {
        if std::env::var_os("SEQ_GUARDS_ROOT").is_none() {
            let root = repo_root();
            assert!(
                root.join("Cargo.toml").is_file(),
                "expected workspace Cargo.toml at {}",
                root.display()
            );
        }
    }
}
