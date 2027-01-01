//! A picture as small as it stands in a talk on a phone, or on another computer. What reads each kind stands here by itself: a library for all of
//! them brings colour profiles and more, 1.3 MB of it.

mod jpeg;

use std::io::Cursor;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Three dots for each point of the place it has there, 140 by 76.
const SIZE: (usize, usize) = (420, 228);
/// Two dots for each point of the place that one has under a line of a talk, 240 by 150, and the most that it weighs.
const WHOLE: (usize, usize) = (480, 300);
const LIGHT: usize = 60 << 10;
/// What is no larger than this goes as it is, whatever kind it is.
const LITTLE: usize = 32 << 10;
/// The most that one of an answer weighs, and the largest place that somebody can have for it.
const HEAVY: usize = 512 << 10;
const PLACE: [u32; 2] = [2_400, 1_560];
/// More dots than any camera makes are not opened only for a look.
const DOTS: usize = 50_000_000;

struct Dots {
    wide: usize,
    high: usize,
    /// How many bytes one dot has: grey, grey and clear, colours, colours and clear.
    each: usize,
    all: Vec<u8>,
    /// Which side is up, as a camera writes it.
    up: u8,
}

/// Its middle fills the place. Nothing: it cannot be read, or it is too large.
pub fn picture(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.len() <= LITTLE {
        return Some(bytes);
    }
    written(fills(&opened(&bytes)?, SIZE, true)?)
}

/// All of it, smaller again for as long as it weighs too much.
pub fn whole(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.len() <= LITTLE {
        return Some(bytes);
    }
    let from = opened(&bytes)?;
    let places = std::iter::successors(Some(WHOLE), |it| Some((it.0 * 3 / 4, it.1 * 3 / 4)).filter(|it| it.1 > 8));
    places.map_while(|place| written(fills(&from, place, false)?)).find(|it| it.len() <= LIGHT)
}

/// Whether this is how a picture begins. A drawing begins with words, so of that one more is looked at.
pub fn is_picture(begins: &[u8]) -> bool {
    match begins {
        [0x89, b'P', b'N', b'G', ..]
        | [0xff, 0xd8, ..]
        | [b'G', b'I', b'F', b'8', ..]
        | [b'B', b'M', _, _, _, _, 0, ..] => true,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => true,
        _ => {
            let words = String::from_utf8_lossy(begins).to_ascii_lowercase();
            let words = words.trim_start_matches('\u{feff}').trim_start();
            let around = ["<?xml", "<!--", "<!doctype svg"].iter().any(|it| words.starts_with(it));
            words.starts_with("<svg") || around && words.contains("<svg") && !words.contains("<html")
        }
    }
}

/// All of a picture for a place with so many dots. Nothing: it is one of those that only go whole, and too heavy for that.
pub fn placed(bytes: Vec<u8>, dots: [u32; 2]) -> Option<Vec<u8>> {
    let [w, h] = [0, 1].map(|n| dots[n].clamp(1, PLACE[n]) as usize);
    // Enough for a window with a shadow around it, which only a PNG has.
    let light = (w * h).clamp(LIGHT, HEAVY);
    let Some(from) = opened(&bytes) else { return Some(bytes).filter(|it| it.len() <= HEAVY) };
    let (wide, high) = if from.up >= 5 { (from.high, from.wide) } else { (from.wide, from.high) };
    if bytes.len() <= light && wide <= w && high <= h {
        return Some(bytes);
    }
    let places = std::iter::successors(Some((w, h)), |it| Some((it.0 * 3 / 4, it.1 * 3 / 4)).filter(|it| it.1 > 8));
    places.map_while(|place| written(fills(&from, place, false)?)).find(|it| it.len() <= light)
}

fn opened(bytes: &[u8]) -> Option<Dots> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => png(bytes),
        [0xff, 0xd8, ..] => photo(bytes),
        [b'R', b'I', b'F', b'F', ..] => webp(bytes),
        _ => None,
    }
}

fn written((w, h, all): (usize, usize, Vec<u8>)) -> Option<Vec<u8>> {
    let mut to = Vec::new();
    if all.iter().skip(3).step_by(4).any(|clear| *clear < 255) {
        let mut it = png::Encoder::new(&mut to, w as u32, h as u32);
        it.set_color(png::ColorType::Rgba);
        it.write_header().ok()?.write_image_data(&all).ok()?;
    } else {
        to = jpeg::write(&all, w, h);
    }
    Some(to)
}

fn png(bytes: &[u8]) -> Option<Dots> {
    let mut from = png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: DOTS * 4 });
    from.set_transformations(png::Transformations::normalize_to_color8());
    let mut from = from.read_info().ok()?;
    let mut all = vec![0; from.output_buffer_size().filter(|it| *it <= DOTS * 4)?];
    let is = from.next_frame(&mut all).ok()?;
    Some(Dots { wide: is.width as usize, high: is.height as usize, each: is.color_type.samples(), all, up: 1 })
}

fn photo(bytes: &[u8]) -> Option<Dots> {
    let how = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut from = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), how);
    from.decode_headers().ok()?;
    let is = from.info()?;
    let (wide, high) = (usize::from(is.width), usize::from(is.height));
    let up = from.exif().map_or(1, |it| up(it));
    (wide * high <= DOTS).then_some(())?;
    Some(Dots { wide, high, each: 3, all: from.decode().ok()?, up })
}

fn webp(bytes: &[u8]) -> Option<Dots> {
    let mut from = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let (wide, high) = from.dimensions();
    let mut all = vec![0; from.output_buffer_size().filter(|it| *it <= DOTS * 4)?];
    from.read_image(&mut all).ok()?;
    let up = from.exif_metadata().ok()?.map_or(1, |it| up(&it));
    Some(Dots { wide: wide as usize, high: high as usize, each: if from.has_alpha() { 4 } else { 3 }, all, up })
}

/// What a camera wrote beside the picture: a list of twelve bytes each, and in one of them which side is up.
fn up(exif: &[u8]) -> u8 {
    let read = || {
        let large = exif.starts_with(b"MM");
        let two = |at: usize| {
            let it = exif.get(at..at + 2)?.try_into().ok()?;
            Some(usize::from(if large { u16::from_be_bytes(it) } else { u16::from_le_bytes(it) }))
        };
        let list = if large { two(6)? } else { two(4)? };
        let one = (0..two(list)?).map(|n| list + 2 + n * 12).find(|at| two(*at) == Some(0x112))?;
        u8::try_from(two(one + 8)?).ok()
    };
    read().unwrap_or(1)
}

/// Each dot of the place is the middle of all those that fall into it.
fn fills(from: &Dots, place: (usize, usize), cuts: bool) -> Option<(usize, usize, Vec<u8>)> {
    let (turned, each) = (from.up >= 5, from.each);
    let (wide, high) = if turned { (from.high, from.wide) } else { (from.wide, from.high) };
    (wide > 0 && high > 0).then_some(())?;
    let shape = (wide.min(high * place.0 / place.1).max(1), high.min(wide * place.1 / place.0).max(1));
    // As much of its middle as has the shape of the place, or all of it in as much of the place as has its shape.
    let ((cut, tall), (w, h)) = if cuts {
        (shape, (place.0.min(shape.0), place.1.min(shape.1)))
    } else {
        let fits = (place.0.min(place.1 * wide / high), place.1.min(place.0 * high / wide));
        ((wide, high), (fits.0.clamp(1, wide), fits.1.clamp(1, high)))
    };
    let (left, top) = ((wide - cut) / 2, (high - tall) / 2);
    let mut to = Vec::with_capacity(w * h * 4);
    for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
        let mut sum = [0u64; 4];
        let mut many = 0;
        for b in top + y * tall / h..top + (y + 1) * tall / h {
            for a in left + x * cut / w..left + (x + 1) * cut / w {
                let (c, d) = if turned { (b, a) } else { (a, b) };
                let c = if matches!(from.up, 2 | 3 | 7 | 8) { from.wide - 1 - c } else { c };
                let d = if matches!(from.up, 3 | 4 | 6 | 7) { from.high - 1 - d } else { d };
                let at = (d * from.wide + c) * each;
                let dot = from.all.get(at..at + each)?;
                let full = if each % 2 == 0 { u64::from(dot[each - 1]) } else { 255 };
                for n in 0..3 {
                    sum[n] += u64::from(dot[if each > 2 { n } else { 0 }]) * full;
                }
                sum[3] += full;
                many += 1;
            }
        }
        to.extend([0, 1, 2].map(|n| (sum[n] / sum[3].max(1)) as u8));
        to.push((sum[3] / many) as u8);
    }
    Some((w, h, to))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// No dot is like the one beside it, so nothing of it can be left out.
    fn noise(wide: u32, high: u32, kind: png::ColorType) -> Vec<u8> {
        let mut n = 7u32;
        let next = |_| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 24) as u8
        };
        let all: Vec<u8> = (0..(wide * high) as usize * kind.samples()).map(next).collect();
        let mut to = vec![];
        let mut it = png::Encoder::new(&mut to, wide, high);
        it.set_color(kind);
        it.write_header().unwrap().write_image_data(&all).unwrap();
        to
    }

    #[test]
    fn all_of_it_stands_small_and_never_weighs_much() {
        for (wide, high) in [(1_600, 1_000), (900, 1_600), (3_000, 60)] {
            for kind in [png::ColorType::Rgb, png::ColorType::Rgba] {
                let small = whole(noise(wide, high, kind)).unwrap();
                assert!(small.len() <= LIGHT, "{} bytes", small.len());
                let it = opened(&small).unwrap();
                assert!(it.wide <= WHOLE.0 && it.high <= WHOLE.1, "{} by {}", it.wide, it.high);
                let bends = (it.wide as f32 * high as f32 / wide as f32 - it.high as f32).abs();
                assert!(bends <= 1.5, "{wide} by {high} became {} by {}", it.wide, it.high);
            }
        }
        // What weighs nothing goes as it is, and what cannot be read is not sent large instead.
        assert_eq!(whole(b"GIF89a".to_vec()).as_deref(), Some(&b"GIF89a"[..]));
        assert_eq!(whole([b"GIF89a".to_vec(), vec![0; LITTLE]].concat()), None);
        assert_eq!(whole([b"\x89PNG".to_vec(), vec![0; LITTLE]].concat()), None);
    }

    /// 420 by 228 dots or the other way round, and one corner of it is white: which one is up to the camera.
    #[test]
    fn a_photo_stands_as_the_camera_was_held() {
        // Where the corner on top at the left of the file is seen, by what the camera wrote.
        let corners = [
            (1, false, false),
            (2, true, false),
            (3, true, true),
            (4, false, true),
            (5, false, false),
            (6, true, false),
            (7, true, true),
            (8, false, true),
        ];
        for (up, right, foot) in corners {
            let (wide, high) = if up < 5 { SIZE } else { (SIZE.1, SIZE.0) };
            let dot = |n: usize| if n % wide < 9 && n / wide < 9 { 255 } else { 0 };
            let from = Dots { wide, high, each: 1, all: (0..wide * high).map(dot).collect(), up };
            let (w, h, all) = fills(&from, SIZE, true).unwrap();
            assert_eq!((w, h), SIZE);
            let seen =
                |right: bool, foot: bool| all[((if foot { h - 1 } else { 0 }) * w + if right { w - 1 } else { 0 }) * 4];
            for (r, f) in [(false, false), (true, false), (false, true), (true, true)] {
                assert_eq!(seen(r, f) == 255, (r, f) == (right, foot), "{up}: {r} {f}");
            }
        }
        let list = |large: bool| {
            let two = |it: u16| if large { it.to_be_bytes() } else { it.to_le_bytes() };
            let four = |it: u32| if large { it.to_be_bytes() } else { it.to_le_bytes() };
            let head = [if large { *b"MM" } else { *b"II" }, two(42)].concat();
            [
                head,
                four(8).into(),
                two(2).into(),
                vec![0; 12],
                two(0x112).into(),
                two(3).into(),
                four(1).into(),
                two(6).into(),
                vec![0; 6],
            ]
            .concat()
        };
        assert_eq!((up(&list(true)), up(&list(false)), up(b"MM"), up(b"")), (6, 6, 1, 1));
    }
}
