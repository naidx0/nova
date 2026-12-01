//! The shared Pilot drawing: every [`MarkSpec`] builds the same [`Rig`], the approved mark of
//! `docs/brand/pilot` (three pill slices at -45 degrees, the middle one carrying two eyes; #347,
//! extending the shared drawing of #235). The states in [`super::states`] animate the rig.
//!
//! The spec's stored shape fields (family, lines, angle) remain for back-compatibility with saved
//! marks; the drawing ignores them. A pilot's identity is its design (a bare look of the roster,
//! #1041) and its colour; nothing encloses it.

use super::geom::{p, Capsule, Silhouette, P};
use super::palette::{self, PALETTE};

/// The design box: a mark is drawn on a 48 x 48 grid (1 unit = 1 px at the 48 px hero size).
pub const BOX: f32 = 48.0;
pub const CENTRE: P = p(24.0, 24.0);
pub const MIN_THICKNESS: f32 = 3.0;
pub const MIN_GAP: f32 = 1.25;
/// The least gap between neighbouring Pilot slices in px at every drawn size ([`Rig::at_size`]).
pub const GAP_PX: f32 = 1.5;
/// The thinnest a Pilot slice draws in px when it thins for the gap ([`Rig::at_size`]).
pub const SLICE_MIN_PX: f32 = 1.0;
/// Every ink point stays within this distance of the centre, so a swing never leaves the 56 unit
/// export box (28 less a margin for the smooth edge).
pub const LINES_REACH: f32 = 27.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Lines,
    Circle,
    Square,
    Hexagon,
    Triangle,
    Diamond,
    Pentagon,
    Octagon,
}

impl Family {
    pub const ALL: [Family; 8] = [
        Family::Lines,
        Family::Circle,
        Family::Square,
        Family::Hexagon,
        Family::Triangle,
        Family::Diamond,
        Family::Pentagon,
        Family::Octagon,
    ];

    /// The stored name (GAPS 2.2 `mark.family`). Kept for back-compatibility; the shared drawing
    /// ignores it (#347).
    pub fn name(self) -> &'static str {
        match self {
            Family::Lines => "lines",
            Family::Circle => "circle",
            Family::Square => "square",
            Family::Hexagon => "hexagon",
            Family::Triangle => "triangle",
            Family::Diamond => "diamond",
            Family::Pentagon => "pentagon",
            Family::Octagon => "octagon",
        }
    }

    pub fn parse(s: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|f| f.name().eq_ignore_ascii_case(s))
    }
}

/// The container names #377 once stored as a mark's last field (`circle`, `hex`, ...). Pilots are
/// always bare now (#1041): a saved name still loads and is ignored; an unknown one fails closed.
pub const LEGACY_SHAPES: [&str; 7] = ["bare", "circle", "squircle", "hex", "shield", "drop", "pill"];

/// How the bars of the lines family sit against each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// Equal bars, ends aligned (the status board marks).
    Even,
    /// The middle bar longest, the outer ones shorter (the 001 Lead).
    Taper,
    /// Equal bars, each shifted along its axis by the same step (a sheared stack).
    Step,
}

impl Pattern {
    pub fn parse(s: &str) -> Option<Pattern> {
        [Pattern::Even, Pattern::Taper, Pattern::Step].into_iter().find(|p| p.name().eq_ignore_ascii_case(s.trim()))
    }
    pub fn name(self) -> &'static str {
        match self {
            Pattern::Even => "even",
            Pattern::Taper => "taper",
            Pattern::Step => "step",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Light,
    Regular,
    Bold,
}

impl Weight {
    pub fn parse(s: &str) -> Option<Weight> {
        [Weight::Light, Weight::Regular, Weight::Bold].into_iter().find(|w| w.name().eq_ignore_ascii_case(s.trim()))
    }
    pub fn name(self) -> &'static str {
        match self {
            Weight::Light => "light",
            Weight::Regular => "regular",
            Weight::Bold => "bold",
        }
    }
}

/// What a pilot, person or workspace stores to draw its mark (GAPS 2.2 `mark`). The seed decides
/// everything left as `None`, so `{ family, lines, angle, seed }` alone is a complete mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkSpec {
    pub family: Family,
    /// 3 to 5 (see [`kept_lines`]).
    pub lines: u8,
    /// Degrees, -90 to 90: the bars' direction as SVG `rotate` turns a horizontal bar (-45 is "/").
    pub angle: f32,
    pub seed: u64,
    pub pattern: Option<Pattern>,
    pub weight: Option<Weight>,
    /// Index into [`PALETTE`].
    pub colour: Option<usize>,
    /// A [`KNOWN`] Pilot's designed look in [`LOOKS`] (#1041); `None` lets the seed pick it.
    pub look: Option<u8>,
    pub rest: Option<f32>,
    /// What the motion's phase and blink rhythm follow: the Pilot's id ([`known`]), else the seed.
    pub clock: Option<u64>,
    /// A [`KNOWN`] Pilot's designed place in the loop, in ms; else the phase comes from the clock.
    pub phase: Option<f32>,
}

/// splitmix64: small, fast and the same on every platform.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
    /// A weighted pick.
    pub fn pick<T: Copy>(&mut self, items: &[(T, u32)]) -> T {
        let total: u32 = items.iter().map(|i| i.1).sum();
        let mut x = self.below(total as u64) as u32;
        for &(v, w) in items {
            if x < w {
                return v;
            }
            x -= w;
        }
        items[items.len() - 1].0
    }
}

impl MarkSpec {
    pub fn new(family: Family, lines: u8, angle: f32, seed: u64) -> Self {
        MarkSpec { family, lines, angle: clamp_angle(angle), seed, pattern: None, weight: None, colour: None, look: None, rest: None, clock: None, phase: None }
    }
    pub fn pattern(mut self, p: Pattern) -> Self {
        self.pattern = Some(p);
        self
    }
    pub fn weight(mut self, w: Weight) -> Self {
        self.weight = Some(w);
        self
    }
    pub fn colour(mut self, c: usize) -> Self {
        self.colour = Some(c % palette::ALL);
        self
    }
    pub fn rest(mut self, deg: f32) -> Self {
        self.rest = Some(if deg.is_finite() { deg.clamp(-REST_MAX, REST_MAX) } else { 0.0 });
        self
    }

    /// A whole mark from one number: what "Shuffle" and a new pilot use. The seed picks the
    /// colour, the motion's phase and the look (#461, #1041): one of the roster's distinct designs, always bare.
    pub fn from_seed(seed: u64) -> Self {
        MarkSpec::new(Family::Lines, 3, CAP_ANG, seed)
    }

    pub fn resolved_pattern(&self) -> Pattern {
        let p = self.pattern.unwrap_or_else(|| {
            Rng::new(self.seed ^ 0x7061_7474).pick(&[(Pattern::Even, 45), (Pattern::Taper, 30), (Pattern::Step, 25)])
        });
        if p == Pattern::Taper && self.lines < 3 {
            Pattern::Step
        } else {
            p
        }
    }

    pub fn resolved_weight(&self) -> Weight {
        let w = self.weight.unwrap_or_else(|| {
            Rng::new(self.seed ^ 0x7765_6967).pick(&[(Weight::Regular, 60), (Weight::Light, 20), (Weight::Bold, 20)])
        });
        // Light bars stay legible only when there are few of them and nothing outlines them; bold
        // ones only when there is room.
        if self.lines > 4 || (w == Weight::Light && self.family != Family::Lines) {
            Weight::Regular
        } else {
            w
        }
    }

    pub fn swatch_index(&self) -> usize {
        self.colour.unwrap_or_else(|| (Rng::new(self.seed ^ 0x636f_6c72).next_u64() % PALETTE.len() as u64) as usize)
    }

    pub fn swatch(&self) -> palette::Swatch {
        palette::swatch(self.swatch_index())
    }

    /// Phase offset in ms so pilots on one screen do not move in lockstep.
    pub fn phase_ms(&self) -> f32 {
        self.phase.unwrap_or_else(|| (Rng::new(self.clock_key() ^ 0x7068_6173).next_u64() % 900) as f32)
    }

    pub fn clock_key(&self) -> u64 {
        self.clock.unwrap_or(self.seed)
    }

    pub fn rest_deg(&self) -> f32 {
        self.rest.unwrap_or(0.0)
    }

    /// The stored form (local UI settings `marks.<slug>`): "family,lines,angle,seed,colour", then
    /// ",pattern,weight" when the editor set either ("lines,3,-45,1,0,taper,regular"). A container
    /// name is never written (#1041: pilots are always bare).
    pub fn stored(&self) -> String {
        let angle = if self.angle.fract() == 0.0 { format!("{}", self.angle as i32) } else { format!("{:.1}", self.angle) };
        let mut s = format!("{},{},{},{},{}", self.family.name(), self.lines, angle, self.seed, self.swatch_index());
        if self.pattern.is_some() || self.weight.is_some() {
            s.push_str(&format!(",{},{}", self.resolved_pattern().name(), self.resolved_weight().name()));
        }
        s
    }

    /// Reads [`MarkSpec::stored`]; `None` for anything malformed.
    pub fn from_stored(s: &str) -> Option<MarkSpec> {
        // An object body (#1215) follows as `|body=<gallery id or JSON>` (`body::from_stored`); the bar fields stay.
        let s = s.split_once("|body=").map_or(s, |(bars, _)| bars);
        let f: Vec<&str> = s.split(',').map(str::trim).collect();
        if !(5..=8).contains(&f.len()) {
            return None;
        }
        let family = Family::parse(f[0])?;
        let lines: u8 = f[1].parse().ok().filter(|n| (2..=8).contains(n))?;
        let angle: f32 = f[2].parse().ok().filter(|a: &f32| a.is_finite())?;
        let seed: u64 = f[3].parse().ok()?;
        let colour: usize = f[4].parse().ok()?;
        let mut m = MarkSpec::new(family, lines, angle, seed).colour(colour);
        let tail = f.len() - 5;
        if tail >= 2 {
            m = m.pattern(Pattern::parse(f[5])?).weight(Weight::parse(f[6])?);
        }
        // A container name #377 stored last loads and is ignored (#1041); an unknown one fails closed.
        if (tail == 1 || tail == 3) && !LEGACY_SHAPES.iter().any(|n| n.eq_ignore_ascii_case(f[4 + tail])) {
            return None;
        }
        Some(m)
    }

    /// The mark's one-line description: every Pilot is a bare mark (#1041).
    pub fn describe(&self) -> String {
        "Pilot".to_string()
    }

    pub fn rig(&self) -> Rig {
        build(self)
    }
}

pub fn clamp_angle(a: f32) -> f32 {
    if a.is_finite() {
        a.clamp(-90.0, 90.0)
    } else {
        0.0
    }
}

/// Where the eyes sit at rest: the two eye capsules of the face (the approved mark's near and far
/// eye: unequal, off the centre line, tilted). `centre` is the pair's midpoint and `scale` the eye
/// scale E the states size their moves by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeRig {
    pub centre: P,
    /// The eyes at rest; the states reshape copies of them, never this pair.
    pub pair: [Capsule; 2],
    pub scale: f32,
    /// True when each eye lies inside a bar; false when they are cut across thin bars or a flat gap.
    pub contained: bool,
    /// True when the box centre falls in a gap and each eye sits in one of the two middle bars.
    pub split: bool,
    /// The least radius an eye draws at, in box units: the paint's floor at the drawn size ([`Rig::at_size`]); 0 for a
    /// rig built without a size. The states size their dots, dashes and lids no thinner.
    pub floor: f32,
}

impl EyeRig {
    pub fn rest(&self) -> [Capsule; 2] {
        self.pair
    }
}

/// A built mark: everything the states and the painters need.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub spec: MarkSpec,
    /// Rest pose, top to bottom (left to right for vertical bars).
    pub bars: Vec<Capsule>,
    pub thickness: f32,
    /// The bar that carries the face (eyes).
    pub face: usize,
    pub eyes: EyeRig,
    pub phase_ms: f32,
    /// The least gap between neighbouring slices, in box units, the drawn size calls for ([`Rig::at_size`]); 0 for a
    /// rig built without a size.
    pub gap: f32,
    /// Held in a list row: a worn body keeps its square in every state ([`super::body::frame_held`]).
    pub hold: bool,
}

impl Rig {
    /// This rig held in a list row (`hold`).
    pub fn held(self) -> Rig {
        Rig { hold: true, ..self }
    }

    pub fn longest(&self) -> f32 {
        self.bars.iter().map(Capsule::length).fold(0.0, f32::max)
    }

    /// The rig as it draws in a `px` square: the slices thin, more at small sizes, so neighbours stay [`GAP_PX`] apart
    /// (pitch less half of each neighbour's thickness). The face slice keeps the least thickness whose eyes — thinned
    /// by the slice's share, drawn no thinner than the paint's floor — stay inside it in every state with
    /// [`EYE_ROOM`](super::states::EYE_ROOM) to spare; every other slice keeps one share of its master thickness (no
    /// hairline beside a thick one), never under [`SLICE_MIN_PX`]. The eye scale E and the face thickness the states
    /// size their moves by thin with the face slice. A look whose master gaps already clear it keeps its shape.
    pub fn at_size(&self, px: f32) -> Rig {
        let l = look_of(&self.spec);
        let k = px.max(super::paint::MIN_PX) / BOX * super::paint::fill_scale(self);
        let gap = GAP_PX / k;
        let g = gap / CAP_K;
        let eye_r = super::paint::EYE_MIN_PX / 2.0 / k;
        let fs = l.slices[l.face];
        let sized = |t: &[f32]| {
            let bars: Vec<Capsule> = l.slices.iter().zip(t).map(|(s, &t)| band(s.at, t, s.len, s.shift)).collect();
            // The pair thins with the face slice: each eye keeps its centre and tilt, its span and
            // radius scaled by the slice's drawn share, the radius never under the paint's floor.
            let sc = (t[l.face] / fs.thick).min(1.0);
            let mut eyes = self.eyes;
            eyes.pair = pilot_eyes(l).pair.map(|e| {
                let c = e.centre();
                Capsule::new(c.add(e.a.sub(c).mul(sc)), c.add(e.b.sub(c).mul(sc)), (e.r * sc).max(eye_r))
            });
            eyes.scale = t[l.face] * CAP_K;
            eyes.floor = eye_r;
            eyes.contained = eyes.pair.iter().all(|e| bars[l.face].contains(e, 0.0));
            Rig { bars, eyes, thickness: eyes.scale, gap, ..self.clone() }
        };
        let clear = |t: &[f32]| l.slices.windows(2).zip(t.windows(2)).all(|(s, t)| (t[0] + t[1]) / 2.0 <= s[1].at - s[0].at - g + 1e-3);
        let master: Vec<f32> = l.slices.iter().map(|s| s.thick).collect();
        if clear(&master) {
            return sized(&master);
        }
        // The thinnest face slice whose eyes fit every state (they fit at the master thickness).
        let face_at = |t: f32| {
            let mut m = master.clone();
            m[l.face] = t;
            super::states::eyes_fit(&sized(&m), eye_r)
        };
        let (mut lo, mut hi) = (0.0, fs.thick);
        if face_at(fs.thick) {
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if face_at(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
        }
        let need = hi;
        // One share f of the master thickness for every slice (the face never under `need`, the rest never under
        // `floor`): the largest f whose gaps clear.
        let solve = |need: f32, floor: f32| -> Option<Vec<f32>> {
            // The floor as one share: at `f0` every non-face slice keeps the same share of its master
            // thickness, none under the floor (a floored hairline beside a thicker one is not allowed).
            let f0 = floor / l.slices.iter().enumerate().filter(|&(i, _)| i != l.face).map(|(_, s)| s.thick).fold(f32::MAX, f32::min);
            let thick = |f: f32| -> Vec<f32> {
                l.slices.iter().enumerate().map(|(i, s)| if i == l.face { (s.thick * f).max(need) } else { s.thick * f.max(f0) }.min(s.thick)).collect()
            };
            if !clear(&thick(0.0)) {
                return None;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if clear(&thick(mid)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            Some(thick(lo))
        };
        // No room for the floor and the eyes: the gap still wins, the face slice gives up its eye room first.
        let squeezed = l.slices.windows(2).map(|w| 2.0 * (w[1].at - w[0].at - g) * fs.thick / (w[0].thick + w[1].thick)).fold(need, f32::min);
        let t = solve(need, SLICE_MIN_PX / k / CAP_K).or_else(|| solve(need, 0.0)).or_else(|| solve(squeezed, 0.0)).unwrap_or(master);
        sized(&t)
    }
}

/// The approved Pilot face (docs/brand/pilot, the favicon's two-pill mark): three parallel pill
/// slices at -45 degrees inscribed in a circle of radius [`CAP_RAD`] mark-local units, the middle
/// slice thicker and carrying the eyes. Every Pilot mark is a look from [`LOOKS`] of this grammar;
/// the seed picks the look and keeps the motion's phase, the swatch keeps the colour (#347, #461).
const CAP_RAD: f32 = 110.0;
/// The ink's reach in the 48 unit box: the outer slices' end caps stay inside it (the face fills it
/// like the old marks did).
const CAP_REACH: f32 = 21.5;
/// Brand mark-local units to box units.
const CAP_K: f32 = CAP_REACH / CAP_RAD;
const CAP_ANG: f32 = -45.0;

/// One slice of a look, in the approved master's units: its chord's offset `at` from the circle's
/// centre (the approved pitch is 76), its thickness (52 outer, 76 face), its length as a share of
/// the inscribed chord, and a `shift` along the slice (a sheared or stepped stack).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub at: f32,
    pub thick: f32,
    pub len: f32,
    pub shift: f32,
}

const fn sl(at: f32, thick: f32, len: f32, shift: f32) -> Slice {
    Slice { at, thick, len, shift }
}

/// A Pilot's design (#461, #1041): the #347 grammar (pill slices at -45 degrees, one carrying two
/// unequal tilted eyes) built into a distinct silhouette: two, three or four slices, tapered,
/// stepped, lopsided or heavy. Always bare: the design is the mark, nothing encloses it. Look 0
/// (`Base`) is the approved face exactly.
pub struct Look {
    /// The roster name (debug and test output).
    pub name: &'static str,
    /// The slices, upper-left to lower-right.
    pub slices: &'static [Slice],
    /// The slice that carries the eyes.
    pub face: usize,
    /// Eye height and width as shares of the approved 62 and 32.
    pub eye_h: f32,
    pub eye_w: f32,
    /// The pair's spread along the slice, as a share of the approved 42 (centres 27 +- 21).
    pub spread: f32,
    /// The far eye's size as a share of the near eye's (the approved 0.8).
    pub far: f32,
    /// Eye tilt in degrees off vertical (the approved 24).
    pub tilt: f32,
}

/// #686: a rest keeps 12 degrees off thinking's -20 and out of searching's +16 band; past REST_MAX a face nears level.
pub const REST_STEPS: [f32; 5] = [0.0, -7.0, 7.0, 25.0, 30.0];
pub const REST_MAX: f32 = 30.0;
/// One of eleven places on the 900 ms loop: a [`KNOWN`] row's phase is its slot times this.
pub const PHASE_SLOT_MS: f32 = 82.0;
/// Id, designed look (`None`: the seed's), rest, phase slot. The slots put the four house Pilots, and the four coding
/// agents, two or more slots apart; every row draws its own design (#1041: the presets' seeds land on looks 0, 3, 9, 11).
pub const KNOWN: [(&str, Option<u8>, f32, u8); 11] = [
    ("researcher", None, 0.0, 0),
    ("scout", None, 25.0, 6),
    ("atlas", None, -7.0, 3),
    ("iris", None, 30.0, 9),
    ("agent:claude", Some(1), 0.0, 1),
    ("agent:codex", Some(2), 7.0, 4),
    ("agent:antigravity", Some(4), 7.0, 7),
    ("agent:cursor", Some(5), 25.0, 10),
    ("agent:gemini", Some(6), 7.0, 2),
    ("agent:grok", Some(7), 30.0, 5),
    ("agent:opencode", Some(8), -7.0, 8),
];

/// A Pilot whose seed draws another's face takes its own design here, and keeps the rest and phase its id hashes to:
/// [`KNOWN`]'s eleven phase slots fill the loop. fx (Nov 20 2026, PR 1811) seeded Devin's face exactly (both Duo); Quad, four
/// slices, reads apart from every other.
pub const LOOK_ONLY: [(&str, u8); 1] = [("agent:fx", 9)];

/// Pilot `id` in `spec` on its own clock: a [`KNOWN`] row's look (`None` keeps the seed's), rest and phase slot, else a
/// rest step and a phase picked by the id's hash.
/// The [`KNOWN`] row of a house Pilot: the presets are Lead, Shipper and Reviewer now, and their rows keep the ids
/// they were drawn under, as a Pilot hired before the rename does.
pub fn lane(id: &str) -> &str {
    match id {
        "lead" => "researcher",
        "shipper" => "atlas",
        "reviewer" => "iris",
        _ => id,
    }
}

pub fn known(id: &str, spec: MarkSpec) -> MarkSpec {
    let spec = MarkSpec { clock: Some(palette::hash(id)), phase: None, ..spec };
    match KNOWN.iter().find(|k| k.0 == lane(id)) {
        Some(&(_, look, rest, slot)) => MarkSpec { phase: Some(slot as f32 * PHASE_SLOT_MS), look: look.or(spec.look), ..spec.rest(rest) },
        None => MarkSpec {
            look: LOOK_ONLY.iter().find(|l| l.0 == id).map(|l| l.1).or(spec.look),
            ..spec.rest(REST_STEPS[(palette::hash(id) % REST_STEPS.len() as u64) as usize])
        },
    }
}

/// The designed roster (#461, #1041): twelve distinct bare designs, the brand face first. A pilot's
/// look is `LOOKS[seed % LOOKS.len()]`, stable per id (the seed is the pilot's stored number); a
/// [`KNOWN`] row may name its own. Every pair reads apart at a 24 px squint.
pub const LOOKS: [Look; 12] = [
    Look { name: "Base", slices: &[sl(-76.0, 52.0, 1.0, 0.0), sl(0.0, 76.0, 1.0, 0.0), sl(76.0, 52.0, 1.0, 0.0)], face: 1, eye_h: 1.0, eye_w: 1.0, spread: 1.0, far: 0.8, tilt: 24.0 },
    Look { name: "Taper", slices: &[sl(-76.0, 52.0, 0.55, 0.0), sl(0.0, 76.0, 1.0, 0.0), sl(76.0, 52.0, 0.55, 0.0)], face: 1, eye_h: 1.0, eye_w: 1.0, spread: 1.0, far: 0.8, tilt: 24.0 },
    Look { name: "Heavy", slices: &[sl(-84.0, 28.0, 0.8, 0.0), sl(0.0, 110.0, 1.0, 0.0), sl(84.0, 28.0, 0.8, 0.0)], face: 1, eye_h: 1.15, eye_w: 1.2, spread: 1.0, far: 0.75, tilt: 28.0 },
    Look { name: "Step", slices: &[sl(-68.0, 40.0, 0.75, -20.0), sl(0.0, 76.0, 0.8, 0.0), sl(68.0, 40.0, 0.75, 20.0)], face: 1, eye_h: 0.9, eye_w: 0.95, spread: 0.85, far: 0.8, tilt: 24.0 },
    Look { name: "Lean", slices: &[sl(-76.0, 52.0, 0.55, -18.0), sl(0.0, 76.0, 1.0, 0.0), sl(76.0, 52.0, 1.0, 0.0)], face: 1, eye_h: 1.0, eye_w: 1.0, spread: 1.0, far: 0.8, tilt: 18.0 },
    Look { name: "Pair", slices: &[sl(-50.0, 56.0, 0.75, 16.0), sl(42.0, 76.0, 0.8, -8.0)], face: 1, eye_h: 0.9, eye_w: 0.9, spread: 0.9, far: 0.8, tilt: 24.0 },
    Look { name: "Tail", slices: &[sl(-76.0, 52.0, 1.0, 0.0), sl(0.0, 76.0, 1.0, 0.0), sl(76.0, 52.0, 0.55, 0.0)], face: 1, eye_h: 1.0, eye_w: 1.0, spread: 1.0, far: 0.8, tilt: 30.0 },
    Look { name: "Solo", slices: &[sl(-30.0, 90.0, 1.0, 0.0), sl(52.0, 40.0, 0.8, 0.0)], face: 0, eye_h: 1.1, eye_w: 1.1, spread: 1.0, far: 0.75, tilt: 24.0 },
    Look { name: "Stair", slices: &[sl(-68.0, 40.0, 0.75, 20.0), sl(0.0, 76.0, 0.8, 0.0), sl(68.0, 40.0, 0.75, -20.0)], face: 1, eye_h: 0.9, eye_w: 0.95, spread: 0.85, far: 0.8, tilt: 24.0 },
    Look { name: "Quad", slices: &[sl(-90.0, 36.0, 1.0, 0.0), sl(-30.0, 60.0, 1.0, 0.0), sl(30.0, 40.0, 1.0, 0.0), sl(90.0, 36.0, 1.0, 0.0)], face: 1, eye_h: 0.8, eye_w: 0.8, spread: 1.0, far: 0.8, tilt: 24.0 },
    Look { name: "Wide", slices: &[sl(-86.0, 44.0, 0.9, 0.0), sl(0.0, 76.0, 0.62, 0.0), sl(86.0, 44.0, 0.9, 0.0)], face: 1, eye_h: 0.9, eye_w: 0.9, spread: 0.8, far: 0.8, tilt: 24.0 },
    Look { name: "Duo", slices: &[sl(-44.0, 80.0, 1.0, 0.0), sl(50.0, 52.0, 0.75, 0.0)], face: 0, eye_h: 1.0, eye_w: 1.0, spread: 1.0, far: 0.8, tilt: 24.0 },
];

/// A spec's look: a [`KNOWN`] row's design, else `LOOKS[seed % len]` — the same pilot always draws
/// the same design, and a stored mark keeps its look without a new stored field (#461).
pub fn look_index(spec: &MarkSpec) -> usize {
    spec.look.map_or(spec.seed as usize % LOOKS.len(), |l| l as usize % LOOKS.len())
}
pub fn look_of(spec: &MarkSpec) -> &'static Look {
    &LOOKS[look_index(spec)]
}

/// The brand rotation (its `R`): degrees, counterclockwise in math axes as in the package source.
fn rot(x: f32, y: f32, deg: f32) -> P {
    let (s, c) = deg.to_radians().sin_cos();
    p(x * c - y * s, x * s + y * c)
}

/// One slice: the circle's chord at `yc`, `t` thick and `len` of it long, moved `shift` along
/// itself, a capsule along the -45 degree axis.
fn band(yc: f32, t: f32, len: f32, shift: f32) -> Capsule {
    let l = 2.0 * (CAP_RAD * CAP_RAD - yc * yc).max(1.0).sqrt();
    let h = (l / 2.0 - t / 2.0) * len;
    let a = rot(shift - h, yc, CAP_ANG);
    let b = rot(shift + h, yc, CAP_ANG);
    Capsule::new(CENTRE.add(a.mul(CAP_K)), CENTRE.add(b.mul(CAP_K)), t * CAP_K / 2.0)
}

/// A look's slices, upper-left to lower-right.
pub(crate) fn pilot_bars(l: &Look) -> Vec<Capsule> {
    l.slices.iter().map(|s| band(s.at, s.thick, s.len, s.shift)).collect()
}

/// One eye of the A-listen face: the package's `pill(w, h, .86)` (a stadium, its taper averaged into
/// the radius), eye-local `w` across and `h` tall, tilted `phi` degrees, put at `(u, v)` in
/// band-local coordinates and turned with the face.
fn pilot_eye(w: f32, h: f32, u: f32, v: f32, phi: f32) -> Capsule {
    let r = w / 2.0 * 0.93;
    let k = h / 2.0 - r;
    let put = |(x, y): (f32, f32)| {
        let q = rot(x, y, phi);
        CENTRE.add(rot(q.x + u, q.y + v, CAP_ANG).mul(CAP_K))
    };
    Capsule::new(put((0.0, -k)), put((0.0, k)), r * CAP_K)
}

/// A look's eyes: the near eye bigger, the pair spread along the face slice and tilted `tilt`
/// degrees (the approved pair at spread 1: centres 6 and 48, v 0 and -2, tilt 24).
pub(crate) fn pilot_eyes(l: &Look) -> EyeRig {
    let f = l.slices[l.face];
    let pair = [
        pilot_eye(32.0 * l.eye_w, 62.0 * l.eye_h, f.shift + 27.0 - 21.0 * l.spread, f.at, l.tilt),
        pilot_eye(32.0 * l.eye_w * l.far, 62.0 * l.eye_h * l.far, f.shift + 27.0 + 21.0 * l.spread, f.at - 2.0, l.tilt),
    ];
    let centre = pair[0].centre().lerp(pair[1].centre(), 0.5);
    EyeRig { centre, pair, scale: f.thick * CAP_K, contained: true, split: false, floor: 0.0 }
}

/// Bar direction and the stacking normal, oriented down (or right for vertical bars).
fn frame(angle: f32) -> (P, P) {
    let u = P::dir(angle);
    let mut n = p(-u.y, u.x);
    if n.y < -1e-6 || (n.y.abs() <= 1e-6 && n.x < 0.0) {
        n = n.mul(-1.0);
    }
    (u, n)
}

/// Offsets of `n` bars along the normal, centred on `mid`.
fn offsets(n: usize, pitch: f32, mid: f32) -> Vec<f32> {
    let c = (n as f32 - 1.0) / 2.0;
    (0..n).map(|i| mid + (i as f32 - c) * pitch).collect()
}

/// The workspace-tile mark: a few white chords of a circle, no eyes. It is not a Pilot mark;
/// pilots always draw [`pilot_bars`] (#347).
pub fn tile_bars(spec: &MarkSpec) -> Vec<Capsule> {
    let n = (spec.lines as usize).clamp(2, 4);
    let t = if spec.resolved_weight() == Weight::Bold { 7.0 } else { 5.0 };
    let sil = Silhouette::Circle { c: CENTRE, r: 21.5 };
    let (u, nrm) = frame(clamp_angle(spec.angle));
    offsets(n, t * 1.9, nrm.dot(CENTRE))
        .into_iter()
        .filter_map(|d| {
            let o = CENTRE.add(nrm.mul(d - nrm.dot(CENTRE)));
            let (t0, t1) = sil.chord(o, u, t / 2.0)?;
            (t1 - t0 >= t - 1e-4).then(|| Capsule::new(o.add(u.mul(t0)), o.add(u.mul(t1)), t / 2.0))
        })
        .collect()
}

fn build(spec: &MarkSpec) -> Rig {
    // One grammar, a roster of bare designs (#347, #461, #1041): the seed (or a KNOWN row) picks the
    // look; the stored shape fields stay for back-compatibility and the drawing ignores them.
    let l = look_of(spec);
    let bars = pilot_bars(l);
    let mut eyes = pilot_eyes(l);
    eyes.contained = eyes.pair.iter().all(|e| bars[l.face].contains(e, 0.0));
    Rig { spec: *spec, thickness: eyes.scale, face: l.face, bars, eyes, phase_ms: spec.phase_ms(), gap: 0.0, hold: false }
}

/// How far apart two marks look (0 = the same mark): colour first, then the face's look (#461),
/// and the motion's seed.
pub fn distance(a: &MarkSpec, b: &MarkSpec) -> f32 {
    let mut d = 0.0;
    if a.swatch_index() != b.swatch_index() {
        d += 1.0;
    }
    if look_index(a) != look_index(b) {
        d += 0.75;
    }
    if a.seed != b.seed {
        d += 0.25;
    }
    d
}

/// The seeds the core keeps are 32-bit (`Ui::set_mark`, `real::mark_json`): a new mark's seed stays within them, so the
/// design drawn (`seed % LOOKS.len()`) is the design saved.
pub const SEED_MASK: u64 = 0xffff_ffff;

/// A new mark as far as possible from every mark already `taken` (deterministic for a seed).
pub fn allocate(taken: &[MarkSpec], seed: u64) -> MarkSpec {
    let mut r = Rng::new(seed);
    let mut best = MarkSpec::from_seed(r.next_u64() & SEED_MASK);
    let mut best_d = f32::MIN;
    for _ in 0..64 {
        let c = MarkSpec::from_seed(r.next_u64() & SEED_MASK);
        let d = taken.iter().map(|t| distance(&c, t)).fold(f32::MAX, f32::min);
        if d > best_d {
            best = c;
            best_d = d;
        }
    }
    best
}

/// `count` new marks for a workspace that already has `taken`, each allocated against all before it.
pub fn team(count: usize, seed: u64, taken: &[MarkSpec]) -> Vec<MarkSpec> {
    let mut all: Vec<MarkSpec> = taken.to_vec();
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let m = allocate(&all, r.next_u64());
        all.push(m);
        out.push(m);
    }
    out
}

/// The four named pilots of the reference, redrawn with the generator.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub spec: MarkSpec,
}

pub fn presets() -> [Preset; 4] {
    [
        Preset {
            id: "researcher",
            name: "Lead",
            spec: MarkSpec::new(Family::Lines, 3, -45.0, 0x5e5e_a2c4).pattern(Pattern::Taper).weight(Weight::Regular).colour(palette::GRAPHITE),
        },
        Preset {
            id: "scout",
            name: "Scout",
            spec: MarkSpec::new(Family::Lines, 4, 45.0, 0x5c07).pattern(Pattern::Even).weight(Weight::Bold).colour(palette::GREEN),
        },
        Preset {
            id: "atlas",
            name: "Shipper",
            spec: MarkSpec::new(Family::Lines, 3, 0.0, 0xa71a5).pattern(Pattern::Even).weight(Weight::Regular).colour(palette::VIOLET),
        },
        Preset {
            id: "iris",
            name: "Reviewer",
            spec: MarkSpec::new(Family::Lines, 3, 90.0, 0x1217).pattern(Pattern::Step).weight(Weight::Regular).colour(palette::ORANGE),
        },
    ]
    .map(|p| Preset { spec: known(p.id, p.spec), ..p })
}

pub fn preset(id: &str) -> Option<Preset> {
    presets().into_iter().find(|p| p.id == id)
}
