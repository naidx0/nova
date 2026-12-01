//! The working indicator: the brand's eyes. BRAND 4: "the eyes are also the typing and loading indicator", and under
//! 32 px they are `nova-eyes.svg`: two ink pills on a sky tile. They blink while something works. Pilots blinking is one of the four things
//! that move (BRAND 19); a turning spinner is not. Still (open) under reduced motion.
//!
//! A decorative loop that asks only for the frames a blink needs: 30 a second while the eyes close and open, then one
//! wake at the next blink. Nothing is asked while it is scrolled out of view or off the window. Inside a cached view's
//! stage it draws on the stage (`motion::stand_in`).

use std::time::Duration;

use gpui::{canvas, div, AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use crate::motion;
use crate::theme::ActiveTheme;
use crate::units::u;

static EPOCH: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

pub use crate::motion::{BLINK, BLINK_EVERY};
/// How far a blink closes the eyes: the pills keep this share of their height at its middle.
const SHUT: f32 = 0.2;

/// The glyph name a state uses for "working" ("Running now", a session at work): drawn by [`state_icon`] as the
/// working eyes, never as a still ring (BRAND 4: "the eyes are also the typing and loading indicator").
pub const WORKING: &str = "spinner";

/// A state's glyph, `size` CSS px: [`WORKING`] is the working eyes, blinking; any other name is its icon in `color`.
pub fn state_icon(name: &str, size: f32, color: Hsla, window: &mut Window, cx: &App) -> AnyElement {
    if name == WORKING {
        return spinner(size, color, window, cx);
    }
    crate::icons::icon(name, size, color).into_any_element()
}

/// The working indicator, `size` CSS px: the eyes on their sky tile, blinking. Its colours are the brand's own on
/// every ground (the tile is what tells it from a pause sign), so `color` is not used.
pub fn spinner(size: f32, color: Hsla, window: &mut Window, cx: &App) -> AnyElement {
    let _ = (window, color);
    let tile = cx.theme().signal;
    if cx.reduce_motion() {
        return eyes(size, tile, 1.0).into_any_element();
    }
    if motion::staging() {
        return motion::stand_in(div().flex_none().size(u(size)), move |_, _, _| blinking(size, tile)).into_any_element();
    }
    blinking(size, tile)
}

/// How open the eyes are (1 open, [`SHUT`] at a blink's middle) `t` after they began, and how long until a frame is
/// next needed: none while a blink runs, else the wait for the next one.
pub fn blink_at(t: Duration) -> (f32, Option<Duration>) {
    let into = Duration::from_nanos((t.as_nanos() % BLINK_EVERY.as_nanos()) as u64);
    if into < BLINK {
        let k = into.as_secs_f32() / BLINK.as_secs_f32();
        (1.0 - (1.0 - SHUT) * (std::f32::consts::PI * k).sin(), None)
    } else {
        (1.0, Some(BLINK_EVERY - into))
    }
}

fn blinking(size: f32, tile: Hsla) -> AnyElement {
    let (open, wait) = blink_at(motion::now().saturating_duration_since(*EPOCH));
    let ask = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| match wait {
            None => motion::decorative_frame_in(bounds, window, cx),
            Some(after) => motion::decorative_wake_in(bounds, after, window, cx),
        },
    )
    .absolute()
    .size_full();
    eyes(size, tile, open).child(ask).into_any_element()
}

/// The loading ring, `size` CSS px: the `spinner` arc in `color`, one turn every [`motion::SPIN`] (owner, Nov 29, 13:
/// "I'd love a loading animation if it's showing checking, like a spinning circle"). For a wait on a step the person
/// started (checking, importing); a Pilot at work keeps the eyes ([`spinner`]). Still under reduced motion, and it asks
/// for frames only while it is on screen.
pub fn ring(size: f32, color: Hsla, window: &mut Window, cx: &App) -> AnyElement {
    let _ = window;
    if cx.reduce_motion() {
        return arc(size, color, 0.0).into_any_element();
    }
    if motion::staging() {
        return motion::stand_in(div().flex_none().size(u(size)), move |_, _, _| turning(size, color)).into_any_element();
    }
    turning(size, color)
}

/// How far round the ring is (0 to 1) `t` after it began.
pub fn turn_at(t: Duration) -> f32 {
    (t.as_secs_f32() / motion::SPIN.as_secs_f32()).fract()
}

fn arc(size: f32, color: Hsla, turn: f32) -> Div {
    let glyph = crate::icons::turned(crate::icons::icon("spinner", size, color), 360.0 * turn);
    div().debug_selector(|| "loading-ring".into()).relative().flex_none().size(u(size)).child(glyph)
}

fn turning(size: f32, color: Hsla) -> AnyElement {
    let turn = turn_at(motion::now().saturating_duration_since(*EPOCH));
    arc(size, color, turn).child(motion::decorative_probe()).into_any_element()
}

/// The indeterminate bar's moving part: this share of the track.
pub const BAR_SPAN: f32 = 0.3;
/// The bar's height (CSS px).
pub const BAR_H: f32 = 4.0;
/// The track's opacity of the ink.
const BAR_TRACK: f32 = 0.12;

/// A loading bar across its container in `color` (owner, Nov 29, 28: "I'd love a loading bar or a spinner because it
/// says importing"). `Some(v)` fills `v` (0 to 1) of the track; `None` sweeps a [`BAR_SPAN`] segment across it every
/// [`motion::SWEEP`]. Under reduced motion an unknown wait is a still segment in the middle.
pub fn bar(value: Option<f32>, color: Hsla, cx: &App) -> AnyElement {
    let track = div().debug_selector(|| "loading-bar".into()).relative().w_full().h(u(BAR_H)).rounded(u(BAR_H / 2.0)).bg(color.opacity(BAR_TRACK)).overflow_hidden();
    let fill = |from: f32, span: f32| {
        div()
            .debug_selector(|| "loading-bar-fill".into())
            .absolute()
            .top_0()
            .h_full()
            .left(gpui::relative(from))
            .w(gpui::relative(span))
            .rounded(u(BAR_H / 2.0))
            .bg(color)
    };
    match value {
        Some(v) => track.child(fill(0.0, v.clamp(0.0, 1.0))).into_any_element(),
        None if cx.reduce_motion() => track.child(fill((1.0 - BAR_SPAN) / 2.0, BAR_SPAN)).into_any_element(),
        None => {
            let from = sweep_at(motion::now().saturating_duration_since(*EPOCH));
            track.child(fill(from, BAR_SPAN)).child(motion::decorative_probe()).into_any_element()
        }
    }
}

/// Where the sweeping segment starts (a share of the track, from just off its left edge to its right) `t` after it began.
pub fn sweep_at(t: Duration) -> f32 {
    let k = (t.as_secs_f32() / motion::SWEEP.as_secs_f32()).fract();
    -BAR_SPAN + (1.0 + BAR_SPAN) * motion::SWEEP_EASE.curve.apply(k)
}

/// `nova-eyes.svg` in a 512 box: the tile's corner, a pill's width and height, and the room between the two pills.
pub const TILE: f32 = 512.0;
pub const TILE_R: f32 = 115.0;
pub const PILL: (f32, f32) = (59.0, 158.0);
pub const PILL_GAP: f32 = 86.0;
/// The pills' ink (`#141414`), on the sky tile in light and dark alike.
const INK: u32 = 0x141414;

/// The eyes `open` of the way (1 open) as `nova-eyes.svg` draws them, fitted to `size`: the sky tile with its corner,
/// and the two ink pills centred on it.
fn eyes(size: f32, tile: Hsla, open: f32) -> Div {
    let k = size / TILE;
    let (w, h, gap) = (PILL.0 * k, PILL.1 * k, PILL_GAP * k);
    let ink: Hsla = gpui::rgb(INK).into();
    let pill = move || div().flex_none().w(u(w)).h(u((h * open).max(w * 0.5))).rounded(u(w / 2.0)).bg(ink);
    div()
        .debug_selector(|| "working-eyes".into())
        .relative()
        .flex_none()
        .size(u(size))
        .rounded(u(TILE_R * k))
        .bg(tile)
        .flex()
        .items_center()
        .justify_center()
        .gap(u(gap))
        .child(pill())
        .child(pill())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eyes stay open between blinks and ask for one wake at the next; a blink closes them to [`SHUT`] at its
    /// middle, asking for frames while it runs, and opens them again.
    /// BRAND 4: under 32 px the eyes are `nova-eyes.svg`, read from the file itself: the tile's corner, the pills' size,
    /// the room between them and their ink. Bare pills read as a pause sign.
    #[test]
    fn the_eyes_are_the_brands_tile_and_pills() {
        let svg = include_str!("../../../../docs/brand/concepts/good-company/logo/nova-eyes.svg");
        assert!(svg.contains(&format!("width=\"{TILE}\"")) && svg.contains(&format!("rx=\"{TILE_R}\"")), "the tile: {svg}");
        assert!(svg.contains(&format!("width=\"{}\" height=\"{}\"", PILL.0, PILL.1)), "the pills");
        assert!(svg.contains(r#"x="154""#) && svg.contains(&format!("x=\"{}\"", 154.0 + PILL.0 + PILL_GAP)), "the room between");
        assert!(svg.contains(&format!("#{INK:06x}")) && svg.contains("#7cc4ff"), "ink on sky");
        assert_eq!(crate::theme::Theme::light().signal, crate::theme::Theme::dark().signal, "the tile is one sky on both grounds");
    }

    /// The loading ring turns once a [`motion::SPIN`] and the unknown wait's segment sweeps from off the left edge to off
    /// the right every [`motion::SWEEP`]; both repeat on their beat.
    #[test]
    fn the_ring_turns_and_the_bar_sweeps_on_their_beats() {
        assert_eq!(turn_at(Duration::ZERO), 0.0);
        assert!((turn_at(motion::SPIN / 4) - 0.25).abs() < 1e-3);
        assert!((turn_at(motion::SPIN + motion::SPIN / 2) - 0.5).abs() < 1e-3, "it repeats");
        assert!((sweep_at(Duration::ZERO) + BAR_SPAN).abs() < 1e-4, "starts just off the left edge");
        let mid = sweep_at(motion::SWEEP / 2);
        assert!(mid > -BAR_SPAN && mid < 1.0, "{mid}");
        assert!(sweep_at(motion::SWEEP - Duration::from_millis(1)) > 0.99, "ends off the right edge");
    }

    #[test]
    fn the_eyes_blink_on_their_beat_and_rest_open_between() {
        assert_eq!(blink_at(BLINK), (1.0, Some(BLINK_EVERY - BLINK)), "open after a blink, waiting for the next");
        let (mid, wait) = blink_at(BLINK / 2);
        assert!((mid - SHUT).abs() < 1e-3 && wait.is_none(), "{mid} {wait:?}");
        let (start, _) = blink_at(Duration::ZERO);
        assert_eq!(start, 1.0, "a blink starts from open");
        assert_eq!(blink_at(BLINK_EVERY + BLINK / 2).0, mid, "the beat repeats");
    }
}
