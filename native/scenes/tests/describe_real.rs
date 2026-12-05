//! New Pilot on the person's data: Create hires through the core against a throwaway back end
//! (`boot_temp`), never a real agent CLI or the person's own folders. Its own file, not the page's test module:
//! the real store's change events arrive from its runtime's threads, which the lib test's scheduler refuses
//! (`cx.executor().allow_parking()` lets them through, tests/settings_real.rs has the pattern).
//!
//! Contract change (chat-style setup is dropped): New Pilot is the first run's "Make it yours" form, so
//! there is no job sentence to type; the long-sentence cap went with the talk's sentence box.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::{clis, describe};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    agent_first(cx, sel);
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

/// A window tall enough to draw the whole form, so every control below the name is painted and can be pressed.
fn tall(cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1600.)));
    draw(cx);
}

/// Types `name` over the name the form arrives with.
fn name(cx: &mut VisualTestContext, name: &str) {
    click(cx, "describe-pilot-name");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input(name);
    draw(cx);
}

/// Frames so the last change is painted before its bounds are read (tests/model_menu_ids.rs).
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn boot(cx: &mut TestAppContext, key: &'static str) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(key), cx);
        clis::set(cx, describe::sample_clis());
    });
}

/// Create on the person's data: the core makes the Pilot with the draft's name, agent, instructions and asks, its
/// permission is the access picked on the form, it has no tool limit (the form asks how much it can do, not which
/// tools) and its face is the look picked; its row is under Direct, and its DM opens.
#[gpui::test]
fn create_on_the_persons_data_makes_the_pilot(cx: &mut TestAppContext) {
    boot(cx, "describe-create");
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("pilots/new".into()), Chrome::Mac));
    cx.run_until_parked();
    tall(cx);
    assert!(cx.debug_bounds("describe-form").is_some(), "the one form");
    name(cx, "Lynx");
    click(cx, "describe-look-3:off");
    let mark = cx.update(|_, cx| describe::state(cx).draft.clone().unwrap().mark);
    assert_eq!(mark, 3, "control: the look picked is the draft's");
    // The form arrives on the access already chosen for new Pilots (Full access on this data); a move away and back
    // shows the pill pressed is the one the Pilot gets. Contract change (full auto 2e): the pills are Full access and
    // Read only, keyed by the core's own permission words (were Full access, Auto and Accept edits).
    assert!(cx.debug_bounds("describe-mode-full_autonomy:on").is_some(), "it arrives on the access already chosen");
    click(cx, "describe-mode-read_only:off");
    let picked = cx.update(|_, cx| describe::state(cx).draft.clone().unwrap().permission);
    assert_eq!(picked, "read_only", "control: the pill pressed is the draft's");
    click(cx, "describe-mode-full_autonomy:off");
    click(cx, "describe-create:on");

    let api = cx.update(|_, cx| nova_data::api(cx)).unwrap();
    let made = api
        .teammates_list(None)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Lynx")
        .expect("the core made Lynx");
    assert_eq!(made.agent, "claude");
    let said = made.pilot.instructions.clone().unwrap_or_default();
    assert!(!said.trim().is_empty(), "its instructions are the drafter's: {said}");
    assert!(
        !said.contains("Wakes:") && !said.contains("Tools:"),
        "wakes and tools are real fields, not prose: {said}"
    );
    // Contract change (Full access means no asks): Full access never stops to ask, so the Pilot keeps no
    // ask-before words.
    assert!(made.pilot.ask_before.is_empty(), "Full access asks nothing: {:?}", made.pilot.ask_before);
    // The mode picked on the card is the Pilot's permission, and its approval mode follows (Full access skips asks).
    assert_eq!(
        made.pilot.permission,
        Some(nova_data::sequence_core::pilots::Permission::FullAutonomy),
        "the card's mode"
    );
    assert_eq!(made.approval, Some(nova_data::sequence_core::approval::Mode::Skip), "Full access answers its own approvals");
    // Full access is full access: no tool list hidden behind the form holds it to its role's tools.
    assert_eq!(made.tools, None, "no tool limit: {:?}", made.tools);
    // The form asks no schedule: it wakes on a message, with no routine.
    assert!(made.routine.as_ref().is_none_or(|r| r.at.is_none() && r.every_minutes.is_none()), "no schedule: {:?}", made.routine);
    // Contract change (Pilot shapes; was a bot design): the look the card showed is a shape, and the saved Pilot draws
    // that shape, wearing no cast body.
    let face = nova_kit::icons::drawn_spec(nova_scenes::real::mark_of(&made)).expect("a face");
    let want = describe::looks()[mark];
    assert_eq!(nova_kit::marks::shape_of(&face), want, "it draws {want:?}");
    assert!(nova_kit::marks::body::worn(&face).is_none(), "no cast body: {}", nova_kit::marks::body::stored(&face));

    // The same model the sidebar draws names the new Pilot under Direct.
    let model = nova_scenes::real::sidebar(&api);
    let names: Vec<String> = model.direct.iter().map(|d| d.name.to_string()).collect();
    assert!(names.contains(&"Lynx".to_string()), "its Direct row: {names:?}");
    let route = cx.update(|w, cx| w.root::<Nova>().flatten().map(|n| n.read(cx).route.clone()).unwrap());
    assert_eq!(route, Route::Dm(made.id.into()), "its DM opens");
}

/// Creating a Full access Pilot never asked what model to run it on. The form shows the model
/// it will run on, and the one picked there is the one the Pilot is made with.
#[gpui::test]
fn create_runs_the_pilot_on_the_model_picked_on_the_last_step(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes_added("describe-model");
    let model = |id: &str, label: &str| serde_json::json!({ "id": id, "name": id, "label": label, "desc": "", "context": 200000, "efforts": [], "recommended": null });
    let cache = serde_json::json!({ "providers": {
        "claude": { "at_ms": 1, "version": null, "models": [model("sonnet", "Sonnet 5.5")] },
        "codex": { "at_ms": 1, "version": null, "models": [model("gpt-twin", "GPT Twin"), model("gpt-6", "GPT-6")] },
    } });
    let dir = nova_data::seq_shell::live::data_dir();
    std::fs::write(dir.join("models-cache.describe.tmp"), cache.to_string()).unwrap();
    std::fs::rename(dir.join("models-cache.describe.tmp"), dir.join("models-cache.json")).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        clis::at_launch(cx);
    });
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("pilots/new".into()), Chrome::Mac));
    cx.run_until_parked();
    tall(cx);
    name(cx, "Otter");
    assert!(cx.debug_bounds("describe-model").is_some(), "the form asks the model");
    click(cx, "describe-model");
    draw(cx);
    // Contract change (the picker redo, Nov 28: no rail): Codex's first model is a row of Codex's group.
    click(cx, "model-menu-row-Codex:GPT Twin");
    cx.run_until_parked();
    draw(cx);
    // A closed menu still takes the pointer while it leaves.
    std::thread::sleep(std::time::Duration::from_millis(300));
    draw(cx);
    click(cx, "describe-create:on");
    let api = cx.update(|_, cx| nova_data::api(cx)).unwrap();
    let made = api.teammates_list(None).unwrap().into_iter().find(|t| t.name == "Otter").expect("the core made Otter");
    assert_eq!((made.agent.as_str(), made.model.as_deref()), ("codex", Some("gpt-twin")));
}

/// Choose your agent first: the model menu lists one agent's models at a time, so an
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
