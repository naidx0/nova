//! Owner decision D3: winget rolls back with `install --version --force`, and `.cmd` / `.bat` shims resolve through
//! PATHEXT. Pure command construction with fakes (no winget, no real PATH): runs on every platform.
use seq_clis::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn install(tool: &str, path: &str, method: Method) -> CliInstall {
    let p = PathBuf::from(path);
    CliInstall {
        tool: tool.into(),
        method,
        path: p.clone(),
        real_path: p,
        version: Some("0.72.0".into()),
        shadowed_by: None,
        pinned: None,
    }
}

#[test]
fn winget_rollback_is_install_at_the_older_version_with_force() {
    let wg = install(
        "codex",
        r"C:\Users\devuser\AppData\Local\Microsoft\WinGet\Links\codex.exe",
        Method::Winget,
    );
    let back = rollback_plan(&wg, "0.71.0", vec![("CODEX_HOME".into(), "x".into())]);
    assert_eq!(
        back.argv,
        [
            "winget",
            "install",
            "--id",
            "OpenAI.Codex",
            "--exact",
            "--version",
            "0.71.0",
            "--force",
            "--silent"
        ]
    );
    assert_eq!(back.env, vec![("CODEX_HOME".to_string(), "x".to_string())]);
    // The forward update is unchanged: winget upgrade to the newer version.
    assert_eq!(plan(&wg, "0.73.0", vec![]).argv[1], "upgrade");
}

#[test]
fn other_methods_roll_back_with_their_own_update_command() {
    let npm = install(
        "codex",
        "/usr/lib/node_modules/@openai/codex/bin/codex.js",
        Method::Npm,
    );
    assert_eq!(
        rollback_plan(&npm, "0.71.0", vec![]).argv,
        plan(&npm, "0.71.0", vec![]).argv
    );
}

#[test]
fn pathext_keeps_its_order_and_only_programs() {
    assert_eq!(pathext_exts(None), ["com", "exe", "bat", "cmd"]);
    assert_eq!(pathext_exts(Some("")), ["com", "exe", "bat", "cmd"]);
    assert_eq!(
        pathext_exts(Some(".CMD;.EXE;.PS1;.JS;.cmd;.BAT")),
        ["cmd", "exe", "bat"]
    );
    assert_eq!(pathext_exts(Some(".PS1;.VBS")), ["exe", "cmd", "bat"]);
}

fn path_of(dirs: &[&str]) -> String {
    std::env::join_paths(dirs.iter().map(PathBuf::from))
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[test]
fn a_cmd_shim_resolves_through_pathext() {
    let npm = "npmdir";
    let other = "otherdir";
    let files: HashSet<PathBuf> = [
        Path::new(npm).join("codex.cmd"),
        Path::new(npm).join("codex.ps1"),
        Path::new(other).join("tool.bat"),
        Path::new(other).join("both.exe"),
        Path::new(other).join("both.cmd"),
    ]
    .into_iter()
    .collect();
    let exists = |p: &Path| files.contains(p);
    let path = path_of(&[npm, other]);
    let pe = Some(".COM;.EXE;.BAT;.CMD");
    assert_eq!(
        resolve_windows_program_ext("codex", &path, pe, &exists),
        Some(Path::new(npm).join("codex.cmd"))
    );
    assert_eq!(
        resolve_windows_program_ext("tool", &path, pe, &exists),
        Some(Path::new(other).join("tool.bat"))
    );
    // PATHEXT order decides between two shims in one folder.
    assert_eq!(
        resolve_windows_program_ext("both", &path, Some(".CMD;.EXE"), &exists),
        Some(Path::new(other).join("both.cmd"))
    );
    assert_eq!(
        resolve_windows_program_ext("both", &path, pe, &exists),
        Some(Path::new(other).join("both.exe"))
    );
    // A .ps1 is never picked, even when PATHEXT names it; a name with an extension is left alone.
    assert_eq!(
        resolve_windows_program_ext("codex", &path_of(&[other]), Some(".PS1"), &exists),
        None
    );
    assert_eq!(
        resolve_windows_program_ext("codex.cmd", &path, pe, &exists),
        None
    );
}
