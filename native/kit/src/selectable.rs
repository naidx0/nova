//! Selectable text: a press and drag inside one text run selects part of it, a double click selects a word and a
//! triple click the whole run, Shift-click extends, and a click anywhere else clears. Copy (Cmd+C, Ctrl+C elsewhere)
//! puts the selected words on the clipboard. The highlight is drawn by [`Layer`], a small view over the page, so a
//! drag repaints the layer and never builds the page under it (the page column is a cached view).
//!
//! When an owner is set ([`own`]), a quote button sits at the selection's end; pressing it hands the owner the run's
//! key and the selected words. The owner decides where they go (a thread's chat box, another thread).
//!
//! Mechanics ported, no dependency: the selection quads (first line from the start to the edge, full middle lines, last
//! line to the end) and the word and run units of a double and triple click are longbridge gpui-component's
//! (`crates/base/src/selectable_text.rs`, `text_selection.rs`, Apache-2.0). The quote button at the selection's end,
//! kept inside the window and refused past a length cap, follows T3 Code's `AssistantSelectionToolbar` (MIT, T3 Tools
//! Inc.). Within one run only in this version.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, canvas, div, fill, point, prelude::*, px, App, Bounds, ClipboardItem, CursorStyle, DispatchPhase, Entity,
    Global, Hitbox, HitboxBehavior, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, SharedString, StyledText, TextLayout, Window,
};

use crate::theme::ActiveTheme;
use crate::units::u;

actions!(selectable, [Copy]);

/// The longest selection the quote button takes (T3 Code caps a citation the same way): past it the button is not offered.
pub const QUOTE_MAX: usize = 4000;
/// The quote button's side, and its gap under the selection's last line.
pub const QUOTE_SIZE: f32 = 26.0;
pub const QUOTE_GAP: f32 = 6.0;
/// Above the highest deferred card in the app (a tooltip at 3).
const QUOTE_PRIORITY: usize = crate::units::layer::QUOTE;

/// What the quote button hands its owner: the run's key, the selected words and the button's own rect (where a menu
/// of targets opens).
pub type OnQuote = Rc<dyn Fn(&str, String, crate::overlays::Rect, &mut Window, &mut App)>;

/// Shown ranges of a run and the text a copy gives for each.
pub type Swaps = Rc<[(Range<usize>, SharedString)]>;

/// The one selection in the app, if any.
#[derive(Clone)]
struct Sel {
    key: SharedString,
    layout: TextLayout,
    /// Shown ranges a copy gives as other text (a file link's name copies as its path).
    swaps: Swaps,
    anchor: usize,
    head: usize,
    dragging: bool,
}

impl Sel {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

#[derive(Default)]
struct State {
    sel: Option<Sel>,
    owner: Option<OnQuote>,
    layer: Option<gpui::WeakEntity<Layer>>,
    /// Layer renders, for the interaction budget: a drag repaints this and nothing else.
    renders: usize,
    /// A selection a reference scene asks for, taken by the first run painted whose key ends with this.
    staged: Option<(String, Range<usize>)>,
    /// The quote button last drawn: its run, its words and where it sits (a reference scene presses it).
    button: Option<(SharedString, String, crate::overlays::Rect)>,
    /// The runs painted since the last `forget_painted`, for tests that derive their subjects from the screen.
    #[cfg(debug_assertions)]
    painted: Vec<(SharedString, Bounds<Pixels>)>,
}

impl Global for State {}

fn state(cx: &mut App) -> &mut State {
    cx.default_global::<State>()
}

/// Binds Copy for the OS the app runs on. Text fields bind their own copy in their context, which wins while one is focused.
pub fn bind_keys(cx: &mut App) {
    let key = if cx.platform_info().is_mac() { "cmd-c" } else { "ctrl-c" };
    cx.bind_keys([KeyBinding::new(key, Copy, None)]);
    cx.on_action(|_: &Copy, cx| {
        if let Some(text) = selected_text(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    });
}

/// The selected words, `None` when nothing is selected.
pub fn selected_text(cx: &App) -> Option<String> {
    let sel = cx.try_global::<State>()?.sel.as_ref()?;
    let r = sel.range();
    let text = sel.layout.text();
    if r.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut at = r.start;
    for (shown, copy) in sel.swaps.iter().filter(|(s, _)| s.start < r.end && s.end > r.start) {
        out.push_str(&crate::markdown::plain(text.get(at..shown.start.max(at)).unwrap_or_default()));
        out.push_str(copy);
        at = shown.end.max(at);
    }
    out.push_str(&crate::markdown::plain(text.get(at.min(r.end)..r.end).unwrap_or_default()));
    Some(out)
}

/// The key of the run that holds the selection.
pub fn selected_key(cx: &App) -> Option<SharedString> {
    cx.try_global::<State>()?.sel.as_ref().map(|s| s.key.clone())
}

/// Whether a press is still extending the selection.
pub fn dragging(cx: &App) -> bool {
    cx.try_global::<State>().and_then(|s| s.sel.as_ref()).is_some_and(|s| s.dragging)
}

/// How many times the layer has drawn (the page's own count stays put while a selection moves).
pub fn layer_renders(cx: &App) -> usize {
    cx.try_global::<State>().map_or(0, |s| s.renders)
}

/// Stages a finished selection for a reference scene: the first run painted whose key ends with `suffix` takes
/// `range` (byte offsets, clamped), and `on_quote` takes its quote.
pub fn stage(suffix: &str, range: Range<usize>, on_quote: OnQuote, cx: &mut App) {
    let s = state(cx);
    s.staged = Some((suffix.to_string(), range));
    s.owner = Some(on_quote);
}

/// Presses the quote button as drawn last frame, for a reference scene that shows its menu: false when none is drawn.
pub fn press_quote(window: &mut Window, cx: &mut App) -> bool {
    let (Some((key, words, at)), Some(owner)) = (state(cx).button.clone(), state(cx).owner.clone()) else { return false };
    clear(cx);
    owner(&key, words, at, window, cx);
    true
}

/// Starts a fresh record of painted runs (debug builds only: the record is for tests).
#[cfg(debug_assertions)]
pub fn forget_painted(cx: &mut App) {
    state(cx).painted.clear();
}

/// The selectable runs painted since `forget_painted`, by key and bounds, in paint order.
#[cfg(debug_assertions)]
pub fn painted(cx: &App) -> Vec<(SharedString, Bounds<Pixels>)> {
    cx.try_global::<State>().map(|s| s.painted.clone()).unwrap_or_default()
}

/// Clears the selection (a page change, a quote taken).
pub fn clear(cx: &mut App) {
    state(cx).button = None;
    if state(cx).sel.take().is_some() {
        repaint(cx);
    }
}

/// Sets who takes a quote of the next selection. A thread claims it as a press lands in its messages.
pub fn own(on_quote: OnQuote, cx: &mut App) {
    state(cx).owner = Some(on_quote);
}

fn repaint(cx: &mut App) {
    if let Some(layer) = state(cx).layer.as_ref().and_then(|l| l.upgrade()) {
        layer.update(cx, |_, cx| cx.notify());
    }
}

/// The byte offset at `position` in `layout`, kept inside the text and on a character boundary.
fn offset_at(layout: &TextLayout, position: Point<Pixels>) -> usize {
    let text = layout.text();
    let mut i = layout.index_for_position(position).unwrap_or_else(|nearest| nearest).min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The word around byte `at`: letters, digits and joiners (`_`, `'`, `-`) run together; anything else is a word of one.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '-');
    let at = at.min(text.len());
    let Some(c) = text[at..].chars().next().or_else(|| text[..at].chars().next_back()) else { return 0..0 };
    if !word(c) {
        let start = if at < text.len() { at } else { at - c.len_utf8() };
        return start..start + c.len_utf8();
    }
    let start = text[..at].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].char_indices().find(|(_, c)| !word(*c)).map_or(text.len(), |(i, _)| at + i);
    start..end
}

/// The quads that cover `range` of `layout`: the first line from the start to the right edge, every middle line whole,
/// the last line from the left edge to the end (gpui-component's `selection_quad_bounds`).
pub fn quads(layout: &TextLayout, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let (Some(start), Some(end)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else {
        return Vec::new();
    };
    let (b, lh) = (layout.bounds(), layout.line_height());
    if start.y == end.y {
        return vec![Bounds::from_corners(start, point(end.x, end.y + lh))];
    }
    let mut q = vec![Bounds::from_corners(start, point(b.right(), start.y + lh))];
    if end.y > start.y + lh {
        q.push(Bounds::from_corners(point(b.left(), start.y + lh), point(b.right(), end.y)));
    }
    q.push(Bounds::from_corners(point(b.left(), end.y), point(end.x, end.y + lh)));
    q
}

/// `text` made selectable as the run `key` (unique among the runs on screen: a message's id and its block).
pub fn selectable(key: impl Into<SharedString>, text: StyledText) -> gpui::Div {
    let layout = text.layout().clone();
    selectable_over(key, layout, text)
}

/// [`selectable`] for text already wrapped (an `InteractiveText` with links): `layout` is the wrapped text's.
pub fn selectable_over(key: impl Into<SharedString>, layout: TextLayout, child: impl IntoElement) -> gpui::Div {
    selectable_over_as(key, layout, child, Rc::from([]))
}

/// [`selectable_over`] where a copy gives `swaps`' text for their shown ranges.
pub fn selectable_over_as(key: impl Into<SharedString>, layout: TextLayout, child: impl IntoElement, swaps: Swaps) -> gpui::Div {
    let key: SharedString = key.into();
    let named = key.clone();
    div().relative().cursor(CursorStyle::IBeam).debug_selector(move || format!("sel:{named}")).child(child).child(
        canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), {
            move |_, hitbox: Hitbox, window, cx| listen(key, layout, swaps, hitbox, window, cx)
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// The run's press, drag and release, as window listeners (a drag keeps selecting past the run's edges).
fn listen(key: SharedString, layout: TextLayout, swaps: Swaps, hitbox: Hitbox, window: &mut Window, cx: &mut App) {
    #[cfg(debug_assertions)]
    {
        // Capped so a debug app that never asks does not grow it without end.
        let painted = &mut state(cx).painted;
        if painted.len() >= 4096 {
            painted.clear();
        }
        painted.push((key.clone(), hitbox.bounds));
    }
    if state(cx).staged.as_ref().is_some_and(|(suffix, _)| key.ends_with(suffix.as_str())) {
        if let Some((_, range)) = state(cx).staged.take() {
            let text = layout.text();
            let clamp = |at: usize| (0..=at.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
            let (anchor, head) = (clamp(range.start), clamp(range.end));
            state(cx).sel = Some(Sel { key: key.clone(), layout: layout.clone(), swaps: swaps.clone(), anchor, head, dragging: false });
            repaint(cx);
        }
    }
    // A page drawn again makes a new layout for the same run: the selection follows it.
    if let Some(sel) = state(cx).sel.as_mut().filter(|s| s.key == key) {
        sel.layout = layout.clone();
        sel.swaps = swaps.clone();
    }
    window.on_mouse_event({
        let (key, layout, hitbox, swaps) = (key.clone(), layout.clone(), hitbox.clone(), swaps.clone());
        move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            let mine = state(cx).sel.as_ref().is_some_and(|s| s.key == key);
            if !hitbox.is_hovered(window) {
                if mine {
                    clear(cx);
                }
                return;
            }
            let at = offset_at(&layout, e.position);
            let (anchor, head, dragging) = match e.click_count {
                1 if e.modifiers.shift && mine => (state(cx).sel.as_ref().map_or(at, |s| s.anchor), at, true),
                1 => (at, at, true),
                2 => {
                    let w = word_at(&layout.text(), at);
                    (w.start, w.end, false)
                }
                _ => (0, layout.text().len(), false),
            };
            state(cx).sel = Some(Sel { key: key.clone(), layout: layout.clone(), swaps: swaps.clone(), anchor, head, dragging });
            repaint(cx);
        }
    });
    window.on_mouse_event({
        let (key, layout) = (key.clone(), layout.clone());
        move |e: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let at = offset_at(&layout, e.position);
            let Some(sel) = state(cx).sel.as_mut().filter(|s| s.key == key && s.dragging) else { return };
            if sel.head != at {
                sel.head = at;
                repaint(cx);
            }
        }
    });
    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
            return;
        }
        let st = state(cx);
        let Some(sel) = st.sel.as_mut().filter(|s| s.key == key && s.dragging) else { return };
        sel.dragging = false;
        if sel.anchor == sel.head {
            st.sel = None;
        }
        repaint(cx);
    });
}

/// The view that draws the highlight and the quote button over the page. Made once per window ([`layer`]).
pub struct Layer;

/// The window's selection layer: drawn after the page, so its button takes the press before the page does.
pub fn layer(cx: &mut App) -> Entity<Layer> {
    if let Some(l) = state(cx).layer.as_ref().and_then(|l| l.upgrade()) {
        return l;
    }
    let l = cx.new(|_| Layer);
    state(cx).layer = Some(l.downgrade());
    l
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        state(cx).renders += 1;
        let root = div().absolute().top_0().left_0().size_full();
        let Some(sel) = state(cx).sel.clone() else { return root };
        let range = sel.range();
        if range.is_empty() {
            return root;
        }
        let t = cx.theme().clone();
        let tint = t.primary.opacity(0.22);
        let mut root = root.child(
            // Read as it paints, after the page: a page drawn again this frame handed the selection its new layout.
            canvas(|_, _, _| (), move |_, _, window, cx| {
                let Some(sel) = cx.try_global::<State>().and_then(|s| s.sel.clone()) else { return };
                for q in quads(&sel.layout, sel.range()) {
                    window.paint_quad(fill(q, tint));
                }
            })
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        let owner = state(cx).owner.clone();
        let (Some(owner), false) = (owner, sel.dragging) else { return root };
        if range.len() > QUOTE_MAX {
            return root;
        }
        let Some(end) = sel.layout.position_for_index(range.end) else { return root };
        // Under the last line's end, kept inside the window (T3: clamped 8 px in from each edge).
        let view = window.viewport_size();
        let x = (end.x - u(QUOTE_SIZE / 2.)).clamp(px(8.), view.width - u(QUOTE_SIZE) - px(8.));
        let y = (end.y + sel.layout.line_height() + u(QUOTE_GAP)).min(view.height - u(QUOTE_SIZE) - px(8.));
        let words = sel.layout.text().get(range).unwrap_or_default().to_string();
        let key = sel.key.clone();
        let at = crate::overlays::Rect::new(f32::from(x), f32::from(y), QUOTE_SIZE, QUOTE_SIZE);
        state(cx).button = Some((key.clone(), words.clone(), at));
        // Deferred above every other deferred card: a message's hover strip and peeks paint after this layer.
        root = root.child(gpui::deferred(
            div()
                .id("selection-quote")
                .debug_selector(|| "selection-quote".into())
                .absolute()
                .left(x)
                .top(y)
                .size(u(QUOTE_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(7.))
                .bg(t.raised)
                .border(crate::units::hair(0.5))
                .border_color(t.border_popover)
                .shadow_sm()
                .occlude()
                .cursor_pointer()
                .tooltip(crate::overlays::Tooltip::text("Quote"))
                // Taken on the press, in the capture phase: a run's listener clears the selection on any press outside
                // it, and where the page paints relative to this layer decides who would hear a bubbling press first.
                .capture_any_mouse_down(move |e, window, cx| {
                    if e.button != MouseButton::Left {
                        return;
                    }
                    cx.stop_propagation();
                    clear(cx);
                    owner(&key, words.clone(), at, window, cx);
                })
                .child(crate::icons::icon("quote", 14., t.text2)),
        ).with_priority(QUOTE_PRIORITY));
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    const WORDS: &str = "alpha beta gamma";

    struct Page {
        quoted: Rc<std::cell::RefCell<Option<(String, String)>>>,
        renders: Rc<std::cell::Cell<usize>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let quoted = self.quoted.clone();
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .absolute()
                        .left(px(40.))
                        .top(px(40.))
                        .w(px(400.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .debug_selector(|| "run".into())
                        .capture_any_mouse_down(move |_, _, cx| {
                            let quoted = quoted.clone();
                            own(Rc::new(move |key, words, _, _, _| *quoted.borrow_mut() = Some((key.to_string(), words))), cx);
                        })
                        .child(selectable("run-1", StyledText::new(WORDS))),
                )
                .child(div().absolute().left(px(40.)).top(px(300.)).size(px(40.)).debug_selector(|| "elsewhere".into()))
        }
    }

    /// The window as the app draws it: the page a cached view, the selection layer over it.
    struct Root(Entity<Page>);

    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(self.0.clone().cached(div().size_full().style().clone())).child(layer(cx))
        }
    }

    type Quoted = Rc<std::cell::RefCell<Option<(String, String)>>>;

    fn open(cx: &mut TestAppContext) -> (Entity<Page>, &mut VisualTestContext, Quoted, Rc<std::cell::Cell<usize>>) {
        cx.update(|cx| {
            crate::theme::init(cx);
            bind_keys(cx);
        });
        let quoted = Rc::new(std::cell::RefCell::new(None));
        let renders = Rc::new(std::cell::Cell::new(0));
        let (q, r) = (quoted.clone(), renders.clone());
        let (root, cx) = cx.add_window_view(move |_, cx| Root(cx.new(|_| Page { quoted: q, renders: r })));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let page = cx.update(|_, cx| root.read(cx).0.clone());
        (page, cx, quoted, renders)
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }

    /// A press and drag across the run selects it, repaints the layer and never the page; Cmd+C copies the words;
    /// the quote button hands its owner the run's key and the words and clears; a click elsewhere clears.
    #[gpui::test]
    fn a_drag_selects_copies_and_quotes_without_drawing_the_page(cx: &mut TestAppContext) {
        let (_page, cx, quoted, renders) = open(cx);
        let run = cx.debug_bounds("run").expect("the run");
        let y = run.top() + px(10.);
        let (from, to) = (point(run.left() + px(1.), y), point(run.right() - px(1.), y));
        let before = renders.get();
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for i in 1..=8 {
            let x = from.x + (to.x - from.x) * (i as f32 / 8.);
            cx.simulate_mouse_move(point(x, y), Some(MouseButton::Left), Modifiers::none());
            frame(cx);
        }
        assert!(cx.update(|_, cx| dragging(cx)), "the press is still selecting");
        assert!(cx.debug_bounds("selection-quote").is_none(), "no quote button while dragging");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        frame(cx);
        assert_eq!(renders.get(), before, "a drag draws the layer, never the page under it");
        assert_eq!(cx.update(|_, cx| selected_text(cx)).as_deref(), Some(WORDS), "the whole run, end to end");
        // Copy is bound for the OS the test runs on: Ctrl+C on Windows.
        let copy = if cx.update(|_, cx| cx.platform_info().is_mac()) { "cmd-c" } else { "ctrl-c" };
        cx.simulate_keystrokes(copy);
        assert_eq!(cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).as_deref(), Some(WORDS), "Copy takes the words");
        let quote = cx.debug_bounds("selection-quote").expect("the quote button once the drag ends");
        assert!(quote.top() >= run.top(), "under the selection");
        cx.simulate_click(quote.center(), Modifiers::none());
        frame(cx);
        assert_eq!(quoted.borrow().clone(), Some(("run-1".to_string(), WORDS.to_string())), "the owner takes the key and the words");
        assert_eq!(cx.update(|_, cx| selected_text(cx)), None, "a quote taken clears the selection");
        // Select again, then a click elsewhere clears.
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        frame(cx);
        assert!(cx.update(|_, cx| selected_text(cx)).is_some());
        let away = cx.debug_bounds("elsewhere").unwrap();
        cx.simulate_click(away.center(), Modifiers::none());
        frame(cx);
        assert_eq!(cx.update(|_, cx| selected_text(cx)), None, "a click elsewhere clears");
    }

    /// A double click selects the word under it, a triple click the whole run, and a plain click selects nothing.
    #[gpui::test]
    fn a_double_click_takes_a_word_and_a_triple_click_the_run(cx: &mut TestAppContext) {
        let (_page, cx, _, _) = open(cx);
        let run = cx.debug_bounds("run").expect("the run");
        let at = point(run.left() + px(4.), run.top() + px(10.));
        cx.simulate_click(at, Modifiers::none());
        frame(cx);
        assert_eq!(cx.update(|_, cx| selected_text(cx)), None, "a click alone selects nothing");
        cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 2, first_mouse: false });
        cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 2 });
        frame(cx);
        assert_eq!(cx.update(|_, cx| selected_text(cx)).as_deref(), Some("alpha"));
        cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 3, first_mouse: false });
        cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 3 });
        frame(cx);
        assert_eq!(cx.update(|_, cx| selected_text(cx)).as_deref(), Some(WORDS));
    }

    #[test]
    fn a_word_runs_over_letters_and_joiners_and_anything_else_is_one() {
        let s = "say don't-stop now, ok";
        assert_eq!(&s[word_at(s, 6)], "don't-stop");
        assert_eq!(&s[word_at(s, 0)], "say");
        assert_eq!(&s[word_at(s, s.len())], "ok", "past the end: the last word");
        assert_eq!(&s[word_at(s, 18)], ",", "a mark alone");
        assert_eq!(word_at("", 0), 0..0);
        let w = "héllo wörld";
        assert_eq!(&w[word_at(w, 8)], "wörld", "letters beyond ASCII");
    }
}
