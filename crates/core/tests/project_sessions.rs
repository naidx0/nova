//! Project sessions and the project list live in the store (schema version 5): a thread has a kind ("chat", "project" for an
//! orchestrator session, "member" for a group agent's run, "automation" for an unattended run) and the project folder it works in,
//! and the projects the person added are rows of their own, so the sidebar finds them after a restart.
use sequence_core::store::{ProjectRow, Store};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqproj-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_thread_keeps_its_kind_and_project_and_a_plain_one_is_a_chat() {
    let s = Store::memory_db().unwrap();
    let plain = s.create_thread("plain", "claude", None).unwrap();
    let lead = s
        .create_thread_as("Ship 0.4", "claude", None, "project", Some("C:/work/demo"))
        .unwrap();
    let run = s
        .create_thread_as("Team sync", "codex", None, "member", None)
        .unwrap();
    let t = s.thread(plain).unwrap().unwrap();
    assert_eq!((t.kind.as_str(), t.project.as_deref()), ("chat", None));
    let t = s.thread(lead).unwrap().unwrap();
    assert_eq!(
        (t.kind.as_str(), t.project.as_deref()),
        ("project", Some("C:/work/demo"))
    );
    let all = s.threads().unwrap();
    let kinds: Vec<(i64, &str)> = all.iter().map(|t| (t.id, t.kind.as_str())).collect();
    for want in [(plain, "chat"), (lead, "project"), (run, "member")] {
        assert!(kinds.contains(&want), "{want:?} in {kinds:?}");
    }
    let json = serde_json::to_value(&all[0]).unwrap();
    assert!(
        json.get("kind").is_some() && json.get("project").is_some(),
        "list_threads carries kind and project: {json}"
    );
}

#[test]
fn an_unknown_kind_is_refused_and_nothing_is_written() {
    let s = Store::memory_db().unwrap();
    assert!(s
        .create_thread_as("x", "claude", None, "robot", None)
        .is_err());
    assert!(s.threads().unwrap().is_empty(), "no row for a refused kind");
    let t = s.create_thread("x", "claude", None).unwrap();
    assert!(s.set_thread_kind(t, "robot").is_err());
    assert_eq!(s.thread(t).unwrap().unwrap().kind, "chat");
}

#[test]
fn any_chat_can_become_a_project_session_and_move_folder() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Fix onboarding", "claude", None).unwrap();
    assert!(s.set_thread_kind(t, "project").unwrap());
    assert_eq!(s.thread(t).unwrap().unwrap().kind, "project");
    assert!(s.set_thread_project(t, Some("/work/site")).unwrap());
    assert_eq!(
        s.thread(t).unwrap().unwrap().project.as_deref(),
        Some("/work/site")
    );
    assert!(
        !s.set_thread_kind(9999, "project").unwrap(),
        "an unknown thread changes nothing"
    );
}

/// A rename is the store's, not only the sidebar's: the Overview and a restart read `list_threads` and `chats_list`.
#[test]
fn a_rename_is_kept_in_the_store_for_threads_and_group_chats() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Old name", "claude", None).unwrap();
    assert!(s.rename_thread(t, "Release notes").unwrap());
    assert_eq!(s.thread(t).unwrap().unwrap().title, "Release notes");
    assert_eq!(s.threads().unwrap()[0].title, "Release notes");
    assert!(
        !s.rename_thread(9999, "x").unwrap(),
        "an unknown thread changes nothing"
    );
    assert!(
        s.rename_thread(t, "   ").is_err(),
        "an empty name is refused, the old one stays"
    );
    assert_eq!(s.thread(t).unwrap().unwrap().title, "Release notes");
    s.create_chat("g1", "Team sync").unwrap();
    assert!(s.rename_chat("g1", "Launch room").unwrap());
    assert_eq!(s.chats().unwrap()[0].title, "Launch room");
    assert!(!s.rename_chat("nope", "x").unwrap());
}

#[test]
fn projects_are_listed_in_the_order_they_were_added_once_each_and_can_be_removed() {
    let s = Store::memory_db().unwrap();
    assert!(s.projects().unwrap().is_empty());
    assert!(s
        .add_project("c:/work/demo", "demo", "C:/work/demo")
        .unwrap());
    assert!(s
        .add_project("c:/work/site", "site", "C:/work/site")
        .unwrap());
    assert!(
        !s.add_project("c:/work/demo", "demo again", "C:/Work/Demo")
            .unwrap(),
        "the same folder id is added once"
    );
    let got: Vec<(String, String, String)> = s
        .projects()
        .unwrap()
        .into_iter()
        .map(|ProjectRow { id, name, path, .. }| (id, name, path))
        .collect();
    assert_eq!(
        got,
        [
            ("c:/work/demo".into(), "demo".into(), "C:/work/demo".into()),
            ("c:/work/site".into(), "site".into(), "C:/work/site".into())
        ]
    );
    assert!(s.remove_project("c:/work/demo").unwrap());
    assert!(!s.remove_project("c:/work/demo").unwrap());
    assert_eq!(s.projects().unwrap().len(), 1);
}

#[test]
fn a_version_4_store_gains_thread_kinds_and_the_project_list_and_keeps_its_threads() {
    let t = Tmp::new("v4");
    let path = t.0.join("sequence.db");
    // A database as version 4 left it: threads without kind or project, and no projects table.
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE threads(id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
               parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, UNIQUE(scope, key));
             INSERT INTO threads(title,agent,created_at,updated_at) VALUES('old chat','claude',1,1);
             PRAGMA user_version=4;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    let old = &s.threads().unwrap()[0];
    assert_eq!(
        (
            old.title.as_str(),
            old.kind.as_str(),
            old.project.as_deref()
        ),
        ("old chat", "chat", None)
    );
    assert!(
        s.add_project("p", "p", "/p").unwrap(),
        "the projects table exists"
    );
    drop(s);
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
    // Opening it again is a no-op (the columns are not added twice).
    let s = Store::open(&path).unwrap();
    assert_eq!(s.projects().unwrap().len(), 1);
}

/// Plan section 14, P1 (schema 48): a store from before keeps its projects, which gain no look until one is picked; a
/// picked look reads back and survives a reopen; `None` goes back to the default; a glyph or colour the app does not
/// offer is refused and writes nothing.
#[test]
fn a_project_look_is_kept_and_an_old_store_keeps_its_projects() {
    let t = Tmp::new("look");
    let path = t.0.join("sequence.db");
    {
        let s = Store::open(&path).unwrap();
        assert!(s
            .add_project("/p/website", "website", "/p/website")
            .unwrap());
    }
    // Fake the store version 47 left: no look columns.
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        crate::common::drop_columns(&c, "projects", &["icon", "color"]);
        c.execute_batch("PRAGMA user_version=47").unwrap();
    }
    let s = Store::open(&path).unwrap();
    let rows = s.projects().unwrap();
    assert_eq!(rows.len(), 1, "the old project is kept");
    assert_eq!(
        (
            rows[0].name.as_str(),
            rows[0].icon.as_deref(),
            rows[0].color.as_deref()
        ),
        ("website", None, None)
    );
    let look = sequence_core::project_look::look(&rows[0]);
    assert_eq!(
        (look.letters.as_str(), look.color.as_str()),
        ("WE", sequence_core::project_look::default_color("website"))
    );

    assert!(s
        .set_project_look("/p/website", Some("globe"), Some("teal"))
        .unwrap());
    assert!(
        !s.set_project_look("/p/none", Some("globe"), None).unwrap(),
        "no such project"
    );
    assert!(
        s.set_project_look("/p/website", Some("rocket-old"), None)
            .is_err(),
        "a glyph the app does not offer"
    );
    assert!(
        s.set_project_look("/p/website", None, Some("purple"))
            .is_err(),
        "a colour the app does not offer"
    );
    drop(s);
    let s = Store::open(&path).unwrap();
    let r = &s.projects().unwrap()[0];
    assert_eq!(
        (r.icon.as_deref(), r.color.as_deref()),
        (Some("globe"), Some("teal")),
        "the refused writes changed nothing"
    );
    assert!(s.set_project_look("/p/website", None, None).unwrap());
    let r = &s.projects().unwrap()[0];
    assert_eq!(
        (r.icon.as_deref(), r.color.as_deref()),
        (None, None),
        "back to the default"
    );
}

/// Review 10 (schema 49): a store from version 48 gains the style column with every project filled; Plain is kept and
/// survives a reopen, the look reads it, and Filled goes back to NULL. A project that is not there is `false`.
#[test]
fn a_project_style_is_kept_and_an_old_store_starts_filled() {
    let t = Tmp::new("style");
    let path = t.0.join("sequence.db");
    {
        let s = Store::open(&path).unwrap();
        assert!(s
            .add_project("/p/website", "website", "/p/website")
            .unwrap());
    }
    // Fake the store version 48 left: no style column.
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        crate::common::drop_columns(&c, "projects", &["style"]);
        c.execute_batch("PRAGMA user_version=48").unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.projects().unwrap()[0].style,
        None,
        "an old project starts filled"
    );
    assert!(s.set_project_style("/p/website", true).unwrap());
    assert!(
        !s.set_project_style("/p/none", true).unwrap(),
        "no such project"
    );
    drop(s);
    let s = Store::open(&path).unwrap();
    let r = &s.projects().unwrap()[0];
    assert_eq!(
        r.style.as_deref(),
        Some(sequence_core::project_look::PLAIN),
        "plain survives a reopen"
    );
    assert!(sequence_core::project_look::look(r).plain);
    assert!(s.set_project_style("/p/website", false).unwrap());
    assert_eq!(s.projects().unwrap()[0].style, None, "Filled is NULL again");
}
