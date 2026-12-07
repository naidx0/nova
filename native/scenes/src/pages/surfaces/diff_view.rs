//! A changed file's lines as the person chose to read them (Settings > Appearance > Diffs): unified or
//! split, long lines wrapped or not, the changed words marked inside a changed line, comfortable or compact rows. The
//! choices follow the code block and diff components of Vercel AI Elements (MIT); the look is ours (the 201 gutter,
//! mono 13, the surface tokens).

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{div, list, px, AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement, SharedString, Styled, Window};
use nova_kit::motion::{ease, Transition};
use nova_kit::typeface::label;
use nova_kit::u;
use nova_kit::units::{sp_2, sp_8};

use super::data::{Change, Hunk};
use super::parse::LineKind;
use super::tokens::SurfaceTokens;
use super::widgets::{expand_tabs, MONO12, MONO13};

pub const SPLIT_KEY: &str = "settings.diff_split";
pub const WRAP_KEY: &str = "settings.diff_wrap";
pub const WORDS_KEY: &str = "settings.diff_words";
pub const COMPACT_KEY: &str = "settings.diff_compact";

/// A row's height: comfortable (201's 22) or compact.
pub const COMFORTABLE_H: f32 = 22.0;
pub const COMPACT_H: f32 = 18.0;
/// A hunk header row.
const HUNK_HEAD_H: f32 = 26.0;
/// The "more lines" row at the end of a long diff.
const MORE_LINES_H: f32 = 32.0;
/// The rows one file's diff draws.
pub const MAX_DIFF_ROWS: usize = 3000;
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
    #[cfg(test)]
    SPANS.with(|c| c.set(c.get() + 1));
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
    #[cfg(test)]
    ROWS.with(|c| c.set(c.get() + 1));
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

/// One side of a prepared row: its gutter number, its kind, its text with tabs expanded, the changed part marked.
struct Side {
    num: Option<usize>,
    kind: LineKind,
    text: SharedString,
    mark: Option<Range<usize>>,
}

/// One row of the diff's list, worked out once per diff and style (tabs, numbers, the changed words).
enum Item {
    /// A hunk's header, and the pad above its first line (the first header also carries the diff's top pad).
    Head { header: SharedString, first: bool },
    /// Unified: line `i` of its hunk.
    Line { i: usize, side: Side },
    /// Split: row `k` of its hunk, old beside new.
    Pair { k: usize, left: Option<Side>, right: Option<Side> },
    /// Past [`MAX_DIFF_ROWS`]: how many lines are left.
    More(usize),
}

/// `c`'s rows as `st` lays them out (split or not, words marked or not), at most [`MAX_DIFF_ROWS`] lines.
fn prepare(c: &Change, st: DiffStyle) -> Vec<Item> {
    let mut out = Vec::new();
    let mut room = MAX_DIFF_ROWS;
    for (n, h) in c.hunks.iter().enumerate() {
        out.push(Item::Head { header: h.header.clone(), first: n == 0 });
        let texts: Vec<SharedString> = h.lines.iter().map(|l| expand_tabs(&l.text).into()).collect();
        let partner = partners(h);
        // The marked part of line `i`, against its partner, when words are marked.
        let mark = |i: usize| -> Option<Range<usize>> {
            let j = partner[i].filter(|_| st.words)?;
            let (a, b) = changed_span(&texts[i], &texts[j]);
            Some(if h.lines[i].kind == LineKind::Del { a } else { b })
        };
        let side = |i: usize, num: Option<usize>| Side { num, kind: h.lines[i].kind, text: texts[i].clone(), mark: mark(i) };
        if st.split {
            let nums = numbered(h);
            out.extend(split_rows(h).into_iter().enumerate().take(room).map(|(k, (l, r))| Item::Pair { k, left: l.map(|i| side(i, nums[i].0)), right: r.map(|i| side(i, nums[i].1)) }));
        } else {
            out.extend((0..h.lines.len()).take(room).map(|i| Item::Line { i, side: side(i, h.nums.get(i).copied()) }));
        }
        room = room.saturating_sub(h.lines.len());
        if room == 0 {
            let rest = c.hunks.iter().map(|h| h.lines.len()).sum::<usize>().saturating_sub(MAX_DIFF_ROWS);
            out.push(Item::More(rest));
            break;
        }
    }
    out
}

/// What a file's lines hash to: its path and every hunk's header, numbers, kinds and text.
fn content_hash(c: &Change) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    c.path.hash(&mut h);
    for k in &c.hunks {
        k.header.hash(&mut h);
        k.nums.hash(&mut h);
        for l in &k.lines {
            (l.kind as u8).hash(&mut h);
            l.text.hash(&mut h);
        }
    }
    h.finish()
}

/// The diff last drawn: the changes it came from, its content's hash, the style it was prepared for (split, words)
/// and laid out at (wrap, compact), its rows and the list that scrolls them.
struct Prepared {
    all: Arc<Vec<Change>>,
    sel: usize,
    hash: u64,
    rows_for: (bool, bool),
    laid_for: (bool, bool),
    items: Rc<Vec<Item>>,
    list: ListState,
}

/// How far past the visible rows the list builds, so a scroll does not show a blank edge.
const OVERDRAW: f32 = 200.0;

thread_local! {
    /// The diff last drawn on this thread (one diff shows at a time).
    static PREPARED: RefCell<Option<Prepared>> = const { RefCell::new(None) };
}

/// The rows of `all[sel]` as `st` lays them out, and their list: kept from the last frame while the diff and style
/// stay the same (a hover, a caret or an animation frame redraws without redoing any of it).
fn prepared(all: &Arc<Vec<Change>>, sel: usize, st: DiffStyle) -> (Rc<Vec<Item>>, ListState) {
    PREPARED.with_borrow_mut(|slot| {
        let rows_for = (st.split, st.words);
        let laid_for = (st.wrap, st.compact);
        // The same changes and file need no hash: what an `Arc` holds does not change.
        let hash = match slot.as_ref() {
            Some(p) if Arc::ptr_eq(&p.all, all) && p.sel == sel => p.hash,
            _ => content_hash(&all[sel]),
        };
        match slot {
            Some(p) if p.hash == hash && p.rows_for == rows_for => {
                (p.all, p.sel) = (all.clone(), sel);
                if p.laid_for != laid_for {
                    // Another row height or wrap: the rows' measured heights no longer hold.
                    p.laid_for = laid_for;
                    p.list.reset(p.items.len());
                }
                (p.items.clone(), p.list.clone())
            }
            _ => {
                let items = Rc::new(prepare(&all[sel], st));
                let list = ListState::new(items.len(), ListAlignment::Top, px(OVERDRAW));
                *slot = Some(Prepared { all: all.clone(), sel, hash, rows_for, laid_for, items: items.clone(), list: list.clone() });
                (items, list)
            }
        }
    })
}

/// The colours a row draws with.
#[derive(Clone)]
struct Inks {
    s: SurfaceTokens,
    text1: Hsla,
    text3: Hsla,
}

/// One side's row.
fn side_row(side: Option<&Side>, st: DiffStyle, k: &Inks, num_right: f32, code_x: f32) -> Div {
    let mark_bg = |kind: LineKind| if kind == LineKind::Add { k.s.add_bar.opacity(MARK_ALPHA) } else { k.s.del_bar.opacity(MARK_ALPHA) };
    match side {
        Some(d) => row(d.num, Some(d.kind), Some(text(&d.text, d.mark.clone(), k.text1, mark_bg(d.kind), st.wrap)), st, &k.s, k.text3, num_right, code_x),
        None => row(None, None, None, st, &k.s, k.text3, num_right, code_x),
    }
}

/// One item of the list. Selectors: `diff-line-<i>` on each line's row (a split row is one row), `diff-left-<k>` and
/// `diff-right-<k>` on a split row's sides.
fn item(it: &Item, st: DiffStyle, enter: f32, k: &Inks, num_right: f32, code_x: f32) -> AnyElement {
    match it {
        Item::Head { header, first } => div()
            .w_full()
            .pb(u(sp_2))
            .when(*first, |d| d.pt(u(sp_2)))
            .child(div().h(u(HUNK_HEAD_H)).w_full().bg(k.s.hunk).flex().items_center().pl(u(sp_8)).child(label(header.clone(), MONO12, k.text3)))
            .into_any_element(),
        Item::Line { i, side } => {
            let i = *i;
            side_row(Some(side), st, k, num_right, code_x).opacity(enter).debug_selector(move || format!("diff-line-{i}")).into_any_element()
        }
        Item::Pair { k: n, left, right } => {
            let n = *n;
            div()
                .debug_selector(move || format!("diff-line-{n}"))
                .flex()
                .w_full()
                .opacity(enter)
                .child(div().flex_1().min_w_0().debug_selector(move || format!("diff-left-{n}")).child(side_row(left.as_ref(), st, k, num_right, code_x)))
                .child(div().flex_none().w(u(SPLIT_RULE_W)).self_stretch().bg(k.s.hunk))
                .child(div().flex_1().min_w_0().debug_selector(move || format!("diff-right-{n}")).child(side_row(right.as_ref(), st, k, num_right, code_x)))
                .into_any_element()
        }
        Item::More(rest) => div().h(u(MORE_LINES_H)).pl(u(code_x)).flex().items_center().child(label(format!("{rest} more lines"), MONO12, k.text3)).into_any_element(),
    }
}

/// The selected file's diff: each hunk's header, then its lines as `st` asks, past [`MAX_DIFF_ROWS`] a count. Its
/// rows are worked out once per diff and style, and only those in view (and [`OVERDRAW`] past) are built.
/// Selector: `diff-lines:<unified|split>`.
#[allow(clippy::too_many_arguments)]
pub fn view(all: &Arc<Vec<Change>>, sel: usize, st: DiffStyle, enter: f32, s: &SurfaceTokens, text1: Hsla, text3: Hsla, num_right: f32, code_x: f32) -> AnyElement {
    let (items, state) = prepared(all, sel, st);
    let inks = Inks { s: s.clone(), text1, text3 };
    let mode = if st.split { "split" } else { "unified" };
    let rows = list(state, move |ix, _, _| items.get(ix).map_or_else(|| div().into_any_element(), |it| item(it, st, enter, &inks, num_right, code_x))).size_full();
    div().flex_1().min_h(px(0.)).w_full().debug_selector(move || format!("diff-lines:{mode}")).child(rows).into_any_element()
}

#[cfg(test)]
thread_local! {
    /// Tests: how many word diffs ran, and how many rows were built.
    static SPANS: Cell<usize> = const { Cell::new(0) };
    static ROWS: Cell<usize> = const { Cell::new(0) };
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

    /// A diff of `n` lines in one hunk: context, a removed line and the added line that replaces it, in turn.
    fn long(n: usize) -> Arc<Vec<Change>> {
        use LineKind::*;
        let lines: Vec<(LineKind, String)> = (0..n).map(|i| (match i % 3 { 0 => Ctx, 1 => Del, _ => Add }, format!("\tlet value_{} = compute({});", i / 3, i % 3))).collect();
        let h = Hunk { header: "@@ -1,2000 +1,2000 @@".into(), nums: (1..=n).collect(), lines: lines.iter().map(|(k, t)| DiffLine { kind: *k, text: t.clone().into() }).collect() };
        Arc::new(vec![Change { path: "src/long.rs".into(), added: n / 3, removed: n / 3, hunks: vec![h], uncommitted: false }])
    }

    struct Long(Arc<Vec<Change>>, DiffStyle);
    impl gpui::Render for Long {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            use nova_kit::ActiveTheme;
            let t = cx.theme().clone();
            let s = SurfaceTokens::for_theme(&t);
            div().size_full().flex().flex_col().child(view(&self.0, 0, self.1, 1.0, &s, t.text1, t.text3, 36., 52.))
        }
    }

    /// A 2,000-line diff redrawn (a hover, a caret, an animation frame) did its whole word diff and built every row,
    /// 2,000 of them, each frame. Its rows are prepared once for the diff and style, and a frame builds only the
    /// rows in view.
    #[gpui::test]
    fn a_long_diff_is_prepared_once_and_draws_only_the_rows_in_view(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for st in [DiffStyle::default(), DiffStyle { split: true, ..DiffStyle::default() }, DiffStyle { wrap: true, ..DiffStyle::default() }] {
            let (_v, vcx) = cx.add_window_view(move |_, _| Long(long(2000), st));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(vcx.debug_bounds("diff-line-0").is_some(), "{st:?}: control, the first row is drawn");
            let (spans, rows) = (SPANS.with(Cell::get), ROWS.with(Cell::get));
            assert!(spans > 0 && rows > 0, "{st:?}: control, the first frame marks words and builds rows");
            SPANS.with(|c| c.set(0));
            ROWS.with(|c| c.set(0));
            const FRAMES: usize = 5;
            for _ in 0..FRAMES {
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                });
            }
            assert_eq!(SPANS.with(Cell::get), 0, "{st:?}: no word diff runs again on a redraw");
            let per_frame = ROWS.with(Cell::get) / FRAMES;
            assert!(per_frame < 200, "{st:?}: a frame builds the rows in view, not all 2,000: {per_frame}");
        }
    }
}
