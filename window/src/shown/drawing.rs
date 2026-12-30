//! A closed Excalidraw fence becomes a native Stencil figure. Only geometry, hex colours and escaped text enter the SVG.

use crate::talk::ink::Paper;
use std::fmt::Write;
use std::rc::Rc;

use serde_json::Value;
use stencil_icons::Icon;
use stencil_markdown_view::{Builder, EmbedFence};
use stencil_ui::{EventKind, NodeId, Tag};

pub fn draw(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>) -> Option<NodeId> {
    if fence.partial {
        return comes(fence).then(|| builder.el(parent, Tag::Figure, &["drawing", "drawing-comes"]));
    }
    let (svg, _, paper) = scene(fence.source)?;
    let fig = builder.svg(parent, fence.index, &svg, true);
    let doc = builder.doc();
    if !doc.has_class(fig, "sfig") {
        doc.remove(fig);
        return None;
    }
    doc.add_class(fig, "drawing");
    // Replace the generated SVG's tools with actions on the original scene.
    let &[head, body, ..] = doc.children(fig) else {
        doc.remove(fig);
        return None;
    };
    for child in doc.children(head).to_vec() {
        doc.remove(child);
    }
    // A markdown section can be built before its parent is attached to the large view.
    doc.set_state(body, paper);
    if doc.closest(fig, ".large-room").is_some() {
        return Some(fig);
    }
    builder.figure_tools(fig, head, fence.lang, fence.source);
    let open = builder.el(head, Tag::Button, &["mfig-open"]);
    builder.icon(open, Icon::Open, &[]);
    let doc = builder.doc();
    doc.set_attr(open, "aria-label", "Open drawing");
    doc.set_attr(open, "title", "Open drawing");
    doc.add_class(body, "mfig-zoom");
    let source: Rc<str> = fence.source.into();
    for node in [open, body] {
        let source = source.clone();
        doc.on_event(node, EventKind::Click, move |doc, _| crate::talk::large::open(doc, "excalidraw", &source));
    }
    Some(fig)
}

pub fn height(fence: &EmbedFence<'_>) -> Option<f32> {
    if fence.partial { comes(fence).then_some(120.0) } else { Some(scene(fence.source)?.1) }
}

/// A drawing has its place while it is written. Other code can stand in a `canvas`, and shows as code from its first line.
fn comes(fence: &EmbedFence<'_>) -> bool {
    let source = fence.source.trim_start();
    fence.lang != "canvas" || source.is_empty() || source.starts_with('{')
}

/// So far dashes are drawn, all together. Each is one of its own, and a million of them hold up the window.
const DASHED: f64 = 60_000.0;

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.abs() <= 1_000_000.0).map(|n| (n * 1000.0).round() / 1000.0)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

// Keep distinct hues on the dark page, with light ink and quiet fills.
fn colour(v: &Value, fill: bool) -> String {
    let hex = v.as_str().and_then(|s| s.strip_prefix('#')).filter(|s| s.len() == 6);
    let Some(rgb) = hex.and_then(|s| u32::from_str_radix(s, 16).ok()) else {
        return if fill { "none" } else { "#e2e2e2" }.into();
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    if !fill && r.max(g).max(b) < 80 {
        return "#e2e2e2".into();
    }
    let mix = |v: u8| if fill { 16 + v / 4 } else { 128 + v / 2 };
    format!("#{:02x}{:02x}{:02x}", mix(r), mix(g), mix(b))
}

#[derive(Default)]
struct Scene {
    content: String,
    labels: String,
    bounds: Option<[f64; 4]>,
    points: usize,
    lines: usize,
    /// How far everything goes that is dashed.
    dashed: f64,
}

impl Scene {
    fn include(&mut self, x: f64, y: f64) {
        let [left, top, right, bottom] = self.bounds.get_or_insert([x, y, x, y]);
        *left = left.min(x);
        *top = top.min(y);
        *right = right.max(x);
        *bottom = bottom.max(y);
    }

    fn element(&mut self, e: &Value) -> Option<()> {
        if e["isDeleted"] == true || e["opacity"] == 0 {
            return Some(());
        }
        let (x, y) = (number(&e["x"])?, number(&e["y"])?);
        let kind = e["type"].as_str()?;
        let ink = colour(&e["strokeColor"], false);
        let fill = colour(&e["backgroundColor"], true);
        let stroke = number(&e["strokeWidth"]).unwrap_or(2.0).clamp(1.0, 8.0);
        let opacity = number(&e["opacity"]).unwrap_or(100.0).clamp(0.0, 100.0) / 100.0;
        let dash = match e["strokeStyle"].as_str() {
            Some("dashed") => " stroke-dasharray=\"10 7\"",
            Some("dotted") => " stroke-dasharray=\"1 5\"",
            _ => "",
        };
        let mut w = number(&e["width"]).unwrap_or_default();
        let mut h = number(&e["height"]).unwrap_or_default();
        if !dash.is_empty() {
            let points = e["points"].as_array().map_or(&[][..], Vec::as_slice);
            let at = |p: &Value| Some((number(&p[0])?, number(&p[1])?));
            let far = |it: &[Value]| at(&it[0]).zip(at(&it[1])).map_or(0.0, |((a, b), (x, y))| (x - a).hypot(y - b));
            self.dashed += points.windows(2).map(far).sum::<f64>().max(2.0 * (w.abs() + h.abs()));
        }
        let dash = if self.dashed > DASHED { "" } else { dash };
        let style = format!(r#"stroke="{ink}" stroke-width="{stroke}"{dash}"#);
        let mut shape = String::new();
        let (mut left, mut top) = (0.0_f64, 0.0_f64);
        match kind {
            "rectangle" | "ellipse" | "diamond" if w > 0.0 && h > 0.0 => {
                let (a, b) = (w / 2.0, h / 2.0);
                let r = if e["roundness"].is_object() { a.min(b).min(14.0) } else { 0.0 };
                let geometry = match kind {
                    "rectangle" => format!(r#"rect width="{w}" height="{h}" rx="{r}""#),
                    "ellipse" => format!(r#"ellipse cx="{a}" cy="{b}" rx="{a}" ry="{b}""#),
                    _ => format!(r#"path d="M{a} 0 L{w} {b} L{a} {h} L0 {b} Z""#),
                };
                shape = format!(r#"<{geometry} {style} fill="{fill}"/>"#);
            }
            "text" => {
                let text = e["text"].as_str()?;
                self.lines += text.lines().count();
                if text.trim().is_empty()
                    || text.chars().any(|c| c.is_control() && !c.is_whitespace())
                    || self.lines > 256
                    || self.labels.len() + text.len() > 8192
                {
                    return None;
                }
                let size = number(&e["fontSize"]).unwrap_or(20.0).clamp(14.0, 96.0);
                let step = size * number(&e["lineHeight"]).unwrap_or(1.25).clamp(1.0, 2.0);
                let longest = text.lines().map(|line| line.chars().count()).max()?;
                if longest > 256 {
                    return None;
                }
                if w <= 0.0 {
                    w = size * longest as f64 * 0.65;
                }
                h = step * text.lines().count() as f64;
                let (anchor, at) = match e["textAlign"].as_str() {
                    Some("center") => ("middle", w / 2.0),
                    Some("right") => ("end", w),
                    _ => ("start", 0.0),
                };
                for (n, line) in text.lines().enumerate() {
                    let baseline = size + step * n as f64;
                    let line = escape(line);
                    write!(self.labels, " {line}").ok()?;
                    write!(shape, r#"<text x="{at}" y="{baseline}" text-anchor="{anchor}" font-size="{size}" fill="{ink}">{line}</text>"#).ok()?;
                }
            }
            "line" | "arrow" | "freedraw" => {
                let points = e["points"].as_array()?;
                self.points += points.len();
                if points.len() < 2 || self.points > 4096 {
                    return None;
                }
                let mut path = String::new();
                let mut right = f64::NEG_INFINITY;
                let mut bottom = f64::NEG_INFINITY;
                left = f64::INFINITY;
                top = f64::INFINITY;
                let mut previous = None;
                let mut last = None;
                for p in points {
                    let (a, b) = (number(&p[0])?, number(&p[1])?);
                    left = left.min(a);
                    top = top.min(b);
                    right = right.max(a);
                    bottom = bottom.max(b);
                    if let Some(prior) = previous {
                        if prior == (a, b) {
                            continue;
                        }
                        if last.is_none() && e["startArrowhead"].is_string() {
                            arrow(&mut shape, prior, (a, b), &ink, stroke)?;
                        }
                        last = Some(((a, b), prior));
                        write!(path, " L{a} {b}").ok()?;
                    } else {
                        write!(path, "M{a} {b}").ok()?;
                    }
                    previous = Some((a, b));
                }
                let (tip, prior) = last?;
                if e["endArrowhead"].is_string() || (kind == "arrow" && e.get("endArrowhead").is_none()) {
                    arrow(&mut shape, tip, prior, &ink, stroke)?;
                }
                write!(shape, r#"<path d="{path}" {style} fill="none"/>"#).ok()?;
                w = right - left;
                h = bottom - top;
            }
            _ => return None,
        }
        let angle = number(&e["angle"]).unwrap_or_default() % std::f64::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        let (cx, cy) = (left + w / 2.0, top + h / 2.0);
        let dx = (cos.abs() * w + sin.abs() * h) / 2.0;
        let dy = (sin.abs() * w + cos.abs() * h) / 2.0;
        self.include(x + cx - dx, y + cy - dy);
        self.include(x + cx + dx, y + cy + dy);
        let degrees = angle.to_degrees();
        write!(
            self.content,
            r#"<g opacity="{opacity}" transform="translate({x} {y}) rotate({degrees} {cx} {cy})">{shape}</g>"#
        )
        .ok()
    }
}

fn arrow(out: &mut String, (x, y): (f64, f64), (a, b): (f64, f64), ink: &str, stroke: f64) -> Option<()> {
    let angle = (b - y).atan2(a - x);
    let length = (a - x).hypot(b - y).min(12.0 + stroke);
    let point = |t: f64| (x + length * t.cos(), y + length * t.sin());
    let (u, v) = point(angle - 0.45);
    let (p, q) = point(angle + 0.45);
    write!(out, r#"<path d="M{u} {v} L{x} {y} L{p} {q}" stroke="{ink}" stroke-width="{stroke}" fill="none"/>"#).ok()
}

fn scene(source: &str) -> Option<(String, f32, Paper)> {
    if source.len() > 128 * 1024 {
        return None;
    }
    let value: Value = serde_json::from_str(source).ok()?;
    let elements = value["elements"].as_array()?;
    if elements.len() > 256 {
        return None;
    }
    let mut scene = Scene::default();
    for e in elements {
        scene.element(e)?;
    }
    let [left, top, right, bottom] = scene.bounds?;
    let (w, h) = (right - left + 48.0, bottom - top + 48.0);
    if w > 4096.0 || h > 4096.0 {
        return None;
    }
    let scale = (1600.0 / w).min(900.0 / h).min(1.0);
    let (width, height) = (w * scale, h * scale);
    let (x, y) = (left - 24.0, top - 24.0);
    let Scene { labels, content, .. } = scene;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{x} {y} {w} {h}" aria-label="Drawing.{labels}" stroke-linecap="round" stroke-linejoin="round">{content}</svg>"#
    );
    Some((svg, height as f32 * 0.8, Paper { bounds: [x, y, w, h], elements: elements.len(), points: scene.points }))
}
