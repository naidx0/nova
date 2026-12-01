// Uses Unix fake bins and permissions; Windows coverage is the lib build.
#![cfg(unix)]
use seq_clis::*;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn bins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

/// npm-style global install: <prefix>/bin/claude -> ../lib/node_modules/@anthropic-ai/claude-code/cli
fn npm_install(prefix: &Path, version: &str) {
    let pkg = prefix.join("lib/node_modules/@anthropic-ai/claude-code");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::write(pkg.join("VERSION"), format!("{version} (Claude Code)\n")).unwrap();
    let cli = pkg.join("cli");
    std::fs::write(
        &cli,
        "#!/bin/sh\ncat \"$(dirname \"$(readlink -f \"$0\")\")/VERSION\"\n",
    )
    .unwrap();
    set_exec(&cli);
    let _ = std::fs::remove_file(prefix.join("bin/claude"));
    std::os::unix::fs::symlink(&cli, prefix.join("bin/claude")).unwrap();
}
fn native_install(home: &Path, version: &str) -> PathBuf {
    let v = home.join(".local/share/claude/versions").join(version);
    std::fs::create_dir_all(v.parent().unwrap()).unwrap();
    std::fs::write(&v, format!("#!/bin/sh\necho '{version} (Claude Code)'\n")).unwrap();
    set_exec(&v);
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(&v, bin.join("claude")).unwrap();
    bin
}
/// The scan these tests read their fakes through: the product's 3 s `--version` deadline (`scan_path`) is one a loaded
/// machine exceeds even for a `sh` fake, and the version then reads `None` (ticket 790).
fn scan(path: &str, tools: &[&str]) -> Vec<CliInstall> {
    scan_path_within(path, tools, Duration::from_secs(30))
}

/// The product scan gives each `--version` 3 s: a fake that answers after 6 s has no version there, and has one
/// under a longer deadline.
#[test]
fn product_scan_gives_each_version_probe_three_seconds() {
    assert_eq!(VERSION_TIMEOUT, Duration::from_secs(3));
    let d = tmp("deadline");
    let slow = d.join("claude");
    std::fs::write(&slow, "#!/bin/sh\nsleep 6\necho '2.1.296 (Claude Code)'\n").unwrap();
    set_exec(&slow);
    let path = format!("{}:/usr/bin:/bin", d.display());
    let t = std::time::Instant::now();
    let product = scan_path(&path, &["claude"]);
    assert!(t.elapsed() >= Duration::from_secs(3), "{:?}", t.elapsed());
    assert_eq!(product[0].version, None);
    assert_eq!(
        scan(&path, &["claude"])[0].version.as_deref(),
        Some("2.1.296")
    );
}
fn set_exec(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn login_shell_path_is_used() {
    let sh = Shell {
        program: "/bin/sh".into(),
        args: vec!["-c".into()],
    };
    assert!(!sh.path_var().unwrap().is_empty());
}

#[test]
fn detects_method_version_and_shadowed_installs() {
    let d = tmp("detect");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let native = native_install(&d.join("home"), "2.1.296");
    let path = format!(
        "{}:{}:{}:/usr/bin:/bin",
        native.display(),
        prefix.join("bin").display(),
        bins().display()
    );
    let v = scan(&path, &["claude", "codex"]);
    let claude: Vec<_> = v.iter().filter(|i| i.tool == "claude").collect();
    assert_eq!(claude.len(), 2);
    assert_eq!(
        (claude[0].method, claude[0].version.as_deref()),
        (Method::Native, Some("2.1.296"))
    );
    assert_eq!(
        (claude[1].method, claude[1].version.as_deref()),
        (Method::Npm, Some("2.1.290"))
    );
    assert_eq!(
        claude[1].shadowed_by.as_deref(),
        Some(native.join("claude").as_path()),
        "PATH order wins"
    );
    assert!(claude[1]
        .real_path
        .to_string_lossy()
        .contains("node_modules/@anthropic-ai/claude-code"));
}

#[test]
fn grok_executable_is_in_the_tracked_cli_scan() {
    assert!(TOOLS.contains(&"grok"));
    let installs = scan(&bins().to_string_lossy(), TOOLS);
    assert!(installs
        .iter()
        .any(|i| i.tool == "grok" && i.path == bins().join("grok")));
}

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

#[test]
fn plans_use_the_original_installer_and_never_sudo() {
    let d = tmp("plan");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let i = &scan(
        &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
        &["claude"],
    )[0];
    let p = plan(
        i,
        "2.1.300",
        vec![("CLAUDE_CONFIG_DIR".into(), "/x".into())],
    );
    assert_eq!(
        p.argv,
        ["npm", "install", "-g", "@anthropic-ai/claude-code@2.1.300"]
    );
    assert!(!p.needs_privilege && p.advisory.is_none());
    assert_eq!(
        p.env[0].0, "CLAUDE_CONFIG_DIR",
        "custom homes reach the updater"
    );

    let native = native_install(&d.join("home"), "2.1.296");
    let n = &scan(&format!("{}:/usr/bin:/bin", native.display()), &["claude"])[0];
    let p = plan(n, "2.1.300", vec![]);
    assert_eq!(p.argv[1..], ["install", "2.1.300"]);
    assert!(p.keep_previous);

    let ro = CliInstall {
        tool: "claude".into(),
        path: "/usr/bin/claude".into(),
        real_path: "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js".into(),
        version: Some("2.1.0".into()),
        method: Method::Npm,
        shadowed_by: None,
        pinned: None,
    };
    let p = plan(&ro, "2.1.300", vec![]);
    if !Path::new("/usr/lib/node_modules").exists()
        || std::fs::metadata("/usr/lib/node_modules")
            .unwrap()
            .permissions()
            .readonly()
        || unsafe_is_not_root()
    {
        assert!(
            p.needs_privilege,
            "non-writable prefix is reported, not escalated"
        );
        assert!(p.advisory.unwrap().contains("never uses sudo"));
    }
    let unknown = CliInstall {
        method: Method::Unknown,
        ..ro
    };
    assert!(plan(&unknown, "1.0.0", vec![]).argv.is_empty());
}
fn unsafe_is_not_root() -> bool {
    std::env::var("USER").map(|u| u != "root").unwrap_or(true)
}

fn npm_env(prefix: &Path, broken: &str) -> Vec<(String, String)> {
    vec![
        (
            "PATH".into(),
            format!(
                "{}:{}:/usr/bin:/bin",
                prefix.join("bin").display(),
                bins().display()
            ),
        ),
        ("FAKE_PREFIX".into(), prefix.to_string_lossy().into()),
        ("FAKE_BROKEN".into(), broken.into()),
    ]
}

#[test]
fn update_succeeds_after_waiting_for_running_turn() {
    let d = tmp("upd");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let i = &scan(
        &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
        &["claude"],
    )[0];
    let c = Clis::memory().unwrap();
    struct BusyTwice(Cell<u32>);
    impl TurnGate for BusyTwice {
        fn busy(&self, _: &str) -> bool {
            self.0.set(self.0.get() + 1);
            self.0.get() <= 2
        }
    }
    let gate = BusyTwice(Cell::new(0));
    let opt = UpdateOptions {
        wait: Duration::from_secs(5),
        poll: Duration::from_millis(5),
    };
    let o = c
        .update(
            i,
            &plan(i, "2.1.300", vec![]),
            &gate,
            &npm_env(&prefix, ""),
            &opt,
        )
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Updated, "{:?}", o.log);
    assert_eq!(gate.0.get(), 3, "polled until idle");
    assert_eq!(o.smoke.as_deref(), Some("ok"));
    assert_eq!(
        scan(
            &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
            &["claude"]
        )[0]
        .version
        .as_deref(),
        Some("2.1.300")
    );
}

#[test]
fn update_waits_out_when_turn_never_ends() {
    let d = tmp("wait");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let i = &scan(
        &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
        &["claude"],
    )[0];
    struct Busy;
    impl TurnGate for Busy {
        fn busy(&self, _: &str) -> bool {
            true
        }
    }
    let opt = UpdateOptions {
        wait: Duration::from_millis(30),
        poll: Duration::from_millis(5),
    };
    let o = Clis::memory()
        .unwrap()
        .update(
            i,
            &plan(i, "2.1.300", vec![]),
            &Busy,
            &npm_env(&prefix, ""),
            &opt,
        )
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Waiting);
    assert!(
        !std::fs::read_to_string(prefix.join("npm.log"))
            .unwrap_or_default()
            .contains("2.1.300"),
        "nothing installed while busy"
    );
}

#[test]
fn failed_smoke_test_rolls_back_and_pins() {
    let d = tmp("rb");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let i = &scan(
        &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
        &["claude"],
    )[0];
    let c = Clis::memory().unwrap();
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let o = c
        .update(
            i,
            &plan(i, "2.1.301", vec![]),
            &Idle,
            &npm_env(&prefix, "2.1.301"),
            &opt,
        )
        .unwrap();
    assert_eq!(o.status, UpdateStatus::RolledBack, "{:?}", o.log);
    assert!(o.smoke.unwrap().starts_with("failed"));
    let log = std::fs::read_to_string(prefix.join("npm.log")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        [
            "npm install -g @anthropic-ai/claude-code@2.1.301",
            "npm install -g @anthropic-ai/claude-code@2.1.290",
        ],
        "same installer, exact previous version"
    );
    assert_eq!(
        scan(
            &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
            &["claude"]
        )[0]
        .version
        .as_deref(),
        Some("2.1.290")
    );
    let pin = c.pinned("claude").unwrap().unwrap();
    assert_eq!(pin.version, "2.1.290");
    assert!(pin.reason.contains("2.1.301"));
    let again = c
        .update(
            i,
            &plan(i, "2.1.302", vec![]),
            &Idle,
            &npm_env(&prefix, ""),
            &opt,
        )
        .unwrap();
    assert_eq!(
        again.status,
        UpdateStatus::Skipped,
        "pinned tools are not updated"
    );
    assert_eq!(
        c.history("claude").unwrap().last().unwrap().2,
        "rolled_back"
    );
}

/// `scan_path` for one tool whose recorded `from` the test asserts. The scan's `--version` probe gives up after
/// `VERSION_TIMEOUT` (3 s), which a loaded machine can exceed even for a `sh` fake (ticket 918); a probe that gave up
/// is read again with a patient bound, so the version is the fake's, never a timeout's `None`.
fn scan_patient(path: &str, tool: &str) -> CliInstall {
    let mut i = scan(path, &[tool]).remove(0);
    if i.version.is_none() {
        let env = [("PATH".to_string(), path.to_string())];
        i.version = read_version_within(&i.path, &env, Duration::from_secs(60));
    }
    i
}

#[test]
fn update_progress_steps_history_and_rollback_details() {
    let d = tmp("prog");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let path = format!("{}:/usr/bin:/bin", prefix.join("bin").display());
    let i = &scan_patient(&path, "claude");
    let c = Clis::memory().unwrap();
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let p = plan(i, "2.1.300", vec![]);
    assert_eq!(p.steps, ["wait_idle", "install", "smoke_test"]);
    assert_eq!(p.running_chats, 0);
    let mut ev = vec![];
    let o = c
        .update_with_progress(i, &p, &Idle, &npm_env(&prefix, ""), &opt, &mut |e| {
            ev.push(e)
        })
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Updated);
    assert!(o.at > 0 && o.fixes.is_empty() && o.command.is_none());
    assert!(
        ev.iter()
            .any(|e| e.line.as_deref() == Some("added 1 package")),
        "installer lines stream"
    );
    let last = ev.last().unwrap();
    assert_eq!(
        (last.step.as_str(), last.state, last.pct),
        ("smoke_test", StepState::Done, 100)
    );
    assert!(
        ev.windows(2).all(|w| w[0].pct <= w[1].pct),
        "pct never goes back"
    );

    let i2 = &scan_patient(&path, "claude");
    let mut ev2 = vec![];
    let o2 = c
        .update_with_progress(
            i2,
            &plan(i2, "2.1.301", vec![]),
            &Idle,
            &npm_env(&prefix, "2.1.301"),
            &opt,
            &mut |e| ev2.push(e),
        )
        .unwrap();
    assert_eq!(o2.status, UpdateStatus::RolledBack);
    assert!(o2.command.as_deref().unwrap().ends_with("claude --version"));
    assert_eq!(o2.fixes, ["keep_pinned", "unpin", "retry"]);
    assert!(ev2
        .iter()
        .any(|e| e.step == "rollback" && e.state == StepState::Done));
    assert_eq!(ev2.last().unwrap().total, 5);

    let h = c.history_entries(None, 10).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(
        (h[0].to.as_str(), h[0].status.as_str()),
        ("2.1.301", "rolled_back"),
        "newest first"
    );
    assert_eq!(
        (h[1].from.as_deref(), h[1].method.as_str()),
        (Some("2.1.290"), "npm")
    );
    assert_eq!(c.history_entries(Some("codex"), 10).unwrap().len(), 0);
    assert_eq!(c.history_entries(None, 1).unwrap().len(), 1);
    let j = serde_json::to_value(&ev2[0]).unwrap();
    assert_eq!(j["tool"], "claude");
    assert!(j.get("line").is_some(), "v1 `line` field kept");
}

#[test]
fn npm_eacces_fails_with_permission_fixes_and_no_rollback_or_pin() {
    let d = tmp("eacces");
    let prefix = d.join("npm");
    npm_install(&prefix, "0.71.0");
    let i = &scan(
        &format!("{}:/usr/bin:/bin", prefix.join("bin").display()),
        &["claude"],
    )[0];
    let c = Clis::memory().unwrap();
    let mut env = npm_env(&prefix, "");
    env.push(("FAKE_EACCES".into(), "1".into()));
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let o = c
        .update(i, &plan(i, "0.72.0", vec![]), &Idle, &env, &opt)
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Failed);
    assert_eq!(
        o.command.as_deref(),
        Some("npm install -g @anthropic-ai/claude-code@0.72.0")
    );
    assert!(o.log.iter().any(|l| l == "npm ERR! code EACCES"));
    assert!(o.reason.as_deref().unwrap().contains("sudo npm"));
    let want = if platform() == "windows" {
        "reinstall_with_winget"
    } else {
        "reinstall_with_brew"
    };
    assert_eq!(o.fixes, ["npm_user_prefix", want, "run_manually"]);
    assert!(
        c.pinned("claude").unwrap().is_none(),
        "nothing changed, so nothing is pinned"
    );
    let log = std::fs::read_to_string(prefix.join("npm.log")).unwrap();
    assert_eq!(log.lines().count(), 1, "no rollback install was attempted");
}

/// Native installer whose `install <v>` prints percent lines with pauses, like the real one.
fn slow_native_install(home: &Path, version: &str) -> PathBuf {
    let vers = home.join(".local/share/claude/versions");
    std::fs::create_dir_all(&vers).unwrap();
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nV={version}\nif [ \"$1\" = install ]; then\n  echo 'Downloading 25%'; sleep 0.3\n  echo 'Downloading 75%'; sleep 0.3\n  sed \"s/^V=.*/V=$2/\" \"$(readlink -f \"$0\")\" > \"{vers}/$2\"; chmod +x \"{vers}/$2\"\n  ln -sf \"{vers}/$2\" \"{bin}/claude\"\n  echo 'Installed'; exit 0\nfi\necho \"$V (Claude Code)\"\n",
        vers = vers.display(),
        bin = bin.display()
    );
    let v = vers.join(version);
    std::fs::write(&v, script).unwrap();
    set_exec(&v);
    std::os::unix::fs::symlink(&v, bin.join("claude")).unwrap();
    bin
}

#[test]
fn native_installer_progress_streams_while_it_runs() {
    let d = tmp("stream");
    let bin = slow_native_install(&d.join("home"), "2.1.296");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let i = &scan(&path, &["claude"])[0];
    assert_eq!(
        (i.method, i.version.as_deref()),
        (Method::Native, Some("2.1.296"))
    );
    let c = Clis::memory().unwrap();
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let t0 = std::time::Instant::now();
    let mut ev: Vec<(Duration, UpdateProgress)> = vec![];
    let env = vec![("PATH".to_string(), path.clone())];
    let o = c
        .update_with_progress(
            i,
            &plan(i, "2.1.300", vec![]),
            &Idle,
            &env,
            &opt,
            &mut |e| ev.push((t0.elapsed(), e)),
        )
        .unwrap();
    let end = t0.elapsed();
    assert_eq!(o.status, UpdateStatus::Updated, "{:?}", o.log);
    let first = ev
        .iter()
        .find(|(_, e)| e.line.as_deref() == Some("Downloading 25%"))
        .unwrap();
    assert!(
        end - first.0 >= Duration::from_millis(400),
        "line arrived while the installer ran ({:?} before end)",
        end - first.0
    );
    // 1 of 3 steps done + 25 % of the install step = (100 + 25) / 3.
    assert_eq!(first.1.pct, 41);
    let mid = ev
        .iter()
        .find(|(_, e)| e.line.as_deref() == Some("Downloading 75%"))
        .unwrap();
    assert_eq!(mid.1.pct, 58);
    assert!(ev.windows(2).all(|w| w[0].1.pct <= w[1].1.pct));
    assert_eq!(line_percent("[####] 45.5 %"), Some(45));
    assert_eq!(line_percent("no percent"), None);
}

/// Native claude whose `install <v>` copies itself to `versions/<v>` (old versions stay) and
/// repoints `~/.local/bin/claude`. A version equal to `$FAKE_BROKEN` reports garbage.
fn fake_native_install(home: &Path, version: &str) -> PathBuf {
    let vers = home.join(".local/share/claude/versions");
    std::fs::create_dir_all(&vers).unwrap();
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nV={version}\nif [ \"$1\" = install ]; then\n  sed \"s/^V=.*/V=$2/\" \"$(readlink -f \"$0\")\" > \"{vers}/$2\"; chmod +x \"{vers}/$2\"\n  ln -sf \"{vers}/$2\" \"{bin}/claude\"\n  echo \"installed $2\"; exit 0\nfi\nif [ \"$V\" = \"$FAKE_BROKEN\" ]; then echo garbage; else echo \"$V (Claude Code)\"; fi\n",
        vers = vers.display(),
        bin = bin.display()
    );
    let v = vers.join(version);
    std::fs::write(&v, script).unwrap();
    set_exec(&v);
    std::os::unix::fs::symlink(&v, bin.join("claude")).unwrap();
    bin
}

#[test]
fn native_update_keeps_old_versions_and_rolls_back() {
    let d = tmp("native-rb");
    let home = d.join("home");
    let bin = fake_native_install(&home, "2.1.290");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let env = |broken: &str| {
        vec![
            ("PATH".to_string(), path.clone()),
            ("FAKE_BROKEN".to_string(), broken.to_string()),
        ]
    };
    let vers = home.join(".local/share/claude/versions");
    let listing = || {
        let mut v: Vec<String> = std::fs::read_dir(&vers)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let c = Clis::memory().unwrap();

    // Good update: the old version is still on disk afterwards.
    let i = &scan(&path, &["claude"])[0];
    assert_eq!(i.method, Method::Native);
    let p = plan(i, "2.1.296", vec![]);
    assert!(p.keep_previous && p.pinnable);
    let o = c.update(i, &p, &Idle, &env(""), &opt).unwrap();
    assert_eq!(o.status, UpdateStatus::Updated, "{:?}", o.log);
    assert_eq!(listing(), ["2.1.290", "2.1.296"]);

    // Bad update: installer succeeds, smoke test fails, `claude install <prev>` puts it back.
    let i = &scan(&path, &["claude"])[0];
    assert_eq!(i.version.as_deref(), Some("2.1.296"));
    let o = c
        .update(i, &plan(i, "2.1.301", vec![]), &Idle, &env("2.1.301"), &opt)
        .unwrap();
    assert_eq!(o.status, UpdateStatus::RolledBack, "{:?}", o.log);
    assert_eq!(listing(), ["2.1.290", "2.1.296", "2.1.301"]);
    assert_eq!(
        scan(&path, &["claude"])[0].version.as_deref(),
        Some("2.1.296")
    );
    let pin = c.pinned("claude").unwrap().unwrap();
    assert_eq!(pin.version, "2.1.296");
    assert!(pin.reason.contains("2.1.301"));
    assert!(o.log.iter().any(|l| l.ends_with("claude install 2.1.296")));
}

#[test]
fn brew_failed_smoke_test_is_not_rolled_back_or_pinned() {
    let d = tmp("brew");
    // Cellar layout so the real path classifies as Homebrew.
    let cellar = d.join("Cellar/gh/2.81.0/bin");
    std::fs::create_dir_all(&cellar).unwrap();
    let tool = cellar.join("gh");
    std::fs::write(
        &tool,
        "#!/bin/sh\ncat \"$(dirname \"$(readlink -f \"$0\")\")/VERSION\"\n",
    )
    .unwrap();
    std::fs::write(cellar.join("VERSION"), "gh version 2.81.0\n").unwrap();
    set_exec(&tool);
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(&tool, bin.join("gh")).unwrap();
    let fake = d.join("fakebin");
    std::fs::create_dir_all(&fake).unwrap();
    let brew = fake.join("brew");
    std::fs::write(
        &brew,
        format!(
            "#!/bin/sh\necho \"brew $*\" >> \"{d}/brew.log\"\necho garbage > \"{c}/VERSION\"\n",
            d = d.display(),
            c = cellar.display()
        ),
    )
    .unwrap();
    set_exec(&brew);
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let i = &scan(&path, &["gh"])[0];
    assert_eq!(
        (i.method, i.version.as_deref()),
        (Method::Brew, Some("2.81.0"))
    );
    let p = plan(i, "2.82.0", vec![]);
    assert_eq!(p.argv, ["brew", "upgrade", "gh"]);
    assert!(!p.pinnable);
    let env = vec![("PATH".to_string(), format!("{}:{path}", fake.display()))];
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let c = Clis::memory().unwrap();
    let o = c.update(i, &p, &Idle, &env, &opt).unwrap();
    assert_eq!(o.status, UpdateStatus::Failed, "{:?}", o.log);
    assert_eq!(o.fixes, ["run_manually", "retry"]);
    assert!(o.smoke.unwrap().starts_with("failed"));
    assert!(c.pinned("gh").unwrap().is_none(), "brew cannot pin");
    let log = std::fs::read_to_string(d.join("brew.log")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["brew upgrade gh"],
        "no rollback attempt"
    );
}

struct LiveRuns(Vec<&'static str>);
impl RunRegistry for LiveRuns {
    fn live_runs(&self) -> Vec<String> {
        self.0.iter().map(|s| s.to_string()).collect()
    }
}

#[test]
fn background_job_auto_updates_with_fake_npm_once_the_registry_is_idle() {
    let d = tmp("job-auto");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let path = format!("{}:/usr/bin:/bin", prefix.join("bin").display());
    let installs = scan(&path, &["claude"]);
    let c = Clis::memory().unwrap();
    c.set_tool_policy("claude", ToolPolicy::AutoWhenIdle)
        .unwrap();
    let h = FakeHttp(vec![(
        "http://npm/@anthropic-ai/claude-code/latest",
        r#"{"version":"2.1.300"}"#,
    )]);
    let src = Sources {
        http: &h,
        registry: "http://npm",
        github: "http://gh",
    };
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let env = npm_env(&prefix, "");
    let now = now_ms();
    let names = |ev: &[CliEvent]| -> Vec<&'static str> {
        let mut v: Vec<_> = ev.iter().map(|e| e.name()).collect();
        v.dedup();
        v
    };

    // A turn is live on claude: announced, not installed.
    let mut ev = vec![];
    let busy = RegistryGate(LiveRuns(vec!["claude"]));
    assert!(c
        .tick(&installs, &src, &busy, &env, &opt, now, &mut |e| ev.push(e))
        .unwrap());
    assert_eq!(names(&ev), ["clis://update_available"]);
    assert!(
        !std::fs::read_to_string(prefix.join("npm.log"))
            .unwrap_or_default()
            .contains("2.1.300"),
        "nothing installed while a run is live"
    );

    // The run ends: the next call installs, with progress, and the new version is smoke-tested.
    let mut ev = vec![];
    let idle = RegistryGate(LiveRuns(vec!["codex"]));
    assert!(c
        .tick(&installs, &src, &idle, &env, &opt, now + 1_000, &mut |e| ev
            .push(e))
        .unwrap());
    assert_eq!(names(&ev), ["clis://update_progress", "clis://updated"]);
    assert_eq!(
        scan(&path, &["claude"])[0].version.as_deref(),
        Some("2.1.300")
    );
    // Pass finished: quiet until 6 h.
    assert!(!c
        .tick(&installs, &src, &idle, &env, &opt, now + 2_000, &mut |_| {})
        .unwrap());
    assert_eq!(c.history("claude").unwrap().last().unwrap().2, "updated");
}

#[test]
fn background_job_reports_a_failed_auto_update() {
    let d = tmp("job-fail");
    let prefix = d.join("npm");
    npm_install(&prefix, "2.1.290");
    let path = format!("{}:/usr/bin:/bin", prefix.join("bin").display());
    let installs = scan(&path, &["claude"]);
    let c = Clis::memory().unwrap();
    c.set_tool_policy("claude", ToolPolicy::AutoWhenIdle)
        .unwrap();
    let h = FakeHttp(vec![(
        "http://npm/@anthropic-ai/claude-code/latest",
        r#"{"version":"2.1.301"}"#,
    )]);
    let src = Sources {
        http: &h,
        registry: "http://npm",
        github: "http://gh",
    };
    let opt = UpdateOptions {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(5),
    };
    let mut ev = vec![];
    c.tick(
        &installs,
        &src,
        &Idle,
        &npm_env(&prefix, "2.1.301"),
        &opt,
        now_ms(),
        &mut |e| ev.push(e),
    )
    .unwrap();
    let last = ev.last().unwrap();
    assert_eq!(last.name(), "clis://update_failed");
    let CliEvent::UpdateFailed(o) = last else {
        panic!()
    };
    assert_eq!(o.status, UpdateStatus::RolledBack);
    assert_eq!(c.pinned("claude").unwrap().unwrap().version, "2.1.290");
    // Pinned now: the job stops announcing and stops updating this tool.
    let mut ev2 = vec![];
    c.tick(
        &installs,
        &src,
        &Idle,
        &npm_env(&prefix, ""),
        &opt,
        now_ms() + 7 * 3_600_000,
        &mut |e| ev2.push(e),
    )
    .unwrap();
    assert!(ev2.is_empty(), "{ev2:?}");
}

#[test]
fn gh_is_tracked_with_version_latest_and_auth_status() {
    let d = tmp("gh");
    let b = d.join("bin");
    std::fs::create_dir_all(&b).unwrap();
    std::os::unix::fs::symlink(bins().join("fake-gh"), b.join("gh")).unwrap();
    assert!(TOOLS.contains(&"gh"));
    let v = scan(&format!("{}:/usr/bin:/bin", b.display()), &["gh"]);
    let gh = v
        .iter()
        .find(|i| i.tool == "gh" && i.path.starts_with(&b))
        .unwrap();
    assert_eq!(gh.version.as_deref(), Some("2.81.0"));
    let h = FakeHttp(vec![(
        "https://gh/repos/cli/cli/releases/latest",
        r#"{"tag_name":"v2.82.0"}"#,
    )]);
    let l = latest(&h, "gh", "https://reg", "https://gh").unwrap();
    assert_eq!(
        (l.version.as_str(), l.source.as_str()),
        ("2.82.0", "github")
    );
    let run = |mode: &str| {
        auth_status("gh", &b.join("gh"), &[("FAKE_GH_AUTH".into(), mode.into())]).unwrap()
    };
    let ok = run("ok");
    assert_eq!(ok.state, AuthState::SignedIn);
    assert_eq!(
        (ok.identity.as_deref(), ok.host.as_deref()),
        (Some("octocat"), Some("github.com"))
    );
    assert_eq!(ok.scopes, ["gist", "read:org", "repo"]);
    let j = serde_json::to_string(&ok).unwrap();
    assert!(!j.contains("gho_"), "token line never leaves the parser");
    assert_eq!(run("invalid").state, AuthState::Revoked);
    assert_eq!(run("none").state, AuthState::SignedOut);
    assert!(
        auth_status("codex", &b.join("gh"), &[]).is_none(),
        "agent CLIs use seq-accounts"
    );
}

#[test]
fn seq_clis_never_reads_gh_token_storage() {
    let s = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
    for bad in ["hosts.yml", "oauth_token", "auth token", "GH_TOKEN"] {
        assert!(!s.contains(bad), "seq-clis must not touch {bad}");
    }
}

/// A `--version` result is cached on the binary's (path, mtime, size): a second scan answers from the store
/// instead of re-spawning, and a replaced binary is probed again.
#[test]
fn cached_scan_probes_a_binary_once_until_it_changes() {
    let d = tmp("scancache");
    let cli = d.join("claude");
    let count = d.join("count");
    let fake = |v: &str| {
        std::fs::write(
            &cli,
            format!("#!/bin/sh\necho x >> \"$(dirname \"$0\")/count\"\necho '{v} (Claude Code)'\n"),
        )
        .unwrap();
        set_exec(&cli);
    };
    fake("1.0.0");
    let c = Clis::memory().unwrap();
    let path = format!("{}:/usr/bin:/bin", d.display());
    let one = c.scan(&path, &["claude"], Duration::from_secs(30)).unwrap();
    assert_eq!(one[0].version.as_deref(), Some("1.0.0"));
    let two = c.scan(&path, &["claude"], Duration::from_secs(30)).unwrap();
    assert_eq!(two[0].version.as_deref(), Some("1.0.0"));
    assert_eq!(
        std::fs::read_to_string(&count).unwrap().lines().count(),
        1,
        "the second scan re-probed instead of using the cache"
    );
    // A new size alone must miss the (path, mtime, size) key, so the rewrite needs no clock wait.
    let fake = |v: &str| {
        std::fs::write(
            &cli,
            format!("#!/bin/sh\n# padding padding\necho x >> \"$(dirname \"$0\")/count\"\necho '{v} (Claude Code)'\n"),
        )
        .unwrap();
        set_exec(&cli);
    };
    fake("1.1.0");
    let three = c.scan(&path, &["claude"], Duration::from_secs(30)).unwrap();
    assert_eq!(three[0].version.as_deref(), Some("1.1.0"));
    assert_eq!(
        std::fs::read_to_string(&count).unwrap().lines().count(),
        2,
        "a replaced binary was not re-probed"
    );
}
