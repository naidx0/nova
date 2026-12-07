//! The live shell in the Terminal tab (feature `terminal`): started when the person's tab opens (on the sample, on a
//! click), painted from the terminal's screen as text runs, fed by the keyboard, redrawn when the shell writes (no
//! timer while it is quiet), and dropped (the shell with it) when the page goes away.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{canvas, div, px, AnyElement, App, Bounds, Entity, Font, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Styled, StyledText, TextRun, Window};
use nova_kit::typeface::MONO;
use nova_kit::units::{sp_4, sp_6};
use nova_kit::{u, ActiveTheme};
use nova_surfaces::terminal::{key_bytes, Session};

use super::data::Block;
use super::{tokens, DiskWorkspace, PaneState, Workspace};

/// The block cursor: a line without 2 above and below.
const CURSOR_H: f32 = LINE - 4.0;

/// What the pane says under a shell that has ended (`exit`, or the shell died), and its one way on.
pub const ENDED: &str = "The shell ended.";
pub const AGAIN: &str = "Start again";

/// Drops the ended shell; the tab starts a fresh one on its next draw (`terminal::view`), or on the sample's click.
pub fn restart(st: &Entity<PaneState>, cx: &mut App) {
    st.update(cx, |s, cx| {
        s.live = None;
        cx.notify();
    });
}

pub struct Live {
    pub session: Session,
}

/// Code 13/20 (BRAND 5).
const LINE: f32 = 20.0;
const SIZE: f32 = 13.0;

fn font() -> Font {
    Font { family: MONO.into(), features: Default::default(), fallbacks: None, weight: FontWeight::NORMAL, style: gpui::FontStyle::Normal }
}

fn cell_width(window: &Window) -> Pixels {
    let ts = window.text_system();
    let id = ts.resolve_font(&font());
    ts.advance(id, u(SIZE), 'm').map(|s| s.width).unwrap_or(u(SIZE * 0.6))
}

/// Starts the shell in `cwd`, else the person's home folder (once, on the first tab).
pub fn start(st: &Entity<PaneState>, cwd: Option<std::path::PathBuf>, window: &mut Window, cx: &mut App) {
    if st.read(cx).term_tab != 0 || st.read(cx).live.is_some() {
        return;
    }
    let cwd = cwd.or_else(start_dir).or_else(|| DiskWorkspace::fixture().abs(""));
    let session = match Session::spawn(cwd, 100, 30) {
        Ok(s) => s,
        Err(e) => {
            st.update(cx, |s, cx| {
                s.ran.push(Block { command: "shell".into(), ok: false, secs: 0, output: vec![(None, format!("Could not start a shell: {e}").into())] });
                cx.notify();
            });
            return;
        }
    };
    let changed = session.changed();
    st.update(cx, |s, cx| {
        s.live = Some(Rc::new(RefCell::new(Live { session })));
        cx.notify();
    });
    let weak = st.downgrade();
    window
        .spawn(cx, async move |cx| {
            let mut changed = Some(changed);
            while let Some(c) = changed.take() {
                c.await;
                changed = cx
                    .update(|_, cx| {
                        let st = weak.upgrade()?;
                        let live = st.read(cx).live.clone()?;
                        let l = live.borrow();
                        // The pane's state is keyed to the view that draws it: notifying it redraws that view, not
                        // the window (a refresh at 60 Hz rebuilt the open chat and every other cached view).
                        if l.session.take_dirty() {
                            st.update(cx, |_, cx| cx.notify());
                        }
                        Some(l.session.changed())
                    })
                    .ok()
                    .flatten();
                // At most 60 frames a second while output streams.
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
        })
        .detach();
}

/// Sends typed text to the shell; false when no shell runs (the fixture prompt takes it).
pub fn text(st: &Entity<PaneState>, text: &str, cx: &mut App) -> bool {
    let Some(live) = st.read(cx).live.clone() else { return false };
    live.borrow().session.write(text.as_bytes().to_vec());
    true
}

/// Where the shell starts: the person's home folder (never the build machine's source tree).
fn start_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into).filter(|p: &std::path::PathBuf| p.is_dir())
}

/// Sends a key to the shell; false when no shell runs (the fixture prompt takes it).
pub fn key(st: &Entity<PaneState>, e: &KeyDownEvent, cx: &mut App) -> bool {
    let Some(live) = st.read(cx).live.clone() else { return false };
    let m = &e.keystroke.modifiers;
    if m.platform {
        return false;
    }
    if let Some(bytes) = key_bytes(&e.keystroke.key, e.keystroke.key_char.as_deref(), m.control, m.alt) {
        live.borrow().session.write(bytes);
    }
    true
}

/// The live screen under the tabs, or None before the shell starts.
pub fn screen(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let live = st.read(cx).live.clone()?;
    let s = tokens(cx);
    let l = live.borrow();
    let screen = l.session.screen();
    let cw = cell_width(window);
    let mut col = div().flex().flex_col();
    for (i, runs) in screen.lines.iter().enumerate() {
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let text_runs: Vec<TextRun> = runs
            .iter()
            .map(|r| TextRun {
                len: r.text.len(),
                font: Font { weight: if r.bold { FontWeight::BOLD } else { FontWeight::NORMAL }, ..font() },
                color: r.fg,
                background_color: None,
                underline: None,
                strikethrough: None,
                font_size: None,
            })
            .collect();
        let mut line = div().relative().h(u(LINE)).text_size(u(SIZE)).line_height(u(LINE)).font_family(MONO).whitespace_nowrap();
        if !text.is_empty() {
            line = line.child(StyledText::new(text).with_runs(text_runs));
        }
        if i == screen.cursor.0 && !screen.exited {
            line = line.child(div().absolute().top(u(2.)).left(cw * screen.cursor.1 as f32).w(cw).h(u(CURSOR_H)).bg(s.term_text.opacity(0.85)));
        }
        col = col.child(line);
    }
    let ended = screen.exited;
    drop(l);
    if ended {
        // A dead screen with no cursor reads as a hang: say it ended and offer the one thing to do.
        let t = cx.theme().clone();
        let st = st.clone();
        col = col.child(
            div()
                .debug_selector(|| "term-ended".into())
                .mt(u(sp_4))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(nova_kit::typeface::label(ENDED, nova_kit::typeface::Role::META, t.text3))
                .child(div().debug_selector(|| "term-again".into()).child(nova_kit::controls::Button::secondary("term-again", AGAIN).on_click(move |_, w, cx| {
                    restart(&st, cx);
                    w.refresh();
                }))),
        );
    }
    let resize = live.clone();
    Some(
        div()
            .debug_selector(|| "term-live".into())
            .absolute()
            .left_0()
            .right_0()
            .top(u(40.))
            .bottom_0()
            .px(u(sp_6))
            .pt(u(sp_4))
            .overflow_hidden()
            .min_h(px(0.))
            // The shell's size follows the area's: whole cells inside its padding.
            .child(
                canvas(
                    move |b: Bounds<Pixels>, _, _| {
                        let cols = ((b.size.width - u(24.)) / cw).floor() as usize;
                        let rows = ((b.size.height - u(16.)) / u(LINE)).floor() as usize;
                        resize.borrow_mut().session.resize(cols, rows);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            )
            .child(col)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;

    /// A shell that has ended is dropped by Start again, so the tab can start a fresh one (run with
    /// `--features terminal`: this module is only built with the live shell).
    #[gpui::test]
    fn an_ended_shell_is_dropped_by_start_again(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let session = Session::spawn(None, 80, 24).expect("spawn the shell");
        session.write(b"exit\r".to_vec());
        let start = std::time::Instant::now();
        while !session.exited() {
            assert!(start.elapsed() < Duration::from_secs(60), "the shell did not end on exit");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(session.screen().exited, "the screen says the shell ended, which is what draws the line");
        let st = cx.new(|_| PaneState::with(None, false));
        st.update(cx, |s, _| s.live = Some(Rc::new(RefCell::new(Live { session }))));
        cx.update(|cx| restart(&st, cx));
        assert!(st.read_with(cx, |s, _| s.live.is_none()), "the ended shell is gone");
    }
}
