//! From a drawing to an agent: its box opens beside it, in the same tab, so that one sees what the agent draws. Nothing is sent
//! before the person sends it.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use nova_desk::{Desk, Pane, Side, View};
use nova_model::plugs::canvas::short;
use nova_model::{Along, Kind, SHAPES, ThingId};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::Editor;
use stencil_canvas::export;
use stencil_canvas::model::{Id, Kind as Shape};

use super::agent::called;
use super::{empty, frames, names};
use crate::files;
use crate::nova::Nova;

/// The talk that stands beside it, or the empty box of one.
pub fn beside(nova: &Nova, thing: ThingId) -> Option<ThingId> {
    let tab = nova.desk.tab()?;
    tab.pane_of(View::Thing(thing))?;
    tab.panes().iter().find_map(|it| match it.view {
        View::New(id) => Some(id),
        View::Thing(id) => nova.desk.thing(id).filter(|it| matches!(it.kind, Kind::Thread { .. })).map(|_| id),
        _ => None,
    })
}

/// So many are named, and the rest only by their ids.
const NAMED: usize = 6;

/// What the person points at on each drawing.
#[derive(Default)]
pub struct Chosen(pub HashMap<ThingId, One>);

#[derive(Clone, Default, PartialEq)]
pub struct One {
    ids: Vec<Id>,
    frames: bool,
    /// How the agent finds them.
    names: String,
    /// What the only frame is called.
    called: Option<String>,
    /// It was sent already, or the person took it away.
    off: bool,
}

impl One {
    pub fn of(it: &Editor, named: bool) -> Self {
        let ids = frames::picked(it);
        let called = frames::chosen(it).map(|one| nova_model::clip(&frames::called(it.doc(), &one), 24));
        let names = if named && !ids.is_empty() { called_all(it.doc(), &ids) } else { String::new() };
        Self { names, called, frames: frames::are_chosen(it), ids, off: false }
    }
}

/// They point at this now. What was taken away comes again with other shapes, and not because one of them moved.
pub fn chose(nova: &mut Nova, drawing: ThingId, mut now: One) {
    let was = nova.quiet::<Chosen>().0.get(&drawing);
    if let Some(was) = was.filter(|was| was.ids == now.ids) {
        now.off = was.off;
    }
    if was.map_or(!now.ids.is_empty(), |was| *was != now) {
        nova.my::<Chosen>().0.insert(drawing, now);
    }
}

pub fn leaves_out(nova: &mut Nova, drawing: ThingId, off: bool) {
    if let Some(it) = nova.my::<Chosen>().0.get_mut(&drawing) {
        it.off = off;
    }
}

pub fn along(nova: &Nova, talk: ThingId) -> Option<Along> {
    let drawing = |it: &Pane| if let View::Thing(id) = it.view { Some(id) } else { None };
    nova.desk.tab()?.panes().iter().filter_map(drawing).find_map(|from| {
        let it = nova.see::<Chosen>().0.get(&from).filter(|it| !it.off && !it.names.is_empty())?;
        let name = &nova.desk.thing(from).filter(|_| beside(nova, from) == Some(talk))?.name;
        let (many, what) = (it.ids.len(), if it.frames { "frame" } else { "shape" });
        Some(Along {
            from,
            says: match &it.called {
                Some(name) => format!("Frame {name}"),
                None => format!("{many} {what}{}", if many == 1 { "" } else { "s" }),
            },
            tells: format!(
                "This is about {} in the drawing \"{name}\".{}",
                it.names,
                match (it.frames, many) {
                    (true, 1) => " Change nothing outside of it.",
                    (true, _) => " Change nothing outside of them.",
                    _ => "",
                }
            ),
            points: true,
            shapes: it.ids.iter().take(SHAPES).map(ToString::to_string).collect(),
            only: it.frames,
            letter: None,
        })
    })
}

/// What is chosen, as the person calls it and as the agent finds it: by the words that stand only there, and else by its kind
/// and the beginning of its id. All of it on one frame: that too.
fn called_all(doc: &Doc, all: &[Id]) -> String {
    let bare = |it: &str| it.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut often: HashMap<String, usize> = HashMap::new();
    super::goes_through(2 * doc.paint_order().len());
    for words in doc.paint_order().iter().filter_map(|id| names::name(&doc.shape(*id)?.kind)) {
        *often.entry(bare(words)).or_default() += 1;
    }
    let ids: Vec<_> = doc.paint_order().iter().map(ToString::to_string).collect();
    let end = short(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    let sign = |id: &Id| id.to_string().chars().take(end).collect::<String>();
    let name = |id: &Id| {
        let (kind, words) = called(doc, *id)?;
        let words = bare(&words);
        let a = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
        Some(match often.get(&words) {
            _ if words.is_empty() => format!("{a} {kind} ({})", sign(id)),
            Some(1) if kind == "frame" => format!("the frame \"{words}\""),
            Some(1) => format!("\"{words}\""),
            _ => format!("\"{words}\" ({})", sign(id)),
        })
    };
    let (named, rest) = all.split_at(all.len().min(NAMED));
    let mut names: Vec<_> = named.iter().filter_map(name).collect();
    if !rest.is_empty() {
        names.push(format!("{} more ({})", rest.len(), rest.iter().map(sign).collect::<Vec<_>>().join(", ")));
    }
    let Some(last) = names.pop() else { return String::new() };
    let names = if names.is_empty() { last } else { format!("{} and {last}", names.join(", ")) };
    let there = frames::all(doc);
    let still = all.iter().filter(|id| !matches!(doc.shape(**id).map(|it| &it.kind), Some(Shape::Arrow(_))));
    let homes: HashSet<_> = still.map(|id| frames::home(doc, &there, *id).map(|it| it.id)).collect();
    let home = match homes.iter().collect::<Vec<_>>()[..] {
        [Some(home)] => there.iter().find(|it| it.id == *home).map(|it| frames::called(doc, it)),
        _ => None,
    };
    let home = home.map(|it| format!(" on the frame \"{it}\"")).unwrap_or_default();
    format!("{names}{home}")
}

/// Its box opens beside the drawing. What is chosen there goes along, also when the person took it away before.
pub fn asks(nova: &mut Nova, thing: ThingId) {
    let Some(path) = files::path(nova, thing) else { return };
    // An agent can only be given what is there.
    let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
        let empty = export::file(&Doc::new(empty()));
        match std::fs::File::create_new(&path) {
            Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            file => file?.write_all(&empty),
        }
    });
    if let Err(why) = made {
        return nova.tell(format!("This drawing cannot be kept: {why}."));
    }
    leaves_out(nova, thing, false);
    let to = beside(nova, thing);
    nova.act_then_type(|d| {
        let Some(to) = to.or_else(|| {
            d.go(View::Thing(thing));
            d.split(Side::Right)
        }) else {
            return;
        };
        gives(d, to, thing, &path);
        d.go(if d.thing(to).is_some() { View::Thing(to) } else { View::New(to) });
    });
}

/// Its file stands in the box, once, by the name that it has now.
pub fn gives(d: &mut Desk, to: ThingId, drawing: ThingId, path: &Path) {
    let path = path.to_string_lossy().into_owned();
    let before = d.thing(drawing).map(|it| it.before.clone()).unwrap_or_default();
    let mut files = d.paper(to).files.to_vec();
    files.retain(|it| !before.contains(it));
    if !files.contains(&path) {
        files.push(path);
    }
    d.attach(to, files);
}
