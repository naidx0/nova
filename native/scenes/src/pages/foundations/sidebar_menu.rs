//! The sidebar's right-click menus and its drag and drop (the shell draws the rows and reports the
//! target; this module decides what each one offers and does it).
//!
//! On the person's data every item goes through the store: Rename (`thread_rename`, a group chat's
//! `chat_rename`), Pin (`thread_set_pinned`), Mark as read (`thread_mark_seen`), Move to
//! (`thread_set_project`), a thread's Settle and Restore (`thread_settle`, T3 Code's archive), a channel's Archive
//! (`thread_set_archived`, with Undo), a section's New thread
//! (`create_thread`), a Pilot's Pause (`pilot_pause`), its settings and Remove
//! (`teammate_remove`, after a confirm). Review 10 (Max, Nov 20 2026: "whatever T3 Code allows"): a thread also marks
//! unread (`thread_mark_unread`), forks (`thread_fork`), copies its id and its folder, and deletes (`thread_delete`,
//! after a confirm); a group chat renames; a row the store does not hold (a friend's chat) still pins and takes an
//! icon. Items with no back end are not offered. Scenes and tests on the sample change the drawn model the same way.
//!
//! Layout (the person's, per workspace: core `sidebar`): a drag reorders threads within a section, moves a thread to
//! another project section, reorders the sections and Direct, reorders Direct's rows, and pins a row (onto the Pinned
//! block) or unpins it (out of it). Pin and Unpin on every row kind do the same. The layout is laid over every rebuild
//! of the sidebar; rows it has never seen (a new thread) come first, as the store lists them.

use std::sync::Arc;

use gpui::{App, Global, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window};
use nova_data::Api;
use nova_kit::overlays::{self, context, Lead, MenuEntry, MenuItem, Toast};
use nova_shell::{Route, SidebarModel, SidebarTarget};

use super::settings;
use crate::Nova;

/// Context menu ids (tests and scenes look for them).
pub const THREAD_MENU: &str = "sidebar-thread-menu";
pub const MOVE_MENU: &str = "sidebar-move-menu";
pub const ICON_MENU: &str = "sidebar-icon-menu";
pub const COLOR_MENU: &str = "sidebar-color-menu";

/// The icons a person can give a row (Max, Nov 19: "allow people to change the icons"), all from the brand's
/// icons.json: the icon's name and the word the menu says. A row with none chosen draws its kind's own, so a coding
/// thread on this computer is the laptop by default.
pub const ICON_CHOICES: [(&str, &str); 8] = [
    ("laptop", "Laptop"),
    ("code", "Code"),
    ("terminal", "Terminal"),
    ("globe", "Web"),
    ("file-text", "Document"),
    ("database", "Data"),
    ("bug", "Bug"),
    ("star", "Star"),
];

/// The icons the person chose, by row key (kept for the session; the app proper also keeps each in the local UI
/// settings as `thread.icon.<key>`).
#[derive(Default)]
pub struct Icons(pub std::collections::HashMap<String, &'static str>);
impl gpui::Global for Icons {}

fn icon_key(key: &str) -> String {
    format!("thread.icon.{key}")
}

/// The icon the person gave row `key`, if any: this session's choice, else the kept one. Only a name in
/// [`ICON_CHOICES`] counts, so a kept value the app no longer offers falls back to the kind's own.
pub fn icon_of(key: &str, cx: &App) -> Option<&'static str> {
    if let Some(i) = cx.try_global::<Icons>().and_then(|g| g.0.get(key).copied()) {
        return Some(i).filter(|i| !i.is_empty());
    }
    let kept = settings::get(&icon_key(key))?;
    ICON_CHOICES.iter().map(|(n, _)| *n).find(|n| *n == kept)
}

/// Gives row `key` the icon `icon` (`None`: its kind's own again), now and after a restart.
pub fn set_icon(nova: &WeakEntity<Nova>, key: &SharedString, icon: Option<&'static str>, cx: &mut App) {
    // An empty name is "chosen: the default", so a kept value does not come back this session.
    cx.default_global::<Icons>().0.insert(key.to_string(), icon.unwrap_or(""));
    settings::set(&icon_key(key), icon.unwrap_or(""));
    edit(nova, cx, |m| {
        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == *key) {
            c.icon = icon;
        }
    });
}

/// Settles row `key` in the store, or restores it: a thread's mark (`thread_settle`), a peer chat's kept mark.
pub fn settle_store(api: &Api, key: &str, on: bool) -> Result<(), String> {
    if let Some(chat) = crate::chat::peer::chat_of(key) {
        let at = on.then(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
        return nova_data::peers::set_settled(api, chat, at);
    }
    let id = crate::real::thread_id(key).ok_or("This row cannot be settled.")?;
    api.thread_settle(id, on).map(|_| ())
}

/// Settles thread `key`, or restores it (T3 Code's settle): the store's mark on the person's data, the drawn row's on
/// the sample. A settled thread leaves the list, so its open page goes back to New thread, as an archived one's does.
pub fn settle(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, on: bool, cx: &mut App) {
    if let Some(api) = api.as_ref().filter(|_| crate::real::thread_id(&key).is_some() || crate::chat::peer::chat_of(&key).is_some()) {
        if !say(settle_store(api, &key, on), cx) {
            return;
        }
        reload(nova, api, cx);
    } else {
        let at = on.then(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
        edit(nova, cx, |m| {
            if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                c.settled_at = at;
            }
        });
    }
    let open = |r: &Route| matches!(r, Route::Channel(k) | Route::Thread(_, k) if *k == key);
    if on && nova.upgrade().is_some_and(|v| open(&v.read(cx).route)) {
        nova.update(cx, |v, cx| {
            v.route = Route::NewThread;
            cx.notify();
        })
        .ok();
    }
}

/// The menu the Threads head's archive box opens (owner: "it pops over your archived threads to pull it back").
pub const SETTLED_MENU: &str = nova_shell::sidebar::SETTLED_MENU;

/// The settled threads' keys, the one settled last first: what the archive box lists.
fn settled_keys(model: &SidebarModel) -> Vec<SharedString> {
    let mut rows: Vec<(Option<i64>, SharedString)> = model.sections.iter().flat_map(|s| &s.channels).filter(|c| c.settled()).map(|c| (c.settled_at, c.key.clone())).collect();
    nova_data::sequence_core::sort::by_key(&mut rows, |(at, _)| std::cmp::Reverse(*at));
    rows.into_iter().map(|(_, k)| k).collect()
}

/// The archive box's inner edge, round its rows.
const SETTLED_PAD: f32 = 6.0;
/// The soft fade on the archive list's bottom edge while more lies below.
const SETTLED_FADE: f32 = 24.0;

/// The archive box's popover (owner: "the little archive box, and it pops over your archived threads to pull it
/// back"): under the Threads head's box, hung from where the box is drawn (review: "Anchor it to its trigger... It must
/// not cover the rows above its trigger"; `at`, the press, only until the box is first drawn). Its rows say who ran
/// each thread, where, how it ended and when it settled (owner, Nov 30 01:05: "She should definitely provide more
/// information there"); a row's Restore pulls it back and leaves the popover for the rest, and a click on the row opens
/// the thread, left settled (the coordinator's call with the note). Past [`nova_shell::sidebar::SETTLED_ROWS`] rows
/// the list scrolls inside a popover that keeps that height.
pub fn open_settled(nova: WeakEntity<Nova>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(v) = nova.upgrade() else { return };
    if settled_keys(&v.read(cx).model).is_empty() {
        return;
    }
    let slot = nova_shell::sidebar::settled_slot();
    let anchor = slot.rect(cx).unwrap_or_else(|| context::anchor_at(at, cx));
    let w = nova_shell::sidebar::SETTLED_W;
    let shown = |n: usize| n.min(nova_shell::sidebar::SETTLED_ROWS) as f32 * nova_shell::sidebar::row::h();
    let sized = nova.clone();
    let panel = move |window: &mut Window, cx: &mut App| -> gpui::AnyElement {
        let Some(v) = nova.upgrade() else { return gpui::div().into_any_element() };
        let weak = nova.clone();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let rows = v.update(cx, |root, cx| {
            let model = &root.model;
            settled_keys(model)
                .into_iter()
                .filter_map(|key| {
                    let ch = model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == key)?;
                    let (nova, back, route) = (weak.clone(), weak.clone(), ch.route());
                    Some(nova_shell::sidebar::settled_row(
                        model,
                        ch,
                        w,
                        now,
                        move |_, w, cx| {
                            overlays::close(w, cx);
                            nova.update(cx, |v, cx| v.go_to(route.clone(), w, cx)).ok();
                            w.refresh();
                        },
                        move |w, cx| {
                            settle(&back, nova_data::api(cx), key.clone(), false, cx);
                            if back.upgrade().is_none_or(|v| settled_keys(&v.read(cx).model).is_empty()) {
                                overlays::close(w, cx);
                            }
                            w.refresh();
                        },
                        window,
                        cx,
                    ))
                })
                .collect::<Vec<_>>()
        });
        // Coordinator, Nov 30 ("The 12-row popover gives no sign there are 4 more"): while more lies below, a soft fade
        // on the list's bottom edge, gone at the end; hovered, the kit's thin bar (the text area's) at its right.
        use nova_kit::{units::u, ActiveTheme};
        let t = cx.theme().clone();
        let (view_h, content_h) = (shown(rows.len()), rows.len() as f32 * nova_shell::sidebar::row::h());
        let scroll = window.use_keyed_state("settled-scroll", cx, |_, _| gpui::ScrollHandle::new()).read(cx).clone();
        let hs = nova_kit::controls::hover_state("settled-list-hover", window, cx);
        let hm = nova_kit::controls::hover_mix(&hs, window, cx);
        let max = (content_h - view_h).max(0.0);
        let scrolled = (-f32::from(scroll.offset().y) / nova_kit::units::zoom()).clamp(0.0, max);
        let fade = (max > 0.0 && scrolled < max - 0.5).then(|| {
            let (solid, clear) = (t.raised, gpui::Hsla { a: 0.0, ..t.raised });
            gpui::div().debug_selector(|| "settled-fade".into()).absolute().left_0().right_0().bottom_0().h(u(SETTLED_FADE)).bg(gpui::linear_gradient(180., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(solid, 1.)))
        });
        let bar = (max > 0.0 && hm > 0.0).then(|| {
            let bar_h = view_h * view_h / content_h;
            let top = (view_h - bar_h) * scrolled / max;
            let shown = (hm > 0.5).then(|| gpui::div().debug_selector(|| "settled-bar:shown".into()));
            gpui::div().debug_selector(|| "settled-bar".into()).absolute().right(u(1.)).top(u(top)).w(u(3.)).h(u(bar_h)).rounded_full().bg(t.text3.opacity(0.5 * hm)).children(shown)
        });
        let list = gpui::div().id("settled-list").debug_selector(|| "settled-list".into()).size_full().overflow_y_scroll().track_scroll(&scroll).flex().flex_col().children(rows);
        let body = gpui::div().id("settled-list-hover").relative().h(u(view_h)).on_hover(nova_kit::controls::row_fade_listener(hs)).child(list).children(fade).children(bar);
        nova_kit::controls::popover(cx).p(u(SETTLED_PAD)).child(body).into_any_element()
    };
    let size = move |cx: &App| {
        let n = sized.upgrade().map_or(0, |v| settled_keys(&v.read(cx).model).len());
        (w + 2.0 * SETTLED_PAD, shown(n) + 2.0 * SETTLED_PAD)
    };
    overlays::open(overlays::Overlay::popover(SETTLED_MENU, anchor, context::PLACEMENT, panel).follow(slot).sized(size), window, cx);
}

/// A thread row's hover check: settles it in one click, or after a question when the person turned on "Confirm thread
/// archiving" (a settled thread is the archived one).
pub fn settle_row(nova: WeakEntity<Nova>, key: SharedString, window: &mut Window, cx: &mut App) {
    let api = nova_data::api(cx);
    if !asks(CONFIRM_ARCHIVE, cx) {
        settle(&nova, api, key, true, cx);
        return window.refresh();
    }
    let name = nova.upgrade().and_then(|v| v.read(cx).model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == key).map(|c| c.name.clone())).unwrap_or_default();
    context::confirm(ARCHIVE_ASK, format!("Settle {name}?"), None, "Settle", false, move |w, cx| {
        settle(&nova, api.clone(), key.clone(), true, cx);
        w.refresh();
    }, window, cx);
}

/// Gives thread `key` palette colour `name`, or none (still-open S1).
pub fn set_color(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: Option<&'static str>, cx: &mut App) {
    if let (Some(api), Some(id)) = (&api, crate::real::thread_id(&key)) {
        if !say(api.thread_set_color(id, name.map(str::to_string)), cx) {
            return;
        }
        return reload(nova, api, cx);
    }
    edit(nova, cx, |m| {
        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
            c.color = name.and_then(nova_data::sequence_core::project_look::color_hex);
        }
    });
}

/// The Colour menu: None first, then the project palette, each drawn as its swatch.
fn open_colors(nova: WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut entries = vec![{
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        MenuEntry::Item(item("color-none", "undo", "No colour").on_select(move |_, cx| set_color(&nova, api.clone(), key.clone(), None, cx)))
    }];
    for (name, hex) in nova_data::sequence_core::project_look::PROJECT_COLORS {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        let word: String = name[..1].to_uppercase() + &name[1..];
        entries.push(MenuEntry::Item(MenuItem::new(format!("color-{name}"), Lead::Avatar(SharedString::default(), hex), word).on_select(move |_, cx| set_color(&nova, api.clone(), key.clone(), Some(name), cx))));
    }
    context::open_at(COLOR_MENU, at, WIDTH, entries, window, cx);
}

/// The Change icon menu: the kind's own first, then the choices, each drawn with its icon.
fn open_icons(nova: WeakEntity<Nova>, key: SharedString, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    open_icons_with(nova, None, key, at, false, window, cx)
}

/// [`open_icons`], with Colour last when the row takes a colour (still-open S1: a thread's colour lives beside its icon,
/// so the thread menu stays one row longer, not two).
fn open_icons_with(nova: WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, at: Point<Pixels>, colour: bool, window: &mut Window, cx: &mut App) {
    let mut entries = vec![{
        let (nova, key) = (nova.clone(), key.clone());
        MenuEntry::Item(item("icon-default", "undo", "Default").on_select(move |_, cx| set_icon(&nova, &key, None, cx)))
    }];
    for (name, word) in ICON_CHOICES {
        let (nova, key) = (nova.clone(), key.clone());
        entries.push(MenuEntry::Item(MenuItem::new(format!("icon-{name}"), Lead::Icon(name), word).on_select(move |_, cx| set_icon(&nova, &key, Some(name), cx))));
    }
    if colour {
        entries.push(MenuEntry::Divider);
        entries.push(MenuEntry::Item(item("color", "flag", "Colour").on_select(move |w, cx| open_colors(nova.clone(), api.clone(), key.clone(), at, w, cx))));
    }
    context::open_at(ICON_MENU, at, WIDTH, entries, window, cx);
}
pub const SECTION_MENU: &str = "sidebar-section-menu";
pub const DM_MENU: &str = "sidebar-dm-menu";
pub const PIN_MENU: &str = "sidebar-pin-menu";
const WIDTH: f32 = 220.0;

/// The person's sidebar layout (core `sidebar`): on the person's data it is the store's, per workspace; the sample keeps
/// it in local UI settings (`sidebar.layout`, empty in tests and renders).
pub type Layout = nova_data::sequence_core::sidebar::SidebarLayout;
use nova_data::sequence_core::sidebar::DIRECT;

/// The layout the sample holds (loaded once from local UI settings).
#[derive(Clone, Default)]
pub struct Held(pub Layout);

impl Global for Held {}

thread_local! {
    /// The layout a scene draws the sample with (102z).
    static STAGED: std::cell::RefCell<Option<Layout>> = const { std::cell::RefCell::new(None) };
    /// The sample threads a settle scene draws settled, each with how many minutes ago, and the sections it draws folded.
    static STAGED_SETTLE: std::cell::RefCell<(Vec<(&'static str, i64)>, Vec<&'static str>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    /// How many of the archive sample's threads (`fixtures::sample_settled`) a settle scene adds, settled.
    static STAGED_ARCHIVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The settle scenes: the sample's threads `settled` drawn settled (key, minutes ago), and the heads `folded` folded,
/// each by its fold key's end (a section's title, `head.pilots`, `head.people`).
pub fn stage_settle(settled: &[(&'static str, i64)], folded: &[&'static str]) {
    STAGED_SETTLE.with(|s| *s.borrow_mut() = (settled.to_vec(), folded.to_vec()));
}

/// The archive scenes (owner, Nov 30 01:05): the first `n` of the archive sample's finished threads join the sample's
/// Threads, settled, with who ran each, where and how it ended.
pub fn stage_archive(n: usize) {
    STAGED_ARCHIVE.with(|s| s.set(n));
}

/// Folds the heads a settle scene staged (the sample's first frame).
pub fn fold_staged(model: &SidebarModel, collapsed: &mut [bool]) {
    let folded = STAGED_SETTLE.with(|s| std::mem::take(&mut s.borrow_mut().1));
    for (key, c) in nova_shell::sidebar::fold_keys(model).iter().zip(collapsed.iter_mut()) {
        if folded.iter().any(|f| key.ends_with(&format!(".{f}"))) {
            *c = true;
        }
    }
}

/// Scene 102z: the sample as a person arranged it: a thread and a Pilot pinned, Direct above Mobile app (dragged there
/// by the person), Shipper first.
pub fn stage_arranged() {
    PEOPLE_PLACED_NOW.with(|c| c.set(Some(true)));
    let layout = Layout {
        sections: vec!["Website launch".into(), DIRECT.into(), "Mobile app".into()],
        rows: vec![(DIRECT.into(), vec!["Shipper".into()])],
        pinned: vec!["channel:launch-film".into(), "dm:Scout".into(), "factory".into()],
        hidden: vec![],
    };
    STAGED.with(|s| *s.borrow_mut() = Some(layout));
}

/// The member the layout belongs to on this computer.
const ME: &str = "me";

/// The store's id of the workspace the sidebar shows (`None`: Main, a store with no workspace).
fn scope(api: &Api, workspace: &str) -> Option<String> {
    let all = api.workspaces_list(None).unwrap_or_default();
    all.iter().find(|w| w.name == workspace).or(all.first()).map(|w| w.id.clone())
}

fn load(workspace: &str, cx: &mut App) -> Layout {
    if let Some(api) = nova_data::api(cx) {
        return api.sidebar_layout_get(scope(&api, workspace), ME.into()).unwrap_or_default();
    }
    if !cx.has_global::<Held>() {
        let staged = STAGED.with(|s| s.borrow_mut().take());
        let saved = staged.or_else(|| settings::get("sidebar.layout").and_then(|j| crate::json_from_str(&j).ok())).unwrap_or_default();
        cx.set_global(Held(saved));
    }
    cx.global::<Held>().0.clone()
}

fn keep(workspace: &str, layout: Layout, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            say(api.sidebar_layout_set(scope(&api, workspace), ME.into(), layout).map_err(|e| e.message), cx);
        }
        None => {
            settings::set("sidebar.layout", &serde_json::to_string(&serde_json::to_value(&layout).unwrap_or_default()).unwrap_or_default());
            cx.set_global(Held(layout));
        }
    }
}

/// Lays `layout` over a freshly built `model`: hidden sections out; known sections, Direct and rows in the saved order,
/// unknown ones first in the order they came; the pinned rows (the store's pinned threads after them).
pub fn lay(layout: &Layout, model: &mut SidebarModel) {
    model.sections.retain(|s| !layout.hidden.iter().any(|h| *h == s.title.as_ref()));
    let rank = |list: &[String], k: &str| list.iter().position(|s| s == k).map(|i| i as i64).unwrap_or(-1);
    if !layout.sections.is_empty() {
        nova_data::sequence_core::sort::by_key(&mut model.sections, |s| rank(&layout.sections, &s.title));
        // Every pin or drop captured the whole layout, so a saved People above the end was the old default (above
        // Threads, Nov 28 to 29) far more often than a choice: it counts only when the person dragged People there
        // themselves (owner, Nov 29: "people should be at the bottom").
        if let Some(d) = layout.sections.iter().position(|s| s == DIRECT).filter(|d| d + 1 < layout.sections.len() && people_placed()) {
            model.direct_at = Some(model.sections.iter().filter(|s| rank(&layout.sections, &s.title) < d as i64).count());
        }
    }
    // Threads go by latest activity, under the pins (Reason's sessions; Max, 17:39 walk, P6): an order saved before is
    // not laid over them, so a thread with new work comes up.
    for (title, keys) in layout.rows.iter().filter(|(t, _)| t != nova_shell::sidebar::THREADS) {
        if title == DIRECT {
            nova_data::sequence_core::sort::by_key(&mut model.direct, |d| rank(keys, &d.key));
        } else if let Some(s) = model.sections.iter_mut().find(|s| s.title.as_ref() == title) {
            nova_data::sequence_core::sort::by_key(&mut s.channels, |c| rank(keys, &c.key));
        }
    }
    let stored = std::mem::take(&mut model.pinned);
    model.pinned = layout.pinned.iter().filter_map(|k| crate::nova::decode_route(k)).collect();
    for r in stored {
        if !model.pinned.contains(&r) {
            model.pinned.push(r);
        }
    }
}

/// The local UI setting that says the person dragged People off the end of the sidebar (was `sidebar.people.last`,
/// while People sat above Threads by default).
pub const PEOPLE_PLACED: &str = "sidebar.people.placed";

thread_local! {
    /// This session's [`PEOPLE_PLACED`] (the settings file is not written in tests and renders).
    static PEOPLE_PLACED_NOW: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether the person put People above the end themselves.
pub fn people_placed() -> bool {
    PEOPLE_PLACED_NOW.with(|c| c.get()).unwrap_or_else(|| settings::get(PEOPLE_PLACED).is_some_and(|v| v == "1"))
}

fn set_people_placed(on: bool) {
    PEOPLE_PLACED_NOW.with(|c| c.set(Some(on)));
    settings::set(PEOPLE_PLACED, if on { "1" } else { "" });
}

/// The layout `model` shows now (after a drop or a pin, the model is the truth); `hidden` carries over.
pub fn capture(model: &SidebarModel, hidden: Vec<String>) -> Layout {
    let sections = model.blocks().into_iter().map(|b| b.map_or(DIRECT.to_string(), |i| model.sections[i].title.to_string())).collect();
    let mut rows: Vec<(String, Vec<String>)> = model.sections.iter().filter(|s| s.title.as_ref() != nova_shell::sidebar::THREADS).map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect();
    rows.push((DIRECT.into(), model.direct.iter().map(|d| d.key.to_string()).collect()));
    let pinned = model.pinned.iter().filter_map(crate::nova::encode_route).collect();
    Layout { sections, rows, pinned, hidden }
}

/// Lays the person's layout over a freshly built sidebar (the root view calls it after each rebuild).
pub fn apply(model: &mut SidebarModel, cx: &mut App) {
    super::workspace::apply(model, cx);
    let layout = load(&model.workspace.clone(), cx);
    lay(&layout, model);
    let settled = STAGED_SETTLE.with(|s| std::mem::take(&mut s.borrow_mut().0));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    for c in model.sections.iter_mut().flat_map(|s| s.channels.iter_mut()) {
        c.icon = icon_of(&c.key, cx);
        c.muted = c.kind == nova_shell::Kind::Channel && muted_of(&c.key);
        if let Some((_, ago)) = settled.iter().find(|(k, _)| c.key.as_ref() == *k) {
            c.settled_at = Some(now - ago * 60_000);
        }
    }
    let archive = STAGED_ARCHIVE.with(|s| s.replace(0));
    if let Some(threads) = model.sections.iter_mut().find(|s| s.title.as_ref() == nova_shell::sidebar::THREADS) {
        for (mut ch, info, ago) in crate::fixtures::sample_settled().into_iter().take(archive) {
            ch.settled_at = Some(now - ago * 60_000);
            threads.channels.push(ch);
            model.settled.push(info);
        }
    }
}

/// Keeps the layout the drawn sidebar shows now.
fn remember(nova: &WeakEntity<Nova>, cx: &mut App) {
    let Some(v) = nova.upgrade() else { return };
    let ws = v.read(cx).model.workspace.clone();
    let hidden = load(&ws, cx).hidden;
    let layout = capture(&v.read(cx).model, hidden);
    keep(&ws, layout, cx);
}

/// Pins `route` (last in the block, or before the pinned row now at `at`) or unpins it, and keeps the layout. A thread's
/// pin is the store's too (Home and the thread's own menu read it).
pub fn set_pinned(nova: &WeakEntity<Nova>, route: Route, on: bool, at: Option<usize>, cx: &mut App) {
    if let (Some(api), Route::Channel(k)) = (nova_data::api(cx), &route) {
        if let Some(id) = crate::real::thread_id(k) {
            if !say(api.thread_set_pinned(id, on), cx) {
                return;
            }
        }
    }
    edit(nova, cx, |m| {
        m.pinned.retain(|r| *r != route);
        if on {
            m.pinned.insert(at.unwrap_or(usize::MAX).min(m.pinned.len()), route.clone());
        }
    });
    remember(nova, cx);
}

/// The Pin or Unpin item for `route`.
fn pin_item(nova: &WeakEntity<Nova>, route: Route, pinned: bool) -> MenuEntry {
    let nova = nova.clone();
    let text = if pinned { "Unpin" } else { "Pin" };
    MenuEntry::Item(item("pin", "pin", text).on_select(move |w, cx| {
        set_pinned(&nova, route.clone(), !pinned, None, cx);
        w.refresh();
    }))
}

/// Right-click on a row outside the sidebar (Home's Pilots): one item, Pin or Unpin in the sidebar's Pinned block.
pub fn open_pin(route: Route, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(Some(root)) = window.root::<Nova>() else { return };
    let pinned = root.read(cx).model.is_pinned(&route);
    context::open_at(PIN_MENU, at, WIDTH, vec![pin_item(&root.downgrade(), route, pinned)], window, cx);
}

/// Hides section `title`, or shows every hidden one again (`None`).
fn set_hidden(nova: &WeakEntity<Nova>, title: Option<SharedString>, cx: &mut App) {
    change_hidden(nova, |hidden| match &title {
        Some(t) => hidden.push(t.to_string()),
        None => hidden.clear(),
    }, cx)
}

/// Shows the one hidden section `title` again.
fn show_section(nova: &WeakEntity<Nova>, title: SharedString, cx: &mut App) {
    change_hidden(nova, |hidden| hidden.retain(|h| *h != title.as_ref()), cx)
}

fn change_hidden(nova: &WeakEntity<Nova>, f: impl FnOnce(&mut Vec<String>), cx: &mut App) {
    let Some(v) = nova.upgrade() else { return };
    let ws = v.read(cx).model.workspace.clone();
    let hidden = load(&ws, cx).hidden;
    let mut layout = capture(&v.read(cx).model, hidden);
    f(&mut layout.hidden);
    keep(&ws, layout, cx);
    match nova_data::api(cx) {
        Some(api) => reload(nova, &api, cx),
        None => {
            let mut m = crate::fixtures::sidebar();
            apply(&mut m, cx);
            nova.update(cx, |v, cx| {
                let n = m.sections.len();
                v.model = m;
                v.collapsed.resize(n, false);
                cx.notify();
            })
            .ok();
        }
    }
}

/// Changes the drawn sidebar model (and keeps the order it then shows).
fn edit(nova: &WeakEntity<Nova>, cx: &mut App, f: impl FnOnce(&mut SidebarModel)) {
    nova.update(cx, |v, cx| {
        f(&mut v.model);
        cx.notify();
    })
    .ok();
}

/// Reads the person's sidebar again after a write (the store's change events do not cover every
/// thread write), with the order laid over it.
fn reload(nova: &WeakEntity<Nova>, api: &Arc<Api>, cx: &mut App) {
    let mut m = crate::real::sidebar(api);
    apply(&mut m, cx);
    nova.update(cx, |v, cx| {
        let n = m.sections.len();
        v.model = m;
        v.collapsed.resize(n, false);
        cx.notify();
    })
    .ok();
}

fn say(r: Result<impl Sized, String>, cx: &mut App) -> bool {
    match r {
        Ok(_) => true,
        Err(e) => {
            overlays::toast(Toast::error(e), cx);
            false
        }
    }
}

fn item(id: &str, icon: &'static str, text: impl Into<SharedString>) -> MenuItem {
    MenuItem::new(id.to_string(), Lead::Icon(icon), text)
}

/// The project a new thread made from section `title`'s menu works in: the Threads list makes a thread in no
/// project; no other section makes threads (`None`).
fn project_of(title: &str, _api: &Api) -> Option<Option<String>> {
    (title == nova_shell::sidebar::THREADS).then_some(None)
}

/// Opens the context menu for `target` at the pointer `at`.
pub fn open(nova: WeakEntity<Nova>, target: SidebarTarget, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    open_with(nova, target, at, Vec::new(), window, cx);
}

/// [`open`] with `extra` rows after the target's own, under a divider (a thread's header adds its own rows).
pub fn open_with(nova: WeakEntity<Nova>, target: SidebarTarget, at: Point<Pixels>, extra: Vec<MenuEntry>, window: &mut Window, cx: &mut App) {
    let Some(model_read) = nova.upgrade() else { return };
    let api = nova_data::api(cx);
    let mut entries = match &target {
        SidebarTarget::Thread { section, key } => {
            let (title, unread, project, pinned, channel, settled) = {
                let m = &model_read.read(cx).model;
                let sec = m.sections.get(*section);
                let ch = sec.and_then(|s| s.channels.iter().find(|c| c.key == *key));
                let Some(ch) = ch else { return };
                let pinned = m.is_pinned(&Route::Channel(key.clone()));
                (ch.name.clone(), ch.unread.is_some_and(|n| n > 0), ch.project.clone(), pinned, ch.kind == nova_shell::Kind::Channel, ch.settled())
            };
            if channel {
                let spot = {
                    let m = &model_read.read(cx).model;
                    let shown: Vec<&nova_shell::Channel> = m.sections.get(*section).map(|s| s.channels.iter().filter(|c| !m.is_pinned(&Route::Channel(c.key.clone()))).collect()).unwrap_or_default();
                    Spot { si: *section, place: shown.iter().position(|c| c.key == *key), count: shown.len(), muted: shown.iter().any(|c| c.key == *key && c.muted) }
                };
                channel_entries(&nova, api, spot, key.clone(), title, unread, pinned, project, at)
            } else {
                thread_entries(&nova, api, key.clone(), title, unread, pinned, settled, project, at)
            }
        }
        SidebarTarget::Section(i) => section_entries(&nova, api, *i, cx),
        SidebarTarget::Dm(key) => dm_entries(&nova, api, key.clone(), cx),
        SidebarTarget::Direct => show_hidden(&nova, cx).into_iter().skip(1).collect(),
        SidebarTarget::Page(r) => vec![pin_item(&nova, r.clone(), model_read.read(cx).model.is_pinned(r))],
        SidebarTarget::End | SidebarTarget::Pinned(_) | SidebarTarget::PinnedHeader => return,
    };
    if !extra.is_empty() {
        if !entries.is_empty() {
            entries.push(MenuEntry::Divider);
        }
        entries.extend(extra);
    }
    if entries.is_empty() {
        return;
    }
    let id = match target {
        SidebarTarget::Thread { .. } => THREAD_MENU,
        SidebarTarget::Section(_) | SidebarTarget::Direct => SECTION_MENU,
        SidebarTarget::Page(_) => PIN_MENU,
        _ => DM_MENU,
    };
    context::open_at(id, at, WIDTH, entries, window, cx);
}

/// The settings key that keeps channel `key` muted.
fn muted_key(key: &str) -> String {
    format!("channel.muted.{key}")
}

/// Whether the person muted channel `key` (kept in the local UI settings, as a row's icon is).
pub fn muted_of(key: &str) -> bool {
    settings::get(&muted_key(key)).is_some_and(|v| v == "1")
}

/// Mutes or unmutes channel `key`, now and after a restart.
pub fn set_muted(nova: &WeakEntity<Nova>, key: &SharedString, on: bool, cx: &mut App) {
    settings::set(&muted_key(key), if on { "1" } else { "" });
    edit(nova, cx, |m| {
        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == *key) {
            c.muted = on;
        }
    });
}

/// Moves row `key` one place up (`-1`) or down (`1`) in section `si`, and keeps the order.
pub fn step_row(nova: &WeakEntity<Nova>, si: usize, key: &SharedString, by: isize, cx: &mut App) {
    edit(nova, cx, |m| {
        // A pinned row draws in the Pinned block, so the step is to the next row the section shows.
        let pins = m.pinned.clone();
        let Some(s) = m.sections.get_mut(si) else { return };
        let shown: Vec<usize> = (0..s.channels.len()).filter(|&i| !pins.contains(&Route::Channel(s.channels[i].key.clone()))).collect();
        let Some(at) = shown.iter().position(|&i| s.channels[i].key == *key) else { return };
        if let Some(&to) = shown.get((at as isize + by) as usize).filter(|_| at as isize + by >= 0) {
            s.channels.swap(shown[at], to);
        }
    });
    remember(nova, cx);
}

/// Where a channel's row sits in its section (among the rows the section draws) and whether it is muted.
pub struct Spot {
    pub si: usize,
    pub place: Option<usize>,
    pub count: usize,
    pub muted: bool,
}

/// A channel's menu (Slack's, owner Nov 28 walk r3: "must be easy to manage"): rename, mute, read, pin, move up or
/// down, its project and icon, copy its id, and archive (with Undo) or delete.
#[allow(clippy::too_many_arguments)]
fn channel_entries(
    nova: &WeakEntity<Nova>,
    api: Option<Arc<Api>>,
    spot: Spot,
    key: SharedString,
    title: SharedString,
    unread: bool,
    pinned: bool,
    project: Option<SharedString>,
    at: Point<Pixels>,
) -> Vec<MenuEntry> {
    let Spot { si, place, count, muted } = spot;
    let mut out = Vec::new();
    {
        let (nova, api, key, current) = (nova.clone(), api.clone(), key.clone(), title.clone());
        out.push(MenuEntry::Item(item("rename", "pencil", "Rename channel").on_select(move |w, cx| {
            let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
            context::prompt("sidebar-rename", "Rename channel", "Name", current.clone(), "Rename", move |name, _, cx| {
                let name = &nova_kit::typeface::channel_input(name)[..];
                match (&api, crate::real::thread_id(&key)) {
                    (Some(api), Some(id)) => {
                        api.thread_rename(id, name.to_string())?;
                        reload(&nova, api, cx);
                    }
                    (Some(_), None) => return Err("This channel cannot be renamed.".into()),
                    (None, _) => edit(&nova, cx, |m| {
                        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                            c.name = name.to_string().into();
                        }
                    }),
                }
                Ok(())
            }, w, cx);
        })));
    }
    {
        let (nova, key) = (nova.clone(), key.clone());
        let text = if muted { "Unmute channel" } else { "Mute channel" };
        out.push(MenuEntry::Item(item("mute", "bell", text).on_select(move |w, cx| {
            set_muted(&nova, &key, !muted, cx);
            w.refresh();
        })));
    }
    if unread {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        out.push(MenuEntry::Item(item("read", "eye", "Mark as read").on_select(move |_, cx| {
            if let (Some(api), Some(id)) = (&api, crate::real::thread_id(&key)) {
                if !say(api.thread_mark_seen(id, None).map_err(|e| e.message), cx) {
                    return;
                }
                return reload(&nova, api, cx);
            }
            edit(&nova, cx, |m| {
                if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                    c.unread = None;
                }
            });
        })));
    }
    out.push(pin_item(nova, Route::Channel(key.clone()), pinned));
    if let Some(i) = place.filter(|_| count > 1) {
        out.push(MenuEntry::Divider);
        for (id, glyph, text, by, on) in [("up", "chevron-up", "Move up", -1, i > 0), ("down", "chevron-down", "Move down", 1, i + 1 < count)] {
            if on {
                let (nova, key) = (nova.clone(), key.clone());
                out.push(MenuEntry::Item(item(id, glyph, text).on_select(move |w, cx| {
                    step_row(&nova, si, &key, by, cx);
                    w.refresh();
                })));
            }
        }
    }
    out.push(MenuEntry::Divider);
    {
        let (nova2, api2, key2) = (nova.clone(), api.clone(), key.clone());
        out.push(MenuEntry::Item(item("move", "folder", "Move to project").on_select(move |w, cx| open_move(nova2.clone(), api2.clone(), key2.clone(), project.clone(), at, w, cx))));
        let (nova2, key2) = (nova.clone(), key.clone());
        out.push(MenuEntry::Item(item("icon", "image", "Change icon").on_select(move |w, cx| open_icons(nova2.clone(), key2.clone(), at, w, cx))));
        let link = channel_link(&key);
        out.push(MenuEntry::Item(item("copy-link", "link", "Copy link").on_select(move |_, cx| copy(&link, "Copied the link", cx))));
    }
    out.push(MenuEntry::Divider);
    {
        let (nova, api, key, name) = (nova.clone(), api.clone(), key.clone(), title.clone());
        out.push(MenuEntry::Item(item("archive", "archive", "Archive channel").on_select(move |w, cx| {
            if !asks(CONFIRM_ARCHIVE, cx) {
                return archive(&nova, api.clone(), key.clone(), name.clone(), w, cx);
            }
            let (nova, api, key, name) = (nova.clone(), api.clone(), key.clone(), name.clone());
            context::confirm(ARCHIVE_ASK, format!("Archive #{name}?"), None, "Archive", false, move |w, cx| {
                archive(&nova, api.clone(), key.clone(), name.clone(), w, cx);
            }, w, cx);
        })));
    }
    {
        let (nova, api, key, name) = (nova.clone(), api.clone(), key.clone(), title.clone());
        out.push(MenuEntry::Item(item("delete", "trash", "Delete channel").on_select(move |w, cx| {
            if !asks(CONFIRM_DELETE, cx) {
                return delete(&nova, api.clone(), key.clone(), cx);
            }
            let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
            context::confirm(DELETE_ASK, format!("Delete #{name}?"), Some("Its messages go too.".into()), "Delete", true, move |_, cx| {
                delete(&nova, api.clone(), key.clone(), cx);
            }, w, cx);
        })));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn thread_entries(
    nova: &WeakEntity<Nova>,
    api: Option<Arc<Api>>,
    key: SharedString,
    title: SharedString,
    unread: bool,
    pinned: bool,
    settled: bool,
    project: Option<SharedString>,
    at: Point<Pixels>,
) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    let id = crate::real::thread_id(&key);
    let stored = match (&api, id) {
        (Some(api), Some(id)) => api.list_threads().unwrap_or_default().into_iter().find(|t| t.id == id),
        _ => None,
    };
    let group_chat = match &api {
        Some(api) => {
            let threads = api.list_threads().unwrap_or_default();
            crate::real::groups(api, &threads)
                .into_iter()
                .find(|g| g.thread.as_ref().map(|t| crate::real::thread_key(t.id)) == Some(key.to_string()) || crate::real::group_key(&g.chat.id) == key.as_ref())
                .map(|g| g.chat.id)
        }
        None => None,
    };
    // A row the store does not hold (a friend's chat on the peer node): what lives in the layout only.
    if api.is_some() && stored.is_none() && group_chat.is_none() {
        out.push(pin_item(nova, Route::Channel(key.clone()), pinned));
        let (nova2, key2) = (nova.clone(), key.clone());
        out.push(MenuEntry::Item(item("icon", "image", "Change icon").on_select(move |w, cx| open_icons(nova2.clone(), key2.clone(), at, w, cx))));
        // A peer chat settles and deletes as a thread does (walk Dec 1, Max: "Can't settle these threads, I can pin it,
        // but that's about it").
        if crate::chat::peer::chat_of(&key).is_some() {
            out.push(MenuEntry::Divider);
            out.extend(settle_delete(nova, api, key, title, settled));
        }
        return out;
    }
    // A thread the person can act on as T3 Code lets them: a stored one, or any on the sample.
    let own = api.is_none() || stored.is_some();

    // Rename.
    {
        let (nova, api, key, chat, current) = (nova.clone(), api.clone(), key.clone(), group_chat.clone(), title.clone());
        out.push(MenuEntry::Item(item("rename", "pencil", "Rename").on_select(move |w, cx| {
            let (nova, api, key, chat) = (nova.clone(), api.clone(), key.clone(), chat.clone());
            context::prompt("sidebar-rename", "Rename", "Name", current.clone(), "Rename", move |name, _, cx| {
                match &api {
                    Some(api) => {
                        match (crate::real::thread_id(&key), &chat) {
                            (Some(id), _) => api.thread_rename(id, name.to_string())?,
                            (None, Some(chat)) => api.chat_rename(chat.clone(), name.to_string())?,
                            _ => return Err("This row cannot be renamed.".into()),
                        };
                        reload(&nova, api, cx);
                    }
                    None => edit(&nova, cx, |m| {
                        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                            c.name = name.to_string().into();
                        }
                    }),
                }
                Ok(())
            }, w, cx);
        })));
    }

    // Pin or Unpin: the row goes to the Pinned block with the pin glyph, and back to its place.
    out.push(pin_item(nova, Route::Channel(key.clone()), pinned));

    if unread {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        out.push(MenuEntry::Item(item("read", "eye", "Mark as read").on_select(move |_, cx| {
            if let (Some(api), Some(id)) = (&api, crate::real::thread_id(&key)) {
                if !say(api.thread_mark_seen(id, None).map_err(|e| e.message), cx) {
                    return;
                }
                return reload(&nova, api, cx);
            }
            edit(&nova, cx, |m| {
                if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                    c.unread = None;
                }
            });
        })));
    } else if own {
        // Mark as unread (T3 Code): its newest reply reads as new again.
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        out.push(MenuEntry::Item(item("unread", "mail", "Mark as unread").on_select(move |_, cx| {
            if let (Some(api), Some(id)) = (&api, crate::real::thread_id(&key)) {
                match api.thread_mark_unread(id) {
                    Ok(u) if u.unread == 0 => overlays::toast(Toast::info("Nothing here is new to mark"), cx),
                    Ok(_) => {}
                    Err(e) => return overlays::toast(Toast::error(e.message), cx),
                }
                return reload(&nova, api, cx);
            }
            edit(&nova, cx, |m| {
                if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
                    c.unread = Some(1);
                }
            });
        })));
    }

    // Fork: the thread's conversation branched into a thread of its own, which opens.
    if own && group_chat.is_none() {
        let (nova, api, key, name) = (nova.clone(), api.clone(), key.clone(), title.clone());
        out.push(MenuEntry::Item(item("fork", "git-fork", "Fork").on_select(move |_, cx| fork(&nova, api.clone(), key.clone(), name.clone(), cx))));
    }

    // Move to project: a second menu at the same spot, listing the other projects. The row stays in its list
    // (BRAND 10: channels and threads are flat); what changes is the project it works in.
    if group_chat.is_none() {
        let (nova2, api2, key2, sec2) = (nova.clone(), api.clone(), key.clone(), project.clone());
        out.push(MenuEntry::Item(item("move", "folder", "Move to project").on_select(move |w, cx| {
            open_move(nova2.clone(), api2.clone(), key2.clone(), sec2.clone(), at, w, cx);
        })));
    }

    // Change icon: a second menu at the same spot (Max, Nov 19); a thread's colour is its last row (still-open S1).
    {
        let colour = own && group_chat.is_none();
        let (nova2, api2, key2) = (nova.clone(), api.clone(), key.clone());
        let text = if colour { "Icon and colour" } else { "Change icon" };
        out.push(MenuEntry::Item(item("icon", "image", text).on_select(move |w, cx| open_icons_with(nova2.clone(), api2.clone(), key2.clone(), at, colour, w, cx))));
    }

    // Copy (T3 Code's Copy Thread ID and Copy Path): the store's id, and the folder the thread works in (its own
    // worktree while it has one).
    if own && group_chat.is_none() {
        out.push(MenuEntry::Divider);
        let id_text = id.map_or_else(|| key.to_string(), |i| i.to_string());
        out.push(MenuEntry::Item(item("copy-id", "copy", "Copy thread ID").on_select(move |_, cx| copy(&id_text, "Copied the thread ID", cx))));
        let path = stored.as_ref().and_then(|t| t.worktree.as_ref().map(|w| w.path.clone()).or_else(|| t.project.clone())).filter(|p| !p.is_empty());
        if let Some(path) = path {
            out.push(MenuEntry::Item(item("copy-path", "folder", "Copy folder path").on_select(move |_, cx| copy(&path, "Copied the folder path", cx))));
        }
    }

    // Settle, T3 Code's archive (owner: "right click, settle the thread... could also delete"): the thread leaves the
    // list for the Threads head's settled list; a settled one restores. A group chat is a Direct row and stays.
    if own {
        out.push(MenuEntry::Divider);
    }
    if own && group_chat.is_none() {
        out.extend(settle_delete(nova, api, key, title, settled));
    } else if own {
        out.extend(settle_delete(nova, api, key, title, settled).into_iter().skip(1));
    }
    out
}

/// Settle (or Restore) and Delete, after a question: the thread and its messages leave the store; a peer chat ends for
/// everyone when hosted here, else this person leaves it.
fn settle_delete(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, title: SharedString, settled: bool) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        let (glyph, text) = if settled { ("archive", "Restore") } else { ("check", "Settle") };
        out.push(MenuEntry::Item(item("settle", glyph, text).on_select(move |w, cx| {
            if settled {
                settle(&nova, api.clone(), key.clone(), false, cx);
                return w.refresh();
            }
            settle_row(nova.clone(), key.clone(), w, cx);
        })));
    }
    let (nova, name) = (nova.clone(), title);
    out.push(MenuEntry::Item(item("delete", "trash", "Delete").on_select(move |w, cx| {
        if !asks(CONFIRM_DELETE, cx) {
            return delete(&nova, api.clone(), key.clone(), cx);
        }
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        context::confirm(DELETE_ASK, format!("Delete #{name}?"), Some("Its messages go too.".into()), "Delete", true, move |_, cx| {
            delete(&nova, api.clone(), key.clone(), cx);
        }, w, cx);
    })));
    out
}

/// Confirmations (T3 Code's General settings, MIT, T3 Tools Inc.): the switches that make Delete and Archive ask
/// first. Delete asks by default; Archive does not (it has Undo).
pub const CONFIRM_DELETE: &str = "confirm_thread_delete";
pub const CONFIRM_ARCHIVE: &str = "confirm_thread_archive";
/// The two questions' sheet ids.
pub const DELETE_ASK: &str = "sidebar-delete-thread";
pub const ARCHIVE_ASK: &str = "sidebar-archive-thread";

/// Whether the switch `key` is on (Settings, General).
pub fn asks(key: &str, cx: &mut App) -> bool {
    use crate::pages::settings::{data::MAIN, state};
    state::ui(cx).store.get(MAIN, key).on()
}

/// A channel's link ("Copy channel ID" was a machine's word): the app's own address of its stored
/// thread, which opens it from a message or a doc. A sample channel has no stored thread, and copies its key.
pub fn channel_link(key: &str) -> String {
    crate::real::thread_id(key).map_or_else(|| key.to_string(), |i| format!("{}thread/{i}", nova_data::sequence_core::applink::SCHEME))
}

/// Puts `text` on the clipboard and says so.
fn copy(text: &str, done: &str, cx: &mut App) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
    overlays::toast(Toast::done(done.to_string()), cx);
}

/// Fork, from the row's menu and the thread's own (`ThreadView::fork`): `thread_fork` branches the stored thread's
/// session and the branch opens as its own thread. On the sample the drawn list gets "<name> (fork)" under the row.
pub fn fork(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: SharedString, cx: &mut App) {
    if let (Some(api), Some(id)) = (api, crate::real::thread_id(&key)) {
        return crate::chat::turn::fork_stored(api, id, cx);
    }
    let (fork_key, fork_name) = (format!("{key}-fork"), format!("{name} (fork)"));
    nova.update(cx, move |n, cx| {
        for s in n.model.sections.iter_mut() {
            if let Some(i) = s.channels.iter().position(|c| c.key == key) {
                s.channels.insert(i + 1, nova_shell::Channel { key: fork_key.clone().into(), name: fork_name.clone().into(), ..Default::default() });
                break;
            }
        }
        n.route = Route::Channel(fork_key.into());
        cx.notify();
    })
    .ok();
}

/// Removes thread `key` for good: from the store on the person's data, and from the drawn list; its page closes.
fn delete(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, cx: &mut App) {
    let peer = crate::chat::peer::chat_of(&key).map(str::to_string);
    match (&api, crate::real::thread_id(&key)) {
        (Some(api), Some(id)) => {
            if !say(api.thread_delete(id), cx) {
                return;
            }
            reload(nova, api, cx);
        }
        // A peer chat (walk Dec 1, Max: "I can't delete these threads"): ended for everyone when hosted here, else left.
        (Some(api), None) if peer.is_some() => {
            let gone = nova_data::peers(cx).ok_or_else(|| "Chats with people are off.".to_string()).and_then(|p| nova_data::peers::delete_chat(api, &p, peer.as_deref().unwrap_or_default()));
            if !say(gone, cx) {
                return;
            }
            reload(nova, api, cx);
        }
        _ => edit(nova, cx, |m| {
            for s in m.sections.iter_mut() {
                s.channels.retain(|c| c.key != key);
            }
            // The Threads head stays with nothing under it (owner: "that header should always stay there").
            m.sections.retain(|s| !s.channels.is_empty() || s.title.as_ref() == nova_shell::sidebar::THREADS);
            m.pinned.retain(|r| *r != Route::Channel(key.clone()));
        }),
    }
    nova.update(cx, |v, cx| {
        // Back and Forward no longer stop on it (#1234 review).
        v.history.forget(&Route::Channel(key.clone()));
        if v.route == Route::Channel(key.clone()) {
            v.route = Route::NewThread;
        }
        // A thread open beside the deleted channel: a coding thread it started stays open on its own row, so its title
        // names no channel; a reply went with the channel.
        if let Route::Thread(from, thread) = v.route.host().clone() {
            if from == key {
                v.route = v.model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == thread).map(|c| c.route()).unwrap_or(Route::NewThread);
            }
        }
        let n = v.model.sections.len();
        v.collapsed.resize(n, false);
        cx.notify();
    })
    .ok();
}

fn archive(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: SharedString, window: &mut Window, cx: &mut App) {
    match (&api, crate::real::thread_id(&key)) {
        (Some(api), Some(id)) => {
            if !say(api.thread_set_archived(id, true), cx) {
                return;
            }
            reload(nova, api, cx);
            // Leaving the archived thread's page: back to New thread.
            if nova.upgrade().is_some_and(|v| v.read(cx).route == Route::Channel(key.clone())) {
                edit(nova, cx, |_| {});
                nova.update(cx, |v, cx| {
                    v.route = Route::NewThread;
                    cx.notify();
                })
                .ok();
            }
            let (nova, api) = (nova.clone(), api.clone());
            overlays::toast(
                Toast::done(format!("Archived {name}")).action("Undo", None, move |_, cx| {
                    if say(api.thread_set_archived(id, false), cx) {
                        reload(&nova, &api, cx);
                    }
                }),
                cx,
            );
        }
        _ => {
            let mut taken = None;
            edit(nova, cx, |m| {
                for (si, s) in m.sections.iter_mut().enumerate() {
                    if let Some(i) = s.channels.iter().position(|c| c.key == key) {
                        taken = Some((si, i, s.channels.remove(i)));
                    }
                }
            });
            let Some((si, i, ch)) = taken else { return };
            let ch = std::rc::Rc::new(std::cell::RefCell::new(Some(ch)));
            let nova = nova.clone();
            overlays::toast(
                Toast::done(format!("Archived {name}")).action("Undo", None, move |_, cx| {
                    if let Some(c) = ch.borrow_mut().take() {
                        edit(&nova, cx, |m| {
                            if let Some(s) = m.sections.get_mut(si) {
                                s.channels.insert(i.min(s.channels.len()), c);
                            }
                        });
                    }
                }),
                cx,
            );
        }
    }
    window.refresh();
}

/// The words of the Move to project row that takes a thread out of every project.
pub const NO_PROJECT: &str = "No project";

/// The Move to project menu: every project but the row's own (`from`), then "No project" when it has one.
pub(crate) fn open_move(nova: WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, from: Option<SharedString>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(v) = nova.upgrade() else { return };
    // (name, the folder on the person's data)
    let mut dests: Vec<(SharedString, Option<String>)> = match &api {
        Some(api) => {
            let mut all: Vec<(SharedString, Option<String>)> = api.projects_list().unwrap_or_default().into_iter().map(|p| (p.name.into(), Some(p.path))).collect();
            // A folder a thread already works in is a project too, named by its last part.
            for path in api.list_threads().unwrap_or_default().into_iter().filter_map(|t| t.project).filter(|p| !p.is_empty()) {
                if !all.iter().any(|(_, p)| p.as_deref() == Some(path.as_str())) {
                    let name = path.replace('\\', "/").rsplit('/').next().unwrap_or(&path).to_string();
                    all.push((name.into(), Some(path)));
                }
            }
            all
        }
        None => {
            let mut names: Vec<SharedString> = Vec::new();
            for c in v.read(cx).model.sections.iter().flat_map(|s| &s.channels) {
                if let Some(p) = c.project.clone().filter(|p| !names.contains(p)) {
                    names.push(p);
                }
            }
            names.into_iter().map(|n| (n, None)).collect()
        }
    };
    dests.retain(|(n, _)| Some(n) != from.as_ref());
    let mut rows: Vec<(SharedString, Option<SharedString>, Option<String>, &'static str)> = dests.into_iter().map(|(n, p)| (n.clone(), Some(n), p, "folder")).collect();
    if from.is_some() {
        rows.push((NO_PROJECT.into(), None, None, "x"));
    }
    if rows.is_empty() {
        overlays::toast(Toast::info("There is no other project to move it to"), cx);
        return;
    }
    let entries = rows
        .into_iter()
        .enumerate()
        .map(|(i, (title, to, path, glyph))| {
            let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
            MenuEntry::Item(MenuItem::new(format!("move-{i}"), Lead::Icon(glyph), title).on_select(move |_, cx| {
                move_thread(&nova, api.clone(), key.clone(), to.clone(), path.clone(), cx);
            }))
        })
        .collect();
    context::open_at(MOVE_MENU, at, WIDTH, entries, window, cx);
}

/// Moves thread `key` into project `to` (its folder `path` on the person's data), or out of every project. The row
/// keeps its place in its list and says the new project.
fn move_thread(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, to: Option<SharedString>, path: Option<String>, cx: &mut App) {
    if let (Some(api), Some(id)) = (&api, crate::real::thread_id(&key)) {
        if !say(api.thread_set_project(id, path), cx) {
            return;
        }
    }
    edit(nova, cx, |m| {
        if let Some(c) = m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key == key) {
            c.project = to.clone();
        }
    });
    if let Some(api) = &api {
        reload(nova, api, cx);
    }
}

fn section_entries(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, i: usize, cx: &mut App) -> Vec<MenuEntry> {
    let Some(v) = nova.upgrade() else { return vec![] };
    let (title, keys, unread, collapsed) = {
        let n = v.read(cx);
        let Some(s) = n.model.sections.get(i) else { return vec![] };
        let unread: Vec<SharedString> = s.channels.iter().filter(|c| c.unread.is_some_and(|n| n > 0)).map(|c| c.key.clone()).collect();
        (s.title.clone(), s.channels.iter().map(|c| c.key.clone()).collect::<Vec<_>>(), unread, n.collapsed.get(i).copied().unwrap_or(false))
    };
    let _ = keys;
    let mut out = Vec::new();
    // The Threads head opens its archive box's popover (owner: "hide [the] archive in the header of the threads... the
    // little archive box"; Nov 29 21:25: no per-row Restore list).
    if title.as_ref() == nova_shell::sidebar::THREADS && v.read(cx).model.has_settled() {
        let nova = nova.clone();
        out.push(MenuEntry::Item(item("settled", "archive", "Settled threads").on_select(move |w, cx| {
            let nova = nova.clone();
            // After the menu has closed, so the popover is what stays open.
            w.defer(cx, move |w, cx| open_settled(nova, Point::default(), w, cx));
        })));
        out.push(MenuEntry::Divider);
    }
    // Slack's Channels head: New channel opens New on a channel, as the head's plus does.
    if title.as_ref() == nova_shell::sidebar::CHANNELS {
        let nova = nova.clone();
        out.push(MenuEntry::Item(item("new-channel", "plus", "New channel").on_select(move |_, cx| {
            cx.set_global(nova_shell::sidebar::NewWant(Some("channel")));
            nova.update(cx, |v, cx| {
                v.route = Route::NewThread;
                cx.notify();
            })
            .ok();
        })));
    }
    // New thread in this project (the person's data).
    if let Some(api) = &api {
        if let Some(project) = project_of(&title, api) {
            let (nova, api) = (nova.clone(), api.clone());
            out.push(MenuEntry::Item(item("new", "plus", "New thread").on_select(move |_, cx| {
                let agent = api.pilot_defaults_get().ok().and_then(|d| d.agent).filter(|a| !a.is_empty()).unwrap_or_else(|| "claude".into());
                match api.create_thread("New thread".into(), agent, None, project.clone(), None) {
                    Ok(id) => {
                        reload(&nova, &api, cx);
                        nova.update(cx, |v, cx| {
                            v.route = crate::real::route_of(&api, id);
                            cx.notify();
                        })
                        .ok();
                    }
                    Err(e) => overlays::toast(Toast::error(e), cx),
                }
            })));
        }
    }
    if !unread.is_empty() {
        let (nova, api) = (nova.clone(), api.clone());
        out.push(MenuEntry::Item(item("read-all", "check", "Mark all as read").on_select(move |_, cx| {
            match &api {
                Some(api) => {
                    for k in &unread {
                        if let Some(id) = crate::real::thread_id(k) {
                            if !say(api.thread_mark_seen(id, None).map_err(|e| e.message), cx) {
                                return;
                            }
                        }
                    }
                    reload(&nova, api, cx);
                }
                None => edit(&nova, cx, |m| {
                    for c in m.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).filter(|c| unread.contains(&c.key)) {
                        c.unread = None;
                    }
                }),
            }
        })));
    }
    {
        let nova = nova.clone();
        let text = if collapsed { "Expand" } else { "Collapse" };
        out.push(MenuEntry::Item(item("collapse", if collapsed { "chevron-down" } else { "chevron-right" }, text).on_select(move |_, cx| {
            nova.update(cx, |v, cx| {
                if let Some(c) = v.collapsed.get_mut(i) {
                    *c = !*c;
                }
                cx.notify();
            })
            .ok();
        })));
    }
    {
        let nova = nova.clone();
        out.push(MenuEntry::Item(item("hide", "eye-off", "Hide section").on_select(move |_, cx| set_hidden(&nova, Some(title.clone()), cx))));
    }
    out.extend(show_hidden(nova, cx));
    out
}

/// Under "Hidden": every section the person hid, one click to show each (empty when none is hidden).
fn show_hidden(nova: &WeakEntity<Nova>, cx: &mut App) -> Vec<MenuEntry> {
    let Some(v) = nova.upgrade() else { return vec![] };
    let ws = v.read(cx).model.workspace.clone();
    hidden_entries(nova, load(&ws, cx).hidden)
}

fn hidden_entries(nova: &WeakEntity<Nova>, hidden: Vec<String>) -> Vec<MenuEntry> {
    if hidden.is_empty() {
        return vec![];
    }
    let mut out = vec![MenuEntry::Divider, MenuEntry::Label("Hidden".into())];
    for (i, title) in hidden.into_iter().enumerate() {
        let nova = nova.clone();
        let t: SharedString = title.into();
        out.push(MenuEntry::Item(item(&format!("hidden-{i}"), "eye", t.clone()).on_select(move |_, cx| show_section(&nova, t.clone(), cx))));
    }
    out
}

fn dm_entries(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, cx: &mut App) -> Vec<MenuEntry> {
    let Some(v) = nova.upgrade() else { return vec![] };
    let Some(dm) = v.read(cx).model.direct.iter().find(|d| d.key == key).map(|d| (d.name.clone(), d.status.clone(), matches!(d.who, nova_shell::DmWho::Pilot(_)))) else {
        return vec![];
    };
    let (name, status, pilot) = dm;
    let pinned = v.read(cx).model.is_pinned(&Route::Dm(key.clone()));
    let group = v.read(cx).model.direct.iter().any(|d| d.key == key && matches!(d.who, nova_shell::DmWho::Group(_)));
    if group {
        // A group chat's row: Pin and Rename (`chat_rename`).
        return vec![pin_item(nova, Route::Dm(key.clone()), pinned), group_rename(nova, api, key, name)];
    }
    if !pilot {
        // A person's row: Pin only.
        return vec![pin_item(nova, Route::Dm(key), pinned)];
    }
    let paused = match &api {
        Some(api) => api.pilots_status().unwrap_or_default().iter().any(|s| s.id == key.as_ref() && matches!(s.state, nova_data::sequence_core::pilots::PilotState::Paused)),
        None => status.as_ref() == "Paused",
    };
    let mut out = vec![pin_item(nova, Route::Dm(key.clone()), pinned), MenuEntry::Divider];
    out.extend(dm_items(nova, api, key, name, paused));
    out
}

/// Rename on a group chat's Direct row: the chat's title in the store (its row key is `g<chat id>`), or the drawn row on
/// the sample.
fn group_rename(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: SharedString) -> MenuEntry {
    let nova = nova.clone();
    MenuEntry::Item(item("rename", "pencil", "Rename").on_select(move |w, cx| {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        context::prompt("sidebar-rename", "Rename", "Name", name.clone(), "Rename", move |name, _, cx| {
            match &api {
                Some(api) => {
                    let chat = key.strip_prefix('g').ok_or("This row cannot be renamed.")?;
                    api.chat_rename(chat.to_string(), name.to_string())?;
                    reload(&nova, api, cx);
                }
                None => edit(&nova, cx, |m| {
                    if let Some(d) = m.direct.iter_mut().find(|d| d.key == key) {
                        d.name = name.to_string().into();
                    }
                }),
            }
            Ok(())
        }, w, cx);
    }))
}

/// The Pilot menu's items for a row named `name` (paused or not).
fn dm_items(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: SharedString, paused: bool) -> Vec<MenuEntry> {
    let slug = match &api {
        Some(_) => key.to_string(),
        None => key.to_lowercase(),
    };
    let mut out = Vec::new();
    {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        let text = if paused { "Resume" } else { "Pause" };
        out.push(MenuEntry::Item(item("pause", if paused { "play" } else { "pause" }, text).on_select(move |_, cx| match &api {
            Some(api) => {
                if say(api.pilot_pause(&key, !paused).map_err(|e| e.message), cx) {
                    reload(&nova, api, cx);
                }
            }
            None => edit(&nova, cx, |m| {
                if let Some(d) = m.direct.iter_mut().find(|d| d.key == key) {
                    d.status = if paused { "Idle".into() } else { "Paused".into() };
                    d.working = false;
                }
            }),
        })));
    }
    {
        let page = format!("pilots/{slug}");
        out.push(MenuEntry::Item(item("settings", "sliders", "Pilot settings").on_select(move |w, cx| {
            crate::pages::settings::navigate(Route::SettingsPage(page.clone().into()), w, cx);
        })));
    }
    out.push(MenuEntry::Divider);
    {
        let (nova, api, key) = (nova.clone(), api.clone(), key.clone());
        out.push(MenuEntry::Item(item("remove", "trash", "Delete").on_select(move |w, cx| delete_pilot(&nova, api.clone(), key.clone(), name.clone(), w, cx))));
    }
    out
}

/// Delete on a Pilot (its right-click menu and its Details), after one confirm: its row goes, its notes with it,
/// and a screen showing it moves to New thread. Never on a double-click (Max, Nov 25 walk): losing a Pilot takes a
/// deliberate menu pick and a confirm.
pub fn delete_pilot(nova: &WeakEntity<Nova>, api: Option<Arc<Api>>, key: SharedString, name: SharedString, w: &mut Window, cx: &mut App) {
    let nova = nova.clone();
    context::confirm("sidebar-remove-pilot", format!("Delete {name}?"), Some("Its notes go with it. This cannot be undone.".into()), "Delete", true, move |_, cx| {
        match &api {
            Some(api) => {
                if say(api.teammate_remove(key.to_string()), cx) {
                    reload(&nova, api, cx);
                }
            }
            None => edit(&nova, cx, |m| m.direct.retain(|d| d.key != key)),
        }
        let gone = Route::Dm(key.clone());
        nova.update(cx, |v, cx| {
            if v.route == gone {
                v.route = Route::NewThread;
                cx.notify();
            }
        })
        .ok();
    }, w, cx);
}

/// A thread row's menu on the sample, for the interaction scenes. Some open it while the root view draws, when it
/// cannot be read, so the row's settled mark is the sample's own.
pub fn thread_entries_for_stage(nova: WeakEntity<Nova>, key: &str, title: &str, unread: bool, section: &str, at: Point<Pixels>, _cx: &mut App) -> Vec<MenuEntry> {
    let settled = crate::fixtures::sidebar().sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).is_some_and(|c| c.settled());
    thread_entries(&nova, None, key.to_string().into(), title.to_string().into(), unread, false, settled, Some(section.to_string().into()), at)
}

/// A channel's menu on the sample (launch-film, the second of four), for the interaction scenes.
pub fn channel_entries_for_stage(nova: WeakEntity<Nova>, key: &str, unread: bool, at: Point<Pixels>) -> Vec<MenuEntry> {
    let spot = Spot { si: 0, place: Some(1), count: 4, muted: false };
    channel_entries(&nova, None, spot, key.to_string().into(), key.to_string().into(), unread, false, Some("Website launch".into()), at)
}

/// A section's menu on the sample with `hidden` sections listed, for the interaction scenes.
pub fn section_entries_for_stage(nova: WeakEntity<Nova>, hidden: &[&str]) -> Vec<MenuEntry> {
    let mut out = vec![
        MenuEntry::Item(item("read-all", "check", "Mark all as read")),
        MenuEntry::Item(item("collapse", "chevron-right", "Collapse")),
        MenuEntry::Item(item("hide", "eye-off", "Hide section")),
    ];
    out.extend(hidden_entries(&nova, hidden.iter().map(|s| s.to_string()).collect()));
    out
}

/// A Pilot row's menu on the sample, for the interaction scenes.
pub fn dm_entries_for_stage(nova: WeakEntity<Nova>, name: &str, paused: bool) -> Vec<MenuEntry> {
    dm_items(&nova, None, name.to_string().into(), name.to_string().into(), paused)
}

/// A drag in the sidebar ended: `what` landed on `onto`.
pub fn dropped(nova: WeakEntity<Nova>, what: SidebarTarget, onto: SidebarTarget, window: &mut Window, cx: &mut App) {
    let Some(v) = nova.upgrade() else { return };
    // What the drop needs from the drawn model, read before it changes.
    let index_in = |s: usize, k: &SharedString, cx: &App| v.read(cx).model.sections.get(s).and_then(|sec| sec.channels.iter().position(|c| c.key == *k));
    let pinned_route = |i: usize, cx: &App| v.read(cx).model.pinned_rows().get(i).map(|p| p.0.clone());
    let route_of = |t: &SidebarTarget| match t {
        SidebarTarget::Thread { key, .. } => Some(Route::Channel(key.clone())),
        SidebarTarget::Dm(key) => Some(Route::Dm(key.clone())),
        SidebarTarget::Page(r) => Some(r.clone()),
        _ => None,
    };
    let block = |t: &SidebarTarget| match t {
        SidebarTarget::Section(i) => Some(Some(*i)),
        SidebarTarget::Direct => Some(None),
        _ => None,
    };
    match (what, onto) {
        (w, SidebarTarget::PinnedHeader) if route_of(&w).is_some() => set_pinned(&nova, route_of(&w).unwrap_or(Route::Home), true, None, cx),
        (SidebarTarget::Pinned(a), SidebarTarget::Pinned(b)) => {
            let (Some(r), Some(to)) = (pinned_route(a, cx), pinned_route(b, cx)) else { return };
            let at = v.read(cx).model.pinned.iter().position(|x| *x == to).map(|i| if a < b { i + 1 } else { i });
            let from = v.read(cx).model.pinned.iter().position(|x| *x == r).unwrap_or(0);
            set_pinned(&nova, r, true, at.map(|i| if from < i { i - 1 } else { i }), cx);
        }
        (w, SidebarTarget::Pinned(b)) if route_of(&w).is_some() => {
            let to = pinned_route(b, cx).and_then(|to| v.read(cx).model.pinned.iter().position(|x| *x == to));
            set_pinned(&nova, route_of(&w).unwrap_or(Route::Home), true, to, cx);
        }
        (SidebarTarget::Pinned(a), SidebarTarget::Section(_) | SidebarTarget::Direct | SidebarTarget::End) => {
            if let Some(r) = pinned_route(a, cx) {
                set_pinned(&nova, r, false, None, cx);
            }
        }
        (SidebarTarget::Dm(a), SidebarTarget::Dm(b)) => {
            edit(&nova, cx, |m| {
                let (Some(from), Some(to)) = (m.direct.iter().position(|d| d.key == a), m.direct.iter().position(|d| d.key == b)) else { return };
                let d = m.direct.remove(from);
                m.direct.insert(to.min(m.direct.len()), d);
            });
            remember(&nova, cx);
        }
        (w, o @ (SidebarTarget::Section(_) | SidebarTarget::Direct | SidebarTarget::End)) if block(&w).is_some() => {
            move_block(&nova, block(&w).flatten(), block(&o), cx);
        }
        (SidebarTarget::Thread { section: a, key }, SidebarTarget::Thread { section: b, key: onto }) => {
            let Some(to) = index_in(b, &onto, cx) else { return };
            let by_activity = v.read(cx).model.sections.get(a).is_some_and(|s| s.title.as_ref() == nova_shell::sidebar::THREADS);
            if a == b && !by_activity {
                edit(&nova, cx, |m| {
                    let s = &mut m.sections[a];
                    if let Some(from) = s.channels.iter().position(|c| c.key == key) {
                        let c = s.channels.remove(from);
                        s.channels.insert(to.min(s.channels.len()), c);
                    }
                });
                remember(&nova, cx);
            }
            // A row never changes its list by a drag: a channel is not a thread (BRAND 10).
        }
        _ => {}
    }
    window.refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Max, 17:39 walk (P6): pinned first, then Threads by latest activity, as Reason lists its sessions. An order saved
    /// with a pin or a drop (the whole sidebar is captured) never freezes Threads; Channels and Direct keep theirs.
    #[test]
    fn threads_stay_by_latest_activity_under_a_saved_layout() {
        let mut fresh = crate::fixtures::sidebar();
        let threads = |m: &SidebarModel, t: &str| m.sections.iter().find(|s| s.title.as_ref() == t).unwrap().channels.iter().map(|c| c.key.to_string()).collect::<Vec<_>>();
        let (newest, channels) = (threads(&fresh, nova_shell::sidebar::THREADS), threads(&fresh, nova_shell::sidebar::CHANNELS));
        let saved = Layout {
            rows: vec![
                (nova_shell::sidebar::THREADS.into(), newest.iter().rev().cloned().collect()),
                (nova_shell::sidebar::CHANNELS.into(), channels.iter().rev().cloned().collect()),
            ],
            ..Layout::default()
        };
        lay(&saved, &mut fresh);
        assert_eq!(threads(&fresh, nova_shell::sidebar::THREADS), newest, "Threads by latest activity");
        assert_eq!(threads(&fresh, nova_shell::sidebar::CHANNELS), channels.iter().rev().cloned().collect::<Vec<_>>(), "control: Channels keep a saved order");
        assert!(capture(&fresh, vec![]).rows.iter().all(|(t, _)| t != nova_shell::sidebar::THREADS), "no Threads order is kept");
    }

    /// 102h: "Copy channel ID" copied a bare number. Copy link gives the app's address of the
    /// channel's stored thread, which opens it from a message or a doc.
    #[test]
    fn a_channels_link_opens_its_thread() {
        use nova_data::sequence_core::applink::{parse, AppLink};
        assert_eq!(channel_link("t42"), "sequence://thread/42");
        assert_eq!(parse(&channel_link("t42")), Some(AppLink::Thread(42)), "the link opens the thread");
        assert_eq!(channel_link("site-launch"), "site-launch", "control: a sample channel has no stored thread");
    }

    /// i-thread-menu builds its menu while the root view draws, when the root view cannot be read: the build must not
    /// read it (it aborted the stage). The Settle row reads the sample's own mark instead.
    #[gpui::test]
    fn a_stage_builds_the_thread_menu_while_the_root_view_draws(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        let weak = view.downgrade();
        let rows = |entries: Vec<MenuEntry>| -> Vec<(String, String)> {
            entries.into_iter().filter_map(|e| if let MenuEntry::Item(i) = e { Some((i.id.to_string(), i.text.to_string())) } else { None }).collect()
        };
        let at = gpui::point(gpui::px(120.), gpui::px(331.));
        let drawing = view.update(cx, |_, cx| rows(thread_entries_for_stage(weak.clone(), "launch-film", "launch-film", true, "Website launch", at, cx)));
        assert!(drawing.contains(&("settle".into(), "Settle".into())), "the menu offers Settle: {drawing:?}");
        let idle = cx.update(|_, cx| rows(thread_entries_for_stage(weak.clone(), "launch-film", "launch-film", true, "Website launch", at, cx)));
        assert_eq!(drawing, idle, "control: the same menu as when the root view is idle");
    }

    #[test]
    fn the_layout_puts_new_rows_first_places_direct_and_pins() {
        let (channels, threads) = (nova_shell::sidebar::CHANNELS, nova_shell::sidebar::THREADS);
        let o = Layout {
            sections: vec![threads.into(), DIRECT.into(), channels.into()],
            rows: vec![(channels.into(), vec!["launch-film".into(), "site-launch".into()]), (DIRECT.into(), vec!["Shipper".into()])],
            pinned: vec!["channel:site-launch".into(), "dm:Scout".into()],
            hidden: vec![],
        };
        let mut m = crate::fixtures::sidebar();
        m.sections[0].channels.insert(0, nova_shell::Channel { key: "new-one".into(), name: "new-one".into(), ..Default::default() });
        lay(&o, &mut m);
        let titles: Vec<&str> = m.sections.iter().map(|s| s.title.as_ref()).collect();
        assert_eq!(titles, [threads, channels]);
        assert_eq!(m.blocks(), [Some(0), Some(1), None], "control: a People the person never placed is last");
        set_people_placed(true);
        let mut m = crate::fixtures::sidebar();
        m.sections[0].channels.insert(0, nova_shell::Channel { key: "new-one".into(), name: "new-one".into(), ..Default::default() });
        lay(&o, &mut m);
        assert_eq!(m.blocks(), [Some(0), None, Some(1)], "Direct between the two, where the person put it");
        let keys: Vec<&str> = m.sections[1].channels.iter().map(|c| c.key.as_ref()).collect();
        assert_eq!(keys, ["new-one", "factory-rules", "release-notes", "launch-film", "site-launch"], "rows the layout never saw come first, in the order they came");
        assert_eq!(m.direct[0].key.as_ref(), "Lead", "unnamed Direct rows first");
        assert_eq!(m.pinned, [Route::Channel("site-launch".into()), Route::Dm("Scout".into())]);
        assert_eq!(capture(&m, vec![]).sections, [threads, DIRECT, channels], "capture names Direct's place");
        let mut fresh = crate::fixtures::sidebar();
        lay(&Layout::default(), &mut fresh);
        // Contract change (owner, Nov 29: "Threads should be [above] people and people should be at the bottom"; from
        // Nov 28 walk r3 to now it was Channels, People, Threads): with no layout kept the order is Channels, Threads,
        // then People, BRAND 10's again.
        assert_eq!(fresh.sections.iter().map(|s| s.title.as_ref()).collect::<Vec<_>>(), [channels, threads], "the default is the brand's order");
        assert_eq!(fresh.blocks(), [Some(0), Some(1), None], "and People last");
        // A layout a pin captured before (People above Threads, never dragged there) reads as the default now.
        set_people_placed(false);
        let mut old = crate::fixtures::sidebar();
        lay(&Layout { sections: vec![channels.into(), DIRECT.into(), threads.into()], ..Default::default() }, &mut old);
        assert_eq!(old.blocks(), [Some(0), Some(1), None], "an old captured People-above-Threads is laid last");
        let mut hid = crate::fixtures::sidebar();
        lay(&Layout { hidden: vec![threads.into()], ..Default::default() }, &mut hid);
        assert_eq!(hid.sections.len(), 1, "a hidden section is not drawn");
    }
}

/// Moves a block (a section by index, Direct as `None`) before `before` (a section, Direct), or last (`None`), and
/// keeps the layout.
fn move_block(nova: &WeakEntity<Nova>, what: Option<usize>, before: Option<Option<usize>>, cx: &mut App) {
    nova.update(cx, |v, cx| {
        let mut blocks = v.model.blocks();
        let Some(from) = blocks.iter().position(|b| *b == what) else { return };
        let b = blocks.remove(from);
        let at = before.and_then(|t| blocks.iter().position(|x| *x == t)).unwrap_or(blocks.len());
        blocks.insert(at, b);
        let mut old: Vec<Option<nova_shell::Section>> = std::mem::take(&mut v.model.sections).into_iter().map(Some).collect();
        let was = std::mem::take(&mut v.collapsed);
        for x in blocks {
            match x {
                Some(i) => {
                    if let Some(sec) = old.get_mut(i).and_then(Option::take) {
                        v.model.sections.push(sec);
                        v.collapsed.push(was.get(i).copied().unwrap_or(false));
                    }
                }
                None => v.model.direct_at = Some(v.model.sections.len()),
            }
        }
        set_people_placed(v.model.blocks().last() != Some(&None));
        cx.notify();
    })
    .ok();
    remember(nova, cx);
}
