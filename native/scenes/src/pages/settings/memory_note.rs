//! Memory's "New note" (the sheet the page's Notes head opens) and a note's Edit (the same sheet with its text;
//! its topic and place stay: `memory_edit` changes the text only). A new note names its topic and where it lives:
//! "Personal" (the person's own layer, which every turn gets), the team workspace's shared memory, or one
//! project's; it saves through `memory_remember`. The typed text is scanned for secrets as the sheet draws
//! (`memory_scan_secrets`, the back end's own detector): one found is said in one plain line and Save stays
//! off until it is out. Without a back end (the scenes' sample) the sheet draws and saves nothing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, App, AppContext, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Window,
};
use nova_data::Api;
use nova_kit::controls::card as kcard;
use nova_kit::controls::{dialog, Segmented, TextField};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay};
use nova_kit::typeface::{label, Role};
use nova_kit::units::sp_2;
use nova_kit::{u, ActiveTheme};

use super::real::{self, NoteRow};
use super::state::update;

/// The overlay's id, top and width (the settings sheets' measures, the checks' 90 and 480).
const SHEET: &str = "memory-note-sheet";
const SHEET_TOP: f32 = 90.;
const SHEET_W: f32 = dialog::WIDTH;

/// The fields of one open sheet, kept by the opener so its save reaches them.
struct Form {
    note: Entity<TextField>,
    topic: Entity<TextField>,
    /// (label, place): "Personal" first, then the team workspace, then each project's name.
    scopes: Vec<(SharedString, Where)>,
    scope: usize,
    /// The note this edits (`memory_edit`); `None` for a new one (`memory_remember`).
    editing: Option<NoteRow>,
    /// A refusal the sheet shows.
    error: Option<SharedString>,
}

thread_local! {
    /// The open sheet's form, so a redraw and Save reach the same fields.
    static OPEN: RefCell<Option<Rc<RefCell<Form>>>> = const { RefCell::new(None) };
}

fn field(placeholder: &'static str, cx: &mut App) -> Entity<TextField> {
    let f = cx.new(|cx| TextField::new(placeholder, Role::BODY, cx));
    // Typing changes whether Save is allowed: the sheet draws the button's dimmed state from the fields.
    f.update(cx, |f, _| f.on_change(|_, w, _| w.refresh()));
    f
}

fn boxed(field: &Entity<TextField>, cx: &App) -> Div {
    dialog::field(field, cx)
}

fn text(f: &Entity<TextField>, cx: &App) -> String {
    f.read(cx).text().trim().to_string()
}

/// The typed text holds a secret the scanner flags (a key, a token, a private key block, a `password=`
/// value; not an email address): the sheet's one line and what holds Save off.
fn has_secret(f: &Entity<TextField>, cx: &App) -> bool {
    Api::memory_scan_secrets(f.read(cx).text().to_string()).count > 0
}

/// Save is allowed once the note has text and, for a new one, a topic; a secret found holds it off.
fn ready(form: &Form, cx: &App) -> bool {
    if text(&form.note, cx).is_empty() || has_secret(&form.note, cx) {
        return false;
    }
    form.editing.is_some() || !text(&form.topic, cx).is_empty()
}

/// Save: `memory_edit` for an open note, `memory_remember` for a new one; each a store call on this thread.
/// A refusal stays in the sheet; on success the sheet closes and the page reads the notes again.
fn save(api: Option<Arc<Api>>, form: Rc<RefCell<Form>>, w: &mut Window, cx: &mut App) {
    let Some(api) = api else {
        return overlays::close(w, cx);
    };
    // Enter in a field submits as well as the button: the same rule that holds the button off (a secret, no text)
    // holds this off too, so a secret is never saved by a key.
    if !ready(&form.borrow(), cx) {
        return;
    }
    let r = {
        let f = form.borrow();
        let body = text(&f.note, cx);
        match &f.editing {
            Some(n) => real::edit(&api, &n.uid, &body),
            None => match f.scopes[f.scope].1.clone() {
                Where::Personal => real::remember(&api, &text(&f.topic, cx), &body, None, true),
                Where::Team(ws) => real::remember_in(&api, &ws, &text(&f.topic, cx), &body),
                Where::Project(p) => real::remember(&api, &text(&f.topic, cx), &body, Some(p), false),
            },
        }
    };
    match r {
        Ok(()) => {
            overlays::close(w, cx);
            update(w, cx, |s| s.memory_stale());
        }
        Err(e) => {
            form.borrow_mut().error = Some(e.into());
            w.refresh();
        }
    }
}

/// Where a new note lives.
#[derive(Clone, Debug, PartialEq)]
enum Where {
    Personal,
    /// A team workspace's shared memory, by its id.
    Team(String),
    /// A project's own layer, by its folder.
    Project(String),
}

/// The sheet over the page (`api` is the person's; the sample's `None` draws and closes on Save). `editing`
/// opens it as Edit with the note's own text. `team` is the team workspace a new note can go to, (id, name), and
/// `on_team` starts the sheet on it (the page is on its Workspace side).
pub fn open(api: Option<Arc<Api>>, editing: Option<NoteRow>, team: Option<(String, SharedString)>, on_team: bool, window: &mut Window, cx: &mut App) {
    let mut scopes: Vec<(SharedString, Where)> = vec![(SharedString::from("Personal"), Where::Personal)];
    let teamed = team.is_some();
    scopes.extend(team.map(|(id, name)| (name, Where::Team(id))));
    if let Some(a) = &api {
        scopes.extend(real::note_scopes(a).into_iter().filter_map(|(name, p)| Some((name, Where::Project(p?)))));
    }
    let form = Rc::new(RefCell::new(Form {
        note: field("Keep the free tier capped at 3 seats", cx),
        topic: field("Pricing", cx),
        scopes,
        scope: usize::from(teamed && on_team),
        editing,
        error: None,
    }));
    if let Some(n) = &form.borrow().editing {
        let text = n.text.clone();
        form.borrow().note.update(cx, |f, cx| f.set_text(text, cx));
    }
    OPEN.with(|o| *o.borrow_mut() = Some(form.clone()));
    let save_: Rc<dyn Fn(&mut Window, &mut App)> = {
        let (api, form) = (api.clone(), form.clone());
        Rc::new(move |w, cx| save(api.clone(), form.clone(), w, cx))
    };
    {
        let f = form.borrow();
        for field in [&f.note, &f.topic] {
            let save_ = save_.clone();
            field.update(cx, |f, _| f.on_submit(move |_, w, cx| save_(w, cx)));
        }
    }
    let editing = form.borrow().editing.is_some();
    let first = form.borrow().note.clone();
    let content = Overlay::sheet(SHEET, SHEET_TOP, SHEET_W, move |_, cx| {
        let t = cx.theme().clone();
        let f = form.clone();
        let form_read = f.borrow();
        let word = |w: &'static str| label(w, Role::SECONDARY, t.text2);
        let mut body = dialog::body();
        if form_read.editing.is_none() {
            body = body
                .child(word("Topic"))
                .child(
                    div()
                        .debug_selector(|| "memory-note-topic".into())
                        .child(boxed(&form_read.topic, cx)),
                )
                .child(word("Where"))
                .child(
                    div().debug_selector(|| "memory-note-scope".into()).child(
                        Segmented::view(
                            "memory-note-scope",
                            form_read.scopes.iter().map(|s| s.0.clone()),
                            form_read.scope,
                        )
                        .on_change({
                            let f = f.clone();
                            move |i, w, _| {
                                f.borrow_mut().scope = i;
                                w.refresh();
                            }
                        }),
                    ),
                );
        }
        body = body.child(word("Note")).child(
            div()
                .debug_selector(|| "memory-note-text".into())
                .child(boxed(&form_read.note, cx)),
        );
        if has_secret(&form_read.note, cx) {
            body = body.child(
                div()
                    .debug_selector(|| "memory-note-secret".into())
                    .flex()
                    .items_center()
                    .gap(u(sp_2))
                    .child(icon("x", 12., t.bad_text))
                    .child(label(
                        "That looks like a secret: take it out to save",
                        Role::SECONDARY,
                        t.bad_text,
                    )),
            );
        } else if let Some(e) = &form_read.error {
            body = body.child(
                div()
                    .debug_selector(|| "memory-note-error".into())
                    .flex()
                    .items_center()
                    .gap(u(sp_2))
                    .child(icon("x", 12., t.bad_text))
                    .child(label(e.clone(), Role::SECONDARY, t.bad_text)),
            );
        }
        let allowed = ready(&form_read, cx);
        let b = kcard::primary("memory-note-save", "Save");
        let b = if allowed {
            b.on_click({
                let save_ = save_.clone();
                move |_, w, cx| save_(w, cx)
            })
        } else {
            b.disabled()
        };
        drop(form_read);
        let cancel = kcard::quiet("memory-note-cancel", "Cancel")
            .on_click(|_, w, cx| overlays::close(w, cx));
        let foot = dialog::foot("memory-note-foot", [("memory-note-cancel".to_string(), cancel)], Some(("memory-note-save".to_string(), b)));
        dialog::shell("memory-note", if editing { "Edit note" } else { "New note" }, None, body, foot, cx).debug_selector(|| "memory-note-card".into()).into_any_element()
    })
    .on_close(|_, cx| {
        // The note field can hold what the scanner flagged: wipe it now, not when its last handle drops
        // (the secrets rule mcp_add.rs keeps).
        if let Some(f) = OPEN.with(|o| o.borrow_mut().take()) {
            f.borrow().note.update(cx, |f, cx| f.set_text("", cx));
        }
    });
    overlays::open(content, window, cx);
    window.focus(&first.focus_handle(cx), cx);
}
