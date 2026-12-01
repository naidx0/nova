//! Plane geometry for marks: points, capsules (a segment with round caps) and convex silhouettes.
//! Every shape in a mark is a capsule: the bars, and the eyes (a vertical stadium, a round dot or a
//! horizontal dash). Units are the 48 x 48 mark box, y down.

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

pub const fn p(x: f32, y: f32) -> P {
    P { x, y }
}

impl P {
    #[allow(clippy::should_implement_trait)] // inherent helper on a Copy point; the ops traits would change call sites
    pub fn add(self, o: P) -> P {
        p(self.x + o.x, self.y + o.y)
    }
    #[allow(clippy::should_implement_trait)] // inherent helper on a Copy point; the ops traits would change call sites
    pub fn sub(self, o: P) -> P {
        p(self.x - o.x, self.y - o.y)
    }
    #[allow(clippy::should_implement_trait)] // inherent helper on a Copy point; the ops traits would change call sites
    pub fn mul(self, k: f32) -> P {
        p(self.x * k, self.y * k)
    }
    pub fn dot(self, o: P) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    /// Unit vector at `deg` degrees, screen axes (y down): 0 points right, -90 points up.
    pub fn dir(deg: f32) -> P {
        let r = deg.to_radians();
        p(r.cos(), r.sin())
    }
    /// Rotated by `deg` degrees about `c` (positive turns clockwise on screen, as SVG `rotate`).
    pub fn rotate(self, c: P, deg: f32) -> P {
        let (s, k) = deg.to_radians().sin_cos();
        let d = self.sub(c);
        p(c.x + d.x * k - d.y * s, c.y + d.x * s + d.y * k)
    }
    pub fn lerp(self, o: P, t: f32) -> P {
        p(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
}

/// A segment `a` to `b` swept by a disc of radius `r`: a bar with round caps, or a dot when a == b.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub a: P,
    pub b: P,
    pub r: f32,
}

impl Capsule {
    pub fn new(a: P, b: P, r: f32) -> Self {
        Capsule { a, b, r }
    }
    /// A `w` x `h` stadium centred on `c`, upright in screen axes (vertical when h > w).
    pub fn stadium(c: P, w: f32, h: f32) -> Self {
        let r = w.min(h) / 2.0;
        if h >= w {
            let k = h / 2.0 - r;
            Capsule::new(p(c.x, c.y - k), p(c.x, c.y + k), r)
        } else {
            let k = w / 2.0 - r;
            Capsule::new(p(c.x - k, c.y), p(c.x + k, c.y), r)
        }
    }
    pub fn thickness(&self) -> f32 {
        2.0 * self.r
    }
    /// Length of the centre line.
    pub fn span(&self) -> f32 {
        self.b.sub(self.a).len()
    }
    /// Length tip to tip, caps included: what the rule "never shorter than twice its thickness" reads.
    pub fn length(&self) -> f32 {
        self.span() + 2.0 * self.r
    }
    pub fn centre(&self) -> P {
        self.a.lerp(self.b, 0.5)
    }
    pub fn area(&self) -> f32 {
        self.span() * 2.0 * self.r + PI * self.r * self.r
    }
    /// Unit direction a to b (x axis for a dot).
    pub fn axis(&self) -> P {
        let d = self.b.sub(self.a);
        let l = d.len();
        if l < 1e-6 {
            p(1.0, 0.0)
        } else {
            d.mul(1.0 / l)
        }
    }
    pub fn translate(&self, d: P) -> Self {
        Capsule::new(self.a.add(d), self.b.add(d), self.r)
    }
    pub fn rotate(&self, c: P, deg: f32) -> Self {
        Capsule::new(self.a.rotate(c, deg), self.b.rotate(c, deg), self.r)
    }
    /// Scales the tip to tip length by `f` about the centre, never below a dot.
    pub fn scale_length(&self, f: f32) -> Self {
        let c = self.centre();
        let u = self.axis();
        let half = ((self.length() * f - 2.0 * self.r) / 2.0).max(0.0);
        Capsule::new(c.sub(u.mul(half)), c.add(u.mul(half)), self.r)
    }
    /// Axis-aligned bounds (min, max) of the ink.
    pub fn bounds(&self) -> (P, P) {
        (
            p(self.a.x.min(self.b.x) - self.r, self.a.y.min(self.b.y) - self.r),
            p(self.a.x.max(self.b.x) + self.r, self.a.y.max(self.b.y) + self.r),
        )
    }
    /// Farthest ink point from `c`.
    pub fn reach(&self, c: P) -> f32 {
        self.a.sub(c).len().max(self.b.sub(c).len()) + self.r
    }
    /// Gap between the two inks (negative when they overlap).
    pub fn gap(&self, o: &Capsule) -> f32 {
        seg_dist(self.a, self.b, o.a, o.b) - self.r - o.r
    }
    /// True when `o` lies wholly inside this capsule (with `margin` to spare).
    pub fn contains(&self, o: &Capsule, margin: f32) -> bool {
        let inside = |q: P| point_seg_dist(q, self.a, self.b) + o.r + margin <= self.r;
        inside(o.a) && inside(o.b)
    }
    pub fn lerp(&self, o: &Capsule, t: f32) -> Self {
        Capsule::new(self.a.lerp(o.a, t), self.b.lerp(o.b, t), self.r + (o.r - self.r) * t)
    }
    /// Outline as a closed polygon: `k` segments per round cap (a circle of 2k for a dot).
    pub fn outline(&self, k: usize) -> Vec<P> {
        let k = k.max(2);
        let u = self.axis();
        let base = u.y.atan2(u.x);
        let mut out = Vec::with_capacity(2 * k + 2);
        // Cap round b: from +90 to -90 degrees about the axis; then round a.
        for (c, start) in [(self.b, base - PI / 2.0), (self.a, base + PI / 2.0)] {
            for i in 0..=k {
                let t = start + PI * i as f32 / k as f32;
                out.push(p(c.x + self.r * t.cos(), c.y + self.r * t.sin()));
            }
        }
        out
    }
}

pub fn point_seg_dist(q: P, a: P, b: P) -> f32 {
    let d = b.sub(a);
    let l2 = d.dot(d);
    let t = if l2 < 1e-12 { 0.0 } else { (q.sub(a).dot(d) / l2).clamp(0.0, 1.0) };
    q.sub(a.add(d.mul(t))).len()
}

/// Shortest distance between segments p1q1 and p2q2.
pub fn seg_dist(p1: P, q1: P, p2: P, q2: P) -> f32 {
    let cross = |a: P, b: P| a.x * b.y - a.y * b.x;
    let (r, s) = (q1.sub(p1), q2.sub(p2));
    let den = cross(r, s);
    if den.abs() > 1e-9 {
        let t = cross(p2.sub(p1), s) / den;
        let u = cross(p2.sub(p1), r) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            return 0.0;
        }
    }
    point_seg_dist(p1, p2, q2)
        .min(point_seg_dist(q1, p2, q2))
        .min(point_seg_dist(p2, p1, q1))
        .min(point_seg_dist(q2, p1, q1))
}

/// A convex outline the bars of a shape family fill: a circle or a convex polygon.
#[derive(Clone, Debug, PartialEq)]
pub enum Silhouette {
    Circle { c: P, r: f32 },
    Polygon(Vec<P>),
}

impl Silhouette {
    /// A regular polygon with `k` corners on a circle of radius `r` about `c`, the first at `deg`.
    pub fn regular(c: P, k: usize, r: f32, deg: f32) -> Self {
        Silhouette::Polygon((0..k).map(|i| c.add(P::dir(deg + 360.0 * i as f32 / k as f32).mul(r))).collect())
    }

    /// (min, max) of `n . x` over the shape.
    pub fn extent(&self, n: P) -> (f32, f32) {
        match self {
            Silhouette::Circle { c, r } => (n.dot(*c) - r, n.dot(*c) + r),
            Silhouette::Polygon(v) => v
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), q| (lo.min(n.dot(*q)), hi.max(n.dot(*q)))),
        }
    }

    /// The outline as a closed polygon for filling (a circle at `k` points; a polygon returns its
    /// points).
    pub fn outline(&self, k: usize) -> Vec<P> {
        match self {
            Silhouette::Circle { c, r } => {
                let k = k.max(8);
                (0..k).map(|i| c.add(P::dir(360.0 * i as f32 / k as f32).mul(*r))).collect()
            }
            Silhouette::Polygon(v) => v.clone(),
        }
    }

    /// True when a disc of radius `r` centred on `q` sits inside the shape (exact for a circle;
    /// the half-plane margins for a convex polygon).
    pub fn contains_disc(&self, q: P, r: f32) -> bool {
        match self {
            Silhouette::Circle { c, r: big } => q.sub(*c).len() + r <= *big + 1e-4,
            Silhouette::Polygon(v) => {
                let n = v.len();
                let centroid = v.iter().fold(p(0.0, 0.0), |a, q| a.add(*q)).mul(1.0 / n as f32);
                (0..n).all(|i| {
                    let (a, b) = (v[i], v[(i + 1) % n]);
                    let e = b.sub(a);
                    let mut m = p(e.y, -e.x).mul(1.0 / e.len());
                    if m.dot(a.sub(centroid)) < 0.0 {
                        m = m.mul(-1.0);
                    }
                    m.dot(a) - m.dot(q) >= r - 1e-4
                })
            }
        }
    }

    /// The range of `t` for which a disc of radius `r` centred on `o + t u` stays inside the shape
    /// (exact for convex shapes), or `None` when no such disc fits.
    pub fn chord(&self, o: P, u: P, r: f32) -> Option<(f32, f32)> {
        match self {
            Silhouette::Circle { c, r: big } => {
                let d = o.sub(*c);
                let rr = big - r;
                if rr <= 0.0 {
                    return None;
                }
                let b = d.dot(u);
                let disc = b * b - (d.dot(d) - rr * rr);
                if disc < 0.0 {
                    return None;
                }
                let s = disc.sqrt();
                Some((-b - s, -b + s))
            }
            Silhouette::Polygon(v) => {
                let n = v.len();
                let centroid = v.iter().fold(p(0.0, 0.0), |a, q| a.add(*q)).mul(1.0 / n as f32);
                let (mut lo, mut hi) = (f32::MIN, f32::MAX);
                for i in 0..n {
                    let (a, b) = (v[i], v[(i + 1) % n]);
                    let e = b.sub(a);
                    let mut m = p(e.y, -e.x).mul(1.0 / e.len());
                    if m.dot(a.sub(centroid)) < 0.0 {
                        m = m.mul(-1.0);
                    }
                    // m . (o + t u) + r <= m . a
                    let rhs = m.dot(a) - r - m.dot(o);
                    let k = m.dot(u);
                    if k.abs() < 1e-6 {
                        if rhs < -1e-4 {
                            return None;
                        }
                    } else if k > 0.0 {
                        hi = hi.min(rhs / k);
                    } else {
                        lo = lo.max(rhs / k);
                    }
                }
                (lo <= hi).then_some((lo, hi))
            }
        }
    }
}
