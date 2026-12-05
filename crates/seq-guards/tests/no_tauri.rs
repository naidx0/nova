//! `core` and every `seq-*` crate stay free of Tauri, so a second shell (GPUI) can call them. Every
//! crate under crates/ is read: no manifest names a `tauri` package and no source line outside a comment uses a Tauri
//! path (`tauri::`, `tauri_plugin_...`).
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Dependency names in a manifest that are Tauri packages (inline `tauri = ...` or a `[dependencies.tauri]` table).
fn tauri_deps(manifest: &str) -> Vec<String> {
    manifest
        .lines()
        .map(str::trim)
        .filter_map(|l| {
            let name = match l.strip_prefix('[') {
                Some(t) if t.contains("dependencies.") => {
                    t.rsplit('.').next()?.trim_end_matches(']')
                }
                Some(_) => return None,
                None => l.split_once('=')?.0.trim(),
            };
            (name == "tauri" || name.starts_with("tauri-")).then(|| name.to_string())
        })
        .collect()
}

/// Lines of Rust code (comments cut) that use a Tauri path; a file path such as "app/src-tauri/tauri.conf.json" is not one.
fn tauri_lines(src: &str) -> Vec<String> {
    src.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .filter(|code| code.contains("tauri::") || code.contains("tauri_"))
        .map(|code| code.trim().to_string())
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_crate_depends_on_or_names_tauri() {
    let mut crates: Vec<PathBuf> = std::fs::read_dir(root().join("crates"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("Cargo.toml").is_file())
        .collect();
    crates.sort();
    let names: Vec<String> = crates
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for must in ["core", "seq-shell", "seq-mcp", "seq-providers"] {
        assert!(
            names.iter().any(|n| n == must),
            "{must} missing from {names:?}"
        );
    }
    for c in &crates {
        let manifest = std::fs::read_to_string(c.join("Cargo.toml")).unwrap();
        let deps = tauri_deps(&manifest);
        assert!(deps.is_empty(), "{} depends on {deps:?}", c.display());
        let mut files = vec![];
        rust_files(&c.join("src"), &mut files);
        for f in files {
            let hits = tauri_lines(&std::fs::read_to_string(&f).unwrap());
            assert!(hits.is_empty(), "{} names Tauri: {hits:?}", f.display());
        }
    }
}

#[test]
fn the_scan_finds_planted_tauri() {
    assert_eq!(
        tauri_deps("[dependencies]\ntauri = { version = \"2\" }"),
        ["tauri"]
    );
    assert_eq!(
        tauri_deps("tauri-plugin-updater = \"2\""),
        ["tauri-plugin-updater"]
    );
    assert_eq!(
        tauri_deps("[dependencies.tauri]\nversion = \"2\""),
        ["tauri"]
    );
    assert!(
        tauri_deps("tokio = \"1\"\ndescription = \"No Tauri\"\n# tauri = \"2\" was removed")
            .is_empty()
    );
    assert_eq!(
        tauri_lines("use tauri::Emitter;\nlet x = 1;"),
        ["use tauri::Emitter;"]
    );
    assert_eq!(
        tauri_lines("    h.emit(); tauri::async_runtime::spawn(f)"),
        ["h.emit(); tauri::async_runtime::spawn(f)"]
    );
    assert_eq!(
        tauri_lines("tauri_plugin_notification::init()"),
        ["tauri_plugin_notification::init()"]
    );
    assert!(tauri_lines(
        "//! The Tauri shell calls `tauri::command`s\nlet a = 2; // not tauri::State"
    )
    .is_empty());
    assert!(tauri_lines("let c = repo(\"app/src-tauri/tauri.conf.json\");").is_empty());
}

/// Lines of a manifest that depend on the app shell: a GPUI package or a crate under native/.
fn shell_deps(manifest: &str) -> Vec<String> {
    manifest
        .lines()
        .map(str::trim)
        .filter(|l| {
            let key = l
                .split('=')
                .next()
                .unwrap_or("")
                .trim()
                .trim_start_matches('[');
            let name = key
                .rsplit("dependencies.")
                .next()
                .unwrap_or("")
                .trim_end_matches(']');
            name.starts_with("gpui") || l.replace(' ', "").contains("path=\"../../native")
        })
        .map(str::to_string)
        .collect()
}

/// No crate under crates/ depends on the app shell: the core and seq-* crates are what the shell calls, never the other
/// way round. Control: a planted manifest of each shape is caught.
#[test]
fn no_crate_depends_on_the_app_shell() {
    let planted = "[dependencies]
gpui = { git = \"x\" }
kit = { path = \"../../native/kit\" }
[dev-dependencies.gpui_component]
version = \"1\"
serde = \"1\"
";
    assert_eq!(shell_deps(planted).len(), 3, "{:?}", shell_deps(planted));
    let mut bad = vec![];
    for e in std::fs::read_dir(root().join("crates")).unwrap().flatten() {
        let Ok(manifest) = std::fs::read_to_string(e.path().join("Cargo.toml")) else {
            continue;
        };
        for l in shell_deps(&manifest) {
            bad.push(format!("{}: {l}", e.path().display()));
        }
    }
    assert!(
        bad.is_empty(),
        "RULE layers: crates/ never depends on the app shell: {bad:?}"
    );
}
