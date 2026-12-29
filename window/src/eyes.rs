//! What one sees of a talk, as numbers: who drives the window writes them down, and so does the film of a turn in `talk`.

use std::collections::HashSet;

use serde_json::{Value, json};
use stencil_ui::layout::inline_layout;
use stencil_ui::{Document, NodeId};

/// Every line of words below `node`: how far down in `from`, how far right, how wide, how high, and what it says.
pub fn lines(
    doc: &mut Document,
    node: NodeId,
    from: [f32; 2],
    sight: [f32; 2],
    seen: &mut HashSet<(NodeId, usize)>,
    all: &mut Vec<Value>,
) {
    for child in doc.children(node).to_vec() {
        let Some((owner, at)) = inline_layout(doc, child).map(|(owner, it)| (owner, std::ptr::from_ref(it) as usize))
        else {
            lines(doc, child, from, sight, seen, all);
            continue;
        };
        if !seen.insert((owner, at)) {
            lines(doc, child, from, sight, seen, all);
            continue;
        }
        let r = doc.rect(owner).raw();
        let Some((_, it)) = inline_layout(doc, child) else { continue };
        for (i, line) in it.paragraph.lines.iter().enumerate() {
            let (Some((a, b)), Some((_, begins))) = (it.paragraph.line_bounds(i), it.paragraph.stop_boxes(i).next())
            else {
                continue;
            };
            let y = r.y + it.origin.y + line.y;
            if y + line.height < sight[0] || y > sight[1] {
                continue;
            }
            let says: String = (a.0..=b.0)
                .filter_map(|span| {
                    let of = *it.spans.get(span as usize)?;
                    let text = doc.text_content(of);
                    if doc.children(of).len() > 0 {
                        return Some(text);
                    }
                    let from = if span == a.0 { a.1 } else { 0 };
                    let to = if span == b.0 { b.1 } else { text.len() };
                    text.get(from..to).map(str::to_owned)
                })
                .collect();
            all.push(json!([y - from[1], r.x + it.origin.x + begins.x - from[0], line.width, line.height, says]));
        }
        // A piece of code in a line has words of its own.
        lines(doc, child, from, sight, seen, all);
    }
}
