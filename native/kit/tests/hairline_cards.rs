//! UI pass batch 2 (UI-RULES 10, rows 1-2): the new corner radii, and cards drawn as a hairline with no fill.

use gpui::{Styled, TestAppContext};
use nova_kit::controls::{card, card::frame};
use nova_kit::units::radius;

/// Good Company BRAND 6 (contract change from batch 2): rows 10, menus, inputs and tickets 16, cards and bubbles 20,
/// and a full pill for anything you press.
#[test]
fn the_batch_2_radii_hold() {
    assert_eq!(radius::BUTTON, radius::PILL);
    assert_eq!(radius::CARD, 12.0, "contract change (walk-r2 lane R, owner Nov 27): Reason's card corner, was 20");
    // Contract change (BRAND 16, audit r2 (b)): a settings section is a group of rows, one hairline and corners 16;
    // 20 is a grey card's.
    assert_eq!(radius::SETTINGS_CARD, radius::GROUP);
    assert_eq!(radius::GROUP, 12.0, "contract change (walk-r2 lane R): Reason's settings group corner, was 16");
    assert_eq!(radius::ROW, 10.0);
    assert_eq!(radius::BUBBLE, 18.0, "contract change (walk-r2 lane R): Reason's bubble corner, was 20");
    assert_eq!(radius::POPOVER, 12.0, "contract change (walk-r2 lane R): Reason's menu corner, was 16");
    assert_eq!(radius::INPUT, 16.0);
    assert_eq!(radius::TICKET, 16.0, "a ticket rounds 16");
}

/// A card (the surface card and the popped-up card frame) has no fill and keeps its `border_card` hairline, in both
/// themes, so it sits on the page's own ground.
#[gpui::test]
fn a_card_has_no_fill_and_keeps_its_hairline(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    cx.update(|cx| {
        let border = nova_kit::theme::ActiveTheme::theme(cx).border_card;
        for (name, mut d) in [("card", card(cx)), ("frame", frame(cx))] {
            let s = d.style();
            assert!(s.background.is_none(), "{name}: a card has no fill");
            assert!(
                s.border_widths.top.is_some(),
                "{name}: a card keeps its hairline"
            );
            assert_eq!(
                s.border_color,
                Some(border),
                "{name}: the hairline is border_card"
            );
        }
    });
}

/// A fill that makes a hand-built container a card: the card token, plain or mixed with hover.
const CARD_FILLS: [&str; 2] = ["bg(t.card", "bg(mix(t.card"];
/// What marks the filled container as card-shaped: the card hairline or a corner radius.
const CARD_SHAPE: [&str; 2] = ["border_card", "rounded("];
/// How far up and down a builder chain the scan looks for the card shape.
const CHAIN_REACH: usize = 4;

/// Filled containers that are allowed to keep the card fill, by file and a needle within the chain. Floating layers
/// (popovers, menus, tooltips, toasts), inputs and the person's bubble keep their fill (UI-RULES 1 and 5).
const FILL_ALLOWED: &[(&str, &str, &str)] = &[];

/// Every `path:line` in `src` (a file's text) where a card fill sits on a card-shaped container. A one-line chain
/// (the fill and `div()` on one line) is judged on its own line; a multi-line chain within `CHAIN_REACH` lines.
fn card_fills(src: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let mut hits = vec![];
    for (i, line) in lines.iter().enumerate() {
        if !CARD_FILLS.iter().any(|f| line.contains(f)) {
            continue;
        }
        let window = if line.contains("div()") {
            line.to_string()
        } else {
            lines[i.saturating_sub(CHAIN_REACH)..(i + CHAIN_REACH + 1).min(lines.len())].join("\n")
        };
        if CARD_SHAPE.iter().any(|s| window.contains(s)) {
            hits.push((i + 1, window));
        }
    }
    hits
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read the scenes source") {
        let p = e.expect("a directory entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The detector finds a planted card fill (multi-line and one-line) and passes a fill that is not a card.
#[test]
fn the_card_fill_scan_finds_a_planted_card() {
    let multi = "div()\n    .rounded(u(8.))\n    .bg(t.card)\n    .border_color(t.border_card)\n";
    assert_eq!(card_fills(multi).len(), 1, "a multi-line filled card is found");
    let one = "div().w(u(4.)).rounded(u(8.)).bg(t.card).border_color(t.border_card)";
    assert_eq!(card_fills(one).len(), 1, "a one-line filled card is found");
    let dot = "    .rounded(u(8.))\n    .border_color(t.border_card)\n\n\n div().size(u(11.)).rounded_full().bg(t.card)";
    assert!(card_fills(dot).is_empty(), "a one-line dot is judged on its own line");
    let plain = "div()\n    .bg(t.card)\n    .p(u(4.))\n";
    assert!(card_fills(plain).is_empty(), "a fill with no card shape is not a card");
}

/// UI-RULES 1 and 10: no hand-built scene card keeps the card fill; a card is the kit hairline card with no fill.
/// Walks every file under `native/scenes/src`, so a new scene cannot slip a filled card past a hand list.
#[test]
fn no_scene_card_keeps_a_fill() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scenes/src");
    let mut files = vec![];
    rust_files(&root, &mut files);
    assert!(files.len() > 50, "the scan reads the scenes source ({} files)", files.len());
    let mut bad = vec![];
    for f in files {
        let rel = f.strip_prefix(&root).expect("under the root").to_string_lossy().replace('\\', "/");
        let src = std::fs::read_to_string(&f).expect("read a scene file");
        for (line, window) in card_fills(&src) {
            let allowed = FILL_ALLOWED.iter().any(|(path, needle, _)| rel == *path && window.contains(needle));
            if !allowed {
                bad.push(format!("{rel}:{line}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} filled scene cards (use the kit hairline card, no fill, radius::CARD): {bad:?}", bad.len());
}

fn luminance(c: gpui::Hsla) -> f32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
}

/// With no fill a card is only its hairline, so `border_card` must read on the ground in both themes: at least
/// 1.35:1 (UI-RULES names no hairline number; the 2a review set this floor after 605-dark showed no card edge).
#[test]
fn the_card_hairline_reads_on_the_ground_in_light_and_dark() {
    use nova_kit::theme::Theme;
    for t in [Theme::light(), Theme::dark()] {
        let (a, b) = (luminance(t.border_card), luminance(t.bg));
        let r = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(r >= 1.35, "{:?}: the card hairline is {r:.2}:1 on the ground, under 1.35:1", t.mode);
    }
}
