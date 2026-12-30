//! Lines, blocks, braille and the arrows of prompts, drawn on the grid instead of taken from a font: a font draws them to
//! its own height and width, so they would leave gaps or run into each other. Every edge is a whole pixel, and two cells
//! side by side share theirs. The geometry is Tern's (`lib/termview`: boxdraw, blocks, powerline), MIT.

use std::f32::consts::FRAC_PI_2;

use stencil_ui::color::Rgba;

use super::kit::Shape;

/// For U+2500 to U+257F, the line that reaches the left, right, upper and lower edge: light, heavy or double.
const ARMS: &str = "\
    LL.. HH.. ..LL ..HH LL.. HH.. ..LL ..HH LL.. HH.. ..LL ..HH .L.L .H.L .L.H .H.H \
    L..L H..L L..H H..H .LL. .HL. .LH. .HH. L.L. H.L. L.H. H.H. .LLL .HLL .LHL .LLH \
    .LHH .HHL .HLH .HHH L.LL H.LL L.HL L.LH L.HH H.HL H.LH H.HH LL.L HL.L LH.L HH.L \
    LL.H HL.H LH.H HH.H LLL. HLL. LHL. HHL. LLH. HLH. LHH. HHH. LLLL HLLL LHLL HHLL \
    LLHL LLLH LLHH HLHL LHHL HLLH LHLH HHHL HHLH HLHH LHHH HHHH LL.. HH.. ..LL ..HH \
    DD.. ..DD .D.L .L.D .D.D D..L L..D D..D .DL. .LD. .DD. D.L. L.D. D.D. .DLL .LDD \
    .DDD D.LL L.DD D.DD DD.L LL.D DD.D DDL. LLD. DDD. DDLL LLDD DDDD .L.L L..L L.L. \
    .LL. .... .... .... L... ..L. .L.. ...L H... ..H. .H.. ...H LH.. ..LH HL.. ..HL";

type Rect = [f32; 4];

/// One cell, and how its lines lie in it.
struct Cell {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Where lines meet.
    mid: [f32; 2],
    light: f32,
    heavy: f32,
    scale: f32,
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Up,
    Down,
}

/// `shape` with this letter drawn into this cell, or as it was when it is one for the font.
pub fn draw(shape: Shape, letter: char, [x, y, w, h]: Rect, scale: f32, ink: Rgba) -> Result<Shape, Shape> {
    if !drawn(letter) {
        return Err(shape);
    }
    let cell = Cell::new(x, y, w, h, scale);
    Ok(match letter {
        '\u{2571}'..='\u{2573}' => cell.diagonal(shape, letter, ink),
        '\u{256d}'..='\u{2570}' => cell.arc(shape, letter, ink),
        '\u{2504}'..='\u{250b}' | '\u{254c}'..='\u{254f}' => cell.dashes(letter).into_iter().fold(shape, rects(ink)),
        '\u{2500}'..='\u{257f}' => cell.lines(arms(letter)).into_iter().fold(shape, rects(ink)),
        '\u{2591}'..='\u{2593}' => {
            let shade = (letter as u32 - 0x2590) as f32 / 4.0;
            shape.rect(cell.part([0.0, 0.0, 1.0, 1.0]), ink.with_alpha(ink.a() * shade))
        }
        '\u{2580}'..='\u{259f}' => cell.blocks(letter).into_iter().fold(shape, rects(ink)),
        '\u{2800}'..='\u{28ff}' => cell.braille(shape, letter, ink),
        _ => cell.arrow(shape, letter, ink),
    })
}

pub fn drawn(letter: char) -> bool {
    matches!(letter, '\u{2500}'..='\u{259f}' | '\u{2800}'..='\u{28ff}' | '\u{e0b0}'..='\u{e0b7}')
}

fn rects(ink: Rgba) -> impl Fn(Shape, Rect) -> Shape {
    move |shape, rect| if rect[2] > 0.0 && rect[3] > 0.0 { shape.rect(rect, ink) } else { shape }
}

fn arms(letter: char) -> [u8; 4] {
    let at = (letter as usize - 0x2500) * 5;
    ARMS.as_bytes()[at..at + 4].try_into().unwrap_or([b'.'; 4])
}

impl Cell {
    fn new(x: f32, y: f32, w: f32, h: f32, scale: f32) -> Self {
        let snap = |v: f32| (v * scale).round() / scale;
        // Never less than a pixel, so a line stays in sight.
        let thick = |v: f32| (v * scale).round().max(1.0) / scale;
        let mid = [snap(x + w / 2.0), snap(y + h / 2.0)];
        Self { x, y, w, h, mid, light: thick(w / 8.0), heavy: thick(w / 4.0), scale }
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    /// A lying line from `a` to `b` around `y`.
    fn lying(&self, a: f32, b: f32, y: f32, thick: f32) -> Rect {
        let (x, y) = (self.snap(a.min(b)), self.snap(y - thick / 2.0));
        [x, y, self.snap(a.max(b)) - x, thick]
    }

    fn standing(&self, a: f32, b: f32, x: f32, thick: f32) -> Rect {
        let (x, y) = (self.snap(x - thick / 2.0), self.snap(a.min(b)));
        [x, y, thick, self.snap(a.max(b)) - y]
    }

    /// From the edge to so far past the middle.
    fn arm(&self, side: Side, reach: f32, thick: f32) -> Rect {
        let [x, y] = self.mid;
        match side {
            Side::Left => self.lying(self.x, x + reach, y, thick),
            Side::Right => self.lying(x - reach, self.x + self.w, y, thick),
            Side::Up => self.standing(self.y, y + reach, x, thick),
            Side::Down => self.standing(y - reach, self.y + self.h, x, thick),
        }
    }

    /// How far a line and, if it is double, its hollow go past the middle, as fonts draw the joints: a single line runs
    /// to the far side of what it meets, a double one that meets a double nests in it, and one that is crossed is cut.
    fn reach(&self, line: u8, opposite: u8, across: [u8; 2]) -> (f32, f32) {
        let light = self.light;
        let half = |line| match line {
            b'L' => light / 2.0,
            b'H' => self.heavy / 2.0,
            b'D' => light * 1.5,
            _ => 0.0,
        };
        let past = half(across[0]).max(half(across[1]));
        let doubles = across.iter().filter(|l| **l == b'D').count();
        let crossed = !across.contains(&b'.');
        match (line, doubles) {
            (b'L' | b'H', 2) => (-0.5 * light, 0.0),
            (b'L' | b'H', 1) => (1.5 * light, 0.0),
            (b'L' | b'H', _) => (past, 0.0),
            (b'D', 1..) => (1.5 * light, 0.5 * light),
            (b'D', _) if past == 0.0 || (!crossed && opposite == b'D') => (0.0, 0.0),
            (b'D', _) => (past, -past),
            _ => (0.0, 0.0),
        }
    }

    /// Without two that lie on each other: see-through ink would be darker there.
    fn lines(&self, [l, r, u, d]: [u8; 4]) -> Vec<Rect> {
        let (mut ink, mut hollow) = (vec![], vec![]);
        for (side, line, opposite, across) in [
            (Side::Left, l, r, [u, d]),
            (Side::Right, r, l, [u, d]),
            (Side::Up, u, d, [l, r]),
            (Side::Down, d, u, [l, r]),
        ] {
            let (outer, inner) = self.reach(line, opposite, across);
            match line {
                b'L' => ink.push(self.arm(side, outer, self.light)),
                b'H' => ink.push(self.arm(side, outer, self.heavy)),
                b'D' => {
                    ink.push(self.arm(side, outer, 3.0 * self.light));
                    hollow.push(self.arm(side, inner, self.light));
                }
                _ => {}
            }
        }
        region(&ink, &hollow)
    }

    /// Each dash in the middle of its part of the cell, so a row of cells keeps its beat.
    fn dashes(&self, letter: char) -> Vec<Rect> {
        let [l, _, u, _] = arms(letter);
        let count = match letter {
            '\u{2504}'..='\u{2507}' => 3,
            '\u{2508}'..='\u{250b}' => 4,
            _ => 2,
        };
        let lying = l != b'.';
        let thick = if [l, u].contains(&b'H') { self.heavy } else { self.light };
        let (from, long) = if lying { (self.x, self.w) } else { (self.y, self.h) };
        let part = long / count as f32;
        let dash = |i| {
            let a = from + (i as f32 + 0.25) * part;
            let b = a + part / 2.0;
            if lying { self.lying(a, b, self.mid[1], thick) } else { self.standing(a, b, self.mid[0], thick) }
        };
        (0..count).map(dash).collect()
    }

    fn diagonal(&self, mut shape: Shape, letter: char, ink: Rgba) -> Shape {
        let (x, y, right, low) = (self.x, self.y, self.x + self.w, self.y + self.h);
        if letter != '\u{2572}' {
            shape = shape.stroke([[right, y], [x, low]], self.light, ink);
        }
        if letter != '\u{2571}' {
            shape = shape.stroke([[x, y], [right, low]], self.light, ink);
        }
        shape
    }

    /// A corner that is a quarter of a circle, and straight on to both edges.
    fn arc(&self, shape: Shape, letter: char, ink: Rgba) -> Shape {
        let [_, r, _, d] = arms(letter);
        let (sx, sy) = (if r == b'.' { -1.0 } else { 1.0 }, if d == b'.' { -1.0 } else { 1.0 });
        let edge = [if sx > 0.0 { self.x + self.w } else { self.x }, if sy > 0.0 { self.y + self.h } else { self.y }];
        // Where the lines of the neighbours really are.
        let up = self.standing(self.y, edge[1], self.mid[0], self.light);
        let flat = self.lying(self.x, edge[0], self.mid[1], self.light);
        let mid = [up[0] + self.light / 2.0, flat[1] + self.light / 2.0];
        let round = (edge[0] - mid[0]).abs().min((edge[1] - mid[1]).abs());
        let centre = [mid[0] + sx * round, mid[1] + sy * round];
        let mut line = vec![[mid[0], edge[1]]];
        line.extend((0..=8).map(|i| {
            let (sin, cos) = (FRAC_PI_2 * i as f32 / 8.0).sin_cos();
            [centre[0] - sx * round * cos, centre[1] - sy * round * sin]
        }));
        line.push([edge[0], mid[1]]);
        shape.stroke(line, self.light, ink)
    }

    /// A part of the cell, from and to in shares of it, on whole pixels.
    fn part(&self, [a, b, c, d]: Rect) -> Rect {
        let (x, y) = (self.snap(self.x + self.w * a), self.snap(self.y + self.h * b));
        [x, y, self.snap(self.x + self.w * c) - x, self.snap(self.y + self.h * d) - y]
    }

    fn blocks(&self, letter: char) -> Vec<Rect> {
        /// Upper left 1, upper right 2, lower left 4, lower right 8.
        const QUARTERS: [u8; 10] = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14];
        let n = letter as u32;
        let eighth = |n: u32| n as f32 / 8.0;
        let part = match n {
            0x2580 => [0.0, 0.0, 1.0, 0.5],
            0x2581..=0x2588 => [0.0, 1.0 - eighth(n - 0x2580), 1.0, 1.0],
            0x2589..=0x258f => [0.0, 0.0, eighth(0x2590 - n), 1.0],
            0x2590 => [0.5, 0.0, 1.0, 1.0],
            0x2594 => [0.0, 0.0, 1.0, 0.125],
            0x2595 => [0.875, 0.0, 1.0, 1.0],
            _ => {
                let bits = QUARTERS[(n - 0x2596) as usize];
                let quarter = |i: u8| {
                    let (x, y) = (f32::from(i % 2) / 2.0, f32::from(i / 2) / 2.0);
                    self.part([x, y, x + 0.5, y + 0.5])
                };
                return (0..4).filter(|i| bits & 1 << i != 0).map(quarter).collect();
            }
        };
        let [x, y, w, h] = self.part(part);
        let least = 1.0 / self.scale;
        vec![[x, y, w.max(least), h.max(least)]]
    }

    fn braille(&self, shape: Shape, letter: char, ink: Rgba) -> Shape {
        /// The bit of each dot, row by row.
        const DOTS: [[u8; 2]; 4] = [[0, 3], [1, 4], [2, 5], [6, 7]];
        let bits = letter as u32 - 0x2800;
        let size = self.snap(self.w / 4.0).max(1.0 / self.scale);
        let mut shape = shape;
        for (row, dots) in DOTS.iter().enumerate() {
            for (col, bit) in dots.iter().enumerate() {
                if bits & 1 << bit != 0 {
                    let x = self.snap(self.x + self.w * (0.25 + 0.5 * col as f32) - size / 2.0);
                    let y = self.snap(self.y + self.h * (0.125 + 0.25 * row as f32) - size / 2.0);
                    shape = shape.rounded_rect([x, y, size, size], size / 2.0, ink);
                }
            }
        }
        shape
    }

    /// The parts of a prompt: arrows and half circles, filled or as a line.
    fn arrow(&self, shape: Shape, letter: char, ink: Rgba) -> Shape {
        let n = letter as u32 - 0xe0b0;
        let (left, round, line) = (n & 2 != 0, n >= 4, n & 1 != 0);
        let (base, tip) = if left { (self.x + self.w, self.x) } else { (self.x, self.x + self.w) };
        let (top, low) = (self.y, self.y + self.h);
        let edge: Vec<[f32; 2]> = if round {
            let point = |i| {
                let (sin, cos) = (FRAC_PI_2 * (i as f32 / 8.0 - 1.0)).sin_cos();
                [base + (tip - base) * cos, self.y + self.h / 2.0 * (1.0 + sin)]
            };
            (0..=16).map(point).collect()
        } else {
            vec![[base, top], [tip, self.y + self.h / 2.0], [base, low]]
        };
        if line { shape.stroke(edge, self.light, ink) } else { shape.fill(edge, ink) }
    }
}

/// `ink` without `hollow` as parts that do not touch twice: cut into stripes at every edge.
fn region(ink: &[Rect], hollow: &[Rect]) -> Vec<Rect> {
    let mut edges: Vec<f32> = ink.iter().chain(hollow).flat_map(|r| [r[1], r[1] + r[3]]).collect();
    edges.sort_by(f32::total_cmp);
    edges.dedup();
    let spans = |all: &[Rect], a: f32, b: f32| {
        let inside = all.iter().filter(|r| r[2] > 0.0 && r[1] <= a && r[1] + r[3] >= b);
        let mut spans: Vec<[f32; 2]> = inside.map(|r| [r[0], r[0] + r[2]]).collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut merged: Vec<[f32; 2]> = vec![];
        for [a, b] in spans {
            match merged.last_mut() {
                Some(last) if a <= last[1] => last[1] = last[1].max(b),
                _ => merged.push([a, b]),
            }
        }
        merged
    };
    let mut out: Vec<Rect> = vec![];
    for (a, b) in edges.iter().copied().zip(edges.iter().copied().skip(1)) {
        let cuts = spans(hollow, a, b);
        for [mut from, to] in spans(ink, a, b) {
            for [cut, on] in &cuts {
                if *on <= from || *cut >= to {
                    continue;
                }
                if *cut > from {
                    out.push([from, a, cut - from, b - a]);
                }
                from = *on;
            }
            if from < to {
                out.push([from, a, to - from, b - a]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: f32, w: f32, h: f32) -> Cell {
        Cell::new(x, 0.0, w, h, 1.0)
    }

    fn hits(all: &[Rect], x: f32, y: f32) -> usize {
        let (x, y) = (x + 0.5, y + 0.5);
        all.iter().filter(|r| r[0] <= x && x < r[0] + r[2] && r[1] <= y && y < r[1] + r[3]).count()
    }

    #[test]
    fn a_row_of_lines_has_no_gap_and_no_overlap() {
        for letter in ['─', '━', '═'] {
            for w in [7.8, 8.0, 9.75] {
                let (one, two) = (cell(0.0, w, 22.0).lines(arms(letter)), cell(w, w, 22.0).lines(arms(letter)));
                let right = one.iter().map(|r| r[0] + r[2]).fold(f32::MIN, f32::max);
                let left = two.iter().map(|r| r[0]).fold(f32::MAX, f32::min);
                assert_eq!(right, left, "{letter} at {w}");
            }
        }
    }

    #[test]
    fn joints_are_inked_once_and_closed() {
        let cell = cell(0.0, 16.0, 32.0);
        for letter in ('\u{2500}'..='\u{257f}').filter(|c| !matches!(c, '\u{256d}'..='\u{2573}')) {
            let all = cell.lines(arms(letter));
            assert!(!all.is_empty(), "{letter} has no lines");
            for (x, y) in (0..32).flat_map(|y| (0..16).map(move |x| (x as f32, y as f32))) {
                assert!(hits(&all, x, y) <= 1, "{letter} twice at {x} {y}");
            }
        }
        let row = |letter, y| (0..16).map(|x| hits(&cell.lines(arms(letter)), x as f32, y)).collect::<Vec<_>>();
        let whole = |s: &str| s.bytes().map(|b| usize::from(b == b'#')).collect::<Vec<_>>();
        assert_eq!(row('╦', 13.0), whole("################"));
        assert_eq!(row('╦', 17.0), whole("#######..#######"));
        assert_eq!(row('╔', 17.0), whole(".....##..#######"));
        assert_eq!(row('╬', 15.0), whole("................"));
    }

    #[test]
    fn blocks_fill_their_part_to_the_edge() {
        let cell = cell(7.8, 7.8, 22.0);
        assert_eq!(cell.blocks('█'), [[8.0, 0.0, 8.0, 22.0]]);
        assert_eq!(cell.blocks('▄'), [[8.0, 11.0, 8.0, 11.0]]);
        assert_eq!(cell.blocks('▀'), [[8.0, 0.0, 8.0, 11.0]]);
        assert_eq!(cell.blocks('▟').len(), 3);
    }
}
