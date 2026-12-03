//! A sub-thread opened beside a chat gets the panel's width: a coding sub-thread's run card starts on its rail there
//! (it took most of the panel, so the thread's words wrapped one to a line), and the preview over a thread's replies
//! keeps its words inside its card.
#![cfg(test)]
use gpui::{div, px, size, AppContext, Bounds, Entity, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::data::{self, spans, ChatSource, Item, Who};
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

/// A coding sub-thread opened beside a Pilot's DM keeps its side panel as the column of icons at the panel's edge, so
/// the thread's words have the panel's width; the card stood beside them and left the words a sliver. Contract change
/// (one panel glyph stood for the side panel and lifted its rows): no state shows one lone glyph, so short of room the
/// panel is its column, and a pointer over it opens the panel's card over the column, More last (contract change: the
/// column lifted into a slim card of its own). Control: the same thread as its own page stands its rows.
#[gpui::test]
fn a_coding_sub_thread_beside_a_chat_keeps_its_side_panel_as_its_column(cx: &mut TestAppContext) {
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
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "side-list-context").is_none(), "neither the card nor the rows stand in the panel");
    assert!(at(vcx, "side-list-open").is_none(), "never one lone panel glyph");
    let rail = at(vcx, "side-rail").expect("the side panel is its column of icons");
    assert!(rail.left() >= panel.left() && rail.right() <= panel.right() + px(0.5), "the rail is at the panel's edge: {rail:?} in {panel:?}");
    let column = at(vcx, "composer-column").expect("the sub-thread's chat box");
    assert!(f32::from(column.size.width) >= f32::from(panel.size.width) - f32::from(rail.size.width) - 64.0, "the thread has the panel's width: {column:?} in {panel:?}");
    assert!(!super::obs::minimized(), "the person's own choice for the panel is untouched");
    vcx.simulate_mouse_move(rail.center(), None, gpui::Modifiers::none());
    settle(vcx);
    assert!(at(vcx, "side-list-context").is_some() && at(vcx, "side-list-more").is_some() && at(vcx, "side-rail-more").is_none(), "the pointer opens the panel's card over the column, More last");
    // Control: as its own page the coding thread stands its rows (the side panel's scene).
    let s = crate::registry::find("ob-side").expect("the side panel's scene");
    let route = (s.route)();
    let (_page, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    assert!(at(vcx, "side-list-context").is_some(), "control: on its own page the rows stand");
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

/// A view drawn as a page is: cached, its stage's moving parts drawn over it.
struct Paged(Entity<ThreadView>);

impl Render for Paged {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let stage = self.0.read(cx).stage.clone();
        div().size_full().relative().child(self.0.clone().cached(gpui::StyleRefinement::default().size_full())).child(stage.layer())
    }
}

/// A sub-thread opened beside a chat shows its live run's moving words. Opened as its own page first, the thread's
/// moving words (its working line's shimmer) went to its stage, which only its page drew over itself; beside a chat
/// nothing drew that stage, so the working line was a chevron with no words while the run went on. Counted in the
/// stage's draws: the chat beside it has nothing of its own that moves. Control: on its own page they are drawn.
#[gpui::test]
fn a_sub_threads_live_words_show_beside_a_chat(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let child = cx.update(|cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    child.update(cx, |c, _| c.coding = true);
    // Moving parts drawn over a few frames of `v` (the working line's first word sweeps in first, in place).
    let drawn = |vcx: &mut VisualTestContext, v: &Entity<ThreadView>| {
        let before = nova_kit::motion::renders().0;
        for _ in 0..4 {
            vcx.update(|_, cx| v.update(cx, |_, cx| cx.notify()));
            settle(vcx);
        }
        nova_kit::motion::renders().0 - before
    };
    let (_page, pcx) = cx.add_window_view({
        let child = child.clone();
        move |_, _| Paged(child)
    });
    pcx.simulate_resize(size(px(1404.), px(864.)));
    settle(pcx);
    assert!(drawn(pcx, &child) > 0, "control: on its own page its live run's moving words are drawn");
    // Then beside a chat that has one still message.
    let host = cx.update(|cx| {
        cx.new(|cx| {
            let mut v = ThreadView::new(data::Fixtures.thread("site-launch"), cx);
            v.set_items(vec![Item::message(Who::priya(), "11:40", spans("The signup form is next."))]);
            v
        })
    });
    let (_chat, vcx) = cx.add_window_view({
        let host = host.clone();
        move |_, _| Paged(host)
    });
    vcx.simulate_resize(size(px(1404.), px(864.)));
    settle(vcx);
    host.update(vcx, |v, cx| {
        let me = cx.entity();
        v.reply_panel = Some(super::thread_panel::Panel::new(0, child.clone(), &me, cx));
        cx.notify();
    });
    settle(vcx);
    assert!(at(vcx, "thread-panel").is_some(), "control: the thread opens beside the chat");
    assert!(drawn(vcx, &host) > 0, "beside the chat its live run's moving words are drawn, not left blank");
}
