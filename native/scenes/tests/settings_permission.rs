//! The `permission` setting on the person's data: the one source is `agent-settings.json` (what the approval hub seeds
//! from at boot, what new chats and the "+" menu read through `turn::mode`), never the app-settings table it used to
//! write. Settings draws no row for it now (full auto); a chat's settings card still saves it. Its own test binary:
//! `SEQUENCE_DATA` is process-wide.

use gpui::TestAppContext;
use nova_data::sequence_core::approval::Mode;
use nova_data::Api;
use nova_scenes::chat::turn;
use nova_scenes::pages::settings::data::{Val, MAIN};
use nova_scenes::pages::settings::state;
use std::sync::Arc;

/// A throwaway back end whose data folder IS the process's `SEQUENCE_DATA` (`testing::isolate`), so
/// `agent_settings_set`'s `settings_path` is the folder the engine reads; peers on an in-memory network and key,
/// never the OS credential store.
fn boot_isolated(cx: &mut TestAppContext) -> (Arc<Api>, std::path::PathBuf) {
    cx.executor().allow_parking();
    let data = nova_data::testing::isolate();
    let root = nova_data::testing::TestDir::new(format!("perm-settings-{}", std::process::id()));
    let paths = nova_data::Paths { store: root.join("app"), data: data.clone(), home: root.join("home"), tauri_id: None };
    let peers = nova_data::testing::mem_peers(&Default::default(), Arc::default(), Arc::default());
    let booted = nova_data::boot_with(paths, Some(Box::new(Vec::new)), peers, false).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    (cx.update(|cx| nova_data::api(cx).unwrap()), data.join("agent-settings.json"))
}

/// Changing Permissions in Settings writes the mode runs use: the file `turn::mode` reads and the row itself on a
/// reload. Contract change (full auto 2e): the save no longer reaches the approval hub (`set_mode` is gone), which keeps
/// the mode it booted on: the person's own runs are full auto whatever is saved.
#[gpui::test]
fn the_permission_row_saves_the_mode_runs_start_with(cx: &mut TestAppContext) {
    let (api, file) = boot_isolated(cx);

    let refused = cx.update(|cx| state::save(MAIN, "permission", Val::Text("Ask first".into()), cx));
    assert_eq!(refused, None, "the row's save is not refused");

    // The file every run decides by holds the new mode.
    let saved = std::fs::read_to_string(&file).unwrap_or_default();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&saved).unwrap_or_default()["permission"], "ask", "{saved}");
    // What a new chat and the "+" menu read; the approval hub keeps its boot mode.
    assert_eq!(cx.update(|cx| turn::mode(cx)), Mode::Ask);
    assert_eq!(api.hub.mode(), Mode::Skip, "the save does not reach the hub");
    // The page's own reread shows the saved mode, not a stale app-settings value.
    let shown = cx.update(|cx| state::ui(cx).store.app("permission").text().to_string());
    assert_eq!(shown, "Ask first");
}

/// Round-3 council: the mode is global, so a workspace cannot set it. A workspace-scoped save is refused and Main's
/// mode (the file, the hub) stays as it was; only Main changes it.
#[gpui::test]
fn a_workspace_cannot_change_the_global_permission(cx: &mut TestAppContext) {
    let (api, file) = boot_isolated(cx);
    assert_eq!(cx.update(|cx| state::save(MAIN, "permission", Val::Text("Ask first".into()), cx)), None);

    let refused = cx.update(|cx| state::save("client-work", "permission", Val::Text("Full access".into()), cx));
    assert!(refused.is_some(), "a workspace's Permissions save is refused");
    let saved = std::fs::read_to_string(&file).unwrap_or_default();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&saved).unwrap_or_default()["permission"], "ask", "{saved}");
    // Contract change (full auto 2e): no save reaches the hub, so it keeps the mode it booted on.
    assert_eq!(api.hub.mode(), Mode::Skip, "the hub keeps its boot mode");
}

/// A settings file that is there but cannot be read back is not "never chose": the hub boots on Ask, never Full access,
/// and Main's Permissions row says the mode runs use. The never-chose control is `settings_real`'s Full access boot.
#[gpui::test]
fn a_broken_settings_file_boots_on_ask_never_full_access(cx: &mut TestAppContext) {
    std::fs::write(nova_data::testing::isolate().join("agent-settings.json"), "{ not json").unwrap();
    let (api, _) = boot_isolated(cx);
    assert_eq!(api.hub.mode(), Mode::Ask, "the hub");
    assert_eq!(cx.update(|cx| turn::mode(cx)), Mode::Ask, "a new chat");
    let shown = cx.update(|cx| state::ui(cx).store.app("permission").text().to_string());
    assert_eq!(shown, "Ask first", "Main's row says what runs use");
}

/// A workspace's Permissions row on the person's data: with Main on Ask it offers nothing and a wider mode written by
/// hand into the workspace's settings reads as Main's; with Main on Full access it offers Auto, and Auto stored there
/// leaves Main's mode as it was.
#[gpui::test]
fn a_workspaces_row_never_widens_main_and_auto_there_leaves_main_alone(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::workspace_rules::{permission_now, SAME_AS_MAIN};
    let (api, _) = boot_isolated(cx);
    let ws = api.store.lock().unwrap().create_workspace("Studio", "me").unwrap().id;
    let set = |patch: serde_json::Value| api.store.lock().unwrap().app_settings_set(Some(&ws), &patch).unwrap();
    assert_eq!(cx.update(|cx| state::save(MAIN, "permission", Val::Text("Ask first".into()), cx)), None);
    set(serde_json::json!({ "permission": "full_autonomy" }));
    assert_eq!(cx.update(|cx| permission_now(&ws, cx)), ("Ask first", vec![]), "Main on Ask: nothing wider");
    assert_eq!(cx.update(|cx| state::save(MAIN, "permission", Val::Text("Full access".into()), cx)), None);
    set(serde_json::json!({ "permission": null }));
    assert_eq!(cx.update(|cx| permission_now(&ws, cx)), (SAME_AS_MAIN, vec![SAME_AS_MAIN, "Auto"]));
    set(serde_json::json!({ "permission": "act_then_tell" }));
    assert_eq!(cx.update(|cx| permission_now(&ws, cx)).0, "Auto");
    assert_eq!(cx.update(|cx| turn::mode(cx)), Mode::Skip, "Main keeps Full access");
    assert_eq!(api.hub.mode(), Mode::Skip);
}

/// The app's hub refuses a question from a run no start seated: Nova never judges it at the saved mode (Full access when
/// nothing is saved). Control: the same run seated is judged as before.
#[gpui::test]
fn the_apps_hub_refuses_a_run_no_start_seated(cx: &mut TestAppContext) {
    use nova_data::seq_shell::rt::block_on;
    use nova_data::sequence_core::approval::Decision;
    use nova_data::sequence_core::refusal::Refusal;
    let (api, _) = boot_isolated(cx);
    let ls = || serde_json::json!({ "command": "ls" });
    assert_eq!(block_on(api.hub.request_why("never", "Bash", ls())), (Decision::Deny, Some(Refusal::Unseated.message())));
    api.hub.set_run_mode("seated", Mode::Skip);
    assert_eq!(block_on(api.hub.request("seated", "Bash", ls())), Decision::Allow);
}

/// A workspace's Rules card on the person's data: on Auto under Main's Full access, Allow is offered for the kinds with
/// acts and not for sending email or spending, and the card says what Allow runs. Contract change (full auto 2e): an
/// admins' policy caps no permission now, so a policy on the workspace (an agent list) leaves the card as it was; was
/// "once its admins hold it below Full access, no row offers Allow".
#[gpui::test]
fn a_workspaces_rules_offer_allow_only_where_it_runs(cx: &mut TestAppContext) {
    use nova_data::sequence_core::workspace_policy::WorkspacePolicy;
    use nova_scenes::pages::settings::workspace_rules::{rule_now, rules_say_now, ALLOW_WORD, ASK_WORD, RULES_AUTO};
    let (api, _) = boot_isolated(cx);
    let ws = api.store.lock().unwrap().create_workspace("Studio", "me").unwrap().id;
    assert_eq!(cx.update(|cx| state::save(MAIN, "permission", Val::Text("Full access".into()), cx)), None);
    api.store.lock().unwrap().app_settings_set(Some(&ws), &serde_json::json!({ "permission": "act_then_tell" })).unwrap();
    assert_eq!(cx.update(|cx| rule_now(&ws, "install", cx)), (ASK_WORD, vec![ASK_WORD, ALLOW_WORD]));
    assert_eq!(cx.update(|cx| rule_now(&ws, "email", cx)), (ASK_WORD, vec![]), "an email Allow would run nothing");
    assert_eq!(cx.update(|cx| rules_say_now(&ws, cx)), RULES_AUTO);
    let policy = WorkspacePolicy { allowed_agents: Some(vec!["claude".into()]) };
    api.store.lock().unwrap().set_workspace_policy(&ws, "me", &policy).unwrap();
    assert_eq!(cx.update(|cx| rule_now(&ws, "install", cx)), (ASK_WORD, vec![ASK_WORD, ALLOW_WORD]), "an admins' policy caps nothing");
    assert_eq!(cx.update(|cx| rules_say_now(&ws, cx)), RULES_AUTO);
}
