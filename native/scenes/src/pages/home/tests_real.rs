//! Home on a throwaway store (nova_data::testing): what the person's store holds shows, the waiting actions act on
//! it, the control settings write to it, and its events keep the page live.

use std::sync::Arc;

use gpui::TestAppContext;
use nova_data::sequence_core::teammates::{marker, Teammate};
use nova_data::sequence_core::tickets::{Status, Step};
use nova_data::serde_json::{self, json};
use nova_data::Api;

use super::backend::{back, Back};
use super::real::{self, Next, Setting};
use super::{state, HomeState, Tab};

/// The height of the stand-in menu body a probe anchors to (#1029).
const MENU_PROBE_H: f32 = 120.0;

fn boot(tag: &str, cx: &mut TestAppContext) -> (Arc<Api>, Back) {
    let booted = nova_data::testing::boot_temp(tag);
    let api = booted.api.clone();
    cx.update(|cx| nova_data::install(booted, cx));
    let b = cx.update(|cx| back(cx).expect("the app runs on its store"));
    (api, b)
}

/// Ada, a pilot working in a side thread, and a ticket of hers that needs the person.
fn seed(api: &Api, b: &Back) -> i64 {
    {
        let s = api.store.lock().unwrap();
        let ada: Teammate =
            serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap();
        s.put_teammate(&ada).unwrap();
        let tid = s.create_thread("Build the editor", "claude", None).unwrap();
        s.add_message(tid, "user", "text", "Build the editor")
            .unwrap();
        s.add_message(tid, "agent", "teammate", &marker(&ada))
            .unwrap();
        s.set_status(tid, "running").unwrap();
    }
    let t = b
        .call(
            "ticket_create",
            json!({ "title": "Fix the footer", "pilot": "ada" }),
        )
        .unwrap();
    let id = t["id"].as_i64().unwrap();
    let step = Step {
        actor: "pilot".into(),
        note: "Which footer?".into(),
        ..Step::default()
    };
    // No factory.json here: the factory's tickets are in the app store.
    api.store
        .lock()
        .unwrap()
        .move_ticket(id, Status::NeedsPerson, &step)
        .unwrap();
    id
}

#[gpui::test]
fn home_shows_the_store_and_its_actions_act_on_it(cx: &mut TestAppContext) {
    let (api, b) = boot("home-real", cx);
    seed(&api, &b);
    let s = cx.update(state);
    assert!(
        s.real,
        "the running app reads the person's store, not the sample"
    );
    assert_eq!(s.pilots.len(), 1);
    assert_eq!(s.pilots[0].who.name(), "Ada");
    assert_eq!(s.pilots[0].task.as_deref(), Some("Build the editor"));
    assert_eq!((s.overview.running, s.overview.pilots_running), (1, 1));
    assert_eq!(s.sandboxes.len(), 1, "this device");
    assert!(s.docs.is_empty() && s.asked.is_empty());
    let w = s
        .waiting
        .iter()
        .find(|w| w.title.as_ref() == "Fix the footer")
        .expect("the ticket waits on the person");
    assert_eq!(w.pilot.name(), "Ada");
    // Contract change (Nov 21 2026): a ticket names its project's board, else "Board"; Mission Control has no
    // sidebar row, so a row naming it pointed nowhere.
    assert_eq!(
        w.at.as_ref(),
        "Board, waiting now",
        "one plain line: where and how long"
    );
    assert!(
        w.hint
            .as_deref()
            .is_some_and(|h| h.contains("Which footer?")),
        "the store's reason is the hover detail"
    );
    let ids: Vec<&str> = w.actions.iter().map(|a| a.id.as_ref()).collect();
    assert_eq!(ids, ["open", "resume"]);

    // Open leads to the ticket; Resume moves it in the store and it joins Asked earlier.
    let id = w.id.to_string();
    let next = cx.update(|cx| real::perform(&b, &id, "open", cx)).unwrap();
    assert!(matches!(next, Next::Ticket(_)));
    assert_eq!(
        cx.update(|cx| real::perform(&b, &id, "resume", cx)),
        Ok(Next::Stay)
    );
    cx.update(real::reload);
    let s = cx.update(state);
    assert!(s
        .waiting
        .iter()
        .all(|w| w.title.as_ref() != "Fix the footer"));
    assert_eq!(
        (s.asked[0].title.as_str(), s.asked[0].answer.as_str()),
        ("Fix the footer", "Resumed")
    );
    assert!(
        cx.update(|cx| real::perform(&b, &id, "resume", cx))
            .is_err(),
        "an answered item is no longer waiting"
    );
}

/// Home's Autonomy switch writes the one store it reads: off is pilot_defaults "ask_first", on is "full_autonomy".
/// Changed contract (full autonomy never asks): it used to save the spend and install guardrails too; the guardrails
/// are the person's own list and the switch leaves them empty.
#[gpui::test]
fn the_autonomy_switch_writes_pilot_defaults_and_leaves_the_guardrails(cx: &mut TestAppContext) {
    let (api, b) = boot("home-autonomy", cx);
    for on in [false, true] {
        let mut s = cx.update(state);
        s.set_autonomy(on);
        real::save(&b, &s, Setting::Guardrails).unwrap();
        real::save(&b, &s, Setting::Pick("permissions")).unwrap();
        let p = serde_json::to_value(api.pilot_defaults_get().unwrap().permission).unwrap();
        assert_eq!(p, json!(if on { "full_autonomy" } else { "ask_first" }), "on = {on}");
        assert_eq!(b.call("guardrails_get", json!({})).unwrap()["ask_before"], json!([]), "on = {on}");
        cx.update(real::reload);
        assert_eq!(cx.update(state).autonomy(), on, "it reads back");
    }
}

/// Home's "Pilots decide" reaches a Pilot's own run on the
/// fake CLI, not only the store. A fresh profile has it on with no guardrail saved: an Ask first Pilot answers its own
/// step that asks, the run logs it and Needs you stays empty, an install included (changed contract, full autonomy
/// never asks: an install used to wait there). Off, the same step asks again; on again, it is answered again.
#[gpui::test]
fn pilots_decide_answers_a_pilots_own_approvals_installs_included(cx: &mut TestAppContext) {
    use nova_data::sequence_core::approval::{Decision, Mode, ON_ITS_OWN};
    use std::sync::Mutex;
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("home-pilots-decide");
    // The app's background work, whose hold stores a question nobody is at the run for and lists it in Needs you.
    nova_data::start_services(&booted, false);
    let api = booted.api.clone();
    // The chats' folder, inside the boot's throwaway root.
    let work = booted.paths.home.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let work = work.canonicalize().unwrap().to_string_lossy().into_owned();
    cx.update(|cx| nova_data::install(booted, cx));
    let b = cx.update(|cx| back(cx).expect("the app runs on its store"));
    let ada: Teammate = serde_json::from_value(
        json!({ "id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first", "approval": "ask" }),
    )
    .unwrap();
    api.store.lock().unwrap().put_teammate(&ada).unwrap();
    let switch = |on: bool, cx: &mut TestAppContext| {
        let mut s = cx.update(state);
        s.set_autonomy(on);
        real::save(&b, &s, Setting::Guardrails).unwrap();
        real::save(&b, &s, Setting::Pick("permissions")).unwrap();
    };
    // Needs you's row for thread `tid`: its open approval, or the chat waiting on the person.
    let mine = |id: &str, tid: i64| id.starts_with(&format!("approval:{tid}:")) || id == format!("chat:{tid}");
    // One step of Ada's, run while nobody is at it (a Pilot's own work, not a turn the person watches), in a thread of
    // its own: the question it asked (then declined), whether Needs you listed it, and the rows the run logged.
    let step = |cmd: &str, cx: &mut TestAppContext| -> (Option<String>, bool, Vec<String>) {
        let tid = api.create_thread(format!("Step {cmd}"), "claude".into(), None, Some(work.clone()), None).unwrap();
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let kept = log.clone();
        let emit: nova_data::seq_shell::Emit = Arc::new(move |ev| {
            kept.lock().unwrap().push(serde_json::to_string(&ev).unwrap_or_default());
            true
        });
        let a = api.clone();
        let (prompt, project) = (format!("tidy up\nASK Bash {cmd}"), Some(work.clone()));
        let run = nova_data::seq_shell::rt::spawn(async move {
            a.run_agent(tid, prompt, "claude".into(), Mode::Ask, None, None, project, Some(true), None, Some("ada".into()), emit).await
        });
        // The turn starts and returns; its events come until its exit.
        nova_data::seq_shell::rt::block_on(run).unwrap().unwrap();
        let ended = || log.lock().unwrap().iter().any(|r| r.contains("\"type\":\"exit\""));
        let (mut asked, mut listed) = (None, false);
        for _ in 0..1000 {
            if asked.is_none() {
                if let Some(q) = api.approvals_pending().into_iter().find(|q| q.thread_id() == Some(tid)) {
                    // The thread's waiting state is stored just after the question opens.
                    for _ in 0..300 {
                        cx.update(real::reload);
                        listed = cx.update(state).waiting.iter().any(|w| mine(&w.id, tid));
                        if listed {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    asked = Some(q.label().to_string());
                    assert!(api.respond_approval(q.id().to_string(), Decision::Deny));
                }
            }
            if ended() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let rows = log.lock().unwrap().clone();
        assert!(ended(), "the step ran to its end: {rows:?}");
        (asked, listed, rows)
    };
    let decided = |rows: &[String]| rows.iter().any(|r| r.contains(ON_ITS_OWN));

    assert!(cx.update(state).autonomy(), "a fresh profile's switch is on");
    assert_eq!(b.call("guardrails_get", json!({})).unwrap()["ask_before"], json!([]), "with no guardrail saved");
    let (asked, listed, rows) = step("touch notes.md", cx);
    assert_eq!((asked, listed), (None, false), "on: Ada answers her own step and Needs you stays empty");
    assert!(decided(&rows), "on: the run logs that Ada approved it: {rows:?}");
    let (asked, listed, rows) = step("npm install left-pad", cx);
    assert_eq!((asked, listed), (None, false), "on: an install is answered on its own too: {rows:?}");
    assert!(decided(&rows), "on: the run logs that Ada approved the install: {rows:?}");

    switch(false, cx);
    let (asked, listed, rows) = step("touch notes.md", cx);
    assert!(asked.is_some() && listed, "off: the same step asks again: {rows:?}");
    assert!(!decided(&rows), "off: Ada approved nothing: {rows:?}");

    switch(true, cx);
    let (asked, listed, rows) = step("touch notes.md", cx);
    assert_eq!((asked, listed), (None, false), "on again: Ada answers it again");
    assert!(decided(&rows), "on again: logged: {rows:?}");
}

#[gpui::test]
fn control_settings_write_to_the_store(cx: &mut TestAppContext) {
    let (_api, b) = boot("home-control", cx);
    let mut s = cx.update(state);
    assert_eq!(
        s.guardrails, [false; 5],
        "the store's default asks before none (B15)"
    );
    assert_eq!(
        s.value("permissions"),
        "Full access",
        "a fresh store starts with Full access (B15)"
    );
    assert_eq!(s.cap, super::Cap::Off);
    s.guardrails[1] = true;
    s.guardrails[3] = true;
    real::save(&b, &s, Setting::Guardrails).unwrap();
    assert_eq!(
        b.call("guardrails_get", json!({})).unwrap()["ask_before"],
        json!(["spend", "publish"])
    );
    cx.update(real::reload);
    assert_eq!(
        cx.update(state).guardrails,
        [false, true, false, true, false],
        "turned on, they read back"
    );
    s.cap = super::Cap::Custom;
    s.custom_cap = 150.0;
    real::save(&b, &s, Setting::Cap).unwrap();
    assert_eq!(
        b.call("spend_cap_get", json!({})).unwrap()["usd"],
        json!(150.0)
    );
    s.picks[super::SELECTS
        .iter()
        .position(|(m, _)| *m == "timeout")
        .unwrap()] = 4;
    real::save(&b, &s, Setting::Pick("timeout")).unwrap();
    assert_eq!(
        b.call("runtime_settings_get", json!({})).unwrap()["run_timeout_min"],
        120
    );
    s.picks[0] = crate::pages::settings::data::PILOT_PERMISSION_NAMES.iter().position(|n| *n == crate::pages::settings::data::ASK_FIRST_WORD).unwrap();
    real::save(&b, &s, Setting::Pick("permissions")).unwrap();
    cx.update(real::reload);
    let s = cx.update(state);
    assert_eq!(
        (s.guardrails, s.cap, s.custom_cap),
        ([false, true, false, true, false], super::Cap::Custom, 150.0)
    );
    assert_eq!(s.cap_text(), "Limit $150 a month");
    assert_eq!(s.value("timeout"), "2 hours");
    assert_eq!(s.value("permissions"), "Ask first");
}

#[gpui::test]
fn home_follows_the_store_live(cx: &mut TestAppContext) {
    let (api, b) = boot("home-live", cx);
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    assert!(cx.update(state).waiting.is_empty());
    let tid = {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("Pick a font", "claude", None).unwrap();
        s.set_status(tid, "waiting").unwrap();
        tid
    };
    // Nothing reads the store until an event says it changed: no polling.
    assert!(cx.update(state).waiting.is_empty());
    api.events.emit("waiting://changed", json!({}));
    cx.run_until_parked();
    let s: HomeState = cx.update(state);
    assert_eq!(s.tab, Tab::Docs, "a reload keeps the view");
    assert_eq!(s.waiting.len(), 1);
    assert_eq!(s.waiting[0].id.as_ref(), format!("chat:{tid}"));
    let _ = b;
}

#[gpui::test]
fn usage_reads_the_usage_store_when_the_view_opens(cx: &mut TestAppContext) {
    use nova_data::seq_shell::accounts::NewAccount;
    let (api, b) = boot("home-usage", cx);
    // Cost and Tokens count the usage set's accounts, as Limits does (Api::usage_events): the rows are this account's,
    // and a row read under an id no account holds (an old `default`, a removed account) counts nowhere.
    let account = api.accounts_add("cursor", "Work", NewAccount::CliSignIn).unwrap().id;
    let now = nova_data::now_ms();
    {
        let u = nova_data::seq_usage::Usage::open(
            b.data.join("usage.db"),
            nova_data::jiff::tz::TimeZone::system(),
        )
        .unwrap();
        for (i, (who, model, session, ago_days, usd)) in [
            (account.as_str(), "composer-2", "s1", 0, 2.0),
            (account.as_str(), "composer-2", "s2", 1, 1.5),
            (account.as_str(), "claude-sonnet-5-5", "s3", 2, 4.0),
            (account.as_str(), "composer-2", "s4", 40, 9.0),
            ("default", "claude-opus-5-5", "s5", 1, 100.0),
        ]
        .into_iter()
        .enumerate()
        {
            let e: nova_data::seq_usage::UsageEvent = serde_json::from_value(json!({
                "provider": "cursor", "account_id": who, "session_id": session, "model": model,
                "ts": now - ago_days * 86_400_000 - 1000, "input": 1000, "output": 500, "cache_write": 0, "cache_read": 0,
                "reasoning": 0, "cost_usd": usd, "cost_source": "log", "dedupe_key": format!("k{i}")
            }))
            .unwrap();
            u.insert(&e).unwrap();
        }
    }
    let s = cx.update(state);
    assert!(
        !s.usage_loaded && s.by_model.is_empty(),
        "the overview does not read the usage store"
    );
    cx.update(real::reload_usage);
    let s = cx.update(state);
    assert!(s.usage_loaded);
    let month = &s.series[super::data::Range::Month.index()];
    assert_eq!(month.points.len(), 30);
    assert!(
        (month.total_usd - 7.5).abs() < 1e-9,
        "the last 30 days: {}",
        month.total_usd
    );
    assert!((s.series[super::data::Range::Quarter.index()].total_usd - 16.5).abs() < 1e-9);
    let models: Vec<(&str, u32)> = s
        .by_model
        .iter()
        .map(|m| (m.model.as_ref(), m.runs))
        .collect();
    // Contract change (cost is not relevant to the person; was the most spent first, Sonnet then Composer): the most tokens first.
    assert_eq!(
        models,
        [("Composer 2", 2), ("Sonnet 5.5", 1)],
        "the most tokens first, runs are sessions"
    );
    // T82: By model follows the range: the last 7 days leave out the 40-day-old run the 90 days count.
    let rows = |r: super::data::Range| {
        s.series[r.index()]
            .models
            .iter()
            .map(|m| (m.model.to_string(), m.runs))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(super::data::Range::Week),
        [("Composer 2".to_string(), 2), ("Sonnet 5.5".to_string(), 1)]
    );
    assert_eq!(
        rows(super::data::Range::Quarter),
        [("Composer 2".to_string(), 3), ("Sonnet 5.5".to_string(), 1)]
    );
    // A change elsewhere reloads Home without reading the usage store again, and keeps what it read.
    cx.update(real::reload);
    assert!(
        (cx.update(state).series[super::data::Range::Month.index()].total_usd - 7.5).abs() < 1e-9
    );
}

/// Opening the Usage view again reads nothing while `usage.db` is unchanged; after new usage it shows the view read
/// before at once, then the new one when its read in the background is done.
///
/// Deterministic by construction: the background read is a task on the test's executor, which runs nothing until
/// `run_until_parked`, so "shows the old value until the read lands" holds between the two statements whatever the
/// machine's load; and another store's read in the same process (here on purpose, as parallel tests do) no longer evicts
/// this store's kept view (the flake: it then read again in front of the person and showed the new value at once).
#[gpui::test]
fn the_usage_view_opens_on_what_was_read_and_catches_up_behind(cx: &mut TestAppContext) {
    use nova_data::seq_shell::accounts::NewAccount;
    let (api, b) = boot("home-usage-kept", cx);
    // The usage set's account (Cost and Tokens count only its rows).
    let account = api.accounts_add("cursor", "Work", NewAccount::CliSignIn).unwrap().id;
    let now = nova_data::now_ms();
    let u = nova_data::seq_usage::Usage::open(
        b.data.join("usage.db"),
        nova_data::jiff::tz::TimeZone::system(),
    )
    .unwrap();
    let add = |key: &str, usd: f64| {
        let e: nova_data::seq_usage::UsageEvent = serde_json::from_value(json!({
            "provider": "cursor", "account_id": account, "session_id": key, "model": "composer-2", "ts": now - 60_000,
            "input": 1000, "output": 500, "cache_write": 0, "cache_read": 0, "reasoning": 0, "cost_usd": usd,
            "cost_source": "log", "dedupe_key": key
        }))
        .unwrap();
        u.insert(&e).unwrap();
    };
    add("k1", 2.0);
    let month = |cx: &mut TestAppContext| {
        cx.update(state).series[super::data::Range::Month.index()].total_usd
    };
    cx.update(state);
    cx.update(real::reload_usage);
    assert!((month(cx) - 2.0).abs() < 1e-9);
    add("k2", 3.0);
    // Another store's Usage view is read meanwhile (another test, another profile): it keeps its own view.
    let other = nova_data::testing::boot_temp("home-usage-other");
    let other = super::backend::Back {
        api: other.api.clone(),
        data: other.paths.data.clone(),
    };
    let _ = real::usage(&other, now);
    cx.update(real::reload_usage);
    assert!(
        (month(cx) - 2.0).abs() < 1e-9,
        "the view read before shows at once"
    );
    cx.run_until_parked();
    assert!(
        (month(cx) - 5.0).abs() < 1e-9,
        "then the new usage, read behind: {}",
        month(cx)
    );
    cx.update(real::reload_usage);
    assert!(
        (month(cx) - 5.0).abs() < 1e-9,
        "kept: nothing changed since"
    );
}

#[gpui::test]
fn docs_and_sandboxes_are_the_stores(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs", cx);
    let tid = {
        let s = api.store.lock().unwrap();
        let ada: Teammate = serde_json::from_value(
            json!({ "id": "ada", "name": "Ada", "agent": "claude", "sandbox": "Cloud box" }),
        )
        .unwrap();
        s.put_teammate(&ada).unwrap();
        let tid = s.create_thread("site-launch", "claude", None).unwrap();
        s.add_message(tid, "agent", "teammate", &marker(&ada))
            .unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Launch brief"),
            "markdown",
            "# Launch",
        )
        .unwrap();
        s.add_artifact(tid, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
        // The note is edited after the brief (times are whole milliseconds).
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.canvas_add("C:/work/site", "note", "Roadmap", "Q4", "", "me")
            .unwrap();
        tid
    };
    let s = cx.update(state);
    let rows: Vec<(&str, &str, String)> = s
        .docs
        .iter()
        .map(|d| (d.name.as_ref(), d.chat.as_ref(), d.by.name().to_string()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Roadmap", "site", super::ui::Who::me().name().to_string()),
            ("Launch brief", "site-launch", "Ada".to_string())
        ],
        "the person's canvas note and Ada's published brief, newest first"
    );
    assert_eq!(
        s.docs[1].target(),
        Some(nova_shell::Route::Channel(format!("t{tid}").into())),
        "a doc opens the chat it was written in"
    );
    assert_eq!(
        s.docs[0].target(),
        None,
        "a canvas note has no chat to open"
    );
    assert_eq!(super::docs::chats(&s), ["All chats", "site", "site-launch"]);
    let places: Vec<(&str, &str)> = s
        .sandboxes
        .iter()
        .map(|x| (x.name.as_ref(), x.status.as_ref()))
        .collect();
    assert_eq!(
        places,
        [
            (super::platform::this_device(), "Ready"),
            ("Cloud box", "Needs setup")
        ],
        "this computer, then Ada's cloud sandbox"
    );
}

#[gpui::test]
fn the_settings_sandboxes_page_reads_the_stores_sandboxes(cx: &mut TestAppContext) {
    let (api, _b) = boot("settings-sandboxes", cx);
    {
        let s = api.store.lock().unwrap();
        for (id, name, sandbox) in [("ada", "Ada", "Cloud box"), ("rex", "Rex", "local")] {
            let t: Teammate = serde_json::from_value(
                json!({ "id": id, "name": name, "agent": "claude", "sandbox": sandbox }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
    }
    let rows: Vec<(String, String, String, &str)> = cx.update(|cx| {
        crate::pages::settings::state::ui(cx)
            .sandboxes()
            .into_iter()
            .map(|x| {
                (
                    x.name.to_string(),
                    x.line.to_string(),
                    x.pilots.to_string(),
                    x.action,
                )
            })
            .collect()
    });
    assert_eq!(
        rows,
        [
            (
                super::platform::this_device().to_string(),
                "Local, ready".to_string(),
                "Rex".to_string(),
                "Open"
            ),
            (
                "Cloud box".to_string(),
                "Needs setup".to_string(),
                "Ada".to_string(),
                "Set up"
            ),
        ]
    );
}

/// Rows from a real store (B3): pasted bodies (markdown headings, PowerShell lines) as titles. Each row draws one
/// line that stops short of its buttons or answer, never the body over the next rows; a click on the row opens its
/// detail with the whole text.
const PASTED: &str = "## Branches pushed to origin (unmerged, gates not run)\n- Full list: `docs/factory/tickets-export.txt` (173 tickets: 122 done, 35 queued, 11 checking, 2 building, 2 failed, 1 review) and a long tail of words that runs past the card\n\n## State notes\n- main holds 133, 151, 165";
const COMMAND: &str = concat!(
    r#"PowerShell: $bin="C:\Users\pcuser\Projects\sequence\workspaces\t143-bringsetup\target\debug\seqd.exe"; & $bin ticket list --data C:\dev\next 2>&1 | Select-Object -Last 2"#,
    "\n",
    r#"'@; git push origin main 2>&1 | Select-Object -Last 2"#
);

#[gpui::test]
fn long_pasted_rows_draw_one_clipped_line_and_open_their_detail(cx: &mut TestAppContext) {
    let (api, b) = boot("home-long-rows", cx);
    let tid = {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread(PASTED, "claude", None).unwrap();
        s.set_status(tid, "waiting").unwrap();
        tid
    };
    let t = b
        .call("ticket_create", json!({ "title": COMMAND }))
        .unwrap();
    let id = t["id"].as_i64().unwrap();
    let step = Step {
        actor: "pilot".into(),
        note: "Which one?".into(),
        ..Step::default()
    };
    api.store
        .lock()
        .unwrap()
        .move_ticket(id, Status::NeedsPerson, &step)
        .unwrap();
    // Answer the ticket so a long title lands in Asked earlier too.
    let s = cx.update(state);
    let ticket = s
        .waiting
        .iter()
        .find(|w| w.title.starts_with("PowerShell"))
        .expect("the ticket waits")
        .id
        .to_string();
    cx.update(|cx| real::perform(&b, &ticket, "resume", cx))
        .unwrap();
    let t2 = b
        .call("ticket_create", json!({ "title": COMMAND }))
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .move_ticket(t2["id"].as_i64().unwrap(), Status::NeedsPerson, &step)
        .unwrap();
    cx.update(real::reload);
    let s = cx.update(state);
    let w = s
        .waiting
        .iter()
        .find(|w| w.id.as_ref() == format!("chat:{tid}"))
        .expect("the pasted chat waits");
    assert_eq!(
        w.title.as_ref(),
        "Branches pushed to origin (unmerged, gates not run)",
        "the first line, marks off"
    );
    assert_eq!(
        w.body.as_deref(),
        Some(PASTED),
        "the whole text is the detail"
    );
    assert!(s.asked[0].title.starts_with("PowerShell: $bin=") && !s.asked[0].title.contains('\n'));

    let ids: Vec<String> = cx
        .update(state)
        .waiting
        .iter()
        .map(|w| w.id.to_string())
        .collect();
    assert_eq!(ids.len(), 2);
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| {
        crate::Nova::new(
            crate::pages::factory::scene(crate::pages::factory::Preset::Needs),
            nova_shell::Chrome::Mac,
        )
    });
    vcx.run_until_parked();
    // Contract change: a 14 body title sets Reason's 20 line, read from the kit (was 14.5 + slack).
    let line = nova_kit::units::u(nova_kit::typeface::line_of(nova_kit::typeface::Role::BODY));
    // A clip box reaches the kit's ink overhang above and below the line (descenders draw whole).
    let ink = nova_kit::units::u(2. * nova_kit::typeface::INK_OVERHANG);
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    for id in &ids {
        let row = vcx
            .debug_bounds(sel(format!("wait-row-{id}")))
            .expect("the row");
        let title = vcx
            .debug_bounds(sel(format!("wait-title-{id}")))
            .expect("the title");
        assert!(
            title.size.height <= line + ink + nova_kit::units::u(4.),
            "one line, not the body: {title:?}"
        );
        assert!(
            title.right() < row.right() - nova_kit::units::u(80.),
            "stops short of the buttons: {title:?} in {row:?}"
        );
        // The clip box reaches the ink overhang past its line (blank room for descenders); the line itself is what
        // sits inside the row (Nov 23 2026: the BRAND 5 line boxes left less than that overhang under a 47 row's edge).
        let over = nova_kit::units::u(nova_kit::typeface::INK_OVERHANG);
        assert!(
            title.top() + over >= row.top() && title.bottom() - over <= row.bottom(),
            "inside its own row: {title:?} in {row:?}"
        );
    }
    let factory = sel(format!(
        "wait-factory-ticket:{}",
        t2["id"].as_i64().unwrap()
    ));
    assert!(
        vcx.debug_bounds(factory).is_some(),
        "a ticket with no Pilot or model waits under Mission Control's mark"
    );
    assert!(
        vcx.debug_bounds("home-waiting-count").is_some(),
        "the count is a pill"
    );
    let asked = vcx.debug_bounds("asked-title-0").expect("the asked title");
    assert!(
        asked.size.height <= line + ink + nova_kit::units::u(4.),
        "one line: {asked:?}"
    );

    // A click on the row (not on a button) opens its detail with the whole text.
    let row = vcx
        .debug_bounds(sel(format!("wait-row-chat:{tid}")))
        .unwrap();
    vcx.simulate_click(
        gpui::point(row.left() + nova_kit::units::u(300.), row.center().y),
        gpui::Modifiers::none(),
    );
    vcx.run_until_parked();
    let body = vcx
        .debug_bounds("wait-detail-body")
        .expect("the row's detail opens");
    assert!(
        body.size.height > line * 2.,
        "the whole text, more than one line: {body:?}"
    );
    assert!(vcx.debug_bounds("wait-detail-close").is_some());
}

/// Docs library (B3; contract change: the table became a library of cards): a long doc name and a long chat
/// title end in an ellipsis inside their card, never past its edge into the next card.
#[gpui::test]
fn a_long_chat_title_stays_in_its_docs_card(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-long", cx);
    {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("Hi, where are you and what can you do for me today across all of my projects and folders\nsecond line", "claude", None).unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Friendly's number: 7, with a name long enough to run into the chat column"),
            "markdown",
            "# 7",
        )
        .unwrap();
        s.add_artifact(tid, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
    }
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    let s = cx.update(state);
    assert_eq!(
        s.docs[0].chat.as_ref(),
        "Hi, where are you and what can you do for me today across all of my projects and folders"
    );
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let card = vcx.debug_bounds("doc-0").unwrap();
    let (name, chat, by) = (
        vcx.debug_bounds("doc-name-0").unwrap(),
        vcx.debug_bounds("doc-chat-0").unwrap(),
        vcx.debug_bounds("doc-by-0").unwrap(),
    );
    let half = nova_kit::units::u(0.5);
    assert!(
        card.size.width <= nova_kit::units::u(super::docs::CARD_W) + half,
        "the card keeps its width: {card:?}"
    );
    for (what, b) in [("name", name), ("chat", chat), ("by", by)] {
        assert!(
            b.left() >= card.left() - half && b.right() <= card.right() + half,
            "the {what} stays inside its card: {b:?} in {card:?}"
        );
    }
    // A clipped line's box reaches past its ink by the kit's overhang, so the order is read from the name's middle.
    assert!(
        name.center().y < chat.top(),
        "the name, then the meta under it: {name:?} {chat:?}"
    );
    assert!(
        by.right() <= chat.left() + half,
        "who wrote it, then when and where: {by:?} {chat:?}"
    );
}

/// The Docs tab is a library (one card per asset, left to right, five in a row, like Claude's artifact
/// library): seven docs are a row of five, evenly spaced across the column, and a second row of two under it
/// starting at the left; each card shows its doc's words on its thumbnail.
#[gpui::test]
fn the_docs_library_lays_five_cards_to_a_row(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-grid", cx);
    {
        let s = api.store.lock().unwrap();
        for n in 1..=7 {
            s.canvas_add(
                "C:/work/site",
                "note",
                &format!("Note {n}"),
                &format!("Line {n}"),
                "",
                "me",
            )
            .unwrap();
        }
    }
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    assert!(
        cx.update(state)
            .docs
            .iter()
            .all(|d| d.preview.as_ref() == d.name.replace("Note", "Line")),
        "each card has its own note's words"
    );
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let cards: Vec<gpui::Bounds<gpui::Pixels>> = (0..7)
        .map(|i| {
            vcx.debug_bounds(Box::leak(format!("doc-{i}").into_boxed_str()))
                .expect("a card per doc")
        })
        .collect();
    let half = nova_kit::units::u(0.5);
    for i in 1..5 {
        assert!(
            (cards[i].top() - cards[0].top()).abs() < half,
            "card {i} is in the first row: {:?} {:?}",
            cards[i],
            cards[0]
        );
        let gap = cards[i].left() - cards[i - 1].right();
        assert!(
            (gap - nova_kit::units::u(super::docs::LIB_GAP)).abs() < half,
            "an even gap before card {i}: {gap:?}"
        );
    }
    assert!(
        cards[5].top() > cards[0].bottom(),
        "the sixth starts a second row: {:?}",
        cards[5]
    );
    assert!(
        (cards[5].left() - cards[0].left()).abs() < half,
        "at the left: {:?} {:?}",
        cards[5],
        cards[0]
    );
    assert!((cards[6].top() - cards[5].top()).abs() < half && cards[6].left() > cards[5].right());
    let column = cards[4].right() - cards[0].left();
    assert!(
        column <= nova_kit::units::u(super::COLUMN) + half,
        "the row fits the column: {column:?}"
    );
    assert!(
        vcx.debug_bounds("doc-thumb-0").is_some(),
        "a thumbnail on every card"
    );
}

/// The Docs search is a field a person types in: its words narrow the table as they are typed, words in no doc say
/// so, and clearing it brings every doc back. (It was a drawn box that took no keys.)
#[gpui::test]
fn typing_in_the_docs_search_narrows_the_table(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-search", cx);
    {
        let s = api.store.lock().unwrap();
        s.canvas_add("C:/work/site", "note", "Roadmap", "Q4", "", "me")
            .unwrap();
        s.canvas_add("C:/work/site", "note", "Launch brief", "Friday", "", "me")
            .unwrap();
        s.canvas_add("C:/work/shop", "note", "Price list", "Draft", "", "me")
            .unwrap();
    }
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let rows = |vcx: &mut gpui::VisualTestContext| {
        (0..4)
            .filter(|i| {
                vcx.debug_bounds(Box::leak(format!("doc-{i}").into_boxed_str()))
                    .is_some()
            })
            .count()
    };
    assert_eq!(rows(vcx), 3, "every doc before a word is typed");
    let field = vcx.debug_bounds("search-docs").expect("the search field");
    vcx.simulate_click(field.center(), gpui::Modifiers::none());
    vcx.simulate_input("launch");
    vcx.run_until_parked();
    assert_eq!(
        vcx.update(|_, cx| nova_kit::controls::search_query(super::docs::SEARCH, cx)),
        "launch",
        "the field took the keys"
    );
    assert_eq!(rows(vcx), 1, "one doc has that word");
    vcx.simulate_input(" shop");
    vcx.run_until_parked();
    assert_eq!(rows(vcx), 0);
    assert!(
        vcx.debug_bounds("docs-none").is_some(),
        "and the table says none match"
    );
    vcx.update(|_, cx| {
        nova_kit::controls::search_field(super::docs::SEARCH, "", cx)
            .update(cx, |f, cx| f.set_text("site", cx))
    });
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    assert_eq!(rows(vcx), 2, "by the project a note is in");
}

/// A doc opens as itself first (the asset, then its chat): a click shows its text in a preview, whose Open chat
/// goes to the chat it was written in.
#[gpui::test]
fn a_doc_opens_its_preview_then_its_chat(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-preview", cx);
    let tid = {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("site-launch", "claude", None).unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Launch brief"),
            "markdown",
            "# Launch\nShip on Friday.",
        )
        .unwrap();
        s.add_artifact(tid, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
        tid
    };
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    let id = cx.update(state).docs[0].id.to_string();
    assert!(
        cx.update(|cx| super::docs::content(&id, cx))
            .is_some_and(|c| c.contains("Ship on Friday.")),
        "the doc's own text"
    );
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let row = vcx.debug_bounds("doc-0").expect("the row");
    vcx.simulate_click(row.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(
        vcx.update(|_, cx| nova_kit::overlays::is_open(super::docs::PREVIEW, cx)),
        "the preview opens, not the chat"
    );
    assert_eq!(
        nova.read_with(vcx, |n, _| n.route.clone()),
        nova_shell::Route::Home
    );
    assert!(vcx.debug_bounds("doc-preview-body").is_some());
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let open = vcx.debug_bounds("doc-preview-open").expect("Open chat");
    vcx.simulate_click(open.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        nova.read_with(vcx, |n, _| n.route.clone()),
        nova_shell::Route::Channel(format!("t{tid}").into()),
        "then its chat"
    );
}

/// 862 item 1: a doc written in a Pilot's DM, after that Pilot is removed or moved to another computer, opens the
/// DM's thread with its messages through Open chat, never a blank New thread; while the Pilot is here it opens the DM.
#[gpui::test]
fn a_doc_in_a_gone_pilots_dm_opens_its_thread(cx: &mut TestAppContext) {
    use nova_data::sequence_core::teammates::{Device, Draft};
    let (api, _b) = boot("home-docs-dm", cx);
    let mate = api
        .teammate_save(
            Draft {
                name: "Scout".into(),
                agent: "claude".into(),
                ..Draft::default()
            },
            None,
            None,
        )
        .unwrap()
        .id;
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "zebrafish note").unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Field notes"),
            "markdown",
            "# Notes\nFish.",
        )
        .unwrap();
        s.add_artifact(dm, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
    }
    let docs_to = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            // Home reads the store again, as it does when opened.
            if cx.has_global::<HomeState>() {
                cx.remove_global::<HomeState>();
            }
            let mut s = state(cx);
            s.tab = Tab::Docs;
            cx.set_global(s);
        });
        cx.update(state).docs[0].to.clone()
    };
    let channel = nova_shell::Route::Channel(format!("t{dm}").into());
    assert_eq!(
        docs_to(cx),
        Some(nova_shell::Route::Dm(mate.clone().into())),
        "control: a current Pilot's DM opens the DM"
    );
    let mut t = api
        .teammates_list(None)
        .unwrap()
        .into_iter()
        .find(|t| t.id == mate)
        .unwrap();
    t.device = Some(Device {
        key: "a".repeat(64),
        name: "studio".into(),
    });
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    assert_eq!(
        docs_to(cx),
        Some(channel.clone()),
        "another computer's Pilot: its thread"
    );
    api.teammate_remove(mate).unwrap();
    assert_eq!(
        docs_to(cx),
        Some(channel.clone()),
        "a removed Pilot: its thread"
    );
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let row = vcx.debug_bounds("doc-0").expect("the row");
    vcx.simulate_click(row.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let open = vcx.debug_bounds("doc-preview-open").expect("Open chat");
    vcx.simulate_click(open.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    for f in 0..3 {
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert_eq!(
            nova.read_with(vcx, |n, _| n.route.clone()),
            channel,
            "frame {f}: the DM's thread"
        );
        let view = vcx.update(|_, cx| {
            crate::chat::has_thread(&format!("t{dm}"), cx)
                .then(|| crate::chat::thread(&format!("t{dm}"), cx))
        });
        let (kind, items) = view
            .expect("the thread is drawn")
            .read_with(vcx, |v, _| (v.model.kind, v.model.items.len()));
        assert!(
            kind == crate::chat::data::Kind::Channel && items > 0,
            "frame {f}: its messages, got {kind:?} with {items}"
        );
    }
}

/// T26 (visual artifacts showed as text): a Factory board published as a page
/// carries the page icon in Docs and opens rendered in the thread's preview, never as its text in the doc sheet.
#[gpui::test]
fn a_page_artifact_opens_rendered_in_the_preview(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-page", cx);
    // The preview reads its page on seq-shell's runtime threads.
    cx.executor().allow_parking();
    let tid = {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("factory", "claude", None).unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Mission Control board"),
            "html",
            "<!doctype html><h1>Mission Control board</h1><p>9 in review</p>",
        )
        .unwrap();
        s.add_artifact(tid, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
        tid
    };
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    let doc = cx.update(state).docs[0].clone();
    assert_eq!(
        doc.kind,
        super::data::DocKind::Page,
        "an html artifact is a page"
    );
    let preview = crate::pages::surfaces::real_route(
        tid,
        &crate::pages::surfaces::Open::Preview(crate::pages::surfaces::PreviewOf::Desktop),
    );
    assert_eq!(
        super::docs::page_route(&doc),
        Some(preview.clone()),
        "the rendered path"
    );
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let row = vcx.debug_bounds("doc-0").expect("the row");
    vcx.simulate_click(row.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(
        !vcx.update(|_, cx| nova_kit::overlays::is_open(super::docs::PREVIEW, cx)),
        "not the text sheet"
    );
    assert_eq!(
        nova.read_with(vcx, |n, _| n.route.clone()),
        preview,
        "the preview pane renders it"
    );
    // Let the pane's read land inside this test.
    for _ in 0..10 {
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        vcx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Control's Advanced > Audit log > Open lists the store's audit trail (`Api::audit_log`): each approval and how it
/// was answered, newest first, in the kit's card over the page.
#[gpui::test]
fn the_audit_log_opens_the_stores_approvals(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-audit", cx);
    {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("Build the editor", "claude", None).unwrap();
        let ask = json!({ "type": "approval", "id": "ask-1", "label": "Run cargo test", "tool": "bash", "input": {} });
        s.add_message(tid, "agent", "approval", &ask.to_string())
            .unwrap();
        let ans = json!({ "type": "approval_resolved", "id": "ask-1", "decision": "deny" });
        s.add_message(tid, "agent", "approval_resolved", &ans.to_string())
            .unwrap();
        let ask2 = json!({ "type": "approval", "id": "ask-2", "label": "Publish the post", "tool": "x", "input": {} });
        s.add_message(tid, "agent", "approval", &ask2.to_string())
            .unwrap();
    }
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| {
        crate::Nova::new(
            crate::pages::factory::scene(crate::pages::factory::Preset::Needs),
            nova_shell::Chrome::Mac,
        )
    });
    vcx.run_until_parked();
    vcx.update(|w, cx| {
        super::update(w, cx, |s| {
            s.advanced = true;
        });
    });
    vcx.run_until_parked();
    let open = vcx
        .debug_bounds("audit-open")
        .expect("the Audit log Open button");
    vcx.simulate_click(open.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(
        vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::modal::ID, cx)),
        "the viewer opens over the page"
    );
    assert!(
        vcx.debug_bounds("audit-row-0").is_some() && vcx.debug_bounds("audit-row-1").is_some(),
        "both approvals listed, newest first"
    );
    assert!(
        vcx.debug_bounds("audit-row-2").is_none(),
        "no more than the store's two"
    );
}

/// The app has no logs dir: Advanced's folder row on the person's data is its real data folder with the icon that
/// opens it in the system's file manager; the sample keeps its spec'd look.
#[gpui::test]
fn the_advanced_folder_row_is_the_real_data_dir(cx: &mut TestAppContext) {
    let (_api, b) = boot("settings-advanced", cx);
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| {
        crate::Nova::new(
            nova_shell::Route::SettingsPage("advanced".into()),
            nova_shell::Chrome::Mac,
        )
    });
    vcx.run_until_parked();
    assert!(b.data.is_dir(), "the opened folder exists");
    assert!(
        vcx.debug_bounds("open-logs-glyph").is_some(),
        "the folder icon is drawn, wired on the person's data"
    );
}

mod device_questions {
    //! 636 on a throwaway store whose peer node runs on the in-memory network, linked to a simulated runner ("Home
    //! PC") as the settings Devices tests link theirs: the run this computer asked raises computer-use questions, and
    //! Home's rows answer them. Never a real network or the person's data.
    use super::*;
    use gpui::{Modifiers, VisualTestContext};
    use nova_data::seq_shell::peers::commands::Peers;
    use nova_data::seq_shell::peers::devices::QUESTION_GONE;
    use nova_data::seq_shell::peers::machine::{Machine, NetFactory, REDEEM_RETRY_MS};
    use nova_data::seq_shell::peers::net::{MemNetwork, Net};
    use nova_data::seq_shell::peers::store::PeerDb;
    use nova_data::seq_shell::peers::testing::MemVault;
    use nova_data::sequence_core::approval::Mode;
    use nova_data::sequence_core::AgentEvent;

    const NOTEPAD: &str = "Use notepad.exe on Home PC?";

    /// The always-on computer that runs this computer's turns, on the test's clock.
    fn runner(net: &MemNetwork, now: i64) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Ana",
            f,
            now,
        )
        .unwrap();
        m.acknowledge(now).unwrap();
        m.set_runner(true);
        m.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        m.choose_device_folder(std::env::temp_dir(), now).unwrap();
        m.set_device_name("Home PC");
        m
    }

    /// Both nodes a round at a time on the test's clock until `done`.
    fn spin(
        what: &str,
        app: &Peers,
        home: &mut Machine,
        clock: &mut i64,
        mut done: impl FnMut(&mut Machine, &Peers, i64) -> bool,
    ) {
        for _ in 0..1500 {
            if done(home, app, *clock) {
                return;
            }
            *clock += 20;
            home.pump(*clock).unwrap();
            home.take_events();
            app.with(|m| m.pump(*clock)).unwrap();
        }
        panic!("never happened: {what}");
    }

    /// What answers reach the runner within `rounds`.
    fn answers(
        app: &Peers,
        home: &mut Machine,
        clock: &mut i64,
        rounds: usize,
    ) -> Vec<(String, bool)> {
        let (mut got, mut n) = (vec![], 0);
        spin("the rounds pass", app, home, clock, |h, _, _| {
            got.extend(h.take_device_answers());
            n += 1;
            n > rounds
        });
        got
    }

    fn click(cx: &mut VisualTestContext, sel: &str) {
        let b = cx
            .debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
            .unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    /// The sidebar's Mission Control count (1048) once it reads `want` (it re-reads on the node's events, which the pump thread
    /// delivers), or as it stands after 5 s.
    fn sidebar_home(
        nova: &gpui::Entity<crate::Nova>,
        cx: &mut VisualTestContext,
        want: Option<String>,
    ) -> Option<String> {
        let read = |cx: &mut VisualTestContext| {
            nova.read_with(cx, |n, _| {
                n.model
                    .nav
                    .iter()
                    // Contract change (docs/sidebar-clean-plan.md slice 1): the waiting count is Home's row.
                    .find(|i| i.route == nova_shell::Route::Home)
                    .and_then(|i| i.meta.clone())
                    .map(|m| m.to_string())
            })
        };
        for _ in 0..250 {
            cx.run_until_parked();
            if read(cx) == want {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        read(cx)
    }

    fn rows(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|_, cx| {
            cx.global::<HomeState>()
                .waiting
                .iter()
                .map(|w| w.id.to_string())
                .collect()
        })
    }

    /// The app on a throwaway store, linked to a simulated runner that took one run this computer asked from a side
    /// thread of the person's chat ("Website launch").
    struct Linked {
        b: Back,
        app: Peers,
        home: Machine,
        clock: i64,
        chat: String,
        run: String,
    }

    impl Linked {
        /// The runner asks `id`; returns its row's id once this computer lists it.
        fn raise(&mut self, id: &str) -> String {
            let input = json!({ "action": "click", "target": { "exe": "notepad.exe" } });
            let ev = AgentEvent::Approval {
                id: id.into(),
                label: NOTEPAD.into(),
                tool: "mcp__seq__computer".into(),
                input,
            };
            self.home.run_event(&self.chat, &self.run, ev, self.clock);
            let api = self.b.api.clone();
            spin(
                "the question reaches this computer",
                &self.app,
                &mut self.home,
                &mut self.clock,
                |_, _, _| api.device_questions().iter().any(|q| q.id == id),
            );
            self.b
                .api
                .device_questions()
                .iter()
                .find(|q| q.id == id)
                .map(real::device_item)
                .unwrap()
        }

        fn answers(&mut self, rounds: usize) -> Vec<(String, bool)> {
            answers(&self.app, &mut self.home, &mut self.clock, rounds)
        }

        fn listed(&self, item: &str) -> bool {
            self.b
                .api
                .device_questions()
                .iter()
                .any(|q| real::device_item(q) == item)
        }

        /// The runner's own event for its run (a resolve, a question).
        fn event(&mut self, ev: AgentEvent) {
            self.home.run_event(&self.chat, &self.run, ev, self.clock);
        }
    }

    /// Waits for the app's own event path (pump thread, bus, Home reload) to change the rows; never reloads by hand.
    fn live(
        vcx: &mut VisualTestContext,
        l: &mut Linked,
        mut done: impl FnMut(&[String]) -> bool,
    ) -> bool {
        for _ in 0..250 {
            l.clock += 20;
            l.home.pump(l.clock).unwrap();
            l.home.take_events();
            let now = l.clock;
            l.app.with(|m| m.pump(now)).unwrap();
            vcx.run_until_parked();
            if done(&rows(vcx)) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    /// A left press and release at `at`: the `n`th click, `first` when it is the one that brings the window forward.
    fn press(vcx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>, n: usize, first: bool) {
        vcx.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: n,
            first_mouse: first,
        });
        vcx.simulate_event(gpui::MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: n,
        });
        frames(vcx);
    }

    fn toasts(vcx: &mut VisualTestContext) -> Vec<String> {
        vcx.update(|_, cx| {
            nova_kit::overlays::layer(cx)
                .read(cx)
                .toast_texts()
                .iter()
                .map(|t| t.to_string())
                .collect()
        })
    }

    /// Past the guard's 500 ms on the kit's clock.
    const PAST: std::time::Duration = std::time::Duration::from_millis(real::FRESH_MS as u64 + 100);

    /// Pins the kit's clock (the guard reads it) so the machine's load cannot stretch "at once"; `None` frees it.
    fn pin(t: Option<std::time::Instant>) {
        nova_kit::motion::set_virtual_now(t);
    }

    fn sheet_open(vcx: &mut VisualTestContext) -> bool {
        vcx.update(|_, cx| nova_kit::overlays::is_open(super::super::waiting::DETAIL, cx))
    }

    fn linked(name: &str, cx: &mut TestAppContext) -> Linked {
        cx.executor().allow_parking();
        let net = MemNetwork::new();
        let booted = nova_data::testing::boot_temp_with(
            name,
            nova_data::testing::mem_peers(&net, Arc::default(), Arc::default()),
        );
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let b = cx.update(|cx| back(cx).expect("the app runs on its store"));
        let app = cx
            .update(|cx| nova_data::accept_peers(cx))
            .expect("the node starts");
        let mut clock = nova_data::now_ms();
        let mut home = runner(&net, clock);

        // The runner's device code, redeemed here, allowed there.
        let made = home
            .create_invite(
                "invitation",
                Some(json!({ "into": "device" })),
                true,
                Some(86_400_000),
                clock,
            )
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let now = clock;
        let r = app
            .with(|m| m.redeem_blocking(&code, true, now, || home.pump(now).unwrap()))
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin(
            "the runner hears the request",
            &app,
            &mut home,
            &mut clock,
            |h, _, _| !h.pending_joins().is_empty(),
        );
        let req = home.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        home.approve_join_as(&req, true, Some(Mode::Auto), clock)
            .unwrap();
        clock += REDEEM_RETRY_MS;

        // A turn asked from a side thread of the person's chat.
        let side = {
            let s = b.api.store.lock().unwrap();
            let parent = s.create_thread("Website launch", "claude", None).unwrap();
            s.create_thread("Click in notepad", "claude", Some(parent))
                .unwrap()
        };
        let hk = home.key().to_hex();
        let mut sent = json!(null);
        spin(
            "the link's chat lets this computer ask",
            &app,
            &mut home,
            &mut clock,
            |_, app, now| {
                // 840: the runner's yes is held here until this person compares the number and links.
                let _ = app.with(|m| {
                    for c in m.device_list().confirm {
                        m.confirm_pairing(&c.request, true, now)?;
                    }
                    Ok(())
                });
                match app.with(|m| {
                    m.device_ask(
                        &hk,
                        "claude",
                        "Click in notepad",
                        Mode::Auto,
                        Some((side, "task-1".into())),
                        None,
                        now,
                    )
                }) {
                    Ok(v) => {
                        sent = v;
                        true
                    }
                    Err(_) => false,
                }
            },
        );
        let chat = sent["chat_id"].as_str().unwrap().to_string();
        let mut run = None;
        spin(
            "the runner takes the run",
            &app,
            &mut home,
            &mut clock,
            |h, _, _| {
                run = h.take_runs().into_iter().next().map(|r| r.run);
                run.is_some()
            },
        );
        Linked {
            b,
            app,
            home,
            clock,
            chat,
            run: run.unwrap(),
        }
    }

    /// Past the window in which a question that just arrived refuses Allow (review F2).
    fn settle() {
        nova_kit::motion::skip_ahead(std::time::Duration::from_millis(
            real::FRESH_MS as u64 + 150,
        ));
    }

    /// Mission Control on Needs you in a window in front (a window behind allows nothing, review32 F1).
    fn needs_you(cx: &mut TestAppContext) -> (gpui::Entity<crate::Nova>, &mut VisualTestContext) {
        let (nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                crate::pages::factory::scene(crate::pages::factory::Preset::Needs),
                nova_shell::Chrome::Mac,
            )
        });
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        assert!(vcx.update(|w, _| w.is_window_active()), "in front");
        (nova, vcx)
    }

    /// A real key: down, then up (GPUI clicks a focused element on the key's release).
    fn key(cx: &mut VisualTestContext, k: &'static str) {
        cx.simulate_keystrokes(k);
        let keystroke = gpui::Keystroke::parse(k).unwrap();
        cx.update(|w, cx| {
            w.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                cx,
            );
        });
        frames(cx);
    }

    fn frames(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        cx.run_until_parked();
    }

    fn bounds(cx: &mut VisualTestContext, sel: &str) -> gpui::Bounds<gpui::Pixels> {
        cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
            .unwrap_or_else(|| panic!("{sel} is drawn"))
    }

    /// Allow on the row is one Yes the runner takes; the hover's X is a No; any other word is refused with nothing
    /// sent; an answered question leaves the list and the count, and answering it again is the sentence with nothing
    /// sent.
    #[gpui::test]
    fn allow_and_deny_on_the_home_row_answer_the_runner_once(cx: &mut TestAppContext) {
        let mut l = linked("home-device-question", cx);
        let (b, api) = (l.b.clone(), l.b.api.clone());
        let store_count = || {
            api.store
                .lock()
                .unwrap()
                .waiting(nova_data::now_ms())
                .unwrap()
                .total
        };

        let first = l.raise("ap1");
        let s = cx.update(state);
        assert!(s.real);
        assert_eq!(
            s.waiting.first().map(|w| w.id.to_string()),
            Some(first.clone()),
            "the question is the first row"
        );
        assert_eq!(
            (s.waiting[0].title.as_ref(), s.waiting[0].at.as_ref()),
            (NOTEPAD, "Website launch, waiting now")
        );
        assert_eq!(
            crate::real::waiting_count(&api),
            store_count() + 1,
            "the sidebar's count has it"
        );
        let (nova, vcx) = needs_you(cx);
        let listed = rows(vcx).len();
        assert_eq!(
            sidebar_home(&nova, vcx, Some(listed.to_string())),
            Some(listed.to_string()),
            "the sidebar's Home count is what Needs you lists"
        );

        settle();
        click(vcx, &format!("wait-{first}-allow"));
        let got = l.answers(40);
        assert_eq!(
            got,
            [("ap1".to_string(), true)],
            "one Yes reached the runner"
        );
        assert!(!rows(vcx).contains(&first), "answered, the row leaves");
        assert_eq!(
            crate::real::waiting_count(&api),
            store_count(),
            "and the count with it"
        );
        let left = rows(vcx).len();
        let want = (left > 0).then(|| left.to_string());
        assert_eq!(
            sidebar_home(&nova, vcx, want.clone()),
            want,
            "the sidebar follows on the question's event"
        );
        assert_eq!(
            vcx.update(|_, cx| real::perform(&b, &first, "allow", cx)),
            Err(QUESTION_GONE.to_string())
        );
        assert!(l.answers(40).is_empty(), "no second answer");

        // The hover's X.
        let second = l.raise("ap2");
        vcx.update(|w, cx| {
            real::reload(cx);
            w.refresh();
        });
        vcx.run_until_parked();
        let row = bounds(vcx, &format!("wait-row-{second}"));
        let t0 = nova_kit::motion::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::set_virtual_now(Some(t0 + nova_kit::motion::HOVER * 4));
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        click(vcx, &format!("wait-{second}-deny"));
        nova_kit::motion::set_virtual_now(None);
        assert_eq!(l.answers(40), [("ap2".to_string(), false)], "the X is a No");
        assert!(!rows(vcx).contains(&second));

        // Review F5: only `allow` and `deny` answer; any other word is refused and sends nothing.
        let third = l.raise("ap3");
        settle();
        for word in ["approve", "Allow", "allow ", "", "yes"] {
            assert!(
                vcx.update(|_, cx| real::perform(&b, &third, word, cx))
                    .is_err(),
                "{word:?} is no answer"
            );
        }
        assert!(
            l.answers(40).is_empty(),
            "nothing sent for a word that is not an answer"
        );
        assert!(l.listed(&third), "and the question still waits");
        assert_eq!(
            vcx.update(|_, cx| real::perform(&b, &third, "deny", cx)),
            Ok(Next::Stay)
        );
        assert_eq!(l.answers(40), [("ap3".to_string(), false)], "deny is a No");
    }

    /// Review F1: a key never says Yes. Enter or Space on a focused Allow (the sheet's pill after Tab, or the row's
    /// button a cancelled press left focused) sends nothing and the question stays; the mouse still answers.
    #[gpui::test]
    fn keys_never_allow_a_device_question(cx: &mut TestAppContext) {
        let mut l = linked("home-device-keys", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        settle();

        // The row's detail: Tab to its first pill (Allow), then Space, then Enter.
        let row = bounds(vcx, &format!("wait-row-{item}"));
        vcx.simulate_click(
            gpui::point(row.left() + nova_kit::units::u(300.), row.center().y),
            Modifiers::none(),
        );
        frames(vcx);
        assert!(
            vcx.update(|_, cx| nova_kit::overlays::is_open(super::super::waiting::DETAIL, cx)),
            "the detail is open"
        );
        key(vcx, "tab");
        key(vcx, "space");
        key(vcx, "enter");
        assert!(l.answers(40).is_empty(), "no key in the sheet answered");
        assert!(l.listed(&item));
        key(vcx, "escape");

        // The row: press Allow, move off it and let go (no click), so the button keeps the focus; then Space, Enter.
        let allow = bounds(vcx, &format!("wait-{item}-allow"));
        let off = gpui::point(allow.center().x, row.bottom() + nova_kit::units::u(400.));
        vcx.simulate_mouse_down(allow.center(), gpui::MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(off, Some(gpui::MouseButton::Left), Modifiers::none());
        vcx.simulate_mouse_up(off, gpui::MouseButton::Left, Modifiers::none());
        frames(vcx);
        assert!(
            !vcx.update(|_, cx| nova_kit::overlays::is_open(super::super::waiting::DETAIL, cx)),
            "no click: no sheet"
        );
        key(vcx, "space");
        key(vcx, "enter");
        assert!(l.answers(40).is_empty(), "no key on the row answered");
        assert!(l.listed(&item), "the question still waits");

        // Expectation changed by 849: the sheet Escape closed covered the row until its fade-out ended (the app draws
        // that frame; here `frames` does), so the row's clock starts again then; the mouse answers 500 ms later.
        settle();
        frames(vcx);
        settle();
        click(vcx, &format!("wait-{item}-allow"));
        assert_eq!(
            l.answers(40),
            [("ap1".to_string(), true)],
            "the mouse answers"
        );
    }

    /// Review F2: a question that arrived a moment ago refuses Allow (it may have been put under the pointer as the
    /// person clicked the row below), and the second click of a double click answers nothing (it lands on whatever
    /// row moved up under the pointer).
    #[gpui::test]
    fn a_fresh_question_or_a_second_click_allows_nothing(cx: &mut TestAppContext) {
        let mut l = linked("home-device-quick", cx);
        let b = l.b.clone();
        let first = l.raise("ap1");
        assert_eq!(
            cx.update(|cx| real::perform(&b, &first, "allow", cx)),
            Err(real::JUST_ARRIVED.to_string())
        );
        assert!(l.answers(40).is_empty(), "nothing sent");
        assert!(l.listed(&first), "it still waits");
        let second = l.raise("ap2");
        let (_nova, vcx) = needs_you(cx);
        settle();
        assert_eq!(rows(vcx), [first.clone(), second.clone()]);

        let at = bounds(vcx, &format!("wait-{first}-allow")).center();
        let press = |vcx: &mut VisualTestContext, n: usize| {
            vcx.simulate_event(gpui::MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: n,
                first_mouse: false,
            });
            vcx.simulate_event(gpui::MouseUpEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: n,
            });
            frames(vcx);
        };
        press(vcx, 1);
        assert!(
            bounds(vcx, &format!("wait-{second}-allow")).contains(&at),
            "the next question's Allow moved under the pointer"
        );
        press(vcx, 2);
        assert_eq!(
            l.answers(40),
            [("ap1".to_string(), true)],
            "the double click's first click only"
        );
        assert!(l.listed(&second), "the second question still waits");
    }

    /// Review N1: a question that arrived while no window drew Home waits from its row's first draw, not its arrival:
    /// a click in the first frame that ever drew it allows nothing and says why; a settled click does.
    #[gpui::test]
    fn allow_waits_from_the_rows_first_draw(cx: &mut TestAppContext) {
        let mut l = linked("home-device-hidden", cx);
        let item = l.raise("ap1");
        settle(); // long past its arrival; nothing has drawn its row: there is no window
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        let (_nova, vcx) = needs_you(cx);
        click(vcx, &format!("wait-{item}-allow"));
        assert!(
            l.answers(40).is_empty(),
            "nothing in the first frames that drew it"
        );
        assert!(l.listed(&item), "it still waits");
        assert_eq!(
            toasts(vcx).last().map(String::as_str),
            Some(super::super::waiting::JUST_SHOWN)
        );
        pin(Some(t0 + PAST));
        click(vcx, &format!("wait-{item}-allow"));
        assert_eq!(l.answers(40), [("ap1".to_string(), true)]);
        pin(None);
    }

    /// Review N1: the question above is resolved by the runner (its hold ran out) while the pointer rests on its
    /// Allow; the next question moves up under the pointer, and one single click on it allows nothing.
    #[gpui::test]
    fn a_question_that_moves_up_holds_allow_again(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::Decision;
        let mut l = linked("home-device-slide", cx);
        let first = l.raise("ap1");
        let second = l.raise("ap2");
        let (_nova, vcx) = needs_you(cx);
        settle();
        assert_eq!(rows(vcx), [first.clone(), second.clone()]);
        let at = bounds(vcx, &format!("wait-{first}-allow")).center();
        vcx.simulate_mouse_move(at, None, Modifiers::none());
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        l.event(AgentEvent::ApprovalResolved {
            id: "ap1".into(),
            decision: Decision::Deny,
        });
        assert!(
            live(vcx, &mut l, |r| !r.contains(&first)),
            "the app's own event path removed the first row"
        );
        frames(vcx);
        assert!(
            bounds(vcx, &format!("wait-{second}-allow")).contains(&at),
            "ap2's Allow is under the resting pointer"
        );
        press(vcx, at, 1, false);
        assert!(
            l.answers(40).is_empty(),
            "the row that moved up allows nothing at once"
        );
        assert!(l.listed(&second));
        pin(Some(t0 + PAST));
        press(vcx, at, 1, false);
        assert_eq!(
            l.answers(40),
            [("ap2".to_string(), true)],
            "settled where it is, it does"
        );
        pin(None);
    }

    /// Review N1: the click that brings the window to the front (macOS delivers it) is no Yes, however settled the row.
    #[gpui::test]
    fn the_window_activating_click_allows_nothing(cx: &mut TestAppContext) {
        let mut l = linked("home-device-first", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        settle();
        let at = bounds(vcx, &format!("wait-{item}-allow")).center();
        press(vcx, at, 1, true);
        assert!(
            l.answers(40).is_empty(),
            "the focusing click answered nothing"
        );
        assert!(l.listed(&item));
        settle();
        press(vcx, at, 1, false);
        assert_eq!(l.answers(40), [("ap1".to_string(), true)]);
    }

    /// How the press that brings a window forward reaches it (review32 F1, review40).
    #[derive(Clone, Copy, Debug)]
    struct Activating {
        /// GPUI hears the window came to the front before the press is handled (else after it: the Windows order,
        /// whose backend reports the activation from `WM_ACTIVATE` as a task that runs after the `WM_LBUTTONDOWN`).
        activation_first: bool,
        /// Frames are drawn in front while the button is down.
        frames_between: bool,
        /// The button is held past the guard's 500 ms before it is let go.
        held: bool,
        /// The platform says it is the click that brought the window forward (macOS; Windows never does).
        first_mouse: bool,
    }

    /// The window `vcx` is behind and its rows long settled: the press that brings it to the front goes down and is
    /// let go on `at`, as `how` says. The window ends in front.
    fn activating_press(
        vcx: &mut VisualTestContext,
        at: gpui::Point<gpui::Pixels>,
        how: Activating,
    ) {
        assert!(!vcx.update(|w, _| w.is_window_active()), "behind");
        let down = gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: 1,
            first_mouse: how.first_mouse,
        });
        let up = gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: 1,
        });
        if how.activation_first {
            // The test platform delivers an activation only after the update that asked for it (the probe test
            // `rv_probe_activation_in_the_same_update_is_deferred`): run until idle so GPUI has heard it before the
            // press, which then lands on a window already in front.
            vcx.update(|w, _| w.activate_window());
            vcx.run_until_parked();
            assert!(
                vcx.update(|w, _| w.is_window_active()),
                "activation heard before the press"
            );
            vcx.update(|w, cx| {
                w.dispatch_event(down, cx);
            });
        } else {
            vcx.update(|w, cx| {
                w.dispatch_event(down, cx);
                w.activate_window();
            });
        }
        if how.frames_between {
            frames(vcx);
        }
        if how.held {
            settle();
            frames(vcx);
        }
        vcx.update(|w, cx| {
            w.dispatch_event(up, cx);
        });
        frames(vcx);
        assert!(vcx.update(|w, _| w.is_window_active()), "in front after");
    }

    /// Review32 F1 and review40 (the Windows path: its backend says `first_mouse: false` for every press and draws
    /// after input): the press that brings the window forward allows nothing however long the row was settled behind,
    /// whether GPUI hears of the activation before or after the press, with frames drawn in front while the button is
    /// down, and held past the guard's 500 ms before it is let go: a click is judged by what its press found. Settled in
    /// front, a click does.
    #[gpui::test]
    fn the_click_that_brings_the_window_forward_allows_nothing_on_any_platform(
        cx: &mut TestAppContext,
    ) {
        let mut l = linked("home-device-r32-win", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        let at = bounds(vcx, &format!("wait-{item}-allow")).center();
        let quick = Activating {
            activation_first: true,
            frames_between: false,
            held: false,
            first_mouse: false,
        };
        for how in [
            quick,
            Activating {
                frames_between: true,
                ..quick
            },
            Activating {
                activation_first: false,
                frames_between: true,
                ..quick
            },
            Activating {
                activation_first: false,
                frames_between: true,
                held: true,
                ..quick
            },
            Activating {
                frames_between: true,
                held: true,
                ..quick
            },
            Activating {
                activation_first: false,
                frames_between: true,
                held: true,
                first_mouse: true,
            },
        ] {
            vcx.deactivate_window();
            frames(vcx);
            settle();
            frames(vcx);
            activating_press(vcx, at, how);
            assert!(
                l.answers(40).is_empty(),
                "the activating click allowed nothing: {how:?}"
            );
            assert!(l.listed(&item), "it still waits");
            assert_eq!(
                toasts(vcx).last().map(String::as_str),
                Some(super::super::waiting::JUST_SHOWN),
                "{how:?}"
            );
        }
        // Pressed in front on the settled row, let go after the window went behind: nothing.
        settle();
        frames(vcx);
        let down = gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });
        let up = gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Left,
            click_count: 1,
        });
        vcx.update(|w, cx| {
            w.dispatch_event(down, cx);
        });
        vcx.deactivate_window();
        vcx.update(|w, cx| {
            w.dispatch_event(up, cx);
        });
        assert!(
            l.answers(40).is_empty(),
            "let go with the window behind: nothing"
        );
        assert!(l.listed(&item), "it still waits");
        vcx.update(|w, _| w.activate_window());
        frames(vcx);
        settle();
        press(vcx, at, 1, false);
        assert_eq!(
            l.answers(40),
            [("ap1".to_string(), true)],
            "settled in front, the click answers"
        );
    }

    struct Blank;
    impl gpui::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
        }
    }

    /// Review40: another window of the app is in front and Home's is behind it: the press that brings Home forward
    /// allows nothing, quick or held; once Home is in front and settled, a click does.
    #[gpui::test]
    fn the_press_that_brings_home_in_front_of_another_window_allows_nothing(
        cx: &mut TestAppContext,
    ) {
        use gpui::AppContext as _;
        let mut l = linked("home-device-r40-two", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        let at = bounds(vcx, &format!("wait-{item}-allow")).center();
        let other = vcx.update(|_, cx| {
            cx.open_window(gpui::WindowOptions::default(), |_, cx| cx.new(|_| Blank))
                .unwrap()
        });
        for held in [false, true] {
            vcx.update(|_, cx| other.update(cx, |_, w, _| w.activate_window()).unwrap());
            vcx.run_until_parked();
            frames(vcx);
            settle();
            frames(vcx);
            activating_press(
                vcx,
                at,
                Activating {
                    activation_first: false,
                    frames_between: held,
                    held,
                    first_mouse: false,
                },
            );
            assert!(l.answers(40).is_empty(), "held {held}: nothing");
            assert!(l.listed(&item), "it still waits");
        }
        settle();
        frames(vcx);
        press(vcx, at, 1, false);
        assert_eq!(
            l.answers(40),
            [("ap1".to_string(), true)],
            "in front and settled, the click answers"
        );
    }

    /// Review32 F5: the refusal never covers the Allow it refused. At 1500 by 420 the kit's toast corner sits on the
    /// third row's Allow: the toast rises clear of the row, so the click after the wait lands on Allow and answers.
    #[gpui::test]
    fn the_refusal_never_covers_the_allow_it_refused(cx: &mut TestAppContext) {
        let mut l = linked("home-device-r32-toast", cx);
        let items: Vec<String> = (1..=3).map(|i| l.raise(&format!("ap{i}"))).collect();
        let (_nova, vcx) = needs_you(cx);
        settle(); // past the arrival check (`perform`)
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        vcx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(420.)));
        frames(vcx);
        let allow = bounds(vcx, &format!("wait-{}-allow", items[2]));
        let corner = gpui::Bounds::new(
            gpui::point(
                gpui::px(
                    1500. - nova_kit::overlays::toast::RIGHT - nova_kit::overlays::toast::WIDTH,
                ),
                gpui::px(
                    420. - nova_kit::overlays::toast::BOTTOM - nova_kit::overlays::toast::HEIGHT,
                ),
            ),
            gpui::size(
                gpui::px(nova_kit::overlays::toast::WIDTH),
                gpui::px(nova_kit::overlays::toast::HEIGHT),
            ),
        );
        assert!(
            corner.intersects(&allow),
            "the attack's layout: the toast's corner holds this Allow: {corner:?} {allow:?}"
        );
        press(vcx, allow.center(), 1, false);
        assert!(l.answers(40).is_empty(), "moved by the resize: held");
        assert_eq!(
            toasts(vcx).last().map(String::as_str),
            Some(super::super::waiting::JUST_SHOWN)
        );
        let newest = |vcx: &mut VisualTestContext| {
            (1..50)
                .rev()
                .find_map(|i| vcx.debug_bounds(Box::leak(format!("toast-{i}").into_boxed_str())))
                .expect("the toast is drawn")
        };
        let toast = newest(vcx);
        assert!(
            !toast.intersects(&allow),
            "the toast is clear of the Allow it refused as it enters: {toast:?} {allow:?}"
        );
        pin(Some(t0 + PAST));
        frames(vcx);
        let toast = newest(vcx);
        let row = bounds(vcx, &format!("wait-row-{}", items[2]));
        assert!(
            toast.bottom() <= row.top(),
            "at rest, above its row: {toast:?} {row:?}"
        );
        // Review40: its dwell over, it leaves where it is: clear of the Allow it refused until it is gone.
        for ms in [4_000, 4_050] {
            pin(Some(t0 + std::time::Duration::from_millis(ms)));
            frames(vcx);
            let toast = newest(vcx);
            assert!(!toast.intersects(&allow), "{ms} ms: the leaving toast stays clear of the Allow it refused: {toast:?} {allow:?}");
        }
        press(vcx, allow.center(), 1, false);
        assert_eq!(
            l.answers(40),
            [("ap3".to_string(), true)],
            "the click after the wait reaches Allow"
        );
        pin(None);
    }

    /// Review32 F2: the sheet is open on "Use notepad.exe on Home PC?"; a reset of the run names the same id with
    /// other words. Home follows the app's own event: the row reads the new words, the sheet on the old ones closes,
    /// and the old row's Allow answers nothing.
    #[gpui::test]
    fn a_reset_that_rewords_the_question_closes_its_sheet(cx: &mut TestAppContext) {
        let mut l = linked("home-device-r32-reset", cx);
        let b = l.b.clone();
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        settle();
        let row = bounds(vcx, &format!("wait-row-{item}"));
        vcx.simulate_click(
            gpui::point(row.left() + nova_kit::units::u(300.), row.center().y),
            Modifiers::none(),
        );
        frames(vcx);
        assert!(sheet_open(vcx));
        let (chat, run) = (l.chat.clone(), l.run.clone());
        let input = json!({ "action": "click", "target": { "exe": "cmd.exe" } });
        let ev = AgentEvent::Approval {
            id: "ap1".into(),
            label: "Use cmd.exe on Home PC?".into(),
            tool: "mcp__seq__computer".into(),
            input,
        };
        l.app
            .with(|m| {
                m.on_device_stream_typed(&chat, &run, &[ev], None, false, true);
                Ok(())
            })
            .unwrap();
        assert!(
            live(vcx, &mut l, |r| r.len() == 1 && r[0] != item),
            "Home follows the reworded question by itself"
        );
        frames(vcx);
        let shown = vcx.update(|_, cx| {
            cx.global::<HomeState>()
                .waiting
                .first()
                .map(|w| w.title.to_string())
        });
        assert_eq!(shown.as_deref(), Some("Use cmd.exe on Home PC?"));
        assert!(!sheet_open(vcx), "the sheet on the old words closed");
        settle();
        assert_eq!(
            vcx.update(|_, cx| real::perform(&b, &item, "allow", cx)),
            Err(QUESTION_GONE.to_string())
        );
        assert!(l.answers(40).is_empty(), "nothing answered the old words");
    }

    /// Review N1: two clicks the platform counts as singles, 50 ms apart, allow one question: the second lands on the
    /// row that moved up, which waits again.
    #[gpui::test]
    fn two_quick_single_clicks_allow_one_question(cx: &mut TestAppContext) {
        let mut l = linked("home-device-two", cx);
        let first = l.raise("ap1");
        let second = l.raise("ap2");
        let (_nova, vcx) = needs_you(cx);
        settle();
        let at = bounds(vcx, &format!("wait-{first}-allow")).center();
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        press(vcx, at, 1, false);
        assert!(bounds(vcx, &format!("wait-{second}-allow")).contains(&at));
        pin(Some(t0 + std::time::Duration::from_millis(50)));
        press(vcx, at, 1, false);
        assert_eq!(l.answers(40), [("ap1".to_string(), true)], "one Yes");
        assert!(l.listed(&second), "the second question still waits");
        pin(None);
    }

    /// Review N1: the window coming back to the front holds Allow again, however long the row was drawn behind it.
    #[gpui::test]
    fn the_window_coming_to_the_front_holds_allow_again(cx: &mut TestAppContext) {
        let mut l = linked("home-device-front", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        vcx.deactivate_window();
        frames(vcx);
        settle();
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        vcx.update(|w, _| w.activate_window());
        frames(vcx);
        assert!(vcx.update(|w, _| w.is_window_active()), "in front again");
        click(vcx, &format!("wait-{item}-allow"));
        assert!(
            l.answers(40).is_empty(),
            "nothing just after it came to the front"
        );
        pin(Some(t0 + PAST));
        click(vcx, &format!("wait-{item}-allow"));
        assert_eq!(l.answers(40), [("ap1".to_string(), true)]);
        pin(None);
    }

    /// Review N1: the detail sheet's Allow waits from the sheet's first draw; the row under it settling earlier counts
    /// for nothing. A key on it says to click (review N7).
    #[gpui::test]
    fn the_sheets_allow_waits_from_its_first_draw(cx: &mut TestAppContext) {
        let mut l = linked("home-device-sheet-quick", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        settle();
        let row = bounds(vcx, &format!("wait-row-{item}"));
        let t0 = nova_kit::motion::now();
        pin(Some(t0));
        vcx.simulate_click(gpui::point(row.left() + nova_kit::units::u(300.), row.center().y), Modifiers::none());
        // The sheet rises as it opens; its clock starts again until it rests. On this clock the rise is over.
        let rests = t0 + std::time::Duration::from_secs(1);
        pin(Some(rests));
        frames(vcx);
        assert!(sheet_open(vcx));
        click(vcx, "wait-detail-allow");
        assert!(l.answers(40).is_empty(), "the sheet just opened");
        assert!(sheet_open(vcx), "and stays");
        assert_eq!(
            toasts(vcx).last().map(String::as_str),
            Some(super::super::waiting::JUST_SHOWN)
        );
        key(vcx, "space"); // the press left Allow focused
        assert_eq!(
            toasts(vcx).last().map(String::as_str),
            Some(super::super::waiting::CLICK_ALLOW),
            "a key says to click"
        );
        assert!(
            l.answers(40).is_empty() && sheet_open(vcx),
            "and answers nothing"
        );
        // Review40: the window goes behind with the sheet open; the press that brings it forward is held past the
        // guard's 500 ms while the sheet draws in front, then let go on Allow (Windows' order, either order).
        pin(None);
        for activation_first in [false, true] {
            vcx.deactivate_window();
            frames(vcx);
            settle();
            frames(vcx);
            let at = bounds(vcx, "wait-detail-allow").center();
            activating_press(
                vcx,
                at,
                Activating {
                    activation_first,
                    frames_between: true,
                    held: true,
                    first_mouse: false,
                },
            );
            assert!(l.answers(40).is_empty(), "the held press that brought the window forward allowed nothing (activation first: {activation_first})");
            assert!(sheet_open(vcx), "and the sheet stays");
        }
        settle();
        click(vcx, "wait-detail-allow");
        assert_eq!(l.answers(40), [("ap1".to_string(), true)]);
        assert!(!sheet_open(vcx));
    }

    /// Deny by keyboard stays a No (a control: a No is never held): the sheet's second pill, Enter.
    #[gpui::test]
    fn deny_by_keyboard_in_the_sheet_is_a_no(cx: &mut TestAppContext) {
        let mut l = linked("home-device-denykey", cx);
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        let row = bounds(vcx, &format!("wait-row-{item}"));
        vcx.simulate_click(
            gpui::point(row.left() + nova_kit::units::u(300.), row.center().y),
            Modifiers::none(),
        );
        frames(vcx);
        key(vcx, "tab");
        key(vcx, "tab");
        key(vcx, "enter");
        assert_eq!(l.answers(40), [("ap1".to_string(), false)]);
        assert!(!sheet_open(vcx));
    }

    /// Review N5: the sheet shows one question and answers only it. Open on "Use notepad.exe on Home PC?"; the runner
    /// resolves that id and the sheet closes; asked again under the same id with other words, it is another row, and
    /// the first one's Allow answers nothing.
    #[gpui::test]
    fn the_sheet_closes_when_its_question_leaves_and_never_answers_another(
        cx: &mut TestAppContext,
    ) {
        use nova_data::sequence_core::approval::Decision;
        let mut l = linked("home-device-sheet", cx);
        let b = l.b.clone();
        let item = l.raise("ap1");
        let (_nova, vcx) = needs_you(cx);
        settle();
        let row = bounds(vcx, &format!("wait-row-{item}"));
        vcx.simulate_click(
            gpui::point(row.left() + nova_kit::units::u(300.), row.center().y),
            Modifiers::none(),
        );
        frames(vcx);
        assert!(sheet_open(vcx));
        l.event(AgentEvent::ApprovalResolved {
            id: "ap1".into(),
            decision: Decision::Deny,
        });
        assert!(live(vcx, &mut l, |r| !r.contains(&item)), "the row left");
        frames(vcx);
        assert!(!sheet_open(vcx), "and its sheet with it");
        let input = json!({ "action": "click", "target": { "exe": "cmd.exe" } });
        l.event(AgentEvent::Approval {
            id: "ap1".into(),
            label: "Use cmd.exe on Home PC?".into(),
            tool: "mcp__seq__computer".into(),
            input,
        });
        assert!(live(vcx, &mut l, |r| !r.is_empty()), "asked again");
        let now = rows(vcx);
        assert_eq!(now.len(), 1);
        assert_ne!(
            now[0], item,
            "other words under the same id are another row"
        );
        settle();
        assert_eq!(
            vcx.update(|_, cx| real::perform(&b, &item, "allow", cx)),
            Err(QUESTION_GONE.to_string())
        );
        assert!(
            l.answers(40).is_empty(),
            "the first one's Allow answered nothing"
        );
    }

    /// No peer node: nothing is listed, a `device:` row answers nothing and says the sentence; a store item never
    /// takes the device path.
    #[gpui::test]
    fn a_device_answer_fails_closed_without_its_question(cx: &mut TestAppContext) {
        let (api, b) = boot("home-device-none", cx);
        assert!(
            api.device_questions().is_empty(),
            "peer chats not started: nothing to answer"
        );
        assert_eq!(
            cx.update(|cx| real::perform(&b, "device:c2:r1:ap1", "allow", cx)),
            Err(QUESTION_GONE.to_string())
        );
        let store = cx
            .update(|cx| real::perform(&b, "approval:ap1", "allow", cx))
            .unwrap_err();
        assert_ne!(
            store, QUESTION_GONE,
            "a store item is the store's to answer"
        );
    }

    /// 793's reviewer's own cases (written before reading the builder's): Allow acts only on a
    /// deliberate press, made settled on a window in front, and answers once.
    mod r793 {
        use super::*;
        use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point};
        use std::time::Instant;

        fn down(vcx: &mut VisualTestContext, at: Point<Pixels>, first: bool) {
            vcx.simulate_event(MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
                first_mouse: first,
            });
        }
        fn up(vcx: &mut VisualTestContext, at: Point<Pixels>) {
            vcx.simulate_event(MouseUpEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
            });
        }
        fn active(vcx: &mut VisualTestContext) -> bool {
            vcx.update(|w, _| w.is_window_active())
        }
        fn front(vcx: &mut VisualTestContext) {
            vcx.update(|w, _| w.activate_window());
            vcx.run_until_parked();
        }
        fn allow(item: &str) -> String {
            format!("wait-{item}-allow")
        }

        /// One question listed, Home in front, its row settled on a pinned clock at `t0 + PAST`.
        fn one(name: &str, cx: &mut TestAppContext) -> (Linked, String, Instant) {
            let mut l = linked(name, cx);
            let item = l.raise("ap1");
            settle();
            (l, item, nova_kit::motion::now())
        }

        #[derive(Clone, Copy, Debug)]
        enum Order {
            /// Windows: GPUI hears of the activation only after the press is handled.
            After,
            /// GPUI hears of it before the press.
            Before,
            /// macOS: the activating press carries first_mouse.
            FirstMouse,
        }

        /// RV1 to RV3: the press that brings the window forward, held past the wait, then let go: nothing.
        #[gpui::test]
        fn rv_held_activating_press_allows_nothing(cx: &mut TestAppContext) {
            let (mut l, item, t0) = one("r793-held", cx);
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&item)));
            pin(Some(t0));
            frames(vcx);
            let mut t = t0;
            for how in [Order::After, Order::Before, Order::FirstMouse] {
                t += PAST;
                pin(Some(t));
                frames(vcx);
                let at = bounds(vcx, &allow(&item)).center();
                vcx.deactivate_window();
                frames(vcx);
                assert!(!active(vcx), "{how:?}: behind");
                match how {
                    Order::After => {
                        down(vcx, at, false);
                        front(vcx);
                    }
                    Order::Before => {
                        front(vcx);
                        down(vcx, at, false);
                    }
                    Order::FirstMouse => {
                        front(vcx);
                        down(vcx, at, true);
                    }
                }
                assert!(active(vcx), "{how:?}: in front while held");
                frames(vcx);
                t += PAST * 3;
                pin(Some(t));
                frames(vcx);
                up(vcx, at);
                frames(vcx);
                assert_eq!(
                    l.answers(10),
                    vec![],
                    "{how:?}: the held activating press allowed nothing"
                );
                assert!(l.listed(&item), "{how:?}: still waits");
            }
            // Control: settled in front, one deliberate click answers once.
            t += PAST;
            pin(Some(t));
            frames(vcx);
            let at = bounds(vcx, &allow(&item)).center();
            press(vcx, at, 1, false);
            assert_eq!(
                l.answers(30),
                vec![("ap1".to_string(), true)],
                "the control click answers"
            );
            pin(None);
        }

        /// Probe: in the test platform `activate_window` inside one update reaches GPUI only after that update, so a
        /// press dispatched in the same update after it is still handled with the window behind.
        #[gpui::test]
        fn rv_probe_activation_in_the_same_update_is_deferred(cx: &mut TestAppContext) {
            let _l = linked("r793-probe", cx);
            let (_nova, vcx) = needs_you(cx);
            vcx.deactivate_window();
            frames(vcx);
            assert!(!active(vcx));
            let seen = vcx.update(|w, _| {
                w.activate_window();
                w.is_window_active()
            });
            assert!(!seen, "activation is deferred past the update");
            vcx.run_until_parked();
            assert!(active(vcx), "and lands once parked");
        }

        /// RV11 (hunt): Q1's sheet stays open a while over Needs you; one click on the scrim, over Q2's Allow, closes
        /// it; a single click a moment later, a few pixels over (not a double click), lands on Q2's Allow, which was
        /// drawn under the scrim all along.
        #[gpui::test]
        fn rv_an_allow_the_sheet_uncovers_a_moment_ago(cx: &mut TestAppContext) {
            let mut l = linked("r793-scrim", cx);
            let a = l.raise("ap1");
            let b = l.raise("ap2");
            settle();
            let t0 = nova_kit::motion::now();
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&a) && r.contains(&b)));
            pin(Some(t0));
            frames(vcx);
            let pb = bounds(vcx, &allow(&b)).center();
            click(vcx, &format!("wait-title-{a}"));
            frames(vcx);
            assert!(sheet_open(vcx), "Q1's sheet is open");
            pin(Some(t0 + PAST * 3));
            frames(vcx);
            let sheet = bounds(vcx, "wait-detail-root");
            assert!(
                !sheet.contains(&pb),
                "Q2's Allow lies outside the sheet, under the scrim: {sheet:?} {pb:?}"
            );
            press(vcx, pb, 1, false);
            assert!(!sheet_open(vcx), "the click on the scrim closed the sheet");
            assert_eq!(
                l.answers(10),
                vec![],
                "the dismissing click answers nothing"
            );
            pin(Some(t0 + PAST * 3 + std::time::Duration::from_millis(100)));
            frames(vcx);
            let p2 = gpui::point(pb.x + gpui::px(5.), pb.y);
            assert!(bounds(vcx, &allow(&b)).contains(&p2));
            press(vcx, p2, 1, false);
            let got = l.answers(20);
            eprintln!("RV11 answers 100 ms after the sheet closed: {got:?}");
            pin(None);
            assert_eq!(
                got,
                vec![],
                "an Allow the sheet uncovered 100 ms ago allows nothing"
            );
        }

        /// RV12: a settled press on the upper row's Allow; while it is held that question leaves and the lower row moves
        /// up under the pointer; the release on the lower row's Allow answers nothing.
        #[gpui::test]
        fn rv_release_on_the_row_that_moved_under_the_press(cx: &mut TestAppContext) {
            use nova_data::sequence_core::approval::Decision;
            let mut l = linked("r793-under", cx);
            let a = l.raise("ap1");
            let b = l.raise("ap2");
            settle();
            let t0 = nova_kit::motion::now();
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&a) && r.contains(&b)));
            pin(Some(t0));
            frames(vcx);
            pin(Some(t0 + PAST));
            frames(vcx);
            let (pa, pb) = (
                bounds(vcx, &allow(&a)).center(),
                bounds(vcx, &allow(&b)).center(),
            );
            let (upper, upper_id, lower) = if pa.y < pb.y {
                (pa, "ap1", b.clone())
            } else {
                (pb, "ap2", a.clone())
            };
            let upper_item = if upper_id == "ap1" {
                a.clone()
            } else {
                b.clone()
            };
            down(vcx, upper, false);
            l.event(AgentEvent::ApprovalResolved {
                id: upper_id.into(),
                decision: Decision::Deny,
            });
            assert!(live(vcx, &mut l, |r| !r.contains(&upper_item)));
            pin(Some(t0 + PAST * 3));
            frames(vcx);
            assert!(
                bounds(vcx, &allow(&lower)).contains(&upper),
                "the lower row's Allow is under the held press now"
            );
            up(vcx, upper);
            frames(vcx);
            assert_eq!(
                l.answers(10),
                vec![],
                "released on the row that moved under it: nothing"
            );
            pin(None);
        }

        struct Blank;
        impl gpui::Render for Blank {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                gpui::div()
            }
        }

        /// RV4: Home behind a second window of the app; the press that brings Home forward, quick or held: nothing.
        #[gpui::test]
        fn rv_second_window_press_allows_nothing(cx: &mut TestAppContext) {
            use gpui::AppContext as _;
            let (mut l, item, t0) = one("r793-second", cx);
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&item)));
            pin(Some(t0));
            frames(vcx);
            let mut t = t0 + PAST;
            pin(Some(t));
            frames(vcx);
            let at = bounds(vcx, &allow(&item)).center();
            for held in [false, true] {
                let other = vcx.update(|_, cx| {
                    cx.open_window(gpui::WindowOptions::default(), |_, cx| cx.new(|_| Blank))
                        .unwrap()
                });
                vcx.update(|_, cx| other.update(cx, |_, w, _| w.activate_window()).unwrap());
                vcx.run_until_parked();
                frames(vcx);
                assert!(!active(vcx), "held={held}: Home behind the other window");
                t += PAST;
                pin(Some(t));
                frames(vcx);
                down(vcx, at, false);
                front(vcx);
                frames(vcx);
                if held {
                    t += PAST * 2;
                    pin(Some(t));
                    frames(vcx);
                }
                up(vcx, at);
                frames(vcx);
                assert_eq!(
                    l.answers(10),
                    vec![],
                    "held={held}: the press from behind the other window allowed nothing"
                );
                vcx.update(|_, cx| other.update(cx, |_, w, _| w.remove_window()).unwrap());
                vcx.run_until_parked();
            }
            front(vcx);
            frames(vcx);
            t += PAST;
            pin(Some(t));
            frames(vcx);
            assert!(active(vcx));
            press(vcx, at, 1, false);
            assert_eq!(
                l.answers(30),
                vec![("ap1".to_string(), true)],
                "the control click answers"
            );
            pin(None);
        }

        /// RV5: the sheet's Allow, pressed from behind and held past the wait: nothing, the sheet stays; then a settled
        /// click answers once and closes it.
        #[gpui::test]
        fn rv_sheet_held_activating_press_allows_nothing(cx: &mut TestAppContext) {
            let (mut l, item, t0) = one("r793-sheet", cx);
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&item)));
            pin(Some(t0));
            frames(vcx);
            click(vcx, &format!("wait-title-{item}"));
            frames(vcx);
            assert!(sheet_open(vcx), "the row's click opens its sheet");
            let mut t = t0;
            for how in [Order::After, Order::Before] {
                t += PAST;
                pin(Some(t));
                frames(vcx);
                let at = bounds(vcx, "wait-detail-allow").center();
                vcx.deactivate_window();
                frames(vcx);
                match how {
                    Order::After => {
                        down(vcx, at, false);
                        front(vcx);
                    }
                    _ => {
                        front(vcx);
                        down(vcx, at, false);
                    }
                }
                frames(vcx);
                t += PAST * 3;
                pin(Some(t));
                frames(vcx);
                up(vcx, at);
                frames(vcx);
                assert_eq!(
                    l.answers(10),
                    vec![],
                    "{how:?}: the sheet's held activating press allowed nothing"
                );
                assert!(sheet_open(vcx), "{how:?}: the sheet stays");
            }
            t += PAST;
            pin(Some(t));
            frames(vcx);
            let at = bounds(vcx, "wait-detail-allow").center();
            press(vcx, at, 1, false);
            assert_eq!(
                l.answers(30),
                vec![("ap1".to_string(), true)],
                "the control click answers once"
            );
            assert!(!sheet_open(vcx), "and closes the sheet");
            pin(None);
        }

        /// RV6: a focused Allow (pressed, dragged off, let go elsewhere) takes Return and Space as nothing, on the row
        /// and in the sheet.
        #[gpui::test]
        fn rv_keys_on_a_focused_allow_allow_nothing(cx: &mut TestAppContext) {
            let (mut l, item, t0) = one("r793-keys", cx);
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&item)));
            pin(Some(t0));
            frames(vcx);
            pin(Some(t0 + PAST));
            frames(vcx);
            let at = bounds(vcx, &allow(&item)).center();
            down(vcx, at, false);
            let off = gpui::point(at.x - gpui::px(400.), at.y + gpui::px(300.));
            vcx.simulate_event(gpui::MouseMoveEvent {
                position: off,
                modifiers: Modifiers::none(),
                pressed_button: Some(MouseButton::Left),
            });
            up(vcx, off);
            frames(vcx);
            for k in ["enter", "space"] {
                key(vcx, k);
            }
            assert_eq!(
                l.answers(10),
                vec![],
                "keys on the row's focused Allow allow nothing"
            );
            click(vcx, &format!("wait-title-{item}"));
            frames(vcx);
            assert!(sheet_open(vcx));
            pin(Some(t0 + PAST * 3));
            frames(vcx);
            for k in ["tab", "enter", "space", "tab", "space", "enter"] {
                key(vcx, k);
            }
            let got = l.answers(10);
            assert!(
                !got.iter().any(|(_, yes)| *yes),
                "keys in the sheet allow nothing (a No by key is by design): {got:?}"
            );
            pin(None);
        }

        /// RV7: a press on one row's Allow let go on another's (both settled) answers neither; RV8: a press on a row
        /// drawn a moment ago, held until it settles: nothing.
        #[gpui::test]
        fn rv_cross_row_and_unsettled_press_allow_nothing(cx: &mut TestAppContext) {
            let mut l = linked("r793-cross", cx);
            let a = l.raise("ap1");
            let b = l.raise("ap2");
            settle();
            let t0 = nova_kit::motion::now();
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&a) && r.contains(&b)));
            pin(Some(t0));
            frames(vcx);
            pin(Some(t0 + PAST));
            frames(vcx);
            let (pa, pb) = (
                bounds(vcx, &allow(&a)).center(),
                bounds(vcx, &allow(&b)).center(),
            );
            assert_ne!(pa, pb);
            down(vcx, pa, false);
            vcx.simulate_event(gpui::MouseMoveEvent {
                position: pb,
                modifiers: Modifiers::none(),
                pressed_button: Some(MouseButton::Left),
            });
            up(vcx, pb);
            frames(vcx);
            down(vcx, pb, false);
            vcx.simulate_event(gpui::MouseMoveEvent {
                position: pa,
                modifiers: Modifiers::none(),
                pressed_button: Some(MouseButton::Left),
            });
            up(vcx, pa);
            frames(vcx);
            assert_eq!(
                l.answers(10),
                vec![],
                "a press on one row let go on another answers neither"
            );

            // RV8: the window comes forward by other means (rows forgotten), they are drawn again a moment ago, the press
            // goes down on the unsettled row and is held until it has settled.
            vcx.deactivate_window();
            frames(vcx);
            pin(Some(t0 + PAST * 2));
            front(vcx);
            frames(vcx);
            down(vcx, pa, false);
            pin(Some(t0 + PAST * 4));
            frames(vcx);
            up(vcx, pa);
            frames(vcx);
            assert_eq!(
                l.answers(10),
                vec![],
                "a press on an unsettled row, let go after it settled, allows nothing"
            );

            // RV9: a settled press, the window goes behind and comes back while it is held: nothing.
            pin(Some(t0 + PAST * 6));
            frames(vcx);
            down(vcx, pa, false);
            vcx.deactivate_window();
            frames(vcx);
            front(vcx);
            pin(Some(t0 + PAST * 8));
            frames(vcx);
            up(vcx, pa);
            frames(vcx);
            assert_eq!(
                l.answers(10),
                vec![],
                "a press held while the window went behind and came back allows nothing"
            );

            // Control: a settled click on b answers b once; then a on its own.
            pin(Some(t0 + PAST * 10));
            frames(vcx);
            let pb = bounds(vcx, &allow(&b)).center();
            press(vcx, pb, 1, false);
            assert_eq!(
                l.answers(30),
                vec![("ap2".to_string(), true)],
                "the control click answers b only"
            );
            pin(None);
        }

        /// RV10: a settled press on ap2's Allow; while it is held the row above leaves, so ap2 moves up and its Allow is
        /// no longer under the pointer; the release answers nothing; then two quick settled clicks answer once.
        #[gpui::test]
        fn rv_row_moving_while_held_and_twice(cx: &mut TestAppContext) {
            use nova_data::sequence_core::approval::Decision;
            let mut l = linked("r793-move", cx);
            let a = l.raise("ap1");
            let b = l.raise("ap2");
            settle();
            let t0 = nova_kit::motion::now();
            let (_nova, vcx) = needs_you(cx);
            assert!(live(vcx, &mut l, |r| r.contains(&a) && r.contains(&b)));
            pin(Some(t0));
            frames(vcx);
            pin(Some(t0 + PAST));
            frames(vcx);
            let (pa, pb) = (
                bounds(vcx, &allow(&a)).center(),
                bounds(vcx, &allow(&b)).center(),
            );
            let lower = if pa.y > pb.y { (&a, pa) } else { (&b, pb) };
            let upper_id = if pa.y > pb.y { "ap2" } else { "ap1" };
            down(vcx, lower.1, false);
            l.event(AgentEvent::ApprovalResolved {
                id: upper_id.into(),
                decision: Decision::Deny,
            });
            let upper_item = if pa.y > pb.y { b.clone() } else { a.clone() };
            assert!(live(vcx, &mut l, |r| !r.contains(&upper_item)));
            frames(vcx);
            pin(Some(t0 + PAST * 3));
            frames(vcx);
            up(vcx, lower.1);
            frames(vcx);
            assert_eq!(
                l.answers(10),
                vec![],
                "the release after the row moved answers nothing"
            );
            let left = lower.0.clone();
            let at = bounds(vcx, &allow(&left)).center();
            pin(Some(t0 + PAST * 5));
            frames(vcx);
            press(vcx, at, 1, false);
            press(vcx, at, 1, false);
            let lower_id = if upper_id == "ap1" { "ap2" } else { "ap1" };
            assert_eq!(
                l.answers(30),
                vec![(lower_id.to_string(), true)],
                "two quick settled clicks answer once"
            );
            let _ = Instant::now();
            pin(None);
        }
    }

    /// 849: an Allow anything was drawn over (a toast, a sheet's scrim, a menu and its click-away catcher) is not
    /// settled; its clock starts again from the first frame that draws it with nothing over it.
    mod covered {
        use super::*;
        use gpui::{IntoElement, Styled};
        use nova_kit::overlays::{Align, Overlay, Placement, Side};
        use std::time::Duration;

        fn allow(item: &str) -> String {
            format!("wait-{item}-allow")
        }

        /// The newest toast drawn in the last frame.
        fn toast(vcx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
            (1..50)
                .rev()
                .find_map(|i| vcx.debug_bounds(Box::leak(format!("toast-{i}").into_boxed_str())))
        }

        /// R40-6: the refusal of the third row rises clear of it, over the second row's Allow, for its whole life; the
        /// click just after it is gone allows nothing, the one a wait later answers.
        #[gpui::test]
        fn an_allow_a_toast_covered_waits_again_once_it_is_gone(cx: &mut TestAppContext) {
            let mut l = linked("home-device-849-toast", cx);
            let items: Vec<String> = (1..=3).map(|i| l.raise(&format!("ap{i}"))).collect();
            let (_nova, vcx) = needs_you(cx);
            settle();
            let t0 = nova_kit::motion::now();
            let at = |ms: u64| pin(Some(t0 + Duration::from_millis(ms)));
            at(0);
            vcx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(420.)));
            frames(vcx);
            let (third, second) = (
                bounds(vcx, &allow(&items[2])),
                bounds(vcx, &allow(&items[1])),
            );
            press(vcx, third.center(), 1, false);
            assert_eq!(
                toasts(vcx).last().map(String::as_str),
                Some(super::super::super::waiting::JUST_SHOWN),
                "moved by the resize: held"
            );
            at(PAST.as_millis() as u64);
            frames(vcx);
            let over = toast(vcx).expect("the refusal is drawn");
            assert!(
                over.intersects(&second) && !over.intersects(&third),
                "R40-6's layout: clear of its row, over the row above's Allow: {over:?} {second:?}"
            );
            let mut gone = None;
            for ms in (4_000..5_000).step_by(25) {
                at(ms);
                frames(vcx);
                if toast(vcx).is_none() {
                    gone = Some(ms);
                    break;
                }
            }
            let gone = gone.expect("the refusal leaves after its dwell");
            assert!(l.answers(10).is_empty());
            at(gone + 100);
            frames(vcx);
            press(vcx, second.center(), 1, false);
            assert!(
                l.answers(40).is_empty(),
                "an Allow the toast uncovered 100 ms ago allows nothing"
            );
            assert_eq!(
                toasts(vcx).last().map(String::as_str),
                Some(super::super::super::waiting::JUST_SHOWN),
                "and says why"
            );
            at(gone + 100 + PAST.as_millis() as u64);
            frames(vcx);
            press(vcx, second.center(), 1, false);
            assert_eq!(
                l.answers(40),
                [("ap2".to_string(), true)],
                "a wait later, uncovered, one click answers"
            );
            pin(None);
        }

        /// A menu hung under the row's title: while it is open its click-away catcher covers every row. The press on
        /// Allow that closes it, and a click on Allow 100 ms later, allow nothing; a wait later one click answers.
        #[gpui::test]
        fn an_allow_a_menu_covered_waits_again_once_it_closes(cx: &mut TestAppContext) {
            let mut l = linked("home-device-849-menu", cx);
            let item = l.raise("ap1");
            let (_nova, vcx) = needs_you(cx);
            settle();
            let t0 = nova_kit::motion::now();
            pin(Some(t0));
            frames(vcx);
            let (title, at) = (
                bounds(vcx, &format!("wait-title-{item}")),
                bounds(vcx, &allow(&item)).center(),
            );
            vcx.update(|w, cx| {
                let anchor = nova_kit::overlays::to_layer(title, cx);
                let menu = Overlay::popover(
                    "menu-849",
                    anchor,
                    Placement::new(Side::Bottom, Align::Start),
                    |_, _| {
                        gpui::div()
                            .w(nova_kit::u(200.))
                            .h(nova_kit::u(MENU_PROBE_H))
                            .into_any_element()
                    },
                );
                nova_kit::overlays::open(menu, w, cx);
            });
            let open = |vcx: &mut VisualTestContext| {
                vcx.update(|_, cx| nova_kit::overlays::is_open("menu-849", cx))
            };
            frames(vcx);
            pin(Some(t0 + PAST * 3));
            frames(vcx);
            assert!(open(vcx), "the menu stayed open a while");
            assert!(
                !bounds(vcx, "overlay-surface").contains(&at),
                "Allow lies outside the menu, under its catcher"
            );
            press(vcx, at, 1, false);
            assert!(!open(vcx), "the press on Allow closed the menu");
            assert!(l.answers(10).is_empty(), "and answered nothing");
            pin(Some(t0 + PAST * 3 + Duration::from_millis(100)));
            frames(vcx);
            press(vcx, at, 1, false);
            assert!(
                l.answers(40).is_empty(),
                "an Allow the menu uncovered 100 ms ago allows nothing"
            );
            pin(Some(t0 + PAST * 4 + Duration::from_millis(100)));
            frames(vcx);
            press(vcx, at, 1, false);
            assert_eq!(
                l.answers(40),
                [("ap1".to_string(), true)],
                "a wait later one click answers"
            );
            pin(None);
        }

        /// Control: a toast drawn away from the row covers nothing; the row settles as it always did and one click on
        /// Allow answers once.
        #[gpui::test]
        fn an_allow_nothing_covers_settles_as_before(cx: &mut TestAppContext) {
            let mut l = linked("home-device-849-control", cx);
            let item = l.raise("ap1");
            let (_nova, vcx) = needs_you(cx);
            settle();
            let t0 = nova_kit::motion::now();
            pin(Some(t0));
            vcx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
            frames(vcx);
            vcx.update(|_, cx| {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::info("Saved"), cx)
            });
            frames(vcx);
            pin(Some(t0 + PAST));
            frames(vcx);
            let (row, at) = (
                bounds(vcx, &format!("wait-row-{item}")),
                bounds(vcx, &allow(&item)).center(),
            );
            let away = toast(vcx).expect("the toast is drawn as the click lands");
            assert!(
                !away.intersects(&row),
                "away from the row: {away:?} {row:?}"
            );
            press(vcx, at, 1, false);
            assert_eq!(
                l.answers(40),
                [("ap1".to_string(), true)],
                "settled, uncovered: one click answers"
            );
            pin(None);
        }
    }
}

/// 826: Home's Open on a Pilot's DM that waits opens the DM, never `# Scout` channel chrome
/// with reactions; a plain thread's Open still opens its channel.
#[gpui::test]
fn opening_a_waiting_pilots_dm_from_home_opens_the_dm(cx: &mut TestAppContext) {
    use nova_data::sequence_core::teammates::Draft;
    use nova_shell::Route;
    let (api, b) = boot("home-826-open", cx);
    let mate = api
        .teammate_save(
            Draft {
                name: "Scout".into(),
                agent: "claude".into(),
                ..Draft::default()
            },
            None,
            None,
        )
        .unwrap()
        .id;
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let plain = {
        let s = api.store.lock().unwrap();
        let plain = s.create_thread("Pick a font", "claude", None).unwrap();
        for t in [dm, plain] {
            s.set_status(t, "waiting").unwrap();
        }
        plain
    };
    let dm_open = cx.update(|cx| real::perform(&b, &format!("chat:{dm}"), "open", cx));
    assert_eq!(
        dm_open,
        Ok(Next::Go(Route::Dm(mate.into()))),
        "a DM's Open opens the DM"
    );
    let plain_open = cx.update(|cx| real::perform(&b, &format!("chat:{plain}"), "open", cx));
    assert_eq!(
        plain_open,
        Ok(Next::Go(Route::Channel(
            crate::real::thread_key(plain).into()
        ))),
        "control: a thread's Open opens it"
    );
}

/// One-click switch: on Home > Usage the account a new chat runs on is marked, and one click on another account of the
/// same provider makes that one the default.
#[gpui::test]
fn one_click_makes_an_account_the_default(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    use nova_data::seq_shell::accounts::NewAccount;
    let (api, _b) = boot("usage-one-click", cx);
    let work = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap().id;
    let home = api.accounts_add("claude", "Home", NewAccount::CliSignIn).unwrap().id;
    let default = |api: &Api| -> Option<String> {
        api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts).find(|a| a.is_default).map(|a| a.id)
    };
    let before = default(&api).expect("one claude account is the default");
    let other = if before == work { home.clone() } else { work.clone() };
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.update(|w, cx| super::open_tab(Tab::Usage, w, cx));
    vcx.update(|w, cx| super::update(w, cx, |s| s.usage_view = super::UsageView::Limits));
    vcx.run_until_parked();
    let sel = |p: &str, id: &str| -> &'static str { Box::leak(format!("usage-{p}-{id}").into_boxed_str()) };
    assert!(vcx.debug_bounds(sel("in-use", &before)).is_some(), "the default is marked");
    assert!(vcx.debug_bounds(sel("use", &before)).is_none(), "no Use on the default");
    let press = vcx.debug_bounds(sel("use", &other)).expect("Use on the other account");
    vcx.simulate_click(press.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(default(&api), Some(other.clone()), "one click made it the default");
    assert!(vcx.debug_bounds(sel("in-use", &other)).is_some(), "and the page marks it");
}

/// The bottom of usage did not load right away. The profile popover read the accounts, their plan limits
/// and all of today's usage on the UI thread, again on every frame it drew. It opens at once on a calm placeholder (or
/// the copy read last), reads once in the background, and a redraw reads nothing; opened again, the kept rows show at
/// once.
#[gpui::test]
fn the_usage_popover_opens_at_once_and_reads_behind(cx: &mut TestAppContext) {
    use crate::pages::foundations::usage_corner::{corner_reads, open, set_fake_limits};
    use nova_data::seq_shell::accounts::{AccountPlanLimit, LimitState, NewAccount, PlanLimit};
    use nova_kit::overlays::place::Rect;
    let (api, _b) = boot("usage-corner-kept", cx);
    let acc = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap().id;
    let limit = PlanLimit { provider: "claude".into(), account_label: "Work".into(), plan: None, used_pct: 40.0, window: nova_data::seq_usage::WindowKind::FiveHour, resets_at: None };
    cx.update(|cx| set_fake_limits(vec![AccountPlanLimit { account_id: acc.clone(), limit: Some(limit), reason: None, state: LimitState::Fresh }], cx));
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let row: &'static str = Box::leak(format!("usage-row-{acc}").into_boxed_str());
    let reads = corner_reads();
    vcx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(vcx.debug_bounds("usage-corner-loading").is_some() || vcx.debug_bounds(row).is_some(), "something calm at once");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds(row).is_some(), "the account's line once read");
    assert!(vcx.debug_bounds("usage-corner-loading").is_none());
    let after = corner_reads();
    assert!(after - reads <= 2, "one read on opening (and the launch's warm read): {}", after - reads);
    for _ in 0..3 {
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
    }
    assert_eq!(corner_reads(), after, "a redraw reads nothing");
    vcx.update(nova_kit::overlays::close);
    vcx.run_until_parked();
    vcx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(vcx.debug_bounds(row).is_some(), "opened again: the kept line at once");
}

/// On the person's data the popover's refresh waits for the limits probe (a test's
/// data asks no CLI) and then reads the popover's rows again, once, in the background; the button is back when done.
#[gpui::test]
fn the_usage_popovers_refresh_reads_its_rows_again_on_real_data(cx: &mut TestAppContext) {
    use crate::pages::foundations::usage_corner::{corner_reads, open, refreshing};
    use nova_data::seq_shell::accounts::NewAccount;
    use nova_kit::overlays::place::Rect;
    let (api, _b) = boot("usage-corner-refresh", cx);
    let acc = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap().id;
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let row: &'static str = Box::leak(format!("usage-row-{acc}").into_boxed_str());
    assert!(vcx.debug_bounds(row).is_some(), "the account's row");
    let reads = corner_reads();
    let button = vcx.debug_bounds("usage-corner-refresh").expect("the refresh");
    vcx.simulate_click(button.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert_eq!(corner_reads(), reads + 1, "the rows read again once");
    assert!(!vcx.update(|_, cx| refreshing(cx)), "done");
    assert!(vcx.debug_bounds("usage-corner-refresh").is_some() && vcx.debug_bounds(row).is_some(), "the button is back over the rows");
}

/// Usage truth: Home > Usage, the profile popover and the footer ring draw one account list, the core's usage set: the
/// accounts Nova holds whose provider is on. A provider turned off in Settings is on none of them.
#[gpui::test]
fn page_popover_and_ring_list_the_same_accounts(cx: &mut TestAppContext) {
    use crate::pages::foundations::usage_corner::{entries, marks_of};
    use nova_data::seq_shell::accounts::NewAccount;
    let (api, _b) = boot("usage-one-list", cx);
    let add = |p: &str, name: &str| api.accounts_add(p, name, NewAccount::CliSignIn).unwrap().id;
    let (work, personal) = (add("claude", "Work"), add("codex", "Personal"));
    add("gemini", "Google");
    let data = match api.live.get() {
        Some(l) => l.data.clone(),
        None => nova_data::seq_shell::live::data_dir(),
    };
    std::fs::write(data.join("ui-settings.json"), r#"{"providers.off": "gemini"}"#).unwrap();
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.update(|w, cx| super::open_tab(Tab::Usage, w, cx));
    vcx.run_until_parked();
    let page = vcx.update(|_, cx| state(cx)).plans;
    let ids = |l: &[crate::pages::foundations::usage_corner::Entry]| -> Vec<String> {
        l.iter().map(|e| e.id.clone()).collect()
    };
    assert_eq!(ids(&page), [work, personal], "the page: the enabled accounts");
    let popover = vcx.update(|_, cx| entries(cx));
    assert_eq!(ids(&popover), ids(&page), "the popover lists the page's accounts");
    // Contract change (one ring per signed-in provider; was a segment per account): the pill's rings are
    // the page's providers.
    let rings: Vec<String> = marks_of(&api).iter().map(|m| m.logo.to_string()).collect();
    assert_eq!(rings, page.iter().map(|e| e.logo.clone()).collect::<Vec<_>>(), "the pill has the page's providers");
}

/// All data from the real usage store, nothing made up: the pill's ring reads the window the
/// person's store holds, quiet under 90% with no number, and a new reading (a limits probe, which opening Usage asks
/// for) moves it: at 92% it warns and says 92%. Before, the pill kept what it read until something else redrew the
/// sidebar.
#[gpui::test]
fn the_footer_pill_reads_the_store_and_follows_a_new_reading(cx: &mut TestAppContext) {
    use nova_data::seq_shell::accounts::NewAccount;
    use nova_data::seq_usage::{Freshness, LimitSnapshot, Source, WindowKind};
    let (api, b) = boot("footer-pill-limits", cx);
    let id = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap().id;
    let now = nova_data::now_ms();
    let u = nova_data::seq_usage::Usage::open(b.data.join("usage.db"), nova_data::jiff::tz::TimeZone::system()).unwrap();
    let read = |used: f64, at: i64| LimitSnapshot {
        provider: "claude".into(),
        account_id: id.clone(),
        window: WindowKind::FiveHour,
        used_pct: used,
        resets_at: Some(now + 3 * 3_600_000),
        source: Source::Server,
        observed_at: at,
        freshness: Freshness::Live,
        via: None,
        note: None,
        scope: None,
    };
    u.insert_limit(&read(40.0, now - 60_000)).unwrap();
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let pcts = |vcx: &mut gpui::VisualTestContext| vcx.debug_selectors().into_iter().map(|(s, _)| s).filter(|s| s.starts_with("sb-usage-pct-")).collect::<Vec<_>>();
    assert!(vcx.debug_bounds("sb-usage-tone-claude:ink").is_some(), "control: Claude's ring, quiet at 40%");
    assert!(pcts(vcx).is_empty(), "no number under 90%");
    u.insert_limit(&read(92.0, now)).unwrap();
    let bus = vcx.update(|_, cx| nova_data::bus(cx)).expect("the app's events");
    bus.update(vcx, |_, cx| cx.emit(nova_data::AppEvent { topic: "usage://limits".into(), payload: json!({ "probed": 1 }) }));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(vcx.debug_bounds("sb-usage-tone-claude:warn").is_some(), "the new reading warns");
    assert_eq!(pcts(vcx), ["sb-usage-pct-claude:92%"], "and says its percent");
}

/// 777 round 2: Home > Usage reads the accounts and their plan limits when the view opens, in the background, and
/// draws that copy, so a redraw (a chip's hover) reads neither the accounts store nor `usage.db`. Counted with
/// `providers::reads` (the old per-frame path read the accounts through it) and `usage_corner::plan_reads`.
#[gpui::test]
fn the_usage_view_reads_the_plans_on_opening_and_a_redraw_reads_nothing(cx: &mut TestAppContext) {
    use crate::pages::foundations::usage_corner::{plan_reads, set_fake_limits};
    use crate::pages::settings::provider_reads;
    use nova_data::seq_shell::accounts::{AccountPlanLimit, NewAccount, PlanLimit};
    let (api, _b) = boot("home-usage-plans", cx);
    let acc = api
        .accounts_add("claude", "Work", NewAccount::CliSignIn)
        .unwrap()
        .id;
    let now = nova_data::now_ms();
    let limit = PlanLimit {
        provider: "claude".into(),
        account_label: "Work".into(),
        plan: None,
        used_pct: 40.0,
        window: nova_data::seq_usage::WindowKind::FiveHour,
        resets_at: Some(now + 3 * 3_600_000 + 30_000),
    };
    cx.update(|cx| {
        set_fake_limits(
            vec![AccountPlanLimit {
                account_id: acc.clone(),
                limit: Some(limit),
                reason: None,
                state: nova_data::seq_shell::accounts::LimitState::Fresh,
            }],
            cx,
        )
    });
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(
        vcx.update(|_, cx| state(cx)).plans.is_empty(),
        "the overview reads no plans"
    );
    let opened = plan_reads();
    vcx.update(|w, cx| super::open_tab(Tab::Usage, w, cx));
    vcx.run_until_parked();
    assert_eq!(
        plan_reads() - opened,
        1,
        "opening the view reads the plans once"
    );
    let plans = vcx.update(|_, cx| state(cx)).plans;
    let work = plans
        .iter()
        .find(|e| e.id == acc)
        .and_then(|e| e.limit)
        .expect("the account's limit, kept");
    assert_eq!(work.left_pct, 60);
    vcx.update(|w, cx| super::update(w, cx, |s| s.usage_view = super::UsageView::Limits));
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds(Box::leak(format!("limits-section-{acc}").into_boxed_str()))
            .is_some(),
        "the kept plans are drawn"
    );
    let (plans_before, accounts_before) = (plan_reads(), provider_reads());
    for _ in 0..3 {
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
    }
    assert_eq!(
        (
            plan_reads() - plans_before,
            provider_reads() - accounts_before
        ),
        (0, 0),
        "a redraw reads neither the plans nor the accounts"
    );
}

/// Send to from the library (pages-share-plan slice 4): a Pilot's doc's preview has Send to, and its menu sends the
/// doc as a copy into a Pilot's DM.
#[gpui::test]
fn a_library_doc_is_sent_to_a_pilots_dm(cx: &mut TestAppContext) {
    let (api, _b) = boot("home-docs-send", cx);
    let tid = {
        let s = api.store.lock().unwrap();
        let tid = s.create_thread("site-launch", "claude", None).unwrap();
        let a = nova_data::sequence_core::artifacts::publish(
            None,
            Some("Launch brief"),
            "markdown",
            "# Launch\nShip on Friday.",
        )
        .unwrap();
        s.add_artifact(tid, &a.key, &a.title, "", &a.kind, &a.language, &a.content)
            .unwrap();
        tid
    };
    let mate = api
        .teammate_save(
            nova_data::sequence_core::teammates::Draft {
                name: "Scout".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap()
        .id;
    assert_eq!(
        super::docs::send_payload(&format!("artifact:{tid}:launch-brief")),
        Some(crate::chat::send_to::Payload::Artifact {
            from: tid,
            key: "launch-brief".into()
        })
    );
    assert!(
        super::docs::send_payload("shared:abc").is_none(),
        "only a Pilot's doc for now"
    );
    cx.update(|cx| {
        let mut s = state(cx);
        s.tab = Tab::Docs;
        cx.set_global(s);
    });
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx
        .add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let row = vcx.debug_bounds("doc-0").expect("the row");
    vcx.simulate_click(row.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let send = vcx
        .debug_bounds("doc-preview-send")
        .expect("Send to")
        .center();
    vcx.simulate_click(send, gpui::Modifiers::none());
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    let pick = vcx
        .debug_bounds("send-to-menu-send-to-0")
        .expect("the Pilot in the menu")
        .center();
    vcx.simulate_click(pick, gpui::Modifiers::none());
    vcx.run_until_parked();
    let dm = api.teammate_dm(mate, None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    let copy = api.store.lock().unwrap().artifacts(dm).unwrap();
    assert_eq!(
        copy.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(),
        ["launch-brief"],
        "the doc arrived as a copy"
    );
}

/// Nova 0.2.1 crashed on Windows with "no state of type nova_scenes::pages::home::HomeState exists"
/// (crash.log, vendor gpui app.rs). The usage corner (Use on an account, its refresh) and every finished limits probe
/// read the plans again into Home's state, which exists only once Home has been opened. Before that there is nothing to
/// write: Home reads the plans itself when it opens.
#[gpui::test]
fn reading_the_plans_again_before_home_ever_opened_does_not_crash(cx: &mut TestAppContext) {
    let (_api, _b) = boot("home-plans-before-home", cx);
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(!vcx.update(|_, cx| cx.has_global::<HomeState>()), "control: Home has not been opened");
    vcx.update(|_, cx| real::plans_changed(cx));
    vcx.run_until_parked();
    let bus = vcx.update(|_, cx| nova_data::bus(cx)).expect("the app's events");
    bus.update(vcx, |_, cx| cx.emit(nova_data::AppEvent { topic: "usage://limits".into(), payload: json!({ "probed": 1 }) }));
    vcx.run_until_parked();
    assert!(!vcx.update(|_, cx| cx.has_global::<HomeState>()), "nothing made a stand-in Home state either");
    // Home opens afterwards on the store's own data, plans included.
    let s = vcx.update(|_, cx| state(cx));
    assert!(s.real, "Home, opened later, reads the person's store");
}

/// Join and Decline on a friend's workspace invite go to the core's `ws_join` and `ws_decline`, as People's do, and are
/// told apart: Decline starts nothing, Join is also the yes to peer chats on a computer that has not given it (they
/// start), and neither says it worked for an invite the core does not have. Any other word is refused before the core.
#[gpui::test]
fn a_workspace_invite_answered_on_home_reaches_the_core(cx: &mut TestAppContext) {
    use nova_data::seq_shell::peers::net::MemNetwork;
    use std::sync::atomic::{AtomicUsize, Ordering};
    cx.executor().allow_parking();
    let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
    let booted = nova_data::testing::boot_temp_with("home-ws-invite", nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
    cx.update(|cx| nova_data::install(booted, cx));
    let b = cx.update(|cx| back(cx).expect("the app runs on its store"));
    let other = cx.update(|cx| real::perform(&b, "ws:w1", "maybe", cx)).err().unwrap();
    assert_eq!(other, "This app cannot do maybe yet.");
    assert!(cx.update(|cx| real::perform(&b, "ws:w1", "decline", cx)).is_err(), "no such invite here");
    assert_eq!(starts.load(Ordering::SeqCst), 0, "Decline starts nothing");
    assert!(cx.update(|cx| real::perform(&b, "ws:w1", "join", cx)).is_err(), "no such invite here");
    assert_eq!(starts.load(Ordering::SeqCst), 1, "Join is the yes to peer chats, so they start");
}
