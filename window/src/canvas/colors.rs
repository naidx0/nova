//! Colour on a drawing. A filled shape has its colour thin over the paper and whole at its edge; one that is solid has it
//! everywhere. Words on either are dark or light, whichever can be read there, whoever drew it: a person, an agent, a file.

use std::collections::HashSet;

use stencil_canvas::editor::{Inspect, StyleEdit};
use stencil_canvas::model::{Change, Color, FillStyle, Form, Id, Kind, Op, Shape, Swatch};
use stencil_canvas::theme::{Theme, note_ink};
use stencil_canvas::view::CanvasView;
use stencil_ui::Document;

pub const ALL: [Swatch; 6] = [Swatch::INK, Swatch::RED, Swatch::YELLOW, Swatch::GREEN, Swatch::BLUE, Swatch::VIOLET];
const INK: Color = Color::Swatch(Swatch::INK);
/// Thin ink is grey.
const GREY: Color = Color::Swatch(Swatch::LIGHT);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    None,
    Thin,
    Solid,
}

/// The kit fills a shape thinly as long as its edge is not of the very same colour.
fn ground(edge: Option<Color>, fill: Option<Color>) -> Ground {
    match fill {
        None => Ground::None,
        fill if fill == edge => Ground::Solid,
        _ => Ground::Thin,
    }
}

pub fn of(kind: &Kind) -> Ground {
    let (edge, fill) = match kind {
        Kind::Geo(it) => (it.stroke.color, it.fill),
        Kind::Polygon(it) => (it.stroke.color, it.fill),
        Kind::Curve(it) => (it.stroke.color, it.fill),
        Kind::Ink(it) => (it.color, it.fill),
        _ => return Ground::None,
    };
    ground(Some(edge), fill)
}

/// What the row beside it shows: its ground, and which of the colours it has.
pub fn shown(it: &Inspect) -> (Ground, Option<Color>) {
    let fill = it.fill.flatten();
    let color = match fill.or(it.color) {
        Some(GREY) if fill.is_some() => Some(INK),
        Some(Color::Rgba(it)) => {
            let theme = Theme::new(true);
            let same = |one: &Swatch| theme.ink(Color::Swatch(*one)).to_rgba8() == it;
            Some(ALL.into_iter().find(same).map_or(Color::Rgba(it), Color::Swatch))
        }
        color => color,
    };
    (ground(it.color, fill), color)
}

/// What makes a shape so.
pub fn edits(color: Color, ground: Ground) -> Vec<StyleEdit> {
    match ground {
        Ground::None => vec![StyleEdit::Fill(None), StyleEdit::Color(color)],
        Ground::Solid => vec![StyleEdit::Color(color), StyleEdit::Fill(Some(color))],
        Ground::Thin if color == INK => vec![StyleEdit::Color(INK), StyleEdit::Fill(Some(GREY))],
        Ground::Thin => {
            let edge = Color::Rgba(Theme::new(true).ink(color).to_rgba8());
            vec![StyleEdit::Color(edge), StyleEdit::Fill(Some(color))]
        }
    }
}

/// The colour in which words can be read on this shape. Nothing where they stand on the paper, and on a note, which has the
/// same rule from the kit.
fn words(theme: &Theme, kind: &Kind) -> Option<Color> {
    let (fill, style) = match kind {
        Kind::Geo(it) if it.form != Form::Note => (it.fill?, it.fill_style),
        Kind::Polygon(it) => (it.fill?, it.fill_style),
        _ => return None,
    };
    let on = match (style, of(kind)) {
        (FillStyle::Solid, Ground::Solid) => theme.ink(fill),
        (FillStyle::Solid, _) => theme.fill(fill),
        _ => return Some(INK),
    };
    Some(note_ink(Color::Rgba(on.to_rgba8())))
}

fn readable(theme: &Theme, it: &Shape) -> Option<Shape> {
    let color = words(theme, &it.kind)?;
    let mut it = it.clone();
    let style = match &mut it.kind {
        Kind::Geo(it) => &mut it.label.style,
        Kind::Polygon(it) => &mut it.label.style,
        _ => return None,
    };
    (std::mem::replace(&mut style.color, color) != color).then_some(it)
}

/// Whatever just changed, one can read it. It belongs to that change and is no step of its own.
pub fn reads(doc: &mut Document, view: &CanvasView, new: Option<&HashSet<Id>>) {
    let theme = Theme::new(true);
    let ops: Vec<_> = {
        let it = view.editor();
        let all: Vec<_> = new.map_or_else(|| it.doc().paint_order().to_vec(), |new| new.iter().copied().collect());
        super::goes_through(all.len());
        let all = all.into_iter().filter_map(|id| it.doc().shape(id));
        all.filter_map(|it| readable(&theme, it)).map(Op::Put).collect()
    };
    if !ops.is_empty() {
        view.receive(doc, &Change { ops });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thin or solid, in each of the six, and on a note.
    #[test]
    fn words_can_be_read_on_every_colour() {
        let theme = Theme::new(true);
        let ink = |it| theme.ink(it).to_rgba8().rgb();
        for one in ALL.map(Color::Swatch) {
            for (says, on) in [("thin", theme.fill(one)), ("solid", theme.ink(one))] {
                // Thin ink is grey.
                let on = if one == INK && says == "thin" { theme.fill(GREY) } else { on };
                let has = ink(note_ink(Color::Rgba(on.to_rgba8()))).contrast(on.to_rgba8().rgb());
                assert!(has >= 4.5, "{says} {one:?}: {has}");
            }
            let has = ink(note_ink(one)).contrast(theme.note(one).to_rgba8().rgb());
            assert!(has >= 4.5 || one == INK, "a note of {one:?}: {has}");
        }
    }
}
