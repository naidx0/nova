//! ToS guard: this crate must never read plan credentials.
use std::path::{Path, PathBuf};

fn rust_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some("node_modules" | "target" | ".git" | "gen")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_credential_reads_in_source() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../seq-providers/src");
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let s = std::fs::read_to_string(&p).unwrap();
        for bad in [
            ".credentials.json",
            "auth.json",
            "Claude Code-credentials",
            "keychain",
        ] {
            assert!(!s.contains(bad), "{} mentions {bad}", p.display());
        }
    }
}

/// Cross-agent failover moves a thread to a different provider only. The code that does it must not
/// be able to switch, pin or create accounts, or open files: account changes stay manual.
#[test]
fn failover_never_touches_accounts_or_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for f in [
        "crates/seq-providers/src/failover.rs",
        "crates/core/src/failover.rs",
    ] {
        let s = std::fs::read_to_string(root.join(f)).unwrap();
        for bad in [
            "switch_thread",
            "pin_thread",
            "Accounts::",
            "fs::",
            "File::open",
            ".credentials.json",
            "auth.json",
        ] {
            assert!(!s.contains(bad), "{f} mentions {bad}");
        }
    }
    // The app side only reads: thread pins and account status, never switch or add. The live engine is live.rs and
    // its modules under live/, its tests left out (the files a `#[cfg(test)] mod` declares, and test items).
    let mut live = vec![root.join("crates/seq-shell/src/live.rs")];
    rust_files(&root.join("crates/seq-shell/src/live"), &mut live);
    let src: std::collections::BTreeMap<String, String> = live
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, std::fs::read_to_string(p).unwrap())
        })
        .collect();
    let test = crate::guards::test_only_files(&src);
    assert!(
        test.contains("crates/seq-shell/src/live/tests.rs"),
        "live's tests are not told apart"
    );
    let product: Vec<(&String, String)> = src
        .iter()
        .filter(|(p, _)| !test.contains(*p))
        .map(|(p, t)| {
            (
                p,
                crate::guards::cut_test_items(&crate::guards::test_cfgs_as_one(t)).0,
            )
        })
        .collect();
    assert!(
        product.len() > 5 && product.iter().any(|(p, _)| p.ends_with("live/failover.rs")),
        "the live engine's modules are not being read: {:?}",
        product.iter().map(|(p, _)| p).collect::<Vec<_>>()
    );
    for (f, code) in &product {
        for bad in ["switch_thread", "pin_thread", ".add(", "login("] {
            assert!(!code.contains(bad), "{f} mentions {bad}");
        }
    }
}

/// #559: `gh` answers "signed in" by its exit code (`status`); its `token` verb prints the token
/// itself, so no source may pass those words to gh: not the argv pair in any file, and never the
/// phrase in a source file that names the CLI.
#[test]
fn gh_is_never_asked_for_its_token() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for dir in ["crates", "app"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut hits = vec![];
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file holds the words itself, as test data.
        if rel == "crates/seq-guards/tests/tos_lint.rs" {
            continue;
        }
        let s = std::fs::read_to_string(&f).unwrap();
        // The argv pair in any spelling: ["auth", "token"], "auth".into(), "token".into(),
        // .arg("auth").arg("token"). Only gh takes that argv, so it flags in every file.
        for (pos, _) in s.match_indices("\"auth\"") {
            if s[pos + 6..(pos + 30).min(s.len())].contains("\"token\"") {
                hits.push(format!("{rel}: the argv pair reaches gh near byte {pos}"));
            }
        }
        // The phrase (one arg, a shell string): in production source that names the CLI. Tests and
        // this guard may name the words for what they are, so only src trees are read here.
        if rel.contains("/src/") && s.contains("\"gh\"") && s.contains("auth token") {
            hits.push(format!("{rel}: names gh and has the phrase"));
        }
    }
    assert!(
        hits.is_empty(),
        "gh is asked for its token where it must only be asked its status:\n{}",
        hits.join("\n")
    );
}

/// The one exception to the ToS guard, approved by the maintainer: Antigravity's plan limits, ported from T3 Code's
/// `antigravityUsageLimits.ts`, need the Google sign-in the `agy` CLI saved: its ACP `acp_token.json`, its
/// `antigravity-oauth-token` file, or, only after the person presses "Use my Antigravity sign-in", its macOS keychain
/// entry. The token is held in memory for one probe and sent only to Google's own hosts (the quota service and the
/// OAuth token and userinfo endpoints). That read lives in `crates/seq-shell/src/antigravity_limits.rs` and nowhere
/// else: every other production source is still barred from it. Gemini CLI's quota (Usage slice 5) reads its
/// `oauth_creds.json` access token the same way, in the same module, sent only to Code Assist; that file name stays
/// off the list below because other code checks only that it exists (a sign-in marker), never opening it.
#[test]
fn the_antigravity_sign_in_is_read_only_in_its_limits_module() {
    const EXCEPTION: &str = "crates/seq-shell/src/antigravity_limits.rs";
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for dir in ["crates", "app"] {
        rust_files(&root.join(dir), &mut files);
    }
    let reads = [
        "find-generic-password",
        "acp_token.json",
        "antigravity-oauth-token",
    ];
    let mut hits = vec![];
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == EXCEPTION || rel.starts_with("crates/seq-guards/") || !rel.contains("/src/") {
            continue;
        }
        // The whole file, tests too: code placed after a test module is still shipped.
        let s = std::fs::read_to_string(f).unwrap();
        for r in reads {
            // seq-vault's own guard lists the keychain verb among the calls it bans.
            if rel == "crates/seq-vault/src/lib.rs" && r == "find-generic-password" {
                continue;
            }
            if s.contains(r) {
                hits.push(format!("{rel}: {r}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "a CLI sign-in read outside {EXCEPTION}:\n{}",
        hits.join("\n")
    );
    // The exception is live: the module holds each read, so a moved read cannot leave a stale pass behind.
    let module = std::fs::read_to_string(root.join(EXCEPTION)).unwrap();
    for r in reads {
        assert!(module.contains(r), "{EXCEPTION} no longer holds {r}");
    }
}
