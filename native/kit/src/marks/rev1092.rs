//! Reviewer tests for PR 1092 (#1041), written from the done-when before reading the builder's tests.

use super::geom::{p, Capsule};
use super::spec::{self, allocate, known, look_index, presets, team, MarkSpec, CENTRE, LINES_REACH, LOOKS};
use super::squint;
use super::states::{pose, State};
use super::svg::mark_file;

const OLD_SHAPES: [&str; 9] = ["bare", "circle", "squircle", "hex", "shield", "drop", "pill", "Hex", "PILL"];

#[test]
fn rev_every_old_shape_name_loads_in_both_stored_forms_and_draws_the_unshaped_mark() {
    for name in OLD_SHAPES {
        for (base, with) in [
            ("lines,3,-45,7,2".to_string(), format!("lines,3,-45,7,2,{name}")),
            ("lines,3,-45,7,2,taper,regular".to_string(), format!("lines,3,-45,7,2,taper,regular,{name}")),
            ("hexagon,4,30,123456789012,5".to_string(), format!("hexagon,4,30,123456789012,5, {name} ")),
        ] {
            let m = MarkSpec::from_stored(&with).unwrap_or_else(|| panic!("{with:?} must still load"));
            let plain = MarkSpec::from_stored(&base).unwrap();
            assert_eq!(m, plain, "{with:?}: the shape name changes nothing but is dropped");
            assert_eq!(m.rig(), plain.rig(), "{with:?}: same drawing as without the name");
            assert_eq!(m.stored(), base, "{with:?}: re-saved without the shape");
            assert_eq!(MarkSpec::from_stored(&m.stored()), Some(m), "{with:?}: round trip");
        }
    }
}

#[test]
fn rev_unknown_or_malformed_tails_still_fail_closed() {
    for bad in [
        "lines,3,-45,7,2,blob",
        "lines,3,-45,7,2,taper,regular,blob",
        "lines,3,-45,7,2,taper",
        "lines,3,-45,7,2,hex,x,y",
        "lines,3,-45,7,2,taper,regular,hex,extra",
        "",
    ] {
        assert_eq!(MarkSpec::from_stored(bad), None, "{bad:?}");
    }
}

/// Every drawn capsule of a pose: a pilot is bars and two eyes, nothing else.
fn ink_paths(svg: &str) -> usize {
    svg.matches("<path").count()
}

#[test]
fn rev_no_seed_emits_enclosure_geometry() {
    let mut specs: Vec<MarkSpec> = (0..600u64).map(|s| MarkSpec::from_seed(s.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect();
    specs.extend(presets().map(|p| p.spec));
    for id in spec::KNOWN.map(|k| k.0) {
        specs.push(known(id, MarkSpec::from_seed(3)));
    }
    for m in specs {
        let r = m.rig();
        let reach = r.bars.iter().chain(r.eyes.pair.iter()).map(|c| c.reach(CENTRE)).fold(0.0, f32::max);
        assert!(reach <= LINES_REACH + 1e-3, "seed {} reaches {reach}", m.seed);
        let pz = pose(&r, State::Idle, 0.0, true);
        let svg = mark_file(&pz, "t", 0x123456, "c", true);
        assert_eq!(ink_paths(&svg), r.bars.len() + 2, "seed {}: only slices and two eye holes: {svg}", m.seed);
        assert!(!svg.contains("<polygon") && !svg.contains("<circle") && !svg.contains("<rect width=\"48\""), "no plate: {svg}");
        assert!((2..=4).contains(&r.bars.len()), "seed {}: {} slices", m.seed, r.bars.len());
        assert!(r.eyes.contained, "seed {} look {}: eyes inside the face slice", m.seed, look_index(&m));
    }
}

#[test]
fn rev_design_assignment_is_deterministic() {
    for s in [0u64, 1, 11, 12, 0x5e5e_a2c4, u64::MAX, 1 << 40] {
        assert_eq!(MarkSpec::from_seed(s).rig(), MarkSpec::from_seed(s).rig());
        assert_eq!(look_index(&MarkSpec::from_seed(s)), (s % 12) as usize);
        assert_eq!(allocate(&[], s), allocate(&[], s));
        let taken: Vec<MarkSpec> = presets().iter().map(|p| p.spec).collect();
        assert_eq!(team(5, s, &taken), team(5, s, &taken));
    }
}

fn geometry(m: &MarkSpec) -> Vec<Capsule> {
    let r = m.rig();
    r.bars.iter().chain(r.eyes.pair.iter()).copied().collect()
}

#[test]
fn rev_every_built_in_pilot_has_its_own_shape_not_just_colour() {
    let mut built: Vec<(String, MarkSpec)> = presets().iter().map(|p| (p.id.to_string(), p.spec)).collect();
    for (id, ..) in spec::KNOWN.iter().filter(|k| k.0.starts_with("agent:")) {
        // An agent's mark as icons::pilot draws it, from any seed.
        built.push((id.to_string(), known(id, MarkSpec::from_seed(0))));
    }
    assert_eq!(built.len(), 11);
    for i in 0..built.len() {
        for j in i + 1..built.len() {
            let (a, b) = (&built[i], &built[j]);
            assert_ne!(look_index(&a.1), look_index(&b.1), "{} and {} share a design", a.0, b.0);
            assert_ne!(geometry(&a.1), geometry(&b.1), "{} and {} draw the same geometry", a.0, b.0);
            let (ma, mb) = (squint::resting(&a.1, 24), squint::resting(&b.1, 24));
            assert!(squint::iou(&ma, &mb) < 0.95, "{} and {} read alike at 24 px: iou {}", a.0, b.0, squint::iou(&ma, &mb));
        }
    }
    // An agent keeps its design whatever seed the caller passes.
    for (id, ..) in spec::KNOWN.iter().filter(|k| k.0.starts_with("agent:")) {
        let a = look_index(&known(id, MarkSpec::from_seed(0)));
        for s in 1..30 {
            assert_eq!(look_index(&known(id, MarkSpec::from_seed(s))), a, "{id}");
        }
    }
}

#[test]
#[allow(clippy::needless_range_loop)] // pairwise i<j comparison reads clearer with indices
fn rev_all_twelve_designs_differ_in_shape() {
    for i in 0..LOOKS.len() {
        for j in i + 1..LOOKS.len() {
            let (a, b) = (MarkSpec::from_seed(i as u64).colour(0), MarkSpec::from_seed(j as u64).colour(0));
            let iou = squint::iou(&squint::resting(&a, 24), &squint::resting(&b, 24));
            assert!(iou < 0.95, "{} vs {}: iou {iou}", LOOKS[i].name, LOOKS[j].name);
        }
    }
}

#[test]
fn rev_new_pilots_get_distinct_designs_from_the_team() {
    let base: Vec<MarkSpec> = presets().iter().map(|p| p.spec).collect();
    for seed in 0..40u64 {
        let new = team(4, seed, &base);
        let looks: std::collections::HashSet<usize> = base.iter().chain(new.iter()).map(look_index).collect();
        assert_eq!(looks.len(), 8, "seed {seed}: 4 presets + 4 new pilots, 8 designs: {:?}", new.iter().map(look_index).collect::<Vec<_>>());
    }
}

/// The approved brand face, from the master's numbers: chords of a radius-110 circle at -76, 0, 76,
/// 52/76/52 thick, at -45 degrees, scaled into the 48 box at reach 21.5.
#[test]
fn rev_design_zero_is_the_approved_brand_face() {
    let k = 21.5 / 110.0;
    let rot = |x: f32, y: f32| {
        let (s, c) = (-45f32).to_radians().sin_cos();
        p(x * c - y * s, x * s + y * c)
    };
    let want: Vec<Capsule> = [(-76.0f32, 52.0f32), (0.0, 76.0), (76.0, 52.0)]
        .iter()
        .map(|&(yc, t)| {
            let h = (110f32 * 110.0 - yc * yc).sqrt() - t / 2.0;
            Capsule::new(CENTRE.add(rot(-h, yc).mul(k)), CENTRE.add(rot(h, yc).mul(k)), t * k / 2.0)
        })
        .collect();
    for m in [MarkSpec::from_seed(0), MarkSpec::from_seed(12), presets()[0].spec] {
        let r = m.rig();
        assert_eq!(look_index(&m), 0);
        assert_eq!(r.face, 1);
        for (a, b) in r.bars.iter().zip(&want) {
            assert!(a.a.sub(b.a).len() < 1e-3 && a.b.sub(b.b).len() < 1e-3 && (a.r - b.r).abs() < 1e-4, "{a:?} vs {b:?}");
        }
        assert_eq!(r.bars.len(), 3);
    }
}

/// The core keeps a 32-bit seed (`Ui::set_mark` masks it, `real::mark_json` too): the design a
/// person sees in the editor must be the design that is saved.
#[test]
fn rev_the_design_survives_the_32_bit_seed_the_core_keeps() {
    let taken: Vec<MarkSpec> = presets().iter().map(|p| p.spec).collect();
    let mut changed = Vec::new();
    for s in 0..60u64 {
        // What Shuffle and the Look card's three alternatives draw.
        let m = allocate(&taken, s);
        let saved = MarkSpec { seed: m.seed & 0xffff_ffff, ..m };
        if look_index(&m) != look_index(&saved) {
            changed.push((m.seed, LOOKS[look_index(&m)].name, LOOKS[look_index(&saved)].name));
        }
    }
    assert!(changed.is_empty(), "{} of 60 shuffled marks change design when saved: {:?}", changed.len(), &changed[..changed.len().min(5)]);
}
