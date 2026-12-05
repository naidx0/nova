//! Review wave 5 (Rust): failing tests that lock findings in the flows read cache (304d221..ux-w4).
use seq_shell::flows::{resolve, update, ReadCache, READS};
use sequence_core::sync::Mutex;
use serde_json::json;
use std::sync::mpsc;

/// The tests below share the app's one cache (`READS`) and a write drops every `clis_` key: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

#[cfg(windows)]
const FAKE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/fake-bins/fake-seqd-flows.cmd"
);
#[cfg(not(windows))]
const FAKE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/fake-bins/fake-seqd-flows"
);

#[test]
fn a_read_started_before_a_write_is_not_served_after_it() {
    // The Control plane polls clis_scan while `clis_update` runs. The scan started before the update finished, so it
    // saw the old install; `forget` keeps Running slots, so that pre-update answer is stored after the update's
    // invalidation and served as fresh for 60 s.
    let c = ReadCache::default();
    let c = &c;
    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    std::thread::scope(|s| {
        let scan = s.spawn(move || {
            c.call("clis_scan", "clis_scan", move || {
                started_tx.send(()).unwrap();
                go_rx.recv().unwrap();
                Ok(json!("claude 2.1.307"))
            })
        });
        started_rx.recv().unwrap();
        c.call("clis_update", "clis_update claude", || {
            Ok(json!({"status": "updated", "to": "2.1.308"}))
        })
        .unwrap();
        go_tx.send(()).unwrap();
        assert_eq!(scan.join().unwrap().unwrap(), json!("claude 2.1.307"));
    });
    let next = c
        .call("clis_scan", "clis_scan", || Ok(json!("claude 2.1.308")))
        .unwrap();
    assert_eq!(
        next,
        json!("claude 2.1.308"),
        "a scan taken before the update is served after it"
    );
}

#[test]
fn resolving_installs_drops_the_cached_scan_and_plan() {
    // `clis_resolve` removes installs, and `invalidates("clis_resolve")` names `clis_` and `accounts_`, but the
    // Tauri command calls `flows::resolve`, which never calls `READS.forget` (unlike `flows::update`). After the
    // button, the CLIs page and the resolve card keep showing both installs for up to 60 s.
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (cmd, key) in [
        ("clis_scan", "clis_scan review5-probe"),
        ("clis_resolve_plan", "clis_resolve_plan review5-probe"),
    ] {
        READS.call(cmd, key, || Ok(json!("two installs"))).unwrap();
    }
    let outcome = resolve(FAKE, &json!({"tool": "claude"}), |_, _| {}).expect("fake resolve");
    assert_eq!(outcome["status"], "updated");
    for (cmd, key) in [
        ("clis_scan", "clis_scan review5-probe"),
        ("clis_resolve_plan", "clis_resolve_plan review5-probe"),
    ] {
        let now = READS.call(cmd, key, || Ok(json!("one install"))).unwrap();
        assert_eq!(now, json!("one install"), "{cmd} is stale after resolve");
    }
}

#[test]
fn the_page_reloading_on_an_update_outcome_reads_a_fresh_scan() {
    // flows/App.tsx calls reloadCli() on clis://updated and clis://update_failed. `forward` emits that outcome line as
    // soon as seqd prints it, but `flows::update` calls `READS.forget` only after the stream ends, so the reload is
    // answered from the scan cached before the update (and, if it had expired, the new scan is Running when `forget`
    // runs, so it is kept): the page shows the old version for up to 60 s after every update.
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let key = "clis_scan review5-update";
    READS
        .call("clis_scan", key, || Ok(json!("before update")))
        .unwrap();
    let mut reloaded = None;
    let _ = update(FAKE, &json!({"tool": "claude"}), |ev, _| {
        if ev == "clis://updated" || ev == "clis://update_failed" {
            reloaded = Some(
                READS
                    .call("clis_scan", key, || Ok(json!("after update")))
                    .unwrap(),
            );
        }
    });
    assert_eq!(
        reloaded,
        Some(json!("after update")),
        "the reload on the outcome event was served the pre-update scan"
    );
}
