//! New on another of the person's computers: a folder there, asked over the env channel (`Api::env_call`,
//! docs/CORE-API.md "Your computers as one place"). One step per screen: that computer's work folder and projects,
//! then its folders one level at a time. A folder shows its name; its full path is on hover.

use gpui::{div, AnyElement, App, AppContext, Context, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Task, WeakEntity, Window};
use nova_data::sequence_core::envapi::{EnvDir, EnvProject, DIR_MAX};
use nova_kit::controls::menu::{GLYPH, ROW_H};
use nova_kit::controls::{dialog, fade_listener, hover_mix, hover_state, mix, Button};
use nova_kit::overlays::{KitTooltip, Overlay};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{radius, sp_4};
use nova_kit::{icon, u, ActiveTheme};
use serde_json::{json, Value};

use super::view::ThreadView;

/// The sheet's overlay id; its parts are named `remote-folders-…`.
pub const SHEET: &str = "remote-folders";
/// Where the sheet stands from the window's top.
const TOP: f32 = 96.0;
/// Rows the list shows before it scrolls.
const LIST_ROWS: f32 = 8.0;
/// The longest path a hover names: the longest a path can be on the systems that answer (Linux's `PATH_MAX`).
const PATH_MAX: usize = 4096;
/// A folder's full path as its hover names it, cut at [`PATH_MAX`] characters.
fn tip(path: &str) -> String {
    path.chars().take(PATH_MAX).collect()
}
/// What an answer this build cannot read is told.
const UNREADABLE: &str = "That computer answered in a way this one cannot read. Update the app on both.";

/// One screen of the sheet: the computer's work folder and projects, or one of its folders (`None`: where browsing
/// starts, its home and projects).
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Start,
    Browse(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Asking,
    Here { folders: Vec<Folder>, parent: Option<String> },
    Failed(String),
}

/// What the sheet shows: the computer, the screen, and what that computer answered for it.
pub struct Folders {
    key: String,
    name: SharedString,
    view: WeakEntity<ThreadView>,
    pub step: Step,
    pub answer: Answer,
    asked: u64,
}

impl Folders {
    /// Go to `step` and ask the computer for it; an answer to an earlier screen is dropped.
    pub fn go(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.answer = Answer::Asking;
        self.asked += 1;
        let n = self.asked;
        let (cmd, args) = match &self.step {
            Step::Start => ("projects_list", json!({})),
            Step::Browse(None) => ("dir_list", json!({})),
            Step::Browse(Some(path)) => ("dir_list", json!({ "path": path })),
        };
        let Some(api) = nova_data::api(cx) else {
            self.answer = self.read(sample(cmd, &args), cx);
            cx.refresh_windows();
            return;
        };
        let key = self.key.clone();
        // GPUI's background executor, as `probe_new_folder`: the call waits on the network.
        let task: Task<Result<Value, String>> = cx.background_executor().spawn(async move { api.env_call(&key, cmd, args) });
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |f, cx| {
                if f.asked == n {
                    f.answer = f.read(got, cx);
                    cx.refresh_windows();
                }
            });
        })
        .detach();
        cx.refresh_windows();
    }

    fn read(&self, got: Result<Value, String>, cx: &App) -> Answer {
        let v = match got {
            Ok(v) => v,
            Err(e) => return Answer::Failed(e),
        };
        match &self.step {
            // As many rows as one `dir_list` gives, whatever the other computer sent; each path once.
            Step::Start => {
                let Ok(projects) = serde_json::from_value::<Vec<EnvProject>>(v["projects"].clone()) else {
                    return Answer::Failed(UNREADABLE.into());
                };
                let work = super::add::device_folder(&self.key, cx).map(|(name, path)| Folder { name, path });
                let mut seen = std::collections::HashSet::new();
                let folders = (work.into_iter().chain(projects.into_iter().map(|p| Folder { name: p.name, path: p.path })))
                    .filter(|f| seen.insert(f.path.clone()))
                    .take(DIR_MAX)
                    .collect();
                Answer::Here { folders, parent: None }
            }
            Step::Browse(_) => match serde_json::from_value::<EnvDir>(v) {
                Ok(d) => Answer::Here { folders: d.entries.into_iter().filter(|e| e.dir).take(DIR_MAX).map(|e| Folder { name: e.name, path: e.path }).collect(), parent: d.parent },
                Err(_) => Answer::Failed(UNREADABLE.into()),
            },
        }
    }

    /// Where Back goes from here: the folder above, the roots, then the first screen.
    fn back(&self) -> Option<Step> {
        match (&self.step, &self.answer) {
            (Step::Start, _) => None,
            (Step::Browse(None), _) => Some(Step::Start),
            (Step::Browse(Some(_)), Answer::Here { parent: Some(p), .. }) => Some(Step::Browse(Some(p.clone()))),
            (Step::Browse(Some(_)), _) => Some(Step::Browse(None)),
        }
    }
}

/// Open the sheet for the linked computer `key` (named `name`) at `step`; a folder picked there becomes the new
/// thread's folder on that computer.
pub fn open(key: String, name: SharedString, step: Step, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Entity<Folders> {
    let state = cx.new(|cx| {
        let mut f = Folders { key, name, view: view.downgrade(), step: Step::Start, answer: Answer::Asking, asked: 0 };
        f.go(step, cx);
        f
    });
    let s = state.clone();
    nova_kit::overlays::open(Overlay::sheet(SHEET, TOP, dialog::NARROW, move |window, cx| sheet(&s, window, cx)), window, cx);
    state
}

fn title(name: &SharedString, step: &Step) -> SharedString {
    match step {
        Step::Start => format!("Folders on {name}").into(),
        Step::Browse(None) => name.clone(),
        Step::Browse(Some(path)) => path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(path).to_string().into(),
    }
}

fn sheet(state: &Entity<Folders>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let (name, step, answer, back) = {
        let f = state.read(cx);
        (f.name.clone(), f.step.clone(), f.answer.clone(), f.back())
    };
    let mut list = div().flex().flex_col();
    let quiet = |words: String| div().h(u(ROW_H)).px(u(sp_4)).flex().items_center().child(label(words, Role::BODY, t.text3));
    match &answer {
        Answer::Asking => list = list.child(quiet(format!("Asking {name}")).debug_selector(|| format!("{SHEET}-asking"))),
        Answer::Failed(words) => list = list.child(div().px(u(sp_4)).debug_selector(|| format!("{SHEET}-failed")).child(label(words.clone(), Role::BODY, t.text2).whitespace_normal())),
        Answer::Here { folders, .. } => {
            if folders.is_empty() {
                let none = if step == Step::Start { format!("{name} has no projects yet") } else { "No folders here".to_string() };
                list = list.child(quiet(none).debug_selector(|| format!("{SHEET}-empty")));
            }
            for (i, f) in folders.iter().enumerate() {
                let (s, f2) = (state.clone(), f.clone());
                let pick = step == Step::Start;
                list = list.child(row(format!("{SHEET}-row-{i}"), "folder", f.name.clone().into(), Some(tip(&f.path)), move |w, cx| {
                    if pick {
                        choose(&s, &f2, w, cx);
                    } else {
                        s.update(cx, |s, cx| s.go(Step::Browse(Some(f2.path.clone())), cx));
                    }
                }, window, cx));
            }
        }
    }
    if step == Step::Start && !matches!(answer, Answer::Asking) {
        let s = state.clone();
        list = list.child(row(format!("{SHEET}-browse"), "folder-open", "Browse folders".into(), None, move |_, cx| s.update(cx, |s, cx| s.go(Step::Browse(None), cx)), window, cx));
    }
    let body = div().id(format!("{SHEET}-list")).max_h(u(ROW_H * LIST_ROWS)).overflow_y_scroll().child(list);
    let mut primary = None;
    let mut quiet_actions = Vec::new();
    if let Answer::Failed(_) = answer {
        let (s, again) = (state.clone(), step.clone());
        primary = Some((format!("{SHEET}-retry"), Button::primary(format!("{SHEET}-retry-button"), "Try again").on_click(move |_, _, cx| s.update(cx, |s, cx| s.go(again.clone(), cx)))));
    } else if let (Step::Browse(Some(path)), Answer::Here { .. }) = (&step, &answer) {
        let (s, here) = (state.clone(), Folder { name: title(&name, &step).to_string(), path: path.clone() });
        primary = Some((format!("{SHEET}-use"), Button::primary(format!("{SHEET}-use-button"), "Use this folder").on_click(move |_, w, cx| choose(&s, &here, w, cx))));
    }
    if let Some(to) = back {
        let s = state.clone();
        quiet_actions.push((format!("{SHEET}-back"), Button::secondary(format!("{SHEET}-back-button"), "Back").on_click(move |_, _, cx| s.update(cx, |s, cx| s.go(to.clone(), cx)))));
    }
    let foot = if primary.is_some() || !quiet_actions.is_empty() { dialog::foot(&format!("{SHEET}-foot"), quiet_actions, primary) } else { div().pb(u(dialog::PAD)) };
    dialog::shell(SHEET, title(&name, &step), None, dialog::body().child(body), foot, cx).into_any_element()
}

/// One folder row: its glyph and name; the full path, when it has one, on hover only.
fn row(sel: String, glyph: &'static str, words: SharedString, tip: Option<String>, on: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id = ElementId::Name(sel.clone().into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let el = div()
        .id(id)
        .debug_selector(move || sel)
        .h(u(ROW_H))
        .px(u(sp_4))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .rounded(u(radius::ROW))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| on(w, cx))
        .child(icon(glyph, GLYPH, t.text2))
        .child(div().flex_1().min_w_0().child(label(words, Role::BODY, t.text1).truncate()));
    match tip {
        Some(path) => el.kit_tooltip(path).into_any_element(),
        None => el.into_any_element(),
    }
}

/// `f` becomes the new thread's folder on the sheet's computer, and the sheet closes. New may have left that computer
/// while the sheet was open (a folder's remembered computer came back): then nothing changes, so a path there never
/// becomes a folder on another computer.
fn choose(state: &Entity<Folders>, f: &Folder, window: &mut Window, cx: &mut App) {
    let (view, key) = {
        let s = state.read(cx);
        (s.view.clone(), s.key.clone())
    };
    let (name, path) = (f.name.clone(), f.path.clone());
    nova_kit::overlays::close(window, cx);
    let _ = view.update(cx, |v, cx| {
        if v.new_computer.as_ref().is_some_and(|(k, _)| *k == key) {
            v.use_device_folder(name, path, cx);
        }
    });
}

/// Scenes and tests with nothing connected: a computer with two projects in a home of its own.
fn sample(cmd: &str, args: &Value) -> Result<Value, String> {
    let dir = |path: Option<&str>, parent: Option<&str>, names: &[&str]| {
        let entries: Vec<Value> = names.iter().map(|n| json!({ "name": n, "path": format!("{}/{n}", path.unwrap_or("/Users")), "dir": true })).collect();
        json!({ "path": path, "parent": parent, "entries": entries, "more": false })
    };
    Ok(match (cmd, args["path"].as_str()) {
        ("projects_list", _) => json!({ "projects": [
            { "name": "site", "path": "/Users/ana/code/site", "remote": null },
            { "name": "api", "path": "/Users/ana/code/api", "remote": null },
        ] }),
        ("dir_list", None) => dir(None, None, &["ana"]),
        ("dir_list", Some("/Users/ana")) => dir(Some("/Users/ana"), None, &["code", "Documents"]),
        ("dir_list", Some("/Users/ana/code")) => dir(Some("/Users/ana/code"), Some("/Users/ana"), &["api", "site"]),
        ("dir_list", Some(other)) => dir(Some(other), None, &[]),
        _ => return Err("Nothing to answer here.".into()),
    })
}

thread_local! {
    /// Scenes 101r and 101rb: open the sheet on this screen as New first draws.
    pub static STAGE: std::cell::RefCell<Option<Step>> = const { std::cell::RefCell::new(None) };
}

/// The staged sheet, once New has drawn (`start_block`).
pub fn open_staged(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    let Some(step) = STAGE.with(|s| s.borrow_mut().take()) else { return };
    let v = view.clone();
    window.defer(cx, move |w, cx| {
        if let Some((key, name)) = v.read(cx).new_computer.clone() {
            open(key, name, step, &v, w, cx);
        }
    });
}

#[cfg(test)]
#[path = "remote_folders_tests.rs"]
mod tests;
