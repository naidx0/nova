//! Rows that left the screen. The emulator would keep 24 bytes for each cell; here a row is its letters, and a few bytes more
//! where its look changes. The rows lie one behind the other in blocks, and the older blocks are pressed when there is time.

use crate::row::wrap;
use nova_model::terminal::{Cells, Ink, Line, Piece, Spot, Style};
use std::{
    borrow::Cow,
    collections::VecDeque,
    io::{Read, Write},
    ops::Range,
};

/// How many rows are kept. In the tests of this file all is smaller, so that they come to every edge.
pub const ROWS: usize = if cfg!(test) { 400 } else { 100_000 };
/// So many of the newest are never pressed: they are read again and again.
const NEAR: u64 = if cfg!(test) { 50 } else { 2_000 };
/// A block with so many bytes is full.
const BLOCK: usize = if cfg!(test) { 512 } else { 64 << 10 };

/// Rows without a gap. Which line each belongs to follows from the first one: after a row that does not go on comes the next.
struct Block {
    n: u64,
    line: u64,
    part: u32,
    rows: u64,
    /// The most columns that one of them takes, and whether one of them is only a part of its line.
    wide: u16,
    parts: bool,
    bytes: Vec<u8>,
    /// How many bytes these are when they are not pressed.
    pressed: Option<usize>,
}

#[derive(Default)]
pub struct History {
    blocks: VecDeque<Block>,
    /// The number of the oldest.
    pub first: u64,
    end: u64,
    next: (u64, u32),
}

impl History {
    /// So many bytes its rows have in memory.
    pub fn holds(&self) -> usize {
        self.blocks.iter().map(|it| size_of::<Block>() + it.bytes.capacity()).sum()
    }

    /// The number of the row after the newest: the first one on the screen.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// The line and the part that the row after the newest is.
    pub fn next(&self) -> (u64, u32) {
        self.next
    }

    pub fn push(&mut self, cells: &Cells) {
        if self.blocks.back().is_none_or(|it| it.pressed.is_some() || it.bytes.len() >= BLOCK) {
            if let Some(full) = self.blocks.back_mut() {
                full.bytes.shrink_to_fit();
            }
            let (n, (line, part)) = (self.end, self.next);
            self.blocks.push_back(Block {
                n,
                line,
                part,
                rows: 0,
                wide: 0,
                parts: false,
                bytes: vec![],
                pressed: None,
            });
        }
        if let Some(block) = self.blocks.back_mut() {
            pack(&mut block.bytes, cells);
            block.rows += 1;
            block.wide = block.wide.max(cells.cols());
            block.parts |= cells.wraps || self.next.1 > 0;
        }
        self.next = after(self.next, cells.wraps);
        self.end += 1;
        self.sheds();
    }

    /// Lets go of the oldest when there are too many.
    fn sheds(&mut self) {
        self.first = self.first.max(self.end.saturating_sub(ROWS as u64));
        while self.blocks.front().is_some_and(|it| it.n + it.rows <= self.first) {
            self.blocks.pop_front();
        }
    }

    /// Takes out the rows from this number on.
    pub fn cut(&mut self, n: u64) -> Vec<Cells> {
        let n = n.clamp(self.first, self.end);
        let out = self.rows(n).map(|it| it.row).collect();
        self.blocks.retain(|it| n > self.first && it.n < n);
        (self.end, self.next) = (n, (n, 0));
        if let Some(block) = self.blocks.back_mut() {
            let rows = block.open(n);
            self.next = (rows.line, rows.part);
            let bytes = rows.bytes[..rows.at].to_vec();
            (block.rows, block.bytes, block.pressed) = (n - block.n, bytes, None);
        }
        out
    }

    /// The rows from this number on.
    pub fn rows(&self, from: u64) -> impl Iterator<Item = Line> {
        let from = from.max(self.first);
        let at = self.blocks.partition_point(|it| it.n + it.rows <= from);
        self.blocks.range(at..).flat_map(move |it| it.open(from))
    }

    /// All of them, the newest first.
    pub fn back(&self) -> impl Iterator<Item = Line> {
        self.blocks.iter().rev().flat_map(|it| it.open(self.first).collect::<Vec<_>>().into_iter().rev())
    }

    pub fn clear(&mut self) {
        // Numbers and lines go on, so that nothing old is taken for something new.
        self.first = self.end.max(self.next.0);
        (self.end, self.next) = (self.first, (self.first, 0));
        self.blocks.clear();
    }

    /// The same lines in rows of another width. A block in which each line has room stays as it is.
    pub fn wrap(&mut self, before: u16, cols: u16) {
        let (first, blocks) = (self.first, std::mem::take(&mut self.blocks));
        let Some(line) = blocks.front().map(|it| it.open(first).line) else { return };
        (self.end, self.next) = (first, (line, 0));
        let mut line: Vec<Cells> = vec![];
        for mut block in blocks {
            if line.is_empty() && !block.parts && block.n >= first && (cols >= before || block.wide <= cols) {
                (block.n, block.line) = (self.end, self.next.0);
                (self.end, self.next.0) = (self.end + block.rows, self.next.0 + block.rows);
                self.blocks.push_back(block);
                self.sheds();
                continue;
            }
            for row in block.open(first).map(|it| it.row) {
                let ends = !row.wraps;
                line.push(row);
                if ends {
                    wrap(&std::mem::take(&mut line), cols).iter().for_each(|row| self.push(row));
                }
            }
        }
        // It goes on on the screen.
        if !line.is_empty() {
            wrap(&line, cols).iter().for_each(|row| self.push(row));
        }
    }

    /// Which row this is now.
    pub fn find(&self, spot: Spot, era: u64, cols: u16) -> Option<u64> {
        match spot {
            Spot::Row { era: then, n } => (then == era).then_some(n),
            Spot::Line { line, col } => {
                // Its first rows can be the last ones of the block before.
                let at = self.blocks.partition_point(|it| it.line < line).saturating_sub(1);
                let rows = self.blocks.range(at..).flat_map(|it| {
                    let mut rows = it.open(self.first);
                    std::iter::from_fn(move || rows.pass())
                });
                let mut rows = rows.skip_while(|it| it.line < line).peekable();
                let start = rows.peek().map_or(self.end, |it| it.n);
                let parts = rows.take_while(|it| it.line == line).count() as u64;
                Some(start + u64::from(col / u32::from(cols.max(1))).min(parts.saturating_sub(1)))
            }
        }
    }

    /// The oldest block that is not pressed, once it is far enough above the screen.
    fn loose(&self) -> Option<usize> {
        let at = self.blocks.iter().position(|it| it.pressed.is_none())?;
        (self.blocks[at].n + self.blocks[at].rows + NEAR <= self.end).then_some(at)
    }

    pub fn is_loose(&self) -> bool {
        self.loose().is_some()
    }

    /// Presses one block. That takes less than a millisecond.
    pub fn presses(&mut self) {
        let Some(at) = self.loose() else { return };
        let block = &mut self.blocks[at];
        let mut small = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
        if small.write_all(&block.bytes).is_ok()
            && let Ok(mut small) = small.finish()
        {
            small.shrink_to_fit();
            block.pressed = Some(block.bytes.len());
            block.bytes = small;
        }
    }
}

fn after((line, part): (u64, u32), wraps: bool) -> (u64, u32) {
    if wraps { (line, part + 1) } else { (line + 1, 0) }
}

impl Block {
    /// Its rows from this number on.
    fn open(&self, from: u64) -> Rows<'_> {
        let bytes = match self.pressed {
            None => Cow::Borrowed(&*self.bytes),
            Some(size) => {
                let mut all = Vec::with_capacity(size);
                let _ = flate2::read::DeflateDecoder::new(&*self.bytes).read_to_end(&mut all);
                Cow::Owned(all)
            }
        };
        let mut rows = Rows { bytes, at: 0, n: self.n, line: self.line, part: self.part };
        while rows.n < from && rows.pass().is_some() {}
        rows
    }
}

/// The rows of a block. The next one is `n` and begins at `at`.
struct Rows<'a> {
    bytes: Cow<'a, [u8]>,
    at: usize,
    n: u64,
    line: u64,
    part: u32,
}

/// Where a row lies: how it looks, and its letters.
struct Lies {
    n: u64,
    line: u64,
    part: u32,
    wraps: bool,
    looks: Range<usize>,
    text: Range<usize>,
}

impl Rows<'_> {
    fn pass(&mut self) -> Option<Lies> {
        let mut rest = self.bytes.get(self.at..).filter(|it| !it.is_empty())?;
        let head = number(&mut rest);
        let looks = if head & 2 == 0 { 0 } else { number(&mut rest) };
        let from = self.bytes.len() - rest.len();
        let (looks, text) = (from..from + looks, from + looks..from + looks + (head >> 2));
        let it = Lies { n: self.n, line: self.line, part: self.part, wraps: head & 1 != 0, looks, text };
        (self.at, self.n) = (it.text.end, self.n + 1);
        (self.line, self.part) = after((it.line, it.part), it.wraps);
        Some(it)
    }
}

impl Iterator for Rows<'_> {
    type Item = Line;

    fn next(&mut self) -> Option<Line> {
        let Lies { n, line, part, wraps, looks, text } = self.pass()?;
        let words = |bytes: &[u8]| String::from_utf8_lossy(bytes).into();
        let mut row = Cells { text: words(&self.bytes[text]), wraps, ..Cells::default() };
        let mut looks = &self.bytes[looks];
        if !looks.is_empty() {
            row.pieces = (0..number(&mut looks)).map(|_| piece(&mut looks)).collect();
            let links = number(&mut looks);
            let mut link = |_| {
                let size = number(&mut looks);
                let (link, rest) = looks.split_at(size);
                looks = rest;
                words(link)
            };
            row.links = (0..links).map(&mut link).collect();
        }
        Some(Line { n, line, part, row })
    }
}

/// A row as bytes: how many letters it has, then how it looks when that is not plain, then the letters.
fn pack(out: &mut Vec<u8>, cells: &Cells) {
    let looks = !cells.pieces.is_empty() || !cells.links.is_empty();
    put(out, cells.text.len() << 2 | usize::from(looks) << 1 | usize::from(cells.wraps));
    if looks {
        let from = out.len();
        put(out, cells.pieces.len());
        cells.pieces.iter().for_each(|it| pack_piece(out, it));
        put(out, cells.links.len());
        for link in &cells.links {
            put(out, link.len());
            out.extend(link.as_bytes());
        }
        // How many bytes that is belongs before them.
        let size = out.len() - from;
        put(out, size);
        out[from..].rotate_left(size);
    }
    out.extend(cells.text.as_bytes());
}

/// Most of its twenty bytes are nothing nearly always. The first one says which of the others there are.
fn pack_piece(out: &mut Vec<u8>, it: &Piece) {
    let inks = [it.fore, it.back, it.under];
    let [fore, back, under] = inks.map(|ink| (u32::from(ink) >> 24) as u8);
    let (style, odd) = (it.style != Style::default(), it.cols != it.bytes || it.link > 0);
    out.push(fore | back << 2 | under << 4 | u8::from(style) << 6 | u8::from(odd) << 7);
    put(out, it.bytes.into());
    if style {
        out.extend(it.style.0.to_le_bytes());
    }
    for ink in inks {
        match ink {
            Ink::Plain => {}
            Ink::Palette(n) => out.push(n),
            Ink::Rgb(r, g, b) => out.extend([r, g, b]),
        }
    }
    if odd {
        put(out, it.cols.into());
        put(out, it.link.into());
    }
}

fn piece(from: &mut &[u8]) -> Piece {
    let [has] = some(from);
    let bytes = number(from) as u16;
    let style = if has & 1 << 6 == 0 { Style::default() } else { Style(u16::from_le_bytes(some(from))) };
    let [fore, back, under] = [0, 2, 4].map(|at| match has >> at & 3 {
        0 => Ink::Plain,
        1 => Ink::Palette(some::<1>(from)[0]),
        _ => {
            let [r, g, b] = some(from);
            Ink::Rgb(r, g, b)
        }
    });
    let (cols, link) = if has >> 7 == 0 { (bytes, 0) } else { (number(from) as u16, number(from) as u16) };
    Piece { bytes, cols, style, fore, back, under, link }
}

fn some<const N: usize>(from: &mut &[u8]) -> [u8; N] {
    let Some((it, rest)) = from.split_first_chunk() else { return [0; N] };
    *from = rest;
    *it
}

/// Seven bits to a byte, and one that says whether more follow: nearly all numbers here are small.
fn put(out: &mut Vec<u8>, mut n: usize) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn number(from: &mut &[u8]) -> usize {
    let mut n = 0;
    for shift in (0..usize::BITS).step_by(7) {
        let [byte] = some(from);
        n |= usize::from(byte & 127) << shift;
        if byte < 128 {
            break;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::row::tests::{any, luck};

    /// The same as a list of rows, the simplest way there is.
    #[derive(Default)]
    struct List {
        rows: Vec<Line>,
        first: u64,
    }

    impl List {
        fn next(&self) -> (u64, u32) {
            self.rows.last().map_or((self.first, 0), |it| after((it.line, it.part), it.row.wraps))
        }

        fn push(&mut self, row: Cells) {
            let (line, part) = self.next();
            self.rows.push(Line { n: 0, line, part, row });
        }

        /// After each step: which are too many, and what number each has.
        fn counts(&mut self) {
            let over = self.rows.len().saturating_sub(ROWS);
            self.rows.drain(..over);
            self.first += over as u64;
            self.rows.iter_mut().zip(self.first..).for_each(|(it, n)| it.n = n);
        }

        fn wrap(&mut self, cols: u16) {
            let rows = std::mem::take(&mut self.rows);
            for line in rows.chunk_by(|a, b| a.line == b.line) {
                let all: Vec<Cells> = line.iter().map(|it| it.row.clone()).collect();
                let new = wrap(&all, cols).into_iter().zip(0..);
                self.rows.extend(new.map(|(row, part)| Line { n: 0, line: line[0].line, part, row }));
            }
        }
    }

    fn same<'a>(mut rows: impl Iterator<Item = Line>, mut list: impl Iterator<Item = &'a Line>) -> bool {
        list.all(|it| rows.next().as_ref() == Some(it)) && rows.next().is_none()
    }

    #[test]
    fn rows_in_blocks_are_those_of_a_list_whatever_is_done_to_them() {
        let mut pressed = 0;
        for seed in 1..20 {
            let (mut chance, mut cols) = (seed * 7919, 80);
            let (mut list, mut history) = (List::default(), History::default());
            for step in 0..60 {
                match luck(&mut chance, 12) {
                    0 => {
                        let all = history.end() - history.first;
                        let n = history.end()
                            - [luck(&mut chance, 60).min(all), all][usize::from(luck(&mut chance, 6) == 0)];
                        let out = list.rows.split_off((n - list.first) as usize);
                        assert_eq!(history.cut(n), out.into_iter().map(|it| it.row).collect::<Vec<_>>());
                    }
                    1 if luck(&mut chance, 4) == 0 => {
                        history.clear();
                        list = List { first: (list.first + list.rows.len() as u64).max(list.next().0), rows: vec![] };
                    }
                    2 | 3 => {
                        let before = std::mem::replace(&mut cols, 2 + luck(&mut chance, 100) as u16);
                        history.wrap(before, cols);
                        list.wrap(cols);
                    }
                    4 | 5 => {
                        while history.is_loose() {
                            history.presses();
                            pressed += 1;
                        }
                    }
                    _ => {
                        // Now lines that go over several rows, now a whole block of short ones.
                        let short = luck(&mut chance, 2) == 0;
                        for _ in 0..luck(&mut chance, 80) {
                            let line = any(&mut chance);
                            let line = if short { Cells { wraps: false, ..wrap(&[line], 6).remove(0) } } else { line };
                            for row in wrap(&[line], cols) {
                                history.push(&row);
                                list.push(row);
                            }
                        }
                    }
                }
                list.counts();
                let at = format!("seed {seed}, step {step}");
                assert_eq!((history.first, history.next()), (list.first, list.next()), "{at}");
                assert_eq!(history.end(), list.first + list.rows.len() as u64, "{at}");
                assert!(same(history.rows(0), list.rows.iter()), "{at}");
                assert!(same(history.back(), list.rows.iter().rev()), "{at}, from the newest");
                let from = luck(&mut chance, 1 + list.rows.len() as u64) as usize;
                assert!(same(history.rows(list.first + from as u64), list.rows[from..].iter()), "{at}, from {from}");
                let (line, col) = (luck(&mut chance, 2 + list.next().0), luck(&mut chance, 300) as u32);
                let there = list.rows.partition_point(|it| it.line < line);
                let parts = list.rows[there..].iter().take_while(|it| it.line == line).count();
                let n = there + ((col / u32::from(cols)) as usize).min(parts.saturating_sub(1));
                assert_eq!(history.find(Spot::Line { line, col }, 0, cols), Some(list.first + n as u64), "{at}");
            }
        }
        assert!(pressed > 100, "only {pressed} pieces were pressed");
    }
}
