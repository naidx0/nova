//! Two installs of one CLI: the plan says what conflicts in one sentence and how one button ends it (keep the
//! recommended install, update it with rollback, remove the others with their package manager); an install no package
//! manager owns is never deleted, the plan then gives the exact commands. Pure plans on every platform; the runner end
//! to end on Windows with the fake npm.cmd and a fake native Claude Code (`claude.cmd` under .local\share\claude).
use seq_clis::*;
use std::path::PathBuf;

fn inst(
    tool: &str,
    path: &str,
    method: Method,
    version: &str,
    shadowed_by: Option<&str>,
) -> CliInstall {
    CliInstall {
        tool: tool.into(),
        path: PathBuf::from(path),
        real_path: PathBuf::from(path),
        version: Some(version.into()),
        method,
        shadowed_by: shadowed_by.map(PathBuf::from),
        pinned: None,
    }
}
const NPM: &str = r"C:\Users\devuser\AppData\Roaming\npm\claude.cmd";
const NATIVE: &str = r"C:\Users\devuser\.local\bin\claude.exe";

#[test]
fn one_install_is_no_conflict() {
    let v = [inst("claude", NPM, Method::Npm, "2.1.307", None)];
    assert!(resolve_plan(&v, "claude", Some("2.1.308"), "windows").is_none());
    assert!(resolve_plan(&[], "claude", None, "windows").is_none());
}

#[test]
fn owner_machine_keeps_native_updates_it_then_removes_npm() {
    // The owner's Windows machine: npm 2.1.307 runs (first on PATH), a native 2.1.280 is shadowed, 2.1.308 is out.
    let v = [
        inst("claude", NPM, Method::Npm, "2.1.307", None),
        inst("claude", NATIVE, Method::Native, "2.1.280", Some(NPM)),
    ];
    let p = resolve_plan(&v, "claude", Some("2.1.308"), "windows").unwrap();
    assert_eq!(
        p.summary,
        "Two installs of Claude Code: npm 2.1.307 and native 2.1.280."
    );
    assert_eq!(p.action, "Keep the native install");
    assert_eq!((p.keep.method, p.keep.active), (Method::Native, false));
    let u = p.update.as_ref().expect("the kept install is behind");
    assert_eq!(
        (u.from.as_deref(), u.to.as_str()),
        (Some("2.1.280"), "2.1.308")
    );
    assert_eq!(
        u.argv,
        vec![NATIVE.to_string(), "install".into(), "2.1.308".into()]
    );
    assert_eq!(p.remove.len(), 1);
    assert_eq!(
        p.remove[0].argv,
        vec!["npm", "uninstall", "-g", "@anthropic-ai/claude-code"]
    );
    assert!(p.safe);
    assert_eq!(p.detail, "Updates the native install to 2.1.308, then removes the npm copy. If the update fails, nothing is removed.");
    assert_eq!(
        p.commands,
        vec![
            format!("{NATIVE} install 2.1.308"),
            "npm uninstall -g @anthropic-ai/claude-code".to_string()
        ]
    );
    assert!(!p.summary.contains('\u{b7}') && !p.detail.contains('\u{b7}'));
}

#[test]
fn up_to_date_keep_needs_no_update_and_other_tools_keep_the_one_that_runs() {
    let v = [
        inst("claude", NPM, Method::Npm, "2.1.308", None),
        inst("claude", NATIVE, Method::Native, "2.1.308", Some(NPM)),
    ];
    let p = resolve_plan(&v, "claude", Some("2.1.308"), "windows").unwrap();
    assert!(p.update.is_none());
    assert_eq!(
        p.detail,
        "Removes the npm copy. The native install, 2.1.308, keeps running."
    );
    // Codex has no recommended method: the active install stays and the shadowed npm copy goes.
    let w = r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\codex.exe";
    let c = [
        inst("codex", w, Method::Winget, "0.163.0", None),
        inst(
            "codex",
            r"C:\Users\devuser\AppData\Roaming\npm\codex.cmd",
            Method::Npm,
            "0.150.0",
            Some(w),
        ),
    ];
    let p = resolve_plan(&c, "codex", Some("0.163.0"), "windows").unwrap();
    assert_eq!(
        (p.keep.method, p.keep.active, p.safe),
        (Method::Winget, true, true)
    );
    assert_eq!(p.remove[0].command, "npm uninstall -g @openai/codex");
}

#[test]
fn an_install_no_package_manager_owns_is_never_deleted_the_plan_gives_the_command() {
    // npm runs and is kept for codex (no recommended method); the shadowed one is a bare binary.
    let v = [
        inst(
            "codex",
            r"C:\Users\devuser\AppData\Roaming\npm\codex.cmd",
            Method::Npm,
            "0.163.0",
            None,
        ),
        inst(
            "codex",
            r"C:\Tools\it's\codex.exe",
            Method::Unknown,
            "0.120.0",
            Some("x"),
        ),
    ];
    let p = resolve_plan(&v, "codex", None, "windows").unwrap();
    assert!(!p.safe, "deleting a file is not an automatic fix");
    assert!(p.remove[0].argv.is_empty());
    assert_eq!(
        p.remove[0].command,
        r"Remove-Item -LiteralPath 'C:\Tools\it''s\codex.exe'"
    );
    let u = [
        inst(
            "codex",
            "/usr/local/lib/node_modules/@openai/codex/bin/codex",
            Method::Npm,
            "0.163.0",
            None,
        ),
        inst(
            "codex",
            "/opt/it's/codex",
            Method::Unknown,
            "0.120.0",
            Some("x"),
        ),
    ];
    assert_eq!(
        resolve_plan(&u, "codex", None, "linux").unwrap().remove[0].command,
        r"rm -- '/opt/it'\''s/codex'"
    );
    // A kept install whose update needs privilege makes the plan unsafe too.
    let s = [
        inst("claude", "/usr/bin/claude", Method::System, "2.1.200", None),
        inst(
            "claude",
            "/home/m/.local/bin/claude",
            Method::Npm,
            "2.1.300",
            Some("/usr/bin/claude"),
        ),
    ];
    let p = resolve_plan(&s, "claude", Some("2.1.308"), "linux").unwrap();
    assert_eq!(
        p.keep.method,
        Method::System,
        "no native install: the active one is kept"
    );
    assert!(!p.safe);
}

#[test]
fn three_installs_are_named_in_one_sentence() {
    let v = [
        inst("claude", NPM, Method::Npm, "2.1.307", None),
        inst("claude", NATIVE, Method::Native, "2.1.280", Some(NPM)),
        inst(
            "claude",
            r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\claude.exe",
            Method::Winget,
            "2.1.250",
            Some(NPM),
        ),
    ];
    let p = resolve_plan(&v, "claude", Some("2.1.308"), "windows").unwrap();
    assert_eq!(
        p.summary,
        "Three installs of Claude Code: npm 2.1.307, native 2.1.280, and winget 2.1.250."
    );
    assert_eq!(p.remove.len(), 2);
    assert_eq!(
        p.remove[1].argv,
        vec![
            "winget",
            "uninstall",
            "--id",
            "Anthropic.ClaudeCode",
            "--exact",
            "--silent"
        ]
    );
    assert!(
        p.detail
            .contains("removes the npm copy and the winget copy"),
        "{}",
        p.detail
    );
}

#[test]
fn copies_from_the_kept_copys_package_manager_are_named_by_prefix_and_never_run_by_the_button() {
    // nvm's node first on PATH, the system npm behind it. `npm uninstall -g <pkg>` acts on the global prefix of the npm
    // that runs, which is the kept copy's: the button would delete the copy it keeps.
    let mut a = inst(
        "claude",
        "/home/m/.nvm/versions/node/v22/bin/claude",
        Method::Npm,
        "2.1.308",
        None,
    );
    a.real_path =
        "/home/m/.nvm/versions/node/v22/lib/node_modules/@anthropic-ai/claude-code/cli.js".into();
    let mut b = inst(
        "claude",
        "/usr/local/bin/claude",
        Method::Npm,
        "2.1.200",
        Some("/home/m/.nvm/versions/node/v22/bin/claude"),
    );
    b.real_path = "/usr/local/lib/node_modules/@anthropic-ai/claude-code/cli.js".into();
    let p = resolve_plan(&[a, b], "claude", Some("2.1.308"), "linux").unwrap();
    assert!(!p.safe, "{p:?}");
    assert_eq!(
        p.remove[0].argv,
        vec![
            "npm",
            "uninstall",
            "-g",
            "--prefix",
            "/usr/local",
            "@anthropic-ai/claude-code"
        ]
    );
    assert!(
        p.detail.starts_with("Both copies come from npm"),
        "{}",
        p.detail
    );
    // Windows shims, a prefix with a space: the command a person runs names that copy's folder, quoted.
    let w1 =
        r"C:\Users\devuser Smith\AppData\Roaming\fnm\node-versions\v22\installation\claude.cmd";
    let w2 = r"C:\Users\devuser Smith\AppData\Roaming\npm\claude.cmd";
    let v = [
        inst("claude", w1, Method::Npm, "2.1.308", None),
        inst("claude", w2, Method::Npm, "2.1.200", Some(w1)),
    ];
    let p = resolve_plan(&v, "claude", Some("2.1.308"), "windows").unwrap();
    assert!(!p.safe);
    assert_eq!(
        p.remove[0].command,
        r"npm uninstall -g --prefix 'C:\Users\devuser Smith\AppData\Roaming\npm' @anthropic-ai/claude-code"
    );
    assert_eq!(p.commands, vec![p.remove[0].command.clone()]);
}

#[test]
fn a_failed_latest_lookup_never_keeps_an_older_copy() {
    // Codex: winget 0.150.0 runs, npm 0.163.0 is behind it, and the registry could not be reached. The plan kept the
    // winget copy and removed the newer npm one: a silent downgrade behind a one-button fix.
    let w = r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\codex.exe";
    let n = r"C:\Users\devuser\AppData\Roaming\npm\codex.cmd";
    let v = [
        inst("codex", w, Method::Winget, "0.150.0", None),
        inst("codex", n, Method::Npm, "0.163.0", Some(w)),
    ];
    let p = resolve_plan(&v, "codex", None, "windows").unwrap();
    assert_eq!(
        (p.keep.method, p.keep.version.as_deref(), p.keep.active),
        (Method::Npm, Some("0.163.0"), false)
    );
    assert_eq!(p.remove[0].method, Method::Winget);
    assert!(p.safe && p.update.is_none(), "{p:?}");
    assert_eq!(p.action, "Keep the npm install");
    // Positive control: with the latest known, the one that runs is kept and brought to it first.
    let p = resolve_plan(&v, "codex", Some("0.163.0"), "windows").unwrap();
    assert_eq!(p.keep.method, Method::Winget);
    assert_eq!(p.update.as_ref().map(|u| u.to.as_str()), Some("0.163.0"));
    // The owner's Claude Code with the lookup failed: the newer npm copy is kept and the native one is never deleted.
    let o = [
        inst("claude", NPM, Method::Npm, "2.1.307", None),
        inst("claude", NATIVE, Method::Native, "2.1.280", Some(NPM)),
    ];
    let p = resolve_plan(&o, "claude", None, "windows").unwrap();
    assert_eq!(p.keep.method, Method::Npm);
    assert!(!p.safe);
    // A copy whose version is unknown: which copy is newest cannot be told, so the person decides.
    let mut u = v.clone();
    u[1].version = None;
    let p = resolve_plan(&u, "codex", None, "windows").unwrap();
    assert!(!p.safe);
    assert!(p.detail.contains("could not be checked"), "{}", p.detail);
}

#[test]
fn scoop_installs_are_classified_and_updated_with_scoop_not_offered_blind() {
    // QA on the owner's machine: gh from Scoop was "unknown" and the page offered Update with an empty command.
    assert_eq!(
        classify(std::path::Path::new(r"C:\Users\devuser\scoop\shims\gh.exe")),
        Method::Scoop
    );
    assert_eq!(
        classify(std::path::Path::new(
            r"C:\Users\devuser\scoop\apps\gh\current\bin\gh.exe"
        )),
        Method::Scoop
    );
    assert_eq!(
        classify(std::path::Path::new(r"C:\Users\devuser\scoopy\gh.exe")),
        Method::Unknown,
        "negative control"
    );
    let gh = inst(
        "gh",
        r"C:\Users\devuser\scoop\shims\gh.exe",
        Method::Scoop,
        "2.97.0",
        None,
    );
    let p = plan(&gh, "2.103.0", vec![]);
    assert_eq!(p.argv, vec!["scoop", "update", "gh"]);
    assert!(
        !p.keep_previous && !p.pinnable,
        "no rollback is promised for Scoop"
    );
    assert_eq!(method_label(Method::Scoop), "Scoop");
    // A tool Scoop is not known to carry gets no command, so no Update button: the advisory says what to do.
    let odd = plan(
        &inst(
            "claude",
            r"C:\Users\devuser\scoop\shims\claude.exe",
            Method::Scoop,
            "2.1.0",
            None,
        ),
        "2.1.308",
        vec![],
    );
    assert!(odd.argv.is_empty());
    assert!(odd
        .advisory
        .as_deref()
        .unwrap_or_default()
        .starts_with("No proven update command"));
    assert_eq!(removal_argv(&gh), vec!["scoop", "uninstall", "gh"]);
}

#[cfg(windows)]
mod windows_end_to_end {
    use super::*;
    use std::path::Path;
    use std::time::Duration;

    fn bins() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
    }
    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("seqc resolve {tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text.replace('\n', "\r\n")).unwrap();
    }
    /// npm's Windows layout: `<prefix>\claude.cmd` reads the package's VERSION file.
    fn npm_global(prefix: &Path, version: &str) {
        let pkg = prefix.join(r"node_modules\@anthropic-ai\claude-code");
        write(&pkg.join("VERSION"), &format!("{version} (Claude Code)\n"));
        write(&pkg.join("cli.js"), "// fake\n");
        write(&prefix.join("claude.cmd"), "@ECHO off\nIF \"%~1\"==\"--version\" (\n  TYPE \"%~dp0node_modules\\@anthropic-ai\\claude-code\\VERSION\"\n  EXIT /b 0\n)\n\"%~dp0node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*\n");
    }
    /// A native Claude Code stand-in: `claude.cmd` under `.local\share\claude\versions` (classified native) answers
    /// `--version` from its VERSION file and `install <v>` by writing it; `FAKE_NATIVE_BROKEN=<v>` installs garbage.
    fn native(home: &Path, version: &str) -> PathBuf {
        let dir = home.join(r".local\share\claude\versions");
        write(&dir.join("VERSION"), &format!("{version} (Claude Code)\n"));
        write(&dir.join("claude.cmd"), "@ECHO off\nIF \"%~1\"==\"--version\" (\n  TYPE \"%~dp0VERSION\"\n  EXIT /b 0\n)\nIF \"%~1\"==\"install\" (\n  IF \"%~2\"==\"%FAKE_NATIVE_BROKEN%\" (>\"%~dp0VERSION\" echo garbage) ELSE (>\"%~dp0VERSION\" echo %~2 ^(Claude Code^))\n  echo installed %~2\n  EXIT /b 0\n)\nEXIT /b 2\n");
        dir
    }
    fn setup(tag: &str) -> (PathBuf, PathBuf, String, Vec<(String, String)>) {
        let d = tmp(tag);
        let prefix = d.join("npm");
        npm_global(&prefix, "2.1.307");
        let nat = native(&d.join("home"), "2.1.280");
        let path = std::env::join_paths([prefix.as_path(), nat.as_path(), bins().as_path()])
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let env = vec![
            ("PATH".into(), path.clone()),
            ("FAKE_PREFIX".into(), prefix.to_string_lossy().into_owned()),
        ];
        (prefix, nat, path, env)
    }
    fn opts() -> UpdateOptions {
        UpdateOptions {
            wait: Duration::from_secs(5),
            poll: Duration::from_millis(5),
        }
    }

    #[test]
    fn one_button_updates_native_removes_npm_and_only_native_is_left() {
        let (prefix, nat, path, env) = setup("ok");
        let installs = scan_path(&path, &["claude"]);
        assert_eq!(
            installs.iter().map(|i| i.method).collect::<Vec<_>>(),
            vec![Method::Npm, Method::Native],
            "the conflict is real"
        );
        let plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
        assert!(plan.safe, "{plan:?}");
        let clis = Clis::memory().unwrap();
        let mut seen: Vec<UpdateProgress> = vec![];
        let o = clis
            .resolve_with_progress(&installs, &plan, &Idle, &env, &opts(), &mut |p| {
                seen.push(p)
            })
            .unwrap();
        assert_eq!(o.status, UpdateStatus::Updated, "{o:?}");
        assert_eq!(
            (o.from.as_deref(), o.to.as_str()),
            (Some("2.1.307"), "2.1.308")
        );
        let left = scan_path(&path, &["claude"]);
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(
            (left[0].method, left[0].version.as_deref()),
            (Method::Native, Some("2.1.308"))
        );
        assert!(left[0].path.starts_with(&nat));
        let log = std::fs::read_to_string(prefix.join("npm.log")).unwrap();
        assert!(
            log.contains("npm uninstall -g @anthropic-ai/claude-code"),
            "{log}"
        );
        // Determinate progress: every step reported, the bar never goes backwards and ends full.
        let steps: Vec<&str> = seen.iter().map(|p| p.step.as_str()).collect();
        for s in ["wait_idle", "update", "remove", "verify"] {
            assert!(steps.contains(&s), "{s} in {steps:?}");
        }
        assert!(
            seen.windows(2).all(|w| w[1].pct >= w[0].pct),
            "{:?}",
            seen.iter().map(|p| p.pct).collect::<Vec<_>>()
        );
        assert_eq!(seen.last().unwrap().pct, 100);
        assert_eq!(
            clis.history("claude").unwrap().last().map(|h| h.2.clone()),
            Some("updated".into())
        );
    }

    #[test]
    fn a_failed_update_is_rolled_back_and_nothing_is_removed() {
        let (prefix, _nat, path, mut env) = setup("broken");
        env.push(("FAKE_NATIVE_BROKEN".into(), "2.1.308".into()));
        let installs = scan_path(&path, &["claude"]);
        let plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
        let o = Clis::memory()
            .unwrap()
            .resolve_with_progress(&installs, &plan, &Idle, &env, &opts(), &mut |_| {})
            .unwrap();
        assert_eq!(o.status, UpdateStatus::Failed);
        let why = o.reason.unwrap();
        assert!(
            why.contains("Nothing was removed") && why.contains("npm copy keeps working"),
            "{why}"
        );
        assert!(o.fixes.contains(&"retry".to_string()));
        let log = std::fs::read_to_string(prefix.join("npm.log")).unwrap_or_default();
        assert!(!log.contains("uninstall"), "{log}");
        let left = scan_path(&path, &["claude"]);
        assert_eq!(left.len(), 2, "both installs are still there");
        assert_eq!(
            left[1].version.as_deref(),
            Some("2.1.280"),
            "the native install was put back"
        );
    }

    #[test]
    fn a_failed_removal_says_which_copy_and_gives_the_command() {
        let (_prefix, _nat, path, mut env) = setup("eperm");
        env.push(("FAKE_EACCES".into(), "1".into()));
        let installs = scan_path(&path, &["claude"]);
        let plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
        let o = Clis::memory()
            .unwrap()
            .resolve_with_progress(&installs, &plan, &Idle, &env, &opts(), &mut |_| {})
            .unwrap();
        assert_eq!(o.status, UpdateStatus::Failed);
        assert_eq!(
            o.command.as_deref(),
            Some("npm uninstall -g @anthropic-ai/claude-code")
        );
        assert!(
            o.reason
                .as_deref()
                .unwrap()
                .starts_with("The npm copy could not be removed"),
            "{o:?}"
        );
    }

    #[test]
    fn a_removal_that_reaches_the_kept_copy_stops_the_plan() {
        // Two npm copies in front of the native install, and the npm that runs acts on the native install's folder
        // (FAKE_PREFIX): the first `npm uninstall -g` deletes the copy the plan keeps. The second removal still ran.
        let d = tmp("reach");
        let (p1, p2) = (d.join("npm1"), d.join("npm2"));
        npm_global(&p1, "2.1.308");
        npm_global(&p2, "2.1.308");
        let nat = native(&d.join("home"), "2.1.308");
        let path =
            std::env::join_paths([p1.as_path(), p2.as_path(), nat.as_path(), bins().as_path()])
                .unwrap()
                .to_string_lossy()
                .into_owned();
        let env = vec![
            ("PATH".to_string(), path.clone()),
            (
                "FAKE_PREFIX".to_string(),
                nat.to_string_lossy().into_owned(),
            ),
        ];
        let installs = scan_path(&path, &["claude"]);
        assert_eq!(
            installs.iter().map(|i| i.method).collect::<Vec<_>>(),
            vec![Method::Npm, Method::Npm, Method::Native]
        );
        let plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
        assert!(
            plan.safe && plan.update.is_none() && plan.remove.len() == 2,
            "{plan:?}"
        );
        let o = Clis::memory()
            .unwrap()
            .resolve_with_progress(&installs, &plan, &Idle, &env, &opts(), &mut |_| {})
            .unwrap();
        let log = std::fs::read_to_string(nat.join("npm.log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(o.status, UpdateStatus::Failed);
        assert!(
            o.reason
                .as_deref()
                .unwrap_or_default()
                .contains("is gone after removing the npm copy"),
            "{o:?}"
        );
        assert_eq!(o.fixes, vec!["run_manually".to_string()]);
        assert_eq!(log.matches("uninstall").count(), 1, "{log}");
    }

    #[test]
    fn an_unsafe_plan_runs_nothing() {
        let (_prefix, _nat, path, env) = setup("unsafe");
        let installs = scan_path(&path, &["claude"]);
        let mut plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
        plan.safe = false;
        let o = Clis::memory()
            .unwrap()
            .resolve_with_progress(&installs, &plan, &Idle, &env, &opts(), &mut |_| {
                panic!("no step may run")
            })
            .unwrap();
        assert_eq!(o.status, UpdateStatus::Failed);
        assert_eq!(o.fixes, vec!["run_manually".to_string()]);
        assert_eq!(scan_path(&path, &["claude"]).len(), 2);
    }
}
