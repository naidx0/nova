//! COMPONENTS G "Terminal surface" (215): dark in both themes. Session tabs, the device, command
//! blocks with a status dot, duration and output, and the prompt with a block cursor at the
//! bottom. The prompt takes typing; Enter records the command as a new block (a live shell
//! session plugs in behind the same blocks).

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::icons::icon;
use nova_kit::typeface::label;
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_1, sp_4, sp_5, sp_6, sp_7, sp_8};

use super::data::{self, Block};
use super::widgets::{crow, hover_box, MONO13, TEXT14};
use super::{tokens, update, PaneState};

/// The terminal tab strip and its tabs.
const TAB_STRIP_H: f32 = 29.0;
/// A command block head row.
const BLOCK_HEAD_H: f32 = 35.0;
/// A command block status line.
const BLOCK_STATUS_H: f32 = 21.0;
/// The prompt field at the bottom of the terminal.
const PROMPT_H: f32 = 43.0;
/// The prompt caret.
const CARET_H: f32 = 15.0;

/// Applies one key to the prompt line: text appends, Backspace deletes, Enter runs.
pub fn key(s: &mut PaneState, key: &str, typed: Option<&str>) {
    match key {
        "backspace" => {
            s.input.pop();
        }
        "enter" => {
            let cmd = std::mem::take(&mut s.input);
            if !cmd.trim().is_empty() {
                // No session is attached in this build: the block records the command honestly.
                s.ran.push(Block { command: cmd.trim().to_string().into(), ok: false, secs: 0, output: vec![(None, "No shell attached to this tab".into())] });
            }
        }
        _ => {
            if let Some(t) = typed.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
                s.input.push_str(t);
            }
        }
    }
}

// The empty terminal's content top.
const TOP: f32 = 53.8;
pub fn view(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let (tab, input, ran, focus, sample, folder) = {
        let p = st.read(cx);
        (p.term_tab, p.input.clone(), p.ran.clone(), p.focus.clone(), p.sample, p.real.as_ref().and_then(|r| r.folder.clone()))
    };
    let focus = focus.unwrap_or_else(|| cx.focus_handle());
    // The person's terminal starts its shell as the tab opens, in the thread's folder (once: a failure stays shown).
    #[cfg(feature = "terminal")]
    if !sample && tab == 0 && st.read(cx).live.is_none() && ran.is_empty() {
        let (st, cwd) = (st.clone(), folder.clone());
        window.defer(cx, move |w, cx| super::terminal_live::start(&st, cwd, w, cx));
    }
    let names: Vec<&str> = if sample { data::terminal_tabs().to_vec() } else { vec![data::shell_label()] };
    // Tabs: chips 29 tall from x 12; the device and "+" on the right.
    let mut tabs = div().absolute().left(u(12.)).top(u(5.5)).h(u(TAB_STRIP_H)).flex().items_center().gap(u(4.));
    for (i, name) in names.iter().enumerate() {
        let on = i == tab;
        let st2 = st.clone();
        tabs = tabs.child(
            hover_box(ElementId::Name(format!("term-tab-{i}").into()), s.term_tab, window, cx)
                .h(u(TAB_STRIP_H))
                .px(u(sp_5))
                .flex()
                .items_center()
                .rounded(u(nova_kit::units::radius::BUTTON))
                .when(on, |d| d.bg(s.term_tab))
                .on_click(move |_, w, cx| update(&st2, w, cx, |p| p.term_tab = i))
                .child(label(name.to_string(), TEXT14, if on { s.term_text } else { s.term_dim })),
        );
    }
    let device = div()
        .absolute()
        .right(u(12.))
        .top(u(5.5))
        .h(u(TAB_STRIP_H))
        .flex()
        .items_center()
        .child(icon("laptop", 14., s.term_dim))
        .child(label(if sample { "Mac mini" } else { nova_kit::platform::this_device() }, TEXT14, s.term_dim).ml(u(8.)))
        .child(div().ml(u(sp_6)).child(icon("plus", 14., s.term_dim)));
    let mut blocks = div().flex().flex_col().gap(u(sp_6)).px(u(sp_8)).pt(u(TOP));
    let all: Vec<Block> = match tab {
        0 if sample => data::terminal_blocks().into_iter().chain(ran).collect(),
        0 => ran,
        _ => Vec::new(),
    };
    for (i, b) in all.iter().enumerate() {
        let mut card = div()
            .relative()
            .w_full()
            .rounded(u(nova_kit::units::radius::CARD))
            .bg(s.term_block)
            .pb(u(if b.output.is_empty() { 0. } else { sp_7 }))
            .child(
                div()
                    .relative()
                    .h(u(BLOCK_HEAD_H))
                    .child(crow(14.5, 17.5, 20.).child(div().size(u(6.)).rounded_full().bg(if b.ok { t.ok_dot } else { t.bad })))
                    .child(crow(29.5, 17.5, 20.).child(label(b.command.clone(), MONO13, s.term_text)))
                    .when(b.secs > 0, |d| {
                        d.child(div().absolute().right(u(13.)).top_0().h(u(BLOCK_HEAD_H)).flex().items_center().child(label(format!("{}s", b.secs), TEXT14, s.term_dim)))
                    }),
            );
        for (ok, line) in &b.output {
            let mark: AnyElement = match ok {
                // Quiet marks (owner, Nov 5): the thin 12 px check and cross, muted, not text glyphs.
                Some(true) => nova_kit::icons::icon("check", 12., s.term_dim).into_any_element(),
                Some(false) => nova_kit::icons::icon("x", 12., t.bad_text).into_any_element(),
                None => div().into_any_element(),
            };
            card = card.child(
                div()
                    .h(u(BLOCK_STATUS_H))
                    .flex()
                    .items_center()
                    .child(div().w(u(45.)).flex().justify_end().pr(u(sp_5)).child(mark))
                    .child(label(line.clone(), MONO13, s.term_out)),
            );
        }
        blocks = blocks.child(card.id(ElementId::Name(format!("term-block-{i}").into())).debug_selector(move || format!("term-block-{i}")));
    }
    let focused = focus.is_focused(window);
    #[cfg(feature = "terminal")]
    let live_screen = super::terminal_live::screen(st, window, cx);
    #[cfg(not(feature = "terminal"))]
    let live_screen: Option<AnyElement> = None;
    let prompt = div()
        .absolute()
        .left(u(16.))
        .right(u(16.))
        .bottom(u(14.5))
        .h(u(PROMPT_H))
        .rounded(u(nova_kit::units::radius::INPUT))
        .border(u(1.))
        .border_color(s.term_line)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .child(label(if sample { "~/site".to_string() } else { folder.as_deref().and_then(|f| f.file_name()).map_or("~".into(), |n| n.to_string_lossy().into_owned()) }, MONO13, s.term_dim))
        .child(label(input.clone(), MONO13, s.term_text).ml(u(8.)))
        .child(div().ml(u(if input.is_empty() { sp_4 } else { sp_1 })).w(u(8.)).h(u(CARET_H)).bg(if focused || input.is_empty() { s.term_text } else { s.term_dim }));
    let st3 = st.clone();
    let f2 = focus.clone();
    div()
        .id("terminal")
        .debug_selector(|| "terminal".into())
        .relative()
        .size_full()
        .bg(s.term_bg)
        .track_focus(&focus)
        .cursor_text()
        .on_click({
            let st4 = st.clone();
            move |_, w, cx| {
                f2.focus(w, cx);
                #[cfg(feature = "terminal")]
                super::terminal_live::start(&st4, folder.clone(), w, cx);
                let _ = (&st4, &folder);
            }
        })
        // Printable keys, IME commits and Unicode input arrive as text through the sink; the key
        // handler takes named keys and chords.
        .child(nova_kit::controls::text_sink::text_sink(focus.clone(), {
            let st5 = st.clone();
            std::rc::Rc::new(move |text: &str, w: &mut Window, cx: &mut App| {
                #[cfg(feature = "terminal")]
                if super::terminal_live::text(&st5, text, cx) {
                    return;
                }
                let text = text.to_string();
                update(&st5, w, cx, |s| s.input.push_str(&text));
            })
        }))
        .on_key_down(move |e: &KeyDownEvent, w, cx| {
            if nova_kit::controls::text_sink::is_typing(e) {
                return;
            }
            #[cfg(feature = "terminal")]
            if super::terminal_live::key(&st3, e, cx) {
                cx.stop_propagation();
                return;
            }
            if e.keystroke.modifiers.control || e.keystroke.modifiers.platform {
                return;
            }
            let k = e.keystroke.key.clone();
            let typed = e.keystroke.key_char.clone();
            update(&st3, w, cx, |s| key(s, &k, typed.as_deref()));
            cx.stop_propagation();
        })
        .child(tabs)
        .child(device)
        .map(|d| match live_screen {
            // A running shell takes the tab's whole body.
            Some(screen) => d.child(screen),
            None => d
                .child(div().id("term-scroll").absolute().left_0().top_0().w_full().bottom(u(72.)).overflow_y_scroll().child(blocks))
                .child(prompt),
        })
        .min_h(px(0.))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_types_and_enter_records_a_block() {
        let mut s = PaneState::new(Some(super::super::Open::Terminal));
        for c in ["p", "w", "d"] {
            key(&mut s, c, Some(c));
        }
        key(&mut s, "backspace", None);
        key(&mut s, "d", Some("d"));
        assert_eq!(s.input, "pwd");
        key(&mut s, "enter", None);
        assert_eq!(s.input, "");
        assert_eq!(s.ran.len(), 1);
        assert_eq!(s.ran[0].command.as_ref(), "pwd");
        key(&mut s, "enter", None);
        assert_eq!(s.ran.len(), 1, "an empty line runs nothing");
    }
}
