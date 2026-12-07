//! A floating card, observability first, never too much at once, its place a choice in Settings: a coding thread's
//! run card floats at the chat's right, puts away
//! to its rail and back, moves under the box by the person's setting, shows the little that matters and folds the
//! rest, scrolls inside its insets, draws nothing for what is not running, and paces the plan's windows.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::obs::{self, Placement};
use super::Moment;

fn open(cx: &mut TestAppContext, route: Route, w: f32, h: f32) -> &mut VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(w), px(h)));
    settle(vcx);
    vcx
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    open(cx, route, s.width, s.height)
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    settle(vcx);
}

fn window(used: f64, mins: u32, resets_in_min: i64, now: i64) -> crate::pages::home::limits::LimitWindow {
    crate::pages::home::limits::LimitWindow {
        id: "weekly".into(),
        kind: crate::pages::home::limits::WindowKind::Weekly,
        label: "Weekly".into(),
        used_pct: used,
        resets_at: Some(now + resets_in_min * 60_000),
        window_mins: Some(mins),
        observed_at: now,
    }
}

/// Contract change (every section stood open): the card opens with the computer in the head, the
/// scripts on one line, the repository on its branch, the open pull requests, the servers, the running threads and the
/// usage; the commits and the finished threads wait behind a press.
#[gpui::test]
fn the_card_floats_at_a_coding_threads_right_with_only_what_matters_open(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    let card = at(vcx, "obs-card").expect("a coding thread opens with its run card");
    let boxed = at(vcx, &format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD)).expect("the chat box");
    assert!(boxed.right() <= card.left(), "the box stands clear of the card: {boxed:?} beside {card:?}");
    for sel in ["obs-head", "obs-minimize", "obs-scripts", "obs-script-0", "obs-repo", "obs-branch-words", "obs-branch-end", "obs-pr-0", "obs-server-0", "obs-child-0", "obs-child-1", "obs-previous", "obs-context"] {
        assert!(at(vcx, sel).is_some(), "{sel} is drawn");
    }
    assert!(at(vcx, "obs-commits").is_none() && at(vcx, "obs-done-0").is_none(), "the commits and the finished thread wait");
    let head = at(vcx, "obs-head").expect("the head");
    let away = at(vcx, "obs-minimize").expect("the minimize");
    assert!(away.top() < head.bottom() && card.right() - away.right() <= px(obs::CARD_INSET), "the minimize stands at the card's top right: {away:?} in {card:?}");
    click(vcx, "obs-repo");
    assert!(at(vcx, "obs-commit-0").is_some(), "the branch's press shows its commits");
    click(vcx, "obs-previous");
    assert!(at(vcx, "obs-done-0").is_some(), "Previous shows the finished thread");
    assert!(at(vcx, "side-details").is_none(), "no Details pane beside the card");
}

#[gpui::test]
fn a_channel_and_a_pilot_chat_draw_no_run_details(cx: &mut TestAppContext) {
    super::stage(Moment::Thread102);
    let vcx = open(cx, Route::Channel("site-launch".into()), 1404., 864.);
    assert!(at(vcx, "composer-site-launch-box").is_some(), "control: the channel's box is drawn");
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "obs-rail").is_none() && at(vcx, "obs-line").is_none(), "a channel draws no run details");
    super::stage(Moment::Details107d);
    let vcx = open(cx, Route::Dm("Lead".into()), 1404., 864.);
    assert!(at(vcx, "details-pane").is_some(), "control: the Pilot's Details is open");
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "obs-rail").is_none(), "a Pilot chat draws no run details");
}

/// Contract change (minimise put the card away to a full-height rail of marks, any of which brought it back, kept):
/// the card opens from the side panel's Context row, so minimise puts it back to the rows, and the person's own choice
/// to hide the panel (the header's toggle) is untouched; the Context row opens it again.
#[gpui::test]
fn minimize_puts_the_card_back_to_the_rows_and_context_opens_it_again(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    click(vcx, "obs-minimize");
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "obs-rail").is_none(), "put away, and no rail");
    assert!(at(vcx, "side-list-context").is_some() && !obs::minimized(), "the rows stand, the panel not hidden");
    click(vcx, "side-list-context");
    assert!(at(vcx, "obs-card").is_some(), "Context brings the card back");
}

/// Contract change (a narrow window drew the rail, and a press on it showed the card over the chat; then one panel glyph
/// lifted the rows): with no room for the rows the panel is its column of icons at the edge, and its Context icon shows
/// the card over the chat. Neither is the person hiding the panel.
#[gpui::test]
fn a_narrow_window_shows_the_column_and_context_shows_the_card_over_the_chat(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    assert!(at(vcx, "side-rail").is_some() && at(vcx, "side-list-open").is_none(), "no room for the rows: the column, never one glyph");
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "side-list-context").is_none(), "neither the card nor the rows at rest");
    click(vcx, "side-rail-context");
    assert!(at(vcx, "obs-card").is_some(), "Context shows the card");
    assert!(!obs::minimized(), "a peek on a narrow window is not the person hiding the panel");
}

#[gpui::test]
fn the_placement_setting_moves_the_details_under_the_box(cx: &mut TestAppContext) {
    super::stage(Moment::Thread102);
    let route = crate::pages::surfaces::scene_route("changes");
    assert_eq!(obs::placement(), Placement::Side, "the default");
    // Tall enough that Threads, near the page's end, stands in the window to be pressed.
    let settings = open(cx, Route::SettingsPage("appearance".into()), 1404., 1400.);
    click(settings, "run-details-seg1");
    assert_eq!(obs::placement(), Placement::Under, "the person's choice");
    let vcx = open(cx, route, 1404., 864.);
    let line = at(vcx, "obs-line").expect("the line under the box");
    let boxed = at(vcx, &format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD)).expect("the chat box");
    assert!(boxed.bottom() <= line.top() + px(0.5), "the box stands over the line: {boxed:?} over {line:?}");
    assert!(at(vcx, "obs-card").is_none() && at(vcx, "obs-rail").is_none(), "no card beside it");
    click(vcx, "obs-line");
    let pop = at(vcx, "obs-pop").expect("a press opens the card");
    let line = at(vcx, "obs-line").expect("the line");
    assert!(pop.bottom() <= line.top() && line.top() - pop.bottom() <= px(8.), "the card stands on the line: {pop:?} over {line:?}");
}

/// Contract change (was three of each): two pull requests (the open ones first) and the
/// other repositories folded into one "N other repos" row.
#[gpui::test]
fn forty_pull_requests_show_two_and_five_repositories_fold_to_one_row(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card-many");
    for i in 0..obs::PRS_SHOWN {
        assert!(at(vcx, &format!("obs-pr-{i}")).is_some(), "pull request {i} is drawn");
    }
    assert!(at(vcx, &format!("obs-pr-{}", obs::PRS_SHOWN)).is_none(), "the rest wait");
    assert!(at(vcx, "obs-more-prs").is_some(), "the list ends in Show N more");
    assert!(at(vcx, "obs-others").is_some() && at(vcx, "obs-other-0").is_none(), "the other repositories wait in one row");
    click(vcx, "obs-others");
    assert!(at(vcx, "obs-other-4").is_some(), "the row's press shows every other repository");
    click(vcx, "obs-more-prs");
    assert!(at(vcx, "obs-pr-39").is_some(), "and Show N more, the rest of the pull requests");
}

/// Coordinator's r3 review of ob-card-many: the card ran into the window's floor with Usage half cut off. A card
/// taller than its room keeps its inset at the floor and scrolls under its head, a fade at the cut.
#[gpui::test]
fn a_tall_card_keeps_its_inset_and_fades_where_its_list_is_cut(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card-many");
    click(vcx, "obs-more-prs");
    let card = at(vcx, "obs-card").expect("the card");
    let list = at(vcx, "obs-card-scroll").expect("its list");
    let usage = at(vcx, "obs-context").expect("Usage is laid out");
    assert!(usage.top() >= list.bottom(), "control: forty pull requests push Usage past the card's floor: {usage:?} under {list:?}");
    let floor = vcx.update(|w, _| w.viewport_size().height);
    assert!(card.bottom() <= floor - px(obs::CARD_INSET) + px(0.5), "the card keeps its inset at the floor: {card:?} over {floor:?}");
    assert_eq!(obs::cut(), (false, true), "a fade at the foot, none over the first row");
}

/// The same card scrolled to its end: Usage stands whole inside the card, the fade moves over the list.
#[gpui::test]
fn a_tall_card_scrolls_to_its_usage(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card-many-end");
    let list = at(vcx, "obs-card-scroll").expect("its list");
    for sel in ["obs-context", "obs-window-weekly"] {
        let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        assert!(b.top() >= list.top() && b.bottom() <= list.bottom() + px(0.5), "{sel} stands inside the card: {b:?} in {list:?}");
    }
    assert_eq!(obs::cut(), (true, false), "a fade over the list, none at its end");
}

#[gpui::test]
fn nothing_running_draws_no_servers_or_lineage(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card-idle");
    assert!(at(vcx, "obs-version-control").is_some(), "control: the card is drawn");
    assert!(at(vcx, "obs-servers").is_none() && at(vcx, "obs-lineage").is_none(), "nothing running: no section, no None");
}

#[gpui::test]
fn the_usage_reads_the_threads_model_with_every_label_whole(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    assert!(at(vcx, "obs-window-weekly").is_some(), "control: the plan's weekly window");
    assert!(at(vcx, "obs-window-weekly-fable").is_none(), "an Opus thread shows no Fable window");
    // One type size for rows: the meters' words at the rows' size, no longer the smaller META.
    // Contract change: Context left Usage for its own
    // section, whose head says the word; its row has none (context_panel_tests).
    for (sel, words) in [("obs-window-session-words", "Session"), ("obs-window-weekly-words", "Weekly")] {
        let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        let whole = vcx.update(|win, _| nova_kit::typeface::text_width(words, nova_kit::Role::SECONDARY, win));
        assert!(f32::from(b.size.width) >= whole, "{sel} holds its words whole ({} >= {whole})", f32::from(b.size.width));
    }
}

/// Coordinator's r2 review of ob-card-long: the repository's name ran past the card and the branch drew over "+30 -5".
/// At long names and at both text sizes, every row's words end before its figures, and everything inside the card.
#[gpui::test]
fn long_words_end_before_their_figures_inside_the_card(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    for size in [TextSize::Default, TextSize::Large] {
        cx.update(|cx| nova_kit::theme::set_text_size(size, cx));
        let vcx = scene(cx, "ob-card-long");
        // The commits wait behind the branch's press.
        click(vcx, "obs-repo");
        let card = at(vcx, "obs-card").expect("the card");
        // Coordinator's r4 review: the sample thread opened one pull request (the merged one it showed was another's).
        for i in ["branch", "pr-0", "commit-0", "child-0", "child-1"] {
            let (w, e) = (format!("obs-{i}-words"), format!("obs-{i}-end"));
            let words = at(vcx, &w).unwrap_or_else(|| panic!("{w} is drawn"));
            let figures = at(vcx, &e).unwrap_or_else(|| panic!("{e} is drawn"));
            assert!(words.right() <= figures.left() + px(0.5), "{size:?}: {w} ends before {e}: {words:?} then {figures:?}");
            assert!(figures.right() <= card.right(), "{size:?}: {e} inside the card: {figures:?} in {card:?}");
        }
        // A script is a compact run button; its command is its tooltip. Contract change (Context's totals stood under
        // its share): Context reads as a plan window, its share at the bar's end and its count on the bar's hover.
        for sel in ["obs-repo-name", "obs-server-0-words", "obs-script-0", "obs-context-figure", "obs-window-weekly-end"] {
            let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            assert!(b.right() <= card.right(), "{size:?}: {sel} ends inside the card: {b:?} in {card:?}");
        }
        let long = obs::sample_long();
        let repo = long.repo.expect("the sample's repository");
        for (sel, text) in [("obs-repo-name", repo.name.to_string()), ("obs-branch-words", repo.branch.expect("its branch").to_string())] {
            let b = at(vcx, sel).expect("drawn");
            let whole = vcx.update(|win, _| nova_kit::typeface::text_width(&text, nova_kit::Role::SECONDARY, win));
            assert!(f32::from(b.size.width) < whole, "control, {size:?}: {sel} is narrower than its words, so it ends in an ellipsis");
        }
        // r5 large text: the long repository name took the whole row and the branch drew nothing.
        let branch = at(vcx, "obs-branch-words").expect("drawn");
        assert!(f32::from(branch.size.width) >= obs::BRANCH_MIN - 0.5, "{size:?}: the branch keeps some words beside a long name: {branch:?}");
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
}

/// Coordinator's r4 review ("what does 'Launch page copy #39' mean?... If it's a related or merged PR, drop it"):
/// the card opens with the open pull requests, two at most; a merged or closed one waits behind "Show N more", and
/// with none open the latest stands alone.
#[test]
fn the_card_opens_with_the_open_pull_requests_and_the_rest_wait() {
    use obs::PrState::{Closed, Merged, Open};
    let pr = |n: u32, state| obs::Pr { number: Some(n), title: format!("Pull request {n}").into(), state, checks: None };
    assert_eq!(obs::first_prs(&[pr(42, Open), pr(39, Merged)]), 1, "the open one; the merged one waits");
    assert_eq!(obs::first_prs(&[pr(3, Open), pr(2, Open), pr(1, Open)]), obs::PRS_SHOWN, "two open at most");
    assert_eq!(obs::first_prs(&[pr(39, Merged), pr(38, Closed)]), 1, "none open: the latest alone");
    assert_eq!(obs::first_prs(&[]), 0, "none: no row");
}

#[test]
fn a_bar_paces_its_window_and_warns_ahead() {
    let now = 1_000_000_000_000;
    let t = nova_kit::Theme::for_mode(nova_kit::Mode::Light);
    let week = 7 * 24 * 60;
    // Two days of seven gone.
    let ahead = window(50., week, 5 * 24 * 60, now);
    let p = obs::pace(&ahead, now).expect("a window with a reset and a length is paced");
    assert!((p.elapsed - 2. / 7.).abs() < 0.001, "the tick stands where the window's clock is: {}", p.elapsed);
    assert!(p.ahead, "half used two days in is ahead");
    assert_eq!(obs::bar_ink(&ahead, now, &t), t.warn, "ahead of pace: the warning ink");
    let under = window(20., week, 5 * 24 * 60, now);
    assert!(!obs::pace(&under, now).expect("paced").ahead, "a fifth used two days in is not");
    assert_ne!(obs::bar_ink(&under, now, &t), t.warn, "on pace: the quiet ink");
    let mut no_reset = under.clone();
    no_reset.resets_at = None;
    assert_eq!(obs::pace(&no_reset, now), None, "no reset: no tick");
}

/// Contract change (a little smaller). Before,
/// it was the narrowest that kept every row whole. Now it is at most 240, and a long title ends in an ellipsis
/// inside it instead of setting its width.
#[cfg(target_os = "macos")]
#[test]
fn the_card_is_at_most_240_and_a_long_title_ends_in_an_ellipsis() {
    // The Mac's text system and the app's own face, so the words measure as they draw (the test text system gives
    // every letter the same width, a fifth wider than Inter's).
    let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
    app.update(nova_kit::typeface::register);
    let vcx = scene(&mut app, "ob-card");
    let card = at(vcx, "obs-card").expect("the card");
    assert!((f32::from(card.size.width) - obs::CARD_W).abs() < 0.5, "the card stands at its width: {card:?}");
    const { assert!(obs::CARD_W <= 240., "at most 240, a little smaller than r5's 264") };
    for sel in ["obs-head", "obs-repo-name", "obs-branch-words", "obs-branch-end", "obs-pr-0-words", "obs-pr-0-end", "obs-server-0", "obs-child-0", "obs-child-1"] {
        let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        assert!(b.left() >= card.left() && b.right() <= card.right(), "{sel} stays inside the card: {b:?} in {card:?}");
    }
    let name = obs::sample().repo.expect("the sample's repository").name.to_string();
    let drawn = at(vcx, "obs-repo-name").expect("drawn");
    let whole = vcx.update(|win, _| nova_kit::typeface::text_width(&name, nova_kit::Role::SECONDARY, win));
    assert!(f32::from(drawn.size.width) >= whole - 0.5, "control: a short name reads whole ({} >= {whole})", f32::from(drawn.size.width));
    let title = obs::sample().prs[0].title.to_string();
    let drawn = at(vcx, "obs-pr-0-words").expect("drawn");
    let whole = vcx.update(|win, _| nova_kit::typeface::text_width(&title, nova_kit::Role::SECONDARY, win));
    assert!(f32::from(drawn.size.width) < whole - 1., "the long title is cut short of its {whole}, not the card widened: {drawn:?}");
}

/// The header's ..., (i) and </> a bit bigger, so they read as clickable. Each is the kit's 28 round icon
/// button with its hover fill, its glyph at the chat box's 18 (the kit's default is 16); the + beside them too.
/// Contract change (the </> header button is dropped, Code is in the + menu).
#[gpui::test]
fn the_headers_icons_read_bigger(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    for sel in ["hdr-thread-more", "hdr-pane", "hdr-panels"] {
        let glyph = at(vcx, &format!("{sel}-glyph")).unwrap_or_else(|| panic!("{sel} draws its glyph"));
        assert!((f32::from(glyph.size.width) - super::HEADER_ICON).abs() < 0.5, "{sel}'s glyph is {} wide, not {}: {glyph:?}", glyph.size.width, super::HEADER_ICON);
    }
    const { assert!(super::HEADER_ICON > 16., "bigger than the kit's 16") };
}

/// What the pane in `vcx`'s window shows, by the + menu's names.
fn shows(vcx: &mut VisualTestContext) -> Option<crate::pages::surfaces::panels::Panel> {
    vcx.update(|w, cx| crate::pages::surfaces::frame::shown_pane(w).and_then(|st| crate::pages::surfaces::panels::showing(st.read(cx))))
}

/// Draws `n` frames.
fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

/// The + chooses which panels show: the header's + lists Changes,
/// Files, Code, Browser and Preview; a pick opens that panel beside the chat (T3 Code's right panel), and a pick of the
/// one showing shuts it, each one click.
#[gpui::test]
fn the_plus_opens_a_panel_beside_the_chat_and_shuts_it(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::Panel;
    let vcx = scene(cx, "ob-card");
    assert_eq!(shows(vcx), None, "control: the thread opens with its pane shut");
    assert!(at(vcx, "pane-tabs").is_none(), "control: no pane tabs");
    click(vcx, "hdr-panels");
    for p in Panel::ALL {
        assert!(at(vcx, &format!("panels-{}", p.key())).is_some(), "the + lists {}", p.words());
    }
    click(vcx, "panels-browser");
    assert_eq!(shows(vcx), Some(Panel::Browser), "a pick opens the pane on it");
    let (chat, tabs) = (at(vcx, "composer-column").expect("the chat"), at(vcx, "pane-tabs").expect("the pane's tabs"));
    assert!(chat.right() <= tabs.left(), "the panel stands beside the chat: {chat:?} then {tabs:?}");
    // With the pane open the + stays beside the chat's ... and (i), clear of the pane's tabs (it took their room).
    let (plus, details) = (at(vcx, "hdr-panels").expect("the +"), at(vcx, "hdr-pane").expect("(i)"));
    assert!(plus.left() >= details.right() && plus.right() <= tabs.left(), "the + follows (i) over the chat: {details:?} {plus:?} {tabs:?}");
    click(vcx, "hdr-panels");
    click(vcx, "panels-code");
    assert_eq!(shows(vcx), Some(Panel::Code), "another pick moves the pane to it");
    click(vcx, "hdr-panels");
    click(vcx, "panels-code");
    assert_eq!(shows(vcx), None, "a pick of the one showing shuts it");
    // Contract change (B1 fluid motion): closing slides the pane out on the drawer token, where it was cut in one
    // frame; the slide runs out before the shut page is read.
    nova_kit::motion::run_out();
    frames(vcx, 1);
    assert!(at(vcx, "pane-tabs").is_none(), "and the chat has its width back");
}

/// Each thread keeps its panel choice for the next time it opens, shut included.
#[gpui::test]
fn a_threads_panel_choice_is_kept(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::{stored, Panel};
    let dir = std::env::temp_dir().join(format!("ob-panels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SEQUENCE_DATA", &dir);
    crate::pages::foundations::settings::enable_for_this_test();
    let thread = crate::pages::surfaces::SAMPLE_THREAD;
    assert_eq!(stored(thread), None, "control: no choice before a pick");
    let vcx = scene(cx, "ob-card");
    assert_eq!(stored(thread), None, "control: opening keeps nothing");
    click(vcx, "hdr-panels");
    click(vcx, "panels-changes");
    assert_eq!(stored(thread), Some(Some(Panel::Changes)), "the pick is kept for the thread");
    // The thread opens again in a window of its own (one thread view draws in one window at a time).
    vcx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    let vcx = scene(cx, "ob-card");
    assert_eq!(shows(vcx), Some(Panel::Changes), "the thread opens again on its panel");
    click(vcx, "pane-close");
    assert_eq!(stored(thread), Some(None), "shut is kept too");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Display frames served as the platform serves them: each runs the frame callbacks, and the test app draws the window
/// when they, or anything else (a wake), made it dirty. Returns the frames asked for.
fn display_frames(vcx: &mut VisualTestContext, n: usize) -> usize {
    let mut asked = 0;
    for _ in 0..n {
        vcx.run_until_parked();
        asked += vcx.update(|w, cx| w.simulate_next_frame(cx));
    }
    asked
}

/// A3d: an open Browser panel whose browser sends nothing new draws nothing, and draws once for each frame it sends, on
/// the next display frame. The picture asked for every display frame to poll its source, so an idle panel redrew at the
/// display's rate (60 to 120 a second) as long as it was open.
#[gpui::test]
fn an_idle_browser_panel_draws_nothing_and_once_per_frame_that_lands(cx: &mut TestAppContext) {
    use crate::pages::surfaces::stream::{staged_repaint, woken};
    let vcx = scene(cx, "ob-browser");
    let (asks, _) = crate::pages::surfaces::stream::staged_counters().expect("the scene feeds a fake browser");
    let repaint = staged_repaint().expect("the fake's repaint");
    assert!(at(vcx, "browser-stream-picture").is_some(), "control: the picture is drawn");
    assert!(vcx.update(|w, cx| crate::pages::surfaces::frame::shown_pane(w).and_then(|st| st.read(cx).stream.as_ref().and_then(|s| s.frame_size()))).is_some(), "control: a frame is on screen");
    // The rest of the scene settles first (its tabs and marks land), so what is left is the picture's own.
    display_frames(vcx, 30);
    const N: usize = 60;
    let a0 = asks.get();
    let asked = display_frames(vcx, N);
    let renders = asks.get() - a0;
    eprintln!("A3d idle: {N} display frames, {renders} picture renders, {asked} frames asked for");
    assert_eq!((renders, asked), (0, 0), "idle over {N} display frames, the picture renders {renders} times and asks for {asked} frames");
    for k in 1..=3 {
        let (a0, w0) = (asks.get(), woken());
        repaint.frame();
        display_frames(vcx, 1);
        assert_eq!((asks.get() - a0, woken() - w0), (1, 1), "frame {k} lands: the picture draws on the next display frame, once");
        let a0 = asks.get();
        let asked = display_frames(vcx, N);
        assert_eq!((asks.get() - a0, asked), (0, 0), "then nothing until the next frame lands");
    }
    // Hidden behind another panel, a frame that lands draws nothing; shown again, the panel draws the newest.
    click(vcx, "hdr-panels");
    click(vcx, "panels-changes");
    let a0 = asks.get();
    repaint.frame();
    display_frames(vcx, N);
    assert_eq!(asks.get(), a0, "hidden, a frame that lands draws nothing");
    click(vcx, "hdr-panels");
    click(vcx, "panels-browser");
    assert!(asks.get() > a0, "shown again, it draws and asks for the newest");
}

/// A stream replaced (another browser attached in its place) stops its wakes: the old source sees its picture gone, and
/// its wakes draw nothing.
#[gpui::test]
fn a_replaced_stream_lets_its_source_go(cx: &mut TestAppContext) {
    use crate::pages::surfaces::stream::{attach, staged_repaint, woken, Fake};
    let vcx = scene(cx, "ob-browser");
    let old = staged_repaint().expect("the fake's repaint");
    let wake = old.wake().expect("the picture drew, so it gave its source a wake");
    assert!(!wake.closed(), "control: open, the picture listens");
    let (next, (asks, _)) = Fake::stream();
    vcx.update(|w, cx| {
        let st = crate::pages::surfaces::frame::shown_pane(w).expect("the pane");
        attach(&st, next, w, cx);
    });
    settle(vcx);
    assert!(asks.get() > 0, "control: the new stream draws");
    assert!(wake.closed(), "the old stream's picture is gone and its source can stop sending");
    let w0 = woken();
    old.frame();
    display_frames(vcx, 3);
    assert_eq!(woken(), w0, "the old source's wakes reach nothing");
}

/// The Pilot's side pane holds the live browser: the Browser panel draws a stream of frames, asking its
/// source each time it draws while it shows and for none while it is hidden behind another panel or the pane is shut.
#[gpui::test]
fn a_hidden_browser_panel_asks_for_no_frames(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::Panel;
    let vcx = scene(cx, "ob-browser");
    let (asks, _) = crate::pages::surfaces::stream::staged_counters().expect("the scene feeds a fake browser");
    assert_eq!(shows(vcx), Some(Panel::Browser), "the scene opens on the Browser panel");
    let pic = at(vcx, "browser-stream-picture").expect("the panel draws the picture");
    assert!(f32::from(pic.size.width) > 0. && f32::from(pic.size.height) > 0., "the picture has its size: {pic:?}");
    let n = asks.get();
    frames(vcx, 3);
    assert!(asks.get() >= n + 3, "control: shown, it asks each frame ({n} then {})", asks.get());
    click(vcx, "hdr-panels");
    click(vcx, "panels-changes");
    let n = asks.get();
    frames(vcx, 3);
    assert_eq!(asks.get(), n, "behind another panel it asks for none");
    click(vcx, "hdr-panels");
    click(vcx, "panels-browser");
    let n = asks.get();
    frames(vcx, 2);
    assert!(asks.get() > n, "shown again, it asks again");
    click(vcx, "hdr-panels");
    click(vcx, "panels-browser");
    assert_eq!(shows(vcx), None, "the pane is shut");
    // Contract change (B1 fluid motion): closing slides the pane out on the drawer token, where it was cut in one
    // frame; the slide runs out before the shut page is read.
    nova_kit::motion::run_out();
    frames(vcx, 1);
    let n = asks.get();
    frames(vcx, 3);
    assert_eq!(asks.get(), n, "shut, it asks for none");
}

/// Review of r6 (ob-browser): the page stopped at about y 697 of 1231 with bare grey under it. The browser's viewport
/// fills its panel down to the window's bottom, as any browser's does, at the default window and a large one, and the
/// page is drawn across all of it (its frame laid out at the viewport's size).
#[gpui::test]
fn the_browser_viewport_fills_its_panel_to_the_window_bottom(cx: &mut TestAppContext) {
    use nova_kit::units::{WINDOW_H, WINDOW_W};
    let vcx = scene(cx, "ob-browser");
    for (w, h) in [(WINDOW_W, WINDOW_H), (2560., 1440.)] {
        vcx.simulate_resize(size(px(w), px(h)));
        settle(vcx);
        frames(vcx, 3);
        settle(vcx);
        let floor = f32::from(vcx.update(|win, _| win.viewport_size().height));
        let panel = at(vcx, "browser-stream").expect("the Browser panel");
        let pic = at(vcx, "browser-stream-picture").expect("the viewport");
        let tabs = at(vcx, "pane-tabs").expect("the pane's tabs");
        assert!((f32::from(panel.bottom()) - floor).abs() < 0.5, "control: at {w}x{h} the panel's body runs to the window's bottom {floor}: {panel:?}");
        assert!(f32::from(panel.top()) >= f32::from(tabs.bottom()) - 0.5, "control: at {w}x{h} the body starts under the header: {panel:?} under {tabs:?}");
        let off = [pic.left() - panel.left(), pic.top() - panel.top(), pic.right() - panel.right(), pic.bottom() - panel.bottom()];
        assert!(off.iter().all(|d| f32::from(*d).abs() < 0.5), "at {w}x{h} the viewport fills the panel to its bottom: {pic:?} in {panel:?}");
        let k = vcx.update(|win, _| win.scale_factor());
        let frame = vcx
            .update(|win, cx| crate::pages::surfaces::frame::shown_pane(win).and_then(|st| st.read(cx).stream.as_ref().and_then(|s| s.frame_size())))
            .expect("a frame is drawn");
        let want = (f32::from(pic.size.width) * k, f32::from(pic.size.height) * k);
        assert!((frame.0 - want.0).abs() <= 1. && (frame.1 - want.1).abs() <= 1., "at {w}x{h} the page is laid out at the viewport's {want:?}, not {frame:?}");
    }
}

/// A press on the picture reaches the sink at its point in the frame's own pixels, and then the keys typed do. Rewritten
/// with the viewport fill (review of r6): the frame is the viewport's size now, not the fake's first 960 by 600.
#[gpui::test]
fn the_browser_panel_sends_a_press_and_keys_back(cx: &mut TestAppContext) {
    use crate::pages::surfaces::stream::Input;
    let vcx = scene(cx, "ob-browser");
    let (_, inputs) = crate::pages::surfaces::stream::staged_counters().expect("the scene feeds a fake browser");
    assert!(inputs.borrow().is_empty(), "control: nothing sent before a press");
    let pic = at(vcx, "browser-stream-picture").expect("the picture");
    let (fw, fh) = vcx
        .update(|win, cx| crate::pages::surfaces::frame::shown_pane(win).and_then(|st| st.read(cx).stream.as_ref().and_then(|s| s.frame_size())))
        .expect("a frame is drawn");
    let point = gpui::point(pic.left() + pic.size.width / 4., pic.top() + pic.size.height / 2.);
    vcx.simulate_click(point, Modifiers::none());
    settle(vcx);
    match inputs.borrow().as_slice() {
        [Input::Click { x, y }] => {
            assert!((x - fw / 4.).abs() <= 2. && (y - fh / 2.).abs() <= 2., "the press lands at its point of the {fw}x{fh} frame: {x} {y}")
        }
        other => panic!("one press reached the sink: {other:?}"),
    }
    vcx.simulate_keystrokes("a");
    assert!(matches!(inputs.borrow().last(), Some(Input::Key(k)) if k.key == "a"), "a key reaches the sink: {:?}", inputs.borrow());
}

// Side panels and the header's buttons.

/// The run card goes away completely, not to its rail, when another side panel (Browser, Files, Changes) opens.
/// Each panel the + opens takes the
/// run card away entirely, its rail too, and the chat has the rail's room back.
#[gpui::test]
fn opening_a_panel_takes_the_details_away_completely(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::Panel;
    let vcx = scene(cx, "ob-card");
    assert!(at(vcx, "obs-card").is_some(), "control: the run card stands at the chat's right");
    for p in [Panel::Browser, Panel::Files, Panel::Changes, Panel::Code, Panel::Preview] {
        click(vcx, "hdr-panels");
        click(vcx, &format!("panels-{}", p.key()));
        assert_eq!(shows(vcx), Some(p), "the + opens {}", p.words());
        for sel in ["obs-card", "obs-rail", "obs-rail-context", "details-pane"] {
            assert!(at(vcx, sel).is_none(), "with {} open, no {sel} is drawn", p.words());
        }
        // The rail's room is the chat's again: its box reaches to within a gutter of the panel, no rail's width kept.
        let (chat, boxed) = (at(vcx, "pane-chat").expect("the chat"), at(vcx, "composer-column").expect("the chat box"));
        assert!(f32::from(chat.right() - boxed.right()) < obs::RAIL_W, "with {} open no rail's room stands beside the box: {boxed:?} in {chat:?}", p.words());
    }
}

/// One side panel at a time: with a panel open, (i) shuts it and opens Details; a panel the + opens then shuts
/// Details.
#[gpui::test]
fn details_and_a_panel_take_turns(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::Panel;
    // A closed pane slides out on the real clock and keeps its selector while it leaves, so on a fast machine the last
    // check ran mid-slide and failed (it passed only when load made the slide finish first). At rest (this thread's,
    // so no other test inherits it) a close is immediate, as in the Details model-row test in chat/mod.rs.
    nova_kit::motion::set_rest(true);
    let vcx = scene(cx, "ob-browser");
    assert_eq!(shows(vcx), Some(Panel::Browser), "control: the Browser panel is open");
    assert!(at(vcx, "details-pane").is_none(), "control: Details is shut");
    click(vcx, "hdr-pane");
    assert_eq!(shows(vcx), None, "(i) shuts the panel");
    assert!(at(vcx, "details-pane").is_some(), "and opens Details");
    click(vcx, "hdr-panels");
    click(vcx, "panels-changes");
    assert_eq!(shows(vcx), Some(Panel::Changes), "the + opens Changes");
    assert!(at(vcx, "details-pane").is_none(), "which shuts Details");
}

/// The difference between the code, three-dot, Details and plus icons was
/// unclear. The header keeps three buttons with distinct jobs, in this order, each naming itself on hover: ... Thread
/// actions, (i) Details, + Add panel. The </> is gone (Code is in the + menu). The same three stand over the chat with a
/// panel open.
#[gpui::test]
fn the_header_holds_three_buttons_that_name_themselves(cx: &mut TestAppContext) {
    for id in ["ob-card", "ob-browser"] {
        let vcx = scene(cx, id);
        let mut left = f32::MIN;
        for (sel, words) in [("hdr-thread-more", "Thread actions"), ("hdr-pane", "Details"), ("hdr-panels", "Add panel")] {
            let b = at(vcx, sel).unwrap_or_else(|| panic!("{id}: {sel} is drawn"));
            assert!(f32::from(b.left()) > left, "{id}: {sel} stands after the one before it");
            left = f32::from(b.left());
            vcx.simulate_mouse_move(b.center(), None, Modifiers::none());
            vcx.executor().advance_clock(std::time::Duration::from_millis(301));
            vcx.run_until_parked();
            assert!(at(vcx, &format!("tooltip-{words}")).is_some(), "{id}: {sel} names itself {words:?} on hover");
        }
        assert!(at(vcx, "pane-reopen").is_none(), "{id}: no </> button");
        vcx.update(|w, _| w.remove_window());
        cx.run_until_parked();
    }
}

/// The code icon did not fit the word: the + menu's Code wears the kit's braces, neither the
/// bare </> nor the file it wore, and no two rows share a glyph.
#[test]
fn the_menus_code_wears_the_braces() {
    use crate::pages::surfaces::panels::Panel;
    assert_eq!(Panel::Code.glyph(), "braces");
    assert!(nova_kit::icons::path("braces").is_some(), "the kit draws it");
    let mut glyphs: Vec<&str> = Panel::ALL.iter().map(|p| p.glyph()).collect();
    glyphs.sort_unstable();
    glyphs.dedup();
    assert_eq!(glyphs.len(), Panel::ALL.len(), "each row its own glyph");
}

/// The card read chunky: it uses the vertical length a bit more, with space between Servers, Lineage, Usage and the
/// block on top. Every piece stays: the computer, its
/// scripts and the repository stand as one block on top, then Servers, Lineage and Usage, each with clear air above its
/// label; every row stands one height; the card grows taller and keeps its 240.
#[gpui::test]
fn the_cards_sections_stand_apart_with_air_above_each_label(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-card");
    let card = at(vcx, "obs-card").expect("the card");
    assert!(f32::from(card.size.width) <= 240.5, "the card keeps its width: {card:?}");
    let b = |vcx: &mut VisualTestContext, sel: &str| at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    let (head, scripts, repo) = (b(vcx, "obs-head"), b(vcx, "obs-workspace"), b(vcx, "obs-version-control"));
    let (servers, lineage, usage) = (b(vcx, "obs-servers"), b(vcx, "obs-lineage"), b(vcx, "obs-usage"));
    let gap = |a: Bounds<Pixels>, c: Bounds<Pixels>| f32::from(c.top() - a.bottom());
    for (a, c, what) in [(head, scripts, "the computer and its scripts"), (scripts, repo, "the scripts and the repository")] {
        assert!(gap(a, c) >= 8. - 0.5, "{what} stand apart within the block on top: {}", gap(a, c));
    }
    for (a, c, what) in [(repo, servers, "the block on top and Servers"), (servers, lineage, "Servers and Lineage"), (lineage, usage, "Lineage and Usage")] {
        assert!(gap(a, c) >= 16. - 0.5, "clear air between {what}: {}", gap(a, c));
    }
    // Contract change: Context is no longer one row (its figure, its totals, its bar, then Compact context), so it left
    // this list; its lines are checked with the card's other Context tests.
    for sel in ["obs-head", "obs-head-servers", "obs-server-0", "obs-head-lineage", "obs-child-0", "obs-child-1", "obs-previous", "obs-head-usage", "obs-head-context"] {
        let r = b(vcx, sel);
        assert!((f32::from(r.size.height) - obs::ROW_H).abs() < 0.5, "{sel} stands one row high: {r:?}");
    }
    let shown = b(vcx, "obs-card-scroll");
    assert!(usage.bottom() <= shown.bottom() + px(0.5), "the card grows to hold Usage whole at the reference window: {usage:?} in {shown:?}");
}

/// Review of r7 (ob-browser): "the address bar is an empty white strip, with no URL and no back, forward or reload".
/// The Browser opened from a thread with a server stands at that server (its run card's server row): its address in the
/// field, after back, forward and reload, all over the page. Control: another thread's server, another address.
#[gpui::test]
fn the_browser_opened_from_a_thread_shows_its_servers_address(cx: &mut TestAppContext) {
    use nova_kit::units::{WINDOW_H, WINDOW_W};
    let vcx = scene(cx, "ob-browser");
    let page = at(vcx, "browser-stream-picture").expect("the page");
    let mut left = f32::MIN;
    for sel in ["browser-stream-back", "browser-stream-forward", "browser-stream-reload", "browser-stream-url"] {
        let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        assert!(f32::from(b.left()) > left, "{sel} stands after the one before it");
        assert!(b.bottom() <= page.top() + px(0.5), "{sel} stands over the page: {b:?} over {page:?}");
        left = f32::from(b.left());
    }
    let field = at(vcx, "browser-stream-url").expect("the address field");
    let words = at(vcx, "browser-stream-url:localhost:5173").expect("the field carries the thread's server");
    assert!(field.contains(&words.center()) && f32::from(words.size.width) > 0., "its address drawn in the field: {words:?} in {field:?}");
    vcx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    crate::chat::stage(Moment::Thread102);
    let route = crate::pages::surfaces::scene_route("browser");
    obs::stage(Some(obs::Stage { sample: obs::Sample::Long, ..Default::default() }));
    crate::pages::surfaces::stream::stage_fake(&route);
    let vcx = open(cx, route, WINDOW_W, WINDOW_H);
    assert!(at(vcx, "browser-stream-url:localhost:51730").is_some(), "another thread's server, its address");
    assert!(at(vcx, "browser-stream-url:localhost:5173").is_none(), "and not the first one's");
}

/// Review of r7: back, forward and reload go to the browser, as a press on its page does.
#[gpui::test]
fn the_browsers_back_forward_and_reload_reach_it(cx: &mut TestAppContext) {
    use crate::pages::surfaces::stream::Input;
    let vcx = scene(cx, "ob-browser");
    let (_, inputs) = crate::pages::surfaces::stream::staged_counters().expect("the scene feeds a fake browser");
    for sel in ["browser-stream-back", "browser-stream-forward", "browser-stream-reload"] {
        click(vcx, sel);
    }
    assert_eq!(inputs.borrow().as_slice(), [Input::Back, Input::Forward, Input::Reload]);
}
