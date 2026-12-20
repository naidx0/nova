//! In a channel or a group chat a Pilot thinks and works in its own chat and posts only its report.
//! Asked in `#site-launch`, Lead and Scout each read a file and answer; Lead hands the links to Shipper. The channel
//! keeps the person's line and one report from each Pilot that answered it: no words a Pilot said before a step, no
//! step, no handoff row and no exchange thread. Lead's own chat (its DM) keeps the run: the ask, its steps, its handoff
//! to Shipper and Shipper's answer. Red before: every member's whole reply and the handoff row went into the channel and
//! the exchange opened a thread under it. Fake CLIs only.
#![cfg(unix)]
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::{AgentEvent, Store};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn fake_claude(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    let body = format!("#!/bin/sh\nexec python3 '{}' \"$@\"\n", script.display());
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The person's ask: each Pilot reads a file, then ends on its own words (`SAY`), and Lead reports once Shipper answered.
const ASK: &str = "@Lead @Scout check staging before launch.
TOOL Read {\"file_path\": \"launch/checklist.md\"}
SAY Lead: Two links broken on the signup page; {AT}Shipper, put them in the launch checklist.
SAY Scout: Staging is up; every page loads.
SAY Shipper: Added both links to the launch checklist.
REPORT Lead: Two links broken on the signup page; noted in the checklist.";

#[tokio::test]
async fn a_pilot_in_a_channel_works_in_its_own_chat_and_posts_only_its_report() {
    let dir = std::env::temp_dir().join(format!("seq-room-own-chat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: fake_claude(&dir),
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || vec![detected.clone()]),
    );
    let api = Arc::new(seq_shell::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    let work = dir.join("work");
    std::fs::create_dir_all(work.join("launch")).unwrap();
    std::fs::write(work.join("launch/checklist.md"), "# Launch\n").unwrap();
    let folder = work.to_string_lossy().into_owned();
    let channel = {
        let s = api.store.lock().unwrap();
        for (id, name) in [("lead", "Lead"), ("scout", "Scout"), ("shipper", "Shipper")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s
            .create_thread_as("site-launch", "claude", None, "project", Some(&folder))
            .unwrap();
        s.add_thread_person(t, "me", "Rae").unwrap();
        for id in ["lead", "scout", "shipper"] {
            s.add_thread_teammate(t, id, "me").unwrap();
        }
        t
    };
    let heard: Arc<Mutex<Vec<(String, AgentEvent)>>> = Arc::default();
    let h = heard.clone();
    let emit: seq_shell::team::MemberEmit =
        Arc::new(move |m, ev| h.lock().unwrap().push((m.to_string(), ev)));
    let chat = sequence_core::groupchat::chat_id_of(channel);
    let replies = api
        .group_chat_turn(chat, channel, "me".into(), ASK.into(), vec![], emit, || {
            None
        })
        .await
        .unwrap();
    assert!(
        replies.iter().all(|r| r.kind != "error"),
        "every Pilot ran: {replies:?}"
    );

    let s = api.store.lock().unwrap();
    let rows = s.messages(channel, 0, 500).unwrap();
    let authors: std::collections::HashMap<i64, String> =
        s.message_authors(channel).unwrap().into_iter().collect();
    let by = |who: &str| {
        rows.iter()
            .filter(|r| authors.get(&r.id).map(String::as_str) == Some(who))
            .collect::<Vec<_>>()
    };
    let work_rows: Vec<_> = rows
        .iter()
        .filter(|r| r.role == "agent" || matches!(r.kind.as_str(), "step" | "handoff" | "event"))
        .collect();
    assert!(
        work_rows.is_empty(),
        "no thinking, step or handoff in the channel: {work_rows:?}"
    );
    let said = |who: &str| by(who).iter().map(|r| r.body.clone()).collect::<Vec<_>>();
    assert_eq!(
        said("mate:lead"),
        ["Two links broken on the signup page; noted in the checklist."],
        "Lead's one report, after Shipper answered it: {rows:?}"
    );
    assert_eq!(
        said("mate:scout"),
        ["Staging is up; every page loads."],
        "Scout's one report: {rows:?}"
    );
    assert!(
        said("mate:shipper").is_empty(),
        "Shipper answered Lead, not the channel: {rows:?}"
    );
    assert!(
        s.thread_replies_summary(&rows.iter().map(|r| r.id).collect::<Vec<_>>())
            .unwrap()
            .iter()
            .all(|r| r.thread_ids.is_empty()),
        "no exchange thread hangs under the channel"
    );

    let own = seq_shell::dm::dm_thread(&s, "lead").expect("Lead's own chat");
    let kept = s.messages(own, 0, 500).unwrap();
    let kept_by: std::collections::HashMap<i64, String> =
        s.message_authors(own).unwrap().into_iter().collect();
    assert!(
        kept.iter().any(|r| r.role == "user" && r.body == ASK),
        "the ask opens its run: {kept:?}"
    );
    assert!(
        kept.iter().any(|r| r.kind == "step"),
        "its steps are kept in its own chat: {kept:?}"
    );
    assert!(
        kept.iter().any(|r| r.role == "agent" && r.kind == "text"),
        "its words before and after the steps: {kept:?}"
    );
    let handoff = kept
        .iter()
        .find(|r| r.kind == "handoff")
        .expect("the handoff to Shipper is Lead's own");
    let row: serde_json::Value = serde_json::from_str(&handoff.body).unwrap();
    assert_eq!(row["to"], "mate:shipper", "{row}");
    assert!(
        kept.iter().any(|r| r.kind == "text"
            && kept_by.get(&r.id).map(String::as_str) == Some("mate:shipper")
            && r.body == "Added both links to the launch checklist."),
        "Shipper's answer is in Lead's own chat: {kept:?}"
    );
    // Each report keeps the way into its run: its Pilot's own chat, from the row that says where the run came from.
    for (who, mate) in [("mate:lead", "lead"), ("mate:scout", "scout")] {
        let report = by(who)[0].id;
        let chat = seq_shell::dm::dm_thread(&s, mate).expect("its own chat");
        let run = sequence_core::groupchat::own_run(&s, report)
            .unwrap_or_else(|| panic!("{who}'s report keeps its run"));
        let opens = s
            .messages(chat, 0, 500)
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.from)
            .expect("the run's first row");
        assert_eq!(
            (run.thread, opens.kind.as_str(), opens.body.as_str()),
            (chat, "system", "#site-launch"),
            "{who}: {run:?}"
        );
    }
    assert!(
        sequence_core::groupchat::own_run(&s, rows.iter().find(|r| r.role == "user").unwrap().id)
            .is_none(),
        "the person's line has no run"
    );
    let shipper = seq_shell::dm::dm_thread(&s, "shipper").expect("Shipper's own chat");
    assert!(
        s.messages(shipper, 0, 500)
            .unwrap()
            .iter()
            .any(|r| r.kind == "step"),
        "Shipper's own steps are in its own chat"
    );
    drop(s);
    let unread = api.thread_unread(Some(&[own, shipper])).unwrap();
    assert!(
        unread.iter().all(|u| u.unread == 0),
        "the channel's report is the news, not the own chats behind it: {unread:?}"
    );

    let heard = heard.lock().unwrap();
    let live_work: Vec<_> = heard
        .iter()
        .filter(|(_, e)| matches!(e, AgentEvent::Step { .. }))
        .collect();
    assert!(
        live_work.is_empty(),
        "no step reaches the channel's window: {live_work:?}"
    );
    let words: Vec<(String, String)> = heard
        .iter()
        .filter_map(|(m, e)| match e {
            AgentEvent::Text { delta, .. } => Some((m.clone(), delta.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        words,
        [
            (
                "mate:scout".to_string(),
                "Staging is up; every page loads.".to_string()
            ),
            (
                "mate:lead".to_string(),
                "Two links broken on the signup page; noted in the checklist.".to_string()
            ),
        ],
        "the window hears each report, nothing else said"
    );
    drop(heard);
    std::fs::remove_dir_all(&dir).unwrap();
}
