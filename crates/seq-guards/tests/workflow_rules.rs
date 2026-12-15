//! Repeated mistakes, turned into checks (docs/archive/RECALL-REPORT.md; AGENTS.md "make the codebase make it impossible").
//! Five text scans, each with a positive control (the original mistake, planted) and a negative control (the clean form):
//! 1. no skipped, ignored or focused tests (a test weakened to go green: VERIFICATION.md "Never loosen")
//! 2. no check-mark or emoji glyphs in UI or shell source (the owner's "check mark" complaint: icons come from the icon set)
//! 3. no tautological assertions: the same call-free expression on both sides (research item 7). `f(x)` against `f(x)` is a
//!    determinism check and passes; `r.status` against `r.status` cannot fail
//! 4. no blanket `git add`, and no gate piped through tail or head (AGENTS.md sections 4 and 5)
//! 5. no junction or symlink onto node_modules (AGENTS.md section 3: removing the worktree empties the real checkout)
//!
//! The scans read text only. The markers are built from parts below so this file never contains one whole.
use std::path::{Path, PathBuf};

const SKIP_DIRS: [&str; 6] = ["node_modules", "target", "dist", ".git", "gen", "fixtures"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file under `dir` with one of `exts`, as (path, text). This file is skipped: it spells the markers out.
fn files(dir: &Path, exts: &[&str], out: &mut Vec<(PathBuf, String)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) {
                files(&p, exts, out);
            }
        } else if name != "workflow_rules.rs"
            && p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        {
            if let Ok(b) = std::fs::read(&p) {
                out.push((p, String::from_utf8_lossy(&b).into_owned()));
            }
        }
    }
}

fn tree(dirs: &[&str], exts: &[&str]) -> Vec<(PathBuf, String)> {
    let mut out = vec![];
    for d in dirs {
        files(&root().join(d), exts, &mut out);
    }
    out
}

fn is_comment(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || t.starts_with('*') || t.starts_with("/*")
}

/// Shell and PowerShell comments too (`#`): not for Rust, where `#[...]` is an attribute.
fn is_script_comment(line: &str) -> bool {
    is_comment(line) || line.trim_start().starts_with('#')
}

// ---------------------------------------------------------------- 1. skipped, ignored or focused tests

fn skip_markers() -> Vec<String> {
    vec![
        ["#[", "ignore"].concat(),
        ["test", ".skip("].concat(),
        ["it", ".skip("].concat(),
        ["describe", ".skip("].concat(),
        ["test", ".only("].concat(),
        ["it", ".only("].concat(),
        ["describe", ".only("].concat(),
        ["test", ".fixme("].concat(),
        ["test", ".todo("].concat(),
        ["x", "it("].concat(),
        ["x", "test("].concat(),
        ["skip", ": true"].concat(),
        ["t", ".skip("].concat(),
    ]
}

/// (line number, marker) for each skip, ignore or focus marker on a non-comment line.
fn skipped_tests(src: &str) -> Vec<(usize, String)> {
    let markers = skip_markers();
    let mut hits = vec![];
    for (i, l) in src.lines().enumerate() {
        if is_comment(l) {
            continue;
        }
        for m in &markers {
            // `xit(` must start a call, not end an identifier (`exit(`, `fixit(`).
            let found = l.match_indices(m.as_str()).any(|(at, _)| {
                !(m.starts_with('x') && at > 0 && l.as_bytes()[at - 1].is_ascii_alphanumeric())
                    && !(m == "t.skip(" && at > 0 && {
                        let c = l.as_bytes()[at - 1];
                        c.is_ascii_alphanumeric() || c == b'_' || c == b'.'
                    })
            });
            if found {
                hits.push((i + 1, m.clone()));
            }
        }
    }
    hits
}

#[test]
fn no_test_is_skipped_ignored_or_focused() {
    let all = tree(
        &["crates", "tests", "scripts", "tools"],
        &["rs", "mjs", "ts", "tsx", "js"],
    );
    assert!(all.len() > 100, "only {} files scanned", all.len());
    let bad: Vec<String> = all
        .iter()
        .flat_map(|(p, s)| {
            skipped_tests(s)
                .into_iter()
                .map(move |(n, m)| format!("{}:{n} {m}", p.display()))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "a test is skipped or focused (never loosen a test to go green): {bad:?}"
    );
}

#[test]
fn skipped_test_scan_finds_the_planted_cases_and_passes_the_clean_ones() {
    let ign = ["#[", "ignore]\n#[test]\nfn slow() {}"].concat();
    assert_eq!(skipped_tests(&ign).len(), 1);
    assert_eq!(
        skipped_tests(&["test", ".skip('x', () => {})"].concat()).len(),
        1
    );
    assert_eq!(skipped_tests(&["  it", ".only('x', f)"].concat()).len(), 1);
    assert_eq!(skipped_tests(&["x", "it('x', f)"].concat()).len(), 1);
    assert_eq!(
        skipped_tests(&["const o = { ", "skip: true }"].concat()).len(),
        1
    );
    // Negative controls: iterator skip, exit(), a comment that names the marker, a normal test.
    assert!(skipped_tests("let a = v.iter().skip(1);").is_empty());
    assert!(skipped_tests("process.exit(1); fixit(2);").is_empty());
    assert!(skipped_tests(&["// never ", "test", ".skip("].concat()).is_empty());
    assert!(skipped_tests("test('works', () => {});\n#[test]\nfn fast() {}").is_empty());
}

// ---------------------------------------------------------------- 2. check marks and emoji in source

fn is_glyph(c: char) -> bool {
    matches!(
        c as u32,
        0x2705
            | 0x2713
            | 0x2714
            | 0x2611
            | 0x2717
            | 0x2718
            | 0x274C
            | 0x274E
            | 0x2B50
            | 0x26A0
            | 0x1F300..=0x1FAFF
    )
}

fn glyph_lines(src: &str) -> Vec<(usize, char)> {
    src.lines()
        .enumerate()
        .filter_map(|(i, l)| l.chars().find(|c| is_glyph(*c)).map(|c| (i + 1, c)))
        .collect()
}

#[test]
fn no_check_mark_or_emoji_glyphs_in_ui_or_shell_source() {
    // The old shell's UI source is gone (issue #230). Scenes fixture chat content legitimately
    // carries emoji, so the scan covers the shell entry and the kit's chrome source only,
    // skipping per-file test modules.
    let all: Vec<(PathBuf, String)> = tree(
        &["desktop/src", "crates/seq-bridge/src"],
        &["rs", "tsx", "ts"],
    )
    .into_iter()
    .filter(|(p, _)| p.file_name() != Some(std::ffi::OsStr::new("tests.rs")))
    .map(|(p, s)| {
        let prod = s.split("#[cfg(test)]").next().unwrap_or(&s).to_string();
        (p, prod)
    })
    .collect();
    assert!(all.len() > 5, "only {} files scanned", all.len());
    let bad: Vec<String> = all
        .iter()
        .flat_map(|(p, s)| {
            glyph_lines(s)
                .into_iter()
                .map(move |(n, c)| format!("{}:{n} U+{:04X}", p.display(), c as u32))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "glyphs in source (use the icon set; write a needed character as an escape): {bad:?}"
    );
}

#[test]
fn glyph_scan_finds_a_planted_check_mark_and_passes_icons_and_escapes() {
    // Positive: the owner's case, a check mark, and an emoji.
    assert_eq!(
        glyph_lines("<span>\u{2713} Saved</span>"),
        [(1, '\u{2713}')]
    );
    assert_eq!(glyph_lines("a\n\u{1F680} go"), [(2, '\u{1F680}')]);
    // Negative: the escape spelled out, an icon name, and ordinary punctuation and accents.
    assert!(glyph_lines("label: \"\\u2713\"").is_empty());
    assert!(glyph_lines("<Icon name=\"badgecheck\" /> caf\u{e9} \u{2014} ok").is_empty());
}

// ---------------------------------------------------------------- 3. tautological assertions

/// Top-level arguments of the call whose `(` is at `open` in `s`; `js` also treats ' and ` as string quotes.
fn call_args(s: &str, open: usize, js: bool) -> Option<Vec<String>> {
    let b: Vec<char> = s[open + 1..].chars().collect();
    let (mut depth, mut args, mut cur, mut i) = (0i32, vec![], String::new(), 0);
    let mut quote: Option<char> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            cur.push(c);
            if c == '\\' && i + 1 < b.len() {
                cur.push(b[i + 1]);
                i += 1;
            } else if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' => {
                    quote = Some('"');
                    cur.push(c)
                }
                '\'' | '`' if js => {
                    quote = Some(c);
                    cur.push(c)
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(c)
                }
                ')' | ']' | '}' if depth == 0 && c == ')' => {
                    args.push(cur.trim().to_string());
                    return Some(args);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(c)
                }
                ',' if depth == 0 => args.push(std::mem::take(&mut cur).trim().to_string()),
                _ => cur.push(c),
            }
        }
        i += 1;
    }
    None
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join("")
}

/// Assertions whose first two arguments are the same text and make no call (a call can return a different value each time).
fn tautologies(src: &str, js: bool) -> Vec<String> {
    let names: [&str; 6] = [
        "assert_eq!(",
        "assert_ne!(",
        "assert.equal(",
        "assert.strictEqual(",
        "assert.deepEqual(",
        "assert.deepStrictEqual(",
    ];
    let mut out = vec![];
    for n in names {
        for (at, _) in src.match_indices(n) {
            let open = at + n.len() - 1;
            if let Some(a) = call_args(src, open, js) {
                if a.len() >= 2
                    && !a[0].is_empty()
                    && !a[0].contains('(')
                    && squash(&a[0]) == squash(&a[1])
                {
                    out.push(format!("{n}{}, {}", a[0], a[1]));
                }
            }
        }
    }
    out
}

#[test]
fn no_assertion_compares_an_expression_with_itself() {
    let rs = tree(&["crates", "tests"], &["rs"]);
    let js = tree(&["scripts", "tools", "tests"], &["mjs", "ts", "js"]);
    assert!(
        rs.len() > 100 && js.len() > 30,
        "{} rs, {} js scanned",
        rs.len(),
        js.len()
    );
    let mut bad = vec![];
    for (p, s) in &rs {
        bad.extend(
            tautologies(s, false)
                .into_iter()
                .map(|t| format!("{}: {t}", p.display())),
        );
    }
    for (p, s) in &js {
        bad.extend(
            tautologies(s, true)
                .into_iter()
                .map(|t| format!("{}: {t}", p.display())),
        );
    }
    assert!(
        bad.is_empty(),
        "tautological assertions (they cannot fail): {bad:?}"
    );
}

#[test]
fn tautology_scan_finds_same_expression_and_passes_different_ones() {
    // Positive controls, Rust and JS, with whitespace differences, indexing and commas inside strings.
    assert_eq!(
        tautologies("assert_eq!(got.items[0], got.items[ 0 ]);", false).len(),
        1
    );
    assert_eq!(
        tautologies("assert_eq!(total, total, \"msg, with comma\");", false).len(),
        1
    );
    assert_eq!(
        tautologies("assert.equal(r.status, r.status);", true).len(),
        1
    );
    assert_eq!(
        tautologies("assert.deepEqual([1, 2], [1, 2])", true).len(),
        1
    );
    assert_eq!(tautologies("assert_ne!(a, a)", false).len(), 1);
    // Negative controls: a determinism check (same call twice), different sides, a literal expected value, a message that repeats the left side.
    assert!(tautologies("assert_eq!(f(a, b), f(a,  b));", false).is_empty());
    assert!(tautologies("assert.deepEqual(render(data), render(data));", true).is_empty());
    assert!(tautologies("assert_eq!(f(a), 3);", false).is_empty());
    assert!(tautologies("assert_eq!(got, want, \"got\");", false).is_empty());
    assert!(tautologies("assert.equal(r.status, 200, 'r.status');", true).is_empty());
    assert!(tautologies("assert!(x == x);", false).is_empty()); // not an _eq call: out of scope, stated
}

// ---------------------------------------------------------------- 4. blanket git add, piped gates

fn git_and_pipe_lines(src: &str) -> Vec<(usize, &'static str)> {
    let mut hits = vec![];
    for (i, l) in src.lines().enumerate() {
        if is_script_comment(l) {
            continue;
        }
        let t = l.to_lowercase();
        let blanket = [
            "git add -a",
            "git add --all",
            "git add .",
            "git commit -a",
            "git commit --all",
        ]
        .iter()
        .any(|p| {
            t.match_indices(p).any(|(at, _)| {
                let rest = &t[at + p.len()..];
                // `git add .gitignore` is a name, `git add . ` and `git add .` at the end are the blanket form;
                // `git commit -am` and `-a ` count, `git commit -a` followed by letters (-all-x) does not occur.
                !p.ends_with('.')
                    || rest.is_empty()
                    || rest.starts_with(|c: char| {
                        c == ' ' || c == '"' || c == '\'' || c == '`' || c == ')'
                    })
            })
        });
        if blanket {
            hits.push((i + 1, "blanket git add or commit -a"));
        }
        let gate = ["cargo ", "npm ", "node --test", "verify.mjs", "clippy"]
            .iter()
            .any(|g| t.contains(g));
        if gate {
            if let Some(at) = t.find('|') {
                let after = t[at..].trim_start_matches(['|', ' ']);
                let before_is_or = t[at..].starts_with("||");
                if !before_is_or && (after.starts_with("tail") || after.starts_with("head")) {
                    hits.push((i + 1, "gate piped through tail or head"));
                }
            }
        }
    }
    hits
}

#[test]
fn scripts_never_stage_everything_or_pipe_a_gate_through_tail() {
    let all = tree(
        &["scripts", "tools", "docs", "tests"],
        &["mjs", "ps1", "sh", "md", "yml", "yaml", "json", "toml"],
    );
    assert!(all.len() > 20, "only {} files scanned", all.len());
    let bad: Vec<String> = all
        .iter()
        .filter(|(p, _)| !p.ends_with("RECALL-REPORT.md"))
        .flat_map(|(p, s)| {
            git_and_pipe_lines(s)
                .into_iter()
                .map(move |(n, w)| format!("{}:{n} {w}", p.display()))
        })
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn git_and_pipe_scan_finds_the_planted_cases_and_passes_clean_ones() {
    // Positive controls: the AGENTS.md section 5 case and the section 4 case.
    assert_eq!(git_and_pipe_lines("git add -A && git commit -m x").len(), 1);
    assert_eq!(git_and_pipe_lines("  run('git add .')").len(), 1);
    assert_eq!(git_and_pipe_lines("git commit -am \"x\"").len(), 1);
    assert_eq!(
        git_and_pipe_lines("cargo test --workspace 2>&1 | tail -20").len(),
        1
    );
    assert_eq!(
        git_and_pipe_lines("node scripts/verify.mjs fast | head").len(),
        1
    );
    // Negative controls: staging by name, a dotfile, a pipe into grep, `||`, a comment, tail on a log file.
    assert!(git_and_pipe_lines("git add scripts/a.mjs docs/b.md").is_empty());
    assert!(git_and_pipe_lines("git add .gitignore").is_empty());
    assert!(git_and_pipe_lines("cargo test > log.txt; grep FAILED log.txt").is_empty());
    assert!(git_and_pipe_lines("cargo build || echo failed").is_empty());
    assert!(git_and_pipe_lines("# git add -A is forbidden").is_empty());
    assert!(git_and_pipe_lines("tail -n 50 verify.log").is_empty());
}

// ---------------------------------------------------------------- 5. junctions and symlinks onto node_modules

/// True when `node_modules` names a directory itself (end of the path, a quote, a space), not a path inside it:
/// a fake CLI symlinked under `.../node_modules/pkg/bin` is a fixture, a link onto `node_modules` is the mistake.
fn names_node_modules_dir(t: &str) -> bool {
    t.match_indices("node_modules")
        .any(|(at, m)| !matches!(t.as_bytes().get(at + m.len()), Some(b'/' | b'\\')))
}

fn node_modules_links(src: &str) -> Vec<usize> {
    src.lines()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.to_lowercase();
            !is_script_comment(l)
                && names_node_modules_dir(&t)
                && [
                    "mklink",
                    "-itemtype junction",
                    "-itemtype symboliclink",
                    "symlinksync(",
                    "ln -s",
                    "fs.symlink(",
                ]
                .iter()
                .any(|p| t.contains(p))
        })
        .map(|(i, _)| i + 1)
        .collect()
}

#[test]
fn nothing_links_node_modules_between_worktrees() {
    let all = tree(
        &["scripts", "tools", "tests"],
        &["mjs", "ps1", "sh", "cmd", "bat", "js"],
    );
    assert!(all.len() > 20, "only {} files scanned", all.len());
    let bad: Vec<String> = all
        .iter()
        .flat_map(|(p, s)| {
            node_modules_links(s)
                .into_iter()
                .map(move |n| format!("{}:{n}", p.display()))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "link onto node_modules (removing the worktree follows it): {bad:?}"
    );
}

#[test]
fn node_modules_link_scan_finds_the_planted_cases_and_passes_clean_ones() {
    assert_eq!(
        node_modules_links("cmd /c mklink /J wt\\node_modules main\\node_modules"),
        [1]
    );
    assert_eq!(
        node_modules_links("New-Item -ItemType Junction -Path a\\node_modules -Target b"),
        [1]
    );
    assert_eq!(
        node_modules_links("fs.symlinkSync(src, join(wt, 'node_modules'))"),
        [1]
    );
    // Negative controls: an unrelated symlink (the fake CLIs), a link into a fixture's node_modules/pkg path (the real
    // core-captures.sh case), a copy, an install.
    assert!(node_modules_links(
        "ln -s \"$P/npm/lib/node_modules/@anthropic-ai/claude-code/cli\" \"$P/npm/bin/claude\""
    )
    .is_empty());
    assert!(node_modules_links(
        "symlinkSync(join(ROOT, 'fake-bins/fake-claude'), join(bin, 'claude'))"
    )
    .is_empty());
    assert!(node_modules_links("robocopy a\\node_modules b\\node_modules /MIR").is_empty());
    assert!(node_modules_links("npm ci --prefix app/ui # fills node_modules").is_empty());
}
