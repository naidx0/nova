//! Ticket 1059: what the shipped app links, read from cargo's resolved feature graph rather than from
//! manifest text, so a crate added anywhere in native/ that turns on a codec or the scene catalog is caught.
//!
//! - The release app (`cargo build --release -p sequence`, default features) must not enable
//!   `nova-scenes/catalog`: the reference-scene registry and its staged fixtures stay out of the
//!   shipped binary. `--features shot` (scene renders) must enable it, so the check can fail.
//! - On every target, the resolved `image` features stay within the decoders the app and gpui-pre use.
//!
//! `cargo tree` needs no build (well under a second on a fetched tree). It may rewrite a stale
//! native/Cargo.lock; the guard puts the file back byte for byte, so it leaves no churn.
//! It follows normal and build edges only: a dev-dependency (a test turning the catalog on) never ships.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// The tests run in parallel and each saves and restores native/Cargo.lock; one at a time, so a
/// restore never captures another run's rewrite.
static LOCK: Mutex<()> = Mutex::new(());

fn native() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native")
}

/// `cargo tree` on the native workspace with `args`, leaving native/Cargo.lock as it found it.
fn tree(args: &[&str]) -> String {
    tree_with(&native(), "normal,build,features", args)
}

/// [`tree`] on the workspace at `ws`, following the `edges` given.
fn tree_with(ws: &Path, edges: &str, args: &[&str]) -> String {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lock = ws.join("Cargo.lock");
    let before = std::fs::read(&lock).expect("read Cargo.lock");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(ws)
        .args(["tree", "--manifest-path", "Cargo.toml", "-e", edges])
        .args(args);
    // No console window flashes on Windows (CREATE_NO_WINDOW; seq-guards takes no dependencies).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let out = cmd.output().expect("run cargo tree");
    if std::fs::read(&lock).ok().as_deref() != Some(&before[..]) {
        std::fs::write(&lock, &before).expect("restore Cargo.lock");
    }
    assert!(
        out.status.success(),
        "cargo tree {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 tree")
}

/// The features of `krate` that appear in a `cargo tree -e features` output.
fn features_of(tree: &str, krate: &str) -> Vec<String> {
    let needle = format!("{krate} feature \"");
    let mut found: Vec<String> = tree
        .lines()
        .filter_map(|l| l.split_once(&needle).map(|(_, rest)| rest))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

#[test]
fn the_release_app_leaves_the_scene_catalog_out() {
    let release = tree(&["--target", "all", "-p", "sequence", "-i", "nova-scenes"]);
    assert!(
        !features_of(&release, "nova-scenes").iter().any(|f| f == "catalog"),
        "RULE release-footprint: the release app's default features enable nova-scenes/catalog, so the \
         scene registry ships (about 0.8 MiB). FIX: keep `catalog` out of native/app default features and \
         out of every crate the app depends on. READ: native/scenes/Cargo.toml\n{release}"
    );
    let shot = tree(&[
        "--target",
        "all",
        "-p",
        "sequence",
        "--features",
        "shot",
        "-i",
        "nova-scenes",
    ]);
    assert!(
        features_of(&shot, "nova-scenes").iter().any(|f| f == "catalog"),
        "RULE release-footprint: `--features shot` must enable nova-scenes/catalog (scene renders read \
         the registry). FIX: native/app/Cargo.toml `shot = [\"catalog\", ...]`.\n{shot}"
    );
}

/// The `testing` features (seq-shell's test helpers, seq-vault's throwaway store) are for tests only: neither the
/// release app, `seqd` (sequence-daemon, packed beside it) nor `seq-node` (built from seq-shell with `peers` and
/// `static-node`, .github/workflows/release.yml) turns one on, so code behind `cfg(any(test, feature = "testing"))` never ships and the unwrap ratchet
/// (`guards.rs`) leaves it out. With dev-dependencies followed the same scan finds one, so it can fail.
#[test]
fn the_release_app_turns_no_testing_feature_on() {
    let on = |t: &str| {
        t.lines()
            .filter(|l| l.contains(" feature \"testing\""))
            .map(str::trim)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let root = native().join("..");
    let shipped: [(&Path, &[&str]); 3] = [
        (&native(), &["--target", "all", "-p", "sequence"]),
        (&root, &["--target", "all", "-p", "sequence-daemon"]),
        (
            &root,
            &[
                "--target",
                "all",
                "-p",
                "seq-shell",
                "--features",
                "peers,static-node",
            ],
        ),
    ];
    for (ws, args) in shipped {
        let release = tree_with(ws, "normal,build,features", args);
        assert!(
            on(&release).is_empty(),
            "RULE release-footprint: {args:?} turns a `testing` feature on: {:?}. FIX: keep `testing` in \
             dev-dependencies only.",
            on(&release)
        );
        let dev = tree_with(ws, "normal,build,dev,features", args);
        assert!(
            !on(&dev).is_empty(),
            "{args:?}: the scan finds no `testing` even in dev-dependencies; the probe is broken"
        );
    }
}

/// native/Cargo.lock beside tools/perf/probe while it lives, as the probe's scripts copy it before building
/// (tools/perf/step-render.ps1); removed after unless one was there already (the file is ignored).
struct ProbeLock(Option<PathBuf>);

impl ProbeLock {
    fn new(probe: &Path) -> Self {
        let lock = probe.join("Cargo.lock");
        if lock.exists() {
            return ProbeLock(None);
        }
        std::fs::copy(native().join("Cargo.lock"), &lock)
            .expect("copy native/Cargo.lock beside the probe");
        ProbeLock(Some(lock))
    }
}

impl Drop for ProbeLock {
    fn drop(&mut self) {
        if let Some(lock) = &self.0 {
            let _ = std::fs::remove_file(lock);
        }
    }
}

/// seq-peer's `local-relay-ca` (a debug run trusts its own relay root, crates/seq-guards/tests/local_relay_ca.rs) is in
/// no shipped or release-like build: the release app, its scene renders, seq-node (as release.yml builds it, with and
/// without `static-node`) and the perf probe's release build (`--release --features shot`, step-render.ps1; a profile
/// changes no feature) resolve without it. Asked for, it resolves, so the scan can fail.
#[test]
fn the_shipped_builds_leave_the_relay_root_option_out() {
    let (app, root) = (native(), native().join(".."));
    let probe = root.join("tools/perf/probe");
    let _lock = ProbeLock::new(&probe);
    let resolved = |ws: &Path, args: &[&str]| {
        let t = tree_with(
            ws,
            "normal,build,features",
            &[&["--target", "all"], args, &["-i", "seq-peer"]].concat(),
        );
        let f = features_of(&t, "seq-peer");
        assert!(
            f.iter().any(|f| f == "iroh"),
            "{args:?}: no seq-peer feature found; the probe is broken:\n{t}"
        );
        f.iter().any(|f| f == "local-relay-ca")
    };
    let shipped: [(&Path, &[&str]); 5] = [
        (&app, &["-p", "sequence"]),
        (&app, &["-p", "sequence", "--features", "shot"]),
        (&probe, &["--features", "shot"]),
        (&root, &["-p", "seq-shell", "--features", "peers"]),
        (
            &root,
            &["-p", "seq-shell", "--features", "peers,static-node"],
        ),
    ];
    for (ws, args) in shipped {
        assert!(
            !resolved(ws, args),
            "RULE local-relay-ca: {args:?} turns on seq-peer's `local-relay-ca`, so it would trust a run's own relay \
             root. FIX: keep it out of default features, out of `shot`, and out of every [dependencies] table."
        );
    }
    assert!(
        resolved(&app, &["-p", "sequence", "--features", "local-relay-ca"]),
        "the app passes the feature through"
    );
    assert!(
        resolved(
            &root,
            &["-p", "seq-shell", "--features", "peers,local-relay-ca"]
        ),
        "seq-node passes it through"
    );
}

#[test]
fn the_resolved_image_codecs_stay_within_the_used_set() {
    // png and jpeg: the app (Files pane); rayon: gpui-pre. On Windows gpui-pre also decodes bmp (the
    // clipboard's DIB), gif and webp itself; macOS decodes gif and webp with ImageIO (vendor/gpui-pre
    // src/system_image.rs), so its tree must not link those decoders.
    const MACOS: &[&str] = &["jpeg", "png", "rayon"];
    const WINDOWS: &[&str] = &["bmp", "gif", "jpeg", "png", "rayon", "webp"];
    // The targets the app ships for (.github/workflows/release.yml), each resolved on its own.
    for (target, allowed) in [
        ("aarch64-apple-darwin", MACOS),
        ("x86_64-apple-darwin", MACOS),
        ("x86_64-pc-windows-msvc", WINDOWS),
    ] {
        let app = tree(&["--target", target, "-p", "sequence", "-i", "image"]);
        let features = features_of(&app, "image");
        assert!(
            features.iter().any(|f| f == "png"),
            "{target}: the resolved tree names no image feature; the probe is broken:\n{app}"
        );
        let extra: Vec<_> = features
            .iter()
            .filter(|f| !allowed.contains(&f.as_str()))
            .collect();
        assert!(
            extra.is_empty(),
            "RULE image-codecs: on {target} a crate in the app's tree enables image features {extra:?} \
             beyond the decoders in use. FIX: trim the feature where `cargo tree -e features -i image` \
             shows it. READ: native/vendor/README.md\n{app}"
        );
    }
}

/// Ticket 1115: 608v's fixed listing (an Install pill naming `sequence-scene-installer`) is a catalog
/// scene, and so is 610f's (ticket 1134: three fake models of a signed-out claude). The release build
/// has no catalog, so each page and every route arm that reaches it carry the catalog cfg: without the
/// feature `agents/versions` and `agents/listed` fall through to the real Agents page.
#[test]
fn the_fixture_pages_are_catalog_only() {
    let settings = native().join("scenes/src/pages/settings");
    for (file, item) in [
        ("mod.rs", "developer::versions_page("),
        ("developer.rs", "pub fn versions_page("),
        ("mod.rs", "developer::listed_models_page("),
        ("developer.rs", "pub fn listed_models_page("),
    ] {
        let src = std::fs::read_to_string(settings.join(file)).expect("read settings source");
        let lines: Vec<&str> = src.lines().collect();
        let uses: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].contains(item))
            .collect();
        assert!(!uses.is_empty(), "{file}: no `{item}`; the probe is broken");
        for at in uses {
            let gated = lines[..at]
                .iter()
                .rev()
                .take_while(|l| {
                    let t = l.trim_start();
                    t.starts_with("#[") || t.starts_with("//")
                })
                .any(|l| catalog_cfg(l));
            assert!(
                gated,
                "RULE release-footprint: {file}:{} reaches a fixture page without the catalog cfg, \
                 so release links a scene listing of fake programs. FIX: put \
                 `#[cfg(any(test, feature = \"catalog\"))]` on it.",
                at + 1
            );
        }
    }
}

/// Ticket 1134: only a real `#[cfg(...)]` attribute that turns the item on with the catalog counts. A
/// comment naming the feature compiles the item into release, and so does `not(feature = "catalog")`.
fn catalog_cfg(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("#[cfg(") && t.contains("feature = \"catalog\"") && !t.contains("not(")
}

#[test]
fn the_catalog_cfg_probe_counts_only_a_real_attribute() {
    assert!(catalog_cfg(
        "        #[cfg(any(test, feature = \"catalog\"))]"
    ));
    assert!(catalog_cfg("#[cfg(feature = \"catalog\")]"));
    assert!(!catalog_cfg(
        "        // #[cfg(any(test, feature = \"catalog\"))]"
    ));
    assert!(!catalog_cfg("// a catalog scene: feature = \"catalog\""));
    assert!(!catalog_cfg("#[cfg(not(feature = \"catalog\"))]"));
    assert!(!catalog_cfg(
        "#[cfg_attr(feature = \"catalog\", allow(dead_code))]"
    ));
    assert!(!catalog_cfg("#[cfg(feature = \"terminal\")]"));
}

/// Nothing the shipped binaries run installs a logger or a tracing subscriber, so every `log` and `tracing` callsite
/// in their dependencies goes nowhere, and their release builds compile all of them out (`release_max_level_off`,
/// native/app/Cargo.toml and crates/daemon/Cargo.toml; 6,496 B of seqd code, which put it one 16 KiB page smaller on
/// disk, Dec 7 2026). Dev and test builds keep every level. A source line that installs one makes the feature wrong,
/// so the scan below fails with it.
#[test]
fn the_shipped_builds_compile_dependency_logging_out() {
    let (app, root) = (native(), native().join(".."));
    let shipped: [(&Path, &str); 2] = [(&app, "sequence"), (&root, "sequence-daemon")];
    for (ws, package) in shipped {
        for krate in ["log", "tracing"] {
            let t = tree_with(
                ws,
                "normal,build,features",
                &["--target", "all", "-p", package, "-i", krate],
            );
            let needle = format!(" {krate} feature \"");
            let on: Vec<&str> = t
                .lines()
                .filter_map(|l| l.split_once(&needle).map(|(_, rest)| rest))
                .filter_map(|rest| rest.split('"').next())
                .collect();
            assert!(
                !on.is_empty(),
                "{package}: no {krate} feature found; the probe is broken:\n{t}"
            );
            assert!(
                on.contains(&"release_max_level_off"),
                "RULE release-footprint: {package} resolves {krate} without `release_max_level_off`, so its \
                 dependencies' logging (which nothing reads) ships. FIX: the {krate} line in its Cargo.toml.\n{t}"
            );
        }
    }
    let mut files = Vec::new();
    for dir in [
        "crates",
        "native/app",
        "native/kit",
        "native/shell",
        "native/scenes",
        "native/surfaces",
        "native/data",
        "native/vendor",
    ] {
        rust_sources(&root.join(dir), &mut files);
    }
    assert!(
        files.len() > 100,
        "found {} Rust files; the walk is broken",
        files.len()
    );
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap_or_default();
        assert!(
            installs_logger(&src).is_none(),
            "RULE release-footprint: {} installs a logger or tracing subscriber ({:?}), but release builds compile \
             every log and tracing callsite out. FIX: drop `release_max_level_off` from native/app/Cargo.toml and \
             crates/daemon/Cargo.toml in the same change.",
            f.display(),
            installs_logger(&src)
        );
    }
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for p in rd.filter_map(|e| e.ok()).map(|e| e.path()) {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() && name != "target" && name != "node_modules" {
            rust_sources(&p, out);
        } else if name.ends_with(".rs") && name != "native_release_features.rs" {
            out.push(p);
        }
    }
}

/// The first call in `src` that installs a `log` logger or a `tracing` subscriber.
fn installs_logger(src: &str) -> Option<&'static str> {
    [
        "set_logger(",
        "set_boxed_logger(",
        "set_global_default(",
        "tracing_subscriber",
        "env_logger",
    ]
    .into_iter()
    .find(|call| src.contains(call))
}

#[test]
fn the_logger_scan_finds_a_planted_install() {
    assert_eq!(
        installs_logger("fn main() { log::set_boxed_logger(Box::new(L)).ok(); }"),
        Some("set_boxed_logger(")
    );
    assert_eq!(
        installs_logger("tracing::subscriber::set_global_default(s)?;"),
        Some("set_global_default(")
    );
    assert_eq!(
        installs_logger("tracing_subscriber::fmt::init();"),
        Some("tracing_subscriber")
    );
    assert_eq!(installs_logger("fn main() { log::error!(\"x\"); }"), None);
}
