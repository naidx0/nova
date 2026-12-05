//! Ticket 549: the proactive bots engine is gone; Automations is the one unattended model. A store
//! that still holds a bot (written by the retired app) never runs it again: services starts no
//! check, and the person hears once that the bots no longer run and to set them up again as
//! Automations. The seeded row is written to the `bots` table directly, the way the old engine
//! stored it.
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::Arc;

fn count(db: &std::path::Path, q: &str) -> i64 {
    rusqlite::Connection::open(db)
        .unwrap()
        .query_row(q, [], |r| r.get(0))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_holding_a_due_bot_runs_nothing_and_says_so_once() {
    let dir = std::env::temp_dir().join(format!("seq-legacy-bots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
    // A due bot the retired app left: an `once` occurrence in the past, so the old engine's first
    // pass would claim it at once.
    let def = serde_json::json!({
        "id": "pr-watch", "name": "PR watch", "home": null,
        "schedule": { "kind": "once", "at": 1 },
        "sources": ["nova:threads"],
        "budget": { "runs_per_day": 24, "facts_per_run": 20 },
        "approval": "ask", "enabled": true
    });
    let seed = rusqlite::Connection::open(&db).unwrap();
    seed.busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    seed.execute(
        "INSERT INTO bots(id,def,created_at,updated_at) VALUES('pr-watch',?1,1,1)",
        rusqlite::params![def.to_string()],
    )
    .unwrap();
    drop(seed);
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub,
        Arc::new(sequence_core::runs::RunRegistry::default()),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built.exe"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(Vec::new),
    );
    seq_shell::services::start(live.clone(), &dir, false);
    // The notice lands and nothing runs: the first signal of either settles it, within the old
    // engine's 30 s pass.
    let notes = "SELECT count(*) FROM notifications WHERE key='bots-retired'";
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if count(&db, notes) == 1 || count(&db, "SELECT count(*) FROM bot_runs") > 0 {
            break;
        }
        assert!(std::time::Instant::now() < end, "no notice and no run");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    seq_shell::services::start(live.clone(), &dir, false);
    // wait: a second start must not write the notice again, and no check may start meanwhile
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(
        count(&db, "SELECT count(*) FROM bot_runs"),
        0,
        "the bot never ran"
    );
    assert_eq!(
        count(&db, notes),
        1,
        "one notice, also after a second start"
    );
    assert_eq!(
        rusqlite::Connection::open(&db)
            .unwrap()
            .query_row::<String, _, _>(
                "SELECT title FROM notifications WHERE key='bots-retired'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        "1 bot from the earlier app no longer run. Set them up again as Automations."
    );
    let _ = std::fs::remove_dir_all(&dir);
}
