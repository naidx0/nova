//! Aliases (ticket 60, memory-recall proposal 2): the other words someone might search a note with, written by the agent
//! when it saves the note, indexed beside the key and the body (the third column of `memory_fts`, bm25 weights 5/1/2)
//! and never shown. They are write-time query expansion: the retriever hears "ship" and "live" for a note that says
//! "deploys", at the cost of a few words in the write and nothing per turn.
use sequence_core::recall::{note_line, ALIASES_MAX};
use sequence_core::store::MemoryTags;
use sequence_core::Store;

const P: &str = "C:/w/acme/app";

fn tags() -> MemoryTags {
    MemoryTags {
        project: Some(P.into()),
        ..Default::default()
    }
}

fn note(s: &Store, key: &str, body: &str, aliases: Option<&str>) {
    s.remember_agent_note_aliased("workspace", key, body, aliases, "run-1", &tags())
        .unwrap();
}

fn id_of(s: &Store, key: &str) -> i64 {
    s.recall_in_project("", None, Some(P), 50)
        .unwrap()
        .into_iter()
        .find(|m| m.key == key)
        .unwrap()
        .id
}

fn matched(s: &Store, prompt: &str) -> Vec<String> {
    s.recall_for_turn_in(prompt, 12, Some(P))
        .unwrap()
        .into_iter()
        .filter(|(_, why)| *why == "match")
        .map(|(m, _)| m.key)
        .collect()
}

/// The paraphrase the recall eval fails: no word of the query is in the note, a word of its aliases is. The control is
/// the same note saved without aliases, which the query does not find.
#[test]
fn an_alias_finds_a_note_no_word_of_the_query_is_in() {
    let with = Store::memory_db().unwrap();
    let without = Store::memory_db().unwrap();
    let body = "Production deploys go through Vercel from the main branch.";
    note(
        &with,
        "deploy-target",
        body,
        Some("ship publish release website live"),
    );
    note(&without, "deploy-target", body, None);
    for s in [&with, &without] {
        note(s, "tone", "Answer briefly, lead with the result.", None);
    }
    assert_eq!(matched(&with, "ship the website live"), ["deploy-target"]);
    assert!(
        matched(&without, "ship the website live").is_empty(),
        "control: without aliases the same query finds nothing"
    );
    // The agent's own search (the `memory` tool) finds it by an alias as well.
    let found = with
        .recall_as("publish", None, &tags(), 10)
        .unwrap()
        .into_iter()
        .map(|m| m.key)
        .collect::<Vec<_>>();
    assert_eq!(found, ["deploy-target"]);
    // The index stems the aliases like the rest: "shipping" joins "ship".
    assert_eq!(matched(&with, "we are shipping it"), ["deploy-target"]);
}

/// bm25 weights 5/1/2: a word in the key outranks the same word in the aliases, which outranks the body. Three notes of
/// the same shape each hold "zebra" in one column.
#[test]
fn the_columns_weigh_key_then_aliases_then_body() {
    let s = Store::memory_db().unwrap();
    note(
        &s,
        "in-body",
        "alpha beta zebra gamma delta",
        Some("one two three"),
    );
    note(
        &s,
        "in-aliases",
        "alpha beta gamma delta epsilon",
        Some("one zebra three"),
    );
    note(
        &s,
        "zebra",
        "alpha beta gamma delta epsilon",
        Some("one two three"),
    );
    let keys: Vec<String> = s
        .recall_as("zebra", None, &tags(), 10)
        .unwrap()
        .into_iter()
        .map(|m| m.key)
        .collect();
    assert_eq!(keys, ["zebra", "in-aliases", "in-body"]);
}

/// Aliases are not the note's line, so the 4,096-byte block, the order of its lines and the cursor hash of each line are
/// byte for byte what they are without aliases (the prompt cache holds). Two stores differ only in the aliases; the
/// prompt matches the body in both so the same notes are chosen.
#[test]
fn aliases_change_neither_the_note_line_nor_the_block_nor_the_cursor() {
    let with = Store::memory_db().unwrap();
    let without = Store::memory_db().unwrap();
    for (s, aliases) in [
        (&with, Some("ship publish zebra giraffe")),
        (&without, None),
    ] {
        s.remember_in_project(
            "workspace",
            "older",
            "Lint runs before every commit.",
            "a",
            Some(P),
        )
        .unwrap();
        note(
            s,
            "deploy-target",
            "Production deploys go through Vercel.",
            aliases,
        );
        note(s, "tone", "Answer briefly.", aliases);
    }
    let line = |s: &Store, key: &str| -> String {
        note_line(
            &s.recall_in_project("", None, Some(P), 50)
                .unwrap()
                .into_iter()
                .find(|m| m.key == key)
                .unwrap(),
        )
    };
    assert_eq!(
        line(&with, "deploy-target"),
        line(&without, "deploy-target")
    );
    assert!(!line(&with, "deploy-target").contains("zebra"));
    let a = with
        .recall_turn("how do deploys work", 8_000, Some(P))
        .unwrap();
    let b = without
        .recall_turn("how do deploys work", 8_000, Some(P))
        .unwrap();
    let (block_a, cursor_a) = a.block(None);
    let (block_b, cursor_b) = b.block(None);
    assert!(block_a.contains("deploy-target"));
    assert_eq!(block_a, block_b, "the block is the same bytes");
    assert_eq!(cursor_a, cursor_b, "every line hashes the same");
    assert!(!block_a.contains("zebra") && !block_a.contains("giraffe"));
    // Saving aliases on a note already sent moves nothing: its time and line stay, so a session that has read it is not
    // told it again.
    let before = with
        .recall_turn("how do deploys work", 8_000, Some(P))
        .unwrap()
        .block(None)
        .1;
    note(
        &with,
        "deploy-target",
        "Production deploys go through Vercel.",
        Some("yet another alias"),
    );
    let (again, _) = with
        .recall_turn("how do deploys work", 8_000, Some(P))
        .unwrap()
        .block(Some(&before));
    assert_eq!(
        again, "",
        "a cursor that has read the note is not sent it again"
    );
}

/// An agent's aliases pass through the redaction its body does, so a key it read never lands in the index. The values
/// are obviously fake.
#[test]
fn aliases_are_redacted_like_the_body() {
    let s = Store::memory_db().unwrap();
    note(
        &s,
        "deploy",
        "Deploys use the token in the vault.",
        Some("ship sk-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0123 DB_PASSWORD=hunter2fake"),
    );
    let stored = s.note_aliases(id_of(&s, "deploy")).unwrap().unwrap();
    assert!(
        !stored.contains("sk-FAKE") && !stored.contains("hunter2fake"),
        "{stored}"
    );
    assert!(stored.starts_with("ship [redacted]"), "{stored}");
    // And the index never saw the secret.
    assert!(s
        .recall_as("hunter2fake", None, &tags(), 10)
        .unwrap()
        .is_empty());
}

/// Aliases are a few words: whitespace collapses and the text is cut at [`ALIASES_MAX`] bytes on a word, so a note
/// cannot carry a paragraph there. Blank aliases are none.
#[test]
fn aliases_are_trimmed_and_capped() {
    let s = Store::memory_db().unwrap();
    note(&s, "a", "one", Some("  ship \n\n publish\tlive  "));
    assert_eq!(
        s.note_aliases(id_of(&s, "a")).unwrap().unwrap(),
        "ship publish live"
    );
    let long = (0..200)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    note(&s, "b", "two", Some(&long));
    let stored = s.note_aliases(id_of(&s, "b")).unwrap().unwrap();
    assert!(
        stored.len() <= ALIASES_MAX && stored.len() > ALIASES_MAX - 12,
        "{}",
        stored.len()
    );
    assert!(long.starts_with(&stored), "cut from the end, on a word");
    assert!(!stored.ends_with("wor"), "{stored}");
    note(&s, "c", "three", Some("   "));
    assert_eq!(s.note_aliases(id_of(&s, "c")).unwrap().unwrap(), "");
}

/// A rewrite: the same text keeps the aliases (and the note's time, as it did); new text with no aliases clears them,
/// because they described the old text; new text with aliases replaces them. A save with no aliases at all (the person's
/// own, from the Memory tab) is a rewrite with no aliases.
#[test]
fn a_rewrite_keeps_aliases_for_the_same_text_and_clears_them_for_new_text() {
    let s = Store::memory_db().unwrap();
    note(&s, "k", "Deploys go through Vercel.", Some("ship publish"));
    let id = id_of(&s, "k");
    let at = |s: &Store| s.recall_in_project("", None, Some(P), 5).unwrap()[0].updated_at;
    let t0 = at(&s);
    // The same text again, without aliases: they stay.
    note(&s, "k", "Deploys go through Vercel.", None);
    assert_eq!(s.note_aliases(id).unwrap().unwrap(), "ship publish");
    assert_eq!(at(&s), t0, "same text keeps its time");
    // The same text with other aliases: replaced, time unmoved.
    note(&s, "k", "Deploys go through Vercel.", Some("release live"));
    assert_eq!(s.note_aliases(id).unwrap().unwrap(), "release live");
    assert_eq!(at(&s), t0);
    // New text, no aliases: cleared (they described the old text).
    note(&s, "k", "Deploys go through Fly.", None);
    assert_eq!(s.note_aliases(id).unwrap().unwrap(), "");
    assert!(
        matched(&s, "release live").is_empty(),
        "the index forgot them"
    );
    // New text with aliases: those.
    note(&s, "k", "Deploys go through Netlify.", Some("host publish"));
    assert_eq!(s.note_aliases(id).unwrap().unwrap(), "host publish");
    // The person's own save (no aliases in that API) of new text clears them too.
    s.remember_tagged("workspace", "k", "Deploys are manual.", "you", &tags())
        .unwrap();
    assert_eq!(s.note_aliases(id).unwrap().unwrap(), "");
}

/// Forget and Undo keep the aliases: the history row has the column, so a restored note is found by the same words.
#[test]
fn undo_brings_the_aliases_back() {
    let s = Store::memory_db().unwrap();
    note(&s, "k", "Deploys go through Vercel.", Some("ship publish"));
    let id = id_of(&s, "k");
    assert!(s.forget_note(id).unwrap());
    assert!(matched(&s, "ship it").is_empty());
    let back = s.restore_note(id).unwrap().unwrap();
    assert_eq!(s.note_aliases(back.id).unwrap().unwrap(), "ship publish");
    assert_eq!(matched(&s, "ship it"), ["k"]);
}

/// Scope: an alias is part of its note, so another project's note is never found by it.
#[test]
fn an_alias_never_finds_another_projects_note() {
    let s = Store::memory_db().unwrap();
    s.remember_agent_note_aliased(
        "workspace",
        "theirs",
        "Deploys go through Fly.",
        Some("ship zebra"),
        "run-2",
        &MemoryTags {
            project: Some("C:/w/globex/site".into()),
            ..Default::default()
        },
    )
    .unwrap();
    note(&s, "mine", "Lint before commit.", Some("style"));
    assert!(matched(&s, "ship zebra").is_empty());
    assert!(s.recall_as("zebra", None, &tags(), 10).unwrap().is_empty());
}

/// Schema 28: a version 27 database (two-column porter index, no `aliases` column on `memory` or `memory_history`) gets
/// both columns and the three-column index, keeps every note, and indexes aliases saved afterwards. The specimen is
/// built by taking the columns away from a current store.
#[test]
fn a_version_27_database_gets_the_aliases_column_and_the_three_column_index() {
    let dir = std::env::temp_dir().join(format!("seq-aliases-v27-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("v27.db");
    let tone = {
        let s = Store::open(&path).unwrap();
        s.remember_in_project(
            "workspace",
            "freeze",
            "Deploys are frozen from Friday",
            "a",
            Some(P),
        )
        .unwrap();
        s.remember_in_project("workspace", "tone", "Answer briefly", "a", Some(P))
            .unwrap();
        let tone = id_of(&s, "tone");
        s.forget_note(tone).unwrap();
        tone
    };
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "DROP TRIGGER memory_ai; DROP TRIGGER memory_ad; DROP TRIGGER memory_au; DROP TABLE memory_fts;",
        )
        .unwrap();
        crate::common::drop_columns(&c, "memory", &["aliases"]);
        crate::common::drop_columns(&c, "memory_history", &["aliases"]);
        c.execute_batch(
            "CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, content='memory', content_rowid='id', tokenize='porter unicode61');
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
             PRAGMA user_version=27;",
        )
        .unwrap();
        let has = |t: &str| -> bool {
            c.prepare(&format!(
                "SELECT 1 FROM pragma_table_info('{t}') WHERE name='aliases'"
            ))
            .unwrap()
            .exists([])
            .unwrap()
        };
        assert!(
            !has("memory") && !has("memory_history"),
            "specimen: no aliases column"
        );
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.recall_in_project("", None, Some(P), 10).unwrap().len(),
        1,
        "no note lost"
    );
    note(
        &s,
        "freeze",
        "Deploys are frozen from Friday",
        Some("lockdown embargo"),
    );
    assert_eq!(matched(&s, "is there an embargo"), ["freeze"]);
    // The forgotten note's history row took the column: it comes back.
    assert!(
        s.restore_note(tone).unwrap().is_some(),
        "the note forgotten before the upgrade is restored"
    );
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, crate::common::current_schema_version());
    let cols: i64 = c
        .query_row(
            "SELECT count(*) FROM pragma_table_info('memory_fts')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cols, 3, "key, body, aliases");
    let _ = std::fs::remove_dir_all(&dir);
}
