//! Settings > Agents > Add agent, the ACP registry table (Nov 20), driven through GPUI's test app on a posed list: no
//! network, no data. Add itself downloads, so it is driven through `settle`, the step its background task ends in.

use gpui::TestAppContext;
use nova_scenes::pages::settings::registry_card::{self, pose_registry, Registry, RegistryPose};

fn open(cx: &mut TestAppContext, pose: RegistryPose) -> gpui::VisualTestContext {
    cx.update(nova_kit::theme::init);
    pose_registry(pose);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/new".into()), nova_shell::Chrome::Win));
    let vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1600.)));
    vcx.run_until_parked();
    vcx
}

fn two() -> RegistryPose {
    RegistryPose { list: Ok(vec![("devin", "Devin", "2026.11.18", "Cognition's coding agent"), ("opencode", "OpenCode", "1.0.85", "The open source coding agent")]), adding: None, said: None }
}

#[gpui::test]
fn each_registry_agent_has_its_own_add(cx: &mut TestAppContext) {
    let mut vcx = open(cx, two());
    for id in ["devin", "opencode"] {
        assert!(vcx.debug_bounds(Box::leak(format!("registry-{id}").into_boxed_str())).is_some(), "{id} is listed");
        assert!(vcx.debug_bounds(Box::leak(format!("registry-{id}-add").into_boxed_str())).is_some(), "{id} has Add");
    }
}

#[gpui::test]
fn while_one_adds_its_row_says_so_and_a_second_add_waits(cx: &mut TestAppContext) {
    let mut vcx = open(cx, RegistryPose { adding: Some("devin"), ..two() });
    assert!(vcx.debug_bounds("registry-devin-add").is_none(), "the row being added has no Add");
    assert!(vcx.debug_bounds("registry-opencode-add").is_some(), "the other row keeps its (disabled) Add");
    // A second Add while one runs changes nothing: it would race the first into the same agents folder.
    vcx.update(|_, cx| registry_card::add("opencode".into(), "OpenCode".into(), cx));
    vcx.update(|_, cx| assert_eq!(cx.global::<Registry>().adding.as_deref(), Some("devin")));
}

#[gpui::test]
fn a_failed_add_keeps_its_words_on_its_row_and_a_done_one_says_how_it_was_checked(cx: &mut TestAppContext) {
    let mut vcx = open(cx, RegistryPose { adding: Some("opencode"), ..two() });
    let fail = "The download does not match the checksum the registry lists.";
    vcx.update(|_, cx| registry_card::settle("opencode".into(), Err(fail.into()), cx));
    vcx.run_until_parked();
    vcx.update(|_, cx| {
        let s = cx.global::<Registry>();
        assert_eq!(s.adding, None, "Add is free again");
        assert_eq!(s.said, Some(("opencode".into(), false, fail.into())));
    });
    assert!(vcx.debug_bounds("registry-opencode-add").is_some(), "a failed agent can be tried again");
    vcx.update(|_, cx| registry_card::settle("devin".into(), Ok(registry_card::added_words("Devin", "unchecked")), cx));
    vcx.update(|_, cx| {
        let (_, ok, words) = cx.global::<Registry>().said.clone().unwrap();
        assert!(ok && words.contains("no checksum"), "{words}");
    });
    assert!(registry_card::added_words("Devin", "checked").contains("matched"));
    assert!(registry_card::added_words("goose", "run").contains("Runs on"));
}

#[gpui::test]
fn a_registry_that_cannot_be_read_says_why_in_place_of_the_list(cx: &mut TestAppContext) {
    let mut vcx = open(cx, RegistryPose { list: Err("Could not get the list of coding apps: timed out."), adding: None, said: None });
    assert!(vcx.debug_bounds("registry-failed").is_some(), "the failure is drawn");
    assert!(vcx.debug_bounds("registry-devin").is_none());
}

/// Walk r6, one thing one name: the Coding apps tab adds with "Add coding app", so the page it opens names what it
/// adds the same way (it said "Local agent", "More agents" and "My agent"). Control: the page's two sections are read.
#[gpui::test]
fn the_add_page_names_coding_apps_as_its_tab_does(cx: &mut TestAppContext) {
    let mut vcx = open(cx, two());
    vcx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx)
    });
    vcx.run_until_parked();
    let heads: Vec<String> = vcx.debug_selectors().into_iter().map(|(s, _)| s).filter_map(|s| s.strip_prefix("table-").and_then(|t| t.strip_suffix("-top")).map(str::to_string)).collect();
    assert_eq!(heads.len(), 2, "control: the page's two sections: {heads:?}");
    assert!(heads.contains(&"Custom coding app".to_string()) && heads.contains(&"More coding apps".to_string()), "{heads:?}");
    assert!(heads.iter().all(|h| !h.to_lowercase().contains("agent")), "no section calls a coding app an agent: {heads:?}");
    let hint = vcx.update(|_, cx| nova_scenes::pages::settings::agent_page::local_form(cx).read(cx).name.read(cx).placeholder().to_string());
    assert_eq!(hint, "My coding app");
}
