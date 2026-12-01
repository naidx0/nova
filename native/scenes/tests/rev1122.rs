//! Reviewer tests for PR 1122 (ticket 1117): model menus open on the thread's own ids.
//! Same catalogue as rev1109: Claude lists `default` and `opus` both as "Opus 5.5"; Codex lists `gpt-twin` reading the same.

use std::sync::Arc;

use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_data::serde_json::json;
use nova_data::Api;
use nova_kit::overlays::{self, Rect};
use nova_kit::ActiveTheme;
use nova_scenes::chat::{data, dm, ThreadView};
use nova_scenes::pages::foundations::{composer, model_menu};

const OPUS: &str = "Opus 5.5";

fn model(id: &str, label: &str, efforts: &[&str]) -> nova_data::serde_json::Value {
    json!({"id": id, "name": label, "desc": "", "context": 1000000, "efforts": efforts, "recommended": "medium", "label": label})
}

fn setup(tag: &str, cx: &mut TestAppContext) -> Arc<Api> {
    // The real back end wakes this test from its runtime threads (real_backend_parking).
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
    // Every test in this binary shares one SEQUENCE_DATA (isolate is once per process), so the cache file is the
    // process's, not the test's (ticket 1163). It is written exactly once, before any test reads it: no test ever
    // rewrites it under another's read, and the precondition below only sees this binary's own catalogue.
    static CACHE: std::sync::Once = std::sync::Once::new();
    CACHE.call_once(|| {
        let dir = std::path::Path::new(&dir);
        let tmp = dir.join("models-cache.rev1122.tmp");
        std::fs::write(&tmp, nova_data::serde_json::to_vec(&cache).unwrap()).unwrap();
        std::fs::rename(&tmp, dir.join("models-cache.json")).unwrap();
    });
    let reg = Api::list_models();
    assert_eq!(
        reg.provider("codex").unwrap().models.len(),
        2,
        "precondition: the cache is read"
    );
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn window(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_nova, vcx) = cx.add_window_view(|_, _| {
        nova_scenes::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac)
    });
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
    let s: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let at = cx
        .debug_bounds(s)
        .unwrap_or_else(|| panic!("{sel} drawn"))
        .center();
    cx.simulate_click(at, Modifiers::none());
    frames(cx);
}

fn drawn(cx: &mut VisualTestContext, sel: &str) -> bool {
    frames(cx);
    let s: &'static str = Box::leak(sel.to_string().into_boxed_str());
    cx.debug_bounds(s).is_some()
}

fn thread_view(cx: &mut VisualTestContext, key: String) -> Entity<ThreadView> {
    cx.update(|_, cx| cx.new(|cx| ThreadView::new(data::source(cx).thread(&key), cx)))
}

fn next(api: &Api, id: i64) -> (Option<String>, Option<String>) {
    let n = api.turn_next_get(id).unwrap();
    (n.agent, n.model)
}

fn pilot(api: &Api, id: &str) -> (String, Option<String>) {
    let t = api
        .teammates_list(None)
        .unwrap()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap();
    (t.agent, t.model)
}

fn label_of(provider: &str) -> String {
    model_menu::agent_label(&Api::list_models().provider(provider).unwrap().name)
}

fn high_of(name: &str) -> (usize, String) {
    let ls = composer::levels_of(name);
    let i = ls
        .iter()
        .position(|l| l.id.as_ref() == "high")
        .expect("has high");
    (i, ls[i].label.to_string())
}

fn open_chip(cx: &mut VisualTestContext, view: &Entity<ThreadView>) {
    let hook = cx.update(|_, cx| {
        view.read(cx)
            .composer
            .read(cx)
            .on_model
            .clone()
            .expect("the chip hook")
    });
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        hook(Some(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0)), w, cx);
    });
    frames(cx);
}

fn dm_of(
    cx: &mut VisualTestContext,
    api: &Api,
    model: Option<&str>,
) -> (String, i64, Entity<ThreadView>) {
    let mate = api
        .teammate_save(
            Draft {
                name: "Scout".into(),
                agent: "claude".into(),
                model: model.map(Into::into),
                ..Draft::default()
            },
            None,
            None,
        )
        .expect("a pilot");
    let dm_id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"]
        .as_i64()
        .expect("its DM thread");
    let view = thread_view(cx, format!("dm:{}", mate.id));
    (mate.id, dm_id, view)
}

/// Where the shared selector stands, as (agent id, model id).
fn picker_at(cx: &mut VisualTestContext) -> Option<(String, String)> {
    cx.update(|_, cx| {
        let ps = nova_scenes::pages::foundations::data::model_providers(cx.theme().text1);
        let c = &composer::shared_picker(cx).read(cx).choice;
        ps.get(c.provider).and_then(|p| p.ids_of(c.model))
    })
}

/// Opens the DM's model selector where its settings live. Contract change (Max's walkthrough, Nov 21 2026: no
/// second panel repeating Model and Autonomy over Details): the Pilot's card has no selector of its own, so this is
/// Details' Model row, the app's one selector with the thread's hooks (the real `dm::model_picker` path).
fn open_settings_selector(cx: &mut VisualTestContext, view: &Entity<ThreadView>) {
    let ids = cx.update(|_, cx| {
        (
            view.read(cx)
                .model
                .real
                .as_ref()
                .map(|r| (r.agent.clone(), r.model.clone())),
            view.read(cx).model.model.to_string(),
        )
    });
    let (current, on_pick, hooks) = cx.update(|_, cx| dm::model_picker(view, cx));
    cx.update(|w, cx| {
        let (lw, _) = overlays::layer_size(cx);
        let placement = overlays::Placement::new(overlays::Side::Bottom, overlays::Align::End).gap(6.);
        model_menu::open_with(Rect::new(lw - 300.0, 120.0, 260.0, 48.0), placement, &current, on_pick, hooks, None, w, cx)
    });
    eprintln!(
        "R1122 settings: thread ids/text {ids:?}, picker right after open {:?}",
        picker_at(cx)
    );
    frames(cx);
}

fn close_all(cx: &mut VisualTestContext) {
    cx.update(overlays::close);
    frames(cx);
}

/// Q2/HIGH candidate. DM settings: the Pilot moved to Codex in the settings selector, then the selector is reopened
/// and only the effort changes. The Pilot must stay on Codex (an effort change never changes the model or the CLI).
#[gpui::test]
fn r1122_dm_settings_effort_after_moving_pilot_to_codex_keeps_codex(cx: &mut TestAppContext) {
    let api = setup("rev1122-a", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    // A fresh row in the settings selector (Codex's GPT A): what the row click reports (its own ids).
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            "GPT A".into(),
            "",
            1,
            Some(("codex".into(), "gpt-a".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "precondition: Pilot on Codex"
    );
    open_settings_selector(cx, &view);
    let at = picker_at(cx);
    eprintln!("R1122-A settings selector reopened on {at:?}");
    let (_, hl) = high_of("GPT A");
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "an effort change keeps the Pilot on Codex (selector opened on {at:?})"
    );
}

/// Same, the person presses nothing but Enter on the reopened selector (dm.rs key path).
#[gpui::test]
fn r1122_dm_settings_reopen_points_at_the_pilots_current_model(cx: &mut TestAppContext) {
    let api = setup("rev1122-b", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            "GPT A".into(),
            "",
            1,
            Some(("codex".into(), "gpt-a".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(pilot(&api, &mate).0, "codex");
    open_settings_selector(cx, &view);
    assert_eq!(
        picker_at(cx),
        Some(("codex".into(), "gpt-a".into())),
        "the reopened selector stands on the Pilot's current model"
    );
}

/// Q1 via the real chip, twin thread: Codex rows show; the opened twin row and an effort change both keep codex/gpt-twin;
/// Runs on > Claude then the Opus row moves to Claude (Q5: driven through the real menu, not set_model_ids).
#[gpui::test]
fn r1122_chip_menu_on_codex_twin_thread_real_clicks(cx: &mut TestAppContext) {
    let api = setup("rev1122-c", cx);
    let cx = window(cx);
    let id = api
        .create_thread("Parser".into(), "codex".into(), None, None, None)
        .unwrap();
    api.turn_switch_model(id, "codex", "gpt-twin", None)
        .unwrap();
    let view = thread_view(cx, nova_scenes::real::thread_key(id));
    open_chip(cx, &view);
    assert!(
        drawn(cx, "model-menu-row-GPT A"),
        "the menu lists Codex's rows"
    );
    assert_eq!(
        picker_at(cx),
        Some(("codex".into(), "gpt-twin".into())),
        "opened on Codex's twin row"
    );
    click(cx, &format!("model-menu-row-{}:{OPUS}", label_of("codex")));
    assert_eq!(
        next(&api, id),
        (Some("codex".into()), Some("gpt-twin".into())),
        "re-click on the opened row keeps it"
    );
    open_chip(cx, &view);
    let (_, hl) = high_of(OPUS);
    let hl = composer::levels_of(OPUS)
        .into_iter()
        .find(|l| l.id.as_ref() == "high")
        .map(|l| l.label.to_string())
        .unwrap_or(hl);
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        next(&api, id),
        (Some("codex".into()), Some("gpt-twin".into())),
        "an effort change keeps codex/gpt-twin"
    );
    // Enter on the reopened menu (no move).
    open_chip(cx, &view);
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert_eq!(
        next(&api, id),
        (Some("codex".into()), Some("gpt-twin".into())),
        "Enter on the opened row keeps codex/gpt-twin"
    );
    open_chip(cx, &view);
    // Contract change (the picker redo, Nov 28: no rail): Claude's first model is a row of Claude's group.
    let sonnet = model_menu::model_label("sonnet").expect("Claude's Sonnet");
    // The owner ("choose your agent first"): the menu opens on Codex's models; Claude's row is reached by its tab.
    click(cx, &format!("model-menu-row-{}:{sonnet}", label_of("claude")));
    assert_eq!(
        next(&api, id),
        (Some("claude".into()), Some("sonnet".into())),
        "Runs on Claude: its first model"
    );
    open_chip(cx, &view);
    click(cx, &format!("model-menu-row-{}:{OPUS}", label_of("claude")));
    let moved = next(&api, id);
    assert_eq!(
        moved.0.as_deref(),
        Some("claude"),
        "Claude's Opus row moves within Claude"
    );
    assert!(
        matches!(moved.1.as_deref(), Some("default") | Some("opus")),
        "a Claude Opus id: {moved:?}"
    );
    // Runs on > Codex then back: the opened row reports no ids; the store's ids stay Claude's.
    open_chip(cx, &view);
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        next(&api, id),
        moved,
        "an effort change keeps the Claude Opus id that was picked"
    );
}

/// Q3: a thread whose stored model id is not its agent's any more (codex/opus: only Claude lists `opus`).
#[gpui::test]
fn r1122_stale_ids_effort_change_evidence(cx: &mut TestAppContext) {
    let api = setup("rev1122-d", cx);
    let cx = window(cx);
    let id = api
        .create_thread("Parser".into(), "codex".into(), None, None, None)
        .unwrap();
    let sw = api.turn_switch_model(id, "codex", "opus", None);
    eprintln!(
        "R1122-D switch to codex/opus: {:?}",
        sw.as_ref().map(|_| ()).map_err(|e| e.message.clone())
    );
    let view = thread_view(cx, nova_scenes::real::thread_key(id));
    let chip = cx.update(|_, cx| view.read(cx).composer.read(cx).config.model.to_string());
    eprintln!("R1122-D chip text {chip:?}");
    if chip.is_empty() {
        return;
    }
    open_chip(cx, &view);
    eprintln!("R1122-D opened on {:?}", picker_at(cx));
    let hl = composer::levels_of(OPUS)
        .into_iter()
        .find(|l| l.id.as_ref() == "high")
        .map(|l| l.label.to_string())
        .unwrap();
    if drawn(cx, &format!("model-menu-level-{hl}")) {
        click(cx, &format!("model-menu-level-{hl}"));
    }
    eprintln!("R1122-D after effort change: {:?}", next(&api, id));
}

/// Q4: the model selector opened from the box's model item (the plus no longer holds it, Max's Nov 25 walk) on
/// claude/opus and codex/gpt-twin threads: an effort change reported the way the selector reports it keeps the
/// thread's ids.
#[gpui::test]
fn r1122_strip_model_text_path_effort_keeps_ids(cx: &mut TestAppContext) {
    let api = setup("rev1122-e", cx);
    let cx = window(cx);
    for (agent, m) in [
        ("claude", "opus"),
        ("codex", "gpt-twin"),
        ("claude", "default"),
    ] {
        let id = api
            .create_thread("Parser".into(), agent.into(), None, None, None)
            .unwrap();
        api.turn_switch_model(id, agent, m, None).unwrap();
        let view = thread_view(cx, nova_scenes::real::thread_key(id));
        let hook = cx.update(|_, cx| {
            view.read(cx)
                .composer
                .read(cx)
                .on_model
                .clone()
                .expect("the model hook")
        });
        cx.update(|w, cx| {
            let (_, lh) = overlays::layer_size(cx);
            hook(Some(Rect::new(40.0, lh - 60.0, 28.0, 28.0)), w, cx);
        });
        frames(cx);
        // The submenu's effort segment: report_args on the current choice with a new effort.
        let (name, ids) = cx.update(|_, cx| {
            let ps = nova_scenes::pages::foundations::data::model_providers(cx.theme().text1);
            let p = composer::shared_picker(cx);
            let p = p.read(cx);
            (
                p.model_name(&ps),
                p.ids_of((p.choice.provider, p.choice.model), &ps),
            )
        });
        let (hi, _) = high_of(&name);
        let comp = cx.update(|_, cx| view.read(cx).composer.clone());
        cx.update(|_, cx| {
            comp.update(cx, |c, cx| {
                c.set_model_ids(name.clone(), "", hi, ids.clone(), cx)
            })
        });
        cx.run_until_parked();
        close_all(cx);
        assert_eq!(
            next(&api, id),
            (Some(agent.into()), Some(m.into())),
            "{agent}/{m}: the strip's model selector effort keeps ids (reported {name} {ids:?})"
        );
    }
}

/// LOW evidence: the DM header check after a settings-panel move.
#[gpui::test]
fn r1122_dm_header_check_after_settings_move_evidence(cx: &mut TestAppContext) {
    let api = setup("rev1122-f", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("opus"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            OPUS.into(),
            "",
            1,
            Some(("claude".into(), "default".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        pilot(&api, &mate),
        ("claude".into(), Some("default".into()))
    );
    let (_, _, hooks) = cx.update(|_, cx| dm::model_picker(&view, cx));
    eprintln!("R1122-F header opens on {:?} after settings moved the Pilot to claude/default", hooks.ids);
    // Reopen settings and press nothing but an effort change: the Pilot must stay on default.
    open_settings_selector(cx, &view);
    eprintln!("R1122-F settings reopened on {:?}", picker_at(cx));
    let (_, hl) = high_of(OPUS);
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        pilot(&api, &mate),
        ("claude".into(), Some("default".into())),
        "an effort change keeps default"
    );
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

/// HIGH candidate with the thread ids set by the header: header pick (thread only), then the settings selector moves the
/// Pilot to Codex, then the settings selector is reopened and only the effort changes. Walk r6: after the move the
/// view read Codex while the thread's stored next model stayed Claude Opus; the stored pick moves with it.
#[gpui::test]
fn r1122_dm_header_pick_then_settings_codex_then_effort_keeps_codex(cx: &mut TestAppContext) {
    let api = setup("rev1122-g", cx);
    let cx = window(cx);
    let (mate, dm_id, view) = dm_of(cx, &api, Some("opus"));
    select(cx, &view, OPUS, 1);
    assert_eq!(next(&api, dm_id), (Some("claude".into()), Some("opus".into())), "control: the header pick is stored on the thread");
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            "GPT A".into(),
            "",
            1,
            Some(("codex".into(), "gpt-a".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "precondition: Pilot on Codex"
    );
    let shown = cx.update(|_, cx| view.read(cx).model.real.as_ref().map(|r| (r.agent.clone(), r.model.clone())));
    assert_eq!(shown, Some(("codex".into(), Some("gpt-a".into()))), "the view reads Codex");
    assert_eq!(next(&api, dm_id), (Some("codex".into()), Some("gpt-a".into())), "the thread's stored next model is what the view reads");
    open_settings_selector(cx, &view);
    let at = picker_at(cx);
    eprintln!("R1122-G settings selector reopened on {at:?}");
    let ls = composer::levels_of(&cx.update(|_, cx| {
        let ps = nova_scenes::pages::foundations::data::model_providers(cx.theme().text1);
        composer::shared_picker(cx).read(cx).model_name(&ps)
    }));
    let hl = ls.iter().find(|l| l.id.as_ref() == "high").map(|l| l.label.to_string()).unwrap();
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "an effort change keeps the Pilot on Codex (selector opened on {at:?})"
    );
}

/// HIGH candidate, ids that resolve to a row: Pilot on Sonnet; the settings selector moves it to Codex GPT A; the
/// selector is reopened (same DM view) and only the effort changes. The Pilot must stay on Codex.
#[gpui::test]
fn r1122_dm_settings_sonnet_to_codex_then_effort_keeps_codex(cx: &mut TestAppContext) {
    let api = setup("rev1122-h", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("sonnet"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            "GPT A".into(),
            "",
            1,
            Some(("codex".into(), "gpt-a".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "precondition: Pilot on Codex"
    );
    open_settings_selector(cx, &view);
    let at = picker_at(cx);
    eprintln!("R1122-H settings selector reopened on {at:?}");
    let name = cx.update(|_, cx| {
        let ps = nova_scenes::pages::foundations::data::model_providers(cx.theme().text1);
        composer::shared_picker(cx).read(cx).model_name(&ps)
    });
    let hl = composer::levels_of(&name)
        .iter()
        .find(|l| l.id.as_ref() == "high")
        .map(|l| l.label.to_string())
        .unwrap();
    click(cx, &format!("model-menu-level-{hl}"));
    assert_eq!(
        pilot(&api, &mate),
        ("codex".into(), Some("gpt-a".into())),
        "an effort change keeps the Pilot on Codex (selector opened on {at:?})"
    );
}

/// Same start; the reopened selector must stand on the Pilot's current model (Codex GPT A), not the view's old ids.
#[gpui::test]
fn r1122_dm_settings_sonnet_to_codex_reopens_on_codex(cx: &mut TestAppContext) {
    let api = setup("rev1122-i", cx);
    let cx = window(cx);
    let (mate, _, view) = dm_of(cx, &api, Some("sonnet"));
    let pick = dm::keep_handler(&view);
    cx.update(|w, cx| {
        pick(
            "GPT A".into(),
            "",
            1,
            Some(("codex".into(), "gpt-a".into())),
            w,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(pilot(&api, &mate).0, "codex");
    open_settings_selector(cx, &view);
    assert_eq!(
        picker_at(cx),
        Some(("codex".into(), "gpt-a".into())),
        "the reopened selector stands on the Pilot's model"
    );
}

/// The owner ("choose your agent first"): the model menu lists one agent's models at a time, so an
/// `<Agent>:<name>` row of another agent is reached by pressing that agent's tab first.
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
