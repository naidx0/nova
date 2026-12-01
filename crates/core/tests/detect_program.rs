//! Still-open S6 (T3 Code's per-provider "Binary path"): a provider pointed at a program runs through it, ahead of
//! PATH; a chosen program that is gone falls back to PATH; clearing it goes back to PATH.
#![cfg(unix)]
use sequence_core::detect::*;
use sequence_core::providers::builtin_registry;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn exe(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, "#!/bin/sh\necho 2.1.0\n").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[test]
fn a_chosen_program_comes_before_path_and_a_missing_one_falls_back() {
    let reg = builtin_registry();
    let (on_path, mine) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let path_claude = exe(on_path.path(), "claude");
    let path_codex = exe(on_path.path(), "codex");
    let chosen = exe(mine.path(), "claude-nightly");
    let path_var = on_path.path().to_string_lossy().into_owned();
    let of = |found: &[DetectedCli], kind: &str| {
        found
            .iter()
            .find(|d| d.kind == kind)
            .map(|d| d.path.clone())
    };

    let none = detect_with(&reg, &path_var, &BTreeMap::new());
    assert_eq!(
        none,
        detect_in(&reg, &path_var),
        "nothing chosen: PATH alone"
    );

    let mut programs = BTreeMap::from([("claude".to_string(), chosen.clone())]);
    let found = detect_with(&reg, &path_var, &programs);
    assert_eq!(
        of(&found, "claude"),
        Some(chosen.clone()),
        "the chosen program wins"
    );
    assert_eq!(
        of(&found, "codex"),
        Some(path_codex),
        "others still come from PATH"
    );
    assert_eq!(
        found.iter().filter(|d| d.kind == "claude").count(),
        1,
        "once"
    );
    let order: Vec<_> = found.iter().map(|d| d.kind.clone()).collect();
    assert_eq!(
        order,
        none.iter().map(|d| d.kind.clone()).collect::<Vec<_>>(),
        "in the registry's order"
    );

    // A provider that is not on PATH at all is found through its chosen program.
    programs.insert("gemini".into(), exe(mine.path(), "gem"));
    assert!(of(&detect_with(&reg, &path_var, &programs), "gemini").is_some());

    std::fs::remove_file(&chosen).unwrap();
    assert_eq!(
        of(&detect_with(&reg, &path_var, &programs), "claude"),
        Some(path_claude),
        "gone: back to PATH"
    );

    // The process-wide choice the shell sets is what `program` reads.
    set_program("claude", Some(PathBuf::from("/opt/claude")));
    assert_eq!(program("claude"), Some(PathBuf::from("/opt/claude")));
    set_program("claude", None);
    assert_eq!(program("claude"), None);
}
