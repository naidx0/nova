//! Settings' Overview (walk-r2 lane L, Reason 06): where Settings opens. The person's own row over the
//! look of the app, both drawn by the pages that own them (Profile's row, Appearance's theme tiles); nothing here is a
//! setting of its own, so every setting still lives on its page.

use gpui::{App, Div, ParentElement, Window};

use super::ui::{column, gap, lead, open_section, CARD_GAP};

/// Overview: the person's row over the theme tiles.
pub fn page(window: &mut Window, cx: &mut App) -> Div {
    let profile = open_section("Profile", None, cx).child(super::account::me_row("overview-me", window, cx));
    let look = open_section("Appearance", None, cx).child(super::general::theme_tiles(window, cx));
    // A page wears its nav row's name (nav_titles); Reason's "Welcome, Kite." would be a second name for it.
    column("Overview", None, cx).child(lead(profile)).child(gap(CARD_GAP, look))
}
