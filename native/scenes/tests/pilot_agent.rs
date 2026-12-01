//! CM1 (council, Nov 6): a Pilot is a persona that runs on an agent. Its model comes from that agent and the agent's
//! failover chain; the Pilot sets its own model only when the person picks one, otherwise it reads "Agent default".
//! The list shows the agent and its real model; a Pilot's page has one Model row (no Runs on, Max's walk Nov 22) and a
//! Failover row that opens Models > Agents, the one place the loop is edited.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::Api;
use nova_scenes::pages::settings::{describe, pilots};
use nova_scenes::pages::settings::data::{Val, MAIN};
use nova_scenes::pages::settings::real;
use nova_scenes::pages::settings::state::{self, Hire, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Arc;

fn open<'a>(cx: &'a mut TestAppContext, route: &str) -> &'a mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let route = Route::SettingsPage(route.into());
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Win));
    vcx.run_until_parked();
    vcx
}

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn mate(api: &Api, id: &str) -> nova_data::sequence_core::teammates::Teammate {
    api.store.lock().unwrap().teammates().unwrap().into_iter().find(|t| t.id == id).unwrap()
}

/// The modal's Provider and Model steps were one "Runs on" step. Contract change (ui-r4 finding 17, Max's walk Nov 22):
/// the one flow asks no Runs on step at all; the Pilot runs on the first installed agent with no model of its own, and
/// its page's one Model row moves it.
#[test]
fn new_pilot_runs_on_the_first_installed_agent_without_a_step() {
    let file = include_str!("../src/pages/settings/describe.rs");
    let src = &file[..file.find("#[cfg(test)]").unwrap()];
    for sel in ["\"hire-provider\"", "\"hire-model\"", "\"describe-runs\""] {
        assert!(!src.contains(sel), "no Provider, Model or Runs on control: {sel}");
    }
    let seen = describe::Seen { agents: vec!["codex".into(), "claude".into()], taken: vec![] };
    assert_eq!(describe::draft("Review each pull request", &seen, 0).runs_on, "codex", "the first installed agent");
    // Contract change (Max, Nov 27 2026 walk): the form offers a Model row; until one is picked, none is passed.
    // Contract change (owner, Nov 29: chat-style setup is dropped): the row is the shared "Make it yours" form's, named
    // by the prefix New Pilot gives it.
    let form = include_str!("../src/pages/foundations/pilot_form.rs");
    assert!(form.contains("format!(\"{p}-model\")") && src.contains("prefix: \"describe\""), "a Model row");
    assert!(src.contains("let model = d.model.as_ref()") && src.contains("Some(&d.runs_on), model, d.effort.as_deref())"), "Create passes the agent and only a picked model");
    assert!(describe::draft("Review each pull request", &seen, 0).model.is_none(), "a draft picks no model of its own");
}

/// The list's model column is the agent column: the agent's name, and a Pilot's own model pick after it.
#[gpui::test]
fn the_list_column_shows_the_agent(cx: &mut TestAppContext) {
    let vcx = open(cx, "pilots");
    let rows = vcx.update(|_, cx| state::ui(cx).pilots());
    assert!(!rows.is_empty());
    for r in &rows {
        assert!(!r.agent.is_empty() && r.model.is_empty(), "{}: agent {:?}, no model pick {:?}", r.slug, r.agent, r.model);
        assert!(vcx.debug_bounds(Box::leak(format!("pilot-agent-{}", r.slug).into_boxed_str())).is_some(), "{} draws its agent", r.slug);
    }
    // Contract change (walk r6, COMMON rule 12, Max: "People aren't stupid. They can interpret things... minimal
    // friction for their interfaces."): the list has no intro line over it.
    assert!(vcx.debug_bounds("about-pilot").is_none(), "no intro line");
}

/// The Defaults card: Runs on an agent, a Model that starts at "Agent default", then that agent's models.
#[gpui::test]
fn the_defaults_card_runs_on_an_agent(cx: &mut TestAppContext) {
    let vcx = open(cx, "pilots");
    let (agent, model, options) = vcx.update(|_, cx| {
        let u = state::ui(cx);
        (u.store.app("new_agent").text().to_string(), u.store.app("new_model").text().to_string(), u.options("new_model"))
    });
    assert_eq!((agent.as_str(), model.as_str()), ("Claude Code", "Agent default"));
    assert_eq!(options[0].as_ref(), "Agent default", "Agent default first");
    assert!(options.len() > 1, "then the agent's models");
    assert_eq!(real::failover_words("claude", &["codex".into(), "opencode".into()]), "Claude Code \u{2192} Codex \u{2192} OpenCode");
    assert_eq!(real::failover_words("claude", &[]), "None");
}

/// Creating a Pilot stores the agent and no model; its page reads "Agent default"; a model pick is stored on the
/// Pilot and "Agent default" takes it off again; the list and Failover row follow.
#[gpui::test]
fn a_pilot_is_made_on_an_agent_and_picks_a_model_only_when_asked(cx: &mut TestAppContext) {
    let api = boot(cx, "cm1-pilot-agent");
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let mark = nova_kit::marks::MarkSpec::from_seed(5);
    let h = Hire { name: "Wren".into(), agent: Some("codex".into()), model: Some("stale".into()), provider: Some("Claude".into()), ..Hire::default() };
    let id = pilots::hire_with(&api, None, &mark, &h).unwrap();
    let t = mate(&api, &id);
    assert_eq!((t.name.as_str(), t.agent.as_str(), t.model.as_deref()), ("Wren", "codex", None), "agent set, model None");

    let lists = |cx: &mut TestAppContext| {
        cx.update(|cx| cx.global_mut::<Ui>().reload());
        cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone())
    };
    let l = lists(cx);
    let row = l.pilots.iter().find(|c| c.slug.as_ref() == id).unwrap();
    // Contract change: model None is the agent's default, shown by name; it was blank in
    // the list and "Agent default" in the details.
    let def = real::default_model("codex");
    assert!(def.ends_with(" (default)") && def.len() > " (default)".len(), "a named default: {def}");
    assert_eq!((row.agent.as_ref(), row.model.as_ref()), ("Codex", def.as_ref()), "the list column shows the agent and its default");
    assert_eq!(l.details.iter().find(|d| d.id == id).unwrap().model.as_ref(), def.as_ref());

    // The person picks a model: it is stored on the Pilot and the list shows it after the agent.
    let offered = l.models_of("codex");
    assert!(!offered.is_empty(), "the agent lists its models");
    real::pilot_write(&api, &l, &id, "model", &offered[0]).unwrap();
    assert!(mate(&api, &id).model.is_some());
    let l = lists(cx);
    let row = l.pilots.iter().find(|c| c.slug.as_ref() == id).unwrap();
    assert_eq!((row.agent.as_ref(), row.model.as_ref()), ("Codex", offered[0].as_ref()));
    assert_eq!(l.details.iter().find(|d| d.id == id).unwrap().model.as_ref(), offered[0].as_ref());

    // Back to the agent's own.
    real::pilot_write(&api, &l, &id, "model", "Agent default").unwrap();
    assert_eq!(mate(&api, &id).model, None);
    // Moving it to another agent drops any pick.
    real::pilot_write(&api, &l, &id, "model", &offered[0]).unwrap();
    real::pilot_write(&api, &l, &id, "agent", "Claude Code").unwrap();
    let t = mate(&api, &id);
    assert_eq!((t.agent.as_str(), t.model.as_deref()), ("claude", None));

    // The Failover row mirrors the app's switch, then the agent's chain.
    // Contract change: a turn fails over only while the switch on Settings, Agents is on, so the row says "Off" until
    // then, and with the switch on and no chain it names what really happens (any other signed-in agent), not "None".
    cx.update(|cx| {
        assert_eq!(pilots::failover_text("Claude Code", cx), "Off", "the switch is off until turned on");
    });
    api.failover_default_set(true).unwrap();
    cx.update(|cx| {
        assert_eq!(pilots::failover_text("Claude Code", cx), "Any other signed-in agent", "on, no chain yet");
    });
    api.agent_failover_set("claude".into(), vec!["codex".into(), "opencode".into()]).unwrap();
    cx.update(|cx| {
        assert_eq!(pilots::failover_text("Claude Code", cx), "Claude Code \u{2192} Codex \u{2192} OpenCode");
    });
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    // The Pilot page shows one part at a time (owner, Nov 19). Max's walk (Nov 22, 10.png): no Runs on row; one Model
    // row names the provider and the model it really runs.
    cx.update(|cx| pilots::show_detail_tab(1, cx));
    let vcx = open(cx, &format!("pilots/{id}"));
    assert!(vcx.debug_bounds("about-runs").is_none() && vcx.debug_bounds("cap-agent").is_none(), "no Runs on row");
    assert!(vcx.debug_bounds(format!("cap-model-{id}").leak()).is_some(), "the one Model row");
    // Failovers and handoffs are edited in one place: the Failover row opens Models > Agents, where the loop is.
    let at = vcx.debug_bounds("cap-failover").expect("the Failover row").center();
    vcx.simulate_click(at, Modifiers::none());
    vcx.run_until_parked();
    let route = vcx.update(|w, cx| w.root::<Nova>().flatten().map(|n| n.read(cx).route.clone()).unwrap());
    assert_eq!(route, Route::SettingsPage("agents".into()), "the Failover row opens the loop's one place");
    // The list shows the Pilots as they are: no "Defaults for new Pilots" card.
    let vcx = open(cx, "pilots");
    assert!(vcx.debug_bounds("new-agent").is_none() && vcx.debug_bounds("new-model").is_none(), "no defaults card");

    // The Defaults card's agent and model.
    let save = |cx: &mut TestAppContext, key: &str, v: &str| {
        let refused = cx.update(|cx| state::save(MAIN, key, Val::Text(v.to_string().into()), cx));
        assert_eq!(refused, None, "{key} = {v}");
    };
    save(cx, "new_agent", "Codex");
    let d = serde_json::to_value(api.pilot_defaults_get().unwrap()).unwrap();
    assert_eq!((d["agent"].as_str(), d["model"].as_str()), (Some("codex"), None));
    let opts = cx.update(|cx| state::ui(cx).options("new_model"));
    assert_eq!(opts[0].as_ref(), "Agent default");
    assert!(opts[1..].iter().all(|o| offered.contains(o)), "the defaults' models are the agent's: {opts:?}");
    save(cx, "new_model", &opts[1]);
    let d = serde_json::to_value(api.pilot_defaults_get().unwrap()).unwrap();
    assert!(d["model"].as_str().is_some());
    save(cx, "new_model", "Agent default");
    let d = serde_json::to_value(api.pilot_defaults_get().unwrap()).unwrap();
    assert_eq!((d["agent"].as_str(), d["model"].as_str()), (Some("codex"), None));
}
