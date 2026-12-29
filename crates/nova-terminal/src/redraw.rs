//! Windows draws the whole screen again after each new size: a few milliseconds late, still in the old width until
//! then, and from a row of its own choice. Taken as it comes, a window dragged while something prints loses rows, and
//! has others twice. So the new size counts from where the drawing begins, and what was there is laid beside it.

use nova_model::terminal::{Cells, Size};
use std::time::{Duration, Instant};

/// How long the new size waits for the drawing to begin. It takes 2 to 20 ms, longer on a busy computer.
pub const BEGINS: Duration = Duration::from_millis(150);
/// How long a drawing takes at most. It ends when the cursor is shown, but some programs hide it.
pub const ENDS: Duration = Duration::from_millis(50);
/// So long after a new size, going to the first place is the beginning of such a drawing.
pub const COUNTS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Redraw {
    /// The new size, and until when it waits.
    pub size: Option<(Size, Instant)>,
    pub counts: Option<Instant>,
    /// None has begun since the new size, so the next is Windows' own and not one of a program.
    pub first: bool,
    pub now: Option<Drawing>,
}

/// One that has begun.
pub struct Drawing {
    /// The end of the history and the screen as they were, in the new width.
    pub before: Vec<Cells>,
    /// The number of the first of them, and of the one that was the first on the screen.
    pub first: u64,
    pub top: u64,
    pub until: Instant,
    /// The first one after a new size.
    pub own: bool,
}

impl Redraw {
    pub fn until(&self) -> Option<Instant> {
        [self.size.map(|s| s.1), self.now.as_ref().map(|d| d.until)].into_iter().flatten().min()
    }
}

/// Rows that are one line: which is the first, and its words without the blanks, which a row may leave out at its end.
/// Without the empty ones: after a drawing Windows and the emulator do not always have the same number of them.
struct Whole {
    row: usize,
    words: String,
}

fn lines(rows: &[Cells]) -> Vec<Whole> {
    let mut all: Vec<Whole> = vec![];
    for (row, cells) in rows.iter().enumerate() {
        if row == 0 || !rows[row - 1].wraps {
            all.push(Whole { row, words: String::new() });
        }
        if let Some(line) = all.last_mut() {
            line.words.extend(cells.text.chars().filter(|c| *c != ' '));
        }
    }
    all.retain(|line| !line.words.is_empty());
    all
}

/// How many of the rows `before` are above those that are there `now`, and how many columns of the one after them: of a
/// line that has partly left the screen, Windows knows only the rest. Nothing when the two have too little in common,
/// because a program cleared the screen or drew something else, or Windows was far ahead.
///
/// At the right place every line is the same but for one or two that went on meanwhile. At a wrong one many can still
/// be the same, because a program says something again and again. So one that differs counts for four.
pub fn place(before: &[Cells], top: usize, now: &[Cells]) -> Option<(usize, u16)> {
    let (old, new) = (lines(before), lines(now));
    let rest = &new.first()?.words;
    let score = |at: usize| -> i32 {
        let of = |i: usize| -> i32 {
            let (a, b) = (&old[at + i].words, new.get(i).map_or("", |line| &line.words));
            let grew = at + i + 1 == old.len() && b.starts_with(&**a);
            if a == b || (i == 0 && a.ends_with(b)) || grew { 1 } else { -4 }
        };
        (0..old.len() - at).map(of).sum()
    };
    let near = |at: usize| std::cmp::Reverse(old[at].row.abs_diff(top));
    let (_, at) = (0..old.len()).map(|at| (score(at), at)).filter(|s| s.0 > 0).max_by_key(|(n, at)| (*n, near(*at)))?;
    // What of its line is not there any more.
    let mut gone = old[at].words.chars().count().saturating_sub(rest.chars().count());
    if gone == 0 || !old[at].words.ends_with(&**rest) {
        let above = before[..old[at].row].iter().rev().take(new[0].row);
        return Some((old[at].row - above.take_while(|r| r.text.trim_end().is_empty()).count(), 0));
    }
    // The blanks before the rest belong to it.
    let blanks = now[new[0].row].letters().take_while(|l| l.text == " ").count() as u16;
    for (row, cells) in before.iter().enumerate().skip(old[at].row) {
        for letter in cells.letters() {
            let words = letter.text.chars().filter(|c| *c != ' ').count();
            if words > 0 && gone == 0 {
                return Some((row, letter.col.saturating_sub(blanks)));
            }
            gone = gone.saturating_sub(words);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row each; one with a `+` at its end goes on in the next, and `_` is a blank.
    fn rows(text: &str) -> Vec<Cells> {
        let row = |t: &str| Cells {
            text: t.trim_end_matches('+').replace('_', " ").into(),
            wraps: t.ends_with('+'),
            ..Cells::default()
        };
        text.split(' ').map(row).collect()
    }

    fn at(before: &str, top: usize, now: &str) -> Option<(usize, u16)> {
        place(&rows(before), top, &rows(now))
    }

    #[test]
    fn it_is_where_the_lines_are_the_same() {
        // Two went up, one came back down, nothing moved, and the last went on.
        assert_eq!(at("a b c d e f g", 3, "f g h i"), Some((5, 0)));
        assert_eq!(at("a b c d e f g", 3, "c d e f g"), Some((2, 0)));
        assert_eq!(at("a b c d e f g", 3, "d e f g"), Some((3, 0)));
        assert_eq!(at("a b c d e f g h i", 3, "c d e f g h i.."), Some((2, 0)));
        // An empty row that only one of the two has.
        assert_eq!(at("x y a b c  d e", 2, "a b c d e"), Some((2, 0)));
        assert_eq!(at("xx+ yy a b c  d e", 0, "yy a b c d e"), Some((1, 0)));
        assert_eq!(at("x  a b c", 1, " a b c"), Some((1, 0)));
        assert_eq!(at("x a b c", 1, " a b c"), Some((1, 0)));
        // Lines of two rows with the same end, and only the last two of them are still there.
        assert_eq!(at("1+ z 2+ z 3+ z 4+ z 5+ z 6+ z", 4, "5+ z 6+ z 7+ z 8+ z"), Some((8, 0)));
        // The rest of a line, in rows of the same width and of another.
        assert_eq!(at("abc+ def x y", 0, "def x y"), Some((1, 0)));
        assert_eq!(at("abcdef x y", 0, "ef x y"), Some((0, 4)));
        assert_eq!(at("abc+ def+ gh x y", 0, "efg+ h x y"), Some((1, 1)));
        assert_eq!(at("ab_cd x y", 0, "cd x y"), Some((0, 3)));
        assert_eq!(at("ab_cd x y", 0, "_cd x y"), Some((0, 2)));
    }

    #[test]
    fn it_stays_where_nothing_says_otherwise() {
        assert_eq!(at("a b c d e f g", 3, "x y a z"), None);
        assert_eq!(at("a b c d e f g", 3, ""), None);
        assert_eq!(at("", 0, "x y"), None);
        // What is gone below was not scrolled away.
        assert_eq!(at("a b c d e f g", 0, "b c"), None);
        // Lines that are all the same.
        assert_eq!(at("o o o o o o", 2, "o o o o"), Some((2, 0)));
        assert_eq!(at("o o o o o >", 2, "o o o >"), Some((2, 0)));
    }
}
