//! The bot marks' motion rig (lanes/design/bots index.html round 3): a 2D port of open-bot-avatar's
//! moodPose with larger amplitudes, on the kit's clock. Idle breathes, sways and blinks with seeded
//! saccades and the odd perk hop; thinking leans back with an uneven squint; working bounces and
//! scans; waiting tilts with round eyes up; happy hops with arc eyes. A state change blends over
//! [`MOOD_MS`]; an eye-shape change swaps inside a blink. Reduced motion is [`BotPose::rest`]: the
//! rest pose showing the state by eye shape alone.
//!
//! hashString, noise, blinkAt, wanderAt, pose and blendPoses are ported from open-bot-avatar
//! (MIT, Copyright (c) 2026 Dominik Scholz; notice assets/marks/bodies/LICENSE).

use std::f64::consts::{PI, TAU};

/// The five moods a bot mark plays (the state pills of index.html).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotState {
    Idle,
    Thinking,
    Working,
    Waiting,
    Happy,
}

impl BotState {
    pub const ALL: [BotState; 5] = [
        BotState::Idle,
        BotState::Thinking,
        BotState::Working,
        BotState::Waiting,
        BotState::Happy,
    ];

    /// The eye shape the state shows at rest (and under reduced motion, where it is the whole cue).
    pub fn eye(self) -> EyeShape {
        match self {
            BotState::Happy => EyeShape::Happy,
            BotState::Waiting => EyeShape::Round,
            _ => EyeShape::Pill,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BotState::Idle => "Idle",
            BotState::Thinking => "Thinking",
            BotState::Working => "Working",
            BotState::Waiting => "Waiting",
            BotState::Happy => "Happy",
        }
    }

    /// The moods that run a loop for as long as they last. Idle holds a look and blinks, waking once
    /// per move — a glance ease, a look at the sky, a blink — so a sidebar of resting Pilots draws
    /// nothing between moves; happy hops for [`HAPPY_MS`] after the change and then holds its arc
    /// eyes ([`live_pose`]).
    pub fn animates(self) -> bool {
        matches!(self, BotState::Thinking | BotState::Working | BotState::Waiting)
    }
}

/// The mood a Pilot's app `state` plays on its bot mark (bm3): searching and reading think,
/// writing works, an error waits on you, done is happy.
pub fn mood_of(state: super::states::State) -> BotState {
    use super::states::State;
    match state {
        State::Idle => BotState::Idle,
        State::Thinking | State::Searching | State::Reading => BotState::Thinking,
        State::Writing | State::Working => BotState::Working,
        State::Waiting | State::Error => BotState::Waiting,
        State::Done => BotState::Happy,
        // The states of our own show as their house state on a bot mark.
        State::Asleep | State::HandingOff => mood_of(state.house()),
    }
}

/// The drawn shape of an eye pair (index.html `P.eye`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyeShape {
    Pill,
    Round,
    Happy,
}

/// One drawn instant of the rig: the same fields the JS pose carries (`NUM` in index.html plus `eye`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotPose {
    pub yaw: f64,
    pub roll: f64,
    pub lift: f64,
    pub sx: f64,
    pub sy: f64,
    pub gx: f64,
    pub gy: f64,
    pub blink: f64,
    pub sq_l: f64,
    pub sq_r: f64,
    pub lid: f64,
    pub wig: f64,
    pub eye: EyeShape,
}

impl BotPose {
    /// The rest pose: pill eyes open, the mark upright (index.html's zeroed `P`).
    pub const REST: BotPose = BotPose {
        yaw: 0.0,
        roll: 0.0,
        lift: 0.0,
        sx: 1.0,
        sy: 1.0,
        gx: 0.0,
        gy: 0.0,
        blink: 0.0,
        sq_l: 0.0,
        sq_r: 0.0,
        lid: 0.0,
        wig: 0.0,
        eye: EyeShape::Pill,
    };

    /// The held pose of `state` under reduced motion: the rest pose, the state shown by its eye
    /// shape alone (README "Motion").
    pub fn rest(state: BotState) -> BotPose {
        BotPose {
            eye: state.eye(),
            ..Self::REST
        }
    }
}

/// The 420 ms mood blend of index.html.
pub const MOOD_MS: f64 = 420.0;

/// index.html `hashString`: FNV-1a over UTF-16 code units (JS `charCodeAt`).
pub fn bot_seed(pilot_id: &str) -> u32 {
    let mut h = 2166136261u32;
    for u in pilot_id.encode_utf16() {
        h ^= u as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// index.html `noise`: a 32-bit mix, deterministic per (seed, n). `n` truncates like JS `n|0`.
fn noise(seed: u32, n: i64) -> f64 {
    let mut h = seed ^ (n as i32 as u32).wrapping_mul(0x9e3779b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h as f64 / 4294967296.0
}

fn smooth(u: f64) -> f64 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// index.html `blinkAt`: a blink every ~4.2 s slot, seeded; about one in five doubled 340 ms on.
fn blink_at(seed: u32, t: f64) -> f64 {
    const SLOT: f64 = 4.2;
    const DUR: f64 = 0.19;
    let slot = (t / SLOT).floor() as i64;
    let mut c = 0.0f64;
    for s in [slot - 1, slot] {
        let st = s as f64 * SLOT + 0.5 + noise(seed, s * 2) * 2.9;
        let starts: &[f64] = if noise(seed, s * 2 + 1) > 0.8 {
            &[st, st + 0.34]
        } else {
            &[st]
        };
        for &b in starts {
            let u = (t - b) / DUR;
            if u > 0.0 && u < 1.0 {
                c = c.max((PI * u).sin());
            }
        }
    }
    c
}

/// The blink openness `bot_pose` plays on an idle bot at `now_ms` — 0 is eyes open (`blink_at` on
/// the pose's own clock): a still bot draws a blink live and asks frames only while one runs.
pub fn blink_at_ms(seed: u32, now_ms: f64) -> f64 {
    blink_at(seed, now_ms / 1000.0 + noise(seed, 7) * 10.0)
}

/// The next idle blink's start after `now_ms` on `seed`'s rhythm, in the same ms domain
/// `bot_pose` reads: a still bot schedules one wake for it (the slice mark's `blink_plan`).
pub fn next_blink_ms(seed: u32, now_ms: f64) -> f64 {
    const SLOT: f64 = 4.2;
    let phase = noise(seed, 7) * 10.0;
    let t = now_ms / 1000.0 + phase;
    let slot0 = (t / SLOT).floor() as i64;
    let mut at = f64::INFINITY;
    for s in slot0..slot0 + 4 {
        let st = s as f64 * SLOT + 0.5 + noise(seed, s * 2) * 2.9;
        let starts = if noise(seed, s * 2 + 1) > 0.8 { 2 } else { 1 };
        for i in 0..starts {
            let b = st + i as f64 * 0.34;
            if b > t {
                at = at.min(b);
            }
        }
    }
    (at - phase) * 1000.0
}

/// index.html `wanderAt`: gaze saccades, a target held per 1.9 s slot, eased over 160 ms.
fn wander_at(seed: u32, t: f64) -> (f64, f64) {
    const SLOT: f64 = 1.9;
    let s = (t / SLOT).floor() as i64;
    let tg = |k: i64| {
        if noise(seed, 1000 + k * 3) < 0.4 {
            (0.0, 0.0)
        } else {
            (
                (noise(seed, 1001 + k * 3) * 2.0 - 1.0) * 0.6,
                (noise(seed, 1002 + k * 3) * 2.0 - 1.0) * 0.35,
            )
        }
    };
    let (a, b) = (tg(s - 1), tg(s));
    let e = smooth((t - s as f64 * SLOT) / 0.16);
    (a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e)
}

/// The happy hop `t` seconds into it (index.html's happy branch): squash on landing, stretch in the air.
fn happy_at(t: f64) -> BotPose {
    let wave = |p: f64, o: f64| (TAU * t / p + o).sin();
    let mut p = BotPose::REST;
    let period = HOP_S;
    let ph = ((t % period) + period) % period / period;
    let air = 4.0 * ph * (1.0 - ph);
    let land = (1.0 - ph.min(1.0 - ph) / 0.12).clamp(0.0, 1.0);
    p.lift = -5.2 * air;
    p.sy = 1.0 - 0.11 * land + 0.05 * air;
    p.sx = 1.0 + 0.09 * land - 0.02 * air;
    p.roll = 5.5 * wave(period * 2.0, 0.0);
    p.yaw = 0.1 * wave(period * 2.0, 0.6);
    p.eye = EyeShape::Happy;
    p.wig = 16.0 * wave(period, 1.2);
    p
}

/// One happy hop, in seconds.
const HOP_S: f64 = 0.92;

/// How long a mark that just turned happy hops before it holds its arc eyes: two hops.
pub const HAPPY_MS: f64 = HOP_S * 2.0 * 1000.0;

/// The pose the app draws for a mood: [`bot_pose`] (the reference port, pinned to the JS) with
/// the eyes cleaned up (owner, Nov 13). Thinking narrows one eye clearly: the reference's 0.22 /
/// 0.32 squints read as idle. Working is focused, not half shut: its 0.5 lid drew the pills as
/// dots, which is waiting's eye.
pub fn mood_pose(seed: u32, t_ms: f64, state: BotState) -> BotPose {
    let mut p = bot_pose(seed, t_ms, state);
    match state {
        BotState::Thinking => {
            p.sq_l = 0.1;
            p.sq_r = (p.sq_r - 0.32) + 0.85;
        }
        BotState::Working => p.lid = 0.22,
        BotState::Idle => {
            sky_look(seed, t_ms, &mut p);
        }
        _ => {}
    }
    p
}

/// The idle look-around (A2, owner Nov 16): eight looks round and round — mostly a side glance, now
/// and then the centre (looking at you), never twice running. Each holds 1.4 to 2.8 s on its own
/// draw, then eases to the next over [`GLANCE_EASE`]; a live mark asks for frames only while it eases.
const GLANCE_EASE: f64 = 0.32;
const GLANCE_LOOKS: i64 = 8;

/// The glance stream's own noise: the schedule shares no draws with blinks, wanders or sky looks.
fn glance(seed: u32, n: i64) -> f64 {
    noise(seed ^ 0x5a17, n)
}

/// Look `i`'s hold: 1.4 to 2.8 s.
fn glance_hold(seed: u32, i: i64) -> f64 {
    1.4 + glance(seed, i * 4) * 1.4
}

/// Look `i`'s gaze: the centre on about one draw in three (never after another centre, so a rest
/// hold never runs past 4 s), else a side glance up to ±0.6 across and a little up or down.
fn glance_target(seed: u32, i: i64) -> (f64, f64) {
    let prev = (i + GLANCE_LOOKS - 1) % GLANCE_LOOKS;
    let centre = glance(seed, 1 + i * 4) < 0.3 && glance(seed, 1 + prev * 4) >= 0.3;
    if centre {
        return (0.0, 0.0);
    }
    let side = if glance(seed, 2 + i * 4) < 0.5 { -1.0 } else { 1.0 };
    (
        (0.35 + glance(seed, 3 + i * 4) * 0.25) * side,
        -0.3 + glance(seed, 4 + i * 4) * 0.45,
    )
}

/// The idle gaze at `t_ms` on the look cycle, whether it is easing to the next look, and (while it
/// holds) the ms until that ease starts.
fn glance_plan(seed: u32, t_ms: f64) -> ((f64, f64), bool, f64) {
    let t = t_ms / 1000.0 + noise(seed, 7) * 10.0;
    let cycle: f64 = (0..GLANCE_LOOKS).map(|i| glance_hold(seed, i) + GLANCE_EASE).sum();
    let mut u = t.rem_euclid(cycle);
    for i in 0..GLANCE_LOOKS {
        let hold = glance_hold(seed, i);
        if u < hold {
            return (glance_target(seed, i), false, (hold - u) * 1000.0);
        }
        u -= hold;
        if u < GLANCE_EASE {
            let (a, b) = (glance_target(seed, i), glance_target(seed, (i + 1) % GLANCE_LOOKS));
            if a == b {
                // A look that lands where the last did plays no ease: hold through it.
                u -= GLANCE_EASE;
                continue;
            }
            let k = smooth(u / GLANCE_EASE);
            return ((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k), true, 0.0);
        }
        u -= GLANCE_EASE;
    }
    (glance_target(seed, 0), false, 0.0)
}

/// Owner, Nov 16: an idle mark is not only looking at you; in about one 6.3 s slot in two that has
/// no hop, it looks up at the sky, head tipped to one side, and comes back. Returns whether the
/// look is easing (moving) and, while it holds or none runs, the ms to the next change.
fn sky_look(seed: u32, t_ms: f64, p: &mut BotPose) -> (bool, f64) {
    let (e, side, moving, wait) = sky_plan(seed, t_ms);
    if e > 0.0 {
        p.gx += (0.45 * side - p.gx) * e;
        p.gy += (SKY_GY - p.gy) * e;
        p.yaw += 0.1 * side * e;
        p.roll += -5.0 * side * e;
        p.lift -= 0.6 * e;
    }
    (moving, wait)
}

/// Slot `s`'s sky-look start on the mark clock in seconds, when that slot has one (a look ends
/// inside its own slot, so only the current slot can hold one running).
fn sky_at(seed: u32, s: i64) -> Option<f64> {
    if noise(seed, 500 + s) < 0.4 || noise(seed, 510 + s) >= SKY_ODDS {
        return None;
    }
    Some(s as f64 * SKY_SLOT + 0.8 + noise(seed, 511 + s) * 2.6)
}

/// The sky look's envelope, side and motion state while one runs at `t_ms` (`moving` is false on
/// the held middle); else `0` and the ms to the next start (`f64::INFINITY` when no look is due
/// inside the next ~400 s).
fn sky_plan(seed: u32, t_ms: f64) -> (f64, f64, bool, f64) {
    let t = t_ms / 1000.0 + noise(seed, 7) * 10.0;
    let s = (t / SKY_SLOT).floor() as i64;
    if let Some(st) = sky_at(seed, s) {
        let u = t - st;
        if (0.0..SKY_DUR).contains(&u) {
            let side = if noise(seed, 512 + s) < 0.5 { -1.0 } else { 1.0 };
            let (moving, wait) = if u < SKY_EASE || u >= SKY_EASE + SKY_HOLD {
                (true, 0.0)
            } else {
                (false, (SKY_EASE + SKY_HOLD - u) * 1000.0)
            };
            return (sky_envelope(u), side, moving, wait);
        }
    }
    let wait = (s..s + 64)
        .filter_map(|k| sky_at(seed, k))
        .find(|&st| st > t)
        .map_or(f64::INFINITY, |st| (st - t) * 1000.0);
    (0.0, 0.0, false, wait)
}

/// What a live mark asks of its view after a paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// Another frame: something is moving.
    Frame,
    /// Nothing until this many ms from now (the next blink).
    WakeMs(f64),
    /// Nothing at all.
    Still,
}

/// `state` once its mood change has played out: the three working moods loop; idle looks around —
/// holds a glance, eases to the next, blinks, and now and then looks up at the sky — asking for
/// frames only while a move runs and one wake for it (`blinks` is false on a mark too small to
/// show one, which rests and asks nothing); happy hops for [`HAPPY_MS`] from `since_ms`, eases to
/// rest over [`MOOD_MS`], then holds.
fn settled(seed: u32, now_ms: f64, state: BotState, since_ms: f64, blinks: bool) -> (BotPose, Next) {
    match state {
        BotState::Thinking | BotState::Working | BotState::Waiting => (mood_pose(seed, now_ms, state), Next::Frame),
        BotState::Idle => {
            if !blinks {
                return (BotPose::rest(state), Next::Still);
            }
            let blink = blink_at_ms(seed, now_ms);
            let (g, easing, gwait) = glance_plan(seed, now_ms);
            let mut p = BotPose { blink, gx: g.0, gy: g.1, yaw: 0.12 * g.0, ..BotPose::rest(state) };
            let (smoving, swait) = sky_look(seed, now_ms, &mut p);
            let next = if blink > 0.0 || easing || smoving {
                Next::Frame
            } else {
                Next::WakeMs((next_blink_ms(seed, now_ms) - now_ms).min(gwait).min(swait).max(1.0))
            };
            (p, next)
        }
        BotState::Happy => {
            let u = now_ms - since_ms;
            if !(0.0..HAPPY_MS + MOOD_MS).contains(&u) {
                return (BotPose::rest(state), Next::Still);
            }
            let hop = happy_at(u / 1000.0);
            let out = smooth((u - HAPPY_MS) / MOOD_MS);
            (blend_poses(&hop, &BotPose::rest(state), out), Next::Frame)
        }
    }
}

/// The pose a live mark draws at `now_ms` and what it asks for next. `change` is the mood it came
/// from and when it changed (`None`: it has shown `state` since it was first seen): inside
/// [`MOOD_MS`] of the change the old mood eases into the new one, an eye-shape swap hidden in a
/// blink. Reduced motion is the rest pose, at once, asking nothing.
pub fn live_pose(seed: u32, now_ms: f64, state: BotState, change: Option<(BotState, f64)>, blinks: bool, reduced: bool) -> (BotPose, Next) {
    if reduced {
        return (BotPose::rest(state), Next::Still);
    }
    let since = change.map_or(f64::NEG_INFINITY, |c| c.1);
    let (to, next) = settled(seed, now_ms, state, since, blinks);
    match change {
        Some((from, since)) if from != state && (0.0..MOOD_MS).contains(&(now_ms - since)) => {
            let (a, _) = settled(seed, now_ms, from, f64::NEG_INFINITY, blinks);
            (blend_poses(&a, &to, smooth((now_ms - since) / MOOD_MS)), Next::Frame)
        }
        _ => (to, next),
    }
}

/// index.html `pose(seed, time, state)`: the full-motion pose `t_ms` ms in (seed adds phase).
pub fn bot_pose(seed: u32, t_ms: f64, state: BotState) -> BotPose {
    let t = t_ms / 1000.0 + noise(seed, 7) * 10.0;
    let wave = |p: f64, o: f64| (TAU * t / p + o).sin();
    let mut p = BotPose::REST;
    match state {
        BotState::Happy => return happy_at(t),
        BotState::Thinking => {
            p.yaw = 0.12 + 0.05 * wave(7.3, 0.0);
            p.roll = -6.0 + 1.8 * wave(4.1, 0.0);
            p.lift = -1.1 * (1.0 - (TAU * t / 5.2).cos());
            p.gx = 0.55 + 0.3 * wave(5.6, 0.0);
            p.gy = -0.8;
            p.sq_l = 0.22;
            p.sq_r = 0.32 + 0.1 * wave(3.1, 0.0);
            p.blink = blink_at(seed, t * 0.7);
            p.wig = 4.0 * wave(4.1, 1.0);
        }
        BotState::Working => {
            let period = 0.62;
            let ph = ((t % period) + period) % period / period;
            let air = (PI * ph).sin();
            let land = (1.0 - ph.min(1.0 - ph) / 0.14).clamp(0.0, 1.0);
            p.lift = -2.8 * air;
            p.sy = 1.0 - 0.07 * land;
            p.sx = 1.0 + 0.05 * land;
            p.roll = 1.6 * wave(period * 2.0, 0.0);
            let step = (t / 0.55).floor();
            let e = smooth((t - step * 0.55) / 0.12);
            let side = |k: f64| if k % 2.0 == 0.0 { -0.6 } else { 0.6 };
            p.gx = side(step - 1.0) + (side(step) - side(step - 1.0)) * e;
            p.gy = 0.25;
            p.lid = 0.5;
            p.blink = blink_at(seed ^ 0x55, t * 0.8);
            p.wig = 9.0 * wave(period / 1.5, 0.0);
        }
        BotState::Waiting => {
            p.eye = EyeShape::Round;
            p.roll = 6.0 + 1.5 * wave(3.6, 0.0);
            p.lift = -0.8 * (1.0 - (TAU * t / 4.6).cos());
            p.gx = -0.35 + 0.1 * wave(5.0, 0.0);
            p.gy = -0.55;
            p.blink = blink_at(seed, t);
            p.wig = 3.0 * wave(3.6, 0.5);
        }
        BotState::Idle => {
            p.yaw = 0.07 * wave(6.1, 0.0);
            p.roll = 2.4 * wave(5.3, 2.0);
            p.lift = -(1.0 - (TAU * t / 3.4).cos());
            let breath = wave(3.4, -PI / 2.0);
            p.sy = 1.0 + 0.02 * breath;
            p.sx = 1.0 - 0.014 * breath;
            p.wig = 4.0 * wave(2.6, 0.0);
            p.blink = blink_at(seed, t);
            let (gx, gy) = wander_at(seed, t);
            p.gx = gx * 1.25;
            p.gy = gy * 1.25;
            // perk: a seeded small hop with a glance, about one slot in three
            const SL: f64 = 6.3;
            let s = (t / SL).floor() as i64;
            if noise(seed, 500 + s) < 0.4 {
                let st = s as f64 * SL + 0.6 + noise(seed, 501 + s) * 4.2;
                let u = (t - st) / 0.5;
                if u > 0.0 && u < 1.0 {
                    let air = 4.0 * u * (1.0 - u);
                    let land = (1.0 - u.min(1.0 - u) / 0.15).clamp(0.0, 1.0);
                    p.lift -= 4.0 * air;
                    p.sy -= 0.08 * land;
                    p.sx += 0.06 * land;
                    p.wig += 12.0 * (TAU * u).sin();
                    p.gx = if noise(seed, 502 + s) < 0.5 {
                        -0.7
                    } else {
                        0.7
                    };
                    p.gy = -0.2;
                }
            }
        }
    }
    p
}

/// The idle sky look: about one quiet slot in two, the gaze high (-0.95), held [`SKY_HOLD`] s between 0.45 s eases.
pub const SKY_ODDS: f64 = 0.5;
pub const SKY_GY: f64 = -0.95;
pub const SKY_HOLD: f64 = 1.4;
const SKY_EASE: f64 = 0.45;
const SKY_SLOT: f64 = 6.3;
const SKY_DUR: f64 = 2.0 * SKY_EASE + SKY_HOLD;

/// 0 outside the look, eased up to 1, held, eased back to 0; `u` is seconds since the look started.
pub fn sky_envelope(u: f64) -> f64 {
    if u <= 0.0 || u >= 2.0 * SKY_EASE + SKY_HOLD {
        0.0
    } else if u < SKY_EASE {
        smooth(u / SKY_EASE)
    } else if u < SKY_EASE + SKY_HOLD {
        1.0
    } else {
        smooth((2.0 * SKY_EASE + SKY_HOLD - u) / SKY_EASE)
    }
}

/// index.html `blendPoses`: numbers ease; an eye-shape change swaps halfway, inside a blink.
pub fn blend_poses(a: &BotPose, b: &BotPose, k: f64) -> BotPose {
    let k = k.clamp(0.0, 1.0);
    let mut p = BotPose { eye: b.eye, ..*b };
    p.yaw = a.yaw + (b.yaw - a.yaw) * k;
    p.roll = a.roll + (b.roll - a.roll) * k;
    p.lift = a.lift + (b.lift - a.lift) * k;
    p.sx = a.sx + (b.sx - a.sx) * k;
    p.sy = a.sy + (b.sy - a.sy) * k;
    p.gx = a.gx + (b.gx - a.gx) * k;
    p.gy = a.gy + (b.gy - a.gy) * k;
    p.blink = a.blink + (b.blink - a.blink) * k;
    p.sq_l = a.sq_l + (b.sq_l - a.sq_l) * k;
    p.sq_r = a.sq_r + (b.sq_r - a.sq_r) * k;
    p.lid = a.lid + (b.lid - a.lid) * k;
    p.wig = a.wig + (b.wig - a.wig) * k;
    if a.eye != b.eye {
        p.eye = if k < 0.5 { a.eye } else { b.eye };
        p.blink = p.blink.max(1.0 - (2.0 * k - 1.0).abs());
    }
    p
}

/// index.html `poseAt`: `to`'s pose, or `from` blended into it while inside the mood window.
pub fn bot_pose_blended(
    seed: u32,
    from: BotState,
    to: BotState,
    since_ms: f64,
    t_ms: f64,
) -> BotPose {
    let b = bot_pose(seed, t_ms, to);
    let k = (t_ms - since_ms) / MOOD_MS;
    if k >= 1.0 {
        return b;
    }
    blend_poses(&bot_pose(seed, t_ms, from), &b, smooth(k))
}
