//! An invite that stays on this computer reaches nobody. The one-machine member transport (`sequence_core::members::
//! Loopback`, held in the app as `seq_shell::team::NET`) may be named in product code under `crates/` only where
//! `ALLOWED` says, each with its reason. A new use, a renamed import or a split line shows as a line this list does not
//! hold; a use that goes shows as a line the list holds and the tree does not.

use seq_guards::repo_root;
use std::path::{Path, PathBuf};

/// (file, the line trimmed, why it may name the loopback). Equal lines in one file are listed once each.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "crates/core/src/members.rs",
        "pub struct Loopback {",
        "the type itself",
    ),
    (
        "crates/core/src/members.rs",
        "impl MemberTransport for Loopback {",
        "the type itself",
    ),
    (
        "crates/seq-shell/src/team.rs",
        "Invite, Loopback, Member, MemberError, MemberTransport, NotSent, Role, SharedAgent,",
        "the import NET is built from",
    ),
    (
        "crates/seq-shell/src/team.rs",
        "pub static NET: LazyLock<Loopback> = LazyLock::new(Loopback::default);",
        "the app's one loopback",
    ),
    (
        "crates/seq-shell/src/team.rs",
        "&*NET,",
        "members_accept with no relay set: an accept, never an invite",
    ),
    (
        "crates/daemon/src/cli.rs",
        "use sequence_core::members::{Loopback, Role};",
        "seqd members and seqd workspaces, without --relay: a known gap, its own change",
    ),
    (
        "crates/daemon/src/cli.rs",
        "use sequence_core::members::{Loopback, Role};",
        "the same, second command",
    ),
    (
        "crates/daemon/src/cli.rs",
        "None => Box::new(Loopback::default()),",
        "seqd members invite without --relay: a known gap, its own change",
    ),
    (
        "crates/daemon/src/cli.rs",
        "None => Box::new(Loopback::default()),",
        "seqd workspaces invite without --relay: a known gap, its own change",
    ),
    (
        "crates/seq-accounts/src/oauth.rs",
        "Loopback(Endpoints),",
        "another Loopback: an OAuth redirect to this computer, not a member transport",
    ),
    (
        "crates/seq-accounts/src/oauth.rs",
        "support: Support::Loopback(Endpoints {",
        "the OAuth redirect, as above",
    ),
    (
        "crates/seq-accounts/src/oauth.rs",
        "matches!(row(provider).map(|r| r.support), Some(Support::Loopback(_)))",
        "the OAuth redirect, as above",
    ),
    (
        "crates/seq-accounts/src/oauth.rs",
        "Support::Loopback(ep) => ep,",
        "the OAuth redirect, as above",
    ),
    (
        "crates/seq-accounts/src/oauth.rs",
        "let Support::Loopback(ep) = r.support else {",
        "the OAuth redirect, as above",
    ),
];

const WORDS: [&str; 2] = ["NET", "Loopback"];

fn whole_word(line: &str, word: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(word).any(|(i, _)| {
        let before = line[..i].chars().next_back();
        let after = line[i + word.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

/// The lines of one file's product code (before its `#[cfg(test)] mod`, comments skipped) that name a word.
fn hits(src: &str) -> Vec<String> {
    let product = src.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
    product
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .filter(|l| WORDS.iter().any(|w| whole_word(l, w)))
        .map(str::to_string)
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if p.is_dir() {
            if !["tests", "target", "benches", "examples"].contains(&name) {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

#[test]
fn only_the_listed_places_name_the_member_loopback() {
    // Positive controls: each way of naming it is found.
    assert_eq!(hits("fn a() {\n    f(&*NET, x)\n}\n"), ["f(&*NET, x)"]);
    assert_eq!(hits("fn a() {\n    f(&NET)\n}\n"), ["f(&NET)"]);
    assert_eq!(
        hits("fn a() {\n    t.send(&Loopback::default())\n}\n"),
        ["t.send(&Loopback::default())"]
    );
    assert_eq!(
        hits("use sequence_core::members::Loopback as Here;\n"),
        ["use sequence_core::members::Loopback as Here;"]
    );
    assert_eq!(
        hits("f(\n    &*crate::team::NET,\n)\n"),
        ["&*crate::team::NET,"]
    );
    // Negative controls: a comment, a longer identifier, and a test module are not product uses.
    assert!(hits("// &*NET\n/// [`Loopback`]\nlet NETWORK = LoopbackAddr;\n").is_empty());
    assert!(
        hits("fn a() {}\n#[cfg(test)]\nmod tests {\n    f(&Loopback::default())\n}\n").is_empty()
    );

    let root = repo_root();
    let mut files = vec![];
    rust_files(&root.join("crates"), &mut files);
    files.sort();
    let mut found: Vec<(String, String)> = vec![];
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("crates/seq-guards/") {
            continue;
        }
        let src = std::fs::read_to_string(f).unwrap();
        found.extend(hits(&src).into_iter().map(|l| (rel.clone(), l)));
    }
    assert!(
        found.iter().any(|(f, _)| f == "crates/core/src/members.rs"),
        "the scan reaches the type's home: {found:?}"
    );
    let mut allowed: Vec<(String, String)> = ALLOWED
        .iter()
        .map(|(f, l, _)| (f.to_string(), l.to_string()))
        .collect();
    allowed.sort();
    found.sort();
    let new: Vec<_> = found.iter().filter(|x| !allowed.contains(x)).collect();
    let gone: Vec<_> = allowed.iter().filter(|x| !found.contains(x)).collect();
    assert!(
        new.is_empty() && gone.is_empty() && found.len() == allowed.len(),
        "the member loopback is named where ALLOWED does not say (an invite sent through it reaches nobody): {new:#?}\nlisted but gone: {gone:#?}"
    );
}
