//! Picking words, and finding links in them. A place is a row and a column between two cells.

use std::sync::Arc;

use nova_model::files::local;
use nova_model::terminal::{Cells, Line};

pub type Place = (u64, u16);

/// What a window has of the rows.
pub trait Rows {
    fn row(&self, n: u64) -> Option<&Cells>;
}

impl Rows for nova_terminal::Copy {
    fn row(&self, n: u64) -> Option<&Cells> {
        self.row(n).map(|line: &Arc<Line>| &line.row)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Letter,
    Word,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    /// What the first press took. For letters both are the same place.
    from: (Place, Place),
    to: (Place, Place),
    unit: Unit,
    /// The arrows move its end.
    pub keys: bool,
}

impl Picked {
    /// `cell` is the one under the pointer, `edge` the nearest place between two.
    pub fn new(rows: &impl Rows, cell: Place, edge: Place, unit: Unit) -> Self {
        let from = around(rows, cell, edge, unit);
        Self { from, to: from, unit, keys: false }
    }

    pub fn drag(&mut self, rows: &impl Rows, cell: Place, edge: Place) {
        self.to = around(rows, cell, edge, self.unit);
    }

    /// From and to, in this order.
    pub fn range(&self) -> (Place, Place) {
        (self.from.0.min(self.to.0), self.from.1.max(self.to.1))
    }

    pub fn is_empty(&self) -> bool {
        let (from, to) = self.range();
        from == to
    }

    /// The end that moves.
    pub fn end(&self) -> Place {
        if self.to.0 < self.from.0 { self.to.0 } else { self.to.1 }
    }

    /// `stays`: what was picked grows or shrinks. Else it starts over there.
    pub fn go(&mut self, to: Place, stays: bool) {
        if !stays {
            self.from = (to, to);
        } else if self.unit != Unit::Letter {
            let (from, end) = self.range();
            let start = if self.end() == from { end } else { from };
            self.from = (start, start);
        }
        (self.to, self.unit) = ((to, to), Unit::Letter);
    }

    /// The columns of this row that are in it. `cols` is how wide a row is.
    pub fn on(&self, n: u64, cols: u16) -> Option<(u16, u16)> {
        let ((first, from), (last, to)) = self.range();
        if !(first..=last).contains(&n) {
            return None;
        }
        let part = (if n == first { from } else { 0 }, if n == last { to } else { cols });
        (part.0 < part.1).then_some(part)
    }
}

fn around(rows: &impl Rows, cell: Place, edge: Place, unit: Unit) -> (Place, Place) {
    match unit {
        Unit::Letter => (edge, edge),
        Unit::Word => word(rows, cell),
        Unit::Line => {
            let (first, last) = line(rows, cell.0);
            ((first, 0), (last, u16::MAX))
        }
    }
}

/// How far a line can go up and down from a row. More than that is no line that somebody wants.
const FAR: u64 = 200;

/// The rows that are one line.
fn line(rows: &impl Rows, n: u64) -> (u64, u64) {
    let wraps = |n: u64| rows.row(n).is_some_and(|r| r.wraps);
    let (mut first, mut last) = (n, n);
    while first > n.saturating_sub(FAR) && first > 0 && wraps(first - 1) {
        first -= 1;
    }
    while last < n + FAR && wraps(last) {
        last += 1;
    }
    (first, last)
}

/// Each letter of a line with its row and columns.
fn letters(rows: &impl Rows, n: u64) -> Vec<(char, u64, u16, u16)> {
    let (first, last) = line(rows, n);
    let of = |n: u64| rows.row(n).into_iter().flat_map(Cells::letters).map(move |l| (n, l));
    (first..=last).flat_map(of).map(|(n, l)| (l.text.chars().next().unwrap_or(' '), n, l.col, l.col + l.cols)).collect()
}

/// Paths and addresses are one word.
fn kind(letter: char) -> u8 {
    match letter {
        c if c.is_whitespace() => 0,
        c if c.is_alphanumeric() || "_-./~+@%:\\".contains(c) => 1,
        _ => 2,
    }
}

fn word(rows: &impl Rows, cell: Place) -> (Place, Place) {
    let letters = letters(rows, cell.0);
    let Some(at) = letters.iter().position(|(_, n, from, to)| *n == cell.0 && (*from..*to).contains(&cell.1)) else {
        // Nothing stands there.
        return (cell, cell);
    };
    let same = |l: &&(char, u64, u16, u16)| kind(l.0) == kind(letters[at].0);
    let before = letters[..at].iter().rev().take_while(same).count();
    let after = letters[at..].iter().take_while(same).count();
    let (first, last) = (letters[at - before], letters[at + after - 1]);
    ((first.1, first.2), (last.1, last.3))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: Place,
    pub to: Place,
    pub address: String,
}

impl Link {
    pub fn on(&self, n: u64, cols: u16) -> Option<(u16, u16)> {
        Picked { from: (self.from, self.from), to: (self.to, self.to), unit: Unit::Letter, keys: false }.on(n, cols)
    }
}

const STARTS: [&str; 2] = ["https://", "http://"];
/// A site of this computer is named without one too.
const HERE: [&str; 5] = ["localhost:", "127.0.0.1:", "0.0.0.0:", "[::1]:", "[::]:"];

/// The link in this cell: one that the program made, or an address in the words.
pub fn link(rows: &impl Rows, cell: Place) -> Option<Link> {
    let cells = rows.row(cell.0)?;
    let here = cells.letters().find(|l| (l.col..l.col + l.cols).contains(&cell.1))?;
    if here.look.link > 0 {
        let address = cells.links.get(usize::from(here.look.link) - 1)?.to_string();
        if !STARTS.iter().any(|s| address.starts_with(s)) {
            return None;
        }
        let same: Vec<_> = cells.letters().filter(|l| l.look.link == here.look.link).collect();
        let (first, last) = (same.first()?, same.last()?);
        return Some(Link { from: (cell.0, first.col), to: (cell.0, last.col + last.cols), address });
    }
    let letters = letters(rows, cell.0);
    let at = letters.iter().position(|(_, n, from, to)| *n == cell.0 && (*from..*to).contains(&cell.1))?;
    let part = |c: char| {
        !c.is_whitespace() && !c.is_control() && !"\"'<>`|{}\\^".contains(c) && !('\u{2500}'..='\u{259f}').contains(&c)
    };
    let before = letters[..at].iter().rev().take_while(|l| part(l.0)).count();
    let after = letters[at..].iter().take_while(|l| part(l.0)).count();
    let run = &letters[at - before..at + after];
    let text: Vec<char> = run.iter().map(|l| l.0).collect();
    let begins = |all: &[&str], i: usize| all.iter().any(|s| s.chars().eq(text[i..].iter().copied().take(s.len())));
    let starts = |i: usize| begins(&STARTS, i);
    let here = |i: usize| begins(&HERE, i) && (i == 0 || "([,;=".contains(text[i - 1]));
    // The nearest start at or before the pointer.
    let mut back = (0..text.len().min(before + 1)).rev();
    let whole = back.clone().find(|i| starts(*i));
    let start = whole.or_else(|| back.find(|i| here(*i)))?;
    let mut end = (start + 1..text.len()).find(|i| starts(*i)).unwrap_or(text.len());
    // What closes the sentence is not part of the address, nor a bracket that was open before it.
    while let Some(last) = text[start..end].last() {
        let count = |c: char| text[start..end].iter().filter(|l| **l == c).count();
        let extra = match last {
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            c => ".,;:!?*".contains(*c),
        };
        if !extra {
            break;
        }
        end -= 1;
    }
    let address: String = text[start..end].iter().collect();
    let is = if whole.is_some() { end - start > STARTS[0].len() } else { local(&address).is_some() };
    if before >= end || !is {
        return None;
    }
    let (first, last) = (run[start], run[end - 1]);
    Some(Link { from: (first.1, first.2), to: (last.1, last.3), address })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Rows for Vec<Cells> {
        fn row(&self, n: u64) -> Option<&Cells> {
            self.get(n as usize)
        }
    }

    fn rows(rows: &[(&str, bool)]) -> Vec<Cells> {
        rows.iter().map(|(text, wraps)| Cells { text: (*text).into(), wraps: *wraps, ..Cells::default() }).collect()
    }

    #[test]
    fn a_word_goes_on_in_the_next_row() {
        let rows = rows(&[("cat src/ma", true), ("in.rs; ls", false)]);
        let picked = Picked::new(&rows, (0, 6), (0, 6), Unit::Word);
        assert_eq!(picked.range(), ((0, 4), (1, 5)));
        assert_eq!((picked.on(0, 10), picked.on(1, 10), picked.on(2, 10)), (Some((4, 10)), Some((0, 5)), None));
        assert_eq!(Picked::new(&rows, (1, 5), (1, 5), Unit::Word).range(), ((1, 5), (1, 6)));
        let all = Picked::new(&rows, (1, 5), (1, 5), Unit::Line);
        assert_eq!((all.on(0, 10), all.on(1, 10)), (Some((0, 10)), Some((0, u16::MAX))));
    }

    #[test]
    fn dragging_back_over_the_start_keeps_the_first_word() {
        let rows = rows(&[("one two three", false)]);
        let mut picked = Picked::new(&rows, (0, 5), (0, 5), Unit::Word);
        picked.drag(&rows, (0, 9), (0, 9));
        assert_eq!(picked.range(), ((0, 4), (0, 13)));
        picked.drag(&rows, (0, 1), (0, 1));
        assert_eq!(picked.range(), ((0, 0), (0, 7)));
        picked.go((0, 2), true);
        assert_eq!(picked.range(), ((0, 2), (0, 7)));
    }

    #[test]
    fn an_address_ends_where_the_sentence_does() {
        let at = |text: &str, col| link(&rows(&[(text, false)]), (0, col)).map(|l| l.address);
        assert_eq!(at("see https://a.test/b?c=1.", 8).as_deref(), Some("https://a.test/b?c=1"));
        assert_eq!(at("(http://a.test/x_(y))", 5).as_deref(), Some("http://a.test/x_(y)"));
        assert_eq!(at("see https://a.test", 1), None);
        assert_eq!(at("file:///etc/passwd", 3), None);
        // A site of this computer is often named without the beginning.
        for (text, address) in [
            ("on localhost:3000, open it", Some("localhost:3000")),
            ("(127.0.0.1:80/a)", Some("127.0.0.1:80/a")),
            ("at=[::]:80", Some("[::]:80")),
            ("http://localhost:3000/a", Some("http://localhost:3000/a")),
            ("db://localhost:5432", None),
            ("me@localhost:22", None),
            ("mylocalhost:3000", None),
            ("localhost: yes", None),
        ] {
            assert_eq!(at(text, text.rfind(':').unwrap() as u16).as_deref(), address, "{text}");
        }
        let two = rows(&[("go https://a.t", true), ("est/long now", false)]);
        let link = link(&two, (1, 2)).unwrap();
        assert_eq!((link.address.as_str(), link.from, link.to), ("https://a.test/long", (0, 3), (1, 8)));
    }
}
