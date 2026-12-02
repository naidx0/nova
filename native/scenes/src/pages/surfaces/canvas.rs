//! COMPONENTS G "Canvas document" (213): a shared doc on # site-launch, no chat column. The doc
//! column is 680 wide and centred; the last paragraph is editable (type to replace the selection,
//! Backspace, Enter ends the edit).

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{avatar, Button};
use nova_kit::icons::{icon, mark, Mark};
use nova_kit::typeface::label;
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_1, sp_2, sp_5, sp_8, sp_12};
use nova_shell::HeaderTitle;

use super::widgets::{role, TEXT12};
use super::{tokens, update, PaneState};
use crate::pages::Page;

/// The row above the first document block.
const DOC_LEAD_H: f32 = 14.0;
/// A checklist item.
const CHECK_ITEM_H: f32 = 32.0;
/// The embedded file card.
const EMBED_CARD_H: f32 = 46.0;
/// The doc column at its widest.
const DOC_W: f32 = 680.0;
/// The doc column's side room in a narrow window.
const DOC_GUTTER: f32 = sp_12;
/// The text caret.
const CARET_H: f32 = 22.0;
/// The editable tail row.
const TAIL_ROW_H: f32 = 26.0;

/// The doc as blocks (fixture until docs have a back end).
pub enum DocBlock {
    Title(&'static str),
    Para(&'static str),
    Heading(&'static str),
    Bullets(&'static [&'static str]),
    Embed(&'static str, &'static str),
}

// Faces in a stack overlap this much.
const FACE_OVERLAP: f32 = 5.;
// The canvas column's top inset.
const TOP: f32 = 57.5;
// A Heading's top inset when it follows a list.
const SECTION_TOP: f32 = 33.5;
pub const DOC: &[DocBlock] = &[
    DocBlock::Title("Launch brief"),
    DocBlock::Para("The new site goes live on Nov 20 with a signup form on the home page."),
    DocBlock::Heading("Goals"),
    DocBlock::Bullets(&["1,000 signups in the first month", "12% of visitors join the waitlist"]),
    DocBlock::Heading("Plan"),
    DocBlock::Para("The film goes out on the blog. The signup page ships the day before."),
    DocBlock::Embed("Launch checklist", "Embedded sheet"),
];

/// The editable tail paragraph and whether it is selected (213 shows it selected, caret after).
pub struct Tail {
    pub text: String,
    pub selected: bool,
}

impl Tail {
    pub fn new() -> Self {
        Self { text: "The welcome email goes out within a day".into(), selected: true }
    }

    /// Applies one key: printable text replaces the selection or appends; Backspace deletes the
    /// selection or the last character; Escape and Enter drop the selection.
    pub fn key(&mut self, key: &str, text: Option<&str>) {
        match key {
            "backspace" => {
                if self.selected {
                    self.text.clear();
                } else {
                    self.text.pop();
                }
                self.selected = false;
            }
            "escape" | "enter" => self.selected = false,
            _ => {
                if let Some(t) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
                    if self.selected {
                        self.text.clear();
                    }
                    self.text.push_str(t);
                    self.selected = false;
                }
            }
        }
    }
}

impl Default for Tail {
    fn default() -> Self {
        Self::new()
    }
}

pub fn page(channel: &str, st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> Page {
    if !st.read(cx).sample {
        // No canvas: nothing (it said "No canvas yet").
        return Page { title: HeaderTitle::Plain("Canvas".into()), right: None, body: div().size_full().into_any_element() };
    }
    let t = cx.theme().clone();
    let right = div()
        .flex()
        .items_center()
        .child(mark(Mark::Lead, 22., &t))
        .child(div().ml(u(-FACE_OVERLAP)).p(u(sp_1)).rounded_full().bg(t.bg).child(avatar("MN", 22., crate::people::fill(crate::people::ME))))
        .child(div().ml(u(10.)).child(Button::secondary("canvas-share", "Share").icon(super::tokens::glyph::LINK)))
        .into_any_element();
    Page {
        title: HeaderTitle::Breadcrumb(nova_kit::typeface::channel_name(&channel).into(), "Launch brief".into()),
        right: Some(right),
        body: body(st, window, cx).into_any_element(),
    }
}

fn body(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let focus: FocusHandle = st.read(cx).focus.clone().unwrap_or_else(|| cx.focus_handle());
    let (tail, selected) = {
        let p = st.read(cx);
        (p.tail.text.clone(), p.tail.selected)
    };
    let focused = focus.is_focused(window);
    // Up to 680, never wider than the room beside the sidebar: a fixed 680 centred in a narrower room spilled under it.
    let mut col = div().w_full().max_w(u(DOC_W)).flex().flex_col().pt(u(TOP));
    col = col.child(
        div()
            .debug_selector(|| "canvas-lead".into())
            .h(u(DOC_LEAD_H))
            .flex()
            .items_center()
            .child(mark(Mark::Lead, 16., &t))
            .child(label("Lead and Ana, edited 2m ago", role(12.5, FontWeight::NORMAL, false), t.text3).ml(u(8.))),
    );
    let text = |size: f32, lh: f32, weight: FontWeight| div().text_size(u(size)).line_height(u(lh)).font_weight(weight).text_color(t.text1);
    let mut prev: Option<&DocBlock> = None;
    for (i, b) in DOC.iter().enumerate() {
        // Gaps measured on 213: a heading sits closer after a list than after prose.
        let after_list = matches!(prev, Some(DocBlock::Bullets(_)));
        let after_title = matches!(prev, Some(DocBlock::Title(_)));
        prev = Some(b);
        let block = move || format!("canvas-block-{i}");
        col = match b {
            DocBlock::Title(s) => col.child(text(34., 44., FontWeight::BOLD).debug_selector(block).mt(u(10.)).child(SharedString::from(*s))),
            DocBlock::Para(s) => col.child(text(16., 26., FontWeight::NORMAL).debug_selector(block).mt(u(if after_title { sp_8 } else { sp_5 })).child(SharedString::from(*s))),
            DocBlock::Heading(s) => col.child(text(20., 28., FontWeight::BOLD).debug_selector(block).mt(u(if after_list { sp_12 } else { SECTION_TOP })).child(SharedString::from(*s))),
            DocBlock::Bullets(items) => {
                let mut list = div().debug_selector(block).flex().flex_col().mt(u(6.));
                for it in items.iter() {
                    list = list.child(
                        div()
                            .h(u(CHECK_ITEM_H))
                            .flex()
                            .items_center()
                            .child(div().w(u(20.)).pl(u(sp_2)).child(div().size(u(5.)).rounded_full().bg(t.text1)))
                            .child(text(16., 26., FontWeight::NORMAL).child(SharedString::from(*it))),
                    );
                }
                col.child(list)
            }
            DocBlock::Embed(name, kind) => col.child(
                div()
                    .id("canvas-embed")
                    .debug_selector(|| "canvas-embed".into())
                    .on_click(|_, w, cx| {
                        cx.stop_propagation();
                        super::go(super::thread_route(&super::Open::File("research/checklist.csv".into())), w, cx)
                    })
                    .mt(u(16.))
                    .h(u(EMBED_CARD_H))
                    .px(u(sp_8))
                    .flex()
                    .items_center()
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(u(0.5))
                    .border_color(t.border_card)
                    .cursor_pointer()
                    .child(icon("table", 16., t.text2))
                    .child(label(SharedString::from(*name), role(15.5, FontWeight::NORMAL, false), t.text1).ml(u(10.)))
                    .child(div().flex_1())
                    .child(label(SharedString::from(*kind), TEXT12, t.text3)),
            ),
        };
    }
    // The editable tail: selection fill while selected, the caret while focused or selected.
    let caret = div().w(u(2.)).h(u(CARET_H)).bg(t.primary);
    col = col.child(
        div()
            .debug_selector(|| "canvas-tail".into())
            .mt(u(16.))
            .h(u(TAIL_ROW_H))
            .flex()
            .items_center()
            .child(
                div()
                    .when(selected, |d| d.bg(s.selection))
                    .child(text(16., 22., FontWeight::NORMAL).child(SharedString::from(tail))),
            )
            .when(selected || focused, |d| d.child(caret.ml(u(sp_1)))),
    );
    // The last thing the doc paints: a test reads what lies between the doc and this mark as its content.
    col = col.child(div().absolute().debug_selector(|| "canvas-doc-end".into()));
    let st2 = st.clone();
    let f2 = focus.clone();
    div()
        .id("canvas-doc")
        .debug_selector(|| "canvas-doc".into())
        .size_full()
        .px(u(DOC_GUTTER))
        .flex()
        .justify_center()
        .overflow_y_scroll()
        .track_focus(&focus)
        .cursor_text()
        .on_click(move |_, w, cx| f2.focus(w, cx))
        .on_key_down(move |e: &KeyDownEvent, w, cx| {
            let key = e.keystroke.key.clone();
            let typed = e.keystroke.key_char.clone();
            if e.keystroke.modifiers.control || e.keystroke.modifiers.platform {
                return;
            }
            update(&st2, w, cx, |s| s.tail.key(&key, typed.as_deref()));
            cx.stop_propagation();
        })
        .child(col)
}

#[cfg(test)]
mod tests {
    use super::Tail;

    #[test]
    fn typing_replaces_the_selection_then_appends() {
        let mut t = Tail::new();
        assert!(t.selected);
        t.key("b", Some("B"));
        assert_eq!(t.text, "B");
        assert!(!t.selected);
        t.key("u", Some("u"));
        t.key("backspace", None);
        assert_eq!(t.text, "B");
        t.key("enter", None);
        t.key("f1", None);
        assert_eq!(t.text, "B");
        let mut t = Tail::new();
        t.key("backspace", None);
        assert_eq!(t.text, "", "Backspace clears a selection");
    }
}
