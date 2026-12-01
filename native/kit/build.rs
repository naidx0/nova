//! Embeds every SVG the icon lane ships (repo `assets/icons`, `assets/marks`) and the kit's stand-ins
//! (`kit/assets`), so a new icon from the lane needs no code change. Writes `$OUT_DIR/embedded.rs`.
//!
//! #794: nothing here keeps a checkout's path. The build output is shared between checkouts and cargo
//! reuses this compiled script for all of them, so the kit's folder is read when the script runs and
//! every path it writes or reports is relative to that folder (tests/build_script.rs).

use std::fmt::Write as _;
use std::path::Path;

/// (asset prefix, folder relative to the kit) for the lane's files, then the kit's stand-ins.
const FOLDERS: [(&str, &str); 4] = [
    ("icons", "../../assets/icons"),
    ("marks", "../../assets/marks"),
    ("icons", "assets/icons"),
    ("marks", "assets/marks"),
];

fn svgs(kit: &Path, prefix: &str, rel: &str, out: &mut Vec<(String, String)>) {
    // A watched path that does not exist reruns this script on every build, and the rewritten list recompiles the kit
    // and every crate above it (Nov 24 2026: `assets/marks` is absent, so each gate rebuilt nova-kit and nova-shell
    // with no change). A missing folder is watched through its parent, which changes when the folder is made.
    let watch = if kit.join(rel).exists() { Path::new(rel) } else { Path::new(rel).parent().unwrap_or(Path::new(".")) };
    println!("cargo:rerun-if-changed={}", watch.display());
    let Ok(rd) = std::fs::read_dir(kit.join(rel)) else { return };
    let mut files: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "svg")).collect();
    files.sort();
    for p in files {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        out.push((format!("{prefix}/{name}"), format!("/{rel}/{name}")));
    }
}

fn main() {
    let kit = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let kit = Path::new(&kit);
    let (mut lane, mut stand) = (Vec::new(), Vec::new());
    for (i, (prefix, rel)) in FOLDERS.iter().enumerate() {
        svgs(kit, prefix, rel, if i < 2 { &mut lane } else { &mut stand });
    }
    assert!(!lane.is_empty(), "no icons under {}/../../assets: the kit would embed none", kit.display());
    // The lane's file wins over a stand-in of the same name.
    stand.retain(|(k, _)| !lane.iter().any(|(l, _)| l == k));
    let mut s = String::new();
    let list = |v: &[(String, String)]| v.iter().map(|(k, _)| format!("{k:?}")).collect::<Vec<_>>().join(", ");
    writeln!(s, "/// Every embedded lane asset path, for tests and the 001 icon grid.").unwrap();
    writeln!(s, "pub const PATHS: &[&str] = &[{}];", list(&lane)).unwrap();
    writeln!(s, "/// Stand-ins in `kit/assets` for glyphs the lane has not drawn.").unwrap();
    writeln!(s, "pub const KIT_PATHS: &[&str] = &[{}];", list(&stand)).unwrap();
    writeln!(s, "fn embedded(path: &str) -> Option<&'static [u8]> {{\n    match path {{").unwrap();
    for (k, p) in lane.iter().chain(stand.iter()) {
        writeln!(s, "        {k:?} => Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {p:?}))),").unwrap();
    }
    writeln!(s, "        _ => None,\n    }}\n}}").unwrap();
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("embedded.rs");
    // Unchanged content keeps its mtime, so a rerun that finds the same files recompiles nothing.
    if std::fs::read_to_string(&out).ok().as_deref() != Some(s.as_str()) {
        std::fs::write(out, s).unwrap();
    }
}
