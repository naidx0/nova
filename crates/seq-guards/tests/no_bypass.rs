//! System design slice 8, the no-bypass guard. Every tool call of a run is judged by the approval hub because the agent
//! CLI asks before it acts. A vendor switch that turns the CLI's own permission checks off takes the hub out of the
//! run, so each one is named in product code only where Skip, the mode whose purpose is that, puts it on a command
//! line. [`KNOWN`] is those places and it only shrinks: a new site fails here, and so does a stale entry.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SWITCHES: &[&str] = &[
    "bypassPermissions",
    "dangerously-skip-permissions",
    "dangerously-bypass",
    "--yolo",
    "danger-full-access",
];
/// The call that puts them on a one-shot run's command line: no product code makes it.
const DOOR: &str = ".with_permission(";

/// Where product code names a switch, and how often. Remove an entry when its site goes; never add one.
const KNOWN: &[(&str, &str, usize)] = &[
    // `AgentSpec::with_permission`: returns at once unless the mode is Skip.
    ("crates/core/src/runner.rs", "bypassPermissions", 1),
    ("crates/core/src/runner.rs", "danger-full-access", 1),
    ("crates/core/src/runner.rs", "--yolo", 1),
    // `policy_for_with`: the `Mode::Skip` arm alone.
    ("crates/seq-providers/src/codex.rs", "danger-full-access", 1),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(name.as_ref(), "target" | "node_modules" | ".git" | "tests") {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out.push(path);
        }
    }
}

/// `source` with its comments blanked and, unless `strings`, the insides of its string and char literals too. One char
/// out for each char in, line breaks kept.
fn scan(source: &str, strings: bool) -> Vec<char> {
    let c: Vec<char> = source.chars().collect();
    let mut out = Vec::with_capacity(c.len());
    let mut i = 0;
    while i < c.len() {
        let at = |k: usize| c.get(i + k).copied();
        let word_before = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        let hashes = (1..).take_while(|&k| at(k) == Some('#')).count();
        let (end, comment) = if at(0) == Some('/') && at(1) == Some('/') {
            let end = (i..c.len()).find(|&k| c[k] == '\n');
            (end.unwrap_or(c.len()), true)
        } else if at(0) == Some('/') && at(1) == Some('*') {
            let (mut depth, mut k) = (0, i);
            while k + 1 < c.len() {
                match (c[k], c[k + 1]) {
                    ('/', '*') => (depth, k) = (depth + 1, k + 2),
                    ('*', '/') if depth == 1 => break,
                    ('*', '/') => (depth, k) = (depth - 1, k + 2),
                    _ => k += 1,
                }
            }
            (k + 2, true)
        } else if at(0) == Some('r') && !word_before && at(1 + hashes) == Some('"') {
            let close: Vec<char> = std::iter::once('"')
                .chain("#".repeat(hashes).chars())
                .collect();
            let end = (i + 2 + hashes..c.len()).find(|&k| c[k..].starts_with(&close));
            (end.map_or(c.len(), |k| k + close.len()), false)
        } else if at(0) == Some('"') {
            let mut k = i + 1;
            while k < c.len() && c[k] != '"' {
                k += if c[k] == '\\' { 2 } else { 1 };
            }
            (k + 1, false)
        } else if at(0) == Some('\'') && at(1) == Some('\\') {
            let end = (i + 3..c.len()).find(|&k| c[k] == '\'');
            (end.map_or(c.len(), |k| k + 1), false)
        } else if at(0) == Some('\'') && at(2) == Some('\'') {
            (i + 3, false)
        } else {
            out.push(c[i]);
            i += 1;
            continue;
        };
        for ch in &c[i..end.min(c.len())] {
            let keep = *ch == '\n' || (strings && !comment);
            out.push(if keep { *ch } else { ' ' });
        }
        i = end;
    }
    out
}

/// `source`'s product code with its strings: no comment, and no item under `#[cfg(test)]` (found in the text with the
/// literals blanked, so a brace in a string ends nothing).
fn product(source: &str) -> String {
    let test: Vec<char> = "#[cfg(test)]".chars().collect();
    let (code, text) = (scan(source, false), scan(source, true));
    let (mut out, mut i) = (String::new(), 0);
    while i < code.len() {
        if !code[i..].starts_with(&test) {
            out.push(text[i]);
            i += 1;
            continue;
        }
        let mut k = i + test.len();
        while k < code.len() && !matches!(code[k], '{' | ';') {
            k += 1;
        }
        let mut depth = 0;
        while k < code.len() {
            depth += match code[k] {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            k += 1;
            if depth == 0 {
                break;
            }
        }
        i = k;
    }
    out
}

/// How often `source`'s product code names each switch, and how often it goes through the door.
fn named(source: &str) -> BTreeMap<&'static str, usize> {
    let code = product(source);
    let all = SWITCHES.iter().chain([&DOOR]);
    all.map(|s| (*s, code.matches(s).count()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

#[test]
fn a_switch_that_turns_a_clis_own_checks_off_is_named_only_where_skip_sets_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap();
    let mut files = vec![];
    for dir in ["crates", "native"] {
        rust_files(&root.join(dir), &mut files);
    }
    files.retain(|f| !f.components().any(|c| c.as_os_str() == "seq-guards"));
    assert!(files.len() > 300, "the scan found {} files", files.len());
    let mut found = BTreeMap::new();
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy();
        let rel = rel.replace('\\', "/");
        for (switch, n) in named(&std::fs::read_to_string(f).unwrap()) {
            found.insert((rel.clone(), switch), n);
        }
    }
    let known = KNOWN.iter().map(|(f, s, n)| ((f.to_string(), *s), *n));
    let known: BTreeMap<_, _> = known.collect();
    assert_eq!(
        found, known,
        "left: what product code names. A site not on the right takes the approval hub out of a run: go through the \
         run's mode instead. An entry on the right with no site: remove it from KNOWN."
    );
}

#[test]
fn a_planted_bypass_is_found_and_a_comment_or_a_test_is_not() {
    let count = |source: &str| named(source).values().sum::<usize>();
    assert_eq!(
        count(r#"fn f(c: &mut Cmd) { c.arg("--dangerously-skip-permissions"); }"#),
        1
    );
    assert_eq!(
        count("fn f() { let a = r#\"--yolo\"#; let b = spec.with_permission(k, m); }"),
        2
    );
    assert_eq!(
        count("// \"--yolo\" is never passed\nfn f() {} /* bypassPermissions */"),
        0
    );
    let tested =
        "#[cfg(test)]\nmod tests {\n    const B: &str = \"}\";\n    fn t() { \"--yolo\"; }\n}\n";
    assert_eq!(count(tested), 0);
    let after = format!("{tested}fn real() {{ run(\"danger-full-access\"); }}\n");
    assert_eq!(named(&after), BTreeMap::from([("danger-full-access", 1)]));
    assert_eq!(
        count("#[cfg(test)]\nmod tests;\nfn real() { \"--yolo\"; }"),
        1
    );
}
