//! Settings, Appearance (Good Company BRAND.md 18): how the app looks on this device and how much it shows at a time.
//! The theme tiles, Look (signal, text size, code font), Sidebar (rows per section, bigger Pilot rows, two-line coding
//! threads, Pilot faces), Threads (steps of a run, motion) and Diffs. Each choice is saved on this device and read by the shell and the
//! chat every frame, so a change shows at once.

use std::cell::Cell;

use gpui::{div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use nova_kit::controls::{Segmented, Toggle};
use nova_kit::{u, ActiveTheme};

use super::state::{persist, ui};
use super::ui::{app_switch, column, gap, line, open_section};

/// Where a run's steps start open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Steps {
    /// Closed everywhere: the one working line, opened by a press (Max, DECISIONS: "'Worked for Xs' collapsed").
    #[default]
    Closed,
    /// Closed in chats so you do not have to watch; open in coding threads.
    OpenInCode,
    /// Open everywhere.
    AlwaysOpen,
}

impl Steps {
    pub const ALL: [Steps; 3] = [Steps::Closed, Steps::OpenInCode, Steps::AlwaysOpen];
    pub const WORDS: [&'static str; 3] = ["Closed", "Open in code", "Always open"];

    pub fn parse(s: &str) -> Steps {
        Self::WORDS.iter().position(|w| w.eq_ignore_ascii_case(s)).map(|i| Self::ALL[i]).unwrap_or_default()
    }

    /// Whether a run's steps start open in a thread that is (`coding`) or is not a coding thread.
    pub fn open(self, coding: bool) -> bool {
        match self {
            Steps::Closed => false,
            Steps::OpenInCode => coding,
            Steps::AlwaysOpen => true,
        }
    }
}

/// Whether the four motions play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Motion {
    /// Follows the system's reduce-motion setting.
    #[default]
    System,
    On,
    Off,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::System, Motion::On, Motion::Off];
    pub const WORDS: [&'static str; 3] = ["System", "On", "Off"];

    pub fn parse(s: &str) -> Motion {
        Self::WORDS.iter().position(|w| w.eq_ignore_ascii_case(s)).map(|i| Self::ALL[i]).unwrap_or_default()
    }

    /// Whether motion is reduced, given what the system asks for.
    pub fn reduced(self, system_reduces: bool) -> bool {
        match self {
            Motion::System => system_reduces,
            Motion::On => false,
            Motion::Off => true,
        }
    }
}

pub const STEPS_KEY: &str = "settings.steps";
pub const MOTION_KEY: &str = "settings.motion";
pub const TWO_LINE_KEY: &str = "settings.two_line_threads";

thread_local! {
    /// The steps choice the chat reads while it draws: set once a frame by the shell, never read from disk per row.
    static STEPS: Cell<Steps> = const { Cell::new(Steps::Closed) };
}

/// The saved steps choice.
pub fn steps_saved() -> Steps {
    crate::pages::foundations::settings::get(STEPS_KEY).map(|s| Steps::parse(&s)).unwrap_or_default()
}

/// The saved motion choice.
pub fn motion_saved() -> Motion {
    crate::pages::foundations::settings::get(MOTION_KEY).map(|s| Motion::parse(&s)).unwrap_or_default()
}

/// Whether a coding thread's sidebar row is two lines (title, then branch and state). On until the person turns it off.
pub fn two_line_saved() -> bool {
    crate::pages::foundations::settings::flag(TWO_LINE_KEY, true)
}

/// Sets the steps choice the chat draws with this frame.
pub fn set_steps(s: Steps) {
    STEPS.with(|c| c.set(s));
}

/// Whether a run's steps start open in this kind of thread, by the person's choice.
pub fn steps_open(coding: bool) -> bool {
    STEPS.with(Cell::get).open(coding)
}

fn steps_ctl() -> Segmented {
    let at = Steps::ALL.iter().position(|s| *s == steps_saved()).unwrap_or(0);
    Segmented::view("steps-of-a-run", Steps::WORDS, at).on_change(|i, w, _| {
        persist(STEPS_KEY, Steps::WORDS[i.min(2)]);
        set_steps(Steps::ALL[i.min(2)]);
        w.refresh();
    })
}

/// Where a coding thread's run details stand (Max, Nov 29 18:24: "allow people to choose B... make it in settings").
fn run_details_ctl() -> Segmented {
    use crate::chat::obs::{placement, set_placement, settings_staged, Placement};
    let shown = settings_staged().map(|s| s.placement).unwrap_or_else(placement);
    let at = Placement::ALL.iter().position(|p| *p == shown).unwrap_or(0);
    Segmented::view("run-details", Placement::WORDS, at).on_change(|i, w, _| {
        set_placement(Placement::ALL[i.min(1)]);
        w.refresh();
    })
}

fn motion_ctl() -> Segmented {
    let at = Motion::ALL.iter().position(|m| *m == motion_saved()).unwrap_or(0);
    Segmented::view("motion", Motion::WORDS, at).glide(64.).on_change(|i, w, cx| {
        let m = Motion::ALL[i.min(2)];
        persist(MOTION_KEY, Motion::WORDS[i.min(2)]);
        cx.set_reduce_motion(m.reduced(nova_kit::motion::os_reduce_motion()));
        w.refresh();
    })
}

/// "Bigger Pilot rows" is the compact sidebar turned around: on draws the face, the name and its last line.
fn bigger_pilots(cx: &mut App) -> Toggle {
    let big = !ui(cx).store.get(super::data::MAIN, "compact_sidebar").on();
    Toggle::new(ElementId::Name("sw-bigger-pilot-rows".into()), big).on_change(|on, w, cx| super::state::set_app("compact_sidebar", super::data::Val::On(!on), w, cx))
}

fn two_line_ctl() -> Toggle {
    Toggle::new(ElementId::Name("sw-two-line-threads".into()), two_line_saved()).on_change(|on, w, _| {
        persist(TWO_LINE_KEY, if on { "true" } else { "false" });
        nova_shell::sidebar::set_two_line_threads(on);
        w.refresh();
    })
}

/// The layout tiles' corner, border and the miniature's metrics: the theme tiles' (`general::theme_tiles`).
const DIFF_TILE_R: f32 = 12.0;
const DIFF_BAR: f32 = 5.0;
const DIFF_ROW: f32 = 11.0;
const DIFF_PAD: f32 = 14.0;
const DIFF_LINE_INSET: f32 = 6.0;

/// One diff in miniature in the theme's own diff tokens: removed and added rows one under the other (Unified), or old
/// beside new (Split).
fn diff_face(split: bool, cx: &App) -> Div {
    use gpui::relative;
    let t = cx.theme().clone();
    let s = crate::pages::surfaces::tokens(cx);
    let line = |share: f32, row: Option<(gpui::Hsla, gpui::Hsla)>| {
        let d = div().h(u(DIFF_ROW)).w_full().flex().items_center().px(u(DIFF_LINE_INSET));
        let d = match row {
            Some((bg, bar)) => d.bg(bg).border_l(u(2.)).border_color(bar),
            None => d,
        };
        d.child(div().h(u(DIFF_BAR)).w(relative(share)).rounded(u(DIFF_BAR / 2.)).bg(t.text3.opacity(0.6)))
    };
    let (del, add) = (Some((s.del_row, s.del_bar)), Some((s.add_row, s.add_bar)));
    let column = |rows: Vec<Div>| div().flex_1().min_w_0().flex().flex_col().gap(u(2.)).children(rows);
    let body = if split {
        div()
            .size_full()
            .flex()
            .gap(u(6.))
            .child(column(vec![line(0.6, None), line(0.75, del), line(0.5, del), line(0.65, None), line(0.4, None)]))
            .child(div().w(u(1.)).h_full().bg(s.hunk))
            .child(column(vec![line(0.6, None), line(0.8, add), line(0.55, add), line(0.65, None), line(0.4, None)]))
    } else {
        div().size_full().child(column(vec![line(0.45, None), line(0.6, del), line(0.7, add), line(0.55, add), line(0.35, None)]))
    };
    div().size_full().bg(s.pane).pt(u(DIFF_PAD)).px(u(DIFF_PAD)).child(body)
}

/// Layout as two tiles, shown the way the theme tiles are: each a diff drawn in that layout, the picked one in a thin
/// ink ring.
fn diff_tiles(split: bool, window: &mut Window, cx: &mut App) -> Div {
    use gpui::prelude::FluentBuilder;
    use gpui::StatefulInteractiveElement;
    use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
    use nova_kit::typeface::{label, Role};
    let t = cx.theme().clone();
    let mut tiles = div().debug_selector(|| "diff-layout-row".into()).w_full().flex().gap(u(super::general::THEME_TILE_GAP));
    for (i, (word, is_split)) in [("Unified", false), ("Split", true)].into_iter().enumerate() {
        let picked = is_split == split;
        let sel: gpui::SharedString = format!("diff-layout-{i}").into();
        let hs = hover_state(ElementId::Name(sel.clone()), window, cx);
        let h = hover_mix(&hs, window, cx);
        let card = div()
            .id(ElementId::Name(sel.clone()))
            .debug_selector({ let sel = sel.clone(); move || sel.to_string() })
            .cursor_pointer()
            .w_full()
            .h(u(super::general::THEME_TILE_H))
            .rounded(u(DIFF_TILE_R))
            .border(u(1.))
            .border_color(if picked { t.text1 } else { mix(t.border_card, t.border_strong, h) })
            .on_hover(fade_listener(hs))
            .map(|d| nova_kit::controls::focus::KeyRing::new(&ElementId::Name(sel.clone()), None, window, cx).on(d, DIFF_TILE_R, u(2.), &t))
            .on_click(move |_, w, _| {
                crate::pages::surfaces::diff_view::save(with_diff(|d| d.split = is_split));
                w.refresh();
            })
            .child(div().size_full().rounded(u(super::general::SK_FACE_R)).overflow_hidden().child(diff_face(is_split, cx)));
        let word = label(word, Role::SECONDARY, if picked { t.text1 } else { t.text2 });
        tiles = tiles.child(div().flex_1().min_w_0().flex().flex_col().items_center().gap(u(nova_kit::units::sp_3)).child(card).child(word));
    }
    tiles
}

/// The Diffs card (Max, Nov 22): how a changed file's lines read, saved on this device and drawn on the next frame.
/// The layout leads as two preview tiles; the card holds the rest.
fn diffs(window: &mut Window, cx: &mut App) -> Div {
    use crate::pages::surfaces::diff_view::{save, saved};
    let st = saved();
    let wrap = Toggle::new(ElementId::Name("sw-diff-wrap".into()), st.wrap).on_change(|on, w, _| {
        save(with_diff(|d| d.wrap = on));
        w.refresh();
    });
    let words = Toggle::new(ElementId::Name("sw-diff-words".into()), st.words).on_change(|on, w, _| {
        save(with_diff(|d| d.words = on));
        w.refresh();
    });
    let height = Segmented::view("diff-line-height", ["Comfortable", "Compact"], usize::from(st.compact)).on_change(|i, w, _| {
        save(with_diff(|d| d.compact = i == 1));
        w.refresh();
    });
    let card = open_section("Diffs", None, cx)
        .debug_selector(|| "diffs".into())
        .child(div().pb(u(nova_kit::units::sp_4)).child(diff_tiles(st.split, window, cx)))
        .child(line("diff-wrap", "Wrap long lines", wrap, false).flush())
        .child(line("diff-words", "Mark changed words", words, false).flush())
        .child(line("diff-line-height-row", "Line height", height, true).flush());
    card
}

/// The saved diff choice with one part changed.
fn with_diff(f: impl FnOnce(&mut crate::pages::surfaces::diff_view::DiffStyle)) -> crate::pages::surfaces::diff_view::DiffStyle {
    let mut d = crate::pages::surfaces::diff_view::saved();
    f(&mut d);
    d
}

pub fn page(window: &mut Window, cx: &mut App) -> Div {
    // A scene's look at the run details row, near the page's end.
    if crate::chat::obs::settings_staged().is_some_and(|s| s.scrolled) {
        super::scroll(cx).scroll_to_bottom();
    }
    // Nov 23 (Max's review, after Reason's Overview): the three theme tiles across the column, then one Look group (the
    // signal, text size and code font), the sidebar's density, threads and diffs. No row explains itself in grey.
    let look = open_section("Look", None, cx)
        .child(line("accent-row", "Signal", super::general::accent_ctl(window, cx), false).flush())
        .child(line("text-size", "Text size", super::general::text_size(cx), false).flush());
    let look = super::code_font::rows_into(look, cx);
    let sidebar = open_section("Sidebar", None, cx)
        .child(line("rows-per-section", "Rows per section", super::general::rows_ctl(cx), false).flush())
        .child(line("bigger-pilot-rows", "Bigger Pilot rows", bigger_pilots(cx), false).flush())
        .child(line("two-line-threads", "Two-line threads", two_line_ctl(), false).flush())
        .child(line("marks", "Pilot faces in the sidebar", app_switch("show_marks", cx), true).flush());
    let threads = open_section("Threads", None, cx)
        .child(line("steps-of-a-run", "Steps of a run", steps_ctl(), false).flush())
        .child(line("run-details-row", "Run details", run_details_ctl(), false).flush())
        .child(line("motion-row", "Motion", motion_ctl(), true).flush());
    column("Appearance", None, cx)
        .child(super::ui::lead(super::general::theme_tiles(window, cx)))
        .child(gap(super::ui::CARD_GAP, look))
        .child(gap(super::ui::CARD_GAP, sidebar))
        .child(gap(super::ui::CARD_GAP, threads))
        .child(gap(super::ui::CARD_GAP, diffs(window, cx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contract change (Max, DECISIONS, Coding thread: "'Worked for Xs' collapsed"; BRAND "Four surfaces" agrees, and
    /// the open default came in f0e09f4f1 with no owner words behind it): a run starts closed in every thread, a coding
    /// thread's too, until the person chooses Open in code or Always open.
    #[test]
    fn steps_open_where_the_person_chose() {
        assert_eq!(Steps::default(), Steps::Closed, "closed by default, a coding thread too");
        assert!(!std::thread::spawn(|| steps_open(true)).join().unwrap(), "a frame with no choice set draws a coding thread's steps closed");
        assert_eq!((Steps::Closed.open(false), Steps::Closed.open(true)), (false, false));
        assert_eq!((Steps::OpenInCode.open(false), Steps::OpenInCode.open(true)), (false, true));
        assert_eq!((Steps::AlwaysOpen.open(false), Steps::AlwaysOpen.open(true)), (true, true));
        for (w, s) in Steps::WORDS.iter().zip(Steps::ALL) {
            assert_eq!(Steps::parse(w), s, "{w} reads back");
        }
        assert_eq!(Steps::parse("nonsense"), Steps::Closed, "an unknown word is the default");
    }

    #[test]
    fn motion_follows_the_system_unless_the_person_chose() {
        assert_eq!(Motion::default(), Motion::System);
        assert_eq!((Motion::System.reduced(false), Motion::System.reduced(true)), (false, true));
        assert_eq!((Motion::On.reduced(false), Motion::On.reduced(true)), (false, false), "On plays even when the system asks for less");
        assert_eq!((Motion::Off.reduced(false), Motion::Off.reduced(true)), (true, true), "Off holds everything still");
        for (w, m) in Motion::WORDS.iter().zip(Motion::ALL) {
            assert_eq!(Motion::parse(w), m, "{w} reads back");
        }
    }

    #[test]
    fn the_frame_choice_is_what_the_chat_reads() {
        set_steps(Steps::AlwaysOpen);
        assert!(steps_open(false));
        set_steps(Steps::Closed);
        assert!(!steps_open(true));
        set_steps(Steps::OpenInCode);
        assert!(steps_open(true) && !steps_open(false));
    }
}
