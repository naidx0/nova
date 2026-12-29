//! Rows as they are kept and sent: made out of the emulator's cells, wrapped anew at another width, and turned back into
//! the bytes that would draw them.

use alacritty_terminal::{
    grid::Row,
    index::Column,
    term::cell::{Cell, Flags},
    term::color::Colors,
    vte::ansi::{Color, NamedColor},
};
use nova_model::terminal::{Cells, Ink, Letter, Piece, Style};
use std::fmt::Write;

/// Puts letters together into a row.
#[derive(Default)]
struct Build {
    text: String,
    pieces: Vec<Piece>,
    links: Vec<Box<str>>,
}

impl Build {
    /// `look` is as in a `Piece`, without a length or a link.
    fn add(&mut self, letter: &str, cols: u16, mut look: Piece, link: Option<&str>) {
        look.link = link.map_or(0, |link| {
            let at = self.links.iter().position(|l| &**l == link).unwrap_or_else(|| {
                self.links.push(link.into());
                self.links.len() - 1
            });
            at as u16 + 1
        });
        (look.bytes, look.cols) = (letter.len() as u16, cols);
        self.text.push_str(letter);
        if let Some(last) = self.pieces.last_mut()
            && !look.style.has(Style::ONE)
            && (Piece { bytes: look.bytes, cols, ..*last }) == look
        {
            last.bytes += look.bytes;
            last.cols += cols;
            return;
        }
        self.pieces.push(look);
    }

    fn done(mut self, wraps: bool) -> Cells {
        let plain = |p: &Piece| (Piece { bytes: 0, cols: 0, ..*p }) == Piece::default();
        if !wraps {
            while let Some(last) = self.pieces.last_mut().filter(|p| plain(p)) {
                let keep = self.text.trim_end_matches(' ').len();
                let blank = (self.text.len() - keep).min(last.bytes.into());
                self.text.truncate(self.text.len() - blank);
                last.bytes -= blank as u16;
                last.cols -= blank as u16;
                if last.bytes > 0 {
                    break;
                }
                self.pieces.pop();
            }
        }
        self.pieces.pop_if(|p| plain(p));
        let (text, pieces, links) = (self.text.into(), self.pieces.into(), self.links.into());
        Cells { text, pieces, links, wraps }
    }
}

pub fn ink(color: Color, colors: &Colors) -> Ink {
    let rgb = |n: usize| colors[n].map(|c| Ink::Rgb(c.r, c.g, c.b));
    match color {
        Color::Spec(c) => Ink::Rgb(c.r, c.g, c.b),
        Color::Indexed(n) => rgb(n.into()).unwrap_or(Ink::Palette(n)),
        Color::Named(name) if (name as usize) < 16 => rgb(name as usize).unwrap_or(Ink::Palette(name as u8)),
        // The usual ones go with the frame.
        Color::Named(_) => Ink::Plain,
    }
}

fn look(cell: &Cell, colors: &Colors) -> Piece {
    let pairs = [
        (Flags::BOLD, Style::BOLD),
        (Flags::DIM, Style::DIM),
        (Flags::ITALIC, Style::ITALIC),
        (Flags::INVERSE, Style::INVERSE),
        (Flags::HIDDEN, Style::HIDDEN),
        (Flags::STRIKEOUT, Style::STRIKE),
        (Flags::WIDE_CHAR, Style::WIDE),
    ];
    let mut style =
        pairs.iter().filter(|(f, _)| cell.flags.contains(*f)).fold(Style::default(), |s, (_, o)| s.with(*o));
    let lines = [
        (Flags::UNDERLINE, Style::UNDER),
        (Flags::DOUBLE_UNDERLINE, Style::DOUBLE),
        (Flags::UNDERCURL, Style::CURL),
        (Flags::DOTTED_UNDERLINE, Style::DOTS),
        (Flags::DASHED_UNDERLINE, Style::DASHES),
    ];
    if let Some((_, line)) = lines.iter().find(|(f, _)| cell.flags.contains(*f)) {
        style = style.with(*line);
    }
    Piece {
        style,
        fore: ink(cell.fg, colors),
        // A default background is asked for by name, so that the plain one stays plain.
        back: if cell.bg == Color::Named(NamedColor::Background) { Ink::Plain } else { ink(cell.bg, colors) },
        under: cell.underline_color().map_or(Ink::Plain, |c| ink(c, colors)),
        ..Piece::default()
    }
}

pub fn row(cells: &Row<Cell>, colors: &Colors) -> Cells {
    let wraps = cells.len() > 0 && cells[Column(cells.len() - 1)].flags.contains(Flags::WRAPLINE);
    let blank = Cell::default();
    let end = if wraps { cells.len() } else { cells.into_iter().rposition(|c| *c != blank).map_or(0, |at| at + 1) };
    let mut build = Build::default();
    let mut before: Option<(&Cell, Piece)> = None;
    let mut letter = String::new();
    for cell in cells.into_iter().take(end) {
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let mut look = match before {
            Some((b, look))
                if (b.fg, b.bg, b.flags) == (cell.fg, cell.bg, cell.flags)
                    && b.extra.is_none()
                    && cell.extra.is_none() =>
            {
                look
            }
            _ => look(cell, colors),
        };
        before = Some((cell, look));
        letter.clear();
        // The emulator keeps a tab where one was; everybody else sees a blank.
        letter.push(if cell.c.is_control() { ' ' } else { cell.c });
        letter.extend(cell.zerowidth().into_iter().flatten().take(16));
        if letter.chars().nth(1).is_some() {
            look.style = look.style.with(Style::ONE);
        }
        let cols = if look.style.has(Style::WIDE) { 2 } else { 1 };
        build.add(&letter, cols, look, cell.hyperlink().as_ref().map(|h| h.uri()));
    }
    build.done(wraps)
}

/// One line that filled these rows, in rows of another width.
pub fn wrap(rows: &[Cells], cols: u16) -> Vec<Cells> {
    let (mut all, mut build, mut at) = (vec![], Build::default(), 0);
    for (row, Letter { text, cols: wide, look, .. }) in rows.iter().flat_map(|r| r.letters().map(move |l| (r, l))) {
        if at + wide > cols && at > 0 {
            all.push(std::mem::take(&mut build).done(true));
            at = 0;
        }
        let link = look.link.checked_sub(1).and_then(|n| row.links.get(usize::from(n)));
        build.add(text, wide, look, link.map(|l| &**l));
        at += wide;
    }
    all.push(build.done(rows.last().is_some_and(|r| r.wraps)));
    all
}

/// What a person gets who copies these rows, from a column of the first to a column of the last.
pub fn words<'a>(rows: impl Iterator<Item = &'a Cells>, from: u16, to: u16) -> String {
    let mut out = String::new();
    let mut rows = rows.enumerate().peekable();
    while let Some((i, row)) = rows.next() {
        let last = rows.peek().is_none();
        let (from, to) = (if i == 0 { from } else { 0 }, if last { to } else { u16::MAX });
        row.letters().filter(|l| l.col >= from && l.col < to).for_each(|l| out.push_str(l.text));
        if !row.wraps {
            out.truncate(out.trim_end_matches(' ').len());
            if !last {
                out.push('\n');
            }
        }
    }
    out
}

/// The bytes that draw these rows again, each on a line of its own unless it goes on.
pub fn bytes<'a>(rows: impl Iterator<Item = &'a Cells>) -> String {
    let mut out = String::new();
    let mut wrapped = true;
    for row in rows {
        if !wrapped {
            out.push_str("\r\n");
        }
        wrapped = row.wraps;
        let mut now = Piece::default();
        for letter in row.letters() {
            let look = Piece { bytes: 0, cols: 0, ..letter.look };
            if look != now {
                paint(&mut out, look, now.link, row);
                now = look;
            }
            out.push_str(letter.text);
        }
        if now != Piece::default() {
            paint(&mut out, Piece::default(), now.link, row);
        }
    }
    out
}

fn paint(out: &mut String, look: Piece, link: u16, row: &Cells) {
    out.push_str("\x1b[0");
    let simple = [
        (Style::BOLD, 1),
        (Style::DIM, 2),
        (Style::ITALIC, 3),
        (Style::INVERSE, 7),
        (Style::HIDDEN, 8),
        (Style::STRIKE, 9),
    ];
    for (_, n) in simple.iter().filter(|(s, _)| look.style.has(*s)) {
        let _ = write!(out, ";{n}");
    }
    if let Some(line) = look.style.line() {
        let _ = write!(out, ";4:{}", line.0 >> 8);
    }
    for (kind, ink) in [(38, look.fore), (48, look.back), (58, look.under)] {
        let _ = match ink {
            Ink::Plain => Ok(()),
            Ink::Palette(n) => write!(out, ";{kind}:5:{n}"),
            Ink::Rgb(r, g, b) => write!(out, ";{kind}:2::{r}:{g}:{b}"),
        };
    }
    out.push('m');
    if look.link != link {
        let to = look.link.checked_sub(1).and_then(|n| row.links.get(usize::from(n)));
        let _ = write!(out, "\x1b]8;;{}\x1b\\", to.map_or("", |l| l));
    }
}
