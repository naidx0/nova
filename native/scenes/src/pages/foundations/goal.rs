//! Set a goal: a sheet with the goal and its steps, one step field at first and Add step for the
//! next (few things at a time). Save writes it with `goal_set` on the thread the window shows; on New
//! thread (no thread yet) it makes the thread first, titled as the goal, and opens it. On the sample
//! the goal goes to whoever asked (`on_saved`).

use std::rc::Rc;

use gpui::{div, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Window};
use nova_data::sequence_core::goals::{GoalStep, StepState};
use nova_kit::controls::{dialog, Button, TextField};
use nova_kit::units::sp_2;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_shell::Route;

use crate::Nova;

pub const ID: &str = "goal-editor";
/// Steps the sheet offers at most (Add step stops there).
pub const MAX_STEPS: usize = 6;

/// Where the goal goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A stored thread.
    Thread(i64),
    /// New thread: the thread is made on Save.
    New,
    /// The sample (scenes, tests): the caller keeps it.
    Sample,
}

/// What a saved goal reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub thread: Option<i64>,
    pub title: String,
    pub steps: Vec<String>,
}

pub type OnSaved = Rc<dyn Fn(&Saved, &mut Window, &mut App)>;

/// The target for the window's route: the thread a channel route names, New thread's, or the sample.
pub fn target_of(route: &Route, cx: &App) -> Target {
    if nova_data::api(cx).is_none() {
        return Target::Sample;
    }
    match route {
        Route::Channel(k) | Route::Thread(_, k) => crate::real::thread_id(k).map(Target::Thread).unwrap_or(Target::New),
        Route::Surface(host, _) => target_of(host, cx),
        _ => Target::New,
    }
}

/// Writes the goal. Returns the thread it is on (made here for New thread).
pub fn save(target: &Target, title: &str, steps: &[String], cx: &mut App) -> Result<Option<i64>, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Add the goal".into());
    }
    let steps: Vec<GoalStep> = steps
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .enumerate()
        .map(|(i, s)| GoalStep { id: format!("s{}", i + 1), text: s.to_string(), owner: None, state: StepState::Waiting })
        .collect();
    let Some(api) = nova_data::api(cx) else { return Ok(None) };
    let id = match target {
        Target::Thread(id) => *id,
        Target::New | Target::Sample => {
            let agent = api.pilot_defaults_get().ok().and_then(|d| d.agent).filter(|a| !a.is_empty()).unwrap_or_else(|| "claude".into());
            api.create_thread(title.to_string(), agent, None, None, None)?
        }
    };
    api.goal_set(id, title, steps).map_err(|e| e.message)?;
    Ok(Some(id))
}

/// The sheet's state.
pub struct GoalEditor {
    pub title: Entity<TextField>,
    pub steps: Vec<Entity<TextField>>,
    target: Target,
    on_saved: Option<OnSaved>,
}

impl GoalEditor {
    fn add_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        let n = self.steps.len() + 1;
        let f = cx.new(|cx| TextField::new(format!("Step {n}"), Role::BODY, cx));
        let me = cx.entity();
        f.update(cx, |f, _| f.on_submit(move |_, w, cx| submit(&me, w, cx)));
        window.focus(&f.focus_handle(cx), cx);
        self.steps.push(f);
        cx.notify();
    }
}

/// Saves the sheet: closes it, opens the thread it went to, and tells the asker.
pub fn submit(editor: &Entity<GoalEditor>, window: &mut Window, cx: &mut App) {
    let (title, steps, target, on_saved) = {
        let e = editor.read(cx);
        (e.title.read(cx).text().to_string(), e.steps.iter().map(|s| s.read(cx).text().to_string()).collect::<Vec<_>>(), e.target.clone(), e.on_saved.clone())
    };
    if title.trim().is_empty() {
        let h = editor.read(cx).title.focus_handle(cx);
        return window.focus(&h, cx);
    }
    match save(&target, &title, &steps, cx) {
        Ok(thread) => {
            overlays::close(window, cx);
            if target == Target::New {
                if let (Some(id), Some(Some(nova))) = (thread, window.root::<Nova>()) {
                    let route = match nova_data::api(cx) {
                        Some(api) => crate::real::route_of(&api, id),
                        None => Route::Channel(crate::real::thread_key(id).into()),
                    };
                    nova.update(cx, |v, cx| {
                        v.route = route;
                        cx.notify();
                    });
                }
            }
            let saved = Saved { thread, title: title.trim().to_string(), steps: steps.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect() };
            if let Some(f) = on_saved {
                f(&saved, window, cx);
            }
        }
        Err(e) => overlays::toast(Toast::error(e), cx),
    }
    window.refresh();
}

impl Render for GoalEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let me = cx.entity();
        let boxed = |f: &Entity<TextField>| dialog::field(f, cx);
        let mut steps = div().flex().flex_col().gap(u(dialog::ROW_GAP));
        for s in &self.steps {
            steps = steps.child(boxed(s));
        }
        let named = !self.title.read(cx).text().trim().is_empty();
        let (adder, saver) = (me.clone(), me.clone());
        let add = Button::new("goal-add-step", nova_kit::controls::ButtonKind::Text).icon("plus").label("Add step");
        let add = if self.steps.len() < MAX_STEPS { add.on_click(move |_, w, cx| adder.update(cx, |e, cx| e.add_step(w, cx))) } else { add.disabled() };
        let save = nova_kit::controls::card::primary("goal-save", "Set goal");
        let save = if named { save.on_click(move |_, w, cx| submit(&saver, w, cx)) } else { save.disabled() };
        let body = dialog::body()
            .child(boxed(&self.title))
            .child(label("Steps", Role::LABEL, t.text3).mt(u(sp_2)))
            .child(steps)
            // Add step belongs to the steps it adds to; the foot is the sheet's decision row alone.
            .child(div().flex().child(div().debug_selector(|| "goal-add-step".into()).child(add)));
        let cancel = nova_kit::controls::card::quiet("goal-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let foot = dialog::foot("goal-foot", [("goal-cancel".to_string(), cancel)], Some(("goal-save".to_string(), save)));
        dialog::shell("goal", "Set a goal", None, body, foot, cx)
    }
}

/// Opens the goal editor for `target`, the title filled with `initial` (what the composer held).
pub fn open(target: Target, initial: impl Into<SharedString>, on_saved: Option<OnSaved>, window: &mut Window, cx: &mut App) -> Entity<GoalEditor> {
    let title = cx.new(|cx| TextField::new("Goal", Role::BODY, cx).with_text(initial));
    let first = cx.new(|cx| TextField::new("Step 1", Role::BODY, cx));
    let editor = cx.new(|_| GoalEditor { title: title.clone(), steps: vec![first.clone()], target, on_saved });
    for f in [&title, &first] {
        let e = editor.clone();
        f.update(cx, |f, _| f.on_submit(move |_, w, cx| submit(&e, w, cx)));
    }
    // Set goal follows the title as it is typed.
    let e = editor.clone();
    title.update(cx, |f, _| f.on_change(move |_, _, cx| e.update(cx, |_, cx| cx.notify())));
    let (view, keys) = (editor.clone(), editor.clone());
    // Tab and Shift+Tab move through the sheet's fields (a modal keeps the keyboard inside it).
    let sheet = Overlay::sheet(ID, 120., dialog::WIDTH, move |_, _| view.clone().into_any_element()).on_key(move |ev, w, cx| {
        let k = &ev.keystroke;
        if k.key != "tab" || k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return false;
        }
        let fields: Vec<_> = {
            let e = keys.read(cx);
            std::iter::once(&e.title).chain(e.steps.iter()).map(|f| f.focus_handle(cx)).collect()
        };
        let at = fields.iter().position(|h| h.is_focused(w)).unwrap_or(0);
        let n = fields.len() as i32;
        let next = (at as i32 + if k.modifiers.shift { -1 } else { 1 }).rem_euclid(n) as usize;
        w.focus(&fields[next], cx);
        true
    });
    overlays::open(sheet, window, cx);
    window.focus(&title.focus_handle(cx), cx);
    editor
}

/// Opens the goal editor for the thread the window shows (New thread makes one on Save).
pub fn open_for_window(initial: impl Into<SharedString>, on_saved: Option<OnSaved>, window: &mut Window, cx: &mut App) -> Option<Entity<GoalEditor>> {
    let route = window.root::<Nova>().flatten().map(|n| n.read(cx).route.clone())?;
    let target = target_of(&route, cx);
    Some(open(target, initial, on_saved, window, cx))
}

/// "Set a goal" heads its card in the one pop-up title (it was the 12 px section label, smaller than the 14 px
/// fields under it).
pub const HEAD_ROLE: Role = dialog::TITLE;


#[cfg(test)]
mod head_tests {
    use super::*;

    /// "Set a goal" heads the card, so it is no smaller than the body fields under it.
    #[test]
    fn set_a_goal_is_no_smaller_than_its_fields() {
        assert!(HEAD_ROLE.size >= Role::BODY.size, "head {} under the body {}", HEAD_ROLE.size, Role::BODY.size);
    }
}
