//! seq-peer's `local-relay-ca` (a debug run trusts its own relay root in place of the public ones) never reaches a
//! release build. Four layers, each with a control that shows it can fail:
//! 1. its module refuses to compile without debug assertions: rustc compiles that very file both ways;
//! 2. every shipped binary asserts the flag is off in release: rustc compiles each assert against a stub flag;
//! 3. no manifest turns it on where a shipped build follows (here), and the resolved features of the shipped builds
//!    leave it out (native_release_features.rs); no release-like profile turns debug assertions on, since 1 and 2
//!    rest on them;
//! 4. the packaged binaries are scanned for its marker (scripts/test-switch-check.mjs).
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const GATE: &str = "crates/seq-peer/src/local_relay_ca.rs";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// rustc on `file` as a library with `args`: whether it compiled, and what it said.
fn rustc(file: &Path, tag: &str, args: &[&str]) -> (bool, String) {
    let text = std::fs::read_to_string(file).expect("read the file to compile");
    rustc_text(&text, tag, args)
}

/// rustc on `text` as a library with `args`, writing the source and only metadata into a folder removed after.
fn rustc_text(text: &str, tag: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    // No console window flashes on Windows (CREATE_NO_WINDOW; seq-guards takes no dependencies).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let out =
        std::env::temp_dir().join(format!("seq-guards-relay-ca-{tag}-{}", std::process::id()));
    let src = out.join("check.rs");
    let done = std::fs::create_dir_all(&out)
        .and_then(|()| std::fs::write(&src, text))
        .and_then(|()| {
            cmd.args([
                "--crate-type",
                "lib",
                "--edition",
                "2021",
                "--emit",
                "metadata",
            ])
            .arg("--out-dir")
            .arg(&out)
            .args(args)
            .arg(&src)
            .output()
        });
    let _ = std::fs::remove_dir_all(&out);
    let done = done.expect("run rustc");
    (
        done.status.success(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[test]
fn the_relay_root_option_does_not_compile_without_debug_assertions() {
    let file = root().join(GATE);
    let on = ["--cfg", "feature=\"local-relay-ca\""];
    let (built, said) = rustc(
        &file,
        "release",
        &[&on[..], &["-C", "debug-assertions=off"]].concat(),
    );
    assert!(
        !built && said.contains("for debug builds only"),
        "RULE local-relay-ca: a build without debug assertions compiled seq-peer's `local-relay-ca`, so a release \
         build could trust a run's own relay root. FIX: keep the compile_error! in {GATE}.\n{said}"
    );
    let (built, said) = rustc(
        &file,
        "debug",
        &[&on[..], &["-C", "debug-assertions=on"]].concat(),
    );
    assert!(
        built,
        "with debug assertions the feature compiles (the control):\n{said}"
    );
    let (built, said) = rustc(&file, "plain", &["-C", "debug-assertions=off"]);
    assert!(
        built,
        "a release build without the feature compiles:\n{said}"
    );
}

/// Every file in the repository (tracked, or new and not ignored) whose path ends with `ending`, with its text. The
/// set comes from git, never from chosen folders. These guards' own tests are left out: their plants name what they
/// scan for.
fn files(ending: &str) -> Vec<(String, String)> {
    files_in(&root(), ending)
}

fn git_in(r: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd.env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .current_dir(r);
    cmd
}

fn files_in(r: &Path, ending: &str) -> Vec<(String, String)> {
    let out = git_in(r)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .expect("run git ls-files");
    assert!(
        out.status.success(),
        "git ls-files: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf-8 paths")
        .split('\0')
        .filter(|p| p.ends_with(ending) && !p.starts_with("crates/seq-guards/tests/"))
        .filter_map(|p| match std::fs::read_to_string(r.join(p)) {
            Ok(t) => Some((p.to_string(), t)),
            // Deleted in this checkout and not yet staged.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("read {p}: {e}"),
        })
        .collect()
}

/// The release assert that `LOCAL_RELAY_CA` is off as `src` writes it: its `#[cfg(not(debug_assertions))]` line and the
/// `const _` statement, or why there is none.
fn relay_ca_assert(src: &str) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if !l.trim_start().starts_with("const _: () = assert!(") {
            continue;
        }
        let end = (i..lines.len()).find(|&j| lines[j].trim_end().ends_with(");"));
        let statement = lines[i..=end.unwrap_or(i)].join("\n");
        if !statement.contains("LOCAL_RELAY_CA") {
            continue;
        }
        if i == 0 || lines[i - 1].trim() != "#[cfg(not(debug_assertions))]" {
            return Err("the assert is not under #[cfg(not(debug_assertions))]".into());
        }
        return Ok(format!("{}\n{statement}", lines[i - 1].trim()));
    }
    Err("no `const _: () = assert!(...LOCAL_RELAY_CA...)`".into())
}

/// `assert` (from [`relay_ca_assert`]) with the flag it names stubbed as `on`: `a::b::LOCAL_RELAY_CA` is
/// `pub mod a { pub mod b { pub const LOCAL_RELAY_CA: bool = on; } }`.
fn with_stub(assert: &str, on: bool) -> String {
    let at = assert.find("LOCAL_RELAY_CA").expect("names the flag");
    let start = assert[..at]
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .map_or(0, |i| i + 1);
    let mods: Vec<&str> = assert[start..at]
        .split("::")
        .filter(|m| !m.is_empty())
        .collect();
    let open: String = mods.iter().map(|m| format!("pub mod {m} {{ ")).collect();
    let close = " }".repeat(mods.len());
    format!("{open}pub const LOCAL_RELAY_CA: bool = {on};{close}\n{assert}\n")
}

/// Shipped binaries that assert the test switch but cannot link seq-peer, each with why. Checked to stay true.
const NO_PEER: &[(&str, &str)] = &[(
    "crates/daemon/src/main.rs",
    "seqd links no network crate (guards.rs, no_network_crate_reaches_seqd)",
)];

#[test]
fn every_shipped_binary_refuses_to_build_in_release_with_the_relay_root_option() {
    let all: Vec<(String, String)> = files(".rs")
        .into_iter()
        .filter(|(_, s)| s.contains("!seq_vault::TEST_SWITCH"))
        .collect();
    for (file, manifest) in NO_PEER
        .iter()
        .map(|(f, _)| (f, f.replace("src/main.rs", "Cargo.toml")))
    {
        let text = std::fs::read_to_string(root().join(&manifest)).unwrap();
        assert!(
            all.iter().any(|(f, _)| f == file),
            "{file} is excused but no longer asserts the test switch"
        );
        assert!(
            !text.contains("seq-peer") && !text.contains("seq-shell"),
            "{manifest} links seq-peer now"
        );
    }
    let shipped: Vec<_> = all
        .iter()
        .filter(|(f, _)| !NO_PEER.iter().any(|(n, _)| n == f))
        .collect();
    assert!(
        shipped.len() >= 2,
        "the shipped binaries are found by their test-switch assert; found {:?}",
        shipped.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    for (file, src) in shipped {
        let assert = relay_ca_assert(src).unwrap_or_else(|why| {
            panic!(
                "RULE local-relay-ca: {file} ships but does not refuse seq-peer's `local-relay-ca` in release: {why}. \
                 FIX: beside its test-switch assert, `#[cfg(not(debug_assertions))] const _: () = \
                 assert!(!seq_shell::LOCAL_RELAY_CA, ...);`"
            )
        });
        let off = ["-C", "debug-assertions=off"];
        let (built, said) = rustc_text(&with_stub(&assert, true), "assert-on", &off);
        assert!(
            !built,
            "{file}: its assert let a release build with the flag on compile:\n{assert}\n{said}"
        );
        let (built, said) = rustc_text(&with_stub(&assert, false), "assert-off", &off);
        assert!(
            built,
            "{file}: the assert stops a release build with the flag off (the control):\n{said}"
        );
        let on = ["-C", "debug-assertions=on"];
        let (built, said) = rustc_text(&with_stub(&assert, true), "assert-debug", &on);
        assert!(
            built,
            "{file}: a debug build with the flag on compiles:\n{said}"
        );
    }
}

#[test]
fn the_assert_scan_finds_a_missing_or_ungated_assert() {
    let switch = "const _: () = assert!(!seq_vault::TEST_SWITCH, \"x\");\n";
    assert!(relay_ca_assert(switch).is_err());
    let ungated =
        "#[cfg(debug_assertions)]\nconst _: () = assert!(!seq_shell::LOCAL_RELAY_CA, \"x\");\n";
    assert!(relay_ca_assert(ungated).unwrap_err().contains("not under"));
    let kept = "#[cfg(not(debug_assertions))]\nconst _: () = assert!(\n    !nova_data::seq_shell::LOCAL_RELAY_CA,\n    \"x\"\n);\n";
    let assert = relay_ca_assert(kept).unwrap();
    assert!(with_stub(&assert, true).starts_with(
        "pub mod nova_data { pub mod seq_shell { pub const LOCAL_RELAY_CA: bool = true; } }"
    ));
}

/// Lines that turn the feature on where a shipped build follows them: a dependencies table that is not a
/// dev-dependencies one (a `[patch]` or `[replace]` table counts, as it stands in for the package), or the `default`
/// feature list.
fn turned_on(text: &str) -> Vec<String> {
    const FEATURE: &str = "local-relay-ca";
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut table = "";
    let mut found = vec![];
    for (i, t) in lines.iter().enumerate() {
        if t.starts_with('[') {
            table = t;
            continue;
        }
        if t.starts_with('#') {
            continue;
        }
        let deps = (table.contains("dependencies") && !table.contains("dev-dependencies"))
            || table.starts_with("[patch")
            || table.starts_with("[replace");
        if deps && t.contains(FEATURE) {
            found.push(format!("{table} {t}"));
        }
        if table == "[features]" && t.starts_with("default") {
            let end = (i..lines.len())
                .find(|&j| lines[j].contains(']'))
                .unwrap_or(i);
            if lines[i..=end].join(" ").contains(FEATURE) {
                found.push(format!("{table} {t}"));
            }
        }
    }
    found
}

/// Every line of `all` (manifest, text) that turns the feature on, named by its manifest.
fn manifest_problems(all: &[(String, String)]) -> Vec<String> {
    all.iter()
        .flat_map(|(m, t)| turned_on(t).into_iter().map(move |l| format!("{m}: {l}")))
        .collect()
}

#[test]
fn no_manifest_turns_the_relay_root_option_on_for_a_shipped_build() {
    let all = files("Cargo.toml");
    let naming = all
        .iter()
        .filter(|(_, t)| t.contains("local-relay-ca"))
        .count();
    assert!(
        naming >= 2,
        "the scan reads the manifests that define and pass the feature (found {naming})"
    );
    let bad = manifest_problems(&all);
    assert!(
        bad.is_empty(),
        "RULE local-relay-ca: a shipped build would trust a run's own relay root. FIX: name the feature only in \
         [features] (never `default`) and in dev-dependencies.\n{bad:#?}"
    );
}

#[test]
fn the_manifest_scan_finds_a_planted_feature() {
    for planted in [
        "[dependencies]\nseq-peer = { path = \"x\", features = [\"local-relay-ca\"] }\n",
        "[target.'cfg(unix)'.dependencies.seq-shell]\nfeatures = [\"local-relay-ca\"]\n",
        "[features]\ndefault = [\n  \"terminal\",\n  \"local-relay-ca\",\n]\n",
    ] {
        assert_eq!(turned_on(planted).len(), 1, "{planted}");
    }
    // A patch or a replacement stands in for the package itself, so its table is a dependency table too.
    for planted in [
        "[patch.crates-io]\nseq-peer = { path = \"x\", features = [\"local-relay-ca\"] }\n",
        "[patch.'https://example.com/seq.git'.seq-peer]\npath = \"x\"\nfeatures = [\"local-relay-ca\"]\n",
        "[replace]\n\"seq-peer:0.1.0\" = { path = \"x\", features = [\"local-relay-ca\"] }\n",
    ] {
        assert_eq!(turned_on(planted).len(), 1, "{planted}");
    }
    for kept in [
        "[features]\nlocal-relay-ca = [\"nova-data/local-relay-ca\"]\ndefault = [\"terminal\"]\n",
        "[dev-dependencies]\nseq-peer = { path = \"x\", features = [\"local-relay-ca\"] }\n",
        "[dependencies]\n# seq-peer's local-relay-ca stays out\n",
    ] {
        assert!(turned_on(kept).is_empty(), "{kept}");
    }
}

/// Exercise Git discovery outside the workspace without depending on any particular tool shipping.
#[test]
fn the_manifest_scan_reads_every_manifest_in_the_repository() {
    let dir = std::env::temp_dir().join(format!("seq-guard-manifests-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let git = |args: &[&str]| assert!(git_in(&dir).args(args).status().unwrap().success());
    git(&["init", "-q"]);
    let probe = "tools/standalone/Cargo.toml";
    let path = dir.join(probe);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[workspace]\n").unwrap();
    let clean = files_in(&dir, "Cargo.toml");
    std::fs::write(
        &path,
        "[dependencies.seq-peer]\npath = \"x\"\nfeatures = [\"local-relay-ca\"]\n",
    )
    .unwrap();
    git(&["add", "--", probe]);
    let planted = files_in(&dir, "Cargo.toml");
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(clean, [(probe.to_string(), "[workspace]\n".to_string())]);
    assert!(manifest_problems(&clean).is_empty());
    let bad = manifest_problems(&planted);
    assert_eq!(bad.len(), 1);
    assert!(bad[0].starts_with(&format!("{probe}: ")), "{bad:?}");
}

/// Tables of a profile that builds like a release (`release`, `bench`, or one that inherits from either, at any
/// depth), with their per-package tables, that turn debug assertions on.
fn release_debug_assertions(text: &str) -> Vec<String> {
    let mut inherits: HashMap<String, String> = HashMap::from([("bench".into(), "release".into())]);
    let mut on = vec![];
    let mut table = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            table = t.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        let Some(name) = table.strip_prefix("profile.") else {
            continue;
        };
        let profile = name.split('.').next().unwrap_or(name).to_string();
        let kv: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        if let Some(parent) = kv.strip_prefix("inherits=") {
            inherits.insert(profile.clone(), parent.trim_matches('"').to_string());
        }
        if kv.starts_with("debug-assertions=true") {
            on.push((profile, table.clone()));
        }
    }
    let release_like = |p: &str| {
        let mut p = p.to_string();
        for _ in 0..8 {
            if p == "release" {
                return true;
            }
            match inherits.get(&p) {
                Some(parent) => p = parent.clone(),
                None => return false,
            }
        }
        false
    };
    on.into_iter()
        .filter(|(p, _)| release_like(p))
        .map(|(_, t)| t)
        .collect()
}

#[test]
fn no_release_like_profile_turns_debug_assertions_on() {
    for (file, text) in files("Cargo.toml")
        .into_iter()
        .chain(files(".cargo/config.toml"))
    {
        let bad = release_debug_assertions(&text);
        assert!(
            bad.is_empty(),
            "RULE local-relay-ca: {file} turns debug assertions on in a release-like profile {bad:?}, so the \
             debug-only gates of seq-peer's `local-relay-ca` would let it into a release build."
        );
    }
    for planted in [
        "[profile.release]\ndebug-assertions = true\n",
        "[profile.render]\ninherits = \"release\"\n[profile.render.package.seq-peer]\ndebug-assertions = true\n",
        "[profile.dist]\ninherits = \"bench\"\ndebug-assertions=true\n",
    ] {
        assert_eq!(release_debug_assertions(planted).len(), 1, "{planted}");
    }
    for kept in [
        "[profile.dev]\ndebug-assertions = true\n",
        "[profile.release]\ndebug-assertions = false\n",
        "[profile.check]\ninherits = \"dev\"\ndebug-assertions = true\n",
    ] {
        assert!(release_debug_assertions(kept).is_empty(), "{kept}");
    }
}
