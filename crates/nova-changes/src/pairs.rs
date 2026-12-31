//! Which file went where, in a change so large that git gives up on it. It compares each file that is gone with each that is
//! new; here the lines that they share lead from the one to the other.

use crate::{
    git::Result,
    patch::{Raw, Side},
    repo::Repo,
};
use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, RandomState},
    time::{Duration, Instant},
};

/// Up to so many files git compares each with each, which is quick then.
pub const FEW: usize = 500;
/// Nobody waits longer than this for it. Then all stands as it is. What is built for tests is slow, and so may be the computer.
const LONG: Duration = Duration::from_secs(if cfg!(debug_assertions) { 60 } else { 2 });
/// A larger file is not read for this.
const LARGE: u64 = 1 << 20;
/// A line that so many have, like a bracket, leads nowhere.
const COMMON: usize = 40;
/// How much of the larger of the two has to be alike, and how much further away any other has to be.
const ALIKE: f64 = 0.5;
const CLEAR: f64 = 0.05;
/// So many bytes are read at once.
const PORTION: u64 = 8 << 20;
const INDEX: &str = "pairs";

/// By the old path of each that moved: its new one, and what was and is there.
pub type Ways = HashMap<String, (String, [Option<Side>; 2])>;

/// Whether git looked no further, because so many are gone and so many are new.
pub fn too_many(all: &[Raw]) -> bool {
    let only = |side: usize| all.iter().filter(|it| it.sides[1 - side].is_none()).count();
    only(0).saturating_mul(only(1)) > FEW * FEW
}

/// Those that moved, and the tree in which they stand at the old one: so git compares only what
/// belongs together. Nothing when nothing is clear.
pub fn pairs(repo: &Repo, new: &str, all: &[Raw]) -> Result<Option<(Ways, String)>> {
    let of = |side: usize| -> Vec<(&str, &Side)> {
        let only = all.iter().filter(|it| it.sides[1 - side].is_none());
        only.filter_map(|it| Some((&*it.path, it.sides[side].as_ref()?)))
            .filter(|it| it.1.mode.starts_with("100"))
            .collect()
    };
    let (gone, came) = (of(0), of(1));
    let mut found = same(&gone, &came);
    let (from, to): (HashSet<_>, HashSet<_>) = found.iter().copied().unzip();
    let left = |all: &[(&str, &Side)], not: &HashSet<usize>| (0..all.len()).filter(|at| !not.contains(at)).collect();
    found.extend(alike(repo, (&gone, left(&gone, &from)), (&came, left(&came, &to)))?);
    // At its old place nothing new may stand in its way.
    let above = |path: &'_ str| path.match_indices('/').map(|(at, _)| path[..at].to_owned()).collect::<Vec<_>>();
    let files: HashSet<_> = came.iter().map(|it| it.0).collect();
    let folders: HashSet<_> = came.iter().flat_map(|it| above(it.0)).collect();
    found.retain(|(from, _)| {
        let path = gone[*from].0;
        !folders.contains(path) && !above(path).iter().any(|it| files.contains(&**it))
    });
    if found.is_empty() {
        return Ok(None);
    }
    let goes = found.iter().map(|(_, to)| (came[*to].0.to_owned(), None));
    let back = found.iter().map(|(from, to)| (gone[*from].0.to_owned(), Some(came[*to].1.clone())));
    let tree = repo.with(new, &goes.chain(back).collect(), INDEX)?;
    let ways = found.iter().map(|(from, to)| {
        let ((old, was), (new, is)) = (gone[*from], came[*to]);
        (old.to_owned(), (new.to_owned(), [Some(was.clone()), Some(is.clone())]))
    });
    Ok(Some((ways.collect(), tree)))
}

/// Those with the same bytes. Of several the one whose path ends most alike, if there is one.
fn same(gone: &[(&str, &Side)], came: &[(&str, &Side)]) -> Vec<(usize, usize)> {
    let by = |all: &[(&str, &Side)]| {
        let mut ids = HashMap::<String, Vec<usize>>::new();
        all.iter().enumerate().for_each(|(at, it)| ids.entry(it.1.id.clone()).or_default().push(at));
        ids
    };
    let (olds, news) = (by(gone), by(came));
    let mut found = vec![];
    for (id, olds) in olds {
        let Some(news) = news.get(&id).filter(|it| olds.len().saturating_mul(it.len()) <= FEW * FEW) else { continue };
        let ends = |a: usize, b: usize| {
            gone[a].0.rsplit('/').zip(came[b].0.rsplit('/')).take_while(|(a, b)| a == b).count() as f64
        };
        found.extend(clear(olds.iter().flat_map(|a| news.iter().map(|b| (*a, *b, ends(*a, *b))))));
    }
    found
}

/// Each that is the nearest of the other, and no second one is as near to either.
fn clear(all: impl Iterator<Item = (usize, usize, f64)>) -> Vec<(usize, usize)> {
    let mut best = [HashMap::<usize, (usize, f64, f64)>::new(), HashMap::new()];
    for (from, to, near) in all {
        for (side, at, other) in [(0, from, to), (1, to, from)] {
            let it = best[side].entry(at).or_insert((other, near, f64::MIN));
            if it.0 == other && it.2 == f64::MIN {
                it.1 = near;
            } else if near > it.1 {
                *it = (other, near, it.1);
            } else {
                it.2 = it.2.max(near);
            }
        }
    }
    let sure = |it: &(usize, f64, f64)| it.1 - it.2 >= CLEAR;
    let both =
        best[0].iter().filter(|(from, it)| sure(it) && best[1].get(&it.0).is_some_and(|o| o.0 == **from && sure(o)));
    both.map(|(from, it)| (*from, it.0)).collect()
}

/// The lines of a file, each with how often it is there and how much that is, and how large all of them are.
struct Words {
    lines: HashMap<u64, (u32, u32)>,
    size: u64,
}

fn alike(
    repo: &Repo,
    (gone, olds): (&[(&str, &Side)], Vec<usize>),
    (came, news): (&[(&str, &Side)], Vec<usize>),
) -> Result<Vec<(usize, usize)>> {
    let (until, hash) = (Instant::now() + LONG, RandomState::new());
    let read = |all: &[(&str, &Side)], some: &[usize]| -> Result<Option<Vec<(usize, Words)>>> {
        let id = |at: usize| &*all[at].1.id;
        let sizes = repo.sizes(some.iter().map(|at| id(*at)));
        let size = |at: usize| sizes.get(id(at)).copied().unwrap_or(u64::MAX);
        let some: Vec<_> = some.iter().copied().filter(|at| size(*at) <= LARGE).collect();
        let (mut read, mut so_far, mut portion) = (vec![], 0, 0);
        let parts = some.chunk_by(|_, next| {
            so_far += size(*next);
            portion == std::mem::replace(&mut portion, so_far / PORTION)
        });
        for part in parts {
            if Instant::now() > until {
                return Ok(None);
            }
            let texts = repo.objects(part.iter().map(|at| id(*at)))?;
            for at in part {
                let Some(text) = texts.get(id(*at)).filter(|it| !it.contains(&0)) else {
                    continue;
                };
                let mut it = Words { lines: HashMap::new(), size: 0 };
                for line in text.split(|b| *b == b'\n').map(<[u8]>::trim_ascii).filter(|it| !it.is_empty()) {
                    let known = it.lines.entry(hash.hash_one(line)).or_insert((0, line.len() as u32));
                    known.0 += 1;
                    it.size += line.len() as u64;
                }
                read.push((*at, it));
            }
        }
        Ok(Some(read))
    };
    // Without all of them nobody knows whether another one is as near.
    let (Some(olds), Some(news)) = (read(gone, &olds)?, read(came, &news)?) else { return Ok(vec![]) };
    let mut with = HashMap::<u64, Vec<usize>>::new();
    for (at, (_, it)) in news.iter().enumerate() {
        it.lines.keys().for_each(|line| with.entry(*line).or_default().push(at));
    }
    let mut near = vec![];
    for (from, old) in &olds {
        if Instant::now() > until {
            return Ok(vec![]);
        }
        let leads = old.lines.keys().filter_map(|line| with.get(line)).filter(|it| it.len() <= COMMON);
        for at in leads.flatten().copied().collect::<HashSet<_>>() {
            let (to, new) = &news[at];
            let both = old.lines.iter().filter_map(|(line, (many, long))| {
                Some(u64::from((*many).min(new.lines.get(line)?.0)) * u64::from(*long))
            });
            let part = both.sum::<u64>() as f64 / old.size.max(new.size).max(1) as f64;
            if part >= ALIKE - CLEAR {
                near.push((*from, *to, part));
            }
        }
    }
    let half: HashSet<_> = near.iter().filter(|it| it.2 >= ALIKE).map(|it| (it.0, it.1)).collect();
    Ok(clear(near.into_iter()).into_iter().filter(|it| half.contains(it)).collect())
}
