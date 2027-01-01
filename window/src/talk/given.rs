//! What a person gives to a talk by hand: a picture or files that they paste, or let go over it. It goes with the next
//! message, as what is chosen with the plus does.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use nova_desk::Reach;
use nova_model::files::{FileKind, file_url};
use nova_model::{Along, How, ThingId, tools::NAMED};
use nova_pages::others::{Holds, archive_holds, holds};
use stencil_image::Bitmap;
use stencil_ui::{Clipboard, Document, DropOp, Event, EventKind, NodeId, PointerButton, ui};
use stencil_window::read_clipboard;
use stencil_window::system::OpenDialog;

use super::projects;
use super::rows::short;
use crate::files;
use crate::gives;
use crate::moving;
use crate::nova::{Nova, box_id};
use crate::pages;
use crate::press::{focus, hand, opens};
use crate::start::Icon;

/// The vendors refuse a larger picture once a talk has many of them.
const SIDE: u32 = 2_000;

enum Got {
    Files(Vec<PathBuf>),
    Words(String),
    Nothing,
    Lost,
}

/// The largest file that goes to another computer.
const LARGE: u64 = 32 << 20;

/// A message that waits for its files to be on the other computer: whose it is, how many there are to be, and when it is to be
/// read.
#[derive(Default)]
pub struct Waits(Option<(ThingId, usize, Option<How>)>);

/// How many files are read for each talk: an archive before it stands at the box, and any before it goes to another computer.
#[derive(Default)]
struct Looks(HashMap<ThingId, usize>);

/// They go with the next message, each once, however they came: chosen, pasted or let go. What a browser saved with passwords
/// in it is no file for an agent: Nova asks whether to bring them in. Whoever wants an agent to have it can write where it
/// lies.
pub fn put(nova: &mut Nova, thing: ThingId, all: Vec<PathBuf>) {
    let mut free = vec![];
    for path in all {
        match holds(&path) {
            Holds::Nothing => free.push(path),
            Holds::Passwords => pages::brings(nova, path),
            Holds::Archive => looks(nova, thing, path),
        }
    }
    if !free.is_empty() {
        lands(nova, thing, free);
    }
}

/// One file out of the system's own window, for whoever wants just one. What holds passwords is none of them here either.
pub fn one_file(nova: &mut Nova, then: impl FnOnce(&mut Nova, PathBuf) + Send + 'static) {
    nova.choose(OpenDialog::default(), move |nova, all| {
        let Some(path) = all.into_iter().next() else { return };
        match holds(&path) {
            Holds::Nothing => then(nova, path),
            Holds::Passwords => pages::brings(nova, path),
            Holds::Archive => {
                let post = nova.post();
                std::thread::spawn(move || {
                    let has = archive_holds(&path);
                    post.send(move |n: &mut Nova| if has { pages::brings(n, path) } else { then(n, path) });
                });
            }
        }
    });
}

fn looks(nova: &mut Nova, thing: ThingId, path: PathBuf) {
    *nova.quiet::<Looks>().0.entry(thing).or_default() += 1;
    let post = nova.post();
    std::thread::spawn(move || {
        let has = archive_holds(&path);
        post.send(move |n: &mut Nova| {
            looked(n, thing);
            if has { pages::brings(n, path) } else { lands(n, thing, vec![path]) }
        });
    });
}

fn looked(nova: &mut Nova, thing: ThingId) {
    if let Some(many) = nova.quiet::<Looks>().0.get_mut(&thing) {
        *many -= 1;
    }
}

/// As if Nova still looked into so many.
#[cfg(test)]
pub fn looks_into(nova: &mut Nova, thing: ThingId, many: usize) {
    nova.my::<Looks>().0.insert(thing, many);
}

/// On their way: to the other computer, also while the line to it is being made, or while Nova reads them.
pub fn coming(nova: &Nova, thing: ThingId) -> usize {
    nova.desk.gives(thing).count() + nova.see::<Looks>().0.get(&thing).copied().unwrap_or(0)
}

/// Whether the other computer that this talk is on is there now, and what to say when it is not.
fn far(nova: &Nova, thing: ThingId) -> Option<Result<(), String>> {
    let it = nova.desk.computer_for(thing).filter(|_| nova.desk.is_far(thing))?;
    Some(if it.reach == Reach::Away { Err(format!("{} {}", it.name, it.is_gone())) } else { Ok(()) })
}

/// An agent on another computer would look for them there, so there they go first. While that one is away they stand at the
/// box, and the message stays there with them.
fn lands(nova: &mut Nova, thing: ThingId, all: Vec<PathBuf>) {
    match far(nova, thing) {
        Some(Ok(())) => return all.into_iter().for_each(|path| goes(nova, thing, path)),
        Some(Err(says)) => nova.tell(says),
        None => {}
    }
    stands(nova, thing, all);
}

/// At the box, and the keys are there when one sees it.
pub fn stands(nova: &mut Nova, thing: ThingId, all: Vec<PathBuf>) {
    let mut files = nova.desk.paper(thing).files.to_vec();
    for path in all.into_iter().map(|it| it.to_string_lossy().into_owned()) {
        if !files.contains(&path) {
            files.push(path);
        }
    }
    nova.act(|d| d.attach(thing, files));
    types(nova, thing);
}

/// These lie on the computer of this talk already, and something else can have their names here.
pub fn lies_there(nova: &mut Nova, thing: ThingId, all: Vec<PathBuf>) {
    let names: Vec<_> = all.iter().map(|it| it.to_string_lossy().into_owned()).collect();
    stands(nova, thing, all);
    nova.act(|d| d.lies_there(thing, &names));
}

/// One can give to a session in the list and stay where one is.
fn types(nova: &mut Nova, thing: ThingId) {
    if nova.here() == Some(thing) {
        nova.focus_box();
    }
}

/// One that cannot go stands at the box again, so that nobody sends the words without it.
fn goes(nova: &mut Nova, thing: ThingId, path: PathBuf) {
    *nova.quiet::<Looks>().0.entry(thing).or_default() += 1;
    let post = nova.post();
    std::thread::spawn(move || {
        let (is_file, size) = std::fs::metadata(&path).map_or((false, 0), |it| (it.is_file(), it.len()));
        let data = if is_file && size <= LARGE { std::fs::read(&path).ok() } else { None };
        post.send(move |n: &mut Nova| {
            looked(n, thing);
            let name = path.to_string_lossy().into_owned();
            let Some(data) = data else {
                let why = if size > LARGE { "is too large. Up to 32 MB can go" } else { "cannot be read as a file" };
                n.tell(format!("{} {why}", short(&name)));
                return stands(n, thing, vec![path]);
            };
            n.act(|d| d.give(thing, name, data));
            types(n, thing);
        });
    });
}

/// How many files of its message are where its agent works.
fn there(nova: &Nova, thing: ThingId) -> usize {
    nova.desk.paper(thing).files.iter().filter(|it| nova.desk.astray(thing, it).is_none()).count()
}

/// Whether all files of this message are where its agent works. Else they go there now, and the message right after them.
pub fn are_there(nova: &mut Nova, thing: ThingId, how: Option<How>) -> bool {
    let files = nova.desk.paper(thing).files.to_vec();
    let astray = |path: &String| nova.desk.astray(thing, path).map(PathBuf::from).filter(|it| it.exists());
    let lost: Vec<_> = files.iter().filter_map(astray).collect();
    let coming = coming(nova, thing);
    if lost.is_empty() && coming == 0 {
        return true;
    }
    // They cannot go there now, so they stay at the box, with the words.
    if let Some(Err(says)) = far(nova, thing)
        && !lost.is_empty()
    {
        nova.tell(says);
        return false;
    }
    let stay: Vec<_> = files.iter().filter(|it| astray(it).is_none()).cloned().collect();
    nova.act(|d| d.attach(thing, stay));
    nova.my::<Waits>().0 = Some((thing, there(nova, thing) + lost.len() + coming, how));
    // These stood at the box already, so nobody looks into them again.
    lands(nova, thing, lost);
    false
}

/// The message whose files are all there now. One whose file could not go stays, and a note has said why.
pub fn turn(nova: &mut Nova) -> Option<(ThingId, Option<How>)> {
    let (thing, many, how) = nova.see::<Waits>().0?;
    let (there, coming) = (there(nova, thing), coming(nova, thing));
    if there + coming == many && coming > 0 {
        return None;
    }
    nova.my::<Waits>().0 = None;
    (there == many).then_some((thing, how))
}

/// Where there is no plus, nobody gives anything: the talk is somebody else's, or it is over.
fn has_plus(doc: &Document, thing: ThingId) -> bool {
    doc.get_element_by_id(&format!("plus-{thing}")).is_some()
}

/// Takes what is pasted while one writes in a talk, or anywhere in it where no field has the keyboard.
pub fn paste(doc: &mut Document, nova: &Nova, clipboard: &dyn Clipboard) -> bool {
    let Some(thing) = nova.here().filter(|it| has_plus(doc, *it)) else { return false };
    let field = doc
        .focused()
        .filter(|it| doc.node(*it).tag().is_some_and(|tag| tag.is_text_field()) || doc.edit_context(*it).is_some());
    if field.is_some_and(|it| doc.get_element_by_id(&box_id(thing)) != Some(it)) {
        return false;
    }
    let folder = nova.data.join("pasted");
    let lands = move |doc: &mut Document, got| match got {
        Got::Files(all) => hand(doc, move |n| put(n, thing, all)),
        Got::Words(text) if focus(doc, &box_id(thing)) => super::helps::pastes(doc, text),
        Got::Words(_) | Got::Nothing => {}
        Got::Lost => hand(doc, |n| n.tell("Not kept. Is the disk full?")),
    };
    // Who copied may answer slowly, so nobody waits for them.
    match clipboard.detach() {
        Some(reader) => {
            let root = doc.root();
            read_clipboard(doc, root, reader, move |it| read(it, &folder), lands);
        }
        None => lands(doc, read(clipboard, &folder)),
    }
    true
}

/// Files come with their names as words, and what is copied from a table with its picture. So the picture is last, and it
/// is worked out only then.
fn read(clipboard: &dyn Clipboard, folder: &Path) -> Got {
    let all = clipboard.data_undecoded();
    if !all.files.is_empty() {
        return Got::Files(all.files);
    }
    if let Some(text) = all.text.filter(|it| !it.trim().is_empty()) {
        return Got::Words(text);
    }
    let Some(it) = clipboard.data().image else { return Got::Nothing };
    let dots = Bitmap { width: it.width, height: it.height, pixels: it.pixels.to_vec() };
    keep(dots, folder).map_or(Got::Lost, |path| Got::Files(vec![path]))
}

/// The talk has it as long as its message, so it lies with what Nova keeps.
fn keep(dots: Bitmap, folder: &Path) -> io::Result<PathBuf> {
    let large = dots.width.max(dots.height) > SIDE;
    let dots = if large { stencil_image::fit(dots, SIDE).unpremultiply() } else { dots };
    std::fs::create_dir_all(folder)?;
    let path = folder.join(chrono::Local::now().format("Picture %Y-%m-%d %H.%M.%S%.3f.png").to_string());
    stencil_image::write_png(&path, dots.width, dots.height, &dots.pixels)?;
    Ok(path)
}

/// Files are over the talk and can be let go.
pub fn over(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    if ev.kinds.files > 0 && has_plus(doc, thing) {
        doc.add_class(ev.current, "talk-takes");
        window_lets_go(doc, ev);
        moving::brought_ends(doc, None);
        ev.set_drop_operation(Some(DropOp::Copy));
        ev.stop();
    }
}

/// The window took it as long as the box had no plus yet, and hears nothing more of what the talk takes.
fn window_lets_go(doc: &mut Document, ev: &Event) {
    if let Some(window) = doc.closest(ev.current, ".window-takes") {
        doc.remove_class(window, "window-takes");
    }
}

pub fn dropped(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    doc.remove_class(ev.current, "talk-takes");
    let files = ev.data.take().map(|it| it.files).filter(|it| !it.is_empty() && has_plus(doc, thing));
    if let Some(files) = files {
        window_lets_go(doc, ev);
        ev.stop();
        hand(doc, move |n| match &*files {
            // What is new still asks where. A talk that goes on has its folder.
            [one] if n.desk.thing(thing).is_none() && one.is_dir() => projects::begin(n, thing, one),
            _ => put(n, thing, files),
        });
    }
}

/// Wherever no talk takes it. A terminal does what terminals do.
pub fn listen(doc: &mut Document, window: NodeId) {
    for kind in [EventKind::DragEnter, EventKind::DragOver] {
        doc.on(window, kind, |doc, ev| {
            if ev.kinds.files > 0 && doc.closest(ev.target, ".term").is_none() {
                // Whoever stands in the list can have them, and the rest of the window begins a session with them.
                let there = moving::brought(doc, ev.kinds.files, (ev.x, ev.y));
                doc.toggle_class(ev.current, "window-takes", !there);
                ev.set_drop_operation(Some(DropOp::Copy));
            }
        });
    }
    doc.on(window, EventKind::DragLeave, |doc, ev| {
        doc.remove_class(ev.current, "window-takes");
        moving::brought_ends(doc, None);
    });
    doc.on(window, EventKind::Drop, |doc, ev| {
        doc.remove_class(ev.current, "window-takes");
        let files =
            ev.data.take().map(|it| it.files).filter(|it| !it.is_empty() && doc.closest(ev.target, ".term").is_none());
        let Some(files) = files else {
            moving::brought_ends(doc, None);
            return;
        };
        if !moving::brought_lands(doc, files.clone(), (ev.x, ev.y)) {
            hand(doc, move |n| projects::tossed(n, files));
        }
    });
}

/// The sign of a file, or of what stands there by its name: a session, a page or a terminal.
pub fn of(nova: &Nova, path: &str) -> Icon {
    let named = path.strip_prefix(NAMED).and_then(|id| id.parse().ok()).map(ThingId);
    named.map_or_else(|| icon(path), |id| crate::marks::of(nova, Some(id)))
}

/// What went along from the Inbox, and where it is there.
pub fn letter(path: &str) -> Option<(nova_model::Letter, nova_desk::notice::About)> {
    let it = *Along::of(path)?.letter?;
    let of = nova_desk::went::about_of(&it.about)?;
    Some((it, of))
}

/// What a chip says when one points at it: all of what goes along, the name of what was named, and of a file its path.
pub fn title(nova: &Nova, path: &str) -> String {
    if let Some(it) = Along::of(path) {
        // That others wrote a letter is said only to the agent.
        return if it.letter.is_some() { it.says } else { it.tells };
    }
    if path.starts_with(NAMED) { nova.desk.is_called(path) } else { path.into() }
}

/// What plugs in has its own sign, also among the files of a message.
pub fn icon(path: &str) -> Icon {
    if let Some(it) = Along::of(path) {
        return sign(it.points);
    }
    if matches!(FileKind::of(path), FileKind::Plug(_)) { files::icon_of(path) } else { Icon::FileText }
}

/// Of what Nova puts along: the person points at it, or it is news of a drawing.
pub fn sign(points: bool) -> Icon {
    if points { Icon::Pointer } else { Icon::Canvas }
}

pub fn is_picture(path: &str) -> bool {
    FileKind::of(path) == FileKind::Picture
}

/// A picture that goes with a message, small. A press shows it as a whole beside the talk.
pub fn picture(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, id: String, path: &str) -> NodeId {
    let mut room = NodeId::default();
    // The window that sent it to another computer knows where it came from. Later the folder does: a picture keeps its name.
    let kept = || {
        Some(nova.data.join("pasted").join(nova.desk.is_called(path)).to_string_lossy().into_owned())
            .filter(|it| Path::new(it).exists())
    };
    let mine =
        nova.desk.given(path).map(str::to_owned).or_else(|| if nova.desk.is_here(thing) { None } else { kept() });
    let url = file_url(mine.as_deref().unwrap_or(path));
    let (link, pulls) = (url.clone(), url.clone());
    let at = ui!(retain doc, at =>
        <button class="given-picture made-picture" title={short(path)} aria-label={format!("Look at {}", short(path))}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { gives::files::takes(doc, ev, ev.current, thing, pulls.clone()) }}
            on:click={opens(move |n| super::follow(n, thing, &link))}><i:{Icon::Image}/><span ref={&mut room} id={&id} class="made-small"></span></button>
    );
    files::small_in(doc, room, nova, mine.is_some() || nova.desk.is_here(thing), id, &url);
    at
}
