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
    let mut animated = vec![("red-blue.gif", gpui::ImageFormat::Gif)];
    // Only macOS (ImageIO) plays an animated WebP here; Windows keeps gpui's first-frame decode for WebP, which this
    // change leaves as it was.
    if cfg!(target_os = "macos") {
        animated.push(("red-blue.webp", gpui::ImageFormat::Webp));
    }
    for (name, format) in animated {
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

/// A GIF frame with a 0 ms delay plays at 100 ms on macOS, as browsers play it (ImageIO's clamped delay time).
#[cfg(target_os = "macos")]
#[test]
fn a_zero_delay_gif_frame_plays_at_a_tenth_of_a_second() {
    let svg = gpui::SvgRenderer::new(Arc::new(()));
    let img = gpui::Image::from_bytes(gpui::ImageFormat::Gif, fixture("red-blue-0ms.gif")).to_image_data(svg).expect("decodes");
    let ms: Vec<u32> = (0..img.frame_count()).map(|i| std::time::Duration::from(img.delay(i)).as_millis() as u32).collect();
    assert_eq!(ms, [100, 200]);
}

/// A still WebP stands the way its EXIF orientation says (6: turned a quarter clockwise), as a browser shows it. The
/// fixture is 4 x 2, its top row red and its bottom row blue, so upright it is 2 x 4, red on the right. macOS only:
/// elsewhere the `image` crate decodes WebP and this change leaves that path as it was.
#[cfg(target_os = "macos")]
#[test]
fn a_still_webp_stands_as_its_exif_orientation_says() {
    let img = nova_scenes::pictures::decode(&fixture("red-blue-turned.webp")).expect("decodes").to_rgba8();
    assert_eq!(img.dimensions(), (2, 4), "turned upright");
    near(img.get_pixel(1, 0).0, RED, 0, "the right column is red");
    near(img.get_pixel(0, 0).0, [0, 0, 255, 255], 0, "the left column is blue");
}

/// A tiny GIF whose `frames` frames are 1 x 1 on a `side` x `side` canvas: ImageIO draws each one onto the whole canvas.
#[cfg(target_os = "macos")]
fn many_frame_gif(side: u16, frames: usize) -> Vec<u8> {
    let mut g = b"GIF89a".to_vec();
    g.extend(side.to_le_bytes());
    g.extend(side.to_le_bytes());
    g.extend([0x80, 0, 0, 0, 0, 0, 255, 0, 0]);
    g.extend([0x21, 0xFF, 11]);
    g.extend(b"NETSCAPE2.0");
    g.extend([3, 1, 0, 0, 0]);
    for _ in 0..frames {
        g.extend([0x21, 0xF9, 4, 0, 0, 0, 0, 0]);
        g.extend([0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        g.extend([2, 2, 0x4C, 0x01, 0]);
    }
    g.push(0x3B);
    g
}

#[cfg(target_os = "macos")]
fn peak_rss() -> usize {
    // SAFETY: getrusage fills the struct it is given.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) }, 0);
    ru.ru_maxrss as usize // bytes on macOS
}

/// A 3 KB GIF of 110 frames on a 1500 x 1500 canvas is a gigabyte of RGBA when every frame is drawn. A still picture
/// draws only its first frame, and an animation stops before its frames pass 512 MiB.
#[cfg(target_os = "macos")]
#[test]
fn a_many_frame_gif_stays_within_its_memory() {
    const SIDE: usize = 1500;
    let gif = many_frame_gif(SIDE as u16, 110);
    let before = peak_rss();
    let first = nova_scenes::pictures::decode(&gif).expect("decodes");
    assert_eq!((first.width(), first.height()), (SIDE as u32, SIDE as u32));
    let grew = peak_rss().saturating_sub(before);
    assert!(grew < 200 << 20, "the first frame alone took {} MiB at peak", grew >> 20);

    let frames = gpui::decode_with_system(&gif).expect("decodes");
    let total: usize = frames.iter().map(|f| f.buffer().as_raw().len()).sum();
    assert!(!frames.is_empty() && frames.len() < 110, "{} frames kept", frames.len());
    assert!(total <= 512 << 20, "the frames hold {} MiB", total >> 20);
}
