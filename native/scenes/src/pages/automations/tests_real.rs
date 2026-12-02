//! Automations on a throwaway store: the list is the person's control plane, create, edit, pause, resume, run now
//! and delete write there, the Pilot and Sandbox pickers offer the person's pilots and sandboxes, and the
//! scheduler's events keep the list live.

use gpui::{Entity, TestAppContext};
use nova_data::serde_json::{self, json, Value};
use nova_data::sequence_core::teammates::Teammate;

use super::data::{Model, Repeat, Runner, Trigger, TriggerKind};
use super::real;
use super::store::{store, Store};
use crate::pages::home::backend::{back, Back};
use crate::pages::home::platform::this_device;

fn boot(tag: &str, cx: &mut TestAppContext) -> (Back, String) {
    cx.update(nova_kit::theme::init);
    let booted = nova_data::testing::boot_temp(tag);
    let project = booted.paths.home.to_string_lossy().into_owned();
    cx.update(|cx| nova_data::install(booted, cx));
    let b = cx.update(|cx| back(cx).expect("the app runs on its store"));
    {
        let s = b.api.store.lock().unwrap();
        s.add_project("site", "Site", &project).unwrap();
        let ada: Teammate = serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "codex", "sandbox": "mac-mini-2" })).unwrap();
        s.put_teammate(&ada).unwrap();
    }
    (b, project)
}

fn stored(b: &Back, project: &str) -> Vec<Value> {
    b.api.control_list("automation".into(), Some(project.into())).unwrap().iter().map(|i| serde_json::to_value(i).unwrap()).collect()
}

fn put(b: &Back, project: &str, item: Value) -> String {
    b.api.control_put(serde_json::from_value(item).unwrap(), Some(project.into())).unwrap().id
}

fn type_in(s: &Entity<Store>, cx: &mut TestAppContext, name: &str, prompt: &str) {
    s.update(cx, |s, cx| {
        let (n, p) = (s.form.name.clone(), s.form.prompt.clone());
        n.update(cx, |f, cx| f.set_text(name.to_string(), cx));
        p.update(cx, |f, cx| f.set_text(prompt.to_string(), cx));
    });
}

#[gpui::test]
fn the_list_is_the_control_plane_and_every_change_is_written_there(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-real", cx);
    let brief = put(
        &b,
        &project,
        json!({ "kind": "automation", "name": "Morning brief", "agent": "codex", "enabled": true,
                "data": { "trigger": { "kind": "schedule", "freq": "weekdays", "time": "08:00" }, "prompt": "Brief me.",
                          "pilot": "ada", "icon": "sun", "last_status": "Done" } }),
    );
    let s = cx.update(store);
    s.read_with(cx, |s, app| {
        assert!(s.back.is_some());
        assert_eq!(s.items.len(), 1, "the person's routines, not the sample");
        let a = &s.items[0];
        assert_eq!((a.id.as_str(), a.name.as_str(), a.prompt.as_str(), a.icon), (brief.as_str(), "Morning brief", "Brief me.", "sun"));
        assert!(matches!(&a.runner, Runner::Mate(m) if m.name.as_ref() == "Ada"));
        let Trigger::Schedule(sc) = &a.trigger else { panic!("a schedule") };
        assert_eq!((sc.repeat, sc.days), (Repeat::Daily, [true, true, true, true, true, false, false]));
        assert_eq!(a.last, "Not run yet");
        // The pickers: the person's pilot, then agents; this device, then the pilot's sandbox.
        assert!(matches!(&s.runners[0], Runner::Mate(m) if m.id.as_ref() == "ada"));
        assert_eq!(s.runners.len(), 1 + Model::ALL.len());
        assert_eq!(s.sandboxes.iter().map(|x| x.to_string()).collect::<Vec<_>>(), [this_device().to_string(), "mac-mini-2".into()]);
        assert_eq!(s.form.name.read(app).text().to_string(), "", "a new routine starts blank, not from the sample");
    });

    // Create: written to the project, run by the pilot's agent.
    type_in(&s, cx, "Nightly tests", "Run the tests and report what fails.");
    let id = s.update(cx, |s, cx| s.create(TriggerKind::Schedule, cx)).expect("created");
    let row = stored(&b, &project).into_iter().find(|i| i["id"] == id).expect("stored");
    assert_eq!((row["name"].as_str(), row["agent"].as_str()), (Some("Nightly tests"), Some("codex")));
    // The zone rides in core's trigger (T37), so the scheduler fires at the form's zone: this computer's by default.
    let zone = real::iana(&real::local_city()).unwrap();
    assert_eq!(row["data"]["trigger"], json!({ "kind": "schedule", "freq": "daily", "time": "09:00", "tz": zone }));
    assert_eq!(row["data"]["pilot"], "ada");
    assert_eq!(row["data"]["prompt"], "Run the tests and report what fails.");

    // Edit: the prompt changes and what the scheduler stored stays.
    s.update(cx, |s, cx| s.edit(&brief, cx)).expect("editable");
    type_in(&s, cx, "Morning brief", "Brief me at eight.");
    assert_eq!(s.update(cx, |s, cx| s.create(TriggerKind::Schedule, cx)).as_deref(), Some(brief.as_str()));
    let row = stored(&b, &project).into_iter().find(|i| i["id"] == brief).unwrap();
    assert_eq!(row["data"]["prompt"], "Brief me at eight.");
    assert_eq!(row["data"]["last_status"], "Done", "an edit keeps the scheduler's own keys");
    assert_eq!(row["data"]["trigger"]["freq"], "weekdays");

    // Pause and resume.
    s.update(cx, |s, cx| s.set_enabled(&brief, false, cx));
    assert_eq!(stored(&b, &project).into_iter().find(|i| i["id"] == brief).unwrap()["enabled"], false);
    s.read_with(cx, |s, _| assert_eq!(s.item(&brief).unwrap().last, "Paused"));
    s.update(cx, |s, cx| s.set_enabled(&brief, true, cx));
    assert_eq!(stored(&b, &project).into_iter().find(|i| i["id"] == brief).unwrap()["enabled"], true);

    // Run now asks the store's scheduler (not running in a test app: refused, nothing faked).
    let a = s.read_with(cx, |s, _| s.item(&brief).cloned().unwrap());
    assert!(real::run_now(&b, &a).is_err());
    s.update(cx, |s, cx| s.run_now(&brief, cx));
    s.read_with(cx, |s, _| assert!(s.item(&brief).unwrap().runs.is_empty(), "no made-up run"));

    // Duplicate (paused) and delete.
    s.update(cx, |s, cx| s.duplicate(&id, cx));
    let copy = stored(&b, &project).into_iter().find(|i| i["name"] == "Nightly tests copy").expect("a copy");
    assert_eq!(copy["enabled"], false);
    s.update(cx, |s, cx| s.delete(&id, cx));
    assert!(stored(&b, &project).iter().all(|i| i["id"] != id));
    s.read_with(cx, |s, _| assert!(s.item(&id).is_none()));
}

#[gpui::test]
fn the_list_follows_the_scheduler(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-live", cx);
    let s = cx.update(store);
    assert!(s.read_with(cx, |s, _| s.items.is_empty()), "nothing stored is an empty list, not the sample");
    put(&b, &project, json!({ "kind": "automation", "name": "Site check", "agent": "claude", "data": { "trigger": { "kind": "manual" }, "prompt": "Check it." } }));
    b.api.events.emit("automation://scheduler", json!({ "state": "active" }));
    cx.run_until_parked();
    s.read_with(cx, |s, _| {
        assert_eq!(s.items.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Site check"]);
        assert!(matches!(s.items[0].trigger, Trigger::Manual(_)));
        assert_eq!(s.items[0].runner, Runner::Model(Model::Sonnet45));
    });
}

/// The window on the person's store at an automations path.
fn window_at<'a>(path: &str, cx: &'a mut TestAppContext) -> (gpui::Entity<crate::Nova>, &'a mut gpui::VisualTestContext) {
    let route = super::route(path);
    let (nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
    cx.run_until_parked();
    (nova, cx)
}

fn click(cx: &mut gpui::VisualTestContext, sel: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// 305 on the person's store: Repo offers their Git folders, a new git automation watches a push to one of them, and
/// the events nothing here can see (a pull request opened, a check failed) are drawn inert.
#[gpui::test]
fn a_git_automation_watches_a_push_to_one_of_the_persons_repositories(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-git", cx);
    std::fs::create_dir_all(std::path::Path::new(&project).join(".git")).unwrap();
    let s = cx.update(store);
    s.read_with(cx, |s, _| {
        assert_eq!(s.repos, std::slice::from_ref(&project), "the person's Git folders, not the sample's");
        assert_eq!((s.form.git.repo.as_str(), s.form.git.events), (project.as_str(), [false, true, false, false]), "a push to their repository");
    });
    type_in(&s, cx, "Review pushes", "Review the newest commit.");
    let id = s.update(cx, |s, cx| s.create(TriggerKind::Git, cx)).expect("created");
    let row = stored(&b, &project).into_iter().find(|i| i["id"] == id).expect("stored");
    assert_eq!(row["data"]["trigger"], json!({ "kind": "git", "repo": project, "events": [false, true, false, false], "branches": "main" }));

    let (nova, cx) = window_at("new/git", cx);
    click(cx, "auto-ev-0");
    click(cx, "auto-ev-3");
    click(cx, "auto-ev-2");
    assert_eq!(s.read_with(cx, |s, _| s.form.git.events), [false, true, true, false], "pull request and check stay off");
    assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), super::route("new/git"));
}

/// 304 and 306 on the person's store: webhook and email are not available yet. Their chips are inert, their card is one
/// line, Create is inert, and the store refuses one written anyway.
#[gpui::test]
fn webhook_and_email_triggers_show_as_not_available_and_the_store_refuses_them(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-unavailable", cx);
    let s = cx.update(store);
    type_in(&s, cx, "Uptime alert", "Say what is down.");
    let (nova, cx) = window_at("new/webhook", cx);
    assert!(cx.debug_bounds("auto-not-available").is_some(), "one line instead of the webhook card");
    assert!(cx.debug_bounds("auto-copy-url").is_none() && cx.debug_bounds("auto-rotate").is_none());
    click(cx, "auto-trigger-seg3");
    assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), super::route("new/webhook"), "the email chip is inert");
    click(cx, "auto-create");
    assert!(stored(&b, &project).is_empty(), "Create is inert");
    click(cx, "auto-trigger-seg0");
    assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), super::route("new/schedule"));
    assert!(cx.debug_bounds("auto-not-available").is_none(), "a schedule is available");
    for kind in [TriggerKind::Webhook, TriggerKind::Email] {
        assert!(!s.read_with(cx, |s, _| s.available(kind)));
        assert!(s.read_with(cx, |s, cx| s.errors(kind, cx)).is_empty(), "the form itself is complete");
        assert_eq!(s.update(cx, |s, cx| s.create(kind, cx)), None, "refused by the store");
    }
    let refused = b
        .api
        .control_put(
            serde_json::from_value(json!({ "kind": "automation", "name": "Inbox", "data": { "trigger": { "kind": "email", "address": "a@b.co" }, "prompt": "Triage." } }))
                .unwrap(),
            Some(project.clone()),
        )
        .unwrap_err();
    assert_eq!(refused, "Webhook and email triggers are not available yet.");
    assert!(stored(&b, &project).is_empty());
}

#[gpui::test]
fn the_repo_picker_lists_the_workspaces_repos_or_says_there_are_none(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-repos", cx);
    let s = cx.update(store);
    assert!(s.read_with(cx, |s, _| s.repos.is_empty()), "the test project is no repository");
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(super::route("new/git"), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("auto-repo-none").is_some(), "no repos: the row says so");
    assert!(vcx.debug_bounds("auto-repo-add").is_some(), "with Add repo");
    let root = std::path::Path::new(&project).join("repos");
    let (one, two) = (root.join("site"), root.join("docs"));
    for d in [&one, &two] {
        std::fs::create_dir_all(d.join(".git")).unwrap();
    }
    s.update(vcx, |s, cx| s.add_repo_at(&one.to_string_lossy(), cx));
    {
        let st = b.api.store.lock().unwrap();
        st.add_project("docs", "Docs", &two.to_string_lossy()).unwrap();
    }
    s.update(vcx, |s, cx| s.reload(cx));
    let want = [one.to_string_lossy().into_owned(), two.to_string_lossy().into_owned()];
    let mut got = s.read_with(vcx, |s, _| s.repos.clone());
    got.sort();
    let mut want = want.to_vec();
    want.sort();
    assert_eq!(got, want, "both repositories, from core");
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("auto-repo-none").is_none(), "the picker is back");
    drop(nova);
}

#[gpui::test]
fn custom_9am_new_york_on_this_pc_saves_and_reads_back(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-ny", cx);
    {
        let st = b.api.store.lock().unwrap();
        let wren: Teammate = serde_json::from_value(json!({ "id": "wren", "name": "Wren", "agent": "claude", "sandbox": "local" })).unwrap();
        st.put_teammate(&wren).unwrap();
    }
    let s = cx.update(store);
    let places = s.read_with(cx, |s, _| s.sandboxes.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    assert_eq!(places, [this_device().to_string(), "mac-mini-2".into()], "core's local sandbox is This PC, once");
    type_in(&s, cx, "Deploy check", "Run the deploy check.");
    s.update(cx, |s, cx| {
        s.update_form(
            |f| {
                f.sandbox = "mac-mini-2".into();
                f.schedule.repeat = Repeat::Custom;
                f.schedule.time = "09:00".into();
                f.schedule.tz = "New York".into();
            },
            cx,
        );
        let i = s.sandboxes.iter().position(|x| x.as_ref() == this_device()).expect("This PC is offered");
        let pick = s.sandboxes[i].to_string();
        s.update_form(|f| f.sandbox = pick, cx);
    });
    let id = s.update(cx, |s, cx| s.create(TriggerKind::Schedule, cx)).expect("custom 9:00 New York saves");
    let row = stored(&b, &project).into_iter().find(|i| i["id"] == id).expect("stored");
    assert_eq!(row["data"]["trigger"], json!({ "kind": "schedule", "freq": "daily", "time": "09:00", "tz": "America/New_York" }));
    assert_eq!(row["data"]["sandbox"], this_device());
    s.update(cx, |s, cx| s.reload(cx));
    s.read_with(cx, |s, _| {
        let a = s.item(&id).expect("listed");
        assert_eq!(a.sandbox, this_device());
        let want = match s.home_tz.as_str() {
            "New York" => format!("Daily {}", super::data::clock("09:00")),
            _ => format!("Daily {} New York", super::data::clock("09:00")),
        };
        assert_eq!(a.trigger.summary_in(&s.home_tz), want);
        assert_eq!(a.trigger.summary_in("Toronto"), format!("Daily {} New York", super::data::clock("09:00")), "on a Toronto computer");
    });
}

/// Still-open S4: New routine is one line. On the person's store the sentence becomes the draft card, Turn on writes it
/// to the control plane as a schedule, and the list reads it back on, every weekday at 9.
#[gpui::test]
fn one_line_becomes_a_routine_in_the_store(cx: &mut TestAppContext) {
    let (b, project) = boot("auto-one-line", cx);
    let s = cx.update(store);
    assert!(s.update(cx, |s, cx| s.start_draft("every weekday at 9am, check the site is up and post to #site", cx)));
    let id = s.update(cx, |s, cx| s.turn_on_draft(cx)).expect("the draft turns on");
    let row = stored(&b, &project).into_iter().find(|i| i["id"] == id).expect("written to the control plane");
    assert_eq!(row["data"]["trigger"]["kind"], "schedule");
    assert_eq!(row["data"]["trigger"]["time"], "09:00");
    s.update(cx, |s, cx| s.reload(cx));
    s.read_with(cx, |s, _| {
        let a = s.item(&id).expect("listed after a reload");
        assert!(a.enabled, "on");
        let Trigger::Schedule(t) = &a.trigger else { panic!("a schedule: {:?}", a.trigger) };
        assert_eq!((t.days, t.time.as_str()), ([true, true, true, true, true, false, false], "09:00"), "every weekday at 9");
        assert!(s.draft.is_none(), "the draft is spent");
    });
}
