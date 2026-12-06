//! Every interaction the person can make, counted in work, not milliseconds (interaction speed
//! everywhere, locked by tests). The subject set is derived, never hand-listed:
//! - page switches: every distinct route the scene registry draws (pages, settings pages, threads, panes);
//! - settings: every value the settings store holds, set through the real save path on the person's data;
//! - looks: every theme choice and text size, plus the compact sidebar, on one route of each kind the registry has;
//! - drag-select: on every registry route that paints a selectable run, a drag across its first wide run.
//!
//! The budgets count work: lists the settings state reads on the UI thread (none, ever), page-column builds per
//! interaction, and builds on idle frames once the interaction has settled (none: a settled page costs nothing).
//! Counts do not flake under parallel nextest the way wall-clock caps do. Prints one `BUDGET` line per class.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_scenes::pages::foundations::settings::{choose_theme, ThemeChoice};
use nova_scenes::pages::settings::data::{Val, MAIN};
use nova_scenes::pages::settings::state;
use nova_scenes::{page_renders, Nova, SCENES};
use nova_shell::{Chrome, Route};

/// How far the clock jumps after an interaction's first frame: past the longest transition (the 260 ms theme
/// crossfade, a page's fade-in). Jumping instead of drawing every 16 ms frame keeps each case to a handful of draws, so
/// the derived set stays complete and the suite stays cheap on every push (perf_ui.rs draws the crossfade frame by frame).
const SETTLE_MS: u64 = 600;
/// Idle frames drawn after the settle; none of them may build the page.
const IDLE_FRAMES: usize = 2;
/// Frames after the jump an interaction may still build on before it rests (a layout that settles a frame
/// later). Past this the case counts as never resting.
const LATE_FRAMES: usize = 4;
/// Page builds one interaction may cost: the first frame, the settled frame, and up to three late frames
/// (Home and Tokens take two late frames today; see the PR). More means a loop or a feedback redraw.
const MAX_BUILDS: usize = 5;

struct Clock {
    t0: Instant,
    ms: u64,
}

impl Clock {
    fn new() -> Self {
        let t0 = Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        Clock { t0, ms: 0 }
    }
    fn tick(&mut self, cx: &mut VisualTestContext) {
        self.step(cx, 16);
    }
    fn step(&mut self, cx: &mut VisualTestContext, ms: u64) {
        self.ms += ms;
        nova_kit::motion::set_virtual_now(Some(self.t0 + Duration::from_millis(self.ms)));
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        // A theme crossfade steps on the display's frames (it stepped on a timer this clock moved): deliver the frame
        // while one runs, so it lands within the jump as it did.
        if cx.update(|_, cx| nova_kit::theme::fading(cx)) {
            cx.update(|w, cx| w.simulate_next_frame(cx));
        }
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        nova_kit::motion::set_virtual_now(None);
    }
}

/// One interaction's cost: page builds while it settles, builds on the idle frames after, lists read.
#[derive(Default, Clone, Copy)]
struct Cost {
    ms: u128,
    builds: usize,
    idle_builds: usize,
    reads: usize,
}

fn measure(clock: &mut Clock, cx: &mut VisualTestContext, act: impl FnOnce(&mut VisualTestContext)) -> Cost {
    let (b0, r0) = (page_renders(), state::reloads());
    let started = Instant::now();
    act(cx);
    clock.tick(cx);
    clock.step(cx, SETTLE_MS);
    for _ in 0..LATE_FRAMES {
        let b = page_renders();
        clock.tick(cx);
        if page_renders() == b {
            break;
        }
    }
    let b1 = page_renders();
    for _ in 0..IDLE_FRAMES {
        clock.tick(cx);
    }
    Cost { ms: started.elapsed().as_millis(), builds: b1 - b0, idle_builds: page_renders() - b1, reads: state::reloads() - r0 }
}

/// Per class: how many interactions, the worst one, and the ones over budget.
#[derive(Default)]
struct Tally {
    n: usize,
    worst: Cost,
    worst_what: String,
    over: Vec<String>,
}

impl Tally {
    fn add(&mut self, what: String, c: Cost) {
        eprintln!("CASE {what} ms={} builds={} idle_builds={} list_reads={}", c.ms, c.builds, c.idle_builds, c.reads);
        self.count(what, c);
    }
    /// Adds without printing (a second tally of cases already printed).
    fn count(&mut self, what: String, c: Cost) {
        self.n += 1;
        if c.builds >= self.worst.builds {
            self.worst_what = what.clone();
        }
        self.worst.builds = self.worst.builds.max(c.builds);
        self.worst.idle_builds = self.worst.idle_builds.max(c.idle_builds);
        self.worst.reads = self.worst.reads.max(c.reads);
        if c.reads > 0 || c.idle_builds > 0 || c.builds > MAX_BUILDS {
            self.over.push(format!("{what}: builds={} idle_builds={} list_reads={}", c.builds, c.idle_builds, c.reads));
        }
    }
    fn report(&self, class: &str) {
        println!(
            "BUDGET {class} interactions={} worst_builds={} ({}) worst_idle_builds={} worst_list_reads={} over={}",
            self.n,
            self.worst.builds,
            self.worst_what,
            self.worst.idle_builds,
            self.worst.reads,
            self.over.len()
        );
    }
}

fn window(cx: &mut TestAppContext, route: Route) -> (Entity<Nova>, &mut VisualTestContext) {
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    vcx.run_until_parked();
    (nova, vcx)
}

/// Every distinct route the registry draws, in registry order, with the scene id that first draws it.
fn registry_routes() -> Vec<(String, Route)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for scene in SCENES {
        let r = (scene.route)();
        if seen.insert(format!("{r:?}")) {
            out.push((scene.id.to_string(), r));
        }
    }
    out
}

/// A route's kind: its variant name ("SettingsPage", "Channel", ...).
fn kind(r: &Route) -> String {
    let d = format!("{r:?}");
    d.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_string()
}

#[test]
fn the_derived_sets_are_not_empty() {
    let routes = registry_routes();
    assert!(routes.len() >= 50, "the registry draws many routes: {}", routes.len());
    let kinds: std::collections::BTreeSet<String> = routes.iter().map(|(_, r)| kind(r)).collect();
    for k in ["Home", "Settings", "SettingsPage", "Channel"] {
        assert!(kinds.contains(k), "the registry has a {k} route: {kinds:?}");
    }
}

#[gpui::test]
fn every_page_switch_the_registry_draws_stays_in_budget(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = window(cx, Route::Home);
    let mut clock = Clock::new();
    let mut by_kind: BTreeMap<String, Tally> = BTreeMap::new();
    let mut all = Tally::default();
    for (id, r) in registry_routes() {
        let what = format!("{id} {r:?}");
        let k = kind(&r);
        let n = nova.clone();
        let c = measure(&mut clock, vcx, move |vcx| vcx.update(|w, cx| n.update(cx, |n, cx| n.go_to(r, w, cx))));
        by_kind.entry(k).or_default().count(what.clone(), c);
        all.add(what, c);
    }
    for (k, t) in &by_kind {
        t.report(&format!("page_switch/{k}"));
    }
    all.report("page_switch");
    assert!(all.over.is_empty(), "page switches over budget:\n{}", all.over.join("\n"));
}

#[gpui::test]
fn every_settings_value_saves_without_reading_lists_on_the_ui_thread(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("interaction-budget-settings");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        nova_scenes::pages::settings::live::follow(cx);
    });
    let (_nova, vcx) = window(cx, Route::SettingsPage("general".into()));
    let mut clock = Clock::new();
    let values: Vec<(String, Val)> = vcx.update(|_, cx| {
        let s = &cx.global::<state::Ui>().store;
        s.keys().into_iter().map(|k| (k.clone(), s.app(&k))).collect()
    });
    assert!(values.len() >= 10, "the settings store holds the app's values: {}", values.len());
    let mut switches = Tally::default();
    let mut choices = Tally::default();
    for (key, v) in values {
        // A switch flips and flips back; a choice is saved again as it is (its options live in the page).
        let steps = match &v {
            Val::On(b) => vec![Val::On(!b), Val::On(*b)],
            Val::Text(_) => vec![v.clone()],
        };
        for step in steps {
            let what = format!("{key}={}", step.stored());
            let k = key.clone();
            let c = measure(&mut clock, vcx, move |vcx| vcx.update(|w, cx| state::set_value(MAIN, &k, step, w, cx)));
            match v {
                Val::On(_) => switches.add(what, c),
                Val::Text(_) => choices.add(what, c),
            }
        }
    }
    switches.report("settings_switch");
    choices.report("settings_choice");
    let over: Vec<String> = switches.over.into_iter().chain(choices.over).collect();
    assert!(over.is_empty(), "settings values over budget:\n{}", over.join("\n"));
}

#[gpui::test]
fn every_look_change_on_every_kind_of_page_stays_in_budget(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut one_per_kind: BTreeMap<String, Route> = BTreeMap::new();
    for (_, r) in registry_routes() {
        one_per_kind.entry(kind(&r)).or_insert(r);
    }
    let (nova, vcx) = window(cx, Route::Home);
    let mut clock = Clock::new();
    let mut themes = Tally::default();
    let mut sizes = Tally::default();
    let mut density = Tally::default();
    for (k, r) in one_per_kind {
        let n = nova.clone();
        measure(&mut clock, vcx, move |vcx| vcx.update(|w, cx| n.update(cx, |n, cx| n.go_to(r, w, cx))));
        for choice in ThemeChoice::ALL {
            let c = measure(&mut clock, vcx, move |vcx| vcx.update(|w, cx| choose_theme(choice, w, cx)));
            themes.add(format!("{k} theme={}", choice.word()), c);
        }
        for size in nova_kit::typeface::TextSize::ALL {
            let c = measure(&mut clock, vcx, move |vcx| vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx)));
            sizes.add(format!("{k} text_size={}", size.word()), c);
        }
        for on in [true, false] {
            let c = measure(&mut clock, vcx, move |vcx| {
                vcx.update(|w, cx| state::set_app("compact_sidebar", Val::On(on), w, cx))
            });
            density.add(format!("{k} compact_sidebar={on}"), c);
        }
    }
    themes.report("theme");
    sizes.report("text_size");
    density.report("compact_sidebar");
    let over: Vec<String> = themes.over.into_iter().chain(sizes.over).chain(density.over).collect();
    assert!(over.is_empty(), "look changes over budget:\n{}", over.join("\n"));
}



/// Steps in a drag-select, each drawn as its own frame.
const DRAG_STEPS: usize = 6;

/// Share-thread S3: a member's line landing in the open shared thread draws onto the thread's list without reading
/// the thread again: one page frame for the new row (the column redraws when the thread view it shows notifies),
/// none while idle after, no list read on the UI thread; storing the line alone draws nothing.
#[gpui::test]
fn a_members_line_in_the_open_shared_thread_builds_no_page(cx: &mut TestAppContext) {
    // The real back end wakes this test from its runtime threads (real_backend_parking).
    cx.executor().allow_parking();
    use nova_data::seq_shell::peers::commands::keep_shared_line;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_temp("interaction-budget-share-line"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (t, chat) = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("Fix the build", "claude", None).unwrap();
        s.add_message(t, "user", "text", "the nightly is red").unwrap();
        (t, s.ensure_thread_chat(t).unwrap())
    };
    let (_nova, vcx) = window(cx, Route::Channel(nova_scenes::real::thread_key(t).into()));
    let mut clock = Clock::new();
    let idle = measure(&mut clock, vcx, |_| {});
    let mut kept = None;
    let write = measure(&mut clock, vcx, |_| {
        kept = keep_shared_line(&api.store.lock().unwrap(), &chat, 1, "bo", "Bo Lindqvist", "I can take the docs");
    });
    let kept = kept.unwrap();
    let c = measure(&mut clock, vcx, |_| api.live.get().unwrap().thread_tools_changed(kept.0, kept.1, kept.2));
    assert_eq!((idle.builds, write.builds), (0, 0), "nothing draws before the app hears the line");
    eprintln!("CASE share-line builds={} idle_builds={} list_reads={}", c.builds, c.idle_builds, c.reads);
    assert!(c.builds <= 1 && c.idle_builds == 0 && c.reads == 0, "a member's line cost more than its row: {}", c.builds);
}

// The painted-run record it reads is debug-only (nova_kit::selectable::painted), so the test is too.
#[cfg(debug_assertions)]
#[gpui::test]
fn every_drag_select_builds_no_page_while_it_moves(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = window(cx, Route::Home);
    let mut clock = Clock::new();
    let mut drags = Tally::default();
    let mut moving_builds = Vec::new();
    let view = gpui::size(gpui::px(1404.), gpui::px(864.));
    for (id, r) in registry_routes() {
        let what = format!("{id} {r:?}");
        let n = nova.clone();
        vcx.update(|_, cx| nova_kit::selectable::forget_painted(cx));
        measure(&mut clock, vcx, move |vcx| vcx.update(|w, cx| n.update(cx, |n, cx| n.go_to(r, w, cx))));
        // Contract change: an overlay scene opens over the real channel, not a drawn frame with no runs. An open overlay
        // takes the pointer (a menu's click-away, a dialog's scrim), so the page under it is not dragged; 102 drags
        // that channel's runs.
        if vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_some() {
            continue;
        }
        // Where each run was painted last (a thread scrolls to its end after the first frame), in first-paint order;
        // then the last run wide enough to drag across, whole on screen (the newest message: a scrolled list's first
        // runs can sit under the header).
        let mut last: Vec<(gpui::SharedString, gpui::Bounds<gpui::Pixels>)> = Vec::new();
        for (k, b) in vcx.update(|_, cx| nova_kit::selectable::painted(cx)) {
            match last.iter_mut().find(|(seen, _)| *seen == k) {
                Some(slot) => slot.1 = b,
                None => last.push((k, b)),
            }
        }
        let run = last.into_iter().rev().find(|(_, b)| {
            b.size.width >= gpui::px(60.) && b.left() >= gpui::px(0.) && b.top() >= gpui::px(0.)
                && b.right() <= view.width && b.bottom() <= view.height
        });
        let Some((key, b)) = run else { continue };
        let y = b.top() + gpui::px(8.);
        let (from, to) = (gpui::point(b.left() + gpui::px(1.), y), gpui::point(b.left() + gpui::px(58.), y));
        let press = measure(&mut clock, vcx, |vcx| vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none()));
        let before = page_renders();
        for i in 1..=DRAG_STEPS {
            let x = from.x + (to.x - from.x) * (i as f32 / DRAG_STEPS as f32);
            vcx.simulate_mouse_move(gpui::point(x, y), Some(gpui::MouseButton::Left), gpui::Modifiers::none());
            clock.tick(vcx);
        }
        let moved = page_renders() - before;
        let picked = vcx.update(|_, cx| nova_kit::selectable::selected_key(cx));
        let release = measure(&mut clock, vcx, |vcx| vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none()));
        vcx.update(|_, cx| nova_kit::selectable::clear(cx));
        let c = Cost { ms: press.ms + release.ms, builds: press.builds + moved + release.builds, idle_builds: release.idle_builds, reads: press.reads + release.reads };
        drags.add(format!("{what} run={key} moving_builds={moved}"), c);
        if moved > 0 || picked.as_deref() != Some(key.as_ref()) {
            moving_builds.push(format!("{what} run={key}: moving_builds={moved} selected={picked:?}"));
        }
    }
    drags.report("drag_select");
    assert!(drags.n >= 5, "the registry paints selectable runs on many routes: {}", drags.n);
    assert!(moving_builds.is_empty(), "a drag built the page or missed its run:\n{}", moving_builds.join("\n"));
    assert!(drags.over.is_empty(), "drag-selects over budget:\n{}", drags.over.join("\n"));
}
