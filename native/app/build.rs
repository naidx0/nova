//! On Windows targets, sequence.exe carries the app icon and its version info as a Windows resource
//! (build/windows_resource.rs). Every other target: nothing.

#[path = "build/windows_resource.rs"]
#[allow(dead_code)] // DIR, ICON and SIZES serve the Windows host path and the test
mod windows_resource;

fn main() {
    println!("cargo:rerun-if-changed=build/windows_resource.rs");
    build_commit();
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    if let Some(rc) = windows_resource::rc(&target_os, &version) {
        embed(&rc);
    }
    main_stack(&target_os);
}

/// The main thread's stack on Windows: 8 MiB, as macOS and Linux give theirs. The linker's default there is 1 MiB, and
/// the UI runs on that thread: one deep turn (linking a computer from Settings) overflowed it and the app closed.
fn main_stack(target_os: &str) {
    const BYTES: u32 = 8 << 20;
    if target_os != "windows" {
        return;
    }
    let arg = match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => format!("/STACK:{BYTES}"),
        _ => format!("-Wl,--stack,{BYTES}"),
    };
    println!("cargo:rustc-link-arg-bin=sequence={arg}");
}

/// `sequence --version` names the commit it was built from: `NOVA_BUILD_COMMIT` when a release script sets it, else
/// this checkout's HEAD (a plain `cargo build`, as on the Windows PC, said "commit unknown"). The script reruns when HEAD
/// moves.
fn build_commit() {
    println!("cargo:rerun-if-env-changed=NOVA_BUILD_COMMIT");
    if std::env::var_os("NOVA_BUILD_COMMIT").is_some_and(|c| !c.is_empty()) {
        return;
    }
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !s.is_empty()).then_some(s)
    };
    let Some(head) = git(&["rev-parse", "--short=12", "HEAD"]) else { return };
    println!("cargo:rustc-env=NOVA_BUILD_COMMIT={head}");
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "packed-refs"].into_iter().map(String::from).chain(branch) {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", &name]).filter(|p| std::path::Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
}

#[cfg(windows)]
fn embed(rc: &str) {
    use std::path::PathBuf;
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join(windows_resource::DIR);
    println!("cargo:rerun-if-changed={}", dir.join(windows_resource::ICON).display());
    let script = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("sequence.rc");
    std::fs::write(&script, rc).unwrap();
    // Only the app binary: the test binaries need no icon.
    embed_resource::compile_for(&script, ["sequence"], embed_resource::ParamsIncludeDirs([&dir])).manifest_required().unwrap();
}

/// embed-resource is a build dependency on Windows hosts only, so a cross build from another host (RUN.md's
/// windows-gnu check) compiles without the resource.
#[cfg(not(windows))]
fn embed(_rc: &str) {
    println!("cargo:warning=sequence.exe built without its icon: the Windows resource compiles on a Windows host");
}
