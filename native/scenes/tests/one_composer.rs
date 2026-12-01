//! Max, Nov 22 (after chat box round 2): "make sure it's truly global". Every chat surface (a coding thread, a channel,
//! a person's DM, a Pilot's DM, a group DM, Home and the new-chat page) builds the same composer: one slim box with
//! its + and send, the same sizes everywhere (Max, Nov 27 walk: no mic until dictation ships). Derived from one list of surfaces; a surface added to the app and not
//! here is caught by its composer's selector missing nowhere, so the list names each kind the sidebar can open.

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    vcx.run_until_parked();
    vcx
}

type Parts = [(f32, f32); 3];

/// The box, its + and its send: each part's size.
fn parts(cx: &mut VisualTestContext, id: &'static str, sels: [&'static str; 3]) -> Parts {
    let mut out = [(0.0, 0.0); 3];
    for (i, sel) in sels.iter().enumerate() {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{id}: no {sel}"));
        out[i] = (f32::from(b.size.width), f32::from(b.size.height));
    }
    out
}

/// The box's height at rest: a direct chat (a Pilot's DM, a person's, a group chat) keeps the one row, a channel and a
/// coding thread stand as the two layers ("I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs").
fn rest_h(direct: bool) -> f32 {
    if direct { nova_kit::controls::composer::PILL_H } else { nova_kit::controls::composer::ONE_LINE_H }
}

macro_rules! surface {
    ($name:ident, $route:expr, $id:literal, $direct:expr) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            let reference = {
                let cx = open(cx, Route::Channel("site-launch".into()));
                parts(cx, "channel", ["composer-site-launch-box", "composer-site-launch-add", "composer-site-launch-send-slot"])
            };
            let cx = open(cx, $route);
            let got = parts(cx, $id, [concat!($id, "-box"), concat!($id, "-add"), concat!($id, "-send-slot")]);
            // The box's width follows its column; every control's size is the one composer's. Contract change ("I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs";
            // every conversation's box had rested as the one row): a direct chat rests as the one row,
            // a coding thread as the two layers, the channel's.
            assert!((got[0].1 - rest_h($direct)).abs() < 0.5, "{}: box height {} at rest, want {}", $id, got[0].1, rest_h($direct));
            assert!($direct || (got[0].1 - reference[0].1).abs() < 0.5, "{}: box height {} against the channel's {}", $id, got[0].1, reference[0].1);
            for (i, part) in ["+", "send"].iter().enumerate() {
                assert_eq!(got[i + 1], reference[i + 1], "{}: its {part} is the channel's", $id);
            }
        }
    };
}

macro_rules! tall_surface {
    ($name:ident, $route:expr, $id:literal) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            let reference = {
                let cx = open(cx, Route::Channel("site-launch".into()));
                parts(cx, "channel", ["composer-site-launch-box", "composer-site-launch-add", "composer-site-launch-send-slot"])
            };
            let cx = open(cx, $route);
            let got = parts(cx, $id, [concat!($id, "-box"), concat!($id, "-add"), concat!($id, "-send-slot")]);
            let pill = nova_kit::controls::composer::PILL_H;
            assert!(got[0].1 > pill + 30.0 && got[0].1 < pill + nova_kit::controls::composer::GROWN_BAR_H, "{}: one line over the controls' row: {}", $id, got[0].1);
            for (i, part) in ["+", "send"].iter().enumerate() {
                assert_eq!(got[i + 1], reference[i + 1], "{}: its {part} is the channel's", $id);
            }
        }
    };
}

surface!(a_coding_thread_has_the_one_composer, nova_scenes::pages::surfaces::scene_route("changes"), "composer-signup-form", false);
// Contract change (walk-r2 lane L, Reason 01): Home and New draw the one composer as its grown box at rest, the words
// over the row of + and send (Reason's start box); the + and send are the channel's.
tall_surface!(home_has_the_one_composer, Route::Home, "composer-new");
tall_surface!(the_new_chat_page_has_the_one_composer, Route::NewThread, "composer-new");
surface!(a_pilot_dm_has_the_one_composer, Route::Dm("Lead".into()), "composer-dm:Lead", true);
surface!(a_person_dm_has_the_one_composer, Route::Dm("Priya Shah".into()), "composer-dm:Priya Shah", true);
surface!(a_group_dm_has_the_one_composer, nova_scenes::registry::SCENES.iter().find(|s| s.name == "group-team").map(|s| (s.route)()).unwrap(), "composer-dm:group-team", true);

/// What one surface's chat box measures: its height, its corner, its two buttons, how far it stands over the floor,
/// its width against its column, and the air between the thread's last row and the box.
const LOW_WINDOW_H: f32 = 260.0;

#[derive(Clone, Debug, PartialEq)]
struct Measure {
    height: f32,
    corner: f32,
    buttons: [(f32, f32); 2],
    foot: f32,
    /// The box's width over its column's (1.0: the box is its column).
    fills: f32,
    /// The column's width, and the most its surface allows.
    column: (f32, f32),
    tail: Option<f32>,
}

/// Every route the sample sidebar can open, with the key its chat box is drawn under: derived from the sidebar's own
/// model, so a surface added there is measured here.
fn surfaces() -> Vec<(String, Route, String, bool)> {
    let m = nova_scenes::fixtures::sample_sidebar();
    let mut out = Vec::new();
    for s in &m.sections {
        for c in &s.channels {
            out.push((format!("{} / {}", s.title, c.name), c.route(), c.key.to_string(), false));
        }
    }
    for d in &m.direct {
        out.push((format!("direct / {}", d.name), Route::Dm(d.key.clone()), format!("dm:{}", d.key), true));
    }
    out
}

fn measure(cx: &mut VisualTestContext, key: &str) -> Measure {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    let at = |cx: &mut VisualTestContext, part: &str| {
        let sel: &'static str = Box::leak(format!("composer-{key}-{part}").into_boxed_str());
        cx.debug_bounds(sel).unwrap_or_else(|| panic!("{key}: no {sel}"))
    };
    let boxed = at(cx, "box");
    let column = cx.debug_bounds("composer-column").unwrap_or_else(|| panic!("{key}: no composer column"));
    let (window, scale) = cx.update(|w, _| (w.viewport_size(), w.scale_factor()));
    let quads = cx.update(|w, _| w.painted_quads());
    let corner = quads
        .iter()
        .find(|q| (q.bounds.origin.x.0 - f32::from(boxed.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(boxed.origin.y) * scale).abs() < 0.6 && (q.bounds.size.width.0 - f32::from(boxed.size.width) * scale).abs() < 0.6)
        .map_or(-1.0, |q| q.corner_radii.top_left.0 / scale);
    let dims = |b: gpui::Bounds<gpui::Pixels>| (f32::from(b.size.width), f32::from(b.size.height));
    // Contract change (Max on r6, Nov 29 22:03: the </> header button is dropped, Code is in the + menu): a coding page shows the + or its pane's close.
    let coding = cx.debug_bounds("hdr-panels").is_some() || cx.debug_bounds("pane-close").is_some();
    // A short thread reads from the top (its last row is nowhere near the box), so the tail is read on a window too
    // low for the thread: only a thread whose first row has left the page says where its last row rests.
    cx.simulate_resize(size(px(WINDOW_W), px(LOW_WINDOW_H)));
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    let row = |cx: &mut VisualTestContext, i: usize| cx.debug_bounds(Box::leak(format!("msg-row-{i}").into_boxed_str()));
    let overflows = row(cx, 0).is_none_or(|r| r.top() < px(0.));
    let last = (0..400).rev().find_map(|i| row(cx, i)).filter(|_| overflows);
    // Contract change (BRAND.md 20; the owner, Nov 20 review 7: a notice "should look the same way the goal or the
    // queued prompts look, coming out of the page"): a rate limit is the shelf the box covers, the two one piece, so
    // the shelf's top is the box's.
    let low_box = at(cx, "box");
    let low_top = cx.debug_bounds("rate-limit").map_or(low_box.top(), |n| n.top().min(low_box.top()));
    Measure {
        height: f32::from(boxed.size.height),
        corner,
        buttons: [dims(at(cx, "add")), dims(at(cx, "send-slot"))],
        foot: f32::from(window.height) - f32::from(column.bottom()),
        fills: f32::from(boxed.size.width) / f32::from(column.size.width),
        column: (f32::from(column.size.width), nova_kit::units::chat_column(coding)),
        tail: last.map(|row| f32::from(low_top - row.bottom())),
    }
}

/// What is off in `got` against the one composer: each line names a part.
fn odd(got: &Measure, reference: &Measure, rest: f32) -> Vec<String> {
    let mut out = Vec::new();
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    // Contract change ("I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs"; every box had rested as
    // Reason's one row): the surface's own rest height, the one row for a direct chat and the two layers for the rest.
    if !near(got.height, rest) {
        out.push(format!("height {}", got.height));
    }
    if !near(got.corner, reference.corner) {
        out.push(format!("corner {} against {}", got.corner, reference.corner));
    }
    if got.buttons != reference.buttons {
        out.push(format!("buttons {:?} against {:?}", got.buttons, reference.buttons));
    }
    if !near(got.foot, nova_scenes::chat::view::COMPOSER_FOOT) {
        out.push(format!("foot {}", got.foot));
    }
    if (got.fills - 1.0).abs() > 0.005 || got.column.0 > got.column.1 + 0.5 {
        out.push(format!("column {:?}, the box {} of it", got.column, got.fills));
    }
    // What is stacked on the box (an ask's tray, a reply's quote) lifts the tail by its own height; nothing brings
    // the last row closer to the box than the one gap.
    if let (Some(a), Some(b)) = (got.tail, reference.tail) {
        if a < b - 0.5 {
            out.push(format!("the last row ends {a} over the box, closer than {b}"));
        }
    }
    out
}

/// Max, Nov 26 ("make something consistent throughout the whole thing"): every surface the sidebar opens (channels,
/// coding threads, chats, Pilot chats, people DMs) draws one chat box: one height and corner, the same two buttons,
/// one foot over the floor, the width of its column, and the thread's last row the same distance above it.
#[gpui::test]
fn every_sidebar_surface_stands_the_one_composer_on_one_foot(cx: &mut TestAppContext) {
    let all = surfaces();
    let kinds: std::collections::BTreeSet<&str> = all.iter().map(|(name, ..)| name.split(" / ").next().unwrap()).collect();
    assert!(all.len() >= 6 && kinds.len() >= 3, "control: the sidebar lists channels, threads and direct chats: {kinds:?}");
    let reference = {
        let cx = open(cx, Route::Channel("site-launch".into()));
        measure(cx, "site-launch")
    };
    let rest = rest_h(false);
    assert!(odd(&reference, &reference, rest).is_empty(), "the channel is the one composer: {:?}", odd(&reference, &reference, rest));
    let mut off = Vec::new();
    let mut tails = 0;
    let mut resting = 0;
    for (name, route, key, direct) in all {
        let cx = open(cx, route);
        let got = measure(cx, &key);
        tails += got.tail.is_some() as usize;
        resting += (got.tail.is_some() && got.tail == reference.tail) as usize;
        for line in odd(&got, &reference, rest_h(direct)) {
            off.push(format!("{name}: {line}"));
        }
        cx.update(|w, _| w.remove_window());
    }
    assert!(tails >= 3, "control: the tail is measured on several surfaces ({tails})");
    assert!(resting >= 1 && resting < tails, "control: a bare box rests on the one gap and a stacked one is told apart: {resting} of {tails}");
    assert!(off.is_empty(), "surfaces off the one composer:\n{}", off.join("\n"));
}

/// Negative control: the checker refuses a box on the old strip's foot, a taller box, a smaller button, a box
/// narrower than its column and a floating tail.
#[gpui::test]
fn the_composer_check_catches_a_planted_odd_surface(cx: &mut TestAppContext) {
    let reference = {
        let cx = open(cx, Route::Channel("site-launch".into()));
        measure(cx, "site-launch")
    };
    let planted = [
        ("foot", Measure { foot: 36.0, ..reference.clone() }),
        ("height", Measure { height: reference.height + 20.0, ..reference.clone() }),
        ("corner", Measure { corner: 8.0, ..reference.clone() }),
        // The kit's buttons are 32, so the planted odd one is 24.
        ("buttons", Measure { buttons: [(24.0, 24.0), reference.buttons[1]], ..reference.clone() }),
        ("column", Measure { fills: 0.8, ..reference.clone() }),
        ("last row", Measure { tail: reference.tail.map(|t| t - 6.0), ..reference.clone() }),
    ];
    assert!(reference.tail.is_some(), "control: the channel has a last row to measure");
    for (part, m) in planted {
        let found = odd(&m, &reference, reference.height);
        assert!(found.len() == 1 && found[0].contains(part), "a planted {part} is caught alone: {found:?}");
    }
}
