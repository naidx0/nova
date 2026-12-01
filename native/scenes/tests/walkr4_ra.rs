//! Walk r4, lane RA: a sub-thread a Pilot starts, opened from anywhere, on the person's data. It opens whole (the
//! chat across the body, the work panel shut), its title renames in place, and while it works its top right says so.
//! Fake data only: a temp profile, no provider.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_data::Api;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::real::thread_key;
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
    nova_kit::motion::run_out();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// A Pilot's DM and a sub-thread it started there with a short exchange: (api, dm, sub-thread).
fn setup(cx: &mut TestAppContext, tag: &str) -> (Arc<Api>, i64, i64) {
    let api = boot(cx, tag);
    let made = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    let dm = api.teammate_dm(made.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    let kid = {
        let s = api.store.lock().unwrap();
        let kid = s.create_thread("Map the docs", "claude", Some(dm)).unwrap();
        s.add_message(kid, "user", "text", "map the docs").unwrap();
        s.add_message(kid, "agent", "text", "The docs are mapped.").unwrap();
        kid
    };
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    (api, dm, kid)
}

fn open(cx: &mut TestAppContext, dm: i64, kid: i64) -> &mut VisualTestContext {
    let route = Route::Thread(thread_key(dm).into(), thread_key(kid).into());
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    draw(vcx);
    vcx
}

/// 18 ("shouldn't default to this kind of view where it's like a 75-25 split", "shouldn't default to changes") and
/// 18:54 01 ("It doesn't even let me scroll the sub-thread or interact with it"): a sub-thread opens as its whole chat,
/// the work panel shut and one press away, its chat box there to type in.
#[gpui::test]
fn a_sub_thread_opens_whole_with_its_chat_box_and_the_work_panel_shut(cx: &mut TestAppContext) {
    let (_api, dm, kid) = setup(cx, "walkr4-ra-open");
    let vcx = open(cx, dm, kid);
    assert!(vcx.debug_bounds("pane-closed-chat").is_some(), "the chat takes the whole body");
    assert!(vcx.debug_bounds("pane-tab-0").is_none(), "no Changes tab opens with it");
    // Contract change (Max on r6, Nov 29 22:03: the </> header button is dropped, Code is in the + menu): the work panel opens from the +.
    assert!(vcx.debug_bounds("hdr-panels").is_some() && vcx.debug_bounds("pane-close").is_none(), "the work panel is shut, behind the +");
    let column = vcx.debug_bounds("composer-column").expect("its chat box, to type in");
    let body = vcx.debug_bounds("pane-closed-chat").unwrap();
    assert!(f32::from(column.size.width) > f32::from(body.size.width) * 0.5, "the chat box is the chat's, not a quarter column: {column:?} {body:?}");
}

/// 19 ("I should be able to interact with that and rename it"): the sub-thread's title in its top bar renames in place;
/// Return keeps the new name in the store.
#[gpui::test]
fn a_sub_threads_title_renames_in_place(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-rename");
    let vcx = open(cx, dm, kid);
    let title = vcx.debug_bounds("header-session-title").expect("the title");
    vcx.simulate_click(title.center(), Modifiers::none());
    vcx.run_until_parked();
    draw(vcx);
    assert!(vcx.debug_bounds("header-session-rename").is_some(), "the title is a field now");
    vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    vcx.simulate_input("Docs map");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    draw(vcx);
    let kept = api.store.lock().unwrap().thread(kid).unwrap().unwrap().title;
    assert_eq!(kept, "Docs map", "Return keeps the name");
    assert!(vcx.debug_bounds("header-session-rename").is_none(), "and the title comes back");
}

/// The Pilot a sub-thread was started by reads after its title, and one press on it opens that Pilot's DM (where the
/// thread came from); the title itself still renames.
#[gpui::test]
fn the_pilot_after_a_sub_threads_title_opens_its_dm(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-from");
    let route = Route::Thread(thread_key(dm).into(), thread_key(kid).into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    draw(vcx);
    let from = vcx.debug_bounds("header-session-from").expect("the Pilot after the title");
    let title = vcx.debug_bounds("header-session-title").expect("the title");
    assert!(from.left() >= title.right() - gpui::px(1.), "after the title, apart from its press: {from:?} {title:?}");
    vcx.simulate_click(from.center(), Modifiers::none());
    vcx.run_until_parked();
    let ada = api.teammates_list(None).unwrap().into_iter().find(|m| m.name == "Ada").expect("Ada").id;
    assert_eq!(nova.read_with(vcx, |v, _| v.route.clone()), Route::Dm(ada.into()), "her DM opens");
}

/// 18:54 01 ("It doesn't really show where it's working, top right or anything"): while a sub-thread works, its top
/// right says so; at rest it says nothing.
#[gpui::test]
fn a_working_sub_thread_says_so_at_its_top_right(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-working");
    api.store.lock().unwrap().set_status(kid, "running").unwrap();
    let vcx = open(cx, dm, kid);
    let working = vcx.debug_bounds("header-working").expect("it says it works");
    let right = vcx.debug_bounds("header-right").or_else(|| vcx.debug_bounds("hdr-panels")).expect("the top right");
    assert!(working.left() > gpui::px(640.) && (working.center().y - right.center().y).abs() < gpui::px(12.), "at the top right: {working:?} {right:?}");
}

#[gpui::test]
fn a_sub_thread_at_rest_says_nothing_at_its_top_right(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-rest");
    api.store.lock().unwrap().set_status(kid, "done").unwrap();
    let vcx = open(cx, dm, kid);
    assert!(vcx.debug_bounds("header-session-title").is_some(), "control: the page drew");
    assert!(vcx.debug_bounds("header-working").is_none(), "nothing works");
}

/// Walk r4 round 2 (230s: the sidebar says Ada "Idle" while her thread says Working): a Pilot with a sub-thread at work
/// reads as working in the sidebar.
#[gpui::test]
fn a_pilot_whose_sub_thread_works_reads_as_working_in_the_sidebar(cx: &mut TestAppContext) {
    let (api, _dm, kid) = setup(cx, "walkr4-ra-side");
    let row = |cx: &mut TestAppContext| cx.update(|_| nova_scenes::real::sidebar(&api)).direct.into_iter().find(|d| d.name.as_ref() == "Ada").expect("Ada's row");
    api.store.lock().unwrap().set_status(kid, "done").unwrap();
    let rest = row(cx);
    assert!(!rest.working && rest.live != nova_kit::MarkState::Working, "control: at rest she rests: {} {:?}", rest.status, rest.live);
    api.store.lock().unwrap().set_status(kid, "running").unwrap();
    let busy = row(cx);
    assert!(busy.working, "her row is at work");
    assert_eq!((busy.status.as_ref(), busy.live), ("Working", nova_kit::MarkState::Working), "and says so");
}

/// Walk r4 round 2 (230s: "Done" under the reply while the header and sidebar say Working; a reload of a running thread
/// before its live events): a thread at work never ends on the at-rest Done line.
#[gpui::test]
fn a_running_sub_thread_never_ends_on_the_done_line(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-nodone");
    api.store.lock().unwrap().set_status(kid, "running").unwrap();
    let vcx = open(cx, dm, kid);
    assert!(vcx.debug_bounds("msg-row-1").is_some(), "control: its answer drew");
    assert!(vcx.debug_bounds("session-status").is_none(), "no Done while it works");
}

/// Contract change (walk r6 CS2): a finished sub-thread ends on its answer too; the "Done" line is gone everywhere.
#[gpui::test]
fn a_finished_sub_thread_ends_on_its_answer(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-done");
    api.store.lock().unwrap().set_status(kid, "done").unwrap();
    let vcx = open(cx, dm, kid);
    assert!(vcx.debug_bounds("msg-row-1").is_some(), "control: its answer drew");
    assert!(vcx.debug_bounds("session-status").is_none(), "no Done line under it");
}

/// Walk r4 round 2 (lane RB's walk, a): a finished sub-thread stays listed, as done, in Threads and in its Pilot's
/// Details.
#[gpui::test]
fn a_finished_sub_thread_stays_listed_as_done(cx: &mut TestAppContext) {
    let (api, dm, kid) = setup(cx, "walkr4-ra-stays");
    let ada = api.teammates_list(None).unwrap().into_iter().find(|t| t.name == "Ada").unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(kid, "agent", "teammate", &nova_data::serde_json::json!({"id": ada.id, "name": "Ada"}).to_string()).unwrap();
        s.set_status(kid, "done").unwrap();
    }
    let side = cx.update(|_| nova_scenes::real::sidebar(&api));
    let listed: Vec<String> = side.sections.iter().flat_map(|s| s.channels.iter().map(|c| c.name.to_string())).collect();
    assert!(listed.iter().any(|n| n == "Map the docs"), "Threads keeps it: {listed:?}");
    let route = Route::Dm(ada.id.clone().into());
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    draw(vcx);
    let rows = vcx.update(|_, cx| {
        let view = nova_scenes::chat::thread(&format!("dm:{}", ada.id), cx);
        view.update(cx, |v, cx| v.toggle_details(cx));
        let v = view.read(cx);
        nova_scenes::chat::details::subthreads(v, cx).into_iter().map(|r| (r.thread, r.status)).collect::<Vec<_>>()
    });
    assert!(rows.contains(&(Some(kid), None)), "Details keeps it, done (no state of its own): {rows:?} dm {dm}");
}
