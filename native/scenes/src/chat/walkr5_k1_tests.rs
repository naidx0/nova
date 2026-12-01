//! Walk r5, lane K1 (owner, Nov 29 13:59, 02.png): "the code icon in signup.rs, you can see right away the spacing is
//! not there... make sure everything is consistent. It doesn't look too bad when you add and embed the files." A file
//! link in a Pilot's reply keeps the attachment tile's glyph-to-name gap: one spec, measured in the scene the owner shot.
#![cfg(test)]
use gpui::{Pixels, TestAppContext};

use super::Moment;

fn open(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    super::stage(Moment::Review102x);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx
}

/// The space between a tile's glyph and its name, from the first file tile drawn.
fn tile_gap(vcx: &mut gpui::VisualTestContext) -> Pixels {
    let (glyph, name) = (0..8)
        .find_map(|ix| {
            let g = vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-0-glyph").into_boxed_str()))?;
            let n = vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-0-name").into_boxed_str()))?;
            Some((g, n))
        })
        .expect("control: the hero-final.png and launch-plan.pdf tiles draw");
    name.left() - glyph.right()
}

fn same(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() < 0.05
}

#[gpui::test]
fn a_file_link_in_a_reply_keeps_the_attachment_tiles_gap(cx: &mut TestAppContext) {
    let vcx = open(cx);
    let tile = tile_gap(vcx);
    let icons: Vec<_> = nova_kit::markdown::drawn_all().into_iter().flat_map(|(_, d)| d.icons).collect();
    let link = icons.first().expect("control: the reply's signup.rs link paints its icon");
    let gap = link.name_x - link.bounds.right();
    assert!(same(gap, tile), "file link icon to name {gap:?}, attachment tile glyph to name {tile:?}");
    assert!(!same(gap + gpui::px(1.), tile), "negative control: a link 1 px looser is caught");
}

/// The reply's sample names a neutral folder, never a person's path (the product's name is seq-guards'
/// `sample_content_is_neutral`).
#[test]
fn the_reply_sample_names_a_neutral_folder() {
    let said: String = super::items_review()
        .iter()
        .filter_map(|i| match i {
            super::data::Item::Message { body, .. } => Some(body.iter().map(|s| match s { super::data::Span::Text(x) => x.to_string(), _ => String::new() }).collect::<String>()),
            _ => None,
        })
        .collect();
    assert!(said.contains("signup-form/"), "control: the folder line is there: {said}");
    for word in ["maddy", "love-you", "pcuser", "LAW TEST"] {
        assert!(!said.contains(word), "{word:?} in the sample: {said}");
    }
}
