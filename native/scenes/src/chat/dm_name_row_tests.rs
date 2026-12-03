//! A Pilot's turn in its own DM: the reply is the Pilot's bubble, with no name row over it (the top bar's pill says who
//! this is), even when its run edited a file.
#![cfg(test)]
use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_shell::{Chrome, Route};

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

/// A Pilot named Ana Ruiz, as Settings > Pilots makes one.
fn pilot(api: &nova_data::Api) -> String {
    api.pilot_create(&Draft { name: "Ana Ruiz".into(), agent: "claude".into(), ..Default::default() }).unwrap().id
}

/// One turn as the run stores it: the person's words, the run's `who` row naming `mate`, an edit with its file, a command, the answer.
fn turn(api: &nova_data::Api, thread: i64, mate: &str) {
    let s = api.store.lock().unwrap();
    s.add_message(thread, "user", "text", "Make the header stay put when the page scrolls").unwrap();
    let who = format!(r##"{{"type":"who","agent":"tm:{mate}","teammate":{{"id":"{mate}","name":"Ana Ruiz","role":"","color":"#0A84FF","head":"square"}}}}"##);
    s.add_message(thread, "agent", "who", &who).unwrap();
    s.add_message(thread, "agent", "step", r#"{"type":"step","kind":"edit","label":"Edited","target":"src/Header.css","status":"done","id":"tu_1","added":3,"removed":1}"#).unwrap();
    s.add_message(thread, "agent", "artifact", r#"{"type":"artifact","key":"src/Header.css","title":"Header.css","path":"src/Header.css","kind":"code"}"#).unwrap();
    s.add_message(thread, "agent", "step", r#"{"type":"step","kind":"term","label":"Ran","target":"npm test","status":"done","id":"tu_2"}"#).unwrap();
    s.add_message(thread, "agent", "text", r#"{"type":"text","delta":"Header now stays put on scroll."}"#).unwrap();
    s.add_message(thread, "agent", "done", r#"{"type":"done","summary":"ok"}"#).unwrap();
}

/// The name rows drawn over the chat's lines: a message's (`msg-name-<ix>`) or a group member's (`group-name-<ix>`).
fn name_rows(vcx: &mut VisualTestContext) -> Vec<String> {
    (0..12)
        .flat_map(|ix| [format!("msg-name-{ix}"), format!("group-name-{ix}")])
        .filter(|sel| vcx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).is_some())
        .collect()
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(1200.), px(800.)));
    settle(vcx);
    vcx
}

/// Shot 04 of verify-nova's coding-thread.txt: after a Pilot's turn in its DM, its face and name stood on a row of their
/// own over the answer's bubble: the edited file's artifact made an empty reply for the file to hang on, as a channel
/// does, and an empty reply draws only its name row.
#[gpui::test]
fn a_pilots_reply_in_its_own_dm_has_no_name_row(cx: &mut TestAppContext) {
    let api = boot("dm-name-row", cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    turn(&api, dm, &mate);
    let vcx = open(cx, Route::Dm(mate.into()));
    let bubbles = (0..12).filter(|ix| vcx.debug_bounds(Box::leak(format!("bubble-{ix}").into_boxed_str())).is_some()).count();
    assert_eq!(bubbles, 2, "control: the person's bubble and the answer's are drawn");
    assert_eq!(name_rows(vcx), Vec::<String>::new(), "no name row over a Pilot's own reply in its DM");
}

/// Control: in a channel the same turn's reply is a post, and a post names its sender.
#[gpui::test]
fn a_pilots_reply_in_a_channel_still_names_it(cx: &mut TestAppContext) {
    let api = boot("dm-name-row-channel", cx);
    let mate = pilot(&api);
    let c = {
        let s = api.store.lock().unwrap();
        let c = s.create_thread_as("Studio", "claude", None, "project", None).unwrap();
        s.add_thread_person(c, "me", "Bo Chen").unwrap();
        s.add_thread_teammate(c, &mate, "me").unwrap().expect("the Pilot joins");
        c
    };
    turn(&api, c, &mate);
    let vcx = open(cx, Route::Channel(crate::real::thread_key(c).into()));
    assert!(!name_rows(vcx).is_empty(), "a reply in a channel names its sender");
}

/// The turn's own rows in order, each as its kind and speaker: the lines a person reads. Rows only a reopen draws (the
/// day, Seen) and the app's own notices are left out, and so are ids: a DM's live rows have none until it is opened
/// again (a channel's do).
fn shape(items: &[super::data::Item]) -> Vec<String> {
    use super::data::{Item, Who};
    items
        .iter()
        .filter_map(|i| match i {
            Item::Bubble { .. } => Some("person's bubble".to_string()),
            Item::Message { who: Who::Person { .. }, .. } => Some("person's post".to_string()),
            Item::Message { who: Who::Pilot(_), body, work, .. } => Some(format!("Pilot's post, {} words, work {}", body.len(), work.is_some())),
            Item::Activity { steps, .. } => Some(format!("work line, {} steps", steps.len())),
            Item::PilotLine { text, .. } => Some(format!("Pilot's bubble: {text}")),
            _ => None,
        })
        .collect()
}

/// The fake's Edit call (`TOOL` lines, tests/fixtures/fake-bins/fake-claude): reported as Claude reports it, nothing written.
const EDIT: &str = r#"TOOL Edit {"file_path": "src/Header.css", "old_string": "a", "new_string": "b"}"#;

/// A real turn on the fake Claude that edits a file (its Edit call sends the file's artifact), sent in `key`'s chat:
/// the items the live view drew, then the items the same chat draws opened again from the store.
fn live_and_reopened(cx: &mut TestAppContext, key: String, to: &str) -> (Vec<String>, Vec<String>) {
    let (view, vcx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(super::data::source(cx).thread(&key), cx));
    let composer = view.read_with(vcx, |v, _| v.composer.clone());
    composer.update(vcx, |c, cx| {
        c.set_text(&format!("{to}Make the header stay put\n{EDIT}"), cx);
        c.send(cx);
    });
    // A DM's run ends on its receipt, after the edit gate's second turn: everything is stored by then. A channel's ends
    // on the Pilot's post.
    let done = |i: &super::data::Item| matches!(i, super::data::Item::Receipt(_) | super::data::Item::Message { who: super::data::Who::Pilot(_), .. });
    let mut ended = false;
    for _ in 0..600 {
        vcx.run_until_parked();
        ended = view.read_with(vcx, |v, _| v.turn.is_idle() && v.model.items.iter().any(done));
        if ended {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(ended, "the turn ended in 30 s: {:?}", view.read_with(vcx, |v, _| shape(&v.model.items)));
    vcx.run_until_parked();
    let live = view.read_with(vcx, |v, _| v.model.items.clone());
    let again = vcx.update(|_, cx| super::data::source(cx).thread(&key)).items;
    (shape(&live), shape(&again))
}

/// The defect class behind the name row: the live view and a reopen drew the same turn differently (the edited file's
/// artifact made an empty reply live only). The same turn in a Pilot's DM draws, live and reopened alike, the person's
/// bubble, the edit's work line and the answer's bubble last, with no reply post. Not compared: whether the words said
/// before the edit fold into the work line. A reopen replays the file's artifact before rows of the same millisecond, so
/// when it ties with its own Edit step those words stay a bubble; a Pilot's own chat needs that order for a coding
/// thread's card (`coding_thread_work_tests`).
#[gpui::test]
fn a_dm_turn_that_edits_a_file_draws_the_same_live_and_reopened(cx: &mut TestAppContext) {
    let api = boot("dm-name-row-live", cx);
    cx.executor().allow_parking();
    let mate = pilot(&api);
    api.teammate_dm(mate.clone(), None).unwrap();
    let (live, again) = live_and_reopened(cx, format!("dm:{mate}"), "");
    for (how, rows) in [("live", &live), ("reopened", &again)] {
        assert_eq!(rows.first().map(String::as_str), Some("person's bubble"), "{how}: {rows:?}");
        assert!(rows.iter().any(|k| k.starts_with("work line")), "{how}, the edit's work line: {rows:?}");
        assert!(rows.last().is_some_and(|k| k.starts_with("Pilot's bubble: ")), "{how}, the answer's bubble last: {rows:?}");
        assert!(!rows.iter().any(|k| k.starts_with("Pilot's post")), "{how}, no reply post in a DM: {rows:?}");
    }
    assert_eq!(live.last(), again.last(), "the same answer, live and reopened");
}

/// Control: in a channel the same turn is the Pilot's post (its work stays in its own chat), live and reopened alike.
#[gpui::test]
fn a_channel_turn_that_edits_a_file_draws_the_same_live_and_reopened(cx: &mut TestAppContext) {
    let api = boot("dm-name-row-live-channel", cx);
    cx.executor().allow_parking();
    let mate = pilot(&api);
    let c = {
        let s = api.store.lock().unwrap();
        let c = s.create_thread_as("Studio", "claude", None, "project", None).unwrap();
        s.add_thread_person(c, "me", "Bo Chen").unwrap();
        s.add_thread_teammate(c, &mate, "me").unwrap().expect("the Pilot joins");
        c
    };
    let (live, again) = live_and_reopened(cx, crate::real::thread_key(c), "@Ana Ruiz ");
    assert!(live.iter().any(|k| k.starts_with("Pilot's post")), "the Pilot's reply post: {live:?}");
    assert_eq!(live, again, "live and reopened");
}

/// `turns` of [`turn`] in a fresh Pilot's DM, the DM opened in a window: its name rows and its bubbles.
fn reopened_after(cx: &mut TestAppContext, tag: &str, turns: usize) -> (Vec<String>, usize) {
    let api = boot(tag, cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    for _ in 0..turns {
        turn(&api, dm, &mate);
    }
    let vcx = open(cx, Route::Dm(mate.into()));
    let bubbles = (0..40).filter(|ix| vcx.debug_bounds(Box::leak(format!("bubble-{ix}").into_boxed_str())).is_some()).count();
    (name_rows(vcx), bubbles)
}

/// Each edit turn's empty reply was dropped after the count of the rows' items was taken: the tail's start then lay past
/// the end and the reopen panicked (`range end index 9 out of range for slice of length 8`).
#[gpui::test]
fn a_dm_with_two_edit_turns_reopens_with_no_name_row(cx: &mut TestAppContext) {
    assert_eq!(reopened_after(cx, "dm-name-row-two", 2), (vec![], 4), "two turns: four bubbles, no name row");
}

#[gpui::test]
fn a_dm_with_three_edit_turns_reopens_with_no_name_row(cx: &mut TestAppContext) {
    assert_eq!(reopened_after(cx, "dm-name-row-three", 3), (vec![], 6), "three turns: six bubbles, no name row");
}

/// A turn stopped after its edit: no answer, so no Seen to fill the count back in.
#[gpui::test]
fn a_dm_turn_stopped_after_its_edit_reopens(cx: &mut TestAppContext) {
    let api = boot("dm-name-row-stopped", cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "Make the header stay put").unwrap();
        let who = format!(r##"{{"type":"who","agent":"tm:{mate}","teammate":{{"id":"{mate}","name":"Ana Ruiz","role":"","color":"#0A84FF","head":"square"}}}}"##);
        s.add_message(dm, "agent", "who", &who).unwrap();
        s.add_message(dm, "agent", "step", r#"{"type":"step","kind":"edit","label":"Edited","target":"src/Header.css","status":"done","id":"tu_1","added":3,"removed":1}"#).unwrap();
        s.add_message(dm, "agent", "artifact", r#"{"type":"artifact","key":"src/Header.css","title":"Header.css","path":"src/Header.css","kind":"code"}"#).unwrap();
        s.add_message(dm, "agent", "exit", r#"{"type":"exit","code":130,"duration_ms":40,"stderr_tail":""}"#).unwrap();
    }
    let vcx = open(cx, Route::Dm(mate.into()));
    assert_eq!(name_rows(vcx), Vec::<String>::new());
}

/// Two whole edit turns, then one stopped after its edit: the third bare reply sits among the rows' items but past the
/// count left once the first two came off it, and it must come off too. With no answer nothing trails the rows.
#[gpui::test]
fn a_dm_with_two_edit_turns_then_one_stopped_reopens(cx: &mut TestAppContext) {
    use super::data::Item;
    let api = boot("dm-name-row-two-stopped", cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    turn(&api, dm, &mate);
    turn(&api, dm, &mate);
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "Make the footer stay put").unwrap();
        let who = format!(r##"{{"type":"who","agent":"tm:{mate}","teammate":{{"id":"{mate}","name":"Ana Ruiz","role":"","color":"#0A84FF","head":"square"}}}}"##);
        s.add_message(dm, "agent", "who", &who).unwrap();
        s.add_message(dm, "agent", "step", r#"{"type":"step","kind":"edit","label":"Edited","target":"src/Footer.css","status":"done","id":"tu_3","added":2,"removed":0}"#).unwrap();
        s.add_message(dm, "agent", "artifact", r#"{"type":"artifact","key":"src/Footer.css","title":"Footer.css","path":"src/Footer.css","kind":"code"}"#).unwrap();
    }
    let base = crate::real::mark_of(&api.store.lock().unwrap().teammate(&mate).unwrap().unwrap());
    let (items, drawn) = super::real::items_drawn(&api, dm, true, base, None).expect("the DM draws");
    let trailing = items.iter().rev().take_while(|i| matches!(i, Item::Seen { .. })).count();
    assert_eq!((drawn.len, drawn.tail), (items.len(), trailing), "the tail is the items after the rows: {items:?}");
    let vcx = open(cx, Route::Dm(mate.into()));
    assert_eq!(name_rows(vcx), Vec::<String>::new());
}

/// What a reopen drew says which items trail its rows: "Seen" is one of them, so the next turn's rows replace it and the
/// chat ends on exactly one Seen, after the last bubble.
#[gpui::test]
fn a_dm_turn_appended_after_a_reopen_ends_on_one_seen(cx: &mut TestAppContext) {
    use super::data::Item;
    let api = boot("dm-name-row-seen", cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    turn(&api, dm, &mate);
    let base = crate::real::mark_of(&api.store.lock().unwrap().teammate(&mate).unwrap().unwrap());
    let (mut items, drawn) = super::real::items_drawn(&api, dm, true, base, None).expect("the DM draws");
    assert!(matches!(items.last(), Some(Item::Seen { .. })), "{items:?}");
    assert_eq!(drawn.tail, 1, "Seen trails the rows: {drawn:?}");
    turn(&api, dm, &mate);
    let more = super::real::items_drawn(&api, dm, true, base, Some(drawn)).expect("the next turn's rows");
    super::real::append_drawn(&mut items, drawn, more);
    let seen: Vec<usize> = items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Seen { .. })).map(|(k, _)| k).collect();
    assert_eq!(seen, [items.len() - 1], "one Seen, last: {items:?}");
}

/// Main had the same miscount through `fold_files` alone: a doc the Pilot wrote after its answer is a reply of its own
/// that joins the answer, one item fewer than the rows made. Two such turns in a DM, reopened.
#[gpui::test]
fn a_dm_with_two_turns_that_each_wrote_a_doc_reopens(cx: &mut TestAppContext) {
    let api = boot("dm-name-row-docs", cx);
    let mate = pilot(&api);
    let dm = api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    for n in 0..2 {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "Write the plan").unwrap();
        s.add_message(dm, "agent", "text", r#"{"type":"text","delta":"The plan is in plan.md."}"#).unwrap();
        let doc = format!("plan-{n}.md");
        s.add_artifact(dm, &doc, "plan", &doc, "markdown", "markdown", "# Plan").unwrap();
        s.add_message(dm, "agent", "done", r#"{"type":"done","summary":"ok"}"#).unwrap();
    }
    let base = crate::real::mark_of(&api.store.lock().unwrap().teammate(&mate).unwrap().unwrap());
    let (items, drawn) = super::real::items_drawn(&api, dm, true, base, None).expect("the DM draws");
    assert!(drawn.tail <= items.len() && drawn.len == items.len(), "{drawn:?} for {} items", items.len());
    assert!(matches!(items[drawn.kept()..].first(), Some(super::data::Item::Seen { .. })), "the tail starts at Seen: {items:?} {drawn:?}");
}
