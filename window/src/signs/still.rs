//! The signs as pictures, for a system that plays them by itself. The same arithmetic as when we paint them.

use std::collections::HashMap;

use stencil_ui::color::Rgba;

use super::cells::{self, LAP, blunt};
use super::gleam::HALF;
use super::letters::Letters;
use super::small::{Bit, dots};
use crate::clock::{self, TITLE_LIGHT};
use nova_desk::Shape;

/// What plays, and so all that its pictures follow from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plays {
    Cells(Shape),
    Arc,
    Hexagon,
    Dots,
}

/// How much of each dot a cell covers that lies there and is so large, or a part of a line. For one place alone. Many pictures of a round
/// differ only in their light, and what costs time is the edges: without this a Mac was at one sign for 295 ms.
pub type Covers = HashMap<[i64; 4], Vec<f64>>;

/// In a second, as when we paint them.
const RATE: f64 = 30.0;
/// Of the light in the hexagon, which only gets brighter and darker. So there is a whole number of them in a round, and on a screen
/// of 60 they come evenly.
const LIGHTS: f64 = 20.0;

impl Plays {
    /// When each of its pictures comes, in seconds, and last when it is where it began.
    pub fn times(self) -> Vec<f64> {
        let (seconds, rate) = match self {
            Plays::Hexagon => (LAP, LIGHTS),
            // Two rounds, for a whole number of pictures.
            Plays::Arc => (2.0 * LAP, RATE),
            Plays::Cells(Shape::Run | Shape::Helpers) => (1.5, RATE),
            Plays::Cells(Shape::Think) => (0.9, RATE),
            Plays::Cells(Shape::Read) | Plays::Dots => (4.0 / 3.0, RATE),
            Plays::Cells(Shape::Write) => (2.0, RATE),
        };
        (0..=(seconds * rate).round() as usize).map(|n| n as f64 / rate).collect()
    }

    /// How it looks at this second, in a square of so many dots, `inside` of a whole number of them.
    pub fn still(
        self,
        t: f64,
        size: f64,
        inside: [f64; 2],
        room: [usize; 2],
        ink: Rgba,
        known: &mut Covers,
    ) -> Vec<u8> {
        let bits: Vec<Bit> = match self {
            Plays::Cells(does) => cells::cells(does, t).into(),
            Plays::Hexagon => cells::hexagon(t).into(),
            Plays::Arc => vec![cells::arc(t).0],
            Plays::Dots => dots(t, 1.0).collect(),
        };
        let mut all = vec![0.0; room[0] * room[1]];
        let is = |it: f64| (it * 1e6).round() as i64;
        let mut lies = |covers: &[f64], light: f64| {
            for (under, covers) in all.iter_mut().zip(covers) {
                *under += *covers * light * (1.0 - *under);
            }
        };
        for ([x, y], half, light) in bits {
            let covers = known.entry([is(x), is(y), is(half), 0]).or_insert_with(|| {
                let (at, half) = ([inside[0] + x * size, inside[1] + y * size], half * size);
                bit(at, half, (self != Plays::Dots).then(|| blunt(at, half, 0.0)), room)
            });
            lies(covers, light);
        }
        let runs = if self == Plays::Arc { cells::arc(t).1.to_vec() } else { vec![] };
        for run in runs {
            let covers = known.entry([is(run[0]), is(run[1]), 0, 1]).or_insert_with(|| {
                let there = |[x, y]: [f64; 2]| [inside[0] + x * size, inside[1] + y * size];
                let (points, edge) = (cells::points(run).map(there), cells::edge(run).map(there));
                along(&points, cells::WIDE * size / 2.0, &edge, room)
            });
            lies(covers, run[2]);
        }
        all.into_iter().flat_map(|part| dot(ink, part)).collect()
    }
}

/// How much of each dot of the room lies in it. Without an edge it is round.
fn bit([x, y]: [f64; 2], half: f64, edge: Option<[[f64; 2]; 12]>, [wide, high]: [usize; 2]) -> Vec<f64> {
    let mut all = vec![0.0; wide * high];
    let near = |at: f64, most: usize| {
        let [from, to] = [at - half - 1.0, at + half + 1.0].map(|it| it.clamp(0.0, most as f64) as usize);
        from..(to + 1).min(most)
    };
    for (row, column) in near(y, high).flat_map(|row| near(x, wide).map(move |column| (row, column))) {
        all[row * wide + column] = match &edge {
            // As the kit draws a round one: by how far it is to its edge.
            None => {
                let from = (column as f64 + 0.5 - x).hypot(row as f64 + 0.5 - y);
                (half - from + 0.5).clamp(0.0, 1.0)
            }
            Some(edge) => in_cell(edge, [x, y], half, [column, row]),
        };
    }
    all
}

/// How much of each dot of the room lies in a line, of which one knows the middle, half of its width and its edge.
fn along(points: &[[f64; 2]], half: f64, edge: &[[f64; 2]], [wide, high]: [usize; 2]) -> Vec<f64> {
    let far = |[x, y]: [f64; 2], two: &[[f64; 2]]| {
        let ([ax, ay], [bx, by]) = (two[0], two[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let part = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (x - ax - part * dx).hypot(y - ay - part * dy)
    };
    // From the middle of a dot to its corner.
    const CORNER: f64 = 0.71;
    let of = |n: usize| {
        let at = [(n % wide) as f64, (n / wide) as f64];
        let middle = at.map(|it| it + 0.5);
        match points.windows(2).map(|two| far(middle, two)).fold(f64::MAX, f64::min) - half {
            off if off > CORNER => 0.0,
            off if off < -CORNER => 1.0,
            _ => covers(at, |dot| round(edge, dot) != 0),
        }
    };
    (0..wide * high).map(of).collect()
}

/// The light along the line of the box: as wide as in talk.css, with its stops.
pub const LIGHT: f64 = 160.0;
pub fn light(wide: usize, high: usize, ink: Rgba) -> Vec<u8> {
    const STOPS: [f64; 9] = [0.0, 0.15, 0.5, 0.85, 1.0, 0.85, 0.5, 0.15, 0.0];
    let row = (0..wide).flat_map(|x| {
        let at = (x as f64 + 0.5) / wide as f64 * 8.0;
        let (n, part) = (at as usize, at.fract());
        dot(ink, STOPS[n] + (STOPS[n + 1] - STOPS[n]) * part)
    });
    row.collect::<Vec<_>>().repeat(high)
}

/// What goes over words, one dot high: the light as wide as there, and once more where the next round has it. So words as
/// wide as nearly two rounds still have both.
pub fn lights(dots: f64, ink: Rgba) -> Vec<u8> {
    let whole = |it: f64| (it * dots).round() as usize;
    let one = light(whole(clock::WIDE), 1, ink);
    let mut all = one.clone();
    all.resize(4 * whole(clock::WAY), 0);
    all.extend(one);
    all
}

/// The light over a title, one dot high: as in left.css, with its stops. At both ends it is as the title is at rest.
pub fn over_title(dots: f64, [works, shade, light]: [Rgba; 3]) -> Vec<u8> {
    let stops = [(0.0, works), (72.0, shade), (116.0, light), (172.0, light), (216.0, shade), (TITLE_LIGHT, works)];
    let row = (0..(TITLE_LIGHT * dots).round() as usize).flat_map(|x| {
        let at = (x as f64 + 0.5) / dots;
        let n = stops.windows(2).position(|it| at < it[1].0).unwrap_or(stops.len() - 2);
        let [(from, a), (to, b)] = [stops[n], stops[n + 1]];
        let near = (at - from) / (to - from);
        let mix = |a: f32, b: f32| ((f64::from(a) * (1.0 - near) + f64::from(b) * near) * 255.0).round() as u8;
        [mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), 255]
    });
    row.collect()
}

/// The dot in which something begins that lies at `at`, also where its numbers are a hair off.
pub fn whole(at: f64) -> f64 {
    (at + 0.01).floor()
}

/// Where a light shows that goes over the sign of a helper: on its cell, but for what the drawing covers that lies over the
/// light. `size`, `inside` and the rest are those of `Plays::still`.
pub fn lit(size: f64, inside: [f64; 2], [wide, high]: [usize; 2], drawing: &Letters) -> Vec<u8> {
    let (middle, half) = (inside.map(|it| it + size / 2.0), HALF * size);
    let edge = blunt(middle, half, 0.0);
    let of = &drawing.still;
    let covered = |column: usize, row: usize| {
        let [x, y] = [column as f64 - whole(inside[0]) - drawing.at[0], row as f64 - whole(inside[1]) - drawing.at[1]];
        let there = (0.0..of.wide as f64).contains(&x) && (0.0..of.high as f64).contains(&y);
        if there { f64::from(of.dots[4 * (y as usize * of.wide + x as usize) + 3]) / 255.0 } else { 0.0 }
    };
    let all = (0..high).flat_map(|row| (0..wide).map(move |column| (column, row)));
    all.flat_map(|(column, row)| {
        // What the drawing covers half is dark already, and a light over both adds more to it than one under the drawing. To
        // this power it is as near as it gets in the colours of all helpers together.
        let part = in_cell(&edge, middle, half, [column, row]) * (1.0 - covered(column, row)).powf(1.75);
        [(part * 255.0).round() as u8; 4]
    })
    .collect()
}

/// As we paint them the light is all of its alpha.
pub fn dot(ink: Rgba, part: f64) -> [u8; 4] {
    let [r, g, b] = [ink.r(), ink.g(), ink.b()].map(|it| f64::from(it) * part);
    [r, g, b, part].map(|it| (it * 255.0).round() as u8)
}

/// How much of this dot lies in a cell. Only at its edge that has to be looked at.
fn in_cell(edge: &[[f64; 2]], [x, y]: [f64; 2], half: f64, [column, row]: [usize; 2]) -> f64 {
    match (column as f64 + 0.5 - x).hypot(row as f64 + 0.5 - y) {
        from if from > half + 0.75 => 0.0,
        from if from < half * 0.8 - 0.75 => 1.0,
        _ => covers([column as f64, row as f64], |dot| within(edge, dot)),
    }
}

/// How much of a dot of the screen lies in it.
fn covers([x, y]: [f64; 2], within: impl Fn([f64; 2]) -> bool) -> f64 {
    const EACH: usize = 4;
    let at = |n: usize| (n as f64 + 0.5) / EACH as f64;
    let all = (0..EACH * EACH).filter(|n| within([x + at(n % EACH), y + at(n / EACH)]));
    all.count() as f64 / (EACH * EACH) as f64
}

/// How often an edge goes round it, whatever way its corners go.
fn round(edge: &[[f64; 2]], [x, y]: [f64; 2]) -> i32 {
    let passes = |i: usize| {
        let ([ax, ay], [bx, by]) = (edge[i], edge[(i + 1) % edge.len()]);
        let crosses = (ay <= y) != (by <= y) && ax + (y - ay) / (by - ay) * (bx - ax) > x;
        i32::from(crosses) * if by > ay { 1 } else { -1 }
    };
    (0..edge.len()).map(passes).sum()
}

/// All its corners go round the same way.
fn within(edge: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let side = |i: usize| {
        let ([ax, ay], [bx, by]) = (edge[i], edge[(i + 1) % edge.len()]);
        (bx - ax) * (y - ay) - (by - ay) * (x - ax) >= 0.0
    };
    (0..edge.len()).all(side)
}
