//! State without fills (UI pass decisions 2026-11-13, item 3): [`StatusMark`], a dot or small glyph in the state colour
//! beside a quiet label, and [`NoticeRow`], a hairline row with a leading glyph, one sentence and at most one quiet
//! small-pill action. No tinted background marks state anywhere.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ClickEvent, Div, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{Button, ButtonKind, OnClick};
use crate::icons::icon;
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, styled, Role};
use crate::units::{hair, radius, sp_3, sp_4, sp_6, u};

/// The four states a mark or notice can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusState {
    Ok,
    Warn,
    Bad,
    Neutral,
}

impl StatusState {
    /// The dot's colour: the ok dot green, warn, bad, or text-3 for neutral.
    pub fn dot(self, t: &Theme) -> Hsla {
        match self {
            StatusState::Ok => t.ok_dot,
            _ => self.ink(t),
        }
    }
    /// The glyph's colour: the ok text green, warn, bad, or text-3 for neutral.
    pub fn ink(self, t: &Theme) -> Hsla {
        match self {
            StatusState::Ok => t.ok,
            StatusState::Warn => t.warn,
            StatusState::Bad => t.bad,
            StatusState::Neutral => t.text3,
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            StatusState::Ok => "check",
            StatusState::Warn => "alert-triangle",
            StatusState::Bad => "alert-circle",
            StatusState::Neutral => "clock",
        }
    }
}

/// The dot's diameter.
pub const STATUS_DOT: f32 = 6.0;
/// The optional glyph in place of the dot.
pub const STATUS_GLYPH: f32 = 12.0;
/// A notice sentence's line height when it wraps (13 px type).
const NOTICE_LEADING: f32 = 18.0;
/// A notice row's leading glyph.
pub const NOTICE_GLYPH: f32 = 14.0;

/// A state at a glance: a 6 px dot (or a 12 px glyph) in the state colour and a 12/400 text-2 label. No fill, no border.
/// Debug selectors: `status-{id}`, `status-{id}-mark`, `status-{id}-label`.
#[derive(IntoElement)]
pub struct StatusMark {
    id: SharedString,
    state: StatusState,
    text: SharedString,
    glyph: bool,
}

impl StatusMark {
    pub fn new(
        id: impl Into<SharedString>,
        state: StatusState,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state,
            text: text.into(),
            glyph: false,
        }
    }
    pub fn ok(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self::new(id, StatusState::Ok, text)
    }
    pub fn warn(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self::new(id, StatusState::Warn, text)
    }
    pub fn bad(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self::new(id, StatusState::Bad, text)
    }
    pub fn neutral(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self::new(id, StatusState::Neutral, text)
    }
    /// The state's 12 px glyph in place of the dot.
    pub fn glyph(mut self) -> Self {
        self.glyph = true;
        self
    }
    pub fn state(&self) -> StatusState {
        self.state
    }
    /// The mark alone: the dot, or the glyph in its 12 px box.
    pub fn mark(&self, t: &Theme) -> Div {
        let sel = format!("status-{}-mark", self.id);
        let d = div().flex_none().debug_selector(move || sel);
        if self.glyph {
            d.size(u(STATUS_GLYPH))
                .child(icon(self.state.glyph(), STATUS_GLYPH, self.state.ink(t)))
        } else {
            d.size(u(STATUS_DOT)).rounded_full().bg(self.state.dot(t))
        }
    }
    /// The label alone: Role::META (12/400) in text-2.
    pub fn label_part(&self, t: &Theme) -> Div {
        let lab = format!("status-{}-label", self.id);
        label(self.text.clone(), Role::META, t.text2).debug_selector(move || lab)
    }
    /// The whole mark: the dot or glyph and its label, on no ground of its own.
    pub fn build(self, t: &Theme) -> Div {
        let root = format!("status-{}", self.id);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(u(sp_3))
            .debug_selector(move || root)
            .child(self.mark(t))
            .child(self.label_part(t))
    }
}

impl RenderOnce for StatusMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.theme())
    }
}

/// A notice inside a card: a `border_card` hairline row on the card's own ground (no tint), a 14 px state glyph, one
/// text-1 sentence and at most one quiet small-pill action. Debug selectors: `notice-{id}`, `notice-{id}-glyph`,
/// `notice-{id}-text`, `notice-{id}-action`.
#[derive(IntoElement)]
pub struct NoticeRow {
    id: SharedString,
    state: StatusState,
    text: SharedString,
    action: Option<(SharedString, OnClick)>,
}

impl NoticeRow {
    pub fn new(
        id: impl Into<SharedString>,
        state: StatusState,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state,
            text: text.into(),
            action: None,
        }
    }
    /// The row's one action. A second call replaces the first: a notice never carries two.
    pub fn action(
        mut self,
        text: impl Into<SharedString>,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((text.into(), Rc::new(f)));
        self
    }
    /// The action's kind: the quiet small pill (decision 2: a decision in a row is never a filled primary).
    pub const ACTION_KIND: ButtonKind = ButtonKind::Quiet;
    /// The action's button: [`Self::ACTION_KIND`] as a frequent action, the small pill.
    pub fn action_button(id: &str, text: impl Into<SharedString>) -> Button {
        Button::frequent(
            SharedString::from(format!("notice-{id}-button")),
            text,
            Self::ACTION_KIND,
        )
    }
    /// The sentence: Role::SECONDARY in text-1. It wraps inside the room the glyph and action leave (an error line has
    /// to stay readable), so a long one never runs under the action.
    pub fn sentence(&self, t: &Theme) -> Div {
        let sel = format!("notice-{}-text", self.id);
        styled(Role::SECONDARY, t.text1)
            .flex_1()
            .min_w_0()
            .whitespace_normal()
            .line_height(u(NOTICE_LEADING))
            .debug_selector(move || sel)
            .child(self.text.clone())
    }
    /// How many actions the row draws: 0 or 1.
    pub fn action_count(&self) -> usize {
        usize::from(self.action.is_some())
    }
    pub fn build(self, t: &Theme) -> Div {
        let id = self.id.clone();
        let sentence = self.sentence(t);
        let sel = |part: &str| {
            let s = if part.is_empty() {
                format!("notice-{id}")
            } else {
                format!("notice-{id}-{part}")
            };
            move || s
        };
        let action = self.action.map(|(text, f)| {
            div()
                .flex_none()
                .debug_selector(sel("action"))
                .child(Self::action_button(&id, text).on_click(move |e, w, cx| f(e, w, cx)))
        });
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(u(sp_4))
            .px(u(sp_6))
            .py(u(sp_4))
            .rounded(u(radius::GROUP))
            .border(hair(0.5))
            .border_color(t.border_card)
            .debug_selector(sel(""))
            .child(
                div()
                    .flex_none()
                    .size(u(NOTICE_GLYPH))
                    .debug_selector(sel("glyph"))
                    .child(icon(self.state.glyph(), NOTICE_GLYPH, self.state.ink(t))),
            )
            .child(sentence)
            .when_some(action, |d, a| d.child(a))
    }
}

impl RenderOnce for NoticeRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.theme())
    }
}
