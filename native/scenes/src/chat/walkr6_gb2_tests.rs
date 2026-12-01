//! A message's files sit under its words, inside its block, on every chat surface (Max: "these file drops these should
//! absolutely just sit under the message always"); "Seen" stands flush with the bubble it is under ("I don't know why
//! that isn't just like center left"); two Pilots' talk is drawn as bubbles with the Markdown inside them ("it should
//! just be in pills right... same way crockbot did that"). Each test fails on c5bb6a268 but the controls
//! (`a_file_after_someone_elses_message_keeps_its_row`).
#![cfg(test)]
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;

use super::data::{self, ChatSource, Item, Who};
use super::view::ThreadView;

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn person(text: &str) -> Item {
    Item::Bubble { text: text.to_string().into(), attachment: None, screenshot: false, id: None, reactions: vec![], quote: None, spans: vec![] }
}

fn line(m: Mark, text: &str) -> Item {
    Item::PilotLine { mark: m, text: text.to_string().into(), citations: vec![], question: None, id: None, reactions: vec![] }
}

fn files(m: Mark, keys: &[&str]) -> Item {
    let mut i = Item::message(Who::Pilot(m), "4:03 PM", vec![]);
    if let Item::Message { products, .. } = &mut i {
        *products = keys.iter().map(|k| super::products::artifact_chip(k, k, "", "markdown")).collect();
    }
    i
}

fn said(m: Mark, text: &str) -> Item {
    Item::message(Who::Pilot(m), "4:03 PM", vec![data::t(text)])
}

fn carried(i: &Item) -> Vec<String> {
    match i {
        Item::Message { products, .. } => products.iter().map(|p| p.name.to_string()).collect(),
        _ => vec![],
    }
}

fn words(i: &Item) -> String {
    match i {
        Item::Message { body, .. } => body.iter().map(|s| match s { data::Span::Text(x) => x.to_string(), _ => String::new() }).collect(),
        Item::PilotLine { text, .. } => text.to_string(),
        _ => String::new(),
    }
}

/// Files that came as their own row of the turn join the Pilot's message in that turn, whether they came before its
/// words (Max's 1626-02: the chips stood over "The plan is ready") or after them; nothing of the turn is a block of
/// files alone.
#[test]
fn files_join_their_authors_message_in_the_turn() {
    let p = Mark::Pilot(0);
    let mut dm = vec![person("make the plan"), line(p, "On it."), files(p, &["plan", "items"]), line(p, "The plan is ready.")];
    super::real::fold_files(&mut dm);
    assert_eq!(dm.len(), 3, "no block of files alone: {dm:?}");
    assert_eq!((words(&dm[2]), carried(&dm[2])), ("The plan is ready.".to_string(), vec!["plan".to_string(), "items".to_string()]), "under the turn's last words: {dm:?}");
    assert!(carried(&dm[1]).is_empty());

    // A channel: the files came after the words, past another row.
    let relay = Item::Relay { by: p, out: true, pilots: vec![(Mark::Pilot(1), Some(4))] };
    let mut room = vec![person("make the plan"), said(p, "Here it is."), relay, files(p, &["plan"])];
    super::real::fold_files(&mut room);
    assert_eq!(room.len(), 3, "{room:?}");
    assert_eq!(carried(&room[1]), ["plan"]);

    // Control: files with no words of their author in the turn stay a block of their own; another turn's words never
    // take them.
    let mut alone = vec![person("one"), line(p, "Done."), person("two"), files(p, &["plan"])];
    super::real::fold_files(&mut alone);
    assert_eq!(alone.len(), 4, "{alone:?}");
    assert_eq!(carried(&alone[3]), ["plan"]);
}

fn dm_view(cx: &mut TestAppContext, items: Vec<Item>) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    view.update(vcx, |v, _| v.set_items(items));
    frames(vcx);
    (view, vcx)
}

fn at(vcx: &mut VisualTestContext, sel: String) -> Bounds<Pixels> {
    let s: &'static str = Box::leak(sel.clone().into_boxed_str());
    vcx.debug_bounds(s).unwrap_or_else(|| panic!("{sel} is drawn"))
}

/// In a Pilot's DM a message's files sit right under its bubble, from its left edge, with no name over them.
#[gpui::test]
fn a_dm_bubbles_files_sit_under_it(cx: &mut TestAppContext) {
    let p = Mark::Lead;
    let mut m = said(p, "The plan is ready.");
    if let (Item::Message { products, .. }, Item::Message { products: f, .. }) = (&mut m, files(p, &["plan"])) {
        *products = f;
    }
    let (view, vcx) = dm_view(cx, vec![person("make the plan"), m]);
    assert!(view.read_with(vcx, |v, _| v.model.kind.direct()));
    let bubble = at(vcx, "bubble-1".into());
    let chip = at(vcx, "made-1-0".into());
    assert!(chip.top() >= bubble.bottom(), "under the words: {bubble:?} {chip:?}");
    assert!((chip.left() - bubble.left()).abs() < px(1.0), "from the bubble's edge: {bubble:?} {chip:?}");
    assert!(chip.top() - bubble.bottom() < px(16.), "close under it, one block: {bubble:?} {chip:?}");
}

use gpui::px;

/// "Seen" stands flush with the bubble it is under: the Pilot's left edge.
#[gpui::test]
fn seen_is_flush_with_the_pilots_bubble(cx: &mut TestAppContext) {
    let (_, vcx) = dm_view(cx, vec![person("make the plan"), line(Mark::Lead, "The plan is ready."), Item::Seen { mine: false }]);
    let (bubble, seen) = (at(vcx, "bubble-1".into()), at(vcx, "seen".into()));
    assert!((seen.left() - bubble.left()).abs() < px(1.0), "{bubble:?} {seen:?}");
}

/// Under the person's own bubble, "Seen" ends where it ends.
#[gpui::test]
fn seen_is_flush_with_the_persons_bubble(cx: &mut TestAppContext) {
    let (_, vcx) = dm_view(cx, vec![line(Mark::Lead, "Hi."), person("make the plan"), Item::Seen { mine: true }]);
    let (bubble, seen) = (at(vcx, "bubble-1".into()), at(vcx, "seen".into()));
    assert!((seen.right() - bubble.right()).abs() < px(1.0), "{bubble:?} {seen:?}");
}

/// A bubble's Markdown is drawn as Markdown (a list is a list, never its dashes; a link is its words), as in the rest of
/// the chat; plain words stay plain (control).
#[gpui::test]
fn a_bubbles_markdown_is_drawn(cx: &mut TestAppContext) {
    let (_, vcx) = dm_view(
        cx,
        vec![
            person("what is open?"),
            said(Mark::Lead, "Open:\n\n- the landing pages\n- the retest"),
            person("and the plan?"),
            said(Mark::Lead, "It is ready: [Sprint plan](https://docs.example/plan)."),
            person("thanks"),
            said(Mark::Lead, "Any time."),
        ],
    );
    at(vcx, "bubble-1".into());
    at(vcx, "bubble-md-1".into());
    at(vcx, "bubble-md-3".into());
    assert!(vcx.debug_bounds("bubble-md-5").is_none(), "plain words stay plain");
}

/// Two Pilots' talk is drawn as a direct thread's bubbles, each Pilot named over its own.
#[test]
fn the_talk_is_bubbles() {
    let model = super::thread_panel::talk_model(&data::Fixtures.thread("dm:Lead"), Mark::Lead, Mark::Scout, 7, vec![]);
    assert_eq!(model.kind, super::data::Kind::Group, "bubbles with each sender's name, as a group chat draws them");
}


/// Max's 1626-04 (two "Open items" rows, one "No messages yet"): a Pilot's DM that asked two Pilots has one sub-thread
/// each, and no other; the one that answered says its answer's first line, never "No messages yet".
#[gpui::test]
fn a_pilots_answered_sub_thread_says_its_answer_in_the_sidebar(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_temp("gb2-sidebar"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mate = |id: &str, name: &str| {
        let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({"id": id, "name": name, "agent": "claude"})).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        t
    };
    mate("planner", "Planner");
    let dm = api.teammate_dm("planner".into(), None).unwrap()["thread_id"].as_i64().unwrap();
    let mut subs = vec![];
    for (id, name, answer) in [("ada", "Ada", Some("Ada here. Three things are open.\n\n- the pages")), ("bo", "Bo", None)] {
        let t = mate(id, name);
        let s = api.store.lock().unwrap();
        let sub = s.create_thread_as("Open items", "claude", Some(dm), "chat", None).unwrap();
        s.add_message_by(sub, "user", "text", "Send me what is open.", Some("mate:planner")).unwrap();
        s.add_message(sub, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t)).unwrap();
        if let Some(a) = answer {
            s.add_message(sub, "agent", "text", a).unwrap();
        }
        s.set_status(sub, if answer.is_some() { "done" } else { "running" }).unwrap();
        subs.push(sub);
    }
    let m = crate::real::sidebar(&api);
    let rows: Vec<(String, Option<String>)> =
        m.sections.iter().flat_map(|s| s.channels.iter()).filter(|c| c.name.as_ref() == "Open items").map(|c| (c.key.to_string(), c.line.as_ref().map(|l| l.to_string()))).collect();
    assert_eq!(rows.len(), 2, "one row per Pilot asked, no extra: {rows:?}");
    let line = |sub: i64| rows.iter().find(|r| r.0 == format!("t{sub}")).and_then(|r| r.1.clone());
    assert_eq!(line(subs[0]).as_deref(), Some("Ada here. Three things are open."), "{rows:?}");
    assert_eq!(line(subs[1]).as_deref(), Some("Working"), "control: the one still at work says so");
}

fn people_dm<'a>(cx: &'a mut TestAppContext, file_after: &[(usize, &str, &str)]) -> &'a mut VisualTestContext {
    use nova_data::peers::Entry;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let mut f = super::peer::dm_fixture();
    // Each file goes right after the entry at that place, sent by `from`.
    for (n, (at, from, name)) in file_after.iter().enumerate().rev() {
        f.entries.insert(at + 1, Entry::Artifact { host_seq: 100 + n as i64, from: from.to_string(), hash: format!("h{n}"), name: name.to_string(), mime: "application/pdf".into(), size: 2048 });
    }
    super::peer::stage(f);
    let (_view, vcx) = cx.add_window_view(|_, cx| super::peer::PeerView::new("c2", cx));
    vcx.run_until_parked();
    vcx
}

/// In a people DM a file someone sends right after their message sits under that bubble, on its side, inside its row;
/// no "shared a file" row of its own.
#[gpui::test]
fn a_people_dms_file_sits_under_its_senders_bubble(cx: &mut TestAppContext) {
    // Priya's "Alex wants it on staging" (1) then her file (2); Jordan's "Pushing it to staging now." (3, 4 once the
    // first file is in) then his (5).
    let vcx = people_dm(cx, &[(1, "priya", "copy.pdf"), (3, "jordan", "build.pdf")]);
    let (bubble, row, chip) = (at(vcx, "peer-bubble-1".into()), at(vcx, "peer-msg-1".into()), at(vcx, "peer-file-chip-2".into()));
    assert!(chip.top() >= bubble.bottom() && row.contains(&chip.center()), "under Priya's bubble, in its row: {bubble:?} {chip:?} {row:?}");
    assert!((chip.left() - bubble.left()).abs() < px(1.0), "from its edge: {bubble:?} {chip:?}");
    assert!(vcx.debug_bounds("peer-msg-2").is_none(), "no row of its own");
    let (mine, chip) = (at(vcx, "peer-bubble-4".into()), at(vcx, "peer-file-chip-5".into()));
    assert!(chip.top() >= mine.bottom() && (chip.right() - mine.right()).abs() < px(1.0), "the person's own on the right: {mine:?} {chip:?}");
}

/// A file with no message of its sender just before it keeps its own row (control).
#[gpui::test]
fn a_file_after_someone_elses_message_keeps_its_row(cx: &mut TestAppContext) {
    let vcx = people_dm(cx, &[(2, "priya", "copy.pdf")]);
    assert!(vcx.debug_bounds("peer-msg-3").is_some(), "after Jordan's line, Priya's file is its own row");
}

/// From the store: a Pilot's last words with the files it made in that turn are one bubble with its files under it and
/// "Seen" under that, even with sub-threads started in the turn (their record is the "Messaged" line, not a replies card).
#[gpui::test]
fn a_dm_reply_with_files_keeps_its_bubble_and_seen(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_temp("gb2-files-seen"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({"id": "planner", "name": "Planner", "agent": "claude"})).unwrap();
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let dm = api.teammate_dm("planner".into(), None).unwrap()["thread_id"].as_i64().unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "make the plan").unwrap();
        let sub = s.create_thread_as("Open items", "claude", Some(dm), "chat", None).unwrap();
        s.add_message(sub, "agent", "text", "Three things are open.").unwrap();
        s.add_artifact(dm, "plan", "Sprint plan", "", "doc", "markdown", "words").unwrap();
        s.add_message(dm, "agent", "text", "The plan is ready.").unwrap();
    }
    let items = cx.update(|cx| super::data::source(cx).thread("dm:planner").items);
    let n = items.len();
    assert_eq!(items.last(), Some(&Item::Seen { mine: false }), "{items:?}");
    assert!(
        matches!(&items[n - 2], Item::Message { products, replies: None, .. } if products.len() == 1) && words(&items[n - 2]) == "The plan is ready.",
        "the words with their file, no replies card: {items:?}"
    );
}
