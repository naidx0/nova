//! Plan section 13, M3 (owner, Nov 20 2026: "everything in general should also be draggable, moveable ... make sure we
//! can communicate that clearly"): every list that reorders shows the kit's grip on the row under the pointer and none
//! at rest. One case per list, through the real root view; each list's own tests keep proving its drag moves the row.

use gpui::{point, px, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use crate::Nova;

fn bounds(cx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

/// The pointer at `p`, past the hover fade, the window drawn again.
fn point_at(cx: &mut VisualTestContext, p: gpui::Point<Pixels>) {
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    // The hover fades on the kit's motion clock (BRAND 19, revised Nov 21 2026): move it past the fade too.
    nova_kit::motion::set_virtual_now(Some(nova_kit::motion::now() + std::time::Duration::from_millis(600)));
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// No grip at rest; the grip under the pointer on `row`, placed as `placed` says (on the row's middle unless `mid` names
/// the line it sits on); none again once the pointer leaves.
fn shows_on_hover(cx: &mut VisualTestContext, row: &str, grip: &str, mid: Option<&str>, placed: impl Fn(Bounds<Pixels>, Bounds<Pixels>) -> bool) {
    let away = point(px(700.), px(2.));
    point_at(cx, away);
    let r = bounds(cx, row).unwrap_or_else(|| panic!("{row} is drawn"));
    assert!(bounds(cx, grip).is_none(), "{grip}: none at rest");
    point_at(cx, r.center());
    let g = bounds(cx, grip).unwrap_or_else(|| panic!("{grip}: shown while {row} is hovered"));
    assert_eq!(f32::from(g.size.width), nova_kit::controls::GRIP, "{grip}: the kit's grip");
    assert!(placed(g, r), "{grip} {g:?} sits where it should beside {row} {r:?}");
    let line = mid.map(|m| bounds(cx, m).unwrap_or_else(|| panic!("{m} is drawn"))).unwrap_or(r);
    assert!((f32::from(g.center().y) - f32::from(line.center().y)).abs() <= 1.0, "{grip}: on its line's middle {line:?}");
    point_at(cx, away);
    assert!(bounds(cx, grip).is_none(), "{grip}: gone once the pointer leaves");
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(nova_kit::init);
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    cx
}

/// Contract change (review of the walk-r6 hover shot: "the hovered row's drag grip... hangs outside the row's hover
/// fill and against the sidebar edge. Drop the visible grip and drag by the whole row, as Slack and Linear do"): the
/// sidebar draws no grip, on a hovered row or head or with every grip forced on; the whole row drags (sidebar_tests'
/// drag tests press a row's middle). A row showed the kit's grip in the gutter left of it, a head before its name.
/// Control: forced on, the routines' grip on the same page is drawn.
#[gpui::test]
fn the_sidebar_drags_by_the_whole_row_and_draws_no_grip(cx: &mut TestAppContext) {
    let cx = open(cx, Route::Automations);
    let row = bounds(cx, "sb-row-launch-email").expect("the row");
    point_at(cx, row.center());
    assert!(bounds(cx, "sb-grip-launch-email").is_none(), "no grip under the pointer");
    let head = bounds(cx, "section-0").expect("the head");
    point_at(cx, head.center());
    assert!(bounds(cx, "sb-section-tools-0:shown").is_some(), "control: the head is hovered");
    assert!(bounds(cx, "sb-section-grip-0").is_none(), "no grip on the hovered head");
    nova_kit::controls::show_all_grips(true);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    let forced = (bounds(cx, "auto-grip-morning-brief").is_some(), bounds(cx, "sb-grip-launch-email").is_none() && bounds(cx, "sb-section-grip-0").is_none());
    nova_kit::controls::show_all_grips(false);
    assert!(forced.0, "control: forced on, the routines' grip is drawn");
    assert!(forced.1, "and still none in the sidebar");
}

/// The queue: a queued message shows its grip at the row's start.
#[gpui::test]
fn a_queued_messages_grip_shows_while_hovered(cx: &mut TestAppContext) {
    crate::chat::stage(crate::chat::Moment::GoalQueue103);
    let cx = open(cx, Route::Channel("site-launch".into()));
    // Contract change (Max, Nov 26 walk): a channel carries no goal and draws no Queued chip; it is left on a group chat.
    cx.update(|_, cx| crate::chat::thread("site-launch", cx).update(cx, |v, cx| {
        v.model.kind = crate::chat::data::Kind::Group;
        v.model.goal = Some(crate::chat::data::launch_goal());
        cx.notify();
    }));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // The queue is one chip until pressed (Max, Nov 22): open it, then hover a row.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let chip = bounds(cx, "queue-chip").expect("the queue chip");
    cx.simulate_click(chip.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    shows_on_hover(cx, "queue-row-0", "queue-grip-0", None, |g, r| g.left() >= r.left() && g.right() <= r.left() + px(24.));
}

/// Routines: a routine's row shows its grip left of its glyph.
#[gpui::test]
fn a_routines_grip_shows_while_hovered(cx: &mut TestAppContext) {
    let cx = open(cx, Route::Automations);
    shows_on_hover(cx, "auto-row-morning-brief", "auto-grip-morning-brief", None, |g, r| g.left() >= r.left() && g.right() <= r.left() + px(14.));
}

/// The board: a card shows its grip at the end of its title's line, inside its padding, and the title ends before it.
#[gpui::test]
fn a_cards_grip_shows_while_hovered(cx: &mut TestAppContext) {
    let cx = open(cx, Route::Factory);
    let first = cx.update(|_, cx| crate::pages::factory::data::columns(&cx.global::<crate::pages::factory::FactoryState>().tickets)[0].1[0].id);
    let title = format!("ticket-title-{first}");
    shows_on_hover(cx, &format!("ticket-card-{first}"), &format!("ticket-grip-{first}"), Some(&title), |g, r| g.right() <= r.right() - px(13.) && g.left() >= r.center().x);
    // Hovered again: the title's room ends before the grip.
    let card = bounds(cx, &format!("ticket-card-{first}")).unwrap();
    point_at(cx, card.center());
    let (g, t) = (bounds(cx, &format!("ticket-grip-{first}")).unwrap(), bounds(cx, &title).unwrap());
    assert!(t.right() <= g.left(), "the title ends before the grip: {t:?} {g:?}");
}
