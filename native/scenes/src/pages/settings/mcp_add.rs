//! Settings > Tools "Add MCP server" (the dialog 614's bar button opens): the person's own MCP server added by hand,
//! in the same step dialog as Add provider (`master_detail::dialog`: one shared component). Server: a name
//! and the way it is reached; Connection: a Command plus its arguments, or an https URL; Secrets: any it needs (a name
//! and a value each: the values go straight to the OS credential store as `SecretValue`, never into the store's
//! profile, a log or a drawn-back field). Save adds the connector (`connector_add`) off the UI thread, then counts its tools
//! (`connector_test`): the new row lists it with what the count found, or why it failed. Save switches it on for every
//! agent, as the catalogue's Connect does. A refusal stays in the sheet.
//! Without a back end (the scenes' sample) the sheet draws and saves nothing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, App, AppContext, Div, ElementId, Entity, Focusable, Global, InteractiveElement,
    IntoElement, ParentElement, SharedString, Styled, Window,
};
use nova_data::seq_shell::connectors::TestResult;
use nova_data::sequence_core::connectors::{Draft, Kind, Place, SecretValue};
use nova_data::Api;
use nova_kit::controls::card as kcard;
use nova_kit::controls::{Button, ButtonKind, Segmented, TextField};
use nova_kit::icons::icon;
use nova_kit::overlays;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_4, sp_5};
use nova_kit::{u, ActiveTheme};

use super::state::update;

/// The overlay's id (what `overlays::is_open` asks for).
const SHEET: &str = "mcp-add-sheet";
/// A secret's field box, as the dialog's fields are boxed.
const FIELD_H: f32 = nova_kit::units::sp_16;
/// The dialog's steps.
pub const STEPS: [&str; 3] = ["Server", "Connection", "Secrets"];

/// The way a server is reached: the segmented control's words, each its `Draft::kind`.
const KINDS: [(&str, Kind); 2] = [("Command", Kind::Stdio), ("URL", Kind::Http)];

/// While the count is out after a save, the new row's line.
const CHECKING: &str = "Checking\u{2026}";

/// The fields of one open sheet, kept by the opener so its save and its tests can reach them.
struct Form {
    name: Entity<TextField>,
    command: Entity<TextField>,
    args: Entity<TextField>,
    url: Entity<TextField>,
    /// (key, value) field pairs; the value fields are secure.
    secrets: Vec<(Entity<TextField>, Entity<TextField>)>,
    /// The segmented control's pick (`KINDS`).
    kind: usize,
    /// A refusal the dialog shows, and whether a save is in flight.
    error: Option<SharedString>,
    busy: bool,
    /// 0 Server, 1 Connection, 2 Secrets.
    step: usize,
}

/// What the first count after a save found, by connector id: [`CHECKING`], then "12 tools" or why it failed. A row of
/// the page reads it over the server's usual line.
#[derive(Default)]
pub struct Fresh(std::collections::HashMap<String, SharedString>);
impl Global for Fresh {}

/// The line the row of connector `id` says instead of its purpose, while its first count is news.
pub fn fresh(id: &str, cx: &App) -> Option<SharedString> {
    cx.try_global::<Fresh>().and_then(|f| f.0.get(id).cloned())
}

/// Whether connector `id`'s count is under way.
pub fn checking(id: &str, cx: &App) -> bool {
    fresh(id, cx).is_some_and(|l| l == CHECKING)
}

/// Count connector `id`'s tools now, off the window's thread ([`CHECKING`] meanwhile), then say what it found on its
/// row and read the page again: Save's first count, and Try again on a server that did not answer.
pub fn recount(api: Arc<Api>, id: String, handle: gpui::AnyWindowHandle, cx: &mut App) {
    say(&id, CHECKING, cx);
    cx.spawn(async move |cx| {
        let job = nova_data::seq_shell::rt::spawn({
            let id = id.clone();
            async move { api.connector_test(id).await }
        });
        let line = job
            .await
            .map(|r| r.map(counted).unwrap_or_else(|e| e.into()))
            .unwrap_or_else(|e| e.to_string().into());
        cx.update(|cx| {
            say(&id, line, cx);
            let _ = handle.update(cx, |_, w, cx| update(w, cx, |s| s.reload()));
        });
    })
    .detach();
}

fn say(id: &str, line: impl Into<SharedString>, cx: &mut App) {
    cx.default_global::<Fresh>()
        .0
        .insert(id.to_string(), line.into());
    cx.refresh_windows();
}

thread_local! {
    /// The open sheet's form, so a redraw, Save and the tests all reach the same fields.
    static OPEN: RefCell<Option<Rc<RefCell<Form>>>> = const { RefCell::new(None) };
}

fn field(placeholder: &'static str, cx: &mut App) -> Entity<TextField> {
    let f = cx.new(|cx| TextField::new(placeholder, Role::BODY, cx));
    // Typing changes whether Save is allowed: the sheet draws the button's dimmed state from the fields.
    f.update(cx, |f, _| f.on_change(|_, w, _| w.refresh()));
    f
}

fn boxed(field: &Entity<TextField>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(FIELD_H))
        .px(u(sp_5))
        .flex()
        .items_center()
        .rounded(u(sp_4))
        .bg(t.input_bg)
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_input)
        .child(field.clone())
}

fn text(f: &Entity<TextField>, cx: &App) -> String {
    f.read(cx).text().trim().to_string()
}

/// Save is allowed once the connector has a name and a way to be reached (a command or a URL); secrets and the
/// address itself are the back end's `validate` to refuse, said in the dialog.
fn ready(form: &Form, cx: &App) -> bool {
    step_done(form, 0, cx) && step_done(form, 1, cx)
}

/// Whether step `i` has what Next needs: Server a name, Connection a command or a URL. Secrets are optional.
fn step_done(form: &Form, i: usize, cx: &App) -> bool {
    match i {
        0 => !text(&form.name, cx).is_empty(),
        1 => match KINDS[form.kind].1 {
            Kind::Stdio => !text(&form.command, cx).is_empty(),
            Kind::Http => !text(&form.url, cx).is_empty(),
        },
        _ => true,
    }
}

/// Next (or Enter in a field): the following step once this one is done, Save on the last.
fn advance(save: &Rc<dyn Fn(&mut Window, &mut App)>, form: &Rc<RefCell<Form>>, w: &mut Window, cx: &mut App) {
    let (step, done) = {
        let f = form.borrow();
        (f.step, step_done(&f, f.step, cx))
    };
    if step >= 2 {
        return save(w, cx);
    }
    if done {
        go(form, step + 1, w, cx);
    }
}

/// Moves to step `i` and puts the cursor in its first field.
fn go(form: &Rc<RefCell<Form>>, i: usize, w: &mut Window, cx: &mut App) {
    let first = {
        let mut f = form.borrow_mut();
        f.step = i;
        f.error = None;
        match (i, KINDS[f.kind].1) {
            (0, _) => Some(f.name.clone()),
            (1, Kind::Stdio) => Some(f.command.clone()),
            (1, Kind::Http) => Some(f.url.clone()),
            _ => None,
        }
    };
    if let Some(field) = first {
        w.focus(&field.focus_handle(cx), cx);
    }
    w.refresh();
}

fn draft(form: &Form, cx: &App) -> Draft {
    let kind = KINDS[form.kind].1;
    Draft {
        name: text(&form.name, cx),
        kind,
        command: (kind == Kind::Stdio)
            .then(|| text(&form.command, cx))
            .unwrap_or_default(),
        args: (kind == Kind::Stdio)
            .then(|| {
                text(&form.args, cx)
                    .split_whitespace()
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        url: (kind == Kind::Http)
            .then(|| text(&form.url, cx))
            .unwrap_or_default(),
    }
}

/// The secrets the sheet holds: env values for a command, headers for a URL. A half-filled pair goes through so the
/// back end's `validate` can say what is missing; the value is never trimmed (it is the secret).
fn secrets(form: &Form, cx: &App) -> Vec<SecretValue> {
    let place = if KINDS[form.kind].1 == Kind::Http {
        Place::Header
    } else {
        Place::Env
    };
    form.secrets
        .iter()
        .filter_map(|(k, v)| {
            let (key, value) = (text(k, cx), v.read(cx).text().to_string());
            if key.is_empty() && value.is_empty() {
                return None;
            }
            Some(SecretValue { key, place, value })
        })
        .collect()
}

/// The count's result as the row's one line.
fn counted(t: TestResult) -> SharedString {
    match t.error {
        Some(e) => e.into(),
        None => {
            let n = t.tools.len();
            if n == 1 {
                "1 tool".into()
            } else {
                format!("{n} tools").into()
            }
        }
    }
}

/// Save: `connector_add` then `connector_test`, off the window's thread; each step lands back on it. The sheet keeps
/// a refusal; on success it closes and the connector's row carries the count's line.
fn save(api: Option<Arc<Api>>, form: Rc<RefCell<Form>>, w: &mut Window, cx: &mut App) {
    if form.borrow().busy {
        return;
    }
    let Some(api) = api else {
        return overlays::close(w, cx);
    };
    let (d, secrets) = {
        let f = form.borrow();
        (draft(&f, cx), secrets(&f, cx))
    };
    {
        let mut f = form.borrow_mut();
        f.busy = true;
        f.error = None;
    }
    w.refresh();
    let handle = w.window_handle();
    let job = nova_data::seq_shell::rt::spawn({
        let api = api.clone();
        async move {
            let c = api.connector_add(d, Some(secrets)).await?;
            // Adding a server is connecting it, as the catalogue's Connect is: every agent gets it.
            api.connector_set(c.id, "agents".into(), Some(true))
        }
    });
    cx.spawn(async move |cx| {
        let c = match job.await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(c) => c,
            Err(e) => {
                return cx.update(|cx| {
                    let _ = handle.update(cx, |_, w, _| {
                        let mut f = form.borrow_mut();
                        f.busy = false;
                        f.error = Some(e.into());
                        w.refresh();
                    });
                });
            }
        };
        cx.update(|cx| {
            let _ = handle.update(cx, |_, w, cx| {
                overlays::close(w, cx);
                update(w, cx, |s| s.reload());
            });
            recount(api, c.id, handle, cx);
        });
    })
    .detach();
}

/// The Add MCP server dialog over the page (`api` is the person's; the sample's `None` draws and closes on Save).
pub fn open(api: Option<Arc<Api>>, window: &mut Window, cx: &mut App) {
    use super::master_detail as md;
    let form = Rc::new(RefCell::new(Form {
        name: field("Filesystem", cx),
        command: field("npx", cx),
        args: field("-y @modelcontextprotocol/server-filesystem", cx),
        url: field("https://mcp.example.com", cx),
        secrets: Vec::new(),
        kind: 0,
        error: None,
        busy: false,
        step: 0,
    }));
    OPEN.with(|o| *o.borrow_mut() = Some(form.clone()));
    let save_: Rc<dyn Fn(&mut Window, &mut App)> = {
        let (api, form) = (api.clone(), form.clone());
        Rc::new(move |w, cx| save(api.clone(), form.clone(), w, cx))
    };
    {
        let f = form.borrow();
        for field in [&f.name, &f.command, &f.args, &f.url] {
            let (save_, form) = (save_.clone(), form.clone());
            field.update(cx, |f, _| f.on_submit(move |_, w, cx| advance(&save_, &form, w, cx)));
        }
    }
    let first = form.borrow().name.clone();
    let mut o = crate::pages::modal::overlay_plain(md::DIALOG_W, false, move |window, cx| {
        let t = cx.theme().clone();
        let f = form.clone();
        let form_read = f.borrow();
        let (kind, step) = (form_read.kind, form_read.step.min(2));
        let row = |id: &'static str, title: &'static str, desc: Option<&'static str>, control: gpui::AnyElement, last: bool, cx: &App| md::field_row(id, title, desc.map(SharedString::from), Some(div().debug_selector(move || id.into()).child(control).into_any_element()), last, cx);
        let mut body = div().flex().flex_col();
        match step {
            0 => {
                body = body
                    .child(row("mcp-add-name", "Name", Some("Shown in the tools list."), md::field_box(form_read.name.clone(), cx).into_any_element(), false, cx))
                    .child(row(
                        "mcp-add-kind",
                        "Reach it over",
                        Some("A command this computer runs, or a server's URL."),
                        Segmented::view("mcp-add-kind", KINDS.iter().map(|k| k.0), kind)
                            .on_change({
                                let f = f.clone();
                                move |i, w, _| {
                                    f.borrow_mut().kind = i;
                                    w.refresh();
                                }
                            })
                            .into_any_element(),
                        true,
                        cx,
                    ));
            }
            1 => match KINDS[kind].1 {
                Kind::Stdio => {
                    body = body
                        .child(row("mcp-add-command", "Command", Some("The program that starts the server."), md::field_box(form_read.command.clone(), cx).into_any_element(), false, cx))
                        .child(row("mcp-add-args", "Arguments", Some("Separated by spaces."), md::field_box(form_read.args.clone(), cx).into_any_element(), true, cx));
                }
                Kind::Http => {
                    body = body.child(row("mcp-add-url", "URL", Some("An https address."), md::field_box(form_read.url.clone(), cx).into_any_element(), true, cx));
                }
            },
            _ => {
                let says = if KINDS[kind].1 == Kind::Http { "Headers the server needs, kept in this computer's credential store." } else { "Environment variables the server needs, kept in this computer's credential store." };
                let head = kcard::title_detail(label("Secrets", Role::NAME, t.text1), Some(label(says, Role::SECONDARY, t.text3)));
                let mut list = div().px(u(md::DETAIL_PAD)).flex().flex_col().gap(u(sp_4)).child(head);
                for (i, (k, v)) in form_read.secrets.iter().enumerate() {
                    let remove = Button::icon_only(ElementId::Name(format!("mcp-add-secret-rm-{i}").into()), "x").on_click({
                        let f = f.clone();
                        move |_, w, _| {
                            f.borrow_mut().secrets.remove(i);
                            w.refresh();
                        }
                    });
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(sp_2))
                            .child(div().flex_1().min_w_0().debug_selector(move || format!("mcp-add-secret-key-{i}")).child(boxed(k, cx)))
                            .child(div().flex_1().min_w_0().debug_selector(move || format!("mcp-add-secret-value-{i}")).child(boxed(v, cx)))
                            .child(div().flex_none().debug_selector(move || format!("mcp-add-secret-rm-{i}")).child(remove)),
                    );
                }
                list = list.child(
                    div().debug_selector(|| "mcp-add-secret".into()).child(Button::setting("mcp-add-secret", "Add a secret", ButtonKind::Text).icon("plus").on_click({
                        let f = f.clone();
                        move |_, w, cx| {
                            let k = cx.new(|cx| TextField::new("Name", Role::BODY, cx));
                            let v = cx.new(|cx| TextField::new("Value", Role::BODY, cx).secure());
                            f.borrow_mut().secrets.push((k, v));
                            w.refresh();
                        }
                    })),
                );
                if let Some(e) = &form_read.error {
                    list = list.child(div().debug_selector(|| "mcp-add-error".into()).flex().items_center().gap(u(sp_2)).child(icon("x", 12., t.bad_text)).child(label(e.clone(), Role::SECONDARY, t.bad_text)));
                }
                body = body.child(list);
            }
        }
        let done = step_done(&form_read, step, cx);
        let (allowed, busy) = (ready(&form_read, cx) && !form_read.busy, form_read.busy);
        drop(form_read);
        let mut acts = Vec::new();
        if step == 0 {
            acts.push(md::foot_button("mcp-add-cancel", "Cancel", ButtonKind::Quiet, |w, cx| overlays::close(w, cx)));
        } else {
            let f = f.clone();
            acts.push(md::foot_button("mcp-add-back", "Back", ButtonKind::Quiet, move |w, cx| go(&f, step - 1, w, cx)));
        }
        if step < 2 {
            let f = f.clone();
            acts.push(md::foot_primary("mcp-add-next", "Next", done, move |w, cx| go(&f, step + 1, w, cx)));
        } else {
            let save_ = save_.clone();
            acts.push(md::foot_primary("mcp-add-save", if busy { "Adding\u{2026}" } else { "Add" }, allowed, move |w, cx| save_(w, cx)));
        }
        let stepper = md::stepper("mcp-add", &STEPS, step, window, cx);
        div()
            .debug_selector(|| "mcp-add-card".into())
            .child(md::dialog("mcp-add-dialog", "Add MCP server", Some("A server of your own, run on this computer or reached over the web.".into()), "mcp-add-close", stepper, body, md::dialog_foot(acts, cx), cx))
            .into_any_element()
    });
    o.id = SHEET.into();
    let o = o.on_close(|_, cx| {
        // The value fields are wiped now, not when their last handle drops (the secrets rule plugins.rs keeps).
        if let Some(f) = OPEN.with(|o| o.borrow_mut().take()) {
            for (_, v) in &f.borrow().secrets {
                v.update(cx, |v, cx| v.set_text("", cx));
            }
        }
    });
    // Over the Settings sheet, not in its place: closing the dialog returns to the same page (as Add provider).
    overlays::open_over(o, window, cx);
    window.focus(&first.focus_handle(cx), cx);
}
