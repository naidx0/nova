//! The vibrant palette shared by pilots, people and workspaces (owner, Nov 6: "our colours seem a little dead,
//! monotone").
//!
//! The ink default plus nine saturated hues picked in oklch at chroma 0.17 to 0.2 where sRGB allows (amber, green,
//! teal and cyan reach less) and lightness 0.55 to 0.62 on light, 0.65 to 0.72 on dark. Each swatch carries three values:
//! - `ink_light`: a mark on a light surface (at least 3:1 against white and the card grey),
//! - `ink_dark`: a mark on a dark surface (at least 3:1 against `#1c1c1e` and `#262629`),
//! - `fill`: an avatar disc or workspace tile behind white initials or a white mark (at least 4.5:1).
//!
//! Colour is never the only cue: two pilots in one workspace also differ in shape (see
//! [`super::spec::distance`]), so the marks stay apart for colour-blind people and in greyscale.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub name: &'static str,
    pub ink_light: u32,
    pub ink_dark: u32,
    pub fill: u32,
}

impl Swatch {
    /// The ink a mark in this colour draws in `mode` (what `icons::spec_ink` returns as a colour).
    pub fn ink(self, mode: crate::theme::Mode) -> u32 {
        match mode {
            crate::theme::Mode::Dark => self.ink_dark,
            _ => self.ink_light,
        }
    }
}

pub const PALETTE: [Swatch; 10] = [
    Swatch { name: "ink", ink_light: 0x86868b, ink_dark: 0x86868b, fill: 0x2a2a2e },
    Swatch { name: "green", ink_light: 0x079343, ink_dark: 0x28bc5e, fill: 0x02853c },
    Swatch { name: "violet", ink_light: 0x886bee, ink_dark: 0x9f89fe, fill: 0x7758da },
    Swatch { name: "orange", ink_light: 0xd16100, ink_dark: 0xf37513, fill: 0xb65400 },
    Swatch { name: "blue", ink_light: 0x127eee, ink_dark: 0x54a0fe, fill: 0x0172dc },
    Swatch { name: "teal", ink_light: 0x0b9488, ink_dark: 0x0cb6a8, fill: 0x068076 },
    Swatch { name: "magenta", ink_light: 0xc74fb3, ink_dark: 0xe06dca, fill: 0xb33ca0 },
    Swatch { name: "amber", ink_light: 0xb37903, ink_dark: 0xd28f09, fill: 0x9c6900 },
    Swatch { name: "red", ink_light: 0xe24947, ink_dark: 0xfa6863, fill: 0xcc3336 },
    Swatch { name: "cyan", ink_light: 0x0090a8, ink_dark: 0x0eb1cd, fill: 0x058298 },
];

/// The saturated row (owner, Nov 6 02:03Z: "more vibrant colours" for the New Pilot flow): the same three values per
/// swatch under the same contrast and eye rules, at full chroma. A Pilot's colour picker offers it; names, people and
/// workspaces keep the muted row. Its indices follow the muted row's ([`VIVID_AT`] onward), so a stored colour index
/// says which row it is in.
pub const VIVID: [Swatch; 10] = [
    Swatch { name: "vivid-emerald", ink_light: 0x047857, ink_dark: 0x34d399, fill: 0x047857 },
    Swatch { name: "vivid-violet", ink_light: 0x6d28d9, ink_dark: 0xa78bfa, fill: 0x6d28d9 },
    Swatch { name: "vivid-coral", ink_light: 0xc2410c, ink_dark: 0xfb923c, fill: 0xc2410c },
    Swatch { name: "vivid-teal", ink_light: 0x0f766e, ink_dark: 0x2dd4bf, fill: 0x0f766e },
    Swatch { name: "vivid-amber", ink_light: 0xa16207, ink_dark: 0xfacc15, fill: 0x92400e },
    Swatch { name: "vivid-pink", ink_light: 0xbe185d, ink_dark: 0xf472b6, fill: 0xbe185d },
    Swatch { name: "vivid-purple", ink_light: 0x9333ea, ink_dark: 0xc084fc, fill: 0x7e22ce },
    Swatch { name: "vivid-lime", ink_light: 0x4d7c0f, ink_dark: 0xa3e635, fill: 0x3f6212 },
    Swatch { name: "vivid-cyan", ink_light: 0x0e7490, ink_dark: 0x22d3ee, fill: 0x0e7490 },
    Swatch { name: "vivid-fuchsia", ink_light: 0xa21caf, ink_dark: 0xe879f9, fill: 0xa21caf },
];

/// The bright row, the colours a Pilot's shape wears: one clear, bright value in both themes (the same fill on a light
/// ground and a dark one), with the shape's dark eyes ([`shape_eye`]) 3:1 or more on every one; `fill` is the deep shade
/// of the hue, for a disc behind white initials. Its indices follow the saturated row's ([`BRIGHT_AT`] onward).
pub const BRIGHT: [Swatch; 12] = [
    Swatch { name: "bright-orange", ink_light: 0xfb923c, ink_dark: 0xfb923c, fill: 0xc2410c },
    Swatch { name: "bright-peach", ink_light: 0xfdba74, ink_dark: 0xfdba74, fill: 0x9a3412 },
    Swatch { name: "bright-yellow", ink_light: 0xfacc15, ink_dark: 0xfacc15, fill: 0xa16207 },
    Swatch { name: "bright-lime", ink_light: 0xa3e635, ink_dark: 0xa3e635, fill: 0x4d7c0f },
    Swatch { name: "bright-green", ink_light: 0x4ade80, ink_dark: 0x4ade80, fill: 0x15803d },
    Swatch { name: "bright-mint", ink_light: 0x6ee7b7, ink_dark: 0x6ee7b7, fill: 0x047857 },
    Swatch { name: "bright-cyan", ink_light: 0x67e8f9, ink_dark: 0x67e8f9, fill: 0x0e7490 },
    Swatch { name: "bright-sky", ink_light: 0x38bdf8, ink_dark: 0x38bdf8, fill: 0x0369a1 },
    Swatch { name: "bright-indigo", ink_light: 0x818cf8, ink_dark: 0x818cf8, fill: 0x4338ca },
    Swatch { name: "bright-lavender", ink_light: 0xc4b5fd, ink_dark: 0xc4b5fd, fill: 0x6d28d9 },
    Swatch { name: "bright-fuchsia", ink_light: 0xe879f9, ink_dark: 0xe879f9, fill: 0xa21caf },
    Swatch { name: "bright-pink", ink_light: 0xf472b6, ink_dark: 0xf472b6, fill: 0xbe185d },
];

/// The first colour index of the saturated row.
pub const VIVID_AT: usize = PALETTE.len();
/// The first colour index of the bright row.
pub const BRIGHT_AT: usize = VIVID_AT + VIVID.len();
/// Every colour index a mark can carry: the muted row, the saturated one, then the bright one.
pub const ALL: usize = BRIGHT_AT + BRIGHT.len();

pub const GRAPHITE: usize = 0;
pub const GREEN: usize = 1;
pub const VIOLET: usize = 2;
pub const ORANGE: usize = 3;

/// Surfaces the inks are checked against (TOKENS 1.1: bg and card; the light card is the white ground).
pub const LIGHT_SURFACES: [u32; 1] = [0xffffff];
pub const DARK_SURFACES: [u32; 2] = [0x1c1c1e, 0x262629];

pub fn swatch(i: usize) -> Swatch {
    let i = i % ALL;
    if i >= BRIGHT_AT {
        BRIGHT[i - BRIGHT_AT]
    } else if i >= VIVID_AT {
        VIVID[i - VIVID_AT]
    } else {
        PALETTE[i]
    }
}

/// Every swatch, the muted row, the saturated one, then the bright one (index = colour index).
pub fn all() -> impl Iterator<Item = Swatch> {
    PALETTE.into_iter().chain(VIVID).chain(BRIGHT)
}

/// The eight swatches a Pilot mark may use; MARKS.md forbids blue (primary) and red (errors).
pub const PILOT_SWATCHES: [Swatch; 8] = [
    PALETTE[0], // ink
    PALETTE[1], // green
    PALETTE[2], // violet
    PALETTE[3], // orange
    PALETTE[5], // teal
    PALETTE[6], // magenta
    PALETTE[7], // amber
    PALETTE[9], // cyan
];

pub fn pilot_swatches() -> &'static [Swatch; 8] {
    &PILOT_SWATCHES
}

pub fn hex(v: u32) -> String {
    format!("#{v:06x}")
}

/// WCAG relative luminance of a 0xRRGGBB colour.
pub fn luminance(v: u32) -> f32 {
    let ch = |s: u32| {
        let c = ((v >> s) & 0xff) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
}

/// WCAG contrast ratio of two colours.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let m = |s: u32| {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        (x + (y - x) * t).round().clamp(0.0, 255.0) as u32
    };
    (m(16) << 16) | (m(8) << 8) | m(0)
}

/// `v` mixed toward white (t > 0) or black (t < 0) by |t|, for the tile's top-to-bottom sheen.
pub fn shade(v: u32, t: f32) -> u32 {
    let mix = |s: u32| {
        let c = ((v >> s) & 0xff) as f32;
        let to = if t >= 0.0 { 255.0 } else { 0.0 };
        (c + (to - c) * t.abs()).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// The eye colour on `surface` for a mark in `ink`. Light surfaces get a soft tint of the ink, not
/// white holes (owner, Nov 5: "white eyes in light mode look off"); dark ones keep the surface,
/// which reads as dark pupils.
pub const EYE_TINT: f32 = 0.62;
pub fn eye(ink: u32, surface: u32) -> u32 {
    if luminance(surface) < 0.4 {
        return surface;
    }
    let mix = |s: u32| {
        let (a, b) = (((ink >> s) & 0xff) as f32, ((surface >> s) & 0xff) as f32);
        (a + (b - a) * EYE_TINT).round() as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// The dark eyes a Pilot's shape wears on a light surface: the dark theme's ground.
pub const SHAPE_EYE: u32 = 0x1c1c1e;

/// The eyes on a bright shape: dark in both themes, the surface itself on a dark one (as a cut-out shows it) and
/// [`SHAPE_EYE`] on a light one, so they hold 3:1 on every bright fill.
pub fn shape_eye(surface: u32) -> u32 {
    if luminance(surface) < 0.4 { surface } else { SHAPE_EYE }
}

/// The colours a Pilot shape in `ink` paints on `surface` besides its fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapePaint {
    /// The eyes ([`shape_eye`]).
    pub eye: u32,
    /// The badge's disc: the surface itself, so the badge reads as cut out of the ground.
    pub ground: u32,
    /// The badge's marks: the ink on a dark surface, the dark eye colour on a light one, where a bright ink would fade
    /// into the white disc.
    pub mark: u32,
}

pub fn shape_paint(ink: u32, surface: u32) -> ShapePaint {
    let eye = shape_eye(surface);
    ShapePaint { eye, ground: surface, mark: if eye == surface { ink } else { eye } }
}

/// A stable 64-bit hash of a string (FNV-1a), for colours and marks derived from names and ids.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The Lead's clean stencil (owner, Nov 6: "the white guy with the black eyes, or the black guy that looks
/// different on different modes"): a solid face with contrasting eyes, flat and crisp. On a light surface the face is
/// near black with white eyes; on a dark one it is near white with dark eyes. Returns `(face, eyes)`.
pub fn stencil(dark_theme: bool) -> (u32, u32) {
    if dark_theme {
        (0xf5f5f7, 0x111114)
    } else {
        (0x111114, 0xffffff)
    }
}
