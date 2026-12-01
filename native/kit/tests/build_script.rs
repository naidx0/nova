//! #794: the kit's build script never keeps a checkout's path. The build output is shared between
//! checkouts, so a path baked into the script or into what it writes outlives the checkout it came
//! from: once that folder is removed, every later build embedded no icons at all.

const SCRIPT: &str = include_str!("../build.rs");
const WRITTEN: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded.rs"));
const HERE: &str = env!("CARGO_MANIFEST_DIR");

/// What this build wrote names every file from the manifest folder of the crate being compiled,
/// never by an absolute path, and it did embed the icons.
#[test]
fn the_embedded_list_holds_no_checkout_path() {
    let files: Vec<&str> = WRITTEN.lines().filter(|l| l.contains("include_bytes!")).collect();
    assert_eq!(files.len(), nova_kit::assets::all().count(), "one embedded file for each listed path");
    assert!(files.len() > 100, "the icons are embedded: {} files", files.len());
    for l in &files {
        assert!(l.contains("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/"), "read from this crate's own folder: {l}");
    }
    assert!(!WRITTEN.contains(HERE), "no absolute path is written out");
}

/// The script reads its folder when it runs. `env!` would freeze the folder of whichever checkout
/// compiled the script, and cargo reuses that compiled script for every other checkout.
#[test]
fn the_script_reads_its_folder_when_it_runs() {
    assert!(!SCRIPT.contains("env!(\"CARGO_MANIFEST_DIR\")"), "no folder frozen into the compiled script");
    assert!(SCRIPT.contains("std::env::var(\"CARGO_MANIFEST_DIR\")"), "the folder comes from cargo at run time");
}

/// Every folder cargo is told to watch is named from the package root, so the watch list fits
/// whichever checkout builds next.
#[test]
fn the_watched_folders_are_named_from_the_package_root() {
    let watch = "cargo:rerun-if-changed=";
    let lines: Vec<&str> = SCRIPT.lines().filter(|l| l.contains(watch)).collect();
    assert_eq!(lines.len(), 1, "one place tells cargo what to watch: {lines:?}");
    assert!(lines[0].contains("cargo:rerun-if-changed={}\", watch.display()"), "it names the folder from FOLDERS (or its parent): {}", lines[0]);
    let rels: Vec<&str> = SCRIPT.lines().filter_map(|l| l.trim().strip_prefix("(\"")).filter_map(|l| l.split('"').nth(2)).collect();
    assert_eq!(rels.len(), 4, "the lane's icons and marks, the kit's icons and marks: {rels:?}");
    for r in rels {
        assert!(r.starts_with("../../assets/") || r.starts_with("assets/"), "{r} is relative to the kit");
    }
}

/// Every path the script told cargo to watch exists. A missing one makes cargo rerun the script on every build, and the
/// rewritten list recompiled the kit and every crate above it on each gate with no change (Nov 24 2026, `assets/marks`).
/// Read from cargo's own record of this build's script output, beside OUT_DIR: `output` up to cargo 1.99, `run/stdout`
/// from cargo 1.100 (the new build-dir layout, `build/<pkg>/<hash>/run/stdout`).
#[test]
fn every_watched_path_exists_so_a_no_change_build_reuses_the_kit() {
    let dir = std::path::Path::new(env!("OUT_DIR")).parent().unwrap();
    let records = [dir.join("output"), dir.join("run").join("stdout")];
    let output = records.iter().find(|p| p.exists()).unwrap_or_else(|| panic!("no script output record in {}: {records:?}", dir.display()));
    let text = std::fs::read_to_string(output).unwrap_or_else(|e| panic!("{}: {e}", output.display()));
    let watched: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("cargo:rerun-if-changed=")).collect();
    assert_eq!(watched.len(), 4, "one watch per folder in FOLDERS: {watched:?}");
    for w in watched {
        assert!(std::path::Path::new(HERE).join(w).exists(), "cargo watches {w}, which does not exist: the script reruns on every build");
    }
}
