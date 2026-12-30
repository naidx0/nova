//! What the disk refused of a drawing also lies in Nova's own folder, with how its file was before, so that the next start can
//! go on trying and put it together with what others wrote there. A copy goes only when the file has it for good.

use std::io;
use std::path::{Path, PathBuf};

use nova_model::ThingId;
use serde::{Deserialize, Serialize};
use stencil_canvas::doc::Doc;
use stencil_canvas::model::Snapshot;

use crate::nova::{Nova, lies};

#[derive(Serialize, Deserialize)]
pub struct Copy<P, S> {
    /// Where its file is.
    pub path: P,
    /// What was known of the file, and what is to be in it.
    pub was: S,
    pub is: S,
}

/// The large window that each Nova has.
const FIRST: &str = "window";

/// What the window whose desk lies there could not save.
fn unsaved(data: &Path, window: &Path) -> PathBuf {
    data.join("unsaved").join(window.file_name().unwrap_or_default())
}

/// Each window has its own: none takes what another still tries to save.
fn folder(nova: &Nova) -> PathBuf {
    unsaved(&nova.data, &lies(&nova.data, nova.small, nova.no).own)
}

/// A window is closed for good, and another one has its copies from the next start on. Both are named by the folder of their
/// desk. Cut off in the middle, or done twice, it does no harm.
pub fn moves(data: &Path, from: &Path, to: &Path) {
    let (from, to) = (unsaved(data, from), unsaved(data, to));
    let Ok(all) = std::fs::read_dir(&from) else { return };
    _ = std::fs::create_dir_all(&to);
    for copy in all.flatten().map(|it| it.path()) {
        // The other one may be open, and refuse the same drawing: then it writes under the plain name.
        let thing = copy.file_stem().and_then(|it| it.to_str()).and_then(|it| it.split('~').next());
        if let Some(thing) = thing {
            _ = std::fs::rename(&copy, to.join(format!("{thing}~{}.json", uuid::Uuid::new_v4())));
        }
    }
    _ = std::fs::remove_dir(&from);
}

/// What further windows left that are gone. One that opens again at this start still has its places.
fn gathers(nova: &Nova) {
    if nova.small || folder(nova) != unsaved(&nova.data, Path::new(FIRST)) {
        return;
    }
    for left in std::fs::read_dir(nova.data.join("unsaved")).into_iter().flatten().flatten() {
        let name = left.file_name();
        let further = name.to_str().is_some_and(|it| it.starts_with("window-"));
        if further && !nova.data.join(&name).join("places").exists() {
            moves(&nova.data, Path::new(&name), Path::new(FIRST));
        }
    }
}

pub fn of(nova: &Nova, thing: ThingId) -> PathBuf {
    folder(nova).join(format!("{thing}.json"))
}

/// Whole and for good when it comes back.
pub fn lays(at: &Path, path: &Path, was: &Snapshot, is: &Snapshot) -> io::Result<()> {
    let bytes = serde_json::to_vec(&Copy { path, was, is })?;
    std::fs::create_dir_all(at.parent().unwrap_or(at))?;
    nova_first::whole(at, &bytes)?;
    super::keeps::fast(at)
}

pub struct Kept {
    pub thing: ThingId,
    /// Where its copies lie. More than one when the disk refused to put them together.
    pub at: Vec<PathBuf>,
    pub it: Copy<PathBuf, Snapshot>,
}

/// What the last window left, one for each drawing. One that cannot be read stays where it is: it is somebody's work.
pub fn all(nova: &Nova) -> Vec<Kept> {
    gathers(nova);
    let files = std::fs::read_dir(folder(nova)).into_iter().flatten().flatten().map(|it| it.path());
    let copies = files.filter(|it| it.extension().is_some_and(|it| it == "json")).filter_map(|at| {
        let thing = at.file_stem()?.to_str()?.split('~').next()?.parse().ok()?;
        let it = serde_json::from_slice(&std::fs::read(&at).ok()?).ok()?;
        Some(Kept { thing, at: vec![at], it })
    });
    let mut copies: Vec<_> = copies.collect();
    copies.sort_by(|a, b| a.at.cmp(&b.at));
    let mut all: Vec<Kept> = vec![];
    for more in copies {
        match all.iter_mut().find(|it| it.thing == more.thing) {
            Some(one) => {
                let at = of(nova, more.thing);
                joins(one, more, at)
            }
            None => all.push(more),
        }
    }
    all
}

/// Two windows had the same drawing, and each something else on it. A copy goes only when all of it lies in the other one.
fn joins(one: &mut Kept, more: Kept, at: PathBuf) {
    let mut is = Doc::new(one.it.is.clone());
    is.apply(&super::differs(&more.it.was, &more.it.is));
    one.it.is = is.snapshot();
    one.at.extend(more.at);
    if lays(&at, &one.it.path, &one.it.was, &one.it.is).is_ok() {
        one.at.retain(|old| *old != at && std::fs::remove_file(old).is_err());
        one.at.insert(0, at);
    }
}
