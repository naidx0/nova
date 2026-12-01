//! A text area: multi-line, wrapping, IME composition through GPUI's `EntityInputHandler`.
//!
//! One editor serves the pill composer (grows to `max_lines`, then scrolls), the search fields and
//! the inline queue editor (`single_line`). Enter submits and Shift+Enter breaks the line (owner
//! brief); the owner of the area subscribes to [`TextAreaEvent`]. A parent can take Up, Down,
//! Enter, Tab and Escape first with `capture_action` (popover navigation) and stop propagation.
//! Selection is a neutral tint (README: blue only for primary actions); the caret is steady.
//! An owner's atom hook draws `[[...]]` tokens as inline chips that move as one character ([`Atom`]).

use std::ops::Range;

use gpui::{
    actions, div, fill, point, prelude::*, px, relative, size, AnyElement, App, AvailableSpace, Bounds, ClipboardEntry, ClipboardItem,
    ContentMask, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, GlobalElementId, Hsla, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, SharedString, Style, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, WrappedLine,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::ActiveTheme;
use crate::units::u;

#[path = "text_atoms.rs"]
mod atoms;
use atoms::Mirror;
pub use atoms::{Atom, AtomHook, AtomTone, PathsHook};

actions!(
    nova_text_area,
    [
        Backspace, Delete, DeleteWordLeft, DeleteLineLeft, Left, Right, Up, Down, WordLeft, WordRight, SelectLeft, SelectRight,
        SelectUp, SelectDown, SelectAll, Home, End, SelectHome, SelectEnd, Paste, Cut, Copy, Undo, Redo, Newline,
        Submit, SubmitNow, Escape, Tab,
    ]
);

/// The key context every text area sets; bindings below apply only inside it.
pub const CONTEXT: &str = "NovaTextArea";

/// Binds the editing keys of the OS the app runs on ([`crate::platform::edit_keys`]).
/// `nova_kit::init` calls it once.
pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    let k = crate::platform::edit_keys_for(cx);
    // Cmd+Z undoes and Cmd+Shift+Z redoes on a Mac; elsewhere Ctrl+Z undoes and Ctrl+Y
    // (Ctrl+Shift+Z works too) redoes.
    let (undo, redo, redo_alt) = match cx.platform_info().is_mac() {
        true => ("cmd-z", "cmd-shift-z", None),
        false => ("ctrl-z", "ctrl-y", Some("ctrl-shift-z")),
    };
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new(k.delete_word_left, DeleteWordLeft, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new(k.word_left, WordLeft, c),
        KeyBinding::new(k.word_right, WordRight, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new(k.select_all, SelectAll, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new(k.paste, Paste, c),
        KeyBinding::new(k.copy, Copy, c),
        KeyBinding::new(k.cut, Cut, c),
        KeyBinding::new(undo, Undo, c),
        KeyBinding::new(redo, Redo, c),
        KeyBinding::new("shift-enter", Newline, c),
        KeyBinding::new("enter", Submit, c),
        KeyBinding::new("escape", Escape, c),
        KeyBinding::new("tab", Tab, c),
    ]);
    // The macOS line keys beside Home and End (none on Windows).
    let line = [
        k.line_start.map(|s| KeyBinding::new(s, Home, c)),
        k.line_end.map(|s| KeyBinding::new(s, End, c)),
        k.select_line_start.map(|s| KeyBinding::new(s, SelectHome, c)),
        k.select_line_end.map(|s| KeyBinding::new(s, SelectEnd, c)),
        k.delete_line_left.map(|s| KeyBinding::new(s, DeleteLineLeft, c)),
    ];
    cx.bind_keys(line.into_iter().flatten());
    cx.bind_keys(redo_alt.map(|s| KeyBinding::new(s, Redo, c)));
    // Cmd+Enter on a Mac, Ctrl+Enter elsewhere: send now, past a running turn's queue.
    cx.bind_keys([KeyBinding::new(if cx.platform_info().is_mac() { "cmd-enter" } else { "ctrl-enter" }, SubmitNow, c)]);
}

/// What a text area tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextAreaEvent {
    /// The text changed (typing, paste, IME commit, programmatic set).
    Changed,
    /// Enter without Shift.
    Submit,
    /// Cmd+Enter (Ctrl+Enter off a Mac): send now, past a running turn's queue.
    SubmitNow,
    Escape,
    Focused,
}

/// Geometry of the text: size and line height in CSS px, the visible line cap and wrapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaStyle {
    pub size: f32,
    pub line: f32,
    /// Lines shown before the area scrolls (COMPONENTS "Pill composer": grown to 6 lines).
    pub max_lines: usize,
    /// One line, no wrapping, Shift+Enter ignored (search fields, queue item editor).
    pub single_line: bool,
}

impl AreaStyle {
    /// Message and composer text: 15/400 on a 23 line.
    pub const MESSAGE: Self = Self { size: 15.0, line: 23.0, max_lines: 6, single_line: false };
    /// Search fields and inline editors: 13 or 14 on one line.
    pub const fn line(size: f32, line: f32) -> Self {
        Self { size, line, max_lines: 1, single_line: true }
    }
}

struct Laid {
    /// Logical lines (split at '\n') with their byte start in `text`.
    lines: Vec<(usize, WrappedLine)>,
    bounds: Bounds<Pixels>,
    line_h: Pixels,
    rows: usize,
    /// The text as laid out (`lines` index it): atoms as their chips' runs.
    mirror: Mirror,
}

/// One undoable edit: `inserted` took the place of `removed` at `start`, with the selection before
/// and after it.
struct Step {
    start: usize,
    removed: String,
    inserted: String,
    sel: (Range<usize>, Range<usize>),
}

/// Undo and redo for the text: a run of typed characters is one step (a space seals the word it
/// ends, so "hello world" is two steps) and a paste, cut or newline is always its own step. A new
/// edit after an undo clears the redo stack.
#[derive(Default)]
struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The top undo step still takes typed characters.
    open: bool,
}

impl History {
    /// Steps kept; the oldest drop off.
    const CAP: usize = 200;

    /// Records `range` spliced for `with` (`sel` moves from `before` to `after`).
    fn push(&mut self, range: Range<usize>, removed: &str, with: &str, before: Range<usize>, after: Range<usize>, own_step: bool) {
        self.redo.clear();
        let insert = range.is_empty() && !with.is_empty();
        let joins = insert
            && !own_step
            && self.open
            && self.undo.last().is_some_and(|s| s.removed.is_empty() && s.start + s.inserted.len() == range.start);
        if joins {
            let last = self.undo.last_mut().unwrap();
            last.inserted.push_str(with);
            last.sel.1 = after;
        } else {
            if self.undo.len() == Self::CAP {
                self.undo.remove(0);
            }
            self.undo.push(Step { start: range.start, removed: removed.to_string(), inserted: with.to_string(), sel: (before, after) });
        }
        self.open = insert && !own_step && !with.chars().last().is_some_and(|c| c.is_whitespace());
    }

    /// Puts back the top step's `removed` text: its selection before the edit.
    fn undo(&mut self, text: &mut String) -> Option<Range<usize>> {
        self.open = false;
        let step = self.undo.pop()?;
        text.replace_range(step.start..step.start + step.inserted.len(), &step.removed);
        let sel = step.sel.0.clone();
        self.redo.push(step);
        Some(sel)
    }

    /// Redoes the last step undo took back: its selection after the edit.
    fn redo(&mut self, text: &mut String) -> Option<Range<usize>> {
        self.open = false;
        let step = self.redo.pop()?;
        text.replace_range(step.start..step.start + step.removed.len(), &step.inserted);
        let sel = step.sel.1.clone();
        self.undo.push(step);
        Some(sel)
    }

    fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.open = false;
    }
}

pub struct TextArea {
    focus: FocusHandle,
    text: String,
    history: History,
    placeholder: SharedString,
    /// What the empty area says in a column its placeholder does not fit, and whether the last paint said it.
    placeholder_short: Option<SharedString>,
    /// The placeholder reads in the secondary text ink, not the tertiary (the chat box: owner, Nov 28 23:21, "too light
    /// gray").
    placeholder_secondary: bool,
    short_shown: bool,
    /// The clip the last paint drew through and its widest line.
    #[cfg(test)]
    pub(crate) drawn: Option<(Bounds<Pixels>, Pixels)>,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    pub style: AreaStyle,
    scroll: Pixels,
    reveal: bool,
    goal_x: Option<Pixels>,
    selecting: bool,
    laid: Option<Laid>,
    /// Visual rows of the last layout (wrapped), for owners that grow with the text.
    rows: usize,
    was_focused: bool,
    /// Draws the area again when it loses focus (made on its first draw, which has the window).
    blurred: Option<gpui::Subscription>,
    atoms: Option<AtomHook>,
    /// The names an `@name` mention reads in the link ink for (the composer's people and Pilots).
    names: Vec<SharedString>,
    paths: Option<PathsHook>,
    /// Scene renders: the caret shows as if the area had focus.
    staged_focus: bool,
    /// When each chip came in, by its label and which of that label it is (BRAND 19: a chosen name becomes a mention
    /// chip over 120 ms). `None` until the first layout: chips already in the text then are at rest.
    chips_in: Option<std::collections::HashMap<(SharedString, usize), crate::motion::Transition>>,
}

impl EventEmitter<TextAreaEvent> for TextArea {}

impl Focusable for TextArea {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextArea {
    pub fn new(placeholder: impl Into<SharedString>, style: AreaStyle, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            text: String::new(),
            history: History::default(),
            placeholder: placeholder.into(),
            placeholder_short: None,
            placeholder_secondary: false,
            short_shown: false,
            #[cfg(test)]
            drawn: None,
            selected: 0..0,
            reversed: false,
            marked: None,
            style,
            scroll: px(0.),
            reveal: false,
            goal_x: None,
            selecting: false,
            laid: None,
            rows: 1,
            was_focused: false,
            blurred: None,
            atoms: None,
            names: Vec::new(),
            paths: None,
            staged_focus: false,
            chips_in: None,
        }
    }

    /// Each chip's entrance, for the chips laid out now (`labels`, in order): one that is new since the last layout
    /// comes in over the brand's 120 ms (BRAND 19); one gone and back comes in again; on the first layout every chip
    /// is already at rest.
    fn chip_entrances(&mut self, labels: &[SharedString]) -> Vec<crate::motion::Transition> {
        use crate::motion::{ease, Transition};
        let mut seen: std::collections::HashMap<SharedString, usize> = Default::default();
        let keys: Vec<(SharedString, usize)> = labels
            .iter()
            .map(|l| {
                let k = seen.entry(l.clone()).or_default();
                *k += 1;
                (l.clone(), *k)
            })
            .collect();
        let first = self.chips_in.is_none();
        let old = self.chips_in.take().unwrap_or_default();
        let mut now = std::collections::HashMap::new();
        let out = keys
            .into_iter()
            .map(|k| {
                let tr = match old.get(&k) {
                    Some(tr) => *tr,
                    None if first => Transition::done(ease::POP_IN),
                    None => Transition::start(ease::POP_IN),
                };
                now.insert(k, tr);
                tr
            })
            .collect();
        self.chips_in = Some(now);
        out
    }

    /// The names whose `@name` reads in the mention ink (BRAND 2: the link colour, as the channels draw a mention).
    pub fn set_mention_names(&mut self, names: Vec<SharedString>, cx: &mut Context<Self>) {
        if self.names != names {
            self.names = names;
            cx.notify();
        }
    }

    /// Draws each `[[...]]` token the hook names as its chip (None: tokens are text).
    pub fn set_atoms(&mut self, hook: Option<AtomHook>, cx: &mut Context<Self>) {
        self.atoms = hook;
        cx.notify();
    }

    /// What a dropped or pasted file becomes (None: a pasted file is its path, a drop does nothing).
    pub fn set_paths(&mut self, hook: Option<PathsHook>) {
        self.paths = hook;
    }

    /// The atoms in the text, in order, with their token ranges.
    pub fn atoms(&self) -> Vec<(Range<usize>, Atom)> {
        atoms::find(&self.text, self.atoms.as_ref())
    }

    /// Takes atom `n` (and the space after it) out of the text.
    pub fn remove_atom(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some((r, _)) = self.atoms().into_iter().nth(n) {
            let end = if self.text[r.end..].starts_with(' ') { r.end + 1 } else { r.end };
            self.replace_range(r.start..end, "", cx);
        }
    }

    /// Scene renders: a selection, and the caret drawn as if focused.
    pub fn stage(&mut self, selection: Range<usize>, focused: bool, cx: &mut Context<Self>) {
        self.selected = clamp_range(&self.text, selection);
        self.reversed = false;
        self.staged_focus = focused;
        cx.notify();
    }

    /// The text as laid out, each atom as no-break spaces its chip's width (for owners that measure the text).
    pub fn shown(&self, window: &Window) -> String {
        Mirror::build(&self.text, self.atoms(), &window.text_style().font(), u(self.style.size), None, &[], window).text
    }

    /// `o` out of any atom it falls inside: to the atom's start when `back`, else its end.
    fn snap(&self, o: usize, back: bool) -> usize {
        match self.atoms().into_iter().find(|(r, _)| r.start < o && o < r.end) {
            Some((r, _)) => if back { r.start } else { r.end },
            None => o,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }
    pub fn set_placeholder(&mut self, p: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = p.into();
        cx.notify();
    }
    /// Draws the placeholder in the secondary text ink (the chat box) instead of the tertiary.
    pub fn set_placeholder_secondary(&mut self, on: bool) {
        self.placeholder_secondary = on;
    }
    /// The placeholder for a column too narrow for the whole one: a sentence is never cut mid-word.
    pub fn set_placeholder_short(&mut self, p: Option<SharedString>, cx: &mut Context<Self>) {
        if self.placeholder_short != p {
            self.placeholder_short = p;
            cx.notify();
        }
    }
    /// The placeholder the last paint drew: the whole one, or the short one where the whole did not fit.
    pub fn placeholder_shown(&self) -> &SharedString {
        self.placeholder_short.as_ref().filter(|_| self.short_shown).unwrap_or(&self.placeholder)
    }
    /// Visual rows the text took at the last layout (at least 1).
    pub fn rows(&self) -> usize {
        self.rows.max(1)
    }
    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }
    pub fn selection(&self) -> Range<usize> {
        self.selected.clone()
    }
    /// Selects `r` (byte offsets, kept inside the text and on character boundaries).
    pub fn select(&mut self, r: Range<usize>, cx: &mut Context<Self>) {
        let fit = |mut i: usize| {
            i = i.min(self.text.len());
            while !self.text.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let (a, b) = (fit(r.start), fit(r.end));
        self.selected = a.min(b)..a.max(b);
        self.reversed = false;
        cx.notify();
    }
    pub fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus
    }

    /// Replaces the whole text and puts the caret at the end (a new text: the undo history resets).
    /// Whether the caret sits on the first visual row (`up`) or the last (`!up`): where Up or Down has no row left to
    /// move to, and the composer's prompt history takes the key (T3 Code's `isCaretOnVisualEdge`). Before the first
    /// layout the text's own lines decide.
    pub fn caret_on_edge(&self, up: bool) -> bool {
        let cursor = self.cursor();
        if let Some(laid) = self.laid.as_ref() {
            if let Some(pos) = position_in(laid, cursor) {
                let row = (pos.y / laid.line_h).floor() as i64;
                return if up { row <= 0 } else { row >= laid.rows as i64 - 1 };
            }
        }
        if up { !self.text[..cursor].contains('\n') } else { !self.text[cursor..].contains('\n') }
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.history.clear();
        self.text = text.into();
        let end = self.text.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        self.reveal = true;
        cx.emit(TextAreaEvent::Changed);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.scroll = px(0.);
        self.set_text(String::new(), cx);
    }

    /// Replaces `range` (bytes) with `with` and puts the caret after it (mention and command picks).
    pub fn replace_range(&mut self, range: Range<usize>, with: &str, cx: &mut Context<Self>) {
        self.splice(clamp_range(&self.text, range), with, true, cx);
    }

    /// Splices `with` in for `range` (bytes, clamped) and records the step; `own_step` edits — a
    /// paste, cut, newline or a pick — never join the word being typed.
    fn splice(&mut self, range: Range<usize>, with: &str, own_step: bool, cx: &mut Context<Self>) {
        let before = self.selected.clone();
        let removed = self.text[range.clone()].to_string();
        self.text.replace_range(range.clone(), with);
        let at = range.start + with.len();
        self.selected = at..at;
        self.reversed = false;
        self.marked = None;
        self.reveal = true;
        self.goal_x = None;
        self.history.push(range, &removed, with, before, at..at, own_step);
        cx.emit(TextAreaEvent::Changed);
        cx.notify();
    }

    /// `r` — a UTF-16 range, else the marked range, else the selection — becomes `new_text`.
    fn replace_in(&mut self, r: Option<Range<usize>>, new_text: &str, own_step: bool, cx: &mut Context<Self>) {
        let new_text = if self.style.single_line { new_text.replace(['\r', '\n'], " ") } else { new_text.to_string() };
        let range = r
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.splice(clamp_range(&self.text, range), &new_text, own_step, cx);
    }

    /// Inserts at the caret, replacing the selection.
    pub fn insert(&mut self, s: &str, cx: &mut Context<Self>) {
        let r = self.selected.clone();
        self.replace_range(r, s, cx);
    }

    // Movement -----------------------------------------------------------------------------------

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let o = offset.min(self.text.len());
        let o = self.snap(o, o < self.cursor());
        self.selected = o..o;
        self.reversed = false;
        self.reveal = true;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let o = offset.min(self.text.len());
        let o = self.snap(o, o < self.cursor());
        if self.reversed {
            self.selected.start = o
        } else {
            self.selected.end = o
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.reveal = true;
        cx.notify();
    }

    /// One character back; an atom is one character.
    fn previous_boundary(&self, offset: usize) -> usize {
        if let Some((r, _)) = self.atoms().into_iter().find(|(r, _)| r.start < offset && offset <= r.end) {
            return r.start;
        }
        self.text.grapheme_indices(true).rev().find_map(|(i, _)| (i < offset).then_some(i)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        if let Some((r, _)) = self.atoms().into_iter().find(|(r, _)| r.start <= offset && offset < r.end) {
            return r.end;
        }
        self.text.grapheme_indices(true).find_map(|(i, _)| (i > offset).then_some(i)).unwrap_or(self.text.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        let before = &self.text[..offset];
        let trimmed = before.trim_end();
        trimmed.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0)
    }

    fn next_word(&self, offset: usize) -> usize {
        let after = &self.text[offset..];
        let skip = after.len() - after.trim_start().len();
        let rest = &after[skip..];
        offset + skip + rest.find(char::is_whitespace).unwrap_or(rest.len())
    }

    fn line_bounds(&self, offset: usize) -> Range<usize> {
        let start = self.text[..offset].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let end = self.text[offset..].find('\n').map(|i| offset + i).unwrap_or(self.text.len());
        start..end
    }

    /// The offset one visual row above (`dir` -1) or below (+1), keeping the goal column.
    fn vertical(&mut self, dir: i32) -> Option<usize> {
        let laid = self.laid.as_ref()?;
        let pos = position_in(laid, self.cursor())?;
        let x = *self.goal_x.get_or_insert(pos.x);
        let y = pos.y + laid.line_h * (dir as f32) + laid.line_h / 2.;
        if y < px(0.) {
            return Some(0);
        }
        if y > laid.line_h * laid.rows as f32 {
            return Some(self.text.len());
        }
        Some(index_in(laid, point(x, y)))
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(self.previous_boundary(self.cursor()), cx)
        } else {
            self.move_to(self.selected.start, cx)
        }
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.selected.end), cx)
        } else {
            self.move_to(self.selected.end, cx)
        }
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.previous_word(self.cursor()), cx)
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.next_word(self.cursor()), cx)
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(-1) {
            let g = self.goal_x;
            self.move_to(o, cx);
            self.goal_x = g;
        }
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(1) {
            let g = self.goal_x;
            self.move_to(o, cx);
            self.goal_x = g;
        }
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor()), cx)
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor()), cx)
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(-1) {
            self.select_to(o, cx)
        }
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(1) {
            self.select_to(o, cx)
        }
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }
    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_bounds(self.cursor()).start, cx)
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_bounds(self.cursor()).end, cx)
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds(self.cursor()).start, cx)
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds(self.cursor()).end, cx)
    }

    // Editing ------------------------------------------------------------------------------------

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let prev = self.previous_boundary(self.cursor());
            self.select_to(prev, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let prev = self.previous_word(self.cursor());
            self.select_to(prev, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn delete_line_left(&mut self, _: &DeleteLineLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let start = self.line_bounds(self.cursor()).start;
            self.select_to(start, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let next = self.next_boundary(self.cursor());
            self.select_to(next, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn newline(&mut self, _: &Newline, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.style.single_line {
            self.replace_in(None, "\n", true, cx)
        }
    }
    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextAreaEvent::Submit);
    }
    fn submit_now(&mut self, _: &SubmitNow, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextAreaEvent::SubmitNow);
    }
    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextAreaEvent::Escape);
    }
    /// Tab is the owner's only while it captures it (the composer, picking from an open menu); otherwise it goes on to
    /// the root's focus keys, so Tab leaves the box like any field (walk r2 finding 3: it was swallowed here).
    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        cx.propagate();
    }
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let files = item.as_ref().and_then(|i| i.entries.iter().find_map(|e| match e {
            ClipboardEntry::ExternalPaths(p) => Some(p.paths().to_vec()),
            _ => None,
        }));
        if let (Some(files), true) = (files, self.paths.is_some()) {
            return self.insert_paths(&files, window, cx);
        }
        if let Some(text) = item.and_then(|item| item.text()) {
            let text = if self.style.single_line { text.replace(['\r', '\n'], " ") } else { text.replace("\r\n", "\n") };
            self.replace_in(None, &text, true, cx);
        }
    }
    /// Dropped or pasted files at the caret, as the owner's words for them, set apart as a word.
    pub fn insert_paths(&mut self, files: &[std::path::PathBuf], _window: &mut Window, cx: &mut Context<Self>) {
        let Some(hook) = self.paths.clone() else { return };
        let words = hook(files, cx);
        if words.is_empty() {
            return;
        }
        let at = self.selected.start;
        let glue = self.text[..at].chars().last().is_some_and(|c| !c.is_whitespace());
        self.replace_in(None, &format!("{}{words} ", if glue { " " } else { "" }), true, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
        }
    }
    fn cut(&mut self, _: &Cut, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
            self.replace_in(None, "", true, cx)
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.undo(&mut self.text) {
            self.selected = clamp_range(&self.text, sel);
            self.reversed = false;
            self.marked = None;
            self.reveal = true;
            cx.emit(TextAreaEvent::Changed);
            cx.notify();
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.redo(&mut self.text) {
            self.selected = clamp_range(&self.text, sel);
            self.reversed = false;
            self.marked = None;
            self.reveal = true;
            cx.emit(TextAreaEvent::Changed);
            cx.notify();
        }
    }

    // Pointer ------------------------------------------------------------------------------------

    fn index_for_point(&self, p: Point<Pixels>) -> usize {
        let Some(laid) = self.laid.as_ref() else { return self.text.len() };
        if self.text.is_empty() {
            return 0;
        }
        let local = point(p.x - laid.bounds.left(), p.y - laid.bounds.top() + self.scroll);
        index_in(laid, local)
    }

    /// The token of the chip under `p`, if any.
    fn atom_at_point(&self, p: Point<Pixels>) -> Option<Range<usize>> {
        let laid = self.laid.as_ref()?;
        let local = point(p.x - laid.bounds.left(), p.y - laid.bounds.top() + self.scroll);
        laid.mirror.inside(shown_index_in(laid, local)).map(|s| s.stored.clone())
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.selecting = true;
        self.goal_x = None;
        window.focus(&self.focus, cx);
        let i = self.index_for_point(ev.position);
        let atom = self.atom_at_point(ev.position);
        if ev.modifiers.shift {
            self.select_to(i, cx)
        } else if let (Some(r), 1) = (atom, ev.click_count) {
            // A click on a chip selects it, as one character.
            self.selected = r;
            self.reversed = false;
            cx.notify();
        } else if ev.click_count >= 2 {
            let start = self.snap(self.previous_word(i.min(self.next_word(i))), true);
            let end = self.snap(self.next_word(start), false);
            self.selected = start..end;
            self.reversed = false;
            cx.notify();
        } else {
            self.move_to(i, cx)
        }
    }
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }
    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let i = self.index_for_point(ev.position);
            self.select_to(i, cx)
        }
    }
    fn on_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(laid) = self.laid.as_ref() else { return };
        let content = laid.line_h * laid.rows as f32;
        let max = (content - laid.bounds.size.height).max(px(0.));
        if max <= px(0.) {
            return;
        }
        let dy = ev.delta.pixel_delta(window.line_height()).y;
        self.scroll = (self.scroll - dy).clamp(px(0.), max);
        cx.stop_propagation();
        cx.notify();
    }

    // UTF-16 -------------------------------------------------------------------------------------

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = (0, 0);
        for ch in self.text.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }
    fn offset_to_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = (0, 0);
        for ch in self.text.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }
    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }
    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }
}

fn clamp_range(text: &str, r: Range<usize>) -> Range<usize> {
    let mut s = r.start.min(text.len());
    let mut e = r.end.min(text.len()).max(s);
    while !text.is_char_boundary(s) {
        s -= 1;
    }
    while !text.is_char_boundary(e) {
        e += 1;
    }
    s..e
}

fn rows_of(line: &WrappedLine) -> usize {
    line.wrap_boundaries.len() + 1
}

/// The caret position of text byte `offset` relative to the text's top-left (no scroll).
fn position_in(laid: &Laid, offset: usize) -> Option<Point<Pixels>> {
    shown_position_in(laid, laid.mirror.shown(offset))
}

/// The same for a byte offset in the shown text.
fn shown_position_in(laid: &Laid, offset: usize) -> Option<Point<Pixels>> {
    position_in_lines(&laid.lines, laid.line_h, offset)
}

fn position_in_lines(lines: &[(usize, WrappedLine)], line_h: Pixels, offset: usize) -> Option<Point<Pixels>> {
    let mut row = 0usize;
    let mut found = None;
    for (start, line) in lines {
        let len = line.len();
        if offset >= *start && offset <= start + len {
            found = Some((row, *start, line));
        }
        row += rows_of(line);
    }
    let (row, start, line) = found?;
    let p = line.position_for_index(offset - start, line_h)?;
    Some(point(p.x, p.y + line_h * row as f32))
}

/// `text` laid out with its atoms as chips (ticket 1043): no chip wider than the line, and a chip that would run past
/// the row's end starts the next row whole (the wrapper alone split its run and drew it past the edge).
#[allow(clippy::too_many_arguments)]
fn lay(
    text: &str,
    found: Vec<(Range<usize>, Atom)>,
    marked: Option<&Range<usize>>,
    names: (&[SharedString], Hsla),
    font: gpui::Font,
    size: Pixels,
    color: Hsla,
    wrap: Option<Pixels>,
    line_h: Pixels,
    window: &Window,
) -> (Mirror, Vec<(usize, WrappedLine)>) {
    let mut breaks = vec![false; found.len()];
    loop {
        let mirror = Mirror::build(text, found.clone(), &font, size, wrap, &breaks, window);
        let shown_marked = marked.map(|m| mirror.shown(m.start)..mirror.shown(m.end));
        let inked = (mention_ranges(&mirror.text, names.0), names.1);
        let lines = shape(&mirror.text, shown_marked.as_ref(), (&inked.0, inked.1), font.clone(), size, color, wrap, window);
        let Some(w) = wrap else { return (mirror, lines) };
        let over = mirror.slots.iter().position(|s| {
            s.lead == 0
                && position_in_lines(&lines, line_h, s.shown.start).is_some_and(|p| {
                    let end = position_in_lines(&lines, line_h, s.shown.end);
                    p.x > px(0.) && (end.is_none_or(|q| q.y != p.y) || p.x + s.width > w)
                })
        });
        match over {
            Some(i) if !breaks[i] => breaks[i] = true,
            _ => return (mirror, lines),
        }
    }
}

/// The text byte offset closest to `p` (relative to the text's top-left, scroll included); never inside an atom.
fn index_in(laid: &Laid, p: Point<Pixels>) -> usize {
    laid.mirror.stored(shown_index_in(laid, p))
}

/// The same in the shown text.
fn shown_index_in(laid: &Laid, p: Point<Pixels>) -> usize {
    let mut y = px(0.);
    for (start, line) in &laid.lines {
        let h = laid.line_h * rows_of(line) as f32;
        if p.y < y + h {
            let local = point(p.x.max(px(0.)), (p.y - y).max(px(0.)));
            let i = match line.closest_index_for_position(local, laid.line_h) {
                Ok(i) | Err(i) => i,
            };
            return start + i.min(line.len());
        }
        y += h;
    }
    laid.mirror.text.len()
}

impl EntityInputHandler for TextArea {
    fn text_for_range(&mut self, r: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = clamp_range(&self.text, self.range_from_utf16(&r));
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = clamp_range(&self.text, self.range_from_utf16(&r));
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new_text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.replace_in(r, new_text, false, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        new_text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let range = clamp_range(&self.text, range);
        let before = self.selected.clone();
        let removed = self.text[range.clone()].to_string();
        self.text.replace_range(range.clone(), new_text);
        self.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let start16 = self.offset_to_utf16(range.start);
        let len16 = new_text.encode_utf16().count();
        self.selected = new_selected
            .map(|s| self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16))))
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.reversed = false;
        self.reveal = true;
        self.history.push(range, &removed, new_text, before, self.selected.clone(), true);
        cx.emit(TextAreaEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(&mut self, r: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let laid = self.laid.as_ref()?;
        let range = self.range_from_utf16(&r);
        let a = position_in(laid, range.start)?;
        let b = position_in(laid, range.end).unwrap_or(a);
        let top = bounds.top() + a.y - self.scroll;
        Some(Bounds::new(point(bounds.left() + a.x, top), size((b.x - a.x).max(px(1.)), laid.line_h)))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let i = self.index_for_point(p);
        Some(self.offset_to_utf16(i))
    }
}

impl Render for TextArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // An overlay takes focus while the window draws, when focus cannot ask for a redraw, and the page around the
        // area may be a cached view: the area draws itself again once it loses focus, or its caret stays (walk round 2).
        if self.blurred.is_none() {
            self.blurred = Some(cx.on_blur(&self.focus, window, |_, _, cx| cx.notify()));
        }
        let focused = self.focus.is_focused(window);
        if focused && !self.was_focused {
            cx.emit(TextAreaEvent::Focused);
        }
        self.was_focused = focused;
        let t = cx.theme();
        div()
            .id(ElementId::Name(format!("text-area-{}", cx.entity_id()).into()))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .w_full()
            .text_size(u(self.style.size))
            .line_height(u(self.style.line))
            .text_color(t.text1)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_line_left))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::submit_now))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .when(self.paths.is_some(), |d| {
                d.on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.insert_paths(paths.paths(), window, cx)))
            })
            .child(AreaElement { area: cx.entity() })
    }
}

struct AreaElement {
    area: Entity<TextArea>,
}

struct Prepainted {
    lines: Vec<(usize, WrappedLine)>,
    line_h: Pixels,
    rows: usize,
    placeholder: bool,
    selection: Vec<Bounds<Pixels>>,
    caret: Option<Bounds<Pixels>>,
    scrollbar: Option<Bounds<Pixels>>,
    colors: (Hsla, Hsla, Hsla),
    mirror: Mirror,
    /// Each atom's chip, where it sits, and whether the selection holds it.
    chips: Vec<(AnyElement, Bounds<Pixels>, bool)>,
}

/// Each `@name` in `text` for a known name, its byte range: the name whole (the next character is not a letter or
/// digit), the longest name when one is the start of another.
pub fn mention_ranges(text: &str, names: &[SharedString]) -> Vec<Range<usize>> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('@').map(|i| from + i) {
        let rest = &text[at + 1..];
        let hit = names
            .iter()
            .filter(|n| !n.is_empty() && rest.starts_with(n.as_ref()) && !rest[n.len()..].chars().next().is_some_and(|c| c.is_alphanumeric()))
            .map(|n| n.len())
            .max();
        match hit {
            Some(len) => {
                out.push(at..at + 1 + len);
                from = at + 1 + len;
            }
            None => from = at + 1,
        }
    }
    out
}

/// The runs over `len` bytes: `base`, the IME marked range underlined, each inked range in its ink.
fn runs(len: usize, marked: Option<&Range<usize>>, inked: (&[Range<usize>], Hsla), base: TextRun) -> Vec<TextRun> {
    let marked = marked.filter(|m| m.end <= len && m.start < m.end);
    if marked.is_none() && inked.0.is_empty() {
        return vec![base];
    }
    let mut cuts = vec![0, len];
    cuts.extend(marked.iter().flat_map(|m| [m.start, m.end]));
    cuts.extend(inked.0.iter().flat_map(|r| [r.start.min(len), r.end.min(len)]));
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let ink = inked.0.iter().any(|r| r.start <= a && b <= r.end);
            let under = marked.is_some_and(|m| m.start <= a && b <= m.end);
            TextRun {
                len: b - a,
                color: if ink { inked.1 } else { base.color },
                underline: under.then(|| UnderlineStyle { color: Some(base.color), thickness: px(1.), wavy: false }),
                ..base.clone()
            }
        })
        .collect()
}

/// Shapes `text` (or the placeholder when empty) in `color`, underlining the IME marked range.
fn shape(
    text: &str,
    marked: Option<&Range<usize>>,
    inked: (&[Range<usize>], Hsla),
    font: gpui::Font,
    font_size: Pixels,
    color: Hsla,
    wrap: Option<Pixels>,
    window: &Window,
) -> Vec<(usize, WrappedLine)> {
    let runs = runs(text.len(), marked, inked, TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None, font_size: None });
    let shaped = window
        .text_system()
        .shape_text(SharedString::from(text.to_string()), font_size, &runs, wrap, None)
        .unwrap_or_default();
    let mut out = Vec::with_capacity(shaped.len());
    let mut start = 0usize;
    for line in shaped {
        let len = line.len();
        out.push((start, line));
        start += len + 1;
    }
    out
}

impl IntoElement for AreaElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for AreaElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let area = self.area.clone();
        let text_style = window.text_style();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let a = area.read(cx);
            let line_h = u(a.style.line);
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let font_size = u(a.style.size);
            let wrap = if a.style.single_line { None } else { width };
            let lines = if a.text.is_empty() {
                shape(&a.placeholder, None, (&[], text_style.color), text_style.font(), font_size, text_style.color, None, window)
            } else {
                lay(&a.text, a.atoms(), None, (&a.names, text_style.color), text_style.font(), font_size, text_style.color, wrap, line_h, window).1
            };
            let rows: usize = lines.iter().map(|(_, l)| rows_of(l)).sum::<usize>().max(1);
            let shown_rows = rows.clamp(1, a.style.max_lines.max(1));
            size(width.unwrap_or(px(0.)), line_h * shown_rows as f32)
        });
        let _ = cx;
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let t = cx.theme().clone();
        let text_style = window.text_style();
        let (text, placeholder_text, short, marked, style, cursor, selected, found, names) = {
            let a = self.area.read(cx);
            (a.text.clone(), a.placeholder.to_string(), a.placeholder_short.clone(), a.marked.clone(), a.style, a.cursor(), a.selected.clone(), a.atoms(), a.names.clone())
        };
        let hint_ink = if self.area.read(cx).placeholder_secondary { t.text2 } else { t.text3 };
        let line_h = u(style.line);
        let font_size = u(style.size);
        let placeholder = text.is_empty();
        let wrap = if style.single_line { None } else { Some(bounds.size.width) };
        let (mirror, lines) = if placeholder {
            // The placeholder is one line: in a narrow column it never wraps and grows the box.
            let whole = shape(&placeholder_text, None, (&[], hint_ink), text_style.font(), font_size, hint_ink, None, window);
            let short = short.filter(|_| whole.iter().any(|(_, l)| l.unwrapped_layout.width > bounds.size.width));
            self.area.update(cx, |a, _| a.short_shown = short.is_some());
            (Mirror::plain(&text), short.map_or(whole, |s| shape(&s, None, (&[], hint_ink), text_style.font(), font_size, hint_ink, None, window)))
        } else {
            lay(&text, found, marked.as_ref(), (&names, t.primary), text_style.font(), font_size, text_style.color, wrap, line_h, window)
        };
        let rows: usize = lines.iter().map(|(_, l)| rows_of(l)).sum::<usize>().max(1);
        let laid = Laid { lines, bounds, line_h, rows, mirror };

        // Keep the caret in view after an edit or a move; clamp a wheel scroll.
        let content = line_h * rows as f32;
        let max_scroll = (content - bounds.size.height).max(px(0.));
        let caret_pos = if placeholder { Some(point(px(0.), px(0.))) } else { position_in(&laid, cursor) };
        let scroll = self.area.update(cx, |a, _| {
            if a.reveal {
                if let Some(p) = caret_pos {
                    if p.y < a.scroll {
                        a.scroll = p.y;
                    } else if p.y + line_h > a.scroll + bounds.size.height {
                        a.scroll = p.y + line_h - bounds.size.height;
                    }
                }
                a.reveal = false;
            }
            a.scroll = a.scroll.clamp(px(0.), max_scroll);
            a.rows = rows;
            a.scroll
        });

        let origin = point(bounds.left(), bounds.top() - scroll);
        let caret_h = (font_size + px(4.)).min(line_h);
        let caret = caret_pos.filter(|_| selected.is_empty()).map(|p| {
            Bounds::new(point(origin.x + p.x, origin.y + p.y + (line_h - caret_h) / 2.), size(u(1.5).max(px(1.)), caret_h))
        });
        let held = selected.clone();
        let selected = laid.mirror.shown(selected.start)..laid.mirror.shown(selected.end);
        let mut selection = Vec::new();
        if !selected.is_empty() && !placeholder {
            let mut row0 = 0usize;
            for (start, line) in &laid.lines {
                let starts: Vec<usize> = std::iter::once(0)
                    .chain(line.wrap_boundaries.iter().map(|b| line.runs()[b.run_ix].glyphs[b.glyph_ix].index))
                    .collect();
                for (ri, rs) in starts.iter().enumerate() {
                    let re = starts.get(ri + 1).copied().unwrap_or(line.len());
                    let (gs, ge) = (start + rs, start + re);
                    let (s, e) = (selected.start.max(gs), selected.end.min(ge));
                    let spans_newline = selected.end > ge && ri + 1 == starts.len() && selected.start <= ge;
                    if s < e || spans_newline {
                        let x0 = line.unwrapped_layout.x_for_index(*rs);
                        let xs = line.unwrapped_layout.x_for_index(s.max(gs) - start) - x0;
                        let mut xe = line.unwrapped_layout.x_for_index(e.min(ge) - start) - x0;
                        if spans_newline {
                            xe += u(5.);
                        }
                        let y = origin.y + line_h * (row0 + ri) as f32;
                        selection.push(Bounds::new(point(origin.x + xs, y), size((xe - xs).max(px(1.)), line_h)));
                    }
                }
                row0 += starts.len();
            }
        }
        let scrollbar = (max_scroll > px(0.)).then(|| {
            let h = bounds.size.height * (bounds.size.height / content);
            let y = bounds.top() + (bounds.size.height - h) * (scroll / max_scroll);
            Bounds::new(point(bounds.right() + u(6.), y), size(u(3.), h))
        });
        // Each atom's chip over its run (a run the wrap split draws on its first row).
        let chip_h = u((style.line - 1.).min(22.));
        let mask = ContentMask { bounds: Bounds::new(bounds.origin, size(bounds.size.width + u(12.), bounds.size.height)) };
        let mut chips = Vec::new();
        let labels: Vec<SharedString> = laid.mirror.slots.iter().map(|s| s.atom.label.clone()).collect();
        let entrances = self.area.update(cx, |a, _| a.chip_entrances(&labels));
        for (n, s) in laid.mirror.slots.iter().enumerate() {
            let Some(p) = shown_position_in(&laid, s.shown.start + s.lead) else { continue };
            let run = shown_position_in(&laid, s.shown.end).filter(|q| q.y == p.y).map_or(s.width, |q| q.x - p.x);
            let w = run - u(2. * atoms::MARGIN);
            let at = point(origin.x + p.x + u(atoms::MARGIN), origin.y + p.y + (line_h - chip_h) / 2.);
            let area = self.area.downgrade();
            let remove = move |_: &mut Window, cx: &mut App| {
                area.update(cx, |a, cx| a.remove_atom(n, cx)).ok();
            };
            let alpha = entrances.get(n).map_or(1.0, |tr| tr.tick(window, cx));
            let mut el = atoms::chip(self.area.entity_id().as_u64(), n, &s.atom, w, chip_h, font_size - u(1.), alpha, remove, window, cx);
            window.with_content_mask(Some(mask), |window| {
                el.prepaint_as_root(at, size(w, chip_h).map(AvailableSpace::Definite), window, cx)
            });
            let in_selection = !held.is_empty() && held.start <= s.stored.start && s.stored.end <= held.end;
            chips.push((el, Bounds::new(at, size(w, chip_h)), in_selection));
        }
        // A held chip draws its own rounded tint: the selection's band leaves its run.
        for (_, b, _) in chips.iter().filter(|c| c.2) {
            let (l, r) = (b.left() - u(atoms::MARGIN), b.right() + u(atoms::MARGIN));
            selection = selection
                .into_iter()
                .flat_map(|s| {
                    if b.top() >= s.bottom() || b.bottom() <= s.top() || r <= s.left() || l >= s.right() {
                        return vec![s];
                    }
                    let left = (l > s.left()).then(|| Bounds::new(s.origin, size(l - s.left(), s.size.height)));
                    let right = (r < s.right()).then(|| Bounds::new(point(r, s.top()), size(s.right() - r, s.size.height)));
                    left.into_iter().chain(right).collect()
                })
                .collect();
        }
        let Laid { lines, mirror, .. } = laid;
        Prepainted {
            lines,
            line_h,
            rows,
            placeholder,
            selection,
            caret,
            scrollbar,
            colors: (t.text1.opacity(0.14), t.text1, t.text3.opacity(0.5)),
            mirror,
            chips,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        pre: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus, staged_focus) = (self.area.read(cx).focus.clone(), self.area.read(cx).staged_focus);
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.area.clone()), cx);
        let scroll = self.area.read(cx).scroll;
        let (sel_color, caret_color, bar_color) = pre.colors;
        let mask = ContentMask { bounds: Bounds::new(bounds.origin, size(bounds.size.width + u(12.), bounds.size.height)) };
        window.with_content_mask(Some(mask), |window| {
            #[cfg(test)]
            {
                let seen = (window.content_mask().bounds, pre.lines.iter().map(|(_, l)| l.unwrapped_layout.width).fold(px(0.), |a, b| a.max(b)));
                self.area.update(cx, |a, _| a.drawn = Some(seen));
            }
            for b in pre.selection.drain(..) {
                window.paint_quad(fill(b, sel_color));
            }
            let mut y = bounds.top() - scroll;
            for (_, line) in &pre.lines {
                let h = pre.line_h * rows_of(line) as f32;
                if y + h >= bounds.top() && y <= bounds.bottom() {
                    line.paint(point(bounds.left(), y), pre.line_h, TextAlign::Left, None, window, cx).ok();
                }
                y += h;
            }
            for (chip, at, selected) in pre.chips.iter_mut() {
                chip.paint(window, cx);
                if *selected {
                    window.paint_quad(fill(*at, sel_color).corner_radii(u(6.)));
                }
            }
            if focus.is_focused(window) || staged_focus {
                if let Some(c) = pre.caret.take() {
                    window.paint_quad(fill(c, caret_color));
                }
            }
        });
        if let Some(b) = pre.scrollbar.take() {
            window.paint_quad(fill(b, bar_color).corner_radii(u(1.5)));
        }
        let _ = (pre.rows, pre.placeholder);
        let lines = std::mem::take(&mut pre.lines);
        let mirror = std::mem::take(&mut pre.mirror);
        let line_h = pre.line_h;
        let rows = pre.rows;
        self.area.update(cx, |a, _| a.laid = Some(Laid { lines, bounds, line_h, rows, mirror }));
    }
}

/// A text area as an element (the entity renders itself).
pub fn area_element(area: &Entity<TextArea>) -> AnyElement {
    area.clone().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn themed(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
    }

    /// A known "@name" in the chat box reads in the mention ink (the link colour, as the channels draw it); an "@" before
    /// a name nobody has, or a known name run into more letters, stays the text's ink.
    #[test]
    fn a_known_mention_takes_the_link_ink_and_an_unknown_one_stays_text() {
        let names: Vec<SharedString> = vec!["Lead".into(), "Priya".into(), "Priya Shah".into()];
        let text = "@Lead ask @foo and @Priya Shah, not @Leader";
        let found = mention_ranges(text, &names);
        let words: Vec<&str> = found.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(words, ["@Lead", "@Priya Shah"], "known names, the longest, whole words only");
        let (ink, base) = (gpui::blue(), gpui::black());
        let font = gpui::font("Inter");
        let runs = runs(text.len(), None, (&found, ink), TextRun { len: text.len(), font, color: base, background_color: None, underline: None, strikethrough: None, font_size: None });
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), text.len(), "the runs cover the text");
        let mut at = 0;
        for r in &runs {
            let piece = &text[at..at + r.len];
            let want = if piece == "@Lead" || piece == "@Priya Shah" { ink } else { base };
            assert_eq!(r.color, want, "{piece:?} in the right ink");
            at += r.len;
        }
        assert!(mention_ranges("@foo", &names).is_empty(), "an unknown name stays text");
    }

    /// BRAND 19: a chosen name becomes a mention chip over 120 ms. The chips already there when the area first lays
    /// out are at rest; a second chip of the same name is a new one; one taken out and put back comes in again.
    #[gpui::test]
    fn a_new_mention_chip_comes_in_and_the_ones_already_there_rest(cx: &mut TestAppContext) {
        themed(cx);
        let area = cx.new(|cx| TextArea::new("x", AreaStyle::MESSAGE, cx));
        crate::motion::set_virtual_now(Some(std::time::Instant::now()));
        let first = area.update(cx, |a, _| a.chip_entrances(&["Riley".into()]));
        assert!(!first[0].active(), "a chip there from the start rests");
        let next = area.update(cx, |a, _| a.chip_entrances(&["Riley".into(), "Bo".into()]));
        assert!(!next[0].active(), "Riley stays at rest");
        assert!(next[1].active(), "Bo, just chosen, comes in");
        let twice = area.update(cx, |a, _| a.chip_entrances(&["Riley".into(), "Riley".into(), "Bo".into()]));
        assert!(!twice[0].active() && twice[1].active(), "a second Riley is a new chip");
        let _ = area.update(cx, |a, _| a.chip_entrances(&["Bo".into()]));
        let back = area.update(cx, |a, _| a.chip_entrances(&["Riley".into(), "Bo".into()]));
        assert!(back[0].active(), "Riley taken out and put back comes in again");
        crate::motion::set_virtual_now(None);
    }

    fn area(cx: &mut TestAppContext, text: &str) -> Entity<TextArea> {
        cx.update(|cx| {
            cx.new(|cx| {
                let mut a = TextArea::new("Message", AreaStyle::MESSAGE, cx);
                a.set_text(text, cx);
                a
            })
        })
    }

    #[gpui::test]
    fn typing_replaces_the_selection_and_reports_changes(cx: &mut TestAppContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("Message", AreaStyle::MESSAGE, cx));
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = events.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, e: &TextAreaEvent, _| log.borrow_mut().push(e.clone())).detach();
        });
        view.update_in(cx, |a, window, cx| {
            a.replace_text_in_range(None, "Hello", window, cx);
            assert_eq!(a.text(), "Hello");
            assert_eq!(a.cursor(), 5);
            a.set_selected_text_range(0..5, window, cx);
            a.replace_text_in_range(None, "Hi", window, cx);
            assert_eq!(a.text(), "Hi");
        });
        cx.run_until_parked();
        assert_eq!(events.borrow().iter().filter(|e| **e == TextAreaEvent::Changed).count(), 2);
    }

    #[gpui::test]
    fn ime_composition_marks_then_commits(cx: &mut TestAppContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("", AreaStyle::MESSAGE, cx));
        view.update_in(cx, |a, window, cx| {
            a.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            assert_eq!(a.marked_text_range(window, cx), Some(0..2));
            a.replace_and_mark_text_in_range(None, "\u{4f60}", Some(1..1), window, cx);
            assert_eq!(a.text(), "\u{4f60}");
            a.replace_text_in_range(None, "\u{4f60}\u{597d}", window, cx);
            assert_eq!(a.text(), "\u{4f60}\u{597d}");
            assert_eq!(a.marked_text_range(window, cx), None);
            assert_eq!(a.text_length_utf16(window, cx), Some(2));
        });
    }

    #[gpui::test]
    fn shift_enter_breaks_the_line_and_enter_submits(cx: &mut TestAppContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("", AreaStyle::MESSAGE, cx));
        let submitted = std::rc::Rc::new(std::cell::Cell::new(0));
        let s = submitted.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, e: &TextAreaEvent, _| {
                if *e == TextAreaEvent::Submit {
                    s.set(s.get() + 1)
                }
            })
            .detach();
        });
        view.update_in(cx, |a, window, cx| {
            a.replace_text_in_range(None, "one", window, cx);
            a.newline(&Newline, window, cx);
            a.replace_text_in_range(None, "two", window, cx);
            a.submit(&Submit, window, cx);
            assert_eq!(a.text(), "one\ntwo");
            a.style.single_line = true;
            a.newline(&Newline, window, cx);
            assert_eq!(a.text(), "one\ntwo", "single-line areas ignore Shift+Enter");
        });
        cx.run_until_parked();
        assert_eq!(submitted.get(), 1);
    }

    fn file_atoms() -> AtomHook {
        std::rc::Rc::new(|tok: &str| {
            tok.strip_prefix("[[+").and_then(|s| s.strip_suffix("]]")).map(|n| Atom { icon: "file", label: n.to_string().into(), tone: Default::default(), removable: true })
        })
    }

    fn atom_area<'a>(cx: &'a mut TestAppContext, text: &'static str, hook: Option<AtomHook>) -> (Entity<TextArea>, &'a mut gpui::VisualTestContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let mut a = TextArea::new("", AreaStyle::MESSAGE, cx);
            a.set_atoms(hook, cx);
            a.set_text(text, cx);
            a
        });
        draw(cx);
        (view, cx)
    }

    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    /// Owner, Nov 5 2026 (composer chips, the old app's composer-tools): an atom is one character for the caret, the
    /// selection, Backspace and Delete, and copying it keeps its token.
    #[gpui::test]
    fn an_atom_is_one_character_for_the_caret_selection_and_deletion(cx: &mut TestAppContext) {
        let (view, cx) = atom_area(cx, "ab [[+x.csv]] cd", Some(file_atoms()));
        view.update_in(cx, |a, window, cx| {
            assert_eq!(a.atoms().len(), 1);
            a.move_to(3, cx);
            a.right(&Right, window, cx);
            assert_eq!(a.cursor(), 13, "Right steps over the chip");
            a.left(&Left, window, cx);
            assert_eq!(a.cursor(), 3, "Left steps back over it");
            a.move_to(8, cx);
            assert_eq!(a.cursor(), 13, "the caret never lands inside a chip");
            a.word_left(&WordLeft, window, cx);
            assert_eq!(a.cursor(), 3, "a word move stops at its edge");
            a.move_to(13, cx);
            a.select_left(&SelectLeft, window, cx);
            assert_eq!(a.selection(), 3..13, "Shift+Left selects the whole chip");
            a.copy(&Copy, window, cx);
            a.move_to(16, cx);
            a.paste(&Paste, window, cx);
            assert_eq!(a.text(), "ab [[+x.csv]] cd[[+x.csv]]", "copy and paste keep the token");
            assert_eq!(a.atoms().len(), 2, "and the pasted token is a chip again");
            a.backspace(&Backspace, window, cx);
            assert_eq!(a.text(), "ab [[+x.csv]] cd", "Backspace takes the whole chip");
            a.move_to(3, cx);
            a.delete(&Delete, window, cx);
            assert_eq!(a.text(), "ab  cd", "Delete takes the whole chip");
        });
        assert_eq!(cx.read_from_clipboard().and_then(|i| i.text()).as_deref(), Some("[[+x.csv]]"));
    }

    /// The chip draws over its token's place on the line (narrower than the token's text here), the caret sits beside
    /// it, a click selects it, and its x takes the token (and the space after it) out.
    #[gpui::test]
    fn an_atom_draws_as_a_chip_that_a_click_selects_and_its_x_removes(cx: &mut TestAppContext) {
        let (view, cx) = atom_area(cx, "see [[+plan.pdf]] now", Some(file_atoms()));
        let chip = cx.debug_bounds("text-atom-0").expect("the chip draws");
        let caret = view.update_in(cx, |a, window, cx| {
            let edge = a.bounds_for_range(17..17, Bounds::default(), window, cx).expect("laid out");
            a.move_to(17, cx);
            edge
        });
        assert!(caret.left() >= chip.right() && caret.left() - chip.right() <= px(2.), "the caret right beside the chip: {caret:?} {chip:?}");
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        assert_eq!(view.read_with(cx, |a, _| a.selection()), 4..17, "a click on the chip selects it");
        draw(cx);
        let x = cx.debug_bounds("text-atom-x-0").expect("its x");
        cx.simulate_click(x.center(), gpui::Modifiers::none());
        assert_eq!(view.read_with(cx, |a, _| a.text().to_string()), "see now");
        draw(cx);
        assert!(cx.debug_bounds("text-atom-0").is_none());
    }

    /// Ticket 1043 (owner walkthrough, Nov 12: "research is cut off"): each chip's label box is at least its name's
    /// width, short or long, so the name draws in full with no ellipsis.
    #[gpui::test]
    fn a_chip_name_short_or_long_is_drawn_in_full(cx: &mut TestAppContext) {
        let (view, cx) = atom_area(cx, "see [[+Research]] and [[+Research every region and compare the quarterly numbers]] now", Some(file_atoms()));
        let names = ["Research", "Research every region and compare the quarterly numbers"];
        let widths = view.update_in(cx, |a, window, _| {
            let font = window.text_style().font();
            let size = u(a.style.size) - u(1.);
            names.map(|n| {
                let run = gpui::TextRun { len: n.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
                window.text_system().shape_line(n.into(), size, &[run], None).width
            })
        });
        for (i, w) in widths.into_iter().enumerate() {
            let label = cx.debug_bounds(Box::leak(format!("text-atom-label-{i}").into_boxed_str())).expect("the chip's label draws");
            assert!(label.size.width >= w, "chip {i} ({}) cut: label box {:?}, name {w:?}", names[i], label.size.width);
        }
    }

    /// No hook, no atoms: a planted token is its characters (the control); the same text with a hook is a chip.
    #[gpui::test]
    fn a_token_with_no_hook_draws_as_text(cx: &mut TestAppContext) {
        let (view, cx) = atom_area(cx, "ab [[+x.csv]] cd", None);
        assert!(cx.debug_bounds("text-atom-0").is_none(), "no chip without a hook");
        view.update_in(cx, |a, window, cx| {
            assert!(a.atoms().is_empty());
            a.move_to(3, cx);
            a.right(&Right, window, cx);
            assert_eq!(a.cursor(), 4, "the caret walks through its characters");
            a.set_atoms(Some(file_atoms()), cx);
        });
        draw(cx);
        assert!(cx.debug_bounds("text-atom-0").is_some(), "the same token with a hook is a chip");
    }

    /// A file pasted or dropped on the area goes in at the caret as the owner's words for it (set apart as a word);
    /// with no paths hook a pasted file stays its path text and nothing takes a drop.
    #[gpui::test]
    fn a_pasted_or_dropped_file_goes_in_as_the_owners_token(cx: &mut TestAppContext) {
        let (view, cx) = atom_area(cx, "Compare", Some(file_atoms()));
        let files = |p: &str| ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![std::path::PathBuf::from(p)].into()))] };
        cx.write_to_clipboard(files("plan.pdf"));
        view.update_in(cx, |a, window, cx| {
            a.paste(&Paste, window, cx);
            assert_eq!(a.text(), "Compareplan.pdf", "no hook: the path's text");
            a.set_text("Compare", cx);
            a.set_paths(Some(std::rc::Rc::new(|ps: &[std::path::PathBuf], _: &mut App| {
                ps.iter().map(|p| format!("[[+{}]]", p.file_name().unwrap().to_string_lossy())).collect::<Vec<_>>().join(" ")
            })));
            a.paste(&Paste, window, cx);
            assert_eq!(a.text(), "Compare [[+plan.pdf]] ");
            assert_eq!(a.atoms().len(), 1);
        });
        draw(cx);
        let at = point(px(4.), px(8.));
        let paths = ExternalPaths(vec![std::path::PathBuf::from("C:/w/notes.txt")].into());
        cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths });
        cx.simulate_event(gpui::FileDropEvent::Submit { position: at });
        assert_eq!(view.read_with(cx, |a, _| a.text().to_string()), "Compare [[+plan.pdf]] [[+notes.txt]] ", "a drop goes in the same way");
    }

    /// Undo takes a word back at a time (never a letter) and redo puts it back; a new edit after an
    /// undo clears the redo stack.
    #[gpui::test]
    fn undo_takes_back_a_word_and_redo_puts_it_back(cx: &mut TestAppContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("", AreaStyle::MESSAGE, cx));
        cx.update(|window, cx| window.focus(&view.read(cx).focus.clone(), cx));
        cx.simulate_input("hello world");
        view.update_in(cx, |a, window, cx| {
            a.undo(&Undo, window, cx);
            assert_eq!(a.text(), "hello ", "an undo takes a word, not a letter");
            a.undo(&Undo, window, cx);
            assert_eq!(a.text(), "");
            a.redo(&Redo, window, cx);
            assert_eq!(a.text(), "hello ");
            a.redo(&Redo, window, cx);
            assert_eq!(a.text(), "hello world");
            a.undo(&Undo, window, cx);
            a.undo(&Undo, window, cx);
        });
        cx.simulate_input("hi");
        view.update_in(cx, |a, window, cx| {
            a.redo(&Redo, window, cx);
            assert_eq!(a.text(), "hi", "a new edit clears the redo stack");
        });
    }

    /// A paste, a cut and a newline never join the word being typed: each is one undo step.
    #[gpui::test]
    fn a_paste_a_cut_and_a_newline_are_each_one_undo_step(cx: &mut TestAppContext) {
        themed(cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("", AreaStyle::MESSAGE, cx));
        cx.update(|window, cx| window.focus(&view.read(cx).focus.clone(), cx));
        cx.write_to_clipboard(ClipboardItem::new_string("two words".into()));
        cx.simulate_input("one ");
        view.update_in(cx, |a, window, cx| {
            a.paste(&Paste, window, cx);
            assert_eq!(a.text(), "one two words");
            a.undo(&Undo, window, cx);
            assert_eq!(a.text(), "one ", "the whole paste goes at once");
            a.redo(&Redo, window, cx);
            a.newline(&Newline, window, cx);
            assert_eq!(a.text(), "one two words\n");
            a.undo(&Undo, window, cx);
            assert_eq!(a.text(), "one two words", "a newline is its own step");
            a.select_all(&SelectAll, window, cx);
            a.cut(&Cut, window, cx);
            assert_eq!(a.text(), "");
            a.undo(&Undo, window, cx);
            assert_eq!(a.text(), "one two words", "a cut is its own step");
        });
    }

    #[gpui::test]
    fn word_and_line_moves(cx: &mut TestAppContext) {
        let a = area(cx, "free tier\nthree seats");
        cx.update(|cx| {
            a.update(cx, |a, cx| {
                assert_eq!(a.previous_word(9), 5);
                assert_eq!(a.next_word(0), 4);
                assert_eq!(a.line_bounds(12), 10..21);
                a.replace_range(0..4, "paid", cx);
                assert_eq!(a.text(), "paid tier\nthree seats");
                assert_eq!(a.cursor(), 4);
                a.insert("!", cx);
                assert_eq!(a.text(), "paid! tier\nthree seats");
            })
        });
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use gpui::{OperatingSystem, TestAppContext};

    #[gpui::test]
    fn every_binding_parses(cx: &mut TestAppContext) {
        cx.update(super::bind_keys);
    }

    /// Forces the OS the bindings and keystrokes follow, so a Windows run covers the macOS table
    /// and a macOS run the Windows one.
    fn on(os: OperatingSystem, cx: &mut TestAppContext) {
        let mut info = cx.update(|cx| cx.platform_info());
        info.os = os;
        cx.set_platform_info(info);
        cx.update(|cx| {
            crate::theme::init(cx);
            bind_keys(cx);
        });
    }

    /// Walk round 2, finding 16: the chat box behind the open palette kept drawing its caret. The overlay layer takes
    /// focus while the window draws, when focus cannot ask for a redraw, and the page the box is in is a cached view:
    /// nothing drew the box again. An area that loses focus draws itself again, without its caret.
    #[gpui::test]
    fn an_area_in_a_cached_page_drops_its_caret_when_an_overlay_takes_focus(cx: &mut TestAppContext) {
        struct Page {
            area: Entity<TextArea>,
        }
        impl Render for Page {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let page = gpui::AnyView::from(self.area.clone()).cached(gpui::StyleRefinement::default().size_full());
                div().size_full().child(page).child(crate::overlays::layer(cx))
            }
        }
        cx.update(crate::theme::init);
        let (page, cx) = cx.add_window_view(|_, cx| Page { area: cx.new(|cx| TextArea::new("", AreaStyle::MESSAGE, cx)) });
        let area = page.read_with(cx, |p, _| p.area.clone());
        let frame = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&area.read(cx).focus.clone(), cx));
        frame(cx);
        assert!(area.read_with(cx, |a, _| a.was_focused), "drawn focused");
        cx.update(|window, cx| {
            let sheet = crate::overlays::Overlay::sheet("s", 60., 300., |_, _| div().h(u(40.)).into_any_element());
            crate::overlays::open(sheet, window, cx)
        });
        for _ in 0..3 {
            frame(cx);
            cx.run_until_parked();
        }
        assert!(!cx.update(|window, cx| area.read(cx).focus.is_focused(window)), "the overlay took focus");
        assert!(!area.read_with(cx, |a, _| a.was_focused), "and the box drew again without its caret");
    }

    /// Types `keys` into a focused area holding `text` (caret at the end); returns (text, caret).
    fn edit(cx: &mut TestAppContext, text: &str, keys: &str) -> (String, usize) {
        let text = text.to_string();
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let mut a = TextArea::new("", AreaStyle::MESSAGE, cx);
            a.set_text(text, cx);
            a
        });
        cx.update(|window, cx| window.focus(&view.read(cx).focus.clone(), cx));
        cx.run_until_parked();
        cx.simulate_keystrokes(keys);
        view.read_with(cx, |a, _| (a.text().to_string(), a.cursor()))
    }

    #[gpui::test]
    fn windows_editing_keys(cx: &mut TestAppContext) {
        on(OperatingSystem::Windows, cx);
        let k = crate::platform::edit_keys(false);
        assert_eq!(edit(cx, "free tier", k.word_left), ("free tier".into(), 5), "Ctrl+Left moves a word");
        assert_eq!(edit(cx, "free tier", &format!("home {}", k.word_right)), ("free tier".into(), 4), "Ctrl+Right moves a word");
        assert_eq!(edit(cx, "free tier", k.delete_word_left), ("free ".into(), 5), "Ctrl+Backspace deletes a word");
    }

    #[gpui::test]
    fn mac_editing_keys(cx: &mut TestAppContext) {
        on(OperatingSystem::Mac, cx);
        let k = crate::platform::edit_keys(true);
        assert_eq!(edit(cx, "free tier", k.word_left), ("free tier".into(), 5), "Option+Left moves a word");
        assert_eq!(edit(cx, "free tier", &format!("home {}", k.word_right)), ("free tier".into(), 4), "Option+Right moves a word");
        assert_eq!(edit(cx, "free tier", k.delete_word_left), ("free ".into(), 5), "Option+Backspace deletes a word");
        assert_eq!(edit(cx, "one
free tier", k.line_start.unwrap()), ("one
free tier".into(), 4), "Cmd+Left goes to the line start");
        assert_eq!(edit(cx, "free tier", &format!("home {}", k.line_end.unwrap())), ("free tier".into(), 9), "Cmd+Right goes to the line end");
        assert_eq!(edit(cx, "one
free tier", k.delete_line_left.unwrap()), ("one
".into(), 4), "Cmd+Backspace deletes to the line start");
    }

    /// Types "hello world" into a focused area, then presses `keys`; returns the text.
    fn typed(cx: &mut TestAppContext, os: OperatingSystem, keys: &str) -> String {
        on(os, cx);
        let (view, cx) = cx.add_window_view(|_, cx| TextArea::new("", AreaStyle::MESSAGE, cx));
        cx.update(|window, cx| window.focus(&view.read(cx).focus.clone(), cx));
        cx.simulate_input("hello world");
        cx.simulate_keystrokes(keys);
        view.read_with(cx, |a, _| a.text().to_string())
    }

    /// Cmd+Z undoes and Cmd+Shift+Z redoes on a Mac; on Windows Ctrl+Z undoes and Ctrl+Y or
    /// Ctrl+Shift+Z redoes.
    #[gpui::test]
    fn undo_and_redo_keys(cx: &mut TestAppContext) {
        assert_eq!(typed(cx, OperatingSystem::Mac, "cmd-z"), "hello ", "Cmd+Z takes a word back");
        assert_eq!(typed(cx, OperatingSystem::Mac, "cmd-z cmd-shift-z"), "hello world", "Cmd+Shift+Z puts it back");
        assert_eq!(typed(cx, OperatingSystem::Windows, "ctrl-z"), "hello ", "Ctrl+Z takes a word back");
        assert_eq!(typed(cx, OperatingSystem::Windows, "ctrl-z ctrl-y"), "hello world", "Ctrl+Y puts it back");
        assert_eq!(typed(cx, OperatingSystem::Windows, "ctrl-z ctrl-shift-z"), "hello world", "Ctrl+Shift+Z puts it back too");
    }
}
