//! What a turn did itself, when the folder went to another branch, a pull or a merge within it. Else all that is different there
//! would look like something that the turn did, and what is not there as deleted. Git's own log of where the folder stood says
//! which commits were made and which were gone to.

use crate::{
    git::Result,
    out::Edits,
    patch::{self, Side},
    repo::{Moment, Repo},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

/// Older moves than so many are not looked for, nor any before so many bytes from the end.
const FAR: &str = "1000";
const LONG: u64 = 256 << 10;
const INDEX: &str = "came";
const LOG: &str = "logs/HEAD";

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
    // Behind that stands what somebody wrote, and it can hold any words.
    let says = says.split(": ").next().unwrap_or(says);
    let any = |all: &[&str]| all.iter().any(|it| says.contains(it));
    if says.starts_with("commit (merge)") {
        How::Settled
    } else if says.starts_with("reset") {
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

/// Where the folder stood once: the commit, what was done, when, and how long the log was then.
struct Stood {
    head: String,
    how: How,
    at: i64,
    log: Option<u64>,
}

/// How long git's log of this folder is. Its times are whole seconds, and this says which of its lines were there.
pub fn long(repo: &Repo) -> Option<u64> {
    Some(repo.git_dir.as_ref()?.join(LOG).metadata().ok()?.len())
}

/// The newest first. Read from git's own file, for a look asks this each time. Only where git keeps it in another form it is
/// asked itself.
fn log(repo: &Repo) -> Option<Vec<Stood>> {
    let Some((from, text)) = end_of(&repo.git_dir.as_ref()?.join(LOG)) else {
        if !repo.common().join("reftable").exists() {
            return None;
        }
        let ask = ["log", "-g", "-n", FAR, "--date=unix", "--format=%H%x09%gd%x09%gs", "HEAD"];
        let one = |line: &str| {
            let mut parts = line.splitn(3, '\t');
            let (head, at, says) = (parts.next()?, parts.next()?, parts.next().unwrap_or_default());
            let at: i64 = at.split_once("@{")?.1.trim_end_matches('}').parse().ok()?;
            Some(Stood { head: head.to_owned(), how: how(says), at: at * 1000, log: None })
        };
        return repo.git.word(&ask).ok()?.lines().map(one).collect();
    };
    let mut end = from;
    // `<old> <new> Name <address> <seconds> <zone>\t<what>`. A name has no `>`.
    let one = |line: &[u8]| {
        end += line.len() as u64;
        let line = String::from_utf8_lossy(line);
        let (about, says) = line.trim_end().split_once('\t').unwrap_or((line.trim_end(), ""));
        let (who, at) = about.rsplit_once("> ")?;
        let at: i64 = at.split(' ').next()?.parse().ok()?;
        Some(Stood { head: who.split(' ').nth(1)?.to_owned(), how: how(says), at: at * 1000, log: Some(end) })
    };
    let mut all: Vec<_> = text.split_inclusive(|b| *b == b'\n').map(one).collect::<Option<_>>()?;
    all.reverse();
    Some(all)
}

/// The last lines of a file, each of them whole, and where they begin.
fn end_of(path: &Path) -> Option<(u64, Vec<u8>)> {
    let mut file = File::open(path).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(LONG);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut text = vec![];
    file.take(LONG).read_to_end(&mut text).ok()?;
    let cut = if from == 0 { 0 } else { text.iter().position(|b| *b == b'\n')? + 1 };
    Some((from + cut as u64, text.split_off(cut)))
}

/// Where the folder went between two moments, oldest first. Nothing when git does not know the whole way.
fn way(repo: &Repo, before: &Moment, now: &Moment) -> Option<Vec<(String, How)>> {
    let mut all = log(repo)?;
    let place = |moment: &Moment| {
        let head = moment.head.as_ref()?;
        let line = moment.log.and_then(|long| all.iter().position(|it| it.log == Some(long) && it.head == *head));
        // Git shortens the log sometimes.
        line.or_else(|| all.iter().position(|it| it.at <= moment.at && it.head == *head))
    };
    let (to, from) = (place(now)?, place(before)?);
    all.truncate(from);
    let (mut way, mut at) = (vec![], before.head.clone()?);
    for it in all.into_iter().skip(to).rev() {
        // Who gives the commit that is here another branch goes nowhere.
        if it.head != at || !matches!(it.how, How::Gone | How::Reset) {
            way.push((it.head.clone(), it.how));
        }
        at = it.head;
    }
    Some(way)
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

/// What is different between two trees each, all of it asked at once.
fn differs(repo: &Repo, all: &[(&str, &str)]) -> Result<Vec<Sides>> {
    let ask: String = all.iter().map(|(old, new)| format!("{old} {new}\n")).collect();
    let out = repo.mine.run(&["diff-tree", "-r", "--raw", "-z", "--no-renames", "--stdin"], ask.as_bytes())?;
    let mut rest = &out[..];
    let mut found = vec![];
    // Each begins with the two names, and that line alone ends as lines do.
    while let Some(end) = rest.iter().position(|b| *b == b'\n') {
        rest = &rest[end + 1..];
        found.push(patch::raw(&mut rest).into_iter().map(|it| (it.path, it.sides)).collect());
    }
    Ok(found)
}

/// The names of these objects, in their order. Nothing for one that is not there.
fn asks(repo: &Repo, names: impl Iterator<Item = String>) -> Result<Vec<Option<String>>> {
    let ask: String = names.map(|it| it + "\n").collect();
    if ask.is_empty() {
        return Ok(vec![]);
    }
    let out = repo.mine.run(&["cat-file", "--batch-check=%(objectname)"], ask.as_bytes())?;
    let said = String::from_utf8_lossy(&out).into_owned();
    Ok(said.lines().map(|it| (!it.contains(' ')).then(|| it.to_owned())).collect())
}

/// The trees of these commits, by the name that each was asked with. Nothing when one of them is there no more.
fn trees(repo: &Repo, commits: BTreeSet<String>) -> Option<HashMap<String, String>> {
    let ask = commits.iter().map(|it| format!("{it}^{{tree}}"));
    let said = asks(repo, ask).ok()?;
    commits.into_iter().zip(said).map(|(name, id)| Some((name, id?))).collect()
}

/// What was found last for a turn: a look asks for it again each time that something changes.
#[derive(Default)]
pub struct Last(Option<(Asked, Arc<Found>)>);

#[derive(PartialEq)]
struct Asked {
    trees: [String; 2],
    from: String,
    way: Vec<(String, How)>,
    /// The other side of a merge that is not finished.
    merges: Option<String>,
}

struct Found {
    /// What was and is there, with nothing else different between them.
    trees: [String; 2],
    came: u32,
    apart: BTreeSet<String>,
    /// Paths that lay in another way when it began than the first of these trees says.
    others: BTreeSet<String>,
}

/// Nothing when it stayed on its branch, or when git does not say where it went: then all that is different counts.
pub fn work(repo: &Repo, before: &Moment, now: &Moment, last: &mut Last) -> Result<Option<Work>> {
    let Some(way) = way(repo, before, now).filter(|way| way.iter().any(|it| it.1 != How::Made)) else {
        return Ok(None);
    };
    let (Some(from), Some(head)) = (&before.head, &now.head) else { return Ok(None) };
    let merges = repo.git_dir.as_ref().and_then(|it| std::fs::read_to_string(it.join("MERGE_HEAD")).ok());
    let merges = merges.and_then(|it| it.split_whitespace().next().map(str::to_owned));
    let asked = Asked { trees: [before.tree.clone(), now.tree.clone()], from: from.clone(), way, merges };
    let known = last.0.as_ref().filter(|it| it.0 == asked).map(|it| it.1.clone());
    let found = match known {
        Some(found) => found,
        None => {
            let Some(found) = find(repo, &asked, head)? else { return Ok(None) };
            last.0.insert((asked, Arc::new(found))).1.clone()
        }
    };
    let (mut old, mut new) = (before.clone(), now.clone());
    [old.tree, new.tree] = found.trees.clone();
    // The bytes that lay there are only known of what is still the same.
    old.raw.retain(|path, _| !found.others.contains(path));
    // A large one that a commit has came or went with it.
    let large: BTreeSet<_> =
        old.large.keys().chain(new.large.keys()).filter(|it| !it.contains('\n')).cloned().collect();
    let has = asks(repo, large.iter().flat_map(|path| [from, head].map(|it| format!("{it}:{path}"))))?;
    let has: BTreeSet<_> = large
        .into_iter()
        .zip(has.chunks(2))
        .filter(|(_, has)| has.iter().any(Option::is_some))
        .map(|it| it.0)
        .collect();
    for moment in [&mut old, &mut new] {
        moment.large.retain(|path, _| !has.contains(path));
    }
    Ok(Some(Work { before: old, now: new, came: found.came, apart: found.apart.clone() }))
}

fn find(repo: &Repo, asked: &Asked, head: &str) -> Result<Option<Found>> {
    let Asked { trees: [began, now], from, way, merges } = asked;
    let (made, last, back) = made(from, way.clone());
    let second = |step: &Made| format!("{}^2", step.to);
    let commits =
        made.iter().flat_map(|it| [it.from.clone(), it.to.clone()].into_iter().chain(it.hand.then(|| second(it))));
    let Some(trees) = trees(repo, commits.chain([from.clone(), head.to_owned()]).chain(merges.clone()).collect())
    else {
        return Ok(None);
    };
    let tree = |commit: &str| trees.get(commit).map_or("", String::as_str);
    let steps = made.iter().flat_map(|it| {
        // As neither of the two had it.
        let other = if it.hand { trees.get(&second(it)).map(String::as_str) } else { None };
        [(tree(&it.from), tree(&it.to)), (other.unwrap_or(tree(&it.to)), tree(&it.to))]
    });
    let ask = [(tree(from), &**began), (began, now), (tree(head), now)];
    // A merge that is not finished has laid all of the other one there.
    let other = merges.as_deref().map_or(&**now, tree);
    let ask: Vec<_> = ask.into_iter().chain([(other, &**now)]).chain(steps).collect();
    let mut all = differs(repo, &ask)?.into_iter();
    let mut next = || all.next().unwrap_or_default();
    // What the person had in no commit when it began, all that is different since, and what is in no commit now.
    let (theirs, since, mut left, other) = (next(), next(), next(), next());
    if merges.is_some() {
        left.retain(|path, _| other.contains_key(path));
    }
    let (mut all, mut passed) = (BTreeMap::<String, One>::new(), BTreeSet::new());
    for step in &made {
        let (mut sides, other) = (next(), next());
        if step.hand {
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
    let laid = |side: fn(&One) -> &Option<Side>| {
        let edits: Edits = all.iter().map(|(path, one)| (path.clone(), side(one).clone())).collect();
        repo.with(now, &edits, INDEX)
    };
    let trees = [laid(|one| &one.was)?, laid(|one| &one.is)?];
    let mut said = differs(repo, &[(began, &trees[0]), (tree(head), &trees[0])])?.into_iter();
    let mut paths = || said.next().unwrap_or_default().into_keys().collect::<BTreeSet<_>>();
    let (others, here) = (paths(), paths());
    let apart = all.into_iter().filter(|(path, one)| one.run < last && here.contains(path)).map(|it| it.0).collect();
    Ok(Some(Found { trees, came, apart, others }))
}
