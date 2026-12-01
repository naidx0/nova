//! Pieces the automations pages share: the dropdown select, the runner label, text with mono clock
//! times, the describe pill, form rows with their one-line errors, and the column.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, font, AnyElement, App, Div, ElementId, Entity, Font, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledText, TextRun, Window,
};
use nova_kit::catalog::model_mark;
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, Button, ButtonKind, TextField};
use nova_kit::overlays;
use nova_kit::icons::{icon, mark};
use nova_kit::typeface::{label, styled, ui_features, Role, MONO, UI};
use nova_kit::units::{radius, sp_4, sp_5, sp_6};
use nova_kit::{u, ActiveTheme};

use super::data::{glyph, Runner};
use crate::pages::home::ui::mate_mark;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
pub(super) const RUN_ROW_H: f32 = 44.0;
pub(super) const RUN_ROW_LAST_H: f32 = 43.0;
pub(super) const ROW_BORDER_H: f32 = 1.0;
const WIDGET_PILL_H: f32 = 28.;
const WIDGET_PILL_PAD_R: f32 = 10.;
const RUN_ROW_PAD_X: f32 = 14.;
const WIDGET_LINE_H: f32 = 16.;

/// An icon by catalogue name, falling back to its picker stand-in while the icon lane's file is not
/// embedded yet.
pub fn ic(name: &str, size: f32, color: Hsla) -> gpui::Svg {
    icon(glyph(name), size, color)
}

/// The page body is narrower than a `width` column and its 24 gutters: fixed table columns and side-by-side cards give
/// way.
/// The chat box's send ([`nova_kit::controls::composer::send_ink`], the New thread's): grey with a third-text arrow
/// while there is nothing to send, ink with a ground-colour arrow once there is.
pub fn send_circle(id: &'static str, empty: bool, f: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static, cx: &gpui::App) -> gpui::Stateful<Div> {
    let t = cx.theme();
    let (fill, ink) = nova_kit::controls::composer::send_ink(t, empty, 0.);
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .size(u(nova_kit::controls::composer::SEND_D))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .cursor_pointer()
        .on_click(move |_, w, cx| f(w, cx))
        .child(nova_kit::icons::box_icon("arrow-up", ink))
}

/// The page gutter either side of a column narrower than the body allows.
pub const GUTTER: f32 = 24.;

pub fn narrow(width: f32, _window: &gpui::Window) -> bool {
    // The root's size, not the viewport's: a shot draws a wide canvas through a smaller window.
    let body = nova_kit::overlays::root_size().0 - nova_kit::units::sidebar_w();
    body < width + 2. * GUTTER
}

/// The scrolling page body with a centred column `width` wide whose content starts 19.5 below the
/// header hairline (301, 303, 308: the first card's top edge).
pub fn column(id: &'static str, width: f32, top: f32, children: Vec<AnyElement>) -> impl IntoElement {
    div().id(id).size_full().overflow_y_scroll().child(
        div()
            .w_full()
            .px(u(GUTTER))
            .flex()
            .justify_center()
            .child(div().w_full().max_w(u(width)).min_w_0().pt(u(top)).pb(u(RAIL_BOTTOM)).flex().flex_col().debug_selector(move || format!("{id}-col")).children(children)),
    )
}

// The rail column's bottom pad.
const RAIL_BOTTOM: f32 = 48.;
fn ui_font(weight: FontWeight) -> Font {
    let mut f = font(UI);
    f.features = ui_features();
    f.weight = weight;
    f
}

/// True for a clock time token: "8:00", "9:00:04".
fn is_clock(w: &str) -> bool {
    let parts: Vec<&str> = w.split(':').collect();
    parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit()))
}

/// Byte ranges of the clock times in `s`.
pub fn clock_spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        let part = c.is_ascii_digit() || c == ':';
        match (part, start) {
            (true, None) => start = Some(i),
            (false, Some(st)) => {
                if is_clock(&s[st..i]) {
                    out.push((st, i));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// One line of text whose clock times are set in the mono face (the reference sets "8:00" and
/// "9:00:04" in mono and the words around them in Inter).
pub fn timed(s: impl Into<SharedString>, role: Role, color: Hsla) -> Div {
    let s: SharedString = s.into();
    let spans = clock_spans(&s);
    if spans.is_empty() {
        return label(s, role, color);
    }
    let run = |len: usize, mono: bool| TextRun {
        len,
        font: if mono { font(MONO) } else { ui_font(role.weight) },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
        font_size: None,
    };
    let mut runs = Vec::new();
    let mut at = 0;
    for (a, b) in spans {
        if a > at {
            runs.push(run(a - at, false));
        }
        runs.push(run(b - a, true));
        at = b;
    }
    if at < s.len() {
        runs.push(run(s.len() - at, false));
    }
    styled(role, color).child(StyledText::new(s).with_runs(runs))
}

/// The runner: a pilot mark 14 or the model's provider mark 12, then its name (301 "Lead",
/// "GPT-6 Luna").
pub fn runner_label(r: &Runner, role: Role, color: Hsla, cx: &App) -> Div {
    let t = cx.theme();
    let lead: AnyElement = match r {
        Runner::Pilot(m) => mark(*m, 14., t).into_any_element(),
        Runner::Mate(m) => mate_mark(m.spec, 14., t),
        Runner::Model(m) => div().size(u(14.)).flex().items_center().justify_center().children(model_mark(m.name(), 12., t)).into_any_element(),
    };
    div().flex().items_center().gap(u(8.)).child(lead).child(label(r.name(), role, color))
}

/// A small leading element for a dropdown option or button.
#[derive(Clone)]
pub enum Lead {
    None,
    Icon(&'static str),
    Runner(Runner),
}

impl Lead {
    fn el(&self, cx: &App) -> Option<AnyElement> {
        let t = cx.theme();
        match self {
            Lead::None => None,
            Lead::Icon(n) => Some(nova_kit::centered(12., 12.).child(ic(n, 12., t.text1)).into_any_element()),
            Lead::Runner(Runner::Pilot(m)) => Some(mark(*m, 14., t).into_any_element()),
            Lead::Runner(Runner::Mate(m)) => Some(mate_mark(m.spec, 14., t)),
            Lead::Runner(Runner::Model(m)) => Some(nova_kit::centered(12., 12.).children(model_mark(m.name(), 12., t)).into_any_element()),
        }
    }

    /// The same lead in an overlay menu row.
    fn menu_lead(&self, cx: &App) -> overlays::Lead {
        match self {
            Lead::None => overlays::Lead::None,
            Lead::Icon(n) => overlays::Lead::Icon(glyph(n)),
            Lead::Runner(Runner::Pilot(m)) => overlays::Lead::Mark(*m),
            Lead::Runner(Runner::Mate(m)) => overlays::Lead::Mark(nova_kit::icons::pilot(&m.id, &m.name, m.spec)),
            Lead::Runner(Runner::Model(m)) => {
                let p = nova_kit::catalog::model(m.name()).map(|x| x.provider).unwrap_or(nova_kit::catalog::Provider::Other);
                overlays::Lead::Tinted(p.icon(), p.tint(cx.theme()))
            }
        }
    }
}

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// COMPONENTS E "Select" with its popover menu (D "Popover menu"): 28 tall, radius 6.5, 0.5 px
/// outline, optional leading icon or pilot mark, label 13 text-1, chevron 8. Click opens the
/// options as a kit overlay menu under its right edge (Escape, arrows and Enter work there, and
/// focus returns on close); picking a row closes it.
#[derive(IntoElement)]
pub struct Dropdown {
    id: ElementId,
    lead: Lead,
    text: SharedString,
    mono: bool,
    options: Vec<(Lead, SharedString)>,
    selected: Option<usize>,
    on_pick: Option<OnPick>,
    icon_only: Option<&'static str>,
    test_id: Option<String>,
}

impl Dropdown {
    /// Names the button for tests; its overlay menu is then "<name>-menu".
    pub fn test_id(mut self, name: String) -> Self {
        self.test_id = Some(name);
        self
    }
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead: Lead::None, text: text.into(), mono: false, options: Vec::new(), selected: None, on_pick: None, icon_only: None, test_id: None }
    }
    /// A 28 px icon button (16 px glyph, text-2) instead of the select box: the row more menus.
    pub fn icon_only(mut self, name: &'static str) -> Self {
        self.icon_only = Some(name);
        self
    }
    pub fn lead(mut self, l: Lead) -> Self {
        self.lead = l;
        self
    }
    pub fn options(mut self, options: impl IntoIterator<Item = (Lead, SharedString)>, selected: Option<usize>) -> Self {
        self.options = options.into_iter().collect();
        self.selected = selected;
        self
    }
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let mid: SharedString = match &self.test_id {
            Some(n) => format!("{n}-menu").into(),
            None => format!("{}-menu", self.id).into(),
        };
        let open = overlays::is_open(&mid, cx);
        let hs = hover_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "hover".into()), window, cx);
        let h = hover_mix(&hs, window, cx);
        let clear = gpui::hsla(0., 0., 0., 0.);
        let (text, face) = if self.mono {
            (nova_kit::typeface::mono(self.text.clone(), 13., t.text1), "mono")
        } else {
            (timed(self.text.clone(), Role::SECONDARY, t.text1), "timed")
        };
        let face_sel = format!("{}-text-{face}", self.test_id.clone().unwrap_or_else(|| self.id.to_string()));
        let text = text.debug_selector(move || face_sel);
        let slot = overlays::AnchorSlot::new();
        let probe = slot.probe();
        let items: Vec<(overlays::Lead, SharedString)> = self.options.iter().map(|(l, s)| (l.menu_lead(cx), s.clone())).collect();
        let names: Vec<SharedString> = self.options.iter().map(|o| o.1.clone()).collect();
        let width = crate::pages::home::ui::options_width(&names);
        let (selected, pick) = (self.selected, self.on_pick.clone());
        let sel = self.test_id.clone();
        div()
            .id(self.id.clone())
            .when_some(sel, |d, s| d.debug_selector(move || s))
            .relative()
            .flex_none()
            .h(u(WIDGET_PILL_H))
            .pl(u(sp_5))
            .pr(u(WIDGET_PILL_PAD_R))
            .gap(u(sp_4))
            .flex()
            .items_center()
            .rounded(u(radius::CHIP))
            .bg(if open { t.selected } else { mix(clear, t.hover, h) })
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| {
                if overlays::is_open(&mid, cx) {
                    overlays::close(window, cx);
                    return;
                }
                let Some(anchor) = slot.rect(cx) else { return };
                let pick = pick.clone();
                let on_pick: OnPick = Rc::new(move |i, w, cx| {
                    if let Some(f) = &pick {
                        f(i, w, cx);
                    }
                });
                crate::pages::home::ui::open_options(mid.clone(), anchor, items.clone(), selected, width, on_pick, None, window, cx);
            })
            .child(probe)
            .when_some(self.icon_only, |d, name| d.w(u(28.)).px_0().justify_center().border_0().rounded(u(nova_kit::units::radius::BUTTON)).child(icon(name, 16., t.text2)))
            .when(self.icon_only.is_none(), |d| {
                d.children(self.lead.el(cx)).child(text).child(nova_kit::centered(8., 8.).child(icon("chevron-down", 12., t.text1)))
            })
    }
}

/// A form row (COMPONENTS F "Settings row", 43 + 1 hairline) whose label can carry a one-line
/// error in the error colour right after it.
pub fn form_row(text: &'static str, error: Option<&'static str>, control: impl IntoElement, last: bool, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(if last { RUN_ROW_LAST_H } else { RUN_ROW_H }))
        .px(u(RUN_ROW_PAD_X))
        .flex()
        .items_center()
        .gap(u(12.))
        .when(!last, |d| d.border_b(u(1.)).border_color(t.hairline))
        .child(label(text, Role::BODY, t.text1))
        .children(error.map(|e| label(e, Role::META, t.bad_text)))
        .child(div().flex_1())
        .child(control)
}

/// A borderless editable value cell for a form row (304 "Only when", 305 "Branches"), widest `w`: the group's hairline
/// is the only box (BRAND 6); a fault shows in the row's words.
pub fn value_field(field: &Entity<TextField>, w: f32, _cx: &App) -> Div {
    div().w(u(w)).flex().items_center().child(field.clone())
}

/// 306 "Subject has" and 307 "Input": the same borderless cell.
pub fn boxed_field(field: &Entity<TextField>, w: f32, _error: bool, cx: &App) -> Div {
    value_field(field, w, cx)
}

/// The describe pill's height: a touch bigger than the reference 46.5 (owner 00:54Z: "bigger and cleaner").
pub const PILL_H: f32 = 52.0;

/// The describe pill (301, 310): automation icon, an editable line, the command menu hint (Ctrl+K
/// on Windows, the glyphs on macOS) as quiet 11 px text with no box, and send.
pub fn describe_pill(field: &Entity<TextField>, on_send: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Div {
    let t = cx.theme();
    // Owner, Nov 28 2026 (Routines): "new routine ... text box doesn't match the UI". The box is the kit's input
    // edge (radius, hairline, no composer fill or shadow), the same one every other field in the app sits in.
    nova_kit::controls::input_edge(div().debug_selector(|| "auto-describe-box".into()).relative().flex_none().w_full(), PILL_H, false, cx)
        .child(div().flex_none().ml(u(16.)).child(icon("automation", 14., t.text3)))
        .child(div().flex_1().ml(u(12.)).mr(u(12.)).child(field.clone()))
        .child(div().debug_selector(|| "auto-describe-hint".into()).flex_none().child(label(nova_kit::keys::shortcut("cmd-k"), Role::META, t.text3)))
        .child(div().ml(u(12.)).mr(u(sp_6)).child(Button::new("auto-describe-send", ButtonKind::Send).on_click(move |_, w, cx| on_send(w, cx))))
}

/// A group header (301): label 13/500 text-3 and its count 13 text-3, 9 apart.
pub fn group_label(text: &str, count: usize, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(WIDGET_LINE_H))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(label(text.to_string(), Role::CONTROL, t.text3))
        .child(label(count.to_string(), Role::SECONDARY, t.text3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_spans_find_times_only() {
        assert_eq!(clock_spans("Weekdays 8:00"), vec![(9, 13)]);
        assert_eq!(clock_spans("Nov 2, 9:00"), vec![(7, 11)]);
        assert_eq!(clock_spans("9:00:04"), vec![(0, 7)]);
        assert!(clock_spans("12 this week").is_empty());
        assert!(clock_spans("POST /hooks/stripe").is_empty());
        assert!(clock_spans("1:2:").is_empty());
    }
}
