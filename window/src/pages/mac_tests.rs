//! The real pane and the kit's own hit and paint lists, without a visible window.
use super::*;
use crate::tests::Screen;
use stencil_ui::color::Rgba;
use stencil_ui::{Key, Modifiers};

struct Page;
impl NativeView for Page {
    fn kind(&self) -> &'static str {
        "page"
    }
}

fn here(s: &mut Screen) -> Place {
    let mut layers = Vec::new();
    let mut above = Vec::new();
    let doc = &mut s.window.ui;
    doc.native_layers(&mut layers, &mut above);
    let at = layers.iter().position(|it| doc.native_slot(it.node).is_some_and(|it| it.view.kind() == "page"));
    let (page, over) = layers[at.expect("a page")..].split_first().expect("a page");
    Place::read(page, over, &above, f64::from(doc.scale)).expect("a visible page")
}

fn page() -> Screen {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#new-tab");
    s.press("#new-page");
    s.say("example.test/start");
    s.run(64.0);
    let node = s.one(".page-lies");
    let doc = &mut s.window.ui;
    doc.set_painted(node, Hole::default());
    doc.native_slot_or_embed(node, || Box::new(Page));
    s.run(96.0);
    s
}

#[test]
fn a_menu_above_the_page_owns_the_press_until_it_closes() {
    let mut s = page();
    let open = here(&mut s);
    let [x, y, w, h] = open.frame();
    assert!(open.takes(700.0, 600.0) && open.takes(1300.0, 120.0), "open {x},{y} {w}x{h}, covered by {:?}", open.above);
    assert!(!open.takes(f64::from(x), f64::from(y + h - 1)), "outside a rounded corner");
    assert!(!open.takes(f64::from(x + w), f64::from(y)), "right edge is outside");
    s.press("[id^=more-]");
    s.run(320.0);
    let menu = here(&mut s);
    assert_eq!(open.frame(), menu.frame());
    assert!(!menu.takes(1300.0, 120.0), "the press goes to the menu");
    assert!(menu.takes(700.0, 600.0), "the uncovered page remains live");
    s.key(Key::Escape, Modifiers::default());
    s.run(320.0);
    assert!(here(&mut s).takes(1300.0, 120.0));
    s.key(Key::Char('f'), Modifiers { primary: true, ..Default::default() });
    s.run(320.0);
    let find = s.one(".page-finds");
    let (cx, cy) = s.middle(find);
    let at = (f64::from(cx), f64::from(cy));
    let finding = here(&mut s);
    assert!(open.takes(at.0, at.1));
    assert!(!finding.takes(at.0, at.1), "the find box owns this press");
    assert!(finding.takes(700., 600.));
    s.key(Key::Escape, Modifiers::default());
    s.run(320.);
    assert!(here(&mut s).takes(at.0, at.1));
    s.window.ui.set_viewport(1100.0, 700.0, 2.0);
    s.run(320.0);
    let small = here(&mut s);
    let [x, y, w, h] = small.frame();
    // As the page lies in its pane since the look of 23 December: 8 points of the pane on each side of it.
    assert_eq!((w, h), (804 * 2, 550 * 2));
    assert!(small.takes(f64::from(x + w / 2), f64::from(y + h / 2)));
    s.press("#new-tab");
    s.run(320.0);
    let mut layers = Vec::new();
    s.window.ui.native_layers(&mut layers, &mut Vec::new());
    // The box is glass since 25 December and has a layer of its own.
    layers.retain(|it| s.window.ui.native_slot(it.node).is_some_and(|it| it.view.kind() == "page"));
    assert!(layers.iter().all(|layer| layer.rect.is_none()), "the hidden tab still owns presses");
}

/// What the system is asked to blur the page under.
fn glass(s: &mut Screen) -> Vec<Glass> {
    let (mut layers, mut above) = (Vec::new(), Vec::new());
    s.window.ui.native_layers(&mut layers, &mut above);
    glass_over_pages(&s.window.ui, &layers)
}

#[test]
fn only_a_note_that_stays_takes_the_press_over_a_page() {
    let mut s = page();
    for scale in [1.0, 2.0] {
        s.window.ui.set_viewport(1440.0, 900.0, scale);
        s.run(320.0);
        let open = here(&mut s);
        assert_eq!(open.scale, f64::from(scale));
        assert_eq!(glass(&mut s), []);
        for stays in [true, false] {
            if stays {
                s.window.nova.warn("Something is wrong.", true);
            } else {
                // A one-line confirmation fits in the footer, outside the live page.
                s.window.nova.tell(
                    "The address was copied to the clipboard. Paste the address into a message to share this page with the team.",
                );
            }
            s.run(600.0);
            let note = s.one(if stays { ".note.stays" } else { ".note:not(.stays)" });
            let (x, y) = s.middle(note);
            let hit = s.window.ui.hit_test(x, y).expect("a hit under the middle of the note");
            let target = if stays { ".note.stays" } else { ".page-lies" };
            assert!(s.window.ui.closest(hit, target).is_some(), "expected {target} at {x},{y}");
            let (x, y) = (f64::from(x * scale), f64::from(y * scale));
            assert!(open.takes(x, y), "the note must be over a live part of the page");
            let all = glass(&mut s);
            let [blur] = all[..] else { panic!("expected one note over the page: {all:?}") };
            let [left, top, w, h] = blur.room;
            assert!(left < x && x < left + w && top < y && y < top + h, "{x},{y} outside {blur:?}");
            assert_eq!((blur.corner, blur.there), (16.0 * open.scale, 1.0));
            assert_eq!(here(&mut s).takes(x, y), !stays, "stays={stays}, scale={scale}");
            if stays {
                s.window.nova.heeds();
            } else {
                s.window.nova.untell();
            }
            s.run(600.0);
            assert_eq!(glass(&mut s), []);
            assert!(here(&mut s) == open, "closing the note must restore the page hit map");
        }
    }
}

#[test]
fn whatever_is_glass_over_a_page_blurs_it_all_of_it_and_only_while_it_is_there() {
    let mut s = page();
    assert_eq!(glass(&mut s), [], "nothing lies over the page");
    let is = |s: &mut Screen, what: &str, corner: f64| {
        let node = s.one(what);
        let (room, all) = (s.rect(node).map(f64::from), glass(s));
        let [one] = all[..] else { panic!("{what}: {all:?}") };
        assert!(one.room.iter().zip(room).all(|(a, b)| (a - b).abs() < 1.0), "{what} at {room:?}: {one:?}");
        assert_eq!((one.corner, one.there), (corner, 1.0), "{what}");
        room
    };
    // Nova's pane begins over the list. All of it is blurred, so that no edge of the page is seen in it. A key has it at once.
    s.key(Key::Char('j'), Modifiers { primary: true, ..Default::default() });
    s.frame();
    let nova = is(&mut s, ".from-nova", 22.0);
    let page = here(&mut s).frame().map(f64::from);
    assert!(nova[0] < page[0] && nova[0] + nova[2] > page[0], "{nova:?} is not over the edge of {page:?}");
    s.key(Key::Char('j'), Modifiers { primary: true, ..Default::default() });
    s.frame();
    assert_eq!(glass(&mut s), []);
    // By hand it comes and goes with what it lies under.
    let half = |s: &mut Screen| {
        (0..2).for_each(|_| s.frame());
        matches!(glass(s)[..], [it] if it.there > 0.0 && it.there < 1.0)
    };
    s.tap("[id^=more-]");
    assert!(half(&mut s), "it comes with the menu");
    s.run(320.0);
    is(&mut s, ".pop", 12.0);
    s.tap("[id^=more-]");
    assert!(half(&mut s), "it goes with the menu");
    s.run(320.0);
    assert_eq!(glass(&mut s), []);
    s.key(Key::Char('f'), Modifiers { primary: true, ..Default::default() });
    s.run(320.0);
    is(&mut s, ".page-finds", 22.0);
    s.key(Key::Escape, Modifiers::default());
    s.window.nova.warn("Something is wrong.", true);
    s.run(600.0);
    is(&mut s, ".note", 16.0);
    s.press("#new-tab");
    s.run(600.0);
    assert!(!s.all(".note").is_empty());
    assert_eq!(glass(&mut s), [], "the page is out of sight");
}

#[test]
#[ignore = "needs a graphics card and a folder for the kit's pictures"]
fn pictures() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("test's own picture folder"));
    let mut s = page();
    let gpu = stencil_ui::gfx::Gpu::new().expect("a GPU");
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(320.0);
    let mut picture = |s: &mut Screen, name: &str| {
        let ui = &mut s.window.ui;
        ui.scene(&gpu, &mut renderer);
        let (scene, fonts) = ui.last_frame();
        let image = renderer.render_to_image(&gpu, scene, fonts, 2880, 1800, 2.0, Rgba::new(0., 0., 0., 0.));
        stencil_image::write_png(&folder.join(format!("pane-{name}.png")), image.width, image.height, &image.pixels)
            .expect("picture");
        assert_eq!(image.pixel(1400, 1200).0[3], 0, "a hole above the page");
        assert!(image.pixel(1400, 40).0[3] > 240, "the rest of the window stays opaque");
        image
    };
    let before = picture(&mut s, "open");
    s.press("[id^=more-]");
    s.run(320.0);
    // The window's --over-web is 74% ink, and a little more where the glass is Clear. Below it the system makes 169 of a white page.
    // Between its edge and its lines, where nothing is lit.
    let [x, y, _, high] = s.rect(s.one(".pop"));
    let at = |image: &stencil_ui::gfx::Image| image.pixel((x * 2.0) as u32 + 5, (y + high / 2.0) as u32 * 2).0;
    let menu = at(&picture(&mut s, "menu"));
    // The kit gives a picture with the colour as the sheet says it. The frame itself has it times its 75%, which is 32.
    assert_eq!(menu, [43, 43, 43, 192]);
    let ink = u32::from(menu[3]);
    assert!(menu[..3].iter().all(|&c| (u32::from(c) * ink + 169 * (255 - ink)) / 255 < 80));
    s.key(Key::Escape, Modifiers::default());
    s.run(320.0);
    assert_eq!([at(&before), at(&picture(&mut s, "closed"))], [[0; 4]; 2]);
}

/// WebKit is below the window. The system blur brings a white page to 169 before the menu tint.
#[test]
fn clear_glass_quiet_words_over_a_white_web_page() {
    let mut s = page();
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        let all = ["0", "clear", "50", "tinted", "100"].map(|tint| {
            s.window.nova.act(|d| _ = d.set("glass", tint));
            s.run(400.0);
            s.press("[id^=more-]");
            s.run(400.0);
            let menu = s.one(".pop");
            let style = &s.window.ui.node(menu).style().computed;
            let quiet = style.var_color("--idle-on-glass").unwrap().to_rgba8().rgb();
            let [r, g, b, a] = style.color(stencil_ui::css::Property::BackgroundColor).to_rgba8().0;
            let own = u32::from(a);
            let rgb = [r, g, b].map(|it| ((u32::from(it) * own + 169 * (255 - own) + 127) / 255) as u8);
            let is = quiet.contrast(stencil_ui::color::Rgb8(rgb));
            assert!(is >= 4.5, "{look:?}, {tint}: {quiet:?} over {rgb:?}");
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
            a
        });
        assert!(all.windows(2).all(|it| it[0] < it[1]) && all[4] == 255, "{look:?}: of its own it has {all:?}");
    }
}
