//! D4: memory notes are tagged with a project, a chat and a thread; writes default to the calling thread's, and
//! recall can filter by each.
use sequence_core::store::MemoryTags;
use sequence_core::Store;

fn keys(v: &[sequence_core::store::MemoryItem]) -> Vec<String> {
    let mut k: Vec<String> = v.iter().map(|m| m.key.clone()).collect();
    k.sort();
    k
}

#[test]
fn a_sub_agent_thread_tags_its_chat_and_inherits_the_chat_project() {
    let s = Store::memory_db().unwrap();
    let chat = s
        .create_thread_as("Build", "claude", None, "chat", Some("/p/alpha"))
        .unwrap();
    let sub = s.create_thread("helper", "codex", Some(chat)).unwrap();
    let subsub = s.create_thread("deeper", "codex", Some(sub)).unwrap();
    let t = s.memory_tags_for_thread(subsub).unwrap();
    assert_eq!(t.project.as_deref(), Some("/p/alpha"));
    assert_eq!(t.chat, Some(chat));
    assert_eq!(t.thread, Some(subsub));
    assert_eq!(
        s.memory_tags_for_thread(9999).unwrap(),
        MemoryTags::default()
    );
}

#[test]
fn tagged_notes_round_trip_and_recall_filters_by_each_tag() {
    let s = Store::memory_db().unwrap();
    let a = s
        .create_thread_as("A", "claude", None, "chat", Some("/p/alpha"))
        .unwrap();
    let a_sub = s.create_thread("a-helper", "codex", Some(a)).unwrap();
    let b = s
        .create_thread_as("B", "claude", None, "chat", Some("/p/beta"))
        .unwrap();
    s.remember("workspace", "global", "everyone sees this", "you")
        .unwrap();
    s.remember_tagged(
        "workspace",
        "in-a",
        "alpha chat",
        "claude",
        &s.memory_tags_for_thread(a).unwrap(),
    )
    .unwrap();
    s.remember_tagged(
        "workspace",
        "in-a-sub",
        "alpha helper",
        "codex",
        &s.memory_tags_for_thread(a_sub).unwrap(),
    )
    .unwrap();
    s.remember_tagged(
        "workspace",
        "in-b",
        "beta chat",
        "claude",
        &s.memory_tags_for_thread(b).unwrap(),
    )
    .unwrap();

    let all = s.recall("", 50).unwrap();
    let sub_note = all.iter().find(|m| m.key == "in-a-sub").unwrap();
    assert_eq!(sub_note.project.as_deref(), Some("/p/alpha"));
    assert_eq!(sub_note.chat, Some(a));
    assert_eq!(sub_note.thread, Some(a_sub));
    let g = all.iter().find(|m| m.key == "global").unwrap();
    assert_eq!((g.project.clone(), g.chat, g.thread), (None, None, None));

    let by_project = |include_global| {
        let f = MemoryTags {
            project: Some("/p/alpha".into()),
            ..Default::default()
        };
        keys(&s.recall_filtered("", 50, &f, include_global).unwrap())
    };
    assert_eq!(by_project(false), vec!["in-a", "in-a-sub"]);
    assert_eq!(by_project(true), vec!["global", "in-a", "in-a-sub"]);
    let f = MemoryTags {
        chat: Some(a),
        ..Default::default()
    };
    assert_eq!(
        keys(&s.recall_filtered("", 50, &f, false).unwrap()),
        vec!["in-a", "in-a-sub"]
    );
    let f = MemoryTags {
        thread: Some(a_sub),
        ..Default::default()
    };
    assert_eq!(
        keys(&s.recall_filtered("", 50, &f, false).unwrap()),
        vec!["in-a-sub"]
    );
    let f = MemoryTags {
        chat: Some(b),
        ..Default::default()
    };
    assert_eq!(
        keys(&s.recall_filtered("helper", 50, &f, false).unwrap()),
        Vec::<String>::new()
    );
    // A turn in beta still sees global and beta notes only (the W13-34 rule is unchanged).
    let turn: Vec<String> = s
        .recall_for_turn_in("", 50, Some("/p/beta"))
        .unwrap()
        .into_iter()
        .map(|(m, _)| m.key)
        .collect();
    assert!(turn.contains(&"in-b".to_string()) && turn.contains(&"global".to_string()));
    assert!(!turn.contains(&"in-a".to_string()));
}

#[test]
fn rewriting_a_key_moves_it_to_the_new_tags() {
    let s = Store::memory_db().unwrap();
    let t = MemoryTags {
        project: Some("/p/a".into()),
        chat: Some(1),
        thread: Some(2),
    };
    s.remember_tagged("team", "k", "v1", "x", &t).unwrap();
    // Changed contract (schema 12, wave 16: a key is unique per scope and project, the plan's project-safe memory): writing the
    // key again with no project no longer moves project a's note; it is a separate global note, and a's stays as it was.
    s.remember_tagged("team", "k", "v2", "x", &MemoryTags::default())
        .unwrap();
    let all = s.recall("", 10).unwrap();
    assert_eq!(all.len(), 2);
    let a = all.iter().find(|m| m.project.is_some()).unwrap();
    let g = all.iter().find(|m| m.project.is_none()).unwrap();
    assert_eq!((a.body.as_str(), a.chat), ("v1", Some(1)));
    assert_eq!((g.body.as_str(), g.chat), ("v2", None));
    // Rewriting the same project's key still moves that note to the new chat and thread tags.
    let moved = MemoryTags {
        project: Some("/p/a".into()),
        chat: Some(7),
        thread: Some(8),
    };
    s.remember_tagged("team", "k", "v3", "x", &moved).unwrap();
    let all = s.recall("", 10).unwrap();
    assert_eq!(all.len(), 2);
    let a = all.iter().find(|m| m.project.is_some()).unwrap();
    assert_eq!(
        (a.body.as_str(), a.chat, a.thread),
        ("v3", Some(7), Some(8))
    );
}

#[test]
fn a_schema_8_database_gains_the_tag_columns_and_keeps_its_notes() {
    let dir = std::env::temp_dir().join(format!("d4-mig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.db");
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.remember_in_project("workspace", "old", "from v8", "you", Some("/p/x"))
            .unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        // Simulate a schema 8 file: drop the D4 columns and the version.
        c.execute_batch("PRAGMA user_version=8;").unwrap();
        crate::common::drop_columns(&c, "memory", &["chat_id", "thread_id"]);
    }
    let s = Store::open(&path).unwrap();
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
    let all = s.recall("", 10).unwrap();
    assert_eq!(all[0].key, "old");
    assert_eq!(
        (all[0].project.as_deref(), all[0].chat, all[0].thread),
        (Some("/p/x"), None, None)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
