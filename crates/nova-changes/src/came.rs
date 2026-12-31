//! What a turn did itself, when the folder went to another branch, a pull or a merge within it. Else all that is different there
//! would look like something that the turn did, and what is not there as deleted. Git's own log of where the folder stood says
//! which commits were made and which were gone to.

use crate::{
    git::Result,
    out::Edits,
    patch::Side,
    repo::{Moment, Repo},
    see::turns,
};
use std::collections::{BTreeMap, BTreeSet};

/// Older moves than so many are not looked for.
const FAR: &str = "1000";
const INDEX: &str = "came";

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// A commit was made here.
    Made,
    /// One that was made before was made once more, on another.
    Again,
    /// A merge that was settled by hand.
    Settled,
    /// Commits were given up.
    Reset,
    /// A rebase begins: what was made here comes once more.
    Begins,
    /// To a commit that was there already.
    Gone,
}

fn how(says: &str) -> How {
    let any = |all: &[&str]| all.iter().any(|it| says.contains(it));
    if says.starts_with("commit (merge)") {
        How::Settled
    } else if says.starts_with("reset:") {
        How::Reset
    } else if says.contains("(start)") {
        How::Begins
    } else if any(&["(pick)", "(continue)", "(reword)", "(edit)", "(squash)", "(fixup)"]) {
        How::Again
    } else if ["commit", "cherry-pick", "revert", "am"].iter().any(|it| says.starts_with(it)) {
        How::Made
    } else {
        How::Gone
    }
}

/// Where the folder went between two moments, oldest first. Nothing when git does not know the whole way.
fn way(repo: &Repo, before: &Moment, now: &Moment) -> Option<Vec<(String, How)>> {
    let (from, to) = (before.head.as_ref()?, now.head.as_ref()?);
    repo.git_dir.as_ref()?;
    let ask = ["log", "-g", "-n", FAR, "--date=unix", "--format=%H%x09%gd%x09%gs", "HEAD"];
    let mut all = vec![];
    for line in repo.git.word(&ask).ok()?.lines() {
        let mut parts = line.splitn(3, '\t');
        let (to, at, says) = (parts.next()?, parts.next()?, parts.next().unwrap_or_default());
        let at: i64 = at.split_once("@{")?.1.trim_end_matches('}').parse().ok()?;
        all.push((to.to_owned(), how(says), at * 1000));
    }
    all.drain(..all.iter().position(|it| it.2 <= now.at && it.0 == *to)?);
    all.truncate(all.iter().position(|it| it.2 <= before.at && it.0 == *from)?);
    Some(all.into_iter().rev().map(|it| (it.0, it.1)).collect())
}

/// Whether the folder went to other commits than those that were made in it.
pub fn went(repo: &Repo, before: &Moment, now: &Moment) -> bool {
    way(repo, before, now).is_some_and(|way| way.iter().any(|it| !matches!(it.1, How::Made)))
}

/// A turn's own work.
pub struct Work {
    /// The two moments, with nothing else different between them.
    pub before: Moment,
    pub now: Moment,
    /// So many other files are not as they were.
    pub came: u32,
    /// What it did before the folder went elsewhere: it may be of another branch than the one that is here.
    pub apart: BTreeSet<String>,
}

type Sides = BTreeMap<String, [Option<Side>; 2]>;

/// A commit that the turn made, in which stretch between two moves, and whether by hand out of a merge.
struct Made {
    from: String,
    to: String,
    run: usize,
    hand: bool,
}

/// The commits that the turn made and did not give up, in how many stretches, and whether the last move went behind where it
/// began, on the same branch.
fn made(from: &str, way: Vec<(String, How)>) -> (Vec<Made>, usize, bool) {
    let (mut all, mut run, mut back, mut at): (Vec<Made>, _, _, _) = (vec![], 0, false, from.to_owned());
    // What a rebase makes once more, and what it was before.
    let mut again: Option<(Vec<Made>, Vec<Made>)> = None;
    let settles = |all: &mut Vec<Made>, again: &mut Option<(Vec<Made>, Vec<Made>)>| {
        if let Some((held, mut new)) = again.take() {
            // Older commits of the branch are made anew too, and before those of this turn.
            let own = new.split_off(new.len().saturating_sub(held.len()));
            all.extend(if own.is_empty() { held } else { own });
        }
    };
    for (to, how) in way {
        let step = |hand| Made { from: at.clone(), to: to.clone(), run, hand };
        match how {
            How::Again if again.is_some() => again.iter_mut().for_each(|it| it.1.push(step(false))),
            How::Made | How::Again | How::Settled => {
                let step = step(how == How::Settled);
                settles(&mut all, &mut again);
                all.push(step);
            }
            How::Begins => {
                settles(&mut all, &mut again);
                let first = all.iter().position(|it| it.run == run).unwrap_or(all.len());
                again = Some((all.split_off(first), vec![]));
                (run, back) = (run + 1, false);
            }
            How::Reset | How::Gone => {
                settles(&mut all, &mut again);
                if at != to {
                    let first = all.iter().position(|it| it.run == run).unwrap_or(all.len());
                    let kept = all[first..].iter().position(|it| it.from == to).map(|n| first + n);
                    if how == How::Reset {
                        all.truncate(kept.unwrap_or(first));
                        back |= kept.is_none();
                    } else {
                        (run, back) = (run + 1, false);
                    }
                }
            }
        }
        at = to;
    }
    settles(&mut all, &mut again);
    (all, run, back)
}

struct One {
    was: Option<Side>,
    is: Option<Side>,
    run: usize,
}

/// Nothing when it stayed on its branch, or when git does not say where it went: then all that is different counts.
pub fn work(repo: &Repo, before: &Moment, now: &Moment) -> Result<Option<Work>> {
    let Some(way) = way(repo, before, now).filter(|way| way.iter().any(|it| it.1 != How::Made)) else {
        return Ok(None);
    };
    let (Some(from), Some(head)) = (&before.head, &now.head) else { return Ok(None) };
    let differ = |old: &str, new: &str| turns(repo, old, new).map(|all| all.into_iter().collect::<Sides>());
    // What the person had in no commit when it began, and all that is different since.
    let (theirs, since) = (differ(from, &before.tree)?, differ(&before.tree, &now.tree)?);
    let (made, last, back) = made(from, way);
    let (mut all, mut passed) = (BTreeMap::<String, One>::new(), BTreeSet::new());
    for step in &made {
        let mut sides = differ(&step.from, &step.to)?;
        if step.hand {
            // As neither of the two had it.
            let other = differ(&format!("{}^2", step.to), &step.to)?;
            sides.retain(|path, _| other.contains_key(path));
        }
        for (path, [was, is]) in sides {
            let theirs = theirs.get(&path).map(|it| &it[1]);
            match all.get_mut(&path) {
                Some(one) if one.is == was => one.is = is,
                None if theirs == Some(&is) => drop(passed.insert(path)),
                None => drop(all.insert(path, One { was: theirs.cloned().unwrap_or(was), is, run: step.run })),
                Some(one) => *one = One { was, is, run: step.run },
            }
        }
    }
    let mut left = differ(head, &now.tree)?;
    if let Some(other) =
        repo.git.word(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).ok().filter(|it| !it.is_empty())
    {
        // A merge that is not finished has laid all of the other one there.
        let other = differ(&other, &now.tree)?;
        left.retain(|path, _| other.contains_key(path));
    }
    for (path, [was, is]) in &left {
        let began = (back || theirs.contains_key(path)).then(|| since.get(path).map(|it| it[0].clone()));
        match (all.get_mut(path), began) {
            (Some(one), _) if one.is == *was => one.is.clone_from(is),
            // It lies there as it did when the turn began.
            (None, Some(None)) => {}
            (None, Some(Some(began))) => drop(all.insert(path.clone(), One { was: began, is: is.clone(), run: last })),
            _ => drop(all.insert(path.clone(), One { was: was.clone(), is: is.clone(), run: last })),
        }
    }
    // What the person had in no commit, and the turn put back.
    for path in theirs.keys().filter(|it| !left.contains_key(*it) && !passed.contains(*it)) {
        if let (false, Some([was, is])) = (all.contains_key(path), since.get(path)) {
            all.insert(path.clone(), One { was: was.clone(), is: is.clone(), run: last });
        }
    }
    all.retain(|_, one| one.was != one.is);
    let came = since.keys().filter(|it| !all.contains_key(*it)).count() as u32;
    let tree = |side: fn(&One) -> &Option<Side>| {
        let edits: Edits = all.iter().map(|(path, one)| (path.clone(), side(one).clone())).collect();
        repo.with(&now.tree, &edits, INDEX)
    };
    let (mut old, mut new) = (before.clone(), now.clone());
    (old.tree, new.tree) = (tree(|one| &one.was)?, tree(|one| &one.is)?);
    // The bytes that lay there are only known of what is still the same.
    let others = differ(&before.tree, &old.tree)?;
    old.raw.retain(|path, _| !others.contains_key(path));
    // One that a commit has came or went with it.
    for moment in [&mut old, &mut new] {
        moment.large.retain(|path, _| [from, head].iter().all(|it| repo.in_tree(it, path).is_none()));
    }
    let here = differ(head, &old.tree)?;
    let apart =
        all.into_iter().filter(|(path, one)| one.run < last && here.contains_key(path)).map(|it| it.0).collect();
    Ok(Some(Work { before: old, now: new, came, apart }))
}
