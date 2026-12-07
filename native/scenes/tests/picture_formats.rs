//! Every picture format the app takes in still decodes: PNG, JPEG, GIF and WebP everywhere (a person or an agent can
//! attach or paste any of them, a peer's picture may be WebP, the Files pane opens all four), BMP on Windows (the
//! clipboard's DIB read). On macOS GIF and WebP go through ImageIO, not decoders the app carries
//! (native/vendor/README.md); these tests hold both paths to the same pictures (tests/fixtures/images, 4 x 4).
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn fixture(name: &str) -> Vec<u8> {
    let p: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/images").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

const RED: [u8; 4] = [255, 0, 0, 255];

fn near(got: [u8; 4], want: [u8; 4], tol: u8, what: &str) {
    assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= tol), "{what}: got {got:?}, want {want:?} (within {tol})");
}

#[test]
fn every_format_the_app_takes_decodes_to_its_pixels() {
    let mut cases = vec![
        ("red.png", 0),
        ("red.jpg", 8),
        ("red.gif", 0),
        ("red-blue.gif", 0),
        ("red-lossless.webp", 0),
        ("red-lossy.webp", 8),
        ("red-blue.webp", 0),
    ];
    if cfg!(windows) {
        cases.push(("red.bmp", 0));
    }
    for (name, tol) in cases {
        let img = nova_scenes::pictures::decode(&fixture(name)).unwrap_or_else(|| panic!("{name} does not decode")).to_rgba8();
        assert_eq!(img.dimensions(), (4, 4), "{name}");
        near(img.get_pixel(0, 0).0, RED, tol, name);
    }
    let gif = nova_scenes::pictures::decode(&fixture("red.gif")).unwrap().to_rgba8();
    assert_eq!(gif.get_pixel(3, 3).0[3], 0, "a GIF's transparent pixel stays transparent");
    let webp = nova_scenes::pictures::decode(&fixture("red-lossless.webp")).unwrap().to_rgba8();
    near(webp.get_pixel(3, 3).0, [0, 0, 255, 128], 1, "a WebP's half-transparent pixel keeps straight alpha");
}

#[test]
fn a_file_decodes_as_its_bytes_do() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/images/red-lossless.webp");
    near(nova_scenes::pictures::open(&p).expect("decodes").to_rgba8().get_pixel(0, 0).0, RED, 0, "file");
    assert!(nova_scenes::pictures::decode(b"not a picture").is_none());
}

/// GPUI's own decode (a pasted image, `gpui::Image`): animated GIF and WebP keep every frame and its delay, as BGRA.
#[test]
fn gpuis_image_keeps_each_frame_and_its_delay() {
    let svg = gpui::SvgRenderer::new(Arc::new(()));
    for (name, format) in [("red-blue.gif", gpui::ImageFormat::Gif), ("red-blue.webp", gpui::ImageFormat::Webp)] {
        let img = gpui::Image::from_bytes(format, fixture(name)).to_image_data(svg.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(img.frame_count(), 2, "{name} keeps both frames");
        let ms: Vec<u32> = (0..2).map(|i| std::time::Duration::from(img.delay(i)).as_millis() as u32).collect();
        assert_eq!(ms, [100, 200], "{name} keeps its delays");
        let bgra = |i: usize| -> [u8; 4] { img.as_bytes(i).unwrap()[..4].try_into().unwrap() };
        near(bgra(0), [0, 0, 255, 255], 0, &format!("{name} frame 1 is red (BGRA)"));
        near(bgra(1), [255, 0, 0, 255], 0, &format!("{name} frame 2 is blue (BGRA)"));
    }
    for (name, format) in [
        ("red.png", gpui::ImageFormat::Png),
        ("red.jpg", gpui::ImageFormat::Jpeg),
        ("red.gif", gpui::ImageFormat::Gif),
        ("red-lossless.webp", gpui::ImageFormat::Webp),
        ("red-lossy.webp", gpui::ImageFormat::Webp),
    ] {
        let img = gpui::Image::from_bytes(format, fixture(name)).to_image_data(svg.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let px: [u8; 4] = img.as_bytes(0).unwrap()[..4].try_into().unwrap();
        near(px, [0, 0, 255, 255], 8, &format!("{name} is red (BGRA)"));
    }
}
