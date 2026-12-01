//! Guard for issue 549: the proactive bots engine is deleted and stays deleted. The property it
//! watches is the engine, not a name: something is the engine again only when code names a `bots`
//! namespace (`mod bots`, `bots::`) or writes to the dead bot tables. Reads of the legacy rows
//! (`bot_of_thread`, `worktree::bot_key`, the `Who::Bot` memory layer) stay until their own
//! tickets; only writes are the engine coming back. `crates/core/src/store.rs` alone owns the
//! dead schema and its migrations, so its writes are exempt.
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const SCHEMA_OWNER: &str = "crates/core/src/store.rs";

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !["tests", "target", "vendor", ".git", "node_modules"]
                .contains(&e.file_name().to_str().unwrap_or(""))
            {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// A table write the engine did: inserting, updating or deleting a row of a `bot` table.
fn writes_bot_tables(line: &str) -> bool {
    let u = line.to_uppercase();
    [
        "INTO BOTS",
        "INTO BOT_",
        "UPDATE BOTS",
        "UPDATE BOT_",
        "DELETE FROM BOTS",
        "DELETE FROM BOT_",
    ]
    .iter()
    .any(|p| u.contains(p))
}

/// Why this file fails, if it does.
fn offense(rel: &str, code: &str) -> Option<String> {
    for (i, line) in code.lines().enumerate() {
        if line.contains("bots::") || line.contains("mod bots") {
            return Some(format!("{rel}:{}: names the deleted bots engine", i + 1));
        }
        if rel != SCHEMA_OWNER && writes_bot_tables(line) {
            return Some(format!("{rel}:{}: writes to the dead bot tables", i + 1));
        }
    }
    None
}

#[test]
fn planted_cases() {
    // The engine coming back: a namespace, a scheduler start, a writer of the dead tables.
    for (rel, code) in [
        (
            "crates/seq-shell/src/x.rs",
            "crate::bots::start(live.clone());",
        ),
        ("crates/core/src/lib.rs", "pub mod bots;"),
        (
            "crates/seq-shell/src/lib.rs",
            "use crate::bots::{say, COPY_NOTE};",
        ),
        (
            "crates/seq-mcp/src/local.rs",
            "\"INSERT INTO bot_proposals(bot,run_id) VALUES(1,1)\"",
        ),
        ("crates/core/src/waiting.rs", "\"DELETE FROM bot_actions\""),
    ] {
        assert!(offense(rel, code).is_some(), "not caught: {code}");
    }
    // What stays: legacy reads and the schema owner's own writes.
    for (rel, code) in [
        (
            "crates/seq-shell/src/teammates.rs",
            "let (bot, _) = s.bot_of_thread(thread)?;",
        ),
        ("crates/core/src/worktree.rs", "worktree::bot_key(bot, id)"),
        ("crates/core/src/memlayers.rs", "Who::Bot(id)"),
        (
            "crates/core/src/store.rs",
            "\"INSERT INTO bot_runs SELECT * FROM bot_runs_old\"",
        ),
        (
            "crates/core/src/store.rs",
            "conn.execute_batch(BOTS_SCHEMA)?;",
        ),
        (
            "crates/seq-shell/src/services.rs",
            "s.notify_bots_retired()",
        ),
    ] {
        assert!(offense(rel, code).is_none(), "flagged: {code}");
    }
}

#[test]
fn no_bots_engine_and_no_new_writers() {
    let mut files = vec![];
    for d in ["crates", "native"] {
        sources(&root().join(d), &mut files);
    }
    let mut bad = vec![];
    for f in files {
        let rel = f
            .strip_prefix(root())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(code) = std::fs::read_to_string(&f) else {
            continue;
        };
        if let Some(o) = offense(&rel, &code) {
            bad.push(o);
        }
    }
    assert!(
        bad.is_empty(),
        "the bots engine is back:\n{}",
        bad.join("\n")
    );
}
