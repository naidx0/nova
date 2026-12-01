//! New workspace and the current workspace: the switcher's "New workspace" opens one kit card with a
//! name and its folders; Create makes the workspace (`workspaces_create`), adds each folder as a project
//! and links it (`workspace_link_project`), and opens the workspace (the sidebar's header names it, New
//! thread opens). Switching or creating keeps the choice (`workspace.current` in local UI settings)
//! so the sidebar shows it after every rebuild.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use gpui::{
    div, App, AppContext, Context, Entity, Focusable, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, Styled, WeakEntity, Window,
};
use nova_kit::controls::{card as kcard, dialog, Button, TextField};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::sp_5;
use nova_shell::{Route, SidebarModel};

use super::data::Workspace;
use super::settings;
use crate::Nova;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const NEW_FOLDER_PAD_T: f32 = 4.;

pub const ID: &str = "workspace-new";
const ME: &str = "me";

thread_local! {
    /// Workspaces made on the sample (scenes and tests), listed after the sample's own.
    static MADE: RefCell<Vec<Workspace>> = const { RefCell::new(Vec::new()) };
}

/// The sample workspaces made this session.
pub fn made() -> Vec<Workspace> {
    MADE.with(|m| m.borrow().clone())
}

/// The workspace the person is in, by id (names may repeat).
struct Current(SharedString);
impl Global for Current {}

/// The current workspace's id; an older setting may hold its name ([`find`] resolves either).
pub fn current(cx: &App) -> Option<SharedString> {
    cx.try_global::<Current>().map(|c| c.0.clone()).or_else(|| settings::get(CURRENT).map(SharedString::from))
}

const CURRENT: &str = "workspace.current";

/// The current workspace's id as kept in the store (the sidebar reads it without an `App`), else the local setting.
pub fn current_in(api: &nova_data::Api) -> Option<String> {
    api.store.lock().ok().and_then(|s| s.kv(CURRENT).ok().flatten()).or_else(|| settings::get(CURRENT))
}

/// Keeps workspace `id` as the current one in the store.
pub fn keep_current(api: &nova_data::Api, id: &str) -> Result<(), String> {
    api.store.lock().map_err(|e| e.to_string())?.set_kv(CURRENT, id).map_err(|e| e.to_string())
}

/// The position of the workspace `key` names: its id, else (a value kept before ids) its name.
pub fn find<'a, T>(list: &'a [T], key: &str, id: impl Fn(&'a T) -> &'a str, name: impl Fn(&'a T) -> &'a str) -> Option<usize> {
    list.iter().position(|w| id(w) == key).or_else(|| list.iter().position(|w| name(w) == key))
}

/// The workspace the sidebar shows and the switcher checks, one rule for both: the kept one (its id, else an older value
/// by name), else the first by name then id that is not Personal (a Personal made beside existing workspaces does not
/// take the view, spaces slice 2), else Personal.
pub fn shown(list: &[nova_data::sequence_core::workspaces::Workspace], key: Option<&str>) -> Option<usize> {
    key.and_then(|k| find(list, k, |w| w.id.as_str(), |w| w.name.as_str()))
        .or_else(|| list.iter().position(|w| !w.personal))
        .or((!list.is_empty()).then_some(0))
}

/// The id of the workspace the sidebar shows ([`current_in`] resolved by [`shown`]): where a thread made with no project
/// belongs (walk Dec 1: made in Shoko, it lists in Shoko, even before any workspace was kept).
pub fn current_id(api: &nova_data::Api) -> Option<String> {
    let list = api.workspaces_list(None).ok()?;
    shown(&list, current_in(api).as_deref()).and_then(|i| list.get(i)).map(|w| w.id.clone())
}

/// Opens workspace `w`: the header shows it, the sidebar is rebuilt from its projects, and it is kept for the next start.
pub fn set_current(w: &Workspace, nova: &WeakEntity<Nova>, cx: &mut App) {
    let name = w.name.clone();
    settings::set(CURRENT, &w.id);
    cx.set_global(Current(w.id.clone()));
    let api = nova_data::api(cx);
    if let Some(api) = &api {
        keep_current(api, &w.id).ok();
    }
    crate::pages::factory::real::reload(cx);
    nova.update(cx, |v, cx| {
        match &api {
            Some(api) => {
                v.model = crate::real::sidebar(api);
                super::sidebar_menu::apply(&mut v.model, cx);
                v.collapsed.resize(v.model.sections.len(), false);
            }
            None => v.model.workspace = name,
        }
        cx.notify();
    })
    .ok();
}

/// 1050: keeps workspace `id` as the current one wherever it is read (the local setting, the app, the store).
pub fn keep_as_current(id: &str, cx: &mut App) {
    settings::set(CURRENT, id);
    cx.set_global(Current(id.to_string().into()));
    if let Some(api) = nova_data::api(cx) {
        keep_current(&api, id).ok();
    }
    // The open board shows the new workspace's projects at once, not after the next factory event.
    crate::pages::factory::real::reload(cx);
}

/// 1050: the window's sidebar read again from the store (its header names the current workspace as it is now).
pub fn reload_sidebar(window: &mut gpui::Window, cx: &mut App) {
    let (Some(api), Some(Some(nova))) = (nova_data::api(cx), window.root::<Nova>()) else { return };
    nova.update(cx, |v, cx| {
        v.model = crate::real::sidebar(&api);
        super::sidebar_menu::apply(&mut v.model, cx);
        v.collapsed.resize(v.model.sections.len(), false);
        cx.notify();
    });
}

thread_local! {
    /// The `i-sidebar-switched` stage: the next sample sidebar is the store's, switched to B.
    static SWITCHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stages `i-sidebar-switched`: workspaces A{p1} and B{p2}, a thread in each, B current.
pub fn stage_switched() {
    SWITCHED.with(|s| s.set(true));
}

/// The staged sidebar, drawn by [`crate::real::sidebar`] on a throwaway store.
fn switched() -> Option<SidebarModel> {
    let api = nova_data::testing::boot_temp("scene-switched").api;
    let root = nova_data::testing::TestDir::new(format!("scene-switched-{}", std::process::id()));
    let mut current = None;
    for (name, folder, thread) in [("Acme", "acme-app", "Fix the login redirect"), ("Beacon", "beacon-site", "Launch page copy")] {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).ok()?;
        let ws = api.workspaces_create(name.into(), ME.into()).ok()?;
        add_folder(&api, &ws.id, &dir).ok()?;
        api.create_thread(thread.into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).ok()?;
        current = Some(ws.id);
    }
    keep_current(&api, &current?).ok()?;
    Some(crate::real::sidebar(&api))
}

/// After a rebuild of the sidebar: the header names the workspace the person is in when it still exists.
pub fn apply(model: &mut SidebarModel, cx: &App) {
    if SWITCHED.with(|s| s.take()) && nova_data::api(cx).is_none() {
        if let Some(m) = switched() {
            *model = m;
        }
        return;
    }
    let Some(key) = current(cx) else { return };
    let list = super::data::workspaces();
    if let Some(i) = find(&list, &key, |w| w.id.as_ref(), |w| w.name.as_ref()) {
        model.workspace = list[i].name.clone();
    }
}

/// Adds folder `dir` to the store's projects (named for the folder) and links it into workspace `ws`.
pub fn add_folder(api: &nova_data::Api, ws: &str, dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    let path = dir.to_string_lossy().into_owned();
    let project = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
    api.store.lock().map_err(|e| e.to_string())?.add_project(&path, &project, &path).map_err(|e| e.to_string())?;
    set_linked(api, ws, &path, true)
}

fn removed_key(ws: &str) -> String {
    format!("workspace.{ws}.removed")
}

/// The folders Remove took out of workspace `ws`, kept in the store so Add back can pull them in again.
pub fn removed(api: &nova_data::Api, ws: &str) -> Vec<String> {
    let kept = api.store.lock().ok().and_then(|s| s.kv(&removed_key(ws)).ok().flatten());
    kept.and_then(|v| crate::json_from_str(&v).ok()).unwrap_or_default()
}

fn set_removed(api: &nova_data::Api, ws: &str, list: &[String]) -> Result<(), String> {
    let v = crate::json_to_string(list).map_err(|e| e.to_string())?;
    api.store.lock().map_err(|e| e.to_string())?.set_kv(&removed_key(ws), &v).map_err(|e| e.to_string())
}

/// Remove (`back` false) unlinks folder `path` from `ws` and lists it under Removed; Add back links it again.
pub fn set_linked(api: &nova_data::Api, ws: &str, path: &str, back: bool) -> Result<(), String> {
    let mut list: Vec<String> = removed(api, ws).into_iter().filter(|p| p != path).collect();
    if back {
        api.workspace_link_project(ws.into(), ME.into(), path.into())?;
    } else {
        api.workspace_unlink(ws.into(), ME.into(), "project".into(), path.into())?;
        list.push(path.into());
    }
    set_removed(api, ws, &list)
}

/// Makes the workspace `name` (each of `folders` one of its projects) and returns its id. On the
/// person's data it goes through the store; on the sample it joins the switcher's list.
pub fn create(name: &str, folders: Vec<PathBuf>, cx: &mut App) -> Result<SharedString, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Add a name".into());
    }
    match nova_data::api(cx) {
        Some(api) => {
            let ws = api.workspaces_create(name.to_string(), ME.into())?;
            for dir in &folders {
                add_folder(&api, &ws.id, dir)?;
            }
            Ok(ws.id.into())
        }
        None => {
            if super::data::workspaces().iter().any(|w| w.name.as_ref() == name) {
                return Err(format!("There is already a workspace called {name}"));
            }
            let initial: SharedString = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default().into();
            let role = match folders.len() {
                0 => "Just you".to_string(),
                1 => "1 project".to_string(),
                n => format!("{n} projects"),
            };
            MADE.with(|m| m.borrow_mut().push(Workspace { id: name.to_string().into(), name: name.to_string().into(), initial, fill: 0x141416, role: role.into() }));
            Ok(name.to_string().into())
        }
    }
}

/// The sheet's state: the name field and the chosen folders.
pub struct NewWorkspace {
    pub name: Entity<TextField>,
    pub folders: Vec<PathBuf>,
    nova: WeakEntity<Nova>,
}

impl NewWorkspace {
    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Choose".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |s, cx| {
                    for p in paths {
                        if !s.folders.contains(&p) {
                            s.folders.push(p);
                        }
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

/// Creates the workspace from the sheet and opens it.
pub fn submit(sheet: &Entity<NewWorkspace>, window: &mut Window, cx: &mut App) {
    let (name, folders, nova) = {
        let s = sheet.read(cx);
        (s.name.read(cx).text().to_string(), s.folders.clone(), s.nova.clone())
    };
    if name.trim().is_empty() {
        let h = sheet.read(cx).name.focus_handle(cx);
        return window.focus(&h, cx);
    }
    match create(&name, folders, cx) {
        Ok(id) => {
            overlays::close(window, cx);
            let Some(w) = super::data::workspaces().into_iter().find(|w| w.id == id) else { return window.refresh() };
            let made = w.name.clone();
            set_current(&w, &nova, cx);
            nova.update(cx, |v, cx| {
                v.route = Route::NewThread;
                cx.notify();
            })
            .ok();
            overlays::toast(Toast::done(format!("Created {made}")), cx);
            // Settings lists the new workspace too.
            if cx.has_global::<crate::pages::settings::state::Ui>() {
                cx.global_mut::<crate::pages::settings::state::Ui>().reload();
            }
        }
        Err(e) => overlays::toast(Toast::error(e), cx),
    }
    window.refresh();
}

impl Render for NewWorkspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let me = cx.entity();
        let (pick, make) = (me.clone(), me.clone());
        let field = dialog::field(&self.name, cx);
        // Each chosen folder is one project: its name, then where it lives.
        let folders = self.folders.iter().enumerate().map(|(i, p)| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
            div()
                .debug_selector(move || format!("workspace-new-folder-{i}"))
                .h(u(kcard::ROW_H))
                .flex()
                .items_center()
                .gap(u(sp_5))
                .child(icon("folder", 14., t.text2))
                .child(label(name, Role::BODY, t.text1))
                .child(div().flex_1().min_w(gpui::px(0.)).child(label(p.display().to_string(), Role::META, t.text3).whitespace_nowrap().text_ellipsis()))
        });
        let choose = Button::secondary("workspace-new-folder", if self.folders.is_empty() { "Choose folder" } else { "Add folder" }).icon("folder").on_click(move |_, _, cx| {
            pick.update(cx, |s, cx| s.choose_folder(cx));
        });
        let named = !self.name.read(cx).text().trim().is_empty();
        let create = kcard::primary("workspace-new-create", "Create");
        let create = if named { create.on_click(move |_, w, cx| submit(&make, w, cx)) } else { create.disabled() };
        let body = dialog::body()
            .debug_selector(|| "workspace-new-body".into())
            .child(field)
            .children(folders)
            .child(div().pt(u(NEW_FOLDER_PAD_T)).flex().child(div().debug_selector(|| "workspace-new-folder".into()).child(choose)));
        let cancel = kcard::quiet("workspace-new-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let foot = dialog::foot("workspace-new-foot", [("workspace-new-cancel".to_string(), cancel)], Some(("workspace-new-create".to_string(), create)));
        dialog::shell("workspace-new", "New workspace", None, body, foot, cx)
    }
}

/// Opens the New workspace sheet from anywhere in the window (Settings' New workspace).
pub fn open_here(window: &mut Window, cx: &mut App) {
    if let Some(Some(nova)) = window.root::<Nova>() {
        open(nova.downgrade(), window, cx);
    }
}

/// Opens the New workspace sheet, its name field focused.
pub fn open(nova: WeakEntity<Nova>, window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| TextField::new("Name", Role::BODY, cx));
    let sheet = cx.new(|_| NewWorkspace { name: name.clone(), folders: Vec::new(), nova });
    {
        let s = sheet.clone();
        name.update(cx, |f, _| {
            f.on_submit(move |_, w, cx| submit(&s, w, cx));
        });
        // The Create button follows the name as it is typed.
        let s = sheet.clone();
        name.update(cx, |f, _| f.on_change(move |_, _, cx| s.update(cx, |_, cx| cx.notify())));
    }
    let view = sheet.clone();
    overlays::open(Overlay::sheet(ID, 140., dialog::WIDTH, move |_, _| view.clone().into_any_element()), window, cx);
    window.focus(&name.focus_handle(cx), cx);
}
