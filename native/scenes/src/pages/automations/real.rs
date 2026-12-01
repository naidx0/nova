//! Automations on the person's control plane: every project's `automation` items with their run history, written
//! back with `control_put`, `control_toggle`, `control_delete` and `automation_run_now`. The page's richer fields
//! (icon, pilot, sandbox, the webhook, git, email and manual details) live in the item's `data` beside core's
//! `trigger` and `prompt`, so the scheduler reads the same row.

use gpui::SharedString;
use nova_data::seq_shell::project_key;
use nova_data::sequence_core::scheduler::AutomationRun;
use nova_data::serde_json::{json, Value};
use nova_data::{jiff, seq_shell};

use super::data::{
    Automation, Email, Git, Group, Manual, Model, Repeat, Run, RunStatus, Runner, Schedule, Step, Trigger, PICKER_ICONS, TIME_ZONES,
};
use crate::pages::home::backend::{mate_of, stamp, Back};
use crate::pages::home::platform::this_device;

/// The agent CLI an automation runs on for a model the page offers.
pub fn agent_of(m: Model) -> &'static str {
    match m {
        Model::Gpt51Codex => "codex",
        Model::Composer2 => "cursor",
        Model::Sonnet45 => "claude",
    }
}

/// The model the page shows for an agent CLI.
pub fn model_of(agent: &str) -> Model {
    match agent {
        "codex" => Model::Gpt51Codex,
        "cursor" => Model::Composer2,
        _ => Model::Sonnet45,
    }
}

/// The time zone select's city for this computer's zone, else UTC.
pub fn local_city() -> String {
    let id = jiff::tz::TimeZone::system().iana_name().unwrap_or("UTC").to_string();
    TIME_ZONES.iter().find(|(_, z)| *z == id).map(|(c, _)| c.to_string()).unwrap_or_else(|| "UTC".into())
}

/// The IANA zone behind a city of the time zone select ("New York" is "America/New_York").
pub fn iana(city: &str) -> Option<&'static str> {
    TIME_ZONES.iter().find(|(c, _)| *c == city).map(|(_, z)| *z)
}

/// A sandbox as the pickers name it: core's `local` (this computer) is "This PC" or "This Mac".
fn place(s: &str) -> String {
    match s {
        nova_data::sequence_core::sandboxes::LOCAL => this_device().to_string(),
        _ => s.to_string(),
    }
}

/// What the store's lists hold for the page: automations, who can run one, where, and where results go.
pub struct Loaded {
    pub items: Vec<Automation>,
    pub runners: Vec<Runner>,
    pub sandboxes: Vec<SharedString>,
    pub channels: Vec<SharedString>,
    /// The person's projects that are Git repositories (what a git trigger can watch).
    pub repos: Vec<String>,
    /// The project a new automation belongs to: the newest project (`None`: the app's default folder).
    pub project: Option<String>,
}

/// Where a new automation goes: the given project, else the app's default folder (Documents/Agent Work).
pub fn project_for_new(project: &Option<String>) -> String {
    project.clone().or_else(nova_data::default_folder).unwrap_or_else(|| project_key(None))
}

/// The folders that hold automations: the person's projects, the ones the scheduler runs, and this app's own.
fn projects_with(b: &Back, listed: &[nova_data::sequence_core::store::ProjectRow]) -> Vec<String> {
    let mut out: Vec<String> = listed.iter().map(|p| p.path.clone()).collect();
    if let Ok(rows) = b.api.ui_store().lock().unwrap().scheduled_automations() {
        out.extend(rows.into_iter().map(|(p, _)| p));
    }
    out.push(project_key(None));
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| !p.is_empty() && seen.insert(p.clone()));
    out
}

fn icon_of(name: &str) -> &'static str {
    PICKER_ICONS.iter().map(|(n, _)| *n).find(|n| *n == name).unwrap_or("automations")
}

/// The UI index of core's weekday (0 is Sunday there, Monday here).
fn ui_day(core: u64) -> usize {
    ((core + 6) % 7) as usize
}

/// Core's trigger as the page's: a schedule (with the days and zone the page stored, when it did), manual, git (the
/// scheduler fires it when the repository's refs move), or webhook and email, which nothing here receives yet.
pub fn trigger(data: &Value) -> Trigger {
    let t = &data["trigger"];
    let s = |k: &str| t[k].as_str().unwrap_or_default().to_string();
    match t["kind"].as_str().unwrap_or("manual") {
        "schedule" => {
            let time = t["time"].as_str().unwrap_or("09:00").to_string();
            let zone = t["tz"].as_str().and_then(|z| TIME_ZONES.iter().find(|(_, id)| *id == z)).map(|(c, _)| c.to_string());
            let tz = zone.or_else(|| data["tz"].as_str().map(str::to_string)).unwrap_or_else(local_city);
            let mut days = [true; 7];
            let repeat = match t["freq"].as_str().unwrap_or("daily") {
                "hourly" => Repeat::Hourly,
                "weekdays" => {
                    days = [true, true, true, true, true, false, false];
                    Repeat::Daily
                }
                "weekly" => {
                    days = [false; 7];
                    days[ui_day(t["day"].as_u64().unwrap_or(1))] = true;
                    Repeat::Weekly
                }
                _ => Repeat::Daily,
            };
            Trigger::Schedule(Schedule { repeat, time, days, tz })
        }
        "webhook" => Trigger::Webhook(super::data::Webhook {
            path: s("path"),
            url: s("url"),
            secret: String::new(),
            filter: s("filter"),
            last_event: None,
        }),
        "git" => {
            let mut events = [false; 4];
            for (i, on) in t["events"].as_array().into_iter().flatten().enumerate().take(4) {
                events[i] = on.as_bool().unwrap_or(false);
            }
            Trigger::Git(Git { repo: s("repo"), events, branches: s("branches") })
        }
        "email" => Trigger::Email(Email { address: s("address"), from: s("from"), subject_has: s("subject_has"), reply_as: s("reply_as") }),
        _ => {
            let m = &data["manual"];
            let mut from = [true, true, false];
            for (i, on) in m["from"].as_array().into_iter().flatten().enumerate().take(3) {
                from[i] = on.as_bool().unwrap_or(false);
            }
            Trigger::Manual(Manual { from, ask_input: m["ask_input"] == true, input_label: m["input_label"].as_str().unwrap_or_default().to_string() })
        }
    }
}

/// The page's trigger as the store keeps it: core's `trigger` (what the scheduler fires) and the page's own keys.
/// A schedule on a set of days the scheduler cannot fire (not every day, the weekdays or one day) is refused.
pub fn store_trigger(t: &Trigger) -> Result<(Value, Value), String> {
    Ok(match t {
        Trigger::Schedule(s) => {
            let on: Vec<usize> = (0..7).filter(|&i| s.days[i]).collect();
            let core = match (s.repeat, on.as_slice()) {
                (Repeat::Hourly, _) => json!({ "kind": "schedule", "freq": "hourly", "time": s.time }),
                (_, all) if all.len() == 7 => json!({ "kind": "schedule", "freq": "daily", "time": s.time }),
                (_, [0, 1, 2, 3, 4]) => json!({ "kind": "schedule", "freq": "weekdays", "time": s.time }),
                (_, [d]) => json!({ "kind": "schedule", "freq": "weekly", "time": s.time, "day": (d + 1) % 7 }),
                _ => return Err("Pick every day, the weekdays or one day.".into()),
            };
            // The zone rides in core's trigger, so the scheduler fires at that city's wall time.
            let mut core = core;
            if let Some(z) = iana(&s.tz) {
                core["tz"] = json!(z);
            }
            (core, json!({ "tz": s.tz }))
        }
        Trigger::Webhook(w) => (json!({ "kind": "webhook", "path": w.path, "url": w.url, "filter": w.filter }), json!({})),
        Trigger::Git(g) => (json!({ "kind": "git", "repo": g.repo, "events": g.events, "branches": g.branches }), json!({})),
        Trigger::Email(e) => {
            (json!({ "kind": "email", "address": e.address, "from": e.from, "subject_has": e.subject_has, "reply_as": e.reply_as }), json!({}))
        }
        Trigger::Manual(m) => (json!({ "kind": "manual" }), json!({ "manual": { "from": m.from, "ask_input": m.ask_input, "input_label": m.input_label } })),
    })
}

fn run(r: &AutomationRun, model: Model, now: i64) -> Run {
    let status = match r.status.as_str() {
        "completed" => RunStatus::Passed,
        "failed" | "stopped" | "skipped" => RunStatus::Failed,
        _ => RunStatus::Running,
    };
    let word = match r.status.as_str() {
        "completed" => "Done",
        "failed" => "Failed",
        "stopped" => "Stopped",
        "skipped" => "Skipped",
        "queued" => "Queued",
        "late" => "Running late",
        _ => "Running",
    };
    let when = stamp(r.started_at.max(r.scheduled_at), now);
    let by_hand = r.occurrence_id.starts_with("manual:");
    let by_git = r.occurrence_id.starts_with("git:");
    let start = if by_hand {
        "Started by hand"
    } else if by_git {
        "Started by a git change"
    } else {
        "Started by schedule"
    };
    let clock = |ms: i64| nova_data::local_time(ms).map(|t| nova_kit::platform::clock(t.3, t.4)).unwrap_or_default();
    let icon = if by_hand { "play" } else if by_git { "git-branch" } else { "clock" };
    let mut steps = vec![Step { icon, text: start.into(), at: clock(r.started_at), warn: false }];
    let duration = r.ended_at.map(|e| nova_kit::platform::duration(((e - r.started_at).max(0) / 1000) as u32)).unwrap_or_default();
    if let Some(end) = r.ended_at {
        let ok = status == RunStatus::Passed;
        let text = if r.note.is_empty() { word.to_string() } else { r.note.clone() };
        steps.push(Step { icon: if ok { "check" } else { "alert-circle" }, text, at: clock(end), warn: !ok });
    }
    Run {
        when: when.clone(),
        title: when,
        status,
        result: if r.note.is_empty() || status == RunStatus::Passed { word.into() } else { r.note.clone() },
        duration,
        cost: String::new(),
        tokens: 0,
        model,
        steps,
        summary: r.note.clone(),
        thread: r.thread_id,
        at: r.started_at.max(r.scheduled_at),
    }
}

/// The list's last-run text: running, when it last ran, or that it has not.
fn last(enabled: bool, runs: &[Run]) -> String {
    match runs.first() {
        _ if !enabled => "Paused".into(),
        None => "Not run yet".into(),
        Some(r) if r.status == RunStatus::Running => r.result.clone(),
        Some(r) if r.status == RunStatus::Failed => format!("Failed {}", r.when.trim_start_matches("Today ")),
        Some(r) => format!("Ran {}", r.when.trim_start_matches("Today ")),
    }
}

/// Everything the page reads, from the store.
pub fn load(b: &Back) -> Result<Loaded, String> {
    let now = nova_data::now_ms();
    let roster: Vec<_> = b.api.teammates_list(None).unwrap_or_default().into_iter().filter(|t| t.device.is_none()).collect();
    let listed = b.api.projects_list().unwrap_or_default();
    let mut items = Vec::new();
    for project in projects_with(b, &listed) {
        for it in b.api.control_list("automation".into(), Some(project.clone()))? {
            let d = &it.data;
            let model = model_of(&it.agent);
            let runner = match d["pilot"].as_str().and_then(|id| roster.iter().find(|t| t.id == id)) {
                Some(t) => Runner::Mate(mate_of(t)),
                None => Runner::Model(model),
            };
            let trigger = trigger(d);
            let group = if d["group"] == "briefs" { Group::Briefs } else { Group::of(trigger.kind()) };
            let runs: Vec<Run> =
                b.api.automation_runs(Some(project.clone()), Some(it.id.clone())).unwrap_or_default().iter().map(|r| run(r, model, now)).collect();
            items.push(Automation {
                id: it.id.clone(),
                name: it.name.clone(),
                icon: icon_of(d["icon"].as_str().unwrap_or("")),
                group,
                trigger,
                runner,
                agent: model,
                prompt: d["prompt"].as_str().unwrap_or_default().to_string(),
                sandbox: d["sandbox"].as_str().map(place).unwrap_or_else(|| this_device().to_string()),
                post_to: d["post_to"].as_str().unwrap_or_default().to_string(),
                enabled: it.enabled,
                last: last(it.enabled, &runs),
                runs_total: runs.len() as u32,
                runs,
                project: project.clone(),
                stored: it.data.clone(),
            });
        }
    }
    let mut runners: Vec<Runner> = roster.iter().map(|t| Runner::Mate(mate_of(t))).collect();
    runners.extend(Model::ALL.iter().map(|m| Runner::Model(*m)));
    let mut sandboxes: Vec<SharedString> = vec![this_device().into()];
    let defaults = b.api.pilot_defaults_get().ok().and_then(|d| d.sandbox);
    for s in roster.iter().filter_map(|t| t.pilot.sandbox.clone()).chain(defaults).map(|s| place(&s)) {
        if !sandboxes.iter().any(|x| x.as_ref() == s) {
            sandboxes.push(s.into());
        }
    }
    let channels = b
        .api
        .list_threads()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.parent_id.is_none() && !t.archived && t.kind == "chat")
        .map(|t| SharedString::from(t.title))
        .collect();
    let repos = b.api.automation_repos().unwrap_or_default();
    let project = listed.into_iter().next().map(|p| p.path);
    Ok(Loaded { items, runners, sandboxes, channels, repos, project })
}

/// The control item for `a`, ready for `control_put`: core's name, agent, trigger and prompt, and the page's keys.
pub fn item(a: &Automation) -> Result<Value, String> {
    let (core_trigger, extra) = store_trigger(&a.trigger)?;
    let mut data = if a.stored.is_object() { a.stored.clone() } else { json!({}) };
    let (agent, pilot) = match &a.runner {
        Runner::Mate(m) => (Value::Null, json!(m.id.to_string())),
        Runner::Model(m) => (json!(agent_of(*m)), Value::Null),
        Runner::Pilot(m) => (json!("claude"), json!(m.preset_id().unwrap_or_default())),
    };
    let o = data.as_object_mut().expect("an object");
    o.insert("trigger".into(), core_trigger);
    o.insert("prompt".into(), json!(a.prompt));
    o.insert("icon".into(), json!(a.icon));
    o.insert("sandbox".into(), json!(a.sandbox));
    o.insert("post_to".into(), json!(a.post_to));
    o.insert("pilot".into(), pilot);
    if a.group == Group::Briefs {
        o.insert("group".into(), json!("briefs"));
    }
    for (k, v) in extra.as_object().into_iter().flatten() {
        o.insert(k.clone(), v.clone());
    }
    Ok(json!({ "id": a.id, "kind": "automation", "name": a.name, "detail": a.trigger.summary(), "agent": agent, "enabled": a.enabled, "data": data }))
}

/// Saves `a` (an empty id creates it) in its project; returns its id.
pub fn put(b: &Back, a: &Automation, roster_agent: Option<String>) -> Result<String, String> {
    let mut v = item(a)?;
    if v["agent"].is_null() {
        v["agent"] = json!(roster_agent.unwrap_or_else(|| "claude".into()));
    }
    let it = nova_data::serde_json::from_value(v).map_err(|e| e.to_string())?;
    b.api.control_put(it, Some(a.project.clone())).map(|it| it.id)
}

/// The agent a pilot runs on.
pub fn pilot_agent(b: &Back, id: &str) -> Option<String> {
    b.api.teammates_list(None).ok()?.into_iter().find(|t| t.id == id).map(|t| t.agent)
}

/// Run now through the store's scheduler (the same claim a schedule takes).
pub fn run_now(b: &Back, a: &Automation) -> Result<(), String> {
    b.api.automation_run_now(a.id.clone(), Some(a.project.clone())).map(drop)
}

pub fn set_enabled(b: &Back, a: &Automation, on: bool) -> Result<(), String> {
    match b.api.control_toggle(a.id.clone(), on, Some(a.project.clone()))? {
        true => Ok(()),
        false => Err("That routine no longer exists.".into()),
    }
}

pub fn delete(b: &Back, a: &Automation) -> Result<(), String> {
    b.api.control_delete(a.id.clone(), Some(a.project.clone())).map(drop)
}

/// Whether the scheduler runs in this app (Run now needs it).
pub fn scheduler_active() -> bool {
    seq_shell::Api::automation_scheduler_status()["state"] == "active"
}

/// The refusal a write came back with, for a toast.
pub fn say(e: impl Into<String>) -> String {
    let e = e.into();
    if e.is_empty() {
        "That did not work.".into()
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_round_trip_through_cores_trigger() {
        let cases = [
            Schedule::daily("09:00", false),
            Schedule::daily("07:30", true),
            Schedule::weekly(0, "09:00"),
            Schedule::weekly(6, "18:00"),
            Schedule { repeat: Repeat::Hourly, ..Schedule::daily("00:15", false) },
        ];
        for s in cases {
            let (core, extra) = store_trigger(&Trigger::Schedule(s.clone())).unwrap();
            let mut data = json!({ "trigger": core });
            data["tz"] = extra["tz"].clone();
            assert_eq!(trigger(&data), Trigger::Schedule(s.clone()), "{s:?}");
        }
        let (core, _) = store_trigger(&Trigger::Schedule(Schedule::weekly(0, "09:00"))).unwrap();
        assert_eq!(core["day"], 1, "Monday is core's day 1");
        let mut odd = Schedule::daily("09:00", false);
        odd.days = [true, false, true, false, true, false, false];
        assert!(store_trigger(&Trigger::Schedule(odd)).is_err(), "the scheduler fires no other set of days");
    }

    #[test]
    fn the_pages_own_triggers_keep_their_details() {
        let g = Trigger::Git(Git { repo: "acme/site".into(), events: [true, false, true, false], branches: "main".into() });
        let e = Trigger::Email(Email { address: "help@example.com".into(), from: "Anyone".into(), subject_has: "refund".into(), reply_as: "Send".into() });
        let m = Trigger::Manual(Manual { from: [true, false, true], ask_input: true, input_label: "Which page?".into() });
        for t in [g, e, m] {
            let (core, extra) = store_trigger(&t).unwrap();
            let mut data = extra.clone();
            data["trigger"] = core;
            assert_eq!(trigger(&data), t);
        }
    }

    #[test]
    fn agents_and_models_map_both_ways() {
        for m in Model::ALL {
            assert_eq!(model_of(agent_of(m)), m);
        }
    }
}
