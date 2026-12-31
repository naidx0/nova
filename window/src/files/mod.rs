//! Files, as they look: what an agent made can be read and looked at beside the talk. A file is a page thing with a
//! `file:` address, so that an agent's hand on a page works on it too. What the engine of the browser shows best it shows
//! (pages, PDF, video, sound). The rest the window draws itself. A file that was written again shows again.

mod card;
mod draws;
pub mod far;
mod fits;
pub mod kept;
mod picture;
pub mod read;
mod rows;
mod shots;
mod small;
mod solid;
#[cfg(test)]
pub mod tests;
pub mod watch;
mod words;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nova_desk::{Over, Show, View, words as says};
use nova_model::files::{self, FileKind};
use nova_model::{Kind, Profile, ThingId};
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::all;
use crate::areas::Area;
use crate::lately::{Lately, STAYS};
use crate::news::News;
use crate::nova::Nova;
use crate::plugs;
use crate::press::press;
use crate::start::Icon;
use crate::{pages, panes};
use read::{Reader, Reading, Stamps};

pub use card::{card, changed, looks, row_height, sized, small_in};
pub use picture::{Near, Stage};
pub use read::{Drawn, Got, Seen};
#[cfg(test)]
pub use shots::steps;
pub use shots::{called as shot_called, lies as lay_at, looks_at, still};

pub const SHEET: Sheet = sheet!("files.css");

const NO_BLENDER: &str = "Needs Blender, free at blender.org";
const AT_IT: &str = "Blender makes its model ready to turn.";
const GET_BLENDER: &str = "https://www.blender.org/download/";
/// In its menu. Only a file of this computer has one here.
pub const PROGRAM: &str = "Open in its own program";

/// Nobody answers at the port of this site of this computer. From now on that is looked after.
pub fn stopped(nova: &Nova, url: &str) -> bool {
    let Some(port) = files::door(url) else { return false };
    let site = format!("http://localhost:{port}");
    nova.see::<watch::Watch>().looks(nova, &site);
    nova.see::<card::Things>().gone.contains(&site)
}

/// So long a picture waits for the words of a document. Tests run on computers that are busy with others.
const WAITS: Duration = Duration::from_millis(if cfg!(test) { 9_000 } else { 4 });

<<<<<<< the-base
/// Dots of a picture for each point of its place: as on a fine screen, for a window can go to another one.
pub fn fine(nova: &Nova) -> f32 {
    2.0 * nova.larger().max(1.0)
}

/// So much of pictures in tabs that nobody sees stays in memory, and as long as `lately`, so that going to and fro between them
/// is quick: one as large as a whole screen, or two usual ones.
const HIDDEN: usize = 32 << 20;
||||||| 993d694b1b
/// So much of pictures in tabs that nobody sees stays in memory, so that going to and fro between them is quick.
const HIDDEN: usize = 64 << 20;
=======
/// Dots of a picture for each point of its place: as on a fine screen, for a window can go to another one.
pub fn fine(nova: &Nova) -> f32 {
    2.0 * nova.larger().max(1.0)
}

/// So much of pictures in tabs that nobody sees stays in memory, and as long as `lately`, so that going to and fro between them
/// is quick.
const HIDDEN: usize = 64 << 20;
>>>>>>> as-it-was

/// What is open, and how each was left. A tab one comes back to stands where it stood.
#[derive(Default)]
pub struct Files {
    /// Of a picture that stands in a tab of its own the talk whose agent saw it.
    alone: HashMap<ThingId, ThingId>,
    open: HashMap<ThingId, Open>,
    /// Closed, and without what was in them: how each was left.
    left: HashMap<ThingId, Open>,
    /// The small pictures on cards, and which were asked for, each with its address.
    small: Lately<String, Got, { card::KEPT }, { card::WEIGH }>,
    asked: RefCell<HashMap<String, String>>,
    draws: draws::Draws,
    blender: Blender,
    far: far::Far,
}

#[derive(Default)]
struct Open {
    as_text: bool,
    got: Option<Got>,
    /// Counts what was read.
    round: u64,
    /// When somebody began to read what is there now.
    began: Option<Instant>,
    /// When it was read or one could see it last, in seconds of the window.
    seen: f64,
    known: Stamps,
    also: Arc<Mutex<Vec<PathBuf>>>,
    /// Without news: only the pane itself wants to know.
    place: Rc<RefCell<Place>>,
    no_grid: bool,
    /// A heading that one wants to go to.
    goes: Option<String>,
    /// It could not be read any more, and that was said.
    lost: bool,
}

impl Open {
    /// Without what was read: whoever comes back reads it again.
    fn empty(mut self) -> Self {
        (self.got, self.goes) = (None, None);
        self.known.clear();
        self
    }
}

/// How far one has read: the part or the row that is on top, what stands in that part, and how far it is from the top.
#[derive(Default)]
struct Place {
    at: usize,
    text: String,
    y: f32,
}

/// The file in this place.
pub fn of(nova: &Nova, view: View) -> Option<ThingId> {
    let thing = view.thing().filter(|_| matches!(view, View::Thing(_)))?;
    path(nova, thing).map(|_| thing)
}

pub fn path(nova: &Nova, thing: ThingId) -> Option<PathBuf> {
    nova.desk.thing(thing)?.kind.file().map(PathBuf::from)
}

pub fn body_id(thing: ThingId) -> String {
    format!("file-{thing}")
}

/// All words of a file, as they stand in its pane.
fn says_all(nova: &Nova, thing: ThingId) -> String {
    match nova.see::<Files>().open.get(&thing).and_then(|it| it.got.as_ref()) {
        Some(Got::Words(text)) => all::plain(text),
        Some(Got::Lines(text)) => text.all.trim_end().into(),
        Some(Got::Table(table)) => table.rows.iter().map(|it| it.join("\t")).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// How it is shown now.
fn kind(nova: &Nova, thing: ThingId, path: &Path) -> FileKind {
    let as_text = nova.see::<Files>().open.get(&thing).is_some_and(|it| it.as_text);
    match FileKind::of(&path.to_string_lossy()) {
        // Without what lies beside it a page is only half of one.
        FileKind::Page if !nova.desk.is_here(thing) => FileKind::Text,
        _ if as_text => FileKind::Text,
        kind => kind,
    }
}

/// What a plug made of its file, and which reading of it that was.
pub fn plugged(nova: &Nova, thing: ThingId) -> Option<(u64, Arc<plugs::Plugged>)> {
    let open = nova.see::<Files>().open.get(&thing)?;
    if let Some(Got::Plug(it)) = &open.got { Some((open.round, it.clone())) } else { None }
}

/// What was read. Of a picture the small one of its card until then: it is there at once, and the whole one a moment later.
fn got(nova: &Nova, thing: ThingId) -> Option<&Got> {
    let mine = nova.see::<Files>();
    mine.open.get(&thing).and_then(|it| it.got.as_ref()).or_else(|| {
        let path =
            path(nova, thing).filter(|it| nova.desk.is_here(thing) && kind(nova, thing, it) == FileKind::Picture)?;
        let its = |url: &str| files::file_path(url).is_some_and(|it| path == Path::new(&it));
        mine.asked.borrow().iter().find_map(|(id, url)| its(url).then(|| mine.small.get(id, nova.clock)).flatten())
    })
}

/// The window draws it, and no engine is asked for it.
pub fn draws(nova: &Nova, thing: ThingId) -> bool {
    let by_engine = |it| matches!(it, FileKind::Page | FileKind::Pdf | FileKind::Video | FileKind::Sound);
    path(nova, thing).is_some_and(|path| {
        !by_engine(kind(nova, thing, &path)) || !nova.desk.is_here(thing) && far::lies(nova, thing).is_none()
    })
}

pub fn icon(kind: &Kind) -> Option<Icon> {
    kind.file().map(|it| icon_of(&it))
}

fn workbook(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
}

pub fn icon_of(path: &str) -> Icon {
    match FileKind::of(path) {
        FileKind::Page => Icon::Globe,
        FileKind::Markdown | FileKind::Pdf => Icon::FileText,
        FileKind::Picture => Icon::Image,
        FileKind::Video => Icon::Video,
        FileKind::Sound => Icon::SoundFile,
        FileKind::Table => Icon::Table,
        FileKind::Solid | FileKind::Blender => Icon::Solid,
        FileKind::Plug(plug) => plugs::of(plug).icon,
        FileKind::Text if workbook(Path::new(path)) => Icon::Table,
        FileKind::Text => Icon::Code,
    }
}

/// The window goes, and nothing goes on drawing for it.
pub fn leave(nova: &Nova) {
    nova.see::<Files>().draws.end();
}

/// Before each picture. A document that comes into view has its words in the same one.
pub fn comes(nova: &mut Nova) {
    nova.see::<watch::Watch>().rests(nova.undrawn);
    rests(nova);
<<<<<<< the-base
    far::rests(nova);
    let now = nova.clock;
    let files = nova.quiet::<Files>();
    for gone in files.small.rests(now, Got::is_held) {
        files.asked.get_mut().remove(&gone);
    }
||||||| 993d694b1b
=======
    let now = nova.clock;
    let files = nova.quiet::<Files>();
    for gone in files.small.rests(now, Got::is_held) {
        files.asked.get_mut().remove(&gone);
    }
>>>>>>> as-it-was
    let all = nova.desk.tab().map(|it| it.panes()).unwrap_or_default();
    let new = |it: &ThingId| nova.desk.is_here(*it) && !nova.see::<Files>().open.contains_key(it);
    for thing in all.iter().filter_map(|it| of(nova, it.view)).filter(new).collect::<Vec<_>>() {
        if nova.see::<Files>().left.contains_key(&thing) {
            let files = nova.my::<Files>();
            let left = files.left.remove(&thing).unwrap_or_default();
            files.open.insert(thing, left);
        }
        let Some(path) = path(nova, thing).filter(|it| kind(nova, thing, it) == FileKind::Markdown) else { continue };
        nova.my::<Files>().open.entry(thing).or_default();
        if let Some(it) = read::at_once(&path, WAITS) {
            came(nova, thing, &path, FileKind::Markdown, it);
        }
    }
}

<<<<<<< the-base
/// Of a closed file only stays how one left it. Of the pictures in tabs that nobody sees those stay whole that were seen last,
/// as many as weigh `HIDDEN` together, and models and pictures until nobody saw them for a while. Then they go, and are read
/// again when somebody looks.
||||||| 993d694b1b
/// Of a closed file only stays how one left it. Pictures in tabs that nobody sees stay whole until they weigh more than
/// `HIDDEN` together. Then all of them go, and are read again when somebody looks.
=======
/// Of a closed file only stays how one left it. Pictures in tabs that nobody sees stay whole until they weigh more than
/// `HIDDEN` together, and models and pictures until nobody saw them for a while. Then they go, and are read again when somebody
/// looks.
>>>>>>> as-it-was
fn rests(nova: &mut Nova) {
    let (now, seen) = (nova.clock, nova.desk.tab().map(|it| it.panes()).unwrap_or_default());
    let hidden = |it: &ThingId| !seen.iter().any(|pane| pane.view == View::Thing(*it));
    let open = &mut nova.quiet::<Files>().open;
    open.iter_mut().filter(|(id, _)| !hidden(id)).for_each(|(_, it)| it.seen = now);
    let files = nova.see::<Files>();
    let gone = |it: &ThingId| nova.desk.thing(*it).is_none_or(|it| it.settled);
    let closed: Vec<_> = files.open.keys().filter(|it| gone(it) || !nova.desk.needs_page(**it)).copied().collect();
    let over: Vec<_> = files.left.keys().filter(|it| gone(it)).copied().collect();
    let weighs = |it: &Open| it.got.as_ref().map_or(0, Got::weighs);
<<<<<<< the-base
    let old = |it: &Open| now - it.seen > STAYS && matches!(it.got, Some(Got::Picture(_) | Got::Solid(_)));
    let mut hidden: Vec<_> = files.open.iter().filter(|(id, _)| hidden(id)).collect();
    hidden.sort_by(|a, b| b.1.seen.total_cmp(&a.1.seen));
    let mut all = 0;
    let heavy = hidden.into_iter().filter(|(_, it)| {
        all += weighs(it);
        weighs(it) > 0 && all > HIDDEN || old(it)
    });
    let heavy: Vec<_> = heavy.map(|(id, _)| *id).collect();
||||||| 993d694b1b
    let hidden: Vec<_> = files.open.iter().filter(|(id, it)| weighs(it) > 0 && hidden(id)).collect();
    let heavy = hidden.iter().map(|(_, it)| weighs(it)).sum::<usize>() > HIDDEN;
    let heavy: Vec<_> = hidden.into_iter().filter(|_| heavy).map(|(id, _)| *id).collect();
=======
    let old = |it: &Open| now - it.seen > STAYS && matches!(it.got, Some(Got::Picture(_) | Got::Solid(_)));
    let hidden: Vec<_> = files.open.iter().filter(|(id, _)| hidden(id)).collect();
    let much = hidden.iter().map(|(_, it)| weighs(it)).sum::<usize>() > HIDDEN;
    let heavy = hidden.into_iter().filter(|(_, it)| much && weighs(it) > 0 || old(it));
    let heavy: Vec<_> = heavy.map(|(id, _)| *id).collect();
>>>>>>> as-it-was
    if closed.is_empty() && over.is_empty() && heavy.is_empty() {
        return;
    }
    let settled: Vec<_> = closed.iter().filter(|it| gone(it)).copied().collect();
    closed.iter().for_each(|it| plugs::closed(nova, *it));
    let files = nova.my::<Files>();
    for thing in closed {
        if let Some(it) = files.open.remove(&thing).filter(|_| !settled.contains(&thing)) {
            files.left.insert(thing, it.empty());
        }
    }
    over.iter().for_each(|it| _ = files.left.remove(it));
    for thing in heavy {
        if let Some(it) = files.open.remove(&thing) {
            files.open.insert(thing, it.empty());
        }
    }
}

/// Something was read. What one asked for before is not what one looks at now, and what was read before is not news when it
/// comes later.
fn came(nova: &mut Nova, thing: ThingId, at: &Path, of: FileKind, it: Reading) {
    if path(nova, thing).is_none_or(|it| it != at) || kind(nova, thing, at) != of {
        return;
    }
    let (here, now) = (nova.desk.is_here(thing), nova.clock);
    let unsaved = match (of, &it.got) {
        (FileKind::Plug(plug), Got::Not(_)) if here => plugs::unsaved(nova, plug, thing),
        _ => None,
    };
    let open = nova.my::<Files>().open.entry(thing).or_default();
    if open.began.is_some_and(|began| began > it.began) {
        return;
    }
    // What one draws on is more than its file: the last strokes may be nowhere else.
    if !matches!(open.got, Some(Got::Plug(_)))
        && let Some(unsaved) = unsaved
    {
        (open.got, open.round) = (Some(Got::Plug(Arc::new(unsaved))), open.round + 1);
    }
    if let (FileKind::Plug(plug), Some(Got::Plug(_)), Got::Not(why)) = (of, &open.got, &it.got)
        && here
    {
        (open.known, open.began) = (it.known, Some(it.began));
        if !std::mem::replace(&mut open.lost, true) {
            let (why, one) = (why.trim_end_matches('.'), plug.one.to_lowercase());
            nova.tell(format!("{why}. The {one} stays here, and Nova goes on trying."));
            (plugs::of(plug).lost)(nova, thing);
        }
        return;
    }
    open.lost = false;
    let again = matches!((&open.got, &it.got), (Some(Got::Page), Got::Page));
    let made = of == FileKind::Blender && matches!(it.got, Got::Solid(_));
    (open.got, open.known, open.began, open.round) = (Some(it.got), it.known, Some(it.began), open.round + 1);
    open.seen = now;
    if again {
        pages::again(nova, thing);
    }
    if made {
        card::again(nova, at);
    }
}

/// This window wrote there itself just now. Whoever looks at it has it in the next picture, and not when it is read again.
pub fn wrote(nova: &mut Nova, thing: ThingId) {
    let Some(path) = path(nova, thing) else { return };
    let kind = kind(nova, thing, &path);
    if let Some(it) = read::now(&path, kind) {
        came(nova, thing, &path, kind, it);
    }
}

fn turn(nova: &mut Nova, thing: ThingId) {
    let open = nova.my::<Files>().open.entry(thing).or_default();
    open.as_text = !open.as_text;
    open.known.clear();
    open.place.take();
    nova.focus_box();
}

/// Where who speaks there works: in its own copy while that is there, else in the folder of its project, else in one that the
/// engine made for it. The engine says the same: `folder_of` in crates/nova-host/src/changes.rs.
pub fn works_in(nova: &Nova, from: ThingId) -> Option<PathBuf> {
    if let Some(copy) = nova.desk.thing(from).and_then(|it| it.copy.as_ref()).filter(|it| it.there()) {
        return Some(PathBuf::from(&copy.folder));
    }
    let own = || Some(nova.data.join("work").join(nova.desk.thing(from)?.workspace.to_string()));
    nova.desk.project_at(from).and_then(|it| it.folder.map(PathBuf::from)).or_else(own)
}

/// The folder of the file one reads, and where the session works.
fn folders(nova: &Nova, from: ThingId) -> Vec<PathBuf> {
    let reads = path(nova, from).as_deref().and_then(Path::parent).map(Path::to_owned);
    reads.into_iter().chain(works_in(nova, from)).collect()
}

/// Whether what is really there lies in one of them: for a picture that a file names, for nobody pressed.
fn lies_in(folders: &[PathBuf], it: &Path) -> bool {
    folders.iter().any(|folder| files::inside(folder, &it.to_string_lossy()).is_some())
}

#[cfg(test)]
thread_local! {
    /// How often somebody asked where a file lies. Each time all names on the way to it are looked at.
    pub static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where the file is that this names, when it is there: beside the file one reads, or where the session works.
pub fn find(nova: &Nova, from: ThingId, link: &str) -> Option<PathBuf> {
    if !nova.desk.is_here(from) {
        return None;
    }
    #[cfg(test)]
    LOOKED.set(LOOKED.get() + 1);
    let named = says::file_link(link).0;
    let all: Vec<_> = folders(nova, from).iter().filter_map(|it| files::within(it, &named)).collect();
    let there = if files::whole(&named).is_some() { all.first() } else { all.iter().find(|it| it.exists()) }.cloned();
    if matches!(FileKind::of(&named), FileKind::Plug(_)) && there.as_ref().is_none_or(|it| !it.exists()) {
        // The person gave it another name since that was said.
        let now = |it: &PathBuf| nova.desk.moved(from, &it.to_string_lossy())?.kind.file();
        return all.iter().find_map(now).map(PathBuf::from).or(there);
    }
    there
}

/// A press on a link that names a file: its name in what an agent said, or in a file one reads. It opens beside, and when
/// it is open it is gone to. A report names what lies beside it, or what lies in its project. `alone`: as a tab on top. False
/// when it is not there.
pub fn open(nova: &mut Nova, from: ThingId, link: &str, alone: bool) -> bool {
    let reads = path(nova, from);
    if let Some(heading) = link.strip_prefix('#').filter(|_| reads.is_some()) {
        nova.my::<Files>().open.entry(from).or_default().goes = Some(heading.into());
        return true;
    }
    if !nova.desk.is_here(from) {
        far::open(nova, from, says::file_link(link).0, alone);
        return true;
    }
    let Some(there) = find(nova, from, link) else { return false };
    if there.is_dir() {
        nova.file(there, false);
        return true;
    }
    let Some((url, name)) = files::there(&there) else { return false };
    let page = Kind::Page { url, profile: Profile::Mine };
    nova.act_then_type(|d| if alone { d.page_as_tab(from, page, &name) } else { d.page_beside(from, page, &name) });
    true
}

/// Its line stands in the head of its pane: what it is, and what one does with a file.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let Some(kept) = path(nova, thing) else { return at };
    // Of a copy of what an agent read the file counts.
    let read = shots::among(nova, thing).map(|(talk, at, all)| {
        let shot = &all[at];
        shots::says_from(nova, talk, shot).unwrap_or_else(|| shots::called(nova, shot).into())
    });
    let (is_read, file) = (read.is_some(), read.unwrap_or(kept));
    let (is, far) = (FileKind::of(&file.to_string_lossy()), far::on(nova, thing));
    let name = nova.desk.file_called(&file.to_string_lossy()).to_owned();
    let as_text = nova.see::<Files>().open.get(&thing).is_some_and(|it| it.as_text);
    // Its tab has its name already, so here stands where it lies. A folder that Nova made for it is no place anybody knows.
    // Nor is the one of an answer that stands beside its talk. That says there what is wrong with the file it follows.
    let lacks = pages::lacks(nova, thing);
    let own = lacks.is_some() || file.starts_with(nova.data.join("work"));
    let folder = file.parent().filter(|_| !own).map(|it| says::short_path(&it.to_string_lossy()));
    // A drawing is known by its name, and only then by its place.
    let (says, folder) = match folder {
        // Its name, and in a project from there on. All of it is under the pointer.
        _ if is_read => {
            let project = nova.desk.project_at(thing).and_then(|it| it.folder);
            let inside = project.and_then(|it| file.strip_prefix(it).ok()).map(|it| it.to_string_lossy().into_owned());
            (inside.unwrap_or(name), None)
        }
        _ if let Some(why) = lacks => {
            (nova.desk.look(View::Thing(thing)).name.to_owned(), Some(why.to_owned()).filter(|it| !it.is_empty()))
        }
        folder if matches!(is, FileKind::Plug(_)) => (name, folder),
        Some(folder) if panes::is_said(nova, View::Thing(thing)) => (folder, None),
        _ => (name, None),
    };
    let looks = if as_text { "As it looks" } else { "As text" };
    let large = |full| if full { "Back to its place" } else { "Open large" };
    let pane = nova
        .desk
        .tab()
        .and_then(|t| t.pane_of(View::Thing(thing)).map(|pane| (pane, t.full == Some(pane))))
        .filter(|_| nova.desk.over() == Over::Nothing);
    let icon = icon(&Kind::Page { url: files::file_url(&file.to_string_lossy()), profile: Profile::Mine })
        .unwrap_or(Icon::FileText);
    ui!(retain doc, at =>
        <div class="file-line">
            <span class="file-icon" title={is.word()}><i:{icon}/></span>
            <b class="fades" title={if is_read { file.to_string_lossy().into_owned() } else { says::short_path(&file.to_string_lossy()) }}>{says}</b>
            if let Some(it) = &folder { <span class="file-lies fades">{it}</span> }
            if let Some(it) = &far { <span class="file-kind">{format!("on {it}")}</span> }
            <span class="file-gap"></span>
            if matches!(is, FileKind::Markdown | FileKind::Table) || is == FileKind::Page && far.is_none() {
                <button class="icon file-turns" title={looks} aria-label={looks} on:click={press(move |n| turn(n, thing))}><i:{if as_text { Icon::View } else { Icon::Code }}/></button>
            }
            if let Some((pane, full)) = pane {
                <button class="icon file-large" title={large(full)} aria-label={large(full)} on:click={press(move |n| n.act(|d| d.fill(pane)))}><i:{if full { Icon::Smaller } else { Icon::Larger }}/></button>
            }
            if is_read {
                <button class="icon" title="Copy the picture" aria-label="Copy the picture" on:click={press(move |n| shots::copies(n, thing))}><i:{Icon::Copy}/></button>
                <button class="icon" title="Open as a tab" aria-label="Open as a tab" on:click={press(move |n| shots::alone(n, thing))}><i:{Icon::Plus}/></button>
            }
            if far.is_none() { <button class="icon" title="Show in its folder" aria-label="Show in its folder" on:click={press(move |n| shows(n, thing, true))}><i:folder/></button> }
        </div>
    )
}

fn shows(nova: &mut Nova, thing: ThingId, in_folder: bool) {
    if let Some(path) = path(nova, thing).filter(|_| nova.desk.is_here(thing)) {
        // The file that was read, as long as it is there. After that the copy.
        let read = shots::stands_for(nova, thing).filter(|it| it.is_file());
        nova.file(read.unwrap_or(path), in_folder);
    }
}

fn gets(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.follow(thing, GET_BLENDER));
}

type MenuAction = fn(&mut Nova, ThingId);

/// What the menu of its pane can do with it.
pub const MENU: [(Icon, &str, &str, MenuAction); 2] = [
    (Icon::ExternalLink, PROGRAM, "", |nova, thing| shows(nova, thing, false)),
    (Icon::Copy, "Copy the path", "", |nova, thing| {
        let read = shots::among(nova, thing).and_then(|(talk, at, all)| shots::says_from(nova, talk, &all[at]));
        if let Some(path) = read.or_else(|| path(nova, thing)) {
            nova.copy(path.to_string_lossy().into_owned())
        }
    }),
];

/// The places where people have Blender: the path, and where its installer puts it.
#[derive(Clone)]
pub struct Blender(Vec<PathBuf>);

impl Default for Blender {
    fn default() -> Self {
        let name = if cfg!(windows) { "blender.exe" } else { "blender" };
        let path = std::env::var_os("PATH")
            .into_iter()
            .flat_map(|all| std::env::split_paths(&all).map(|it| it.join(name)).collect::<Vec<_>>());
        // On Windows each version has a folder of its own in that one.
        let usual = ["/Applications/Blender.app/Contents/MacOS/Blender", "C:/Program Files/Blender Foundation"];
        Self(path.chain(usual.map(PathBuf::from)).collect())
    }
}

impl Blender {
    fn find(&self) -> Option<PathBuf> {
        self.0.iter().find_map(|place| {
            let mut all: Vec<_> = std::fs::read_dir(place)
                .into_iter()
                .flatten()
                .flatten()
                .map(|it| it.path().join("blender.exe"))
                .collect();
            all.sort();
            // The last one is the newest.
            all.into_iter().rev().chain([place.clone()]).find(|it| it.is_file())
        })
    }
}

type ShownArea = (std::mem::Discriminant<Got>, Option<Box<dyn Area>>);

/// What stands in the pane.
pub struct Pane {
    thing: ThingId,
    at: NodeId,
    top: NodeId,
    room: NodeId,
    /// What is read for it now. The reader ends when this goes.
    reads: Option<(PathBuf, FileKind, Arc<()>)>,
    shown: Option<ShownArea>,
}

impl Pane {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId, _: &Nova) -> Self {
        let [mut top, mut room] = [NodeId::default(); 2];
        let at = ui!(retain doc, at =>
            <div class="file-all">
                <div ref={&mut top} class="file-top"></div>
                <div ref={&mut room} class="file-room"></div>
            </div>
        );
        Self { thing, at, top, room, reads: None, shown: None }
    }

    fn view(&mut self) -> impl Iterator<Item = &mut Box<dyn Area>> {
        self.shown.iter_mut().filter_map(|it| it.1.as_mut())
    }

    fn read(&mut self, nova: &Nova) {
        let Some(path) = path(nova, self.thing) else { return };
        let kind = kind(nova, self.thing, &path);
        if self.reads.as_ref().is_some_and(|it| it.0 == path && it.1 == kind) {
            return;
        }
        let alive = Arc::new(());
        if !nova.desk.is_here(self.thing) {
            let thing = self.thing;
            nova.post().send(move |n| far::show(n, thing));
            far::start(thing, Arc::downgrade(&alive), nova.post());
            self.reads = Some((path, kind, alive));
            return;
        }
        let open = nova.see::<Files>().open.get(&self.thing);
        let reader = Reader {
            thing: self.thing,
            path: path.clone(),
            kind,
            // What could not be shown is tried once more.
            known: open
                .filter(|it| !matches!(it.got, Some(Got::Not(_))))
                .map(|it| it.known.clone())
                .filter(|it| it.contains_key(&path))
                .unwrap_or_default(),
            also: open.map(|it| it.also.clone()).unwrap_or_default(),
            data: nova.data.clone(),
            blender: nova.see::<Files>().blender.clone(),
        };
        reader.start(Arc::downgrade(&alive), nova.post());
        self.reads = Some((path, kind, alive));
    }
}

impl Area for Pane {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let (thing, mine) =
            (self.thing, news.own::<Files>() || news.any(|show| matches!(show, Show::Tabs | Show::Thing(_))));
        if mine {
            self.read(nova);
            let among = pages::is_tool(nova, View::Thing(thing));
            doc.toggle_class(self.at, "file-tool", among);
            ui!(retain doc, self.top => <div class="file-top-in">if among { {|doc: &mut Document, at| line(doc, at, nova, thing)} }</div>);
            if let Some(got) = got(nova, thing)
                && self
                    .shown
                    .as_ref()
                    .is_none_or(|it| it.0 != std::mem::discriminant(got) || matches!(got, Got::Not(_)))
            {
                // A tab update can arrive between pointer down and up. Keep the buttons of the same notice.
                if self.shown.take().is_none_or(|it| it.0 != std::mem::discriminant(got)) {
                    doc.children(self.room).to_vec().into_iter().for_each(|it| doc.remove(it));
                }
                let (doc, at) = (&mut *doc, self.room);
                let view: Option<Box<dyn Area>> = match got {
                    Got::Words(_) => Some(Box::new(words::Words::new(doc, at, thing))),
                    Got::Lines(_) | Got::Table(_) => Some(Box::new(rows::Rows::new(doc, at, thing))),
                    Got::Picture(_) => Some(Box::new(picture::Picture::new(doc, at, thing))),
                    Got::Solid(_) => Some(Box::new(solid::Stage::new(doc, at, thing))),
                    Got::Page => Some(Box::new(pages::Body::new(doc, at, thing, nova))),
                    Got::Plug(it) => Some((it.by.pane)(doc, at, thing, nova)),
                    Got::Not(why) => not(doc, at, thing, why, nova),
                };
                self.shown = Some((std::mem::discriminant(got), view));
                return self.view().for_each(|it| it.draw(doc, nova, &News::first()));
            }
        }
        self.view().for_each(|it| it.draw(doc, nova, news));
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        self.view().next()?.beat(doc, nova)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        self.view().for_each(|it| it.fit(doc, nova));
    }

    fn leaves(&mut self, doc: &mut Document, nova: &Nova) {
        self.view().for_each(|it| it.leaves(doc, nova));
    }
}

/// Nothing to look at: why, and what one can do.
fn not(doc: &mut Document, at: NodeId, thing: ThingId, why: &str, nova: &Nova) -> Option<Box<dyn Area>> {
    let here = nova.desk.is_here(thing);
    let book = here && path(nova, thing).as_deref().is_some_and(workbook);
    ui!(retain doc, at =>
        <div class="file-not">
            <p role="status">{why}</p>
            <div class="page-ways">
                if why == NO_BLENDER { <button class="act page-way" on:click={press(move |n| gets(n, thing))}>"Get Blender"</button> }
                if book { <button class="act page-way" on:click={press(move |n| shows(n, thing, false))}>{PROGRAM}</button> }
                if here { <button class="act page-way" on:click={press(move |n| shows(n, thing, true))}>"Show in its folder"</button> }
            </div>
        </div>
    );
    None
}
