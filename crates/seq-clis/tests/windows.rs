//! Windows rules with fake bins: `.exe` / `.cmd` / `.ps1` shims, spaces in paths, PATH quirks and
//! the npm update flow through a fake `npm.cmd`. Real `claude.exe` / `codex.cmd` are never run.
#![cfg(windows)]
use seq_clis::*;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn bins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}

/// A fresh scratch dir whose name contains a space, like `C:\Users\devuser Smith`.
fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqc win {tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Write with CRLF, as the real shims have.
fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text.replace('\n', "\r\n")).unwrap();
}

const PKG: &str = r"node_modules\@anthropic-ai\claude-code";

/// npm global layout on Windows: `<prefix>\claude{,.cmd,.ps1}` next to `<prefix>\node_modules`.
/// `claude.cmd` answers `--version` from the package's VERSION file and, like the real shim, names
/// `...\cli.js` as the program it runs.
fn npm_global(prefix: &Path, version: &str) {
    let pkg = prefix.join(PKG);
    write(&pkg.join("VERSION"), &format!("{version} (Claude Code)\n"));
    write(&pkg.join("cli.js"), "// fake\n");
    write(
        &prefix.join("claude.cmd"),
        r#"@ECHO off
SET "dp0=%~dp0"
SET "vf=%dp0%node_modules\@anthropic-ai\claude-code\VERSION"
IF "%~1"=="--version" (
  TYPE "%vf%"
  EXIT /b 0
)
"%dp0%\node_modules\@anthropic-ai\claude-code\cli.js" %*
"#,
    );
    write(
        &prefix.join("claude.ps1"),
        "$basedir=Split-Path $MyInvocation.MyCommand.Definition -Parent\n& \"$basedir/node_modules/@anthropic-ai/claude-code/cli.js\" $args\n",
    );
    // npm also drops an extensionless sh script; Windows cannot run it.
    write(&prefix.join("claude"), "#!/bin/sh\nexit 1\n");
}

fn path_of(dirs: &[&Path]) -> String {
    std::env::join_paths(dirs)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn npm_env(prefix: &Path, broken: &str) -> Vec<(String, String)> {
    vec![
        ("PATH".into(), path_of(&[&bins(), prefix])),
        ("FAKE_PREFIX".into(), prefix.to_string_lossy().into()),
        ("FAKE_BROKEN".into(), broken.into()),
    ]
}

fn opts() -> UpdateOptions {
    UpdateOptions {
        wait: Duration::from_secs(5),
        poll: Duration::from_millis(5),
    }
}

#[test]
fn npm_cmd_ps1_and_sh_script_make_one_npm_install() {
    let d = tmp("npm");
    let prefix = d.join(r"Max Smith\AppData\Roaming\npm");
    npm_global(&prefix, "2.1.290");
    let v = scan_path(&path_of(&[&prefix]), &["claude"]);
    assert_eq!(v.len(), 1, "cmd and ps1 share a target: {v:?}");
    let i = &v[0];
    assert!(i.path.ends_with("claude.cmd"), "{:?}", i.path);
    assert_eq!(
        (i.method, i.version.as_deref(), i.shadowed_by.as_ref()),
        (Method::Npm, Some("2.1.290"), None)
    );
    assert!(i.real_path.ends_with("claude-code\\cli.js"), "{i:?}");
    assert_eq!(install_label(i), "npm global (.cmd shim)");
}

#[test]
fn negative_control_the_extensionless_sh_script_alone_is_not_an_install() {
    let d = tmp("sh-only");
    write(&d.join("claude"), "#!/bin/sh\nexit 1\n");
    assert!(scan_path(&path_of(&[&d]), &["claude"]).is_empty());
    // Positive control: the same dir with a .cmd is found.
    write(&d.join("claude.cmd"), "@echo off\necho 1.0.0\n");
    let v = scan_path(&path_of(&[&d]), &["claude"]);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].version.as_deref(), Some("1.0.0"));
}

#[test]
fn ps1_only_install_is_detected_as_npm() {
    let d = tmp("ps1");
    let prefix = d.join("npm");
    npm_global(&prefix, "2.1.290");
    std::fs::remove_file(prefix.join("claude.cmd")).unwrap();
    let v = scan_path(&path_of(&[&prefix]), &["claude"]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(v[0].path.ends_with("claude.ps1"));
    assert_eq!(v[0].method, Method::Npm);
}

#[test]
fn exe_wins_over_cmd_in_one_dir_and_path_order_decides_the_active_install() {
    let d = tmp("order");
    let (a, b) = (d.join("a"), d.join("b"));
    npm_global(&b, "2.1.290");
    write(&a.join("claude.exe"), "MZ not a real program");
    write(&a.join("claude.cmd"), "@echo off\necho 9.9.9\n");
    let v = scan_path(&path_of(&[&a, &b]), &["claude"]);
    let names: Vec<_> = v
        .iter()
        .map(|i| i.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["claude.exe", "claude.cmd", "claude.cmd"], "{v:?}");
    assert_eq!(v[0].shadowed_by, None);
    assert_eq!(
        v[1].shadowed_by.as_deref(),
        Some(a.join("claude.exe").as_path())
    );
    assert_eq!(
        v[2].shadowed_by.as_deref(),
        Some(a.join("claude.exe").as_path())
    );
    // Reverse the PATH: the npm install is now the active one.
    let v = scan_path(&path_of(&[&b, &a]), &["claude"]);
    assert_eq!(v[0].method, Method::Npm);
    assert_eq!(v[0].shadowed_by, None);
}

#[test]
fn path_with_empty_quoted_and_case_variant_entries_finds_each_install_once() {
    let d = tmp("pathq");
    let prefix = d.join(r"Max Smith\npm");
    npm_global(&prefix, "2.1.290");
    let upper = prefix.to_string_lossy().to_uppercase();
    let raw = format!(
        r#";"{}";;{};C:\definitely\not\here;"#,
        prefix.display(),
        upper
    );
    let v = scan_path(&raw, &["claude"]);
    assert_eq!(
        v.len(),
        1,
        "same dir under two spellings is one install: {v:?}"
    );
    assert_eq!(v[0].version.as_deref(), Some("2.1.290"));
}

#[test]
fn real_path_has_no_verbatim_prefix() {
    let d = tmp("verbatim");
    let prefix = d.join("npm");
    npm_global(&prefix, "2.1.290");
    let i = &scan_path(&path_of(&[&prefix]), &["claude"])[0];
    for p in [&i.path, &i.real_path] {
        assert!(
            !p.to_string_lossy().starts_with(r"\\?\"),
            "the UI shows this path: {p:?}"
        );
    }
}

#[test]
fn version_comes_only_from_a_successful_version_command() {
    let d = tmp("junk");
    // A CLI that crashes on startup prints Node's own version in its stack trace.
    write(
        &d.join("claude.cmd"),
        "@echo off\necho Error: Cannot find module 'x'\necho Node.js v22.11.0\nexit /b 1\n",
    );
    let v = scan_path(&path_of(&[&d]), &["claude"]);
    assert_eq!(v.len(), 1, "a broken install is still listed");
    assert_eq!(v[0].version, None, "22.11.0 is Node, not claude");
    // Positive control: the same text with a zero exit is read as a version.
    write(
        &d.join("claude.cmd"),
        "@echo off\necho Node.js v22.11.0\nexit /b 0\n",
    );
    assert_eq!(
        scan_path(&path_of(&[&d]), &["claude"])[0]
            .version
            .as_deref(),
        Some("22.11.0")
    );
}

#[test]
fn version_command_output_edge_cases() {
    let d = tmp("vers");
    for (out, want) in [
        ("2.1.296 (Claude Code)", Some("2.1.296")),
        ("v2.1.296", Some("2.1.296")),
        ("codex-cli 0.163.0-beta.2", Some("0.163.0-beta.2")),
        ("gh version 2.81.0 (2025-10-01)", Some("2.81.0")),
        ("welcome to the cli", None),
        ("", None),
    ] {
        write(
            &d.join("claude.cmd"),
            &format!("@echo off\necho {out}\nexit /b 0\n"),
        );
        let v = scan_path(&path_of(&[&d]), &["claude"]);
        assert_eq!(v[0].version.as_deref(), want, "{out:?}");
    }
}

#[test]
fn a_hung_version_command_times_out_without_hanging_the_caller() {
    let d = tmp("hang");
    write(
        &d.join("slow.cmd"),
        "@echo off\nping -n 8 127.0.0.1 >nul\necho 1.2.3\n",
    );
    let t0 = Instant::now();
    let (ok, text) = run_capture(
        &[
            d.join("slow.cmd").to_string_lossy().into(),
            "--version".into(),
        ],
        &[],
        Duration::from_millis(300),
    )
    .unwrap();
    assert!(!ok && text == "timed out", "{text:?}");
    assert!(t0.elapsed() < Duration::from_secs(4), "{:?}", t0.elapsed());
    assert_eq!(parse_version(&text), None);
}

#[test]
fn bare_program_names_resolve_to_cmd_shims_on_path() {
    // `npm`, `pnpm` and friends are `.cmd` files on Windows; the std spawn only tries `.exe`.
    let d = tmp("resolve");
    write(&d.join("hello.cmd"), "@echo off\necho hi %*\n");
    let env = vec![("PATH".to_string(), path_of(&[&d]))];
    let (ok, text) = run_capture(
        &["hello".into(), "there".into()],
        &env,
        Duration::from_secs(5),
    )
    .unwrap();
    assert!(ok && text.trim() == "hi there", "{text:?}");
    let (ok, text) = run_streaming(
        &["hello".into(), "again".into()],
        &env,
        Duration::from_secs(5),
        &mut |_| {},
    )
    .unwrap();
    assert!(ok && text.trim() == "hi again", "{text:?}");
    // Negative control: a name that is nowhere on PATH is still an error.
    assert!(run_capture(&["nope".into()], &env, Duration::from_secs(5)).is_err());
}

#[test]
fn npm_update_on_windows_waits_for_the_run_then_installs_and_smoke_tests() {
    let d = tmp("upd");
    let prefix = d.join(r"Max Smith\npm");
    npm_global(&prefix, "2.1.290");
    let path = path_of(&[&prefix]);
    let i = &scan_path(&path, &["claude"])[0];
    struct BusyTwice(Cell<u32>);
    impl TurnGate for BusyTwice {
        fn busy(&self, _: &str) -> bool {
            self.0.set(self.0.get() + 1);
            self.0.get() <= 2
        }
    }
    let gate = BusyTwice(Cell::new(0));
    let c = Clis::memory().unwrap();
    let p = plan(i, "2.1.300", vec![]);
    assert_eq!(p.argv[0], "npm");
    let o = c
        .update(i, &p, &gate, &npm_env(&prefix, ""), &opts())
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Updated, "{:?}", o.log);
    assert_eq!(gate.0.get(), 3, "polled until idle");
    assert_eq!(o.smoke.as_deref(), Some("ok"));
    assert_eq!(
        scan_path(&path, &["claude"])[0].version.as_deref(),
        Some("2.1.300")
    );
}

#[test]
fn npm_update_on_windows_rolls_back_and_pins_on_a_failed_smoke_test() {
    let d = tmp("rb");
    let prefix = d.join("npm");
    npm_global(&prefix, "2.1.290");
    let path = path_of(&[&prefix]);
    let i = &scan_path(&path, &["claude"])[0];
    let c = Clis::memory().unwrap();
    let o = c
        .update(
            i,
            &plan(i, "2.1.301", vec![]),
            &Idle,
            &npm_env(&prefix, "2.1.301"),
            &opts(),
        )
        .unwrap();
    assert_eq!(o.status, UpdateStatus::RolledBack, "{:?}", o.log);
    let log = std::fs::read_to_string(prefix.join("npm.log")).unwrap();
    assert_eq!(
        log.lines().map(str::trim).collect::<Vec<_>>(),
        [
            "npm install -g @anthropic-ai/claude-code@2.1.301",
            "npm install -g @anthropic-ai/claude-code@2.1.290",
        ],
        "same installer, exact previous version"
    );
    assert_eq!(
        scan_path(&path, &["claude"])[0].version.as_deref(),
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
            &opts(),
        )
        .unwrap();
    assert_eq!(again.status, UpdateStatus::Skipped, "pinned: no install");
    assert_eq!(
        std::fs::read_to_string(prefix.join("npm.log"))
            .unwrap()
            .lines()
            .count(),
        2,
        "the skipped update ran nothing"
    );
}

#[test]
fn npm_update_on_windows_reports_eacces_without_rollback_or_pin() {
    let d = tmp("eacces");
    let prefix = d.join("npm");
    npm_global(&prefix, "2.1.290");
    let path = path_of(&[&prefix]);
    let i = &scan_path(&path, &["claude"])[0];
    let c = Clis::memory().unwrap();
    let mut env = npm_env(&prefix, "");
    env.push(("FAKE_EACCES".into(), "1".into()));
    let o = c
        .update(i, &plan(i, "2.1.300", vec![]), &Idle, &env, &opts())
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Failed, "{:?}", o.log);
    assert_eq!(
        o.fixes,
        ["npm_user_prefix", "reinstall_with_winget", "run_manually"]
    );
    assert!(c.pinned("claude").unwrap().is_none());
    assert_eq!(
        std::fs::read_to_string(prefix.join("npm.log"))
            .unwrap()
            .lines()
            .count(),
        1,
        "no rollback install"
    );
}

#[test]
fn run_capture_drains_output_larger_than_the_pipe_buffer() {
    // The npm and GitHub release documents are far bigger than a Windows pipe buffer (4 KiB).
    let d = tmp("big");
    write(
        &d.join("big.cmd"),
        "@echo off\nfor /l %%i in (1,1,3000) do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\necho END\n",
    );
    let t0 = Instant::now();
    let (ok, text) = run_capture(
        &[d.join("big.cmd").to_string_lossy().into()],
        &[],
        Duration::from_secs(15),
    )
    .unwrap();
    assert!(ok, "timed out or failed after {:?}", t0.elapsed());
    assert!(text.len() > 150_000 && text.trim_end().ends_with("END"));
    assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
}

#[test]
fn a_hung_installer_is_killed_at_the_timeout_and_streamed_lines_arrive_first() {
    let d = tmp("hang-stream");
    write(
        &d.join("slow.cmd"),
        "@echo off\necho Downloading 10%%\nping -n 8 127.0.0.1 >nul\necho done\n",
    );
    let t0 = Instant::now();
    let mut lines = vec![];
    let (ok, text) = run_streaming(
        &[d.join("slow.cmd").to_string_lossy().into()],
        &[],
        Duration::from_millis(1500),
        &mut |l| lines.push(l.to_string()),
    )
    .unwrap();
    assert!(!ok && text == "timed out", "{text:?}");
    assert_eq!(
        lines,
        ["Downloading 10%"],
        "the line before the hang was delivered"
    );
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
}

/// npm global layout for Gemini CLI: `<prefix>\gemini.cmd` next to `<prefix>\node_modules\@google\gemini-cli`.
fn npm_gemini(prefix: &Path, version: &str) {
    let pkg = prefix.join(r"node_modules\@google\gemini-cli");
    write(&pkg.join("VERSION"), &format!("{version}\n"));
    write(&pkg.join("cli.js"), "// fake\n");
    write(
        &prefix.join("gemini.cmd"),
        r#"@ECHO off
SET "dp0=%~dp0"
IF "%~1"=="--version" (
  TYPE "%dp0%node_modules\@google\gemini-cli\VERSION"
  EXIT /b 0
)
"#,
    );
}

#[test]
fn gemini_is_updated_for_the_person_with_progress_and_a_result() {
    // The app says Gemini CLI has an update: the runner runs npm itself (a fake one), streams what it prints and
    // ends with an outcome whose smoke test saw the new version. It never hands the person a command to type.
    let d = tmp("gem");
    let prefix = d.join(r"Max Smith\npm");
    npm_gemini(&prefix, "0.5.0");
    let path = path_of(&[&prefix]);
    let i = &scan_path(&path, &["gemini"])[0];
    assert_eq!(
        (i.method, i.version.as_deref()),
        (Method::Npm, Some("0.5.0"))
    );
    let p = plan(i, "0.6.0", vec![]);
    assert_eq!(p.argv, ["npm", "install", "-g", "@google/gemini-cli@0.6.0"]);
    assert!(!p.needs_privilege && p.advisory.is_none(), "{p:?}");
    let c = Clis::memory().unwrap();
    let mut seen = vec![];
    let o = c
        .update_with_progress(i, &p, &Idle, &npm_env(&prefix, ""), &opts(), &mut |u| {
            seen.push(u)
        })
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Updated, "{:?}", o.log);
    assert_eq!(o.smoke.as_deref(), Some("ok"));
    assert!(o.fixes.is_empty() && o.command.is_none());
    assert!(
        seen.iter()
            .any(|u| u.line.as_deref() == Some("added 1 package")),
        "installer lines stream: {seen:?}"
    );
    assert_eq!(
        seen.last().map(|u| (u.step.as_str(), u.pct)),
        Some(("smoke_test", 100))
    );
    assert_eq!(
        scan_path(&path, &["gemini"])[0].version.as_deref(),
        Some("0.6.0")
    );
    // A failing installer is a result with the ways out, not a command to type.
    let mut env = npm_env(&prefix, "");
    env.push(("FAKE_EACCES".into(), "1".into()));
    let now = &scan_path(&path, &["gemini"])[0];
    let o = c
        .update(now, &plan(now, "0.7.0", vec![]), &Idle, &env, &opts())
        .unwrap();
    assert_eq!(o.status, UpdateStatus::Failed);
    assert!(
        o.fixes.iter().any(|f| f == "run_manually") && o.reason.is_some(),
        "{o:?}"
    );
}

/// cli-versions-1: a fake CLI's `--version` against the minimum: low is below_minimum with the one activity line,
/// high is ok with none, no `--version` answer is unknown with none.
#[test]
fn fake_cli_version_low_high_and_none_against_the_minimum() {
    let d = tmp("minver");
    let (low, high, mute) = (d.join("low"), d.join("high"), d.join("mute"));
    write(
        &low.join("claude.cmd"),
        "@echo off\necho 2.0.3 (Claude Code)\n",
    );
    write(
        &high.join("claude.cmd"),
        "@echo off\necho 2.1.4 (Claude Code)\n",
    );
    write(&mute.join("claude.cmd"), "@echo off\nexit /b 1\n");
    let read = |dir: &Path| scan_path(&path_of(&[dir]), &["claude"])[0].version.clone();
    let (vl, vh, vm) = (read(&low), read(&high), read(&mute));
    assert_eq!(
        (vl.as_deref(), vh.as_deref(), vm.as_deref()),
        (Some("2.0.3"), Some("2.1.4"), None)
    );
    let s = version_status("claude", vl.as_deref());
    assert_eq!(s.status, VersionStatus::BelowMinimum);
    assert_eq!(s.min_version.as_deref(), Some("2.1.0"));
    assert_eq!(s.update_hint.as_deref(), Some("claude update"));
    assert_eq!(
        below_minimum_line("claude", vl.as_deref()).as_deref(),
        Some("Claude CLI 2.0.3 is below the supported 2.1.0; update with `claude update`")
    );
    assert_eq!(
        version_status("claude", vh.as_deref()).status,
        VersionStatus::Ok
    );
    assert_eq!(below_minimum_line("claude", vh.as_deref()), None);
    assert_eq!(
        version_status("claude", vm.as_deref()).status,
        VersionStatus::Unknown
    );
    assert_eq!(below_minimum_line("claude", vm.as_deref()), None);
    assert_eq!(read_version(&mute.join("claude.cmd"), &[]), None);
}
