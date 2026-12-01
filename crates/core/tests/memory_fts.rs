use sequence_core::Store;

fn keys(v: &[sequence_core::store::MemoryItem]) -> Vec<&str> {
    v.iter().map(|m| m.key.as_str()).collect()
}

#[test]
fn best_match_comes_first_not_newest() {
    let s = Store::memory_db().unwrap();
    // Oldest entry is the best match; recency order would put it last.
    s.remember(
        "workspace",
        "deploy",
        "deploy runs on vercel; check the deploy log after each deploy",
        "a",
    )
    .unwrap();
    s.remember(
        "workspace",
        "build",
        "cargo build --release, then deploy once",
        "a",
    )
    .unwrap();
    s.remember("workspace", "lint", "cargo clippy before commit", "a")
        .unwrap();
    let r = s.recall("deploy", 10).unwrap();
    assert_eq!(keys(&r), ["deploy", "build"]);
    // Prefix and multi-word queries.
    assert_eq!(keys(&s.recall("clipp", 10).unwrap()), ["lint"]);
    // Changed contract (ticket 59): an agent's search used to require every word ("cargo deploy" found only the note
    // with both). It now runs the turn's engine, any content word with bm25: the note holding both comes first, and
    // the notes holding one follow, so a query of several synonyms finds the note one of them names.
    let both = s.recall("cargo deploy", 10).unwrap();
    assert_eq!(both[0].key, "build");
    assert_eq!(both.len(), 3);
    // Punctuation in the query is not an FTS syntax error.
    assert_eq!(
        keys(&s.recall("\"deploy\" (*", 10).unwrap()),
        ["deploy", "build"]
    );
    // Empty query: newest first, all entries.
    assert_eq!(
        keys(&s.recall("", 10).unwrap()),
        ["lint", "build", "deploy"]
    );
    // Negative control: nothing matches.
    assert!(s.recall("zebra", 10).unwrap().is_empty());
}

#[test]
fn substring_fallback_still_finds_infix() {
    let s = Store::memory_db().unwrap();
    s.remember("team", "k", "run pnpm-test-onboarding daily", "a")
        .unwrap();
    assert_eq!(keys(&s.recall("test-onb", 10).unwrap()), ["k"]);
    assert_eq!(keys(&s.recall("nboard", 10).unwrap()), ["k"]);
}

#[test]
fn scope_filter_applies_to_ranked_and_newest() {
    let s = Store::memory_db().unwrap();
    s.remember("personal", "p", "deploy deploy deploy", "a")
        .unwrap();
    s.remember("workspace", "w", "deploy once", "a").unwrap();
    assert_eq!(keys(&s.recall("deploy", 10).unwrap()), ["p", "w"]);
    assert_eq!(
        keys(&s.recall_in("deploy", Some("workspace"), 10).unwrap()),
        ["w"]
    );
    assert_eq!(keys(&s.recall_in("", Some("personal"), 10).unwrap()), ["p"]);
    assert_eq!(
        keys(&s.recall_in("deploy", Some(""), 10).unwrap()),
        ["p", "w"],
        "empty scope means no filter"
    );
    assert!(s.recall_in("deploy", Some("team"), 10).unwrap().is_empty());
}

#[test]
fn index_follows_updates_and_deletes() {
    let s = Store::memory_db().unwrap();
    s.remember("team", "k", "alpha bravo", "a").unwrap();
    s.remember("team", "k", "charlie delta", "b").unwrap();
    assert!(s.recall("alpha", 10).unwrap().is_empty());
    assert_eq!(keys(&s.recall("charlie", 10).unwrap()), ["k"]);
    assert!(s.forget("team", "k").unwrap());
    assert!(s.recall("charlie", 10).unwrap().is_empty());
}

#[test]
fn migration_indexes_rows_from_an_old_database() {
    let dir = std::env::temp_dir().join(format!("seq-fts-mig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.db");
    {
        // A version-2 database: memory table, no FTS table.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, UNIQUE(scope, key));
             INSERT INTO memory(scope,key,body,updated_at) VALUES('team','old-a','rebase onto main before merge',1);
             INSERT INTO memory(scope,key,body,updated_at) VALUES('team','old-b','merge merge merge',2);
             PRAGMA user_version=2;",
        )
        .unwrap();
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='memory_fts'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "specimen must start without an index");
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(keys(&s.recall("merge", 10).unwrap()), ["old-b", "old-a"]);
    assert_eq!(keys(&s.recall("rebase", 10).unwrap()), ["old-a"]);
    s.remember("team", "new", "merge conflict notes", "a")
        .unwrap();
    assert_eq!(s.recall("conflict", 10).unwrap().len(), 1);
    drop(s);
    // Reopening does not rebuild or duplicate.
    let s = Store::open(&path).unwrap();
    assert_eq!(s.recall("merge", 10).unwrap().len(), 3);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recall_for_a_turn_stays_fast_and_keeps_the_same_order_with_twenty_thousand_notes() {
    let s = Store::memory_db().unwrap();
    for i in 0..20_000 {
        s.remember(
            "workspace",
            &format!("note{i}"),
            &format!("body number {i} about nothing"),
            "a",
        )
        .unwrap();
    }
    s.remember("workspace", "deploy", "deploy runs on vercel", "a")
        .unwrap();
    for k in ["note5", "note9", "note11"] {
        assert!(s.pin_memory("workspace", k, true).unwrap());
    }
    let t = std::time::Instant::now();
    let r = s.recall_candidates("how do we deploy", 12).unwrap();
    let took = t.elapsed();
    println!("recall_for_turn over 20,000 notes: {took:?}");
    assert!(took < std::time::Duration::from_millis(100), "{took:?}");
    let why: Vec<&str> = r.iter().map(|(_, w)| *w).collect();
    assert_eq!(&why[..3], ["pinned", "pinned", "pinned"]);
    assert_eq!(
        r[3].0.key, "deploy",
        "the full-text match comes after the pinned notes"
    );
    // Changed contract (polish 1.6): the recent notes are the 5 newest, no longer as many as fill the limit (12). The
    // newest of them is "deploy", already in as the match, so: 3 pinned, 1 match, 4 recent. The order and speed checked
    // here are unchanged.
    assert_eq!(r.len(), 8);
    assert_eq!(&why[4..], ["recent"; 4]);
    let mut ids: Vec<i64> = r.iter().map(|(m, _)| m.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), r.len(), "no note twice");
}

/// Ticket 59: the chat index stems with porter, so another form of a word joins the note. The negative control is a word
/// that only looks alike (no shared stem).
#[test]
fn porter_stemming_joins_inflected_forms() {
    let s = Store::memory_db().unwrap();
    s.remember(
        "workspace",
        "freeze",
        "Deploys are frozen from Friday evening until Monday.",
        "a",
    )
    .unwrap();
    s.remember(
        "workspace",
        "retry-policy",
        "Network calls retry three times with backoff.",
        "a",
    )
    .unwrap();
    s.remember(
        "workspace",
        "rebase-rule",
        "Always rebase before merging.",
        "a",
    )
    .unwrap();
    // The turn's recall: each query holds another form of the note's word, and the note is ranked in by its words.
    for (q, key) in [
        ("may I go deploying on Saturday", "freeze"),
        ("when something fails the code retries", "retry-policy"),
        ("I rebased and merged yesterday", "rebase-rule"),
    ] {
        let ranked: Vec<String> = s
            .recall_candidates(q, 12)
            .unwrap()
            .into_iter()
            .filter(|(_, why)| *why == "match")
            .map(|(m, _)| m.key)
            .collect();
        assert!(ranked.contains(&key.to_string()), "{q:?} ranked {ranked:?}");
    }
    // Control: a word that shares letters but not a stem ranks nothing in.
    let none: Vec<_> = s
        .recall_candidates("deployment strategy for universities", 12)
        .unwrap()
        .into_iter()
        .filter(|(m, why)| *why == "match" && m.key == "retry-policy")
        .collect();
    assert!(none.is_empty(), "{none:?}");
}

/// Ticket 59, schema 27: a database whose index is the old `unicode61` one is given the porter index and every note is
/// indexed again. The specimen starts with an index that does not join "deploying" with "Deploys" (the positive control
/// that the old index really was different).
#[test]
fn a_version_26_database_gets_the_porter_index_and_keeps_every_note() {
    let dir = std::env::temp_dir().join(format!("seq-fts-porter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("v26.db");
    {
        let s = Store::open(&path).unwrap();
        s.remember("team", "freeze", "Deploys are frozen from Friday", "a")
            .unwrap();
        s.remember("team", "tone", "Answer briefly", "a").unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "DROP TRIGGER memory_ai; DROP TRIGGER memory_ad; DROP TRIGGER memory_au; DROP TABLE memory_fts;
             CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, content='memory', content_rowid='id');
             CREATE TRIGGER memory_ai AFTER INSERT ON memory BEGIN
               INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
             END;
             CREATE TRIGGER memory_ad AFTER DELETE ON memory BEGIN
               INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
             END;
             CREATE TRIGGER memory_au AFTER UPDATE ON memory BEGIN
               INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
               INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
             END;
             INSERT INTO memory_fts(memory_fts) VALUES('rebuild');
             PRAGMA user_version=26;",
        )
        .unwrap();
        let hits = |q: &str| -> i64 {
            c.query_row(
                "SELECT count(*) FROM memory_fts WHERE memory_fts MATCH ?1",
                [q],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(
            hits("deploying"),
            0,
            "specimen: the old index does not stem"
        );
        assert_eq!(hits("deploys"), 1);
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.recall("", 10).unwrap().len(), 2, "no note lost");
    let hit: Vec<_> = s
        .recall_candidates("may I go deploying", 12)
        .unwrap()
        .into_iter()
        .filter(|(_, why)| *why == "match")
        .map(|(m, _)| m.key)
        .collect();
    assert_eq!(hit, ["freeze"]);
    // A write after the upgrade is indexed under the new rule too (the triggers were made again).
    s.remember("team", "ship", "Shipping happens on Tuesdays", "a")
        .unwrap();
    assert_eq!(keys(&s.recall("ships", 10).unwrap()), ["ship"]);
    drop(s);
    let version: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, crate::common::current_schema_version());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ticket 59: the agent's `memory` search runs the chat turn's engine first (any content word, bm25, stemming), so a
/// query of synonyms finds the note one of them names. The old path (every word as a prefix, then a substring scan) is
/// kept for when that finds nothing.
#[test]
fn an_agent_search_of_synonyms_finds_the_note_and_an_exact_word_still_ranks_first() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project(
        "workspace",
        "deploy-target",
        "Production deploys go through Vercel from the main branch.",
        "a",
        Some("/p/a"),
    )
    .unwrap();
    s.remember_in_project(
        "workspace",
        "release-notes",
        "Release notes are written each Friday.",
        "a",
        Some("/p/a"),
    )
    .unwrap();
    s.remember_in_project(
        "workspace",
        "tone",
        "Answer briefly, lead with the result.",
        "a",
        Some("/p/a"),
    )
    .unwrap();
    s.remember_in_project(
        "workspace",
        "other-deploy",
        "Deploys of the other project run on Fly.",
        "a",
        Some("/p/b"),
    )
    .unwrap();
    let a = |q: &str| keys(&s.recall_in_project(q, None, Some("/p/a"), 10).unwrap()).join(",");
    // Failing before: the old path needed "ship", "publish" and "deploy" in one note and then the whole string as a
    // substring, so three synonyms of which one is in the note found nothing.
    assert_eq!(a("ship publish deploy"), "deploy-target");
    // A word the note holds in another form still joins (the index stems).
    assert_eq!(a("shipping publishing deployed"), "deploy-target");
    // The note that holds more of the words comes first; one that holds a single word follows.
    assert_eq!(a("release notes deploy").split(',').count(), 2);
    assert!(a("release notes deploy").starts_with("release-notes"));
    // A single exact word still ranks its note first (as before), and a stop word alone is not a query.
    assert_eq!(a("vercel"), "deploy-target");
    assert_eq!(a("friday"), "release-notes");
    // The other project's note never appears, however the words match it.
    assert!(!a("fly deploy").contains("other-deploy"));
    // Controls: nothing matches nothing; the substring fallback still finds an infix; a limit still cuts.
    assert_eq!(a("zebra giraffe"), "");
    assert_eq!(a("ercel"), "deploy-target");
    assert_eq!(
        s.recall_in_project("deploy release", None, Some("/p/a"), 1)
            .unwrap()
            .len(),
        1
    );
}
