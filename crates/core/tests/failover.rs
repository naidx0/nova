//! Failover settings and handoff context: the per-project switch is off by default and stored per
//! project; the next agent's prompt carries history, the partial reply and a continue note.
use sequence_core::context::{pack, pack_handoff, pack_handoff_at};
use sequence_core::{AgentEvent, Store};

#[test]
fn failover_is_off_by_default_and_stored_per_project() {
    let s = Store::memory_db().unwrap();
    assert!(!s.failover_enabled("C:/work/a").unwrap(), "default off");
    s.set_failover("C:/work/a", true).unwrap();
    assert!(s.failover_enabled("C:/work/a").unwrap());
    assert!(
        !s.failover_enabled("C:/work/b").unwrap(),
        "another project is unaffected"
    );
    s.set_failover("C:/work/a", false).unwrap();
    assert!(!s.failover_enabled("C:/work/a").unwrap());
}

/// The app's one switch (Settings, Agents): a project nobody answered for follows it, and flipping it carries every
/// project along, so the switch says what happens everywhere.
#[test]
fn the_apps_switch_is_what_every_project_follows() {
    let s = Store::memory_db().unwrap();
    assert!(!s.failover_default().unwrap(), "off until turned on");
    s.set_failover("C:/work/own", false).unwrap();
    s.set_failover_default(true).unwrap();
    assert!(s.failover_default().unwrap());
    assert!(
        s.failover_enabled("C:/work/new").unwrap(),
        "a project with no answer follows the switch"
    );
    assert!(
        s.failover_enabled("C:/work/own").unwrap(),
        "a project that had its own answer takes the switch's"
    );
    s.set_failover("C:/work/own", false).unwrap();
    assert!(
        !s.failover_enabled("C:/work/own").unwrap(),
        "one project can still differ afterwards"
    );
    assert!(s.failover_enabled("C:/work/new").unwrap());
    s.set_failover("C:/work/own", true).unwrap();
    s.set_failover_default(false).unwrap();
    assert!(
        !s.failover_enabled("C:/work/own").unwrap(),
        "off is off everywhere"
    );
    assert!(!s.failover_enabled("C:/work/new").unwrap());
}

/// Settings > Usage > Continuity: a turn a plan limit ends runs again at the reset unless the person turned that off.
#[test]
fn auto_resume_on_reset_is_on_until_turned_off() {
    let s = Store::memory_db().unwrap();
    assert!(s.auto_resume().unwrap(), "on by default");
    s.set_auto_resume(false).unwrap();
    assert!(!s.auto_resume().unwrap());
    s.set_auto_resume(true).unwrap();
    assert!(s.auto_resume().unwrap());
}

/// The app's backup order for a failover: unset is detection order; kinds are trimmed, lower-cased and kept once.
#[test]
fn the_apps_backup_order_is_empty_until_set_and_cleaned() {
    let s = Store::memory_db().unwrap();
    assert!(s.failover_backups().unwrap().is_empty());
    let o = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    s.set_failover_backups(&o(&["Codex", " claude ", "codex", ""]))
        .unwrap();
    assert_eq!(s.failover_backups().unwrap(), o(&["codex", "claude"]));
    s.set_failover_backups(&[]).unwrap();
    assert!(s.failover_backups().unwrap().is_empty());
}

#[test]
fn failover_order_is_unset_by_default_stored_per_project_and_clearable() {
    let s = Store::memory_db().unwrap();
    assert_eq!(s.failover_order("C:/work/a").unwrap(), None);
    let o = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    s.set_failover_order("C:/work/a", Some(&o(&["Codex", " claude ", "codex", ""])))
        .unwrap();
    assert_eq!(
        s.failover_order("C:/work/a").unwrap(),
        Some(o(&["codex", "claude"]))
    );
    assert_eq!(s.failover_order("C:/work/b").unwrap(), None);
    // The switch and the order live in one row without touching each other.
    s.set_failover("C:/work/a", true).unwrap();
    assert_eq!(
        s.failover_order("C:/work/a").unwrap(),
        Some(o(&["codex", "claude"]))
    );
    s.set_failover_order("C:/work/a", None).unwrap();
    assert_eq!(s.failover_order("C:/work/a").unwrap(), None);
    assert!(s.failover_enabled("C:/work/a").unwrap());
}

#[test]
fn a_database_from_before_the_order_gains_the_column_and_keeps_the_switch() {
    let dir = std::env::temp_dir().join(format!("seq-failover-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("s.db");
    {
        let s = Store::open(&db).unwrap();
        s.set_failover("p", true).unwrap();
    }
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("PRAGMA user_version=28;").unwrap();
    crate::common::drop_columns(&c, "project_settings", &["failover_order"]);
    drop(c);
    let s = Store::open(&db).unwrap();
    assert!(s.failover_enabled("p").unwrap());
    assert_eq!(s.failover_order("p").unwrap(), None);
    s.set_failover_order("p", Some(&["codex".to_string()]))
        .unwrap();
    assert_eq!(
        s.failover_order("p").unwrap(),
        Some(vec!["codex".to_string()])
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failover_setting_survives_reopening_the_database() {
    let dir = std::env::temp_dir().join(format!("seq-failover-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("s.db");
    Store::open(&db).unwrap().set_failover("p", true).unwrap();
    assert!(Store::open(&db).unwrap().failover_enabled("p").unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_failover_note_is_kept_in_the_thread_history() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    let ev = AgentEvent::Failover {
        from: "claude".into(),
        to: "codex".into(),
        note: "Claude hit its limit. Continuing on Codex.".into(),
    };
    s.record_event(t, "claude", "d1", &ev).unwrap();
    let m = s.messages(t, 0, 10).unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].kind, "failover");
    assert!(m[0].body.contains("Continuing on Codex"));
}

#[test]
fn a_provider_switch_is_stored_with_its_thread_and_time_and_can_be_queried() {
    let s = Store::memory_db().unwrap();
    let a = s.create_thread("a", "claude", None).unwrap();
    let b = s.create_thread("b", "claude", None).unwrap();
    for (t, reason) in [(a, "limit"), (b, "crash")] {
        let ev = AgentEvent::ProviderSwitch {
            from: "claude".into(),
            to: "codex".into(),
            reason: reason.into(),
        };
        s.record_event(t, "claude", "d1", &ev).unwrap();
    }
    let all = s.provider_switches(None).unwrap();
    assert_eq!(all.len(), 2);
    let one = s.provider_switches(Some(a)).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0]["from"], "claude");
    assert_eq!(one[0]["to"], "codex");
    assert_eq!(one[0]["reason"], "limit");
    assert_eq!(one[0]["thread_id"], a);
    assert!(one[0]["at"].as_i64().unwrap() > 0);
    assert!(one[0].get("type").is_none());
}

#[test]
fn handoff_prompt_carries_history_partial_reply_and_the_continue_note() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "earlier question")
        .unwrap();
    s.add_message(t, "agent", "text", "earlier answer").unwrap();
    s.remember("workspace", "style", "use tabs", "claude")
        .unwrap();
    let hist = s.messages(t, 0, 100).unwrap();
    let mem = s.recall("", 10).unwrap();
    let p = pack_handoff(
        &mem,
        &hist,
        "refactor the parser",
        "Claude",
        "Step 1 done.",
        24_000,
    );
    for needle in [
        "earlier question",
        "earlier answer",
        "use tabs",
        "refactor the parser",
        "Step 1 done.",
        "Claude reached its usage limit",
    ] {
        assert!(p.prompt.contains(needle), "{needle} in {}", p.prompt);
    }
    // The continue note comes last, after the partial reply.
    assert!(p.prompt.find("Step 1 done.") < p.prompt.rfind("Claude reached"));
    // Negative control: the ordinary prompt has none of the handoff content.
    let plain = pack(&mem, &hist, "refactor the parser", 24_000);
    assert!(!plain.prompt.contains("Step 1 done.") && !plain.prompt.contains("usage limit"));
    // No partial reply: no empty agent line.
    let none = pack_handoff(&mem, &hist, "refactor the parser", "Claude", "  ", 24_000);
    assert!(!none.prompt.contains("agent: \n"), "{}", none.prompt);
    // Tight budget keeps the newest and still ends with the note.
    let tight = pack_handoff(
        &mem,
        &hist,
        "refactor the parser",
        "Claude",
        "Step 1 done.",
        120,
    );
    assert!(tight.prompt.contains("Claude reached its usage limit"));
    assert!(tight.prompt.contains("Step 1 done."));
}

#[test]
fn handoff_unwraps_a_prompt_that_was_already_packed() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "earlier question")
        .unwrap();
    s.remember("workspace", "style", "use tabs", "claude")
        .unwrap();
    let hist = s.messages(t, 0, 100).unwrap();
    let mem = s.recall("", 10).unwrap();
    let packed = sequence_core::context::pack(&mem, &hist, "refactor the parser", 24_000);
    assert!(packed.prompt.contains("<memory>") && packed.prompt.contains("<history>"));
    let raw = pack_handoff(&mem, &hist, "refactor the parser", "Claude", "", 24_000);
    let again = pack_handoff(&mem, &hist, &packed.prompt, "Claude", "", 24_000);
    assert_eq!(raw.prompt, again.prompt);
    assert!(!raw.prompt.contains("  "), "stray spaces: {}", raw.prompt);
}

#[test]
fn a_provider_switch_writes_the_switch_and_the_next_prompt_names_the_log() {
    let dir = std::env::temp_dir().join(format!(
        "seq-failover-continue-{}-{}",
        std::process::id(),
        uniq()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let s = Store::open(dir.join("sequence.db")).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "refactor the parser")
        .unwrap();
    let ev = AgentEvent::Failover {
        from: "claude".into(),
        to: "codex".into(),
        note: "Claude hit its limit. Continuing on Codex.".into(),
    };
    s.record_event(t, "claude", "d1", &ev).unwrap();
    let recs = sequence_core::runlog::RunLog::at(dir.join("runlogs"))
        .read(t, 1, None)
        .unwrap();
    assert!(
        recs.iter()
            .any(|r| r.kind == sequence_core::runlog::Kind::ProviderSwitch
                && r.from.as_deref() == Some("claude")
                && r.to.as_deref() == Some("codex")),
        "{recs:?}"
    );
    let log = dir
        .join("runlogs")
        .join(format!("{t}.jsonl"))
        .to_string_lossy()
        .replace('\\', "/");
    let a = sequence_core::runlog::continue_note("Claude", Some(&log));
    let b = sequence_core::runlog::continue_note("Claude", Some(&log));
    assert_eq!(a, b);
    assert_eq!(a.matches(&log).count(), 1, "{a}");
    let hist = s.messages(t, 0, 100).unwrap();
    let p = pack_handoff_at(
        &[],
        &hist,
        "keep going",
        "Claude",
        "Step 1 done.",
        24_000,
        Some(&log),
    );
    assert!(p.prompt.contains(&log), "{}", p.prompt);
    assert!(p.prompt.contains("<continue>"), "{}", p.prompt);
    assert_eq!(p.prompt.matches(&log).count(), 1, "{}", p.prompt);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}
