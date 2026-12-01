//! A Pilot that messages other Pilots shows it as one quiet line ("Messaged" and their faces), the
//! line for another Pilot's answer reads "Message from" that Pilot (its words stay in the talk), a face opens the two Pilots' talk beside the chat
//! read-only, and a Pilot's Details pane has a Library tab of what it made or shared. Max: "ya the messaged bots was
//! something im curious about and liked"; "if you click on who had messaged ... you can actually observe that
//! conversation". Each test fails on main 09d0b6cb0.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::serde_json::json;
use nova_data::sequence_core::threadtools::{Scope, Spawned};

use super::data::{Item, Span, Who};
use super::view::ThreadView;

fn boot(cx: &mut TestAppContext, name: &str) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(name), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn mate(s: &nova_data::sequence_core::Store, id: &str, name: &str) -> nova_data::sequence_core::teammates::Teammate {
    let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(json!({"id": id, "name": name, "agent": "claude"})).unwrap();
    s.put_teammate(&t).unwrap();
    t
}

/// Planner's DM: the person asks, Planner asks Ada and Bo (`agent_spawn` of each), says so, and Ada's report comes
/// back. Returns the DM's thread and the two sub-threads.
struct Seeded {
    dm: i64,
    ada: i64,
    bo: i64,
}

fn seed(api: &nova_data::Api) -> Seeded {
    let dm = {
        let s = api.store.lock().unwrap();
        mate(&s, "planner", "Planner");
        mate(&s, "bo", "Bo");
        mate(&s, "ada", "Ada");
        drop(s);
        api.teammate_dm("planner".into(), None).unwrap()["thread_id"].as_i64().unwrap()
    };
    let s = api.store.lock().unwrap();
    let scope = Scope { thread_id: dm, pilot: "mate:planner".into(), read_only: false, on_its_own: false };
    s.add_message(dm, "user", "text", "build my sprint plan").unwrap();
    let side = |id: &str, name: &str| {
        let t = mate(&s, id, name);
        let sub = s.create_thread_as("Open items", "claude", Some(dm), "chat", None).unwrap();
        s.add_message_by(sub, "user", "text", "Send me everything that is still open.", Some("mate:planner")).unwrap();
        s.add_message(sub, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t)).unwrap();
        s.add_message(sub, "agent", "text", &format!("{name} here. Three things are open.")).unwrap();
        s.set_status(sub, "done").unwrap();
        s.note_spawned(&scope, &Spawned { pilot: format!("mate:{id}"), name: name.into(), agent: "claude".into(), task: "Open items".into(), thread_id: sub, handle: format!("task-{id}") }).unwrap();
        sub
    };
    let ada = side("ada", "Ada");
    let bo = side("bo", "Bo");
    s.add_message(dm, "agent", "text", "I asked Ada and Bo what is open.").unwrap();
    nova_data::sequence_core::runs::report_to_parent_with_settlement_error(&s, ada, dm, "claude", "Open items", "Ada here. Three things are open.", None, None).unwrap();
    Seeded { dm, ada, bo }
}

fn relays(items: &[Item]) -> Vec<(usize, bool, Vec<(String, Option<i64>)>)> {
    items
        .iter()
        .enumerate()
        .filter_map(|(k, i)| match i {
            Item::Relay { out, pilots, .. } => Some((k, *out, pilots.iter().map(|(m, t)| (m.name().to_string(), *t)).collect())),
            _ => None,
        })
        .collect()
}

fn steps(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Activity { steps, .. } => steps.iter().map(|s| s.text.to_string()).collect(),
            Item::Message { work: Some(w), .. } => w.steps.iter().map(|s| s.text.to_string()).collect(),
            _ => vec![],
        })
        .collect()
}

fn words(i: &Item) -> String {
    match i {
        Item::Message { body, .. } => body.iter().map(|s| match s { Span::Text(x) => x.to_string(), _ => String::new() }).collect(),
        Item::PilotLine { text, .. } => text.to_string(),
        _ => String::new(),
    }
}

/// The receipt is read from the stored events: Planner's two `agent_spawn` rows are one "Messaged" line under its
/// reply naming both Pilots and their sub-threads, and Ada's report is one "Message from Ada" line; her words stay in
/// the two Pilots' talk.
#[gpui::test]
fn the_receipt_reads_from_stored_events(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-receipt");
    let at = seed(&api);
    let items = cx.update(|cx| super::data::source(cx).thread("dm:planner").items);
    let got = relays(&items);
    assert_eq!(got.len(), 2, "one line out, one line back: {items:?}");
    let (out_ix, out, asked) = got[0].clone();
    assert!(out, "the first line is what Planner asked");
    assert_eq!(asked, [("Ada".to_string(), Some(at.ada)), ("Bo".to_string(), Some(at.bo))], "both Pilots, each with its talk");
    let reply = items.iter().position(|i| words(i) == "I asked Ada and Bo what is open.").expect("Planner's reply");
    assert!(out_ix > reply, "the line hangs under Planner's reply, not under the person's message: {items:?}");
    let Item::Relay { pilots, .. } = &items[out_ix] else { unreachable!() };
    assert_eq!(super::items::relay_words(true, pilots), ("Messaged", "2 Pilots".into()));
    let (back_ix, back, from) = got[1].clone();
    assert!(!back, "the second line is the answer coming back");
    assert_eq!(from, [("Ada".to_string(), Some(at.ada))]);
    assert!(back_ix > out_ix);
    assert!(!items.iter().any(|i| words(i).contains("Three things are open")), "Ada's words live in the talk, not in Planner's DM: {items:?}");
    let Item::Relay { pilots, .. } = &items[back_ix] else { unreachable!() };
    assert_eq!(super::items::relay_words(false, pilots), ("Message from", "Ada".into()));
}

/// The old plain rows are gone: no session line and no "Started a subagent" or "Messaged a thread" step for the Pilots
/// asked, and a `thread` message into Bo's sub-thread (core's `messaged` row) is the same "Messaged" line. A plain agent
/// started the same way keeps its session line.
#[gpui::test]
fn the_old_plain_rows_are_gone(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-plain-rows");
    let at = seed(&api);
    let codex = {
        let s = api.store.lock().unwrap();
        s.add_message(at.dm, "user", "text", "ask Bo again, and have Codex fix the form").unwrap();
        let step = json!({"type": "step", "kind": "tool", "label": "Messaged a thread", "target": "Anything else?", "status": "done"});
        s.add_message(at.dm, "agent", "step", &step.to_string()).unwrap();
        s.note_messaged(at.dm, Some("mate:planner"), at.bo).unwrap().expect("Bo works there");
        let sub = s.create_thread_as("Fix the form", "codex", Some(at.dm), "chat", None).unwrap();
        let scope = Scope { thread_id: at.dm, pilot: "mate:planner".into(), read_only: false, on_its_own: false };
        s.note_spawned(&scope, &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix the form".into(), thread_id: sub, handle: "task-codex".into() }).unwrap();
        s.add_message(at.dm, "agent", "text", "Asked Bo again; Codex is on the form.").unwrap();
        sub
    };
    let items = cx.update(|cx| super::data::source(cx).thread("dm:planner").items);
    let sessions: Vec<Option<i64>> = items.iter().filter_map(|i| match i { Item::Session { thread, .. } => Some(*thread), _ => None }).collect();
    assert_eq!(sessions, [Some(codex)], "control: only the plain agent keeps its session line: {items:?}");
    let left = steps(&items);
    assert!(!left.iter().any(|s| s.starts_with("Messaged a thread")), "{left:?}");
    assert!(!left.iter().any(|s| s.starts_with("Started a subagent")), "no start step for the Pilots asked (Codex's is its session line): {left:?}");
    let got = relays(&items);
    let again = got.iter().find(|r| r.1 && r.0 > items.iter().position(|i| words(i) == "Asked Bo again; Codex is on the form.").unwrap()).expect("the second turn's line");
    assert_eq!(again.2, [("Bo".to_string(), Some(at.bo))]);
}

fn frame(nova: &gpui::Entity<crate::Nova>, vcx: &mut VisualTestContext) {
    for _ in 0..2 {
        nova.update(vcx, |_, cx| cx.notify());
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
    }
}

/// Planner's DM in the whole app (its panes' heads sit in the top bar's row).
fn dm_view<'a>(api: &nova_data::Api, cx: &'a mut TestAppContext) -> (gpui::Entity<crate::Nova>, gpui::Entity<ThreadView>, &'a mut VisualTestContext) {
    let dm = api.teammate_dm("planner".into(), None).unwrap()["thread_id"].as_i64().unwrap();
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("planner".into()), nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    frame(&nova, vcx);
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    (nova, view, vcx)
}

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A face on the line opens that pair's talk beside the chat where a reply thread opens: both Pilots in its head, their
/// messages in order under each one's name, no chat box in it. Close takes it away.
#[gpui::test]
fn a_face_opens_the_pairs_talk_read_only_and_close_works(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-watch");
    let at = seed(&api);
    let (nova, view, vcx) = dm_view(&api, cx);
    let line = view.read_with(vcx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Relay { out: true, .. }))).expect("the Messaged line");
    let face = vcx.debug_bounds(sel(format!("relay-{line}-face-0"))).expect("Ada's face on the line");
    vcx.simulate_click(face.center(), Modifiers::none());
    frame(&nova, vcx);
    let watch = view.read_with(vcx, |v, _| v.reply_panel.as_ref().and_then(|p| p.watch.clone())).expect("the talk opens beside the chat");
    assert_eq!((watch.asker.name(), watch.other.name(), watch.thread), ("Planner", "Ada", at.ada));
    let talk = vcx.update(|_, cx| watch.talk.read(cx).items(cx));
    let said: Vec<(String, String)> = talk.iter().filter_map(|i| match i { Item::Message { who: Who::Pilot(m), .. } => Some((m.name().to_string(), words(i))), _ => None }).collect();
    assert_eq!(said, [("Planner".to_string(), "Send me everything that is still open.".to_string()), ("Ada".to_string(), "Ada here. Three things are open.".to_string())]);
    // Contract change (Max, Nov 30, 1626-05: "it should just be in pills right... same way crockbot did that"): the
    // talk is a direct thread's bubbles, each Pilot named over its own; the Markdown inside them is
    // walkr6_gb2_tests::a_bubbles_markdown_is_drawn.
    assert!(vcx.update(|_, cx| watch.talk.read(cx).host().read(cx).model.kind.direct()), "the talk is bubbles");
    assert!(nova_kit::icons::path("arrow-left-right").is_some(), "the two-way arrow between the names is a kit glyph");
    let pane = vcx.debug_bounds("watch-pane").expect("drawn in the thread pane");
    assert!(vcx.debug_bounds("watch-head-asker").is_some() && vcx.debug_bounds("watch-head-other").is_some(), "both Pilots head it");
    assert!(vcx.debug_bounds("watch-row-1").is_some(), "its messages are drawn");
    let composer = vcx.debug_bounds("composer-column").expect("the chat's own box");
    assert!(composer.right() <= pane.left(), "the only chat box is the conversation's: {composer:?} {pane:?}");
    let close = vcx.debug_bounds("watch-close").expect("its Close");
    vcx.simulate_click(close.center(), Modifiers::none());
    frame(&nova, vcx);
    assert!(view.read_with(vcx, |v, _| v.reply_panel.is_none()), "Close returns to the chat");
    assert!(vcx.debug_bounds("watch-pane").is_none());
}

/// With several Pilots on the line, their count opens a menu of them; a pick opens that pair's talk.
#[gpui::test]
fn the_count_opens_a_menu_to_pick_a_pair(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-pick");
    let at = seed(&api);
    let (nova, view, vcx) = dm_view(&api, cx);
    let line = view.read_with(vcx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Relay { out: true, .. }))).expect("the Messaged line");
    let count = vcx.debug_bounds(sel(format!("relay-{line}-who"))).expect("2 Pilots");
    vcx.simulate_click(count.center(), Modifiers::none());
    frame(&nova, vcx);
    let bo = vcx.debug_bounds(sel(format!("relay-{line}-menu-relay-{line}-pick-1"))).expect("a menu with Bo in it");
    assert!(vcx.debug_bounds(sel(format!("relay-{line}-menu-relay-{line}-pick-0"))).is_some(), "and Ada");
    vcx.simulate_click(bo.center(), Modifiers::none());
    frame(&nova, vcx);
    let watch = view.read_with(vcx, |v, _| v.reply_panel.as_ref().and_then(|p| p.watch.clone())).expect("the pick opens its talk");
    assert_eq!((watch.other.name(), watch.thread), ("Bo", at.bo));
}

/// The Library tab lists only this Pilot's work, newest first: Planner's doc and the link in its reply, never the doc
/// Ada wrote in her own sub-thread; a long list gets its search field.
#[gpui::test]
fn the_library_lists_only_this_pilots_items_newest_first(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-library");
    let at = seed(&api);
    {
        let s = api.store.lock().unwrap();
        s.add_artifact(at.dm, "plan", "Sprint plan", "", "doc", "markdown", "words").unwrap();
        s.add_artifact(at.ada, "ada-notes", "Ada's notes", "", "doc", "markdown", "words").unwrap();
        s.add_message(at.dm, "agent", "text", "The board: https://example.com/board").unwrap();
    }
    let (nova, view, vcx) = dm_view(&api, cx);
    view.update(vcx, |v, cx| v.toggle_details(cx));
    frame(&nova, vcx);
    let tab = vcx.debug_bounds("details-tabs").expect("the tabs under the name");
    // The second of two equal segments.
    vcx.simulate_click(gpui::point(tab.right() - tab.size.width / 4., tab.center().y), Modifiers::none());
    frame(&nova, vcx);
    let rows = view.read_with(vcx, |v, _| v.details_library.iter().map(|r| (r.icon, r.name.to_string())).collect::<Vec<_>>());
    let mut mine = rows.clone();
    mine.sort();
    assert_eq!(mine, [("file-text", "Sprint plan".to_string()), ("link", "example.com/board".to_string())], "Planner's only, never Ada's notes");
    // Newest first, as the store orders them (core `pilot_library`'s own test pins the order with set times).
    let store: Vec<String> = api.store.lock().unwrap().pilot_library("planner").unwrap().into_iter().map(|i| i.title).collect();
    let names: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
    assert_eq!(names, store);
    assert!(vcx.debug_bounds("library-row-1").is_some() && vcx.debug_bounds("library-row-2").is_none(), "both drawn, nothing else");
    assert!(vcx.debug_bounds("search-pilot-library").is_none(), "a short list has no search");
    assert!(vcx.debug_bounds("dm-model").is_none(), "the Library tab shows the Library, not the details");
    let many: Vec<_> = (0..13).map(|i| super::library::Row { icon: "link", name: format!("Link {i}").into(), when: "now".into(), open: super::library::Open::Link(format!("https://example.com/{i}")) }).collect();
    view.update(vcx, |v, _| v.details_library = many);
    frame(&nova, vcx);
    assert!(vcx.debug_bounds("search-pilot-library").is_some(), "past twelve, a search field");
    assert_eq!(super::library::found(&view.read_with(vcx, |v, _| v.details_library.clone()), "link 12").len(), 1);
}

/// A Pilot that made and shared nothing has the kit's quiet empty state: its glyph, no words.
#[gpui::test]
fn an_empty_library_is_the_quiet_empty_state(cx: &mut TestAppContext) {
    let api = boot(cx, "gb-library-empty");
    {
        let s = api.store.lock().unwrap();
        mate(&s, "planner", "Planner");
    }
    let (nova, view, vcx) = dm_view(&api, cx);
    view.update(vcx, |v, cx| {
        v.toggle_details(cx);
        v.details_show(1, cx);
    });
    frame(&nova, vcx);
    assert!(view.read_with(vcx, |v, _| v.details_library.is_empty()));
    assert!(vcx.debug_bounds("library-empty").is_some(), "the empty state");
    assert!(vcx.debug_bounds("library-list").is_none());
    assert!(vcx.debug_bounds("details-tabs").is_some(), "the tabs stay to go back");
}


/// A Pilot that says a line first and then asks two Pilots has each ask's own "Started a subagent" row between the two
/// lines (the shot's DM): those rows go and the lines still join into one.
#[test]
fn lines_split_by_their_own_start_rows_join() {
    use nova_kit::icons::Mark;
    let started = |t: i64| Item::Activity {
        mark: Mark::Pilot(0),
        verb: "used the thread tools".into(),
        duration: "".into(),
        steps: vec![super::data::Step { glyph: "message", text: "Started a subagent".into(), meta: None, running: false, failed: false, opens: Some(t), call: None }],
        closing: None,
        collapsed: false,
    };
    let line = |p: u16, t: i64| Item::Relay { by: Mark::Pilot(0), out: true, pilots: vec![(Mark::Pilot(p), Some(t))] };
    let mut items = vec![line(2, 2), started(2), line(1, 3), started(3)];
    super::real::fold_work(&mut items);
    assert_eq!(relays(&items).len(), 1, "{items:?}");
    assert_eq!(items.len(), 1, "{items:?}");
}
