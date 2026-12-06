//! 616 Sandboxes (where work runs, and the chosen one's settings) and 617 Devices (linked
//! computers and pairing). On the person's data Add, a row's pencil and the setup-script pencil open a sheet that
//! saves to the store (`sandbox_add`, `sandbox_set`), Open opens a sandbox's folder, Set up runs its setup script
//! after the approval rules (`Api::sandbox_setup`, asking the person when the rules would), Restart restarts this
//! computer's runner (`Api::sandbox_restart`) and the trash removes a sandbox the person added (`sandbox_remove`).
//! What has nothing to do there (Start, Set up for a sandbox nothing provides here, Restart for another machine) draws
//! inert.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::FluentBuilder, AnyElement, App, AppContext, Div, ElementId, Entity, Focusable, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::seq_shell::peers::devices::{device_pilot, DeviceEnded, DeviceJoin, DeviceList, DeviceRow, HeldReadRow, PairCode, Rejoin, SOME_COMPUTER};
use nova_data::seq_shell::peers::host::ON_HOST;
use nova_data::seq_shell::peers::RELAY_WAIT;
use nova_data::sequence_core::approval::Mode;
use nova_data::sequence_core::sandboxes::{Sandbox as Place, SandboxKind};
use nova_data::serde_json::{json, Value};
use nova_data::{Api, AppEvent};
use nova_kit::units::{sp_3, sp_4, sp_5, sp_6};
use nova_kit::controls::card as kcard;
use nova_kit::controls::dialog;
use nova_kit::controls::{signal_dot, Button, ButtonKind, Segmented, TextField, Toggle};
use nova_kit::overlays::{self, context::ContextMenuExt, Overlay, Toast};
use nova_kit::typeface::{label, mono, styled, Role};
use nova_kit::{u, ActiveTheme};

use super::data;
use super::{where_add, where_map};
use crate::computers::{device_form, this_form};
use crate::pages::home::platform::ago;
use crate::pages::surfaces::{self, Open};
use super::state::{ui, update};
use super::ui::{app_setting, app_switch, brand, column, device_icon, gap, glyph, line, more, row, open_section, table_head};

/// `el` with a selector tests click it by.
fn tagged(sel: String, el: impl IntoElement) -> AnyElement {
    div().debug_selector(move || sel.clone()).child(el).into_any_element()
}

/// The store's sandboxes as the page last read them. A read opens factory.json, so the page reads once and
/// again only when `sandboxes://changed` says the list moved (or after its own write), never per frame.
#[derive(Default)]
pub struct Places {
    list: Option<Vec<Place>>,
    /// How many times the store was read (tests count them).
    pub reads: usize,
    watching: Option<gpui::Subscription>,
}

impl Global for Places {}

/// The store's sandboxes (read on first use and after a change).
pub fn places(cx: &mut App) -> Vec<Place> {
    let Some(api) = nova_data::api(cx) else { return Vec::new() };
    if !cx.has_global::<Places>() {
        cx.set_global(Places::default());
    }
    if cx.global::<Places>().watching.is_none() {
        if let Some(bus) = nova_data::bus(cx) {
            let sub = cx.subscribe(&bus, |_, ev: &AppEvent, cx| {
                if ev.topic == "sandboxes://changed" {
                    forget_places(cx);
                    cx.refresh_windows();
                }
            });
            cx.global_mut::<Places>().watching = Some(sub);
        }
    }
    if cx.global::<Places>().list.is_none() {
        let list = api.sandboxes_list().unwrap_or_default();
        let p = cx.global_mut::<Places>();
        p.list = Some(list);
        p.reads += 1;
    }
    cx.global::<Places>().list.clone().unwrap_or_default()
}

/// The list moved (this page wrote it, or the store said so): the next draw reads it again.
pub fn forget_places(cx: &mut App) {
    if cx.has_global::<Places>() {
        cx.global_mut::<Places>().list = None;
    }
}

/// An error from a sandbox write, as one plain line for the person (`nova_data::plain_error`: a raw cause only in the
/// hover detail).
fn failed(message: impl Into<String>, cx: &mut App) {
    crate::pages::home::backend::fail(message, cx);
}

/// The sandboxes as the page draws them, the store's places behind them (same order, on the person's data) and the
/// chosen one.
fn sandbox_list(cx: &mut App) -> (Vec<data::Sandbox>, Vec<Place>, usize) {
    let stored = if ui(cx).real.is_some() { Some(places(cx)) } else { None };
    let all = ui(cx).sandboxes_from(stored.clone());
    let places: Vec<Place> = stored.filter(|l| l.len() == all.len()).unwrap_or_default();
    let chosen = ui(cx).sandbox.min(all.len() - 1);
    (all, places, chosen)
}

/// The old Sandboxes route (616) opens Devices, where each computer carries its sandboxes (T74).
pub fn sandboxes(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    devices_for(arg, window, cx)
}

/// A sandbox row under its computer `dev`. Open goes to the sandbox's folder, else the terminal; Set up runs a local
/// sandbox's script. Start (the sample's) and Set up for a sandbox nothing provides here have nothing to do.
/// A place's two controls: what it does now (Open, Connect, Set up, Start) and its pencil.
fn sandbox_buttons(i: usize, s: &data::Sandbox, p: Option<Place>) -> (AnyElement, AnyElement) {
    let id = ElementId::Name(format!("sandbox-act-{i}").into());
    let action: AnyElement = match (s.action, p.clone()) {
        ("Connect", _) => Button::setting(id, s.action, ButtonKind::Primary).on_click(super::go("devices")).into_any_element(),
        ("Open", p) => tagged(format!("sandbox-open-{i}"), Button::setting(id, s.action, ButtonKind::Secondary).on_click(move |_, w, cx| open_place(p.as_ref(), w, cx))),
        ("Set up", Some(p)) if p.kind == SandboxKind::Local && p.setup_script.is_some() => {
            tagged(format!("sandbox-setup-{i}"), Button::setting(id, s.action, ButtonKind::Secondary).on_click(move |_, w, cx| set_up(p.id.clone(), p.name.clone(), false, w, cx)))
        }
        _ => Button::setting(id, s.action, ButtonKind::Secondary).into_any_element(),
    };
    let edit = Button::icon_only(ElementId::Name(format!("sandbox-edit-{i}").into()), "pencil");
    let edit = match p {
        Some(p) => tagged(format!("sandbox-edit-{i}"), edit.on_click(move |_, w, cx| edit_sheet(&p, false, w, cx))),
        None => edit.into_any_element(),
    };
    (action, edit)
}

fn sandbox_row(dev: usize, i: usize, s: &data::Sandbox, p: Option<Place>, lit: bool, last: bool, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let (action, edit) = sandbox_buttons(i, s, p);
    let r = row(ElementId::Name(format!("sandbox-{i}").into()), s.name.clone()).flush().lead(brand(s.kind, 16., cx), 15., 42.).role(Role::BODY);
    // A card narrower than the reference's 760 (#863) has no Pilots column: the pilots join the subline.
    let r = match super::reference_columns(super::Sub::Devices) {
        true => r.sub(s.line.clone()).col(470., label(s.pilots.clone(), Role::BODY, t.text1)).col(622., action),
        false => r.sub(format!("{}, {}", s.line, s.pilots)).right(action),
    };
    let r = r
        .right(edit)
        .tinted(lit)
        .last(last)
        .on_click(move |_, w, cx| update(w, cx, |st| st.open_sandbox(i)));
    div().w_full().debug_selector(move || format!("dev-{dev}-sb-{i}")).child(r).into_any_element()
}

/// Agents allowed (T76): a chip per pilot, lit when it may run here; a click saves the list (all lit is the empty
/// list: everyone), and the last lit one stays.
fn allowed_chips(p: &Place, team: Vec<(String, String)>) -> AnyElement {
    let all: Vec<String> = team.iter().map(|c| c.0.clone()).collect();
    let mut chips = div().flex().flex_wrap().items_center().gap(u(sp_3));
    for (slug, name) in team {
        let on = p.allowed.is_empty() || p.allowed.contains(&slug);
        let (id, all, allowed, sel) = (p.id.clone(), all.clone(), p.allowed.clone(), format!("sb-allow-{slug}"));
        let kind = if on { ButtonKind::Secondary } else { ButtonKind::Quiet };
        let chip = Button::new(ElementId::Name(sel.clone().into()), kind).label(name).on_click(move |_, w, cx| {
            let mut next = if allowed.is_empty() { all.clone() } else { allowed.clone() };
            match next.iter().position(|c| *c == slug) {
                Some(at) => _ = next.remove(at),
                None => next.push(slug.clone()),
            }
            if next.is_empty() {
                return failed("At least one Pilot runs here.", cx);
            }
            let value = if next.len() == all.len() { Value::Null } else { json!(next) };
            write("sandbox_set", json!({ "id": id, "allowed": value }), w, cx);
        });
        chips = chips.child(tagged(sel, chip));
    }
    chips.into_any_element()
}

/// Where a computer's name starts in its row, and so where its own settings rows start under it.
const OWN_X: f32 = 42.0;

/// The chosen computer's or place's settings, as the rows that open under its own row in the list (the way T3 Code
/// opens a linked environment in place): each computer's settings are in one place, with it.
/// `here`: the block is this computer's, whose footer also adds a sandbox.
fn sandbox_rows(s: &data::Sandbox, p: Option<Place>, work: Option<AnyElement>, here: bool, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let connected = s.action != "Connect";
    let status = div()
        .flex()
        .items_center()
        .gap(u(sp_3))
        .child(label(if connected { "Connected" } else { "Not connected" }, Role::SECONDARY, t.text2));
    // The person's pilots on their data (who may run here); the agent programs on this computer in scenes.
    let team: Option<Vec<(String, String)>> = ui(cx).real.as_ref().map(|r| r.lists.pilots.iter().map(|c| (c.slug.to_string(), c.name.to_string())).collect());
    let agents = match (&p, team) {
        (Some(p), Some(team)) => allowed_chips(p, team),
        _ => {
            let kinds: Vec<String> = match super::clis::clis(cx) {
                Some(e) => e.read(cx).list.iter().filter(|c| c.installed()).map(|c| c.kind.clone()).collect(),
                None => ["cursor", "anthropic", "openai"].map(String::from).to_vec(),
            };
            let mut agents = div().flex().items_center().gap(u(sp_5));
            for k in &kinds {
                agents = agents.child(brand(k, 14., cx));
            }
            agents.into_any_element()
        }
    };
    // The sandbox's folder and setup script on the person's data; the sample's in scenes.
    let (folders, script_text): (AnyElement, String) = match &p {
        Some(p) => (mono(p.folder.clone().unwrap_or_else(|| "None".into()), 13., t.text2).into_any_element(), p.setup_script.clone().unwrap_or_else(|| "None".into())),
        None => (app_setting("sb.folders", cx).into_any_element(), "pnpm install".into()),
    };
    let pencil = Button::icon_only("setup-script-edit", "pencil");
    let pencil = match p.clone() {
        Some(p) => tagged("setup-script-edit".into(), pencil.on_click(move |_, w, cx| edit_sheet(&p, true, w, cx))),
        None => pencil.into_any_element(),
    };
    let script = div().flex().items_center().gap(u(sp_6)).child(mono(script_text, 13., t.text2)).child(pencil);
    // Keep awake is this computer's own switch (543); another place sleeps by its own rule.
    let this_pc = p.as_ref().is_some_and(|p| p.kind == SandboxKind::Local);
    // Restart for a runner that restarts here (this computer's); the trash for a sandbox the person added.
    let restart = Button::setting("restart-sandbox", "Restart", ButtonKind::Secondary).icon("automation");
    let restart = match p.clone().filter(|p| p.restartable) {
        Some(p) => tagged("restart-sandbox".into(), restart.on_click(move |_, _, cx| restart_place(&p, cx))),
        None => restart.into_any_element(),
    };
    // Add sandbox moved here from the header's menu: a sandbox is this computer's, so it is added from its settings.
    let real = ui(cx).real.is_some();
    let add = here.then(|| {
        let b = Button::setting("add-sandbox", "Add sandbox", ButtonKind::Secondary).icon("plus");
        tagged("add-sandbox".into(), if real { b.on_click(|_, w, cx| add_sheet(w, cx)) } else { b })
    });
    let remove = Button::icon_only("remove-sandbox", glyph("trash", "x"));
    let remove = match p.filter(|p| p.added) {
        Some(p) => tagged("remove-sandbox".into(), remove.on_click(move |_, w, cx| remove_place(&p, w, cx))),
        None => remove.into_any_element(),
    };
    let footer = div()
        .debug_selector(|| "sb-footer".into())
        // A narrow card (the pop-up at 720, or Large text) has no room for all three on one line: the footer wraps and
        // the trash keeps the right edge, instead of running past the card.
        .min_h(u(52.))
        .py(u(nova_kit::units::sp_5))
        .pl(u(OWN_X))
        .pr(u(nova_kit::units::sp_7))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(sp_4))
        .child(match s.action == "Open" {
            true => div().debug_selector(|| "open-terminal".into()).child(Button::setting("open-terminal", "Open terminal", ButtonKind::Secondary).icon("terminal").on_click(|_, w, cx| open_here(w, cx))),
            false => div().child(Button::setting("open-terminal", "Open terminal", ButtonKind::Secondary).icon("terminal")),
        })
        .child(restart)
        .children(add)
        .child(div().ml_auto().child(remove));
    // Each row's title starts where the computer's name does, so the block reads as that row's own.
    let own = |id: &'static str, title: &'static str, control: AnyElement| line(id, title, control, false).flush().lead(div(), 15., OWN_X);
    div()
        .w_full()
        .child(own("sb-state", "Connection", status.into_any_element()))
        // This computer's work folder and its Choose: with the computer's other settings, not on its row.
        .children(work.map(|w| own("device-folder-line", "Work folder", w)))
        .child(own("sb-folders", "Folders", folders))
        // Sandbox detail APIs are still missing (GAPS): these rows only pretend to set on real data.
        .when(ui(cx).real.is_none(), |d| d.child(own("sb-internet", "Internet", app_setting("sb.internet", cx).into_any_element())))
        .when(ui(cx).real.is_none(), |d| d.child(own("sb-runs", "Runs at once", app_setting("sb.runs", cx).into_any_element())))
        .child(own("sb-agents", "Agents allowed", agents))
        .child(own("sb-script", "Setup script", script.into_any_element()))
        .when(ui(cx).real.is_none() || this_pc, |d| d.child(own("sb-awake", "Keep awake", app_switch("keep_awake", cx).into_any_element())))
        .child(footer)
}

/// A sandbox's Open: its folder in the system's file manager when it has one here, else [`open_here`].
fn open_place(p: Option<&Place>, window: &mut Window, cx: &mut App) {
    match p.and_then(|p| p.folder.as_deref()).filter(|f| p.is_some_and(|p| p.kind == SandboxKind::Local) && std::path::Path::new(f).is_dir()) {
        Some(f) => cx.open_with_system(std::path::Path::new(f)),
        None => open_here(window, cx),
    }
}

const SHEET: &str = "sandbox-sheet";
/// Run setup's question.
const ASK: &str = "sandbox-ask";
/// Add's kinds: what the person reads, what the store keeps; the cloud only once the core offers it.
fn place_kinds() -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("This computer", "local"), ("Another computer", "device")];
    if crate::chat::view::cloud_offered() {
        v.push(("Cloud", "cloud"));
    }
    v
}

fn field(placeholder: &str, text: Option<String>, cx: &mut App) -> Entity<TextField> {
    let placeholder = placeholder.to_string();
    cx.new(|cx| TextField::new(placeholder, Role::BODY, cx).with_text(text.unwrap_or_default()))
}

/// Runs one sandbox write; on success the sheet closes, the page reads the store again and the written sandbox is
/// the chosen one.
fn write(cmd: &str, args: Value, window: &mut Window, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.home_call(cmd, args) {
        Ok(v) => {
            overlays::close(window, cx);
            forget_places(cx);
            let id = v["id"].as_str().map(String::from);
            let at = id.and_then(|id| places(cx).iter().position(|b| b.id == id));
            update(window, cx, |st| {
                st.sandbox = at.unwrap_or(0);
                st.sandbox_open = at.is_some();
            });
        }
        Err(e) => failed(e.message, cx),
    }
}

#[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
/// A sandbox pop-up on the one shell: the title, each field under its label (`focus` takes the keyboard, else the
/// first), the decision row with the primary first, and the x.
#[allow(clippy::too_many_arguments)]
fn sheet(title: String, primary: &'static str, fields: Vec<(&'static str, Entity<TextField>)>, focus: Option<Entity<TextField>>, kinds: Option<Rc<Cell<usize>>>, save: Rc<dyn Fn(&mut Window, &mut App)>, window: &mut Window, cx: &mut App) {
    for (_, f) in &fields {
        let save = save.clone();
        f.update(cx, |f, _| f.on_submit(move |_, w, cx| save(w, cx)));
    }
    let first = focus.or_else(|| fields.first().map(|f| f.1.clone()));
    let content = Overlay::sheet(SHEET, 110., dialog::WIDTH, move |_, cx| {
        let theme = cx.theme().clone();
        let mut body = dialog::body();
        for (i, (word, f)) in fields.iter().enumerate() {
            body = body.child(label(*word, Role::SECONDARY, theme.text2)).child(div().debug_selector(move || format!("sandbox-field-{i}")).child(dialog::field(f, cx)));
            if let (0, Some(k)) = (i, &kinds) {
                let k = k.clone();
                let pick = Segmented::view("sandbox-kind", place_kinds().into_iter().map(|(word, _)| word), k.get()).on_change(move |i, w, _| {
                    k.set(i);
                    w.refresh();
                });
                body = body.child(label("Where", Role::SECONDARY, theme.text2)).child(div().debug_selector(|| "sandbox-kind".into()).child(pick));
            }
        }
        let save = save.clone();
        let foot = dialog::foot(
            "sandbox-foot",
            [("sandbox-sheet-cancel".to_string(), kcard::quiet("sandbox-sheet-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx)))],
            Some(("sandbox-sheet-save".to_string(), kcard::primary("sandbox-sheet-save", primary).on_click(move |_, w, cx| save(w, cx)))),
        );
        dialog::shell("sandbox", title.clone(), None, body, foot, cx).into_any_element()
    });
    overlays::open(content, window, cx);
    if let Some(f) = first {
        window.focus(&f.focus_handle(cx), cx);
    }
}

/// Add: a name, where it is, and its folder.
fn add_sheet(window: &mut Window, cx: &mut App) {
    let (name, folder) = (field("Name", None, cx), field("Folder", None, cx));
    let kind = Rc::new(Cell::new(0usize));
    let (n, f, k) = (name.clone(), folder.clone(), kind.clone());
    let save = Rc::new(move |w: &mut Window, cx: &mut App| {
        let args = json!({ "name": n.read(cx).text(), "kind": place_kinds().get(k.get()).map_or("local", |k| k.1), "folder": f.read(cx).text() });
        write("sandbox_add", args, w, cx)
    });
    sheet("Add a sandbox".into(), "Add", vec![("Name", name), ("Folder", folder)], None, Some(kind), save, window, cx);
}

/// Edit: the name (a sandbox the person added), the folder and the setup script; `script` focuses the script.
fn edit_sheet(p: &Place, script: bool, window: &mut Window, cx: &mut App) {
    let name = p.added.then(|| field("Name", Some(p.name.clone()), cx));
    let folder = field("Folder", p.folder.clone(), cx);
    let setup = field("Setup script, such as pnpm install", p.setup_script.clone(), cx);
    let (id, n, f, s) = (p.id.clone(), name.clone(), folder.clone(), setup.clone());
    let save = Rc::new(move |w: &mut Window, cx: &mut App| {
        let mut args = json!({ "id": id, "folder": f.read(cx).text(), "setup_script": s.read(cx).text() });
        if let Some(n) = &n {
            args["name"] = json!(n.read(cx).text());
        }
        write("sandbox_set", args, w, cx)
    });
    let focus = script.then(|| setup.clone());
    let fields: Vec<(&'static str, Entity<TextField>)> = name.map(|n| ("Name", n)).into_iter().chain([("Folder", folder), ("Setup script", setup)]).collect();
    let title = if script { format!("{}: setup script", p.name) } else { p.name.clone() };
    sheet(title, "Save", fields, focus, None, save, window, cx);
}

/// Scenes: the Add sheet, and the question Run setup asks, over Devices.
pub fn sample_sandbox_add(window: &mut Window, cx: &mut App) {
    add_sheet(window, cx);
}

pub fn sample_sandbox_setup(window: &mut Window, cx: &mut App) {
    ask("site".into(), "Site".into(), "Run pnpm install in ~/code/site?".into(), window, cx);
}

/// Set up: the sandbox's setup script on this computer, once the approval rules agree (`allow`: the person's yes to
/// the question they would ask); a toast says how it went.
fn set_up(id: String, name: String, allow: bool, window: &mut Window, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let handle = window.window_handle();
    let job = nova_data::seq_shell::rt::spawn({
        let id = id.clone();
        async move { api.sandbox_setup(&id, allow).await }
    });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| {
            // The run may have changed the sandbox (needs setup to ready): read the list again.
            forget_places(cx);
            cx.refresh_windows();
            match r {
                Ok(Ok(run)) if run.ok => overlays::toast(Toast::done(format!("{name} is set up")), cx),
                Ok(Ok(run)) => {
                    let last = run.output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().to_string();
                    let code = run.exit_code.map_or_else(|| "it stopped".to_string(), |c| format!("exit code {c}"));
                    overlays::toast(Toast::error(format!("Setup failed ({code}). {last}")), cx);
                }
                Ok(Err(e)) if e.code == "ask" => {
                    let _ = handle.update(cx, |_, w, cx| ask(id, name, e.message, w, cx));
                }
                Ok(Err(e)) => failed(e.message, cx),
                Err(e) => failed(e.to_string(), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The approval rules would ask: the kit's confirm, the question as its title and Run (the person's yes); the x,
/// Escape or a click outside is the no.
fn ask(id: String, name: String, question: String, window: &mut Window, cx: &mut App) {
    overlays::context::confirm(ASK, question, None, "Run", false, move |w, cx| set_up(id.clone(), name.clone(), true, w, cx), window, cx);
}

fn restart_place(p: &Place, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.sandbox_restart(&p.id) {
        Ok(_) => overlays::toast(Toast::done("Restarted. The next run starts its agent fresh.".to_string()), cx),
        Err(e) => failed(e.message, cx),
    }
}

fn remove_place(p: &Place, window: &mut Window, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.home_call("sandbox_remove", json!({ "id": p.id })) {
        Ok(_) => {
            forget_places(cx);
            overlays::toast(Toast::done(format!("Removed {}", p.name)), cx);
            update(window, cx, |st| {
                st.sandbox = 0;
                st.sandbox_open = false;
            });
        }
        Err(e) => failed(e.message, cx),
    }
}

/// This computer's Open: the sample thread's terminal in scenes; on the person's data the terminal of their latest
/// thread (it starts in that thread's folder), else their home folder in the system's file manager.
fn open_here(window: &mut Window, cx: &mut App) {
    if ui(cx).real.is_none() {
        return surfaces::go(surfaces::thread_route(&Open::Terminal), window, cx);
    }
    let latest = nova_data::current().and_then(|api| crate::real::listed(&api).first().map(|t| t.id));
    match latest {
        Some(id) => surfaces::go(surfaces::real_route(id, &Open::Terminal), window, cx),
        None => {
            if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
                cx.open_with_system(std::path::Path::new(&home));
            }
        }
    }
}

/// The Add sheet's SSH link work: idle, running, done, or the one concise error line it drew.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SshLink {
    Idle,
    Working,
    Done,
    Failed(String),
}

/// 617 on the person's data: the device circle from seq-shell, read once and again on `devices://changed`; the code
/// Add device made (Connect).
pub(super) struct Pairing {
    list: Option<DeviceList>,
    /// The linked computers the store knows (their pilots), read with the list.
    stored: Vec<DeviceRow>,
    /// Reads of this computer parked for the person's yes (one row each), and each linked computer's standing
    /// read grants, both read with the list.
    reads: Vec<HeldReadRow>,
    access: Vec<(String, Option<bool>, Option<bool>)>,
    /// The person accepted the peer-chats notice here (read with the list).
    consent: bool,
    pub(super) code: Option<PairCode>,
    /// The code is for a server (Link a server): the row shows the line to paste there, not the bare code.
    pub(super) server: bool,
    /// The computers listed when Add device made the code; one more than these is the one that paired.
    known: Vec<String>,
    /// The computer that just paired through Add device (its row says so).
    fresh: Option<String>,
    /// The field for the other computer's code, and the computer this one asked to join (805): its name, the pairing
    /// number both screens show, until when (a device code's life), drawn until its yes or no arrives.
    pub(super) field: Option<Entity<TextField>>,
    /// The server sheet's host field, its parsed ~/.ssh/config quick picks once read, and the link work's status.
    pub(super) ssh_field: Option<Entity<TextField>>,
    pub(super) ssh_hosts: Option<Vec<String>>,
    pub(super) ssh: SshLink,
    /// Waiting request ids already present when Link over SSH started; the first newer one is this link's ask.
    pub(super) ssh_before: Vec<String>,
    joining: Option<(String, String, i64)>,
    /// Why linking to that computer ended (840): its name and the plain line, until Dismiss or the next code.
    ended: Option<(String, String)>,
    /// The list's holds this start ended were said on the row (once per run, so Dismiss keeps it gone).
    restart_said: bool,
    _follow: Option<Entity<Follow>>,
}

struct Follow;

impl Global for Pairing {}

pub(super) fn pairing(cx: &mut App) -> &mut Pairing {
    if !cx.has_global::<Pairing>() {
        let follow = nova_data::bus(cx).map(|bus| {
            cx.new(|cx| {
                cx.subscribe(&bus, |_, _, ev: &AppEvent, cx| {
                    // Only an answer to a device code is this page's: another code's refusal is not said on its row.
                    let answered = ev.topic == "peers://redeemed" && ev.payload["target"]["into"] == "device";
                    if (answered || ev.topic == "devices://changed" || ev.topic == "devices://read_held") && cx.has_global::<Pairing>() {
                        let p = cx.global_mut::<Pairing>();
                        p.list = None;
                        // Only the waiting computer's own answer folds its row (841), by the name its preview showed.
                        let to = nova_data::seq_shell::peers::views::clean_name(ev.payload["target"]["name"].as_str().unwrap_or_default(), "Unnamed", 32);
                        let own = answered && p.joining.as_ref().is_some_and(|(name, ..)| *name == to);
                        // A refusal heard on the retry, or a held yes that ran out, is said on the row (840).
                        let refused = (own && ev.payload["reply"] == "refused").then(|| p.joining.take()).flatten();
                        if let Some((name, ..)) = refused {
                            p.ended = Some((name.clone(), nova_data::peers::device_refusal(ev.payload["why"].as_str().unwrap_or_default(), &name)));
                        }
                        if let Some(name) = ev.payload["ended"].as_str() {
                            p.ended = Some((name.into(), nova_data::peers::device_refusal("no_yes", name)));
                        }
                        if own {
                            p.joining = None;
                        }
                        cx.refresh_windows();
                    }
                })
                .detach();
                Follow
            })
        });
        cx.set_global(Pairing { list: None, stored: vec![], reads: vec![], access: vec![], consent: false, code: None, server: false, known: vec![], fresh: None, field: None, ssh_field: None, ssh_hosts: None, ssh: SshLink::Idle, ssh_before: vec![], joining: None, ended: None, restart_said: false, _follow: follow });
    }
    cx.global_mut::<Pairing>()
}

/// Opening Devices starts this computer's peer node once the person has accepted the peer-chats notice
/// (nova_data::peers), and nothing before. A node that could not start says why on Connect, not with the notice.
pub(super) fn device_list(api: &Api, cx: &mut App) -> DeviceList {
    if pairing(cx).list.is_none() {
        let consent = nova_data::peers(cx).is_some_and(|p| !p.running() || p.with(|m| Ok(m.consented())).unwrap_or(true));
        let mut list = api.devices_list().unwrap_or(DeviceList { devices: vec![], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] });
        if adopt_onboarding_folder(api, &list) {
            list = api.devices_list().unwrap_or(list);
        }
        let stored = stored_devices(api);
        let reads = api.remote_reads_held().unwrap_or_default();
        let access = list.devices.iter().filter(|d| !d.this).filter_map(|d| api.remote_access(&d.key).ok().map(|(s, b)| (d.key.clone(), s, b))).collect();
        let p = pairing(cx);
        // A yes held here when the app stopped ended as a no at this start (840): its row says so.
        if let Some(name) = list.ended.first().filter(|_| !p.restart_said) {
            (p.restart_said, p.ended) = (true, Some((name.clone(), nova_data::peers::device_refusal("restart", name))));
        }
        (p.consent, p.list, p.stored, p.reads, p.access) = (consent, Some(list), stored, reads, access);
    }
    pairing(cx).list.clone().unwrap_or(DeviceList { devices: vec![], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] })
}

/// Whether the peer-chats notice is accepted on this computer, as the page last read it: linking runs on peer chats.
pub(super) fn consent(api: &Api, cx: &mut App) -> bool {
    device_list(api, cx);
    pairing(cx).consent
}

/// The first press that links is the yes to the peer-chats notice, whose words the page and the Add sheet say until
/// then (as People's first Add friend is): peer chats start here, and nothing else is asked.
pub(super) fn accept_first(api: &Api, cx: &mut App) -> Result<(), String> {
    if consent(api, cx) {
        return Ok(());
    }
    nova_data::accept_peers(cx)?;
    pairing(cx).consent = true;
    Ok(())
}

/// The linked computers the store knows (each one's pilot), listed even while peer chats are off.
fn stored_devices(api: &Api) -> Vec<DeviceRow> {
    let mates = api.store.lock().map(|s| s.teammates().unwrap_or_default()).unwrap_or_default();
    let row = |t: nova_data::sequence_core::teammates::Teammate| {
        let d = t.device?;
        let name = if d.name.is_empty() { t.name } else { d.name };
        Some(DeviceRow { key: d.key, name, this: false, online: false, seen_at: None, path: None, memory: None, synced_at: None, folder: None, pair_number: None, agents: vec![], remote: false, account: false, form: None })
    };
    mates.into_iter().filter_map(row).collect()
}

/// What a page action does to the person's devices; a refusal is a toast.
pub(super) fn act(api: &Arc<Api>, what: Action, cx: &mut App) {
    let done = match what {
        Action::Add | Action::AddServer => {
            let server = matches!(what, Action::AddServer);
            accept_first(api, cx).and_then(|()| match api.devices_from_host() {
                true => {
                    pair_on_host(api, server, cx);
                    Ok(())
                }
                false => match api.devices_pair() {
                    Err(e) if e == RELAY_WAIT => {
                        pair_when_relay(api, server, cx);
                        Ok(())
                    },
                    done => done.map(|c| show_code(api, c, server, cx)),
                },
            })
        }
        // The code is only drawn here and expires on its own: Cancel stops showing it.
        Action::CancelPair => {
            let p = pairing(cx);
            (p.code, p.known) = (None, vec![]);
            Ok(())
        }
        Action::Remove(key) => api.devices_remove(key).map(|_| ()),
        // One waiting on the host computer (`host:`) is a round trip there, answered off the window's thread.
        Action::Answer(request, yes) if request.starts_with(ON_HOST) => {
            let task = cx.background_executor().spawn({
                let api = api.clone();
                async move { api.devices_answer(request, yes) }
            });
            let api = api.clone();
            cx.spawn(async move |cx| {
                let done = task.await;
                cx.update(|cx| {
                    match done {
                        Ok(()) => answered(&api, yes, cx),
                        Err(e) => overlays::toast(Toast::error(e), cx),
                    }
                    cx.refresh_windows();
                });
            })
            .detach();
            Ok(())
        }
        Action::Answer(request, yes) => api.devices_answer(request, yes).map(|()| answered(api, yes, cx)),
        Action::Confirm(key, yes) => api.devices_confirm(key, yes).map(|()| ask_folder_after(api, yes, cx)),
        Action::RunHere(key) => latest(api).and_then(|t| api.device_run_turn(key, t.id)).map(|v| {
            overlays::toast(Toast::done(format!("Running on {}", v["name"].as_str().unwrap_or_default())), cx);
        }),
        Action::RunHome(thread) => api
            .store
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|s| {
                // run_on:{thread} (devices.rs `run_on_key`): an empty value clears the route, so its turns run here.
                s.set_kv(&format!("run_on:{thread}"), "")
                    .and_then(|()| s.add_message(thread, "agent", "note", "Running on this computer"))
                    .map_err(|e| e.to_string())
            })
            .map(|_| overlays::toast(Toast::done("Running on this computer".to_string()), cx)),
        Action::Screen(key) => describe_screen(api, &key).map(|name| overlays::toast(Toast::done(format!("Asked {name} what is on its screen")), cx)),
        // The held read's row leaves the card either way; the grant Always writes shows on the computer's row.
        Action::ReadOnce(req) => api.remote_read_once(req),
        Action::ReadAccess(key, scope, allow) => api.remote_access_set(key, scope, allow),
        Action::LinkAgain => api.devices_link_again().map(|_| ()),
        Action::Host(key) => api.devices_set_host(key),
    };
    pairing(cx).list = None;
    if let Err(e) = done {
        overlays::toast(Toast::error(e), cx);
    }
}

/// What this computer says once when another computer joined the person's devices: through the GitHub account only
/// when this computer linked it by the account itself (`account`). One heard of in the circle may have come by a code
/// typed on another computer.
pub(crate) fn joined_line(name: &str, account: bool) -> String {
    nova_data::seq_shell::peers::github_link::joined_words(name, account)
}

/// What this computer says once when an older GitHub sign-in starts it linking at launch (`devices://account_start`).
pub(crate) const ACCOUNT_START: &str = "This computer now links to your others on your GitHub account, since it is signed in to GitHub.";

/// Says that an older GitHub sign-in started this computer linking at launch, in a notice that waits to be read. The
/// record stays until the person reads it, so a launch with no window, or a notice not read when the app quits, is said
/// at the next launch; one on screen is not said twice. The app calls it when the window opens and on
/// `devices://account_start`.
pub(crate) fn tell_account_start(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if !api.devices_account_start() || overlays::layer(cx).read(cx).shows_about(ACCOUNT_START_ABOUT) {
        return;
    }
    let read = move |_: &mut Window, _: &mut App| {
        let _ = api.devices_account_start_seen();
    };
    overlays::toast(Toast::info(ACCOUNT_START).about(ACCOUNT_START_ABOUT).until_read(read), cx);
}

/// What the launch notice is about, for finding it on screen.
const ACCOUNT_START_ABOUT: &str = "devices://account_start";

/// The start of a computer's key under its notice, so two computers of one name are told apart.
fn joined_detail(key: &str) -> String {
    super::people::short_key(&nova_data::peers::fingerprint(key))
}

/// Says each computer that joined the person's devices (the GitHub account linked it here, or another computer added
/// it), wherever the app is, in a notice that waits to be read, with Remove. The record stays until the person reads the notice (a click on it, or Remove): one not read when
/// the app quits is said again at the next launch, and one on screen is not said twice. The app calls it at launch, when
/// the node starts and on `devices://changed`.
pub(crate) fn tell_joined(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    for j in api.devices_joined() {
        // One notice per computer, whatever it is called now: a rename while it shows is the same computer.
        if overlays::layer(cx).read(cx).shows_about(&j.key) {
            continue;
        }
        let (key, a) = (j.key.clone(), api.clone());
        // A Remove that fails says why and leaves the notice up and unread.
        let remove = move |_: &mut Window, cx: &mut App| match a.devices_remove(key.clone()) {
            Ok(_) => true,
            Err(e) => {
                overlays::toast(Toast::error(e), cx);
                false
            }
        };
        let (key, a) = (j.key.clone(), api.clone());
        let read = move |_: &mut Window, _: &mut App| {
            let _ = a.devices_joined_seen(key.clone());
        };
        say_joined(&j.name, &j.key, j.account, remove, read, cx);
    }
}

/// The notice for one computer that joined, about its `key`: `remove` unlinks it (false when it could not), `read`
/// marks it told.
fn say_joined(name: &str, key: &str, account: bool, remove: impl Fn(&mut Window, &mut App) -> bool + 'static, read: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) {
    let notice = Toast::info(joined_line(name, account)).detail(joined_detail(key)).about(key.to_string());
    overlays::toast(notice.try_action("Remove", None, remove).until_read(read), cx);
}

/// The scenes' notice for the sample's second computer: linked through the account here (`account`), or heard of in
/// the circle.
pub fn sample_joined(account: bool, cx: &mut App) {
    let name = super::data::devices().get(1).map(|d| d.name.clone()).unwrap_or_default();
    say_joined(&name, &"a1".repeat(32), account, |_, _| true, |_, _| {}, cx);
}

fn show_code(api: &Arc<Api>, c: PairCode, server: bool, cx: &mut App) {
    let known = api.devices_list().map(|l| l.devices.into_iter().map(|d| d.key).collect()).unwrap_or_default();
    let stored = stored_devices(api).into_iter().map(|d| d.key);
    let p = pairing(cx);
    (p.code, p.server, p.known, p.fresh) = (Some(c), server, known, None);
    p.known.extend(stored);
}

/// Another computer is the host: the code is a round trip to it (`devices_pair`), asked off the window's thread and
/// drawn when it comes. A host that has not reached its relay yet is asked again there, as [`pair_when_relay`] does.
fn pair_on_host(api: &Arc<Api>, server: bool, cx: &mut App) {
    let task = cx.background_executor().spawn({
        let api = api.clone();
        async move {
            let mut left = RELAY_TRIES;
            loop {
                match api.devices_pair() {
                    Err(e) if e == RELAY_WAIT && left > 0 => left -= 1,
                    done => return done,
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
    });
    let api = api.clone();
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| {
            match done {
                Ok(c) => show_code(&api, c, server, cx),
                Err(e) => overlays::toast(Toast::error(e), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

const RELAY_TRIES: u32 = 10;

/// Just after start this computer may not have reached its relay, and a code made then is found on the same network
/// only: ask again quietly for a few seconds, and say so only if it is still not reached.
fn pair_when_relay(api: &Arc<Api>, server: bool, cx: &mut App) {
    let api = api.clone();
    cx.spawn(async move |cx| {
        for left in (0..RELAY_TRIES).rev() {
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            let stop = cx.update(|cx| match api.devices_pair() {
                Err(e) if e == RELAY_WAIT && left > 0 => false,
                done => {
                    match done {
                        Ok(c) => show_code(&api, c, server, cx),
                        Err(e) => overlays::toast(Toast::error(e), cx),
                    }
                    cx.refresh_windows();
                    true
                }
            });
            if stop {
                return;
            }
        }
    })
    .detach();
}

/// Link a server over SSH off the window's thread. The sheet stays open with its own progress, then its one error or
/// done line; the device list refreshes so the waiting pairing row is seen as soon as it arrives.
pub(super) fn link_over_ssh(host: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let host = host.trim().to_string();
    if host.is_empty() {
        pairing(cx).ssh = SshLink::Failed("Type a host or alias.".into());
        cx.refresh_windows();
        return;
    }
    if let Err(e) = accept_first(&api, cx) {
        pairing(cx).ssh = SshLink::Failed(e);
        cx.refresh_windows();
        return;
    }
    pairing(cx).ssh_before = api.devices_list().map(|l| l.waiting.into_iter().map(|w| w.request).collect()).unwrap_or_default();
    pairing(cx).ssh = SshLink::Working;
    cx.refresh_windows();
    let job = cx.background_executor().spawn(async move { api.devices_link_over_ssh(host).await });
    cx.spawn(async move |cx| {
        let done = job.await;
        cx.update(|cx| {
            let p = pairing(cx);
            p.ssh = match done {
                Ok(()) => SshLink::Done,
                Err(e) => SshLink::Failed(e),
            };
            p.list = None;
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The folder setup chose counts as this computer's work folder: once setup is done and this computer has none, it
/// takes the folder new threads open in (the first project, or the default folder). `true` when it took one.
fn adopt_onboarding_folder(api: &Api, list: &DeviceList) -> bool {
    let none = list.devices.iter().find(|d| d.this).is_some_and(|d| d.folder.is_none());
    if !none || !api.first_run().is_ok_and(|r| r.done) {
        return false;
    }
    let first = api.projects_list().ok().and_then(|p| p.into_iter().next()).map(|p| p.path);
    first.or_else(nova_data::default_folder).is_some_and(|f| api.devices_set_folder(f).is_ok())
}

/// A yes to linking with no work folder here asks for one at once, the next step of linking (it must be clear that
/// it is required).
/// A computer's ask was answered: its code is spent, and a yes asks for the work folder next.
fn answered(api: &Arc<Api>, yes: bool, cx: &mut App) {
    pairing(cx).code = None;
    ask_folder_after(api, yes, cx);
}

fn ask_folder_after(api: &Arc<Api>, yes: bool, cx: &mut App) {
    let none = api.devices_list().ok().and_then(|l| l.devices.into_iter().find(|d| d.this)).is_some_and(|d| d.folder.is_none());
    if yes && none {
        choose_folder(api, cx);
    }
}

/// Work folder (538): the folder every link's chat this computer hosts runs in, picked in the system's folder dialog
/// here; a linked computer can never name it.
fn choose_folder(api: &Arc<Api>, cx: &mut App) {
    let api = api.clone();
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        cx.update(|cx| {
            let done = api.devices_set_folder(path.display().to_string());
            pairing(cx).list = None;
            if let Err(e) = done {
                overlays::toast(Toast::error(e), cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The person's latest chat: what Run here and Describe screen act on.
fn latest(api: &Arc<Api>) -> Result<nova_data::sequence_core::store::Thread, String> {
    crate::real::listed(api).into_iter().next().ok_or_else(|| "Open a chat first.".to_string())
}

/// A chat title cut to fit a button (memory.rs' `short` rule: 24 chars, then ...).
fn short(s: &str) -> String {
    let mut out: String = s.chars().take(24).collect();
    if s.chars().count() > 24 {
        out = out.trim_end().to_string() + "...";
    }
    out
}

/// The route item a linked computer's open menu offers (542): "Run <chat> here" names the chat it moves; once that
/// chat already runs there the item is the way back, "Run it on this computer", and clears the route. With no chat
/// open it is the refused Run here ("Open a chat first."). A pin to a computer whose Pilot is gone is Unlinked
/// (698): the item is the unpin the run path's refuse promises.
fn run_item(api: &Arc<Api>, key: &str) -> (String, Action) {
    use nova_data::seq_shell::peers::devices::RunRoute;
    match latest(api) {
        Ok(t) => match api.run_route(t.id) {
            RunRoute::Device(d) if d.device.as_ref().is_some_and(|d| d.key == key) => {
                ("Run it on this computer".into(), Action::RunHome(t.id))
            }
            RunRoute::Unlinked => ("Unpin this chat (the computer is unlinked)".into(), Action::RunHome(t.id)),
            _ => (format!("Run {} here", short(&t.title)), Action::RunHere(key.to_string())),
        },
        Err(_) => ("Run here".into(), Action::RunHere(key.to_string())),
    }
}

/// Describe screen (T75): the computer's pilot is asked, in the latest chat, to screenshot its screen and say what it
/// sees. The answer comes back as text over the peer path; the image itself does not travel yet.
fn describe_screen(api: &Arc<Api>, key: &str) -> Result<String, String> {
    let thread = latest(api)?.id;
    let pilot = device_pilot(&api.store.lock().unwrap(), key).ok_or("That computer has no Pilot here yet; pair it again.")?;
    api.teammate_ask(thread, pilot.id.clone(), "Take a screenshot of your screen and tell me what you see.".into(), Mode::Ask)?;
    Ok(pilot.device.map(|d| d.name).filter(|n| !n.is_empty()).unwrap_or(pilot.name))
}

#[derive(Clone)]
pub(super) enum Action {
    Add,
    /// Link a server: the same device code, shown inside the line to paste on the server.
    AddServer,
    CancelPair,
    Remove(String),
    Answer(String, bool),
    Confirm(String, bool),
    RunHere(String),
    RunHome(i64),
    Screen(String),
    ReadOnce(String),
    ReadAccess(String, &'static str, bool),
    /// Another computer removed this one: the person here asks to link again by the GitHub account.
    LinkAgain,
    /// Make this computer (its key) the host for new links and shares, or no computer (`None`).
    Host(Option<String>),
}

fn on(api: &Arc<Api>, what: impl Fn() -> Action + 'static) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let api = api.clone();
    move |_, w, cx| {
        act(&api, what(), cx);
        w.refresh();
    }
}

/// A test handle on a control.
pub(super) fn sel(id: String, e: impl IntoElement) -> Div {
    div().debug_selector(move || id).child(e)
}

/// The memory sync with a computer of the circle, after its presence (MEMORY-SYNC S7).
fn memory_line(d: &DeviceRow, now: i64) -> Option<String> {
    match (d.memory.as_deref(), d.synced_at) {
        (Some("stuck"), _) => Some("memory sync stuck".into()),
        (Some("syncing"), _) => Some("syncing memory".into()),
        (Some(_), _) => Some("memory in sync".into()),
        (None, Some(at)) => Some(format!("memory synced {}", ago(((now - at).max(0) / 60_000) as u32).to_lowercase())),
        (None, None) => None,
    }
}

/// A computer's second line: this one, online and how, or when it was seen; then its memory sync.
/// The list's head (the old "Devices" said the page title again): what its switches decide.
/// Where a Pilot's runs go unless it has its own place (`pilot_place`'s fallback, the `sandbox` key).
pub(super) const PILOTS_RUN_ON: &str = "Pilots run on";
pub(super) const LIST_HEAD: &str = "Available to Pilots";

/// A linked computer's state in words, and whether it is connected: the tip of the dot beside its name (Online is a
/// green status dot, styled like the blue ones).
pub(super) fn presence_word(online: bool, seen_ago_ms: Option<i64>) -> (String, bool) {
    match (online, seen_ago_ms) {
        (true, _) => ("Connected".into(), true),
        (false, Some(ms)) => {
            let when = match ago((ms.max(0) / 60_000) as u32).as_str() {
                "Now" => "just now".to_string(),
                w => w.to_lowercase(),
            };
            (format!("Offline, last seen {when}"), false)
        }
        (false, None) => ("Offline".into(), false),
    }
}

/// A computer's line: only what asks something of the person, a stuck memory sync (people can interpret things;
/// minimal friction for their interfaces). Its state is the dot beside its
/// name, how it is linked is on the map, and this computer is the first row with its own form.
pub(super) fn device_line(d: &DeviceRow, now: i64) -> String {
    let line = memory_line(d, now).filter(|_| !d.this && d.memory.as_deref() == Some("stuck")).unwrap_or_default();
    let mut c = line.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A computer as Devices lists it (T74): this one first, then the circle's, then the ones only the store knows.
#[derive(Clone)]
struct Dev {
    key: String,
    /// A server linked over SSH: Auto gives it the server icon.
    remote: bool,
    name: SharedString,
    kind: &'static str,
    line: String,
    online: bool,
    this: bool,
    folder: Option<String>,
    /// This computer said yes to it and its own yes has not come (840): `line` is the pairing number.
    asked: bool,
    /// How it is reached now ("direct", "relay"), when it was last seen, what it may read here (sessions, brain) and
    /// the agents it offers: what the map draws and its detail lists.
    path: Option<String>,
    seen_at: Option<i64>,
    reads: (Option<bool>, Option<bool>),
    agents: Vec<String>,
    /// Linked through the person's GitHub account: its row says so in one quiet word.
    account: bool,
    /// What it told this computer it is, for Auto.
    form: Option<&'static str>,
}

/// The host switch's title in a computer's detail.
pub(super) const HOST_TITLE: &str = "Host for new links and shares";

/// The one word on a computer the person's GitHub account linked.
pub(super) const ACCOUNT_WORD: &str = "GitHub";

/// What the row of a computer that removed this one says, by where this computer stands since (`devices_rejoin`): the
/// words a server prints at its terminal too.
pub(crate) fn gone_line(rejoin: Option<Rejoin>) -> &'static str {
    rejoin.unwrap_or(Rejoin::Out).line()
}

/// The place each computer's own row carries (one row, T3 Code's linked environments): this computer's is the local
/// place whatever either is named ("29733" and "This PC" were listed twice); another computer's is
/// the place of its name.
fn own_places(devs: &[Dev], all: &[data::Sandbox], places: &[Place], owners: &[usize]) -> Vec<Option<usize>> {
    let local = |i: usize| places.get(i).map_or(i == 0, |p| p.id == nova_data::sequence_core::sandboxes::LOCAL);
    let named = |i: usize, d: &Dev| all[i].name.to_string().eq_ignore_ascii_case(d.name.as_ref());
    devs.iter().enumerate().map(|(di, d)| (0..all.len()).position(|i| owners[i] == di && if d.this { local(i) } else { named(i, d) })).collect()
}

/// The computer a sandbox belongs to: a linked computer's own (by key or name), else this one.
fn owner(s: &data::Sandbox, p: Option<&Place>, devs: &[Dev]) -> usize {
    let key = p.and_then(|p| p.id.strip_prefix("device:"));
    devs.iter().position(|d| !d.this && (key == Some(d.key.as_str()) || d.name.eq_ignore_ascii_case(&s.name))).unwrap_or(0)
}

/// The header's one Add: it opens the Add sheet (`where_add`).
pub const ADD: &str = "devices-add";
/// This computer's row while it has no work folder.
pub const CHOOSE_FOLDER: &str = "Choose folder";
/// The required step's words, in the caution colour (it must be clear that it is required).
pub const NEEDS_FOLDER: &str = "Needs a work folder";

/// This computer's line: a caution lead while it has no work folder (the step linking leaves). A chosen one is in its
/// open settings, not the line (too much writing there).
fn folder_words(line: &str, folder: Option<&str>) -> (Option<&'static str>, String) {
    (folder.is_none().then_some(NEEDS_FOLDER), line.to_string())
}
/// This computer's work folder button: the system's folder dialog on the person's data, inert on the sample's.
fn folder_button(api: Option<&Arc<Api>>, word: &'static str, kind: ButtonKind) -> Div {
    let choose = Button::setting("device-folder", word, kind);
    sel("device-folder".into(), match api {
        Some(api) => {
            let api = api.clone();
            choose.on_click(move |_, _, cx| choose_folder(&api, cx))
        }
        None => choose,
    })
}

/// The name field's width on a computer's row.
const NAME_FIELD_W: f32 = 220.;
/// The name field's height: the row title's line, as Workspaces' rename field.
const NAME_FIELD_H: f32 = 28.;

/// The computer whose name is a field on its row (its key, or its name on the sample's), until Enter or Escape.
struct Naming(Option<(String, Entity<TextField>)>);
impl Global for Naming {}

fn naming(cx: &App) -> Option<(String, Entity<TextField>)> {
    cx.try_global::<Naming>().and_then(|n| n.0.clone())
}

/// A computer is renamed on its row from the first minute (a computer's name can be changed): this computer's name
/// is kept before peer chats run; a row still asking is not renamed.
fn renamable(d: &Dev) -> bool {
    !d.asked
}

/// A row's computer as [`crate::computers::edit`] takes it.
fn computer(d: &Dev) -> crate::computers::Computer {
    let key = if d.this { crate::computers::THIS.to_string() } else { d.key.clone() };
    crate::computers::Computer { key, name: d.name.clone(), icon: d.kind, auto: crate::computers::auto(&d.name, d.remote, d.this, d.form) }
}

/// Rename (renaming must be easy): the name becomes a field holding it, Enter keeps the
/// new one and Escape the old.
fn start_rename(id: String, name: String, window: &mut Window, cx: &mut App) {
    let field = cx.new(|cx| TextField::new("Name", Role::BODY, cx).with_text(name));
    let key = id.clone();
    field.update(cx, |f, _| {
        f.on_submit(move |text, _, cx| save_name(&key, text, cx));
        f.on_cancel(|_, cx| end_rename(cx));
    });
    window.focus(&field.focus_handle(cx), cx);
    cx.set_global(Naming(Some((id, field))));
    cx.refresh_windows();
}

fn end_rename(cx: &mut App) {
    cx.set_global(Naming(None));
    cx.refresh_windows();
}

/// This computer's new name is the one the others are sent; a linked computer's is this person's label for it. The
/// sample's names are fixed.
fn save_name(key: &str, name: &str, cx: &mut App) {
    if !crate::computers::rename(key, name, cx) {
        return;
    }
    if nova_data::api(cx).is_some() {
        pairing(cx).list = None;
    }
    end_rename(cx);
}

/// A computer's icon on its row: a press opens its name and icon ([`crate::computers::edit`]; set from an icon set in
/// the environment setup), under the row `row` records, never over it.
fn icon_button(di: usize, d: &Dev, row: overlays::AnchorSlot, cx: &mut App) -> AnyElement {
    let slot = overlays::AnchorSlot::new();
    let (probe, at) = (slot.probe(), row);
    let dev = d.clone();
    let hover = cx.theme().hover;
    let at_sel = format!("device-icon-{di}");
    div()
        .id(ElementId::Name(format!("device-icon-button-{di}").into()))
        .debug_selector(move || at_sel)
        .relative()
        .flex_none()
        .rounded(u(nova_kit::units::radius::BUTTON))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(overlays::Tooltip::text("Icon"))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            if let Some(anchor) = at.rect(cx) {
                crate::computers::edit(&computer(&dev), anchor, w, cx);
            }
        })
        .child(device_icon(d.kind, 16., cx))
        .child(probe)
        .into_any_element()
}

/// A computer's "..." menu (the row keeps one main action): its place's Open or Set up and settings,
/// Rename, a changed work folder for this computer, and Run here, Describe screen and Remove for a linked one. Each item's
/// handle is `device-<what>-<row>`; Run here's names its words too.
fn device_menu(di: usize, d: &Dev, place: Option<(usize, &'static str, Option<Place>)>, api: Option<&Arc<Api>>, rename: bool) -> AnyElement {
    use overlays::menu::{Lead, MenuEntry, MenuItem};
    let slot = overlays::AnchorSlot::new();
    let (probe, at) = (slot.probe(), slot);
    let (id, name, key, this, folder) = (if d.key.is_empty() { d.name.to_string() } else { d.key.clone() }, d.name.to_string(), d.key.clone(), d.this, d.folder.is_some());
    let api = api.cloned();
    let dev = d.clone();
    let item = move |what: &str, icon: &'static str, text: String, f: nova_kit::controls::Callback| {
        MenuEntry::Item(MenuItem::new(format!("{what}-{di}"), Lead::Icon(icon), text).on_select(move |w, cx| f(w, cx)))
    };
    let dots = more(ElementId::Name(format!("device-more-{di}").into())).on_click(move |_, window, cx| {
        // The menu, not the row's own press (which opens the computer's settings).
        cx.stop_propagation();
        let Some(anchor) = at.rect(cx) else { return };
        let mut entries = Vec::new();
        if let Some((_, action, p)) = place.clone() {
            match (action, p.clone()) {
                ("Open", p) => entries.push(item("open", "external-link", "Open".into(), Rc::new(move |w, cx| open_place(p.as_ref(), w, cx)))),
                ("Set up", Some(p)) if p.kind == SandboxKind::Local && p.setup_script.is_some() => {
                    entries.push(item("setup", "play", "Set up".into(), Rc::new(move |w, cx| set_up(p.id.clone(), p.name.clone(), false, w, cx))))
                }
                _ => {}
            }
            if let Some(p) = p {
                entries.push(item("edit", "settings", "Sandbox settings".into(), Rc::new(move |w, cx| edit_sheet(&p, false, w, cx))));
            }
        }
        if rename {
            let (id, name) = (id.clone(), name.clone());
            entries.push(item("rename", "pencil", "Rename".into(), Rc::new(move |w, cx| start_rename(id.clone(), name.clone(), w, cx))));
        }
        {
            let (dev, at) = (dev.clone(), at.clone());
            entries.push(item("icon", dev.kind, "Icon".into(), Rc::new(move |w, cx| {
                let (dev, at) = (dev.clone(), at.clone());
                // The "..." menu closes first; the picker opens where it stood.
                w.defer(cx, move |w, cx| {
                    if let Some(anchor) = at.rect(cx) {
                        crate::computers::edit(&computer(&dev), anchor, w, cx);
                    }
                });
            })));
        }
        if let (true, true, Some(api)) = (this, folder, api.clone()) {
            entries.push(item("folder", "folder", "Change work folder".into(), Rc::new(move |_, cx| choose_folder(&api, cx))));
        }
        if let (false, Some(api)) = (this, api.clone()) {
            let (word, what) = run_item(&api, &key);
            let (a1, a2, a3, k2, k3) = (api.clone(), api.clone(), api.clone(), key.clone(), key.clone());
            let then = |api: Arc<Api>, what: Action| -> nova_kit::controls::Callback {
                Rc::new(move |w, cx| {
                    act(&api, what.clone(), cx);
                    w.refresh();
                })
            };
            // Its handle names the chat it moves: `device-run-<row>:<words>`.
            let run = MenuItem::new(format!("run-{di}:{word}"), Lead::Icon("play"), word.clone());
            entries.push(MenuEntry::Item(run.on_select({
                let f = then(a1, what);
                move |w, cx| f(w, cx)
            })));
            entries.push(item("screen", "eye", "Describe screen".into(), then(a2, Action::Screen(k2))));
            entries.push(item("remove", "trash", "Remove".into(), then(a3, Action::Remove(k3))));
        }
        overlays::open_menu("device", anchor, overlays::Placement::MENU, 200., entries, None, None, window, cx);
    });
    let at = format!("device-more-{di}");
    div().relative().flex_none().debug_selector(move || at).child(dots).child(probe).into_any_element()
}

/// This computer asked to join another's devices (805): that computer's name and the pairing number stay on the page
/// until its code runs out (`until`, ms), or its own yes or no arrives (841).
pub(crate) fn waiting_on(name: String, number: String, until: i64, cx: &mut App) {
    let p = pairing(cx);
    (p.joining, p.ended, p.list) = (Some((name, number, until)), None, None);
}

/// Linking to `name` ended without a link (840): its row says why in `line` until Dismiss or the next code.
pub(crate) fn ended(line: String, name: String, cx: &mut App) {
    let p = pairing(cx);
    (p.joining, p.ended, p.list) = (None, Some((name, line)), None);
}

/// 840: the other computer said yes to this one; nothing links until this person checks, in the kit's confirm sheet,
/// that all six groups of the pairing number match on that computer's screen. 967: a waiting row's Allow asks the
/// same way, so a pairing is never confirmed on a line a narrow window cut; `action` is the row's own word.
fn confirm_sheet(name: &str, number: &str, action: &'static str, on_yes: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let (title, line) = confirm_words(name, number);
    #[cfg(test)]
    SHEET_LINE.with(|l| l.replace(line.to_string()));
    overlays::context::confirm("devices-confirm", title, Some(line), action, false, on_yes, window, cx);
}

#[cfg(test)]
thread_local!(/// The line the confirm sheet was last opened with (the kit's sheet has no test handle on its line).
    static SHEET_LINE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });

/// The confirm sheet's title and line: the question names that computer, the line is all six groups.
fn confirm_words(name: &str, number: &str) -> (String, SharedString) {
    (format!("Do all six groups match on {name}?"), number.to_string().into())
}

/// This computer's waiting row (839): the number first, then what to do with it, in the confirm sheet's words.
fn joining_words(name: &str, number: &str) -> String {
    format!("{number}. Check that all six groups match on {name}.")
}

/// The row of a computer this one said yes to: the number first, as on the joining row, then what it waits for.
fn asked_words(name: &str, number: &str) -> String {
    format!("{number}. Press Link on {name} to finish.")
}

/// An ask row's words (939): the whole ask as its title and the pairing number's first two groups as its line, the
/// glance both screens share; its one Link answers at once (not allow, link, then allow on all six groups).
pub(super) fn ask_words(name: &str, number: &str, held: bool) -> (String, String) {
    let ask = if held { "is ready to link" } else { "wants to link" };
    (format!("{name} {ask} to this computer"), super::people::short(number))
}

/// An ask row has room for its age beside the two pills from 700 up (the 736 rows column has; a narrow window has not).
fn ages_fit() -> bool {
    super::card_w(super::Sub::Devices) >= 700.
}

/// Remove's ask for computer `name`: what removing it does ([`REMOVE_SAYS`]), then Remove.
///
/// [`REMOVE_SAYS`]: nova_data::seq_shell::peers::devices::REMOVE_SAYS
fn confirm_remove(name: &str, yes: impl Fn(&mut Window, &mut App) + 'static, w: &mut Window, cx: &mut App) {
    let says = nova_data::seq_shell::peers::devices::REMOVE_SAYS;
    overlays::context::confirm("devices-remove", format!("Remove {name}?"), Some(says.into()), "Remove", true, yes, w, cx);
}

/// The scenes' Remove ask, for a sample computer.
pub fn sample_remove(window: &mut Window, cx: &mut App) {
    confirm_remove("Desk PC", |_, _| {}, window, cx);
}

/// The scenes' confirm sheet (840), over the sample row of `devices/confirm`.
pub fn sample_confirm(window: &mut Window, cx: &mut App) {
    confirm_sheet("Studio", SAMPLE_NUMBER, "Link", |_, _| {}, window, cx);
}

const SAMPLE_NUMBER: &str = "3f2a 9c01 77de 0b4e 51aa c2f0";
/// The scenes' fixed device code (nothing pairs with it).
pub(super) const SAMPLE_CODE: &str = "K7M2QX";

/// Add device (T10), in place under the Devices header: where to type the code, the code with Copy, that it waits,
/// and Cancel. It folds when the computer pairs (its row then says "Paired just now") or on Cancel.
/// Where `scripts/install-node.sh` is served (its own default; `SEQ_NODE_BASE_URL` points both at a mirror).
pub(super) fn node_base() -> String {
    nova_data::seq_shell::peers::devices::node_base()
}

/// The one line a server runs to install its node and ask to link with this code (docs/PEER-CHATS-PLAN.md).
pub(super) fn server_line(base: &str, code: &str) -> String {
    nova_data::seq_shell::peers::devices::server_line(base, code)
}

/// The open pairing row: the code another computer types, or (Link a server) the line a server runs with that code.
fn pairing_row(api: Option<&Arc<Api>>, code: &str, server: bool, cx: &mut App) -> Div {
    let t = cx.theme();
    let text = if server { server_line(&node_base(), code) } else { code.to_string() };
    let shown = match server {
        // Drawn in two rows, broken at the pipe so no flag is cut in half; Copy gives the one line.
        true => {
            let (get, run) = text.split_once(" | ").unwrap_or((&text, ""));
            let part = |s: String| styled(Role { mono: true, ..Role::SECONDARY }, t.text1).flex_shrink(1.).min_w_0().w_full().whitespace_normal().line_height(gpui::relative(1.5)).child(s);
            let drawn = text.clone();
            div().w_full().min_w_0().flex().flex_col().child(part(format!("{get} |"))).child(part(run.to_string())).debug_selector(move || format!("pairing-line:{drawn}"))
        }
        false => {
            // The handle carries the code too, so a scripted run can read it (`note`).
            let drawn = text.clone();
            sel("pairing-code".into(), styled(Role { mono: true, ..Role::BODY }, t.text1).child(text.clone()).debug_selector(move || format!("pairing-code:{drawn}")))
        }
    };
    let input_bg = t.fill;
    let said = if server { "Line copied" } else { "Code copied" };
    let copy = sel("pairing-copy".into(), Button::setting("pairing-copy", "Copy", ButtonKind::Secondary).on_click(move |_, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        overlays::toast(Toast::done(said.to_string()), cx);
    }));
    let cancel = Button::setting("pairing-cancel", "Cancel", ButtonKind::Secondary);
    let cancel = sel("pairing-cancel".into(), match api {
        Some(api) => cancel.on_click(on(api, || Action::CancelPair)),
        None => cancel,
    });
    let (title, icon, sub) = match server {
        true => ("On the server, paste this line in a terminal", "server", "It installs Sequence there and asks to link. Waiting\u{2026}"),
        false => ("On the other computer, open Sequence Nova and type this code", "laptop", "Waiting\u{2026}"),
    };
    let r = row("pairing-row", title).flush().lead(brand(icon, 16., cx), 15., 42.).role(Role::BODY).sub(sub);
    if !server {
        return sel("pairing".into(), r.right(shown).right(copy).right(cancel));
    }
    // The line is too long for the row's right edge: it sits in its own strip under the row, the pills stay on the row.
    use nova_kit::units::{sp_4, sp_5, sp_6, sp_8};
    // BRAND 6: no box inside the card; the line sits under the row's words on the one grey.
    let strip = div().mx(u(sp_8)).mb(u(sp_6)).px(u(sp_6)).py(u(sp_5)).rounded(u(sp_4)).bg(input_bg).min_w_0().child(shown);
    sel("pairing".into(), r.right(copy).right(cancel)).child(strip)
}

/// 617, and 616 inside it (T74, Tailscale-style): each computer a row (name, kind, online dot, last seen) with its
/// sandboxes nested under it, this computer first; the chosen sandbox's settings; pairing. A linked computer's menu
/// offers Run here and Describe screen (T75) beside Remove.
pub fn devices(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    devices_for(arg, window, cx)
}

/// The scenes' "This computer" switch (the app reads the setting).
struct LocalRuns(bool);
impl Default for LocalRuns {
    fn default() -> Self {
        Self(true)
    }
}
impl Global for LocalRuns {}

/// Whether agents run on this computer (T3 Code's local environment switch): the setting in the app, the sample's in
/// the scenes.
fn local_runs_now(cx: &mut App) -> bool {
    match nova_data::api(cx) {
        Some(api) => nova_data::sequence_core::settings::local_runs(&api.store.lock().unwrap()),
        None => cx.default_global::<LocalRuns>().0,
    }
}

/// Saves "This computer" on or off; off refuses every run that would start here (`settings::LOCAL_RUNS_OFF`).
fn set_local_runs(on: bool, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            if let Err(e) = super::real::settings(&api, "app_settings_set", json!({ "patch": { "local_runs": on } })) {
                overlays::toast(Toast::error("Could not save").detail(e), cx);
            }
        }
        None => cx.default_global::<LocalRuns>().0 = on,
    }
    cx.refresh_windows();
}

/// The scenes' linked computers switched off, by name (the samples carry no keys).
#[derive(Default)]
struct DevicesOff(Vec<String>);
impl Global for DevicesOff {}

/// Whether the linked computer `key` (its name in the scenes) takes asks: off in Settings, Devices sends it none.
fn device_on_now(key: &str, cx: &mut App) -> bool {
    match nova_data::api(cx) {
        Some(api) => !nova_data::sequence_core::settings::device_off(&api.store.lock().unwrap(), key),
        None => !cx.default_global::<DevicesOff>().0.iter().any(|k| k == key),
    }
}

/// Switches a linked computer on or off: off is saved as `false`, on removes the entry (a computer with none is on).
fn set_device_on(key: String, on: bool, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            let val = if on { Value::Null } else { Value::Bool(false) };
            if let Err(e) = super::real::settings(&api, "app_settings_set", json!({ "patch": { "devices_enabled": { key: val } } })) {
                overlays::toast(Toast::error("Could not save").detail(e), cx);
            }
        }
        None => {
            let off = &mut cx.default_global::<DevicesOff>().0;
            off.retain(|k| k != &key);
            if !on {
                off.push(key);
            }
        }
    }
    cx.refresh_windows();
}

/// "Where Pilots run" (Reason's cloud and local page): where Pilots run unless one has its own
/// place (the `sandbox` key `pilot_place` falls back to: this computer or a paired one; it moved here from General) and this computer's switch (T3 Code's "This app,
/// Local environment"), in one card above the computers. No cloud row: the core has no cloud sandbox yet.
fn local_section(on: bool, cx: &mut App) -> Div {
    let switch = Toggle::new("device-local-runs-switch", on).on_change(|on, _, cx| set_local_runs(on, cx));
    open_section("Where Pilots run", None, cx)
        .child(super::ui::line("account-sandbox", PILOTS_RUN_ON, super::ui::app_setting("sandbox", cx), false).flush())
        .child(row("device-local", "Run Pilots on this computer").flush().right(sel("device-local-runs".into(), switch)).last(true))
}

/// Devices.
fn devices_for(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let api = nova_data::api(cx);
    let (all, places, chosen) = sandbox_list(cx);
    // `devices/open` is the scene of a computer opened; in the app a press on its row opens it.
    // `devices/this` is the scene of this computer opened, its work folder line with its settings.
    let (open, chosen) = if arg == "this" { (true, 0) } else { (ui(cx).sandbox_open || arg == "open", chosen) };
    let now = nova_data::now_ms();
    let (devs, waiting, held, gone) = match &api {
        Some(api) => {
            let list = device_list(api, cx);
            let extra: Vec<DeviceRow> = pairing(cx).stored.iter().filter(|s| list.devices.iter().all(|d| d.key != s.key)).cloned().collect();
            let p = pairing(cx);
            // A computer that was not there when the code was made has paired (Allow already folded the row): it is the new one.
            if !p.known.is_empty() {
                if let Some(d) = list.devices.iter().chain(&extra).find(|d| !d.this && !p.known.contains(&d.key)) {
                    (p.fresh, p.code, p.known) = (Some(d.key.clone()), None, vec![]);
                }
            }
            let fresh = p.fresh.clone();
            let access = pairing(cx).access.clone();
            let devs = list
                .devices
                .iter()
                .chain(&extra)
                .map(|d| {
                    // Its person compares the pairing number with this screen until its own yes (840).
                    let line = match &d.pair_number {
                        Some(n) => n.clone(),
                        None if fresh.as_deref() == Some(d.key.as_str()) => "Paired just now".to_string(),
                        // What it may read here is on the map, its arrows and its detail.
                        None => device_line(d, now),
                    };
                    let reads = access.iter().find(|(k, ..)| k == &d.key).map(|(_, s, b)| (*s, *b)).unwrap_or_default();
                    let agents = d.agents.iter().map(|a| a.name.clone()).collect();
                    // The person's pick in Where, else Auto: the icon its threads wear in the sidebar too.
                    let shown = crate::computers::Computer::of(Some(api), d);
                    Dev { key: d.key.clone(), remote: d.remote, name: shown.name, kind: shown.icon, line, online: d.online, this: d.this, folder: d.folder.clone(), asked: d.pair_number.is_some(), path: d.path.clone(), seen_at: d.seen_at, reads, agents, account: d.account, form: d.form.as_deref().and_then(crate::computers::form_word) }
                })
                .collect::<Vec<_>>();
            (devs, list.waiting, list.confirm, list.ended_there)
        }
        None => {
            // `devices/asked` (840): the second computer's own yes has not come, so its row keeps the pairing number.
            let asked = |i: usize| arg == "asked" && i == 1;
            let line = |i: usize, _: &str| if asked(i) { SAMPLE_NUMBER.to_string() } else { String::new() };
            // The sample's second computer may read this one's sessions, so the map draws its arrow.
            let sample = |i: usize, d: data::Device| Dev {
                key: String::new(),
                remote: d.kind == "server",
                kind: if i == 0 { this_form() } else { device_form(&d.name, d.kind == "server") },
                name: d.name,
                line: line(i, &d.line),
                online: d.online && !asked(i),
                this: i == 0,
                folder: (i == 0).then(|| "~/Work".into()),
                asked: asked(i),
                path: None,
                // The sample's offline computers were seen an hour and two hours ago.
                seen_at: (!d.online).then(|| now - 3_600_000 * i.saturating_sub(1) as i64),
                reads: if i == 1 { (Some(true), None) } else { (None, None) },
                agents: if i == 0 { vec![] } else { vec!["Claude Code".into(), "Codex".into()] },
                // `devices/account`: the second computer came through the person's GitHub account.
                account: arg == "account" && i == 1,
                form: None,
            };
            let devs = ui(cx).devices().into_iter().enumerate().map(|(i, d)| sample(i, d)).collect();
            let sample = DeviceJoin { request: String::new(), name: "Studio".into(), pair_number: SAMPLE_NUMBER.into(), kind: Default::default(), at: Some(now - 120_000) };
            // `devices/wait` (863): a computer waiting on this one's yes.
            let wait = if arg == "wait" { vec![sample.clone()] } else { vec![] };
            // `devices/removed`: Studio removed this computer; `devices/removed-asked`: and the person here asked again.
            let gone = if arg.starts_with("removed") { vec![DeviceEnded { key: String::new(), name: "Studio".into() }] } else { vec![] };
            (devs, wait, if arg == "confirm" { vec![sample] } else { vec![] }, gone)
        }
    };
    // `devices/read_held`: a linked computer's ask parked for the person's yes, as the card draws it.
    let reads: Vec<HeldReadRow> = match &api {
        Some(_) => pairing(cx).reads.clone(),
        None if arg == "read_held" => vec![HeldReadRow { req: "read-sample".into(), device: "studio".into(), scope: "brain", thread: None, at: now - 120_000 }],
        None => vec![],
    };
    // When each waiting computer asked (939): its request carries the time (`DeviceJoin.at`); the scenes' sample asked
    // two minutes ago. A held yes carries its own time too (964), which its row reads.
    let asked_at: Vec<Option<i64>> = match (&api, waiting.is_empty()) {
        (_, true) => vec![],
        (None, _) => vec![Some(now - 120_000)],
        (Some(_), _) => waiting.iter().map(|w| w.at).collect(),
    };
    let (code, for_server) = match &api {
        Some(_) => {
            let p = pairing(cx);
            p.code = p.code.take().filter(|c| c.expires_at > now);
            (p.code.clone(), p.server)
        }
        None => (None, false),
    };
    // As T3 Code puts it all together: one Add in the header, as T3
    // Code's linked environments have one. It opens the Add sheet with its two ways to link.
    // The Map needs a column it fits across; a narrower one (the smallest windows) reflows to the List.
    let roomy = where_map::roomy(cx);
    let map = roomy && (ui(cx).devices_map || arg.starts_with("map"));
    let add = Button::setting(ADD, "Add", ButtonKind::Secondary).icon("plus").on_click(|_, w, cx| where_add::open(false, w, cx));
    // The scenes' `devices/add_computer` and `devices/add_server`: the sheet opens on that way once the page is drawn.
    // The layer may be drawing this page, so whether the sheet is open is asked after the frame.
    if api.is_none() && matches!(arg, "add_computer" | "add_server") {
        let server = arg == "add_server";
        window.defer(cx, move |w, cx| {
            if !overlays::is_open(where_add::SHEET, cx) {
                where_add::open(server, w, cx);
            }
        });
    }
    let view = Segmented::view("devices-view", ["Map", "List"], if map { 0 } else { 1 }).on_change(|i, w, cx| update(w, cx, |st| st.devices_map = i == 0));
    let right = div().flex().items_center().gap(u(sp_4)).when(roomy, |d| d.child(sel("devices-view".into(), view))).child(sel(ADD.into(), add)).into_any_element();
    let mut card = open_section(LIST_HEAD, Some(right), cx);
    card = card.child(where_map::measure());
    // The scenes' open pairing row (`devices/pairing`): a fixed code, nothing is paired.
    match (&code, &api) {
        (Some(c), Some(api)) => card = card.child(pairing_row(Some(api), &c.code, for_server, cx)),
        (None, None) if arg == "pairing" => card = card.child(pairing_row(None, SAMPLE_CODE, false, cx)),
        // `devices/server`: Link a server's open row, the line with a fixed code.
        (None, None) if arg == "server" => card = card.child(pairing_row(None, SAMPLE_CODE, true, cx)),
        _ => {}
    }
    // This computer waits for the other's yes (805): its name and the pairing number, as that one's waiting row shows
    // them, so the two can be compared before the yes. The scenes' `devices/joining` draws a sample.
    let sample = (api.is_none() && arg == "joining").then(|| ("Studio".to_string(), SAMPLE_NUMBER.to_string(), i64::MAX));
    if let Some((name, number, _)) = pairing(cx).joining.clone().filter(|(.., until)| *until > now).or(sample) {
        let waiting = label("Waiting\u{2026}", Role::SECONDARY, cx.theme().text2);
        card = card.child(sel("device-joining".into(), row("device-joining-row", name.clone()).flush().lead(device_icon(device_form(&name, false), 16., cx), 15., 42.).role(Role::BODY).sub(joining_words(&name, &number)).right(waiting)));
    }
    // 840: why linking ended, in the joining row's place (`devices/ended`, `devices/expired`, `devices/restarted` draw
    // samples).
    let why = match arg {
        "ended" => Some("someone_else"),
        "expired" => Some("no_yes"),
        "restarted" => Some("restart"),
        _ => None,
    };
    let sample = why.filter(|_| api.is_none()).map(|w| ("Studio".to_string(), nova_data::peers::device_refusal(w, "Studio")));
    if let Some((name, line)) = pairing(cx).ended.clone().or(sample) {
        let dismiss = Button::setting("device-ended-dismiss", "Dismiss", ButtonKind::Secondary).on_click(|_, _, cx| {
            pairing(cx).ended = None;
            cx.refresh_windows();
        });
        let r = row("device-ended-row", name.clone()).flush().lead(device_icon(device_form(&name, false), 16., cx), 15., 42.).role(Role::BODY).sub(line);
        card = card.child(sel("device-ended".into(), r.right(sel("device-ended-dismiss".into(), dismiss))));
    }
    // A computer that removed this one: the link has ended there, said on its row until Dismiss forgets it, with
    // where this computer's ask to link again stands. Signed in to GitHub here, the row asks to link again; a computer
    // paired by a typed code, with no GitHub here, has Dismiss only.
    let rejoin = match &api {
        Some(api) => api.devices_rejoin(),
        None if arg == "removed-asked" => Some(Rejoin::Asked),
        None => Some(Rejoin::Out),
    };
    // Signed in, and whether the sign-in works (GitHub said who it is); the scenes are signed in.
    let github = match &api {
        _ if gone.is_empty() || rejoin != Some(Rejoin::Out) => (false, false),
        Some(_) => {
            let (on, user) = super::account::github_now(cx);
            (on == Some(true), user.is_some())
        }
        None => (true, true),
    };
    for (j, g) in gone.into_iter().enumerate() {
        let dismiss = Button::setting(ElementId::Name(format!("device-gone-dismiss-{j}").into()), "Dismiss", ButtonKind::Secondary);
        let dismiss = match &api {
            Some(api) => {
                let key = g.key.clone();
                dismiss.on_click(on(api, move || Action::Remove(key.clone())))
            }
            None => dismiss,
        };
        // A removal that named no computer: one of the person's computers did it.
        let name = Some(g.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| SOME_COMPUTER.to_string());
        let r = row(ElementId::Name(format!("device-gone-row-{j}").into()), name.clone()).flush().lead(device_icon(device_form(&name, false), 16., cx), 15., 42.).role(Role::BODY).sub(gone_line(rejoin));
        let mut r = r.right(sel(format!("device-gone-dismiss-{j}"), dismiss));
        if github.0 {
            let ask = Button::setting(ElementId::Name(format!("device-gone-ask-{j}").into()), "Ask to link again", ButtonKind::Secondary);
            let ask = match &api {
                Some(api) if github.1 => ask.on_click(on(api, || Action::LinkAgain)),
                // The sign-in does not work: it starts again on Profile, where its code shows, and the ask follows it in
                // (`github::app_finish`).
                Some(_) => ask.on_click(|ev, w, cx| {
                    super::github::app_start(cx);
                    super::go("account")(ev, w, cx);
                }),
                None => ask,
            };
            r = r.right(sel(format!("device-gone-ask-{j}"), ask));
        }
        card = card.child(sel(format!("device-gone-{j}"), r));
    }
    // 840: that computer said yes; Link asks this person to compare the number on both screens before anything links.
    for (j, h) in held.into_iter().enumerate() {
        let link = Button::decision(ElementId::Name(format!("device-link-{j}").into()), "Link", true).in_list();
        let no = Button::decision(ElementId::Name(format!("device-no-{j}").into()), "Decline", false).in_list();
        let (link, no) = match &api {
            Some(api) => {
                let (key, no_key) = (h.request.clone(), h.request.clone());
                (link.on_click(on(api, move || Action::Confirm(key.clone(), true))), no.on_click(on(api, move || Action::Confirm(no_key.clone(), false))))
            }
            None => (link, no),
        };
        let (ask, line) = ask_words(&h.name, &h.pair_number, true);
        let mut r = row(ElementId::Name(format!("device-held-{j}").into()), ask).flush().height(super::people::NEEDS_H).lead(device_icon(device_form(&h.name, false), 16., cx), 15., 42.).role(Role::BODY).sub(line);
        // 964: when the yes was heard, as the waiting row says when it asked; a narrow card gives the line to the number.
        if let Some(at) = h.at.filter(|_| ages_fit()) {
            r = r.right(super::people::age_cell(&format!("device-held-{j}"), nova_data::peers::age(at, now), cx));
        }
        card = card.child(sel(format!("device-held-{j}"), r.right(sel(format!("device-no-{j}"), no)).right(sel(format!("device-link-{j}"), link))));
    }
    let owners: Vec<usize> = all.iter().enumerate().map(|(i, s)| owner(s, places.get(i), &devs)).collect();
    // A computer and the place of the same name are one thing to the person (T3 Code's linked environments): one row,
    // which carries the place's Open and pencil and opens its settings below. Only other places (Docker) nest under it.
    let own = own_places(&devs, &all, &places, &owners);
    let local = local_runs_now(cx);
    // With no other computer the list is this computer's row ("No other computers yet" was too much writing).
    let listed = if map { 0 } else { devs.len() + all.len() - own.iter().flatten().count() };
    let n = listed + waiting.len() + reads.len();
    let mut k = 0;
    if map {
        card = card.child(map_view(arg, &devs, &own, &owners, &all, &places, now, api.as_ref(), window, cx));
    }
    let wide = super::reference_columns(super::Sub::Devices);
    // BRAND 18: plain rows need no column heads; only the reference's wide table names its two columns.
    if wide && !map {
        card = card.child(table_head(&[(42., "Device"), (470., "Pilots")], cx));
    }
    for (di, d) in devs.iter().enumerate().filter(|_| !map) {
        k += 1;
        let (needs, line) = match (d.this, d.asked) {
            (true, _) => folder_words(&d.line, d.folder.as_deref()),
            (_, true) => (None, asked_words(&d.name, &d.line)),
            _ => (None, d.line.clone()),
        };
        // A linked computer's switch (T3 Code's per-environment switch): its key in the app, its name in the scenes.
        let switch_key = (!d.this && !d.asked).then(|| if d.key.is_empty() { d.name.to_string() } else { d.key.clone() });
        let device_on = switch_key.as_ref().map(|k| device_on_now(k, cx));
        // The asked row's test handle names its line, so a test reads that the six groups are what is drawn (840).
        let drawn = format!("device-asked-{di}:{line}");
        let t = cx.theme().clone();
        // The row's bounds: the editor hangs under the row it edits, never over its name or its line.
        let row_slot = overlays::AnchorSlot::new();
        let mut r = row(ElementId::Name(format!("device-{di}").into()), d.name.clone()).flush().lead(icon_button(di, d, row_slot.clone(), cx), 15., 42.).role(Role::BODY);
        if !line.is_empty() {
            r = r.sub(line);
        }
        if let Some(lead) = needs {
            r = r.sub_lead(lead, t.warn);
        }
        // The name is edited where it stands; a click on it makes it a field.
        let id = if d.key.is_empty() { d.name.to_string() } else { d.key.clone() };
        let rename = renamable(d);
        match naming(cx).filter(|(k, _)| *k == id) {
            Some((_, field)) => r = r.title_el(sel(format!("device-name-field-{di}"), nova_kit::controls::field_well(&t).w(u(NAME_FIELD_W)).h(u(NAME_FIELD_H)).px(u(nova_kit::units::sp_4)).flex().items_center().child(field))),
            None if rename => {
                let name = d.name.to_string();
                r = r.on_title_click(format!("device-name-{di}"), move |w, cx| start_rename(id.clone(), name.clone(), w, cx));
            }
            None => {}
        }
        // Its state beside its name: the sidebar's dot, green while connected, grey while not; the words are its tip
        // (Online is a green status dot).
        if !d.this && !d.asked {
            let (word, on) = presence_word(d.online, d.seen_at.map(|at| now - at));
            let (said, ink) = (format!("device-{di}-status:{word}"), format!("device-{di}-dot:{}", if on { "green" } else { "grey" }));
            let dot = signal_dot(if on { t.ok } else { t.text3 }).debug_selector(move || ink);
            let status = div().id(ElementId::Name(format!("device-{di}-status").into())).debug_selector(move || said).tooltip(overlays::Tooltip::text(word)).child(dot);
            let account = d.account.then(|| sel(format!("device-{di}-account"), super::ui::meta(ACCOUNT_WORD, cx)));
            r = r.after(div().flex().items_center().gap(u(nova_kit::units::sp_4)).child(status).children(account));
        }
        if let Some(i) = own[di] {
            r = r.tinted(open && i == chosen).on_click(move |_, w, cx| update(w, cx, |st| st.open_sandbox(i)));
        }
        if d.asked {
            let waiting = sel(drawn, label("Waiting\u{2026}", Role::SECONDARY, t.text2));
            r = r.right(sel(format!("device-asked-{di}"), waiting));
        }
        // The row's one main action: Choose folder while this computer has none; a chosen one changes
        // in its open settings, or in its menu when it has none to open. It is the header's Add pill, not an ink fill
        // (an ink fill ate a lot of screen space for a one-time click).
        if d.this && d.folder.is_none() {
            r = r.right(folder_button(api.as_ref(), CHOOSE_FOLDER, ButtonKind::Secondary));
        }
        if let (Some(key), Some(on)) = (switch_key, device_on) {
            let switch = Toggle::new(ElementId::Name(format!("device-on-{di}-switch").into()), on).on_change(move |on, _, cx| set_device_on(key.clone(), on, cx));
            let tip = div().id(ElementId::Name(format!("device-on-{di}-tip").into())).tooltip(overlays::Tooltip::text(LIST_HEAD)).child(switch);
            r = r.right(sel(format!("device-on-{di}"), tip));
        }
        let place = own[di].map(|i| (i, all[i].action, places.get(i).cloned()));
        r = r.right(device_menu(di, d, place, api.as_ref(), rename));
        let r = r.last(k == n && (!open || owners[chosen] != di));
        // A right-click on the row edits its name and icon, as a right-click on a thread's computer does.
        let (dev, under) = (d.clone(), row_slot.clone());
        let r = div().id(ElementId::Name(format!("device-row-{di}").into())).relative().w_full().on_context_menu(move |at, w, cx| {
            let anchor = under.rect(cx).unwrap_or_else(|| overlays::context::anchor_at(at, cx));
            crate::computers::edit(&computer(&dev), anchor, w, cx);
        }).child(r).child(row_slot.probe());
        match own[di] {
            Some(i) => card = card.child(div().w_full().debug_selector(move || format!("dev-{di}-sb-{i}")).child(r)),
            None => card = card.child(r),
        }
        for (i, s) in all.iter().enumerate().filter(|(i, _)| owners[*i] == di && own[di] != Some(*i)) {
            k += 1;
            card = card.child(sandbox_row(di, i, s, places.get(i).cloned(), open && i == chosen, k == n && (!open || owners[chosen] != di), cx));
        }
        // The chosen computer (or a place on it) opens here, under its own rows.
        if open && owners[chosen] == di {
            let last = k == n;
            let work = d.folder.as_ref().filter(|_| d.this && own[di] == Some(chosen)).map(|f| {
                let path = mono(f.to_string(), 13., cx.theme().text2);
                div().flex().items_center().gap(u(sp_6)).child(path).child(folder_button(api.as_ref(), "Choose", ButtonKind::Secondary)).into_any_element()
            });
            let block = sandbox_rows(&all[chosen], places.get(chosen).cloned(), work, d.this, cx).debug_selector(|| "dev-open".into());
            card = card.child(if last { block } else { block.border_b(nova_kit::units::hair(0.5)).border_color(cx.theme().hairline) });
        }
    }
    for (j, w) in waiting.into_iter().enumerate() {
        k += 1;
        let (yes, no) = (w.request.clone(), w.request);
        let allow = Button::decision(ElementId::Name(format!("device-allow-{j}").into()), "Link", true).in_list();
        let decline = Button::decision(ElementId::Name(format!("device-decline-{j}").into()), "Decline", false).in_list();
        let (allow, decline) = match &api {
            Some(api) => (allow.on_click(on(api, move || Action::Answer(yes.clone(), true))), decline.on_click(on(api, move || Action::Answer(no.clone(), false)))),
            None => (allow, decline),
        };
        let (ask, line) = ask_words(&w.name, &w.pair_number, false);
        let mut r = row(ElementId::Name(format!("device-wait-{j}").into()), ask).flush().height(super::people::NEEDS_H).lead(device_icon(device_form(&w.name, false), 16., cx), 15., 42.).role(Role::BODY).sub(line.clone()).sub_meta();
        // The age is drawn only on a card as wide as the reference; a narrower one keeps the line and the two pills.
        if let Some(at) = asked_at.get(j).copied().flatten().filter(|_| ages_fit()) {
            r = r.right(super::people::age_cell(&format!("device-wait-{j}"), nova_data::peers::age(at, now), cx));
        }
        // The row's test handle names its line, so a test reads what is drawn (the first two groups).
        card = card.child(sel(format!("device-wait-{j}:{line}"), r.right(sel(format!("device-decline-{j}"), decline)).right(sel(format!("device-allow-{j}"), allow)).last(k == n)));
    }
    // The remote-read asks parked for this person's yes (617): the computer, what it wants to read, and the three
    // ways the card answers — Once writes nothing, Always signs a grant, Never signs a deny.
    for (j, h) in reads.iter().enumerate() {
        k += 1;
        let name = devs
            .iter()
            .find(|d| d.key == h.device)
            .map(|d| d.name.to_string())
            .unwrap_or_else(|| if api.is_none() { "Studio".to_string() } else { "A linked computer".to_string() });
        let what = if h.scope == "brain" { "brain" } else { "sessions" };
        let once = Button::decision(ElementId::Name(format!("read-once-{j}").into()), "Once", false).in_list();
        let always = Button::decision(ElementId::Name(format!("read-always-{j}").into()), "Always", true).in_list();
        let never = Button::decision(ElementId::Name(format!("read-never-{j}").into()), "Never", false).in_list();
        let (once, always, never) = match &api {
            Some(api) => {
                let (req, key, key2, scope) = (h.req.clone(), h.device.clone(), h.device.clone(), h.scope);
                (
                    once.on_click(on(api, move || Action::ReadOnce(req.clone()))),
                    always.on_click(on(api, move || Action::ReadAccess(key.clone(), scope, true))),
                    never.on_click(on(api, move || Action::ReadAccess(key2.clone(), scope, false))),
                )
            }
            None => (once, always, never),
        };
        let r = row(ElementId::Name(format!("read-held-{j}").into()), name.clone()).flush().height(super::people::NEEDS_H).lead(device_icon(device_form(&name, false), 16., cx), 15., 42.).role(Role::BODY).sub(format!("asks to read your {what}"));
        card = card.child(sel(format!("read-held-{j}"), r.right(sel(format!("read-never-{j}"), never)).right(sel(format!("read-once-{j}"), once)).right(sel(format!("read-always-{j}"), always)).last(k == n)));
    }
    let mailbox = super::where_mailbox::section(arg, cx);
    column("Devices", None, cx).child(super::ui::lead(local_section(local, cx))).child(gap(super::ui::CARD_GAP, card)).child(gap(super::ui::CARD_GAP, mailbox))
}

/// The Map (`where_map`) with the chosen computer's detail under it, in the same section: its link, what it offers and
/// may read, its sandboxes and what to do with it. The scenes' `devices/map_chosen` opens the second computer,
/// `devices/map_here` this one, and `devices/map_search` has "stu" typed.
#[allow(clippy::too_many_arguments)]
fn map_view(arg: &str, devs: &[Dev], own: &[Option<usize>], owners: &[usize], all: &[data::Sandbox], places: &[Place], now: i64, api: Option<&Arc<Api>>, window: &mut Window, cx: &mut App) -> Div {
    use where_map::Line;
    let id_of = |d: &Dev| if d.key.is_empty() { d.name.to_string() } else { d.key.clone() };
    if api.is_none() && arg == "map_chosen" && where_map::state(cx).chosen.is_none() {
        where_map::state(cx).chosen = devs.get(1).map(id_of);
    }
    if api.is_none() && arg == "map_here" && where_map::state(cx).chosen.is_none() {
        where_map::state(cx).chosen = devs.first().map(id_of);
    }
    if api.is_none() && arg == "map_search" && nova_kit::controls::search_query(where_map::SEARCH, cx).is_empty() {
        nova_kit::controls::search_stage(where_map::SEARCH, "stu");
    }
    let nodes: Vec<where_map::Node> = devs
        .iter()
        .enumerate()
        .map(|(di, d)| {
            let id = id_of(d);
            let on = d.this || d.asked || device_on_now(&id, cx);
            let line = where_map::line_of(d.online, d.path.as_deref(), on);
            let pilots = own[di].map(|i| all[i].pilots.to_string()).filter(|p| !p.is_empty() && p != "None");
            // The state is the list's dot beside the name; the line says only Pilots, a wait or off.
            let (dot, sub) = match (d.asked, line) {
                _ if d.this => (None, String::new()),
                (true, _) => (None, "Waiting\u{2026}".to_string()),
                (_, Line::Off) => (None, "Turned off".to_string()),
                (_, Line::Direct | Line::Relay) => (Some((true, presence_word(true, None).0)), pilots.unwrap_or_default()),
                _ => (Some((false, presence_word(false, d.seen_at.map(|at| now - at)).0)), String::new()),
            };
            let reads = (!d.this).then(|| where_map::reads_word(d.reads.0, d.reads.1)).flatten();
            where_map::Node { id, name: d.name.clone(), kind: d.kind, this: d.this, line, dot, sub, reads }
        })
        .collect();
    let choose = |id: String, w: &mut Window, cx: &mut App| {
        let s = where_map::state(cx);
        s.chosen = if s.chosen.as_deref() == Some(id.as_str()) { None } else { Some(id) };
        w.refresh();
    };
    let t = cx.theme().clone();
    let frame = where_map::map(&nodes, super::card_w(super::Sub::Devices), choose, window, cx);
    let summary = label(where_map::summary(&nodes), Role::META, t.text3).debug_selector(|| "devices-map-summary".into());
    let mut out = div().w_full().pt(u(nova_kit::units::sp_6)).flex().flex_col().gap(u(sp_4)).child(frame).child(summary);
    let chosen = where_map::state(cx).chosen.clone();
    if let Some(di) = chosen.and_then(|c| devs.iter().position(|d| id_of(d) == c)) {
        let nested: Vec<AnyElement> = all.iter().enumerate().filter(|(i, _)| owners[*i] == di && own[di] != Some(*i)).map(|(i, s)| sandbox_row(di, i, s, places.get(i).cloned(), false, false, cx)).collect();
        out = out.child(device_detail(&devs[di], &nodes[di], nested, api, cx));
    }
    out
}

/// A chosen computer on the map: its line, what it offers and may read here, its sandboxes, and a 60:40:40 decision
/// row (Run here, Describe screen, Remove). This computer's: its work folder and sandboxes, Open terminal and Add
/// sandbox.
fn device_detail(d: &Dev, n: &where_map::Node, nested: Vec<AnyElement>, api: Option<&Arc<Api>>, cx: &mut App) -> Div {
    use nova_kit::controls::PillSize;
    let t = cx.theme().clone();
    let real = ui(cx).real.is_some();
    let mut block = div().debug_selector(|| "dev-detail".into()).w_full().flex().flex_col();
    let head = row("dev-detail-head", d.name.clone()).flush().lead(device_icon(d.kind, 16., cx), 15., 42.).role(Role::BODY);
    let sub = if d.this { d.line.clone() } else { n.sub.clone() };
    block = block.child(if sub.is_empty() { head } else { head.sub(sub) });
    let own = |id: &'static str, title: &'static str, control: AnyElement| line(id, title, control, false).flush().lead(div(), 15., OWN_X);
    // One of the person's computers is the host: new links and shares are made there, and choosing another moves it.
    if !d.remote {
        let on = api.and_then(|a| a.devices_host()).is_some_and(|h| h == d.key);
        let mut switch = Toggle::new("dev-detail-host-switch", on);
        if let Some(api) = api {
            let (api, key) = (api.clone(), d.key.clone());
            switch = switch.on_change(move |on, w, cx| {
                act(&api, Action::Host(on.then(|| key.clone())), cx);
                w.refresh();
            });
        }
        block = block.child(own("dev-detail-host", HOST_TITLE, sel("dev-detail-host".into(), switch).into_any_element()));
    }
    let foot = match d.this {
        true => {
            let folder = d.folder.clone().map_or_else(|| label("None", Role::SECONDARY, t.text2).into_any_element(), |f| mono(f, 13., t.text2).into_any_element());
            let work = div().flex().items_center().gap(u(sp_6)).child(folder).child(folder_button(api, "Choose", ButtonKind::Secondary)).into_any_element();
            block = block.child(own("dev-detail-folder", "Work folder", work));
            let open = Button::decision("dev-detail-open", "Open terminal", true).on_click(|_, w, cx| open_here(w, cx));
            let add = Button::decision("dev-detail-add-sandbox", "Add sandbox", false).when(real, |b| b.on_click(|_, w, cx| add_sheet(w, cx)));
            kcard::decision_row("dev-detail-foot", [open, add])
        }
        false => {
            let agents = if d.agents.is_empty() { "None".to_string() } else { d.agents.join(", ") };
            block = block.child(own("dev-detail-agents", "Agents it offers", label(agents, Role::SECONDARY, t.text2).into_any_element()));
            for (sel_id, title, scope, on) in [("dev-detail-sessions", "Reads your sessions", "session_body", d.reads.0 == Some(true)), ("dev-detail-brain", "Reads your brain", "brain", d.reads.1 == Some(true))] {
                let mut switch = Toggle::new(ElementId::Name(format!("{sel_id}-switch").into()), on);
                if let Some(api) = api {
                    let (api, key) = (api.clone(), d.key.clone());
                    switch = switch.on_change(move |on, w, cx| {
                        act(&api, Action::ReadAccess(key.clone(), scope, on), cx);
                        w.refresh();
                    });
                }
                block = block.child(own(sel_id, title, sel(sel_id.into(), switch).into_any_element()));
            }
            let (word, what) = match api {
                Some(api) => run_item(api, &d.key),
                None => ("Run here".to_string(), Action::RunHere(d.key.clone())),
            };
            let run = Button::decision("dev-detail-run", word, true);
            let screen = Button::decision("dev-detail-screen", "Describe screen", false);
            let remove = Button::new("dev-detail-remove", ButtonKind::Destructive).label("Remove").size(PillSize::Medium);
            let (run, screen, remove) = match api {
                Some(api) => {
                    let (a, key, name) = (api.clone(), d.key.clone(), d.name.to_string());
                    let screen_key = d.key.clone();
                    let remove = remove.on_click(move |_, w, cx| {
                        let (a, key) = (a.clone(), key.clone());
                        let yes = move |w: &mut Window, cx: &mut App| {
                            act(&a, Action::Remove(key.clone()), cx);
                            where_map::state(cx).chosen = None;
                            w.refresh();
                        };
                        confirm_remove(&name, yes, w, cx);
                    });
                    (run.on_click(on(api, move || what.clone())), screen.on_click(on(api, move || Action::Screen(screen_key.clone()))), remove)
                }
                None => (run, screen, remove),
            };
            kcard::decision_row("dev-detail-foot", [run, screen, remove])
        }
    };
    block.children(nested).child(div().pt(u(nova_kit::units::sp_6)).pb(u(nova_kit::units::sp_2)).child(foot))
}

#[cfg(test)]
pub(super) const LIST_HEAD_SEL: &str = "section-head-Available to Pilots";

#[cfg(test)]
mod devices_tests {
    //! 617 on a throwaway store: this computer's peer state on the in-memory network with two simulated devices (a
    //! laptop it pairs, a phone the laptop pairs), the page driven by clicks. Never a real network or the person's data.
    use super::*;
    use gpui::{point, px, Context, Modifiers, Render, TestAppContext, VisualTestContext};
    use nova_data::seq_shell::peers::commands::{spawn_pump, Peers, PeersApp};
    use nova_data::seq_shell::peers::machine::{Machine, NetFactory, REDEEM_RETRY_MS};
    use nova_data::seq_shell::peers::net::{MemNetwork, Net};
    use nova_data::seq_shell::peers::store::PeerDb;
    use nova_data::seq_shell::peers::testing::MemVault;
    use nova_data::seq_shell::peers::devices::DeviceRow;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The page with the overlay layer over it, as the app draws them (a sheet's buttons are clicked there).
    struct Layered;

    impl Render for Layered {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(devices("", window, cx)).child(overlays::layer(cx))
        }
    }

    fn machine(net: &MemNetwork, name: &str, now: i64) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Ana", f, now).unwrap();
        m.acknowledge(now).unwrap();
        m.set_device_name(name);
        m.choose_device_folder(std::env::temp_dir(), now).unwrap();
        m
    }

    /// The simulated devices on their own clock (a step past the redeem retry each round), this computer on its pump
    /// thread and on each round here; the page until `done`. At most 10 s.
    fn spin(what: &str, cx: &mut VisualTestContext, home: &Peers, others: &mut [&mut Machine], clock: &mut i64, done: impl Fn(&mut VisualTestContext) -> bool) {
        spin_as(true, what, cx, home, others, clock, done)
    }

    /// [`spin`], the simulated devices' people saying yes to a held pairing only with `yes` (840).
    fn spin_as(yes: bool, what: &str, cx: &mut VisualTestContext, home: &Peers, others: &mut [&mut Machine], clock: &mut i64, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..500 {
            *clock += REDEEM_RETRY_MS;
            for m in others.iter_mut() {
                m.pump(*clock).unwrap();
                if yes {
                    yes_to_held(m, *clock);
                }
                m.take_events();
            }
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: {what}: {:?}", names(cx));
    }

    /// The person on `m` checks the number on both screens and says yes to every computer whose yes waits there (840).
    fn yes_to_held(m: &mut Machine, now: i64) {
        for c in m.device_list().confirm {
            m.confirm_pairing(&c.request, true, now).unwrap();
        }
    }

    fn click(cx: &mut VisualTestContext, sel: &'static str) {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(point(b.left() + px(4.), b.top() + px(4.)), Modifiers::none());
        cx.run_until_parked();
    }

    /// The notice's yes as a first press that links gives it (`accept_first`), for a test about what comes after.
    fn accept_notice(cx: &mut VisualTestContext) {
        cx.update(|_, cx| accept_first(&nova_data::api(cx).expect("the person's data"), cx)).expect("peer chats start");
        cx.update(|_, cx| pairing(cx).list = None);
        cx.run_until_parked();
    }

    /// The header's Add, then one way in its sheet: `add-device` is Show my code instead (the sheet closes on it),
    /// `add-server` is Link a server, whose line the sheet shows; the sheet is then put away so the page's pairing row
    /// takes the pointer.
    /// Contract change (617 Map and Add sheet): Add opened a menu of three; it opens one sheet with two ways to link.
    fn add(cx: &mut VisualTestContext, what: &'static str) {
        // A closing sheet's ghost takes the pointer while it fades (80 ms), and the pairing row's Cancel is drawn under
        // it: the layer at rest leaves no ghost, as a person's next click finds it.
        cx.update(|_, cx| overlays::settle(cx));
        click(cx, ADD);
        placed(cx);
        click(cx, what);
        if cx.update(|_, cx| overlays::is_open(where_add::SHEET, cx)) {
            cx.update(overlays::close);
        }
        cx.update(|_, cx| overlays::settle(cx));
        placed(cx);
    }

    /// A menu is measured on one frame and placed on the next: draw until its rows are where a click finds them.
    fn placed(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
    }

    /// Link on the waiting row: the one yes.
    fn allow(cx: &mut VisualTestContext) {
        click(cx, "device-allow-0");
    }

    fn names(cx: &mut VisualTestContext) -> Vec<String> {
        rows(cx).into_iter().map(|d| d.name).collect()
    }

    fn rows(cx: &mut VisualTestContext) -> Vec<DeviceRow> {
        cx.update(|_, cx| pairing(cx).list.clone().map(|l| l.devices).unwrap_or_default())
    }

    /// Without the peer-chats notice accepted, opening Devices starts nothing and the page says nothing about it: the
    /// Add sheet says the notice before every press that links, and the first such press starts this computer's node
    /// (on the in-memory network). Then Connect, a waiting computer's Allow and the circle with presence and path work
    /// as on a node that started with the app. "No other computers yet" was too much writing: alone, the list is this
    /// computer's row.
    #[gpui::test]
    fn the_page_leaves_the_notice_to_add_and_the_first_press_that_links_accepts_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-notice", nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
        let peer_dir = booted.paths.data.join("peers");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let live = cx.update(|cx| nova_data::api(cx).unwrap()).live.get().unwrap().clone();
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        // Contract change (the first press accepts, as People's Add friend does): the page had the notice and its own
        // Accept; the notice is said only in the Add sheet, over the presses that link.
        assert!(cx.debug_bounds("pair-notice").is_none() && cx.debug_bounds("pair-accept").is_none(), "no notice row, no Accept");
        assert_eq!(starts.load(Ordering::SeqCst), 0, "opening Devices starts nothing");
        assert!(live.peers.get().is_none() && !peer_dir.exists(), "no node, no peer store");
        assert_eq!(rows(cx).len(), 1, "this computer");
        assert!(cx.debug_bounds("device-none").is_none(), "no line says there are no others");
        // Contract change: Add's sheet offers its two ways at once, the notice one line in it, and opening it starts
        // nothing (`add_before_the_notice_offers_its_ways_and_the_first_press_accepts`).
        click(cx, ADD);
        placed(cx);
        for shown in ["add-device", "pair-code-field", "devices-add-notice"] {
            assert!(cx.debug_bounds(shown).is_some(), "{shown}: the sheet's ways, and the notice");
        }
        cx.update(overlays::close);
        cx.update(|_, cx| overlays::settle(cx));
        placed(cx);
        assert_eq!(starts.load(Ordering::SeqCst), 0);

        let mut clock = nova_data::now_ms();
        let mut laptop = machine(&net, "Laptop", clock);
        add(cx, "add-device");
        assert_eq!(starts.load(Ordering::SeqCst), 1, "the first press starts the node");
        let home = live.peers.get().expect("the node the press started").clone();
        home.with(|m| m.choose_device_folder(std::env::temp_dir(), nova_data::now_ms())).expect("a work folder");
        assert!(home.with(|m| Ok(m.consented() && m.is_online())).expect("its state"));
        let link = cx.update(|_, cx| pairing(cx).code.clone()).expect("the same press shows a code").link;
        assert!(cx.debug_bounds("pairing").is_some(), "the code the other computer types");
        for gone in ["pair-qr", "pair-phone"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone}: no phone client");
        }
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches the page", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        allow(cx);
        spin("the laptop is listed, online, with its path", cx, &home, &mut [&mut laptop], &mut clock, |cx| {
            rows(cx).get(1).is_some_and(|d| d.name == "Laptop" && d.online && d.path.as_deref() == Some("direct"))
        });
        assert!(cx.debug_bounds("pair-qr").is_none() && cx.debug_bounds("device-more-1").is_some());
        assert_eq!(starts.load(Ordering::SeqCst), 1, "one node");
    }

    /// Away from home: Show my code before this computer has reached its relay asks again quietly
    /// instead of a toast at once, and shows the code once the relay is reached; still unreached after a few seconds,
    /// it says so once.
    #[gpui::test]
    fn show_my_code_waits_quietly_for_the_relay(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-relay", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        accept_notice(cx);
        let toasts = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        let code = |cx: &mut VisualTestContext| cx.update(|_, cx| pairing(cx).code.clone());
        let tick = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(std::time::Duration::from_millis(600));
            cx.run_until_parked();
        };

        net.set_relay(Some(0));
        add(cx, "add-device");
        assert!(toasts(cx).is_empty(), "no toast while the relay is reached: {:?}", toasts(cx));
        assert!(code(cx).is_none(), "no code without the relay");
        tick(cx);
        assert!(code(cx).is_none() && toasts(cx).is_empty());
        net.set_relay(Some(2));
        tick(cx);
        assert!(code(cx).is_some(), "the code once the relay is reached");
        assert!(toasts(cx).is_empty(), "{:?}", toasts(cx));

        cx.update(|_, cx| pairing(cx).code = None);
        net.set_relay(Some(0));
        add(cx, "add-device");
        for _ in 0..RELAY_TRIES + 2 {
            tick(cx);
        }
        assert!(code(cx).is_none());
        assert_eq!(toasts(cx), ["Still reaching the relay. Try again in a moment."], "said once, after a few seconds");
    }

    /// Consistency: Choose folder and the Add pills looked alike, and a one-time click
    /// ate a lot of screen space: Choose folder is
    /// the header's Add pill (its height, an outline, no ink fill), and this computer's row is a standard two-line row
    /// with its name and line in the middle of it.
    /// Contract change: Choose folder was the row's ink primary (and the notice's Accept, since gone, a filled button).
    #[gpui::test]
    fn choose_folder_is_the_add_pill_on_a_standard_row(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-pills", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let add = cx.debug_bounds(ADD).expect("Add");
        let inks: Vec<_> = cx.debug_selectors().into_iter().filter(|(s, _)| s == nova_kit::controls::INK_PRIMARY).map(|(_, b)| b).collect();
        // Contract change: the notice has no Accept of its own any more, so only the folder's pill is measured.
        let b = cx.debug_bounds("device-folder").expect("device-folder is drawn");
        assert!((f32::from(b.size.height) - f32::from(add.size.height)).abs() < 0.5, "device-folder is Add's height: {b:?} {add:?}");
        assert!(!inks.iter().any(|i| b.contains(&i.center())), "device-folder is an outline pill, not an ink fill: {b:?}");
        let row = cx.debug_bounds("device-0").expect("this computer's row");
        let (title, lead) = (cx.debug_bounds("device-0-title-label").expect("its name"), cx.debug_bounds("device-0-detail-lead:Needs a work folder").expect("its line"));
        assert!((f32::from(row.size.height) - f32::from(nova_kit::u(super::super::ui::GROUP_TWO_LINE_H))).abs() < 0.5, "a standard two-line row: {row:?}");
        let (above, below) = (f32::from(title.top() - row.top()), f32::from(row.bottom() - lead.bottom()));
        assert!((above - below).abs() <= 1.0, "its name and line sit in the middle of it: {above} over, {below} under");
    }

    /// At the smallest window "Needs a work folder" is drawn whole: it wraps inside the row's text column, never cut
    /// to "Needs a work folde", and the row grows to hold it. At the default window it is one line in a standard row
    /// (`choose_folder_is_the_add_pill_on_a_standard_row`).
    #[gpui::test]
    fn needs_a_work_folder_wraps_at_the_smallest_window(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-folder-wrap", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        // The page in the smallest window's Settings sheet is about 360 wide (beside the sheet's nav); this harness
        // draws the page alone, so its window is that wide.
        cx.simulate_resize(gpui::size(px(360.), px(900.)));
        cx.run_until_parked();
        let (row, text) = (cx.debug_bounds("device-0").expect("this computer's row"), cx.debug_bounds("device-0-text").expect("its text column"));
        let lead = cx.debug_bounds("device-0-detail-lead:Needs a work folder").expect("its line");
        assert!(lead.right() <= text.right() + px(0.5), "the line ends inside its column, not cut by it: {lead:?} in {text:?}");
        assert!(lead.bottom() <= row.bottom() && lead.top() >= row.top(), "and inside its row: {lead:?} in {row:?}");
    }

    /// The folder onboarding chose is this computer's work folder (Devices said "Needs a work folder" right
    /// after onboarding chose one): Devices takes the folder new threads open in once setup is done. Before setup is
    /// done it still asks (control).
    #[gpui::test]
    fn the_folder_onboarding_chose_is_this_computers_work_folder(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-onboarded", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        let root = nova_data::testing::TestDir::new("settings-devices-onboarded-folder");
        let path = root.path().display().to_string();
        booted.api.store.lock().unwrap().add_project(&path, "site", &path).unwrap();
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, vcx) = cx.add_window_view(|_, _| Layered);
        vcx.run_until_parked();
        accept_notice(vcx);
        vcx.update(|_, cx| pairing(cx).list = None);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("device-0-detail-lead:Needs a work folder").is_some(), "control: setup not done, it asks");
        api.first_run_set_done(true).unwrap();
        vcx.update(|_, cx| pairing(cx).list = None);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("device-0-detail-lead:Needs a work folder").is_none(), "the onboarding folder counts");
        let this = api.devices_list().unwrap().devices.into_iter().find(|d| d.this).expect("this computer");
        // Resolved as Devices keeps it (seq-shell's real_path): Windows' verbatim `\\?\` prefix dropped.
        let real = nova_data::seq_clis::strip_verbatim(&std::fs::canonicalize(&path).unwrap()).display().to_string();
        assert_eq!(this.folder.as_deref(), Some(real.as_str()), "the folder setup chose");
    }

    /// Link a server (docs/PEER-CHATS-PLAN.md): the header's button makes a fresh device code and the row shows the
    /// one line a server runs with it, the script's own address and flags; Copy and Cancel sit on the row, Cancel folds
    /// it, and Add device after it shows the bare code again.
    #[gpui::test]
    fn link_a_server_shows_the_line_to_paste_with_a_fresh_code(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-server", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        accept_notice(cx);
        assert!(cx.debug_bounds(ADD).is_some(), "Add is in the Devices header");
        assert!(cx.debug_bounds("pairing").is_none(), "nothing is pairing yet");

        add(cx, "add-server");
        let code = cx.update(|_, cx| pairing(cx).code.clone()).expect("a code").code;
        assert!(!code.is_empty());
        let line = format!("pairing-line:curl -fsSL {}/install-node.sh | sh -s -- --join {code} --accept-notice", node_base());
        assert!(cx.debug_selectors().iter().any(|(s, _)| *s == line), "the row draws the line with this code: {line}");
        for id in ["pairing", "pairing-copy", "pairing-cancel"] {
            assert!(cx.debug_bounds(id).is_some(), "{id} is drawn");
        }
        assert!(cx.debug_bounds("pairing-code").is_none(), "the bare code is not shown beside the line");
        let (strip, card) = (cx.debug_bounds(line.leak()).unwrap(), cx.debug_bounds("pairing").unwrap());
        assert!(strip.right() <= card.right() && strip.left() >= card.left(), "the line stays inside the card: {strip:?} in {card:?}");

        click(cx, "pairing-cancel");
        assert!(cx.debug_bounds("pairing").is_none(), "Cancel folds the row");
        add(cx, "add-device");
        assert!(cx.debug_bounds("pairing-code").is_some(), "Add device shows the code to type");
        // A paired verify-nova run reads the code another computer types from this handle (script.rs `note`).
        let code = cx.update(|_, cx| pairing(cx).code.clone()).expect("a code").code;
        let shown = format!("pairing-code:{code}");
        assert!(cx.debug_selectors().iter().any(|(s, _)| *s == shown), "the code's handle carries the code: {shown}");
        assert!(!cx.debug_selectors().iter().any(|(s, _)| s.starts_with("pairing-line")), "and no server line");
    }

    /// The line is the install script's documented one: its default address, a trailing slash on a mirror dropped.
    #[test]
    fn the_server_line_is_the_install_scripts_own() {
        let script = include_str!("../../../../../scripts/install-node.sh");
        let default = "https://github.com/naidx0/nova/releases/latest/download";
        assert!(script.contains(&format!("BASE=\"${{SEQ_NODE_BASE_URL:-{default}}}\"")), "the page's default address is the script's");
        assert!(script.contains("--join) JOIN=") && script.contains("--accept-notice) ACCEPT="), "the script takes both flags");
        assert_eq!(server_line(default, "K7M2QX"), format!("curl -fsSL {default}/install-node.sh | sh -s -- --join K7M2QX --accept-notice"));
        assert_eq!(server_line("http://mirror.test/", "A1"), "curl -fsSL http://mirror.test/install-node.sh | sh -s -- --join A1 --accept-notice");
    }

    /// T10: Add device starts pairing in place under the Devices header: the pairing row (where to type the code, the
    /// code, Copy, Waiting, Cancel); Cancel folds it; when a computer pairs, the row folds and the computer's row says
    /// "Paired just now". On the in-memory network, never a real host.
    #[gpui::test]
    fn add_device_pairs_in_place_and_folds_when_the_computer_arrives(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-add", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let live = cx.update(|cx| nova_data::api(cx).unwrap()).live.get().unwrap().clone();
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        accept_notice(cx);
        let home = live.peers.get().unwrap().clone();
        home.with(|m| m.choose_device_folder(std::env::temp_dir(), nova_data::now_ms())).unwrap();
        assert!(cx.debug_bounds(ADD).is_some(), "the pill is in the Devices header");
        assert!(cx.debug_bounds("pairing").is_none(), "nothing is pairing yet");

        add(cx, "add-device");
        for id in ["pairing", "pairing-code", "pairing-copy", "pairing-cancel"] {
            assert!(cx.debug_bounds(id).is_some(), "{id} is drawn under the header");
        }
        let code = cx.update(|_, cx| pairing(cx).code.clone()).expect("a code");
        assert!(!code.code.is_empty());
        click(cx, "pairing-cancel");
        assert!(cx.debug_bounds("pairing").is_none(), "Cancel folds the pairing row");

        let mut clock = nova_data::now_ms();
        let mut laptop = machine(&net, "Laptop", clock);
        add(cx, "add-device");
        assert!(cx.debug_bounds("pairing").is_some());
        let link = cx.update(|_, cx| pairing(cx).code.clone()).expect("a code").link;
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches the page", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        allow(cx);
        // 840 review: until the laptop's own yes, its row here keeps the pairing number its person compares.
        spin_as(false, "the laptop holds this computer's yes", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-asked-1").is_some());
        let number = home.with(|m| Ok(m.pair_number_with(&laptop.key()))).unwrap();
        assert_eq!(rows(cx)[1].pair_number.as_deref(), Some(number.as_str()), "the six groups stay on its row");
        // Contract change: the line was the six groups alone beside a bare "Waiting", which did not say for what. It
        // is now the six groups and then what the row waits for: the other computer's Link.
        let drawn = format!("device-asked-1:{number}. Press Link on Laptop to finish.");
        assert!(cx.debug_selectors().iter().any(|(s, _)| *s == drawn), "the row's drawn line is the six groups and what it waits for");
        for _ in 0..50 {
            if !laptop.device_list().confirm.is_empty() {
                break;
            }
            spin_as(false, "the laptop's retry", cx, &home, &mut [&mut laptop], &mut clock, |_| true);
        }
        assert_eq!(laptop.device_list().confirm.len(), 1, "the laptop holds this computer's yes");
        assert!(cx.debug_bounds("device-asked-1").is_some(), "the number stays while its yes has not come");
        spin("the laptop is listed", cx, &home, &mut [&mut laptop], &mut clock, |cx| rows(cx).get(1).is_some_and(|d| d.name == "Laptop" && d.online));
        // Its Link: it takes its admission in the link's chat, and the number goes (840 round 3).
        spin("linked: the number goes", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-asked-1").is_none());
        assert!(cx.debug_bounds("pairing").is_none(), "the pairing row folds when the computer arrives");
        assert!(cx.update(|_, cx| pairing(cx).fresh.is_some()), "the new row says Paired just now");
        assert!(cx.debug_bounds("device-more-1").is_some(), "the new device row is listed");
    }

    /// Renaming is easy: rename by clicking the name, edited in place (Enter saves,
    /// Escape cancels). A click on this computer's name makes it a field holding it; Escape keeps the old name, Enter
    /// keeps the new one in the peer store the others are sent it from; the menu's Rename makes the same field.
    #[gpui::test]
    fn a_computer_is_renamed_where_its_name_stands(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-rename");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let home: Peers = Arc::new(PeersApp::on(machine(&MemNetwork::new(), "Studio", nova_data::now_ms())));
        assert!(api.live.get().unwrap().peers.set(home.clone()).is_ok());
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let stored = || home.with(|m| Ok(m.device_list().devices[0].name.clone())).unwrap();
        assert!(cx.debug_bounds("device-name-field-0").is_none(), "a name, not a field");
        click(cx, "device-name-0");
        assert!(cx.debug_bounds("device-name-field-0").is_some(), "the name is a field where it stood");
        cx.simulate_input(" Mac");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("device-name-field-0").is_none(), "Escape closes the field");
        assert_eq!(stored(), "Studio", "and keeps the old name");
        click(cx, "device-name-0");
        cx.simulate_input(" Mac");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(), "Studio Mac", "Enter keeps the new name");
        assert!(cx.debug_bounds("device-name-field-0").is_none(), "and closes the field");
        assert_eq!(names(cx)[0], "Studio Mac", "the row reads it");
        click(cx, "device-more-0");
        placed(cx);
        click(cx, "device-rename-0");
        assert!(cx.debug_bounds("device-name-field-0").is_some(), "the menu's Rename makes the same field");
    }

    /// E1 (T3 Code's local environment switch): "This computer" saves `local_runs`. Its switch says so; the row's line
    /// no longer repeats it (people can interpret things).
    #[gpui::test]
    fn this_computers_switch_turns_agents_off_and_on(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-local");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let home: Peers = Arc::new(PeersApp::on(machine(&MemNetwork::new(), "Studio", nova_data::now_ms())));
        assert!(api.live.get().unwrap().peers.set(home).is_ok());
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let on = || nova_data::sequence_core::settings::local_runs(&api.store.lock().unwrap());
        assert!(on(), "on by default");
        let click = |cx: &mut VisualTestContext| {
            let b = cx.debug_bounds("device-local-runs").expect("this computer's switch");
            cx.simulate_click(b.center(), Modifiers::none());
            cx.run_until_parked();
        };
        click(cx);
        assert!(!on(), "off is saved");
        assert!(cx.debug_bounds("device-0").is_some());
        click(cx);
        assert!(on(), "on again");
    }

    /// E2: a linked computer's switch turns it off and on again (the switch says which; not its line).
    #[gpui::test]
    fn a_linked_computers_switch_turns_it_off_and_on(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let off = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.default_global::<DevicesOff>().0.clone());
        assert!(off(cx).is_empty(), "every computer is on");
        assert!(cx.debug_bounds("device-on-0").is_none(), "this computer has its own switch, not this one");
        let click = |cx: &mut VisualTestContext| {
            let b = cx.debug_bounds("device-on-1").expect("the linked computer's switch");
            cx.simulate_click(b.center(), Modifiers::none());
            cx.run_until_parked();
        };
        click(cx);
        assert_eq!(off(cx).len(), 1, "off is kept");
        click(cx);
        assert!(off(cx).is_empty(), "on again");
    }

    /// 617 shows the memory sync with each computer of the circle, live on the sync's events (the page reads the list
    /// again only on `devices://changed`): two in-memory nodes, each with its own store and device sync. A note written
    /// on the laptop reaches this computer and the laptop's row says the memory is in sync; once the laptop is gone,
    /// when it last was.
    #[gpui::test]
    fn the_page_shows_the_memory_sync_with_each_device_live(cx: &mut TestAppContext) {
        use nova_data::sequence_core::memlayers::{Layer, MemOpts, Place as Where, Who};
        use nova_data::sequence_core::Store;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-sync");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live.clone(), home.clone());
        let synced_home = nova_data::seq_shell::peers::sync::spawn(live.store.clone(), live.events.clone(), home.clone()).unwrap();
        let laptop: Peers = Arc::new(PeersApp::on(machine(&net, "Laptop", clock)));
        // The lock type is the one `sync::spawn` takes (seq-shell's store lock).
        let notes = Arc::new(Store::memory_db().unwrap().into());
        let synced_laptop = nova_data::seq_shell::peers::sync::spawn(Arc::clone(&notes), Arc::new(nova_data::seq_shell::NoEvents), laptop.clone()).unwrap();
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        // The laptop on its own clock here, a step past the redeem retry each round (this computer runs on its pump
        // thread); the page until `done`. At most 20 s.
        let laptop_clock = std::cell::Cell::new(clock);
        let step = |what: &str, cx: &mut VisualTestContext, done: &dyn Fn(&mut VisualTestContext) -> bool| {
            for _ in 0..1000 {
                laptop_clock.set(laptop_clock.get() + REDEEM_RETRY_MS);
                let _ = laptop.with(|m| {
                    m.pump(laptop_clock.get())?;
                    yes_to_held(m, laptop_clock.get());
                    m.take_events();
                    Ok(())
                });
                cx.run_until_parked();
                if done(cx) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("never happened: {what}: {:?} {:?} {:?}", rows(cx), synced_home.stats(), synced_laptop.stats());
        };
        add(cx, "add-device");
        let link = cx.update(|_, cx| pairing(cx).code.clone()).unwrap().link;
        let r = laptop.with(|m| m.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        step("the request reaches the page", cx, &|cx| cx.debug_bounds("device-allow-0").is_some());
        allow(cx);
        step("the laptop is listed, online", cx, &|cx| names(cx) == ["Studio", "Laptop"] && rows(cx)[1].online);
        assert_eq!(rows(cx)[0].memory, None, "this computer has no sync line");

        let note = notes
            .lock()
            .unwrap()
            .mem_remember(&Who::Person("me".into()), &Where::default(), Layer::Person, "The spare key is in the shed", &MemOpts::default())
            .unwrap();
        let here = |uid: &str| live.store.lock().unwrap().mem_by_uid(uid).unwrap().is_some();
        step("the note reaches this computer and the row says the memory is in sync", cx, &|cx| {
            here(&note.uid) && rows(cx).get(1).is_some_and(|d| d.memory.as_deref() == Some("synced") && d.synced_at.is_some())
        });
        let row = rows(cx)[1].clone();
        assert_eq!(memory_line(&row, nova_data::now_ms()).as_deref(), Some("memory in sync"));

        // The laptop goes: its row keeps when the memory was last in sync.
        laptop.shutdown();
        step("the row says when the memory last synced", cx, &|cx| rows(cx).get(1).is_some_and(|d| d.memory.is_none() && d.synced_at.is_some()));
        let row = rows(cx)[1].clone();
        let at = row.synced_at.unwrap();
        assert!(at <= nova_data::now_ms() && at >= clock);
        assert_eq!(memory_line(&row, at + 5 * 60_000).as_deref(), Some("memory synced 5m ago"));
        // The other two states read as they are.
        let as_ = |memory: &str| DeviceRow { memory: Some(memory.into()), ..row.clone() };
        assert_eq!(memory_line(&as_("syncing"), at).as_deref(), Some("syncing memory"));
        assert_eq!(memory_line(&as_("stuck"), at).as_deref(), Some("memory sync stuck"));
        assert_eq!(memory_line(&DeviceRow { synced_at: None, ..row }, at), None, "never synced: no line");
        home.shutdown();
    }

    #[gpui::test]
    fn the_page_pairs_lists_and_removes_devices_of_the_circle(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let mut clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let (mut laptop, mut phone) = (machine(&net, "Laptop", clock), machine(&net, "Phone", clock));
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        assert_eq!(names(cx), ["Studio"], "this computer, from seq-shell");
        // Contract change (secondary actions go into a "..." menu): this computer's menu renames it and
        // never removes it.
        click(cx, "device-more-0");
        placed(cx);
        assert!(cx.debug_bounds("device-rename-0").is_some() && cx.debug_bounds("device-remove-0").is_none(), "this computer cannot remove itself");
        cx.update(overlays::close);
        cx.update(|_, cx| overlays::settle(cx));

        // Connect makes a code the laptop redeems; the pairing row carries no QR tile or Phone row (no phone
        // client exists yet).
        assert!(cx.debug_bounds("pairing").is_none());
        add(cx, "add-device");
        assert!(cx.debug_bounds("pairing").is_some(), "the code the other computer types");
        for gone in ["pair-qr", "pair-phone"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone}: no phone client");
        }
        let link = cx.update(|_, cx| pairing(cx).code.clone()).unwrap().link;
        assert!(link.starts_with("sequence://join/"));
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches the page", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        allow(cx);
        spin("the laptop is listed", cx, &home, &mut [&mut laptop], &mut clock, |cx| names(cx) == ["Studio", "Laptop"]);
        assert!(cx.debug_bounds("pairing").is_none(), "a used code is gone");
        for _ in 0..50 {
            if laptop.device_list().devices.len() == 2 {
                break;
            }
            spin("the laptop hears the yes", cx, &home, &mut [&mut laptop], &mut clock, |_| true);
        }

        // The laptop pairs the phone; this page hears it through the circle (devices://changed), never pairing it.
        let code = laptop.device_code(clock).unwrap();
        let r = phone.redeem_blocking(&code.link, true, clock, || laptop.pump(clock).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        for _ in 0..50 {
            if !laptop.device_list().waiting.is_empty() {
                break;
            }
            spin("laptop waits", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
        }
        let request = laptop.device_list().waiting[0].request.clone();
        // The laptop's yes waits for this computer's circle, which comes on its own after the laptop was linked (757).
        let mut yes = laptop.approve_join(&request, true, clock);
        for _ in 0..50 {
            match &yes {
                Ok(()) => break,
                Err(e) => assert!(e.contains("still joining"), "only the wait for the circle holds the yes: {e}"),
            }
            spin("the laptop hears the circle", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
            yes = laptop.approve_join(&request, true, clock);
        }
        yes.unwrap();
        spin("the phone is listed through the circle", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |cx| names(cx) == ["Studio", "Laptop", "Phone"] && cx.debug_bounds("device-more-2").is_some());

        // Remove is in the row's menu (it was a row of buttons under the more button); then the phone is gone
        // here and on the laptop that paired it.
        click(cx, "device-more-2");
        placed(cx);
        assert!(cx.debug_bounds("device-remove-2").is_some(), "the menu offers Remove");
        assert_eq!(names(cx).len(), 3, "nothing removed yet");
        click(cx, "device-remove-2");
        assert_eq!(names(cx), ["Studio", "Laptop"]);
        spin("after removal", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
        let mut on_laptop = vec![];
        for _ in 0..50 {
            on_laptop = laptop.device_list().devices.into_iter().map(|d| d.name).collect::<Vec<_>>();
            if on_laptop.len() == 2 {
                break;
            }
            spin("after removal", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
        }
        assert_eq!(on_laptop, ["Laptop", "Studio"], "removed on every member");
    }

    /// This computer booted on a throwaway store, its node on the in-memory network (the app's pump on it), for the
    /// notices of computers the person's GitHub account links: the app, this computer's node, the network, the clock.
    fn joined_world(cx: &mut TestAppContext, name: &str) -> (Arc<Api>, Peers, MemNetwork, i64) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(name);
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        (api, home, net, clock)
    }

    /// Links each of `others` to this computer through one GitHub account (a fake one, never github.com), round by
    /// round, until every link has settled on both sides (no number left to compare, no yes held) and `done`.
    fn link_by_account(cx: &mut VisualTestContext, home: &Peers, others: &mut [&mut Machine], clock: &mut i64, done: impl Fn(&mut VisualTestContext) -> bool) {
        use nova_data::seq_shell::peers::github_link::{fake::FakeGitHub, fetch, store, Linker};
        let toks: Vec<&'static str> = (0..=others.len()).map(|i| &*Box::leak(format!("tok_{i}").into_boxed_str())).collect();
        let gh = FakeGitHub::new(&toks.iter().map(|t| (*t, "octo")).collect::<Vec<_>>());
        let mut linkers: Vec<Linker> = toks.iter().map(|_| Linker::default()).collect();
        let home_key = home.with(|m| Ok(m.key().to_hex())).unwrap();
        let calm = |l: DeviceList| l.confirm.is_empty() && l.devices.iter().all(|d| d.pair_number.is_none());
        for _ in 0..4000 {
            let settled = home.with(|m| Ok(calm(m.device_list()))).unwrap() && others.iter().all(|o| o.is_linked(&home_key) && calm(o.device_list()));
            if settled && done(cx) {
                return;
            }
            *clock += 500;
            for (i, l) in linkers.iter_mut().enumerate() {
                let mut r = fetch(&gh, toks[i]).unwrap();
                let wrote = match i {
                    0 => home.with(|m| l.step(m, &mut r.board, *clock)).unwrap(),
                    _ => l.step(&mut *others[i - 1], &mut r.board, *clock).unwrap(),
                };
                if wrote {
                    store(&gh, toks[i], &mut r).unwrap();
                }
            }
            for o in others.iter_mut() {
                o.pump(*clock).unwrap();
            }
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
        }
        // Which side hosts each link follows the keys' order: say it, with what each computer still holds.
        let keys: Vec<String> = std::iter::once(home_key.clone()).chain(others.iter().map(|o| o.key().to_hex())).collect();
        let held = |m: &Machine| {
            let l = m.device_list();
            let numbers = l.devices.iter().filter(|d| d.pair_number.is_some()).count();
            format!("{} links, {} asks held, {numbers} numbers", keys.iter().filter(|k| m.is_linked(k)).count(), l.confirm.len())
        };
        let mut each = vec![(home_key.clone(), format!("home: {}", home.with(|m| Ok(held(m))).unwrap()))];
        each.extend(others.iter().enumerate().map(|(i, o)| (o.key().to_hex(), format!("other {}: {}", i + 1, held(o)))));
        each.sort();
        panic!("the account never linked them; lowest key first: {:?}", each.into_iter().map(|(_, s)| s).collect::<Vec<_>>());
    }

    /// How many notices on screen say `said`.
    fn told(cx: &mut VisualTestContext, said: &str) -> usize {
        cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().filter(|t| t.as_ref() == said).count()
    }

    /// The drawn toasts' handles ending in `part` (`-text`, `-action`), oldest first.
    fn toast_handles(cx: &mut VisualTestContext, part: &str) -> Vec<&'static str> {
        (0..64).map(|i| &*Box::leak(format!("toast-{i}{part}").into_boxed_str())).filter(|s| cx.debug_bounds(s).is_some()).collect()
    }

    /// When the person's GitHub account links another computer to this one, this computer says so once, wherever the
    /// app is, in a notice that waits to be read; its Remove unlinks that computer. A later change to the list does not
    /// say it again.
    /// Contract change: showing the notice marked it seen, so a notice the person never read (the app quit, other
    /// toasts pushed it out) was never said again; it now stays pending until it is read.
    #[gpui::test]
    fn a_computer_the_account_links_is_said_once_with_remove(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let said = joined_line("Desk PC", true);
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |cx| told(cx, &said) > 0);
        assert_eq!(told(cx, &said), 1, "the account linked the desk PC: said");
        assert_eq!(api.devices_joined().len(), 1, "shown is not read: it waits for the person");
        home.with(|m| m.pump(nova_data::now_ms())).unwrap();
        cx.update(|_, cx| nova_data::bus(cx).unwrap().update(cx, |_, cx| cx.emit(AppEvent { topic: "devices://changed".into(), payload: json!({}) })));
        cx.run_until_parked();
        assert_eq!(told(cx, &said), 1, "a later change does not say it again");
        let first = toast_handles(cx, "-action")[0];
        click(cx, first);
        let desk_key = desk.key().to_hex();
        assert!(api.devices_list().unwrap().devices.iter().all(|d| d.key != desk_key), "Remove unlinked it");
        assert_eq!(told(cx, &said), 0, "and read the notice");
    }

    /// A notice the person has not read when the app quits is said again at the next launch; once read (a click on
    /// it) it is not, and the computer's Devices row still says the account linked it.
    #[gpui::test]
    fn a_joined_notice_not_read_is_said_again_at_the_next_launch(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-relaunch");
        let mut desk = machine(&net, "Desk PC", clock);
        let said = joined_line("Desk PC", true);
        {
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
            cx.run_until_parked();
            link_by_account(cx, &home, &mut [&mut desk], &mut clock, |cx| told(cx, &said) > 0);
            // The app quits before the person reads it: its toasts go with it.
            cx.update(overlays::reset);
            assert_eq!(told(cx, &said), 0);
        }
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert_eq!(told(cx, &said), 1, "the next launch says it again");
        assert_eq!(api.devices_joined().len(), 1, "still not read");
        let first = toast_handles(cx, "-text")[0];
        click(cx, first);
        assert!(api.devices_joined().is_empty(), "a click on it reads it");
        assert_eq!(told(cx, &said), 0, "and puts it away");
        cx.update(overlays::reset);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert_eq!(told(cx, &said), 0, "a notice read is not said again");
        let word = (0..4).map(|i| &*Box::leak(format!("device-{i}-account").into_boxed_str())).filter(|s| cx.debug_bounds(s).is_some()).count();
        assert_eq!(word, 1, "the desk PC's row still says the account linked it");
    }

    /// The notice for a computer the account linked is never cut, however long its name: its words wrap inside the
    /// toast, which grows to hold them, with Remove after them and never over them.
    #[gpui::test]
    fn the_joined_notice_wraps_a_long_name_and_never_cuts_it(cx: &mut TestAppContext) {
        use nova_kit::overlays::toast::HEIGHT;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        for (name, key) in [("Mac mini", "a1"), ("Rae's Mac mini on the second floor", "b2")] {
            cx.update(|_, cx| say_joined(name, &key.repeat(32), true, |_, _| true, |_, _| {}, cx));
        }
        cx.update(|_, cx| overlays::settle(cx));
        cx.run_until_parked();
        let b = |cx: &mut VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.clone().into_boxed_str())).expect(&s);
        let texts = toast_handles(cx, "-text");
        assert_eq!(texts.len(), 2, "both notices");
        for (i, t) in texts.into_iter().enumerate() {
            let base = t.trim_end_matches("-text").to_string();
            let (row, text, act) = (b(cx, base.clone()), b(cx, t.to_string()), b(cx, format!("{base}-action")));
            assert!(text.top() >= row.top() && text.bottom() <= row.bottom(), "notice {i}: its words fit its height: {text:?} in {row:?}");
            assert!(text.left() >= row.left() && text.right() <= act.left(), "notice {i}: Remove sits after its words: {text:?} {act:?}");
            assert!(act.right() <= row.right(), "notice {i}: Remove inside the toast");
            if i == 1 {
                assert!(f32::from(text.size.height) > 30.0 && f32::from(row.size.height) > HEIGHT, "the long name wraps and the toast grows: {text:?} {row:?}");
            }
        }
    }

    /// The removed row's one line, as drawn (`device-gone-row-{j}-detail`).
    fn gone_said(cx: &mut VisualTestContext) -> Vec<String> {
        super::super::ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        super::super::ui::DRAWN_DETAILS.with(|d| d.borrow().iter().filter(|(sel, _, _)| sel.starts_with("device-gone-row-")).map(|(_, s, _)| s.clone()).collect())
    }

    /// The removed row says one sentence in each state, with its action: removed, "Removed this computer." with Ask to
    /// link again beside Dismiss; once asked, that the ask waits for a yes, with Dismiss only.
    #[gpui::test]
    fn the_removed_row_says_one_sentence_in_each_state_with_its_action(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let states = [("removed", "Removed this computer.", true), ("removed-asked", "Your ask to link again waits for a yes on one of your other computers.", false)];
        for (arg, line, ask) in states {
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage(format!("devices/{arg}").into()), nova_shell::Chrome::Mac));
            cx.run_until_parked();
            assert_eq!(gone_said(cx), [line], "{arg}");
            assert_eq!(cx.debug_bounds("device-gone-ask-0").is_some(), ask, "{arg}: Ask to link again");
            assert!(cx.debug_bounds("device-gone-dismiss-0").is_some(), "{arg}: Dismiss");
        }
        assert_eq!(gone_line(Some(Rejoin::Asking)), "Your ask to link again is on its way to your other computers.");
    }

    /// A computer that removed this one says so on Devices once this one hears it, in one sentence; with no GitHub
    /// sign-in here (paired by a typed code) Dismiss is its only action. A GitHub sign-in here asks to link again, and
    /// Dismiss forgets the row. Control: while the link stands, no such row.
    #[gpui::test]
    fn a_computer_that_removed_this_one_says_the_link_ended_there(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-removed-here");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |_| true);
        assert!(cx.debug_bounds("device-gone-0").is_none(), "control: no ended row while linked");
        let here = home.with(|m| Ok(m.key().to_hex())).unwrap();
        assert!(desk.unlink(&here, clock).unwrap());
        let ended = |api: &Api| api.devices_list().unwrap().ended_there.into_iter().map(|e| e.name).collect::<Vec<_>>();
        // Until the row is on screen: drawn on the `devices://changed` this computer's node sends, never one the test
        // sends.
        for _ in 0..200 {
            if cx.debug_bounds("device-gone-0").is_some() {
                break;
            }
            clock += 500;
            desk.pump(clock).unwrap();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
            // The event crosses from the node's thread: a round is microseconds, so the bound is the rounds' wall time.
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(ended(&api), ["Desk PC"]);
        assert!(cx.debug_bounds("device-gone-0").is_some(), "the desk PC's row says the link ended there");
        assert_eq!(api.devices_rejoin(), Some(Rejoin::Out), "it does not link by the account on its own");
        assert_eq!(gone_said(cx), ["Removed this computer."]);
        assert!(cx.debug_bounds("device-gone-ask-0").is_none(), "no GitHub sign-in here: Dismiss only");
        // Signing in to GitHub again here is the person asking to link again.
        cx.update(|_, cx| super::super::github::app_finish(Ok(()), cx));
        cx.run_until_parked();
        assert_eq!(api.devices_rejoin(), Some(Rejoin::Asking), "the sign-in asks to link again");
        assert!(cx.debug_bounds("device-gone-0").is_some(), "the row stays, saying the ask is on its way");
        assert_eq!(gone_said(cx), ["Your ask to link again is on its way to your other computers."]);
        click(cx, "device-gone-dismiss-0");
        assert!(ended(&api).is_empty(), "Dismiss forgets it");
        assert!(cx.debug_bounds("device-gone-0").is_none(), "and its row leaves");
    }

    /// Signed in to GitHub here, the removed row's Ask to link again makes the ask, and the row then says it is on its
    /// way, with Dismiss only. A new link with the computer that removed this one ends the row.
    #[gpui::test]
    fn ask_to_link_again_makes_the_ask_and_a_new_link_ends_the_row(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-removed-ask");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |_| true);
        let here = home.with(|m| Ok(m.key().to_hex())).unwrap();
        assert!(desk.unlink(&here, clock).unwrap());
        for _ in 0..200 {
            if cx.debug_bounds("device-gone-0").is_some() {
                break;
            }
            clock += 500;
            desk.pump(clock).unwrap();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
            // The event crosses from the node's thread: a round is microseconds, so the bound is the rounds' wall time.
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(api.devices_rejoin(), Some(Rejoin::Out));
        // Signed in to GitHub here: the sample's sign-in, so no GitHub is reached.
        cx.update(|_, cx| {
            super::super::github::sample_flow(true, cx);
            super::super::github::set_sample_signed_in(true, cx);
        });
        cx.run_until_parked();
        assert_eq!(gone_said(cx), ["Removed this computer."]);
        click(cx, "device-gone-ask-0");
        assert_eq!(api.devices_rejoin(), Some(Rejoin::Asking), "Ask to link again made the ask");
        assert_eq!(gone_said(cx), ["Your ask to link again is on its way to your other computers."]);
        assert!(cx.debug_bounds("device-gone-ask-0").is_none(), "once asked, Dismiss only");
        // The desk PC links this computer again by a typed code: the new link ends the row.
        let link = home.with(|m| m.device_code(nova_data::now_ms())).unwrap().link;
        let r = desk.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let asks = |home: &Peers| home.with(|m| Ok(m.device_list().waiting.first().map(|w| w.request.clone()))).unwrap();
        spin("the desk PC asks", cx, &home, &mut [&mut desk], &mut clock, |_| asks(&home).is_some());
        let request = asks(&home).unwrap();
        home.with(|m| m.approve_join(&request, true, nova_data::now_ms())).unwrap();
        spin("the new link ends the row", cx, &home, &mut [&mut desk], &mut clock, |cx| cx.debug_bounds("device-gone-0").is_none());
        assert!(api.devices_list().unwrap().ended_there.is_empty(), "the new link ended the row");
        assert_eq!(api.devices_rejoin(), None);
    }

    /// Up to `n` rounds on the person's GitHub account (a fake one, never github.com) for this computer (`tok_0`) and
    /// the desk PC (`tok_1`), until `done`; whether it came.
    #[allow(clippy::too_many_arguments)]
    fn account_rounds(n: usize, cx: &mut VisualTestContext, gh: &nova_data::seq_shell::peers::github_link::fake::FakeGitHub, linkers: &mut [nova_data::seq_shell::peers::github_link::Linker; 2], home: &Peers, desk: &mut Machine, clock: &mut i64, done: impl Fn(&mut VisualTestContext, &Machine) -> bool) -> bool {
        use nova_data::seq_shell::peers::github_link::{fetch, store};
        for _ in 0..n {
            if done(cx, desk) {
                return true;
            }
            *clock += 500;
            let [l0, l1] = linkers;
            let mut r = fetch(gh, "tok_0").unwrap();
            if home.with(|m| l0.step(m, &mut r.board, *clock)).unwrap() {
                store(gh, "tok_0", &mut r).unwrap();
            }
            let mut r = fetch(gh, "tok_1").unwrap();
            if l1.step(desk, &mut r.board, *clock).unwrap() {
                store(gh, "tok_1", &mut r).unwrap();
            }
            desk.pump(*clock).unwrap();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
        }
        done(cx, desk)
    }

    /// An ask to link again the desk PC's person said no to is offered again on the removed row: Ask to link again, and
    /// the ask made there reaches the desk PC, whose person's yes links this computer and ends the row. Control: while
    /// the ask is held there, the row says it waits, with Dismiss only. Before, the row said the ask waited for good.
    #[gpui::test]
    fn an_ask_to_link_again_the_other_computer_refused_is_offered_again_on_the_row(cx: &mut TestAppContext) {
        ended_ask_is_offered_again(cx, true);
    }

    /// [`an_ask_to_link_again_the_other_computer_refused_is_offered_again_on_the_row`] when a device code's life passed
    /// with no answer. The ask made again waits for the desk PC's person; the test stops there: it steps this computer
    /// on its own clock, now ten minutes ahead, and pumps it on the real one, so a yes held here would be past its life.
    #[gpui::test]
    fn an_ask_to_link_again_whose_code_ran_out_is_offered_again_on_the_row(cx: &mut TestAppContext) {
        ended_ask_is_offered_again(cx, false);
    }

    fn ended_ask_is_offered_again(cx: &mut TestAppContext, refused: bool) {
        use nova_data::seq_shell::peers::github_link::{fake::FakeGitHub, Linker};
        let (api, home, net, mut clock) = joined_world(cx, &format!("settings-devices-removed-ask-ended-{refused}"));
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let gh = FakeGitHub::new(&[("tok_0", "octo"), ("tok_1", "octo")]);
        let mut linkers = [Linker::default(), Linker::default()];
        let here = home.with(|m| Ok(m.key().to_hex())).unwrap();
        let there = desk.key().to_hex();
        let calm = |l: DeviceList| l.confirm.is_empty() && l.devices.iter().all(|d| d.pair_number.is_none());
        let linked = |d: &Machine| d.is_linked(&here) && calm(d.device_list()) && home.with(|m| Ok(m.is_linked(&there) && calm(m.device_list()))).unwrap();
        assert!(account_rounds(4000, cx, &gh, &mut linkers, &home, &mut desk, &mut clock, |_, d| linked(d)), "linked by the account");
        assert!(desk.unlink(&here, clock).unwrap());
        let out = |cx: &mut VisualTestContext| cx.debug_bounds("device-gone-0").is_some() && api.devices_rejoin() == Some(Rejoin::Out);
        assert!(account_rounds(200, cx, &gh, &mut linkers, &home, &mut desk, &mut clock, |cx, _| out(cx)), "removed");
        // Signed in to GitHub here: the sample's sign-in, so no GitHub is reached.
        cx.update(|_, cx| {
            super::super::github::sample_flow(true, cx);
            super::super::github::set_sample_signed_in(true, cx);
        });
        cx.run_until_parked();
        let waiting = |d: &Machine| d.device_list().waiting.into_iter().map(|w| w.request).collect::<Vec<_>>();
        // The ask made on the row: a new one waits at the desk PC, and this computer says it is asked.
        let ask = |cx: &mut VisualTestContext, linkers: &mut [Linker; 2], desk: &mut Machine, clock: &mut i64| {
            assert_eq!(gone_said(cx), ["Removed this computer."], "refused: {refused}");
            let before = waiting(desk);
            click(cx, "device-gone-ask-0");
            let asked = |d: &Machine| api.devices_rejoin() == Some(Rejoin::Asked) && waiting(d).iter().any(|r| !before.contains(r));
            assert!(account_rounds(400, cx, &gh, linkers, &home, desk, clock, |_, d| asked(d)), "refused: {refused}: the ask reaches the desk PC");
            let new = waiting(desk).into_iter().find(|r| !before.contains(r));
            new.unwrap_or_default()
        };
        let request = ask(cx, &mut linkers, &mut desk, &mut clock);
        let left = account_rounds(20, cx, &gh, &mut linkers, &home, &mut desk, &mut clock, |_, _| api.devices_rejoin() != Some(Rejoin::Asked));
        assert!(!left, "control: held");
        assert_eq!(gone_said(cx), ["Your ask to link again waits for a yes on one of your other computers."], "control: held");
        assert!(cx.debug_bounds("device-gone-ask-0").is_none(), "control: held, Dismiss only");
        match refused {
            true => desk.approve_join_by_person(&request, false, None, clock).unwrap(),
            // A device code's life.
            false => clock += 10 * 60_000,
        }
        let offered = |cx: &mut VisualTestContext| out(cx) && cx.debug_bounds("device-gone-ask-0").is_some();
        assert!(account_rounds(100, cx, &gh, &mut linkers, &home, &mut desk, &mut clock, |cx, _| offered(cx)), "refused: {refused}: the row still says the ask waits");
        let request = ask(cx, &mut linkers, &mut desk, &mut clock);
        if refused {
            desk.approve_join_by_person(&request, true, None, clock).unwrap();
            let ended = |cx: &mut VisualTestContext| cx.debug_bounds("device-gone-0").is_none() && api.devices_rejoin().is_none();
            assert!(account_rounds(400, cx, &gh, &mut linkers, &home, &mut desk, &mut clock, |cx, _| ended(cx)), "the desk PC's yes links it and ends the row");
        }
    }

    /// A computer another one added is said once here, where it was heard of in the circle: it joined the person's
    /// devices, with the start of its key and Remove, never "through your GitHub account" (a code typed on the other
    /// computer may have added it). The computer this one linked by a typed code is not said.
    #[gpui::test]
    fn a_computer_added_on_another_is_said_to_have_joined(cx: &mut TestAppContext) {
        let (_api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-circle");
        let (mut laptop, mut phone) = (machine(&net, "Laptop", clock), machine(&net, "Phone", clock));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        // This computer shows a code, the laptop types it, and both people say yes.
        let link = home.with(|m| m.device_code(nova_data::now_ms())).unwrap().link;
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let asks = |home: &Peers| home.with(|m| Ok(m.device_list().waiting.first().map(|w| w.request.clone()))).unwrap();
        spin("the laptop asks", cx, &home, &mut [&mut laptop], &mut clock, |_| asks(&home).is_some());
        let request = asks(&home).unwrap();
        home.with(|m| m.approve_join(&request, true, nova_data::now_ms())).unwrap();
        let here = home.with(|m| Ok(m.key().to_hex())).unwrap();
        for _ in 0..50 {
            if laptop.is_linked(&here) {
                break;
            }
            spin("the laptop hears the yes", cx, &home, &mut [&mut laptop], &mut clock, |_| true);
        }
        assert!(laptop.is_linked(&here));
        // The laptop adds the phone by a code typed there.
        let code = laptop.device_code(clock).unwrap();
        let r = phone.redeem_blocking(&code.link, true, clock, || laptop.pump(clock).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        for _ in 0..50 {
            if !laptop.device_list().waiting.is_empty() {
                break;
            }
            spin("laptop waits", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
        }
        let request = laptop.device_list().waiting[0].request.clone();
        let mut yes = laptop.approve_join(&request, true, clock);
        for _ in 0..50 {
            if yes.is_ok() {
                break;
            }
            spin("the laptop hears the circle", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |_| true);
            yes = laptop.approve_join(&request, true, clock);
        }
        yes.unwrap();
        let said = joined_line("Phone", false);
        spin("the phone is said", cx, &home, &mut [&mut laptop, &mut phone], &mut clock, |cx| told(cx, &said) > 0);
        assert_eq!(told(cx, &said), 1, "the phone joined: said once");
        assert_eq!(told(cx, &joined_line("Phone", true)), 0, "never through the account");
        let laptop_said = told(cx, &joined_line("Laptop", false)) + told(cx, &joined_line("Laptop", true));
        assert_eq!(laptop_said, 0, "the laptop this computer linked by a code: nothing");
        let remove = toast_handles(cx, "-action");
        assert_eq!(remove.len(), 1, "the notice carries Remove");
    }

    /// Other toasts, however many, and a route change's clearing never push a notice of a computer the account linked
    /// out before the person reads it.
    #[gpui::test]
    fn a_joined_notice_is_never_pushed_out_by_other_toasts(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-kept");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let said = joined_line("Desk PC", true);
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |cx| told(cx, &said) > 0);
        for i in 0..5 {
            cx.update(|_, cx| overlays::toast(Toast::done(format!("Saved {i}")), cx));
        }
        cx.update(|_, cx| overlays::clear_toasts(&[overlays::ToastKind::Error, overlays::ToastKind::Warn, overlays::ToastKind::Info], cx));
        cx.run_until_parked();
        assert_eq!(told(cx, &said), 1, "five other toasts and a clearing leave it");
        assert_eq!(api.devices_joined().len(), 1, "still waiting to be read");
    }

    /// Two computers the account links under one name are two notices, each with its key's start to tell them apart,
    /// and each one's Remove unlinks its own computer.
    #[gpui::test]
    fn two_computers_of_one_name_are_two_notices_each_removing_its_own(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-twins");
        let (mut one, mut two) = (machine(&net, "Desk PC", clock), machine(&net, "Desk PC", clock));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let said = joined_line("Desk PC", true);
        let raised = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_raised(&said));
        link_by_account(cx, &home, &mut [&mut one, &mut two], &mut clock, |cx| raised(cx) >= 2);
        assert_eq!(told(cx, &said), 2, "two computers are two notices, never one folded");
        let tail = |m: &Machine| super::super::people::short_key(&nova_data::peers::fingerprint(&m.key().to_hex()));
        let shown: Vec<String> = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts_with_details()).iter().filter(|t| t.starts_with(&said)).map(|t| t.to_string()).collect();
        let mut want = vec![format!("{said}\n{}", tail(&one)), format!("{said}\n{}", tail(&two))];
        let mut got = shown.clone();
        want.sort();
        got.sort();
        assert_eq!(got, want, "each says the start of its computer's key");
        // The newest is in front, the older tucked behind it with its top showing.
        let key_of = |t: &str| if t.ends_with(&tail(&one)) { one.key().to_hex() } else { two.key().to_hex() };
        let (older, newer) = (key_of(&shown[0]), key_of(&shown[1]));
        let front = toast_handles(cx, "-action")[1];
        click(cx, front);
        let linked = |api: &Api, key: &str| api.devices_list().unwrap().devices.iter().any(|d| d.key == key);
        assert!(!linked(&api, &newer), "the front notice's Remove unlinked its own computer");
        assert!(linked(&api, &older), "and left the other");
        assert_eq!(told(cx, &said), 1, "whose notice stays");
        cx.update(|_, cx| overlays::settle(cx));
        cx.run_until_parked();
        let next = toast_handles(cx, "-action")[0];
        click(cx, next);
        assert!(!linked(&api, &older), "the one that came forward removes its own");
        assert_eq!(told(cx, &said), 0);
    }

    /// A Remove that fails (the circle is full, so the removal cannot go in) says why and leaves the notice up and
    /// unread, with the computer still linked: the person has not dealt with it yet.
    #[gpui::test]
    fn a_remove_that_fails_leaves_the_notice_up_and_unread(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-remove-fails");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let said = joined_line("Desk PC", true);
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |cx| told(cx, &said) > 0);
        let desk_key = desk.key().to_hex();
        let full = home
            .with(|m| {
                for i in 0..512 {
                    if m.removal_needs_restart(&desk_key) {
                        break;
                    }
                    m.sync_bind(&format!("h{i}"));
                }
                Ok(m.removal_needs_restart(&desk_key))
            })
            .unwrap();
        assert!(full, "control: the circle cannot take a removal now");
        let remove = toast_handles(cx, "-action")[0];
        click(cx, remove);
        assert!(api.devices_list().unwrap().devices.iter().any(|d| d.key == desk_key), "still linked");
        assert!(told(cx, "This computer could not be removed from your devices. It is still linked.") == 1, "the failure is said");
        assert_eq!(told(cx, &said), 1, "the notice stays up");
        assert_eq!(api.devices_joined().len(), 1, "and unread");
    }

    /// A computer renamed while its notice shows is the same computer: a later change to the list says nothing new.
    #[gpui::test]
    fn a_computer_renamed_while_its_notice_shows_is_not_said_twice(cx: &mut TestAppContext) {
        let (api, home, net, mut clock) = joined_world(cx, "settings-devices-joined-renamed");
        let mut desk = machine(&net, "Desk PC", clock);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let said = joined_line("Desk PC", true);
        link_by_account(cx, &home, &mut [&mut desk], &mut clock, |cx| told(cx, &said) > 0);
        desk.set_device_name("Desk Mac");
        let renamed = |api: &Api| api.devices_joined().first().is_some_and(|j| j.name == "Desk Mac");
        for _ in 0..200 {
            if renamed(&api) {
                break;
            }
            clock += 500;
            desk.pump(clock).unwrap();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
        }
        assert!(renamed(&api), "control: this computer has the new name");
        cx.update(|_, cx| nova_data::bus(cx).unwrap().update(cx, |_, cx| cx.emit(AppEvent { topic: "devices://changed".into(), payload: json!({}) })));
        cx.run_until_parked();
        let notices = toast_handles(cx, "-action").len();
        assert_eq!(notices, 1, "one notice for the one computer: {:?}", cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()));
    }

    /// A computer signed in to GitHub on an older build, whose launch starts it linking by the account, says so in a
    /// notice that waits to be read, though the launch said it before there was a window to hear it. Other toasts and a
    /// clearing leave it; not read when the app quits, the next window says it again; once read, never again.
    /// Contract change: the notice came from the event alone, so a window that was not there yet never said it, and it
    /// was a plain toast newer ones pushed out; it is now kept until it is read.
    #[gpui::test]
    fn an_older_sign_in_that_starts_linking_at_launch_says_so_until_read(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let peers = nova_data::testing::mem_peers(&MemNetwork::new(), Arc::new(MemVault::default()), Arc::default());
        let booted = nova_data::testing::boot_temp_with("settings-devices-account-start", peers);
        let api = booted.api.clone();
        let woke = nova_data::testing::wake_if_github(&booted, || true);
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        assert!(woke.join().unwrap(), "the launch started the node");
        // The launch said it with no window there to hear it.
        cx.run_until_parked();
        let home = || crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac);
        let (_nova, vcx) = cx.add_window_view(|_, _| home());
        vcx.run_until_parked();
        assert_eq!(told(vcx, ACCOUNT_START), 1, "the window says it");
        for i in 0..5 {
            vcx.update(|_, cx| overlays::toast(Toast::done(format!("Saved {i}")), cx));
        }
        vcx.update(|_, cx| overlays::clear_toasts(&[overlays::ToastKind::Error, overlays::ToastKind::Warn, overlays::ToastKind::Info], cx));
        vcx.run_until_parked();
        assert_eq!(told(vcx, ACCOUNT_START), 1, "five other toasts and a clearing leave it");
        // The app quits before the person reads it.
        vcx.update(overlays::reset);
        let (_nova, vcx) = cx.add_window_view(|_, _| home());
        vcx.run_until_parked();
        assert_eq!(told(vcx, ACCOUNT_START), 1, "not read: the next window says it again");
        let notice = toast_handles(vcx, "-text")[0];
        click(vcx, notice);
        assert_eq!(told(vcx, ACCOUNT_START), 0, "a click on it reads it");
        vcx.update(overlays::reset);
        let (_nova, vcx) = cx.add_window_view(|_, _| home());
        vcx.run_until_parked();
        assert_eq!(told(vcx, ACCOUNT_START), 0, "read: never again");
        api.live.get().unwrap().peers.get().unwrap().shutdown();
    }

    /// `m` pumped on its own thread (the async preview and join wait on it) until stopped; the machine comes back.
    fn pumping(mut m: Machine) -> (Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<Machine>) {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        let h = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let _ = m.pump(nova_data::now_ms());
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            m
        });
        (stop, h)
    }

    fn back(p: (Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<Machine>)) -> Machine {
        p.0.store(true, Ordering::Relaxed);
        let mut m = p.1.join().expect("the pump thread");
        m.pump(nova_data::now_ms()).unwrap();
        m
    }

    /// Open the Add sheet, type `code`, click its Connect and draw until `done`. At most 10 s.
    /// Contract change (617 Add sheet): the code is typed in the sheet's Link a computer, not a card under the list.
    fn connect_with(cx: &mut VisualTestContext, code: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        cx.update(|_, cx| overlays::settle(cx));
        if !cx.update(|_, cx| overlays::is_open(where_add::SHEET, cx)) {
            click(cx, ADD);
            placed(cx);
        }
        cx.update(|_, cx| pairing(cx).field.clone().expect("the code field").update(cx, |f, cx| f.set_text(code.to_string(), cx)));
        click(cx, "pair-code-connect");
        connect_until(cx, done);
    }

    /// 805: this computer joins another's devices from Settings > Devices. Connect on the other computer's code shows
    /// its preview with the pairing number in the kit's confirm sheet, and nothing reaches that computer before the
    /// sheet's yes; after it the page keeps that computer's name and the number its waiting row shows, so the two are
    /// compared before that computer's yes. A friend code is refused here in one line pointing to People. Once that
    /// computer says yes, nothing links here until this person's Link and the confirm sheet's yes after comparing all
    /// six groups (840).
    #[gpui::test]
    fn a_device_code_is_previewed_with_the_number_both_computers_show(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-join");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let mut laptop = machine(&net, "Laptop", clock);
        let code = laptop.device_code(clock).unwrap().code;
        let friend = laptop.create_invite("friend", None, false, None, clock).unwrap()["code"].as_str().unwrap().to_string();
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let open = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::is_open("devices-preview", cx));

        let pump = pumping(laptop);
        let refused = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == nova_data::peers::NOT_A_DEVICE_CODE);
        connect_with(cx, &friend, refused);
        assert!(!open(cx), "a friend code opens no preview here");
        connect_with(cx, &code, open);
        let laptop = back(pump);
        assert!(laptop.device_list().waiting.is_empty() && laptop.pending_joins().is_empty(), "nothing reaches the laptop before the yes");

        let pump = pumping(laptop);
        click(cx, "devices-preview-ok");
        connect_until(cx, |cx| cx.update(|_, cx| pairing(cx).joining.is_some()));
        let laptop = back(pump);
        let (name, number, _) = cx.update(|_, cx| pairing(cx).joining.clone()).unwrap();
        assert_eq!(name, "Laptop");
        assert_eq!(laptop.device_list().waiting[0].pair_number, number, "both computers show one number");
        assert!(cx.debug_bounds("device-joining").is_some(), "the number stays on this computer while the yes waits");

        let lk = laptop.key().to_hex();
        let mut laptop = laptop;
        let request = laptop.device_list().waiting[0].request.clone();
        laptop.approve_join(&request, true, clock).unwrap();
        let pump = pumping(laptop);
        let linked = |home: &Peers| home.with(|m| Ok(m.is_linked(&lk))).unwrap();
        // This computer's retry, 30 s on.
        connect_until(cx, |cx| {
            home.with(|m| m.pump(nova_data::now_ms() + REDEEM_RETRY_MS)).unwrap();
            cx.debug_bounds("device-link-0").is_some()
        });
        assert!(!linked(&home), "nothing links on that computer's yes alone");
        assert!(cx.debug_bounds("device-joining").is_none(), "the yes replaced the waiting row");
        // Rewrite of 840/967 (not allow, link, then allow on all six groups): the
        // row's Link is the one yes; the six groups are on the row itself.
        click(cx, "device-link-0");
        assert!(!cx.update(|_, cx| overlays::is_open("devices-confirm", cx)), "no second sheet");
        connect_until(cx, |_| linked(&home));
        assert!(cx.debug_bounds("device-link-0").is_none(), "the row is gone once linked");
        let laptop = back(pump);
        assert!(laptop.is_linked(&home.with(|m| Ok(m.key().to_hex())).unwrap()));
    }

    /// Rewrite of 967 (not allow, link, then allow on all six groups): a waiting
    /// row's one Link lets the computer in at once, with no sheet of six groups first.
    #[gpui::test]
    fn link_on_a_waiting_row_lets_the_computer_in_at_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-allow-sheet");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let mut clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let mut laptop = machine(&net, "Laptop", clock);
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        add(cx, "add-device");
        let link = cx.update(|_, cx| pairing(cx).code.clone()).unwrap().link;
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches the page", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        let waiting = |home: &Peers| home.with(|m| Ok(m.device_list().waiting)).unwrap();
        let open = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::is_open("devices-confirm", cx));
        let errors = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        let asked = waiting(&home);
        assert_eq!(asked.len(), 1, "one computer waits");
        let number = asked[0].pair_number.clone();
        assert_eq!(number.split(' ').filter(|g| g.len() == 4).count(), 6, "the fixture's pairing number has six groups: {number}");

        let row: &'static str = Box::leak(format!("device-wait-0:{}", super::super::people::short(&number)).into_boxed_str());
        assert!(cx.debug_bounds(row).is_some(), "the row's line is the number's first two groups");
        assert_eq!(names(cx), ["Studio"], "nothing is let in before Link");

        click(cx, "device-allow-0");
        assert!(!open(cx), "no second sheet");
        assert!(waiting(&home).is_empty(), "Link answered the request");
        spin("the laptop is listed", cx, &home, &mut [&mut laptop], &mut clock, |cx| names(cx) == ["Studio", "Laptop"]);
        // Once: a second answer to a request that is gone is refused, and a refusal is a toast.
        assert!(cx.debug_bounds("device-allow-0").is_none() && errors(cx).is_empty(), "answered once: {:?}", errors(cx));
        home.shutdown();
    }

    /// Add before the peer-chats notice is accepted: the sheet offers its two ways at once with the notice one line
    /// in it, and nothing starts until a press that links. That press (Show my code here) is the yes: linking starts,
    /// a code shows, and no error is said on the way. Contract change: the sheet asked for an Accept of its own first.
    #[gpui::test]
    fn add_before_the_notice_offers_its_ways_and_the_first_press_accepts(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-add-notice", nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let toasts = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        click(cx, ADD);
        placed(cx);
        assert!(cx.debug_bounds("devices-add-notice").is_some(), "the sheet says the notice");
        assert!(cx.debug_bounds("pair-code-field").is_some() && cx.debug_bounds("add-device").is_some(), "beside its two ways");
        assert!(cx.debug_bounds("devices-add-accept").is_none(), "with no Accept of its own");
        assert_eq!(starts.load(Ordering::SeqCst), 0, "nothing starts on opening it");
        click(cx, "add-device");
        cx.update(|_, cx| overlays::settle(cx));
        placed(cx);
        assert_eq!(starts.load(Ordering::SeqCst), 1, "the first press starts linking");
        assert!(cx.update(|_, cx| pairing(cx).code.is_some()), "and shows this computer's code");
        assert!(toasts(cx).is_empty(), "no error on the way: {:?}", toasts(cx));
    }

    /// Connect and Link a server before the notice: each first press accepts it and goes on, never "accept first".
    #[gpui::test]
    fn connect_before_the_notice_accepts_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-connect-notice", nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let toasts = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        click(cx, ADD);
        placed(cx);
        // A well-formed invitation code nobody made: only its preview, which needs the node, can tell it is not real.
        cx.update(|_, cx| pairing(cx).field.clone().expect("the code field").update(cx, |f, cx| f.set_text("8000-EJRE-TAB5-M708".to_string(), cx)));
        click(cx, "pair-code-connect");
        assert_eq!(starts.load(Ordering::SeqCst), 1, "Connect's press starts peer chats");
        assert!(toasts(cx).iter().all(|t| !t.contains("notice")), "{:?}", toasts(cx));
    }

    /// Types `code` in the Add sheet before the notice and sends it with Connect, or with the field's Enter: what
    /// started (the node's starts), whether the notice's yes was recorded, and the toasts.
    fn connect_before_the_notice(cx: &mut TestAppContext, tag: &str, code: &str, enter: bool) -> (usize, bool, Vec<String>) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with(tag, nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        click(cx, ADD);
        placed(cx);
        if enter {
            cx.simulate_input(code);
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
        } else {
            cx.update(|_, cx| pairing(cx).field.clone().expect("the code field").update(cx, |f, cx| f.set_text(code.to_string(), cx)));
            click(cx, "pair-code-connect");
        }
        assert!(cx.debug_bounds("pair-code-field").is_some(), "the sheet stays open to fix the code");
        let toasts = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().map(|t| t.to_string()).collect();
        (starts.load(Ordering::SeqCst), cx.update(|_, cx| pairing(cx).consent), toasts)
    }

    /// A typo at Connect is refused in a plain sentence before anything is accepted: the notice stays unanswered and
    /// peer chats do not start.
    #[gpui::test]
    fn connect_with_a_malformed_code_accepts_nothing(cx: &mut TestAppContext) {
        let got = connect_before_the_notice(cx, "settings-devices-connect-typo", "not-a-code", false);
        assert_eq!(got, (0, false, vec!["A code has 16 characters.".to_string()]), "(starts, consent, toasts)");
    }

    /// One wrong character in a real code (8000-EJRE-TAB5-M708), sent with the field's Enter: the checksum refuses it
    /// before anything is accepted.
    #[gpui::test]
    fn enter_with_a_checksum_typo_accepts_nothing(cx: &mut TestAppContext) {
        let got = connect_before_the_notice(cx, "settings-devices-enter-typo", "8000-EJRE-TAB5-M709", true);
        assert_eq!(got, (0, false, vec!["This code has a typo. Check it with the person who sent it.".to_string()]), "(starts, consent, toasts)");
    }

    /// A People friend code can never link a computer (a device code is always an invitation), so it is refused
    /// offline with People's pointer, before the notice's yes.
    #[gpui::test]
    fn connect_with_a_friend_code_accepts_nothing(cx: &mut TestAppContext) {
        let got = connect_before_the_notice(cx, "settings-devices-connect-friend", "0000-EJRE-TAB5-M7FN", false);
        assert_eq!(got, (0, false, vec![nova_data::peers::NOT_A_DEVICE_CODE.to_string()]), "(starts, consent, toasts)");
    }

    /// Link a server before the notice: the tile only shows the server pane and starts nothing; its Copy line is the
    /// yes, makes the server's code and copies its line.
    #[gpui::test]
    fn link_a_server_before_the_notice_waits_for_copy_line_to_accept_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-server-notice", nova_data::testing::mem_peers(&net, Arc::default(), starts.clone()));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let toasts = |cx: &mut VisualTestContext| cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        click(cx, ADD);
        placed(cx);
        click(cx, "add-server");
        assert!(cx.debug_bounds("devices-ssh-host-field").is_some(), "the tile shows the server pane");
        assert_eq!(starts.load(Ordering::SeqCst), 0, "and starts nothing: it is not a press that links");
        assert!(cx.update(|_, cx| pairing(cx).code.is_none()), "no code yet");
        click(cx, "devices-add-copy");
        assert_eq!(starts.load(Ordering::SeqCst), 1, "Copy line's press starts peer chats");
        let code = cx.update(|_, cx| pairing(cx).code.clone().filter(|_| pairing(cx).server)).expect("the server's code").code;
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).unwrap_or_default();
        assert_eq!(copied, server_line(&node_base(), &code), "and copies its line");
        assert!(toasts(cx).iter().all(|t| !t.contains("notice")), "{:?}", toasts(cx));
    }

    /// A code typed in Add is previewed over the page it was typed on: the sheet under the preview (Settings, in the
    /// app) stays open, so this person's yes lands back on Devices, where the wait is shown. The preview's title stays
    /// clear of the close button however long the other computer's name is.
    #[gpui::test]
    fn a_code_is_previewed_over_the_open_sheet_and_its_title_clears_the_close(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-preview-over");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let mut laptop = machine(&net, "Ana's MacBook Air in the studio", clock);
        let code = laptop.device_code(clock).unwrap().code;
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        // The sheet the page lives in, as Settings is in the app, and Add over it.
        cx.update(|w, cx| overlays::open(overlays::Overlay::sheet("under", 40., 640., |_, _| div().h(px(420.)).into_any_element()), w, cx));
        cx.update(|w, cx| where_add::open(false, w, cx));
        placed(cx);
        let pump = pumping(laptop);
        connect_with(cx, &code, |cx| cx.update(|_, cx| overlays::is_open("devices-preview", cx)));
        let _laptop = back(pump);
        assert!(cx.update(|_, cx| overlays::is_open("under", cx)), "the sheet under the preview stays open");
        placed(cx);
        let (title, close) = (cx.debug_bounds("devices-preview-title").expect("the title"), cx.debug_bounds("devices-preview-close").expect("the x"));
        assert!(title.right() <= close.left(), "the title clears the x: {title:?} {close:?}");
        home.shutdown();
    }

    /// A computer's ask to link waits in the sidebar's inbox as a computer, in both directions, and is answered there:
    /// the one that typed this computer's code ("wants to link"), and the one that said yes to this computer's ask and
    /// now waits for this person's yes ("is ready to link"). Neither reads as a friend request. Two nodes on the
    /// in-memory network; the answers go through the inbox's own function.
    #[gpui::test]
    fn a_computers_ask_waits_in_the_inbox_and_is_answered_there(cx: &mut TestAppContext) {
        use super::super::people;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-inbox");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let mut clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let inbox = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                people::publish_requests(cx);
                cx.try_global::<nova_shell::sidebar::Requests>().map(|r| r.0.iter().map(|r| (r.id.to_string(), r.text.to_string())).collect::<Vec<_>>()).unwrap_or_default()
            })
        };
        let answer = |cx: &mut VisualTestContext, id: &str| cx.update(|w, cx| people::answer_request(id, true, w, cx));

        // A laptop types this computer's code: its ask waits in the inbox, as a computer.
        let mut laptop = machine(&net, "Laptop", clock);
        add(cx, "add-device");
        let link = cx.update(|_, cx| pairing(cx).code.clone()).unwrap().link;
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches this computer", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        let asks = inbox(cx);
        assert_eq!(asks.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["Laptop wants to link to this computer"], "one ask, a computer's");
        answer(cx, &asks[0].0);
        assert!(home.with(|m| Ok(m.device_list().waiting)).unwrap().is_empty(), "the inbox's yes answered it");
        spin("the laptop is listed", cx, &home, &mut [&mut laptop], &mut clock, |cx| names(cx) == ["Studio", "Laptop"]);
        assert!(inbox(cx).is_empty(), "answered: nothing waits");

        // This computer types a desktop's code and the desktop says yes: that yes waits in the inbox for this one's.
        let mut desk = machine(&net, "Desk", clock);
        let code = desk.device_code(clock).unwrap().code;
        let pump = pumping(desk);
        connect_with(cx, &code, |cx| cx.update(|_, cx| overlays::is_open("devices-preview", cx)));
        click(cx, "devices-preview-ok");
        connect_until(cx, |cx| cx.update(|_, cx| pairing(cx).joining.is_some()));
        let mut desk = back(pump);
        let request = desk.device_list().waiting[0].request.clone();
        desk.approve_join(&request, true, clock).unwrap();
        let dk = desk.key().to_hex();
        let pump = pumping(desk);
        connect_until(cx, |cx| {
            home.with(|m| m.pump(nova_data::now_ms() + REDEEM_RETRY_MS)).unwrap();
            cx.debug_bounds("device-link-0").is_some()
        });
        let asks = inbox(cx);
        assert_eq!(asks.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["Desk is ready to link to this computer"], "the desktop's yes waits here");
        assert!(!home.with(|m| Ok(m.is_linked(&dk))).unwrap_or(false), "nothing links before this person's yes");
        answer(cx, &asks[0].0);
        connect_until(cx, |cx| names(cx).contains(&"Desk".to_string()) && cx.debug_bounds("device-link-0").is_none());
        let desk = back(pump);
        assert!(desk.is_linked(&home.with(|m| Ok(m.key().to_hex())).unwrap()), "linked on both computers");
        assert!(inbox(cx).is_empty(), "answered: nothing waits");
        home.shutdown();
    }

    /// The page with the overlay layer and, beside them, the pairing number in the sheet line's type (the kit's sheet
    /// has no handle on its line, so its width is read from this twin).
    struct Twin;

    impl Render for Twin {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let twin = sel("sheet-number-twin".into(), label(SAMPLE_NUMBER, Role::SECONDARY, cx.theme().text2)).absolute();
            div().size_full().relative().child(devices("wait", window, cx)).child(twin).child(overlays::layer(cx))
        }
    }

    /// 967: the sheet shows the whole number in every window, 720 to 1440 wide, at Medium and Large text. The sheet is
    /// centred and its yes ends at its inner right edge, so its inner box is read from that button: the box is inside
    /// the window and the six groups (one unwrapped label, never cut by the kit) fit in it.
    #[gpui::test]
    fn the_sheets_number_is_whole_at_every_window_width(cx: &mut TestAppContext) {
        use nova_kit::typeface::TextSize;
        cx.update(nova_kit::theme::init);
        let (_view, cx) = cx.add_window_view(|_, _| Twin);
        for text in [TextSize::Default, TextSize::Large] {
            cx.update(|_, cx| nova_kit::theme::set_text_size(text, cx));
            for k in 0..=18 {
                let w = nova_kit::units::WINDOW_MIN_W + 40. * k as f32;
                cx.simulate_resize(gpui::size(px(w), px(1800.)));
                cx.update(|w, cx| {
                    overlays::reset(w, cx);
                    sample_confirm(w, cx);
                    w.refresh();
                });
                cx.run_until_parked();
                assert_eq!(SHEET_LINE.with(|l| l.borrow().clone()), SAMPLE_NUMBER, "the sheet's line is all six groups");
                let (yes, number) = (cx.debug_bounds("devices-confirm-ok").expect("the sheet's yes"), cx.debug_bounds("sheet-number-twin").expect("the number's twin"));
                let (right, need) = (f32::from(yes.right()), f32::from(number.size.width));
                let (left, inner) = (w - right, 2. * right - w);
                println!("967 {text:?} {w}: the sheet's inner box {left}..{right}, number {need} of {inner}");
                assert!(need > 100., "{text:?} {w}: the twin is the number, {need} wide");
                assert!(left >= 0. && right <= w, "{text:?} {w}: the sheet is inside the window: {left}..{right}");
                assert!(need <= inner, "{text:?} {w}: the number needs {need} of the sheet's {inner}");
            }
        }
        cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
        assert_eq!(nova_kit::units::WINDOW_MIN_W + 40. * 18., 1440., "the sweep ends at 1440");
    }

    /// 840 review (M1): the confirm sheet names that computer and shows all six groups of the number both show.
    #[test]
    fn the_confirm_sheet_names_the_computer_and_shows_all_six_groups() {
        let (title, line) = confirm_words("Studio", SAMPLE_NUMBER);
        assert_eq!(title, "Do all six groups match on Studio?");
        assert_eq!(line.as_ref(), SAMPLE_NUMBER);
        assert_eq!(line.split(' ').filter(|g| g.len() == 4).count(), 6, "{line}");
    }

    /// 839: this computer's waiting row shows all six groups and says to compare them on the other computer.
    #[test]
    fn the_joining_row_says_to_compare_the_number() {
        let (line, ask) = (joining_words("Studio", SAMPLE_NUMBER), confirm_words("Studio", SAMPLE_NUMBER).0);
        let said = ask.trim_start_matches("Do ").trim_end_matches('?');
        assert_eq!(line, format!("{SAMPLE_NUMBER}. Check that {said}."), "the sheet's own words, after the whole number");
    }

    /// 939: an ask row's title states the whole ask and its line is the number's first two groups; both rows read the
    /// same, and each one's Link answers at once.
    #[test]
    fn a_devices_ask_reads_as_a_sentence() {
        let two: Vec<&str> = SAMPLE_NUMBER.split(' ').take(2).collect();
        let short = format!("{} \u{2026}", two.join(" "));
        assert_eq!(ask_words("Studio", SAMPLE_NUMBER, false), ("Studio wants to link to this computer".to_string(), short.clone()));
        assert_eq!(ask_words("Studio", SAMPLE_NUMBER, true), ("Studio is ready to link to this computer".to_string(), short));
        assert_eq!(confirm_words("Studio", SAMPLE_NUMBER).1.split(' ').filter(|g| g.len() == 4).count(), 6, "the sheet of either row shows all six");
    }

    /// The inbox lists a computer's ask as a computer: its icon leads and the line says the number's first two groups
    /// to check, a held yes first. A code's preview names the computer and says where the number shows.
    #[test]
    fn a_computers_ask_leads_with_its_icon_and_the_preview_says_where_the_number_shows() {
        use super::super::people::{device_preview_words, device_requests};
        let ask = |request: &str, name: &str| DeviceJoin { request: request.into(), name: name.into(), pair_number: SAMPLE_NUMBER.into(), kind: Default::default(), at: None };
        let listed = device_requests(&[ask("r1", "Ana's MacBook Air")], &[ask("r2", "Studio")]);
        // The whole number, never its first two groups: the person compares it with the other screen.
        let line = format!("Check that the other screen shows\n{SAMPLE_NUMBER}");
        assert_eq!(
            listed.iter().map(|r| (r.id.as_ref(), r.text.as_ref(), r.line.as_ref(), r.glyph)).collect::<Vec<_>>(),
            [("held:r2", "Studio is ready to link to this computer", line.as_str(), Some("monitor")), ("dev:r1", "Ana's MacBook Air wants to link to this computer", line.as_str(), Some("laptop"))]
        );
        assert_eq!(device_preview_words("Studio", SAMPLE_NUMBER), ("Link to Studio?".to_string(), format!("It will show {SAMPLE_NUMBER}.")));
    }

    /// PR 962, 967: the waiting row's line is the pairing number's first two groups (all six are in the sheet Allow
    /// opens), drawn whole in every window (as wide as in the widest one), and a narrow card draws no age.
    #[gpui::test]
    fn the_waiting_rows_age_yields_to_the_six_groups(cx: &mut TestAppContext) {
        use nova_kit::typeface::TextSize;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices/wait".into()), nova_shell::Chrome::Mac));
        let named: &'static str = Box::leak(format!("device-wait-0:{}", ask_words("Studio", SAMPLE_NUMBER, false).1).into_boxed_str());
        for text in [TextSize::Default, TextSize::Large] {
            cx.update(|_, cx| nova_kit::theme::set_text_size(text, cx));
            let mut whole = 0.;
            let widths = std::iter::once(1440.).chain((0..=18).map(|k| nova_kit::units::WINDOW_MIN_W + 40. * k as f32));
            for w in widths {
                cx.simulate_resize(gpui::size(px(w), px(1800.)));
                cx.update(|w, _| w.refresh());
                cx.run_until_parked();
                assert!(cx.debug_bounds(named).is_some(), "{text:?} {w}: the row's line is the first two groups");
                let line = f32::from(cx.debug_bounds("device-wait-0-detail").expect("the line").size.width);
                let age = cx.debug_bounds("device-wait-0-age").is_some();
                println!("939 {text:?} {w}: number {line} wide, age {age}");
                if w == 1440. {
                    assert!(age, "{text:?}: a wide card says the age");
                    whole = line;
                }
                assert!(line >= whole - 0.5, "{text:?} {w}: the line is cut to {line} of {whole} (age drawn: {age})");
                assert!(w > nova_kit::units::WINDOW_MIN_W || !age, "{text:?}: the narrowest window draws no age");
            }
        }
        cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    }

    /// 964: a held yes heard twelve minutes ago says "12m" on its detail line before Decline, as the waiting row does;
    /// one with no time (a build before times were kept) draws no age.
    #[gpui::test]
    fn the_held_row_says_how_long_ago_the_yes_came(cx: &mut TestAppContext) {
        let booted = nova_data::testing::boot_temp("settings-devices-held-age");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(px(1440.), px(1800.)));
        let mut show = |at: Option<i64>| {
            cx.update(|w, cx| {
                let held = DeviceJoin { request: "r1".into(), name: "Studio".into(), pair_number: SAMPLE_NUMBER.into(), kind: Default::default(), at };
                let devices = pairing(cx).list.clone().map(|l| l.devices).unwrap_or_default();
                pairing(cx).list = Some(DeviceList { devices, waiting: vec![], confirm: vec![held], ended: vec![], ended_there: vec![] });
                w.refresh();
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds("device-held-0").is_some(), "the held row is drawn");
            (cx.debug_bounds("device-held-0-age"), cx.debug_bounds("device-held-0-age:12m"), cx.debug_bounds("device-no-0").expect("Decline"))
        };
        let (age, said, no) = show(Some(nova_data::now_ms() - 12 * 60_000 - 5_000));
        let (age, said) = (age.expect("the held row's age"), said.expect("it says 12m"));
        assert!(age.right() <= no.left() && said.right() <= no.left(), "the age sits before the pills: {age:?}, {no:?}");
        let (age, ..) = show(None);
        assert!(age.is_none(), "no time, no age");
    }

    /// 840 review (finding 6): a refusal heard on the join's retry, and a held yes that ran out, are said on the row in
    /// plain words until Dismiss; the next code clears it.
    #[gpui::test]
    fn a_refusal_or_a_hold_that_ran_out_is_said_on_the_row(cx: &mut TestAppContext) {
        let booted = nova_data::testing::boot_temp("settings-devices-ended");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        let bus = cx.update(|_, cx| nova_data::bus(cx).unwrap());
        let say = |cx: &mut VisualTestContext, topic: &str, payload: Value| {
            bus.update(cx, |_, cx| cx.emit(AppEvent { topic: topic.into(), payload }));
            cx.run_until_parked();
        };
        let ended = |cx: &mut VisualTestContext| cx.update(|_, cx| pairing(cx).ended.clone());
        let device = json!({ "into": "device", "name": "Studio" });
        cx.update(|_, cx| waiting_on("Studio".into(), "3f2a 9c01 77de 0b4e 51aa c2f0".into(), i64::MAX, cx));
        // 840 round 3: another code's refusal (a friend's, a chat's) is not this row's.
        for other in [Value::Null, json!({ "into": "chat", "chat_id": "c1", "title": "Plans" })] {
            say(cx, "peers://redeemed", json!({ "reply": "refused", "why": "used", "target": other }));
            assert!(ended(cx).is_none() && cx.update(|_, cx| pairing(cx).joining.is_some()), "{other}: the row still waits");
        }
        say(cx, "peers://redeemed", json!({ "reply": "refused", "why": "someone_else", "target": device }));
        assert_eq!(ended(cx), Some(("Studio".into(), "Someone else answered this code. Make a new code on Studio.".into())));
        assert!(cx.debug_bounds("device-ended").is_some() && cx.debug_bounds("device-joining").is_none());
        click(cx, "device-ended-dismiss");
        assert!(cx.debug_bounds("device-ended").is_none(), "Dismiss");
        say(cx, "devices://changed", json!({ "ended": "Studio" }));
        assert_eq!(ended(cx).map(|e| e.1), Some("Not linked: no yes here within 10 minutes. Make a new code on Studio.".into()));
        cx.update(|_, cx| waiting_on("Studio".into(), "3f2a".into(), i64::MAX, cx));
        assert!(ended(cx).is_none(), "the next code clears it");
        say(cx, "peers://redeemed", json!({ "reply": "refused", "why": "used", "target": device }));
        assert!(ended(cx).is_some_and(|e| e.1.starts_with("Another computer used")), "{:?}", ended(cx));
        click(cx, "device-ended-dismiss");
        // 843: a join refused because too many wait says so on the row.
        cx.update(|_, cx| waiting_on("Studio".into(), "3f2a".into(), i64::MAX, cx));
        say(cx, "peers://redeemed", json!({ "reply": "refused", "why": "waiting_full", "target": device }));
        assert_eq!(ended(cx).map(|e| e.1), Some("Too many joins are waiting. Finish one first.".into()));
        click(cx, "device-ended-dismiss");
        say(cx, "peers://redeemed", json!({ "reply": "refused", "why": "declined", "target": device }));
        assert!(ended(cx).is_none(), "a refusal of a join that is not a computer's says nothing here");
    }

    /// 841: the waiting row is its own join's: another computer's answer leaves it, and it lasts until its code runs
    /// out, not a fixed 10 minutes from Connect.
    #[gpui::test]
    fn the_waiting_row_lasts_until_its_own_answer_or_its_code_runs_out(cx: &mut TestAppContext) {
        let booted = nova_data::testing::boot_temp("settings-devices-own-answer");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        let bus = cx.update(|_, cx| nova_data::bus(cx).unwrap());
        let say = |cx: &mut VisualTestContext, payload: Value| {
            bus.update(cx, |_, cx| cx.emit(AppEvent { topic: "peers://redeemed".into(), payload }));
            cx.run_until_parked();
        };
        let until = nova_data::now_ms() + 3 * 60_000;
        cx.update(|_, cx| waiting_on("Studio".into(), "3f2a".into(), until, cx));
        assert_eq!(cx.update(|_, cx| pairing(cx).joining.clone()).map(|j| j.2), Some(until), "the code's own life");
        let office = json!({ "into": "device", "name": "Office" });
        say(cx, json!({ "reply": "accepted", "confirm": true, "target": office }));
        say(cx, json!({ "reply": "refused", "why": "used", "target": office }));
        assert!(cx.update(|_, cx| pairing(cx).joining.is_some() && pairing(cx).ended.is_none()), "another computer's answer");
        say(cx, json!({ "reply": "accepted", "confirm": true, "target": { "into": "device", "name": "Studio" } }));
        assert!(cx.update(|_, cx| pairing(cx).joining.is_none()), "its own answer folds it");
    }

    /// 840: a computer's refusal that comes back on Connect itself (another computer took the code between the preview
    /// and the sheet's yes) is said on the row in plain words, never as a toast.
    #[gpui::test]
    fn a_refusal_on_connect_itself_is_said_on_the_row_not_a_toast(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-refused-now");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let mut laptop = machine(&net, "Laptop", clock);
        let code = laptop.device_code(clock).unwrap().code;
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();

        let pump = pumping(laptop);
        connect_with(cx, &code, |cx| cx.update(|_, cx| overlays::is_open("devices-preview", cx)));
        let mut laptop = back(pump);
        // Another computer answers the code before this person's yes.
        let mut desk = machine(&net, "Desk", clock);
        let took = desk.redeem_blocking(&code, true, nova_data::now_ms(), || {
            let _ = laptop.pump(nova_data::now_ms());
        });
        assert_eq!(took.expect("the desk's join")["reply"], "pending");

        let pump = pumping(laptop);
        click(cx, "devices-preview-ok");
        connect_until(cx, |cx| cx.update(|_, cx| pairing(cx).ended.is_some()));
        let _laptop = back(pump);
        let ended = cx.update(|_, cx| pairing(cx).ended.clone());
        assert_eq!(ended, Some(("Laptop".into(), "Another computer used this code. Make a new code on Laptop.".into())));
        assert!(cx.debug_bounds("device-ended").is_some() && cx.debug_bounds("device-joining").is_none(), "the row says it");
        let toasts = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert!(toasts.is_empty(), "no toast besides the row: {toasts:?}");
    }

    /// 840 round 3: a yes held here when the app stopped ends as a no at the next start, and the row says so in plain
    /// words until Dismiss; a later read of the list does not bring it back.
    #[gpui::test]
    fn a_hold_the_restart_ended_is_said_on_the_row(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-restarted");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (net, clock) = (MemNetwork::new(), nova_data::now_ms());
        let mut db = PeerDb::memory().unwrap();
        let studio = machine(&net, "Studio", clock).key().to_hex();
        let held = json!([{ "key": studio, "name": "Studio", "at": clock - 60_000, "joins": true }]);
        db.write(|t| t.put("held", &held)).unwrap();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(db, &MemVault::default(), "Ana", f, clock).unwrap();
        m.acknowledge(clock).unwrap();
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(Arc::new(PeersApp::on(m))).is_ok());
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let ended = cx.update(|_, cx| pairing(cx).ended.clone());
        assert_eq!(ended, Some(("Studio".into(), "Not linked: the app closed before your yes here. Make a new code on Studio.".into())));
        assert!(cx.debug_bounds("device-ended").is_some(), "the row says it");
        click(cx, "device-ended-dismiss");
        cx.update(|_, cx| {
            pairing(cx).list = None;
            cx.refresh_windows();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("device-ended").is_none(), "Dismiss keeps it gone");
    }

    fn connect_until(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never happened");
    }

    /// The Add sheet's one field takes the other computer's `sequence://join/` link as well as its bare code
    /// (`Code::parse` reads both): pasting the link and pressing Connect previews that computer, and the sheet gives way
    /// to the preview.
    #[gpui::test]
    fn a_pasted_join_link_previews_that_computer_like_its_code(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-link");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let net = MemNetwork::new();
        let clock = nova_data::now_ms();
        let home: Peers = Arc::new(PeersApp::on(machine(&net, "Studio", clock)));
        let live = api.live.get().unwrap().clone();
        assert!(live.peers.set(home.clone()).is_ok());
        spawn_pump(live, home.clone());
        let mut laptop = machine(&net, "Laptop", clock);
        let link = laptop.device_code(clock).unwrap().link;
        assert!(link.starts_with("sequence://join/"), "{link}");
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        let pump = pumping(laptop);
        connect_with(cx, &link, |cx| cx.update(|_, cx| overlays::is_open("devices-preview", cx)));
        assert!(!cx.update(|_, cx| overlays::is_open(where_add::SHEET, cx)), "the sheet gave way to the preview");
        let _ = back(pump);
        home.shutdown();
    }

    /// 617 remote reads: a linked computer's ask parks on this computer's card until its person says Once, Always
    /// or Never. Always signs the grant (the same scope's next ask answers itself); Never signs a deny and refuses
    /// the ask. On the in-memory network, never a real host.
    #[gpui::test]
    fn a_held_read_waits_for_the_owner_cards_answer(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::ReadWant;
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("settings-devices-reads", nova_data::testing::mem_peers(&net, Arc::default(), starts));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let live = cx.update(|cx| nova_data::api(cx).unwrap()).live.get().unwrap().clone();
        let (_view, cx) = cx.add_window_view(|_, _| Layered);
        cx.run_until_parked();
        accept_notice(cx);
        let home = live.peers.get().unwrap().clone();
        home.with(|m| m.choose_device_folder(std::env::temp_dir(), nova_data::now_ms())).unwrap();
        let mut clock = nova_data::now_ms();
        let mut laptop = machine(&net, "Laptop", clock);
        add(cx, "add-device");
        let link = cx.update(|_, cx| pairing(cx).code.clone()).expect("a code").link;
        let r = laptop.redeem_blocking(&link, true, clock, || home.with(|m| m.pump(nova_data::now_ms())).unwrap()).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        spin("the request reaches the page", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-allow-0").is_some());
        allow(cx);
        spin_as(false, "the laptop holds this computer's yes", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-asked-1").is_some());
        for _ in 0..50 {
            if !laptop.device_list().confirm.is_empty() {
                break;
            }
            spin_as(false, "the laptop's retry", cx, &home, &mut [&mut laptop], &mut clock, |_| true);
        }
        laptop.confirm_pairing(&laptop.device_list().confirm[0].request, true, clock).unwrap();
        spin("the laptop is linked", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("device-more-1").is_some());
        assert!(cx.debug_bounds("read-held-0").is_none(), "nothing asks to read yet");

        // Its ask to read the brain parks on the card: nothing grants it yet.
        let home_key = home.with(|m| Ok(m.key())).unwrap();
        assert!(wait_held(&mut laptop, &home, cx, &mut clock, ReadWant::Brain { req: "r1".into(), query: "notes".into(), limit: 3 }, &home_key), "the brain ask is held");
        spin("its row is drawn", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("read-held-0").is_some());
        click(cx, "read-always-0");
        spin("Always answers the held ask", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("read-held-0").is_none());
        let reply = wait_reply(&mut laptop, &home, cx, &mut clock, "r1").expect("Always sends the reply");
        assert!(reply.allowed && reply.refused.is_none(), "{reply:?}");

        // Granted now: the same scope's next ask answers without holding, and the row says the computer reads.
        laptop.remote_read(&home_key, ReadWant::Brain { req: "r2".into(), query: "ideas".into(), limit: 2 }, clock);
        let reply = wait_reply(&mut laptop, &home, cx, &mut clock, "r2").expect("the grant answers the second ask");
        assert!(reply.allowed, "the grant answers the second ask");
        assert!(cx.debug_bounds("read-held-0").is_none(), "a granted ask never parks");

        // A session ask still waits; Never signs the deny and refuses it.
        assert!(wait_held(&mut laptop, &home, cx, &mut clock, ReadWant::SessionSearch { req: "r3".into(), query: "seq".into(), limit: 2 }, &home_key), "the session ask is held");
        spin("its row is drawn", cx, &home, &mut [&mut laptop], &mut clock, |cx| cx.debug_bounds("read-held-0").is_some());
        click(cx, "read-never-0");
        let refused = wait_reply(&mut laptop, &home, cx, &mut clock, "r3").expect("Never refuses the ask");
        assert!(!refused.allowed && refused.refused.is_some(), "{refused:?}");
        assert!(cx.debug_bounds("read-held-0").is_none(), "the refused row folds");
    }

    /// `req` parked on `home` once the ask has been (re)sent until it lands — a fresh link's chat needs a few pumps
    /// before its member session carries the want (the paired harness waits on the roster the same way).
    fn wait_held(laptop: &mut Machine, home: &Peers, cx: &mut VisualTestContext, clock: &mut i64, want: nova_data::seq_shell::peers::ReadWant, home_key: &nova_data::seq_shell::peers::KeyId) -> bool {
        for i in 0..800 {
            *clock += REDEEM_RETRY_MS;
            laptop.pump(*clock).unwrap();
            laptop.take_events();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
            if home.with(|m| Ok(!m.reads_held(nova_data::now_ms()).is_empty())).unwrap() || cx.debug_bounds("read-held-0").is_some() {
                return true;
            }
            if i % 15 == 0 {
                let _ = laptop.remote_read(home_key, want.clone(), *clock);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    /// The reply for `req` once both ends have pumped it through, or `None` after about ten seconds.
    fn wait_reply(laptop: &mut Machine, home: &Peers, cx: &mut VisualTestContext, clock: &mut i64, req: &str) -> Option<nova_data::seq_shell::peers::ReadReply> {
        for _ in 0..800 {
            *clock += REDEEM_RETRY_MS;
            laptop.pump(*clock).unwrap();
            laptop.take_events();
            home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            cx.run_until_parked();
            if let Some(reply) = laptop.read_reply(req) {
                return Some(reply);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        None
    }

    /// 617: a held read's row names the computer, says what it asks to read, and offers Once, Always and Never
    /// (the `devices/read_held` scene's sample row).
    #[gpui::test]
    fn the_held_read_row_offers_once_always_never(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("devices/read_held".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("read-held-0").is_some(), "the held read's row is drawn");
        for id in ["read-once-0", "read-always-0", "read-never-0"] {
            assert!(cx.debug_bounds(id).is_some(), "{id} is drawn");
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_data::serde_json::json;
    use nova_data::sequence_core::sandboxes::SandboxState;
    use nova_kit::overlays;
    use nova_shell::{Chrome, Route};

    use super::SHEET;

    fn click(cx: &mut VisualTestContext, sel: &'static str) {
        cx.run_until_parked();
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn drawn(cx: &mut VisualTestContext, sel: &'static str) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(sel).is_some()
    }

    /// A computer's state in words, and whether it is the green one: its dot's tip.
    #[test]
    fn a_computers_dot_says_its_state_in_words_on_hover() {
        use super::presence_word as w;
        assert_eq!(w(true, Some(9_000_000)), ("Connected".to_string(), true));
        assert_eq!(w(false, Some(5 * 60_000)), ("Offline, last seen 5m ago".to_string(), false));
        assert_eq!(w(false, Some(10_000)), ("Offline, last seen just now".to_string(), false));
        assert_eq!(w(false, Some(30 * 3_600_000)), ("Offline, last seen yesterday".to_string(), false));
        assert_eq!(w(false, None), ("Offline".to_string(), false), "never seen");
    }

    /// The icon is picked by device type automatically: Mac laptop, Mac desktop, Windows PC, phone,
    /// server (the "two layered squares" were the Windows logo): a computer wears its form, one of the icons.json
    /// Devices set, each of which has its icon.
    #[test]
    fn a_computer_wears_the_icon_of_its_form() {
        use crate::computers::{device_form, mac_form};
        let cases = [
            ("Ana's MacBook Pro", false, "laptop"),
            ("LAPTOP-9X2KQ", false, "laptop"),
            ("DESKTOP-PC00001", false, "monitor"),
            ("Mac mini", false, "monitor"),
            ("iMac", false, "monitor"),
            ("studio-pc", false, "monitor"),
            ("Studio", false, "monitor"),
            ("iPhone", false, "phone"),
            ("Pixel 9", false, "phone"),
            ("iPad", false, "tablet"),
            ("build-box", true, "server"),
            ("home server", false, "server"),
        ];
        for (name, remote, form) in cases {
            assert_eq!(device_form(name, remote), form, "{name}");
        }
        assert_eq!(mac_form("Mac17,2", true), "laptop", "Apple silicon names a MacBook Pro Mac17,2: its battery says laptop");
        assert_eq!(mac_form("MacBookPro18,1", false), "laptop");
        assert_eq!(mac_form("Mac14,3", false), "monitor", "a Mac mini");
        assert_eq!(mac_form("iMac21,1", false), "monitor");
        let book = include_str!("../../../../../docs/brand/concepts/good-company/icons.json");
        for form in ["laptop", "monitor", "phone", "tablet", "server"] {
            assert!(book.contains(&format!("\"name\": \"{form}\"")), "{form} is in the book's icons");
            assert!(nova_kit::icons::path(form).is_some(), "{form} has its icon");
        }
    }

    /// Online is a green status dot, styled like the
    /// blue ones: each linked computer wears the sidebar's dot beside its name, green while connected, grey
    /// while offline; the words are its tip. This computer wears none.
    /// Contract change: the state was words beside the name ("Connected" in green, "Offline, last seen 1h ago").
    #[gpui::test]
    fn each_linked_computer_wears_a_green_or_grey_dot_beside_its_name(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        cx.run_until_parked();
        let rows = [
            ("device-1-status:Connected", "device-1-dot:green", "device-1-title-label"),
            ("device-2-status:Offline, last seen 1h ago", "device-2-dot:grey", "device-2-title-label"),
            ("device-3-status:Offline, last seen 2h ago", "device-3-dot:grey", "device-3-title-label"),
        ];
        for (state, ink, name) in rows {
            let dot = cx.debug_bounds(state).unwrap_or_else(|| panic!("{state} is drawn"));
            assert!(cx.debug_bounds(ink).is_some(), "{ink}");
            let slot = nova_kit::controls::SIGNAL_DOT + 8.;
            assert!(f32::from(dot.size.width) <= slot + 0.5 && f32::from(dot.size.height) <= slot + 0.5, "{state}: the sidebar's dot, not words: {dot:?}");
            let title = cx.debug_bounds(name).expect("its name");
            assert!(dot.left() >= title.right() && f32::from((dot.center().y - title.center().y).abs()) < 1.5, "{state} beside the name: {dot:?} {title:?}");
        }
        assert!(!cx.debug_selectors().iter().any(|(s, _)| s.starts_with("device-0-status") || s.starts_with("device-0-dot")), "this computer wears none");
    }

    /// The computer the person's GitHub account linked wears "GitHub" beside its dot, one quiet word in the quiet ink
    /// (the devices can be detected); one linked by a code, and this computer, say nothing more. Add stays.
    #[gpui::test]
    fn a_computer_the_account_linked_says_github_beside_its_dot(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/account".into()), Chrome::Mac));
        cx.run_until_parked();
        let word = cx.debug_bounds("device-1-account").expect("the account's word");
        let dot = cx.debug_bounds("device-1-status:Connected").expect("its dot");
        assert!(word.left() >= dot.right() && f32::from((word.center().y - dot.center().y).abs()) < 2., "beside the dot: {word:?} {dot:?}");
        assert_eq!(super::ACCOUNT_WORD, "GitHub");
        for other in ["device-0-account", "device-2-account", "device-3-account"] {
            assert!(cx.debug_bounds(other).is_none(), "{other} says nothing");
        }
        assert!(cx.debug_bounds(super::ADD).is_some(), "Add stays");
    }

    /// Choose folder must read clearly as required: with
    /// no work folder this computer's line leads with the required step in the caution colour.
    /// Contract change (minimal friction for their interfaces): with one, the line says nothing
    /// (it said "This computer, work folder /w"); the folder is in the computer's open settings.
    #[test]
    fn a_missing_work_folder_reads_as_a_required_step() {
        assert_eq!(super::folder_words("", None), (Some("Needs a work folder"), String::new()));
        assert_eq!(super::folder_words("", Some("/w")), (None, String::new()));
    }

    /// People can interpret things; minimal friction for their
    /// interfaces: a computer's line says only what asks for the person, a stuck memory sync; not "This computer", not
    /// how it is linked, not a sync that is fine.
    #[test]
    fn a_computers_line_says_only_what_asks_for_the_person() {
        let now = nova_data::now_ms();
        let d = |this: bool, online: bool, path: Option<&str>, memory: Option<&str>| nova_data::seq_shell::peers::devices::DeviceRow {
            key: "k".into(),
            name: "Studio".into(),
            this,
            online,
            seen_at: Some(now - 60_000),
            path: path.map(Into::into),
            memory: memory.map(Into::into),
            synced_at: Some(now - 60_000),
            folder: None,
            pair_number: None,
            agents: vec![],
            remote: false,
            account: false,
            form: None,
        };
        assert_eq!(super::device_line(&d(true, true, None, None), now), "", "this computer");
        for (online, path) in [(true, Some("relay")), (true, Some("direct")), (false, None)] {
            for memory in [None, Some("synced"), Some("syncing")] {
                assert_eq!(super::device_line(&d(false, online, path, memory), now), "", "{online} {path:?} {memory:?}");
            }
        }
        assert_eq!(super::device_line(&d(false, true, Some("direct"), Some("stuck")), now), "Memory sync stuck");
    }

    /// Too much writing there: on the sample every computer's row is its name alone (no
    /// "This computer, Everyone", no "Windows 11"), the name in the middle of its row.
    #[gpui::test]
    fn a_row_is_its_name_unless_something_asks_for_the_person(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        cx.run_until_parked();
        for (row, name) in [("device-0", "device-0-title-label"), ("device-1", "device-1-title-label"), ("device-2", "device-2-title-label"), ("device-3", "device-3-title-label")] {
            let (r, t) = (cx.debug_bounds(row).expect(row), cx.debug_bounds(name).expect(name));
            assert!(f32::from((r.center().y - t.center().y).abs()) < 1.5, "{row} says only its name: {t:?} in {r:?}");
        }
    }

    /// The same device was listed twice: this computer named by its host ("29733") and
    /// the local place named "This PC" are one row; a linked computer still takes the place of its own name.
    #[test]
    fn this_computer_and_its_local_place_are_one_row_whatever_their_names() {
        use nova_data::sequence_core::sandboxes::{Sandbox as Place, SandboxKind};
        let dev = |key: &str, name: &str, this: bool| super::Dev { key: key.into(), remote: false, name: name.to_string().into(), kind: "windows", line: String::new(), online: true, this, folder: None, asked: false, path: None, seen_at: None, reads: (None, None), agents: vec![], account: false, form: None };
        let sb = |name: &str| super::data::Sandbox { kind: "laptop", name: name.to_string().into(), line: "Local, ready".into(), pilots: "Everyone".into(), action: "Open" };
        let place = |id: &str, kind| Place { id: id.into(), kind, name: String::new(), state: SandboxState::Ready, pilots: vec![], everyone: true, runs: 0, folder: None, setup_script: None, restartable: false, added: false, allowed: vec![] };
        let devs = [dev("", "29733", true), dev("k1", "Studio", false)];
        let all = [sb("This PC"), sb("Studio"), sb("Docker")];
        let places = [place("local", SandboxKind::Local), place("device:k1", SandboxKind::Device), place("docker", SandboxKind::Local)];
        assert_eq!(super::own_places(&devs, &all, &places, &[0, 1, 0]), vec![Some(0), Some(1)]);
        assert_eq!(super::own_places(&devs, &all, &[], &[0, 1, 0]), vec![Some(0), Some(1)], "the sample's places: this device is first");
    }


    /// A menu is measured on one frame and placed on the next: draw until its rows are where a click finds them.
    fn placed(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
    }

    /// The code card looked unfinished: the code's field takes the width it sits in.
    /// Contract change (617 Add sheet): the field moved from a card under the list into the Add sheet's Link a
    /// computer, and Connect into the sheet's decision row under it: Connect takes 60 of the row to Cancel's 40 (the
    /// decision row's rule) and is the sheet's one filled button.
    #[gpui::test]
    fn the_code_field_takes_the_sheet_and_connect_leads_its_decision_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/add_computer".into()), Chrome::Mac));
        placed(cx);
        assert!(cx.update(|_, cx| overlays::is_open(super::where_add::SHEET, cx)), "the scene opens the sheet");
        let card = cx.debug_bounds("devices-add-card").expect("the sheet's card");
        let (field, go, cancel) = (cx.debug_bounds("pair-code-field").expect("the field"), cx.debug_bounds("pair-code-connect").expect("Connect"), cx.debug_bounds("devices-add-cancel").expect("Cancel"));
        assert!(field.size.width > card.size.width * 0.8, "the field takes the sheet: {field:?} in {card:?}");
        assert_eq!(f32::from(field.size.height), f32::from(nova_kit::u(44.)), "the 44 field");
        assert!(go.top() >= field.bottom() && go.left() < cancel.left(), "Connect leads the row under the field: {go:?} {cancel:?}");
        let ratio = f32::from(go.size.width) / f32::from(cancel.size.width);
        assert!((ratio - 1.5).abs() < 0.05, "60:40: {go:?} {cancel:?}");
        let inside = |b: &gpui::Bounds<gpui::Pixels>| b.left() >= card.left() && b.right() <= card.right() && b.top() >= card.top() && b.bottom() <= card.bottom();
        let filled = cx.debug_selectors().iter().filter(|(s, b)| *s == nova_kit::controls::INK_PRIMARY && inside(b)).count();
        assert_eq!(filled, 1, "Connect is the sheet's one filled button");
    }

    /// Settings > Devices (environments) puts it all together as T3 Code does:
    /// the header has one Add, as T3 Code's linked environments have. Nothing else on the page makes a
    /// pairing code (the Mac and Windows rows made the same one as Add device).
    /// Contract change (617 Map and Add sheet): Add opens one sheet with two ways to link, a computer (its code or
    /// link, or this one's code) and a server (its line), side by side; the code field lives in it, and a sandbox is
    /// added from this computer's own settings.
    #[gpui::test]
    fn one_add_opens_the_sheet_and_nothing_on_the_page_does_it_twice(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        cx.run_until_parked();
        for gone in ["add-device", "add-server", "add-sandbox", "pair-code-field", "pair-mac-connect", "pair-windows-connect"] {
            assert!(!drawn(cx, gone), "{gone} is not on the page at rest");
        }
        click(cx, super::ADD);
        assert!(cx.update(|_, cx| overlays::is_open(super::where_add::SHEET, cx)), "Add opens its sheet");
        placed(cx);
        let tiles: Vec<_> = super::where_add::ADDS.iter().map(|a| cx.debug_bounds(a.0).unwrap_or_else(|| panic!("{} is in the sheet", a.0))).collect();
        assert!(tiles[1].left() >= tiles[0].right() && (tiles[0].top() - tiles[1].top()).abs() < gpui::px(1.), "a computer, then a server, side by side: {tiles:?}");
        assert!(drawn(cx, "pair-code-field") && drawn(cx, "add-device"), "Link a computer: the code field and Show my code");
        assert_eq!(super::where_add::ADDS.map(|a| a.2), ["Link a computer", "Link a server"]);
        assert_eq!(super::where_add::JOIN_HINT, "Code or sequence://join link");
    }

    /// The scenes' `devices/add_computer` (617n) and `devices/add_server` (617s) draw the page with the sheet open on
    /// each way. Contract change (Devices Phase 2): Link a server leads with the host field and Link over SSH in the
    /// 60:40 decision row; the manual line and Copy stay below as the fallback.
    #[gpui::test]
    fn the_add_scenes_open_the_sheet_on_each_way(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/add_server".into()), Chrome::Mac));
        placed(cx);
        assert!(cx.update(|_, cx| overlays::is_open(super::where_add::SHEET, cx)), "the sheet is open");
        assert_eq!(super::where_add::HOST_HINT, "Host or alias");
        assert!(drawn(cx, "devices-ssh-host-field") && drawn(cx, "devices-ssh-hosts"), "the host field and its quick picks");
        let line = format!("devices-add-line:{}", super::server_line(&super::node_base(), super::SAMPLE_CODE));
        assert!(cx.debug_selectors().iter().any(|(s, _)| *s == line), "the server line with the sample code: {line}");
        assert!(drawn(cx, "devices-add-manual") && drawn(cx, "devices-add-copy"), "the manual fallback stays below");
        let (ssh, cancel) = (cx.debug_bounds("devices-ssh-link").expect("Link over SSH"), cx.debug_bounds("devices-add-cancel").expect("Cancel"));
        assert!((f32::from(ssh.size.width) / f32::from(cancel.size.width) - 1.5).abs() < 0.05, "60:40: {ssh:?} {cancel:?}");
        assert!(f32::from(cx.debug_bounds("devices-add-copy").expect("Copy line").top()) > f32::from(ssh.bottom()), "Copy stays below the SSH decision");
        assert!(!drawn(cx, "pair-code-field"), "no code field on Link a server");
        click(cx, "devices-ssh-host-0:off");
        placed(cx);
        cx.update(|_, cx| {
            let text = super::pairing(cx).ssh_field.clone().expect("the host field").read(cx).text().to_string();
            assert_eq!(text, "build-box", "a quick pick fills the host field");
        });
        click(cx, super::where_add::ADDS[0].0);
        assert!(drawn(cx, "pair-code-field") && drawn(cx, "pair-code-connect"), "Link a computer: the field and Connect");
    }

    /// 617m: the Map draws a box for each computer and a line to each linked one whose pill names its state, and the
    /// read grant beside it (the sample's Mac mini reads this computer's sessions); the line under the map counts them.
    #[gpui::test]
    fn the_map_draws_each_computer_and_names_each_line(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        placed(cx);
        let devices = cx.update(|_, cx| crate::pages::settings::state::ui(cx).devices());
        for i in 0..devices.len() {
            assert!(drawn(cx, Box::leak(format!("map-node-{i}").into_boxed_str())), "computer {i} is on the map");
        }
        let labels: Vec<String> = cx.debug_selectors().iter().filter_map(|(s, _)| s.strip_prefix("map-edge-label-").map(String::from)).collect();
        let sep = nova_kit::typeface::SEP;
        assert_eq!(labels, [format!("1:Direct{sep}Reads sessions"), "2:Offline".into(), "3:Offline".into()], "one pill per line, its word drawn");
        assert!(!drawn(cx, "device-1"), "the list's rows give way to the map");
        let (region, frame) = (cx.debug_bounds("devices-map-region").unwrap(), cx.debug_bounds("devices-map").unwrap());
        for i in 0..devices.len() {
            let b = cx.debug_bounds(Box::leak(format!("map-node-{i}").into_boxed_str())).unwrap();
            assert!(b.left() >= region.left() && b.right() <= region.right() && b.top() >= region.top() && b.bottom() <= region.bottom(), "fit shows computer {i}: {b:?} in {region:?}");
        }
        assert!(frame.right() <= cx.debug_bounds("table-Available to Pilots").unwrap().right() + gpui::px(1.), "the map stays in its section");
        for zoom in ["devices-map-out", "devices-map-in", "devices-map-fit"] {
            assert!(drawn(cx, zoom), "{zoom}");
        }
    }

    /// Online is a green status dot, styled like the
    /// blue ones: on the Map too each linked computer's box wears the list's dot beside its name, green while
    /// connected, grey while offline, the words its tip; the line's pill already names the path.
    /// Contract change: a box's line led with its state in words ("Connected" in green, "Offline, last seen 1h ago").
    #[gpui::test]
    fn the_maps_computers_wear_the_lists_dot_beside_their_names(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        placed(cx);
        let boxes = [
            ("map-status-1:Connected", "map-dot-1:green", "map-node-1"),
            ("map-status-2:Offline, last seen 1h ago", "map-dot-2:grey", "map-node-2"),
            ("map-status-3:Offline, last seen 2h ago", "map-dot-3:grey", "map-node-3"),
        ];
        for (state, ink, node) in boxes {
            let dot = cx.debug_bounds(state).unwrap_or_else(|| panic!("{state} is drawn"));
            assert!(cx.debug_bounds(ink).is_some(), "{ink}");
            let slot = nova_kit::controls::SIGNAL_DOT + 8. + 0.5;
            assert!(f32::from(dot.size.width) <= slot && f32::from(dot.size.height) <= slot, "{state}: the dot's slot, not words: {dot:?}");
            let b = cx.debug_bounds(node).unwrap();
            assert!(dot.left() >= b.left() && dot.right() <= b.right() && dot.top() >= b.top() && dot.bottom() <= b.bottom(), "{state} in its box");
        }
        assert!(!cx.debug_selectors().iter().any(|(s, _)| s.starts_with("map-status-0") || s.starts_with("map-dot-0")), "this computer wears none");
    }

    /// A column too narrow for the star at its smallest zoom (the minimum window and the nav breakpoint give 359) draws
    /// the List and drops the switch: the map's computers ran past the card's edge there.
    #[gpui::test]
    fn a_column_too_narrow_for_the_map_draws_the_list(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(900.)));
        placed(cx);
        assert!(!drawn(cx, "devices-map") && !drawn(cx, "map-node-1") && !drawn(cx, "devices-view"), "no map and no switch at 720");
        assert!(drawn(cx, "device-0") && drawn(cx, "device-1"), "the List's rows instead");
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(900.)));
        placed(cx);
        assert!(drawn(cx, "devices-map") && drawn(cx, "devices-view"), "the map and its switch in a wide window");
    }

    /// Each line's pill sits clear of every computer's box and of the other pills, in the narrowest column the map is
    /// drawn in, the 679 column of a 1280 window and the default window's 736, at Default and Large text: "Direct |
    /// Reads sessions" ran into studio-pc's box.
    #[gpui::test]
    fn the_line_pills_clear_every_box(cx: &mut TestAppContext) {
        use nova_kit::typeface::TextSize;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        // A 1280 window's column is 663 after UX batch 3: the window less the sidebar, the nav and the page's insets.
        // Contract change (Settings bigger so the change shows): the rail grew
        // from 240 to NAV_W, and each column is that much narrower; the default window's is no longer the 736 cap.
        let wider = super::super::NAV_W - 240.;
        // The middle column stays 663: a window wider by what the rail grew.
        let (w_663, at_default) = (1280. + wider, 786. - wider);
        let narrowest = super::where_map::MAP_MIN_W.ceil();
        for text in [TextSize::Default, TextSize::Large] {
            cx.update(|_, cx| nova_kit::theme::set_text_size(text, cx));
            for (w, column) in [(w_663 - 663. + narrowest, narrowest), (w_663, 663.), (nova_kit::units::WINDOW_W, at_default)] {
                cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
                placed(cx);
                let card = cx.debug_bounds("devices-map").expect("the map");
                assert!((f32::from(card.size.width) - column).abs() < 1., "{text:?} {w}: the {column} column, {card:?}");
                let drawn = cx.debug_selectors();
                let boxes: Vec<_> = drawn.iter().filter(|(s, _)| s.starts_with("map-node-")).map(|(_, b)| *b).collect();
                let pills: Vec<_> = drawn.iter().filter(|(s, _)| s.starts_with("map-edge-label-")).collect();
                assert!(boxes.len() == 4 && pills.len() == 3, "{text:?} {w}: four computers and three pills");
                for (i, (name, p)) in pills.iter().enumerate() {
                    for b in &boxes {
                        assert!(!p.intersects(b), "{text:?} {w}: {name} {p:?} over a box {b:?}");
                    }
                    for (other, q) in &pills[i + 1..] {
                        assert!(!p.intersects(q), "{text:?} {w}: {name} over {other}");
                    }
                }
            }
        }
    }

    /// The Settings sheet at the default window (617m's frame) holds the map: its card is drawn 736 wide, so the
    /// width that decides is the one drawn, not the column's estimate (which takes the nav off twice in the sheet).
    #[gpui::test]
    fn the_settings_sheet_at_the_default_window_draws_the_map(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(964.)));
        cx.update(|w, cx| crate::pages::settings::open_sheet("devices/map", w, cx));
        placed(cx);
        assert!(drawn(cx, "devices-map") && drawn(cx, "devices-view"), "the map and its switch in the sheet");
        // Fitted to the region it is drawn in: as much room left of this computer as right of the linked ones.
        let region = cx.debug_bounds("devices-map-region").unwrap();
        let (this, other) = (cx.debug_bounds("map-node-0").unwrap(), cx.debug_bounds("map-node-1").unwrap());
        let (left, right) = (f32::from(this.left() - region.left()), f32::from(region.right() - other.right()));
        assert!((left - right).abs() < 2., "centred in the drawn region: {left} left, {right} right");
    }

    /// Every computer's detail but a remote's has the host switch; the title says what the host is for. Control: none
    /// before a computer is pressed, and none on a remote.
    #[gpui::test]
    fn a_computer_s_detail_offers_to_make_it_the_host(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        placed(cx);
        assert!(!drawn(cx, "dev-detail-host"), "control");
        // The host scene opens this computer's detail with the switch.
        let (_here, here) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map_here".into()), Chrome::Mac));
        placed(here);
        assert!(drawn(here, "dev-detail-host"), "617mh shows no host switch");
        // The sample's second computer is drawn as a remote client: no switch.
        click(cx, "map-node-1");
        assert!(drawn(cx, "dev-detail") && !drawn(cx, "dev-detail-host"), "a remote can be the host");
        click(cx, "map-node-1");
        for node in ["map-node-0", "map-node-2"] {
            click(cx, node);
            assert!(drawn(cx, "dev-detail-host"), "{node} has no host switch");
            let ((), words) = nova_kit::typeface::words_in(|| {
                cx.update(|w, _| w.refresh());
                cx.run_until_parked();
            });
            assert!(words.iter().any(|w| w.as_ref() == super::HOST_TITLE), "{node}: the title is not drawn");
            click(cx, node);
        }
    }

    /// 617mc: a pressed computer opens its detail under the map, whose decision row splits 60:40:40 (Run here, Describe
    /// screen, Remove), and a second press on its box closes it.
    #[gpui::test]
    fn a_chosen_computer_opens_its_detail_with_a_60_40_40_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map".into()), Chrome::Mac));
        placed(cx);
        assert!(!drawn(cx, "dev-detail"), "nothing is open until a computer is pressed");
        click(cx, "map-node-1");
        let map = cx.debug_bounds("devices-map").expect("the map");
        let detail = cx.debug_bounds("dev-detail").expect("the detail opens");
        assert!(detail.top() >= map.bottom(), "under the map, in its section: {detail:?} under {map:?}");
        let w = |cx: &mut VisualTestContext, s: &'static str| f32::from(cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}")).size.width);
        let (run, screen, remove) = (w(cx, "dev-detail-foot-0"), w(cx, "dev-detail-foot-1"), w(cx, "dev-detail-foot-2"));
        assert!((run / screen - 1.5).abs() < 0.05 && (screen - remove).abs() < 1., "60:40:40: {run} {screen} {remove}");
        for s in ["dev-detail-agents", "dev-detail-sessions", "dev-detail-brain"] {
            assert!(drawn(cx, s), "{s}");
        }
        click(cx, "map-node-1");
        assert!(!drawn(cx, "dev-detail"), "a second press closes it");
    }

    /// Remove's ask (`confirm_remove`, the one a computer's detail opens) says what removal does, in the one sentence
    /// seq-shell keeps for it. Control: before the ask, the sentence is nowhere on the page.
    #[gpui::test]
    fn remove_says_what_removing_a_computer_does(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::devices::REMOVE_SAYS;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        placed(cx);
        let said = |cx: &mut VisualTestContext| {
            let ((), words) = nova_kit::typeface::words_in(|| {
                cx.update(|w, _| w.refresh());
                cx.run_until_parked();
            });
            words.iter().any(|w| w.as_ref() == REMOVE_SAYS)
        };
        assert!(!said(cx), "control: not before Remove");
        cx.update(super::sample_remove);
        assert!(drawn(cx, "devices-remove-dialog"), "Remove asks first");
        assert!(said(cx), "and says what removal does");
    }

    /// 617ms: the search is the kit's, kept by name; its words dim the computers they do not name.
    #[gpui::test]
    fn the_map_search_scene_has_its_words_typed(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices/map_search".into()), Chrome::Mac));
        placed(cx);
        assert!(drawn(cx, "search-devices-map"));
        assert_eq!(cx.update(|_, cx| nova_kit::controls::search_query(super::where_map::SEARCH, cx)), "stu");
    }

    /// Map and List are one switch over the same cached list: switching reads nothing again, and the choice is the
    /// session's (`UiState.devices_map`, the List by default).
    #[gpui::test]
    fn the_map_and_list_switch_reads_nothing_again(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("devices-map-switch");
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        placed(cx);
        let map = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::pages::settings::state::ui(cx).devices_map);
        let reads = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.try_global::<super::Places>().map_or(0, |p| p.reads));
        assert!(!map(cx) && drawn(cx, "device-0") && !drawn(cx, "devices-map"), "the List by default");
        let before = reads(cx);
        click(cx, "devices-view-seg0");
        assert!(map(cx) && drawn(cx, "devices-map") && drawn(cx, "map-node-0"), "Map");
        click(cx, "devices-view-seg1");
        assert!(!map(cx) && drawn(cx, "device-0"), "List again");
        assert_eq!(reads(cx), before, "no read of the store for a switch");
    }

    fn until(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..300 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("never happened: {what}");
    }

    fn choose(cx: &mut VisualTestContext, i: usize) {
        cx.update(|w, cx| crate::pages::settings::state::update(w, cx, |st| {
            st.sandbox = i;
            st.sandbox_open = true;
        }));
        cx.run_until_parked();
    }

    /// Each read of the store's sandboxes opens factory.json: the page reads once, not on every frame, and again
    /// when `sandboxes://changed` says the list moved.
    #[gpui::test]
    fn the_page_reads_the_sandboxes_once_and_again_only_when_they_change(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("sandbox-reads");
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("sandboxes".into()), Chrome::Mac));
        cx.run_until_parked();
        let reads = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.try_global::<super::Places>().map_or(0, |p| p.reads));
        for _ in 0..4 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(reads(cx), 1, "four frames, one read");
        cx.update(|_, cx| {
            let bus = nova_data::bus(cx).unwrap();
            bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: "sandboxes://changed".into(), payload: json!({}) }));
        });
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        assert_eq!(reads(cx), 2, "the change reads it again");
    }

    /// A sandbox write that fails on the store: one plain line, the raw SQL only in the hover detail (rule 7).
    #[gpui::test]
    fn a_failed_sandbox_write_shows_one_plain_line(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("sandboxes".into()), Chrome::Mac));
        cx.update(|_, cx| super::failed("no such column: setup_script in UPDATE sandboxes SET setup_script=?1", cx));
        cx.run_until_parked();
        let shown = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert_eq!(shown.iter().map(|t| t.to_string()).collect::<Vec<_>>(), [nova_data::PLAIN_ERROR]);
    }

    /// 616 on a throwaway store: Add and the pencils save to the store, Set up runs at once (full auto: it used to ask
    /// as the person's approval rules would and run on their yes), Restart and the trash act where they apply and draw inert where they do not, and
    /// Home's Sandboxes card follows.
    #[gpui::test]
    fn sandboxes_are_added_set_up_restarted_and_removed_from_the_page(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("sandbox-page");
        // Even with the person's old Ask setting, Set up asks nothing: their own setup runs in full auto.
        std::fs::write(booted.paths.data.join("agent-settings.json"), r#"{"permission":"ask"}"#).unwrap();
        let api = booted.api.clone();
        cx.update(|cx| nova_data::install(booted, cx));
        let dir = std::env::temp_dir().join(format!("nova-sandbox-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let home = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::pages::home::state(cx).sandboxes.iter().map(|s| (s.name.to_string(), s.status.to_string())).collect::<Vec<_>>());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("sandboxes".into()), Chrome::Mac));
        // Room for every row: with the taller rows Remove fell under a 1080 window's fold.
        cx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1400.)));
        assert_eq!(home(cx).len(), 1, "this computer");
        // A computer's settings are closed until its row is pressed.
        assert!(!drawn(cx, "restart-sandbox"), "closed until asked for");
        choose(cx, 0);
        assert!(!drawn(cx, "remove-sandbox"), "this computer is not one the person added: the trash is inert");
        assert!(drawn(cx, "restart-sandbox"), "this computer's runner restarts");

        // Add: a name and a folder on this computer, from its open settings.
        click(cx, "add-sandbox");
        assert!(cx.update(|_, cx| overlays::is_open(SHEET, cx)));
        cx.simulate_input("Site");
        click(cx, "sandbox-field-1");
        cx.simulate_input(&dir.to_string_lossy());
        click(cx, "sandbox-sheet-save");
        let site = api.sandboxes_list().unwrap().into_iter().find(|b| b.id == "Site").expect("added to the store");
        assert_eq!((site.folder.as_deref(), site.added), (Some(dir.to_string_lossy().as_ref()), true));
        assert!(!cx.update(|_, cx| overlays::is_open(SHEET, cx)), "the sheet closed");
        until(cx, "Home's card follows sandboxes://changed", |cx| home(cx).get(1).is_some_and(|h| h.0 == "Site"));

        // The row's pencil: a setup script, so it needs setting up.
        click(cx, "sandbox-edit-1");
        click(cx, "sandbox-field-2");
        cx.simulate_input("echo ready > made.txt");
        click(cx, "sandbox-sheet-save");
        assert_eq!(api.sandboxes_list().unwrap()[1].setup_script.as_deref(), Some("echo ready > made.txt"));
        assert_eq!(api.sandboxes_list().unwrap()[1].state, SandboxState::NeedsSetup);
        until(cx, "Home's card says Needs setup", |cx| home(cx).get(1).is_some_and(|h| h.1 == "Needs setup"));

        // Set up: it runs in the folder at once, with no question. The closed sheet takes the
        // pointer while it fades (80 ms); on the full-width page Set up sits under it, so let it go first, as a person would.
        std::thread::sleep(std::time::Duration::from_millis(150));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        click(cx, "sandbox-setup-1");
        until(cx, "set up", |_| api.sandboxes_list().unwrap()[1].state == SandboxState::Ready);
        assert!(dir.join("made.txt").exists(), "the script ran in the sandbox's folder");
        assert!(!cx.update(|_, cx| overlays::is_open(super::ASK, cx)), "nobody was asked");
        // Home's card follows on sandboxes://changed, a beat after the store; under load that beat is late (#1204).
        until(cx, "Home's card says Ready", |cx| home(cx)[1].1 == "Ready");

        // Restart on a local sandbox restarts this computer's runner. Its settings open on a press of its row.
        choose(cx, 1);
        click(cx, "restart-sandbox");
        assert!(cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.starts_with("Restarted")));

        // A cloud sandbox: nothing to set up or restart here, but the person added it, so it can go.
        api.home_call("sandbox_add", json!({ "name": "Cloud box", "kind": "cloud", "setup_script": "pnpm install" })).unwrap();
        choose(cx, 2);
        assert!(!drawn(cx, "sandbox-setup-2") && drawn(cx, "sandbox-edit-2"));
        assert!(!drawn(cx, "restart-sandbox"), "another machine's runner is inert here");
        click(cx, "remove-sandbox");
        assert!(api.sandboxes_list().unwrap().iter().all(|b| b.id != "Cloud box"), "removed from the store");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A computer and the place of its own name are one row (as T3 Code lists a linked environment once): the row's menu
    /// holds the place's Open, and only a place with another name (Docker) nests under it.
    /// Contract change (Open, rename and the other secondary actions go into a "..." menu): Open was a
    /// button on the row.
    /// Contract change (Devices hides detail until pressed): the work folder's Choose
    /// left the row, where it was a bare word beside Open; it is on the Work folder line of this computer's open
    /// settings. The row keeps one thing to do.
    #[gpui::test]
    fn a_computer_and_its_own_place_are_one_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        cx.run_until_parked();
        let one = cx.debug_bounds("dev-0-sb-0").expect("This Mac and its place");
        let b = cx.debug_bounds("device-more-0").expect("the row's menu");
        assert!(b.top() >= one.top() && b.bottom() <= one.bottom(), "the menu is on the one row: {b:?} in {one:?}");
        assert!(!drawn(cx, "sandbox-open-0"), "no Open button on the row");
        click(cx, "device-more-0");
        placed(cx);
        assert!(drawn(cx, "device-open-0") && drawn(cx, "device-rename-0"), "the place's Open and Rename, in the menu");
        assert!(!drawn(cx, "dev-open"), "the menu does not open the computer");
        cx.update(overlays::close);
        cx.update(|_, cx| overlays::settle(cx));
        assert!(!drawn(cx, "device-folder"), "a chosen work folder has no button on the row");
        let docker = ["dev-0-sb-1", "dev-0-sb-2", "dev-0-sb-3", "dev-0-sb-4"].into_iter().find_map(|s| cx.debug_bounds(s)).expect("Docker nests under This Mac");
        assert!(docker.top() >= one.bottom(), "the other place is its own row under it");

        click(cx, "dev-0-sb-0");
        let (open, choose) = (cx.debug_bounds("dev-open").expect("This Mac opens"), cx.debug_bounds("device-folder").expect("Choose, in its settings"));
        assert!(drawn(cx, "device-folder-line"), "on the Work folder line");
        assert!(choose.top() >= open.top() && choose.bottom() <= open.bottom(), "inside the open settings: {choose:?} in {open:?}");
    }
    /// Devices reads as environments (T3 Code's linked environments): the chosen computer's settings open under its own
    /// row and above the next computer, never in a card of their own further down.
    #[gpui::test]
    fn a_computers_settings_open_under_its_own_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        cx.run_until_parked();
        let find = |cx: &mut VisualTestContext, di: usize| (0..6).find_map(|i| cx.debug_bounds(Box::leak(format!("dev-{di}-sb-{i}").into_boxed_str()))).unwrap_or_else(|| panic!("computer {di} is drawn"));
        let (mini, _studio) = (find(cx, 1), find(cx, 2));
        // Less friction: nothing is open until a row is pressed, and a second press closes it.
        assert!(cx.debug_bounds("dev-open").is_none(), "closed until asked for");
        let press = |cx: &mut VisualTestContext| {
            cx.simulate_click(mini.origin + gpui::point(gpui::px(160.), mini.size.height / 2.), gpui::Modifiers::none());
            cx.run_until_parked();
        };
        press(cx);
        let studio = find(cx, 2);
        let open = cx.debug_bounds("dev-open").expect("a press on Mac mini opens it");
        assert!(open.top() >= mini.bottom() - gpui::px(1.) && open.bottom() <= studio.top() + gpui::px(1.), "under Mac mini, above studio-pc: {open:?} between {mini:?} and {studio:?}");
        for s in ["sb-folders", "sb-agents", "sb-script", "sb-footer"] {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
            assert!(b.top() >= open.top() && b.bottom() <= open.bottom(), "{s} is in the open computer's block");
        }
        press(cx);
        assert!(cx.debug_bounds("dev-open").is_none(), "a second press closes it");
    }

    /// T74 and T75 on a throwaway store with a fake linked computer (a pilot with a device key, no network): Devices
    /// lists This PC with its sandbox and the linked computer with its own, nested; the computer's menu names the chat
    /// it moves ("Run Ship it here"), routes it there, and once it runs there the same item is the way back.
    #[gpui::test]
    fn devices_nest_their_sandboxes_and_run_here_routes_the_chat(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("devices-nest");
        let api = booted.api.clone();
        let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(
            json!({ "id": "studio", "name": "Studio", "agent": "codex", "device": { "key": "k-studio", "name": "Studio Mac" } }),
        )
        .unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        let thread = api.create_thread("Ship it".into(), "codex".into(), None, None, None).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("sandboxes".into()), Chrome::Mac));
        assert!(drawn(cx, "dev-0-sb-0"), "This PC first, with its local sandbox");
        assert!(drawn(cx, "dev-1-sb-1"), "the linked computer with its own sandbox under it");
        assert!(!drawn(cx, "dev-0-sb-1"), "not under This PC");
        assert!(drawn(cx, super::ADD), "one Add in the header");
        assert!(!drawn(cx, "pair-phone") && !drawn(cx, "pair-qr"), "no phone client: no Phone row, no QR tile");
        // Contract change: the row's more button opens a menu (it drew a row of buttons); Run here's handle
        // carries its words.
        click(cx, "device-more-1");
        placed(cx);
        assert!(drawn(cx, "device-screen-1"), "the menu offers Describe screen");
        assert!(drawn(cx, "device-run-1:Run Ship it here"), "the menu names the chat it moves");
        click(cx, "device-run-1:Run Ship it here");
        assert_eq!(api.device_route(thread).map(|t| t.id).as_deref(), Some("studio"), "the routed turn is recorded");
        let said = api.store.lock().unwrap().messages(thread, 0, 50).unwrap();
        assert!(said.iter().any(|m| m.body == "Running on Studio Mac"), "{said:?}");

        // The chat runs there now: the same item is the way back, and it clears the route.
        click(cx, "device-more-1");
        placed(cx);
        assert!(drawn(cx, "device-run-1:Run it on this computer"), "the way back");
        click(cx, "device-run-1:Run it on this computer");
        assert!(api.device_route(thread).is_none(), "the route is cleared");
        let said = api.store.lock().unwrap().messages(thread, 0, 50).unwrap();
        assert!(said.iter().any(|m| m.body == "Running on this computer"), "{said:?}");
    }

    /// 698: a pin to a computer whose Pilot row is gone draws an unpin affordance in a linked computer's menu — the
    /// way back the run path's refuse promises — and clearing it runs the chat here again.
    #[gpui::test]
    fn a_stale_run_pin_offers_the_unpin_in_the_devices_menu(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("devices-stale-pin");
        let api = booted.api.clone();
        let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(
            json!({ "id": "laptop", "name": "Laptop", "agent": "codex", "device": { "key": "k-laptop", "name": "Laptop" } }),
        )
        .unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        let thread = api.create_thread("Ship it".into(), "codex".into(), None, None, None).unwrap();
        // The pin names a device key no Pilot has: the route is Unlinked, and nothing cleared it before.
        api.store.lock().unwrap().set_kv(&format!("run_on:{thread}"), "k-gone").unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        click(cx, "device-more-1");
        placed(cx);
        assert!(drawn(cx, "device-run-1:Unpin this chat (the computer is unlinked)"), "the stale pin offers the way back");
        click(cx, "device-run-1:Unpin this chat (the computer is unlinked)");
        assert!(api.device_route(thread).is_none(), "the pin is cleared");
        let said = api.store.lock().unwrap().messages(thread, 0, 50).unwrap();
        assert!(said.iter().any(|m| m.body == "Running on this computer"), "{said:?}");
    }

    /// Add sandbox, a row's pencil and the setup-script pencil open on the one pop-up shell (CS2; was T77's
    /// kit card with a glyph and a 12 title): the title in the shell's role, the x, the decision row.
    /// Contract change (617 Add sheet): Add sandbox left the header's menu for this computer's open settings.
    #[gpui::test]
    fn the_sandbox_pop_ups_are_on_the_one_shell(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("sandbox-cards");
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        // This computer's menu has its place's settings (it was the row's pencil); its open settings have the
        // setup script's pencil and Add sandbox.
        click(cx, "dev-0-sb-0");
        for open in ["device-edit-0", "setup-script-edit", "add-sandbox"] {
            if open == "device-edit-0" {
                click(cx, "device-more-0");
                placed(cx);
            }
            click(cx, open);
            assert!(cx.update(|_, cx| overlays::is_open(SHEET, cx)), "{open} opens");
            for part in ["sandbox-dialog", "sandbox-title", "sandbox-close", "sandbox-foot", "sandbox-sheet-save", "sandbox-sheet-cancel"] {
                assert!(drawn(cx, part), "{open}: {part}");
            }
            let title = cx.debug_bounds("sandbox-title").expect("the title");
            assert_eq!(f32::from(title.size.height), nova_kit::typeface::line_of(nova_kit::controls::dialog::TITLE), "{open}: the shell's title");
            let (field, save) = (cx.debug_bounds("sandbox-field-0").expect("a field"), cx.debug_bounds("sandbox-sheet-save").expect("save"));
            assert_eq!(f32::from(field.size.height), nova_kit::controls::dialog::FIELD_H, "{open}: the shell's field");
            assert!(save.left() < cx.debug_bounds("sandbox-sheet-cancel").unwrap().left(), "{open}: the decision first");
            click(cx, "sandbox-close");
            assert!(!cx.update(|_, cx| overlays::is_open(SHEET, cx)), "{open} closes on its x");
        }
        // Run setup's question is the kit's confirm: the core's question as its title, Run, and the x.
        cx.update(super::sample_sandbox_setup);
        cx.run_until_parked();
        assert!(cx.update(|_, cx| overlays::is_open(super::ASK, cx)), "the question opens");
        for part in ["sandbox-ask-dialog", "sandbox-ask-title", "sandbox-ask-close", "sandbox-ask-ok"] {
            assert!(drawn(cx, part), "the question: {part}");
        }
    }
}

#[cfg(test)]
mod cloud_tests {
    //! 1044: Add's kinds follow the core; the cloud is a kind only once the core offers it.
    use super::place_kinds as kinds;
    use crate::chat::view::flip_cloud;

    #[test]
    fn add_offers_the_cloud_only_when_the_core_does() {
        flip_cloud(None);
        assert!(kinds().iter().all(|k| k.1 != "cloud"), "the core says coming_soon: {:?}", kinds());
        flip_cloud(Some(true));
        let on = kinds();
        flip_cloud(None);
        assert!(on.contains(&("Cloud", "cloud")), "the core offers it: {on:?}");
    }
}
