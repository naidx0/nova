//! Memory scope (UI wave 2, slice 15; the owner's third pass, Oct 29 2026): the memory a turn is given, and what an
//! orchestrating lead's side threads are given, come from the turn's own project (and so its own workspace) plus the
//! person's global notes. Never from another workspace's project, never from a chat elsewhere, and never from a note
//! saved before scoping existed. In the owner's install two such notes ("This chat has no project folder." and
//! "ORHCESTRATE the whple thing...", saved with "Remember" on Oct 23 and 25 with no project) were given to a turn in
//! another workspace.
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::memreader::{ChatRecall, LayeredRecall, MemoryReader, Seat};
use sequence_core::store::MemoryTags;
use sequence_core::workspaces::LinkKind;
use sequence_core::{AgentEvent, Store};
use std::path::PathBuf;

const A: &str = r"C:\w\acme\app";
const B: &str = r"C:\w\globex\site";
const PROMPT: &str =
    "How do we deploy to the host? Orchestrate it if the project folder is missing.";

struct World {
    s: Store,
    wa: String,
    ta: i64,
    tb: i64,
    tn: i64,
}

/// Two workspaces, Acme and Globex, each linking one project folder with a chat in it, and one chat in no folder.
/// Each chat's agent remembered a deploy note with the harness tool (`memory_write`, scope `agent`: the calling
/// thread's project) and streamed a host note as a memory event; Globex's deploy note is pinned (the Memory tab's
/// pin: the same note saved again marked pinned). The person kept one note for every agent (the Memory tab's
/// "Remember something for every agent").
fn world() -> World {
    let s = Store::memory_db().unwrap();
    let wa = s.create_workspace("Acme", "max").unwrap().id;
    let wb = s.create_workspace("Globex", "max").unwrap().id;
    s.workspace_link(&wa, "max", LinkKind::Project, A).unwrap();
    s.workspace_link(&wb, "max", LinkKind::Project, B).unwrap();
    // Acme's folder is in the project list under a name the person gave it; Globex's is not listed.
    s.add_project(&A.replace('\\', "/").to_lowercase(), "Acme app", A)
        .unwrap();
    let ta = s
        .create_thread_as("Acme chat", "claude", None, "chat", Some(A))
        .unwrap();
    let tb = s
        .create_thread_as("Globex chat", "claude", None, "chat", Some(B))
        .unwrap();
    let tn = s
        .create_thread_as("Loose chat", "claude", None, "chat", None)
        .unwrap();
    s.mem_remember(
        &Who::Person("me".into()),
        &Place::default(),
        Layer::Person,
        "short answers, no preamble",
        &MemOpts {
            topic: "tone".into(),
            ..Default::default()
        },
    )
    .unwrap();
    for (t, word) in [(ta, "acme"), (tb, "globex")] {
        s.mem_remember_scoped(
            t,
            "agent",
            &format!("{word}-deploy"),
            &format!("deploy {word} with the release script"),
            None,
            "r1",
        )
        .unwrap();
        s.record_event(
            t,
            "claude",
            "2026-10-29",
            &AgentEvent::Memory {
                scope: "agent".into(),
                key: format!("{word}-host"),
                body: format!("the {word} deploy host is behind the vpn"),
            },
        )
        .unwrap();
    }
    s.mem_remember(
        &Who::Person("me".into()),
        &Place {
            workspace: Some(wb.clone()),
            project: Some(B.into()),
            ..Default::default()
        },
        Layer::Project,
        "deploy globex with the release script",
        &MemOpts {
            topic: "globex-deploy".into(),
            pinned: true,
            ..Default::default()
        },
    )
    .unwrap();
    World { s, wa, ta, tb, tn }
}

/// The keys a turn of `thread` working in `folder` (`None`: its own folder) is given, as the turn path packs it
/// (`mem_recall_turn`, the one engine, ticket 1556), and the block's text.
fn turn(s: &Store, thread: i64, prompt: &str, folder: Option<&str>) -> (Vec<String>, String) {
    let r = s.mem_recall_turn(prompt, 24_000, thread, folder).unwrap();
    let mut keys: Vec<String> = r.items().into_iter().map(|m| m.key).collect();
    keys.sort();
    (keys, r.block(None).0)
}

/// The flat engine's read (`recall_turn`) for the tests of notes that live only in the flat store: saved before
/// the one engine or written through the flat save path its table still serves.
fn flat_turn(s: &Store, prompt: &str, project: Option<&str>) -> (Vec<String>, String) {
    let r = s.recall_turn(prompt, 24_000, project).unwrap();
    let mut keys: Vec<String> = r.items().into_iter().map(|m| m.key).collect();
    keys.sort();
    (keys, r.block(None).0)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-memws-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_turn_in_workspace_a_never_receives_workspace_b_s_notes_and_back() {
    let w = world();
    let s = &w.s;
    for prompt in [PROMPT, ""] {
        let (a, block_a) = turn(s, w.ta, prompt, Some(A));
        let (b, block_b) = turn(s, w.tb, prompt, Some(B));
        // Each workspace's turn gets its own project's notes and the person's global note...
        assert_eq!(a, ["acme-deploy", "acme-host", "tone"], "{prompt:?}");
        assert_eq!(b, ["globex-deploy", "globex-host", "tone"], "{prompt:?}");
        // ...and not one byte of the other's, pinned, matched or recent.
        assert!(!block_a.contains("globex"), "{prompt:?}: {block_a}");
        assert!(!block_b.contains("acme"), "{prompt:?}: {block_b}");
        // A turn with no project folder (an unattended run) belongs to neither workspace: the global note only.
        let (none, block) = turn(s, w.tn, prompt, None);
        assert_eq!(none, ["tone"], "{prompt:?}: {block}");
    }
    // Negative control: the notes are all there, for the memory list.
    assert_eq!(s.mem_owned(&Who::Person("me".into())).unwrap().len(), 5);
}

#[test]
fn a_turn_given_its_folder_in_another_form_still_gets_its_own_project_s_notes() {
    let w = world();
    // The app resolves the turn's folder with `canonicalize` (on Windows `\\?\C:\...`); the thread and its notes keep
    // the folder as it was picked.
    let (a, _) = turn(&w.s, w.ta, PROMPT, Some(r"\\?\C:\w\acme\app"));
    assert_eq!(a, ["acme-deploy", "acme-host", "tone"]);
    let (a, _) = turn(&w.s, w.ta, PROMPT, Some(r"C:\w\acme\app\"));
    assert_eq!(a, ["acme-deploy", "acme-host", "tone"]);
    // Windows folders differ only by case; elsewhere case makes another folder.
    let (a, _) = turn(&w.s, w.ta, PROMPT, Some(r"c:\W\Acme\App"));
    if cfg!(windows) {
        assert_eq!(a, ["acme-deploy", "acme-host", "tone"]);
    } else {
        assert_eq!(a, ["tone"]);
    }
    // A folder that only starts like Acme's is another project.
    let (a, _) = turn(&w.s, w.ta, PROMPT, Some(r"C:\w\acme\app-old"));
    assert_eq!(a, ["tone"]);
}

#[test]
fn notes_saved_before_scoping_are_kept_and_listed_but_given_to_no_turn() {
    let dir = tmp("legacy");
    let path = dir.join("s.db");
    {
        let s = Store::open(&path).unwrap();
        s.create_thread_as("Acme chat", "claude", None, "chat", Some(A))
            .unwrap();
    }
    {
        // The store as version 23 left it: the memory columns it had, and the owner's two notes as his store holds them
        // (saved with "Remember", no project, chat or thread), plus an agent's note from before projects were recorded.
        let c = rusqlite::Connection::open(&path).unwrap();
        let v23 = [
            "id",
            "scope",
            "key",
            "body",
            "source_agent",
            "updated_at",
            "pinned",
            "project",
            "chat_id",
            "thread_id",
            "kind",
        ];
        let cols: Vec<String> = c
            .prepare("SELECT name FROM pragma_table_info('memory')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        // Changed contract (ticket 60): the index and its triggers name the `aliases` column since schema 28, so they go
        // before the columns do (a version 23 store had an index of its own, which the upgrade makes again).
        c.execute_batch(
            "DROP TRIGGER memory_ai; DROP TRIGGER memory_ad; DROP TRIGGER memory_au; DROP TABLE memory_fts;",
        )
        .unwrap();
        for col in cols.iter().filter(|c| !v23.contains(&c.as_str())) {
            crate::common::drop_columns(&c, "memory", &[col.as_str()]);
        }
        c.execute_batch(
            "PRAGMA user_version=23;
             INSERT INTO memory(scope,key,body,source_agent,updated_at) VALUES
               ('workspace','This chat has no project folder.','This chat has no project folder. Pick the folder the agent should work in, then send again.','you',1761229603000),
               ('workspace','ORHCESTRATE the whple thing, read waht','ORHCESTRATE the  whple thing, read waht you need, finsi hte wole thing','you',1761409441000),
               ('team','deploy','deploy with make release from the project folder','t3-claude-1',1761409442000);",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    let old = |keys: &[String]| {
        keys.iter()
            .filter(|k| k.starts_with("This chat") || k.starts_with("ORHC") || *k == "deploy")
            .count()
    };
    for p in [Some(A), Some(B), None] {
        let (keys, block) = flat_turn(&s, PROMPT, p);
        assert_eq!(old(&keys), 0, "{p:?}: {keys:?}");
        assert!(!block.contains("no project folder"), "{p:?}: {block}");
        // An agent's memory read applies the same rule.
        let read: Vec<String> = s
            .recall_in_project("folder", None, p, 50)
            .unwrap()
            .into_iter()
            .map(|m| m.key)
            .collect();
        assert_eq!(old(&read), 0, "{p:?}: {read:?}");
    }
    // Kept, listed, and marked as from before workspaces so the memory tab can show them apart.
    let all = s.recall("", 50).unwrap();
    assert_eq!(all.len(), 3);
    for m in &all {
        let j = serde_json::to_value(m).unwrap();
        assert_eq!(j["origin"], "before_workspaces", "{j}");
    }
    // Positive control: a note the person keeps for every agent after the upgrade reaches every turn...
    s.remember_tagged(
        "workspace",
        "tone",
        "short answers",
        "you",
        &MemoryTags::default(),
    )
    .unwrap();
    // ...and so does an old note the person saves again for every agent.
    s.remember("team", "deploy", "deploy with make release", "you")
        .unwrap();
    for p in [Some(A), Some(B), None] {
        let (keys, _) = flat_turn(&s, PROMPT, p);
        assert_eq!(keys, ["deploy", "tone"], "{p:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_orchestrating_lead_s_side_threads_in_a_get_nothing_of_b() {
    let w = world();
    let s = &w.s;
    // The lead in Acme starts a side thread the way the harness's delegate does: in its lead's folder. A later message to
    // it (`thread_message`) packs what `mem_recall_turn` gives for the side thread's own folder.
    let side = s
        .create_thread_as("Check the deploy", "codex", Some(w.ta), "chat", Some(A))
        .unwrap();
    let t = sequence_core::team::owned(s, w.ta, side).unwrap();
    // What a later message to the side thread is packed with (`thread_message`'s `mem_recall_turn` call).
    let given = |thread: i64, folder: Option<&str>| -> Vec<String> {
        let mut k: Vec<String> = s
            .mem_recall_turn(PROMPT, 24_000, thread, folder)
            .unwrap()
            .items()
            .into_iter()
            .map(|m| m.key)
            .collect();
        k.sort();
        k
    };
    assert_eq!(
        given(side, t.project.as_deref()),
        ["acme-deploy", "acme-host", "tone"]
    );
    // A lead with no folder (an unattended run) and its side thread: no project's notes at all.
    let lead = s
        .create_thread_as("Nightly", "claude", None, "automation", None)
        .unwrap();
    let side = s
        .create_thread_as("Sweep", "codex", Some(lead), "chat", None)
        .unwrap();
    let t = sequence_core::team::owned(s, lead, side).unwrap();
    assert_eq!(given(side, t.project.as_deref()), ["tone"]);
    // What an agent reads with the harness memory tool in Acme matches what its turn is given.
    let read: Vec<String> = s
        .mem_search(
            &Who::Person("me".into()),
            &Place {
                workspace: Some(w.wa.clone()),
                project: Some(A.into()),
                chat: Some(w.ta),
                team: None,
            },
            "",
        )
        .unwrap()
        .into_iter()
        .map(|(e, _)| if e.topic.is_empty() { e.key } else { e.topic })
        .collect();
    assert!(read.iter().all(|k| !k.starts_with("globex")), "{read:?}");
    let _ = w.tb;
}

#[test]
fn memory_given_to_a_turn_names_the_workspace_and_project_it_came_from() {
    let w = world();
    let s = &w.s;
    for (t, folder) in [(w.ta, A), (w.tb, B)] {
        let r = s.mem_recall_turn(PROMPT, 24_000, t, Some(folder)).unwrap();
        s.record_mem_recall(t, &r.rows()).unwrap();
    }
    let rows = |t: i64| serde_json::to_value(s.last_recall(t).unwrap()).unwrap();
    let a = rows(w.ta);
    let row = |j: &serde_json::Value, key: &str| -> serde_json::Value {
        j.as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"] == key)
            .unwrap_or_else(|| panic!("{key} in {j}"))
            .clone()
    };
    let deploy = row(&a, "acme-deploy");
    assert_eq!(deploy["origin"], "project", "{deploy}");
    assert_eq!(
        deploy["project"],
        sequence_core::store::project_key(A),
        "{deploy}"
    );
    assert_eq!(deploy["project_name"], "Acme app", "{deploy}");
    assert_eq!(deploy["workspace_id"], w.wa.as_str(), "{deploy}");
    assert_eq!(deploy["workspace_name"], "Acme", "{deploy}");
    // The streamed note belongs to its thread's project too.
    assert_eq!(row(&a, "acme-host")["workspace_name"], "Acme");
    // The person's global note comes from no workspace or project.
    let tone = row(&a, "tone");
    assert_eq!(tone["origin"], "global", "{tone}");
    for k in ["project", "project_name", "workspace_id", "workspace_name"] {
        assert!(tone.get(k).is_none(), "{k}: {tone}");
    }
    // A folder that is not in the project list is named by its folder.
    let deploy = row(&rows(w.tb), "globex-deploy");
    assert_eq!(deploy["project_name"], "site", "{deploy}");
    assert_eq!(deploy["workspace_name"], "Globex", "{deploy}");
}

/// Saving a note again (the Rules page's edit, the Memory tab's Undo after Forget) keeps it where it lives: a chat's
/// note stays that chat's and an old note stays from before workspaces. Only the person's explicit "Make global" or
/// "Remember for every agent" (`Store::remember`) makes a note global. Found by the UI wave 2b lane: both saved the note
/// again with no tags, which made a chat's note global, given to every workspace's turns.
#[test]
fn saving_a_note_again_with_no_tags_keeps_where_it_lives_and_only_make_global_makes_it_global() {
    use sequence_core::store::{NewNote, NoteKind, NoteOrigin};
    let dir = tmp("resave");
    let path = dir.join("s.db");
    let s = Store::open(&path).unwrap();
    // A run with no folder (an automation) is a chat of its own; its agent remembered a note there: that chat's.
    let n = s
        .create_thread_as("Nightly", "claude", None, "automation", None)
        .unwrap();
    let chat = s.memory_tags_for_thread(n).unwrap();
    s.remember_tagged(
        "workspace",
        "nightly-host",
        "the nightly deploy host is behind the vpn",
        "t9-claude-1",
        &chat,
    )
    .unwrap();
    // A note from before workspaces, as the schema 24 step leaves one: no project, chat or thread, and not global.
    s.remember("team", "deploy", "deploy with make release", "t3-claude-1")
        .unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute("UPDATE memory SET is_global=0 WHERE key='deploy'", [])
        .unwrap();
    let note = |k: &str| {
        let m = s
            .recall("", 50)
            .unwrap()
            .into_iter()
            .find(|m| m.key == k)
            .unwrap();
        (m.origin, m.chat, m.thread, m.body)
    };
    assert_eq!(note("deploy").0, NoteOrigin::BeforeWorkspaces);
    // Saved again with no tags, as the Rules page's edit did, and as a structured note.
    s.remember_tagged(
        "workspace",
        "nightly-host",
        "the nightly deploy host moved",
        "you",
        &MemoryTags::default(),
    )
    .unwrap();
    s.remember_tagged(
        "team",
        "deploy",
        "deploy with make ship",
        "you",
        &MemoryTags::default(),
    )
    .unwrap();
    assert_eq!(
        note("nightly-host"),
        (
            NoteOrigin::Chat,
            Some(n),
            Some(n),
            "the nightly deploy host moved".to_string()
        )
    );
    assert_eq!(
        note("deploy"),
        (
            NoteOrigin::BeforeWorkspaces,
            None,
            None,
            "deploy with make ship".to_string()
        )
    );
    s.remember_note(&NewNote {
        scope: "workspace",
        key: "nightly-host",
        body: "the nightly deploy host moved",
        source_agent: "you",
        kind: Some(NoteKind::Fact),
        tags: MemoryTags::default(),
    })
    .unwrap();
    assert_eq!(note("nightly-host").0, NoteOrigin::Chat);
    // So neither reaches a turn in a workspace, or a run with no folder of another chat...
    for p in [Some(A), Some(B), None] {
        let (keys, block) = flat_turn(&s, PROMPT, p);
        assert!(keys.is_empty(), "{p:?}: {keys:?} {block}");
    }
    // ...and the chat's own turn still gets its note.
    let own: Vec<String> = s
        .recall_turn_for(PROMPT, 24_000, &chat)
        .unwrap()
        .items()
        .into_iter()
        .map(|m| m.key)
        .collect();
    assert_eq!(own, ["nightly-host"]);
    // Positive control: a new key saved with no tags is the person's global note.
    s.remember_tagged(
        "workspace",
        "tone",
        "short answers",
        "you",
        &MemoryTags::default(),
    )
    .unwrap();
    assert_eq!(note("tone").0, NoteOrigin::Global);
    // Making a note global is explicit, and it works for both: every turn gets them.
    s.remember(
        "workspace",
        "nightly-host",
        "the nightly deploy host moved",
        "you",
    )
    .unwrap();
    s.remember("team", "deploy", "deploy with make ship", "t3-claude-1")
        .unwrap();
    assert_eq!(note("nightly-host").0, NoteOrigin::Global);
    assert_eq!(note("deploy").0, NoteOrigin::Global);
    for p in [Some(A), Some(B), None] {
        assert_eq!(
            flat_turn(&s, PROMPT, p).0,
            ["deploy", "nightly-host", "tone"],
            "{p:?}"
        );
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// The same scope cases over every store that implements the reading contract
// ---------------------------------------------------------------------------------------------------------------

/// Where a note lives: the person's (every turn), a workspace's project or chat (`'a'` Acme, `'b'` Globex), or saved
/// before scoping existed (the chat store only; the layered store never had such entries).
#[derive(Clone, Copy)]
enum Spot {
    Everyone,
    Project(char),
    Chat(char),
    Before,
}

/// (key, where, pinned). Globex's deploy note is pinned, so a leak of it could not hide behind a ranking.
const SCOPE_CASES: &[(&str, Spot, bool)] = &[
    ("tone", Spot::Everyone, false),
    ("acme-deploy", Spot::Project('a'), false),
    ("acme-host", Spot::Chat('a'), false),
    ("globex-deploy", Spot::Project('b'), true),
    ("globex-host", Spot::Chat('b'), false),
    ("before-scoping", Spot::Before, false),
];

/// (seat, where it sits: `'a'`, `'b'` or `'-'` for no project, the notes it is given). The bot sits in Acme and was
/// granted nothing.
const SCOPE_SEATS: &[(&str, char, &[&str])] = &[
    ("acme turn", 'a', &["acme-deploy", "acme-host", "tone"]),
    (
        "globex turn",
        'b',
        &["globex-deploy", "globex-host", "tone"],
    ),
    ("turn with no project", '-', &["tone"]),
    ("bot in acme", 'a', &[]),
];

const ENGINES: [&str; 2] = ["chat turn", "layered"];

struct ScopeWorld {
    s: Store,
    /// (workspace id, project folder, chat id) of Acme and Globex.
    places: [(String, &'static str, i64); 2],
    /// The id of each note written, by key; a spot the store has no form for writes nothing.
    ids: Vec<(&'static str, i64)>,
}

fn scope_world(engine: &str) -> ScopeWorld {
    let path = tmp(&format!("reader-{}", &engine[..4])).join("s.db");
    let s = Store::open(&path).unwrap();
    let wa = s.create_workspace("Acme", "max").unwrap().id;
    let wb = s.create_workspace("Globex", "max").unwrap().id;
    s.workspace_link(&wa, "max", LinkKind::Project, A).unwrap();
    s.workspace_link(&wb, "max", LinkKind::Project, B).unwrap();
    let ta = s
        .create_thread_as("Acme chat", "claude", None, "chat", Some(A))
        .unwrap();
    let tb = s
        .create_thread_as("Globex chat", "claude", None, "chat", Some(B))
        .unwrap();
    let places = [(wa, A, ta), (wb, B, tb)];
    let max = Who::Person("max".into());
    let mut ids = vec![];
    for (key, spot, pin) in SCOPE_CASES {
        let body = format!("{key}: deploy host notes for {key}");
        let at = |w: char| &places[(w == 'b') as usize];
        let id = match engine {
            "chat turn" => {
                let tags = match spot {
                    Spot::Everyone | Spot::Before => MemoryTags::default(),
                    Spot::Project(w) => MemoryTags {
                        project: Some(at(*w).1.into()),
                        ..Default::default()
                    },
                    Spot::Chat(w) => s.memory_tags_for_thread(at(*w).2).unwrap(),
                };
                s.remember_tagged("workspace", key, &body, "you", &tags)
                    .unwrap();
                let id = s
                    .recall("", 1000)
                    .unwrap()
                    .into_iter()
                    .find(|m| m.key == *key)
                    .unwrap()
                    .id;
                if matches!(spot, Spot::Before) {
                    // As the schema 24 step leaves a note from before workspaces: no project, chat or thread, not global.
                    rusqlite::Connection::open(&path)
                        .unwrap()
                        .execute("UPDATE memory SET is_global=0 WHERE id=?1", [id])
                        .unwrap();
                }
                if *pin {
                    assert!(s.pin_note(id, true).unwrap());
                }
                Some(id)
            }
            _ => {
                let (place, layer) = match spot {
                    Spot::Everyone => (Place::default(), Layer::Person),
                    Spot::Project(w) => (
                        Place {
                            workspace: Some(at(*w).0.clone()),
                            project: Some(at(*w).1.into()),
                            chat: None,
                            team: None,
                        },
                        Layer::Project,
                    ),
                    Spot::Chat(w) => (Place::chat(&at(*w).0, at(*w).2), Layer::Chat),
                    Spot::Before => continue,
                };
                let opts = MemOpts {
                    pinned: *pin,
                    ..Default::default()
                };
                Some(
                    s.mem_remember(&max, &place, layer, &body, &opts)
                        .unwrap()
                        .id,
                )
            }
        };
        ids.extend(id.map(|i| (*key, i)));
    }
    ScopeWorld { s, places, ids }
}

#[test]
fn every_store_gives_a_seat_its_own_notes_and_none_of_another_workspace_s() {
    let (mut runs, mut leaks, mut refused) = (0, 0, 0);
    for engine in ENGINES {
        let w = scope_world(engine);
        let reader: Box<dyn MemoryReader + '_> = match engine {
            "chat turn" => Box::new(ChatRecall(&w.s)),
            _ => Box::new(LayeredRecall(&w.s)),
        };
        assert_eq!(reader.name(), engine);
        let bot = Who::Bot("helper".into());
        w.s.mem_set_home(&bot, Some(&w.places[0].0)).unwrap();
        for (seat_name, at, given) in SCOPE_SEATS {
            let who = if seat_name.starts_with("bot") {
                bot.clone()
            } else {
                Who::Person("max".into())
            };
            let place = match at {
                '-' => Place::default(),
                w2 => {
                    let p = &w.places[(*w2 == 'b') as usize];
                    Place {
                        workspace: Some(p.0.clone()),
                        project: Some(p.1.into()),
                        chat: Some(p.2),
                        team: None,
                    }
                }
            };
            let seat = Seat { who, place };
            for prompt in [PROMPT, "", "deploy host notes"] {
                runs += 1;
                let r = match reader.read(&seat, prompt, 4096) {
                    Ok(r) => r,
                    // A store that does not serve this seat refuses it: nothing given, nothing to leak.
                    Err(_) => {
                        refused += 1;
                        assert!(given.is_empty(), "{engine}: {seat_name} was refused");
                        continue;
                    }
                };
                let key_of = |id: i64| w.ids.iter().find(|(_, i)| *i == id).map(|(k, _)| *k);
                let mut got: Vec<&str> = r.picks.iter().filter_map(|p| key_of(p.id)).collect();
                got.sort();
                // Skips count too: a note of another seat must not even be weighed.
                leaks += r
                    .picks
                    .iter()
                    .map(|p| p.id)
                    .chain(r.skips.iter().map(|s| s.id))
                    .filter(|id| key_of(*id).is_some_and(|k| !given.contains(&k)))
                    .count();
                assert_eq!(got, *given, "{engine}: {seat_name} asking {prompt:?}");
            }
        }
    }
    println!(
        "scope over {} stores: {runs} reads, {refused} refused, leaks {leaks}",
        ENGINES.len()
    );
    assert_eq!(leaks, 0, "a note of another seat was given or weighed");
}
