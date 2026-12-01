//! Ribbons (docs/pilot-states-plan.md slices 3 and 4): the port agrees with open-bot-avatar 0.3 on its draws and
//! curves, a working turn's band and a celebration's cage come and go on time, and every body keeps everything it draws
//! inside the motion box while they are out.

use super::body::{self, frame, view, volume, View};
use super::ribbons::*;
use super::states::State;
use std::f32::consts::TAU;

#[test]
fn the_hash_noise_matches_upstream_draw_for_draw() {
    // Reference values from open-bot-avatar 0.3 `noise` run under node.
    for (seed, n, want) in [(0u32, 0u32, 0.0f32), (0, 41, 0.787_962_9), (1, 47, 0.589_318), (12345, 450, 0.590_349_3), (u32::MAX, 500, 0.173_591), (777, 31, 0.046_173_44)] {
        let got = noise(seed, n);
        assert!((got - want).abs() < 1e-6, "noise({seed}, {n}) = {got}, upstream {want}");
    }
}

#[test]
fn the_celebration_winds_up_runs_and_lands_on_nine_whole_turns() {
    // Upstream's curve under node.
    for (t, want) in [(0.1f32, -0.185_30f32), (0.24, -0.5), (0.4, 0.488_46), (1.5, 25.215_34), (3.0, 55.393_65), (3.79, 9.0 * TAU), (5.0, 9.0 * TAU)] {
        let got = celebration(t);
        assert!((got - want).abs() < 1e-3, "celebration({t}) = {got}, upstream {want}");
    }
    // No jump where the pieces of the curve meet.
    for joint in [0.24f32, 0.54, 2.54, 3.79] {
        let (a, b) = (celebration(joint - 1e-4), celebration(joint + 1e-4));
        assert!((a - b).abs() < 0.01, "a jump at {joint}: {a} then {b}");
    }
    assert_eq!(celebration(0.0), 0.0);
}

#[test]
fn a_working_pilot_takes_a_turn_every_few_seconds_and_rests_between() {
    for seed in [0u32, 7, 99, body::ribbon_seed(0.0), body::ribbon_seed(1234.5)] {
        let turns: Vec<f32> = (0..4000).map(|k| k as f32 * 0.01).filter(|&a| work_turn(seed, a).is_some_and(|into| into < 0.01)).collect();
        assert!(turns[0] >= 1.2 && turns[0] <= 2.41, "{seed}: the first turn comes 1.2 to 2.4 s in, not {}", turns[0]);
        assert!(turns.len() >= 4, "{seed}: a turn every 7.5 s or so over 40 s, got {turns:?}");
        for w in turns.windows(2) {
            assert!((6.0 - 0.02..=9.0 + 0.02).contains(&(w[1] - w[0])), "{seed}: turns {w:?} are 6 to 9 s apart");
        }
        let out = (0..4000).filter(|&k| work_turn(seed, k as f32 * 0.01).is_some()).count() as f32 / 4000.0;
        assert!(out > 0.1 && out < 0.3, "{seed}: out a fifth of the time, not {out}");
    }
    // A turn eases in to a full circle, out at the start and drawn back in by its end.
    let (turn, presence, _) = work_pose(WORK_TURN_S - 1e-3);
    assert!((turn - TAU).abs() < 0.01 && presence < 0.01, "a turn ends round and gone: {turn} {presence}");
    assert_eq!(work_pose(0.0).1, 0.0);
    assert_eq!(work_pose(0.5).1, 1.0);
}

#[test]
fn a_done_pilot_celebrates_each_way_in_turn_and_rests_between() {
    let seed = 42;
    let mut seen = Vec::new();
    let mut last = None;
    for k in 0..3000 {
        let (now, wait) = done_cycle(seed, k as f32 * 0.01);
        match now {
            Some((since, way)) => {
                assert!(since < DONE_TURN_S && wait == 0.0);
                if last.is_none() {
                    seen.push(way);
                }
                last = Some(way);
            }
            None => {
                assert!(wait > 0.0 && wait <= DONE_CYCLE_S * 1.15 - DONE_TURN_S + 0.01, "a rest of {wait} s");
                last = None;
            }
        }
    }
    assert!(seen.len() >= 4 && seen.windows(2).all(|w| w[0] == -w[1]), "each celebration goes the other way: {seen:?}");
    // The ribbons never set off backwards on the wind-up, and are gone when the turn has settled.
    let (_, _, sweep, _) = done_pose(0.1, 1.0);
    assert_eq!(sweep, 0.0);
    assert!(done_pose(DONE_TURN_S - 1e-3, -1.0).1 < 0.01);
    assert!(done_pose(1.5, -1.0).2 < 0.0, "going the other way sweeps the other way");
}

#[test]
fn oklch_round_trips_and_knows_srgb_red() {
    let (l, c, h) = to_oklch(0xff0000);
    assert!((l - 0.627_96).abs() < 2e-3 && (c - 0.257_68).abs() < 2e-3 && (h - 29.23).abs() < 0.3, "red is oklch({l} {c} {h})");
    let (l, c, _) = to_oklch(0xffffff);
    assert!((l - 1.0).abs() < 1e-3 && c < 1e-3, "white is oklch({l} {c})");
    for rgb in [0x3b82f6u32, 0xf97316, 0x22c55e, 0x6e6e6e, 0x141414, 0xf4f4f4, 0xa855f7] {
        let (l, c, h) = to_oklch(rgb);
        let back = oklch(l, c, h);
        for s in [16, 8, 0] {
            let (a, b) = ((rgb >> s) & 0xff, (back >> s) & 0xff);
            assert!(a.abs_diff(b) <= 1, "{rgb:06x} came back {back:06x}");
        }
    }
    // Out of gamut, the chroma eases down and the colour still lands in sRGB at its lightness.
    let (l, _, h) = to_oklch(oklch(0.7, 0.4, 150.0));
    assert!((l - 0.7).abs() < 0.01 && (h - 150.0).abs() < 3.0, "a too-vivid green keeps its lightness and hue: {l} {h}");
}

#[test]
fn the_ribbons_are_steps_of_the_bodys_own_colour() {
    for ink in [0x3b82f6u32, 0xf97316, 0x22c55e, 0xe11d48] {
        let runs = palette(ink, 7);
        assert_eq!((runs.len(), runs.iter().all(|r| r.len() == 5)), (9, true), "{ink:06x}: three bands of three, five stops each");
        let (_, _, hue) = to_oklch(ink);
        for run in &runs {
            let (_, c, h) = to_oklch(run_at(run, 0.5));
            let off = ((h - hue + 540.0).rem_euclid(360.0) - 180.0).abs();
            assert!(off < 70.0 && c > 0.06, "{ink:06x}: a ribbon {:06x} keeps near the body's hue ({off} degrees off) and vivid ({c})", run_at(run, 0.5));
        }
        // Within a band, the inside lane is the lightest.
        for band in runs.chunks(3) {
            let l: Vec<f32> = band.iter().map(|r| to_oklch(r[0]).0).collect();
            assert!(l[0] >= l[1] - 1e-3 && l[1] >= l[2] - 1e-3, "{ink:06x}: a band runs light to dark from the inside: {l:?}");
        }
    }
    // A gray body gets grays with only a hint of a hue.
    for run in palette(0x6e6e6e, 3) {
        assert!(run.iter().all(|&c| to_oklch(c).1 < 0.05), "a gray body's ribbons stay gray: {run:06x?}");
    }
}

/// A round body of radius 30 about (50, 50), as the hoops' rim.
fn disc() -> Vec<Vec<(f32, f32)>> {
    vec![(0..48).map(|k| (k as f32 * TAU / 48.0).sin_cos()).map(|(s, c)| (50.0 + 30.0 * c, 50.0 + 30.0 * s)).collect()]
}

#[test]
fn a_turn_draws_one_band_and_a_celebration_a_cage_of_nine() {
    let outlines = disc();
    let rim = Rim { c: (50.0, 50.0), outlines: &outlines };
    assert!((rim.at(0.3) - 30.0).abs() < 0.2 && (rim.max() - 30.0 * 1.03).abs() < 0.3, "the rim of a disc is its radius");
    let (unit, margin) = (UNIT, RIM_MARGIN);
    assert!(pieces(&rim, 0.0, 1, 3.0, 0.0, unit, margin).is_empty(), "nothing out, nothing drawn");
    for seed in [1u32, 2, 3, 40, 500] {
        let band = pieces(&rim, 1.0, seed, 3.0, 0.0, unit, margin);
        let ribbons: std::collections::BTreeSet<usize> = band.iter().map(|p| p.ribbon).collect();
        assert!((3..=5).contains(&ribbons.len()) && ribbons.iter().all(|&r| r < 5), "{seed}: a band of 3 to 5 on one hoop: {ribbons:?}");
        let cage = pieces(&rim, 1.0, seed, 30.0, 1.0, unit, margin);
        let ribbons: std::collections::BTreeSet<usize> = cage.iter().map(|p| p.ribbon).collect();
        assert_eq!(ribbons.len(), 9, "{seed}: a cage of nine");
        // A hoop is a ring tipped out of the screen: its long axis stands off the body, its short one crosses it.
        let far = reach(rim.max(), unit, margin);
        let (near_band, near_cage) = (reach_now(&rim, seed, 0.0, unit, margin), reach_now(&rim, seed, 1.0, unit, margin));
        for (set, bound) in [(&band, near_band), (&cage, near_cage)] {
            let most = set.iter().flat_map(|p| p.pts.iter()).map(|&(x, y)| (x - 50.0).hypot(y - 50.0)).fold(0.0, f32::max);
            assert!(most <= bound + 1e-3 && bound <= far + 1e-3, "{seed}: the bound for the layout holds and is no looser than the widest: {most} {bound} {far}");
        }
        for set in [&band, &cage] {
            let d: Vec<f32> = set.iter().flat_map(|p| p.pts.iter()).map(|&(x, y)| (x - 50.0).hypot(y - 50.0)).collect();
            let most = d.iter().copied().fold(0.0, f32::max);
            assert!(most >= 30.0 + margin && most <= far + 1e-3, "{seed}: the ribbons ride off the body and inside their reach: {most} of {far}");
        }
        for p in band.iter().chain(&cage) {
            assert!(p.pts.len() >= 4 && p.along.0 <= p.along.1, "{seed}: a piece is an outline over a stretch");
        }
        assert!(band.iter().any(|p| p.front) && cage.iter().any(|p| !p.front), "{seed}: ribbons pass in front of the body and behind it");
    }
}

#[test]
fn a_turn_and_a_celebration_put_ribbons_round_every_body_and_keep_them_in_the_box() {
    let size = 48.0;
    let pad = size * 4.0 / 48.0;
    // A working turn 0.45 s in, and a celebration at full speed, on a phase whose turn has begun.
    let seed = body::ribbon_seed(0.0);
    let first = (0..400).map(|k| k as f32 * 0.01).find(|&a| work_turn(seed, a).is_some()).unwrap();
    for (id, _) in body::GALLERY {
        let v = volume(&body::gallery(id).unwrap(), size);
        for (state, t) in [(State::Working, (first + 0.45) * 1000.0), (State::Done, 1200.0), (State::Done, 2600.0)] {
            let s = frame(&v, &view(state, t, 0.0, false, None));
            assert!(!s.ribbons.is_empty(), "{id} {state:?} at {t}: ribbons out");
            let pts = s.ribbons.iter().flat_map(|p| p.pts.iter()).chain(s.layers.iter().flat_map(|l| l.0.iter().flatten()));
            for &(x, y) in pts {
                assert!(x >= -pad - 1e-3 && x <= size + pad + 1e-3 && y >= -pad - 1e-3 && y <= size + pad + 1e-3, "{id} {state:?} at {t}: ({x}, {y}) leaves the motion box");
            }
            // Reduced motion holds still: no ribbons, and the frame keeps its size.
            let held = frame(&v, &view(state, t, 0.0, true, None));
            assert!(held.ribbons.is_empty(), "{id} {state:?}: reduced motion draws no ribbons");
        }
    }
}

#[test]
fn a_body_turned_away_keeps_its_face_and_swings_its_eyes() {
    // Contract change (owner, Nov 29 2026 13:59: "a lot of the edges look rough ... something that will carry over and
    // not break on us"): a body is flat, so a celebration's turn never shows a back or drops the eyes; the outline holds
    // still and the eyes swing toward the turn. This asserted the eyes hidden and the back's sides shown.
    let v = volume(&body::gallery("rocket").unwrap(), 48.0);
    let front = frame(&v, &View::REST);
    let back = frame(&v, &View { yaw: std::f32::consts::PI - 0.3, ..View::REST });
    let side = frame(&v, &View { yaw: body::REST_YAW + 0.6, ..View::REST });
    assert!(front.eyes.iter().chain(&back.eyes).all(|e| e.2 > 0.0), "the eyes show at every turn");
    assert_eq!(front.layers, back.layers, "the outline holds still");
    assert!(front.layers.len() == 1 && front.layers[0].1, "one flat face");
    assert!(side.eyes[0].0 > front.eyes[0].0, "a turn swings the eyes its way");
    // A blend keeps the side that shows the ribbons: a celebration fading out keeps its cage and its sweep.
    let out = View { ribbons: 0.8, cage: 1.0, sweep: 20.0, ..View::REST };
    let mid = out.lerp(&View::REST, 0.5);
    assert_eq!((mid.cage, mid.sweep), (1.0, 20.0));
    assert!((mid.ribbons - 0.4).abs() < 1e-6);
}
