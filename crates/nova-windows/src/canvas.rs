//! The dots of a window: laid over each other, cut, made smaller and written as a picture.

use std::ops::Range;

use crate::Room;
use crate::line::{No, Step};
use crate::reach::Picture;

/// The longest side an agent gets. More only costs it more.
const MOST: i32 = 1400;

/// What makes the colour of a dot. What Windows writes beside it says nothing.
const COLOR: u32 = 0xff_ffff;

pub struct Canvas {
    pub wide: i32,
    pub high: i32,
    /// Blue, green, red and nothing are the bytes of one number.
    pub dots: Vec<u32>,
}

impl Canvas {
    /// What the system's own program has written.
    #[cfg(target_os = "macos")]
    pub fn read(png: &[u8]) -> Option<Self> {
        let mut read = png::Decoder::new(std::io::Cursor::new(png));
        read.set_transformations(png::Transformations::normalize_to_color8());
        let mut read = read.read_info().ok()?;
        let mut dots = vec![0; read.output_buffer_size()?];
        let about = read.next_frame(&mut dots).ok()?;
        let each = Some(about.color_type.samples()).filter(|it| *it > 2)?;
        let dots = dots.chunks_exact(each).map(|dot| u32::from_le_bytes([dot[2], dot[1], dot[0], 0])).collect();
        Some(Self { wide: about.width as i32, high: about.height as i32, dots })
    }

    fn whole(&self) -> Room {
        Room { left: 0, top: 0, right: self.wide, bottom: self.high }
    }

    /// Where the dots of this room are, row by row.
    fn rows(&self, room: Room) -> impl Iterator<Item = Range<usize>> + use<> {
        let (room, wide) = (room.cut(self.whole()), self.wide);
        let rows = if room.any() { room.top..room.bottom } else { 0..0 };
        rows.map(move |y| (y * wide + room.left) as usize..(y * wide + room.right) as usize)
    }

    pub fn fill(&mut self, room: Room) {
        self.rows(room).for_each(|row| self.dots[row].fill(0));
    }

    /// Black where these are on the screen, in a picture of the window in `whole` with so many dots for a point.
    #[cfg_attr(windows, expect(dead_code, reason = "there a point is a dot"))]
    pub fn covers(&mut self, all: &[Room], whole: Room, dots: f64) {
        for room in all {
            let r = room.moved(-whole.left, -whole.top);
            let (near, far) =
                (|v: i32| (f64::from(v) * dots).floor() as i32, |v: i32| (f64::from(v) * dots).ceil() as i32);
            self.fill(Room { left: near(r.left), top: near(r.top), right: far(r.right), bottom: far(r.bottom) });
        }
    }

    /// Puts another one over this. What of it lies outside is cut.
    pub fn lay(&mut self, over: &Self, x: i32, y: i32) {
        let seen = over.whole().moved(x, y).cut(self.whole());
        for (to, from) in self.rows(seen).zip(over.rows(seen.moved(-x, -y))) {
            self.dots[to].copy_from_slice(&over.dots[from]);
        }
    }

    /// How much is drawn there: how often a dot is another one than its neighbour.
    fn drawn_in(&self, room: Room) -> usize {
        let row = |row: Range<usize>| self.dots[row].windows(2).filter(|two| (two[0] ^ two[1]) & COLOR != 0).count();
        self.rows(room).map(row).sum()
    }

    /// Two pictures of the same moment: this one lacks what the program drew last, `late` lacks what the graphics card drew.
    /// So each part counts as it is where more of it is. What lies in another part comes after that one.
    pub fn with(self, late: &Self, parts: &[Room]) -> Self {
        let mut dots = self.dots.clone();
        for room in parts {
            let from = if late.drawn_in(*room) > self.drawn_in(*room) { late } else { &self };
            self.rows(*room).for_each(|row| dots[row.clone()].copy_from_slice(&from.dots[row]));
        }
        Self { dots, ..self }
    }

    pub fn is_empty(&self) -> bool {
        self.dots.iter().all(|dot| dot & COLOR == 0)
    }

    pub fn part(&self, room: Room) -> Self {
        let dots = self.rows(room).flat_map(|row| &self.dots[row]).copied().collect();
        let room = room.cut(self.whole());
        Self { wide: room.wide().max(0), high: room.high().max(0), dots }
    }

    /// Smaller, by the middle of the dots that become one.
    pub fn small(self) -> (Self, f64) {
        let scale = f64::from(MOST) / f64::from(self.wide.max(self.high).max(1));
        if scale >= 1.0 {
            return (self, 1.0);
        }
        let (wide, high) = ((f64::from(self.wide) * scale) as i32, (f64::from(self.high) * scale) as i32);
        let mut dots = Vec::with_capacity((wide * high) as usize);
        let span = |n: i32, all: i32, of: i32| {
            let from = (i64::from(n) * i64::from(of) / i64::from(all)) as i32;
            (from, ((i64::from(n + 1) * i64::from(of) / i64::from(all)) as i32).max(from + 1))
        };
        for y in 0..high {
            let (top, bottom) = span(y, high, self.high);
            for x in 0..wide {
                let (left, right) = span(x, wide, self.wide);
                let mut sum = [0u32; 3];
                for row in top..bottom {
                    let row = row * self.wide;
                    for dot in &self.dots[(row + left) as usize..(row + right) as usize] {
                        sum.iter_mut().zip(dot.to_le_bytes()).for_each(|(sum, part)| *sum += u32::from(part));
                    }
                }
                let [blue, green, red] = sum.map(|sum| sum / ((bottom - top) * (right - left)) as u32);
                dots.push(blue | green << 8 | red << 16);
            }
        }
        (Self { wide, high, dots }, scale)
    }

    /// What an agent gets of the window in `whole`, or of a part of it. `dots`: so many are a point of the screen.
    pub fn taken(&self, whole: Room, only: Option<Room>, dots: f64) -> Step<Picture> {
        let room = only.map_or(whole, |only| only.cut(whole)).moved(-whole.left, -whole.top);
        if !room.any() {
            return Err("It cannot be seen. Scroll to it first.".into());
        }
        let [left, top, right, bottom] =
            [room.left, room.top, room.right, room.bottom].map(|n| (f64::from(n) * dots) as i32);
        let (canvas, scale) = self.part(Room { left, top, right, bottom }).small();
        Ok(Picture { png: canvas.png()?, scale: scale * dots, corner: (room.left, room.top) })
    }

    pub fn png(&self) -> Step<Vec<u8>> {
        let broken = |why: png::EncodingError| No::Why(format!("The picture could not be made: {why}."));
        let mut out = vec![];
        let mut png = png::Encoder::new(&mut out, self.wide as u32, self.high as u32);
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::Fast);
        let color = |dot: &u32| {
            let [blue, green, red, _] = dot.to_le_bytes();
            [red, green, blue]
        };
        let dots: Vec<u8> = self.dots.iter().flat_map(color).collect();
        png.write_header().and_then(|mut png| png.write_image_data(&dots)).map_err(broken)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of dots for each word, a letter for each colour.
    fn canvas(rows: [&str; 2]) -> Canvas {
        let dots = rows.iter().flat_map(|row| row.bytes()).map(u32::from).collect();
        Canvas { wide: rows[0].len() as i32, high: 2, dots }
    }

    #[test]
    fn each_part_is_taken_from_the_picture_that_has_more_of_it() {
        // At the left a label that came too late, at the right a page that only the graphics card has.
        let (first, late) = (canvas(["....abcd", "....efgh"]), canvas(["x.y.    ", ".z..    "]));
        let room = |left, right| Room { left, top: 0, right, bottom: 2 };
        let both = first.with(&late, &[room(0, 8), room(0, 4), room(4, 90)]);
        assert_eq!(both.dots, canvas(["x.y.abcd", ".z..efgh"]).dots);
        // The same in both, or nothing there at all: it stays as it was.
        let same = both.with(&canvas(["        "; 2]), &[room(0, 8)]);
        assert_eq!(same.dots, canvas(["x.y.abcd", ".z..efgh"]).dots);
    }
}
