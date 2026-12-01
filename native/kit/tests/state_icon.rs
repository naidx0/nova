//! BRAND 4 ("the eyes are also the typing and loading indicator"): a state that says something is working draws the
//! working eyes, never a still ring; every other state draws its glyph.

use gpui::{div, Context, InteractiveElement, IntoElement, ParentElement, Render, TestAppContext, Window};
use nova_kit::controls::{state_icon, WORKING};
use nova_kit::ActiveTheme;

struct Host(&'static str);

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = cx.theme().text3;
        div().child(div().debug_selector(|| "glyph".into()).child(state_icon(self.0, 14., ink, window, cx)))
    }
}

#[gpui::test]
fn working_is_the_eyes_and_any_other_state_its_glyph(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    for (name, eyes) in [(WORKING, true), ("check", false), (nova_kit::icons::NEEDS_YOU, false), ("pause", false)] {
        let (_view, vcx) = cx.add_window_view(move |_, _| Host(name));
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("glyph").is_some(), "control: {name} is drawn");
        assert_eq!(vcx.debug_bounds("working-eyes").is_some(), eyes, "{name}: the eyes only for working");
    }
}
