//! Marks on a drawing that is open large. They are kept beside it until the window closes, and the answer stays as it is. The
//! scene stays in drawing units as the view moves.
use serde_json::{Value, json};
use std::fmt::Write;
use stencil_ui::{Document, Event, EventKind, NodeId, PointerButton, Tag};

#[derive(Clone, Copy)]
pub struct Paper {
    pub bounds: [f64; 4],
    pub elements: usize,
    pub points: usize,
}

/// A stroke is painted in pieces of so many points, and only the last one changes under the hand.
const PIECE: usize = 200;
/// The marks of so many drawings are kept.
const KEPT: usize = 16;

#[derive(Default)]
struct Mark {
    nodes: Vec<NodeId>,
    points: Vec<[f64; 2]>,
    /// The way of the last piece.
    path: String,
}

/// The strokes of each drawing that was marked, by its source.
#[derive(Default)]
struct Kept(Vec<(String, Vec<Vec<[f64; 2]>>)>);

struct Ink {
    source: String,
    paper: Paper,
    image: NodeId,
    overlay: NodeId,
    undo: NodeId,
    pen: NodeId,
    enabled: bool,
    held: bool,
    marks: Vec<Mark>,
}

impl Ink {
    // Reserve room for the JSON and stay within the same limits as the reader.
    fn fits(&self, new: bool) -> bool {
        let points = self.marks.iter().map(|m| m.points.len()).sum::<usize>() + if new { 2 } else { 1 };
        let strokes = self.marks.len() + usize::from(new);
        self.paper.elements + strokes <= 256
            && self.paper.points + points <= 4096
            && self.source.len() + strokes * 240 + points * 36 <= 128 * 1024
    }

    fn export(&self) -> Option<String> {
        if self.marks.is_empty() {
            return Some(self.source.clone());
        }
        let mut scene: Value = serde_json::from_str(&self.source).ok()?;
        let elements = scene["elements"].as_array_mut()?;
        for mark in &self.marks {
            let [x, y] = mark.points[0];
            let mut min = [x, y];
            let mut max = min;
            let points: Vec<_> = mark
                .points
                .iter()
                .map(|&[a, b]| {
                    min = [min[0].min(a), min[1].min(b)];
                    max = [max[0].max(a), max[1].max(b)];
                    [round(a - x), round(b - y)]
                })
                .collect();
            elements.push(json!({"type":"freedraw","x":x,"y":y,"width":round(max[0]-min[0]),
                "height":round(max[1]-min[1]),"points":points,"strokeColor":"#ff9c18","strokeWidth":3,
                "backgroundColor":"transparent","simulatePressure":true,"pressures":[]}));
        }
        serde_json::to_string(&scene).ok()
    }
}

fn round(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

pub fn attach(doc: &mut Document, over: NodeId, source: &str) {
    let find = |name: &str| doc.query_all_in(over, name).ok()?.first().copied();
    let (Some(body), Some(image), Some(undo), Some(pen)) =
        (find(".drawing .mfig-body"), find(".drawing .mfig-body > svg"), find(".canvas-undo"), find(".canvas-pen"))
    else {
        return;
    };
    let Some(paper) = doc.state::<Paper>(body).copied() else { return };
    let layer = doc.create(Tag::Div);
    doc.add_class(layer, "canvas-ink");
    doc.set_attr(layer, "aria-hidden", "true");
    doc.append(body, layer);
    let overlay = doc.create(Tag::Svg);
    doc.set_intrinsic(overlay, doc.node(image).intrinsic);
    let [x, y, w, h] = paper.bounds;
    doc.set_attr(overlay, "viewBox", format!("{x} {y} {w} {h}"));
    doc.set_attr(overlay, "width", w.to_string());
    doc.set_attr(overlay, "height", h.to_string());
    doc.append(layer, overlay);
    doc.set_state(
        over,
        Ink {
            source: source.trim_end().into(),
            paper,
            image,
            overlay,
            undo,
            pen,
            enabled: false,
            held: false,
            marks: vec![],
        },
    );
    let root = doc.root();
    let kept = doc.state::<Kept>(root).and_then(|it| it.0.iter().find(|it| it.0 == source.trim_end()));
    for stroke in kept.map(|it| it.1.clone()).unwrap_or_default() {
        doc.state_mut::<Ink>(over).unwrap().marks.push(Mark::default());
        stroke.into_iter().for_each(|point| add(doc, over, point));
        paint(doc, over);
    }
    controls(doc, over);
}

/// Before the view goes.
pub fn keep(doc: &mut Document, over: NodeId) {
    let Some(ink) = doc.take_state::<Ink>(over) else { return };
    let root = doc.root();
    let mut kept = doc.take_state::<Kept>(root).unwrap_or_default();
    kept.0.retain(|it| it.0 != ink.source);
    if !ink.marks.is_empty() {
        kept.0.push((ink.source, ink.marks.into_iter().map(|it| it.points).collect()));
    }
    let old = kept.0.len().saturating_sub(KEPT);
    kept.0.drain(..old);
    doc.set_state(root, kept);
}

/// One more point of the last stroke. The next piece begins where the one before it ends.
fn add(doc: &mut Document, over: NodeId, point: [f64; 2]) {
    let ink = doc.state::<Ink>(over).unwrap();
    let (overlay, mark) = (ink.overlay, ink.marks.last().unwrap());
    let before = mark.points.last().copied();
    if mark.points.len().is_multiple_of(PIECE) {
        paint(doc, over);
        let node = doc.create(Tag::from_name("path").unwrap());
        doc.set_attr(node, "stroke", "#ffce8c");
        doc.set_attr(node, "stroke-width", "3");
        doc.set_attr(node, "stroke-linecap", "round");
        doc.set_attr(node, "stroke-linejoin", "round");
        doc.set_attr(node, "fill", "none");
        doc.append(overlay, node);
        let mark = doc.state_mut::<Ink>(over).unwrap().marks.last_mut().unwrap();
        mark.nodes.push(node);
        mark.path = before.map_or_else(String::new, |[x, y]| format!("M{x} {y}"));
    }
    let mark = doc.state_mut::<Ink>(over).unwrap().marks.last_mut().unwrap();
    let _ = write!(mark.path, "{}{} {}", if mark.path.is_empty() { "M" } else { "L" }, point[0], point[1]);
    mark.points.push(point);
}

fn paint(doc: &mut Document, over: NodeId) {
    let Some(mark) = doc.state::<Ink>(over).and_then(|it| it.marks.last()) else { return };
    if let Some(node) = mark.nodes.last().copied() {
        let path = mark.path.clone();
        doc.set_attr(node, "d", path);
    }
}

/// Puts the pencil down. False when it was not in the hand.
pub fn down(doc: &mut Document, over: NodeId) -> bool {
    let Some(ink) = doc.state_mut::<Ink>(over).filter(|it| it.enabled) else { return false };
    (ink.enabled, ink.held) = (false, false);
    let pen = ink.pen;
    doc.set_attr(pen, "aria-pressed", "false");
    true
}

fn controls(doc: &mut Document, over: NodeId) {
    let Some(ink) = doc.state::<Ink>(over) else { return };
    let (undo, pen, empty, full) = (ink.undo, ink.pen, ink.marks.is_empty(), !ink.fits(true));
    if empty {
        doc.set_attr(undo, "disabled", "");
    } else {
        doc.remove_attr(undo, "disabled");
    }
    if full {
        doc.set_attr(pen, "disabled", "");
        doc.set_attr(pen, "title", "Drawing full. Undo a stroke to make room.");
        doc.set_attr(pen, "aria-pressed", "false");
        doc.state_mut::<Ink>(over).unwrap().enabled = false;
    } else {
        doc.remove_attr(pen, "disabled");
        doc.set_attr(pen, "title", "Draw on a copy");
    }
}

pub fn pen(doc: &mut Document, ev: &mut Event) {
    let Some(over) = doc.closest(ev.current, ".seen-large") else { return };
    let Some(ink) = doc.state_mut::<Ink>(over) else { return };
    ink.enabled = !ink.enabled;
    let on = ink.enabled;
    doc.set_attr(ev.current, "aria-pressed", on.to_string());
}

pub fn undo(doc: &mut Document, ev: &mut Event) {
    if let Some(over) = doc.closest(ev.current, ".seen-large") {
        undo_in(doc, over);
    }
}

pub fn undo_in(doc: &mut Document, over: NodeId) {
    if let Some(mark) = doc.state_mut::<Ink>(over).filter(|it| !it.held).and_then(|it| it.marks.pop()) {
        mark.nodes.into_iter().for_each(|it| doc.remove(it));
        controls(doc, over);
    }
}

pub fn copy(doc: &mut Document, ev: &mut Event) {
    let Some(over) = doc.closest(ev.current, ".seen-large") else { return };
    if let Some(source) = doc.state::<Ink>(over).and_then(Ink::export) {
        doc.copy(source);
    }
}

pub fn moved(doc: &mut Document, ev: &Event) -> bool {
    let over = ev.current;
    let Some(ink) = doc.state::<Ink>(over).filter(|it| it.enabled) else { return false };
    let new = match ev.kind {
        EventKind::PointerDown if ev.button == PointerButton::Primary => true,
        EventKind::PointerMove if ink.held => false,
        EventKind::PointerUp | EventKind::LostPointerCapture if ink.held => {
            let ink = doc.state_mut::<Ink>(over).unwrap();
            ink.held = false;
            if ink.marks.last().is_some_and(|m| m.points.len() < 2) {
                let mark = ink.marks.pop().unwrap();
                mark.nodes.into_iter().for_each(|it| doc.remove(it));
            }
            controls(doc, over);
            return true;
        }
        EventKind::DblClick => return true,
        _ => return false,
    };
    if !ink.fits(new) {
        return true;
    }
    let (image, [x, y, w, h]) = (ink.image, ink.paper.bounds);
    let r = doc.rect(image).raw();
    if r.w <= 0.0 || r.h <= 0.0 {
        return true;
    }
    let (a, b) = ((ev.x - r.x) / r.w, (ev.y - r.y) / r.h);
    if new && (!(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b)) {
        return true;
    }
    let point = [round(x + w * f64::from(a.clamp(0., 1.))), round(y + h * f64::from(b.clamp(0., 1.)))];
    let ink = doc.state_mut::<Ink>(over).unwrap();
    if new {
        ink.held = true;
        ink.marks.push(Mark::default());
    }
    if ink.marks.last().is_some_and(|it| it.points.last() != Some(&point)) {
        add(doc, over, point);
        paint(doc, over);
    }
    true
}
