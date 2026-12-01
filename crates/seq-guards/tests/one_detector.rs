//! One detector (Provider doctor, slice 1): every place the app looks for an agent CLI goes through `seq_clis`
//! (`seq_clis::detect`, `seq_clis::app_path`: the login shell's PATH plus the install folders a Finder-launched app
//! lacks). A bare lookup on the process PATH a GUI launcher handed down misses Homebrew, npm and ~/.local/bin.
//! Scanned in the crates' and the native app's sources; `seq-clis` itself and `core/src/detect.rs` (the lookup `seq_clis` calls) are the
//! detector.
use std::path::{Path, PathBuf};

/// What a lookup on the raw process PATH is spelled as. Split so this file does not match itself.
const RAW: [&str; 2] = [
    concat!("detect::", "detect()"),
    concat!("path_with_user_dirs(&std::env::var(", "\"PATH\")"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scan(dir: &Path, hits: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !["tests", "target", "vendor", "seq-clis", "seq-guards"].contains(&name.as_str()) {
                scan(&p, hits);
            }
        } else if name.ends_with(".rs") && !p.ends_with("core/src/detect.rs") {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            // A file's own `#[cfg(test)]` module is a test, not a place the app looks.
            let code = text.split("#[cfg(test)]").next().unwrap_or("");
            let flat: String = code.split_whitespace().collect::<Vec<_>>().join("");
            for r in RAW {
                if flat.contains(&r.split_whitespace().collect::<String>()) {
                    hits.push(format!(
                        "{}: {r}",
                        p.strip_prefix(root()).unwrap_or(&p).display()
                    ));
                }
            }
        }
    }
}

#[test]
fn every_detection_goes_through_seq_clis() {
    let mut hits = vec![];
    scan(&root().join("crates"), &mut hits);
    scan(&root().join("native"), &mut hits);
    // The lookup on the raw process PATH is gone from core, so an import of it cannot come back either.
    let core = std::fs::read_to_string(root().join("crates/core/src/detect.rs")).unwrap();
    let flat: String = core.split_whitespace().collect();
    if flat.contains(concat!("pubfn", "detect()")) {
        hits.push("crates/core/src/detect.rs: a PATH-only detect() is back".into());
    }
    assert!(
        hits.is_empty(),
        "a CLI looked up on the raw process PATH, not seq_clis::detect / seq_clis::app_path: {hits:#?}"
    );
}
