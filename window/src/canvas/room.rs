//! Where there is room on a drawing, and how an arrow gets from one shape to another without going through what lies between.
//! Only boxes and numbers: nothing here knows what they are.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::ops::Range;

use stencil_canvas::geom::DRect;
use stencil_math::DVec2;

/// So much stays between what is put there and what was there.
pub const GAP: f64 = 60.0;
/// Two that only touch cover nothing.
const TOUCHES: f64 = 1.0;
/// So far an arrow stays from what it goes round.
pub const ROUND: f64 = 24.0;
/// After so many places nothing near is free.
const TRIES: usize = 1_000;
/// Of more than this one goes past all at once.
const FEW: usize = 8;
/// Two that are nearer to each other than this look like one line.
pub const ALONG: f64 = 11.0;
/// A corner is worth so much way.
const CORNER: f64 = 80.0;
/// Round more than this no way is looked for: the window waits for it.
const MOST: usize = 60;
/// And round more parts of other arrows than this none either, or after it met some so often: then it shares a way.
const LEGS: usize = 24;
const OFTEN: usize = 8;

pub fn cover(a: &DRect, b: &DRect) -> bool {
    let it = a.intersect(b);
    it.w > TOUCHES && it.h > TOUCHES
}

/// By how far it is, and then as they came.
#[derive(PartialEq)]
struct Near(f64, usize);
impl Eq for Near {}
impl PartialOrd for Near {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Near {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}

/// The nearest place where nothing is in the way, or where it was to be when nothing is there. `there`: what is in the way in an
/// area. From each of that it goes on to its four sides, so that of a large drawing only what is near counts. `may`: what else
/// a place has to be, and `inside`: where it is that.
pub fn nearest(
    want: DVec2,
    size: DVec2,
    there: impl Fn(&DRect) -> Vec<DRect>,
    may: impl Fn(DVec2) -> bool,
    inside: Option<DRect>,
) -> Option<DVec2> {
    let at = |it: DVec2| DRect::from_origin_size(it, size.into());
    if may(want) && there(&at(want)).is_empty() {
        return Some(want);
    }
    let key = |it: DVec2| ((it.x * 4.0).round() as i64, (it.y * 4.0).round() as i64);
    let (mut next, mut places) = (BinaryHeap::from([Reverse(Near(0.0, 0))]), vec![want]);
    let mut known = HashSet::from([key(want)]);
    for _ in 0..TRIES {
        let Reverse(Near(_, n)) = next.pop()?;
        let is = places[n];
        let (mut past, may) = (there(&at(is).outset(GAP - TOUCHES)), may(is));
        if past.is_empty() && may {
            return Some(is);
        }
        if past.len() > FEW {
            past = past.into_iter().reduce(|a, b| a.union(&b)).into_iter().collect();
        }
        past.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let past = past.iter().flat_map(|it| {
            [
                DVec2::new(it.right() + GAP, is.y),
                DVec2::new(is.x, it.bottom() + GAP),
                DVec2::new(it.x - GAP - size.x, is.y),
                DVec2::new(is.x, it.y - GAP - size.y),
            ]
        });
        let inside = inside.filter(|_| !may).into_iter().flat_map(|it| {
            let near = is.clamp(it.origin(), (it.max() - size).max(it.origin()));
            [DVec2::new(near.x, is.y), DVec2::new(is.x, near.y)]
        });
        for place in past.chain(inside).filter(|it| known.insert(key(*it))) {
            next.push(Reverse(Near(place.distance(want), places.len())));
            places.push(place);
        }
    }
    None
}

/// What of the line from one to the other goes through it.
pub fn part(from: DVec2, to: DVec2, it: &DRect) -> Option<(DVec2, DVec2)> {
    let it = it.outset(-TOUCHES);
    if it.w <= 0.0 || it.h <= 0.0 {
        return None;
    }
    let (by, mut first, mut last) = (to - from, 0.0_f64, 1.0_f64);
    for (from, by, low, high) in [(from.x, by.x, it.x, it.right()), (from.y, by.y, it.y, it.bottom())] {
        if by.abs() < 1e-9 {
            if from <= low || from >= high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - from) / by, (high - from) / by);
        (first, last) = (first.max(a.min(b)), last.min(a.max(b)));
    }
    (first < last).then(|| (from + by * first, from + by * last))
}

pub fn crosses(from: DVec2, to: DVec2, it: &DRect) -> bool {
    part(from, to, it).is_some()
}

/// What an arrow leads from and to: the boxes, and the spots in them that it aims at.
pub struct Ends {
    pub boxes: [DRect; 2],
    pub aims: [DVec2; 2],
}

impl Ends {
    /// Its own boxes, but not one that has the other on it.
    fn own(&self) -> [Option<DRect>; 2] {
        [0, 1].map(|n| Some(self.boxes[n]).filter(|it| !it.contains(self.aims[1 - n])))
    }

    /// Only its first part may be in the box that it leaves, and only its last in the one that it leads to, and both only when
    /// they aim into it. From a spot on the line of a box it goes out, not across the box and not along the line.
    fn goes_back(&self, a: DVec2, b: DVec2) -> bool {
        let own = self.own();
        [a, b].into_iter().enumerate().any(|(n, end)| {
            let Some(it) = own[n] else { return false };
            let inside = it.outset(-TOUCHES);
            let along = part(a, b, &it.outset(2.0 * TOUCHES)).is_some_and(|(a, b)| a.distance(b) > 2.0 * TOUCHES);
            along && !(inside.contains(self.aims[n]) && inside.contains(end))
        })
    }

    /// So near to its own boxes, or in them.
    fn is_at(&self, at: DVec2, air: f64) -> bool {
        self.own().iter().flatten().any(|it| it.outset(air).contains(at))
    }

    /// Its corners are good for where its boxes were. Now it is slanted, or goes over one of these.
    pub fn is_astray(&self, way: &[DVec2]) -> bool {
        let slanted = |a: DVec2, b: DVec2| (a - b).abs().min_element() > TOUCHES;
        way.windows(2).any(|it| slanted(it[0], it[1]) || self.goes_back(it[0], it[1]))
            || way.iter().skip(1).rev().skip(1).any(|it| self.is_at(*it, -TOUCHES))
    }
}

/// What a way between two rows is asked about.
pub struct There<'a> {
    /// What the line from one place to another goes through.
    pub on: &'a dyn Fn(DVec2, DVec2) -> Vec<DRect>,
    pub inside: &'a dyn Fn(&DRect) -> Vec<DRect>,
    /// The parts of other arrows in an area: the level ones, or the upright ones.
    pub legs: &'a dyn Fn(&DRect, bool) -> Vec<DRect>,
}

/// Where an arrow turns between a box and one in a row below or above it: out of the middle of the one, across between the rows,
/// and into the middle of the other. Where they are in no two rows it is the same between two columns. Nothing where there is no
/// room for that, or only along another arrow. Each question is asked once, however far apart the two are.
pub fn turns(boxes: &[DRect; 2], there: &There) -> Option<[DVec2; 2]> {
    let turned = |it: &DRect| DRect { x: it.y, y: it.x, w: it.h, h: it.w };
    let gap = |[a, b]: &[DRect; 2]| (a.bottom().min(b.bottom()), a.y.max(b.y));
    let rows = |it: &[DRect; 2]| Some(gap(it)).filter(|(from, to)| to - from >= ROUND);
    let is_turned = rows(boxes).is_none();
    let flip = |it: &DRect| if is_turned { turned(it) } else { *it };
    let point = |x: f64, y: f64| if is_turned { DVec2::new(y, x) } else { DVec2::new(x, y) };
    let [a, b] = boxes.each_ref().map(flip);
    let (mut from, mut to) = rows(&[a, b])?;
    let at = [a.center().x, b.center().x];
    let (left, wide) = (at[0].min(at[1]), (at[0] - at[1]).abs());
    if wide < ROUND {
        return None;
    }
    // It leaves the upper one only as far as nothing is in its way there, and comes to the lower one only after that.
    let (upper, lower) = if a.y < b.y { (at[0], at[1]) } else { (at[1], at[0]) };
    let met = |x: f64, from: f64, to: f64| {
        let legs = (there.legs)(&flip(&DRect { x, y: from, w: 0.0, h: to - from }.outset(ALONG)), is_turned);
        [(there.on)(point(x, from), point(x, to)), legs].concat().iter().map(flip).collect::<Vec<_>>()
    };
    to = met(upper, from, to).iter().map(|it| it.y).fold(to, f64::min);
    if to - from < ROUND {
        return None;
    }
    from = met(lower, from, to).iter().map(DRect::bottom).fold(from, f64::max);
    if to - from < ROUND {
        return None;
    }
    let area = DRect { x: left, y: from, w: wide, h: to - from };
    let mut its: Vec<_> = (there.inside)(&flip(&area)).iter().map(flip).collect();
    its.sort_by(|a, b| a.y.total_cmp(&b.y));
    let (mut free, mut begins) = (vec![], from);
    for (top, bottom) in its.iter().map(|it| (it.y, it.bottom())).chain([(to, to)]) {
        if top - begins >= ROUND {
            free.push((begins, top));
        }
        begins = begins.max(bottom);
    }
    free.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
    // In the middle between the rows, and beside that when another one goes there.
    let lanes = free.into_iter().flat_map(|(from, to)| {
        let (middle, most) = (f64::midpoint(from, to), ((to - from) / 2.0 - ROUND / 2.0) / ROUND);
        let beside = (1..=most as usize).flat_map(move |n| [-1.0, 1.0].map(|by| middle + by * n as f64 * ROUND));
        [middle].into_iter().chain(beside)
    });
    let legs: Vec<_> = (there.legs)(&flip(&area.outset(ALONG)), !is_turned).iter().map(|it| flip(it).y).collect();
    let mut lanes = lanes.filter(|y| legs.iter().all(|it| (it - y).abs() >= ALONG));
    lanes.next().map(|y| at.map(|x| point(x, y)))
}

/// Is this part of a way level. Nothing: it slants, and nothing runs along it.
pub fn is_level(a: DVec2, b: DVec2) -> Option<bool> {
    let by = (a - b).abs();
    (by.min_element() < 0.5).then_some(by.y < 0.5)
}

/// The corners of a way from the one to the other. None when the straight one is free. `there`: what the line from one place to
/// another goes through, and `along`: the parts of other arrows that it would run along. Only what a way met is gone round, so
/// of a large drawing little is looked at. Nothing: there is no such way.
pub fn way(
    ends: &Ends,
    there: impl Fn(DVec2, DVec2) -> Vec<DRect>,
    along: impl Fn(DVec2, DVec2) -> Vec<DRect>,
) -> Option<Vec<DVec2>> {
    let (mut known, mut legs, mut corners, mut often) = (vec![], vec![], vec![], 0);
    while known.len() <= MOST {
        let all = [vec![ends.aims[0]], corners.clone(), vec![ends.aims[1]]].concat();
        let met = all.windows(2).flat_map(|it| there(it[0], it[1])).filter(|it| !known.contains(it));
        let met: Vec<_> = met.collect();
        let looks = often < OFTEN && legs.len() < LEGS;
        let ran = all.windows(2).filter(|_| looks).flat_map(|it| along(it[0], it[1])).filter(|it| !legs.contains(it));
        let ran: Vec<_> = ran.collect();
        if met.is_empty() && ran.is_empty() {
            return Some(corners);
        }
        often += usize::from(!ran.is_empty());
        known.extend(met);
        legs.extend(ran);
        legs.truncate(LEGS);
        // Better between two that are close to each other than along another arrow.
        let ways: [(&[DRect], bool); 4] = [(&legs, false), (&legs, true), (&[], false), (&[], true)];
        let ways = &ways[if legs.is_empty() { 2 } else { 0 }..];
        corners = ways.iter().find_map(|(legs, narrow)| past(ends, &known, legs, *narrow))?;
    }
    None
}

/// The shortest way that is level or upright everywhere and goes past all of these. `narrow`: also through the middle between
/// two that are close to each other. That is for when nothing else leads there. `legs`: along these it does not go.
fn past(ends: &Ends, there: &[DRect], legs: &[DRect], narrow: bool) -> Option<Vec<DVec2>> {
    let [start, end] = ends.aims;
    let all: Vec<_> = there.iter().chain(&ends.boxes).collect();
    let turns = if narrow { 2.0 * TOUCHES } else { ROUND / 2.0 };
    let legs: Vec<_> = legs.iter().map(|it| (it.h < 0.5, *it)).collect();
    // Beside another arrow, on both sides. Close to a box the head of an arrow would have no room for its line.
    let beside = |level: bool| {
        let its = legs.iter().filter(move |it| it.0 == level).map(move |it| if level { it.1.y } else { it.1.x });
        its.flat_map(|at| [at - ROUND / 2.0, at + ROUND / 2.0])
    };
    let lines = |aims: [f64; 2], level: bool, sides: &dyn Fn(&DRect) -> [f64; 2]| {
        let between = |a: &DRect| {
            let from = sides(a)[1];
            let to = all.iter().map(|it| sides(it)[0]).filter(|to| *to > from && *to < from + 2.0 * ROUND);
            to.map(|to| (from + to) / 2.0).collect::<Vec<_>>()
        };
        let middles = all.iter().filter(|_| narrow).flat_map(|it| between(it));
        let past = all.iter().flat_map(|it| sides(&it.outset(ROUND)));
        let is_close = |line: f64| {
            all.iter().any(|it| {
                let [from, to] = sides(&it.outset(ROUND));
                line > from + 0.5 && line < to - 0.5
            })
        };
        let beside = beside(level).filter(|it| narrow || !is_close(*it));
        let mut all = aims.to_vec();
        for line in past.chain(middles).chain(beside) {
            if all.iter().all(|it| (it - line).abs() >= 0.5) {
                all.push(line);
            }
        }
        all.sort_by(f64::total_cmp);
        all
    };
    let xs = lines([start.x, end.x], false, &|it| [it.x, it.right()]);
    let ys = lines([start.y, end.y], true, &|it| [it.y, it.bottom()]);
    let find = |all: &[f64], it: f64| all.iter().position(|one| (one - it).abs() < 0.5);
    let point = |(x, y): (usize, usize)| DVec2::new(xs[x], ys[y]);
    let (first, last) = ((find(&xs, start.x)?, find(&ys, start.y)?), (find(&xs, end.x)?, find(&ys, end.y)?));
    let shut = Shut::new([&xs, &ys], there, &legs);
    // By place and by whether it came there from the side: a corner costs.
    let wide = xs.len();
    let number = |((x, y), side): At| (y * wide + x) * 2 + usize::from(side);
    let mut best = vec![(f64::INFINITY, None::<At>); wide * ys.len() * 2];
    // No way from there is shorter than this.
    let left = |((x, y), side): At| {
        let by = (end - point((x, y))).abs();
        let turns = if side { y != last.1 } else { x != last.0 };
        by.x + by.y + if turns { CORNER } else { 0.0 }
    };
    let (mut next, mut all): (BinaryHeap<Reverse<Near>>, Vec<(At, f64)>) = Default::default();
    for side in [true, false] {
        best[number((first, side))] = (0.0, None);
        next.push(Reverse(Near(left((first, side)), all.len())));
        all.push(((first, side), 0.0));
    }
    while let Some(Reverse(Near(_, n))) = next.pop() {
        let (is, far) = all[n];
        if best[number(is)].0 < far {
            continue;
        }
        if is.0 == last {
            let mut corners = vec![];
            let (mut at, mut side) = (is, is.1);
            while let Some(before) = best[number(at)].1 {
                if before.1 != side && before.0 != first {
                    corners.push(point(before.0));
                }
                (at, side) = (before, before.1);
            }
            corners.reverse();
            return Some(corners);
        }
        let (x, y) = is.0;
        let steps = [
            (x + 1 < wide && !shut.level[y * wide + x]).then(|| ((x + 1, y), true)),
            x.checked_sub(1).filter(|x| !shut.level[y * wide + x]).map(|x| ((x, y), true)),
            (y + 1 < ys.len() && !shut.upright[y * wide + x]).then(|| ((x, y + 1), false)),
            y.checked_sub(1).filter(|y| !shut.upright[y * wide + x]).map(|y| ((x, y), false)),
        ];
        for to in steps.into_iter().flatten() {
            let (a, b) = (point(is.0), point(to.0));
            let far = far + a.distance(b) + if to.1 == is.1 { 0.0 } else { CORNER };
            if far >= best[number(to)].0 {
                continue;
            }
            // Before it turns there is room for its head.
            let turns_there = to.1 != is.1 && ends.is_at(a, turns);
            if turns_there || ends.goes_back(a, b) {
                continue;
            }
            best[number(to)] = (far, Some(is));
            next.push(Reverse(Near(far + left(to), all.len())));
            all.push((to, far));
        }
    }
    None
}

/// A place by its lines, and whether one came there from the side.
type At = ((usize, usize), bool);

/// From which places no way leads on to the right, and from which none leads down. Each box and each arrow is looked at once,
/// and not again for each step past it.
struct Shut {
    level: Vec<bool>,
    upright: Vec<bool>,
}

impl Shut {
    fn new([xs, ys]: [&[f64]; 2], there: &[DRect], legs: &[(bool, DRect)]) -> Self {
        let mut is = Self { level: vec![false; xs.len() * ys.len()], upright: vec![false; xs.len() * ys.len()] };
        // The lines in here, and the parts between two lines that have some of it.
        let lines =
            |all: &[f64], from: f64, to: f64| all.partition_point(|it| *it <= from)..all.partition_point(|it| *it < to);
        let parts = |all: &[f64], from: f64, to: f64| {
            all.partition_point(|it| *it <= from).saturating_sub(1)
                ..all.partition_point(|it| *it < to).min(all.len() - 1)
        };
        for it in there.iter().map(|it| it.outset(-TOUCHES)).filter(|it| it.w > 0.0 && it.h > 0.0) {
            is.shuts(true, lines(ys, it.y, it.bottom()), parts(xs, it.x, it.right()), xs.len());
            is.shuts(false, lines(xs, it.x, it.right()), parts(ys, it.y, it.bottom()), xs.len());
        }
        // Just so near is along it too.
        for (level, it) in legs.iter().map(|it| (it.0, it.1.outset(ALONG + 1e-6))) {
            if level {
                is.shuts(true, lines(ys, it.y, it.bottom()), parts(xs, it.x, it.right()), xs.len());
            } else {
                is.shuts(false, lines(xs, it.x, it.right()), parts(ys, it.y, it.bottom()), xs.len());
            }
        }
        is
    }

    fn shuts(&mut self, level: bool, lines: Range<usize>, parts: Range<usize>, wide: usize) {
        for line in lines {
            for part in parts.clone() {
                if level {
                    self.level[line * wide + part] = true;
                } else {
                    self.upright[part * wide + line] = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> DRect {
        DRect { x, y, w, h }
    }

    fn of<'a>(there: &'a [DRect]) -> impl Fn(&DRect) -> Vec<DRect> + 'a {
        |area| there.iter().filter(|it| cover(it, area)).copied().collect()
    }

    #[test]
    fn it_stays_where_it_covers_nothing_and_goes_to_the_nearest_room_else() {
        let there = [rect(0.0, 0.0, 200.0, 100.0), rect(300.0, 0.0, 200.0, 100.0)];
        let size = DVec2::new(100.0, 100.0);
        let place = |x: f64, y: f64| nearest(DVec2::new(x, y), size, of(&there), |_| true, None).unwrap();
        assert_eq!(place(200.0, 0.0), DVec2::new(200.0, 0.0), "side by side is no harm");
        assert_eq!(place(180.0, 20.0), DVec2::new(180.0, 160.0), "between them is too little room");
        assert_eq!(place(480.0, 0.0), DVec2::new(560.0, 0.0));
        let only_left = nearest(DVec2::new(480.0, 0.0), size, of(&there), |it| it.x < 0.0, None).unwrap();
        assert_eq!(only_left, DVec2::new(-160.0, 0.0));
    }

    /// Nothing lies there, and still it may not be: then it goes to where it may.
    #[test]
    fn it_goes_inside_when_it_has_to_be_there() {
        let (all, size) = (rect(0.0, 0.0, 800.0, 500.0), DVec2::new(180.0, 100.0));
        let may = |at: DVec2| all.contains_rect(&rect(at.x, at.y, size.x, size.y));
        let place =
            |x: f64, y: f64, there: &[DRect]| nearest(DVec2::new(x, y), size, of(there), may, Some(all.outset(-40.0)));
        assert_eq!(place(700.0, 450.0, &[]), Some(DVec2::new(580.0, 360.0)));
        assert_eq!(place(620.0, 100.0, &[]), Some(DVec2::new(620.0, 100.0)), "it is good as it is");
        assert_eq!(place(700.0, 100.0, &[rect(500.0, 0.0, 300.0, 180.0)]), Some(DVec2::new(580.0, 240.0)));
        assert_eq!(place(0.0, 0.0, &[all]), None, "there is no room");
    }

    /// Also in the middle of a thousand it is found at once, and also when it is as large as fifty of them.
    #[test]
    fn there_is_room_near_a_thousand() {
        let there: Vec<_> =
            (0..1_000).map(|n| rect(f64::from(n % 40) * 240.0, f64::from(n / 40) * 160.0, 180.0, 100.0)).collect();
        for size in [DVec2::new(180.0, 100.0), DVec2::new(1_400.0, 1_100.0)] {
            let is = nearest(DVec2::new(4_800.0, 1_900.0), size, of(&there), |_| true, None).unwrap();
            assert!(!there.iter().any(|it| cover(it, &rect(is.x, is.y, size.x, size.y))), "{is:?}");
        }
    }

    #[test]
    fn a_line_has_only_a_part_of_it_in_an_area() {
        let area = rect(100.0, 100.0, 100.0, 100.0);
        let is = part(DVec2::new(0.0, 150.0), DVec2::new(400.0, 150.0), &area);
        assert_eq!(is, Some((DVec2::new(101.0, 150.0), DVec2::new(199.0, 150.0))));
        assert_eq!(part(DVec2::new(0.0, 100.0), DVec2::new(400.0, 100.0), &area), None, "along its edge");
        assert_eq!(part(DVec2::new(0.0, 0.0), DVec2::new(90.0, 400.0), &area), None);
    }

    /// Boxes as somebody may have laid them, near and far, and none on another. It leads from any spot of one to any of another.
    #[test]
    fn a_way_goes_through_nothing_and_not_back_through_its_own_ends() {
        let mut luck = 7_u64;
        let mut next = |most: u64| {
            luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((luck >> 33) % most) as f64
        };
        let mut ways = 0;
        for n in 0..3_000 {
            // In line with each other, and as it comes.
            let step = [10, 1][n % 2];
            let mut place = |most: u64| next(most / step) * step as f64;
            let mut all: Vec<DRect> = vec![];
            while all.len() < 7 {
                let it = rect(place(1_100), place(700), 60.0 + place(140), 60.0 + place(80));
                if !all.iter().any(|other| cover(other, &it.outset(6.0))) {
                    all.push(it);
                }
            }
            let ([from, to], between) = ([all[0], all[1]], &all[2..]);
            let aims = [from, to].map(|it| it.origin() + DVec2::new(next(5), next(5)) / 4.0 * (it.max() - it.origin()));
            let ends = Ends { boxes: [from, to], aims };
            let there = |a, b| between.iter().filter(|it| crosses(a, b, it)).copied().collect::<Vec<_>>();
            let corners =
                way(&ends, there, |_, _| vec![]).unwrap_or_else(|| panic!("from {from:?} to {to:?} past {between:?}"));
            let all = [vec![aims[0]], corners.clone(), vec![aims[1]]].concat();
            let legs: Vec<_> = all.windows(2).map(|it| (it[0], it[1])).collect();
            assert!(legs.iter().all(|(a, b)| there(*a, *b).is_empty()), "{all:?} through {between:?}");
            if corners.is_empty() {
                continue;
            }
            ways += 1;
            assert!(legs.iter().all(|(a, b)| a.x == b.x || a.y == b.y), "{all:?}");
            let (first, last) = (legs[1..].iter(), legs[..legs.len() - 1].iter());
            assert!(!first.clone().any(|(a, b)| crosses(*a, *b, &from)), "{all:?} back through {from:?}");
            assert!(!last.clone().any(|(a, b)| crosses(*a, *b, &to)), "{all:?} back through {to:?}");
            for own in [from, to] {
                let tight =
                    between.iter().chain([&from, &to]).any(|it| *it != own && cover(it, &own.outset(2.0 * ROUND)));
                let own = own.outset(if tight { 1.5 } else { 10.0 });
                assert!(!corners.iter().any(|it| own.contains(*it)), "{all:?} turns at {own:?}");
            }
            assert!(!ends.is_astray(&all), "{all:?} along {from:?} or {to:?}");
        }
        assert!(ways > 500, "{ways} ways with corners");
    }

    #[test]
    fn an_arrow_goes_round_what_lies_between() {
        let boxes = [rect(0.0, 0.0, 100.0, 100.0), rect(600.0, 0.0, 100.0, 100.0)];
        let ends = Ends { boxes, aims: boxes.map(|it| it.center()) };
        let past = |there: &[DRect], legs: &[DRect]| {
            let along = |a, b| {
                let area = DRect::from_corners(a, b).outset(ALONG);
                let its = legs.iter().filter(|it| is_level(a, b) == Some(it.h == 0.0) && it.touches(&area));
                its.copied().collect::<Vec<_>>()
            };
            way(&ends, |a, b| there.iter().filter(|it| crosses(a, b, it)).copied().collect::<Vec<_>>(), along)
        };
        let way = |there: &[DRect]| past(there, &[]);
        assert_eq!(way(&[]), Some(vec![]), "straight on");
        assert_eq!(way(&[rect(300.0, 200.0, 100.0, 100.0)]), Some(vec![]));
        assert_eq!(way(&[rect(-20.0, -20.0, 140.0, 140.0)]), None, "nothing leads out of there");
        // The second is met only on the way round the first.
        let between = [rect(300.0, -50.0, 100.0, 200.0), rect(300.0, 160.0, 100.0, 100.0)];
        let corners = way(&between).unwrap();
        assert!(!corners.is_empty());
        let all: Vec<_> = [vec![ends.aims[0]], corners, vec![ends.aims[1]]].concat();
        for it in all.windows(2) {
            assert!(it[0].x == it[1].x || it[0].y == it[1].y, "{all:?}");
            assert!(!between.iter().any(|one| crosses(it[0], it[1], one)), "{all:?}");
        }
    }

    /// Across in the middle of what is free between the rows, and level with that where another one went.
    #[test]
    fn between_two_rows_an_arrow_turns_twice() {
        let boxes = [rect(600.0, 0.0, 100.0, 100.0), rect(0.0, 300.0, 100.0, 100.0)];
        let way = |boxes: &[DRect; 2], there: &[DRect], legs: &[DRect]| {
            let on = |a, b| there.iter().filter(|it| crosses(a, b, it)).copied().collect::<Vec<_>>();
            let legs = |area: &DRect, level: bool| {
                let its = legs.iter().filter(|it| it.touches(area) && (it.h == 0.0) == level);
                its.copied().collect::<Vec<_>>()
            };
            let way = turns(boxes, &There { on: &on, inside: &of(there), legs: &legs });
            way.map(|it| it.map(|it| (it.x, it.y)))
        };
        let across = |y: f64| Some([(650.0, y), (50.0, y)]);
        assert_eq!(way(&boxes, &[], &[]), across(200.0));
        let [a, b] = boxes;
        assert_eq!(way(&[b, a], &[], &[]), Some([(50.0, 200.0), (650.0, 200.0)]), "and up again");
        assert_eq!(way(&boxes, &[rect(300.0, 0.0, 100.0, 200.0)], &[]), across(250.0), "a higher one");
        assert_eq!(way(&boxes, &[rect(300.0, 110.0, 100.0, 180.0)], &[]), None, "no room");
        assert_eq!(way(&boxes, &[rect(600.0, 160.0, 100.0, 40.0)], &[]), across(130.0), "under the first");
        assert_eq!(way(&boxes, &[rect(0.0, 200.0, 100.0, 40.0)], &[]), across(270.0), "over the second");
        // Where another one goes: across there, out of the first and into the second.
        let level = |y: f64| rect(200.0, y, 300.0, 0.0);
        assert_eq!(way(&boxes, &[], &[level(195.0)]), across(176.0));
        assert_eq!(way(&boxes, &[], &[level(195.0), level(170.0)]), across(224.0));
        assert_eq!(way(&boxes, &[], &[rect(652.0, 200.0, 0.0, 100.0)]), across(150.0));
        assert_eq!(way(&boxes, &[], &[rect(50.0, 100.0, 0.0, 100.0)]), across(250.0));
        let all: Vec<_> = (5..15).map(|n| level(f64::from(n) * 20.0)).collect();
        assert_eq!(way(&boxes, &[], &all), None, "each lane is taken");
        // In no two rows, but in two columns.
        let beside = [rect(0.0, 0.0, 100.0, 100.0), rect(300.0, 80.0, 100.0, 100.0)];
        assert_eq!(way(&beside, &[], &[]), Some([(200.0, 50.0), (200.0, 130.0)]));
        assert_eq!(way(&beside, &[], &[rect(200.0, 0.0, 0.0, 200.0)]), Some([(176.0, 50.0), (176.0, 130.0)]));
        assert_eq!(way(&[rect(0.0, 0.0, 100.0, 100.0), rect(110.0, 80.0, 100.0, 100.0)], &[], &[]), None);
    }

    /// What is marked once says of each step what the step itself would have asked, also just at the edge of something.
    #[test]
    fn what_is_shut_is_what_a_step_would_go_through() {
        let mut seed = 11_u64;
        let mut next = |of: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            f64::from(((seed >> 33) % of) as u32)
        };
        let mut met = [0; 2];
        for _ in 0..200 {
            let there: Vec<_> = (0..6).map(|_| rect(next(60), next(60), next(20), next(20))).collect();
            let legs: Vec<_> = (0..4).map(|n| (n % 2 == 0, next(60), next(60), next(30))).collect();
            let legs = legs
                .into_iter()
                .map(|(level, x, y, far)| (level, if level { rect(x, y, far, 0.0) } else { rect(x, y, 0.0, far) }));
            let legs: Vec<_> = legs.collect();
            let mut lines = || {
                let mut all: Vec<_> = (0..12).map(|_| next(80)).collect();
                all.sort_by(f64::total_cmp);
                all.dedup();
                all
            };
            let (xs, ys) = (lines(), lines());
            let shut = Shut::new([&xs, &ys], &there, &legs);
            for level in [true, false] {
                for (y, x) in (0..ys.len()).flat_map(|y| (0..xs.len()).map(move |x| (y, x))) {
                    let Some(to) =
                        (if level { xs.get(x + 1).map(|x| (*x, ys[y])) } else { ys.get(y + 1).map(|y| (xs[x], *y)) })
                    else {
                        continue;
                    };
                    let (a, b) = (DVec2::new(xs[x], ys[y]), DVec2::from(to));
                    let near = DRect::from_corners(a, b).outset(ALONG);
                    let along = legs.iter().any(|(is, leg)| *is == level && leg.touches(&near));
                    let is = if level { &shut.level } else { &shut.upright }[y * xs.len() + x];
                    assert_eq!(is, along || there.iter().any(|it| crosses(a, b, it)), "{a} to {b}: {there:?} {legs:?}");
                    met[usize::from(is)] += 1;
                }
            }
        }
        assert!(met.iter().all(|it| *it > 1_000), "or it proves nothing: {met:?}");
    }

    /// Where another one goes round the same box already, it goes beside that. When it met too many, it shares a way and still
    /// goes through no box.
    #[test]
    fn a_way_runs_along_no_other_arrow() {
        let boxes = [rect(0.0, 0.0, 100.0, 100.0), rect(600.0, 0.0, 100.0, 100.0)];
        let ends = Ends { boxes, aims: boxes.map(|it| it.center()) };
        let between = rect(300.0, -50.0, 100.0, 200.0);
        let there = |a, b| if crosses(a, b, &between) { vec![between] } else { vec![] };
        let goes = |legs: &[DRect]| {
            let along = |a, b| {
                let area = DRect::from_corners(a, b).outset(ALONG);
                let its = legs.iter().filter(|it| is_level(a, b) == Some(it.h == 0.0) && it.touches(&area));
                its.copied().collect::<Vec<_>>()
            };
            let corners = way(&ends, there, along).unwrap();
            let all = [vec![ends.aims[0]], corners, vec![ends.aims[1]]].concat();
            assert!(!all.windows(2).any(|it| crosses(it[0], it[1], &between)), "{all:?}");
            all.windows(2).map(|it| DRect::from_corners(it[0], it[1])).collect::<Vec<_>>()
        };
        let near = |all: &[DRect], leg: &DRect| {
            all.iter().any(|it| (it.h == 0.0) == (leg.h == 0.0) && leg.touches(&it.outset(ALONG)))
        };
        // Each new one keeps away from all that were there.
        let mut legs: Vec<DRect> = vec![];
        for n in 0..3 {
            let all = goes(&legs);
            assert!(!legs.iter().any(|it| near(&all, it)), "the way {n} along another: {all:?} and {legs:?}");
            // It is drawn from the edge of its box on.
            let outside = |it: &DRect| {
                let edge = |at: DVec2| {
                    let far = it.origin() + it.max() - at - at;
                    let own = boxes.iter().find(|it| it.contains(at));
                    own.map_or(at, |own| at + far.clamp(own.origin() - at, own.max() - at))
                };
                DRect::from_corners(edge(it.origin()), edge(it.max()))
            };
            legs.extend(all.iter().map(outside));
        }
        let all: Vec<_> = (-60..60).map(|n| rect(-500.0, f64::from(n) * 20.0, 2_000.0, 0.0)).collect();
        assert!(goes(&all).len() > 1, "one is found");
    }

    /// What somebody led is good until it does one of these.
    #[test]
    fn a_way_is_astray_when_it_goes_over_its_own_boxes() {
        let boxes = [rect(0.0, 0.0, 100.0, 100.0), rect(300.0, 300.0, 100.0, 100.0)];
        let is = |way: &[(f64, f64)]| {
            let way: Vec<_> = way.iter().map(|it| DVec2::new(it.0, it.1)).collect();
            Ends { boxes, aims: boxes.map(|it| it.center()) }.is_astray(&way)
        };
        assert!(!is(&[(50.0, 100.0), (50.0, 200.0), (350.0, 200.0), (350.0, 300.0)]));
        assert!(!is(&[(100.0, 50.0), (350.0, 50.0), (350.0, 300.0)]));
        assert!(is(&[(50.0, 100.0), (50.0, -80.0), (350.0, -80.0), (350.0, 300.0)]), "over the one that it leaves");
        assert!(is(&[(50.0, 100.0), (50.0, 500.0), (350.0, 500.0), (350.0, 300.0)]), "over the one that it leads to");
        assert!(is(&[(100.0, 50.0), (500.0, 50.0), (500.0, 350.0), (200.0, 350.0), (200.0, 320.0), (300.0, 320.0)]));
        assert!(is(&[(50.0, 50.0), (80.0, 50.0), (80.0, 350.0), (300.0, 350.0)]), "it turns in the one that it leaves");
        assert!(is(&[(100.0, 50.0), (200.0, 60.0), (200.0, 350.0), (300.0, 350.0)]), "it is slanted");
        assert!(is(&[(100.0, 0.0), (100.0, 350.0), (300.0, 350.0)]), "along the line of the one that it leaves");
    }
}
