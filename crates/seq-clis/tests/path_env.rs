//! `path_var` takes the PATH the caller already resolved: a terminal-spawned seqd inherits the
//! profile PATH, so the login-shell read is wasted work. Only a sparse launcher env (the GUI
//! default) still spawns the shell. One test, because it edits this process's environment.
#![cfg(unix)]
use seq_clis::*;

#[test]
fn path_var_prefers_a_populated_env_over_the_login_shell() {
    let a = std::env::temp_dir().join(format!("seqc pa-{}", std::process::id()));
    let b = std::env::temp_dir().join(format!("seqc pb-{}", std::process::id()));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let env = format!("{}:{}", a.display(), b.display());
    std::env::set_var("PATH", &env);
    // A shell path that cannot spawn: if `path_var` falls back to the login shell, it fails.
    std::env::set_var("SHELL", "/nonexistent-seq-test-shell");

    let got = Shell::default().path_var().unwrap();
    let dirs: Vec<_> = std::env::split_paths(&got).collect();
    assert_eq!(dirs, vec![a.clone(), b.clone()], "env PATH wins: {got}");

    // The launcher-style PATH still reaches for the shell (and fails here, which proves it tried).
    std::env::set_var("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    assert!(Shell::default().path_var().is_err());
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}
