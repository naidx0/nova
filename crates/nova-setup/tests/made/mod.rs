//! A program as people get it: one file, and on a Mac a folder that the system takes for one.

#![allow(dead_code, clippy::unwrap_used)]

use nova_setup::PROGRAM;
use rune_update::delta::{DiffOptions, create_patch};
use sha2::{Digest, Sha256};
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

/// Bytes that no packing makes smaller, the same for the same `n`.
pub fn noise(long: usize, n: u64) -> Vec<u8> {
    let mut it = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let next = || {
        it ^= it << 13;
        it ^= it >> 7;
        it ^= it << 17;
        it.to_le_bytes()
    };
    std::iter::repeat_with(next).flatten().take(long).collect()
}

/// A folder as `versions` has them, with this program in it.
pub fn folder(at: &Path, bytes: &[u8]) -> PathBuf {
    let _ = fs::remove_dir_all(at);
    fs::create_dir_all(at).unwrap();
    fs::rename(program(at, "it", bytes), at.join(PROGRAM)).unwrap();
    at.into()
}

/// The small file from one folder to another. From an empty one it is all of it, packed.
pub fn small(from: &Path, to: &Path, file: &Path) -> Vec<u8> {
    create_patch(from, to, file, &DiffOptions::default()).unwrap();
    let bytes = fs::read(file).unwrap();
    fs::remove_file(file).unwrap();
    bytes
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The sum of a finished program: of its bytes, and on a Mac of a line for each thing in the folder.
pub fn whole(program: &Path) -> String {
    if program.is_file() {
        return hex(&Sha256::digest(fs::read(program).unwrap()));
    }
    fn walk(at: &Path, name: &str, all: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(at).unwrap().map(Result::unwrap) {
            let name = format!("{name}{}", entry.file_name().to_str().unwrap());
            let path = entry.path();
            if path.is_dir() {
                all.push((name.clone(), "d -".into()));
                walk(&path, &format!("{name}/"), all);
            } else {
                #[cfg(unix)]
                let runs =
                    std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions()) & 0o111 != 0;
                #[cfg(not(unix))]
                let runs = false;
                let sum = hex(&Sha256::digest(fs::read(&path).unwrap()));
                all.push((name, format!("{} {sum}", if runs { "x" } else { "f" })));
            }
        }
    }
    let mut all = vec![];
    walk(program, "", &mut all);
    all.sort();
    let lines: String = all.iter().map(|(name, what)| format!("{what} {name}\n")).collect();
    hex(&Sha256::digest(lines))
}
