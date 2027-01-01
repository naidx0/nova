//! What a page brought as a file. It says where that lies until the person is done with it, and takes them there.

use std::path::{Path, PathBuf};

use nova_model::ThingId;
use nova_pages::{Download, Holder, News, Pages};
use stencil_ui::{Document, NodeId, ui};

use super::{page, page_mut, seen};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub struct Load {
    file: PathBuf,
    state: Download,
    /// Those that came before it, and nobody was done with.
    more: Vec<PathBuf>,
}

impl Load {
    /// Without the one that it speaks of: what came before is still there.
    fn rest(mut self) -> Option<Self> {
        let file = self.more.pop()?;
        Some(Self { file, state: Download::Done, more: self.more })
    }

    /// What is told of on the next page: what came, and nothing that did not.
    pub fn stays(self) -> Option<Self> {
        if self.state == Download::Done { Some(self) } else { self.rest() }
    }
}

/// It is not whole yet.
pub fn comes(it: &Load) -> bool {
    matches!(it.state, Download::Started | Download::Comes(_))
}

fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn says(file: &Path, state: Download) -> String {
    let name = name(file);
    let folder = file.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
    match state {
        Download::Started => format!("{name} is being downloaded."),
        Download::Comes(part) => format!("{part}% of {name} is here."),
        Download::Done => format!("{name} is in {folder}."),
        Download::Stopped => format!("The download of {name} stopped."),
    }
}

/// All that came, by the last one.
fn all(load: &Load) -> String {
    let more = load.more.len();
    if more == 0 || load.state != Download::Done {
        return says(&load.file, load.state);
    }
    let folder = load.file.parent();
    let same = load.more.iter().all(|it| it.parent() == folder);
    let lie = folder.and_then(Path::file_name).filter(|_| same).map(|it| format!(" in {}", it.to_string_lossy()));
    format!("{} and {more} more are{}.", name(&load.file), lie.as_deref().unwrap_or(" here"))
}

pub fn came(nova: &mut Nova, thing: ThingId, file: PathBuf, state: Download) {
    let front = super::front(nova) == Some(thing);
    let words = says(&file, state);
    let Some(page) = page_mut(nova, thing) else { return };
    // An agent's file lies in a folder of its own, and the agent hears of it.
    let mine = !matches!(page.held, Holder::Agent(_));
    if let Download::Comes(_) = state {
        // Who put it aside hears of it when it is there.
        return page.load.iter_mut().filter(|it| it.file == file).for_each(|it| it.state = state);
    }
    if mine {
        let before = page.load.take().and_then(Load::stays);
        let mut more = before.map_or(vec![], |it| it.more.into_iter().chain([it.file]).collect());
        more.retain(|it| *it != file);
        page.load = Some(Load { file, state, more });
    }
    if !mine || !front {
        nova.tell(words);
    }
}

/// The tab closes, and the file comes all the same.
pub fn goes_on(nova: &mut Nova, thing: ThingId) {
    let load = page(nova, thing).and_then(|it| it.load.as_ref());
    if let Some(load) = load.filter(|it| comes(it)) {
        nova.tell(format!("The download of {} goes on.", name(&load.file)));
    }
}

/// Its tab is closed since then.
pub fn of_nobody(nova: &mut Nova, what: News) {
    if let News::Download { file, state: state @ (Download::Done | Download::Stopped) } = what {
        nova.tell(says(&file, state));
    }
}

pub fn done(nova: &mut Nova, thing: ThingId) -> bool {
    page_mut(nova, thing).is_some_and(|page| page.load.take().is_some())
}

fn stop(nova: &mut Nova, thing: ThingId) {
    let alone = alone(nova, thing);
    let Some(page) = page_mut(nova, thing) else { return };
    let Some(load) = page.load.take() else { return };
    let file = load.file.clone();
    // Where nothing else stands, the way to begin it again does.
    page.load = if alone { Some(Load { state: Download::Stopped, ..load }) } else { load.rest() };
    #[cfg(test)]
    super::web(nova).did(thing, format_args!("stop {}", file.display()));
    seen(nova).with(thing, |pages, id| pages.stop_download(id, &file));
}

fn again(nova: &mut Nova, thing: ThingId) {
    let Some(load) = page_mut(nova, thing).and_then(|page| page.load.take()) else { return };
    #[cfg(test)]
    super::web(nova).did(thing, format_args!("again {}", load.file.display()));
    seen(nova).with(thing, |pages, id| pages.gets_again(id, &load.file));
    if let Some(page) = page_mut(nova, thing) {
        page.load = load.rest();
    }
}

fn goes(nova: &mut Nova, thing: ThingId, shows: bool) {
    let Some(load) = page_mut(nova, thing).and_then(|page| page.load.take()) else { return };
    let folder = load.file.parent().filter(|it| !it.is_dir()).map(name);
    if load.file.exists() {
        nova.file(load.file, shows);
    } else if let Some(folder) = folder {
        // As on a disk that is away: it can come back, and the row with the way there stays.
        nova.tell(format!("The folder {folder} cannot be found now."));
        if let Some(page) = page_mut(nova, thing) {
            page.load = Some(load);
        }
    } else {
        nova.tell(format!("{} is not there any more.", name(&load.file)));
    }
}

/// The page is nothing but this file, so the words stand where the page would be.
pub fn alone(nova: &Nova, thing: ThingId) -> bool {
    page(nova, thing).is_some_and(|it| !it.came && it.load.is_some())
}

fn ways(doc: &mut Document, at: NodeId, thing: ThingId, load: &Load, alone: bool) -> NodeId {
    ui!(retain doc, at =>
        <span class="page-sign-acts">
            if load.state == Download::Done && !load.more.is_empty() {
                <button class="act page-way main page-does" data-does="show" title="In their folder" on:click={press(move |n| goes(n, thing, true))}>"Show them"</button>
            }
            if load.state == Download::Done && load.more.is_empty() {
                <button class="act page-way" data-does="show" title="In its folder" on:click={press(move |n| goes(n, thing, true))}>"Show it"</button>
                <button class="act page-way main page-does" data-does="open" on:click={press(move |n| goes(n, thing, false))}>"Open it"</button>
            }
            if matches!(load.state, Download::Started | Download::Comes(_)) {
                <button class="act page-way" data-does="stop" on:click={press(move |n| stop(n, thing))}>"Stop"</button>
            }
            if alone && load.state == Download::Stopped {
                <button class="act page-way" data-does="again" on:click={press(move |n| seen(n).with(thing, Pages::reload))}>"Try again"</button>
            }
            if !alone && load.state == Download::Stopped {
                <button class="act page-way" data-does="again" on:click={press(move |n| again(n, thing))}>"Try again"</button>
            }
            if !alone { <button class="icon" title="Close" aria-label="Close" on:click={press(move |n| _ = done(n, thing))}><i:x/></button> }
        </span>
    )
}

/// How far it is counts on. A number in the name of the file is no number that changes.
fn said(doc: &mut Document, at: NodeId, load: &Load) -> NodeId {
    let words = all(load);
    let (part, rest) = if let Download::Comes(part) = load.state {
        (format!("{part}%"), words.strip_prefix(&format!("{part}%")).unwrap_or(&words))
    } else {
        (String::new(), &*words)
    };
    ui!(retain doc, at => <span>if !part.is_empty() { {|doc: &mut Document, at| crate::count::bare(doc, at, &part)} }{rest}</span>)
}

/// `middle`: the place of the page itself, when it has nothing else. Otherwise a pill at its foot.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, middle: bool) -> NodeId {
    let alone = alone(nova, thing);
    // One pill at a time: what a sign-in asks comes first, and this one waits for it.
    let load = page(nova, thing)
        .and_then(|it| it.load.as_ref())
        .filter(|_| alone == middle && !super::signed::asks_now(nova, thing))
        .filter(|_| middle || !super::wishes::stands(nova, thing));
    let above = page(nova, thing).is_some_and(|p| p.hand.is_some());
    ui!(retain doc, at =>
        <div class="page-loads">
            if let Some(load) = load {
                if middle {
                    <div class="page-trouble page-load" role="status"><p>{|doc: &mut Document, at| said(doc, at, load)}</p>{|doc: &mut Document, at| ways(doc, at, thing, load, true)}</div>
                } else {
                    <div class="page-sign page-load" class:over-hand={above}>
                        <div class="glass floats page-yours" role="status"><p>{|doc: &mut Document, at| said(doc, at, load)}</p>{|doc: &mut Document, at| ways(doc, at, thing, load, false)}</div>
                    </div>
                }
            }
        </div>
    )
}
