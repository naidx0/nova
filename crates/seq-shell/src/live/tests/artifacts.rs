//! Artifacts and shown pages, proof rows and usage records.
use super::*;

#[tokio::test]
async fn inline_references_only_show_files_and_published_versions_from_the_run() {
    let dir = scratch("inline-files");
    let app = live_app(&dir, vec![]);
    let work = dir.join("branch");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(dir.join("outside.md"), "private").unwrap();
    std::fs::write(work.join("notes.md"), "draft").unwrap();
    std::fs::write(work.join("fake.png"), "text").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("outside.md"), work.join("link.md")).unwrap();
    let (thread, latest) = {
        let s = app.live.store.lock().unwrap();
        let thread = s.create_thread("Draft", "claude", None).unwrap();
        let other = s.create_thread("Other", "claude", None).unwrap();
        s.set_thread_project(thread, dir.to_str()).unwrap();
        s.set_thread_worktree(
            thread,
            Some((work.to_str().unwrap(), dir.to_str().unwrap())),
        )
        .unwrap();
        s.add_artifact(other, "private", "Other", "", "code", "csv", "a")
            .unwrap();
        s.add_artifact(
            thread, "disk", "File", "notes.md", "markdown", "markdown", "text",
        )
        .unwrap();
        s.add_artifact(thread, "result", "Old", "", "code", "csv", "a")
            .unwrap();
        let latest = s
            .add_artifact(thread, "result", "New", "", "code", "csv", "b")
            .unwrap();
        (thread, latest)
    };
    let caller = Caller {
        run_id: "inline".into(),
        depth: 0,
    };
    app.live
        .runs
        .lock()
        .unwrap()
        .insert(caller.run_id.clone(), thread);
    app.live.hub.set_run_mode(&caller.run_id, Mode::Auto);
    let (tx, mut rx) = mpsc::channel(16);
    app.live.hub.attach(&caller.run_id, tx);
    let h = AppHarness(app.live.clone());
    for path in [
        "outside.md",
        "../outside.md",
        "link.md",
        "fake.png",
        "missing.md",
    ] {
        assert!(
            h.show(&caller, "file", &json!({"path":path}))
                .await
                .is_err(),
            "{path}"
        );
    }
    for id in ["private", "disk", "missing"] {
        assert!(
            h.show(&caller, "artifact", &json!({"id":id}))
                .await
                .is_err(),
            "{id}"
        );
    }
    assert!(rx.try_recv().is_err());
    let file = json!({"path":"notes.md","title":"Notes"});
    h.show(&caller, "file", &file).await.unwrap();
    assert!(
        matches!(rx.try_recv(), Ok(AgentEvent::Widget{kind,data}) if kind=="file" && data==file)
    );
    h.show(&caller, "artifact", &json!({"id":"result"}))
        .await
        .unwrap();
    assert!(
        matches!(rx.try_recv(), Ok(AgentEvent::Widget{kind,data}) if kind=="artifact"
        && data==json!({"id":"result","artifact_id":latest.id,"title":"New","language":"csv"}))
    );
}

#[test]
fn artifact_events_keep_their_stored_identity_when_delivery_is_delayed() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let first = store
        .lock()
        .unwrap()
        .add_artifact(thread, "page", "Page", "", "html", "html", "one")
        .unwrap();
    let second = store
        .lock()
        .unwrap()
        .add_artifact(thread, "page", "Page", "", "html", "html", "two")
        .unwrap();
    let emitted = Mutex::new(Vec::new());
    let mut agent = "claude".to_string();
    let mut account = String::new();
    let mut session = String::new();
    let mut model = String::new();
    let mut viewer = true;
    for row in [&first, &second, &second] {
        let ev = AgentEvent::Artifact {
            artifact_id: Some(row.id),
            version: Some(row.version),
            key: row.key.clone(),
            title: row.title.clone(),
            path: row.path.clone(),
            kind: row.kind.clone(),
            language: row.language.clone(),
            content: row.content.clone(),
        };
        process_live_event(
            ev,
            None,
            seq_usage::RunClass::ChatTurn,
            &store,
            &None,
            thread,
            &mut agent,
            &mut account,
            &|_| String::new(),
            "d0",
            &mut session,
            &mut model,
            &crate::peers::sanitize::Hide::default(),
            None,
            &mut viewer,
            &|ev| {
                emitted.lock().unwrap().push(ev);
                true
            },
        )
        .unwrap();
    }
    assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 2);
    let events = emitted.lock().unwrap();
    assert!(
        matches!(&events[0], AgentEvent::Artifact { artifact_id: Some(id), version: Some(1), .. } if *id == first.id)
    );
    assert!(
        matches!(&events[1], AgentEvent::Artifact { artifact_id: Some(id), version: Some(2), .. } if *id == second.id)
    );
    assert!(
        matches!(&events[2], AgentEvent::Artifact { artifact_id: Some(id), version: Some(2), .. } if *id == second.id)
    );
}

/// A turn that loses its sign-in mid-run gets the same plain line a start failure gets, with the provider's
/// own error kept underneath — not the raw "401" alone. What the thread keeps is the same wording.
#[test]
fn a_mid_turn_auth_error_is_worded_like_a_start_failure() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let emitted = Mutex::new(Vec::new());
    let mut agent = "claude".to_string();
    let mut account = String::new();
    let mut session = String::new();
    let mut model = String::new();
    let mut viewer = true;
    process_live_event(
        AgentEvent::Error {
            message: "API Error: 401 authentication_error: Invalid API key".into(),
        },
        None,
        seq_usage::RunClass::ChatTurn,
        &store,
        &None,
        thread,
        &mut agent,
        &mut account,
        &|_| String::new(),
        "d0",
        &mut session,
        &mut model,
        &crate::peers::sanitize::Hide::default(),
        None,
        &mut viewer,
        &|ev| {
            emitted.lock().unwrap().push(ev);
            true
        },
    )
    .unwrap();
    let want = "Claude is signed out. Connect it in Settings.\nAPI Error: 401 authentication_error: Invalid API key";
    {
        let events = emitted.lock().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AgentEvent::Error { message } if message == want)),
            "{events:?}"
        );
    }
    let kept = store.lock().unwrap().messages(thread, 0, 10).unwrap();
    assert!(
        kept.iter().any(|m| {
            m.body
                .contains("Claude is signed out. Connect it in Settings.")
                && m.body.contains("API Error: 401 authentication_error")
        }),
        "the stored event carries the same wording: {kept:?}"
    );
    // A second auth-shaped error is not wrapped twice.
    let mut viewer = true;
    process_live_event(
        AgentEvent::Error {
            message: want.into(),
        },
        None,
        seq_usage::RunClass::ChatTurn,
        &store,
        &None,
        thread,
        &mut agent,
        &mut account,
        &|_| String::new(),
        "d0",
        &mut session,
        &mut model,
        &crate::peers::sanitize::Hide::default(),
        None,
        &mut viewer,
        &|ev| {
            emitted.lock().unwrap().push(ev);
            true
        },
    )
    .unwrap();
    let events = emitted.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AgentEvent::Error { message } if message == want))
            .count(),
        2,
        "{events:?}"
    );
}

/// `artifact {open: true}`: a page opens the pane's Preview, anything else its Files outputs.
#[test]
fn an_opened_artifact_names_the_surface_its_kind_shows_in() {
    let r = |kind: &str| ArtifactRef {
        id: "tiers".into(),
        version: 2,
        title: "Tiers".into(),
        kind: kind.into(),
    };
    assert_eq!(
        open_payload(7, &r("html")),
        json!({"thread_id": 7, "surface": "preview", "key": "tiers", "version": 2})
    );
    assert_eq!(
        open_payload(7, &r("page"))["surface"],
        "preview",
        "a page opens where a page reads"
    );
    for kind in ["markdown", "text"] {
        assert_eq!(open_payload(7, &r(kind))["surface"], "outputs", "{kind}");
    }
    let args: ArtifactArgs =
        serde_json::from_value(json!({"title": "t", "kind": "html", "content": "x"})).unwrap();
    assert!(
        !args.open,
        "a call that does not ask to open leaves the pane alone"
    );
}

/// W2: `artifact {id: <absolute path>}` shows a page the run wrote on disk in Nova's own Preview: stored under its
/// path (the same key the run's own write of it has), its chip in the chat, the pane told to open on it. A path that
/// is not an html file is refused with what to fix.
#[tokio::test]
async fn an_artifact_path_shows_a_local_page_in_the_preview() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("tree", "claude", None)
        .unwrap();
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let run_id = "artifact-path-test";
    let (tx, mut rx) = mpsc::channel(8);
    hub.attach(run_id, tx);
    let dir = std::env::temp_dir().join(format!("w2-artifact-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    store
        .lock()
        .unwrap()
        .set_thread_project(thread, Some(&dir.to_string_lossy()))
        .unwrap();
    let page = dir.join("tree-sketch.html");
    std::fs::write(&page, "<h1>Tree</h1>").unwrap();
    let path = page.to_string_lossy().into_owned();
    let args: ArtifactArgs =
        serde_json::from_value(json!({"id": path, "kind": "html", "content": ""})).unwrap();
    let r = publish_artifact(&store, &hub, Some(thread), run_id, args)
        .await
        .unwrap();
    assert_eq!(
        (r.id.as_str(), r.kind.as_str(), r.title.as_str()),
        (path.as_str(), "html", "tree-sketch")
    );
    assert_eq!(
        open_payload(thread, &r)["surface"],
        "preview",
        "the pane opens on Preview"
    );
    let ev = rx.recv().await.unwrap();
    assert!(
        matches!(&ev, AgentEvent::Artifact { path: p, content, .. } if *p == path && content == "<h1>Tree</h1>"),
        "{ev:?}"
    );
    let stored = store.lock().unwrap().artifacts(thread).unwrap();
    assert_eq!(
        stored
            .iter()
            .map(|a| (a.path.as_str(), a.kind.as_str()))
            .collect::<Vec<_>>(),
        [(path.as_str(), "html")]
    );
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    let txt = dir.join("notes.txt").to_string_lossy().into_owned();
    let bad: ArtifactArgs =
        serde_json::from_value(json!({"id": txt, "kind": "html", "content": ""})).unwrap();
    let e = publish_artifact(&store, &hub, Some(thread), run_id, bad)
        .await
        .unwrap_err();
    assert!(e.to_string().contains(".html"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// DECISIONS.md: a page outside its folder beside it, never the outside browser. The harness copies the file into
/// the thread's artifact store as a snapshot, so the preview never reads its neighbours. A symlink is followed only
/// far enough to prove the target is itself an html page; a non-page, a missing file and an empty or oversized page
/// are refused before anything is kept.
#[tokio::test]
async fn an_artifact_path_outside_the_folder_is_snapshotted_and_non_pages_are_refused() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("tree", "claude", None)
        .unwrap();
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let run_id = "artifact-outside-test";
    let (tx, _rx) = mpsc::channel(8);
    hub.attach(run_id, tx);
    let root = std::env::temp_dir().join(format!("w2-artifact-outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (folder, outside) = (root.join("project"), root.join("outside"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.html"), "<p>secret</p>").unwrap();
    std::fs::write(outside.join("token"), "secret").unwrap();
    std::fs::write(folder.join("page.html"), "<h1>Page</h1>").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("secret.html"), folder.join("link.html")).unwrap();
        std::os::unix::fs::symlink(outside.join("token"), folder.join("token.html")).unwrap();
    }
    let publish = |path: std::path::PathBuf| {
        let (store, hub) = (store.clone(), &hub);
        async move {
            let args: ArtifactArgs = serde_json::from_value(
                json!({"id": path.to_string_lossy(), "kind": "html", "content": ""}),
            )
            .unwrap();
            publish_artifact(&store, hub, Some(thread), run_id, args).await
        }
    };
    // No project folder is needed: the snapshot lives in the thread's artifact store.
    let first = publish(outside.join("secret.html")).await.unwrap();
    assert_eq!(first.title, "secret");
    store
        .lock()
        .unwrap()
        .set_thread_project(thread, Some(&folder.to_string_lossy()))
        .unwrap();
    std::fs::write(outside.join("secret.html"), "<p>secret v2</p>").unwrap();
    let walked = publish(folder.join("..").join("outside").join("secret.html"))
        .await
        .unwrap();
    assert_eq!(
        walked.version, 2,
        "the same page is snapshotted again as its next version"
    );
    #[cfg(unix)]
    {
        let linked = publish(folder.join("link.html")).await.unwrap();
        assert_eq!(linked.title, "secret");
        let e = publish(folder.join("token.html")).await.unwrap_err();
        assert!(
            e.to_string().contains(".html"),
            "a symlink to a non-page is refused: {e}"
        );
    }
    let missing = publish(outside.join("missing.html")).await.unwrap_err();
    assert!(missing.to_string().contains("cannot read"), "{missing}");
    std::fs::write(
        outside.join("big.html"),
        "x".repeat(sequence_core::artifacts::MAX_BYTES + 1),
    )
    .unwrap();
    let big = publish(outside.join("big.html")).await.unwrap_err();
    assert!(
        big.to_string().contains("at most"),
        "oversized page refused before it is read: {big}"
    );
    let kept = store.lock().unwrap().artifacts(thread).unwrap();
    assert!(
        kept.iter()
            .all(|a| a.content.starts_with("<p>secret") || a.content == "<h1>Page</h1>"),
        "{kept:?}"
    );
    assert!(
        kept.iter().any(|a| a.content == "<p>secret</p>"),
        "the outside page is the stored snapshot"
    );
    assert!(
        kept.iter().any(|a| a.content == "<p>secret v2</p>"),
        "the second snapshot is stored"
    );
    let r = publish(folder.join("page.html")).await.unwrap();
    assert_eq!(r.title, "page");
    let _ = std::fs::remove_dir_all(&root);
}

/// `show {kind: "page"}` keeps the page as a `page` artifact: the same key again is its next version.
#[tokio::test]
async fn a_shown_page_is_kept_as_a_versioned_page() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("lead", "claude", None)
        .unwrap();
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let run_id = "page-run-test";
    let (tx, mut rx) = mpsc::channel(8);
    hub.attach(run_id, tx);
    let show = |text: &str| {
        let data = json!({"title": "Launch report", "key": "launch", "blocks": [{"kind": "text", "data": {"text": text}}]});
        let p = sequence_core::artifacts::page_from_show(&data).unwrap();
        ArtifactArgs {
            id: Some(p.key),
            title: Some(p.title),
            kind: "page".into(),
            content: p.content,
            open: true,
        }
    };
    let r1 = publish_artifact(&store, &hub, Some(thread), run_id, show("v1"))
        .await
        .unwrap();
    let r2 = publish_artifact(&store, &hub, Some(thread), run_id, show("v2"))
        .await
        .unwrap();
    assert_eq!(
        (r1.id.as_str(), r1.version, r2.version, r2.kind.as_str()),
        ("launch", 1, 2, "page")
    );
    assert!(
        matches!(rx.recv().await.unwrap(), AgentEvent::Artifact { kind, .. } if kind == "page")
    );
    let stored = store.lock().unwrap().artifacts(thread).unwrap();
    assert!(
        stored.iter().all(|a| a.kind == "page" && a.key == "launch"),
        "{stored:?}"
    );
}

/// `show {kind: "page"}` opens the pane: each call emits `thread://open` with that page's artifact key.
#[tokio::test]
async fn a_shown_page_opens_the_pane_on_its_artifact_key() {
    let dir = scratch("show-page-open");
    let app = live_app(&dir, vec![]);
    let opened: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = opened.clone();
    app.heard
        .listen_any("thread://open", move |v| seen.lock().unwrap().push(v));
    let thread = app
        .live
        .store
        .lock()
        .unwrap()
        .create_thread("lead", "claude", None)
        .unwrap();
    let run_id = "show-page-open-run";
    app.live.runs.lock().unwrap().insert(run_id.into(), thread);
    app.live.hub.set_run_mode(run_id, Mode::Auto);
    let (tx, _rx) = mpsc::channel(8);
    app.live.hub.attach(run_id, tx);
    let h = AppHarness(app.live.clone());
    let caller = Caller {
        run_id: run_id.into(),
        depth: 0,
    };
    let page = |key: &str, text: &str| json!({"title": key, "key": key, "blocks": [{"kind": "text", "data": {"text": text}}]});
    h.show(&caller, "page", &page("launch", "v1"))
        .await
        .unwrap();
    h.show(&caller, "page", &page("report", "v2"))
        .await
        .unwrap();
    let evs = opened.lock().unwrap().clone();
    assert_eq!(
        evs.len(),
        2,
        "each show(kind=page) emits thread://open: {evs:?}"
    );
    assert_eq!(
        (
            evs[0]["thread_id"].as_i64(),
            evs[0]["surface"].as_str(),
            evs[0]["key"].as_str()
        ),
        (Some(thread), Some("preview"), Some("launch")),
        "{evs:?}"
    );
    assert_eq!(evs[1]["key"].as_str(), Some("report"), "{evs:?}");
    let keys: Vec<_> = app
        .live
        .store
        .lock()
        .unwrap()
        .artifacts(thread)
        .unwrap()
        .into_iter()
        .map(|a| a.key)
        .collect();
    assert!(
        keys.contains(&"launch".into()) && keys.contains(&"report".into()),
        "{keys:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// `room://open_artifact` (v2 spec): what `thread://open` opens is also named by room and artifact, the ids a
/// Stage tab keeps (`rooms::stage_artifact_id`). Both `artifact {open: true}` and `show {kind: "page"}` send it,
/// with `thread://open` still sent for the listeners that read it; a publish that does not open sends neither.
#[tokio::test]
async fn an_opened_artifact_emits_room_open_artifact_with_room_and_artifact_ids() {
    let dir = scratch("room-open-artifact");
    let app = live_app(&dir, vec![]);
    let rooms: Arc<Mutex<Vec<Value>>> = Arc::default();
    let threads: Arc<Mutex<Vec<Value>>> = Arc::default();
    let (seen_r, seen_t) = (rooms.clone(), threads.clone());
    app.heard.listen_any("room://open_artifact", move |v| {
        seen_r.lock().unwrap().push(v)
    });
    app.heard
        .listen_any("thread://open", move |v| seen_t.lock().unwrap().push(v));
    let (thread, room) = {
        let s = app.live.store.lock().unwrap();
        let t = s.create_thread("lead", "claude", None).unwrap();
        (t, s.room_by_thread_id(t).unwrap().unwrap().room_uid)
    };
    let run_id = "room-open-artifact-run";
    app.live.runs.lock().unwrap().insert(run_id.into(), thread);
    app.live.hub.set_run_mode(run_id, Mode::Auto);
    let (tx, _rx) = mpsc::channel(8);
    app.live.hub.attach(run_id, tx);
    let h = AppHarness(app.live.clone());
    let caller = Caller {
        run_id: run_id.into(),
        depth: 0,
    };
    let html = |key: &str, open: bool| ArtifactArgs {
        id: Some(key.into()),
        title: Some(key.into()),
        kind: "html".into(),
        content: "<p>hi</p>".into(),
        open,
    };
    h.artifact(&caller, html("quiet", false)).await.unwrap();
    assert!(rooms.lock().unwrap().is_empty(), "no open, no event");
    h.artifact(&caller, html("mock", true)).await.unwrap();
    let page = json!({"title": "launch", "key": "launch", "blocks": [{"kind": "text", "data": {"text": "v1"}}]});
    h.show(&caller, "page", &page).await.unwrap();
    let evs = rooms.lock().unwrap().clone();
    assert_eq!(evs.len(), 2, "{evs:?}");
    for (ev, key) in evs.iter().zip(["mock", "launch"]) {
        let want = sequence_core::rooms::stage_artifact_id(&room, key);
        assert_eq!(ev["room_id"].as_str(), Some(room.as_str()), "{ev}");
        assert_eq!(ev["artifact_id"].as_str(), Some(want.as_str()), "{ev}");
        assert_eq!(ev["thread_id"].as_i64(), Some(thread), "{ev}");
        assert_eq!(ev["key"].as_str(), Some(key), "{ev}");
        assert_eq!(ev["surface"].as_str(), Some("preview"), "{ev}");
        assert!(ev["version"].as_i64().is_some_and(|v| v >= 1), "{ev}");
    }
    assert_eq!(
        threads.lock().unwrap().len(),
        2,
        "thread://open still goes for its listeners"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_published_artifact_is_stored_once_and_opens_in_the_runs_chat() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let (parent, thread) = {
        let s = store.lock().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let child = s.create_thread("task", "codex", Some(parent)).unwrap();
        (parent, child)
    };
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let run_id = "artifact-run-test";
    let (tx, mut rx) = mpsc::channel(8);
    hub.attach(run_id, tx);
    let page = |content: &str| ArtifactArgs {
        id: None,
        title: Some("Sequence landing page".into()),
        kind: "html".into(),
        content: content.into(),
        open: true,
    };
    let r = publish_artifact(&store, &hub, Some(thread), run_id, page("<h1>v1</h1>"))
        .await
        .unwrap();
    assert_eq!((r.id.as_str(), r.version), ("sequence-landing-page", 1));
    // The chat gets the artifact event: its chip, and the pane opens on it.
    let ev = rx.recv().await.unwrap();
    assert!(
        matches!(&ev, AgentEvent::Artifact { key, content, path, .. } if key == "sequence-landing-page" && content == "<h1>v1</h1>" && path.is_empty()),
        "{ev:?}"
    );
    // The pump records that event too: still one version.
    let (ptx, prx) = mpsc::channel(4);
    ptx.send(ev).await.unwrap();
    drop(ptx);
    pump_events_hiding_for_run(
        run_id.into(),
        seq_usage::RunClass::ChatTurn,
        store.clone(),
        None,
        thread,
        "codex".into(),
        "a".into(),
        |_| "a".into(),
        prx,
        |_| true,
        crate::peers::sanitize::Hide::default(),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 1);
    let proof = store
        .lock()
        .unwrap()
        .run_proof_snapshot(run_id, thread)
        .unwrap();
    assert_eq!(
        proof.artifacts.len(),
        1,
        "direct publish and pump share one attributed row"
    );
    // A report collected only after the pump drains includes the final artifact event.
    let report = sequence_core::runs::report_to_parent(
        &store.lock().unwrap(),
        thread,
        parent,
        "codex",
        "task",
        "finished",
        None,
    )
    .unwrap();
    assert_eq!(report.artifacts.len(), 1);
    assert_eq!(report.artifacts[0].key, "sequence-landing-page");
    // A new version by id; a run the app does not know is refused and stores nothing.
    let mut next = page("<h1>v2</h1>");
    next.id = Some(r.id.clone());
    let r2 = publish_artifact(&store, &hub, Some(thread), run_id, next)
        .await
        .unwrap();
    assert_eq!(r2.version, 2);
    assert!(
        publish_artifact(&store, &hub, None, "ghost", page("<p>x</p>"))
            .await
            .is_err()
    );
    assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 2);
    // Cards: a good one reaches the chat, a bad one or a run with no chat is refused.
    let card = json!({"title": "Launch", "items": [{"label": "Draft", "state": "done"}]});
    let _ = rx.recv().await; // the v2 artifact event
    show_card(&store, &hub, Some(thread), run_id, "checklist", &card)
        .await
        .unwrap();
    assert!(
        matches!(rx.recv().await, Some(AgentEvent::Widget { kind, .. }) if kind == "checklist")
    );
    assert!(show_card(
        &store,
        &hub,
        Some(thread),
        run_id,
        "checklist",
        &json!({"items": 3})
    )
    .await
    .is_err());
    assert!(show_card(&store, &hub, None, "nobody", "checklist", &card)
        .await
        .is_err());
    // Slice 7c: a link to a file opens beside the run's thread, so it is a place only when the card has one.
    let beside = json!({"items": [{"label": "Form", "href": "sequence://file/src/form.tsx"}]});
    assert!(show_card(&store, &hub, None, run_id, "links", &beside)
        .await
        .is_err());
    show_card(&store, &hub, Some(thread), run_id, "links", &beside)
        .await
        .unwrap();
    assert!(matches!(rx.recv().await, Some(AgentEvent::Widget { kind, .. }) if kind == "links"));
    hub.detach(run_id);
    assert!(
        publish_artifact(&store, &hub, Some(thread), run_id, page("<p>late</p>"))
            .await
            .is_err()
    );
    assert_eq!(
        store
            .lock()
            .unwrap()
            .run_proof_snapshot(run_id, thread)
            .unwrap()
            .artifacts
            .len(),
        2
    );
}

#[tokio::test]
async fn an_agent_mentioned_in_a_chat_answers_on_the_same_thread_with_the_other_agents_replies() {
    // "@codex ..." in a chat Claude answered: Codex runs on the same store thread (its own run id), and its prompt
    // carries Claude's reply through the packed history, so the agents share the conversation.
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("Landing page", "claude", None)
        .unwrap();
    store
        .lock()
        .unwrap()
        .add_message(thread, "user", "text", "draft the landing page copy")
        .unwrap();
    let mut claude = seq_providers::open(isolated(SessionSpec::new(
        fake_bin("fake-claude"),
        AccountEnv {
            provider: "claude".into(),
            ..AccountEnv::default()
        },
    )))
    .await
    .unwrap();
    claude.prompt("draft the landing page copy").await.unwrap();
    let (_, evs) = turn(&mut claude).await;
    claude.close().await;
    let (tx, rx) = mpsc::channel(64);
    for e in evs {
        tx.send(e).await.unwrap();
    }
    drop(tx);
    pump_events(
        store.clone(),
        None,
        thread,
        "claude".into(),
        "a".into(),
        |_| "a".into(),
        rx,
        |_| true,
    )
    .await;
    // The mention turn, as run_agent packs it for the agent named.
    let ask = "@codex launch a subagent to build an artifact landing page";
    let prompt = {
        let s = store.lock().unwrap();
        let hist = s.text_messages(thread, 4000).unwrap();
        s.add_message(thread, "user", "text", ask).unwrap();
        sequence_core::context::with_preamble(
            sequence_core::group::role_brief("coding"),
            &sequence_core::context::pack(&[], &hist, ask, 24_000).prompt,
        )
    };
    let runs = sequence_core::runs::RunRegistry::default();
    let (lead_run, codex_run) = (runs.run_id(thread, "claude"), runs.run_id(thread, "codex"));
    assert_ne!(
        lead_run, codex_run,
        "each agent has its own run on the thread"
    );
    let dir = scratch("mention");
    let mut codex = seq_providers::open(isolated(codex_spec(&dir, &codex_run)))
        .await
        .unwrap();
    codex.prompt(&prompt).await.unwrap();
    let (said, _) = turn(&mut codex).await;
    codex.close().await;
    assert!(said.contains("got: <sequence>"), "{said}");
    assert!(said.contains("Your role in this chat is coding"), "{said}");
    assert!(
        said.contains("agent: config_dir= got: draft the landing page copy"),
        "Claude's reply is in Codex's history: {said}"
    );
    assert!(said.contains(ask), "{said}");
}

/// The window hears how much a command printed, once each, and the thread keeps none of it.
#[tokio::test]
async fn a_commands_output_is_counted_once_and_not_stored() {
    use sequence_core::event::StepStatus::{Done, Running};
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "codex", None)
        .unwrap();
    let step = |id: &str, status, bytes| {
        let line = json!({"type":"step","kind":"term","label":"Ran","target":"make","id":id,"status":status});
        let mut ev: AgentEvent = serde_json::from_value(line).unwrap();
        if let AgentEvent::Step { output_bytes, .. } = &mut ev {
            *output_bytes = bytes;
        }
        ev
    };
    let printed = |id: &str, size| AgentEvent::Output {
        id: Some(id.into()),
        size,
    };
    let (tx, rx) = mpsc::channel(64);
    for ev in [
        step("a", Running, None),
        printed("a", 30),
        printed("a", 20),
        step("a", Done, Some(75)),
        // One that says it all at its end, and one that sends its output so far with each update.
        step("b", Done, Some(9)),
        step("c", Running, Some(5)),
        step("c", Running, Some(8)),
        step("c", Done, Some(8)),
    ] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let keep = heard.clone();
    let emit = move |ev| {
        if let AgentEvent::Output { id, size } = ev {
            keep.lock().unwrap().push((id.unwrap(), size));
        }
        true
    };
    let agent = || "codex".to_owned();
    pump_events(
        store.clone(),
        None,
        thread,
        agent(),
        "a".into(),
        |_| "a".into(),
        rx,
        emit,
    )
    .await;
    let want = [
        ("a", 30),
        ("a", 20),
        ("a", 25),
        ("b", 9),
        ("c", 5),
        ("c", 3),
    ];
    let want = want.map(|(id, size)| (id.to_owned(), size));
    assert_eq!(*heard.lock().unwrap(), want);
    let rows = store.lock().unwrap().messages(thread, 0, 50).unwrap();
    assert!(rows.iter().all(|m| m.kind == "step"), "{rows:?}");
}

#[tokio::test]
async fn live_open_passes_seqd_mcp_to_acp_sessions() {
    let seqd = PathBuf::from("C:/sequence/seqd.exe");
    let socket = PathBuf::from("C:/sequence/test.sock");
    let mut spec = SessionSpec::new(
        PathBuf::new(),
        AccountEnv {
            provider: "gemini".into(),
            ..AccountEnv::default()
        },
    );
    configure_harness_mcp(&mut spec, "gemini", &seqd, &socket, "run-abc", 1);
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    spec.program = fake;
    let mut session = seq_providers::open(isolated(spec)).await.unwrap();
    session.prompt("mcp").await.unwrap();
    let mut text = String::new();
    loop {
        match tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
            .await
            .unwrap()
            .unwrap()
        {
            AgentEvent::Text { delta, .. } => text.push_str(&delta),
            AgentEvent::Done { .. } => break,
            _ => {}
        }
    }
    let got: Value = crate::json_from_str(text.rsplit(" mcp=").next().unwrap()).unwrap();
    assert_eq!(
        got,
        json!([{
            "name": "seq",
            "command": "C:/sequence/seqd.exe",
            "args": ["mcp", "--socket", "C:/sequence/test.sock", "--run", "run-abc", "--depth", "1"],
            "env": []
        }])
    );
    session.close().await;
}

/// The pump keeps a proof row for every finished step (docs/TRACE.md): the model the session named, the stream's hash
/// of the whole output, and a copy with the home folder hidden by the peers scrubber and secrets redacted. What the page
/// is sent never carries the output; a running step keeps no row.
#[tokio::test]
async fn the_pump_keeps_a_scrubbed_proof_row_for_each_finished_step() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let out = "running 1 test\ntest result: ok. 1 passed; 0 failed\nC:\\Users\\alex\\code\\x\\a.rs password=hunter2";
    let step = |status, output: Option<&str>| AgentEvent::Step {
        place: None,
        kind: sequence_core::StepKind::Term,
        label: "Ran".into(),
        target: "cargo test".into(),
        status,
        id: Some("toolu_1".into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: output.map(|_| 0),
        output_hash: output.map(|o| sequence_core::proof::sha256_hex(o.as_bytes())),
        duration_ms: output.map(|_| 1200),
        output: output.map(String::from),
        output_bytes: None,
        tool: None,
        result: None,
    };
    let (tx, rx) = mpsc::channel(8);
    tx.send(AgentEvent::Session {
        session_id: "s".into(),
        model: "Opus 5.5".into(),
    })
    .await
    .unwrap();
    tx.send(step(sequence_core::StepStatus::Running, None))
        .await
        .unwrap();
    tx.send(step(sequence_core::StepStatus::Done, Some(out)))
        .await
        .unwrap();
    drop(tx);
    let sent = Arc::new(Mutex::new(vec![]));
    let seen = sent.clone();
    let hide =
        crate::peers::sanitize::Hide::new(None, "", Some(std::path::Path::new("C:\\Users\\alex")));
    pump_events_hiding(
        store.clone(),
        None,
        thread,
        "claude".into(),
        "a".into(),
        |_| "a".into(),
        rx,
        move |ev| {
            seen.lock()
                .unwrap()
                .push(crate::json_to_string(&ev).unwrap());
            true
        },
        hide,
        None,
    )
    .await
    .unwrap();
    let s = store.lock().unwrap();
    let doc = s.proof_for_thread(thread).unwrap();
    assert!(doc.docs.is_empty(), "a command alone writes no document");
    let msgs = s.messages(thread, 0, 10).unwrap();
    let done = msgs.iter().rev().find(|m| m.kind == "step").unwrap();
    let kept = s
        .step_output(thread, done.id)
        .unwrap()
        .expect("the finished step kept its output");
    assert!(
        kept.text.contains("~\\code\\x\\a.rs") && kept.text.contains("password=[redacted]"),
        "{}",
        kept.text
    );
    assert!(!kept.text.contains("alex") && !kept.text.contains("hunter2"));
    assert_eq!(
        kept.output_sha256.as_deref(),
        Some(sequence_core::proof::sha256_hex(out.as_bytes()).as_str())
    );
    assert_eq!(
        s.step_output(thread, done.id - 1).unwrap(),
        None,
        "the running step kept nothing"
    );
    // The page and the history got the step without its output, but with its exit code and hash.
    let page = sent.lock().unwrap().join("\n");
    assert!(
        !page.contains("hunter2")
            && page.contains("\"exit_code\":0")
            && page.contains("output_hash"),
        "{page}"
    );
    assert!(!done.body.contains("hunter2"), "{}", done.body);
}

/// Security review of ux-w17, L3: a file read's hash stays in this machine's proof record; the page, the message
/// history and peers get the step without it (a command keeps its hash: the test above).
#[tokio::test]
async fn a_file_reads_hash_stays_in_the_proof_record() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let hash = sequence_core::proof::sha256_hex(b"DB_PASSWORD=1234");
    let read = AgentEvent::Step {
        place: None,
        kind: sequence_core::StepKind::Read,
        label: "Read".into(),
        target: ".env".into(),
        status: sequence_core::StepStatus::Done,
        id: Some("toolu_r".into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: Some(hash.clone()),
        duration_ms: Some(4),
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    };
    let (tx, rx) = mpsc::channel(8);
    tx.send(read.clone()).await.unwrap();
    drop(tx);
    let sent = Arc::new(Mutex::new(vec![]));
    let seen = sent.clone();
    let hide = crate::peers::sanitize::Hide::new(None, "", None);
    pump_events_hiding(
        store.clone(),
        None,
        thread,
        "claude".into(),
        "a".into(),
        |_| "a".into(),
        rx,
        move |ev| {
            seen.lock()
                .unwrap()
                .push(crate::json_to_string(&ev).unwrap());
            true
        },
        crate::peers::sanitize::Hide::new(None, "", None),
        None,
    )
    .await
    .unwrap();
    let page = sent.lock().unwrap().join("\n");
    assert!(
        !page.contains(&hash),
        "the page got the read's hash: {page}"
    );
    let s = store.lock().unwrap();
    let msgs = s.messages(thread, 0, 10).unwrap();
    let step = msgs.iter().find(|m| m.kind == "step").unwrap();
    assert!(
        !step.body.contains(&hash),
        "the history kept it: {}",
        step.body
    );
    let facts = s.thread_facts(thread).unwrap().unwrap();
    assert!(
        facts
            .proofs
            .values()
            .any(|p| p.output_sha256.as_deref() == Some(hash.as_str())),
        "the proof record keeps it"
    );
    // Peers: the same step through the peers scrubber.
    let shared = crate::json_to_string(&hide.event(read).unwrap()).unwrap();
    assert!(!shared.contains(&hash), "{shared}");
}

#[tokio::test]
async fn fake_claude_usage_is_stored_as_a_run_and_log_duplicates_are_ignored() {
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let account = AccountEnv {
        account_id: "test-account".into(),
        provider: "claude".into(),
        ..AccountEnv::default()
    };
    let mut session = seq_providers::open(isolated(SessionSpec::new(fake, account)))
        .await
        .unwrap();
    session.prompt("usage test").await.unwrap();

    let mut forwarded = Vec::new();
    let usage_event = loop {
        match tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
            .await
            .unwrap()
            .unwrap()
        {
            AgentEvent::Session {
                session_id: id,
                model: name,
            } => forwarded.push(AgentEvent::Session {
                session_id: id,
                model: name,
            }),
            event @ AgentEvent::Usage { .. } => {
                forwarded.push(event.clone());
                break event;
            }
            _ => {}
        }
    };
    session.close().await;

    let db = Arc::new(Mutex::new(
        seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
    ));
    assert!(matches!(usage_event, AgentEvent::Usage { .. }));
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread_id = store
        .lock()
        .unwrap()
        .create_thread("test", "claude", None)
        .unwrap();
    store
        .lock()
        .unwrap()
        .set_thread_project(thread_id, Some("/work/codeforge"))
        .unwrap();
    let (tx, rx) = mpsc::channel(4);
    for event in forwarded {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    pump_events(
        store,
        Some(db.clone()),
        thread_id,
        "claude".into(),
        "test-account".into(),
        |_| "test-account".into(),
        rx,
        |_| true,
    )
    .await;
    let rows = db.lock().unwrap().events(0, Some("test-account")).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source, seq_usage::Source::Run);
    assert_eq!(rows[0].session_id, "claude-s1");
    assert_eq!(rows[0].model, "fake-sonnet");
    assert_eq!(rows[0].input, 10);
    assert_eq!(rows[0].output, 5);
    assert_eq!(rows[0].cache_read, 100);
    assert_eq!(
        rows[0].project, "/work/codeforge",
        "Tokens can group a Nova run by its project"
    );

    let run = seq_usage::RunUsage {
        provider: "claude".into(),
        account_id: "dedupe-account".into(),
        session_id: "same-session".into(),
        project: String::new(),
        model: "fake-sonnet".into(),
        ts: 1_800_000_000_000,
        input: 10,
        output: 5,
        cache_write: 0,
        cache_read: 100,
        reasoning: 0,
        request_id: None,
        task_class: seq_usage::RunClass::Unknown,
    };
    let dedupe_db = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let mut log_row = run.clone().into_event();
    log_row.source = seq_usage::Source::Log;
    assert!(dedupe_db.insert(&log_row).unwrap());
    assert!(!dedupe_db.insert_run(run).unwrap());
    assert_eq!(
        dedupe_db.events(0, Some("dedupe-account")).unwrap().len(),
        1
    );
}

#[test]
fn long_claude_turn_counts_each_message_once_in_either_order() {
    let pending = Mutex::default();
    let model = "claude-sonnet-4-5";
    let mut logs = Vec::new();
    for (id, input, time) in [("one", 10, "10:00"), ("two", 30, "10:20")] {
        let line = json!({
            "type":"assistant", "timestamp": format!("2026-10-21T{time}:00Z"), "sessionId":"s",
            "message":{"id":id, "model":model, "content":[], "usage":{
                "input_tokens":input, "output_tokens":5, "cache_creation_input_tokens":3, "cache_read_input_tokens":100
            }}
        }).to_string();
        // The same assistant message may arrive once per content block.
        for _ in 0..2 {
            seq_providers::claude::map_line(&line, &pending);
        }
        logs.push(seq_usage::sources::claude_line(&line, "a", "p").unwrap());
    }
    let result = r#"{"type":"result","usage":{"input_tokens":40,"output_tokens":10,"cache_creation_input_tokens":6,"cache_read_input_tokens":200}}"#;
    let events = seq_providers::claude::map_line(result, &pending);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("test", "claude", None)
        .unwrap();
    for before in 0..=logs.len() {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        for log in &logs[..before] {
            db.lock().unwrap().insert(log).unwrap();
        }
        for event in &events {
            store_run_usage(
                &store,
                &db,
                None,
                thread,
                "claude",
                "a",
                "s",
                model,
                seq_usage::RunClass::ChatTurn,
                event,
            );
        }
        for log in &logs[before..] {
            db.lock().unwrap().insert(log).unwrap();
        }
        let rows = db.lock().unwrap().events(0, None).unwrap();
        assert_eq!(
            rows.iter().map(|e| e.tokens()).sum::<u64>(),
            256,
            "{before} logs first"
        );
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|e| e.task_class == seq_usage::RunClass::ChatTurn));
        let cost =
            |rows: &[seq_usage::UsageEvent]| rows.iter().map(|e| e.cost_usd.unwrap()).sum::<f64>();
        assert!((cost(&rows) - cost(&logs)).abs() < 1e-9);
    }
}

#[test]
fn delayed_codex_rollout_matches_only_the_same_cumulative_count() {
    use seq_usage::sources::{codex_line, CodexOut, CodexState};
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("test", "codex", None)
        .unwrap();
    let mut state = CodexState {
        session: "s".into(),
        model: "unknown".into(),
        ..Default::default()
    };
    let event = AgentEvent::parse_line(
        r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"s","tokenUsage":{"last":{"inputTokens":40,"cachedInputTokens":20,"outputTokens":8,"reasoningOutputTokens":2},"total":{"totalTokens":96}}}}"#,
    );
    let mut logs = Vec::new();
    for total in [48, 96] {
        let line = json!({"timestamp":"2026-10-21T10:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"input_tokens":40,"cached_input_tokens":20,"output_tokens":8,"reasoning_output_tokens":2},
            "total_token_usage":{"total_tokens":total}
        }}}).to_string();
        let CodexOut::Usage(log) = codex_line(&line, &mut state, "a").remove(0) else {
            panic!()
        };
        logs.push(log);
    }
    for before in 0..=logs.len() {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        for log in &logs[..before] {
            db.lock().unwrap().insert(log).unwrap();
        }
        store_run_usage(
            &store,
            &db,
            None,
            thread,
            "codex",
            "a",
            "s",
            "unknown",
            seq_usage::RunClass::Bot,
            &event,
        );
        for log in &logs[before..] {
            db.lock().unwrap().insert(log).unwrap();
        }
        let rows = db.lock().unwrap().events(0, None).unwrap();
        assert_eq!(rows.iter().map(|e| e.tokens()).sum::<u64>(), 96);
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|e| e.cost_usd.is_none() && e.reasoning == 2));
        assert_eq!(
            rows.iter()
                .filter(|e| e.task_class == seq_usage::RunClass::Bot)
                .count(),
            1
        );
    }
}

#[test]
fn run_usage_times_never_repeat_within_a_millisecond() {
    let got: Vec<i64> = (0..2_000).map(|_| run_usage_ts()).collect();
    assert!(
        got.windows(2).all(|w| w[1] > w[0]),
        "a repeated time drops a usage event as a repeat"
    );
}

/// B2: Codex's reasoning break-out reaches the usage row as part of output, never as extra output.
#[tokio::test]
async fn codex_reasoning_tokens_are_stored_on_the_run_without_counting_twice() {
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-codex")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let account = AccountEnv {
        account_id: "test-account".into(),
        provider: "codex".into(),
        ..AccountEnv::default()
    };
    let mut session = seq_providers::open(isolated(SessionSpec::new(fake, account)))
        .await
        .unwrap();
    session.prompt("count tokens").await.unwrap();
    let mut forwarded = Vec::new();
    while let Some(ev) =
        tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
            .await
            .unwrap()
    {
        let done = matches!(ev, AgentEvent::Done { .. });
        if matches!(ev, AgentEvent::Session { .. } | AgentEvent::Usage { .. }) {
            forwarded.push(ev);
        }
        if done {
            break;
        }
    }
    session.close().await;

    let db = Arc::new(Mutex::new(
        seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
    ));
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread_id = store
        .lock()
        .unwrap()
        .create_thread("test", "codex", None)
        .unwrap();
    let (tx, rx) = mpsc::channel(8);
    for event in forwarded {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    pump_events(
        store,
        Some(db.clone()),
        thread_id,
        "codex".into(),
        "test-account".into(),
        |_| "test-account".into(),
        rx,
        |_| true,
    )
    .await;
    let rows = db.lock().unwrap().events(0, Some("test-account")).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!((rows[0].output, rows[0].reasoning), (450, 300));
    assert_eq!((rows[1].output, rows[1].reasoning), (100, 0));
    assert_eq!(
        rows.iter().map(|r| r.output).sum::<u64>(),
        550,
        "reasoning is inside output, never added again"
    );
}

#[tokio::test]
async fn a_runs_cache_writes_are_stored_and_priced() {
    // Claude's first turn writes most of the prompt to the cache (`cache_creation_input_tokens`). The run row
    // dropped it: cache_write 0, and its cost left out cache writes ($3.75 per million on Sonnet 4.5).
    let db = Arc::new(Mutex::new(
        seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
    ));
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread_id = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    let (tx, rx) = mpsc::channel(4);
    tx.send(AgentEvent::Session {
        session_id: "s-cache-write".into(),
        model: "claude-sonnet-4-5".into(),
    })
    .await
    .unwrap();
    tx.send(AgentEvent::Usage {
        input_tokens: 1_000,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 100_000,
        reasoning_tokens: 0,
        context_tokens: 0,
        context_window: 0,
        calls: Default::default(),
        cost_micro_usd: None,
    })
    .await
    .unwrap();
    drop(tx);
    pump_events(
        store,
        Some(db.clone()),
        thread_id,
        "claude".into(),
        "cache-write-account".into(),
        |_| "cache-write-account".into(),
        rx,
        |_| true,
    )
    .await;
    let rows = db
        .lock()
        .unwrap()
        .events(0, Some("cache-write-account"))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].input, rows[0].cache_write), (1_000, 100_000));
    // 1,000 input at $3 plus 100,000 cache writes at $3.75 per million.
    let cost = rows[0].cost_usd.unwrap();
    assert!((cost - (0.003 + 0.375)).abs() < 1e-9, "{cost}");
}

#[test]
fn reconciliation_partial_claude_fixture_in_both_orders() {
    let pending = Mutex::default();
    let mut logs = std::collections::BTreeMap::new();
    let mut events = Vec::new();
    for line in include_str!("../../../../../tests/fixtures/claude-stream-real.jsonl").lines() {
        events.extend(seq_providers::claude::map_line(line, &pending));
        let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
        v["timestamp"] = json!("2026-10-21T10:00:00Z");
        v["sessionId"] = json!("s");
        if let Some(e) = seq_usage::sources::claude_line(&v.to_string(), "a", "p") {
            logs.insert(e.request_id.clone(), e);
        }
    }
    let logs: Vec<_> = logs.into_values().collect();
    assert_eq!(logs.len(), 3);
    assert_eq!(logs.iter().map(|e| e.output).sum::<u64>(), 24);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("test", "claude", None)
        .unwrap();
    for before in 0..=logs.len() {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        for log in &logs[..before] {
            db.lock().unwrap().insert(log).unwrap();
        }
        for event in &events {
            store_run_usage(
                &store,
                &db,
                None,
                thread,
                "claude",
                "a",
                "s",
                &logs[0].model,
                seq_usage::RunClass::ChatTurn,
                event,
            );
        }
        let db = db.lock().unwrap();
        for log in &logs[before..] {
            db.insert(log).unwrap();
        }
        for log in &logs {
            db.insert(log).unwrap();
        }
        let rows = db.events(0, None).unwrap();
        assert_eq!(
            rows.iter().map(|e| e.tokens()).sum::<u64>(),
            182717,
            "{before} logs first"
        );
        assert_eq!(rows.iter().map(|e| e.output).sum::<u64>(), 506);
        assert_eq!(rows.iter().map(|e| e.reasoning).sum::<u64>(), 154);
        assert!(rows
            .iter()
            .all(|e| e.task_class == seq_usage::RunClass::ChatTurn));
    }
}

#[test]
fn reconciliation_claude_id_without_usage_matches_transcript() {
    use seq_providers::claude::map_line;
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = store
        .lock()
        .unwrap()
        .create_thread("test", "claude", None)
        .unwrap();
    let model = "claude-sonnet-4-5";
    let line = |id, input, output| {
        json!({
            "type":"assistant", "timestamp":"2026-10-21T10:00:00Z", "sessionId":"s",
            "message":{"id":id, "model":model, "usage":{"input_tokens":input,"output_tokens":output}}
        }).to_string()
    };
    let b = line("b", 60, 90);
    let log = seq_usage::sources::claude_line(&b, "a", "p").unwrap();
    for later_usage in [false, true] {
        let pending = Mutex::default();
        map_line(&line("a", 100, 50), &pending);
        map_line(r#"{"type":"assistant","message":{"id":"a"}}"#, &pending);
        map_line(r#"{"type":"assistant","message":{"id":"b"}}"#, &pending);
        map_line(
            r#"{"type":"assistant","parent_tool_use_id":"tool","message":{"id":"child"}}"#,
            &pending,
        );
        if later_usage {
            map_line(&b, &pending);
        }
        let events = map_line(
            r#"{"type":"result","usage":{"input_tokens":160,"output_tokens":140}}"#,
            &pending,
        );
        for log_first in [true, false] {
            let db = Arc::new(Mutex::new(
                seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
            ));
            if log_first {
                db.lock().unwrap().insert(&log).unwrap();
            }
            for event in &events {
                store_run_usage(
                    &store,
                    &db,
                    None,
                    thread,
                    "claude",
                    "a",
                    "s",
                    model,
                    seq_usage::RunClass::ChatTurn,
                    event,
                );
            }
            let db = db.lock().unwrap();
            db.insert(&log).unwrap();
            let rows = db.events(0, None).unwrap();
            assert_eq!(
                rows.iter().map(|e| e.tokens()).sum::<u64>(),
                300,
                "later usage {later_usage}, log first {log_first}"
            );
            assert_eq!(rows.len(), if later_usage || log_first { 2 } else { 1 });
            assert!(rows
                .iter()
                .all(|e| e.task_class == seq_usage::RunClass::ChatTurn));
            assert_eq!(rows.iter().any(|e| e.request_id == "a"), later_usage);
        }
        assert!(events.iter().any(|event| matches!(event,
            AgentEvent::Usage { calls, .. } if !calls.contains_key("child")
                && calls["a"] == [100, 50, 0, 0, 0]
                && calls.contains_key("") != later_usage
        )));
        // Unknown counters must force a partial turn even if known counts alone balance.
        map_line(&line("a", 100, 50), &pending);
        map_line(r#"{"type":"assistant","message":{"id":"b"}}"#, &pending);
        let equal = map_line(
            r#"{"type":"result","usage":{"input_tokens":100,"output_tokens":50}}"#,
            &pending,
        );
        assert!(equal.iter().any(|e| matches!(e, AgentEvent::Usage {calls,..} if calls.contains_key("") && calls.contains_key("b"))));
    }
}

#[tokio::test]
async fn context_signal_stores_the_first_reading_after_compaction() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let tid = store
        .lock()
        .unwrap()
        .create_thread("Test", "codex", None)
        .unwrap();
    let (tx, rx) = mpsc::channel(8);
    for line in [
        r#"{"type":"usage","context_tokens":900,"context_window":1000}"#,
        r#"{"method":"item/started","params":{"item":{"type":"contextCompaction"}}}"#,
        r#"{"method":"item/completed","params":{"item":{"type":"contextCompaction"}}}"#,
        r#"{"type":"usage","context_tokens":120}"#,
        r#"{"type":"usage","context_tokens":180}"#,
    ] {
        tx.send(AgentEvent::parse_line(line)).await.unwrap();
    }
    drop(tx);
    pump_events(
        store.clone(),
        None,
        tid,
        "codex".into(),
        "test".into(),
        |_| "test".into(),
        rx,
        |_| true,
    )
    .await;
    let s = store.lock().unwrap();
    let rows = s.messages(tid, 0, 20).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
        ["compaction", "compaction", "compaction_reading"]
    );
    let body = |i: usize| serde_json::from_str::<serde_json::Value>(&rows[i].body).unwrap();
    assert_eq!(body(1)["before"], 900);
    assert_eq!(body(2)["tokens"], 120);
    assert_eq!(s.thread_context(tid), Some((180, 1000)));
}
