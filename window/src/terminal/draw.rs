//! The rows in sight, as the kit paints them. One row stays as it is until its words or what lies on it change.

use std::sync::Arc;

use nova_model::terminal::{Cells, Ink, Line, Piece, Shape as Caret, Style};
use stencil_ui::color::Rgba;
use stencil_ui::css::values::Ligatures;
use stencil_ui::gfx::{GlyphInstance, GlyphKey, Paint, Radii, Rect};
use stencil_ui::style::{font_smoothing, text_snap, text_style};
use stencil_ui::text::{
    self, Direction, GlyphMask, InlineItem, LineHeight, Paragraph, ParagraphStyle, TextStyle, WhiteSpace,
};
use stencil_ui::{AccessibleText, ComputedStyle, PaintCx, Painted};

use super::boxes;
use super::kit::Shape;

const BOLD: f32 = 700.0;

/// What lies on a row and is not the program's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    /// Columns that are picked, from and to.
    pub picked: Option<(u16, u16)>,
    /// Places that were looked for, and whether it is the one the person is at.
    pub found: Vec<(u16, u16, bool)>,
    /// A link under the pointer.
    pub link: Option<(u16, u16)>,
    pub cursor: Option<Cursor>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    pub col: u16,
    pub shape: Caret,
    /// The keyboard is here. Else it is only an outline.
    pub on: bool,
}

/// How large a cell is, and how many pixels a point has.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub wide: f32,
    pub high: f32,
    pub scale: f32,
}

/// The colours of the window, and where the program has its own: words, background and cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Inks {
    words: Rgba,
    page: Rgba,
    quiet: Rgba,
    selection: Rgba,
    found: Rgba,
    own: [Ink; 3],
}

impl Inks {
    fn of(style: &ComputedStyle, own: [Ink; 3]) -> Self {
        let named = |name| style.var_color(name).unwrap_or(Rgba::new(0.5, 0.5, 0.5, 1.0));
        Self {
            words: named("--words"),
            page: named("--page"),
            quiet: named("--words3"),
            selection: named("--selection"),
            found: named("--hand"),
            own,
        }
    }

    fn words(&self) -> Rgba {
        color(self.own[0], self.words)
    }

    fn back(&self) -> Rgba {
        color(self.own[1], self.page)
    }

    fn cursor(&self) -> Rgba {
        color(self.own[2], self.words())
    }

    /// What letters and what is behind them look like.
    fn colors(&self, look: &Piece) -> (Rgba, Option<Rgba>) {
        let fore = match look.fore {
            // Black words are for a coloured ground. On the page nobody could read them.
            Ink::Palette(0) if look.back == Ink::Plain && !look.style.has(Style::INVERSE) => self.quiet,
            ink => color(ink, self.words()),
        };
        let back = (look.back != Ink::Plain).then(|| color(look.back, self.back()));
        let (fore, back) =
            if look.style.has(Style::INVERSE) { (back.unwrap_or(self.back()), Some(fore)) } else { (fore, back) };
        let fore = if look.style.has(Style::DIM) { fore.with_alpha(0.6) } else { fore };
        (if look.style.has(Style::HIDDEN) { fore.with_alpha(0.0) } else { fore }, back)
    }
}

fn color(ink: Ink, plain: Rgba) -> Rgba {
    let (r, g, b) = match ink {
        Ink::Plain => return plain,
        Ink::Palette(n) => nova_terminal::palette(n),
        Ink::Rgb(r, g, b) => (r, g, b),
    };
    let part = |v: u8| f32::from(v) / 255.0;
    Rgba::new(part(r), part(g), part(b), 1.0)
}

#[derive(Default)]
pub struct Grid {
    cell: Cell,
    /// How much of the first row is above the upper edge.
    above: f32,
    own: [Ink; 3],
    rows: Vec<Row>,
    inks: Option<Inks>,
}

struct Row {
    n: u64,
    line: Arc<Line>,
    marks: Marks,
    drawn: Option<Drawn>,
}

struct Drawn {
    fills: Vec<(u16, u16, Rgba)>,
    runs: Vec<Run>,
    over: Shape,
}

/// Letters that look the same. One that the font does not have at this width stands by itself in the middle of its cells.
struct Run {
    col: u16,
    /// For one that stands by itself.
    cols: Option<u16>,
    text: String,
    bold: bool,
    italic: bool,
    ink: Rgba,
    shaped: Option<Shaped>,
}

struct Shaped {
    words: Paragraph,
    /// From the left edge of its column.
    shift: f32,
}

impl Grid {
    /// What is in sight now. False: it looks as before.
    pub fn show(&mut self, cell: Cell, above: f32, own: [Ink; 3], rows: Vec<(u64, Arc<Line>, Marks)>) -> bool {
        let same = (self.cell, self.above, self.own) == (cell, above, own)
            && self.rows.len() == rows.len()
            && self
                .rows
                .iter()
                .zip(&rows)
                .all(|(had, (n, line, marks))| had.n == *n && Arc::ptr_eq(&had.line, line) && had.marks == *marks);
        if same {
            return false;
        }
        let keep = (self.cell, self.own) == (cell, own);
        (self.cell, self.above, self.own) = (cell, above, own);
        // Both are in order, so each looks only at those that the last one left.
        let mut had = std::mem::take(&mut self.rows).into_iter().peekable();
        let kept = |(n, line, marks): (u64, Arc<Line>, Marks)| {
            while had.next_if(|row| row.n < n).is_some() {}
            let drawn =
                had.next_if(|row| row.n == n).filter(|row| keep && Arc::ptr_eq(&row.line, &line) && row.marks == marks);
            Row { n, line, marks, drawn: drawn.and_then(|row| row.drawn) }
        };
        self.rows = rows.into_iter().map(kept).collect();
        true
    }

    #[cfg(test)]
    pub fn holds(&self) -> bool {
        self.rows.iter().any(|row| row.marks.cursor.is_some_and(|cursor| cursor.on))
    }

    /// For who has it read aloud: the rows in sight, and where the cursor is among them.
    pub fn heard(&self) -> AccessibleText {
        let (mut text, mut at) = (String::new(), None);
        for row in &self.rows {
            let cells = &row.line.row;
            if let Some(cursor) = row.marks.cursor {
                let before: usize = cells.letters().take_while(|l| l.col < cursor.col).map(|l| l.text.len()).sum();
                at = Some(text.len() + before);
            }
            text.push_str(&cells.text);
            text.push('\n');
        }
        let at = at.unwrap_or(text.len());
        AccessibleText { text, selection: (at, at), ..AccessibleText::default() }
    }
}

impl Painted for Grid {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let cell = self.cell;
        if cell.high <= 0.0 || !cx.in_view(cx.content) {
            return;
        }
        let inks = Inks::of(cx.style, self.own);
        if self.inks != Some(inks) {
            self.inks = Some(inks);
            self.rows.iter_mut().for_each(|row| row.drawn = None);
        }
        let mut plain = text_style(cx.style);
        (plain.line_height, plain.letter_spacing, plain.ligatures) = (LineHeight::Px(cell.high), 0.0, Ligatures::NONE);
        let scale = cx.scale;
        let snap = |v: f32| (v * scale).round() / scale;
        let (left, top) = (snap(cx.content.raw().x), snap(cx.content.raw().y - self.above));
        for (i, row) in self.rows.iter_mut().enumerate() {
            let y = snap(top + i as f32 * cell.high);
            let drawn = row.drawn.get_or_insert_with(|| draw(&row.line.row, &row.marks, &inks, cell));
            for (from, to, ink) in &drawn.fills {
                let (from, to) = (snap(left + f32::from(*from) * cell.wide), snap(left + f32::from(*to) * cell.wide));
                cx.scene.fill(Rect::new(from, y, to - from, cell.high), Radii::ZERO, &Paint::Solid(*ink));
            }
            for run in &mut drawn.runs {
                run.draw(cx, &plain, cell, left, y);
            }
            drawn.over.draw(cx.scene, left, y);
        }
    }
}

impl Run {
    fn shape(&self, cx: &mut PaintCx<'_>, plain: &TextStyle, cell: Cell) -> Shaped {
        // Letters stay in the order of their cells, whatever way they are read.
        let para = ParagraphStyle {
            white_space: WhiteSpace::Pre,
            direction: Direction::LtrOverride,
            ..ParagraphStyle::default()
        };
        let mut style = plain.clone();
        if self.bold {
            style.weight = BOLD;
        }
        style.italic |= self.italic;
        let mut lay = |style: TextStyle| {
            let words =
                text::layout(cx.fonts, &[InlineItem::Text { text: self.text.clone(), style, span: 0 }], None, &para);
            let wide = words.lines.first().and_then(|line| line.runs.last()).map_or(0.0, |run| run.x + run.width);
            (words, wide)
        };
        let (words, wide) = lay(style.clone());
        let Some(cols) = self.cols else { return Shaped { words, shift: 0.0 } };
        let room = f32::from(cols) * cell.wide;
        // A letter of another font may be wider than its cells.
        let (words, wide) = if wide > room + 0.5 {
            style.size *= room / wide;
            lay(style)
        } else {
            (words, wide)
        };
        Shaped { words, shift: ((room - wide) / 2.0).max(0.0) }
    }

    fn draw(&mut self, cx: &mut PaintCx<'_>, plain: &TextStyle, cell: Cell, left: f32, y: f32) {
        if self.ink.a() <= 0.0 {
            return;
        }
        if self.shaped.is_none() {
            self.shaped = Some(self.shape(cx, plain, cell));
        }
        let Some(Shaped { words, shift }) = &self.shaped else { return };
        let Some(line) = words.lines.first() else { return };
        let (scale, snap) = (cx.scale, text_snap(cx.style));
        let mask = GlyphMask::new(font_smoothing(cx.style), self.ink.to_rgba8().rgb());
        let (x, base) = (left + f32::from(self.col) * cell.wide + shift, y + line.baseline);
        let mut glyphs = vec![];
        for run in &line.runs {
            let keys = words.run_glyphs(cx.fonts, run, mask, snap, scale);
            glyphs.extend(run.glyphs.iter().map(|glyph| {
                let (key, pen) = keys.key(glyph, (x + glyph.x) * scale);
                GlyphInstance { key: GlyphKey(key.0), x: pen / scale, y: ((base + glyph.y) * scale).round() / scale }
            }));
        }
        cx.scene.glyphs(&glyphs, &Paint::Solid(self.ink));
    }
}

/// Letters that the font has, all of one width. Every other is put on its column by itself.
fn in_font(letter: &str) -> bool {
    matches!(letter.chars().next(), Some(' '..='~' | '\u{a0}'..='\u{ac}' | '\u{ae}'..='\u{17f}'))
        && letter.chars().nth(1).is_none()
}

fn draw(cells: &Cells, marks: &Marks, inks: &Inks, cell: Cell) -> Drawn {
    let Cell { wide, high, scale } = cell;
    let snap = |v: f32| (v * scale).round() / scale;
    let x = |col: u16| f32::from(col) * wide;
    let (mut runs, mut over, mut fills): (Vec<Run>, _, Vec<(u16, u16, Rgba)>) = (vec![], Shape::default(), vec![]);
    let mut now: Option<(Piece, Rgba, Option<Rgba>)> = None;
    let block = marks.cursor.filter(|c| c.on && c.shape == Caret::Block);
    // Where the last run ends, when the next letter may go on in it.
    let mut open = None;
    for letter in cells.letters() {
        let look = Piece { bytes: 0, cols: 0, ..letter.look };
        let (fore, back) = match now {
            Some((had, fore, back)) if had == look => (fore, back),
            _ => {
                let (fore, back) = inks.colors(&look);
                now = Some((look, fore, back));
                (fore, back)
            }
        };
        let end = letter.col + letter.cols;
        if let Some(back) = back {
            match fills.last_mut() {
                Some((_, to, ink)) if *to == letter.col && *ink == back => *to = end,
                _ => fills.push((letter.col, end, back)),
            }
        }
        let ink =
            if block.is_some_and(|c| (letter.col..end).contains(&c.col)) { back.unwrap_or(inks.back()) } else { fore };
        let (bold, italic) = (look.style.has(Style::BOLD), look.style.has(Style::ITALIC));
        let first = letter.text.chars().next().unwrap_or(' ');
        if in_font(letter.text) && letter.cols == 1 {
            let last = runs
                .last_mut()
                .filter(|run| open == Some(letter.col) && (run.bold, run.italic, run.ink) == (bold, italic, ink));
            let first = if first == '\u{a0}' { ' ' } else { first };
            open = match last {
                Some(run) => {
                    run.text.push(first);
                    Some(end)
                }
                // Empty cells begin nothing.
                None if first == ' ' => None,
                None => {
                    let text = first.to_string();
                    runs.push(Run { col: letter.col, cols: None, text, bold, italic, ink, shaped: None });
                    Some(end)
                }
            };
        } else {
            open = None;
            if boxes::drawn(first) {
                let place = [x(letter.col), 0.0, x(letter.cols), high];
                over = boxes::draw(over, first, place, scale, ink).unwrap_or_else(|same| same);
            } else {
                let text = letter.text.to_owned();
                runs.push(Run { col: letter.col, cols: Some(letter.cols), text, bold, italic, ink, shaped: None });
            }
        }
        if look.style.line().is_some() || look.style.has(Style::STRIKE) {
            let under = color(look.under, fore);
            over = lines(over, look.style, [x(letter.col), x(end)], cell, fore, under);
        }
    }
    if let Some((from, to)) = marks.link {
        over = lines(over, Style::UNDER, [x(from), x(to)], cell, inks.words(), inks.words());
    }
    for (from, to, here) in &marks.found {
        fills.push((*from, *to, inks.found.with_alpha(if *here { 0.6 } else { 0.28 })));
    }
    if let Some((from, to)) = marks.picked {
        fills.push((from, to, inks.selection));
    }
    if let Some(caret) = marks.cursor {
        let ink = inks.cursor();
        let cols = cells.letters().find(|l| l.col == caret.col).map_or(1, |l| l.cols);
        let (left, right) = (snap(x(caret.col)), snap(x(caret.col + cols)));
        let (thin, hair) = (snap(1.5).max(1.0 / scale), 1.0 / scale);
        match caret.shape {
            _ if !caret.on => {
                let sides = [
                    [left, 0.0, right - left, hair],
                    [left, high - hair, right - left, hair],
                    [left, hair, hair, high - 2.0 * hair],
                    [right - hair, hair, hair, high - 2.0 * hair],
                ];
                over = sides.into_iter().fold(over, |over, side| over.rect(side, ink));
            }
            Caret::Block => fills.push((caret.col, caret.col + cols, ink)),
            Caret::Under => over = over.rect([left, high - 2.0 * thin, right - left, thin], ink),
            Caret::Beam => over = over.rect([left, 0.0, thin, high], ink),
        }
    }
    Drawn { fills, runs, over }
}

/// The lines under and through letters. They go on from one column to the next.
fn lines(over: Shape, style: Style, [from, to]: [f32; 2], cell: Cell, fore: Rgba, under: Rgba) -> Shape {
    let Cell { high, scale, .. } = cell;
    let snap = |v: f32| (v * scale).round() / scale;
    let thin = snap(1.0).max(1.0 / scale);
    let (left, right) = (snap(from), snap(to));
    let y = snap(high * 0.80);
    let line = |over: Shape, y, ink| over.rect([left, y, right - left, thin], ink);
    let over = match style.line() {
        Some(Style::UNDER) => line(over, y, under),
        Some(Style::DOUBLE) => line(line(over, y, under), y + 2.0 * thin, under),
        Some(Style::CURL) => {
            // One wave for each cell, so that it goes on in the next.
            let point = |i: u32| {
                let share = i as f32 / 8.0;
                [from + (to - from) * share, y + 1.0 + 1.3 * (share * std::f32::consts::TAU).sin()]
            };
            over.stroke((0..=8).map(point).collect::<Vec<_>>(), thin, under)
        }
        Some(style) if style == Style::DOTS || style == Style::DASHES => {
            let count = if style == Style::DOTS { 3 } else { 1 };
            let part = (right - left) / count as f32;
            (0..count).fold(over, |over, i| {
                let x = snap(left + part * i as f32);
                over.rect([x, y, if count == 1 { snap(part * 0.6) } else { thin }, thin], under)
            })
        }
        _ => over,
    };
    if style.has(Style::STRIKE) { over.rect([left, snap(high * 0.52), right - left, thin], fore) } else { over }
}
