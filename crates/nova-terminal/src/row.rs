//! Rows as they are kept and sent: made out of the emulator's cells, wrapped anew at another width, and turned back into
//! the bytes that would draw them.

use alacritty_terminal::{
    grid::Row,
    index::Column,
    term::cell::{Cell, Flags},
    term::color::Colors,
    vte::ansi::{Color, NamedColor},
};
use nova_model::terminal::{Cells, Ink, Piece, Style};
use std::{borrow::Borrow, fmt::Write};

/// Puts letters together into a row.
#[derive(Default)]
struct Build {
    text: String,
    pieces: Vec<Piece>,
    links: Vec<Box<str>>,
}

impl Build {
    /// One letter, or several that look the same. `look` is as in a `Piece`, without a length or a link.
    fn add(&mut self, letters: &str, cols: u16, mut look: Piece, link: Option<&str>) {
        look.link = link.map_or(0, |link| {
            let at = self.links.iter().position(|l| &**l == link).unwrap_or_else(|| {
                self.links.push(link.into());
                self.links.len() - 1
            });
            at as u16 + 1
        });
        (look.bytes, look.cols) = (letters.len() as u16, cols);
        self.text.push_str(letters);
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
    let mut build = Build { text: String::with_capacity(end), ..Build::default() };
    let mut before: Option<&Cell> = None;
    let mut letter = String::new();
    for cell in cells.into_iter().take(end) {
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        // The emulator keeps a tab where one was; everybody else sees a blank.
        let c = if cell.c.is_control() { ' ' } else { cell.c };
        let cols = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        // Nearly every letter looks as the one before, and a flood of them comes by here.
        let same = |b: &Cell| b.flags == cell.flags && b.fg == cell.fg && b.bg == cell.bg && b.extra.is_none();
        if cell.extra.is_none()
            && before.is_some_and(same)
            && let Some(last) = build.pieces.last_mut()
        {
            build.text.push(c);
            last.bytes += c.len_utf8() as u16;
            last.cols += cols;
            continue;
        }
        before = Some(cell);
        let mut look = look(cell, colors);
        letter.clear();
        letter.push(c);
        letter.extend(cell.zerowidth().into_iter().flatten().take(16));
        if letter.chars().nth(1).is_some() {
            look.style = look.style.with(Style::ONE);
        }
        build.add(&letter, cols, look, cell.hyperlink().as_ref().map(|h| h.uri()));
    }
    build.done(wraps)
}

/// One line that filled these rows, in rows of another width.
pub fn wrap(rows: &[Cells], cols: u16) -> Vec<Cells> {
    let (mut all, mut build, mut at) = (vec![], Build::default(), 0);
    for row in rows {
        let mut rest = &*row.text;
        // Past the last piece everything is plain.
        for look in row.pieces.iter().copied().chain([Piece { bytes: u16::MAX, ..Piece::default() }]) {
            let mut text;
            (text, rest) = rest.split_at(rest.floor_char_boundary(look.bytes.into()));
            let link = look.link.checked_sub(1).and_then(|n| row.links.get(usize::from(n)));
            let (one, quick) = (look.style.has(Style::ONE), text.is_ascii());
            let wide = if one { look.cols.max(1) } else { 1 + u16::from(look.style.has(Style::WIDE)) };
            while !text.is_empty() {
                let room = usize::from((cols - at) / wide);
                if room == 0 && at > 0 {
                    all.push(std::mem::take(&mut build).done(true));
                    at = 0;
                    continue;
                }
                // As many letters as this row has room for.
                let upto = match () {
                    () if one => text.len(),
                    () if quick => room.min(text.len()),
                    () => text.char_indices().nth(room.max(1)).map_or(text.len(), |(at, _)| at),
                };
                let letters;
                (letters, text) = text.split_at(upto);
                let count = if one {
                    1
                } else if quick {
                    letters.len()
                } else {
                    letters.chars().count()
                };
                let took = count as u16 * wide;
                build.add(letters, took, look, link.map(|l| &**l));
                at += took;
            }
        }
    }
    all.push(build.done(rows.last().is_some_and(|r| r.wraps)));
    all
}

/// What a person gets who copies these rows, from a column of the first to a column of the last.
pub fn words<T: Borrow<Cells>>(rows: impl Iterator<Item = T>, from: u16, to: u16) -> String {
    let mut out = String::new();
    let mut rows = rows.enumerate().peekable();
    while let Some((i, row)) = rows.next() {
        let (last, row) = (rows.peek().is_none(), row.borrow());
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alacritty_terminal::term::cell::Hyperlink;

    /// By chance, but the same each time.
    pub fn luck(seed: &mut u64, below: u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed % below
    }

    /// A row with anything that one can have.
    pub fn any(seed: &mut u64) -> Cells {
        let mut build = Build::default();
        for _ in 0..luck(seed, 7) {
            const KINDS: [(&str, Style, u16); 5] = [
                ("x", Style(0), 1),
                (" ", Style(0), 1),
                ("é", Style(0), 1),
                ("好", Style::WIDE, 2),
                ("e\u{301}", Style::ONE, 1),
            ];
            let (letter, kind, cols) = KINDS[luck(seed, 5) as usize];
            let mut ink = || match luck(seed, 6) {
                0 => Ink::Palette(luck(seed, 256) as u8),
                1 => Ink::Rgb(luck(seed, 256) as u8, 0, luck(seed, 256) as u8),
                _ => Ink::Plain,
            };
            let (fore, back, under) = (ink(), ink(), ink());
            let style = [kind, kind, kind.with(Style::BOLD), kind.with(Style::CURL)][luck(seed, 4) as usize];
            let look = Piece { style, fore, back, under, ..Piece::default() };
            let link = [None, None, None, Some("https://a.example/b"), Some("c")][luck(seed, 5) as usize];
            for _ in 0..1 + luck(seed, 40) {
                build.add(letter, cols, look, link);
            }
        }
        build.done(false)
    }

    /// Letter by letter, as one would do it who does not care how long it takes.
    fn slowly(rows: &[Cells], cols: u16) -> Vec<Cells> {
        let (mut all, mut build, mut at) = (vec![], Build::default(), 0);
        for (row, letter) in rows.iter().flat_map(|row| row.letters().map(move |letter| (row, letter))) {
            if at + letter.cols > cols && at > 0 {
                all.push(std::mem::take(&mut build).done(true));
                at = 0;
            }
            let link = letter.look.link.checked_sub(1).map(|n| &*row.links[usize::from(n)]);
            build.add(letter.text, letter.cols, letter.look, link);
            at += letter.cols;
        }
        all.push(build.done(rows.last().is_some_and(|row| row.wraps)));
        all
    }

    /// Each cell looked at as if there were no other.
    fn by_itself(cells: &Row<Cell>) -> Cells {
        let mut build = Build::default();
        for cell in cells.into_iter().filter(|it| !it.flags.contains(Flags::WIDE_CHAR_SPACER)) {
            let mut look = look(cell, &Colors::default());
            let letter: String = [cell.c].into_iter().chain(cell.zerowidth().into_iter().flatten().copied()).collect();
            look.style = if letter.chars().count() > 1 { look.style.with(Style::ONE) } else { look.style };
            let cols = if look.style.has(Style::WIDE) { 2 } else { 1 };
            build.add(&letter, cols, look, cell.hyperlink().as_ref().map(|it| it.uri()));
        }
        build.done(false)
    }

    #[test]
    fn letters_that_go_in_together_look_as_each_by_itself() {
        let mut seed = 104_729;
        for _ in 0..2_000 {
            let mut cells = Row::<Cell>::new(60);
            let (mut at, mut like) = (0, Cell::default());
            while at < 50 {
                // Nearly as the one before, so that only one thing is another.
                match luck(&mut seed, 12) {
                    0 => {
                        like.fg = [Color::Indexed(3), Color::Named(NamedColor::Foreground)][luck(&mut seed, 2) as usize]
                    }
                    1 => {
                        like.bg = [Color::Indexed(4), Color::Named(NamedColor::Background)][luck(&mut seed, 2) as usize]
                    }
                    2 => like.flags.toggle(Flags::BOLD),
                    3 => like.c = ['x', ' ', 'é'][luck(&mut seed, 3) as usize],
                    _ => {}
                }
                let mut cell = like.clone();
                match luck(&mut seed, 16) {
                    0 => cell.push_zerowidth('\u{301}'),
                    1 => cell.set_hyperlink(Some(Hyperlink::new(Some("1"), "https://a.example/b".to_owned()))),
                    2 => cell.set_underline_color(Some(Color::Indexed(5))),
                    3 | 4 => {
                        // It takes the next cell, too.
                        (cell.c, cell.flags) = ('好', cell.flags | Flags::WIDE_CHAR);
                        cells[Column(at + 1)].flags = Flags::WIDE_CHAR_SPACER;
                    }
                    _ => {}
                }
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                cells[Column(at)] = cell;
                at += if wide { 2 } else { 1 };
            }
            assert_eq!(row(&cells, &Colors::default()), by_itself(&cells));
        }
    }

    #[test]
    fn a_line_goes_into_rows_as_it_would_letter_by_letter() {
        let mut seed = 7919;
        for _ in 0..600 {
            // From one width to the next, as when somebody pulls at the window.
            let mut rows = vec![any(&mut seed)];
            for _ in 0..3 {
                let cols = 2 + luck(&mut seed, 60) as u16;
                let new = wrap(&rows, cols);
                assert_eq!(new, slowly(&rows, cols), "{rows:?} in {cols} columns");
                rows = new;
            }
        }
    }
}
