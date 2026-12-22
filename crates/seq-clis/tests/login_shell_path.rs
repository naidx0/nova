//! A GUI-launched app lacks the shell PATH, so the login shell is read once at launch — T3 Code's
//! `-ilc` probe (apps/server/src/os-jank.ts, MIT): PATH is printed between markers so profile
//! banners are cut away, under a hard timeout that kills a hung shell. `refresh_path_from_login_shell`
//! reports whether this process's PATH changed, so a CLI the launch-time scan missed can be
//! re-detected. The shells here are scripts in a tempdir, never the real $SHELL. One test, because
//! it edits this process's environment.
use seq_clis::*;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::time::{Duration, Instant};

/// The launcher's sparse PATH: `path_var` reaches for the shell only then.
#[cfg(unix)]
const SPARSE: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The hung shell's deadline here: the app's kill path, without waiting out its [`LOGIN_SHELL_TIMEOUT`].
#[cfg(unix)]
const DEADLINE: Duration = Duration::from_millis(300);

#[cfg(unix)]
fn fake_shell(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
#[test]
fn login_shell_path_markers_timeout_and_failures() {
    let dir = std::env::temp_dir().join(format!("seqc-login-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (one, two) = (dir.join("one"), dir.join("two"));
    let fake_path = format!("{}:{}", one.display(), two.display());
    let args_file = dir.join("args.txt");

    // A shell that wraps PATH in the markers, around banner noise: the marked value is taken and
    // the probe was interactive (`-ilc`, recorded from the script's $1).
    let good = fake_shell(
        &dir,
        "good",
        &format!(
            "printf '%s' \"$1\" > \"{}\"\necho banner-noise\nprintf '%s\\n' '__SEQ_PATH_START__'\nprintf '%s\\n' '{fake_path}'\nprintf '%s\\n' '__SEQ_PATH_END__'\necho trailing-noise\n",
            args_file.display()
        ),
    );
    std::env::set_var("SHELL", &good);
    std::env::set_var("PATH", SPARSE);
    assert_eq!(
        Shell::default().path_var().unwrap(),
        fake_path,
        "PATH between the markers is taken, banners ignored"
    );
    assert_eq!(
        std::fs::read_to_string(&args_file).unwrap(),
        "-ilc",
        "the read is an interactive login shell"
    );

    // The launch-time view was computed while the shell could not answer: no `one`.
    std::env::set_var("SHELL", "/nonexistent-seq-shell");
    assert!(
        !std::env::split_paths(&app_path()).any(|d| d == one),
        "control: the sparse launch PATH misses it"
    );

    // The refresh reports the change and merges: the shell's entries lead, directories only the
    // launcher env held keep their tail (T3's mergePathEntries).
    std::env::set_var("SHELL", &good);
    assert!(refresh_path_from_login_shell(), "PATH changed");
    let env: Vec<_> = std::env::split_paths(&std::env::var("PATH").unwrap()).collect();
    assert_eq!(
        env[..2],
        [one.clone(), two.clone()],
        "the shell's PATH leads"
    );
    assert!(
        env.contains(&PathBuf::from("/usr/bin")),
        "an inherited dir keeps its tail: {env:?}"
    );
    // `app_path` follows the new env PATH, so a re-detect finds what the sparse scan missed.
    assert!(
        std::env::split_paths(&app_path()).any(|d| d == one),
        "a re-detect sees the refreshed PATH"
    );
    // A shell answering the same PATH reports no change.
    assert!(
        !refresh_path_from_login_shell(),
        "unchanged PATH: nothing to re-probe"
    );

    // A hung shell is killed at the deadline, and PATH stays exactly as it was.
    assert_eq!(
        LOGIN_SHELL_TIMEOUT,
        Duration::from_secs(5),
        "a hung profile stalls a launch 5 s at most"
    );
    let hang = fake_shell(&dir, "hang", "sleep 30\n");
    std::env::set_var("SHELL", &hang);
    let before = std::env::var("PATH").unwrap();
    let t = Instant::now();
    assert!(
        !refresh_path_from_login_shell_with(DEADLINE),
        "timeout: no change"
    );
    let elapsed = t.elapsed();
    assert!(
        elapsed >= DEADLINE && elapsed < LOGIN_SHELL_TIMEOUT,
        "killed at the deadline, not at sleep's 30 s: {elapsed:?}"
    );
    assert_eq!(std::env::var("PATH").unwrap(), before, "PATH unchanged");
    // `path_var` errors out the same way instead of waiting forever.
    std::env::set_var("PATH", SPARSE);
    let t = Instant::now();
    assert!(
        Shell::default().path_var_with(DEADLINE).is_err(),
        "a hang is an error"
    );
    assert!(
        t.elapsed() >= DEADLINE && t.elapsed() < LOGIN_SHELL_TIMEOUT,
        "{:?}",
        t.elapsed()
    );
    assert_eq!(std::env::var("PATH").unwrap(), SPARSE);

    // A non-zero exit keeps PATH as it was too.
    let boom = fake_shell(&dir, "boom", "echo banner\nexit 3\n");
    std::env::set_var("SHELL", &boom);
    assert!(Shell::default().path_var().is_err(), "non-zero exit: Err");
    assert!(!refresh_path_from_login_shell());
    assert_eq!(std::env::var("PATH").unwrap(), SPARSE);

    // Output without the markers, or nothing between them, is no PATH.
    let bare = fake_shell(&dir, "bare", "echo '/x:/y'\n");
    std::env::set_var("SHELL", &bare);
    assert!(Shell::default().path_var().is_err(), "no markers: Err");
    let empty = fake_shell(
        &dir,
        "empty",
        "printf '%s\\n' '__SEQ_PATH_START__'\nprintf '%s\\n' '__SEQ_PATH_END__'\n",
    );
    std::env::set_var("SHELL", &empty);
    assert!(Shell::default().path_var().is_err(), "empty PATH: Err");
    assert!(!refresh_path_from_login_shell());
    assert_eq!(std::env::var("PATH").unwrap(), SPARSE);

    // A test profile keeps the PATH it was started with: the login shell would put the machine's own
    // folders ahead of the fakes, so a real `codex` would run. Here the shell names `one`, which holds a second `codex`.
    let fakes = dir.join("fakes");
    for d in [&fakes, &one] {
        std::fs::create_dir_all(d).unwrap();
        fake_shell(d, "codex", "exit 0\n");
    }
    let given = format!("{}:{SPARSE}", fakes.display());
    std::env::set_var("SHELL", &good);
    std::env::set_var("PATH", &given);
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", dir.join("profile"));
    assert!(!refresh_path_from_login_shell(), "no login shell read");
    assert_eq!(std::env::var("PATH").unwrap(), given, "PATH untouched");
    assert_eq!(app_path(), given, "no install folders joined");
    std::env::set_var("PATH", SPARSE);
    assert_eq!(
        Shell::default().path_var().unwrap(),
        SPARSE,
        "not even for a sparse PATH"
    );
    std::env::set_var("PATH", &given);
    let codex = detect()
        .into_iter()
        .find(|d| d.kind == "codex")
        .map(|d| d.path);
    assert_eq!(
        codex,
        Some(fakes.join("codex")),
        "the fake is the one that runs"
    );
    // Nor does it ask the network for anything (versions, installs, model lists): only this machine answers.
    let asked = CurlHttp
        .get("https://registry.npmjs.invalid/codex")
        .unwrap_err()
        .to_string();
    assert!(asked.contains("test profile"), "{asked}");
    assert!(remote_refused("https://api.github.com/repos/x/y"));
    for local in [
        "http://127.0.0.1:4010/v1/models",
        "http://localhost:11434/api/tags",
        "http://[::1]:8080/x",
        "file:///tmp/feed.json",
    ] {
        assert!(!remote_refused(local), "{local}");
    }
    // Control: without the profile the same shell leads, and its `codex` wins.
    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    assert!(
        refresh_path_from_login_shell(),
        "control: the shell is read"
    );
    let codex = detect()
        .into_iter()
        .find(|d| d.kind == "codex")
        .map(|d| d.path);
    assert_eq!(
        codex,
        Some(one.join("codex")),
        "control: the shell's folder leads"
    );
    assert!(
        !remote_refused("https://api.github.com/repos/x/y"),
        "control: a real profile asks"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Windows never spawns a shell for PATH (a process env already merges the machine and user PATH);
/// its refresh twin is T3's `refreshWindowsPath`: the profile's install folders join PATH, and the
/// return says whether any did.
#[cfg(windows)]
#[test]
fn refresh_reports_path_gained_dirs() {
    let dir = std::env::temp_dir().join(format!("seqc-loginw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let profile = dir.join("profile");
    std::fs::create_dir_all(profile.join(".local").join("bin")).unwrap();
    std::env::set_var("USERPROFILE", &profile);
    std::env::remove_var("APPDATA");
    std::env::remove_var("LOCALAPPDATA");
    std::env::set_var("PATH", r"C:\Windows\System32");

    assert!(refresh_path_from_login_shell(), "an install dir joins PATH");
    let dirs: Vec<_> = std::env::split_paths(&std::env::var("PATH").unwrap()).collect();
    assert!(
        dirs.contains(&profile.join(".local").join("bin")),
        "{dirs:?}"
    );
    assert!(
        !refresh_path_from_login_shell(),
        "nothing new: PATH is unchanged"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// An installer that ran after this process started put its folder in the registry's PATH, never in this process's.
#[cfg(windows)]
#[test]
fn a_check_again_reads_the_path_installers_changed() {
    let system = std::env::var("SystemRoot").unwrap() + "\\System32";
    let has = |path: &str| {
        std::env::split_paths(path).any(|d| d.as_os_str().eq_ignore_ascii_case(&system))
    };
    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    std::env::set_var("PATH", "C:\\only-here");
    assert!(!has(&app_path()), "control: not found before");
    assert!(refresh_path_from_login_shell());
    let path = std::env::var("PATH").unwrap();
    assert!(path.starts_with("C:\\only-here;"), "{path}");
    assert!(has(&app_path()));
    assert!(!refresh_path_from_login_shell(), "nothing new");
}
