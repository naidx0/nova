//! A program as people get it: one file, and on a Mac a folder that the system takes for one.

#![allow(dead_code, clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MAC: bool = cfg!(target_os = "macos");

/// The file that runs, of a program.
pub fn inside(program: &Path) -> PathBuf {
    if MAC { program.join("Contents/MacOS/Nova") } else { program.into() }
}

pub fn program(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let program = folder.join(format!("{name}.{}", if MAC { "app" } else { "exe" }));
    let file = inside(&program);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, bytes).unwrap();
    if MAC {
        fs::write(
            program.join("Contents/Info.plist"),
            "<key>CFBundleIdentifier</key><string>app.trysequence.nova</string>",
        )
        .unwrap();
    }
    #[cfg(unix)]
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    program
}

/// What a server gives for it. Not made smaller, so that it is as long as the test wants.
pub fn served(folder: &Path, bytes: &[u8]) -> Vec<u8> {
    if !MAC {
        return bytes.into();
    }
    let (it, zip) = (program(folder, "Nova", bytes), folder.join("Nova.zip"));
    let pack = ["-ck", "--keepParent", "--zlibCompressionLevel", "0"];
    assert!(Command::new("/usr/bin/ditto").args(pack).arg(&it).arg(&zip).status().unwrap().success());
    fs::remove_dir_all(it).unwrap();
    fs::read(zip).unwrap()
}
