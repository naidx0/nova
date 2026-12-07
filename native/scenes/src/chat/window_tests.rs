//! A2: a long chat opens one page of store rows and loads earlier ones as the reader scrolls up.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;

use super::data::{self, Item};
use super::view::ThreadView;

/// The agreed first page: the newest 150 store rows.
const FIRST_PAGE: usize = 150;
/// The agreed page an earlier load reads: 200 store rows.
const EARLIER_PAGE: usize = 200;

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn init(cx: &mut TestAppContext, name: &str) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(name), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn rows(api: &nova_data::Api, t: i64, from: usize, to: usize) {
    let s = api.store.lock().unwrap();
    for i in from..to {
        s.add_message(t, if i % 2 == 0 { "user" } else { "agent" }, "text", &format!("row-{i:05}")).unwrap();
    }
}

fn open(key: String, cx: &mut TestAppContext) -> (Entity<ThreadView>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(move |_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    frames(cx);
    (view, cx)
}

fn drawn(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> super::real::Drawn {
    view.read_with(cx, |v, _| v.model.real.as_ref().and_then(|r| r.drawn)).expect("a stored read")
}

fn pill(items: &[Item]) -> bool {
    matches!(items.first(), Some(Item::System(s)) if s.as_ref() == super::real::OLDER)
}

/// The rows drawn, by their "row-" text, oldest first.
fn drawn_rows(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|it| {
            let d = format!("{it:?}");
            d.find("row-").map(|p| d[p..p + 9].to_string())
        })
        .collect()
}

/// A 10,000-row thread opens on one page of store rows, never the whole thread.
#[gpui::test]
fn a_10k_row_thread_opens_reading_one_page_of_rows(cx: &mut TestAppContext) {
    let api = init(cx, "a2-open");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 10_000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let d = drawn(&view, cx);
    assert!(d.read <= FIRST_PAGE + 1, "the open read {} store rows", d.read);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(pill(&items), "older rows wait under the pill: {:?}", &items[..2]);
    assert_eq!(drawn_rows(&items).last().map(String::as_str), Some("row-09999"), "the newest row is drawn");
}

/// The authors and products a read takes are the drawn page's, not the whole thread's.
#[gpui::test]
fn authors_and_products_are_read_for_the_page_only(cx: &mut TestAppContext) {
    let api = init(cx, "a2-side");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
    let add = |from: usize, to: usize| {
        let s = api.store.lock().unwrap();
        for i in from..to {
            s.add_message_by(t, "agent", "text", &format!("row-{i:05}"), Some("agent:claude")).unwrap();
        }
    };
    add(0, 600);
    pause();
    api.store.lock().unwrap().add_artifact(t, "old.md", "Old plan", "old.md", "doc", "markdown", "old").unwrap();
    pause();
    add(600, 950);
    pause();
    api.store.lock().unwrap().add_artifact(t, "new.md", "New plan", "new.md", "doc", "markdown", "new").unwrap();
    pause();
    add(950, 1000);
    let (items, d) = super::real::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
    let got = format!("{items:?}");
    assert!(got.contains("New plan") && !got.contains("Old plan"), "control: the page's product only: {got}");
    assert!(d.side <= FIRST_PAGE + 1, "the read took {} author and product rows for {} drawn rows", d.side, d.read);
}

/// A DM: older talk, one turn whose 200 steps cross the first page's top edge, then newer talk.
fn crossing_turn(api: &nova_data::Api) -> String {
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    rows(api, dm, 0, 200);
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "row-turn0 check every file").unwrap();
        for i in 0..200 {
            let step = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": format!("step-{i:03}.md"), "status": "done", "id": format!("s{i}") });
            s.add_message(dm, "agent", "step", &step.to_string()).unwrap();
        }
        s.add_message(dm, "agent", "text", "row-turn1 all read").unwrap();
    }
    rows(api, dm, 300, 310);
    format!("dm:{}", mate.id)
}

/// The earlier page lands over the drawn rows with the turn that crosses the seam folded once, one Day divider, and
/// the result the same as a full read of the wider range; the load reads its page, not the whole range.
#[gpui::test]
fn a_run_across_the_seam_folds_once_with_one_day_divider(cx: &mut TestAppContext) {
    let api = init(cx, "a2-seam");
    let key = crossing_turn(&api);
    let (view, cx) = open(key, cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(pill(&items), "the turn's steps start above the first page: {:?}", &items[..2]);
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let (items, from, id) = view.read_with(cx, |v, _| (v.model.items.clone(), v.from, v.model.real.as_ref().and_then(|r| r.thread_id)));
    let d = drawn(&view, cx);
    assert!(d.read <= EARLIER_PAGE + FIRST_PAGE, "the load read {} store rows", d.read);
    let days = items.iter().filter(|i| matches!(i, Item::Day(_))).count();
    assert_eq!(days, 1, "one Day divider: {:?}", items.iter().filter(|i| matches!(i, Item::Day(_))).collect::<Vec<_>>());
    let holding = |s: &str| items.iter().filter(|i| format!("{i:?}").contains(s)).count();
    assert_eq!((holding("step-000.md"), holding("step-199.md")), (1, 1), "the turn's steps are drawn once each");
    let run = items.iter().position(|i| format!("{i:?}").contains("step-000.md"));
    assert_eq!(run, items.iter().position(|i| format!("{i:?}").contains("step-199.md")), "in one fold");
    let mut full = super::real::items_range(&api, id.unwrap(), true, view.read_with(cx, |v, _| v.base_mark()), None, from, super::real::PAGE).unwrap().0;
    super::items::settle_waits(&mut full);
    assert_eq!(format!("{items:?}"), format!("{full:?}"), "the same as a full read of the range");
}

/// A hand scroll near the top loads the earlier page by itself, and the row on top keeps its y within 1 px; a
/// scroll the app makes there loads nothing.
#[gpui::test]
fn scrolling_near_the_top_loads_earlier_rows_and_keeps_the_top_row(cx: &mut TestAppContext) {
    let api = init(cx, "a2-auto");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let before = view.read_with(cx, |v, _| v.model.items.len());
    view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: 3, offset_in_item: gpui::px(0.) }));
    frames(cx);
    assert_eq!(view.read_with(cx, |v, _| v.model.items.len()), before, "control: the app's own scroll loads nothing");
    let (row, y0, at) = view.read_with(cx, |v, _| {
        let top = v.list.logical_scroll_top().item_ix;
        let b = v.list.bounds_for_item(top).expect("the top row is drawn");
        (format!("{:?}", v.model.items[top]), f32::from(b.origin.y), b.center())
    });
    let delta = 6.;
    cx.simulate_event(gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(delta))),
        modifiers: Default::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: Default::default(),
    });
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(items.len() > before, "the earlier page landed: {} -> {}", before, items.len());
    assert!(drawn_rows(&items).first().is_some_and(|r| r.as_str() < "row-00850"), "{:?}", drawn_rows(&items).first());
    let g = items.iter().position(|i| format!("{i:?}") == row).expect("the top row is still drawn");
    let y1 = view.read_with(cx, |v, _| v.list.bounds_for_item(g)).map(|b| f32::from(b.origin.y));
    assert!(y1.is_some_and(|y| (y - (y0 + delta)).abs() <= 1.), "the top row stays where the scroll left it: {} -> {y1:?}", y0 + delta);
}

/// A view widened by earlier loads trims back to the newest page once it rests on the tail; one up the thread keeps
/// its rows.
#[gpui::test]
fn a_view_resting_on_the_tail_trims_to_the_newest_page(cx: &mut TestAppContext) {
    let api = init(cx, "a2-trim");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    for _ in 0..2 {
        view.update(cx, |v, cx| v.load_earlier(cx));
        frames(cx);
    }
    let wide = view.read_with(cx, |v, _| drawn_rows(&v.model.items).len());
    assert!(wide > FIRST_PAGE + EARLIER_PAGE, "control: two loads widened the view: {wide}");
    // Up the thread: nothing is trimmed under the reader.
    view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: 3, offset_in_item: gpui::px(0.) }));
    frames(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(31));
    frames(cx);
    assert_eq!(view.read_with(cx, |v, _| drawn_rows(&v.model.items).len()), wide, "a reader up the thread keeps the rows");
    // Back on the tail and resting.
    view.update(cx, |v, _| v.list.scroll_to_end());
    frames(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(31));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    let kept = drawn_rows(&items);
    assert!(kept.len() <= FIRST_PAGE, "trimmed to the newest page: {} rows", kept.len());
    assert!(pill(&items) && kept.last().map(String::as_str) == Some("row-00999"), "the pill and the newest row: {:?}", &items[..2]);
}

/// A widened view the chat store lets go (more than its kept views) trims to the newest page.
#[gpui::test]
fn a_view_let_go_trims_to_the_newest_page(cx: &mut TestAppContext) {
    let api = init(cx, "a2-let-go");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let key = crate::real::thread_key(t);
    let view = cx.update(|cx| super::thread(&key, cx));
    cx.run_until_parked();
    view.update(cx, |v, cx| v.load_earlier(cx));
    let wide = view.read_with(cx, |v, _| drawn_rows(&v.model.items).len());
    assert!(wide > FIRST_PAGE, "control: the load widened the view: {wide}");
    for i in 0..super::KEPT_VIEWS {
        let other = api.create_thread(format!("Other {i}"), "claude".into(), None, None, None).unwrap();
        cx.update(|cx| super::thread(&crate::real::thread_key(other), cx));
        cx.run_until_parked();
    }
    assert!(view.read_with(cx, |v, _| drawn_rows(&v.model.items).len()) <= FIRST_PAGE, "the view let go keeps one page");
}

// ---- Loads while a turn runs, at a seam, and what the view holds across them ----

fn full_read(api: &nova_data::Api, view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<Item> {
    let (from, id, dm, base) = view.read_with(cx, |v, _| (v.from, v.model.real.as_ref().and_then(|r| r.thread_id).unwrap(), v.model.kind == super::data::Kind::Dm, v.base_mark()));
    let mut full = super::real::items_range(api, id, dm, base, None, from, super::real::PAGE).unwrap().0;
    super::items::settle_waits(&mut full);
    full
}

fn quote_of(items: &[Item], text: &str) -> Option<Option<data::Quote>> {
    items.iter().find_map(|i| match i {
        Item::Message { quote, .. } | Item::Bubble { quote, .. } if format!("{i:?}").contains(text) => Some(quote.clone()),
        _ => None,
    })
}

fn row_ids(api: &nova_data::Api, t: i64, from: usize, to: usize) -> Vec<i64> {
    let s = api.store.lock().unwrap();
    (from..to).map(|i| s.add_message(t, if i % 2 == 0 { "user" } else { "agent" }, "text", &format!("row-{i:05}")).unwrap()).collect()
}

/// A turn starts on the view: its Thinking row, the person's line (when given) and a live reply, none of them stored.
fn start_turn(view: &Entity<ThreadView>, cx: &mut VisualTestContext, sent: Option<&str>) {
    view.update(cx, |v, cx| {
        let thinking = Item::Thinking { mark: nova_kit::icons::Mark::Shipper, state: nova_kit::MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
        v.turn_move(super::view::TurnGo::Start { task: cx.spawn(async move |_, _| ()), thinking }, cx).unwrap();
        if let Some(s) = sent {
            v.push(Item::message(super::data::Who::Person { name: "You".into(), initials: "Y".into(), fill: 0 }, "11:44", vec![super::data::Span::Text(s.to_string().into())]), cx);
        }
        v.push(Item::message(super::data::Who::Pilot(nova_kit::icons::Mark::Shipper), "11:44", vec![super::data::Span::Text("REPLY-LIVE".into())]), cx);
    });
}

/// 300 rows, the person's line, then a run of `steps` steps (and its answer when `answered`): the newest page holds no
/// line the person sent.
fn long_run(api: &nova_data::Api, steps: usize, answered: bool) -> i64 {
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(api, t, 0, 300);
    let s = api.store.lock().unwrap();
    s.add_message(t, "user", "text", "row-turn0 check every file").unwrap();
    for i in 0..steps {
        let step = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": format!("step-{i:03}.md"), "status": "done", "id": format!("s{i}") });
        s.add_message(t, "agent", "step", &step.to_string()).unwrap();
    }
    if answered {
        s.add_message(t, "agent", "text", "row-turn1 all read").unwrap();
    }
    t
}

/// A reply that quotes a row older than the page quotes it on open and after "Load earlier", as a full read does.
#[gpui::test]
fn a_reply_quotes_a_row_outside_the_page(cx: &mut TestAppContext) {
    let api = init(cx, "a2-quote");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    let ids = row_ids(&api, t, 0, 300);
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "reply", &serde_json::json!({ "reply_to": ids[10] }).to_string()).unwrap();
        s.add_message(t, "user", "text", "QUOTING-REPLY").unwrap();
    }
    rows(&api, t, 302, 320);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let opened = view.read_with(cx, |v, _| quote_of(&v.model.items, "QUOTING-REPLY")).flatten();
    assert!(opened.is_some_and(|q| q.text.contains("row-00010")), "the quote is drawn on open");
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(format!("{items:?}").contains("row-00010"), "control: the quoted row is drawn now");
    let full = full_read(&api, &view, cx);
    assert!(quote_of(&full, "QUOTING-REPLY").flatten().is_some(), "control: a full read quotes it");
    assert_eq!(quote_of(&items, "QUOTING-REPLY"), quote_of(&full, "QUOTING-REPLY"), "the reply quotes its row after Load earlier");
}

/// A walk-away plan the person answered, in the earlier page: its Go card stays closed, as a full read draws it.
#[gpui::test]
fn an_answered_plan_card_in_the_earlier_page_stays_closed(cx: &mut TestAppContext) {
    let api = init(cx, "a2-plan");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 100);
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "agent", "text", "PLAN-REPLY here is the plan").unwrap();
        s.add_message(t, "agent", "report", &serde_json::json!({ "type": "report", "text": "", "leave_plan": { "thread_id": t } }).to_string()).unwrap();
        s.add_message(t, "user", "text", "go ahead").unwrap();
    }
    rows(&api, t, 103, 360);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(format!("{items:?}").contains("PLAN-REPLY"), "control: the plan's page is drawn");
    let cards = |items: &[Item]| items.iter().filter(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if super::leave::is_card(q))).count();
    let full = full_read(&api, &view, cx);
    assert_eq!(cards(&full), 0, "control: a full read closes the answered plan");
    assert_eq!(cards(&items), 0, "the answered plan stays closed after Load earlier");
}

/// The reader at the very top of a page whose first rows are the tail of a turn that began above it: the row on top
/// keeps its y within 1 px when the earlier page lands.
#[gpui::test]
fn the_top_row_stays_put_when_it_is_a_runs_fragment(cx: &mut TestAppContext) {
    let api = init(cx, "a2-anchor");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 200);
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "row-turn0 check every file").unwrap();
        for i in 0..200 {
            let step = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": format!("step-{i:03}.md"), "status": "done", "id": format!("s{i}") });
            s.add_message(t, "agent", "step", &step.to_string()).unwrap();
        }
        s.add_message(t, "agent", "text", "ANCHOR-REPLY all read").unwrap();
    }
    // Enough newer rows that the page overflows the window: a page that fits stands on the composer once it grows.
    rows(&api, t, 300, 340);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) }));
    frames(cx);
    // Where the reply's row is painted (a list resting on its end names no item bounds).
    let at = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        let g = view.read_with(cx, |v, _| v.model.items.iter().position(|i| format!("{i:?}").contains("ANCHOR-REPLY")))?;
        cx.debug_bounds(Box::leak(format!("msg-row-{g}").into_boxed_str())).map(|b| f32::from(b.origin.y))
    };
    let before = at(&view, cx).expect("drawn before");
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let after = at(&view, cx);
    assert!(after.is_some_and(|a| (a - before).abs() <= 1.), "the reply on screen stays put: {before} -> {after:?}");
}

/// A load while a turn runs, then the turn's end as turn.rs appends it: the reply is drawn once.
#[gpui::test]
fn a_load_during_a_turn_does_not_draw_the_turn_twice(cx: &mut TestAppContext) {
    let api = init(cx, "a2-turn");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1001);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    start_turn(&view, cx, Some("SENT-LIVE"));
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "SENT-LIVE").unwrap();
        s.add_message(t, "agent", "text", "REPLY-LIVE").unwrap();
    }
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let (mut items, d, id, base) = view.read_with(cx, |v, _| (v.model.items.clone(), v.model.real.as_ref().and_then(|r| r.drawn), v.model.real.as_ref().and_then(|r| r.thread_id).unwrap(), v.base_mark()));
    let d = d.expect("a cursor");
    let more = super::real::items_drawn(&api, id, false, base, Some(d)).expect("the rows after the cursor");
    assert!(items.len() >= d.kept(), "turn.rs appends only when the list still holds what the cursor drew");
    super::real::append_drawn(&mut items, d, more);
    let n = items.iter().filter(|i| format!("{i:?}").contains("REPLY-LIVE")).count();
    assert_eq!(n, 1, "the turn's reply is drawn once at its end: {d:?}");
    assert!(!items.iter().any(|i| matches!(i, Item::Thinking { .. })), "no Thinking row is left");
}

/// A long run fills the page (no line the person sent in it): a load while a turn runs keeps the live rows.
#[gpui::test]
fn a_load_during_a_turn_with_no_seam_keeps_the_live_rows(cx: &mut TestAppContext) {
    let api = init(cx, "a2-turn-noseam");
    let t = long_run(&api, 400, false);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    start_turn(&view, cx, None);
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let after = view.read_with(cx, |v, _| (v.model.items.iter().filter(|i| matches!(i, Item::Thinking { .. })).count(), v.model.items.iter().filter(|i| format!("{i:?}").contains("REPLY-LIVE")).count(), v.from));
    assert!(after.2.is_some(), "control: the load widened the view");
    assert_eq!((after.0, after.1), (1, 1), "the live turn's thinking row and reply stay on screen");
}

/// With no line the person sent in the page and nothing running, the earlier page lands over the drawn rows as a
/// full read of the range draws it, the run cut by the edge folded once.
#[gpui::test]
fn a_page_with_no_line_the_person_sent_still_loads_earlier(cx: &mut TestAppContext) {
    let api = init(cx, "a2-noseam");
    // The newest page is the run's later steps and its answer; the page before reaches the person's line.
    let t = long_run(&api, 300, true);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let before = view.read_with(cx, |v, _| v.model.items.len());
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(view.read_with(cx, |v, _| v.from).is_some() && items.len() > before, "the load widened the view");
    let holding = |s: &str| items.iter().filter(|i| format!("{i:?}").contains(s)).count();
    assert_eq!((holding("step-000.md"), holding("step-299.md")), (1, 1), "the run's steps are drawn once each");
    let full = full_read(&api, &view, cx);
    assert_eq!(format!("{items:?}"), format!("{full:?}"), "the same as a full read of the range");
}

/// What the view holds by item (an opened run, a picked answer, the open session) stays on its item when the
/// earlier page lands.
#[gpui::test]
fn what_the_view_holds_by_item_moves_with_it(cx: &mut TestAppContext) {
    let api = init(cx, "a2-shift");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let find = |v: &ThreadView| v.model.items.iter().position(|i| format!("{i:?}").contains("row-00990")).unwrap();
    let ix = view.read_with(cx, |v, _| find(v));
    view.update(cx, |v, _| {
        v.opened.insert(ix);
        v.answers.insert(ix, 1);
        v.active_session = Some(ix);
        v.peek_at = Some((0, ix));
    });
    view.update(cx, |v, cx| v.load_earlier(cx));
    let (opened, answer, session, peek, now) = view.read_with(cx, |v, _| (v.opened.iter().copied().collect::<Vec<_>>(), v.answers.get(&find(v)).copied(), v.active_session, v.peek_at, find(v)));
    assert_ne!(now, ix, "control: the row moved down the list");
    assert_eq!((opened, answer, session, peek), (vec![now], Some(1), Some(now), Some((0, now))));
}

/// A view resting on its tail with a reaction picker open is not trimmed under it.
#[gpui::test]
fn a_view_with_a_picker_open_is_not_trimmed(cx: &mut TestAppContext) {
    let api = init(cx, "a2-trim-picker");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let wide = view.read_with(cx, |v, _| drawn_rows(&v.model.items).len());
    view.update(cx, |v, _| {
        v.list.scroll_to_end();
        v.reacting = Some(v.model.items.len() - 2);
    });
    frames(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(31));
    frames(cx);
    assert_eq!(view.read_with(cx, |v, _| drawn_rows(&v.model.items).len()), wide, "nothing is trimmed under an open picker");
}

/// "Search this channel" finds a row outside the drawn page, and picking it loads the rows up to it.
#[gpui::test]
fn search_finds_a_row_outside_the_page_and_loads_up_to_it(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00042", cx));
    assert_eq!(results.len(), 1, "the stored row is found: {results:?}");
    view.update(cx, |v, cx| v.reveal(&results[0], cx));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(format!("{items:?}").contains("row-00042"), "the rows up to it are drawn");
}

/// A turn runs on a view with no cursor (its items came from a whole read): a load that only a whole read could do
/// waits, the live rows and the pill stay, and nothing is read over them.
#[gpui::test]
fn a_load_with_no_cursor_waits_for_the_running_turn(cx: &mut TestAppContext) {
    let api = init(cx, "a2-turn-nocursor");
    let t = long_run(&api, 400, false);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, _| {
        if let Some(r) = v.model.real.as_mut() {
            r.drawn = None;
        }
    });
    start_turn(&view, cx, None);
    let before = view.read_with(cx, |v, _| v.model.items.len());
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let (items, from) = view.read_with(cx, |v, _| (v.model.items.clone(), v.from));
    assert_eq!((items.len(), from), (before, None), "nothing is read over the running turn");
    assert!(pill(&items), "the pill stays for later");
    assert_eq!(items.iter().filter(|i| format!("{i:?}").contains("REPLY-LIVE")).count(), 1, "the live reply stays");
}

// ---- Search over the rows not drawn yet, and picking a result ----

/// Where item `text` is painted: its index, its row's top, and the window's height.
fn on_screen(view: &Entity<ThreadView>, cx: &mut VisualTestContext, text: &str) -> (Option<usize>, Option<f32>, f32) {
    let g = view.read_with(cx, |v, _| v.model.items.iter().position(|i| format!("{i:?}").contains(text)));
    let h = cx.update(|w, _| f32::from(w.viewport_size().height));
    let y = g.and_then(|g| cx.debug_bounds(Box::leak(format!("msg-row-{g}").into_boxed_str())).map(|b| f32::from(b.origin.y)));
    (g, y, h)
}

/// A query whose first word is in every newer row still finds the old row that holds all its words.
#[gpui::test]
fn search_matches_every_word_before_its_limit(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-multi");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().add_message(t, "user", "text", "row deploy notes").unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row deploy", cx));
    assert_eq!(results.len(), 1, "the old row with both words is found: {}", results.len());
}

/// An agent's text is stored as its event: search reads its words, never the event's keys.
#[gpui::test]
fn search_reads_an_agents_words_not_its_event(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-json");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "please check the text").unwrap();
        for i in 0..1000 {
            if i % 2 == 0 {
                s.add_message(t, "user", "text", &format!("row-{i:05}")).unwrap();
            } else {
                s.add_message(t, "agent", "text", &serde_json::json!({ "type": "text", "delta": format!("row-{i:05}") }).to_string()).unwrap();
            }
        }
    }
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "text", cx));
    assert_eq!(results.len(), 1, "only the row that says it: {:?}", results.iter().map(|r| r.title.clone()).collect::<Vec<_>>());
    assert!(results[0].title.contains("please check"));
}

/// A view whose items came from a whole read (no cursor) still searches the rows outside its page.
#[gpui::test]
fn search_without_a_cursor_reaches_older_rows(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-nocursor");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, _| {
        if let Some(r) = v.model.real.as_mut() {
            r.drawn = None;
        }
    });
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00042", cx));
    assert_eq!(results.len(), 1, "found with no cursor too");
}

/// Picking a far result in a 10k-row thread loads straight to it in one read, and it is on screen.
#[gpui::test]
fn picking_a_far_result_loads_to_it_in_one_read(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-far");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 10_000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00042", cx));
    let row = results[0].row.expect("a stored row");
    let t0 = std::time::Instant::now();
    view.update(cx, |v, cx| v.reveal(&results[0], cx));
    println!("PERF reveal_far rows=10000 ms={:.1}", t0.elapsed().as_secs_f64() * 1e3);
    frames(cx);
    assert_eq!(view.read_with(cx, |v, _| v.from), Some(row), "one load from the result's row, not page by page");
    let s = on_screen(&view, cx, "row-00042");
    assert!(s.1.is_some_and(|y| y >= 0. && y < s.2), "the far result is on screen: {s:?}");
}

/// Picking a result just above the page puts it on screen (the kept top row does not pull the list back).
#[gpui::test]
fn picking_a_near_result_puts_it_on_screen(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-near");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00845", cx));
    assert_eq!(results.len(), 1);
    view.update(cx, |v, cx| v.reveal(&results[0], cx));
    frames(cx);
    let s = on_screen(&view, cx, "row-00845");
    assert!(s.1.is_some_and(|y| y >= 0. && y < s.2), "the result is on screen: {s:?}");
}

/// A result picked while a turn runs loads at once where the cursor allows it, keeping the live rows.
#[gpui::test]
fn a_result_picked_during_a_turn_loads_at_once(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-turn");
    let t = long_run(&api, 400, false);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00010", cx));
    assert_eq!(results.len(), 1);
    start_turn(&view, cx, None);
    view.update(cx, |v, cx| v.reveal(&results[0], cx));
    frames(cx);
    assert!(on_screen(&view, cx, "row-00010").0.is_some(), "with a cursor it loads while the turn runs");
    assert_eq!(view.read_with(cx, |v, _| v.model.items.iter().filter(|i| format!("{i:?}").contains("REPLY-LIVE")).count()), 1, "the live reply stays");
}

/// With no cursor, a result picked while a turn runs waits for its end, says so, and opens then.
#[gpui::test]
fn a_result_picked_during_a_turn_with_no_cursor_opens_at_its_end(cx: &mut TestAppContext) {
    let api = init(cx, "a2-search-turn-nocursor");
    let t = long_run(&api, 400, false);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let results = view.read_with(cx, |v, cx| super::search::thread_results(v, "row-00010", cx));
    view.update(cx, |v, _| {
        if let Some(r) = v.model.real.as_mut() {
            r.drawn = None;
        }
    });
    start_turn(&view, cx, None);
    view.update(cx, |v, cx| v.reveal(&results[0], cx));
    frames(cx);
    assert!(view.read_with(cx, |v, _| v.reveal_wait.is_some()), "it waits for the turn and says so");
    view.update(cx, |v, cx| v.end_turn(cx));
    frames(cx);
    frames(cx);
    assert!(on_screen(&view, cx, "row-00010").0.is_some(), "it opens at the turn's end");
}

/// A load deferred during a turn lands once at its end.
#[gpui::test]
fn a_deferred_load_lands_at_the_turns_end(cx: &mut TestAppContext) {
    let api = init(cx, "a2-deferred");
    let t = long_run(&api, 400, false);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    view.update(cx, |v, _| {
        if let Some(r) = v.model.real.as_mut() {
            r.drawn = None;
        }
        v.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) });
    });
    start_turn(&view, cx, None);
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    assert_eq!(view.read_with(cx, |v, _| v.from), None, "control: deferred");
    view.update(cx, |v, cx| v.end_turn(cx));
    frames(cx);
    frames(cx);
    assert!(view.read_with(cx, |v, _| v.from).is_some(), "the deferred load landed at the turn's end");
}

/// A page that fits the window sits at the top of a short list; once the pill's load makes the list long, the list is
/// bottom-aligned and the page stands on the composer: its rows move down by the window's empty room. Written down so
/// a change to it is a decision.
#[gpui::test]
fn a_page_that_fits_the_window_stands_on_the_composer_after_a_load(cx: &mut TestAppContext) {
    let api = init(cx, "a2-fits");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 200);
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "row-turn0 check every file").unwrap();
        for i in 0..200 {
            let step = serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": format!("step-{i:03}.md"), "status": "done", "id": format!("s{i}") });
            s.add_message(t, "agent", "step", &step.to_string()).unwrap();
        }
        s.add_message(t, "agent", "text", "ANCHOR-REPLY all read").unwrap();
    }
    rows(&api, t, 300, 310);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let before = on_screen(&view, cx, "ANCHOR-REPLY");
    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let after = on_screen(&view, cx, "ANCHOR-REPLY");
    let (b, a) = (before.1.expect("drawn before"), after.1.expect("drawn after"));
    assert!(a > b + 1. && a < after.2, "the page moved down onto the composer and stays on screen: {b} -> {a}");
}

/// What the view holds by item outside the item maps (a closing card, the docked question's rise, an open handoff,
/// the card anchors) moves with its item too.
#[gpui::test]
fn the_views_other_item_marks_move_with_a_load(cx: &mut TestAppContext) {
    let api = init(cx, "a2-shift-more");
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, 0, 1000);
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let find = |v: &ThreadView| v.model.items.iter().position(|i| format!("{i:?}").contains("row-00990")).unwrap();
    let ix = view.read_with(cx, |v, _| find(v));
    // The opened handoff is taken at the next draw: it is set and read around the load in one update.
    let (now, pop, anchored, closing) = view.update(cx, |v, cx| {
        v.switch_pop = Some(ix);
        v.anchors.borrow_mut().insert((1, ix), gpui::Bounds::default());
        v.closing = Some(super::view::Closing { cards: [Some((0, ix)), None, None], reacting: Some(ix), minimap: None, pose: nova_kit::motion::present::Appear::shown(nova_kit::motion::present::POP) });
        v.load_earlier(cx);
        (find(v), v.switch_pop, v.anchors.borrow().contains_key(&(1, find(v))), v.closing.map(|c| (c.cards[0], c.reacting)))
    });
    assert_ne!(now, ix, "control: the row moved down the list");
    assert_eq!((pop, anchored, closing), (Some(now), true, Some((Some((0, now)), Some(now)))));
}

// ---- A2b: per-page store reads stay bounded to the page range ----

/// Count every SQLite VM step on both the writer and UI reader connections while `f` runs.
fn count_sql_steps<T>(api: &nova_data::Api, f: impl FnOnce() -> T) -> (T, u64) {
    let ui = api.ui_store();
    let s1 = api.store.lock().unwrap().count_steps().unwrap();
    let s2 = ui.lock().unwrap().count_steps().unwrap();
    let out = f();
    let total = s1.get() + s2.get();
    (out, total)
}

/// Build a thread of `rounds` messages with replies, reactions, products, edited files (including a sub-thread edit),
/// and a second person member. Returns `(thread_id, last_id_before_tail)`.
fn rich_thread(api: &nova_data::Api, rounds: usize) -> (i64, i64) {
    let t = api.create_thread("Rich".into(), "claude".into(), None, None, None).unwrap();
    let s = api.store.lock().unwrap();
    let cid = super::real::chat_id(t);
    s.create_chat(&cid, "Rich").unwrap();
    s.add_chat_member(&cid, &nova_data::sequence_core::group::ChatMember::person("ana", "Ana")).unwrap();
    let sub = s.create_thread("Sub".into(), "claude", Some(t)).unwrap();
    let edit_step = |path: &str| serde_json::json!({ "type": "step", "kind": "edit", "label": "Edited", "target": path, "status": "done" }).to_string();
    s.add_message(sub, "agent", "step", &edit_step("/repo/sub_edited.rs")).unwrap();
    let mut ids = Vec::with_capacity(rounds);
    let page_cut = rounds.saturating_sub(FIRST_PAGE + 10);
    for i in 0..rounds {
        if i == page_cut {
            // Separate early artifacts from the newest page's timestamps so `since` excludes them cleanly.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let id = match i % 10 {
            0 => s.add_message_by(t, "user", "text", &format!("row-{i:05}"), Some("me")).unwrap(),
            1 => {
                let path = if i == 11 { "/repo/early_edited.rs".to_string() } else { format!("/repo/file-{i:05}.rs") };
                s.add_message_by(t, "agent", "step", &edit_step(&path), Some("agent:claude")).unwrap()
            }
            2 if !ids.is_empty() => {
                let target = ids[ids.len() - 1];
                s.note_reply(t, target, "me").unwrap();
                s.add_message_by(t, "user", "text", &format!("reply-{i:05}"), Some("me")).unwrap()
            }
            _ => s.add_message_by(t, "agent", "text", &format!("row-{i:05}"), Some("agent:claude")).unwrap(),
        };
        ids.push(id);
        if i % 10 == 4 {
            s.toggle_reaction(t, id, "me", "👍").unwrap();
        }
        if i % 10 == 5 {
            s.add_artifact(t, &format!("doc-{i:05}.md"), &format!("Doc {i}"), &format!("/repo/doc-{i:05}.md"), "doc", "markdown", "body").unwrap();
        }
    }
    // On the newest page: a reply quoting an old row, a reaction on a new row, a late reaction on an old row,
    // a fresh product chip, and two artifacts for previously edited files (main thread + sub-thread).
    let quote_target = ids[10];
    s.note_reply(t, quote_target, "me").unwrap();
    let qline = s.add_message_by(t, "user", "text", "PAGE-QUOTING-OLD", Some("me")).unwrap();
    s.toggle_reaction(t, qline, "me", "🔥").unwrap();
    s.toggle_reaction(t, ids[20], "me", "🎉").unwrap();
    s.add_artifact(t, "fresh-plan.md", "Fresh plan", "/repo/fresh-plan.md", "doc", "markdown", "plan").unwrap();
    s.add_artifact(t, "early_edited.rs", "early_edited.rs", "/repo/early_edited.rs", "code", "rust", "fn a(){}").unwrap();
    s.add_artifact(t, "sub_edited.rs", "sub_edited.rs", "/repo/sub_edited.rs", "code", "rust", "fn b(){}").unwrap();
    let last = s.add_message_by(t, "agent", "text", "PAGE-FINAL-ANSWER", Some("agent:claude")).unwrap();
    (t, last)
}

/// Building the first page of a 5,000-row thread with many replies, reactions, products and edited files stays
/// bounded to the page range (never scanning the whole thread) and matches the whole-thread read for that page.
#[gpui::test]
fn a_5k_row_thread_page_build_reads_only_the_page_and_matches_full_read(cx: &mut TestAppContext) {
    let api = init(cx, "a2b-5k-page");
    let (t_small, _) = rich_thread(&api, 500);
    let (t_large, _) = rich_thread(&api, 5_000);

    let t0 = std::time::Instant::now();
    let ((items_small, d_small), steps_small) = count_sql_steps(&api, || super::real::items_drawn(&api, t_small, false, nova_kit::icons::Mark::Shipper, None).unwrap());
    let ms_small = t0.elapsed().as_secs_f64() * 1e3;

    let t1 = std::time::Instant::now();
    let ((items_large, d_large), steps_large) = count_sql_steps(&api, || super::real::items_drawn(&api, t_large, false, nova_kit::icons::Mark::Shipper, None).unwrap());
    let ms_large = t1.elapsed().as_secs_f64() * 1e3;

    eprintln!(
        "PERF range_page_build rows=500 steps={steps_small} read={} side={} items={} ms={ms_small:.2}",
        d_small.read,
        d_small.side,
        items_small.len()
    );
    eprintln!(
        "PERF range_page_build rows=5000 steps={steps_large} read={} side={} items={} ms={ms_large:.2}",
        d_large.read,
        d_large.side,
        items_large.len()
    );

    assert!(d_large.read <= FIRST_PAGE + 1, "page read {} rows", d_large.read);
    assert!(pill(&items_large), "older rows wait under the pill");
    // SQLite work must not scale linearly with the 4,850 rows before the page.
    assert!(
        steps_large <= steps_small * 2 + 2_000,
        "page build on 5,000-row thread touched rows outside the page: 500-row={steps_small} steps vs 5000-row={steps_large} steps"
    );

    // Verify page content: quote of old row, reaction on new row, fresh product chip, and edited files suppressed.
    let q = quote_of(&items_large, "PAGE-QUOTING-OLD").flatten();
    assert!(q.as_ref().is_some_and(|q| q.text.contains("row-00010")), "quote of old row is preserved: {q:?}");
    let got = format!("{items_large:?}");
    assert!(got.contains("Fresh plan"), "fresh product chip is drawn");
    assert!(!got.contains("early_edited.rs"), "artifact of file edited on earlier page stays suppressed");
    assert!(!got.contains("sub_edited.rs"), "artifact of file edited in sub-thread stays suppressed");
    let has_fire = items_large.iter().any(|i| match i {
        Item::Message { reactions, .. } | Item::Bubble { reactions, .. } => reactions.iter().any(|r| r.emoji.as_ref() == "🔥" && r.count == 1 && r.mine),
        _ => false,
    });
    assert!(has_fire, "reaction on page message is preserved");

    // Row-for-row equality against a full-thread read for the same page (from the first person message in the page on).
    let (full_items, _) = super::real::items_range(&api, t_large, false, nova_kit::icons::Mark::Shipper, None, None, 20_000).unwrap();
    let anchor = items_large
        .iter()
        .find_map(|i| match i {
            Item::Message { who: super::data::Who::Person { .. }, id: Some(k), .. } => Some(*k),
            _ => None,
        })
        .expect("a person message on the page");
    let pos = |list: &[Item]| list.iter().position(|i| matches!(i, Item::Message { id: Some(k), .. } if *k == anchor)).unwrap();
    assert_eq!(
        format!("{:?}", &items_large[pos(&items_large)..]),
        format!("{:?}", &full_items[pos(&full_items)..]),
        "paged read matches the whole-thread read row-for-row from the first turn boundary on the page"
    );
}

/// `tool_rows_after` reads only the `(after, upto]` range, never the whole thread's authors or messages.
#[gpui::test]
fn tool_rows_after_on_a_5k_row_thread_reads_only_the_new_range(cx: &mut TestAppContext) {
    let api = init(cx, "a2b-tool-rows");
    let (t_small, after_small) = rich_thread(&api, 500);
    let (t_large, after_large) = rich_thread(&api, 5_000);

    let add_tail = |t: i64| -> i64 {
        let s = api.store.lock().unwrap();
        s.add_message_by(t, "assistant", "activity", r#"{"type":"activity","tool":"thread_post","text":"posted"}"#, Some("agent:claude")).unwrap();
        s.add_message_by(t, "user", "text", "TAIL-BY-ANA", Some("ana")).unwrap()
    };
    let upto_small = add_tail(t_small);
    let upto_large = add_tail(t_large);

    let mut out_small = Vec::new();
    let (_, steps_small) = count_sql_steps(&api, || {
        super::real::tool_rows_after(&api, t_small, &mut out_small, nova_kit::icons::Mark::Shipper, after_small, upto_small);
    });
    let mut out_large = Vec::new();
    let (_, steps_large) = count_sql_steps(&api, || {
        super::real::tool_rows_after(&api, t_large, &mut out_large, nova_kit::icons::Mark::Shipper, after_large, upto_large);
    });
    eprintln!("PERF tool_rows_after rows=500 steps={steps_small} rows=5000 steps={steps_large}");

    assert!(format!("{out_large:?}").contains("Ana") && format!("{out_large:?}").contains("TAIL-BY-ANA"), "person member name drawn: {out_large:?}");
    assert_eq!(out_large.len(), out_small.len(), "same items built for 500 and 5000 rows");
    assert!(
        steps_large <= steps_small * 2 + 1_000,
        "tool_rows_after scaled with thread length: 500-row={steps_small} steps vs 5000-row={steps_large} steps"
    );
}

/// Boundary cases across "Load earlier": a `reply` event sitting just before the page's first row still quotes that
/// row, and a reaction added late (after the newest page) targeting an earlier-page row still appears when that page loads.
#[gpui::test]
fn load_earlier_keeps_boundary_replies_and_late_reactions(cx: &mut TestAppContext) {
    let api = init(cx, "a2b-boundary");
    let t = api.create_thread("Boundary".into(), "claude".into(), None, None, None).unwrap();
    let mut ids = Vec::new();
    {
        let s = api.store.lock().unwrap();
        for i in 0..250 {
            let role = if i % 2 == 0 { "user" } else { "agent" };
            ids.push(s.add_message(t, role, "text", &format!("row-{i:04}")).unwrap());
        }
        // Place a reply event at the exact boundary just before the newest PAGE (150) rows:
        // 1 reply row + 1 user text + 148 rows + 1 late reaction = 150 rows after the reply event!
        s.note_reply(t, ids[5], "me").unwrap();
        s.add_message(t, "user", "text", "BOUNDARY-REPLY-FIRST-ROW").unwrap();
        for i in 252..400 {
            let role = if i % 2 == 0 { "user" } else { "agent" };
            s.add_message(t, role, "text", &format!("row-{i:04}")).unwrap();
        }
        // Late reaction at the tail targeting an earlier-page message (ids[200]).
        s.toggle_reaction(t, ids[200], "me", "🚀").unwrap();
    }
    let (view, cx) = open(crate::real::thread_key(t), cx);
    let opened = view.read_with(cx, |v, _| v.model.items.clone());
    let bq = quote_of(&opened, "BOUNDARY-REPLY-FIRST-ROW").flatten();
    assert!(bq.as_ref().is_some_and(|q| q.text.contains("row-0005")), "boundary reply event at lo-1 still quotes row-0005: {bq:?}");

    view.update(cx, |v, cx| v.load_earlier(cx));
    frames(cx);
    let widened = view.read_with(cx, |v, _| v.model.items.clone());
    let has_rocket = widened.iter().any(|i| match i {
        Item::Message { id: Some(k), reactions, .. } if *k == ids[200] => reactions.iter().any(|r| r.emoji.as_ref() == "🚀" && r.mine),
        _ => false,
    });
    assert!(has_rocket, "late reaction targeting earlier-page message is preserved after Load earlier");
    let full = full_read(&api, &view, cx);
    assert_eq!(format!("{widened:?}"), format!("{full:?}"), "widened view matches full read row-for-row");
}
