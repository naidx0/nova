//! Your picture: a photo from disk cropped to your disc, or one of the twelve colours with your initials. Two ways in: a
//! click on your face in the sidebar's foot opens the picker beside it (`crate::pages::foundations::picture_corner`),
//! and Settings > Profile has the same controls under your name ([`buttons`], [`colours`]). Whatever you set shows at
//! once wherever your face draws (`crate::people`, `nova_kit::marks::own`).

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Hsla, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled};
use nova_kit::controls::{Button, ButtonKind};
use nova_kit::marks::{colour_fill, OFFERED_COLOURS};
use nova_kit::typeface::{label, Role};
use nova_kit::controls::card::PILL_H;
use nova_kit::units::{sp_2, sp_4};
use nova_kit::{u, ActiveTheme};

use crate::people;

/// The Colour row on Settings > Profile: the colours' two rows and a step above and below them.
pub const COLOUR_ROW_H: f32 = 2. * PILL_H + sp_2 + 2. * sp_4;

/// What the last Choose photo said when the file was not a picture; the next choice clears it.
#[derive(Default)]
struct Said(Option<String>);
impl gpui::Global for Said {}

/// Forgets what the last Choose photo said, as the picker opens afresh.
pub fn forget_said(cx: &mut App) {
    cx.set_global(Said::default());
}

/// Choose photo, and Use initials while your photo shows: side by side on a settings row, or `stacked` one under the
/// other across the picker's width, so neither runs past its padding at any text size.
pub fn buttons(stacked: bool, _cx: &App) -> Div {
    let photo = nova_kit::marks::own_photo().is_some();
    let slot = move |sel: &'static str, b: Button| {
        let d = div().debug_selector(move || sel.into());
        if stacked { d.w_full().flex().child(b.fill()) } else { d.child(b) }
    };
    let pick_photo = Button::setting("picture-choose", "Choose photo", ButtonKind::Secondary).icon("image").on_click(|_, _, cx| choose(cx));
    let back = Button::setting("picture-initials", "Use initials", ButtonKind::Secondary).on_click(|_, _, cx| use_initials(cx));
    div()
        .flex()
        .gap(u(sp_2))
        .map(|d| if stacked { d.w_full().flex_col() } else { d.items_center() })
        .child(slot("picture-choose", pick_photo))
        .when(photo, |d| d.child(slot("picture-initials", back)))
}

/// What the last Choose photo said, when the file was not a picture.
pub fn said(cx: &App) -> Option<Div> {
    let words = cx.try_global::<Said>().and_then(|s| s.0.clone())?;
    Some(div().debug_selector(|| "picture-said".into()).child(label(words, Role::SECONDARY, cx.theme().bad_text)))
}

/// The twelve colours in two rows of six round the hue wheel, drawn like the Pilots' (`marks::colour_dot`); the one
/// your disc wears is ringed while it shows your initials. A pick goes back to your initials, in that colour.
pub fn colours(cx: &App) -> Div {
    let worn = nova_kit::marks::own_photo().is_none().then(people::my_colour);
    let per_row = OFFERED_COLOURS.len().div_ceil(2) as f32;
    let w = per_row * PILL_H + (per_row - 1.) * sp_2;
    let mut dots = div().debug_selector(|| "picture-colours".into()).w(u(w)).flex().flex_wrap().justify_center().gap(u(sp_2));
    for c in OFFERED_COLOURS {
        let ink: Hsla = gpui::rgb(colour_fill(c)).into();
        dots = dots.child(super::marks::colour_dot(format!("picture-colour-{c}"), ink, worn == Some(c), cx).on_click(move |_, _, cx| pick(c, cx)));
    }
    dots
}

/// Choose photo: the system's file dialog; the photo is cropped and kept off the UI thread, then shown.
fn choose(cx: &mut App) {
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let keep = people::picture_path();
        let made = cx.background_executor().spawn(async move { people::make_picture(&path, keep.as_deref()) }).await;
        let _ = cx.update(|cx| {
            let said = match made {
                Ok(img) => {
                    people::show_picture(&img);
                    None
                }
                Err(words) => Some(words),
            };
            cx.set_global(Said(said));
            cx.refresh_windows();
        });
    })
    .detach();
}

fn use_initials(cx: &mut App) {
    people::clear_picture();
    cx.set_global(Said::default());
    cx.refresh_windows();
}

fn pick(c: usize, cx: &mut App) {
    people::clear_picture();
    people::set_colour(c);
    cx.set_global(Said::default());
    cx.refresh_windows();
}

/// The picture the scene shots wear (`SEQUENCE_SHOT_PICTURE`): the onboarding sky's right-hand square, where its blue
/// meets the warm light. Shown only; nothing is kept.
pub fn show_sample() {
    let Ok(sky) = image::load_from_memory(crate::pages::foundations::onboarding::preview::SKY_DAY_JPG) else { return };
    let side = sky.height().min(sky.width());
    let square = sky.crop_imm(sky.width() - side, 0, side, side).resize_to_fill(people::PICTURE_PX, people::PICTURE_PX, image::imageops::FilterType::Lanczos3);
    people::show_picture(&square.to_rgba8());
}
