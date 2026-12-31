//! The numbers of the ribbons, and the 14 rows that `ribbon.wgsl` reads. Drawn on `docs/ideas/ribbon`, whose `rows.json` lies
//! beside this one: a test compares them.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hand {
    /// Nova itself.
    Silk,
    /// What works.
    Stroke,
    /// What connects.
    Lines,
    /// What is kept.
    Light,
}

#[derive(Clone, Copy)]
pub struct Member {
    pub hand: Hand,
    pub at: [f64; 2],
    /// Deep, body, second, light: straight sRGB.
    pub paints: [u32; 4],
    pub seed: f64,
    pub turn: f64,
    pub bow: f64,
    pub width: f64,
    pub lie: f64,
    pub twist: f64,
    pub sway: f64,
    pub bend: f64,
    pub fold: f64,
    pub bands: f64,
    pub phase: f64,
    pub roll: f64,
    pub feather: f64,
    pub hairs: f64,
    pub light: f64,
    pub grain: f64,
    pub many: f64,
    pub from: f64,
    pub to: f64,
    pub dry: f64,
    pub long: f64,
}

/// Where words stand: there the ribbon sinks into the ground.
#[derive(Clone, Copy)]
pub enum Words {
    Nowhere,
    /// On the left, as in a head.
    Beside,
    /// Below. They begin so many px above the lower edge: 52 on a card, 76 on one that invites, 64 in a narrow head.
    Below(f64),
}

#[derive(Clone, Copy)]
pub struct Ask<'a> {
    pub wide: f64,
    pub high: f64,
    /// Device px in one logical px.
    pub scale: f64,
    pub ground: u32,
    pub words: Words,
    /// 0 at rest, 1 under the pointer.
    pub turned: f64,
    /// Samples along each edge of a dot: 3 at rest, 2 while it moves.
    pub samples: f64,
    /// One of many of a kind has the paints of its kind and a way of its own, from its name.
    pub own: Option<&'a str>,
}

#[rustfmt::skip]
pub const MEMBERS: [(&str, Member); 12] = [
    (
        "start",
        Member {
            hand: Hand::Silk, at: [0.3, -0.1], paints: [0x4d1160, 0xd8702a, 0xffb26c, 0xffeeda],
            seed: 5.0, turn: 46.0, bow: -0.4, width: 1.0, lie: -30.0, twist: 1.0, sway: 0.35, bend: 0.5, fold: 0.16, bands: 4.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -2.6, to: 3.0, dry: 0.6, long: 0.9,
        },
    ),
    (
        "looks",
        Member {
            hand: Hand::Silk, at: [0.25, -0.1], paints: [0x5a1070, 0xf04a9c, 0xffa254, 0xffe9b0],
            seed: 7.0, turn: 24.0, bow: -0.55, width: 1.0, lie: 100.0, twist: 0.9, sway: 0.35, bend: 0.5, fold: 0.14, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -2.2, to: 2.2, dry: 0.5, long: 0.0,
        },
    ),
    (
        "agents",
        Member {
            hand: Hand::Stroke, at: [0.35, 0.0], paints: [0x4d1160, 0xd8702a, 0xffb26c, 0xffeeda],
            seed: 5.0, turn: 222.0, bow: 0.42, width: 0.62, lie: 0.0, twist: 0.0, sway: 0.35, bend: 0.5, fold: 0.1, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.6, to: 1.35, dry: 0.35, long: 0.0,
        },
    ),
    (
        "skills",
        Member {
            hand: Hand::Stroke, at: [0.42, -0.1], paints: [0x4a1a30, 0xb5821a, 0xe9c466, 0xfff0cf],
            seed: 3.0, turn: 60.0, bow: 0.3, width: 0.55, lie: 0.0, twist: 0.0, sway: 0.35, bend: 0.5, fold: 0.1, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.7, to: 1.35, dry: 0.4, long: 0.0,
        },
    ),
    (
        "routines",
        Member {
            hand: Hand::Stroke, at: [0.32, 0.05], paints: [0x2f0c72, 0xa03ad6, 0xff93d8, 0xffe0d6],
            seed: 6.0, turn: -34.0, bow: 0.7, width: 0.52, lie: 0.0, twist: 0.0, sway: 0.35, bend: 0.5, fold: 0.1, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.5, to: 1.7, dry: 0.4, long: 0.0,
        },
    ),
    (
        "files",
        Member {
            hand: Hand::Stroke, at: [0.35, -0.2], paints: [0x13206e, 0x0e8794, 0x7fe0cf, 0xfff2c9],
            seed: 2.0, turn: 158.0, bow: 0.28, width: 0.6, lie: 0.0, twist: 0.0, sway: 0.35, bend: 0.5, fold: 0.1, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.7, to: 1.5, dry: 0.4, long: 0.0,
        },
    ),
    (
        "web",
        Member {
            hand: Hand::Lines, at: [0.25, -0.15], paints: [0x1c0f7a, 0x4f35ea, 0xc18cff, 0xffcdb0],
            seed: 1.0, turn: 34.0, bow: 0.25, width: 0.95, lie: 28.0, twist: 0.75, sway: 0.35, bend: 0.5, fold: 0.16, bands: 3.4, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
    (
        "computers",
        Member {
            hand: Hand::Lines, at: [0.2, -0.25], paints: [0x23285c, 0x6a7699, 0xc2cbe2, 0xffffff],
            seed: 4.0, turn: 12.0, bow: 0.15, width: 0.85, lie: 80.0, twist: 0.75, sway: 0.35, bend: 0.5, fold: 0.18, bands: 3.6, phase: 2.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
    (
        "services",
        Member {
            hand: Hand::Lines, at: [0.3, -0.1], paints: [0x43104f, 0xb04a86, 0xf2a0b4, 0xffe6da],
            seed: 9.0, turn: 40.0, bow: -0.3, width: 1.0, lie: -30.0, twist: 1.0, sway: 0.35, bend: 0.5, fold: 0.16, bands: 4.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
    (
        "letters",
        Member {
            hand: Hand::Lines, at: [0.2, -0.2], paints: [0x4b1c58, 0xbb8088, 0xf5cfb6, 0xfffaf0],
            seed: 8.0, turn: -28.0, bow: 0.3, width: 0.9, lie: 120.0, twist: 1.0, sway: 0.35, bend: 0.5, fold: 0.14, bands: 3.5, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
    (
        "passwords",
        Member {
            hand: Hand::Light, at: [0.4, -0.05], paints: [0x1a1a1c, 0x6e6e72, 0xc9c9cc, 0xffffff],
            seed: 3.0, turn: 40.0, bow: 0.2, width: 0.9, lie: 60.0, twist: 1.1, sway: 0.35, bend: 0.5, fold: 0.14, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.0, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
    (
        "memory",
        Member {
            hand: Hand::Light, at: [0.3, -0.2], paints: [0x1a1a1c, 0x6e6e72, 0xc9c9cc, 0xffffff],
            seed: 6.0, turn: -28.0, bow: 0.35, width: 0.9, lie: 130.0, twist: 0.9, sway: 0.35, bend: 0.5, fold: 0.12, bands: 3.0, phase: 0.0,
            roll: 0.6, feather: 0.36, hairs: 0.24, light: 1.2, grain: 0.03, many: 96.0, from: -1.9, to: 2.1, dry: 0.5, long: 0.0,
        },
    ),
];

pub fn member(name: &str) -> Option<Member> {
    MEMBERS.iter().find(|it| it.0 == name).map(|it| it.1)
}

pub fn record(_: Member, _: &Ask) -> [[f32; 4]; 14] {
    [[0.0; 4]; 14]
}
