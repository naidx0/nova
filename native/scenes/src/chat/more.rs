//! The channel header's more button (`hdr-more`): the thread's own menu, the one its sidebar row opens
//! (`pages::foundations::sidebar_menu`), so Rename, Pin, Mark as read, Move to and Archive work from inside the thread
//! too; plus Turn into tickets where Factory offers it.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{canvas, point, px, App, Bounds, Entity, EntityId, Global, IntoElement, Pixels, Point, Styled, Window};
use nova_kit::overlays::{context, Lead, MenuEntry, MenuItem};
use nova_shell::SidebarTarget;

use super::view::ThreadView;
use crate::Nova;

/// The id of the menu the button opens when the thread has no sidebar row (a sample route the sidebar does not list).
pub const MENU: &str = "chat-more-menu";

#[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
/// Turn into tickets (Factory's split of a channel into tickets): Factory installs what the row runs; with none
/// installed the row is not offered, never drawn dead.
pub struct Tickets(pub Rc<dyn Fn(&Entity<ThreadView>, &mut App)>);

impl Global for Tickets {}

/// The rows this thread adds to its menu.
pub fn extra(view: &Entity<ThreadView>, cx: &App) -> Vec<MenuEntry> {
    extra_with(view, true, cx)
}

/// [`extra`], with Fork or without it (a sidebar row's menu has its own Fork).
fn extra_with(view: &Entity<ThreadView>, fork: bool, cx: &App) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    // Fork (`thread_fork`): a stored thread's own branch. On the sample the drawn model forks the same way.
    if fork && (nova_data::api(cx).is_none() || view.read(cx).real_thread().is_some()) {
        let v = view.clone();
        out.push(MenuEntry::Item(MenuItem::new("fork", Lead::Icon("git-branch"), "Fork").on_select(move |w, cx| v.update(cx, |v, cx| v.fork(w, cx)))));
    }
    // 836: not on an imported session: the split's card stands over a composer, and a read-only thread has none.
    let imported = view.read(cx).model.real.as_ref().is_some_and(|r| r.imported);
    if let Some(run) = cx.try_global::<Tickets>().map(|t| t.0.clone()).filter(|_| !imported) {
        let v = view.clone();
        out.push(MenuEntry::Item(MenuItem::new("tickets", Lead::Icon("grid-2x2"), "Turn into tickets").on_select(move |_, cx| run(&v, cx))));
    }
    out
}

/// The thread menu's width (the sidebar row menu's).
const WIDTH: f32 = 220.0;
/// The + menu's placement beside it in the header: under the button, right edges together, 6 apart.
const GAP: f32 = 6.0;

/// Where each thread view's more button was last drawn (window px).
#[derive(Default)]
struct Buttons(HashMap<EntityId, Bounds<Pixels>>);

impl Global for Buttons {}

pub(crate) fn forget(id: EntityId, cx: &mut App) {
    if cx.has_global::<Buttons>() {
        cx.global_mut::<Buttons>().0.remove(&id);
    }
}

/// Put inside the more button's `relative` wrapper: records where it is drawn, so its menu opens under it.
pub fn probe(view: EntityId) -> impl IntoElement {
    canvas(move |b, _, cx| { cx.default_global::<Buttons>().0.insert(view, b); }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

/// The point to open a context menu at so it sits as the header's + menu does (`Side::Bottom`, `Align::End`, gap 6):
/// its right edge on the button's, its top 6 under the button (a context menu sits its own gap below its point).
pub fn under(button: Bounds<Pixels>) -> Point<Pixels> {
    point(button.right() - px(WIDTH), button.bottom() + px(GAP - context::PLACEMENT.gap))
}

/// Opens the thread's menu under the header's more button (at `at`, the pointer, before the button was drawn): the
/// sidebar row's (found by this thread's route key in the window's sidebar) with this thread's rows after it.
pub fn open(view: &Entity<ThreadView>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let at = cx.try_global::<Buttons>().and_then(|b| b.0.get(&view.entity_id()).copied()).map_or(at, under);
    let key = view.read(cx).model.key.clone();
    let root = window.root::<Nova>().flatten();
    let section = root.as_ref().and_then(|r| r.read(cx).model.sections.iter().position(|s| s.channels.iter().any(|c| c.key == key)));
    // A thread row's menu forks already; the header adds Fork only where no row offers it.
    let extra = extra_with(view, section.is_none(), cx);
    // A group chat (774) is a Direct row: its row's menu, on the row's key (the view's without "dm:").
    let dm = root.as_ref().and_then(|r| r.read(cx).model.direct.iter().find(|d| d.key.as_ref() == key.strip_prefix("dm:").unwrap_or(&key)).map(|d| d.key.clone()));
    match (root, section) {
        (Some(root), Some(section)) => crate::pages::foundations::sidebar_menu::open_with(root.downgrade(), SidebarTarget::Thread { section, key }, at, extra, window, cx),
        (Some(root), None) if dm.is_some() => crate::pages::foundations::sidebar_menu::open_with(root.downgrade(), SidebarTarget::Dm(dm.unwrap_or_default()), at, extra, window, cx),
        _ if !extra.is_empty() => {
            context::open_at(MENU, at, WIDTH, extra, window, cx);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Modifiers, TestAppContext};
    use nova_shell::{Chrome, Route};

    use super::*;
    use crate::pages::foundations::sidebar_menu::THREAD_MENU;

    /// The channel header's more button opens the thread's own menu (its sidebar row's: Rename first) at the pointer,
    /// with Turn into tickets after it once Factory offers it; that row runs Factory's split on this thread.
    #[gpui::test]
    fn the_header_more_button_opens_the_thread_menu_with_turn_into_tickets(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let asked: Rc<Cell<usize>> = Rc::default();
        let seen = asked.clone();
        cx.update(|cx| cx.set_global(Tickets(Rc::new(move |v, cx| {
            assert_eq!(v.read(cx).model.key.as_ref(), "site-launch");
            seen.set(seen.get() + 1);
        }))));
        let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        // Contract change (Good Company BRAND.md 16): the bar's right is share and the pane toggle; the room's menu is a
        // row in Details, which the toggle opens.
        let pane = cx.debug_bounds("hdr-pane").expect("the bar's pane toggle").center();
        cx.simulate_click(pane, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        let more = cx.debug_bounds("hdr-more").expect("the header's more button").center();
        cx.simulate_click(more, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some(THREAD_MENU));
        // Frames as the window draws them: the first measures the menu, the next places it at the pointer.
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("sidebar-thread-menu-rename").is_some(), "the sidebar row's own items");
        let tickets = cx.debug_bounds("sidebar-thread-menu-tickets").expect("Turn into tickets").center();
        cx.simulate_click(tickets, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        assert_eq!(asked.get(), 1, "the row runs Mission Control's split for this thread");
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "and closes the menu");
    }

    /// The thread menu's Fork row calls `thread_fork` on the stored thread: the branch is stored as "<title> (fork)"
    /// and opens as its own thread.
    #[gpui::test]
    fn the_thread_menus_fork_row_forks_the_thread_and_opens_the_branch(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-fork"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Signup".into(), "claude".into(), None, None, None).unwrap();
        let key = crate::real::thread_key(id);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Channel(key.clone().into()), Chrome::Mac));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        // A session to fork: one answered turn on the fake agent leaves the thread's warm session.
        let view = cx.update(|_, cx| crate::chat::thread(&key, cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Draft the signup copy", cx);
            c.send(cx);
        });
        until(cx, "the turn finished", |cx| view.read_with(cx, |v, _| v.turn.is_idle()));
        // Contract change (Good Company BRAND.md 16): the bar's right is share and the pane toggle; the room's menu is a
        // row in Details, which the toggle opens.
        let pane = cx.debug_bounds("hdr-pane").expect("the bar's pane toggle").center();
        cx.simulate_click(pane, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        let more = cx.debug_bounds("hdr-more").expect("the header's more button").center();
        cx.simulate_click(more, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
        }
        let fork = cx.debug_bounds("sidebar-thread-menu-fork").expect("Fork").center();
        cx.simulate_click(fork, Modifiers::none());
        // The branch is stored and the app opens it as its own thread.
        until(cx, "the forked thread is stored", |_| api.list_threads().unwrap().iter().any(|t| t.title == "Signup (fork)"));
        let branch = api.list_threads().unwrap().into_iter().find(|t| t.title == "Signup (fork)").expect("the forked thread is stored");
        let opened = Route::Channel(crate::real::thread_key(branch.id).into());
        until(cx, "the fork opens as its own thread", |cx| nova.read_with(cx, |n, _| n.route == opened));
    }

    /// Runs the foreground until `done` holds. The turn and the fork run on the back end's threads: a deadline far
    /// beyond any load, not a count of naps, so a loaded gate only waits longer (Nov 24: 30 s of naps ran out).
    fn until(cx: &mut gpui::VisualTestContext, what: &str, done: impl Fn(&mut gpui::VisualTestContext) -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while !done(cx) {
            assert!(std::time::Instant::now() < end, "never happened: {what}");
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// The menu hangs under the more button as the header's + menu does (right edges together, 6 below), never at the
    /// pointer over the header's own buttons, wherever on the button the click lands.
    #[gpui::test]
    fn the_more_menu_opens_under_its_button_not_at_the_pointer(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        // Tall enough for the whole thread menu under the button (still-open S1 added Settle to it); a window too short
        // for it is the overlay's flip, which is not what this test is about.
        cx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1400.)));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        // Contract change (Good Company BRAND.md 16): the bar's right is share and the pane toggle; the room's menu is a
        // row in Details, which the toggle opens.
        let pane = cx.debug_bounds("hdr-pane").expect("the bar's pane toggle").center();
        cx.simulate_click(pane, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        let button = cx.debug_bounds("hdr-more").expect("the header's more button");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
        }
        let (menu, _) = cx.update(|_, cx| nova_kit::overlays::placed(cx)).expect("the menu is placed");
        let b = cx.update(|_, cx| nova_kit::overlays::to_layer(button, cx));
        assert!((menu.y - (b.bottom() + GAP)).abs() < 0.5, "6 under the button: menu {menu:?}, button {b:?}");
        assert!((menu.right() - b.right()).abs() < 0.5, "right edges together: menu {menu:?}, button {b:?}");
    }

    /// Good Company BRAND.md 16: a channel's bar holds share and the pane toggle; search and the menu are not in it.
    /// The toggle opens Details, which lists who is in and carries both; pressing the toggle again closes it.
    #[gpui::test]
    fn the_channel_bar_is_share_and_the_pane_toggle_and_details_holds_the_rest(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        assert!(cx.debug_bounds("hdr-add").is_some() && cx.debug_bounds("hdr-pane").is_some(), "share and the toggle are in the bar");
        for s in ["hdr-search", "hdr-more", "details-pane"] {
            assert!(cx.debug_bounds(s).is_none(), "{s} is not drawn while Details is closed");
        }
        let pane = cx.debug_bounds("hdr-pane").expect("the toggle").center();
        cx.simulate_click(pane, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        let details = cx.debug_bounds("details-pane").expect("Details opens beside the chat");
        for s in ["details-room-name", "details-member-0", "hdr-search", "hdr-more"] {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is in Details"));
            assert!(b.left() >= details.left() && b.right() <= details.right(), "{s} sits inside the pane: {b:?} in {details:?}");
        }
        // Panes-plan slice 1: with Details open its head takes the bar's right end, so the toggle rides over the chat.
        let moved = cx.debug_bounds("hdr-pane").expect("the toggle, over the chat").center();
        assert!(moved.x < details.left(), "the toggle stays clear of the pane's head");
        cx.simulate_click(moved, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        assert!(cx.debug_bounds("details-pane").is_none(), "the toggle closes it again");
    }
}

#[cfg(test)]
pub(crate) fn buttons_len(cx: &App) -> usize {
    cx.try_global::<Buttons>().map_or(0, |b| b.0.len())
}
