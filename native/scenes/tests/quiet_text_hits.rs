//! #1029 (adopted from the PR 1264 review): near-miss clicks on the quiet text links land on the link, not around it.
use gpui::{point, Modifiers, TestAppContext};
use nova_kit::overlays;
use nova_kit::units::u;
use nova_scenes::pages::foundations::notifications;
use nova_scenes::pages::home::{scene, Preset};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn settle(cx: &mut gpui::VisualTestContext) {
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
}

/// Contract change (Max, Nov 27 2026 walk): the popover's footer links went; a product row is the way to Usage, and
/// its whole box takes the click, 3 px inside its top edge too.
#[gpui::test]
fn usage_popover_row_near_miss(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    // Contract change: a click on your face opens your picture now, so the usage popover opens from its own pill.
    let mark = cx.debug_bounds("sb-usage-btn").unwrap();
    cx.simulate_click(mark.center(), Modifiers::none());
    settle(cx);
    let row = cx.debug_bounds("usage-row-acc_claude_work").unwrap();
    cx.simulate_click(point(row.center().x, row.top() + u(3.)), Modifiers::none());
    settle(cx);
    let route = view.read_with(cx, |n, _| n.route.clone());
    assert_eq!(route, Route::Home, "a click 3 px inside a row's top edge opens Usage");
}

/// A Waiting row's Open sits in a row whose own click opens the detail sheet; a click 4 px above the words is Open's.
#[gpui::test]
fn waiting_open_near_miss_opens_the_detail_sheet(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_v, cx) = cx.add_window_view(|_, _| Nova::new(scene(Preset::Waiting), Chrome::Mac));
    settle(cx);
    let id = cx
        .update(|_, cx| nova_scenes::pages::home::state(cx).waiting.iter().find(|w| w.actions.iter().any(|a| a.id.as_ref() == "open")).map(|w| w.id.to_string()))
        .expect("a row with Open");
    let row_sel: &'static str = Box::leak(format!("wait-row-{id}").into_boxed_str());
    let word_sel: &'static str = Box::leak(format!("wait-{id}-open-label").into_boxed_str());
    let (word, row) = (cx.debug_bounds(word_sel).unwrap(), cx.debug_bounds(row_sel).unwrap());
    let at = point(word.center().x, word.top() - u(4.));
    assert!(row.contains(&at), "the near miss is inside the row: {at:?} {row:?}");
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
    let o = cx.update(|_, cx| overlays::open_id(cx));
    eprintln!("WAIT after near-miss above Open: overlay={o:?}");
    assert_ne!(o.as_deref(), Some("wait-detail"), "a click 4 px above Open opened the row's detail sheet instead");
}

/// Mark all read has the same 24 px box: a click 4 px above its words still marks every note read.
#[gpui::test]
fn mark_all_read_near_miss_marks_all(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation("008"), Chrome::Mac));
    settle(cx);
    let notes = cx.update(|_, cx| notifications::store(cx));
    assert!(cx.update(|_, cx| notes.read(cx).unread()) > 0, "the sample has unread notes");
    let word = cx.debug_bounds("notes-mark-all-label").expect("Mark all read");
    cx.simulate_click(point(word.center().x, word.top() - u(4.)), Modifiers::none());
    settle(cx);
    assert_eq!(cx.update(|_, cx| notes.read(cx).unread()), 0, "a click 4 px above Mark all read marks them all");
}
