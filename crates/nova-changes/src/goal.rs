//! What a goal needs of the copy that it works in: how that looks, and the way back. Never of a folder that is no copy.

use crate::{
    Shelf,
    git::{Result, no},
    see::names,
};
use nova_model::{NoCode, files};
use std::{fs, path::Path};

impl Shelf {
    /// How this copy looks now, under a name to come back to, and what of these files and folders is not as it was under
    /// that older name. Without one: as when the copy was made.
    pub fn since(&self, folder: &Path, old: Option<&str>, files: &[String]) -> Result<(String, Vec<String>)> {
        let book = self.book(folder)?;
        let mut copy = book.inner();
        let (mut origin, now) = (copy.origin()?, copy.repo.moment()?);
        // The first look of a goal is one without an older name, and nobody goes back behind that.
        if old.is_none() {
            origin.lay.clear()
        }
        let lay = now.raw.iter().filter(|(path, id)| origin.began.raw.get(*path) != Some(id));
        origin.lay.insert(now.tree.clone(), lay.map(|(path, id)| (path.clone(), id.clone())).collect());
        let (began, now) = (origin.began.tree.clone(), now.tree);
        copy.state.origin = Some(origin);
        copy.save()?;
        if files.is_empty() {
            return Ok((now, vec![]));
        }
        let whole = files::real(folder).unwrap_or_default();
        let whole = files::bare(&whole);
        let at = whole.strip_prefix(files::bare(&book.root)).unwrap_or(Path::new(""));
        // At proposal time, refuse files whose changes git would never see.
        if old.is_none() {
            let all = copy.repo.mine.name(&["ls-tree", "-r", "--name-only", "-z", &now], b"")?;
            let has = |file: &String| all.split('\0').any(|it| Path::new(it).starts_with(at.join(file)));
            if let Some(file) = files.iter().find(|file| !has(file)) {
                let why = "so nobody would see a change of it. Name a file of the project that git does not leave out.";
                return no(NoCode::Invalid, format!("Git sees no {file} here, {why}"));
            }
        }
        let changed = names(&copy.repo, old.unwrap_or(&began), &now)?;
        let named = |it: &&Path| files.iter().any(|file| it.starts_with(file));
        let those = changed.iter().filter_map(|it| Path::new(&it.0).strip_prefix(at).ok()).filter(named);
        Ok((now, those.map(|it| it.to_string_lossy().replace('\\', "/")).collect()))
    }

    /// Everything in this copy is as it was under that name.
    pub fn back(&self, folder: &Path, to: &str) -> Result<()> {
        let book = self.book(folder)?;
        let mut copy = book.inner();
        let origin = copy.origin()?;
        let now = copy.repo.moment()?.tree;
        let changed = names(&copy.repo, &now, to)?;
        copy.repo.turns(to)?;
        // Git gives every line the end that its settings name. A file has those that it had.
        for (path, ..) in changed {
            let id = origin.lay.get(to).and_then(|it| it.get(&path)).or(origin.began.raw.get(&path));
            let place = copy.repo.place(&path);
            let (Some(id), Ok(there)) = (id, fs::read(&place)) else { continue };
            let lay = copy.repo.object(id)?;
            let words = |text: &[u8]| text.iter().copied().filter(|it| *it != b'\r').collect::<Vec<_>>();
            if lay != there && words(&lay) == words(&there) {
                fs::write(&place, lay).or_else(|e| no(NoCode::Failed, format!("{path} could not be written: {e}")))?;
            }
        }
        Ok(())
    }
}
