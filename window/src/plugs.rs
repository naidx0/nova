//! What plugs into the window beside talks, pages and terminals. A new one is a folder of its own with a line here, and a line
//! in `nova-model/src/plugs.rs` that says what it is called and how its files end. From these two lines come its place under
//! the plus, its line in Find, its pane, its picture on a card and its sign. Its file is read and looked after as any other
//! (`files`), so its tab, its side and its way back are those of a file.

use std::any::Any;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use nova_desk::View;
use nova_desk::words::Unkept;
use nova_model::plugs::{self as known, Plug as Is};
use nova_model::{Along, Kind, PageAsk, Profile, ThingId, files};
use stencil_image::PremulBitmap;
use stencil_ui::{Clipboard, Document, NodeId, Sheet};

use crate::areas::Area;
use crate::canvas;
use crate::news::News;
use crate::nova::Nova;
use crate::start::Icon;

/// Who gets the small picture.
pub type Small = Box<dyn FnOnce(&mut Document, PremulBitmap)>;

pub struct Plug {
    /// The same as in the list of the engine.
    pub key: &'static str,
    pub icon: Icon,
    /// How it looks, and before that the look of what it takes from the kit.
    pub sheet: Sheet,
    pub kit: &'static [Sheet],
    /// What stands in a pane once its file was read.
    pub pane: fn(&mut Document, NodeId, ThingId, &Nova) -> Box<dyn Area>,
    /// What is in its file, away from the window. Nothing at all: a new one. The words say why it cannot be shown.
    pub read: fn(&[u8]) -> Result<Box<dyn Any + Send + Sync>, String>,
    /// How what was read looks small. It comes with one of the next pictures of the window.
    pub small: fn(&mut Document, &(dyn Any + Send + Sync), Small),
    /// Whether it took what was copied, because it has the keyboard.
    pub paste: fn(&mut Document, &dyn Clipboard) -> bool,
    /// No tab has this one any more: what was kept for it goes.
    pub closed: fn(&mut Nova, ThingId),
    /// Nobody looks at the window any more, or the keyboard is elsewhere: what waits for the disk goes there at once.
    pub hurries: fn(&Nova),
    /// The window goes. It comes back when everything lies on the disk, or with a line for each that does not. Asked again it
    /// tries those once more.
    pub leave: fn(&Nova) -> Vec<Unkept>,
    /// The window is new. What the last one could not save goes on from here.
    pub starts: fn(&Nova),
    /// The file of this one could be read before, and cannot be now.
    pub lost: fn(&Nova, ThingId),
    /// How the file of this one was, when more than that is here and could not be saved. It is shown without its file then.
    pub unsaved: fn(&Nova, ThingId) -> Option<Box<dyn Any + Send + Sync>>,
    /// An agent wants to look at one, or to work on it.
    pub asked: fn(&mut Nova, PageAsk),
    /// The agent waits for this no more. What was not begun is not begun.
    pub cut: fn(&Nova, uuid::Uuid),
    /// These of what is on it are to be seen.
    pub lights: fn(&Nova, ThingId, Vec<String>),
    /// What goes to this talk with the next words: what the person points at beside it, and what became of what it proposed.
    pub along: fn(&Nova, ThingId) -> Vec<Along>,
    /// This does not go along any more, until there is something else to say.
    pub leaves_out: fn(&mut Nova, ThingId, &Along),
}

pub const PLUGS: &[Plug] = &[canvas::PLUG];

impl Plug {
    /// What the engine knows of it. A test says that it knows each.
    pub fn is(&self) -> &'static Is {
        known::PLUGS.iter().find(|it| it.key == self.key).unwrap_or(&known::PLUGS[0])
    }
}

pub fn of(is: &Is) -> &'static Plug {
    PLUGS.iter().find(|it| it.key == is.key).unwrap_or(&PLUGS[0])
}

/// What one of them made of its file.
pub struct Plugged {
    pub by: &'static Plug,
    /// Another number for other bytes.
    pub sum: u64,
    /// So many bytes. Nothing: there is no file yet.
    pub size: usize,
    pub it: Box<dyn Any + Send + Sync>,
}

pub fn sum(bytes: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    hash.finish()
}

pub fn read(is: &'static Is, path: &Path) -> Result<Plugged, String> {
    let bytes = match known::read(path) {
        // Its first stroke makes it.
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => vec![],
        bytes => bytes.map_err(|why| files_gone(&why))?,
    };
    let by = of(is);
    Ok(Plugged { by, sum: sum(&bytes), size: bytes.len(), it: (by.read)(&bytes)? })
}

fn files_gone(why: &std::io::Error) -> String {
    crate::files::read::gone(why)
}

/// The empty tab becomes a new one of these, in the folder of its project. There is no file before something is in it.
pub fn begin(nova: &mut Nova, thing: ThingId, is: &'static Is) {
    let space = nova.desk.project_of(thing);
    let project = space.and_then(|it| nova.desk.project(it));
    if space.is_some_and(|it| project.is_some() && !nova.desk.is_here(ThingId(it.0))) {
        let one = is.one.to_lowercase();
        return nova.tell(format!("A {one} needs a project on this computer"));
    }
    let work = || nova.data.join("work").join(space.map_or_else(|| is.key.to_owned(), |it| it.to_string()));
    let folder = project.and_then(|it| it.folder.map(PathBuf::from)).unwrap_or_else(work);
    let folder = files::real(&folder).unwrap_or(folder);
    let (path, name) = free(nova, &folder, is);
    let page = Kind::Page { url: files::file_url(&path.to_string_lossy()), profile: Profile::Mine };
    nova.act_then_type(|d| d.start(thing, page, &name));
}

/// `Drawing`, or `Drawing 2` when that is there or open and still empty.
fn free(nova: &Nova, folder: &Path, is: &Is) -> (PathBuf, String) {
    let open: Vec<_> = nova.desk.things().filter(|it| !it.settled).filter_map(|it| it.kind.file()).collect();
    let mut count = 1;
    loop {
        let name = if count == 1 { is.one.to_owned() } else { format!("{} {count}", is.one) };
        let path = folder.join(format!("{name}{}", is.ends[0]));
        if !path.exists() && !open.iter().any(|it| Path::new(it) == path) {
            return (path, name);
        }
        count += 1;
    }
}

pub fn paste(doc: &mut Document, clipboard: &dyn Clipboard) -> bool {
    PLUGS.iter().any(|it| (it.paste)(doc, clipboard))
}

pub fn closed(nova: &mut Nova, thing: ThingId) {
    PLUGS.iter().for_each(|it| (it.closed)(nova, thing));
}

/// Whether this is one of them, which then answers.
pub fn asked(nova: &mut Nova, ask: PageAsk) -> Option<PageAsk> {
    let file = nova.desk.thing(ask.page).and_then(|it| it.kind.file());
    let Some(plug) = file.and_then(|it| known::of(&it)) else { return Some(ask) };
    (of(plug).asked)(nova, ask);
    None
}

pub fn cut(nova: &Nova, id: uuid::Uuid) {
    PLUGS.iter().for_each(|it| (it.cut)(nova, id));
}

pub fn lights(nova: &Nova, thing: ThingId, all: Vec<String>) {
    let file = nova.desk.thing(thing).and_then(|it| it.kind.file());
    if let Some(plug) = file.and_then(|it| known::of(&it)) {
        (of(plug).lights)(nova, thing, all);
    }
}

/// They point at something else, or took or left a change.
pub fn changed(news: &News) -> bool {
    canvas::changed(news)
}

/// What waits for the person on one of them, over the box of the talk that asks.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, talk: ThingId) -> NodeId {
    canvas::line(doc, at, nova, talk)
}

pub fn along(nova: &Nova, talk: ThingId) -> Vec<Along> {
    PLUGS.iter().flat_map(|it| (it.along)(nova, talk)).collect()
}

/// They go with the words in this box.
pub fn takes_along(nova: &mut Nova, talk: ThingId, all: &[Along]) {
    let paper = nova.desk.paper(talk);
    if paper.text.trim().is_empty() && paper.files.is_empty() {
        return;
    }
    let files: Vec<_> = all
        .iter()
        .filter(|it| it.points)
        .filter_map(|it| Some((it.from, crate::files::path(nova, it.from)?)))
        .collect();
    let points = all.iter().any(|it| it.points);
    nova.act(|d| {
        for (from, path) in &files {
            canvas::gives(d, talk, *from, path);
        }
        // What came back into the box with other words is said again, unless they point at something else now.
        let mut files = d.paper(talk).files.to_vec();
        files.retain(|it| !points || Along::of(it).is_none_or(|it| !it.points));
        files.extend(all.iter().map(Along::file).filter(|it| !d.paper(talk).files.contains(it)));
        d.attach(talk, files);
    });
    all.iter().for_each(|it| leaves_out(nova, talk, it));
}

pub fn leaves_out(nova: &mut Nova, talk: ThingId, it: &Along) {
    PLUGS.iter().for_each(|plug| (plug.leaves_out)(nova, talk, it));
}

/// The frames that the agent of this talk is kept to, unless what goes with the next words points elsewhere.
pub fn kept(nova: &Nova, talk: ThingId, all: &[Along]) -> Option<Along> {
    let only = nova.desk.thing(talk)?.only.as_deref()?;
    let waits = nova.desk.paper(talk).files.iter().filter_map(|it| Along::of(it)).any(|it| it.points);
    (!waits && !all.iter().any(|it| it.points)).then(|| only.clone())
}

/// All of it is meant again from the next words on.
pub fn lifts(nova: &mut Nova, talk: ThingId, it: &Along) {
    let name = nova.desk.thing(it.from).map(|it| it.name.clone()).unwrap_or_default();
    let mut files = nova.desk.paper(talk).files.to_vec();
    files.push(it.lifts(&name).file());
    nova.act(|d| d.attach(talk, files));
}

/// What it is about, beside the talk and lit.
pub fn shows(nova: &mut Nova, talk: ThingId, it: &Along) {
    if nova.desk.thing(it.from).is_none() {
        return nova.tell("This drawing is not there any more.");
    }
    if !it.shapes.is_empty() {
        lights(nova, it.from, it.shapes.clone());
    }
    nova.act_then_type(|d| d.view_beside(talk, View::Thing(it.from)));
}

pub fn hurries(nova: &Nova) {
    PLUGS.iter().for_each(|it| (it.hurries)(nova));
}

pub fn starts(nova: &Nova) {
    PLUGS.iter().for_each(|it| (it.starts)(nova));
}

pub fn unsaved(nova: &Nova, is: &'static Is, thing: ThingId) -> Option<Plugged> {
    let by = of(is);
    Some(Plugged { by, sum: 0, size: 1, it: (by.unsaved)(nova, thing)? })
}

pub fn leave(nova: &Nova) -> Vec<Unkept> {
    PLUGS.iter().flat_map(|it| (it.leave)(nova)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each has its line in both lists. One that is only in one of them would open as text, or not at all.
    #[test]
    fn the_window_and_the_engine_know_the_same_plugs() {
        let window: Vec<_> = PLUGS.iter().map(|it| it.key).collect();
        let engine: Vec<_> = known::PLUGS.iter().map(|it| it.key).collect();
        assert_eq!(window, engine);
        assert!(!engine.is_empty() && PLUGS.iter().all(|it| std::ptr::eq(it.is(), of(it.is()).is())));
    }
}
