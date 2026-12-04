//! 604 Workspaces and 604b Main: the workspace list, and for the chosen workspace every setting it
//! inherits from Main with its source (From Main, or Overrides Main with an x that resets it).
//! Main itself shows the defaults with no source tags.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Div, ElementId, Entity, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use nova_data::sequence_core::approval::Mode;
use nova_kit::controls::{hover_mix, hover_state, mix, row_fade_listener, Button, ButtonKind, TextField};
use nova_kit::overlays::menu::{Lead, MenuEntry, MenuItem};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Toast};
use nova_kit::overlays::context::ContextMenuExt;
use nova_kit::overlays::tooltip::Tooltip;
use nova_kit::project_tile::{ProjectTile, TILE_CORNER};
use nova_data::sequence_core::project_look::{self, ProjectLook, PROJECT_COLORS, PROJECT_GLYPHS};
use nova_data::sequence_core::store::ProjectRow;
use nova_kit::typeface::{label, Role};
use nova_kit::{centered, u, ActiveTheme};
use nova_kit::units::{sp_7};

use super::account::ws_tile;
use super::data::{self, CURRENT, MAIN};
use super::go;
use super::state::{reset_workspace, ui, update};
use crate::pages::foundations::{project_new, workspace};
use super::ui::{brand, column, face, meta, row, open_section, setting, source_tag, switch};

/// 1050: a workspace's Rename or Delete in progress, drawn in the page itself.
#[derive(Clone, Default)]
pub enum Edit {
    #[default]
    Idle,
    /// The row's name is a field.
    Renaming(SharedString, Entity<TextField>),
    /// The page asks before the workspace goes.
    Deleting(SharedString),
    /// Delete was refused, in a plain sentence.
    Refused(SharedString, SharedString),
}
struct WsEdit(Edit);
impl Global for WsEdit {}

pub fn edit(cx: &App) -> Edit {
    cx.try_global::<WsEdit>().map(|e| e.0.clone()).unwrap_or_default()
}

fn set_edit(e: Edit, cx: &mut App) {
    cx.set_global(WsEdit(e));
    cx.refresh_windows();
}

fn name_of(id: &str, cx: &mut App) -> SharedString {
    ui(cx).workspaces().into_iter().find(|w| w.id.as_ref() == id).map_or_else(|| id.to_string().into(), |w| w.name)
}

/// Rename: the row's name becomes a field holding it; Enter or Save keeps the new one.
pub fn start_rename(id: &str, cx: &mut App) {
    let name = name_of(id, cx);
    let field = cx.new(|cx| TextField::new("Workspace name", Role::BODY, cx).with_text(name));
    let ws: SharedString = id.to_string().into();
    field.update(cx, |f, _| {
        f.on_submit(move |_, w, cx| finish(save_rename(&ws, cx), w, cx));
        // Escape keeps the old name.
        f.on_cancel(|_, cx| set_edit(Edit::Idle, cx));
    });
    set_edit(Edit::Renaming(id.to_string().into(), field), cx);
}

/// Why workspace `id` cannot be deleted, in plain words (the long sentence, and the menu's short one); None when it can.
pub fn why_kept(id: &str, cx: &mut App) -> Option<(String, &'static str)> {
    let name = name_of(id, cx);
    if ui(cx).workspaces().len() <= 1 {
        return Some((format!("{name} is your only workspace, so it cannot be deleted."), "Your only workspace"));
    }
    let key = nova_data::sequence_core::workspaces::member_key(id);
    let (personal, manages) = with_read_store(cx, |s| {
        let personal = s.workspace(id).map_err(|e| e.to_string())?.is_some_and(|w| w.personal);
        let role = s.member(&key, "me").map_err(|e| e.to_string())?.map(|m| m.role);
        Ok((personal, role >= Some(nova_data::sequence_core::members::Role::Admin)))
    })
    .ok()?;
    if personal {
        Some(("Personal is yours on every computer, so it is never deleted.".into(), "Personal is never deleted"))
    } else if !manages {
        Some((format!("Only the people who manage {name} can delete it."), "Only its managers can delete it"))
    } else {
        None
    }
}

/// Delete: asks in the page, or says why not (the last workspace, Personal, one the person does not manage).
pub fn start_delete(id: &str, cx: &mut App) {
    let e = match why_kept(id, cx) {
        Some((why, _)) => Edit::Refused(id.to_string().into(), why.into()),
        None => Edit::Deleting(id.to_string().into()),
    };
    let h = cx.focus_handle();
    cx.set_global(AskFocus(h, true));
    set_edit(e, cx);
}

/// The delete card's focus, taken once when it opens so Escape reaches it.
struct AskFocus(gpui::FocusHandle, bool);
impl Global for AskFocus {}

/// 1050: an edit in progress does not outlive the page: leaving Workspaces closes the field or the ask.
pub fn leave_unless(on_workspaces: bool, cx: &mut App) {
    if !on_workspaces && !matches!(edit(cx), Edit::Idle) {
        cx.set_global(WsEdit(Edit::Idle));
    }
}

/// The store (`me` manages the workspaces it made); the sample's workspaces are fixed.
fn with_store<T>(cx: &mut App, f: impl FnOnce(&nova_data::sequence_core::Store) -> Result<T, String>) -> Result<T, String> {
    let api = ui(cx).real.as_ref().map(|r| r.api.clone()).ok_or("The sample workspaces cannot be changed")?;
    let s = api.store.lock().map_err(|e| e.to_string())?;
    f(&s)
}

/// Read-only store query on the UI connection so rendering and menus never block on writer turns.
fn with_read_store<T>(cx: &mut App, f: impl FnOnce(&nova_data::sequence_core::Store) -> Result<T, String>) -> Result<T, String> {
    let api = ui(cx).real.as_ref().map(|r| r.api.clone()).ok_or("The sample workspaces cannot be changed")?;
    let ui = api.ui_store();
    let s = ui.lock().map_err(|e| e.to_string())?;
    f(&s)
}

/// Saves the field's name for workspace `id`.
pub fn save_rename(id: &str, cx: &mut App) -> Result<(), String> {
    let Edit::Renaming(_, field) = edit(cx) else { return Ok(()) };
    let name = field.read(cx).text().trim().to_string();
    // The core's own refusal reads `"" is not a usable id`: say it plainly first.
    if name.is_empty() {
        return Err("Give the workspace a name.".into());
    }
    if name.len() > 120 {
        return Err("That name is too long. Keep it under 120 characters.".into());
    }
    if name.chars().any(char::is_control) {
        return Err("A workspace name cannot hold tabs or line breaks.".into());
    }
    let old = name_of(id, cx);
    let api = ui(cx).real.as_ref().map(|r| r.api.clone()).ok_or("The sample workspaces cannot be changed")?;
    // The core's refusal is its code as JSON (`{"code":"not_allowed",..}`).
    api.workspaces_rename(id.to_string(), "me".into(), name).map(drop).map_err(|e| if e.contains("not_allowed") { format!("Only the people who manage {old} can rename it.") } else { nova_data::plain_error(&e).0 })
}

/// Deletes workspace `id` (its links and members go; its threads move as [`delete_line`] says). When it was the current
/// workspace, Personal becomes the current one.
pub fn confirm_delete(id: &str, cx: &mut App) -> Result<(), String> {
    if let Some((why, _)) = why_kept(id, cx) {
        return Err(why);
    }
    let name = name_of(id, cx);
    let api = ui(cx).real.as_ref().map(|r| r.api.clone());
    let was_current = api.as_ref().and_then(|a| workspace::current_in(a)).is_some_and(|k| k == id || k == name.as_ref());
    let personal = with_store(cx, |s| {
        s.delete_workspace(id, "me").map_err(|e| e.to_string())?;
        s.personal_workspace().map_err(|e| e.to_string())
    })?;
    if was_current {
        workspace::keep_as_current(&personal, cx);
    }
    Ok(())
}

/// After a save or delete: the page and the sidebar (its header names the current workspace) read the store again,
/// or the error shows as a toast.
fn finish(r: Result<(), String>, window: &mut Window, cx: &mut App) {
    match r {
        Ok(()) => {
            cx.global_mut::<super::state::Ui>().reload();
            set_edit(Edit::Idle, cx);
            workspace::reload_sidebar(window, cx);
        }
        Err(e) => overlays::toast(Toast::error(e), cx),
    }
}

/// Rename and Delete for workspace `id`, at the pointer (the row's "..." and the switcher's right-click).
pub fn menu_at(id: SharedString, at: gpui::Point<gpui::Pixels>, then: nova_kit::overlays::context::OnYes, window: &mut Window, cx: &mut App) {
    // While the page asks about a delete, no workspace menu opens (604x).
    if matches!(edit(cx), Edit::Deleting(_) | Edit::Refused(_, _)) {
        return;
    }
    let (i2, t2) = (id.clone(), then.clone());
    // Delete only where it can happen; elsewhere the menu says why in its place.
    let delete = match why_kept(&id, cx) {
        Some((_, short)) => MenuEntry::Label(short.into()),
        None => MenuEntry::Item(MenuItem::new("ws-delete", Lead::Icon("trash"), "Delete").on_select(move |w, cx| {
            start_delete(&i2, cx);
            t2(w, cx);
        })),
    };
    let entries = vec![
        MenuEntry::Item(MenuItem::new("ws-rename", Lead::None, "Rename").on_select(move |w, cx| {
            start_rename(&id, cx);
            then(w, cx);
        })),
        delete,
    ];
    overlays::context::open_at("ws-menu", at, 220., entries, window, cx);
}

/// The row's name as a field with Save, while it is being renamed.
fn rename_row(id: SharedString, field: Entity<TextField>, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let save = Button::setting("ws-rename-save", "Save", ButtonKind::Primary).on_click(move |_, w, cx| finish(save_rename(&id, cx), w, cx));
    let cancel = Button::setting("ws-rename-cancel", "Cancel", ButtonKind::Secondary).on_click(|_, _, cx| set_edit(Edit::Idle, cx));
    div()
        .debug_selector(|| "ws-rename".into())
        .h(u(48.))
        .px(u(6.))
        .flex()
        .items_center()
        .gap(u(6.))
        .child(nova_kit::controls::field_well(&t).flex_1().min_w_0().h(u(28.)).px(u(8.)).child(field))
        .child(div().flex_none().debug_selector(|| "ws-rename-cancel".into()).child(cancel))
        .child(div().flex_none().debug_selector(|| "ws-rename-save".into()).child(save))
}

/// What the delete ask says goes and stays, for a workspace with `projects` linked projects: core places each thread
/// again without it (`Store::delete_workspace`), in another workspace that links its folder or else in Personal.
pub fn delete_line(projects: usize) -> String {
    let projects = if projects == 1 { "1 project is unlinked".to_string() } else { format!("{projects} projects are unlinked") };
    format!("Its settings and people go, {projects}, and its threads move to Personal or to another workspace that links their folder. The folders on disk stay.")
}

/// The page's own ask before a delete (604x): "Delete <name>?" and one quiet line saying what goes
/// and what stays, beside Cancel and Delete; or the sentence that refuses it.
fn delete_card(ws: &SharedString, name: &SharedString, window: &mut Window, cx: &mut App) -> Option<Div> {
    let t = cx.theme().clone();
    let (title, line, refused) = match edit(cx) {
        Edit::Deleting(id) if id == *ws => {
            let n = projects(ws, cx).iter().filter(|p| !p.2).count();
            (format!("Delete {name}?"), delete_line(n), false)
        }
        Edit::Refused(id, why) if id == *ws => (format!("{name} cannot be deleted"), why.to_string(), true),
        _ => return None,
    };
    let cancel = Button::setting("ws-delete-cancel", if refused { "OK" } else { "Cancel" }, ButtonKind::Secondary).on_click(|_, _, cx| set_edit(Edit::Idle, cx));
    let id = ws.clone();
    let yes = Button::setting("ws-delete-yes", "Delete", ButtonKind::Destructive).on_click(move |_, w, cx| {
        let r = confirm_delete(&id, cx);
        let ok = r.is_ok();
        finish(r, w, cx);
        if ok {
            super::navigate(nova_shell::Route::SettingsPage("workspaces".into()), w, cx);
        }
    });
    let focus = cx.try_global::<AskFocus>().map(|f| (f.0.clone(), f.1)).unwrap_or_else(|| (cx.focus_handle(), false));
    if focus.1 {
        window.focus(&focus.0, cx);
        cx.set_global(AskFocus(focus.0.clone(), false));
    }
    Some(
        div()
            .track_focus(&focus.0)
            // Escape is the Cancel (or OK) button.
            .on_key_down(|ev, _, cx| {
                if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                    set_edit(Edit::Idle, cx);
                    cx.stop_propagation();
                }
            })
            .debug_selector(move || if refused { "ws-delete-refused".into() } else { "ws-delete-ask".into() })
            .mt(u(14.))
            .p(u(14.))
            .rounded(u(nova_kit::units::radius::CARD))
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_card)
            .flex()
            .items_center()
            .gap(u(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(label(title, Role::NAME, t.text1).debug_selector(|| "ws-delete-title".into()))
                    .child(label(line, Role::SECONDARY, t.text2).whitespace_normal().flex_shrink(1.).debug_selector(|| "ws-delete-line".into())),
            )
            .child(div().flex_none().debug_selector(|| "ws-delete-cancel".into()).child(cancel))
            .when(!refused, |d| d.child(div().flex_none().debug_selector(|| "ws-delete-yes".into()).child(yes))),
    )
}

fn list_item(id: SharedString, name: SharedString, line: SharedString, face: AnyElement, selected: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let eid = ElementId::Name(format!("ws-item-{id}").into());
    // Main has no menu; every workspace has "..." (Rename, Delete). While the page asks about a
    // delete, no "..." opens (604x).
    let asking = matches!(edit(cx), Edit::Deleting(_) | Edit::Refused(_, _));
    let dots = (!asking && id.as_ref() != MAIN).then(|| {
        let (ws, sel) = (id.clone(), format!("ws-more-{id}"));
        div().flex_none().debug_selector(move || sel).child(super::ui::more(ElementId::Name(format!("ws-more-{id}").into())).on_click(move |ev, w, cx| {
            let to = ws.clone();
            let open: nova_kit::overlays::context::OnYes = std::rc::Rc::new(move |w, cx| super::navigate(nova_shell::Route::SettingsPage(format!("workspaces/{to}").into()), w, cx));
            menu_at(ws.clone(), ev.position(), open, w, cx);
        }))
    });
    let hs = hover_state(eid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let base = if selected { t.selected } else { gpui::transparent_black() };
    div()
        .id(eid)
        .h(u(48.))
        .px(u(10.))
        .flex()
        .items_center()
        .gap(u(10.))
        .rounded(u(nova_kit::units::radius::ROW))
        .bg(if selected { base } else { mix(base, t.hover, h) })
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .on_click(go(format!("workspaces/{id}")))
        .child(face)
        .child(div().flex_1().min_w_0().child(nova_kit::controls::card::title_detail(label(name, Role::BODY, t.text1), Some(label(line, Role::CAPTION, t.text3)))))
        .children(dots)
}

/// The workspace list: flat rows on the page's ground, no card of its own (604: the card made a dead
/// grey band under the rows). `wide` sits it beside the detail at 220; stacked it spans the column.
fn workspace_list(ws: &str, wide: bool, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let main_face = centered(28., 28.).child(icon("layers", 16., t.text1)).into_any_element();
    let mut list = div()
        .debug_selector(|| "ws-list".into())
        .flex_none()
        .when(wide, |d| d.w(u(LIST_W)))
        .when(!wide, |d| d.w_full())
        .flex()
        .flex_col()
        .child(list_item(MAIN.into(), "Main".into(), "Global defaults".into(), main_face, ws == MAIN, window, cx));
    for w in ui(cx).workspaces() {
        let face = ws_tile(w.initials.clone(), w.fill, 28., cx).into_any_element();
        let selected = ws == w.id.as_ref();
        list = match edit(cx) {
            Edit::Renaming(id, field) if id == w.id => list.child(rename_row(id, field, cx)),
            _ => list.child(list_item(w.id, w.name, w.line, face, selected, window, cx)),
        };
    }
    // New workspace opens the sheet that makes one (name and folder) and opens it; the Join row the sheet that takes
    // the invitation code someone sent, and it says so in the sheet's own words.
    list.child(list_action("ws-new", "plus", "New workspace", crate::pages::foundations::workspace::open_here, window, cx))
        .child(list_action("ws-join", "key", super::join::HINT, super::join::open_sheet, window, cx))
}

/// A quiet action under the workspace rows: a glyph and its words.
fn list_action(id: &'static str, glyph: &'static str, text: &'static str, act: fn(&mut Window, &mut App), window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let eid: ElementId = id.into();
    let hs = nova_kit::controls::hover_state(eid.clone(), window, cx);
    let h = nova_kit::controls::hover_mix(&hs, window, cx);
    div()
        .id(eid)
        .debug_selector(move || id.into())
        .min_h(u(40.))
        .min_w_0()
        .px(u(10.))
        .flex()
        .items_center()
        .gap(u(sp_7))
        .rounded(u(nova_kit::units::radius::ROW))
        .bg(nova_kit::controls::mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .on_hover(nova_kit::controls::row_fade_listener(hs))
        .on_click(move |_, w, cx| act(w, cx))
        .child(centered(16., 16.).child(icon(glyph, 14., t.text2)))
        // The whole sentence, wrapped inside the list column: never cut, never under the pane beside it.
        .child(label(text, Role::BODY, t.text2).whitespace_normal().flex_1().min_w_0().debug_selector(move || format!("{id}-text")))
}

/// The leading glyph a setting's select shows (pilot mark or model brand).
fn lead_for(key: &str, value: &str, cx: &mut App) -> Option<AnyElement> {
    match key {
        "default_pilot" => {
            let slug = ui(cx).pilots().into_iter().find(|c| c.name.as_ref() == value)?.slug;
            let surface = cx.theme().card;
            Some(face(&slug, 14., surface, cx))
        }
        "default_model" if value != "None" => {
            let b = model_brand(value, cx);
            Some(brand(b, 12., cx))
        }
        _ => None,
    }
}

/// A model's brand by its label: the person's models (the registry), else the kit catalogue.
pub fn model_brand(label: &str, cx: &mut App) -> &'static str {
    let agent = ui(cx).real.as_ref().and_then(|r| r.lists.models.iter().find(|m| m.label.as_ref() == label).map(|m| m.agent.clone()));
    match agent {
        Some(a) => nova_kit::catalog::Provider::parse(&a).map(data::brand_of).unwrap_or("more"),
        None => data::model_brand(label),
    }
}

/// The workspace a slug names: Main, one of the list, else the current one (the sample's Harbor, or the person's
/// first workspace; Main when there is none).
fn chosen(arg: &str, cx: &mut App) -> (SharedString, SharedString) {
    let all = ui(cx).workspaces();
    if arg == MAIN {
        return (MAIN.into(), "Main".into());
    }
    let fallback = if ui(cx).real.is_some() { all.first().map(|w| w.id.to_string()) } else { Some(CURRENT.to_string()) };
    let id = all.iter().find(|w| w.id.as_ref() == arg).map(|w| w.id.to_string()).or(fallback);
    match id.and_then(|id| all.iter().find(|w| w.id.as_ref() == id).cloned()) {
        Some(w) => (w.id, w.name),
        None => (MAIN.into(), "Main".into()),
    }
}

/// The tools a workspace switches: the person's connectors, or the sample's four.
fn tools(cx: &mut App) -> Vec<(SharedString, SharedString, SharedString)> {
    match ui(cx).real.as_ref() {
        Some(r) => r.lists.tools.iter().map(|c| (format!("tool.{}", c.id).into(), c.name.clone(), c.brand.clone())).collect(),
        None => data::WORKSPACE_TOOLS.iter().map(|(k, n, b)| ((*k).into(), (*n).into(), (*b).into())).collect(),
    }
}

/// Workspace `ws`'s project folders as (folder, name, removed): the store's links then what Remove took out, or the
/// sample's.
pub fn projects(ws: &str, cx: &mut App) -> Vec<(SharedString, SharedString, bool)> {
    let rows = ui(cx).real.as_ref().map(|r| r.api.projects_list().unwrap_or_default());
    projects_with(ws, rows.as_deref(), cx)
}

fn projects_with(ws: &str, rows: Option<&[ProjectRow]>, cx: &mut App) -> Vec<(SharedString, SharedString, bool)> {
    let folder = |p: &str| p.replace('\\', "/").rsplit('/').next().unwrap_or(p).to_string();
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return ui(cx).ws_projects.iter().map(|(p, gone)| (p.clone(), folder(p).into(), *gone)).collect();
    };
    let rows = rows.unwrap_or(&[]);
    let name = |p: &str| rows.iter().find(|r| r.path == p).map(|r| r.name.clone()).unwrap_or_else(|| folder(p));
    let linked = api.workspaces_list(None).unwrap_or_default().into_iter().find(|w| w.id == ws).map(|w| w.projects).unwrap_or_default();
    let gone = workspace::removed(&api, ws).into_iter().filter(|p| !linked.contains(p)).map(|p| (p, true));
    linked.clone().into_iter().map(|p| (p, false)).chain(gone).map(|(p, g)| (name(&p).into(), p, g)).map(|(n, p, g): (SharedString, String, bool)| (p.into(), n, g)).collect()
}

/// Remove (`back` false) or Add back folder `path` of workspace `ws`.
fn relink(ws: SharedString, path: SharedString, back: bool, w: &mut Window, cx: &mut App) {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return update(w, cx, |s| s.ws_projects.iter_mut().filter(|(p, _)| *p == path).for_each(|x| x.1 = !back));
    };
    if let Err(e) = workspace::set_linked(&api, &ws, &path, back) {
        overlays::toast(Toast::error(e), cx);
    }
    update(w, cx, |s| s.reload());
}

thread_local! {
    /// Where Add project was drawn, for the menu it opens.
    static ADD_SLOT: overlays::AnchorSlot = overlays::AnchorSlot::new();
    /// Where the first project row was drawn (scene 604s opens its right-click menu there).
    static FIRST_SLOT: overlays::AnchorSlot = overlays::AnchorSlot::new();
}

/// Add project's menu (plan section 16, Q2): a folder you have, a repository cloned, or a new project. Each lands in
/// workspace `ws` with its icon and colour picker open, the way a chosen folder does.
fn add_menu(ws: SharedString, window: &mut Window, cx: &mut App) {
    match ADD_SLOT.with(|s| s.rect(cx)) {
        Some(anchor) => add_menu_at(ws, anchor, window, cx),
        None => add_project(ws, cx),
    }
}

fn add_menu_at(ws: SharedString, anchor: overlays::Rect, window: &mut Window, cx: &mut App) {
    let made = |id: &'static str, way: project_new::Way, ws: SharedString| {
        MenuEntry::Item(MenuItem::new(id, Lead::Icon(way.glyph()), way.title()).on_select(move |w, cx| {
            let ws = ws.clone();
            project_new::open(way, anchor, move |path, _, cx| link_added(&ws, vec![std::path::PathBuf::from(path)], cx), w, cx);
        }))
    };
    let folder = ws.clone();
    let entries = vec![
        MenuEntry::Item(MenuItem::new("folder", Lead::Icon("folder-open"), "Choose a folder").on_select(move |_, cx| add_project(folder.clone(), cx))),
        made("clone", project_new::Way::Clone, ws.clone()),
        made("create", project_new::Way::Create, ws),
    ];
    // The one anchor drops a menu flush with its anchor's end; an anchor the menu's own width at the row's start drops
    // it flush with the row's start, under "+ Add project".
    let at = overlays::Rect { w: ADD_MENU_W.min(anchor.w), ..anchor };
    overlays::open_menu("ws-add-menu", at, overlays::Placement::MENU, ADD_MENU_W, entries, None, None, window, cx);
}

thread_local! {
    /// An Add project stage has its opening queued (one at a time).
    static STAGE_QUEUED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Opens what an Add project stage shows once the page has drawn (the menu anchors to the row it drew), and only while
/// it is not already open. The check runs after the frame: the page draws inside the overlay layer (Settings is a
/// sheet), which cannot be read while it draws.
fn stage_add(stage: &str, ws: &SharedString, window: &mut Window, cx: &mut App) {
    if STAGE_QUEUED.with(|q| q.replace(true)) {
        return;
    }
    let (stage, ws) = (stage.to_string(), ws.clone());
    window.defer(cx, move |w, cx| {
        STAGE_QUEUED.with(|q| q.set(false));
        let id = match stage.as_str() {
            "add" => "ws-add-menu",
            "menu" => PROJECT_MENU,
            _ => project_new::ID,
        };
        if overlays::is_open(id, cx) {
            return;
        }
        // The row has not drawn yet (the sheet is still coming in): draw again and try then.
        let slot = if stage == "menu" { &FIRST_SLOT } else { &ADD_SLOT };
        let Some(anchor) = slot.with(|s| s.rect(cx)) else { return w.refresh() };
        match stage.as_str() {
            "add" => add_menu_at(ws, anchor, w, cx),
            // 604s: the first project's right-click, the pointer a third of the way along its row.
            "menu" => {
                let path = projects(&ws, cx).into_iter().find(|p| !p.2).map(|p| p.0).unwrap_or_default();
                // The layer sits on the window, so its CSS px are window px over the zoom (stages' `at`).
                let z = nova_kit::units::zoom();
                let at = gpui::point(gpui::px((anchor.x + anchor.w / 3.) * z), gpui::px((anchor.y + anchor.h / 2.) * z));
                project_menu(ws, path, false, at, w, cx)
            }
            way => {
                let (way, typed) = if way == "clone" { (project_new::Way::Clone, "acme/website") } else { (project_new::Way::Create, "Field notes") };
                let sheet = project_new::open_in(way, std::path::PathBuf::from("~/Code"), anchor, |_, _, _| {}, w, cx);
                let field = sheet.read(cx).field.clone();
                field.update(cx, |f, cx| f.set_text(typed, cx));
            }
        }
        w.refresh();
    });
}

/// The Add project menu's width: room for "Clone a repository" beside its glyph.
const ADD_MENU_W: f32 = 240.;

/// Add project: the OS folder picker (one or several), each folder linked into workspace `ws`.
fn add_project(ws: SharedString, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Add".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        cx.update(|cx| link_added(&ws, paths, cx));
    })
    .detach();
}

/// The folders Add project chose, linked into workspace `ws`; the last one added opens its icon and colour picker
/// under its row (plan section 14, P4: adding a project offers its look).
fn link_added(ws: &str, paths: Vec<std::path::PathBuf>, cx: &mut App) {
    let api = ui(cx).real.as_ref().map(|r| r.api.clone());
    let mut last = None;
    for p in paths {
        let Some(api) = &api else {
            let path: SharedString = p.display().to_string().into();
            cx.global_mut::<super::state::Ui>().ws_projects.push((path.clone(), false));
            last = Some(path);
            continue;
        };
        match workspace::add_folder(api, ws, &p) {
            Ok(()) => last = Some(p.to_string_lossy().into_owned().into()),
            Err(e) => overlays::toast(Toast::error(e), cx),
        }
    }
    let ui = cx.global_mut::<super::state::Ui>();
    ui.ws_look = last.or(ui.ws_look.take());
    ui.reload();
    cx.refresh_windows();
}

/// The picker's tiles (the row's 18 grown so a glyph reads), the ring that marks the chosen one with the room inside
/// it, and the room between options.
const LOOK_TILE: f32 = 24.0;
const LOOK_RING: f32 = 2.0;
const LOOK_GAP: f32 = nova_kit::units::sp_2;
/// A project row's tile, the sidebar's, and where it starts.
const ROW_TILE: f32 = 18.0;
const ROW_TILE_X: f32 = 1.0 - (ROW_TILE - 16.0) / 2.0;

/// Plan section 14, P4: folder `path`'s look: the store's for a person's project (`rows`), the sample's pick, else the
/// default from its name.
fn look_of(path: &str, name: &str, rows: Option<&[ProjectRow]>, cx: &mut App) -> ProjectLook {
    let default = || ProjectLook { glyph: None, letters: project_look::letters(name), color: project_look::default_color(name).into(), plain: false };
    match rows {
        Some(rows) => rows.iter().find(|r| r.path == path).map(project_look::look).unwrap_or_else(default),
        None => ui(cx)
            .ws_looks
            .iter()
            .find(|l| l.0.as_ref() == path)
            .map(|l| ProjectLook { glyph: l.1.map(Into::into), letters: project_look::letters(name), color: l.2.into(), plain: l.3 })
            .unwrap_or_else(default),
    }
}

/// Keeps `glyph` (`None`: the letters), `color` and the style (`plain`: no fill) as folder `path`'s look, then redraws
/// the page and the sidebar, whose coding threads in that project wear it.
fn set_look(path: SharedString, glyph: Option<&'static str>, color: &'static str, plain: bool, w: &mut Window, cx: &mut App) {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return update(w, cx, |s| {
            s.ws_looks.retain(|l| l.0 != path);
            s.ws_looks.push((path, glyph, color, plain));
        });
    };
    let id = api.projects_list().unwrap_or_default().into_iter().find(|r| r.path == path.as_ref()).map(|r| r.id);
    let kept = id.ok_or_else(|| format!("{path} is not a project")).and_then(|id| {
        api.project_set_look(id.clone(), glyph.map(Into::into), Some(color.into()))?;
        api.project_set_style(id, plain)
    });
    if let Err(e) = kept {
        overlays::toast(Toast::error(e), cx);
    }
    workspace::reload_sidebar(w, cx);
    w.refresh();
}

/// One option of the picker: the tile it makes, ringed when it is the chosen one.
fn look_option(sel: String, tile: &ProjectTile, chosen: bool, tip: SharedString, cx: &App, on: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let t = cx.theme().clone();
    let face = nova_kit::project_tile::tile(format!("{sel}-tile"), tile, LOOK_TILE);
    let ring = if chosen { t.text1 } else { gpui::transparent_black() };
    div()
        .debug_selector({
            let sel = sel.clone();
            move || sel
        })
        .id(ElementId::Name(sel.into()))
        .flex_none()
        .p(u(LOOK_RING))
        .border_2()
        .border_color(ring)
        .rounded(u(LOOK_TILE * TILE_CORNER + LOOK_RING * 2.))
        .cursor_pointer()
        .tooltip(Tooltip::text(tip))
        .on_click(move |_, w, cx| on(w, cx))
        .child(face)
}

/// "globe" as "Globe".
fn titled(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect::<String>().replace('-', " ")).unwrap_or_default()
}

/// Plan section 14, P4 (people choose an icon and a colour when adding a project folder or GitHub repo, as T3 Code
/// does): under a project's row, its icon (its letters, or one of the sixteen glyphs),
/// its colour (one of the eight) and its style (filled, or plain on no fill), each option drawn as the tile it makes; a
/// press keeps it at once, Done closes.
fn look_picker(path: &SharedString, look: &ProjectLook, cx: &App) -> Div {
    let glyph: Option<&'static str> = PROJECT_GLYPHS.iter().copied().find(|g| Some(*g) == look.glyph.as_deref());
    let color: &'static str = PROJECT_COLORS.iter().map(|c| c.0).find(|c| *c == look.color).unwrap_or(PROJECT_COLORS[0].0);
    let plain = look.plain;
    let with = |g: Option<&'static str>, c: &'static str, plain: bool| crate::project::tile(&ProjectLook { glyph: g.map(Into::into), letters: look.letters.clone(), color: c.into(), plain });
    let glyphs = std::iter::once(None).chain(PROJECT_GLYPHS.iter().copied().map(Some)).map(|g| {
        let p = path.clone();
        let tip: SharedString = g.map(titled).unwrap_or_else(|| "Letters".into()).into();
        look_option(format!("ws-look-glyph-{}", g.unwrap_or("letters")), &with(g, color, plain), g == glyph, tip, cx, move |w, cx| set_look(p.clone(), g, color, plain, w, cx))
    });
    let colors = PROJECT_COLORS.iter().map(|c| c.0).map(|c| {
        let p = path.clone();
        look_option(format!("ws-look-color-{c}"), &with(glyph, c, plain), c == color, titled(c).into(), cx, move |w, cx| set_look(p.clone(), glyph, c, plain, w, cx))
    });
    // A coloured background is optional: Filled, or Plain (the glyph in the colour).
    let styles = [(false, "filled", "Filled"), (true, "plain", "Plain, no background")].map(|(on, key, tip)| {
        let p = path.clone();
        look_option(format!("ws-look-style-{key}"), &with(glyph, color, on), on == plain, tip.into(), cx, move |w, cx| set_look(p.clone(), glyph, color, on, w, cx))
    });
    let done = Button::quiet_text("ws-look-done", "Done").on_click(|_, w, cx| update(w, cx, |s| s.ws_look = None));
    let line = |name: &'static str, options: Vec<gpui::AnyElement>, end: Option<AnyElement>| {
        div()
            .flex()
            .flex_col()
            .gap(u(nova_kit::units::sp_3))
            .child(div().flex().items_center().justify_between().child(meta(name, cx)).children(end))
            .child(div().flex().flex_wrap().gap(u(LOOK_GAP)).children(options))
    };
    div()
        .debug_selector(|| "ws-look".into())
        .pl(u(super::ui::TABLE_TITLE_X))
        .pt(u(nova_kit::units::sp_2))
        .pb(u(nova_kit::units::sp_8))
        .flex()
        .flex_col()
        .gap(u(nova_kit::units::sp_6))
        .child(line("Icon", glyphs.map(IntoElement::into_any_element).collect(), Some(div().debug_selector(|| "ws-look-done".into()).child(done).into_any_element())))
        .child(line("Colour", colors.map(IntoElement::into_any_element).collect(), None))
        .child(line("Style", styles.into_iter().map(IntoElement::into_any_element).collect(), None))
}

/// T5 (where a project is added, and how a removed one comes back): the workspace's folders with Add project and
/// Remove, and under them the removed ones with Add back.
///
/// A table, not a card of pills: the folders flush on the page with a hairline under
/// each, Remove as quiet text, and "+ Add project" as the list's last line.
fn projects_card(ws: &SharedString, window: &mut Window, cx: &mut App) -> Div {
    let rows: Option<Vec<ProjectRow>> = ui(cx).real.as_ref().map(|r| r.api.projects_list().unwrap_or_default());
    let all = projects_with(ws, rows.as_deref(), cx);
    // While the page asks about deleting `ws`, its actions sit out (604x).
    let asking = matches!(edit(cx), Edit::Deleting(ref i) | Edit::Refused(ref i, _) if i == ws);
    let add = (!asking).then(|| {
        let ws = ws.clone();
        // Plan section 16, Q2: Add project opens three ways in, after T3 Code's: a folder, a clone, a new project.
        let row = super::ui::add_row("ws-add-project", "Add project", move |_, w, cx| add_menu(ws.clone(), w, cx), window, cx);
        div().relative().child(row).child(ADD_SLOT.with(|s| s.probe()))
    });
    let mut card = super::ui::table("Projects", cx);
    let mut gone = super::ui::table("Removed", cx);
    let open = ui(cx).ws_look.clone();
    let (n, m) = (all.iter().filter(|p| !p.2).count(), all.iter().filter(|p| p.2).count());
    let (mut i, mut j) = (0, 0);
    for (path, name, removed) in all {
        let k = if removed { j } else { i };
        let (ws, p, ws_menu) = (ws.clone(), path.clone(), ws.clone());
        // A table: the folder is its own column, cut to the room left of Remove (604m: a fixed cell once ran over the
        // Remove button). Only a detail too narrow for the column carries it under the name.
        // Plan section 14, P4: the row leads with the project's tile, the one its coding threads wear; pressing it opens
        // the picker under the row.
        let look = look_of(&path, &name, rows.as_deref(), cx);
        let tsel = format!("ws-project-{}-{k}-tile", removed as u8);
        let face = nova_kit::project_tile::tile(tsel.clone(), &crate::project::tile(&look), ROW_TILE);
        let picking = !removed && !asking && open.as_ref() == Some(&path);
        let lead = if removed || asking {
            face.into_any_element()
        } else {
            let p = path.clone();
            let press = format!("{tsel}-press");
            div()
                .debug_selector({
                    let press = press.clone();
                    move || press
                })
                .id(ElementId::Name(press.into()))
                .cursor_pointer()
                .tooltip(Tooltip::text("Change icon and colour"))
                .on_click(move |_, w, cx| update(w, cx, |s| s.ws_look = if s.ws_look.as_ref() == Some(&p) { None } else { Some(p.clone()) }))
                .child(face)
                .into_any_element()
        };
        let mut r = row(ElementId::Name(format!("ws-project-{}-{k}", removed as u8).into()), name).flush()
            .flush()
            // The 18 tile starts one before the 16 glyphs' column so its middle is theirs (the plus of Add project).
            .lead(lead, ROW_TILE_X, super::ui::TABLE_TITLE_X)
            .role(Role::BODY);
        let room = detail_w() - PATH_X - ACTION_ROOM;
        if room >= PATH_MIN {
            let cell = format!("ws-project-{}-{k}-path", removed as u8);
            r = r.col(PATH_X, nova_kit::typeface::clip_line(meta(path.clone(), cx), room).debug_selector(move || cell));
        } else {
            r = r.sub(path.clone());
        }
        // While the page asks about deleting `ws`, its project actions sit out too (604x).
        if !asking {
            let sel = format!("ws-{}-{k}", if removed { "add-back" } else { "remove" });
            let act = Button::quiet_text(ElementId::Name(sel.clone().into()), if removed { "Add back" } else { "Remove" }).on_click(move |_, w, cx| relink(ws.clone(), p.clone(), removed, w, cx));
            r = r.right(div().debug_selector(move || sel).child(act));
        }
        // Right-click offers what T3 Code's does: the row's own menu, unless the page is asking.
        let held = |r: super::ui::Row| {
            let (ws, p) = (ws_menu.clone(), path.clone());
            div()
                .id(ElementId::Name(format!("ws-project-{}-{k}-menu", removed as u8).into()))
                .relative()
                .when(!asking, |d| d.on_context_menu(move |at, w, cx| project_menu(ws.clone(), p.clone(), removed, at, w, cx)))
                .child(r)
                .when(!removed && k == 0, |d| d.child(FIRST_SLOT.with(|s| s.probe())))
        };
        if removed {
            j += 1;
            gone = gone.child(held(r.last(j == m)));
        } else {
            i += 1;
            card = card.child(held(r.last(i == n && !picking)));
            if picking {
                card = card.child(look_picker(&path, &look, cx));
            }
        }
    }
    div().flex().flex_col().child(card.children(add)).when(m > 0, |d| d.child(div().mt(u(16.)).child(gone)))
}

/// The word for the file manager the OS calls it by.
fn file_manager() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in folder"
    }
}

/// A project row's right-click menu (after T3 Code's): its icon and colour, Copy path, the folder in the
/// file manager, and Remove (Add back on a removed one).
fn project_menu(ws: SharedString, path: SharedString, removed: bool, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let mut entries = Vec::new();
    if !removed {
        let p = path.clone();
        entries.push(MenuEntry::Item(MenuItem::new("look", Lead::Icon("image"), "Change icon and colour").on_select(move |w, cx| update(w, cx, |s| s.ws_look = Some(p.clone())))));
    }
    {
        let p = path.clone();
        entries.push(MenuEntry::Item(MenuItem::new("copy-path", Lead::Icon("copy"), "Copy path").on_select(move |_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(p.to_string()));
            overlays::toast(Toast::done("Copied the folder path"), cx);
        })));
    }
    {
        let p = path.clone();
        entries.push(MenuEntry::Item(MenuItem::new("reveal", Lead::Icon("folder-open"), file_manager()).on_select(move |_, cx| cx.reveal_path(std::path::Path::new(p.as_ref())))));
    }
    entries.push(MenuEntry::Divider);
    let (glyph, word) = if removed { ("undo", "Add back") } else { ("trash", "Remove") };
    entries.push(MenuEntry::Item(MenuItem::new("relink", Lead::Icon(glyph), word).on_select(move |w, cx| relink(ws.clone(), path.clone(), removed, w, cx))));
    overlays::context::open_at(PROJECT_MENU, at, 240., entries, window, cx);
}

/// The id of a project row's right-click menu.
pub const PROJECT_MENU: &str = "ws-project-menu";

/// A project row's folder column: where it starts, the room kept for Remove after it, and the least room that is still
/// a column (under it the folder goes under the name).
const PATH_X: f32 = 200.0;
const ACTION_ROOM: f32 = 88.0;
const PATH_MIN: f32 = 120.0;

/// The detail's width: the page column, less the workspace list and its gap when the list sits beside it.
fn detail_w() -> f32 {
    let w = super::column_w();
    if w >= LIST_STACKS {
        w - LIST_W - LIST_GAP
    } else {
        w
    }
}

/// The last line of a workspace's Connected tools: it opens the Tools page, where any tool connects.
pub const CONNECT_TOOL: &str = "Connect a tool";

/// The width under which the list stacks above the detail instead of sitting beside it (604l/n/m):
/// a side list leaves the detail too little room for a settings row.
pub const LIST_STACKS: f32 = 640.0;
/// The workspace list's width beside the detail, and the gap between them.
const LIST_W: f32 = 220.0;
const LIST_GAP: f32 = 16.0;

pub fn page(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // `<id>:delete` stages the page's ask (scene 604x).
    // `<id>:look` opens the first project's icon and colour picker (scene 604k).
    let (arg, stage) = arg.split_once(':').unwrap_or((arg, ""));
    let (ws, name) = chosen(arg, cx);
    // Staged once: a refusal is an answer too, so a workspace that cannot go (the only one) does not stage the ask again
    // on every draw (start_delete refreshes the windows; staging it each render redrew forever at 100% CPU).
    if stage == "delete" && !matches!(edit(cx), Edit::Deleting(ref i) | Edit::Refused(ref i, _) if i == &ws) {
        start_delete(&ws, cx);
    }
    // `<id>:add`, `<id>:clone` and `<id>:create` open Add project's menu and its two cards (scenes 604p, 604q, 604r).
    // Not while the page asks about deleting `ws`: the ask sets the rows they hang from aside, and waiting for a row that
    // is not drawn asked for a frame every frame, forever.
    let asking = matches!(edit(cx), Edit::Deleting(ref i) | Edit::Refused(ref i, _) if i == &ws);
    if matches!(stage, "add" | "clone" | "create" | "menu") && !asking {
        stage_add(stage, &ws, window, cx);
    }
    // `<id>:rules-auto` and `<id>:rules-ask` put the sample's workspace on Auto or Ask first for its Rules card (604w, 604y).
    if let Some(cap) = match stage { "rules-auto" => Some(Mode::Auto), "rules-ask" => Some(Mode::Ask), _ => None } {
        super::workspace_rules::stage(&ws, cap, cx);
    }
    if stage == "look" && ui(cx).ws_look.is_none() {
        let first = projects(&ws, cx).into_iter().find(|p| !p.2).map(|p| p.0);
        cx.global_mut::<super::state::Ui>().ws_look = first;
    }
    // `<id>:plain`: the same picker with the first project worn plain, a globe in sky on no fill (scene 604u).
    if stage == "plain" && ui(cx).ws_look.is_none() {
        let first = projects(&ws, cx).into_iter().find(|p| !p.2).map(|p| p.0);
        let s = cx.global_mut::<super::state::Ui>();
        s.ws_looks.extend(first.clone().map(|p| (p, Some("globe"), "sky", true)));
        s.ws_look = first;
    }
    let name_shown = name.clone();
    let is_main = ws == MAIN;
    let overrides = ui(cx).store.override_count(&ws);
    // While the page asks about deleting `ws` (`asking`), the pane's other actions sit out (604x).
    let head = div()
        .h(u(32.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(10.))
                .min_w_0()
                .child(label(name, Role::PILOT_TITLE, t.text1))
                .when(is_main, |d| d.child(meta(format!("Applies to every workspace on {}", crate::pages::home::platform::this_device_lower()), cx)))
                .when(!is_main && overrides > 0, |d| d.child(meta(if overrides == 1 { "1 override".to_string() } else { format!("{overrides} overrides") }, cx))),
        )
        .when(!is_main && !asking, |d| {
            let ws = ws.clone();
            d.child(div().debug_selector(|| "reset-to-main".into()).child(Button::setting("reset-to-main", "Reset to Main", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, w, cx| reset_workspace(&ws, w, cx))))
        });

    let mut settings = open_section(if is_main { "Defaults" } else { "Settings" }, None, cx);
    let keys: Vec<_> = data::WORKSPACE_KEYS.iter().collect();
    let n = keys.len();
    for (i, (key, text, _)) in keys.into_iter().enumerate() {
        // A workspace's own Permissions only narrow Main's (`workspace_rules`).
        if !is_main && *key == "permission" {
            settings = settings.child(super::workspace_rules::permission_row(&ws, text, i + 1 == n, cx));
            continue;
        }
        let value = ui(cx).store.get(&ws, key).text();
        let mut c = setting(ws.clone(), *key, cx);
        if let Some(l) = lead_for(key, &value, cx) {
            c = c.lead(l);
        }
        let mut r = row(ElementId::Name(format!("ws-{key}").into()), *text).flush().role(Role::BODY).last(i + 1 == n);
        if !is_main {
            if let Some(tag) = source_tag(ws.clone(), *key, cx) {
                r = r.right(tag);
            }
        }
        settings = settings.child(r.right(c));
    }

    // More tools than these four can connect, and that must be straightforward: the same table as Projects, and its
    // last line connects another tool on the Tools page.
    let mut tools_card = super::ui::table("Connected tools", cx);
    let list = tools(cx);
    for (key, text, b) in list.into_iter() {
        let mut r = row(ElementId::Name(format!("ws-{key}").into()), text).flush().lead(brand(&b, 16., cx), 0., super::ui::TABLE_TITLE_X).role(Role::BODY);
        if !is_main {
            if let Some(tag) = source_tag(ws.clone(), key.clone(), cx) {
                r = r.right(tag);
            }
        }
        tools_card = tools_card.child(r.right(switch(ws.clone(), key, cx)));
    }
    tools_card = tools_card.child(super::ui::add_row("ws-connect-tool", CONNECT_TOOL, super::go("tools"), window, cx));

    // The guardrails are one global set: Main draws them under its Defaults, as it draws Permissions, unless every
    // Pilot is on Full access, where they never apply.
    let guards = (is_main && super::guardrails::shown(cx)).then(|| super::guardrails::card(cx));
    let right = div()
        .debug_selector(|| "ws-detail".into())
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(head)
        .children(delete_card(&ws, &name_shown, window, cx))
        .when(!is_main, |d| d.child(div().mt(u(14.)).child(projects_card(&ws, window, cx))))
        .child(div().mt(u(if is_main { 12. } else { 16. })).child(settings))
        .when(!is_main, |d| d.child(div().mt(u(16.)).child(super::workspace_rules::card(&ws, cx))))
        .children(guards.map(|g| div().mt(u(16.)).child(g)))
        .child(div().mt(u(16.)).child(tools_card))
        .when(!is_main, |d| d.child(div().mt(u(16.)).child(super::limits::limits_section(&ws, &name_shown, window, cx))));
    let wide = super::column_w() >= LIST_STACKS;
    let body = if wide {
        div().flex().items_start().gap(u(LIST_GAP)).child(workspace_list(&ws, true, window, cx)).child(right)
    } else {
        div().flex().flex_col().gap(u(LIST_GAP)).child(workspace_list(&ws, false, window, cx)).child(right)
    };
    column("Workspaces", None, cx).child(super::ui::lead(body))
}

/// The reviewer's cases for PR 1067 (kept beside the other tests; they reach the page's private parts).
#[cfg(test)]
#[path = "../../../tests/workspaces_page/edit_cases.rs"]
mod edit_cases;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_shell::{Chrome, Route};

    /// The app on a temp store, Settings > Workspaces open, with `names` made by `me`; their ids in order.
    fn on_store<'a>(cx: &'a mut TestAppContext, tag: &str, names: &[&str]) -> (&'a mut VisualTestContext, Vec<String>) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp(tag);
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        vcx.run_until_parked();
        let ids = vcx.update(|_, cx| {
            let api = nova_data::api(cx).expect("the temp store");
            let ids = names.iter().map(|n| api.workspaces_create((*n).into(), "me".into()).expect("made").id).collect();
            cx.global_mut::<super::super::state::Ui>().reload();
            cx.refresh_windows();
            ids
        });
        vcx.run_until_parked();
        (vcx, ids)
    }

    /// The Join row's sentence, beside the detail at a wide window, ends inside the list column (it wraps there),
    /// so it never runs under the detail pane.
    #[gpui::test]
    fn the_join_rows_sentence_stays_inside_the_list_column(cx: &mut TestAppContext) {
        let (vcx, _) = on_store(cx, "ws-join-wrap", &["Studio"]);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let list = vcx.debug_bounds("ws-list").expect("the list draws");
        let text = vcx.debug_bounds("ws-join-text").expect("the Join row's sentence draws");
        assert!(vcx.debug_bounds("ws-detail").is_some_and(|d| d.left() > list.right()), "control: the detail is beside the list");
        assert!(text.right() <= list.right(), "{text:?} runs past the list {list:?}");
    }

    fn names(vcx: &mut VisualTestContext) -> Vec<String> {
        vcx.update(|_, cx| nova_data::api(cx).unwrap().workspaces_list(None).unwrap().into_iter().map(|w| w.name).collect())
    }

    fn click(vcx: &mut VisualTestContext, sel: &'static str) {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), Modifiers::none());
        vcx.run_until_parked();
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    /// A staged `:add` while the page asks about deleting the same workspace: the ask sets Add project aside, so the
    /// stage had no row to hang its menu from and asked for another frame every frame, redrawing forever at 100% CPU
    /// (menu_anchor's shards met it, `harbor:delete` then `harbor:add`, Nov 23 2026). A hang fails the test after 30 s.
    #[gpui::test]
    fn a_staged_add_under_the_delete_ask_comes_to_rest(cx: &mut TestAppContext) {
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watch = done.clone();
        std::thread::spawn(move || {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while std::time::Instant::now() < end {
                if watch.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            eprintln!("a staged :add under the delete ask still redraws after 30 s");
            std::process::exit(101);
        });
        cx.update(nova_kit::theme::init);
        let page = |stage: &str| Route::SettingsPage(format!("workspaces/{}:{stage}", data::CURRENT).into());
        let (nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(page("delete"), Chrome::Mac));
        vcx.run_until_parked();
        assert!(matches!(vcx.update(|_, cx| edit(cx)), Edit::Deleting(_) | Edit::Refused(..)), "control: the ask is up");
        nova.update(vcx, |n, cx| {
            n.route = page("add");
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| overlays::is_open("ws-add-menu", cx)), "Add project's menu waits for the ask to close");
        done.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The Settings sheet (the gear from any page, route unchanged) on Workspaces: Delete's ask stays up across frames.
    /// Nova's frame closed any edit off the Workspaces route without looking at the sheet, so the ask was reset on the
    /// next frame, and the staged `:delete` route (604x) restaged it on every draw, redrawing forever at 100% CPU.
    #[gpui::test]
    fn deletes_ask_in_the_settings_sheet_stays_up_across_frames(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("ws-sheet-delete");
        cx.update(|cx| nova_data::install(booted, cx));
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Home, Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        vcx.run_until_parked();
        let ids: Vec<String> = vcx.update(|_, cx| {
            let made = nova_data::api(cx).expect("the temp store").workspaces_create("Studio".into(), "me".into()).expect("made").id;
            cx.global_mut::<super::super::state::Ui>().reload();
            vec![made]
        });
        vcx.run_until_parked();
        let page = Route::SettingsPage(format!("workspaces/{}", ids[0]).into());
        vcx.update(|w, cx| nova.update(cx, |n, cx| n.go_to(page, w, cx)));
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), Route::Home, "control: the page opened in the sheet");
        let id = ids[0].clone();
        vcx.update(|_, cx| start_delete(&id, cx));
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        }
        assert!(
            matches!(vcx.update(|_, cx| edit(cx)), Edit::Deleting(ref i) if i.as_ref() == ids[0]),
            "the ask is still up after three frames"
        );
    }

    /// The workspace controls: Main's page holds the guardrails ("Ask before") beside Permissions and the spend
    /// limit; a switch saves the store's set, the same one Needs you's Controls card edits. Another workspace draws none.
    /// While every Pilot is on Full access (a fresh profile), which never asks, Main draws none either.
    #[gpui::test]
    fn mains_settings_hold_the_guardrails_and_a_switch_saves_them(cx: &mut TestAppContext) {
        let (vcx, ids) = on_store(cx, "ws-guardrails", &["Studio"]);
        let asked = |vcx: &mut VisualTestContext| -> Vec<String> {
            vcx.update(|_, cx| nova_data::api(cx).unwrap().home_call("guardrails_get", serde_json::json!({})).unwrap()["ask_before"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(String::from)).collect())
        };
        vcx.update(|w, cx| super::super::navigate(Route::SettingsPage(format!("workspaces/{MAIN}").into()), w, cx));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("ws-detail").is_some() && vcx.debug_bounds("ws-guardrails").is_none(), "Full access: no guardrails");
        vcx.update(|_, cx| {
            let api = nova_data::api(cx).unwrap();
            let mut d = api.pilot_defaults_get().unwrap();
            d.permission = Some(nova_data::sequence_core::pilots::Permission::AskFirst);
            api.pilot_defaults_set(&d).unwrap();
        });
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        assert!(vcx.debug_bounds("ws-guardrails").is_some(), "Main draws the guardrails");
        assert!(!asked(vcx).contains(&"spend".to_string()), "control: spending does not ask yet");
        click(vcx, "ws-guardrail-1");
        assert!(asked(vcx).contains(&"spend".to_string()), "the switch saves the store's set");
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        click(vcx, "ws-guardrail-1");
        assert!(!asked(vcx).contains(&"spend".to_string()), "a second press takes it back");
        vcx.update(|w, cx| super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[0]).into()), w, cx));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("ws-detail").is_some(), "control: Studio's page is drawn");
        assert!(vcx.debug_bounds("ws-guardrails").is_none(), "another workspace draws no guardrails");
    }

    /// Right-click offers what T3 Code's does: a project row's right-click opens its own menu: icon and
    /// colour, Copy path, the folder in the file manager, Remove. Copy path fills the clipboard, Remove moves the row to
    /// Removed, and the removed row's menu offers Add back, which brings it back.
    #[gpui::test]
    fn a_project_rows_right_click_copies_its_path_and_removes_and_adds_it_back(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let first = vcx.update(|_, cx| ui(cx).ws_projects.first().map(|(p, _)| p.to_string())).expect("a sample project");
        let right = |vcx: &mut VisualTestContext, sel: &str| {
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let p = vcx.debug_bounds(leak(sel.to_string())).unwrap_or_else(|| panic!("{sel} is drawn")).center();
            vcx.simulate_mouse_down(p, gpui::MouseButton::Right, Modifiers::none());
            vcx.simulate_mouse_up(p, gpui::MouseButton::Right, Modifiers::none());
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        let settle = |vcx: &mut VisualTestContext| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            vcx.run_until_parked();
        };
        right(vcx, "ws-project-0-0");
        assert_eq!(vcx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some(PROJECT_MENU));
        let ys: Vec<f32> = ["look", "copy-path", "reveal", "relink"].iter().map(|i| f32::from(vcx.debug_bounds(leak(format!("{PROJECT_MENU}-{i}"))).unwrap_or_else(|| panic!("{i} is offered")).top())).collect();
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "icon, copy, file manager, then Remove: {ys:?}");
        click(vcx, leak(format!("{PROJECT_MENU}-copy-path")));
        assert_eq!(vcx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())), Some(first.clone()), "Copy path puts the folder on the clipboard");
        settle(vcx);
        right(vcx, "ws-project-0-0");
        click(vcx, leak(format!("{PROJECT_MENU}-relink")));
        assert!(vcx.update(|_, cx| ui(cx).ws_projects.iter().any(|(p, gone)| p.as_ref() == first && *gone)), "Remove took it out");
        settle(vcx);
        right(vcx, "ws-project-1-0");
        assert!(vcx.debug_bounds(leak(format!("{PROJECT_MENU}-look"))).is_none(), "a removed project has no icon to change");
        let word = vcx.update(|_, cx| overlays::open_id(cx).is_some());
        assert!(word, "the removed row has its menu");
        click(vcx, leak(format!("{PROJECT_MENU}-relink")));
        assert!(vcx.update(|_, cx| ui(cx).ws_projects.iter().any(|(p, gone)| p.as_ref() == first && !*gone)), "Add back brought it back");
    }

    /// A workspace's Projects and Connected tools are tables, not cards of pills: rows
    /// flush on the page with a hairline under each, no card behind them, Remove as quiet text on the table's right
    /// edge, the folder in its own column, and each list's last line a plus and its words that adds one. "+ Connect a
    /// tool" opens the Tools page, where more than the four shown connect.
    #[gpui::test]
    fn projects_and_connected_tools_are_tables_that_end_in_an_add(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        // Tall enough for the Rules card and its sentence above Connected tools, so the click lands in the window.
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1700.)));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let at = |vcx: &mut VisualTestContext, sel: &str| vcx.debug_bounds(leak(sel.to_string())).unwrap_or_else(|| panic!("{sel} is drawn"));
        for title in ["Projects", "Connected tools"] {
            assert!(vcx.debug_bounds(leak(format!("section-card-{title}"))).is_none(), "{title} has no card behind it");
            assert!(vcx.debug_bounds(leak(format!("table-{title}"))).is_some(), "{title} is a table");
        }
        // Contract change (open rows with hairlines, not cards): the fixed settings are open rows too.
        assert!(vcx.debug_bounds("section-card-Settings").is_none() && vcx.debug_bounds("table-Settings").is_some(), "the settings are open rows too");
        let table = at(vcx, "table-Projects");
        let top = at(vcx, "table-Projects-top");
        let (p0, p1) = (at(vcx, "ws-project-0-0"), at(vcx, "ws-project-0-1"));
        // Contract change (Reason's settings, matched thing for thing): the rows sit in the
        // section's group card, which spans the table, with no line between them.
        assert!(top.top() <= p0.top() && p0.left() == top.left() && p0.right() == top.right() && top.right() == table.right(), "rows span the card: {p0:?} in {top:?}");
        for (k, r) in [(0, p0), (1, p1)] {
            assert!(vcx.debug_bounds(leak(format!("ws-project-0-{k}-rule"))).is_none(), "no line under row {k}");
            let remove = at(vcx, &format!("ws-remove-{k}"));
            assert!((f32::from(r.right() - remove.right()) - crate::pages::settings::ui::ROW_PAD).abs() <= 0.5, "Remove keeps the card's inset: {remove:?} in {r:?}");
            assert!(f32::from(remove.size.height) <= nova_kit::controls::QUIET_HIT_H + 0.5, "Remove is quiet text, not a pill: {remove:?}");
            let path = at(vcx, &format!("ws-project-0-{k}-path"));
            assert!(vcx.debug_bounds(leak(format!("ws-project-0-{k}-detail"))).is_none(), "row {k}: no grey second line");
            assert!(path.right() <= remove.left() && (f32::from(path.center().y) - f32::from(r.center().y)).abs() <= 1.0, "row {k}: the folder is a column on the row's line: {path:?} {remove:?}");
        }
        assert_eq!(at(vcx, "ws-project-0-0-path").left(), at(vcx, "ws-project-0-1-path").left(), "one column");
        // The add is the list's last line: under the last row, its plus under the folders, its words under the names.
        for (add, last, lead, title) in [("ws-add-project", p1, "ws-project-0-1-lead", "ws-project-0-1-title"), ("ws-connect-tool", at(vcx, "ws-tool.linear"), "ws-tool.linear-lead", "ws-tool.linear-title")] {
            let a = at(vcx, add);
            assert!(a.top() >= last.bottom() - gpui::px(0.5) && a.top() <= last.bottom() + gpui::px(1.), "{add} follows the last row: {a:?} after {last:?}");
            let (glyph, words) = (at(vcx, &format!("{add}-glyph")), at(vcx, &format!("{add}-text")));
            let (lead, title) = (at(vcx, lead), at(vcx, title));
            assert!((f32::from(glyph.center().x) - f32::from(lead.center().x)).abs() <= 1.5, "{add}: the plus under the leads: {glyph:?} {lead:?}");
            assert!((f32::from(words.left()) - f32::from(title.left())).abs() <= 1.0, "{add}: the words under the names: {words:?} {title:?}");
        }
        assert!(vcx.debug_bounds("ws-no-tools").is_none());
        let connect = at(vcx, "ws-connect-tool");
        vcx.simulate_click(connect.center(), Modifiers::none());
        vcx.run_until_parked();
        let route = vcx.update(|w, cx| w.root::<crate::Nova>().flatten().map(|n| n.read(cx).route.clone()).unwrap());
        assert_eq!(route, Route::SettingsPage("tools".into()), "Connect a tool opens Tools");
    }

    /// 604l/604n/604m: the detail pane keeps every control inside itself at the three widths the shots
    /// cover: beside the list at 1280, stacked under it at 1000 and at the minimum window.
    #[gpui::test]
    fn workspace_detail_never_clips_at_1280_1000_and_min(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        for w in [1280., 1000., 720.] {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(864.)));
            vcx.run_until_parked();
            let pane = vcx.debug_bounds("ws-detail").expect("the detail pane");
            for sel in [
                "reset-to-main",
                "ws-add-project",
                "ws-remove-0",
                "ws-remove-1",
                "ws-default_pilot-right",
                "ws-default_model-right",
                "ws-sandbox-right",
                "ws-spend_limit-right",
                "ws-tool.github-right",
                "ws-tool.notion-right",
                "ws-tool.gmail-right",
                "ws-tool.linear-right",
            ] {
                let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("w={w}: {sel} drawn"));
                assert!(
                    b.left() >= pane.left() && b.right() <= pane.right() && b.top() >= pane.top() && b.bottom() <= pane.bottom(),
                    "w={w}: {sel} {b:?} runs past the detail pane {pane:?}"
                );
            }
        }
    }

    /// 604: a setting the workspace actually overrides says so, quietly, with its Reset; a row on
    /// Main's value says nothing at all. The sample's Harbor overrides sandbox and tool.gmail and inherits the
    /// rest. Changed contract (a workspace can try Auto): a workspace draws its own Permissions row, which only narrows
    /// Main and so carries no override tag of the generic rows (`workspace_rules`).
    #[gpui::test]
    fn only_overridden_rows_say_so(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-permission-pick").is_some(), "a workspace has its own Permissions row");
        assert!(vcx.debug_bounds("ws-tag-permission").is_none(), "and no override tag");
        for key in ["sandbox", "tool.gmail"] {
            let sel = leak(format!("ws-tag-{key}"));
            assert!(vcx.debug_bounds(sel).is_some(), "{key}: the override says so");
            let reset = leak(format!("ws-reset-{key}"));
            assert!(vcx.debug_bounds(reset).is_some(), "{key}: the tag carries its Reset");
        }
        for key in ["default_pilot", "default_model", "theme", "spend_limit", "tool.github", "tool.notion", "tool.linear"] {
            let sel = leak(format!("ws-tag-{key}"));
            assert!(vcx.debug_bounds(sel).is_none(), "{key}: an inherited row shows no tag");
        }
    }

    /// 604x review: while "Delete Harbor?" is open, nothing else in the pane acts — a project's
    /// Remove and another workspace's "..." are inert or hidden, and the ask stays Harbor's.
    #[gpui::test]
    fn nothing_else_acts_while_a_delete_ask_is_open(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            start_delete("harbor", cx);
            super::super::navigate(Route::SettingsPage("workspaces/harbor".into()), w, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-delete-ask").is_some(), "Harbor's ask is open");
        let projects = vcx.update(|_, cx| ui(cx).ws_projects.clone());
        // A project row's Remove: drawn or not, it must not relink under the ask.
        if let Some(b) = vcx.debug_bounds("ws-remove-0") {
            vcx.simulate_click(b.center(), Modifiers::none());
            vcx.run_until_parked();
        }
        assert_eq!(vcx.update(|_, cx| ui(cx).ws_projects.clone()), projects, "a project Remove acted under the ask");
        assert!(vcx.debug_bounds("ws-delete-ask").is_some(), "the ask is still open");
        assert!(matches!(vcx.update(|_, cx| edit(cx)), Edit::Deleting(ref id) if id == "harbor"), "the ask is still Harbor's");
        // Another workspace's "..." does not open its menu.
        if let Some(b) = vcx.debug_bounds("ws-more-side-project") {
            vcx.simulate_click(b.center(), Modifiers::none());
            vcx.run_until_parked();
        }
        assert!(!vcx.update(|_, cx| overlays::is_open("ws-menu", cx)), "a workspace menu opened under the ask");
        assert!(vcx.debug_bounds("ws-delete-ask").is_some(), "the ask is still Harbor's");
        assert!(matches!(vcx.update(|_, cx| edit(cx)), Edit::Deleting(ref id) if id == "harbor"), "the ask is still Harbor's");
        // Cancel closes the ask and the pane's actions come back.
        click(vcx, "ws-delete-cancel");
        assert!(matches!(vcx.update(|_, cx| edit(cx)), Edit::Idle), "Cancel closed the ask");
        assert!(vcx.debug_bounds("ws-more-side-project").is_some(), "the row menus are back");
    }

    #[gpui::test]
    fn a_workspace_is_renamed_inline_and_deleted_after_the_pages_ask(cx: &mut TestAppContext) {
        let (vcx, ids) = on_store(cx, "ws-rename-delete", &["Acme", "Beacon"]);
        // The row's "..." opens Rename and Delete.
        click(vcx, leak(format!("ws-more-{}", ids[0])));
        assert!(vcx.update(|_, cx| overlays::is_open("ws-menu", cx)), "the row's menu is open");
        vcx.update(overlays::close);
        // Rename: the row is a field holding the name; Save keeps the new one in the store.
        vcx.update(|_, cx| start_rename(&ids[0], cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-rename").is_some(), "the name is a field in the row");
        vcx.update(|_, cx| {
            let Edit::Renaming(_, f) = edit(cx) else { panic!("renaming") };
            assert_eq!(f.read(cx).text(), "Acme", "the field holds the name");
            f.update(cx, |f, cx| f.set_text("Acme Labs", cx));
        });
        click(vcx, "ws-rename-save");
        assert!(names(vcx).contains(&"Acme Labs".to_string()), "renamed in the store: {:?}", names(vcx));
        assert!(vcx.debug_bounds("ws-rename").is_none(), "the field closes on save");
        // Delete: the page asks first, naming the workspace; Delete removes it from the store.
        vcx.update(|w, cx| {
            start_delete(&ids[1], cx);
            super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[1]).into()), w, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-delete-ask").is_some(), "the page asks before deleting");
        assert!(names(vcx).contains(&"Beacon".to_string()), "nothing goes before the yes");
        let yes = vcx.debug_bounds("ws-delete-yes").expect("Delete drawn");
        assert!(f32::from(yes.right()) <= 1404., "Delete is inside the window: {yes:?}");
        let line = vcx.debug_bounds("ws-delete-line").expect("the ask's words");
        let cancel = vcx.debug_bounds("ws-delete-cancel").unwrap();
        assert!(line.right() <= cancel.left(), "the words end before the buttons: {line:?} vs {cancel:?}");
        assert!(f32::from(line.size.height) > 24., "the long ask wraps (nowrap paints under the buttons): {line:?}");
        click(vcx, "ws-delete-yes");
        assert!(!names(vcx).contains(&"Beacon".to_string()), "deleted from the store: {:?}", names(vcx));
        assert!(vcx.debug_bounds("ws-delete-ask").is_none(), "the ask closes");
    }

    /// The delete ask says where the threads go, as core places them: Personal, or another workspace that links their
    /// folder.
    #[test]
    fn the_delete_ask_says_where_its_threads_go() {
        assert_eq!(delete_line(1), "Its settings and people go, 1 project is unlinked, and its threads move to Personal or to another workspace that links their folder. The folders on disk stay.");
        assert_eq!(delete_line(0), "Its settings and people go, 0 projects are unlinked, and its threads move to Personal or to another workspace that links their folder. The folders on disk stay.");
    }

    #[gpui::test]
    fn the_last_workspace_is_never_deleted(cx: &mut TestAppContext) {
        let (vcx, _) = on_store(cx, "ws-last", &[]);
        let all = names(vcx);
        let (vcx, ids) = if all.is_empty() {
            let id = vcx.update(|_, cx| {
                let api = nova_data::api(cx).unwrap();
                let id = api.workspaces_create("Solo".into(), "me".into()).unwrap().id;
                cx.global_mut::<super::super::state::Ui>().reload();
                id
            });
            (vcx, vec![id])
        } else {
            let ids = vcx.update(|_, cx| nova_data::api(cx).unwrap().workspaces_list(None).unwrap().into_iter().map(|w| w.id).collect());
            (vcx, ids)
        };
        assert_eq!(ids.len(), 1, "one workspace left");
        let before = names(vcx);
        vcx.update(|w, cx| {
            start_delete(&ids[0], cx);
            super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[0]).into()), w, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-delete-refused").is_some(), "the page says why, in a sentence");
        assert!(vcx.debug_bounds("ws-delete-yes").is_none(), "no Delete to press");
        let Edit::Refused(_, why) = vcx.update(|_, cx| edit(cx)) else { panic!("refused") };
        assert_eq!(why.as_ref(), format!("{} is your only workspace, so it cannot be deleted.", before[0]));
        assert!(vcx.update(|_, cx| confirm_delete(&ids[0], cx)).is_err(), "the handler refuses too");
        assert_eq!(names(vcx), before, "the store keeps it");
    }

    /// Plan section 14: on the sample, one project wears one tile everywhere: every tile a sample coding thread wears in
    /// the sidebar (and so its pill) is the tile one of the sample's folders leads with here.
    #[gpui::test]
    fn the_samples_threads_wear_the_tiles_their_folders_lead_with(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let here: Vec<ProjectTile> = cx.update(|cx| {
            let folders = ui(cx).ws_projects.clone();
            folders.iter().map(|(p, _)| crate::project::tile(&look_of(p, p.rsplit('/').next().unwrap_or(p), None, cx))).collect()
        });
        let worn: Vec<ProjectTile> = crate::fixtures::sample_sidebar().sections.into_iter().flat_map(|s| s.channels).filter_map(|c| c.tile).collect();
        assert_eq!(worn.len(), 2, "the sample's two coding threads wear tiles");
        for t in &worn {
            assert!(here.contains(t), "{} is one of the folders' tiles: {:?}", t.letters, here.iter().map(|h| h.letters.to_string()).collect::<Vec<_>>());
        }
    }

    /// Plan section 14, P4 (people choose an icon and a colour when adding a project folder, as T3 Code
    /// does), on a person's data: a project's row leads with its tile; pressing it opens a row of
    /// icons (its letters and every glyph) and a row of every colour under the row; a press is kept in the store at once,
    /// and the sidebar's coding thread in that project wears it. Done closes the picker, and a folder Add project links
    /// opens it under its own row.
    /// The picker pops in over the kit's enter (BRAND 19, revised Nov 21 2026): drawn on a held clock, then past it.
    fn landed(vcx: &mut VisualTestContext) {
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(400)));
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        nova_kit::motion::set_virtual_now(None);
    }

    #[gpui::test]
    fn a_projects_tile_opens_its_look_and_a_pick_reaches_the_store_and_the_sidebar(cx: &mut TestAppContext) {
        let (vcx, ids) = on_store(cx, "ws-look", &["Site"]);
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        let home = std::env::temp_dir().join(format!("ws-look-test-{}", std::process::id()));
        let (dir, more) = (home.join("website"), home.join("mobile-app"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&more).unwrap();
        let path = dir.to_string_lossy().into_owned();
        workspace::add_folder(&api, &ids[0], &dir).unwrap();
        let thread = {
            let s = api.store.lock().unwrap();
            let id = s.create_thread_as("Signup form", "claude", None, "chat", Some(&path)).unwrap();
            s.set_thread_topic(id, "code").unwrap();
            id
        };
        vcx.update(|w, cx| {
            workspace::keep_as_current(&ids[0], cx);
            workspace::reload_sidebar(w, cx);
            super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[0]).into()), w, cx);
        });
        vcx.run_until_parked();
        let key = crate::real::thread_key(thread);
        let worn = |vcx: &mut VisualTestContext| {
            vcx.update(|w, cx| {
                let nova = w.root::<crate::Nova>().flatten().expect("the app");
                nova.read(cx).model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).and_then(|c| c.tile.clone())
            })
        };
        let row = vcx.debug_bounds("ws-project-0-0").expect("the project's row");
        let tile = vcx.debug_bounds("ws-project-0-0-tile").expect("the row leads with its tile");
        assert_eq!(f32::from(tile.size.width), ROW_TILE, "the sidebar's size");
        assert!(tile.left() >= row.left() && (f32::from(tile.center().y) - f32::from(row.center().y)).abs() <= 1.0, "on the row's line: {tile:?} {row:?}");
        assert_eq!(worn(vcx).map(|t| (t.glyph, t.letters.to_string())), Some((None, "WE".into())), "the default: the folder's letters");
        assert!(vcx.debug_bounds("ws-look").is_none(), "closed until pressed");

        click(vcx, "ws-project-0-0-tile-press");
        landed(vcx);
        let picker = vcx.debug_bounds("ws-look").expect("pressing the tile opens the picker");
        // The row read again at rest: the first read came while the page was still gliding in.
        let row = vcx.debug_bounds("ws-project-0-0").expect("the project's row");
        assert!(picker.top() >= row.bottom() - gpui::px(0.5), "under the row: {picker:?} after {row:?}");
        // The options are the sets themselves: the letters and every glyph, and every colour.
        let icons: Vec<String> = std::iter::once("letters").chain(PROJECT_GLYPHS).map(|g| format!("ws-look-glyph-{g}")).collect();
        let colours: Vec<String> = PROJECT_COLORS.iter().map(|c| format!("ws-look-color-{}", c.0)).collect();
        // The style, filled or plain.
        let styles: Vec<String> = ["filled", "plain"].iter().map(|k| format!("ws-look-style-{k}")).collect();
        for sel in icons.iter().chain(&colours).chain(&styles) {
            let b = vcx.debug_bounds(leak(sel.clone())).unwrap_or_else(|| panic!("{sel} is offered"));
            assert!(b.left() >= picker.left() && b.right() <= picker.right(), "{sel} sits in the picker: {b:?} {picker:?}");
        }

        click(vcx, "ws-look-glyph-globe");
        click(vcx, "ws-look-color-navy");
        let kept = api.projects_list().unwrap().into_iter().find(|r| r.path == path).expect("the project");
        assert_eq!((kept.icon.as_deref(), kept.color.as_deref()), (Some("globe"), Some("navy")), "each press is kept");
        let navy = gpui::rgb(project_look::color_hex("navy").unwrap()).into();
        assert_eq!(worn(vcx).map(|t| (t.glyph, t.fill)), Some((Some("globe"), navy)), "the sidebar's coding thread wears it");
        assert!(vcx.debug_bounds("ws-look").is_some(), "the picker stays open for the next press");
        // A coloured background is optional: Plain keeps the glyph and colour, drops the
        // fill, and the sidebar's coding thread wears it; Filled brings the fill back.
        click(vcx, "ws-look-style-plain");
        let kept = api.projects_list().unwrap().into_iter().find(|r| r.path == path).expect("the project");
        assert_eq!((kept.icon.as_deref(), kept.color.as_deref(), kept.style.as_deref()), (Some("globe"), Some("navy"), Some("plain")), "the style is kept");
        assert!(worn(vcx).is_some_and(|t| t.plain.is_some() && t.glyph == Some("globe")), "the sidebar's thread wears it plain");
        click(vcx, "ws-look-style-filled");
        let kept = api.projects_list().unwrap().into_iter().find(|r| r.path == path).expect("the project");
        assert_eq!(kept.style, None, "Filled is the default again");
        assert!(worn(vcx).is_some_and(|t| t.plain.is_none()), "and the fill is back");

        click(vcx, "ws-look-done");
        assert!(vcx.debug_bounds("ws-look").is_none(), "Done closes it");
        vcx.update(|_, cx| link_added(&ids[0], vec![more.clone()], cx));
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| ui(cx).ws_look.clone()), Some(more.to_string_lossy().into_owned().into()), "a folder just added offers its look");
        let at = vcx.update(|_, cx| projects(&ids[0], cx).iter().position(|p| p.0.as_ref() == more.to_string_lossy()).expect("listed"));
        let added = vcx.debug_bounds(leak(format!("ws-project-0-{at}"))).expect("its row");
        let picker = vcx.debug_bounds("ws-look").expect("open under it");
        assert!(picker.top() >= added.bottom() - gpui::px(0.5), "under the added row: {picker:?} after {added:?}");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Waits for off-thread git (a clone, a new project) to land.
    fn until(vcx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..500 {
            vcx.run_until_parked();
            if done(vcx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{what}: not within 5 s");
    }

    /// The menu or card just opened, at rest, so a press lands where its rows are.
    fn settle(vcx: &mut VisualTestContext) {
        vcx.update(|_, cx| overlays::settle(cx));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }

    /// Plan section 16, Q2 (new projects like T3 Code's: clone a git URL, new
    /// folders): Add project offers a folder, a clone and a new project, in that order. Clone opens its card beside the
    /// newest project; a source that is not a repository keeps the card open with git's words, and a real one lands
    /// in the workspace with its icon and colour picker open.
    #[gpui::test]
    fn add_project_offers_a_folder_a_clone_and_a_new_project_and_a_clone_lands_in_the_workspace(cx: &mut TestAppContext) {
        let (vcx, ids) = on_store(cx, "ws-clone", &["Site"]);
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        let home = std::env::temp_dir().join(format!("ws-clone-test-{}", std::process::id()));
        let origin = std::env::temp_dir().join(format!("ws-clone-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&origin);
        std::fs::create_dir_all(home.join("website")).unwrap();
        std::fs::create_dir_all(&origin).unwrap();
        workspace::add_folder(&api, &ids[0], &home.join("website")).unwrap();
        let from = nova_data::seq_shell::new_project::create_in("shop", &origin, Some(("Test", "test@example.com"))).unwrap();
        assert_eq!(from.note, None, "the repository to clone has its commit");
        vcx.update(|w, cx| super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[0]).into()), w, cx));
        vcx.run_until_parked();

        click(vcx, "ws-add-project");
        settle(vcx);
        let rows = ["ws-add-menu-folder", "ws-add-menu-clone", "ws-add-menu-create"].map(|sel| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is offered")));
        assert!(rows[0].bottom() <= rows[1].top() && rows[1].bottom() <= rows[2].top(), "a folder, a clone, a new project: {rows:?}");

        click(vcx, "ws-add-menu-clone");
        settle(vcx);
        assert!(vcx.debug_bounds("project-new").is_some(), "Clone a repository opens its card");
        vcx.simulate_input("nowhere");
        click(vcx, "project-new-act");
        until(vcx, "a source that is not a repository is refused", |vcx| vcx.debug_bounds("project-new-error").is_some());
        assert!(vcx.debug_bounds("project-new").is_some(), "the card stays open to fix it");
        click(vcx, "project-new-cancel");
        assert!(vcx.debug_bounds("project-new").is_none(), "Cancel closes it");

        click(vcx, "ws-add-project");
        settle(vcx);
        click(vcx, "ws-add-menu-clone");
        settle(vcx);
        vcx.simulate_input(&from.path);
        click(vcx, "project-new-act");
        let shop = home.join("shop").to_string_lossy().into_owned();
        until(vcx, "the clone lands in the workspace", |vcx| vcx.update(|_, cx| projects(&ids[0], cx).iter().any(|p| p.0.as_ref() == shop)));
        assert!(home.join("shop/README.md").is_file(), "cloned beside the newest project, with its files");
        assert!(vcx.debug_bounds("project-new").is_none(), "the card closed");
        assert_eq!(vcx.update(|_, cx| ui(cx).ws_look.clone()), Some(shop.clone().into()), "its look picker is open");
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&origin);
    }
}
