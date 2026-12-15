//! What the UI's store reads cost on a 200-thread store file (WAL, a writer and the UI's reader, as the app runs).
//! Wall clock on the calling thread, which stands in for the window's: say the machine's load with any number quoted.
//! Prints one `STORE` line per measure:
//!   cargo nextest run --locked -p seq-shell --test shell_suite -E 'test(store_reads_bench)' --no-capture
use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

const THREADS: usize = 200;
const MESSAGES: usize = 40;
const PILOTS: usize = 6;
const ROUNDS: usize = 30;

fn seeded(dir: &std::path::Path) -> (Arc<Api>, i64) {
    let db = dir.join("sequence.db");
    let store = Store::open(&db).unwrap();
    let mut open = 0;
    for i in 0..THREADS {
        let kind = if i % 20 == 0 { "project" } else { "chat" };
        let id = store
            .create_thread_as(&format!("Thread {i}"), "claude", None, kind, None)
            .unwrap();
        for m in 0..MESSAGES {
            let role = if m % 2 == 0 { "user" } else { "assistant" };
            store
                .add_message(id, role, "text", &format!("Message {m} of thread {i}"))
                .unwrap();
        }
        if i % 10 == 0 {
            store
                .set_thread_settled(id, true, 1_000 + i as i64)
                .unwrap();
        }
        open = id;
    }
    for p in 0..PILOTS {
        let m: Teammate = serde_json::from_value(serde_json::json!({
            "id": format!("pilot{p}"), "name": format!("Pilot {p}"), "agent": "claude"
        }))
        .unwrap();
        store.put_teammate(&m).unwrap();
    }
    let (hub, _) = ApprovalHub::new(Mode::Ask);
    let api = Arc::new(Api {
        store: Arc::new(Mutex::new(store)),
        trace_db_path: Some(db),
        hub,
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    for p in 0..PILOTS {
        let dm = api.teammate_dm(format!("pilot{p}"), None).unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .add_message(dm, "assistant", "text", "Ready")
            .unwrap();
    }
    (api, open)
}

fn stats(what: &str, mut us: Vec<f64>) -> f64 {
    us.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = us[us.len() / 2];
    println!(
        "STORE {what} threads={THREADS} rounds={} median_us={median:.0} worst_us={:.0}",
        us.len(),
        us[us.len() - 1]
    );
    median
}

fn time<T>(f: impl FnOnce() -> T) -> f64 {
    let t = Instant::now();
    std::hint::black_box(f());
    t.elapsed().as_secs_f64() * 1e6
}

/// The reads one thread open makes before it draws (chat `Real::thread` and its first page): the row, the
/// last page of messages, the roster and the chat's members.
fn open_thread(api: &Api, id: i64) -> usize {
    api.store_reads()
        .read(move |s| {
            let th = s.thread(id).ok().flatten();
            let rows = s.messages(id, 0, 200).unwrap_or_default();
            let mates = s.teammates().unwrap_or_default();
            let members = s
                .chat_members(&sequence_core::groupchat::chat_id_of(id))
                .unwrap_or_default();
            th.map_or(0, |_| 1) + rows.len() + mates.len() + members.len()
        })
        .unwrap()
}

#[test]
fn store_reads_bench() {
    let dir = tempfile::tempdir().unwrap();
    let (api, open) = seeded(dir.path());
    // First read opens the reader and builds once.
    let first = time(|| api.sidebar_summary_snapshot());
    println!("STORE sidebar_first threads={THREADS} us={first:.0}");

    let clean: Vec<f64> = (0..ROUNDS)
        .map(|_| time(|| api.sidebar_summary_snapshot()))
        .collect();
    let clean = stats("sidebar_unchanged", clean);

    let mut dirty = Vec::new();
    for r in 0..ROUNDS {
        api.store
            .lock()
            .unwrap()
            .add_message(open, "user", "text", &format!("write {r}"))
            .unwrap();
        dirty.push(time(|| api.sidebar_summary_snapshot()));
    }
    let dirty = stats("sidebar_after_write", dirty);

    // As the app runs: a write that fires the store's change hook (here a read mark) tells the read owner, which
    // rebuilds before the window asks a frame later. A message write fires no hook, so its next ask rebuilds.
    api.watch_chat_changes();
    let mut message = Vec::new();
    let mut hooked = Vec::new();
    for r in 0..ROUNDS {
        let said = api
            .store
            .lock()
            .unwrap()
            .add_message(open, "assistant", "text", &format!("said {r}"))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        message.push(time(|| api.sidebar_summary_snapshot()));
        api.thread_mark_seen(open, Some(said)).unwrap();
        // A frame later on a fast machine; here, long enough for this machine's own rebuild (three times its median)
        // to finish ahead, so a slow debug build does not read the tail of a rebuild as a missed hook.
        std::thread::sleep(
            std::time::Duration::from_millis(30)
                .max(std::time::Duration::from_micros((dirty * 3.0) as u64)),
        );
        hooked.push(time(|| api.sidebar_summary_snapshot()));
    }
    stats("sidebar_next_frame_after_message_write", message);
    let hooked = stats("sidebar_next_frame_after_hooked_write", hooked);

    let opens: Vec<f64> = (0..ROUNDS)
        .map(|_| time(|| open_thread(&api, open)))
        .collect();
    let opened = stats("thread_open_reads", opens);

    let details: Vec<f64> = (0..ROUNDS)
        .map(|_| time(|| api.v2_thread_detail(open.to_string()).unwrap()))
        .collect();
    stats("v2_thread_detail", details);
    let limits: Vec<f64> = (0..ROUNDS).map(|_| time(|| api.plan_limits())).collect();
    stats("plan_limits_part_of_detail", limits);

    // Budgets the app keeps (AGENTS.md): a summary under 100 ms; an unchanged sidebar is a frame's worth or less.
    assert!(
        dirty < 100_000.0,
        "a sidebar rebuild over {THREADS} threads took {dirty:.0} us"
    );
    assert!(
        clean < 1_000.0,
        "an unchanged sidebar took {clean:.0} us: it is the kept snapshot"
    );
    assert!(
        hooked < 1_000.0,
        "a write the hook told of was not built ahead: {hooked:.0} us"
    );
    assert!(
        opened < 100_000.0,
        "a thread open's reads took {opened:.0} us"
    );
}
