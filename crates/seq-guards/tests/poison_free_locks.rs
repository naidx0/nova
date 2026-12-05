//! A panic in one run is to end that run only, so nothing it held may break the runs after it.
//!
//! Locks: every crate under `crates/` or `native/` whose product code depends on sequence-core takes `Mutex`, `RwLock`
//! and `Condvar` from `sequence_core::sync` (crates/core/src/sync.rs), never from `std::sync`. std's locks poison: a
//! panic while one is held makes every later `.lock().unwrap()` (or `Condvar::wait`) on it panic too, in every run,
//! until the app restarts. The crate set comes from each Cargo.toml: core itself, and each crate that names it under
//! `[dependencies]` (a dev-dependency does not count).
//!
//! Transactions: product code in the same crates opens no SQLite transaction or savepoint with raw SQL. A raw `BEGIN`
//! that a panic unwinds through stays open, and every later write on that connection is never committed. Use
//! `rusqlite::Transaction` or core's `store::Savepoint`, which roll back when dropped.
use std::path::{Path, PathBuf};

/// The lock type itself is the one file that wraps std's.
const LOCK_EXEMPT: &[&str] = &["crates/core/src/sync.rs"];

/// Raw transaction statements allowed per file: the `Savepoint` guard (SAVEPOINT, RELEASE, two ROLLBACK TO).
const RAW_SQL_ALLOWED: &[(&str, usize)] = &[("crates/core/src/store.rs", 4)];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Crates under `crates/` and `native/` (repo-relative) whose Cargo.toml names sequence-core as its own package or
/// under a `dependencies` table (`[dependencies]`, `[target.'..'.dependencies]`), not `[dev-dependencies]` or
/// `[build-dependencies]`: only those can name it in their src.
fn subject_crates(root: &Path) -> Vec<String> {
    let mut out = vec![];
    let dirs = ["crates", "native"]
        .iter()
        .filter_map(|d| std::fs::read_dir(root.join(d)).ok().map(|rd| (d, rd)));
    for (d, e) in dirs.flat_map(|(d, rd)| rd.flatten().map(move |e| (d, e))) {
        let Ok(toml) = std::fs::read_to_string(e.path().join("Cargo.toml")) else {
            continue;
        };
        let mut table = "";
        let names_core = toml.lines().any(|l| {
            let l = l.trim();
            if l.starts_with('[') {
                table = l;
            }
            let product = table == "[dependencies]"
                || (table.starts_with("[target.") && table.ends_with(".dependencies]"));
            l == "name = \"sequence-core\""
                || (product
                    && l.strip_prefix("sequence-core")
                        .is_some_and(|r| r.starts_with([' ', '=', '.'])))
        });
        if names_core {
            out.push(format!("{d}/{}", e.file_name().to_string_lossy()));
        }
    }
    out.sort();
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "fixtures") {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// The text with each `//` comment blanked out, so line numbers and offsets stay the same.
fn without_comments(s: &str) -> String {
    s.lines()
        .map(|l| match l.find("//") {
            Some(i) if !l[..i].contains('"') => format!("{}{}", &l[..i], " ".repeat(l.len() - i)),
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The item that follows a path segment at `at`: one identifier, or a whole `{...}` group.
fn path_item(s: &str, at: usize) -> &str {
    let rest = s[at..].trim_start();
    if rest.starts_with('{') {
        let mut depth = 0;
        for (i, c) in rest.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &rest[..=i];
                    }
                }
                _ => {}
            }
        }
        rest
    } else {
        let end = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
        &rest[..end]
    }
}

fn names_a_lock(item: &str) -> bool {
    item.split(|c: char| !is_ident(c))
        .any(|w| w == "Mutex" || w == "RwLock" || w == "Condvar")
}

/// Lines (1-based) that name std's `Mutex` or `RwLock`: as a path (`std::sync::Mutex<..>`), or in a `use std::` tree
/// (`use std::sync::{Arc, Mutex}`, `use std::{sync::RwLock, ..}`). `MutexGuard` and the other guard types are fine.
fn std_locks(s: &str) -> Vec<usize> {
    let s = without_comments(s);
    let line_of = |at: usize| s[..at].matches('\n').count() + 1;
    let mut out = vec![];
    for (at, _) in s.match_indices("std::sync::") {
        if names_a_lock(path_item(&s, at + "std::sync::".len())) {
            out.push(line_of(at));
        }
    }
    for (at, _) in s.match_indices("use std::") {
        let end = s[at..].find(';').map_or(s.len(), |i| at + i);
        let stmt = &s[at..end];
        for (i, _) in stmt.match_indices("sync::") {
            let nested = stmt[..i].ends_with(|c: char| c == '{' || c == ',' || c.is_whitespace());
            if nested && names_a_lock(path_item(stmt, i + "sync::".len())) {
                out.push(line_of(at + i));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Whether a line opens an item (`mod`, `fn`, `impl`, `use`, a macro and the rest, after any `pub` or qualifier), as
/// opposed to a struct field, a literal's field or a statement.
fn heads_item(line: &str) -> bool {
    let mut l = line.trim_start();
    if let Some(rest) = l.strip_prefix("pub") {
        l = match rest.strip_prefix('(') {
            Some(scoped) => scoped.split_once(')').map_or(rest, |(_, r)| r),
            None => rest,
        }
        .trim_start();
    }
    for qualifier in ["async ", "unsafe ", "extern \"C\" "] {
        l = l.strip_prefix(qualifier).unwrap_or(l);
    }
    let keyword = [
        "mod ", "fn ", "impl ", "impl<", "use ", "struct ", "enum ", "trait ", "type ", "static ",
        "const ", "union ", "extern ",
    ];
    keyword.iter().any(|k| l.starts_with(k))
        || l.split_once('!')
            .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(is_ident))
}

/// The file with its test code blanked, line for line: all of a file under `tests/` or named `tests.rs`, and what
/// `#[cfg(test)]` gates in any other file. A gated item ends on its first line when that line ends with `;`, otherwise
/// at the first line at the attribute's indent that opens with a closing bracket (the tree is rustfmt-formatted). A
/// gated field or statement is the one line after the attribute.
fn product_part(rel: &str, s: &str) -> String {
    if rel.split('/').any(|p| p == "tests") || rel.ends_with("/tests.rs") {
        return String::new();
    }
    let lines: Vec<&str> = s.lines().collect();
    let mut keep = vec![true; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "#[cfg(test)]" {
            i += 1;
            continue;
        }
        let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
        let mut end = i + 1;
        while end < lines.len() && lines[end].trim_start().starts_with("#[") {
            end += 1;
        }
        if end < lines.len() && heads_item(lines[end]) && !lines[end].trim_end().ends_with(';') {
            end += 1;
            while end < lines.len()
                && !(lines[end].starts_with(indent)
                    && lines[end][indent.len()..].starts_with(['}', ')', ']']))
            {
                end += 1;
            }
        }
        for k in keep.iter_mut().take((end + 1).min(lines.len())).skip(i) {
            *k = false;
        }
        i = end + 1;
    }
    lines
        .iter()
        .zip(keep)
        .map(|(l, k)| if k { *l } else { "" })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Lines (1-based) of string literals that open with a transaction statement: `"BEGIN ..."`, `"SAVEPOINT ..."` and the
/// rest. A trigger's `... BEGIN SELECT ... END` or a key's `-----BEGIN` does not open with one.
fn raw_transactions(s: &str) -> Vec<usize> {
    let mut out = vec![];
    for (n, line) in s.lines().enumerate() {
        let opens = line.split('"').skip(1).step_by(2).any(|lit| {
            let first = lit.split(|c: char| !is_ident(c)).next().unwrap_or("");
            matches!(
                first,
                "BEGIN" | "SAVEPOINT" | "COMMIT" | "ROLLBACK" | "RELEASE" | "END"
            )
        });
        if opens {
            out.push(n + 1);
        }
    }
    out
}

fn rel(root: &Path, f: &Path) -> String {
    f.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn subject_files(root: &Path) -> Vec<PathBuf> {
    let mut files = vec![];
    for c in subject_crates(root) {
        rust_files(&root.join(c), &mut files);
    }
    files.sort();
    files
}

#[test]
fn crates_on_core_take_their_locks_from_sequence_core_sync() {
    let root = seq_guards::repo_root();
    let files = subject_files(&root);
    assert!(
        files.len() > 100,
        "the scan found only {} files",
        files.len()
    );
    let mut found = vec![];
    for f in &files {
        let rel = rel(&root, f);
        if LOCK_EXEMPT.contains(&rel.as_str()) {
            continue;
        }
        let Ok(s) = std::fs::read_to_string(f) else {
            continue;
        };
        for line in std_locks(&s) {
            found.push(format!("{rel}:{line}"));
        }
    }
    assert!(
        found.is_empty(),
        "std's Mutex, RwLock or Condvar in a crate on sequence-core: a panic while it is held breaks every later run \
         that takes it. Use sequence_core::sync::{{Mutex, RwLock, Condvar}} (crates/core/src/sync.rs), same API:\n{}",
        found.join("\n")
    );
}

#[test]
fn product_code_opens_no_raw_transaction() {
    let root = seq_guards::repo_root();
    let mut found = vec![];
    for f in subject_files(&root) {
        let rel = rel(&root, &f);
        let Ok(s) = std::fs::read_to_string(&f) else {
            continue;
        };
        let lines = raw_transactions(&product_part(&rel, &s));
        let allowed = RAW_SQL_ALLOWED
            .iter()
            .find(|(p, _)| *p == rel)
            .map_or(0, |(_, n)| *n);
        if lines.len() > allowed {
            for line in lines {
                found.push(format!("{rel}:{line}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "raw transaction SQL in product code: a panic unwinding through it leaves the transaction open. Use \
         rusqlite::Transaction (new_unchecked for a shared connection) or store::Savepoint:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_crate_set_is_read_from_the_cargo_files() {
    let crates = subject_crates(&seq_guards::repo_root());
    for c in [
        "crates/core",
        "crates/seq-mcp",
        "crates/seq-providers",
        "crates/seq-shell",
        "native/data",
    ] {
        assert!(
            crates.contains(&c.to_string()),
            "{c} missing from {crates:?}"
        );
    }
    // seq-guards has no dependencies and seq-usage does not depend on core; seq-relay and the native scenes reach it only
    // in their tests.
    for c in [
        "crates/seq-guards",
        "crates/seq-relay",
        "crates/seq-usage",
        "native/scenes",
    ] {
        assert!(!crates.contains(&c.to_string()), "{c} in {crates:?}");
    }
}

#[test]
fn the_lock_scan_finds_each_planted_form_and_passes_the_clean_ones() {
    let planted = "use std::sync::Mutex;\n\
                   use std::sync::{Arc, RwLock};\n\
                   use std::sync::{\n    atomic::AtomicBool,\n    Arc,\n    Mutex,\n};\n\
                   use std::{collections::HashMap, sync::{Arc, Mutex}};\n\
                   static A: std::sync::Mutex<u8> = std::sync::Mutex::new(0);\n\
                   fn f(_: &std::sync::RwLock<u8>) {}\n\
                   use std::sync::Mutex as StdMutex;\n\
                   type Shared = (std::sync::Mutex<u8>, std::sync::Condvar);\n\
                   use std::sync::{Arc, Condvar};\n";
    assert_eq!(std_locks(planted), [1, 2, 3, 8, 9, 10, 11, 12, 13]);
    let clean = "use sequence_core::sync::{Mutex, RwLock};\n\
                 use std::sync::{Arc, MutexGuard, OnceLock};\n\
                 use std::sync::RwLockReadGuard;\n\
                 use tokio::sync::Mutex;\n\
                 use std::{collections::HashMap, fmt};\n\
                 // std::sync::Mutex poisons, which is why\n\
                 let m = Mutex::new(0); // not std::sync::Mutex\n\
                 fn g(_: std::sync::MutexGuard<'_, u8>) {}\n";
    assert_eq!(std_locks(clean), Vec::<usize>::new());
}

#[test]
fn the_transaction_scan_finds_raw_statements_and_skips_triggers_keys_and_tests() {
    let planted = "conn.execute_batch(\"BEGIN IMMEDIATE\")?;\n\
                   conn.execute_batch(&format!(\"SAVEPOINT {name}\"))?;\n\
                   conn.execute_batch(\"COMMIT\")?;\n\
                   let _ = conn.execute_batch(\"ROLLBACK\");\n";
    assert_eq!(raw_transactions(planted), [1, 2, 3, 4]);
    let clean =
        "conn.execute_batch(\"CREATE TRIGGER t AFTER INSERT ON m BEGIN SELECT 1; END;\")?;\n\
                 while let Some(i) = rest.find(\"-----BEGIN \") {}\n\
                 let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate)?;\n";
    assert_eq!(raw_transactions(clean), Vec::<usize>::new());
    // A gated `use` early in a file hides nothing after it; a gated test module is skipped whole.
    let mixed = "#[cfg(test)]\n\
                 pub(crate) use helper;\n\
                 fn open(c: &Connection) {\n\
                 \x20   c.execute_batch(\"SAVEPOINT x\").unwrap();\n\
                 }\n\
                 #[cfg(test)]\n\
                 #[allow(dead_code)]\n\
                 mod tests {\n\
                 \x20   fn hold(c: &Connection) {\n\
                 \x20       c.execute_batch(\"BEGIN IMMEDIATE\").unwrap();\n\
                 \x20   }\n\
                 }\n\
                 fn after(c: &Connection) {\n\
                 \x20   c.execute_batch(\"COMMIT\").unwrap();\n\
                 }\n";
    assert_eq!(
        raw_transactions(&product_part("crates/x/src/a.rs", mixed)),
        [4, 14]
    );
    // A gated struct field or statement is one line of test code, not an item: what follows it is still product code.
    let fields = "fn make(c: &Connection) -> X {\n\
                  \x20   #[cfg(test)]\n\
                  \x20   count(c);\n\
                  \x20   X {\n\
                  \x20       #[cfg(test)]\n\
                  \x20       ledger: Arc::default(),\n\
                  \x20       conn: c.execute_batch(\"BEGIN\"),\n\
                  \x20   }\n\
                  }\n\
                  fn later(c: &Connection) {\n\
                  \x20   c.execute_batch(\"COMMIT\").unwrap();\n\
                  }\n";
    assert_eq!(
        raw_transactions(&product_part("crates/x/src/a.rs", fields)),
        [7, 11]
    );
    assert_eq!(product_part("crates/x/tests/a.rs", "\"BEGIN\""), "");
}
