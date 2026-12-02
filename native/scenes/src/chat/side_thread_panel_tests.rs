//! A sub-thread opened beside a chat gets the panel's width: a coding sub-thread's run card starts on its rail there
//! (it took most of the panel, so the thread's words wrapped one to a line), and the preview over a thread's replies
//! keeps its words inside its card.
#![cfg(test)]
use gpui::{div, px, size, Bounds, Entity, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::data::Item;
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        cx.set_reduce_motion(true);
    });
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

fn at(cx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

struct Holder(Entity<ThreadView>);

impl Render for Holder {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

/// A coding sub-thread opened beside a Pilot's DM starts with its run card on the rail at the panel's edge, so the
/// thread's words have the panel's width; the card stood beside them and left the words a sliver. Control: the same
/// thread as its own page stands its card.
#[gpui::test]
fn a_coding_sub_thread_beside_a_chat_starts_with_its_card_on_the_rail(cx: &mut TestAppContext) {
    init(cx);
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(864.)));
    settle(vcx);
    let dm = vcx.update(|_, cx| super::thread("dm:Lead", cx));
    let child = vcx.update(|_, cx| super::thread(key, cx));
    // A thread with a project and turns is a coding thread (`ThreadView::new`); the fixture says so by hand.
    child.update(vcx, |c, _| c.coding = true);
    dm.update(vcx, |v, cx| {
        let host = cx.entity();
        let p = v.model.items.iter().position(|i| matches!(i, Item::Message { .. } | Item::PilotLine { .. })).unwrap_or(0);
        v.reply_panel = Some(super::thread_panel::Panel::new(p, child.clone(), &host, cx));
        cx.notify();
    });
    settle(vcx);
    let panel = at(vcx, "thread-panel").expect("the sub-thread opens beside the DM");
    assert!(at(vcx, "obs-card").is_none(), "the card does not stand in the panel");
    let rail = at(vcx, "obs-rail").expect("the card starts on its rail");
    assert!(rail.left() >= panel.left() && rail.right() <= panel.right() + px(0.5), "the rail is at the panel's edge: {rail:?} in {panel:?}");
    let column = at(vcx, "composer-column").expect("the sub-thread's chat box");
    assert!(f32::from(column.size.width) >= f32::from(panel.size.width) - f32::from(rail.size.width) - 64.0, "the thread has the panel's width: {column:?} in {panel:?}");
    assert!(!super::obs::minimized(), "the person's own choice for the card is untouched");
    // Control: as its own page the coding thread stands its card (the run card's scene).
    let s = crate::registry::find("ob-card").expect("the run card's scene");
    let route = (s.route)();
    let (_page, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    assert!(at(vcx, "obs-card").is_some(), "control: on its own page the card stands");
}

/// The preview over a thread's replies keeps a long reply inside its card, cut with an ellipsis; it ran past the
/// card's right edge over the chat beside it.
#[gpui::test]
fn the_reply_preview_keeps_a_long_reply_inside_its_card(cx: &mut TestAppContext) {
    init(cx);
    super::stage(super::Moment::GoalQueue103);
    let view = cx.update(|cx| super::thread("site-launch", cx));
    let long = "I'll pick this up: first let me find the harbor project and the research document. Empty output, let me check the directory listing again and then read the brief.";
    view.update(cx, |v, _| {
        for i in v.model.items.iter_mut() {
            if let Item::Message { replies: Some(r), .. } = i {
                for e in r.entries.iter_mut() {
                    e.text = long.into();
                }
                r.title = format!("{long} (title)").into();
            }
        }
    });
    let (_root, vcx) = cx.add_window_view({
        let view = view.clone();
        move |_, _| Holder(view)
    });
    for _ in 0..8 {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        if at(vcx, "thread-preview").is_some() {
            break;
        }
    }
    let card = at(vcx, "thread-preview").expect("103 stages the preview open");
    let text = at(vcx, "thread-preview-entry-0-text").expect("the reply's words");
    assert!(text.right() <= card.right(), "the reply's words end inside the card: {text:?} in {card:?}");
    let title = at(vcx, "thread-preview-title").expect("the title");
    assert!(title.right() <= card.right(), "the title ends inside the card: {title:?} in {card:?}");
}

/// A sub-thread opened beside a chat shows its live run's moving words. Opened as its own page first, the thread's
/// moving words (its working line's shimmer) went to its stage, which only its page drew over itself; beside a chat
/// nothing drew that stage, so the working line was a chevron with no words while the run went on. Control: on its
/// own page the words are drawn.
#[gpui::test]
fn a_sub_threads_live_words_show_beside_a_chat(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    // The working line's first word sweeps in (in place) before its words move on the stage: once the sweep has run
    // out (`settle`), the thread draws again, as its next frame would.
    let later = |vcx: &mut VisualTestContext| {
        for k in [crate::pages::surfaces::SAMPLE_THREAD, "dm:Lead"] {
            vcx.update(|_, cx| super::thread(k, cx).update(cx, |_, cx| cx.notify()));
        }
        settle(vcx);
    };
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    // A stored thread opens as a chat page of its own (`Route::Channel` of its key), as the sidebar's row opens it.
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(Route::Channel(key.into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(864.)));
    settle(vcx);
    let child = vcx.update(|_, cx| super::thread(key, cx));
    child.update(vcx, |c, _| c.coding = true);
    settle(vcx);
    later(vcx);
    let ix = child
        .read_with(vcx, |c, _| c.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(w), .. } if w.steps.iter().any(|s| s.running))))
        .expect("control: the thread's run is live");
    let said = |vcx: &mut VisualTestContext| {
        ["Working", "Thinking", "Editing"].into_iter().find(|w| at(vcx, &format!("work-row-{ix}-says-{w}")).is_some()).expect("its working line")
    };
    let line = |vcx: &mut VisualTestContext| at(vcx, &format!("work-row-{ix}-words")).expect("its working line's words");
    let staged = |vcx: &mut VisualTestContext, words: Bounds<Pixels>| {
        // The stage draws over the line's words: any staged words whose box is the line's own.
        vcx.debug_selectors().into_iter().filter(|(s, _)| s.starts_with("staged-")).any(|(_, b)| (b.origin.y - words.origin.y).abs() < px(1.) && (b.origin.x - words.origin.x).abs() < px(1.))
    };
    let _ = said(vcx);
    let own = line(vcx);
    assert!(staged(vcx, own), "control: on its own page the working line's words are drawn over it");
    // The person goes to Lead's chat and opens the thread beside it.
    vcx.update(|w, cx| crate::pages::surfaces::go(Route::Dm("Lead".into()), w, cx));
    settle(vcx);
    let dm = vcx.update(|_, cx| super::thread("dm:Lead", cx));
    dm.update(vcx, |v, cx| {
        let host = cx.entity();
        let p = v.model.items.iter().position(|i| matches!(i, Item::Message { .. } | Item::PilotLine { .. })).unwrap_or(0);
        v.reply_panel = Some(super::thread_panel::Panel::new(p, child.clone(), &host, cx));
        cx.notify();
    });
    settle(vcx);
    later(vcx);
    let panel = at(vcx, "thread-panel").expect("the thread opens beside the chat");
    let _ = said(vcx);
    let beside = line(vcx);
    assert!(panel.contains(&beside.center()), "control: the working line is in the panel: {beside:?} in {panel:?}");
    assert!(staged(vcx, beside), "beside the chat the working line's words are drawn over it, not left blank");
}
