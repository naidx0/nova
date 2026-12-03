//! Reviewer cases for 1033 (PR 1061): onboarding and New Pilot save on a fresh profile, and a refusal reads plainly.

use gpui::TestAppContext;
use nova_data::sequence_core::teammates::{handle_of, Draft};
use nova_data::Api;
use nova_scenes::pages::foundations::onboarding::first_pilot;
use nova_scenes::pages::settings::pilots::hire_with;
use nova_scenes::pages::settings::state::{self, Hire, Ui};
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn names(api: &Api) -> Vec<String> {
    api.store
        .lock()
        .unwrap()
        .teammates()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect()
}

fn handles_unique(api: &Api) {
    let mut h: Vec<String> = names(api).iter().map(|n| handle_of(n)).collect();
    let n = h.len();
    h.sort();
    h.dedup();
    assert_eq!(h.len(), n, "handles clash: {:?}", names(api));
}

fn presets(api: &Api) -> Vec<nova_data::sequence_core::teammates::Teammate> {
    api.pilot_defaults_get().unwrap().presets
}

fn mark() -> nova_kit::marks::MarkSpec {
    nova_kit::marks::MarkSpec::from_seed(5)
}

fn on(agent: &str) -> Hire {
    Hire {
        agent: Some(agent.to_string().into()),
        ..Hire::default()
    }
}

#[gpui::test]
fn onboarding_runs_twice_and_on_every_provider(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-onboarding");
    // Google runs on Antigravity (its one entry); Gemini CLI is listed nowhere.
    for p in ["claude", "claude", "codex", "antigravity", "grok", "cursor"] {
        first_pilot(&api, p)
            .unwrap_or_else(|e| panic!("onboarding on {p}: {e} ({:?})", names(&api)));
    }
    handles_unique(&api);
    let g = api
        .store
        .lock()
        .unwrap()
        .teammates()
        .unwrap()
        .into_iter()
        .find(|t| t.agent == "antigravity")
        .expect("the Google onboarding made an Antigravity Pilot");
    assert_eq!(
        g.effort.as_deref(),
        Some("high"),
        "Antigravity takes effort (registry: efforts and a recommended one)"
    );
}

#[gpui::test]
fn every_preset_twice_in_a_row(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-presets");
    for p in presets(&api) {
        for _ in 0..2 {
            hire_with(&api, Some(&p), &mark(), &on("claude"))
                .unwrap_or_else(|e| panic!("{}: {e}", p.name));
        }
    }
    handles_unique(&api);
}

#[gpui::test]
fn blank_then_iris_preset(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-iris");
    hire_with(&api, None, &mark(), &on("claude")).unwrap();
    let iris = presets(&api)
        .into_iter()
        .find(|p| p.name == "Reviewer")
        .unwrap();
    hire_with(&api, Some(&iris), &mark(), &on("codex")).unwrap();
    hire_with(&api, None, &mark(), &on("claude")).unwrap();
    handles_unique(&api);
}

#[gpui::test]
fn case_only_clash_and_next_name_taken(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-case");
    for n in ["LEAD", "reviewer", "WREN"] {
        api.pilot_create(&Draft {
            name: n.into(),
            agent: "claude".into(),
            ..Default::default()
        })
        .unwrap();
    }
    let r = presets(&api)
        .into_iter()
        .find(|p| p.name == "Lead")
        .unwrap();
    hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    handles_unique(&api);
}

#[gpui::test]
fn delete_and_rehire(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-rehire");
    let r = presets(&api)
        .into_iter()
        .find(|p| p.name == "Lead")
        .unwrap();
    let id = hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    assert!(api.store.lock().unwrap().remove_teammate(&id).unwrap());
    let again = hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    assert_eq!(again, "lead", "the freed name comes back");
}

/// Past the eight new names, the "Pilot{n}" fallback counts handles plus ids: after a delete it repeats a name.
#[gpui::test]
fn fallback_name_after_a_delete(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-fallback");
    let r = presets(&api)
        .into_iter()
        .find(|p| p.name == "Scout")
        .unwrap();
    let scout = hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    for i in 0..10 {
        hire_with(&api, None, &mark(), &on("claude"))
            .unwrap_or_else(|e| panic!("blank hire {i}: {e} ({:?})", names(&api)));
    }
    assert!(api.store.lock().unwrap().remove_teammate(&scout).unwrap());
    hire_with(&api, None, &mark(), &on("claude"))
        .unwrap_or_else(|e| panic!("after delete: {e} ({:?})", names(&api)));
    handles_unique(&api);
}

/// A refused hire leaves nothing behind: no half-made Pilot the next try trips over.
#[gpui::test]
fn a_refused_hire_makes_no_pilot(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1061-orphan");
    let r = presets(&api)
        .into_iter()
        .find(|p| p.name == "Lead")
        .unwrap();
    hire_with(&api, Some(&r), &mark(), &on("claude")).unwrap();
    let before = names(&api).len();
    let typed = Hire {
        name: "lead".into(),
        ..on("claude")
    };
    let e = hire_with(&api, Some(&r), &mark(), &typed).unwrap_err();
    assert!(e.contains("@lead"), "{e}");
    assert_eq!(
        names(&api).len(),
        before,
        "a refused name left {:?}",
        names(&api)
    );
    let gem = Hire {
        effort: Some("no-such-effort".into()),
        ..on("codex")
    };
    let e = hire_with(&api, None, &mark(), &gem).unwrap_err();
    assert!(!e.is_empty());
    assert_eq!(
        names(&api).len(),
        before,
        "a refused effort left {:?}",
        names(&api)
    );
    // Codex takes a real level: that hire is made. Contract change: this was Gemini CLI, which is
    // listed nowhere now, so no hire can run on it.
    let ok = Hire {
        effort: Some("high".into()),
        ..on("codex")
    };
    hire_with(&api, None, &mark(), &ok).unwrap();
    assert_eq!(names(&api).len(), before + 1);
}

#[test]
fn a_raw_error_never_reaches_the_toast_line() {
    for raw in [
        "UNIQUE constraint failed: teammates.id",
        "no such table: teammates",
        "database is locked",
        "unable to open database file",
        "attempt to write a readonly database",
        "Permission denied (os error 13)",
        "/Users/someone/.sequence/store.db: permission denied",
        "SELECT id FROM teammates WHERE name = ?1",
    ] {
        let (line, _) = nova_data::plain_error(raw);
        assert!(
            !line.contains('/') && !line.contains("teammates") && !line.contains("database"),
            "{raw:?} -> {line:?}"
        );
    }
    let (line, raw) = nova_data::plain_error("A teammate is already called @iris.");
    assert_eq!(
        (line.as_str(), raw),
        ("A teammate is already called @iris.", None)
    );
}

#[test]
fn onboarding_shows_on_a_fresh_profile() {
    let dir = std::env::temp_dir().join(format!("rev1061-fresh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!nova_scenes::pages::foundations::settings::onboarded_in(
        &dir
    ));
    nova_scenes::pages::foundations::settings::set_onboarded_in(&dir).unwrap();
    assert!(nova_scenes::pages::foundations::settings::onboarded_in(
        &dir
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Pilot made from a preset starts on the access chosen for new Pilots (Full access unless the person chose
/// another), not on the preset's own: Lead and Shipper started on Auto. A preset whose job is to read (Scout, Reviewer)
/// stays read only. Control: once Auto is chosen for new Pilots, a preset starts on Auto.
#[gpui::test]
fn a_preset_starts_on_the_access_chosen_for_new_pilots(cx: &mut TestAppContext) {
    use nova_data::sequence_core::pilots::Permission;
    let api = boot(cx, "preset-access");
    let permission = |id: &str| api.store.lock().unwrap().teammate(id).unwrap().unwrap().pilot.permission;
    for p in presets(&api) {
        let id = hire_with(&api, Some(&p), &mark(), &on("claude")).unwrap();
        let want = if p.pilot.permission == Some(Permission::ReadOnly) { Permission::ReadOnly } else { Permission::FullAutonomy };
        assert_eq!(permission(&id), Some(want), "{}", p.name);
    }
    let lead = first_pilot(&api, "claude").unwrap();
    assert_eq!(permission(&lead), Some(Permission::FullAutonomy), "onboarding's first Pilot");
    let mut d = api.pilot_defaults_get().unwrap();
    d.permission = Some(Permission::ActThenTell);
    api.pilot_defaults_set(&d).unwrap();
    let shipper = presets(&api).into_iter().find(|p| p.id == "shipper").unwrap();
    let id = hire_with(&api, Some(&shipper), &mark(), &on("claude")).unwrap();
    assert_eq!(permission(&id), Some(Permission::ActThenTell), "control: Auto chosen, a preset starts on Auto");
    // An older Defaults card stored `null`: a preset starts as a blank new Pilot does, with no access of its own.
    d.permission = None;
    api.pilot_defaults_set(&d).unwrap();
    let blank = hire_with(&api, None, &mark(), &on("claude")).unwrap();
    for p in presets(&api) {
        let id = hire_with(&api, Some(&p), &mark(), &on("claude")).unwrap();
        let want = if p.pilot.permission == Some(Permission::ReadOnly) { Some(Permission::ReadOnly) } else { permission(&blank) };
        assert_eq!(permission(&id), want, "{} on a stored null", p.name);
    }
}
