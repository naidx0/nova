//! Walk r6: a channel's Pilots think and work in their own chats and post only their reports. The person asks
//! `#site-launch`; Lead and Scout each read a file and answer, and Lead hands the links to Shipper. Through the real
//! send path the channel shows the person's line, one quiet "Lead is working" row at its bottom while they work, then
//! one report per Pilot that answered it, with no thinking, steps, handoff or "Worked for" line. Each report's name and
//! face open that Pilot's own chat at the run: the ask, its steps, its handoff to Shipper said once and Shipper's answer
//! under Shipper's face and name. Mentions read as names, never touching. A DM keeps its steps inline.
#![cfg(test)]
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Teammate;
use nova_kit::icons::Mark;
use nova_shell::Route;
use std::sync::{Arc, Mutex};

use super::data::{self, ChatSource, Item, Span, Who};
use super::view::ThreadView;
use crate::real::thread_key;

/// The person's ask: each Pilot reads a file, then ends on its own words (`SAY`); Lead reports once Shipper answered.
const ASK: &str = "@Lead @Scout check staging before launch.
TOOL Read {\"file_path\": \"launch/checklist.md\"}
SAY Lead: Two links broken on the signup page; {AT}Shipper, put them in the launch checklist.
SAY Scout: Staging is up; every page loads.
SAY Shipper: Added both links to the launch checklist.
REPORT Lead: Two links broken on the signup page; noted in the checklist.";

fn boot(tag: &str, cx: &mut TestAppContext) -> Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// Lead, Scout and Shipper on the fake Claude, in a channel with a folder of its own.
fn channel(api: &nova_data::Api, tag: &str) -> (i64, nova_data::testing::TestDir) {
    let dir = nova_data::testing::TestDir::new(tag);
    let folder = dir.path().to_path_buf();
    std::fs::create_dir_all(folder.join("launch")).unwrap();
    std::fs::write(folder.join("launch/checklist.md"), "# Launch\n").unwrap();
    let s = api.store.lock().unwrap();
    for (id, name) in [("lead", "Lead"), ("scout", "Scout"), ("shipper", "Shipper")] {
        let t: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
        s.put_teammate(&t).unwrap();
    }
    let t = s.create_thread_as("site-launch", "claude", None, "project", Some(&folder.to_string_lossy())).unwrap();
    s.add_thread_person(t, "me", "Max").unwrap();
    for id in ["lead", "scout", "shipper"] {
        s.add_thread_teammate(t, id, "me").unwrap();
    }
    (t, dir)
}

fn items(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<Item> {
    view.read_with(cx, |v, _| v.model.items.clone())
}

/// What a room must never show: a run's thinking or steps, a handoff, or more than its one live line.
fn work_in(items: &[Item]) -> Option<String> {
    let lines = items.iter().filter(|i| matches!(i, Item::Thinking { .. })).count();
    let work = items.iter().find(|i| matches!(i, Item::Activity { .. } | Item::Handoff { .. } | Item::Message { work: Some(_), .. } | Item::Message { brain: Some(_), .. }));
    match (lines, work) {
        (_, Some(w)) => Some(format!("{w:?}")),
        (n, None) if n > 1 => Some(format!("{n} live lines")),
        _ => None,
    }
}

/// Waits for the view's turn to end, checking `each` on every frame of it.
fn run_out(view: &Entity<ThreadView>, cx: &mut VisualTestContext, each: impl Fn(&[Item])) {
    for _ in 0..1500 {
        cx.run_until_parked();
        each(&items(view, cx));
        if !view.read_with(cx, |v, _| v.running()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the turn never ended");
}

fn said_by(items: &[Item]) -> Vec<(String, String)> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Message { who: Who::Pilot(m), body, .. } => Some((m.name().to_string(), body.iter().map(|s| match s {
                Span::Text(x) => x.to_string(),
                Span::Mention { name, .. } => format!("@{name}"),
            }).collect())),
            _ => None,
        })
        .collect()
}

/// The person's ask in `#site-launch` through the real send path, run to its end: every frame of it shows only the
/// person's line, the reports and one live line at the bottom. The channel's view, its window and its items at the end.
fn asked<'a>(cx: &'a mut TestAppContext, api: &nova_data::Api, tag: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext, Vec<Item>, nova_data::testing::TestDir) {
    let (t, dir) = channel(api, tag);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
    assert!(view.read_with(cx, |v, _| v.room()), "a channel is a room");
    view.update(cx, |v, cx| v.real_send(ASK.into(), vec![], cx));
    let live = items(&view, cx);
    assert!(
        matches!(live.last(), Some(Item::Thinking { label, .. }) if label.as_ref() == "Lead is working"),
        "one quiet line says who works: {:?}",
        live.last()
    );
    run_out(&view, cx, |now| {
        if let Some(w) = work_in(now) {
            panic!("the channel shows only reports, never a run: {w}");
        }
        if let Some(p) = now.iter().position(|i| matches!(i, Item::Thinking { .. })) {
            assert_eq!(p + 1, now.len(), "the live line is the room's last row, where its report lands: {now:?}");
        }
    });
    let end = items(&view, cx);
    (view, cx, end, dir)
}

fn mark(api: &nova_data::Api, id: &str) -> Mark {
    crate::real::mark_of(&api.store.lock().unwrap().teammate(id).unwrap().unwrap())
}

#[gpui::test]
fn a_channel_shows_each_pilots_report_and_its_name_and_face_open_its_own_chat_at_the_run(cx: &mut TestAppContext) {
    let api = boot("gc-room", cx);
    let (view, cx, end, _dir) = asked(cx, &api, "gc-room");
    let went = Arc::new(Mutex::new(Vec::<Route>::new()));
    let log = went.clone();
    cx.update(|_, cx| cx.set_global(nova_shell::Navigator(std::rc::Rc::new(move |r, _, _| log.lock().unwrap().push(r)))));
    assert!(!end.iter().any(|i| matches!(i, Item::Thinking { .. })), "the reports replace the live line: {end:?}");
    assert_eq!(
        said_by(&end),
        [
            ("Scout".to_string(), "Staging is up; every page loads.".to_string()),
            ("Lead".to_string(), "Two links broken on the signup page; noted in the checklist.".to_string()),
        ],
        "one report per Pilot that answered; Shipper answered Lead, not the channel"
    );
    let flat = view.read_with(cx, |v, _| end.iter().enumerate().filter(|(_, i)| matches!(i, Item::Message { who: Who::Pilot(_), .. })).all(|(ix, _)| !v.item_ui(ix).nested));
    assert!(flat, "each report is a post of its own, never hung under another Pilot's");

    // The report's name opens its Pilot's own chat.
    let lead = end.iter().position(|i| matches!(i, Item::Message { who: Who::Pilot(m), .. } if m.name() == "Lead")).unwrap();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let sel: &'static str = Box::leak(format!("pilot-chat-{lead}").into_boxed_str());
    let name = cx.debug_bounds(sel).expect("Lead's name over its report opens its chat");
    cx.simulate_click(name.center(), Modifiers::none());
    assert_eq!(went.lock().unwrap().as_slice(), [Route::Dm("lead".into())]);

    // Contract change (Max, Nov 30 21:58: "I shouldn't be seeing a work at all in channels... the work should be either
    // in a sub-thread or like in its own personal piloting thing"): no report carries a "Worked for" line; the name
    // already pressed above opened Lead's own chat at that run, and its face does the same.
    for (ix, i) in end.iter().enumerate() {
        if let Item::Message { who: Who::Pilot(m), .. } = i {
            let sel: &'static str = Box::leak(format!("worked-{ix}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_none(), "{}'s report has no Worked for line", m.name());
        }
    }
    let own = nova_data::seq_shell::dm::dm_thread(&api.store.lock().unwrap(), "lead").expect("Lead's own chat");
    let from = api.store.lock().unwrap().messages(own, 0, 500).unwrap().into_iter().find(|r| r.kind == "system" && r.body == "#site-launch").expect("the run's first row").id;
    let landing = cx.update(|_, cx| cx.try_global::<super::view::Landing>().copied());
    assert_eq!(landing, Some(super::view::Landing { thread: own, from }), "the name opens Lead's own chat at that run");
    cx.update(|_, cx| cx.remove_global::<super::view::Landing>());
    let sel: &'static str = Box::leak(format!("pilot-face-{lead}").into_boxed_str());
    let face = cx.debug_bounds(sel).expect("Lead's face over its report");
    cx.simulate_click(face.center(), Modifiers::none());
    assert_eq!(went.lock().unwrap().as_slice(), [Route::Dm("lead".into()), Route::Dm("lead".into())]);
    let landing = cx.update(|_, cx| cx.try_global::<super::view::Landing>().copied());
    assert_eq!(landing, Some(super::view::Landing { thread: own, from }), "the face opens it at that run too");

    // Later talk in Lead's chat puts the run above the fold; opened from the line, the chat starts at the run.
    {
        let s = api.store.lock().unwrap();
        for n in 0..60 {
            s.add_message(own, "user", "text", &format!("Later note {n}.")).unwrap();
        }
    }
    let (dm, dcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:lead"), cx));
    dcx.update(|window, cx| window.draw(cx).clear(cx));
    dcx.run_until_parked();
    dcx.update(|window, cx| window.draw(cx).clear(cx));
    let lines = items(&dm, dcx);
    let start = super::items::run_start(&lines, from).expect("the run is read in");
    assert_eq!(dm.read_with(dcx, |v, _| v.list.logical_scroll_top().item_ix), start, "the chat opens at the run: {lines:?}");
    assert!(dcx.update(|_, cx| cx.try_global::<super::view::Landing>().is_none()), "it lands once");
}

#[gpui::test]
fn a_pilots_own_chat_holds_its_run_says_a_handoff_once_and_names_the_peer(cx: &mut TestAppContext) {
    let api = boot("gc-own", cx);
    let (_, cx, _, _dir) = asked(cx, &api, "gc-own");
    let own = nova_data::seq_shell::dm::dm_thread(&api.store.lock().unwrap(), "lead").expect("Lead's own chat");
    let (lead, shipper) = (mark(&api, "lead"), mark(&api, "shipper"));
    // Its own chat holds the run: the ask, its steps, its handoff to Shipper and Shipper's answer.
    let run = super::real::items_of(&api, own, true, lead);
    assert!(run.iter().any(|i| matches!(i, Item::Bubble { text, .. } if text.contains("check staging before launch"))), "the ask: {run:?}");
    assert!(run.iter().any(|i| matches!(i, Item::Activity { steps, .. } if !steps.is_empty())), "its steps: {run:?}");
    assert!(run.iter().any(|i| matches!(i, Item::Handoff { to, .. } if *to == shipper)), "its handoff to Shipper: {run:?}");
    assert!(
        run.iter().any(|i| matches!(i, Item::PilotLine { mark: m, text, .. } if *m == shipper && text.as_ref() == "Added both links to the launch checklist.")),
        "Shipper's answer, under Shipper: {run:?}"
    );
    assert!(
        matches!(run.iter().rev().find(|i| matches!(i, Item::PilotLine { .. })), Some(Item::PilotLine { mark: m, .. }) if *m == lead),
        "Lead's report closes its run, under Lead: {run:?}"
    );
    let says = |w: &str| {
        run.iter()
            .filter(|i| match i {
                Item::PilotLine { text, .. } => text.contains(w),
                Item::Handoff { task, .. } => task.contains(w),
                _ => false,
            })
            .count()
    };
    assert_eq!(says("put them in the launch checklist"), 1, "the handoff says its words once: {run:?}");

    // Opened, the peer speaks with its face and name over its answer; Lead's own lines wear neither.
    let (dm, dcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:lead"), cx));
    dcx.update(|window, cx| window.draw(cx).clear(cx));
    let lines = items(&dm, dcx);
    let at = |who: Mark| lines.iter().rposition(|i| matches!(i, Item::PilotLine { mark: m, .. } if *m == who)).unwrap();
    let mut drawn = |sel: &str, ix: usize| dcx.debug_bounds(Box::leak(format!("{sel}-{ix}").into_boxed_str())).is_some();
    assert!(drawn("group-name", at(shipper)), "Shipper's answer wears its name: {lines:?}");
    assert!(drawn("peer-face", at(shipper)), "and its face");
    assert!(!drawn("group-name", at(lead)) && !drawn("peer-face", at(lead)), "Lead's own report wears neither");
}

/// The room scenes' turn: Shipper's report, then Lead's live line, each a post of its own (Max's 03.png), never one
/// hung under the other.
#[gpui::test]
fn a_rooms_live_line_and_reports_stand_on_their_own(cx: &mut TestAppContext) {
    let api = boot("gc-flat", cx);
    let (t, _dir) = channel(&api, "gc-flat");
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
    for live in [true, false] {
        view.update(cx, |v, _| v.set_items(super::items_room(live)));
        let hung: Vec<usize> = view.read_with(cx, |v, _| (0..v.model.items.len()).filter(|&ix| v.item_ui(ix).nested).collect());
        assert!(hung.is_empty(), "nothing hangs under another Pilot's post (live {live}): {hung:?}");
    }
    // The live line is a row of its own at the bottom: Lead's face in the posts' face column, then the words.
    view.update(cx, |v, _| v.set_items(super::items_room(true)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let posts = items(&view, cx);
    let shipper = posts.iter().position(|i| matches!(i, Item::Message { who: Who::Pilot(Mark::Shipper), .. })).unwrap();
    let post: &'static str = Box::leak(format!("msg-row-{shipper}").into_boxed_str());
    let post = cx.debug_bounds(post).expect("Shipper's post");
    let face = cx.debug_bounds("live-face").expect("Lead's face beside its live line");
    assert_eq!(face.left(), post.left(), "the face stands in the posts' face column, not hung under Shipper's post");
    assert!(face.top() >= post.bottom(), "the live line is under the posts");
}

/// The person's line with two mentions side by side, drawn in `key`'s thread: each name is BRAND's mention (never plain
/// @text) and the two never touch.
fn two_mentions_apart(cx: &mut TestAppContext, key: &str, said: &str) {
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(key), cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let lines = items(&view, cx);
    let ix = lines
        .iter()
        .position(|i| match i {
            Item::Bubble { text, .. } => text.as_ref() == said,
            Item::Message { who, body, .. } => super::items::is_me(who) && !body.is_empty(),
            _ => false,
        })
        .unwrap_or_else(|| panic!("{key}: the person's line: {lines:?}"));
    let mut chip = |name: &str| cx.debug_bounds(Box::leak(format!("mention-chip-{ix}-{name}").into_boxed_str()));
    let (lead, shipper) = (chip("Lead"), chip("Shipper"));
    let (Some(lead), Some(shipper)) = (lead, shipper) else { panic!("{key}: each name draws as a mention: {:?}", lines[ix]) };
    assert!(shipper.left() > lead.right(), "{key}: the two mentions never touch: {lead:?} then {shipper:?}");
}

#[gpui::test]
fn two_mentions_side_by_side_read_as_two_names_with_a_gap_in_the_room_and_the_own_chat(cx: &mut TestAppContext) {
    let api = boot("gc-at", cx);
    let (t, _dir) = channel(&api, "gc-at");
    let said = "@Lead @Shipper check every link on staging.";
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", said).unwrap();
        let lead = s.teammate("lead").unwrap().unwrap();
        let own = nova_data::seq_shell::dm::open(&s, &lead, None).unwrap();
        s.add_message(own, "user", "text", said).unwrap();
    }
    two_mentions_apart(cx, &thread_key(t), said);
    two_mentions_apart(cx, "dm:lead", said);
}

/// Control: a DM with a Pilot is unchanged, its steps inline in the DM.
#[gpui::test]
fn a_dm_with_a_pilot_still_shows_its_steps_inline(cx: &mut TestAppContext) {
    let api = boot("gc-dm", cx);
    let _dir = channel(&api, "gc-dm").1;
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:lead"), cx));
    assert!(!view.read_with(cx, |v, _| v.room()), "a DM is no room");
    view.update(cx, |v, cx| v.real_send("Read the checklist.\nTOOL Read {\"file_path\": \"launch/checklist.md\"}".into(), vec![], cx));
    run_out(&view, cx, |_| {});
    let end = items(&view, cx);
    assert!(end.iter().any(|i| matches!(i, Item::Activity { steps, .. } if !steps.is_empty())), "the DM keeps its steps: {end:?}");
}

/// The "Worked for" line scrolled Lead's own chat to the run but left it folded. Opened from the
/// line, the run stands open: every step list in it shows its steps. Control: the same chat opened plainly keeps them
/// folded.
#[gpui::test]
fn the_worked_for_line_lands_on_its_run_unfolded(cx: &mut TestAppContext) {
    let api = boot("gc-land-open", cx);
    let (_, cx, end, _dir) = asked(cx, &api, "gc-land-open");
    cx.update(|_, cx| cx.set_global(nova_shell::Navigator(std::rc::Rc::new(|_, _, _| {}))));
    let folded = |dm: &Entity<ThreadView>, dcx: &mut VisualTestContext| -> (usize, Vec<usize>) {
        dcx.update(|window, cx| window.draw(cx).clear(cx));
        dcx.run_until_parked();
        dcx.update(|window, cx| window.draw(cx).clear(cx));
        dm.read_with(dcx, |v, _| {
            let lists: Vec<(usize, bool)> = v
                .model
                .items
                .iter()
                .enumerate()
                .filter_map(|(ix, i)| match i {
                    Item::Activity { collapsed, steps, .. } if !steps.is_empty() => Some((ix, *collapsed)),
                    Item::Message { work: Some(data::Work { collapsed, .. }), .. } => Some((ix, *collapsed)),
                    _ => None,
                })
                .collect();
            (lists.len(), lists.into_iter().filter(|&(ix, c)| c != v.item_ui(ix).steps_open()).map(|(ix, _)| ix).collect())
        })
    };
    // Control: as stored, the run's steps are folded (a DM draws its steps shut unless the person opens them).
    let own = nova_data::seq_shell::dm::dm_thread(&api.store.lock().unwrap(), "lead").expect("Lead's own chat");
    let stored = super::real::items_of(&api, own, true, mark(&api, "lead"));
    let open = crate::pages::settings::appearance::steps_open(false);
    assert!(
        stored.iter().any(|i| matches!(i, Item::Activity { collapsed, steps, .. } if !steps.is_empty() && *collapsed != open)),
        "control: stored, the run's steps are folded: {stored:?}"
    );
    let lead = end.iter().position(|i| matches!(i, Item::Message { who: Who::Pilot(m), .. } if m.name() == "Lead")).unwrap();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // Max, Nov 30 21:58: no "Worked for" line in a room; the report's name lands in its Pilot's chat at the run.
    let sel: &'static str = Box::leak(format!("pilot-chat-{lead}").into_boxed_str());
    let name = cx.debug_bounds(sel).expect("Lead's name over its report");
    cx.simulate_click(name.center(), Modifiers::none());
    assert!(cx.update(|_, cx| cx.try_global::<super::view::Landing>().is_some()), "the name lands");
    let (dm, dcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:lead"), cx));
    let (lists, shut) = folded(&dm, dcx);
    assert!(lists > 0 && shut.is_empty(), "landed, every step list of the run is open: folded {shut:?} of {lists}");
}
