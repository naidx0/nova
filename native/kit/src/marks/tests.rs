//! The shared Pilot face (#347, extending the shared drawing of #235): every spec builds the same
//! rig grammar, the approved mark of docs/brand/pilot, and the motion rules of #271 animate it. A
//! bare design of the roster and colour keep marks apart (#1041); stored shape fields still parse.

use super::avatar::{initials, logo_mark, Avatar, Logo};
use super::geom::{p, Capsule, P};
use super::palette::{contrast, DARK_SURFACES, LIGHT_SURFACES, PALETTE};
use super::spec::*;
use super::states::*;

/// A spread of specs: the named presets, seeds, workspace logo marks and stored legacy shapes of
/// every family, line count and angle. Whatever the stored fields say, the drawing is one face.
fn all_specs() -> Vec<MarkSpec> {
    let mut out: Vec<MarkSpec> = Vec::new();
    for f in Family::ALL {
        for n in 2..=8u8 {
            for a in [-60.0f32, -45.0, 0.0, 30.0, 90.0] {
                out.push(MarkSpec::new(f, n, a, (n as u64) << 8 | (a as i64 + 90) as u64));
            }
        }
    }
    out.extend((0..600u64).map(|s| MarkSpec::from_seed(s.wrapping_mul(0x9e37_79b9))));
    out.extend((0..200u64).map(logo_mark));
    out.extend(presets().iter().map(|p| p.spec));
    out
}

fn rest(r: &Rig) -> Pose {
    Pose { bars: r.bars.clone(), eyes: r.eyes.rest() }
}

/// #347: the approved mark is look 0 of the #461 roster. Three pill slices at -45 degrees
/// inscribed in a circle (thicknesses 52, 76, 52 at pitch 76 of the 220 unit master, as the light
/// favicon.svg draws it), the middle slice the longest and carrying two unequal tilted eyes off
/// the centre. Every spec draws its own look's face; the roster holds at least 12 distinct ones.
#[test]
fn the_face_is_the_approved_mark() {
    let r = MarkSpec::from_seed(0).rig(); // seed % LOOKS.len() == 0: the Base look, the #347 face
    assert_eq!(r.bars.len(), 3);
    let k = r.thickness / 76.0;
    for (b, t) in r.bars.iter().zip([52.0, 76.0, 52.0]) {
        let u = b.axis();
        assert!(u.x.abs() > 0.68 && u.x.abs() < 0.74 && u.y.abs() > 0.68 && u.y.abs() < 0.74, "a slice not at -45 degrees: {u:?}");
        assert!((b.thickness() - t * k).abs() < 0.01, "slice thickness {}", b.thickness());
    }
    assert_eq!(r.face, 1, "the middle slice is the face");
    assert!(r.bars[1].length() > r.bars[0].length() + 8.0, "the middle slice is the longest");
    assert!(r.bars[0].centre().y < r.bars[2].centre().y, "slices stack upper-left to lower-right");
    // The approved eyes: the near eye bigger, the pair tilted, inside the middle slice, off centre.
    assert!(r.eyes.contained && !r.eyes.split);
    let [a, b] = r.eyes.rest();
    assert!(r.bars[1].contains(&a, 0.0) && r.bars[1].contains(&b, 0.0), "an eye leaves the middle slice");
    assert!(a.length() > b.length() + 1.0, "the near eye is bigger than the far one");
    for e in [&a, &b] {
        let u = e.axis();
        assert!(u.y.abs() > 0.8 && u.x.abs() > 0.2, "an eye is not tilted off vertical: {u:?}");
        assert!(e.length() > 8.0, "the eyes are the brand's tall pills");
    }
    let c = a.centre().lerp(b.centre(), 0.5);
    assert!(c.sub(CENTRE).len() > 1.0, "the eyes sit at the geometric centre");
    assert_eq!(c, r.eyes.centre);
    // The ink fills the box like the old marks did (46 units of ink).
    let reach = r.bars.iter().map(|b| b.reach(CENTRE)).fold(0.0, f32::max);
    assert!((22.0..=23.5).contains(&reach), "reach {reach}");
}

/// #461, #1041: the roster is at least 12 designed looks, every one a distinct bare design of the
/// #347 grammar (two to four -45 degree slices, one carrying two unequal tilted eyes inside it),
/// and every spec draws exactly its look — the same seed, the same pilot, every time.
#[test]
fn the_roster_is_twelve_distinct_designed_looks() {
    assert!(LOOKS.len() >= 12, "the roster has {} looks", LOOKS.len());
    let mut faces = Vec::new();
    for l in &LOOKS {
        let bars = pilot_bars(l);
        let eyes = pilot_eyes(l);
        assert!((2..=4).contains(&bars.len()), "{}: {} slices", l.name, bars.len());
        assert!(eyes.pair.iter().all(|e| bars[l.face].contains(e, 0.0)), "{}: an eye leaves the face slice", l.name);
        let near = eyes.pair[0].length().max(eyes.pair[1].length());
        let far = eyes.pair[0].length().min(eyes.pair[1].length());
        assert!(near > far + 0.5, "{}: the eyes are not unequal", l.name);
        faces.push((bars, eyes.pair));
    }
    for (i, a) in faces.iter().enumerate() {
        for (j, b) in faces.iter().enumerate().skip(i + 1) {
            assert_ne!(a, b, "looks {} and {} draw the same face", LOOKS[i].name, LOOKS[j].name);
        }
    }
    // Every spec draws its own look's face, and the look is stable per seed.
    for s in all_specs() {
        let l = &LOOKS[look_index(&s)];
        let r = s.rig();
        assert_eq!(r.bars, pilot_bars(l), "{s:?} does not draw its look {}", l.name);
        assert_eq!(r.eyes.rest(), pilot_eyes(l).rest(), "{s:?} draws other eyes");
        assert_eq!(r.face, l.face);
    }
}

/// #1041 (owner, walkthrough image 3: "It should always be bare"): no pilot is enclosed. A new
/// pilot of any seed, every preset and every coding agent is the bare mark: it describes as one,
/// and it saves no container. Control: the legacy container names are what a plate would write.
#[test]
fn no_pilot_is_enclosed() {
    const PLATES: [&str; 6] = ["circle", "squircle", "hex", "shield", "drop", "pill"];
    let agents = crate::icons::CODING.iter().map(|k| known(&format!("agent:{k}"), MarkSpec::from_seed(super::palette::hash(k))));
    let all: Vec<MarkSpec> = (0..48u64).map(MarkSpec::from_seed).chain(presets().iter().map(|p| p.spec)).chain(agents).collect();
    assert!(all.len() > 52);
    for m in &all {
        assert_eq!(m.describe(), "Pilot", "{m:?} is enclosed");
        let last = m.stored().rsplit(',').next().unwrap().to_string();
        assert!(!PLATES.contains(&last.as_str()), "{m:?} saves a container: {}", m.stored());
    }
}

/// #1041: a mark saved with a container (#377 wrote it last) still loads, draws the bare design of
/// its seed and saves without it; an unknown name still fails closed.
#[test]
fn old_saved_shape_values_load_and_are_ignored() {
    for name in ["circle", "squircle", "hex", "shield", "drop", "pill", "Hex"] {
        for (old, plain) in [(format!("lines,3,-45,7,2,{name}"), "lines,3,-45,7,2"), (format!("lines,3,-45,7,2,step,bold,{name}"), "lines,3,-45,7,2,step,bold")] {
            let m = MarkSpec::from_stored(&old).unwrap_or_else(|| panic!("{old} does not load"));
            let want = MarkSpec::from_stored(plain).unwrap();
            assert_eq!(m.rig().bars, want.rig().bars, "{old} draws another mark");
            assert_eq!(m.stored(), plain, "{old} keeps its container");
        }
    }
    for bad in ["lines,3,-45,7,2,blob", "lines,3,-45,7,2,taper,regular,blob", "lines,3,-45,7,2,squircle,x,y"] {
        assert!(MarkSpec::from_stored(bad).is_none(), "{bad:?} must not parse");
    }
}

/// #1041 (owner: "there's no different designs for the agents, it's just colours"): two pilots on
/// two designs are two marks at a squint, bare and colour-blind. Every pair of roster looks reads
/// apart at 24 and 26 px. Control: one look against itself is one mark.
#[test]
fn two_designs_are_two_marks_without_colour() {
    use super::squint::{iou, resting, MAX_IOU};
    let bar = MAX_IOU - 0.03;
    let n = LOOKS.len() as u64;
    let mut pairs = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            let o = [26, 24].map(|px| iou(&resting(&MarkSpec::from_seed(a), px), &resting(&MarkSpec::from_seed(b), px))).into_iter().fold(0.0, f32::max);
            pairs.push((o, format!("{}/{}", LOOKS[a as usize].name, LOOKS[b as usize].name)));
        }
    }
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
    assert!(pairs[0].0 <= bar, "two designs read as one mark (over {bar}), worst three: {:?}", &pairs[..3]);
    let one = MarkSpec::from_seed(5);
    assert!(iou(&resting(&one, 24), &resting(&one.colour(3), 24)) > bar, "the control: colour alone is one mark");
}

#[test]
fn same_seed_same_mark_bit_for_bit() {
    for s in [0u64, 1, 42, 0xdead_beef, u64::MAX] {
        let (a, b) = (MarkSpec::from_seed(s), MarkSpec::from_seed(s));
        assert_eq!(a, b);
        assert_eq!(a.rig(), b.rig(), "seed {s}");
        for st in State::ALL {
            assert_eq!(pose(&a.rig(), st, 337.0, false), pose(&b.rig(), st, 337.0, false));
        }
    }
    assert_eq!(team(12, 7, &[]), team(12, 7, &[]));
}

#[test]
fn seeds_spread_over_colour_and_phase() {
    // The face is shared; the seed still spreads the swatch and the motion's phase.
    let swatches: std::collections::HashSet<_> = (0..200u64).map(|s| MarkSpec::from_seed(s).swatch_index()).collect();
    assert_eq!(swatches.len(), PALETTE.len(), "some colours are unreachable from a seed");
    let phases: std::collections::HashSet<_> = (0..200u64).map(|s| (MarkSpec::from_seed(s).phase_ms() * 10.0) as i32).collect();
    // 200 draws over 900 bins expect about 178 uniques (the birthday bound); 150 is far below that.
    assert!(phases.len() >= 150, "the phases bunch up");
}

#[test]
fn every_mark_keeps_the_rules_at_rest() {
    let specs = all_specs();
    assert!(specs.len() > 1000);
    for s in &specs {
        let r = s.rig();
        assert!(r.thickness >= MIN_THICKNESS - 1e-4, "{s:?} thickness {}", r.thickness);
        let v = violations(&rest(&r), MIN_GAP, 0.0);
        assert!(v.is_empty(), "{:?}: {v:?}", s);
    }
}

#[test]
fn every_mark_keeps_the_rules_in_motion() {
    for s in all_specs().iter().step_by(7) {
        let r = s.rig();
        for st in State::ALL {
            for i in 0..36 {
                let t = i as f32 * 25.0;
                let v = violations(&pose(&r, st, t, false), MIN_GAP, 4.0);
                assert!(v.is_empty(), "{s:?} {st:?} at {t} ms: {v:?}");
            }
        }
    }
}

#[test]
fn stored_specs_round_trip() {
    for s in all_specs().iter().step_by(13) {
        let back = MarkSpec::from_stored(&s.stored()).unwrap_or_else(|| panic!("{} does not parse", s.stored()));
        let (a, b) = (back.rig(), s.rig());
        assert_eq!((a.bars, a.eyes, back.swatch_index()), (b.bars, b.eyes, s.swatch_index()), "{} draws another mark after a round trip", s.stored());
    }
    assert_eq!(MarkSpec::new(Family::Lines, 3, -45.0, 7).colour(2).stored(), "lines,3,-45,7,2");
    assert_eq!(presets()[0].spec.stored(), "lines,3,-45,1583260356,0,taper,regular");
    for bad in ["", "lines", "blob,3,-45,7,2", "lines,9,0,1,0", "lines,3,x,1,0", "lines,3,0,1,0,taper"] {
        assert!(MarkSpec::from_stored(bad).is_none(), "{bad:?} must not parse");
    }
    // A stored mark of any old shape reads back and draws its own look's face (#461: the seed
    // picks the look).
    for old in ["hexagon,8,0,1,0", "circle,6,90,1,0", "triangle,5,-45,2,4,taper,bold"] {
        let m = MarkSpec::from_stored(old).unwrap();
        let want = MarkSpec::new(Family::Lines, 3, -45.0, m.seed).rig();
        assert_eq!(m.rig().bars, want.bars, "{old} draws another face");
    }
}

#[test]
fn rule_check_finds_a_planted_break() {
    // Negative controls: each planted fault is reported, and the clean pose is not.
    let r = presets()[0].spec.rig();
    let clean = rest(&r);
    assert!(violations(&clean, MIN_GAP, 0.0).is_empty());
    let mut short = clean.clone();
    short.bars[0] = short.bars[0].scale_length(0.2);
    assert!(violations(&short, MIN_GAP, 0.0).iter().any(|v| v.contains("twice")));
    let mut touching = clean.clone();
    touching.bars[1] = touching.bars[0].translate(p(0.5, 0.5));
    assert!(violations(&touching, MIN_GAP, 0.0).iter().any(|v| v.contains("apart")));
    let mut outside = clean.clone();
    outside.bars[2] = outside.bars[2].translate(p(30.0, 0.0));
    assert!(violations(&outside, MIN_GAP, 0.0).iter().any(|v| v.contains("leaves")));
    let mut many = clean;
    while many.bars.len() <= 8 {
        many.bars.push(many.bars[0]);
    }
    assert!(violations(&many, MIN_GAP, 0.0).iter().any(|v| v.contains("bars")));
}

#[test]
fn smallest_size_still_draws_whole_pixels() {
    // 001: smallest size 14 px. Every slice is well over 0.85 px there. #365: eyes draw at every
    // size; only the idle blink still needs 18 px to read.
    let r = MarkSpec::from_seed(1).rig();
    for b in &r.bars {
        let t = b.thickness() * super::paint::MIN_PX / BOX;
        assert!(t >= 0.85, "a slice is {t} px thick at 14 px");
    }
    assert!(!super::paint::blinkable(17.0) && super::paint::blinkable(18.0));
}

#[test]
fn working_bars_never_drop_an_eye() {
    for s in all_specs().iter().step_by(5) {
        let r = s.rig();
        for i in 0..36 {
            let ps = pose(&r, State::Working, i as f32 * 25.0, false);
            for e in &ps.eyes {
                assert!(ps.bars.iter().any(|b| b.contains(e, 0.0)), "{s:?} at {} ms: a dash hangs off its bar", i * 25);
            }
        }
    }
}

#[test]
fn states_are_continuous_and_loop() {
    for s in all_specs().iter().step_by(31) {
        let r = s.rig();
        for st in State::ALL {
            let a = pose_base(&r, st, 0.0, false);
            let b = pose_base(&r, st, LOOP_MS, false);
            assert_close(&a, &b, 1e-2, "loop closes");
            for i in 0..900 {
                let (x, y) = (pose(&r, st, i as f32, false), pose(&r, st, i as f32 + 1.0, false));
                assert_close(&x, &y, 0.35, "no jump in 1 ms");
            }
        }
    }
}

fn assert_close(a: &Pose, b: &Pose, tol: f32, what: &str) {
    let caps = |p: &Pose| p.bars.iter().chain(p.eyes.iter()).copied().collect::<Vec<Capsule>>();
    for (x, y) in caps(a).iter().zip(caps(b).iter()) {
        let d = x.a.sub(y.a).len().max(x.b.sub(y.b).len()).max((x.r - y.r).abs());
        assert!(d <= tol, "{what}: moved {d}");
    }
}

#[test]
fn moving_states_move_and_reduced_motion_holds_still() {
    let r = presets()[0].spec.rig();
    for st in State::ALL {
        let frames: Vec<Pose> = (0..8).map(|i| pose(&r, st, i as f32 * 110.0, false)).collect();
        let moves = frames.windows(2).any(|w| w[0] != w[1]);
        assert_eq!(moves, st.animates(), "{st:?}");
        for i in 0..8 {
            let still = pose(&r, st, i as f32 * 110.0, true);
            // #505: reduced motion holds each mode's own frozen frame — it never moves, and a
            // transformed mode's frame shows the transformation, not the shared rest pose.
            assert_eq!(still, pose(&r, st, 0.0, true), "{st:?}: the reduced pose moves");
            if st == State::Idle {
                assert_eq!(still.bars, r.bars, "idle keeps the rest pose");
            } else {
                assert_ne!(still.bars, r.bars, "{st:?}: the held frame hides the transformation");
            }
        }
    }
    let eyes: Vec<_> = State::ALL.iter().map(|&st| pose(&r, st, 0.0, true).eyes).collect();
    for i in 0..eyes.len() {
        for j in i + 1..eyes.len() {
            assert_ne!(eyes[i], eyes[j], "reduced motion tells {:?} from {:?} by the eyes", State::ALL[i], State::ALL[j]);
        }
    }
    // The modes whose frozen eyes stay centred on the rest pair: idle, working's dashes and
    // waiting's round eyes. The transformed modes move the pair with the mark (#505).
    let centroid = |es: &[Capsule; 2]| es[0].centre().lerp(es[1].centre(), 0.5);
    for st in [State::Idle, State::Working, State::Waiting] {
        let c = centroid(&pose_base(&r, st, 0.0, true).eyes);
        assert!(c.sub(r.eyes.centre).len() < 0.01, "{st:?}: eyes at {c:?}");
    }
}

#[test]
fn working_retracts_one_bar_at_a_time_in_order() {
    let r = MarkSpec::from_seed(3).rig();
    let n = r.bars.len();
    // Each non-face bar's shortest span (the middle of its minimal-plateau; a bar never goes below
    // twice its own thickness) lands at its own slot, i / n + RETRACT_DOWN of the loop. #573: every
    // bar retracts toward its head (end b holds), and the face bar keeps its dashes on it.
    for i in 0..n {
        let shares: Vec<f32> = (0..72)
            .map(|q| {
                let ps = pose(&r, State::Working, q as f32 * LOOP_MS / 72.0 - r.phase_ms, false);
                assert!(ps.bars[i].b.sub(r.bars[i].b).len() < 1e-3, "bar {i} moves its head at {q}");
                assert!(ps.eyes.iter().all(|e| ps.bars[r.face].contains(e, 0.0)), "the face bar drops its dashes at {q}");
                ps.bars[i].length() / r.bars[i].length()
            })
            .collect();
        let least = shares.iter().copied().fold(f32::MAX, f32::min);
        if i == r.face {
            continue;
        }
        let flat: Vec<f32> = (0..72).filter(|&q| shares[q] <= least + 0.01).map(|q| q as f32 / 72.0).collect();
        // The plateau may wrap the loop's end: average by angle, not by index.
        let (sx, sy) = flat.iter().fold((0.0f32, 0.0f32), |(sx, sy), &q| (sx + (q * std::f32::consts::TAU).cos(), sy + (q * std::f32::consts::TAU).sin()));
        let at = sy.atan2(sx).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        let want = ((i as f32 / n as f32) + 0.35).rem_euclid(1.0);
        let off = (at - want).abs().min(1.0 - (at - want).abs());
        assert!(off < 0.06, "bar {i} is shortest at {at}, not {want}");
        assert!(least < 0.7, "bar {i} retracts only to {least}");
    }
    assert!((retract(0.35) - 0.5).abs() < 1e-6 && (retract(0.0) - 1.0).abs() < 1e-6);
}

/// #388 (docs/design/pilot-modes.md): the modes the owner wants back, on the #347 face. Every
/// moving mode transforms the mark itself (bars, not a squint), idle and done hold still poses,
/// the wire status names a mode and anything unknown fails closed to idle.
#[test]
fn the_modes_transform_the_mark_itself() {
    let r = presets()[0].spec.rig();
    for (s, st) in [
        ("idle", State::Idle),
        ("thinking", State::Thinking),
        ("searching", State::Searching),
        ("reading", State::Reading),
        ("writing", State::Writing),
        ("working", State::Working),
        ("waiting", State::Waiting),
        ("error", State::Error),
        ("done", State::Done),
    ] {
        assert_eq!(State::from_status(s), st, "{s}");
        assert_eq!(st.name(), s);
    }
    // Contract change (docs/pilot-states-plan.md row 7): a Pilot the wire reports watching (routines on, nothing
    // running) sleeps until a routine's time.
    for s in ["watching", "asleep"] {
        assert_eq!(State::from_status(s), State::Asleep, "{s}");
    }
    for s in ["paused", "failed", "", "sleeping", "nonsense"] {
        assert_eq!(State::from_status(s), State::Idle, "{s} fails closed");
    }
    for st in State::ALL {
        // Bars moving over time: an animating mode transforms the mark itself, a still mode's pose
        // never changes (done is still but transformed, so it must not be compared to rest).
        let frames: Vec<_> = (0..36).map(|i| pose(&r, st, i as f32 * 25.0, false).bars).collect();
        let moved = frames.windows(2).any(|w| w[0] != w[1]);
        assert_eq!(moved, st.animates(), "{st:?}");
        if st.animates() {
            assert!(moved, "{st:?} never transforms its bars — that was the squint");
        }
    }
    // Still modes still differ from the rest pose in their own way.
    assert_ne!(pose(&r, State::Done, 0.0, false).bars, r.bars, "done settles into its own pose");
}

/// #388: each new mode's own transformation (the t values undo the phase, so `i` counts loop
/// position 0..1).
#[test]
#[allow(clippy::manual_range_contains)] // the assertion is kept as written
fn each_new_mode_transforms_its_own_way() {
    let r = MarkSpec::from_seed(3).rig();
    let face = r.bars[r.face];
    let u = face.axis();
    let n = p(-u.y, u.x);
    // #514 Reading: the mark turns level, the outer slices keep a share from the tail (at least
    // 30 percent shorter), the face slice slides along its own axis and the eyes scan it, always on it.
    let level = |c: &Capsule| c.axis().y.abs() < 0.02;
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for i in 0..72 {
        let ps = pose(&r, State::Reading, i as f32 * LOOP_MS / 72.0 - r.phase_ms, false);
        assert!(ps.bars.iter().all(level), "reading turns the mark level: {:?}", ps.bars);
        for b in [0, 2] {
            assert!(ps.bars[b].length() <= 0.7 * r.bars[b].length() + 1e-3, "reading shortens slice {b}");
        }
        assert!(ps.eyes.iter().all(|e| ps.bars[r.face].contains(e, 0.0)), "reading's eyes leave the line at {i}");
        let fu = ps.bars[r.face].axis();
        let at = ps.eyes[0].centre().sub(ps.bars[r.face].a).dot(fu);
        lo = lo.min(at);
        hi = hi.max(at);
    }
    assert!(hi - lo > 0.4 * r.thickness, "the eyes scan the line: {lo}..{hi}");
    let held = pose(&r, State::Reading, 0.0, true);
    let face_r = held.bars[r.face];
    let mid = face_r.centre().sub(face_r.a).dot(face_r.axis());
    assert!(held.eyes.iter().all(|e| e.centre().sub(face_r.a).dot(face_r.axis()) < mid), "the held eyes sit at the line's start");
    // #514 Writing: the mark turns upright and the bottom slice holds a stroke at least 1.4 times
    // its length; its head stays while its tip grows; the eyes stay on the face slice.
    let upright = |c: &Capsule| c.axis().x.abs() < 0.02;
    let mut tips = Vec::new();
    for i in 0..72 {
        let ps = pose(&r, State::Writing, i as f32 * LOOP_MS / 72.0 - r.phase_ms, false);
        assert!(ps.bars.iter().all(upright), "writing turns the mark upright: {:?}", ps.bars);
        assert!(ps.bars[2].length() >= 1.4 * r.bars[2].length() - 1e-3, "the stroke is only {}", ps.bars[2].length());
        assert!(ps.eyes.iter().all(|e| ps.bars[r.face].contains(e, 0.0)), "writing's eyes leave the face at {i}");
        tips.push(ps.bars[2]);
    }
    assert!(tips.iter().all(|c| c.b.sub(tips[0].b).len() < 1e-3), "the stroke's head stays");
    let grew = tips.iter().map(|c| c.length()).fold(0.0, f32::max) - tips.iter().map(|c| c.length()).fold(f32::MAX, f32::min);
    assert!(grew > 0.15 * r.thickness, "the stroke grows only {grew}");
    // #573 Waiting: the stack opens. The face slice holds; the outer slices, shortened, move out
    // along the stack normal, symmetric, light at least WAIT_OPEN - WAIT_PART of a slice width
    // between each and the face slice, a full slice width at the top of the breath.
    for i in 0..72 {
        let ps = pose(&r, State::Waiting, i as f32 * LOOP_MS / 72.0 - r.phase_ms, false);
        assert_eq!(ps.bars[r.face], face, "waiting holds the face slice");
        let d0 = ps.bars[0].centre().sub(r.bars[0].centre());
        let d2 = ps.bars[2].centre().sub(r.bars[2].centre());
        assert!(d0.add(d2).len() < 1e-3, "the opening is symmetric: {d0:?} {d2:?}");
        assert!(d0.dot(u).abs() < 1e-3 && d0.dot(n) < 0.0, "the top slice moves out along the stack normal: {d0:?}");
        for b in [0, 2] {
            assert!(ps.bars[b].length() <= 0.7 * r.bars[b].length() + 1e-3, "waiting shortens slice {b}");
            assert!(ps.bars[b].gap(&face) >= (k::WAIT_OPEN - k::WAIT_PART) * ps.bars[b].thickness() - 1e-3, "slice {b} closes the stack at {i}");
        }
    }
    let open = pose(&r, State::Waiting, 0.0, true);
    assert!(open.bars[0].gap(&face) >= open.bars[0].thickness() - 1e-3, "the still stands a slice width off");
    // #573 Error: tipped over. The whole mark turns past level the other way (the face slice's
    // axis at least ERR_TILT from rest), the outer slices slip out of line along their own axes,
    // opposite ways; the sag deepens mid-loop and recovers by the end.
    let turn_of = |c: &Capsule| (c.axis().y.atan2(c.axis().x) - u.y.atan2(u.x)).to_degrees().rem_euclid(360.0);
    for i in 0..72 {
        let ps = pose(&r, State::Error, i as f32 * LOOP_MS / 72.0 - r.phase_ms, false);
        let a = turn_of(&ps.bars[r.face]);
        assert!(a >= k::ERR_TILT - 0.01 && a <= k::ERR_TILT + k::ERR_SAG + 0.01, "error turns {a}");
    }
    let held = pose(&r, State::Error, 0.0, true);
    let along = |i: usize| held.bars[i].centre().sub(held.bars[r.face].centre()).dot(held.bars[r.face].axis());
    assert!(along(0) < -0.3 * r.thickness && along(2) > 0.3 * r.thickness, "the slices slip out of line: {} {}", along(0), along(2));
    assert!((turn_of(&held.bars[r.face]) - k::ERR_TILT - k::ERR_SAG).abs() < 0.01, "the still holds the sag");
    let end = pose(&r, State::Error, LOOP_MS - 1.0 - r.phase_ms, false);
    assert!((turn_of(&end.bars[r.face]) - k::ERR_TILT).abs() < 0.5, "the sag recovers");
    // #573 Done: closed into one compact block. Every slice draws in to DONE_LEN of the face slice
    // (never under 2:1) and tucks to DONE_GAP from the slice inside it; the eyes shut into lines
    // along the face slice, inside it.
    let d = pose(&r, State::Done, 100.0, false);
    assert_eq!(d, pose(&r, State::Done, 800.0, false), "done is still");
    assert!(d.bars.iter().zip(&r.bars).all(|(a, b)| a.length() < b.length()), "done settles shorter");
    assert!(d.bars[r.face].length() <= (k::DONE_LEN * face.length()).max(2.0 * face.thickness()) + 1e-3, "the face slice draws in");
    for b in [0, 2] {
        assert!(d.bars[b].length() <= (k::DONE_LEN * face.length()).max(2.0 * d.bars[b].thickness()) + 1e-3, "done draws slice {b} in");
        let gap = d.bars[b].gap(&d.bars[r.face]);
        assert!(gap < r.bars[b].gap(&r.bars[r.face]) && (gap - k::DONE_GAP).abs() < 0.05, "slice {b} tucks to {gap}");
    }
    assert!(d.bars[0].centre().sub(r.bars[0].centre()).dot(n) > 0.0, "the top slice tucks in");
    for e in &d.eyes {
        assert!(e.length() / e.thickness() >= 2.0 && e.axis().sub(u).len() < 0.02, "done's eyes are lines along the face: {e:?}");
        assert!(d.bars[r.face].contains(e, 0.0), "a closed eye leaves the face");
    }
}

/// #514: how far apart two poses read at 24 px with no label, as a share of the smallest change
/// that survives a squint: a whole-mark turn of 12 degrees (the face slice's axis), a slice 30
/// percent longer or shorter, or another eye shape (an eye's length to thickness 30 percent apart,
/// or two elongated eyes turned 25 degrees apart against the face slice). 1 or more reads apart.
fn squint(a: &Pose, b: &Pose, face: usize) -> f32 {
    let deg = |c: &Capsule| {
        let u = c.axis();
        u.y.atan2(u.x).to_degrees()
    };
    let apart = |x: f32, y: f32| {
        let d = (x - y).rem_euclid(180.0);
        d.min(180.0 - d)
    };
    let ratio = |x: f32, y: f32| x.max(y) / x.min(y).max(1e-3) - 1.0;
    let turn = apart(deg(&a.bars[face]), deg(&b.bars[face])) / 12.0;
    let slice = a.bars.iter().zip(&b.bars).map(|(x, y)| ratio(x.length(), y.length())).fold(0.0, f32::max) / 0.30;
    let eye = a
        .eyes
        .iter()
        .zip(&b.eyes)
        .map(|(x, y)| {
            let (ax, ay) = (x.length() / x.thickness(), y.length() / y.thickness());
            let shape = ratio(ax, ay) / 0.30;
            let tilt = if ax >= 1.3 && ay >= 1.3 {
                apart(deg(x) - deg(&a.bars[face]), deg(y) - deg(&b.bars[face])) / 25.0
            } else {
                0.0
            };
            shape.max(tilt)
        })
        .fold(0.0, f32::max);
    turn.max(slice).max(eye)
}

/// #505 (owner review of the #434 gallery shots, Nov 9): a state's still pose must carry its own
/// geometry — drift, swing, scan, stroke, retraction, part, sag, tuck — never the shared rest
/// pose. Two states that look alike at 100 percent zoom fail. The state set is `State::ALL`
/// derived, never a hand list.
#[test]
fn still_poses_carry_each_states_own_geometry() {
    for s in [presets()[0].spec, presets()[1].spec, MarkSpec::from_seed(3)] {
        let r = s.rig();
        // The geometry parameters a state paints: every endpoint and radius of bars and eyes.
        let geo = |st: State| {
            let p = pose_base(&r, st, 0.0, true);
            p.bars.iter().chain(&p.eyes).flat_map(|c| [c.a.x, c.a.y, c.b.x, c.b.y, c.r]).collect::<Vec<f32>>()
        };
        let geos: Vec<(State, Vec<f32>)> = State::ALL.iter().map(|&st| (st, geo(st))).collect();
        for (i, (sa, a)) in geos.iter().enumerate() {
            for (sb, b) in &geos[i + 1..] {
                assert_ne!(a, b, "{s:?}: {sa:?} and {sb:?} freeze into the same still");
                let far = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
                assert!(far >= 0.25, "{s:?}: {sa:?} and {sb:?} differ by only {far} units — alike at 100 percent");
            }
        }
        // #514: alike at 24 px is a failure too. Every pair of stills differs by one change that
        // survives a squint (squint distance at least 1).
        let mut alike = Vec::new();
        for (i, &sa) in State::ALL.iter().enumerate() {
            for &sb in &State::ALL[i + 1..] {
                let d = squint(&pose_base(&r, sa, 0.0, true), &pose_base(&r, sb, 0.0, true), r.face);
                if d < 1.0 {
                    alike.push(format!("{sa:?}/{sb:?} {d:.2}"));
                }
            }
        }
        assert!(alike.is_empty(), "{s:?}: these stills read as one mark at 24 px (squint distance under 1): {alike:?}");
        // The still is a held frame: it never moves, and an animating mode's frame is its own
        // transformation, not the rest pose.
        for st in State::ALL {
            assert_eq!(pose(&r, st, 0.0, true), pose(&r, st, 450.0, true), "{s:?} {st:?}: the still pose moves");
            if st.animates() {
                assert_ne!(pose(&r, st, 0.0, true).bars, r.bars, "{s:?} {st:?}: the still hides the transformation");
            }
        }
    }
}

#[test]
fn a_team_stays_distinct() {
    // One face: colour separates marks first, the seed's phase after that.
    let taken: Vec<MarkSpec> = presets().iter().map(|p| p.spec).collect();
    let t = team(24, 2026, &taken);
    let all: Vec<MarkSpec> = taken.iter().chain(&t).copied().collect();
    let mut min = f32::MAX;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            min = min.min(distance(&all[i], &all[j]));
        }
    }
    assert!(min >= 0.25, "two of 28 marks are only {min} apart");
    let colours: std::collections::BTreeSet<_> = all.iter().map(|m| m.swatch_index()).collect();
    assert!(colours.len() >= 8, "only {} colours across {} marks", colours.len(), all.len());
}

/// The house marks' eyes (the muted and saturated rows; a Pilot shape on the bright row wears dark eyes, see
/// `the_offered_colours_are_bright_in_both_themes_under_dark_eyes`).
#[test]
fn light_eyes_are_a_soft_tint_and_dark_eyes_the_surface() {
    for sw in super::palette::all().take(super::palette::BRIGHT_AT) {
        for bg in LIGHT_SURFACES {
            let e = super::palette::eye(sw.ink_light, bg);
            assert!(contrast(e, bg) >= 1.4, "{}: eyes {e:06x} vanish on {bg:06x}", sw.name);
            assert!(contrast(e, sw.ink_light) >= 2.2, "{}: eyes {e:06x} vanish in the ink", sw.name);
        }
        for bg in DARK_SURFACES {
            assert_eq!(super::palette::eye(sw.ink_dark, bg), bg, "{}: dark eyes show the surface", sw.name);
        }
    }
}

/// Owner, Nov 16 night: "if you choose a white Pilot you shouldn't get a black one": the default ink keeps one colour
/// in both themes (it used to flip near-black on light, near-white on dark), and every swatch keeps its lightness band
/// (no swatch's two inks sit more than 3.5:1 apart).
#[test]
fn a_pilot_keeps_its_colour_across_themes() {
    let ink = super::palette::all().find(|s| s.name == "ink").unwrap();
    assert_eq!(ink.ink_light, ink.ink_dark, "the default Pilot is one colour, light or dark");
    for s in super::palette::all() {
        assert!(contrast(s.ink_light, s.ink_dark) <= 3.5, "{}: its light and dark inks read as two colours", s.name);
    }
}

/// Contract change (Pilot shapes r3: one bright set in both themes): the bright row draws its one
/// bright value on a light ground too, a solid shape read by its fill and its dark eyes, so the light ink's 3:1 on white
/// holds for the muted and saturated rows only; every row keeps 3:1 on the dark grounds and its fill behind initials.
#[test]
fn palette_contrast() {
    for (i, s) in super::palette::all().enumerate() {
        for bg in LIGHT_SURFACES.into_iter().filter(|_| i < super::palette::BRIGHT_AT) {
            assert!(contrast(s.ink_light, bg) >= 3.0, "{} light ink on {bg:06x}", s.name);
        }
        for bg in DARK_SURFACES {
            assert!(contrast(s.ink_dark, bg) >= 3.0, "{} dark ink on {bg:06x}", s.name);
        }
        assert!(contrast(s.fill, 0xffffff) >= 4.5, "{} fill behind white initials", s.name);
    }
    let names: std::collections::HashSet<_> = super::palette::all().map(|s| s.name).collect();
    assert_eq!(names.len(), super::palette::ALL);
}

/// Owner, Nov 6 02:03Z: "more vibrant colours" for a Pilot: the saturated row sits after the base one and a stored
/// index keeps its row. Since the base row itself turned vivid (owner, Nov 6 03:50Z: "our colours seem dead"), the row is
/// held to an absolute bar, not to the base row: every swatch's fill and light ink at HSL saturation 0.6 or more (the muted row sat near 0.4).
#[test]
fn the_vivid_row_is_saturated_and_its_indices_keep_their_row() {
    let sat = |v: u32| {
        let c = gpui::rgb(v);
        gpui::Hsla::from(c).s
    };
    for s in super::palette::VIVID {
        assert!(sat(s.fill) >= 0.6 && sat(s.ink_light) >= 0.6, "{} is saturated (fill {}, ink {})", s.name, sat(s.fill), sat(s.ink_light));
    }
    assert_eq!(super::palette::swatch(super::palette::VIVID_AT), super::palette::VIVID[0]);
    assert_eq!(super::palette::swatch(3), PALETTE[3]);
    assert_eq!(super::spec::MarkSpec::new(super::spec::Family::Lines, 3, 0.0, 1).colour(super::palette::VIVID_AT + 2).swatch(), super::palette::VIVID[2]);
}

/// Owner, Nov 6: "our colours seem a little dead, monotone". Every non-ink swatch is saturated in oklch (chroma at least
/// 0.10 in light, as much as sRGB allows for amber, green, teal and cyan) and the set's mean chroma is well above the
/// old muted set's (0.075 on light), while the 3:1 contrast test above still holds.
#[test]
fn palette_is_vibrant() {
    #[allow(clippy::excessive_precision)] // published OKLab matrix constants, kept verbatim
    fn chroma(v: u32) -> f32 {
        let lin = |s: u32| {
            let c = ((v >> s) & 0xff) as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(16), lin(8), lin(0));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        (a * a + bb * bb).sqrt()
    }
    const OLD_LIGHT: [u32; 9] = [0x4f7f6b, 0x7363a0, 0xa86f55, 0x5d7690, 0x3d7f86, 0x94742f, 0x8b5a80, 0xb0662c, 0x66783f];
    let old_mean = OLD_LIGHT.iter().map(|&v| chroma(v)).sum::<f32>() / 9.0;
    let new: Vec<f32> = PALETTE.iter().skip(1).map(|s| chroma(s.ink_light)).collect();
    for (s, c) in PALETTE.iter().skip(1).zip(&new) {
        assert!(*c >= 0.10 && *c > chroma(OLD_LIGHT.iter().copied().min_by_key(|&o| (chroma(o) * 1000.0) as i32).unwrap()), "{}: chroma {c}", s.name);
    }
    let mean = new.iter().sum::<f32>() / new.len() as f32;
    assert!(mean > 1.6 * old_mean, "mean chroma {mean} against the old {old_mean}");
}

#[test]
fn initials_read_like_names() {
    assert_eq!(initials("Sam Doe"), "MN");
    assert_eq!(initials("Priya Shah"), "PS");
    assert_eq!(initials("Jordan"), "JO");
    assert_eq!(initials("jordan.lee@example.com"), "JL");
    assert_eq!(initials("Ana María de la Cruz"), "AC");
    assert_eq!(initials("  élodie   durand "), "ÉD");
    assert_eq!(initials("李小龙"), "李");
    assert_eq!(initials("🙂"), "?");
    assert_eq!(initials(""), "?");
    let a = Avatar::person("u_1", "Priya Shah");
    assert_eq!(a, Avatar::person("u_1", "Priya S. Shah").clone_with_initials("PS"));
    assert_eq!(a.font_px(32.0), 12.0);
}

impl Avatar {
    fn clone_with_initials(&self, s: &str) -> Avatar {
        Avatar { initials: s.into(), swatch: self.swatch }
    }
}

#[test]
fn workspace_logos_read_at_20_px_and_are_not_the_face() {
    for i in 0..300u64 {
        let id = format!("ws_{i}");
        let logo = Logo::workspace(&id);
        let super::avatar::LogoContent::Mark(m) = logo.content else { panic!() };
        assert!((2..=4).contains(&m.lines));
        // A tile draws its own stripes, never the Pilot face (#347).
        let bars = tile_bars(&m);
        assert!((2..=4).contains(&bars.len()));
        assert_ne!(bars, m.rig().bars, "a workspace tile draws the Pilot face");
        for b in &bars {
            assert!(b.reach(CENTRE) <= 21.6, "a tile stripe leaves its circle");
            let px = b.thickness() * 20.0 * super::avatar::TILE_MARK / BOX;
            assert!(px >= 1.0, "{id}: {px} px stripes at 20 px");
        }
    }
}

/// #461: the named pilots are four distinct roster looks (each seed lands on its own slot),
/// the approved #347 grammar inside.
#[test]
fn presets_share_the_face_in_their_own_colour() {
    let ps = presets();
    assert_eq!(ps.len(), 4);
    let mut faces: Vec<Vec<Capsule>> = Vec::new();
    for p in &ps {
        let r = p.spec.rig();
        assert!(r.eyes.contained, "{}: eyes outside a bar", p.id);
        assert_eq!(r.bars, pilot_bars(&LOOKS[look_index(&p.spec)]), "{} is not its roster look", p.id);
        assert!(!faces.contains(&r.bars), "{} draws another preset's face", p.id);
        faces.push(r.bars);
    }
    assert!((0..4).all(|i| ps[i].spec.swatch_index() == i), "the four named colours");
    let ids: std::collections::BTreeSet<_> = ps.iter().map(|p| p.id).collect();
    assert_eq!(ids, ["atlas", "iris", "researcher", "scout"].into_iter().collect());
}

/// Owner, Nov 5 2026: eyes bright and clear on every fill. On a dark fill the eyes stay light, whatever the surface
/// (a hovered row, a card, a dark page); on a light fill they are the surface, as a cut-out shows it. Every swatch, both
/// inks, on every surface it sits on: the eyes stand clear of the fill.
#[test]
fn eyes_stay_light_on_a_dark_fill_and_clear_on_every_fill() {
    use super::paint::eye_tint;
    let hsla = |v: u32| -> gpui::Hsla { gpui::rgb(v).into() };
    let hex = |c: gpui::Hsla| {
        let r = c.to_rgb();
        let b = |x: f32| (x * 255.0).round() as u32;
        (b(r.r) << 16) | (b(r.g) << 8) | b(r.b)
    };
    let hover = [0xececee, 0xe4e4e7];
    // The house marks' rows: a Pilot shape on the bright row wears dark eyes instead
    // (`the_offered_colours_are_bright_in_both_themes_under_dark_eyes`).
    for s in super::palette::all().take(super::palette::BRIGHT_AT) {
        for (ink, surfaces) in [(s.ink_light, [&LIGHT_SURFACES[..], &hover[..]].concat()), (s.ink_dark, DARK_SURFACES.to_vec())] {
            for surface in surfaces {
                let eye = hex(eye_tint(hsla(ink), hsla(surface)));
                assert!(contrast(eye, ink) >= 1.9, "{} {ink:06x} on {surface:06x}: eyes {eye:06x} blur into the fill", s.name);
            }
        }
    }
    // the ink default is one mid grey in both themes now (owner, Nov 16 night); its dark avatar fill stands in for "a dark fill"
    let graphite = hsla(PALETTE[super::palette::GRAPHITE].fill);
    for surface in [0x131315, 0xececee, 0xffffff] {
        assert_eq!(hex(eye_tint(graphite, hsla(surface))), 0xffffff, "a dark fill keeps light eyes on {surface:06x}");
    }
    assert_eq!(hex(eye_tint(hsla(PALETTE[super::palette::GRAPHITE].ink_dark), hsla(0x131315))), 0x131315, "a light fill shows the surface");
}

/// Scout's light ink sits on the 0.179 luminance line where white and black tie: its eyes stay white on every light
/// surface when the ink moves a step either way (a palette tweak must not turn the eyes grey).
#[test]
fn scouts_eye_tint_does_not_flip_on_a_small_change() {
    use super::paint::eye_tint;
    let hsla = |v: u32| -> gpui::Hsla { gpui::rgb(v).into() };
    let sage = PALETTE[super::palette::GREEN].ink_light;
    for ink in [sage, sage + 0x020202, sage - 0x020202] {
        for surface in [0xffffff, 0xf7f7f8, 0xececee, 0xe4e4e7] {
            assert_eq!(eye_tint(hsla(ink), hsla(surface)), gpui::white(), "{ink:06x} on {surface:06x}");
        }
    }
}

/// Owner, Nov 6 00:54Z: every Pilot mark the same size, never a tiny mark with minuscule lines.
/// #461: the roster's shorter sticks legitimately reach less; `fill_scale` draws them out, so the
/// drawn size is still `MIN_REACH` for every spec — the rule the owner set.
#[test]
fn every_pilot_mark_is_drawn_out_to_the_same_reach() {
    use super::paint::{fill_scale, reach, MIN_REACH};
    for s in all_specs() {
        let rig = s.rig();
        let r = reach(&rig.bars);
        assert!(r >= 15.0, "{s:?} reach {r} is a tiny mark");
        assert!(r * fill_scale(&rig) >= MIN_REACH - 1e-3, "{s:?} draws at {r}");
    }
    let mut rig = MarkSpec::from_seed(1).rig();
    rig.bars = vec![Capsule::stadium(CENTRE, 12.0, 4.0)];
    assert!(fill_scale(&rig) > 1.5, "a short rig is drawn out");
}

/// B7 (owner, Nov 6: "eyes off center ... it would be cool if they veer off and look around"): the approved pair
/// already rests off centre; each mark's gaze visits three or four points, each inside the mark.
#[test]
fn eyes_rest_off_centre_and_look_around_inside_the_mark() {
    for s in (0..40u64).map(|i| MarkSpec::from_seed(i.wrapping_mul(7919))) {
        let r = s.rig();
        let pts = gaze_points(&r);
        assert!((3..=4).contains(&pts.len()), "{s:?}: {} gaze points", pts.len());
        let rest = rest_gaze(&r);
        assert!(rest.len() >= GAZE_MIN - 1e-4, "{s:?}: the resting gaze is the centre {rest:?}");
        assert_eq!(rest, pts[0]);
        let seen: Vec<_> = (0..(GAZE_STEP_MS as usize * 4))
            .step_by(50)
            .map(|t| gaze(&r, t as f32 - r.phase_ms * 7.0))
            .fold(Vec::<P>::new(), |mut v, g| {
                if v.iter().all(|q| q.sub(g).len() > 0.1) {
                    v.push(g);
                }
                v
            });
        assert!(seen.len() >= 3, "{s:?}: the gaze visits {} places", seen.len());
        let apart = r.eyes.rest()[0].centre().sub(r.eyes.rest()[1].centre()).len();
        for t in (0..GAZE_STEP_MS as usize * 4).step_by(75) {
            // #388: the wander rides the working modes (reading here: its eyes stay inside by
            // the same gaze_fits bound); idle holds still.
            let ps = pose(&r, State::Reading, t as f32, false);
            for e in &ps.eyes {
                assert!(ps.bars.iter().any(|b| b.contains(e, -0.05)), "{s:?} at {t} ms: an eye looks out of the mark");
                let (a, z) = e.bounds();
                assert!(a.x >= 0.0 && a.y >= 0.0 && z.x <= 48.0 && z.y <= 48.0, "{s:?} at {t} ms: an eye leaves the box");
            }
            // #514: reading turns the mark level, so the pair keeps its spacing, not its screen dy.
            let (l, rt) = (ps.eyes[0].centre(), ps.eyes[1].centre());
            assert!((l.sub(rt).len() - apart).abs() < 0.01, "{s:?}: the pair's look is not rigid");
        }
    }
    let atlas = presets()[2].spec.rig();
    assert!(rest_gaze(&atlas).len() > 0.25);
    // #388: idle keeps only the light blink (applied at paint); its pose never moves.
    let idle: Vec<Pose> = (0..8).map(|i| pose(&atlas, State::Idle, i as f32 * 400.0, false)).collect();
    assert!(idle.windows(2).all(|w| w[0].eyes == w[1].eyes), "idle eyes hold still");
    // #686: still at Shipper's own rest turn.
    let rested: Vec<Capsule> = atlas.bars.iter().map(|b| b.rotate(CENTRE, atlas.spec.rest_deg())).collect();
    assert!(idle.iter().all(|p| p.bars == rested), "idle bars stay still");
}

#[test]
fn gaze_differs_between_marks_and_is_never_a_constant_stare() {
    let gazes: std::collections::BTreeSet<(i32, i32)> = (0..40u64)
        .map(|s| {
            let r = MarkSpec::from_seed(s.wrapping_mul(2654435761)).rig();
            let g = rest_gaze(&r);
            ((g.x * 10.0) as i32, (g.y * 10.0) as i32)
        })
        .collect();
    assert!(gazes.len() >= 3, "every mark rests its gaze in the same place: {gazes:?}");
    let r = presets()[0].spec.rig();
    let held = (0..400).map(|i| gaze(&r, i as f32 * 25.0)).collect::<Vec<_>>();
    let reach = gaze_points(&r).iter().flat_map(|a| gaze_points(&r).into_iter().map(move |b| a.sub(b).len())).fold(0.0, f32::max);
    let step = 1.5 * reach * 25.0 / GAZE_EASE_MS + 1e-3;
    assert!(held.windows(2).all(|w| w[0].sub(w[1]).len() <= step), "the gaze never jumps: a move is eased over {GAZE_EASE_MS} ms");
    assert!(held.windows(2).filter(|w| w[0].sub(w[1]).len() < 1e-4).count() > 200, "the eyes hold still between moves");
}

/// marks-perf: an idle mark asks for frames only while a look eases (300 ms), never during the 1.5 to 3 s holds. Twelve
/// idle marks over a simulated 10 s at the 33 ms decorative tick: before, every mark asked on every tick.
#[test]
fn idle_marks_request_frames_only_while_a_look_eases() {
    let rigs: Vec<_> = all_specs().iter().step_by(7).take(12).map(|s| s.rig()).collect();
    assert_eq!(rigs.len(), 12);
    let tick = 33.0;
    let ticks = (10_000.0 / tick) as usize;
    let before = rigs.len() * ticks;
    let mut after = 0;
    for r in &rigs {
        for i in 0..ticks {
            let (_, easing, wait) = gaze_plan(r, i as f32 * tick);
            assert_eq!(easing, wait == 0.0, "easing and waiting are exclusive");
            if easing {
                after += 1;
            } else {
                assert!(wait > 0.0 && wait <= GAZE_HOLD_MS + 1500.0, "a hold lasts 1.5 to 3 s: {wait}");
            }
        }
        let holds: Vec<f32> = (0..4).map(|i| super::states::gaze_hold_ms(r, i)).collect();
        assert!(holds.iter().all(|h| (1500.0..=3000.0).contains(h)), "holds {holds:?}");
    }
    let moves = (10_000.0 / GAZE_STEP_MS).ceil();
    let per_move = (GAZE_EASE_MS / tick).ceil() + 1.0;
    let bound = (rigs.len() as f32 * moves * per_move) as usize;
    println!("marks-perf: 12 idle marks, 10 s: frame requests before {before}, after {after} (bound {bound})");
    assert!(after <= bound, "{after} frame requests, at most {bound} (easing time only)");
    assert!(after * 5 <= before, "{after} against {before}");
}

/// #271 (docs/design/pilot-motion.md): the live mark's machine is a pure function of the clock —
/// idle blinks and glances, thinking tied to a running turn, and a status the backend never sent
/// fails closed to a still idle mark. `t_ms` is the fake clock.
#[test]
fn the_live_state_machine_blinks_glances_thinks_and_fails_closed() {
    let r = presets()[0].spec.rig();
    // Walk the rhythm: each wait lands on a blink, gaps stay irregular inside 1.6 to 4.4 s, a share
    // of them doubled ~320 ms on.
    let (mut t, mut starts) = (0.0f32, Vec::<f32>::new());
    for _ in 0..14 {
        while blink_plan(&r, t).1 {
            t += 30.0;
        }
        let (open, animating, wait) = blink_plan(&r, t);
        assert!(!animating && (open - 1.0).abs() < 1e-6, "a rest point sits mid-blink");
        starts.push(t + wait);
        t += wait;
        // Inside the envelope now: the lid drops by ~95 ms, holds ~33 ms, opens over ~132 ms.
        assert!(blink_plan(&r, t + BLINK_CLOSE_MS).0 <= LID_MIN + 0.05, "the lid is down by 95 ms");
        assert_eq!(blink_plan(&r, t + BLINK_CLOSE_MS + 10.0).0, LID_MIN, "and holds");
        let peak: f32 = (0..14).map(|i| lid_openness(BLINK_CLOSE_MS + BLINK_HOLD_MS + i as f32 * 10.0)).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak <= 1.08, "the open swing overshoots ~6 %: {peak}");
        assert!(blink_plan(&r, t + BLINK_MS).0 > 0.98, "open again by 260 ms");
        t += BLINK_MS + 1.0;
    }
    let gaps: Vec<f32> = starts.windows(2).map(|w| w[1] - w[0]).collect();
    let doubles = gaps.iter().filter(|g| (**g - BLINK_DOUBLE_MS).abs() < 1.0).count();
    for g in gaps.iter().filter(|g| **g > 1000.0) {
        assert!((BLINK_GAP.0 - BLINK_DOUBLE_MS - 1.0..=BLINK_GAP.1).contains(g), "gap {g} outside the rhythm {starts:?}");
    }
    assert!(doubles >= 1, "a share of blinks double");
    // The lid squashes the eye about its centre, its width kept.
    let e = r.eyes.rest()[0];
    let half = lidded(&e, 0.5);
    let ((l0, h0), (l1, h1)) = (e.bounds(), half.bounds());
    assert!((h1.y - l1.y - (h0.y - l0.y) * 0.5).abs() < 1e-3, "the lid halves the eye's height");
    assert!(half.centre().sub(e.centre()).len() < 1e-3, "and the eye does not drift");
    // States from the backend: a running turn ties the mark to thinking; an unreadable status fails
    // closed to idle (never a guessed pose).
    for (s, st) in [("thinking", State::Thinking), ("searching", State::Searching), ("working", State::Working)] {
        assert_eq!(State::from_status(s), st, "{s}");
    }
    // #388: "error" is a real mode now; the fail-closed list keeps only statuses nobody sends.
    for s in ["failed", "", "sleeping", "nonsense"] {
        assert_eq!(State::from_status(s), State::Idle, "{s} fails closed");
    }
    // Under reduced motion the machine rests: rest pose, lid open.
    for t in [0.0, 137.0, 2600.0] {
        assert_eq!(pose(&r, State::Idle, t, true).bars, r.bars);
    }
    // The glance: idle eyes ease between holds (the spec's glance lives in the gaze machine).
    assert!((0..40).any(|i| gaze_plan(&r, i as f32 * 250.0).1), "idle glances ease between holds");
}

/// #271: an idle mark too small to draw eyes is still — nothing it shows can move, so it asks for
/// no decorative frames (it once fell into the always-animating branch and repainted ~30x a second).
/// A working mark of the same size still animates: its bars move even with the eyes hidden.
#[gpui::test]
fn a_small_idle_mark_asks_for_no_frames(cx: &mut gpui::TestAppContext) {
    use gpui::{div, Hsla, IntoElement, ParentElement, Styled};
    struct Face(State);
    impl gpui::Render for Face {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let rig = preset("researcher").unwrap().spec.rig();
            let ink: Hsla = gpui::rgb(0x33_44_55).into();
            div().size(crate::units::u(64.)).child(super::pilot(rig, self.0, 16., ink, ink, None))
        }
    }
    let (view, cx) = cx.add_window_view(|_, _| Face(State::Idle));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let asks = |cx: &mut gpui::VisualTestContext| {
        let before = crate::motion::decorative_asks();
        for _ in 0..4 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        crate::motion::decorative_asks() - before
    };
    let idle_asks = asks(cx);
    view.update(cx, |f: &mut Face, _| f.0 = State::Working);
    let working_asks = asks(cx);
    assert_eq!(idle_asks, 0, "a 16 px idle mark asks for frames");
    assert!(working_asks > 0, "a 16 px working mark keeps animating");
}

/// #686: every Pilot in a chat faced the same way, so a Pilot's rest turn is a function of its
/// id. The same id gives the same turn every time, under any look; two ids give two turns; every turn is a step of
/// `REST_STEPS`, inside `REST_MAX`. The Lead keeps the brand's -45, a raw spec too. Idle is the rig turned by
/// the rest; reading stays level. Control: a planted constant turn covers one step and fails the spread check.
#[test]
fn each_pilot_rests_at_its_own_turn() {
    let ids: Vec<String> = (0..64).map(|i| format!("pilot-{i}")).collect();
    let turns = |f: &dyn Fn(&str) -> f32| ids.iter().map(|id| f(id)).collect::<Vec<f32>>();
    let spread = |v: &[f32]| REST_STEPS.iter().filter(|s| v.contains(s)).count();
    let real = turns(&|id| known(id, MarkSpec::from_seed(7)).rest_deg());
    assert_eq!(known("scout", MarkSpec::from_seed(7)).rest_deg(), 25.0, "scout rests at +25");
    assert_eq!(known("atlas", MarkSpec::from_seed(7)).rest_deg(), -7.0, "atlas rests at -7");
    // The preset is Shipper now (id "shipper"): it keeps the rest and phase drawn for it.
    let (new, old) = (known("shipper", MarkSpec::from_seed(7)), known("atlas", MarkSpec::from_seed(7)));
    assert_eq!((new.rest_deg(), new.phase_ms()), (old.rest_deg(), old.phase_ms()), "shipper is drawn as atlas was");
    assert_eq!(real, turns(&|id| known(id, MarkSpec::from_seed(7)).rest_deg()), "the same id keeps its turn");
    assert_eq!(real, turns(&|id| known(id, MarkSpec::from_seed(8)).rest_deg()), "a restyled pilot keeps its turn");
    assert_eq!(spread(&real), REST_STEPS.len(), "64 ids cover every step: {real:?}");
    assert_eq!(spread(&turns(&|_| -7.0)), 1, "the control: a constant turn is one step");
    let all = real.iter().chain(KNOWN.iter().map(|k| &k.2));
    assert!(all.clone().all(|a| REST_STEPS.contains(a) && a.abs() <= REST_MAX), "a turn off the steps: {real:?}");
    assert_eq!(MarkSpec::from_seed(7).rest(75.0).rest_deg(), REST_MAX, "the builder clamps");
    assert_eq!(MarkSpec::from_seed(7).rest(-75.0).rest_deg(), -REST_MAX, "the builder clamps");
    assert_eq!(MarkSpec::from_seed(7).rest_deg(), 0.0, "a raw spec rests at the brand's -45");
    assert_eq!(preset("researcher").unwrap().spec.rest_deg(), 0.0, "the Lead is the brand face");
    let r = preset("iris").unwrap().spec.rig();
    assert_eq!(r.spec.rest_deg(), 30.0, "iris rests at +30");
    let idle = pose(&r, State::Idle, 0.0, true);
    assert_eq!(idle.bars, r.bars.iter().map(|b| b.rotate(CENTRE, 30.0)).collect::<Vec<_>>(), "idle shows the turn");
    assert_eq!(idle.eyes, r.eyes.rest().map(|e| e.rotate(CENTRE, 30.0)), "idle's eyes turn with the bars");
    let done = pose(&r, State::Done, 0.0, true);
    let face_off = done.bars[r.face].axis().sub(idle.bars[r.face].axis()).len();
    assert!(face_off < 1e-4, "done rests on idle's axis, off by {face_off}");
    let read = pose(&r, State::Reading, 0.0, true);
    assert!(read.bars.iter().all(|c| c.axis().y.abs() < 0.02), "reading stays level whatever the rest");
}

/// #686: a Pilot's idle phase and blink rhythm follow its id, not its look, inside the loop and `BLINK_GAP`; two ids on
/// one look blink out of step and the nine held modes still read apart. Control: on the seed's clock they blink in lockstep.
#[test]
fn each_pilot_idles_on_its_own_clock() {
    use super::squint::{iou, mask_at, MAX_IOU, PX};
    let look = MarkSpec::from_seed(7);
    let (a, b) = (known("pilot-a", look).rig(), known("pilot-b", look).rig());
    assert_eq!(a.phase_ms, known("pilot-a", look).rig().phase_ms, "the same id keeps its phase");
    assert_eq!(a.phase_ms, known("pilot-a", MarkSpec::from_seed(8)).rig().phase_ms, "a restyled Pilot keeps its phase");
    let phases: Vec<f32> = (0..64).map(|i| known(&format!("pilot-{i}"), look).phase_ms()).collect();
    assert!(phases.iter().all(|p| (0.0..LOOP_MS).contains(p)), "a phase outside the loop: {phases:?}");
    let distinct: std::collections::HashSet<i32> = phases.iter().map(|p| *p as i32).collect();
    assert!(distinct.len() >= 56, "64 ids on one look share phases: {phases:?}");
    let blinking = |r: &Rig| (0..3000).filter(|i| blink_plan(r, *i as f32 * 10.0).1).collect::<Vec<i32>>();
    let together = |x: &Rig, y: &Rig| {
        let (bx, by) = (blinking(x), blinking(y));
        (bx.iter().filter(|t| by.contains(t)).count(), bx.len())
    };
    let (shared, of) = together(&a, &b);
    assert!(of > 0 && shared * 4 < of, "two Pilots on one look blink together: {shared} of {of} moments");
    let by_seed = |r: &Rig| MarkSpec { clock: None, ..r.spec }.rig();
    let (shared, of) = together(&by_seed(&a), &by_seed(&b));
    assert!(of > 0 && shared == of, "the control: a clock from the seed blinks in lockstep");
    let gaps = |r: &Rig| (0..8).map(|i| blink_gap_ms(r, i)).collect::<Vec<f32>>();
    assert_ne!(gaps(&a), gaps(&b), "each id blinks to its own rhythm");
    assert!(gaps(&a).iter().chain(&gaps(&b)).all(|g| (BLINK_GAP.0..=BLINK_GAP.1).contains(g)), "a gap outside BLINK_GAP");
    for r in [&a, &b] {
        let masks: Vec<(State, Vec<bool>)> = State::ALL.iter().map(|&st| (st, mask_at(&pose_base(r, st, 0.0, true), PX))).collect();
        for (i, (sa, ma)) in masks.iter().enumerate() {
            for (sb, mb) in &masks[i + 1..] {
                assert!(iou(ma, mb) <= MAX_IOU, "{sa:?}/{sb:?} share a silhouette at {}", iou(ma, mb));
                let d = squint(&pose_base(r, *sa, 0.0, true), &pose_base(r, *sb, 0.0, true), r.face);
                assert!(d >= 1.0, "{sa:?}/{sb:?} read as one still at {d:.2}");
            }
        }
    }
}

/// #686: the known Pilots loop out of step. Each [`KNOWN`] row has its own phase slot, so the four house Pilots sit
/// 150 ms or more apart on the 900 ms loop, the four coding agents too, and any two rows at least 80 ms apart. Measured
/// as the app builds them: a preset, and a live Pilot (its look from its id's hash, through `known`), on one phase.
/// Control: the plain id hash, the clock a live Pilot had, puts Shipper and Reviewer 9 ms apart.
#[test]
fn known_pilots_loop_out_of_step() {
    let closest = |ids: &[&str], phase: &dyn Fn(&str) -> f32| {
        let mut worst = (LOOP_MS, String::new());
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                let d = (phase(a) - phase(b)).rem_euclid(LOOP_MS);
                if d.min(LOOP_MS - d) < worst.0 {
                    worst = (d.min(LOOP_MS - d), format!("{a}/{b}"));
                }
            }
        }
        worst
    };
    let live = |id: &str| known(id, MarkSpec::from_seed(super::palette::hash(id))).phase_ms();
    let hash = |id: &str| MarkSpec::from_seed(super::palette::hash(id)).phase_ms();
    let house = ["researcher", "scout", "atlas", "iris"];
    let coding = crate::icons::CODING.map(|k| format!("agent:{k}"));
    let coding: Vec<&str> = coding.iter().map(String::as_str).collect();
    let all: Vec<&str> = KNOWN.iter().map(|k| k.0).collect();
    for p in presets() {
        assert_eq!(p.spec.phase_ms(), live(p.id), "{} loops on one phase as a preset and live", p.id);
    }
    assert!(all.iter().all(|id| (0.0..LOOP_MS).contains(&live(id))), "a phase outside the loop");
    assert!(closest(&house, &live).0 >= 150.0, "house Pilots loop together: {:?}", closest(&house, &live));
    assert!(closest(&coding, &live).0 >= 150.0, "coding agents loop together: {:?}", closest(&coding, &live));
    assert!(closest(&all, &live).0 >= 80.0, "two known Pilots loop together: {:?}", closest(&all, &live));
    let styled = known("pilot-a", preset("scout").unwrap().spec).phase_ms();
    assert_eq!(styled, known("pilot-a", MarkSpec::from_seed(7)).phase_ms(), "a Pilot in Scout's look takes Scout's slot");
    let control = closest(&house, &hash);
    assert!(control.1 == "atlas/iris" && control.0 < 10.0, "the control: the plain hash puts atlas and iris 9 ms apart: {control:?}");
}

/// #686: at launch the known Pilots do not blink as one: each blink rhythm starts `phase_ms * 11` into itself.
/// Control: with every phase at 0 the rhythms start together and all eleven blink in the first frame.
#[test]
fn known_pilots_do_not_blink_as_one_at_launch() {
    let rigs: Vec<Rig> = KNOWN.iter().map(|k| known(k.0, MarkSpec::from_seed(super::palette::hash(k.0))).rig()).collect();
    let blinking = |rs: &[Rig]| rs.iter().filter(|r| blink_plan(r, 0.0).1).count();
    assert!(blinking(&rigs) <= 2, "{} of {} known Pilots blink at launch", blinking(&rigs), rigs.len());
    let zeroed: Vec<Rig> = rigs.iter().map(|r| MarkSpec { phase: Some(0.0), ..r.spec }.rig()).collect();
    assert_eq!(blinking(&zeroed), rigs.len(), "the control: rhythms started together blink as one");
}

/// #686: reduced motion holds idle's lid open (spec 6) at a moment the same mark blinks with motion on; only idle
/// blinks, and only from `BLINK_MIN_PX`.
#[test]
fn reduced_motion_holds_the_lid_open() {
    use super::paint::idle_lid;
    let r = preset("scout").unwrap().spec.rig();
    let t = (0..3000).map(|i| i as f32 * 10.0).find(|t| blink_plan(&r, *t).0 < 0.9).expect("scout blinks within 30 s");
    assert!(idle_lid(&r, State::Idle, 24.0, t, false) < 0.9, "the control: with motion on, idle blinks at {t} ms");
    assert_eq!(idle_lid(&r, State::Idle, 24.0, t, true), 1.0, "a blink under reduced motion");
    assert_eq!(idle_lid(&r, State::Working, 24.0, t, false), 1.0, "working blinks");
    assert_eq!(idle_lid(&r, State::Idle, 16.0, t, false), 1.0, "a 16 px mark blinks");
}

/// #686: the eleven known Pilots (the presets, the coding agents, the detected CLIs) read as eleven marks at the
/// chat sizes, measured on the bare design as drawn (`squint::resting`; #1041: no plate tells them apart), every
/// pair under the squint bar less a margin. Each is built the way the app builds it: a preset from `preset`, an agent
/// from its provider's hash through `known`. Every coding agent and preset has a row. Control: one row twice is one
/// mark.
#[test]
fn known_pilots_read_as_two_marks() {
    use super::squint::{iou, resting, MAX_IOU};
    let bar = MAX_IOU - 0.03;
    let spec_of = |id: &str| match id.strip_prefix("agent:") {
        Some(k) => known(id, MarkSpec::from_seed(super::palette::hash(k))),
        None => preset(id).unwrap().spec,
    };
    let rows: Vec<String> = KNOWN.iter().map(|k| k.0.to_string()).collect();
    for id in crate::icons::CODING.iter().map(|k| format!("agent:{k}")).chain(presets().iter().map(|p| p.id.to_string())) {
        assert!(rows.contains(&id), "{id} has no row in KNOWN");
    }
    let mut pairs = Vec::new();
    for (i, a) in rows.iter().enumerate() {
        for b in &rows[i + 1..] {
            let o = [26, 24].map(|px| iou(&resting(&spec_of(a), px), &resting(&spec_of(b), px))).into_iter().fold(0.0, f32::max);
            pairs.push((o, format!("{a}/{b}")));
        }
    }
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
    assert!(pairs[0].0 <= bar, "known Pilots read as one mark (over {bar}), worst three: {:?}", &pairs[..3]);
    let scout = spec_of("scout");
    assert!(iou(&resting(&scout, 24), &resting(&scout, 24)) > bar, "the control: one row twice is one mark");
}

/// #686: the #514 squint holds at every allowed rest on every look: idle and done lean, the working modes do not, and
/// every pair of stills still reads apart. Control: a rest at -10 is caught (thinking leans the mark back -20, so idle
/// at -10 is a 10 degree turn from it, under the 12 that survive a squint).
#[test]
fn every_still_reads_apart_at_every_rest() {
    let alike = |rest: f32| {
        let mut out = Vec::new();
        for look in 0..LOOKS.len() as u64 {
            let r = MarkSpec::from_seed(look).rest(rest).rig();
            for (i, &sa) in State::ALL.iter().enumerate() {
                for &sb in &State::ALL[i + 1..] {
                    let d = squint(&pose_base(&r, sa, 0.0, true), &pose_base(&r, sb, 0.0, true), r.face);
                    if d < 1.0 {
                        out.push(format!("{} {sa:?}/{sb:?} {d:.2}", LOOKS[look as usize].name));
                    }
                }
            }
        }
        out
    };
    for rest in REST_STEPS {
        let a = alike(rest);
        assert!(a.is_empty(), "resting at {rest}: {} pairs of stills read as one mark: {a:#?}", a.len());
    }
    let control = alike(-10.0);
    assert!(control.iter().any(|s| s.contains("Idle/Thinking")), "a rest at -10 must read as thinking: {control:?}");
}

/// #686: a Pilot resting at any allowed turn still shows its nine silhouettes at 24 px (the #573 pixel squint), on
/// every look. Control: a rest at +15, inside searching's band, reads as the Pilot searching (held at +16).
#[test]
fn every_state_keeps_its_silhouette_at_every_rest() {
    use super::squint::{iou, mask_at, MAX_IOU, PX};
    let alike = |rest: f32| {
        let mut out = Vec::new();
        for look in 0..LOOKS.len() as u64 {
            let r = MarkSpec::from_seed(look).rest(rest).rig();
            let masks: Vec<(State, Vec<bool>)> = State::ALL.iter().map(|&st| (st, mask_at(&pose_base(&r, st, 0.0, true), PX))).collect();
            for (i, (sa, a)) in masks.iter().enumerate() {
                for (sb, b) in &masks[i + 1..] {
                    let o = iou(a, b);
                    if o > MAX_IOU {
                        out.push(format!("{} {sa:?}/{sb:?} {o:.2}", LOOKS[look as usize].name));
                    }
                }
            }
        }
        out
    };
    for rest in REST_STEPS {
        let a = alike(rest);
        assert!(a.is_empty(), "resting at {rest}: {} pairs share a silhouette: {a:#?}", a.len());
    }
    let control = alike(15.0);
    assert!(control.iter().any(|s| s.contains("Idle/Searching")), "a rest at +15 must read as searching: {control:?}");
}

/// The sizes a Pilot mark draws at, sidebar to hero.
const SIZES: [f32; 10] = [14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 44.0, 48.0, 56.0];

/// Every design of the roster (seed `i` draws look `i`) and the named presets.
fn every_look() -> Vec<MarkSpec> {
    let mut out: Vec<MarkSpec> = (0..LOOKS.len() as u64).map(MarkSpec::from_seed).collect();
    out.extend(presets().iter().map(|p| p.spec));
    out
}

/// Every pose a `px` mark of `spec` shows: each state's held frame and 36 frames of its loop, with the scale it draws
/// at (box units to px).
fn sized_poses(spec: &MarkSpec, px: f32) -> Vec<(State, f32, Pose, f32)> {
    let r = spec.rig().at_size(px);
    let k = px / 48.0 * super::paint::fill_scale(&r);
    let mut out = Vec::new();
    for st in State::ALL {
        out.push((st, -1.0, pose(&r, st, 0.0, true), k));
        for i in 0..36 {
            let t = i as f32 * 25.0;
            out.push((st, t, pose(&r, st, t, false), k));
        }
    }
    out
}

/// The gaps between neighbouring slices of a pose, in px.
fn neighbour_gaps(pose: &Pose, k: f32) -> Vec<f32> {
    pose.bars.windows(2).map(|w| w[0].gap(&w[1]) * k).collect()
}

/// Owner: the marks "look buggy" in the sidebar and the states rows: at 20 px the master's 12 unit gap is about 1 px
/// and the slices merge. At every size and in every state and frame neighbouring slices stay 1.5 px apart at 1x.
#[test]
fn slices_never_touch_at_any_size_or_frame() {
    for s in every_look() {
        for px in SIZES {
            for (st, t, pose, k) in sized_poses(&s, px) {
                for (i, g) in neighbour_gaps(&pose, k).into_iter().enumerate() {
                    assert!(g >= 1.5 - 1e-3, "{} at {px} px, {st:?} at {t} ms: slices {i} and {} are {g:.2} px apart", look_of(&s).name, i + 1);
                }
            }
        }
    }
}

/// The two gaps of a three-slice design are equal (within 0.25 px) at every size, state and frame.
#[test]
fn the_two_gaps_are_equal() {
    for s in every_look().into_iter().filter(|s| look_of(s).slices.len() == 3) {
        for px in SIZES {
            for (st, t, pose, k) in sized_poses(&s, px) {
                let g = neighbour_gaps(&pose, k);
                assert!((g[0] - g[1]).abs() <= 0.25, "{} at {px} px, {st:?} at {t} ms: gaps {:.2} and {:.2} px", look_of(&s).name, g[0], g[1]);
            }
        }
    }
}

/// Thinning never adds or drops a slice: a three-slice design shows three in every state and frame.
#[test]
fn three_slices_in_every_state() {
    for s in every_look() {
        let n = look_of(&s).slices.len();
        for px in SIZES {
            for (st, t, pose, _) in sized_poses(&s, px) {
                assert_eq!(pose.bars.len(), n, "{} at {px} px, {st:?} at {t} ms", look_of(&s).name);
            }
        }
    }
    assert_eq!(LOOKS[0].slices.len(), 3, "the approved face is three slices");
}

/// The eyes stay wholly inside the face slice at every size, with the paint's eye floor (`EYE_MIN_PX`) applied.
#[test]
fn eyes_inside_the_middle_slice_at_every_size() {
    for s in every_look() {
        for px in SIZES {
            let r = s.rig().at_size(px);
            let k = px / 48.0 * super::paint::fill_scale(&r);
            for e in r.eyes.rest() {
                let e = if e.r * k * 2.0 < super::paint::EYE_MIN_PX { Capsule::new(e.a, e.b, super::paint::EYE_MIN_PX / 2.0 / k) } else { e };
                assert!(r.bars[r.face].contains(&e, 0.0), "{} at {px} px: an eye leaves the face slice", look_of(&s).name);
            }
        }
    }
}

/// An eye as the paint draws it at scale `k`: never thinner than `EYE_MIN_PX`.
fn drawn_eye(e: &Capsule, k: f32) -> Capsule {
    if e.r * k * 2.0 < super::paint::EYE_MIN_PX {
        Capsule::new(e.a, e.b, super::paint::EYE_MIN_PX / 2.0 / k)
    } else {
        *e
    }
}

/// Every design at rest and at the widest turns (Scout's 25 degrees, Reviewer's 30), and the presets.
fn every_look_turned() -> Vec<MarkSpec> {
    let mut out = every_look();
    for r in [25.0, 30.0, -7.0] {
        out.extend((0..LOOKS.len() as u64).map(|s| MarkSpec::from_seed(s).rest(r)));
    }
    out
}

/// Review of #1281: the thinned face slice kept the full size eye scale, so thinking's look up, error's drop and
/// working's dashes crossed the slice edge at 14 to 28 px. In every state, held frame and loop frame the eyes, as
/// drawn, stay inside the face slice.
#[test]
fn eyes_inside_the_middle_slice_in_every_state_and_frame() {
    let mut bad = Vec::new();
    for s in every_look_turned() {
        let r = s.rig();
        for px in SIZES {
            for (st, t, pose, k) in sized_poses(&s, px) {
                if pose.eyes.iter().any(|e| !pose.bars[r.face].contains(&drawn_eye(e, k), 0.0)) {
                    bad.push(format!("{} rest {} at {px} px, {st:?} at {t} ms", look_of(&s).name, s.rest_deg()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} poses put an eye over the face slice edge, first: {:?}", bad.len(), &bad[..bad.len().min(12)]);
}

/// Review of #1281: a state change blends two poses; a turned rest (25 or 30 degrees) blending into an upright state
/// cut the corner and drew the slices closer than the gap. Every blend between every pair of states, sampled through
/// the change at several loop positions, keeps neighbouring slices 1.5 px apart.
#[test]
fn slices_never_touch_during_blends() {
    let mut bad = Vec::new();
    for s in every_look_turned() {
        for px in SIZES {
            let r = s.rig().at_size(px);
            let k = px / 48.0 * super::paint::fill_scale(&r);
            for since in [0.0, 225.0, 450.0, 675.0] {
                for from in State::ALL {
                    for to in State::ALL.into_iter().filter(|&to| to != from) {
                        for j in 1..8 {
                            let t = since + BLEND_MS * j as f32 / 8.0;
                            let pose = pose_blended(&r, from, to, since, t, false);
                            if let Some(g) = neighbour_gaps(&pose, k).into_iter().find(|&g| g < 1.5 - 1e-3) {
                                bad.push(format!("{} rest {} at {px} px, {from:?} to {to:?} {j}/8: {g:.2} px", look_of(&s).name, s.rest_deg()));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} blend frames bring two slices under 1.5 px, first: {:?}", bad.len(), &bad[..bad.len().min(12)]);
}

/// Review of #1281: the four-slice Quad at 14 px thinned one slice beside the face to a hairline while the slice past
/// it stayed thicker. Slices thin evenly (every slice but the face keeps one share of its master thickness), none under
/// 1 px, and the gap holds after the floor.
#[test]
fn quad_thins_evenly_at_14_px() {
    for s in every_look() {
        for px in SIZES {
            let r = s.rig().at_size(px);
            let l = look_of(&s);
            let k = px / 48.0 * super::paint::fill_scale(&r);
            let shares: Vec<f32> = (0..l.slices.len()).filter(|&i| i != l.face).map(|i| r.bars[i].thickness() / s.rig().bars[i].thickness()).collect();
            let (lo, hi) = shares.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
            assert!(hi - lo <= 0.01, "{} at {px} px: slices thin unevenly, shares {shares:?}", l.name);
            for (i, b) in r.bars.iter().enumerate() {
                assert!(b.thickness() * k >= 1.0 - 1e-3, "{} at {px} px: slice {i} is {:.2} px thick", l.name, b.thickness() * k);
            }
            for (i, g) in r.bars.windows(2).map(|w| w[0].gap(&w[1]) * k).enumerate() {
                assert!(g >= 1.5 - 1e-3, "{} at {px} px: slices {i} and {} are {g:.2} px apart", l.name, i + 1);
            }
        }
    }
}

/// Owner, Nov 17: Pilot motion is the person's switch. Off holds every mark still (as Reduce motion does); on hands
/// the choice back to the OS setting.
#[gpui::test]
fn pilot_motion_off_holds_marks_still(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(false);
        assert!(!super::still(cx), "nothing set: marks move");
        super::set_pilot_motion(false, cx);
        assert!(super::still(cx), "Pilot motion off: still");
        super::set_pilot_motion(true, cx);
        assert!(!super::still(cx), "back on: they move");
        cx.set_reduce_motion(true);
        assert!(super::still(cx), "the OS's Reduce motion still wins");
    });
}
