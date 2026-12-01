//! Settings' Overview (walk-r2 lane L, Reason 06): where Settings opens. The person's own row over the
//! look of the app, both drawn by the pages that own them (Profile's row, Appearance's theme tiles); nothing here is a
//! setting of its own, so every setting still lives on its page.

use gpui::{App, Div, ParentElement, Styled, Window};

use super::ui::{column, gap, lead, open_section, CARD_GAP};

/// Overview: the person's row over the theme tiles.
pub fn page(window: &mut Window, cx: &mut App) -> Div {
    let profile = open_section("Profile", None, cx).child(super::account::me_row("overview-me", window, cx));
    // The tiles keep a row's inset inside the card, outside their 2 px picked and key rings: flush, its border drew over
    // their edges and rings (Max, Dec 1).
    let tiles = gpui::div().p(nova_kit::u(super::ui::ROW_PAD + super::general::THEME_RING_OUT)).child(super::general::theme_tiles(window, cx));
    let look = open_section("Appearance", None, cx).child(tiles);
    // A page wears its nav row's name (nav_titles); Reason's "Welcome, Kite." would be a second name for it.
    column("Overview", None, cx).child(lead(profile)).child(gap(CARD_GAP, look))
}

#[cfg(test)]
mod tests {
    /// Max (Dec 1, Nova 0.2.1): "in overview for appearance where you choose the appearance and color its hidden in the
    /// borders somewhat". The theme tiles sat flush on the Appearance card's border, which drew over their edges and
    /// their picked ring. Every tile, ring and all, lies inside the card with a row's own inset round it, and its word
    /// under it inside too.
    #[gpui::test]
    fn the_theme_tiles_sit_inside_their_card_with_room(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("overview".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let card = vcx.debug_bounds("table-Appearance-top").expect("the Appearance card");
        let room = gpui::px(super::super::ui::ROW_PAD - 0.5);
        for i in 0..3 {
            let tile = vcx.debug_bounds(Box::leak(format!("theme-card-{i}").into_boxed_str())).unwrap_or_else(|| panic!("tile {i}"));
            let word = vcx.debug_bounds(Box::leak(format!("theme-word-{i}").into_boxed_str())).unwrap_or_else(|| panic!("word {i}"));
            // The key ring and the picked ring draw 2 px outside the tile.
            let ring = gpui::px(2.);
            assert!(tile.left() - ring >= card.left() + room && tile.right() + ring <= card.right() - room, "tile {i} clear of the card's sides: {tile:?} in {card:?}");
            assert!(tile.top() - ring >= card.top() + room, "tile {i} clear of the card's top: {tile:?} in {card:?}");
            assert!(word.bottom() <= card.bottom() - room, "its word clear of the card's foot: {word:?} in {card:?}");
        }
    }
}
