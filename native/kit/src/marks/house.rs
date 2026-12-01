//! The house Pilot family (owner, Nov 29 2026 13:59: "our pilots just don't look crisp ... something more consistent
//! and high quality"; 14:09: "our pilot icons were really abstract ... we had to size them down and it looked really
//! weird"). Every Pilot of the cast is one flat continuous-corner tile, told apart by its eyes and its colour. The tile
//! and the resting eyes are laid out in whole pixels at the size they draw, so the straight sides and the eye edges fall
//! on the pixel grid at @1x and @2x.

use super::body::P;

/// The tile's superellipse exponent: a continuous corner, no visible join where a side turns into the curve.
pub const EXPONENT: f32 = 4.0;
/// Points on the tile outline.
const STEPS: usize = 128;
/// Under this many px an eye stays upright: a tilted eye of two or three pixels is a smudge.
pub const TILT_FROM_PX: f32 = 24.0;
/// The tilt of a [`Eye::Tilt`] pair, radians (the left eye leans one way, the right the other).
pub const TILT: f32 = 0.3;

/// The form of an eye at rest. The states still shape every eye their own way (dashes, rounds, slits, arcs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eye {
    Pill,
    Dot,
    Tilt,
}

/// One Pilot's face and colour: its eye form, the distance between its eye centres and its eye size (shares of the
/// tile), and its flat colour on a light and on a dark ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub eye: Eye,
    pub spacing: f32,
    pub scale: f32,
    pub light: u32,
    pub dark: u32,
}

const fn f(eye: Eye, spacing: f32, scale: f32, light: u32, dark: u32) -> Face {
    Face { eye, spacing, scale, light, dark }
}

use Eye::{Dot, Pill, Tilt};

/// The cast by body id (the ids stored marks carry, so a Pilot hired before keeps its place): every face differs in its
/// eyes (two upright pills never stand close: that is a pause sign), and every colour stands 3:1 or more off white and the light greys, and off the dark grounds.
pub const FACES: [(&str, Face); 18] = [
    ("nova", f(Pill, 0.36, 1.0, 0x127eee, 0x7cc4ff)),
    ("briefcase", f(Pill, 0.42, 1.0, 0x6e6e6e, 0x8e8e93)),
    ("magnifier", f(Dot, 0.36, 1.0, 0x0b9488, 0x12a594)),
    ("clipboard", f(Tilt, 0.36, 1.0, 0xa3824a, 0xe4d5b0)),
    ("paint-brush", f(Dot, 0.42, 0.85, 0xd16100, 0xff7a1a)),
    ("book", f(Pill, 0.42, 0.85, 0xa8693f, 0xa8693f)),
    ("rocket", f(Tilt, 0.42, 1.0, 0xf2452e, 0xf2452e)),
    ("stamp", f(Dot, 0.30, 1.15, 0x141414, 0xd1d1d6)),
    ("shield", f(Pill, 0.36, 1.15, 0x27408f, 0x6f86d9)),
    ("receipt", f(Tilt, 0.30, 0.85, 0x7c7c80, 0xf4f4f4)),
    ("chat", f(Dot, 0.30, 1.0, 0x079343, 0x1fb85c)),
    ("ghost", f(Tilt, 0.36, 1.15, 0x48484a, 0xc7c7cc)),
    ("lightbulb", f(Pill, 0.42, 1.15, 0xa16207, 0xfacc15)),
    ("mug", f(Dot, 0.36, 1.15, 0xa8693f, 0xa8693f)),
    ("controller", f(Tilt, 0.42, 0.85, 0x6d28d9, 0xa78bfa)),
    ("camera", f(Pill, 0.36, 0.85, 0x2a2a2e, 0xaeaeb2)),
    ("cloud", f(Dot, 0.42, 1.0, 0x0090a8, 0x0eb1cd)),
    ("star", f(Tilt, 0.30, 1.0, 0xb37903, 0xd28f09)),
];

/// The face of a cast body, `None` for any other body (a vendored gallery shape or an imported definition).
pub fn face(id: &str) -> Option<Face> {
    FACES.iter().find(|(k, _)| *k == id).map(|(_, f)| *f)
}

/// The tile's inset from a `size` px frame, whole pixels: it reads at a person's disc beside it.
pub fn margin(size: f32) -> f32 {
    (size / 16.0).round().max(1.0)
}

/// The tile outline in a `size` px frame: a superellipse from [`margin`] to `size - margin` on both axes.
pub fn tile(size: f32) -> Vec<P> {
    let (m, c) = (margin(size), size / 2.0);
    let half = c - m;
    let e = 2.0 / EXPONENT;
    (0..STEPS)
        .map(|i| (std::f32::consts::TAU * i as f32 / STEPS as f32).sin_cos())
        .map(|(s, co)| (c + half * co.signum() * co.abs().powf(e), c + half * s.signum() * s.abs().powf(e)))
        .collect()
}

/// The resting eyes in a `size` px frame: the two centres and the eye's width and height, every edge on a whole pixel.
/// `pill` is the state eyes' base (the states stretch it); `rest` is the face's own form.
pub struct Eyes {
    pub centres: [P; 2],
    pub pill: P,
    pub rest: P,
    pub tilt: f32,
}

pub fn eyes(face: &Face, size: f32) -> Eyes {
    let t = size - 2.0 * margin(size);
    let w = (t * 0.14 * face.scale).round().max(2.0);
    // The states stretch the engine's 4:11 pill (searching rounds it, working flattens it to a dash); at rest the face
    // keeps its own shorter pill, on whole pixels.
    let pill = (w, w * super::body::EYE_H / super::body::EYE_W);
    let rest = match face.eye {
        Pill | Tilt => (w, (w * 1.8).round()),
        Dot => {
            let d = (w * 1.4).round().max(3.0);
            (d, d)
        }
    };
    // Never closer than an eye's width of clear space, so a small pair stays two eyes.
    let gap = (t * face.spacing).round().max(2.0 * rest.0);
    // Left edges and tops on whole pixels; the right eye mirrors the left about the frame's centre.
    let left = (size / 2.0 - gap / 2.0 - rest.0 / 2.0).round();
    let top = (size / 2.0 - t * 0.06 - rest.1 / 2.0).round();
    let right = size - left - rest.0;
    let cy = top + rest.1 / 2.0;
    let tilt = if face.eye == Tilt && size >= TILT_FROM_PX { TILT } else { 0.0 };
    Eyes { centres: [(left + rest.0 / 2.0, cy), (right + rest.0 / 2.0, cy)], pill, rest, tilt }
}
