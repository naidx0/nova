//! Settings > Pilots, Export team and Import team (docs/TEAM-FILE.md). Export writes this profile's team file; Import
//! reads one, shows the core's plan on a sheet, and imports that same plan on Import. A refused file or export says the
//! core's one sentence under the Pilots head and writes nothing. A file is a stranger's input: nothing it names is run,
//! opened or fetched.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Styled, Window};
use nova_data::sequence_core::teamfile::{FilePilot, Plan};
use nova_data::sequence_core::teammates::Teammate;
use nova_kit::controls::{pill_tag, Button, ButtonKind};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_4, sp_8, sp_12};
use nova_kit::{u, ActiveTheme, Theme};
use std::path::PathBuf;
use std::sync::Arc;

use super::master_detail as md;
use super::state::{ui, update};

pub const TITLE: &str = "Import team";
pub const EXPORT: &str = "Export team";
pub const ROLE: &str = "Role";
pub const JOB: &str = "Job";
pub const RUNS_ON: &str = "Runs on";
pub const ROUTING: &str = "Hand it work when";
pub const INSTRUCTIONS: &str = "Instructions";
pub const DONE_WHEN: &str = "Done when";
pub const RULES: &str = "Rules";
pub const VOICE: &str = "Voice";
pub const SKILLS: &str = "Skills";
pub const ROUTINE: &str = "Routine";
pub const PAUSED_TAG: &str = "Paused";
pub const TOOLS: &str = "Tool list";
/// A Pilot with no tool list comes in with no tool limit, as one made by hand does.
pub const NO_LIST: &str = "Any tool (no list)";
/// A Pilot whose every listed tool was left out comes in with no tool at all, never "no limit".
pub const NO_TOOLS: &str = "No tools";
pub const CHANNELS: &str = "Channels";
pub const EXPORTED: &str = "Team exported";
pub const IMPORTED: &str = "Team imported";
/// The save dialog's name; the team is named for the file.
const SUGGESTED: &str = "Team.nova-team.json";

/// Words from the file, set apart from the app's own.
/// The quotes are the first pair whose closing mark the words do not hold, so the quote never seems to end early. Words
/// that hold all three closing marks (” ’ ») are set in « », and a » inside them then reads as an early close: the
/// words are still whole, only the frame is ambiguous.
pub fn quoted(words: &str) -> String {
    const PAIRS: [(char, char); 3] = [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}'), ('\u{ab}', '\u{bb}')];
    let (open, close) = PAIRS.into_iter().find(|(_, c)| !words.contains(*c)).unwrap_or(PAIRS[2]);
    format!("{open}{words}{close}")
}

/// The team's name as the file gives it, under the sheet's title.
pub fn team_name(name: &str) -> String {
    quoted(name)
}

/// The file's name for a Pilot that comes in under another.
pub fn renamed(from: &str) -> String {
    format!("{} in the file", quoted(from))
}

/// A tool or skill this profile does not have, with the Pilot it was for.
pub fn left_out(name: &str, what: &str) -> String {
    format!("{} comes without {}, which this profile does not have.", quoted(name), quoted(what))
}

/// The effort a Pilot runs at.
pub fn effort(level: &str) -> String {
    format!("{level} effort")
}

/// A routine that runs on an interval.
pub fn every(minutes: u32) -> String {
    match minutes {
        1 => "Every minute".into(),
        n => format!("Every {n} minutes"),
    }
}

/// A routine that wakes on an event (`teammates::ROUTINE_EVENTS`); one this build does not know reads as its word.
pub fn wake(event: &str) -> String {
    match event {
        "app_start" => "When Nova starts".into(),
        "thread_done" => "When a thread finishes".into(),
        other => other.into(),
    }
}

/// The days a routine at a time of day runs (0 is Sunday); none is every day.
pub fn days(weekdays: &[u8]) -> String {
    const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if weekdays.is_empty() {
        return "every day".into();
    }
    weekdays.iter().map(|d| NAMES.get(*d as usize).copied().unwrap_or("?")).collect::<Vec<_>>().join(", ")
}

/// A routine at a time of day, on its days (none is every day).
pub fn at(time: &str, weekdays: &[u8]) -> String {
    if weekdays.is_empty() {
        format!("At {time} every day")
    } else {
        format!("At {time} on {}", days(weekdays))
    }
}

/// How long a reply runs.
pub fn reply_words(n: u32) -> String {
    format!("{n} words a reply")
}

/// Whether it cites, as the Pilot's profile says it.
pub fn cite(on: bool) -> &'static str {
    if on { "Cite sources" } else { "No citations" }
}

/// What it does when something is unclear, as the Pilot's profile says it.
pub fn asks(word: &str) -> String {
    super::real::ASKS.iter().find(|a| a.1 == word).map_or(word.to_string(), |a| a.0.to_string())
}

/// A tool list as the run will have it, as the core reads it: no list, or an empty one, is no limit
/// (`ApprovalHub::set_run_setup_tools` ignores an empty list, and a stored one reads back as none); a list that names
/// only `(no tool)` allows nothing.
pub fn tool_list(tools: Option<&[String]>) -> String {
    use nova_data::sequence_core::approval::NO_TOOL;
    match tools {
        None | Some([]) => NO_LIST.to_string(),
        Some(l) if l.iter().all(|t| t == NO_TOOL) => NO_TOOLS.to_string(),
        Some(l) => l.iter().filter(|t| *t != NO_TOOL).cloned().collect::<Vec<_>>().join(", "),
    }
}

/// The model a Pilot will run on, by name: its own, else its agent's default; none for an agent with no model list
/// (the agent alone is shown, never "Agent default", as on the Pilots rows).
pub fn model_word(agent: &str, own: Option<String>) -> Option<String> {
    own.or_else(|| Some(super::real::default_model(agent).to_string()).filter(|m| m != super::data::AGENT_DEFAULT))
}

/// A channel's Pilots by the names they get.
pub fn channel_line(names: &[&str]) -> String {
    names.join(", ")
}

/// The core's sentence for the last refused file or export, under the Pilots head until the next try.
#[derive(Default)]
struct Said(Option<String>);
impl Global for Said {}

/// One sheet's own state: the plan the core made, which this sheet draws and hands back unchanged on Import, and why
/// Import was refused. Each sheet holds its own, so no other sheet or window can change what it imports.
struct Sheet {
    plan: Plan,
    refused: Option<String>,
}

/// A file dialog is open: Export team and Import team ask for one file at a time. The task waiting for the dialog's
/// answer holds the token, so the wait ends (and the buttons ask again) however it ends: answered, cancelled or dropped.
#[derive(Default)]
struct Asking(std::rc::Weak<()>);
impl Global for Asking {}

fn asking(cx: &App) -> bool {
    cx.try_global::<Asking>().is_some_and(|a| a.0.strong_count() > 0)
}

fn begin_asking(cx: &mut App) -> std::rc::Rc<()> {
    let token = std::rc::Rc::new(());
    cx.set_global(Asking(std::rc::Rc::downgrade(&token)));
    token
}

/// The button a staged file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Export,
    Import,
}

/// A path the next Export team or Import team takes instead of asking (a scripted run of a debug profile), with the
/// button it was staged for. Only the catalog build (scenes, shots, scripted runs) has it.
#[cfg(any(test, feature = "catalog"))]
static PICK: std::sync::Mutex<Option<(Picked, PathBuf)>> = std::sync::Mutex::new(None);

/// The next `button` uses `path` instead of the system's dialog; the other button still asks.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_pick(button: Picked, path: PathBuf) {
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some((button, path));
}

#[cfg(any(test, feature = "catalog"))]
fn take_pick(button: Picked) -> Option<PathBuf> {
    let mut staged = PICK.lock().unwrap_or_else(|e| e.into_inner());
    if staged.as_ref().is_some_and(|(b, _)| *b == button) {
        return staged.take().map(|(_, p)| p);
    }
    None
}

/// The shipped build never stages a file: each button asks.
#[cfg(not(any(test, feature = "catalog")))]
fn take_pick(_: Picked) -> Option<PathBuf> {
    None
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

/// A refused file's sentence belongs to the Pilots page: leaving it clears the sentence.
pub fn leave_unless(on_pilots: bool, cx: &mut App) {
    if !on_pilots && cx.try_global::<Said>().is_some_and(|s| s.0.is_some()) {
        cx.set_global(Said(None));
    }
}

/// The last refusal, in the core's words, never cut.
pub fn said(cx: &App) -> Option<Div> {
    let words = cx.try_global::<Said>().and_then(|s| s.0.clone())?;
    Some(div().debug_selector(|| "team-said".into()).pb(u(sp_4)).child(label(words, Role::SECONDARY, cx.theme().bad_text).w_full().min_w_0().whitespace_normal()))
}

fn export(cx: &mut App) {
    if asking(cx) {
        return;
    }
    let Some((api, home)) = real(cx) else { return };
    let staged = take_pick(Picked::Export);
    let rx = staged.is_none().then(|| (begin_asking(cx), cx.prompt_for_new_path(&home, Some(SUGGESTED))));
    cx.spawn(async move |cx| {
        let path = match (staged, rx) {
            (Some(p), _) => p,
            (None, Some((token, rx))) => {
                let picked = rx.await;
                drop(token);
                match picked {
                    Ok(Ok(Some(p))) => p,
                    _ => return,
                }
            }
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
    if asking(cx) {
        return;
    }
    let Some((api, home)) = real(cx) else { return };
    let staged = take_pick(Picked::Import);
    let rx = staged.is_none().then(|| (begin_asking(cx), cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(TITLE.into()) })));
    cx.spawn(async move |cx| {
        let path = match (staged, rx) {
            (Some(p), _) => p,
            (None, Some((token, rx))) => {
                let picked = rx.await;
                drop(token);
                match picked {
                    Ok(Ok(Some(mut p))) if !p.is_empty() => p.remove(0),
                    _ => return,
                }
            }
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
    let own = std::rc::Rc::new(std::cell::RefCell::new(Sheet { plan, refused: None }));
    let o = crate::pages::modal::overlay_plain(md::DIALOG_W, false, move |_, cx| sheet(&own, cx).into_any_element());
    overlays::open_over(o, window, cx);
}

/// Import: the plan the sheet shows, as the core made it. A profile that changed since gives the core's sentence on
/// the sheet and nothing is written.
fn confirm(own: &std::rc::Rc<std::cell::RefCell<Sheet>>, w: &mut Window, cx: &mut App) {
    let Some((api, home)) = real(cx) else { return };
    let plan = own.borrow().plan.clone();
    match api.team_import(&plan, &home, &nova_kit::platform::me().name) {
        Ok(_) => {
            overlays::close(w, cx);
            update(w, cx, |s| s.reload());
            overlays::toast(Toast::done(IMPORTED), cx);
        }
        Err(e) => {
            own.borrow_mut().refused = Some(e);
            w.refresh();
        }
    }
}

fn sheet(own: &std::rc::Rc<std::cell::RefCell<Sheet>>, cx: &mut App) -> Div {
    let (plan, refused) = {
        let s = own.borrow();
        (s.plan.clone(), s.refused.clone())
    };
    let t = cx.theme().clone();
    let mut body = div().px(u(md::DETAIL_PAD)).pb(u(sp_8)).flex().flex_col().gap(u(sp_12));
    // What differs from the file first: the notes (a default model among them) and each left-out tool or skill.
    let mut notes = div().debug_selector(|| "team-notes".into()).flex().flex_col().gap(u(sp_2));
    for n in plan.notes() {
        notes = notes.child(text(n, t.text2));
    }
    // The left-out tool's Pilot by its name in the file: the line quotes only the file's words (the name it gets, Ana-2,
    // is the app's, and its "“Ana” in the file" caption ties the two).
    for (who, what) in &plan.dropped {
        let in_file = plan.pilots.iter().zip(&plan.file.pilots).find(|(p, _)| &p.name == who).map_or(who.as_str(), |(_, f)| f.name.as_str());
        notes = notes.child(text(left_out(in_file, what), t.text3));
    }
    body = body.child(notes);
    for (i, (p, f)) in plan.pilots.iter().zip(&plan.file.pilots).enumerate() {
        body = body.child(pilot(i, p, f, &t, cx));
    }
    if !plan.channels.is_empty() {
        let mut c = div().flex().flex_col().gap(u(sp_2)).child(label(CHANNELS, Role::CAPTION, t.text3));
        for (k, (name, ids)) in plan.channels.iter().enumerate() {
            let names: Vec<&str> = ids.iter().filter_map(|id| plan.pilots.iter().find(|p| &p.id == id)).map(|p| p.name.as_str()).collect();
            let sel = format!("team-channel-{k}");
            c = c.child(div().flex().flex_col().child(label(name.clone(), Role::NAME, t.text1).w_full().min_w_0().whitespace_normal().debug_selector(move || sel)).child(text(channel_line(&names), t.text2)));
        }
        body = body.child(c);
    }
    if let Some(e) = &refused {
        body = body.child(div().debug_selector(|| "team-sheet-said".into()).child(text(e.clone(), t.bad_text)));
    }
    let acts = vec![
        md::foot_primary("team-import-yes", "Import", refused.is_none(), {
            let own = own.clone();
            move |w, cx| confirm(&own, w, cx)
        }),
        md::foot_button("team-import-no", "Cancel", ButtonKind::Text, overlays::close),
    ];
    let tallest = u(overlays::root_size().1 - sp_8);
    md::dialog("team-sheet", TITLE, Some(team_name(&plan.file.name).into()), "team-sheet-close", div(), body, md::dialog_foot(acts, cx), cx).max_h(tallest)
}

/// Words that wrap and are never cut.
fn text(s: impl Into<gpui::SharedString>, ink: gpui::Hsla) -> Div {
    label(s, Role::BODY, ink).w_full().min_w_0().whitespace_normal()
}

/// One Pilot as it will come in, every field that changes what it does, says or runs on, whole: the name it gets (and
/// the file's, when that is taken), role, job, what it runs on, when to hand it work, instructions, done when, rules,
/// voice, skills, the routine (paused) with when it runs, and its tool list.
fn pilot(i: usize, p: &Teammate, f: &FilePilot, t: &Theme, cx: &App) -> Div {
    let field = |key: &'static str, head: &'static str, extra: Option<AnyElement>, lines: Vec<String>| {
        let sel = format!("team-pilot-{i}-{key}");
        let head = div().flex().items_center().gap(u(sp_4)).child(label(head, Role::CAPTION, t.text3)).children(extra);
        let body = div().flex().flex_col().gap(u(sp_2)).debug_selector(move || sel).children(lines.into_iter().map(|l| text(l, t.text1)));
        div().flex().flex_col().gap(u(sp_2)).child(head).child(body)
    };
    let one = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| vec![s.to_string()]);
    let mut name = div().flex().flex_wrap().items_center().gap_x(u(sp_8)).child(label(p.name.clone(), Role::ITEM_NAME, t.text1).min_w_0().whitespace_normal().debug_selector(move || format!("team-pilot-{i}-name")));
    if p.name != f.name {
        name = name.child(label(renamed(&f.name), Role::CAPTION, t.text3).min_w_0().whitespace_normal().debug_selector(move || format!("team-pilot-{i}-renamed")));
    }
    let c = &p.pilot;
    // The model it will run on by name: its own, else its agent's default (a Pilot moved to a default model among them).
    let runs: Vec<String> = [Some(super::real::agent_name(&p.agent)), model_word(&p.agent, p.model.clone()), p.effort.as_deref().map(effort)].into_iter().flatten().collect();
    let voice: Vec<String> = c
        .voice
        .as_ref()
        .map(|v| [v.reply_words.map(reply_words), v.asks.as_deref().map(asks), v.cite.map(|b| cite(b).to_string()), (!v.tone.is_empty()).then(|| v.tone.join(", "))].into_iter().flatten().collect())
        .unwrap_or_default();
    let routine = p.routine.as_ref().map(|r| {
        let mut when: Vec<String> = [r.every_minutes.map(every), r.on.as_deref().map(wake)].into_iter().flatten().collect();
        if let Some(at) = &r.at {
            when.push(self::at(&at.time, &at.weekdays));
        }
        [vec![r.prompt.clone()], when].concat()
    });
    let tools = tool_list(p.tools.as_deref());
    let filled = |v: Vec<String>| (!v.is_empty()).then_some(v);
    div()
        .debug_selector(move || format!("team-pilot-{i}"))
        .flex()
        .flex_col()
        .gap(u(sp_4))
        .child(name)
        .when(!p.role.trim().is_empty(), |d| d.child(field("role", ROLE, None, vec![p.role.clone()])))
        .when(!p.job.is_empty(), |d| d.child(field("job", JOB, None, vec![p.job.clone()])))
        .child(field("runs", RUNS_ON, None, runs))
        .when_some(one(&p.routing), |d, l| d.child(field("routing", ROUTING, None, l)))
        .when_some(one(&c.instructions), |d, l| d.child(field("instructions", INSTRUCTIONS, None, l)))
        .when_some(one(&c.done_when), |d, l| d.child(field("done", DONE_WHEN, None, l)))
        .when_some(filled(c.rules.clone()), |d, l| d.child(field("rules", RULES, None, l)))
        .when_some(filled(voice), |d, l| d.child(field("voice", VOICE, None, l)))
        .when_some(filled(c.skills.clone()), |d, l| d.child(field("skills", SKILLS, None, l)))
        .when_some(routine, |d, l| d.child(field("routine", ROUTINE, Some(pill_tag(PAUSED_TAG, None, cx).into_any_element()), l)))
        .child(field("tools", TOOLS, None, vec![tools]))
}

#[cfg(any(test, feature = "catalog"))]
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
#[cfg(any(test, feature = "catalog"))]
pub fn open_staged(window: &mut Window, cx: &mut App) {
    match STAGE.with(|s| s.replace(0)) {
        1 => window.defer(cx, |w, cx| {
            if let Some(plan) = sample_plan() {
                show_in(plan, w, cx);
            }
        }),
        2 => cx.set_global(Said(Some(nova_data::sequence_core::teamfile::say::runnable("command")))),
        _ => {}
    }
}

/// The shipped build stages nothing.
#[cfg(not(any(test, feature = "catalog")))]
pub fn open_staged(_: &mut Window, _: &mut App) {}

/// The sample team of three on a profile that has a Scout: Scout comes in as Scout-2, Bo on a default model, and Ana
/// without a connector's tool this profile does not have.
#[cfg(any(test, feature = "catalog"))]
fn sample_plan() -> Option<Plan> {
    use nova_data::sequence_core::teammates::Draft;
    let s = nova_data::sequence_core::Store::memory_db().ok()?;
    s.pilot_create(&Draft { name: "Scout".into(), agent: "claude".into(), ..Default::default() }).ok()?;
    let file = nova_data::sequence_core::teamfile::read(SAMPLE).ok()?;
    s.team_plan(&file, None).ok()
}

#[cfg(any(test, feature = "catalog"))]
const SAMPLE: &str = r#"{"nova_team":1,"name":"Studio","pilots":[
{"name":"Ana","role":"Writer","job":"Drafts the launch notes.","agent":"claude","tools":["Read","mcp__linear__create_issue"]},
{"name":"Bo","job":"Checks every number before it goes out.","agent":"claude","model":"no-such-model"},
{"name":"Scout","job":"Finds what changed.","agent":"claude","instructions":"Read the sources first and cite each one. Say what is new since the last report, what is only rumour, and what you could not check. Keep it to the five changes that matter most to the launch, each in two sentences, and end with the questions you would ask the team.","routine":{"prompt":"Check the news and report what changed.","every_minutes":60,"paused":true}}],
"channels":[{"name":"Launch","pilots":["Ana","Scout"]}]}"#;

#[cfg(test)]
mod tests {
    /// The routine's words read right at their edges: one minute, and a time of day on no named days.
    #[test]
    fn a_routine_reads_right_at_one_minute_and_every_day() {
        assert_eq!(super::every(1), "Every minute");
        assert_eq!(super::every(45), "Every 45 minutes");
        assert_eq!(super::at("07:35", &[]), "At 07:35 every day");
        assert_eq!(super::at("07:35", &[1, 3]), "At 07:35 on Mon, Wed");
    }

    /// The buttons ask again however a dialog's wait ends: a wait that is dropped (its answer never comes) ends the
    /// asking as surely as one that is answered.
    #[gpui::test]
    fn asking_ends_however_the_wait_ends(cx: &mut gpui::TestAppContext) {
        let task = cx.update(|cx| {
            let token = super::begin_asking(cx);
            let never = cx.background_executor().timer(std::time::Duration::from_secs(3600));
            cx.spawn(async move |_| {
                never.await;
                drop(token);
            })
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| super::asking(cx)), "asking while the dialog is open");
        drop(task);
        cx.run_until_parked();
        assert!(!cx.update(|cx| super::asking(cx)), "the wait was dropped: the buttons ask again");
        cx.update(|cx| {
            let token = super::begin_asking(cx);
            drop(token);
            assert!(!super::asking(cx), "answered: the buttons ask again");
        });
    }

    /// "No tools" exactly when the run will have none: the core allows nothing for a list that names only `(no tool)`;
    /// no list, or an empty one, is no limit (the run's setup ignores an empty list).
    #[test]
    fn no_tools_exactly_when_the_run_has_none() {
        use nova_data::sequence_core::approval::NO_TOOL;
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::tool_list(None), super::NO_LIST);
        assert_eq!(super::tool_list(Some(&[])), super::NO_LIST, "an empty list is no limit");
        assert_eq!(super::tool_list(Some(&list(&[NO_TOOL]))), super::NO_TOOLS);
        assert_eq!(super::tool_list(Some(&list(&[NO_TOOL, NO_TOOL]))), super::NO_TOOLS);
        assert_eq!(super::tool_list(Some(&list(&["Read", NO_TOOL]))), "Read", "control: a tool it has is listed");
        assert_eq!(super::tool_list(Some(&list(&["Read", "Grep"]))), "Read, Grep");
    }

    /// The file's words are set apart one way in every sentence: in quotes whose closing mark is not in the words, so a
    /// name holding a quote mark never reads as if the quote ended early.
    #[test]
    fn the_files_words_are_quoted_by_a_mark_they_do_not_hold() {
        assert_eq!(super::quoted("Studio"), "\u{201c}Studio\u{201d}");
        let odd = super::quoted("Al \u{201d}the Ace\u{201d}");
        assert_eq!(odd, "\u{2018}Al \u{201d}the Ace\u{201d}\u{2019}");
        let both = super::quoted("x\u{201d}y\u{2019}z");
        assert!(both.starts_with('\u{ab}') && both.ends_with('\u{bb}'), "{both}");
        // All three closing marks in the words: « », the words whole (the frame is the one ambiguity left).
        assert_eq!(super::quoted("a\u{201d}b\u{2019}c\u{bb}d"), "\u{ab}a\u{201d}b\u{2019}c\u{bb}d\u{bb}");
        assert!(super::left_out("Ana", "Read").starts_with(&super::quoted("Ana")), "the Pilot's name is the file's word too");
        assert!(super::renamed("Scout").starts_with(&super::quoted("Scout")));
        assert!(super::team_name("Studio").contains(&super::quoted("Studio")));
    }

    /// Runs on names the model; an agent with no model list shows the agent alone, never "Agent default".
    #[test]
    fn runs_on_never_says_agent_default() {
        assert_eq!(super::model_word("no-such-agent", None), None);
        assert_eq!(super::model_word("no-such-agent", Some("x-1".into())).as_deref(), Some("x-1"), "control: its own model");
    }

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
