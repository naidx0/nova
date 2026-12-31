//! The pictures that an agent saw, looked at one after the other. A page shows the copy that was kept, under the name of the
//! file or of the tool that gave it, and goes on to the next one in its place. Which one it shows is in its address, so that it is known after a restart. Only
//! a tab of its own loses then whose picture it shows, and with that the others.

use std::path::{Path, PathBuf};

use nova_desk::{Shot, View};
use nova_model::files::{self, file_url};
use nova_model::{Kind, Profile, ThingId};
use stencil_ui::ClipboardData;
use stencil_window::Image;

use super::read::{Drawn, Got, Seen};
use crate::nova::Nova;
use crate::talk::sees;

/// All that were seen in the turn of the one that this page shows, and which of them that is.
pub fn among(nova: &Nova, page: ThingId) -> Option<(ThingId, usize, Vec<Shot<'_>>)> {
    let own = nova.desk.is_here(page) || nova.desk.computer_for(page).is_some_and(|it| !it.room);
    let path = super::path(nova, page).filter(|it| own && it.parent().is_some_and(|it| it.ends_with("seen")))?;
    let talk = nova.desk.carrier(page).or_else(|| nova.see::<super::Files>().alone.get(&page).copied())?;
    let all = nova.desk.seen_with(talk, path.to_str()?);
    let at = all.iter().position(|it| Path::new(&files::written(it.kept)) == path)?;
    Some((talk, at, all))
}

/// Where the file lies that was read. None: it is no file, or on another computer, where nobody may even look.
pub fn lies(nova: &Nova, talk: ThingId, it: &Shot) -> Option<PathBuf> {
    if it.path.is_empty() || !nova.desk.is_here(talk) {
        return None;
    }
    files::within(&super::works_in(nova, talk)?, it.path)
}

/// The same, only to be said: on another computer it is as its agent wrote it.
pub fn says_from(nova: &Nova, talk: ThingId, it: &Shot) -> Option<PathBuf> {
    let far = !it.path.is_empty() && !nova.desk.is_here(talk);
    if far { Some(it.path.into()) } else { lies(nova, talk, it) }
}

/// The same for the one that this page shows.
pub fn stands_for(nova: &Nova, open: ThingId) -> Option<PathBuf> {
    among(nova, open).and_then(|(talk, at, all)| lies(nova, talk, &all[at]))
}

/// The file that was read, with its own name, as long as it is still that picture. Otherwise the copy.
pub fn still(lies: Option<PathBuf>, kept: PathBuf) -> PathBuf {
    let Some(lies) = lies else { return kept };
    let read = |it: &Path| std::fs::read(it).ok();
    let same = std::fs::metadata(&lies).ok().map(|it| it.len()) == std::fs::metadata(&kept).ok().map(|it| it.len());
    if same && read(&lies).is_some_and(|it| read(&kept) == Some(it)) { lies } else { kept }
}

/// The name of its file, or of what gave it.
pub fn called(nova: &Nova, it: &Shot) -> String {
    if it.path.is_empty() { it.name.clone() } else { nova.desk.file_called(it.path).to_owned() }
}

fn page(nova: &Nova, it: &Shot) -> (String, String) {
    (file_url(it.kept), called(nova, it))
}

/// A press on a small one. The page that shows one of this talk already shows this one now.
pub fn looks_at(nova: &mut Nova, talk: ThingId, kept: &str) {
    let all = nova.desk.seen_with(talk, kept);
    let Some((url, name)) = all.iter().find(|it| it.kept == kept).map(|it| page(nova, it)) else { return };
    let open = nova.desk.tools_of(talk).into_iter().find(|it| among(nova, *it).is_some());
    match open.filter(|_| nova.desk.in_a_tab().is_none()) {
        Some(open) => nova.act_then_type(|d| {
            d.went(open, &url, &name);
            d.go(View::Thing(open));
        }),
        None => nova.act_then_type(|d| d.page_beside(talk, Kind::Page { url, profile: Profile::Mine }, &name)),
    }
}

/// To the one before or after it that is still there.
pub fn steps(nova: &mut Nova, open: ThingId, back: bool) {
    let Some((talk, at, all)) = among(nova, open) else { return };
    let here = nova.desk.is_here(talk);
    let there = |it: &&Shot| if here { Path::new(it.kept).exists() } else { sees::is_there(nova, talk, it) };
    let next = if back { all[..at].iter().rev().find(there) } else { all[at + 1..].iter().find(there) };
    if let Some((url, name)) = next.map(|it| page(nova, it)) {
        nova.act(|d| d.went(open, &url, &name));
    }
    keys_back(nova, open);
}

/// Whoever pressed a button at the picture goes on with the arrows and Escape.
fn keys_back(nova: &mut Nova, open: ThingId) {
    nova.later(move |doc, _| _ = crate::press::focus(doc, &super::body_id(open)));
}

/// The same for itself in the row on top.
pub fn alone(nova: &mut Nova, open: ThingId) {
    let Some((talk, at, all)) = among(nova, open) else { return };
    let (url, name) = page(nova, &all[at]);
    nova.act_then_type(|d| d.page_as_tab(talk, Kind::Page { url, profile: Profile::Mine }, &name));
    // Beside no talk it does not say whose it is, and its arrows go through the same turn.
    if let Some(page) = nova.desk.front().thing() {
        nova.my::<super::Files>().alone.insert(page, talk);
    }
}

/// As a file: a folder, a message and the box of a talk all take one.
pub fn copies(nova: &mut Nova, open: ThingId) {
    let Some(kept) = super::path(nova, open) else { return };
    let data = if nova.desk.is_here(open) {
        ClipboardData { files: vec![still(stands_for(nova, open), kept)], ..ClipboardData::default() }
    } else {
        // No file of it is here, so its dots go.
        let Some(Got::Picture(Seen { is: Drawn::Dots(it), says: None, .. })) =
            super::got(nova, open).filter(|it| !it.is_tiny())
        else {
            return;
        };
        let (width, height, pixels) = (it.width, it.height, super::small::full(it).into());
        let image = Some(Image { width, height, scale: 1.0, pixels, template: false });
        ClipboardData { image, ..ClipboardData::default() }
    };
    nova.copy_data(data);
    nova.tell("Copied the picture");
    keys_back(nova, open);
}
