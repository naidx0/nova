//! The OS credential store is reached only through seq-vault's isolation switch (docs/VERIFICATION.md, "Secrets in a
//! debug profile"). A run with a debug profile (`SEQUENCE_DEBUG_PROFILE`: scripts/drive.mjs, `verify real`, the app's
//! debug hook, and every seqd such an app starts) keeps its secrets in a test-only file store inside the profile; the
//! switch (`seq_vault::default_store`) picks the OS store only without that signal. These checks keep code from going
//! around it:
//! 1. The OS credential APIs (Credential Manager, Keychain, Secret Service, and the tools and packages that wrap them)
//!    are named only inside seq-vault's `mod os` blocks and in its manifest, across every source, script and manifest.
//! 2. In seq-vault the OS store is private, only its own `Store` impl calls `os::*`, and it is built in one place: the
//!    switch, `default_store`.
//! 3. No other crate names the OS store.
//! 4. Tests never reach the person's store: a test that has seqd keep a key sets a debug profile, and no test calls the
//!    environment-switched entry points (they pick the OS store when no profile is set).
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Names only an OS credential store call, binding or tool contains. Whole identifiers, so prose ("Credential Manager",
/// "keyring") is not a hit.
const OS_API: &[&str] = &[
    "CredWriteW",
    "CredReadW",
    "CredDeleteW",
    "CredEnumerateW",
    "CredWriteA",
    "CredReadA",
    "CredDeleteA",
    "CredEnumerateA",
    "Win32_Security_Credentials",
    "Windows.Security.Credentials",
    "PasswordVault",
    "security_framework::passwords",
    "security-framework",
    "set_generic_password",
    "delete_generic_password",
    "SecItemAdd",
    "SecItemUpdate",
    "SecItemDelete",
    "dbus_secret_service",
    "dbus-secret-service",
    "keyring::",
    "keytar",
    "cmdkey",
    "secret-tool",
    "add-generic-password",
    "delete-generic-password",
    "StoredCredential",
];

/// The entry points that read the environment to pick a store: called from a test without a profile, they pick the
/// person's OS store.
const SWITCHED: &[&str] = &[
    "seq_vault::load(",
    "seq_vault::store(",
    "seq_vault::connector_load(",
    "seq_vault::connector_store(",
    "seq_vault::connector_delete(",
    "seq_vault::default_store(",
];

const VAULT_SRC: &str = "crates/seq-vault/src/lib.rs";
/// The Keychain probe (CONTRIBUTING.md) and its test name the Keychain's entry points to intercept them: each call is
/// answered in their place and never reaches the store. Exempt from rule 1 only while the probe interposes.
const PROBE: &[&str] = &[
    "scripts/keychain-probe.mjs",
    "scripts/keychain-probe.test.mjs",
];
const INTERPOSE: &str = "__DATA,__interpose";
/// The maintainer's one command that keeps Nova's release key in the login keychain (docs/SIGNING.md), and its test,
/// which hands it a stand-in tool. It is run by hand, never by the app or a debug-profile run, so it is exempt from
/// rule 1 for its one call only, and only while it calls the tool by absolute path and reads no environment.
const RELEASE_KEY: &[&str] = &["scripts/release-key.mjs", "scripts/release-key.test.mjs"];
const RELEASE_KEY_CALL: &str = "add-generic-password";
/// The maintainer's reader of Nova's release key on Windows (docs/SIGNING.md), run by hand through scripts/release.mjs,
/// never by the app or a debug-profile run. It is exempt from rule 1 for its one read only (a write or a delete there is
/// still a hit), and only while release.mjs runs it with Windows PowerShell by absolute path.
const RELEASE_CRED: &str = "scripts/release-cred.ps1";
const RELEASE_CRED_CALL: &str = "CredReadW";
const VAULT_MANIFEST: &str = "crates/seq-vault/Cargo.toml";
const SCAN: &[&str] = &[
    "crates",
    "app/src-tauri",
    "app/ui/src",
    "app/ui/scripts",
    "app/ui/tests",
    "app/ui/package.json",
    "scripts",
    "tools",
    "tests",
];
/// Build output, dependencies, generated schemas, the sidecar copy, and this crate (its lists name what it bans).
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "gen",
    ".git",
    "binaries",
    "seq-guards",
];
const CODE: &[&str] = &[
    "rs", "toml", "mjs", "js", "cjs", "ts", "tsx", "ps1", "psm1", "sh", "py", "cmd", "bat",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_file() {
        out.push(p.to_path_buf());
        return;
    }
    let Ok(rd) = std::fs::read_dir(p) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) {
                walk(&path, out);
            }
        } else {
            let ext = path.extension().and_then(|x| x.to_str());
            // Files with no extension are the fake binaries (scripts).
            if ext.is_none_or(|x| CODE.contains(&x)) || name == "package.json" {
                out.push(path);
            }
        }
    }
}

/// Every source, script and manifest the rules cover: (path relative to the root with `/`, text).
fn sources() -> Vec<(String, String)> {
    let r = root();
    let mut files = vec![];
    for s in SCAN {
        walk(&r.join(s), &mut files);
    }
    files
        .into_iter()
        .filter_map(|p| {
            let text = String::from_utf8_lossy(&std::fs::read(&p).ok()?).into_owned();
            let rel = p
                .strip_prefix(&r)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            Some((rel, text))
        })
        .collect()
}

/// The text with whole-line comments blanked (same length, same lines): `//` everywhere, `#` outside Rust.
fn code(text: &str, rust: bool) -> String {
    text.split_inclusive('\n')
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("//") || (!rust && t.starts_with('#')) {
                l.chars()
                    .map(|c| if c == '\n' || c == '\r' { c } else { ' ' })
                    .collect()
            } else {
                l.to_string()
            }
        })
        .collect()
}

/// Everything before the first test module (all of it when there is none).
fn production(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap_or(text)
}

/// The braces of the block opened by the first `{` at or after `from` (naive counting: the guarded code has no
/// unbalanced brace in a string).
fn block(text: &str, from: usize) -> Option<Range<usize>> {
    let open = from + text[from..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open..open + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The blocks that follow each `head` in `text`.
fn blocks(text: &str, head: &str) -> Vec<Range<usize>> {
    text.match_indices(head)
        .filter_map(|(i, _)| block(text, i))
        .collect()
}

/// OS API names in `text` that are not inside one of `allowed`: (name, byte offset).
fn os_calls_outside(text: &str, allowed: &[Range<usize>]) -> Vec<(&'static str, usize)> {
    let mut out = vec![];
    for api in OS_API {
        for (i, _) in text.match_indices(api) {
            if !allowed.iter().any(|r| r.contains(&i)) {
                out.push((*api, i));
            }
        }
    }
    out
}

/// Rule 1 for one file: the OS API names it uses where it may not.
fn os_api_violations(rel: &str, text: &str) -> Vec<&'static str> {
    if rel == VAULT_MANIFEST || PROBE.contains(&rel) {
        return vec![];
    }
    let c = code(text, rel.ends_with(".rs"));
    let allowed = if rel == VAULT_SRC {
        blocks(&c, "mod os {")
    } else {
        vec![]
    };
    os_calls_outside(&c, &allowed)
        .into_iter()
        .map(|(a, _)| a)
        .filter(|a| !(RELEASE_KEY.contains(&rel) && *a == RELEASE_KEY_CALL))
        .filter(|a| !(rel == RELEASE_CRED && *a == RELEASE_CRED_CALL))
        .collect()
}

/// Rule 2: what is wrong with seq-vault's OS store and its switch, in the production part of its source.
fn switch_problems(src: &str) -> Vec<String> {
    let c = code(production(src), true);
    let mut out = vec![];
    if c.contains("pub struct OsStore") {
        out.push("OsStore is public: code outside seq-vault could skip the switch".into());
    }
    if !c.contains("struct OsStore;") {
        out.push("no OsStore found: is the scan reading the right file?".into());
    }
    let imp = blocks(&c, "impl Store for OsStore");
    if imp.len() != 1 {
        out.push(format!("{} `impl Store for OsStore` blocks", imp.len()));
    }
    for call in ["os::get(", "os::put(", "os::delete("] {
        for (i, _) in c.match_indices(call) {
            if !imp.iter().any(|r| r.contains(&i)) {
                out.push(format!("{call} outside the OS store's own impl"));
            }
        }
    }
    let switch = blocks(&c, "pub fn default_store(");
    let mut built = 0;
    for (i, _) in c.match_indices("OsStore") {
        let line_start = c[..i].rfind('\n').map_or(0, |n| n + 1);
        let line = &c[line_start..c[i..].find('\n').map_or(c.len(), |n| i + n)];
        if line.contains("struct OsStore;") || line.contains("impl Store for OsStore") {
            continue;
        }
        if switch.iter().any(|r| r.contains(&i)) {
            built += 1;
        } else {
            out.push(format!("OsStore used outside the switch: {}", line.trim()));
        }
    }
    if built != 1 {
        out.push(format!(
            "the switch (`pub fn default_store`) builds the OS store {built} times, not once"
        ));
    }
    out
}

/// Rule 3: a file outside seq-vault that names the OS store.
fn names_os_store(rel: &str, text: &str) -> bool {
    !rel.starts_with("crates/seq-vault/") && code(text, rel.ends_with(".rs")).contains("OsStore")
}

fn is_test_file(rel: &str) -> bool {
    rel.ends_with(".rs") && rel.contains("/tests/")
}

/// Rule 4a: a test that has seqd keep a key (an endpoint key on stdin) without a debug profile.
fn key_test_without_profile(rel: &str, text: &str) -> bool {
    is_test_file(rel)
        && (text.contains("--key-stdin") || text.contains("add-endpoint"))
        && !text.contains("SEQUENCE_DEBUG_PROFILE")
}

/// Rule 4b: calls of the environment-switched entry points in test code (a test file, or a source's test module).
/// A name inside a string (a scan's own pattern) is not a call.
fn switched_calls_in_tests(rel: &str, text: &str) -> Vec<&'static str> {
    if !rel.ends_with(".rs") || rel.starts_with("crates/seq-vault/") {
        return vec![];
    }
    let tests = if is_test_file(rel) {
        text
    } else {
        match text.find("#[cfg(test)]") {
            Some(i) => &text[i..],
            None => return vec![],
        }
    };
    let c = code(tests, true);
    SWITCHED
        .iter()
        .copied()
        .filter(|s| c.match_indices(s).any(|(i, _)| !c[..i].ends_with('"')))
        .collect()
}

#[test]
fn os_credential_apis_are_named_only_in_seq_vaults_os_module() {
    let src = sources();
    assert!(
        src.len() > 300,
        "only {} files scanned: is the root right?",
        src.len()
    );
    let mut hits = vec![];
    for (rel, text) in &src {
        for api in os_api_violations(rel, text) {
            hits.push(format!("{rel}: {api}"));
        }
    }
    assert!(
        hits.is_empty(),
        "OS credential API outside seq-vault's `mod os`: {hits:?}"
    );
    // The scan sees the real calls: they are in the allowed blocks of seq-vault.
    let (_, vault) = src
        .iter()
        .find(|(r, _)| r == VAULT_SRC)
        .expect("seq-vault source scanned");
    let c = code(vault, true);
    let os = blocks(&c, "mod os {");
    assert!(!os.is_empty(), "no `mod os` block found in {VAULT_SRC}");
    for api in [
        "CredWriteW",
        "CredReadW",
        "CredDeleteW",
        "set_generic_password",
        "dbus_secret_service",
    ] {
        let at: Vec<usize> = c.match_indices(api).map(|(i, _)| i).collect();
        assert!(
            !at.is_empty() && at.iter().all(|i| os.iter().any(|r| r.contains(i))),
            "{api}: expected inside `mod os`, at {at:?}"
        );
    }
}

/// The probe's exemption holds only while it intercepts (its interposer swaps the entry points), and covers no other file.
#[test]
fn the_keychain_probe_intercepts_and_its_exemption_is_its_own() {
    let probe = std::fs::read_to_string(root().join(PROBE[0])).expect("the Keychain probe");
    assert!(
        probe.contains(INTERPOSE),
        "{}: no interposer, so no exemption",
        PROBE[0]
    );
    assert_eq!(
        os_api_violations("scripts/other.mjs", "SecItemDelete(q)"),
        ["SecItemDelete"]
    );
    assert!(os_api_violations(PROBE[0], "SecItemDelete(q)").is_empty());
}

#[test]
fn the_release_key_script_is_exempt_for_its_one_call_only() {
    let script =
        std::fs::read_to_string(root().join(RELEASE_KEY[0])).expect("the release key script");
    assert!(
        script.contains("\"/usr/bin/security\"") && !script.contains("process.env"),
        "{}: not by absolute path, or it reads the environment, so no exemption",
        RELEASE_KEY[0]
    );
    let call = "spawnSync(tool, [\"-i\"], { input: \"add-generic-password -a a -s s\" })";
    assert_eq!(
        os_api_violations("scripts/other.mjs", call),
        [RELEASE_KEY_CALL]
    );
    assert!(os_api_violations(RELEASE_KEY[0], call).is_empty());
    assert_eq!(
        os_api_violations(RELEASE_KEY[0], "run(\"delete-generic-password\")"),
        ["delete-generic-password"]
    );
}

#[test]
fn the_release_credential_reader_is_exempt_for_its_one_read_only() {
    let release =
        std::fs::read_to_string(root().join("scripts/release.mjs")).expect("the release script");
    assert!(
        release.contains("\"WindowsPowerShell\", \"v1.0\", \"powershell.exe\"")
            && release.contains("\"release-cred.ps1\""),
        "scripts/release.mjs: does not run {RELEASE_CRED} with Windows PowerShell by absolute path, so no exemption"
    );
    let reader =
        std::fs::read_to_string(root().join(RELEASE_CRED)).expect("the release key reader");
    assert!(
        reader.contains(RELEASE_CRED_CALL),
        "{RELEASE_CRED} no longer reads with {RELEASE_CRED_CALL}: drop the exemption"
    );
    let read = "[DllImport(\"advapi32.dll\", EntryPoint = \"CredReadW\")]";
    assert_eq!(
        os_api_violations("scripts/other.ps1", read),
        [RELEASE_CRED_CALL]
    );
    assert!(os_api_violations(RELEASE_CRED, read).is_empty());
    assert_eq!(
        os_api_violations(
            RELEASE_CRED,
            "[DllImport(\"advapi32.dll\", EntryPoint = \"CredWriteW\")]"
        ),
        ["CredWriteW"]
    );
}

#[test]
fn the_os_store_is_private_and_built_only_by_the_switch() {
    let src = std::fs::read_to_string(root().join(VAULT_SRC)).unwrap();
    let problems = switch_problems(&src);
    assert!(problems.is_empty(), "{VAULT_SRC}: {problems:#?}");
}

#[test]
fn no_other_crate_names_the_os_store() {
    let hits: Vec<String> = sources()
        .into_iter()
        .filter(|(rel, text)| names_os_store(rel, text))
        .map(|(rel, _)| rel)
        .collect();
    assert!(
        hits.is_empty(),
        "these name seq_vault's OS store; use seq_vault::default_store() (the switch) instead: {hits:?}"
    );
}

#[test]
fn tests_never_reach_the_persons_credential_store() {
    let src = sources();
    let tests = src.iter().filter(|(rel, _)| is_test_file(rel)).count();
    assert!(tests > 20, "only {tests} test files scanned");
    let mut hits = vec![];
    for (rel, text) in &src {
        if key_test_without_profile(rel, text) {
            hits.push(format!(
                "{rel}: has seqd keep a key without SEQUENCE_DEBUG_PROFILE (it would land in the real store)"
            ));
        }
        for s in switched_calls_in_tests(rel, text) {
            hits.push(format!(
                "{rel}: test calls {s} (picks the real store without a profile; use the *_in/*_from form with a MemStore)"
            ));
        }
    }
    assert!(hits.is_empty(), "{hits:#?}");
}

/// Each rule finds a planted violation (positive control) and passes its clean twin (negative control).
#[test]
fn controls_every_rule_finds_a_planted_violation() {
    // Rule 1: a call outside `mod os`, in another file, in a script and in a manifest; a comment and prose are not.
    let lib = "mod os {\n    fn put() { unsafe { CredWriteW(&c, 0) } }\n}\nfn sneak() { unsafe { CredReadW(t, 1, None, &mut c) } }\n";
    assert_eq!(os_api_violations(VAULT_SRC, lib), ["CredReadW"]);
    assert_eq!(
        os_api_violations(
            "crates/x/src/a.rs",
            "fn f() { unsafe { CredWriteW(&c, 0) } }"
        ),
        ["CredWriteW"]
    );
    assert_eq!(
        os_api_violations("scripts/x.mjs", "spawnSync(\"cmdkey\", [\"/list\"]);"),
        ["cmdkey"]
    );
    assert_eq!(
        os_api_violations(
            "app/src-tauri/Cargo.toml",
            "windows = { features = [\"Win32_Security_Credentials\"] }"
        ),
        ["Win32_Security_Credentials"]
    );
    assert!(os_api_violations(
        "crates/x/src/a.rs",
        "/// Calls CredWriteW through seq-vault.\nfn f() {}"
    )
    .is_empty());
    assert!(os_api_violations(
        "app/ui/src/a.ts",
        "const s = \"Windows Credential Manager\";"
    )
    .is_empty());
    assert!(os_api_violations(
        VAULT_MANIFEST,
        "windows = { features = [\"Win32_Security_Credentials\"] }"
    )
    .is_empty());

    // Rule 2: a public OS store, a direct `os::put` and a second construction are found; the switch alone is clean.
    let good = "struct OsStore;\nimpl Store for OsStore {\n    fn put(&self) { os::put(n) }\n}\npub fn default_store() -> Box<dyn Store> {\n    Box::new(Switch::new(backend(), OsStore))\n}\n";
    assert_eq!(switch_problems(good), Vec::<String>::new());
    let public = good.replace("struct OsStore;", "pub struct OsStore;");
    assert_eq!(
        switch_problems(&public).len(),
        1,
        "{:?}",
        switch_problems(&public)
    );
    let direct = format!("{good}pub fn store(l: &str) {{ store_in(&OsStore, l) }}\n");
    assert_eq!(
        switch_problems(&direct).len(),
        1,
        "{:?}",
        switch_problems(&direct)
    );
    let raw = format!("{good}pub fn sneak() {{ os::put(n) }}\n");
    assert_eq!(
        switch_problems(&raw).len(),
        1,
        "{:?}",
        switch_problems(&raw)
    );
    // The test module is not production: a test may name the OS store in a string.
    assert!(switch_problems(&format!(
        "{good}#[cfg(test)]\nmod tests {{ const X: &str = \"store_in(&OsStore\"; }}"
    ))
    .is_empty());

    // Rule 3.
    assert!(names_os_store(
        "crates/seq-accounts/src/lib.rs",
        "store: Box::new(seq_vault::OsStore),"
    ));
    assert!(!names_os_store(
        "crates/seq-accounts/src/lib.rs",
        "store: seq_vault::default_store(),"
    ));
    assert!(!names_os_store(
        "crates/seq-vault/src/lib.rs",
        "struct OsStore;"
    ));

    // Rule 4a.
    let t = "crates/daemon/tests/x.rs";
    assert!(key_test_without_profile(
        t,
        "seqd(&[\"add-endpoint\", \"claude\", \"--key-stdin\"])"
    ));
    assert!(!key_test_without_profile(
        t,
        "c.env(\"SEQUENCE_DEBUG_PROFILE\", &p); seqd(&[\"add-endpoint\", \"--key-stdin\"])"
    ));
    assert!(!key_test_without_profile(
        "crates/daemon/src/cli.rs",
        "\"--key-stdin\""
    ));

    // Rule 4b: a call in a test module or a test file; a pattern in a string and production code are not.
    assert_eq!(
        switched_calls_in_tests("app/src-tauri/src/a.rs", "fn p() { seq_vault::store(l, s) }\n#[cfg(test)]\nmod tests { fn t() { seq_vault::connector_store(\"c\", \"K\", \"v\").unwrap(); } }"),
        ["seq_vault::connector_store("]
    );
    assert_eq!(
        switched_calls_in_tests(t, "let s = seq_vault::default_store();"),
        ["seq_vault::default_store("]
    );
    assert!(switched_calls_in_tests("app/src-tauri/src/a.rs", "#[cfg(test)]\nmod tests { fn t() { assert_eq!(b.matches(\"seq_vault::load(label)\").count(), 1); } }").is_empty());
    assert!(switched_calls_in_tests(
        "app/src-tauri/src/a.rs",
        "fn p() { seq_vault::store(l, s) }"
    )
    .is_empty());
}

/// The member manifests of both workspaces: (package name, repo-relative path, text).
fn manifests() -> Vec<(String, String, String)> {
    let r = root();
    let mut out = vec![];
    for dir in ["crates"] {
        let Ok(rd) = std::fs::read_dir(r.join(dir)) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path().join("Cargo.toml");
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            if let Some(name) = package_name(&text) {
                let rel = format!("{dir}/{}/Cargo.toml", e.file_name().to_string_lossy());
                out.push((name, rel, text));
            }
        }
    }
    out
}

fn package_name(manifest: &str) -> Option<String> {
    let pkg = manifest.split("[package]").nth(1)?;
    let line = pkg.lines().find(|l| l.trim_start().starts_with("name"))?;
    Some(line.split('"').nth(1)?.to_string())
}

/// The dependency names in `manifest`'s sections whose header ends with `section` (`dependencies` takes
/// `[dependencies]` and `[target.'cfg(..)'.dependencies]`, never dev or build ones): (name, its line).
fn deps<'a>(manifest: &'a str, section: &str) -> Vec<(String, &'a str)> {
    let mut on = false;
    let mut out = vec![];
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            let head = t.trim_matches(|c| c == '[' || c == ']');
            on = head == section || head.ends_with(&format!(".{section}"));
            continue;
        }
        if on && !t.starts_with('#') {
            let name: String = t
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !name.is_empty() {
                out.push((name, line));
            }
        }
    }
    out
}

/// Rule 5: the packages that link seq-vault, directly or through another member, derived from the manifests.
fn vault_linkers(manifests: &[(String, String, String)]) -> Vec<String> {
    let mut linked = std::collections::BTreeSet::from(["seq-vault".to_string()]);
    loop {
        let before = linked.len();
        for (name, _, text) in manifests {
            if deps(text, "dependencies")
                .iter()
                .any(|(d, _)| linked.contains(d))
            {
                linked.insert(name.clone());
            }
        }
        if linked.len() == before {
            break;
        }
    }
    linked.remove("seq-vault");
    linked.into_iter().collect()
}

/// Rule 5: the packages whose test builds link seq-vault: the linkers, and every package that reaches seq-vault or a
/// linker only through its dev-dependencies. Cargo never turns on a dependency's own dev-dependencies, so such a package's
/// tests get seq-vault without the switch unless it switches it on itself.
fn test_linkers(manifests: &[(String, String, String)]) -> Vec<String> {
    let mut linked = vault_linkers(manifests);
    let reach: std::collections::BTreeSet<String> = linked
        .iter()
        .cloned()
        .chain(["seq-vault".to_string()])
        .collect();
    for (name, _, text) in manifests {
        if name != "seq-vault"
            && !linked.contains(name)
            && deps(text, "dev-dependencies")
                .iter()
                .any(|(d, _)| reach.contains(d))
        {
            linked.push(name.clone());
        }
    }
    linked.sort();
    linked
}

/// Rule 5: the lines of `manifest` that switch seq-vault's `testing` on anywhere but a dev-dependency: a normal or build
/// dependency (a plain debug run of the app would keep its secrets in a throwaway store), a `[features]` entry, or a
/// workspace dependency every member inherits.
fn testing_outside_dev(manifest: &str) -> Vec<String> {
    let mut head = String::new();
    let mut out = vec![];
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') {
            head = t.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        let dev = head == "dev-dependencies"
            || head.ends_with(".dev-dependencies")
            || head.contains("dev-dependencies.");
        let vault_table = head.ends_with("dependencies.seq-vault");
        let names_vault = t.starts_with("seq-vault") || vault_table;
        if t.contains("seq-vault/testing")
            || (!dev && names_vault && head.contains("dependencies") && t.contains("\"testing\""))
        {
            out.push(format!("[{head}] {t}"));
        }
    }
    out
}

/// Rule 5: a manifest whose dev-dependencies switch seq-vault's `testing` on.
fn switches_testing_on(manifest: &str) -> bool {
    deps(manifest, "dev-dependencies")
        .iter()
        .any(|(d, line)| d == "seq-vault" && line.contains("\"testing\""))
}

/// Every package that links seq-vault turns its test switch on for its own tests, so no test binary of either workspace
/// keeps a secret in the OS credential store (src/test_switch.rs in seq-vault).
#[test]
fn every_crate_that_links_the_vault_tests_on_the_throwaway_store() {
    let m = manifests();
    let linkers = test_linkers(&m);
    for known in ["seq-accounts", "seq-shell", "sequence-daemon", "seq-bridge"] {
        assert!(
            linkers.iter().any(|l| l == known),
            "{known} not found among {linkers:?}: is the scan reading the right manifests?"
        );
    }
    let missing: Vec<&String> = m
        .iter()
        .filter(|(name, _, text)| linkers.contains(name) && !switches_testing_on(text))
        .map(|(_, rel, _)| rel)
        .collect();
    assert!(
        missing.is_empty(),
        "these link seq-vault but their tests could reach the OS credential store; add to [dev-dependencies]: seq-vault = {{ path = \"..\", features = [\"testing\"] }}: {missing:?}"
    );
    // The switch only ever from a dev-dependency: the members and both workspace manifests.
    let r = root();
    let mut all: Vec<(String, String)> = m
        .iter()
        .map(|(_, rel, t)| (rel.clone(), t.clone()))
        .collect();
    let ws = "Cargo.toml";
    all.push((ws.to_string(), std::fs::read_to_string(r.join(ws)).unwrap()));
    let outside: Vec<String> = all
        .iter()
        .flat_map(|(rel, t)| {
            testing_outside_dev(t)
                .into_iter()
                .map(move |l| format!("{rel}: {l}"))
        })
        .collect();
    assert!(
        outside.is_empty(),
        "seq-vault's test switch is only for tests (a dev-dependency); outside one it puts a normal run on a throwaway store: {outside:?}"
    );
    // seq-vault's own integration tests would build the library without `cfg(test)` and without the feature.
    assert!(
        !r.join("crates/seq-vault/tests").exists(),
        "crates/seq-vault/tests/ would test seq-vault without its test switch: give it `required-features = [\"testing\"]` and update this rule"
    );
}

/// Rule 5's controls: a member that links seq-vault through another one is found, a dev-only or build-only use is not a
/// link, and only a dev-dependency with `testing` counts as switched on.
#[test]
fn controls_rule_5_derives_the_linkers_and_wants_the_switch() {
    let m = |name: &str, text: &str| {
        (
            name.to_string(),
            format!("{name}/Cargo.toml"),
            text.to_string(),
        )
    };
    let set = [
        m("a", "[package]\nname = \"a\"\n[dependencies]\nseq-vault = { path = \"x\" }\n"),
        m("b", "[package]\nname = \"b\"\n[target.'cfg(unix)'.dependencies]\na.workspace = true\n"),
        m("c", "[package]\nname = \"c\"\n[dev-dependencies]\nb = { path = \"b\" }\n[build-dependencies]\na = \"1\"\n"),
        m("d", "[package]\nname = \"d\"\n[dependencies]\n# seq-vault = { path = \"x\" }\nserde = \"1\"\n"),
    ];
    assert_eq!(vault_linkers(&set), ["a", "b"]);
    assert_eq!(
        test_linkers(&set),
        ["a", "b", "c"],
        "c's tests link seq-vault through its dev-dependency on b, which never turns on b's dev-dependencies"
    );
    let dev_direct = [m(
        "e",
        "[package]\nname = \"e\"\n[dev-dependencies]\nseq-vault = { path = \"x\" }\n",
    )];
    assert_eq!(test_linkers(&dev_direct), ["e"]);
    assert!(switches_testing_on(
        "[dev-dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n"
    ));
    assert!(!switches_testing_on(
        "[dev-dependencies]\nseq-vault = { path = \"x\" }\n"
    ));
    assert!(!switches_testing_on(
        "[dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n"
    ));
    for bad in [
        "[dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[build-dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[target.'cfg(unix)'.dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[features]\ndemo = [\"seq-vault/testing\"]\n",
        "[workspace.dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[dependencies.seq-vault]\npath = \"x\"\nfeatures = [\"testing\"]\n",
    ] {
        assert_eq!(testing_outside_dev(bad).len(), 1, "flagged: {bad}");
    }
    for ok in [
        "[dev-dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[target.'cfg(unix)'.dev-dependencies]\nseq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[dependencies]\nseq-vault = { path = \"x\" }\n# seq-vault = { path = \"x\", features = [\"testing\"] }\n",
        "[dependencies]\nother = { path = \"x\", features = [\"testing\"] }\n",
    ] {
        assert!(testing_outside_dev(ok).is_empty(), "not flagged: {ok}");
    }
    assert_eq!(
        package_name("[package]\nname = \"nova-data\"\nversion = \"1\"\n").as_deref(),
        Some("nova-data")
    );
}
