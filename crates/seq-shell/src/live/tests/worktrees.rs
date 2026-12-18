//! Worktrees, pull requests and checkpoints.
use super::*;
use sequence_core::worktree;

fn wt_args(action: &str, thread_id: i64, message: Option<&str>) -> WorktreeArgs {
    WorktreeArgs {
        action: action.into(),
        thread_id,
        message: message.map(String::from),
    }
}

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// What the UI hears about worktrees: `thread://spawned`, `thread://report` and `thread://worktree`.
fn wt_events(app: &TestApp) -> Seen {
    let seen: Seen = Arc::default();
    for name in ["thread://spawned", "thread://report", "thread://worktree"] {
        let seen = seen.clone();
        app.heard.listen_any(name, move |v| {
            seen.lock().unwrap().push((name.to_string(), v));
        });
    }
    seen
}

/// The newest event `name` about thread `tid` (and, for `thread://worktree`, `action`), waiting up to 10 seconds.
async fn wt_event(seen: &Seen, name: &str, tid: i64, action: Option<&str>) -> Value {
    for _ in 0..200 {
        let found = seen.lock().unwrap().iter().rev().find_map(|(n, v)| {
            (n == name && v["thread_id"] == tid && action.is_none_or(|a| v["action"] == a))
                .then(|| v.clone())
        });
        if let Some(v) = found {
            return v;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "no {name} {action:?} for thread {tid}: {:?}",
        seen.lock().unwrap()
    );
}

async fn live_report(seen: &Seen, tid: i64) -> Value {
    wt_event(seen, "thread://report", tid, None).await
}

/// Delegate `task` from the lead and wait for its result.
async fn wt_child(h: &AppHarness, lead: &Caller, task: DelegateArgs) -> TaskResult {
    let id = h.delegate(lead, &task).await.unwrap();
    let r = h.await_task(lead, &id, 60_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Done, "{r:?}");
    r
}

/// One send on `thread`, waited on: what the composer's first message runs.
async fn wt_send(api: &Arc<crate::Api>, thread: i64, project: &str) {
    let (tx, rx) = oneshot::channel();
    crate::start_turn(
        api,
        crate::Turn {
            thread_id: thread,
            prompt: "save notes".into(),
            agent: "codex".into(),
            mode: Mode::Auto,
            model: None,
            effort: None,
            project: Some(project.to_string()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        Arc::new(|_| true),
        Some(Box::new(move |o| {
            let _ = tx.send(o);
        })),
    )
    .await
    .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
        .await
        .expect("the turn ended")
        .unwrap();
}

/// The composer's "New worktree" start (`Api::create_thread` `worktree`): the lead's first turn writes in the
/// folder's own worktree on its own `seq/` branch, the checkout it was made from is untouched, and the pane hears
/// `thread://worktree` "made". "Local" (and no choice) runs the turn with cwd = the folder and records nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_worktree_thread_writes_in_its_worktree_and_local_stays_in_the_folder() {
    let dir = scratch("wt-start");
    let project = wt_project(&dir);
    let folder = project.to_string_lossy().into_owned();
    let TestApp { live, heard, _asks } = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let seen: Seen = Arc::default();
    {
        let seen = seen.clone();
        heard.listen_any("thread://worktree", move |v| {
            seen.lock()
                .unwrap()
                .push(("thread://worktree".to_string(), v));
        });
    }
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: heard,
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();

    // "New worktree": notes.md lands in a fresh worktree on branch seq/<thread>; the project is untouched.
    let wt = api
        .create_thread(
            "notes in a worktree".into(),
            "codex".into(),
            Some("chat".into()),
            Some(folder.clone()),
            Some(true),
        )
        .unwrap();
    wt_send(&api, wt, &folder).await;
    let (work, repo) = api
        .store
        .lock()
        .unwrap()
        .thread_worktree(wt)
        .unwrap()
        .expect("a New worktree thread records its worktree");
    assert_eq!(repo, folder);
    let work = std::fs::canonicalize(PathBuf::from(work)).unwrap();
    let data = std::fs::canonicalize(dir.join("data")).unwrap();
    assert!(
        work.starts_with(&data),
        "{work:?} lives under the data folder"
    );
    assert!(
        work.join("notes.md").exists(),
        "the turn's cwd was {}",
        work.display()
    );
    let branch = format!("{}{}", worktree::BRANCH_PREFIX, live.worktree_key(wt));
    assert_eq!(wt_git(&work, &["branch", "--show-current"]), branch);
    assert!(
        !project.join("notes.md").exists(),
        "the checkout the worktree was made from is untouched"
    );
    assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
    assert_eq!(wt_git(&project, &["branch", "--show-current"]), "main");
    let made = wt_event(&seen, "thread://worktree", wt, Some("made")).await;
    assert_eq!(made["branch"], json!(branch));

    // "Local" (no choice, the default): the same send writes in the folder itself and records no worktree.
    let local = api
        .create_thread(
            "notes in the folder".into(),
            "codex".into(),
            Some("chat".into()),
            Some(folder.clone()),
            None,
        )
        .unwrap();
    wt_send(&api, local, &folder).await;
    assert!(
        project.join("notes.md").exists(),
        "a Local turn runs with cwd = the folder"
    );
    assert_eq!(wt_git(&project, &["branch", "--show-current"]), "main");
    assert!(
        api.store
            .lock()
            .unwrap()
            .thread_worktree(local)
            .unwrap()
            .is_none(),
        "a Local thread records no worktree"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A profile that never saved a mode runs on Full access: Ship commits and pushes with no card, and the branch
/// reaches the remote. `ship_pushes_nothing_until_the_approval_card_allows_it` is the control: Auto asks first.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ship_on_a_profile_that_never_chose_pushes_with_no_card() {
    let dir = scratch("wt-ship-full");
    let project = wt_project(&dir);
    let bare = dir.join("origin.git");
    std::fs::create_dir_all(&bare).unwrap();
    wt_git(&bare, &["init", "-q", "--bare"]);
    wt_git(
        &project,
        &["remote", "add", "origin", &bare.to_string_lossy()],
    );
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    assert!(
        !live.data.join("agent-settings.json").exists(),
        "control: no mode saved"
    );
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
        .unwrap();
    let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
    live.store
        .lock()
        .unwrap()
        .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
        .unwrap();
    std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();
    // A fake gh that opens the pull request; never a real one.
    let bin = dir.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    std::fs::write(
        &gh,
        "#!/bin/sh\n[ \"$1 $2\" = 'pr create' ] && echo https://example.test/o/r/pull/9\nexit 0\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let rest = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&rest))).unwrap();
    let shipped = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        live.worktree_ship(tid, Some("Ship the notes".into()), path),
    )
    .await
    .expect("Ship waited on a card nobody was asked to answer")
    .unwrap();
    assert!(live.hub.pending_requests().is_empty(), "no card");
    let sha = shipped["sha"].as_str().expect("committed").to_string();
    assert_eq!(
        wt_git(&bare, &["rev-parse", &format!("refs/heads/seq/{tid}")]),
        sha,
        "the branch reached the remote"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `thread_pr_status` reads the pull request back: the stored URL goes to `gh pr view`, its answer lands in
/// `threads.pr_state`, and a state that changed since the last read is emitted once — a second read of the same
/// state emits nothing again.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_pr_status_reads_gh_and_lands_the_state() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("pr-status");
    let project = wt_project(&dir);
    let bin = dir.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    std::fs::write(
        &gh,
        format!("#!/bin/sh\n[ \"$1\" = auth ] && exit 0\n[ \"$1 $2\" = 'pr view' ] && printf '%s' '{json}'\nexit 0\n"),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rest = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&rest)))
            .unwrap();
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
        .unwrap();
    live.store
        .lock()
        .unwrap()
        .set_session_pr(tid, "https://example.test/o/r/pull/9")
        .unwrap();

    let v = live.thread_pr_status(tid, path.clone()).await;
    assert_eq!(v["state"], "merged", "{v}");
    assert_eq!(v["number"], 9);
    assert_eq!(v["head"], "seq/4");
    assert_eq!(v["base"], "main");
    assert_eq!(v["checks"], json!([0, 0, 0]));
    {
        let s = live.store.lock().unwrap();
        assert_eq!(s.session_pr_state(tid).unwrap().as_deref(), Some("merged"));
    }
    // A thread with no repo answers `none` and asks nothing of gh.
    let bare = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("No repo", "codex", None, "chat", None)
        .unwrap();
    let v = live.thread_pr_status(bare, path).await;
    assert_eq!(v["state"], "none", "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `gh` on PATH that answers `pr view` with `json`: `bin` holds it, `log` (when given) records its argv.
#[cfg(unix)]
fn fake_gh_view(
    dir: &std::path::Path,
    json: &str,
    log: Option<&std::path::Path>,
) -> (PathBuf, std::ffi::OsString) {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    let mark = log
        .map(|l| format!("echo \"$*\" >> '{}'\n", l.display()))
        .unwrap_or_default();
    std::fs::write(
        &gh,
        format!(
            "#!/bin/sh\n{mark}[ \"$1\" = auth ] && exit 0\n[ \"$1 $2\" = 'pr view' ] && printf '%s' '{json}'\nexit 0\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rest = std::env::var_os("PATH").unwrap_or_default();
    (
        bin.clone(),
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&rest))).unwrap(),
    )
}

/// Contract change (T3 auto settles on merged PRs; here a merged PR does not settle its thread yet, and
/// people choose it; the read that first saw a request merged settled its thread):
/// a request `gh` reports merged leaves its thread unsettled, pinned or not, on every read. Control: the read does
/// see it merged.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_merged_request_does_not_settle_its_thread() {
    let dir = scratch("pr-fold");
    let project = wt_project(&dir);
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    let (_bin, path) = fake_gh_view(&dir, json, None);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let (shipped, pinned) = {
        let s = live.store.lock().unwrap();
        let a = s
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        let b = s
            .create_thread_as("Keep me", "codex", None, "chat", Some(&folder))
            .unwrap();
        for t in [a, b] {
            s.set_session_pr(t, "https://example.test/o/r/pull/9")
                .unwrap();
        }
        s.set_thread_pinned(b, true).unwrap();
        (a, b)
    };
    let settled = |t: i64| {
        live.store
            .lock()
            .unwrap()
            .thread_marks()
            .unwrap()
            .get(&t)
            .is_some_and(|m| m.settled_at.is_some())
    };
    assert!(!settled(shipped), "open before gh answers");
    assert_eq!(
        live.thread_pr_status(shipped, path.clone()).await["state"],
        "merged",
        "control: gh reports it merged"
    );
    assert!(
        !settled(shipped),
        "merged: the person settles it, not the read"
    );
    assert_eq!(
        live.thread_pr_status(pinned, path.clone()).await["state"],
        "merged"
    );
    assert!(!settled(pinned), "nor a pinned one");
    live.thread_pr_status(shipped, path).await;
    assert!(!settled(shipped), "nor a second read of the same answer");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A request `gh` reports as landed settles its thread once: `done` and one `thread://done` naming the way
/// it landed; a second read of the same answer emits nothing more, and a thread a run still works on is left
/// alone (its `done` waits for the run).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pr_status_landed_settles_the_thread_once() {
    let dir = scratch("pr-settle");
    let project = wt_project(&dir);
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    let (_bin, path) = fake_gh_view(&dir, json, None);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
        .unwrap();
    live.store
        .lock()
        .unwrap()
        .set_session_pr(tid, "https://example.test/o/r/pull/9")
        .unwrap();
    let heard: Arc<Mutex<Vec<Value>>> = Default::default();
    let h = heard.clone();
    app.heard
        .listen_any("thread://done", move |v| h.lock().unwrap().push(v));

    let v = live.thread_pr_status(tid, path.clone()).await;
    assert_eq!(v["state"], "merged", "{v}");
    {
        let s = live.store.lock().unwrap();
        assert_eq!(s.thread(tid).unwrap().unwrap().status, "done");
    }
    assert_eq!(
        heard.lock().unwrap().as_slice(),
        &[json!({ "thread_id": tid, "pr_state": "merged" })],
        "one thread://done naming the landing"
    );

    // The same read again settles nothing a second time.
    live.thread_pr_status(tid, path.clone()).await;
    assert_eq!(heard.lock().unwrap().len(), 1, "done is emitted once");

    // A thread a run still works on keeps working, whatever gh says.
    let busy = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Busy", "codex", None, "chat", Some(&folder))
        .unwrap();
    {
        let s = live.store.lock().unwrap();
        s.set_session_pr(busy, "https://example.test/o/r/pull/9")
            .unwrap();
        s.set_status(busy, "running").unwrap();
    }
    live.thread_pr_status(busy, path).await;
    {
        let s = live.store.lock().unwrap();
        assert_eq!(
            s.thread(busy).unwrap().unwrap().status,
            "running",
            "a live run is not settled"
        );
    }
    assert_eq!(heard.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An app-started turn (the PR watch's or the team checks' fix turn, a lead's wake) runs when nobody may be at the
/// computer, so it is seated held: its every call runs (full auto) and computer use is refused, never run on a screen
/// nobody watches.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pr_watch_fix_turn_is_refused_computer_use_and_runs_everything_else() {
    let dir = scratch("fix-turn-held");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let asks = dir.join("asks.json");
    let calls = json!([
        ["mcp__seq__computer", { "action": "click", "target": { "exe": "notepad.exe" } }],
        ["Bash", { "command": "cargo test" }],
    ]);
    std::fs::write(&asks, calls.to_string()).unwrap();
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_ASKS_FILE", asks.to_string_lossy().into_owned())],
    );
    let TestApp {
        live,
        _asks: mut questions,
        ..
    } = live_app(&dir, vec![("claude", claude)]);
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Ship me",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap();
    assert_eq!(
        live.send_fix_turn(tid, "fix the checks".into(), crate::pr_watch::WHO),
        "started"
    );
    let said = || -> String {
        let s = live.store.lock().unwrap();
        s.messages(tid, 0, 200)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect::<Vec<_>>()
            .join("\n")
    };
    for _ in 0..1200 {
        if said().contains("call 1 Bash") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let said = said();
    assert!(said.contains("call 0 mcp__seq__computer: deny"), "{said}");
    assert!(said.contains("call 1 Bash: allow"), "{said}");
    assert!(questions.try_recv().is_err(), "nobody was asked");
    let _ = std::fs::remove_dir_all(dir);
}

/// A watched request is told in its chat once per verdict: a failed check sends a fix turn (queued behind a working
/// thread), the same read again tells nothing, green is told without a turn, the fix turns stop at three, and
/// merged ends the watch. An unwatched thread hears nothing; a thread with no request cannot be watched.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watched_pr_is_told_once_per_verdict_and_fixed_at_most_three_times() {
    let dir = scratch("pr-watch");
    let project = wt_project(&dir);
    let view = |state: &str, mergeable: &str, test: &str| {
        format!(
            r#"{{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"{state}","isDraft":false,"mergeable":"{mergeable}","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"","body":"","statusCheckRollup":[{{"name":"lint","status":"COMPLETED","conclusion":"SUCCESS"}},{{"name":"test","status":"COMPLETED","conclusion":"{test}"}}]}}"#
        )
    };
    let (_bin, path) = fake_gh_view(&dir, &view("OPEN", "MERGEABLE", "FAILURE"), None);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let (tid, quiet, bare) = {
        let s = live.store.lock().unwrap();
        let tid = s
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        let quiet = s
            .create_thread_as("Not watched", "codex", None, "chat", Some(&folder))
            .unwrap();
        let bare = s
            .create_thread_as("No PR", "codex", None, "chat", None)
            .unwrap();
        for t in [tid, quiet] {
            s.set_session_pr(t, "https://example.test/o/r/pull/9")
                .unwrap();
            s.set_status(t, "running").unwrap();
        }
        (tid, quiet, bare)
    };
    let heard: Arc<Mutex<Vec<Value>>> = Default::default();
    let h = heard.clone();
    app.heard
        .listen_any("thread://pr_watch", move |v| h.lock().unwrap().push(v));
    let notes = |t: i64| -> Vec<String> {
        let s = live.store.lock().unwrap();
        s.messages(t, 0, 100)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "system")
            .map(|m| m.body)
            .collect()
    };
    let queued = |t: i64| live.store.lock().unwrap().queue_list(t).unwrap();

    let w = live.pr_watch_set(tid, true, path.clone()).await.unwrap();
    assert_eq!(w, json!({ "watching": true, "verdict": "red", "fixes": 1 }));
    assert_eq!(notes(tid), ["PR #9: checks failed: test."]);
    let q = queued(tid);
    assert_eq!(q.len(), 1, "one fix turn waits behind the running turn");
    assert!(
        q[0].text.contains("gh pr checks 9")
            && q[0].text.contains("seq/4")
            && q[0].text.contains("Do not merge")
    );
    // The same answer again tells nothing and sends nothing.
    live.thread_pr_status(tid, path.clone()).await;
    assert_eq!((notes(tid).len(), queued(tid).len()), (1, 1));
    // Green: told, no turn.
    fake_gh_view(&dir, &view("OPEN", "MERGEABLE", "SUCCESS"), None);
    live.thread_pr_status(tid, path.clone()).await;
    assert_eq!(
        notes(tid)[1],
        "PR #9: all 2 checks passed and it can merge."
    );
    assert_eq!(queued(tid).len(), 1);
    // Red, a conflict, red again: two more fix turns, then only the note.
    for (m, t) in [
        ("MERGEABLE", "FAILURE"),
        ("CONFLICTING", "SUCCESS"),
        ("MERGEABLE", "FAILURE"),
    ] {
        fake_gh_view(&dir, &view("OPEN", m, t), None);
        live.thread_pr_status(tid, path.clone()).await;
    }
    assert_eq!(notes(tid)[3], "PR #9 conflicts with main.");
    assert_eq!(notes(tid).len(), 5);
    assert_eq!(queued(tid).len(), 3, "three fix turns per watch, no more");
    assert_eq!(live.pr_watch_state(tid)["fixes"], 3);
    // Merged: told, and the watch ends.
    fake_gh_view(&dir, &view("MERGED", "UNKNOWN", "SUCCESS"), None);
    live.thread_pr_status(tid, path.clone()).await;
    assert_eq!(notes(tid)[5], "PR #9 merged. Stopped watching.");
    assert_eq!(live.pr_watch_state(tid)["watching"], false);
    let told: Vec<Value> = heard
        .lock()
        .unwrap()
        .iter()
        .map(|e| e["verdict"].clone())
        .collect();
    assert_eq!(told, ["red", "green", "red", "conflict", "red", "merged"]);
    // An unwatched thread reading the same answers hears nothing.
    live.thread_pr_status(quiet, path.clone()).await;
    assert!(notes(quiet).is_empty() && queued(quiet).is_empty());
    // No request: refused, and not left watching.
    assert!(live.pr_watch_set(bare, true, path).await.is_err());
    assert_eq!(live.pr_watch_state(bare)["watching"], false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thread's checkpoints are listed newest first and one puts its folder's files back; a thread at work refuses
/// (its agent is writing them), the pane is told the folder changed, and a thread with no folder has none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_threads_files_go_back_to_a_checkpoint_unless_it_is_working() {
    let dir = scratch("checkpoints");
    let project = wt_project(&dir);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let (tid, bare) = {
        let s = live.store.lock().unwrap();
        (
            s.create_thread_as("Edit me", "codex", None, "chat", Some(&folder))
                .unwrap(),
            s.create_thread_as("No folder", "codex", None, "chat", None)
                .unwrap(),
        )
    };
    assert_eq!(live.thread_checkpoints(tid).await.unwrap(), json!([]));
    assert_eq!(live.thread_checkpoints(bare).await.unwrap(), json!([]));
    assert!(live.thread_restore(bare, "1".into()).await.is_err());
    std::fs::write(project.join("kept.txt"), "before the turn").unwrap();
    let cp = sequence_core::checkpoint::take(&project, &tid.to_string(), "Rewrite it")
        .unwrap()
        .expect("the project is a repository");
    std::fs::write(project.join("kept.txt"), "what the turn wrote").unwrap();
    std::fs::write(project.join("made.txt"), "new").unwrap();
    let listed = live.thread_checkpoints(tid).await.unwrap();
    assert_eq!(listed[0]["id"], cp.id.as_str());
    assert_eq!(listed[0]["label"], "Rewrite it");

    let heard: Arc<Mutex<Vec<Value>>> = Default::default();
    let h = heard.clone();
    app.heard
        .listen_any("thread://worktree", move |v| h.lock().unwrap().push(v));
    live.store
        .lock()
        .unwrap()
        .set_status(tid, "running")
        .unwrap();
    let refused = live.thread_restore(tid, cp.id.clone()).await.unwrap_err();
    assert!(refused.contains("Stop the turn first"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(project.join("kept.txt")).unwrap(),
        "what the turn wrote",
        "a refused restore writes nothing"
    );
    assert!(heard.lock().unwrap().is_empty());

    live.store.lock().unwrap().set_status(tid, "done").unwrap();
    let done = live.thread_restore(tid, cp.id.clone()).await.unwrap();
    assert_eq!(done["files"], 2);
    assert_eq!(
        std::fs::read_to_string(project.join("kept.txt")).unwrap(),
        "before the turn"
    );
    assert!(!project.join("made.txt").exists());
    let told = heard.lock().unwrap().clone();
    assert_eq!(told.len(), 1);
    assert_eq!(
        (&told[0]["thread_id"], &told[0]["action"]),
        (&json!(tid), &json!("restore"))
    );
    // The answer names the checkpoint that undoes it, and it does.
    let undo = done["undo"]["id"].as_str().unwrap().to_string();
    live.thread_restore(tid, undo).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(project.join("made.txt")).unwrap(),
        "new"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A turn's checkpoint is taken while its CLI starts, and its prompt waits for it. The checkpoint's last git step
/// (its ref, held by a `reference-transaction` hook) cannot end before the CLI has started: a turn that took the
/// checkpoint before starting the CLI waits out CHECKPOINT_WAIT first, and its prompt can arrive before the ref.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turns_checkpoint_is_taken_while_its_cli_starts_and_before_its_prompt() {
    let dir = scratch("checkpoint-overlap");
    let project = wt_project(&dir);
    let slash = |p: PathBuf| p.to_string_lossy().replace('\\', "/");
    let (launches, prompts, order) = (dir.join("launches"), dir.join("prompts"), dir.join("order"));
    let hooks = dir.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("reference-transaction");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\n[ \"$1\" = committed ] || exit 0\ni=0\n\
                 while [ ! -s '{l}' ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done\n\
                 if [ -e '{p}' ]; then echo late >> '{o}'; else echo checkpoint >> '{o}'; fi\n",
            l = slash(launches.clone()),
            p = slash(prompts.clone()),
            o = slash(order.clone()),
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    wt_git(&project, &["config", "core.hooksPath", &slash(hooks)]);
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[
            ("FAKE_LAUNCHES", launches.to_string_lossy().into_owned()),
            ("FAKE_PROMPT_LOG", prompts.to_string_lossy().into_owned()),
        ],
    );
    let TestApp { live, heard, _asks } = live_app(&dir, vec![("claude", claude)]);
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: heard,
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Notes", "claude", None, "chat", Some(&folder))
        .unwrap();
    let (tx, rx) = oneshot::channel();
    let started = std::time::Instant::now();
    crate::start_turn(
        &api,
        crate::Turn {
            thread_id: tid,
            prompt: "save notes".into(),
            agent: "claude".into(),
            mode: Mode::Auto,
            model: None,
            effort: None,
            project: Some(folder),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        Arc::new(|_| true),
        Some(Box::new(move |o| {
            let _ = tx.send(o);
        })),
    )
    .await
    .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
        .await
        .expect("the turn ended")
        .unwrap();
    assert!(
        started.elapsed() < CHECKPOINT_WAIT,
        "the CLI waited for the checkpoint: {:?}",
        started.elapsed()
    );
    assert_eq!(
        std::fs::read_to_string(&order).unwrap(),
        "checkpoint\n",
        "the ref was written before the prompt reached the CLI"
    );
    let listed = live.thread_checkpoints(tid).await.unwrap();
    assert_eq!(listed[0]["label"], "save notes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thread's new worktree tells the desktop bridge once, with its folder and the thread's project, so the project's
/// setup runs there; a turn on a worktree that is already there tells it nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_worktree_is_told_once_so_the_projects_setup_runs_there() {
    let dir = scratch("worktree-made");
    let project = wt_project(&dir);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let tid = {
        let s = live.store.lock().unwrap();
        let t = s
            .create_thread_as("Edit", "codex", None, "chat", Some(&folder))
            .unwrap();
        s.set_thread_worktree(t, Some(("", &folder))).unwrap();
        t
    };
    let told: Arc<Mutex<Vec<(i64, PathBuf, String)>>> = Arc::default();
    let heard = told.clone();
    assert!(live
        .worktree_made
        .set(Arc::new(move |t, at, project| {
            heard
                .lock()
                .unwrap()
                .push((t, at.to_path_buf(), project.to_owned()))
        }))
        .is_ok());
    let wt = live.work_folder(tid, None).unwrap().expect("a worktree");
    assert_eq!(*told.lock().unwrap(), [(tid, wt.clone(), folder.clone())]);
    // The worktree is there now: the next turn's folder is it, and nothing runs again.
    assert_eq!(live.work_folder(tid, None).unwrap(), Some(wt));
    assert_eq!(told.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// New worktree can start from another branch than the folder's current one, as T3 Code's base-branch pick does: the
/// repository's branches are listed (the current one first, Nova's own `seq/` thread branches left out), and a base
/// set on the thread is what its worktree branches from on the first turn. A base that is not a branch is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_worktree_starts_from_the_base_branch_the_thread_picked() {
    let dir = scratch("worktree-base");
    let project = wt_project(&dir);
    wt_git(&project, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(project.join("only-on-feature.txt"), "f").unwrap();
    wt_git(&project, &["add", "only-on-feature.txt"]);
    wt_git(&project, &["commit", "-q", "-m", "feature work"]);
    wt_git(&project, &["checkout", "-q", "main"]);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let api = crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    };
    let other = api
        .create_thread(
            "Other".into(),
            "codex".into(),
            None,
            Some(folder.clone()),
            Some(true),
        )
        .unwrap();
    live.work_folder(other, None).unwrap();
    assert_eq!(
        api.repo_branches(folder.clone()).unwrap(),
        ["main", "feature"],
        "the current branch first, no seq/ thread branches"
    );

    let tid = api
        .create_thread(
            "Edit".into(),
            "codex".into(),
            None,
            Some(folder.clone()),
            Some(true),
        )
        .unwrap();
    assert!(api
        .thread_set_worktree_base(tid, Some("--upload-pack=x".into()))
        .is_err());
    assert!(api
        .thread_set_worktree_base(tid, Some("nope".into()))
        .is_err());
    api.thread_set_worktree_base(tid, Some("feature".into()))
        .unwrap();
    let wt = live.work_folder(tid, None).unwrap().expect("a worktree");
    assert!(
        wt.join("only-on-feature.txt").exists(),
        "made from feature, not main"
    );
    let plain = live.work_folder(other, None).unwrap().expect("a worktree");
    assert!(
        !plain.join("only-on-feature.txt").exists(),
        "no base: the current branch"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Putting a thread's files back to a checkpoint also ends the session that remembers writing them: its warm CLI
/// closes and its stored resume record goes, so the next turn starts fresh from the chat instead of continuing a
/// session that believes the undone changes are still there (T3 Code restarts the provider session on a revert).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_ends_the_threads_session_so_the_next_turn_starts_fresh() {
    let dir = scratch("restore-session");
    native_resume(&dir, Some(true));
    let project = wt_project(&dir);
    let logs = FakeLogs::new(&dir);
    let codex = fake_with_env(&dir, "fake-codex", &logs.env());
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Edit me", "codex", None, "chat", Some(&folder))
        .unwrap();
    std::fs::write(project.join("kept.txt"), "before the turn").unwrap();
    let cp = sequence_core::checkpoint::take(&project, &tid.to_string(), "Rewrite it")
        .unwrap()
        .expect("the project is a repository");
    let turn = chat_turn(&live, tid, "codex", &codex, "rewrite kept.txt", vec![]).await;
    assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
    std::fs::write(project.join("kept.txt"), "what the turn wrote").unwrap();
    assert_eq!(live.sessions.len(), 1, "the turn's session is warm");
    assert!(
        live.store
            .lock()
            .unwrap()
            .resume_record(tid)
            .unwrap()
            .is_some(),
        "and resumable"
    );

    live.store.lock().unwrap().set_status(tid, "done").unwrap();
    live.thread_restore(tid, cp.id.clone()).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(project.join("kept.txt")).unwrap(),
        "before the turn"
    );
    assert_eq!(
        live.sessions.len(),
        0,
        "no warm session remembers the undone writes"
    );
    assert!(
        live.store
            .lock()
            .unwrap()
            .resume_record(tid)
            .unwrap()
            .is_none(),
        "and none is resumed"
    );
    let next = chat_turn(&live, tid, "codex", &codex, "go on", vec![]).await;
    assert_eq!(next.outcome, fo::Outcome::Finished, "{}", next.text);
    assert!(!next.warm && !next.resumed, "the next turn starts fresh");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The poll re-reads only the requests still in play: `merged` and `closed` stored states are left to rest,
/// a thread with no request asks nothing of `gh`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pr_poll_pass_reads_only_the_open_ones() {
    let dir = scratch("pr-poll");
    let project = wt_project(&dir);
    let log = dir.join("gh.log");
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    let (_bin, path) = fake_gh_view(&dir, json, Some(&log));
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let mk = |title: &str, state: Option<&str>| {
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(title, "codex", None, "chat", Some(&folder))
            .unwrap();
        let s = live.store.lock().unwrap();
        s.set_session_pr(tid, "https://example.test/o/r/pull/9")
            .unwrap();
        s.set_session_pr_state(tid, state).unwrap();
        tid
    };
    let open = mk("Open", Some("open"));
    let _merged = mk("Landed", Some("merged"));
    let _closed = mk("Shut", Some("closed"));
    let _unset = mk("Unread", None);
    let _no_pr = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Plain", "codex", None, "chat", Some(&folder))
        .unwrap();

    live.pr_poll_pass(path).await;
    let ran = std::fs::read_to_string(&log).unwrap_or_default();
    let views = ran.lines().filter(|l| l.starts_with("pr view")).count();
    assert_eq!(
        views, 2,
        "the open and the unread re-read; the rest stay put: {ran}"
    );
    {
        let s = live.store.lock().unwrap();
        assert_eq!(s.session_pr_state(open).unwrap().as_deref(), Some("open"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A re-read of a request already in play must not wake the poll: `thread_pr_status` runs inside the
/// poll's own pass, so a notify on every read spins it. The wake is for a thread that becomes newly
/// eligible — here one whose stored state said `merged` while `gh` says open.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pr_status_wakes_the_poll_only_when_a_thread_newly_opens() {
    let dir = scratch("pr-wake");
    let project = wt_project(&dir);
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    let (_bin, path) = fake_gh_view(&dir, json, None);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let mk = |title: &str, state: Option<&str>| {
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(title, "codex", None, "chat", Some(&folder))
            .unwrap();
        let s = live.store.lock().unwrap();
        s.set_session_pr(tid, "https://example.test/o/r/pull/9")
            .unwrap();
        s.set_session_pr_state(tid, state).unwrap();
        tid
    };
    let open = mk("Open", Some("open"));
    let was_merged = mk("Landed then reopened", Some("merged"));

    // Arm a waiter, spend any stored permit first, read, then see whether the read woke the poll.
    async fn read_and_watched(live: &Arc<Live>, tid: i64, path: std::ffi::OsString) -> bool {
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(10),
            live.pr_wake.notified(),
        )
        .await;
        let notified = live.pr_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        live.thread_pr_status(tid, path).await;
        tokio::time::timeout(std::time::Duration::from_millis(200), &mut notified)
            .await
            .is_ok()
    }

    // Control: the merged-stored thread's read wakes the poll (it is newly eligible).
    assert!(
        read_and_watched(&live, was_merged, path.clone()).await,
        "a thread becoming newly eligible wakes the poll"
    );
    // The already-open thread's identical read must not.
    assert!(
        !read_and_watched(&live, open, path.clone()).await,
        "a re-read of an open request stays quiet"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Work on this" seeds a chat from the request: the new thread sits in the source's project on the source's
/// agent, carries the request's URL and last read state, and opens with a message that names it — number,
/// title, url and branches as `gh` reads them.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_on_pr_seeds_a_thread_from_the_request() {
    let dir = scratch("pr-work");
    let project = wt_project(&dir);
    let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
    let (_bin, path) = fake_gh_view(&dir, json, None);
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let folder = project.to_string_lossy().into_owned();
    let tid = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
        .unwrap();
    live.store
        .lock()
        .unwrap()
        .set_session_pr(tid, "https://example.test/o/r/pull/9")
        .unwrap();

    let v = live.work_on_pr(tid, path).await.unwrap();
    let new = v["thread_id"].as_i64().expect("a new thread id");
    assert_ne!(new, tid);
    {
        let s = live.store.lock().unwrap();
        let t = s.thread(new).unwrap().unwrap();
        assert_eq!(
            (t.title.as_str(), t.agent.as_str(), t.project.as_deref()),
            ("Work on PR #9", "codex", Some(folder.as_str())),
            "the chat sits in the request's project on the source's agent"
        );
        assert_eq!(
            s.session_pr(new).unwrap().as_deref(),
            Some("https://example.test/o/r/pull/9")
        );
        assert_eq!(s.session_pr_state(new).unwrap().as_deref(), Some("open"));
        let msgs = s.messages(new, 0, 10).unwrap();
        let first = msgs.first().map(|m| m.body.clone()).unwrap_or_default();
        for part in [
            "#9",
            "Add the form",
            "example.test/o/r/pull/9",
            "seq/4",
            "main",
        ] {
            assert!(
                first.contains(part),
                "the seed names the request's {part}: {first}"
            );
        }
    }

    // `gh` cannot answer the request a thread still names: the stored URL alone seeds the chat.
    let old = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Stored", "codex", None, "chat", None)
        .unwrap();
    {
        let s = live.store.lock().unwrap();
        s.set_session_pr(old, "https://example.test/o/r/pull/3")
            .unwrap();
        s.set_session_pr_state(old, Some("draft")).unwrap();
    }
    let v = live
        .work_on_pr(old, std::ffi::OsString::from("/nonexistent-bin"))
        .await
        .unwrap();
    let seeded = v["thread_id"].as_i64().unwrap();
    {
        let s = live.store.lock().unwrap();
        assert_eq!(
            s.session_pr(seeded).unwrap().as_deref(),
            Some("https://example.test/o/r/pull/3")
        );
        assert_eq!(
            s.session_pr_state(seeded).unwrap().as_deref(),
            Some("draft")
        );
    }

    // A thread with no request anywhere is an error, not a thread.
    let plain = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("Nothing", "codex", None, "chat", None)
        .unwrap();
    assert!(live
        .work_on_pr(plain, std::ffi::OsString::new())
        .await
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Acceptance (polish 3.1): a delegated writing child runs in its own worktree under the data folder; the main
/// checkout's `git status` stays clean; the lead's await names its branch and diff stat; the diff lists its file;
/// the merge runs the project's gate and fast-forwards main; the worktree is removed after. The lead in a git project
/// is offered the tool; one in a plain folder is not.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_delegated_writing_child_works_in_its_own_worktree_and_the_lead_merges_it() {
    use sequence_core::control::Gate;
    let dir = scratch("wt-delegate");
    let project = wt_project(&dir);
    let plain = dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let seen = wt_events(&app);
    let live = &app.live;
    let folder = project.to_string_lossy().into_owned();
    let (lead, other) = {
        let s = live.store.lock().unwrap();
        let lead = s
            .create_thread_as("lead", "codex", None, "chat", Some(&folder))
            .unwrap();
        let other = s
            .create_thread_as(
                "other",
                "codex",
                None,
                "chat",
                Some(&plain.to_string_lossy()),
            )
            .unwrap();
        (lead, other)
    };
    live.runs.lock().unwrap().insert("wt-lead".into(), lead);
    live.runs.lock().unwrap().insert("wt-plain".into(), other);
    let h = AppHarness(live.clone());
    // A delegating lead is a registered run; one without a policy is refused.
    live.hub.set_run_mode("wt-lead", Mode::Auto);
    let caller = Caller {
        run_id: "wt-lead".into(),
        depth: 0,
    };
    assert!(h.caps(&caller).await.worktree, "a lead in a git project");
    let in_plain = Caller {
        run_id: "wt-plain".into(),
        depth: 0,
    };
    assert!(
        !h.caps(&in_plain).await.worktree,
        "a lead in a plain folder"
    );
    // A blocking merge gate that passes only with the child's file.
    let key = crate::project_key(Some(folder.clone()));
    live.store
        .lock()
        .unwrap()
        .gate_put(
            &key,
            &Gate {
                id: "notes".into(),
                name: "Notes".into(),
                event: "merge".into(),
                branch: "main".into(),
                command: "test -f notes.md".into(),
                timeout_secs: 60,
                blocking: true,
                enabled: true,
                run_on_settle: false,
            },
        )
        .unwrap();

    let done = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
    assert!(done.result.contains("saved notes.md"), "{}", done.result);
    let child = done.thread_id.unwrap();
    assert_eq!(
        done.branch.as_deref(),
        Some(format!("seq/{child}").as_str())
    );
    assert_eq!(
        done.diff.as_deref(),
        Some("1 file changed, +1 -0, 1 uncommitted")
    );
    // It wrote in its own worktree, under the data folder; the main checkout stays clean.
    let (work, from) = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(child)
        .unwrap()
        .expect("the thread records its worktree");
    assert_eq!(from, folder);
    let work = PathBuf::from(work);
    assert!(work.join("notes.md").is_file(), "{}", work.display());
    let data = std::fs::canonicalize(dir.join("data")).unwrap();
    assert!(
        std::fs::canonicalize(&work)
            .unwrap()
            .starts_with(data.join("worktrees")),
        "{}",
        work.display()
    );
    assert!(!project.join("notes.md").exists());
    assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
    // What the UI hears: the branch when the thread is made, the folder when its worktree is made, the line counts
    // when its turn reports; and the thread's row carries it after a restart.
    let spawned = wt_event(&seen, "thread://spawned", child, None).await;
    assert_eq!(
        spawned["worktree"]["branch"],
        format!("seq/{child}"),
        "{spawned}"
    );
    let made = wt_event(&seen, "thread://worktree", child, Some("made")).await;
    assert_eq!(made["branch"], format!("seq/{child}"), "{made}");
    assert_eq!(made["path"], work.to_string_lossy().as_ref(), "{made}");
    let report = live_report(&seen, child).await;
    assert_eq!(
        report["worktree"]["branch"],
        format!("seq/{child}"),
        "{report}"
    );
    assert_eq!(report["worktree"]["added"], 1, "{report}");
    assert_eq!(report["worktree"]["removed"], 0, "{report}");
    assert_eq!(report["worktree"]["path"], work.to_string_lossy().as_ref());
    let row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
    assert_eq!(
        row.worktree.as_ref().map(|w| w.branch.clone()),
        Some(format!("seq/{child}"))
    );

    // The lead reviews the diff, commits, and merges.
    let d = h
        .worktree(&caller, &wt_args("diff", child, None))
        .await
        .unwrap();
    assert!(
        d["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "notes.md" && f["status"] == "added"),
        "{d}"
    );
    assert!(d["patch"].as_str().unwrap().contains("+# Notes"), "{d}");
    let e = h
        .worktree(&caller, &wt_args("merge", child, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("uncommitted"), "{e}");
    let c = h
        .worktree(&caller, &wt_args("commit", child, Some("Add notes")))
        .await
        .unwrap();
    let sha = c["sha"].as_str().unwrap().to_string();
    let committed = wt_event(&seen, "thread://worktree", child, Some("commit")).await;
    assert_eq!(
        (committed["added"].clone(), committed["removed"].clone()),
        (json!(1), json!(0))
    );
    let m = h
        .worktree(&caller, &wt_args("merge", child, None))
        .await
        .unwrap();
    assert_eq!(m["outcome"], "fast_forward", "{m}");
    assert_eq!(m["removed"], true, "{m}");
    assert_eq!(m["gates"][0]["name"], "Notes", "{m}");
    assert_eq!(m["gates"][0]["outcome"], "pass", "{m}");
    assert_eq!(wt_git(&project, &["rev-parse", "main"]), sha);
    assert!(project.join("notes.md").is_file());
    assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
    assert!(!work.exists(), "the merged worktree is removed");
    assert_eq!(wt_git(&project, &["branch", "--list", "seq/*"]), "");
    let merged = wt_event(&seen, "thread://worktree", child, Some("merge")).await;
    assert_eq!(merged["outcome"], "fast_forward", "{merged}");
    assert!(merged.get("path").is_none(), "gone: no folder {merged}");
    let row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
    assert_eq!(
        row.worktree, None,
        "the merged thread's row has no worktree"
    );
    // The gate's run is in the project's gate history.
    let runs = live.store.lock().unwrap().gate_runs(&key, 5).unwrap();
    assert!(
        runs.iter()
            .any(|r| r.source == "worktree" && r.outcome == "pass" && r.gate_name == "Notes"),
        "{runs:?}"
    );
    // Only the lead's own side threads, and never from the depth cap.
    let e = h
        .worktree(&in_plain, &wt_args("diff", child, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("side thread"), "{e}");
    // A delegating lead is a registered run; one without a policy is refused.
    live.hub.set_run_mode("wt-lead", Mode::Auto);
    let deep = Caller {
        run_id: "wt-lead".into(),
        depth: seq_mcp::DEFAULT_MAX_DEPTH,
    };
    assert!(matches!(
        h.worktree(&deep, &wt_args("diff", child, None)).await,
        Err(HarnessError::DepthCap(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

/// A finished writer's worktree and its `seq/<id>` branch are removed when it is clean and
/// its branch is merged. A writer that wrote nothing has nothing to merge: its folder is gone from disk and from
/// `git worktree list` when its thread ends, the lead's report carries no worktree, the UI hears `finish`, and its next
/// turn would get a fresh one. A writer with uncommitted work keeps its worktree, and the report says why (`left`).
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_finished_writer_with_nothing_to_merge_has_its_worktree_removed_and_a_dirty_one_stays() {
    let dir = scratch("wt-finish");
    let project = wt_project(&dir);
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let seen = wt_events(&app);
    let live = &app.live;
    let folder = project.to_string_lossy().into_owned();
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("lead", "codex", None, "chat", Some(&folder))
        .unwrap();
    live.runs.lock().unwrap().insert("wt-lead3".into(), lead);
    let h = AppHarness(live.clone());
    // A delegating lead is a registered run; one without a policy is refused.
    live.hub.set_run_mode("wt-lead3", Mode::Auto);
    let caller = Caller {
        run_id: "wt-lead3".into(),
        depth: 0,
    };
    let idle = wt_child(&h, &caller, DelegateArgs::new("codex", "just say hello")).await;
    let tid = idle.thread_id.unwrap();
    assert_eq!((idle.branch.as_deref(), idle.diff.as_deref()), (None, None));
    let made = wt_event(&seen, "thread://worktree", tid, Some("made")).await;
    let work = PathBuf::from(made["path"].as_str().unwrap());
    let fin = wt_event(&seen, "thread://worktree", tid, Some("finish")).await;
    assert_eq!(fin["branch"], format!("seq/{tid}"), "{fin}");
    assert!(fin.get("path").is_none(), "gone: no folder {fin}");
    assert!(!work.exists(), "{}", work.display());
    assert_eq!(wt_git(&project, &["branch", "--list", "seq/*"]), "");
    let listed = wt_git(&project, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(&format!("seq/{tid}")), "{listed}");
    let report = live_report(&seen, tid).await;
    assert!(report.get("worktree").is_none(), "{report}");
    let row = live.store.lock().unwrap().thread(tid).unwrap().unwrap();
    assert_eq!(row.worktree, None);

    // Uncommitted work is never removed: the folder stays and the report says why.
    let dirty = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
    let d = dirty.thread_id.unwrap();
    let report = live_report(&seen, d).await;
    let left = report["worktree"]["left"].as_str().unwrap_or_default();
    assert!(
        left.contains("notes.md") && left.contains("uncommitted"),
        "{report}"
    );
    let (kept, _) = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(d)
        .unwrap()
        .expect("still recorded");
    assert!(PathBuf::from(kept).join("notes.md").is_file());
    let listed = wt_git(&project, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains(&format!("seq/{d}")), "{listed}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A reader shares its lead's folder (no worktree, nothing to merge). Two writers that change the same lines: the
/// first merges, the second reports the conflict and leaves main clean, and the lead discards it. A merged writer's
/// next turn gets a fresh worktree from the new main.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reader_shares_the_folder_and_a_second_writer_on_the_same_lines_conflicts() {
    let dir = scratch("wt-two");
    let project = wt_project(&dir);
    let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
    let seen = wt_events(&app);
    let live = &app.live;
    let folder = project.to_string_lossy().into_owned();
    let lead = live
        .store
        .lock()
        .unwrap()
        .create_thread_as("lead", "codex", None, "chat", Some(&folder))
        .unwrap();
    live.runs.lock().unwrap().insert("wt-lead2".into(), lead);
    let h = AppHarness(live.clone());
    // A delegating lead is a registered run; one without a policy is refused.
    live.hub.set_run_mode("wt-lead2", Mode::Auto);
    let caller = Caller {
        run_id: "wt-lead2".into(),
        depth: 0,
    };
    let reader = wt_child(
        &h,
        &caller,
        DelegateArgs {
            readonly: true,
            ..DelegateArgs::new("codex", "save notes")
        },
    )
    .await;
    assert_eq!(
        (reader.branch.as_deref(), reader.diff.as_deref()),
        (None, None)
    );
    let rt = reader.thread_id.unwrap();
    assert_eq!(
        live.store.lock().unwrap().thread_worktree(rt).unwrap(),
        None
    );
    let spawned = wt_event(&seen, "thread://spawned", rt, None).await;
    assert!(
        spawned.get("worktree").is_none(),
        "a reader has none: {spawned}"
    );
    let report = live_report(&seen, rt).await;
    assert!(report.get("worktree").is_none(), "{report}");
    assert!(
        project.join("notes.md").is_file(),
        "the reader ran in the lead's folder"
    );
    std::fs::remove_file(project.join("notes.md")).unwrap();

    let a = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
    let b = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
    let (a, b) = (a.thread_id.unwrap(), b.thread_id.unwrap());
    assert_ne!(a, b);
    let b_dir = PathBuf::from(
        live.store
            .lock()
            .unwrap()
            .thread_worktree(b)
            .unwrap()
            .unwrap()
            .0,
    );
    h.worktree(&caller, &wt_args("commit", a, Some("Notes from a")))
        .await
        .unwrap();
    let m = h
        .worktree(&caller, &wt_args("merge", a, None))
        .await
        .unwrap();
    assert_eq!(m["outcome"], "fast_forward", "{m}");
    let main = wt_git(&project, &["rev-parse", "main"]);
    // The same line, differently.
    std::fs::write(b_dir.join("notes.md"), "# Other notes\n").unwrap();
    h.worktree(&caller, &wt_args("commit", b, Some("Notes from b")))
        .await
        .unwrap();
    let m = h
        .worktree(&caller, &wt_args("merge", b, None))
        .await
        .unwrap();
    assert_eq!(m["outcome"], "conflict", "{m}");
    assert_eq!(m["conflicts"], json!(["notes.md"]), "{m}");
    assert!(m.get("removed").is_none(), "{m}");
    assert_eq!(wt_git(&project, &["rev-parse", "main"]), main);
    assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
    assert_eq!(
        std::fs::read_to_string(project.join("notes.md")).unwrap(),
        "# Notes\n"
    );
    // The model's discard never drops uncommitted work; the person's (`worktree_discard` with force) does.
    std::fs::write(b_dir.join("scratch.md"), "x\n").unwrap();
    let e = h
        .worktree(&caller, &wt_args("discard", b, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("uncommitted") && e.contains("scratch.md"), "{e}");
    assert!(b_dir.join("scratch.md").is_file());
    let gone = live.worktree_action(b, "discard", None, true, 0).unwrap();
    assert_eq!(gone["discarded"], true, "{gone}");
    let dropped = wt_event(&seen, "thread://worktree", b, Some("discard")).await;
    assert!(dropped.get("path").is_none(), "{dropped}");
    assert!(!b_dir.exists());
    // A merged writer's next turn: a fresh worktree from the recorded checkout, at the new main.
    let again = live
        .turn_worktree(a)
        .await
        .unwrap()
        .expect("a worktree again");
    assert!(again.join("notes.md").is_file());
    assert_eq!(wt_git(&again, &["rev-parse", "HEAD"]), main);
    assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
    assert_eq!(
        live.turn_worktree(lead).await.unwrap(),
        None,
        "the lead has none"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A lead asks for a code review of its writing side thread through `worktree`: `review` starts one on another agent
/// than the one that wrote it (Claude for a Codex child), which reads the child's worktree, and `review_read` answers
/// its findings. Only the lead's own side threads, and a review of one at a time.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_reviews_its_side_threads_changes_on_another_agent_and_reads_the_findings() {
    let dir = scratch("wt-review");
    let project = wt_project(&dir);
    let plain = dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let mut app = live_app(
        &dir,
        vec![
            ("codex", fake_bin("fake-codex")),
            ("claude", fake_bin("fake-claude")),
        ],
    );
    let live = &app.live.clone();
    let api = Arc::new(crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let folder = project.to_string_lossy().into_owned();
    let (lead, other) = {
        let s = live.store.lock().unwrap();
        let lead = s
            .create_thread_as("lead", "codex", None, "chat", Some(&folder))
            .unwrap();
        let other = s
            .create_thread_as(
                "other",
                "codex",
                None,
                "chat",
                Some(&plain.to_string_lossy()),
            )
            .unwrap();
        (lead, other)
    };
    live.runs.lock().unwrap().insert("rv-lead".into(), lead);
    live.runs.lock().unwrap().insert("rv-plain".into(), other);
    live.hub.set_run_mode("rv-lead", Mode::Auto);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: "rv-lead".into(),
        depth: 0,
    };
    let child = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes"))
        .await
        .thread_id
        .unwrap();

    let started = h
        .worktree(&caller, &wt_args("review", child, None))
        .await
        .unwrap();
    assert_eq!(started["state"], "running", "{started}");
    assert_eq!(
        started["reviewer"]["provider"], "claude",
        "another agent: {started}"
    );
    let run = started["run_thread"].as_i64().unwrap();
    assert_eq!(
        live.store
            .lock()
            .unwrap()
            .thread(run)
            .unwrap()
            .unwrap()
            .parent_id,
        Some(child)
    );
    let refused = h
        .worktree(&caller, &wt_args("review", child, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.contains(crate::review::RUNNING), "{refused}");
    let mut read = json!({});
    for _ in 0..2400 {
        read = h
            .worktree(&caller, &wt_args("review_read", child, None))
            .await
            .unwrap();
        if read["state"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(read["state"], "done", "{read}");
    let found: Vec<(&str, &str)> = read["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["severity"].as_str().unwrap(), f["file"].as_str().unwrap()))
        .collect();
    assert_eq!(
        found,
        [("P1", "notes.md"), ("P2", "notes.md"), ("P3", "notes.md")],
        "the child's own change: {read}"
    );
    // Only the lead's own side threads.
    let in_plain = Caller {
        run_id: "rv-plain".into(),
        depth: 0,
    };
    let e = h
        .worktree(&in_plain, &wt_args("review_read", child, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("side thread"), "{e}");
    // A friend's run that asks for one waits for the owner's yes, as its commit or merge would (`owner_allows`); the
    // owner's no starts nothing. (The owner's own run above goes on at once: full auto.)
    live.runs.lock().unwrap().insert("rv-friend".into(), lead);
    live.hub.set_run_peer("rv-friend", Mode::Ask);
    let friend = Caller {
        run_id: "rv-friend".into(),
        depth: 0,
    };
    let root = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(child)
        .unwrap()
        .unwrap()
        .0;
    live.hub.set_run_root("rv-friend", PathBuf::from(&root));
    let wanted = wt_args("review", child, None);
    let ask = h.worktree(&friend, &wanted);
    let answer = async {
        let q = app._asks.recv().await.expect("the owner is asked");
        live.hub
            .respond(&q.id, sequence_core::approval::Decision::Deny);
        q.input
    };
    let (refused, card) = tokio::join!(ask, answer);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(card["action"], "review", "{card}");
    assert_eq!(card["thread_id"], child, "{card}");
    let after = h
        .worktree(&caller, &wt_args("review_read", child, None))
        .await
        .unwrap();
    assert_eq!(after["run_thread"], run, "no new review: {after}");
    // An owner's yes permits a review in the shared root. A narrower grant cannot read it or start another.
    let pkg = project.join("pkg");
    std::fs::create_dir(&pkg).unwrap();
    std::fs::write(pkg.join("app.rs"), "change").unwrap();
    let nested = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "nested",
            "codex",
            Some(lead),
            "chat",
            Some(&pkg.to_string_lossy()),
        )
        .unwrap();
    live.hub.set_run_root("rv-friend", project.clone());
    let wanted = wt_args("review", nested, None);
    let allow = async {
        let q = app._asks.recv().await.unwrap();
        live.hub
            .respond(&q.id, sequence_core::approval::Decision::Allow);
    };
    let (started, ()) = tokio::join!(h.worktree(&friend, &wanted), allow);
    assert_eq!(started.unwrap()["state"], "running");
    let read = wt_args("review_read", nested, None);
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let view = h.worktree(&friend, &read).await.unwrap();
            if view["state"] != "running" {
                assert_eq!(view["state"], "done", "{view}");
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    live.hub.set_run_root("rv-friend", pkg);
    for args in [&read, &wanted] {
        let err = h.worktree(&friend, args).await.unwrap_err().to_string();
        assert!(err.contains(FRIEND_FOLDER_REFUSED), "{err}");
    }
    // Moving the thread into the grant must not expose a review made outside it.
    live.store
        .lock()
        .unwrap()
        .set_thread_project(nested, Some(&root))
        .unwrap();
    live.hub.set_run_root("rv-friend", root.into());
    let err = h.worktree(&friend, &read).await.unwrap_err().to_string();
    assert!(err.contains(FRIEND_FOLDER_REFUSED), "{err}");
    let _ = std::fs::remove_dir_all(dir);
}
