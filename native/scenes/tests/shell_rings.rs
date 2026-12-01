//! #1029: the sidebar's own controls (workspace switcher, section headers, Direct rows, profile, settings) draw the
//! kit's band on keyboard focus, never the old shadow ring (GPUI paints a shadow as a filled block): a 2 px band with
//! no fill, shown on Tab and never after a click, and showing it moves no row.

use gpui::{px, size, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::controls::focus;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The Direct rows' ring selectors, keyed by each row's own key (never its place: a reordered list keeps each ring on
/// its row, 1275 review).
fn dm_rings() -> Vec<String> {
    nova_scenes::fixtures::sidebar().direct.iter().map(|d| format!("dm-{}-focus-ring", d.key)).collect()
}

/// The sidebar controls that must be reached by Tab, by their ring selectors (`{id}-focus-ring`).
fn must() -> Vec<String> {
    let first_dm = dm_rings().into_iter().next().expect("the sample has a Direct row");
    ["workspace-focus-ring", "section-0-focus-ring", first_dm.as_str(), "profile-focus-ring", "settings-focus-ring"].map(str::to_string).to_vec()
}

/// Every shell ring a Tab may land on here (the ones above plus the other sections and Direct rows).
fn candidates() -> Vec<String> {
    let mut v = must();
    v.extend((1..6).map(|i| format!("section-{i}-focus-ring")));
    v.extend(dm_rings().into_iter().skip(1));
    v.extend((0..6).map(|i| format!("sb-fold-{i}-focus-ring")));
    v
}

/// Rows whose drawn place must not move when a ring shows.
/// Top to bottom: the first Pilot (owner, Nov 15: the bots sit under the nav) above the first project.
const ROWS: [&str; 5] = ["sb-workspace", "dm-name-0", "section-title-0", "profile-mark", "sb-glyph-settings"];

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..2 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    vcx.run_until_parked();
}

fn key(vcx: &mut VisualTestContext, k: &'static str) {
    vcx.simulate_keystrokes(k);
    let ks = Keystroke::parse(k).unwrap();
    vcx.update(|window, cx| window.dispatch_event(gpui::PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx));
    frames(vcx);
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(1400.)));
    frames(vcx);
    vcx
}

fn shown(vcx: &mut VisualTestContext, all: &[String]) -> Vec<String> {
    all.iter().filter(|s| vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some()).cloned().collect()
}

fn rows(vcx: &mut VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
    ROWS.iter().map(|r| vcx.debug_bounds(r).unwrap_or_else(|| panic!("{r} drawn"))).collect()
}

#[gpui::test]
fn tab_draws_the_band_round_each_sidebar_control_and_a_click_draws_none(cx: &mut TestAppContext) {
    let vcx = open(cx);
    let all = candidates();
    assert!(shown(vcx, &all).is_empty(), "no ring before any key");
    let rest = rows(vcx);
    let tops: Vec<f32> = rest.iter().map(|b| f32::from(b.origin.y)).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "the rows keep their own places, top to bottom: {tops:?}");

    let mut seen: Vec<String> = Vec::new();
    for _ in 0..80 {
        key(vcx, "tab");
        let s = shown(vcx, &all);
        assert!(s.len() <= 1, "at most one ring per Tab: {s:?}");
        if let Some(sel) = s.first() {
            assert_eq!(rows(vcx), rest, "{sel} shown: no row moved");
            if !seen.contains(sel) {
                seen.push(sel.clone());
            }
        }
        if must().iter().all(|m| seen.iter().any(|s| s == m)) {
            break;
        }
    }
    for m in must() {
        assert!(seen.iter().any(|s| *s == m), "Tab reaches {m} and draws its band: seen {seen:?}");
    }
    for sel in &seen {
        let shape = focus::drawn_ring(sel).unwrap_or_else(|| panic!("{sel}: a drawn band"));
        assert!(shape.fill.is_none(), "{sel}: a band, never a fill");
        assert_eq!((shape.width, shape.offset), (focus::RING_WIDTH, focus::RING_OFFSET), "{sel}");
    }
    // The band sits 2 px outside the control's own edge: the workspace switcher's ring is its box, grown by 2.
    key(vcx, "shift-tab");
    let mut guard = 0;
    while shown(vcx, &all).first().map(String::as_str) != Some("workspace-focus-ring") && guard < 80 {
        key(vcx, "shift-tab");
        guard += 1;
    }
    let ring = vcx.debug_bounds("workspace-focus-ring").expect("workspace ring");
    let ws = vcx.debug_bounds("sb-workspace").unwrap();
    assert_eq!(ring.origin.x, ws.origin.x - px(2.));
    assert_eq!(ring.origin.y, ws.origin.y - px(2.));
    assert_eq!(ring.size.height, ws.size.height + px(4.));

    // A click on a Direct row focuses it but draws no ring.
    let dm = vcx.debug_bounds("dm-name-0").unwrap();
    vcx.simulate_click(dm.center(), Modifiers::none());
    frames(vcx);
    assert!(shown(vcx, &all).is_empty(), "a click draws no ring: {:?}", shown(vcx, &all));
}
