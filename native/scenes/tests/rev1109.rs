//! Reviewer tests for PR 1109 (ticket 1102): every model menu row stores its own agent and model id.
//! Own process: it writes a models cache where Claude lists `default` and `opus` both as "Opus 5.5" and Codex lists a
//! row reading the same.

use std::sync::Arc;

use gpui::{AppContext, Entity, Modifiers, SharedString, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_data::serde_json::json;
use nova_data::Api;
use nova_kit::overlays::{self, Align, Placement, Rect, Side};
use nova_kit::ActiveTheme;
use nova_scenes::chat::{data, dm, ThreadView};
use nova_scenes::pages::foundations::{composer, model_menu};

const OPUS: &str = "Opus 5.5";

fn model(id: &str, label: &str, efforts: &[&str]) -> nova_data::serde_json::Value {
    json!({"id": id, "name": label, "desc": "", "context": 1000000, "efforts": efforts, "recommended": "medium", "label": label})
}

fn setup(tag: &str, cx: &mut TestAppContext) -> Arc<Api> {
    // The real back end runs on seq-shell's runtime threads, which wake this test's tasks: like every real-API test,
    // the scheduler is told so (a loaded gate saw a tokio worker's wake as non-determinism, Nov 24).
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        // Contract change (provider add flow, Nov 24): a picker offers only providers the person added.
        nova_data::install(nova_data::testing::boot_fakes_added(tag), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let dir = std::env::var_os("SEQUENCE_DATA").expect("isolated data dir");
    let e = ["low", "medium", "high", "xhigh", "max"];
    let x = ["low", "medium", "high"];
    let cache = json!({"providers": {
        "claude": {"at_ms": 0, "version": null, "models": [model("sonnet", "Sonnet 5.5", &e), model("default", OPUS, &e), model("opus", OPUS, &e)]},
        "codex": {"at_ms": 0, "version": null, "models": [model("gpt-a", "GPT A", &x), model("gpt-twin", OPUS, &x)]},
    }});
    // Every test in this binary shares one SEQUENCE_DATA and writes this same file. A plain write truncates first, so
    // another test's read could see it empty and fall back to the static list (ticket 1163): rename a file of our own.
    let dir = std::path::Path::new(&dir);
    let tmp = dir.join(format!("models-cache.{tag}.tmp"));
    std::fs::write(&tmp, nova_data::serde_json::to_vec(&cache).unwrap()).unwrap();
    std::fs::rename(&tmp, dir.join("models-cache.json")).unwrap();
    let reg = Api::list_models();
    let ids = |p: &str| reg.provider(p).unwrap().models.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids("claude"), ["sonnet", "default", "opus"], "precondition: the cache is read");
    assert_eq!(ids("codex"), ["gpt-a", "gpt-twin"], "precondition: the cache is read");
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn window(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    vcx
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn click(cx: &mut VisualTestContext, sel: &str) {
    frames(cx);
    agent_first(cx, sel);
    effort_out(cx, sel);
    let s: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let at = cx.debug_bounds(s).unwrap_or_else(|| panic!("{sel} drawn")).center();
    cx.simulate_click(at, Modifiers::none());
    frames(cx);
}

fn thread_view(cx: &mut VisualTestContext, key: String) -> Entity<ThreadView> {
    cx.update(|_, cx| cx.new(|cx| ThreadView::new(data::source(cx).thread(&key), cx)))
}

fn next(api: &Api, id: i64) -> (Option<String>, Option<String>) {
    let n = api.turn_next_get(id).unwrap();
    (n.agent, n.model)
}

fn pilot(api: &Api, id: &str) -> (String, Option<String>) {
    let t = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == id).unwrap();
    (t.agent, t.model)
}

fn codex_label() -> String {
    let reg = Api::list_models();
    model_menu::agent_label(&reg.provider("codex").unwrap().name)
}

fn high_label() -> String {
    composer::levels_of(OPUS).iter().find(|l| l.id.as_ref() == "high").map(|l| l.label.to_string()).expect("Opus has high")
}

/// Opens the composer chip's model menu the way the chip does.
fn open_chip(cx: &mut VisualTestContext, view: &Entity<ThreadView>) {
    let hook = cx.update(|_, cx| view.read(cx).composer.read(cx).on_model.clone().expect("the chip hook"));
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        hook(Some(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0)), w, cx);
    });
    frames(cx);
}

fn open_panel(cx: &mut VisualTestContext, view: &Entity<ThreadView>, current: &str) {
    let on_pick = dm::keep_handler(view);
    let current = current.to_string();
    cx.update(|w, cx| {
        let (lw, _lh) = overlays::layer_size(cx);
        composer::open_model_selector(Rect::new(lw - 300.0, 80.0, 120.0, 28.0), Placement::new(Side::Bottom, Align::End).gap(4.0), &current, on_pick, None, w, cx);
    });
    frames(cx);
}

fn dm_of(cx: &mut VisualTestContext, api: &Api, model: Option<&str>) -> (String, i64, Entity<ThreadView>) {
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), model: model.map(Into::into), ..Draft::default() }, None, None).expect("a pilot");
    let dm_id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
    let view = thread_view(cx, format!("dm:{}", mate.id));
    (mate.id, dm_id, view)
}

fn select(cx: &mut VisualTestContext, view: &Entity<ThreadView>, text: &str, nth: usize) {
    // Orchestrator, Nov 22 (one model picker everywhere): the DM's Model row opens the app's one selector, so a row is
    // its agent and model ids; Claude's two rows reading the same name are "default" then "opus".
    let (_, on_pick, hooks) = cx.update(|_, cx| dm::model_picker(view, cx));
    if text == dm::SAVE_AS_PILOTS {
        let f = hooks.on_save.expect("the save row");
        cx.update(|w, cx| f(w, cx));
    } else {
        let model = if nth == 0 { "default" } else { "opus" };
        cx.update(|w, cx| on_pick(text.to_string().into(), "", 0, Some(("claude".into(), model.into())), w, cx));
    }
    cx.run_until_parked();
}

/// 1. DM header: the two "Opus 5.5" rows each store their own id.
#[gpui::test]
fn rev1109_dm_header_same_text_rows_store_their_own_id(cx: &mut TestAppContext) {
    let api = setup("rev1109-a", cx);
    let cx = window(cx);
    let (_, dm_id, view) = dm_of(cx, &api, None);
    // Nov 22 (contract change): the row opens the app's one selector; each pick carries its own ids.
    select(cx, &view, OPUS, 1);
    assert_eq!(next(&api, dm_id), (Some("claude".into()), Some("opus".into())), "row 2 stores opus");
    select(cx, &view, OPUS, 0);
    assert_eq!(next(&api, dm_id), (Some("claude".into()), Some("default".into())), "row 1 stores default");
    select(cx, &view, OPUS, 1);
    assert_eq!(next(&api, dm_id), (Some("claude".into()), Some("opus".into())), "row 2 again stores opus");
    // The selector opens on the thread's own ids, so the check is on the one row picked.
    let (_, _, hooks) = cx.update(|_, cx| dm::model_picker(&view, cx));
    assert_eq!(hooks.ids, Some(("claude".into(), "opus".into())), "the selector opens on opus, not every {OPUS} row");
}

/// 2. Composer chip: Runs on > Codex stores a Codex id; Codex's "Opus 5.5" row stores codex/gpt-twin, never Claude's.
#[gpui::test]
fn rev1109_composer_runs_on_then_twin_row_stores_that_agents_id(cx: &mut TestAppContext) {
    let api = setup("rev1109-b", cx);
    let cx = window(cx);
    let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    let view = thread_view(cx, nova_scenes::real::thread_key(id));
    open_chip(cx, &view);
    // Contract change (the picker redo, Nov 28: no rail): Codex's first model is a row of Codex's group.
    click(cx, &format!("model-menu-row-{}:GPT A", codex_label()));
    assert_eq!(next(&api, id), (Some("codex".into()), Some("gpt-a".into())), "Runs on Codex: its first model");
    open_chip(cx, &view);
    click(cx, &format!("model-menu-row-{}:{OPUS}", codex_label()));
    assert_eq!(next(&api, id), (Some("codex".into()), Some("gpt-twin".into())), "Codex's twin row stores the Codex id");
}

/// 2b. After that pick, an effort change in the chip's menu keeps codex/gpt-twin (the old text path kept it).
#[gpui::test]
fn rev1109_composer_effort_change_after_twin_pick_keeps_the_id(cx: &mut TestAppContext) {
    let api = setup("rev1109-b2", cx);
    let cx = window(cx);
    let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    let view = thread_view(cx, nova_scenes::real::thread_key(id));
    open_chip(cx, &view);
    // Contract change (the picker redo, Nov 28: no rail): Codex's first model is a row of Codex's group.
    click(cx, &format!("model-menu-row-{}:GPT A", codex_label()));
    open_chip(cx, &view);
    click(cx, &format!("model-menu-row-{}:{OPUS}", codex_label()));
    assert_eq!(next(&api, id), (Some("codex".into()), Some("gpt-twin".into())));
    open_chip(cx, &view);
    click(cx, &format!("model-menu-level-{}", high_label()));
    assert_eq!(next(&api, id), (Some("codex".into()), Some("gpt-twin".into())), "an effort change keeps the picked id");
}

/// 3. Pilot panel: Runs on > Codex then the twin row saves codex/gpt-twin on the Pilot.
#[gpui::test]
fn rev1109_pilot_panel_runs_on_then_twin_row(cx: &mut TestAppContext) {
    let api = setup("rev1109-c", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("default"));
    open_panel(cx, &view, OPUS);
    // Contract change (the picker redo, Nov 28: no rail): Codex's first model is a row of Codex's group.
    click(cx, &format!("model-menu-row-{}:GPT A", codex_label()));
    assert_eq!(pilot(&api, &mate), ("codex".into(), Some("gpt-a".into())));
    open_panel(cx, &view, "GPT A");
    click(cx, &format!("model-menu-row-{}:{OPUS}", codex_label()));
    assert_eq!(pilot(&api, &mate), ("codex".into(), Some("gpt-twin".into())), "the twin row's own id");
}

/// 4. Pilot panel on `opus`: an effort change keeps `opus` (rev1093's contract, now through the real menu).
#[gpui::test]
fn rev1109_pilot_panel_effort_change_keeps_opus(cx: &mut TestAppContext) {
    let api = setup("rev1109-d", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    open_panel(cx, &view, OPUS);
    click(cx, &format!("model-menu-level-{}", high_label()));
    assert_eq!(pilot(&api, &mate), ("claude".into(), Some("opus".into())), "an effort change never swaps opus for default");
}

/// 4b. DM composer chip on a Pilot on `opus`: an effort change keeps `opus`.
#[gpui::test]
fn rev1109_dm_composer_effort_change_keeps_opus(cx: &mut TestAppContext) {
    let api = setup("rev1109-d2", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    open_chip(cx, &view);
    click(cx, &format!("model-menu-level-{}", high_label()));
    assert_eq!(pilot(&api, &mate), ("claude".into(), Some("opus".into())), "an effort change never swaps opus for default");
}

/// 5. No ids (old callers): the text path exactly as before.
#[gpui::test]
fn rev1109_missing_ids_fall_back_to_text(cx: &mut TestAppContext) {
    let api = setup("rev1109-e", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| pick(SharedString::from(OPUS), "", 0, None, w, cx));
    assert_eq!(pilot(&api, &mate), ("claude".into(), Some("opus".into())), "a name reading as the current model keeps it");
    let id = api.create_thread("Parser".into(), "codex".into(), None, None, None).unwrap();
    let tv = thread_view(cx, nova_scenes::real::thread_key(id));
    let comp = cx.update(|_, cx| tv.read(cx).composer.clone());
    cx.update(|_, cx| comp.update(cx, |c, cx| c.set_model(OPUS.into(), "", 0, cx)));
    cx.run_until_parked();
    assert_eq!(next(&api, id), (Some("claude".into()), Some("default".into())), "a bare name maps to its own provider's first row");
}

/// 6. "Save as this Pilot's model" after picking the second Opus row saves `opus`.
#[gpui::test]
fn rev1109_save_after_second_opus_row_saves_opus(cx: &mut TestAppContext) {
    let api = setup("rev1109-f", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("sonnet"));
    select(cx, &view, OPUS, 1);
    select(cx, &view, dm::SAVE_AS_PILOTS, 0);
    assert_eq!(pilot(&api, &mate), ("claude".into(), Some("opus".into())), "the save row stores the row picked");
}

/// A thread on Codex's "Opus 5.5" (gpt-twin), its chip's model menu opened.
fn twin_thread(cx: &mut VisualTestContext, api: &Api) -> (i64, Entity<ThreadView>) {
    let id = api.create_thread("Parser".into(), "codex".into(), None, None, None).unwrap();
    api.turn_switch_model(id, "codex", "gpt-twin", None).unwrap();
    let view = thread_view(cx, nova_scenes::real::thread_key(id));
    open_chip(cx, &view);
    (id, view)
}

/// The shared selector's index of `agent`'s row `model`.
fn row_at(cx: &mut VisualTestContext, agent: &str, model: &str) -> (usize, usize) {
    let ps = cx.update(|_, cx| nova_scenes::pages::foundations::data::model_providers(cx.theme().text1));
    ps.iter()
        .enumerate()
        .find_map(|(pi, p)| (0..p.models.len()).find(|&mi| p.ids_of(mi) == Some((agent.into(), model.into()))).map(|mi| (pi, mi)))
        .unwrap_or_else(|| panic!("{agent}/{model} is a row"))
}

/// 1117 item 1: a Codex "Opus 5.5" thread's menu opens on Codex's row, not Claude's row reading the same.
#[gpui::test]
fn a_codex_twin_thread_reopens_on_the_codex_row(cx: &mut TestAppContext) {
    let api = setup("rev1117-a", cx);
    let cx = window(cx);
    twin_thread(cx, &api);
    let at = cx.update(|_, cx| {
        let p = composer::shared_picker(cx);
        let c = &p.read(cx).choice;
        (c.provider, c.model)
    });
    assert_eq!(at, row_at(cx, "codex", "gpt-twin"), "opened on Codex's row");
}

/// 1117 item 1: from that thread, Claude's twin row is a new pick: it reports Claude's ids and the thread moves.
#[gpui::test]
fn clicking_claudes_twin_row_moves_to_claude(cx: &mut TestAppContext) {
    let api = setup("rev1117-b", cx);
    let cx = window(cx);
    let (id, view) = twin_thread(cx, &api);
    let claude = row_at(cx, "claude", "default");
    let ids = cx.update(|_, cx| {
        let ps = nova_scenes::pages::foundations::data::model_providers(cx.theme().text1);
        composer::shared_picker(cx).read(cx).ids_of(claude, &ps)
    });
    assert_eq!(ids, Some(("claude".into(), "default".into())), "Claude's twin row carries its own ids");
    let comp = cx.update(|_, cx| view.read(cx).composer.clone());
    cx.update(|_, cx| comp.update(cx, |c, cx| c.set_model_ids(OPUS.into(), "", 0, ids, cx)));
    cx.run_until_parked();
    assert_eq!(next(&api, id), (Some("claude".into()), Some("default".into())), "the thread moves to Claude");
}

/// 1117 item 1: the DM header's check sits on the one row whose ids are the thread's, not on every row reading the same.
#[gpui::test]
fn the_check_mark_sits_on_one_twin_row(cx: &mut TestAppContext) {
    let api = setup("rev1117-c", cx);
    let cx = window(cx);
    let (_, _, view) = dm_of(cx, &api, Some("sonnet"));
    select(cx, &view, OPUS, 1);
    // The shared selector checks the row whose ids it opens on (1117): the thread's own.
    let (_, _, hooks) = cx.update(|_, cx| dm::model_picker(&view, cx));
    assert_eq!(hooks.ids, Some(("claude".into(), "opus".into())), "only the opus row is checked");
    assert!(!hooks.at_default, "not Agent default");
}

/// 1122: the Pilot moved from Sonnet to Codex GPT A; the reopened selector, Enter pressed and nothing else, keeps the
/// Pilot on Codex (Enter reports the row it opened on like a click does). Contract change (Max's walkthrough, Nov 21
/// 2026: "no second panel repeating Model and Autonomy over Details"): the DM's one model selector is Details' Model
/// row, so the reopened selector is that one.
#[gpui::test]
fn enter_on_the_reopened_dm_settings_selector_keeps_codex(cx: &mut TestAppContext) {
    let api = setup("rev1122-enter", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("sonnet"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| pick("GPT A".into(), "", 1, Some(("codex".into(), "gpt-a".into())), w, cx));
    cx.run_until_parked();
    assert_eq!(pilot(&api, &mate), ("codex".into(), Some("gpt-a".into())), "precondition: Pilot on Codex");
    let (current, on_pick, hooks) = cx.update(|_, cx| dm::model_picker(&view, cx));
    cx.update(|w, cx| {
        let (lw, _) = overlays::layer_size(cx);
        model_menu::open_with(Rect::new(lw - 300.0, 120.0, 260.0, 48.0), Placement::new(Side::Bottom, Align::End).gap(6.0), &current, on_pick, hooks, None, w, cx)
    });
    frames(cx);
    assert!(cx.update(|_, cx| overlays::is_open(composer::SELECTOR_ID, cx)), "the selector is open");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert!(!cx.update(|_, cx| overlays::is_open(composer::SELECTOR_ID, cx)), "Enter reached the selector");
    assert_eq!(pilot(&api, &mate), ("codex".into(), Some("gpt-a".into())), "Enter keeps the Pilot on Codex");
}

/// The owner ("choose your agent first"): the model menu lists one agent's models at a time, so an
/// `<Agent>:<name>` row of another agent is reached by pressing that agent's tab first.
/// The owner ("I don't like the effort picker under the model, I'd like to pop it to the right."): a level is in the flyout beside the menu; Right brings it out.
fn effort_out(cx: &mut VisualTestContext, sel: &str) {
    let s: &'static str = Box::leak(sel.to_string().into_boxed_str());
    if sel.starts_with("model-menu-level-") && cx.debug_bounds(s).is_none() {
        cx.simulate_keystrokes("right");
        frames(cx);
    }
}

fn agent_first(cx: &mut VisualTestContext, sel: &str) {
    let Some((agent, _)) = sel.strip_prefix("model-menu-row-").and_then(|r| r.split_once(':')) else { return };
    let row: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let tab: &'static str = Box::leak(format!("model-menu-tab-{agent}").into_boxed_str());
    if cx.debug_bounds(row).is_none() {
        if let Some(b) = cx.debug_bounds(tab) {
            cx.simulate_click(b.center(), Modifiers::none());
            cx.run_until_parked();
            for _ in 0..3 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
        }
    }
}
