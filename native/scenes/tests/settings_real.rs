//! Settings on the person's data, driven through GPUI's test app against a throwaway back end (`boot_temp`): values
//! read from and saved through the core, the lists from the store, and the pages following the core's change events.
//! Never the person's own folders, never a real agent CLI.

use gpui::TestAppContext;
use nova_kit::ActiveTheme;
use nova_data::sequence_core::teammates::Draft;
use nova_data::Api;
use nova_scenes::pages::settings::data::{Val, MAIN};
use nova_scenes::pages::settings::real;
use nova_scenes::pages::settings::state::{self, Ui};
use serde_json::json;
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    // The back end sends some events from its own runtime's threads: let the test scheduler hear them.
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// [`boot`] on a store an older build left (`seed` wrote it before the app opened it).
fn boot_seeded(cx: &mut TestAppContext, tag: &str, seed: impl FnOnce(&nova_data::sequence_core::Store)) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_seeded(tag, seed);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// Disconnect reaches the credential store: a debug profile in this test's own folder, never the OS store.
fn test_vault() {
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", nova_data::testing::isolate().join("vault-profile"));
}

/// Runs the app until `done`: the back end sends some events from its own threads (a pilot's status is read again
/// on its runtime), so they arrive after the app has parked. At most 5 s.
fn settle(cx: &mut TestAppContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.update(|cx| done(cx)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the event never came");
}

fn word(v: Val) -> String {
    v.text().to_string()
}

fn app(cx: &mut TestAppContext, key: &str) -> String {
    cx.update(|cx| word(state::ui(cx).store.app(key)))
}

fn save(cx: &mut TestAppContext, ws: &str, key: &str, v: &str) {
    let refused = cx.update(|cx| state::save(ws, key, Val::Text(v.to_string().into()), cx));
    assert_eq!(refused, None, "{key} = {v}");
}

/// B4 (owner, Nov 5, image-10: a default box on every Usage row): every model the registry offers, by its id or the
/// label the pickers show, draws its provider's logo; `None` only for a provider nobody knows.
#[test]
fn every_model_in_the_registry_draws_its_providers_logo() {
    // The shipped registry, not `Api::list_models()`: that merges the models cache under this machine's data folder
    // (~/.sequence/models-cache.json), so the test read the person's own live listing (an Antigravity refresh's
    // "gemini-4-neon-high", which keeps its maker's mark as any model an agent program runs does).
    for p in nova_data::sequence_core::providers::registry().providers.clone() {
        let logo = nova_kit::catalog::Provider::parse(&p.id).map(|k| k.icon()).unwrap_or_else(|| panic!("{} is a known provider", p.id));
        for m in &p.models {
            let label = m.label.clone().unwrap_or(m.name.clone());
            // Aliases ("default", "auto") carry the provider in their label.
            let icon = nova_kit::catalog::model_icon(&m.id).or_else(|| nova_kit::catalog::model_icon(&label));
            assert_eq!(icon, Some(logo), "{} {} ({label})", p.id, m.id);
            assert_eq!(nova_kit::catalog::model_icon(&label), Some(logo), "{} label {label}", p.id);
        }
    }
    assert_eq!(nova_scenes::pages::settings::data::model_brand("claude-haiku-5-5"), "anthropic");
    assert_eq!(nova_scenes::pages::settings::data::model_brand("gpt-6-luna"), "openai");
}

#[gpui::test]
fn settings_read_and_save_through_the_core(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-core");
    let get = |cmd: &str, args: serde_json::Value| real::settings(&api, cmd, args).unwrap();
    // The core's defaults, in the page's words.
    assert!(cx.update(|cx| state::ui(cx).real.is_some()), "the app reads the person's data");
    assert_eq!(app(cx, "theme"), "System");
    assert_eq!(app(cx, "permission"), "Full access");
    assert_eq!(app(cx, "new_permission"), "Full access", "the Defaults card starts on Full access (B15; named so on the Nov 25 walk)");
    assert_eq!(
        serde_json::to_value(api.pilot_defaults_get().unwrap()).unwrap()["permission"],
        "full_autonomy"
    );
    assert_eq!(app(cx, "notify_finished"), nova_kit::platform::this_device());

    // Main values save to the core's documents; the permission mode's is `agent-settings.json`, the one source the
    // hub, new chats and Auto read (nothing reads the app-settings key the row used to write).
    save(cx, MAIN, "permission", "Ask first");
    assert_eq!(api.hub.mode(), nova_data::sequence_core::approval::Mode::Ask);
    save(cx, MAIN, "notify_waiting", "Off");
    assert_eq!(get("notify_settings_get", json!({}))["routes"]["waiting"], "off");
    save(cx, MAIN, "delete_after", "90 days");
    assert_eq!(get("privacy_get", json!({}))["delete_after_days"], 90);
    save(cx, MAIN, "parallel_runs", "6");
    assert_eq!(api.store.lock().unwrap().runtime_settings().unwrap().parallel_runs, 6);
    save(cx, MAIN, "spend_limit", "$250 a month");
    let cap = serde_json::to_value(api.store.lock().unwrap().spend_cap(&Err(String::new())).unwrap()).unwrap();
    assert_eq!((cap["usd"].as_f64(), cap["period"].as_str()), (Some(250.0), Some("month")));
    save(cx, MAIN, "new_permission", "Read only");
    assert_eq!(serde_json::to_value(api.pilot_defaults_get().unwrap()).unwrap()["permission"], "read_only");
    assert_eq!(app(cx, "new_permission"), "Read only");

    // A workspace overrides Main, and picking Main's value inherits again.
    let ws = api.workspaces_create("Acme".into(), "me".into()).unwrap().id;
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    assert!(cx.update(|cx| state::ui(cx).workspaces().iter().any(|w| w.id.as_ref() == ws && w.name.as_ref() == "Acme")));
    save(cx, &ws, "sandbox", "mac-mini");
    let got = get("app_settings_get", json!({ "workspace": ws }));
    assert_eq!((got["values"]["sandbox"].as_str(), got["source"]["sandbox"].as_str()), (Some("mac-mini"), Some("workspace")));
    assert_eq!(cx.update(|cx| state::ui(cx).store.override_count(&ws)), 1);
    save(cx, &ws, "sandbox", &nova_kit::platform::this_device());
    assert_eq!(get("app_settings_get", json!({ "workspace": ws }))["source"]["sandbox"], "main", "Main's value is not an override");

    // A write anywhere else reaches the page through `settings://changed`, with no polling.
    real::settings(&api, "app_settings_set", json!({ "patch": { "text_size": "large" } })).unwrap();
    cx.run_until_parked();
    assert_eq!(app(cx, "text_size"), "Large");

    // Reset all settings: the core's documents back to their defaults.
    real::reset_all(&api).unwrap();
    cx.run_until_parked();
    assert_eq!(app(cx, "permission"), "Full access");
    assert_eq!(app(cx, "delete_after"), "Never");
}

#[gpui::test]
fn pilots_come_from_the_store_and_follow_its_events(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-pilots");
    assert!(cx.update(|cx| state::ui(cx).pilots().is_empty()), "no sample pilots on the person's data");
    let ada = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
    settle(cx, |cx| state::ui(cx).pilot(&ada).is_some());
    let row = cx.update(|cx| state::ui(cx).pilot(&ada)).expect("the new pilot is listed after its event");
    assert_eq!((row.name.as_ref(), row.status.as_ref(), row.provider), ("Ada", "Idle", "anthropic"));

    // The page's writes land on the profile.
    let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
    real::pilot_write(&api, &lists, &ada, "permission", "Read only").unwrap();
    real::pilot_write(&api, &lists, &ada, "spend", "$150 a month").unwrap();
    let t = api.store.lock().unwrap().teammates().unwrap().into_iter().find(|t| t.id == ada).unwrap();
    assert_eq!(serde_json::to_value(t.pilot.permission).unwrap(), "read_only");
    assert_eq!(t.pilot.spend_cap_month_usd, Some(150.0));

    // Pause anywhere: the page hears pilots://status.
    api.pilot_pause(&ada, true).unwrap();
    settle(cx, |cx| state::ui(cx).pilot(&ada).is_some_and(|c| c.status.as_ref() == "Paused"));
    let d = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.details.iter().find(|d| d.id == ada).cloned()).unwrap();
    assert!(d.paused);
    assert_eq!(d.spend, "$150 a month");
    assert_eq!(cx.update(|cx| state::ui(cx).pilot(&ada).unwrap().status.to_string()), "Paused");

    // New pilot: made with the defaults and the mark the editor chose.
    let mark = nova_kit::marks::MarkSpec::from_seed(7);
    assert_eq!(real::hire(&api, &mark).unwrap_err(), "Install an agent first (Settings, Agents).", "no default agent and none installed");
    let defaults = serde_json::from_value(json!({ "agent": "claude" })).unwrap();
    api.pilot_defaults_set(&defaults).unwrap();
    let id = real::hire(&api, &mark).unwrap();
    let t = api.store.lock().unwrap().teammates().unwrap().into_iter().find(|t| t.id == id).unwrap();
    assert_eq!(t.name, "Reviewer");
    assert_eq!(t.pilot.mark.unwrap().family, mark.family.name());
}

/// New pilot on the person's data (owner, Nov 5: "I can't use a Codex model", "he doesn't let me add his name"): the
/// flow offers every provider the DM's Runs on picker offers, each with that provider's models; the Pilot takes the
/// typed name, the provider, model and effort; its page then moves it to another provider, whose models it offers.
#[gpui::test]
fn new_pilot_takes_a_name_and_any_provider_the_dm_picker_offers(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-new-pilot");
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let picker = cx.update(|cx| nova_scenes::pages::foundations::data::model_providers(cx.theme().text1));
    let reg = Api::list_models();
    assert!(reg.providers.iter().any(|p| p.id == "codex"), "the registry offers Codex");
    for p in &reg.providers {
        let row = picker.iter().find(|r| r.name.as_ref() == p.name).unwrap_or_else(|| panic!("the DM picker lists {}", p.name));
        for (label, _) in &row.models {
            let (agent, model) = real::runs_on(&p.name, Some(label)).unwrap_or_else(|| panic!("{} is offered", p.name));
            assert_eq!(agent, p.id);
            assert!(model.is_some_and(|m| p.models.iter().any(|x| x.id == m)), "{} {label} maps to one of its models", p.name);
        }
    }
    let codex = reg.provider("codex").unwrap();
    let luna = codex.models.iter().find(|m| m.id == "gpt-6-luna").unwrap();
    let luna_word = luna.label.clone().unwrap_or(luna.name.clone());
    let mark = nova_kit::marks::MarkSpec::from_seed(11);
    let id = real::hire_as(&api, None, &mark, " Wren ", Some(&codex.name), Some(&luna_word), Some("High")).unwrap();
    let mate = |api: &Api| api.store.lock().unwrap().teammates().unwrap().into_iter().find(|t| t.id == id).unwrap();
    let t = mate(&api);
    assert_eq!((t.name.as_str(), t.agent.as_str(), t.model.as_deref(), t.effort.as_deref()), ("Wren", "codex", Some("gpt-6-luna"), Some("high")));
    assert_eq!(t.pilot.mark.unwrap().family, mark.family.name());

    // Its page: Provider first, then that provider's models.
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let claude = reg.provider("claude").unwrap();
    let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
    real::pilot_write(&api, &lists, &id, "provider", &claude.name).unwrap();
    let t = mate(&api);
    assert_eq!((t.agent.as_str(), t.model.as_deref()), ("claude", None), "a new provider starts on its default model");
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
    let offered = lists.models_of("claude");
    assert!(!offered.is_empty() && lists.models_of("codex").iter().all(|m| !offered.contains(m)));
    // Contract: the default row's word picks the default (None); any other model is stored.
    let def = real::default_model("claude");
    let other = offered.iter().find(|w| **w != def).expect("a model besides the default");
    real::pilot_write(&api, &lists, &id, "model", other).unwrap();
    assert!(mate(&api).model.is_some());
    real::pilot_write(&api, &lists, &id, "model", &def).unwrap();
    assert_eq!(mate(&api).model, None, "the named default is the default");
    assert_eq!(real::provider_word("codex").as_ref(), codex.name);

    // New Pilot draws on the person's data. Contract change (owner, Nov 29: chat-style setup is dropped): it is one
    // form, not steps staged by number.
    nova_scenes::pages::settings::describe::stage();
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("pilots/new".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("describe-foot").is_some() && vcx.debug_bounds("describe-form").is_some(), "the form drawn on the person's data");
}

/// Settings > Pilots on the person's data: New pilot offers the named presets and makes Scout from one (its role,
/// read only permission and job), the page draws the real profile, the role menu offers Watch, the instructions, done
/// when, rules, voice, memory and reviewer save through `pilot_set`, and Export writes its .claude/agents file into the
/// home the app was given (a throwaway one here).
#[gpui::test]
fn a_pilots_profile_saves_and_exports_through_the_core(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-pilot-profile");
    api.pilot_defaults_set(&serde_json::from_value(json!({ "agent": "claude" })).unwrap()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let presets = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.presets.clone());
    let names: Vec<&str> = presets.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Lead", "Scout", "Shipper", "Reviewer"]);
    let mark = nova_kit::marks::MarkSpec::from_seed(3);
    let id = real::hire_from(&api, presets.iter().find(|p| p.id == "scout"), &mark).unwrap();
    let scout = |api: &Api| api.store.lock().unwrap().teammate("scout").unwrap().unwrap();
    let t = scout(&api);
    assert_eq!((id.as_str(), t.role.as_str(), t.job.as_str()), ("scout", "watch", presets[1].job.as_str()));
    assert_eq!(serde_json::to_value(t.pilot.permission).unwrap(), "read_only");
    assert_eq!(t.pilot.mark.unwrap().family, mark.family.name());
    assert!(real::role_names().iter().any(|r| r.as_ref() == "Watch"), "the role menu offers Watch");

    // The page draws the real profile without a sample line.
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("pilots/scout".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    // And with each text card open in its editor.
    for card in ["instructions", "profile"] {
        vcx.update(|w, cx| {
            cx.global_mut::<Ui>().editing = Some(card);
            w.refresh();
        });
        vcx.run_until_parked();
    }
    vcx.update(|_, cx| cx.global_mut::<Ui>().editing = None);

    real::profile_text(&api, "scout", "instructions", "Check the pricing pages at nine.").unwrap();
    real::profile_text(&api, "scout", "done_when", "each post links the page.").unwrap();
    real::profile_text(&api, "scout", "rules", "Never email.\n\nPost in #ops only.\n").unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    for (field, word) in [
        ("role", "Research"),
        ("reply", "120 words"),
        ("asks", "Ask when unclear"),
        ("cite", "Cite sources"),
        ("memory_read", "Own and workspace"),
        ("memory_write", "Off"),
        ("reviewer", "Auto"),
    ] {
        // Each write starts from the page's lists as they are now, as the page does.
        let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
        real::pilot_write(&api, &lists, "scout", field, word).unwrap_or_else(|e| panic!("{field} = {word}: {e}"));
        cx.update(|cx| cx.global_mut::<Ui>().reload());
        let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
        let d = lists.details.iter().find(|d| d.id == "scout").unwrap().clone();
        let shown = real::profile_words(&d.pilot);
        match field {
            "role" => assert_eq!(d.role.as_ref(), word),
            "reviewer" => assert_eq!(real::reviewer_word(&lists, &d.pilot).as_ref(), word),
            _ => assert!(shown.iter().any(|s| s.as_ref() == word), "{field}: {shown:?}"),
        }
    }
    let c = scout(&api).pilot;
    assert_eq!(c.instructions.as_deref(), Some("Check the pricing pages at nine."));
    assert_eq!(c.done_when.as_deref(), Some("each post links the page."));
    assert_eq!(c.rules, ["Never email.", "Post in #ops only."]);
    let v = c.voice.unwrap();
    assert_eq!((v.reply_words, v.asks.as_deref(), v.cite), (Some(120), Some("ask_when_unclear"), Some(true)));
    let m = c.memory.unwrap();
    assert_eq!((m.read.as_slice(), m.write.as_deref()), (["own".to_string(), "workspace".to_string()].as_slice(), Some("off")));
    assert_eq!(c.review.unwrap().reviewer.as_deref(), Some("auto"));
    assert_eq!(scout(&api).role, "research");
    // A value past the core's limit is refused with its reason, and nothing changes.
    let long = "x".repeat(601);
    assert!(real::profile_text(&api, "scout", "instructions", &long).unwrap_err().contains("600"));
    real::profile_text(&api, "scout", "done_when", "").unwrap();
    assert_eq!(scout(&api).pilot.done_when, None, "an empty field clears");

    // Export: the agent file in the app's home, whose body is the profile block.
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    std::fs::create_dir_all(&home).unwrap();
    let path = real::export(&api, "scout", &home).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(std::path::Path::new(&path), home.join(".claude").join("agents").join("scout.md"));
    assert!(text.starts_with("---\nname: scout\n") && text.contains("seq-role: research"), "{text}");
    assert!(text.contains("Instructions: Check the pricing pages at nine."), "{text}");
}

/// The Memory search on stored notes: the words narrow the notes by their text, topic or place, every word has to be
/// somewhere in the note, the timeline keeps only the lines the words are in, and no words keep everything.
#[gpui::test]
fn the_memory_search_narrows_the_stored_notes(cx: &mut TestAppContext) {
    use nova_scenes::pages::memory::found;
    let api = boot(cx, "settings-memory-search");
    for (text, topic) in [("Prefers short answers", "Style"), ("Launch is on March 3", "Dates"), ("Ship notes go to Ana", "Launch")] {
        nova_data::sequence_core::memapi::call(
            &api.store.lock().unwrap(),
            "memory_remember",
            &json!({ "by": real::ME, "layer": "person", "text": text, "topic": topic }),
        )
        .unwrap();
    }
    let m = cx
        .update(|cx| {
            state::ensure(cx);
            cx.global_mut::<Ui>().memory_stale();
            cx.global_mut::<Ui>().memory()
        })
        .expect("the person's notes");
    let texts = |q: &str| {
        let mut t: Vec<String> = found(m.clone(), q).notes.iter().map(|n| n.text.to_string()).collect();
        t.sort();
        t
    };
    assert_eq!(texts("").len(), 3, "no words, every note");
    assert_eq!(texts("launch"), ["Launch is on March 3", "Ship notes go to Ana"], "by text and by topic");
    assert_eq!(texts("launch ana"), ["Ship notes go to Ana"], "every word has to be in the note");
    assert!(texts("zzz").is_empty());
    let lines = found(m.clone(), "short").timeline;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].0.contains("Prefers short answers"), "{lines:?}");
    assert_eq!(found(m.clone(), "").timeline.len(), m.timeline.len(), "no words, the whole timeline");
}

#[gpui::test]
fn memory_lists_the_persons_notes_and_forget_removes_one(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-memory");
    let note = nova_data::sequence_core::memapi::call(
        &api.store.lock().unwrap(),
        "memory_remember",
        &json!({ "by": real::ME, "layer": "person", "text": "Prefers short answers", "topic": "Style" }),
    )
    .unwrap();
    let uid = note["uid"].as_str().unwrap().to_string();
    let m = cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().memory_stale();
        cx.global_mut::<Ui>().memory()
    });
    let m = m.expect("the person's notes");
    assert_eq!(m.notes.len(), 1);
    assert_eq!((m.notes[0].text.as_ref(), m.notes[0].topic.as_ref(), m.notes[0].when.as_ref()), ("Prefers short answers", "Style", "Now"));
    assert!(m.nodes.iter().any(|n| n.kind == "topic" && n.label.as_ref() == "Style"));
    assert!(m.timeline.iter().any(|(what, _)| what.as_ref() == "Added: Prefers short answers"));

    real::forget(&api, &uid).unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| state::ui(cx).memory.clone()), None, "memory://changed marks the page stale");
    let m = cx.update(|cx| cx.global_mut::<Ui>().memory()).unwrap();
    assert!(m.notes.is_empty(), "the forgotten note is gone");
    assert!(m.timeline.iter().any(|(what, _)| what.as_ref().starts_with("Forgot")));
}

#[gpui::test]
fn skills_are_the_persons_and_their_switch_moves_the_folder(cx: &mut TestAppContext) {
    let _api = boot(cx, "settings-skills");
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    let dir = home.join(".claude").join("skills").join("release-notes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), "---\nname: Release notes\ndescription: From merged PRs\n---\nWrite them.\n").unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let skills = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.skills.clone());
    let s = skills.iter().find(|s| s.dir == "release-notes").expect("the person's skill is listed").clone();
    assert_eq!((s.name.as_ref(), s.line.as_ref(), s.scope_word(), s.enabled), ("Release notes", "From merged PRs", "Yours", true));
    assert!(skills.iter().any(|s| s.scope == "sequence"), "Sequence's own skills are listed too");

    real::skill_set(&home, &s, false).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let off = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.skills.iter().find(|s| s.dir == "release-notes").cloned()).unwrap();
    assert!(!off.enabled, "switched off: no agent reads it");
    assert!(home.join(".claude").join("skills-off").join("release-notes").join("SKILL.md").exists());
}

#[gpui::test]
fn devices_and_sandboxes_show_this_computer_and_the_linked_ones(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-devices");
    let here = nova_kit::platform::this_device();
    let names = |cx: &mut TestAppContext| cx.update(|cx| state::ui(cx).devices().into_iter().map(|d| d.name.to_string()).collect::<Vec<_>>());
    assert_eq!(names(cx), [here], "only this computer: no sample Mac mini or phone");
    // A pilot name of its own: the core's pilots://status change detector is one per process.
    let mut t = api.pilot_create(&Draft { name: "Bea".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    t.device = Some(nova_data::sequence_core::teammates::Device { key: "a".repeat(64), name: "studio".into() });
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    assert_eq!(names(cx), [here, "studio"]);
    let sandboxes = cx.update(|cx| state::ui(cx).sandboxes());
    assert_eq!((sandboxes[0].name.as_ref(), sandboxes[0].action), (here, "Open"));
    assert_eq!((sandboxes[1].name.as_ref(), sandboxes[1].line.as_ref(), sandboxes[1].action), ("studio", "Not connected", "Connect"));
}

#[gpui::test]
fn agent_programs_show_their_version_and_sign_in_from_the_fake_clis(cx: &mut TestAppContext) {
    use nova_scenes::pages::foundations::onboarding::tile_status;
    use nova_scenes::pages::settings::clis::{self, SignIn};
    cx.executor().allow_parking();
    // The repo's fake claude and codex (tests/fixtures/fake-bins): never a real CLI or account.
    let booted = nova_data::testing::boot_fakes("settings-clis");
    let home = booted.paths.home.clone();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());

    let list = clis::probe(&api);
    let kinds: Vec<&str> = list.iter().map(|c| c.kind.as_str()).collect();
    // 738: opencode joined the core's list in ee48b5509 (558); Settings follows the core, each row with its logo.
    // Devin joined in 5841c5f4c: it speaks ACP, uses the Devin.app binary when installed — uninstalled in the fakes.
    // Contract change (review 6, Nov 20): Kiro's CLI and fx joined the core's list, as T3 Code runs them.
    // Contract change (review 12, Nov 24): Gemini CLI is listed nowhere (Antigravity is Google's entry); the registry keeps
    // it to run, and the list is the core's shown providers.
    assert_eq!(kinds, ["claude", "codex", "grok", "cursor", "opencode", "antigravity", "devin", "kiro", "fx", "pi"], "every agent program Sequence shows, in the core's order");
    let reg = nova_data::sequence_core::providers::registry();
    assert!(reg.providers.iter().any(|p| p.id == "gemini"), "control: the core still runs Gemini CLI");
    let core: Vec<&str> = reg.providers.iter().map(|p| p.id.as_str()).filter(|id| nova_data::sequence_core::providers::shown(id)).collect();
    assert_eq!(kinds, core, "the same list as the core's shown providers");
    for c in &list {
        assert!(nova_kit::logos::key(&c.kind).is_some(), "{} draws no logo on its Settings row", c.kind);
    }
    let claude = &list[0];
    assert_eq!(
        (
            claude.installed(),
            claude.version.as_deref(),
            claude.sign_in
        ),
        (true, Some("2.1.296"), SignIn::SignedOut)
    );
    // No Sequence account: the CLI's own default home, with the home named (USERPROFILE on Windows, as
    // `Live::account_for` names it) so a test boot never leaks the real person's sign-in into the probe, run from the
    // person's home folder.
    assert_eq!(
        claude.env,
        [((if cfg!(windows) { "USERPROFILE" } else { "HOME" }).into(), home.display().to_string())],
        "{:?}",
        claude.env
    );
    assert_eq!(claude.cwd.as_deref(), Some(home.as_path()));
    assert_eq!((list[1].version.as_deref(), list[1].sign_in), (Some("0.162.1"), SignIn::SignedOut));
    let grok = list.iter().find(|c| c.kind == "grok").expect("grok's row");
    assert_eq!((grok.installed(), grok.status()), (false, "Not installed"));
    assert_eq!(clis::login_args("claude"), ["auth", "login"], "Connect runs the CLI's own sign-in");

    // The CLI's own status command says signed in once its login exists (the fake's marker, in the folder it runs
    // from, stands for it).
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".signed-in"), "").unwrap();
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/.signed-in"), "").unwrap();
    let list = clis::probe(&api);
    assert_eq!(list[0].sign_in, SignIn::SignedIn);
    assert_eq!(list[0].status(), "Signed in");
    assert_eq!(tile_status("Claude", &list, false), "Signed in");
    // Contract change (provider probe, slice C): Codex's `account/read` names the account by its email, and a tile shows
    // an address where it has one.
    assert_eq!(tile_status("OpenAI", &list, false), "dev@example.com", "the fake codex reads the same marker");
    assert_eq!(tile_status("Google", &list, false), "Not installed", "Google's tile is Antigravity's, not installed in the fakes");

    // Launch itself checks nothing. A person-asked check of Claude files only Claude, off the foreground, and redraws
    // when it is done.
    let e = cx
        .update(clis::clis)
        .expect("the running app's agent programs");
    assert!(
        !cx.update(|cx| e.read(cx).checked),
        "launch started no check"
    );
    cx.update(|cx| clis::refresh_one("claude", cx));
    settle(cx, |cx| e.read(cx).checked);
    let kinds: Vec<String> = api
        .provider_status()
        .into_iter()
        .map(|r| r.provider)
        .collect();
    assert_eq!(kinds, ["claude"], "only the asked provider was checked");
    assert!(cx.update(|cx| e
        .read(cx)
        .list
        .iter()
        .any(|c| c.kind == "claude" && c.installed())));
}

/// cli-versions-1: an agent's header shows "v<version>" after its name, the warning pill "Update to <minimum>" (which
/// copies the CLI's own update command) when it is below the supported version, and nothing when it is unknown.
#[gpui::test]
fn agent_headers_show_the_version_the_update_pill_or_nothing(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::clis::{self, version_badge, VersionBadge};
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("settings-cli-versions");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let list = clis::probe(&api);
    // The fake claude answers 2.1.296: at or above the supported 2.1.0.
    assert_eq!(version_badge(&list[0]), VersionBadge::Version("v2.1.296".into()));
    let mut old = list[0].clone();
    old.version = Some("2.0.3".into());
    assert_eq!(version_badge(&old), VersionBadge::Update { label: "Update to 2.1.0".into(), command: "claude update".into() });
    let mut mute = list[1].clone();
    mute.version = None;
    assert!(mute.installed());
    assert_eq!(version_badge(&mute), VersionBadge::Nothing);
    assert_eq!(version_badge(&list[2]), VersionBadge::Nothing, "not installed: no version");
}

/// A person-asked check after Codex's own sign-in sees it and names the account. Contract change (provider probe,
/// slice C): the sign-in comes from `account/read`, so the row names the account's email rather than the login method
/// ("ChatGPT") `codex login status` printed.
#[gpui::test]
fn a_person_asked_check_sees_the_sign_in_and_names_the_account(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::clis::{self, SignIn};
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("settings-connect");
    let home = booted.paths.home.clone();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    let e = cx
        .update(clis::clis)
        .expect("the running app's agent programs");
    // The fake codex's sign-in marker, as `codex login` leaves it.
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".signed-in"), "").unwrap();
    cx.update(|cx| clis::refresh_one("codex", cx));
    settle(cx, |cx| e.read(cx).checked);
    let codex = cx
        .update(|cx| e.read(cx).list.iter().find(|c| c.kind == "codex").cloned())
        .unwrap();
    assert_eq!(
        (codex.sign_in, codex.account.as_deref()),
        (SignIn::SignedIn, Some("dev@example.com")),
        "account/read names the account"
    );
}

#[gpui::test]
fn the_palette_searches_the_persons_threads_pilots_settings_and_messages(cx: &mut TestAppContext) {
    use nova_scenes::pages::foundations::data::Act;
    use nova_scenes::pages::foundations::palette::{Mode, Palette};
    use nova_shell::Route;
    let api = boot(cx, "settings-palette");
    let t = api.create_thread("Signup page".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().add_message(t, "user", "text", "Ship the signup form on Friday").unwrap();
    api.pilot_create(&Draft { name: "Cleo".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    let texts = |p: &Palette| p.rows().iter().map(|r| format!("{}: {}", r.group, r.text)).collect::<Vec<_>>();

    // Empty: the app's actions, the person's first chat and pilot, the pinned settings; no sample channel.
    let p = Palette::new(Mode::Commands, "", false);
    let rows = texts(&p);
    assert!(rows.contains(&"Chats: Signup page".to_string()) && rows.contains(&"Chats: Cleo".to_string()), "{rows:?}");
    assert!(rows.contains(&"Settings: Computers".to_string()));
    assert!(!rows.iter().any(|r| r.contains("site-launch")), "no sample chats on the person's data: {rows:?}");

    // Typing finds the thread by name and the message through the store's search.
    let p = Palette::new(Mode::Search, "signup", false);
    let rows = p.rows();
    let chat = rows.iter().find(|r| r.group == "Chats").expect("the thread by name");
    assert_eq!(chat.act, Act::Go(Route::Channel(format!("t{t}").into())));
    let msg = rows.iter().find(|r| r.group == "Messages").expect("the message the store indexed");
    assert!(msg.text.contains("signup form"), "{}", msg.text);
    assert_eq!(msg.act, Act::Go(Route::Channel(format!("t{t}").into())));
    // Settings pages and pilots by name.
    // Contract change (owner: "I want people to manage it I think for home, you know we have Home docs usage one of
    // those should be memory"): Memory is a view of Home, found by name among the pages, and it opens there; it was a
    // Settings page beside Pilots.
    let found = texts(&Palette::new(Mode::Search, "memo", false));
    assert!(found.contains(&"Pages: Memory".to_string()) && !found.contains(&"Settings: Memory".to_string()), "{found:?}");
    let memory = Palette::new(Mode::Search, "memo", false).rows().into_iter().find(|r| r.text.as_ref() == "Memory").unwrap();
    assert_eq!(memory.act, Act::Go(nova_shell::sidebar::memory()));
    // Contract change (the coordinator: "Anything that deep-linked to the Browser settings page (the chat card, palette,
    // menu_anchor's page list) now opens Tools > Browser"): Browser left the rail and is still found by name, as Tools'
    // sub-page.
    let browser = Palette::new(Mode::Search, "browser", false).rows().into_iter().find(|r| r.group == "Settings" && r.text.as_ref() == "Browser").expect("Browser by name");
    assert_eq!(browser.act, Act::Go(Route::SettingsPage("tools/browser".into())));
    let cleo = Palette::new(Mode::Search, "cleo", false).rows().into_iter().find(|r| r.text.as_ref() == "Cleo").unwrap();
    assert!(matches!(cleo.act, Act::Go(Route::Dm(_))));
    assert!(Palette::new(Mode::Search, "zzzz", false).rows().is_empty());
}

#[gpui::test]
fn notifications_come_from_the_store_and_mark_read_there(cx: &mut TestAppContext) {
    use nova_scenes::pages::foundations::notifications;
    let api = boot(cx, "settings-notes");
    let t = api.create_thread("Weekly report".into(), "claude".into(), None, None, None).unwrap();
    let ev = serde_json::from_value(json!({ "type": "error", "message": "rate limited" })).unwrap();
    api.store.lock().unwrap().record_event(t, "claude", "r1", &ev).unwrap();
    let notes = cx.update(notifications::store);
    let (titles, unread) = cx.update(|cx| {
        let n = notes.read(cx);
        (n.notes.iter().map(|n| n.title.to_string()).collect::<Vec<_>>(), n.unread())
    });
    assert_eq!((titles, unread), (vec!["Weekly report failed".to_string()], 1), "no sample notifications");

    // A new one reaches the open list through notifications://new.
    let t2 = api.create_thread("Release notes".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().record_event(t2, "claude", "r2", &ev).unwrap();
    settle(cx, |cx| notes.read(cx).notes.len() == 2);
    assert_eq!(cx.update(|cx| notes.read(cx).notes[0].title.to_string()), "Release notes failed", "newest first");

    // Opening one marks it read in the store; Mark all read marks the rest.
    cx.update(|cx| notes.update(cx, |n, _| n.open(0)));
    let unread = |api: &Api| real::settings(api, "notifications_list", json!({})).unwrap()["unread"].as_u64();
    assert_eq!(unread(&api), Some(1));
    cx.update(|cx| notes.update(cx, |n, _| n.mark_all_read()));
    assert_eq!(unread(&api), Some(0));
    settle(cx, |cx| notes.read(cx).unread() == 0);
}

#[gpui::test]
fn usage_reads_the_usage_store_and_says_so_when_there_is_none(cx: &mut TestAppContext) {
    let _api = boot(cx, "settings-usage");
    // A fresh data folder has no usage.db: the page shows its empty state, never the sample's numbers.
    let view = cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().usage()
    });
    assert_eq!(view, None);
    assert_eq!(cx.update(|cx| state::ui(cx).usage.clone()), Some(None), "read once until something changes");
}

/// T73 (owner: "plus file doesn't work, open with editors doesn't work"): on Rules, "+ File" writes the rules file the
/// person's project lacks and lists it; Open in editor hands that file's path to the system's editor.
#[gpui::test]
fn rules_add_a_file_and_open_it_in_the_editor(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-rules");
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    let dir = home.join("rules-proj");
    std::fs::create_dir_all(&dir).unwrap();
    api.store.lock().unwrap().add_project("rules-proj", "rules-proj", &dir.to_string_lossy()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    assert!(cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.rules.is_empty()), "no rules files yet");
    cx.update(|cx| cx.set_global(real::Opened::default()));
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/rules".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    let add = vcx.debug_bounds("add-rule-file").expect("+ File drawn");
    vcx.simulate_click(add.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    let rules = vcx.update(|_, cx| state::ui(cx).real.as_ref().unwrap().lists.rules.clone());
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_eq!(rules[0].file.as_ref(), "AGENTS.md");
    assert!(dir.join("AGENTS.md").is_file(), "the row is a file on disk");
    let open = vcx.debug_bounds("open-in-editor").expect("Open in editor drawn");
    vcx.simulate_click(open.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| cx.global::<real::Opened>().0.clone()), [dir.join("AGENTS.md")], "the editor gets the file's path");
}

/// T79 (owner: "doesn't tell you where it's importing from ... what's loading"): Import lists the files it reads, each
/// found or not, and shows a "Reading Claude Code: 1 of 4" line while it runs. The import itself is not run here: the
/// core reads the person's real home (`user_home`), never a test's.
#[gpui::test]
fn import_lists_its_sources_and_shows_its_progress(cx: &mut TestAppContext) {
    let _api = boot(cx, "settings-import");
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    std::fs::write(home.join(".cursor").join("mcp.json"), "{\"mcpServers\":{}}").unwrap();
    cx.update(state::ensure);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("import".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("import-source-cursor-found").is_some(), "the fake Cursor file is found");
    assert!(vcx.debug_bounds("import-source-codex-missing").is_some() || vcx.debug_bounds("import-source-codex-found").is_some(), "Codex is listed");
    assert!(vcx.debug_bounds("import-line").is_none());
    let sources = real::import_sources(&home);
    assert_eq!(sources.iter().map(|s| s.label).collect::<Vec<_>>(), ["Claude Code", "Codex", "Cursor"]);
    assert_eq!(real::reading("Claude Code", 1, 4), "Reading Claude Code: 1 of 4");
    vcx.update(|_, cx| state::show_import_line(real::reading("Claude Code", 1, 4), cx));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("import-line").is_some(), "the progress line shows while it runs");
    assert_eq!(vcx.update(|_, cx| state::ui(cx).import_line.clone()).as_deref(), Some("Reading Claude Code: 1 of 4"));
}

/// 836 (owner: "import all session history"): Import counts each agent's past sessions on this computer, read from
/// Claude Code's and Codex's transcript folders in the throwaway home (fake fixtures, never the person's). The History
/// card says so ("2 sessions"); the first New thread's offer is still by each agent's setup, not by sessions alone.
/// No file is opened to count, and the count runs off the UI thread.
#[gpui::test]
fn import_counts_each_agents_past_sessions(cx: &mut TestAppContext) {
    let _api = boot(cx, "settings-sessions");
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sessions");
    let put = |rel: String, fixture: &str| {
        let p = home.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::copy(fixtures.join(fixture), p).unwrap();
    };
    for id in ["0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f", "1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f"] {
        put(format!(".claude/projects/-Users-sam-app/{id}.jsonl"), "claude-session.jsonl");
    }
    put(".claude/projects/-Users-sam-app/notes.jsonl".into(), "claude-session.jsonl");
    put(".codex/sessions/2026/03/05/rollout-2026-03-05T09-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl".into(), "codex-rollout.jsonl");
    cx.update(state::ensure);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("import".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    // 868: the throwaway home's folders are handed in, so both halves run whatever `$CODEX_HOME` or `$CLAUDE_CONFIG_DIR` say.
    let counts = real::session_counts_in(&home, |_| None);
    let count = |id: &str| counts.iter().find(|s| s.0 == id).map(|s| s.2);
    assert_eq!((count("claude"), count("codex"), count("cursor")), (Some(2), Some(1), None), "a session is a transcript by its own name only");
    let swap = |a| Some(home.join(if a == nova_data::sequence_core::setup_import::Source::Claude { ".codex" } else { ".claude" }));
    let moved = real::session_counts_in(&home, swap);
    assert!(moved.is_empty(), "a folder the environment names is read in place of the home's: {moved:?}");
    // The page reads the person's environment, so it draws a row for each agent with sessions in the folders named there.
    let drawn = real::session_counts(&home);
    let has = |id: &str| drawn.iter().any(|s| s.0 == id);
    assert_eq!(vcx.debug_bounds("history-claude-count").is_some(), has("claude"), "the History card counts Claude Code's sessions");
    // Changed contract (836 wiring): Import everything brings the sessions in, so the row no longer says they come later.
    assert!(vcx.debug_bounds("history-claude-later").is_none() && vcx.debug_bounds("history-claude-imported").is_none(), "the row says only the count before an import");
    assert_eq!(vcx.debug_bounds("history-codex-count").is_some(), has("codex"), "and Codex's");
    assert!(vcx.debug_bounds("history-cursor-count").is_none(), "no row for an agent with none");
    // Contract change (Max's rule, walk r6: "People aren't stupid... minimal friction"; drop "Nothing to import yet"):
    // with no sessions found there is no History card at all.
    assert!(vcx.debug_bounds("history-none").is_none(), "no empty line");
    assert_eq!(vcx.debug_bounds("table-History and import-top").is_some(), !drawn.is_empty(), "the card only with sessions");
    let offer = vcx.update(|_, cx| nova_scenes::pages::settings::importable(cx));
    assert!(offer.is_empty(), "sessions alone are not offered on the first New thread: {offer:?}");
}

/// T78 (owner: "browse plugins doesn't work. No plugins at all"): the core has no plugin catalog, so on the person's
/// data the page says so. Changed contract (1038, walk Nov 12: "Plugins, browse plugins. Nothing's clear at all"): no
/// disabled Browse; the empty state says what a plugin is and how to add one today.
#[gpui::test]
fn plugins_say_there_is_no_catalog_and_how_to_add_one(cx: &mut TestAppContext) {
    let _api = boot(cx, "settings-plugins");
    cx.update(state::ensure);
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Win));
    vcx.run_until_parked();
    // Contract change (Max's rule, walk r6: "People aren't stupid... minimal friction"; drop "No plugins installed
    // yet" and the line explaining plugins): with none installed the page is the way to add one.
    assert!(vcx.debug_bounds("no-plugin-catalog").is_none() && vcx.debug_bounds("plugins-how").is_none(), "no empty state");
    assert!(vcx.debug_bounds("browse-plugins-off").is_none() && vcx.debug_bounds("browse-plugins").is_none(), "no dead Browse button");
    assert!(vcx.debug_bounds("plugin-add").is_some(), "the way to add one");
}

/// 1037 (owner: "provider training my data, why is that even something we're handling?"): Privacy has no training
/// switch, says in visible words how sync works, and a store saved before (its privacy document still carrying
/// `provider_training` and `sync_chats`) loads without error, the old keys ignored by the page and, since 1107, dropped
/// by the core.
/// PR 1106 review: `sync_chats` never switched anything (only memory notes sync, between paired computers, whenever
/// the peer node runs), so Privacy has no sync switch, says "not chats", names Devices, and claims no cloud.
#[gpui::test]
fn privacy_has_no_training_switch_and_says_how_sync_works(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-privacy-1037");
    real::settings(&api, "privacy_set", json!({ "provider_training": true, "sync_chats": true })).unwrap();
    assert!(real::settings(&api, "privacy_get", json!({})).unwrap().get("provider_training").is_none(), "the old key is accepted and dropped (1107)");
    cx.update(state::ensure);
    cx.run_until_parked();
    let store = cx.update(|cx| state::ui(cx).store.clone());
    assert!(!store.keys().iter().any(|k| k == "sync_chats"), "the page keeps no sync switch (it never switched anything)");
    assert!(!store.keys().iter().any(|k| k == "train"), "no training setting is kept");

    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("privacy".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("p-sync").is_some(), "Privacy draws the sync row");
    let right = vcx.debug_bounds("p-sync-right").map_or(gpui::px(0.), |b| b.size.width);
    assert_eq!(right, gpui::px(0.), "the sync row has no switch: nothing is drawn on its right");
    assert!(vcx.debug_bounds("info-card:Model providers").is_some(), "the info cards are drawn (control)");
    assert!(vcx.debug_bounds("info-card:Our cloud").is_none(), "there is no cloud, so no cloud card");
    assert!(vcx.debug_bounds("p-train").is_none(), "Privacy draws no training switch");
    let said = vcx.debug_bounds("p-sync-detail").expect("the sync row says how sync works in visible words");
    assert!(said.size.width > gpui::px(0.) && said.size.height > gpui::px(0.), "the words are drawn: {said:?}");
    let title = vcx.debug_bounds("p-sync").expect("the sync block");
    // Contract change (coordinator on the after shots, Max's rule, walk r6: "tighten the three 'Where your data goes'
    // lines to one short phrase each"): one line, not a wrapped paragraph.
    assert!(said.size.height < gpui::px(30.), "one line: {said:?} in {title:?}");
    // Owner, walk Nov 29 16:22, shot 30 (Security: "more flaws"): the sync block sat at the card's edge with no glyph
    // and its words ran past the card. It is a row like the two above it: its words start where theirs do and end
    // inside the card's padding.
    let above = vcx.debug_bounds("info-card:Model providers-title").expect("the providers row's title");
    let sync_title = vcx.debug_bounds("p-sync-title").expect("the sync row's title");
    assert!((sync_title.left() - above.left()).abs() <= gpui::px(1.), "the sync words line up with the rows above: {sync_title:?} vs {above:?}");
    assert!((said.left() - above.left()).abs() <= gpui::px(1.), "and so does its paragraph: {said:?}");
    assert!(vcx.debug_bounds("p-sync-lead").is_some(), "the sync row leads with its glyph like the rows above");
    assert!(said.right() <= title.right() - gpui::px(15.), "the paragraph ends inside the card's padding: {said:?} in {title:?}");
    let note = nova_scenes::pages::settings::SYNC_NOTE;
    assert!(note.contains("encrypted") && !note.to_lowercase().contains("train"), "{note}");
    // The short phrase still says what syncs (notes, so not chats) and keeps no cloud in it.
    assert!(note.starts_with("Notes only") && !note.to_lowercase().contains("cloud"), "{note}");
    // Max's rule (walk r6: "minimal friction"): one short phrase like the rows above it, no full stop, no second clause.
    assert!(!note.contains('.') && note.split_whitespace().count() <= 5, "one short phrase: {note}");
    assert!(real::settings(&api, "privacy_get", json!({})).unwrap().get("sync_chats").is_none(), "the core drops the old key (1107); the page never writes it");
}

/// #1042: the Pilot's spend limit offers Custom beside the presets; Custom (picked from the menu) opens a dollar amount
/// in place of the menu, Cancel returns to the menu unsaved, a typed amount saves to the same field and shows, and an unreadable one is refused without clearing the limit.
#[gpui::test]
fn a_pilots_custom_spend_limit_opens_an_amount_and_saves(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-pilot-custom-spend");
    api.pilot_defaults_set(&serde_json::from_value(json!({ "agent": "claude" })).unwrap()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let presets = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.presets.clone());
    let id = real::hire_from(&api, presets.iter().find(|p| p.id == "scout"), &nova_kit::marks::MarkSpec::from_seed(3)).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    // The Pilot page shows one part at a time (owner, Nov 19): the spend limit is under "How it runs".
    cx.update(|cx| nova_scenes::pages::settings::pilots::show_detail_tab(1, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("pilots/scout".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("cap-spend-custom").is_none(), "the presets menu, no amount, until Custom is picked");
    let cap = |api: &Api| api.store.lock().unwrap().teammate(&id).unwrap().unwrap().pilot.spend_cap_month_usd;
    let before = cap(&api);
    pick(vcx, "cap-spend-menu", 4);
    assert!(vcx.debug_bounds("cap-spend-custom").is_some(), "Custom shows the dollar amount and Save");
    click(vcx, "cap-spend-cancel");
    assert!(vcx.debug_bounds("cap-spend-custom").is_none() && vcx.debug_bounds("cap-spend-menu").is_some(), "Cancel returns to the menu");
    assert_eq!(cap(&api), before, "Cancel saves nothing: the previous choice stays");
    pick(vcx, "cap-spend-menu", 4);
    assert!(vcx.debug_bounds("cap-spend-custom").is_some(), "Custom opens the amount again");

    let lists = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.clone());
    real::custom_spend(&api, &lists, &id, "$75.5").unwrap();
    assert_eq!(cap(&api), Some(75.5));
    assert_eq!(real::custom_spend(&api, &lists, &id, "lots").unwrap_err(), "Type the limit in dollars, like 75.");
    assert_eq!(real::custom_spend(&api, &lists, &id, "0").unwrap_err(), "Type the limit in dollars, like 75.");
    assert_eq!(cap(&api), Some(75.5), "a refused amount leaves the limit as it was");
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let d = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.details.iter().find(|d| d.id == id).cloned()).unwrap();
    assert_eq!(d.spend.as_ref(), "$75.50 a month", "the custom amount shows on the row");
}

/// Clicks the element drawn at `selector` (it must be inside the window).
fn click(vcx: &mut gpui::VisualTestContext, selector: &'static str) {
    let b = vcx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    let view = vcx.update(|window, _| window.viewport_size());
    let c = b.center();
    assert!(c.x >= gpui::px(0.) && c.y >= gpui::px(0.) && c.x < view.width && c.y < view.height, "{selector} is inside the window: its centre {c:?}, the window {view:?}");
    vcx.simulate_click(c, gpui::Modifiers::none());
    vcx.run_until_parked();
}

/// Opens the menu of the choice `selector` and picks its option `n`.
fn pick(vcx: &mut gpui::VisualTestContext, selector: &'static str, n: usize) {
    click(vcx, selector);
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let id = vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
    let opt: &'static str = Box::leak(format!("{id}-opt{n}").into_boxed_str());
    click(vcx, opt);
}

/// Tools' switch is for every agent: on reaches an agent a person picks (an ACP one, not three by name), and off turns
/// an imported server off for each agent its import named.
#[gpui::test]
fn the_tools_switch_is_for_every_agent(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind};
    let api = boot(cx, "settings-tools-every-agent");
    let d = cx_::Draft { name: "Notes".into(), kind: Kind::Http, url: "https://mcp.example.test/mcp".into(), ..Default::default() };
    let id = cx_::add(&api.store.lock().unwrap(), &cx_::MemSecrets::default(), &d, &[]).unwrap().id;
    let on_for = |agent: &str| cx_::enabled_for(&api.store.lock().unwrap().connector(&id).unwrap().unwrap(), agent, None, 0);
    real::attach(&api, &id, true).unwrap();
    assert!(on_for("claude") && on_for("opencode") && on_for("devin"));
    real::attach(&api, &id, false).unwrap();
    // As an import leaves it: on for the agents it named.
    api.connector_set(id.clone(), "opencode".into(), Some(true)).unwrap();
    assert!(on_for("opencode"), "control: the import's agent is on");
    real::attach(&api, &id, false).unwrap();
    assert!(!on_for("opencode") && !on_for("claude"));
}

/// #1051 slice 4: a tool's grant row on 614b draws one pill per scope, read only for a new tool; a pill click turns
/// that scope on or off in the store (`connector_set_scope`).
#[gpui::test]
fn the_grant_rows_scope_pills_set_the_connectors_scope(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind, Scope};
    let api = boot(cx, "settings-tools-grant");
    let d = cx_::Draft { name: "GitHub".into(), kind: Kind::Http, url: "https://api.githubcopilot.com/mcp/".into(), ..Default::default() };
    let id = cx_::add(&api.store.lock().unwrap(), &cx_::MemSecrets::default(), &d, &[]).unwrap().id;
    real::attach(&api, &id, true).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let grants = |api: &Api| api.store.lock().unwrap().connector(&id).unwrap().map(|c| c.grants);
    let route = nova_shell::Route::SettingsPage(format!("tools/{id}").into());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(route, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("grant-card").is_some() && vcx.debug_bounds("grant-account").is_some(), "the grant row and its account line");
    for s in ["scope-read", "scope-draft", "scope-write", "scope-send"] {
        assert!(vcx.debug_bounds(s).is_some(), "{s} pill");
    }
    assert_eq!(grants(&api), Some(cx_::read_only()), "a new tool is read only");
    // LOW 5: one meta line names the tools each scope covers; LOW 6: no second "What Pilots can do" card.
    assert!(vcx.debug_bounds("grant-scope-tools").is_some(), "the line naming each scope's tools");
    assert!(vcx.debug_bounds("can-0").is_none(), "the GitHub card under Access is gone");
    click(vcx, "scope-send");
    assert_eq!(grants(&api), Some([Scope::Read, Scope::Send].into()), "Send turned on");
    click(vcx, "scope-read");
    assert_eq!(grants(&api), Some([Scope::Send].into()), "Read turned off");
    click(vcx, "scope-send");
    assert_eq!(grants(&api), Some(Default::default()), "the drawn pill follows the store: Send turned off again");
    // Disconnect is clicked in `disconnect_removes_the_connector_and_opens_its_catalogue_revoke_page`.
    assert!(vcx.debug_bounds("grant-disconnect").is_some(), "Disconnect on the account line");
}

/// #1051 rule 7: a store that had tools when the read-only flip ran says so once on Tools, one row per tool that
/// opens it, and Got it keeps it gone.
#[gpui::test]
fn tools_say_once_that_tools_are_read_only_now(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind, GRANTS_NOTICE_KEY};
    let mut id = String::new();
    let api = boot_seeded(cx, "settings-tools-notice", |s| {
        let d = cx_::Draft { name: "Docs".into(), kind: Kind::Stdio, command: "node".into(), ..Default::default() };
        id = cx_::add(s, &cx_::MemSecrets::default(), &d, &[]).unwrap().id;
    });
    let route = || nova_shell::Route::SettingsPage("tools".into());
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(route(), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("grants-notice").is_some(), "the one-time notice");
    let row: &'static str = Box::leak(format!("grants-notice-tool-{id}").into_boxed_str());
    click(vcx, row);
    assert!(vcx.debug_bounds("grant-card").is_some(), "the notice's row opens that tool");
    vcx.update(|w, cx| nova_scenes::pages::settings::navigate(route(), w, cx));
    vcx.run_until_parked();
    click(vcx, "grants-notice-ok");
    assert!(vcx.debug_bounds("grants-notice").is_none(), "Got it hides it");
    assert_eq!(api.store.lock().unwrap().kv(GRANTS_NOTICE_KEY).unwrap().as_deref(), Some("1"), "kept, so it never comes back");
}

/// #1051 LOW 3: a store with no tools when the flip ran never sees "Your tools are read only now": a tool added later
/// was read only from the start.
#[gpui::test]
fn a_fresh_store_never_sees_the_read_only_notice(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind};
    let api = boot(cx, "settings-tools-fresh-notice");
    let d = cx_::Draft { name: "Docs".into(), kind: Kind::Stdio, command: "node".into(), ..Default::default() };
    cx_::add(&api.store.lock().unwrap(), &cx_::MemSecrets::default(), &d, &[]).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("grants-notice").is_none(), "a fresh store had nothing to turn read only");
}

/// Walk round 2: a store with no tools showed the Connectors list, then "No tools yet" under it, as if there were
/// nothing to add. The list is what there is to add: the empty state is only for a page with no list either.
#[gpui::test]
fn tools_never_says_no_tools_under_the_connector_list(cx: &mut TestAppContext) {
    boot(cx, "settings-tools-empty-under-list");
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("tools-connectors").is_some(), "the connectors on offer are listed");
    assert!(vcx.debug_bounds("tools-empty").is_none(), "and no \"No tools yet\" follows them");
}

/// #1051 H2: Disconnect on 614b removes the connector by its own id, drops its Always allow (saved and in the hub),
/// opens the catalogue entry's revoke page only once it is gone, and goes back to Tools. A hand-added server named
/// like a catalogue brand opens nothing (LOW 7: the brand is `extra["catalog"]`, never the name's first word).
#[gpui::test]
fn disconnect_removes_the_connector_and_opens_its_catalogue_revoke_page(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind};
    test_vault();
    let api = boot(cx, "settings-tools-disconnect");
    let add = |name: &str, catalog: Option<&str>| {
        let d = cx_::Draft { name: name.into(), kind: Kind::Http, url: "https://mcp.example.test/mcp".into(), ..Default::default() };
        let s = api.store.lock().unwrap();
        let mut c = cx_::add(&s, &cx_::MemSecrets::default(), &d, &[]).unwrap();
        if let Some(k) = catalog {
            c.extra.insert("catalog".into(), json!(k));
            s.put_connector(&c).unwrap();
        }
        c.id
    };
    let drive = add("Google Drive", Some("drive"));
    let mine = add("GitHub Enterprise", None);
    let rule = format!("connector:{drive}");
    api.store.lock().unwrap().add_rule(&rule).unwrap();
    api.hub.add_always(rule.clone());
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let page = |id: &str| nova_shell::Route::SettingsPage(format!("tools/{id}").into());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(page(&drive), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    click(vcx, "grant-disconnect");
    assert!(api.store.lock().unwrap().connector(&drive).unwrap().is_none(), "Disconnect removed nothing");
    assert!(!api.store.lock().unwrap().rules().unwrap().contains(&rule), "its saved Always allow outlived it");
    assert_eq!(api.hub.forget_connector(&drive), 0, "the hub still held its Always allow");
    assert_eq!(vcx.opened_url().as_deref(), Some("https://myaccount.google.com/connections"), "Google's revoke page");
    assert!(vcx.debug_bounds("grant-card").is_none(), "back on Tools");
    // A hand-added server: removed, and no provider page.
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(page(&mine), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let before = vcx.opened_url();
    click(vcx, "grant-disconnect");
    assert!(api.store.lock().unwrap().connector(&mine).unwrap().is_none());
    assert_eq!(vcx.opened_url(), before, "a hand-added server named GitHub opened a provider page");
}

/// #1051 H2: a row already gone when Disconnect is clicked opens no revoke page (nothing was removed here).
#[gpui::test]
fn disconnect_of_a_row_already_gone_opens_nothing(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind};
    test_vault();
    let api = boot(cx, "settings-tools-disconnect-gone");
    let d = cx_::Draft { name: "Slack".into(), kind: Kind::Http, url: "https://mcp.slack.com/mcp".into(), ..Default::default() };
    let mut c = cx_::add(&api.store.lock().unwrap(), &cx_::MemSecrets::default(), &d, &[]).unwrap();
    c.extra.insert("catalog".into(), json!("slack"));
    api.store.lock().unwrap().put_connector(&c).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage(format!("tools/{}", c.id).into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    api.store.lock().unwrap().delete_connector(&c.id).unwrap();
    click(vcx, "grant-disconnect");
    assert_eq!(vcx.opened_url(), None, "a revoke page opened for a row that was already gone");
}

/// #1051 rule 6: "Never ask for sends" is drawn only while Send is on, and its switch calls
/// `connector_set_never_ask_sends`.
#[gpui::test]
fn the_never_ask_for_sends_switch_sets_the_connector(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind};
    let api = boot(cx, "settings-tools-never-ask");
    let d = cx_::Draft { name: "Slack".into(), kind: Kind::Http, url: "https://mcp.slack.com/mcp".into(), ..Default::default() };
    let id = cx_::add(&api.store.lock().unwrap(), &cx_::MemSecrets::default(), &d, &[]).unwrap().id;
    real::attach(&api, &id, true).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let never = |api: &Api| api.store.lock().unwrap().connector(&id).unwrap().unwrap().never_ask_sends;
    let route = nova_shell::Route::SettingsPage(format!("tools/{id}").into());
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(route, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("grant-never-ask").is_none(), "Send off: no switch");
    click(vcx, "scope-send");
    assert!(vcx.debug_bounds("grant-never-ask").is_some(), "Send on: the switch");
    assert!(!never(&api), "sends ask by default");
    click(vcx, "grant-never-ask");
    assert!(never(&api), "the switch turned Never ask on");
    click(vcx, "grant-never-ask");
    assert!(!never(&api), "and off again");
}

/// Live visual apply + interactive `setting` Gen-UI card in chat:
/// - `settings://changed` updates `nova_kit::theme` (mode and text size) live without opening Settings first.
/// - Explicit `app_settings.permission` is honored by `chat::turn::mode`.
/// - A `show {kind: "setting"}` card draws live controls in chat and clicking a toggle persists immediately to core.
#[gpui::test]
fn bot_settings_apply_live_and_setting_card_toggles_in_chat(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-genui-live");
    cx.update(|cx| {
        nova_scenes::pages::settings::live::follow(cx);
        state::ensure(cx);
    });

    // 1. A bot's `settings_change` (via core) switches theme & text_size live on `nova_kit::theme`.
    real::settings(&api, "app_settings_set", json!({ "patch": { "theme": "dark", "text_size": "large", "permission": "ask_first" } })).unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.theme().mode), nova_kit::Mode::Dark, "theme applied live");
    assert_eq!(cx.update(|cx| nova_scenes::chat::turn::mode(cx)), nova_data::sequence_core::approval::Mode::Ask, "permission honored live");

    // 1b. Permission is one synced truth: Settings UI reads the Pilot's change, and a subsequent UI change overrides it cleanly.
    let lists = real::lists(&api, std::path::Path::new("."));
    let loaded = real::store(&api, &lists, nova_scenes::pages::settings::data::Store::fixture());
    assert_eq!(loaded.get(MAIN, "permission"), Val::Text("Ask first".into()), "Settings row reflects Pilot permission change");
    real::write(&api, &lists, &loaded, MAIN, "permission", &Val::Text("Full access".into())).unwrap();
    cx.run_until_parked();
    assert_eq!(real::store(&api, &lists, nova_scenes::pages::settings::data::Store::fixture()).get(MAIN, "permission"), Val::Text("Full access".into()), "Settings row reflects UI permission change");
    assert_eq!(cx.update(|cx| nova_scenes::chat::turn::mode(cx)), nova_data::sequence_core::approval::Mode::Skip, "UI permission change takes effect in runs");

    // 2. Render a `show {kind: "setting"}` card inside a chat thread and toggle `compact_sidebar` inline.
    cx.update(|cx| nova_kit::controls::text_area::bind_keys(cx));
    let (_view, vcx) = cx.add_window_view(|_, cx| {
        let model = nova_scenes::chat::data::dm(
            "Pilot",
            vec![nova_scenes::chat::data::Item::Card {
                kind: "setting".into(),
                data: std::sync::Arc::new(json!({
                    "title": "Workspace preferences",
                    "items": [
                        { "key": "compact_sidebar", "note": "Keep sidebar rows tight" },
                        { "key": "theme", "quote": true },
                        { "key": "permission", "proposed": "read_only" }
                    ]
                })),
            }],
        );
        nova_scenes::chat::ThreadView::new(model, cx)
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("setting-card-0").is_some(), "setting Gen-UI card drew");
    assert!(vcx.debug_bounds("setting-toggle-0-0").is_some(), "boolean toggle drew");
    // The card's header opens the first row's page (Appearance), so a row on that page no longer repeats the link
    // (docs/genui-plan.md slice 2, orchestrator review of 109d); a row from another page (Limits) still names it.
    assert!(vcx.debug_bounds("setting-quote-0-1").is_none(), "a row on the header's page restates no link");
    assert!(vcx.debug_bounds("setting-quote-0-2").is_some(), "a row from another page links to it");

    // Clicking the inline toggle flips `compact_sidebar` to true and saves to core immediately.
    click(vcx, "setting-toggle-0-0");
    let got = real::settings(&api, "app_settings_get", json!({})).unwrap();
    assert_eq!(got["values"]["compact_sidebar"], json!(true), "inline toggle persisted to core");

    // Reset kit globals for sibling tests.
    cx.update(|cx| {
        nova_kit::theme::set_mode(nova_kit::Mode::Light, cx);
        nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx);
    });
}

#[path = "rev1259/settings_real.rs"]
mod rev1259;

/// Voice on the person's data sets up the microphone (and Pointcast on a Mac) and draws none of the sample's picks,
/// which no back end reads (verify pass r1).
#[gpui::test]
fn voice_on_real_data_draws_only_what_works(cx: &mut TestAppContext) {
    boot(cx, "voice-real");
    let (_nova, cx) = cx.add_window_view(|_, _| {
        nova_scenes::Nova::new(nova_shell::Route::SettingsPage("voice".into()), nova_shell::Chrome::Mac)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("v-mic").is_some(), "the microphone row is drawn");
    for sel in ["v-mode", "v-speed", "v-aloud", "v-transcription", "v-language"] {
        assert!(cx.debug_bounds(sel).is_none(), "{sel} is a pick nothing reads");
    }
}

/// Scalar settings saves deduplicate their own `settings://changed` echo (one generation bump, zero list reloads,
/// preserved memory cache), while external writes still propagate live; swapping tabs inside the Settings sheet
/// updates only the overlay layer without re-rendering the main page behind it.
#[gpui::test]
fn scalar_save_skips_echo_and_sheet_tab_switch_keeps_main_cached(cx: &mut TestAppContext) {
    let api = boot(cx, "scalar-echo-and-sheet");
    cx.update(|cx| {
        nova_scenes::pages::settings::live::follow(cx);
        state::ensure(cx);
    });
    cx.run_until_parked();
    let gen0 = cx.update(|cx| state::ui(cx).store.generation);
    let reloads0 = state::reloads();
    assert_eq!(cx.update(|cx| state::save(MAIN, "theme", Val::Text("Dark".into()), cx)), None);
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| state::ui(cx).store.generation), gen0, "plain visual save updates in place without reloading values on echo");
    assert_eq!(state::reloads(), reloads0, "local scalar save triggers zero full list reloads");

    // External writes still arrive through settings://changed.
    real::settings(&api, "app_settings_set", json!({ "patch": { "text_size": "large" } })).unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| state::ui(cx).store.get(MAIN, "text_size").text().to_string()), "Large");

    // Switching pages inside the open Settings sheet leaves the main page column cached.
    let (nova, vcx) = cx.add_window_view(|_, _| {
        let mut n = nova_scenes::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac);
        n.settings_sheet = true;
        n
    });
    vcx.run_until_parked();
    vcx.update(|w, cx| {
        nova.update(cx, |n, cx| n.go_to(nova_shell::Route::SettingsPage("general".into()), w, cx));
    });
    vcx.run_until_parked();
    let renders_before = nova_scenes::page_renders();
    vcx.update(|w, cx| {
        nova.update(cx, |n, cx| n.go_to(nova_shell::Route::SettingsPage("privacy".into()), w, cx));
    });
    vcx.run_until_parked();
    assert_eq!(nova_scenes::page_renders(), renders_before, "switching Settings sheet subpages must not re-render the main page behind it");
    vcx.update(|_, cx| {
        nova_kit::theme::set_mode(nova_kit::Mode::Light, cx);
        nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx);
    });
}
