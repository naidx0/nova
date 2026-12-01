//! BRAND 16 "Card" (and 20, "Ours, not a copy"): a grey card (fill, no line) rounds one radius and a group of rows (one
//! hairline, no fill) another. The kit's hairline `card()` and the wash a row paints inside it are groups of rows, so
//! they take the group's corners; the question card in `controls::card` is a card and keeps 20. Both numbers are read
//! from BRAND.md, not copied here.

use std::path::{Path, PathBuf};

use gpui::{point, px, size, AbsoluteLength, Bounds, Styled, TestAppContext};
use nova_kit::controls::{card, fill_corners};
use nova_kit::units::{radius, u};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn corners_after(text: &str, from: &str) -> f32 {
    let at = text.find(from).unwrap_or_else(|| panic!("BRAND 16's Card row says {from:?}"));
    let rest = &text[at..];
    let n = &rest[rest.find("corners ").expect("then its corners") + 8..];
    n.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().expect("a number")
}

/// (a grey card's corners, a group of rows' corners) from BRAND 16's Card row.
fn book() -> (f32, f32) {
    let book = std::fs::read_to_string(root().join("docs/brand/concepts/good-company/BRAND.md")).expect("BRAND.md");
    let row = book.lines().find(|l| l.starts_with("| Card |")).expect("BRAND 16 has a Card row");
    (corners_after(row, "Fill grey"), corners_after(row, "A group of rows"))
}

#[test]
fn the_book_names_two_corners() {
    let (grey, group) = book();
    // Contract change (walk-r2 lane R): the book now rounds both at Reason's 12 (was 20 and 16).
    assert_eq!((grey, group), (12., 12.), "BRAND 16 today; this guard reads whatever it says");
    assert_eq!(radius::CARD, grey, "a grey card rounds as the book says");
    assert_eq!(radius::SETTINGS_CARD, group, "a settings section is a group of rows (BRAND 18)");
}

#[gpui::test]
fn the_kit_card_and_its_row_washes_round_as_a_group_of_rows(cx: &mut TestAppContext) {
    let (_, group) = book();
    cx.update(nova_kit::theme::init);
    cx.update(|cx| {
        let r = card(cx).style().corner_radii.top_left.clone();
        assert_eq!(r, Some(AbsoluteLength::Pixels(u(group))), "card() rounds as a group of rows");
    });
    let host = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(200.)));
    let first = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(48.)));
    assert_eq!(fill_corners(first, host).top_left, u(group), "a first row's wash rounds with its group");
}
