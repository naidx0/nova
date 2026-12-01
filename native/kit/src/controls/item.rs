//! The one list row for a thing you connect, install or pick (a provider, a coding app, a permission, a tool, a device),
//! and the square tile its icon sits in.
//!
//! Every such list draws the same row, so they read as one system: 56 high, content 16 in, a 32 lead then 12, a title
//! (14/600) and one line under it (12/400, second text), and one end. Apps, providers and places sit in a square
//! [`tile`]; people and Pilots are their own face ([`Lead::Face`]); one list never mixes the two kinds of thing. The end is one
//! of: a state ([`End::Status`], a glyph and a word, no fill), work under way ([`End::Busy`], a spinner and a word),
//! small buttons ([`End::Buttons`], always the 28 row size), a control such as a toggle or a chevron, or nothing.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::spinner::spinner;
use super::{Button, PillSize, StatusMark};
use crate::icons::icon;
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, Role};
use crate::units::{hair, sp_1, sp_3, sp_4, sp_6, sp_8, u};

/// A row's height when nothing hangs under it.
pub const ITEM_H: f32 = 56.0;
/// The row's side inset.
pub const ITEM_PAD: f32 = sp_8;
/// Between the lead, the words and the end.
pub const ITEM_GAP: f32 = sp_6;
/// The lead: a tile's side, a face's diameter.
pub const TILE: f32 = 32.0;
/// A logo or glyph inside its tile.
pub const TILE_ICON: f32 = 20.0;
/// A tile's corners: a rounded square, never a circle.
pub const TILE_RADIUS: f32 = 8.0;
/// Where anything under the row's line starts: under the title, past the lead.
pub const ITEM_TEXT_X: f32 = ITEM_PAD + TILE + ITEM_GAP;
/// The title and the line under it.
pub const ITEM_TITLE: Role = Role::ITEM_NAME;
pub const ITEM_LINE: Role = Role::META;
/// The spinner beside a busy end's word.
const BUSY_SPINNER: f32 = 14.0;

/// The square tile an app's, a provider's or a place's icon sits in: one size, one hairline, the ground's fill.
pub fn tile(content: impl IntoElement, t: &Theme) -> Div {
    div()
        .flex_none()
        .size(u(TILE))
        .rounded(u(TILE_RADIUS))
        .bg(t.bg)
        .border(hair(1.))
        .border_color(t.border_card)
        .flex()
        .items_center()
        .justify_center()
        .child(content)
}

/// A tile holding `name`'s logo, or `fallback`'s glyph when there is no logo for it.
pub fn logo_tile(name: &str, fallback: &'static str, t: &Theme) -> Div {
    match crate::logos::logo(name, TILE_ICON, t) {
        Some(logo) => tile(logo, t),
        None => glyph_tile(fallback, t),
    }
}

/// A tile holding a glyph in second text.
pub fn glyph_tile(name: &'static str, t: &Theme) -> Div {
    tile(icon(name, TILE_ICON, t.text2), t)
}

/// What leads a row.
pub enum Lead {
    /// An app, a provider or a place: a [`tile`].
    Tile(Div),
    /// A person or a Pilot: their face [`TILE`] across, which draws its own circle (an avatar) or its own shape (a Pilot).
    Face(AnyElement),
}

/// What ends a row.
pub enum End {
    Nothing,
    /// A state: its glyph and its word, never a bare glyph or a bare word.
    Status(StatusMark),
    /// Work under way: a spinner and its word ("Checking", "Signing in").
    Busy(SharedString),
    /// One or more small buttons, 28 high whatever they were built as.
    Buttons(Vec<Button>),
    /// A toggle, a chevron, a select: a control that is not a button.
    Control(AnyElement),
}

/// The one list row; see the module docs. Debug selectors: the row's `sel`, `{sel}-title`, `{sel}-line`, `{sel}-end`,
/// and `{sel}-button-{i}` for each button at its end.
#[derive(IntoElement)]
pub struct ItemRow {
    sel: String,
    lead: Lead,
    title: SharedString,
    line: Option<AnyElement>,
    end: End,
    end_sel: Option<String>,
    below: Vec<AnyElement>,
}

impl ItemRow {
    pub fn new(sel: impl Into<String>, lead: Lead, title: impl Into<SharedString>) -> Self {
        Self { sel: sel.into(), lead, title: title.into(), line: None, end: End::Nothing, end_sel: None, below: Vec::new() }
    }
    /// The one line under the title, in second text.
    pub fn line(self, text: impl Into<SharedString>, t: &Theme) -> Self {
        self.line_el(label(text.into(), ITEM_LINE, t.text2))
    }
    /// The line under the title as the caller draws it (several parts, a state colour), at [`ITEM_LINE`].
    pub fn line_el(mut self, e: impl IntoElement) -> Self {
        self.line = Some(e.into_any_element());
        self
    }
    pub fn end(mut self, end: End) -> Self {
        self.end = end;
        self
    }
    /// The end under a debug selector of the caller's own in place of `{sel}-end`.
    pub fn end_named(mut self, sel: impl Into<String>, end: End) -> Self {
        self.end_sel = Some(sel.into());
        self.end(end)
    }
    /// Something under the row's line (a command to copy, a code field), lined up with the title.
    pub fn below(mut self, e: impl IntoElement) -> Self {
        self.below.push(e.into_any_element());
        self
    }
}

impl RenderOnce for ItemRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let sel = self.sel;
        let lead = match self.lead {
            Lead::Tile(d) => d.into_any_element(),
            Lead::Face(f) => div().flex_none().size(u(TILE)).flex().items_center().justify_center().child(f).into_any_element(),
        };
        let (title_sel, line_sel) = (format!("{sel}-title"), format!("{sel}-line"));
        let end_sel = self.end_sel.unwrap_or_else(|| format!("{sel}-end"));
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(sp_1))
            .child(label(self.title, ITEM_TITLE, t.text1).text_ellipsis().debug_selector(move || title_sel))
            .children(self.line.map(|l| div().min_w_0().debug_selector(move || line_sel).child(l)));
        let end = match self.end {
            End::Nothing => None,
            End::Status(m) => Some(m.glyph().into_any_element()),
            End::Busy(word) => Some(div().flex().items_center().gap(u(sp_3)).child(spinner(BUSY_SPINNER, t.text3, window, cx)).child(label(word, ITEM_LINE, t.text2)).into_any_element()),
            End::Buttons(bs) => {
                let s = sel.clone();
                let buttons = bs.into_iter().enumerate().map(move |(i, b)| {
                    let b_sel = format!("{s}-button-{i}");
                    div().flex_none().debug_selector(move || b_sel).child(b.size(PillSize::Small))
                });
                Some(div().flex().items_center().gap(u(sp_4)).children(buttons).into_any_element())
            }
            End::Control(e) => Some(e),
        };
        let has_below = !self.below.is_empty();
        div()
            .debug_selector(move || sel)
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(u(ITEM_H))
                    .px(u(ITEM_PAD))
                    .flex()
                    .items_center()
                    .gap(u(ITEM_GAP))
                    .child(lead)
                    .child(words)
                    .children(end.map(|e| div().flex_none().flex().items_center().debug_selector(move || end_sel).child(e))),
            )
            .when(has_below, |d| d.child(div().w_full().pl(u(ITEM_TEXT_X)).pr(u(ITEM_PAD)).pb(u(sp_6)).flex().flex_col().gap(u(sp_3)).children(self.below)))
    }
}
