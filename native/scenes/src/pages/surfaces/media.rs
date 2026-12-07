//! COMPONENTS G "PDF viewer" (206), "Video and audio player" (210) and "Slides viewer" (211).
//!
//! The PDF pages are drawn as page previews (title, text lines, highlights) from the document's
//! outline; rendering the real pages needs PDFium or the lazy webview (docs/redesign/SPIKE-GPUI.md
//! "Surfaces"). Video shows its poster frame and real duration (read from the MP4 header); playing
//! needs the webview on Windows. Slides read the deck outline.

use gpui::prelude::FluentBuilder;
use gpui::{div, img, px, relative, AnyElement, App, Div, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::Button;
use nova_kit::icons::icon;
use nova_kit::typeface::label;
use nova_kit::{u, ActiveTheme, Theme};
use nova_kit::units::{sp_2, sp_4, sp_5, sp_7, sp_8, sp_12, sp_16};

use super::data::{self, file_name, Kind, Workspace};
use super::files::picture;
use super::tokens::glyph;
use super::widgets::{at, crow, hover_box, notice, role, sub_toolbar, MONO12, TEXT12, TEXT13, TEXT14};
use super::{tokens, update, PaneState};

/// A text line on a PDF page.
const PDF_LINE_H: f32 = 5.0;
/// A PDF page.
const PDF_PAGE_H: f32 = 400.0;
/// The highlighted search hit on a PDF page.
const PDF_HIT_H: f32 = 17.0;
/// The video frame.
const VIDEO_H: f32 = 350.0;
/// The video scrub row.
const SCRUB_H: f32 = 36.0;
/// The scrub track.
const SCRUB_TRACK_H: f32 = 2.0;
/// The audio waveform.
const WAVE_H: f32 = 30.0;
/// The audio card.
const AUDIO_CARD_H: f32 = 84.0;
/// The audio clock.
const CLOCK_H: f32 = 20.0;
/// A slide thumbnail.
const SLIDE_THUMB_H: f32 = 84.0;
/// A rule on a slide.
const SLIDE_RULE_H: f32 = 1.5;
/// The slide stage.
const SLIDE_H: f32 = 255.4;
/// The slide footer row.
const SLIDE_FOOT_H: f32 = 44.6;

fn frame(glyph: &'static str, file: &str, right: AnyElement, body: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(sub_toolbar(glyph, file.to_string(), Some(right), cx))
        .child(div().flex_1().min_h(px(0.)).relative().child(body))
        .into_any_element()
}

// ---------------------------------------------------------------------------------------------
// PDF

/// A page preview: its title, paragraphs as line widths (fractions of the measure) and an
/// optional highlighted sentence after them.
pub struct PdfPage {
    pub title: &'static str,
    pub paragraphs: &'static [&'static [f32]],
    pub highlight: Option<&'static str>,
}

/// The outline of docs/brand-guide.pdf (the fixture file has the same two pages).
pub const GUIDE: [PdfPage; 2] = [
    PdfPage {
        title: "Brand guide",
        paragraphs: &[&[1.0, 0.96, 0.99, 0.79, 1.0, 0.94, 0.6], &[1.0, 0.97, 0.88, 0.99, 0.72, 1.0, 0.95, 0.4]],
        highlight: None,
    },
    PdfPage {
        title: "4. Voice",
        paragraphs: &[&[1.0, 0.96, 0.99, 0.79, 1.0, 0.94, 0.6], &[1.0, 0.97, 0.88, 0.99, 0.72, 1.0, 0.95, 0.4]],
        highlight: Some("Use the active voice in every headline."),
    },
];

fn pdf_page(p: &PdfPage, t: &Theme, highlight: gpui::Hsla) -> Div {
    let mut lines = div().flex().flex_col();
    for (pi, para) in p.paragraphs.iter().enumerate() {
        for (li, w) in para.iter().enumerate() {
            lines = lines.child(
                div()
                    .mt(u(if li == 0 && pi > 0 { sp_7 } else if li == 0 { 0. } else { sp_4 }))
                    .w(relative(*w))
                    .h(u(PDF_LINE_H))
                    .rounded(u(nova_kit::units::radius::PILL))
                    .bg(gpui::rgb(0xe6e6ea)),
            );
        }
    }
    div()
        .flex_none()
        .w(u(300.))
        .h(u(PDF_PAGE_H))
        .bg(gpui::white())
        .border(u(0.5))
        .border_color(t.border_card)
        .shadow(t.shadow_toast())
        .pl(u(sp_12))
        .pr(u(sp_12))
        .child(crow(26.7, 36.6, 20.).child(label(p.title, role(13.5, FontWeight::SEMIBOLD, false), gpui::rgb(0x141416).into())))
        .child(at(26.7, 53.).w(u(247.3)).child(lines))
        .when_some(p.highlight, |d, h| {
            d.child(at(26.7, 247.).w(u(247.3)).h(u(PDF_HIT_H)).bg(highlight).flex().items_center().pl(u(sp_2)).child(label(h, role(9., FontWeight::NORMAL, false), gpui::rgb(0x141416).into())))
        })
}

pub fn pdf(st: &Entity<PaneState>, ws: &dyn Workspace, file: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = Theme::light();
    let s = tokens(cx);
    let right = Button::secondary("pdf-download", "Download").icon("chevron-down").into_any_element();
    #[cfg(feature = "webview")]
    if let Some(slot) = super::web::slot(st, &format!("pdf:{file}"), cx) {
        return frame(glyph::PDF, file, right, super::web::area(slot, window, cx), cx);
    }
    // A click on a page opens the document in the platform's viewer (feature `webview`).
    let open_viewer = {
        let st = st.clone();
        let abs = ws.abs(file);
        let key = format!("pdf:{file}");
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            #[cfg(feature = "webview")]
            if let Some(p) = abs.as_ref() {
                super::web::open(&st, key.clone(), nova_surfaces::webview::Source::file(p), cx);
            }
            let _ = (&st, &abs, &key, &cx);
        }
    };
    let _ = &window;
    let body: AnyElement = if ws.abs(file).is_none() {
        notice(format!("Cannot find {file}"), cx).bg(s.well).into_any_element()
    } else {
        div()
            .id("pdf-pages")
            .cursor_pointer()
            .on_click(open_viewer)
            .size_full()
            .bg(s.well)
            .overflow_y_scroll()
            .child(div().flex().justify_center().gap(u(24.)).pt(u(sp_16)).pb(u(sp_16)).children(GUIDE.iter().map(|p| pdf_page(p, &t, s.highlight))))
            .into_any_element()
    };
    frame(glyph::PDF, file, right, body, cx)
}

// ---------------------------------------------------------------------------------------------
// Video and audio

/// Duration in whole seconds from an MP4/M4A file's `mvhd` box.
pub fn mp4_duration(bytes: &[u8]) -> Option<u32> {
    let i = bytes.windows(4).position(|w| w == b"mvhd")?;
    let b = &bytes[i + 4..];
    let be32 = |o: usize| Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?));
    let be64 = |o: usize| Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?));
    let (scale, dur) = match *b.first()? {
        1 => (be32(20)? as u64, be64(24)?),
        _ => (be32(12)? as u64, be32(16)? as u64),
    };
    (scale > 0).then(|| ((dur + scale / 2) / scale) as u32)
}

pub fn clock(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Waveform peaks (0..1) for an audio file: a stable shape from its bytes until real peaks come
/// from the back end.
pub fn peaks(bytes: &[u8], n: usize) -> Vec<f32> {
    let mut h: u32 = 2166136261;
    (0..n)
        .map(|i| {
            for &b in bytes.iter().skip(i * 97 % bytes.len().max(1)).take(16) {
                h = (h ^ b as u32).wrapping_mul(16777619);
            }
            let x = i as f32 / n as f32;
            let env = (0.55 + 0.45 * (x * 9.0).sin().abs()) * (1.0 - x * 0.5);
            ((0.2 + (h % 1000) as f32 / 1000.0 * 0.8) * env).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn player(st: &Entity<PaneState>, ws: &dyn Workspace, file: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let playing = st.read(cx).playing;
    let right = Button::secondary("media-transcript", "Transcript").icon(glyph::DOC).into_any_element();
    let Ok(bytes) = ws.read(file) else {
        return frame(glyph::VIDEO, file, right, notice(format!("Cannot read {file}"), cx).bg(s.well), cx);
    };
    let total = mp4_duration(&bytes).unwrap_or(0);
    let at_secs = 42.min(total);
    let poster = picture(ws, &format!("{}.poster.png", file.trim_end_matches(".mp4")), nova_kit::frame_cache::Drawer::new(window, cx));
    #[cfg(feature = "webview")]
    let live = super::web::slot(st, &format!("video:{file}"), cx);
    let st2 = st.clone();
    let abs = ws.abs(file);
    let key = format!("video:{file}");
    let play = hover_box("media-play", gpui::white(), window, cx)
        .debug_selector(|| "media-play".into())
        .size(u(56.))
        .rounded_full()
        .bg(gpui::white().opacity(0.92))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, w, cx| {
            // Playing needs a media engine: the lazy webview plays the file itself.
            #[cfg(feature = "webview")]
            if let Some(p) = abs.as_ref() {
                super::web::open(&st2, key.clone(), nova_surfaces::webview::Source::file(p), cx);
            }
            let _ = (&abs, &key);
            update(&st2, w, cx, |s| s.playing = !s.playing)
        })
        .child(if playing { icon("pause", 18., gpui::rgb(0x141416).into()) } else { icon("play", 18., gpui::rgb(0x141416).into()).ml(u(2.)) });
    let video = div()
        .relative()
        .w(u(620.))
        .h(u(VIDEO_H))
        .rounded(u(8.))
        .overflow_hidden()
        .bg(gpui::rgb(0x1f2a44))
        .when_some(poster, |d, (src, _, _)| d.child(img(src).absolute().left_0().top_0().size_full().rounded(u(8.))))
        .child(div().absolute().left_0().top_0().size_full().flex().items_center().justify_center().child(play))
        .child(crow(13.6, 331., 18.).child(label(file_name(file).to_string(), TEXT13, gpui::white())));
    #[cfg(feature = "webview")]
    let video = match live {
        Some(slot) => div().relative().w(u(620.)).h(u(VIDEO_H)).rounded(u(8.)).overflow_hidden().child(super::web::area(slot, window, cx)),
        None => video,
    };
    let progress = if total > 0 { at_secs as f32 / total as f32 } else { 0. };
    let scrub = div()
        .w(u(620.))
        .h(u(SCRUB_H))
        .relative()
        .child(crow(2., 18., 20.).child(icon("play", 12., t.text3)).child(label(clock(at_secs), MONO12, t.text3).ml(u(sp_5))))
        .child(
            div()
                .absolute()
                .left(u(59.))
                .right(u(37.))
                .top(u(17.))
                .h(u(SCRUB_TRACK_H))
                .rounded(u(nova_kit::units::radius::PILL))
                .bg(t.hairline)
                .child(div().w(relative(progress)).h_full().rounded(u(nova_kit::units::radius::PILL)).bg(t.text1)),
        )
        .child(div().absolute().right_0().top_0().h(u(SCRUB_H)).flex().items_center().child(label(clock(total), MONO12, t.text3)));
    // The voice-over that sits next to the film in media/.
    let audio_path = "media/voiceover-take-2.m4a";
    let audio = ws.read(audio_path).ok().map(|a| {
        let secs = mp4_duration(&a).unwrap_or(0);
        let pk = peaks(&a, 98);
        let played = 0.43;
        let mut wave = div().flex().items_center().gap(u(sp_2)).h(u(WAVE_H));
        for (i, p) in pk.iter().enumerate() {
            let frac = i as f32 / pk.len() as f32;
            let tail = frac > 0.78;
            let h = if tail { 2.5 } else { (p * 22.0).max(4.0) };
            wave = wave.child(div().w(u(2.5)).h(u(h)).rounded(u(nova_kit::units::radius::PILL)).bg(if frac < played { t.text1 } else { t.text3 }));
        }
        div()
            .relative()
            .w(u(620.))
            .h(u(AUDIO_CARD_H))
            .rounded(u(nova_kit::units::radius::CARD))
            .border(u(0.5))
            .border_color(t.border_card)
            .child(crow(42.4, 20., 20.).child(label(file_name(audio_path).to_string(), TEXT14, t.text1)))
            .child(crow(15., 41.7, 20.).child(icon(glyph::WAVE, 14., t.text2)))
            .child(at(42.4, 32.5).w(u(528.)).overflow_hidden().child(wave))
            .child(div().absolute().right(u(15.)).top(u(31.7)).h(u(CLOCK_H)).flex().items_center().child(label(clock(secs), TEXT12, t.text3)))
    });
    let body = div()
        .size_full()
        .bg(s.well)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(video)
        .child(scrub.mt(u(0.)))
        .when_some(audio, |d, a| d.child(a.mt(u(8.))));
    frame(glyph::VIDEO, file, right, body, cx)
}

// ---------------------------------------------------------------------------------------------
// Slides

pub fn slides(st: &Entity<PaneState>, file: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let deck = data::slides();
    let sel = st.read(cx).slide.min(deck.len().saturating_sub(1));
    let page = Theme::light();
    let right = Button::secondary("slides-present", "Present").icon("play").into_any_element();
    let mut rail = div().id("slides-rail").flex_none().w(u(200.)).h_full().bg(s.pane).border_r(u(1.)).border_color(t.hairline).overflow_y_scroll().pt(u(sp_8)).flex().flex_col().gap(u(sp_7));
    for (i, sl) in deck.iter().enumerate() {
        let on = i == sel;
        let st2 = st.clone();
        rail = rail.child(
            div()
                .relative()
                .h(u(SLIDE_THUMB_H))
                .child(crow(19., 7.9, 14.).child(label((i + 1).to_string(), TEXT12, t.text3)))
                .child(
                    div()
                        .id(ElementId::Name(format!("slide-{i}").into()))
                        .absolute()
                        .left(u(35.7))
                        .top_0()
                        .w(u(150.))
                        .h(u(SLIDE_THUMB_H))
                        .rounded(u(6.))
                        .bg(page.bg)
                        .border(u(if on { 2. } else { 0.5 }))
                        .border_color(if on { t.border_strong } else { t.border_card })
                        .cursor_pointer()
                        .on_click(move |_, w, cx| update(&st2, w, cx, |s| s.slide = i))
                        .child(crow(12.3, 68.4, 14.).child(label(sl.title.clone(), role(10., FontWeight::SEMIBOLD, false), page.text1))),
                ),
        );
    }
    let sl = &deck[sel];
    let mut cols = div().flex().gap(u(sp_12));
    for (name, price, note) in &sl.columns {
        cols = cols.child(
            div()
                .w(u(98.8))
                .flex()
                .flex_col()
                .child(div().h(u(SLIDE_RULE_H)).w_full().bg(page.text1))
                .child(label(name.clone(), role(14.5, FontWeight::NORMAL, false), page.text2).mt(u(16.)))
                .child(label(price.clone(), role(30., FontWeight::BOLD, false), page.text1).mt(u(14.)))
                .child(label(note.clone(), role(13.5, FontWeight::NORMAL, false), page.text2).mt(u(14.))),
        );
    }
    let card = div()
        .relative()
        .w(u(458.))
        .h(u(SLIDE_H))
        .rounded(u(6.))
        .bg(page.bg)
        .shadow(page.shadow_popover())
        .border(u(0.5))
        .border_color(t.border_card)
        .child(crow(51.7, 51.1, 18.).child(label(sl.kicker.clone(), TEXT13, page.text3)))
        .child(crow(51.7, 85., 34.).child(label(sl.title.clone(), role(28., FontWeight::BOLD, false), page.text1)))
        .child(at(51.7, 116.6).child(cols));
    let stage = div()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .flex()
        .flex_col()
        .bg(s.stage)
        .child(div().flex_1().min_h(px(0.)).flex().items_center().justify_end().pr(u(sp_12)).child(card))
        .child(
            div()
                .flex_none()
                .h(u(SLIDE_FOOT_H))
                .bg(t.bg)
                .border_t(u(1.))
                .border_color(t.hairline)
                .flex()
                .items_center()
                .pl(u(sp_12))
                .child(label(if sl.notes.is_empty() { "No speaker notes".into() } else { sl.notes.clone() }, TEXT14, t.text2)),
        );
    let _ = window;
    let body = div().size_full().flex().flex_row().child(rail).child(stage);
    frame(Kind::Slides.glyph(), file, right, body, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_come_from_the_fixture_files() {
        let ws = super::super::data::DiskWorkspace::fixture();
        let film = ws.read("media/launch-film-v3.mp4").unwrap();
        assert_eq!(mp4_duration(&film), Some(121));
        assert_eq!(clock(121), "2:01");
        let vo = ws.read("media/voiceover-take-2.m4a").unwrap();
        assert_eq!(mp4_duration(&vo).map(clock).as_deref(), Some("1:12"));
        assert_eq!(mp4_duration(b"not a movie"), None);
        let p = peaks(&vo, 98);
        assert_eq!(p.len(), 98);
        assert!(p.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(p, peaks(&vo, 98), "stable between frames");
    }
}
