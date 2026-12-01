//! Inline code draws at BRAND's mono 13 inside body text at 15 (review 15 #7). GPUI had one size per line, so code
//! in a message drew at 15. The vendor patch gives a run its own size (`TextRun::font_size`): the macOS text system
//! shapes it at that size, the line keeps the 15 line's baseline, wrapping and the selection's x positions read the
//! smaller glyphs, and the painter draws them at the run's size.

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{
    font, px, Font, Pixels, PlatformTextSystem, RenderGlyphParams, SharedString, TextRun, TextSystem,
    WindowTextSystem,
};
use gpui_apple::AppleTextSystem;

use nova_kit::typeface::{INTER_TTF, MONO, MONO_TTF, UI};

const LINE: f32 = 15.;
const CODE: f32 = 13.;

fn systems() -> (Arc<AppleTextSystem>, WindowTextSystem) {
    let ts = Arc::new(AppleTextSystem::new());
    ts.add_fonts(vec![Cow::Borrowed(INTER_TTF), Cow::Borrowed(MONO_TTF)]).expect("fonts load");
    (ts.clone(), WindowTextSystem::new(Arc::new(TextSystem::new(ts))))
}

fn run(len: usize, f: Font, size: Option<f32>) -> TextRun {
    TextRun { len, font: f, font_size: size.map(px), ..TextRun::default() }
}

/// `before`, then `code` in the mono face at `code_size` (`None` is the line's size), then `after`.
fn runs(before: &str, code: &str, after: &str, code_size: Option<f32>) -> (SharedString, Vec<TextRun>) {
    let text: SharedString = format!("{before}{code}{after}").into();
    let runs = vec![
        run(before.len(), font(UI), None),
        run(code.len(), font(MONO), code_size),
        run(after.len(), font(UI), None),
    ];
    (text, runs)
}

/// The ink height of the mono 'd' at `size`, as the painter rasterizes it.
fn ink_height(ts: &AppleTextSystem, size: Pixels) -> f32 {
    let id = ts.font_id(&font(MONO)).unwrap();
    let glyph = ts.glyph_for_char(id, 'd').unwrap();
    let params = RenderGlyphParams {
        font_id: id,
        glyph_id: glyph,
        font_size: size,
        subpixel_variant: Default::default(),
        scale_factor: 2.,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    ts.glyph_raster_bounds(&params).unwrap().size.height.0 as f32 / 2.
}

#[test]
fn inline_code_shapes_and_paints_at_13_on_the_15_lines_baseline() {
    let (ts, text_system) = systems();
    let (text, sized) = runs("see ", "code_size", " here", Some(CODE));
    let line = text_system.shape_line(text.clone(), px(LINE), &sized, None);
    let layout: &gpui::LineLayout = &line;
    let code = layout.runs.iter().find(|r| r.glyphs.iter().any(|g| (4..13).contains(&g.index))).unwrap();
    assert_eq!(code.font_size, Some(px(CODE)), "the code run records its own size");
    assert!(layout.runs.iter().filter(|r| !std::ptr::eq(*r, code)).all(|r| r.font_size.is_none()), "prose keeps the line's");

    // Its advances are the 13 px ones: the same span the code takes when a whole line is set at 13.
    let alone = text_system.shape_line("code_size".into(), px(CODE), &[run(9, font(MONO), None)], None);
    let span = layout.x_for_index(13) - layout.x_for_index(4);
    assert!((span - alone.width).abs() < px(0.5), "code spans {span:?}, at 13 it is {:?}", alone.width);

        let (prose, prose_runs) = runs("see ", "code_size", " here", None);
    let at_15 = text_system.shape_line(prose, px(LINE), &prose_runs, None);
    // The line's one baseline sits under the taller of Inter at 15 and mono at 13, not mono at 15.
    let prose_alone = text_system.shape_line("see".into(), px(LINE), &[run(3, font(UI), None)], None);
    assert_eq!(layout.ascent, prose_alone.ascent.max(alone.ascent), "the line is as tall as its runs at their sizes");
    assert!(layout.ascent <= at_15.ascent, "13 code does not raise the line as 15 code does");
    assert!(layout.width < at_15.width, "13 code is narrower than 15 code");

    // The painter rasterizes at the run's size: a 13 'd' is 13/15 the height of a 15 one.
    let paint_size = code.font_size.unwrap_or(layout.font_size);
    let ratio = ink_height(&ts, paint_size) / ink_height(&ts, px(LINE));
    assert!((ratio - CODE / LINE).abs() < 0.08, "code ink is {ratio} of the line's, wants {}", CODE / LINE);
}

#[test]
fn a_line_with_13_code_wraps_and_selects_by_the_smaller_glyphs() {
    let (_, text_system) = systems();
    let (text, sized) = runs("Run ", "cargo test --workspace --all-features", " first", Some(CODE));
    let (_, full) = runs("Run ", "cargo test --workspace --all-features", " first", None);
    let w13 = text_system.shape_line(text.clone(), px(LINE), &sized, None).width;
    let w15 = text_system.shape_line(text.clone(), px(LINE), &full, None).width;
    assert!(w13 < w15);

    // Between the two widths, the 13 line fits on one line where the 15 one wraps.
    let between = (w13 + w15) / 2.;
    let one = text_system.shape_text(text.clone(), px(LINE), &sized, Some(between), None).unwrap();
    assert!(one[0].wrap_boundaries().is_empty(), "13 code fits in {between:?}");
    let two = text_system.shape_text(text.clone(), px(LINE), &full, Some(between), None).unwrap();
    assert!(!two[0].wrap_boundaries().is_empty(), "15 code wraps at {between:?}");

    // At a narrow width it wraps, and every wrapped row stays inside the width.
    let narrow = px(120.);
    let wrapped = text_system.shape_text(text.clone(), px(LINE), &sized, Some(narrow), None).unwrap();
    let rows = &wrapped[0];
    assert!(rows.wrap_boundaries().len() >= 2, "the long code wraps at 120");
    let layout = &rows.unwrapped_layout;
    let mut starts = vec![px(0.)];
    starts.extend(rows.wrap_boundaries().iter().map(|b| layout.runs[b.run_ix].glyphs[b.glyph_ix].position.x));
    starts.push(layout.width);
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] <= narrow + px(0.5), "a row is {:?} wide, past {narrow:?}", pair[1] - pair[0]);
    }

    // Selection: a click on the code's last glyph lands on that glyph's index, and the caret positions round-trip.
    let line_height = px(22.);
    for ix in [4usize, 10, 20, 40] {
        let at = rows.position_for_index(ix, line_height).unwrap();
        let back = rows.index_for_position(at + gpui::point(px(0.5), px(1.)), line_height);
        assert_eq!(back.unwrap_or_else(|i| i), ix, "index {ix} at {at:?} selects back to itself");
    }
}
