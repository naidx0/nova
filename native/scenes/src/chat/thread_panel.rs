//! S1: a reply thread beside the conversation, Slack's way (UX-DECISIONS "Sub-threads as in Slack"). A message's hover
//! Reply in thread opens it: the message it answers on top, then the thread's own view (its replies and its composer)
//! under it. The first reply starts the thread under the conversation's (core `parent_id`, so the parent's replies row
//! counts it); a side thread that already exists (a `/btw` answer, a handoff's talk) opens the same way.

use gpui::{div, prelude::FluentBuilder, AnyElement, App, AppContext, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::icons::Mark;
use nova_kit::units::{hair, sp_2, sp_3, sp_4, sp_6, sp_8, HEADER_H};
use nova_kit::{u, ActiveTheme};

use super::data::{Item, Kind, Quote, RealRef, ThreadModel};
use super::view::ThreadView;

/// The panel's width beside the conversation, and the key prefix of a reply thread not stored yet.
pub const PANEL_W: f32 = 420.0;
pub const KEY: &str = "reply:";
/// The least the thread's replies and chat box keep under a tall post.
const REPLIES_MIN: f32 = 240.0;

/// The open reply thread: the message it answers (its place in the conversation) and the thread's view.
#[derive(Clone)]
pub struct Panel {
    pub parent: usize,
    pub view: Entity<ThreadView>,
    /// The message drawn on top, as the conversation draws it.
    pub post: Entity<Post>,
    /// Two Pilots' talk opened from a Pilot-to-Pilot line (`Item::Relay`), watched read-only instead of a reply thread.
    pub watch: Option<Watch>,
}

impl Panel {
    pub fn new(parent: usize, view: Entity<ThreadView>, host: &Entity<ThreadView>, cx: &mut App) -> Self {
        let post = cx.new(|_| Post { host: host.downgrade(), ix: parent });
        Self { parent, view, post, watch: None }
    }
}

/// Two Pilots' talk beside the chat (Grok's "Planner <-> X Assistant"): the Pilot that asked, the one it asked, the
/// sub-thread they talk in, and that talk drawn read-only. No chat box: the person watches.
#[derive(Clone)]
pub struct Watch {
    pub asker: Mark,
    pub other: Mark,
    pub thread: i64,
    pub talk: Entity<Talk>,
}

/// The talk's messages in order, each under its sender's face and name, drawn by the chat's own message rows.
pub struct Talk {
    host: Entity<ThreadView>,
    scroll: gpui::ScrollHandle,
}

impl Talk {
    /// The view that holds its messages (never drawn itself: it has a chat box).
    pub fn host(&self) -> Entity<ThreadView> {
        self.host.clone()
    }
    /// Its messages, as the chat holds them.
    pub fn items(&self, cx: &App) -> Vec<Item> {
        self.host.read(cx).model.items.clone()
    }
}

/// The talk's rows from sub-thread `child`'s own: what `asker` sent (the thread's prompts) under its name, what `other`
/// said under its own; work rows and the rest stay in the thread itself.
pub fn talk_items(items: Vec<Item>, asker: Mark, other: Mark) -> Vec<Item> {
    use super::data::Who;
    let said = |m: Mark, time: &str, body, id: Option<i64>| {
        let mut i = Item::message(Who::Pilot(m), time, body);
        if let Item::Message { id: at, .. } = &mut i {
            *at = id;
        }
        i
    };
    items
        .into_iter()
        .filter_map(|i| match i {
            Item::Message { who: Who::Person { .. }, time, body, id, .. } => Some(said(asker, &time, body, id)),
            Item::Bubble { spans, text, id, .. } => Some(said(asker, "", if spans.is_empty() { vec![super::data::t(&text)] } else { spans }, id)),
            Item::Message { who: Who::Pilot(_), time, body, id, .. } if !body.is_empty() => Some(said(other, &time, body, id)),
            Item::PilotLine { text, id, .. } if !text.is_empty() => Some(said(other, "", vec![super::data::t(&text)], id)),
            d @ Item::Day(_) => Some(d),
            _ => None,
        })
        .collect()
}

/// The watch of sub-thread `child` between `asker` and `other`, read from the store; `None` with no store.
pub fn watch(parent: &ThreadModel, asker: Mark, other: Mark, child: i64, cx: &mut App) -> Option<Watch> {
    let b = crate::pages::home::backend::back(cx)?;
    let items = talk_items(super::real::items_of(&b.api, child, false, other), asker, other);
    let model = talk_model(parent, asker, other, child, items);
    let host = cx.new(|cx| ThreadView::new(model, cx));
    let talk = cx.new(|_| Talk { host, scroll: gpui::ScrollHandle::new() });
    Some(Watch { asker, other, thread: child, talk })
}

/// The talk's own model: its items, read-only, beside `parent`.
pub fn talk_model(parent: &ThreadModel, asker: Mark, other: Mark, child: i64, items: Vec<Item>) -> ThreadModel {
    ThreadModel {
        key: format!("watch:{child}").into(),
        // Max, Nov 30 (1626-05: "it should just be in pills right... same way crockbot did that"): a direct thread's
        // bubbles, each Pilot's name over its own, the Markdown inside them.
        kind: Kind::Group,
        name: format!("{} and {}", asker.name(), other.name()).into(),
        items,
        goal: None,
        pilot: None,
        members: None,
        real: None,
        ..parent.clone()
    }
}

impl gpui::Render for Talk {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let me = cx.entity_id();
        let host = self.host.clone();
        let (n, solo) = {
            let v = host.read(cx);
            (v.model.items.len(), super::items::one_voice(&v.model.items))
        };
        let mut col = div().flex().flex_col().px(u(sp_8)).pt(u(sp_4)).pb(u(sp_8));
        for ix in 0..n {
            let (item, ui) = {
                let v = host.read(cx);
                let mut ui = v.item_ui_with(ix, None, solo);
                // The main chat's Pilot bubbles' spacing: a run's bubbles a bubble gap apart, a new run a turn under the
                // last, and nothing over the first (Max, Nov 30 1842-03: no empty band under the head).
                ui.gap = match (ix, ui.head) {
                    (0, _) => 0.0,
                    (_, true) => super::items::TURN_GAP,
                    (_, false) => super::items::BUBBLE_GAP,
                };
                (v.model.items[ix].clone(), ui)
            };
            let el = super::items::with_run_owner(me, || super::items::render(&item, &ui, &host, window, cx));
            col = col.child(div().debug_selector(move || format!("watch-row-{ix}")).child(el));
        }
        div().id("watch-talk").debug_selector(|| "watch-talk".into()).size_full().overflow_y_scroll().track_scroll(&self.scroll).child(col)
    }
}

/// The watch pane's head: both Pilots, each its face and name, the exchange glyph between them, then the X.
fn watch_head(w: &Watch, host: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let one = |m: Mark, sel: &'static str| {
        div()
            .debug_selector(move || sel.into())
            .flex()
            .items_center()
            .gap(u(sp_3))
            .min_w_0()
            .child(div().flex_none().child(nova_kit::icons::mark(m, WATCH_FACE, &t)))
            .child(label(m.name().to_string(), Role::SECTION, t.text1).min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden())
    };
    let host = host.clone();
    let x = super::side::head_button("watch-close", "x", "Close", move |_, cx| host.update(cx, |v, cx| v.close_thread_panel(cx)), window, cx);
    div()
        .debug_selector(|| "watch-head".into())
        .flex_none()
        .h(u(HEADER_H))
        .w_full()
        .px(u(sp_8))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(one(w.asker, "watch-head-asker"))
        .child(icon("arrow-left-right", 14., t.text3))
        .child(one(w.other, "watch-head-other"))
        .child(div().flex_1())
        .child(x)
        .into_any_element()
}

/// The watch pane's Close chat bar sits as the chat box does: the gutter a thread keeps beside an open pane, and the box's
/// gap over the window's floor.
pub const FOOT_INSET: f32 = super::view::BESIDE_GUTTER;
pub const FOOT_GAP: f32 = super::view::COMPOSER_FOOT;

/// A face in the watch pane's head.
pub const WATCH_FACE: f32 = 20.0;

/// Max's walk, Nov 27 17:39 (22.png): the post on top is drawn as the conversation draws it, its track, its words as
/// Markdown and what it made, never its first line as plain text. A view of its own, so it reads the conversation once
/// that has drawn.
pub struct Post {
    host: gpui::WeakEntity<ThreadView>,
    ix: usize,
}

impl gpui::Render for Post {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let Some(host) = self.host.upgrade() else {
            return div().into_any_element();
        };
        let drawn = {
            let v = host.read(cx);
            v.model.items.get(self.ix).cloned().map(|item| {
                let mut ui = v.item_ui_with(self.ix, None, super::items::one_voice(&v.model.items));
                ui.gap = 0.0;
                (item, ui)
            })
        };
        let Some((item, ui)) = drawn else {
            return div().into_any_element();
        };
        let me = cx.entity_id();
        let el = super::items::with_run_owner(me, || super::items::render(&item, &ui, &host, window, cx));
        div().id("thread-panel-parent-item").debug_selector(|| "thread-panel-parent-item".into()).child(el).into_any_element()
    }
}

/// The key of message `ix`'s reply thread in conversation `key` before it is stored.
pub fn key(conversation: &str, ix: usize) -> String {
    format!("{KEY}{conversation}/{ix}")
}

/// The reply thread's model before its first reply: empty, called Thread, its turns run by whoever runs the
/// conversation, and stored on its first send under the conversation's thread (`None` when that thread is not stored).
pub fn fresh(parent: &ThreadModel, ix: usize) -> Option<ThreadModel> {
    let real = match parent.real.as_ref() {
        Some(r) => Some(RealRef { agent: r.agent.clone(), model: r.model.clone(), effort: r.effort.clone(), teammate: r.teammate.clone(), project: r.project.clone(), parent: Some(r.thread_id?), reply_to: parent.items.get(ix).and_then(Quote::of).and_then(|q| q.id), ..Default::default() }),
        None => None,
    };
    Some(ThreadModel {
        key: key(&parent.key, ix).into(),
        kind: Kind::Channel,
        name: "Thread".into(),
        placeholder: "Reply".into(),
        items: Vec::new(),
        goal: None,
        real,
        ..parent.clone()
    })
}

/// What the panel shows on top for the row it opened from: a message's speaker and words, a handoff's who-to-whom and
/// task, a `/btw`'s Pilot and question.
pub fn parent_line(item: &super::data::Item) -> Option<(gpui::SharedString, gpui::SharedString)> {
    use super::data::Item;
    match item {
        Item::Handoff { from, to, task, .. } => Some((format!("{} to {}", from.name(), to.name()).into(), task.clone())),
        Item::Aside { mark, question, .. } => Some((mark.name().into(), question.clone())),
        i => Quote::of(i).map(|q| (q.name, q.text)),
    }
}

/// The view message `ix` of `v` opens: the stored side thread `child`, or its reply thread (made on first open).
pub fn child_view(v: &ThreadView, ix: usize, child: Option<i64>, cx: &mut App) -> Option<Entity<ThreadView>> {
    parent_line(v.model.items.get(ix)?)?;
    if let Some(c) = child {
        return Some(super::thread(&crate::real::thread_key(c), cx));
    }
    let k = key(&v.model.key, ix);
    if super::has_thread(&k, cx) {
        return Some(super::thread(&k, cx));
    }
    let model = fresh(&v.model, ix)?;
    let view = cx.new(|cx| ThreadView::new(model, cx));
    super::store(cx).views.insert(k.into(), view.clone());
    Some(view)
}

/// The panel, or `None` while no reply thread is open (or its message is gone).
pub fn pane(v: &ThreadView, host: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<super::side::Pane> {
    let t = cx.theme().clone();
    let panel = v.reply_panel.clone()?;
    if let Some(w) = &panel.watch {
        let head = watch_head(w, host, window, cx);
        // Grok's 1524-01: Close chat at the talk's foot, outside its scroll so it stays while the talk scrolls; it closes
        // the pane as the head's X does. Max, Nov 30 19:28 (1928-01: "Almost like the chat box but just with the chat box
        // size"): the chat box's bar, inset and gap.
        let close = {
            let host = host.clone();
            nova_kit::controls::composer::bar("watch-close-chat", "Close chat", move |_, cx| host.update(cx, |v, cx| v.close_thread_panel(cx)), window, cx)
        };
        let body = div()
            .id("thread-panel")
            .debug_selector(|| "watch-pane".into())
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(w.talk.clone()))
            .child(div().flex_none().px(u(FOOT_INSET)).pt(u(sp_4)).pb(u(FOOT_GAP)).child(close))
            .into_any_element();
        return Some(super::side::Pane { head, body });
    }
    let (who, words) = v.model.items.get(panel.parent).and_then(parent_line)?;
    let place = if v.model.kind.direct() { v.model.name.to_string() } else { nova_kit::typeface::channel_name(&v.model.name) };

    let host = host.clone();
    let head = super::side::head(
        "thread-open",
        "Thread".into(),
        Some(place.into()),
        vec![],
        "thread-panel-close",
        move |_, cx| host.update(cx, |v, cx| v.close_thread_panel(cx)),
        window,
        cx,
    );

    let item = &v.model.items[panel.parent];
    let parent = div().flex_none().pb(u(sp_6)).flex().flex_col();
    let parent = match item {
        Item::Message { .. } | Item::PilotLine { .. } | Item::Bubble { .. } => parent.child(panel.post.clone()),
        _ => parent
            .px(u(sp_8))
            .gap(u(sp_2))
            .child(label(who, Role::SECTION, t.text1))
            .child(label(words, Role::BODY, t.text1).whitespace_normal()),
    };

    let body = div()
        .id("thread-panel")
        .debug_selector(|| "thread-panel".into())
        .size_full()
        .flex()
        .flex_col()
        // owner's walk, Nov 28 (06.png): a post taller than the panel pushed the replies and the chat box out of it. The
        // post scrolls in what the thread leaves it.
        .child(
            div()
                .id("thread-panel-parent-scroll")
                .debug_selector(|| "thread-panel-parent".into())
                .flex_initial()
                .min_h_0()
                .overflow_y_scroll()
                .border_b(hair(0.5))
                .border_color(t.hairline)
                .child(parent),
        )
        // The replies, then the box, follow the post. A thread with replies fills the pane (the replies scroll in it,
        // at least 240 px under a tall post); a fresh one is only its box, with what is left under the box, never
        // between the post and it.
        .child({
            let replied = !panel.view.read(cx).model.items.is_empty();
            // The thread's view lays its box out from its own foot, so a fresh thread is given the box's band.
            let band = panel.view.update(cx, |v, cx| v.stack_height(cx)) + ThreadView::stack_gap();
            div()
                .when(replied, |d| d.flex_1().min_h(u(REPLIES_MIN)))
                .when(!replied, |d| d.flex_none().h(u(band + sp_6)))
                .flex()
                .flex_col()
                .pt(u(sp_6))
                .child(div().debug_selector(|| "thread-panel-replies".into()).flex_1().min_h_0().relative().child(panel.view.clone()))
        })
        .when(panel.view.read(cx).model.items.is_empty(), |d| d.child(div().flex_1()))
        .into_any_element();
    Some(super::side::Pane { head, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_reply_thread_starts_under_its_conversation() {
        use super::super::data::{ChatSource, Fixtures};
        let mut m = Fixtures.thread("site-launch");
        let f = fresh(&m, 3).expect("a sample conversation");
        assert_eq!(f.key.as_ref(), "reply:site-launch/3");
        assert!(f.items.is_empty() && f.goal.is_none() && f.real.is_none());
        m.real = Some(RealRef { thread_id: Some(7), agent: "claude".into(), project: Some("/p".into()), ..Default::default() });
        let r = fresh(&m, 0).unwrap().real.unwrap();
        assert_eq!((r.thread_id, r.parent, r.agent.as_str(), r.project.as_deref()), (None, Some(7), "claude", Some("/p")));
        m.real.as_mut().unwrap().thread_id = None;
        assert!(fresh(&m, 0).is_none(), "an unstored conversation has no thread to reply under");
    }
}
