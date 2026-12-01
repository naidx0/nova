//! Relay certificate verification can be skipped only in a test build: the option and its no-verify code exist under
//! seq-peer's `insecure-relay-tls` feature, and no manifest turns that feature on outside its dev-dependencies.

use std::path::{Path, PathBuf};

const FEATURE: &str = "insecure-relay-tls";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if p.is_dir() {
            if !matches!(name.as_ref(), "target" | "node_modules" | "vendor")
                && !name.starts_with('.')
            {
                manifests(&p, out);
            }
        } else if name == "Cargo.toml" {
            out.push(p);
        }
    }
}

/// Lines outside a `dev-dependencies` table that name the feature (seq-peer's own `[features]` defines it).
fn enabled_outside_dev(text: &str, defines: bool) -> Vec<String> {
    let mut table = String::new();
    let mut found = vec![];
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            table = t.to_string();
            continue;
        }
        if !t.contains(FEATURE) || t.starts_with('#') || table.contains("dev-dependencies") {
            continue;
        }
        if defines && table == "[features]" && t.starts_with(FEATURE) {
            continue;
        }
        found.push(format!("{table} {t}"));
    }
    found
}

#[test]
fn no_shipped_build_turns_on_insecure_relay_tls() {
    let mut all = vec![];
    manifests(&root().join("crates"), &mut all);
    manifests(&root().join("native"), &mut all);
    assert!(all.len() > 10, "the scan found {} manifests", all.len());
    let mut bad = vec![];
    for m in &all {
        let text = std::fs::read_to_string(m).unwrap();
        let defines = m.ends_with("crates/seq-peer/Cargo.toml");
        for l in enabled_outside_dev(&text, defines) {
            bad.push(format!("{}: {l}", m.display()));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_manifest_scan_finds_a_planted_feature() {
    let planted = "[dependencies]\nseq-peer = { path = \"../seq-peer\", features = [\"insecure-relay-tls\"] }\n";
    assert_eq!(enabled_outside_dev(planted, false).len(), 1);
    let planted = "[features]\nlab = [\"seq-peer/insecure-relay-tls\"]\n";
    assert_eq!(enabled_outside_dev(planted, false).len(), 1);
    let dev = "[dev-dependencies]\nseq-peer = { path = \"../seq-peer\", features = [\"insecure-relay-tls\"] }\n";
    assert!(enabled_outside_dev(dev, false).is_empty());
}

#[test]
fn the_skip_verify_option_and_its_verifier_are_feature_gated() {
    let src = std::fs::read_to_string(root().join("crates/seq-peer/src/iroh.rs")).unwrap();
    let lines: Vec<&str> = src.lines().map(str::trim).collect();
    let gate = format!("#[cfg(feature = \"{FEATURE}\")]");
    let mut checked = 0;
    for (i, l) in lines.iter().enumerate() {
        let needs = l.starts_with("pub relay_tls_skip_verify:")
            || l.starts_with("relay_tls_skip_verify:")
            || l.starts_with("mod no_verify")
            || l.starts_with("if opts.relay_tls_skip_verify");
        if needs {
            checked += 1;
            let above = lines[..i]
                .iter()
                .rev()
                .find(|p| !p.starts_with("///"))
                .unwrap();
            assert_eq!(*above, gate, "line {}: {l}", i + 1);
        }
    }
    assert!(checked >= 5, "found {checked} uses to check");
}
