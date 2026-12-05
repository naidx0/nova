//! Ticket 1118: the perf tools repeat facts the app owns, so a change on the app's side must show here.
//!
//! - tools/perf/probe sits outside the native workspace, so it repeats native/Cargo.toml's
//!   [patch.crates-io] (review of 1116): a patch added or moved in native/ but not in the probe makes
//!   the probe build silently against the crates.io gpui-pre. It also repeats the [profile.release*]
//!   tables, so its release numbers come from the shipped binary's code generation.
//! - scripts/bench/mem-map.ps1 refuses a `-Scene` run by matching the app's stderr lines; the patterns
//!   it matches must still be printed by native/app/src/main.rs, or a wrong-screen run maps quietly.
//!
//! Text only: no build. Each check has a planted control, so a parser that reads nothing cannot pass.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// `line` without a trailing `# comment` (a `#` inside a quoted string is kept).
fn uncommented(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return line[..i].trim_end(),
            _ => {}
        }
    }
    line
}

/// `(table, key) -> value` for every table whose name `keep` accepts. Comments and blank lines skipped;
/// a table header may carry a trailing comment.
fn entries(text: &str, keep: impl Fn(&str) -> bool) -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    let mut table: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        let header = l.starts_with('[').then(|| uncommented(l));
        if let Some(name) = header.and_then(|h| h.strip_prefix('[')?.strip_suffix(']')) {
            table = keep(name).then(|| name.to_owned());
            continue;
        }
        let Some(t) = &table else { continue };
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (k, v) = l
            .split_once('=')
            .unwrap_or_else(|| panic!("[{t}]: not key = value: {l}"));
        out.insert((t.clone(), k.trim().to_owned()), v.trim().to_owned());
    }
    out
}

/// `(table, name) -> path` of every `[patch.*]` table (`[patch.crates-io]` and any `[patch."<url>"]`),
/// paths resolved against `dir` (the manifest's).
fn patches(text: &str, dir: &Path) -> BTreeMap<(String, String), PathBuf> {
    entries(text, |t| t.starts_with("patch."))
        .into_iter()
        .map(|((table, name), v)| {
            let path = v
                .split_once("path")
                .and_then(|(_, r)| r.split('"').nth(1))
                .unwrap_or_else(|| panic!("patch {name} has no path: {v}"));
            let abs = std::fs::canonicalize(dir.join(path)).unwrap_or_else(|_| dir.join(path));
            ((table, name), abs)
        })
        .collect()
}

fn release_profile(text: &str) -> BTreeMap<(String, String), String> {
    entries(text, |t| {
        t == "profile.release" || t.starts_with("profile.release.package.")
    })
}

const NATIVE: &str = "native/Cargo.toml";
const PROBE: &str = "tools/perf/probe/Cargo.toml";

fn native_patches() -> BTreeMap<(String, String), PathBuf> {
    patches(&read(NATIVE), &root().join("native"))
}

#[test]
fn the_probe_repeats_every_native_patch() {
    let native = native_patches();
    let probe = patches(&read(PROBE), &root().join("tools/perf/probe"));
    assert!(
        !native.is_empty(),
        "native/Cargo.toml has no [patch.crates-io]: the probe is broken"
    );
    assert_eq!(
        native, probe,
        "RULE probe-patches: tools/perf/probe/Cargo.toml [patch.*] tables must match native/Cargo.toml's, \
         or the probe links crates.io gpui-pre instead of the vendored copy the app ships."
    );
}

#[test]
fn a_planted_sixth_patch_is_seen() {
    let planted = read(NATIVE).replace(
        "[patch.crates-io]\n",
        "[patch.crates-io]\ngpui-pre-planted = { path = \"vendor/gpui-pre-planted\" }\n",
    );
    let native = native_patches();
    let with_plant = patches(&planted, &root().join("native"));
    assert_eq!(with_plant.len(), native.len() + 1, "the plant was not read");
    assert_ne!(with_plant, native);
}

#[test]
fn the_probe_release_profile_is_natives() {
    let native = release_profile(&read(NATIVE));
    let probe = release_profile(&read(PROBE));
    for key in ["opt-level", "lto", "codegen-units"] {
        assert!(
            native.contains_key(&("profile.release".into(), key.into())),
            "native/Cargo.toml [profile.release] has no {key}: the parser read nothing"
        );
    }
    assert_eq!(
        native, probe,
        "RULE probe-profile: tools/perf/probe/Cargo.toml [profile.release*] must match native/Cargo.toml's, \
         or probe numbers measure a different code generation than the shipped binary."
    );
}

#[test]
fn the_native_release_profile_builds_the_app_and_frame_path_at_3() {
    let native = release_profile(&read(NATIVE));
    assert_eq!(
        native
            .get(&("profile.release".into(), "opt-level".into()))
            .map(String::as_str),
        Some("3"),
        "native/Cargo.toml [profile.release] must build the app's own crates at opt-level = 3 (speed over size, Nov 24 2026)"
    );
    assert_eq!(
        native
            .get(&("profile.release.package.\"*\"".into(), "opt-level".into()))
            .map(String::as_str),
        Some("\"z\""),
        "off-frame dependencies stay at opt-level = \"z\""
    );
    for pkg in [
        "gpui-pre",
        "gpui-pre-windows",
        "gpui-pre-platform",
        "gpui-pre-scheduler",
        "gpui-pre-sum-tree",
        "gpui-pre-collections",
        "gpui-pre-macos",
        "gpui-pre-apple",
        "gpui-pre-util",
        "taffy",
        "etagere",
    ] {
        let key = (format!("profile.release.package.{pkg}"), "opt-level".into());
        assert_eq!(
            native.get(&key).map(String::as_str),
            Some("3"),
            "frame-path crate {pkg} must build at opt-level = 3"
        );
    }
}

#[test]
fn a_changed_opt_level_is_seen() {
    let text = read(NATIVE);
    let native = release_profile(&text);
    let changed = release_profile(&text.replacen("\nopt-level = 3", "\nopt-level = \"z\"", 1));
    assert_ne!(native, changed);
}

/// The alternatives of the `-Pattern '...'` mem-map.ps1 matches against the exe's stderr.
fn mem_map_patterns(ps1: &str) -> Vec<String> {
    let line = ps1
        .lines()
        .find(|l| l.contains("Select-String") && l.contains("unknown scene"))
        .expect("mem-map.ps1 no longer matches the scene stderr lines: update this guard");
    let pat = line
        .split("-Pattern '")
        .nth(1)
        .and_then(|r| r.split('\'').next())
        .expect("-Pattern '...'");
    pat.split('|').map(str::to_owned).collect()
}

/// The first string literal of every `eprintln!` call that is not behind a `//` on its line, so words
/// that survive only in a comment do not count as printed. `println!` is not read: mem-map.ps1 reads only
/// stderr. A raw string is not read (fails closed).
fn printed(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, call) in source.match_indices("eprintln!(") {
        let line_start = source[..at].rfind('\n').map_or(0, |n| n + 1);
        if source[line_start..at].contains("//") {
            continue;
        }
        let rest = source[at + call.len()..].trim_start();
        let Some(body) = rest.strip_prefix('"') else {
            continue;
        };
        let mut lit = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => lit.extend(chars.next()),
                '"' => break,
                _ => lit.push(c),
            }
        }
        out.push(lit);
    }
    out
}

fn missing(patterns: &[String], source: &str) -> Vec<String> {
    let lits = printed(source);
    patterns
        .iter()
        .filter(|p| !lits.iter().any(|l| l.contains(p.as_str())))
        .cloned()
        .collect()
}

#[test]
fn mem_map_matches_lines_the_app_prints() {
    let pats = mem_map_patterns(&read("scripts/bench/mem-map.ps1"));
    assert_eq!(
        pats.len(),
        2,
        "expected the catalog and unknown-id patterns, read {pats:?}"
    );
    let gone = missing(&pats, &read("native/app/src/main.rs"));
    assert!(
        gone.is_empty(),
        "RULE mem-map-stderr: scripts/bench/mem-map.ps1 matches {gone:?}, which native/app/src/main.rs no \
         longer prints: a -Scene run on the wrong screen would be mapped without an error."
    );
}

#[test]
fn a_reworded_app_line_is_seen() {
    let pats = mem_map_patterns(&read("scripts/bench/mem-map.ps1"));
    let reworded = read("native/app/src/main.rs").replace("unknown scene", "no such scene");
    assert_eq!(missing(&pats, &reworded), vec!["unknown scene".to_owned()]);
}

#[test]
fn a_reworded_line_whose_old_words_survive_in_a_comment_is_seen() {
    let pats = mem_map_patterns(&read("scripts/bench/mem-map.ps1"));
    let src = read("native/app/src/main.rs");
    assert!(
        src.contains("eprintln!(\"unknown scene"),
        "the plant site moved: update this control"
    );
    let moved = src.replace(
        "eprintln!(\"unknown scene",
        "// eprintln!(\"unknown scene\")\n eprintln!(\"no such scene",
    );
    assert_eq!(missing(&pats, &moved), vec!["unknown scene".to_owned()]);
}

#[test]
fn a_line_moved_to_stdout_is_seen() {
    // scripts/bench/mem-map.ps1 reads only stderr, so a `println!` of the same words is not printed to it.
    let pats = mem_map_patterns(&read("scripts/bench/mem-map.ps1"));
    let src = read("native/app/src/main.rs");
    let to_stdout = src.replace("eprintln!(\"unknown scene", "println!(\"unknown scene");
    assert_ne!(to_stdout, src, "the plant site moved: update this control");
    assert_eq!(missing(&pats, &to_stdout), vec!["unknown scene".to_owned()]);
}

#[test]
fn a_planted_git_patch_table_is_seen() {
    let text = read(NATIVE);
    let planted = format!(
        "{text}\n[patch.\"https://example.invalid/gpui\"]\ngpui-pre-planted = {{ path = \"vendor/gpui-pre-planted\" }}\n"
    );
    let native = native_patches();
    let with_plant = patches(&planted, &root().join("native"));
    assert_eq!(
        with_plant.len(),
        native.len() + 1,
        "the [patch.\"<url>\"] plant was not read"
    );
    assert_ne!(with_plant, native);
    // The other direction: a git patch only the probe carries is a difference too.
    let probe = read(PROBE);
    let probe_dir = root().join("tools/perf/probe");
    let probe_planted = format!(
        "{probe}\n[patch.\"https://example.invalid/gpui\"]\ngpui-pre-planted = {{ path = \"x\" }}\n"
    );
    assert_ne!(
        patches(&probe_planted, &probe_dir),
        patches(&probe, &probe_dir)
    );
}

#[test]
fn a_table_header_with_a_trailing_comment_is_read() {
    let text = "[patch.crates-io] # vendored\na = { path = \"b\" }\n[other] # skip\nc = 1\n";
    let read = entries(text, |t| t == "patch.crates-io");
    assert_eq!(read.len(), 1, "read {read:?}");
    assert!(read.contains_key(&("patch.crates-io".into(), "a".into())));
}

/// The native dev profile's level for `package`'s own code (`[profile.dev]` when it has no table of its own).
fn dev_opt_level(text: &str, package: &str) -> String {
    let e = entries(text, |t| {
        t == "profile.dev" || t == format!("profile.dev.package.{package}")
    });
    let own = e.get(&(
        format!("profile.dev.package.{package}"),
        "opt-level".to_owned(),
    ));
    own.or_else(|| e.get(&("profile.dev".to_owned(), "opt-level".to_owned())))
        .cloned()
        .unwrap_or_else(|| "0".into())
}

/// Gate speed (Nov 24 2026): the kit's tests and every scene drawing a mark run its geometry; at level 0 the kit's
/// tests took 40.9 s (one test 104 s) of every gate that touched it, at level 1 6.1 s. A planted control: the kit's
/// table gone reads level 0.
#[test]
fn the_kit_builds_its_tests_optimised() {
    let native = read(NATIVE);
    assert_ne!(
        dev_opt_level(&native, "nova-kit"),
        "0",
        "RULE kit-dev-opt: native/Cargo.toml keeps [profile.dev.package.nova-kit] opt-level = 1 (gate speed)"
    );
    let planted = native.replace(
        "[profile.dev.package.nova-kit]",
        "[profile.dev.package.nova-kit-gone]",
    );
    assert_eq!(
        dev_opt_level(&planted, "nova-kit"),
        "0",
        "the check reads the kit's own table"
    );
}

/// Gate speed (Dec 5 2026): seq-peer's circle searches and seq-guards' tree scans are our own code doing the work of
/// their tests; at level 0 five circle tests took 10 to 37 s each and three guards 10 to 15 s on macOS CI. A planted
/// control: a crate's table gone reads level 0.
#[test]
fn the_computing_root_crates_build_their_tests_optimised() {
    let root = read("Cargo.toml");
    for package in ["seq-peer", "seq-guards"] {
        assert_ne!(
            dev_opt_level(&root, package),
            "0",
            "RULE root-dev-opt: Cargo.toml keeps [profile.dev.package.{package}] opt-level = 1 (gate speed)"
        );
        let planted = root.replace(
            &format!("[profile.dev.package.{package}]"),
            &format!("[profile.dev.package.{package}-gone]"),
        );
        assert_eq!(
            dev_opt_level(&planted, package),
            "0",
            "the check reads {package}'s own table"
        );
    }
}
