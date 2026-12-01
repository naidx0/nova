//! Max, Nov 22: Providers is T3 Code's Providers page, master–detail. Each listed provider's row carries a live switch
//! that never changes the selection; a click selects a provider and its detail (accounts, runtime, models) answers
//! beside the list; the list holds what is set up and Add provider's grid the rest; Add provider is one dialog with a
//! stepper over Provider, Identity and Config. Scene data only (no back end).

use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_kit::motion;
use nova_scenes::pages::foundations::settings;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};


/// Points the UI settings at this process's own throwaway folder before enabling them: the tests here flip switches
/// and hide models, which must never land in the person's ~/.sequence (they did, Nov 22).
fn enable_isolated() {
    static DIR: std::sync::OnceLock<nova_data::testing::TestDir> = std::sync::OnceLock::new();
    let d = DIR.get_or_init(|| nova_data::testing::TestDir::new(format!("{}-{}", module_path!(), std::process::id())));
    std::env::set_var("SEQUENCE_DATA", d.path());
    settings::enable_for_this_test();
}

fn open_at<'a>(cx: &'a mut TestAppContext, route: &str, t: &mut Instant) -> &'a mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    motion::set_virtual_now(Some(*t));
    let route = route.to_string();
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(route.into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, t);
    vcx
}

/// Frames until nothing moves, on a virtual clock (the dialog scales in).
fn settle(cx: &mut VisualTestContext, t: &mut Instant) {
    for _ in 0..40 {
        *t += Duration::from_millis(50);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            return;
        }
    }
    panic!("the page never came to rest");
}

fn drawn(cx: &mut VisualTestContext, sel: &str) -> bool {
    cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some()
}

fn click(cx: &mut VisualTestContext, sel: &str, t: &mut Instant) {
    let b = cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    settle(cx, t);
}

/// Frames until a selector appears: the provider probe and the one test run happen on real background threads.
fn wait_drawn(cx: &mut VisualTestContext, sel: &str, t: &mut Instant) {
    for _ in 0..500 {
        *t += Duration::from_millis(20);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let _ = cx.update(|window, cx| window.simulate_next_frame(cx));
        if drawn(cx, sel) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{sel} never appeared");
}

#[gpui::test]
fn a_rows_switch_flips_live_and_leaves_the_selection(cx: &mut TestAppContext) {
    enable_isolated();
    let mut t = Instant::now();
    let vcx = open_at(cx, "providers/codex", &mut t);
    assert!(drawn(vcx, "provider-claude-on:on"), "a listed provider's row carries its switch, selected or not");
    assert!(!drawn(vcx, "provider-gemini-on:on") && !drawn(vcx, "provider-gemini-on:off"), "control: a provider with nothing set up is not listed");
    click(vcx, "provider-claude-on", &mut t);
    assert!(drawn(vcx, "provider-claude-on:off"), "one press turns it off, no save step");
    assert!(drawn(vcx, "provider-codex:selected") && !drawn(vcx, "provider-claude:selected"), "the press does not select the row");
    click(vcx, "provider-claude-on", &mut t);
    assert!(drawn(vcx, "provider-claude-on:on"), "a second press turns it on again");
}

#[gpui::test]
fn a_row_selects_its_provider_and_the_detail_lists_its_models(cx: &mut TestAppContext) {
    enable_isolated();
    let mut t = Instant::now();
    let vcx = open_at(cx, "providers/codex", &mut t);
    assert!(!drawn(vcx, "model-star-claude-opus-5-5:false"), "control: Codex selected, no Claude models");
    click(vcx, "provider-claude", &mut t);
    for m in ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"] {
        assert!(drawn(vcx, &format!("model-star-{m}:false")), "{m} is listed in the selected provider's detail");
    }
    let (row, model) = (vcx.debug_bounds("provider-claude").unwrap(), vcx.debug_bounds("model-row-claude-claude-opus-5-5").unwrap());
    assert!(model.left() >= row.right(), "the models sit in the detail, right of the list");
    assert!(drawn(vcx, "provider-codex"), "the other providers stay in the list");
}

/// Max, Nov 22 ("logo spam"): the provider's logo once, on its row. Review 12 (contract change): an account row
/// carries no mark of its own (no person, no key); the default wears the crown after its name. A model row is its name and its star (owner Nov 25: no switch, the
/// Shown dropdown is the one place a model is hidden), with move on hover and in its right-click menu, and no "Models 3" row over the list.
#[gpui::test]
fn accounts_carry_their_own_mark_and_model_rows_are_a_name_and_a_star(cx: &mut TestAppContext) {
    enable_isolated();
    let mut t = Instant::now();
    let vcx = open_at(cx, "providers/claude", &mut t);
    assert!(!drawn(vcx, "acct-mark-acc_claude_work:person") && !drawn(vcx, "acct-mark-acc_claude_key:key"), "no person or key mark");
    assert!(drawn(vcx, "acct-crown-acc_claude_work") && !drawn(vcx, "acct-crown-acc_claude_key"), "the default wears the crown, the other does not");
    assert!(!drawn(vcx, "models-claude-head"), "no Models row over the list");
    // Owner Nov 25: the row switch is gone (the Shown dropdown hides a model); the star ends the row.
    assert!(!drawn(vcx, "model-hide-claude-opus-5-5:false") && !drawn(vcx, "model-hide-claude-opus-5-5:true"), "no switch on a model row");
    let row = vcx.debug_bounds("model-row-claude-claude-sonnet-5-5").expect("the model row");
    let star = vcx.debug_bounds("model-star-claude-sonnet-5-5:false").expect("the row's star");
    assert!(star.left() >= row.center().x && star.right() <= row.right(), "the star ends the row");
    vcx.simulate_mouse_down(row.center(), gpui::MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(row.center(), gpui::MouseButton::Right, Modifiers::none());
    settle(vcx, &mut t);
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some("model-menu"), "a right-click opens the row's menu");
}

#[gpui::test]
fn add_providers_grid_shows_more_and_custom_walks_identity_then_config(cx: &mut TestAppContext) {
    enable_isolated();
    let mut t = Instant::now();
    let vcx = open_at(cx, "providers", &mut t);
    click(vcx, "provider-add", &mut t);
    assert!(drawn(vcx, "provider-add-dialog") && drawn(vcx, "provider-add-stepper:1of3"), "the dialog opens on Provider, on the same screen");
    for k in ["claude", "codex", "antigravity", "cursor"] {
        assert!(drawn(vcx, &format!("add-cli-{k}")), "{k} is a featured tile");
    }
    assert!(!drawn(vcx, "add-cli-gemini"), "Gemini CLI is no tile (review 12: Antigravity is Google's entry)");
    assert!(!drawn(vcx, "add-custom"), "Custom waits behind Show more");
    let more = (0..20).map(|n| format!("add-more:{n}")).find(|s| drawn(vcx, s)).expect("Show more names how many it hides");
    click(vcx, &more, &mut t);
    assert!(drawn(vcx, "add-custom") && drawn(vcx, "add-less"), "Show more lists the rest, Custom last");
    click(vcx, "add-custom", &mut t);
    assert!(drawn(vcx, "add-custom:on") && drawn(vcx, "add-continue:Continue"), "Custom picked");
    click(vcx, "add-continue", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:2of3") && drawn(vcx, "add-label-field"), "Custom's Name step asks its label");
    click(vcx, "add-next", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:3of3"), "Config");
    assert!(drawn(vcx, "add-url-field") && drawn(vcx, "add-key-field"), "the base URL and the key, together on one step");
    // Coordinator on the after shots (Max's rule, walk r6: "minimal friction"): "cut 'An OpenAI-compatible endpoint.'
    // and 'Optional for a local server. Kept in the keychain.' The placeholders already say it."
    assert!(!drawn(vcx, "add-url-desc") && !drawn(vcx, "add-key-desc"), "no grey line under either field");
    // The last step's primary says what it does: a custom endpoint is added (a CLI's says Connect).
    assert!(drawn(vcx, "add-go:Add"), "the last step adds the endpoint");
    click(vcx, "add-back", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:2of3"), "Back goes one step back");
    click(vcx, "add-back", &mut t);
    assert!(drawn(vcx, "add-custom:on"), "and to Provider, the pick kept");
    click(vcx, "add-preset-OpenRouter", &mut t);
    click(vcx, "add-continue", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:3of3"), "a preset continues straight to Config, its name and URL filled");
    assert!(drawn(vcx, "provider-add-oauth"), "and offers its browser sign-in there");
    motion::set_virtual_now(None);
}


/// Provider doctor, person-picked: pick one provider, see its exact install command when missing, Retry after the
/// install, then sign-in state, default model, one real test run and Save. Nothing unadded is listed or probed.
#[cfg(unix)]
#[gpui::test]
fn pick_missing_retry_found_setup_saved(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = nova_data::testing::TestDir::new(format!("{}-picked-{}", module_path!(), std::process::id()));
    let program = dir.path().join("fake-claude");
    let detected = vec![nova_data::sequence_core::detect::DetectedCli {
        kind: "claude".into(),
        name: "Claude Code".into(),
        path: program.clone(),
    }];
    let booted = nova_data::testing::boot_with_clis("providers-picked", detected);
    let home = booted.paths.home.clone();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());

    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, &mut t);
    assert!(!drawn(vcx, "provider-claude"), "the unadded Claude config is no provider row");
    click(vcx, "provider-add", &mut t);
    click(vcx, "add-cli-claude", &mut t);
    wait_drawn(vcx, "add-copy-install", &mut t);
    assert!(vcx.debug_bounds("add-retry-check:Retry").is_some(), "Retry reruns the missing provider's check");
    assert!(vcx.debug_bounds("add-continue:Continue with Claude").is_none(), "a missing CLI cannot continue");

    // The person ran the copied install command: the binary appears, and Retry checks only this provider again.
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    std::fs::copy(fixture, &program).expect("install the fake Claude");
    let cfg = home.join(".claude");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join(".signed-in"), "").unwrap();
    click(vcx, "add-retry-check:Retry", &mut t);
    wait_drawn(vcx, "add-continue:Continue with Claude", &mut t);
    // Contract change (Max, Nov 27 2026 walk): Continue is the one-click setup, so no Name step sits between.
    click(vcx, "add-continue:Continue with Claude", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:3of3"), "Continue lands on Connect");
    wait_drawn(vcx, "add-run-test:Run test", &mut t);
    assert!(drawn(vcx, "add-signin-state"), "the setup shows the picked provider's sign-in state");
    assert!(drawn(vcx, "add-setup-model:default"), "the default model is the probe's first model");
    click(vcx, "add-run-test:Run test", &mut t);
    wait_drawn(vcx, "add-test-passed", &mut t);
    click(vcx, "add-go:Save", &mut t);
    wait_drawn(vcx, "provider-claude", &mut t);
    assert!(
        vcx.debug_bounds("provider-claude-signin").is_none(),
        "a saved provider is not read as missing before its next check"
    );

    let list = api.accounts_list().expect("accounts after Save");
    let claude = list.iter().find(|p| p.provider == "claude").expect("Claude was saved");
    assert_eq!(claude.accounts.len(), 1, "one account the person explicitly added");
    assert_eq!(claude.accounts[0].name, "Claude Code", "the label offered by default was saved");
}

/// Max, Nov 25 2026 walk ("Clicking test run, passed, then save. I don't like that. That's too much."): Save is
/// enabled as soon as the provider is signed in and a model is chosen; the test run is optional and never gates it.
#[cfg(unix)]
#[gpui::test]
fn save_does_not_wait_for_the_test_run(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = nova_data::testing::TestDir::new(format!("{}-save-no-test-{}", module_path!(), std::process::id()));
    let program = dir.path().join("fake-claude");
    let detected = vec![nova_data::sequence_core::detect::DetectedCli { kind: "claude".into(), name: "Claude Code".into(), path: program.clone() }];
    let booted = nova_data::testing::boot_with_clis("providers-save-no-test", detected);
    let home = booted.paths.home.clone();
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    std::fs::copy(fixture, &program).expect("install the fake Claude");
    let cfg = home.join(".claude");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join(".signed-in"), "").unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, &mut t);
    click(vcx, "provider-add", &mut t);
    click(vcx, "add-cli-claude", &mut t);
    wait_drawn(vcx, "add-continue:Continue with Claude", &mut t);
    // Contract change (Max, Nov 27 2026 walk): Continue lands on the setup.
    click(vcx, "add-continue:Continue with Claude", &mut t);
    wait_drawn(vcx, "add-run-test:Run test", &mut t);
    assert!(!drawn(vcx, "add-test-passed"), "no test run has been made");
    click(vcx, "add-go:Save", &mut t);
    wait_drawn(vcx, "provider-claude", &mut t);
    let list = api.accounts_list().expect("accounts after Save");
    assert_eq!(list.iter().find(|p| p.provider == "claude").map_or(0, |p| p.accounts.len()), 1, "saved with no test run");
    motion::set_virtual_now(None);
}

/// Contract change (owner, Nov 29 walk: "regular step-like buttons for onboarding instead of a chat"): the first step
/// signs providers in inline, row by row, never through the Add provider pop-up. A Claude signed in on the computer is
/// not reported as signed in here (owner: "it says signed in right away. Hope that's accurate"); Sign in runs Connect,
/// which adds the account through Claude's own login, and only then does its row say so. Next moves on; the run no
/// longer moves by itself, so a second provider can still be signed in on the same step.
#[gpui::test]
fn a_first_run_sign_in_row_adds_its_provider_through_the_same_flow(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes_signed_in("first-run-add");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let offered = cx.update(|cx| nova_scenes::pages::foundations::first_run::providers(cx));
    assert!(offered.iter().all(|p| !p.found), "nothing is set up yet, whatever is installed: {offered:?}");
    let (mate, _) = nova_scenes::pages::foundations::first_run::open(&api, offered).unwrap();

    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(mate.clone().into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, &mut t);
    assert!(drawn(vcx, "first-run-focus"), "active onboarding renders in focus mode without the sidebar");
    assert!(drawn(vcx, "first-step:sign_in"), "the first step is signing in");
    wait_drawn(vcx, "first-sign-in-claude", &mut t);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !drawn(vcx, "first-sign-in-claude-go") {
        settle(vcx, &mut t);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(drawn(vcx, "first-sign-in-claude-state:out"), "a login found on the computer is not an added account");
    click(vcx, "first-sign-in-claude-go", &mut t);
    assert!(!drawn(vcx, "provider-add-dialog"), "no modal pop-up opens over onboarding");
    // Contract change (owner, Nov 28 walk: "Says I'm there. I don't need to sign in again ... it's there, use it"):
    // Connect finds the login and adds it, with no Add this account? question.
    assert!(!drawn(vcx, "connect-yes-claude"), "no question about the login it found");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !drawn(vcx, "first-sign-in-claude-state:signed") {
        settle(vcx, &mut t);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(api.accounts_list().unwrap().iter().any(|p| p.provider == "claude" && !p.accounts.is_empty()), "Sign in added Claude");
    assert!(drawn(vcx, "first-sign-in-claude-state:signed"), "and its row says so");
    assert!(!drawn(vcx, "first-sign-in-claude-go"), "no Sign in again");
    assert!(drawn(vcx, "first-step:sign_in"), "the step stays for another provider");
    click(vcx, "first-next:on", &mut t);
    wait_drawn(vcx, "first-step:you", &mut t);
    motion::set_virtual_now(None);
}

/// Max (Nov 25 2026): "Continue with Antigravity" in Add provider's 3-button footer clipped because equal `flex_1`
/// shares starved the primary button beside Cancel. Growing from each label's width keeps the full label unclipped.
#[gpui::test]
fn continue_with_antigravity_fits_in_the_add_provider_footer(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake_agy = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let detected = vec![nova_data::sequence_core::detect::DetectedCli {
        kind: "antigravity".into(),
        name: "Antigravity".into(),
        path: fake_agy,
    }];
    let booted = nova_data::testing::boot_with_clis("providers-agy-fit", detected);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, &mut t);
    click(vcx, "provider-add", &mut t);
    click(vcx, "add-cli-antigravity", &mut t);
    wait_drawn(vcx, "add-continue:Continue with Antigravity", &mut t);
    let cancel = vcx.debug_bounds("add-cancel").expect("Cancel button");
    let manual = vcx.debug_bounds("add-manual").expect("Configure manually button");
    let cont = vcx.debug_bounds("add-continue:Continue with Antigravity").expect("Continue with Antigravity button");
    let needed = vcx.update(|window, _| nova_kit::typeface::text_width("Continue with Antigravity", nova_kit::typeface::Role::BODY, window) + 28.0);
    assert!(f32::from(cont.size.width) >= needed, "Continue with Antigravity ({:?}) fits its label ({needed} px)", cont.size.width);
    // Contract change (Max, Dec 1: "The pop-ups are consistent... They follow our kind of protocols"): every pop-up's
    // foot is the one decision row, the primary first (his approvals' "Approve, Always allow, Decline"), then the rest.
    assert!(cont.right() <= cancel.left() && cancel.right() <= manual.left(), "footer buttons never overlap, the primary first");
    motion::set_virtual_now(None);
}

/// Max (Nov 25 2026): when no provider is set up yet, Settings > Providers renders a direct single-card provider
/// picker instead of an empty 2-column split card, and clicking any tile opens Add provider on that provider.
#[gpui::test]
fn empty_providers_page_offers_direct_provider_tiles_without_a_split_card(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake_agy = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    let detected = vec![nova_data::sequence_core::detect::DetectedCli {
        kind: "antigravity".into(),
        name: "Antigravity".into(),
        path: fake_agy,
    }];
    let booted = nova_data::testing::boot_with_clis("providers-empty-direct", detected);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, &mut t);
    assert!(drawn(vcx, "providers-empty"), "empty Providers card is shown");
    assert!(!drawn(vcx, "providers-card-list") && !drawn(vcx, "providers-card-detail"), "no empty 2-column split pane");
    assert!(drawn(vcx, "empty-add-cli-claude") && drawn(vcx, "empty-add-cli-antigravity"), "direct provider tiles appear on the page");
    click(vcx, "empty-add-cli-antigravity", &mut t);
    assert!(drawn(vcx, "provider-add-dialog") && drawn(vcx, "add-cli-antigravity:on"), "clicking a tile opens Add provider with it picked");
    wait_drawn(vcx, "add-continue:Continue with Antigravity", &mut t);
    motion::set_virtual_now(None);
}

#[cfg(unix)]
fn add_dialog_with_fake_claude<'a>(cx: &'a mut TestAppContext, name: &str, signed_in: bool, t: &mut Instant) -> (std::sync::Arc<nova_data::Api>, nova_data::testing::TestDir, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let dir = nova_data::testing::TestDir::new(format!("{}-{name}-{}", module_path!(), std::process::id()));
    let program = dir.path().join("fake-claude");
    let detected = vec![nova_data::sequence_core::detect::DetectedCli { kind: "claude".into(), name: "Claude Code".into(), path: program.clone() }];
    let booted = nova_data::testing::boot_with_clis(name, detected);
    let home = booted.paths.home.clone();
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" });
    std::fs::copy(fixture, &program).expect("install the fake Claude");
    if signed_in {
        let cfg = home.join(".claude");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join(".signed-in"), "").unwrap();
        std::fs::write(cfg.join(".fake-status.json"), r#"{"email": "max@example.com", "subscriptionType": "max"}"#).unwrap();
    }
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    motion::set_virtual_now(Some(*t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    settle(vcx, t);
    click(vcx, "provider-add", t);
    click(vcx, "add-cli-claude", t);
    wait_drawn(vcx, "add-continue:Continue with Claude", t);
    (api, dir, vcx)
}

/// Max (Nov 27 2026 walk): "click more options, and it just kept going. Same as if I clicked continue with claude."
/// Continue is the one-click setup and lands on Connect; More options alone walks Name and the manual form.
#[cfg(unix)]
#[gpui::test]
fn continue_skips_name_and_more_options_walks_it(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    let (_api, _dir, vcx) = add_dialog_with_fake_claude(cx, "providers-continue", true, &mut t);
    click(vcx, "add-continue:Continue with Claude", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:3of3") && drawn(vcx, "add-signin-state"), "Continue lands on the one-click setup");
    click(vcx, "add-back", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:1of3") && drawn(vcx, "add-cli-claude:on"), "Back returns to the pick");
    click(vcx, "add-manual", &mut t);
    assert!(drawn(vcx, "provider-add-stepper:2of3"), "More options asks the name");
    click(vcx, "add-next", &mut t);
    assert!(drawn(vcx, "add-signin-cli:on") && !drawn(vcx, "add-signin-state"), "then the manual sign-in method");
    motion::set_virtual_now(None);
}

/// Max (Nov 27 2026 walk): "Connect and it didn't work ... First time you just kind of exited right away." Connect keeps
/// the dialog open and shows the sign-in there, because a provider with no account has no detail pane to show it on.
#[cfg(unix)]
#[gpui::test]
fn a_first_connect_shows_its_sign_in_inside_the_dialog_until_done(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    let (api, _dir, vcx) = add_dialog_with_fake_claude(cx, "providers-first-connect", false, &mut t);
    click(vcx, "add-manual", &mut t);
    click(vcx, "add-next", &mut t);
    click(vcx, "add-go:Connect", &mut t);
    assert!(drawn(vcx, "provider-add-dialog"), "the dialog stays for the sign-in");
    assert!(drawn(vcx, "connect-line-claude"), "and says what the sign-in is doing");
    wait_drawn(vcx, "add-go:Done", &mut t);
    assert!(drawn(vcx, "provider-add-dialog") && drawn(vcx, "connect-line-claude"), "the result is read there too");
    assert_eq!(api.accounts_list().unwrap().iter().find(|p| p.provider == "claude").map_or(0, |p| p.accounts.len()), 1);
    click(vcx, "add-go:Done", &mut t);
    assert!(!drawn(vcx, "provider-add-dialog"), "Done closes the dialog");
    wait_drawn(vcx, "provider-claude", &mut t);
    motion::set_virtual_now(None);
}

/// Owner, Nov 28 walk: "Says I'm there. I don't need to sign in again. It's GPT free, it's there, use it." Contract
/// change (was: a found login asked "Add this account?" with Add and Sign in as someone else): Add provider on a CLI
/// already signed in on this computer adds that login and finishes, with no question and no Done to press.
#[cfg(unix)]
#[gpui::test]
fn a_found_login_is_added_and_add_provider_finishes(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    let (api, _dir, vcx) = add_dialog_with_fake_claude(cx, "providers-already", true, &mut t);
    click(vcx, "add-manual", &mut t);
    click(vcx, "add-next", &mut t);
    click(vcx, "add-go:Connect", &mut t);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && drawn(vcx, "provider-add-dialog") {
        settle(vcx, &mut t);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!drawn(vcx, "connect-yes-claude"), "no Add this account? question");
    assert!(!drawn(vcx, "provider-add-dialog"), "the dialog finished by itself");
    assert_eq!(api.accounts_list().unwrap().iter().find(|p| p.provider == "claude").map_or(0, |p| p.accounts.len()), 1, "the login on this computer was added");
    motion::set_virtual_now(None);
}

/// Max (Nov 27 2026 walk): "Doesn't show me the email I signed in on." A saved account's row says the plan and email.
#[cfg(unix)]
#[gpui::test]
fn a_saved_account_row_shows_the_signed_in_email(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    let (api, _dir, vcx) = add_dialog_with_fake_claude(cx, "providers-saved-email", true, &mut t);
    click(vcx, "add-continue:Continue with Claude", &mut t);
    wait_drawn(vcx, "add-run-test:Run test", &mut t);
    click(vcx, "add-go:Save", &mut t);
    wait_drawn(vcx, "provider-claude", &mut t);
    let id = api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts).next().expect("the saved account").id;
    wait_drawn(vcx, &format!("acct-email-{id}"), &mut t);
    motion::set_virtual_now(None);
}
