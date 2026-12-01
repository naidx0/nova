//! The nine Pilot bot marks (the approved ten less the visor, dropped by the owner the same day) (owner-approved set of Nov 13 2026, spec `lanes/design/bots/`
//! index.html round 3): in the rest pose each is one filled outline plus at most one feature and
//! one eye pair, all in the 0..100 unit box. These tests pin the rig: one pair per design, the
//! pair inside the body, every ink stroke at least 1.2 px, and only the eight Pilot swatches.

use super::bot_marks::{bot, bot_svg, disc_poly, path_poly, rrect_poly, BotDesign, BotEl};
use super::bot_motion::BotPose;
use super::geom::{point_seg_dist, P};
use super::palette::{pilot_swatches, mix, shade};
use crate::theme::Mode;

const SIZES: [f32; 3] = [56.0, 28.0, 16.0];
const GROUND_DARK: u32 = 0x1c1c1e;

fn geom(d: BotDesign, size: f32) -> super::bot_marks::BotGeom {
    bot(d, size, false, d.swatch(), BotPose::REST)
}

// ---- the body outline as a polygon, for the eyes-inside hit test ----

pub(crate) fn outline(el: &BotEl) -> Vec<P> {
    match el {
        BotEl::Rect { x, y, w, h, rx, .. } => rrect_poly(*x, *y, *w, *h, *rx),
        BotEl::Circle { cx, cy, r, .. } => disc_poly(*cx, *cy, *r),
        BotEl::Fill { d, .. } => path_poly(d),
        _ => vec![],
    }
}

/// Even-odd point in polygon.
pub(crate) fn inside(q: P, poly: &[P]) -> bool {
    let mut hit = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > q.y) != (b.y > q.y) && q.x < a.x + (b.x - a.x) * (q.y - a.y) / (b.y - a.y) {
            hit = !hit;
        }
    }
    hit
}

/// True when the open segment ab dips into the open box (x0,y0)-(x1,y1). Boundary contact (a
/// point or a collinear edge resting on a side) does not count.
pub(crate) fn seg_dips_into_box(a: P, b: P, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    let d = b.sub(a);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for (s, e0, e1) in [(d.x, x0 - a.x, x1 - a.x), (d.y, y0 - a.y, y1 - a.y)] {
        if s.abs() < 1e-9 {
            if e0 >= 0.0 || e1 <= 0.0 {
                return false; // parallel and outside or exactly on a side
            }
            continue;
        }
        let (mut u0, mut u1) = (e0 / s, e1 / s);
        if u0 > u1 {
            std::mem::swap(&mut u0, &mut u1);
        }
        lo = lo.max(u0);
        hi = hi.min(u1);
    }
    lo < hi
}

fn walk<'a>(els: &'a [BotEl], f: &mut impl FnMut(&'a BotEl)) {
    for el in els {
        f(el);
        if let BotEl::Group { els, .. } = el {
            walk(els, f);
        }
    }
}

#[test]
fn every_bot_has_exactly_one_eye_pair() {
    for d in BotDesign::ALL {
        for size in SIZES {
            let g = geom(d, size);
            assert!(!g.els.is_empty(), "{d:?}: the mark draws nothing");
            assert_eq!(g.eyes.len(), 2, "{d:?} at {size}: not exactly one eye pair");
        }
    }
}

#[test]
fn eyes_stay_inside_the_body_at_16_28_56() {
    for d in BotDesign::ALL {
        for size in SIZES {
            let g = geom(d, size);
            let body = outline(&g.els[g.eye_host]);
            assert!(
                body.len() >= 3,
                "{d:?}: the eye host is not a filled outline"
            );
            let (mut lx, mut ly, mut hx, mut hy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for q in &body {
                (lx, ly, hx, hy) = (lx.min(q.x), ly.min(q.y), hx.max(q.x), hy.max(q.y));
            }
            for e in &g.eyes {
                let (ex, ey, ew, eh) = e.extent();
                assert!(
                    ex >= lx && ex + ew <= hx && ey >= ly && ey + eh <= hy,
                    "{d:?} at {size}: an eye leaves the body's bounds"
                );
                for q in e.ink() {
                    let on_edge = (0..body.len())
                        .any(|i| point_seg_dist(q, body[i], body[(i + 1) % body.len()]) < 0.35);
                    assert!(
                        inside(q, &body) || on_edge,
                        "{d:?} at {size}: eye ink ({},{}) is outside the body",
                        q.x,
                        q.y
                    );
                }
                // and the outline may not cut through the eye's ink box
                for i in 0..body.len() {
                    let (a, b) = (body[i], body[(i + 1) % body.len()]);
                    assert!(
                        !seg_dips_into_box(a, b, ex, ey, ex + ew, ey + eh),
                        "{d:?} at {size}: the body outline crosses an eye"
                    );
                }
            }
        }
    }
}

#[test]
fn strokes_are_at_least_1_2_px() {
    for d in BotDesign::ALL {
        for size in SIZES {
            let g = geom(d, size);
            assert!(!g.els.is_empty(), "{d:?}: the mark draws nothing");
            let mut widths = vec![];
            walk(&g.els, &mut |el| match el {
                BotEl::Line { w, .. } => widths.push(*w), // a pen stroke
                BotEl::Circle { r, .. } => widths.push(2.0 * r), // a dot's ink is its diameter
                _ => {} // same-colour join strokes on fills are spec constants, not pen strokes
            });
            for e in &g.eyes {
                if let super::bot_marks::BotEye::Happy { w, .. } = e {
                    widths.push(*w); // the happy arc is a pen stroke too
                }
            }
            let min_w = 120.0 / size;
            for w in widths {
                assert!(
                    w + 1e-4 >= min_w,
                    "{d:?} at {size} px: ink width {w} under 1.2 px ({min_w} units)"
                );
            }
        }
    }
}

#[test]
fn bot_colours_come_only_from_the_8_pilot_swatches() {
    let row = pilot_swatches();
    assert_eq!(row.len(), 8, "MARKS.md keeps eight Pilot swatches");
    for s in row {
        assert!(
            s.name != "blue" && s.name != "red",
            "{} is forbidden for Pilots",
            s.name
        );
    }
    for d in BotDesign::ALL {
        assert!(
            row.contains(&d.swatch()),
            "{d:?}: the default swatch is not one of the eight"
        );
        for dark in [false, true] {
            let g = bot(d, 56.0, dark, d.swatch(), BotPose::REST);
            let ink = d.swatch().ink(if dark { Mode::Dark } else { Mode::Light });
            // every tone the spec derives from the ink, plus the dark ground itself
            let mut ok = vec![ink, GROUND_DARK];
            for t in [0.42, 0.6, 0.85, 0.86] {
                ok.push(shade(ink, t));
            }
            for t in [0.5, 0.55] {
                ok.push(shade(ink, -t));
            }
            for t in [0.45, 0.55] {
                ok.push(mix(ink, GROUND_DARK, t));
            }
            let mut used = vec![];
            walk(&g.els, &mut |el| match el {
                BotEl::Rect { fill, .. }
                | BotEl::Circle { fill, .. }
                | BotEl::Fill { fill, .. } => used.push(*fill),
                BotEl::Line { stroke, .. } => used.push(*stroke),
                _ => {}
            });
            used.extend(g.eyes.iter().map(|e| e.fill()));
            assert!(!used.is_empty(), "{d:?}: the mark draws nothing");
            for c in used {
                assert!(
                    ok.contains(&c),
                    "{d:?} dark={dark}: #{c:06x} is not a swatch tone"
                );
            }
        }
    }
}

#[test]
fn ids_match_the_asset_manifest() {
    assert_eq!(BotDesign::ALL.len(), 9, "the approved set less the visor (owner, Nov 13)");
    // The designer's manifest is optional on CI; check ids only when the lane checkout is present.
    let Ok(m) =
        std::fs::read_to_string("/Users/devuser/dev/lanes/design/bots/assets/manifest.json")
    else {
        return;
    };
    for d in BotDesign::ALL {
        assert!(
            m.contains(&format!("\"id\": \"{}\"", d.id())),
            "manifest lacks {}",
            d.id()
        );
    }
}

#[test]
#[ignore]
fn export_bot_svgs() {
    let out = std::env::var("BOT_SVG_OUT").expect("set BOT_SVG_OUT");
    std::fs::create_dir_all(&out).unwrap();
    for d in BotDesign::ALL {
        for dark in [false, true] {
            for size in SIZES {
                let name = format!(
                    "{}-{}-{}.svg",
                    d.id(),
                    if dark { "dark" } else { "light" },
                    size as u32
                );
                std::fs::write(
                    format!("{out}/{name}"),
                    bot_svg(d, size, dark, d.swatch(), BotPose::REST),
                )
                .unwrap();
            }
        }
    }
}

/// The painter fills one non-zero path per colour run; the polygons in it overlap (a round join's capsules over
/// the fill they edge), so they must all wind the same way or the overlaps cancel (the hollow ears of Nov 13).
#[test]
fn every_polygon_of_a_mark_winds_one_way() {
    for d in BotDesign::ALL {
        for size in [16., 28., 56.] {
            let polys = super::bot_marks::bot_polys(&geom(d, size));
            assert!(polys.len() > 1, "{d:?} draws");
            for (poly, _) in &polys {
                assert!(super::bot_marks::area2(poly) >= 0.0, "{d:?} at {size}: a polygon winds the other way");
            }
        }
    }
}

/// Walk r6 (owner, Nov 29 2026 17:13): the bot designs are the cast, and the picker offers twelve colours. A bot draws
/// in whichever offered colour was picked; with none picked it keeps its seed's swatch (worn as its nearest offered).
#[test]
fn a_bot_draws_in_any_offered_colour() {
    use super::spec::MarkSpec;
    let seeded = MarkSpec::from_seed(7);
    // Contract change (Pilot shapes r3: every seed swatch is worn as an offered colour, graphite too).
    let own = super::palette::swatch(super::bot_alloc::WEARS[super::bot_alloc::PILOT_COLOURS[super::bot_alloc::pair_of(&seeded).1]]);
    assert_eq!(super::paint::bot_pair(&seeded).1, own, "control: no pick keeps the seed's swatch, worn as its offered colour");
    for c in super::bot_alloc::OFFERED_COLOURS {
        assert_eq!(super::paint::bot_pair(&MarkSpec { colour: Some(c), ..seeded }).1, super::palette::swatch(c), "colour {c}");
    }
}

/// Whether `q` lies inside any polygon of `layers` (crossings, even-odd per polygon).
fn on_layers(layers: &[(Vec<Vec<(f32, f32)>>, bool)], q: (f32, f32)) -> bool {
    layers.iter().flat_map(|(ps, _)| ps.iter()).any(|p| {
        let mut c = false;
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            if (a.1 > q.1) != (b.1 > q.1) && q.0 < a.0 + (q.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                c = !c;
            }
        }
        c
    })
}

/// What `body` is missing of the house's states at 72 px: its eyes on the body at rest, thinking's three dots, an
/// error's exclamation mark, asleep's Zs, handing off's arrow, a work turn's ribbons.
fn missing_states(body: &super::body::Body) -> Vec<&'static str> {
    use super::body::{frame, view, volume};
    use super::states::State;
    let v = volume(body, 72.0);
    let at = |s: State, ms: f32| frame(&v, &view(s, ms, 0.0, false, None));
    let mut out = Vec::new();
    let rest = at(State::Idle, 0.0);
    if !rest.eyes.iter().all(|e| on_layers(&rest.layers, (e.0, e.1))) {
        out.push("eyes on the body");
    }
    if at(State::Thinking, 0.0).marks.len() < 3 {
        out.push("thinking dots");
    }
    if at(State::Error, 0.0).marks.is_empty() {
        out.push("the alarm");
    }
    if at(State::Asleep, 0.0).marks.is_empty() {
        out.push("asleep");
    }
    if at(State::HandingOff, 0.0).marks.is_empty() {
        out.push("handing off");
    }
    // The sheet's work-turn moment (003 `WORK_AT`): 0.4 s into the first turn on the zero phase.
    if at(State::Working, 2170.0).ribbons.is_empty() {
        out.push("a work turn's ribbons");
    }
    out
}

/// Owner, Nov 29 2026 17:13 (the look picker's robot, bot, bat, mushroom, acorn, bell, cat, fox and hood: "the best
/// pilots we had"), and the walk r6 review of the 003 sheet: every state draws on the new looks, not only on the old
/// bodies. Each bot design, posed by the state engine, holds its eyes on its body and draws every state's mark. The
/// planted control is a design whose eyes were moved off the body.
#[test]
fn every_state_draws_on_every_bot_design() {
    for d in BotDesign::ALL {
        let b = super::bot_marks::as_body(d, 72.0);
        assert!(!b.polys.is_empty(), "{d:?} has an outline");
        let gaps = missing_states(&b);
        assert!(gaps.is_empty(), "{d:?} misses {gaps:?}");
    }
    let mut off = (*super::bot_marks::as_body(BotDesign::Bell, 72.0)).clone();
    off.eyes.x += 60.0;
    off.path = "planted:eyes-off".into();
    assert!(missing_states(&off).contains(&"eyes on the body"), "control: eyes off the body are caught");
}

/// Every state a Pilot can be in at runtime: the house states and our own. The match has no wildcard, so a new state
/// fails to compile here until it is listed.
fn runtime_states() -> Vec<super::states::State> {
    use super::states::State;
    let all: Vec<State> = State::ALL.iter().chain(State::OWN.iter()).copied().collect();
    let ordinal = |s: State| match s {
        State::Idle => 0,
        State::Thinking => 1,
        State::Searching => 2,
        State::Reading => 3,
        State::Writing => 4,
        State::Working => 5,
        State::Waiting => 6,
        State::Error => 7,
        State::Done => 8,
        State::Asleep => 9,
        State::HandingOff => 10,
    };
    let mut seen: Vec<usize> = all.iter().map(|s| ordinal(*s)).collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..11).collect::<Vec<_>>(), "every runtime state, once");
    all
}

/// Two frames that draw the same: the same marks, ribbons, body share, eye look and eyes, to a twentieth of a pixel.
fn same_frame(a: &super::body::Still, b: &super::body::Still) -> bool {
    let near = |x: f32, y: f32| (x - y).abs() < 0.05;
    let pts = |p: &[(f32, f32)], q: &[(f32, f32)]| p.len() == q.len() && p.iter().zip(q).all(|(u, v)| near(u.0, v.0) && near(u.1, v.1));
    a.marks.len() == b.marks.len()
        && a.ribbons.len() == b.ribbons.len()
        && near(a.body, b.body)
        && near(a.look.0, b.look.0)
        && near(a.look.1, b.look.1)
        && a.eyes.iter().zip(&b.eyes).all(|(p, q)| near(p.0, q.0) && near(p.1, q.1) && near(p.2, q.2) && near(p.3, q.3))
        && a.marks.iter().zip(&b.marks).all(|(p, q)| pts(p, q))
}

/// What the live path draws wrong for `spec` at `size`: not on the state engine, or a runtime state drawn as another's
/// frame (held still, reduced motion). `drawn` is the state the painter draws for each runtime state.
fn live_fallbacks(spec: &super::spec::MarkSpec, size: f32, drawn: &dyn Fn(super::states::State) -> super::states::State) -> Vec<String> {
    let Some(body) = super::paint::live_body(spec, size) else {
        return vec!["not on the state engine".into()];
    };
    let frames: Vec<_> = runtime_states()
        .into_iter()
        .map(|s| {
            let d = drawn(s);
            (s, super::paint::live_still(&body, size, d, d, f32::MIN, 0.0, 0.0, true, 1.0, false))
        })
        .collect();
    let mut out = Vec::new();
    for (i, (a, fa)) in frames.iter().enumerate() {
        for (b, fb) in &frames[i + 1..] {
            if same_frame(fa, fb) {
                out.push(format!("{} draws as {}", a.name(), b.name()));
            }
        }
    }
    out
}

/// The sidebar, the DM header and Details draw a Pilot's live state on its shape through the same state engine as the
/// 003 sheet. Every runtime state is its own frame on every shape at the sidebar's and Details' sizes; none falls back to
/// the house state or to another state's frame. The planted control takes one state's drawing away (asleep draws as
/// idle).
#[test]
fn every_runtime_state_draws_its_own_frame_on_every_look() {
    use super::bot_alloc::{seed_of, seed_with};
    use super::spec::MarkSpec;
    use super::states::State;
    for d in super::shapes::Shape::ALL {
        let spec = MarkSpec::from_seed(seed_with(d, 0));
        for size in [26.0, 56.0] {
            let on = super::paint::live_body(&spec, size).is_some();
            let live = |s: State| super::paint::live_state(on, s);
            let bad = live_fallbacks(&spec, size, &live);
            assert!(bad.is_empty(), "{d:?} at {size} px: {bad:?}");
            for s in runtime_states() {
                assert_eq!(live(s), s, "{d:?} draws {} as {}", s.name(), live(s).name());
            }
        }
    }
    let spec = MarkSpec::from_seed(seed_of(BotDesign::Acorn, 3));
    let removed = |s: State| super::paint::live_state(true, if s == State::Asleep { State::Idle } else { s });
    assert!(live_fallbacks(&spec, 26.0, &removed).iter().any(|b| b == "idle draws as asleep"), "control: a state removed is caught");
}
