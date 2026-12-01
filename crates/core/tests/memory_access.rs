//! Who reads and who writes each side of the memory (the owner on the Memory page: "make sure we're actually saving on
//! the right trick or it's not just making the page look pretty"). Each Pilot reads and writes the Personal notes and
//! each workspace's until the person turns that off for it there; Auto, the default, is both. These go through the
//! store: what a Pilot's turn is given, what its memory tools find, what it may keep, and that the setting and every
//! change the page makes are still there when the store is opened again.
use sequence_core::memapi;
use sequence_core::memlayers::{Access, Layer, MemOpts, Place, Who, AUTO};
use sequence_core::teammates::dm_thread_key;
use sequence_core::workspaces::LinkKind;
use sequence_core::Store;
use serde_json::json;
use std::path::PathBuf;

const FOLDER: &str = "/w/northwind/app";

struct World {
    s: Store,
    ws: String,
    /// Ada's direct messages, Bo's, and a plain chat with no Pilot, all in the workspace's folder.
    ada: i64,
    bo: i64,
    plain: i64,
}

fn me() -> Who {
    Who::Person("me".into())
}

/// A team workspace linking one folder, a Personal note and a workspace note, and three chats in that folder.
fn world_in(s: Store) -> World {
    let ws = s.create_workspace("Northwind", "me").unwrap().id;
    s.workspace_link(&ws, "me", LinkKind::Project, FOLDER)
        .unwrap();
    let chat = |title: &str| {
        s.create_thread_as(title, "claude", None, "chat", Some(FOLDER))
            .unwrap()
    };
    let (ada, bo, plain) = (chat("Ada"), chat("Bo"), chat("Plain"));
    s.set_kv(&dm_thread_key(ada), "ada").unwrap();
    s.set_kv(&dm_thread_key(bo), "bo").unwrap();
    let topic = |t: &str| MemOpts {
        topic: t.into(),
        ..Default::default()
    };
    s.mem_remember(
        &me(),
        &Place::default(),
        Layer::Person,
        "short answers, no preamble",
        &topic("tone"),
    )
    .unwrap();
    let here = Place {
        workspace: Some(ws.clone()),
        project: Some(FOLDER.into()),
        ..Default::default()
    };
    s.mem_remember(
        &me(),
        &here,
        Layer::Workspace,
        "releases go out on tuesdays",
        &topic("releases"),
    )
    .unwrap();
    World {
        s,
        ws,
        ada,
        bo,
        plain,
    }
}

fn world() -> World {
    world_in(Store::memory_db().unwrap())
}

/// The topics a turn of `thread` is given.
fn given(s: &Store, thread: i64) -> Vec<String> {
    let mut keys: Vec<String> = s
        .mem_recall_turn("what do we do", 24_000, thread, Some(FOLDER))
        .unwrap()
        .items()
        .into_iter()
        .map(|m| m.key)
        .collect();
    keys.sort();
    keys
}

/// The topics a run of `thread` finds with its memory tools.
fn found(s: &Store, thread: i64) -> Vec<String> {
    let (who, place) = s.mem_brain_seat(thread);
    let mut keys: Vec<String> = s
        .mem_search_in(thread, &who, &place, "")
        .unwrap()
        .into_iter()
        .map(|(e, _)| e.topic)
        .collect();
    keys.sort();
    keys
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-memaccess-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn auto_lets_every_pilot_read_and_write_both_sides() {
    let w = world();
    assert_eq!(w.s.mem_access(None, "ada").unwrap(), AUTO);
    assert_eq!(w.s.mem_access(Some(&w.ws), "ada").unwrap(), AUTO);
    assert!(w.s.mem_access_all().unwrap().is_empty(), "Auto is no row");
    for t in [w.ada, w.bo, w.plain] {
        assert_eq!(given(&w.s, t), ["releases", "tone"]);
        assert_eq!(found(&w.s, t), ["releases", "tone"]);
    }
    w.s.mem_remember_scoped(
        w.ada,
        "workspace",
        "standup",
        "standup is at ten",
        None,
        "r1",
    )
    .unwrap();
    w.s.mem_remember_scoped(
        w.ada,
        "personal",
        "editor",
        "uses a light theme",
        None,
        "r1",
    )
    .unwrap();
}

#[test]
fn a_pilot_turned_off_for_reading_a_side_is_given_none_of_it_and_finds_none_of_it() {
    let w = world();
    let off = Access {
        read: false,
        write: true,
    };
    w.s.mem_access_set(Some(&w.ws), "ada", off).unwrap();
    assert_eq!(given(&w.s, w.ada), ["tone"], "Ada's turn: Personal only");
    assert_eq!(
        found(&w.s, w.ada),
        ["tone"],
        "Ada's memory tools: Personal only"
    );
    // The setting is Ada's alone, on that side alone: Bo and a chat with no Pilot still read the workspace.
    assert_eq!(given(&w.s, w.bo), ["releases", "tone"]);
    assert_eq!(given(&w.s, w.plain), ["releases", "tone"]);
    // A turn that runs as Ada in a plain chat (an @-mention) is held to it too.
    let r =
        w.s.mem_recall_turn_as("what do we do", 24_000, w.plain, Some(FOLDER), Some("ada"))
            .unwrap();
    assert_eq!(
        r.items().into_iter().map(|m| m.key).collect::<Vec<_>>(),
        ["tone"]
    );
    w.s.mem_access_set(None, "ada", off).unwrap();
    assert!(given(&w.s, w.ada).is_empty(), "both sides off: nothing");
    // Its own notes sit on the Personal side, so its own recall gives none of them either.
    w.s.mem_access_set(None, "ada", AUTO).unwrap();
    w.s.mate_remember("ada", "global", "ada keeps this", None)
        .unwrap();
    assert_eq!(
        w.s.mate_recall_in("ada", Some(FOLDER), 2000).unwrap().len(),
        1
    );
    w.s.mem_access_set(None, "ada", off).unwrap();
    assert!(w
        .s
        .mate_recall_in("ada", Some(FOLDER), 2000)
        .unwrap()
        .is_empty());
    // Back to both on is Auto again: the row goes and the notes come back.
    w.s.mem_access_set(None, "ada", AUTO).unwrap();
    w.s.mem_access_set(Some(&w.ws), "ada", AUTO).unwrap();
    assert!(w.s.mem_access_all().unwrap().is_empty());
    assert_eq!(given(&w.s, w.ada), ["releases", "tone"]);
}

#[test]
fn a_pilot_turned_off_for_writing_a_side_is_refused_there_and_keeps_writing_elsewhere() {
    let w = world();
    let read_only = Access {
        read: true,
        write: false,
    };
    w.s.mem_access_set(Some(&w.ws), "ada", read_only).unwrap();
    let e =
        w.s.mem_remember_scoped(
            w.ada,
            "workspace",
            "standup",
            "standup is at ten",
            None,
            "r1",
        )
        .unwrap_err();
    assert!(
        e.contains("ada may not add to this workspace's memory"),
        "{e}"
    );
    w.s.mem_remember_scoped(
        w.ada,
        "personal",
        "editor",
        "uses a light theme",
        None,
        "r1",
    )
    .expect("Personal is still Auto");
    w.s.mem_remember_scoped(
        w.bo,
        "workspace",
        "standup",
        "standup is at ten",
        None,
        "r2",
    )
    .expect("Bo is still Auto");
    // The person writes wherever they like: the setting is about Pilots.
    w.s.mem_remember_scoped(w.plain, "workspace", "lunch", "lunch at noon", None, "r3")
        .unwrap();
    w.s.mem_access_set(None, "ada", read_only).unwrap();
    let e =
        w.s.mem_remember_scoped(w.ada, "personal", "editor", "uses a dark theme", None, "r1")
            .unwrap_err();
    assert!(e.contains("ada may not add to your personal memory"), "{e}");
    assert!(
        w.s.mate_remember("ada", "global", "ada keeps this", None)
            .is_err(),
        "its own notes are Personal"
    );
    assert!(w
        .s
        .mate_remember("bo", "global", "bo keeps this", None)
        .is_ok());
    // Reading is untouched by writing being off.
    assert_eq!(
        given(&w.s, w.ada),
        ["editor", "lunch", "releases", "standup", "tone"]
    );
}

#[test]
fn the_page_commands_set_and_list_what_each_pilot_may_do() {
    let w = world();
    let set =
        json!({ "by": "me", "workspace": w.ws, "pilot": "ada", "read": false, "write": true });
    assert_eq!(
        memapi::call(&w.s, "memory_access_set", &set).unwrap(),
        json!({ "read": false, "write": true })
    );
    let personal = json!({ "by": "me", "pilot": "bo", "read": true, "write": false });
    memapi::call(&w.s, "memory_access_set", &personal).unwrap();
    assert_eq!(
        memapi::call(&w.s, "memory_access", &json!({ "by": "me" })).unwrap(),
        json!([
            { "workspace": null, "pilot": "bo", "read": true, "write": false },
            { "workspace": w.ws, "pilot": "ada", "read": false, "write": true },
        ])
    );
    assert_eq!(
        given(&w.s, w.ada),
        ["tone"],
        "set through the page, held by the turn"
    );
}

/// The app closed and opened again: the access setting, and every change the Memory page makes to a note (edit, pin,
/// move, forget), are in the store the next run opens, and its turns are held to them.
#[test]
fn access_and_every_note_change_survive_opening_the_store_again() {
    let path = tmp("restart").join("sequence.db");
    let w = world_in(Store::open(&path).unwrap());
    let (ws, ada) = (w.ws.clone(), w.ada);
    let uid = |s: &Store, topic: &str| {
        let (who, place) = s.mem_brain_seat(w.plain);
        s.mem_search(&who, &place, "")
            .unwrap()
            .into_iter()
            .find(|(e, _)| e.topic == topic)
            .map(|(e, _)| e.uid)
            .unwrap()
    };
    let call = |s: &Store, cmd: &str, args: serde_json::Value| memapi::call(s, cmd, &args).unwrap();
    let off = json!({ "by": "me", "workspace": ws, "pilot": "ada", "read": false, "write": false });
    call(&w.s, "memory_access_set", off);
    let tone = uid(&w.s, "tone");
    call(
        &w.s,
        "memory_edit",
        json!({ "by": "me", "uid": tone, "text": "short answers, no preamble, no emoji" }),
    );
    let e = w.s.mem_by_uid(&tone).unwrap().unwrap();
    w.s.mem_pin(&me(), &w.s.mem_place_of(&e), e.id, true)
        .unwrap();
    w.s.mem_remember(
        &me(),
        &Place::default(),
        Layer::Person,
        "the office is closed on fridays",
        &MemOpts {
            topic: "office".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let office = uid(&w.s, "office");
    call(
        &w.s,
        "memory_move",
        json!({ "by": "me", "uid": office, "to": "workspace", "workspace": ws }),
    );
    let releases = uid(&w.s, "releases");
    call(
        &w.s,
        "memory_forget",
        json!({ "by": "me", "uid": releases }),
    );
    drop(w);

    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.mem_access(Some(&ws), "ada").unwrap(),
        Access {
            read: false,
            write: false
        }
    );
    let tone_now = s.mem_by_uid(&tone).unwrap().unwrap();
    assert!(
        tone_now.text.ends_with("no emoji") && tone_now.pinned,
        "edited and pinned: {tone_now:?}"
    );
    let office_now = s.mem_note(s.mem_by_uid(&office).unwrap().unwrap());
    assert_eq!(
        office_now.workspace.as_deref(),
        Some(ws.as_str()),
        "moved to the workspace"
    );
    assert!(
        s.mem_by_uid(&releases)
            .unwrap()
            .unwrap()
            .deleted_at
            .is_some(),
        "forgotten"
    );
    // Read back by the core: Ada's turn has no workspace note, and she may not write there.
    assert_eq!(given(&s, ada), ["tone"]);
    assert!(s
        .mem_remember_scoped(ada, "workspace", "standup", "standup is at ten", None, "r1")
        .is_err());
}
