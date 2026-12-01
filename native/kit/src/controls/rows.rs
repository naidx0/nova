//! List rows (the sidebar nav row and its kin) and settings rows.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, hsla, AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::focus::KeyRing;
use super::hover::{hover_mix, hover_state, mix, on_press, press_state, pressed, row_fade_listener};
use super::OnClick;
use crate::theme::ActiveTheme;
use crate::typeface::{label, scaled, Role};
use crate::units::{radius, u};

/// COMPONENTS A "Nav row" (101, 102): 32 tall, 246 wide, radius 5.5; a 16 icon at 9.5, label at
/// 36.5; right meta right-aligned 10 from the edge. Selected = `--selected` fill and text-1 label;
/// hover = `--hover` fill over 150 ms (TODO owner: hover is not drawn in the reference).
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    leading: Option<AnyElement>,
    text: SharedString,
    text_color: Option<Hsla>,
    role: Option<Role>,
    meta: Option<AnyElement>,
    meta_inline: bool,
    selected: bool,
    selected_fill: Option<Hsla>,
    marked: Option<Hsla>,
    radius: f32,
    height: f32,
    label_x: f32,
    leading_x: f32,
    on_click: Option<OnClick>,
    focus: Option<FocusHandle>,
}

impl ListRow {
    /// A marked, selected row's label: the row size at weight 600.
    pub const MARKED_ROLE: Role = Role { weight: gpui::FontWeight::MEDIUM, ..Role::ROW };
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            leading: None,
            text: text.into(),
            text_color: None,
            role: None,
            meta: None,
            meta_inline: false,
            selected: false,
            selected_fill: None,
            marked: None,
            radius: radius::ROW,
            height: 32.0,
            label_x: 36.5,
            leading_x: 9.5,
            on_click: None,
            focus: None,
        }
    }
    /// Its keyboard focus as a handle the caller keeps (to reveal the focused row, or give it focus back); make it a tab
    /// stop (`tab_stop(true)`).
    pub fn track_focus(mut self, h: &FocusHandle) -> Self {
        self.focus = Some(h.clone());
        self
    }
    pub fn leading(mut self, e: impl IntoElement) -> Self {
        self.leading = Some(e.into_any_element());
        self
    }
    pub fn leading_x(mut self, x: f32) -> Self {
        self.leading_x = x;
        self
    }
    pub fn label_x(mut self, x: f32) -> Self {
        self.label_x = x;
        self
    }
    pub fn text_color(mut self, c: Hsla) -> Self {
        self.text_color = Some(c);
        self
    }
    /// The label's role in place of the row's own (an unread sidebar row reads at weight 600, as Slack).
    pub fn role(mut self, r: Role) -> Self {
        self.role = Some(r);
        self
    }
    pub fn meta(mut self, e: impl IntoElement) -> Self {
        self.meta = Some(e.into_any_element());
        self
    }
    /// Lay the meta in the label's line: the label takes what the meta leaves and ends in an ellipsis before it. For a
    /// meta wider than a count or a dot (a channel's project tag), which the fixed inset would let the label run under.
    pub fn meta_inline(mut self) -> Self {
        self.meta_inline = true;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn selected_fill(mut self, c: Hsla) -> Self {
        self.selected_fill = Some(c);
        self
    }
    /// The selected row carries weight 600 (hierarchy, council run 3); it draws no accent bar.
    pub fn marked(mut self, accent: Hsla) -> Self {
        self.marked = Some(accent);
        self
    }
    /// The corner in place of [`radius::ROW`] (the sidebar rounds its rows at [`radius::SIDEBAR_ROW`]).
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let live = self.on_click.is_some();
        let rad = self.radius;
        let hs = hover_state(self.id.clone(), window, cx);
        let h = if live { hover_mix(&hs, window, cx) } else { 0.0 };
        let ps = press_state(self.id.clone(), window, cx);
        let p = if live { hover_mix(&ps, window, cx) } else { 0.0 };
        let base = if self.selected { self.selected_fill.unwrap_or(t.selected) } else { hsla(0., 0., 0., 0.) };
        let fill = pressed(if self.selected { base } else { mix(base, t.hover, h) }, t.hover, p);
        let press_sel = format!("{}-pressed", self.id);
        let label_sel = format!("{}-label", self.id);
        let bold = self.marked.is_some() && self.selected;
        let role = self.role.unwrap_or(if bold { Self::MARKED_ROLE } else { Role::ROW });
        // The label's line box keeps the row's parity, so a 15 line in a 30 row is 16 and its top lands on a whole
        // pixel (a half-pixel label draws soft at 1x).
        let line = scaled(role.size).ceil();
        let line = if (self.height - line).rem_euclid(2.0) == 1.0 { line + 1.0 } else { line };
        let fg = self.text_color.unwrap_or(if self.selected { t.text1 } else { t.text2 });
        let (ring, given) = if live { (Some(KeyRing::new(&self.id, self.focus, window, cx)), None) } else { (None, self.focus) };
        div()
            .id(self.id)
            .relative()
            .w_full()
            .h(u(self.height))
            .rounded(u(rad))
            .bg(fill)
            .when_some(given, |d, f| d.track_focus(&f))
            .when(live, |d| on_press(d.cursor_pointer().on_hover(row_fade_listener(hs)), &ps))
            .when(p > 0.0, move |d| d.debug_selector(move || press_sel))
            .when_some(ring, |d, r| r.on(d, rad, gpui::px(0.), &t))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.leading.map(|l| {
                div().absolute().left(u(self.leading_x)).top_0().h_full().flex().items_center().child(l)
            }))
            // A long label ends with an ellipsis before the meta (a count, a dot, a shortcut) instead of clipping.
            .child(
                div()
                    .absolute()
                    .left(u(self.label_x))
                    .right(u(if self.meta.is_some() && !self.meta_inline { 34. } else { 10. }))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(label(self.text, role, fg).line_height(u(line)).map(|l| if self.meta_inline { l.flex_shrink(1.).min_w(gpui::px(0.)) } else { l.flex_1().min_w(gpui::px(0.)) }).text_ellipsis().debug_selector(move || label_sel))
                    // Inline meta (a project tag, a dot) keeps its whole width and the name ellipsizes first, as T3 Code keeps a
                    // row's trailing meta (Nov 23 2026: a whole tag pushed the unread dot past the row's edge).
                    .children(if self.meta_inline { self.meta.take().map(|m| div().flex_grow(1.).flex_shrink_0().flex().justify_end().child(m)) } else { None }),
            )
            .children(self.meta.map(|m| {
                div().absolute().right(u(10.)).top_0().h_full().flex().items_center().child(m)
            }))
    }
}

/// COMPONENTS F "Settings row": 43 tall plus a 1 px hairline, label 13 text-1 at inset 14,
/// control right-aligned at inset 14.
pub fn settings_row(text: impl Into<SharedString>, control: impl IntoElement, last: bool, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(if last { 43. } else { 44. }))
        .px(u(14.))
        .flex()
        .items_center()
        .justify_between()
        .when(!last, |d| d.border_b(u(1.)).border_color(t.hairline))
        .child(label(text, Role::SECONDARY, t.text1))
        .child(control)
}
