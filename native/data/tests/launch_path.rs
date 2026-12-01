//! Provider doctor step 1 (one detector): a Finder-launched app starts on the launcher's sparse PATH, while a terminal
//! one inherits the profile's. At launch the app takes the login shell's PATH, so the runs and `gh`, which read the
//! process PATH, find the CLIs Settings finds. Its own test binary: it edits this process's PATH and SHELL.

#[cfg(unix)]
#[test]
fn a_sparse_launch_path_finds_the_login_shells_clis_after_launch() {
    use std::os::unix::fs::PermissionsExt;
    let exec = |p: &std::path::Path, body: &str| {
        std::fs::write(p, body).unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let dir = std::env::temp_dir().join(format!("nova-launch-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("brew-bin");
    std::fs::create_dir_all(&bin).unwrap();
    exec(&bin.join("claude"), "#!/bin/sh\necho 1.0.0\n");
    let shell = dir.join("login-shell");
    exec(&shell, &format!("#!/bin/sh\nprintf '%s\\n' '__SEQ_PATH_START__'\nprintf '%s\\n' '{}:/usr/bin:/bin'\nprintf '%s\\n' '__SEQ_PATH_END__'\n", bin.display()));
    std::env::set_var("SHELL", &shell);
    std::env::set_var("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    let on_path = || nova_data::sequence_core::detect::detect_on(&std::env::var("PATH").unwrap()).into_iter().any(|c| c.path.starts_with(&bin));
    assert!(!on_path(), "control: the sparse launch PATH misses the CLI");
    assert!(nova_data::launch_env(), "the launch takes the login shell's PATH");
    assert!(on_path(), "the process PATH (runs, gh) now finds the CLI the login shell sees");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app proper calls it before GPUI (and its threads) start; scenes and tests, which read no data, do not.
#[test]
fn the_app_takes_the_login_path_before_anything_starts() {
    let main = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../app/src/main.rs")).unwrap();
    let (call, gpui) = (main.find("nova_data::launch_env()"), main.find("gpui_platform::application()"));
    assert!(call.is_some(), "main calls nova_data::launch_env()");
    assert!(call < gpui, "before GPUI starts");
}
