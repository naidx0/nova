//! Ticket 1091: an agent CLI's slot frees when its process exits, not only when its session handle drops. A held handle
//! whose CLI was gone used to keep the slot, so the next turn waited for it forever. Each test uses an isolated
//! limiter (cap 1 in the first, cap 2 in the second; never the app's global one); fake-claude-dies and
//! fake-claude-rev are the CLIs. No real CLI, account or network.
use seq_providers::{AccountEnv, AgentEvent, Session, SessionSpec};
use sequence_core::agent_slots::AgentSlots;
use sequence_core::threadtools::MAX_DEPTH;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

#[tokio::test]
async fn a_held_session_whose_cli_exited_frees_its_slot_for_the_next_turn() {
    let home = std::env::temp_dir().join(format!("seqp-slotexit-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let slots = AgentSlots::new(1);
    let depth = MAX_DEPTH as u32;
    let slot = slots.try_acquire(depth).expect("the one slot");
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: home.clone(),
        env: vec![(
            "CLAUDE_CONFIG_DIR".to_string(),
            home.to_string_lossy().into_owned(),
        )]
        .into(),
    };
    let mut spec = SessionSpec::new(bin("fake-claude-dies"), account);
    spec.cwd = home.clone();
    spec.keepalive.push(Arc::new(slot));
    let mut first: Box<dyn Session> = seq_providers::open(spec).await.unwrap();
    first.prompt("hi").await.unwrap();
    // The CLI exits after one line; read until its Exit so the death has been seen.
    let saw_exit = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(e) = first.events().recv().await {
            if matches!(e, AgentEvent::Exit { .. }) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(saw_exit, "the fake CLI exits");
    // The handle stays alive; the next turn still gets the slot.
    let next = tokio::time::timeout(Duration::from_secs(5), slots.acquire(2, depth)).await;
    let held_after = slots.running();
    drop(first);
    let _ = std::fs::remove_dir_all(&home);
    let next = next.expect("the exited CLI's slot is free while its handle lives");
    assert_eq!(held_after, 1, "only the next turn holds a slot");
    drop(next);
    assert_eq!(
        slots.running(),
        0,
        "dropping the old handle frees nothing twice"
    );
}

/// 1091 slice A: the CLI dies while its unread output fills every queue ahead of its Exit, so the forwarder can never
/// take that Exit. The handle is kept; the death probe still frees its slot for the next acquire.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dead_cli_whose_exit_is_trapped_behind_unread_output_is_reaped() {
    let dir = std::env::temp_dir().join(format!("seqp-reap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let slots = AgentSlots::new(1);
    let mut first = open_waiting(&slots, &dir.join("first"), 1).await;
    assert_eq!(slots.running(), 1, "precondition: the cap is full");
    first.prompt("spam 16800").await.unwrap();
    // Read only enough that the fake can finish writing; what stays unread still fills the forwarder ahead of Exit.
    for _ in 0..100 {
        tokio::time::timeout(Duration::from_secs(5), first.events().recv())
            .await
            .expect("an unread-output event within 5 s")
            .expect("the session channel stays open");
    }
    let next =
        tokio::time::timeout(Duration::from_secs(10), slots.acquire(2, MAX_DEPTH as u32)).await;
    let held = slots.running();
    drop(first);
    let _ = std::fs::remove_dir_all(&dir);
    let next = next.expect("the dead CLI's slot is reaped while its handle lives");
    assert_eq!(held, 1, "only the next claim is counted");
    drop(next);
    assert_eq!(slots.running(), 0, "the reaped claim frees nothing twice");
}

/// Open a fake-claude-rev session in `home` on `slots`, waiting for a slot like a turn does (thread `thread`).
async fn open_waiting(
    slots: &Arc<AgentSlots>,
    home: &std::path::Path,
    thread: i64,
) -> Box<dyn Session> {
    std::fs::create_dir_all(home).unwrap();
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: home.to_path_buf(),
        env: vec![(
            "CLAUDE_CONFIG_DIR".to_string(),
            home.to_string_lossy().into_owned(),
        )]
        .into(),
    };
    let mut spec = SessionSpec::new(bin("fake-claude-rev"), account);
    spec.cwd = home.to_path_buf();
    let slot = slots.acquire(thread, MAX_DEPTH as u32).await;
    spec.keepalive.push(Arc::new(slot));
    seq_providers::open(spec).await.unwrap()
}

/// Done-when 3: the machine is full (cap 2, two sessions open); one CLI dies while both handles are kept and nobody
/// reads either session's events (a leaked session). The next open, waiting for a slot, completes in bounded time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leaked_session_whose_child_exited_frees_its_slot() {
    let dir = std::env::temp_dir().join(format!("seqp-leak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let slots = AgentSlots::new(2);
    let mut alive = open_waiting(&slots, &dir.join("alive"), 1).await;
    let mut leaked = open_waiting(&slots, &dir.join("leaked"), 2).await;
    assert_eq!(slots.running(), 2, "precondition: every slot is held");
    leaked.prompt("die").await.unwrap();
    // timeout: bounded at 10 s; the dead CLI's slot frees though its handle lives and its events are never read
    let third = tokio::time::timeout(
        Duration::from_secs(10),
        open_waiting(&slots, &dir.join("third"), 3),
    )
    .await;
    let held = slots.running();
    drop(leaked);
    // wait: a second free of the leaked slot at its drop would show within this window
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after_drop = slots.running();
    alive.close().await;
    let opened = third.is_ok();
    if let Ok(mut third) = third {
        third.close().await;
        drop(third);
    }
    drop(alive);
    // timeout: bounded at 5 s; a drop may free its slot asynchronously, and a double free would not settle at zero
    let drained = tokio::time::timeout(Duration::from_secs(5), async {
        while slots.running() != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    // wait: a late second free of any slot would show within this window
    tokio::time::sleep(Duration::from_millis(500)).await;
    let end = slots.running();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        drained.is_ok(),
        "every slot frees once all handles are gone"
    );
    assert_eq!(
        end, 0,
        "no slot is held or double freed after the last handle drops"
    );
    assert!(
        opened,
        "the next open completes while the leaked handle lives"
    );
    assert_eq!(held, 2, "the live CLI and the next one hold the two slots");
    assert_eq!(
        after_drop, 2,
        "dropping the leaked handle frees nothing twice"
    );
}
