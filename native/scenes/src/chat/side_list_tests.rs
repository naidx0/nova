//! The side panel rests as plain rows and lifts into one card on hover or keyboard focus. At rest a coding thread's
//! Context, Changes and Outputs are rows on the page's ground at the thread's right, no card, no rail; a pointer over
//! them or the keyboard in them lifts the same rows into the popover card, lights the row under the pointer and adds
//! More last; moving away settles them. The rows and the thread never move while it lifts or settles. Context opens the
//! run card, the header's panel toggle hides the panel and the choice is kept, and a Pilot's chat and a sub-thread
//! beside a chat get the same list.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::data::{self, DocChip, Item};


fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// Draws until every motion has landed.
fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

/// The lift's fade, walked on the clock until it has landed (it is a menu's: 160 ms in, 100 out).
fn walk(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        nova_kit::motion::skip_ahead(std::time::Duration::from_millis(100));
        settle(vcx);
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    init(cx);
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    vcx
}

/// The lift of the list last drawn (0 at rest, 1 lifted) and its lit rows.
fn lift() -> (f32, Vec<String>) {
    let (k, lit) = super::side_list::drawn();
    (k, lit.into_iter().map(|s| s.to_string()).collect())
}

fn lifted() -> bool {
    lift().0 > 0.999
}

fn lit(key: &str) -> bool {
    lift().1.iter().any(|k| k == key)
}

const ROWS: [&str; 3] = ["side-list-context", "side-list-changes", "side-list-outputs"];

/// Where the rows and the thread stand: every row, the chat box and the chat's column.
fn places(vcx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
    let box_sel = format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD);
    ROWS.iter().map(|s| s.to_string()).chain([box_sel, "composer-column".to_string()]).map(|s| {
        let at = b(vcx, &s);
        (s, at)
    }).collect()
}

/// At rest a coding thread's side panel is plain rows at its right, under the top bar: Context, Changes and Outputs,
/// each its name and a glyph at its end. No card stands (no run card, no rail), the rows are not lifted, and there is
/// no More row; the chat box stands clear of them.
#[gpui::test]
fn a_coding_threads_side_panel_rests_as_plain_rows(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let list = at(vcx, "side-list").expect("the side panel's rows at rest");
    for sel in ROWS {
        let row = b(vcx, sel);
        assert!(list.contains(&row.center()), "{sel} is one of the list's rows: {row:?} in {list:?}");
    }
    let (context, changes, outputs) = (b(vcx, ROWS[0]), b(vcx, ROWS[1]), b(vcx, ROWS[2]));
    assert!(context.bottom() <= changes.top() + px(0.5) && changes.bottom() <= outputs.top() + px(0.5), "Context, Changes, Outputs in that order: {context:?} {changes:?} {outputs:?}");
    for sel in ["obs-card", "obs-rail", "side-list-more"] {
        assert!(at(vcx, sel).is_none(), "at rest no {sel}");
    }
    assert_eq!(lift(), (0.0, Vec::new()), "at rest the rows are not lifted, none lit");
    let window = vcx.update(|w, _| w.viewport_size());
    assert!(window.width - list.right() <= px(super::obs::CARD_INSET + 0.5), "at the window's right: {list:?} in {window:?}");
    let boxed = b(vcx, &format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD));
    assert!(boxed.right() <= list.left(), "the chat box stands clear of the rows: {boxed:?} beside {list:?}");
}

/// A pointer over the rows lifts them into the card: it is drawn lifted, the hovered row is lit and More stands last,
/// under the rows. Nothing moves: every row, the chat box and the chat's column stand exactly where they stood. Moving
/// away settles it back to plain rows in the same places.
#[gpui::test]
fn hover_lifts_the_rows_into_a_card_and_nothing_moves(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let rest = places(vcx);
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    walk(vcx);
    assert!(lifted(), "the hover lifts the rows into the card");
    assert!(lit("changes"), "the row under the pointer is lit");
    assert!(!lit("context"), "control: the row away from the pointer is not");
    let (more, outputs) = (b(vcx, "side-list-more"), b(vcx, "side-list-outputs"));
    assert!(more.top() >= outputs.bottom() - px(0.5) && b(vcx, "side-list").contains(&more.center()), "More stands last, in the card: {more:?} under {outputs:?}");
    assert_eq!(places(vcx), rest, "lifted, nothing moved");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "side-list-more").is_none(), "away, it settles: no More");
    assert_eq!(lift(), (0.0, Vec::new()), "away, it settles: not lifted, none lit");
    assert_eq!(places(vcx), rest, "settled, nothing moved");
}

/// Under reduced motion the lift lands at once: the very next frame after the pointer arrives, with no clock walked.
#[gpui::test]
fn under_reduced_motion_the_lift_lands_at_once(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    settle(vcx);
    assert!(lifted(), "lifted at once");
}

/// The keyboard reaches the rows: Tab moves focus through the window's controls, and once a row holds it the list is
/// lifted with that row lit, as under the pointer.
#[gpui::test]
fn keyboard_focus_in_the_rows_lifts_them(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let mut reached = None;
    for _ in 0..80 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        if let Some(sel) = ROWS.iter().find(|s| at(vcx, &format!("{s}-focus-ring")).is_some()) {
            reached = Some(*sel);
            break;
        }
    }
    let sel = reached.expect("Tab reaches a row of the side panel");
    assert!(lifted(), "focus in the rows lifts them");
    assert!(lit(sel.trim_start_matches("side-list-")), "the focused row is lit");
}

/// Context opens the run card from its row: the card over the chat, with its Context section; its minimise puts it
/// away again and the rows are back.
#[gpui::test]
fn context_opens_the_run_card_from_its_row(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let row = b(vcx, "side-list-context");
    vcx.simulate_click(row.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_some() && at(vcx, "obs-context").is_some(), "the run card, with the thread's context");
    let away = b(vcx, "obs-minimize");
    vcx.simulate_click(away.center(), Modifiers::none());
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_none(), "put away");
    assert!(at(vcx, "side-list-context").is_some(), "the rows are back");
}

/// The header's panel toggle hides the side panel entirely, with no rail or room kept, and the choice is kept for
/// coding threads; a second press brings the rows back.
#[gpui::test]
fn the_panel_toggle_hides_the_side_panel_and_the_choice_is_kept(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let toggle = b(vcx, "hdr-side");
    vcx.simulate_click(toggle.center(), Modifiers::none());
    walk(vcx);
    for sel in ["side-list", "side-list-open", "obs-rail", "obs-card"] {
        assert!(at(vcx, sel).is_none(), "hidden: no {sel}");
    }
    assert!(super::obs::minimized(), "the choice is kept");
    let toggle = b(vcx, "hdr-side");
    vcx.simulate_click(toggle.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "side-list-context").is_some() && !super::obs::minimized(), "shown again, and that is kept too");
}

/// A Pilot's chat gets the same list once a run said how full its context is, and never gives it room: at the
/// reference window the column's gutter holds the panel glyph, not the rows, so the glyph stands and the chat box stays
/// where it stood. The glyph lifts the rows, and Context opens Details, where the context reads whole.
#[gpui::test]
fn a_pilots_chat_keeps_its_context_behind_the_glyph_and_it_opens_details(cx: &mut TestAppContext) {
    init(cx);
    super::stage(super::Moment::Thread102);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Scout".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(864.)));
    settle(vcx);
    let view = vcx.update(|_, cx| super::thread("dm:Scout", cx));
    view.update(vcx, |v, cx| {
        v.context = None;
        cx.notify();
    });
    settle(vcx);
    assert!(at(vcx, "side-list-open").is_none(), "control: nothing said about context yet, no panel");
    let boxed = b(vcx, "composer-dm:Scout-box");
    view.update(vcx, |v, cx| v.demo_event(serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": 124_000, "context_window": 200_000 }), cx));
    settle(vcx);
    assert!(at(vcx, "details-pane").is_none(), "control: Details is shut");
    assert_eq!(b(vcx, "composer-dm:Scout-box"), boxed, "the chat box stays where it stood");
    let glyph = at(vcx, "side-list-open").expect("the Pilot's chat keeps its panel behind the glyph");
    assert!(at(vcx, "side-list-context").is_none(), "no rows at rest where the gutter cannot hold them");
    vcx.simulate_mouse_move(glyph.center(), None, Modifiers::none());
    walk(vcx);
    let row = at(vcx, "side-list-context").expect("the glyph lifts the Context row");
    assert!(at(vcx, "side-list-changes").is_none(), "a Pilot's chat is a conversation: no Changes");
    vcx.simulate_click(row.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "details-pane").is_some() && at(vcx, "details-context").is_some(), "Context opens Details on the context");
}

fn chip(name: &str, kind: &str, open: &str) -> DocChip {
    DocChip { glyph: "file-text", name: name.to_string().into(), kind: kind.to_string().into(), card: None, open: open.to_string().into(), sections: Vec::new() }
}

fn reply(products: Vec<DocChip>) -> Item {
    let mut m = data::items_products().into_iter().find(|i| matches!(i, Item::Message { .. })).expect("a sample message");
    if let Item::Message { products: p, .. } = &mut m {
        *p = products;
    }
    m
}

/// The files the run made are listed newest first, each once, at most four.
#[test]
fn the_files_the_run_made_list_newest_first_once_each() {
    let items = vec![
        reply(vec![chip("brief.md", "Doc", "file/brief.md"), chip("plan.pdf", "PDF", "file/plan.pdf")]),
        reply(vec![chip("brief.md", "Doc", "file/brief.md")]),
        reply(vec![chip("a.csv", "CSV", "file/a.csv"), chip("b.csv", "CSV", "file/b.csv"), chip("c.csv", "CSV", "file/c.csv")]),
    ];
    let names: Vec<String> = super::side_list::made(&items).into_iter().map(|c| c.name.to_string()).collect();
    assert_eq!(names, ["c.csv", "b.csv", "a.csv", "brief.md"], "newest first, each once, four at most");
}
