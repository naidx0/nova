//! The kit's primary and secondary buttons (controls::Button, same geometry and hover) with a
//! leading glyph from `glyphs`, for the icons the kit does not embed yet ("refresh" Retry in 004,
//! "arrow-right" Start in 010, "qr" Show QR in 012). TODO(icon lane): once those icons are in the
//! kit, use `Button::icon` and drop this.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, hsla, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::controls::focus::KeyRing;
use crate::controls::{fade_listener, hover_mix, hover_state, mix, on_press, press_state, pressed, OnClick};
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::u;

use super::glyphs::glyph;

#[derive(IntoElement)]
pub struct GlyphButton {
    id: ElementId,
    primary: bool,
    text: SharedString,
    glyph: Option<&'static str>,
    pill: bool,
    on_click: Option<OnClick>,
}

impl GlyphButton {
    pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), primary: true, text: text.into(), glyph: None, pill: false, on_click: None }
    }
    pub fn secondary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), primary: false, text: text.into(), glyph: None, pill: false, on_click: None }
    }
    pub fn glyph(mut self, name: &'static str) -> Self {
        self.glyph = Some(name);
        self
    }
    /// Round ends (14 at 28 tall); without it the corner is the 7 px square (`radius::BUTTON`). Onboarding's Start and
    /// Show QR and the toast action ask for it (#345).
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for GlyphButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let live = self.on_click.is_some();
        let hs = hover_state(self.id.clone(), window, cx);
        let h = if live { hover_mix(&hs, window, cx) } else { 0.0 };
        let ps = press_state(self.id.clone(), window, cx);
        let p = if live { hover_mix(&ps, window, cx) } else { 0.0 };
        let press_sel = format!("{}-pressed", self.id);
        let (bg, fg) = if self.primary {
            (mix(t.primary, hsla(0., 0., 0., 1.), 0.08 * h + crate::motion::ButtonMotion::PRESS_DARKEN * p), t.on_primary)
        } else {
            (pressed(mix(t.secondary_bg, t.hover, h), t.hover, p), t.text1)
        };
        let corner = if self.pill { 14. } else { crate::units::radius::BUTTON };
        let ring = live.then(|| KeyRing::new(&self.id, None, window, cx));
        let border = if self.primary { gpui::px(0.) } else { crate::units::hair(0.5) };
        div()
            .id(self.id)
            .flex_none()
            .h(u(28.))
            .px(u(14.))
            .gap(u(6.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(corner))
            .bg(bg)
            .when(live, |d| on_press(d.cursor_pointer().on_hover(fade_listener(hs)), &ps))
            .when(p > 0.0, move |d| d.debug_selector(move || press_sel))
            .when_some(ring, |d, r| r.on(d, corner, border, &t))
            .when(!self.primary, |d| d.border(crate::units::hair(0.5)).border_color(t.border_secondary))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.glyph.map(|n| crate::center::centered(12., 12.).child(glyph(n, 12., fg))))
            .child(label(self.text, Role::CONTROL, fg))
    }
}
