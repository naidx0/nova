//! The background update job: cache, notifications, per-tool policy, run-registry gate.
//! Pure logic (hand-built installs, in-memory Http, injected clock), so it runs on Windows too.
use seq_clis::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const T: i64 = 1_800_000_000_000;
const H: i64 = 3_600_000;

/// In-memory Http: answers from a mutable table and records every URL asked.
#[derive(Default)]
struct MemHttp {
    table: RefCell<Vec<(String, String)>>,
    asked: RefCell<Vec<String>>,
}
impl MemHttp {
    fn set_npm(&self, pkg: &str, version: &str) {
        let url = format!("http://npm/{pkg}/latest");
        let mut t = self.table.borrow_mut();
        t.retain(|(u, _)| *u != url);
        t.push((url, format!(r#"{{"version":"{version}"}}"#)));
    }
    fn asks(&self) -> usize {
        self.asked.borrow().len()
    }
}
impl Http for MemHttp {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.borrow_mut().push(url.to_string());
        self.table
            .borrow()
            .iter()
            .find(|(u, _)| u == url)
            .map(|(_, b)| b.clone())
            .ok_or_else(|| Error::Http(format!("404 {url}")))
    }
}

fn src(h: &MemHttp) -> Sources<'_> {
    Sources {
        http: h,
        registry: "http://npm",
        github: "http://gh",
    }
}

fn inst(tool: &str, version: &str) -> CliInstall {
    CliInstall {
        tool: tool.into(),
        path: format!("/u/bin/{tool}").into(),
        real_path: format!("/u/bin/{tool}").into(),
        version: Some(version.into()),
        method: Method::Native,
        shadowed_by: None,
        pinned: None,
    }
}

fn run(
    c: &Clis,
    installs: &[CliInstall],
    h: &MemHttp,
    gate: &dyn TurnGate,
    now: i64,
) -> (bool, Vec<CliEvent>) {
    let mut ev = vec![];
    let ran = c
        .tick(
            installs,
            &src(h),
            gate,
            &[],
            &UpdateOptions::default(),
            now,
            &mut |e| ev.push(e),
        )
        .unwrap();
    (ran, ev)
}

#[test]
fn latest_is_cached_one_hour_when_found_and_one_minute_when_missing() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");

    let a = c.latest_cached(&src(&h), "claude", T).unwrap().unwrap();
    assert_eq!((a.version.as_str(), a.fetched_at), ("2.1.300", T));
    assert_eq!(h.asks(), 1);
    h.set_npm("@anthropic-ai/claude-code", "2.1.301");
    let b = c
        .latest_cached(&src(&h), "claude", T + H - 1)
        .unwrap()
        .unwrap();
    assert_eq!(
        (b.version.as_str(), h.asks()),
        ("2.1.300", 1),
        "still cached"
    );
    let d = c.latest_cached(&src(&h), "claude", T + H).unwrap().unwrap();
    assert_eq!(
        (d.version.as_str(), h.asks()),
        ("2.1.301", 2),
        "expired at 1 h"
    );

    // cursor-agent has no npm package and no GitHub repo: nothing to ask, and a miss is cached.
    assert!(c
        .latest_cached(&src(&h), "cursor-agent", T)
        .unwrap()
        .is_none());
    // codex is known to both sources but neither answers: two requests, then cached as missing.
    let before = h.asks();
    assert!(c.latest_cached(&src(&h), "codex", T).unwrap().is_none());
    let after_first = h.asks();
    assert_eq!(after_first - before, 2, "npm then github");
    assert!(c
        .latest_cached(&src(&h), "codex", T + 59_999)
        .unwrap()
        .is_none());
    assert_eq!(h.asks(), after_first, "missing is cached for 1 min");
    h.set_npm("@openai/codex", "0.200.0");
    let x = c
        .latest_cached(&src(&h), "codex", T + 60_000)
        .unwrap()
        .unwrap();
    assert_eq!(x.version, "0.200.0", "missing expires at 1 min");
}

#[test]
fn update_available_fires_once_for_unpinned_tools_only() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    h.set_npm("@openai/codex", "0.200.0");
    c.pin("codex", "0.150.0", "user").unwrap();
    let installs = [inst("claude", "2.1.290"), inst("codex", "0.150.0")];

    let (ran, ev) = run(&c, &installs, &h, &Idle, T);
    assert!(ran);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(ev[0].name(), "clis://update_available");
    let CliEvent::UpdateAvailable(ch) = &ev[0] else {
        panic!("{ev:?}")
    };
    assert_eq!(
        (ch.tool.as_str(), ch.latest.as_str(), ch.current.as_deref()),
        ("claude", "2.1.300", Some("2.1.290"))
    );

    // Launch pass done: nothing runs again until 6 h have passed.
    let asks = h.asks();
    let (ran, ev) = run(&c, &installs, &h, &Idle, T + 6 * H - 1);
    assert!((ran, ev.len(), h.asks()) == (false, 0, asks));
    // At 6 h the pass runs, but the same version is not announced twice.
    let (ran, ev) = run(&c, &installs, &h, &Idle, T + 6 * H);
    assert!(ran && ev.is_empty(), "{ev:?}");
    // A newer release is announced.
    h.set_npm("@anthropic-ai/claude-code", "2.1.310");
    let (_, ev) = run(&c, &installs, &h, &Idle, T + 12 * H);
    assert_eq!(ev.len(), 1);
    // Unpinning codex makes it announceable (negative control for the pin filter).
    c.unpin("codex").unwrap();
    let (_, ev) = run(&c, &installs, &h, &Idle, T + 18 * H);
    let tools: Vec<_> = ev
        .iter()
        .map(|e| match e {
            CliEvent::UpdateAvailable(c) => c.tool.as_str(),
            _ => "?",
        })
        .collect();
    assert_eq!(tools, ["codex"]);
}

#[test]
fn up_to_date_and_shadowed_installs_stay_quiet() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    let mut shadow = inst("claude", "2.0.0");
    shadow.shadowed_by = Some("/first/claude".into());
    let (ran, ev) = run(&c, &[inst("claude", "2.1.300"), shadow], &h, &Idle, T);
    assert!(ran && ev.is_empty(), "{ev:?}");
}

#[test]
fn tool_policy_defaults_to_notify_and_off_skips_the_tool() {
    let c = Clis::memory().unwrap();
    assert_eq!(c.tool_policy("claude").unwrap(), ToolPolicy::Notify);
    c.set_tool_policy("claude", ToolPolicy::AutoWhenIdle)
        .unwrap();
    assert_eq!(c.tool_policy("claude").unwrap(), ToolPolicy::AutoWhenIdle);
    assert_eq!(
        c.tool_policy("codex").unwrap(),
        ToolPolicy::Notify,
        "per tool"
    );
    assert_eq!(
        serde_json::to_string(&ToolPolicy::AutoWhenIdle).unwrap(),
        r#""auto_when_idle""#
    );
    assert_eq!(
        serde_json::from_str::<ToolPolicy>(r#""off""#).unwrap(),
        ToolPolicy::Off
    );

    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    c.set_tool_policy("claude", ToolPolicy::Off).unwrap();
    let (ran, ev) = run(&c, &[inst("claude", "2.1.290")], &h, &Idle, T);
    assert!(ran && ev.is_empty());
    assert_eq!(h.asks(), 0, "off does not even look");
}

struct Registry(Vec<&'static str>);
impl RunRegistry for Registry {
    fn live_runs(&self) -> Vec<String> {
        self.0.iter().map(|s| s.to_string()).collect()
    }
}

#[test]
fn registry_gate_counts_live_runs_per_tool() {
    let g = RegistryGate(Registry(vec!["claude", "codex", "claude"]));
    assert_eq!((g.busy("claude"), g.running("claude")), (true, 2));
    assert_eq!((g.busy("codex"), g.running("codex")), (true, 1));
    assert_eq!((g.busy("gemini"), g.running("gemini")), (false, 0));
    assert!(!RegistryGate(Registry(vec![])).busy("claude"));
}

#[test]
fn auto_when_idle_defers_while_a_run_is_live_and_retries_next_call() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    c.set_tool_policy("claude", ToolPolicy::AutoWhenIdle)
        .unwrap();
    let installs = [inst("claude", "2.1.290")];
    let busy = RegistryGate(Registry(vec!["claude"]));

    let (ran, ev) = run(&c, &installs, &h, &busy, T);
    assert!(ran);
    assert_eq!(ev.len(), 1, "notified, nothing installed: {ev:?}");
    assert_eq!(ev[0].name(), "clis://update_available");
    // The deferred pass did not count as done, so the very next call goes again (no announce).
    let (ran, ev) = run(&c, &installs, &h, &busy, T + 1_000);
    assert!(ran && ev.is_empty(), "{ev:?}");
    // notify-only tools never defer: their pass counts as done.
    c.set_tool_policy("claude", ToolPolicy::Notify).unwrap();
    let (ran, _) = run(&c, &installs, &h, &busy, T + 2_000);
    assert!(ran);
    let (ran, _) = run(&c, &installs, &h, &busy, T + 3_000);
    assert!(!ran);
}

#[test]
fn run_loop_stops_when_asked() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    let stop = AtomicBool::new(false);
    let mut seen = vec![];
    run_loop(
        &c,
        &|| vec![inst("claude", "2.1.290")],
        &src(&h),
        &Idle,
        &[],
        &UpdateOptions::default(),
        Duration::from_millis(10),
        &stop,
        &mut |e| {
            seen.push(e.name());
            stop.store(true, Ordering::Relaxed);
        },
    )
    .unwrap();
    assert_eq!(seen, ["clis://update_available"]);
}

// ---- live-run gate depth. The installs below point at programs that do not exist, so an update
// that gets past the gate shows up as `update_failed` (the installer could not start), and one
// that is held back shows up as nothing at all. No process is ever spawned by these tests.

fn names(ev: &[CliEvent]) -> Vec<&'static str> {
    let mut v: Vec<_> = ev.iter().map(|e| e.name()).collect();
    v.dedup();
    v
}

#[test]
fn a_live_run_holds_back_every_update_policy_and_idle_lets_only_auto_through() {
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    let installs = [inst("claude", "2.1.290")];
    let busy = RegistryGate(Registry(vec!["claude"]));
    let idle = RegistryGate(Registry(vec![]));
    for (policy, live, reaches_installer) in [
        (ToolPolicy::Off, true, false),
        (ToolPolicy::Off, false, false),
        (ToolPolicy::Notify, true, false),
        (ToolPolicy::Notify, false, false),
        (ToolPolicy::AutoWhenIdle, true, false),
        // Positive control: the only combination that may start an installer.
        (ToolPolicy::AutoWhenIdle, false, true),
    ] {
        let c = Clis::memory().unwrap();
        c.set_tool_policy("claude", policy).unwrap();
        let gate: &dyn TurnGate = if live { &busy } else { &idle };
        let (_, ev) = run(&c, &installs, &h, gate, T);
        let failed = ev.iter().any(|e| e.name() == "clis://update_failed");
        assert_eq!(failed, reaches_installer, "{policy:?} live={live}: {ev:?}");
        assert!(
            c.history("claude").unwrap().is_empty() != reaches_installer,
            "{policy:?} live={live}: history records only attempted installs"
        );
    }
}

#[test]
fn a_live_run_on_one_tool_does_not_block_another_and_the_deferred_one_retries_quietly() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    h.set_npm("opencode-ai", "0.200.0");
    for t in ["claude", "opencode"] {
        c.set_tool_policy(t, ToolPolicy::AutoWhenIdle).unwrap();
    }
    let installs = [inst("claude", "2.1.290"), inst("opencode", "0.100.0")];
    let tool_of = |e: &CliEvent| match e {
        CliEvent::UpdateAvailable(x) => x.tool.clone(),
        CliEvent::UpdateFailed(o) => o.tool.clone(),
        other => panic!("{other:?}"),
    };
    let busy = RegistryGate(Registry(vec!["claude", "claude"]));
    let (ran, ev) = run(&c, &installs, &h, &busy, T);
    assert!(ran);
    let got: Vec<_> = ev
        .iter()
        .filter(|e| e.name() != "clis://update_progress")
        .map(|e| (e.name(), tool_of(e)))
        .collect();
    assert_eq!(
        got,
        [
            ("clis://update_available", "claude".to_string()),
            ("clis://update_available", "opencode".to_string()),
            ("clis://update_failed", "opencode".to_string()),
        ],
        "opencode went through its installer, claude only announced"
    );
    assert_eq!(c.history("claude").unwrap().len(), 0);
    assert_eq!(c.history("opencode").unwrap().len(), 1);
    // claude is still deferred, so the next call is another pass; it stays quiet about claude.
    let idle = RegistryGate(Registry(vec![]));
    let (ran, ev) = run(&c, &installs, &h, &idle, T + 1_000);
    assert!(ran);
    let got: Vec<_> = ev
        .iter()
        .filter(|e| e.name() != "clis://update_progress")
        .map(|e| (e.name(), tool_of(e)))
        .collect();
    assert_eq!(
        got,
        [("clis://update_failed", "claude".to_string())],
        "no second announcement, and opencode's failed installer is not run again this window"
    );
    assert_eq!(c.history("opencode").unwrap().len(), 1);
    // Everything was attempted: the pass is done until the next 6 h window.
    assert!(!run(&c, &installs, &h, &idle, T + 2_000).0);
    // The window ends: both are tried once more.
    let (ran, ev) = run(&c, &installs, &h, &idle, T + 7 * H);
    assert!(ran);
    assert_eq!(
        ev.iter()
            .filter(|e| e.name() == "clis://update_failed")
            .count(),
        2
    );
}

#[test]
fn an_installer_that_cannot_start_fails_that_tool_without_aborting_the_pass() {
    let c = Clis::memory().unwrap();
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    h.set_npm("opencode-ai", "0.200.0");
    c.set_tool_policy("claude", ToolPolicy::AutoWhenIdle)
        .unwrap();
    let installs = [inst("claude", "2.1.290"), inst("opencode", "0.100.0")];
    let (ran, ev) = run(&c, &installs, &h, &Idle, T);
    assert!(ran);
    assert_eq!(
        names(&ev),
        [
            "clis://update_available",
            "clis://update_progress",
            "clis://update_failed",
            "clis://update_available",
        ],
        "opencode is still announced after claude's installer failed"
    );
    let CliEvent::UpdateFailed(o) = ev
        .iter()
        .find(|e| e.name() == "clis://update_failed")
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(o.status, UpdateStatus::Failed);
    assert!(
        o.reason.as_deref().unwrap().contains("cannot start"),
        "{o:?}"
    );
    assert_eq!(o.fixes, ["retry", "run_manually"]);
    assert!(
        c.pinned("claude").unwrap().is_none(),
        "nothing changed, so nothing is pinned"
    );
    assert_eq!(c.history("claude").unwrap().last().unwrap().2, "failed");
    assert!(!run(&c, &installs, &h, &Idle, T + 1_000).0, "pass is done");
}

#[test]
fn a_manual_update_waits_out_a_live_run_instead_of_installing() {
    let c = Clis::memory().unwrap();
    let i = inst("claude", "2.1.290");
    let p = plan(&i, "2.1.300", vec![]);
    let opt = UpdateOptions {
        wait: Duration::from_millis(40),
        poll: Duration::from_millis(5),
    };
    let busy = RegistryGate(Registry(vec!["claude"]));
    let o = c.update(&i, &p, &busy, &[], &opt).unwrap();
    assert_eq!(o.status, UpdateStatus::Waiting, "{:?}", o.log);
    assert!(c.history("claude").unwrap().is_empty());
    // Positive control: the same call with no live run reaches the (missing) installer.
    let o = c.update(&i, &p, &Idle, &[], &opt).unwrap();
    assert_eq!(o.status, UpdateStatus::Failed, "{:?}", o.log);
}

/// The settings page reads the latest version the background check last found, never the network: nothing before the
/// first check, the found version after it at any age, and nothing for a lookup that found none.
#[test]
fn the_latest_known_version_is_read_from_the_cache_alone() {
    let c = Clis::memory().unwrap();
    assert_eq!(c.latest_known("claude").unwrap(), None, "no check yet");
    let h = MemHttp::default();
    h.set_npm("@anthropic-ai/claude-code", "2.1.300");
    c.latest_cached(&src(&h), "claude", T).unwrap();
    c.latest_cached(&src(&h), "codex", T).unwrap();
    let asked = h.asks();
    assert_eq!(
        c.latest_known("claude").unwrap().as_deref(),
        Some("2.1.300")
    );
    assert_eq!(
        c.latest_known("codex").unwrap(),
        None,
        "a lookup that found none"
    );
    assert_eq!(h.asks(), asked, "no request");
}
