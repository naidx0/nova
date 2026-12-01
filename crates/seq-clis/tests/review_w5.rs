//! Review wave 5 (Rust): failing tests that lock findings in `clis resolve` (304d221..ux-w4).
use seq_clis::*;
use std::path::PathBuf;

fn inst(path: &str, method: Method, version: &str, shadowed_by: Option<&str>) -> CliInstall {
    CliInstall {
        tool: "claude".into(),
        path: PathBuf::from(path),
        real_path: PathBuf::from(path),
        version: Some(version.into()),
        method,
        shadowed_by: shadowed_by.map(PathBuf::from),
        pinned: None,
    }
}

#[test]
fn two_installs_from_one_package_manager_are_not_a_one_button_fix() {
    // Two npm global prefixes (an fnm/nvm node first on PATH, the old %APPDATA%\npm behind it). The plan keeps the
    // active one and removes the other with `npm uninstall -g @anthropic-ai/claude-code`, but that command names no
    // prefix: npm uninstalls from its own configured global prefix, which is the kept copy whenever the npm that runs
    // belongs to the active node. The argv cannot tell the two copies apart, so the plan must not be `safe` (or the
    // argv must carry the copy's prefix, `--prefix <dir>`).
    let active = r"C:\Users\devuser\AppData\Roaming\fnm\node-versions\v22\installation\claude.cmd";
    let behind = r"C:\Users\devuser\AppData\Roaming\npm\claude.cmd";
    let v = [
        inst(active, Method::Npm, "2.1.308", None),
        inst(behind, Method::Npm, "2.1.200", Some(active)),
    ];
    let p = resolve_plan(&v, "claude", Some("2.1.308"), "windows").unwrap();
    assert_eq!(p.keep.path, PathBuf::from(active));
    assert_eq!(p.remove[0].path, PathBuf::from(behind));
    let names_prefix = p.remove[0]
        .argv
        .iter()
        .any(|a| a.contains(r"AppData\Roaming\npm"));
    assert!(
        !p.safe || names_prefix,
        "safe plan removes a copy by package name only: {:?}",
        p.remove[0].argv
    );
}

#[cfg(windows)]
#[test]
fn resolving_two_npm_copies_never_deletes_the_one_it_keeps() {
    // End to end with the fake npm.cmd: npm's global prefix is the active copy's (FAKE_PREFIX = a), as it is for the
    // npm that ships with the node first on PATH.
    let bins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
    let d = std::env::temp_dir().join(format!("seqc review5 {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let write = |p: &std::path::Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text.replace('\n', "\r\n")).unwrap();
    };
    let npm_global = |prefix: &std::path::Path, version: &str| {
        let pkg = prefix.join(r"node_modules\@anthropic-ai\claude-code");
        write(&pkg.join("VERSION"), &format!("{version} (Claude Code)\n"));
        write(&pkg.join("cli.js"), "// fake\n");
        write(&prefix.join("claude.cmd"), "@ECHO off\nIF \"%~1\"==\"--version\" (\n  TYPE \"%~dp0node_modules\\@anthropic-ai\\claude-code\\VERSION\"\n  EXIT /b 0\n)\n\"%~dp0node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*\n");
    };
    let (a, b) = (d.join("a"), d.join("b"));
    npm_global(&a, "2.1.308");
    npm_global(&b, "2.1.200");
    let path = std::env::join_paths([a.as_path(), b.as_path(), bins.as_path()])
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let env = vec![
        ("PATH".to_string(), path.clone()),
        ("FAKE_PREFIX".to_string(), a.to_string_lossy().into_owned()),
    ];
    let installs = scan_path(&path, &["claude"]);
    assert_eq!(
        installs.iter().map(|i| i.method).collect::<Vec<_>>(),
        vec![Method::Npm, Method::Npm],
        "the conflict is real"
    );
    let plan = resolve_plan(&installs, "claude", Some("2.1.308"), "windows").unwrap();
    assert!(plan.keep.path.starts_with(&a));
    let o = Clis::memory().unwrap().resolve_with_progress(
        &installs,
        &plan,
        &Idle,
        &env,
        &UpdateOptions {
            wait: std::time::Duration::from_secs(5),
            poll: std::time::Duration::from_millis(5),
        },
        &mut |_| {},
    );
    let kept_left = a.join("claude.cmd").is_file();
    let _ = std::fs::remove_dir_all(&d);
    assert!(
        kept_left,
        "the kept install was uninstalled; outcome {o:?}; plan {plan:?}"
    );
}
