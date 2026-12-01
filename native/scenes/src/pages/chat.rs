//! Chat pages: the new thread (101), channels (102 to 104, 111 to 114) and DMs (105 to 110). The
//! area lives in `crate::chat`; these are the router's entry points.
//!
//! The thread is a cached view: a frame that only moves a running turn's loops (they draw on the
//! thread's stage, above it) reuses the thread as drawn instead of rendering it again.
//!
//! On the person's data a thread opened for the first time draws its skeleton at once and loads right after that frame
//! (a long thread takes tens of milliseconds to read), then fades in over it: the click answers in the same frame.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, StyleRefinement, Styled, Window};
use nova_kit::motion::{ease, Transition};
use nova_kit::units::{CHAT_COLUMN, sp_2, sp_16};
use nova_kit::{u, ActiveTheme};
use nova_shell::HeaderTitle;

use super::Page;
use crate::SceneFlags;

thread_local! {
    /// Threads first opened on this run: `None` while loading behind the skeleton, then the fade they come in with.
    static OPENED: RefCell<HashMap<String, Option<Transition>>> = RefCell::new(HashMap::new());
    /// The thread that took the keyboard since the route last changed; `None` right after a change.
    static ENTERED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The route changed: the next thread page drawn takes the keyboard in its chat box, unless the change was a step
/// through the sidebar's rows by key (`keyed`), which keeps the keyboard where it is.
pub fn route_changed(keyed: bool) {
    ENTERED.with(|e| *e.borrow_mut() = if keyed { Some(KEYED.into()) } else { None });
}

/// [`ENTERED`] after a keyed step: no thread takes the keyboard until the route changes another way.
const KEYED: &str = "\u{0}keyed";

/// T3 Code's focus on thread open (MIT, T3 Tools Inc.): a thread opened again takes the keyboard in its chat box, as it
/// does the first time (the view's own autofocus, which scenes leave alone), so typing goes straight in. Once per
/// opening, so a later Escape or click elsewhere is left alone; not under an open overlay.
fn enter(key: &str, view: &gpui::Entity<crate::chat::view::ThreadView>, cx: &mut App) {
    if ENTERED.with(|e| e.borrow().as_deref().is_some_and(|k| k == key || k == KEYED)) {
        return;
    }
    ENTERED.with(|e| *e.borrow_mut() = Some(key.to_string()));
    if nova_kit::overlays::open_id(cx).is_none() {
        view.update(cx, |v, cx| {
            v.focus_again();
            cx.notify();
        });
    }
}

/// The person's data, a thread not opened yet: its skeleton page now and the thread right after; `Ok` with the title
/// when the thread can draw (scenes and tests on samples load at once).
#[allow(clippy::result_large_err)] // Page is large; boxing it touches the 2 private callers for one skeleton path
fn skeleton_first(key: &str, title: HeaderTitle, cx: &mut App) -> Result<HeaderTitle, Page> {
    if !matches!(nova_data::source(cx), nova_data::Source::Real(_)) || crate::chat::has_thread(key, cx) {
        return Ok(title);
    }
    if OPENED.with(|o| o.borrow().contains_key(key)) {
        return Err(Page { title, right: None, body: skeleton(cx) });
    }
    OPENED.with(|o| o.borrow_mut().insert(key.to_string(), None));
    let k = key.to_string();
    // Spawned while this frame draws, the load runs after the skeleton is on screen.
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            crate::chat::thread(&k, cx);
            OPENED.with(|o| o.borrow_mut().insert(k, Some(Transition::start(ease::REVEAL))));
            cx.refresh_windows();
        });
    })
    .detach();
    Err(Page { title, right: None, body: skeleton(cx) })
}

/// A thread's shape while it loads: a few quiet message blocks above a composer outline, nothing moving.
fn skeleton(cx: &App) -> AnyElement {
    let t = cx.theme();
    let bar = |w: f32| div().h(u(9.)).w(u(w)).rounded(u(nova_kit::units::radius::PILL)).bg(t.fill);
    let message = |lines: &[f32]| {
        div()
            .flex()
            .gap(u(12.))
            .child(div().flex_none().size(u(28.)).rounded_full().bg(t.fill))
            .child(div().flex_1().flex().flex_col().gap(u(10.)).pt(u(sp_2)).child(bar(92.)).children(lines.iter().map(|w| bar(*w))))
    };
    let column = div()
        .w_full()
        .max_w(u(CHAT_COLUMN))
        .flex()
        .flex_col()
        .gap(u(sp_16))
        .child(message(&[520., 380.]))
        .child(message(&[610., 560., 240.]))
        .child(message(&[430.]))
        .child(message(&[580., 310.]));
    // The composer pill's place (46 tall, 22 above the bottom).
    let composer = div().w_full().max_w(u(CHAT_COLUMN)).h(u(46.)).rounded(u(nova_kit::units::radius::PILL)).border(nova_kit::units::hair(0.5)).border_color(t.border_card);
    div()
        .size_full()
        .relative()
        .bg(t.bg)
        .debug_selector(|| "thread-skeleton".into())
        .child(div().absolute().left_0().right_0().top_0().bottom(u(110.)).px(u(16.)).flex().flex_col().justify_end().items_center().child(column))
        .child(div().absolute().left_0().right_0().bottom(u(22.)).px(u(16.)).flex().justify_center().child(composer))
        .into_any_element()
}

fn cached(key: &str, mut page: Page, window: &mut Window, cx: &mut App) -> Page {
    let view = crate::chat::thread(key, cx);
    enter(key, &view, cx);
    let (stage, empty) = (view.read(cx).stage.clone(), view.read(cx).model.items.is_empty());
    // An empty thread runs no turn; drawn in place, its centred hero keeps its sub-pixel layout.
    let thread = if empty { view.into_any_element() } else { view.cached(StyleRefinement::default().size_full()).into_any_element() };
    // Its loops draw on the stage: above the page when the page's owner draws the live stages (Nova keeps the page
    // column as drawn meanwhile), here otherwise.
    let layer = (!crate::pages::live(&stage)).then(|| stage.layer());
    let body = div().size_full().relative().child(thread).children(layer);
    // Just loaded behind its skeleton: the thread fades in over it.
    let reveal = OPENED.with(|o| o.borrow().get(key).copied().flatten()).filter(Transition::active);
    page.body = match reveal {
        Some(tr) => {
            let p = tr.tick(window, cx);
            let under = div().absolute().size_full().opacity(1.0 - p).child(skeleton(cx));
            div().size_full().relative().child(under).child(body.absolute().opacity(p)).into_any_element()
        }
        None => body.into_any_element(),
    };
    page
}

/// Thread `key`'s view was let go (`chat::KEPT_VIEWS`): it loads again behind its skeleton when next shown.
pub(crate) fn forget_opened(key: &str) {
    OPENED.with(|o| o.borrow_mut().remove(key));
}

/// The Pilots changed (862): the views drawn for the old state go, and load again behind a skeleton when next shown.
pub fn pilots_moved(cx: &mut App) {
    for k in crate::chat::pilots_moved(cx) {
        OPENED.with(|o| o.borrow_mut().remove(&k));
    }
}

pub fn new_thread(window: &mut Window, cx: &mut App) -> Page {
    let page = crate::chat::new_thread(window, cx);
    cached("new", page, window, cx)
}

pub fn channel(name: &str, _flags: SceneFlags, window: &mut Window, cx: &mut App) -> Page {
    if let Some(chat) = crate::chat::peer::chat_of(name) {
        return crate::chat::peer::page(chat, window, cx);
    }
    // A Pilot's DM reached on its thread key (a kept route) is the DM's page on its one `dm:` view (826): never a
    // `t<id>` view, which the DM would otherwise rebuild on every frame.
    if let Some(mate) = crate::chat::pilot_dm(name, cx) {
        return dm(&mate, window, cx);
    }
    let title = HeaderTitle::Channel(nova_shell::noted_title(name, cx).unwrap_or_default());
    if let Err(page) = skeleton_first(name, title, cx) {
        return page;
    }
    let page = crate::chat::channel(name, window, cx);
    let mut page = cached(name, page, window, cx);
    // Turn into tickets: its card over the channel's composer, and /tickets (pages/factory/split.rs).
    let view = crate::chat::thread(name, cx);
    page.body = crate::pages::factory::split::around(&view, page.body, window, cx);
    page
}

/// The kept 1:1 peer chat with the friend whose machine key is `key` (1239), while the peer node runs.
pub fn person_chat(key: &str, cx: &App) -> Option<String> {
    let live = nova_data::api(cx)?.live.get()?.clone();
    let p = live.peers.get()?.clone();
    nova_data::peers::one_to_one(&live.data, &p, key)
}

pub fn dm(name: &str, window: &mut Window, cx: &mut App) -> Page {
    // 1239: a friend's row opens your 1:1 peer chat with them, else Settings > People, where they are.
    if let Some(key) = crate::real::person_of(name) {
        return match person_chat(key, cx) {
            Some(chat) => crate::chat::peer::page(&chat, window, cx),
            None => crate::pages::settings::page("people", window, cx),
        };
    }
    let key = format!("dm:{name}");
    let title = HeaderTitle::Plain(nova_shell::noted_title(&key, cx).unwrap_or_default());
    if let Err(page) = skeleton_first(&key, title, cx) {
        return page;
    }
    let page = crate::chat::dm(name, window, cx);
    cached(&key, page, window, cx)
}
