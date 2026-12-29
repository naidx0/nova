//! Which lines of two texts are the same. It is for telling who wrote a line, and which ends lines keep in a file that is
//! taken over; what is shown, kept and dropped comes from git.

use nova_model::changes::Is;
use std::collections::HashMap;

/// So many lines may be different. More is not looked at: two texts that have nothing in common take very long.
const MOST: i32 = 3_000;

pub fn split(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|b| *b == b'\n').collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Run {
    Same(usize),
    Added(usize),
    Removed(usize),
}

/// The runs from the first text to the second, or nothing when they have too little in common. The search is that of Myers:
/// with one edit more each time, how far one comes on each diagonal.
pub fn runs<T: PartialEq>(old: &[T], new: &[T]) -> Option<Vec<Run>> {
    let (olds, news) = (old.len() as i32, new.len() as i32);
    let follow = |mut at: i32, diagonal: i32| {
        while at >= 0 && at < olds && at - diagonal < news && old[at as usize] == new[(at - diagonal) as usize] {
            at += 1;
        }
        at
    };
    // From the diagonals beside it, before it goes on along what is the same: with a line removed or one added.
    let step = |last: &[i32], edits: i32, place: i32| {
        let diagonal = 2 * place - edits;
        let fits = |at: &i32| (0..=olds).contains(at) && at - diagonal <= news;
        let remove = (place > 0).then(|| last[place as usize - 1] + 1).filter(fits);
        let add = (place < edits).then(|| last[place as usize]).filter(fits);
        (diagonal, add.max(remove).unwrap_or(i32::MIN / 2), add >= remove)
    };
    let mut all = vec![vec![follow(0, 0)]];
    let end = |edits: i32| (edits + olds - news) / 2;
    let there =
        |edits: i32, last: &[i32]| (edits + olds - news) % 2 == 0 && last.get(end(edits) as usize) == Some(&olds);
    let mut edits = 0;
    while edits < (olds - news).abs() || !there(edits, &all[edits as usize]) {
        edits += 1;
        if edits > MOST {
            return None;
        }
        let last = &all[edits as usize - 1];
        all.push(
            (0..=edits).map(|place| step(last, edits, place)).map(|(diagonal, at, _)| follow(at, diagonal)).collect(),
        );
    }
    // The way back.
    let (mut place, mut out) = (end(edits), vec![Run::Same(all[0][0] as usize)]);
    let mut back = vec![];
    for edits in (1..=edits).rev() {
        let (_, at, added) = step(&all[edits as usize - 1], edits, place);
        back.extend([
            Run::Same((all[edits as usize][place as usize] - at) as usize),
            if added { Run::Added(1) } else { Run::Removed(1) },
        ]);
        place -= i32::from(!added);
    }
    for run in back.into_iter().rev() {
        match (out.last_mut(), run) {
            (_, Run::Same(0)) => {}
            (Some(Run::Added(n)), Run::Added(more)) | (Some(Run::Removed(n)), Run::Removed(more)) => *n += more,
            _ => out.push(run),
        }
    }
    out.retain(|it| *it != Run::Same(0));
    Some(out)
}

/// Who wrote each line of the last text, and who took away each line of the first.
#[derive(Debug, Default)]
pub struct Origins<T> {
    pub came: Vec<Option<T>>,
    pub gone: Vec<Option<T>>,
}

/// `versions` are one file as it was again and again, each with who made it so. Nothing when nobody can say. Only for
/// lines that are different in the end: what it says of others means nothing.
pub fn origins<T: Copy>(first: &[u8], versions: &[(T, &[u8])]) -> Option<Origins<T>> {
    let steps = versions.iter().scan(first, |last, (who, text)| Some((*who, std::mem::replace(last, text) != *text)));
    let mut hands = steps.filter(|(_, other)| *other).map(|(who, _)| who);
    if let (Some(who), None) = (hands.next(), hands.next()) {
        // One hand did all of it, so nothing has to be compared. That is most files, and all large ones.
        let last = versions.last().map_or(first, |v| v.1);
        return Some(Origins { came: vec![Some(who); split(last).len()], gone: vec![Some(who); split(first).len()] });
    }
    let mut before = split(first);
    let mut gone = vec![None; before.len()];
    // For each line where it stood in the first text, or who wrote it.
    let mut from: Vec<Result<usize, T>> = (0..before.len()).map(Ok).collect();
    for (who, text) in versions {
        let after = split(text);
        let mut next = Vec::with_capacity(after.len());
        let mut old = 0;
        for run in runs(&before, &after)? {
            match run {
                Run::Same(n) => {
                    next.extend_from_slice(&from[old..old + n]);
                    old += n;
                }
                Run::Added(n) => next.extend(std::iter::repeat_n(Err(*who), n)),
                Run::Removed(n) => {
                    from[old..old + n].iter().flatten().for_each(|line| gone[*line] = Some(*who));
                    old += n;
                }
            }
        }
        (before, from) = (after, next);
    }
    Some(Origins { came: from.into_iter().map(Result::err).collect(), gone })
}

/// So many lines with a word in them have moved together. Fewer are the same by chance.
const BLOCK: usize = 3;

/// Which lines went at one place and came at another, each with the one there. Of every line: in which part it is, what
/// became of it, and its words. In another part it may stand further in. In the same one that is what was changed.
pub fn moved(lines: &[(usize, Is, &[u8])]) -> HashMap<usize, usize> {
    let says = |line: &[u8]| line.iter().any(|b| b.is_ascii_alphanumeric() || *b >= 128);
    let mut gone: HashMap<&[u8], Vec<usize>> = HashMap::new();
    for (at, (_, _, line)) in lines.iter().enumerate().filter(|(_, it)| it.1 == Is::Removed && says(it.2)) {
        gone.entry(line.trim_ascii()).or_default().push(at);
    }
    let (mut out, mut at) = (HashMap::new(), 0);
    while at < lines.len() {
        let (part, _, line) = lines[at];
        let together = |from: usize| {
            let both = lines[from..].iter().zip(&lines[at..]);
            let same = both.take_while(|(old, new)| {
                (old.0, old.1, new.0, new.1) == (lines[from].0, Is::Removed, part, Is::Added)
                    && old.2.trim_ascii() == new.2.trim_ascii()
                    && (old.0 != part || old.2 == new.2)
            });
            same.count()
        };
        let all = gone.get(line.trim_ascii()).into_iter().flatten().filter(|from| !out.contains_key(*from)).take(50);
        let most = all.map(|from| (together(*from), *from)).max_by_key(|it| it.0);
        match most.filter(|(n, _)| lines[at..at + n].iter().filter(|it| says(it.2)).count() >= BLOCK) {
            Some((n, from)) => {
                out.extend((0..n).flat_map(|i| [(at + i, from + i), (from + i, at + i)]));
                at += n;
            }
            None => at += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_block_that_stands_elsewhere_has_moved_and_one_that_was_moved_in_is_a_change() {
        let line = |part, is, words: &'static str| (part, is, words.as_bytes());
        let gone = |part| ["fn a() {", "  one();", "", "  two();", "}"].map(|it| line(part, Is::Removed, it));
        let came =
            |part| ["    fn a() {", "      one();", "", "      two();", "    }"].map(|it| line(part, Is::Added, it));
        let of = |lines: &[_]| {
            let mut all: Vec<_> = moved(lines).into_iter().collect();
            all.sort_unstable();
            all
        };
        let there: Vec<_> = (0..5).map(|i| (i, i + 5)).chain((0..5).map(|i| (i + 5, i))).collect();
        assert_eq!(of(&[gone(0), came(1)].concat()), there);
        assert_eq!(of(&[gone(0), came(0)].concat()), []);
        // Two of its lines are too few, and what lies between two parts does not hold them together.
        assert_eq!(of(&[&gone(0)[..], &came(1)[..2]].concat()), []);
        assert_eq!(of(&[&gone(0)[..], &came(1)[..2], &came(2)[2..]].concat()), []);
    }

    /// Puts the second text together again from the runs, for many small texts.
    #[test]
    fn runs_lead_from_one_text_to_the_other() {
        let mut luck = 7u32;
        let mut roll = |n: u32| {
            luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (luck >> 16) % n
        };
        for _ in 0..2_000 {
            let mut text =
                || (0..roll(9)).map(|_| [&b"a\n"[..], b"b\n", b"c\n"][roll(3) as usize]).collect::<Vec<_>>().concat();
            let (old, new) = (text(), text());
            let (a, b) = (split(&old), split(&new));
            let (mut i, mut j, mut out) = (0, 0, vec![]);
            for run in runs(&a, &b).unwrap() {
                match run {
                    Run::Same(n) => {
                        assert_eq!(a[i..i + n], b[j..j + n]);
                        out.extend(&a[i..i + n]);
                        (i, j) = (i + n, j + n);
                    }
                    Run::Added(n) => {
                        out.extend(&b[j..j + n]);
                        j += n;
                    }
                    Run::Removed(n) => i += n,
                }
            }
            assert_eq!((out, i), (b, a.len()));
        }
    }

    #[test]
    fn each_line_knows_who_wrote_it_and_who_took_it_away() {
        let all = origins(b"1\n2\n3\n", &[('a', b"1\nA\n3\n"), ('b', b"1\nA\n3\nB\n"), ('c', b"A\n3\nB\n")]).unwrap();
        assert_eq!(all.came, [Some('a'), None, Some('b')]);
        assert_eq!(all.gone, [Some('c'), Some('a'), None]);
    }
}
