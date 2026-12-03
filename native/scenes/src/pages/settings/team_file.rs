//! Settings > Pilots, Export team and Import team (docs/TEAM-FILE.md). Export writes this profile's team file; Import
//! reads one, shows the core's plan on a sheet, and imports that same plan on Import. A refused file or export says the
//! core's one sentence under the Pilots head and writes nothing. A file is a stranger's input: nothing it names is run,
//! opened or fetched.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Styled, Window};
use nova_data::sequence_core::teamfile::{self, FilePilot, Plan};
use nova_data::sequence_core::teammates::Teammate;
use nova_kit::controls::{pill_tag, Button, ButtonKind};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_4, sp_8, sp_12};
use nova_kit::{u, ActiveTheme, Theme};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::master_detail as md;
use super::state::{ui, update};

pub const TITLE: &str = "Import team";
pub const EXPORT: &str = "Export team";
pub const JOB: &str = "Job";
pub const INSTRUCTIONS: &str = "Instructions";
pub const ROUTINE: &str = "Routine";
pub const PAUSED_TAG: &str = "Paused";
pub const TOOLS: &str = "Tool list";
/// A Pilot with no tool list comes in with no tool limit, as one made by hand does.
pub const NO_LIST: &str = "none";
pub const CHANNELS: &str = "Channels";
pub const EXPORTED: &str = "Team exported";
pub const IMPORTED: &str = "Team imported";
/// The save dialog's name; the team is named for the file.
const SUGGESTED: &str = "Team.nova-team.json";

/// The file's name for a Pilot that comes in under another.
pub fn renamed(from: &str) -> String {
    format!("{from} in the file")
}

/// A tool or skill this profile does not have, with the Pilot it was for.
pub fn left_out(pilot: &str, what: &str) -> String {
    format!("{pilot}: {what}")
}

/// A channel's Pilots by the names they get.
pub fn channel_line(names: &[&str]) -> String {
    names.join(", ")
}

/// The core's sentence for the last refused file or export, under the Pilots head until the next try.
#[derive(Default)]
struct Said(Option<String>);
impl Global for Said {}

/// The open sheet: the plan the core made, handed back unchanged on Import, and why Import was refused.
#[derive(Default)]
struct Open(Option<(Plan, Option<String>)>);
impl Global for Open {}

/// A path the next Export team or Import team takes instead of asking (a scripted run of a debug profile).
static PICK: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The next Export team or Import team uses `path` instead of the system's dialog.
pub fn stage_pick(path: PathBuf) {
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
}

fn take_pick() -> Option<PathBuf> {
    PICK.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn real(cx: &mut App) -> Option<(Arc<nova_data::Api>, PathBuf)> {
    ui(cx).real.as_ref().map(|r| (r.api.clone(), r.home.clone()))
}

fn say(words: Option<String>, cx: &mut App) {
    cx.set_global(Said(words));
    cx.refresh_windows();
}

/// Export team and Import team, beside New Pilot; Export only when there is a Pilot to export.
pub fn buttons(any: bool) -> Vec<AnyElement> {
    let mut v = vec![];
    if any {
        let b = Button::setting("export-team", EXPORT, ButtonKind::Secondary).on_click(|_, _, cx| export(cx));
        v.push(div().debug_selector(|| "export-team".into()).child(b).into_any_element());
    }
    let b = Button::setting("import-team", TITLE, ButtonKind::Secondary).on_click(|_, _, cx| import(cx));
    v.push(div().debug_selector(|| "import-team".into()).child(b).into_any_element());
    v
}

/// The last refusal, in the core's words, never cut.
pub fn said(cx: &App) -> Option<Div> {
    let words = cx.try_global::<Said>().and_then(|s| s.0.clone())?;
    Some(div().debug_selector(|| "team-said".into()).pb(u(sp_4)).child(label(words, Role::SECONDARY, cx.theme().bad_text).w_full().min_w_0().whitespace_normal()))
}

fn export(cx: &mut App) {
    let Some((api, home)) = real(cx) else { return };
    let staged = take_pick();
    let rx = staged.is_none().then(|| cx.prompt_for_new_path(&home, Some(SUGGESTED)));
    cx.spawn(async move |cx| {
        let path = match (staged, rx) {
            (Some(p), _) => p,
            (None, Some(rx)) => match rx.await {
                Ok(Ok(Some(p))) => p,
                _ => return,
            },
            (None, None) => return,
        };
        let done = api.team_export(&path, &home);
        cx.update(|cx| match done {
            Ok(()) => {
                say(None, cx);
                overlays::toast(Toast::done(EXPORTED), cx);
            }
            Err(e) => say(Some(e), cx),
        });
    })
    .detach();
}

fn import(cx: &mut App) {
    let Some((api, home)) = real(cx) else { return };
    let staged = take_pick();
    let rx = staged.is_none().then(|| cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(TITLE.into()) }));
    cx.spawn(async move |cx| {
        let path = match (staged, rx) {
            (Some(p), _) => p,
            (None, Some(rx)) => match rx.await {
                Ok(Ok(Some(mut p))) if !p.is_empty() => p.remove(0),
                _ => return,
            },
            (None, None) => return,
        };
        let plan = api.team_plan(&path, &home);
        cx.update(|cx| match plan {
            Ok(plan) => {
                say(None, cx);
                show(plan, cx);
            }
            Err(e) => say(Some(e), cx),
        });
    })
    .detach();
}

/// Opens the sheet on `plan` over the settings sheet, in the window in front.
fn show(plan: Plan, cx: &mut App) {
    let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
    let _ = w.update(cx, |_, w, cx| show_in(plan, w, cx));
}

fn show_in(plan: Plan, window: &mut Window, cx: &mut App) {
    cx.set_global(Open(Some((plan, None))));
    let o = crate::pages::modal::overlay_plain(md::DIALOG_W, false, |w, cx| sheet(w, cx).into_any_element());
    overlays::open_over(o.on_close(|_, cx| cx.set_global(Open(None))), window, cx);
}

/// Import: the plan the sheet shows, as the core made it. A profile that changed since gives the core's sentence on
/// the sheet and nothing is written.
fn confirm(w: &mut Window, cx: &mut App) {
    let Some((api, home)) = real(cx) else { return };
    let Some(plan) = cx.try_global::<Open>().and_then(|o| o.0.as_ref()).map(|(p, _)| p.clone()) else { return };
    match api.team_import(&plan, &home, &nova_kit::platform::me().name) {
        Ok(_) => {
            overlays::close(w, cx);
            update(w, cx, |s| s.reload());
            overlays::toast(Toast::done(IMPORTED), cx);
        }
        Err(e) => {
            if let Some((_, said)) = cx.global_mut::<Open>().0.as_mut() {
                *said = Some(e);
            }
            w.refresh();
        }
    }
}

fn sheet(_window: &mut Window, cx: &mut App) -> Div {
    let Some((plan, refused)) = cx.try_global::<Open>().and_then(|o| o.0.clone()) else { return div() };
    let t = cx.theme().clone();
    let mut body = div().px(u(md::DETAIL_PAD)).pb(u(sp_8)).flex().flex_col().gap(u(sp_12));
    for (i, (p, f)) in plan.pilots.iter().zip(&plan.file.pilots).enumerate() {
        body = body.child(pilot(i, p, f, &t, cx));
    }
    if !plan.channels.is_empty() {
        let mut c = div().flex().flex_col().gap(u(sp_2)).child(label(CHANNELS, Role::CAPTION, t.text3));
        for (name, ids) in &plan.channels {
            let names: Vec<&str> = ids.iter().filter_map(|id| plan.pilots.iter().find(|p| &p.id == id)).map(|p| p.name.as_str()).collect();
            c = c.child(div().flex().flex_wrap().gap_x(u(sp_8)).child(label(name.clone(), Role::NAME, t.text1)).child(text(channel_line(&names), t.text2)));
        }
        body = body.child(c);
    }
    let mut notes = div().debug_selector(|| "team-notes".into()).flex().flex_col().gap(u(sp_2));
    for n in plan.notes() {
        notes = notes.child(text(n, t.text2));
    }
    for (who, what) in &plan.dropped {
        notes = notes.child(text(left_out(who, what), t.text3));
    }
    body = body.child(notes);
    if let Some(e) = &refused {
        body = body.child(div().debug_selector(|| "team-sheet-said".into()).child(text(e.clone(), t.bad_text)));
    }
    let acts = vec![
        md::foot_primary("team-import-yes", "Import", refused.is_none(), confirm),
        md::foot_button("team-import-no", "Cancel", ButtonKind::Text, overlays::close),
    ];
    let tallest = u(overlays::root_size().1 - sp_8);
    md::dialog("team-sheet", TITLE, Some(plan.file.name.clone().into()), "team-sheet-close", div(), body, md::dialog_foot(acts, cx), cx).max_h(tallest)
}

/// Words that wrap and are never cut.
fn text(s: impl Into<gpui::SharedString>, ink: gpui::Hsla) -> Div {
    label(s, Role::BODY, ink).w_full().min_w_0().whitespace_normal()
}

/// One Pilot as it will come in: the name it gets (and the file's, when that is taken), its job, instructions and
/// routine whole, the routine paused, and its tool list.
fn pilot(i: usize, p: &Teammate, f: &FilePilot, t: &Theme, cx: &App) -> Div {
    let field = |key: &'static str, head: &'static str, extra: Option<AnyElement>, words: String| {
        let sel = format!("team-pilot-{i}-{key}");
        let head = div().flex().items_center().gap(u(sp_4)).child(label(head, Role::CAPTION, t.text3)).children(extra);
        div().flex().flex_col().gap(u(sp_2)).child(head).child(text(words, t.text1).debug_selector(move || sel))
    };
    let mut name = div().flex().flex_wrap().items_center().gap_x(u(sp_8)).child(label(p.name.clone(), Role::ITEM_NAME, t.text1).debug_selector(move || format!("team-pilot-{i}-name")));
    if p.name != f.name {
        name = name.child(label(renamed(&f.name), Role::CAPTION, t.text3));
    }
    let tools = p.tools.as_ref().map_or(NO_LIST.to_string(), |l| l.join(", "));
    div()
        .debug_selector(move || format!("team-pilot-{i}"))
        .flex()
        .flex_col()
        .gap(u(sp_4))
        .child(name)
        .when(!p.job.is_empty(), |d| d.child(field("job", JOB, None, p.job.clone())))
        .when_some(p.pilot.instructions.clone(), |d, s| d.child(field("instructions", INSTRUCTIONS, None, s)))
        .when_some(p.routine.as_ref(), |d, r| d.child(field("routine", ROUTINE, Some(pill_tag(PAUSED_TAG, None, cx).into_any_element()), r.prompt.clone())))
        .child(field("tools", TOOLS, None, tools))
}

thread_local! {
    /// Scenes: what the Pilots page opens once drawn: 1 the sheet on the sample team, 2 a refused file's sentence.
    static STAGE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Scenes: the sheet open on the sample team of three.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_sheet() {
    STAGE.with(|s| s.set(1));
}

/// Scenes: the Pilots page after a file with a `command` field.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_refused() {
    STAGE.with(|s| s.set(2));
}

/// Scenes: opens what was staged, once (the Pilots page calls it with its window).
pub fn open_staged(window: &mut Window, cx: &mut App) {
    match STAGE.with(|s| s.replace(0)) {
        1 => window.defer(cx, |w, cx| {
            if let Some(plan) = sample_plan() {
                show_in(plan, w, cx);
            }
        }),
        2 => cx.set_global(Said(Some(teamfile::say::runnable("command")))),
        _ => {}
    }
}

/// The sample team of three on a profile that has a Scout: Scout comes in as Scout-2, Bo on a default model, and Ana
/// without a connector's tool this profile does not have.
fn sample_plan() -> Option<Plan> {
    use nova_data::sequence_core::teammates::Draft;
    let s = nova_data::sequence_core::Store::memory_db().ok()?;
    s.pilot_create(&Draft { name: "Scout".into(), agent: "claude".into(), ..Default::default() }).ok()?;
    let file = teamfile::read(SAMPLE).ok()?;
    s.team_plan(&file, None).ok()
}

const SAMPLE: &str = r#"{"nova_team":1,"name":"Studio","pilots":[
{"name":"Ana","role":"Writer","job":"Drafts the launch notes.","agent":"claude","tools":["Read","mcp__linear__create_issue"]},
{"name":"Bo","job":"Checks every number before it goes out.","agent":"claude","model":"no-such-model"},
{"name":"Scout","job":"Finds what changed.","agent":"claude","instructions":"Read the sources first and cite each one. Say what is new since the last report, what is only rumour, and what you could not check. Keep it to the five changes that matter most to the launch, each in two sentences, and end with the questions you would ask the team.","routine":{"prompt":"Check the news and report what changed.","every_minutes":60,"paused":true}}],
"channels":[{"name":"Launch","pilots":["Ana","Scout"]}]}"#;

#[cfg(test)]
mod tests {
    /// The scenes' sample is the team the sheet's shots promise: a rename, a default model and a left-out tool.
    #[test]
    fn the_sample_team_has_a_rename_a_default_model_and_a_left_out_tool() {
        let plan = super::sample_plan().expect("the sample plans");
        let names: Vec<&str> = plan.pilots.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Ana", "Bo", "Scout-2"]);
        assert_eq!(plan.defaulted, ["Bo"]);
        assert_eq!(plan.dropped, [("Ana".to_string(), "mcp__linear__create_issue".to_string())]);
    }
}
