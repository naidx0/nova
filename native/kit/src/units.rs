//! Lengths. Every size in the kit is a CSS pixel from the reference (PNG pixel / 2) passed
//! through [`u`], which multiplies by the zoom. The zoom is 1 in the app; the offscreen shot sets
//! it so a scale-1 display draws the same device pixels a 2x display would.

use gpui::{px, Pixels};
use std::sync::atomic::{AtomicU32, Ordering};

static ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0f32
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0f32

pub fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

pub fn set_zoom(z: f32) {
    ZOOM.store(z.to_bits(), Ordering::Relaxed);
}

/// The window's device pixels per GPUI pixel, kept by the shell as it draws (the kit's lines read it).
pub fn set_scale(s: f32) {
    if s > 0.0 {
        SCALE.store(s.to_bits(), Ordering::Relaxed);
    }
}

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// A fine line (a 0.5 px border, a hairline): `css` through the zoom, never thinner than one device pixel, so it renders
/// on a 1x or 1.5x window the way the 2x reference draws it (owner, 19:57Z: fine lines in dark mode must render; at
/// 0.5 device px a dark border is drawn at half strength and vanishes).
pub fn hair(css: f32) -> Pixels {
    px((css * zoom()).max(1.0 / scale()))
}

/// A reference CSS length in GPUI pixels.
pub fn u(v: f32) -> Pixels {
    px(v * zoom())
}

/// Spacing grid (README: 4 px).
pub const GRID: f32 = 4.0;

/// The spacing scale (ui-motion-and-spacing.md 5.1, SPEC 1.3): the 4 px grid with 2 px half-steps, named in
/// half-pixels so the constant spells its value (`sp_4` is 8 px). `sp_13` and `sp_15` do not exist: 26 and 30
/// are off the scale. An inset or gap in a `.p`/`.m`/`.gap` call is one of these or 0; a value the reference
/// forces off the grid is a named constant with a comment, never an inline literal (spec 5.2). Above 32 is
/// layout, not spacing.
#[allow(non_upper_case_globals)]
pub mod sp {
    pub const sp_1: f32 = 2.0;
    pub const sp_2: f32 = 4.0;
    pub const sp_3: f32 = 6.0;
    pub const sp_4: f32 = 8.0;
    pub const sp_5: f32 = 10.0;
    pub const sp_6: f32 = 12.0;
    pub const sp_7: f32 = 14.0;
    pub const sp_8: f32 = 16.0;
    pub const sp_9: f32 = 18.0;
    pub const sp_10: f32 = 20.0;
    pub const sp_11: f32 = 22.0;
    pub const sp_12: f32 = 24.0;
    pub const sp_14: f32 = 28.0;
    pub const sp_16: f32 = 32.0;
}

pub use sp::*;

/// Radii (Good Company BRAND 6): 10 for a sidebar row or small field, 16 for a menu, input, code block or ticket,
/// 20 for a card, bubble, approval or receipt, and a full pill for anything you press. When in doubt, rounder.
pub mod radius {
    /// A full pill: GPUI clamps a corner to half the box, so this rounds any height fully.
    pub const PILL: f32 = 999.0;
    pub const ROW: f32 = 10.0;
    pub const SIDEBAR_ROW: f32 = 10.0;
    pub const CHIP: f32 = PILL;
    pub const BUTTON: f32 = PILL;
    pub const INPUT: f32 = 16.0;
    /// A grey card (fill, no line), BRAND 16.
    pub const CARD: f32 = 12.0;
    /// A group of rows (one hairline, no fill), BRAND 16: the kit `card()`, its frame and a settings section.
    pub const GROUP: f32 = 12.0;
    pub const SETTINGS_CARD: f32 = GROUP;
    pub const TICKET: f32 = 16.0;
    /// A toast is a floating surface: the pop-up shell's corners.
    pub const TOAST: f32 = POPOVER;
    pub const POPOVER: f32 = 12.0;
    pub const TOOLTIP: f32 = 10.0;
    pub const PILL_TAG: f32 = PILL;
    /// A bubble rounds 18 (Reason's, walk-r2 lane R; was 20) with one 6 px corner on the sender's side ([`BUBBLE_TAIL`]).
    pub const BUBBLE: f32 = 18.0;
    pub const BUBBLE_TAIL: f32 = 6.0;
    pub const TRAY: f32 = 20.0;
    pub const WINDOW_MAC: f32 = 14.0;
    pub const WINDOW_WIN: f32 = 8.0;
}

/// What paints over what, where a screen floats something over itself: `gpui::deferred(card).with_priority(layer::CARD)`.
/// A larger number paints later, so it is on top. Never a bare number: a new layer gets a name here.
pub mod layer {
    /// A card or a picker a page floats over itself: a hover card in a thread.
    pub const CARD: usize = 1;
    /// A picker or a menu that opens over such a card: the reaction picker, the chat box's menu.
    pub const PICKER: usize = 2;
    /// A tooltip a screen holds open itself, over the picker it explains.
    pub const TIP: usize = 3;
    /// The quote bar over selected text: above every card, picker and tooltip a page draws.
    pub const QUOTE: usize = 9;
    /// The overlay layer: every menu, popover, sheet, dialog and toast the kit opens. Always on top.
    pub const OVERLAY: usize = 100;
}

/// The window the reference draws: 1404 x 864 inside a 1440 x 900 canvas (TOKENS 3).
pub const WINDOW_W: f32 = 1404.0;
pub const WINDOW_H: f32 = 864.0;
/// The narrowest window the app opens at (its `window_min_size`).
pub const WINDOW_MIN_W: f32 = 720.0;
/// The sidebar at its narrowest default, the reference and the smallest windows (Reason R2's 260 plus room; header 51,
/// TOKENS 3). On a larger window it takes [`SIDEBAR_SHARE`] of it, up to [`SIDEBAR_GROWN_MAX`] (walk r4 lane S, 43: "the
/// left sidebar looks quite small compared to the whole space").
pub const SIDEBAR_W: f32 = 280.0;
pub const SIDEBAR_SHARE: f32 = 0.2;
pub const SIDEBAR_GROWN_MAX: f32 = 360.0;

/// The sidebar's width at rest in a window `window_w` wide.
pub fn sidebar_default_w(window_w: f32) -> f32 {
    (window_w * SIDEBAR_SHARE).round().clamp(SIDEBAR_W, SIDEBAR_GROWN_MAX)
}
/// The narrowest and widest the person can drag the sidebar (W8).
pub const SIDEBAR_MIN_W: f32 = 220.0;
pub const SIDEBAR_MAX_W: f32 = 420.0;
thread_local! {
    // Per thread (the UI thread's, in the app), so a test that drags the edge never moves another test's sidebar.
    static SIDEBAR_CUR: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) }; // 0 = the default
}
thread_local! {
    static SIDEBAR_SHUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// BRAND 10: the one sidebar button closed the sidebar; the page takes its room and the button moves to the top bar.
pub fn sidebar_shut() -> bool {
    SIDEBAR_SHUT.with(|c| c.get())
}

pub fn set_sidebar_shut(shut: bool) {
    SIDEBAR_SHUT.with(|c| c.set(shut));
}

thread_local! {
    /// How far open the sidebar is drawn this frame (0 shut, 1 open), as the frame's slide leaves it.
    static SIDEBAR_DRAWN: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// How far open the sidebar is drawn this frame: 0 shut, 1 open, between while it slides (walk round 2: the header's
/// room beside the sidebar button follows the slide instead of jumping on its first frame).
pub fn sidebar_drawn() -> f32 {
    SIDEBAR_DRAWN.with(|c| c.get())
}

/// Set by the frame as it lays the sidebar out.
pub fn set_sidebar_drawn(k: f32) {
    SIDEBAR_DRAWN.with(|c| c.set(k.clamp(0.0, 1.0)));
}

/// The sidebar's width now: [`SIDEBAR_W`] until the person drags its edge (W8), then their width.
pub fn sidebar_w() -> f32 {
    if sidebar_shut() {
        return 0.0;
    }
    sidebar_open_w()
}

/// The sidebar's width when it is open, shut or not: what the sidebar lays itself out at, so it keeps its shape as it
/// slides shut.
pub fn sidebar_open_w() -> f32 {
    match SIDEBAR_CUR.with(|c| c.get()) {
        w if w >= SIDEBAR_MIN_W => w,
        _ => sidebar_default_w(crate::overlays::root_size().0),
    }
}

/// Sets the sidebar's width, clamped to [`SIDEBAR_MIN_W`]..[`SIDEBAR_MAX_W`]; returns what it took.
pub fn set_sidebar_w(w: f32) -> f32 {
    let w = if w.is_finite() { w.clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W).round() } else { SIDEBAR_W };
    SIDEBAR_CUR.with(|c| c.set(w));
    w
}
/// The top bar (BRAND 16): 56 high, no rule under it.
pub const HEADER_H: f32 = 56.0;
/// The one reading column (Max, Nov 25 2026 walk: "stretch the overall workspace wider, there's a bunch of blank space
/// from left to right"; was 720, T3 Code's is 46 rem and its wide setting 72 rem): chat, peer, group, automations,
/// home, waiting and usage sit in `min(CONTENT_COLUMN, pane - 2 * gutter)`, centred and top-aligned, so it grows with
/// the pane up to this; the composer shares it. Boards, settings detail and tables fill the pane instead.
pub const CONTENT_COLUMN: f32 = 880.0;
/// Chat column and composer width (TOKENS 3): the same length as [`CONTENT_COLUMN`], kept so callers move over in a
/// later batch.
pub const CHAT_COLUMN: f32 = CONTENT_COLUMN;
/// A coding thread's message column and chat box: the one reading column (owner, Nov 28 22:23: the coding thread's box
/// "looks too long", the channel's is the length he likes; it was 120 wider from Nov 25).
pub const CODING_COLUMN: f32 = CONTENT_COLUMN;
/// The one width rule for a thread's message column and its chat box (Max, Nov 25 walk): the same token for both, by what
/// the thread is. A coding thread reads [`CODING_COLUMN`]; a channel, a Pilot chat and a New thread that is not code
/// read [`CONTENT_COLUMN`]. Callers ask this; none holds a number of its own.
pub const fn chat_column(coding: bool) -> f32 {
    if coding {
        CODING_COLUMN
    } else {
        CONTENT_COLUMN
    }
}
/// BRAND §6 "Reading column" (680 at most; a coding thread 800): how wide a thread's prose reads inside its column. The
/// column itself grows with the pane ([`chat_column`]); its words stop here (Max's walk, Nov 27 17:39, 03.png: "some of
/// the text looks either too big or too wide").
pub const fn reading_measure(coding: bool) -> f32 {
    // Reason's prose stops near 684 in a session and a DM alike (a 740 column less its 24 and 32 sides); a coding
    // thread's column stays wider for code, its words do not (was 800).
    let _ = coding;
    680.0
}

/// A bubble's padding (Reason R1, measured on demo.reasonmachines.com Nov 27 2026). Every chat surface reads these;
/// none holds a number of its own.
pub mod thread {
    /// A bubble's padding above and below, and at its sides.
    pub const BUBBLE_PAD_Y: f32 = 8.0;
    pub const BUBBLE_PAD_X: f32 = 14.0;
}

/// Between one speaker's turn and the next in a thread (Reason R1, same walk; was 24).
pub const TURN_GAP: f32 = 16.0;

/// A settings row's control column (UI pass decisions 2026-11-13, item 4): inputs and selects share one fixed right
/// column this wide, ending at the row padding; toggles and pills hug the right edge instead.
pub const SETTING_CONTROL_W: f32 = 240.0;

/// Navigation rows (the sidebar's nav and the Settings nav): one icon-to-label gap, so a narrow glyph and a wide
/// one read the same distance from their words (owner, 19:57Z: Tools and Memory read bunched).
pub mod nav {
    /// From an icon's right edge to its label's left edge.
    pub const ICON_GAP: f32 = 10.0;

    /// Where a row's label starts, given where its icon starts and how wide it is.
    pub const fn label_x(icon_x: f32, icon: f32) -> f32 {
        icon_x + icon + ICON_GAP
    }
}

#[cfg(test)]
mod tests {
    use super::{hair, set_scale, set_zoom};

    /// Owner, Nov 27 2026: "take their pixel for pixel thread ... match it thing for thing". Reason's user bubble in a
    /// session (demo.reasonmachines.com, computed styles, a 1404 x 864 window) rounds 18 with 8 by 14 padding.
    #[test]
    fn the_bubble_is_reasons() {
        const REASON_BUBBLE: (f32, f32, f32) = (18.0, 8.0, 14.0);
        assert_eq!((super::radius::BUBBLE, super::thread::BUBBLE_PAD_Y, super::thread::BUBBLE_PAD_X), REASON_BUBBLE);
    }

    /// Reason leaves 16 between one speaker's turn and the next (same walk).
    #[test]
    fn turns_part_at_reasons_gap() {
        const REASON_TURN_GAP: f32 = 16.0;
        assert_eq!(super::TURN_GAP, REASON_TURN_GAP);
    }

    /// Reason's prose stops near 684 in a session and a DM alike: a 740 column less its 24 and 32 sides (same walk).
    #[test]
    fn prose_stops_at_reasons_measure() {
        const REASON_MEASURE: f32 = 680.0;
        assert_eq!((super::reading_measure(false), super::reading_measure(true)), (REASON_MEASURE, REASON_MEASURE), "chat and coding");
    }

    /// Reason's cards and settings groups round 12 (same walk; was 20 and 16).
    #[test]
    fn cards_round_at_reasons_radius() {
        const REASON_CARD_R: f32 = 12.0;
        assert_eq!((super::radius::CARD, super::radius::GROUP), (REASON_CARD_R, REASON_CARD_R));
    }
    use gpui::px;

    /// A 0.5 px line is one device pixel on a 1x and a 2x window and in the 2x shots, never half of one.
    #[test]
    fn fine_lines_are_at_least_one_device_pixel() {
        set_scale(1.0);
        assert_eq!(hair(0.5), px(1.0), "1x window: one device pixel");
        set_scale(1.5);
        assert_eq!(hair(0.5), px(1.0 / 1.5), "1.5x window: one device pixel");
        set_scale(2.0);
        assert_eq!(hair(0.5), px(0.5), "2x window: the reference's half point");
        set_scale(1.0);
        set_zoom(2.0);
        assert_eq!(hair(0.5), px(1.0), "the 2x shot path is unchanged");
        set_zoom(1.0);
        assert_eq!(hair(1.0), px(1.0));
    }
}
