//! Depth tests for pure logic: Windows path rules, install-method classification, version parsing
//! and ordering, latest-version sources, pins and the update decision. Runs on every platform.
use seq_clis::*;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

struct FakeHttp(Vec<(&'static str, &'static str)>);
impl Http for FakeHttp {
    fn get(&self, url: &str) -> Result<String> {
        self.0
            .iter()
            .find(|(u, _)| *u == url)
            .map(|(_, b)| b.to_string())
            .ok_or_else(|| Error::Http(format!("404 {url}")))
    }
}

fn install(tool: &str, path: &str, version: Option<&str>) -> CliInstall {
    let p = PathBuf::from(path);
    CliInstall {
        tool: tool.into(),
        method: classify(&p),
        path: p.clone(),
        real_path: p,
        version: version.map(String::from),
        shadowed_by: None,
        pinned: None,
    }
}

// ---------- Windows path helpers ----------

#[test]
fn strip_verbatim_drops_only_the_verbatim_prefix() {
    for (from, to) in [
        (
            r"\\?\C:\Users\devuser Smith\npm\claude.cmd",
            r"C:\Users\devuser Smith\npm\claude.cmd",
        ),
        (r"\\?\UNC\srv\share\bin\gh.exe", r"\\srv\share\bin\gh.exe"),
        // Not verbatim, or verbatim to something that is not a drive path: untouched.
        (
            r"C:\Users\devuser\claude.cmd",
            r"C:\Users\devuser\claude.cmd",
        ),
        (r"\\srv\share\gh.exe", r"\\srv\share\gh.exe"),
        (r"\\?\Volume{1234}\x.exe", r"\\?\Volume{1234}\x.exe"),
        ("/usr/bin/gh", "/usr/bin/gh"),
        ("", ""),
    ] {
        assert_eq!(strip_verbatim(Path::new(from)), PathBuf::from(to), "{from}");
    }
}

// Windows only: PATH splits on `;` and joins with `\` only there (std::env::split_paths, Path::join), and the
// resolver only runs on Windows. Elsewhere this test cannot express what it checks.
#[cfg(windows)]
#[test]
fn bare_names_resolve_through_path_in_extension_order() {
    let have = |files: &'static [&'static str]| {
        move |p: &Path| {
            files
                .iter()
                .any(|f| p.to_string_lossy().eq_ignore_ascii_case(f))
        }
    };
    let path = r"C:\Program Files\nodejs;C:\Users\devuser Smith\AppData\Roaming\npm;";
    // npm.cmd in the first dir.
    let r = resolve_windows_program(
        "npm",
        path,
        &have(&[
            r"C:\Program Files\nodejs\npm.cmd",
            r"C:\Users\devuser Smith\AppData\Roaming\npm\npm.cmd",
        ]),
    );
    assert_eq!(r, Some(PathBuf::from(r"C:\Program Files\nodejs\npm.cmd")));
    // .exe beats .cmd in the same dir; an earlier dir beats a later .exe.
    let r = resolve_windows_program(
        "npm",
        path,
        &have(&[
            r"C:\Program Files\nodejs\npm.cmd",
            r"C:\Program Files\nodejs\npm.exe",
        ]),
    );
    assert_eq!(r, Some(PathBuf::from(r"C:\Program Files\nodejs\npm.exe")));
    let r = resolve_windows_program(
        "pnpm",
        path,
        &have(&[
            r"C:\Program Files\nodejs\pnpm.cmd",
            r"C:\Users\devuser Smith\AppData\Roaming\npm\pnpm.exe",
        ]),
    );
    assert_eq!(r, Some(PathBuf::from(r"C:\Program Files\nodejs\pnpm.cmd")));
    // A bare name with a directory is looked up beside itself, not on PATH.
    let r = resolve_windows_program(r"C:\tools\bun", path, &have(&[r"C:\tools\bun.exe"]));
    assert_eq!(r, Some(PathBuf::from(r"C:\tools\bun.exe")));
}

#[test]
fn names_with_an_extension_or_no_match_are_left_to_the_caller() {
    let all = |_: &Path| true;
    let none = |_: &Path| false;
    // Negative controls: the same lookup that finds `npm` must not touch these.
    assert!(resolve_windows_program("npm", r"C:\a", &all).is_some());
    assert_eq!(resolve_windows_program("npm.cmd", r"C:\a", &all), None);
    assert_eq!(
        resolve_windows_program(r"C:\a\claude.exe", r"C:\a", &all),
        None
    );
    assert_eq!(resolve_windows_program("npm", r"C:\a", &none), None);
    assert_eq!(resolve_windows_program("npm", "", &all), None, "empty PATH");
    // A dot in a directory name is not an extension.
    assert!(resolve_windows_program(r"C:\v1.2\bun", "", &all).is_some());
}

// ---------- classification ----------

#[test]
fn windows_install_methods_with_spaces_case_and_user_profiles() {
    for (p, m) in [
        // Volta keeps `Volta\` (no dot) under %LOCALAPPDATA% on Windows, `.volta` elsewhere.
        (
            r"C:\Users\devuser Smith\AppData\Local\Volta\bin\claude.exe",
            Method::Volta,
        ),
        (
            r"C:\Users\devuser\AppData\Local\Volta\tools\image\packages\@openai\codex\codex.cmd",
            Method::Volta,
        ),
        (r"C:\Users\devuser\.volta\bin\claude.exe", Method::Volta),
        // pnpm, bun.
        (
            r"C:\Users\devuser Smith\AppData\Local\pnpm\claude.cmd",
            Method::Pnpm,
        ),
        (r"C:\Users\devuser Smith\.bun\bin\claude.exe", Method::Bun),
        // Native installers under %USERPROFILE%.
        (
            r"C:\Users\devuser Smith\.local\bin\claude.exe",
            Method::Native,
        ),
        (
            r"C:\Users\devuser Smith\.local\share\claude\versions\2.1.296\claude.exe",
            Method::Native,
        ),
        (
            r"C:\Users\devuser Smith\.codex\packages\standalone\releases\0.162.1\codex.exe",
            Method::Native,
        ),
        // winget, in any case.
        (
            r"C:\USERS\MAX\APPDATA\LOCAL\MICROSOFT\WINGET\LINKS\CLAUDE.EXE",
            Method::Winget,
        ),
        // npm in the Roaming prefix and in an nvm node directory.
        (
            r"C:\Users\devuser Smith\AppData\Roaming\npm\codex.cmd",
            Method::Npm,
        ),
        (
            r"C:\Users\devuser\AppData\Roaming\nvm\v22.11.0\node_modules\@openai\codex\bin\codex.js",
            Method::Npm,
        ),
        // Scoop (changed contract, QA of the owner's machine Oct 22 2026): its apps and shims are Scoop installs, updated
        // with `scoop update <app>`; they used to be unknown, which offered an Update with no command behind it.
        (
            r"C:\Users\devuser Smith\scoop\apps\gh\current\gh.exe",
            Method::Scoop,
        ),
        (r"C:\Users\devuser Smith\scoop\shims\gh.exe", Method::Scoop),
        // Git for Windows ships its own usr\bin; that is not the Linux system prefix.
        (r"C:\Program Files\Git\usr\bin\gh.exe", Method::Unknown),
    ] {
        assert_eq!(classify(Path::new(p)), m, "{p}");
    }
}

#[test]
fn scoop_installs_get_a_scoop_plan_and_an_advisory_only_for_apps_scoop_does_not_carry() {
    // Changed contract (QA of the owner's machine, Oct 22 2026): gh from Scoop updates with `scoop update gh`.
    let gh = install(
        "gh",
        r"C:\Users\devuser Smith\scoop\apps\gh\current\gh.exe",
        Some("2.81.0"),
    );
    assert_eq!(gh.method, Method::Scoop);
    let p = plan(&gh, "2.82.0", vec![]);
    assert_eq!(p.argv, vec!["scoop", "update", "gh"]);
    assert!(!p.needs_privilege && !p.keep_previous && !p.pinnable);
    // An app Scoop is not known to carry keeps the advisory, and updating such a plan never runs anything.
    let odd = install(
        "claude",
        r"C:\Users\devuser Smith\scoop\apps\claude\current\claude.exe",
        Some("2.1.0"),
    );
    let p = plan(&odd, "2.1.308", vec![]);
    assert!(p.argv.is_empty() && !p.needs_privilege);
    let adv = p.advisory.clone().unwrap();
    assert!(
        adv.contains("scoop") && adv.contains("Update it the way you installed it"),
        "{adv}"
    );
    let c = Clis::memory().unwrap();
    let o = c
        .update(&odd, &p, &Idle, &[], &UpdateOptions::default())
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Skipped);
    assert!(c.history("claude").unwrap().is_empty());
}

#[test]
fn windows_update_plans_use_each_methods_own_installer() {
    let to = "2.2.0";
    for (tool, path, argv) in [
        (
            "claude",
            r"C:\Users\devuser\AppData\Local\pnpm\claude.cmd",
            vec!["pnpm", "add", "-g", "@anthropic-ai/claude-code@2.2.0"],
        ),
        (
            "claude",
            r"C:\Users\devuser\.bun\bin\claude.exe",
            vec!["bun", "add", "-g", "@anthropic-ai/claude-code@2.2.0"],
        ),
        (
            "codex",
            r"C:\Users\devuser\AppData\Local\Volta\bin\codex.exe",
            vec!["volta", "install", "@openai/codex@2.2.0"],
        ),
        (
            "claude",
            r"C:\Users\devuser Smith\AppData\Roaming\npm\claude.cmd",
            vec!["npm", "install", "-g", "@anthropic-ai/claude-code@2.2.0"],
        ),
        (
            "claude",
            r"C:\Users\devuser Smith\.local\bin\claude.exe",
            vec![
                r"C:\Users\devuser Smith\.local\bin\claude.exe",
                "install",
                "2.2.0",
            ],
        ),
    ] {
        let i = install(tool, path, Some("2.1.0"));
        let p = plan(&i, to, vec![]);
        assert_eq!(p.argv, argv, "{path}");
        assert!(p.pinnable && !p.needs_privilege, "{path}");
        assert!(
            !p.argv
                .iter()
                .any(|a| a == "sudo" || a == "doas" || a == "runas"),
            "{path}"
        );
    }
}

// ---------- version parsing and ordering ----------

#[test]
fn parse_version_reads_real_cli_output_and_rejects_junk() {
    for (text, want) in [
        ("2.1.296 (Claude Code)", Some("2.1.296")),
        ("2.1.296 (Claude Code)\r\n", Some("2.1.296")),
        ("v2.1.296", Some("2.1.296")),
        ("codex-cli 0.163.0-beta.2", Some("0.163.0-beta.2")),
        ("codex-cli 0.163.0-rc.1+build.5", Some("0.163.0-rc.1")),
        (
            "gh version 2.81.0 (2025-10-01)\nhttps://github.com/cli/cli/releases/tag/v2.81.0",
            Some("2.81.0"),
        ),
        ("1.0.0-", Some("1.0.0")),
        ("v1.2.3junk", Some("1.2.3")),
        ("warning: deprecated\n1.2.3", Some("1.2.3")),
        // A CLI run with FORCE_COLOR set wraps the number in escape codes.
        ("\u{1b}[1m2.1.296\u{1b}[0m (Claude Code)", Some("2.1.296")),
        ("\u{1b}[32mv0.163.0\u{1b}[39m", Some("0.163.0")),
        // Junk: nothing that is a three-part version.
        ("", None),
        ("   \n", None),
        ("command not found", None),
        ("1.2", None),
        ("version 7", None),
        ("abc1.2.3", None),
        ("127.0.0.1:8080", None),
        ("1.2.3.4", None),
        ("timed out", None),
    ] {
        assert_eq!(parse_version(text).as_deref(), want, "{text:?}");
    }
}

#[test]
fn version_order_follows_semver_precedence() {
    use Ordering::*;
    for (a, b, want) in [
        ("2.1.10", "2.1.9", Greater),
        ("2.1.0", "2.1.0", Equal),
        ("1.0.0", "1.0.0-rc.1", Greater),
        ("1.0.0-rc.1", "1.0.0-rc.2", Less),
        // Pre-release identifiers: numbers compare as numbers, text as text, numbers sort first.
        ("1.0.0-beta.10", "1.0.0-beta.9", Greater),
        ("1.0.0-beta.2", "1.0.0-beta.11", Less),
        ("1.0.0-alpha", "1.0.0-beta", Less),
        ("1.0.0-alpha.1", "1.0.0-alpha", Greater),
        ("1.0.0-1", "1.0.0-alpha", Less),
        // Build metadata is ignored; a leading v is ignored.
        ("1.2.5+b1", "1.2.5", Equal),
        ("1.2.5+b1", "1.2.4", Greater),
        ("v2.1.0", "2.0.9", Greater),
        ("v2.1.0", "2.1.0", Equal),
        // A core with more digits wins numerically, not as text.
        ("10.0.0", "9.9.9", Greater),
        ("0.163.0", "0.99.0", Greater),
    ] {
        assert_eq!(cmp_versions(a, b), want, "{a} vs {b}");
        assert_eq!(cmp_versions(b, a), want.reverse(), "{b} vs {a}");
    }
}

#[test]
fn the_update_decision_handles_prereleases_downgrades_unknown_and_pins() {
    let policy = UpdatePolicy::default();
    let action = |cur: Option<&str>, latest: &str, pin: Option<&str>| {
        let mut i = install("claude", "/u/bin/claude", cur);
        i.pinned = pin.map(|v| Pin {
            version: v.into(),
            reason: "r".into(),
        });
        decide(&policy, &i, latest).action
    };
    // Untested versions ask by default; none of these is in the tested list.
    assert_eq!(
        action(Some("2.1.0-beta.1"), "2.1.0", None),
        CheckAction::Ask
    );
    assert_eq!(action(Some("2.1.0"), "2.1.0", None), CheckAction::None);
    assert_eq!(
        action(Some("2.1.0"), "2.1.0-beta.1", None),
        CheckAction::None,
        "no downgrade"
    );
    assert_eq!(action(Some("2.1.1"), "2.1.0", None), CheckAction::None);
    assert_eq!(
        action(None, "2.1.0", None),
        CheckAction::Ask,
        "unknown current"
    );
    assert_eq!(
        action(Some("2.0.0"), "2.1.0", Some("2.0.0")),
        CheckAction::Pinned
    );
    // A pin never hides "nothing newer".
    assert_eq!(
        action(Some("2.1.0"), "2.1.0", Some("2.1.0")),
        CheckAction::None
    );
}

// ---------- latest version sources ----------

#[test]
fn latest_falls_back_when_npm_is_empty_malformed_or_missing() {
    let npm = "http://r/@openai/codex/latest";
    let gh = "http://g/repos/openai/codex/releases/latest";
    let want = |h: &FakeHttp| latest(h, "codex", "http://r", "http://g");
    // npm answers.
    let l = want(&FakeHttp(vec![(npm, r#"{"version":"0.200.0-beta.1"}"#)])).unwrap();
    assert_eq!(
        (l.version.as_str(), l.source.as_str()),
        ("0.200.0-beta.1", "npm")
    );
    // npm answers with something that is not JSON, or JSON without a version: GitHub is asked.
    for body in ["<html>502 Bad Gateway</html>", "{}", r#"{"version":7}"#, ""] {
        let l = want(&FakeHttp(vec![
            (npm, body),
            (gh, r#"{"tag_name":"rust-v0.201.0"}"#),
        ]))
        .unwrap();
        assert_eq!(
            (l.version.as_str(), l.source.as_str()),
            ("0.201.0", "github"),
            "{body:?}"
        );
    }
    // GitHub tag without a version, malformed body, or nothing at all: an error, never a guess.
    for body in [r#"{"tag_name":"nightly"}"#, "not json", "{}"] {
        assert!(want(&FakeHttp(vec![(gh, body)])).is_err(), "{body:?}");
    }
    assert!(want(&FakeHttp(vec![])).is_err());
    // A tool no source knows is an error too.
    assert!(latest(&FakeHttp(vec![]), "cursor-agent", "http://r", "http://g").is_err());
}

// ---------- pins ----------

#[test]
fn pins_are_per_tool_replaceable_and_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("seqc-pins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("clis.db");
    {
        let c = Clis::open(&db).unwrap();
        assert!(c.pinned("claude").unwrap().is_none());
        c.pin("claude", "2.1.290", "smoke test failed for 2.1.301")
            .unwrap();
        c.pin("codex", "0.150.0", "user").unwrap();
        // Pinning again replaces the pin.
        c.pin("claude", "2.1.296", "user").unwrap();
    }
    let c = Clis::open(&db).unwrap();
    let p = c.pinned("claude").unwrap().unwrap();
    assert_eq!((p.version.as_str(), p.reason.as_str()), ("2.1.296", "user"));
    let v = c
        .annotate(vec![
            install("claude", "/u/bin/claude", Some("2.1.296")),
            install("codex", "/u/bin/codex", Some("0.150.0")),
            install("gemini", "/u/bin/gemini", Some("1.0.0")),
        ])
        .unwrap();
    let pins: Vec<_> = v
        .iter()
        .map(|i| i.pinned.as_ref().map(|p| p.version.as_str()))
        .collect();
    assert_eq!(pins, [Some("2.1.296"), Some("0.150.0"), None]);
    // Unpin one tool: the other keeps its pin; unpinning a tool that has none is fine.
    c.unpin("claude").unwrap();
    c.unpin("claude").unwrap();
    c.unpin("gemini").unwrap();
    assert!(c.pinned("claude").unwrap().is_none());
    assert_eq!(c.pinned("codex").unwrap().unwrap().version, "0.150.0");
    // A pinned tool is skipped by an update, an unpinned one is not (it then fails to start).
    let i = install(
        "claude",
        "/u/.local/share/claude/versions/2.1.0/claude",
        Some("2.1.0"),
    );
    let p = plan(&i, "2.2.0", vec![]);
    let opt = UpdateOptions::default();
    c.pin("claude", "2.1.0", "user").unwrap();
    assert_eq!(
        c.update(&i, &p, &Idle, &[], &opt).unwrap().status,
        UpdateStatus::Skipped
    );
    c.unpin("claude").unwrap();
    assert_eq!(
        c.update(&i, &p, &Idle, &[], &opt).unwrap().status,
        UpdateStatus::Failed
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_update_to_the_version_already_installed_does_nothing() {
    let i = install(
        "claude",
        "/u/.local/share/claude/versions/2.2.0/claude",
        Some("2.2.0"),
    );
    let c = Clis::memory().unwrap();
    let o = c
        .update(
            &i,
            &plan(&i, "2.2.0", vec![]),
            &Idle,
            &[],
            &UpdateOptions::default(),
        )
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Skipped);
    assert!(o.log.iter().any(|l| l.contains("already")), "{:?}", o.log);
    assert!(c.history("claude").unwrap().is_empty());
}
