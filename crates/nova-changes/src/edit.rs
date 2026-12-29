//! Lines put back or left out: the bytes of a file from what git showed of it. No files are touched here.

use crate::{
    lines::{Run, runs, split},
    patch::{File, Patch},
};
use nova_model::changes::Is;

fn end_of(line: &[u8]) -> &[u8] {
    if line.ends_with(b"\r\n") {
        b"\r\n"
    } else if line.ends_with(b"\n") {
        b"\n"
    } else {
        b""
    }
}

fn inside(line: &[u8]) -> &[u8] {
    &line[..line.len() - end_of(line).len()]
}

fn aligned(lies: &[&[u8]], git: &[&[u8]]) -> bool {
    lies.len() == git.len() && lies.iter().zip(git).all(|(a, b)| inside(a) == inside(b))
}

/// The file as it lies there (`now`), with the chosen changed lines as they were before. All other lines keep every
/// byte. Nothing when the file has another form than git's lines, so that a single line cannot be found in it.
///
/// `shown` is the same file as git has it, `before` the old one as it lay there, when that is known.
pub fn without(
    patch: &Patch,
    file: &File,
    now: &[u8],
    shown: &[u8],
    before: Option<&[u8]>,
    chosen: impl Fn(usize) -> bool,
) -> Option<Vec<u8>> {
    let (now, shown) = (split(now), split(shown));
    if !aligned(&now, &shown) {
        return None;
    }
    let before = before.map(split);
    let end = now.iter().map(|l| end_of(l)).find(|e| !e.is_empty()).unwrap_or(b"\n");
    apply(patch, file, &now, Is::Removed, end, chosen, |row, at| {
        let words = patch.words(row);
        let known = before.as_ref().and_then(|b| b.get(row.n as usize - 1));
        if let Some(line) = known.filter(|l| inside(l) == words.strip_suffix(b"\r").unwrap_or(words)) {
            return line.to_vec();
        }
        // Git keeps some files with short line ends that have long ones in the folder.
        let near = at.min(now.len().saturating_sub(1));
        let long = now.get(near).is_some_and(|line| end_of(line) == b"\r\n" && end_of(shown[near]) == b"\n");
        let end: &[u8] = match (row.open_end, long) {
            (true, _) => b"",
            (_, true) => b"\r\n",
            _ => b"\n",
        };
        [words, end].concat()
    })
}

/// What lies there (`now`, which git has as `old`) turned into git's `new`: lines that stay keep every byte, and what is new
/// ends as the lines beside it do. Nothing when more than the ends of lines is other than git has it.
pub fn over(now: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let [lies, old, new] = [now, old, new].map(split);
    if !aligned(&lies, &old) {
        return None;
    }
    let (mut out, mut at, mut to) = (Vec::with_capacity(now.len()), 0, 0);
    for run in runs(&old, &new)? {
        match run {
            Run::Same(n) => {
                out.extend(lies.get(at..at + n)?.iter().copied().flatten());
                (at, to) = (at + n, to + n);
            }
            Run::Removed(n) => at += n,
            Run::Added(n) => {
                let near =
                    [at.wrapping_sub(1), at].into_iter().find(|it| *it < old.len() && !end_of(old[*it]).is_empty());
                let long = near.is_some_and(|it| end_of(lies[it]) == b"\r\n" && end_of(old[it]) == b"\n");
                for line in new.get(to..to + n)? {
                    out.extend(inside(line));
                    out.extend(if long && end_of(line) == b"\n" { b"\r\n" } else { end_of(line) });
                }
                to += n;
            }
        }
    }
    (at == old.len() && to == new.len()).then_some(out)
}

/// The old file in git's form, with only the chosen changed lines as they are now.
pub fn with(patch: &Patch, file: &File, before: &[u8], chosen: impl Fn(usize) -> bool) -> Option<Vec<u8>> {
    apply(patch, file, &split(before), Is::Added, b"\n", chosen, |row, _| {
        [patch.words(row), if row.open_end { b"" } else { b"\n" }].concat()
    })
}

/// In either direction the rows of a hunk consume consecutive source lines except for insertions.
fn apply(
    patch: &Patch,
    file: &File,
    source: &[&[u8]],
    insert: Is,
    end: &[u8],
    chosen: impl Fn(usize) -> bool,
    line: impl Fn(&crate::patch::Row, usize) -> Vec<u8>,
) -> Option<Vec<u8>> {
    let (mut out, mut at, mut open) = (vec![], 0, false);
    let mut push = |bytes: &[u8]| {
        if open {
            out.extend_from_slice(end);
        }
        out.extend_from_slice(bytes);
        open = end_of(bytes).is_empty();
    };
    for part in &file.parts {
        let start = if insert == Is::Removed { part.new } else { part.old };
        let from = start as usize - 1;
        source.get(at..from)?.iter().for_each(|l| push(l));
        at = from;
        for place in part.rows.clone() {
            let row = &patch.rows[place];
            if row.is == insert {
                if chosen(place) {
                    push(&line(row, at));
                }
            } else {
                if row.is == Is::Same || !chosen(place) {
                    push(source.get(at)?);
                }
                at += 1;
            }
        }
    }
    source.get(at..)?.iter().for_each(|l| push(l));
    Some(out)
}
