//! A queued message in a coding thread (T3 Code's queued turn, MIT, T3 Tools Inc.; Max, Nov 23 night): the person's
//! own bubble, faded, at the thread's foot under the live work, from the moment it is sent. When the turn ends (or the
//! person steers with it) it is sent, the ghost goes and the real bubble rises into its place with the sent arrival.
//! It replaces the "Queued" chip on the tray.

use gpui::{div, prelude::*, AnyElement, App, Entity, Window};
use nova_kit::icons::icon;
use nova_kit::controls::{hover_mix, hover_state, row_fade_listener};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{CHAT_COLUMN, CODING_COLUMN};
use nova_kit::{u, ActiveTheme};

use super::items::{body_text, bubble_box, dm_ink, BUBBLE_PAD_X, BUBBLE_PAD_Y};
use super::tray::{send_pills, tool};
use super::view::{EditTarget, ThreadView};

/// The meta row under a ghost ("Queued" and its tools): one 24 line, as T3 Code's.
const META_H: f32 = 24.0;
/// A ghost is the person's bubble at this much of its ink.
pub const GHOST_ALPHA: f32 = 0.5;
/// Between ghosts, and from the live work over them: a bubble's gap.
pub const GHOST_GAP: f32 = super::items::BUBBLE_GAP;
/// The words under a ghost.
pub const QUEUED: &str = "Queued";

/// The ghost's Steer at hover mix `h`: always whole (review 13 §1: it read as "will send", with no way to steer).
pub fn steer_alpha(_h: f32) -> f32 {
    1.0
}

/// Its edit and remove at hover mix `h`: on hover only.
pub fn tools_alpha(h: f32) -> f32 {
    h
}

/// The thread's queued messages as ghosts, in order, or nothing when none wait (or the thread is not a coding one).
pub fn ghosts(vs: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let queue = vs.model.goal.as_ref().map(|g| g.queue.clone()).filter(|q| !q.is_empty() && vs.ghosts())?;
    let w = if vs.coding { CODING_COLUMN } else { CHAT_COLUMN };
    let mut col = div().debug_selector(|| "ghosts".into()).w_full().max_w(u(w)).pb(u(GHOST_GAP)).flex().flex_col().items_end().gap(u(GHOST_GAP));
    for (i, text) in queue.iter().enumerate() {
        col = col.child(ghost(i, text, vs, view.clone(), window, cx));
    }
    Some(div().w_full().flex_none().flex().justify_center().px(u(nova_kit::units::sp_8)).child(col).into_any_element())
}

fn ghost(i: usize, text: &gpui::SharedString, vs: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = vs.model.key.clone();
    let id = gpui::ElementId::Name(format!("{key}-ghost-{i}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let editing = match &vs.editing {
        Some((EditTarget::Queue(e), area)) if *e == i => Some(area.clone()),
        _ => None,
    };
    let body: AnyElement = match editing.clone() {
        Some(area) => div().min_w(u(240.)).child(area).into_any_element(),
        None => body_text(text.clone(), &t).into_any_element(),
    };
    let bubble = bubble_box(true)
        .debug_selector(move || format!("ghost-{i}"))
        .bg(dm_ink(&t).mine)
        .opacity(if editing.is_some() { 1.0 } else { GHOST_ALPHA })
        .px(u(BUBBLE_PAD_X))
        .py(u(BUBBLE_PAD_Y))
        .child(body);
    // Under it, like T3's (review 13 §1): Steer, at full ink at rest so queue and steer are each one click; edit and
    // remove come on hover.
    let (e, x) = (view.clone(), view.clone());
    let tools = div()
        .opacity(tools_alpha(h))
        .flex()
        .items_center()
        .gap(u(2.))
        .child(tool(format!("{key}-g-edit-{i}"), "pencil", move |w, cx| e.update(cx, |v, cx| v.edit(EditTarget::Queue(i), w, cx)), window, cx))
        .child(tool(format!("{key}-g-del-{i}"), "x", move |_, cx| x.update(cx, |v, cx| v.remove_queued(i, cx)), window, cx));
    let steer = div().debug_selector(move || format!("ghost-steer-{i}")).opacity(steer_alpha(h)).child(send_pills(&key, i, view.clone(), cx));
    let meta = div()
        .debug_selector(move || format!("ghost-meta-{i}"))
        .h(u(META_H))
        .flex()
        .items_center()
        .gap(u(6.))
        .child(tools)
        .child(steer)
        .child(icon("queued", 12., t.text3))
        .child(label(QUEUED, Role::META, t.text3));
    div()
        .id(id)
        .on_hover(row_fade_listener(hs))
        .flex()
        .flex_col()
        .items_end()
        .gap(u(2.))
        .child(bubble)
        .child(meta)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::data::{self, Item, Span, Who};
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use std::time::Duration;

    fn mine(v: &ThreadView) -> Vec<String> {
        v.model
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Message { who: Who::Person { .. }, body, .. } => Some(body.iter().map(|s| match s { Span::Text(t) => t.to_string(), Span::Mention { name, .. } => format!("@{name}") }).collect()),
                Item::Bubble { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn tick(cx: &mut VisualTestContext, view: &Entity<ThreadView>, done: impl Fn(&ThreadView) -> bool) {
        for _ in 0..360 {
            cx.executor().advance_clock(Duration::from_millis(250));
            cx.run_until_parked();
            if view.read_with(cx, |v, _| done(v)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        panic!("not reached: {:?}", view.read_with(cx, |v, _| mine(v)));
    }

    /// SURFACES (Max, Nov 23 night): a message sent while a coding thread's turn runs is a ghost at the thread's foot,
    /// under the live work, at once, with no Queued chip; the turn's end sends it and it reads as the person's bubble,
    /// in order after the answer, the ghost gone.
    #[gpui::test]
    fn a_queued_message_is_a_ghost_at_the_foot_until_the_turn_ends_then_a_bubble_in_order(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("ghost-queue"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("ghost-queue-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Ghost".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        view.update(cx, |v, _| v.coding = true);
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        for text in ["STREAM 20 50", "then the docs"] {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            cx.run_until_parked();
        }
        view.update(cx, |v, cx| v.reload_goal(cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let ghost = cx.debug_bounds("ghost-0").expect("the queued message is a ghost at once");
        let rows = cx.debug_bounds("thread-rows").unwrap();
        let composer_top = cx.debug_bounds("composer-column").unwrap().top();
        assert!(ghost.bottom() <= rows.bottom() && ghost.bottom() <= composer_top, "at the thread's foot, over the box");
        let last = view.read_with(cx, |v, _| v.model.items.len() - 1);
        if let Some(live) = cx.debug_bounds(Box::leak(format!("msg-row-{last}").into_boxed_str())) {
            assert!(ghost.top() >= live.bottom(), "under the live work: {ghost:?} {live:?}");
        }
        assert!(cx.debug_bounds("queue-chip").is_none(), "no Queued chip");
        view.read_with(cx, |v, _| assert_eq!(mine(v), ["STREAM 20 50"], "not a sent bubble yet"));
        tick(cx, &view, |v| mine(v).len() == 2 && v.model.goal.as_ref().is_none_or(|g| g.queue.is_empty()));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("ghost-0").is_none(), "the ghost went when it was sent");
        view.read_with(cx, |v, _| {
            assert_eq!(mine(v), ["STREAM 20 50", "then the docs"], "a bubble, in order");
            let at = v.model.items.iter().rposition(|i| matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. })).unwrap();
            assert!(v.model.items[..at].iter().any(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. })), "after the first turn's answer");
        });
        let _ = std::fs::remove_dir_all(&folder);
    }
}
