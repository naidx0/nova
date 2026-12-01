//! The automation scheduler, in its own test process. `start_services` starts it once per process (it holds the
//! store's `automation-scheduler.lock` and ticks the first store that asked), so a second boot's `start_services` in
//! the same process schedules nothing. In the lib test binary another test's `start_services` won that race about
//! half the time and this test then waited out its cap with no run. Keep this the only test here.

use nova_data::sequence_core::control::ControlItem;
use nova_data::testing::{fake_clis, isolate, TestDir};
use nova_data::{boot, now_ms, start_services, Paths};

#[test]
fn a_due_automation_runs_on_a_fake_cli_once_the_services_start() {
    isolate();
    let root = TestDir::new(format!("nova-data-automation-{}", std::process::id()));
    let paths = Paths::under(&root);
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&paths.store).unwrap();
    // A one-off automation is due once its time has passed, and only if that time is after it was made.
    let store = nova_data::sequence_core::Store::open(&paths.store.join("sequence.db")).unwrap();
    let mut item = ControlItem {
        id: "digest".into(),
        kind: "automation".into(),
        name: "Morning digest".into(),
        detail: String::new(),
        agent: "claude".into(),
        enabled: true,
        data: nova_data::serde_json::json!({ "trigger": { "kind": "manual" }, "prompt": "Summarise the inbox" }),
        created_at: 0,
        updated_at: 0,
    };
    let made = store.control_put(&project.to_string_lossy(), &item).unwrap().created_at;
    item.data["trigger"] = nova_data::serde_json::json!({ "kind": "once", "at": made + 1 });
    store.control_put(&project.to_string_lossy(), &item).unwrap();
    drop(store);
    while now_ms() <= made + 1 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let booted = boot(paths, Some(Box::new(fake_clis))).unwrap();
    start_services(&booted, false);
    let started = std::time::Instant::now();
    let mut heard = Vec::new();
    let done = loop {
        match booted.events.try_recv() {
            Ok((topic, p)) if topic == "automation://run" && p["status"] != "running" => break p,
            Ok((topic, p)) => heard.push(format!("{topic} {p}")),
            Err(_) if started.elapsed() > std::time::Duration::from_secs(60) => {
                let runs = booted.api.store.lock().unwrap().automation_runs(&project.to_string_lossy(), None, 10);
                let hosted = heard.iter().any(|h| h.starts_with("automation://scheduler"));
                panic!("the due automation did not finish: {runs:?}, scheduler started for this store: {hosted}, heard: {heard:#?}")
            }
            // wait: the fake CLI is its own process.
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    assert_eq!(done["status"], "completed", "{done}");
    let thread = done["thread_id"].as_i64().unwrap();
    let store = booted.api.store.lock().unwrap();
    assert_eq!(store.thread(thread).unwrap().unwrap().status, "done");
    let said: String = store.messages(thread, 0, 100).unwrap().into_iter().filter(|m| m.role != "user").map(|m| m.body).collect();
    assert!(said.contains("Summarise the inbox"), "the fake agent answered the automation's prompt: {said}");
}
