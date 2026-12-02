//! #1034: the Models fold-out's reorder and custom models. A move persists the order (`models.order`) and the model
//! pickers list by it; a custom model (id, name, effort levels, copied from another) is saved per provider
//! (`models.custom`), listed in the fold-out and offered by the pickers, then gone after removal. Scene data only. Its
//! own test binary: it points the UI settings at a test folder for the whole process; the tests take turns on it.

use std::sync::Mutex;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::testing::TestDir;
use nova_kit::overlays::menu::Lead;
use nova_kit::overlays::{Align, Placement, Rect, Side};
use nova_scenes::pages::foundations::composer::{self, OnPick};
use nova_scenes::pages::foundations::data::{model_providers, ModelProvider};
use nova_scenes::pages::foundations::settings;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

static TURN: Mutex<()> = Mutex::new(());

fn data_dir() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<TestDir> = std::sync::OnceLock::new();
    let d = DIR.get_or_init(|| TestDir::new(format!("1034v-models-{}", std::process::id())));
    std::env::set_var("SEQUENCE_DATA", d.path());
    settings::enable_for_this_test();
    d.path().to_path_buf()
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("providers/claude/models".into()), Chrome::Mac));
    // The page with its add form open is longer than the 1080 test window (BRAND 5's line boxes, Nov 23 2026); a
    // person scrolls, the test opens a taller window, as pilot_rows_remove does.
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1600.)));
    frames(vcx);
    vcx
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        });
    }
}

fn sel(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

fn drawn(cx: &mut VisualTestContext, s: &str) -> bool {
    cx.debug_bounds(sel(s)).is_some()
}

fn click(cx: &mut VisualTestContext, s: &str) {
    let b = cx.debug_bounds(sel(s)).unwrap_or_else(|| panic!("{s} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    frames(cx);
}

fn type_in(cx: &mut VisualTestContext, field: &str, text: &str) {
    click(cx, field);
    cx.simulate_input(text);
    frames(cx);
}

/// The fold-out's model ids, top to bottom.
fn fold_order(cx: &mut VisualTestContext, ids: &[&str]) -> Vec<String> {
    let mut at: Vec<(f32, String)> = ids
        .iter()
        .map(|id| {
            let b = cx.debug_bounds(sel(&format!("model-star-{id}:false"))).unwrap_or_else(|| panic!("{id} is listed"));
            (f32::from(b.origin.y), id.to_string())
        })
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.into_iter().map(|(_, id)| id).collect()
}

const IDS: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

/// Opens the shared picker the way the composer's chip does (it reads Settings' model prefs as it opens).
fn open_picker(vcx: &mut VisualTestContext) {
    let on_pick: OnPick = std::rc::Rc::new(|_, _, _, _, _, _| {});
    let anchor = Rect::new(400.0, 600.0, 120.0, 28.0);
    vcx.update(|w, cx| composer::open_model_selector(anchor, Placement::new(Side::Top, Align::Start), "", on_pick, None, w, cx));
    frames(vcx);
}

#[gpui::test]
fn a_reorder_persists_and_the_picker_follows_it(cx: &mut TestAppContext, restarted: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = data_dir();
    let vcx = open(cx);
    assert_eq!(fold_order(vcx, &IDS), IDS, "the CLI's own order first");

    click(vcx, "model-down-claude-opus-5-5");
    click(vcx, "model-up-claude-haiku-5-5");
    let want = ["claude-sonnet-5-5", "claude-haiku-5-5", "claude-opus-5-5"];
    assert_eq!(fold_order(vcx, &IDS), want, "Opus moved down, then Haiku up past it");
    assert_eq!(settings::get_in(&dir, "models.order").as_deref(), Some(want.join("\n").as_str()), "the order is in the file");

    // The picker (the chip's menu and the Runs-on selector share it) lists the provider's models in that order.
    open_picker(vcx);
    let pick = vcx.update(|_, cx| composer::shared_picker(cx));
    let m = |n: &str| (n.to_string().into(), Default::default());
    let ps = vec![
        ModelProvider { name: "Favourites".into(), lead: Lead::None, models: vec![], agent: "".into(), ids: vec![] },
        ModelProvider {
            name: "Anthropic".into(),
            lead: Lead::None,
            models: vec![m("Opus 5.5"), m("Sonnet 5.5"), m("Haiku 5.5")],
            agent: "claude".into(),
            ids: IDS.iter().map(|s| s.to_string().into()).collect(),
        },
    ];
    let listed = vcx.update(|_, cx| {
        let p = pick.read(cx);
        assert_eq!(p.showing, 1, "the picker shows Anthropic");
        p.listed(&ps)
    });
    assert_eq!(listed, [(1, 1), (1, 2), (1, 0)], "Sonnet, Haiku, Opus: the fold-out's order");

    // A second app on the same settings reads the order back.
    let again = open(restarted);
    assert_eq!(fold_order(again, &IDS), want, "the restarted app keeps the order");
}

#[gpui::test]
fn a_custom_model_is_listed_and_offered_then_gone_after_removal(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = data_dir();
    let vcx = open(cx);
    assert!(!drawn(vcx, "models-claude-form"), "the add form is closed until asked for");
    click(vcx, "models-claude-add");
    assert!(drawn(vcx, "models-claude-form"), "Add custom model opens its form");
    type_in(vcx, "models-claude-new-id", "my-opus");
    type_in(vcx, "models-claude-new-name", "My Opus");
    // Copy from Opus 5.5: its effort levels fill in; the typed name stays.
    click(vcx, "models-claude-copy");
    click(vcx, "models-copy-claude-opus-5-5");
    click(vcx, "models-claude-save");
    assert!(!drawn(vcx, "models-claude-form"), "saving closes the form");
    assert_eq!(
        settings::get_in(&dir, "models.custom").as_deref(),
        Some("claude\tmy-opus\tMy Opus\tlow,medium,high,xhigh,max"),
        "saved per provider with the copied effort levels"
    );
    assert!(drawn(vcx, "model-star-my-opus:false"), "the custom model is listed in the fold-out");

    // The pickers' model list offers it under its provider, with its own effort levels.
    let offered = |vcx: &mut VisualTestContext| {
        vcx.update(|_, _| model_providers(gpui::black()))
            .iter()
            .find(|p| p.name.as_ref() == "Anthropic")
            .map(|p| p.models.iter().any(|m| m.0.as_ref() == "My Opus"))
            .unwrap_or(false)
    };
    assert!(offered(vcx), "the Runs-on picker lists My Opus under Anthropic");
    let levels: Vec<String> = composer::levels_of("My Opus").into_iter().map(|l| l.id.to_string()).collect();
    assert_eq!(levels, ["low", "medium", "high", "xhigh", "max"], "its effort levels are its own");

    click(vcx, "model-remove-my-opus");
    assert!(!drawn(vcx, "model-star-my-opus:false"), "removed from the fold-out");
    assert!(!offered(vcx), "and from the pickers");
    assert_eq!(settings::get_in(&dir, "models.custom").as_deref(), Some(""), "and from the file");
}

/// PR 1245 review M2/M3: a custom model may not reuse a listed model's id or name (it would take that model's row and
/// effort levels), and Copy from never fills in the source's own name; each refusal says why in the form.
#[gpui::test]
fn the_add_form_refuses_a_listed_id_or_name_and_says_why(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = data_dir();
    settings::set("models.custom", "");
    let vcx = open(cx);
    click(vcx, "models-claude-add");
    assert!(!drawn(vcx, "models-claude-error:name-taken"), "no message before anything is refused");

    // Copy from with no name typed: the source's name is not taken.
    click(vcx, "models-claude-copy");
    click(vcx, "models-copy-claude-opus-5-5");
    assert!(drawn(vcx, "models-claude-error:name-taken"), "Copy from says the source's name is taken");

    // A listed id is refused.
    type_in(vcx, "models-claude-new-id", "claude-sonnet-5-5");
    type_in(vcx, "models-claude-new-name", "Mine");
    click(vcx, "models-claude-save");
    assert!(drawn(vcx, "models-claude-form"), "the form stays open");
    assert!(!drawn(vcx, "models-claude-error:name-taken"), "typing clears the old message");
    assert!(drawn(vcx, "models-claude-error:id-taken"), "and says the id is listed");
    assert_eq!(settings::get_in(&dir, "models.custom").unwrap_or_default(), "", "nothing saved");
}
