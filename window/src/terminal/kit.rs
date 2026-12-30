//! A key as a shell needs it, and drawings that lie over a row.

use stencil_math::Affine2;
use stencil_ui::color::Rgba;
use stencil_ui::gfx::{FillRule, LineJoin, Paint, PathBuilder, Radii, Rect, Scene, StrokeStyle, Vec2};
use stencil_ui::{Code, Key, KeyPress, Modifiers};

const MAC: bool = cfg!(target_os = "macos");

/// `cmd` is the key for commands: Command on a Mac, elsewhere Ctrl, which is `ctrl` then too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
    pub logo: bool,
}

impl Mods {
    pub const NONE: Self = Self { shift: false, ctrl: false, alt: false, cmd: false, logo: false };
    pub const ALT: Self = Self { alt: true, ..Self::NONE };
    #[cfg(test)]
    pub const CTRL: Self = Self { ctrl: true, ..Self::NONE };
    #[cfg(test)]
    pub const SHIFT: Self = Self { shift: true, ..Self::NONE };
}

impl From<Modifiers> for Mods {
    fn from(m: Modifiers) -> Self {
        let (ctrl, logo) = if MAC { (m.secondary, false) } else { (m.primary, m.secondary) };
        Self { shift: m.shift, ctrl, alt: m.alt, cmd: m.primary, logo }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
    /// The letter on it without anything held.
    pub base: Option<char>,
}

impl KeyEvent {
    pub fn new(key: Key, mods: Mods, base: Option<char>) -> Self {
        Self { key, mods, base }
    }

    /// Nothing for a key that only changes others.
    pub fn of(press: &KeyPress) -> Option<Self> {
        let mods = Mods::from(press.mods);
        let on = press.us_char().or(press.physical.unshifted);
        let base = match press.key {
            Key::Other(code) if code != Code::Insert => return None,
            // The left Option is Alt for the shell. What the right one writes comes as text.
            Key::Char(_) if MAC && mods.alt => None,
            Key::Char(c) => on.or_else(|| c.to_lowercase().next()),
            Key::Space => Some(' '),
            _ => on,
        };
        Some(Self { key: press.key, mods, base })
    }

    /// What it writes. With the key for commands that is the letter on it.
    pub fn letter(&self) -> Option<char> {
        match self.key {
            Key::Char(c) => Some(self.base.filter(|_| self.mods.cmd).unwrap_or(c)),
            Key::Space => Some(' '),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
enum Part {
    Rect([f32; 4], f32, Rgba),
    Line(Vec<[f32; 2]>, f32, Rgba),
    Area(Vec<[f32; 2]>, Rgba),
}

/// What is drawn over a row instead of taken from a font. Its places count from the row's corner.
#[derive(Clone, Debug, Default)]
pub struct Shape(Vec<Part>);

impl Shape {
    pub fn rect(self, rect: [f32; 4], ink: Rgba) -> Self {
        self.rounded_rect(rect, 0.0, ink)
    }

    pub fn rounded_rect(self, rect: [f32; 4], round: f32, ink: Rgba) -> Self {
        self.with(Part::Rect(rect, round, ink))
    }

    pub fn stroke(self, line: impl Into<Vec<[f32; 2]>>, wide: f32, ink: Rgba) -> Self {
        self.with(Part::Line(line.into(), wide, ink))
    }

    pub fn fill(self, edge: Vec<[f32; 2]>, ink: Rgba) -> Self {
        self.with(Part::Area(edge, ink))
    }

    fn with(mut self, part: Part) -> Self {
        self.0.push(part);
        self
    }

    pub fn draw(&self, scene: &mut Scene, x: f32, y: f32) {
        let path = |points: &[[f32; 2]], closed| {
            let points: Vec<Vec2> = points.iter().map(|p| Vec2::new(p[0] + x, p[1] + y)).collect();
            let mut path = PathBuilder::with_capacity(points.len());
            path.push_polyline(&points, closed);
            path.finish()
        };
        for part in &self.0 {
            match part {
                Part::Rect([a, b, w, h], round, ink) => {
                    let round = if *round > 0.0 { Radii::all(*round) } else { Radii::ZERO };
                    scene.fill(Rect::new(a + x, b + y, *w, *h), round, &Paint::Solid(*ink));
                }
                Part::Line(points, wide, ink) => {
                    let look = StrokeStyle { width: *wide, join: LineJoin::Round, ..StrokeStyle::default() };
                    if let Some(path) = path(points, false) {
                        scene.stroke_path(&path, &look, Affine2::IDENTITY, &Paint::Solid(*ink));
                    }
                }
                Part::Area(points, ink) => {
                    if let Some(path) = path(points, true) {
                        scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, &Paint::Solid(*ink));
                    }
                }
            }
        }
    }
}
