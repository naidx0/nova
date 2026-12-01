//! Two standing rules, checked on the real tree:
//! 1. seqd stays under its size budget because no network crate reaches it: walk every manifest seqd's build
//!    reads (path dependencies from crates/daemon) and find none of the peer or network crates.
//! 2. This crate never opens files, spawns processes, or touches accounts or credentials (AGENTS.md rule 4):
//!    machine keys go through `KeyVault` (the OS credential store), never a file.
use std::path::{Path, PathBuf};

const NETWORK: [&str; 6] = [
    "seq-peer",
    "seq-relay",
    "tungstenite",
    "iroh",
    "quinn",
    "rustls",
];
const FORBIDDEN_SRC: [&str; 14] = [
    "std::fs",
    "fs::",
    "File::open",
    "OpenOptions",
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

fn forbidden_in(text: &str) -> Vec<&'static str> {
    FORBIDDEN_SRC
        .iter()
        .copied()
        .filter(|b| text.contains(b))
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
        let s = std::fs::read_to_string(&p).unwrap();
        read += 1;
        let hits = forbidden_in(&s);
        assert!(hits.is_empty(), "{} uses {hits:?}", p.display());
    }
    assert!(
        read >= 10,
        "only {read} source files read: is the path right?"
    );
    // Positive control: the scan finds a planted read.
    assert_eq!(
        forbidden_in("let k = std::fs::read(\"auth.json\");"),
        ["std::fs", "fs::", "auth.json"]
    );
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
            b'<' if *depth == 0 => {
                *angle += 1;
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
