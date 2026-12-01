//! Popover menu pieces (COMPONENTS D "Popover menu"): section label, rows with an icon, a label
//! and a right hint, dividers. Rows are 32 tall with the hover fill inset 6.
//!
//! One menu style for the app (owner, Nov 6 02:03Z, the "Open beside / Open here / Open in ..." menu of his favourite
//! reference): a 16 px glyph, a 14 label, a quiet shortcut hint at the right, hairline dividers, the highlighted row at
//! 8 px corners. The constants below are shared with the overlay menus (`overlays::menu`).

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::hover::{fade_listener, hover_mix, hover_state, mix, on_press, press_state, pressed};
use super::OnClick;
use crate::theme::ActiveTheme;
use crate::typeface::{head_ink, label, Role};
use crate::units::{sp_5, u};

/// A menu row's height.
pub const ROW_H: f32 = 32.0;
/// The highlighted row's corners (the card language's row corners).
pub const ROW_RADIUS: f32 = 6.0;
/// The leading glyph's box and where it starts in the row.
pub const GLYPH: f32 = 16.0;
pub const GLYPH_X: f32 = 8.0;
/// A grown row's room over and under its lines.
pub const GROW_PAD: f32 = 6.0;
/// Where the label starts in the row.
pub const TEXT_X: f32 = 32.0;
/// The label: 14/400 text-1.
pub const TEXT: Role = Role::BODY;
/// The shortcut or value hint at the right: 12/400 text-3, 10 from the row's end.
pub const HINT: Role = Role::META;
pub const HINT_R: f32 = 10.0;

/// A section head: Reason's section name ([`Role::HEAD`] in [`head_ink`]) at inset 10 (16 from the panel edge), 28 tall.
pub fn menu_label(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    let text: SharedString = text.into();
    let sel = format!("menu-head:{text}");
    div().h(u(28.)).px(u(10.)).flex().items_center().child(label(text, Role::HEAD, head_ink(t)).debug_selector(move || sel))
}

/// The kit's fading rule with 8 above and below, inset 10 (walk 1739 K9).
pub fn menu_divider(cx: &App) -> Div {
    div().py(u(4.)).px(u(10.)).child(super::rule::rule_h(cx))
}

/// One menu row. `highlighted` draws the keyboard selection (same fill as hover).
#[derive(IntoElement)]
pub struct MenuRow {
    id: ElementId,
    leading: Option<AnyElement>,
    face: Option<f32>,
    text: AnyElement,
    hint: Option<AnyElement>,
    highlighted: bool,
    height: f32,
    grow: bool,
    on_click: Option<OnClick>,
    #[allow(clippy::type_complexity)] // one-off shared hover callback
    on_hover: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>,
}

pub fn menu_row(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> MenuRow {
    let t = cx.theme();
    MenuRow {
        id: id.into(),
        leading: None,
        face: None,
        text: label(text, TEXT, t.text1).into_any_element(),
        hint: None,
        highlighted: false,
        height: ROW_H,
        grow: false,
        on_click: None,
        on_hover: None,
    }
}

impl MenuRow {
    pub fn leading(mut self, e: impl IntoElement) -> Self {
        self.leading = Some(e.into_any_element());
        self
    }
    pub fn text(mut self, e: impl IntoElement) -> Self {
        self.text = e.into_any_element();
        self
    }
    pub fn hint(mut self, e: impl IntoElement) -> Self {
        self.hint = Some(e.into_any_element());
        self
    }
    /// The row's leading face `size` px wide (an avatar or mark tile): the label starts `sp_5`
    /// past it instead of at [`TEXT_X`].
    pub fn face(self, e: impl IntoElement, size: f32) -> Self {
        let mut s = self.leading(e);
        s.face = Some(size);
        s
    }
    /// The row's leading glyph: a kit icon at [`GLYPH`] in text-1.
    pub fn glyph(self, name: &'static str, cx: &App) -> Self {
        let c = cx.theme().text1;
        self.leading(crate::icons::icon(name, GLYPH, c))
    }
    /// The quiet shortcut at the row's end (the reference's "Ctrl Enter").
    pub fn shortcut(self, keys: impl Into<SharedString>, cx: &App) -> Self {
        let c = cx.theme().text3;
        self.hint(label(keys, HINT, c))
    }
    pub fn highlighted(mut self, on: bool) -> Self {
        self.highlighted = on;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    /// As tall as its text, never shorter than its height, with [`GROW_PAD`] over and under it: a row whose second line
    /// (a level's one line) may wrap at a large text size.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(f));
        self
    }
    /// Called when the pointer enters (menus move their keyboard highlight to the hovered row).
    pub fn on_enter(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(std::rc::Rc::new(f));
        self
    }
}

impl RenderOnce for MenuRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let hs = hover_state(self.id.clone(), window, cx);
        let hover = hover_mix(&hs, window, cx);
        let lit_id = ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "lit".into());
        let h = super::hover::highlight_mix(lit_id, self.highlighted, hover, window, cx);
        let fade = fade_listener(hs);
        let ps = press_state(self.id.clone(), window, cx);
        let p = if self.on_click.is_some() { hover_mix(&ps, window, cx) } else { 0.0 };
        let press_sel = format!("{}-pressed", self.id);
        let enter = self.on_hover.clone();
        let slot = self.face.unwrap_or(GLYPH);
        let text_x = self.face.map(|s| GLYPH_X + s + sp_5).unwrap_or(TEXT_X);
        let (height, grow) = (self.height, self.grow);
        div()
            .id(self.id)
            .map(|d| if grow { d.flex_none().min_h(u(height)).py(u(GROW_PAD)) } else { d.h(u(height)) })
            .pl(u(GLYPH_X))
            .pr(u(HINT_R))
            .gap(u(text_x - GLYPH_X - slot))
            .flex()
            .items_center()
            .rounded(u(ROW_RADIUS))
            .bg(pressed(mix(gpui::transparent_black(), t.hover_raised, h), t.hover_raised, p))
            .when(p > 0.0, move |d| d.debug_selector(move || press_sel))
            .cursor_pointer()
            .on_hover(move |hovered, window, cx| {
                fade(hovered, window, cx);
                if *hovered {
                    if let Some(f) = &enter {
                        f(window, cx)
                    }
                }
            })
            .when_some(self.on_click, |d, f| on_press(d, &ps).on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.leading.map(|l| crate::center::centered(slot, slot).child(l)))
            .child(div().flex_1().min_w(gpui::px(0.)).overflow_hidden().child(self.text))
            .children(self.hint)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    use super::*;

    struct Probe;

    /// The probe frame's inset.
    const PROBE_PAD: f32 = 40.;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .p(px(PROBE_PAD))
                .w(px(320.))
                .flex()
                .flex_col()
                .child(
                    div().debug_selector(|| "m-row".into()).child(
                        menu_row("m-open", "Open beside", cx)
                            .glyph("external-link", cx)
                            .text(div().debug_selector(|| "m-text".into()).child(label("Open beside", TEXT, gpui::black())))
                            .shortcut("Ctrl Enter", cx),
                    ),
                )
                .child(div().debug_selector(|| "m-divider".into()).child(menu_divider(cx)))
                .child(div().debug_selector(|| "m-row-2".into()).child(menu_row("m-copy", "Copy link", cx).glyph("link", cx)))
        }
    }

    struct Tall;

    /// A long second line, at a width it cannot fit on one line.
    const LONG: &str = "Runs commands and edits without asking, then reads every file it changed again.";

    impl Render for Tall {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let two = |sel: &'static str| {
                div().flex().flex_col().child(label("Full access", TEXT, gpui::black())).child(div().debug_selector(move || sel.into()).child(label(LONG, HINT, gpui::black()).whitespace_normal()))
            };
            div()
                .w(px(220.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "t-grown".into()).child(menu_row("t-grown", "Full access", cx).glyph("zap", cx).text(two("t-grown-note")).height(44.).grow()))
                .child(div().debug_selector(|| "t-fixed".into()).child(menu_row("t-fixed", "Full access", cx).glyph("zap", cx).text(two("t-fixed-note")).height(44.)))
        }
    }

    /// A grown row is as tall as its wrapped text, never shorter than its height, and keeps its lines inside; a row of
    /// fixed height stays that tall whatever its text.
    #[gpui::test]
    fn a_grown_row_is_as_tall_as_its_wrapped_lines(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Tall);
        cx.run_until_parked();
        let (grown, note) = (cx.debug_bounds("t-grown").expect("grown row"), cx.debug_bounds("t-grown-note").expect("its line"));
        let fixed = cx.debug_bounds("t-fixed").expect("fixed row");
        assert!(note.size.height > px(HINT.size * 2.0), "control: the line wraps at this width: {note:?}");
        assert!(grown.size.height > px(44.) && note.bottom() <= grown.bottom() && note.right() <= grown.right(), "the row grows round its lines: {grown:?} {note:?}");
        assert_eq!(fixed.size.height, px(44.), "a fixed row keeps its height");
    }

    /// The reference menu's geometry: 32 px rows, a 16 px glyph 10 in, the label at 35, the shortcut 10 from the end,
    /// a hairline divider between groups.
    #[gpui::test]
    fn the_menu_row_draws_the_reference_geometry(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        let row = cx.debug_bounds("m-row").expect("row drawn");
        let text = cx.debug_bounds("m-text").expect("label drawn");
        let div_ = cx.debug_bounds("m-divider").expect("divider drawn");
        let row2 = cx.debug_bounds("m-row-2").expect("second row drawn");
        assert_eq!(row.size.height, px(ROW_H));
        assert_eq!(text.left() - row.left(), px(TEXT_X), "the label at {TEXT_X}");
        assert_eq!(div_.size.height, px(9.), "a hairline with 4 above and below");
        assert_eq!(row2.top(), div_.bottom());
        // Contract change (walk-r2 lane R; was BRAND 16's 36 rows at 10 px corners): Reason's menus as its live app
        // computes them (demo.reasonmachines.com, Nov 27 2026): rows 32 at 6 px corners, a 16 glyph 8 in, the label at
        // 32, 14 px.
        const REASON: (f32, f32, f32, f32, f32, f32) = (32.0, 6.0, 16.0, 8.0, 32.0, 14.0);
        assert_eq!((ROW_H, ROW_RADIUS, GLYPH, GLYPH_X, TEXT_X, TEXT.size), REASON, "Reason's menu row");
    }
}
