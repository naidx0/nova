//! The pilot modes as continuous functions of time (no frame stepping), defined on the rig so
//! every generated mark animates. One loop is [`LOOP_MS`] (001 "Frames loop at 900ms"); each mark
//! adds its own phase so a screen of pilots never moves in lockstep.
//!
//! #388 (docs/design/pilot-modes.md): the mode transforms the mark itself — slices, not a squint.
//! Idle keeps only the paint-time light blink; the eyes' slow look around ([`gaze`]) rides the
//! modes that gaze: thinking, searching, reading.
//!
//! | State | Motion |
//! |---|---|
//! | idle | rest pose |
//! | thinking | the mark leans back `THINK_TILT`; bar i slides along its own axis by `A sin(phi - 2 pi i / n)`; the eyes ride the face bar and look up |
//! | searching | the mark turns `SWING sin(phi)` about the centre; round eyes lead the swing, `SWEEP cos(phi)` in screen x |
//! | reading | the mark turns level (`READ_TILT`); the outer slices keep `READ_SHORT` from the tail; the face slice slides a little about rest while the eyes scan it tail to head |
//! | writing | the mark turns upright (`WRITE_TILT`); the bottom slice holds a stroke `WRITE_LEN` long whose tip grows and eases back; the eyes watch the tip |
//! | working | bar i retracts toward its head to half its length and back (down in 35 % of the loop, up in 65 %, smoothstep), started `i / n` of a loop after the bar above; never below twice its thickness; the tails step |
//! | waiting | the stack opens: the outer slices, shortened, stand off a slice width from the face slice and breathe; round eyes hold forward |
//! | error | tipped over: the outer slices slip out of line and the mark turns `ERR_TILT` past level, sagging and recovering once a loop; the eyes tip inward |
//! | done | closed: every slice draws in to `DONE_LEN` of the face slice and tucks to `DONE_GAP`, one compact block; the eyes shut into lines along it |
//!
//! Reduced motion freezes every mode into its own held frame ([`still_t`]): the transformation at
//! its most legible point, so the state reads without movement and two states never look alike
//! (#505 — rest slices for every mode read as identical marks in the #434 gallery shots). #514:
//! two stills must also tell apart at 24 px, unlabeled: a whole-mark turn, a slice length or an
//! eye shape, never a few units of offset. #573: and by silhouette alone, measured in pixels
//! (`squint.rs`): the eyes are 2 to 3 px there and vanish in a squint.
//!
//! The gallery (`assets/marks/gallery.html`) runs the same formulas in JavaScript and checks itself
//! against poses sampled here (`export.rs`).

use std::f32::consts::TAU;

use super::geom::{p, Capsule, P};
use super::spec::{Rig, CENTRE};

pub const LOOP_MS: f32 = 900.0;
/// A state change blends the two poses over this long (README: about 150 ms).
pub const BLEND_MS: f32 = 160.0;

/// Motion constants. Lengths are shares of the eye scale E or of the longest bar; see `motion.json`.
pub mod k {
    /// Thinking: slide amplitude as a share of the longest bar, capped in units.
    pub const THINK_AMP: f32 = 0.14;
    pub const THINK_AMP_MAX: f32 = 4.0;
    /// Thinking: eyes look up by this share of E.
    pub const THINK_LOOK: f32 = 0.17;
    /// Searching: swing in degrees either side.
    pub const SWING_DEG: f32 = 16.0;
    /// Searching: eyes sweep this share of E either side, in screen x.
    pub const SWEEP: f32 = 0.3;
    /// Searching: round eye diameter as a share of E.
    pub const ROUND: f32 = 0.36;
    /// Working: a bar retracts to this share of its length.
    pub const RETRACT_TO: f32 = 0.5;
    /// Working: share of the loop spent retracting (the rest returns).
    pub const RETRACT_DOWN: f32 = 0.35;
    /// Working: dash width and height as shares of E.
    pub const DASH_W: f32 = 0.5;
    pub const DASH_H: f32 = 0.15;
    /// Smallest eye dimension in units, so eyes never vanish into a hairline.
    pub const EYE_MIN: f32 = 1.0;
    /// Reading (#514): the whole mark turns READ_TILT degrees (level, for the -45 degree face) and
    /// the outer slices keep READ_SHORT of their length from the tail (never under 2:1), so the face slice reads as
    /// one long line. The face slice slides READ_AMP x E along its axis (centred on rest) while the
    /// eyes scan it from the tail end to the head: forward over READ_DOWN of the loop, back over
    /// the rest.
    pub const READ_TILT: f32 = 45.0;
    pub const READ_SHORT: f32 = 0.6;
    pub const READ_AMP: f32 = 0.35;
    pub const READ_DOWN: f32 = 0.62;
    /// Writing (#514): the whole mark turns WRITE_TILT degrees (upright) and the bottom slice holds
    /// a stroke WRITE_LEN times its length; its tip grows WRITE_AMP x E more over WRITE_UP of the
    /// loop and eases back. The eyes look WRITE_LOOK x E down the face slice toward the tip,
    /// tracking WRITE_TRACK of the stroke.
    pub const WRITE_TILT: f32 = -45.0;
    pub const WRITE_LEN: f32 = 1.4;
    pub const WRITE_AMP: f32 = 0.30;
    pub const WRITE_UP: f32 = 0.55;
    pub const WRITE_LOOK: f32 = 0.30;
    pub const WRITE_TRACK: f32 = 0.4;
    /// Thinking (#514): the whole mark leans back THINK_TILT degrees (counter-clockwise).
    pub const THINK_TILT: f32 = -20.0;
    /// Waiting (#573): the stack opens. The outer slices keep WAIT_SHORT of their length (never
    /// under 2:1) and stand off from the face slice by WAIT_OPEN of their own thickness at the top
    /// of the breath, WAIT_PART of it less at the bottom.
    pub const WAIT_OPEN: f32 = 1.0;
    pub const WAIT_PART: f32 = 0.3;
    pub const WAIT_SHORT: f32 = 0.6;
    /// Error (#573): tipped over. The outer slices keep ERR_SHORT of their length and slip ERR_SLIP
    /// x E along their own axes, opposite ways; the whole mark turns ERR_TILT degrees (past level,
    /// the other way from idle) and sags ERR_SAG more, landing over ERR_DOWN of the loop, holding,
    /// and lifting over ERR_UP. Each eye tips inward ERR_DEG degrees and drops ERR_DROP x E.
    pub const ERR_TILT: f32 = 75.0;
    pub const ERR_SAG: f32 = 6.0;
    pub const ERR_SHORT: f32 = 0.66;
    pub const ERR_SLIP: f32 = 0.4;
    pub const ERR_DROP: f32 = 0.08;
    pub const ERR_DOWN: f32 = 0.3;
    pub const ERR_UP: f32 = 0.25;
    pub const ERR_DEG: f32 = 18.0;
    /// Done (#573): closed into one compact block. Every slice draws in to DONE_LEN of the face
    /// slice's length (never under 2:1) and tucks until DONE_GAP units part it from the slice inside
    /// it; the eyes shut into lines along the face slice, centred on it, DONE_LINE of their own
    /// length and DONE_LID x E thick.
    pub const DONE_LEN: f32 = 0.55;
    pub const DONE_GAP: f32 = 1.3;
    pub const DONE_LINE: f32 = 0.5;
    pub const DONE_LID: f32 = 0.14;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Idle,
    Thinking,
    Searching,
    Reading,
    Writing,
    Working,
    Waiting,
    Error,
    Done,
    /// Ours (docs/pilot-states-plan.md slice 7): a Pilot whose routines wait for their time, eyes shut and Zs rising.
    Asleep,
    /// Ours: a Pilot passing work to another, leaning toward it as an arrow slides off.
    HandingOff,
}

impl State {
    /// The states of our own, which open-bot-avatar does not have: a body Pilot draws them ([`super::notes`]); the bar
    /// and bot marks show them as the house state [`State::house`] names. [`State::ALL`] stays the house states.
    pub const OWN: [State; 2] = [State::Asleep, State::HandingOff];
    /// The house state a mark without a body shows for this one: asleep rests, handing off works.
    pub fn house(self) -> State {
        match self {
            State::Asleep => State::Idle,
            State::HandingOff => State::Working,
            s => s,
        }
    }
    pub const ALL: [State; 9] = [
        State::Idle,
        State::Thinking,
        State::Searching,
        State::Reading,
        State::Writing,
        State::Working,
        State::Waiting,
        State::Error,
        State::Done,
    ];

    pub fn name(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Thinking => "thinking",
            State::Searching => "searching",
            State::Reading => "reading",
            State::Writing => "writing",
            State::Working => "working",
            State::Waiting => "waiting",
            State::Error => "error",
            State::Done => "done",
            State::Asleep => "asleep",
            State::HandingOff => "handing-off",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            State::Idle => "Idle",
            State::Thinking => "Thinking",
            State::Searching => "Searching",
            State::Reading => "Reading",
            State::Writing => "Writing",
            State::Working => "Working",
            State::Waiting => "Waiting",
            State::Error => "Error",
            State::Done => "Done",
            State::Asleep => "Asleep",
            State::HandingOff => "Handing off",
        }
    }
    pub fn caption(self) -> &'static str {
        match self {
            State::Idle => "Still. A soft blink now and then.",
            State::Thinking => "The mark leans back. Slices drift out of phase, eyes look up.",
            State::Searching => "Whole mark swings like a scanner. Round eyes sweep left and right.",
            State::Reading => "Level, like a line of text. Eyes scan the long face slice.",
            State::Writing => "Upright. The bottom slice draws a long stroke, eyes watch the tip.",
            State::Working => "One slice at a time retracts toward its head, in order. Eyes become dashes.",
            State::Waiting => "The stack opens, light between the slices. Eyes round and still.",
            State::Error => "Tipped over, slices slipped. Eyes droop inward.",
            State::Done => "Closed into one compact block, eyes shut.",
            State::Asleep => "Eyes shut, breathing slow, Zs rising: its routines wait for their time.",
            State::HandingOff => "Leans toward the next Pilot as an arrow slides off to it.",
        }
    }
    /// The status the wire reports (docs/CORE-API.md `pilots_status`): watching (routines on, nothing running) sleeps
    /// until a routine's time (slice 7), paused shows idle, and anything unknown fails closed to idle too.
    pub fn from_status(s: &str) -> State {
        match s {
            "thinking" => State::Thinking,
            "searching" => State::Searching,
            "reading" => State::Reading,
            "writing" => State::Writing,
            "working" => State::Working,
            "waiting" => State::Waiting,
            "error" => State::Error,
            "done" => State::Done,
            "asleep" | "watching" => State::Asleep,
            _ => State::Idle,
        }
    }
    /// The modes that run a loop; idle and done hold a pose, so they schedule no decorative frames
    /// (idle's only life is the light blink, scheduled at paint).
    pub fn animates(self) -> bool {
        !matches!(self, State::Idle | State::Done)
    }
    /// The modes whose eyes keep the slow look around ([`gaze`]); the rest hold their designed look.
    pub fn gazes(self) -> bool {
        matches!(self, State::Thinking | State::Searching | State::Reading)
    }
}

/// One drawn instant: the bars and the two eyes (eyes are holes, painted in the surface colour).
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub bars: Vec<Capsule>,
    pub eyes: [Capsule; 2],
}

impl Pose {
    pub fn lerp(&self, o: &Pose, t: f32) -> Pose {
        Pose {
            bars: self.bars.iter().zip(&o.bars).map(|(a, b)| a.lerp(b, t)).collect(),
            eyes: [self.eyes[0].lerp(&o.eyes[0], t), self.eyes[1].lerp(&o.eyes[1], t)],
        }
    }
}

pub fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Working: length share at loop position `tau` (0..1) for one bar.
pub fn retract(tau: f32) -> f32 {
    let tau = tau.rem_euclid(1.0);
    let span = 1.0 - k::RETRACT_TO;
    if tau < k::RETRACT_DOWN {
        1.0 - span * smoothstep(tau / k::RETRACT_DOWN)
    } else {
        k::RETRACT_TO + span * smoothstep((tau - k::RETRACT_DOWN) / (1.0 - k::RETRACT_DOWN))
    }
}

fn shift(eyes: [Capsule; 2], g: P) -> [Capsule; 2] {
    [eyes[0].translate(g), eyes[1].translate(g)]
}

/// Round "searching" dots: each eye's rest centre swung with the bars and led by `dx` in screen x
/// (the sweep). Each eye keeps its own share of E so the pair stays unequal.
fn round_eyes(rig: &Rig, swing: f32, dx: f32, g: P) -> [Capsule; 2] {
    let e = rig.eyes;
    let dots = e.pair.map(|q| {
        let c = q.centre().rotate(CENTRE, swing);
        let d = (k::ROUND * e.scale * (q.thickness() / (0.35 * e.scale)).min(1.0)).max(k::EYE_MIN).max(2.0 * e.floor);
        Capsule::stadium(c.add(g), d, d)
    });
    // The sweep leads only as far as the face slice (turned with the swing) has room.
    shift(dots, within(&rig.bars[rig.face].rotate(CENTRE, swing), dots, p(dx, 0.0)))
}

/// The room the eyes keep inside the face slice, in box units: [`Rig::at_size`](super::spec::Rig::at_size) keeps the
/// face thick enough for the eyes with this much to spare, and the states cut their moves to it, so a pose's float
/// noise never puts an eye over the edge.
pub(super) const EYE_ROOM: f32 = 0.05;

/// As much of the move `v` as keeps `eyes` inside `face`: all of it when it fits (or when the eyes are not inside to
/// begin with), else the largest share that does. A small face slice has no room for a full move across it.
fn within(face: &Capsule, eyes: [Capsule; 2], v: P) -> P {
    let fits = |s: f32| eyes.iter().all(|e| face.contains(&e.translate(v.mul(s)), EYE_ROOM));
    if fits(1.0) || !fits(0.0) {
        return v;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let m = (lo + hi) / 2.0;
        if fits(m) {
            lo = m;
        } else {
            hi = m;
        }
    }
    v.mul(lo)
}

/// Working dashes, one inside each eye: never wider than the room the face bar leaves at that eye.
fn dash_eyes(rig: &Rig) -> [Capsule; 2] {
    let e = rig.eyes;
    let h = k::DASH_H * e.scale;
    let face = rig.bars[rig.face];
    let n = face.axis();
    e.pair.map(|q| {
        let c = q.centre();
        let off = (n.y * (c.x - face.centre().x) - n.x * (c.y - face.centre().y)).abs();
        let room = 0.46 * rig.thickness - off;
        let fit = if n.y.abs() < 1e-3 { f32::MAX } else { 2.0 * (room * room - (h / 2.0 * n.x).powi(2)).max(0.0).sqrt() / n.y.abs() };
        let w = if e.split { q.thickness() } else { (k::DASH_W * e.scale).min(fit.max(q.thickness())) };
        Capsule::stadium(c, w.max(k::EYE_MIN).max(2.0 * e.floor), h.max(k::EYE_MIN).max(2.0 * e.floor))
    })
}

/// How far the eyes can slide back (toward the face slice's tail) and forward along it while
/// every eye end stays on the slice's straight run, where its rest fit holds (#514).
fn eye_room(face: &Capsule, eyes: &[Capsule; 2]) -> (f32, f32) {
    let u = face.axis();
    let (lo, hi) = eyes.iter().flat_map(|q| [q.a, q.b]).map(|e| u.dot(e.sub(face.a))).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (lo.max(0.0), (face.span() - hi).max(0.0))
}

/// Reading's eyes, before the mark turns level: the pair (looking `g`) at the face slice's tail
/// end, carried `f` (0..1) of the way to its head. A look along the line is the scan itself.
fn reading_eyes(rig: &Rig, g: P, f: f32) -> [Capsule; 2] {
    let face = rig.bars[rig.face];
    let base = shift(rig.eyes.rest(), g);
    let (back, fwd) = eye_room(&face, &base);
    shift(base, face.axis().mul(-back + f * (back + fwd)))
}

/// Writing's eyes, before the mark turns upright: `look` units down the face slice toward its
/// tail, the end beside the stroke's tip, never off the slice.
fn writing_eyes(rig: &Rig, look: f32) -> [Capsule; 2] {
    let face = rig.bars[rig.face];
    let (back, _) = eye_room(&face, &rig.eyes.rest());
    shift(rig.eyes.rest(), face.axis().mul(-look.min(back)))
}

/// Every bar and eye of a pose turned `deg` about the box centre: the whole-mark tilt of #514.
fn turned(pose: Pose, deg: f32) -> Pose {
    Pose { bars: pose.bars.iter().map(|b| b.rotate(CENTRE, deg)).collect(), eyes: pose.eyes.map(|q| q.rotate(CENTRE, deg)) }
}

/// The slice that draws writing's stroke: the bottom one, or the top one when the face is last.
fn stroke_bar(rig: &Rig) -> usize {
    let last = rig.bars.len() - 1;
    if rig.face == last {
        0
    } else {
        last
    }
}

/// The eyes a state shows with the mark at rest (used by reduced motion, and as the eye shape the
/// moving states start from).
pub fn still_eyes(rig: &Rig, state: State) -> [Capsule; 2] {
    let e = rig.eyes;
    match state {
        State::Asleep | State::HandingOff => still_eyes(rig, state.house()),
        State::Idle => e.rest(),
        State::Thinking => {
            let es = e.pair.map(|q| q.scale_length(0.92));
            shift(es, within(&rig.bars[rig.face], es, p(0.0, -k::THINK_LOOK * e.scale)))
        }
        State::Searching => round_eyes(rig, 0.0, k::SWEEP * e.scale, p(0.0, 0.0)),
        // Unturned: the moving states add their motion and then turn the whole pose.
        State::Reading => reading_eyes(rig, p(0.0, 0.0), 0.0),
        State::Writing => writing_eyes(rig, k::WRITE_LOOK * e.scale),
        State::Working => dash_eyes(rig),
        State::Waiting => round_eyes(rig, 0.0, 0.0, p(0.0, 0.0)),
        State::Error => {
            // A wince, not a squint: each eye tips so its inner end droops, and shortens a little.
            let mut out = e.rest();
            for (q, s) in out.iter_mut().zip([k::ERR_DEG, -k::ERR_DEG]) {
                *q = q.rotate(q.centre(), s).scale_length(0.7);
            }
            shift(out, within(&rig.bars[rig.face], out, p(0.0, k::ERR_DROP * e.scale)))
        }
        State::Done => {
            // Shut: the pair centres on the face slice (#573: the slice draws in, so the eyes move
            // to its middle) and closes into two lines along it, each keeping a share of its own
            // length so the pair stays unequal.
            let f = rig.bars[rig.face];
            let u = f.axis();
            let m = e.pair[0].centre().lerp(e.pair[1].centre(), 0.5);
            let th = (k::DONE_LID * e.scale).max(k::EYE_MIN).max(2.0 * e.floor);
            e.pair.map(|q| {
                let c = f.centre().add(u.mul(u.dot(q.centre().sub(m))));
                let half = ((q.length() * k::DONE_LINE - th) / 2.0).max(0.0);
                Capsule::new(c.sub(u.mul(half)), c.add(u.mul(half)), th / 2.0)
            })
        }
    }
}

/// True when every state's eyes with the mark at rest and no gaze, drawn no thinner than `floor_r`, sit inside the face
/// slice with [`EYE_ROOM`] to spare: searching's at both ends of the sweep. [`Rig::at_size`](super::spec::Rig::at_size)
/// keeps the face this thick.
pub(super) fn eyes_fit(rig: &Rig, floor_r: f32) -> bool {
    let face = rig.bars[rig.face];
    let fits = |es: [Capsule; 2]| es.iter().all(|e| face.contains(&Capsule::new(e.a, e.b, e.r.max(floor_r)), EYE_ROOM));
    let sweep = k::SWEEP * rig.eyes.scale;
    State::ALL.iter().all(|&s| fits(still_eyes(rig, s))) && fits(round_eyes(rig, 0.0, -sweep, p(0.0, 0.0)))
}

/// The shortest look: a hold of [`GAZE_HOLD_MS`] and then one ease.
pub const GAZE_STEP_MS: f32 = GAZE_HOLD_MS + GAZE_EASE_MS;
/// Every move eases over this long; between moves the eyes hold still and the mark asks for no frames.
pub const GAZE_EASE_MS: f32 = 300.0;
/// The shortest hold between two moves; each hold is this plus 0 to 3 half seconds (up to 3 s), different on every look.
pub const GAZE_HOLD_MS: f32 = 1500.0;
/// How far the eyes may look, sideways and up or down, in units (the slots are tall: sideways is the natural look).
pub const GAZE_REACH: (f32, f32) = (2.2, 1.2);
/// The shortest look worth making.
pub const GAZE_MIN: f32 = 0.25;

/// True when the eyes, moved by `g`, still sit inside the mark: both in one bar when they are carried by a bar, else
/// inside the ink's bounds.
fn gaze_fits(rig: &Rig, g: P) -> bool {
    let eyes = shift(rig.eyes.rest(), g);
    if rig.eyes.contained {
        // Every gazing state's eyes, looking `g`: reading's at rest, thinking's looking up, searching's at both ends of the sweep.
        let b = &rig.bars[rig.face];
        let sweep = k::SWEEP * rig.eyes.scale;
        let looks = [eyes, shift(still_eyes(rig, State::Thinking), g), round_eyes(rig, 0.0, sweep, g), round_eyes(rig, 0.0, -sweep, g)];
        return looks.iter().flatten().all(|e| b.contains(e, EYE_ROOM));
    }
    let (lo, hi) = rig.bars.iter().map(Capsule::bounds).fold((p(f32::MAX, f32::MAX), p(f32::MIN, f32::MIN)), |(lo, hi), (a, z)| {
        (p(lo.x.min(a.x), lo.y.min(a.y)), p(hi.x.max(z.x), hi.y.max(z.y)))
    });
    eyes.iter().all(|e| {
        let (a, z) = e.bounds();
        a.x >= lo.x && a.y >= lo.y && z.x <= hi.x && z.y <= hi.y
    })
}

/// Where the eyes look, as offsets from the eye rig's centre, in loop order: the first is the resting gaze. Three or four
/// points that fit inside the mark, different for each design (the seed turns the order and picks the side), none of them
/// the centre.
pub fn gaze_points(rig: &Rig) -> Vec<P> {
    let key = rig.spec.seed ^ ((rig.spec.family as u64) << 20) ^ ((rig.spec.lines as u64) << 28);
    let start = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as usize % 8;
    // Eight looks round the compass, and along the carrying bar both ways (a tall eye in a slanted bar can only slide along it).
    let u = rig.bars[rig.face].axis();
    let along = u.mul((GAZE_REACH.0 / u.x.abs().max(1e-3)).min(GAZE_REACH.1 / u.y.abs().max(1e-3)));
    let mut dirs: Vec<P> = (0..8).map(|i| (i + start) % 8).map(|i| (i as f32 * 45.0).to_radians()).map(|a| p(GAZE_REACH.0 * a.cos(), GAZE_REACH.1 * a.sin())).collect();
    dirs.extend([along, along.mul(-1.0)]);
    let reach: Vec<P> = dirs
        .into_iter()
        .filter_map(|d| (1..=10).rev().map(|k| k as f32 / 10.0).map(|k| d.mul(k)).find(|g| g.len() >= GAZE_MIN && gaze_fits(rig, *g)))
        .collect();
    // The resting gaze looks to one side (a sideways look, the longest): never straight out, even on an upright mark.
    let mut pts: Vec<P> = Vec::new();
    let sides: Vec<&P> = reach.iter().filter(|g| g.x.abs() >= g.y.abs()).collect();
    let rest = sides.get((key >> 3) as usize % sides.len().max(1)).copied().or_else(|| reach.first());
    if let Some(side) = rest {
        let share = [1.0, 0.8, 0.6][(key >> 9) as usize % 3];
        pts.push(side.mul(if side.mul(share).len() >= GAZE_MIN { share } else { 1.0 }));
    }
    for g in reach.iter().cycle().step_by(3).take(8) {
        if pts.len() == 4 {
            break;
        }
        if pts.iter().all(|q| q.sub(*g).len() > 0.2) {
            pts.push(*g);
        }
    }
    let half: Vec<P> = reach.iter().map(|g| g.mul(0.5)).filter(|g| g.len() >= GAZE_MIN).collect();
    for g in reach.iter().chain(&half) {
        if pts.len() >= 3 {
            break;
        }
        if pts.iter().all(|q| q.sub(*g).len() > 0.2) {
            pts.push(*g);
        }
    }
    pts
}

/// The resting gaze: what a still mark (reduced motion) shows.
pub fn rest_gaze(rig: &Rig) -> P {
    gaze_points(rig).first().copied().unwrap_or(p(0.0, 0.0))
}

/// The gaze at `t_ms`: a short hold on each gaze point, then a slow ease to the next, round and round; each mark on its
/// own clock.
pub fn gaze(rig: &Rig, t_ms: f32) -> P {
    gaze_plan(rig, t_ms).0
}

/// How long the eyes hold before look `i` moves on: 1.5 to 3 s, in half seconds, different for every mark and look.
pub(super) fn gaze_hold_ms(rig: &Rig, i: usize) -> f32 {
    let h = (rig.spec.seed ^ ((i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))).wrapping_mul(0xff51_afd7_ed55_8ccd);
    GAZE_HOLD_MS + ((h >> 40) % 4) as f32 * 500.0
}

/// The gaze at `t_ms`, whether the eyes are easing between two looks, and (while holding) how long until the next move
/// begins. A mark asks for frames only while it eases, and wakes itself once at the end of a hold.
pub fn gaze_plan(rig: &Rig, t_ms: f32) -> (P, bool, f32) {
    let pts = gaze_points(rig);
    if pts.is_empty() {
        return (p(0.0, 0.0), false, f32::INFINITY);
    }
    let steps: Vec<f32> = (0..pts.len()).map(|i| gaze_hold_ms(rig, i) + GAZE_EASE_MS).collect();
    let mut t = (t_ms + rig.phase_ms * 7.0).rem_euclid(steps.iter().sum());
    for (i, len) in steps.iter().enumerate() {
        if t < *len {
            let hold = len - GAZE_EASE_MS;
            let (from, to) = (pts[i], pts[(i + 1) % pts.len()]);
            return if t < hold { (from, false, hold - t) } else { (from.lerp(to, smoothstep((t - hold) / GAZE_EASE_MS)), true, 0.0) };
        }
        t -= len;
    }
    (pts[0], false, 0.0)
}

/// The pose of `rig` in `state` at `t_ms` (any time; the mark's phase is added here).
pub fn pose(rig: &Rig, state: State, t_ms: f32, reduced_motion: bool) -> Pose {
    // Only the gazing modes look around; a still or held look is part of the pose itself.
    let g = match (state.gazes(), reduced_motion) {
        (true, true) => rest_gaze(rig),
        (true, false) => gaze(rig, t_ms),
        _ => p(0.0, 0.0),
    };
    pose_g(rig, state, t_ms, reduced_motion, g)
}

/// [`pose`] with the eyes looking straight at the mark's eye centre: the formulas the gallery runs in JavaScript.
pub fn pose_base(rig: &Rig, state: State, t_ms: f32, reduced_motion: bool) -> Pose {
    pose_g(rig, state, t_ms, reduced_motion, p(0.0, 0.0))
}

/// Eases up over `up` of the loop and back down over the rest (0 at both ends): a scan, a stroke, a sag.
fn up_down(t: f32, up: f32) -> f32 {
    if t < up {
        smoothstep(t / up)
    } else {
        1.0 - smoothstep((t - up) / (1.0 - up))
    }
}

/// The loop position a mode freezes at under reduced motion (#505): its most legible frame, so the
/// held pose shows the mode's own transformation instead of the shared rest pose.
pub fn still_t(state: State) -> f32 {
    match state {
        State::Thinking => 0.5, // the slices farthest out of phase
        State::Searching => 0.25, // the full swing
        State::Reading => 0.0, // the eyes at the start of the line
        State::Writing => k::WRITE_UP, // the stroke grown
        State::Working => 0.55, // #573: the slices at three lengths, a stepped edge
        State::Waiting => 0.5, // the stack fully open
        State::Error => 0.5, // tipped over, the sag held
        State::Idle | State::Done => 0.0, // the pose ignores t already
        State::Asleep | State::HandingOff => still_t(state.house()),
    }
}

fn pose_g(rig: &Rig, state: State, t_ms: f32, reduced_motion: bool, g: P) -> Pose {
    let pose = pose_at_brand(rig, state, t_ms, reduced_motion, g);
    match state.house() {
        State::Idle | State::Done if rig.spec.rest_deg() != 0.0 => turned(pose, rig.spec.rest_deg()),
        _ => pose,
    }
}

fn pose_at_brand(rig: &Rig, state: State, t_ms: f32, reduced_motion: bool, g: P) -> Pose {
    // #505: reduced motion shows the mode's held frame, not a shared rest pose — a still of the
    // transformation, so two states never look alike.
    let t = if reduced_motion { still_t(state) } else { (t_ms + rig.phase_ms).rem_euclid(LOOP_MS) / LOOP_MS };
    let phi = TAU * t;
    let n = rig.bars.len() as f32;
    let e = rig.eyes;
    let face = rig.bars[rig.face];
    match state {
        State::Asleep | State::HandingOff => pose_at_brand(rig, state.house(), t_ms, reduced_motion, g),
        State::Idle => Pose { bars: rig.bars.clone(), eyes: still_eyes(rig, state) },
        State::Done => {
            // One compact block: every slice draws in to DONE_LEN of the face slice's length and
            // tucks toward the face slice until DONE_GAP (or the size's gap) parts it from the slice inside it.
            let d = normal(&face);
            let scaled: Vec<Capsule> =
                rig.bars.iter().map(|b| b.scale_length((k::DONE_LEN * face.length() / b.length()).max(2.0 * b.thickness() / b.length()).min(1.0))).collect();
            let off = |i: usize| d.dot(scaled[i].centre().sub(face.centre()));
            let mut bars = scaled.clone();
            for side in [1.0f32, -1.0] {
                let mut out: Vec<usize> = (0..scaled.len()).filter(|&i| side * off(i) > 1e-3).collect();
                out.sort_by(|&i, &j| (side * off(i)).total_cmp(&(side * off(j))));
                let (mut inner, mut moved) = (rig.face, 0.0f32);
                for i in out {
                    moved += (scaled[i].gap(&scaled[inner]) - k::DONE_GAP.max(rig.gap)).max(0.0);
                    bars[i] = scaled[i].translate(d.mul(-side * moved));
                    inner = i;
                }
            }
            Pose { bars, eyes: still_eyes(rig, state) }
        }
        State::Thinking => {
            let amp = (k::THINK_AMP * rig.longest()).min(k::THINK_AMP_MAX);
            let slide = |i: usize| amp * (phi - TAU * i as f32 / n).sin();
            let bars: Vec<Capsule> =
                rig.bars.iter().enumerate().map(|(i, b)| b.translate(b.axis().mul(slide(i)))).collect();
            // Split eyes sit in two bars sliding out of phase: they hold still and the bars slide under them.
            let ride = if e.contained && !e.split { face.axis().mul(slide(rig.face)) } else { p(0.0, 0.0) };
            let [l, r] = shift(still_eyes(rig, State::Thinking), g);
            turned(Pose { bars, eyes: [l.translate(ride), r.translate(ride)] }, k::THINK_TILT)
        }
        State::Searching => {
            let swing = k::SWING_DEG * phi.sin();
            let bars = rig.bars.iter().map(|b| b.rotate(CENTRE, swing)).collect();
            let sweep = k::SWEEP * e.scale * phi.cos();
            Pose { bars, eyes: round_eyes(rig, swing, sweep, g) }
        }
        State::Reading => {
            // Lines of text: the outer slices short from the tail, the face slice one long line
            // sliding a little about rest while the eyes scan it tail to head; then the mark turns level.
            let f = up_down(t, k::READ_DOWN);
            let slide = face.axis().mul(k::READ_AMP * e.scale * (f - 0.5));
            let bars = rig
                .bars
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if i == rig.face {
                        b.translate(slide)
                    } else {
                        Capsule::new(b.a, b.a.add(b.axis().mul((b.length() * k::READ_SHORT).max(2.0 * b.thickness()) - 2.0 * b.r)), b.r)
                    }
                })
                .collect();
            turned(Pose { bars, eyes: shift(reading_eyes(rig, g, f), slide) }, k::READ_TILT)
        }
        State::Writing => {
            // The bottom slice holds a long stroke whose tip (its tail end) grows and eases back;
            // the eyes watch it from the face slice; then the mark turns upright.
            let f = up_down(t, k::WRITE_UP);
            let si = stroke_bar(rig);
            let sb = rig.bars[si];
            let (us, amp) = (sb.axis(), k::WRITE_AMP * e.scale);
            let s = sb.scale_length(k::WRITE_LEN).translate(us.mul(amp * 0.5));
            let mut bars = rig.bars.clone();
            bars[si] = Capsule::new(s.a.sub(us.mul(amp * f)), s.b, s.r);
            let eyes = shift(writing_eyes(rig, k::WRITE_LOOK * e.scale + k::WRITE_TRACK * amp * f), g);
            turned(Pose { bars, eyes }, k::WRITE_TILT)
        }
        State::Working => {
            // #573: each slice retracts toward its head, so the tails step (the silhouette at 24 px).
            // Dashes hold still: a bar retracts only as far as the dash it carries, so a look would drag the bar's length.
            let eyes = still_eyes(rig, State::Working);
            let bars = rig
                .bars
                .iter()
                .enumerate()
                .map(|(i, b)| from_head(b, retract(t - i as f32 / n).max(2.0 * b.thickness() / b.length()).max(keep(b, &eyes)).min(1.0)))
                .collect();
            Pose { bars, eyes }
        }
        State::Waiting => {
            // #573: the stack opens; each outer slice, shortened, stands off from the face slice by
            // a share of its own thickness that breathes between WAIT_OPEN - WAIT_PART and WAIT_OPEN.
            // #1041: a slice farther out on the same side moves at least as far as the one inside it
            // (a four-slice design has two there), so the stack opens without two slices meeting.
            let d = normal(&face);
            let open = k::WAIT_OPEN - k::WAIT_PART * 0.5 * (1.0 + phi.cos());
            let off = |b: &Capsule| d.dot(b.centre().sub(face.centre()));
            let push: Vec<f32> = rig
                .bars
                .iter()
                .map(|b| {
                    let s = b.scale_length(k::WAIT_SHORT.max(2.0 * b.thickness() / b.length()));
                    (b.thickness() * open - s.gap(&face)).max(0.0)
                })
                .collect();
            let bars = rig
                .bars
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if i == rig.face {
                        return *b;
                    }
                    let sd = side(&face, b);
                    let inner = (0..rig.bars.len()).filter(|&j| j != rig.face && side(&face, &rig.bars[j]) * sd > 0.0 && off(&rig.bars[j]).abs() < off(b).abs());
                    let m = inner.map(|j| push[j]).fold(push[i], f32::max);
                    b.scale_length(k::WAIT_SHORT.max(2.0 * b.thickness() / b.length())).translate(d.mul(sd * m))
                })
                .collect();
            Pose { bars, eyes: round_eyes(rig, 0.0, 0.0, g) }
        }
        State::Error => {
            // #573: tipped over, the outer slices slipped out of line; then one sigh a loop: the
            // sag lands over ERR_DOWN, holds, lifts over ERR_UP.
            let f = if t < k::ERR_DOWN {
                smoothstep(t / k::ERR_DOWN)
            } else if t > 1.0 - k::ERR_UP {
                1.0 - smoothstep((t - (1.0 - k::ERR_UP)) / k::ERR_UP)
            } else {
                1.0
            };
            let bars = rig
                .bars
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if i == rig.face {
                        return *b;
                    }
                    let s = b.scale_length(k::ERR_SHORT.max(2.0 * b.thickness() / b.length()));
                    s.translate(b.axis().mul(side(&face, b) * k::ERR_SLIP * e.scale))
                })
                .collect();
            turned(Pose { bars, eyes: still_eyes(rig, state) }, k::ERR_TILT + k::ERR_SAG * f)
        }
    }
}

/// The stack normal of the face slice: from the upper-left slices toward the lower-right ones.
fn normal(face: &Capsule) -> P {
    let u = face.axis();
    p(-u.y, u.x)
}

/// Which side of the face slice a slice sits on along [`normal`]: 1 or -1.
fn side(face: &Capsule, b: &Capsule) -> f32 {
    if normal(face).dot(b.centre().sub(face.centre())) > 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// `b` at `f` of its length, its head (end b) held: the tail end draws in.
fn from_head(b: &Capsule, f: f32) -> Capsule {
    let l = (b.length() * f - 2.0 * b.r).max(0.0);
    Capsule::new(b.b.sub(b.axis().mul(l)), b.b, b.r)
}

/// The length share a slice retracting toward its head keeps so an eye it carries stays on it (a
/// dash never hangs in the air): the room the bar's cap leaves the eye end shrinks with how far
/// off the slice's axis the end sits.
fn keep(b: &Capsule, eyes: &[Capsule; 2]) -> f32 {
    let u = b.axis();
    let n = p(-u.y, u.x);
    eyes.iter()
        .filter(|q| b.contains(q, 0.0))
        .flat_map(|q| [q.a, q.b].map(|e| {
            let cap_room = ((b.r - q.r - EYE_ROOM).powi(2) - n.dot(e.sub(b.b)).powi(2)).max(0.0).sqrt();
            (u.dot(b.b.sub(e)) - cap_room + 2.0 * b.r) / b.length()
        }))
        .fold(0.0, f32::max)
}

/// A state change in progress: `from` blends into `to` over [`BLEND_MS`] from `since_ms`.
pub fn pose_blended(rig: &Rig, from: State, to: State, since_ms: f32, t_ms: f32, reduced_motion: bool) -> Pose {
    let target = pose(rig, to, t_ms, reduced_motion);
    let k = (t_ms - since_ms) / BLEND_MS;
    // Reduced motion swaps states at once: the still pose carries the state, no blend (spec 6).
    if reduced_motion || from == to || k >= 1.0 {
        return target;
    }
    turning_lerp(rig, &pose(rig, from, t_ms, reduced_motion), &target, smoothstep(k))
}

/// How far `pose` is turned from the rest, in degrees: the turn of its face slice's axis.
fn turn_of(rig: &Rig, pose: &Pose) -> f32 {
    let (a, b) = (rig.bars[rig.face].axis(), pose.bars[rig.face].axis());
    (a.x * b.y - a.y * b.x).atan2(a.dot(b)).to_degrees()
}

/// `a` blended `t` of the way into `b` with the whole-mark turn eased as a turn: each pose is turned back upright, the
/// two blend there, and the blend turns by the eased angle. A straight blend of two turned poses cuts the corner and
/// draws the slices closer than either pose does (Scout's 25 degree rest into an upright state lost a tenth of the gap).
fn turning_lerp(rig: &Rig, a: &Pose, b: &Pose, t: f32) -> Pose {
    let (ta, tb) = (turn_of(rig, a), turn_of(rig, b));
    let d = (tb - ta + 540.0).rem_euclid(360.0) - 180.0;
    turned(turned(a.clone(), -ta).lerp(&turned(b.clone(), -tb), t), ta + d * t)
}

/// The idle blink (docs/design/pilot-modes.md): the lid dips over ~95 ms, rests ~33 ms, opens
/// over ~132 ms with a small overshoot; blinks land 1.6 to 4.4 s apart, a share of them doubled
/// ~320 ms on. #388: idle only, and a light dip (LID_MIN), never the state cue.
pub const BLINK_MS: f32 = 260.0;
/// The lid is down this long after a blink starts.
pub const BLINK_CLOSE_MS: f32 = 95.0;
/// ... and held this long before it opens.
pub const BLINK_HOLD_MS: f32 = 33.0;
/// The eye's height share at the bottom of a blink: a dip to ~40 %, not a close.
pub const LID_MIN: f32 = 0.42;
/// The second blink of a double starts this long after the first.
pub const BLINK_DOUBLE_MS: f32 = 320.0;
/// The rest between blinks: every gap inside this span, different for each mark and blink.
pub const BLINK_GAP: (f32, f32) = (1600.0, 4400.0);
/// The rhythm's length in blinks before it loops.
const BLINK_CYCLE: usize = 8;

fn blink_key(rig: &Rig, i: usize) -> u64 {
    (rig.spec.clock_key() ^ ((i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x68bc_21eb))
        .wrapping_mul(0xff51_afd7_ed55_8ccd)
}

/// The rest before blink `i` of the rhythm: 1.6 to 4.4 s in tenths, keyed on the Pilot's clock (its id), not the look's seed.
pub(super) fn blink_gap_ms(rig: &Rig, i: usize) -> f32 {
    BLINK_GAP.0 + ((blink_key(rig, i) >> 40) % 29) as f32 * 100.0
}

/// True when blink `i` carries a second one [`BLINK_DOUBLE_MS`] later (about one in five).
pub(super) fn blink_is_double(rig: &Rig, i: usize) -> bool {
    (blink_key(rig, i) >> 20) % 5 == 1
}

/// Lid openness `tau` ms into one blink (0 = shut, 1 = open; the open swing passes slightly past 1,
/// the ~6 % overshoot of the Grok Bot envelope).
pub fn lid_openness(tau: f32) -> f32 {
    if tau < BLINK_CLOSE_MS {
        return 1.0 - (1.0 - LID_MIN) * smoothstep(tau / BLINK_CLOSE_MS);
    }
    let tau = tau - BLINK_CLOSE_MS - BLINK_HOLD_MS;
    if tau < 0.0 {
        return LID_MIN;
    }
    if tau < BLINK_MS - BLINK_CLOSE_MS - BLINK_HOLD_MS {
        let x = tau / (BLINK_MS - BLINK_CLOSE_MS - BLINK_HOLD_MS);
        return LID_MIN + (1.0 - LID_MIN) * crate::motion::Curve::Overshoot.apply(x);
    }
    1.0
}

/// The lid at `t_ms`, whether a blink is running, and (while open) how long until the next one: the
/// same plan [`gaze_plan`] gives the eyes' looks, so a mark asks for frames only while a blink runs
/// and wakes itself once for the next.
pub fn blink_plan(rig: &Rig, t_ms: f32) -> (f32, bool, f32) {
    let mut offs = [0.0f32; BLINK_CYCLE];
    let mut at = 0.0f32;
    for (i, o) in offs.iter_mut().enumerate() {
        *o = at;
        at += blink_gap_ms(rig, i);
    }
    let t = (t_ms + rig.phase_ms * 11.0).rem_euclid(at);
    let mut next = f32::INFINITY;
    for (i, o) in offs.iter().enumerate() {
        let events = if blink_is_double(rig, i) { 2 } else { 1 };
        for s in 0..events {
            let e = o + s as f32 * BLINK_DOUBLE_MS;
            if t < e {
                next = next.min(e - t);
            } else if t - e < BLINK_MS {
                return (lid_openness(t - e), true, 0.0);
            } else {
                next = next.min(e + at - t);
            }
        }
    }
    (1.0, false, next)
}

/// The eye stadium squashed about its centre to `open` of its height (its width keeps): a lid.
pub fn lidded(e: &Capsule, open: f32) -> Capsule {
    let (lo, hi) = e.bounds();
    Capsule::stadium(e.centre(), hi.x - lo.x, (hi.y - lo.y) * open)
}

/// Rule breaks in a pose, empty when it is clean: bar count 2 to 8, every bar at
/// least 2:1, no two bars closer than `min_gap`, ink inside `limit` units of the box (0 for the
/// 48 box, 4 for the 56 unit export box).
pub fn violations(pose: &Pose, min_gap: f32, limit: f32) -> Vec<String> {
    let mut out = Vec::new();
    let bars = &pose.bars;
    if !(2..=8).contains(&bars.len()) {
        out.push(format!("{} bars", bars.len()));
    }
    for (i, b) in bars.iter().enumerate() {
        if b.length() < 2.0 * b.thickness() - 1e-3 {
            out.push(format!("bar {i} length {:.2} under twice its thickness {:.2}", b.length(), b.thickness()));
        }
        let (lo, hi) = b.bounds();
        if lo.x < -limit - 1e-3 || lo.y < -limit - 1e-3 || hi.x > 48.0 + limit + 1e-3 || hi.y > 48.0 + limit + 1e-3 {
            out.push(format!("bar {i} leaves the box: {lo:?} {hi:?}"));
        }
        for (j, o) in bars.iter().enumerate().skip(i + 1) {
            let g = b.gap(o);
            if g < min_gap - 1e-3 {
                out.push(format!("bars {i} and {j} {:.2} apart", g));
            }
        }
    }
    out
}
