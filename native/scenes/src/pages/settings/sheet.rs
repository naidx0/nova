//! The Settings sheet (A9, Reason's R6): the settings nav under a "Back to app" row and the page's
//! own body in one card over the screen it was opened from. In-app dispatches of `Route::Settings*`
//! open it through `Nova::go_to` (the gear, Ctrl+,, the palette, the pages menu); a route set
//! directly — a deep link, a scene, `Nova::new` — still draws the full page.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, px, App, Div, ElementId, Global, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Window,
};
use nova_kit::controls::{card, ListRow};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, root_size};
use nova_kit::theme::ActiveTheme;
use nova_kit::u;
use nova_kit::units::{sp_4, sp_5};
use nova_shell::Route;

use super::{column, content, entry, nav_slug, parse, settings_nav, ui};
use super::{Last, GROUPS, NAV_ICON, NAV_ICON_X, NAV_ROW, NAV_W};
use nova_kit::motion::present::Push;

/// The card's least inset from each window edge on a small window; on a larger one it stops at [`MAX_W`] x [`MAX_H`].
pub const EDGE: f32 = 24.;
/// The card's size on a roomy window: a desktop settings window (walk 23:21, "it's so ridiculously hyper small now";
/// the call: "roughly 860-960 wide and 600-720 tall, clamped to the window minus a margin"). Owner, walk Nov 29 17:13:
/// "Settings, I can't really tell if it got bigger": the 960 card held a 671 column whatever the rows' cap; 1120 holds
/// the 800 rows beside the rail, still a clear step inside the default window.
/// The coordinator's call on that walk: about 88% of the window, capped near 1600.
pub const MAX_W: f32 = 1600.;
/// The card's share of the window, each way.
pub const SHARE: f32 = 0.88;
pub const MAX_H: f32 = 1200.;
/// The card it was (960 x 720 inside the margin): bigger never means smaller, so on a small window, where 88% leaves
/// less than that, the card still reaches the margin.
const WAS: (f32, f32) = (960., 720.);

// The width the body column may use inside the open sheet, set while the card draws so
// `super::column_w` stops measuring the window.
thread_local! {
    static AVAIL: Cell<Option<f32>> = const { Cell::new(None) };
}

/// The body's available width while the sheet draws, else None (the full page measures the window).
pub(crate) fn avail() -> Option<f32> {
    AVAIL.with(|c| c.get())
}

fn with_avail<R>(w: f32, f: impl FnOnce() -> R) -> R {
    let was = AVAIL.with(|c| c.replace(Some(w)));
    let r = f();
    AVAIL.with(|c| c.set(was));
    r
}

/// The nav slug the open sheet shows; the global exists only while the sheet is open (its
/// `on_close` removes it), so it also marks whether a sheet is up.
#[derive(Default)]
struct Sheet(SharedString, Option<Push>);
impl Global for Sheet {}

/// The slug the open sheet shows; `None` while no sheet is up.
pub fn shown(cx: &App) -> Option<SharedString> {
    cx.try_global::<Sheet>().map(|s| s.0.clone())
}

fn sheet_w() -> f32 {
    let w = root_size().0;
    (w * SHARE).min(MAX_W).max(WAS.0).min(w - 2. * EDGE).max(NAV_W + 1. + 2. * ui::SHEET_INSET)
}

fn sheet_h() -> f32 {
    let h = root_size().1;
    (h * SHARE).min(MAX_H).max(WAS.1).min(h - 2. * EDGE).max(360.)
}

/// `route` names Settings (`Route::Settings`, or `Route::SettingsPage` for a page of its own — a
/// `Route::Page` is Customize's and never reaches here): open the sheet on it, or swap the open
/// sheet's page, and return true — the route underneath stays. Dispatched from a Settings route
/// itself (`current`), it returns false so the page's own nav moves the route as it always has —
/// no sheet over a sheet.
pub fn open_for(route: &Route, current: &Route, window: &mut Window, cx: &mut App) -> bool {
    if matches!(current, Route::Settings | Route::SettingsPage(_)) {
        return false;
    }
    // New Pilot is its own focus card, not a page of the sheet (the sidebar's plus and the New menu name this route).
    if matches!(route, Route::SettingsPage(s) if s.as_ref() == "pilots/new") {
        super::describe::open(window, cx);
        return true;
    }
    let slug: SharedString = match route {
        Route::Settings => entry(cx),
        Route::SettingsPage(slug) => slug.clone(),
        _ => return false,
    };
    if cx.try_global::<Sheet>().is_some() {
        // Walk r6 (owner, Nov 29: "it's just snap frame... no motion"): a page switch pushes the new page in from the
        // side it is reached from (docs/brand/MOTION.md); the rail stays.
        let s = cx.default_global::<Sheet>();
        if s.0 != slug {
            s.1 = Some(Push::start(push_dir(&s.0, &slug)));
        }
        s.0 = slug;
        overlays::layer(cx).update(cx, |_, cx| cx.notify());
        return true;
    }
    cx.set_global(Sheet(slug, None));
    let mut o = crate::pages::modal::overlay_fit(|window, cx| {
        sheet(window, cx).into_any_element()
    });
    o.on_close = Some(Rc::new(|_, cx| drop(cx.remove_global::<Sheet>())));
    overlays::open(o, window, cx);
    true
}

/// Opens the sheet on `slug` (a nav slug like "workspaces/harbor"; a bare `Route::Settings` uses
/// the page shown last), for scene staging.
pub fn open(slug: &str, window: &mut Window, cx: &mut App) {
    cx.set_global(Sheet(slug.into(), None));
    let mut o = crate::pages::modal::overlay_fit(|window, cx| {
        sheet(window, cx).into_any_element()
    });
    o.on_close = Some(Rc::new(|_, cx| drop(cx.remove_global::<Sheet>())));
    overlays::open(o, window, cx);
}

/// Which way a move from page `from` to page `to` pushes: +1 (from the right) down the rail or deeper into a row's
/// page, -1 (from the left) up the rail or back out.
fn push_dir(from: &str, to: &str) -> f32 {
    let row = |s: &str| {
        let shown = nav_slug(parse(s).0);
        GROUPS.iter().flat_map(|(_, rows)| rows.iter()).position(|r| r.0 == shown)
    };
    match (row(from), row(to)) {
        (Some(a), Some(b)) if a != b => if b > a { 1.0 } else { -1.0 },
        _ => if to.len() >= from.len() { 1.0 } else { -1.0 },
    }
}

fn sheet(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // A closed sheet fading out (its global already gone) draws the page it showed, the one used last, and leaves the
    // global absent: recreating it here would make the next entry think a sheet is still open and open none.
    let (slug, tr) = cx.try_global::<Sheet>().map(|s| (s.0.clone(), s.1)).unwrap_or_else(|| (entry(cx), None));
    let pane = tr.filter(Push::active).map(|p| p.tick(window, cx)).unwrap_or(nova_kit::motion::present::Presence::REST);
    let (sub, arg) = parse(&slug);
    super::tab_link(sub, &slug, cx);
    let shown = nav_slug(sub);
    if !shown.is_empty()
        && !nova_kit::overlays::drawing_ghost()
        && cx
            .try_global::<Last>()
            .is_none_or(|l| l.0.as_ref() != shown)
    {
        cx.set_global(Last(shown.into()));
        crate::pages::foundations::settings::set("nav.last_settings", shown);
    }
    let w = sheet_w();
    // BRAND 6: a window-sized surface has corners of 20. A clip follows the box, not its corners, so the rail carries
    // the same corners on its own side or its grey shows square past the sheet's edge.
    let corner = card::RADIUS;
    card::frame(cx)
        .debug_selector(|| "settings-sheet".into())
        .bg(t.bg)
        .shadow(t.shadow_popover())
        .w(u(w))
        .h(u(sheet_h()))
        .flex()
        .flex_row()
        .child(
            div()
                .flex_none()
                .w(u(NAV_W))
                .h_full()
                .flex()
                .flex_col()
                // Reason 06 (walk-r2 lane L): the rail is the page's own ground, a hairline between it and the page (was
                // the sidebar's grey, a grey box down the card's side).
                .bg(t.bg)
                .rounded_tl(u(corner))
                .rounded_bl(u(corner))
                .debug_selector(|| "settings-sheet-rail".into())
                .child(back_row(cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(settings_nav(shown, window, cx)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .relative()
                .overflow_hidden()
                // Every page reflows to the card's column (it cannot hold the reference's 760 beside the rail); a pushed
                // page travels in from its side as it fades in, clipped to the pane.
                .child(
                    div()
                        .debug_selector(|| "settings-sheet-pane".into())
                        .size_full()
                        .relative()
                        .left(u(pane.dx))
                        .opacity(pane.alpha)
                        .child(with_avail(w - NAV_W - 1., || column(content(sub, arg, window, cx), true, cx))),
                ),
        )
}

/// Reason's rail header: a back row over the grouped nav that returns to the app underneath.
fn back_row(cx: &App) -> Div {
    let t = cx.theme().clone();
    div()
        .px(u(sp_5))
        .pt(u(sp_4))
        .pb(u(sp_4))
        .child(
            div().debug_selector(|| "settings-back".into()).child(
                ListRow::new(ElementId::Name("settings-back".into()), "Back to app")
                    .leading(icon("chevron-left", NAV_ICON, t.text2))
                    .leading_x(NAV_ICON_X)
                    .label_x(nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON))
                    .height(NAV_ROW)
                    .on_click(|_, w, cx| overlays::close(w, cx)),
            ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;
    use nova_kit::motion::{ease, present, set_virtual_now, Ease};
    use std::time::{Duration, Instant};

    fn window(cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::Home, nova_shell::Chrome::Mac))).unwrap());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    fn draw(vcx: &mut gpui::VisualTestContext, at: Instant) {
        set_virtual_now(Some(at));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }

    fn early(e: Ease) -> Duration {
        e.dur / 4
    }

    /// Walk r6 (owner, Nov 29: "when I click from the model picker to click settings it's just snap frame... no
    /// motion"). Rewritten from the Nov 27 veil test, whose pane only faded in place: a move between pages inside the open
    /// sheet pushes the new page in from the side it is reached from (down the rail from the right, up it from the left)
    /// on `ease::PUSH`, while the rail is drawn still in every frame; under reduced motion it is in place at once.
    #[gpui::test]
    fn a_page_switch_in_the_sheet_pushes_the_pane_and_holds_the_rail(cx: &mut gpui::TestAppContext) {
        let vcx = &mut window(cx);
        let t0 = Instant::now();
        set_virtual_now(Some(t0));
        vcx.update(|w, cx| open("general", w, cx));
        draw(vcx, t0 + Duration::from_millis(1000));
        let rail = vcx.debug_bounds("settings-sheet-rail").expect("the sheet's rail");
        let rest = vcx.debug_bounds("settings-sheet-pane").expect("the sheet's pane");
        let go = |vcx: &mut gpui::VisualTestContext, slug: &str, at: Instant| {
            set_virtual_now(Some(at));
            let route = Route::SettingsPage(slug.to_string().into());
            vcx.update(|w, cx| assert!(open_for(&route, &Route::Home, w, cx), "the open sheet takes the move"));
            draw(vcx, at + early(ease::PUSH));
            let mid = vcx.debug_bounds("settings-sheet-pane").expect("the pane mid push");
            assert_eq!(vcx.debug_bounds("settings-sheet-rail"), Some(rail), "{slug}: the rail drawn where it rests");
            draw(vcx, at + Duration::from_millis(1000));
            assert_eq!(vcx.debug_bounds("settings-sheet-pane"), Some(rest), "{slug}: then the pane rests in place");
            f32::from(mid.left() - rest.left())
        };
        let down = go(vcx, "appearance", t0 + Duration::from_millis(2000));
        assert!(down > 1.0 && down < present::PUSH_DIST, "down the rail the page comes from the right: {down}");
        let up = go(vcx, "general", t0 + Duration::from_millis(4000));
        assert!(up < -1.0 && up > -present::PUSH_DIST, "up the rail it comes from the left: {up}");
        vcx.update(|_, cx| cx.set_reduce_motion(true));
        let still = go(vcx, "appearance", t0 + Duration::from_millis(6000));
        assert_eq!(still, 0.0, "reduced motion: in place at once");
        set_virtual_now(None);
    }

    /// Walk r6 (owner, Nov 29: "it's just snap frame... no motion... it's very important how screens should open up"):
    /// Settings opens as a sheet that rises into place as it fades in (`ease::SHEET_IN`, 240 ms on the iOS sheet curve;
    /// it was a 120 ms fade in place) and closes by dropping away as it fades (`ease::SHEET_OUT`). Reduced motion: it
    /// is in place on its first frame.
    #[gpui::test]
    fn settings_rises_in_as_a_sheet_and_drops_away(cx: &mut gpui::TestAppContext) {
        let vcx = &mut window(cx);
        let t0 = Instant::now();
        draw(vcx, t0);
        let open_at = |vcx: &mut gpui::VisualTestContext, at: Instant| {
            set_virtual_now(Some(at));
            vcx.update(|w, cx| assert!(open_for(&Route::Settings, &Route::Home, w, cx), "Settings opens as the sheet"));
        };
        let top = |vcx: &mut gpui::VisualTestContext| vcx.debug_bounds("settings-sheet").map(|b| f32::from(b.top()));
        let start = t0 + Duration::from_millis(1000);
        open_at(vcx, start);
        draw(vcx, start + early(ease::SHEET_IN));
        let mid = top(vcx).expect("the sheet mid entrance");
        draw(vcx, start + Duration::from_millis(1000));
        let rest = top(vcx).expect("the sheet at rest");
        assert!(mid - rest > 1.0 && mid - rest < present::SHEET_RISE, "it rises into place: {mid} vs {rest}");
        let shut = start + Duration::from_millis(2000);
        set_virtual_now(Some(shut));
        vcx.update(|w, cx| overlays::close(w, cx));
        draw(vcx, shut + ease::SHEET_OUT.dur / 2);
        let leaving = top(vcx).expect("the sheet fading away");
        assert!(leaving - rest > 0.5 && leaving - rest < present::SHEET_DROP, "it drops as it goes: {leaving} vs {rest}");
        draw(vcx, shut + Duration::from_millis(1000));
        assert!(top(vcx).is_none(), "then it is gone");
        vcx.update(|_, cx| cx.set_reduce_motion(true));
        let again = shut + Duration::from_millis(2000);
        open_at(vcx, again);
        draw(vcx, again);
        assert_eq!(top(vcx), Some(rest), "reduced motion: in place on its first frame");
        set_virtual_now(None);
    }
}

