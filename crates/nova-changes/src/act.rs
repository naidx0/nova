//! Keep, drop and undo. A file is written only when it still is what the person saw, and what it held is kept first.

use crate::{
    Before, Book, Inner, Undo, edit,
    git::{Result, no},
    patch::{File, Hunk, LINK, Patch, Side},
    see::Shown,
};
use nova_model::{
    No, NoCode, ThingId,
    changes::{Became, Is, Span, What},
    files,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io,
    path::Path,
    thread::sleep,
    time::Duration,
};
use uuid::Uuid;

/// Files that are read at once. All of them could be more than the memory holds.
const MANY: usize = 200;
type Blobs = BTreeMap<String, Vec<u8>>;
/// A path and what git has there, before and after.
pub type Turn = (String, [Option<Side>; 2]);

const CHANGED: &str = "This changed since it was shown, so nothing was done. Look at it again.";

fn late<T>() -> Result<T> {
    no(NoCode::Late, CHANGED)
}

/// What the person pointed at, found again in what is there now.
struct Found<'a> {
    file: &'a File,
    parts: Vec<&'a Hunk>,
    /// All of the file, also what is not in its lines.
    whole: bool,
}

fn find<'a>(shown: &'a Shown, what: &What) -> Result<Found<'a>> {
    let Some(at) = shown.files.iter().position(|f| f.path == what.path) else { return late() };
    let Some(place) = shown.from[at] else {
        return no(NoCode::Invalid, "This file is too large: Nova has no copy of what it was.");
    };
    let file = &shown.patch.files[place];
    if what.ids == [file.id.clone()] {
        return Ok(Found { file, parts: file.parts.iter().collect(), whole: true });
    }
    let parts: Vec<&Hunk> = file.parts.iter().filter(|p| what.ids.contains(&p.id)).collect();
    if parts.is_empty() || parts.len() != what.ids.len() {
        return late();
    }
    if let Some((from, to)) = what.lines
        && (parts.len() != 1 || from >= to || to as usize > parts[0].rows.len())
    {
        return no(NoCode::Invalid, "These lines are not in one part.");
    }
    Ok(Found { file, parts, whole: false })
}

impl Found<'_> {
    /// Changed lines that were meant, as places in the patch.
    fn rows(&self, shown: &Shown, lines: Option<(u32, u32)>) -> BTreeSet<usize> {
        let all = self.parts.iter().flat_map(|p| match lines {
            Some((from, to)) => p.rows.start + from as usize..p.rows.start + to as usize,
            None => p.rows.clone(),
        });
        all.filter(|at| shown.patch.rows[*at].is != Is::Same).collect()
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether the folder has it, and not only another branch.
fn here(shown: &Shown, file: &File) -> Result<()> {
    let path = &file.path;
    match shown.away.as_ref().and_then(|away| away.of(file)) {
        None => Ok(()),
        Some("") => no(NoCode::Late, format!("{path} is another one in this folder now, so nothing was changed.")),
        Some(branch) => {
            let words = format!("{path} is in the branch {branch} and not in this folder, so nothing was changed.");
            no(NoCode::Late, words)
        }
    }
}

fn what_of(what: &What, found: &Found) -> String {
    let file = name(&what.path);
    match (found.whole, what.lines) {
        (true, _) => file.to_owned(),
        (_, Some((from, to))) if to - from == 1 => format!("a line in {file}"),
        (_, Some(_)) => format!("some lines in {file}"),
        _ if found.parts.len() == 1 => format!("a part of {file}"),
        _ => format!("{} parts of {file}", found.parts.len()),
    }
}

impl Book {
    pub fn keep(&self, thing: ThingId, span: Span, what: &What, kept: bool) -> Result<()> {
        let shown = self.shown(thing, span)?;
        let found = find(&shown, what)?;
        if kept {
            here(&shown, found.file)?;
        }
        let mut it = self.inner();
        let mut before = BTreeMap::new();
        for part in &found.parts {
            let Some((from, to)) = what.lines else {
                before.insert(part.id.clone(), it.state.decide(&part.id, kept.then_some(None)));
                continue;
            };
            let all = shown.patch.changed(part);
            let was = it.state.kept.get(&part.id).cloned();
            let was = was.map_or_else(Vec::new, |some| some.unwrap_or_else(|| all.clone()));
            let is = |n: &u32| if (from..to).contains(n) { kept } else { was.contains(n) };
            let now: Vec<u32> = all.iter().copied().filter(is).collect();
            let now = if now.is_empty() { None } else { Some((now != all).then_some(now)) };
            before.insert(part.id.clone(), it.state.decide(&part.id, now));
        }
        if found.whole && found.parts.is_empty() {
            before.insert(found.file.id.clone(), it.state.decide(&found.file.id, kept.then_some(None)));
        }
        let words = format!("{} {}", if kept { "Keep" } else { "Do not keep" }, what_of(what, &found));
        it.state.undo.push(Undo {
            words,
            base: shown.before.tree.clone(),
            dropped: 0,
            files: vec![],
            kept: before,
            run: None,
        });
        it.decided()
    }

    /// Keeps all that is surely of this thread, as one act. What was decided before stays so.
    pub fn keep_own(&self, thing: ThingId, span: Span) -> Result<()> {
        let shown = self.shown(thing, span)?;
        let mut it = self.inner();
        let mut before = BTreeMap::new();
        for (file, from) in shown.files.iter().zip(&shown.from) {
            let is_here = |at: &usize| here(&shown, &shown.patch.files[*at]).is_ok();
            if !file.surely || file.committed || !from.as_ref().is_some_and(is_here) {
                continue;
            }
            for id in file.parts.iter().map(|p| &p.id).chain(file.parts.is_empty().then_some(&file.id)) {
                if !it.state.kept.contains_key(id) {
                    before.insert(id.clone(), it.state.decide(id, Some(None)));
                }
            }
        }
        if before.is_empty() {
            return Ok(());
        }
        it.state.undo.push(Undo {
            words: "Keep all of this session".into(),
            base: shown.before.tree.clone(),
            dropped: 0,
            files: vec![],
            kept: before,
            run: None,
        });
        it.decided()
    }

    /// Drops something: the file gets back what it had there before.
    pub fn put_back(&self, thing: ThingId, span: Span, what: &What) -> Result<()> {
        let shown = self.shown(thing, span)?;
        let found = find(&shown, what)?;
        let file = found.file;
        let rows = found.rows(&shown, what.lines);
        let every = file.rows().filter(|at| shown.patch.rows[*at].is != Is::Same).count();
        // All lines of a new file are the file, and so with one that is gone.
        let whole = found.whole || rows.len() == every && matches!(file.became, Became::New | Became::Gone);
        let mut it = self.inner();
        it.still_here(&shown, file)?;
        let files = if whole { it.whole(&shown, file)? } else { vec![it.some(&shown, file, &rows)?] };
        let words = format!("Drop {}", what_of(what, &found));
        let dropped = found.parts.len().max(1) as u32;
        let undo = Undo { words, base: shown.before.tree.clone(), dropped, files, kept: BTreeMap::new(), run: None };
        it.lays(undo, Blobs::new())?;
        if whole { Ok(()) } else { it.carry(&shown, file, &rows) }
    }

    /// Takes the last keep or drop back.
    pub fn undo(&self) -> Result<()> {
        let mut it = self.inner();
        let Some(undo) = it.state.undo.last().cloned() else { return no(NoCode::Late, "There is nothing to undo.") };
        // A reopened book has a new staging name. A kill during Undo must leave it known.
        it.save()?;
        if let Err(mut why) = it.writes(&undo.files, true, true, &Blobs::new()) {
            if why.words == CHANGED {
                // It stays: the bytes are still there when the file is as it was.
                why.words = "This changed since then, so it cannot be undone here.".into();
            }
            return Err(why);
        }
        it.state.undo.pop();
        it.state.take_back(undo.kept);
        it.decided()
    }
}

impl Inner {
    /// Writes all of these files, or none.
    pub(crate) fn lays(&mut self, undo: Undo, blobs: Blobs) -> Result<()> {
        let (files, run) = (undo.files.clone(), undo.run);
        // Written down first: if Nova dies in the middle, the way back is there.
        self.state.undo.push(undo);
        self.decided()?;
        let Err(mut why) = self.writes(&files, false, true, &blobs) else { return Ok(()) };
        // Some may be there already. Nothing stays half way.
        if let Err(left) = self.writes(&files, true, false, &blobs) {
            why.words += &format!(" Part of it is written already and could not be put back: {}", left.words);
            return Err(why);
        }
        if let Some(undo) = self.state.undo.pop() {
            self.state.take_back(undo.kept);
        }
        self.state.jobs.retain(|job| Some(job.run) != run);
        self.save().and(Err(why))
    }

    /// How a file lies there now. Nothing when it is not there, also when it only has the place of one that `goes`.
    fn lies(&self, path: &str, goes: &HashSet<String>) -> Result<Option<(&'static str, Vec<u8>)>> {
        let place = self.safe(path)?;
        let failed = |e: io::Error| No { code: NoCode::Failed, words: format!("{path} cannot be read: {e}") };
        let about = match fs::symlink_metadata(&place) {
            Ok(about) => about,
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
            Err(e) => return Err(failed(e)),
        };
        // Many disks take `A.txt` for `a.txt`. The place itself says which of them it is.
        let same = || files::real(&place).is_ok_and(|real| files::bare(&real) == files::bare(&place));
        if goes.contains(&path.to_lowercase()) && (about.is_dir() || !about.is_symlink() && !same()) {
            return Ok(None);
        }
        if about.is_dir() {
            return no(NoCode::Late, format!("{path} is a folder now."));
        }
        Ok(Some(if about.is_symlink() {
            let to = fs::read_link(&place).map_err(failed)?;
            (LINK, to.to_string_lossy().replace('\\', "/").into_bytes())
        } else {
            (if runs(&about) { "100755" } else { "100644" }, fs::read(&place).map_err(failed)?)
        }))
    }

    /// A path may not lead out of the folder through a link that somebody put there.
    fn safe(&self, path: &str) -> Result<std::path::PathBuf> {
        let place = self.repo.place(path);
        let mut above = place.parent();
        while let Some(folder) = above.filter(|f| *f != self.repo.root) {
            if fs::symlink_metadata(folder).is_ok_and(|m| m.is_symlink()) {
                return no(
                    NoCode::Invalid,
                    format!("The folder of {path} is a link now, so nothing was written there."),
                );
            }
            above = folder.parent();
        }
        Ok(place)
    }

    /// Whether git takes what lies there for this one of its own. Without links a link is a file that holds where it leads.
    fn is(&self, path: &str, (mode, bytes): &(&str, Vec<u8>), side: &Side, git: &[u8]) -> Result<bool> {
        let kind = (*mode == LINK) == side.is_link() || cfg!(windows);
        Ok(kind && (bytes == git || !side.is_link() && self.repo.name(path, bytes)? == side.id))
    }

    /// What to write so that these files become from the first of git's versions the second. The first has to lie there.
    /// Lines that stay keep every byte. `exact`: how one lay in a folder, where that is known.
    pub(crate) fn turns(
        &self,
        all: &[Turn],
        exact: impl Fn(&str, &Option<Side>, &Side) -> Option<String>,
        blobs: &mut Blobs,
    ) -> Result<Vec<Before>> {
        if all.iter().any(|it| it.1.iter().flatten().any(Side::is_repository)) {
            return no(NoCode::Invalid, "This is another repository. Drop the change in there.");
        }
        let (goes, mut out, mut keep) =
            (going(all.iter().filter(|it| it.1[1].is_none()).map(|it| &*it.0)), vec![], vec![]);
        let mut room = 16 << 20;
        for all in all.chunks(MANY) {
            let known = self.repo.objects(all.iter().flat_map(|it| it.1.iter().flatten()).map(|it| &*it.id))?;
            let git = |side: &Side| {
                known
                    .get(&side.id)
                    .map_or_else(|| self.repo.object(&side.id).map(Cow::Owned), |it| Ok(Cow::Borrowed(&**it)))
            };
            let current = together(all, |_, (path, _)| self.lies(path, &goes));
            for ((path, [old, new]), now) in all.iter().zip(current) {
                let now = now?;
                let was = old.as_ref().map(&git).transpose()?;
                // Line by line, when only the ends of its lines are others than git's.
                let mut lines = None;
                match (&now, old.as_ref().zip(was.as_ref())) {
                    (None, None) => {}
                    (Some(_), None) => {
                        return no(NoCode::Late, format!("{path} lies there already, so nothing was written."));
                    }
                    (Some(now), Some((side, was))) => {
                        if let Some(new) = new.as_ref().filter(|_| now.0 != LINK && now.1[..] != was[..]) {
                            lines = edit::over(&now.1, was, &git(new)?);
                        }
                        if lines.is_none() && !self.is(path, now, side, was)? {
                            return late();
                        }
                    }
                    _ => return late(),
                }
                let same = now.as_ref().zip(was.as_ref()).is_some_and(|(now, was)| now.1[..] == was[..]);
                let (mut was, mut is) = (old.clone(), new.clone());
                if let (Some(side), Some((mode, bytes))) = (&mut was, now) {
                    side.mode = mode.into();
                    if !same {
                        keep.push((out.len(), false, bytes));
                    }
                }
                if let Some(side) = &mut is {
                    if let Some(id) = exact(path, old, side) {
                        side.id = id;
                    } else if !same && !side.is_link() {
                        let bytes = lines.map_or_else(|| self.repo.as_file(&side.id, path), Ok)?;
                        keep.push((out.len(), true, bytes));
                    }
                }
                out.push(Before { path: path.clone(), was, is });
            }
            // The next step needs these same bytes. Hold at most 16 MiB until it finishes.
            let size = known.values().map(Vec::len).sum::<usize>();
            if size <= room {
                blobs.extend(known);
                room -= size;
            }
        }
        let ids = self.repo.keeps(keep.iter().map(|it| &it.2[..]))?;
        for ((at, is, _), id) in keep.into_iter().zip(ids) {
            let it = &mut out[at];
            if let Some(side) = if is { &mut it.is } else { &mut it.was } {
                side.id = id;
            }
        }
        Ok(out)
    }

    /// What the turn found may be a file of another branch. It is brought back where all that the turn made of it is in this
    /// branch or in no commit yet, or where this branch has the very same.
    fn still_here(&self, shown: &Shown, file: &File) -> Result<()> {
        let Some(away) = &shown.away else { return Ok(()) };
        here(shown, file)?;
        let head = self.repo.head();
        let has = |path: &str| self.repo.in_tree(head.as_deref()?, path);
        let old = |path: &str| file.old.as_ref().filter(|_| path == file.from()).map(|it| it.id.clone());
        let strange = |path: &str| match away.by.get(path) {
            Some(all) => all.iter().any(|it| away.strange.contains_key(it)),
            // A file that is gone looks the same in a branch that never had it.
            None => {
                let ended = away.ended.as_ref().filter(|it| away.strange.contains_key(*it));
                let gone = file.new.is_none() || path != file.path;
                gone && ended.is_some_and(|it| self.repo.in_tree(it, path).is_some()) && has(path).is_none()
            }
        };
        if [file.from(), &*file.path].into_iter().all(|path| !strange(path) || has(path) == old(path)) {
            return Ok(());
        }
        no(NoCode::Late, format!("{} is another one on this branch, so nothing was changed.", file.path))
    }

    /// The whole file as it was.
    fn whole(&self, shown: &Shown, file: &File) -> Result<Vec<Before>> {
        let (path, old, new) = (file.path.clone(), file.old.clone(), file.new.clone());
        // One that moved goes back to where it was, unless something else stands there now.
        let all = match &file.was {
            Some(was) => vec![(was.clone(), [None, old]), (path, [new, None])],
            None => vec![(path, [new, old])],
        };
        self.turns(&all, |path, _, _| shown.before.raw.get(path).cloned(), &mut Blobs::new())
    }

    /// The file with some of its lines as they were.
    fn some(&self, shown: &Shown, file: &File, rows: &BTreeSet<usize>) -> Result<Before> {
        let now = self.lies(&file.path, &HashSet::new())?;
        let (Some(current), Some(new)) = (&now, &file.new) else {
            // Lines of a file that is gone: it comes back with only these.
            return if now.is_none() && file.new.is_none() { self.some_of_gone(shown, file, rows) } else { late() };
        };
        let before = shown.before.raw.get(file.from()).map(|raw| self.repo.object(raw)).transpose()?;
        let git = self.repo.object(&new.id)?;
        if !self.is(&file.path, current, new, &git)? {
            return late();
        }
        let (mode, bytes) = current;
        let back = edit::without(&shown.patch, file, bytes, &git, before.as_deref(), |at| rows.contains(&at));
        let Some(back) = back else {
            let words = "Git keeps this file in another form than it has here, so only the whole file can be dropped.";
            return no(NoCode::Invalid, words);
        };
        let lay = |bytes: &[u8]| self.repo.keep(bytes).map(|id| Some(Side { mode: (*mode).into(), id }));
        Ok(Before { path: file.path.clone(), is: lay(&back)?, was: lay(bytes)? })
    }

    fn some_of_gone(&self, shown: &Shown, file: &File, rows: &BTreeSet<usize>) -> Result<Before> {
        let Some(old) = &file.old else { return late() };
        let Some(bytes) = edit::without(&shown.patch, file, &[], &[], None, |at| rows.contains(&at)) else {
            return late();
        };
        let git = self.repo.keep(&bytes)?;
        let id = self.repo.keep(&self.repo.as_file(&git, &file.path)?)?;
        Ok(Before { path: file.path.clone(), was: None, is: Some(Side { mode: old.mode.clone(), id }) })
    }

    /// Lines that were kept stay kept when others beside them are dropped: their part has another name then.
    fn carry(&mut self, shown: &Shown, file: &File, dropped: &BTreeSet<usize>) -> Result<()> {
        // Removed lines keep their old number. Added ones move by what was dropped before them.
        let (mut kept, mut moved) = (BTreeSet::new(), 0i64);
        for at in file.rows() {
            let row = &shown.patch.rows[at];
            match (row.is, dropped.contains(&at)) {
                (Is::Added, true) => moved -= 1,
                (Is::Removed, true) => moved += 1,
                (Is::Removed, false) if shown.is_kept_at(file, at) => drop(kept.insert((false, i64::from(row.n)))),
                (Is::Added, false) if shown.is_kept_at(file, at) => drop(kept.insert((true, i64::from(row.n) + moved))),
                _ => {}
            }
        }
        if kept.is_empty() {
            return Ok(());
        }
        let now = self.repo.moment()?;
        let patch = Patch::between(&self.repo, &shown.before.tree, &now.tree)?;
        let Some(file) = patch.files.iter().find(|f| f.path == file.path) else { return Ok(()) };
        for part in file.parts.iter().filter(|p| !self.state.kept.contains_key(&p.id)).collect::<Vec<_>>() {
            let all = patch.changed(part);
            let is = |n: &u32| {
                let row = &patch.rows[part.rows.start + *n as usize];
                kept.contains(&(row.is == Is::Added, i64::from(row.n)))
            };
            let some: Vec<u32> = all.iter().copied().filter(is).collect();
            if some.is_empty() {
                continue;
            }
            self.state.undo.last_mut().into_iter().for_each(|u| drop(u.kept.insert(part.id.clone(), None)));
            self.state.kept.insert(part.id.clone(), (some != all).then_some(some));
        }
        self.save()
    }

    /// Writes these files as they are to be, or `back` as they were. What is so already stays. All bytes lie beside them
    /// and on the disk before the first one is changed. `all`: the first that cannot be written ends it, and what this wrote
    /// goes back. Else what is neither the one nor the other is somebody's own and stays.
    fn writes(&mut self, files: &[Before], back: bool, all: bool, blobs: &Blobs) -> Result<()> {
        let ways =
            files.iter().map(|it| if back { (&*it.path, &it.is, &it.was) } else { (&*it.path, &it.was, &it.is) });
        let ways: Vec<_> = ways.collect();
        let goes = going(ways.iter().filter(|it| it.2.is_none()).map(|it| it.0));
        let mut parts = self.state.parts(&self.repo);
        // A scanner can hold a staged file after the last transfer has finished.
        if parts.exists() && fs::remove_dir_all(&parts).is_err() {
            self.state.stage = Uuid::now_v7();
            self.save()?;
            parts = self.state.parts(&self.repo);
        }
        if let Err(e) = fs::create_dir(&parts) {
            return no(NoCode::Failed, format!("Could not stage the changes: {e}"));
        }
        let staged = self.stage(&ways, &goes, &parts, all, blobs);
        let (mut ready, mut trouble) = staged.inspect_err(|_| _ = fs::remove_dir_all(&parts))?;
        // What goes comes first: a file may take the name of a folder.
        ready.sort_by_key(|it| it.2.is_some());
        for (i, (path, from, part)) in ready.iter().enumerate() {
            #[cfg(feature = "pretend")]
            crate::holds(self.repo.own.parent().unwrap_or(&self.repo.own), &format!("file {i}"));
            if let Err(why) = self.lands(path, from, part.as_deref()) {
                trouble.push(why);
                if all {
                    let there: HashSet<_> = ready[..i].iter().map(|it| it.0).collect();
                    let done: Vec<_> = files.iter().filter(|it| there.contains(&*it.path)).cloned().collect();
                    let _ = fs::remove_dir_all(&parts);
                    if let Err(left) = self.writes(&done, !back, false, blobs) {
                        trouble.push(left)
                    }
                    break;
                }
            }
        }
        let _ = fs::remove_dir_all(parts);
        let words = trouble.iter().map(|it| &*it.words).collect::<Vec<_>>().join(" ");
        trouble.first().map_or(Ok(()), |first| no(first.code, words))
    }

    fn stage<'a>(
        &self,
        ways: &[Way<'a>],
        goes: &HashSet<String>,
        parts: &Path,
        all: bool,
        blobs: &Blobs,
    ) -> Result<(Vec<Ready<'a>>, Vec<No>)> {
        fs::write(parts.join(".gitignore"), "*\n").or_else(|e| no(NoCode::Failed, e.to_string()))?;
        let (mut ready, mut trouble) = (vec![], vec![]);
        for (batch, some) in ways.chunks(MANY).enumerate() {
            let ids = some.iter().flat_map(|it| [it.1, it.2]).flatten().map(|it| &*it.id);
            let known = self.repo.objects(ids.filter(|id| !blobs.contains_key(*id)))?;
            let results = together(some, |n, &(path, from, to)| {
                let part = parts.join((batch * MANY + n).to_string());
                self.readies(path, [from, to], [blobs, &known], goes, &part)
                    .map(|it| it.map(|from| (path, from, to.is_some().then_some(part))))
            });
            for result in results {
                match result {
                    Ok(it) => ready.extend(it),
                    Err(why) if all => return Err(why),
                    Err(why) if why.code == NoCode::Late => {}
                    Err(why) => trouble.push(why),
                }
            }
        }
        on_the_disk(&parts.join(".gitignore"))
            .or_else(|e| no(NoCode::Failed, format!("The disk did not take it: {e}")))?;
        Ok((ready, trouble))
    }

    /// Lays what a file is to be into `part`, if it is as it was. Nothing when it is there already.
    fn readies(
        &self,
        path: &str,
        ends: [&Option<Side>; 2],
        known: [&Blobs; 2],
        goes: &HashSet<String>,
        part: &Path,
    ) -> Result<Option<Print>> {
        let failed = |e: io::Error| No { code: NoCode::Failed, words: format!("{path} could not be written: {e}.") };
        let now = print(self.lies(path, goes)?.as_ref().map(|it| (it.0, &it.1[..])));
        let [from, to] = ends.map(|side| {
            side.as_ref()
                .map(|side| {
                    let bytes = known.iter().find_map(|map| map.get(&side.id));
                    bytes
                        .map(|b| (&*side.mode, &b[..]))
                        .ok_or_else(|| No { code: NoCode::Failed, words: format!("Nova has lost what {path} was.") })
                })
                .transpose()
        });
        let (from, to) = (from?, to?);
        if now == print(to) {
            return Ok(None);
        } else if now != print(from) {
            return late();
        }
        let place = self.repo.place(path);
        if now.is_some() {
            patient(|| free(&place)).map_err(failed)?;
        }
        if let Some((mode, bytes)) = to {
            make(&place, part, bytes, mode).map_err(failed)?;
        }
        Ok(Some(now))
    }

    /// The part takes its place in one step, if nobody has saved there meanwhile. Without a part the file goes.
    fn lands(&self, path: &str, from: &Print, part: Option<&Path>) -> Result<()> {
        let failed = |e: io::Error| No { code: NoCode::Failed, words: format!("{path} could not be written: {e}.") };
        if print(self.lies(path, &HashSet::new())?.as_ref().map(|it| (it.0, &it.1[..]))) != *from {
            return late();
        }
        let place = self.repo.place(path);
        let above = place.parent().unwrap_or(&self.repo.root);
        if let Some(part) = part {
            fs::create_dir_all(above).map_err(failed)?;
            return match patient(|| fs::rename(part, &place)) {
                // Another disk hangs in this folder.
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                    let near = above.join(format!(".nova-part-{}", Uuid::now_v7().simple()));
                    let went =
                        fs::copy(part, &near).and_then(|_| on_the_disk(&near)).and_then(|()| fs::rename(&near, &place));
                    went.inspect_err(|_| _ = fs::remove_file(&near))
                }
                went => went,
            }
            .map_err(failed);
        }
        patient(|| fs::remove_file(&place)).map_err(failed)?;
        // Git knows no empty folders: what came with the file goes with it.
        above.ancestors().take_while(|it| *it != self.repo.root && fs::remove_dir(it).is_ok()).for_each(drop);
        Ok(())
    }
}

type Way<'a> = (&'a str, &'a Option<Side>, &'a Option<Side>);
type Ready<'a> = (&'a str, Print, Option<std::path::PathBuf>);
/// What a file is, to tell whether it still is that. Where the system knows no such thing, whether it runs as a program is
/// not asked.
type Print = Option<(String, Uuid)>;

fn print(it: Option<(&str, &[u8])>) -> Print {
    it.map(|(mode, bytes)| (if cfg!(windows) { "" } else { mode }.into(), Uuid::new_v5(&Uuid::NAMESPACE_OID, bytes)))
}

/// These paths and the folders above them, as a disk knows them that takes `A` for `a`.
pub fn going<'a>(paths: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let mut all = HashSet::new();
    for path in paths {
        let path = path.to_lowercase();
        path.match_indices('/').for_each(|(at, _)| _ = all.insert(path[..at].to_owned()));
        all.insert(path);
    }
    all
}

/// Files in one batch can wait for the disk together. Their order stays the same.
fn together<'a, T: Sync, R: Send>(items: &'a [T], f: impl Fn(usize, &'a T) -> R + Sync) -> Vec<R> {
    let group =
        |(n, items): (usize, &'a [T])| items.iter().enumerate().map(|(i, it)| f(n * 25 + i, it)).collect::<Vec<_>>();
    if items.len() <= 25 {
        return group((0, items));
    }
    std::thread::scope(|scope| {
        let jobs: Vec<_> = items.chunks(25).enumerate().map(|it| scope.spawn(move || group(it))).collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

/// On Windows whoever only looks at a file for a moment can keep others from it.
fn patient(mut does: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let again = if cfg!(windows) { 15 } else { 0 };
    for _ in 0..again {
        match does() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) => {
                sleep(Duration::from_millis(20))
            }
            done => return done,
        }
    }
    does()
}

/// Whether another file can take the place of this one.
#[cfg(windows)]
fn free(place: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    // To delete it, a link itself and not where it leads. All others may go on with it.
    let ask = fs::OpenOptions::new().access_mode(0x1_0000).custom_flags(0x20_0000).share_mode(7).open(place);
    match ask.and_then(|it| it.metadata()) {
        Ok(it) if it.permissions().readonly() => {
            Err(io::Error::new(io::ErrorKind::ReadOnlyFilesystem, "it may only be read"))
        }
        Err(e) if e.raw_os_error() == Some(32) => Err(io::Error::new(e.kind(), "it is open in another program")),
        it => it.map(drop),
    }
}

#[cfg(unix)]
fn free(_: &Path) -> io::Result<()> {
    Ok(())
}

/// All that was handed to the disk before is really on it. For one file that costs what it costs for five hundred.
fn on_the_disk(last: &Path) -> io::Result<()> {
    if last.is_symlink() { Ok(()) } else { fs::OpenOptions::new().append(true).open(last)?.sync_all() }
}

#[cfg(unix)]
fn runs(about: &fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o100 != 0
}

#[cfg(windows)]
fn runs(_: &fs::Metadata) -> bool {
    false
}

/// Hands a file to the disk. On a Mac that does not wait until the disk has written it: `on_the_disk` does so once for all.
#[cfg(target_os = "macos")]
fn hands_over(file: &fs::File) -> io::Result<()> {
    unsafe extern "C" {
        safe fn fsync(file: i32) -> i32;
    }
    if fsync(std::os::fd::AsRawFd::as_raw_fd(file)) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(not(target_os = "macos"))]
fn hands_over(file: &fs::File) -> io::Result<()> {
    file.sync_all()
}

/// A file as it is to take its `place`, where git does not see it.
fn make(place: &Path, part: &Path, bytes: &[u8], mode: &str) -> io::Result<()> {
    #[cfg(unix)]
    if mode == LINK {
        use std::os::unix::ffi::OsStrExt;
        return std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(bytes), part);
    }
    let mut file = fs::File::create_new(part)?;
    io::Write::write_all(&mut file, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let before = fs::symlink_metadata(place).ok().filter(fs::Metadata::is_file);
        let now = before.map_or_else(|| file.metadata(), Ok)?.permissions().mode();
        // Whoever may read it may run it.
        let mode = if mode == "100755" { now | (now & 0o444) >> 2 } else { now & !0o111 };
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    #[cfg(windows)]
    let _ = (place, mode);
    hands_over(&file)
}
