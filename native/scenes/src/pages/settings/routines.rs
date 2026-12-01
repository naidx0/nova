//! Settings > Routines (brand section 18, the workspace pages): one table of routines, a row each with its name, when
//! it runs, who runs it and one switch. Review 8 (Nov 20 2026, "Routines is cluttered ... say which Pilot it belongs to
//! and link there"): a Pilot's name on its row opens that Pilot's Details, where its routines are set up; a routine an
//! agent runs on its own names the agent. Review 9 (the same day): the per-owner cards read as clutter and the one table
//! before them was clearer, so it is one table again, the owner a column on each row, a Pilot's rows first. Under it,
//! what a Pilot on a schedule does while the person is away: how long before its schedule pauses, and how long a
//! question it asks waits before it is declined.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, Button, ButtonKind, Toggle};
use nova_kit::typeface::{line_px, Role};
use nova_kit::u;
use nova_kit::units::sp_2;
use nova_shell::Route;

use crate::pages::automations::data::{Runner, Trigger};

use super::ui::{choice, column, line, meta, row, open_section};

/// The memory dream's name as a routine: the app's own, tidying the notes by itself (DECISIONS, Nov 27).
pub const DREAM: &str = "Memory dreams";
/// A routine's row: one line with room around it (review 9: "give them enough spacing").
pub const ROUTINE_ROW: f32 = 52.0;
/// The columns on a routine's row, from the card's left edge: when it runs (the column every Settings list shares),
/// then who runs it.
pub const WHEN_X: f32 = super::ui::DETAIL_X;
pub const OWNER_X: f32 = WHEN_X + 200.0;

/// The section under the list.
pub const AWAY_TITLE: &str = "While you are away";
/// A Pilot's schedule pauses once nobody has looked at the app for this long (0 hours: never).
pub const PAUSE: [(&str, u32); 5] = [("Never", 0), ("4 hours", 4), ("12 hours", 12), ("1 day", 24), ("3 days", 72)];
pub const PAUSE_LABEL: &str = "Pause a Pilot's schedule after";
/// A question a scheduled run asks waits this long for an answer, then it is declined.
pub const HOLD: [(&str, u32); 5] = [("1 hour", 1), ("4 hours", 4), ("12 hours", 12), ("1 day", 24), ("1 week", 168)];
pub const HOLD_LABEL: &str = "Decline an unanswered question after";

/// The option that stands for `hours`, or the hours in words for a value no option names.
pub fn words(options: &[(&'static str, u32)], hours: u32) -> String {
    options.iter().find(|(_, h)| *h == hours).map(|(w, _)| w.to_string()).unwrap_or_else(|| if hours == 1 { "1 hour".into() } else { format!("{hours} hours") })
}

fn hours_of(options: &[(&'static str, u32)], word: &str) -> Option<u32> {
    options.iter().find(|(w, _)| *w == word).map(|(_, h)| *h)
}

/// The two settings as stored (pause after, decline after), in hours; the core's defaults without a store.
pub fn away(cx: &App) -> (u32, u32) {
    use nova_data::sequence_core::teammates::{DEFAULT_BRAKE_HOURS, DEFAULT_HOLD_HOURS};
    let state = nova_data::api(cx).map(|api| api.routines_state());
    let read = |key: &str, default: u32| state.as_ref().and_then(|s| s[key].as_u64()).map_or(default, |h| h as u32);
    (read("brake_hours", DEFAULT_BRAKE_HOURS), read("hold_hours", DEFAULT_HOLD_HOURS))
}

/// Write a pick of one of the two selects; a refusal is a toast and the select keeps what is stored.
pub fn pick(pause: bool, word: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let done = match (pause, hours_of(if pause { &PAUSE } else { &HOLD }, word)) {
        (true, Some(h)) => api.routines_set_brake(h),
        (false, Some(h)) => api.routines_set_hold(h),
        _ => return,
    };
    if let Err(e) = done {
        nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx);
    }
}

fn away_section(cx: &mut App) -> Div {
    let (pause, hold) = away(cx);
    let names = |o: &[(&'static str, u32)]| o.iter().map(|(w, _)| *w).collect::<Vec<_>>();
    let pause_pick = choice("routines-pause", words(&PAUSE, pause), &names(&PAUSE)).on_pick(|w, window, cx| {
        pick(true, &w, cx);
        window.refresh();
    });
    let hold_pick = choice("routines-hold", words(&HOLD, hold), &names(&HOLD)).on_pick(|w, window, cx| {
        pick(false, &w, cx);
        window.refresh();
    });
    open_section(AWAY_TITLE, None, cx)
        .debug_selector(|| "routines-away".into())
        .child(div().debug_selector(|| "routines-pause".into()).child(line("routines-pause-row", PAUSE_LABEL, pause_pick, false).flush()))
        .child(div().debug_selector(|| "routines-hold".into()).child(line("routines-hold-row", HOLD_LABEL, hold_pick, true).flush()))
}

/// One routine as the page lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Routine {
    pub id: String,
    pub name: String,
    /// When it runs, in a few words ([`when`]).
    pub when: String,
    pub on: bool,
    /// The group it is listed under: its Pilot's name, or the agent's when one runs it on its own.
    pub owner: String,
    /// The Pilot's DM key, which opens its Details; `None` for an agent on its own.
    pub pilot: Option<String>,
}

/// What a Pilot's name on a routine's row says when pointed at.
pub const OPEN_PILOT: &str = "Open Pilot";

/// Who runs a routine an agent runs without a Pilot: the agent's name.
pub fn agent_group(agent: &str) -> String {
    agent.to_string()
}

/// Who a routine belongs to: the group's name and the Pilot's DM key (the sample's Pilots by name, a person's by id).
pub fn owner(r: &Runner) -> (String, Option<String>) {
    match r {
        Runner::Pilot(m) => (m.name().to_string(), Some(m.name().to_string())),
        Runner::Mate(m) => (m.name.to_string(), Some(m.id.to_string())),
        Runner::Model(m) => (agent_group(m.agent_name()), None),
    }
}

/// When a routine runs, short enough for one line: a schedule's days and time, a git event, and a webhook or an email
/// by its kind (their path and address are on the routine's own page).
pub fn when(t: &Trigger) -> String {
    match t {
        Trigger::Webhook(_) => "On a webhook".into(),
        Trigger::Email(_) => "On an email".into(),
        _ => t.summary(),
    }
}

/// What the page lists, in the store's order.
pub fn rows(cx: &mut App) -> Vec<Routine> {
    let store = crate::pages::automations::store::store(cx);
    store
        .read(cx)
        .items
        .iter()
        .map(|a| {
            let (owner, pilot) = owner(&a.runner);
            Routine { id: a.id.clone(), name: a.name.clone(), when: when(&a.trigger), on: a.enabled, owner, pilot }
        })
        .collect()
}

/// The routines grouped by who runs them: the Pilots first, then agents on their own, each in the order it is first met.
pub fn groups(list: Vec<Routine>) -> Vec<(String, Option<String>, Vec<Routine>)> {
    let mut out: Vec<(String, Option<String>, Vec<Routine>)> = vec![];
    for r in list {
        match out.iter_mut().find(|g| g.0 == r.owner) {
            Some(g) => g.2.push(r),
            None => out.push((r.owner.clone(), r.pilot.clone(), vec![r])),
        }
    }
    nova_data::sequence_core::sort::by_key(&mut out, |g| g.1.is_none());
    out
}

/// Open the Pilot whose DM key is `key` with its Details out, where its routines are set up.
pub fn open_pilot(key: &str, window: &mut Window, cx: &mut App) {
    let view = crate::chat::thread(&format!("dm:{key}"), cx);
    view.update(cx, |v, cx| {
        if !v.details_open {
            v.toggle_details(cx);
        }
    });
    nova_kit::overlays::close(window, cx);
    super::navigate(Route::Dm(key.to_string().into()), window, cx);
}

/// The memory dream's row: its name, how often it runs and the model it read the notes with in the table's columns,
/// what the last dream did and when on the line under them, and the switch that stops it running by itself.
fn dream_row(cx: &mut App) -> Div {
    let d = super::memory::dream(cx);
    let toggle = Toggle::new("routine-sw-dream", d.on).on_change(|on, w, cx| {
        if let Err(e) = super::memory::set_dream(on, cx) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not change that").detail(e), cx);
        }
        w.refresh();
    });
    let said = d.line();
    // With a last run it is a two-line row of the group card: the line under the name a detail gap below it, the row
    // the card's two-line height. The when, the model and the switch stay on the name's line, as on every routine.
    let (name, under) = (line_px(super::ui::ROW_LABEL), line_px(Role::META));
    let held = name + card::DETAIL_GAP + under;
    let air = ((super::ui::GROUP_TWO_LINE_H.max(held + 2. * sp_2) - held) / 2.).floor();
    let top = row("routine-dream-row", DREAM)
        .flush()
        .height(if said.is_empty() { ROUTINE_ROW } else { 2. * air + name })
        .col(WHEN_X, meta(d.every.clone(), cx))
        .col(OWNER_X, meta(d.model.clone().unwrap_or_default(), cx))
        .right(div().debug_selector(|| "routine-dream-switch".into()).child(toggle));
    div().debug_selector(|| "routine-dream".into()).flex().flex_col().child(top).when(!said.is_empty(), |c| {
        c.child(div().debug_selector(|| "routine-dream-line".into()).mt(u(card::DETAIL_GAP - air)).px(u(super::ui::ROW_PAD)).pb(u(air)).child(meta(said, cx)))
    })
}

pub fn page(_window: &mut Window, cx: &mut App) -> Div {
    let list = rows(cx);
    let open = Button::setting(ElementId::Name("routines-open".into()), "Manage routines", ButtonKind::Secondary).icon("arrow-up-right").on_click(|_, w, cx| {
        nova_kit::overlays::close(w, cx);
        super::navigate(Route::Automations, w, cx);
    });
    let col = column("Routines", Some(div().debug_selector(|| "routines-open".into()).child(open).into_any_element()), cx);
    // The memory dream is always one of them, so the table is never empty.
    let mut table = open_section("All routines", None, cx).debug_selector(|| "routines-table".into());
    let all: Vec<Routine> = groups(list).into_iter().flat_map(|g| g.2).collect();
    let count = all.len();
    for (i, r) in all.into_iter().enumerate() {
        let key = r.id.clone();
        let toggle = Toggle::new(ElementId::Name(format!("routine-sw-{}", r.id).into()), r.on).on_change(move |on, w, cx| {
            let store = crate::pages::automations::store::store(cx);
            store.update(cx, |s, cx| s.set_enabled(&key, on, cx));
            w.refresh();
        });
        let sel = format!("routine-owner-{i}");
        let who = match r.pilot {
            Some(pilot) => {
                let id = ElementId::Name(sel.clone().into());
                div()
                    .debug_selector(move || sel)
                    .id(ElementId::Name(format!("routine-owner-tip-{i}").into()))
                    .tooltip(nova_kit::overlays::Tooltip::text(OPEN_PILOT))
                    .child(Button::quiet_text(id, r.owner.clone()).arrow().on_click(move |_, w, cx| open_pilot(&pilot, w, cx)))
                    .into_any_element()
            }
            None => super::ui::meta(r.owner.clone(), cx).debug_selector(move || sel).into_any_element(),
        };
        let when = super::ui::meta(r.when.clone(), cx);
        let sel = format!("routine-row-{i}");
        table = table.child(
            div().debug_selector(move || sel).child(row(ElementId::Name(format!("routine-{}", r.id).into()), r.name).flush().height(ROUTINE_ROW).col(WHEN_X, when).col(OWNER_X, who).right(toggle).last(i + 1 == count)),
        );
    }
    let col = col.child(super::ui::lead(table.child(dream_row(cx))));
    col.child(super::ui::gap(super::ui::CARD_GAP, away_section(cx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every routine the store holds is one row, and the page is reachable from the settings list.
    #[gpui::test]
    fn every_routine_is_a_row_with_its_switch(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let list = vcx.update(|_, cx| rows(cx));
        assert!(!list.is_empty(), "the sample has routines");
        for i in 0..list.len() {
            let sel: &'static str = Box::leak(format!("routine-row-{i}").into_boxed_str());
            assert!(vcx.debug_bounds(sel).is_some(), "routine {i} ({}) has its row", list[i].name);
        }
        assert!(vcx.debug_bounds(Box::leak(format!("routine-row-{}", list.len()).into_boxed_str())).is_none(), "and no row more");
        assert!(vcx.debug_bounds("routines-open").is_some(), "the way to the Routines page");
        // Turning one off through the store is what the row then shows.
        let (id, was) = (list[0].id.clone(), list[0].on);
        vcx.update(|_, cx| {
            let store = crate::pages::automations::store::store(cx);
            store.update(cx, |s, cx| s.set_enabled(&id, !was, cx));
        });
        assert_eq!(vcx.update(|_, cx| rows(cx))[0].on, !was, "the row reads the store");
        assert!(crate::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter()).any(|r| r.0 == "routines" && r.3 == "Routines"), "Routines is in the settings list");
    }

    /// Review 8 (Nov 20 2026, "Routines is cluttered ... say which Pilot it belongs to and link there"): every routine
    /// names who runs it, a Pilot's name links to the Pilot and an agent's does not, the Pilots' routines come first, and
    /// a webhook or an email reads by its kind, not its path or address. Contract change (review 9, the same day: the
    /// per-owner cards read as clutter, the one table before them was clearer): every routine is a row of one table,
    /// 52 tall, its when and its owner each in a column lined up down the table; there is no card per owner.
    #[gpui::test]
    fn routines_are_one_table_each_row_naming_who_runs_it(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let list = vcx.update(|_, cx| rows(cx));
        let gs = groups(list.clone());
        let pilots = gs.iter().take_while(|g| g.1.is_some()).count();
        assert!(pilots >= 2 && pilots < gs.len(), "control: the sample has Pilots' routines and an agent's: {gs:?}");
        let ordered: Vec<Routine> = gs.iter().flat_map(|g| g.2.clone()).collect();
        assert_eq!(ordered.len(), list.len(), "every routine is drawn once");
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let table = vcx.debug_bounds("routines-table").expect("one table");
        assert!(vcx.debug_bounds("routines-group-0").is_none(), "no card per owner");
        let mut when_x = None;
        let mut owner_x = None;
        let mut seen_agent = false;
        for (i, r) in ordered.iter().enumerate() {
            let row = vcx.debug_bounds(leak(format!("routine-row-{i}"))).unwrap_or_else(|| panic!("{} is drawn", r.name));
            assert!(row.top() >= table.top() && row.bottom() <= table.bottom(), "{} sits in the one table", r.name);
            assert!((row.size.height - gpui::px(ROUTINE_ROW)).abs() <= gpui::px(1.), "{}: {:?}", r.name, row.size.height);
            let when = vcx.debug_bounds(leak(format!("routine-{}-col-0", r.id))).expect("when");
            let owner = vcx.debug_bounds(leak(format!("routine-owner-{i}"))).expect("who runs it");
            assert_eq!(*when_x.get_or_insert(when.left()), when.left(), "{}: when lines up", r.name);
            assert_eq!(*owner_x.get_or_insert(owner.left()), owner.left(), "{}: the owner lines up", r.name);
            // Contract change (Nov 27 walk): the table's rows sit in a group card, so its columns keep the row padding.
            assert!((when.left() - row.left() - gpui::px(WHEN_X + crate::pages::settings::ui::ROW_PAD)).abs() <= gpui::px(0.5), "when sits in the shared column");
            assert!(owner.left() > when.left(), "the owner after when");
            assert!(!r.when.contains("POST") && !r.when.contains('@'), "{}: {}", r.name, r.when);
            seen_agent |= r.pilot.is_none();
            assert!(!(seen_agent && r.pilot.is_some()), "{}: the Pilots' routines come first", r.name);
        }
        let scout = gs.iter().find(|g| g.0 == "Scout").expect("control: Scout runs routines in the sample");
        assert!(scout.2.iter().any(|r| r.when == "On a webhook") && scout.2.iter().any(|r| r.when == "On an email"), "{scout:?}");
        assert!(gs.iter().filter(|g| g.1.is_none()).all(|g| !g.0.contains("without")), "an agent's routines name the agent, plainly");
    }

    /// The memory dream is a routine of the table (DECISIONS, Nov 27: "a routine the person can see and turn off"):
    /// its row names it, says how often it runs and the model it read the notes with in the table's columns, what the
    /// last dream did and when on the line under them, and its switch turns the dreams off and on again.
    #[gpui::test]
    fn the_memory_dream_is_a_routine_with_its_last_run_and_its_switch(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let table = vcx.debug_bounds("routines-table").expect("one table");
        let row = vcx.debug_bounds("routine-dream").expect("the dream's row");
        assert!(row.top() >= table.top() && row.bottom() <= table.bottom(), "the dream sits in the one table");
        let d = vcx.update(|_, cx| crate::pages::settings::memory::dream(cx));
        assert_eq!((d.on, d.line().as_str(), d.model.as_deref()), (true, "Merged 3 notes, removed 2 about finished work, 2h ago", Some("Haiku 5.5")), "the sample's last dream");
        let line = vcx.debug_bounds("routine-dream-line").expect("what it did, under its name");
        // A two-line row of the card: the line a detail gap under the name, the row the card's two-line height.
        let name = vcx.debug_bounds("routine-dream-row-title").expect("its name");
        let gap = f32::from(line.top() - name.bottom());
        assert!((gap - card::DETAIL_GAP).abs() <= 1.0, "the line {gap} under the name");
        let whole = f32::from(row.size.height);
        assert!((whole - super::super::ui::GROUP_TWO_LINE_H).abs() <= 1.0, "a two-line row: {whole}");
        // Its when and its model stand in the columns every routine's when and owner stand in.
        let first = vcx.update(|_, cx| rows(cx))[0].id.clone();
        let col = |vcx: &mut gpui::VisualTestContext, s: String| vcx.debug_bounds(Box::leak(s.into_boxed_str())).expect("a column").left();
        assert_eq!(col(vcx, "routine-dream-row-col-0".into()), col(vcx, format!("routine-{first}-col-0")), "when lines up");
        assert_eq!(col(vcx, "routine-dream-row-col-1".into()), col(vcx, format!("routine-{first}-col-1")), "the model lines up with the owners");
        let switch = vcx.debug_bounds("routine-dream-switch").expect("its switch");
        vcx.simulate_click(switch.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| crate::pages::settings::memory::dream(cx)).on, "the switch turns the dreams off");
        let switch = vcx.debug_bounds("routine-dream-switch").expect("its switch");
        vcx.simulate_click(switch.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| crate::pages::settings::memory::dream(cx)).on, "and on again");
    }

    /// A Pilot's name on a routine's row opens that Pilot; an agent's name is words only.
    #[gpui::test]
    fn a_pilots_name_on_a_routine_opens_the_pilot(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let gs = groups(vcx.update(|_, cx| rows(cx)));
        let i = gs.iter().take_while(|g| g.0 != "Lead").map(|g| g.2.len()).sum::<usize>();
        assert_eq!(gs.iter().find(|g| g.0 == "Lead").and_then(|g| g.1.clone()).as_deref(), Some("Lead"), "control: Lead runs a routine");
        let at = vcx.debug_bounds(Box::leak(format!("routine-owner-{i}").into_boxed_str())).expect("Lead's name on its routine");
        vcx.simulate_click(at.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), Route::Dm("Lead".into()), "the click opens Lead");
    }

    /// The link opens the Pilot's DM with its Details out, where its routines are set up.
    #[gpui::test]
    fn open_pilot_lands_on_the_pilots_details(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| crate::chat::has_thread("dm:Lead", cx)) || !vcx.update(|_, cx| crate::chat::thread("dm:Lead", cx).read(cx).details_open), "control: Lead's Details are not out");
        vcx.update(|w, cx| open_pilot("Lead", w, cx));
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), Route::Dm("Lead".into()), "the Pilot's DM");
        assert!(vcx.update(|_, cx| crate::chat::thread("dm:Lead", cx).read(cx).details_open), "with its Details out");
        // Opened again with Details already out, they stay out.
        vcx.update(|w, cx| open_pilot("Lead", w, cx));
        assert!(vcx.update(|_, cx| crate::chat::thread("dm:Lead", cx).read(cx).details_open));
    }

    /// A stored value reads as its option, and one no option names reads as its hours.
    #[test]
    fn hours_read_as_their_option() {
        assert_eq!(words(&PAUSE, 0), "Never");
        assert_eq!(words(&PAUSE, 12), "12 hours");
        assert_eq!(words(&HOLD, 168), "1 week");
        assert_eq!(words(&HOLD, 6), "6 hours");
        assert_eq!(words(&HOLD, 1), "1 hour");
        for (w, h) in PAUSE.iter().chain(&HOLD) {
            assert!(hours_of(&PAUSE, w) == Some(*h) || hours_of(&HOLD, w) == Some(*h));
        }
    }

    /// On the real back end the page shows the stored hours, and a pick writes them: the schedule's pause and how
    /// long a question waits.
    #[gpui::test]
    fn the_away_settings_read_and_write_the_store(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("routines-away"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        assert_eq!(cx.update(|cx| away(cx)), (12, 4), "the core's defaults");
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("routines".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("routines-pause").is_some() && vcx.debug_bounds("routines-hold").is_some(), "both rows are drawn");
        vcx.update(|_, cx| pick(true, "3 days", cx));
        vcx.update(|_, cx| pick(false, "1 week", cx));
        assert_eq!(vcx.update(|_, cx| away(cx)), (72, 168));
        let state = api.routines_state();
        assert_eq!((state["brake_hours"].as_u64(), state["hold_hours"].as_u64()), (Some(72), Some(168)));
        vcx.update(|_, cx| pick(true, "Never", cx));
        assert_eq!(api.routines_state()["brake_hours"].as_u64(), Some(0), "Never turns the pause off");
        vcx.update(|_, cx| pick(true, "Sometimes", cx));
        assert_eq!(api.routines_state()["brake_hours"].as_u64(), Some(0), "a word that is no option writes nothing");
    }
}
