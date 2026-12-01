//! Max's walk (Nov 22 2026, 01.png): the Providers list's selected first row filled a square corner inside the
//! rounded card. GPUI clips to rectangles, so every row's hover or selection fill carries the card's radius at the
//! corners it shares with the card (`nova_kit::controls::edge_wash`), and only there.

use std::time::{Duration, Instant};

use gpui::{px, TestAppContext, VisualTestContext};
use nova_kit::controls::washed;
use nova_kit::motion;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open<'a>(cx: &'a mut TestAppContext, route: Route) -> &'a mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    motion::set_virtual_now(Some(Instant::now() - Duration::from_secs(60)));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    }
    vcx
}

#[gpui::test]
fn the_selected_first_provider_rounds_with_the_card_and_the_rest_stay_square(cx: &mut TestAppContext) {
    let vcx = open(cx, Route::SettingsPage("providers/claude".into()));
    // Contract change (BRAND 16, audit r2 (b)): the hairline card is a group of rows, so its wash rounds 16.
    let r = px(nova_kit::units::radius::GROUP);
    assert!(vcx.debug_bounds("provider-claude:selected").is_some(), "Anthropic is selected");
    let (list, first) = (vcx.debug_bounds("providers-card").expect("the card"), vcx.debug_bounds("provider-claude").expect("its row"));
    assert!((first.top() - list.top()).abs() < px(2.) && (first.left() - list.left()).abs() < px(2.), "the selected row is the card's first, at its top-left: {first:?} in {list:?}");
    let c = washed("provider-claude-wash").expect("the selected row's fill is painted by the card wash");
    assert_eq!(c.top_left, r, "the fill rounds at the card's top-left corner: {c:?}");
    assert_eq!((c.top_right, c.bottom_right, c.bottom_left), (px(0.), px(0.), px(0.)), "and nowhere else (the list's right edge is a hairline, not the card's): {c:?}");
    let mid = washed("provider-codex-wash").expect("a row between paints the wash too");
    assert_eq!(mid, gpui::Corners::default(), "a row between the first and the last stays square");
}

/// The hairline boxes a builder draws on CARD (a grey card's 20) in `src`: each `radius::CARD` with a `.border(` within
/// the same few lines of its builder chain. Returns their line numbers.
fn hairlines_on_card(src: &str) -> Vec<usize> {
    let lines: Vec<&str> = src.lines().collect();
    (0..lines.len())
        .filter(|&i| lines[i].contains("radius::CARD"))
        .filter(|&i| lines[i.saturating_sub(3)..(i + 4).min(lines.len())].iter().any(|l| l.contains(".border(")))
        .map(|i| i + 1)
        .collect()
}

/// BRAND 16 (#2195): a hairline group of rows rounds at GROUP 16 and a grey card at CARD 20. The Settings lane's own
/// hand-drawn hairline boxes (the status card, the tokens sheet's frames) round at GROUP; a planted one is found.
#[test]
fn hairline_boxes_round_at_group_not_card() {
    let planted = ".rounded(u(radius::CARD))\n    .border(hair(0.5))";
    assert_eq!(hairlines_on_card(planted), vec![1], "control: a planted hairline box on CARD is found");
    assert!(hairlines_on_card(".rounded(u(radius::CARD))\n    .bg(t.card)").is_empty(), "control: a grey card with no hairline is fine");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kit/src/controls/status.rs", "scenes/src/pages/tokens.rs"] {
        let src = std::fs::read_to_string(root.join(f)).unwrap();
        assert!(hairlines_on_card(&src).is_empty(), "{f}: hairline boxes on CARD at lines {:?}", hairlines_on_card(&src));
    }
}
