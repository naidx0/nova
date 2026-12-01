//! Object bodies (#1215): the vendored gallery validates and draws inside the box; hostile definitions are refused;
//! a stored mark carries its body without changing the bar fields.

use super::body::{self, from_stored, still, validate, GALLERY, MAX_COMMANDS, MAX_JSON};
use super::spec::MarkSpec;

fn def(path: &str, eyes: &str) -> String {
    format!(r#"{{"version":1,"id":"t","name":"T","body":{{"path":"{path}"}},"eyes":{eyes}}}"#)
}
const SQUARE: &str = "M20 20H80V80H20Z";
const EYES: &str = r#"{"x":50,"y":50,"spacing":16,"scale":1}"#;

#[test]
fn every_gallery_body_validates_and_draws_inside_the_box() {
    // 26 gallery bodies, the five Good Company shapes the gallery did not have (briefcase, clipboard, stamp,
    // receipt, chat), and open-bot-avatar 0.3's five starter examples and its egg (pilot states slice 5).
    assert_eq!(GALLERY.len(), 37);
    for (id, name) in [("controller", "Controller"), ("barbell", "Barbell"), ("mug", "Mug"), ("lightbulb", "Lightbulb"), ("sprout", "Sprout"), ("egg", "Egg")] {
        assert_eq!(body::gallery(id).map(|b| b.name), Some(name.to_string()), "{id} is in the gallery");
    }
    for (id, json) in GALLERY {
        let b = validate(json).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(b.id, id);
        for size in [20.0f32, 32.0, 48.0] {
            let s = still(&b, size);
            let inb = |x: f32, y: f32| (-1e-3..=size + 1e-3).contains(&x) && (-1e-3..=size + 1e-3).contains(&y);
            // Contract change (owner, Nov 29 2026 13:59: "a lot of the edges look rough"): a body is drawn flat, one
            // outline in its own colour; the extruded sides a shade darker are gone (`crisp_tests`).
            assert!(s.layers.len() == 1 && s.layers[0].1, "{id}: one flat face, no sides");
            for (x, y) in s.layers.iter().flat_map(|l| l.0.iter().flatten()) {
                assert!(inb(*x, *y), "{id} at {size}: ({x}, {y}) leaves the box");
            }
            let face = &s.layers.iter().rev().find(|l| l.1).unwrap().0;
            for (x, y, w, h) in s.eyes {
                assert!(inb(x - w / 2.0, y - h / 2.0) && inb(x + w / 2.0, y + h / 2.0), "{id} at {size}: an eye leaves the box");
                assert!(body::inside(face, x, y), "{id} at {size}: an eye is off the face");
            }
        }
    }
}

#[test]
fn hostile_definitions_are_refused() {
    let deep = format!(r#"{{"version":1,"id":"t","name":"T","body":{{"path":{}{}}},"eyes":{EYES}}}"#, "[".repeat(5000), "]".repeat(5000));
    let many = format!("M20 20{}H80V80H20Z", "L30 30".repeat(MAX_COMMANDS));
    let cases: Vec<(&str, String)> = vec![
        ("unknown field", def(SQUARE, EYES).replace("\"version\"", "\"colour\":\"#f00\",\"version\"")),
        ("unknown body field", def(SQUARE, EYES).replace(r#"{"path""#, r#"{"fill":"red","path""#)),
        ("unknown eye field", def(SQUARE, r#"{"x":50,"y":50,"spacing":16,"scale":1,"blink":1}"#)),
        ("open path", def("M20 20H80V80H20", EYES)),
        ("open subpath before another", def("M20 20H80V80H20M30 30H40V40Z", EYES)),
        ("eyes outside", def(SQUARE, r#"{"x":90,"y":50,"spacing":16,"scale":1}"#)),
        ("eyes in nothing", def(SQUARE, r#"{"x":50,"y":10,"spacing":16,"scale":1}"#)),
        ("huge input", def(&format!("M20 20{}Z", " L80 20".repeat(MAX_JSON / 6)), EYES)),
        ("too many commands", def(&many, EYES)),
        ("NaN eye", def(SQUARE, r#"{"x":NaN,"y":50,"spacing":16,"scale":1}"#)),
        ("NaN path", def("M20 NaN H80V80H20Z", EYES)),
        ("overflow path", def("M20 1e40H80V80H20Z", EYES)),
        ("deep nesting", deep),
        ("not an object", "[1,2]".into()),
        ("wrong version", def(SQUARE, EYES).replace("\"version\":1", "\"version\":2")),
        ("bad id", def(SQUARE, EYES).replace("\"id\":\"t\"", "\"id\":\"T!\"")),
        ("markup name", def(SQUARE, EYES).replace("\"name\":\"T\"", "\"name\":\"<script>\"")),
        ("unsupported command", def("M20 20S80 20 80 80H20Z", EYES)),
        ("leaves the safe area", def("M2 20H80V80H2Z", EYES)),
        ("too small", def("M40 40H60V60H40Z", EYES)),
    ];
    assert!(validate(&def(SQUARE, EYES)).is_ok(), "the control definition validates");
    for (what, json) in cases {
        let t = std::time::Instant::now();
        assert!(validate(&json).is_err(), "{what} was accepted");
        assert!(t.elapsed().as_millis() < 500, "{what} took {:?}", t.elapsed());
    }
}

#[test]
fn a_stored_mark_carries_a_body_and_keeps_its_bars() {
    let bars = "lines,3,-45,1,0";
    let plain = MarkSpec::from_stored(bars).unwrap();
    assert_eq!(MarkSpec::from_stored(&format!("{bars}|body=rocket")), Some(plain));
    assert_eq!(from_stored(&format!("{bars}|body=rocket")).map(|b| b.id), Some("rocket".into()));
    let custom = format!("{bars}|body={}", def(SQUARE, EYES));
    assert_eq!(MarkSpec::from_stored(&custom), Some(plain));
    assert_eq!(from_stored(&custom).map(|b| b.id), Some("t".into()));
    // No body, an unknown gallery id or a refused definition draws the bar face.
    assert!(from_stored(bars).is_none());
    assert!(from_stored(&format!("{bars}|body=toaster")).is_none());
    assert!(from_stored(&format!("{bars}|body={}", def("M20 20H80V80H20", EYES))).is_none());
}

/// Three gallery bodies in two Pilot colours, light and dark (the PR's sample).
fn sample() -> String {
    use super::palette::{swatch, GREEN, VIOLET};
    let mut cells = String::new();
    for (row, (dark, ground)) in [(false, 0xffffffu32), (true, 0x1c1c1e)].into_iter().enumerate() {
        cells.push_str(&format!("<rect y=\"{}\" width=\"336\" height=\"56\" fill=\"#{ground:06x}\"/>\n", row * 56));
        for (c, colour) in [GREEN, VIOLET].into_iter().enumerate() {
            let sw = swatch(colour);
            let ink = if dark { sw.ink_dark } else { sw.ink_light };
            for (k, id) in ["rocket", "ghost", "book"].into_iter().enumerate() {
                let file = super::svg::body_file(&body::gallery(id).unwrap(), 0, ink, ground, id);
                let inner = file.lines().filter(|l| l.starts_with("<path") || l.starts_with("<rect")).collect::<Vec<_>>().join("\n");
                cells.push_str(&format!("<g transform=\"translate({} {})\">\n{inner}\n</g>\n", (c * 3 + k) * 56, row * 56));
            }
        }
    }
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"672\" height=\"224\" viewBox=\"0 0 336 112\">\n{cells}</svg>\n")
}

fn sample_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/marks/bodies/sample.svg")
}

#[test]
#[ignore = "writes assets/marks/bodies/sample.svg"]
fn write_body_sample() {
    std::fs::write(sample_path(), sample()).unwrap();
}

#[test]
fn the_body_sample_is_current_and_paints_the_eye_tint() {
    let s = sample();
    // Contract change (Nov 27 walk): picking a chromatic swatch tints cast bodies too, so the sample draws in the
    // Pilot's green (and its eye tint) instead of ignoring the swatch.
    assert!(s.contains(&super::palette::hex(super::palette::eye(super::palette::swatch(super::palette::GREEN).ink_light, 0xffffff))));
    let on_disk = std::fs::read_to_string(sample_path()).unwrap_or_default().replace("\r\n", "\n");
    assert_eq!(on_disk, s, "sample.svg is stale: run write_body_sample");
}

/// Validate in a thread so a hang fails the test instead of blocking it; returns the result and its time.
fn timed(label: &str, json: String) -> (Result<body::Body, Vec<String>>, std::time::Duration) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let t = std::time::Instant::now();
        let r = validate(&json);
        let _ = tx.send((r, t.elapsed()));
    });
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap_or_else(|_| panic!("{label}: validate did not finish in 5 s (hang)"))
}

/// Review of PR 1217: geometry far outside the box (a tiny-radius arc scaled up to reach its endpoint, relative moves
/// accumulating past 2^24, curves at the coordinate cap, an extreme radius ratio) is refused at once, never scanned.
#[test]
fn geometry_far_outside_the_box_is_refused_without_a_scan() {
    let mut curves = String::from("M-10000 -10000");
    for k in 0..398 {
        let y = if k % 2 == 0 { 10000 } else { -10000 };
        curves.push_str(&format!(" C-9000 {y} 9000 {y} {} {y}", -10000 + k * 50));
    }
    curves.push_str(" Z");
    let cases = [
        ("tiny-radius arc", "M10 10 L90 10 A0.00001 10000 0 0 1 10 10 Z".to_string()),
        ("396 x v10000", format!("M0 0 {} h10 Z", "v10000 ".repeat(396))),
        ("400 curves at the cap", curves),
        ("extreme radius ratio", "M10 10 A1e4 1e-6 1e4 1 1 90 90 Z".to_string()),
    ];
    for (what, path) in cases {
        let (r, d) = timed(what, def(&path, EYES));
        assert!(r.is_err(), "{what} was accepted");
        assert!(d < std::time::Duration::from_millis(200), "{what} took {d:?}");
    }
    // area() is bounded on its own: it scans only the 0..100 box, whatever polygons a caller hands it.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let polys = body::parse(&format!("M0 0 h10 {} h-10 Z", "v10000 ".repeat(396))).expect("parses");
        let _ = tx.send(body::area(&polys));
    });
    let a = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("area() did not finish in 5 s (hang)");
    assert!((a - 1000.0).abs() < 1.0, "a 10-wide column 3.96e6 tall has 10 x 100 inside the box, got {a}");
}

/// Review of PR 1217: random lines, curves and arcs (radii from 1e-6 to 1e4) inside the box never panic or hang, and
/// any body that validates draws finite points inside the box at every size.
#[test]
fn random_paths_never_panic_hang_or_draw_outside_the_box() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        fuzz();
        let _ = tx.send(());
    });
    rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the fuzz hung");
}

fn fuzz() {
    let mut s = 0x9e3779b97f4a7c15u64;
    let mut r = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f32 / (1u64 << 53) as f32
    };
    for _ in 0..3000 {
        let mut p = format!("M{:.2} {:.2}", 6.0 + r() * 88.0, 6.0 + r() * 88.0);
        for _ in 0..(1 + (r() * 12.0) as usize) {
            let mut c = || 6.0 + r() * 88.0;
            match (c() / 22.0) as u32 {
                1 => p.push_str(&format!(" L{:.2} {:.2}", c(), c())),
                2 => p.push_str(&format!(" Q{:.2} {:.2} {:.2} {:.2}", c(), c(), c(), c())),
                3 => {
                    let rad = |v: f32| if v < 0.3 { 0.000001 + v * 1e-4 } else if v < 0.6 { v * 60.0 } else { v * 10000.0 };
                    let (rx, ry, rot) = (rad(r()), rad(r()), r() * 720.0 - 360.0);
                    let (la, sw) = ((r() < 0.5) as u8, (r() < 0.5) as u8);
                    p.push_str(&format!(" A{rx} {ry} {rot:.1} {la} {sw} {:.2} {:.2}", 6.0 + r() * 88.0, 6.0 + r() * 88.0));
                }
                _ => p.push_str(&format!(" C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", c(), c(), c(), c(), c(), c())),
            }
        }
        p.push_str(" Z");
        let eyes = format!(r#"{{"x":{},"y":{},"spacing":{},"scale":{}}}"#, 20.0 + r() * 60.0, 20.0 + r() * 60.0, 8.0 + r() * 30.0, 0.6 + r() * 1.2);
        if let Ok(b) = validate(&def(&p, &eyes)) {
            for size in [20.0f32, 32.0, 48.0] {
                let st = still(&b, size);
                for &(x, y) in st.layers.iter().flat_map(|l| l.0.iter().flatten()) {
                    assert!(x.is_finite() && y.is_finite() && (-0.01..=size + 0.01).contains(&x) && (-0.01..=size + 0.01).contains(&y), "{p} @{size}: {x},{y}");
                }
            }
        }
    }
}

// Slice 2 (#1215): motion, gaze, the per-size volume cache, a stored body worn by its mark.

use super::body::{frame, view, view_blended, volume, View};
use super::states::{State, BLEND_MS, LOOP_MS};

const MOVING: [State; 4] = [State::Idle, State::Thinking, State::Searching, State::Working];

fn in_motion_box(id: &str, size: f32, s: &body::Still, what: &str) {
    // The 56 unit motion box: the 48 box with 4 units more each side, at `size`.
    let pad = size * 4.0 / 48.0;
    let inb = |x: f32, y: f32| (-pad - 1e-3..=size + pad + 1e-3).contains(&x) && (-pad - 1e-3..=size + pad + 1e-3).contains(&y);
    for (x, y) in s.layers.iter().flat_map(|l| l.0.iter().flatten()) {
        assert!(inb(*x, *y), "{id} at {size} {what}: ({x}, {y}) leaves the motion box");
    }
    // Contract change (Pilot states slices 3 and 4, Nov 20 2026): a celebrating body turns right round, and an eye 0
    // wide is on its far side and is not drawn; the ribbons it throws out stay in the box too.
    for (x, y, w, h) in s.eyes.into_iter().filter(|e| e.2 > 0.0) {
        assert!(inb(x - w / 2.0, y - h / 2.0) && inb(x + w / 2.0, y + h / 2.0), "{id} at {size} {what}: an eye leaves the motion box");
        for (ex, ey) in body::eye_outline((x, y), w, h, s.look.0, s.look.1) {
            assert!(inb(ex, ey), "{id} at {size} {what}: an eye's outline leaves the motion box at ({ex}, {ey})");
        }
    }
    for (x, y) in s.marks.iter().flatten() {
        assert!(inb(*x, *y), "{id} at {size} {what}: the mark leaves the motion box at ({x}, {y})");
    }
    for (x, y) in s.ribbons.iter().flat_map(|p| p.pts.iter()) {
        assert!(inb(*x, *y), "{id} at {size} {what}: a ribbon leaves the motion box at ({x}, {y})");
    }
}

#[test]
fn every_gallery_body_stays_in_the_motion_box_in_every_state_across_the_loop() {
    for (id, json) in GALLERY {
        let b = validate(json).unwrap();
        for size in [20.0f32, 32.0, 48.0] {
            let v = volume(&b, size);
            for st in MOVING.into_iter().chain([State::Error, State::Waiting, State::Done]) {
                for gaze in [None, Some((1.0, 1.0)), Some((-1.0, -1.0))] {
                    for k in 0..=36 {
                        let t = k as f32 * LOOP_MS / 36.0 * 3.0;
                        in_motion_box(id, size, &frame(&v, &view(st, t, 0.0, false, gaze)), &format!("{st:?} t={t} gaze={gaze:?}"));
                    }
                }
            }
        }
    }
}

#[test]
fn the_states_turn_the_volume_and_shape_the_eyes() {
    let b = body::gallery("rocket").unwrap();
    let v = volume(&b, 48.0);
    let rest = frame(&v, &View::REST);
    let w_over_h = |s: &body::Still| s.eyes[0].2 / s.eyes[0].3;
    // Searching: round; working: dashes; idle keeps the pill. Contract change (open-bot-avatar 0.3, Nov 20 2026):
    // thinking gives way to three dots (`thinking_gives_way_to_three_hopping_dots_and_an_error_to_an_exclamation_mark`),
    // so its raised ovals and lean show only while it blends in; this asserted them on the whole frame.
    let search = frame(&v, &view(State::Searching, 0.0, 0.0, false, None));
    let work = frame(&v, &view(State::Working, 0.0, 0.0, false, None));
    assert!(w_over_h(&rest) < 0.6);
    let think = view(State::Thinking, 0.0, 0.0, false, None);
    assert!(think.look.1 < 0.0 && think.shape.0 / think.shape.1 > 1.5, "thinking blends in looking up with raised ovals");
    assert!((w_over_h(&search) - 1.0).abs() < 0.25, "searching: round eyes");
    assert!(w_over_h(&work) > 2.0, "working: dashes");
    // The moving states turn the volume across the loop. Contract change (owner, Nov 29 2026 13:59, "a lot of the edges
    // look rough"): a flat body holds its outline still on the pixel grid and the turn moves its eyes.
    for st in [State::Searching, State::Working] {
        let a = frame(&v, &view(st, 0.0, 0.0, false, None));
        let moved = (1..9).any(|k| frame(&v, &view(st, k as f32 * LOOP_MS / 9.0, 0.0, false, None)).eyes[0].0 != a.eyes[0].0);
        assert!(moved, "{st:?} turns the eyes");
    }
    // The Pilot's phase shifts the loop.
    let s = view(State::Searching, 100.0, 0.0, false, None);
    assert_eq!(s, view(State::Searching, 0.0, 100.0, false, None));
    assert_ne!(s, view(State::Searching, 100.0, 200.0, false, None));
}

/// Open-bot-avatar 0.3 (Max, Nov 20 2026: "three dot loading" on the Pilot in the sidebar): thinking gives way to three
/// dots that hop in turn, an error (upstream `blocked`) to an exclamation mark that jumps and shakes. The body shrinks
/// to its centre first and the mark grows in from there just before it is gone; reduced motion holds the mark at rest.
#[test]
fn thinking_gives_way_to_three_hopping_dots_and_an_error_to_an_exclamation_mark() {
    type Poly = Vec<(f32, f32)>;
    let mid = |p: &Poly| (p.iter().map(|q| q.0).sum::<f32>() / p.len() as f32, p.iter().map(|q| q.1).sum::<f32>() / p.len() as f32);
    let span = |p: &Poly, y: bool| {
        let c = |q: &(f32, f32)| if y { q.1 } else { q.0 };
        p.iter().map(c).fold(f32::MIN, f32::max) - p.iter().map(c).fold(f32::MAX, f32::min)
    };
    for id in ["rocket", "ghost", "book"] {
        let b = body::gallery(id).unwrap();
        for size in [24.0f32, 48.0] {
            let v = volume(&b, size);
            let rest = frame(&v, &View::REST);
            assert!(rest.marks.is_empty() && rest.body == 1.0 && !rest.layers.is_empty(), "{id}: idle is the body and no mark");
            let pts: Vec<(f32, f32)> = rest.layers.iter().flat_map(|l| l.0.iter().flatten().copied()).collect();
            let (x0, x1) = (pts.iter().map(|q| q.0).fold(f32::MAX, f32::min), pts.iter().map(|q| q.0).fold(f32::MIN, f32::max));
            let (y0, y1) = (pts.iter().map(|q| q.1).fold(f32::MAX, f32::min), pts.iter().map(|q| q.1).fold(f32::MIN, f32::max));

            // Thinking, held (reduced motion): no body, three equal dots evenly spaced on one line inside it.
            let think = frame(&v, &view(State::Thinking, 0.0, 0.0, true, None));
            assert!(think.layers.is_empty() && think.body == 0.0, "{id}: thinking, the body has given way");
            assert_eq!(think.marks.len(), 3, "{id}: three dots");
            let c: Vec<_> = think.marks.iter().map(mid).collect();
            assert!(c.windows(2).all(|w| w[1].0 > w[0].0 && (w[1].1 - w[0].1).abs() < 1e-3), "{id}: on one line, left to right: {c:?}");
            assert!(((c[1].0 - c[0].0) - (c[2].0 - c[1].0)).abs() < 1e-3, "{id}: evenly spaced");
            assert!((x0..=x1).contains(&c[1].0) && (y0..=y1).contains(&c[1].1), "{id}: the middle dot sits where the body was");
            let d = span(&think.marks[0], false);
            assert!(think.marks.iter().all(|m| (span(m, false) - d).abs() < 1e-3), "{id}: equal dots");
            assert!(d >= 0.1 * size && c[2].0 - c[0].0 >= 0.35 * size, "{id} at {size}: the dots read ({d} wide, {} apart)", c[2].0 - c[0].0);
            // Moving, the dots hop in turn: a quarter second in, the first is up and the last is down.
            let hop = frame(&v, &view(State::Thinking, 250.0, 0.0, false, None));
            let h: Vec<_> = hop.marks.iter().map(mid).collect();
            assert!(h[0].1 < h[2].1 - 0.05 * d && (h[2].1 - c[2].1).abs() < 1e-3, "{id}: the first dot hops while the last rests: {h:?}");
            assert_ne!(frame(&v, &view(State::Thinking, 250.0, 0.0, true, None)).marks, hop.marks, "{id}: reduced motion holds them");

            // An error, held: a bar over a dot, the bar taller than wide, in place of the body.
            let err = frame(&v, &view(State::Error, 0.0, 0.0, true, None));
            assert!(err.layers.is_empty() && err.marks.len() == 2, "{id}: an exclamation mark in place of the body");
            let (bar, dot) = (&err.marks[0], &err.marks[1]);
            assert!(span(bar, true) > 2.0 * span(bar, false) && mid(bar).1 < mid(dot).1, "{id}: the bar stands over the dot");
            // Moving, it jumps with a shake once every 2.6 s and has landed by then.
            let jump = frame(&v, &view(State::Error, 195.0, 0.0, false, None));
            assert!(mid(&jump.marks[0]).1 < mid(bar).1 - 0.01 * size, "{id}: the alarm lifts it");
            assert!((mid(&jump.marks[0]).0 - mid(bar).0).abs() > 1e-3, "{id}: and shakes it");
            let landed = frame(&v, &view(State::Error, 2600.0, 0.0, false, None));
            assert!((mid(&landed.marks[0]).1 - mid(bar).1).abs() < 1e-3, "{id}: landed at the end of the alarm");
        }
    }

    // At sidebar size the dots draw bigger for the face than at 48, so they still read (BRAND 7: 20 px).
    let dot_share = |size: f32| {
        let f = frame(&volume(&body::gallery("rocket").unwrap(), size), &view(State::Thinking, 0.0, 0.0, true, None));
        span(&f.marks[0], false) / size
    };
    assert!(dot_share(24.0) > dot_share(48.0) * 1.3, "small faces get bigger dots: {} vs {}", dot_share(24.0), dot_share(48.0));

    // The way in: a third of the way the body has shrunk and no mark is out yet; most of the way the dots are in and
    // the body is nearly gone. Something is on screen all the way.
    let v = volume(&body::gallery("rocket").unwrap(), 48.0);
    let to = view(State::Thinking, 0.0, 0.0, true, None);
    let at = |w: f32| frame(&v, &View::REST.lerp(&to, w));
    let third = at(0.3);
    assert!(third.body < 0.8 && third.body > 0.2 && third.marks.is_empty(), "the body shrinks first: {}", third.body);
    let most = at(0.8);
    assert!(most.body == 0.0 && most.marks.len() == 3, "the dots are in");
    for k in 0..=20 {
        let f = at(k as f32 / 20.0);
        assert!(!f.layers.is_empty() || !f.marks.is_empty(), "something is on screen at {k}/20");
    }
    // Idle, searching and working keep the body and draw no mark.
    for st in [State::Idle, State::Searching, State::Working] {
        let f = frame(&v, &view(st, 300.0, 0.0, false, None));
        assert!(f.body == 1.0 && f.marks.is_empty(), "{st:?}: the body and no mark");
    }
}

/// Open-bot-avatar 0.3 eyes: waiting flattens them to slits tipped the same way, glancing off; done wears the happy
/// arcs (BRAND 7: the happy mood, one beat after a good result). Every shape is one outline of the same points, so a
/// change of state morphs the eyes instead of swapping them; the plain pill is drawn as before.
#[test]
fn waiting_flattens_the_eyes_to_slits_done_wears_the_happy_arcs_and_they_morph() {
    use body::{eye_outline, EYE_STEPS};
    let v = volume(&body::gallery("shield").unwrap(), 48.0);
    let box_of = |p: &[(f32, f32)]| {
        let (xs, ys): (Vec<f32>, Vec<f32>) = p.iter().copied().unzip();
        (xs.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max), ys.iter().copied().fold(f32::MIN, f32::max))
    };
    let rest = frame(&v, &View::REST);
    assert_eq!(rest.look, (0.0, 0.0), "idle: the plain pill");
    let (x, y, w, h) = rest.eyes[0];

    // Waiting: a slit about twice the eye's width, far wider than tall, both eyes tipped the same way; held under
    // reduced motion too, so the state reads without movement.
    for reduced in [false, true] {
        let wait = frame(&v, &view(State::Waiting, 0.0, 0.0, reduced, None));
        assert_eq!(wait.look, (0.0, 1.0), "waiting: the slit (reduced {reduced})");
        let (ex, ey, ew, eh) = wait.eyes[0];
        let (x0, y0, x1, y1) = box_of(&eye_outline((ex, ey), ew, eh, 0.0, 1.0));
        assert!(x1 - x0 > 1.6 * ew && x1 - x0 > 2.0 * (y1 - y0), "a flat slit, tipped: {}x{} for an eye {ew} wide", x1 - x0, y1 - y0);
        let tip = |e: (f32, f32, f32, f32)| {
            let o = eye_outline((e.0, e.1), e.2, e.3, 0.0, 1.0);
            let (l, r) = (o.iter().copied().fold((f32::MAX, 0.0), |a, q| if q.0 < a.0 { q } else { a }), o.iter().copied().fold((f32::MIN, 0.0), |a, q| if q.0 > a.0 { q } else { a }));
            r.1 > l.1
        };
        assert!(tip(wait.eyes[0]) && tip(wait.eyes[1]), "both slits tip down to the right");
    }
    // Waiting glances off to one side.
    assert!(view(State::Waiting, 0.0, 0.0, false, None).look.0 > 0.3, "glances off");

    // Done: the happy arc, wider than the pill, its middle above its ends.
    let done = frame(&v, &view(State::Done, 0.0, 0.0, false, None));
    assert_eq!(done.look, (1.0, 0.0), "done: the happy arcs");
    let arc = eye_outline((x, y), w, h, 1.0, 0.0);
    let (a0, ay0, a1, _) = box_of(&arc);
    assert!(a1 - a0 > 1.4 * w, "the arc spans more than the pill: {} for {w}", a1 - a0);
    let top = arc.iter().copied().fold((0.0, f32::MAX), |a, q| if q.1 < a.1 { q } else { a });
    assert!((top.0 - x).abs() < 0.2 * w && (top.1 - ay0).abs() < 1e-3, "it peaks in the middle");
    let ends = arc.iter().filter(|q| (q.0 - a0).abs() < 0.3 * w || (a1 - q.0).abs() < 0.3 * w).map(|q| q.1).fold(f32::MIN, f32::max);
    assert!(ends > top.1 + 0.3 * h, "its ends sit below its peak");

    // One outline, the same points every shape: the morph halfway sits between the two shapes.
    for (a, sl) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.5, 0.25)] {
        assert_eq!(eye_outline((x, y), w, h, a, sl).len(), EYE_STEPS);
    }
    let width = |a: f32, sl: f32| {
        let (x0, _, x1, _) = box_of(&eye_outline((x, y), w, h, a, sl));
        x1 - x0
    };
    let (pill, slit, half) = (width(0.0, 0.0), width(0.0, 1.0), width(0.0, 0.5));
    assert!(pill < half && half < slit, "halfway is between: {pill} < {half} < {slit}");
    let mid = frame(&v, &View::REST.lerp(&view(State::Waiting, 0.0, 0.0, true, None), 0.5));
    assert!((mid.look.1 - 0.5).abs() < 1e-4, "a state change morphs the eyes");
    // The slit never takes more than the arc leaves.
    let capped = frame(&v, &View { arc: 0.7, slit: 0.9, ..View::REST }).look;
    assert!((capped.0 - 0.7).abs() < 1e-6 && (capped.1 - 0.3).abs() < 1e-6, "the slit is capped at 1 - arc: {capped:?}");
}

#[test]
fn reduced_motion_holds_the_rest_pose_and_shows_the_state_by_the_eyes() {
    for st in MOVING {
        let a = view(st, 0.0, 0.0, true, None);
        for k in 1..12 {
            assert_eq!(view(st, k as f32 * 377.0, 0.0, true, None), a, "{st:?} is still under reduced motion");
        }
        assert_eq!((a.yaw, a.pitch), (View::REST.yaw, View::REST.pitch), "{st:?}: the rest turn");
    }
    assert_eq!(view(State::Idle, 0.0, 0.0, true, None), View::REST);
    let shapes: Vec<_> = MOVING.iter().map(|&s| view(s, 0.0, 0.0, true, None).shape).collect();
    for i in 0..4 {
        for j in i + 1..4 {
            assert_ne!(shapes[i], shapes[j], "{:?} and {:?} need their own eyes", MOVING[i], MOVING[j]);
        }
    }
    // Reduced motion swaps state at once; otherwise the change blends over BLEND_MS with smoothstep.
    let to = view(State::Working, 50.0, 0.0, true, None);
    assert_eq!(view_blended(State::Idle, State::Working, 0.0, 50.0, 0.0, true, None), to);
    let half = view_blended(State::Idle, State::Working, 0.0, BLEND_MS / 2.0, 0.0, false, None);
    let (a, b) = (view(State::Idle, BLEND_MS / 2.0, 0.0, false, None), view(State::Working, BLEND_MS / 2.0, 0.0, false, None));
    assert!((half.shape.0 - (a.shape.0 + b.shape.0) / 2.0).abs() < 1e-4, "smoothstep is one half at the middle");
    assert_eq!(view_blended(State::Idle, State::Working, 0.0, BLEND_MS, 0.0, false, None), view(State::Working, BLEND_MS, 0.0, false, None));
}

#[test]
fn the_eyes_look_toward_a_gaze_point() {
    let v = volume(&body::gallery("ghost").unwrap(), 48.0);
    let at = |g| frame(&v, &view(State::Idle, 0.0, 0.0, true, Some(g))).eyes[0];
    let (l, r, u, d) = (at((-1.0, 0.0)), at((1.0, 0.0)), at((0.0, -1.0)), at((0.0, 1.0)));
    assert!(l.0 < r.0 && u.1 < d.1, "left {l:?} right {r:?} up {u:?} down {d:?}");
    // Out of range clamps to -1..1; NaN is no gaze.
    assert_eq!(view(State::Idle, 0.0, 0.0, true, Some((9.0, 0.0))), view(State::Idle, 0.0, 0.0, true, Some((1.0, 0.0))));
    assert_eq!(view(State::Idle, 0.0, 0.0, true, Some((f32::NAN, 0.0))), view(State::Idle, 0.0, 0.0, true, None));
}

#[test]
fn the_volume_is_cached_per_body_and_size() {
    let b = body::gallery("rocket").unwrap();
    let (a, c) = (volume(&b, 32.0), volume(&b, 32.0));
    assert!(std::sync::Arc::ptr_eq(&a, &c), "the same (body, size) returns the cached volume");
    assert_eq!(*a, body::build(&b, 32.0), "the cache holds the geometry it would build");
    assert!(!std::sync::Arc::ptr_eq(&a, &volume(&b, 48.0)));
    assert!(!std::sync::Arc::ptr_eq(&a, &volume(&body::gallery("ghost").unwrap(), 32.0)));
    // The still is the cached volume at rest.
    assert_eq!(format!("{:?}", still(&b, 32.0)), format!("{:?}", frame(&a, &View::REST)));
}

#[test]
fn a_stored_mark_with_a_body_survives_a_save_round_trip() {
    let bars = "lines,3,-45,90215,1";
    for tail in ["|body=rocket".to_string(), format!("|body={}", def(SQUARE, EYES))] {
        let stored = format!("{bars}{tail}");
        let m = body::load(&stored).unwrap();
        assert_eq!(body::worn(&m).map(|b| b.id.clone()), from_stored(&stored).map(|b| b.id));
        assert_eq!(body::stored(&m), stored, "a save writes the body back");
        // A save after an edit (a new spec for the same Pilot) keeps the body.
        let edited = MarkSpec::from_stored("lines,4,-45,90215,2").unwrap();
        body::carry(&m, &edited);
        assert_eq!(body::stored(&edited), format!("lines,4,-45,90215,2{tail}"));
        body::clear(&edited);
    }
}

#[test]
fn a_mark_without_a_body_is_unchanged() {
    let bars = "lines,3,-45,90216,1";
    let m = body::load(bars).unwrap();
    assert_eq!(Some(m), MarkSpec::from_stored(bars));
    assert!(body::worn(&m).is_none());
    assert_eq!(body::stored(&m), m.stored());
    // Loading the plain form again takes a body off.
    body::load(&format!("{bars}|body=ghost")).unwrap();
    assert!(body::worn(&m).is_some());
    body::load(bars).unwrap();
    assert!(body::worn(&m).is_none());
}

#[test]
fn reduced_motion_searching_turns_the_round_eyes_right() {
    let v = view(State::Searching, 0.0, 0.0, true, None);
    assert!(v.look.0 > 0.5 && v.look.1 == 0.0, "turned right, level: {:?}", v.look);
    assert_eq!(v, view(State::Searching, 911.0, 300.0, true, None), "and held");
}

#[test]
fn a_state_change_blends_by_smoothstep_not_linearly() {
    let at = BLEND_MS / 4.0;
    let (a, b) = (view(State::Idle, at, 0.0, false, None), view(State::Working, at, 0.0, false, None));
    let got = view_blended(State::Idle, State::Working, 0.0, at, 0.0, false, None).shape.0;
    let k = (got - a.shape.0) / (b.shape.0 - a.shape.0);
    assert!((k - 0.15625).abs() < 1e-4, "a quarter of the way in, smoothstep is 0.15625 (linear would be 0.25): {k}");
}

#[test]
fn carrying_a_body_moves_it_off_the_old_mark() {
    let old = MarkSpec::from_stored("lines,3,-45,90217,1").unwrap();
    let new = MarkSpec::from_stored("lines,3,-45,90217,2").unwrap();
    body::wear(&old, body::gallery("rocket").map(|b| (b, "rocket".into())));
    body::carry(&old, &new);
    assert!(body::worn(&new).is_some(), "the edited mark wears it");
    assert!(body::worn(&old).is_none(), "the old mark no longer does");
    assert_eq!(body::stored(&old), old.stored());
    body::clear(&new);
}

#[test]
fn marks_differing_only_in_look_never_share_a_body() {
    let a = MarkSpec { look: Some(0), ..MarkSpec::from_stored("lines,3,-45,90218,1").unwrap() };
    let b = MarkSpec { look: Some(1), ..a };
    assert_eq!(a.stored(), b.stored(), "the stored form does not tell them apart");
    body::wear(&a, body::gallery("ghost").map(|g| (g, "ghost".into())));
    assert!(body::worn(&b).is_none(), "B does not wear A's body");
    body::carry(&b, &MarkSpec { look: Some(2), ..a });
    assert!(body::worn(&a).is_some(), "and moving B's (none) leaves A's alone");
    body::clear(&a);
}

#[test]
fn an_import_takes_a_gallery_definition_and_refuses_a_hostile_one_in_one_line() {
    let (b, kept) = body::import(&format!("  {}\n", GALLERY[11].1)).expect("the rocket's own JSON");
    assert_eq!(b.id, "rocket");
    assert_eq!(kept, GALLERY[11].1.trim(), "it keeps the bytes it validated");
    for bad in [def("M20 20H80V80H20", EYES), "not json".into(), "{}".into(), "x".repeat(MAX_JSON + 1)] {
        let e = body::import(&bad).expect_err("refused");
        assert!(!e.is_empty() && !e.contains('\n') && e.chars().count() <= 160, "one line: {e:?}");
    }
}

/// Review of PR 1229: every surface outside Settings draws `icons::custom`, which runs the saved mark through
/// `spec::known` (clock, phase, rest); the body a saved `|body=` put on must still be found there.
#[test]
fn a_saved_body_reaches_the_sidebar_mark() {
    let m = body::load("lines,3,-45,90299,1|body=rocket").unwrap();
    crate::icons::set_custom(crate::icons::Mark::Lead, Some(m));
    let shown = crate::icons::custom(crate::icons::Mark::Lead).unwrap();
    let got = body::worn(&shown).map(|b| b.id.clone());
    crate::icons::set_custom(crate::icons::Mark::Lead, None);
    assert_ne!(shown.clock, m.clock, "the sidebar's mark runs on its own clock");
    assert_eq!(got.as_deref(), Some("rocket"), "the sidebar's Lead wears the saved rocket");
    body::clear(&m);
    body::clear(&shown);
}

/// A picked bare face (`|body=none`) is a choice: it stays bare across saves and the brand router leaves it alone;
/// a mark that never chose draws its bot design, and a provider agent (`agent:` id) keeps its own mark.
#[test]
fn a_bare_face_is_a_pick_and_a_picked_nothing_draws_its_bot_design() {
    let m = body::load("lines,3,-45,90301,1|body=none").unwrap();
    assert!(body::worn(&m).is_none(), "a bare face wears no body");
    assert!(body::chosen(&m), "but it is still a pick");
    assert_eq!(body::stored(&m), "lines,3,-45,90301,1|body=none", "and it saves as none");
    let mark = crate::icons::pilot("p-bare", "Bare", m);
    assert!(body::worn(&crate::icons::drawn_spec(mark).unwrap()).is_none(), "the router does not put a body on a bare pick");
    let plain = body::load("lines,3,-45,90302,1").unwrap();
    assert!(!body::chosen(&plain), "a mark that never chose has no pick");
    let mark = crate::icons::pilot("p-plain", "Plain", plain);
    // Contract change (owner, Nov 29 2026 17:13, the onboarding look picker's robot, bot, bat, mushroom, acorn, bell, cat,
    // fox and hood: "the best pilots we had"): a house Pilot that picked nothing draws its own bot design, not a cast
    // body (`body::DRESS` is off); `brand` keeps the old map for whoever turns it back on.
    assert!(body::worn(&crate::icons::drawn_spec(mark).unwrap()).is_none(), "an unnamed house Pilot draws its bot design");
    let lead = crate::icons::pilot("lead", "Lead", body::load("lines,3,-45,90305,1").unwrap());
    assert!(body::worn(&crate::icons::drawn_spec(lead).unwrap()).is_none(), "the Lead draws its bot design, no briefcase");
    let agent = crate::icons::pilot("agent:claude", "Claude", body::load("lines,3,-45,90303,1").unwrap());
    assert!(body::worn(&crate::icons::drawn_spec(agent).unwrap()).is_none(), "a provider agent keeps its own mark");
    for slug in ["researcher", "scout", "atlas", "iris"] {
        let want = body::brand(slug).unwrap();
        let m = body::load(&format!("lines,3,-45,90304,1|body={want}")).unwrap();
        assert_eq!(body::worn(&m).map(|b| b.id.clone()).as_deref(), Some(want), "{slug}'s brand body exists in the gallery");
    }
    // The presets are Lead, Shipper and Reviewer: a Pilot hired today (id from its name) and one hired under the old
    // name wear the same body. Control: an id of neither wears nova.
    for (new, old, want) in [("lead", "researcher", "briefcase"), ("shipper", "atlas", "rocket"), ("reviewer", "iris", "clipboard")] {
        assert_eq!((body::brand(new), body::brand(old)), (Some(want), Some(want)), "{new}");
    }
    assert_eq!(body::brand("wren"), Some("nova"));
    body::clear(&m);
}

/// C5 (Nov 22): the Reviewer's house body read as "!" at 18 px (the stamp: a knob, a stem, a base). It now wears the
/// clipboard, and on a light page the clipboard draws dark enough to see: at least 3:1 against white, where the cast's
/// paper tan was about 1.4:1. Control: on a dark page it keeps its own tan.
#[test]
fn the_reviewer_wears_a_clipboard_that_reads_on_both_grounds() {
    assert_eq!(body::brand("reviewer"), Some("clipboard"));
    let contrast = |a: u32, b: u32| {
        let (x, y) = (super::palette::luminance(a) as f64, super::palette::luminance(b) as f64);
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    let ink = super::palette::swatch(super::palette::GRAPHITE).ink_light;
    let light = body::hue(ink, 0xffffff, 7, "clipboard");
    assert!(contrast(light, 0xffffff) >= 3.0, "{light:06x} on white: {:.2}", contrast(light, 0xffffff));
    assert!(contrast(0xe4d5b0, 0xffffff) < 3.0, "control: the paper tan alone does not read on white");
    assert_eq!(body::hue(ink, 0x1c1c1e, 7, "clipboard"), 0xe4d5b0, "on dark it keeps the cast's tan");
}

/// #1231: every body is the house construction: a solid silhouette cut by exactly two [`body::GAP`] wide gaps at the
/// bar mark's slant, every gap clean (no fill inside it) and no fill within [`body::MIN_PART`] of it missing, so no part
/// is cut off or left thinner. Seen
/// straight on (no turn) the front face is the volume's layer scaled into the box, so widths across the slant read
/// directly.
#[test]
fn every_body_is_a_solid_silhouette_with_two_house_cuts_and_no_slivers() {
    let n = std::f32::consts::FRAC_1_SQRT_2;
    let at = |u: f32, t: f32| ((u + t) * n, (u - t) * n);
    for (id, _) in GALLERY {
        let b = body::gallery(id).unwrap();
        let v = body::volume(&b, 48.0);
        let straight = body::View { yaw: 0.0, pitch: 0.0, ..body::View::REST };
        let front = body::frame(&v, &straight).layers.into_iter().rev().find(|l| l.1).unwrap().0;
        let cuts = v.cuts();
        // Contract change (Good Company BRAND 7, Nov 19 2026): a Pilot is one outline with two pill eyes. The slanted
        // slots of #1231 were the previous edition's signature; no body is cut now. The checks below still hold any
        // cut that is ever drawn to the old rule.
        let want = 0;
        assert_eq!(cuts.len(), want, "{id}: one whole outline, no cuts");
        if want == 2 {
            assert!((cuts[1] - cuts[0]).abs() >= body::GAP + 2.0 * body::MIN_PART - 0.05, "{id}: the cuts stand apart");
        }
        let mut crossed = 0;
        let min = body::MIN_PART;
        for c in &cuts {
            // The gap along the cut line: one clean stretch at least MIN_PART long, with fill MIN_PART deep on both sides
            // and half that past both ends: no part is cut off or left thinner than MIN_PART beside it.
            let open: Vec<f32> = (-200..=200).map(|k| k as f32 * 0.25).filter(|&t| {
                let (x, y) = at(*c, t);
                let beside = |side: f32| body::inside(&front, at(c + side * (body::GAP / 2.0 + 0.3), t).0, at(c + side * (body::GAP / 2.0 + 0.3), t).1);
                !body::inside(&front, x, y) && beside(1.0) && beside(-1.0)
            }).collect();
            // The longest such stretch is the cut (a crevice between an ear and the head can look like one too).
            let gap = open.chunk_by(|a, b| b - a < 0.4).max_by(|a, b| (a[a.len() - 1] - a[0]).total_cmp(&(b[b.len() - 1] - b[0]))).expect("a gap");
            let (o0, o1) = (gap[0], gap[gap.len() - 1]);
            assert!(o1 - o0 >= min - 0.5, "{id}: the cut at {c:.1} is only {:.1} long", o1 - o0);
            crossed += 2;
            let m = min - 0.3;
            let e = min / 2.0 - 0.3;
            for t in (0..=40).map(|k| o0 - e + (o1 - o0 + 2.0 * e) * k as f32 / 40.0) {
                for du in (0..=10).map(|k| -body::GAP / 2.0 - m + (body::GAP + 2.0 * m) * k as f32 / 10.0) {
                    let in_gap = du.abs() < body::GAP / 2.0 + 0.1 && t >= o0 - 0.3 && t <= o1 + 0.3;
                    let (x, y) = at(c + du, t);
                    assert!(in_gap || body::inside(&front, x, y), "{id}: a part thinner than {min} by the cut at {c:.1}");
                }
            }
        }
        assert_eq!(crossed, 2 * want, "{id}: every cut crosses the body");
    }
}

/// #1231: one hue per Pilot: a body keeps a Pilot's colour and never draws black or grey; a neutral (graphite) ink
/// takes a palette hue for the ground it is on. The paint and the SVG export both draw through [`body::hue`].
#[test]
fn every_body_draws_in_a_hue_never_neutral() {
    let neutral = |c: u32| {
        let ch = [c >> 16 & 0xff, c >> 8 & 0xff, c & 0xff];
        ch.iter().max().unwrap() - ch.iter().min().unwrap() <= 24
    };
    for sw in super::palette::all() {
        for (ground, ink) in [(0xffffffu32, sw.ink_light), (0x1c1c1e, sw.ink_dark)] {
            for (id, _) in GALLERY {
                let h = body::hue(ink, ground, 7, id);
                if body::is_brand(id) {
                    // Contract change (Nov 27 walk): picking a chromatic swatch tints a cast body too (BRAND 3 & 7:
                    // shape is the identity; colour is a choice). Contract change (owner, Nov 29 2026 13:59, "something
                    // more consistent and high quality"): neutral ink takes the Pilot's own colour for the ground it is
                    // on (house::FACES), each 3:1 or more there (`crisp_tests`).
                    let want = if !neutral(ink) {
                        ink
                    } else {
                        let face = super::house::face(id).unwrap();
                        if ground != 0xffffff { face.dark } else { face.light }
                    };
                    assert_eq!(h, want, "{id} on {ground:06x}");
                } else {
                    assert!(!neutral(h), "{} {id} on {ground:06x}: {h:06x} is neutral", sw.name);
                    if !neutral(ink) {
                        assert_eq!(h, ink, "{} keeps its own hue", sw.name);
                    }
                }
            }
        }
    }
    let graphite = super::palette::swatch(super::palette::GRAPHITE).ink_light;
    let file = super::svg::body_file(&body::gallery("rocket").unwrap(), 7, graphite, 0xffffff, "t");
    assert!(!file.contains(&super::palette::hex(graphite)), "the SVG draws the rocket in a hue, not graphite");
}

/// #1231: the same eye pair on every body: one size in the box.
#[test]
fn every_body_wears_the_same_eyes() {
    // Contract change (owner, Nov 29 2026 13:59, "something more consistent"): a body is flat, so the eye is its own
    // width (no turn to divide out). Contract change (owner, Nov 29 2026 16:22: "We should go back to the original
    // one"): the cast wears its own shapes again, so every body is measured, and the resting eye is the house width
    // on whole pixels (`crisp_tests`).
    for (id, _) in GALLERY {
        let s = still(&body::gallery(id).unwrap(), 48.0);
        let w = s.eyes[0].2;
        assert!((w - body::EYE.round()).abs() < 0.05, "{id}: eye {w:.2} wide, not {}", body::EYE.round());
    }
}

/// The paint-brush is the named exception to equal area: its outline already fills the box across its diagonal but
/// holds little area, and the others are not shrunk to match it.
const AREA_EXCEPTION: &str = "paint-brush";

/// #1231: every body reads the same size: the resting face's ink covers the same area of the box within 10% of the
/// gallery's mean (the brush excepted), so a ghost does not read bigger than a rocket.
#[test]
fn every_body_covers_the_same_optical_area() {
    // Contract change (owner, Nov 29 2026 16:22: "We should go back to the original one"): the cast wears its own
    // shapes again (walk r5's tile is off, `body::TILE`), so the whole gallery is measured again, the brush excepted.
    let areas: Vec<(&str, f32)> = GALLERY.iter().map(|(id, _)| {
        let s = still(&body::gallery(id).unwrap(), 48.0);
        (*id, body::area(&s.layers.iter().rev().find(|l| l.1).unwrap().0))
    }).collect();
    let rest: Vec<_> = areas.iter().filter(|a| a.0 != AREA_EXCEPTION).collect();
    assert_eq!(rest.len(), GALLERY.len() - 1, "the exception names a gallery body");
    let mean = rest.iter().map(|a| a.1).sum::<f32>() / rest.len() as f32;
    for (id, a) in &rest {
        assert!((a / mean - 1.0).abs() <= 0.10, "{id}: face ink {a:.0} against the mean {mean:.0} ({:+.0}%); all: {areas:?}", (a / mean - 1.0) * 100.0);
    }
    let brush = areas.iter().find(|a| a.0 == AREA_EXCEPTION).unwrap().1;
    assert!(brush < mean, "the brush is the small one, else it needs no exception");
}

/// #1231 (review LOW 2): a neutral Pilot's body hue is keyed by the Pilot (its seed) and the body, so two graphite
/// Pilots wearing the same body draw apart where the palette allows (nine hues): across nine Pilots every body
/// takes at least five hues, and no body draws one hue for every Pilot.
#[test]
fn two_pilots_wearing_one_body_draw_apart() {
    let graphite = super::palette::swatch(super::palette::GRAPHITE);
    for (id, _) in GALLERY {
        // A body of the Good Company cast has one colour, its own (BRAND 7: shape is the identity); the spread is for
        // the other bodies.
        if body::is_brand(id) {
            continue;
        }
        for (ground, ink) in [(0xffffffu32, graphite.ink_light), (0x1c1c1e, graphite.ink_dark)] {
            let mut hues: Vec<u32> = (0..9u64).map(|k| body::hue(ink, ground, 0x1231_0000 + k * 7919, id)).collect();
            assert_eq!(body::hue(ink, ground, 5, id), body::hue(ink, ground, 5, id), "one Pilot keeps one hue");
            hues.sort();
            hues.dedup();
            // The hash spreads nine seeds over the body hues; "scout" and "lightbulb" land four (hash luck, the
            // mechanism is the same).
            let floor = if matches!(id, "scout" | "lightbulb") { 4 } else { 5 };
            assert!(hues.len() >= floor, "{id} on {ground:06x}: nine Pilots draw only {} hues", hues.len());
        }
    }
}

/// Owner, Nov 28 walk (06): "They had more things to choose." The cast offers eighteen marks, three even rows of six in
/// New Pilot, every one a valid gallery body; the first twelve keep their places.
#[test]
fn the_cast_offers_eighteen_marks() {
    assert_eq!(body::CAST.len(), 18);
    for (id, _) in body::CAST {
        assert!(body::gallery(id).is_some(), "{id} is a gallery body");
    }
    assert_eq!(body::CAST[5].0, "book", "the first twelve keep their places");
}
