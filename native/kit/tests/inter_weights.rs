//! The embedded Inter is one variable file. Each requested weight must be its own instance of the `wght` axis:
//! its own font id, its own advances, its own ink. Before the fix every weight resolved to the default instance
//! (400), so nothing in the app drew bold.

use std::borrow::Cow;

use std::sync::Arc;

use gpui::{
    font, px, Font, FontFeatures, FontId, FontRun, FontStyle, FontWeight, PlatformTextSystem,
    Point, RenderGlyphParams,
};
use gpui_apple::AppleTextSystem;

use nova_kit::typeface::INTER_TTF as INTER;

const SAMPLE: &str = "Hamburg";

fn inter(weight: f32) -> Font {
    Font {
        weight: FontWeight(weight),
        ..font(nova_kit::typeface::UI)
    }
}

fn system() -> AppleTextSystem {
    let ts = AppleTextSystem::new();
    ts.add_fonts(vec![Cow::Borrowed(INTER)])
        .expect("Inter loads");
    ts
}

/// The width of the sample at 16 px, and the font id its shaped run reports.
fn shape(ts: &AppleTextSystem, id: FontId) -> (f32, Vec<FontId>) {
    let line = ts.layout_line(
        SAMPLE,
        px(16.),
        &[FontRun {
            len: SAMPLE.len(),
            font_id: id,
            font_size: None,
        }],
    );
    (
        f32::from(line.width),
        line.runs.iter().map(|r| r.font_id).collect(),
    )
}

/// The summed coverage of the sample's glyphs, rasterised at 32 px.
fn ink(ts: &AppleTextSystem, id: FontId) -> u64 {
    let line = ts.layout_line(
        SAMPLE,
        px(32.),
        &[FontRun {
            len: SAMPLE.len(),
            font_id: id,
            font_size: None,
        }],
    );
    let mut sum = 0u64;
    for glyph in line.runs.iter().flat_map(|r| &r.glyphs) {
        let params = RenderGlyphParams {
            font_id: id,
            glyph_id: glyph.id,
            font_size: px(32.),
            subpixel_variant: Point::default(),
            scale_factor: 1.0,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        };
        let bounds = ts.glyph_raster_bounds(&params).expect("raster bounds");
        let (_, bytes) = ts.rasterize_glyph(&params, bounds).expect("glyph draws");
        sum += bytes.iter().map(|b| *b as u64).sum::<u64>();
    }
    sum
}

#[test]
fn each_weight_of_inter_is_its_own_font() {
    let ts = system();
    let weights = [400.0, 425.0, 500.0, 600.0];
    let ids: Vec<FontId> = weights
        .iter()
        .map(|w| ts.font_id(&inter(*w)).expect("Inter resolves"))
        .collect();
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            assert_ne!(a, b, "two weights of Inter share one font id: {ids:?}");
        }
    }
}

#[test]
fn a_heavier_weight_sets_wider_and_draws_more_ink() {
    let ts = system();
    let mut last = (0.0f32, 0u64);
    for w in [400.0, 425.0, 500.0, 600.0] {
        let id = ts.font_id(&inter(w)).expect("Inter resolves");
        let (width, run_ids) = shape(&ts, id);
        assert_eq!(
            run_ids,
            vec![id],
            "the shaped run of weight {w} maps back to the instance that set it"
        );
        let now = (width, ink(&ts, id));
        assert!(
            now.0 > last.0,
            "weight {w} sets {} px wide, the lighter weight {} px",
            now.0,
            last.0
        );
        assert!(
            now.1 > last.1,
            "weight {w} draws {} of ink, the lighter weight {}",
            now.1,
            last.1
        );
        last = now;
    }
}

/// Shaping one weight after another keeps each run on its own instance (the PostScript name alone cannot tell them
/// apart), in either order.
#[test]
fn shaped_runs_keep_their_weight_when_weights_alternate() {
    let ts = system();
    let regular = ts.font_id(&inter(400.0)).unwrap();
    let semibold = ts.font_id(&inter(600.0)).unwrap();
    for id in [semibold, regular, semibold, regular] {
        assert_eq!(shape(&ts, id).1, vec![id]);
    }
    let line = ts.layout_line(
        "HamHam",
        px(16.),
        &[
            FontRun {
                len: 3,
                font_id: regular,
                font_size: None,
            },
            FontRun {
                len: 3,
                font_id: semibold,
                font_size: None,
            },
        ],
    );
    let run_ids: Vec<FontId> = line.runs.iter().map(|r| r.font_id).collect();
    assert_eq!(
        run_ids,
        vec![regular, semibold],
        "a line of two weights keeps both"
    );
}

#[test]
fn the_same_weight_twice_is_the_same_cached_font() {
    let ts = system();
    // Inter is embedded with its wght axis cut to 400..600 (Good Company: three weights), so the probes stay inside it.
    let first = ts.font_id(&inter(500.0)).unwrap();
    let fonts_after_first = ts.font_id(&inter(550.0)).unwrap();
    assert_eq!(
        ts.font_id(&inter(500.0)).unwrap(),
        first,
        "the same request returns the same id"
    );
    // A different request for the same face and weight (the one embedded file serves italic too) reuses the
    // instance instead of building another.
    let italic = Font {
        style: FontStyle::Italic,
        ..inter(500.0)
    };
    assert_eq!(
        ts.font_id(&italic).unwrap(),
        first,
        "weight 500 is built once"
    );
    let next = ts.font_id(&inter(575.0)).unwrap();
    assert_eq!(
        next.0,
        fonts_after_first.0 + 1,
        "no font was built for the repeated weight"
    );
    // Past the axis, the weight clamps to the heaviest instance instead of making a new one per request.
    assert_eq!(
        ts.font_id(&inter(900.0)).unwrap(),
        ts.font_id(&inter(950.0)).unwrap(),
        "weights clamp to the axis"
    );
}

/// A weight instance keeps the features of the face it is built from: tabular figures stay tabular at 600.
#[test]
fn a_weight_instance_keeps_the_faces_features() {
    let ts = system();
    let width = |font: &Font, text: &str| {
        let id = ts.font_id(font).unwrap();
        f32::from(
            ts.layout_line(
                text,
                px(16.),
                &[FontRun {
                    len: text.len(),
                    font_id: id,
                    font_size: None,
                }],
            )
            .width,
        )
    };
    let plain = inter(600.0);
    let tabular = Font {
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        ..inter(600.0)
    };
    assert_ne!(
        width(&plain, "1111"),
        width(&plain, "0000"),
        "control: Inter's default figures are proportional"
    );
    assert_eq!(
        width(&tabular, "1111"),
        width(&tabular, "0000"),
        "tnum holds at weight 600"
    );
    let regular = Font {
        weight: FontWeight(400.0),
        ..tabular.clone()
    };
    let (heavy, light) = (width(&tabular, "Ham 0000"), width(&regular, "Ham 0000"));
    assert!(
        heavy > light,
        "with tnum on, 600 sets {heavy} px and 400 sets {light} px"
    );
}

/// Two loads of the family that differ in features, both at 600, are two fonts with one PostScript name and one
/// `wght`: a shaped run still reports the font that set it, in any order of use.
#[test]
fn two_feature_sets_at_one_weight_keep_their_own_runs() {
    let ts = system();
    let plain = ts.font_id(&inter(600.0)).unwrap();
    let tabular_font = Font {
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        ..inter(600.0)
    };
    let tabular = ts.font_id(&tabular_font).unwrap();
    assert_ne!(plain, tabular);
    let digits = |id: FontId, text: &str| {
        let line = ts.layout_line(
            text,
            px(16.),
            &[FontRun {
                len: text.len(),
                font_id: id,
                font_size: None,
            }],
        );
        (
            f32::from(line.width),
            line.runs.iter().map(|r| r.font_id).collect::<Vec<_>>(),
        )
    };
    for id in [plain, tabular, plain, tabular] {
        assert_eq!(
            digits(id, "1111").1,
            vec![id],
            "a digit run reports the font that set it"
        );
    }
    assert_eq!(
        digits(tabular, "1111").0,
        digits(tabular, "0000").0,
        "the tnum run has equal digit advances"
    );
    assert_ne!(
        digits(plain, "1111").0,
        digits(plain, "0000").0,
        "the plain run does not"
    );
    let line = ts.layout_line(
        "11110000",
        px(16.),
        &[
            FontRun {
                len: 4,
                font_id: plain,
                font_size: None,
            },
            FontRun {
                len: 4,
                font_id: tabular,
                font_size: None,
            },
        ],
    );
    assert_eq!(
        line.runs.iter().map(|r| r.font_id).collect::<Vec<_>>(),
        vec![plain, tabular]
    );
}

/// Weights snap to steps of 25 and clamp to the axis, so no stream of requests can build fonts without bound; a
/// weight that is not a number draws the face as it is.
#[test]
fn arbitrary_weights_build_a_bounded_set_of_fonts() {
    let ts = system();
    let id = |w: f32| ts.font_id(&inter(w)).unwrap();
    // Inside the embedded 400..600 axis (Inter, three weights).
    assert_eq!(id(501.0), id(500.0));
    assert_eq!(id(512.0), id(500.0));
    assert_eq!(id(513.0), id(525.0));
    assert_ne!(id(525.0), id(500.0));
    assert_eq!(id(50.0), id(100.0), "under the axis clamps to its lightest");
    assert_ne!(id(400.0), id(600.0));
    let mut all: Vec<usize> = (0..=10_000).map(|i| id(i as f32 / 10.0).0).collect();
    all.sort_unstable();
    all.dedup();
    assert!(
        all.len() <= 33,
        "{} fonts built for the weights 0 to 1000; Inter's axis has 33 steps of 25",
        all.len()
    );
    for odd in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(id(odd), id(400.0), "weight {odd} draws the face as it is");
    }
}

/// A character Inter lacks (an emoji, a CJK ideograph) falls back to a system font inside weighted text; the Inter
/// runs around it keep the 600 instance.
#[test]
fn a_fallback_run_inside_weighted_text_leaves_the_weight_alone() {
    let ts = system();
    let semibold = ts.font_id(&inter(600.0)).unwrap();
    let regular = ts.font_id(&inter(400.0)).unwrap();
    for text in ["Ham \u{1F600} burg", "Ham \u{6F22} burg"] {
        let line = ts.layout_line(
            text,
            px(16.),
            &[FontRun {
                len: text.len(),
                font_id: semibold,
                font_size: None,
            }],
        );
        let ids: Vec<FontId> = line.runs.iter().map(|r| r.font_id).collect();
        assert!(
            ids.len() >= 3,
            "{text:?} shapes as Inter, a fallback, Inter: {ids:?}"
        );
        assert_eq!(
            (ids[0], *ids.last().unwrap()),
            (semibold, semibold),
            "{text:?}: {ids:?}"
        );
        assert!(
            ids.iter().all(|id| *id != regular),
            "{text:?}: no run drops to 400: {ids:?}"
        );
        assert!(
            ids.iter().any(|id| *id != semibold),
            "{text:?}: the fallback is its own font: {ids:?}"
        );
    }
}

/// The weight an instance is built at, on made-up axes: snapped to 25, clamped, and nothing built (the face as it
/// is) for the default weight, a weight that is not a number, or an axis a broken font file could carry.
#[test]
fn the_instance_weight_survives_a_malformed_axis() {
    use gpui_apple::variable_weight as w;
    assert_eq!(w(600.0, 100.0, 400.0, 900.0), Some(600));
    assert_eq!(w(612.0, 100.0, 400.0, 900.0), Some(600));
    assert_eq!(w(613.0, 100.0, 400.0, 900.0), Some(625));
    assert_eq!(w(2000.0, 100.0, 400.0, 900.0), Some(900));
    assert_eq!(w(1.0, 100.0, 400.0, 900.0), Some(100));
    assert_eq!(
        w(650.0, 210.0, 400.0, 640.0),
        Some(640),
        "an axis end off the step is still reachable"
    );
    assert_eq!(
        w(400.0, 100.0, 400.0, 900.0),
        None,
        "the default weight is the face itself"
    );
    assert_eq!(w(405.0, 100.0, 400.0, 900.0), None);
    assert_eq!(w(600.0, 900.0, 400.0, 100.0), None, "min above max");
    assert_eq!(w(600.0, 0.0, 0.0, 0.0), None, "an empty axis");
    assert_eq!(
        w(0.0, 0.0, 400.0, 900.0),
        None,
        "weight 0 is not an instance"
    );
    for nan in [f64::NAN, f64::INFINITY] {
        assert_eq!(w(600.0, nan, 400.0, 900.0), None);
        assert_eq!(w(600.0, 100.0, nan, 900.0), None);
        assert_eq!(w(600.0, 100.0, 400.0, nan), None);
    }
    for odd in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(w(odd, 100.0, 400.0, 900.0), None);
    }
}
