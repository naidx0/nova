//! Pure logic: no POSIX scripts, no symlinks, no permissions. Runs on every platform.
use seq_clis::*;
use std::path::{Path, PathBuf};

#[cfg(windows)]
#[test]
fn default_shell_reads_windows_path_without_unix_shell() {
    let shell = Shell::default();
    assert!(shell.program.ends_with("cmd.exe"), "{:?}", shell.program);
    assert!(!shell.path_var().unwrap().is_empty());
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
fn classify_and_versions() {
    for (p, m) in [
        (
            "/usr/lib/node_modules/@openai/codex/bin/codex.js",
            Method::Npm,
        ),
        (
            "/home/u/.local/share/pnpm/global/5/node_modules/x",
            Method::Pnpm,
        ),
        ("/home/u/.bun/install/global/node_modules/x", Method::Bun),
        ("/home/u/.volta/tools/image/x", Method::Volta),
        (
            "/opt/homebrew/Caskroom/claude-code/2.1.1/claude",
            Method::Brew,
        ),
        (
            "/home/u/.codex/packages/standalone/releases/0.162.1-x86_64/bin/codex",
            Method::Native,
        ),
        // Expectation fixed: /usr/bin is the OS package manager's prefix. v3 reports it as `system`
        // (advisory-only update) instead of `unknown`, so scene 14 can name the real method.
        ("/usr/bin/gemini", Method::System),
        ("/opt/x/gemini", Method::Unknown),
    ] {
        assert_eq!(classify(Path::new(p)), m, "{p}");
    }
    assert_eq!(
        parse_version("codex-cli 0.162.1").as_deref(),
        Some("0.162.1")
    );
    assert_eq!(
        parse_version("2.1.296 (Claude Code)").as_deref(),
        Some("2.1.296")
    );
    assert_eq!(
        parse_version("v1.2.3-beta.4 build").as_deref(),
        Some("1.2.3-beta.4")
    );
    assert_eq!(parse_version("rust-v0.50.0").as_deref(), Some("0.50.0"));
    assert!(cmp_versions("2.1.10", "2.1.9").is_gt());
    assert!(cmp_versions("1.0.0-rc.1", "1.0.0").is_lt());
}

#[test]
fn latest_from_npm_then_github() {
    let h = FakeHttp(vec![
        (
            "http://npm/@anthropic-ai/claude-code/latest",
            r#"{"name":"@anthropic-ai/claude-code","version":"2.1.300"}"#,
        ),
        (
            "http://gh/repos/openai/codex/releases/latest",
            r#"{"tag_name":"rust-v0.163.0"}"#,
        ),
        (
            "http://npm/@xai-official/grok/latest",
            r#"{"name":"@xai-official/grok","version":"1.0.14"}"#,
        ),
    ]);
    let c = latest(&h, "claude", "http://npm", "http://gh").unwrap();
    assert_eq!((c.version.as_str(), c.source.as_str()), ("2.1.300", "npm"));
    let g = latest(&h, "grok", "http://npm", "http://gh").unwrap();
    assert_eq!((g.version.as_str(), g.source.as_str()), ("1.0.14", "npm"));
    let x = latest(&h, "codex", "http://npm", "http://gh").unwrap();
    assert_eq!(
        (x.version.as_str(), x.source.as_str()),
        ("0.163.0", "github"),
        "npm 404 falls back to GitHub"
    );
    assert!(latest(&h, "cursor-agent", "http://npm", "http://gh").is_err());
}

#[test]
fn cursor_fx_and_pi_latest_versions_come_from_their_own_release_sources() {
    let h = FakeHttp(vec![
        (
            "https://cursor.com/install",
            r#"TEMP_EXTRACT_DIR="$HOME/.local/share/cursor-agent/versions/.tmp-2026.11.22-e9042b2-$(date +%s)"
DOWNLOAD_URL="https://downloads.cursor.com/lab/2026.11.22-e9042b2/${OS}/${ARCH}/agent-cli-package.tar.gz""#,
        ),
        ("https://releases.fx.sh/latest.txt", "v0.0.14\n"),
        (
            "http://npm/@earendil-works/pi-coding-agent/latest",
            r#"{"name":"@earendil-works/pi-coding-agent","version":"0.84.3"}"#,
        ),
    ]);
    let c = latest(&h, "cursor-agent", "http://npm", "http://gh")
        .unwrap_or_else(|e| panic!("cursor latest: {e}"));
    assert_eq!(
        (c.version.as_str(), c.source.as_str()),
        ("2026.11.22", "cursor")
    );
    let f =
        latest(&h, "fx", "http://npm", "http://gh").unwrap_or_else(|e| panic!("fx latest: {e}"));
    assert_eq!((f.version.as_str(), f.source.as_str()), ("0.0.14", "fx"));
    let p =
        latest(&h, "pi", "http://npm", "http://gh").unwrap_or_else(|e| panic!("pi latest: {e}"));
    assert_eq!((p.version.as_str(), p.source.as_str()), ("0.84.3", "npm"));
}

#[test]
fn install_json_carries_package_and_method_label() {
    let i = CliInstall {
        tool: "codex".into(),
        path: "/u/bin/codex".into(),
        real_path: "/u/lib/node_modules/@openai/codex/bin/codex.js".into(),
        version: Some("0.162.1".into()),
        method: Method::Npm,
        shadowed_by: None,
        pinned: None,
    };
    let j = serde_json::to_value(&i).unwrap();
    assert_eq!(j["package"], "@openai/codex");
    assert_eq!(j["method_label"], "npm global");
    assert_eq!(j["method"], "npm");
    let back: CliInstall = serde_json::from_value(j).unwrap();
    assert_eq!(back, i, "derived fields are ignored on read");
    assert_eq!(method_label(Method::Native), "native installer");
    assert!(["linux", "macos", "windows"].contains(&platform()));
}

#[test]
fn release_notes_from_github_then_npm_time() {
    let h = FakeHttp(vec![
        (
            "https://gh/repos/openai/codex/releases/tags/rust-v0.163.0",
            r###"{"html_url":"https://github.com/openai/codex/releases/tag/rust-v0.163.0","published_at":"2026-10-20T12:00:00Z","body":"## Highlights\n- Faster resume\n* Fix sandbox on macOS\n"}"###,
        ),
        (
            "https://reg/@anthropic-ai/claude-code",
            r#"{"time":{"2.1.300":"2026-10-19T08:00:00Z"}}"#,
        ),
    ]);
    let r = release(&h, "codex", "0.163.0", "https://reg", "https://gh").unwrap();
    assert_eq!(r.source, "github");
    assert_eq!(r.notes, ["Faster resume", "Fix sandbox on macOS"]);
    assert_eq!(r.released_at, Some(1792497600000));
    assert_eq!(r.package.as_deref(), Some("@openai/codex"));
    assert!(!r.tested);
    let c = release(&h, "claude", "2.1.300", "https://reg", "https://gh").unwrap();
    assert_eq!((c.source.as_str(), c.notes.len()), ("npm", 0));
    assert_eq!(c.released_at, Some(1792396800000));
    assert!(release(&h, "gemini", "1.0.0", "https://reg", "https://gh").is_err());
    assert_eq!(release_notes("one\n\ntwo"), ["one", "two"]);
}

#[test]
fn policy_auto_for_tested_ask_for_new_and_respects_pins() {
    let c = Clis::memory().unwrap();
    assert_eq!(c.policy().unwrap(), UpdatePolicy::default());
    assert_eq!(UpdatePolicy::default().tested, PolicyMode::Auto);
    assert_eq!(UpdatePolicy::default().untested, PolicyMode::Ask);
    let inst = |tool: &str, v: &str| CliInstall {
        tool: tool.into(),
        path: "/x".into(),
        real_path: "/x".into(),
        version: Some(v.into()),
        method: Method::Native,
        shadowed_by: None,
        pinned: None,
    };
    assert!(is_tested("claude", "2.1.296"));
    let installs = [
        inst("claude", "2.1.290"),
        inst("codex", "0.150.0"),
        inst("opencode", "1.0.0"),
    ];
    let now = now_ms();
    let latest = |t: &str, v: &str| LatestInfo {
        tool: t.into(),
        version: v.into(),
        source: "npm".into(),
        fetched_at: now,
    };
    let l = [
        latest("claude", "2.1.296"),
        latest("codex", "0.170.0"),
        latest("opencode", "1.0.0"),
    ];
    let v = c.check(&installs, &l).unwrap();
    let act: Vec<CheckAction> = v.iter().map(|x| x.action).collect();
    assert_eq!(
        act,
        [CheckAction::Auto, CheckAction::Ask, CheckAction::None]
    );
    assert!(v[0].tested && !v[1].tested);
    c.set_policy(None, Some(PolicyMode::Never)).unwrap();
    assert_eq!(
        c.check(&installs, &l).unwrap()[1].action,
        CheckAction::Never
    );
    c.pin("claude", "2.1.290", "user").unwrap();
    assert_eq!(
        c.check(&installs, &l).unwrap()[0].action,
        CheckAction::Pinned
    );
    let reopened = c.policy().unwrap();
    assert_eq!(
        (reopened.tested, reopened.untested),
        (PolicyMode::Auto, PolicyMode::Never)
    );
}

#[test]
fn real_install_methods_including_windows_paths() {
    for (p, m) in [
        (
            r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Packages\OpenAI.Codex_Microsoft.Winget.Source_8wekyb3d8bbwe\codex.exe",
            Method::Winget,
        ),
        (
            r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\codex.exe",
            Method::Winget,
        ),
        (
            r"C:\Users\devuser\AppData\Roaming\npm\claude.cmd",
            Method::Npm,
        ),
        (r"C:\Users\devuser\.local\bin\claude.exe", Method::Native),
        (
            "/home/linuxbrew/.linuxbrew/Cellar/gh/2.81.0/bin/gh",
            Method::Brew,
        ),
        ("/usr/bin/gh", Method::System),
    ] {
        assert_eq!(classify(Path::new(p)), m, "{p}");
    }
    let mk = |tool: &str, path: &str| {
        let p = PathBuf::from(path);
        CliInstall {
            tool: tool.into(),
            method: classify(&p),
            path: p.clone(),
            real_path: p,
            version: Some("1.0.0".into()),
            shadowed_by: None,
            pinned: None,
        }
    };
    let shim = mk("claude", r"C:\Users\devuser\AppData\Roaming\npm\claude.cmd");
    let j = serde_json::to_value(&shim).unwrap();
    assert_eq!(j["method_label"], "npm global (.cmd shim)");
    assert_eq!(j["package"], "@anthropic-ai/claude-code");
    let wg = mk(
        "codex",
        r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\codex.exe",
    );
    let j = serde_json::to_value(&wg).unwrap();
    assert_eq!(
        (
            j["method"].as_str(),
            j["method_label"].as_str(),
            j["package"].as_str()
        ),
        (Some("winget"), Some("winget"), Some("OpenAI.Codex"))
    );
    assert_eq!(
        plan(&wg, "0.72.0", vec![]).argv,
        [
            "winget",
            "upgrade",
            "--id",
            "OpenAI.Codex",
            "--exact",
            "--version",
            "0.72.0",
            "--silent"
        ]
    );
    let gh = mk("gh", "/opt/homebrew/Cellar/gh/2.81.0/bin/gh");
    assert_eq!(serde_json::to_value(&gh).unwrap()["package"], "gh");
    assert_eq!(plan(&gh, "2.82.0", vec![]).argv, ["brew", "upgrade", "gh"]);
    let cask = mk("claude", "/opt/homebrew/Caskroom/claude-code/2.1.1/claude");
    assert_eq!(
        plan(&cask, "2.2.0", vec![]).argv,
        ["brew", "upgrade", "--cask", "claude-code"]
    );
    let sys = plan(&mk("gh", "/usr/bin/gh"), "2.82.0", vec![]);
    assert!(sys.argv.is_empty() && sys.advisory.unwrap().contains("never uses sudo"));
}

fn file(path: &str, text: &str) -> impl Fn(&Path) -> Option<String> {
    let (path, text) = (path.to_lowercase(), text.to_string());
    move |p: &Path| (p.to_string_lossy().to_lowercase() == path).then(|| text.clone())
}

const NPM_CMD: &str = r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0
IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)
endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\@anthropic-ai\claude-code\cli.js" %*
"#;

#[test]
fn windows_cmd_shims_are_unwrapped_before_classification() {
    // npm: the .cmd names no tool path itself; the target is relative to the shim directory.
    let npm = r"C:\Users\x\AppData\Roaming\npm\claude.cmd";
    let read = file(npm, NPM_CMD);
    let target = unwrap_shim(Path::new(npm), &read);
    assert_eq!(
        target,
        PathBuf::from(
            r"C:\Users\x\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js"
        )
    );
    assert_eq!(classify_shimmed(Path::new(npm), &read), Method::Npm);

    // npm .ps1 uses $basedir with forward slashes.
    let ps1 = r"C:\Users\x\AppData\Roaming\npm\codex.ps1";
    let read = file(
        ps1,
        "$basedir=Split-Path $MyInvocation.MyCommand.Definition -Parent\n& \"$basedir/node_modules/@openai/codex/bin/codex.js\" $args\n",
    );
    assert_eq!(
        unwrap_shim(Path::new(ps1), &read),
        PathBuf::from(r"C:\Users\x\AppData\Roaming\npm\node_modules/@openai/codex/bin/codex.js")
    );
    assert_eq!(classify_shimmed(Path::new(ps1), &read), Method::Npm);

    // npm's generated PowerShell shim launches node$exe before the package entrypoint.
    // Resolve the CLI target, not the Node launcher, so .cmd and .ps1 deduplicate.
    let generated_ps1 = r#"$basedir=Split-Path $MyInvocation.MyCommand.Definition -Parent
$exe=""
if ($PSVersionTable.PSVersion -lt "6.0" -or $IsWindows) {
  $exe=".exe"
}
if (Test-Path "$basedir/node$exe") {
  & "$basedir/node$exe" "$basedir/node_modules/@openai/codex/bin/codex.js" $args
} else {
  & "node" "$basedir/node_modules/@openai/codex/bin/codex.js" $args
}
"#;
    let read = file(ps1, generated_ps1);
    assert_eq!(
        unwrap_shim(Path::new(ps1), &read),
        PathBuf::from(r"C:\Users\x\AppData\Roaming\npm\node_modules/@openai/codex/bin/codex.js")
    );
    assert_eq!(classify_shimmed(Path::new(ps1), &read), Method::Npm);

    // scoop shim .cmd pointing at the native claude.exe: native, not npm and not unknown.
    let scoop = r"C:\Users\x\scoop\shims\claude.cmd";
    let read = file(scoop, r#"@"C:\Users\x\.local\bin\claude.exe"   %*"#);
    assert_eq!(
        unwrap_shim(Path::new(scoop), &read),
        PathBuf::from(r"C:\Users\x\.local\bin\claude.exe")
    );
    assert_eq!(classify_shimmed(Path::new(scoop), &read), Method::Native);

    // scoop .shim file: `path = ...` into a winget package folder.
    let shim = r"C:\Users\x\scoop\shims\codex.shim";
    let read = file(
        shim,
        r#"path = C:\Users\x\AppData\Local\Microsoft\WinGet\Packages\OpenAI.Codex_Microsoft.Winget.Source_8wekyb3d8bbwe\codex.exe
args ="#,
    );
    assert_eq!(classify_shimmed(Path::new(shim), &read), Method::Winget);

    // A winget-style .cmd wrapper to the package exe.
    let wg = r"C:\Users\x\AppData\Local\Microsoft\WinGet\Links\gh.cmd";
    let read = file(
        wg,
        r#"@"C:\Users\x\AppData\Local\Microsoft\WinGet\Packages\GitHub.cli_Microsoft.Winget.Source_8wekyb3d8bbwe\gh.exe" %*"#,
    );
    assert_eq!(classify_shimmed(Path::new(wg), &read), Method::Winget);

    // Not a shim: untouched, no read. A shim that cannot be read or parsed stays as it was.
    let exe = r"C:\Users\x\.local\bin\claude.exe";
    let boom = |_: &Path| -> Option<String> { panic!("must not read a non-shim") };
    assert_eq!(unwrap_shim(Path::new(exe), &boom), PathBuf::from(exe));
    let none = |_: &Path| None;
    assert_eq!(classify_shimmed(Path::new(npm), &none), Method::Npm);
    let junk = file(npm, "@echo hello\r\n");
    assert_eq!(unwrap_shim(Path::new(npm), &junk), PathBuf::from(npm));
    let unknown = r"C:\tools\mystery.cmd";
    assert_eq!(classify_shimmed(Path::new(unknown), &none), Method::Unknown);
}

#[test]
fn shim_target_ignores_local_node_and_other_shims() {
    // The only absolute path is another launcher: not a target.
    assert_eq!(shim_target(r"C:\a\b.cmd", r#"@"C:\a\other.cmd" %*"#), None);
    // The local node.exe line comes first in every npm shim and must not win.
    assert_eq!(
        shim_target(r"C:\a\npm\x.cmd", NPM_CMD).as_deref(),
        Some(r"C:\a\npm\node_modules\@anthropic-ai\claude-code\cli.js")
    );
}

#[test]
fn brew_plans_upgrade_and_are_not_pinnable() {
    let mk = |tool: &str, path: &str, method: Method| CliInstall {
        tool: tool.into(),
        path: path.into(),
        real_path: path.into(),
        version: Some("1.0.0".into()),
        method,
        shadowed_by: None,
        pinned: None,
    };
    let gh = mk("gh", "/opt/homebrew/Cellar/gh/2.81.0/bin/gh", Method::Brew);
    let p = plan(&gh, "2.82.0", vec![]);
    assert_eq!(p.argv, ["brew", "upgrade", "gh"]);
    assert!(!p.pinnable && !p.keep_previous);
    assert!(
        !method_pinnable(Method::Brew)
            && [Method::Npm, Method::Native, Method::Winget, Method::Pnpm]
                .into_iter()
                .all(method_pinnable)
    );
    let cask = mk(
        "claude",
        "/opt/homebrew/Caskroom/claude-code/2.1.1/claude",
        Method::Brew,
    );
    let p = plan(&cask, "2.2.0", vec![]);
    assert_eq!(p.argv, ["brew", "upgrade", "--cask", "claude-code"]);
    assert!(!p.pinnable);
    assert!(serde_json::to_value(&p).unwrap()["pinnable"] == false);
    // Negative control: an npm plan is pinnable, and old plans without the field read as pinnable.
    let n = plan(&mk("codex", "/u/bin/codex", Method::Npm), "0.2.0", vec![]);
    assert!(n.pinnable);
    let mut j = serde_json::to_value(&n).unwrap();
    j.as_object_mut().unwrap().remove("pinnable");
    assert!(serde_json::from_value::<UpdatePlan>(j).unwrap().pinnable);
}

/// Every Claude session passes `--include-partial-messages` (seq-providers' claude driver), which Claude Code has had
/// since 1.0.109; an older one refuses it and exits at once. Claude's minimum never falls below that, so no supported
/// Claude needs a session started again without the flag.
#[test]
fn claudes_minimum_has_the_partial_messages_flag() {
    use std::cmp::Ordering::Less;
    const PARTIALS_SINCE: &str = "1.0.109";
    assert_eq!(cmp_versions("1.0.108", PARTIALS_SINCE), Less, "the control");
    assert_ne!(
        cmp_versions(min_version("claude").unwrap(), PARTIALS_SINCE),
        Less
    );
}

/// cli-versions-1: one minimum table; the update command is each CLI's own; a CLI without a minimum is ok once it
/// reports a version.
#[test]
fn min_versions_table_and_update_hints() {
    assert_eq!(
        MIN_VERSIONS,
        &[
            ("claude", "2.1.0"),
            ("codex", "0.60.0"),
            ("gemini", "0.9.0"),
            ("opencode", "0.15.14"),
            ("cursor", "2026.09.15"),
            ("cursor-agent", "2026.09.15"),
            ("fx", "0.0.13"),
            ("pi", "0.84.3")
        ]
    );
    let codex = version_status("codex", Some("0.59.9"));
    assert_eq!(
        (codex.status, codex.update_hint.as_deref()),
        (
            VersionStatus::BelowMinimum,
            Some("npm i -g @openai/codex@latest")
        )
    );
    assert_eq!(
        below_minimum_line("gemini", Some("0.8.1")).as_deref(),
        Some("Gemini CLI 0.8.1 is below the supported 0.9.0; update with `npm i -g @google/gemini-cli@latest`")
    );
    assert_eq!(
        version_status("codex", Some("0.60.0")).status,
        VersionStatus::Ok
    );
    // ACP sessions manage models only since v0.15.14 (`acp` itself since v0.15.10), so older OpenCode is
    // floored and told how to update.
    let other = version_status("opencode", Some("0.1.0"));
    assert_eq!(
        (other.status, other.min_version, other.update_hint),
        (
            VersionStatus::BelowMinimum,
            Some("0.15.14".into()),
            Some("opencode upgrade".into())
        )
    );
    assert_eq!(
        version_status("opencode", Some("0.15.14")).status,
        VersionStatus::Ok
    );
    // Every agent CLI names its own update command on the version row.
    // Cursor by its registry id too (the Agents page asks by id), and fx's own upgrade.
    for (tool, hint) in [
        ("grok", "grok update"),
        ("cursor-agent", "agent update"),
        ("cursor", "agent update"),
        ("fx", "fx upgrade"),
        ("pi", "pi update --self"),
    ] {
        assert_eq!(update_hint(tool), Some(hint), "{tool}");
    }
    let wire = serde_json::to_value(version_status("claude", Some("2.0.3"))).unwrap();
    assert_eq!(wire["status"], "below_minimum");
    assert_eq!(wire["min_version"], "2.1.0");
}

/// gh 2.95's multi-account status: two signed-in accounts (one active), a failed one, and a GH_ENTERPRISE_TOKEN
/// override on another host; grouped as T3 Code groups them. Token lines never become an account.
#[test]
fn gh_accounts_parse_and_group_per_host() {
    let text = "github.com\n  \u{2713} Logged in to github.com account naidx0 (keyring)\n  - Active account: false\n  - Token: gho_****\n  \u{2713} Logged in to github.com account work-max (keyring)\n  - Active account: true\n  X Failed to log in to github.com account old-max (keyring)\n  - Active account: false\n  - The token in keyring is invalid.\n\nghe.example.com\n  \u{2713} Logged in to ghe.example.com account bot (GH_ENTERPRISE_TOKEN)\n  - Active account: true\n";
    let got = parse_gh_accounts(text);
    assert_eq!(got.len(), 4);
    assert!(got[1].active && !got[0].active && !got[2].authenticated);
    assert_eq!(got[3].env_var.as_deref(), Some("GH_ENTERPRISE_TOKEN"));
    assert_eq!(got[0].env_var, None, "keyring is not a variable");
    let hosts = group_gh_accounts(&got);
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].active.as_deref(), Some("work-max"));
    assert_eq!(hosts[0].selectable, ["naidx0", "work-max"]);
    assert_eq!(hosts[0].broken, ["old-max"]);
    assert_eq!(hosts[0].stale_active, None);
    assert_eq!(
        hosts[1].active, None,
        "a variable's account is not a stored one"
    );
    assert_eq!(hosts[1].env_var.as_deref(), Some("GH_ENTERPRISE_TOKEN"));
    // gh's active login failed: no account reads as active, the failed one is the stale one.
    let stale = parse_gh_accounts("github.com\n  \u{2713} Logged in to github.com account naidx0 (keyring)\n  - Active account: false\n  X Failed to log in to github.com account old-max (keyring)\n  - Active account: true\n");
    let h = &group_gh_accounts(&stale)[0];
    assert_eq!(h.active, None, "never guess another login as active");
    assert_eq!(h.stale_active.as_deref(), Some("old-max"));
    assert_eq!(h.selectable, ["naidx0"]);
    assert!(group_gh_accounts(&parse_gh_accounts(
        "You are not logged into any GitHub hosts."
    ))
    .is_empty());
}
