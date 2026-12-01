//! #573: the squint test measures pixels. Every state's still is rasterised at 24 px (the 48 unit
//! box at half a pixel per unit): the bars filled, the eyes cut out as holes, each pixel on when at
//! least half of its 4 x 4 samples are ink. The masks are centred on their ink and compared by
//! intersection over union; two states whose masks overlap more than [`MAX_IOU`] read as one mark
//! at a squint, whatever their eyes do. The pairs are every pair of `State::ALL`, on every look.

use super::geom::{point_seg_dist, Capsule, P};
use super::spec::{MarkSpec, CENTRE};
use super::states::{pose_base, Pose, State};

/// The size the owner reads the Pilot at in a list.
pub const PX: usize = 24;
/// Samples per pixel side.
const SS: usize = 4;
/// Two masks overlapping more than this read as one silhouette.
pub const MAX_IOU: f32 = 0.80;

fn hit(c: &Capsule, q: P) -> bool {
    point_seg_dist(q, c.a, c.b) <= c.r
}

/// The `px` square mask of a pose: ink where a bar covers at least half the pixel and no eye cuts it.
pub fn mask_at(pose: &Pose, px: usize) -> Vec<bool> {
    let unit = 48.0 / px as f32;
    let mut out = vec![false; px * px];
    for y in 0..px {
        for x in 0..px {
            let mut ink = 0;
            for j in 0..SS {
                for i in 0..SS {
                    let q = P { x: (x as f32 + (i as f32 + 0.5) / SS as f32) * unit, y: (y as f32 + (j as f32 + 0.5) / SS as f32) * unit };
                    if pose.bars.iter().any(|b| hit(b, q)) && !pose.eyes.iter().any(|e| hit(e, q)) {
                        ink += 1;
                    }
                }
            }
            out[y * px + x] = 2 * ink >= SS * SS;
        }
    }
    out
}

/// Pilot `spec` at rest as the painter draws it (`paint::moving`): its idle still at the fill scale.
pub fn resting(spec: &MarkSpec, px: usize) -> Vec<bool> {
    let rig = spec.rig();
    let k = super::paint::fill_scale(&rig);
    let sc = |c: Capsule| Capsule::new(CENTRE.add(c.a.sub(CENTRE).mul(k)), CENTRE.add(c.b.sub(CENTRE).mul(k)), c.r * k);
    let p = still(spec, State::Idle);
    mask_at(&Pose { bars: p.bars.into_iter().map(sc).collect(), eyes: p.eyes.map(sc) }, px)
}

/// Intersection over union of two masks after moving b's ink centre onto a's (whole pixels).
pub fn iou(a: &[bool], b: &[bool]) -> f32 {
    let px = (a.len() as f32).sqrt().round() as usize;
    let centre = |m: &[bool]| {
        let (mut sx, mut sy, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for (i, _) in m.iter().enumerate().filter(|(_, v)| **v) {
            sx += (i % px) as f32;
            sy += (i / px) as f32;
            n += 1.0;
        }
        (sx / n.max(1.0), sy / n.max(1.0))
    };
    let ((ax, ay), (bx, by)) = (centre(a), centre(b));
    let (dx, dy) = ((ax - bx).round() as i32, (ay - by).round() as i32);
    let at = |m: &[bool], x: i32, y: i32| (0..px as i32).contains(&x) && (0..px as i32).contains(&y) && m[y as usize * px + x as usize];
    let (mut both, mut any) = (0, 0);
    for y in -(px as i32)..2 * px as i32 {
        for x in -(px as i32)..2 * px as i32 {
            let (p, q) = (at(a, x, y), at(b, x - dx, y - dy));
            both += (p && q) as u32;
            any += (p || q) as u32;
        }
    }
    both as f32 / any.max(1) as f32
}

fn still(spec: &MarkSpec, st: State) -> Pose {
    pose_base(&spec.rig(), st, 0.0, true)
}

/// The instrument's controls: a pose against itself scores 1, against its own quarter turn far
/// under the bar, and a pair told apart only by the eyes scores over it (the eyes are 2 to 3 px).
#[test]
fn the_pixel_squint_has_controls() {
    let spec = MarkSpec::from_seed(0);
    let idle = still(&spec, State::Idle);
    assert_eq!(iou(&mask_at(&idle, PX), &mask_at(&idle, PX)), 1.0);
    let read = still(&spec, State::Reading);
    let quarter = Pose { bars: read.bars.iter().map(|b| b.rotate(super::spec::CENTRE, 90.0)).collect(), eyes: read.eyes.map(|e| e.rotate(super::spec::CENTRE, 90.0)) };
    let turned = iou(&mask_at(&read, PX), &mask_at(&quarter, PX));
    assert!(turned < 0.6, "a quarter turn scores {turned}");
    let eyes_only = Pose { bars: idle.bars.clone(), eyes: still(&spec, State::Searching).eyes };
    let e = iou(&mask_at(&idle, PX), &mask_at(&eyes_only, PX));
    assert!(e > MAX_IOU, "another eye shape alone scores {e}: it would pass a pair");
}

/// #573 (owner review of PR 572): at 24 px every state is its own silhouette, on every look.
#[test]
fn every_state_is_its_own_silhouette_at_24_px() {
    use super::spec::LOOKS;
    let mut alike = Vec::new();
    for look in 0..LOOKS.len() as u64 {
        let spec = MarkSpec::from_seed(look);
        let masks: Vec<(State, Vec<bool>)> = State::ALL.iter().map(|&st| (st, mask_at(&still(&spec, st), PX))).collect();
        for (i, (sa, a)) in masks.iter().enumerate() {
            for (sb, b) in &masks[i + 1..] {
                let o = iou(a, b);
                if o > MAX_IOU {
                    alike.push(format!("{} {sa:?}/{sb:?} {o:.2}", LOOKS[look as usize].name));
                }
            }
        }
    }
    assert!(alike.is_empty(), "{} pairs share a silhouette at 24 px (overlap over {MAX_IOU}): {alike:#?}", alike.len());
}
