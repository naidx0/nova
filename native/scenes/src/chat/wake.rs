//! A Pilot's own schedule in its Details pane. A Pilot made to wake on a clock ("every morning") carries a routine in
//! the core; this is where the person sees when it wakes and how its last run went, switches it off or on, and opens
//! a recent run's thread.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::teammates::{Routine, RoutineRun};
use nova_kit::controls::card::title_detail;
use nova_kit::controls::Toggle;
use nova_kit::overlays::{self, menu::Lead, MenuEntry, MenuItem, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_1, sp_2, sp_3, sp_4};
use nova_kit::{u, ActiveTheme};
use nova_shell::Route;

use super::details::{last_run, row, LOOP_H};
use super::view::ThreadView;

/// The row's title.
pub const TITLE: &str = "Wakes on a schedule";
/// The runs menu: its id, width and the most runs it lists.
pub const MENU: &str = "details-wake-runs";
const MENU_W: f32 = 240.;
pub const RUNS: usize = 6;

/// One past run as the menu lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// "Today 9:00 AM".
    pub when: SharedString,
    /// "Done", "Failed", "Running" or "Skipped".
    pub word: &'static str,
    pub thread: Option<i64>,
}

/// The Pilot's schedule as its row reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wake {
    /// "Weekdays 9:00 AM", "Hourly", "Every 30 minutes".
    pub every: SharedString,
    pub enabled: bool,
    /// "Succeeded 50m ago", "Failed 3d ago", "Skipped 2h ago", "Running now", "Paused" or "Not run yet": the words
    /// [`last_run`] turns into a glyph and the rest.
    pub last: SharedString,
    /// Newest first, at most [`RUNS`].
    pub runs: Vec<Run>,
    /// The stored routine the switch writes back (`None` in samples).
    pub stored: Option<Routine>,
}

const DAY_NAMES: [&str; 7] = ["Sundays", "Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays"];
const DAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// When a routine runs, in the routines list's words. `None` for one that wakes on no clock.
pub fn every(r: &Routine) -> Option<String> {
    every_in(r, nova_kit::platform::clock_24())
}

/// [`every`] with the clock's style given.
pub fn every_in(r: &Routine, h24: bool) -> Option<String> {
    if let Some(at) = &r.at {
        let (h, m) = at.time.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))?;
        let clock = nova_kit::platform::clock_in(h, m, h24);
        let mut days: Vec<u8> = at.weekdays.iter().copied().filter(|d| *d < 7).collect();
        days.sort_unstable();
        days.dedup();
        let when = match days.as_slice() {
            [] => "Daily".to_string(),
            all if all.len() == 7 => "Daily".to_string(),
            [1, 2, 3, 4, 5] => "Weekdays".to_string(),
            [0, 6] => "Weekends".to_string(),
            [d] => DAY_NAMES[*d as usize].to_string(),
            some => some.iter().map(|d| DAYS[*d as usize]).collect::<Vec<_>>().join(" "),
        };
        return Some(format!("{when} {clock}"));
    }
    match r.every_minutes? {
        60 => Some("Hourly".into()),
        m if m % 60 == 0 => Some(format!("Every {} hours", m / 60)),
        1 => Some("Every minute".into()),
        m => Some(format!("Every {m} minutes")),
    }
}

/// How long ago `at` was: "just now", "12m ago", "3h ago", "2d ago".
fn ago(at: i64, now: i64) -> String {
    match nova_data::peers::age(at, now).as_str() {
        "now" => "just now".into(),
        a => format!("{a} ago"),
    }
}

/// The row's last-run words from the newest run.
pub fn last_words(enabled: bool, newest: Option<&RoutineRun>, now: i64) -> String {
    let Some(r) = newest.filter(|_| enabled) else { return if enabled { "Not run yet" } else { "Paused" }.into() };
    match r.status.as_str() {
        "running" => "Running now".into(),
        "failed" => format!("Failed {}", ago(r.started_at, now)),
        "skipped" => format!("Skipped {}", ago(r.started_at, now)),
        _ => format!("Succeeded {}", ago(r.started_at, now)),
    }
}

fn word(status: &str) -> &'static str {
    match status {
        "running" => "Running",
        "failed" => "Failed",
        "skipped" => "Skipped",
        _ => "Done",
    }
}

/// The row for a stored routine and its runs (newest first); `None` when the routine wakes on no clock.
pub fn of(r: &Routine, runs: &[RoutineRun], now: i64) -> Option<Wake> {
    Some(Wake {
        every: every(r)?.into(),
        enabled: r.enabled,
        last: last_words(r.enabled, runs.first(), now).into(),
        runs: runs.iter().take(RUNS).map(|x| Run { when: crate::pages::home::backend::stamp(x.started_at, now).into(), word: word(&x.status), thread: x.thread_id }).collect(),
        stored: Some(r.clone()),
    })
}

/// The sample Pilot's schedule (scenes and tests without a store).
pub fn sample() -> Wake {
    let run = |when: &str, word: &'static str| Run { when: when.to_string().into(), word, thread: None };
    Wake { every: "Weekdays 9:00 AM".into(), enabled: true, last: "Succeeded 2h ago".into(), runs: vec![run("Today 9:00 AM", "Done"), run("Yesterday 9:00 AM", "Done"), run("Nov 17, 9:00 AM", "Failed")], stored: None }
}

/// The open DM's Pilot's schedule: the store's when the app has one, else the sample's.
pub fn load(v: &ThreadView, cx: &App) -> Option<Wake> {
    let Some(api) = nova_data::api(cx) else { return Some(sample()) };
    let id = v.model.real.as_ref().and_then(|r| r.teammate.clone())?;
    let mate = api.teammates_list(None).ok()?.into_iter().find(|t| t.id == id)?;
    let runs = api.routine_runs(Some(id), Some(RUNS)).unwrap_or_default();
    of(mate.routine.as_ref()?, &runs, nova_data::now_ms())
}

/// The runs menu's rows: when each ran and how it ended; one with a thread opens it.
pub fn entries(w: &Wake) -> Vec<MenuEntry> {
    let mut rows = vec![MenuEntry::Label("Recent runs".into())];
    rows.extend(w.runs.iter().enumerate().map(|(i, r)| {
        let glyph = match r.word {
            "Failed" => nova_kit::icons::FAILED,
            // A menu row holds still: a run going on is its play glyph (the eyes are for a live row, BRAND 4).
            "Running" => "play",
            "Skipped" => "clock",
            _ => "check",
        };
        let item = MenuItem::new(format!("run{i}"), Lead::Icon(glyph), r.when.clone()).hint(r.word);
        MenuEntry::Item(match r.thread {
            Some(t) => item.on_select(move |w, cx| crate::pages::surfaces::go(Route::Channel(crate::real::thread_key(t).into()), w, cx)),
            None => item,
        })
    }));
    rows
}

impl ThreadView {
    /// The schedule's switch: the row flips at once and the Pilot's routine is switched on or off in the core.
    pub fn set_wake(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(w) = self.details_wake.as_mut() else { return };
        w.enabled = on;
        let id = self.model.real.as_ref().and_then(|r| r.teammate.clone());
        if let (Some(r), Some(api), Some(id)) = (w.stored.clone(), nova_data::api(cx), id) {
            match api.teammate_routine_set(id, Some(Routine { enabled: on, ..r })) {
                Ok(_) => self.details_wake = load(self, cx),
                Err(e) => {
                    self.details_wake = load(self, cx);
                    overlays::toast(Toast::error(nova_data::plain_error(&e).0), cx);
                }
            }
        } else if !on {
            w.last = "Paused".into();
        }
        cx.notify();
    }
}

/// The schedule's row, the first of the pane's Routines block: when it wakes, how the last run went, its switch. A
/// click opens its recent runs.
pub fn wake_row(w: &Wake, view: &Entity<ThreadView>, window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let ink = if w.enabled { t.text1 } else { t.text3 };
    let (glyph, rest) = last_run(&w.last);
    let (on, v2, menu) = (w.enabled, view.clone(), w.clone());
    let switch = div()
        .debug_selector(move || format!("details-wake-switch-{}", if on { "on" } else { "off" }))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(Toggle::new("details-wake-run", on).on_change(move |next, _, cx| v2.update(cx, |v, cx| v.set_wake(next, cx))));
    let has_runs = !w.runs.is_empty();
    row("details-wake".into(), true, cx)
        .id("details-wake-row")
        .h(u(LOOP_H))
        .when(has_runs, |d| d.cursor_pointer().on_click(move |e, window, cx| {
            overlays::context::open_at(MENU, e.position(), MENU_W, entries(&menu), window, cx);
        }))
        .child(
            title_detail(
                label(TITLE, Role::SECONDARY, ink).pb(u(sp_1)).whitespace_nowrap().text_ellipsis().overflow_hidden(),
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(sp_3))
                        .min_w_0()
                        .overflow_hidden()
                        .child(label(w.every.clone(), Role::CAPTION, t.text2).pb(u(sp_1)).flex_none().debug_selector(|| "details-wake-every".into()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(u(sp_2))
                                .min_w_0()
                                .child(div().flex_none().debug_selector(move || format!("details-wake-last-{glyph}")).child(nova_kit::controls::state_icon(glyph, 12., t.text3, window, cx)))
                                .child(label(rest.to_string(), Role::CAPTION, t.text3).pb(u(sp_1)).whitespace_nowrap().text_ellipsis().overflow_hidden().debug_selector(|| "details-wake-last".into())),
                        ),
                ),
            )
            .flex_1()
            .min_w_0(),
        )
        .child(div().flex().items_center().gap(u(sp_4)).child(switch))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_data::sequence_core::teammates::At;

    fn at(time: &str, weekdays: Vec<u8>) -> Routine {
        Routine { at: Some(At { time: time.into(), weekdays, since: None }), enabled: true, ..Routine::default() }
    }

    fn run(status: &str, started_at: i64) -> RoutineRun {
        RoutineRun { id: 1, teammate: "p".into(), trigger: "every".into(), status: status.into(), thread_id: Some(7), note: String::new(), started_at, ended_at: None }
    }

    /// The schedule reads in the routines list's words; a routine that wakes on an event has no schedule row.
    #[test]
    fn a_schedule_reads_as_the_routines_list_says_it() {
        assert_eq!(every_in(&at("09:00", vec![]), false).as_deref(), Some("Daily 9:00 AM"));
        assert_eq!(every_in(&at("09:00", vec![5, 1, 3, 2, 4]), false).as_deref(), Some("Weekdays 9:00 AM"));
        assert_eq!(every_in(&at("17:30", vec![1]), false).as_deref(), Some("Mondays 5:30 PM"));
        assert_eq!(every_in(&at("17:30", vec![1]), true).as_deref(), Some("Mondays 17:30"));
        assert_eq!(every_in(&at("08:00", vec![0, 6]), false).as_deref(), Some("Weekends 8:00 AM"));
        assert_eq!(every_in(&at("08:00", vec![1, 3]), false).as_deref(), Some("Mo We 8:00 AM"));
        let minutes = |m| Routine { every_minutes: Some(m), enabled: true, ..Routine::default() };
        assert_eq!(every(&minutes(60)).as_deref(), Some("Hourly"));
        assert_eq!(every(&minutes(30)).as_deref(), Some("Every 30 minutes"));
        assert_eq!(every(&minutes(180)).as_deref(), Some("Every 3 hours"));
        assert_eq!(every(&Routine { on: Some("app_start".into()), enabled: true, ..Routine::default() }), None);
        assert_eq!(every(&at("nine", vec![])), None, "a time that is not a time draws no row");
    }

    /// The last-run words name how the newest run ended; a switched-off schedule is Paused whatever ran before.
    #[test]
    fn the_last_run_says_how_it_ended() {
        let now = 10 * 3_600_000;
        assert_eq!(last_words(true, None, now), "Not run yet");
        assert_eq!(last_words(true, Some(&run("done", now - 2 * 3_600_000)), now), "Succeeded 2h ago");
        assert_eq!(last_words(true, Some(&run("failed", now - 5 * 60_000)), now), "Failed 5m ago");
        assert_eq!(last_words(true, Some(&run("skipped", now - 60_000)), now), "Skipped 1m ago");
        assert_eq!(last_words(true, Some(&run("running", now)), now), "Running now");
        assert_eq!(last_words(false, Some(&run("done", now)), now), "Paused");
        // Contract change (owner, Nov 30 walk r6: the hand "just doesn't fit" for needs you): the exclamation is Needs
        // you's now, so a failed run wears the circle with an x (was alert-circle).
        for (words, glyph) in [("Succeeded 2h ago", "check"), ("Failed 5m ago", "x-circle"), ("Paused", "pause"), ("Running now", "spinner"), ("Skipped 1m ago", "clock"), ("Not run yet", "clock")] {
            assert_eq!(last_run(words).0, glyph, "{words}");
        }
    }

    /// On the real back end: a Pilot that wakes on a message has no schedule row; one that wakes on a clock shows when
    /// and how its last run went; the switch pauses the routine in the store and the row says so, and switches it back.
    #[gpui::test]
    fn a_pilots_schedule_shows_in_details_and_its_switch_pauses_it(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::teammates::Draft;
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_fakes("wake-row"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        let key = match crate::real::route_of(&api, dm) {
            Route::Dm(m) => format!("dm:{m}"),
            other => panic!("the Pilot's DM opens as a DM: {other:?}"),
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread(&key), cx));
        view.update(cx, |v, cx| v.toggle_details(cx));
        assert_eq!(view.read_with(cx, |v, _| v.details_wake.clone()), None, "a Pilot that wakes on a message has no schedule");
        view.update(cx, |v, cx| v.toggle_details(cx));

        let stored = || api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap().routine;
        api.teammate_routine_set(mate.id.clone(), Some(Routine { prompt: "Check the launch pages".into(), ..at("09:00", vec![1, 2, 3, 4, 5]) })).unwrap();
        {
            let s = api.store.lock().unwrap();
            let run = s.begin_routine_run(&mate.id, "every", "running", "").unwrap();
            s.end_routine_run(run, "done", "").unwrap();
        }
        view.update(cx, |v, cx| v.toggle_details(cx));
        let w = view.read_with(cx, |v, _| v.details_wake.clone()).expect("the schedule's row");
        assert!(w.every.starts_with("Weekdays "), "{}", w.every);
        assert_eq!((w.enabled, w.last.as_ref(), w.runs.len(), w.runs[0].word), (true, "Succeeded just now", 1, "Done"));
        cx.run_until_parked();
        assert!(cx.debug_bounds("details-wake").is_some(), "it is drawn in the pane");
        assert!(cx.debug_bounds("details-wake-switch-on").is_some());

        view.update(cx, |v, cx| v.set_wake(false, cx));
        assert_eq!(stored().map(|r| r.enabled), Some(false), "the routine is switched off in the store");
        assert_eq!(view.read_with(cx, |v, _| v.details_wake.as_ref().map(|w| (w.enabled, w.last.to_string()))), Some((false, "Paused".into())));
        cx.run_until_parked();
        assert!(cx.debug_bounds("details-wake-switch-off").is_some());
        view.update(cx, |v, cx| v.set_wake(true, cx));
        assert_eq!(stored().map(|r| (r.enabled, r.at.map(|a| a.weekdays))), Some((true, Some(vec![1, 2, 3, 4, 5]))), "and on again, on the same schedule");
        assert_eq!(view.read_with(cx, |v, _| v.details_wake.as_ref().map(|w| w.last.to_string())).as_deref(), Some("Succeeded just now"));
    }

    /// The row keeps at most `RUNS` runs, newest first, and each run with a thread can be opened.
    #[test]
    fn the_runs_menu_lists_the_newest_runs() {
        let now = 100 * 3_600_000;
        let runs: Vec<RoutineRun> = (0..9).map(|i| run(if i == 1 { "failed" } else { "done" }, now - i * 3_600_000)).collect();
        let w = of(&at("09:00", vec![]), &runs, now).unwrap();
        assert_eq!(w.runs.len(), RUNS);
        assert_eq!((w.runs[0].word, w.runs[1].word), ("Done", "Failed"));
        let rows = entries(&w);
        assert!(matches!(&rows[0], MenuEntry::Label(l) if l.as_ref() == "Recent runs"));
        assert_eq!(rows.len(), RUNS + 1);
    }
}
