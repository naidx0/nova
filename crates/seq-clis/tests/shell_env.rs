//! The Windows PATH the app scans: cmd's view of PATH (special characters intact) plus the
//! profile folders the installers use. One test, because it edits this process's environment.
#![cfg(windows)]
use seq_clis::*;
use std::path::Path;

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text.replace('\n', "\r\n")).unwrap();
}

#[test]
fn path_var_keeps_special_characters_and_adds_the_profile_install_folders() {
    let root = std::env::temp_dir().join(format!("seqc shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let profile = root.join("Max Smith");
    // Installed after the app started, so not on its PATH: native claude and an npm prefix.
    write(
        &profile.join(r".local\bin\claude.cmd"),
        "@echo off\necho 2.1.296 (Claude Code)\n",
    );
    write(
        &profile.join(r"AppData\Roaming\npm\codex.cmd"),
        "@echo off\necho codex-cli 0.163.0\n",
    );
    // A folder that exists only in a name with cmd metacharacters.
    let odd = root.join("R&D (x86)").join("bin");
    std::fs::create_dir_all(&odd).unwrap();

    let sep_path = format!("{};C:\\Windows\\System32", odd.display());
    std::env::set_var("PATH", &sep_path);
    std::env::set_var("USERPROFILE", &profile);
    std::env::remove_var("APPDATA");
    std::env::remove_var("LOCALAPPDATA");

    let got = Shell::default().path_var().unwrap();
    let dirs: Vec<_> = std::env::split_paths(&got).collect();
    assert_eq!(dirs[0], odd, "the `&` entry survives cmd: {got}");
    assert!(dirs.contains(&profile.join(r".local\bin")), "{got}");
    assert!(
        dirs.contains(&profile.join(r"AppData\Roaming\npm")),
        "APPDATA is rebuilt from USERPROFILE: {got}"
    );
    // Negative control: folders that do not exist are not added.
    assert!(!dirs.contains(&profile.join(r".bun\bin")), "{got}");

    let found = scan_path(&got, &["claude", "codex"]);
    let ver = |t: &str| {
        found
            .iter()
            .find(|i| i.tool == t)
            .and_then(|i| i.version.clone())
    };
    assert_eq!(ver("claude").as_deref(), Some("2.1.296"));
    assert_eq!(ver("codex").as_deref(), Some("0.163.0"));
    let _ = std::fs::remove_dir_all(&root);
}
