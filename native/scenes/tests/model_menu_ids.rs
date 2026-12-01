//! 1102: model menus hand over the picked row's id, never its label text. A CLI can list two rows that read the same
//! ("Opus 5.5" for its `default` and for the `opus` alias; a Codex row named like a Claude model): a click stores exactly
//! the row it was. Its own process: the models cache it writes is process-wide.

use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::overlays::{self, Rect};
use nova_scenes::chat::view::ThreadView;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The fake CLIs' model lists: two Claude rows read "Opus 5.5", and Codex's first row reads the same.
fn twin_models(tag: &str) {
    let model = |id: &str, label: &str| serde_json::json!({ "id": id, "name": id, "label": label, "desc": "", "context": 200000, "efforts": [], "recommended": null });
    let claude = [model("sonnet", "Sonnet 5.5"), model("default", "Opus 5.5"), model("opus", "Opus 5.5")];
    let codex = [model("gpt-twin", "Opus 5.5"), model("gpt-6", "GPT-6")];
    let cache = serde_json::json!({ "providers": {
        "claude": { "at_ms": 1, "version": null, "models": claude },
        "codex": { "at_ms": 1, "version": null, "models": codex },
    } });
    // The data folder is shared by the whole test binary: never leave the cache half-written for a reader (ticket 1163).
    let dir = nova_data::seq_shell::live::data_dir();
    let tmp = dir.join(format!("models-cache.{tag}.tmp"));
    std::fs::write(&tmp, cache.to_string()).unwrap();
    std::fs::rename(&tmp, dir.join("models-cache.json")).unwrap();
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn each_model_row_stores_its_own_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // Contract change (provider add flow, Nov 24): a picker offers only providers the person added.
    let booted = nova_data::testing::boot_fakes_added("menu-ids-1102");
    twin_models("menu-ids-1102");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    let next = |api: &nova_data::Api| {
        let n = api.turn_next_get(id).unwrap();
        (n.agent.unwrap_or_default(), n.model.unwrap_or_default())
    };
    let (_root, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    let key = nova_scenes::real::thread_key(id);
    let view = cx.update(|_, cx| {
        let model = nova_scenes::chat::data::source(cx).thread(&key);
        cx.new(|cx| ThreadView::new(model, cx))
    });

    // The DM header's model menu: rows 0..2 are sonnet, default, opus. From another model, each "Opus 5.5" row is itself.
    let click_row = |i: usize, cx: &mut VisualTestContext| {
        // Nov 22: the DM's Model row is the app's one selector; a row is its agent and model ids.
        let (_, on_pick, _) = cx.update(|_, cx| nova_scenes::chat::dm::model_picker(&view, cx));
        let model = ["sonnet", "default", "opus"][i];
        cx.update(|w, cx| on_pick("Opus 5.5".into(), "", 0, Some(("claude".into(), model.into())), w, cx));
    };
    for (row, want) in [(2, "opus"), (0, "sonnet"), (1, "default"), (0, "sonnet"), (2, "opus")] {
        click_row(row, cx);
        assert_eq!(next(&api), ("claude".to_string(), want.to_string()), "header row {row}");
    }

    // The composer's model menu, Codex's group: its first row reads "Opus 5.5" too and runs on Codex.
    let composer = cx.update(|_, cx| view.read(cx).composer.clone());
    let open = cx.update(|_, cx| composer.read(cx).on_model.clone()).expect("the chip opens the model menu");
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        open(Some(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0)), w, cx);
    });
    draw(cx);
    agent_first(cx, "model-menu-row-Codex:Opus 5.5");
    let codex = cx.debug_bounds("model-menu-row-Codex:Opus 5.5").expect("Codex's Opus 5.5 row").center();
    cx.simulate_click(codex, Modifiers::none());
    draw(cx);
    assert_eq!(next(&api), ("codex".to_string(), "gpt-twin".to_string()), "the Codex row runs on Codex");
}

/// Max, Nov 22 (T3 Code's rule), through the real path: the composer's model menu offers only providers switched on
/// AND connected. Contract change (provider add flow, Nov 24): a provider is saved only after its passing test run,
/// so before any check both added fakes are offered; once the person's check finds them signed out neither is in the
/// rail, and once their login exists and the check sees it, both are again.
#[gpui::test]
fn an_installed_but_signed_out_provider_is_not_in_the_menu(cx: &mut TestAppContext) {
    use nova_kit::overlays::{Align, Placement, Side};
    use nova_scenes::pages::foundations::model_menu;
    use nova_scenes::pages::settings::clis::{self, SignIn};
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("menu-connected");
    let home = booted.paths.home.clone();
    // Contract change (provider add flow, Nov 24): the person added both; only added providers can be offered at all.
    for (kind, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
        booted.api.accounts_use_default(kind, name, "default").expect("the person added the fake");
    }
    twin_models("menu-connected");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let (_root, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    let open = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            overlays::close(w, cx);
            let (lw, lh) = overlays::layer_size(cx);
            let on_pick: nova_scenes::pages::foundations::composer::OnPick = std::rc::Rc::new(|_, _, _, _, _, _| {});
            model_menu::open(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "", on_pick, None, w, cx);
        });
        draw(cx);
    };
    let offered = |cx: &mut VisualTestContext, name: &str| cx.debug_bounds(Box::leak(format!("model-menu-group-{name}").into_boxed_str())).is_some();
    let settle = |cx: &mut VisualTestContext, want: SignIn| {
        for _ in 0..400 {
            let done = cx.update(|_, cx| clis::clis(cx).is_some_and(|e| e.read(cx).list.iter().any(|c| c.kind == "claude" && c.installed() && c.sign_in == want)));
            if done {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.run_until_parked();
        }
        panic!("the CLI check never said {want:?}");
    };

    open(cx);
    assert!(cx.debug_bounds("model-menu").is_some(), "control: the menu is open");
    assert!(offered(cx, "Claude Code") && offered(cx, "Codex"), "first open: saved after a passing run, known to be connected");
    // Nothing checks at launch: the person's check of each provider (its row's Check again).
    let check = |cx: &mut VisualTestContext| cx.update(|_, cx| ["claude", "codex"].into_iter().for_each(|k| clis::refresh_one(k, cx)));
    check(cx);
    settle(cx, SignIn::SignedOut);
    open(cx);
    assert!(!offered(cx, "Claude Code") && !offered(cx, "Codex"), "checked and signed out: still not offered");

    // Each added CLI signs in in its own default home, where its account runs it.
    for dir in [home.clone(), home.join(".claude"), home.join(".codex")] {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".signed-in"), "").unwrap();
    }
    check(cx);
    settle(cx, SignIn::SignedIn);
    open(cx);
    assert!(offered(cx, "Claude Code") && offered(cx, "Codex"), "signed in: both are offered");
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
