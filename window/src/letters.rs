//! Windows draws words that lie on a full ground in the colours of the screen's stripes (ClearType) and all others in grey:
//! what scrolls, fades, rolls or lies on glass. So one word changed its edges when it began to move, and two words beside each
//! other were not alike. The kit has no switch for it. A ground that lets a trace through (1 of 255) has only grey ones.
//!
//! And below 20 dots the kit fits letters without instructions of their own to the screen itself, which joined the dot of an i
//! with its stem. So both files of Geist say (`maxSizeOfInstructions` in `maxp`: 1) that they have some, and Windows draws them.

use nova_desk::Ground;
use stencil_ui::gfx::{BlendMode, Rect};
use stencil_ui::{Document, PaintCx, Painted};

// On an opaque window even the first clear tells the kit it may use ClearType everywhere.
// An empty mask takes back that promise before the first word, without changing a pixel.
struct Grey;

impl Painted for Grey {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        cx.scene.push_mask(Rect::new(0.0, 0.0, 0.0, 0.0), BlendMode::DestinationOut, false);
        cx.scene.pop_layer();
    }
}

pub fn alike(doc: &mut Document) {
    doc.set_painted(doc.body(), Grey);
    colours(doc, Ground::default());
}

/// They stand at the root itself, where no sheet reaches them: so another look says its own here, too.
pub fn colours(doc: &mut Document, ground: Ground) {
    let root = doc.root();
    let looks = include_str!("looks.css").split('}');
    let own = looks.filter(|it| it.contains(&format!(":root.{}, ", ground.key())));
    for line in include_str!("tokens.css").split(';').chain(own.flat_map(|it| it.split(';'))) {
        if let Some((name, colour)) = line.rsplit_once("--").and_then(|(_, it)| it.split_once(": #")) {
            doc.style(root).var(&format!("--{name}"), format!("rgb(from #{colour} r g b / 99.7%)").as_str());
        }
    }
}

#[cfg(test)]
mod tests {
    use stencil_ui::gfx::{Image, Renderer};
    use stencil_ui::ui;

    use super::*;
    use crate::start::THEME;
    use crate::tests::Screen;

    fn picture(doc: &mut Document) -> Image {
        let gpu = crate::tests::gpu();
        let mut renderer = Renderer::new(&gpu);
        crate::tests::drawn(doc, &gpu, &mut renderer)
    }

    #[test]
    fn every_word_is_drawn_in_grey() {
        grey(false);
    }

    #[test]
    fn words_keep_their_grey_on_an_opaque_window() {
        grey(true);
    }

    fn grey(opaque: bool) {
        for scale in [1.0, 1.5] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(1440.0, 900.0, scale);
            s.say("say The test presses Pay twenty times in one second.");
            s.until("an answer", |s| s.says(".answer").contains("one second"));
            s.run(1000.0);
            let image = if opaque {
                let doc = &mut s.window.ui;
                let gpu = crate::tests::gpu();
                let mut renderer = Renderer::new(&gpu);
                doc.scene(&gpu, &mut renderer);
                let ground = stencil_window::clear_color(doc.canvas_color(), false);
                let [w, h] = [doc.viewport.w, doc.viewport.h].map(|v| (v * scale) as u32);
                let (scene, fonts) = doc.last_frame();
                renderer.render_to_image(&gpu, scene, fonts, w, h, scale, ground)
            } else {
                picture(&mut s.window.ui)
            };
            // The sign of a session that is done is green, so only the pane is looked at. "Done in 2 s" has one there too, "with the
            // check" (#730): that one is left out, and its words are not.
            let pane = s.one(".pane.on");
            let from = (s.rect(pane)[0] * scale) as usize;
            let signs: Vec<_> =
                s.all(".pane.on .told-end .ico").iter().map(|it| s.rect(*it).map(|it| it * scale)).collect();
            assert!(signs.len() == 1 && signs[0][2] <= 20.0 * scale, "one sign and no more: {signs:?}");
            let of_a_sign = |x: usize, y: usize| {
                let within =
                    |at: usize, from: f32, long: f32| at as f32 >= from - 1.0 && at as f32 <= from + long + 1.0;
                signs.iter().any(|it| within(x, it[0], it[2]) && within(y, it[1], it[3]))
            };
            let rows = image.pixels.chunks(image.width as usize).enumerate();
            let pane: Vec<[u8; 4]> = rows
                .flat_map(|(y, row)| row.iter().enumerate().skip(from).map(move |(x, it)| (x, y, it.0)))
                .filter(|(x, y, _)| !of_a_sign(*x, *y))
                .map(|it| it.2)
                .collect();
            assert!(pane.iter().any(|it| it[0] > 200), "there are words");
            let coloured = pane.iter().filter(|[r, g, b, _]| r.max(g).max(b) - r.min(g).min(b) > 12).count();
            assert_eq!(coloured, 0, "at {scale}");
        }
    }

    /// How dark it gets between the stem of an i and its dot, beside the stem: 0 is as dark as the ground, 1 as light as the stem.
    fn between(size: &str, scale: f32) -> f32 {
        let mut doc = Document::new();
        doc.set_viewport(200.0, 40.0, scale);
        stencil_kit::install(&mut doc, &[&THEME]);
        alike(&mut doc);
        let body = doc.body();
        doc.set_style(body, format!("background: var(--page); color: var(--words); font: var({size})"));
        ui!(retain &mut doc, body => <p>"iiiiiiiiiiiiiiii"</p>);
        doc.update(0.0);
        let image = picture(&mut doc);
        let rows: Vec<f32> = image
            .pixels
            .chunks(image.width as usize)
            .map(|row| row.iter().map(|it| f32::from(it.0[1]) - 18.0).sum())
            .collect();
        let stem = rows.iter().copied().fold(0.0, f32::max);
        // From the dot down: the darkest row before the stem.
        let top = rows.iter().position(|it| *it > stem * 0.4).unwrap();
        let high = rows.iter().rposition(|it| *it > stem * 0.4).unwrap() - top;
        rows[top..=top + high / 2].iter().copied().fold(stem, f32::min) / stem
    }

    #[test]
    fn an_i_keeps_its_dot() {
        let mut all = vec![];
        for size in
            ["--gauge-type", "--second", "--code", "--interface", "--name", "--talk", "--row-name", "--talk-wide"]
        {
            for scale in [1.0, 1.25, 1.5] {
                all.push((size, scale, between(size, scale)));
            }
        }
        assert!(all.iter().all(|it| it.2 < 0.6), "{all:?}");
    }
}
