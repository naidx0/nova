//! Sets of shapes under the small arrow: each is a drawing in a folder and stands there with a picture of itself. The folders
//! are read again whenever somebody looks, so what one lays into them is there at once.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, SystemTime};

use nova_model::ThingId;
use nova_model::plugs::{as_file, sets};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Editor, Import, Measure, Paste};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Id, Kind, Snapshot};
use stencil_canvas::view::CanvasView;
use stencil_kit::{MenuChild, MenuItem};
use stencil_math::DVec2;
use stencil_media::Svg;
use stencil_ui::{Document, NodeId, ui};

use super::agent::Letters;
use super::{around, frames, in_sight, luck, out, read, sight};
use crate::files::{Drawn, Seen, Stage, Tiny};
use crate::nova::Nova;
use crate::press::{hand, item};
use crate::start::Icon;

/// So long the menu waits for the disk. Then it shows those that were there last.
const WAITS: Duration = Duration::from_millis(if cfg!(test) { 10_000 } else { 150 });
/// A picture of more than this is drawn too slowly for a menu, and says nothing so small.
const DRAWN: usize = 600;
/// Beside what is there already.
const BESIDE: f64 = 100.0;

type Stamp = (u64, Option<SystemTime>);

struct Read {
    set: sets::Set,
    stamp: Stamp,
    it: Result<Snapshot, String>,
}

struct Shown {
    read: Arc<Read>,
    picture: OnceCell<Option<Seen>>,
}

/// Those that were there when somebody looked last.
#[derive(Default)]
pub struct Sets(Vec<Rc<Shown>>);

/// The folder of the project in which this drawing lies. On another computer the same path is none of ours.
fn project(nova: &Nova, thing: ThingId) -> Option<PathBuf> {
    if !nova.desk.is_here(thing) {
        return None;
    }
    nova.desk.project_at(thing)?.folder.map(PathBuf::from)
}

/// Reads what is there now, and then does this with all of it.
pub fn looks(nova: &mut Nova, thing: ThingId, then: impl FnOnce(&mut Nova, Vec<MenuItem>) + Send + 'static) {
    let (data, project, post) = (nova.data.clone(), project(nova, thing), nova.post());
    let known: Vec<_> = nova.my::<Sets>().0.iter().map(|it| it.read.clone()).collect();
    std::thread::spawn(move || {
        let (gives, gets) = channel();
        let late = post.clone();
        std::thread::spawn(move || {
            let all = sets::all(&data, project.as_deref()).into_iter().map(|it| reads(it, &known)).collect::<Vec<_>>();
            if let Err(all) = gives.send(all) {
                late.send(move |n| came(n, all.0));
            }
        });
        let all = gets.recv_timeout(WAITS).ok();
        drop(gets);
        post.send(move |n| {
            if let Some(all) = all {
                came(n, all);
            }
            let lines = lines(n, thing);
            then(n, lines);
        });
    });
}

fn reads(set: sets::Set, known: &[Arc<Read>]) -> Arc<Read> {
    let is = std::fs::metadata(&set.path).ok();
    let stamp = (is.as_ref().map_or(0, |it| it.len()), is.and_then(|it| it.modified().ok()));
    if let Some(it) = known.iter().find(|it| it.set == set && it.stamp == stamp) {
        return it.clone();
    }
    let it = sets::takes(&set).map_err(|why| format!("Couldn't read this shape set: {why}.")).and_then(|it| opens(&it));
    Arc::new(Read { set, stamp, it })
}

/// What such a file has in it.
pub fn opens(bytes: &[u8]) -> Result<Snapshot, String> {
    let it = *read(bytes)?.downcast::<Snapshot>().map_err(|_| "This isn't a drawing.")?;
    if it.shapes.is_empty() { Err("This shape set is empty.".into()) } else { Ok(it) }
}

fn came(nova: &mut Nova, all: Vec<Arc<Read>>) {
    let mine = &mut nova.my::<Sets>().0;
    let was = std::mem::take(mine);
    *mine = all
        .into_iter()
        .map(|read| {
            let same = was.iter().find(|it| Arc::ptr_eq(&it.read, &read)).cloned();
            same.unwrap_or_else(|| Rc::new(Shown { read, picture: OnceCell::new() }))
        })
        .collect();
}

fn lines(nova: &mut Nova, thing: ThingId) -> Vec<MenuItem> {
    let all = nova.my::<Sets>().0.clone();
    let (theirs, own): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.read.set.theirs);
    let mut lines = vec![MenuItem::section("Shape sets")];
    lines.extend(own.into_iter().map(|it| line(thing, it)));
    if !theirs.is_empty() {
        lines.push(MenuItem::section("This project"));
        lines.extend(theirs.into_iter().map(|it| line(thing, it)));
    }
    let folder = sets::own(&nova.data);
    lines.push(MenuItem::separator());
    lines.push(item(Icon::Folder, "Open shape sets folder", move |n| n.file(folder.clone(), false)));
    lines
}

#[track_caller]
fn line(thing: ThingId, it: Rc<Shown>) -> MenuItem {
    let its = it.clone();
    let puts = super::bar::on(thing, move |doc, view| {
        if let Ok(set) = &its.read.it {
            chosen(doc, view, set);
            view.focus(doc);
        }
    });
    let mut line = MenuItem::new(it.read.set.name.clone()).on_click(move |doc| puts.now(doc));
    if let Err(why) = &it.read.it {
        line = line.title(why.clone()).disabled(true);
    }
    line.lead = Some(MenuChild::new(move |doc, at| shot(doc, at, &it)));
    line
}

/// As it looks on a drawing.
fn shot(doc: &mut Document, at: NodeId, it: &Shown) {
    let seen = it.picture.get_or_init(|| {
        let set = it.read.it.as_ref().ok().filter(|it| it.shapes.len() <= DRAWN)?;
        let options = export::Options { background: false, ..export::Options::default() };
        let set = sight::whole(&Doc::new(set.clone()), false, &mut Letters(&mut doc.fonts));
        let svg = export::svg(&set, None, true, &options, &mut doc.fonts).ok()?;
        let svg = Svg::parse(svg.as_bytes(), None).ok()?;
        Some(Seen { size: svg.size(), is: Drawn::Lines(svg), on_light: false, says: None, tiny: Tiny::No })
    });
    let at = ui!(retain doc, at => <span class="pop-shot"></span>);
    if let Some(seen) = seen {
        let stage = Stage::new(doc, at, seen, 1.0);
        doc.set_painted(at, stage);
    }
}

/// The person chose it: it lands in the middle of what they see, or beside all that is there when something lies there.
fn chosen(doc: &mut Document, view: &CanvasView, set: &Snapshot) {
    let new = view.edit(doc, |it, m| {
        let wide = size(set);
        let sees = it.camera().visible(it.view());
        let middle = DVec2::new(sees.x + (sees.w - wide.x) / 2.0, sees.y + (sees.h - wide.y) / 2.0);
        let lies = DRect { x: middle.x, y: middle.y, w: wide.x, h: wide.y };
        let all = it.doc();
        let free = all.children(None).iter().all(|id| super::bar::apart(&all.bounds(*id), &lies));
        let at = if free { middle } else { beside(all) };
        let (step, new) = puts(it, m, set, at);
        drop(step);
        it.select(&new);
        let lies = around(&new.iter().map(|id| it.doc().bounds(*id)).collect::<Vec<_>>());
        (new, lies)
    });
    let (ids, Some(lies)) = new else { return };
    let (frame, sees) = {
        let it = view.editor();
        let (camera, foot) = (it.camera(), super::bar::FOOT);
        (one(it.doc(), &ids), camera.visible(it.view() - DVec2::new(0.0, foot)))
    };
    if let Some(it) = frame {
        return frames::goes(doc, view, it);
    }
    if lies.x < sees.x || lies.y < sees.y || lies.x + lies.w > sees.x + sees.w || lies.y + lies.h > sees.y + sees.h {
        let size = view.editor().view();
        sight::goes(doc, view, in_sight(&lies, size));
    }
}

/// Where something new has room: to the right of all that is there.
fn beside(all: &Doc) -> DVec2 {
    all.content().map_or(DVec2::ZERO, |it| DVec2::new(it.x + it.w + BESIDE, it.y))
}

/// Of a set with only one frame, that lies behind all the rest of it.
pub fn one(all: &Doc, ids: &[Id]) -> Option<Id> {
    let mut its = ids.iter().copied().filter(|it| frames::of(all, *it).is_some());
    let first = its.next()?;
    let on: HashSet<_> = frames::on(all, first).into_iter().chain([first]).collect();
    (its.next().is_none() && ids.iter().all(|it| on.contains(it))).then_some(first)
}

/// So much room it takes. The name of a frame stands over that.
pub fn size(set: &Snapshot) -> DVec2 {
    let all = Doc::new(set.clone());
    lies(&all, all.children(None)).map_or(DVec2::ZERO, |it| DVec2::new(it.w, it.h))
}

fn lies(all: &Doc, ids: &[Id]) -> Option<DRect> {
    let of = |id: &Id| frames::of(all, *id).map_or_else(|| all.bounds(*id), |it| it.lies);
    around(&ids.iter().map(of).collect::<Vec<_>>())
}

/// All of a set with its corner there, and what of it lies on the page itself. A frame gets a name that none has yet. The step
/// is still open, and has in it whatever was done in one that was open before.
pub fn puts<'a>(it: &'a mut Editor, m: &'a mut dyn Measure, set: &Snapshot, at: DVec2) -> (Batch<'a>, Vec<Id>) {
    // The kit pastes only as a step of its own, unless one is open. One that nobody closes stays so until the next one does.
    std::mem::forget(it.batch(&mut *m));
    // Within a group that is open it would land in that.
    for _ in 0..64 {
        if it.state()["focus"].is_null() {
            break;
        }
        it.key_down(&stencil_ui::Key::Escape, Default::default());
    }
    let was: HashSet<_> = it.doc().children(None).iter().copied().collect();
    let all = Doc::new(set.clone());
    let deep = |id: Id| std::iter::successors(Some(id), |it| all.parent(*it)).count();
    let mut shapes = set.shapes.clone();
    shapes.sort_by_cached_key(|it| deep(it.id));
    it.paste(Paste::Shapes(Import { shapes, assets: set.assets.clone() }), None, &mut *m);
    let new: Vec<_> = it.doc().children(None).iter().copied().filter(|it| !was.contains(it)).collect();
    let mut step = it.batch(m);
    if let Some(is) = lies(step.editor().doc(), &new) {
        // What is locked in the set is free at the top, so nothing of this can fail.
        _ = step.translate(&new, at - DVec2::new(is.x, is.y));
    }
    let doc = step.editor().doc();
    let old: HashSet<_> =
        frames::all(doc).iter().filter(|it| was.contains(&it.id)).map(|it| frames::called(doc, it)).collect();
    let same = new.iter().filter_map(|id| frames::of(doc, *id));
    let same: Vec<_> = same.filter_map(|it| Some((it.name?, frames::called(doc, &it)))).collect();
    for (name, called) in same.into_iter().filter(|it| old.contains(&it.1)) {
        let free = (2..).map(|n| format!("{called} {n}")).find(|it| !old.contains(it));
        _ = step.retext(name, &free.unwrap_or_default());
    }
    (step, new)
}

/// Only these of a drawing, as the file of a set.
pub fn cut(m: &mut dyn Measure, all: &Snapshot, ids: &[Id]) -> Result<Vec<u8>, String> {
    let mut it = Editor::new(all.clone(), luck());
    let left: Vec<_> = it.doc().children(None).iter().copied().filter(|it| !ids.contains(it)).collect();
    {
        let mut step = it.batch(m);
        // An arrow that led to one of them ends where it is.
        let went = if left.is_empty() { Ok(()) } else { step.lock(&left, false).and_then(|()| step.delete(&left)) };
        went.map_err(|why| why.to_string())?;
    }
    let mut set = it.doc().snapshot();
    let used: HashSet<_> =
        set.shapes.iter().filter_map(|it| if let Kind::Image(it) = &it.kind { Some(it.asset) } else { None }).collect();
    set.assets.retain(|it| used.contains(&it.id));
    if set.shapes.is_empty() {
        return Err("Select something to make a shape set.".into());
    }
    let bytes = export::file(&Doc::new(set));
    sets::fits(&bytes).map_err(|why| format!("This can't be a shape set: {why}."))?;
    Ok(bytes)
}

/// Where one of this name would lie, and whether it does already. An agent makes one for its project.
pub fn place(nova: &Nova, thing: ThingId, name: &str) -> Result<PathBuf, String> {
    if !nova.desk.is_here(thing) {
        return Err("Only from a drawing on this computer".into());
    }
    let folder = project(nova, thing).map_or_else(|| sets::own(&nova.data), |it| it.join(sets::THEIRS));
    let name = as_file(name).ok_or("A set needs a name: words.")?;
    let all = sets::all(&nova.data, project(nova, thing).as_deref());
    let to = folder.join(format!("{name}{}", super::PLUG.is().ends[0]));
    if sets::find(&all, &name).is_some() || to.symlink_metadata().is_ok() {
        return Err(format!("There's already a set called {name:?}. Choose another name."));
    }
    Ok(to)
}

/// An agent writes nothing outside of the project, wherever a link there leads.
pub fn keeps(to: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let no = |why: std::io::Error| format!("Couldn't save the shape set: {why}.");
    let folder = to.parent().unwrap_or(to);
    if let Some(project) = folder.ends_with(sets::THEIRS).then(|| folder.ancestors().nth(2)).flatten() {
        let mut at = project.to_owned();
        for part in std::path::Path::new(sets::THEIRS) {
            at.push(part);
            if at.symlink_metadata().is_ok_and(|it| !it.is_dir()) {
                return Err("The folder for this project's shape sets is a link to another place.".into());
            }
        }
    }
    std::fs::create_dir_all(folder).map_err(no)?;
    nova_first::whole(to, bytes).map_err(no)
}

/// What is chosen becomes a set of Nova's own, called after its frame or the first words on it.
pub fn saves(doc: &mut Document, view: &CanvasView) {
    let (all, ids) = {
        let it = view.editor();
        (it.doc().snapshot(), frames::with_theirs(&it))
    };
    let bytes = view.edit(doc, |_, m| cut(m, &all, &ids));
    let all = Doc::new(all);
    let frame = ids.iter().find_map(|id| frames::of(&all, *id)).map(|it| frames::called(&all, &it));
    let words = || {
        let inside = all
            .paint_order()
            .iter()
            .filter(|id| std::iter::successors(Some(**id), |it| all.parent(*it)).any(|it| ids.contains(&it)));
        inside.filter_map(|id| all.shape(*id)?.kind.text()).map(nova_model::called).find(|it| !it.is_empty())
    };
    let name = frame.or_else(words).and_then(|it| as_file(&it)).unwrap_or_else(|| "Set".into());
    hand(doc, move |n| {
        let bytes = match bytes {
            Ok(it) => it,
            Err(why) => return n.tell(why),
        };
        let (data, post) = (n.data.clone(), n.post());
        std::thread::spawn(move || {
            // The first ones come with the folder, and would not come any more.
            let there = sets::all(&data, None);
            let names = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") });
            let to = |name: &str| sets::own(&data).join(format!("{name}{}", super::PLUG.is().ends[0]));
            let name = names.into_iter().find(|it| sets::find(&there, it).is_none() && !to(it).exists());
            let name = name.unwrap_or_default();
            let says = match keeps(&to(&name), &bytes) {
                Ok(()) => format!("\"{name}\" saved. Find it under More tools."),
                Err(why) => why,
            };
            post.send(move |n| n.tell(says));
        });
    });
}
