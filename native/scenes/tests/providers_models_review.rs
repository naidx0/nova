//! PR 1245 review (#1034 reorder + custom models), the reviewer's cases: order, a custom model's effort reaching the
//! run, and a custom model never taking a real model's row or levels. Plus: re-picking a custom row with no ids still
//! switches the thread, and the chip reads a custom model by its name. Real back end on the fake CLIs; settings in a
//! throwaway folder. Its own test binary (the boot isolates the data folder for the whole process).

use gpui::{AppContext as _, TestAppContext};
use nova_data::testing::TestDir;
use nova_scenes::pages::foundations::composer::{levels_of, Picker};
use nova_scenes::pages::foundations::data::model_providers;
use nova_scenes::pages::foundations::settings;

const CUSTOM: &str = "models.custom";
const ORDER: &str = "models.order";
const STARRED: &str = "models.starred";

#[gpui::test]
fn rev1245_lenses(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TestDir::new(format!("rev1245-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();
    let booted = nova_data::testing::boot_fakes("rev1245");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let text1 = gpui::black();
    let reg = nova_data::Api::list_models();
    let claude = reg.provider("claude").expect("claude").clone();
    let ids: Vec<String> = claude.models.iter().map(|m| m.id.clone()).collect();
    let shown = |m: &nova_data::sequence_core::providers::Model| m.label.clone().unwrap_or(m.name.clone());
    let real = claude.models.iter().find(|m| m.efforts.len() > 1 && m.recommended.is_some()).expect("a model with levels").clone();
    let real_name = shown(&real);
    let mut fails: Vec<String> = Vec::new();

    // ---- Lens 1: order. Positive control first: no order, registry order.
    let pi = model_providers(text1).iter().position(|p| p.agent.as_ref() == "claude").expect("claude row");
    let listed_ids = |picker: &Picker| -> Vec<String> {
        let ps = model_providers(text1);
        picker.listed(&ps).into_iter().filter(|&(p, _)| p == pi).map(|(p, m)| ps[p].ids[m].to_string()).collect()
    };
    let (a, b, c) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
    settings::set(ORDER, &format!("gone-model\n{c}\n{a}"));
    settings::set(STARRED, &b);
    let mut picker = Picker::new(true);
    // read_prefs is private: the same reads it makes (stored_order, stored_ids), lines of the settings values.
    let lines = |k: &str| settings::get(k).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>();
    picker.order = lines(ORDER);
    picker.starred = lines(STARRED).into_iter().collect();
    picker.showing = pi;
    let got = listed_ids(&picker);
    if got.len() != model_providers(text1)[pi].models.len() {
        fails.push(format!("order: a model was lost: {got:?}"));
    }
    if got.get(..3) != Some(&[b.clone(), c.clone(), a.clone()][..]) {
        fails.push(format!("order: want starred {b}, then {c}, {a}; got {got:?}"));
    }
    settings::set(ORDER, "");
    settings::set(STARRED, "");

    // ---- Lens 2c: a custom model's picked effort reaches the run.
    settings::set(CUSTOM, "claude\topus-research\tOpus Research\tlow,high");
    let levels: Vec<String> = levels_of("Opus Research").iter().map(|l| l.id.to_string()).collect();
    if levels != ["low", "high"] {
        fails.push(format!("custom levels in the selector: {levels:?}"));
    }
    let offered = model_providers(text1)[pi].ids.iter().any(|i| i.as_ref() == "opus-research");
    if !offered {
        fails.push("custom model not offered by model_providers".into());
    }
    // real_switch and the DM keep_handler turn the selector's level index into the run's effort with effort_id.
    let e = nova_scenes::chat::turn::effort_id("Opus Research", 1);
    if e.as_deref() != Some("high") {
        fails.push(format!("custom effort: picked High (index 1), the run gets {e:?}"));
    }
    // Control: a registry model's level does reach it.
    let want = real.efforts.last().unwrap().clone();
    let ix = levels_of(&real_name).iter().position(|l| l.id.as_ref() == want).unwrap();
    if nova_scenes::chat::turn::effort_id(&real_name, ix).as_deref() != Some(want.as_str()) {
        fails.push("control: a registry model's effort does not reach the run either".into());
    }

    // ---- Lens 2a: Copy from fills an empty Name with the source model's name. Id new, name a real model's.
    settings::set(CUSTOM, "");
    let before: Vec<(String, bool)> = levels_of(&real_name).iter().map(|l| (l.id.to_string(), l.recommended)).collect();
    let n_before = model_providers(text1)[pi].models.len();
    settings::set(CUSTOM, &format!("claude\t{}-preview\t{real_name}\tlow", real.id));
    let n_after = model_providers(text1)[pi].models.len();
    if n_after != n_before + 1 {
        fails.push(format!("custom '{}-preview' named '{real_name}' (Copy from's fill) is not offered: {n_before} rows -> {n_after}", real.id));
    }
    let after: Vec<(String, bool)> = levels_of(&real_name).iter().map(|l| (l.id.to_string(), l.recommended)).collect();
    if after != before {
        fails.push(format!("the real '{real_name}' levels changed: {before:?} -> {after:?}"));
    }

    // ---- Lens 2a': a custom id equal to a real model id (accepted by add_custom).
    settings::set(CUSTOM, &format!("claude\t{a}\tMine\tlow"));
    let rows = model_providers(text1)[pi].ids.iter().filter(|i| i.as_ref() == a).count();
    if rows != 1 {
        fails.push(format!("custom with the real id {a}: the pickers list {rows} rows with that id"));
    }
    settings::set(CUSTOM, "");

    // ---- Re-picking the custom row: the picker sends no ids for the row it opened on; the thread still switches to
    // the custom model at the picked level.
    settings::set(CUSTOM, "claude\topus-research\tOpus Research\tlow,high");
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    let (_root, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
    let key = nova_scenes::real::thread_key(id);
    let view = vcx.update(|_, cx| {
        let model = nova_scenes::chat::data::source(cx).thread(&key);
        cx.new(|cx| nova_scenes::chat::view::ThreadView::new(model, cx))
    });
    let ids = Some(("claude".to_string(), "opus-research".to_string()));
    vcx.update(|_, cx| view.update(cx, |v, cx| v.real_switch("Opus Research", ids, 0, cx)));
    vcx.update(|_, cx| view.update(cx, |v, cx| v.real_switch("Opus Research", None, 1, cx)));
    let n = api.turn_next_get(id).unwrap();
    let got = (n.agent.unwrap_or_default(), n.model.unwrap_or_default(), n.effort.unwrap_or_default());
    if got != ("claude".into(), "opus-research".into(), "high".into()) {
        fails.push(format!("re-picking the custom row with no ids: the thread runs {got:?}"));
    }

    // ---- The chip reads a custom model by its name, never its id.
    let chip = nova_scenes::pages::foundations::model_menu::model_label("opus-research");
    if chip.as_deref() != Some("Opus Research") {
        fails.push(format!("the chip reads the custom model as {chip:?}"));
    }
    settings::set(CUSTOM, "");

    assert!(fails.is_empty(), "rev1245 findings:\n- {}", fails.join("\n- "));
}
