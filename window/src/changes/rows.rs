//! The page as rows: what stands under what. Made again when something is folded, so that each row is found by its number.

use std::collections::HashSet;
use std::ops::Range;

use nova_desk::LineNote;
use nova_model::changes::{FileChange, Holds, Is, Kept, Part};

/// One row. Numbers are places: of the file, of the part in it, of the line in that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The pull request of the branch.
    Pull,
    /// One of its checks that failed.
    Check(u32),
    /// What somebody said in it: under its line, under the name of its file, or at the top.
    Talk(u32),
    /// What was done, and what one sees of it before one reads it.
    Seen,
    /// What the person wrote on lines: under the last of them, or under the name of the file when they are gone.
    Word(u32),
    File(u32),
    /// Why something in it was done: the file, and the step with those words.
    Why(u32, u32),
    /// What there is to say about a file that has no lines to show.
    About(u32),
    /// A part that was picked for the commit: one line, until it is opened.
    Picked(u32, u32),
    Line(u32, u32, u32),
    /// Before and now beside each other.
    Pair(u32, u32, Option<u32>, Option<u32>),
    /// The air after a part.
    Air(u32, u32),
    /// Files that are not here yet.
    More,
    Foot,
}

/// What failed or was said in the pull request, and which line of a file as it is now that is about.
pub struct Spot {
    pub row: Row,
    pub path: Option<String>,
    pub line: Option<u32>,
}

/// Where the lines of a part stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: u32,
    pub part: u32,
    pub rows: Range<usize>,
    /// The first that is new, or else the first that went.
    pub first: usize,
}

#[derive(Default)]
pub struct Rows {
    pub all: Vec<Row>,
    /// Where files begin.
    pub heads: Vec<usize>,
    /// In their order. A part without lines in sight is not among them.
    pub parts: Vec<Place>,
}

impl Rows {
    pub fn place(&self, file: u32, part: u32) -> Option<&Place> {
        let at = self.parts.binary_search_by_key(&(file, part), |it| (it.file, it.part)).ok()?;
        self.parts.get(at)
    }
}

/// What the person folded, opened or asked for.
#[derive(Default)]
pub struct Folds {
    /// Files by their path.
    pub shut: HashSet<String>,
    /// What was picked folds by itself, but not these: files by their path, parts by their id.
    pub open: HashSet<String>,
    /// Only the parts of this step, and its files that have none.
    pub only: Option<u32>,
    /// The steps whose reason stands under the names of their files, because no list says it.
    pub whys: HashSet<u32>,
}

impl Folds {
    pub fn shuts(&self, file: &FileChange) -> bool {
        self.shut.contains(&file.path) || (picked(file) && !self.open.contains(&file.path))
    }

    pub fn takes(&self, step: u32) -> bool {
        self.only.is_none_or(|only| only == step)
    }

    /// The steps of this file whose reason stands under its name, each once.
    pub fn whys(&self, file: &FileChange) -> Vec<u32> {
        let own = file.parts.is_empty().then_some(file.step);
        let mut all: Vec<u32> = vec![];
        for step in own.into_iter().chain(file.parts.iter().map(|it| it.step)) {
            if self.whys.contains(&step) && !all.contains(&step) {
                all.push(step);
            }
        }
        all
    }

    /// Something of this file is there.
    pub fn has(&self, file: &FileChange) -> bool {
        if file.parts.is_empty() { self.takes(file.step) } else { file.parts.iter().any(|it| self.takes(it.step)) }
    }

    pub fn shows(&self, file: &FileChange, part: &Part) -> bool {
        part.kept != Kept::All || self.open.contains(&file.path) || self.open.contains(&part.id)
    }
}

/// All of it waits for the commit, because the person picked it.
pub fn picked(file: &FileChange) -> bool {
    match &file.parts[..] {
        [] => file.kept && !file.committed,
        parts => {
            parts.iter().any(|p| p.kept == Kept::All)
                && parts.iter().all(|p| matches!(p.kept, Kept::All | Kept::Committed))
        }
    }
}

pub fn rows(
    seen: bool,
    files: &[FileChange],
    more: bool,
    folds: &Folds,
    wide: bool,
    words: &[LineNote],
    pull: Option<&[Spot]>,
) -> Rows {
    let mut it = Rows::default();
    let file = |path: &str| files.iter().find(|it| it.path == path);
    let place = |path: &str, line: &dyn Fn(&Part) -> Option<u32>| {
        file(path)?.parts.iter().zip(0u32..).find_map(|(part, p)| Some((p, line(part)?)))
    };
    // What stands under what: the file, and in it the part and its line, where they are still there. The person's own come last.
    let said = pull.unwrap_or_default().iter().map(|it| {
        (it.row, it.path.as_deref(), it.path.as_ref().and_then(|path| place(path, &|part| place_of(part, it.line?))))
    });
    let mine = (0..)
        .zip(words)
        .map(|(i, it)| (Row::Word(i), Some(&*it.path), place(&it.path, &|part| (part.id == it.part).then_some(it.to))));
    let under: Vec<_> =
        said.chain(mine).map(|(row, path, at)| (row, path.filter(|it| file(it).is_some()), at)).collect();
    it.all.extend(pull.map(|_| Row::Pull));
    it.all.extend(under.iter().filter(|it| it.1.is_none()).map(|it| it.0));
    it.all.extend(seen.then_some(Row::Seen));
    for (f, file) in files.iter().enumerate() {
        let f = f as u32;
        it.heads.push(it.all.len());
        if !folds.has(file) {
            continue;
        }
        it.all.push(Row::File(f));
        let shut = folds.shuts(file);
        let here = under.iter().filter(|it| it.1 == Some(&file.path));
        it.all.extend(here.clone().filter(|it| shut || it.2.is_none()).map(|it| it.0));
        if shut {
            continue;
        }
        it.all.extend(folds.whys(file).into_iter().map(|step| Row::Why(f, step)));
        if file.note.is_some() || file.holds != Holds::Text || file.parts.is_empty() {
            it.all.push(Row::About(f));
        }
        for (p, part) in file.parts.iter().enumerate().filter(|it| folds.takes(it.1.step)) {
            let p = p as u32;
            let mut under: Vec<(Row, u32)> =
                here.clone().filter_map(|it| Some((it.0, it.2.filter(|at| at.0 == p)?.1))).collect();
            if !folds.shows(file, part) {
                it.all.push(Row::Picked(f, p));
                it.all.extend(under.into_iter().map(|it| it.0));
                continue;
            }
            let from = it.all.len();
            if wide {
                pairs(&mut it.all, f, p, part);
            } else {
                it.all.extend((0..part.lines).map(|n| Row::Line(f, p, n)));
            }
            let mut first = from + first(part, wide);
            // From the last line up, so that the places above stay as they are.
            under.sort_by_key(|it| it.1);
            for (what, to) in under.into_iter().rev() {
                let is = |row: &Row| match row {
                    Row::Line(.., n) => *n == to,
                    Row::Pair(.., a, b) => *a == Some(to) || *b == Some(to),
                    _ => false,
                };
                let at = it.all[from..].iter().position(is).map_or(it.all.len(), |at| from + at + 1);
                it.all.insert(at, what);
                first += usize::from(at <= first);
            }
            it.parts.push(Place { file: f, part: p, rows: from..it.all.len(), first });
            it.all.push(Row::Air(f, p));
        }
    }
    if more {
        it.all.push(Row::More);
    }
    it.all.push(Row::Foot);
    it
}

/// The place in a part of the line that has this number now.
fn place_of(part: &Part, line: u32) -> Option<u32> {
    let (mut n, mut at) = (part.new, 0);
    for (is, count) in &part.runs {
        if *is != Is::Removed {
            if (n..n + count).contains(&line) {
                return Some(at + line - n);
            }
            n += count;
        }
        at += count;
    }
    None
}

/// How many rows of a part come before the first that is new. Beside each other new lines stand next to those that went.
fn first(part: &Part, wide: bool) -> usize {
    let mut runs = part.runs.iter().skip_while(|(is, _)| *is == Is::Same);
    let same: u32 = part.runs.iter().take_while(|(is, _)| *is == Is::Same).map(|it| it.1).sum();
    let gone = match (runs.next(), runs.next()) {
        (Some((Is::Removed, gone)), Some((Is::Added, _))) if !wide => *gone,
        _ => 0,
    };
    (same + gone) as usize
}

/// Removed lines stand beside those that came in their place.
fn pairs(all: &mut Vec<Row>, f: u32, p: u32, part: &Part) {
    let (mut at, mut run) = (0, 0);
    while let Some((is, count)) = part.runs.get(run).copied() {
        let next = part.runs.get(run + 1).filter(|n| is == Is::Removed && n.0 == Is::Added).map_or(0, |n| n.1);
        match is {
            Is::Same => all.extend((at..at + count).map(|n| Row::Pair(f, p, Some(n), Some(n)))),
            Is::Added => all.extend((at..at + count).map(|n| Row::Pair(f, p, None, Some(n)))),
            Is::Removed => {
                let one = |i: u32, from: u32, count: u32| (i < count).then(|| from + i);
                all.extend((0..count.max(next)).map(|i| Row::Pair(f, p, one(i, at, count), one(i, at + count, next))));
            }
        }
        at += count + next;
        run += 1 + usize::from(next > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kept: Kept) -> FileChange {
        let runs = vec![(Is::Same, 1), (Is::Removed, 1), (Is::Added, 2), (Is::Same, 1)];
        let part = Part { id: "p".into(), lines: 5, runs, kept, ..Part::default() };
        let other = Part { id: "q".into(), lines: 1, runs: vec![(Is::Added, 1)], step: 1, ..Part::default() };
        FileChange { path: "a".into(), parts: vec![part, other], lines: 6, ..FileChange::default() }
    }

    #[test]
    fn the_lines_stand_right_under_the_name_of_their_file() {
        let it = rows(false, &[file(Kept::No)], false, &Folds::default(), false, &[], None);
        assert_eq!(it.heads, [0]);
        assert_eq!(it.all[..3], [Row::File(0), Row::Line(0, 0, 0), Row::Line(0, 0, 1)]);
        assert_eq!(it.all[5..], [Row::Line(0, 0, 4), Row::Air(0, 0), Row::Line(0, 1, 0), Row::Air(0, 1), Row::Foot]);
        // Behind one that went stands the first that came.
        assert_eq!(it.place(0, 0), Some(&Place { file: 0, part: 0, rows: 1..6, first: 3 }));
        assert_eq!(it.place(0, 1).map(|it| it.first), Some(7));
        assert_eq!(it.place(1, 0), None);
    }

    #[test]
    fn the_steps_stand_over_the_files() {
        let it = rows(true, &[file(Kept::No)], false, &Folds::default(), false, &[], Some(&[]));
        assert_eq!((&it.heads[..], &it.all[..3]), (&[2][..], &[Row::Pull, Row::Seen, Row::File(0)][..]));
    }

    #[test]
    fn where_no_list_says_why_the_reasons_stand_under_the_name_of_the_file() {
        let mut folds = Folds { whys: [0, 1].into(), ..Folds::default() };
        let of = |folds: &Folds| rows(false, &[file(Kept::No)], false, folds, false, &[], None);
        let it = of(&folds);
        assert_eq!(it.all[..4], [Row::File(0), Row::Why(0, 0), Row::Why(0, 1), Row::Line(0, 0, 0)]);
        assert_eq!(it.place(0, 0).map(|it| it.first), Some(5));
        folds.shut.insert("a".into());
        assert_eq!(of(&folds).all, [Row::File(0), Row::Foot]);
    }

    #[test]
    fn a_step_has_only_its_parts_also_of_a_file_that_two_of_them_changed() {
        let folds = Folds { only: Some(1), ..Folds::default() };
        let other = FileChange { id: "whole".into(), path: "b".into(), ..FileChange::default() };
        let it = rows(false, &[other.clone(), file(Kept::No), other], false, &folds, false, &[], None);
        assert_eq!(it.all, [Row::File(1), Row::Line(1, 1, 0), Row::Air(1, 1), Row::Foot]);
        assert_eq!((&it.heads[..], it.place(1, 0), it.place(1, 1).map(|it| it.first)), (&[0, 0, 3][..], None, Some(1)));
    }

    #[test]
    fn what_was_picked_folds_and_what_was_shut_is_only_its_name() {
        let mut folds = Folds::default();
        let of = |file: FileChange, folds: &Folds| rows(false, &[file], false, folds, false, &[], None).all;
        let some = [Row::File(0), Row::Picked(0, 0), Row::Line(0, 1, 0), Row::Air(0, 1), Row::Foot];
        assert_eq!(of(file(Kept::All), &folds), some);
        folds.open.insert("p".into());
        assert_eq!(of(file(Kept::All), &folds).len(), 10);
        let mut all = file(Kept::All);
        all.parts[1].kept = Kept::All;
        assert_eq!(of(all.clone(), &folds), [Row::File(0), Row::Foot], "nothing in it is left to decide");
        folds.open.insert("a".into());
        assert_eq!(of(all.clone(), &folds).len(), 10);
        folds.shut.insert("a".into());
        assert_eq!(of(all.clone(), &folds).len(), 2);
        // What is in a commit is still there to be read.
        all.parts.iter_mut().for_each(|p| p.kept = Kept::Committed);
        assert_eq!(of(all, &Folds::default()).len(), 10);
    }

    #[test]
    fn a_word_stands_under_its_line_and_is_never_out_of_sight() {
        let on =
            |path: &str, part: &str, to| LineNote { path: path.into(), part: part.into(), to, ..LineNote::default() };
        let all = [on("a", "p", 3), on("a", "p", 0), on("a", "old", 1), on("b", "x", 0)];
        let it = rows(false, &[file(Kept::No)], false, &Folds::default(), false, &all, None);
        let line = |n| Row::Line(0, 0, n);
        let want = [
            Row::Word(3),
            Row::File(0),
            Row::Word(2),
            line(0),
            Row::Word(1),
            line(1),
            line(2),
            line(3),
            Row::Word(0),
            line(4),
        ];
        assert_eq!(it.all[..10], want);
        assert_eq!(it.place(0, 0), Some(&Place { file: 0, part: 0, rows: 3..10, first: 6 }));
        // Beside each other the line that came is in one row with the one that went.
        let it = rows(false, &[file(Kept::No)], false, &Folds::default(), true, &[on("a", "p", 2)], None);
        assert_eq!(it.all[2..4], [Row::Pair(0, 0, Some(1), Some(2)), Row::Word(0)]);
        // In a file that was shut they stand under its name.
        let mut folds = Folds::default();
        folds.shut.insert("a".into());
        assert_eq!(
            rows(false, &[file(Kept::No)], false, &folds, false, &all[..1], None).all,
            [Row::File(0), Row::Word(0), Row::Foot]
        );
    }

    #[test]
    fn beside_each_other_a_new_line_stands_next_to_the_one_it_took_the_place_of() {
        let it = rows(false, &[file(Kept::No)], false, &Folds::default(), true, &[], None);
        let pair = |a, b| Row::Pair(0, 0, a, b);
        let want = [pair(Some(0), Some(0)), pair(Some(1), Some(2)), pair(None, Some(3)), pair(Some(4), Some(4))];
        assert_eq!(it.all[1..5], want);
        assert_eq!(it.place(0, 0).map(|it| it.first), Some(2));
    }

    #[test]
    fn what_was_said_there_stands_under_its_line_before_what_i_write() {
        let mut one = file(Kept::No);
        (one.parts[0].new, one.parts[1].new) = (10, 40);
        let spot = |talk, path: Option<&str>, line| Spot { row: Row::Talk(talk), path: path.map(Into::into), line };
        let spots = [
            spot(0, None, None),
            spot(1, Some("a"), Some(12)),
            spot(2, Some("a"), Some(99)),
            spot(3, Some("gone"), Some(1)),
            spot(4, Some("a"), Some(40)),
        ];
        let word = LineNote { path: "a".into(), part: "p".into(), to: 3, ..LineNote::default() };
        let it = rows(false, std::slice::from_ref(&one), false, &Folds::default(), false, &[word], Some(&spots));
        // Line 10 is the first, 11 and 12 are new, and one went in between.
        let all = [
            Row::Pull,
            Row::Talk(0),
            Row::Talk(3),
            Row::File(0),
            Row::Talk(2),
            Row::Line(0, 0, 0),
            Row::Line(0, 0, 1),
            Row::Line(0, 0, 2),
            Row::Line(0, 0, 3),
            Row::Talk(1),
            Row::Word(0),
            Row::Line(0, 0, 4),
            Row::Air(0, 0),
            Row::Line(0, 1, 0),
            Row::Talk(4),
            Row::Air(0, 1),
            Row::Foot,
        ];
        assert_eq!((&it.all[..], &it.heads[..]), (&all[..], &[3][..]));
        let folds = Folds { shut: HashSet::from(["a".to_owned()]), ..Folds::default() };
        let it = rows(false, &[one], false, &folds, false, &[], Some(&spots[1..2]));
        assert_eq!(it.all, [Row::Pull, Row::File(0), Row::Talk(1), Row::Foot], "a file that is shut hides no question");
        assert_eq!(rows(false, &[], false, &folds, false, &[], Some(&[])).all, [Row::Pull, Row::Foot]);
    }
}
