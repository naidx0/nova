//! A picture as small as it stands in a talk on a phone. What reads each kind stands here by itself: a library for all of
//! them brings colour profiles and more, 1.3 MB of it.

mod jpeg;

use std::io::Cursor;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Three dots for each point of the place it has there, 140 by 76.
const SIZE: (usize, usize) = (420, 228);
/// What is no larger than this goes as it is, whatever kind it is.
const LITTLE: usize = 32 << 10;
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
    let from = match &*bytes {
        [0x89, b'P', b'N', b'G', ..] => png(&bytes),
        [0xff, 0xd8, ..] => photo(&bytes),
        [b'R', b'I', b'F', b'F', ..] => webp(&bytes),
        _ => None,
    }?;
    let (w, h, all) = fills(&from)?;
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
fn fills(from: &Dots) -> Option<(usize, usize, Vec<u8>)> {
    let (turned, each) = (from.up >= 5, from.each);
    let (wide, high) = if turned { (from.high, from.wide) } else { (from.wide, from.high) };
    // As much of its middle as has the shape of the place.
    let (cut, tall) = (wide.min(high * SIZE.0 / SIZE.1).max(1), high.min(wide * SIZE.1 / SIZE.0).max(1));
    let (left, top) = ((wide - cut) / 2, (high - tall) / 2);
    let (w, h) = (SIZE.0.min(cut), SIZE.1.min(tall));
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
            let (w, h, all) = fills(&from).unwrap();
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
