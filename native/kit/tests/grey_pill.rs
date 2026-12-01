//! Audit r3 #9 / BRAND 16: the kit's quiet action is the grey pill (grey fill, no border, the selected fill on hover),
//! and the outline, where it is still used, draws a 1 px line, never the 0.5 hairline.

use nova_kit::controls::{Button, ButtonKind, OUTLINE_W};
use nova_kit::theme::Theme;

#[test]
fn a_quiet_action_is_the_grey_pill_and_the_outline_is_one_pixel() {
    for t in [Theme::light(), Theme::dark()] {
        let q = Button::new("q", ButtonKind::Quiet).label("Always allow");
        // Contract change (Max, Dec 1 night: "The pop-ups are consistent"): the grey is the raised hover, so a quiet
        // action still reads on a dark pop-up's raised surface; in light it is the same grey as the page hover.
        assert_eq!(q.chrome(&t, 0.), (t.hover_raised, None), "at rest: the grey fill, no border");
        assert_eq!(q.chrome(&t, 1.), (t.selected, None), "on hover: the selected fill");
        let quiet = Button::decision("d", "Decline", false);
        assert_eq!(quiet.chrome(&t, 0.), (t.hover_raised, None), "a card's quiet decision is grey too");
        let outline = Button::new("o", ButtonKind::Secondary).label("Sign in");
        assert_eq!(outline.chrome(&t, 0.).1, Some(t.border_card), "control: the outline keeps its line");
        assert_ne!(outline.chrome(&t, 0.).0, t.hover, "control: the outline has no grey fill at rest");
    }
    assert_eq!(OUTLINE_W, 1.0, "the outline is 1 px");
}
