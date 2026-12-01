//! Settings > Agents, the per-agent verbs (T69 to T72), driven through GPUI's test app against a throwaway back end on
//! the repo's fake agent CLIs: never a real CLI, never the person's folders.

use gpui::TestAppContext;
use nova_scenes::pages::settings::agent_page;
use nova_scenes::pages::settings::clis;

/// Runs the app until `done`: the CLI answers from its own process, so the result arrives after the app has parked.
fn settle(cx: &mut TestAppContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|cx| done(cx)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

/// The Agents tab on the fake claude and codex, their check finished.
fn open(cx: &mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, gpui::VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let e = cx.update(|cx| {
        let e = clis::clis(cx);
        for kind in ["claude", "codex"] {
            clis::refresh_one(kind, cx);
        }
        e
    }).expect("the CLI view");
    settle(cx, |cx| e.read(cx).checked && e.read(cx).checking_one.is_empty());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    // The page is taller than 1080 since the Local agent card (#1238); a window tall enough for all of it, as a person
    // scrolls to its lower cards (#733).
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1600.)));
    vcx.run_until_parked();
    (api, vcx)
}

/// Clicks `selector` where a person could: its centre must be inside the window. A click past the window's edge
/// lands on nothing (#733: the Handoff pill fell below the window when a sixth provider row came, and the click
/// went nowhere without a word).
fn click(vcx: &mut gpui::VisualTestContext, selector: &'static str) {
    let b = vcx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    let view = vcx.update(|window, _| window.viewport_size());
    let c = b.center();
    assert!(c.x >= gpui::px(0.) && c.y >= gpui::px(0.) && c.x < view.width && c.y < view.height, "{selector} is inside the window: its centre {c:?}, the window {view:?}");
    vcx.simulate_click(b.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
}

fn open_with_thread(cx: &mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, gpui::VisualTestContext, i64) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let folder = std::env::temp_dir().join(format!("{tag}-project-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let id = api.create_thread("Signup form".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let e = cx.update(|cx| {
        let e = clis::clis(cx);
        for kind in ["claude", "codex"] {
            clis::refresh_one(kind, cx);
        }
        e
    }).expect("the CLI view");
    settle(cx, |cx| e.read(cx).checked && e.read(cx).checking_one.is_empty());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents".into()), nova_shell::Chrome::Win));
    let vcx = vcx.clone();
    // The Hand-offs card is the page's last; a window tall enough for the whole page, as a person scrolls to it (#733).
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1600.)));
    vcx.run_until_parked();
    (api, vcx, id)
}

/// T70: the Handoff pill posts its row in the latest thread, and the next turn runs on the agent it named, not the one
/// the chat asked for.
#[gpui::test]
fn handoff_posts_the_row_and_the_next_turn_runs_on_the_other_agent(cx: &mut TestAppContext) {
    let (api, mut vcx, id) = open_with_thread(cx, "agent-handoff");
    click(&mut vcx, "handoff-go");
    let msgs = api.store.lock().unwrap().messages(id, 0, 50).unwrap();
    assert!(msgs.iter().any(|m| m.kind == "handoff" && m.body == "Handed off to Codex"), "{msgs:?}");
    // The chat still asks for claude; the turn runs on codex.
    let ran = nova_data::seq_shell::rt::block_on(api.run_agent(
        id,
        "Draft the signup copy".into(),
        "claude".into(),
        nova_data::sequence_core::approval::Mode::Ask,
        None,
        None,
        None,
        None,
        None,
        None,
        std::sync::Arc::new(|_| true),
    ));
    assert!(ran.is_ok(), "{ran:?}");
    settle(cx, |_| api.store.lock().unwrap().last_turn_identity(id).is_some());
    let who = api.store.lock().unwrap().last_turn_identity(id).map(|(agent, _)| agent);
    assert_eq!(who.as_deref(), Some("codex"));
}

/// T69: Custom command is a pill field with a Run pill; Run runs the words on the agent's CLI and the output shows in
/// a card under the field, foldable.
#[gpui::test]
fn run_shows_the_fake_clis_output_in_a_card_under_the_field(cx: &mut TestAppContext) {
    let (_api, mut vcx) = open(cx, "agent-custom");
    assert!(vcx.debug_bounds("custom-field").is_some() && vcx.debug_bounds("custom-run").is_some(), "the pill field and Run are drawn");
    assert!(vcx.debug_bounds("custom-card").is_none(), "no output before a run");
    let field = vcx.update(|_, cx| agent_page::page(cx).read(cx).field.clone());
    field.update(&mut vcx, |f, cx| f.set_text("--version", cx));
    click(&mut vcx, "custom-run");
    settle(cx, |cx| agent_page::page(cx).read(cx).output.is_some());
    vcx.run_until_parked();
    let out = vcx.update(|_, cx| agent_page::page(cx).read(cx).output.clone()).unwrap();
    assert_eq!((out.0, out.1.trim_end()), (true, "2.1.296 (Claude Code)"), "the fake claude's own words");
    let card = vcx.debug_bounds("custom-card").expect("the output card is drawn");
    let field = vcx.debug_bounds("custom-field").unwrap();
    assert!(card.origin.y > field.origin.y, "under the field");
    assert!(vcx.debug_bounds("custom-output").is_some(), "the text is in the card");
    // Folded, the body goes and the first line stays in the header.
    click(&mut vcx, "custom-fold");
    assert!(vcx.debug_bounds("custom-output").is_none() && vcx.debug_bounds("custom-card").is_some(), "folded");
}

/// The Agents tab with a third agent installed (the fake claude's program under another name), so a chain can hold two.
/// Contract change (review 12, Nov 24): the third is OpenCode; Gemini CLI is listed nowhere, so it cannot join a loop.
fn open_three(cx: &mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, gpui::VisualTestContext) {
    cx.executor().allow_parking();
    let mut found = nova_data::testing::fake_clis();
    // OpenCode is checked over ACP: the fake claude never answers it, and each check sat out the probe's timeout (25 s a test).
    let acp = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-acp").with_extension(if cfg!(windows) { "cmd" } else { "" });
    found.push(nova_data::sequence_core::detect::DetectedCli { kind: "opencode".into(), name: "OpenCode".into(), path: acp });
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_with_clis(tag, found), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let e = cx.update(|cx| {
        let e = clis::clis(cx);
        for kind in ["claude", "codex", "opencode"] {
            clis::refresh_one(kind, cx);
        }
        e
    }).expect("the CLI view");
    settle(cx, |cx| e.read(cx).checked && e.read(cx).checking_one.is_empty());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    // Tall enough that the Failover card, the page's fourth, is inside the window with its switch row and its chains.
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1400.)));
    vcx.run_until_parked();
    (api, vcx)
}

/// Opens the menu of the picker `selector` and picks its option `n`.
fn pick(vcx: &mut gpui::VisualTestContext, selector: &'static str, n: usize) {
    click(vcx, selector);
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let id = vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
    let opt: &'static str = Box::leak(format!("{id}-opt{n}").into_boxed_str());
    click(vcx, opt);
}

/// Review 8 (Nov 20 2026, "one cycle ... a loop, and you just add the things"): contract change from a chain per agent.
/// Failover is one loop. Each agent in it falls over to the agents after it, round the loop, and the chains are saved
/// together (`agent_failover_set` for every agent); an agent outside the loop has none. One agent alone is held on screen
/// until a second closes the loop, and nothing is saved for it.
#[gpui::test]
fn failover_is_one_loop_that_adds_removes_and_reorders_and_saves_each_change(cx: &mut TestAppContext) {
    let (api, mut vcx) = open_three(cx, "agent-failover");
    let chains = |api: &std::sync::Arc<nova_data::Api>| ["claude", "codex", "opencode"].map(|k| api.agent_failover_get(k.into()).unwrap());
    let none: [Vec<String>; 3] = Default::default();
    // A turn fails over only while the app's switch is on, so the loop draws only then.
    let follows = |api: &std::sync::Arc<nova_data::Api>| api.store.lock().unwrap().failover_enabled("/work/any-project").unwrap();
    assert!(vcx.debug_bounds("failover-on").is_some(), "the switch row is drawn");
    assert!(vcx.debug_bounds("failover-add").is_none() && vcx.debug_bounds("failover-loop").is_none(), "off: no loop");
    // Review 10 ("just one loop ... remove all this extra little banter"): the switch row is its title alone.
    assert!(vcx.debug_bounds("failover-on-detail").is_none(), "no line under the switch's title");
    assert!(!api.failover_default_get().unwrap() && !follows(&api), "off until turned on");
    click(&mut vcx, "failover-on");
    assert!(api.failover_default_get().unwrap() && follows(&api), "the switch is kept, and a turn in any project now fails over");
    assert!(vcx.debug_bounds("failover-loop").is_some() && vcx.debug_bounds("failover-add").is_some(), "on: an empty loop and Add");
    assert!(vcx.debug_bounds("failover-order").is_none() && vcx.debug_bounds("failover-on-detail").is_none(), "and no line over it or under the switch");
    assert!(vcx.debug_bounds("failover-node-claude").is_none());
    pick(&mut vcx, "failover-add", 0);
    assert!(vcx.debug_bounds("failover-node-claude").is_some(), "the first agent waits for a second");
    assert_eq!(chains(&api), none, "and nothing is saved for one agent alone");
    assert!(vcx.debug_bounds("failover-return-start").is_none(), "no loop to draw yet");
    pick(&mut vcx, "failover-add", 0);
    assert_eq!(chains(&api), [vec!["codex"], vec!["claude"], vec![]].map(|v| v.into_iter().map(String::from).collect::<Vec<_>>()), "two close the loop");
    assert!(vcx.debug_bounds("failover-return-start").is_some() && vcx.debug_bounds("failover-return-end").is_some(), "drawn back to the first");
    pick(&mut vcx, "failover-add", 0);
    let s = |v: [&str; 2]| v.map(String::from).to_vec();
    assert_eq!(chains(&api), [s(["codex", "opencode"]), s(["opencode", "claude"]), s(["claude", "codex"])], "each goes on round the loop");
    assert!(vcx.debug_bounds("failover-add").is_none(), "nobody left to add");
    // Max's walk (Nov 22): a node's x and move-later sit inside it, at its end, not floating over its corner.
    for k in ["claude", "codex", "opencode"] {
        let node = vcx.debug_bounds(format!("failover-node-{k}").leak()).expect("node");
        let x = vcx.debug_bounds(format!("failover-remove-{k}").leak()).expect("its x");
        assert!(node.contains(&x.origin) && node.contains(&x.bottom_right()), "{k}: the x {x:?} is inside its node {node:?}");
        assert!(x.center().x > node.center().x, "{k}: at the node's end");
    }
    click(&mut vcx, "failover-later-claude");
    assert_eq!(chains(&api), [s(["opencode", "codex"]), s(["claude", "opencode"]), s(["codex", "claude"])], "Claude Code moved one later: Codex, Claude Code, OpenCode");
    click(&mut vcx, "failover-remove-claude");
    assert_eq!(chains(&api), [vec![], vec!["opencode".to_string()], vec!["codex".to_string()]], "out of the loop, it falls over to nobody in it");
    assert!(vcx.debug_bounds("failover-add").is_some(), "Add is back");
    click(&mut vcx, "failover-remove-opencode");
    assert_eq!(chains(&api), none, "one left: the loop is open, nothing saved");
    assert!(vcx.debug_bounds("failover-node-codex").is_some() && vcx.debug_bounds("failover-return-start").is_none(), "and Codex waits for a second");
    click(&mut vcx, "failover-on");
    assert!(!api.failover_default_get().unwrap() && !follows(&api), "off again");
    assert!(vcx.debug_bounds("failover-add").is_none(), "and the loop goes");
}

/// Review 8: the loop reads left to right, an edge from each node to the next, and its line runs back under them from
/// the last node's middle into the first's, where an arrow points up into it. Add sits after the loop, listing only the
/// agents not in it.
#[gpui::test]
fn the_loop_runs_back_from_the_last_node_into_the_first_and_adds_who_is_left(cx: &mut TestAppContext) {
    let (api, mut vcx) = open_three(cx, "agent-failover-graph");
    api.agent_failover_set("claude".into(), vec!["codex".into()]).unwrap();
    api.agent_failover_set("codex".into(), vec!["claude".into()]).unwrap();
    click(&mut vcx, "failover-on");
    let b = |vcx: &mut gpui::VisualTestContext, s: &str| vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} is drawn"));
    let (claude, edge, codex) = (b(&mut vcx, "failover-node-claude"), b(&mut vcx, "failover-edge-1"), b(&mut vcx, "failover-node-codex"));
    let f = |p: gpui::Pixels| f32::from(p);
    assert!((f(edge.left()) - f(claude.right())).abs() <= 0.5 && (f(codex.left()) - f(edge.right())).abs() <= 0.5, "the edge joins the two: {claude:?} {edge:?} {codex:?}");
    let (start, end) = (b(&mut vcx, "failover-return-start"), b(&mut vcx, "failover-return-end"));
    assert!(f(start.top()) >= f(claude.bottom()) - 0.5 && f(end.top()) >= f(codex.bottom()) - 0.5, "the line runs under the nodes");
    let (cl_mid, cx_mid) = (f(claude.center().x), f(codex.center().x));
    assert!(f(start.left()) < cl_mid + 1.0 && f(end.right()) > cx_mid - 1.0, "from the last node's middle back to the first's: {start:?} {end:?}");
    assert!(vcx.debug_bounds("failover-node-opencode").is_none(), "OpenCode is not in the loop");
    let add = b(&mut vcx, "failover-add");
    assert!(f(add.left()) > f(codex.right()), "Add sits after the loop");
    click(&mut vcx, "failover-add");
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let id = vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("Add opens a menu");
    assert!(vcx.debug_bounds(Box::leak(format!("{id}-opt0").into_boxed_str())).is_some());
    assert!(vcx.debug_bounds(Box::leak(format!("{id}-opt1").into_boxed_str())).is_none(), "one agent is left to add");
    click(&mut vcx, Box::leak(format!("{id}-opt0").into_boxed_str()));
    assert_eq!(api.agent_failover_get("codex".into()).unwrap(), ["opencode", "claude"], "OpenCode joins at the end of the loop");
}

/// The loop's own rules: it is read from the first agent with a chain, kept to the installed agents once each; each
/// agent in it goes on round it to every other one (no cap, Max's walk Nov 22); one alone, or one outside it, has none.
#[test]
fn a_loop_gives_each_agent_the_agents_after_it_round_the_loop() {
    use nova_scenes::pages::settings::agent_page::{chains_for_ring, ring_of};
    let k = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let kinds = k(&["a", "b", "c", "d", "e"]);
    assert_eq!(ring_of(&kinds, &[vec![], k(&["c", "x", "a", "c"]), vec![], vec![], vec![]]), k(&["b", "c", "a"]), "from the first with a chain, installed ones once");
    assert!(ring_of(&kinds, &[vec![], vec![], vec![], vec![], vec![]]).is_empty());
    let got = chains_for_ring(&kinds, &k(&["b", "c", "a", "e", "d"]));
    assert_eq!(got[1], ("b".to_string(), k(&["c", "a", "e", "d"])), "round the loop, all four after it: no cap of three");
    assert_eq!(got[3].1, k(&["b", "c", "a", "e"]), "the last goes on from the first");
    assert_eq!(chains_for_ring(&kinds, &k(&["a"])).iter().map(|c| c.1.len()).sum::<usize>(), 0, "one alone falls over to nobody");
    assert!(chains_for_ring(&kinds, &k(&["a", "b"]))[2].1.is_empty(), "one outside the loop has none");
    // A loop saved and read back is the same loop.
    let ring = k(&["c", "a", "d"]);
    let saved: Vec<Vec<String>> = chains_for_ring(&kinds, &ring).into_iter().map(|c| c.1).collect();
    assert_eq!(ring_of(&kinds, &saved), k(&["a", "d", "c"]), "read from the first agent with a chain, the same cycle");
}

/// T72: the CLI modes list is "Follow the chat" first, then the agent's levels; a pick saves the level's id with
/// `agent_mode_set` and reads back, and the first option clears it. Contract change (Max, Nov 29 21:25: "when you're
/// using that agent, it has to route properly to that agent's actual permission systems"): Claude Code's levels are
/// its CLI's own, so its Plan follows Accept edits.
#[gpui::test]
fn modes_list_the_agents_levels_with_following_the_chat_first_and_save_the_pick(cx: &mut TestAppContext) {
    let (api, mut vcx) = open(cx, "agent-modes");
    settle(cx, |cx| agent_page::page(cx).read(cx).modes.contains_key("claude"));
    vcx.run_until_parked();
    let listed = vcx.update(|_, cx| agent_page::page(cx).read(cx).modes.get("claude").cloned()).unwrap();
    assert_eq!(listed, ["skip", "auto", "edits", "plan"]);
    assert_eq!(agent_page::mode_options(&listed), ["Follow the chat", "Full access", "Auto", "Accept edits", "Plan"]);
    assert_eq!(api.agent_mode_get("claude".into()).unwrap(), None, "the default to start");
    pick(&mut vcx, "mode-claude", 4);
    assert_eq!(api.agent_mode_get("claude".into()).unwrap().as_deref(), Some("plan"));
    pick(&mut vcx, "mode-claude", 3);
    assert_eq!(api.agent_mode_get("claude".into()).unwrap().as_deref(), Some("edits"));
    pick(&mut vcx, "mode-claude", 1);
    assert_eq!(api.agent_mode_get("claude".into()).unwrap().as_deref(), Some("skip"));
    pick(&mut vcx, "mode-claude", 0);
    assert_eq!(api.agent_mode_get("claude".into()).unwrap().filter(|m| !m.is_empty()), None, "the default clears it");
}

/// T72: the Models tab lists what the installed CLIs report: a fake claude whose cache holds three models shows exactly
/// those three (with its logo), not the sample's list.
#[gpui::test]
fn models_tab_lists_exactly_the_models_the_clis_reported(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("agent-models");
    // The fake claude "listed" three models: the cache the core keeps of what a CLI reports (`models-cache.json`).
    let model = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name, "desc": "", "context": 200000, "efforts": [], "recommended": null });
    let cache = serde_json::json!({ "providers": { "claude": { "at_ms": 1, "version": null, "models": [model("fake-one", "Fake One"), model("fake-two", "Fake Two"), model("fake-three", "Fake Three")] } } });
    // The data folder is shared by the whole test binary: write a file of our own, then rename it over the cache, so a
    // concurrent reader never sees it truncated (ticket 1163).
    let dir = nova_data::seq_shell::live::data_dir();
    let tmp = dir.join("models-cache.agent-models.tmp");
    std::fs::write(&tmp, cache.to_string()).unwrap();
    std::fs::rename(&tmp, dir.join("models-cache.json")).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let e = cx.update(|cx| {
        let e = clis::clis(cx);
        for kind in ["claude", "codex"] {
            clis::refresh_one(kind, cx);
        }
        e
    }).expect("the CLI view");
    settle(cx, |cx| e.read(cx).checked && e.read(cx).checking_one.is_empty());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/models".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    let mut shown = |n: usize| vcx.debug_bounds(Box::leak(format!("model-{n}").into_boxed_str())).is_some();
    assert!(shown(0) && shown(1) && shown(2), "the three models are listed");
    // Claude's three, then codex's own list (the registry's): never the sample's rows or a fourth claude model.
    let reg = nova_data::Api::list_models();
    let names: Vec<String> = reg.providers.iter().filter(|p| p.id == "claude" || p.id == "codex").flat_map(|p| p.models.iter().map(|m| m.name.clone())).collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("Fake ")).count(), 3);
    let total = names.len();
    assert!(shown(total - 1) && !shown(total), "exactly the installed CLIs' models: {total}");
}

/// B12: the update pill is "Update" with the version in its tooltip until it runs, "Updating…" while it does, and
/// "Update failed" with the reason and a Retry pill when it fails.
#[gpui::test]
fn the_update_pill_shows_idle_updating_and_failed(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::developer::{set_update_run, UpdateRun};
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/versions".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    let has = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).is_some();
    assert!(has(&mut vcx, "agent-update-0") && !has(&mut vcx, "agent-updating-0") && !has(&mut vcx, "agent-update-failed-0"), "Update");
    let at = vcx.debug_bounds("agent-update-0").expect("the update pill").center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    vcx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!(vcx.debug_bounds("tooltip-Update to 2.1.300").is_some(), "the version stays on hover");
    cx.update(|cx| set_update_run("claude", Some(UpdateRun::Updating), cx));
    vcx.run_until_parked();
    assert!(has(&mut vcx, "agent-updating-0") && !has(&mut vcx, "agent-update-0"), "Updating\u{2026}, nothing to click");
    cx.update(|cx| set_update_run("claude", Some(UpdateRun::Failed("network is down".into())), cx));
    vcx.run_until_parked();
    assert!(has(&mut vcx, "agent-update-failed-0") && has(&mut vcx, "agent-update-0") && !has(&mut vcx, "agent-updating-0"), "Update failed and Retry");
    cx.update(|cx| set_update_run("claude", None, cx));
    vcx.run_until_parked();
    assert!(has(&mut vcx, "agent-update-0") && !has(&mut vcx, "agent-update-failed-0"), "back to Update to 2.1.0");
}


/// A managed install used as an update clears Updating on success and keeps the reason for Retry on failure.
#[gpui::test]
fn a_managed_update_completion_clears_or_keeps_its_state(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::developer::{finish_update, set_update_run, update_run, UpdateRun};
    cx.update(|cx| {
        set_update_run("codex", Some(UpdateRun::Updating), cx);
        finish_update("codex", &Ok(()), cx);
        assert_eq!(update_run("codex", cx), None);
        set_update_run("codex", Some(UpdateRun::Updating), cx);
        finish_update("codex", &Err("checksum mismatch".into()), cx);
        assert_eq!(update_run("codex", cx), Some(UpdateRun::Failed("checksum mismatch".into())));
    });
}

/// Provider cards: a CLI behind the latest release (above its floor) gets the Update pill; a CLI not installed gets
/// neither. Contract change (review 8, "one click: sign in, install or update"): the pill's tooltip names the update,
/// so the row says no more than its version (review 9: in the shared column, on the name's line); a second line under
/// the name is gone.
#[gpui::test]
fn a_cli_behind_the_latest_shows_the_pill_and_no_detail_line(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/versions".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    let has = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).is_some();
    assert!(has(&mut vcx, "agent-update-2"), "grok 0.4.1 is behind 0.5.0, with no floor (review 12: it took Gemini CLI's row, which is listed nowhere)");
    let (row, title) = (vcx.debug_bounds("agent-2").expect("grok's row"), vcx.debug_bounds("agent-2-title").expect("its name"));
    let detail = vcx.debug_bounds("agent-2-detail").expect("its version");
    // Contract change: a one-line row is the kit's list-row height (56; it was 52, so "under 56" meant one line).
    assert!((detail.center().y - title.center().y).abs() < gpui::px(1.) && row.size.height == gpui::px(nova_scenes::pages::settings::developer::AGENT_ROW), "on the name's line, no second line");
    assert!(!has(&mut vcx, "agent-3-detail") && !has(&mut vcx, "agent-update-3"), "opencode is not installed");
}

/// Review 10 (Nov 20 2026, "we're not doing this double UI element ... could be like an alert"): a version under the
/// floor stays in the version column with an alert glyph after it (its tip names the floor), before the update pill; a
/// version only behind the latest gets no glyph. Contract change: the column read "Below the supported 2.1.0." there.
#[gpui::test]
fn a_version_under_the_floor_keeps_its_place_with_an_alert_beside_it(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/versions".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    let b = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    for (detail, alert, pill, title) in [("agent-0-detail", "agent-unsupported-0", "agent-update-0", "agent-0-title"), ("agent-1-detail", "agent-unsupported-1", "agent-update-1", "agent-1-title")] {
        let (d, a, p, t) = (b(&mut vcx, detail), b(&mut vcx, alert), b(&mut vcx, pill), b(&mut vcx, title));
        assert!(a.left() > d.left() && a.right() <= d.right() + gpui::px(0.5), "{alert} sits after the version, in its column: {a:?} in {d:?}");
        assert!((a.center().y - t.center().y).abs() < gpui::px(1.5), "{alert} is on the name's line");
        assert!(a.size.width <= gpui::px(14.) && a.right() < p.left(), "{alert} is a glyph before the update pill");
    }
    assert!(vcx.debug_bounds("agent-update-2").is_some() && vcx.debug_bounds("agent-unsupported-2").is_none(), "grok is only behind: the pill, no alert");
    assert!(vcx.debug_bounds("agent-unsupported-5").is_none(), "devin has no update command and no floor to fall under");
}

/// Sign-in for an ACP agent that handles its own: the row offers Sign in (only a click starts it), shows the wait while
/// the agent's browser flow runs, and offers it again with the error's words when it fails.
#[gpui::test]
fn an_acp_agent_signs_in_from_its_own_pill_waits_and_names_a_failure(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::acp_auth::{set_run, Run};
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/versions".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    let has = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).is_some();
    assert!(has(&mut vcx, "agent-signin-5") && !has(&mut vcx, "agent-signin-waiting-5"), "Devin lists devin-browser: Sign in");
    assert!(!has(&mut vcx, "agent-signin-0"), "Claude lists no ACP method: no pill");
    cx.update(|cx| set_run("devin", Some(Run::Waiting), cx));
    vcx.run_until_parked();
    assert!(has(&mut vcx, "agent-signin-waiting-5") && !has(&mut vcx, "agent-signin-5"), "waiting for the browser");
    cx.update(|cx| set_run("devin", Some(Run::Failed("The sign-in timed out.".into())), cx));
    vcx.run_until_parked();
    assert!(has(&mut vcx, "agent-signin-5") && has(&mut vcx, "agent-5-detail"), "Sign in again, with the error under the name");
    cx.update(|cx| set_run("devin", None, cx));
}

/// 1098: on a test back end no Install can run a real installer: the boot names the fake every Install runs in place
/// of the offer's own program (a program that is not there, so `install` fails closed), set in this process only. The
/// offers stay the real commands the pills name; that they run the fake is locked in rev1112_boot.rs, on a PATH of
/// fakes (never here, where PATH is this computer's).
#[gpui::test]
fn every_install_pill_on_a_test_back_end_runs_the_fake(cx: &mut TestAppContext) {
    let (_api, mut vcx) = open(cx, "install-fake");
    let fake = nova_data::testing::fake_installer().expect("a test boot names the fake installer");
    assert_eq!(fake, nova_data::testing::isolate().join("no-installer"), "under the test's own data folder");
    assert!(!fake.exists(), "the fake is never there: every Install fails closed");
    assert!(std::env::vars().all(|(k, _)| !k.contains("INSTALLER")), "no env var carries it: nothing outside can set it");
    let list = vcx.update(|_, cx| clis::clis(cx).unwrap().read(cx).list.clone());
    let offered: Vec<_> = list.iter().filter(|c| !c.installed()).filter_map(|c| c.install.as_ref()).collect();
    assert!(!offered.is_empty(), "a missing agent offers Install here: {list:?}");
    for i in offered {
        match i {
            clis::Install::Command { .. } => {
                let program = match i.method() {
                    "Homebrew" => "brew",
                    m => m,
                };
                assert_eq!(i.argv().expect("a command install")[0], program, "the offer is the command its pill names: {i:?}");
            }
            // A managed offer has no package-manager argv; its pill names Sequence's verified runtime.
            clis::Install::Managed { provider, method } => {
                assert_eq!(*method, "Sequence");
                assert!(matches!(provider.as_str(), "antigravity" | "codex"), "a managed provider Sequence knows: {i:?}");
            }
            clis::Install::Page { url } => assert!(url.starts_with("https://"), "the vendor page is a link, not a command: {i:?}"),
        }
    }
    for (k, c) in list.iter().enumerate() {
        if c.install.is_some() && !c.installed() {
            assert!(vcx.debug_bounds(Box::leak(format!("agent-install-{k}").into_boxed_str())).is_some(), "its pill is drawn");
        }
    }
}

/// Moved from rev1095.rs (1098: the one test there that boots a back end, which makes every Install in its process run
/// the fake). The real flow on a throwaway back end with the repo's fake CLIs: a failed install says so, and the list is
/// checked again when it ends (one more finished check), with no further checks after that (no loop).
#[gpui::test]
fn the_list_is_checked_again_once_when_the_install_ends(cx: &mut TestAppContext) {
    use clis::{Cli, Install, SignIn};
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_fakes("rev1095-refresh"), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let install = Install::Command { argv: vec!["sh".into(), "-c".into(), "exit 3".into()], method: "npm" };
    let opencode = Cli { kind: "opencode".into(), name: "OpenCode".into(), path: None, version: None, sign_in: SignIn::SignedIn, account: None, env: vec![], cwd: None, install: Some(install) };
    let e = cx.update(|cx| clis::set(cx, vec![opencode]));
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents".into()), nova_shell::Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    let toasts = |vcx: &mut gpui::VisualTestContext| -> Vec<String> { vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect()) };
    let runs0 = vcx.update(|_, cx| e.read(cx).runs);
    let pill = vcx.debug_bounds("agent-install-0").expect("Install drawn");
    vcx.simulate_click(pill.center(), gpui::Modifiers::none());
    for _ in 0..500 {
        vcx.run_until_parked();
        if vcx.update(|_, cx| e.read(cx).runs > runs0 && !e.read(cx).checking) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let runs1 = vcx.update(|_, cx| e.read(cx).runs);
    assert_eq!(runs1, runs0 + 1, "one check after the install");
    assert!(toasts(&mut vcx).iter().any(|t| t.contains("install did not finish")));
    // wait: a looping refresh would start another check within this window
    std::thread::sleep(std::time::Duration::from_millis(300));
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| e.read(cx).runs), runs1, "no further checks: the refresh does not loop");
    assert!(vcx.update(|_, cx| e.read(cx).installing.is_empty()));
}

/// Review 9 (Nov 20 2026): "not everything in pill section cards ... if we do put them there, give them enough
/// spacing"; the Plugins list reads clearer. Each agent row stands 52 tall with an 18 logo, and its version sits in
/// the column every Settings list shares (where Plugins says what a plugin does). No scan-everything footer: provider
/// checks are one provider at a time.
#[gpui::test]
fn agent_rows_have_room_and_the_version_sits_in_the_shared_column(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::developer::{AGENT_LOGO, AGENT_ROW, AGENT_VERSION_X as DETAIL_X};
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents".into()), nova_shell::Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(AGENT_ROW >= 52. && AGENT_LOGO >= 18., "rows {AGENT_ROW}, logo {AGENT_LOGO}");
    let b = |vcx: &mut gpui::VisualTestContext, s: &str| vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} is drawn"));
    let row = b(&mut vcx, "agent-0");
    assert!((row.size.height - gpui::px(AGENT_ROW)).abs() <= gpui::px(1.), "a row is {:?}", row.size.height);
    let version = b(&mut vcx, "agent-0-detail");
    assert!((version.left() - row.left() - gpui::px(DETAIL_X)).abs() <= gpui::px(0.5), "the version starts in the shared column: {:?} in {:?}", version.left(), row);
    let title = b(&mut vcx, "agent-0-title");
    assert!(
        title.right() <= version.left(),
        "the name ends before the version"
    );
    assert!(
        vcx.debug_bounds("find-clis-foot").is_none(),
        "no scan-everything footer"
    );
}

/// The Failover chart alone at `width`, its loop the sample's four agents; Claude Code and Antigravity are the longest
/// names in the registry (providers.json).
struct LoopAt(f32);

const LOOP_NAMES: [(&str, &str); 4] = [("claude", "Claude Code"), ("codex", "Codex"), ("antigravity", "Antigravity"), ("grok", "Grok Build")];

impl gpui::Render for LoopAt {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{px, ParentElement, Styled};
        let cli = |(kind, name): (&str, &'static str)| clis::Cli {
            kind: kind.into(),
            name: name.into(),
            path: Some(kind.into()),
            version: None,
            sign_in: clis::SignIn::SignedIn,
            account: None,
            env: Vec::new(),
            cwd: None,
            install: None,
        };
        let list: Vec<clis::Cli> = LOOP_NAMES.into_iter().map(cli).collect();
        let kinds: Vec<String> = LOOP_NAMES.iter().map(|(k, _)| k.to_string()).collect();
        let chains = kinds.iter().map(|k| kinds.iter().filter(|o| *o != k).cloned().collect()).collect();
        let switch = nova_kit::controls::Toggle::new("failover-on-switch", true);
        let chart = agent_page::failover_chart(list, chains, true, switch, std::rc::Rc::new(|_, _, _, _| {}), window, cx).expect("the chart");
        gpui::div().w(px(self.0)).child(chart)
    }
}

fn loop_at(cx: &mut TestAppContext, width: f32) -> gpui::VisualTestContext {
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_view, vcx) = cx.add_window_view(move |_, _| LoopAt(width));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(600.)));
    vcx.run_until_parked();
    vcx
}

/// Lane PO saw "Claude C" in the Failover strip with room to spare on the row: a node was capped narrower than its own
/// name plus its controls. A name is whole at the settings column's width, and cut, inside its node and before its
/// controls, only when the row is too narrow for it.
#[gpui::test]
fn failover_names_are_whole_when_the_row_has_room_and_cut_inside_the_node_when_it_does_not(cx: &mut TestAppContext) {
    // The settings column's width (settings::ui::COLUMN, crate-private).
    const COLUMN: f32 = 760.;
    let f = |p: gpui::Pixels| f32::from(p);
    let mut vcx = loop_at(cx, COLUMN);
    for (kind, name) in LOOP_NAMES {
        let node = vcx.debug_bounds(format!("failover-node-{kind}").leak()).unwrap_or_else(|| panic!("{kind}: its node"));
        let shown = vcx.debug_bounds(format!("failover-name-{kind}").leak()).unwrap_or_else(|| panic!("{kind}: its name"));
        let whole = vcx.update(|w, _| nova_kit::typeface::text_width(name, nova_kit::typeface::Role::SECONDARY, w));
        assert!(f(shown.size.width) >= whole - 0.5, "{name} is whole at {COLUMN}: {} of {whole}", f(shown.size.width));
        assert!(node.contains(&shown.origin) && f(shown.right()) <= f(node.right()) + 0.5, "{name} is inside its node");
    }
    let loop_box = vcx.debug_bounds("failover-loop").expect("the loop");
    let add = vcx.debug_bounds("failover-add");
    assert!(add.is_none(), "all four are in the loop");
    let last = vcx.debug_bounds("failover-node-grok").unwrap();
    assert!(f(last.right()) <= f(loop_box.right()) + 0.5, "the row fits the column: {last:?} in {loop_box:?}");
    // Control: a row too narrow for four whole names cuts them, each inside its node, before its x.
    let mut vcx = loop_at(cx, 480.);
    let mut cut = 0;
    for (kind, name) in LOOP_NAMES {
        let node = vcx.debug_bounds(format!("failover-node-{kind}").leak()).unwrap();
        let shown = vcx.debug_bounds(format!("failover-name-{kind}").leak()).unwrap();
        let x = vcx.debug_bounds(format!("failover-remove-{kind}").leak()).unwrap();
        let whole = vcx.update(|w, _| nova_kit::typeface::text_width(name, nova_kit::typeface::Role::SECONDARY, w));
        cut += usize::from(f(shown.size.width) < whole - 0.5);
        assert!(f(shown.left()) >= f(node.left()) && f(shown.right()) <= f(x.left()) + 0.5, "{name}: cut inside its node, before its x: {shown:?} {x:?}");
    }
    assert!(cut >= 1, "the narrow control cuts a name");
}

/// Max asked for the rename: the `grok` coding app is Grok Build wherever coding apps are listed (Grok alone is xAI's
/// model and plan), named as the registry names it: the Failover loop and Settings > Coding apps (608v), first run
/// (the detected list and the onboarding scenes' sample) and history import.
#[gpui::test]
fn the_grok_coding_app_is_grok_build_on_every_surface_that_lists_coding_apps(cx: &mut TestAppContext) {
    use nova_data::sequence_core as core;
    let name = core::providers::registry().provider("grok").expect("grok is in the registry").name.clone();
    assert_eq!(name, "Grok Build");
    let known = core::detect::KNOWN.iter().find(|(k, _, _)| *k == "grok").map(|(_, n, _)| n.to_string());
    assert_eq!(known.as_deref(), Some("Grok Build"), "first run and Settings read detection's name");
    for id in ["i-onboarding-install", "i-onboarding-signin", "i-onboarding-ready"] {
        let listed = nova_scenes::pages::foundations::onboarding::scene_clis(id);
        let grok = listed.iter().find(|c| c.kind == "grok").expect("the sample lists grok");
        assert_eq!(grok.name.as_ref(), "Grok Build", "{id}");
    }
    let home = nova_data::testing::TestDir::new("grok-build-history");
    let history = core::history_detect::sources(home.path());
    assert_eq!(history.iter().find(|s| s.id == "grok").map(|s| s.label), Some("Grok Build"), "history import");
    // The Failover loop on 608v draws the whole name.
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/versions".into()), nova_shell::Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1600.)));
    vcx.run_until_parked();
    let shown = vcx.debug_bounds("failover-name-grok").expect("Grok Build is in the 608v loop");
    let whole = vcx.update(|w, _| nova_kit::typeface::text_width("Grok Build", nova_kit::typeface::Role::SECONDARY, w));
    assert!(f32::from(shown.size.width) >= whole - 0.5, "the loop shows Grok Build whole: {} of {whole}", f32::from(shown.size.width));
}

/// Max's walk (Nov 30 18:42, "making sure you can drag and drop"): a Failover node dragged onto another takes its place
/// in the loop, as a row dragged in the Automations list does, and the new order is what the store keeps (a restart
/// reads it back from there).
#[gpui::test]
fn a_failover_node_dragged_onto_another_moves_there_and_the_order_is_kept(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton};
    let (api, mut vcx) = open_three(cx, "agent-failover-drag");
    api.agent_failover_set("claude".into(), vec!["codex".into(), "opencode".into()]).unwrap();
    api.agent_failover_set("codex".into(), vec!["opencode".into(), "claude".into()]).unwrap();
    api.agent_failover_set("opencode".into(), vec!["claude".into(), "codex".into()]).unwrap();
    click(&mut vcx, "failover-on");
    let at = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s}")).center();
    let (from, onto) = (at(&mut vcx, "failover-name-claude"), at(&mut vcx, "failover-name-codex"));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for i in 1..=8 {
        let p = gpui::point(from.x + (onto.x - from.x) * (i as f32 / 8.), from.y);
        vcx.simulate_event(gpui::MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Left) });
    }
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("failover-drop-codex").is_some(), "the drop line shows on the node it will land by");
    vcx.simulate_mouse_up(onto, MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    let s = |v: [&str; 2]| v.map(String::from).to_vec();
    // Codex, Claude Code, OpenCode: Claude Code took Codex's place (a loop dragged first-to-last is only turned).
    assert_eq!(api.agent_failover_get("codex".into()).unwrap(), s(["claude", "opencode"]));
    assert_eq!(api.agent_failover_get("claude".into()).unwrap(), s(["opencode", "codex"]));
    assert_eq!(api.agent_failover_get("opencode".into()).unwrap(), s(["codex", "claude"]));
    let x = |vcx: &mut gpui::VisualTestContext, s: &'static str| f32::from(vcx.debug_bounds(s).unwrap().left());
    let (cl, co, op) = (x(&mut vcx, "failover-node-claude"), x(&mut vcx, "failover-node-codex"), x(&mut vcx, "failover-node-opencode"));
    // Read back from the store from the first agent with a chain: Claude Code, OpenCode, Codex, the same loop.
    assert!(cl < op && op < co, "drawn in the kept order: claude {cl}, opencode {op}, codex {co}");
}
