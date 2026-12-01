//! Time in tests (ticket 30): a test that sleeps for real time waits on the machine, not on the code, and flakes under load.
//! A new real sleep of more than 200 ms in test code fails this guard. Use a paused clock (`#[tokio::test(start_paused = true)]`
//! with `tokio::time::advance`) or wait on the thing itself (an event, a channel, a file). A sleep that has to be real (a real
//! child process, a real socket, a real file watcher) carries a `// wait: <reason>` comment on its line or the line above.
//! Existing ones are counted per file in `ALLOWED`; the count may only go down (a file that now has fewer must lower its entry).
//!
//! Test code is: any file under a `tests/` folder or named `tests.rs`, and everything after the first `#[cfg(test)]` of a file.
//! A sleep counts when its duration is a literal over 200 ms, or not a literal (a constant or variable is not known to be small).
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const LIMIT_MS: f64 = 200.0;

/// Existing real sleeps over the limit, per file (repo-relative, forward slashes). Lower an entry when a test stops sleeping;
/// never raise one: give the new sleep a paused clock, or a `// wait:` reason if it truly needs real time.
const ALLOWED: &[(&str, usize)] = &[
    ("crates/seq-shell/src/browser/chrome.rs", 1),
    ("crates/seq-shell/src/computer/win.rs", 2),
    ("crates/seq-shell/src/flows.rs", 1),
    ("crates/seq-shell/src/turn.rs", 1),
    ("crates/core/src/approval.rs", 1),
    ("crates/daemon/tests/login_detected.rs", 1),
    ("crates/seq-clis/tests/review_windows.rs", 2),
    ("crates/seq-mcp/tests/harness.rs", 1),
    ("crates/seq-providers/tests/review_failover.rs", 7),
    ("crates/seq-providers/tests/turn_outcome.rs", 1),
    ("crates/seq-usage/tests/busy_and_bad_files.rs", 1),
];

#[derive(Debug, PartialEq)]
struct Sleep {
    line: usize,
    text: String,
}

/// The part of a file that is test code, with the 1-based line it starts at.
fn test_part<'a>(rel: &str, s: &'a str) -> Option<(&'a str, usize)> {
    let whole = rel.split('/').any(|p| p == "tests") || rel.ends_with("/tests.rs");
    if whole {
        return Some((s, 1));
    }
    let at = s.find("#[cfg(test)]")?;
    Some((&s[at..], s[..at].matches('\n').count() + 1))
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The text between the parenthesis that opens at `open` and its match.
fn args(s: &str, open: usize) -> &str {
    let mut depth = 0;
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &s[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    &s[open + 1..]
}

/// The duration in milliseconds when the argument spells it as a literal; None when it does not (a constant, a variable).
fn literal_ms(arg: &str) -> Option<f64> {
    let arg = arg.trim();
    for (unit, per_ms) in [
        ("from_millis(", 1.0),
        ("from_secs_f64(", 0.001),
        ("from_secs_f32(", 0.001),
        ("from_secs(", 0.001),
        ("from_micros(", 1000.0),
        ("from_nanos(", 1_000_000.0),
    ] {
        if let Some(i) = arg.find(unit) {
            let inner = args(arg, i + unit.len() - 1).trim().replace('_', "");
            let inner = inner.trim_end_matches(|c: char| c.is_alphabetic());
            return inner.parse::<f64>().ok().map(|n| n / per_ms);
        }
    }
    None
}

/// A paused clock in the test function that holds the sleep: `start_paused` on it, or `time::pause()` inside it.
fn paused(text: &str, at: usize) -> bool {
    let before = &text[..at];
    let fn_at = before.rfind("fn ").unwrap_or(0);
    let mut from = before[..fn_at].rfind('\n').map_or(0, |i| i + 1);
    // The attribute and comment lines directly above the function.
    while from > 0 {
        let start = before[..from - 1].rfind('\n').map_or(0, |i| i + 1);
        let line = before[start..from].trim_start();
        if !(line.starts_with("#[") || line.starts_with("//")) {
            break;
        }
        from = start;
    }
    before[from..fn_at].contains("start_paused = true") || before[fn_at..].contains("time::pause()")
}

/// The sleeps in test code that this guard objects to.
fn findings(rel: &str, s: &str) -> Vec<Sleep> {
    let Some((text, first_line)) = test_part(rel, s) else {
        return vec![];
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = vec![];
    for (i, _) in text.match_indices("sleep(") {
        let prev = text[..i].chars().next_back();
        if prev.is_some_and(is_ident) || text[..i].ends_with("fn ") || text[..i].ends_with('.') {
            continue; // `fn sleep(`, `some_sleep(`, `.sleep(`: not the std or tokio call
        }
        let line = text[..i].matches('\n').count();
        let raw = lines.get(line).copied().unwrap_or("");
        if raw.trim_start().starts_with("//") {
            continue;
        }
        let call = args(text, i + "sleep".len());
        if literal_ms(call).is_some_and(|ms| ms <= LIMIT_MS) {
            continue;
        }
        let reasoned = |l: &str| {
            l.split("// wait:")
                .nth(1)
                .is_some_and(|r| !r.trim().is_empty())
        };
        if reasoned(raw) || (line > 0 && reasoned(lines[line - 1])) {
            continue;
        }
        if paused(text, i) {
            continue;
        }
        out.push(Sleep {
            line: first_line + line,
            text: raw.trim().to_string(),
        });
    }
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
            if !matches!(
                name.as_str(),
                "target" | "node_modules" | ".git" | "seq-guards"
            ) {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

fn repo_findings() -> BTreeMap<String, Vec<Sleep>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for d in ["crates", "tests"] {
        rust_files(&root.join(d), &mut files);
    }
    let mut out = BTreeMap::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(s) = std::fs::read_to_string(&f) else {
            continue;
        };
        let found = findings(&rel, &s);
        if !found.is_empty() {
            out.insert(rel, found);
        }
    }
    out
}

#[test]
fn no_new_real_sleeps_over_200_ms_in_test_code() {
    let found = repo_findings();
    let allowed: BTreeMap<&str, usize> = ALLOWED.iter().copied().collect();
    let mut problems = vec![];
    for (file, sleeps) in &found {
        let ok = allowed.get(file.as_str()).copied().unwrap_or(0);
        if sleeps.len() > ok {
            for s in sleeps {
                problems.push(format!("{file}:{}: {}", s.line, s.text));
            }
            problems.push(format!(
                "  ^ {file}: {} real sleeps over {LIMIT_MS} ms in test code, {ok} allowed. Use a paused clock (start_paused + advance), wait on the event itself, or give a real wait a `// wait: <reason>` comment",
                sleeps.len()
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn the_allowlist_only_shrinks() {
    let found = repo_findings();
    for (file, ok) in ALLOWED {
        let now = found.get(*file).map_or(0, Vec::len);
        assert!(
            now >= *ok,
            "{file}: {now} real sleeps now, {ok} allowed: lower the entry in ALLOWED (or remove it) so the count stays a ratchet"
        );
    }
}

// Positive and negative controls: the scan finds a planted sleep, and passes the forms it should pass.
#[test]
fn control_a_planted_long_sleep_is_found_and_the_fixed_forms_are_not() {
    let plant =
        |body: &str| format!("fn production() {{}}\n#[cfg(test)]\nmod tests {{\n{body}\n}}\n");
    let long_std = plant(
        "#[test]\nfn t() {\n    std::thread::sleep(std::time::Duration::from_millis(500));\n}",
    );
    let hit = findings("crates/x/src/lib.rs", &long_std);
    assert_eq!(hit.len(), 1, "{hit:?}");
    assert_eq!(hit[0].line, 6, "the line is the sleep's own");
    let long_tokio = plant(
        "#[tokio::test]\nasync fn t() {\n    tokio::time::sleep(Duration::from_secs(2)).await;\n}",
    );
    assert_eq!(findings("crates/x/src/lib.rs", &long_tokio).len(), 1);
    let bare =
        plant("#[tokio::test]\nasync fn t() {\n    sleep(Duration::from_secs_f64(0.5)).await;\n}");
    assert_eq!(findings("crates/x/src/lib.rs", &bare).len(), 1);
    let var = plant("#[test]\nfn t() {\n    std::thread::sleep(WAIT);\n}");
    assert_eq!(
        findings("crates/x/src/lib.rs", &var).len(),
        1,
        "a duration the scan cannot read is not known to be small"
    );
    // A file under tests/ is all test code.
    let in_tests = "#[test]\nfn t() {\n    std::thread::sleep(Duration::from_millis(250));\n}\n";
    assert_eq!(findings("crates/x/tests/a.rs", in_tests).len(), 1);

    // Negative controls.
    let short = plant("#[test]\nfn t() {\n    std::thread::sleep(Duration::from_millis(200));\n    sleep(Duration::from_millis(50)).await;\n}");
    assert!(
        findings("crates/x/src/lib.rs", &short).is_empty(),
        "200 ms and under is allowed"
    );
    assert!(
        findings(
            "crates/x/src/lib.rs",
            "fn p() {\n    std::thread::sleep(Duration::from_secs(5));\n}\n"
        )
        .is_empty(),
        "production code is not test code"
    );
    let paused = plant("#[tokio::test(start_paused = true)]\nasync fn t() {\n    tokio::time::sleep(Duration::from_secs(5)).await;\n}");
    assert!(
        findings("crates/x/src/lib.rs", &paused).is_empty(),
        "a paused clock makes the sleep virtual"
    );
    let paused_inside = plant("#[tokio::test]\nasync fn t() {\n    tokio::time::pause();\n    tokio::time::sleep(Duration::from_secs(5)).await;\n}");
    assert!(findings("crates/x/src/lib.rs", &paused_inside).is_empty());
    let reasoned = plant("#[test]\nfn t() {\n    // wait: the real child needs a moment to bind its port\n    std::thread::sleep(Duration::from_secs(1));\n    std::thread::sleep(Duration::from_secs(1)); // wait: the file watcher polls every 500 ms\n}");
    assert!(
        findings("crates/x/src/lib.rs", &reasoned).is_empty(),
        "a // wait: reason passes"
    );
    let empty_reason = plant(
        "#[test]\nfn t() {\n    // wait:\n    std::thread::sleep(Duration::from_secs(1));\n}",
    );
    assert_eq!(
        findings("crates/x/src/lib.rs", &empty_reason).len(),
        1,
        "a reason has words"
    );
    let not_a_call = plant("fn sleep(x: u64) {}\nfn t() {\n    self.sleep(Duration::from_secs(3));\n    my_sleep(Duration::from_secs(3));\n}");
    assert!(findings("crates/x/src/lib.rs", &not_a_call).is_empty());
}
