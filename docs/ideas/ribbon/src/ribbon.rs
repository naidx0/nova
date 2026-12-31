//! The numbers of the ribbons and the 14 rows that `ribbon.wgsl` reads. Plain Rust without the kit, the same as `record` in
//! `ribbon.js`: `rustc --edition 2024 --test ribbon.rs && ./ribbon` compares it with `rows.json`. The numbers are written by a script from
//! `members.js`; the class of a thing chose its hand there.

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

pub fn record(mut m: Member, ask: &Ask) -> [[f32; 4]; 14] {
    if let Some(name) = ask.own.filter(|it| !it.is_empty()) {
        // As the drawing does it: of each sign the first half in UTF-16.
        let first = |c: char| u32::from(c.encode_utf16(&mut [0; 2])[0]);
        let h = name.chars().fold(2_166_136_261_u32, |h, c| (h ^ first(c)).wrapping_mul(16_777_619));
        let r = |i: u32| {
            let it = (h ^ i.wrapping_mul(2_654_435_761)).wrapping_mul(1_597_334_677);
            (f64::from(it) / 4_294_967_296.0 - 0.5) * 2.0
        };
        m.seed += r(1) * 9.0;
        m.lie += r(2) * 70.0;
        m.turn += r(3) * 26.0;
        m.bow += r(4) * 0.22;
        m.phase += r(5) * 2.5;
        m.twist *= 1.0 + r(6) * 0.25;
    }
    // Under the pointer a sheet turns. A stroke has no other side to show: the hand pulls it a little further.
    if m.hand == Hand::Stroke {
        m.to += ask.turned * 0.3;
        m.dry += ask.turned * 0.08;
        m.turn += ask.turned * 3.0;
    } else {
        m.lie += ask.turned * 11.0;
        m.phase += ask.turned * 0.22;
    }
    // A long one leaves its beginning to the words.
    if ask.wide > ask.high * 2.6 {
        m.at[0] += 0.22;
    }
    let least = ask.wide.min(ask.high);
    // In a wide box the end on the left goes on. With a bow below 0 the pull runs from right to left.
    let longer = 1.0 + m.long * ((ask.wide / ask.high).powf(0.72) / 1.34 - 1.0).max(0.0);
    let (from, to) = if m.bow < 0.0 { (m.from, m.to * longer) } else { (m.from * longer, m.to) };
    let words = match ask.words {
        Words::Nowhere => [0.0, 1.0, 1.0, 0.0],
        Words::Beside => [0.2, 0.62, 0.02, 1.0],
        Words::Below(high) => [(0.5 - high / ask.high).max(0.0), 1.0 - high / ask.high, 0.02, 0.0],
    };
    let rgb = |c: u32| [16, 8, 0].map(|by| f64::from(c >> by & 255) / 255.0);
    let colour = |c: u32| { let [r, g, b] = rgb(c); [r, g, b, 0.0] };
    let grain = m.grain * if m.hand == Hand::Light { 0.8 } else { 1.0 };
    let hand = f64::from(m.hand as u8);
    [
        [ask.wide, ask.high, ask.scale, hand],
        [m.turn.to_radians(), m.bow, m.width, m.seed],
        [m.lie.to_radians(), m.twist, m.sway, ask.samples],
        [m.bend, m.fold, m.bands, m.phase],
        [m.roll, m.feather, m.hairs, m.light],
        [m.many.min(least * 0.5).max(9.0).round(), (least / 180.0).clamp(0.55, 0.9), grain, 0.0],
        [from, to, m.dry, 0.0],
        [m.at[0], -m.at[1], 0.0, 0.0],
        words,
        colour(ask.ground),
        colour(m.paints[0]),
        colour(m.paints[1]),
        colour(m.paints[2]),
        colour(m.paints[3]),
    ]
    .map(|row| row.map(|it| it as f32))
}

#[test]
fn it_is_the_same_as_the_drawing() {
    let all = include_str!("rows.json");
    let mut seen = 0;
    for (name, m) in MEMBERS {
        let mut part = all.split_once(&format!("\"{name}\": {{")).unwrap().1.lines().skip(1);
        let base = |wide, high, scale, words| Ask { wide, high, scale, ground: 0x0b0b0c, words, turned: 0.0, samples: 3.0, own: None };
        for ask in [
            base(96.0, 96.0, 2.0, Words::Nowhere),
            Ask { turned: 1.0, samples: 2.0, ..base(232.0, 148.0, 2.0, Words::Below(52.0)) },
            base(764.0, 148.0, 1.5, Words::Beside),
            Ask { own: Some("labels"), ..base(232.0, 148.0, 1.0, Words::Below(52.0)) },
            Ask { own: Some("labels \u{1f9f5}"), ..base(232.0, 148.0, 1.0, Words::Below(52.0)) },
        ] {
            let line = part.next().unwrap();
            let wants: Vec<f32> = line.rsplit_once("\": ").unwrap().1.split(|c| "[], ".contains(c)).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
            let is = record(m, &ask).concat();
            assert_eq!(is.len(), wants.len());
            for (at, (a, b)) in is.iter().zip(wants).enumerate() {
                assert!((a - b).abs() < 2e-5 * b.abs().max(1.0), "{line}: number {at} is {a} and not {b}");
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 60);
}
