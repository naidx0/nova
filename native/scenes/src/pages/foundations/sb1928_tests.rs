//! Lane SB (Max, Nov 30 19:28): the sidebar's rows as T3 Code's and Reason's, through the real root view on the sample.
//! "Make sure ... it's the same size as threads ... I want that to be consistent" (a channel row is a thread row);
//! "the status dot instead of middle is top right" (the light on the title line, after the time); "You can kind of
//! see a recency or a time to it" (each row's time).

use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use crate::Nova;

fn app(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    nova_kit::motion::run_out();
    cx.update(|w, cx| w.simulate_next_frame(cx));
    cx.run_until_parked();
    (view, cx)
}

fn at(cx: &mut VisualTestContext, sel: String) -> Bounds<Pixels> {
    let sel: &'static str = Box::leak(sel.into_boxed_str());
    cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"))
}

fn f(p: Pixels) -> f32 {
    f32::from(p)
}

/// One row, whatever it lists: a channel (`launch-film`), a thread (`launch-email`) and a Pilot (`Lead`) stand the
/// same height with the same fill, inset from the pitch the same, and a channel and a thread put their title line and
/// second line at the same heights in the row, the second line on the same edge.
#[gpui::test]
fn a_channel_row_is_a_thread_row_in_size_fill_and_lines(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx);
    let row = |cx: &mut VisualTestContext, k: &str| (at(cx, format!("sb-row-{k}")), at(cx, format!("sb-fill-{k}")));
    let (ch, ch_fill) = row(cx, "launch-film");
    let (th, th_fill) = row(cx, "launch-email");
    assert_eq!(ch.size.height, th.size.height, "a channel row is a thread row's height");
    for (name, r, fill) in [("channel", ch, ch_fill), ("thread", th, th_fill)] {
        assert_eq!(f(fill.size.height), f(r.size.height) - 2.0 * nova_shell::sidebar::row::FILL_Y, "{name}: the fill stands in from the pitch");
        assert_eq!(f(fill.top() - r.top()), nova_shell::sidebar::row::FILL_Y, "{name}: the fill centres in its pitch");
        assert_eq!((fill.left(), fill.size.width), (r.left(), r.size.width), "{name}: the fill runs the row's width");
    }
    let lead = at(cx, "sb-fill-Lead".into());
    assert_eq!(lead.size.height, ch_fill.size.height, "a Pilot row's fill is a session row's");
    let line = |cx: &mut VisualTestContext, which: &str, k: &str, r: Bounds<Pixels>| {
        let b = at(cx, format!("sb-{which}-{k}"));
        (f(b.top() - r.top()), f(b.size.height))
    };
    assert_eq!(line(cx, "title-line", "launch-film", ch), line(cx, "title-line", "launch-email", th), "the title line at one height");
    assert_eq!(line(cx, "session-line", "launch-film", ch), line(cx, "session-line", "launch-email", th), "the second line at one height");
    let edge = |cx: &mut VisualTestContext, k: &str, r: Bounds<Pixels>| f(at(cx, format!("sb-session-line-{k}")).left() - r.left());
    assert_eq!(edge(cx, "launch-film", ch), edge(cx, "launch-email", th), "the second line on one edge");
}

/// The light is top right: on the title line, after the row's time, and neither the time nor the light reaches the
/// title. Rows with a mention (`launch-film`) and one waiting on the person (`factory-rules`).
#[gpui::test]
fn the_light_sits_top_right_after_the_time_and_clear_of_the_title(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx);
    for (k, light) in [("launch-film", "sb-mention-launch-film"), ("factory-rules", "sb-dot-needs-factory-rules")] {
        let (title_line, dot, time, title) = (at(cx, format!("sb-title-line-{k}")), at(cx, light.into()), at(cx, format!("sb-time-{k}")), at(cx, format!("ch-{k}-label")));
        let mid = |b: Bounds<Pixels>| f(b.center().y);
        assert!((mid(dot) - mid(title_line)).abs() <= 1.0, "{k}: the light centres on the title line ({} against {})", mid(dot), mid(title_line));
        assert!((mid(time) - mid(title_line)).abs() <= 1.0, "{k}: the time is on the title line");
        assert!(time.right() <= dot.left(), "{k}: the light comes after the time");
        assert!(title.right() <= time.left(), "{k}: the title ends before the time ({:?} against {:?})", title.right(), time.left());
        let session = at(cx, format!("sb-session-line-{k}"));
        assert!(session.top() >= dot.bottom(), "{k}: the second line runs under the light, whole");
    }
}

/// A title too long for its line ends before the time, never under it.
#[gpui::test]
fn a_long_title_gives_way_before_the_time(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    view.update(cx, |v, cx| {
        let ch = v.model.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).find(|c| c.key.as_ref() == "launch-email").unwrap();
        ch.name = "Draft the launch email for every list we have and the press kit too".into();
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.simulate_next_frame(cx));
    let (title, time, row) = (at(cx, "ch-launch-email-label".into()), at(cx, "sb-time-launch-email".into()), at(cx, "sb-row-launch-email".into()));
    assert!(title.right() <= time.left(), "the title ends before the time: {:?} against {:?}", title.right(), time.left());
    assert!(time.right() <= row.right(), "the time stays in its row");
}

/// Each row's time, in its band: the sample's rows were last active now, 5 minutes, 2 hours and 3 days ago, and one on
/// Oct 3.
#[gpui::test]
fn every_row_says_how_long_ago_it_was_active(cx: &mut TestAppContext) {
    let (_view, cx) = app(cx);
    let said: Vec<String> = cx.debug_selectors().into_iter().map(|(n, _)| n.to_string()).filter(|n| n.starts_with("sb-time-") && n.contains(':')).collect();
    for want in ["sb-time-site-launch:now", "sb-time-launch-film:5m", "sb-time-factory-rules:2h", "sb-time-release-notes:3d"] {
        assert!(said.iter().any(|s| s == want), "{want} among {said:?}");
    }
    assert!(said.iter().any(|s| s.starts_with("sb-time-launch-email:Oct ")), "past a week, a date: {said:?}");
}

/// A pinned row keeps its pin in the same top-right slot, on its title line: a channel's before its time, a Pilot's
/// at the end of its name's line.
#[gpui::test]
fn a_pinned_rows_pin_sits_top_right_on_its_title_line(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    view.update(cx, |v, cx| {
        v.model.pinned = vec![Route::Channel("launch-film".into()), Route::Dm("Scout".into())];
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.simulate_next_frame(cx));
    let mid = |b: Bounds<Pixels>| f(b.center().y);
    let (pin, line, time) = (at(cx, "pin-glyph-0".into()), at(cx, "sb-title-line-launch-film".into()), at(cx, "sb-time-launch-film".into()));
    assert!((mid(pin) - mid(line)).abs() <= 1.0, "the channel's pin is on its title line");
    assert!(pin.right() <= time.left(), "the pin comes before the time");
    let (pin, name) = (at(cx, "pin-glyph-1".into()), at(cx, "pin-name-Scout".into()));
    assert!((mid(pin) - mid(name)).abs() <= 1.0, "the Pilot's pin is on its name's line ({} against {})", mid(pin), mid(name));
}

/// One line in Settings says who names threads (Max, Nov 30 19:28: "Make sure Agent's also configured the title"): on
/// the person's data, Providers > Coding apps draws a Thread names card whose one row is "Named by" with its pick, and
/// no other page carries it.
#[gpui::test]
fn coding_apps_says_in_one_row_who_names_threads(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let booted = nova_data::testing::boot_temp("sb1928-namer");
    cx.update(|cx| nova_data::install(booted, cx));
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("agents".into()), Chrome::Mac));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(2400.)));
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let (row, pick) = (at(cx, "thread-namer-row".into()), at(cx, "thread-namer".into()));
    assert!(row.contains(&pick.center()), "the pick sits in the Named by row: {pick:?} in {row:?}");
    let rows = cx.debug_selectors().into_iter().filter(|(n, _)| n == "thread-namer-row").count();
    assert_eq!(rows, 1, "one row");
    assert_eq!(crate::pages::settings::agent_page::OWN_NAMER, "Each thread's coding app", "the default says a coding app, never an agent");
}
