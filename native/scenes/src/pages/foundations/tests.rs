//! The foundations wired into the running root view: keys and clicks through the real `Nova`.
//! App shortcuts are simulated as `secondary-` (Cmd on macOS, Ctrl on Windows), so the same tests
//! pass on both hosts; [`listed_shortcuts_work_on_a_mac`] forces the macOS keys on any host.

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::overlays;
use nova_shell::{Chrome, Route};

use super::{notifications, palette, switcher};
use crate::Nova;

fn app(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Win));
    cx.run_until_parked();
    (view, cx)
}

fn open_id(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string()))
}

/// Coordinator, Nov 30, on the walk r6 settle shots ("The message timestamp '2:10 PM' next to 'Lead' renders in the mono
/// face, which jars against the sans name. Use the sans face at the meta size and meta colour, with tabular figures if
/// the kit has them. Keep mono only for code, branches and diff counts"): the drawn header time names the face it is
/// set in, and it is the UI face with tabular figures. The test text system sets every face at one advance (both read
/// 50.4 wide), so the face is read off the drawn element's style, not its width. Control: a mono time reads as mono.
/// Contract change (walk r6, gap 13: the overlay scenes open over the real channel, 102, not a drawn frame): the time is
/// read off a message of that channel, which shows its time while its row is hovered.
#[gpui::test]
fn a_message_headers_time_is_the_ui_face_not_mono(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Foundation("004"), Chrome::Mac));
    cx.run_until_parked();
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let ix = (0..40)
        .find(|ix| cx.debug_bounds(sel(format!("msg-row-{ix}"))).is_some_and(|b| b.top() >= px(0.)))
        .expect("the channel under the toasts shows its messages");
    let row = cx.debug_bounds(sel(format!("msg-row-{ix}"))).unwrap();
    cx.simulate_mouse_move(point(row.center().x, row.top() + px(4.)), None, Modifiers::none());
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds(sel(format!("msg-time-{ix}"))).is_some(), "the hovered message's time over its words");
    let ui = format!("msg-time-{ix}:face:{}+tnum", nova_kit::typeface::UI);
    assert!(cx.debug_bounds(sel(ui.clone())).is_some(), "the time is set in {ui}");
    let mono = crate::chat::items::text_face(&mut nova_kit::typeface::mono("2:10 PM", 12., gpui::black()));
    assert_eq!(mono, nova_kit::typeface::MONO, "control: a mono time reads as the mono face");
}

/// Walk r6, gap 13 (AU: "every review of Search, the + menu, toasts and notifications shows a banned mic box and an old
/// header"): every overlay scene opens over today's channel, as the app opens it over the page: 102's #site-launch,
/// with its "#" title on the bar's left and the kit's chat box, which has no mic.
#[gpui::test]
fn overlay_scenes_open_over_the_real_channel(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    for id in ["002", "004", "006", "007", "007e", "008", "009", "013"] {
        let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation(id), Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("channel-title").is_some(), "{id}: the channel's title pill (\"#site-launch\")");
        assert!(vcx.debug_bounds("composer-site-launch-box").is_some(), "{id}: the kit's chat box");
        for mic in ["composer-mic", "composer-site-launch-mic"] {
            assert!(vcx.debug_bounds(mic).is_none(), "{id}: no {mic}");
        }
        vcx.update(|w, _| w.remove_window());
    }
}

/// An overlay opens with the pointer on it, so the channel under it has no hover card open: a hover card paints in the
/// deferred layer, above the overlay (007-dark showed 102's doc card over the palette's "Messages" head). The doc chip
/// itself still draws, in the page's order, under the overlay. Control: 102 stages that card and this window finds it.
#[gpui::test]
fn no_backdrop_hover_card_paints_over_an_overlay(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let drawn = |vcx: &mut VisualTestContext, sel: &'static str| {
        for _ in 0..8 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            if vcx.debug_bounds(sel).is_some() {
                return true;
            }
        }
        false
    };
    let route = (crate::find("102").expect("scene 102").route)();
    let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    assert!(drawn(vcx, "link-card"), "control: 102 stages the doc's hover card");
    vcx.update(|w, _| w.remove_window());
    for id in ["002", "004", "006", "007", "007e", "008", "009", "013"] {
        let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation(id), Chrome::Mac));
        vcx.run_until_parked();
        assert!(drawn(vcx, "chip-0"), "{id}: the doc chip draws under the overlay");
        assert!(!drawn(vcx, "link-card"), "{id}: no hover card of the channel's paints over the overlay");
        vcx.update(|w, _| w.remove_window());
    }
}

#[gpui::test]
fn the_palette_opens_filters_navigates_and_closes(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    cx.simulate_keystrokes("secondary-k");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "Ctrl+K opens the palette");
    cx.simulate_keystrokes("escape");
    assert_eq!(open_id(cx), None, "Escape closes it");
    cx.simulate_keystrokes("secondary-k");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "focus came back, so the shortcut works again");
    cx.simulate_keystrokes("f a c t enter");
    assert_eq!(open_id(cx), None);
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Channel("factory-rules".into()), "enter took the first match");
    cx.simulate_keystrokes("secondary-k");
    cx.simulate_keystrokes("secondary-k");
    assert_eq!(open_id(cx), None, "Ctrl+K toggles");
}

#[gpui::test]
fn the_workspace_header_opens_the_switcher_and_switches(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    // Contract change (owner, Nov 5): the switcher moved into the title row (kit platform helper).
    let row = nova_kit::platform::title_row_on(false);
    cx.simulate_click(point(px(row.x + 40.), px(row.centre_y)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(switcher::ID), "clicking the workspace header opens the switcher");
    cx.simulate_keystrokes("down down enter");
    assert_eq!(open_id(cx), None);
    assert_eq!(view.read_with(cx, |v, _| v.model.workspace.to_string()), "Side project");
    cx.simulate_keystrokes("secondary-3");
    assert_eq!(view.read_with(cx, |v, _| v.model.workspace.to_string()), "Personal", "Ctrl+3 switches directly");
}

#[gpui::test]
fn the_search_row_opens_search_and_the_palette_reaches_the_rest(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    // Contract change (owner, Nov 27: Reason's sidebar): search is the nav's second row, not a glyph in the head.
    let row = cx.debug_bounds("nav-slot-1").expect("the Search row");
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "the sidebar's Search row opens search");
    cx.simulate_keystrokes("escape secondary-k n o t i f enter");
    cx.run_until_parked();
    assert_eq!(open_id(cx).as_deref(), Some(notifications::ID), "the palette opens notifications");
    cx.simulate_keystrokes("escape secondary-k o n b o a r d enter");
    assert!(view.read_with(cx, |v, _| v.onboarding.is_some()), "and onboarding");
}

#[gpui::test]
fn onboarding_steps_through_with_clicks(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    cx.simulate_keystrokes("secondary-k o n b o a r d enter");
    let flow = view.read_with(cx, |v, _| v.onboarding.clone()).expect("onboarding runs");
    // UI-RULES 8: the steps are left-aligned in the left half; buttons and options are found by their selectors.
    click_on(cx, "onb-first-pilot");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "Start goes to the provider step");
    // The second of three provider options (556: only chat-runnable providers are options).
    click_on(cx, "onb-provider-row-1");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.provider), Some(1), "a tile click picks the provider");
}

/// ux-09: on the person's data Continue on a signed-out agent program is its sign-in — the step
/// waits for the fresh check instead of moving on while the person is still signing in.
#[gpui::test]
fn continue_on_a_signed_out_provider_signs_in_without_advancing(cx: &mut TestAppContext) {
    let booted = nova_data::testing::boot_temp("onb-sign-in");
    cx.update(|cx| nova_data::install(booted, cx));
    let (view, cx) = app(cx);
    // The agent-program check reports Claude installed but signed out.
    let clis_e = cx.update(|_, cx| crate::pages::settings::clis::clis(cx).expect("real data runs the check"));
    cx.run_until_parked();
    cx.update(|_, cx| {
        clis_e.update(cx, |c, _| {
            c.list = vec![crate::pages::settings::clis::Cli {
                kind: "claude".into(),
                name: "Claude Code".into(),
                path: Some(std::path::PathBuf::from("/nonexistent/claude")),
                version: None,
                sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                account: None,
                env: Vec::new(),
                cwd: None,
                install: None,
            }];
            c.checking = false;
            c.checked = true;
        });
    });
    let flow = match view.read_with(cx, |v, _| v.onboarding.clone()) {
        Some(f) => f,
        None => {
            cx.simulate_keystrokes("secondary-k o n b o a r d enter");
            cx.run_until_parked();
            view.read_with(cx, |v, _| v.onboarding.clone()).expect("onboarding runs")
        }
    };
    click_on(cx, "onb-first-pilot");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "Start goes to the provider step");
    // The first of three provider options (556).
    click_on(cx, "onb-provider-row-0");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.provider), Some(0), "the Claude tile is picked");
    let go = cx.debug_bounds("onb-go").expect("the primary button is drawn");
    cx.simulate_click(go.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "signing in does not move to the devices step");
}

/// 236: on a computer with no agent programs the provider step's primary button is Install — the
/// step waits for the install and the fresh check instead of moving on to a chat nothing can run.
#[gpui::test]
fn a_missing_cli_installs_from_the_provider_step(cx: &mut TestAppContext) {
    let booted = nova_data::testing::boot_temp("onb-install");
    cx.update(|cx| nova_data::install(booted, cx));
    let (view, cx) = app(cx);
    // The agent-program check reports nothing installed; Claude Code has a known installer.
    let clis_e = cx.update(|_, cx| crate::pages::settings::clis::clis(cx).expect("real data runs the check"));
    cx.run_until_parked();
    cx.update(|_, cx| {
        clis_e.update(cx, |c, _| {
            c.list = vec![crate::pages::settings::clis::Cli {
                kind: "claude".into(),
                name: "Claude Code".into(),
                path: None,
                version: None,
                sign_in: crate::pages::settings::clis::SignIn::Unknown,
                account: None,
                env: Vec::new(),
                cwd: None,
                install: Some(crate::pages::settings::clis::Install::Command {
                    // No installer by this name is on PATH: the run fails closed, the
                    // way a missing installer's does on a real computer.
                    argv: vec!["no-such-installer-236".into()],
                    method: "winget",
                }),
            }];
            c.checking = false;
            c.checked = true;
        });
    });
    let flow = match view.read_with(cx, |v, _| v.onboarding.clone()) {
        Some(f) => f,
        None => {
            cx.simulate_keystrokes("secondary-k o n b o a r d enter");
            cx.run_until_parked();
            view.read_with(cx, |v, _| v.onboarding.clone()).expect("onboarding runs")
        }
    };
    click_on(cx, "onb-first-pilot");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "Start goes to the provider step");
    // The first of three provider options (556).
    click_on(cx, "onb-provider-row-0");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.provider), Some(0), "the Claude tile is picked");
    let go = cx.debug_bounds("onb-go").expect("the primary button is drawn");
    cx.simulate_click(go.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "installing does not move past the provider step");
    let toasts = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
    assert!(toasts.iter().any(|t| t.to_lowercase().contains("install")), "the failed install is said, not hidden: {toasts:?}");
}

/// 264: a picked tile Sequence cannot put on this computer (no known installer: Antigravity, Google's one entry since
/// review 12, ships as a desktop app) keeps the provider step up: the one-line reason is drawn and
/// the primary button opens the vendor's own install page, never a chat nothing can run.
#[gpui::test]
fn a_provider_sequence_cannot_install_stays_on_the_step(cx: &mut TestAppContext) {
    let booted = nova_data::testing::boot_temp("onb-blocked");
    cx.update(|cx| nova_data::install(booted, cx));
    let (view, cx) = app(cx);
    // The agent-program check reports Antigravity missing and Sequence knows no installer for it.
    let clis_e = cx.update(|_, cx| crate::pages::settings::clis::clis(cx).expect("real data runs the check"));
    cx.run_until_parked();
    cx.update(|_, cx| {
        clis_e.update(cx, |c, _| {
            c.list = vec![crate::pages::settings::clis::Cli {
                kind: "antigravity".into(),
                name: "Antigravity".into(),
                path: None,
                version: None,
                sign_in: crate::pages::settings::clis::SignIn::Unknown,
                account: None,
                env: Vec::new(),
                cwd: None,
                install: None,
            }];
            c.checking = false;
            c.checked = true;
        });
    });
    let flow = match view.read_with(cx, |v, _| v.onboarding.clone()) {
        Some(f) => f,
        None => {
            cx.simulate_keystrokes("secondary-k o n b o a r d enter");
            cx.run_until_parked();
            view.read_with(cx, |v, _| v.onboarding.clone()).expect("onboarding runs")
        }
    };
    click_on(cx, "onb-first-pilot");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.step), 1, "Start goes to the provider step");
    // The last of three provider options (556).
    click_on(cx, "onb-provider-row-2");
    cx.run_until_parked();
    assert_eq!(flow.read_with(cx, |f, _| f.provider), Some(2), "the Antigravity tile is picked");
    assert!(cx.debug_bounds("onb-blocked").is_some(), "the one-line reason is drawn");
    let go = cx.debug_bounds("onb-go").expect("the primary button is drawn");
    cx.simulate_click(go.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| v.onboarding.is_some()), "the step never advances to a dead chat");
    assert_eq!(cx.opened_url().as_deref(), Some("https://antigravity.google/"), "the button opens the vendor's install page");
}

#[gpui::test]
fn leaving_a_page_closes_its_popover_and_clears_errors(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    cx.simulate_keystrokes("secondary-k");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID));
    cx.update(|_, cx| overlays::toast(overlays::Toast::error("Can't reach the device"), cx));
    view.update(cx, |v, cx| {
        v.route = Route::Home;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(open_id(cx), None, "a route change closes the open popover");
    let live = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
    assert!(live.is_empty(), "and the page's error leaves with it: {live:?}");
}

#[test]
fn routes_round_trip_for_restore() {
    use crate::{decode_route, encode_route};
    for r in [Route::NewThread, Route::Home, Route::Factory, Route::Channel("site-launch".into()), Route::Dm("Scout".into()), Route::Thread("site-launch".into(), "signup-form".into())] {
        assert_eq!(decode_route(&encode_route(&r).unwrap()), Some(r.clone()), "{r:?}");
    }
    assert_eq!(encode_route(&Route::Foundation("006")), None, "spec sheets are not reopened");
    assert_eq!(decode_route("channel:"), None);
    assert_eq!(decode_route("nonsense"), None);
}

#[gpui::test]
fn listed_shortcuts_work_on_a_mac(cx: &mut TestAppContext) {
    let mut info = cx.update(|cx| cx.platform_info());
    info.os = gpui::OperatingSystem::Mac;
    cx.set_platform_info(info);
    let (view, cx) = app(cx);
    cx.simulate_keystrokes("ctrl-k");
    assert_eq!(open_id(cx), None, "Control is not the command key on a Mac");
    cx.simulate_keystrokes("cmd-k");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "Cmd+K opens the palette");
    cx.simulate_keystrokes("escape cmd-3");
    assert_eq!(view.read_with(cx, |v, _| v.model.workspace.to_string()), "Personal", "Cmd+3 switches workspace");
    let was = view.read_with(cx, |v, _| v.route.clone());
    cx.simulate_keystrokes("cmd-,");
    // A9b: Cmd+, opens the Settings sheet over the app; the route underneath stays.
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), was, "Cmd+, keeps the route");
    assert!(cx.debug_bounds("settings-sheet").is_some() && cx.debug_bounds("settings-nav").is_some(), "Cmd+, opens the Settings sheet");
}

/// A double click on a title strip zooms on macOS (GPUI's titlebar action) and is left to the
/// Windows caption elsewhere; a single click never acts.
#[gpui::test]
fn title_strip_double_click_is_macs(cx: &mut TestAppContext) {
    use gpui::{ClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent, OperatingSystem};
    use nova_shell::chrome::titlebar_click;
    let click = |n| {
        ClickEvent::Mouse(MouseClickEvent {
            down: MouseDownEvent { button: MouseButton::Left, click_count: n, ..Default::default() },
            up: MouseUpEvent { button: MouseButton::Left, click_count: n, ..Default::default() },
        })
    };
    for (os, acts) in [(OperatingSystem::Windows, false), (OperatingSystem::Mac, true)] {
        let mut info = cx.update(|cx| cx.platform_info());
        info.os = os;
        cx.set_platform_info(info);
        let (_, vcx) = app(cx);
        assert_eq!(vcx.update(|window, cx| titlebar_click(&click(2), window, cx)), acts, "{os:?} double click");
        assert!(!vcx.update(|window, cx| titlebar_click(&click(1), window, cx)), "{os:?} single click");
    }
}

#[gpui::test]
fn listed_shortcuts_work(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    cx.simulate_keystrokes("secondary-shift-k");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "Ctrl+Shift+K searches everywhere");
    cx.simulate_keystrokes("secondary-shift-k");
    assert_eq!(open_id(cx), None, "and toggles");
    let was = view.read_with(cx, |v, _| v.route.clone());
    cx.simulate_keystrokes("secondary-,");
    // A9b: Ctrl+, opens the Settings sheet over the app; the route underneath stays.
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), was, "Ctrl+, keeps the route");
    assert!(cx.debug_bounds("settings-sheet").is_some() && cx.debug_bounds("settings-nav").is_some(), "Ctrl+, opens the Settings sheet");
}

/// Draws a frame and clicks the centre of what `sel` marks (the onboarding steps are found by selector, not by the
/// old centred layout's coordinates).
fn click_on(cx: &mut gpui::VisualTestContext, sel: &'static str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
}

/// Verify pass r1: a key set on the Shortcuts page runs its action, and the default it replaced no longer does.
#[gpui::test]
fn a_rebound_shortcut_runs_and_frees_the_old_key(cx: &mut TestAppContext) {
    let mut info = cx.update(|cx| cx.platform_info());
    info.os = gpui::OperatingSystem::Mac;
    cx.set_platform_info(info);
    let (_view, cx) = app(cx);
    cx.update(|_, cx| {
        crate::pages::settings::state::ui(cx);
        cx.global_mut::<crate::pages::settings::state::Ui>().shortcuts.restore(|k| (k == "shortcuts.Command menu").then(|| "cmd-shift-p".to_string()));
    });
    cx.simulate_keystrokes("cmd-k");
    assert_eq!(open_id(cx), None, "the old key does nothing once rebound");
    cx.simulate_keystrokes("cmd-shift-p");
    assert_eq!(open_id(cx).as_deref(), Some(palette::ID), "the new key opens the palette");
}

/// Verify pass r1: the palette's New ticket opens Mission Control with the New ticket sheet, not the board alone.
#[gpui::test]
fn palette_new_ticket_opens_the_sheet(cx: &mut TestAppContext) {
    let (view, cx) = app(cx);
    let cmd = super::data::commands(true).into_iter().find(|c| c.text.as_ref() == "New ticket").expect("listed");
    let acts = super::actions(view.downgrade(), Chrome::Mac);
    cx.update(|window, cx| (acts.run)(cmd.act.clone(), window, cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.route.clone()), Route::Factory);
    assert_eq!(open_id(cx).as_deref(), Some(crate::pages::factory::new_ticket::ID), "the sheet is open");
}

/// The rows the sidebar paints lit (its selection's fill, a row tall, inside its column), in window px; `None` where
/// the window draws no sidebar (a bare page).
fn lit_rows(vcx: &mut VisualTestContext) -> Option<Vec<[i32; 4]>> {
    nova_kit::motion::run_out();
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let side = vcx.debug_bounds("sb-head")?;
    let t = vcx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).clone());
    let fills = [gpui::Background::from(t.selected), gpui::Background::from(t.selected_dm)];
    let scale = vcx.update(|w, _| w.scale_factor());
    let (left, right) = (f32::from(side.left()), f32::from(side.right()));
    let mut rows: Vec<[i32; 4]> = vcx
        .update(|w, _| w.painted_quads())
        .into_iter()
        .filter(|q| fills.contains(&q.background))
        .map(|q| [q.bounds.origin.x.0 / scale, q.bounds.origin.y.0 / scale, q.bounds.size.width.0 / scale, q.bounds.size.height.0 / scale])
        .filter(|[x, _, w, h]| *x >= left && x + w <= right + 0.5 && *h >= 28.0)
        .map(|b| b.map(|v| v.round() as i32))
        .collect();
    rows.sort();
    rows.dedup();
    Some(rows)
}

/// Opens `route` in a window of its own and reads the rows its sidebar lights, then closes it and whatever it opened.
fn lit_on(cx: &mut TestAppContext, route: Route) -> Option<Vec<[i32; 4]>> {
    let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    let rows = lit_rows(vcx);
    vcx.update(|w, cx| {
        overlays::reset(w, cx);
        w.remove_window();
    });
    rows
}

/// What overlay scene `s` lights and what its backdrop lights, each opened as the shot runner opens a scene (its
/// staging run, then its route), in an app of its own on a thread of its own: `None` when the scene draws no sidebar.
/// The thread's result is `Err` when opening the scene panics.
fn lit_scene(s: &'static crate::Scene) -> std::thread::Result<Option<(Vec<[i32; 4]>, Vec<[i32; 4]>)>> {
    std::thread::spawn(move || {
        let mut cx = TestAppContext::build(gpui::TestDispatcher::new(0), None);
        cx.update(nova_kit::init);
        let route = (s.route)();
        let Route::Foundation(id) = route else { unreachable!("an overlay scene") };
        let got = lit_on(&mut cx, route)?;
        let want = match super::backdrop(id) {
            Some(back) => {
                (s.route)();
                lit_on(&mut cx, back.clone()).unwrap_or_else(|| panic!("{id}: its backdrop {back:?} draws the sidebar"))
            }
            None => vec![],
        };
        cx.quit();
        Some((got, want))
    })
    .join()
}

/// Walk r6 (after gap 13 drew every overlay over the real channel): an overlay scene lights the sidebar row of
/// the page it opens over, as the app lights the page you are on, so every overlay over #site-launch lights its row as
/// 102 does. The scenes are every `Route::Foundation` scene of the registry and the stages that draw the sidebar; each
/// is held to its backdrop (`foundations::backdrop`) opened as a page, with the scene's staging replayed. Control: 102
/// lights a row and Home lights another, so the comparison tells two pages apart.
#[gpui::test]
fn every_overlay_scene_lights_its_backdrops_row(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let channel = lit_on(cx, (crate::find("102").expect("scene 102").route)()).expect("102 draws the sidebar");
    let home = lit_on(cx, Route::Home).expect("Home draws the sidebar");
    assert!(!channel.is_empty() && channel != home, "control: 102 lights its row and Home another: {channel:?} {home:?}");
    // Which scenes are overlay scenes: their route, read on a thread of its own so its staging stays there.
    let scenes: Vec<&'static crate::Scene> = crate::SCENES
        .iter()
        .chain(super::stages::STAGES)
        .filter(|s| {
            let s: &'static crate::Scene = s;
            std::thread::spawn(move || matches!((s.route)(), Route::Foundation(_))).join().expect("a scene's route")
        })
        .collect();
    assert!(scenes.len() >= 30, "the registry's overlay scenes and the stages: {}", scenes.len());
    let (mut drawn, mut over_channel, mut broken) = (0, 0, vec![]);
    for s in scenes {
        let Route::Foundation(id) = std::thread::spawn(move || (s.route)()).join().expect("a scene's route") else { unreachable!() };
        let Ok(read) = lit_scene(s) else {
            broken.push(id);
            continue;
        };
        let Some((got, want)) = read else { continue };
        drawn += 1;
        assert_eq!(got, want, "{id}: lights the row of the page under it ({:?})", super::backdrop(id));
        // The registry's overlays stage nothing in the sidebar: those over the channel light its row as 102 does.
        if crate::SCENES.iter().any(|r| r.id == id) && super::backdrop(id) == Some(Route::Channel("site-launch".into())) {
            assert_eq!(got, channel, "{id}: lights #site-launch as 102 does");
            over_channel += 1;
        }
    }
    // The thread menu stage read the root view while it drew and panicked on opening; it opens once the frame is
    // drawn now, so no overlay scene is excused.
    assert!(broken.is_empty(), "these overlay scenes panic on opening: {broken:?}");
    assert!(drawn >= 30 && over_channel >= 8, "every overlay scene was read: {drawn} with the sidebar, {over_channel} of the registry's over the channel");
}

/// Walk r6: the thread menu's interaction scene opens where a right-click on a thread opens it, on Signup form in the
/// Threads list (it hung over the Pilots, on a channel's rows), and the row stays lit while its menu shows. The menu is
/// a thread's (Fork, Copy thread ID) and no two of its rows wear one icon (Mark as read and Settle both wore the check).
/// Control: closed, the row is not lit.
#[gpui::test]
fn the_thread_menu_scene_opens_on_a_lit_thread_row(cx: &mut TestAppContext) {
    use nova_kit::overlays::menu::{Lead, MenuEntry};
    cx.update(nova_kit::init);
    let scene = super::stages::find("i-thread-menu").expect("the stage");
    let route = (scene.route)();
    let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    let draw = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
    };
    for _ in 0..super::stages::passes("i-thread-menu") {
        draw(vcx);
    }
    let menu = vcx.debug_bounds("overlay-surface").expect("the thread menu is open");
    let row = vcx.debug_bounds("sb-row-signup-form").expect("Signup form's row");
    let on_row = |y: gpui::Pixels| row.top() - px(2.) <= y && y <= row.bottom() + px(2.);
    assert!(on_row(menu.top()) || on_row(menu.bottom()), "the menu hangs from the Signup form row: {menu:?} vs {row:?}");
    assert!(row.left() <= menu.left() && menu.left() <= row.right(), "at the pointer on the row: {menu:?} vs {row:?}");
    // Contract change (lane SB, Reason's rows): a two-line row's fill stands FILL_Y in from its pitch, so the lit fill is
    // the row's fill, not the whole pitch.
    let fill = vcx.debug_bounds("sb-fill-signup-form").expect("Signup form's fill");
    let lit = |vcx: &mut VisualTestContext| {
        let hover = vcx.update(|_, cx| nova_kit::theme::ActiveTheme::theme(cx).sidebar_hover);
        let (s, quads) = vcx.update(|w, _| (w.scale_factor(), w.painted_quads()));
        quads.iter().any(|q| {
            (q.bounds.origin.x.0 - f32::from(fill.left()) * s).abs() < 1.0
                && (q.bounds.origin.y.0 - f32::from(fill.top()) * s).abs() < 1.0
                && (q.bounds.size.width.0 - f32::from(fill.size.width) * s).abs() < 1.0
                && q.background.as_solid().is_some_and(|c| c == hover)
        })
    };
    assert!(lit(vcx), "Signup form is lit while its menu shows");
    assert!(vcx.debug_bounds("sb-more-signup-form:shown").is_some(), "and its ... shows, as on hover");
    let entries = vcx.update(|w, cx| {
        let nova = w.root::<Nova>().flatten().expect("the root view").downgrade();
        super::sidebar_menu::thread_entries_for_stage(nova, "signup-form", "Signup form", true, nova_shell::sidebar::THREADS, point(px(0.), px(0.)), cx)
    });
    let items: Vec<(String, &'static str)> = entries
        .iter()
        .filter_map(|e| match e {
            MenuEntry::Item(i) => Some((i.text.to_string(), match i.lead { Lead::Icon(g) => g, _ => "" })),
            _ => None,
        })
        .collect();
    let words: Vec<&str> = items.iter().map(|(w, _)| w.as_str()).collect();
    assert!(["Mark as read", "Settle", "Fork", "Copy thread ID"].iter().all(|w| words.contains(w)), "a thread's menu: {words:?}");
    let mut icons: Vec<&str> = items.iter().map(|(_, g)| *g).filter(|g| !g.is_empty()).collect();
    let all = icons.len();
    icons.sort();
    icons.dedup();
    assert_eq!(icons.len(), all, "each row of the thread menu wears its own icon: {items:?}");
    vcx.update(|w, cx| overlays::close_all(w, cx));
    draw(vcx);
    assert!(vcx.debug_bounds("overlay-surface").is_none() && !lit(vcx), "control: closed, the row is not lit");
}

/// Walk r6: the overlays open over the real channel (gap 13), whose box stands its + 5 lower than the old
/// frame's, so the + menu hung 10.5 over it. The scenes place it off the real +: `plus_rect` is the + the box draws, and
/// 002's menu ends 5.5 over the button's top, as the app places it. Control: 013 places its menu by its own reference,
/// 16.5 over the same +, and the reading tells the two apart.
#[gpui::test]
fn the_plus_menu_opens_off_the_real_plus(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    for (id, gap) in [("002", 5.5f32), ("013", 16.5)] {
        let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation(id), Chrome::Mac));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let plus = vcx.debug_bounds("composer-site-launch-add").expect("the real box's +");
        let size = vcx.update(|w, _| w.viewport_size());
        let z = nova_kit::units::zoom();
        let p = super::composer::plus_rect(f32::from(size.width) / z, f32::from(size.height) / z);
        let drawn = (f32::from(plus.left()), f32::from(plus.top()), f32::from(plus.size.width), f32::from(plus.size.height));
        assert!((p.x - drawn.0).abs() < 0.5 && (p.y - drawn.1).abs() < 0.5 && (p.w, p.h) == (drawn.2, drawn.3), "{id}: plus_rect {p:?} is the + the box draws, {drawn:?}");
        let menu = vcx.debug_bounds("overlay-surface").expect("the + menu");
        let said = f32::from(plus.top() - menu.bottom());
        assert!((said - gap).abs() < 0.3, "{id}: the menu ends {gap} over the +, not {said}: {menu:?} {plus:?}");
        vcx.update(|w, cx| {
            overlays::reset(w, cx);
            w.remove_window();
        });
    }
}
