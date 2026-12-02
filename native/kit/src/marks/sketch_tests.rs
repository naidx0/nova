//! Draw your own Pilot (docs/pilot-states-plan.md slice 6): strokes on the pad become a body the validator takes.

use super::body::{self, P};
use super::sketch::{self, DRAW_MORE, NO_EYES, TOO_THIN};

/// A closed loop round (cx, cy) with radius `r(angle)`, `n` points, drawn as a person would: one stroke.
fn loop_of(cx: f32, cy: f32, n: usize, r: impl Fn(f32) -> (f32, f32)) -> Vec<P> {
    (0..n)
        .map(|k| {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let (rx, ry) = r(a);
            // Trig in f64, rounded once: the same points on every OS (the platforms' f32 sine and cosine differ).
            let (c, s) = ((a as f64).cos() as f32, (a as f64).sin() as f32);
            (cx + rx * c, cy + ry * s)
        })
        .collect()
}

/// A shaky hand: deterministic noise of up to `amp` units on every point, independent from point to point. An integer
/// hash, not `sin`: the same specimen on every OS (Windows' f32 sine drew a different hand than the Mac's).
fn shaky(pts: &[P], amp: f32) -> Vec<P> {
    let noise = |k: u32| {
        let mut h = k.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        (h >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };
    pts.iter()
        .enumerate()
        .map(|(k, &(x, y))| {
            let k = k as u32;
            (x + amp * noise(2 * k), y + amp * noise(2 * k + 1))
        })
        .collect()
}

/// How far the points stray from a circle round their box's centre: the RMS of each radius off the mean, as a share.
fn roughness(pts: &[P]) -> f32 {
    let (x0, y0, x1, y1) = body::bounds(&[pts.to_vec()]);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let rs: Vec<f32> = pts
        .iter()
        .map(|&(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt())
        .collect();
    let mean = rs.iter().sum::<f32>() / rs.len() as f32;
    (rs.iter().map(|r| ((r - mean) / mean).powi(2)).sum::<f32>() / rs.len() as f32).sqrt()
}

fn body_of(strokes: &[Vec<P>]) -> body::Body {
    let d = sketch::definition(strokes, "Drawn").expect("a body");
    body::validate(&d).expect("the validator takes it")
}

#[test]
fn a_shaky_circle_becomes_a_smooth_centred_body_with_eyes() {
    let circle = shaky(&loop_of(48.0, 52.0, 90, |_| (30.0, 30.0)), 2.5);
    let b = body_of(std::slice::from_ref(&circle));
    assert!(
        b.id.starts_with(sketch::ID_PREFIX),
        "never a gallery id: {}",
        b.id
    );
    let (x0, y0, x1, y1) = body::bounds(&b.polys);
    assert!(
        x0 >= 10.0 && y0 >= 10.0 && x1 <= 90.0 && y1 <= 90.0,
        "fitted inside the box: {:?}",
        (x0, y0, x1, y1)
    );
    assert!(
        (x1 - x0).max(y1 - y0) >= 74.0,
        "fitted to the box, not left at the drawn size: {:?}",
        (x0, y0, x1, y1)
    );
    assert!(
        ((x0 + x1) / 2.0 - 50.0).abs() < 1.0 && ((y0 + y1) / 2.0 - 50.0).abs() < 1.0,
        "centred"
    );
    // Smooth: the outline strays from a circle less than half as much as the hand did (2.5 units of noise on a 30
    // radius is about 5% RMS).
    let pts: Vec<P> = b.polys.iter().flatten().copied().collect();
    let (drawn, made) = (roughness(&circle), roughness(&pts));
    assert!(drawn > 0.03, "the specimen is shaky: {drawn:.3}");
    assert!(
        made < 0.5 * drawn,
        "the shake is smoothed out: {drawn:.3} drawn, {made:.3} made"
    );
    assert!(body::eyes_inside(&b.polys, &b.eyes), "the eyes sit inside");
    assert!(
        (b.eyes.x - 50.0).abs() < 2.0,
        "the eyes centred on the shape: {:?}",
        b.eyes
    );
    // The same drawing makes the same definition.
    assert_eq!(
        sketch::definition(std::slice::from_ref(&circle), "Drawn"),
        sketch::definition(&[circle], "Drawn")
    );
}

#[test]
fn the_eyes_go_on_the_widest_part_not_the_stem() {
    // A mushroom: a wide cap (y 15..45) on a narrow stem (x 40..60, down to y 90), drawn clockwise as one line.
    let mut line = Vec::new();
    let edge = |a: P, b: P, n: usize| {
        (0..n).map(move |k| {
            (
                a.0 + (b.0 - a.0) * k as f32 / n as f32,
                a.1 + (b.1 - a.1) * k as f32 / n as f32,
            )
        })
    };
    for (a, b) in [
        ((10.0, 15.0), (90.0, 15.0)),
        ((90.0, 15.0), (90.0, 45.0)),
        ((90.0, 45.0), (60.0, 45.0)),
        ((60.0, 45.0), (60.0, 90.0)),
        ((60.0, 90.0), (40.0, 90.0)),
        ((40.0, 90.0), (40.0, 45.0)),
        ((40.0, 45.0), (10.0, 45.0)),
        ((10.0, 45.0), (10.0, 15.0)),
    ] {
        line.extend(edge(a, b, 20));
    }
    let b = body_of(&[line]);
    // Fitted: the 80 unit width spans 76, so the cap ends at about 50 + (45 - 52.5) * 0.95 = 42.9.
    assert!(
        b.eyes.y < 42.0,
        "the eyes sit in the cap, where it is widest: {:?}",
        b.eyes
    );
    assert!(
        b.eyes.spacing >= 14.0,
        "spread across the wide cap: {:?}",
        b.eyes
    );
}

#[test]
fn lifting_the_pen_and_going_on_continues_the_same_line() {
    let circle = loop_of(50.0, 50.0, 80, |_| (32.0, 26.0));
    let (a, b) = circle.split_at(37);
    assert_eq!(
        sketch::definition(&[a.to_vec(), b.to_vec()], "Drawn"),
        sketch::definition(&[circle], "Drawn")
    );
}

#[test]
fn a_small_drawing_is_scaled_up_and_a_dot_or_a_line_is_refused() {
    // Drawn small (radius 9, a line 57 long) it still fills the box.
    let small = body_of(&[loop_of(30.0, 70.0, 40, |_| (9.0, 9.0))]);
    let (x0, _, x1, _) = body::bounds(&small.polys);
    assert!(x1 - x0 >= 74.0, "scaled up: {}", x1 - x0);
    // A dot, a tap, nothing: draw more.
    assert_eq!(sketch::definition(&[], "Drawn"), Err(DRAW_MORE.into()));
    assert_eq!(
        sketch::definition(&[vec![(50.0, 50.0)]], "Drawn"),
        Err(DRAW_MORE.into())
    );
    assert_eq!(
        sketch::definition(&[loop_of(50.0, 50.0, 20, |_| (4.0, 4.0))], "Drawn"),
        Err(DRAW_MORE.into())
    );
    // A stroke across the pad and back: no fill to hold eyes.
    let line: Vec<P> = (0..40)
        .map(|k| (10.0 + 2.0 * k as f32, 50.0 + (k % 2) as f32))
        .collect();
    assert_eq!(sketch::definition(&[line], "Drawn"), Err(TOO_THIN.into()));
    // Points that are not numbers are dropped, not drawn.
    let mut nan = loop_of(50.0, 50.0, 60, |_| (30.0, 30.0));
    nan.insert(10, (f32::NAN, 3.0));
    assert_eq!(
        sketch::definition(&[nan], "Drawn"),
        sketch::definition(&[loop_of(50.0, 50.0, 60, |_| (30.0, 30.0))], "Drawn")
    );
}

#[test]
fn the_name_is_trimmed_to_what_the_validator_takes() {
    let circle = vec![loop_of(50.0, 50.0, 60, |_| (30.0, 30.0))];
    let named = |n: &str| {
        body::validate(&sketch::definition(&circle, n).unwrap())
            .unwrap()
            .name
    };
    assert_eq!(named("  Pebble  "), "Pebble");
    assert_eq!(named("<b>Bo</b>"), "bBo/b");
    assert_eq!(named("   "), "Drawn");
    assert_eq!(named(&"x".repeat(60)).chars().count(), 40);
}

/// Every drawing either becomes a body the validator takes, with its eyes inside, or is refused with one of the
/// three lines; never a definition the validator throws out. The set: ellipses from round to flat, stars from three to
/// nine points, wobbly blobs, each drawn shaky and clean.
#[test]
fn every_drawing_validates_or_says_what_to_change() {
    let mut shapes: Vec<(String, Vec<P>)> = Vec::new();
    for (i, aspect) in [1.0f32, 0.8, 0.6, 0.45, 0.3, 0.2, 0.1]
        .into_iter()
        .enumerate()
    {
        shapes.push((
            format!("ellipse {aspect}"),
            loop_of(50.0, 50.0, 70, |_| (36.0, 36.0 * aspect)),
        ));
        shapes.push((
            format!("tall ellipse {aspect}"),
            loop_of(50.0, 50.0, 70 + i, |_| (36.0 * aspect, 36.0)),
        ));
    }
    for points in 3..=9 {
        let n = points * 12;
        shapes.push((
            format!("star {points}"),
            loop_of(50.0, 50.0, n, |a| {
                let r = if ((a / std::f32::consts::TAU * points as f32 * 2.0).floor() as i32) % 2
                    == 0
                {
                    38.0
                } else {
                    18.0
                };
                (r, r)
            }),
        ));
    }
    for seed in 0..6 {
        shapes.push((
            format!("blob {seed}"),
            loop_of(50.0, 50.0, 80, |a| {
                let r = 28.0
                    + 7.0 * (a * (2.0 + seed as f32)).sin()
                    + 4.0 * (a * 5.0 + seed as f32).cos();
                (r, r)
            }),
        ));
    }
    let (mut made, mut refused) = (0, 0);
    for (name, pts) in &shapes {
        for drawn in [pts.clone(), shaky(pts, 1.5)] {
            match sketch::definition(&[drawn], "Drawn") {
                Ok(d) => {
                    let b = body::validate(&d)
                        .unwrap_or_else(|e| panic!("{name}: the validator refused {e:?}"));
                    assert!(body::eyes_inside(&b.polys, &b.eyes), "{name}: eyes inside");
                    made += 1;
                }
                Err(e) => {
                    assert!(
                        [DRAW_MORE, TOO_THIN, NO_EYES].contains(&e.as_str()),
                        "{name}: one of the three lines, got {e}"
                    );
                    refused += 1;
                }
            }
        }
    }
    // Both exits are taken: the flattest ellipses are refused, the round shapes are made.
    assert!(made >= 30 && refused >= 2, "made {made}, refused {refused}");
}
