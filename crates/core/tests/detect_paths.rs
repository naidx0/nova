//! Where agent CLIs are looked for: the profile folders on Windows and the PATH rules of
//! `detect_in` (extensions, spaces, quoting, order).
use sequence_core::detect::*;
use std::path::{Path, PathBuf};

fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |k| {
        pairs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    }
}

fn names(dirs: &[PathBuf]) -> Vec<String> {
    dirs.iter()
        .map(|d| d.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn user_dirs_come_from_the_profile_when_appdata_is_missing() {
    let env = env_of(&[("USERPROFILE", "C:/Users/devuser Smith")]);
    let got = names(&windows_user_bin_dirs(&env, &|_| true));
    assert_eq!(
        got,
        [
            "C:/Users/devuser Smith/.local/bin",
            "C:/Users/devuser Smith/AppData/Roaming/npm",
            "C:/Users/devuser Smith/AppData/Local/Microsoft/WinGet/Links",
            "C:/Users/devuser Smith/AppData/Local/pnpm",
            "C:/Users/devuser Smith/AppData/Local/Volta/bin",
            "C:/Users/devuser Smith/.bun/bin",
            "C:/Users/devuser Smith/scoop/shims",
            "C:/Users/devuser Smith/.opencode/bin",
        ]
    );
}

#[test]
fn redirected_appdata_wins_and_homedrive_stands_in_for_userprofile() {
    let env = env_of(&[
        ("USERPROFILE", "C:/Users/devuser"),
        ("APPDATA", "D:/Roam"),
        ("LOCALAPPDATA", "D:/Local"),
    ]);
    let got = names(&windows_user_bin_dirs(&env, &|_| true));
    assert!(got.contains(&"D:/Roam/npm".to_string()), "{got:?}");
    assert!(got.contains(&"D:/Local/pnpm".to_string()), "{got:?}");
    assert!(
        got.contains(&"C:/Users/devuser/.local/bin".to_string()),
        "{got:?}"
    );

    let env = env_of(&[("HOMEDRIVE", "C:"), ("HOMEPATH", "/Users/devuser")]);
    let got = names(&windows_user_bin_dirs(&env, &|_| true));
    assert_eq!(got[0], "C:/Users/devuser/.local/bin");
    // An empty USERPROFILE is as good as none.
    let env = env_of(&[
        ("USERPROFILE", ""),
        ("HOMEDRIVE", "C:"),
        ("HOMEPATH", "/Users/m"),
    ]);
    assert_eq!(
        names(&windows_user_bin_dirs(&env, &|_| true))[0],
        "C:/Users/m/.local/bin"
    );
}

#[test]
fn no_profile_means_no_guessing_and_missing_folders_are_dropped() {
    let none = env_of(&[]);
    assert!(windows_user_bin_dirs(&none, &|_| true).is_empty());
    let env = env_of(&[("USERPROFILE", "C:/Users/devuser")]);
    assert!(windows_user_bin_dirs(&env, &|_| false).is_empty());
    let only_npm = windows_user_bin_dirs(&env, &|p: &Path| {
        p.to_string_lossy()
            .replace('\\', "/")
            .ends_with("Roaming/npm")
    });
    assert_eq!(names(&only_npm), ["C:/Users/devuser/AppData/Roaming/npm"]);
}

#[test]
fn extra_dirs_are_appended_once_and_never_outrank_path() {
    // No drive letters here: PATH is split on `:` on Unix.
    let extra: Vec<PathBuf> = ["/u/max/.local/bin", "/u/max/AppData/Roaming/npm"]
        .map(PathBuf::from)
        .to_vec();
    let join = |v: &[&str]| {
        std::env::join_paths(v)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    // The same folder under another case, slash style or with a trailing slash is already there.
    for have in [
        "/U/MAX/.LOCAL/BIN",
        r"\u\max\.local\bin",
        "/u/max/.local/bin/",
    ] {
        let got = with_extra_dirs(&join(&["/d/tools", have]), &extra);
        let dirs: Vec<_> = std::env::split_paths(&got).collect();
        assert_eq!(dirs.len(), 3, "{have}: {got}");
        assert_eq!(dirs[0], PathBuf::from("/d/tools"), "PATH order kept");
        assert_eq!(dirs[1], PathBuf::from(have), "PATH order kept");
        assert_eq!(dirs[2], extra[1]);
    }
    // Plain case: both appended after PATH, in order; an empty PATH gives just the extras.
    let got = with_extra_dirs(&join(&["/d/tools"]), &extra);
    let dirs: Vec<_> = std::env::split_paths(&got).collect();
    assert_eq!(dirs.len(), 3);
    assert_eq!(dirs[1], extra[0]);
    assert_eq!(dirs[2], extra[1]);
    assert_eq!(
        std::env::split_paths(&with_extra_dirs("", &extra)).count(),
        2
    );
    assert_eq!(with_extra_dirs("/d/tools", &[]), "/d/tools");
}

#[cfg(not(windows))]
#[test]
fn off_windows_the_path_is_left_alone() {
    assert_eq!(path_with_user_dirs("/usr/bin:/bin"), "/usr/bin:/bin");
}

// ---------- detect_in on Windows ----------

#[cfg(windows)]
mod win {
    use super::*;
    // Only the Windows module calls detect_in(registry(), ..); imported here so the file is clippy-clean off Windows (#741).
    use sequence_core::providers::registry;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("seqd win {tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }
    fn path_of(dirs: &[&Path]) -> String {
        std::env::join_paths(dirs)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn exe_and_cmd_are_found_and_the_extensionless_npm_script_is_not() {
        let d = tmp("ext");
        let (a, b) = (d.join("Max Smith").join("bin"), d.join("npm"));
        touch(&a.join("claude.exe"));
        touch(&b.join("codex.cmd"));
        // npm's sh script and its PowerShell twin must not count on their own.
        touch(&b.join("gemini"));
        touch(&b.join("gemini.ps1"));
        let found = detect_in(registry(), &path_of(&[&a, &b]));
        let got: Vec<_> = found
            .iter()
            .map(|f| {
                (
                    f.kind.as_str(),
                    f.path.file_name().unwrap().to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("claude", "claude.exe".to_string()),
                ("codex", "codex.cmd".to_string())
            ]
        );
        assert!(found[0].path.starts_with(&a), "paths with spaces survive");
    }

    #[test]
    fn path_order_then_exe_before_cmd_decide_the_winner() {
        let d = tmp("order");
        let (a, b) = (d.join("a"), d.join("b"));
        touch(&a.join("claude.cmd"));
        touch(&b.join("claude.exe"));
        let got = detect_in(registry(), &path_of(&[&a, &b]));
        assert_eq!(got.len(), 1, "one entry per tool");
        assert!(got[0].path.ends_with("a\\claude.cmd"), "{:?}", got[0].path);
        touch(&a.join("claude.exe"));
        let got = detect_in(registry(), &path_of(&[&a, &b]));
        assert!(got[0].path.ends_with("a\\claude.exe"), "{:?}", got[0].path);
    }

    #[test]
    fn quoted_empty_and_missing_entries_do_not_hide_an_install() {
        let d = tmp("quoted");
        let bin = d.join("Program Files").join("tool bin");
        touch(&bin.join("cursor-agent.exe"));
        let raw = format!(";\"{}\";;C:\\not\\here;", bin.display());
        let got = detect_in(registry(), &raw);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, "cursor");
        // Negative control: the same PATH without the folder finds nothing.
        assert!(detect_in(registry(), ";;C:\\not\\here;").is_empty());
    }
}

#[test]
fn machine_wide_installs_of_gh_are_found_without_a_profile() {
    // The GitHub CLI's MSI puts gh in Program Files; a running app has not seen that PATH change.
    let env = env_of(&[
        ("ProgramFiles", "C:/Program Files"),
        ("ProgramData", "C:/ProgramData"),
    ]);
    assert_eq!(
        names(&windows_user_bin_dirs(&env, &|_| true)),
        [
            "C:/Program Files/GitHub CLI",
            "C:/ProgramData/chocolatey/bin"
        ]
    );
    // After the profile folders, so a profile install keeps its priority; a missing folder is dropped.
    let env = env_of(&[
        ("USERPROFILE", "C:/Users/devuser"),
        ("ProgramFiles", "C:/Program Files"),
    ]);
    let got = names(&windows_user_bin_dirs(&env, &|_| true));
    assert_eq!(got.last().unwrap(), "C:/Program Files/GitHub CLI");
    assert!(
        windows_user_bin_dirs(&env, &|p: &Path| p.to_string_lossy().contains("scoop"))
            .iter()
            .all(|d| d.to_string_lossy().contains("scoop"))
    );
}

/// Review 6 ("add all the providers T3 Code has"): Kiro's `kiro-cli` and fx's `fx` on PATH are found as the agents
/// `kiro` and `fx`, named as T3 Code names them, next to the ones Sequence knew.
#[cfg(unix)]
#[test]
fn kiro_and_fx_on_path_are_found_by_their_own_names() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    for b in ["kiro-cli", "fx", "codex"] {
        let p = dir.path().join(b);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // Devin is also found at its app's own path, outside PATH, on a Mac that has Devin.app: only what this PATH
    // holds is the subject here.
    let found: Vec<_> = detect_in(
        sequence_core::providers::registry(),
        &dir.path().to_string_lossy(),
    )
    .into_iter()
    .filter(|c| c.path.starts_with(dir.path()))
    .collect();
    let got: Vec<(&str, &str)> = found
        .iter()
        .map(|c| (c.kind.as_str(), c.name.as_str()))
        .collect();
    assert_eq!(got, [("codex", "Codex"), ("kiro", "Kiro"), ("fx", "fx")]);
    assert!(found.iter().all(|c| c.path.starts_with(dir.path())));
}
