//! #1034 slice 3a, Max Nov 22: under an opened provider on Settings > Providers its models are listed right under it,
//! with their count on a "Models" row that folds them; a search pill narrows them, and each one's star and hide survive a restart (the
//! local UI settings file, `models.starred` and `models.hidden`). Owner Nov 25: the "Shown in the model menu" dropdown is
//! the one place a model is hidden, and its value reads as the shown models' names. Scene data only (no back end), as
//! the page lists sample models only there. Its own test binary: it points the UI settings at a test folder for the
//! whole process.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::testing::TestDir;
use nova_kit::typeface::{text_width, Role};
use nova_scenes::pages::foundations::settings;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The keys providers.rs saves under (its module is crate-private).
const STARRED_KEY: &str = "models.starred";
const HIDDEN_KEY: &str = "models.hidden";
const NAMES: [&str; 3] = ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"];


/// Points the UI settings at this process's own throwaway folder before enabling them: the tests here flip switches
/// and hide models, which must never land in the person's ~/.sequence (they did, Nov 22).
fn enable_isolated() {
    static DIR: std::sync::OnceLock<nova_data::testing::TestDir> = std::sync::OnceLock::new();
    let d = DIR.get_or_init(|| nova_data::testing::TestDir::new(format!("{}-{}", module_path!(), std::process::id())));
    std::env::set_var("SEQUENCE_DATA", d.path());
    settings::enable_for_this_test();
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    open_at(cx, "providers/claude")
}

fn open_at<'a>(cx: &'a mut TestAppContext, route: &str) -> &'a mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let route = route.to_string();
    let (_nova, vcx) =
        cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(route.into()), Chrome::Mac));
    frames(vcx);
    vcx
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

fn drawn(cx: &mut VisualTestContext, sel: &str) -> bool {
    cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
        .is_some()
}

fn click(cx: &mut VisualTestContext, sel: &str) {
    let b = cx
        .debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
        .unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    frames(cx);
}

/// Flips the claude models at `rows` (the provider's order) in the Shown dropdown, then closes it.
fn flip_shown(cx: &mut VisualTestContext, rows: &[usize]) {
    click(cx, "choice-models-claude-shown-value");
    for i in rows {
        click(cx, &format!("choice-menu-models-claude-shown-opt{i}"));
    }
    cx.simulate_keystrokes("escape");
    frames(cx);
}

/// What the Shown select may read for these shown names out of `total`: the first k names in full and "+N" for the
/// rest, longest first, then a count.
fn candidates(names: &[&str], total: usize) -> Vec<String> {
    let n = names.len();
    let mut out: Vec<String> = (1..=n).rev().map(|k| names[..k].join(", ") + &if k < n { format!(" +{}", n - k) } else { String::new() }).collect();
    out.extend((0..=total).map(|s| format!("{s} of {total}")));
    out
}

/// The Shown select's drawn value, whichever of the candidates it is.
fn shown_value(cx: &mut VisualTestContext, names: &[&str], total: usize) -> String {
    let all = candidates(names, total);
    all.iter().find(|v| drawn(cx, &format!("models-claude-shown:{v}"))).cloned().unwrap_or_else(|| panic!("the Shown select reads one of {all:?}"))
}

/// What the value should be, measured: the longest names-and-"+N" text whose shaped width fits the select's value
/// box, else the count.
fn measured(cx: &mut VisualTestContext, names: &[&str], total: usize) -> String {
    let room = f32::from(cx.debug_bounds("choice-models-claude-shown-value").expect("the select's value box is drawn").size.width);
    let fits = candidates(names, total).into_iter().take(names.len()).find(|v| cx.update(|window, _| text_width(v, Role::SECONDARY, window)) <= room);
    fits.unwrap_or_else(|| format!("{} of {total}", names.len()))
}

#[gpui::test]
fn models_are_listed_under_an_opened_provider_then_search_star_and_hide_across_a_restart(
    cx: &mut TestAppContext,
    restarted: &mut TestAppContext,
) {
    let dir = TestDir::new(format!("1034c-models-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();

    let vcx = open(cx);
    // Max, Nov 22: no "Models 3" row over them; the models are simply listed under the opened provider.
    assert!(
        !drawn(vcx, "models-claude-head") && !drawn(vcx, "models-claude-count:3"),
        "no Models row with a count"
    );
    assert!(
        drawn(vcx, "models-claude-search"),
        "listed by default: the search pill is first"
    );
    for m in ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"] {
        assert!(
            drawn(vcx, &format!("model-star-{m}:false")),
            "{m} is listed"
        );
    }

    click(vcx, "models-claude-search");
    vcx.simulate_input("son");
    frames(vcx);
    assert!(
        drawn(vcx, "model-star-claude-sonnet-5-5:false"),
        "the search keeps Sonnet 5.5"
    );
    assert!(
        !drawn(vcx, "model-star-claude-opus-5-5:false"),
        "the search drops Opus 5.5"
    );
    vcx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a backspace"
    } else {
        "ctrl-a backspace"
    });
    frames(vcx);
    assert!(
        drawn(vcx, "model-star-claude-opus-5-5:false"),
        "an empty search lists every model again"
    );

    click(vcx, "model-star-claude-opus-5-5:false");
    // Owner Nov 25: the row switch is gone; the Shown dropdown is the one place a model is hidden.
    flip_shown(vcx, &[2]);
    assert!(
        drawn(vcx, "model-star-claude-opus-5-5:true"),
        "Opus 5.5 is starred"
    );
    assert!(
        drawn(vcx, "model-star-claude-haiku-5-5:false") && !shown_value(vcx, &NAMES[..2], 3).contains("Haiku"),
        "Haiku 5.5 is hidden from the dropdown's value, and still listed"
    );
    assert_eq!(
        settings::get_in(dir.path(), STARRED_KEY).as_deref(),
        Some("claude-opus-5-5"),
        "the star is in the file"
    );
    assert_eq!(
        settings::get_in(dir.path(), HIDDEN_KEY).as_deref(),
        Some("claude-haiku-5-5"),
        "the hide is in the file"
    );

    // A second app on the same settings: the star and the hide are read back.
    let again = open(restarted);
    assert!(
        drawn(again, "model-star-claude-opus-5-5:true"),
        "the restarted app shows Opus 5.5 starred"
    );
    // Owner Nov 25: read back through the Shown dropdown's value (the row switch is gone).
    let v = shown_value(again, &NAMES[..2], 3);
    assert!(!v.contains("Haiku"), "the restarted app shows Haiku 5.5 hidden: {v}");
}

#[gpui::test]
fn a_search_that_matches_nothing_says_so_in_a_model_row(cx: &mut TestAppContext) {
    enable_isolated();
    let vcx = open(cx);
    // Contract change (owner, walk Nov 29 17:13: "more room per row"): a row is 52, was 44; the empty search's row
    // keeps a model row's height, measured.
    let model = vcx
        .debug_bounds("model-row-claude-claude-opus-5-5")
        .expect("a model row before the search");
    click(vcx, "models-claude-search");
    vcx.simulate_input("zzz");
    frames(vcx);
    assert!(
        !drawn(vcx, "model-star-claude-opus-5-5:false"),
        "nothing matches"
    );
    let none = vcx
        .debug_bounds("models-claude-none")
        .expect("an empty search says No models match, not a blank gap");
    assert_eq!(
        f32::from(none.size.height),
        f32::from(model.size.height),
        "the same height as a model row"
    );
}

#[gpui::test]
fn the_models_route_opens_the_provider_with_its_models_listed(cx: &mut TestAppContext) {
    enable_isolated();
    let vcx = open_at(cx, "providers/claude/models");
    assert!(
        // Owner Nov 25: a row ends in its star now (the row switch is gone).
        drawn(vcx, "models-claude-search") && drawn(vcx, "model-star-claude-opus-5-5:false"),
        "the route opens Anthropic with its models listed"
    );
    assert!(!drawn(vcx, "models-claude-head"), "no fold row to collapse them");
}

/// Owner Nov 25: the Shown dropdown reads as the shown models' names, as many in full as fit the select (measured,
/// one line, never cut mid-word), then "+N" for the rest; the count only when not even the first name fits.
#[gpui::test]
fn the_shown_select_reads_the_names_that_fit_then_plus_the_rest(cx: &mut TestAppContext) {
    let dir = TestDir::new(format!("1125-shown-value-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();
    const LONG: &str = "Opus Research Preview With The Very Long Context Window";
    settings::set("models.custom", &format!("claude\topus-long\t{LONG}\t"));
    let vcx = open(cx);
    let all = [NAMES[0], NAMES[1], NAMES[2], LONG];
    let v = shown_value(vcx, &all, 4);
    assert!(!v.ends_with(" of 4"), "the Select reads the shown models' names, not a count: {v}");
    assert!(v.contains(" +"), "a name that does not fit is counted after the ones that do: {v}");
    assert_eq!(v, measured(vcx, &all, 4), "as many names in full as fit, measured");

    // Hide the three that fit: the long one alone does not fit, so the count.
    flip_shown(vcx, &[0, 1, 2]);
    assert_eq!(settings::get_in(dir.path(), HIDDEN_KEY).as_deref(), Some("claude-haiku-5-5\nclaude-opus-5-5\nclaude-sonnet-5-5"), "three hidden");
    assert_eq!(measured(vcx, &[LONG], 4), "1 of 4", "control: the long name alone does not fit");
    assert!(drawn(vcx, "models-claude-shown:1 of 4"), "not even one name fits: the count");
}

/// Owner Nov 25 ("star a favourite in the list or the dropdown"): a row of the Shown dropdown stars its model, the same
/// star as the list's.
#[gpui::test]
fn a_star_in_the_shown_dropdown_is_the_lists_star(cx: &mut TestAppContext) {
    let dir = TestDir::new(format!("1125-shown-star-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();
    let vcx = open(cx);
    click(vcx, "choice-models-claude-shown-value");
    click(vcx, "choice-menu-models-claude-shown-star1:false");
    assert!(drawn(vcx, "choice-menu-models-claude-shown-star1:true"), "the dropdown's row is starred in place");
    assert!(drawn(vcx, "choice-menu-models-claude-shown-opt1"), "and the dropdown stays open");
    assert_eq!(settings::get_in(dir.path(), STARRED_KEY).as_deref(), Some("claude-sonnet-5-5"), "the star is in the file");
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert!(drawn(vcx, "model-star-claude-sonnet-5-5:true"), "the list's row shows the same star");
    assert!(!shown_value(vcx, &NAMES, 3).contains(" of "), "control: a star hides nothing");
}
