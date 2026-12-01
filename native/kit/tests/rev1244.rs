//! #1231 review (PR 1244), adopted from the reviewer: a hostile import builds without hanging, every surface draws its
//! Pilot through the one body path (and through `body::hue`), and the gallery's build cost is printed.

use nova_kit::marks::body;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A ring of `n` near-full arcs (16 chords each). At 398 it is the largest outline an import may carry, every arc
/// inside the limits.
fn ring(n: usize) -> String {
    let (cx, cy, r) = (50.0f32, 50.0f32, 36.0f32);
    let at = |k: usize| {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        (cx + r * a.cos(), cy + r * a.sin())
    };
    let mut d = format!("M{:.2} {:.2}", at(0).0, at(0).1);
    for k in 1..=n {
        let (x, y) = at(k % n);
        d.push_str(&format!("A3 3 0 1 1 {x:.2} {y:.2}"));
    }
    d.push('Z');
    format!(r#"{{"version":1,"id":"ring","name":"Ring","body":{{"path":"{d}"}},"eyes":{{"x":50,"y":50,"spacing":16,"scale":1}}}}"#)
}

fn hostile() -> String {
    ring(398)
}

/// Every size a surface draws (sidebar 20/24, Body row 30, export 48, editor head 56): each is its own build.
const SIZES: [f32; 5] = [20.0, 24.0, 30.0, 48.0, 56.0];

/// Validates `json` and builds it at every size, checking every point stays in its box; returns (points, edges walked,
/// wall report). The edge count is the cost: it is the same on an idle machine and under a parallel gate.
fn cost(json: &str) -> (usize, u64, String) {
    let w0 = body::work();
    let t = Instant::now();
    let b = body::validate(json).unwrap_or_else(|e| panic!("the ring should validate: {e:?}"));
    let mut report = format!("validate {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let points: usize = b.polys.iter().map(Vec::len).sum();
    for size in SIZES {
        let t = Instant::now();
        let v = body::build(&b, size);
        report.push_str(&format!(", build@{size} {:.0} ms ({} cuts)", t.elapsed().as_secs_f64() * 1e3, v.cuts().len()));
        let s = body::frame(&v, &body::View::REST);
        for (x, y) in s.layers.iter().flat_map(|l| l.0.iter().flatten()) {
            assert!(x.is_finite() && y.is_finite() && (-1.0..=size + 1.0).contains(x) && (-1.0..=size + 1.0).contains(y), "a point leaves the box at {size}");
        }
    }
    (points, body::work() - w0, report)
}

/// The import's cost is bounded by the work it does, not by the wall clock: the 500 ms wall cap read 1,335 ms under a
/// parallel gate (Nov 22 2026) with no change in the work. Two bounds, both deterministic: the worst case walks at most
/// `MAX_EDGES_PER_POINT` edges per outline point, and halving the ring halves the work (linear, so no input inside the
/// limits can blow up quadratically and hang a frame).
#[test]
fn a_hostile_import_validates_and_builds_without_hanging() {
    let json = hostile();
    assert!(json.len() <= body::MAX_JSON, "the fixture is inside MAX_JSON ({} bytes)", json.len());
    let (points, work, report) = cost(&json);
    let per_point = work as f64 / points as f64;
    eprintln!("REV1244 hostile: points {points}, {work} edges walked ({per_point:.0} per point), {report}");
    assert!(points > 6000, "the fixture is the worst case ({points} points)");
    // Measured Nov 22 2026: about 2,140 edges per point (13.6 M for 6,369 points) for validate plus five builds. The cap leaves headroom for a
    // finer scanline or one more eye probe, not for a pass per point pair.
    assert!(per_point <= MAX_EDGES_PER_POINT, "the hostile body walked {per_point:.0} edges per point (cap {MAX_EDGES_PER_POINT}): {report}");
    let (half_points, half_work, _) = cost(&ring(199));
    let growth = (work as f64 / half_work as f64) / (points as f64 / half_points as f64);
    assert!(growth < 1.3, "twice the outline cost {growth:.2}x the work per point: a pass grows faster than the outline ({half_work} -> {work})");
}

/// Edges walked per outline point for validate plus the five builds (see the test above).
const MAX_EDGES_PER_POINT: f64 = 3000.0;

#[test]
fn gallery_build_cost() {
    let mut worst = (String::new(), 0.0f64);
    let t0 = Instant::now();
    for (id, _) in body::GALLERY {
        let b = body::gallery(id).unwrap();
        let t = Instant::now();
        let _ = body::build(&b, 30.0);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if ms > worst.1 {
            worst = (id.to_string(), ms);
        }
    }
    eprintln!("REV1244 gallery: 15 builds at 30 px in {:.0} ms, worst {} {:.0} ms", t0.elapsed().as_secs_f64() * 1e3, worst.0, worst.1);
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn sources() -> Vec<(String, String)> {
    let root = root();
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = ["native/kit/src", "native/scenes/src", "native/shell/src", "native/app/src", "native/data/src", "native/surfaces"]
        .iter()
        .map(|d| root.join(d))
        .filter(|p| p.exists())
        .collect();
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                if !p.ends_with("tests") && !p.ends_with("target") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if rel.ends_with("tests.rs") {
                    continue;
                }
                out.push((rel, std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    out
}

/// Why a line breaks "every surface wears the same body", if it does.
fn bypass(path: &str, line: &str) -> Option<&'static str> {
    let l = line.trim_start();
    if l.starts_with("//") || l.starts_with("///") || l.starts_with("//!") {
        return None;
    }
    let marks = path.starts_with("native/kit/src/marks/");
    // Only the mark drawing paints a body, and every body fill goes through body::hue.
    if line.contains("paint_body(") && !line.contains("fn paint_body") && !line.contains("body::hue(") {
        return Some("paints a body without body::hue");
    }
    if (line.contains("pilot_body(") || line.contains("body_file(") || line.contains("paint_body(")) && !marks {
        return Some("draws a body outside the marks drawing");
    }
    if (line.contains("body::still(") || line.contains("body::frame(") || line.contains("body::volume(")) && !marks {
        return Some("projects a body itself");
    }
    // `frozen` never draws a worn body: only the token specimen (no Pilot) and the Body row's bar tile may use it.
    if line.contains("frozen(") && !line.contains("fn frozen") && !marks && path != "native/scenes/src/pages/tokens.rs" {
        return Some("draws a Pilot through frozen, which ignores its body");
    }
    if marks && path.ends_with("svg.rs") && line.contains("still(body") {
        return None;
    }
    None
}

#[test]
fn every_surface_draws_its_pilot_through_the_one_body_path() {
    let mut bad = Vec::new();
    let mut paths = 0;
    for (rel, text) in sources() {
        for (i, l) in text.lines().enumerate() {
            if l.contains("marks::pilot(") || l.contains("live_mark(") || l.contains("pilot_tile(") || l.contains("body_choice(") || l.contains("bot_face(") {
                paths += 1;
            }
            if let Some(why) = bypass(&rel, l) {
                bad.push(format!("{rel}:{}: {why}: {}", i + 1, l.trim()));
            }
        }
    }
    // The SVG export colours through hue too.
    let svg = std::fs::read_to_string(root().join("native/kit/src/marks/svg.rs")).unwrap();
    let file = &svg[svg.find("pub fn body_file").unwrap()..];
    let file = &file[..file.find("\n}\n").unwrap()];
    if !file.contains("body::hue(") {
        bad.push("native/kit/src/marks/svg.rs: body_file colours without body::hue".into());
    }
    eprintln!("REV1244 callers: {paths} call sites through marks::pilot / live_mark / pilot_tile / body_choice / bot_face");
    assert!(paths >= 8, "the walk found the callers ({paths})");
    assert!(bad.is_empty(), "surfaces that bypass the one body path:\n{}", bad.join("\n"));
}

#[test]
fn the_body_walk_has_controls() {
    let p = "native/kit/src/marks/paint.rs";
    assert!(bypass(p, "paint_body(&still, size, bounds, super::body::hue(hex(ink), hex(eye), &body.id), hex(eye), window);").is_none());
    assert!(bypass(p, "paint_body(&still, size, bounds, hex(ink), hex(eye), window);").is_some());
    assert!(bypass("native/scenes/src/x.rs", ".child(marks::paint::pilot_body(b, 30., ink, surface))").is_some());
    assert!(bypass("native/scenes/src/x.rs", "let s = nova_kit::marks::body::still(&b, 24.);").is_some());
    assert!(bypass("native/shell/src/sidebar.rs", ".child(nova_kit::marks::frozen(rig, State::Idle, 0.0, 24., ink, t.bg))").is_some());
    assert!(bypass("native/scenes/src/pages/tokens.rs", ".child(frozen(rig, state, at_ms, size, ink, t.card))").is_none());
    assert!(bypass("native/shell/src/sidebar.rs", ".child(live_mark(*m, dm.live, face_px, surface, window, cx))").is_none());
}
