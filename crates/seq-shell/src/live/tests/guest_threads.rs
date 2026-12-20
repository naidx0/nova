// A run a friend's or guest's prompt started in a shared channel works in the channel's thread on this person's plan:
// it lists and reads the coding threads started from the channel, and each message, stop or archive of one waits for
// the owner's yes on an approval card. The owner's own run is not asked. Included as a child of `mod tests` in
// crates/seq-shell/src/live.rs. Temp dirs and an in-memory store only.
use super::*;
use sequence_core::approval::Decision;
use sequence_core::asks::ApprovalRequest;
use tokio::sync::oneshot;

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A channel's thread and the coding threads started from it: two finished ones (`done` to message, `old` to archive)
/// and one working (`busy`), whose run hears a stop on `stopped`.
struct Channel {
    id: i64,
    done: i64,
    old: i64,
    busy: i64,
    stopped: oneshot::Receiver<()>,
}

fn channel(live: &Live) -> Channel {
    let (id, done, old, busy) = {
        let s = live.store.lock().unwrap();
        let id = s.create_thread("channel", "claude", None).unwrap();
        let side = |title: &str, status: &str| {
            let t = s
                .create_thread_as(title, "claude", Some(id), "chat", None)
                .unwrap();
            s.set_status(t, status).unwrap();
            t
        };
        (
            id,
            side("Fix login", "done"),
            side("Old notes", "done"),
            side("Build", "running"),
        )
    };
    let (tx, stopped) = oneshot::channel();
    assert!(live.children.register(busy, id, tx));
    Channel {
        id,
        done,
        old,
        busy,
        stopped,
    }
}

/// `run` serves a turn in `thread`: the app maps a harness caller to its thread by its run id.
fn caller(live: &Live, run: &str, thread: i64) -> Caller {
    live.runs.lock().unwrap().insert(run.into(), thread);
    Caller {
        run_id: run.into(),
        depth: 0,
    }
}

/// The card the harness call `call` waits on; the call's own result when it ends without asking.
async fn card<T>(
    asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
    call: &mut tokio::task::JoinHandle<T>,
) -> Result<ApprovalRequest, T> {
    tokio::time::timeout(WAIT, async {
        tokio::select! {
            biased;
            q = asks.recv() => Ok(q.expect("the hub is open")),
            done = call => Err(done.unwrap()),
        }
    })
    .await
    .expect("neither a card nor an answer")
}

// Keep the turn queued until the registration check. Otherwise the missing CLI can fail
// and remove the child on the worker runtime before the test gets to read it.
fn hold_slots(live: &Live, parent: i64) -> Vec<tokio::sync::OwnedSemaphorePermit> {
    (0..live.slots.limit())
        .map(|_| live.slots.try_acquire(parent).unwrap())
        .collect()
}

async fn expect_missing_cli(h: &AppHarness, caller: &Caller, thread: i64) {
    let task = sequence_core::team::task_id(thread);
    let result = tokio::time::timeout(WAIT, h.await_task(caller, &task, 30_000))
        .await
        .expect("the child stayed queued")
        .unwrap();
    assert_eq!(result.status, TaskStatus::Failed);
}

fn said(live: &Live, thread: i64) -> usize {
    live.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1000)
        .unwrap()
        .len()
}

fn archived(live: &Live, thread: i64) -> bool {
    live.store
        .lock()
        .unwrap()
        .thread(thread)
        .unwrap()
        .unwrap()
        .archived
}

/// A friend's or guest's prompt to the channel's agent ran as the owner, so its `thread` tool messaged, stopped and
/// archived the channel's coding threads at once. Now each of those waits on the owner's card (here in Skip, where the
/// host's mode lets everything else through), the card names the action and the thread, nothing happens before the yes
/// and a no changes nothing. List and read stay open.
#[tokio::test]
async fn a_guests_run_asks_the_owner_before_it_messages_stops_or_archives_a_coding_thread() {
    let dir = scratch("guest-threads");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let mut ch = channel(&live);
    let guest = caller(&live, "guest-run", ch.id);
    live.hub.set_run_peer("guest-run", Mode::Skip);
    let h = AppHarness(live.clone());
    assert_eq!(h.threads(&guest).await.unwrap().len(), 3);
    assert_eq!(
        h.thread_read(&guest, ch.done, 20)
            .await
            .unwrap()
            .thread
            .thread_id,
        ch.done
    );
    assert!(app._asks.try_recv().is_err(), "a list or a read asked");

    let slots = hold_slots(&live, ch.id);
    let before = said(&live, ch.done);
    for answer in [Decision::Deny, Decision::Allow] {
        let (h, g, t) = (AppHarness(live.clone()), guest.clone(), ch.done);
        let mut call = tokio::spawn(async move { h.thread_message(&g, t, "ship it").await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("a message asks the owner first");
        assert_eq!(
            (q.run_id.as_str(), q.tool.as_str(), q.label.as_str()),
            (
                "guest-run",
                "thread",
                "Message thread \"Fix login\": ship it"
            )
        );
        assert_eq!(said(&live, ch.done), before, "stored before the yes");
        assert!(!live.child_runs.lock().unwrap().contains_key(&ch.done));
        assert!(live.hub.respond(&q.id, answer));
        let got = call.await.unwrap();
        assert_eq!(got.is_ok(), answer.allowed(), "{got:?}");
        assert_eq!(said(&live, ch.done) > before, answer.allowed());
        assert_eq!(
            live.child_runs.lock().unwrap().contains_key(&ch.done),
            answer.allowed()
        );
    }
    drop(slots);
    expect_missing_cli(&h, &guest, ch.done).await;

    for answer in [Decision::Deny, Decision::Allow] {
        let (h, g, t) = (AppHarness(live.clone()), guest.clone(), ch.old);
        let mut call = tokio::spawn(async move { h.thread_archive(&g, t, true).await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("an archive asks the owner first");
        assert_eq!(q.label, "Archive thread \"Old notes\"");
        assert!(!archived(&live, ch.old), "archived before the yes");
        assert!(live.hub.respond(&q.id, answer));
        let got = call.await.unwrap();
        assert_eq!(got.is_ok(), answer.allowed(), "{got:?}");
        assert_eq!(archived(&live, ch.old), answer.allowed());
    }

    for answer in [Decision::Deny, Decision::Allow] {
        let (h, g, t) = (AppHarness(live.clone()), guest.clone(), ch.busy);
        let mut call = tokio::spawn(async move { h.thread_stop(&g, t).await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("a stop asks the owner first");
        assert_eq!(q.label, "Stop thread \"Build\"");
        assert!(ch.stopped.try_recv().is_err(), "stopped before the yes");
        assert!(live.hub.respond(&q.id, answer));
        let got = call.await.unwrap();
        assert_eq!(got.is_ok(), answer.allowed(), "{got:?}");
        assert_eq!(ch.stopped.try_recv().is_ok(), answer.allowed());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's own run in the same channel lists, reads, archives, stops and messages at once, in Ask, as before. The
/// planted control: the very same run re-registered as a guest's gets a card for the same kind of call, so the cards
/// above come from who started the run and from nothing else.
#[tokio::test]
async fn the_owners_run_writes_a_coding_thread_at_once_and_only_the_author_makes_it_ask() {
    let dir = scratch("owner-threads");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let mut ch = channel(&live);
    let own = caller(&live, "own-run", ch.id);
    live.hub.set_run_mode("own-run", Mode::Ask);
    let h = AppHarness(live.clone());
    assert_eq!(h.threads(&own).await.unwrap().len(), 3);
    assert_eq!(
        h.thread_read(&own, ch.done, 20)
            .await
            .unwrap()
            .thread
            .thread_id,
        ch.done
    );
    let at_once = "the owner's run waited";
    let t = tokio::time::timeout(WAIT, h.thread_archive(&own, ch.old, true))
        .await
        .expect(at_once)
        .unwrap();
    assert!(t.archived && archived(&live, ch.old));
    tokio::time::timeout(WAIT, h.thread_stop(&own, ch.busy))
        .await
        .expect(at_once)
        .unwrap();
    assert!(ch.stopped.try_recv().is_ok(), "the owner's stop stopped");
    let slots = hold_slots(&live, ch.id);
    tokio::time::timeout(WAIT, h.thread_message(&own, ch.done, "ship it"))
        .await
        .expect(at_once)
        .unwrap();
    assert!(live.child_runs.lock().unwrap().contains_key(&ch.done));
    drop(slots);
    expect_missing_cli(&h, &own, ch.done).await;
    assert!(app._asks.try_recv().is_err(), "the owner's run was asked");

    live.hub.set_run_peer("own-run", Mode::Ask);
    let (h, g, t) = (AppHarness(live.clone()), own.clone(), ch.old);
    let mut call = tokio::spawn(async move { h.thread_archive(&g, t, false).await });
    let q = card(&mut app._asks, &mut call)
        .await
        .expect("the same run as a guest's asks");
    assert_eq!(q.label, "Restore thread \"Old notes\"");
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(call.await.unwrap().is_err());
    assert!(archived(&live, ch.old), "a no restored it");
    let _ = std::fs::remove_dir_all(&dir);
}

fn settled(live: &Live, thread: i64) -> bool {
    live.store
        .lock()
        .unwrap()
        .thread_marks()
        .unwrap()
        .get(&thread)
        .is_some_and(|m| m.settled_at.is_some())
}

/// Dogfooding: asked "is this the right title for this thread? and settle our thread @thread:2", an agent could not
/// rename its thread and was refused the other one as "a separate chat". The owner's run now renames its own thread and
/// settles a thread of another chat the person @-mentioned, at once, and the sidebar hears both; before the mention that
/// thread is refused and unchanged. A guest's run asks the owner first, on a card that names the thread.
#[tokio::test]
async fn a_run_renames_its_thread_and_settles_one_the_person_mentioned() {
    let dir = scratch("edit-threads");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let (chat, other) = {
        let s = live.store.lock().unwrap();
        let chat = s
            .create_thread("go open anew thread, name it that, past", "claude", None)
            .unwrap();
        let other = s
            .create_thread("Open-source drone RL benchmark", "codex", None)
            .unwrap();
        (chat, other)
    };
    let heard = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    for topic in ["thread://renamed", "thread://settled"] {
        let h = heard.clone();
        app.heard
            .listen_any(topic, move |v| h.lock().unwrap().push((topic.into(), v)));
    }
    let own = caller(&live, "own-run", chat);
    live.hub.set_run_mode("own-run", Mode::Ask);
    let h = AppHarness(live.clone());
    let settle = seq_mcp::ThreadEdit::Settle;
    let at_once = "the owner's run waited";

    let t = tokio::time::timeout(
        WAIT,
        h.thread_edit(
            &own,
            None,
            &seq_mcp::ThreadEdit::Rename {
                title: "Drone RL benchmark plan".into(),
            },
        ),
    )
    .await
    .expect(at_once)
    .unwrap();
    assert_eq!(
        (t.thread_id, t.title.as_str()),
        (chat, "Drone RL benchmark plan")
    );
    let why = h
        .thread_edit(&own, Some(other), &settle)
        .await
        .unwrap_err()
        .to_string();
    assert!(why.contains(&format!("@thread:{other}")), "{why}");
    assert!(!settled(&live, other));

    // The app's own row in the chat (a pull request's seed, here) hands nothing over: only a turn's prompt does.
    live.store
        .lock()
        .unwrap()
        .add_message(
            chat,
            "user",
            "text",
            &format!("Work on pull request #7 \"Fix @thread:{other}\"."),
        )
        .unwrap();
    assert!(h.thread_edit(&own, Some(other), &settle).await.is_err());
    crate::turn::record_turn_for_run(
        &live.store.lock().unwrap(),
        chat,
        "claude",
        &format!("also can you go ahead and settle our thread @thread:{other} \"Open-source drone RL benchmark\""),
        "own-run",
    )
    .unwrap();
    assert!(h.thread_edit(&own, Some(other), &settle).await.is_err());
    {
        let s = live.store.lock().unwrap();
        let chip = sequence_core::store::ThreadMention {
            thread_uid: s.room_by_thread_id(other).unwrap().unwrap().room_uid,
        };
        s.add_run_message_from(
            "own-run",
            chat,
            "user",
            "text",
            "settle this",
            sequence_core::store::PromptOrigin::Composer(&[chip]),
        )
        .unwrap();
    }
    let t = tokio::time::timeout(WAIT, h.thread_edit(&own, Some(other), &settle))
        .await
        .expect(at_once)
        .unwrap();
    assert!(t.settled && settled(&live, other));
    assert!(app._asks.try_recv().is_err(), "the owner's run was asked");
    assert_eq!(
        *heard.lock().unwrap(),
        [
            (
                "thread://renamed".to_string(),
                json!({"thread_id": chat, "title": "Drone RL benchmark plan"})
            ),
            (
                "thread://settled".to_string(),
                json!({"thread_id": other, "settled": true})
            ),
        ]
    );

    live.hub.set_run_peer("own-run", Mode::Skip);
    let rename = seq_mcp::ThreadEdit::Rename {
        title: "Drone RL".into(),
    };
    let (h, g) = (AppHarness(live.clone()), own.clone());
    let mut call = tokio::spawn(async move { h.thread_edit(&g, Some(other), &rename).await });
    let q = card(&mut app._asks, &mut call)
        .await
        .expect("a guest's run asks the owner first");
    assert_eq!(
        q.label,
        "Rename thread \"Open-source drone RL benchmark\": Drone RL"
    );
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(call.await.unwrap().is_err());
    let title = live
        .store
        .lock()
        .unwrap()
        .thread(other)
        .unwrap()
        .unwrap()
        .title;
    assert_eq!(title, "Open-source drone RL benchmark", "a no renamed it");
    let _ = std::fs::remove_dir_all(&dir);
}

fn handed(live: &Live, thread: i64) -> usize {
    sequence_core::inbox::view(&live.store.lock().unwrap(), thread)
        .unwrap()
        .pending
        .len()
}

fn thread_count(live: &Live) -> usize {
    live.store.lock().unwrap().threads().unwrap().len()
}

fn merge(thread_id: i64, action: &str) -> WorktreeArgs {
    WorktreeArgs {
        action: action.into(),
        thread_id,
        message: None,
    }
}

/// The same rule for the guest's other writes into the channel's work: a handoff into a coding thread, a delegate that
/// starts a new one and a worktree's merge or discard each wait on the owner's named card.
#[tokio::test]
async fn a_guests_run_asks_the_owner_before_it_hands_off_delegates_or_merges() {
    let dir = scratch("guest-writes");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let ch = channel(&live);
    let guest = caller(&live, "guest-run", ch.id);
    live.hub.set_run_peer("guest-run", Mode::Skip);

    for answer in [Decision::Deny, Decision::Allow] {
        let (h, g, t) = (AppHarness(live.clone()), guest.clone(), ch.done);
        let mut call =
            tokio::spawn(async move { h.handoff(&g, t, "check", "check the logs").await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("a handoff asks the owner first");
        assert_eq!(q.label, "Hand off to thread \"Fix login\": check the logs");
        assert_eq!(handed(&live, ch.done), 0, "handed off before the yes");
        assert!(live.hub.respond(&q.id, answer));
        let got = call.await.unwrap();
        assert_eq!(got.is_ok(), answer.allowed(), "{got:?}");
        assert_eq!(handed(&live, ch.done), usize::from(answer.allowed()));
    }

    let before = thread_count(&live);
    for answer in [Decision::Deny, Decision::Allow] {
        let (h, g) = (AppHarness(live.clone()), guest.clone());
        let task = DelegateArgs {
            title: Some("Tree".into()),
            ..DelegateArgs::new("claude", "draw a tree")
        };
        let mut call = tokio::spawn(async move { h.delegate(&g, &task).await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("a delegate asks the owner first");
        assert_eq!(q.label, "Start thread \"Tree\": draw a tree");
        assert_eq!(thread_count(&live), before, "a thread before the yes");
        assert!(live.hub.respond(&q.id, answer));
        let got = call.await.unwrap();
        assert_eq!(got.is_ok(), answer.allowed(), "{got:?}");
        assert_eq!(thread_count(&live), before + usize::from(answer.allowed()));
    }

    for (action, label) in [
        ("merge", "Merge thread \"Fix login\""),
        ("discard", "Discard thread \"Fix login\""),
    ] {
        for answer in [Decision::Deny, Decision::Allow] {
            let (h, g, a) = (
                AppHarness(live.clone()),
                guest.clone(),
                merge(ch.done, action),
            );
            let mut call = tokio::spawn(async move { h.worktree(&g, &a).await });
            let q = card(&mut app._asks, &mut call)
                .await
                .expect("a worktree write asks the owner first");
            assert_eq!(q.label, label);
            assert!(live.hub.respond(&q.id, answer));
            // The thread has no worktree: only a call that went past the yes hears so.
            let why = call.await.unwrap().unwrap_err().to_string();
            assert_eq!(why.contains("has no worktree"), answer.allowed(), "{why}");
        }
    }
    // Refuse before even disclosing whether this thread has a worktree.
    for action in ["diff", "review", "review_read"] {
        let result = tokio::time::timeout(
            WAIT,
            AppHarness(live.clone()).worktree(&guest, &merge(ch.done, action)),
        )
        .await
        .expect("a review tool asked");
        let why = result.unwrap_err().to_string();
        assert!(why.contains("no action"), "{action}: {why}");
        assert!(app._asks.try_recv().is_err(), "{action} asked");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner's own run hands off, delegates and merges at once, as before. The planted control: the same run re-seated
/// as a guest's gets the named card for the same delegate.
#[tokio::test]
async fn the_owners_run_hands_off_delegates_and_merges_at_once_and_only_the_author_makes_it_ask() {
    let dir = scratch("owner-writes");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let ch = channel(&live);
    let own = caller(&live, "own-run", ch.id);
    live.hub.set_run_mode("own-run", Mode::Ask);
    let h = AppHarness(live.clone());
    let at_once = "the owner's run waited";
    tokio::time::timeout(WAIT, h.handoff(&own, ch.done, "check", "check the logs"))
        .await
        .expect(at_once)
        .unwrap();
    assert_eq!(handed(&live, ch.done), 1);
    let before = thread_count(&live);
    let tree = DelegateArgs {
        title: Some("Tree".into()),
        ..DelegateArgs::new("claude", "draw a tree")
    };
    tokio::time::timeout(WAIT, h.delegate(&own, &tree))
        .await
        .expect(at_once)
        .unwrap();
    assert_eq!(thread_count(&live), before + 1);
    let why = tokio::time::timeout(WAIT, h.worktree(&own, &merge(ch.done, "merge")))
        .await
        .expect(at_once)
        .unwrap_err()
        .to_string();
    assert!(why.contains("has no worktree"), "{why}");
    assert!(app._asks.try_recv().is_err(), "the owner's run was asked");

    live.hub.set_run_peer("own-run", Mode::Ask);
    let (h, g) = (AppHarness(live.clone()), own.clone());
    let mut call = tokio::spawn(async move { h.delegate(&g, &tree).await });
    let q = card(&mut app._asks, &mut call)
        .await
        .expect("the same run as a guest's asks");
    assert_eq!(q.label, "Start thread \"Tree\": draw a tree");
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(call.await.unwrap().is_err());
    assert_eq!(thread_count(&live), before + 1, "a no started a thread");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the agent CLI asks the hub before it calls a harness tool: Claude's `can_use_tool` and an ACP agent's permission
/// ask both reach it as `mcp__seq__<tool>` through the driver's ask (`ask_as_driver`). `None` when it answered without
/// a card; the card's label when it asked (the card is answered yes, as the owner would).
async fn cli_card(
    live: &Arc<Live>,
    asks: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
    run: &str,
    tool: &str,
    input: Value,
) -> Option<String> {
    let (l, r, t) = (live.clone(), run.to_string(), tool.to_string());
    let mut call = tokio::spawn(async move {
        crate::commands::ask_as_driver(&l.hub, &r, &t, input)
            .await
            .0
    });
    match card(asks, &mut call).await {
        Ok(q) => {
            assert!(live.hub.respond(&q.id, Decision::Allow));
            assert!(call.await.unwrap().allowed());
            Some(q.label)
        }
        Err(d) => {
            assert!(d.allowed(), "{tool}: refused without a card");
            None
        }
    }
}

/// One card per guest write on the Claude and ACP path, in Ask and Auto: the CLI's own check of a `thread`, `handoff`,
/// `delegate` or `worktree` write that the harness asks about lets the call through, and the owner sees only the named
/// card. Controls: the guest's thread read still gets the CLI's card, and the owner's own run keeps its CLI card for the
/// same message, as before.
#[tokio::test]
async fn a_guests_write_on_the_cli_path_shows_the_owner_one_card_the_named_one() {
    let dir = scratch("guest-one-card");
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let ch = channel(&live);
    let guest = caller(&live, "guest-run", ch.id);
    caller(&live, "own-run", ch.id);
    let message = json!({"action": "message", "thread_id": ch.done, "prompt": "ship it"});
    for mode in [Mode::Ask, Mode::Auto] {
        live.hub.set_run_peer("guest-run", mode);
        live.hub.set_run_mode("own-run", mode);
        for (tool, input) in [
            ("mcp__seq__thread", message.clone()),
            (
                "mcp__seq__thread",
                json!({"action": "stop", "thread_id": ch.busy}),
            ),
            (
                "mcp__seq__thread",
                json!({"action": "archive", "thread_id": ch.old}),
            ),
            (
                "mcp__seq__handoff",
                json!({"to": ch.done, "stage": "check", "body": "check the logs"}),
            ),
            (
                "mcp__seq__delegate",
                json!({"agent": "claude", "prompt": "draw a tree"}),
            ),
            (
                "mcp__seq__worktree",
                json!({"action": "merge", "thread_id": ch.done}),
            ),
        ] {
            let got = cli_card(&live, &mut app._asks, "guest-run", tool, input.clone()).await;
            assert_eq!(got, None, "{mode:?}: a second card for {tool} {input}");
        }
        let (h, g, t) = (AppHarness(live.clone()), guest.clone(), ch.done);
        let mut call = tokio::spawn(async move { h.thread_message(&g, t, "ship it").await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("the harness asks the owner");
        assert_eq!(q.label, "Message thread \"Fix login\": ship it");
        assert!(live.hub.respond(&q.id, Decision::Deny));
        assert!(call.await.unwrap().is_err());
        assert!(
            app._asks.try_recv().is_err(),
            "{mode:?}: more than one card"
        );

        let read = json!({"action": "read", "thread_id": ch.done});
        let got = cli_card(&live, &mut app._asks, "guest-run", "mcp__seq__thread", read).await;
        assert_eq!(
            got.as_deref(),
            Some("Read a thread"),
            "{mode:?}: guest read"
        );
        let got = cli_card(
            &live,
            &mut app._asks,
            "own-run",
            "mcp__seq__thread",
            message.clone(),
        )
        .await;
        // Changed contract (Dec 4, full auto): the owner's own run asks nothing.
        assert_eq!(got.as_deref(), None, "{mode:?}: owner's message");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's run handed work into any folder (`~/.ssh`) on a card that showed only the title, and to a Pilot on one of
/// the person's linked computers, which takes it as the person's own. Now it hands work only to its chat's folder or
/// one inside it, each card names that folder, and a linked computer's Pilot is refused; each refusal comes before any
/// card. Control: the person's own run names any folder.
#[tokio::test]
async fn a_friends_hand_off_stays_in_its_chats_folder_and_its_card_names_the_folder() {
    let dir = scratch("friend-folder");
    let (work, outside) = (dir.join("work"), dir.join("ssh"));
    let inside = work.join("site");
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let chat = {
        let s = live.store.lock().unwrap();
        let home: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": "k-studio", "name": "Studio Mac" } }),
        )
        .unwrap();
        s.put_teammate(&home).unwrap();
        s.create_thread_as(
            "shared",
            "claude",
            None,
            "chat",
            Some(&work.to_string_lossy()),
        )
        .unwrap()
    };
    let friend = caller(&live, "friend-run", chat);
    live.hub.set_run_peer("friend-run", Mode::Skip);
    live.hub
        .set_run_root("friend-run", std::fs::canonicalize(&work).unwrap());
    let before = thread_count(&live);
    let refused = |task: DelegateArgs, why: &'static str| {
        let (h, g) = (AppHarness(live.clone()), friend.clone());
        async move {
            match tokio::time::timeout(WAIT, h.delegate(&g, &task))
                .await
                .expect("a refusal asks nobody")
            {
                Err(HarnessError::Failed(got)) => assert_eq!(got, why, "{task:?}"),
                other => panic!("{task:?} was not refused: {other:?}"),
            }
        }
    };
    for named in [outside.to_string_lossy().into_owned(), "../ssh".into()] {
        let task = DelegateArgs {
            title: Some("Keys".into()),
            folder: Some(named),
            ..DelegateArgs::new("claude", "list the keys")
        };
        refused(task, FRIEND_FOLDER_REFUSED).await;
    }
    let pilot = DelegateArgs {
        teammate: Some("home".into()),
        ..DelegateArgs::new("", "list the keys")
    };
    refused(pilot, FRIEND_COMPUTER_REFUSED).await;
    assert!(app._asks.try_recv().is_err(), "a refused hand-off asked");
    assert_eq!(thread_count(&live), before);

    // Its chat's own folder and one inside it: the card names the folder.
    // A named folder is shown as it resolved (a link along the way followed), the folder the side thread works in.
    let resolved = super::plain_path(&std::fs::canonicalize(&inside).unwrap());
    for (named, shown) in [(None, &work), (Some("site"), &resolved)] {
        let (h, g) = (AppHarness(live.clone()), friend.clone());
        let task = DelegateArgs {
            title: Some("Tree".into()),
            folder: named.map(Into::into),
            ..DelegateArgs::new("claude", "draw a tree")
        };
        let mut call = tokio::spawn(async move { h.delegate(&g, &task).await });
        let q = card(&mut app._asks, &mut call)
            .await
            .expect("a hand-off inside the chat's folder asks the owner");
        assert_eq!(
            q.label,
            format!("Start thread \"Tree\" in {}: draw a tree", shown.display())
        );
        assert!(live.hub.respond(&q.id, Decision::Deny));
        assert!(call.await.unwrap().is_err());
    }

    // A hand-off into a thread of its chat that works elsewhere is refused too; one in the chat's folder names it.
    let (elsewhere, here) = {
        let s = live.store.lock().unwrap();
        let side = |title: &str, at: &std::path::Path| {
            s.create_thread_as(
                title,
                "claude",
                Some(chat),
                "chat",
                Some(&at.to_string_lossy()),
            )
            .unwrap()
        };
        (side("Keys", &outside), side("Site", &inside))
    };
    let h = AppHarness(live.clone());
    match tokio::time::timeout(WAIT, h.handoff(&friend, elsewhere, "check", "cat id_rsa"))
        .await
        .expect("a refusal asks nobody")
    {
        Err(HarnessError::Failed(why)) => assert_eq!(why, FRIEND_FOLDER_REFUSED),
        other => panic!("a hand-off outside the chat's folder: {other:?}"),
    }
    assert_eq!(handed(&live, elsewhere), 0);
    let (h, g) = (AppHarness(live.clone()), friend.clone());
    let mut call =
        tokio::spawn(async move { h.handoff(&g, here, "check", "check the logs").await });
    let q = card(&mut app._asks, &mut call)
        .await
        .expect("a hand-off in the chat's folder asks the owner");
    assert_eq!(
        q.label,
        format!(
            "Hand off to thread \"Site\" in {}: check the logs",
            inside.display()
        )
    );
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(call.await.unwrap().is_err());

    // A message to that thread outside is refused the same way (its turn would run there, reading it unasked).
    let before = said(&live, elsewhere);
    match tokio::time::timeout(
        WAIT,
        AppHarness(live.clone()).thread_message(&friend, elsewhere, "cat id_rsa"),
    )
    .await
    .expect("a refusal asks nobody")
    {
        Err(HarnessError::Failed(why)) => assert_eq!(why, FRIEND_FOLDER_REFUSED),
        other => panic!("a message outside the chat's folder: {other:?}"),
    }
    assert_eq!(said(&live, elsewhere), before);
    assert!(app._asks.try_recv().is_err(), "a refused message asked");

    // A thread of the chat's folder that works in its own worktree (the app's copy, elsewhere on disk) is the chat's
    // own: the card names the worktree, where the work lands.
    let tree = dir.join("worktrees").join("site");
    std::fs::create_dir_all(&tree).unwrap();
    live.store
        .lock()
        .unwrap()
        .set_thread_worktree(
            here,
            Some((&tree.to_string_lossy(), &inside.to_string_lossy())),
        )
        .unwrap();
    let (h, g) = (AppHarness(live.clone()), friend.clone());
    let mut call = tokio::spawn(async move { h.thread_message(&g, here, "ship it").await });
    let q = card(&mut app._asks, &mut call)
        .await
        .expect("a message to a thread in the chat's folder asks the owner");
    assert_eq!(
        q.label,
        format!("Message thread \"Site\" in {}: ship it", tree.display())
    );
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(call.await.unwrap().is_err());

    // Control: the person's own run in the same chat hands work to the folder outside at once.
    let own = caller(&live, "own-run", chat);
    live.hub.set_run_mode("own-run", Mode::Ask);
    let task = DelegateArgs {
        title: Some("Keys".into()),
        folder: Some(outside.to_string_lossy().into_owned()),
        ..DelegateArgs::new("claude", "list the keys")
    };
    tokio::time::timeout(WAIT, AppHarness(live.clone()).delegate(&own, &task))
        .await
        .expect("the owner's run waited")
        .unwrap();
    assert!(app._asks.try_recv().is_err(), "the owner's run was asked");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `seq` server refuses a read only run's writes before they reach the socket, but a caller that reaches the
/// socket without it (anything holding the run's secret) must not write either: the socket refuses it, on the host's
/// own word that the run only reads (a plan turn here).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_run_cannot_rename_settle_archive_or_stop_through_the_host() {
    let dir = scratch("read-only-edits");
    let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
    let live = app.live.clone();
    let (lead, side) = {
        let s = live.store.lock().unwrap();
        let lead = s.create_thread("Plan the launch", "claude", None).unwrap();
        let side = s
            .create_thread_as("Check", "claude", Some(lead), "chat", None)
            .unwrap();
        (lead, side)
    };
    let path = dir.join("harness.sock");
    let listener = sequence_core::ipc::bind(&path).unwrap();
    let _host = tokio::spawn(seq_mcp::serve_listener(
        listener,
        Arc::new(AppHarness(live.clone())),
    ));
    let seat = |run: &str| {
        assert!(live.activate_run(run, lead));
        live.secrets.guard().insert(run.into(), String::new());
        Caller {
            run_id: run.into(),
            depth: 0,
        }
    };
    let plan = seat("plan-run");
    live.hub.set_run_plan("plan-run");
    let h = seq_mcp::SocketHarness { path };
    let only_reads = |e: HarnessError| assert!(e.to_string().contains("only reads"), "{e}");
    let rename = seq_mcp::ThreadEdit::Rename {
        title: "Launch".into(),
    };
    only_reads(h.thread_edit(&plan, None, &rename).await.unwrap_err());
    only_reads(
        h.thread_edit(&plan, Some(side), &seq_mcp::ThreadEdit::Settle)
            .await
            .unwrap_err(),
    );
    only_reads(h.thread_archive(&plan, side, true).await.unwrap_err());
    only_reads(h.thread_stop(&plan, side).await.unwrap_err());
    {
        let s = live.store.lock().unwrap();
        assert_eq!(s.thread(lead).unwrap().unwrap().title, "Plan the launch");
        assert!(!s.thread(side).unwrap().unwrap().archived);
    }
    assert!(!settled(&live, side));
    // Control: the same calls from a run that may write go through.
    let own = seat("own-run");
    h.thread_edit(&own, None, &rename).await.unwrap();
    h.thread_archive(&own, side, true).await.unwrap();
}

#[tokio::test]
async fn the_app_harness_rejects_removed_review_actions_even_from_an_attended_run() {
    let dir = scratch("no-agent-review");
    let app = live_app(&dir, vec![]);
    let live = app.live.clone();
    let ch = channel(&live);
    let guest = caller(&live, "attended", ch.id);
    live.hub.set_run_mode("attended", Mode::Auto);
    for action in ["review_read", "review", "diff"] {
        let why = AppHarness(live.clone())
            .worktree(&guest, &merge(ch.done, action))
            .await
            .unwrap_err()
            .to_string();
        assert!(why.contains("no action"), "{action}: {why}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
