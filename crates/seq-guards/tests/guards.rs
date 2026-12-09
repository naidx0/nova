//! Two standing rules, checked on the real tree:
//! 1. seqd stays under its size budget because no network crate reaches it: walk every manifest seqd's build
//!    reads (path dependencies from crates/daemon) and find none of the peer or network crates.
//! 2. This crate never spawns processes or touches accounts or credentials (AGENTS.md "Vendor terms"):
//!    machine keys go through `KeyVault` (the OS credential store), never a file. Durable outbox frames may
//!    use `std::fs` in `queue.rs` only; test modules may use temp dirs.
use std::path::{Path, PathBuf};

const NETWORK: [&str; 6] = [
    "seq-peer",
    "seq-relay",
    "tungstenite",
    "iroh",
    "quinn",
    "rustls",
];
/// Filesystem tokens: allowed in `queue.rs` (durable outbox) and inside `#[cfg(test)]` modules only.
const FORBIDDEN_FS: [&str; 4] = ["std::fs", "fs::", "File::open", "OpenOptions"];
const FS_ALLOWED_FILES: &[&str] = &["queue.rs"];
/// Process spawn + credential paths: never in production source.
const FORBIDDEN_SRC: [&str; 10] = [
    // Spelled in two parts: the repo's spawn-site scan (seq-guards/tests/windows_spawn_flags.rs) reads this file too.
    concat!("Command", "::new"),
    "process::",
    ".credentials.json",
    "auth.json",
    "oauth_creds",
    "keychain",
    "seq_accounts",
    // #1051: the files a Gmail server and gh keep their tokens in (plan rule 1).
    ".gmail-mcp",
    "gcp-oauth.keys",
    "gh/hosts.yml",
];
/// #1051 slice 3: removed from every product source: the pasted Google token's variable (Gmail and Drive take only
/// Nova's own Google sign-in, `seq_accounts::oauth::google`) and the token files of the Gmail server and gh.
const REMOVED_GOOGLE: [&str; 4] = [
    "GOOGLE_ACCESS_TOKEN",
    ".gmail-mcp",
    "gcp-oauth.keys",
    "gh/hosts.yml",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Path dependencies (`name = { path = "..." }`) of one manifest.
fn path_deps(manifest: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(manifest).unwrap();
    let dir = manifest.parent().unwrap();
    text.lines()
        .filter(|l| l.contains('{'))
        .filter_map(|l| {
            let i = l.find("path = \"")?;
            let rest = &l[i + 8..];
            Some(dir.join(&rest[..rest.find('"')?]).join("Cargo.toml"))
        })
        .collect()
}

/// Every manifest seqd's build reads.
fn seqd_manifests() -> Vec<PathBuf> {
    let mut todo = vec![root().join("crates/daemon/Cargo.toml")];
    let mut seen: Vec<PathBuf> = vec![];
    while let Some(m) = todo.pop() {
        let m = m
            .canonicalize()
            .unwrap_or_else(|e| panic!("{}: {e}", m.display()));
        if seen.contains(&m) {
            continue;
        }
        todo.extend(path_deps(&m));
        seen.push(m);
    }
    seen
}

/// Network crates a manifest depends on (inline `name = ...` or a `[dependencies.name]` table).
fn network_deps(text: &str) -> Vec<&'static str> {
    NETWORK
        .iter()
        .copied()
        .filter(|n| {
            text.lines().any(|l| {
                let t = l.trim();
                if t.starts_with('[') {
                    return t.contains("dependencies") && t.contains(n);
                }
                t.split_once('=')
                    .map(|(name, _)| name.trim())
                    .is_some_and(|name| !name.contains(' ') && name.contains(n))
            })
        })
        .collect()
}

/// Drop `#[cfg(test)]` modules so test-only temp dirs and fs helpers do not trip production rules.
fn without_cfg_test_modules(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let Some(at) = rest.find("#[cfg(test)]") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..at]);
        let after_attr = rest[at + "#[cfg(test)]".len()..]
            .trim_start_matches(|c: char| c == '\r' || c == '\n' || c == ' ');
        let Some(mod_rest) = after_attr.strip_prefix("mod ") else {
            // Attribute on something other than a module: keep the attribute text.
            out.push_str("#[cfg(test)]");
            rest = &rest[at + "#[cfg(test)]".len()..];
            continue;
        };
        let Some(open) = mod_rest.find('{') else {
            out.push_str("#[cfg(test)]");
            rest = &rest[at + "#[cfg(test)]".len()..];
            continue;
        };
        let mut depth = 0usize;
        let mut end = open;
        let bytes = mod_rest.as_bytes();
        while end < bytes.len() {
            match bytes[end] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end += 1;
                        break;
                    }
                }
                _ => {}
            }
            end += 1;
        }
        // Skip from the attribute through the closing brace of the mod.
        let skipped_from_after_attr = after_attr.len() - mod_rest.len() + end;
        let skip_total = "#[cfg(test)]".len()
            + (rest[at + "#[cfg(test)]".len()..].len() - after_attr.len())
            + skipped_from_after_attr;
        rest = &rest[at + skip_total..];
        out.push('\n');
    }
    out
}

fn forbidden_in(text: &str) -> Vec<&'static str> {
    let prod = without_cfg_test_modules(text);
    FORBIDDEN_SRC
        .iter()
        .copied()
        .filter(|b| prod.contains(b))
        .collect()
}

fn forbidden_fs_in(file_name: &str, text: &str) -> Vec<&'static str> {
    if FS_ALLOWED_FILES.contains(&file_name) {
        return vec![];
    }
    let prod = without_cfg_test_modules(text);
    FORBIDDEN_FS
        .iter()
        .copied()
        .filter(|b| prod.contains(b))
        .collect()
}

#[test]
fn no_network_crate_reaches_seqd() {
    let manifests = seqd_manifests();
    let names: Vec<String> = manifests
        .iter()
        .map(|m| {
            m.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    for must in [
        "daemon",
        "core",
        "seq-providers",
        "seq-accounts",
        "seq-usage",
        "seq-clis",
        "seq-mcp",
    ] {
        assert!(
            names.iter().any(|n| n == must),
            "{must} missing from {names:?}"
        );
    }
    for m in &manifests {
        let hits = network_deps(&std::fs::read_to_string(m).unwrap());
        assert!(
            hits.is_empty(),
            "{} depends on {hits:?}: keep network code out of seqd",
            m.display()
        );
    }
}

/// The lines of a manifest's dependency tables that a release build links (not dev or build dependencies, not features).
fn linked_dep_lines(text: &str) -> Vec<&str> {
    let mut on = false;
    text.lines()
        .filter(|l| {
            let t = l.trim();
            if t.starts_with('[') {
                on = t.ends_with("dependencies]") && !t.contains("dev-") && !t.contains("build-");
                return false;
            }
            on && !t.starts_with('#')
        })
        .collect()
}

/// The memory sync's SQLite hooks (MEMORY-SYNC S7): rusqlite's `hooks`, or sequence-core's `sync` that turns them on.
fn sync_hooks(text: &str) -> bool {
    linked_dep_lines(text).iter().any(|l| {
        (l.contains("rusqlite") && l.contains("\"hooks\""))
            || (l.contains("sequence-core") && l.contains("\"sync\""))
    })
}

/// seqd syncs nothing, and it is over its budget already: the device sync's hooks stay out of it (the app has them
/// through seq-sync).
#[test]
fn the_memory_sync_hooks_stay_out_of_seqd() {
    for m in seqd_manifests() {
        assert!(
            !sync_hooks(&std::fs::read_to_string(&m).unwrap()),
            "{} links the memory sync's SQLite hooks into seqd",
            m.display()
        );
    }
    let sync = std::fs::read_to_string(root().join("crates/seq-sync/Cargo.toml")).unwrap();
    assert!(sync_hooks(&sync), "control: the app's sync turns them on");
    assert!(sync_hooks(
        "[dependencies]\nrusqlite = { workspace = true, features = [\"backup\", \"hooks\"] }"
    ));
    assert!(!sync_hooks(
        "[dev-dependencies]\nrusqlite = { workspace = true, features = [\"hooks\"] }"
    ));
    assert!(!sync_hooks("[features]\nsync = [\"rusqlite/hooks\"]"));
}

#[test]
fn the_manifest_scan_finds_planted_network_dependencies() {
    assert_eq!(
        network_deps("seq-peer = { path = \"../seq-peer\" }"),
        ["seq-peer"]
    );
    assert_eq!(
        network_deps("tokio-tungstenite = \"0.29\""),
        ["tungstenite"]
    );
    assert_eq!(
        network_deps("[dependencies.iroh]\nversion = \"1\""),
        ["iroh"]
    );
    assert!(
        network_deps("serde = \"1\"\nname = \"sequence-daemon\"\n# seq-peer is not used")
            .is_empty()
    );
    // The walk follows path dependencies: this crate's own manifest names sequence-core by path.
    let own = path_deps(&root().join("crates/seq-peer/Cargo.toml"));
    assert!(
        own.iter()
            .any(|p| p.ends_with("core/Cargo.toml") || p.to_string_lossy().contains("core")),
        "{own:?}"
    );
}

#[test]
fn this_crate_never_opens_files_spawns_processes_or_touches_credentials() {
    let dir = root().join("crates/seq-peer/src");
    let mut read = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("rs") {
            continue;
        }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let s = std::fs::read_to_string(&p).unwrap();
        read += 1;
        let hits = forbidden_in(&s);
        assert!(hits.is_empty(), "{} uses {hits:?}", p.display());
        let fs_hits = forbidden_fs_in(name, &s);
        assert!(
            fs_hits.is_empty(),
            "{} uses {fs_hits:?} outside queue.rs / tests",
            p.display()
        );
    }
    assert!(
        read >= 10,
        "only {read} source files read: is the path right?"
    );
    // Positive control: credential paths still trip; fs outside queue.rs still trips.
    assert_eq!(
        forbidden_in("let k = std::fs::read(\"auth.json\");"),
        ["auth.json"]
    );
    assert_eq!(
        forbidden_fs_in("iroh.rs", "let k = std::fs::read(\"x\");"),
        ["std::fs", "fs::"]
    );
    assert!(forbidden_fs_in("queue.rs", "let k = std::fs::read(\"x\");").is_empty());
    assert!(forbidden_in(
        "#[cfg(test)]\nmod tests {\n    use std::process;\n    fn t() { let _ = process::id(); }\n}\n"
    )
    .is_empty());
}

/// Network dependencies in a manifest's `[dependencies]` that are not optional. Feature lists (`iroh = [...]`) and
/// dev-dependencies are other sections and are not dependencies of the library.
fn required_network_deps(text: &str) -> Vec<String> {
    const NAMES: [&str; 9] = [
        "tokio",
        "tokio-tungstenite",
        "seq-relay",
        "futures-util",
        "rustls",
        "tokio-rustls",
        "rustls-native-certs",
        "iroh",
        "iroh-mdns-address-lookup",
    ];
    let mut in_deps = false;
    let mut out = vec![];
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_deps = t == "[dependencies]";
            continue;
        }
        let name = t.split_once('=').map(|(n, _)| n.trim()).unwrap_or_default();
        if in_deps && NAMES.contains(&name) && !t.contains("optional = true") {
            out.push(name.to_string());
        }
    }
    out
}

#[test]
fn network_dependencies_of_this_crate_are_optional() {
    let text = std::fs::read_to_string(root().join("crates/seq-peer/Cargo.toml")).unwrap();
    assert!(
        text.contains("default = []"),
        "no default features: the crate builds with no network code"
    );
    assert!(
        text.contains("[dependencies]") && text.contains("iroh = { version"),
        "the scan reads the real manifest"
    );
    assert_eq!(required_network_deps(&text), Vec::<String>::new());
    // Controls: a planted required network dependency is found; a feature list of the same name is not one.
    assert_eq!(
        required_network_deps("[dependencies]\niroh = \"1.4\"\n"),
        ["iroh"]
    );
    assert!(required_network_deps(
        "[features]\niroh = [\"dep:iroh\"]\n[dependencies]\niroh = { version = \"1\", optional = true }\n"
    )
    .is_empty());
}

/// Every `.rs` under `dir`, recursively.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// The length of the token at `b[i]` the cut must not count brackets in: a comment (line, or block with nesting), a
/// string, a raw string (`r#"..."#`, `br"..."`), a char literal (`'{'`, `'\''`; a lifetime `'a` is none) or a whole
/// identifier (so `r"` and `b'` start their literals). 0 when none starts there.
fn literal_len(b: &[u8], i: usize) -> usize {
    let rest = &b[i..];
    let quoted = |q: u8| {
        let mut k = 1;
        while k < rest.len() {
            match rest[k] {
                b'\\' => k += 2,
                c if c == q => return k + 1,
                _ => k += 1,
            }
        }
        rest.len()
    };
    let ident = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    match rest {
        [b'/', b'/', ..] => rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len()),
        [b'/', b'*', ..] => {
            let (mut depth, mut k) = (0, 0);
            while k < rest.len() {
                if rest[k..].starts_with(b"/*") {
                    depth += 1;
                    k += 2;
                } else if rest[k..].starts_with(b"*/") {
                    depth -= 1;
                    k += 2;
                    if depth == 0 {
                        return k;
                    }
                } else {
                    k += 1;
                }
            }
            rest.len()
        }
        [b'"', ..] => quoted(b'"'),
        [b'\'', b'\\', ..] => quoted(b'\''),
        [b'\'', c, ..] => {
            let n = match *c {
                0..=0x7f => 1,
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                _ => 4,
            };
            if rest.get(1 + n) == Some(&b'\'') {
                n + 2
            } else {
                0
            }
        }
        [c, ..] if (*c == b'_' || c.is_ascii_alphabetic()) && (i == 0 || !ident(b[i - 1])) => {
            let n = rest.iter().position(|&c| !ident(c)).unwrap_or(rest.len());
            let hashes = rest[n..].iter().take_while(|&&c| c == b'#').count();
            if !matches!(&rest[..n], b"r" | b"br" | b"cr") || rest.get(n + hashes) != Some(&b'"') {
                return n;
            }
            let mut close = vec![b'"'];
            close.resize(1 + hashes, b'#');
            let body = n + hashes + 1;
            rest[body..]
                .windows(close.len())
                .position(|w| w == close.as_slice())
                .map_or(rest.len(), |p| body + p + close.len())
        }
        _ => 0,
    }
}

/// `src` without its `#[cfg(test)]` items (the scene-size lint's cut), and whether an item was still open at the end
/// (the cut lost its place). Brackets are counted outside comments and literals ([`literal_len`]). An item ends at a
/// `;` or a `,` at its own depth (a field, a variant; a `,` inside `<...>` is not one), at the `}` that closes its body,
/// or just before a closer of the block around it; a comment after its end on the same line is its own.
fn cut_test_items(src: &str) -> (String, bool) {
    const ATTR: &[u8] = b"#[cfg(test)]";
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    // `Some((depth, angle))` inside a test item: its ( [ { depth, and its < > depth outside them.
    let mut item: Option<(usize, usize)> = None;
    // Where the last generic `<` opened.
    let mut opened = usize::MAX;
    let mut i = 0;
    while i < b.len() {
        let n = literal_len(b, i);
        if n > 0 {
            if item.is_none() {
                out.extend_from_slice(&b[i..i + n]);
            }
            i += n;
            continue;
        }
        let Some((depth, angle)) = item.as_mut() else {
            if b[i..].starts_with(ATTR) {
                item = Some((0, 0));
                i += ATTR.len();
            } else {
                out.push(b[i]);
                i += 1;
            }
            continue;
        };
        let ended = match b[i] {
            b'(' | b'[' | b'{' => {
                *depth += 1;
                false
            }
            b')' | b']' | b'}' if *depth == 0 => {
                item = None;
                continue;
            }
            b')' | b']' => {
                *depth -= 1;
                false
            }
            b'}' => {
                *depth -= 1;
                *depth == 0
            }
            b';' => *depth == 0,
            b',' => *depth == 0 && *angle == 0,
            // A generic's `<` follows a name, `::` or another generic's `<` (`Name<<T as X>::Y>`); a comparison or a
            // shift (`1 < 2`, `1 << 2`) is no bracket.
            b'<' if *depth == 0
                && i > 0
                && (b[i - 1] == b':'
                    || b[i - 1] == b'_'
                    || b[i - 1].is_ascii_alphanumeric()
                    || (b[i - 1] == b'<' && opened == i - 1))
                && b.get(i + 1) != Some(&b'=') =>
            {
                *angle += 1;
                opened = i;
                false
            }
            b'>' if *depth == 0 && i > 0 && !matches!(b[i - 1], b'-' | b'=') => {
                *angle = angle.saturating_sub(1);
                false
            }
            _ => false,
        };
        i += 1;
        if ended {
            item = None;
            i += b[i..]
                .iter()
                .take_while(|&&c| c == b' ' || c == b'\t')
                .count();
            if b[i..].starts_with(b"//") {
                i += literal_len(b, i);
            }
        }
    }
    (String::from_utf8_lossy(&out).into_owned(), item.is_some())
}

/// `src` without its `#[cfg(test)]` items: product code after a test item is still read.
fn without_test_items(src: &str) -> String {
    cut_test_items(src).0
}

/// The removed Google paths in `text`'s product part (everything but its `#[cfg(test)]` items).
fn removed_google_in(text: &str) -> Vec<&'static str> {
    let product = without_test_items(text);
    REMOVED_GOOGLE
        .iter()
        .copied()
        .filter(|b| product.contains(b))
        .collect()
}

/// #1051 slice 3: no product source under crates/*/src or native/*/src names the pasted Google token or a Gmail
/// server's or gh's token file.
#[test]
fn the_pasted_google_token_and_other_apps_token_files_stay_out_of_product_source() {
    let mut files = vec![];
    for top in ["crates", "native"] {
        for e in std::fs::read_dir(root().join(top)).unwrap().flatten() {
            rust_files(&e.path().join("src"), &mut files);
        }
    }
    assert!(
        files.len() > 200,
        "only {} source files read: is the path right?",
        files.len()
    );
    for p in &files {
        let hits = removed_google_in(&std::fs::read_to_string(p).unwrap());
        assert!(hits.is_empty(), "{} names {hits:?}", p.display());
    }
    // Positive control: planted in product code it is found; under a test module it is not.
    let planted = concat!(
        "const K: &str = \"GOOGLE_",
        "ACCESS_TOKEN\"; // ~/.gmail-mcp"
    );
    assert_eq!(
        removed_google_in(planted),
        [concat!("GOOGLE_", "ACCESS_TOKEN"), ".gmail-mcp"]
    );
    assert!(removed_google_in(&format!("#[cfg(test)]\n{planted}")).is_empty());
    // Product code after a test item (an early helper, `mod x;`) is still read.
    let after = format!("#[cfg(test)]\nfn t() {{\n}}\n#[cfg(test)]\nmod x;\n{planted}");
    assert_eq!(removed_google_in(&after).len(), 2, "{after}");
    assert_eq!(forbidden_in("~/.config/gh/hosts.yml"), ["gh/hosts.yml"]);
}

// Reviewer tests for PR #1253 (#1051 LOW 3), adopted: the removed-Google guard strips only `#[cfg(test)]` items. The
// tail test reads the real cut (`cut_test_items`) instead of its own copy of the old line walk.

/// A token planted in real product code right after the first `#[cfg(test)]` item of home.rs and host.rs (the two
/// files the PR 1232 review named) is caught; the old cut (text before the first `#[cfg(test)]`) never saw it.
#[test]
fn rev1253_a_token_planted_after_the_first_test_item_of_a_product_file_is_caught() {
    let planted = concat!(
        "const REV1253: &str = \"GOOGLE_",
        "ACCESS_TOKEN\"; // ~/.gmail-mcp"
    );
    for (file, after) in [
        ("crates/seq-shell/src/home.rs", "static SPEND_READS"),
        (
            "crates/seq-peer/src/host.rs",
            "use crate::blob_store::{MockBlobStore",
        ),
    ] {
        let src = std::fs::read_to_string(root().join(file)).unwrap();
        assert!(
            removed_google_in(&src).is_empty(),
            "{file} is clean before the plant"
        );
        let first = src.find("#[cfg(test)]").unwrap();
        let at = src.find(after).unwrap();
        assert!(
            at > first,
            "{file}: the plant goes after the first test item"
        );
        let eol = at + src[at..].find('\n').unwrap() + 1;
        let text = format!("{}{planted}\n{}", &src[..eol], &src[eol..]);
        let old_cut = text.split("#[cfg(test)]").next().unwrap();
        assert!(
            !old_cut.contains("REV1253"),
            "{file}: the old cut missed it"
        );
        assert_eq!(removed_google_in(&text).len(), 2, "{file}: caught");
    }
}

/// No real product file leaves a `#[cfg(test)]` item open at its end (which would hide every later line from the
/// guard): the cut closes each test item it opens.
#[test]
fn rev1253_no_product_file_swallows_its_tail() {
    let mut files = vec![];
    for top in ["crates", "native"] {
        for e in std::fs::read_dir(root().join(top)).unwrap().flatten() {
            rust_files(&e.path().join("src"), &mut files);
        }
    }
    let mut open_at_end = vec![];
    for p in &files {
        let src = std::fs::read_to_string(p).unwrap();
        if cut_test_items(&src).1 {
            open_at_end.push(p.display().to_string());
        }
    }
    assert!(files.len() > 200);
    assert_eq!(open_at_end, Vec::<String>::new());
    // Control: an item that never closes is reported.
    assert!(cut_test_items("#[cfg(test)]\nmod t {\nfn f() {}\n").1);
}

/// Shapes a brace count that reads every byte gets wrong (the PR 1253 review's blind spots): a one-line test item, a brace
/// in a char literal, a brace in a comment. Product code after each is still read.
#[test]
fn rev1253_guard_blind_spots() {
    let planted = concat!(
        "const REV1253: &str = \"GOOGLE_",
        "ACCESS_TOKEN\"; // ~/.gmail-mcp"
    );
    let shapes = [
        (
            "one-line attribute",
            format!("#[cfg(test)] use std::fmt;\n{planted}\n"),
        ),
        (
            "brace in a char literal",
            format!("#[cfg(test)]\nfn t() {{ let _ = '{{'; }}\n{planted}\n"),
        ),
        (
            "brace in a comment",
            format!("#[cfg(test)]\nfn t() {{ // {{\n}}\n{planted}\n"),
        ),
    ];
    let missed: Vec<_> = shapes
        .iter()
        .filter(|(_, t)| removed_google_in(t).len() != 2)
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(
        missed,
        Vec::<&str>::new(),
        "planted product code the guard does not read"
    );
}

/// The cut's other shapes (#1051, PR 1253 review): product code after a test field, a test statement with a `,` in
/// `<...>`, a raw string, a nested block comment and a lifetime is read; a token inside a test item past a `'}'` is not.
#[test]
fn the_cut_reads_past_fields_raw_strings_and_lifetimes() {
    let planted = concat!(
        "const K: &str = \"GOOGLE_",
        "ACCESS_TOKEN\"; // ~/.gmail-mcp"
    );
    let shapes = [
        "struct S {\n    #[cfg(test)]\n    a: u8\n}\n",
        "struct S {\n    #[cfg(test)]\n    a: Option<Box<dyn Fn(u8, u8)>>,\n    b: u8,\n}\n",
        "fn f() {\n    #[cfg(test)]\n    let m: HashMap<u8, u8> = HashMap::new();\n}\n",
        "#[cfg(test)]\nconst R: &str = r#\"{\"#;\n",
        "#[cfg(test)]\nfn t() { /* { /* } */ { */ }\n",
        "#[cfg(test)]\nfn t<'a>(x: &'a str) -> Result<&'a str, ()> { Ok(x) }\n",
    ];
    for s in shapes {
        assert_eq!(
            removed_google_in(&format!("{s}{planted}\n")).len(),
            2,
            "{s}"
        );
        assert!(!cut_test_items(s).1, "{s}");
    }
    let inside = format!("#[cfg(test)]\nfn t() {{\n    let _ = '}}';\n    {planted}\n}}\n");
    assert!(removed_google_in(&inside).is_empty(), "{inside}");
}

/// The trees the `.unwrap()` ratchet reads. A folder named in `UNWRAP_SKIP` is skipped only beside a `Cargo.toml`,
/// where cargo gives it its meaning: build output (`native/target`), integration tests (`crates/seq-shell/tests`,
/// `native/{app,data,kit,scenes}/tests`), benches, and `native/vendor` (upstream code we only patch). A `tests` module
/// folder inside `src` is read, and is test code only when its declarations say so.
///
/// Counted: the method call `.unwrap()` as rustfmt writes it. `Option::unwrap(x)` and spaced spellings are not; the
/// tree has none.
const UNWRAP_ROOTS: [&str; 2] = ["native", "crates/seq-shell"];
const UNWRAP_SKIP: [&str; 4] = ["target", "tests", "benches", "vendor"];
const UNWRAP_BASELINE: &str = "crates/seq-guards/tests/unwrap_baseline.txt";

/// Every `.rs` under the ratchet's roots, keyed by its repo-relative path with `/`. A folder or file that cannot be
/// read fails the guard.
fn unwrap_sources() -> std::collections::BTreeMap<String, String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let rd = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
        let crate_root = dir.join("Cargo.toml").is_file();
        for e in rd {
            let e = e.unwrap_or_else(|err| panic!("read {}: {err}", dir.display()));
            let p = e.path();
            if p.is_dir() {
                let name = e.file_name();
                if !(crate_root && UNWRAP_SKIP.iter().any(|s| name == *s)) {
                    walk(&p, out);
                }
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    let root = root();
    let mut files = Vec::new();
    for r in UNWRAP_ROOTS {
        walk(&root.join(r), &mut files);
    }
    files
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(&root).expect("under the root");
            let key = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let text =
                std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
            (key, text)
        })
        .collect()
}

/// Whether a cfg predicate holds in the shipped app, where `test` and the `testing` feature are off and anything
/// else may be on: `Some(false)` never, `Some(true)` always, `None` it depends.
fn cfg_in_app(pred: &str) -> Option<bool> {
    let p: String = pred.chars().filter(|c| !c.is_whitespace()).collect();
    let args = |inner: &str| -> Vec<Option<bool>> {
        let (mut out, mut depth, mut start) = (Vec::new(), 0, 0);
        for (i, c) in inner.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(cfg_in_app(&inner[start..i]));
                    start = i + 1;
                }
                _ => {}
            }
        }
        if !inner[start..].is_empty() {
            out.push(cfg_in_app(&inner[start..]));
        }
        out
    };
    let call = |name: &str| {
        p.strip_prefix(name)
            .and_then(|r| r.strip_prefix('('))
            .and_then(|r| r.strip_suffix(')'))
            .map(|r| r.to_string())
    };
    if let Some(inner) = call("all") {
        let a = args(&inner);
        if a.contains(&Some(false)) {
            Some(false)
        } else if a.iter().all(|v| *v == Some(true)) {
            Some(true)
        } else {
            None
        }
    } else if let Some(inner) = call("any") {
        let a = args(&inner);
        if a.contains(&Some(true)) {
            Some(true)
        } else if a.iter().all(|v| *v == Some(false)) {
            Some(false)
        } else {
            None
        }
    } else if let Some(inner) = call("not") {
        cfg_in_app(&inner).map(|v| !v)
    } else if p == "test" || p == "feature=\"testing\"" {
        Some(false)
    } else {
        None
    }
}

/// `src` with every `#[cfg(..)]` and `#![cfg(..)]` whose predicate never holds in the app spelled `#[cfg(test)]` and
/// `#![cfg(test)]`, so the cut and the declaration reader see one form. Attributes are read only from code, and a
/// comment inside one is not part of its predicate.
fn test_cfgs_as_one(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let n = literal_len(b, i);
        if n > 0 {
            out.extend_from_slice(&b[i..i + n]);
            i += n;
            continue;
        }
        let open = [&b"#[cfg("[..], &b"#![cfg("[..]]
            .into_iter()
            .find(|o| b[i..].starts_with(o));
        let Some(open) = open else {
            out.push(b[i]);
            i += 1;
            continue;
        };
        let (mut j, mut depth, mut pred) = (i + open.len(), 1, Vec::new());
        while j < b.len() && depth > 0 {
            let k = literal_len(b, j);
            if k > 0 {
                if !b[j..].starts_with(b"//") && !b[j..].starts_with(b"/*") {
                    pred.extend_from_slice(&b[j..j + k]);
                }
                j += k;
                continue;
            }
            match b[j] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            if depth > 0 {
                pred.push(b[j]);
            }
            j += 1;
        }
        let close = j + b[j..]
            .iter()
            .take_while(|c| c.is_ascii_whitespace())
            .count();
        let never = depth == 0
            && b.get(close) == Some(&b']')
            && cfg_in_app(&String::from_utf8_lossy(&pred)) == Some(false);
        if never {
            out.extend_from_slice(if open.len() == 6 {
                b"#[cfg(test)]"
            } else {
                b"#![cfg(test)]"
            });
            i = close + 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `src` with its comments blanked (their line breaks kept), its char literals emptied, and every string that spans
/// lines or holds a `#` or a brace emptied, so no attribute, declaration or brace is read out of text that is not code.
fn code_only(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let n = literal_len(b, i);
        if n == 0 {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let tok = &b[i..i + n];
        let ident = tok.iter().all(|&c| c == b'_' || c.is_ascii_alphanumeric());
        if tok.starts_with(b"//") || tok.starts_with(b"/*") {
            out.extend(tok.iter().filter(|&&c| c == b'\n'));
            out.push(b' ');
        } else if tok[0] == b'\'' {
            out.extend_from_slice(b"''");
        } else if !ident && tok.iter().any(|&c| matches!(c, b'\n' | b'#' | b'{' | b'}')) {
            out.extend_from_slice(b"\"\"");
        } else {
            out.extend_from_slice(tok);
        }
        i += n;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `a/b/../c` as `a/c`.
fn joined(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for p in dir.split('/').chain(rel.split('/')) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The outline modules `path` declares (`mod x;`, also inside an inline `mod m { .. }`), as the files they may live
/// in, each with whether a cfg that never holds in the app gates it or an inline module around it. A `#[path]` is read
/// from the declaring file's folder. Comments and strings are not read.
fn mod_decls(path: &str, text: &str) -> Vec<(String, bool)> {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file.trim_end_matches(".rs");
    let base = if matches!(file, "mod.rs" | "lib.rs" | "main.rs") {
        dir.to_string()
    } else {
        format!("{dir}/{stem}")
    };
    let code = code_only(&test_cfgs_as_one(text));
    let (mut gated, mut at) = (false, None::<String>);
    // The inline modules open around the line: name, gated, and the brace depth outside it.
    let mut inline: Vec<(String, bool, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut out = Vec::new();
    for line in code.lines() {
        let mut l = line.trim();
        while l.starts_with("#[") {
            let end = l.find(']').map_or(l.len(), |e| e + 1);
            let attr = &l[..end];
            if attr == "#[cfg(test)]" {
                gated = true;
            } else if attr.starts_with("#[path") {
                at = attr.split('"').nth(1).map(str::to_string);
            }
            l = l[end..].trim_start();
        }
        if l.is_empty() {
            continue;
        }
        let unvis = match l.strip_prefix("pub") {
            Some(r) if r.starts_with('(') => r.find(')').map_or(l, |e| r[e + 1..].trim_start()),
            Some(r) if r.starts_with(' ') => r.trim_start(),
            _ => l,
        };
        let named = unvis.strip_prefix("mod ").map(|r| {
            let n = r
                .find(|c: char| c != '_' && !c.is_ascii_alphanumeric())
                .unwrap_or(r.len());
            (&r[..n], r[n..].trim_start())
        });
        let outer = inline.iter().any(|m| m.1);
        let here: String = inline.iter().map(|m| format!("/{}", m.0)).collect();
        match named {
            Some((name, ";")) if !name.is_empty() => match at.take() {
                Some(p) => out.push((joined(&format!("{dir}{here}"), &p), gated || outer)),
                None => {
                    out.push((format!("{base}{here}/{name}.rs"), gated || outer));
                    out.push((format!("{base}{here}/{name}/mod.rs"), gated || outer));
                }
            },
            Some((name, rest)) if !name.is_empty() && rest.starts_with('{') => {
                inline.push((name.to_string(), gated || outer, depth));
            }
            _ => {}
        }
        for c in l.bytes() {
            match c {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if inline.last().is_some_and(|m| m.2 == depth) {
                        inline.pop();
                    }
                }
                _ => {}
            }
        }
        (gated, at) = (false, None);
    }
    out
}

/// The files that only build for tests: one whose own `#![cfg(..)]` never holds in the app, and one every
/// declaration of which is gated by such a cfg or sits in a test-only file.
fn test_only_files(
    src: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeSet<String> {
    let mut decls: std::collections::BTreeMap<&str, Vec<(&str, bool)>> = Default::default();
    for (path, text) in src {
        for (child, gated) in mod_decls(path, text) {
            if let Some((child, _)) = src.get_key_value(&child) {
                decls.entry(child.as_str()).or_default().push((path, gated));
            }
        }
    }
    let mut test: std::collections::BTreeSet<String> = src
        .iter()
        .filter(|(_, t)| {
            code_only(&test_cfgs_as_one(t))
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take_while(|l| l.starts_with("#!["))
                .any(|l| l == "#![cfg(test)]")
        })
        .map(|(p, _)| p.clone())
        .collect();
    loop {
        let more: Vec<String> = decls
            .iter()
            .filter(|(child, _)| !test.contains(**child))
            .filter(|(_, by)| by.iter().all(|(p, gated)| *gated || test.contains(*p)))
            .map(|(child, _)| child.to_string())
            .collect();
        if more.is_empty() {
            return test;
        }
        test.extend(more);
    }
}

/// The `.unwrap()` calls in `text` outside its test items, comments and string literals; `None` when the cut lost its
/// place (an item still open at the end would hide the rest of the file).
fn unwraps_outside_tests(text: &str) -> Option<usize> {
    let (product, open) = cut_test_items(&test_cfgs_as_one(text));
    if open {
        return None;
    }
    let b = product.as_bytes();
    let (mut i, mut n) = (0, 0);
    while i < b.len() {
        let k = literal_len(b, i);
        if k > 0 {
            i += k;
        } else if b[i..].starts_with(b".unwrap()") {
            n += 1;
            i += 9;
        } else {
            i += 1;
        }
    }
    Some(n)
}

/// Each product file's count, and the files the cut could not read.
fn unwrap_counts(
    src: &std::collections::BTreeMap<String, String>,
) -> (std::collections::BTreeMap<String, usize>, Vec<String>) {
    let test = test_only_files(src);
    let (mut counts, mut unread) = (std::collections::BTreeMap::new(), Vec::new());
    for (path, text) in src.iter().filter(|(p, _)| !test.contains(*p)) {
        match unwraps_outside_tests(text) {
            Some(0) => {}
            Some(n) => {
                counts.insert(path.clone(), n);
            }
            None => unread.push(path.clone()),
        }
    }
    (counts, unread)
}

/// `count path` lines; `#` starts a comment. A path listed twice fails.
fn unwrap_baseline(text: &str) -> std::collections::BTreeMap<String, usize> {
    let mut out = std::collections::BTreeMap::new();
    for l in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (n, p) = l.split_once(' ').expect("`count path`");
        let n: usize = n.parse().expect("a count");
        assert!(
            out.insert(p.trim().to_string(), n).is_none(),
            "{} is listed twice",
            p.trim()
        );
    }
    out
}

/// What differs between the tree's counts and the baseline, one sentence per file.
fn unwrap_drift(
    counts: &std::collections::BTreeMap<String, usize>,
    base: &std::collections::BTreeMap<String, usize>,
) -> Vec<String> {
    let mut paths: std::collections::BTreeSet<&String> = counts.keys().collect();
    paths.extend(base.keys());
    paths
        .into_iter()
        .filter_map(|p| {
            let now = counts.get(p).copied().unwrap_or(0);
            let was = base.get(p).copied().unwrap_or(0);
            match now.cmp(&was) {
                std::cmp::Ordering::Greater => Some(format!(
                    "{p} has {now} `.unwrap()` outside tests, {was} allowed: return the error, or name why it cannot \
                     fail with `.expect(\"...\")`"
                )),
                std::cmp::Ordering::Less if now == 0 => Some(format!(
                    "{p} has no `.unwrap()` outside tests now: delete its line from {UNWRAP_BASELINE}"
                )),
                std::cmp::Ordering::Less => Some(format!(
                    "{p} has {now} `.unwrap()` outside tests now: lower its line in {UNWRAP_BASELINE} from {was} \
                     to {now}"
                )),
                std::cmp::Ordering::Equal => None,
            }
        })
        .collect()
}

/// A panic in product code closes the app (the release build aborts on panic). The count of `.unwrap()` outside tests
/// in the app (`native/`) and its logic (`crates/seq-shell/`) never rises: each file's count is in
/// `unwrap_baseline.txt`, and a file that drops below its line fails too until the line is lowered, so the ratchet
/// keeps no slack.
#[test]
fn unwraps_outside_tests_never_rise_in_the_app() {
    let src = unwrap_sources();
    let skipped = |p: &str| {
        let mut dir = Path::new(p).parent();
        while let Some(d) = dir {
            let named = d
                .file_name()
                .is_some_and(|n| UNWRAP_SKIP.iter().any(|s| n == *s));
            if named
                && d.parent()
                    .is_some_and(|c| root().join(c).join("Cargo.toml").is_file())
            {
                return true;
            }
            dir = d.parent();
        }
        false
    };
    assert!(!src.keys().any(|p| skipped(p)), "a skipped folder was read");
    let (counts, unread) = unwrap_counts(&src);
    assert!(
        unread.is_empty(),
        "the test cut lost its place in: {unread:?}"
    );
    let base = unwrap_baseline(
        &std::fs::read_to_string(root().join(UNWRAP_BASELINE)).expect("the baseline"),
    );
    let drift = unwrap_drift(&counts, &base);
    assert!(drift.is_empty(), "{}", drift.join("\n"));
}

/// The ratchet's controls on the real tree: one more `.unwrap()` in a product file under each root, and in a product
/// file that has none, is named with its new count; one inside a `#[cfg(test)]` item or in a file a test-only cfg
/// declares is not counted. A `tests` module folder inside `src` is read.
#[test]
fn the_unwrap_ratchet_sees_a_planted_unwrap_and_not_one_in_test_code() {
    let src = unwrap_sources();
    assert!(
        src.keys()
            .any(|p| p.contains("/src/") && p.split('/').any(|s| s == "tests")),
        "no tests module folder inside src was read"
    );
    let (counts, _) = unwrap_counts(&src);
    let test = test_only_files(&src);
    let product: Vec<&String> = src.keys().filter(|p| !test.contains(*p)).collect();
    let mut targets: Vec<&String> = UNWRAP_ROOTS
        .iter()
        .map(|r| {
            *product
                .iter()
                .find(|p| p.starts_with(&format!("{r}/")))
                .expect("a product file under each root")
        })
        .collect();
    targets.push(
        product
            .iter()
            .find(|p| !counts.contains_key(**p))
            .expect("a product file with no unwrap"),
    );
    targets.sort();
    targets.dedup();
    let planted = "\nfn planted() -> u8 {\n    None::<u8>.unwrap()\n}\n";
    let mut more = src.clone();
    for t in &targets {
        more.get_mut(*t).expect("the file").push_str(planted);
    }
    let drift = unwrap_drift(&unwrap_counts(&more).0, &counts);
    assert_eq!(drift.len(), targets.len(), "{drift:?}");
    for (t, line) in targets.iter().zip(&drift) {
        let n = counts.get(*t).copied().unwrap_or(0);
        assert!(line.starts_with(&format!("{t} has {} ", n + 1)), "{line}");
    }

    let mut gated = src.clone();
    for t in &targets {
        gated
            .get_mut(*t)
            .expect("the file")
            .push_str(&format!("\n#[cfg(test)]\nmod planted {{{planted}}}\n"));
    }
    let file = test
        .iter()
        .find(|p| !src[*p].contains("#![cfg("))
        .expect("a file a test-only cfg declares");
    gated.get_mut(file).expect("the file").push_str(planted);
    assert!(unwrap_drift(&unwrap_counts(&gated).0, &counts).is_empty());
}

/// Which files are test-only, and what is counted, on a small tree of every shape the real one uses.
#[test]
fn the_unwrap_ratchet_reads_test_modules_paths_comments_and_strings() {
    let u = "fn u() { Some(1).unwrap(); }\n";
    let src: std::collections::BTreeMap<String, String> = [
        (
            "x/src/lib.rs",
            format!(
                "#[cfg(test)]\nmod tests;\nmod a;\n#[cfg(test)]\n#[path = \"b_tests.rs\"]\nmod b;\n{u}"
            ),
        ),
        ("x/src/tests.rs", format!("mod deep;\n{u}")),
        ("x/src/tests/deep.rs", u.to_string()),
        (
            "x/src/a.rs",
            format!(
                "#[cfg(all(test, unix))]\nmod c;\n#[cfg(test)] mod d;\nmod e;\n// x.unwrap()\nconst S: &str = \".unwrap()\";\n{u}"
            ),
        ),
        ("x/src/a/c.rs", u.to_string()),
        ("x/src/a/d/mod.rs", u.to_string()),
        ("x/src/a/e.rs", format!("{u}{u}")),
        ("x/src/b_tests.rs", u.to_string()),
        ("x/src/whole.rs", format!("#![cfg(test)]\n{u}")),
    ]
    .into_iter()
    .map(|(p, t)| (p.to_string(), t))
    .collect();
    let (counts, unread) = unwrap_counts(&src);
    assert!(unread.is_empty());
    let want: std::collections::BTreeMap<String, usize> = [
        ("x/src/lib.rs".to_string(), 1),
        ("x/src/a.rs".to_string(), 1),
        ("x/src/a/e.rs".to_string(), 2),
    ]
    .into_iter()
    .collect();
    assert_eq!(counts, want);
    assert_eq!(
        unwrap_drift(&counts, &[("x/src/a.rs".to_string(), 3), ("gone.rs".to_string(), 1)].into_iter().collect()),
        vec![
            "gone.rs has no `.unwrap()` outside tests now: delete its line from crates/seq-guards/tests/unwrap_baseline.txt".to_string(),
            "x/src/a.rs has 1 `.unwrap()` outside tests now: lower its line in crates/seq-guards/tests/unwrap_baseline.txt from 3 to 1".to_string(),
            "x/src/a/e.rs has 2 `.unwrap()` outside tests, 0 allowed: return the error, or name why it cannot fail with `.expect(\"...\")`".to_string(),
            "x/src/lib.rs has 1 `.unwrap()` outside tests, 0 allowed: return the error, or name why it cannot fail with `.expect(\"...\")`".to_string(),
        ]
    );
}

/// A small tree from `(path, text)` pairs.
fn tree_of(files: &[(&str, String)]) -> std::collections::BTreeMap<String, String> {
    files
        .iter()
        .map(|(p, t)| (p.to_string(), t.clone()))
        .collect()
}

/// Only real attributes and declarations decide what is test code: the same lines inside a comment or a string do
/// not leave a file out, a comment between `#[cfg(test)]` and its `mod x;` does not drop the gate, and a module
/// declared inside an inline test module is test code.
#[test]
fn the_unwrap_ratchet_reads_only_real_attributes_and_declarations() {
    let u = "fn u() { Some(1).unwrap(); }\n";
    let src = tree_of(&[
        (
            "y/src/lib.rs",
            "mod a;\nmod b;\n/*\n#[cfg(test)] mod real;\n*/\nmod real;\n#[cfg(test)]\n/// Doc.\n// Note.\nmod gated;\nmod z;\n#[cfg(test)]\nmod inner {\n    fn f() { let _ = \"}\"; }\n    mod nested;\n}\nmod open {\n    mod shipped;\n}\n"
                .to_string(),
        ),
        ("y/src/inner/nested.rs", u.to_string()),
        ("y/src/open/shipped.rs", u.to_string()),
        ("y/src/a.rs", format!("/*\n#![cfg(test)]\n*/\n{u}")),
        ("y/src/b.rs", format!("const R: &str = r#\"\n#![cfg(test)]\n\"#;\n{u}")),
        ("y/src/real.rs", u.to_string()),
        ("y/src/gated.rs", u.to_string()),
        ("y/src/z.rs", format!("#![cfg(test)]\n{u}")),
    ]);
    let (counts, unread) = unwrap_counts(&src);
    assert!(unread.is_empty());
    let got: Vec<&str> = counts.keys().map(String::as_str).collect();
    assert_eq!(
        got,
        [
            "y/src/a.rs",
            "y/src/b.rs",
            "y/src/open/shipped.rs",
            "y/src/real.rs"
        ]
    );
}

/// A file is test code only when every declaration that reaches it is: one product `mod` keeps it counted.
#[test]
fn a_file_declared_for_tests_and_for_product_is_counted() {
    let u = "fn u() { Some(1).unwrap(); }\n";
    let gated = "#[cfg(test)]\n#[path = \"shared.rs\"]\nmod shared;\n".to_string();
    let open = "#[path = \"shared.rs\"]\nmod shared;\n".to_string();
    let tree = |b: String| {
        tree_of(&[
            ("y/src/lib.rs", "mod a;\nmod b;\n".to_string()),
            ("y/src/a.rs", gated.clone()),
            ("y/src/b.rs", b),
            ("y/src/shared.rs", u.to_string()),
        ])
    };
    assert_eq!(
        unwrap_counts(&tree(open.clone())).0.get("y/src/shared.rs"),
        Some(&1)
    );
    assert!(unwrap_counts(&tree(gated.clone())).0.is_empty());
}

/// Code behind a cfg that needs `test` or the `testing` feature never ships (`testing` is off in the release app:
/// `the_release_app_turns_no_testing_feature_on`), whatever the order and spacing; any other cfg ships.
#[test]
fn test_support_behind_test_or_testing_is_not_counted() {
    let item = |cfg: &str| {
        format!("#[cfg({cfg})]\npub mod m {{\n    pub fn f() {{ Some(1).unwrap(); }}\n}}\n")
    };
    for cfg in [
        "test",
        "any(test, feature = \"testing\")",
        "any(feature=\"testing\",test)",
        "all(unix, test)",
        "all( test , unix )",
        "feature = \"testing\"",
        "all(not(windows), any(test, feature = \"testing\"))",
    ] {
        let src = tree_of(&[("y/src/lib.rs", item(cfg))]);
        assert!(unwrap_counts(&src).0.is_empty(), "{cfg}");
    }
    for cfg in [
        "not(test)",
        "feature = \"peers\"",
        "any(unix, feature = \"peers\")",
        "any(test, feature = \"catalog\")",
        "not(all(test, unix))",
    ] {
        let src = tree_of(&[("y/src/lib.rs", item(cfg))]);
        assert_eq!(unwrap_counts(&src).0.get("y/src/lib.rs"), Some(&1), "{cfg}");
    }
    let whole = tree_of(&[(
        "y/src/lib.rs",
        "#![cfg(any(test, feature = \"testing\"))]\nfn f() { Some(1).unwrap(); }\n".to_string(),
    )]);
    assert!(unwrap_counts(&whole).0.is_empty());
}

/// A `<` or `<<` that is not a generic inside a test item does not hide the product item after it.
#[test]
fn the_cut_ends_a_test_item_after_a_comparison_or_a_shift() {
    for test_item in ["1 < 2", "1 << 2", "1 <= 2"] {
        let src = format!("const X: [bool; 2] = [\n    #[cfg(test)]\n    {test_item},\n    maybe().unwrap(),\n];\n");
        assert_eq!(unwraps_outside_tests(&src), Some(1), "{src}");
    }
    for ty in [
        "HashMap<u8, Vec<u8>>",
        "Result<<T as Trait>::Item, E>",
        "Vec<<T as Trait>::Item>",
    ] {
        let src = format!("fn f() {{\n    #[cfg(test)]\n    let a: {ty} = g(1, 2).unwrap();\n    h().unwrap();\n}}\n");
        assert_eq!(unwraps_outside_tests(&src), Some(1), "{src}");
    }
}

/// A path listed twice in the baseline is a mistake, not the later number.
#[test]
#[should_panic(expected = "listed twice")]
fn a_path_listed_twice_in_the_unwrap_baseline_fails() {
    unwrap_baseline("1 a.rs\n2 a.rs\n");
}

/// A file is test code by its own inner attribute only: one inside an inline module covers that module, not the file.
#[test]
fn an_inner_cfg_inside_an_inline_module_leaves_the_file_counted() {
    let ship = "pub fn ship(x: Option<u8>) -> u8 {\n    x.unwrap()\n}\n";
    let inside = tree_of(&[(
        "y/src/lib.rs",
        format!("{ship}mod tests {{\n    #![cfg(test)]\n    fn t() {{}}\n}}\n"),
    )]);
    assert_eq!(unwrap_counts(&inside).0.get("y/src/lib.rs"), Some(&1));
    let top = tree_of(&[(
        "y/src/lib.rs",
        format!("//! Doc.\n#![allow(dead_code)]\n#![cfg(test)]\n{ship}"),
    )]);
    assert!(unwrap_counts(&top).0.is_empty());
}

/// A cfg is read only from code: one that a comment opens and a later comment closes takes nothing out, and a comment
/// inside a real cfg does not stop it reading as test code.
#[test]
fn a_cfg_is_read_only_from_code() {
    let ship = "pub fn ship(x: Option<u8>) -> u8 {\n    x.unwrap()\n}\n";
    let commented = format!("// e.g. #[cfg(all(test,\n{ship}// ))]\n");
    assert_eq!(unwraps_outside_tests(&commented), Some(1));
    let real = format!("#[cfg(all(\n    unix,\n    // only in tests\n    test,\n))]\n{ship}");
    assert_eq!(unwraps_outside_tests(&real), Some(0));
}

/// Any visibility before `mod` declares the module: a product `pub(in crate::a) mod x;` keeps `x` counted.
#[test]
fn a_module_declared_with_any_visibility_is_read() {
    let u = "fn u() { Some(1).unwrap(); }\n";
    for vis in ["pub(in crate::a) ", "pub(self) "] {
        let src = tree_of(&[
            (
                "y/src/lib.rs",
                "mod a;\n#[cfg(test)]\n#[path = \"a/x.rs\"]\nmod again;\n".to_string(),
            ),
            ("y/src/a.rs", format!("{vis}mod x;\n")),
            ("y/src/a/x.rs", u.to_string()),
        ]);
        assert_eq!(unwrap_counts(&src).0.get("y/src/a/x.rs"), Some(&1), "{vis}");
    }
}

/// The app's own code (not `native/vendor`, not its tests): a window refresh here drops every cached view in the
/// window (GPUI's `Window::refresh` sets `refreshing`, which no cached view survives), so the open chat and the page
/// column build again for a change that only one control or one page made.
const REFRESH_ROOTS: [&str; 4] = [
    "native/app/src/",
    "native/kit/src/",
    "native/scenes/src/",
    "native/shell/src/",
];
const REFRESH_BASELINE: &str = "crates/seq-guards/tests/refresh_baseline.txt";
/// `window.refresh()` (any receiver) and `cx.refresh_windows()`.
const REFRESH_CALLS: [&[u8]; 2] = [b".refresh()", b".refresh_windows()"];

/// The window refreshes in `text` outside its test items, comments and string literals; `None` when the cut lost its
/// place.
fn refreshes_outside_tests(text: &str) -> Option<usize> {
    let (product, open) = cut_test_items(&test_cfgs_as_one(text));
    if open {
        return None;
    }
    let b = product.as_bytes();
    let (mut i, mut n) = (0, 0);
    while i < b.len() {
        let k = literal_len(b, i);
        if k > 0 {
            i += k;
        } else if let Some(c) = REFRESH_CALLS.iter().find(|c| b[i..].starts_with(c)) {
            n += 1;
            i += c.len();
        } else {
            i += 1;
        }
    }
    Some(n)
}

/// Each product file's refresh count under the roots, and the files the cut could not read.
fn refresh_counts(
    src: &std::collections::BTreeMap<String, String>,
) -> (std::collections::BTreeMap<String, usize>, Vec<String>) {
    let test = test_only_files(src);
    let (mut counts, mut unread) = (std::collections::BTreeMap::new(), Vec::new());
    for (path, text) in src
        .iter()
        .filter(|(p, _)| !test.contains(*p) && REFRESH_ROOTS.iter().any(|r| p.starts_with(r)))
    {
        match refreshes_outside_tests(text) {
            Some(0) => {}
            Some(n) => {
                counts.insert(path.clone(), n);
            }
            None => unread.push(path.clone()),
        }
    }
    (counts, unread)
}

fn refresh_drift(
    counts: &std::collections::BTreeMap<String, usize>,
    base: &std::collections::BTreeMap<String, usize>,
) -> Vec<String> {
    let mut paths: std::collections::BTreeSet<&String> = counts.keys().collect();
    paths.extend(base.keys());
    paths
        .into_iter()
        .filter_map(|p| {
            let now = counts.get(p).copied().unwrap_or(0);
            let was = base.get(p).copied().unwrap_or(0);
            match now.cmp(&was) {
                std::cmp::Ordering::Greater => Some(format!(
                    "{p} has {now} window refreshes, {was} allowed: notify the entity that changed (`cx.notify()`), \
                     so only the views that read it draw again"
                )),
                std::cmp::Ordering::Less if now == 0 => Some(format!(
                    "{p} has no window refresh now: delete its line from {REFRESH_BASELINE}"
                )),
                std::cmp::Ordering::Less => Some(format!(
                    "{p} has {now} window refreshes now: lower its line in {REFRESH_BASELINE} from {was} to {now}"
                )),
                std::cmp::Ordering::Equal => None,
            }
        })
        .collect()
}

/// A window refresh redraws every view in the window, the open chat with it. The count of `.refresh()` and
/// `.refresh_windows()` outside tests in the app's kit, scenes and shell never rises: each file's count is in
/// `refresh_baseline.txt`, and a file that drops below its line fails too until the line is lowered.
#[test]
fn window_refreshes_never_rise_in_the_app() {
    let (counts, unread) = refresh_counts(&unwrap_sources());
    assert!(
        unread.is_empty(),
        "the test cut lost its place in: {unread:?}"
    );
    assert!(
        !counts.is_empty(),
        "no refresh was read under {REFRESH_ROOTS:?}"
    );
    let base = unwrap_baseline(
        &std::fs::read_to_string(root().join(REFRESH_BASELINE)).expect("the baseline"),
    );
    let drift = refresh_drift(&counts, &base);
    assert!(drift.is_empty(), "{}", drift.join("\n"));
}

/// The ratchet's controls on the real tree: one more `window.refresh()` or `cx.refresh_windows()` in a product file
/// under each root, and in one that has none, is named with its new count; the same calls in a `#[cfg(test)]` item, a
/// comment or a string, a file outside the roots, or a method merely named like one (`refresh_all()`) are not counted.
#[test]
fn the_refresh_ratchet_sees_a_planted_refresh_and_not_one_in_test_code() {
    let src = unwrap_sources();
    let (counts, _) = refresh_counts(&src);
    let test = test_only_files(&src);
    let product: Vec<&String> = src.keys().filter(|p| !test.contains(*p)).collect();
    let mut targets: Vec<&String> = REFRESH_ROOTS
        .iter()
        .map(|r| {
            *product
                .iter()
                .find(|p| p.starts_with(r))
                .expect("a product file under each root")
        })
        .collect();
    targets.push(
        product
            .iter()
            .find(|p| REFRESH_ROOTS.iter().any(|r| p.starts_with(r)) && !counts.contains_key(**p))
            .expect("a product file with no refresh"),
    );
    targets.sort();
    targets.dedup();
    for (planted, adds) in [
        ("\nfn planted(window: &mut gpui::Window) {\n    window.refresh();\n}\n", 1),
        ("\nfn planted(cx: &mut gpui::App) {\n    cx.refresh_windows();\n    cx.update(|cx| cx.refresh_windows());\n}\n", 2),
    ] {
        let mut more = src.clone();
        for t in &targets {
            more.get_mut(*t).expect("the file").push_str(planted);
        }
        let drift = refresh_drift(&refresh_counts(&more).0, &counts);
        assert_eq!(drift.len(), targets.len(), "{drift:?}");
        for (t, line) in targets.iter().zip(&drift) {
            let n = counts.get(*t).copied().unwrap_or(0);
            assert!(line.starts_with(&format!("{t} has {} ", n + adds)), "{line}");
        }
    }

    let quiet = "\n#[cfg(test)]\nmod planted {\n    fn p(w: &mut gpui::Window) { w.refresh(); }\n}\n\
                 // window.refresh()\nconst S: &str = \"cx.refresh_windows()\";\nfn q(s: &S) { s.refresh_all(); }\n";
    let mut gated = src.clone();
    for t in &targets {
        gated.get_mut(*t).expect("the file").push_str(quiet);
    }
    let outside = product
        .iter()
        .find(|p| !REFRESH_ROOTS.iter().any(|r| p.starts_with(r)))
        .expect("a product file outside the roots");
    gated
        .get_mut(*outside)
        .expect("the file")
        .push_str("\nfn p(w: &mut gpui::Window) { w.refresh(); }\n");
    assert!(refresh_drift(&refresh_counts(&gated).0, &counts).is_empty());
}
