//! The dotted line of the chart, and the thin ones from a dot to a name that stands further away. While the dot of the
//! chosen model glides they go along: they are painted from where everything is in this picture. At rest none is asked for.

use std::sync::Arc;

use stencil_math::Affine2;
use stencil_ui::css::{Property, TimingFunction};
use stencil_ui::gfx::{LineCap, Paint, PathBuilder, StrokeStyle, Vec2};
use stencil_ui::{NodeId, PaintCx, Painted, VarColor, color::Rgba};

use super::chart::leads;

/// As the chart has it in talk.css: how long, and `--lands`.
const GLIDES: f64 = 220.0;
const LANDS: TimingFunction = TimingFunction::CubicBezier(0.23, 1.0, 0.32, 1.0);

/// A dot, half of how wide it is, and its name.
pub type Said = (NodeId, f32, NodeId);

pub struct Line {
    to: Vec<[f32; 2]>,
    /// Where all dots and names go, so that a change of any of them is followed.
    all: Vec<[f32; 2]>,
    said: Vec<Said>,
    from: Vec<[f32; 2]>,
    since: f64,
    lead: VarColor,
}

impl Line {
    pub fn new(to: Vec<[f32; 2]>, all: Vec<[f32; 2]>, said: Vec<Said>) -> Self {
        Self { from: vec![], to, all, said, since: f64::MIN, lead: VarColor::default() }
    }

    /// From where it is now to there.
    pub fn goes(&mut self, to: Vec<[f32; 2]>, all: Vec<[f32; 2]>, said: Vec<Said>, now: f64) {
        if self.to != to || self.all != all {
            self.from = self.at(now, false).0;
            self.since = now;
        }
        (self.to, self.all, self.said) = (to, all, said);
    }

    /// As it is at this moment, and whether it still moves.
    pub fn at(&self, now: f64, calm: bool) -> (Vec<[f32; 2]>, bool) {
        if calm || now - self.since >= GLIDES { (self.to.clone(), false) } else { (self.between(now), true) }
    }

    /// Each point goes up or down and only the ends go across, so what both have in common keeps still.
    fn between(&self, now: f64) -> Vec<[f32; 2]> {
        let there = LANDS.evaluate(((now - self.since) / GLIDES).clamp(0.0, 1.0) as f32);
        // From nothing it is there at once.
        let (Some(a), Some(b)) = (self.from.first().zip(self.from.last()), self.to.first().zip(self.to.last())) else {
            return self.to.clone();
        };
        let mix = |a: f32, b: f32| a + (b - a) * there;
        let (left, right) = (mix(a.0[0], b.0[0]), mix(a.1[0], b.1[0]));
        let corners = self.from.iter().chain(&self.to).map(|it| it[0]).filter(|x| (left..=right).contains(x));
        let mut all: Vec<_> = corners.chain([left, right]).collect();
        all.sort_by(f32::total_cmp);
        all.dedup();
        all.into_iter().map(|x| [x, mix(high(&self.from, x), high(&self.to, x))]).collect()
    }
}

/// How high the line is there. Beyond its ends it is as high as they are.
fn high(line: &[[f32; 2]], x: f32) -> f32 {
    let after = line.iter().position(|it| x <= it[0]);
    match after {
        Some(0) => line[0][1],
        Some(n) => {
            let ([ax, ay], [bx, by]) = (line[n - 1], line[n]);
            ay + (by - ay) * (x - ax) / (bx - ax)
        }
        None => line[line.len() - 1][1],
    }
}

impl Painted for Line {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        self.lead.sync(cx.style, "--lead");
        let (ink, lead) = (cx.style.color(Property::Color), self.lead.get(Rgba::BLACK));
        let (line, moves) = self.at(cx.now, cx.doc.reduced_motion);
        let (field, seen) = (cx.content.raw(), cx.doc.rect_now(cx.node).raw());
        // Everything can be larger.
        let larger = (seen.w / field.w).max(0.01);
        let place = |node| {
            let r = cx.doc.rect_now(node).raw();
            [(r.x - seen.x) / larger, (r.y - seen.y) / larger, r.w / larger, r.h / larger]
        };
        let mut all = vec![(line, ink, 1.5, true)];
        for (dot, half, name) in &self.said {
            let [x, y, w, h] = place(*dot);
            all.extend(
                leads([x + w / 2.0, y + h / 2.0], *half, place(*name)).map(|it| (it.to_vec(), lead, 1.0, false)),
            );
        }
        for (line, ink, width, dotted) in all {
            let mut path = PathBuilder::with_capacity(line.len());
            let line: Vec<_> = line.into_iter().map(|[x, y]| Vec2::new(field.x + x, field.y + y)).collect();
            path.push_polyline(&line, false);
            let dash = dotted.then(|| (Arc::from([1.5, 4.0]), 0.0));
            if let Some(path) = path.finish().filter(|_| line.len() > 1) {
                cx.scene.stroke_path(
                    &path,
                    &StrokeStyle { width, dash, cap: LineCap::Butt, ..StrokeStyle::default() },
                    Affine2::IDENTITY,
                    &Paint::Solid(ink),
                );
            }
        }
        if moves && !cx.doc.occluded() {
            cx.request_frame();
        }
    }
}
