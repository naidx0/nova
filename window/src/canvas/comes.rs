//! What an agent draws comes in as if it did it by hand: one shape after the other, each where its hand is. What it is has
//! arrived long before, so whoever keeps the drawing meanwhile keeps all of it.

use std::collections::VecDeque;

use stencil_canvas::doc::Doc;
use stencil_canvas::model::{Change, Id, Kind, Op, Snapshot};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::Document;

/// From one shape to the next, and so long for all of them, in ms. The hand is on its way in between.
const STEP: f64 = 260.0;
const ALL: f64 = 2_600.0;
/// So long the hand stays at the last one, and where it only points.
const STAYS: f64 = 1_600.0;
const POINTS: f64 = 6_000.0;

#[derive(Default)]
pub struct Comes {
    left: VecDeque<Op>,
    /// Where it only goes, because it is drawn already.
    over: VecDeque<DVec2>,
    step: f64,
    /// So long it stays at the last of those.
    stays: f64,
    next: f64,
    /// Where the hand is on the paper.
    hand: Option<DVec2>,
    /// What is there since this was asked last.
    came: Vec<Id>,
}

impl Comes {
    /// The hand takes these. What is only taken away or is no shape is there at once.
    pub fn takes(&mut self, doc: &mut Document, view: &CanvasView, change: Change) {
        self.ends(doc, view);
        let (mut shapes, rest): (Vec<_>, Vec<_>) = change.ops.into_iter().partition(|it| matches!(it, Op::Put(_)));
        // A group is there before its parts, and an arrow holds on to what is there already.
        shapes.sort_by_key(|it| match it {
            Op::Put(it) if matches!(it.kind, Kind::Group) => 0,
            Op::Put(it) if matches!(it.kind, Kind::Arrow(_)) => 2,
            _ => 1,
        });
        self.puts(doc, view, Change { ops: rest });
        self.step = STEP.min(ALL / shapes.len().max(1) as f64);
        (self.left, self.next) = (shapes.into(), doc.now);
    }

    /// An agent drew this at once, so that it is one step back. The hand goes over it.
    pub fn visits(&mut self, now: f64, places: Vec<DVec2>, points: bool) {
        self.stays = if points { POINTS } else { STAYS };
        self.step = STEP.min(ALL / places.len().max(1) as f64);
        (self.over, self.next) = (places.into(), now);
    }

    /// All of it is there.
    pub fn ends(&mut self, doc: &mut Document, view: &CanvasView) {
        if !self.left.is_empty() {
            let ops = self.left.drain(..).collect();
            self.puts(doc, view, Change { ops });
        }
    }

    fn puts(&mut self, doc: &mut Document, view: &CanvasView, change: Change) {
        self.came.extend(change.ops.iter().filter_map(super::shape_of));
        view.receive(doc, &change);
    }

    pub fn came(&mut self) -> Vec<Id> {
        std::mem::take(&mut self.came)
    }

    /// Some of it is still to come, so what is there may be half of something.
    pub fn is_under_way(&self) -> bool {
        !self.left.is_empty()
    }

    /// The drawing with what is still to come.
    pub fn whole(&self, it: Snapshot) -> Snapshot {
        if self.left.is_empty() {
            return it;
        }
        let mut all = Doc::new(it);
        all.apply(&Change { ops: self.left.iter().cloned().collect() });
        all.snapshot()
    }

    /// When the next one comes, or the hand goes.
    pub fn beat(&mut self, doc: &mut Document, view: &CanvasView) -> Option<f64> {
        while doc.now >= self.next
            && let Some(op) = self.left.pop_front()
        {
            let id = match &op {
                Op::Put(it) if !matches!(it.kind, Kind::Group) => Some(it.id),
                _ => None,
            };
            self.puts(doc, view, Change::from(op));
            if let Some(it) = id.map(|id| view.editor().doc().bounds(id)) {
                self.hand = Some(DVec2::new(it.x + it.w, it.y + it.h));
            }
            self.next += if self.left.is_empty() { STAYS } else { self.step };
        }
        while doc.now >= self.next
            && let Some(at) = self.over.pop_front()
        {
            self.hand = Some(at);
            self.next += if self.over.is_empty() { self.stays } else { self.step };
        }
        if self.left.is_empty() && self.over.is_empty() && doc.now >= self.next {
            self.hand = None;
        }
        self.hand.map(|_| self.next)
    }

    pub fn hand(&self) -> Option<DVec2> {
        self.hand
    }
}
