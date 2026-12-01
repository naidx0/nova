//! A run with fake agent CLIs must never touch the person's own data. Tests and QA drivers put fake `claude` and `codex`
//! on PATH; their replies ("config_dir=... got: ...") then land as chats in whatever store the process opened, and the
//! store of a run with no data folder of its own is the person's.
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// File names the fixture fakes (tests/fixtures/fake-bins) are installed under.
const FAKE_NAMES: &[&str] = &["fake-claude", "fake-codex", "fake-acp", "fake-pi"];

/// A switch that is on: set, and not empty or `0`.
fn on(v: Option<&OsStr>) -> bool {
    v.and_then(OsStr::to_str)
        .map(str::trim)
        .is_some_and(|v| !v.is_empty() && v != "0")
}

/// Why this environment is a fake-CLI run, or `None`: `SEQ_FAKES` or `SEQUENCE_FAKE_AGENT` on, or a PATH folder that is
/// named `fake-bin*` or holds one of the fixture fakes. `has` says whether a file exists.
pub fn fake_signal(
    seq_fakes: Option<&OsStr>,
    fake_agent: Option<&OsStr>,
    path: Option<&OsStr>,
    has: &dyn Fn(&Path) -> bool,
) -> Option<String> {
    if on(seq_fakes) {
        return Some("SEQ_FAKES is set".into());
    }
    if on(fake_agent) {
        return Some("SEQUENCE_FAKE_AGENT is set".into());
    }
    let dirs: Vec<PathBuf> = std::env::split_paths(path?).collect();
    dirs.into_iter().find_map(|d| {
        let named = d.components().any(|c| {
            c.as_os_str()
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("fake-bin")
        });
        let holds = FAKE_NAMES
            .iter()
            .any(|n| has(&d.join(n)) || has(&d.join(format!("{n}.cmd"))));
        (named || holds).then(|| format!("fake agent CLIs are on PATH ({})", d.display()))
    })
}

/// [`fake_signal`] on this process's environment.
pub fn env_signal() -> Option<String> {
    let var = |k| std::env::var_os(k);
    fake_signal(
        var("SEQ_FAKES").as_deref(),
        var("SEQUENCE_FAKE_AGENT").as_deref(),
        var("PATH").as_deref(),
        &|p| p.exists(),
    )
}

/// A test profile: `SEQUENCE_DEBUG_PROFILE` names a throwaway folder. Such a run stays on exactly what it was started
/// with: its PATH is never widened (no login shell, no install folders), and no model server on this computer is asked.
pub fn test_profile_in(profile: Option<&OsStr>) -> bool {
    profile.is_some_and(|v| !v.is_empty())
}

/// [`test_profile_in`] on this process's environment.
pub fn test_profile() -> bool {
    test_profile_in(std::env::var_os("SEQUENCE_DEBUG_PROFILE").as_deref())
}

/// Refuses a fake-CLI run whose store is the person's. `isolated` is whether the run keeps its data in a folder of
/// its own; `how` says how to give it one.
pub fn refuse(
    signal: Option<String>,
    isolated: bool,
    store: &Path,
    how: &str,
) -> Result<(), String> {
    match signal {
        Some(why) if !isolated => Err(format!(
            "Refusing to start: {why}, but this run would use your own Sequence data in {}. A test or QA run needs a folder of its own: {how}",
            store.display()
        )),
        _ => Ok(()),
    }
}

/// seqd's rule: `data_explicit` is `--data` or `SEQUENCE_DATA`; `home_default` is the folder it would use instead.
pub fn check_data(data_explicit: bool, home_default: &Path) -> Result<(), String> {
    refuse(
        env_signal(),
        data_explicit,
        home_default,
        "set SEQUENCE_DATA (or pass --data) to a throwaway folder.",
    )
}

/// The home folder from the two variables: USERPROFILE first on Windows, HOME elsewhere; empty counts as missing.
/// With neither it is an error: no caller may guess a folder.
pub fn home_in(
    userprofile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    windows: bool,
) -> Result<PathBuf, String> {
    let (first, second) = if windows {
        (userprofile, home)
    } else {
        (home, userprofile)
    };
    first
        .filter(|v| !v.is_empty())
        .or(second.filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .ok_or_else(|| {
            "Could not find your home folder: HOME and USERPROFILE are both unset.".into()
        })
}

/// The data folder: `explicit` (`--data`), then `SEQUENCE_DATA`, then `<home>/.sequence`, which a fake-CLI run
/// (`signal`) may not use.
pub fn data_dir_in(
    explicit: Option<PathBuf>,
    env_data: Option<std::ffi::OsString>,
    userprofile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    windows: bool,
    signal: Option<String>,
) -> Result<PathBuf, String> {
    if let Some(d) = explicit.filter(|p| !p.as_os_str().is_empty()) {
        return Ok(d);
    }
    if let Some(d) = env_data.filter(|v| !v.is_empty()) {
        return Ok(d.into());
    }
    let dir = home_in(userprofile, home, windows)?.join(".sequence");
    refuse(
        signal,
        false,
        &dir,
        "set SEQUENCE_DATA (or pass --data) to a throwaway folder.",
    )?;
    Ok(dir)
}

/// [`home_in`] on this process's environment.
pub fn user_home() -> Result<PathBuf, String> {
    home_in(
        std::env::var_os("USERPROFILE"),
        std::env::var_os("HOME"),
        cfg!(windows),
    )
}

/// [`data_dir_in`] on this process's environment.
pub fn data_dir(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    data_dir_in(
        explicit,
        std::env::var_os("SEQUENCE_DATA"),
        std::env::var_os("USERPROFILE"),
        std::env::var_os("HOME"),
        cfg!(windows),
        env_signal(),
    )
}

/// The app keeps its chats in the debug hook's profile, else in the OS app-data folder, which `APPDATA` and
/// `USERPROFILE` do not move on Windows. A run is isolated by the hook, or by a data folder of its own with the store
/// in the temp folder (a throwaway HOME).
pub fn app_rule(
    signal: Option<String>,
    hook: bool,
    data_explicit: bool,
    store_dir: &Path,
    temp: &Path,
) -> Result<(), String> {
    let under = |a: &Path, b: &Path| {
        let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        let b = norm(b);
        norm(a) == b || norm(a).starts_with(&format!("{}/", b.trim_end_matches('/')))
    };
    refuse(
        signal,
        hook || (data_explicit && under(store_dir, temp)),
        store_dir,
        "start it with scripts/drive.mjs launch, or set SEQUENCE_DEBUG_PORT and SEQUENCE_DEBUG_PROFILE (and SEQUENCE_DATA) to a throwaway folder.",
    )
}

/// [`app_rule`] on this process's environment.
pub fn check_app(hook: bool, data_explicit: bool, store_dir: &Path) -> Result<(), String> {
    app_rule(
        env_signal(),
        hook,
        data_explicit,
        store_dir,
        &std::env::temp_dir(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn missing_home_is_an_error_never_a_guess() {
        assert!(home_in(None, None, false).is_err());
        assert!(home_in(os(""), os(""), true).is_err());
        assert_eq!(home_in(None, os("/h"), false).unwrap(), PathBuf::from("/h"));
        assert_eq!(
            home_in(os("C:/u"), os("/h"), true).unwrap(),
            PathBuf::from("C:/u")
        );
        assert_eq!(
            home_in(os("C:/u"), os("/h"), false).unwrap(),
            PathBuf::from("/h")
        );
    }

    #[test]
    fn data_dir_order_and_fake_refusal() {
        let sig = || Some("SEQ_FAKES is on".to_string());
        let explicit = Some(PathBuf::from("/x"));
        assert_eq!(
            data_dir_in(explicit, os("/env"), None, None, false, sig()).unwrap(),
            PathBuf::from("/x")
        );
        assert_eq!(
            data_dir_in(None, os("/env"), None, None, false, sig()).unwrap(),
            PathBuf::from("/env")
        );
        assert_eq!(
            data_dir_in(None, None, None, os("/h"), false, None).unwrap(),
            PathBuf::from("/h/.sequence")
        );
        assert!(data_dir_in(None, None, None, os("/h"), false, sig()).is_err());
        assert!(data_dir_in(None, None, None, None, false, None).is_err());
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-fakeguard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn join(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }
    /// `C:/<rel>` on Windows; elsewhere a folder under the temp dir, since `:` separates PATH entries there.
    fn dir(rel: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:/{rel}"))
        } else {
            std::env::temp_dir().join("seq-fakeguard-paths").join(rel)
        }
    }
    fn sig(path: &OsStr) -> Option<String> {
        fake_signal(None, None, Some(path), &|p| p.exists())
    }

    #[test]
    fn a_fake_bins_folder_on_path_is_a_fake_run() {
        let p = join(&[&dir("Windows"), &dir("repo/tests/fixtures/fake-bins")]);
        let why = sig(&p).expect("fake-bins on PATH");
        assert!(why.contains("fake-bins"), "{why}");
        let p = join(&[&dir("tmp/profile/fake-bin")]);
        assert!(
            sig(&p).is_some(),
            "the driver's per-profile fake-bin folder"
        );
    }

    #[test]
    fn a_folder_holding_a_fake_cli_is_a_fake_run_whatever_it_is_called() {
        let d = tmp("named");
        let p = join(&[&d]);
        assert!(sig(&p).is_none(), "an empty folder is not");
        std::fs::write(d.join("fake-claude"), "").unwrap();
        assert!(sig(&p).is_some(), "fake-claude inside");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_explicit_switches_are_fake_runs_and_zero_or_empty_is_off() {
        let on = |a: Option<&str>, b: Option<&str>| {
            fake_signal(a.map(OsStr::new), b.map(OsStr::new), None, &|_| false)
        };
        assert!(on(Some("1"), None).is_some(), "SEQ_FAKES");
        assert!(on(None, Some("1")).is_some(), "SEQUENCE_FAKE_AGENT");
        assert!(
            on(None, Some("C:/x/fake.cmd")).is_some(),
            "SEQUENCE_FAKE_AGENT as a path"
        );
        for off in [None, Some(""), Some("0"), Some("  ")] {
            assert!(on(off, off).is_none(), "{off:?}");
        }
    }

    #[test]
    fn an_ordinary_path_is_not_a_fake_run() {
        let p = join(&[&dir("Windows/System32"), &dir("Program Files/Git/cmd")]);
        assert!(sig(&p).is_none());
    }

    #[test]
    fn a_fake_run_on_the_persons_own_store_is_refused_plainly() {
        let e = refuse(
            Some("fake-bins on PATH".into()),
            false,
            Path::new("C:/Users/x/.sequence"),
            "set SEQUENCE_DATA",
        )
        .expect_err("refused");
        assert!(
            e.contains(".sequence")
                && e.contains("fake-bins on PATH")
                && e.contains("set SEQUENCE_DATA"),
            "{e}"
        );
        assert!(
            refuse(Some("x".into()), true, Path::new("/t"), "h").is_ok(),
            "its own folder"
        );
        assert!(
            refuse(None, false, Path::new("/t"), "h").is_ok(),
            "not a fake run"
        );
    }

    #[test]
    fn seqd_needs_a_data_folder_of_its_own_only_with_fakes() {
        // The environment of this test process decides the signal, so the data rule is checked through `refuse`.
        assert!(check_data(true, Path::new("/home/x/.sequence")).is_ok());
    }

    #[test]
    fn the_app_is_isolated_by_the_hook_or_a_store_in_temp() {
        let sig = || Some("fake-bins on PATH".to_string());
        let appdata = Path::new("C:/Users/x/AppData/Roaming/io.sequence");
        let temp = std::env::temp_dir();
        let inside = temp.join("seq-home/.local/share/io.sequence");
        assert!(
            app_rule(sig(), true, true, appdata, &temp).is_ok(),
            "the hook moves the store"
        );
        assert!(
            app_rule(sig(), false, true, appdata, &temp).is_err(),
            "SEQUENCE_DATA alone does not move the OS app-data folder"
        );
        assert!(
            app_rule(sig(), false, false, &inside, &temp).is_err(),
            "a store in temp with no data folder of its own"
        );
        assert!(
            app_rule(sig(), false, true, &inside, &temp).is_ok(),
            "a store in temp and its own data folder"
        );
        assert!(
            app_rule(None, false, false, appdata, &temp).is_ok(),
            "no fakes, the person's own app"
        );
    }
}
