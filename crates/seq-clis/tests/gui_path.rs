//! A Finder-launched app gets the launcher's sparse PATH (/usr/bin:/bin:/usr/sbin:/sbin), not the terminal's. The app
//! still finds an agent CLI installed by Homebrew, npm (a global prefix) or a native installer (~/.local/bin): the
//! detector adds those folders. Fake folders under a temp root and home; no real CLI runs.
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn program(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, "#!/bin/sh\necho 1.0.0\n").unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_gui_launch_still_finds_clis_in_homebrew_npm_and_local_bin() {
    let t = std::env::temp_dir().join(format!("seqc-gui-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (root, home) = (t.join("root"), t.join("home"));
    program(&root.join("opt/homebrew/bin/claude"));
    program(&home.join(".npm-global/bin/codex"));
    program(&home.join(".local/bin/grok"));
    // Negative control: a file that cannot run is no CLI, even in an install folder.
    std::fs::write(home.join(".local/bin/cursor-agent"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        home.join(".local/bin/cursor-agent"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    std::fs::create_dir_all(home.join(".bun")).unwrap(); // no bin inside: not added
    let minimal = "/usr/bin:/bin:/usr/sbin:/sbin";
    let kinds = |path: &str| {
        let mut k: Vec<String> = sequence_core::detect::detect_with(
            sequence_core::providers::registry(),
            path,
            &Default::default(),
        )
        .into_iter()
        .filter(|d| d.path.starts_with(&t))
        .map(|d| d.kind)
        .collect();
        k.sort();
        k
    };
    assert!(
        kinds(minimal).is_empty(),
        "control: the sparse PATH alone finds none of them"
    );
    let dirs = seq_clis::unix_install_dirs(&home, &root, None, &|p| p.is_dir());
    assert!(
        !dirs.contains(&home.join(".bun/bin")),
        "a folder that is not there is not added: {dirs:?}"
    );
    let path = seq_clis::with_install_dirs(minimal, &dirs);
    assert!(
        path.starts_with(minimal),
        "the person's own PATH stays first: {path}"
    );
    assert_eq!(
        kinds(&path),
        ["claude", "codex", "grok"],
        "Homebrew, npm's global folder and ~/.local/bin, and not the file that cannot run: {path}"
    );
    let custom = t.join("npm-prefix");
    program(&custom.join("bin/gemini"));
    let with_prefix = seq_clis::with_install_dirs(
        minimal,
        &seq_clis::unix_install_dirs(&home, &root, Some(&custom), &|p| p.is_dir()),
    );
    assert!(
        kinds(&with_prefix).contains(&"gemini".to_string()),
        "NPM_CONFIG_PREFIX's bin: {with_prefix}"
    );
    let _ = std::fs::remove_dir_all(&t);
}
