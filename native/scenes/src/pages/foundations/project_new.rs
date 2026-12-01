//! Clone a repository and New project (plan section 16, Q2, after T3 Code's add flow): one kit card each, dropping from
//! what opened it (Add project in Settings > Workspaces, the New page's folder line) as a popover, so it stacks over the
//! Settings sheet instead of closing it. The card takes the repository (`owner/repo`
//! or a URL) or the project's name, and where it goes (the folder that holds your newest project, else `~/Code`, else
//! home; Change picks another). Clone and Create run off the window's thread (`project_clone`, `project_create`) and
//! hand the new folder to the caller, who adds it the way a chosen folder is added.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{div, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render, SharedString, Styled, Window};
use nova_kit::controls::{card as kcard, dialog, Button, ButtonKind, TextField};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Align, Overlay, Placement, Rect, Side, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

pub const ID: &str = "project-new";
/// Room between the folder glyph and the path on the "where" line.
const WHERE_GAP: f32 = 10.;
const CARD_W: f32 = nova_kit::controls::dialog::WIDTH;
/// A row at least this wide that is narrower than the card (Settings on a narrow window) gives the card its width, so
/// it stays inside the page; a narrower trigger (the New page's folder line) leaves the card its own.
const CARD_MIN: f32 = 320.;
/// Room between what opened the card and the card.
const DROP_GAP: f32 = 6.;

/// Which card: a repository cloned, or a project made from a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Clone,
    Create,
}

impl Way {
    pub fn title(self) -> &'static str {
        match self {
            Way::Clone => "Clone a repository",
            Way::Create => "New project",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Way::Clone => "github",
            Way::Create => "plus",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Way::Clone => "owner/repo or a URL",
            Way::Create => "Name",
        }
    }
    fn act(self) -> &'static str {
        match self {
            Way::Clone => "Clone",
            Way::Create => "Create",
        }
    }
    fn acting(self) -> &'static str {
        match self {
            Way::Clone => "Cloning",
            Way::Create => "Creating",
        }
    }
}

type Then = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The card's state: what was typed, where it goes, and whether git is at work.
pub struct NewProject {
    pub way: Way,
    pub field: Entity<TextField>,
    pub parent: PathBuf,
    pub busy: bool,
    pub error: Option<SharedString>,
    then: Then,
}

/// Where a new project goes: beside the newest project (`paths` newest last), else `~/Code` when there is one, else home.
pub fn default_parent(paths: &[String], home: Option<PathBuf>) -> PathBuf {
    if let Some(p) = paths.last().and_then(|p| Path::new(p).parent()).filter(|p| p.is_dir()) {
        return p.to_path_buf();
    }
    let home = home.unwrap_or_default();
    let code = home.join("Code");
    if code.is_dir() {
        code
    } else {
        home
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The folder name a typed source or name will land in, for the sample (no store) and the toast.
fn landing(way: Way, text: &str) -> Result<String, String> {
    match way {
        Way::Clone => nova_data::seq_shell::new_project::clone_source(text).map(|(_, name)| name),
        Way::Create => Ok(text.trim().to_string()),
    }
}

/// Adds `path` as a project and links it into the workspace the person is in (none: a project of its own).
pub fn keep(api: &nova_data::Api, path: &str) -> Result<(), String> {
    let dir = Path::new(path);
    match super::workspace::current_in(api) {
        Some(ws) => super::workspace::add_folder(api, &ws, dir),
        None => {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
            api.store.lock().map_err(|e| e.to_string())?.add_project(path, &name, path).map(drop).map_err(|e| e.to_string())
        }
    }
}

impl NewProject {
    fn change_parent(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    this.update(cx, |s, cx| {
                        s.parent = p;
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }
}

/// Clone or Create: git runs off the window's thread; the card closes on success and hands the folder on, or stays
/// open with git's words under the field.
pub fn submit(sheet: &Entity<NewProject>, window: &mut Window, cx: &mut App) {
    let (way, text, parent, busy, then) = {
        let s = sheet.read(cx);
        (s.way, s.field.read(cx).text().to_string(), s.parent.clone(), s.busy, s.then.clone())
    };
    if busy {
        return;
    }
    if text.trim().is_empty() {
        let h = sheet.read(cx).field.focus_handle(cx);
        return window.focus(&h, cx);
    }
    let Some(api) = nova_data::api(cx) else {
        // The sample: nothing is written; the folder it would make is handed on.
        match landing(way, &text) {
            Ok(name) => {
                overlays::close(window, cx);
                then(parent.join(name).to_string_lossy().into_owned(), window, cx);
            }
            Err(e) => sheet.update(cx, |s, cx| {
                s.error = Some(e.into());
                cx.notify();
            }),
        }
        return window.refresh();
    };
    sheet.update(cx, |s, cx| {
        (s.busy, s.error) = (true, None);
        cx.notify();
    });
    let where_ = parent.to_string_lossy().into_owned();
    let job = nova_data::seq_shell::rt::spawn(async move {
        match way {
            Way::Clone => api.project_clone(text, where_).await,
            Way::Create => api.project_create(text, where_).await,
        }
    });
    let (sheet, handle) = (sheet.clone(), window.window_handle());
    cx.spawn(async move |cx| {
        let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            let _ = handle.update(cx, |_, w, cx| {
                sheet.update(cx, |s, cx| {
                    s.busy = false;
                    cx.notify();
                });
                match r {
                    Ok(made) => {
                        if overlays::is_open(ID, cx) {
                            overlays::close(w, cx);
                        }
                        let name = Path::new(&made.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| made.path.clone());
                        let done = match way {
                            Way::Clone => format!("Cloned {name}"),
                            Way::Create => format!("Created {name}"),
                        };
                        overlays::toast(Toast::done(done), cx);
                        if let Some(note) = made.note {
                            overlays::toast(Toast::warn(note), cx);
                        }
                        then(made.path, w, cx);
                    }
                    Err(e) => sheet.update(cx, |s, cx| {
                        s.error = Some(e.into());
                        cx.notify();
                    }),
                }
                w.refresh();
            });
        });
    })
    .detach();
}

impl Render for NewProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let me = cx.entity();
        let (pick, make) = (me.clone(), me.clone());
        let field = nova_kit::controls::pill_host_h(&self.field, None, dialog::FIELD_H, self.error.is_some(), cx).debug_selector(|| "project-new-field".into());
        // Where it goes: the folder, then Change.
        let change = Button::new("project-new-change", ButtonKind::Text).label("Change").on_click(move |_, _, cx| pick.update(cx, |s, cx| s.change_parent(cx)));
        let where_ = div()
            .debug_selector(|| "project-new-where".into())
            .h(u(kcard::ROW_H))
            .flex()
            .items_center()
            .gap(u(WHERE_GAP))
            .child(icon("folder", 14., t.text2))
            .child(div().flex_1().min_w(gpui::px(0.)).child(label(self.parent.display().to_string(), Role::SECONDARY, t.text2).whitespace_nowrap().text_ellipsis()))
            .child(div().debug_selector(|| "project-new-change".into()).child(change));
        let error = self.error.clone().map(|e| div().debug_selector(|| "project-new-error".into()).child(label(e, Role::SECONDARY, t.bad_text)));
        let ready = !self.field.read(cx).text().trim().is_empty() && !self.busy;
        let act = kcard::primary("project-new-act", if self.busy { self.way.acting() } else { self.way.act() });
        let act = if ready { act.on_click(move |_, w, cx| submit(&make, w, cx)) } else { act.disabled() };
        let body = dialog::body().debug_selector(|| "project-new-body".into()).child(field).child(where_).children(error);
        let cancel = kcard::quiet("project-new-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let foot = dialog::foot("project-new-foot", [("project-new-cancel".to_string(), cancel)], Some(("project-new-act".to_string(), act)));
        dialog::shell("project-new", self.way.title(), None, body, foot, cx).debug_selector(|| ID.into())
    }
}

/// Opens the card for `way` under `at` (what opened it), its field focused; `then` gets the new folder once git has
/// made it.
pub fn open(way: Way, at: Rect, then: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let mut rows = nova_data::api(cx).and_then(|a| a.projects_list().ok()).unwrap_or_default();
    nova_data::sequence_core::sort::by_key(&mut rows, |r| r.created_at);
    let paths: Vec<String> = rows.into_iter().map(|r| r.path).collect();
    open_in(way, default_parent(&paths, home()), at, then, window, cx);
}

/// [`open`] with the place it goes already chosen (a stage shows a fixed one).
pub fn open_in(way: Way, parent: PathBuf, at: Rect, then: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Entity<NewProject> {
    let field = cx.new(|cx| TextField::new(way.hint(), Role::BODY, cx));
    let sheet = cx.new(|_| NewProject { way, field: field.clone(), parent, busy: false, error: None, then: Rc::new(then) });
    {
        let s = sheet.clone();
        field.update(cx, |f, _| f.on_submit(move |_, w, cx| submit(&s, w, cx)));
        // The button follows the field as it is typed, and an edit clears the last error.
        let s = sheet.clone();
        field.update(cx, |f, _| {
            f.on_change(move |_, _, cx| {
                s.update(cx, |s, cx| {
                    s.error = None;
                    cx.notify();
                })
            })
        });
    }
    let view = sheet.clone();
    let place = Placement::new(Side::Bottom, Align::Start).gap(DROP_GAP);
    // The layer draws the popover's frame; the card brings its width.
    let w = if at.w >= CARD_MIN { CARD_W.min(at.w) } else { CARD_W };
    let card = move |_: &mut Window, _: &mut App| div().w(u(w)).child(view.clone()).into_any_element();
    overlays::open(Overlay::popover(ID, at, place, card), window, cx);
    window.focus(&field.focus_handle(cx), cx);
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_project_goes_beside_the_newest_project_else_code_else_home() {
        let tmp = std::env::temp_dir().join(format!("project-new-parent-test-{}", std::process::id()));
        let (old, new) = (tmp.join("old/site"), tmp.join("new/app"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let paths = [old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned()];
        assert_eq!(default_parent(&paths, None), tmp.join("new"), "beside the newest");
        let home = tmp.join("home");
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(default_parent(&[], Some(home.clone())), home, "no Code folder: home");
        std::fs::create_dir_all(home.join("Code")).unwrap();
        assert_eq!(default_parent(&[], Some(home.clone())), home.join("Code"), "the Code folder when there is one");
        let gone = [tmp.join("gone/x").to_string_lossy().into_owned()];
        assert_eq!(default_parent(&gone, Some(home.clone())), home.join("Code"), "a project whose folder is gone does not count");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
