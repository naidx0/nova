//! Your own picture: a photo from disk cropped to your disc or a colour from the twelve with your initials, set from a
//! click on your face in the sidebar's foot or from Settings > Profile. The photo draws wherever your initials did, at
//! the same size, nobody else's face changes, and clearing it brings the initials back.
#![cfg(test)]
use std::path::{Path, PathBuf};

use gpui::{Bounds, Corners, Modifiers, Pixels, ScaledPixels, TestAppContext, VisualTestContext};
use nova_kit::marks::{colour_fill, own_photo, OFFERED_COLOURS};
use nova_kit::typeface::TextSize;
use nova_shell::{Chrome, Route};

use super::data::{Item, Who};
use crate::pages::foundations::picture_corner as picture;
use crate::people::{self, ME};

/// A data folder of the test's own, with the local settings switched on for this test only.
fn data_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("seq-picture-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SEQUENCE_DATA", &dir);
    crate::pages::foundations::settings::enable_for_this_test();
    dir
}

/// A photo in a folder of its own outside the data folder: 300 x 200, green in its centre square and red at both
/// sides, so a crop that is not the centre square shows red.
fn portrait(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let img = image::RgbImage::from_fn(300, 200, |x, _| if (50..250).contains(&x) { image::Rgb([40, 160, 90]) } else { image::Rgb([220, 40, 40]) });
    let p = dir.join("portrait.png");
    img.save(&p).unwrap();
    p
}

/// Clears your photo when the test ends, pass or panic, so a later test on this thread starts with your initials.
struct Cleared;
impl Drop for Cleared {
    fn drop(&mut self) {
        nova_kit::marks::set_own_photo(None);
    }
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    settle(vcx);
    vcx
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_mouse_move(b.center(), None, Modifiers::none());
    settle(vcx);
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    settle(vcx);
}

/// The fills painted exactly over `sel`'s box.
fn painted(vcx: &mut VisualTestContext, sel: &str) -> Vec<gpui::Background> {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    let scale = vcx.update(|w, _| w.scale_factor());
    let quads = vcx.update(|w, _| w.painted_quads());
    let near = |q: f32, p: gpui::Pixels| (q - f32::from(p) * scale).abs() <= 1.0;
    quads
        .iter()
        .filter(|q| near(q.bounds.origin.x.0, b.origin.x) && near(q.bounds.origin.y.0, b.origin.y) && near(q.bounds.size.width.0, b.size.width))
        .map(|q| q.background)
        .collect()
}

/// `sel`'s box in the frame's device pixels.
fn scaled(vcx: &mut VisualTestContext, sel: &str) -> Bounds<ScaledPixels> {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    let scale = vcx.update(|w, _| w.scale_factor());
    b.scale(scale)
}

fn inside(inner: &Bounds<ScaledPixels>, outer: &Bounds<ScaledPixels>) -> bool {
    let (i, o) = (inner, outer);
    i.origin.x.0 >= o.origin.x.0 - 1.
        && i.origin.y.0 >= o.origin.y.0 - 1.
        && i.origin.x.0 + i.size.width.0 <= o.origin.x.0 + o.size.width.0 + 1.
        && i.origin.y.0 + i.size.height.0 <= o.origin.y.0 + o.size.height.0 + 1.
}

/// Square, and every corner rounded by half its side: a circle.
fn circle(b: &Bounds<ScaledPixels>, c: &Corners<ScaledPixels>) -> bool {
    let r = b.size.width.0 / 2.;
    (b.size.width.0 - b.size.height.0).abs() <= 1. && [c.top_left, c.top_right, c.bottom_right, c.bottom_left].iter().all(|x| (x.0 - r).abs() <= 1.)
}

/// `b` as an offset from `sel`'s box, which may move (the picker grows upward when Use initials appears).
fn within(b: Bounds<ScaledPixels>, outer: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    Bounds::new(gpui::point(ScaledPixels(b.origin.x.0 - outer.origin.x.0), ScaledPixels(b.origin.y.0 - outer.origin.y.0)), b.size)
}

/// Your initials' disc inside `sel`'s box, as an offset from it: the one painted circle there in your colour.
fn initials_disc(vcx: &mut VisualTestContext, sel: &str) -> Bounds<ScaledPixels> {
    let outer = scaled(vcx, sel);
    let yours = gpui::Background::from(gpui::rgb(nova_kit::marks::own::drawn(people::fill(ME))));
    let quads = vcx.update(|w, _| w.painted_quads());
    let discs: Vec<_> = quads.iter().filter(|q| q.background == yours && inside(&q.bounds, &outer) && circle(&q.bounds, &q.corner_radii)).map(|q| q.bounds).collect();
    assert_eq!(discs.len(), 1, "{sel}: one disc of your initials, {discs:?}");
    within(discs[0], outer)
}

/// The pictures painted inside `sel`'s box, with the corner radii they were clipped to.
fn pictures(vcx: &mut VisualTestContext, sel: &str) -> Vec<(Bounds<ScaledPixels>, Corners<ScaledPixels>)> {
    let outer = scaled(vcx, sel);
    vcx.update(|w, _| w.painted_images()).into_iter().filter(|(b, _)| inside(b, &outer)).collect()
}

/// Your photo in `sel` is one picture in the circle your initials drew: the same box in `sel`, every corner half its
/// side.
fn in_your_circle(vcx: &mut VisualTestContext, sel: &str, disc: Bounds<ScaledPixels>) {
    let shown = pictures(vcx, sel);
    assert_eq!(shown.len(), 1, "{sel}: your photo is one picture, {shown:?}");
    let (b, corners) = (within(shown[0].0, scaled(vcx, sel)), shown[0].1);
    let same = |a: ScaledPixels, b: ScaledPixels| (a.0 - b.0).abs() <= 1.;
    assert!(same(b.origin.x, disc.origin.x) && same(b.origin.y, disc.origin.y) && same(b.size.width, disc.size.width) && same(b.size.height, disc.size.height), "{sel}: the photo {b:?} takes the initials' place and size {disc:?}");
    assert!(circle(&b, &corners), "{sel}: the photo is clipped to a circle, not a square: {corners:?}");
}

fn open_id(vcx: &mut VisualTestContext) -> Option<String> {
    vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string()))
}

/// Choose photo asks the OS for a file, and the test answers with `photo`.
fn choose(vcx: &mut VisualTestContext, photo: &Path) {
    click(vcx, "picture-choose");
    assert!(vcx.did_prompt_for_paths(), "Choose photo asks for a file");
    let pick = photo.to_path_buf();
    vcx.simulate_path_prompt_response(move |_| Some(vec![pick]));
    settle(vcx);
}

/// The ask's test: setting a picture replaces your initials in the sidebar's foot, a message's author column and the
/// header's face stack, at each disc's size and place, and clearing it brings the initials back. Set from a click on
/// your face in the sidebar's foot; the next face in the stack keeps its initials throughout.
#[gpui::test]
fn a_picture_replaces_your_initials_in_the_sidebar_a_message_and_the_header_stack_and_clearing_brings_them_back(cx: &mut TestAppContext) {
    let data = data_folder("three");
    let _cleared = Cleared;
    let elsewhere = data.with_extension("photos");
    let photo = portrait(&elsewhere);
    let vcx = open(cx, Route::Channel("site-launch".into()));
    let me = Who::me();
    let ix = vcx
        .update(|_, cx| super::thread("site-launch", cx).read(cx).model.items.iter().position(|i| matches!(i, Item::Message { who, .. } if *who == me)))
        .expect("the fixture thread has a post of yours");
    let places = ["profile-disc".to_string(), "cluster-mark-0".to_string(), format!("msg-mark-{ix}")];
    let discs: Vec<Bounds<Pixels>> = places.iter().map(|p| at(vcx, p).unwrap_or_else(|| panic!("{p} is drawn"))).collect();
    for p in &places {
        assert!(at(vcx, &format!("{p}-initials")).is_some(), "{p}: your initials before a picture");
        assert!(at(vcx, &format!("{p}-photo")).is_none(), "{p}: no photo yet");
    }
    assert!(at(vcx, "cluster-mark-1-initials").is_some(), "the stack's next face is another person's initials");

    click(vcx, "profile-disc");
    assert_eq!(open_id(vcx).as_deref(), Some(picture::POPOVER), "a click on your face in the sidebar's foot opens your picture");
    // A colour first: all three discs wear it at once, though the header and the post read your fill before the pick.
    let next = painted(vcx, "cluster-mark-1");
    let pick = *OFFERED_COLOURS.iter().find(|&&c| c != people::my_colour()).unwrap();
    click(vcx, &format!("picture-colour-{pick}"));
    let worn = gpui::Background::from(gpui::rgb(colour_fill(pick)));
    for p in &places {
        assert!(painted(vcx, p).contains(&worn), "{p}: your disc wears the colour you picked");
    }
    assert_eq!(painted(vcx, "cluster-mark-1"), next, "control: the next face keeps its own colour");

    choose(vcx, &photo);
    for (p, disc) in places.iter().zip(&discs) {
        let shown = at(vcx, &format!("{p}-photo")).unwrap_or_else(|| panic!("{p}: your photo draws"));
        assert_eq!(shown, *disc, "{p}: the photo takes the disc's place and size");
        assert!(at(vcx, &format!("{p}-initials")).is_none(), "{p}: the photo replaces the initials");
    }
    assert!(at(vcx, "cluster-mark-1-initials").is_some() && at(vcx, "cluster-mark-1-photo").is_none(), "control: nobody else wears your photo");

    // Kept under the data folder, cropped to a square from the photo's centre; nothing is written beside the photo.
    let kept = data.join(people::PICTURE);
    let img = image::open(&kept).expect("kept as a picture").to_rgb8();
    assert_eq!(img.dimensions(), (people::PICTURE_PX, people::PICTURE_PX), "a square at the kept size");
    let green = |p: &image::Rgb<u8>| p.0[1] > 120 && p.0[0] < 90;
    for (x, y) in [(1, 1), (people::PICTURE_PX - 2, people::PICTURE_PX / 2), (people::PICTURE_PX / 2, people::PICTURE_PX - 2)] {
        assert!(green(img.get_pixel(x, y)), "({x}, {y}) is from the photo's centre square: {:?}", img.get_pixel(x, y));
    }
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1, "the photo's folder holds only the photo");

    assert_eq!(open_id(vcx).as_deref(), Some(picture::POPOVER), "the picker stays open on what you chose");
    click(vcx, "picture-initials");
    for p in &places {
        assert!(at(vcx, &format!("{p}-initials")).is_some(), "{p}: cleared, your initials are back");
        assert!(at(vcx, &format!("{p}-photo")).is_none(), "{p}: and the photo is gone");
    }
    assert!(!kept.exists(), "the kept copy is removed");
    let _ = std::fs::remove_dir_all(&elsewhere);
    let _ = std::fs::remove_dir_all(&data);
}

/// Settings > Profile is the other way in: Choose photo and the twelve colours. A colour you pick is your disc's, no
/// one else's colour moves, and with a photo set a colour goes back to your initials in it.
#[gpui::test]
fn settings_profile_offers_a_photo_and_the_twelve_colours(cx: &mut TestAppContext) {
    let data = data_folder("profile");
    let _cleared = Cleared;
    let elsewhere = data.with_extension("photos");
    let photo = portrait(&elsewhere);
    let vcx = open(cx, Route::SettingsPage("account".into()));
    for c in OFFERED_COLOURS {
        assert!(at(vcx, &format!("picture-colour-{c}")).is_some(), "colour {c} is offered");
    }
    let others: Vec<u32> = people::SAMPLE[1..].iter().map(|k| people::fill(k)).collect();
    let given = people::my_colour();
    let pick = *OFFERED_COLOURS.iter().find(|&&c| c != given).unwrap();
    click(vcx, &format!("picture-colour-{pick}"));
    assert_eq!(nova_kit::marks::own::colour(people::fill(ME)), colour_fill(pick), "your disc wears the colour you picked");
    assert!(nova_kit::marks::is_own(people::fill(ME)), "and is still marked yours");
    assert_eq!(people::SAMPLE[1..].iter().map(|k| people::fill(k)).collect::<Vec<_>>(), others, "no one else's colour moves");
    assert_eq!(crate::pages::foundations::settings::get_in(&data, people::COLOUR).as_deref(), Some(pick.to_string().as_str()), "kept in the local settings");

    choose(vcx, &photo);
    assert!(own_photo().is_some(), "Choose photo on Profile sets your photo");
    click(vcx, &format!("picture-colour-{given}"));
    assert!(own_photo().is_none() && !data.join(people::PICTURE).exists(), "a colour goes back to your initials");
    assert_eq!(nova_kit::marks::own::colour(people::fill(ME)), colour_fill(given), "in the colour you picked");
    let _ = std::fs::remove_dir_all(&elsewhere);
    let _ = std::fs::remove_dir_all(&data);
}

/// Every other face is a circle, so yours is too: in the sidebar's foot, a message's author column, the header's stack
/// (inside its ring, overlapping the next face) and the picker's preview, your photo paints in the circle your initials
/// drew, at their bounds.
#[gpui::test]
fn a_photo_draws_in_your_initials_circle_in_the_sidebar_a_message_the_header_stack_and_the_picker(cx: &mut TestAppContext) {
    let data = data_folder("circle");
    let _cleared = Cleared;
    let elsewhere = data.with_extension("photos");
    let photo = portrait(&elsewhere);
    let vcx = open(cx, Route::Channel("site-launch".into()));
    let me = Who::me();
    let ix = vcx
        .update(|_, cx| super::thread("site-launch", cx).read(cx).model.items.iter().position(|i| matches!(i, Item::Message { who, .. } if *who == me)))
        .expect("the fixture thread has a post of yours");
    click(vcx, "profile-disc");
    let places = ["profile-disc".to_string(), format!("msg-mark-{ix}"), "cluster-mark-0".to_string(), "picture-preview".to_string()];
    let discs: Vec<_> = places.iter().map(|p| initials_disc(vcx, p)).collect();
    for p in &places {
        assert!(pictures(vcx, p).is_empty(), "control: {p} paints no picture before you choose one");
    }
    choose(vcx, &photo);
    for (p, disc) in places.iter().zip(discs) {
        in_your_circle(vcx, p, disc);
    }
    let _ = std::fs::remove_dir_all(&elsewhere);
    let _ = std::fs::remove_dir_all(&data);
}

/// Settings > Profile's face is a circle with your photo too, at the size and place of your initials.
#[gpui::test]
fn a_photo_draws_in_your_initials_circle_on_settings_profile(cx: &mut TestAppContext) {
    let data = data_folder("profile-circle");
    let _cleared = Cleared;
    let elsewhere = data.with_extension("photos");
    let photo = portrait(&elsewhere);
    let vcx = open(cx, Route::SettingsPage("account".into()));
    let disc = initials_disc(vcx, "account-me");
    choose(vcx, &photo);
    in_your_circle(vcx, "account-me", disc);
    let _ = std::fs::remove_dir_all(&elsewhere);
    let _ = std::fs::remove_dir_all(&data);
}

/// The picker fits its own padding: at the narrowest window and the default one, with Large text and a photo set (so
/// both buttons show), no part of it reaches past the card's padding.
#[gpui::test]
fn the_picker_keeps_every_part_inside_its_padding_at_720_and_1404_with_large_text(cx: &mut TestAppContext) {
    let data = data_folder("fit");
    let _cleared = Cleared;
    let elsewhere = data.with_extension("photos");
    let photo = portrait(&elsewhere);
    people::set_picture(&photo).expect("the photo is a picture");
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Large, cx));
    let vcx = open(cx, Route::Channel("site-launch".into()));
    for w in [nova_kit::units::WINDOW_MIN_W, nova_kit::units::WINDOW_W] {
        vcx.update(nova_kit::overlays::close);
        vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
        settle(vcx);
        click(vcx, "profile-disc");
        assert_eq!(open_id(vcx).as_deref(), Some(picture::POPOVER), "{w}: the picker opens");
        let card = at(vcx, "picture-card").expect("the picker's card");
        let pad = nova_kit::u(nova_kit::units::sp_6);
        let inner = Bounds::new(gpui::point(card.origin.x + pad, card.origin.y + pad), gpui::size(card.size.width - pad * 2., card.size.height - pad * 2.));
        let parts: Vec<(String, Bounds<Pixels>)> = vcx.debug_selectors().into_iter().filter(|(n, b)| n.starts_with("picture-") && n != "picture-card" && b.intersects(&card)).collect();
        let slack = gpui::px(0.5);
        for (n, b) in &parts {
            let fits = b.left() >= inner.left() - slack && b.right() <= inner.right() + slack && b.top() >= inner.top() - slack && b.bottom() <= inner.bottom() + slack;
            assert!(fits, "{w}: {n} {b:?} reaches past the picker's padding {inner:?}");
        }
        for part in ["picture-preview", "picture-name", "picture-choose", "picture-initials", "picture-colours"] {
            assert!(parts.iter().any(|(n, _)| n == part), "{w}: {part} is drawn in the picker");
        }
    }
    vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    let _ = std::fs::remove_dir_all(&elsewhere);
    let _ = std::fs::remove_dir_all(&data);
}

/// Profile names itself once: the page's title, with no section label of the same name over your face.
#[gpui::test]
fn settings_profile_names_itself_once(cx: &mut TestAppContext) {
    let vcx = open(cx, Route::SettingsPage("account".into()));
    assert!(at(vcx, "account-card").is_some() && at(vcx, "account-me").is_some(), "control: your face and name are drawn");
    assert!(at(vcx, "section-head-Profile").is_none(), "no section label says Profile again under the page title");
    assert!(at(vcx, "section-head-Connected accounts").is_some(), "control: the next section keeps its label");
}
