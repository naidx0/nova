//! The picture of a site, and help for one that hardly stands out from what is behind it: one of one colour is drawn in the
//! colour of the words, any other lies on a small plate in that colour.

use std::sync::Arc;

use stencil_ui::color::{Rgb8, Rgba};
use stencil_ui::gfx::{ImageData, ImageFormat, Insets, Radii, Sampling};
use stencil_ui::{Document, ImageKey, NodeId, PaintCx, Painted, ui};

use super::Pixels;
use crate::signs::boxed::{Of, boxed, theirs};
use crate::start::Icon;

/// So wide is one everywhere.
pub const SIDE: f32 = 16.0;
/// What one has to make out needs this much contrast (WCAG 2, 1.4.11).
const STANDS_OUT: f64 = 3.0;
/// That much of a picture has to have it, in parts of all that is drawn. A white letter on a dark ground of its own is enough.
const ENOUGH: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Help {
    None,
    Words,
    Plate,
}

struct Shown {
    of: Arc<ImageData>,
    whole: ImageKey,
    /// Only its shape.
    shape: ImageKey,
    /// What it needs on this ground.
    help: Option<(Rgb8, Help)>,
    /// It is drawn as it is on any ground.
    free: bool,
}

/// The colours that are there, without those of an edge that is half see-through.
fn colours(of: &ImageData) -> impl Iterator<Item = Rgb8> + '_ {
    of.bytes.as_chunks::<4>().0.iter().filter(|dot| dot[3] > 127).map(|dot| {
        let plain = |c: u8| (u32::from(c) * 255 / u32::from(dot[3])).min(255) as u8;
        Rgb8([plain(dot[0]), plain(dot[1]), plain(dot[2])])
    })
}

fn help(of: &ImageData, ground: Rgb8) -> Help {
    let all: Vec<_> = colours(of).collect();
    if all.iter().filter(|it| it.contrast(ground) >= STANDS_OUT).count() * ENOUGH >= all.len() {
        return Help::None;
    }
    // One that fills its place has no shape to draw.
    let shape = all.len() * 20 < of.bytes.len() / 4 * 19;
    let one = (0..3).all(|c| {
        let (least, most) = all.iter().fold((255, 0), |(a, b), it| (it.0[c].min(a), it.0[c].max(b)));
        most - least < 48
    });
    if shape && one { Help::Words } else { Help::Plate }
}

impl Painted for Shown {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        // What is under the pointer or chosen is a little lighter. A picture that changes with it would flicker.
        let ground = cx.doc.canvas_color().to_rgba8().rgb();
        let known = self.help.filter(|it| it.0 == ground).map(|it| it.1).or(self.free.then_some(Help::None));
        let help = known.unwrap_or_else(|| help(&self.of, ground));
        self.help = Some((ground, help));
        let (Some(whole), Some(shape)) = (cx.image(self.whole), cx.image(self.shape)) else { return };
        let (mut place, radii) = (cx.content.raw(), cx.radii());
        // Between two dots each of its own would be spread over both.
        let dot = |it: f32| (it * cx.scale).round() / cx.scale;
        (place.x, place.y) = (dot(place.x), dot(place.y));
        match help {
            Help::None => cx.scene.image(place, radii, whole, 1.0, Sampling::Linear),
            Help::Words => cx.scene.mask(place, shape, &cx.style.color(stencil_ui::css::Property::Color).into()),
            Help::Plate => {
                let words = cx.style.var_color("--words").unwrap_or(Rgba::WHITE);
                // Round it, for a smaller picture would be a blurred one.
                cx.scene.fill(place.inset(&Insets::splat(-1.0)), Radii::all(4.0), &words.into());
                cx.scene.image(place, radii, whole, 1.0, Sampling::Linear);
            }
        }
    }
}

pub fn shows(doc: &mut Document, node: NodeId, icon: &Pixels) {
    draws(doc, node, icon, false);
}

/// The picture of the site at this address, when one was there before.
pub fn known_icon<'a>(nova: &'a crate::nova::Nova, address: &str) -> Option<&'a Pixels> {
    super::seen(nova).known.icon(address)
}

/// The sign of a program, which has nothing behind it.
pub fn shows_free(doc: &mut Document, node: NodeId, icon: &Pixels) {
    draws(doc, node, icon, true);
}

fn draws(doc: &mut Document, node: NodeId, Pixels(icon): &Pixels, free: bool) {
    let was = doc.painted::<Shown>(node).map(|it| (Arc::ptr_eq(&it.of, icon), [it.whole, it.shape]));
    match was {
        Some((true, _)) => return,
        Some((_, gone)) => gone.into_iter().for_each(|it| doc.remove_image(it)),
        None => {}
    }
    let shape =
        ImageData { format: ImageFormat::A8, bytes: icon.bytes.iter().skip(3).step_by(4).copied().collect(), ..**icon };
    let (whole, shape) =
        (doc.add_mipmapped_image_for(node, (**icon).clone()), doc.add_mipmapped_image_for(node, shape));
    doc.set_painted(node, Shown { of: icon.clone(), whole, shape, help: None, free });
}

/// Its own picture, or the sign of a page where it has none.
pub fn boxes(doc: &mut Document, at: NodeId, icon: Option<&Pixels>) -> NodeId {
    let Some(icon) = icon else { return boxed(doc, at, Of::Web, Icon::Globe) };
    theirs(doc, at, |doc, at| {
        let node = ui!(retain doc, at => <i class="plug-site-icon"></i>);
        shows(doc, node, icon);
        node
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32 wide: a ring or, `full`, all of it in one colour, with a spot of another in its middle.
    fn made(one: [u8; 3], spot: Option<[u8; 3]>, full: bool) -> ImageData {
        let mut bytes = vec![];
        for n in 0..32 * 32_i32 {
            let away = (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2);
            let [r, g, b] = spot.filter(|_| away < 64).unwrap_or(one);
            bytes.extend(if full || (36..225).contains(&away) || spot.is_some() && away < 225 {
                [r, g, b, 255]
            } else {
                [0; 4]
            });
        }
        ImageData { width: 32, height: 32, format: ImageFormat::Rgba8Premul, bytes }
    }

    #[test]
    fn a_site_that_changes_its_sign_leaves_no_old_one_on_the_graphics_card() {
        let mut s = crate::tests::Screen::new();
        let (at, one) = (s.one(".pane"), || Pixels(Arc::new(made([1, 2, 3], None, true))));
        shows(&mut s.window.ui, at, &one());
        let was = s.window.ui.painted::<Shown>(at).map(|it| [it.whole, it.shape]).unwrap();
        shows(&mut s.window.ui, at, &one());
        assert_eq!(was.map(|it| s.window.ui.release_image_for(at, it)), [false; 2]);
    }

    #[test]
    fn a_picture_that_hardly_stands_out_gets_help_on_dark_and_on_light() {
        let (dark, light) = (Rgb8([26, 26, 26]), Rgb8([250, 250, 250]));
        let (ink, paper, blue) = ([31, 35, 40], [255, 255, 255], [20, 30, 90]);
        for (what, of, on_dark, on_light) in [
            ("dark, of one colour", made(ink, None, false), Help::Words, Help::None),
            ("light, of one colour", made(paper, None, false), Help::None, Help::Words),
            ("two dark ones", made(ink, Some(blue), false), Help::Plate, Help::None),
            ("two light ones", made(paper, Some([250, 240, 160]), false), Help::None, Help::Plate),
            ("a dark square", made(ink, None, true), Help::Plate, Help::None),
            ("a light letter on dark", made(ink, Some(paper), false), Help::None, Help::None),
            ("a red one", made([230, 60, 50], None, false), Help::None, Help::None),
        ] {
            assert_eq!((help(&of, dark), help(&of, light)), (on_dark, on_light), "{what}");
        }
    }
}
