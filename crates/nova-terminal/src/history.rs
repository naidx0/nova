//! Rows that left the screen. The emulator would keep 24 bytes for each cell; here a row is its letters.

use crate::row::wrap;
use nova_model::terminal::{Cells, Line, Spot};
use std::collections::VecDeque;

/// How many rows are kept.
pub const ROWS: usize = 100_000;

struct Old {
    line: u64,
    part: u32,
    cells: Cells,
}

#[derive(Default)]
pub struct History {
    rows: VecDeque<Old>,
    /// The number of the oldest.
    pub first: u64,
}

impl History {
    /// The number of the row after the newest: the first one on the screen.
    pub fn end(&self) -> u64 {
        self.first + self.rows.len() as u64
    }

    /// The line and the part that the row after the newest is.
    pub fn next(&self) -> (u64, u32) {
        match self.rows.back() {
            Some(old) if old.cells.wraps => (old.line, old.part + 1),
            Some(old) => (old.line + 1, 0),
            None => (self.first, 0),
        }
    }

    pub fn push(&mut self, cells: Cells) {
        let (line, part) = self.next();
        self.rows.push_back(Old { line, part, cells });
        while self.rows.len() > ROWS {
            self.rows.pop_front();
            self.first += 1;
        }
    }

    /// Takes out the rows from this number on.
    pub fn cut(&mut self, n: u64) -> Vec<Cells> {
        let at = (n.saturating_sub(self.first) as usize).min(self.rows.len());
        self.rows.drain(at..).map(|old| old.cells).collect()
    }

    pub fn get(&self, n: u64) -> Option<Line> {
        let old = self.rows.get(usize::try_from(n.checked_sub(self.first)?).ok()?)?;
        Some(Line { n, line: old.line, part: old.part, row: old.cells.clone() })
    }

    pub fn cells(&self) -> impl DoubleEndedIterator<Item = (u64, &Cells)> + ExactSizeIterator {
        self.rows.iter().enumerate().map(|(i, old)| (self.first + i as u64, &old.cells))
    }

    pub fn clear(&mut self) {
        // Numbers and lines go on, so that nothing old is taken for something new.
        self.first = self.end().max(self.next().0);
        // Its room is kept: given back and asked for again by every `clear`, macOS would add it up, 9 MB each time.
        self.rows.clear();
    }

    /// The same lines in rows of another width. Each goes from the front to the back, in the room that is there.
    pub fn wrap(&mut self, before: u16, cols: u16) {
        let mut line: Vec<Cells> = vec![];
        let mut id = 0;
        let mut left = self.rows.len();
        while left > 0
            && let Some(row) = self.rows.pop_front()
        {
            left -= 1;
            if row.part == 0 && !row.cells.wraps && (cols >= before || row.cells.cols() <= cols) {
                self.rows.push_back(row);
                continue;
            }
            if line.is_empty() {
                id = row.line;
            }
            line.push(row.cells);
            if left == 0 || self.rows.front().is_none_or(|next| next.line != id) {
                let new = wrap(&std::mem::take(&mut line), cols).into_iter().enumerate();
                self.rows.extend(new.map(|(part, cells)| Old { line: id, part: part as u32, cells }));
            }
        }
        while self.rows.len() > ROWS {
            self.rows.pop_front();
            self.first += 1;
        }
    }

    /// Which row this is now.
    pub fn find(&self, spot: Spot, era: u64, cols: u16) -> Option<u64> {
        match spot {
            Spot::Row { era: then, n } => (then == era).then_some(n),
            Spot::Line { line, col } => {
                let start = self.rows.partition_point(|old| old.line < line);
                let parts = self.rows.range(start..).take_while(|old| old.line == line).count();
                let part = (col / u32::from(cols.max(1))) as usize;
                Some(self.first + (start + part.min(parts.saturating_sub(1))) as u64)
            }
        }
    }
}
