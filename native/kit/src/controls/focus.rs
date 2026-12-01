//! Keyboard focus for every control (interaction review blocker 1): Tab and Shift+Tab move through
//! the controls in drawing order (sidebar, header, page, composer), the focused control shows a
//! ring while the keyboard is in use (`focus_visible`, so a click never draws it), and Enter or
//! Space activates it (GPUI synthesises the click for a focused element with `on_click`; toggles,
//! sliders and segmented controls handle their own keys).
//!
//! The ring is neutral (text-1, 2 px outside the control, no blur): blue stays for primary actions.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{div, px, App, Div, ElementId, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Pixels, Styled, Window};

use super::button::FocusRingShape;
use crate::theme::Theme;
use crate::units::u;

/// The ring's colour (Good Company, Accessibility): deep sky by day, sky by night. It is the one place sky appears
/// that is not "needs you", and only while the keyboard holds a control.
pub const RING_DAY: u32 = 0x0b63bd;
pub const RING_NIGHT: u32 = 0x7cc4ff;
pub fn ring_color(t: &Theme) -> gpui::Hsla {
    gpui::rgb(if t.mode == crate::theme::Mode::Dark { RING_NIGHT } else { RING_DAY }).into()
}

/// #1029: the drawn ring is 2 px wide, 2 px outside the control's edge.
pub const RING_WIDTH: f32 = 2.0;
pub const RING_OFFSET: f32 = 2.0;

/// #1029: the drawn ring round a control whose edge has corner `radius` (a pill's half height, a circle's, or the
/// control's own small radius): a band, never a fill.
pub fn ring_shape(radius: f32) -> FocusRingShape {
    FocusRingShape { fill: None, width: RING_WIDTH, offset: RING_OFFSET, radius }
}

thread_local! {
    /// Whether Tab (or Shift+Tab) moved focus since the pointer last pressed (walk r4 S, 08): only then does a focused
    /// control draw its ring, so a shortcut after a click never paints one.
    static TABBED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Debug builds only (tests and stage shots read it); a release build records nothing.
    static DRAWN: RefCell<HashMap<String, FocusRingShape>> = RefCell::default();
    static POSED: RefCell<HashSet<String>> = RefCell::default();
}

/// The shape of the ring last drawn under `selector` (`{id}-focus-ring`), so a test can read what was painted.
/// Recorded in debug builds only: a release build returns `None`.
pub fn drawn_ring(selector: &str) -> Option<FocusRingShape> {
    DRAWN.with(|d| d.borrow().get(selector).copied())
}

/// Draws the controls with these ids focused, ring shown, whatever holds the keyboard (a kit stage's frozen pose).
/// Replaces the previous pose; `pose_focused(&[])` ends it, so a stage left behind poses nothing.
pub fn pose_focused(ids: &[&str]) {
    POSED.with(|p| *p.borrow_mut() = ids.iter().map(|s| s.to_string()).collect());
}

/// Whether the control `id` is posed focused now: by a stage, or by `NOVA_FOCUS_POSE` (a comma list of ids, read once,
/// so a scene shot can show a shell control's ring). The variable is read only in a debug build; a release build
/// ignores it.
pub fn posed(id: &str) -> bool {
    POSED.with(|p| p.borrow().contains(id)) || env_posed(id)
}

#[cfg(debug_assertions)]
fn env_posed(id: &str) -> bool {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| std::env::var("NOVA_FOCUS_POSE").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()).iter().any(|s| s == id)
}

#[cfg(not(debug_assertions))]
fn env_posed(_: &str) -> bool {
    false
}

/// #1029: the ring itself, a child of the (relative) control: a `shape.width` band `shape.offset` outside its edge,
/// following its corners, with no fill. GPUI paints a box shadow as a filled rectangle, so the shadow ring drew a dark
/// block on any transparent or square control. `border` is the control's own border: absolute children sit inside it.
pub fn ring_band(selector: String, shape: FocusRingShape, border: Pixels, t: &Theme) -> Div {
    #[cfg(debug_assertions)]
    DRAWN.with(|d| d.borrow_mut().insert(selector.clone(), shape));
    let out = px(-(f32::from(u(shape.offset)) + f32::from(border)));
    div()
        .absolute()
        .top(out)
        .bottom(out)
        .left(out)
        .right(out)
        .when_some(shape.fill, |d, f| d.bg(f))
        .border(u(shape.width))
        .border_color(ring_color(t))
        .rounded(u(shape.radius + shape.offset))
        .debug_selector(move || selector)
}

/// How opaque the ring of the control `id` is (motion pass, Nov 22 2026: it appeared in one frame). It fades in over
/// `ease::RING` when the keyboard takes the control and goes at once when focus leaves (an exit never lingers). A
/// frozen pose (`posed`) draws it whole. Reduced motion caps the fade at `REDUCED_FADE`.
pub fn ring_alpha(id: &ElementId, shown: bool, posed: bool, window: &mut Window, cx: &mut App) -> f32 {
    if posed {
        return 1.0;
    }
    let key = ElementId::NamedChild(Arc::new(id.clone()), "ring".into());
    let state = window.use_keyed_state(key, cx, |_, _| crate::motion::Tween::new(0.0));
    let target = state.read(cx).target();
    if shown && target < 1.0 {
        let d = crate::motion::fade(crate::motion::ease::RING.dur, cx.reduce_motion());
        state.update(cx, |t, _| t.to(1.0, d, crate::motion::ease::RING.curve));
    } else if !shown && target > 0.0 {
        state.update(cx, |t, _| t.set(0.0));
    }
    super::hover::hover_mix(&state, window, cx)
}

/// #1029: a control's keyboard focus, for the drawn ring: its handle (the one the caller gave, else one kept under the
/// control's id) and whether the ring shows (the keyboard put focus there, so a click never draws it).
pub struct KeyRing {
    handle: FocusHandle,
    shown: bool,
    alpha: f32,
    selector: String,
}

impl KeyRing {
    pub fn new(id: &ElementId, given: Option<FocusHandle>, window: &mut Window, cx: &mut App) -> Self {
        let handle = given.unwrap_or_else(|| {
            let key = ElementId::NamedChild(Arc::new(id.clone()), "focus".into());
            window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(0)).read(cx).clone()
        });
        let name = id.to_string();
        let posed = posed(&name);
        let shown = posed || (handle.is_focused(window) && keyboard_ring(window));
        let alpha = ring_alpha(id, shown, posed, window, cx);
        Self { handle, shown, alpha, selector: format!("{name}-focus-ring") }
    }

    /// Whether the ring shows: the keyboard put focus on this control (or a stage poses it so).
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Makes `e` a tab stop on this focus, with the ring round its edge (corner `radius`, own `border`) while shown.
    /// The ring is an absolute child, so `e` becomes relative unless it already set its position (an absolute
    /// control, a sidebar row, already contains it).
    pub fn on<E: InteractiveElement + ParentElement + Styled>(self, mut e: E, radius: f32, border: Pixels, t: &Theme) -> E {
        let ring = self.shown.then(|| ring_band(self.selector, ring_shape(radius), border, t).opacity(self.alpha));
        if e.style().position.is_none() {
            e = e.relative();
        }
        e.tab_index(0).track_focus(&self.handle).children(ring)
    }
}

/// Whether a focused control shows its keyboard ring now: the last input was a key and Tab has moved focus since the
/// pointer last pressed.
pub fn keyboard_ring(window: &Window) -> bool {
    if !window.last_input_was_keyboard() {
        TABBED.with(|c| c.set(false));
        return false;
    }
    TABBED.with(|c| c.get())
}

/// The app-wide Tab keys, for the root view's key handler: Tab moves to the next control and
/// Shift+Tab to the previous one. Returns true when it used the key.
pub fn tab_keys(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let k = &ev.keystroke;
    if k.key != "tab" || k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
        return false;
    }
    TABBED.with(|c| c.set(true));
    if k.modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    true
}

/// True for the keys that activate a focused control (Enter or Space with no modifier).
pub fn is_activation(ev: &KeyDownEvent) -> bool {
    let k = &ev.keystroke;
    (k.key == "enter" || k.key == "space") && !k.modifiers.modified()
}

/// Arrow keys as a step: -1 for left or down, +1 for right or up, else 0.
pub fn arrow_step(ev: &KeyDownEvent) -> i32 {
    match ev.keystroke.key.as_str() {
        "left" | "down" => -1,
        "right" | "up" => 1,
        _ => 0,
    }
}
