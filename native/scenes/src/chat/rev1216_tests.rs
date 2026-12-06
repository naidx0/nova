//! Ticket 1057 ("Load earlier"), written from the done-when before reading the builder's tests.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;

use super::data::{self, Item};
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

fn rows(api: &nova_data::Api, t: i64, n: usize, role: impl Fn(usize) -> &'static str) {
    let s = api.store.lock().unwrap();
    for i in 0..n {
        s.add_message(t, role(i), "text", &format!("row-{i:05}")).unwrap();
    }
}

fn first_row(items: &[Item]) -> (usize, String) {
    items
        .iter()
        .enumerate()
        .find_map(|(i, it)| {
            let d = format!("{it:?}");
            d.find("row-").map(|p| (i, d[p..p + 9].to_string()))
        })
        .expect("a drawn row")
}

fn ix_of(items: &[Item], row: &str) -> usize {
    items.iter().position(|it| format!("{it:?}").contains(row)).expect("row still drawn")
}

fn pill(items: &[Item]) -> bool {
    items.iter().any(|i| matches!(i, Item::System(s) if s.as_ref() == super::real::OLDER))
}

/// Opens `key`, scrolls to the top, clicks the pill (the real entry point) and returns, for the row that was first
/// drawn under the pill, its screen y before and after (None after: it left the viewport above).
fn click_keeps(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> (String, f32, Option<f32>, usize, usize) {
    view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) }));
    frames(cx);
    let (f, row) = view.read_with(cx, |v, _| first_row(&v.model.items));
    let y0 = view.read_with(cx, |v, _| v.list.bounds_for_item(f)).map(|b| f32::from(b.origin.y)).expect("first row drawn");
    let b = cx.debug_bounds("load-earlier-pill").expect("the pill is drawn");
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    frames(cx);
    let g = view.read_with(cx, |v, _| ix_of(&v.model.items, &row));
    let y1 = view.read_with(cx, |v, _| v.list.bounds_for_item(g)).map(|b| f32::from(b.origin.y));
    (row, y0, y1, f, g)
}

/// T1/T2/T6/T7: a direct thread of a first page, an earlier page and 50 rows (all one day; 4000/4000/500 before A2
/// paged 150 and 200): the pill draws, each click prepends the page before, the Day divider sits under the pill, the old first row keeps its screen y, and the pill goes.
#[gpui::test]
fn rev1216_direct_thread_load_earlier_keeps_the_top_row_and_the_pill_goes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("rev1216-dm"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    let (page, earlier) = (super::real::PAGE as usize, super::real::EARLIER as usize);
    rows(&api, dm, page + earlier + 50, |i| if i % 2 == 0 { "user" } else { "agent" });
    let key = format!("dm:{}", mate.id);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    frames(cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    assert!(pill(&items) && matches!(items[0], Item::System(_)), "pill on top: {:?}", &items[..3]);
    assert!(matches!(items[1], Item::Day(_)), "Day under the pill: {:?}", &items[..3]);
    let (row, y0, y1, f, g) = click_keeps(&view, cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    let top = view.read_with(cx, |v, _| v.list.logical_scroll_top());
    eprintln!("REV1216 dm click1: row={row} f={f} g={g} y0={y0} y1={y1:?} top={top:?} len={} first={:?}", items.len(), &items[..3]);
    assert!(pill(&items) && matches!(items[1], Item::Day(_)), "still a pill and a Day under it: {:?}", &items[..3]);
    assert!(format!("{:?}", items[2]).contains("row-00050"), "exactly the page before: {:?}", &items[..3]);
    let (row2, y0b, y1b, f2, g2) = click_keeps(&view, cx);
    let items = view.read_with(cx, |v, _| v.model.items.clone());
    eprintln!("REV1216 dm click2: row={row2} f={f2} g={g2} y0={y0b} y1={y1b:?} len={}", items.len());
    assert!(!pill(&items), "nothing older: no pill");
    assert!(cx.debug_bounds("load-earlier-pill").is_none(), "the pill is not drawn");
    assert!(format!("{:?}", items[1]).contains("row-00000"), "the whole thread: {:?}", &items[..2]);
    assert!(y1.is_some_and(|y| (y - y0).abs() <= 1.), "click 1: the row on top stays in place ({row}): {y0} -> {y1:?}");
    assert!(y1b.is_some_and(|y| (y - y0b).abs() <= 1.), "click 2: the row on top stays in place ({row2}): {y0b} -> {y1b:?}");
}

/// T8b: the answer's "From your brain" card (attached on open from the stored recall, as `thread_model` does) survives
/// "Load earlier", and in a channel thread the old first row keeps its screen y. A page and 100 rows (4100 before A2).
#[gpui::test]
fn rev1216_load_earlier_keeps_the_brain_card(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("rev1216-brain"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = api.create_thread("Long".into(), "claude".into(), None, None, None).unwrap();
    rows(&api, t, super::real::PAGE as usize + 100, |i| if i % 2 == 0 { "user" } else { "agent" });
    {
        // The last turn read a note from memory: the answer carries "From your brain".
        let s = api.store.lock().unwrap();
        s.remember("workspace", "pm", "Use pnpm", "claude").unwrap();
        let note = s.recall("", 10).unwrap()[0].id;
        s.record_recall(t, &[(note, "match", true)]).unwrap();
    }
    let key = crate::real::thread_key(t);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    frames(cx);
    let has = |v: &ThreadView| v.model.items.iter().any(|i| matches!(i, Item::Message { brain: Some(_), .. }));
    assert!(view.read_with(cx, |v, _| has(v)), "control: the card is on the answer");
    let (row, y0, y1, f, g) = click_keeps(&view, cx);
    eprintln!("REV1216 channel click: row={row} f={f} g={g} y0={y0} y1={y1:?}");
    assert!(view.read_with(cx, |v, _| !pill(&v.model.items)), "a page and 100 rows: one click loads all");
    assert!(view.read_with(cx, |v, _| has(v)), "the brain card is gone after Load earlier");
    assert!(y1.is_some_and(|y| (y - y0).abs() <= 1.), "the row on top stays in place ({row}): {y0} -> {y1:?}");
}
