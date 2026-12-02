//! R5: a Pilot's Details pane (reason-ref 05), toggled from the DM header and drawn beside the conversation. Its face
//! and its name, then one block of what it runs on (model, autonomy, computer), its sub-agents, and its routines with
//! New routine. Owner, Nov 20 2026 ("don't be scared to open the details of the Pilots bigger ... more spacing between
//! the buttons and words, clearer view ... removing the clutter"): the pane is wider and airier, the block of settings
//! reads as label and value, and the head's "Details" line and the Computer block are gone.

use gpui::prelude::FluentBuilder;
use gpui::StatefulInteractiveElement;
use gpui::{div, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_kit::controls::card::{title_detail, TWO_LINE_ROW_H};
use nova_kit::controls::{Button, ButtonKind, Toggle};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_1, sp_2, sp_3, sp_4, sp_6, sp_8, sp_10, sp_12};
use nova_kit::{u, ActiveTheme};
use nova_shell::SessionStatus;

use super::sessions;

/// The Autonomy row's menu.
pub const AUTONOMY_MENU: &str = "dm-autonomy-menu";
use super::view::ThreadView;
use crate::pages::automations::data::{Automation, RunStatus, Runner};

/// The pane's width beside the conversation: 380 (300 until Nov 20 2026, when the owner asked for it bigger).
pub const PANE_W: f32 = 380.0;
/// The pane head's face, centred over the name: 56 (44 until Nov 20 2026).
pub const MARK: f32 = 56.0;
/// Each row's height: 48 (44 until Nov 20 2026).
pub const ROW_H: f32 = 48.0;
/// BRAND.md 16: the Pilot's name in Details is plain title text that edits on click, a 40 target around the 26 / 28
/// display name.
pub const NAME_H: f32 = 40.0;
/// The name's field while it is renamed in place: as wide as the pane's block leaves a long name room.
pub const NAME_FIELD_W: f32 = 280.0;
/// A two-line row (a sub-agent, a routine): 60 high (56 until Nov 20 2026; owner, Nov 17: "the spacing is very narrow").
pub const LOOP_H: f32 = TWO_LINE_ROW_H + 12.0;
const RUN_DOTS: usize = 5;
/// R10h (review 10, Nov 20 2026: "only shows like three routines at a time ... and then you can expand"): the routines
/// Details lists before its Show all row.
pub const LOOPS_SHOWN: usize = 3;
/// The face that leads a sub-agent row: 24 (20 until Nov 20 2026).
pub const SESSION_FACE: f32 = 24.0;
/// Owner, Nov 20 2026 ("more spacing between the buttons and words"): a row's content stands 16 in from its block's
/// edges (12 before) with 12 between its face, its words and its control (8 before); the blocks stand 24 apart (16
/// before), each 8 under its title (6 before), in a pane inset 20 each side (16 before).
pub const ROW_PAD: f32 = sp_8;
pub const ROW_GAP: f32 = sp_6;
pub const SECTION_GAP: f32 = sp_12;
pub const TITLE_GAP: f32 = sp_4;
pub const PANE_PAD: f32 = sp_10;

/// The block's name. Nov 25 walk: "Sub-agents" became "Sub-threads", and the block lists the threads the Pilot
/// opened (its child threads in the store, with the sessions it started), each row opening its thread. It was
/// "Sessions" (review 8, Nov 20), then "Sub-agents".
pub const SUBAGENTS: &str = "Sub-threads";

/// A sub-thread row's line under its title: its state in words (the doer's face leads the row, so the name is not
/// repeated), and the face's selector part.
pub fn session_line(status: Option<SessionStatus>) -> (&'static str, &'static str) {
    (status.map_or("Done", |s| s.word()), "sub")
}

/// A Sub-threads row's words: its state in the one word the sidebar and the sub-thread's own top right use.
/// Its live step stays in the thread itself (lane RB's walk: a running row read "Ran" while the sidebar said Working).
pub fn row_words(status: Option<SessionStatus>, _step: Option<SharedString>) -> SharedString {
    session_line(status).0.into()
}
const RUN_DOT: f32 = 6.0;

/// One loop the Pilot runs: what its row reads, and the stored automation its toggle writes (`None` in samples).
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub id: SharedString,
    pub name: SharedString,
    /// When it runs, as the automations list says it ("Every 30 minutes", "Weekdays 8:00 AM"): the row reads like
    /// an automation in T3 Code's panel (owner, Nov 17), not a bare switch.
    pub every: SharedString,
    pub enabled: bool,
    /// Its latest runs, oldest first, at most [`RUN_DOTS`].
    pub runs: Vec<RunStatus>,
    pub last: SharedString,
    pub stored: Option<Automation>,
}

impl Loop {
    pub fn of(a: &Automation) -> Self {
        let mut runs: Vec<RunStatus> = a.runs.iter().take(RUN_DOTS).map(|r| r.status).collect();
        runs.reverse();
        Self { id: a.id.clone().into(), name: a.name.clone().into(), every: a.trigger.summary().into(), enabled: a.enabled, runs, last: last_words(a).into(), stored: Some(a.clone()) }
    }
}

/// A loop's last-run line: "Succeeded 50m ago", "Failed 3d ago", "Running now", "Paused", or "Not run yet".
pub fn last_words(a: &Automation) -> String {
    match a.runs.first() {
        _ if !a.enabled => "Paused".into(),
        None => "Not run yet".into(),
        Some(r) if r.status == RunStatus::Running => "Running now".into(),
        Some(r) => format!("{} {}", if r.status == RunStatus::Failed { "Failed" } else { "Succeeded" }, r.when.trim_start_matches("Today ")),
    }
}

/// The icon a session's state wears in the Details pane (owner, Nov 17 walk: an icon for working or needs you, not
/// words alone) and its ink. Needs you is the exclamation in its words' ink (owner, Nov 30 walk r6: the hand "just
/// doesn't fit"), and Failed the circle with an x so the two never read alike.
pub fn state_glyph(st: Option<SessionStatus>, t: &nova_kit::Theme) -> (&'static str, gpui::Hsla) {
    match st {
        // BRAND 8 and 14: no colour on a state; the one that waits for the person wears the needs-you glyph.
        Some(SessionStatus::Working) => ("spinner", t.text3),
        Some(SessionStatus::NeedsYou) => (nova_kit::icons::NEEDS_YOU, t.text2),
        Some(SessionStatus::PrReady) => ("git-pull-request", t.text3),
        Some(SessionStatus::Merged) => ("check", t.text3),
        Some(SessionStatus::Failed) => (nova_kit::icons::FAILED, t.text3),
        Some(SessionStatus::Stopped) => ("pause", t.text3),
        None => ("check", t.text3),
    }
}

/// A loop's last run as an icon and the words that stay: "Succeeded 50m ago" is a check and "50m ago".
pub fn last_run(last: &str) -> (&'static str, &str) {
    if let Some(rest) = last.strip_prefix("Succeeded ") {
        ("check", rest)
    } else if let Some(rest) = last.strip_prefix("Failed ") {
        (nova_kit::icons::FAILED, rest)
    } else if last == "Paused" {
        ("pause", "Paused")
    } else if last == "Running now" {
        ("spinner", "Running now")
    } else {
        ("clock", last)
    }
}

/// The automations Pilot `id` runs, from all the person's automations.
pub fn loops_of(items: &[Automation], id: &str) -> Vec<Loop> {
    items.iter().filter(|a| matches!(&a.runner, Runner::Mate(m) if m.id.as_ref() == id)).map(Loop::of).collect()
}

/// The sample Pilot's two loops (scenes and tests without a store).
pub fn sample() -> Vec<Loop> {
    use RunStatus::*;
    let l = |id: &str, name: &str, every: &str, enabled: bool, runs: Vec<RunStatus>, last: &str| Loop {
        id: id.to_string().into(),
        name: name.to_string().into(),
        every: every.to_string().into(),
        enabled,
        runs,
        last: last.to_string().into(),
        stored: None,
    };
    vec![
        l("brief", "Prepare the morning brief", "Weekdays 8:00 AM", true, vec![Passed, Passed, Failed, Passed, Passed], "Succeeded 50m ago"),
        l("triage", "Triage new issues", "Every 30 minutes", false, vec![Passed, Failed], "Paused"),
    ]
}

/// The loops the pane lists for the open DM: the store's when the app has one, else the sample's.
pub fn load(v: &ThreadView, cx: &App) -> Vec<Loop> {
    let Some(b) = crate::pages::home::backend::back(cx) else { return sample() };
    let Some(id) = v.model.real.as_ref().and_then(|r| r.teammate.clone()) else { return Vec::new() };
    crate::pages::automations::real::load(&b).map(|l| loops_of(&l.items, &id)).unwrap_or_default()
}

/// The threads the open Pilot started: its child threads in the store (archived ones and a group chat's member runs
/// stay out), one row each with the Pilot's face, the thread's title and its state. The sample has none.
pub fn subthreads(v: &ThreadView, cx: &App) -> Vec<sessions::Row> {
    let Some(b) = crate::pages::home::backend::back(cx) else { return Vec::new() };
    let Some((m, _, _)) = v.model.pilot.clone() else { return Vec::new() };
    let Some(parent) = v.model.real.as_ref().and_then(|r| r.thread_id) else { return Vec::new() };
    let mut kids: Vec<_> = super::real::ui_read(&b.api, |s| s.threads().unwrap_or_default())
        .into_iter()
        .filter(|t| t.parent_id == Some(parent) && !t.archived && t.kind != "member")
        .collect();
    nova_data::sequence_core::sort::by_key(&mut kids, |t| (std::cmp::Reverse(t.updated_at), t.id));
    let base = v.model.items.len();
    kids.into_iter()
        .enumerate()
        .map(|(i, t)| sessions::Row {
            ix: base + i,
            who: m,
            title: t.title.into(),
            status: SessionStatus::from_thread(&t.status, false),
            files: None,
            thread: Some(t.id),
            on: None,
            since: None,
        })
        .collect()
}

/// A block under its title; the title stands on the rows' inset, so it lines up with the words under it. The title is
/// Reason's Details head ("Computer", "Loops": 14 / 420 in its ink at 40%, measured on its live app; it was 12 / 400 in
/// the third text).
pub(super) fn section(title: &'static str, body: impl IntoElement, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let sel = format!("details-head:{title}");
    div().flex().flex_col().gap(u(TITLE_GAP)).child(label(title, Role::PANEL_HEAD, nova_kit::typeface::head_ink(t)).debug_selector(move || sel).px(u(ROW_PAD))).child(body)
}

/// A row of the settings block: what it is on the left, its value on the right (owner, Nov 20 2026: "clearer view").
fn setting(name: &'static str, value: impl IntoElement, cx: &App) -> [AnyElement; 2] {
    let t = cx.theme();
    [label(name, Role::SECONDARY, t.text1).flex_none().into_any_element(), div().flex_1().min_w_0().flex().items_center().justify_end().gap(u(sp_4)).child(value).into_any_element()]
}

/// Good Company's Details rows: one grey block with 16 corners, no edge and no shadow; a hairline parts its rows.
pub const GROUP_RADIUS: f32 = 16.0;
pub(super) fn group(cx: &App) -> gpui::Div {
    div().flex().flex_col().rounded(u(GROUP_RADIUS)).bg(cx.theme().fill).overflow_hidden()
}

/// A row's corners where it meets its group's (W2, Max's walkthrough, Nov 21 2026: the Board row's hover turned the
/// group's corner sharp). GPUI clips a child to a rectangle, so a row that washes on hover rounds its own outer corners.
pub(super) fn group_corners<E: Styled>(d: E, first: bool, last: bool) -> E {
    let r = u(GROUP_RADIUS);
    let d = if first { d.rounded_t(r) } else { d };
    if last {
        d.rounded_b(r)
    } else {
        d
    }
}

pub(super) fn row(sel: String, first: bool, cx: &App) -> gpui::Div {
    let sel: &'static str = sel.leak();
    let t = cx.theme();
    div().debug_selector(move || sel.into()).flex().items_center().gap(u(ROW_GAP)).px(u(ROW_PAD)).when(!first, |d| d.border_t(nova_kit::units::hair(0.5)).border_color(t.hairline))
}

/// The pane, or `None` while the DM has no Pilot.
pub fn pane(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<super::side::Pane> {
    let body = body(v, view, window, cx)?;
    let host = view.clone();
    let head = super::side::head("info", "Details".into(), None, vec![], "details-close", move |_, cx| host.update(cx, |v, cx| v.close_details(cx)), window, cx);
    Some(super::side::Pane { head, body })
}

fn body(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let t = cx.theme().clone();
    let Some((m, state, _)) = v.model.pilot.clone() else { return room_pane(v, view, window, cx).or_else(|| plain_pane(v, view, window, cx)) };
    let (name, loops) = (v.model.name.clone(), v.details_loops.clone());
    // The sessions the Pilot started, then the threads it opened that are not one of them.
    let mut rows = sessions::rows(&v.model.items);
    let seen: Vec<Option<i64>> = rows.iter().map(|r| r.thread).collect();
    rows.extend(v.details_subthreads.iter().filter(|r| !seen.contains(&r.thread)).cloned());
    // A sub-thread at work shows its state and last step as they come (`thread://child`).
    for r in rows.iter_mut() {
        if let Some((state, _)) = r.thread.and_then(|t| v.details_live.get(&t)) {
            r.status = Some(*state);
        }
    }
    // The Pilot's own schedule leads the Routines block; the routines it runs follow.
    let wake = v.details_wake.as_ref().map(|w| super::wake::wake_row(w, view, window, cx));
    let lead = usize::from(wake.is_some());

    // BRAND.md 10: pressing the Pilot's face changes its look; pressing its name renames it. The face is the pane's
    // head at 56 (BRAND, Details pane) and the name is plain title text under it.
    let (look, renamer, slot, problem) = (view.clone(), view.clone(), super::dm::title_slot(view, window, cx), super::dm::rename_problem(view, window, cx));
    let face = div()
        .id("details-face")
        .debug_selector(|| "details-face".into())
        .cursor_pointer()
        .on_click(move |_, window, cx| super::dm::change_look(&look, window, cx))
        .child(super::items::head_face("details-face", m, state, MARK, window, cx));
    // The name is pressed and becomes the field right here: Enter saves it, Esc leaves, and a name the core refuses
    // stays in the field with its reason under it (Max, Nov 25 walk: "nothing there I can touch"). At rest it is plain
    // title text, no grey pill or pencil (the grey pill read heavy); the hover grey says it can be pressed.
    let editing = slot.read(cx).clone();
    let (start_slot, start_problem) = (slot.clone(), problem.clone());
    let name_pill = name_title("details-name", name.clone(), editing, move |window, cx| super::dm::start_rename(&renamer, start_slot.clone(), start_problem.clone(), window, cx), &t);
    let said = problem.read(cx).clone().filter(|_| slot.read(cx).is_some()).map(|e| label(e, Role::SECONDARY, t.bad).debug_selector(|| "details-name-problem".into()).max_w(u(NAME_FIELD_W)).text_center().whitespace_normal());
    // Owner, Nov 20 2026 (less clutter): the face and the name, nothing under them; a quiet "Details" line said what
    // the pane is.
    // Under the face and name, its two tabs (after Grok's Activity and Library): Details, then the Library.
    let tv = view.clone();
    let tabs = div().debug_selector(|| "details-tabs".into()).child(
        nova_kit::controls::Segmented::view("details-tabs", super::library::TABS, v.details_tab).on_change(move |i, _, cx| tv.update(cx, |v, cx| v.details_show(i, cx))),
    );
    let head = div().flex().flex_col().items_center().gap(u(sp_4)).pt(u(sp_12)).child(face).child(name_pill).children(said).child(div().pt(u(sp_4)).child(tabs));
    if v.details_tab == 1 {
        let library = super::library::body(v, view, window, cx);
        return Some(
            div()
                .id("details-pane")
                .debug_selector(|| "details-pane".into())
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&v.details_scroll)
                .child(div().flex().flex_col().gap(u(SECTION_GAP)).px(u(PANE_PAD)).child(head).child(library))
                .into_any_element(),
        );
    }

    // BRAND.md 8 and 10: the model it runs on and its autonomy live here, one press away, not in the top bar. Each row
    // opens one short menu in place; the autonomy menu's last row opens the rest of the Pilot's settings.
    let runs = super::dm::runs_on(&v.model);
    let shown = runs.shown();
    let clean_model: SharedString = shown.strip_suffix(super::dm::DEFAULT_TAIL).map(|s| s.to_string().into()).unwrap_or_else(|| shown.clone());
    let model_level: Option<SharedString> = super::dm::thread_level(v, cx).map(|l| l.label);
    let model_logo = nova_kit::logos::key(&runs.id)
        .and_then(|k| super::strip::runner_logo_at(k, super::strip::ROW_LOGO, &t))
        .unwrap_or_else(|| match nova_kit::catalog::Provider::parse(&runs.id) {
            Some(p) => nova_kit::catalog::provider_icon(p, super::strip::ROW_LOGO, &t).into_any_element(),
            // A model whose provider has no logo draws its monogram, never a default glyph.
            None => nova_kit::controls::avatar(nova_kit::marks::initials(&runs.id), super::strip::ROW_LOGO, nova_kit::theme::avatar::UNKNOWN).into_any_element(),
        });
    let model_slot = nova_kit::overlays::AnchorSlot::new();
    let (at, mv) = (model_slot.clone(), view.clone());
    let model_row = row("dm-model".into(), true, cx)
        .id("dm-model")
        .relative()
        .h(u(ROW_H))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            let Some(rect) = at.rect(cx) else { return };
            let (current, on_pick, hooks) = super::dm::model_picker(&mv, cx);
            let placement = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::End).gap(6.);
            crate::pages::foundations::model_menu::open_with(rect, placement, &current, on_pick, hooks, None, window, cx);
        })
        .children(setting(
            "Model",
            div()
                .flex()
                .items_center()
                .min_w_0()
                .child(div().flex_none().debug_selector(|| "dm-model-logo".into()).child(model_logo))
                .child(label(clean_model, Role::CONTROL, t.text2).debug_selector(|| "dm-model-label".into()).ml(u(super::strip::ROW_LOGO_GAP)).min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden())
                .children(model_level.map(|lvl| label(lvl, Role::CONTROL, t.text3).debug_selector(|| "dm-model-level".into()).flex_none().whitespace_nowrap().ml(u(super::strip::ROW_LEVEL_GAP))))
                .child(div().flex_none().ml(u(super::strip::ROW_CHEVRON_GAP)).child(nova_kit::icons::icon("chevron-down", super::strip::ROW_CHEVRON, t.text3))),
            cx,
        ))
        .child(model_slot.probe());
    let (sv, autonomy_slot) = (view.clone(), nova_kit::overlays::AnchorSlot::new());
    let at_autonomy = autonomy_slot.clone();
    let autonomy = super::dm::AUTONOMY.get(v.prefs.permission).copied().unwrap_or(super::dm::AUTONOMY[0]);
    let settings_row = row("dm-settings".into(), false, cx)
        .id("dm-settings")
        .relative()
        .h(u(ROW_H))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            if nova_kit::overlays::is_open(AUTONOMY_MENU, cx) {
                nova_kit::overlays::close(window, cx);
                return;
            }
            let Some(rect) = at_autonomy.rect(cx) else { return };
            let entries = super::dm::autonomy_entries(&sv, cx);
            nova_kit::overlays::open_menu(AUTONOMY_MENU, rect, nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::End).gap(6.), 240.0, entries, None, None, window, cx);
        })
        .children(setting("Autonomy", div().flex().items_center().gap(u(sp_4)).child(label(autonomy, Role::SECONDARY, t.text2).whitespace_nowrap()).child(nova_kit::icons::icon("chevron-right", 12., t.text3)), cx))
        .child(autonomy_slot.probe());
    // Owner, Nov 20 2026 (less clutter): the computer is the block's third row, not a block of its own, and says only
    // where; its sub-agents say what they are doing.
    // Fable decision, Nov 23: the row is live, the thread's real pin, and opens the same menu as the strip's computer.
    let place = v.place_for(view.downgrade());
    let where_: SharedString = place.name.clone().unwrap_or_else(|| super::run_on::here().into());
    let (pslot, popen) = (place.slot.clone(), place.open.clone());
    let computer = row("details-computer".into(), false, cx)
        .id("details-computer")
        .relative()
        .h(u(ROW_H))
        .cursor_pointer()
        .on_click(move |_, w, cx| {
            if let Some(r) = pslot.rect(cx) {
                popen(r, w, cx)
            }
        })
        .children(setting(
            "Computer",
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(label(where_, Role::SECONDARY, t.text2).whitespace_nowrap().debug_selector(|| "details-computer-name".into()))
                .child(nova_kit::icons::icon("chevron-down", 12., t.text3)),
            cx,
        ))
        .child(place.slot.probe());
    // What the Pilot remembers is one press away: Memory, Home's view of the person's and the workspace's notes.
    let memory = row("details-memory".into(), false, cx)
        .id("details-memory")
        .h(u(ROW_H))
        .cursor_pointer()
        .on_click(|_, window, cx| crate::pages::settings::navigate(nova_shell::sidebar::memory(), window, cx))
        .children(setting("Memory", nova_kit::icons::icon("chevron-right", 12., t.text3), cx));
    let model = group(cx).debug_selector(|| "details-model".into()).child(model_row).child(settings_row).child(computer).child(memory);
    // docs/sidebar-clean-plan.md slice 2: the Pilot's tickets open on the board beside its DM.
    let bv = view.clone();
    let board = group(cx).child(
        group_corners(row("details-board".into(), true, cx), true, true)
            .id("details-board")
            .h(u(ROW_H))
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .on_click(move |_, window, cx| bv.update(cx, |v, cx| v.open_board(window, cx)))
            .child(nova_kit::icons::icon("mission-control", 16., t.text2))
            .child(label("Board", Role::SECONDARY, t.text1).flex_1()),
    );

    // Delete: the last block, after one confirm (the sidebar menu's own). Never a double-click.
    let (gone_key, gone_name) = (
        v.model.real.as_ref().and_then(|r| r.teammate.clone()).unwrap_or_else(|| v.model.name.to_string()),
        v.model.name.clone(),
    );
    let remove = group(cx).child(
        group_corners(row("details-delete".into(), true, cx), true, true)
            .id("details-delete")
            .h(u(ROW_H))
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .on_click(move |_, window, cx| {
                let Some(Some(nova)) = window.root::<crate::Nova>() else { return };
                let api = crate::pages::home::backend::back(cx).map(|b| b.api);
                crate::pages::foundations::sidebar_menu::delete_pilot(&nova.downgrade(), api, gone_key.clone().into(), gone_name.clone(), window, cx);
            })
            .child(nova_kit::icons::icon("trash", 16., t.bad))
            .child(label("Delete", Role::SECONDARY, t.bad).flex_1()),
    );

    // Minimal text (DECISIONS): with no sub-threads the section is not drawn, never a "No sub-threads yet" box.
    let sessions_body = (!rows.is_empty()).then(|| {
        group(cx).children(rows.iter().enumerate().map(|(i, r)| {
                        // The row is its way into the session's thread (audit r4: title + status, like ref 05's rows —
            // the arrow stole the width a needs-you title needs).
            let (open_v, thread) = (view.downgrade(), r.thread);
            // Owner (Nov 17 walk): whose session it is reads at a glance: the doer's face leads the row. Review 8: the
            // line under the title is its state in words.
            let (_, sel) = session_line(r.status);
            let who_line = row_words(r.status, r.thread.and_then(|t| v.details_live.get(&t)).and_then(|(_, step)| step.clone()));
            let ix = r.ix;
            // Walk r4 (17: "I don't like this little blue eye guy"): at work the row keeps its face and its line
            // shimmers, as a working thread's row does; no sky eyes stand in for it.
            let working = r.status == Some(SessionStatus::Working);
            let line: AnyElement = if working {
                div()
                    .debug_selector(move || format!("details-session-working-{ix}"))
                    .pb(u(sp_1))
                    .child(super::items::working_words(who_line, Role::CAPTION, window, cx).whitespace_nowrap().text_ellipsis().overflow_hidden())
                    .into_any_element()
            } else {
                label(who_line, Role::CAPTION, t.text3).pb(u(sp_1)).into_any_element()
            };
            row(format!("details-session-{}", r.ix), i == 0, cx)
                .id(gpui::ElementId::Name(format!("details-session-{}", r.ix).into()))
                .h(u(LOOP_H))
                .cursor_pointer()
                .on_click(move |_, w, cx| super::items::open_link(super::items::Link::Replies(thread), &open_v, w, cx))
                .child(div().flex_none().debug_selector(move || format!("details-session-{sel}-{ix}")).child(nova_kit::icons::mark(r.who, SESSION_FACE, &t)))
                .child(
                    title_detail(
                        label(r.title.clone(), Role::SECONDARY, t.text1).pb(u(sp_1)).whitespace_nowrap().text_ellipsis().overflow_hidden(),
                        Some(div().child(line)),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .when(!working, |d| {
                    let (glyph, gink) = state_glyph(r.status, &t);
                    d.child(div().flex_none().debug_selector(move || format!("details-session-state-{ix}-{glyph}")).child(nova_kit::controls::state_icon(glyph, 14., gink, window, cx)))
                })
        }))
    });

    // Minimal text (DECISIONS): an empty Routines block is its New routine row alone (Reason's lone "Create a loop").
    let bare = loops.is_empty() && wake.is_none();
    let loops_body = if loops.is_empty() {
        group(cx).children(wake)
    } else {
        let hidden = if v.details_loops_all { 0 } else { loops.len().saturating_sub(LOOPS_SHOWN) };
        let more = (loops.len() > LOOPS_SHOWN).then(|| {
            let host = view.clone();
            let (word, glyph) = if hidden > 0 { (format!("Show all {}", loops.len()), "chevron-down") } else { ("Show fewer".to_string(), "chevron-up") };
            let toggle = Button::new("details-loops-more", ButtonKind::Text).icon(glyph).label(word).on_click(move |_, _, cx| {
                host.update(cx, |v, cx| {
                    v.details_loops_all = !v.details_loops_all;
                    cx.notify();
                })
            });
            let pad = toggle.role().padding();
            row("details-loops-more".into(), false, cx).h(u(ROW_H)).child(div().debug_selector(|| "details-loops-more-button".into()).ml(u(-pad)).child(toggle))
        });
        let shown = loops.len() - hidden;
        group(cx).children(wake).children(loops.into_iter().take(shown).enumerate().map(|(i, l)| {
            // Owner, Nov 17 ("this dot colour system that I'm seeing everywhere"): no run-history dots; the last run
            // says itself in words, red only when it failed.
            let failed = l.enabled && l.runs.last() == Some(&RunStatus::Failed);
            let ink = if l.enabled { t.text1 } else { t.text3 };
            let (v2, id, on) = (view.clone(), l.id.clone(), l.enabled);
            // T3 Code's automation row (owner, Nov 17): what runs and how often, its run history, then play or pause;
            // the row itself opens the loop to edit it — no second pencil control (audit r9).
            let open_id = l.id.clone();
            let every = label(l.every.clone(), Role::CAPTION, t.text2).pb(u(sp_1)).debug_selector({
                let id = l.id.clone();
                move || format!("details-loop-every-{id}")
            });
            // T3 Code's switch (owner, Nov 17 walk): on or off at a glance, instead of a play or pause button.
            let switch = div().debug_selector({
                let id = l.id.clone();
                move || format!("details-loop-switch-{}-{id}", if on { "on" } else { "off" })
            }).on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                Toggle::new(gpui::ElementId::Name(format!("details-loop-run-{}", l.id).into()), on).on_change(move |next, _, cx| {
                    v2.update(cx, |v, cx| v.set_loop(&id, next, cx));
                }),
            );
            row(format!("details-loop-{}", l.id), i + lead == 0, cx)
                .id(gpui::ElementId::Name(format!("details-loop-row-{}", l.id).into()))
                .h(u(LOOP_H))
                .cursor_pointer()
                .on_click(move |_, window, cx| crate::pages::automations::go(&format!("detail/{open_id}"), window, cx))
                .child(
                    title_detail(
                        // The descender room keeps "g" and "y" whole inside the clipped line (owner, Nov 17).
                        label(l.name.clone(), Role::SECONDARY, ink).pb(u(sp_1)).whitespace_nowrap().text_ellipsis().overflow_hidden(),
                        Some(
                            div()
                                .flex()
                                .items_center()
                                .gap(u(sp_3))
                                .min_w_0()
                                .overflow_hidden()
                                .child(every.flex_none())
                                .child({
                                    // Owner (Nov 18): the state glyph stays — the check carries the meaning
                                    // words carried alone for one round.
                                    let (glyph, rest) = last_run(&l.last);
                                    // BRAND 8: the glyph says how it went; no colour.
                                    let gink = t.text3;
                                    let id = l.id.clone();
                                    div().flex().items_center().gap(u(sp_2)).min_w_0().child(div().flex_none().debug_selector(move || format!("details-loop-last-{id}-{glyph}")).child(nova_kit::controls::state_icon(glyph, 12., gink, window, cx))).child(label(rest.to_string(), Role::CAPTION, if failed { t.bad } else { t.text3 }).pb(u(sp_1)).min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden())
                                }),
                        ),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(div().flex().items_center().gap(u(sp_4)).child(switch))
        })).children(more)
    };

    // The new-loop affordance is the card's last row (audit r7 — a lone button under the card read as a footer).
    // Its plus stands on the routines' words above it: the button's own side padding is drawn into the row's.
    let new_routine = Button::new("details-create-loop", ButtonKind::Text).icon("plus").label("New routine").on_click(|_, window, cx| {
        crate::pages::automations::go("draft", window, cx);
    });
    let pad = new_routine.role().padding();
    let create = row("details-create-loop".into(), bare, cx).h(u(ROW_H)).child(div().debug_selector(|| "details-create-button".into()).ml(u(-pad)).child(new_routine));

    Some(
        div()
            .id("details-pane")
            .debug_selector(|| "details-pane".into())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&v.details_scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(SECTION_GAP))
                    .px(u(PANE_PAD))
                    .pb(u(sp_12))
                    .child(head)
                    .child(model)
                    .children(sessions_body.map(|b| section(SUBAGENTS, b, cx)))
                    .child(section("Routines", loops_body.child(create), cx))
                    .child(section("Tickets", board, cx))
                    .children(more(v, view, false, window, cx))
                    .child(remove),
            )
            .into_any_element(),
    )
}

/// A name at the head of Details (BRAND.md 10): plain title text that becomes its field on a press (Enter saves, Esc
/// leaves). No grey pill or pencil at rest (the pill read heavy); the hover grey says it can be pressed. While
/// it is edited the field sits in the grey pill. A long name ends in an ellipsis inside the pane (owner's walk, Nov 28).
fn name_title(id: &'static str, name: SharedString, editing: Option<Entity<nova_kit::controls::TextArea>>, start: impl Fn(&mut Window, &mut App) + 'static, t: &nova_kit::Theme) -> gpui::Stateful<gpui::Div> {
    let hover = t.hover;
    div().id(id).debug_selector(move || id.into()).mt(u(sp_2)).h(u(NAME_H)).max_w_full().flex().items_center().map(|d| match editing {
        Some(area) => d.px(u(sp_8)).rounded_full().bg(t.fill).w(u(NAME_FIELD_W)).child(div().debug_selector(move || format!("{id}-field")).flex_1().min_w_0().child(area)),
        None => d
            .px(u(sp_4))
            .rounded(u(nova_kit::units::radius::ROW))
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .on_click(move |_, window, cx| start(window, cx))
            .child(label(name, Role::QUESTION, t.text1).font_weight(gpui::FontWeight::SEMIBOLD).debug_selector(move || format!("{id}-text")).whitespace_nowrap().text_ellipsis().overflow_hidden().min_w_0()),
    })
}

/// A channel's name as the rename keeps it: collapsed to one spaced line, never empty.
pub(crate) fn checked_room_name(_view: &Entity<ThreadView>, typed: &str, _cx: &App) -> Result<String, String> {
    room_name(typed)
}

/// Owner, Nov 28 22:23: "#name" reads the same when typed, so a "#" a person types before it is not kept.
pub(crate) fn room_name(typed: &str) -> Result<String, String> {
    let name = nova_kit::typeface::channel_input(typed).split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name).ok_or_else(|| "Give it a name.".to_string())
}

/// Renames the channel's stored thread; `thread://renamed` moves the open header and the sidebar.
pub(crate) fn save_room_name(view: &Entity<ThreadView>, name: &str, cx: &mut App) {
    let id = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id);
    match (nova_data::api(cx), id) {
        (Some(api), Some(id)) => match api.thread_rename(id, name.to_string()) {
            Ok(true) => {}
            Ok(false) => crate::pages::home::backend::fail("This channel is gone.", cx),
            Err(e) => crate::pages::home::backend::fail(e, cx),
        },
        // A fixture channel has no store: its own view still shows the rename.
        _ => view.update(cx, |v, cx| v.rename_room(name, cx)),
    }
}

/// A stored thread's title renames in its own top bar (walk r4, 19), with a channel's check and save.
pub(crate) fn start_session_rename(view: &Entity<ThreadView>, slot: Entity<Option<Entity<nova_kit::controls::TextArea>>>, problem: Entity<Option<String>>, window: &mut Window, cx: &mut App) {
    super::dm::start_rename_with(view, slot, problem, window, cx, checked_room_name, save_room_name);
}

/// A channel renames in place like a Pilot does, with its own check and save.
fn start_room_rename(view: &Entity<ThreadView>, slot: Entity<Option<Entity<nova_kit::controls::TextArea>>>, problem: Entity<Option<String>>, window: &mut Window, cx: &mut App) {
    super::dm::start_rename_with(view, slot, problem, window, cx, checked_room_name, save_room_name);
}

/// A channel's or a group chat's Details (BRAND.md 10 and 16): its name, who is in it, then search and the room's own
/// menu, which the top bar no longer carries. `None` while the room has no roster.
fn room_pane(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let t = cx.theme().clone();
    let members = v.model.members.clone()?;
    let channel = v.model.kind != super::data::Kind::Group && !v.model.real.as_ref().is_some_and(|r| r.imported) && v.room_kind(cx) == nova_shell::Kind::Channel;
    let (renamer, slot, problem) = (view.clone(), super::dm::title_slot(view, window, cx), super::dm::rename_problem(view, window, cx));
    let editing = slot.read(cx).clone();
    let (start_slot, start_problem) = (slot.clone(), problem.clone());
    let name_head = if channel {
        name_title("details-room-name", v.model.name.clone(), editing, move |window, cx| start_room_rename(&renamer, start_slot.clone(), start_problem.clone(), window, cx), &t)
            .into_any_element()
    } else {
        title_detail(
            label(v.model.name.clone(), Role::QUESTION, t.text1).debug_selector(|| "details-room-name".into()).font_weight(gpui::FontWeight::SEMIBOLD).max_w_full().whitespace_nowrap().text_ellipsis().overflow_hidden(),
            // No line under the name: the pane's head already says "Details" (no restating lines).
            None::<gpui::Div>,
        )
        .items_center()
        .max_w_full()
        .mt(u(sp_2))
        .into_any_element()
    };
    let said = problem.read(cx).clone().filter(|_| slot.read(cx).is_some()).map(|e| label(e, Role::SECONDARY, t.bad).debug_selector(|| "details-name-problem".into()).max_w(u(NAME_FIELD_W)).text_center().whitespace_normal());
    let head = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(u(sp_2))
        .pt(u(sp_8))
        .child(div().size(u(MARK)).rounded_full().bg(t.fill).flex().items_center().justify_center().child(nova_kit::icons::icon(if channel { "hashtag" } else { "message-square" }, 20., t.text1)))
        .child(name_head)
        .children(said);

    let me: SharedString = nova_kit::platform::me().name.into();
    let mut people = group(cx).debug_selector(|| "details-people".into());
    for (i, (name, lead)) in members.everyone.iter().enumerate() {
        let role = members.roles.iter().find(|(n, _)| n == name).map(|(_, r)| r.clone());
        let (target, mine) = (name.clone(), *name == me);
        let last = i + 1 == members.everyone.len();
        people = people.child(
            group_corners(row(format!("details-member-{i}"), i == 0, cx), i == 0, last)
                .id(gpui::ElementId::Name(format!("details-member-{i}").into()))
                .h(u(ROW_H))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, w, cx| {
                    let to = if mine { nova_shell::Route::SettingsPage("account".into()) } else { nova_shell::Route::Dm(target.clone()) };
                    crate::pages::surfaces::go(to, w, cx)
                })
                .child(div().flex_none().child(nova_kit::overlays::menu::lead(lead, SESSION_FACE, t.text2, &t)))
                .child(words_at(format!("details-member-{i}"), label(name.clone(), Role::SECONDARY, t.text1)))
                .children(role.map(|r| label(r, Role::CAPTION, t.text3))),
        );
    }

    let (sv, mv, bv) = (view.clone(), view.clone(), view.clone());
    let action = |sel: &'static str, action_icon: &'static str, words: &'static str, first: bool| {
        group_corners(row(sel.into(), first, cx), first, sel == "hdr-more").id(sel).relative().h(u(ROW_H)).cursor_pointer().hover(|d| d.bg(t.hover)).child(lead_icon(action_icon, cx)).child(words_at(sel.into(), label(words, Role::SECONDARY, t.text1)))
    };
    let room = group(cx)
        .child(action("hdr-search", "search", "Search", true).on_click(move |_, window, cx| sv.update(cx, |v, cx| v.open_search(window, cx))))
        // docs/sidebar-clean-plan.md slice 2: the ticket board opens beside the room, where its work is talked about.
        .child(action("details-board", "mission-control", "Board", false).on_click(move |_, window, cx| bv.update(cx, |v, cx| v.open_board(window, cx))))
        .child(
            action("hdr-more", "dots", "More", false)
                .child(nova_kit::icons::icon("chevron-right", 14., t.text3))
                .on_click(move |e, w, cx| super::more::open(&mv, e.position(), w, cx))
                .child(super::more::probe(view.entity_id())),
        );

    Some(
        div()
            .id("details-pane")
            .debug_selector(|| "details-pane".into())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&v.details_scroll)
            .child(div().flex().flex_col().gap(u(sp_8)).px(u(sp_8)).pb(u(sp_12)).child(head).child(section("People", people, cx)).child(section(if channel { "Channel" } else { "Chat" }, room, cx)).children(more(v, view, true, window, cx)))
            .into_any_element(),
    )
}

/// Renames a coding thread's stored thread; `thread://renamed` moves the open header and the sidebar.
fn save_thread_name(view: &Entity<ThreadView>, name: &str, cx: &mut App) {
    let id = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id);
    match (nova_data::api(cx), id) {
        (Some(api), Some(id)) => match api.thread_rename(id, name.to_string()) {
            Ok(true) => {}
            Ok(false) => crate::pages::home::backend::fail("This thread is gone.", cx),
            Err(e) => crate::pages::home::backend::fail(e, cx),
        },
        _ => view.update(cx, |v, cx| v.rename_room(name, cx)),
    }
}

/// The Thread block's title.
pub const THREAD: &str = "Thread";

/// Walk r4 lane S, 45 ("edit the coding thread by opening the details on the right and just touching it there"): a
/// coding thread's name, model and effort, and project, each changed in place. The name becomes a field (Enter saves,
/// Esc leaves), the model opens the box's own model menu, the project the Move to project menu.
fn thread_block(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hover = t.hover;
    let (slot, problem) = (super::dm::title_slot(view, window, cx), super::dm::rename_problem(view, window, cx));
    let editing = slot.read(cx).clone();
    let name_row = match editing {
        Some(area) => group_corners(row("details-thread-name".into(), true, cx), true, false)
            .id("details-thread-name")
            .h(u(ROW_H))
            .child(lead_icon("pencil", cx))
            .child(div().debug_selector(|| "details-thread-name-field".into()).flex_1().min_w_0().child(area)),
        None => {
            let (renamer, s, p) = (view.clone(), slot.clone(), problem.clone());
            fact("details-thread-name", "pencil", v.model.name.clone(), true, false, cx)
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .on_click(move |_, w, cx| super::dm::start_rename_with(&renamer, s.clone(), p.clone(), w, cx, checked_room_name, save_thread_name))
        }
    };
    let model_words: SharedString = v
        .strip_model(cx)
        .map(|f| match f.level {
            Some(l) => format!("{}, {l}", f.name),
            None => f.name.to_string(),
        })
        .unwrap_or_else(|| "Choose a model".into())
        .into();
    // The box's own model hook, anchored on the row as the Pilot's Details model row is (an `AnchorSlot` probe).
    let hook = v.composer.read(cx).on_model.clone();
    let model_slot = nova_kit::overlays::AnchorSlot::new();
    let at = model_slot.clone();
    let model_row = fact("details-thread-model", "sparkle", model_words, false, false, cx)
        .relative()
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .on_click(move |_, w, cx| {
            if let (Some(h), Some(rect)) = (hook.clone(), at.rect(cx)) {
                h(Some(rect), w, cx);
            }
        })
        .child(model_slot.probe());
    let project: SharedString = v.strip_folder(cx).map(|(name, _)| name).unwrap_or_else(|| crate::pages::foundations::sidebar_menu::NO_PROJECT.into());
    let key = v.model.key.clone();
    let project_row = fact("details-thread-project", super::strip::FOLDER_ICON, project, false, true, cx).cursor_pointer().hover(move |d| d.bg(hover)).on_click(move |e, w, cx| {
        let Some(root) = w.root::<crate::Nova>().flatten() else { return };
        let from = root.read(cx).model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == key).and_then(|c| c.project.clone());
        crate::pages::foundations::sidebar_menu::open_move(root.downgrade(), nova_data::api(cx), key.clone(), from, e.position(), w, cx);
    });
    let said = problem.read(cx).clone().filter(|_| slot.read(cx).is_some()).map(|e| label(e, Role::SECONDARY, t.bad).debug_selector(|| "details-name-problem".into()).px(u(ROW_PAD)));
    section(THREAD, group(cx).debug_selector(|| "details-thread".into()).child(name_row).child(model_row).child(project_row).children(said), cx).into_any_element()
}

/// A coding thread's or a person's DM's Details: only the blocks below, `None` when none has anything to say.
fn plain_pane(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let thread = v.coding.then(|| thread_block(v, view, window, cx));
    let blocks = more(v, view, true, window, cx);
    // A person's DM runs no plan (17:39 walk, P1): its Details is who it is with, as Reason's teammate pane (05).
    let person = (v.model.kind == super::data::Kind::Dm && v.model.pilot.is_none()).then(|| {
        let t = cx.theme();
        let name = v.model.name.clone();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(u(sp_2))
            .child(nova_kit::marks::person_disc(nova_kit::marks::initials(&name), crate::people::fill(&name), MARK, "details-person"))
            .child(title_detail(label(name, Role::QUESTION, t.text1).debug_selector(|| "details-name".into()).font_weight(gpui::FontWeight::SEMIBOLD).max_w_full().whitespace_nowrap().text_ellipsis().overflow_hidden(), None::<gpui::Div>).items_center().max_w_full().mt(u(sp_2)))
    });
    if blocks.is_empty() && person.is_none() && thread.is_none() {
        return None;
    }
    Some(
        div()
            .id("details-pane")
            .debug_selector(|| "details-pane".into())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&v.details_scroll)
            .child(div().flex().flex_col().gap(u(SECTION_GAP)).px(u(PANE_PAD)).pt(u(sp_8)).pb(u(sp_12)).children(person).children(thread).children(blocks))
            .into_any_element(),
    )
}

pub const WORKSPACE: &str = "Workspace";
pub const WORKING: &str = "Working";
pub const USAGE: &str = "Usage";
pub const CONTEXT: &str = "Context";

fn fact(sel: &'static str, lead: &'static str, words: SharedString, first: bool, last: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme();
    group_corners(row(sel.into(), first, cx), first, last)
        .id(sel)
        .h(u(ROW_H))
        .child(lead_icon(lead, cx))
        .child(words_at(sel.into(), label(words, Role::SECONDARY, t.text1)))
}

/// A row's 16 glyph in a slot as wide as a face, so every row's words start on one edge (Nov 27 walk, j4d: the
/// Channel and Workspace words started a face's width left of the People and Working names).
fn lead_icon(name: &'static str, cx: &App) -> gpui::Div {
    div().flex_none().w(u(SESSION_FACE)).flex().justify_center().child(nova_kit::icons::icon(name, 16., cx.theme().text2))
}

/// A row's words, taking the room left and ending in a clean ellipsis; `{sel}-words` marks where they start.
fn words_at(sel: String, words: gpui::Div) -> gpui::Div {
    let sel = format!("{sel}-words");
    words.flex_1().min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden().debug_selector(move || sel)
}

/// Max, Nov 27 walk: the blocks every chat's Details ends with, each only when it has something: where the thread
/// works, what runs under it, the accounts' windows and how full its context is. `working`: a Pilot lists its runs
/// under Sub-threads already.
pub(super) fn more(v: &ThreadView, view: &Entity<ThreadView>, working: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    use super::strip::BRANCH_ICON;
    let t = cx.theme().clone();
    let mut out = Vec::new();

    let folder = v.strip_folder(cx);
    let branch = v.origin.as_ref().and_then(|o| o.branch.clone());
    let mut facts: Vec<gpui::Stateful<gpui::Div>> = Vec::new();
    // Max, 17:39 walk (P2): project folders are added from here too, wherever work runs (not a person's DM or a group).
    let runs_work = !(v.model.kind == super::data::Kind::Group || (v.model.kind == super::data::Kind::Dm && v.model.pilot.is_none()));
    if folder.is_some() || branch.is_some() || v.workspace.pr.is_some() || v.place_name(cx).is_some() || runs_work {
        // The thread's place on one row, as the coding thread's card reads it ([`super::obs::Place`]): the device's
        // icon, then its folder's path, the whole path on hover; the computer's name while it has no folder.
        let place = super::obs::place_of(v, cx);
        let sel = if place.folder.is_some() { "details-workspace-folder" } else { "details-workspace-computer" };
        let glyph = format!("details-place-icon-{}", place.icon);
        let room = PANE_W - 2. * PANE_PAD - 2. * ROW_PAD - SESSION_FACE - ROW_GAP;
        let words = place.words(room, window);
        facts.push(
            group_corners(row(sel.into(), true, cx), true, false)
                .id(sel)
                .h(u(ROW_H))
                .tooltip(nova_kit::overlays::tooltip::Tooltip::text(place.tip()))
                .child(lead_icon(place.icon, cx).debug_selector(move || glyph))
                .child(words_at(sel.into(), label(words, Role::SECONDARY, t.text1))),
        );
        if let Some(b) = branch {
            let mut r = fact("details-workspace-branch", BRANCH_ICON, b, false, false, cx);
            if let Some((plus, minus)) = v.workspace.diff.filter(|d| *d != (0, 0)) {
                let s = crate::pages::surfaces::tokens(cx);
                let hover = cx.theme().hover;
                let host = view.clone();
                // Max, Nov 30 10:05 (the panel shows "what plus minus changes"): the branch row with its +/- opens the
                // thread's Changes pane in one press.
                r = r
                    .child(div().debug_selector(|| "details-workspace-diff".into()).flex_none().flex().gap(u(ROW_GAP)).child(label(format!("+{plus}"), Role::META, s.ok_diff)).child(label(format!("\u{2212}{minus}"), Role::META, s.bad_diff)))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_click(move |_, w, cx| super::obs::open_changes(&host, w, cx));
            }
            facts.push(r);
        }
        if let Some((tab, state)) = v.workspace.pr.clone() {
            facts.push(fact("details-workspace-pr", "git-pull-request", tab, false, false, cx).child(label(state, Role::META, t.text3).flex_none()));
        }
        if runs_work {
            let hover = cx.theme().hover;
            // One more row of the list, its glyph and words on the rows' edges (Reason's "Create a loop").
            facts.push(fact("details-workspace-add", "plus", ADD_FOLDER.into(), false, false, cx).cursor_pointer().hover(|d| d.bg(hover)).on_click(|_, window, cx| add_project_folders(window, cx)));
        }
        let n = facts.len();
        let rows: Vec<AnyElement> = facts.into_iter().enumerate().map(|(i, r)| if i + 1 == n { group_corners(r, false, true).into_any_element() } else { r.into_any_element() }).collect();
        out.push(section(WORKSPACE, group(cx).debug_selector(|| "details-workspace".into()).children(rows), cx).into_any_element());
    }

    let running: Vec<sessions::Row> = if working { v.session_rows().into_iter().filter(|r| r.status == Some(SessionStatus::Working)).collect() } else { Vec::new() };
    let now = nova_data::now_ms();
    let ran = |r: &sessions::Row| r.since.map(|s| ((now - s).max(0) / 1000) as u64);
    if let Some(wait) = running.iter().filter_map(ran).map(next_change).min() {
        arm_tick(v, view, wait, cx);
    }
    if !running.is_empty() {
        let n = running.len();
        let rows = running.into_iter().enumerate().map(|(i, r)| {
            let (host, ix) = (view.clone(), r.ix);
            let sel = format!("details-working-{ix}");
            group_corners(row(sel.clone(), i == 0, cx), i == 0, i + 1 == n)
                .id(gpui::ElementId::Name(sel.clone().into()))
                .h(u(ROW_H))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, w, cx| host.update(cx, |v, cx| v.open_session_panel(ix, w, cx)))
                .child(div().flex_none().child(nova_kit::icons::mark(r.who, SESSION_FACE, &t)))
                .child(words_at(sel.clone(), label(r.title.clone(), Role::SECONDARY, t.text1)))
                .child(match ran(&r) {
                    Some(secs) => {
                        let words = elapsed_words(secs);
                        let sel = format!("details-working-time-{words}");
                        nova_kit::typeface::figures(words, Role::META, t.text3).flex_none().debug_selector(move || sel)
                    }
                    None => label(session_line(r.status).0, Role::META, t.text3).flex_none(),
                })
        });
        out.push(section(WORKING, group(cx).debug_selector(|| "details-working".into()).children(rows), cx).into_any_element());
    }

    // One list, as T3 Code's: the plan's windows.
    let mut usage: Vec<gpui::AnyElement> = Vec::new();
    {
        let now = nova_data::now_ms();
        let rows = v.details_usage.iter().map(|w| {
            let left = crate::pages::home::limits::left(w);
            let share = left as f32 / 100.;
            let tick = crate::pages::home::limits::pace(w, now).map(|(at, _)| at);
            meter_row(format!("details-usage-{}", w.id), window_words(&w.label), share, crate::pages::foundations::usage_corner::quiet_ink(share, &t), tick, format!("{left}%"), cx)
                .tooltip(nova_kit::overlays::tooltip::Tooltip::text(window_tip(w, now)))
                .into_any_element()
        });
        usage.extend(rows);
    }

    if !usage.is_empty() {
        out.push(section(USAGE, meters(cx).debug_selector(|| "details-usage".into()).children(usage), cx).into_any_element());
    }

    // Context, its own section after Usage, the card's own lines ([`super::obs::context_lines`]): the share of the
    // room before the CLI compacts, the totals, the bar with its tick, and Compact context on its own line.
    if let Some(f) = v.fill(cx) {
        let host = view.clone();
        let compact = v.offers_compact().then(|| {
            let word = Button::quiet_text("details-compact-button", super::strip::COMPACT).on_click(move |_, _, cx| host.update(cx, |v, cx| v.compact(cx)));
            div().id("details-compact").flex_none().debug_selector(|| "details-compact".into()).child(word).into_any_element()
        });
        let lines = super::obs::context_lines("details-context", f, ROW_PAD, compact, cx);
        out.push(section(CONTEXT, meters(cx).debug_selector(|| "details-context-block".into()).child(lines), cx).into_any_element());
    }
    out
}

/// The Workspace block's last row.
pub const ADD_FOLDER: &str = "Add project folder";

/// The folders picked, as projects of the sidebar's current workspace (Settings' Add project, the same store calls);
/// how many were added, or the first refusal in words.
pub fn link_folders(api: &nova_data::Api, dirs: &[std::path::PathBuf]) -> Result<usize, String> {
    use crate::pages::foundations::workspace;
    let list = api.workspaces_list(None).unwrap_or_default();
    let ws = workspace::shown(&list, workspace::current_in(api).as_deref()).map(|i| list[i].id.clone()).ok_or("There is no workspace to add it to.")?;
    dirs.iter().try_fold(0, |n, d| workspace::add_folder(api, &ws, d).map(|_| n + 1))
}

/// Add project folder: the system's folder picker, then [`link_folders`]; the sidebar shows them at once.
fn add_project_folders(window: &mut Window, cx: &mut App) {
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Add".into()) });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(dirs))) = rx.await else { return };
        let _ = handle.update(cx, |_, window, cx| {
            let Some(api) = nova_data::api(cx) else { return };
            match link_folders(&api, &dirs) {
                Ok(_) => crate::pages::foundations::workspace::reload_sidebar(window, cx),
                Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx),
            }
        });
    })
    .detach();
}

/// A meter row's height in Details' Usage and Context blocks (T3 Code's thread usage, Max's 07, Nov 27 17:39 walk).
pub const METER_ROW_H: f32 = 36.0;
/// The words' column, so every meter in a block starts on one edge.
pub const METER_LABEL_W: f32 = 112.0;
/// The figure's column: "100%" fits, so the bars end on one edge.
pub const METER_VALUE_W: f32 = 44.0;
/// The even-pace tick: as wide as the kit's 2 px half-step, standing a step over and under the 4 px meter.
const METER_TICK_W: f32 = sp_1;
const METER_TICK_H: f32 = sp_6;

/// The grey block the meters stand in, a step of air above and below them.
fn meters(cx: &App) -> gpui::Div {
    group(cx).py(u(sp_3))
}

/// One meter: its words, the quiet bar with the even-pace tick where the window's clock stands, and the figure.
fn meter_row(sel: String, words: String, share: f32, ink: gpui::Hsla, tick: Option<f32>, value: String, cx: &App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme().clone();
    let id = sel.clone();
    let (words_sel, value_sel) = (format!("{sel}-words"), format!("{sel}-value"));
    let bar = div().relative().flex_1().min_w_0().flex().items_center().h_full().child(crate::pages::foundations::usage_corner::quiet_bar(share, ink, cx)).when_some(tick, |d, at| {
        let ink = t.text1;
        let sel = format!("{sel}-tick");
        d.child(
            div().debug_selector(move || sel).absolute().top_0().left_0().size_full().child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let w = f32::from(b.size.width);
                        let x = f32::from(b.left()) + (at / 100. * w).clamp(METER_TICK_W / 2., (w - METER_TICK_W / 2.).max(METER_TICK_W / 2.));
                        let y = f32::from(b.top()) + (f32::from(b.size.height) - METER_TICK_H) / 2.;
                        let mark = gpui::Bounds::new(gpui::point(gpui::px(x - METER_TICK_W / 2.), gpui::px(y)), gpui::size(gpui::px(METER_TICK_W), gpui::px(METER_TICK_H)));
                        window.paint_quad(gpui::fill(mark, ink).corner_radii(gpui::px(METER_TICK_W / 2.)));
                    },
                )
                .size_full(),
            ),
        )
    });
    div()
        .id(gpui::ElementId::Name(id.clone().into()))
        .debug_selector(move || id)
        .h(u(METER_ROW_H))
        .px(u(ROW_PAD))
        .flex()
        .items_center()
        .gap(u(ROW_GAP))
        // A row under a head that names it (Context) has no words of its own.
        .when(!words.is_empty(), |d| d.child(div().flex_none().w(u(METER_LABEL_W)).overflow_hidden().child(nova_kit::typeface::parted(words, Role::SECONDARY, t.text2)).debug_selector(move || words_sel)))
        .child(bar)
        .child(nova_kit::typeface::figures(value, Role::CONTROL, t.text1).flex_none().min_w(u(METER_VALUE_W)).flex().justify_end().whitespace_nowrap().debug_selector(move || value_sel))
}

/// A window's words as Details shows them: the core's label with its parts apart ("Weekly | Fable" draws as two words
/// with the kit's gap), never a middle dot.
pub fn window_words(label: &str) -> String {
    label.split('\u{b7}').map(str::trim).collect::<Vec<_>>().join(nova_kit::typeface::SEP)
}

/// The meter's hover: what is left, then when it resets.
fn window_tip(w: &crate::pages::home::limits::LimitWindow, now: i64) -> String {
    let words = window_words(&w.label).replace(nova_kit::typeface::SEP, " ");
    let left = crate::pages::home::limits::left(w);
    match w.resets_at.filter(|r| *r > now) {
        Some(r) => format!("{words}: {left}% left, resets in {}", crate::pages::home::limits::span((r - now) / 60_000)),
        None => format!("{words}: {left}% left"),
    }
}

const SPAN_WORDS: [&str; 6] = ["session", "weekly", "monthly", "5-hour", "quota", "monthly credit limit"];

/// The windows Details' Usage shows (Max, Nov 27 17:39 walk, 06 and 07: "Don't show the names"): those of the account
/// the thread runs on, as its CLI reported them, and of the windows that count only some models, the ones that count
/// the thread's model. No account, or none read: nothing, never an invented number.
pub fn plan_windows(all: &[crate::pages::home::limits::AccountLimits], account: &str, model: Option<&str>) -> Vec<crate::pages::home::limits::LimitWindow> {
    let Some(a) = all.iter().find(|a| a.account_id == account) else { return Vec::new() };
    a.windows.iter().filter(|w| counts(&w.label, model)).cloned().collect()
}

/// Whether a window labelled `label` counts `model`: an account-wide window always; one scoped to a family ("Weekly |
/// Fable", "Gemini | Weekly") when the model's name holds a word of it. No model known: every window.
fn counts(label: &str, model: Option<&str>) -> bool {
    let Some(model) = model.map(str::to_ascii_lowercase) else { return true };
    let words = window_words(label);
    let scope: Vec<String> = words.split(nova_kit::typeface::SEP).map(|p| p.trim().to_ascii_lowercase()).filter(|p| !SPAN_WORDS.contains(&p.as_str())).collect();
    if words == label && !label.contains(nova_kit::typeface::SEP) {
        return true;
    }
    scope.iter().flat_map(|p| p.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() > 2 && *w != "shared").map(str::to_string).collect::<Vec<_>>()).any(|w| model.contains(&w))
}

/// How long a working row has run, coarse so it repaints rarely: "45s", then "2m", then "1h 5m".
pub fn elapsed_words(secs: u64) -> String {
    match (secs / 3600, secs / 60 % 60) {
        (0, 0) => format!("{secs}s"),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// The seconds until [`elapsed_words`] next changes: each second under a minute, then at the next minute.
pub fn next_change(secs: u64) -> u64 {
    if secs < 60 {
        1
    } else {
        60 - secs % 60
    }
}

/// One repaint when the working times next change. Armed only from Details' own draw, so a closed panel never wakes
/// (AGENTS.md Performance: no timers at rest).
fn arm_tick(v: &ThreadView, view: &Entity<ThreadView>, secs: u64, cx: &mut App) {
    if v.details_tick.replace(true) {
        return;
    }
    let weak = view.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(secs)).await;
        weak.update(cx, |v, cx| {
            v.details_tick.set(false);
            if v.details_open {
                cx.notify();
            }
        })
        .ok();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    /// Owner, Nov 28 22:23: a typed "# launch" keeps the name "launch", which reads "#launch".
    #[test]
    fn a_typed_hash_is_not_kept_in_a_channels_name() {
        assert_eq!(super::room_name("# site  launch").as_deref(), Ok("site launch"));
        assert_eq!(super::room_name("#launch-film").as_deref(), Ok("launch-film"));
        assert!(super::room_name(" # ").is_err());
    }

    use super::*;

    /// Audit chats-r4 (shot wide/104d): a room's Details drew a grey "Details" line under its name, which the pane's
    /// own head already says. Derived over every room that has a Details pane of this kind (a channel, a group chat):
    /// the name draws, nothing under it.
    #[gpui::test]
    fn a_rooms_details_name_has_no_line_restating_the_pane(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let rooms: [(&str, fn() -> nova_shell::Route); 2] = [
            ("channel", || { super::super::stage(super::super::Moment::Details104d); nova_shell::Route::Channel("site-launch".into()) }),
            ("group", || { crate::fixtures::stage_group_chats(); nova_shell::Route::Dm("group-team".into()) }),
        ];
        for (room, route) in rooms {
            let (nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route(), nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
            vcx.run_until_parked();
            if vcx.debug_bounds("details-room-name").is_none() {
                // The group stages no open pane: open it the way a press on the title pill does.
                let key: SharedString = "dm:group-team".into();
                vcx.update(|_, cx| {
                    if let Some(v) = super::super::store(cx).views.get(&key).cloned() {
                        v.update(cx, |v, cx| v.toggle_details(cx));
                    }
                });
                let _ = &nova;
                vcx.run_until_parked();
                vcx.update(|w, cx| w.draw(cx).clear(cx));
            }
            assert!(vcx.debug_bounds("details-room-name").is_some(), "{room}: the pane names the room");
            assert!(vcx.debug_bounds("details-sub").is_none(), "{room}: nothing under the name restates the pane");
        }
    }

    /// Max, Nov 27 walk: a channel renames where its Details names it. Pressing the name swaps it for the field;
    /// Escape leaves, a blank name stays with its reason, and Enter writes the thread, the header and the sidebar.
    #[gpui::test]
    fn a_channel_is_renamed_in_details(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("details-channel-rename"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Launch room".into(), "claude".into(), Some("project".into()), None, None).unwrap();
        api.store.lock().unwrap().ensure_thread_chat(id).unwrap();
        let key = crate::real::thread_key(id);
        let (nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(nova_shell::Route::Channel(key.clone().into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let pane = vcx.debug_bounds("hdr-pane").expect("the pane toggle").center();
        vcx.simulate_click(pane, gpui::Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let name = vcx.debug_bounds("details-room-name").expect("Details names the channel").center();
        vcx.simulate_click(name, gpui::Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("details-room-name-field").is_some(), "the name becomes the field");
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("details-room-name-field").is_none(), "Escape leaves the name as it was");

        let name = vcx.debug_bounds("details-room-name").expect("the name is back").center();
        vcx.simulate_click(name, gpui::Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        vcx.simulate_input("   ");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("details-room-name-field").is_some(), "a refused name keeps the field");
        assert!(vcx.debug_bounds("details-name-problem").is_some(), "with its reason");
        assert_eq!(api.store.lock().unwrap().thread(id).unwrap().unwrap().title, "Launch room", "nothing was written");

        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        vcx.simulate_input("Harbor room");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("details-room-name-field").is_none(), "Enter saves and leaves the field");
        assert_eq!(api.store.lock().unwrap().thread(id).unwrap().unwrap().title, "Harbor room", "the store names it");
        let view_key = crate::real::thread_key(id);
        assert_eq!(vcx.update(|_, cx| super::super::thread(&view_key, cx).read(cx).model.name.to_string()), "Harbor room", "the header names it");
        assert!(nova.read_with(vcx, |v, _| v.model.sections.iter().flat_map(|s| &s.channels).any(|c| c.key.as_ref() == view_key && c.name.as_ref() == "Harbor room")), "the sidebar names it");
    }

    #[test]
    fn a_spawned_session_is_a_subagent_even_when_it_uses_the_pilots_mark() {
        use nova_kit::icons::Mark;
        for who in [Mark::Shipper, Mark::Lead, Mark::Scout] {
            let item = super::super::data::spawned_item(who, who, "Check the launch", Some(42), None, None);
            let rows = sessions::rows(&[item]);
            assert_eq!(rows.len(), 1);
            // Contract change (review 8, Nov 20 2026): the line under a sub-agent's title is its state, not "Sub-agent,
            // {name}"; the doer's face says who.
            assert_eq!(session_line(rows[0].status), (rows[0].status.map_or("Done", |s| s.word()), "sub"));
        }
    }

    /// A Pilot's Details lead to what it remembers: the Memory row under its model and autonomy opens Memory. Contract
    /// change (owner: "I want people to manage it I think for home, you know we have Home docs usage one of those should
    /// be memory"): Memory left Settings for Home's switch, so the row opens it in place of the conversation; it opened
    /// the Settings sheet over it.
    #[gpui::test]
    fn a_pilots_details_open_its_memory(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        // The pane slides in and the sheet fades in: each step waits its motion out.
        let settle = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            nova_kit::motion::run_out();
            vcx.update(|w, cx| {
                w.simulate_next_frame(cx);
            });
            vcx.run_until_parked();
        };
        settle(vcx);
        vcx.update(|_, cx| {
            crate::chat::thread("dm:Lead", cx).update(cx, |v, cx| {
                if !v.details_open {
                    v.toggle_details(cx);
                }
            })
        });
        settle(vcx);
        let at = vcx.debug_bounds("details-memory").expect("the Memory row in the Pilot's Details");
        vcx.simulate_click(at.center(), gpui::Modifiers::none());
        settle(vcx);
        assert!(vcx.debug_bounds("settings-sheet").is_none(), "no Settings sheet");
        assert!(vcx.debug_bounds("memory-part").is_some(), "on Memory");
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), nova_shell::sidebar::memory(), "Memory is the route");
    }

    /// Good Company's Details pane: grey blocks with 16 corners and no card edge. Contract change (owner, Nov 20 2026,
    /// "don't be scared to open the details of the Pilots bigger ... more spacing"): 380 wide, rows 48, a two-line row
    /// 60, the face 56; it was 300, 44, 56 and 44. The brand's own numbers say the same.
    #[test]
    fn the_pane_keeps_the_brand_measures() {
        assert_eq!((PANE_W, ROW_H, LOOP_H, GROUP_RADIUS, NAME_H, MARK), (380.0, 48.0, 60.0, 16.0, 40.0, 56.0));
        assert_eq!((ROW_PAD, ROW_GAP, SECTION_GAP, TITLE_GAP, PANE_PAD), (16.0, 12.0, 24.0, 8.0, 20.0));
        let tokens = include_str!("../../../../docs/brand/concepts/good-company/tokens.json");
        let pane = tokens.split("\"detailsPane\"").nth(1).expect("the brand's Details pane");
        assert!(pane.split('}').next().unwrap_or_default().contains(&format!("\"width\": {}", PANE_W as u32)), "tokens.json says {PANE_W}");
        let brand = include_str!("../../../../docs/brand/concepts/good-company/BRAND.md");
        let line = brand.lines().find(|l| l.starts_with("| Details pane |")).expect("BRAND's Details pane row");
        assert!(line.contains(&format!("{} wide", PANE_W as u32)) && line.contains(&format!("Rows {} high", ROW_H as u32)) && line.contains(&format!("{} high", LOOP_H as u32)), "{line}");
        let body = include_str!("details.rs").replace("\r\n", "\n");
        let drawn = body.split("#[cfg(test)]").next().unwrap();
        assert!(!drawn.contains(&["card", "(cx)"].concat()), "rows sit in the grey group, not an outlined card");
        assert!(drawn.contains("Role::QUESTION"), "the name is the 26 display size");
    }

    #[test]
    fn a_loop_reads_its_last_run() {
        let s = sample();
        assert_eq!(s.len(), 2);
        assert!(s[0].enabled && s[0].runs.len() <= RUN_DOTS);
        assert_eq!(s[1].last.as_ref(), "Paused");
        assert_eq!((s[0].every.as_ref(), s[1].every.as_ref()), ("Weekdays 8:00 AM", "Every 30 minutes"), "each says how often it runs");
    }
}

#[cfg(test)]
mod corner_tests {
    /// W2: a row that washes on hover rounds the corners it shares with its group: the only row all four, the first
    /// its top two, the last its bottom two, a middle one none.
    #[test]
    fn a_hover_row_rounds_the_corners_it_shares_with_its_group() {
        use gpui::Styled;
        let r = |first, last| {
            let mut d = super::group_corners(gpui::div(), first, last);
            let c = d.style().corner_radii.clone();
            [c.top_left.is_some(), c.top_right.is_some(), c.bottom_left.is_some(), c.bottom_right.is_some()]
        };
        assert_eq!(r(true, true), [true; 4], "the Board row, alone in its group");
        assert_eq!(r(true, false), [true, true, false, false]);
        assert_eq!(r(false, true), [false, false, true, true]);
        assert_eq!(r(false, false), [false; 4]);
    }
}

#[cfg(test)]
mod usage_tests {
    use crate::pages::home::limits::sample;

    fn labels(account: &str, model: Option<&str>) -> Vec<String> {
        super::plan_windows(&sample(0), account, model).into_iter().map(|w| w.label).collect()
    }

    /// Max, 17:39 walk (P2): a folder added from Details' Workspace block is a project of the current workspace, as
    /// Settings' Add project makes it; a path that is no folder says so.
    #[test]
    fn a_folder_added_from_details_is_a_project_of_the_workspace() {
        let api = nova_data::testing::boot_temp("details-add-folder").api;
        let dir = std::env::temp_dir().join(format!("details-add-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::link_folders(&api, std::slice::from_ref(&dir)), Ok(1));
        let path = dir.to_string_lossy().into_owned();
        assert!(api.projects_list().unwrap().iter().any(|p| p.path == path), "a project now");
        assert!(api.workspaces_list(None).unwrap().iter().any(|w| w.projects.contains(&path)), "in the workspace");
        assert!(super::link_folders(&api, &[dir.join("missing")]).is_err(), "no folder: refused");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Max, Nov 27 17:39 walk (06, 07): Usage is the windows of the plan the thread runs on, the model's own window
    /// only for that model, and nothing for an account nothing was read for.
    #[test]
    fn details_usage_is_the_threads_plan_windows() {
        assert_eq!(labels("acc_claude_work", Some("Fable 5.2")), ["Session", "Weekly", "Weekly | Fable"]);
        assert_eq!(labels("acc_claude_work", Some("Opus 5.5")), ["Session", "Weekly"], "Fable's week does not count Opus");
        assert_eq!(labels("acc_claude_work", None), ["Session", "Weekly", "Weekly | Fable"], "no model known: every window");
        assert_eq!(labels("acc_antigravity", Some("Claude Opus 5.5")), ["Monthly credit limit"], "Gemini's windows do not count Claude");
        assert!(labels("default-claude", Some("Fable 5.2")).is_empty(), "no account read: no number");
        assert!(!super::window_words("Weekly \u{b7} Fable").contains('\u{b7}'), "never a middle dot");
    }
}
