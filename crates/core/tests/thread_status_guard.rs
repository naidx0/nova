//! `threads.status` is typed: `store::ThreadStatus` owns the stored strings and `Store::set_thread_status`
//! (with `set_thread_status_tx` inside a transaction) owns the one `UPDATE threads SET status`. A raw write or a
//! `.status == "<stored value>"` compare on a thread anywhere else is a state machine going around its table.

use sequence_core::store::{status_move, ThreadStatus};
use sequence_core::Store;
use std::path::{Path, PathBuf};
use ThreadStatus::*;

/// The values `threads.status` can hold (`crates/core/src/threadstatus.rs` keeps them).
const THREAD_VALUES: [&str; 7] = [
    "idle", "queued", "running", "waiting", "done", "failed", "stopped",
];
/// Only these two belong to a thread alone; "queued"/"running"/"done"/"failed" are also run and routine states,
/// so a compare against one of them counts only when the receiver names a thread.
const THREAD_ONLY: [&str; 2] = ["idle", "waiting"];

fn thread_named(receiver: &str) -> bool {
    receiver.contains("thread") || matches!(receiver, "t" | "th")
}

/// `line` holds a thread-status string misuse, or `None` when it is clean. `line` already has comments and
/// `#[cfg(test)]` regions stripped by `code_regions`.
fn misuse(line: &str) -> Option<&'static str> {
    let squashed: String = line.split_whitespace().collect::<String>().to_lowercase();
    if squashed.contains("updatethreadssetstatus") {
        return Some("raw UPDATE threads SET status");
    }
    let compared = ["==", "!=", "=>", "matches!", ".as_str()"]
        .iter()
        .any(|p| line.contains(p));
    for (i, _) in line.match_indices(".status") {
        let after = &line[i + ".status".len()..];
        if after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let assigns = after.trim_start().starts_with('=') && !after.trim_start().starts_with("==");
        let receiver: String = line[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        for value in THREAD_VALUES {
            if !line.contains(&format!("\"{value}\"")) {
                continue;
            }
            if THREAD_ONLY.contains(&value) || (compared || assigns) && thread_named(&receiver) {
                return Some("thread status compared to a string");
            }
        }
    }
    None
}

/// `src` with `//` and `/* */` comments blanked and every `#[cfg(...test...)]` item dropped, so tests and comments
/// are not scanned. Strings, raw strings and char literals stay whole; newlines are kept so a hit reports its line.
fn code_regions(src: &str) -> String {
    drop_test_regions(&without_comments(src))
}

/// Comments become spaces (newlines kept). Strings, raw strings and char literals are left whole, so a `//` or
/// `/*` inside one is not a comment. Ported small from seq-guards' no_token_reads.rs.
fn without_comments(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let at = |i: usize| b.get(i).copied().unwrap_or('\0');
    let ident = |i: usize| i > 0 && (at(i - 1).is_alphanumeric() || at(i - 1) == '_');
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], at(i + 1)) {
            ('/', '/') => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
                out.push(' ');
            }
            ('/', '*') => {
                let mut depth = 1;
                i += 2;
                while i < b.len() && depth > 0 {
                    match (b[i], at(i + 1)) {
                        ('/', '*') => (depth, i) = (depth + 1, i + 2),
                        ('*', '/') => (depth, i) = (depth - 1, i + 2),
                        ('\n', _) => {
                            out.push('\n');
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
                out.push(' ');
            }
            ('r', '#' | '"') if !ident(i) || (at(i - 1) == 'b' && !ident(i - 1)) => {
                let hashes = (i + 1..b.len()).take_while(|&j| b[j] == '#').count();
                if at(i + 1 + hashes) != '"' {
                    out.push('r');
                    i += 1;
                    continue;
                }
                let close: Vec<char> = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let start = i;
                i += 2 + hashes;
                while i < b.len() && !b[i..].starts_with(&close) {
                    i += 1;
                }
                i = (i + close.len()).min(b.len());
                out.extend(&b[start..i.min(b.len())]);
            }
            ('"', _) => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != '"' {
                    i += if b[i] == '\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                out.extend(&b[start..i.min(b.len())]);
            }
            ('\'', '\\') => {
                let start = i;
                i += 3;
                while i < b.len() && b[i] != '\'' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
                out.extend(&b[start..i.min(b.len())]);
            }
            ('\'', _) if at(i + 2) == '\'' => {
                out.extend(&b[i..i + 3]);
                i += 3;
            }
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

/// `#[cfg(...)]` items naming `test` (`#[cfg(test)]`, `#[cfg(all(test, ...))]`) blanked to spaces, newlines kept.
/// `cfg(not(test))` and `cfg_attr` are not test code and are left in. The item ends at the `;` that precedes any
/// `{`, else at the `}` closing its block.
fn drop_test_regions(src: &str) -> String {
    let mut out = src.to_string();
    let mut from = 0;
    while let Some(i) = out[from..].find("#[cfg").map(|i| from + i) {
        let after_cfg = out[i + 5..].trim_start();
        let open = i + 5 + (out[i + 5..].len() - after_cfg.len());
        let close = out[open..].find(']').map(|j| open + j);
        let is_test = after_cfg.starts_with('(')
            && close.is_some_and(|c| {
                out[open..c]
                    .split(|ch: char| !ch.is_alphanumeric())
                    .any(|w| w == "test")
                    && !out[open..c]
                        .split(|ch: char| !ch.is_alphanumeric())
                        .any(|w| w == "feature")
                    && !out[open + 1..c].trim_start().starts_with("not(")
            });
        if !is_test {
            from = i + 5;
            continue;
        }
        let bytes = out.as_bytes();
        let (mut j, mut depth, mut end) = (i, 0, out.len());
        while j < bytes.len() {
            match bytes[j] {
                b'{' => depth += 1,
                b'}' => {
                    if depth == 0 {
                        end = j;
                        break;
                    }
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
                b';' if depth == 0 => {
                    end = j + 1;
                    break;
                }
                _ => {}
            }
            j += 1;
        }
        let blank: String = out[i..end]
            .chars()
            .map(|c| if c == '\n' { '\n' } else { ' ' })
            .collect();
        out.replace_range(i..end, &blank);
        from = i + 1;
    }
    out
}

/// Every `.rs` source under `crates/`, minus tests (`tests/` trees, `*_tests.rs` files) and the two files that own
/// the column (`core/src/store.rs`, `core/src/threadstatus.rs`).
fn rust_sources() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates");
    let mut out = vec![];
    let mut dirs = vec![crates];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "tests" && name != "target" {
                    dirs.push(p);
                }
            } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") {
                out.push(p);
            }
        }
    }
    out
}

#[test]
fn no_raw_thread_status_strings_outside_the_store() {
    let mut offenders = vec![];
    for f in rust_sources() {
        if f.ends_with("crates/core/src/store.rs") || f.ends_with("crates/core/src/threadstatus.rs")
        {
            continue;
        }
        let src = code_regions(&std::fs::read_to_string(&f).unwrap());
        let flat: String = src.split_whitespace().collect::<String>().to_lowercase();
        if flat.contains("updatethreadssetstatus") {
            offenders.push(format!("{}: raw UPDATE threads SET status", f.display()));
        }
        for (n, line) in src.lines().enumerate() {
            if let Some(what) = misuse(line) {
                offenders.push(format!(
                    "{}:{}: {what}: {}",
                    f.display(),
                    n + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "thread status went around ThreadStatus:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_scan_catches_planted_lines_and_leaves_other_machines_alone() {
    for bad in [
        r#"if t.status == "running" {"#,
        r#"if th.status != "done" {"#,
        r#"let queued = thread.status == "queued";"#,
        r#"let busy = matches!(t.status.as_str(), "running" | "waiting");"#,
        r#"tx.execute("UPDATE threads SET status='done' WHERE id=?1", [id])?;"#,
        r#"t.status = "failed";"#,
        // Changed contract (lane G): "stopped" is a thread status now, so comparing a thread to it is caught too.
        r#"t.status != "stopped""#,
    ] {
        assert!(misuse(bad).is_some(), "not caught: {bad}");
    }
    // A comment is not code, a routine_runs row is not a thread, and neither is a connector, an automation run's
    // `run.status`, a match on run values, a destructured `status` field or a value the column never holds.
    let ok = "// t.status == \"running\"\n\
        /* if th.status == \"waiting\" {} */\n\
        r.status == \"running\"\n\
        run.status == \"queued\"\n\
        b.status == \"connected\"\n\
        *status == \"failed\"\n\
        t.status == \"paused\"\n\
        #[cfg(test)]\nmod tests { fn f() { assert!(t.status == \"done\"); } }";
    let flagged: Vec<String> = code_regions(ok)
        .lines()
        .filter(|l| misuse(l).is_some())
        .map(|l| l.trim().to_string())
        .collect();
    assert!(flagged.is_empty(), "clean lines flagged: {flagged:?}");
}

/// A run's own moves reach `to` without shortcuts: the lifecycle's legal path, not a seed.
fn drive(store: &Store, t: i64, to: ThreadStatus, at: i64) {
    let path = match to {
        Idle | Queued | Running => vec![to],
        Waiting => vec![Running, Waiting],
        Done => vec![Running, Done],
        Failed => vec![Running, Failed],
        Stopped => vec![Running, Stopped],
    };
    for hop in path {
        store.set_thread_status(t, hop, at).unwrap();
    }
}

#[test]
fn every_legal_move_goes_through_the_setter() {
    let store = Store::memory_db().unwrap();
    let states = [Idle, Queued, Running, Waiting, Done, Failed, Stopped];
    for from in states {
        for to in states {
            if from != to && !status_move(from, to) {
                continue;
            }
            let t = store.create_thread("T", "codex", None).unwrap();
            drive(&store, t, from, 1);
            store.set_thread_status(t, to, 9).unwrap();
            let row = store.thread(t).unwrap().unwrap();
            assert_eq!(row.status, to.as_str(), "{from:?} -> {to:?}");
            assert_eq!(row.updated_at, 9);
        }
    }
}

#[test]
fn an_illegal_thread_status_move_is_refused_in_debug() {
    let store = Store::memory_db().unwrap();
    let t = store.create_thread("T", "codex", None).unwrap();
    drive(&store, t, Done, 1);
    let e = store
        .set_thread_status(t, ThreadStatus::Waiting, 9)
        .unwrap_err();
    assert!(e.to_string().contains("illegal"), "{e}");
    let row = store.thread(t).unwrap().unwrap();
    assert_eq!(row.status, "done");
    assert_eq!(row.updated_at, 1);
}
