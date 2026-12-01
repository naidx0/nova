//! bm3's Pilot pair allocation (lanes/design/bots/README.md "Allocation"): a workspace hands out
//! the 9 designs x 8 swatches = 72 (design, swatch) pairs, the least-used first so pilots look
//! varied, the newest neighbour's swatch never repeated while another remains; the pair rides the
//! persisted mark's seed.

use super::bot_alloc::{allocate_bot, pair_of, seed_of, BOT_PAIRS};
use super::bot_marks::BotDesign;
use super::spec::MarkSpec;
use std::collections::HashSet;

/// The hires a workspace makes in order: each `allocate_bot` sees the pairs taken before it and the
/// newest neighbour's swatch.
fn hires(n: usize) -> Vec<(BotDesign, usize)> {
    let mut taken = Vec::new();
    for _ in 0..n {
        let p = allocate_bot(&taken, taken.last().map(|(_, s)| *s));
        taken.push(p);
    }
    taken
}

#[test]
fn every_pair_is_given_once_before_any_repeats() {
    let all = hires(BOT_PAIRS);
    let set: HashSet<_> = all.iter().collect();
    assert_eq!(all.len(), BOT_PAIRS);
    assert_eq!(set.len(), BOT_PAIRS, "72 pilots draw 72 distinct pairs");
}

#[test]
fn neighbours_never_share_a_swatch() {
    let all = hires(200);
    for (a, b) in all.iter().zip(&all[1..]) {
        assert_ne!(a.1, b.1, "{a:?} and its neighbour {b:?} share a swatch");
    }
}

#[test]
fn allocation_is_deterministic() {
    let taken = hires(37);
    let prev = taken.last().map(|(_, s)| *s);
    for _ in 0..10 {
        assert_eq!(allocate_bot(&taken, prev), allocate_bot(&taken, prev));
        assert_eq!(allocate_bot(&taken, None), allocate_bot(&taken, None));
    }
    assert_eq!(
        hires(BOT_PAIRS),
        hires(BOT_PAIRS),
        "the same workspace gets the same pilots"
    );
}

#[test]
fn the_first_pilots_each_wear_a_different_design() {
    let designs: HashSet<_> = hires(BotDesign::ALL.len()).into_iter().map(|(d, _)| d).collect();
    assert_eq!(
        designs.len(),
        BotDesign::ALL.len(),
        "the first nine pilots wear nine designs"
    );
}

/// A pair persists as a seed the way the mark always did (`seed_of`/`pair_of`): the local
/// `marks.<slug>` string and the profile's family-lines-angle-seed both read it back.
#[test]
fn a_marks_seed_carries_its_pair() {
    for d in BotDesign::ALL {
        for s in 0..8 {
            assert_eq!(
                pair_of(&MarkSpec::from_seed(seed_of(d, s))),
                (d, s),
                "{d:?} in swatch {s}"
            );
        }
    }
    let m = MarkSpec::from_seed(0x5e5e_a2c4);
    let reloaded = MarkSpec::from_stored(&m.stored()).expect("the stored string parses back");
    assert_eq!(pair_of(&reloaded), pair_of(&m));
    let profile = MarkSpec::new(m.family, m.lines, m.angle, m.seed);
    assert_eq!(
        pair_of(&profile),
        pair_of(&m),
        "the profile's fields carry the same pair"
    );
}

#[test]
fn shuffle_never_lands_on_a_taken_pair() {
    use super::bot_alloc::next_free_design;
    let taken = [(BotDesign::Fox, 2), (BotDesign::Owl, 2), (BotDesign::Bell, 2)];
    for from in BotDesign::ALL {
        let d = next_free_design(from, BotDesign::Bat, 2, &taken);
        assert!(!taken.contains(&(d, 2)), "{d:?} with swatch 2 is another pilot's");
        assert_ne!(d, BotDesign::Bat, "a shuffle changes the design");
    }
    assert_eq!(next_free_design(BotDesign::Fox, BotDesign::Bat, 5, &taken), BotDesign::Fox, "a free candidate is kept");
}

#[test]
fn the_editor_spec_never_overwrites_the_allocated_pair() {
    use crate::marks::MarkSpec;
    let picked = MarkSpec::from_seed(seed_of(BotDesign::Bell, 0));
    let stored = MarkSpec { seed: seed_of(BotDesign::Fox, 3), colour: Some(super::bot_alloc::PILOT_COLOURS[3]), ..picked };
    let kept = super::bot_alloc::hired_mark(&stored, &picked);
    assert_eq!(pair_of(&kept), (BotDesign::Fox, 3), "the store's pair is what the page shows and saves");
    assert_eq!(kept.colour, stored.colour);
}

/// Owner, Nov 28 walk (06): "There's not enough colours to choose from." A Pilot may now wear any of the 18 offered
/// colours, kept beside the seed. Migration: a mark stored before (a seed and no colour) reads the colour it always
/// did, the pair's swatch, and its design is untouched; a stored colour wins.
#[test]
fn an_old_seed_keeps_its_colour_and_a_stored_colour_wins() {
    use super::bot_alloc::{stored_colour, PILOT_COLOURS};
    for seed in [seed_of(BotDesign::Fox, 3) as u32, 7, 0x5e5e_a2c4, u32::MAX] {
        let spec = MarkSpec::from_seed(seed as u64);
        let before = PILOT_COLOURS[pair_of(&spec).1];
        assert_eq!(stored_colour(seed, None), before, "seed {seed:#x}: the colour it had before");
        assert_eq!(stored_colour(seed, Some(14)), 14, "seed {seed:#x}: a stored colour wins");
    }
    // Contract change (owner, Nov 29 2026 17:13: "If we have 12, it should be six and six"; was at least sixteen):
    // twelve, see `the_offered_colours_are_twelve_distinct_hues_and_a_dropped_one_wears_its_nearest`.
    for c in super::bot_alloc::OFFERED_COLOURS {
        assert!(!matches!(super::palette::swatch(c).name, "blue" | "red"), "blue and red stay out (MARKS.md)");
    }
}

/// A colour's OKLCH lightness, chroma and hue (degrees), from 0xRRGGBB.
fn oklch(v: u32) -> (f32, f32, f32) {
    let lin = |s: u32| {
        let c = (v >> s & 0xff) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(16), lin(8), lin(0));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let (ll, a, bb) = (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s);
    (ll, a.hypot(bb), bb.atan2(a).to_degrees().rem_euclid(360.0))
}

/// Where a swatch sits on the picker's wheel: its hue (the circular mean of its two inks) turned so the wheel opens at
/// coral and closes on the pinks, and its lightness on light ground.
fn on_wheel(c: usize) -> (f32, f32) {
    let sw = super::palette::swatch(c);
    let (l, _, h1) = oklch(sw.ink_light);
    let (_, _, h2) = oklch(sw.ink_dark);
    let (x, y) = (h1.to_radians().cos() + h2.to_radians().cos(), h1.to_radians().sin() + h2.to_radians().sin());
    ((y.atan2(x).to_degrees() - WHEEL_START).rem_euclid(360.0), l)
}

const WHEEL_START: f32 = 20.0;
/// Two hues this close are one hue: lighter first.
const SAME_HUE: f32 = 8.0;

/// What is out of order on the wheel in `order`: hue rising, lighter first within a hue. Contract change (Pilot shapes
/// r3: no grey on offer; was graphite first).
fn off_wheel(order: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    for w in order.windows(2) {
        let ((h0, l0), (h1, l1)) = (on_wheel(w[0]), on_wheel(w[1]));
        let same = (h1 - h0).abs() < SAME_HUE;
        if (same && l1 > l0 + 0.01) || (!same && h1 < h0) {
            out.push(format!("{} ({h0:.0}, {l0:.2}) before {} ({h1:.0}, {l1:.2})", super::palette::swatch(w[0]).name, super::palette::swatch(w[1]).name));
        }
    }
    out
}

/// Owner, Nov 29 2026 16:22 (walk r6, 07, the colour picker): "align stuff, pink colour should be with other pink
/// colours". The offered colours run as a hue wheel: the neutral first, then coral round to the pinks, a lighter one
/// first where two share a hue. The planted control is the old order (by row: the muted eight, then the vivid ten).
#[test]
fn the_offered_colours_run_round_the_hue_wheel() {
    let bad = off_wheel(&super::bot_alloc::OFFERED_COLOURS);
    assert!(bad.is_empty(), "{} out of order: {bad:?}", bad.len());
    assert!(!off_wheel(&[0, 1, 2, 3, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19]).is_empty(), "control: by row is not by hue");
    let pinks: Vec<usize> = super::bot_alloc::OFFERED_COLOURS.iter().enumerate().filter(|(_, c)| matches!(super::palette::swatch(**c).name, "bright-fuchsia" | "bright-pink")).map(|(i, _)| i).collect();
    assert_eq!(pinks.len(), 2, "both pinks are offered");
    assert!(pinks.windows(2).all(|w| w[1] == w[0] + 1), "the pinks stand together: {pinks:?}");
}

/// Two swatches' nearest distance in OKLab across the two grounds (light inks, dark inks).
fn apart(a: usize, b: usize) -> f32 {
    let lab = |v: u32| {
        let (l, c, h) = oklch(v);
        (l, c * h.to_radians().cos(), c * h.to_radians().sin())
    };
    let d = |x: u32, y: u32| {
        let (p, q) = (lab(x), lab(y));
        ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt()
    };
    let (sa, sb) = (super::palette::swatch(a), super::palette::swatch(b));
    d(sa.ink_light, sb.ink_light).min(d(sa.ink_dark, sb.ink_dark))
}

/// The pairs of `order` closer than any two offered colours may be: a difference of 0.075 in OKLab, side by side.
/// Contract change (Pilot shapes r3; was 0.05): the cyan beside the sky and the indigo beside the violet read as one.
fn too_close(order: &[usize]) -> Vec<(&'static str, &'static str)> {
    const APART: f32 = 0.075;
    let mut out = Vec::new();
    for (i, &a) in order.iter().enumerate() {
        for &b in &order[i + 1..] {
            if apart(a, b) < APART {
                out.push((super::palette::swatch(a).name, super::palette::swatch(b).name));
            }
        }
    }
    out
}

/// Owner, Nov 29 2026 17:13 (walk r6, the colour picker): "purples, pinks, greens need to be layered together... there
/// shouldn't be one long section and then four under. If we have 12, it should be six and six." Twelve colours, each
/// clearly apart from every other on both grounds (the planted control is the eighteen they replace, two teals and two
/// violets among them). Every colour index wears the offered colour nearest in hue, so a Pilot saved in a dropped
/// colour keeps its family, and the eight swatches a seed names still draw eight different colours.
#[test]
fn the_offered_colours_are_twelve_distinct_hues_and_a_dropped_one_wears_its_nearest() {
    use super::bot_alloc::{wearing, OFFERED_COLOURS, WEARS};
    assert_eq!(OFFERED_COLOURS.len(), 12, "six and six");
    assert!(too_close(&OFFERED_COLOURS).is_empty(), "too close: {:?}", too_close(&OFFERED_COLOURS));
    assert!(!too_close(&[0, 3, 12, 7, 14, 17, 1, 10, 5, 13, 9, 18, 2, 11, 16, 19, 6, 15]).is_empty(), "control: the eighteen");
    // The r3 sheet's cyan (the vivid cyan's bright ink) beside the sky, and its violet beside the indigo.
    let (sky, indigo) = (super::palette::BRIGHT_AT + 7, super::palette::BRIGHT_AT + 8);
    assert!(!too_close(&[18, sky]).is_empty() && !too_close(&[11, indigo]).is_empty(), "control: r3's cyan and sky, violet and indigo");

    let gap = |a: usize, b: usize| {
        let d = (on_wheel(a).0 - on_wheel(b).0).abs();
        d.min(360.0 - d)
    };
    let name = |i: usize| super::palette::swatch(i).name;
    for c in 0..super::palette::ALL {
        // Contract change (Pilot shapes r3: no grey on offer): graphite, with no hue to go by, wears whichever offered
        // colour keeps the eight seed swatches apart (checked below).
        let grey = oklch(super::palette::swatch(c).ink_light).1 < 0.02;
        let want = if OFFERED_COLOURS.contains(&c) {
            c
        } else if grey {
            WEARS[c]
        } else {
            *OFFERED_COLOURS.iter().min_by(|a, b| gap(c, **a).total_cmp(&gap(c, **b))).unwrap()
        };
        assert!(OFFERED_COLOURS.contains(&WEARS[c]), "{} wears an offered colour", name(c));
        assert_eq!(WEARS[c], want, "{} wears {}, not {}", name(c), name(want), name(WEARS[c]));
        if !matches!(name(c), "blue" | "red") {
            let spec = MarkSpec::from_seed(seed_of(BotDesign::Fox, 2)).colour(c);
            assert_eq!(wearing(&spec), want, "a Pilot saved in {} draws {}", name(c), name(want));
        }
    }
    let seeded: HashSet<usize> = (0..8).map(|s| wearing(&MarkSpec::from_seed(seed_of(BotDesign::Bat, s)))).collect();
    assert_eq!(seeded.len(), 8, "the eight seed swatches draw eight colours: {seeded:?}");
    assert!(seeded.iter().all(|c| OFFERED_COLOURS.contains(c)), "and each is offered: {seeded:?}");
}

/// Pilot shapes r3 (no grey, no dark teal, no browns): every offered colour is one bright value in both themes, light and
/// clear (OKLCH lightness 0.65 or more, chroma 0.1 or more, no grey), and a shape's dark eyes hold 3:1 or more on it on
/// every light and dark ground. The planted controls: r2's twelve (graphite, the rust orange, the dark teal), and the
/// house's light eye tint on the yellow.
#[test]
fn the_offered_colours_are_bright_in_both_themes_under_dark_eyes() {
    use super::palette::{contrast, shape_eye, swatch, DARK_SURFACES, LIGHT_SURFACES};
    let dull = |order: &[usize]| -> Vec<&'static str> {
        order
            .iter()
            .map(|c| swatch(*c))
            .filter(|s| [s.ink_light, s.ink_dark].iter().any(|v| oklch(*v).0 < 0.65 || oklch(*v).1 < 0.1) || s.ink_light != s.ink_dark)
            .map(|s| s.name)
            .collect()
    };
    assert!(dull(&super::bot_alloc::OFFERED_COLOURS).is_empty(), "dull or two-valued: {:?}", dull(&super::bot_alloc::OFFERED_COLOURS));
    assert!(dull(&[0, 3, 12, 14, 17, 10, 5, 18, 2, 16, 19, 15]).len() >= 10, "control: r2's twelve are caught");
    for c in super::bot_alloc::OFFERED_COLOURS {
        let s = swatch(c);
        for ground in LIGHT_SURFACES.into_iter().chain(DARK_SURFACES) {
            let fill = if ground == LIGHT_SURFACES[0] { s.ink_light } else { s.ink_dark };
            let eye = shape_eye(ground);
            assert!(contrast(eye, fill) >= 3.0, "{} on {ground:06x}: eyes {eye:06x} at {:.2}:1", s.name, contrast(eye, fill));
        }
    }
    let yellow = swatch(super::palette::BRIGHT_AT + 2);
    assert!(contrast(super::palette::eye(yellow.ink_light, 0xffffff), yellow.ink_light) < 3.0, "control: the light eye tint fades on the yellow");
}

/// A shape's badge sits on a disc of the ground it is drawn on (its dark eyes the ground too, on a dark one): never a
/// white bite on the dark theme. Its marks are the ink on a dark ground and the dark eye colour on a light one, 3:1 or
/// more on the disc. The planted control: a white disc on the dark ground.
#[test]
fn a_shapes_badge_disc_is_its_ground_in_both_themes() {
    use super::palette::{contrast, shape_paint, swatch, DARK_SURFACES, LIGHT_SURFACES};
    let ok = |p: super::palette::ShapePaint, ground: u32| p.ground == ground && contrast(p.mark, ground) >= 3.0;
    for c in super::bot_alloc::OFFERED_COLOURS {
        let s = swatch(c);
        for ground in DARK_SURFACES {
            let p = shape_paint(s.ink_dark, ground);
            assert!(ok(p, ground) && p.eye == ground, "{} on {ground:06x}: {p:?}", s.name);
        }
        for ground in LIGHT_SURFACES {
            assert!(ok(shape_paint(s.ink_light, ground), ground), "{} on {ground:06x}", s.name);
        }
    }
    let dark = DARK_SURFACES[0];
    assert!(!ok(super::palette::ShapePaint { ground: 0xffffff, ..shape_paint(swatch(super::palette::BRIGHT_AT).ink_dark, dark) }, dark), "control: a white bite");
}
