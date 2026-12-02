//! A changed file's lines as the person chose to read them (Settings > Appearance > Diffs): unified or
//! split, long lines wrapped or not, the changed words marked inside a changed line, comfortable or compact rows. The
//! choices follow the code block and diff components of Vercel AI Elements (MIT); the look is ours (the 201 gutter,
//! mono 13, the surface tokens).

use std::cell::Cell;
use std::ops::Range;

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Hsla, InteractiveElement, ParentElement, Styled, Window};
use nova_kit::motion::{ease, Transition};
use nova_kit::typeface::label;
use nova_kit::u;

use super::data::Hunk;
use super::parse::LineKind;
use super::tokens::SurfaceTokens;
use super::widgets::{expand_tabs, MONO13};

pub const SPLIT_KEY: &str = "settings.diff_split";
pub const WRAP_KEY: &str = "settings.diff_wrap";
pub const WORDS_KEY: &str = "settings.diff_words";
pub const COMPACT_KEY: &str = "settings.diff_compact";

/// A row's height: comfortable (201's 22) or compact.
pub const COMFORTABLE_H: f32 = 22.0;
pub const COMPACT_H: f32 = 18.0;
/// The changed-words mark: its corner and how strong its colour is over the row's.
const MARK_RADIUS: f32 = 2.0;
const MARK_ALPHA: f32 = 0.35;
/// The change bar at a changed row's left edge.
const BAR_W: f32 = 2.0;
/// The hairline between a split diff's two sides.
const SPLIT_RULE_W: f32 = 1.0;

/// How the diff is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffStyle {
    /// Old on the left, new on the right; else one column.
    pub split: bool,
    /// Long lines wrap; else they run on and are clipped.
    pub wrap: bool,
    /// Inside a changed line, the part that changed is marked.
    pub words: bool,
    /// Compact rows.
    pub compact: bool,
}

impl Default for DiffStyle {
    /// Unified, unwrapped, words marked, comfortable rows.
    fn default() -> Self {
        Self { split: false, wrap: false, words: true, compact: false }
    }
}

impl DiffStyle {
    pub fn row_h(self) -> f32 {
        if self.compact {
            COMPACT_H
        } else {
            COMFORTABLE_H
        }
    }
}

/// The least a changing layout shows while it fades in (it never goes fully blank).
const ENTER_FLOOR: f32 = 0.15;

/// A layout (split, wrap, compact) and the change that moved it there.
type Drawn = ((bool, bool, bool), Transition);

thread_local! {
    /// The layout (split, wrap, compact) last drawn and the change that moved it there.
    static LAYOUT: std::cell::RefCell<Option<Drawn>> = const { std::cell::RefCell::new(None) };
    /// A test's choice for this thread, over the saved one.
    static FORCED: Cell<Option<DiffStyle>> = const { Cell::new(None) };
}

/// The choice the diff draws with: a test's forced one, else what this device saved.
pub fn style() -> DiffStyle {
    FORCED.with(Cell::get).unwrap_or_else(saved)
}

/// The opacity the diff's lines draw at: a change of layout (unified or split, wrap, row height) fades the new layout
/// in over [`ease::PAGE`] instead of swapping in one frame (BRAND 19); the first draw and reduced motion are at rest.
pub fn entering(st: DiffStyle, window: &mut Window, cx: &App) -> f32 {
    let key = (st.split, st.wrap, st.compact);
    let p = LAYOUT.with(|l| {
        let mut l = l.borrow_mut();
        match l.as_ref() {
            None => *l = Some((key, Transition::done(ease::PAGE))),
            Some((k, _)) if *k != key => *l = Some((key, Transition::start(ease::PAGE))),
            _ => {}
        }
        l.as_ref().map_or(1.0, |(_, t)| t.tick(window, cx))
    });
    ENTER_FLOOR + (1.0 - ENTER_FLOOR) * p
}

/// What this device saved (each key its default until set).
pub fn saved() -> DiffStyle {
    let d = DiffStyle::default();
    let f = crate::pages::foundations::settings::flag;
    DiffStyle { split: f(SPLIT_KEY, d.split), wrap: f(WRAP_KEY, d.wrap), words: f(WORDS_KEY, d.words), compact: f(COMPACT_KEY, d.compact) }
}

/// Saves the choice on this device; the next frame draws with it.
pub fn save(s: DiffStyle) {
    let b = |on: bool| if on { "true" } else { "false" };
    for (k, on) in [(SPLIT_KEY, s.split), (WRAP_KEY, s.wrap), (WORDS_KEY, s.words), (COMPACT_KEY, s.compact)] {
        crate::pages::foundations::settings::set(k, b(on));
    }
}

/// Tests: draw with `s` on this thread (`None`: the saved choice again).
pub fn force_for_this_thread(s: Option<DiffStyle>) {
    FORCED.with(|c| c.set(s));
}

/// Each line's old and new number as git counts them: context has both, a removed line the old, an added line the new.
/// From the hunk header (`@@ -12,8 +12,21 @@`); a hunk without one counts both from its first gutter number.
pub fn numbered(h: &Hunk) -> Vec<(Option<usize>, Option<usize>)> {
    let start = |sign: char| h.header.split(' ').find_map(|w| w.strip_prefix(sign)).and_then(|w| w.split(',').next()?.parse::<usize>().ok());
    let (mut old, mut new) = match (start('-'), start('+')) {
        (Some(o), Some(n)) => (o, n),
        _ => {
            let first = h.nums.first().copied().unwrap_or(1);
            (first, first)
        }
    };
    h.lines
        .iter()
        .map(|l| match l.kind {
            LineKind::Ctx => {
                let r = (Some(old), Some(new));
                (old, new) = (old + 1, new + 1);
                r
            }
            LineKind::Del => {
                old += 1;
                (Some(old - 1), None)
            }
            LineKind::Add => {
                new += 1;
                (None, Some(new - 1))
            }
        })
        .collect()
}

/// A split diff's rows, as indexes into the hunk's lines (left: context and removed; right: context and added). A run
/// of removed lines sits beside the run of added lines after it, row by row; the longer run's rest faces a blank.
pub fn split_rows(h: &Hunk) -> Vec<(Option<usize>, Option<usize>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < h.lines.len() {
        match h.lines[i].kind {
            LineKind::Ctx => {
                out.push((Some(i), Some(i)));
                i += 1;
            }
            _ => {
                let dels: Vec<usize> = (i..h.lines.len()).take_while(|&j| h.lines[j].kind == LineKind::Del).collect();
                let from = i + dels.len();
                let adds: Vec<usize> = (from..h.lines.len()).take_while(|&j| h.lines[j].kind == LineKind::Add).collect();
                for k in 0..dels.len().max(adds.len()) {
                    out.push((dels.get(k).copied(), adds.get(k).copied()));
                }
                i = from + adds.len();
            }
        }
    }
    out
}

/// Each line's partner: a removed line and the added line beside it in [`split_rows`], each other's.
fn partners(h: &Hunk) -> Vec<Option<usize>> {
    let mut p = vec![None; h.lines.len()];
    for (l, r) in split_rows(h) {
        if let (Some(l), Some(r)) = (l, r) {
            if l != r {
                (p[l], p[r]) = (Some(r), Some(l));
            }
        }
    }
    p
}

/// The part of `a` and of `b` that differs: what is left once their common start and common end are taken off (byte
/// ranges on character boundaries).
pub fn changed_span(a: &str, b: &str) -> (Range<usize>, Range<usize>) {
    let pre: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let (ar, br) = (&a[pre..], &b[pre..]);
    let suf: usize = ar.chars().rev().zip(br.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    (pre..a.len() - suf, pre..b.len() - suf)
}

/// One line's text, its changed part marked when `mark` covers part (not all) of it.
fn text(t: &str, mark: Option<Range<usize>>, ink: Hsla, mark_bg: Hsla, wrap: bool) -> Div {
    let piece = |s: &str| {
        let l = label(s.to_string(), MONO13, ink);
        if wrap {
            l.whitespace_normal()
        } else {
            l.whitespace_nowrap()
        }
    };
    let d = div().flex().min_w_0().when(wrap, |d| d.flex_wrap());
    match mark {
        Some(r) if !r.is_empty() && r.len() < t.len() => d.child(piece(&t[..r.start])).child(div().bg(mark_bg).rounded(u(MARK_RADIUS)).child(piece(&t[r.clone()]))).child(piece(&t[r.end..])),
        _ => d.child(piece(t)),
    }
}

/// One row: its gutter number (numbers end at `num_right`), its text from `code_x`, its tint and change bar.
#[allow(clippy::too_many_arguments)] // one positional arg per part of the row, as `code_row`
fn row(num: Option<usize>, kind: Option<LineKind>, body: Option<Div>, st: DiffStyle, s: &SurfaceTokens, text3: Hsla, num_right: f32, code_x: f32) -> Div {
    let h = st.row_h();
    let (bg, bar, num_ink) = match kind {
        Some(LineKind::Add) => (Some(s.add_row), Some(s.add_bar), s.ok_diff),
        Some(LineKind::Del) => (Some(s.del_row), Some(s.del_bar), s.bad_diff),
        _ => (None, None, text3),
    };
    let r = div().relative().w_full().flex().items_start();
    let r = if st.wrap { r.min_h(u(h)) } else { r.h(u(h)).overflow_hidden() };
    r.child(div().flex_none().w(u(num_right)).h(u(h)).flex().items_center().justify_end().children(num.map(|n| label(n.to_string(), MONO13, num_ink))))
        .child(div().flex_1().min_w_0().pl(u(code_x - num_right)).min_h(u(h)).flex().items_center().children(body))
        .when_some(bg, |d, b| d.bg(b))
        .when_some(bar, |d, b| d.child(div().absolute().left_0().top_0().w(u(BAR_W)).h_full().bg(b)))
}

/// A hunk's lines as `st` asks, at most `room` of them. Selectors: `diff-lines:<unified|split>`, `diff-line-<i>` on
/// each drawn row (a split row is one row).
#[allow(clippy::too_many_arguments)]
pub fn lines(h: &Hunk, st: DiffStyle, room: usize, s: &SurfaceTokens, text1: Hsla, text3: Hsla, num_right: f32, code_x: f32) -> Div {
    let texts: Vec<String> = h.lines.iter().map(|l| expand_tabs(&l.text)).collect();
    let partner = partners(h);
    // The marked part of line `i`, against its partner, when words are marked.
    let mark = |i: usize| -> Option<Range<usize>> {
        let j = partner[i].filter(|_| st.words)?;
        let (a, b) = changed_span(&texts[i], &texts[j]);
        Some(if h.lines[i].kind == LineKind::Del { a } else { b })
    };
    let mark_bg = |k: LineKind| if k == LineKind::Add { s.add_bar.opacity(MARK_ALPHA) } else { s.del_bar.opacity(MARK_ALPHA) };
    let line_body = |i: usize| text(&texts[i], mark(i), text1, mark_bg(h.lines[i].kind), st.wrap);
    let mode = if st.split { "split" } else { "unified" };
    let mut out = div().flex().flex_col().w_full().debug_selector(move || format!("diff-lines:{mode}"));
    if !st.split {
        for (i, l) in h.lines.iter().enumerate().take(room) {
            let n = h.nums.get(i).copied();
            out = out.child(row(n, Some(l.kind), Some(line_body(i)), st, s, text3, num_right, code_x).debug_selector(move || format!("diff-line-{i}")));
        }
        return out;
    }
    let nums = numbered(h);
    for (k, (l, r)) in split_rows(h).into_iter().enumerate().take(room) {
        let side = |at: Option<usize>, old: bool| -> Div {
            match at {
                Some(i) => {
                    let n = if old { nums[i].0 } else { nums[i].1 };
                    row(n, Some(h.lines[i].kind), Some(line_body(i)), st, s, text3, num_right, code_x)
                }
                None => row(None, None, None, st, s, text3, num_right, code_x),
            }
        };
        out = out.child(
            div()
                .debug_selector(move || format!("diff-line-{k}"))
                .flex()
                .w_full()
                .child(div().flex_1().min_w_0().debug_selector(move || format!("diff-left-{k}")).child(side(l, true)))
                .child(div().flex_none().w(u(SPLIT_RULE_W)).self_stretch().bg(s.hunk))
                .child(div().flex_1().min_w_0().debug_selector(move || format!("diff-right-{k}")).child(side(r, false))),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::surfaces::parse::DiffLine;

    fn hunk(header: &str, lines: &[(LineKind, &str)]) -> Hunk {
        Hunk { header: header.to_string().into(), nums: vec![0; lines.len()], lines: lines.iter().map(|(k, t)| DiffLine { kind: *k, text: t.to_string().into() }).collect() }
    }

    #[test]
    fn the_default_is_unified_unwrapped_words_marked_and_comfortable() {
        assert_eq!(DiffStyle::default(), DiffStyle { split: false, wrap: false, words: true, compact: false });
        assert_eq!((DiffStyle::default().row_h(), DiffStyle { compact: true, ..Default::default() }.row_h()), (COMFORTABLE_H, COMPACT_H));
    }

    #[test]
    fn lines_are_numbered_old_and_new_from_the_header() {
        use LineKind::*;
        let h = hunk("@@ -10,3 +20,4 @@ fn x", &[(Ctx, "a"), (Del, "b"), (Add, "B"), (Add, "C"), (Ctx, "d")]);
        assert_eq!(numbered(&h), [(Some(10), Some(20)), (Some(11), None), (None, Some(21)), (None, Some(22)), (Some(12), Some(23))]);
    }

    #[test]
    fn a_removed_run_sits_beside_the_added_run_after_it() {
        use LineKind::*;
        let h = hunk("@@ -1 +1 @@", &[(Ctx, "a"), (Del, "b"), (Del, "c"), (Add, "B"), (Ctx, "d"), (Add, "e")]);
        assert_eq!(split_rows(&h), [(Some(0), Some(0)), (Some(1), Some(3)), (Some(2), None), (Some(4), Some(4)), (None, Some(5))]);
        assert_eq!(partners(&h), [None, Some(3), None, Some(1), None, None], "only a facing pair marks words");
    }

    #[test]
    fn the_changed_span_is_what_the_common_ends_leave() {
        let (a, b) = changed_span("let x = 1;", "let x = 42;");
        assert_eq!((&"let x = 1;"[a], &"let x = 42;"[b]), ("1", "42"));
        let (a, b) = changed_span("caf\u{e9} au lait", "caf\u{e9} noir");
        assert_eq!((&"caf\u{e9} au lait"[a], &"caf\u{e9} noir"[b]), ("au lait", "noir"), "on character boundaries");
        let (a, b) = changed_span("same", "same");
        assert!(a.is_empty() && b.is_empty(), "nothing changed, nothing marked");
    }
}
