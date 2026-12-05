//! The Details pane on the person's data. Rename in place with the creation's name check,
//! Delete after one confirm (and never on a double-click), the Sub-threads block listing the threads a Pilot opened,
//! and one name for a Pilot's autonomy on every surface. Fake data only: a temp profile, no provider.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_data::Api;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
    }
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    // A pane slides and a dialog fades (round 2, lane M): wait out the motion the click started.
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
}

/// A Pilot named Ada on a temp profile: (api, its id, its DM's thread).
fn setup(cx: &mut TestAppContext, tag: &str) -> (Arc<Api>, String, i64) {
    let api = boot(cx, tag);
    let made = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    let dm = api.teammate_dm(made.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    (api, made.id, dm)
}

/// Opens Ada's DM and its Details pane.
fn show(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    draw(vcx);
    click(vcx, "dm-title");
    assert!(vcx.debug_bounds("details-pane").is_some(), "Details is open");
}

fn pilot_names(api: &Api) -> Vec<String> {
    api.teammates_list(None).unwrap().into_iter().map(|t| t.name).collect()
}

/// Item 7: the name is pressed and becomes a field; a name the creation talk would refuse stays in the field with one
/// plain sentence; Escape leaves it as it was; Enter saves a good one.
#[gpui::test]
fn the_name_renames_in_place_with_the_creation_check(cx: &mut TestAppContext) {
    let (api, id, _dm) = setup(cx, "walk-pilots-rename");
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac));
    show(cx);
    assert!(cx.debug_bounds("details-name-field").is_none(), "at rest it is a pill");
    click(cx, "details-name");
    assert!(cx.debug_bounds("details-name-field").is_some(), "pressing the name opens the field in place");
    cx.simulate_input("Ass@stant");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert!(cx.debug_bounds("details-name-problem").is_some(), "a refused name says why, under the field");
    assert!(cx.debug_bounds("details-name-field").is_some(), "and stays in the field");
    assert_eq!(pilot_names(&api), ["Ada"], "nothing was saved");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert!(cx.debug_bounds("details-name-field").is_none() && cx.debug_bounds("details-name-problem").is_none(), "Escape leaves it");
    click(cx, "details-name");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("Ada #2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    cx.run_until_parked();
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert_eq!(pilot_names(&api), ["Ada #2"], "a good name saves, # included");
    assert!(cx.debug_bounds("details-name-field").is_none(), "and the pill comes back");
}

/// Item 8: Delete is the pane's last row, asks once, and goes through the sidebar's own path; a double-click on the
/// name deletes nothing.
#[gpui::test]
fn delete_asks_once_and_a_double_click_deletes_nothing(cx: &mut TestAppContext) {
    let (api, id, _dm) = setup(cx, "walk-pilots-delete");
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac));
    show(cx);
    let name = cx.debug_bounds("details-name").expect("the name");
    cx.simulate_click(name.center(), Modifiers::none());
    cx.simulate_click(name.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("sidebar-remove-pilot-ok").is_none(), "no confirm from a double-click");
    assert_eq!(pilot_names(&api), ["Ada"], "and nothing deleted");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click(cx, "details-delete");
    assert!(cx.debug_bounds("sidebar-remove-pilot-ok").is_some(), "Delete asks first");
    assert_eq!(pilot_names(&api), ["Ada"], "asking deletes nothing");
    click(cx, "sidebar-remove-pilot-ok");
    assert!(pilot_names(&api).is_empty(), "the confirm deletes it");
    let route = cx.update(|_, cx| nova.read(cx).route.clone());
    assert_eq!(route, Route::NewThread, "and the screen that showed it moves to New thread");
}

/// Item 9: the block is "Sub-threads" and lists the threads the Pilot opened, one row each, and a row opens its thread.
#[gpui::test]
fn sub_threads_lists_the_threads_the_pilot_opened_and_each_opens(cx: &mut TestAppContext) {
    use nova_scenes::chat::details::SUBAGENTS;
    assert_eq!(SUBAGENTS, "Sub-threads");
    let (api, id, dm) = setup(cx, "walk-pilots-subthreads");
    let child = api.store.lock().unwrap().create_thread("Fix the footer", "claude", Some(dm)).unwrap();
    api.store.lock().unwrap().create_thread("Somebody else's", "claude", None).unwrap();
    let key = format!("dm:{id}");
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac));
    show(cx);
    let view = cx.update(|_, cx| nova_scenes::chat::thread(&key, cx));
    let rows = cx.update(|_, cx| view.read(cx).details_subthreads.clone());
    assert_eq!(rows.iter().map(|r| (r.title.to_string(), r.thread)).collect::<Vec<_>>(), [("Fix the footer".to_string(), Some(child))], "only its own child thread");
    let sel: &'static str = Box::leak(format!("details-session-{}", rows[0].ix).into_boxed_str());
    click(cx, sel);
    let at = cx.update(|_, cx| nova.read(cx).route.clone());
    assert_eq!(at, Route::Thread(nova_scenes::real::thread_key(dm).into(), nova_scenes::real::thread_key(child).into()), "the row opens the thread");
}

/// Item 9 (live): a `thread://child` pulse for this Pilot's side thread shows its state and last step on the row at once, and
/// a pulse for somebody else's parent changes nothing. The row's title and the click to open it stay.
#[gpui::test]
fn a_child_pulse_shows_the_threads_state_and_last_step_on_its_row(cx: &mut TestAppContext) {
    let (api, id, dm) = setup(cx, "walk-pilots-child-pulse");
    let child = api.store.lock().unwrap().create_thread("Fix the footer", "claude", Some(dm)).unwrap();
    let key = format!("dm:{id}");
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac));
    show(cx);
    let view = cx.update(|_, cx| nova_scenes::chat::thread(&key, cx));
    let pulse = |cx: &mut VisualTestContext, parent: i64, state: &str, label: &str| {
        cx.update(|_, cx| {
            nova_data::bus(cx).unwrap().update(cx, |_, cx| {
                cx.emit(nova_data::AppEvent {
                    topic: "thread://child".into(),
                    payload: serde_json::json!({"parent": parent, "thread_id": child, "state": state, "step": {"kind": "tool", "label": label, "target": null}}),
                });
            });
        });
        cx.run_until_parked();
        draw(cx);
    };
    pulse(cx, dm + 1000, "running", "Not mine");
    assert!(cx.update(|_, cx| view.read(cx).details_live.is_empty()), "another parent's pulse is not ours");
    pulse(cx, dm, "running", "Editing footer.rs");
    let (status, step) = cx.update(|_, cx| view.read(cx).details_live[&child].clone());
    assert_eq!((status, step.as_deref()), (nova_shell::SessionStatus::Working, Some("Editing footer.rs")));
    pulse(cx, dm, "waiting", "Asks: delete the old footer?");
    let (status, step) = cx.update(|_, cx| view.read(cx).details_live[&child].clone());
    assert_eq!((status, step.as_deref()), (nova_shell::SessionStatus::NeedsYou, Some("Asks: delete the old footer?")));
    let rows = cx.update(|_, cx| view.read(cx).details_subthreads.clone());
    assert_eq!(rows.len(), 1, "the list is read again, not doubled");
    // Its end is `thread://report`: the live entry goes and the row reads what the store says.
    cx.update(|_, cx| {
        nova_data::bus(cx).unwrap().update(cx, |_, cx| {
            cx.emit(nova_data::AppEvent { topic: "thread://report".into(), payload: serde_json::json!({"thread_id": child}) });
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| view.read(cx).details_live.is_empty()), "an ended child is no longer live");
}


/// A sub-thread's progress updated too rarely: the step that opened a sub-thread shows the child's last
/// step while it runs; when the child ends (`thread://report`) that live line goes at once, not on the next reopen.
#[gpui::test]
fn a_sub_threads_live_line_goes_when_it_reports(cx: &mut TestAppContext) {
    let (api, id, dm) = setup(cx, "walk-pilots-child-ends");
    let child = api.store.lock().unwrap().create_thread("Fix the footer", "claude", Some(dm)).unwrap();
    let row = serde_json::json!({"type": "activity", "tool": "thread_child", "text": "opened a sub-thread", "thread": child});
    api.store.lock().unwrap().add_message(dm, "system", "activity", &row.to_string()).unwrap();
    let key = format!("dm:{id}");
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Dm(id.into()), Chrome::Mac));
    show(cx);
    let view = cx.update(|_, cx| nova_scenes::chat::thread(&key, cx));
    let meta = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.read(cx).model.items.iter().find_map(|i| match i {
                nova_scenes::chat::data::Item::Activity { steps, .. } => steps.iter().find(|s| s.opens == Some(child)).map(|s| s.meta.clone()),
                _ => None,
            })
        })
    };
    let emit = |cx: &mut VisualTestContext, topic: &str, payload: serde_json::Value| {
        cx.update(|_, cx| nova_data::bus(cx).unwrap().update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: topic.into(), payload })));
        cx.run_until_parked();
    };
    assert_eq!(meta(cx), Some(None), "the step that opened it is drawn");
    emit(cx, "thread://child", serde_json::json!({"parent": dm, "thread_id": child, "state": "running", "step": {"kind": "tool", "label": "Edited", "target": "footer.rs"}}));
    assert_eq!(meta(cx), Some(Some("Edited footer.rs".into())), "live while it runs");
    emit(cx, "thread://report", serde_json::json!({"thread_id": child}));
    assert_eq!(meta(cx), Some(None), "an ended child shows no live step");
    assert!(nova_scenes::real::moves_sidebar("thread://report"), "and its row under Threads is read again");
}

fn rust_files(root: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

fn retired_autonomy_words() -> [String; 2] {
    ["Act on".to_string() + " its own", "Full".to_string() + " autonomy"]
}

fn retired_hits(src: &str, retired: &[String]) -> Vec<String> {
    retired.iter().filter(|w| src.contains(w.as_str())).cloned().collect()
}

/// Item 6: the autonomy chosen at creation is what the Pilot has, and Settings and Details name it with the same word.
/// Contract change (full auto 2e): the words are Full access and Read only; a Pilot stored on the old Auto or Ask first
/// reads as Full access on both, as nothing of the person's own asks now.
#[gpui::test]
fn one_word_for_a_pilots_autonomy_on_every_surface(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::data::{pilot_permission_name, FULL_ACCESS_WORD, PILOT_ACCESS_NAMES, PILOT_PERMISSIONS, READ_ONLY_WORD};
    let api = boot(cx, "walk-pilots-words");
    for (i, (word, _)) in PILOT_PERMISSIONS.into_iter().enumerate() {
        let name = if word == "read_only" { READ_ONLY_WORD } else { FULL_ACCESS_WORD };
        let draft = Draft { name: format!("{}{}", ["Pa", "Pb", "Pc", "Pd"][i], 1), agent: "claude".into(), ..Default::default() };
        let made = api.pilot_create(&draft).unwrap();
        api.pilot_set(&made.id, &serde_json::json!({ "permission": word })).unwrap();
        let lists = nova_scenes::pages::settings::real::lists(&api, std::path::Path::new("."));
        let detail = lists.details.iter().find(|d| d.id == made.id).expect("Settings reads it");
        assert_eq!(detail.permission.as_ref(), name, "Settings names {word} {name}");
        assert_eq!(pilot_permission_name(word), name);
        let teammate = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == made.id).unwrap();
        let at = nova_scenes::chat::dm::load_prefs(&api, &teammate, None).permission;
        assert_eq!(nova_scenes::chat::dm::AUTONOMY[at], name, "Details names {word} {name}");
    }
    let retired = retired_autonomy_words();
    let planted = format!("label(\"{}\", Role::BODY, ink)", retired[0]);
    assert_eq!(retired_hits(&planted, &retired), vec![retired[0].clone()], "control: the scan catches a planted stray");
    let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for part in ["app/src", "app/tests", "data/src", "data/tests", "kit/src", "kit/tests", "scenes/src", "scenes/tests", "shell/src", "surfaces/src"] {
        rust_files(&native.join(part), &mut files);
    }
    assert!(files.len() > 200, "the scan covers the native sources and tests: {}", files.len());
    let strays: Vec<String> = files
        .iter()
        .flat_map(|f| retired_hits(&std::fs::read_to_string(f).unwrap(), &retired).into_iter().map(move |w| format!("{}: {w}", f.display())))
        .collect();
    assert!(strays.is_empty(), "retired autonomy words: {strays:?}");
    // Contract change (full auto 2e): Home offers the two words, as Settings does.
    assert_eq!(nova_scenes::pages::home::SELECTS[0].1, PILOT_ACCESS_NAMES.as_slice(), "Home reads the shared list");
}

/// Item 12 and 11: the Pilot's editor opens on How it runs, Instructions is a later tab, and the controls are the
/// kit's 32 tall (the Model pill and the colour picker's rings).
#[gpui::test]
fn the_editor_opens_on_how_it_runs_with_controls_32_tall(cx: &mut TestAppContext) {
    use nova_scenes::pages::settings::pilots::{detail_tab, DETAIL_TABS, TAB_LINKS};
    assert_eq!((DETAIL_TABS[0], *DETAIL_TABS.last().unwrap()), ("How it runs", "Instructions"), "Instructions is the later tab");
    assert_eq!((TAB_LINKS[0], *TAB_LINKS.last().unwrap()), ("runs", "instructions"));
    let (_api, id, _dm) = setup(cx, "walk-pilots-editor");
    // A tab the last Pilot was left on does not carry over: arriving opens the first.
    cx.update(|cx| nova_scenes::pages::settings::pilots::show_detail_tab(2, cx));
    let route = Route::SettingsPage(format!("pilots/{id}").into());
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    draw(cx);
    assert_eq!(cx.update(|_, cx| detail_tab(cx)), 0, "it opens on How it runs");
    let sel: &'static str = Box::leak(format!("cap-model-{id}").into_boxed_str());
    let model = cx.debug_bounds(sel).expect("the Model pill, on How it runs");
    assert_eq!(f32::from(model.size.height), nova_kit::controls::card::PILL_H, "32 tall, the kit's control height");
    assert!(cx.debug_bounds("cap-instructions").is_none(), "Instructions is not the open part");
}

/// Item 11: the colour rings are 32, as easy to hit as a button.
#[gpui::test]
fn the_colour_rings_are_the_kits_control_height(cx: &mut TestAppContext) {
    let (_api, id, _dm) = setup(cx, "walk-pilots-colours");
    let route = Route::SettingsPage(format!("pilots/{id}/mark").into());
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    draw(cx);
    let dots = cx.debug_bounds("colour-dots").expect("the colour row");
    assert!(dots.size.height >= gpui::px(nova_kit::controls::card::PILL_H), "the row holds 32 tall rings");
}

/// Item 10: a hovered Your Pilots row washes above its own rule, so the border stays what it is at rest.
#[gpui::test]
fn a_hovered_pilot_row_keeps_its_rule(cx: &mut TestAppContext) {
    let (api, id, _dm) = setup(cx, "walk-pilots-hover");
    api.pilot_create(&Draft { name: "Bo".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("pilots".into()), Chrome::Mac));
    cx.run_until_parked();
    draw(cx);
    let row: &'static str = Box::leak(format!("pilot-{id}").into_boxed_str());
    let (wash, rule): (&'static str, &'static str) = (Box::leak(format!("{row}-washbox").into_boxed_str()), Box::leak(format!("{row}-rule").into_boxed_str()));
    let at = cx.debug_bounds(row).expect("the row").center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    // Contract change (match the reference thing for thing; reason-ref/09-settings): the rows sit in one group
    // card with no line between them, so a hover shows no rule and its wash stays inside the row.
    let (w, b) = (cx.debug_bounds(wash).expect("the wash"), cx.debug_bounds(row).expect("the row"));
    assert!(cx.debug_bounds(rule).is_none(), "no rule under the hovered row in the group card");
    assert!(w.top() >= b.top() && w.bottom() <= b.bottom() + gpui::px(0.5), "the wash {w:?} stays inside the row {b:?}");
}
