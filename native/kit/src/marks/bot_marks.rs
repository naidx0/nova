//! The nine Pilot bot marks (the owner dropped the visor pill on Nov 13 2026) of `lanes/design/bots/` index.html, rest pose; open-bot-avatar grammar (MIT, Dominik Scholz; notice `assets/marks/bodies/LICENSE`).
//! `bot()` takes the [`BotPose`] the rig produces (see `bot_motion.rs`): the pose moves the visor,
//! wigs, squints and blinks each design's feature, and lifts, rolls and squashes the whole mark
//! about its `base` pivot — the same transform list index.html wraps the mark in.

use std::f32::consts::TAU;

use super::bot_motion::{BotPose, EyeShape};
use super::geom::{p, Capsule, P};
use super::palette::{hex, mix, Swatch};
use super::svg::num;
use crate::theme::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotDesign {
    Antenna,
    Block,
    Bat,
    Mushroom,
    Acorn,
    Bell,
    Owl,
    Fox,
    Onigiri,
}

impl BotDesign {
    const TABLE: [(BotDesign, &str, &str); 9] = [
        (BotDesign::Antenna, "antenna", "orange"),
        (BotDesign::Block, "block", "green"),
        (BotDesign::Bat, "bat", "violet"),
        (BotDesign::Mushroom, "mushroom", "magenta"),
        (BotDesign::Acorn, "acorn", "amber"),
        (BotDesign::Bell, "bell", "ink"),
        (BotDesign::Owl, "owl", "teal"),
        (BotDesign::Fox, "fox", "orange"),
        (BotDesign::Onigiri, "onigiri", "violet"),
    ];
    pub const ALL: [BotDesign; 9] = [
        BotDesign::Antenna,
        BotDesign::Block,
        BotDesign::Bat,
        BotDesign::Mushroom,
        BotDesign::Acorn,
        BotDesign::Bell,
        BotDesign::Owl,
        BotDesign::Fox,
        BotDesign::Onigiri,
    ];
    fn ix(self) -> usize {
        Self::ALL.iter().position(|d| *d == self).unwrap()
    }
    /// Its place in the roster (`ALL`), 0 to 8.
    pub fn index(self) -> usize {
        self.ix()
    }
    pub fn id(self) -> &'static str {
        Self::TABLE[self.ix()].1
    }
    pub fn swatch(self) -> Swatch {
        super::palette::pilot_swatches()
            .iter()
            .copied()
            .find(|s| s.name == Self::TABLE[self.ix()].2)
            .unwrap()
    }
}

/// One drawn element; a `Fill`'s `join` is a same-colour round-join stroke on sharp corners.
pub enum BotEl {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: u32,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        fill: u32,
    },
    Fill {
        d: &'static str,
        fill: u32,
        join: Option<f32>,
    },
    Line {
        d: &'static str,
        w: f32,
        stroke: u32,
    },
    Group {
        deg: f32,
        cx: f32,
        cy: f32,
        els: Vec<BotEl>,
    },
}

/// One eye of the pair: the open pill, Waiting's round eye squashing on a blink, or Happy's arc
/// (a quadratic stroke, `w` wide).
pub enum BotEye {
    Pill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: u32,
    },
    Round {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        fill: u32,
    },
    Happy {
        from: P,
        ctrl: P,
        to: P,
        w: f32,
        fill: u32,
    },
}

impl BotEye {
    pub fn fill(&self) -> u32 {
        match self {
            BotEye::Pill { fill, .. } | BotEye::Round { fill, .. } | BotEye::Happy { fill, .. } => {
                *fill
            }
        }
    }
    /// The ink's bounding box (x, y, w, h).
    pub fn extent(&self) -> (f32, f32, f32, f32) {
        let (mut lx, mut ly, mut hx, mut hy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in self.ink() {
            (lx, ly, hx, hy) = (lx.min(q.x), ly.min(q.y), hx.max(q.x), hy.max(q.y));
        }
        (lx, ly, hx - lx, hy - ly)
    }
    /// Ink surface samples (rounded ends and the arc's stroke included), for the containment test.
    pub(crate) fn ink(&self) -> Vec<P> {
        match self {
            BotEye::Pill { x, y, w, h, rx, .. } => rrect_poly(*x, *y, *w, *h, *rx),
            BotEye::Round { cx, cy, rx, ry, .. } => ellipse_poly(*cx, *cy, *rx, *ry),
            BotEye::Happy {
                from, ctrl, to, w, ..
            } => {
                let spine = quad_poly(*from, *ctrl, *to, 12);
                let half = *w / 2.0;
                let mut out = Vec::new();
                for side in [1.0f32, -1.0] {
                    for i in 0..spine.len() {
                        let a = spine[i.saturating_sub(1)];
                        let b = spine[(i + 1).min(spine.len() - 1)];
                        let d = b.sub(a);
                        let l = d.len().max(1e-6);
                        out.push(spine[i].add(p(-d.y / l * half * side, d.x / l * half * side)));
                    }
                }
                out.extend(disc_poly(from.x, from.y, half));
                out.extend(disc_poly(to.x, to.y, half));
                out
            }
        }
    }
}

/// The whole-mark transform of a pose (index.html's outer `<g>`): squash about (50, `base`), then
/// roll, then lift — apply last, over every element and eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotXform {
    pub lift: f32,
    pub roll: f32,
    pub sx: f32,
    pub sy: f32,
    /// The pivot y each design pins the squash to (`D.base` in index.html).
    pub base: f32,
}

impl BotXform {
    /// A 100-box point under the transform.
    pub fn apply(&self, q: P) -> P {
        let q = p(
            50. + (q.x - 50.) * self.sx,
            self.base + (q.y - self.base) * self.sy,
        );
        let q = q.rotate(p(50., self.base), self.roll);
        p(q.x, q.y + self.lift)
    }
    /// True when the transform leaves the box alone (the rest pose).
    pub fn is_rest(&self) -> bool {
        self.lift == 0. && self.roll == 0. && self.sx == 1. && self.sy == 1.
    }
}

pub struct BotGeom {
    pub els: Vec<BotEl>,
    pub eye_host: usize,
    pub eyes: Vec<BotEye>,
    pub xform: BotXform,
}

const WHITE: u32 = 0xffffff;
const GROUND_DARK: u32 = 0x1c1c1e;

const BAT_WING: &str = "M33 40 C22 33 10 33 3 37 C6 45 6 53 5 61 Q16 57 27 66 Z";
const BAT_WING_R: &str = "M67 40 C78 33 90 33 97 37 C94 45 94 53 95 61 Q84 57 73 66 Z";
const BAT_BODY: &str = "M34 34 L31.5 16.5 L44 28 Q50 26 56 28 L68.5 16.5 L66 34 Q76 44 75 58 Q73 84 50 86 Q27 84 25 58 Q24 44 34 34Z";
const MUSH_STEM: &str = "M31 52 L69 52 C72 66 72 80 68 86 C64 90 36 90 32 86 C28 80 28 66 31 52Z";
const MUSH_CAP: &str =
    "M8 50 C8 26 28 12 50 12 C72 12 92 26 92 50 C92 56 88 58 82 58 L18 58 C12 58 8 56 8 50Z";
const ACORN_NUT: &str = "M22 44 L78 44 C78 66 66 84 50 92 C34 84 22 66 22 44Z";
const ACORN_CAP: &str =
    "M14 40 C14 26 30 19 50 19 C70 19 86 26 86 40 C86 45 82 47 77 47 L23 47 C18 47 14 45 14 40Z";
const BELL_BODY: &str = "M50 7 C54.5 7 57 10.5 55.5 14.4 C67 16.5 74 26 74 42 L76 63 C76.5 70 84 72 86 77 C87 80.5 85 82 81.5 82 L18.5 82 C15 82 13 80.5 14 77 C16 72 23.5 70 24 63 L26 42 C26 26 33 16.5 44.5 14.4 C43 10.5 45.5 7 50 7Z";
const OWL_TUFT_L: &str = "M22 36 L8 17 L36 27Z";
const OWL_TUFT_R: &str = "M78 36 L92 17 L64 27Z";
const OWL_BODY: &str =
    "M50 22 C74 22 88 36 88 56 C88 77 72 90 50 90 C28 90 12 77 12 56 C12 36 26 22 50 22Z";
const FOX_EAR_L: &str = "M17 33 L21 6 L44 28Z";
const FOX_EAR_R: &str = "M83 33 L79 6 L56 28Z";
const FOX_HEAD: &str = "M14 35 C14 30 18 27 23 27 L77 27 C82 27 86 30 86 35 C84 55 67 79 55 86 C51.5 88.5 48.5 88.5 45 86 C33 79 16 55 14 35Z";
const ONIGIRI_BODY: &str = "M50 11 C56 11 60 15 64 21 L89 69 C93 80 87 89 76 89 L24 89 C13 89 7 80 11 69 L36 21 C40 15 44 11 50 11Z";
const ANT_STALK: &str = "M56 38 L64 22";

#[derive(Clone, Copy)]
enum EyeKind {
    Normal,
    Owl,
}

struct Rig {
    ey: f32,
    sp: f32,
    es: f32,
    kind: EyeKind,
    h16: f32,
    h: f32,
    base: f32,
}

fn rig(d: BotDesign) -> Rig {
    use BotDesign::*;
    use EyeKind::Normal;
    match d {
        Antenna => Rig {
            ey: 62.,
            sp: 26.,
            es: 1.,
            kind: Normal,
            h16: 26.,
            h: 20.,
            base: 90.,
        },
        Block => Rig {
            ey: 54.,
            sp: 26.,
            es: 1.,
            kind: Normal,
            h16: 28.,
            h: 20.,
            base: 85.,
        },
        Bat => Rig {
            ey: 57.,
            sp: 22.,
            es: 1.,
            kind: Normal,
            h16: 24.,
            h: 18.,
            base: 86.,
        },
        Mushroom => Rig {
            ey: 72.,
            sp: 20.,
            es: 1.,
            kind: Normal,
            h16: 20.,
            h: 16.,
            base: 89.,
        },
        Acorn => Rig {
            ey: 60.,
            sp: 22.,
            es: 1.,
            kind: Normal,
            h16: 22.,
            h: 17.,
            base: 92.,
        },
        Bell => Rig {
            ey: 48.,
            sp: 20.,
            es: 1.,
            kind: Normal,
            h16: 24.,
            h: 18.,
            base: 88.,
        },
        Owl => Rig {
            ey: 54.,
            sp: 30.,
            es: 1.1,
            kind: EyeKind::Owl,
            h16: 26.,
            h: 20.,
            base: 90.,
        },
        Fox => Rig {
            ey: 46.,
            sp: 28.,
            es: 1.,
            kind: Normal,
            h16: 22.,
            h: 17.,
            base: 88.,
        },
        Onigiri => Rig {
            ey: 54.,
            sp: 22.,
            es: 1.,
            kind: Normal,
            h16: 22.,
            h: 17.,
            base: 89.,
        },
    }
}

fn eye_width(size: f32) -> f32 {
    if size <= 16. {
        10.5
    } else if size <= 28. {
        10.5 - 2.5 * (size - 16.) / 12.
    } else if size <= 56. {
        8. - 2. * (size - 28.) / 28.
    } else {
        6.
    }
}

fn spacing(r: &Rig, size: f32) -> f32 {
    r.sp * if size <= 16. { 1.1 } else { 1. } * r.es.sqrt()
}

fn eyes(r: &Rig, size: f32, dark: bool, ink: u32, pose: &BotPose) -> Vec<BotEye> {
    let w = eye_width(size) * r.es;
    let h = (w * 2.5).min(if size <= 16. { r.h16 } else { r.h });
    let sp = spacing(r, size);
    let fill = match (r.kind, dark) {
        (EyeKind::Normal, true) | (EyeKind::Owl, true) => GROUND_DARK,
        (EyeKind::Normal, false) => mix(ink, WHITE, 0.85),
        (EyeKind::Owl, false) => mix(ink, 0, 0.55),
    };
    let k = if size <= 16. { 0.7 } else { 1. };
    let (dx, dy) = (
        (pose.gx * 4.5 * k + pose.yaw * 16.) as f32,
        (pose.gy * 3.5 * k) as f32,
    );
    let (blink, lid) = (pose.blink as f32, pose.lid as f32);
    [-1.0f32, 1.]
        .iter()
        .map(|i| {
            let (ex, ey) = (50. + i * sp / 2. + dx, r.ey + dy);
            match pose.eye {
                // HAPPY_ARC: halfWidth 0.72, base 0.1, peak 0.42, stroke 0.6 (floored at 1.2 px)
                EyeShape::Happy => {
                    let (hw, base) = (w * 0.72, ey + h * 0.1);
                    BotEye::Happy {
                        from: p(ex - hw, base),
                        ctrl: p(ex, ey - h * 0.42),
                        to: p(ex + hw, base),
                        w: (w * 0.6).max(120. / size),
                        fill,
                    }
                }
                EyeShape::Round => {
                    let rx = (w * 0.8).min(h / 2.);
                    BotEye::Round {
                        cx: ex,
                        cy: ey,
                        rx,
                        ry: (rx * (1. - blink)).max(w * 0.28),
                        fill,
                    }
                }
                EyeShape::Pill => {
                    let sq = (if *i < 0. { pose.sq_l } else { pose.sq_r }) as f32;
                    let open = (h * (0.09f32).max((1. - blink) * (1. - sq * 0.4) * (1. - lid)))
                        .max(w * 0.55);
                    let yy = ey + (h - open) * 0.18;
                    BotEye::Pill {
                        x: ex - w / 2.,
                        y: yy - open / 2.,
                        w,
                        h: open,
                        rx: w.min(open) / 2.,
                        fill,
                    }
                }
            }
        })
        .collect()
}

fn rr(x: f32, y: f32, w: f32, h: f32, rx: f32, fill: u32) -> BotEl {
    BotEl::Rect {
        x,
        y,
        w,
        h,
        rx,
        fill,
    }
}
fn circ(cx: f32, cy: f32, r: f32, fill: u32) -> BotEl {
    BotEl::Circle { cx, cy, r, fill }
}
fn path(d: &'static str, fill: u32) -> BotEl {
    BotEl::Fill {
        d,
        fill,
        join: None,
    }
}
fn rpath(d: &'static str, fill: u32, join: f32) -> BotEl {
    BotEl::Fill {
        d,
        fill,
        join: Some(join),
    }
}
fn group(deg: f32, cx: f32, cy: f32, els: Vec<BotEl>) -> BotEl {
    BotEl::Group { deg, cx, cy, els }
}
fn line(d: &'static str, w: f32, stroke: u32) -> BotEl {
    BotEl::Line { d, w, stroke }
}

/// The mark's geometry in the 100 unit box, posed. `BotPose::REST` draws the rest pose (and keeps
/// the exported SVGs byte-identical); any other pose is the JS `draw(c, P)` plus the outer
/// transform in [`BotGeom::xform`].
pub fn bot(design: BotDesign, size: f32, dark: bool, swatch: Swatch, pose: BotPose) -> BotGeom {
    let size = size.max(1.);
    let small = size <= 16.;
    let ink = swatch.ink(if dark { Mode::Dark } else { Mode::Light });
    let min_w = 120. / size;
    let inset = if dark { GROUND_DARK } else { mix(ink, 0, 0.5) };
    let (wig, roll) = (pose.wig as f32, pose.roll as f32);
    use BotDesign::*;
    let (els, eye_host) = match design {
        Antenna => (
            vec![
                group(
                    wig * 1.6 - roll * 0.8,
                    56.,
                    38.,
                    vec![
                        line(ANT_STALK, min_w.max(5.), ink),
                        circ(66., 18., 7.5, ink),
                    ],
                ),
                rr(10., 36., 80., 54., 27., ink),
            ],
            1,
        ),
        Block => {
            let y = wig * 0.35;
            (
                vec![
                    rr(11., 47. + y, 11., 18., 4., ink),
                    rr(78., 47. - y, 11., 18., 4., ink),
                    rr(19., 27., 62., 58., 11., ink),
                ],
                2,
            )
        }
        Bat => {
            let a = wig * 1.5;
            (
                vec![
                    group(a, 29., 50., vec![rpath(BAT_WING, ink, 6.)]),
                    group(-a, 71., 50., vec![rpath(BAT_WING_R, ink, 6.)]),
                    rpath(BAT_BODY, ink, 8.),
                ],
                2,
            )
        }
        Mushroom => {
            let (r, sc) = (
                (60. / size).max(4.5),
                if dark {
                    mix(ink, GROUND_DARK, 0.55)
                } else {
                    mix(ink, WHITE, 0.6)
                },
            );
            (
                vec![
                    path(MUSH_STEM, ink),
                    group(
                        wig * 0.45,
                        50.,
                        58.,
                        vec![
                            path(MUSH_CAP, ink),
                            circ(30., 36., r + 1., sc),
                            circ(62., 24., r, sc),
                            circ(76., 43., r, sc),
                        ],
                    ),
                ],
                0,
            )
        }
        Acorn => (
            vec![
                group(wig * 1.4, 50., 22., vec![rr(45.5, 7., 9., 18., 4.5, ink)]),
                path(ACORN_NUT, ink),
                path(ACORN_CAP, ink),
            ],
            1,
        ),
        Bell => (
            vec![
                group(
                    wig * 1.8 - roll,
                    50.,
                    62.,
                    vec![circ(50., 87., min_w.max(6.5), ink)],
                ),
                path(BELL_BODY, ink),
            ],
            1,
        ),
        Owl => {
            let a = wig * 0.8;
            let (r, sp) = (if small { 17. } else { 15.5 }, spacing(&rig(Owl), size));
            let dc = if dark {
                mix(ink, GROUND_DARK, 0.45)
            } else {
                mix(ink, WHITE, 0.42)
            };
            (
                vec![
                    group(-a, 24., 32., vec![rpath(OWL_TUFT_L, ink, 9.)]),
                    group(a, 76., 32., vec![rpath(OWL_TUFT_R, ink, 9.)]),
                    path(OWL_BODY, ink),
                    circ(50. - sp / 2., 54., r, dc),
                    circ(50. + sp / 2., 54., r, dc),
                ],
                2,
            )
        }
        Fox => {
            let a = wig * 0.9;
            (
                vec![
                    group(-a, 28., 30., vec![rpath(FOX_EAR_L, ink, 8.)]),
                    group(a * 0.7, 72., 30., vec![rpath(FOX_EAR_R, ink, 8.)]),
                    path(FOX_HEAD, ink),
                ],
                2,
            )
        }
        Onigiri => (
            vec![path(ONIGIRI_BODY, ink), rr(32., 70., 36., 19., 3., inset)],
            0,
        ),
    };
    BotGeom {
        els,
        eye_host,
        eyes: eyes(&rig(design), size, dark, ink, &pose),
        xform: BotXform {
            lift: pose.lift as f32,
            roll: pose.roll as f32,
            sx: pose.sx as f32,
            sy: pose.sy as f32,
            base: rig(design).base,
        },
    }
}

// ---- the unit-box shapes flattened to polygons (the paint adapter and the hit tests) ----

/// A rounded rect as a polygon (8 samples per corner).
pub(crate) fn rrect_poly(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<P> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut out = Vec::with_capacity(32);
    for (cx, cy, a0) in [
        (x + w - r, y + r, -90.0f32),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 90.0),
        (x + r, y + r, 180.0),
    ] {
        for k in 0..8 {
            let a = (a0 + 90.0 * k as f32 / 8.0).to_radians();
            out.push(p(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    out
}

/// A disc as a 24-gon.
pub(crate) fn disc_poly(cx: f32, cy: f32, r: f32) -> Vec<P> {
    (0..24)
        .map(|k| {
            p(
                cx + r * (k as f32 * TAU / 24.0).cos(),
                cy + r * (k as f32 * TAU / 24.0).sin(),
            )
        })
        .collect()
}

/// An ellipse as a 28-gon.
pub(crate) fn ellipse_poly(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<P> {
    (0..28)
        .map(|k| {
            p(
                cx + rx * (k as f32 * TAU / 28.0).cos(),
                cy + ry * (k as f32 * TAU / 28.0).sin(),
            )
        })
        .collect()
}

/// A quadratic bezier as `n` segments.
pub(crate) fn quad_poly(a: P, c: P, b: P, n: usize) -> Vec<P> {
    (0..=n)
        .map(|k| {
            let (t, u) = (k as f32 / n as f32, 1.0 - k as f32 / n as f32);
            a.mul(u * u).add(c.mul(2.0 * u * t)).add(b.mul(t * t))
        })
        .collect()
}

/// One path `d` flattened to a polygon. Every bot path is absolute and uses only M, L, C, Q, Z
/// (letters may be glued to a number, as in `M29`).
pub(crate) fn path_poly(d: &str) -> Vec<P> {
    let spaced: String = d
        .chars()
        .map(|c| {
            if c.is_ascii_alphabetic() {
                format!(" {c} ")
            } else {
                c.to_string()
            }
        })
        .collect();
    let mut it = spaced.split_whitespace().peekable();
    let mut out = Vec::new();
    let (mut cur, mut start, mut cmd) = (p(0.0, 0.0), p(0.0, 0.0), 'M');
    let take = |it: &mut std::iter::Peekable<std::str::SplitWhitespace>, n: usize| -> Vec<f32> {
        (0..n)
            .map(|_| it.next().unwrap().parse::<f32>().unwrap())
            .collect()
    };
    while let Some(&t) = it.peek() {
        if t.chars().next().unwrap().is_ascii_alphabetic() {
            cmd = t.chars().next().unwrap();
            it.next();
            if cmd == 'Z' || cmd == 'z' {
                cur = start;
                out.push(cur);
            }
            continue;
        }
        match cmd {
            'M' | 'L' => {
                let v = take(&mut it, 2);
                cur = p(v[0], v[1]);
                if cmd == 'M' {
                    start = cur;
                }
                out.push(cur);
            }
            'C' => {
                let v = take(&mut it, 6);
                let (a, b, e) = (p(v[0], v[1]), p(v[2], v[3]), p(v[4], v[5]));
                for k in 1..=16 {
                    let (t, u) = (k as f32 / 16.0, 1.0 - k as f32 / 16.0);
                    out.push(
                        cur.mul(u * u * u)
                            .add(a.mul(3.0 * u * u * t))
                            .add(b.mul(3.0 * u * t * t))
                            .add(e.mul(t * t * t)),
                    );
                }
                cur = e;
            }
            'Q' => {
                let v = take(&mut it, 4);
                let (a, e) = (p(v[0], v[1]), p(v[2], v[3]));
                for k in 1..=12 {
                    let (t, u) = (k as f32 / 12.0, 1.0 - k as f32 / 12.0);
                    out.push(cur.mul(u * u).add(a.mul(2.0 * u * t)).add(e.mul(t * t)));
                }
                cur = e;
            }
            c => panic!("path command {c} is not in the bot set"),
        }
    }
    out
}

// ---- flattened for the GPUI paint adapter (paint.rs): everything draws as fill polygons ----

/// A round-capped stroke along `pts` (`w` wide) as fill capsules, one per segment.
fn stroke_polys(pts: &[P], w: f32, fill: u32, out: &mut Vec<(Vec<P>, u32)>) {
    for i in 0..pts.len().saturating_sub(1) {
        out.push((Capsule::new(pts[i], pts[i + 1], w / 2.).outline(8), fill));
    }
}

/// A `BotEl` as fill polygons with their colours, group rotations and round joins baked into the
/// points. `Fill` + `join` paints its round-join stroke first so the fill covers the stroke's
/// inner half, as SVG draw order does.
pub(crate) fn el_polys(el: &BotEl, out: &mut Vec<(Vec<P>, u32)>) {
    match el {
        BotEl::Rect { x, y, w, h, rx, fill } => out.push((rrect_poly(*x, *y, *w, *h, *rx), *fill)),
        BotEl::Circle { cx, cy, r, fill } => out.push((disc_poly(*cx, *cy, *r), *fill)),
        BotEl::Fill { d, fill, join } => {
            let poly = path_poly(d);
            if let Some(w) = join {
                stroke_polys(&poly, *w, *fill, out);
            }
            out.push((poly, *fill));
        }
        BotEl::Line { d, w, stroke } => stroke_polys(&path_poly(d), *w, *stroke, out),
        BotEl::Group { deg, cx, cy, els } => {
            let at = out.len();
            for e in els {
                el_polys(e, out);
            }
            let c = p(*cx, *cy);
            for (poly, _) in &mut out[at..] {
                for q in poly.iter_mut() {
                    *q = q.rotate(c, *deg);
                }
            }
        }
    }
}

/// Twice the signed area of a polygon (shoelace); its sign is the winding.
pub(crate) fn area2(poly: &[P]) -> f32 {
    (0..poly.len()).map(|i| { let (a, b) = (poly[i], poly[(i + 1) % poly.len()]); a.x * b.y - b.x * a.y }).sum()
}

/// A mark at rest in a `size` px square as fill polygons in px, hinted onto the pixel grid (the crisp tests read it).
#[cfg(test)]
pub(crate) fn bot_px(design: BotDesign, size: f32, dark: bool, swatch: Swatch) -> Vec<(Vec<(f32, f32)>, u32)> {
    px_of(&bot(design, size, dark, swatch, super::bot_motion::BotPose::REST), size)
}

/// A bot design as a body the state engine poses ([`super::body::frame`]): its ink outline in the 0..100 box at rest
/// and its eye pair's centre and spacing. Owner, Nov 29 2026 17:13 (the look picker's set: "the best pilots we had"):
/// every state the house draws (the thinking dots, the alarm, waiting, done, asleep, handing off, the ribbons) draws on
/// the bot designs too. At `size` px the design keeps its own box and the strokes the picker draws at that size
/// ([`super::body::Body::own_box`]). Built once per design and size.
pub fn as_body(design: BotDesign, size: f32) -> std::sync::Arc<super::body::Body> {
    type Cast = std::collections::HashMap<(usize, u32), std::sync::Arc<super::body::Body>>;
    static CAST: std::sync::Mutex<Option<Cast>> = std::sync::Mutex::new(None);
    let mut c = CAST.lock().unwrap_or_else(|e| e.into_inner());
    let map = c.get_or_insert_with(Default::default);
    if map.len() >= 256 {
        map.clear();
    }
    map.entry((design.index(), size.to_bits())).or_insert_with(|| std::sync::Arc::new(body_of(design, size))).clone()
}

fn body_of(design: BotDesign, size: f32) -> super::body::Body {
    let sw = super::palette::swatch(0);
    let g = bot(design, size, false, sw, super::bot_motion::BotPose::REST);
    // Hinted as the picker draws it (`px_of`): the whole design, eyes and all, onto the grid at this size, so the
    // outline lands where the picker's does.
    let k = size / 100.0;
    let all = bot_polys(&g);
    let mut px: Vec<Vec<(f32, f32)>> = all.iter().map(|(pts, _)| pts.iter().map(|q| g.xform.apply(*q)).map(|q| (q.x * k, q.y * k)).collect()).collect();
    let (dx, dy) = super::body::snap(&mut px);
    // `bot_polys` lists the parts before the eyes: the outline is the parts in ink.
    let mut parts = Vec::new();
    for el in &g.els {
        el_polys(el, &mut parts);
    }
    let polys = px.into_iter().zip(&all).take(parts.len()).filter(|(_, (_, c))| *c == sw.ink_light).map(|(poly, _)| poly.into_iter().map(|(x, y)| (x / k, y / k)).collect()).collect();
    let centre = |e: &BotEye| match e {
        BotEye::Pill { x, y, w, h, .. } => (x + w / 2., y + h / 2.),
        BotEye::Round { cx, cy, .. } => (*cx, *cy),
        BotEye::Happy { from, to, .. } => ((from.x + to.x) / 2., (from.y + to.y) / 2.),
    };
    let (a, b) = (centre(&g.eyes[0]), centre(&g.eyes[g.eyes.len() - 1]));
    let eyes = super::body::Eyes { x: (a.0 + b.0) / 2. + dx / k, y: (a.1 + b.1) / 2. + dy / k, spacing: (b.0 - a.0).hypot(b.1 - a.1), scale: 1.0 };
    super::body::Body { id: format!("bot-{}", design.id()), name: design.id().to_string(), path: format!("bot:{}@{size}", design.id()), eyes, polys, own_box: true, eye: None }
}

/// A posed mark's polygons in px for a `size` square; at rest they are hinted onto the grid (a moving pose is not, so it
/// never steps a pixel at a time).
pub(crate) fn px_of(g: &BotGeom, size: f32) -> Vec<(Vec<(f32, f32)>, u32)> {
    let k = size / 100.0;
    let (polys, colours): (Vec<Vec<(f32, f32)>>, Vec<u32>) = bot_polys(g).into_iter().map(|(p, c)| (p.into_iter().map(|q| g.xform.apply(q)).map(|q| (q.x * k, q.y * k)).collect(), c)).unzip();
    let mut polys = polys;
    if g.xform.is_rest() {
        super::body::snap(&mut polys);
    }
    polys.into_iter().zip(colours).collect()
}

/// Every polygon of a posed mark in draw order, all wound the same way, so one non-zero path per colour run fills
/// their union: a round join's capsules overlap the fill they edge, and mixed windings cancel there.
pub(crate) fn bot_polys(g: &BotGeom) -> Vec<(Vec<P>, u32)> {
    let mut polys = Vec::new();
    for el in &g.els {
        el_polys(el, &mut polys);
    }
    for e in &g.eyes {
        eye_polys(e, &mut polys);
    }
    for (poly, _) in &mut polys {
        if area2(poly) < 0.0 {
            poly.reverse();
        }
    }
    polys
}

/// A `BotEye` as fill polygons (the happy arc as a swept round-capped stroke).
pub(crate) fn eye_polys(e: &BotEye, out: &mut Vec<(Vec<P>, u32)>) {
    match e {
        BotEye::Pill { x, y, w, h, rx, fill } => out.push((rrect_poly(*x, *y, *w, *h, *rx), *fill)),
        BotEye::Round { cx, cy, rx, ry, fill } => out.push((ellipse_poly(*cx, *cy, *rx, *ry), *fill)),
        BotEye::Happy { from, ctrl, to, w, fill } => {
            stroke_polys(&quad_poly(*from, *ctrl, *to, 12), *w, *fill, out)
        }
    }
}

fn el_svg(el: &BotEl, s: &mut String) {
    match el {
        BotEl::Rect { x, y, w, h, rx, fill } => s.push_str(&format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\"/>", num(*x), num(*y), num(*w), num(*h), num(*rx), hex(*fill))),
        BotEl::Circle { cx, cy, r, fill } => s.push_str(&format!("<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>", num(*cx), num(*cy), num(*r), hex(*fill))),
        BotEl::Fill { d, fill, join: None } => s.push_str(&format!("<path d=\"{d}\" fill=\"{}\"/>", hex(*fill))),
        BotEl::Fill { d, fill, join: Some(w) } => s.push_str(&format!("<path d=\"{d}\" fill=\"{0}\" stroke=\"{0}\" stroke-width=\"{1}\" stroke-linejoin=\"round\"/>", hex(*fill), num(*w))),
        BotEl::Line { d, w, stroke } => s.push_str(&format!("<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>", hex(*stroke), num(*w))),
        BotEl::Group { deg, cx, cy, els } => {
            s.push_str(&format!("<g transform=\"rotate({} {} {})\">", num(*deg), num(*cx), num(*cy)));
            for el in els {
                el_svg(el, s);
            }
            s.push_str("</g>");
        }
    }
}

fn eye_svg(e: &BotEye, s: &mut String) {
    match e {
        BotEye::Pill { x, y, w, h, rx, fill } => s.push_str(&format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\"/>", num(*x), num(*y), num(*w), num(*h), num(*rx), hex(*fill))),
        BotEye::Round { cx, cy, rx, ry, fill } => s.push_str(&format!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\"/>", num(*cx), num(*cy), num(*rx), num(*ry), hex(*fill))),
        BotEye::Happy { from, ctrl, to, w, fill } => s.push_str(&format!("<path d=\"M{} {}Q{} {} {} {}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>", num(from.x), num(from.y), num(ctrl.x), num(ctrl.y), num(to.x), num(to.y), hex(*fill), num(*w))),
    }
}

pub fn bot_svg(design: BotDesign, size: f32, dark: bool, swatch: Swatch, pose: BotPose) -> String {
    let g = bot(design, size, dark, swatch, pose);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}\" height=\"{0}\" viewBox=\"0 0 100 100\">", num(size));
    if !g.xform.is_rest() {
        let (b, x) = (g.xform.base, &g.xform);
        s.push_str(&format!(
            "<g transform=\"translate(0 {}) rotate({} 50 {}) translate(50 {}) scale({} {}) translate(-50 -{})\">",
            num(x.lift), num(x.roll), num(b), num(b), num(x.sx), num(x.sy), num(b)
        ));
    }
    for el in &g.els {
        el_svg(el, &mut s);
    }
    for e in &g.eyes {
        eye_svg(e, &mut s);
    }
    if !g.xform.is_rest() {
        s.push_str("</g>");
    }
    s.push_str("</svg>");
    s
}
