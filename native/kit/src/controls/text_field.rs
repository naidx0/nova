//! An editable single-line field (COMPONENTS E "Text input", the typing state): the platform input
//! handler (so IME, dead keys and the emoji palette work), a caret, selection by shift-arrows, mouse
//! drag and select-all, cut, copy and paste. It draws only the text line; the caller draws the box
//! around it (border, fill, padding), so one field serves the outlined input, the pill describe
//! input and the borderless value cells in settings rows.
//!
//! The field is an entity: the owner keeps it, reads `text()`, and hears Enter through `on_submit`.
//!
//! A key or token field is [`TextField::secure`] (#846): one bullet per character on screen, to the platform's text
//! input client and to assistive technology; copy and cut do nothing; there is no undo history, no drag source; and
//! its buffer is zeroed past the text after every edit and whole when the text is replaced or the field drops. On
//! macOS the field holds secure keyboard entry while it has focus in the key window (#883).
//!
//! What is zeroed and what is not (#969). Zeroed: every copy of a paste the field makes or is handed (the text it
//! reads, the line it builds from it, its own buffer). In the macOS app the field reads the pasteboard itself
//! (`secure_input::paste_source`), so those are the only copies on this process's Rust heap. NOT zeroed:
//! - the system's own: the pasteboard still holds what was copied, and the NSData AppKit hands the read is the
//!   system's to free;
//! - where the field asks the UI library for the clipboard instead (Windows, and a field in a test), whatever that
//!   reader copies before it hands the item over. The macOS one (gpui-pre-macos `src/pasteboard.rs`,
//!   `data_for_type`) frees a whole copy of the text as it is, which is why the app does not use it here;
//! - typed characters: the UI library hands each keystroke over as a string of its own, one character long, and
//!   frees it as it is.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, div, fill, point, px, relative, size, App, Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, CursorStyle,
    Element, ElementId, ElementInputHandler, Entity, EntityId, EntityInputHandler, FocusHandle, Focusable, Global,
    GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, ShapedLine, SharedString,
    StatefulInteractiveElement, Style, Styled, Subscription, TextAlign, TextRun, TruncateFrom, UTF16Selection, UnderlineStyle, Window,
    WindowId,
};

use zeroize::Zeroizing;

use crate::theme::ActiveTheme;
use crate::typeface::{Role, MONO};
use crate::units::u;

actions!(text_field, [Backspace, Delete, Left, Right, SelectLeft, SelectRight, SelectAll, Home, End, Paste, Cut, Copy, Undo, Redo, Submit, Cancel]);

const CONTEXT: &str = "TextField";

/// What a long field ends in while it does not have focus.
const ELLIPSIS: &str = "\u{2026}";

/// What a secure field draws for each character (U+2022, as the system's own password fields).
const BULLET: &str = "\u{2022}";

/// Zeroes the buffer past the text: what an edit or a clear left behind there (#846). `black_box` keeps the
/// compiler from dropping the writes to a buffer that is about to be freed.
fn zero_spare(s: &mut String) {
    let mut bytes = std::mem::take(s).into_bytes();
    bytes.spare_capacity_mut().fill(std::mem::MaybeUninit::new(0));
    *s = String::from_utf8(std::hint::black_box(bytes)).unwrap_or_default();
}

/// Empties `s` and zeroes its whole buffer.
fn wipe(s: &mut String) {
    s.clear();
    zero_spare(s);
}

/// macOS secure keyboard entry (#883): while a secure field has focus in the key window, the system gives keystrokes
/// to this app alone, so other apps' event taps and input-method candidate windows never see a key being typed.
/// The system counts the enables of a process, so one field at a time holds the single enable and every enable is
/// paired with one disable. The holder is a field in a window (#969): the same field drawn in another window does
/// not give it back, and the window closing does. Nothing reaches the system until the app arms it at launch (tests
/// never do), and nothing does on another platform.
pub mod secure_input {
    use std::cell::Cell;

    use gpui::{EntityId, WindowId};

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
        static HOLDER: Cell<Option<(EntityId, WindowId)>> = const { Cell::new(None) };
        /// Every enable (`true`) and disable (`false`) asked of the system on this thread, for tests.
        #[cfg(test)]
        pub(super) static CALLS: std::cell::RefCell<Vec<bool>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The app calls this once at launch, on the main thread.
    pub fn arm() {
        ARMED.set(true);
    }

    #[cfg(target_os = "macos")]
    fn system(on: bool) {
        #[link(name = "Carbon", kind = "framework")]
        extern "C" {
            fn EnableSecureEventInput() -> i32;
            fn DisableSecureEventInput() -> i32;
        }
        // SAFETY: both take no arguments and only move this process's secure-input count up or down by one.
        let _ = unsafe { if on { EnableSecureEventInput() } else { DisableSecureEventInput() } };
    }

    #[cfg(not(target_os = "macos"))]
    fn system(_: bool) {}

    fn set(on: bool) {
        #[cfg(test)]
        let _ = CALLS.try_with(|c| c.borrow_mut().push(on));
        if ARMED.get() {
            system(on);
        }
    }

    /// Where a secure field reads a paste from (#969): the reader hands `sink` the pasteboard's text where the system
    /// holds it and keeps no copy, so the field makes the only ones and zeroes them. No text: `sink` is not called.
    pub type PasteSource = fn(&mut dyn FnMut(&[u8]));

    /// The system pasteboard's reader in the armed macOS app; none anywhere else (a test never reads the real
    /// pasteboard), and the field asks the UI library for its clipboard.
    pub(super) fn paste_source() -> Option<PasteSource> {
        #[cfg(target_os = "macos")]
        if ARMED.get() {
            let general: PasteSource = |sink| read_pasteboard(None, sink);
            return Some(general);
        }
        None
    }

    /// The plain text of the pasteboard called `name` (the general one when none is named), as the bytes of the
    /// NSData AppKit returns: nothing is copied here.
    #[cfg(target_os = "macos")]
    pub(super) fn read_pasteboard(name: Option<&std::ffi::CStr>, sink: &mut dyn FnMut(&[u8])) {
        use std::ffi::{c_char, c_void, CStr};
        type Id = *mut c_void;
        #[link(name = "AppKit", kind = "framework")]
        #[link(name = "objc")]
        extern "C" {
            fn objc_getClass(name: *const c_char) -> Id;
            fn sel_registerName(name: *const c_char) -> Id;
            fn objc_msgSend();
            fn objc_autoreleasePoolPush() -> Id;
            fn objc_autoreleasePoolPop(pool: Id);
        }
        // SAFETY: every message goes to a class or an object AppKit returned, with the argument and return types of
        // the method it names; a message to nil returns nil or 0. The slice is the NSData's own bytes, which live
        // until the pool is popped, after `sink` has returned.
        unsafe {
            let send = objc_msgSend as unsafe extern "C" fn();
            let get: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(send);
            let get1: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(send);
            let len: unsafe extern "C" fn(Id, Id) -> usize = std::mem::transmute(send);
            let sel = |s: &CStr| sel_registerName(s.as_ptr());
            let string = |s: &CStr| get1(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), s.as_ptr() as Id);
            let pool = objc_autoreleasePoolPush();
            let class = objc_getClass(c"NSPasteboard".as_ptr());
            let board = match name {
                Some(name) => get1(class, sel(c"pasteboardWithName:"), string(name)),
                None => get(class, sel(c"generalPasteboard")),
            };
            let data = get1(board, sel(c"dataForType:"), string(c"public.utf8-plain-text"));
            let (bytes, n) = (get(data, sel(c"bytes")) as *const u8, len(data, sel(c"length")));
            if !bytes.is_null() && n > 0 {
                sink(std::slice::from_raw_parts(bytes, n));
            }
            objc_autoreleasePoolPop(pool);
        }
    }

    /// `id` holds the enable in `window`; a field that takes over from another adds no second one.
    pub(super) fn hold(id: EntityId, window: WindowId) {
        if HOLDER.replace(Some((id, window))).is_none() {
            set(true);
        }
    }

    /// Gives the enable back if `id` holds it and took it in `window`; in any window when none is named (the
    /// field's drop).
    pub(super) fn release(id: EntityId, window: Option<WindowId>) {
        if HOLDER.get().is_some_and(|(field, w)| field == id && window.is_none_or(|named| named == w)) {
            HOLDER.set(None);
            set(false);
        }
    }
}

struct KeysBound;
impl Global for KeysBound {}

/// Binds the field's keys once per app, in the OS's convention ([`crate::platform::edit_keys`]).
pub fn bind_text_field_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    let c = Some(CONTEXT);
    let k = crate::platform::edit_keys_for(cx);
    let (all, paste, cut, copy) = (k.select_all, k.paste, k.cut, k.copy);
    // Cmd+Z undoes and Cmd+Shift+Z redoes on a Mac; elsewhere Ctrl+Z undoes and Ctrl+Y
    // (Ctrl+Shift+Z works too) redoes.
    let (undo, redo, redo_alt) = match cx.platform_info().is_mac() {
        true => ("cmd-z", "cmd-shift-z", None),
        false => ("ctrl-z", "ctrl-y", Some("ctrl-shift-z")),
    };
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new(all, SelectAll, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new(paste, Paste, c),
        KeyBinding::new(cut, Cut, c),
        KeyBinding::new(copy, Copy, c),
        KeyBinding::new(undo, Undo, c),
        KeyBinding::new(redo, Redo, c),
        KeyBinding::new("enter", Submit, c),
        KeyBinding::new("escape", Cancel, c),
    ]);
    // Cmd+Left/Right reach the line ends on macOS (Home and End serve both).
    cx.bind_keys([k.line_start.map(|s| KeyBinding::new(s, Home, c)), k.line_end.map(|s| KeyBinding::new(s, End, c))].into_iter().flatten());
    cx.bind_keys(redo_alt.map(|s| KeyBinding::new(s, Redo, c)));
}

type OnCancel = Rc<dyn Fn(&mut Window, &mut App)>;
type OnText = Rc<dyn Fn(&str, &mut Window, &mut App)>;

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
/// edit after an undo clears the redo stack. A secure field keeps no history at all.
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

pub struct TextField {
    focus_handle: FocusHandle,
    /// A `String` the field edits in place, so a secure field can zero what it held.
    content: String,
    /// A plain field's undo history; a secure one never records a step.
    history: History,
    placeholder: SharedString,
    role: Role,
    align_right: bool,
    muted: bool,
    pill: bool,
    secure: bool,
    /// A secure field's paste reader when a test names one; the app's is `secure_input::paste_source`.
    paste_source: Option<secure_input::PasteSource>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// Horizontal scroll of the line, so the caret stays in view in a narrow field.
    scroll: Pixels,
    is_selecting: bool,
    on_submit: Option<OnText>,
    on_change: Option<OnText>,
    /// Escape: the owner hears it (the field also lets go of focus).
    on_cancel: Option<OnCancel>,
    /// The value render last handed assistive technology (gpui keeps it private), so a test reads what was sent.
    a11y_value: Option<SharedString>,
    /// Who this field is to [`secure_input`], and its watch on the window it holds the enable in: blur, the
    /// window's key status and the window closing.
    id: EntityId,
    secure_watch: Option<(WindowId, [Subscription; 3])>,
}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>, role: Role, cx: &mut Context<Self>) -> Self {
        bind_text_field_keys(cx);
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            history: History::default(),
            placeholder: placeholder.into(),
            role,
            align_right: false,
            muted: false,
            pill: false,
            secure: false,
            paste_source: None,
            a11y_value: None,
            id: cx.entity_id(),
            secure_watch: None,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll: px(0.),
            is_selecting: false,
            on_submit: None,
            on_cancel: None,
            on_change: None,
        }
    }

    /// Starts with `text`, caret at the end.
    pub fn with_text(mut self, text: impl Into<SharedString>) -> Self {
        self.content = text.into().to_string();
        self.selected_range = self.content.len()..self.content.len();
        self
    }

    /// A key or token field (#846): bullets, no copy or cut, the buffer zeroed (see the module docs).
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// A secure field reads its pastes from `source`, not from the system. For tests; the app never calls this.
    #[doc(hidden)]
    pub fn paste_source(mut self, source: secure_input::PasteSource) -> Self {
        self.paste_source = Some(source);
        self
    }

    pub fn is_secure(&self) -> bool {
        self.secure
    }

    /// Right-aligns the line while it fits (value cells at the end of a settings row).
    pub fn align_right(mut self) -> Self {
        self.align_right = true;
        self
    }

    /// Draws the value in text-2 (settings row values, 303 "Prompt").
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Marks the field as a pill input (T34): rounded 999, 36 tall, hairline. Host it with [`pill_host`].
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    /// Whether the text sits at the field's right edge ([`Self::align_right`]).
    pub fn is_right_aligned(&self) -> bool {
        self.align_right
    }

    pub fn is_pill(&self) -> bool {
        self.pill
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    /// A new text: the undo history resets.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.history.clear();
        wipe(&mut self.content);
        self.content.push_str(&text.into());
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll = px(0.);
        cx.notify();
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }

    /// Enter: the owner gets the text (the field keeps it; clear it with `set_text("")`).
    pub fn on_submit(&mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) {
        self.on_submit = Some(Rc::new(f));
    }

    /// Escape: the owner may close the field (it keeps its text).
    pub fn on_cancel(&mut self, f: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_cancel = Some(Rc::new(f));
    }

    /// Every edit.
    pub fn on_change(&mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) {
        self.on_change = Some(Rc::new(f));
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if !self.secure {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.replace_in(None, &text.replace(['\r', '\n'], " "), true, window, cx);
            }
            return;
        }
        // #883: every copy of the key (the text read, the line made from it) is zeroed before it is freed.
        let mut texts: Vec<Zeroizing<String>> = Vec::new();
        if let Some(read) = self.paste_source.or_else(secure_input::paste_source) {
            // #969: read where the system holds it, into one buffer of its exact size. Bytes that are not UTF-8 are
            // not a key: nothing is pasted.
            read(&mut |bytes| texts.extend(std::str::from_utf8(bytes).ok().map(|s| Zeroizing::new(s.to_owned()))));
        } else if let Some(mut item) = cx.read_from_clipboard() {
            texts.extend((item.entries.iter_mut()).filter_map(|e| {
                if let ClipboardEntry::String(s) = e { Some(Zeroizing::new(std::mem::take(&mut s.text))) } else { None }
            }));
        }
        // Sized first, so the line never moves to a bigger buffer; a line break becomes a space of the same length.
        let mut line = Zeroizing::new(String::with_capacity(texts.iter().map(|t| t.len()).sum()));
        line.extend(texts.iter().flat_map(|t| t.chars()).map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c }));
        if !line.is_empty() {
            self.replace_in(None, &line, true, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.secure && !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.secure && !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
            self.replace_in(None, "", true, window, cx)
        }
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.undo(&mut self.content) {
            self.selected_range = sel;
            self.selection_reversed = false;
            self.marked_range.take();
            self.changed(window, cx);
            cx.notify();
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.redo(&mut self.content) {
            self.selected_range = sel;
            self.selection_reversed = false;
            self.marked_range.take();
            self.changed(window, cx);
            cx.notify();
        }
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.on_submit.clone() {
            let mut text = self.content.clone();
            // Run after this update so the owner may update the field.
            window.defer(cx, move |window, cx| {
                f(&text, window, cx);
                wipe(&mut text);
            });
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        if let Some(f) = self.on_cancel.clone() {
            window.defer(cx, move |window, cx| f(window, cx));
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn move_to(&mut self, offset: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.text_offset(line.closest_index_for_x(position.x - bounds.left() - self.line_x(bounds, line)))
    }

    /// Secure keyboard entry is this field's while it is secure, has focus and its window is the key window. Only
    /// a frame that draws the field so turns the entry on (the window draws again when it becomes key); the watch
    /// only gives it back, and reaches a field that has left the tree and draws no more, or whose window has closed.
    fn sync_secure_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        if !(self.secure && self.focus_handle.is_focused(window) && window.is_window_active()) {
            return secure_input::release(self.id, Some(here));
        }
        secure_input::hold(self.id, here);
        if self.secure_watch.as_ref().is_none_or(|(watched, _)| *watched != here) {
            let (id, focus) = (self.id, self.focus_handle.clone());
            let watch = [
                cx.on_blur(&focus, window, move |_, _, _| secure_input::release(id, Some(here))),
                cx.observe_window_activation(window, move |_, window, _| {
                    if !window.is_window_active() {
                        secure_input::release(id, Some(here));
                    }
                }),
                cx.on_window_closed(move |_, closed| secure_input::release(id, Some(closed))),
            ];
            self.secure_watch = Some((here, watch));
        }
    }

    /// Records `value` as the accessibility value render sends and returns it.
    fn send_a11y(&mut self, value: SharedString) -> SharedString {
        self.a11y_value = Some(value.clone());
        value
    }

    /// The line as drawn: one bullet per character in a secure field.
    fn drawn(&self) -> SharedString {
        if self.secure {
            BULLET.repeat(self.content.chars().count()).into()
        } else {
            self.content.clone().into()
        }
    }

    /// Where text offset `i` falls in the drawn line.
    fn drawn_offset(&self, i: usize) -> usize {
        if self.secure {
            self.content[..i].chars().count() * BULLET.len()
        } else {
            i
        }
    }

    /// The text offset of drawn offset `i`.
    fn text_offset(&self, i: usize) -> usize {
        if self.secure {
            self.content.char_indices().nth(i / BULLET.len()).map_or(self.content.len(), |(at, _)| at)
        } else {
            // A resting line ends in an ellipsis, so its offsets past the cut need not fall on a character.
            let mut i = i.min(self.content.len());
            while !self.content.is_char_boundary(i) {
                i -= 1;
            }
            i
        }
    }

    /// Replaces `range` in place. A secure field moves to a bigger buffer itself, zeroing the old one, and zeroes
    /// what the edit left past the text.
    fn splice(&mut self, range: Range<usize>, new_text: &str) {
        if self.secure && self.content.len() - range.len() + new_text.len() > self.content.capacity() {
            let mut grown = String::with_capacity(2 * (self.content.capacity() + new_text.len()).max(32));
            grown.push_str(&self.content);
            wipe(&mut self.content);
            self.content = grown;
        }
        self.content.replace_range(range, new_text);
        if self.secure {
            zero_spare(&mut self.content);
        }
    }

    /// `range_utf16` — a UTF-16 range, else the marked range, else the selection — becomes
    /// `new_text`; `own_step` edits (a paste, a cut) never join the word being typed.
    fn replace_in(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, own_step: bool, window: &mut Window, cx: &mut Context<Self>) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.edit(range, new_text, own_step, window, cx);
    }

    /// Splices `new_text` in for `range` and records the step; a secure field keeps no history (the
    /// removed text is never copied).
    fn edit(&mut self, range: Range<usize>, new_text: &str, own_step: bool, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.selected_range.clone();
        let removed = (!self.secure).then(|| self.content[range.clone()].to_string());
        self.splice(range.clone(), new_text);
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        if let Some(removed) = removed {
            self.history.push(range, &removed, new_text, before, self.selected_range.clone(), own_step);
        }
        self.changed(window, cx);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = (0, 0);
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let (mut utf16, mut utf8) = (0, 0);
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..].chars().next().map(|c| offset + c.len_utf8()).unwrap_or(self.content.len())
    }

    /// Where the shaped line starts inside the field: right-aligned while it fits, else scrolled.
    fn line_x(&self, bounds: &Bounds<Pixels>, line: &ShapedLine) -> Pixels {
        if self.align_right && line.width <= bounds.size.width {
            bounds.size.width - line.width
        } else {
            -self.scroll
        }
    }

    fn changed(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.on_change.clone() {
            let mut text = self.content.clone();
            window.defer(cx, move |window, cx| {
                f(&text, window, cx);
                wipe(&mut text);
            });
        }
    }
}

impl Drop for TextField {
    fn drop(&mut self) {
        secure_input::release(self.id, None);
        wipe(&mut self.content);
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        let text = &self.content[range];
        // The platform's text services and assistive technology read the field here: a secure one gives bullets.
        Some(if self.secure { BULLET.repeat(text.encode_utf16().count()) } else { text.to_string() })
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_in(range_utf16, new_text, false, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let before = self.selected_range.clone();
        let removed = (!self.secure).then(|| self.content[range.clone()].to_string());
        self.splice(range.clone(), new_text);
        self.marked_range = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let start16 = self.offset_to_utf16(range.start);
        let len16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|s| self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16))))
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        if let Some(removed) = removed {
            self.history.push(range, &removed, new_text, before, self.selected_range.clone(), true);
        }
        self.changed(window, cx);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let x0 = bounds.left() + self.line_x(&bounds, line);
        Some(Bounds::from_corners(
            point(x0 + line.x_for_index(self.drawn_offset(range.start)), bounds.top()),
            point(x0 + line.x_for_index(self.drawn_offset(range.end)), bounds.bottom()),
        ))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let bounds = self.last_bounds?;
        let local = bounds.localize(&p)?;
        let line = self.last_layout.as_ref()?;
        let utf8 = self.text_offset(line.closest_index_for_x(local.x - self.line_x(&bounds, line)));
        Some(self.offset_to_utf16(utf8))
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_secure_input(window, cx);
        let role = self.role;
        let mut d = div()
            .id(ElementId::Name("text-field".into()))
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle(cx))
            // A tab stop: Tab moves between a sheet's fields and its buttons.
            .tab_index(0)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .flex()
            .items_center()
            .text_size(u(role.size))
            .line_height(u(role.size.ceil()))
            .font_weight(role.weight);
        if role.mono {
            d = d.font_family(MONO);
        }
        if self.secure {
            d = d.role(gpui::Role::PasswordInput).aria_value(self.send_a11y(self.drawn()));
        }
        d.child(LineElement { field: cx.entity() })
    }
}

struct LineElement {
    field: Entity<TextField>,
}

struct Prepaint {
    line: Option<ShapedLine>,
    caret: Option<gpui::PaintQuad>,
    selection: Option<gpui::PaintQuad>,
    x: Pixels,
}

impl IntoElement for LineElement {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LineElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let t = cx.theme().clone();
        let field = self.field.read(cx);
        let at = |i| field.drawn_offset(i);
        let selected = at(field.selected_range.start)..at(field.selected_range.end);
        let cursor = at(field.cursor_offset());
        let marked = field.marked_range.clone().map(|m| at(m.start)..at(m.end));
        let align_right = field.align_right;
        let mut scroll = field.scroll;
        let style = window.text_style();
        let (text, color) = if field.content.is_empty() {
            (field.placeholder.clone(), t.text3)
        } else {
            (field.drawn(), if field.muted { t.text2 } else { t.text1 })
        };
        let run = TextRun { len: text.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None, font_size: None };
        let runs = match marked {
            Some(m) if !text.is_empty() => vec![
                TextRun { len: m.start, ..run.clone() },
                TextRun { len: m.end - m.start, underline: Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }), ..run.clone() },
                TextRun { len: text.len() - m.end, ..run },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            _ => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let w = bounds.size.width;
        // At rest a long value shows its start and ends in an ellipsis, never the tail the caret left in view (review 13).
        let resting = !field.content.is_empty() && !field.focus_handle.is_focused(window);
        let line = window.text_system().shape_line(text.clone(), font_size, &runs, None);
        let line = if resting && line.width > w {
            let (cut, cut_runs) = cx.text_system().line_wrapper(style.font(), font_size).truncate_line(text, w, ELLIPSIS, &runs, TruncateFrom::End);
            window.text_system().shape_line(cut, font_size, &cut_runs, None)
        } else {
            line
        };
        let selected = if resting { 0..0 } else { selected };
        let caret_x = if self.field.read(cx).content.is_empty() || resting { px(0.) } else { line.x_for_index(cursor) };
        // Keep the caret in view: scroll right when it passes the edge, back when it returns.
        if caret_x - scroll > w - px(1.) {
            scroll = caret_x - w + px(1.);
        } else if caret_x < scroll {
            scroll = caret_x;
        }
        if line.width <= w {
            scroll = px(0.);
        }
        let x = if align_right && line.width <= w { w - line.width } else { -scroll };
        let x0 = bounds.left() + x;
        let (selection, caret) = if selected.is_empty() {
            let caret_x = if self.field.read(cx).content.is_empty() && align_right { w } else { x + caret_x };
            (None, Some(fill(Bounds::new(point(bounds.left() + caret_x, bounds.top() - px(1.)), size(u(1.), bounds.size.height + px(2.))), t.text1)))
        } else {
            let sel: Hsla = t.text1.opacity(0.14);
            (
                Some(fill(
                    Bounds::from_corners(point(x0 + line.x_for_index(selected.start), bounds.top()), point(x0 + line.x_for_index(selected.end), bounds.bottom())),
                    sel,
                )),
                None,
            )
        };
        self.field.update(cx, |f, _| f.scroll = scroll);
        Prepaint { line: Some(line), caret, selection, x }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.field.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.field.clone()), cx);
        let line = prepaint.line.take().expect("shaped in prepaint");
        let x = prepaint.x;
        window.with_content_mask(Some(ContentMask { bounds: bounds.dilate(px(2.)) }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection)
            }
            let _ = line.paint(point(bounds.left() + x, bounds.top()), window.line_height(), TextAlign::Left, None, window, cx);
            if focus_handle.is_focused(window) {
                if let Some(caret) = prepaint.caret.take() {
                    window.paint_quad(caret);
                }
            }
        });
        self.field.update(cx, |f, _| {
            f.last_layout = Some(line);
            f.last_bounds = Some(bounds);
        });
    }
}

/// A typed field's height and corners (Good Company BRAND 16: height 44, corners 16, one hairline, no fill).
pub const FIELD_H: f32 = 44.0;

/// The box every typed field sits in: 44 tall (or `h`), 16 corners, one hairline, 14 either side;
/// `w` fixes the width (else it fills the row). `error` swaps the outline for the bad colour.
pub fn pill_host(field: &Entity<TextField>, w: Option<f32>, error: bool, cx: &App) -> gpui::Div {
    pill_host_h(field, w, FIELD_H, error, cx)
}

/// The kit input's box: `h` tall, the input radius (at most half the height), a hairline in the input border (the
/// bad colour on `error`), its content centred on one line. [`pill_host_h`] puts one field in it; a bar with an
/// icon and a send button (Routines' describe box) builds on the same edge so the two read as one control.
pub fn input_edge(d: gpui::Div, h: f32, error: bool, cx: &App) -> gpui::Div {
    let t = cx.theme();
    d.h(u(h))
        .flex()
        .items_center()
        .rounded(u(crate::units::radius::INPUT.min(h / 2.)))
        .border(crate::units::hair(1.))
        .border_color(if error { t.bad_text } else { t.border_input })
}

pub fn pill_host_h(field: &Entity<TextField>, w: Option<f32>, h: f32, error: bool, cx: &App) -> gpui::Div {
    let d = input_edge(div().px(u(14.)), h, error, cx).child(field.clone());
    match w {
        Some(w) => d.w(u(w)),
        None => d.w_full(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, TestAppContext, VisualTestContext};

    struct Host {
        field: Entity<TextField>,
    }
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).h(px(40.)).child(self.field.clone())
        }
    }

    fn host<'a>(cx: &'a mut TestAppContext, text: &str) -> (Entity<TextField>, &'a mut VisualTestContext) {
        host_with(cx, text, false)
    }

    fn host_with<'a>(cx: &'a mut TestAppContext, text: &str, secure: bool) -> (Entity<TextField>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            crate::theme::init(cx);
        });
        let text = text.to_string();
        let (host, cx) = cx.add_window_view(move |_, cx| {
            Host {
                field: cx.new(|cx| {
                    let f = TextField::new("Name", Role::BODY, cx).with_text(text);
                    if secure {
                        f.secure()
                    } else {
                        f
                    }
                }),
            }
        });
        let field = host.read_with(cx, |h, _| h.field.clone());
        cx.update(|window, cx| window.focus(&field.read(cx).focus_handle.clone(), cx));
        cx.run_until_parked();
        (field, cx)
    }

    // #846: the secure field. The key is a fake one; never a real key in a test.
    const KEY: &str = "sk-test-FAKE";

    fn text(field: &Entity<TextField>, cx: &mut VisualTestContext) -> String {
        field.read_with(cx, |f, _| f.text().to_string())
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// The field's whole buffer, its spare capacity too: a secure field has written every byte of it.
    fn buffer(field: &Entity<TextField>, cx: &mut VisualTestContext) -> Vec<u8> {
        // SAFETY: a secure field zeroes its spare capacity after every edit, so all `capacity` bytes are written.
        field.read_with(cx, |f, _| unsafe { std::slice::from_raw_parts(f.content.as_ptr(), f.content.capacity()) }.to_vec())
    }

    /// The no-op text system, keeping every line the window lays out: what the field drew.
    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<String>>);

    impl gpui::PlatformTextSystem for Recorder {
        fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
            gpui::NoopTextSystem.add_fonts(fonts)
        }
        fn all_font_names(&self) -> Vec<String> {
            gpui::NoopTextSystem.all_font_names()
        }
        fn font_id(&self, descriptor: &gpui::Font) -> gpui::Result<gpui::FontId> {
            gpui::NoopTextSystem.font_id(descriptor)
        }
        fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
            gpui::NoopTextSystem.font_metrics(font_id)
        }
        fn typographic_bounds(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<Bounds<f32>> {
            gpui::NoopTextSystem.typographic_bounds(font_id, glyph_id)
        }
        fn advance(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
            gpui::NoopTextSystem.advance(font_id, glyph_id)
        }
        fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
            gpui::NoopTextSystem.glyph_for_char(font_id, ch)
        }
        fn glyph_raster_bounds(&self, params: &gpui::RenderGlyphParams) -> gpui::Result<Bounds<gpui::DevicePixels>> {
            gpui::NoopTextSystem.glyph_raster_bounds(params)
        }
        fn rasterize_glyph(&self, params: &gpui::RenderGlyphParams, raster_bounds: Bounds<gpui::DevicePixels>) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            gpui::NoopTextSystem.rasterize_glyph(params, raster_bounds)
        }
        fn layout_line(&self, text: &str, font_size: Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
            self.0.lock().unwrap().push(text.to_string());
            gpui::NoopTextSystem.layout_line(text, font_size, runs)
        }
        fn recommended_rendering_mode(&self, font_id: gpui::FontId, font_size: Pixels) -> gpui::TextRenderingMode {
            gpui::NoopTextSystem.recommended_rendering_mode(font_id, font_size)
        }
    }

    /// The drawn text and what the platform's text input client (IME, text services, assistive technology) reads are
    /// bullets; the owner still reads the key. Control: the same recorder sees a plain field's text.
    #[test]
    fn a_secure_field_draws_and_reports_bullets_never_the_key() {
        for secure in [true, false] {
            let rec = std::sync::Arc::new(Recorder::default());
            let mut app = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
            let (field, cx) = host_with(&mut app, "", secure);
            cx.simulate_input(KEY);
            cx.simulate_keystrokes("left left");
            draw(cx);
            let drawn = rec.0.lock().unwrap().clone();
            let read = cx.update(|window, cx| field.update(cx, |f, cx| f.text_for_range(0..KEY.len(), &mut None, window, cx))).unwrap();
            let sent = field.read_with(cx, |f, _| f.a11y_value.clone());
            assert_eq!(text(&field, cx), KEY, "the owner reads the key");
            if secure {
                let bullets = BULLET.repeat(KEY.len());
                assert!(drawn.iter().all(|l| l == "Name" || l.chars().all(|c| c == '\u{2022}')), "only the placeholder and bullets are drawn: {drawn:?}");
                assert!(drawn.contains(&bullets), "one bullet per character: {drawn:?}");
                assert_eq!((read, sent), (bullets.clone(), Some(bullets.into())), "the platform and the accessibility value render sends read bullets");
                assert_eq!(field.read_with(cx, |f, _| f.drawn_offset(f.cursor_offset())), (KEY.len() - 2) * BULLET.len(), "the caret sits between the same bullets");
            } else {
                assert!(drawn.iter().any(|l| l == KEY), "control: a plain field draws its text: {drawn:?}");
                assert_eq!((read.as_str(), sent), (KEY, None), "a plain field sends no accessibility value");
            }
        }
    }

    /// ui-r4 #5: a value longer than its field shows its start and ends in an ellipsis once the field loses focus,
    /// never the tail the caret scrolled to. Control: with focus the whole line is drawn for editing.
    #[test]
    fn a_long_field_at_rest_shows_its_start_and_an_ellipsis() {
        let long = "Check every page. Post anything slow or broken, with a screenshot and the time it took.";
        let rec = std::sync::Arc::new(Recorder::default());
        let mut app = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        let (field, cx) = host(&mut app, long);
        draw(cx);
        // The field's own last shaped line: the text system caches layouts, so a recorder misses a repeat.
        let last = |cx: &mut VisualTestContext| field.read_with(cx, |f, _| f.last_layout.as_ref().map(|l| l.text.to_string())).unwrap_or_default();
        assert_eq!(last(cx), long, "control: with focus the whole line is drawn");
        cx.update(|window, cx| window.blur(cx));
        draw(cx);
        let rest = last(cx);
        assert!(rest.ends_with(ELLIPSIS), "at rest the line ends in an ellipsis: {rest:?}");
        assert!(long.starts_with(rest.trim_end_matches(ELLIPSIS)) && rest.len() > 10, "and shows the value's start: {rest:?}");
        assert_eq!(text(&field, cx), long, "the value itself is untouched");
    }

    /// Copy and cut leave the test platform's clipboard empty and the key in place; a paste still lands. Control: the
    /// same field with secure off copies.
    #[gpui::test]
    fn a_secure_field_refuses_copy_and_cut_and_takes_a_paste(cx: &mut TestAppContext) {
        let (field, cx) = host_with(cx, KEY, true);
        let k = cx.update(|_, cx| crate::platform::edit_keys_for(cx));
        cx.simulate_keystrokes(k.select_all);
        cx.simulate_keystrokes(k.copy);
        assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()), None, "copy put nothing on the clipboard");
        cx.simulate_keystrokes(k.cut);
        assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()), None, "nor did cut");
        assert_eq!(text(&field, cx), KEY, "and cut removed nothing");
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("sk-test-PASTED".into())));
        cx.simulate_keystrokes(k.paste);
        assert_eq!(text(&field, cx), "sk-test-PASTED", "a paste replaces the selection");
        field.update(cx, |f, _| f.secure = false);
        cx.simulate_keystrokes(k.select_all);
        cx.simulate_keystrokes(k.copy);
        assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()).and_then(|c| c.text()).as_deref(), Some("sk-test-PASTED"), "control: a plain field copies");
    }

    /// #969: the macOS reader hands the sink what a pasteboard holds, and nothing when it holds no text. The
    /// pasteboard is one of the test's own, never the general one, and the text is a fake key.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_reader_hands_the_sink_a_pasteboards_text() {
        use std::ffi::{c_char, c_void, CStr, CString};
        type Id = *mut c_void;
        extern "C" {
            fn objc_getClass(name: *const c_char) -> Id;
            fn sel_registerName(name: *const c_char) -> Id;
            fn objc_msgSend();
        }
        const FAKE: &CStr = c"sk-test-FAKE-on-a-test-pasteboard";
        let name = CString::new(format!("nova-test-pasteboard-{}", std::process::id())).unwrap();
        let read = || {
            let mut got: Vec<Vec<u8>> = Vec::new();
            secure_input::read_pasteboard(Some(&name), &mut |bytes| got.push(bytes.to_vec()));
            got
        };
        // SAFETY: as in `read_pasteboard`: each message has the argument and return types of the method it names.
        let (wrote, empty, full) = unsafe {
            let send = objc_msgSend as unsafe extern "C" fn();
            let get: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(send);
            let get1: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(send);
            let set: unsafe extern "C" fn(Id, Id, Id, Id) -> bool = std::mem::transmute(send);
            let sel = |s: &CStr| sel_registerName(s.as_ptr());
            let string = |s: &CStr| get1(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), s.as_ptr() as Id);
            let board = get1(objc_getClass(c"NSPasteboard".as_ptr()), sel(c"pasteboardWithName:"), string(&name));
            get(board, sel(c"clearContents"));
            let empty = read();
            let wrote = set(board, sel(c"setString:forType:"), string(FAKE), string(c"public.utf8-plain-text"));
            let full = read();
            get(board, sel(c"releaseGlobally"));
            (wrote, empty, full)
        };
        assert!(wrote, "the test's own pasteboard took the text");
        assert!(empty.is_empty(), "a pasteboard with no text: the sink is not called");
        assert_eq!(full, vec![FAKE.to_bytes().to_vec()], "the sink is handed the text, once");
    }

    /// The field keeps no undo history: an undo after a clear brings nothing back, and the cleared buffer holds no
    /// byte of the key, after Select all + Backspace and after `set_text("")` alike.
    #[gpui::test]
    fn undo_after_a_clear_does_not_bring_the_key_back(cx: &mut TestAppContext) {
        let (field, cx) = host_with(cx, "", true);
        cx.simulate_input(KEY);
        let all = cx.update(|_, cx| crate::platform::edit_keys_for(cx).select_all);
        cx.simulate_keystrokes(all);
        cx.simulate_keystrokes("backspace");
        for undo in ["cmd-z", "ctrl-z", "cmd-shift-z", "ctrl-y"] {
            cx.simulate_keystrokes(undo);
        }
        draw(cx);
        assert_eq!(text(&field, cx), "", "undo brought nothing back");
        let left = buffer(&field, cx);
        assert!(!left.is_empty() && left.iter().all(|b| *b == 0), "the cleared buffer is zeroed: {left:?}");
        cx.simulate_input(KEY);
        field.update(cx, |f, cx| f.set_text("", cx));
        let left = buffer(&field, cx);
        assert!(!left.is_empty() && left.iter().all(|b| *b == 0), "set_text zeroes what it replaced: {left:?}");
    }

    // #883: secure keyboard entry. The seam's log is read, never the system: nothing arms the real call in a test.

    fn calls() -> Vec<bool> {
        secure_input::CALLS.with_borrow(|c| c.clone())
    }

    /// The most enables outstanding at once, and how many are outstanding at the end.
    fn peak_and_end(calls: &[bool]) -> (i32, i32) {
        calls.iter().fold((0, 0), |(peak, now), on| (peak.max(now + i32::from(*on)), now + if *on { 1 } else { -1 }))
    }

    /// The window becomes the key window, as the app's is when a person types.
    fn key_window(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn secure_keyboard_entry_is_on_while_a_secure_field_has_focus_and_off_on_blur(cx: &mut TestAppContext) {
        let (_field, cx) = host_with(cx, "", true);
        key_window(cx);
        assert_eq!(calls(), [true], "focus in the key window turns it on, once");
        cx.simulate_keystrokes("a b");
        draw(cx);
        assert_eq!(calls(), [true], "typing and drawing ask for nothing more");
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert_eq!(calls(), [true, false], "blur turns it off, once");
    }

    #[gpui::test]
    fn a_plain_field_never_turns_secure_keyboard_entry_on(cx: &mut TestAppContext) {
        let (_field, cx) = host(cx, "");
        key_window(cx);
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert_eq!(calls(), [] as [bool; 0]);
    }

    /// The field drops while it has focus. Its watch is taken away first, so no blur can turn the entry off: only
    /// the drop is left to.
    #[gpui::test]
    fn dropping_a_focused_secure_field_turns_secure_keyboard_entry_off(cx: &mut TestAppContext) {
        let (field, cx) = host_with(cx, "", true);
        key_window(cx);
        assert_eq!(calls(), [true]);
        field.update(cx, |f, _| drop(f.secure_watch.take()));
        let (host, weak) = (cx.update(|window, _| window.root::<Host>().flatten().expect("the host is the root")), field.downgrade());
        host.update(cx, |h, cx| {
            h.field = cx.new(|cx| TextField::new("Name", Role::BODY, cx));
            cx.notify();
        });
        drop(field);
        assert_eq!(calls(), [true], "the frame on screen still holds the field");
        draw(cx);
        assert!(weak.upgrade().is_none(), "the field has dropped");
        assert_eq!(calls(), [true, false], "and the drop turned it off, once");
    }

    #[gpui::test]
    fn secure_keyboard_entry_goes_off_when_the_window_is_no_longer_key_and_back_on_with_it(cx: &mut TestAppContext) {
        let (_field, cx) = host_with(cx, "", true);
        assert_eq!(calls(), [] as [bool; 0], "a focused field in a window that is not key asks for nothing");
        key_window(cx);
        assert_eq!(calls(), [true]);
        cx.deactivate_window();
        assert_eq!(calls(), [true, false], "the window lost key status");
        key_window(cx);
        assert_eq!(calls(), [true, false, true], "and got it back with the field still focused");
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert_eq!(peak_and_end(&calls()), (1, 0));
    }

    struct Pair(Entity<TextField>, Entity<TextField>);
    impl Render for Pair {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).h(px(80.)).child(self.0.clone()).child(self.1.clone())
        }
    }

    #[gpui::test]
    fn two_secure_fields_focused_in_turn_never_hold_more_than_one_enable(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (pair, cx) = cx.add_window_view(|_, cx| {
            let mut key = || cx.new(|cx| TextField::new("Key", Role::BODY, cx).secure());
            Pair(key(), key())
        });
        key_window(cx);
        let (a, b) = pair.read_with(cx, |p, cx| (p.0.focus_handle(cx), p.1.focus_handle(cx)));
        for handle in [&a, &b, &a, &b] {
            cx.update(|window, cx| window.focus(handle, cx));
            cx.run_until_parked();
            assert_eq!(peak_and_end(&calls()), (1, 1), "one enable outstanding while either has focus: {:?}", calls());
        }
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert_eq!(peak_and_end(&calls()), (1, 0), "every enable has its disable: {:?}", calls());
        assert!(calls().len() >= 2);
    }

    // #969: the enable is a field's in one window. From the security review of #883 (rev963 T1 to T3).

    struct Maybe {
        field: Entity<TextField>,
        show: bool,
    }
    impl Render for Maybe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let d = div().w(px(300.)).h(px(40.));
            if self.show {
                d.child(self.field.clone())
            } else {
                d
            }
        }
    }

    /// A second window drawing the same field, as an owner that keeps its key fields in a global can.
    fn second_window(field: &Entity<TextField>, cx: &mut VisualTestContext) -> (Entity<Maybe>, VisualTestContext) {
        let field = field.clone();
        let opened = cx.update(|_, cx| cx.open_window(gpui::WindowOptions::default(), move |_, cx| cx.new(|_| Maybe { field, show: true })));
        let mut cx2 = VisualTestContext::from_window(opened.expect("a second window opens").into(), cx);
        let host = cx2.update(|window, _| window.root::<Maybe>().flatten().expect("the host is the root"));
        (host, cx2)
    }

    /// The field stays focused and alive (its owner keeps it) but is no longer drawn, then is drawn again.
    #[gpui::test]
    fn a_focused_secure_field_that_is_no_longer_drawn_gives_the_enable_back(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (host, cx) = cx.add_window_view(|_, cx| Maybe { field: cx.new(|cx| TextField::new("Key", Role::BODY, cx).secure()), show: true });
        let field = host.read_with(cx, |h, _| h.field.clone());
        cx.update(|window, cx| window.focus(&field.read(cx).focus_handle.clone(), cx));
        key_window(cx);
        assert_eq!(calls(), [true]);
        host.update(cx, |h, cx| {
            h.show = false;
            cx.notify();
        });
        draw(cx);
        assert_eq!(calls(), [true, false], "a focused field that is no longer drawn gives the enable back");
        host.update(cx, |h, cx| {
            h.show = true;
            cx.notify();
        });
        draw(cx);
        let focused = cx.update(|window, cx| field.read(cx).focus_handle.is_focused(window));
        assert_eq!(peak_and_end(&calls()), (1, i32::from(focused)), "drawn again: on exactly when it has focus");
    }

    /// The window closes while the field has focus and the field's owner outlives the window.
    #[gpui::test]
    fn closing_the_window_of_a_focused_secure_field_that_outlives_it_gives_the_enable_back(cx: &mut TestAppContext) {
        let (field, cx) = host_with(cx, "", true);
        key_window(cx);
        assert_eq!(calls(), [true]);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        assert_eq!(peak_and_end(&calls()), (1, 0), "the window is gone, the field is alive: the enable must be given back: {:?}", calls());
        drop(field);
        cx.cx.update(|_| ());
        assert_eq!(calls(), [true, false], "and the field's drop gives back nothing twice");
    }

    /// One field drawn in two windows; focused in the key window, typing there.
    #[gpui::test]
    fn the_same_secure_field_drawn_unfocused_in_a_second_window_leaves_the_enable_on(cx: &mut TestAppContext) {
        let (field, cx1) = host_with(cx, "", true);
        key_window(cx1);
        assert_eq!(calls(), [true]);
        let (_host2, mut cx2) = second_window(&field, cx1);
        key_window(cx1);
        draw(cx1);
        draw(&mut cx2);
        let (active, focused) = cx1.update(|window, cx| (window.is_window_active(), field.read(cx).focus_handle.is_focused(window)));
        assert!(active && focused, "the field is focused in the key window");
        assert_eq!(peak_and_end(&calls()).1, 1, "secure entry must be on while the field is focused in the key window: {:?}", calls());
        assert_eq!(peak_and_end(&calls()).0, 1, "and never twice: {:?}", calls());
        cx1.update(|window, _| window.remove_window());
        cx1.run_until_parked();
        draw(&mut cx2);
        assert_eq!(peak_and_end(&calls()), (1, 0), "the window that took it closed: {:?}", calls());
    }

    /// The field takes the enable in a second window and its watch goes there with it: no longer drawn in that
    /// window, only the blur there is left to give the enable back.
    #[gpui::test]
    fn a_secure_field_that_takes_the_enable_in_a_second_window_is_watched_there(cx: &mut TestAppContext) {
        let (field, cx1) = host_with(cx, "", true);
        key_window(cx1);
        assert_eq!(calls(), [true]);
        let (host2, mut cx2) = second_window(&field, cx1);
        cx2.update(|window, cx| window.focus(&field.read(cx).focus_handle.clone(), cx));
        key_window(&mut cx2);
        draw(&mut cx2);
        assert_eq!(peak_and_end(&calls()), (1, 1), "the second window is key and has the field focused: {:?}", calls());
        host2.update(&mut cx2, |h, cx| {
            h.show = false;
            cx.notify();
        });
        draw(&mut cx2);
        assert_eq!(peak_and_end(&calls()), (1, 0), "no longer drawn where it took the enable: {:?}", calls());
    }

    /// A drag across a secure field selects; it starts no drag carrying text out, and nothing reaches the clipboard.
    #[gpui::test]
    fn dragging_across_a_secure_field_carries_nothing_out(cx: &mut TestAppContext) {
        let (field, cx) = host_with(cx, KEY, true);
        draw(cx);
        let (from, to) = (point(px(2.), px(10.)), point(px(280.), px(10.)));
        cx.simulate_mouse_down(from, MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, gpui::Modifiers::none());
        assert!(!cx.update(|_, cx| cx.has_active_drag()), "no drag leaves the field");
        cx.simulate_mouse_up(to, MouseButton::Left, gpui::Modifiers::none());
        assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()), None);
        assert_eq!(text(&field, cx), KEY);
    }

    /// Zeroing keeps the text and writes zeros over every byte past it (planted: a key left behind by a truncation).
    #[test]
    fn zero_spare_zeroes_what_an_edit_left_behind() {
        let mut s = String::with_capacity(64);
        s.push_str(KEY);
        s.truncate(3);
        zero_spare(&mut s);
        assert_eq!(s, "sk-");
        // SAFETY: zero_spare wrote every byte past the text.
        let all = unsafe { std::slice::from_raw_parts(s.as_ptr(), s.capacity()) };
        assert!(s.capacity() >= 64 && all[3..].iter().all(|b| *b == 0), "{all:?}");
        wipe(&mut s);
        let all = unsafe { std::slice::from_raw_parts(s.as_ptr(), s.capacity()) };
        assert!(s.is_empty() && all.iter().all(|b| *b == 0));
    }

    #[gpui::test]
    fn typing_inserts_at_the_caret_and_backspace_removes(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "");
        cx.simulate_input("Watch pricing");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "Watch pricing");
        cx.simulate_keystrokes("backspace backspace");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "Watch prici");
        cx.simulate_keystrokes("home");
        cx.simulate_input("A ");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "A Watch prici");
    }

    #[gpui::test]
    fn select_all_then_type_replaces(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "old name");
        let all = cx.update(|_, cx| crate::platform::edit_keys_for(cx).select_all);
        cx.simulate_keystrokes(all);
        cx.simulate_input("new");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "new");
    }

    /// The macOS table on any host: Cmd+A selects all, Cmd+Left goes to the start.
    #[gpui::test]
    fn mac_keys_select_all_and_reach_the_line_start(cx: &mut TestAppContext) {
        let mut info = cx.update(|cx| cx.platform_info());
        info.os = gpui::OperatingSystem::Mac;
        cx.set_platform_info(info);
        let (field, cx) = host(cx, "old name");
        cx.simulate_keystrokes("cmd-left");
        cx.simulate_input("an ");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "an old name");
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input("new");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "new");
    }

    #[gpui::test]
    fn enter_reports_the_text(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "Morning brief");
        let got = Rc::new(std::cell::RefCell::new(String::new()));
        let sink = got.clone();
        field.update(cx, |f, _| f.on_submit(move |s, _, _| *sink.borrow_mut() = s.to_string()));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*got.borrow(), "Morning brief");
    }

    #[gpui::test]
    fn multibyte_text_moves_by_whole_characters(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "caf\u{e9}");
        cx.simulate_keystrokes("backspace");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "caf");
        cx.simulate_keystrokes("left delete");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "ca");
    }

    /// Cmd+Z (Ctrl+Z) undoes a word at a time — never a letter — and redo puts it back; a new edit
    /// after an undo clears the redo stack.
    #[gpui::test]
    fn undo_takes_back_a_word_and_redo_puts_it_back(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "");
        let (undo, redo) = cx.update(|_, cx| if cx.platform_info().is_mac() { ("cmd-z", "cmd-shift-z") } else { ("ctrl-z", "ctrl-y") });
        cx.simulate_input("hello world");
        cx.simulate_keystrokes(undo);
        assert_eq!(text(&field, cx), "hello ", "an undo takes a word, not a letter");
        cx.simulate_keystrokes(undo);
        assert_eq!(text(&field, cx), "");
        cx.simulate_keystrokes(redo);
        assert_eq!(text(&field, cx), "hello ");
        cx.simulate_keystrokes(redo);
        assert_eq!(text(&field, cx), "hello world");
        cx.simulate_keystrokes(undo);
        cx.simulate_input("bye");
        cx.simulate_keystrokes(redo);
        assert_eq!(text(&field, cx), "hello bye", "a new edit clears the redo stack");
    }

    /// A paste or a cut never joins the word being typed: each is one undo step.
    #[gpui::test]
    fn a_paste_and_a_cut_are_each_one_undo_step(cx: &mut TestAppContext) {
        let (field, cx) = host(cx, "old");
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted words".into())));
        let (paste, all, cut, undo) = cx.update(|_, cx| {
            let k = crate::platform::edit_keys_for(cx);
            (k.paste, k.select_all, k.cut, if cx.platform_info().is_mac() { "cmd-z" } else { "ctrl-z" })
        });
        cx.simulate_keystrokes(paste);
        assert_eq!(text(&field, cx), "oldpasted words");
        cx.simulate_keystrokes(undo);
        assert_eq!(text(&field, cx), "old", "the whole paste goes at once");
        cx.simulate_keystrokes(all);
        cx.simulate_keystrokes(cut);
        assert_eq!(text(&field, cx), "");
        cx.simulate_keystrokes(undo);
        assert_eq!(text(&field, cx), "old", "a cut is one step");
    }

    /// The Windows table on any host: Ctrl+Z undoes, Ctrl+Y and Ctrl+Shift+Z redo.
    #[gpui::test]
    fn windows_undo_and_redo_keys(cx: &mut TestAppContext) {
        let mut info = cx.update(|cx| cx.platform_info());
        info.os = gpui::OperatingSystem::Windows;
        cx.set_platform_info(info);
        let (field, cx) = host(cx, "");
        cx.simulate_input("hello world");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(text(&field, cx), "hello ");
        cx.simulate_keystrokes("ctrl-y");
        assert_eq!(text(&field, cx), "hello world");
        cx.simulate_keystrokes("ctrl-z ctrl-shift-z");
        assert_eq!(text(&field, cx), "hello world", "Ctrl+Shift+Z redoes too");
    }
}
