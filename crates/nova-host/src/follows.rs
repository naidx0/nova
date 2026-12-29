//! A drawing that the person gives another name: its file gets it too. Only where that harms nobody, and else it stays as it is.

use std::path::{Path, PathBuf};

use nova_model::{Kind, Thing, ThingId, files, plugs};
use nova_store::{Keep, News, Result, Store, Write};

/// So many of its earlier places are known.
const KNOWN: usize = 12;

/// Where it lies, and where it is to lie.
struct Way {
    /// As its things have it.
    url: String,
    from: PathBuf,
    to: PathBuf,
}

/// At each moment one of the two names is there and the store knows it: first the second name, then the store, then the
/// first one goes.
pub fn follows(store: &mut Store, id: ThingId) -> Option<News> {
    let mut linked = None;
    let done = store.write(Keep::Disk, |w| {
        let Some(way) = way(w, id)? else { return Ok(None) };
        if way.from.symlink_metadata().is_ok() {
            // It is never written over another one: a second name for a file cannot be.
            if std::fs::hard_link(&way.from, &way.to).is_err() {
                return Ok(None);
            }
            linked = Some(way.to.clone());
        }
        let (was, url) = (way.from.to_string_lossy().into_owned(), files::file_url(&way.to.to_string_lossy()));
        // Whoever has it open, has it open there.
        for mut it in w.pages_at(&way.url)? {
            if let Kind::Page { url: at, .. } = &mut it.kind {
                at.clone_from(&url);
            }
            it.before.retain(|it| *it != was);
            it.before.push(was.clone());
            let over = it.before.len().saturating_sub(KNOWN);
            it.before.drain(..over);
            w.put_thing(it)?;
        }
        Ok(Some(way))
    });
    match done {
        Ok((Some(way), news)) => {
            if linked.is_some() {
                leaves(&way);
            }
            Some(news)
        }
        Ok((None, _)) => None,
        Err(_) => {
            if let Some(to) = linked {
                _ = std::fs::remove_file(to);
            }
            None
        }
    }
}

/// A window may have written there a moment ago. Then that is the newer one, and it comes along.
fn leaves(way: &Way) {
    let same = plugs::read(&way.from).is_ok_and(|from| plugs::read(&way.to).is_ok_and(|to| from == to));
    _ = if same { std::fs::remove_file(&way.from) } else { std::fs::rename(&way.from, &way.to) };
}

fn way(w: &Write, id: ThingId) -> Result<Option<Way>> {
    let Some(it) = w.thing(id)? else { return Ok(None) };
    let Some(path) = it.kind.file().filter(|it| plugs::of(it).is_some()) else { return Ok(None) };
    let from = PathBuf::from(&path);
    let (Some(name), Some(folder)) = (from.file_name().and_then(|it| it.to_str()), from.parent()) else {
        return Ok(None);
    };
    let end = &name[name.len() - ending(name)..];
    let Some(new) = plugs::as_file(&it.name) else { return Ok(None) };
    let to = folder.join(format!("{new}{end}"));
    // Another one can be open there before anything is in it.
    let free = to.symlink_metadata().is_err() && w.pages_at(&files::file_url(&to.to_string_lossy()))?.is_empty();
    let plain = from.symlink_metadata().is_ok_and(|it| it.is_file()) || !from.exists() && folder.is_dir();
    // Who is at work and heard of it may have its path in mind.
    if from == to || !free || !plain || w.at_work_on(&[name, &it.id.0.to_string()])? {
        return Ok(None);
    }
    let Kind::Page { url, .. } = it.kind else { return Ok(None) };
    Ok(Some(Way { url, from, to }))
}

/// How many letters say what it is.
fn ending(name: &str) -> usize {
    let lower = name.to_ascii_lowercase();
    let ends = plugs::PLUGS.iter().flat_map(|it| it.ends);
    ends.filter(|it| lower.ends_with(**it)).map(|it| it.len()).max().unwrap_or_default()
}

/// Where a drawing lies now that lay here once. Nothing while something lies here.
pub fn now(w: &Write, was: &Path) -> Result<Vec<Thing>> {
    let real = was.parent().and_then(|it| files::real(it).ok()).zip(was.file_name());
    let Some(was) = real.map(|(folder, name)| folder.join(name)).filter(|it| !it.exists()) else { return Ok(vec![]) };
    w.once_at(&files::written(&was.to_string_lossy()))
}
