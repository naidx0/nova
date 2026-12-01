//! The GPUI paint adapter: the only file in `marks` that names GPUI types.
//!
//! A pilot is a `canvas` that asks the rig for the pose at the current time and fills each capsule
//! as a polygon. GPUI has no masks, so the eye holes are painted in the colour of the surface behind
//! the mark (`eye`), which looks the same as a cut-out on a plain surface; pass the row's hover or
//! selection colour when the mark sits on one. Animation requests the next frame only while a moving
//! state is shown and reduced motion is off.

use std::sync::OnceLock;
use std::time::Instant;

use gpui::{canvas, div, point, px, App, Bounds, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, RenderOnce, Styled, Window};

use super::avatar::{Avatar, Logo, LogoContent, TILE_MARK, TILE_RADIUS};
use super::bot_marks::{bot, BotDesign, BotGeom};
use super::bot_motion::{mood_pose, BotState, Next};
use super::geom::Capsule;
use super::palette::Swatch;
use super::spec::{MarkSpec, Rig, CENTRE};
use super::states::{pose_blended, Pose, State, LOOP_MS};
use crate::units::u;

/// 001 "Smallest size 14px".
pub const MIN_PX: f32 = 14.0;
/// The smallest thickness an eye draws in px: under it the holes blur into the ink (the brand's
/// pixel-eye rule for its small optical marks, docs/brand/pilot REPO.md).
pub const EYE_MIN_PX: f32 = 1.6;
/// At sidebar size the holes get the stronger optical floor so they read as eyes, not pinpricks.
pub const EYE_MIN_LARGE_PX: f32 = 2.2;
pub const EYE_LARGE_FROM_PX: f32 = 28.0;
/// Eyes draw at every size (#365); the idle blink still needs this many px to read — a blinking
/// eye under it is flicker, not a face.
pub const BLINK_MIN_PX: f32 = 18.0;

/// Whether the idle blink may run at `px` (eyes themselves always draw).
pub fn blinkable(px: f32) -> bool {
    px >= BLINK_MIN_PX
}

/// The eye tint rule (owner, Nov 5 2026: eyes bright and clear on every fill): the eyes are white or the surface behind
/// the mark (as a cut-out shows it), whichever stands clearer of the ink. A dark fill keeps white eyes on any surface (a
/// hovered row, a card, a dark page); a light fill on a dark page shows the surface. Comparing the two contrasts keeps
/// an ink near the middle (Scout's sage, luminance 0.179) from flipping on a small change of colour.
pub fn eye_tint(ink: Hsla, surface: Hsla) -> Hsla {
    let lum = |c: Hsla| {
        let c = c.to_rgb();
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    };
    let contrast = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let (i, s) = (lum(ink), lum(surface));
    if contrast(1.0, i) >= contrast(s, i) {
        gpui::white()
    } else {
        surface
    }
}

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(crate::motion::now)
}

/// Milliseconds on the shared mark clock (wraps every 1000 loops to keep f32 precise).
pub fn clock_ms() -> f32 {
    let ms = crate::motion::now().saturating_duration_since(epoch()).as_secs_f64() * 1000.0;
    (ms % (LOOP_MS as f64 * 1000.0)) as f32
}

fn rgb(v: u32) -> Hsla {
    gpui::rgb(v).into()
}

/// Fills `pose` into `bounds` (a square; the 48 unit box maps onto it). Eyes draw at every size
/// (`eye` `None` is a workspace tile, not a Pilot).
pub fn paint_pose(pose: &Pose, bounds: Bounds<Pixels>, ink: Hsla, eye: Option<Hsla>, window: &mut Window) {
    paint_pose_at(pose, bounds, ink, eye, 1.0, window)
}

/// Every Pilot mark fills its box alike (owner, Nov 6 00:54Z: "every Pilot mark the same size, never a tiny mark
/// with minuscule lines"): a rig whose rest ink reaches less than this far from the centre of the 48 unit box is
/// drawn larger, its bars thicker with it.
pub const MIN_REACH: f32 = 22.0;

/// How far a pose's ink reaches from the box centre, in box units (the larger of the two axes).
pub fn reach(bars: &[Capsule]) -> f32 {
    bars.iter()
        .map(|c| (c.a.x - 24.0).abs().max((c.b.x - 24.0).abs()).max((c.a.y - 24.0).abs().max((c.b.y - 24.0).abs())) + c.r)
        .fold(0.0, f32::max)
}

/// The scale a rig is drawn at: 1, or what brings its rest ink out to [`MIN_REACH`].
pub fn fill_scale(rig: &Rig) -> f32 {
    let r = reach(&rig.bars);
    if r > 0.0 && r < MIN_REACH {
        MIN_REACH / r
    } else {
        1.0
    }
}

/// [`paint_pose`] at `scale` about the box centre.
pub fn paint_pose_at(pose: &Pose, bounds: Bounds<Pixels>, ink: Hsla, eye: Option<Hsla>, scale: f32, window: &mut Window) {
    let size = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
    let k = size / 48.0 * scale;
    let (ox, oy) = (
        f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0 - 24.0 * k,
        f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.0 - 24.0 * k,
    );
    let fill = |c: &Capsule, colour: Hsla, window: &mut Window| {
        let segs = ((c.r * k) * 3.0).ceil().clamp(6.0, 32.0) as usize;
        let pts: Vec<_> = c.outline(segs).into_iter().map(|q| point(px(ox + q.x * k), px(oy + q.y * k))).collect();
        let mut b = PathBuilder::fill();
        b.add_polygon(&pts, true);
        if let Ok(path) = b.build() {
            window.paint_path(path, colour);
        }
    };
    for bar in &pose.bars {
        fill(bar, ink, window);
    }
    if let Some(eye) = eye.map(|s| eye_tint(ink, s)) {
        for e in &pose.eyes {
            // #365: an eye never draws thinner than EYE_MIN_PX; the small sizes keep the pair, not
            // a smudge (same centres and spans, a raster floor like the brand's 16 px pixel eyes).
            let floor = if size >= EYE_LARGE_FROM_PX { EYE_MIN_LARGE_PX } else { EYE_MIN_PX };
            let e = if e.r * k * 2.0 < floor { Capsule::new(e.a, e.b, floor / 2.0 / k) } else { *e };
            fill(&e, eye, window);
        }
    }
}

/// What a live Pilot face poses through the state engine: the body it wears, else its shape ([`super::shapes`]).
pub(crate) fn live_body(spec: &MarkSpec, size: f32) -> Option<std::sync::Arc<super::body::Body>> {
    super::body::worn(spec).or_else(|| Some(super::shapes::as_body(super::bot_alloc::shape_of(spec), size)))
}

/// The state a live mark draws for `state`: its own on the state engine (`on`), the house state on a bare face (slice 7).
pub(crate) fn live_state(on: bool, state: State) -> State {
    if on { state } else { state.house() }
}

/// The frame a live mark on the engine draws at `now`: `from` blending into `state` since `since`, the lid at `open`;
/// `held` in a list row ([`super::body::frame_held`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn live_still(body: &super::body::Body, size: f32, from: State, state: State, since: f32, now: f32, phase_ms: f32, reduced: bool, open: f32, held: bool) -> super::body::Still {
    let mut v = if super::shapes::is_shape(body) {
        super::shapes::view_blended(from, state, since, now, phase_ms, reduced)
    } else {
        super::body::view_blended(from, state, since, now, phase_ms, reduced, None)
    };
    v.lid *= open;
    let volume = super::body::volume(body, size);
    if held { super::body::frame_held(&volume, &v) } else { super::body::frame(&volume, &v) }
}

/// A state change to show: the mark blends from `from` into the current state over 160 ms starting
/// at `since_ms` on [`clock_ms`].
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub from: State,
    pub since_ms: f32,
}

/// A pilot mark in a `size` px square (never under 14 px), in `state`, ink `ink`, eye holes in the
/// surface colour `eye`. A moving mark inside a cached view's stage draws on the stage (`motion::stand_in`), and so
/// does an idle one that blinks (786): its blink frames and the wake for the next blink are asked of the view that
/// paints it, which in place is the cached part itself (the sidebar: every blink drew the sidebar and the page again).
pub fn pilot(rig: Rig, state: State, size: f32, ink: Hsla, eye: Hsla, change: Option<Change>) -> impl IntoElement {
    live(rig, false, state, size, ink, eye, change)
}

/// [`pilot`], and with `face` a Pilot's face ([`bot_face`]): with no body worn it draws its shape.
fn live(rig: Rig, face: bool, state: State, size: f32, ink: Hsla, eye: Hsla, change: Option<Change>) -> gpui::AnyElement {
    let size = size.max(MIN_PX);
    let rig = rig.at_size(size);
    // A Pilot wearing an object body (#1215) draws it wherever its mark shows.
    let engine = super::body::worn(&rig.spec);
    if let (true, None, Some(body)) = (face, &engine, live_body(&rig.spec, size)) {
        let phase = rig.phase_ms;
        if (super::shapes::animates(state) || change.is_some()) && crate::motion::staging() {
            let stand_in = div().flex_none().size(u(size));
            return crate::motion::stand_in(stand_in, move |_, _, _| shape_moving(body.clone(), phase, state, size, ink, eye, change).into_any_element()).into_any_element();
        }
        return shape_moving(body, phase, state, size, ink, eye, change).into_any_element();
    }
    let on = engine.is_some();
    let state = live_state(on, state);
    let blinks = state == State::Idle && (blinkable(size) || on);
    // A done Pilot on the engine celebrates now and then (open-bot-avatar 0.3): it draws on the stage too.
    let celebrates = state == State::Done && on;
    if (state.animates() || change.is_some() || blinks || celebrates) && crate::motion::staging() {
        let stand_in = div().flex_none().size(u(size));
        return crate::motion::stand_in(stand_in, move |_, _, _| moving(rig.clone(), engine.clone(), state, size, ink, eye, change).into_any_element()).into_any_element();
    }
    moving(rig, engine, state, size, ink, eye, change).into_any_element()
}

/// A Pilot's shape live in `state`: still unless its state moves ([`super::shapes::frames`]), so an idle or done Pilot
/// costs no frames; the outline is built once per shape and size and only re-placed.
fn shape_moving(body: std::sync::Arc<super::body::Body>, phase_ms: f32, state: State, size: f32, ink: Hsla, eye: Hsla, change: Option<Change>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let reduced = super::still(cx);
            let now = clock_ms();
            let (from, since) = change.map(|c| (c.from, c.since_ms)).unwrap_or((state, f32::MIN));
            let still = live_still(&body, size, from, state, since, now, phase_ms, reduced, 1.0, false);
            paint_shape(&still, size, bounds, hex(ink), hex(eye), window);
            if !window.content_mask().bounds.intersects(&bounds) {
                return;
            }
            match super::shapes::frames(state, reduced, now - since < super::states::BLEND_MS) {
                super::shapes::Frames::None => {}
                super::shapes::Frames::Blend => window.request_animation_frame(),
                super::shapes::Frames::Decorative => crate::motion::decorative_frame_in(bounds, window, cx),
            }
        },
    )
    .flex_none()
    .size(u(size))
}

#[allow(clippy::too_many_arguments)]
fn moving(rig: Rig, worn: Option<std::sync::Arc<super::body::Body>>, state: State, size: f32, ink: Hsla, eye: Hsla, change: Option<Change>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let reduced = super::still(cx);
            let now = clock_ms();
            let (from, since) = change.map(|c| (c.from, c.since_ms)).unwrap_or((state, f32::MIN));
            let blink_ok = blinkable(size);
            let open = idle_lid(&rig, state, size, now, reduced);
            let mut look_wait = f32::INFINITY;
            // A done body's celebration: frames while one runs, else the wait until the next (seconds).
            let mut party: Option<f32> = None;
            if let Some(body) = &worn {
                let still = live_still(body, size, from, state, since, now, rig.phase_ms, reduced, open, rig.hold);
                paint_body(&still, size, bounds, if rig.spec.colour.is_some() { hex(ink) } else { super::body::hue(hex(ink), hex(eye), rig.spec.seed, &body.id) }, hex(eye), window);
                if state == State::Idle && !reduced {
                    let (_, easing, wait) = super::body::idle_look(now + rig.phase_ms * 7.0);
                    look_wait = if easing { 0.0 } else { wait };
                }
                if state == State::Done && !reduced {
                    let age = ((now + rig.phase_ms) / 1000.0).max(0.0);
                    party = Some(match super::ribbons::done_cycle(super::body::ribbon_seed(rig.phase_ms), age) {
                        (Some(_), _) => 0.0,
                        (None, wait) => wait,
                    });
                }
            } else {
                let mut pose = pose_blended(&rig, from, state, since, now, reduced);
                if (open - 1.0).abs() > 1e-3 {
                    for e in &mut pose.eyes {
                        *e = super::states::lidded(e, open);
                    }
                }
                paint_pose_at(&pose, bounds, ink, Some(eye), fill_scale(&rig), window);
            }
            let blending = !reduced && now - since < super::states::BLEND_MS;
            // Off screen (scrolled out of view, off the window) a mark asks for no frames.
            let visible = window.content_mask().bounds.intersects(&bounds);
            if blending && visible {
                // A state change is user-visible feedback: every frame until it lands.
                window.request_animation_frame();
            } else if state == State::Idle && !reduced && (blink_ok || look_wait.is_finite()) {
                // Idle's only life is the light blink (and a body's look around): frames while one runs, one wake for the next.
                let (_, blinking, wait) = if blink_ok { super::states::blink_plan(&rig, now) } else { (1.0, false, f32::INFINITY) };
                let (blinking, wait) = (blinking || look_wait == 0.0, wait.min(look_wait));
                if blinking {
                    crate::motion::decorative_frame_in(bounds, window, cx);
                } else if wait.is_finite() {
                    crate::motion::decorative_wake_in(bounds, std::time::Duration::from_secs_f32(wait / 1000.0), window, cx);
                }
            } else if let Some(wait) = party {
                if wait <= 0.0 {
                    crate::motion::decorative_frame_in(bounds, window, cx);
                } else {
                    crate::motion::decorative_wake_in(bounds, std::time::Duration::from_secs_f32(wait), window, cx);
                }
            } else if state.animates() && !reduced {
                crate::motion::decorative_frame_in(bounds, window, cx);
            }
        },
    )
    .flex_none()
    .size(u(size))
}

/// The lid over a `size` px mark's eyes at `now` (1 is open). #388: the light blink lives at idle only, every other
/// mode is its own transformation; reduced motion holds the lid open (spec 6), and so does a mark too small to blink.
pub(super) fn idle_lid(rig: &Rig, state: State, size: f32, now: f32, reduced: bool) -> f32 {
    if reduced || !blinkable(size) || state != State::Idle {
        return 1.0;
    }
    super::states::blink_plan(rig, now).0
}

/// A Pilot with an object body (#1215) in a `size` px square: the flat outline in [`super::body::hue`] of `ink`,
/// the eye pair in the eye tint on `surface`, never thinner than [`EYE_MIN_PX`]. Colours are
/// 0xRRGGBB swatch values.
pub fn pilot_body(body: std::sync::Arc<super::body::Body>, seed: u64, size: f32, ink: u32, surface: u32) -> impl IntoElement {
    pilot_body_picked(body, seed, size, ink, surface, false)
}

fn pilot_body_picked(body: std::sync::Arc<super::body::Body>, seed: u64, size: f32, ink: u32, surface: u32, picked: bool) -> impl IntoElement {
    let size = size.max(MIN_PX);
    canvas(|_, _, _| (), move |bounds, _, window, _| paint_body(&super::body::still(&body, size), size, bounds, if picked { ink } else { super::body::hue(ink, surface, seed, &body.id) }, surface, window))
        .flex_none()
        .size(u(size))
}

/// A Pilot with an object body held at `at_ms` of `state` (the 003 specimen frames): the frame its view gives at that
/// instant on a zero phase, never animated. Colours are 0xRRGGBB swatch values, as [`pilot_body`]'s.
pub fn body_at(body: std::sync::Arc<super::body::Body>, seed: u64, state: State, at_ms: f32, size: f32, ink: u32, surface: u32) -> impl IntoElement {
    let size = size.max(MIN_PX);
    canvas(|_, _, _| (), move |bounds, _, window, _| {
        let still = super::body::frame(&super::body::volume(&body, size), &super::body::view(state, at_ms, 0.0, false, None));
        paint_body(&still, size, bounds, super::body::hue(ink, surface, seed, &body.id), surface, window)
    })
    .flex_none()
    .size(u(size))
}

/// A body choice in the mark editor (#1215): `body` at rest, or `None` for the Pilot's own face (its shape) in its
/// swatch.
pub fn body_choice(rig: Rig, body: Option<std::sync::Arc<super::body::Body>>, size: f32, ink: Hsla, surface: Hsla) -> gpui::AnyElement {
    match body {
        Some(b) => pilot_body_picked(b, rig.spec.seed, size, hex(ink), hex(surface), rig.spec.colour.is_some()).into_any_element(),
        None => bot_face(&rig.spec, size, State::Idle, ink, surface),
    }
}

/// The Pilot's face a spec resolves to: the shape its seed carries ([`super::bot_alloc::shape_of`]), in the colour it
/// wears, playing `state` as the 003 sheet draws it, whole in every state with a corner badge while busy. A Pilot
/// wearing an object body draws the body instead (#1215). The one face every Pilot surface draws.
pub fn bot_face(spec: &MarkSpec, size: f32, state: State, ink: Hsla, surface: Hsla) -> gpui::AnyElement {
    live(spec.rig(), true, state, size, ink, surface, None)
}

/// [`bot_face`] in a list row, on one icon column with the people's avatars: a worn body keeps its square in every
/// state and wears its note as a badge ([`super::body::frame_held`]).
pub fn bot_face_held(spec: &MarkSpec, size: f32, state: State, ink: Hsla, surface: Hsla) -> gpui::AnyElement {
    live(spec.rig().held(), true, state, size, ink, surface, None)
}

/// A bot mark held at `at_ms` of `state`'s loop (the specimen frames): the pose at that instant,
/// never animated.
pub fn frozen_bot(spec: &MarkSpec, state: BotState, at_ms: f64, size: f32) -> impl IntoElement {
    let (design, swatch) = bot_pair(spec);
    let seed = spec.clock_key() as u32;
    let size = size.max(MIN_PX);
    canvas(|_, _, _| (), move |bounds, _, window, cx| {
        let dark = crate::theme::target_mode(cx) == crate::theme::Mode::Dark;
        paint_bot(&bot(design, size, dark, swatch, mood_pose(seed, at_ms, state)), bounds, window);
    })
    .flex_none()
    .size(u(size))
}

/// The (design, swatch) a spec draws: the design its seed carries, in the offered colour it wears
/// ([`super::bot_alloc::wearing`], as `icons::spec_ink` inks it).
pub(crate) fn bot_pair(spec: &MarkSpec) -> (BotDesign, super::palette::Swatch) {
    (super::bot_alloc::pair_of(spec).0, super::palette::swatch(super::bot_alloc::wearing(spec)))
}

/// A colour as the 0xRRGGBB swatch value the body painters take.
pub fn hex(c: Hsla) -> u32 {
    let c = c.to_rgb();
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    b(c.r) << 16 | b(c.g) << 8 | b(c.b)
}

/// `pts` turned `a` radians about `c` (a tilted eye of the house family).
fn lean(pts: Vec<gpui::Point<Pixels>>, c: gpui::Point<Pixels>, a: f32) -> Vec<gpui::Point<Pixels>> {
    if a == 0.0 {
        return pts;
    }
    let (sn, cs) = a.sin_cos();
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    pts.into_iter().map(|q| {
        let (x, y) = (f32::from(q.x) - cx, f32::from(q.y) - cy);
        point(px(cx + x * cs - y * sn), px(cy + x * sn + y * cs))
    }).collect()
}

/// Fills a body frame drawn for a `size` box into `bounds`.
fn paint_body(still: &super::body::Still, size: f32, bounds: Bounds<Pixels>, ink: u32, surface: u32, window: &mut Window) {
    paint_body_with(still, size, bounds, ink, surface, super::palette::eye(ink, surface), ink, window)
}

/// A Pilot shape ([`super::shapes`]) held at `at_ms` of `state` in `swatch` (the 003 sheet): one flat silhouette, its
/// eyes and the state's corner badge, never animated.
pub fn shape_at(shape: super::shapes::Shape, swatch: Swatch, state: State, at_ms: f32, size: f32, surface: Hsla) -> impl IntoElement {
    let size = size.max(MIN_PX);
    canvas(|_, _, _| (), move |bounds, _, window, cx| {
        let dark = crate::theme::target_mode(cx) == crate::theme::Mode::Dark;
        let body = super::shapes::as_body(shape, size);
        let still = super::body::frame(&super::body::volume(&body, size), &super::shapes::view(state, at_ms, 0.0, false));
        let ink = swatch.ink(if dark { crate::theme::Mode::Dark } else { crate::theme::Mode::Light });
        paint_shape(&still, size, bounds, ink, hex(surface), window)
    })
    .flex_none()
    .size(u(size))
}

/// Fills a Pilot shape's frame in [`super::palette::shape_paint`]'s colours: dark eyes, the badge on a disc of the
/// surface.
fn paint_shape(still: &super::body::Still, size: f32, bounds: Bounds<Pixels>, ink: u32, surface: u32, window: &mut Window) {
    let p = super::palette::shape_paint(ink, surface);
    paint_body_with(still, size, bounds, ink, p.ground, p.eye, p.mark, window)
}

/// Fills a body frame: the outline in `ink`, the eyes in `eye`, a badge's disc in `ground` and its marks in `mark`.
#[allow(clippy::too_many_arguments)]
fn paint_body_with(still: &super::body::Still, size: f32, bounds: Bounds<Pixels>, ink: u32, ground: u32, eye: u32, mark: u32, window: &mut Window) {
    let k = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / size;
    // The frame starts on a device pixel, so a house tile's straight sides and resting eyes land on the grid.
    let sf = window.scale_factor();
    let (ox, oy) = ((f32::from(bounds.origin.x) * sf).round() / sf, (f32::from(bounds.origin.y) * sf).round() / sf);
    let at = |q: &(f32, f32)| point(px(ox + q.0 * k), px(oy + q.1 * k));
    let fill = |polys: Vec<Vec<gpui::Point<Pixels>>>, colour: Hsla, window: &mut Window| {
        let rule = gpui::FillOptions::default().with_fill_rule(gpui::FillRule::NonZero);
        let mut b = PathBuilder::fill().with_style(gpui::PathStyle::Fill(rule));
        for p in &polys {
            b.add_polygon(p, true);
        }
        if let Ok(path) = b.build() {
            window.paint_path(path, colour);
        }
    };
    let side = super::palette::shade(ink, super::body::SIDE_SHADE);
    // Ribbons (open-bot-avatar 0.3): each piece a flat fill at its stretch of its ribbon's run of the body's hue, those
    // behind the body first and those in front of it after the eyes.
    let runs = if still.ribbons.is_empty() { Vec::new() } else { super::ribbons::palette(ink, still.seed) };
    let ribbons = |front: bool, window: &mut Window| {
        for piece in still.ribbons.iter().filter(|p| p.front == front) {
            let colour = runs.get(piece.ribbon).map_or(ink, |run| super::ribbons::run_at(run, (piece.along.0 + piece.along.1) / 2.0));
            fill(vec![piece.pts.iter().map(at).collect()], rgb(colour), window);
        }
    };
    ribbons(false, window);
    for (polys, face) in &still.layers {
        fill(polys.iter().map(|p| p.iter().map(at).collect()).collect(), rgb(if *face { ink } else { side }), window);
    }
    // A body giving way to a mark takes its eyes with it: their floor shrinks with it, and they go when it has nearly
    // gone, so no pair of specks is left behind the mark. An eye 0 wide is on the far side of a body turned away.
    if still.body > 0.2 {
        for (i, (x, y, w, h)) in still.eyes.into_iter().enumerate().filter(|e| e.1 .2 > 0.0) {
            let floor = EYE_MIN_PX * still.body.min(1.0);
            let (w, h) = ((w * k).max(floor), (h * k).max(floor));
            // The plain pill as before; a waiting slit, a happy arc or a shape between them as its outline.
            let pts = if still.look == (0.0, 0.0) {
                Capsule::stadium(super::geom::p(x * k, y * k), w, h).outline(8).into_iter().map(|q| point(px(ox + q.x), px(oy + q.y))).collect()
            } else {
                super::body::eye_outline((x * k, y * k), w, h, still.look.0, still.look.1).into_iter().map(|q| point(px(ox + q.0), px(oy + q.1))).collect()
            };
            let pts = lean(pts, point(px(ox + x * k), px(oy + y * k)), if i == 0 { still.tilt } else { -still.tilt });
            fill(vec![pts], rgb(eye), window);
        }
    }
    for g in &still.ground {
        fill(vec![g.iter().map(at).collect()], rgb(ground), window);
    }
    ribbons(true, window);
    // The mark (open-bot-avatar 0.3: thinking's three dots, an error's exclamation mark) in `mark`, a body's ink.
    for part in &still.marks {
        fill(vec![part.iter().map(at).collect()], rgb(mark), window);
    }
}

/// A pilot held at one moment of its `state` (`at_ms` into the loop): the 001 specimen frames, so
/// each frame shows its own pose and nothing animates.
pub fn frozen(rig: Rig, state: State, at_ms: f32, size: f32, ink: Hsla, eye: Hsla) -> impl IntoElement {
    let size = size.max(MIN_PX);
    let rig = rig.at_size(size);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let pose = super::states::pose(&rig, state, at_ms, false);
            paint_pose_at(&pose, bounds, ink, Some(eye), fill_scale(&rig), window);
        },
    )
    .flex_none()
    .size(u(size))
}

/// A person: a disc in the avatar's fill with initials in [`super::avatar::initials_ink`] (the Pilots' dark eye ink on
/// a person's bright colour, white on any other), optically centred (Inter's cap band sits on the line box centre,
/// `center.rs`).
pub fn person(avatar: &Avatar, size: f32) -> Div {
    div()
        .flex_none()
        .size(u(size))
        .rounded_full()
        .bg(rgb(avatar.fill()))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(super::avatar::initials_ink(avatar.fill())))
        .text_size(u(avatar.font_px(size)))
        .line_height(u(avatar.font_px(size).ceil()))
        .font_weight(FontWeight(super::avatar::INITIALS_WEIGHT as f32))
        .child(avatar.initials.clone())
}

/// The person's mark wherever the person draws (the sidebar's foot, a message, the header cluster; owner, 01:26Z: one
/// consistent mark): [`person`]'s disc in `fill`, the initials at the kit's share of the disc, optically centred. The
/// disc carries `tag` and its initials `{tag}-initials` as debug selectors, so tests can measure the glyph box. On a
/// fill marked yours (`super::own`) it draws your picture, `{tag}-photo`, cropped to the same disc, or your initials on
/// the colour you picked.
pub fn person_disc(initials: impl Into<gpui::SharedString>, fill: u32, size: f32, tag: impl Into<gpui::SharedString>) -> Div {
    let initials: gpui::SharedString = initials.into();
    let tag: gpui::SharedString = tag.into();
    if let Some(photo) = super::own::photo_for(fill) {
        use gpui::StyledImage;
        let photo_tag = tag.clone();
        return div().flex_none().size(u(size)).rounded_full().overflow_hidden().debug_selector(move || tag.to_string()).child(
            // The image's own radii clip it: a rounded parent does not.
            div().size_full().debug_selector(move || format!("{photo_tag}-photo")).child(gpui::img(photo).size_full().rounded_full().object_fit(gpui::ObjectFit::Cover)),
        );
    }
    let fill = super::own::drawn(fill);
    let font = Avatar { initials: initials.to_string(), swatch: 0 }.font_px(size);
    let glyph_tag = tag.clone();
    div()
        .flex_none()
        .size(u(size))
        .rounded_full()
        .bg(rgb(fill))
        .flex()
        .items_center()
        .justify_center()
        .debug_selector(move || tag.to_string())
        .child(
            div()
                .debug_selector(move || format!("{glyph_tag}-initials"))
                .text_color(rgb(super::avatar::initials_ink(fill)))
                .text_size(u(font))
                .line_height(u(font.ceil()))
                .font_weight(FontWeight(super::avatar::INITIALS_WEIGHT as f32))
                .child(initials),
        )
}

/// One of the ten Pilot bot marks (lanes/design/bots index.html), drawn live on the kit clock:
/// the state's pose at the current instant under normal motion, [`BotPose::rest`] under reduced
/// motion. A working mood frames continuously; idle holds a look and wakes once per move — a
/// glance ease, a look at the sky, a blink ([`live_pose`]) — and a reduced mark draws once and
/// asks for nothing.
#[derive(IntoElement)]
pub struct BotMark {
    design: BotDesign,
    swatch: Swatch,
    size: f32,
    state: BotState,
    seed: u32,
    held: Option<f64>,
}

impl BotMark {
    /// `design` in `swatch`, 28 px, idle, seed 1 — `.size`, `.state` and `.seed` override.
    pub fn new(design: BotDesign, swatch: Swatch) -> Self {
        Self { design, swatch, size: 28.0, state: BotState::Idle, seed: 1, held: None }
    }
    /// The px square it draws in (never under [`MIN_PX`]).
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    /// The mood it plays.
    pub fn state(mut self, state: BotState) -> Self {
        self.state = state;
        self
    }
    /// The mark's FNV seed — phase, blink timing and perks (`bot_seed(pilot_id)`).
    pub fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }
    /// A specimen: the mood's pose `at_ms` into its loop, held (no frames, no mood tracking).
    pub fn held(mut self, at_ms: f64) -> Self {
        self.held = Some(at_ms);
        self
    }
}

impl RenderOnce for BotMark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (design, swatch, state, seed) = (self.design, self.swatch, self.state, self.seed);
        let size = self.size.max(MIN_PX);
        if let Some(at_ms) = self.held {
            return canvas(|_, _, _| (), move |bounds, _, window, cx| {
                let dark = crate::theme::target_mode(cx) == crate::theme::Mode::Dark;
                // A specimen shows the mood's eyes: never the instant of a blink.
                let pose = super::bot_motion::BotPose { blink: 0.0, ..mood_pose(seed, at_ms, state) };
                paint_bot(&bot(design, size, dark, swatch, pose), bounds, window);
            })
            .flex_none()
            .size(u(size))
            .into_any_element();
        }
        // A moving mark inside a cached view's stage draws on the stage, like `pilot`.
        if crate::motion::staging() {
            let stand_in = div().flex_none().size(u(size));
            return crate::motion::stand_in(stand_in, move |_, _, _| bot_canvas(design, swatch, size, state, seed).into_any_element()).into_any_element();
        }
        bot_canvas(design, swatch, size, state, seed).into_any_element()
    }
}

/// A live mark's mood, the mood before it, and the clock ms it changed at.
type MoodChange = (BotState, BotState, f64);

thread_local! {
    /// The mood each live mark last drew, keyed by its seed and size: (mood, the mood before it, when it changed).
    static MOODS: std::cell::RefCell<std::collections::HashMap<(u32, u32), MoodChange>> = Default::default();
}

/// The mood change a live mark is inside of, if any: the mood it showed before `state` and the
/// clock ms it changed at. A mark seen for the first time has none (it opens settled, nothing
/// hops on a page load), and neither has one on a held clock (a shot: the change could never
/// finish). Two elements of one seed and size in different moods would trade the slot every
/// frame; a slot that changes again inside one frame is held unblended.
fn mood_change(seed: u32, size: f32, state: BotState, now: f64) -> Option<(BotState, f64)> {
    if crate::motion::fixed_clock() {
        return None;
    }
    MOODS.with(|m| {
        let mut m = m.borrow_mut();
        let slot = m.entry((seed, size.to_bits())).or_insert((state, state, f64::NEG_INFINITY));
        if slot.0 != state {
            let traded = now - slot.2 < crate::motion::DECORATIVE_FRAME.as_secs_f64() * 1000.0;
            *slot = (state, slot.0, if traded { f64::NEG_INFINITY } else { now });
        }
        // The mark clock wraps; a change from before the wrap is long over.
        if slot.2 > now {
            slot.2 = f64::NEG_INFINITY;
        }
        (slot.1 != slot.0 && slot.2.is_finite()).then_some((slot.1, slot.2))
    })
}

fn bot_canvas(design: BotDesign, swatch: Swatch, size: f32, state: BotState, seed: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let reduced = super::still(cx);
            let dark = crate::theme::target_mode(cx) == crate::theme::Mode::Dark;
            let now = clock_ms() as f64;
            let blinks = blinkable(size);
            let (pose, next) = super::bot_motion::live_pose(seed, now, state, mood_change(seed, size, state, now), blinks, reduced);
            paint_bot(&bot(design, size, dark, swatch, pose), bounds, window);
            match next {
                Next::Frame => crate::motion::decorative_frame_in(bounds, window, cx),
                Next::WakeMs(ms) => crate::motion::decorative_wake_in(bounds, std::time::Duration::from_secs_f64(ms / 1000.0), window, cx),
                Next::Still => {}
            }
        },
    )
    .flex_none()
    .size(u(size))
}

/// Fills a posed mark's polygons into `bounds` (the 100 unit box centred in the square), batching
/// runs of one colour into one path.
fn paint_bot(g: &BotGeom, bounds: Bounds<Pixels>, window: &mut Window) {
    let size = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
    // The square starts on a device pixel, so the hinted sides land on the grid (walk r6).
    let sf = window.scale_factor();
    let (ox, oy) = (
        ((f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - size) / 2.0) * sf).round() / sf,
        ((f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - size) / 2.0) * sf).round() / sf,
    );
    let at = |q: (f32, f32)| point(px(ox + q.0), px(oy + q.1));
    let polys = super::bot_marks::px_of(g, size);
    // Non-zero winding: the polygons of one colour overlap (a round join's capsules over its fill), and lyon's
    // default even-odd rule punched those overlaps out (hollow ears, a dotted body edge).
    let rule = || PathBuilder::fill().with_style(gpui::PathStyle::Fill(gpui::FillOptions::default().with_fill_rule(gpui::FillRule::NonZero)));
    let mut b = rule();
    let mut cur = None;
    for (poly, colour) in polys {
        if cur.is_some_and(|prev| prev != colour) {
            if let Some(colour) = cur {
                if let Ok(path) = b.build() {
                    window.paint_path(path, rgb(colour));
                }
            }
            b = rule();
        }
        cur = Some(colour);
        b.add_polygon(&poly.into_iter().map(at).collect::<Vec<_>>(), true);
    }
    if let Some(colour) = cur {
        if let Ok(path) = b.build() {
            window.paint_path(path, rgb(colour));
        }
    }
}

/// A workspace tile with its mark or letter (an `Image` tile is the caller's image, clipped by the
/// returned rounded box: add it as the child).
pub fn workspace(logo: &Logo, size: f32) -> Div {
    // A flat fill: GPUI dithers gradients, which reads as grain on a 26 px tile (owner rule).
    let fill = logo.fill().fill;
    let tile = div()
        .flex_none()
        .size(u(size))
        .rounded(u(size * TILE_RADIUS))
        .overflow_hidden()
        .bg(rgb(fill))
        .flex()
        .items_center()
        .justify_center();
    match &logo.content {
        LogoContent::Mark(spec) => {
            // The tile's own stripes, never the Pilot face (#347).
            let bars = super::spec::tile_bars(spec);
            let inner = size * TILE_MARK;
            tile.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let rest = Pose { bars: bars.clone(), eyes: [Capsule::stadium(CENTRE, 0.0, 0.0); 2] };
                        paint_pose(&rest, bounds, rgb(0xffffff), None, window);
                    },
                )
                .flex_none()
                .size(u(inner)),
            )
        }
        LogoContent::Letter(l) => tile
            .text_color(rgb(0xffffff))
            .text_size(u((size * 0.46 * 2.0).round() / 2.0))
            .line_height(u((size * 0.46).ceil()))
            .font_weight(FontWeight::SEMIBOLD)
            .child(l.clone()),
        LogoContent::Image => tile,
    }
}
