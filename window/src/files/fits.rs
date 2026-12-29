//! A picture with no more dots than its place has. One of a whole screen in a row of small ones took forty times as much
//! memory as one sees of it, here and at the graphics card.

use stencil_ui::gfx::ImageData;

/// The parts of a dot are counted in these.
const WHOLE: f64 = 4096.0;

/// Which of `from` dots lie under the one at `n` of `to`, and how much of each counts.
fn under(n: u32, from: u32, to: u32) -> impl Iterator<Item = (usize, u32)> {
    let by = f64::from(from) / f64::from(to);
    let (begins, ends) = (f64::from(n) * by, (f64::from(n + 1) * by).min(f64::from(from)));
    // From the beginning up to there, so that all of them together are always a whole one.
    let up_to = move |at: f64| ((at.clamp(begins, ends) - begins) / (ends - begins) * WHOLE).round() as u32;
    (begins as u32..ends.ceil() as u32).map(move |at| (at as usize, up_to(f64::from(at + 1)) - up_to(f64::from(at))))
}

/// The same in its own shape, so large that it is all in this place. Nothing when it has no more dots than that.
pub fn fits(it: &ImageData, place: [f32; 2]) -> Option<ImageData> {
    let by = (place[0] / it.width as f32).min(place[1] / it.height as f32);
    if by >= 1.0 || it.bytes.is_empty() {
        return None;
    }
    let [wide, high] = [it.width, it.height].map(|side| ((side as f32 * by).round() as u32).max(1));
    Some(smaller(it, it.height, [wide, high]))
}

/// The same so large that it fills this place from the top. What lies under its foot is cut off, a long page above all, and
/// what lies beside it stays: a place that is wider shows more of that. Nothing when that is all of it as it is.
pub fn fills(it: &ImageData, place: [f32; 2]) -> Option<ImageData> {
    if it.bytes.is_empty() {
        return None;
    }
    let by = (place[0] / it.width as f32).max(place[1] / it.height as f32);
    let rows = ((place[1] / by).round() as u32).clamp(1, it.height);
    let [wide, high] = [it.width, rows].map(|side| ((side as f32 * by.min(1.0)).round() as u32).max(1));
    ([wide, high] != [it.width, it.height]).then(|| smaller(it, rows, [wide, high]))
}

/// So many of its upper rows with so many dots, across and down. Each new dot is the mean of what lies under it.
/// `stencil_image::fit` says the same and takes ten times as long.
fn smaller(it: &ImageData, rows: u32, [wide, high]: [u32; 2]) -> ImageData {
    let across: Vec<_> = (0..wide)
        .flat_map(|n| under(n, it.width, wide).map(move |(at, part)| (n as usize * 4, at * 4, part)))
        .collect();
    let long = it.width as usize * 4;
    let (mut line, mut dots) = (vec![0_u32; long], vec![0_u32; wide as usize * 4]);
    let mut bytes = Vec::with_capacity(dots.len() * high as usize);
    for n in 0..high {
        line.fill(0);
        for (at, part) in under(n, rows, high) {
            line.iter_mut().zip(&it.bytes[at * long..][..long]).for_each(|(sum, dot)| *sum += u32::from(*dot) * part);
        }
        dots.fill(1 << 23);
        for &(to, from, part) in &across {
            (0..4).for_each(|i| dots[to + i] += line[from + i] * part);
        }
        bytes.extend(dots.iter().map(|sum| (sum >> 24) as u8));
    }
    ImageData { width: wide, height: high, format: it.format, bytes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stencil_ui::color::Rgba8;
    use stencil_ui::gfx::ImageFormat;

    #[test]
    fn a_smaller_picture_is_the_one_that_the_kit_makes_of_it() {
        let dot = |x: u32, y: u32| {
            let line = if x % 7 == 0 || y % 11 < 2 { 255 } else { (x * 3 + y * 5) % 200 };
            Rgba8([line as u8, (x / 3) as u8, (y / 2) as u8, if x > 300 { 255 } else { (100 + y / 4) as u8 }])
        };
        // To less than half of it the kit goes in steps, and they are the same only where each is a whole half.
        for (width, height, place) in [
            (640, 400, [480.0, 300.0]),
            (640, 400, [160.0, 100.0]),
            (660, 396, [333.0, 1_000.0]),
            (500, 400, [400.0, 1_000.0]),
            (84, 280, [360.0, 150.0]),
            (700, 1, [400.0, 50.0]),
        ] {
            let pixels: Vec<_> = (0..width * height).map(|at| dot(at % width, at / width)).collect();
            let all = stencil_image::Bitmap { width, height, pixels };
            let bytes = all.clone().premultiply().into_bytes();
            let it = ImageData { width, height, format: ImageFormat::Rgba8Premul, bytes };
            let small = fits(&it, place).unwrap();
            let theirs = stencil_image::fit(all, small.width.max(small.height));
            assert!(small.width as f32 <= place[0] && small.height as f32 <= place[1], "{place:?}");
            assert_eq!((small.width, small.height), (theirs.width, theirs.height), "{width} by {height}");
            let off = small.bytes.iter().zip(theirs.into_bytes()).map(|(a, b)| a.abs_diff(b)).max().unwrap();
            assert!(off <= 2, "{width} by {height}: {off} of 255");
            assert!(fits(&small, place).is_none(), "it fits by now");
        }
    }

    /// A picture of a long page stood there with a fifth of the dots that its place has.
    #[test]
    fn what_fills_a_place_is_cut_at_its_foot_and_nowhere_else() {
        for ((width, height), place, is) in [
            ((640, 400), [528.0, 330.0], Some([528, 330])),
            ((640, 2_500), [528.0, 330.0], Some([528, 330])),
            ((640, 2_500), [1_600.0, 1_000.0], Some([640, 400])),
            ((960, 540), [528.0, 330.0], Some([587, 330])),
            ((1_500, 150), [528.0, 330.0], None),
            ((640, 400), [1_600.0, 1_000.0], None),
        ] {
            // What one sees of it goes from dark to light, and what is cut off is black.
            let seen = (width * 5 / 8).min(height);
            let row = |y: u32| if y < seen { 100 + (y * 100 / seen) as u8 } else { 0 };
            let bytes = (0..height).flat_map(|y| [row(y), row(y), row(y), 255].repeat(width as usize)).collect();
            let it = ImageData { width, height, format: ImageFormat::Rgba8Premul, bytes };
            let small = fills(&it, place);
            assert_eq!(small.as_ref().map(|it| [it.width, it.height]), is, "{width} by {height}");
            if let Some(small) = small {
                assert_eq!(small.bytes.len(), (small.width * small.height * 4) as usize);
                assert!(small.bytes[0] <= 101 && small.bytes[small.bytes.len() - 4] >= 198, "{width} by {height}");
                assert!(fills(&small, place).is_none(), "it fits by now");
            }
        }
    }

    #[test]
    fn one_colour_stays_what_it_is() {
        for dot in [[255; 4], [1, 2, 3, 255], [0; 4], [9, 8, 7, 10]] {
            let it =
                ImageData { width: 777, height: 333, format: ImageFormat::Rgba8Premul, bytes: dot.repeat(777 * 333) };
            let small = fits(&it, [100.0, 100.0]).unwrap();
            assert_eq!((small.width, small.height), (100, 43));
            assert!(small.bytes.as_chunks::<4>().0.iter().all(|it| *it == dot), "{dot:?}");
        }
    }
}
