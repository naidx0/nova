//! On Windows targets, sequence.exe carries the app icon and its version info as a Windows resource
//! (build/windows_resource.rs). Every other target: nothing. Every target: the commit it was built from (build/commit.rs).

#[path = "build/windows_resource.rs"]
#[allow(dead_code)] // DIR, ICON and SIZES serve the Windows host path and the test
mod windows_resource;
#[path = "build/commit.rs"]
mod commit;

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

/// `sequence --version` names the commit it was built from: build/commit.rs says how.
fn build_commit() {
    println!("cargo:rerun-if-changed=build/commit.rs");
    let named = std::env::var_os("NOVA_BUILD_COMMIT").is_some_and(|c| !c.is_empty());
    for line in commit::directives(named, commit::git) {
        println!("{line}");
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
