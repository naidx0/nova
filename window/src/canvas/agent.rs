//! An agent draws. It says steps in words, and they are done where the person sees the drawing: all of them as one step back,
//! or none when one is wrong. Its hand goes to what it did. One in a tab behind, or in none, is drawn on just as well.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use nova_model::plugs::canvas::{COLORS, FORMS, drew, says, short};
use nova_model::tools::{Drawn, Drew};
use nova_model::{PageAnswer, PageAsk, PageWant, ThingId, Up};
use serde_json::{Map, Value};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Editor, End, Inspect, Make, Measure, ScriptError, StyleEdit};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Color, Form, Id, Look, Snapshot, Swatch, TextStyle};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::Document;
use uuid::Uuid;

use super::colors::{self, Ground};
use super::frames::Frame;
use super::keeps::{self, Arrives, Keeps, Way};
use super::sketch::{Proposal, Proposals, Touches};
use super::{Away, Visits, around, asks, by_name, frames, hand_of, luck, read, sets, sketch};
use crate::files;
use crate::nova::{Nova, Post};

/// A picture for a model is never wider or higher.
const PICTURE: f64 = 1_568.0;
/// Smaller than this, words on it can hardly be read.
const READS: f64 = 0.6;
/// So many of what was drawn are shown again by a press.
const LIT: usize = 200;
const SIZE: DVec2 = DVec2::new(180.0, 100.0);
const FRAME: DVec2 = DVec2::new(800.0, 500.0);
const NOTE: DVec2 = DVec2::new(160.0, 160.0);
/// Lower than this nobody reads letters on a screen, and so high they are well read.
const LEAST: f64 = 9.0;
const GOOD: f64 = 12.0;
/// The room that a drawing has beside a talk, while no pane shows it.
const ROOM: DVec2 = DVec2::new(800.0, 800.0);
/// So long after its last picture a window can be found hidden, and so long a picture may take.
const HIDES: Duration = Duration::from_millis(1_100);
const LOOKS: Duration = Duration::from_secs(3);
/// So many that were drawn are known by their numbers.
const KNOWN: usize = 64;
/// In a step that adds a set, all of its file. The engine put it there.
const FILE: &str = "file";

pub type Step = Map<String, Value>;
/// What it calls the shapes that it makes.
type Names = HashMap<String, Id>;

/// What agents asked of the drawings here.
#[derive(Default)]
pub struct Asks {
    /// Not begun yet.
    waits: RefCell<Vec<Uuid>>,
    /// The last that were drawn. One whose answer came too late is asked for again, and is not drawn twice.
    drawn: RefCell<VecDeque<Uuid>>,
    /// All but the picture is there.
    looks: RefCell<HashMap<Uuid, (Tells, Option<Drew>)>>,
}

pub fn cut(nova: &Nova, id: Uuid) {
    nova.see::<Asks>().waits.borrow_mut().retain(|it| *it != id);
}

/// The frames that the person keeps it to, and their drawing. The engine says so, whatever the agent wrote.
fn only(it: &Value) -> Option<(ThingId, Vec<Id>)> {
    let frames = it["frames"].as_array()?.iter().filter_map(|it| it.as_str()?.parse().ok()).collect();
    Some((ThingId(it["drawing"].as_str()?.parse().ok()?), frames))
}

pub fn asked(nova: &mut Nova, ask: PageAsk) {
    let PageAsk { id, page, by, want, .. } = ask;
    let (mut steps, look, propose, before, kept) = match want {
        PageWant::Look => (vec![], Value::Bool(true), false, None, None),
        PageWant::Run { program, .. } => match serde_json::from_str::<Value>(&program) {
            Ok(it) => {
                let steps: Vec<_> =
                    it["do"].as_array().into_iter().flatten().filter_map(Value::as_object).cloned().collect();
                let before = it["again"].as_str().and_then(|it| it.parse::<Uuid>().ok());
                (steps, it["look"].clone(), it["propose"] == true, before, only(&it["only"]))
            }
            Err(_) => return answers(nova, page, id, Err("These are no steps.".into())),
        },
    };
    nova.see::<Asks>().waits.borrow_mut().push(id);
    // When its last picture was a moment ago, nobody knows yet that the window is hidden. Then this wakes it.
    after(nova, HIDES, |_| ());
    nova.does(move |doc, nova| {
        let asks = nova.see::<Asks>();
        let mut waits = asks.waits.borrow_mut();
        let Some(at) = waits.iter().position(|it| *it == id) else { return };
        waits.remove(at);
        drop(waits);
        let post = nova.post();
        let again = before.is_some_and(|it| asks.drawn.borrow().contains(&it));
        if again {
            steps.clear();
        }
        let stands_over = nova.see::<Proposals>().all.contains_key(&page);
        let (at, mut only) = kept.unwrap_or((page, vec![]));
        if at != page && !steps.is_empty() {
            let why = "The person points at a frame of another drawing: this one stays as it is.";
            return post.send(move |n| answers(n, page, id, Err(why.into())));
        }
        if !only.is_empty() {
            // One that is gone holds nobody.
            let there = |all: &Doc| only.iter().copied().filter(|it| frames::of(all, *it).is_some()).collect();
            let known = stands(doc, nova, page).map(|it| there(it.editor().doc()));
            only = match known.map_or_else(|| now(doc, nova, page).map(|it| there(&Doc::new(it))), Ok) {
                Ok(there) => there,
                Err(_) => only,
            };
        }
        stays(&mut steps, &only);
        let saves = match saves(nova, page, &steps) {
            Ok(it) if !it.is_empty() && propose => Err("Save a set once the person took what is on it.".into()),
            it => it,
        };
        let saves = match saves {
            Ok(it) => it,
            Err(why) => return post.send(move |n| answers(n, page, id, Err(why))),
        };
        let done = if propose && !again {
            proposes(doc, nova, page, &steps, &only).map(|(name, done)| {
                let it = Proposal { id, by, steps, name };
                post.send(move |n| {
                    sketch::changes(n, |all| {
                        all.forgets((page, by));
                        all.all.insert(page, it);
                    });
                });
                done
            })
        } else {
            draws_only(doc, nova, page, &steps, &only)
        };
        let Done { drew, names, wrote, all } = match done {
            Ok(it) => it,
            Err(why) => return post.send(move |n| answers(n, page, id, Err(why))),
        };
        if let Some(it) = drew.clone().filter(|it| !propose && it.did != Drawn::Shown) {
            // It can be undone, and its agent hears of that.
            let is = all.clone();
            sketch::will_say(nova);
            post.send(move |n| sketch::drew(n, (page, by), &it, wrote, &is));
        }
        let mut drawn = asks.drawn.borrow_mut();
        drawn.extend([id]);
        // It may be asked for once more.
        drawn.extend(before.filter(|_| again));
        let over = drawn.len().saturating_sub(KNOWN);
        drawn.drain(..over);
        drop(drawn);
        let mut tells = Tells { all: all.clone(), room: room(doc, page), more: String::new(), after: "" };
        let text = &mut tells.more;
        if again {
            *text += "\nThese steps were done already, and are not done twice. This is what is there now.";
        }
        let looks = !(look.is_null() || look == false);
        // Who looks at it, or keeps a part, goes through the one that stands there if there is one.
        let pane = stands(doc, nova, page).filter(|_| !propose);
        let pane = pane.as_ref().map(CanvasView::editor);
        let own = (pane.is_none() && (looks || !saves.is_empty())).then(|| Doc::new((*all).clone()));
        let is = pane.as_ref().map(|it| it.doc()).or(own.as_ref());
        for (what, to) in saves {
            let Some(all) = is else { break };
            *text += &match saved(doc, all, &names, &what, &to) {
                Ok(name) => format!("\n{name:?} is a set now, in {}.", nova_model::plugs::sets::THEIRS),
                Err(why) => format!("\nNo set came of it: {why}"),
            };
        }
        *text += match (propose, stands_over) {
            (true, _) => "\nThis is how it would be. It stands there as a sketch, and the person takes or leaves it.",
            (_, true) => {
                "\nA change that was proposed still stands over it as a sketch. It is not in what you read here."
            }
            _ => "",
        };
        let part = match (&look, is) {
            (Value::String(_) | Value::Array(_), Some(all)) => find(all, &names, &look).map(Some),
            _ => Ok(None),
        };
        let part = part.unwrap_or_else(|why| {
            *text += &format!("\n{why} So this is a picture of all.");
            None
        });
        let part =
            part.zip(is).and_then(|(ids, all)| around(&ids.iter().map(|it| all.bounds(*it)).collect::<Vec<_>>()));
        let picture = is.filter(|_| looks).and_then(|all| picture(doc, all, part));
        drop(pane);
        if let Some((_, scale)) = &picture
            && *scale < READS
        {
            *text += "\nThe picture is small. Name a frame or shapes in \"look\" to see them large.";
        }
        let picture = picture.map(|it| it.0);
        let its = arrives(doc, nova, page);
        let Some(picture) = picture else {
            return arrived(its, post, tells, move |n, text| answers(n, page, id, Ok((text, vec![], drew))));
        };
        asks.looks.borrow_mut().insert(id, (tells, drew));
        // Only a window that is painted can make one, and a hidden one may not be for hours.
        let late = its.clone();
        after(nova, LOOKS, move |n| {
            let left = n.see::<Asks>().looks.borrow_mut().remove(&id);
            if let Some((mut tells, drew)) = left {
                tells.after = "\nIt is done. Only the picture did not come: nobody sees the window now.";
                arrived(late, n.post(), tells, move |n, text| answers(n, page, id, Ok((text, vec![], drew))));
            }
        });
        let (body, size) = (doc.body(), picture.size);
        doc.picture_for(body, picture, move |_, pixels| {
            let png = export::png(size, pixels).ok();
            let png = png.map(|it| base64::engine::general_purpose::STANDARD.encode(it));
            post.send(move |n| {
                let left = n.see::<Asks>().looks.borrow_mut().remove(&id);
                if let Some((tells, drew)) = left {
                    let pictures = png.into_iter().collect();
                    arrived(its, n.post(), tells, move |n, text| answers(n, page, id, Ok((text, pictures, drew))));
                }
            });
        });
    });
}

/// What is to become a set, and where each will lie. Nothing is drawn yet, so a name that is taken stops all of it.
fn saves(nova: &Nova, page: ThingId, steps: &[Step]) -> Result<Vec<(Value, PathBuf)>, String> {
    let its = steps.iter().filter_map(|it| Some((it.get("save")?, it.get("words").and_then(Value::as_str))));
    its.map(|(what, words)| Ok((what.clone(), sets::place(nova, page, words.unwrap_or_default())?))).collect()
}

fn saved(doc: &mut Document, all: &Doc, names: &Names, what: &Value, to: &Path) -> Result<String, String> {
    let ids = with_theirs_on(all, find(all, names, what)?);
    sets::keeps(to, &sets::cut(&mut Letters(doc), &all.snapshot(), &ids)?)?;
    Ok(nova_model::plugs::called(&to.to_string_lossy()).to_owned())
}

/// Nothing for one that was written at once.
fn arrives(doc: &Document, nova: &Nova, page: ThingId) -> Option<Arrives> {
    let hand = by_name(doc, page).and_then(|it| hand_of(doc, &it));
    let its = hand.and_then(|it| it.keeps.borrow().as_ref().map(Keeps::arrives));
    its.or_else(|| nova.see::<Away>().0.borrow().get(&page).map(|it| it.1.arrives()))
}

/// Whoever hears that it is done finds it in the file, or hears why not. The window does not wait for the disk meanwhile.
fn arrived(its: Option<Arrives>, post: Post, tells: Tells, does: impl FnOnce(&mut Nova, String) + Send + 'static) {
    std::thread::spawn(move || {
        let text = tells.says();
        let not = its.and_then(|it| it.waits()).map_or_else(String::new, |why| {
            format!("\nIt is on the canvas, but could not be saved to its file yet: {why}.")
        });
        post.send(move |n| does(n, text + &not));
    });
}

/// The clock of the window stands still while nobody sees it.
fn after(nova: &Nova, wait: Duration, does: impl FnOnce(&mut Nova) + Send + 'static) {
    let post = nova.post();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        post.send(does);
    });
}

/// What its agent reads when it is done. All of the drawing is put into words, so no picture waits for that.
struct Tells {
    all: Arc<Snapshot>,
    room: Option<DVec2>,
    more: String,
    after: &'static str,
}

impl Tells {
    fn says(self) -> String {
        let all = Doc::new(Arc::unwrap_or_clone(self.all));
        let words = says(&export::file(&all)).unwrap_or_default();
        words + &self.more + &tiny(self.room, &all).unwrap_or_default() + self.after
    }
}

/// How large the pane is that shows it.
pub(super) fn room(doc: &Document, page: ThingId) -> Option<DVec2> {
    let size = by_name(doc, page).map(|it| doc.box_size(it.surface()));
    size.map(|it| DVec2::new(it.w.into(), it.h.into())).filter(|it| it.min_element() > 200.0)
}

/// What to do when most words on it are too small to read at the size where all of it is in sight.
pub(super) fn tiny(room: Option<DVec2>, all: &Doc) -> Option<String> {
    let sizes = all.paint_order().iter().filter_map(|id| {
        let it = all.shape(*id)?;
        it.kind.text().filter(|it| !it.trim().is_empty())?;
        Some(f64::from(Inspect::of(it).size?))
    });
    let mut sizes: Vec<_> = sizes.collect();
    sizes.sort_by(f64::total_cmp);
    let zoom = super::in_sight(&all.content()?, room.unwrap_or(ROOM)).zoom;
    let most = sizes.get(sizes.len() / 2)? * zoom;
    (most < LEAST).then(|| {
        format!(
            "\nToo small to read: where all of it is in sight, at {:.0} %, most words are {most:.0} points high. Say \
             \"letters\": {:.0} with shapes that are larger to match, or make it denser: fewer in a row, less room between.",
            zoom * 100.0,
            (GOOD / zoom / 2.0).ceil() * 2.0
        )
    })
}

fn answers(nova: &mut Nova, page: ThingId, id: Uuid, it: Result<(String, Vec<String>, Option<Drew>), String>) {
    let ok = it.is_ok();
    let (text, pictures, drew) = it.unwrap_or_else(|why| (why, vec![], None));
    nova.ask(page, Up::Paged { id, answer: PageAnswer { ok, text, pictures, drew, ..Default::default() } });
}

/// All of it, or a part with what is around it, and how large it is.
fn picture(doc: &mut Document, all: &Doc, part: Option<DRect>) -> Option<(stencil_ui::picture::Picture, f64)> {
    let mut options = export::Options::default();
    let air = options.padding;
    options.frame = part.map(|it| DRect { x: it.x - air, y: it.y - air, w: it.w + 2.0 * air, h: it.h + 2.0 * air });
    let size = part.or_else(|| all.content())?;
    let long = size.w.max(size.h) + 2.0 * air + 2.0;
    let scale = (PICTURE / long).min(2.0);
    Some((export::picture(all, None, true, &options, &mut doc.fonts, scale as f32).ok()?, scale))
}

/// These steps on a drawing that nobody sees, and what is on it then.
pub fn on(doc: &mut Document, was: &Snapshot, steps: &[Step], only: &[Id]) -> Result<(Made, Snapshot), String> {
    let mut it = Editor::new(was.clone(), luck());
    let made = does(&mut it, &mut Letters(doc), steps, only)?;
    Ok((made, it.doc().snapshot()))
}

/// What steps came to.
pub struct Done {
    drew: Option<Drew>,
    names: Names,
    pub wrote: Touches,
    /// All that is on it afterwards.
    pub all: Arc<Snapshot>,
}

/// The pane that has it. One that came a moment ago may not have read its file, and knows nothing of what is in there.
fn stands(doc: &Document, nova: &Nova, page: ThingId) -> Option<CanvasView> {
    let view = by_name(doc, page)?;
    let has = || files::path(nova, page).is_some_and(|it| it.metadata().is_ok_and(|it| it.len() > 0));
    (hand_of(doc, &view).is_none_or(|it| it.read.get()) || !has()).then_some(view)
}

/// What is on it, wherever it is.
pub fn now(doc: &Document, nova: &Nova, page: ThingId) -> Result<Snapshot, String> {
    if let Some(view) = stands(doc, nova, page) {
        let all = view.editor().doc().snapshot();
        super::goes_through(all.shapes.len());
        return Ok(all);
    }
    if let Some((editor, _)) = nova.see::<Away>().0.borrow().get(&page) {
        return Ok(editor.doc().snapshot());
    }
    let path = files::path(nova, page).filter(|_| nova.desk.is_here(page));
    let path = path.ok_or("This drawing is not on the computer of this window.")?;
    let bytes = nova_model::plugs::read(&path).map_err(|why| files::read::gone(&why))?;
    Ok(*read(&bytes)?.downcast::<Snapshot>().map_err(|_| "This is no drawing.")?)
}

/// What it comes to, and nothing is drawn.
fn proposes(
    doc: &mut Document,
    nova: &Nova,
    page: ThingId,
    steps: &[Step],
    only: &[Id],
) -> Result<(String, Done), String> {
    let was = now(doc, nova, page)?;
    let (made, all) = on(doc, &was, steps, only)?;
    let is = Doc::new(all.clone());
    let drew = made.tells(&is).filter(|it| it.did != Drawn::Shown);
    let drew = Drew { did: Drawn::Proposed, ..drew.ok_or("A proposal has to change something.")? };
    Ok((drew.name.clone(), Done { drew: Some(drew), names: made.names, wrote: vec![], all: Arc::new(all) }))
}

pub(super) fn draws(doc: &mut Document, nova: &Nova, page: ThingId, steps: &[Step]) -> Result<Done, String> {
    draws_only(doc, nova, page, steps, &[])
}

/// The same, and nothing beside these frames is different then.
fn draws_only(doc: &mut Document, nova: &Nova, page: ThingId, steps: &[Step], only: &[Id]) -> Result<Done, String> {
    if let Some(view) = stands(doc, nova, page) {
        let made = view.edit(doc, |it, m| does(it, m, steps, only))?;
        // Without pictures no pane looks whether it is time for the disk, and this one may have been the last.
        let drew = !(made.added.is_empty() && made.changed.is_empty() && made.removed.is_empty());
        // One copy for its file and for the words that its agent reads.
        let hand = hand_of(doc, &view);
        let whole = hand.as_ref().map_or_else(|| Arc::new(view.editor().doc().snapshot()), |it| it.all(&view));
        if let Some(hand) = hand.filter(|_| drew) {
            // The kit says only later that something is different.
            hand.drew(doc.now);
            hand.gives_these(&view, whole.clone());
        }
        let editor = view.editor();
        let all = editor.doc();
        let new = made.there(all).map(|it| all.bounds(it)).collect::<Vec<_>>();
        if !new.is_empty() {
            let points = made.added.is_empty() && made.changed.is_empty();
            let visits = nova.see::<Visits>();
            let mut visits = visits.0.borrow_mut();
            let its = visits.entry(page).or_default();
            its.0.extend(new);
            its.1 = points;
            doc.mark_paint(view.root());
        }
        return Ok(Done { drew: made.tells(all), names: made.names, wrote: made.wrote, all: whole });
    }
    if let Some((editor, keeps)) = nova.see::<Away>().0.borrow_mut().get_mut(&page) {
        let made = does(editor, &mut Letters(doc), steps, only)?;
        files::path(nova, page).map(|it| keeps.lies(it));
        let all = Arc::new(editor.doc().snapshot());
        keeps.gives(all.clone());
        return Ok(Done { drew: made.tells(editor.doc()), names: made.names, wrote: made.wrote, all });
    }
    let path = files::path(nova, page).filter(|_| nova.desk.is_here(page));
    let path = path.ok_or("This drawing is not on the computer of this window.")?;
    let way = nova.see::<Way>();
    // Its tab may have gone a moment ago.
    way.arrives();
    let bytes = nova_model::plugs::read(&path).map_err(|why| files::read::gone(&why))?;
    let was = *read(&bytes)?.downcast::<Snapshot>().map_err(|_| "This is no drawing.")?;
    let mut editor = Editor::new(was.clone(), luck());
    let made = does(&mut editor, &mut Letters(doc), steps, only)?;
    let all = Arc::new(editor.doc().snapshot());
    if !steps.is_empty() {
        // The next call may come at once, and it reads the file.
        keeps::once(path, way, (crate::plugs::sum(&bytes), was), &all)?;
        // Its pane may have come with it, and read an empty one.
        nova.post().send(move |n| files::wrote(n, page));
    }
    Ok(Done { drew: made.tells(editor.doc()), names: made.names, wrote: made.wrote, all })
}

/// What the steps came to.
#[derive(Default)]
pub struct Made {
    added: Vec<Id>,
    changed: Vec<Id>,
    /// It only points at these.
    shown: Vec<Id>,
    names: Names,
    /// Their kinds and words: they are gone.
    removed: Vec<(String, String)>,
    /// Each shape that is different, also an arrow that followed.
    wrote: Touches,
}

impl Made {
    fn there<'a>(&'a self, all: &'a Doc) -> impl Iterator<Item = Id> + 'a {
        self.added.iter().chain(&self.changed).chain(&self.shown).copied().filter(|it| all.shape(*it).is_some())
    }

    /// For the line in the talk. What came counts more than what was moved for it.
    fn tells(&self, all: &Doc) -> Option<Drew> {
        let names = |ids: &[Id]| {
            let mut ids: Vec<_> = ids.iter().filter(|it| all.shape(**it).is_some()).copied().collect();
            let mut seen = std::collections::HashSet::new();
            ids.retain(|it| seen.insert(*it));
            ids.iter().filter_map(|it| called(all, *it)).collect::<Vec<_>>()
        };
        let (added, changed) = (names(&self.added), names(&self.changed));
        let (did, told) = match (added.is_empty(), changed.is_empty()) {
            (false, _) => (Drawn::Added, added),
            (_, false) => (Drawn::Changed, changed),
            _ if !self.removed.is_empty() => (Drawn::Removed, self.removed.clone()),
            _ if self.shown.is_empty() => return None,
            _ => (Drawn::Shown, names(&self.shown)),
        };
        let told: Vec<_> = told.iter().map(|it| (it.0.as_str(), it.1.as_str())).collect();
        let shapes = self.there(all).take(LIT).map(|it| it.to_string()).collect();
        Some(Drew { did, name: drew(&told), shapes })
    }
}

/// What a shape is, and the words on it.
pub fn called(all: &Doc, id: Id) -> Option<(String, String)> {
    if let Some(it) = frames::of(all, id) {
        return Some(("frame".into(), frames::called(all, &it)));
    }
    let kind = &all.shape(id)?.kind;
    let is = serde_json::to_value(kind).ok()?;
    let is = is["props"]["form"].as_str().or(is["type"].as_str()).unwrap_or("shape").to_owned();
    let is = FORMS.iter().find(|it| it.1 == is).map_or(is, |it| it.0.to_owned());
    Some((is, kind.text().unwrap_or_default().to_owned()))
}

/// How large words are where no pane shows them.
struct Letters<'a>(&'a mut Document);

impl Measure for Letters<'_> {
    fn measure(&mut self, text: &str, style: &TextStyle, look: Look, width: Option<f64>) -> DVec2 {
        let it = stencil_canvas::text::layout(&mut self.0.fonts, text, style, look, width);
        DVec2::new(it.width, it.height)
    }
}

/// What is added without a place goes on the frame that the person points at.
fn stays(steps: &mut [Step], only: &[Id]) {
    let [one] = only else { return };
    for step in steps {
        let placed = ["in", "at"].iter().any(|it| step.contains_key(*it));
        let kind = step.get("add").and_then(Value::as_str);
        if !placed && kind.is_some_and(|it| !["frame", "arrow", "line"].contains(&it)) {
            step.insert("in".into(), one.to_string().into());
        }
    }
}

/// These frames and all that lies on them.
pub fn reach(doc: &Doc, only: &[Id]) -> HashSet<Id> {
    only.iter().flat_map(|it| frames::on(doc, *it).into_iter().chain([*it])).collect()
}

/// Whether this step stayed where the person points. `was`: all that was there, and what of it was in reach.
fn stayed(doc: &Doc, only: &[Id], was: &(HashSet<Id>, HashSet<Id>), new: &[Id], changed: &[Id]) -> Result<(), String> {
    let root = |id: &Id| std::iter::successors(Some(*id), |it| doc.parent(*it)).last().unwrap_or(*id);
    let (now, there) = (reach(doc, only), doc.children(None).iter().copied().collect::<HashSet<_>>());
    let gone = was.0.iter().filter(|it| !there.contains(it) && !only.contains(it));
    let left = new.iter().chain(changed).map(root).filter(|it| there.contains(it)).any(|it| !now.contains(&it));
    let theirs = changed.iter().map(root).filter(|it| was.0.contains(it)).chain(gone.copied());
    let names: Vec<_> = only
        .iter()
        .filter_map(|it| frames::of(doc, *it))
        .map(|it| format!("\"{}\"", frames::called(doc, &it)))
        .collect();
    let names = names.join(" and ");
    if left || theirs.into_iter().any(|it| !was.1.contains(&it)) {
        return Err(format!(
            "The person points at the frame {names}: what lies outside of it stays as it is. Work on it, with \"in\" for \
             what you add."
        ));
    }
    // One that gets larger would take in what lies beside it.
    let new: HashSet<_> = new.iter().map(root).collect();
    if now.iter().any(|it| was.0.contains(it) && !was.1.contains(it) && !new.contains(it)) {
        return Err(format!(
            "The frame {names} would then cover what lies beside it. Put less on it, or closer together."
        ));
    }
    Ok(())
}

/// All of them, or none.
fn does(it: &mut Editor, m: &mut dyn Measure, steps: &[Step], only: &[Id]) -> Result<Made, String> {
    if steps.is_empty() {
        return Ok(Made::default());
    }
    let chosen = it.selection().to_vec();
    // What the person has begun ends here, as a step of its own.
    drop(it.batch(&mut *m));
    let was = it.doc().revision();
    let mut made = all_of(it, m, steps, only);
    if let Ok(made) = &mut made
        && it.doc().revision() != was
    {
        made.wrote = sketch::touches(it);
    }
    // The kit chooses what a set brought.
    if steps.iter().any(is_set) {
        it.select(&chosen);
    }
    made
}

fn is_set(step: &Step) -> bool {
    step.get("add").is_some_and(|it| it == "set")
}

fn all_of(it: &mut Editor, m: &mut dyn Measure, steps: &[Step], only: &[Id]) -> Result<Made, String> {
    // What the person chose stays chosen, and what they draw next looks as before.
    let mut names = Names::new();
    let mut all = it.batch(&mut *m);
    let mut made = Made::default();
    for (at, step) in steps.iter().enumerate() {
        let was = (!only.is_empty()).then(|| {
            let doc = all.editor().doc();
            (doc.children(None).iter().copied().collect(), reach(doc, only))
        });
        let (new, changed) = (made.added.len(), made.changed.len());
        let mut done = if is_set(step) {
            match set(&all, &names, step) {
                Ok((shapes, at, into)) => {
                    // The step stays open for the kit.
                    std::mem::forget(all);
                    let new;
                    (all, new) = sets::puts(&mut *it, &mut *m, &shapes, at);
                    stands_there(&mut all, &mut names, &mut made, step, &new, into)
                }
                Err(why) => Err(why),
            }
        } else {
            one(&mut all, &mut names, &mut made, step)
        };
        if let Some(was) = was.filter(|_| done.is_ok()) {
            done = stayed(all.editor().doc(), only, &was, &made.added[new..], &made.changed[changed..]);
        }
        if let Err(why) = done {
            all.abandon();
            return Err(format!("Nothing was drawn. Step {}: {why}", at + 1));
        }
    }
    made.names = names;
    Ok(made)
}

fn one(all: &mut Batch, names: &mut Names, made: &mut Made, step: &Step) -> Result<(), String> {
    let known = |keys: &[&str]| match step.keys().find(|it| !keys.contains(&it.as_str())) {
        Some(other) => Err(format!("There is no {other:?} here. There is {}.", keys.join(", "))),
        None => Ok(()),
    };
    let bad = |why: ScriptError| why.to_string();
    let words = step.get("words").map(|it| it.as_str().map_or_else(|| it.to_string(), str::to_owned));
    let at = place(step, "at")?;
    let size = place(step, "size")?;
    if size.is_some_and(|it| it.min_element() <= 0.0) {
        return Err("size is wide, high, both above 0.".into());
    }
    let into = match step.get("in").map(|it| find(all.editor().doc(), names, it)).transpose()?.as_deref() {
        None => None,
        Some([id]) => Some(frames::of(all.editor().doc(), *id).ok_or("in is the name of a frame.")?),
        Some(_) => return Err("in is one frame.".into()),
    };
    if let Some(ids) = step.get("show") {
        known(&["show"])?;
        made.shown.extend(find(all.editor().doc(), names, ids)?);
        return Ok(());
    }
    if let Some(ids) = step.get("save") {
        known(&["save", "words"])?;
        made.shown.extend(find(all.editor().doc(), names, ids)?);
        return Ok(());
    }
    if let Some(ids) = step.get("remove") {
        known(&["remove"])?;
        let ids = with_theirs(all, find(all.editor().doc(), names, ids)?);
        made.removed.extend(ids.iter().filter_map(|it| called(all.editor().doc(), *it)));
        return all.delete(&ids).map(drop).map_err(bad);
    }
    if let Some(ids) = step.get("change") {
        known(&["change", "in", "at", "size", "words", "letters", "color", "fill"])?;
        let ids = find(all.editor().doc(), names, ids)?;
        for id in &ids {
            if let Some(it) = frames::of(all.editor().doc(), *id) {
                changes(all, &it, step, at, size, words.as_deref())?;
                continue;
            }
            let is = all.editor().doc().bounds(*id);
            let wide = size.unwrap_or(DVec2::new(is.w, is.h));
            let at = match &into {
                Some(it) => Some(on_it(all, it, at, wide)?),
                None => at,
            };
            if at.is_some() || size.is_some() {
                let (at, size) = (at.unwrap_or(DVec2::new(is.x, is.y)), size.unwrap_or(DVec2::new(is.w, is.h)));
                all.reframe(&[*id], DRect { x: at.x, y: at.y, w: size.x, h: size.y }).map_err(bad)?;
            }
            if let Some(words) = &words {
                all.retext(*id, words).map_err(bad)?;
            }
            if let Some(it) = &into {
                let is = all.editor().doc().bounds(*id);
                frames::grows(all, it.id, &is).map_err(bad)?;
            }
        }
        looks(all, &ids, step)?;
        made.changed.extend(ids);
        return Ok(());
    }
    let Some(kind) = step.get("add").and_then(Value::as_str) else {
        return Err("It begins with add, change, remove, show or save.".into());
    };
    let make = match kind {
        "arrow" | "line" => {
            known(&["add", "id", "from", "to", "words", "letters", "color"])?;
            let mut end = |key: &str| match step.get(key) {
                Some(it) if it.is_array() => Ok(End::Point(place(step, key)?.unwrap_or_default())),
                Some(it) => find(all.editor().doc(), names, it)?
                    .first()
                    .map(|it| End::Shape(edge(all, *it)))
                    .ok_or_else(|| "from what?".into()),
                None => Err(format!("{kind} needs from and to.")),
            };
            let (from, to) = (end("from")?, end("to")?);
            match (kind, from, to) {
                ("arrow", from, to) => Make::Arrow { from, to, label: words.unwrap_or_default() },
                (_, End::Point(from), End::Point(to)) => Make::Line { from, to },
                _ => return Err("A line goes from [x, y] to [x, y]. An arrow can stay at shapes.".into()),
            }
        }
        "frame" => {
            known(&["add", "id", "at", "size", "words"])?;
            let at = at.ok_or("frame needs at.")?;
            let size = size.unwrap_or(FRAME);
            let name = words.filter(|it| !it.trim().is_empty()).ok_or("frame needs words: its name.")?;
            if !called_so(all.editor().doc(), &name).is_empty() {
                return Err(format!("There is a frame {name:?} already. Draw into it with \"in\"."));
            }
            let id = frames::adds(all, DRect { x: at.x, y: at.y, w: size.x, h: size.y }, &name).map_err(bad)?;
            if let Some(own) = step.get("id").and_then(Value::as_str) {
                names.insert(own.to_owned(), id);
            }
            made.added.push(id);
            return Ok(());
        }
        "text" => {
            known(&["add", "id", "in", "at", "size", "words", "letters", "color"])?;
            let at = match &into {
                Some(it) => on_it(all, it, at, size.unwrap_or(DVec2::new(SIZE.x, 30.0)))?,
                None => at.ok_or("text needs at, or in and a frame.")?,
            };
            Make::Text { at, text: words.unwrap_or_default(), width: size.map(|it| it.x) }
        }
        kind => {
            known(&["add", "id", "in", "at", "size", "words", "letters", "color", "fill"])?;
            let form = FORMS.iter().find(|it| it.0 == kind).and_then(|it| form(it.1));
            let form = form.ok_or_else(|| format!("There is no {kind:?} to add."))?;
            let size = size.unwrap_or(if form == Form::Note { NOTE } else { SIZE });
            let at = match &into {
                Some(it) => on_it(all, it, at, size)?,
                None => at.ok_or_else(|| format!("{kind} needs at, or in and a frame."))?,
            };
            let rect = DRect { x: at.x, y: at.y, w: size.x, h: size.y };
            Make::Geo { form, rect, label: words.unwrap_or_default() }
        }
    };
    let id = all.add(make, &[]).map_err(bad)?;
    // Not in what the person drew with last.
    let kind = all.editor().doc().shape(id).map(|it| it.kind.clone());
    if !matches!(kind, Some(stencil_canvas::model::Kind::Geo(it)) if it.form == Form::Note) {
        for edit in colors::edits(Color::default(), Ground::None) {
            all.restyle(&[id], edit).map_err(bad)?;
        }
        all.restyle(&[id], StyleEdit::Width(2.0)).map_err(bad)?;
    }
    looks(all, &[id], step)?;
    if let Some(it) = &into {
        let is = all.editor().doc().bounds(id);
        frames::grows(all, it.id, &is).map_err(bad)?;
    }
    if let Some(name) = step.get("id").and_then(Value::as_str) {
        names.insert(name.to_owned(), id);
    }
    made.added.push(id);
    Ok(())
}

/// A set that is to be added: what is in it, where it goes, and on which frame.
fn set(all: &Batch, names: &Names, step: &Step) -> Result<(Snapshot, DVec2, Option<Id>), String> {
    const KNOWN: [&str; 7] = ["add", "set", "id", "in", "at", "words", FILE];
    if let Some(other) = step.keys().find(|it| !KNOWN.contains(&it.as_str())) {
        return Err(format!("There is no {other:?} here. There is {}.", KNOWN[..6].join(", ")));
    }
    let file = step.get(FILE).and_then(Value::as_str).ok_or("set is the name of one.")?;
    let set = sets::opens(file.as_bytes())?;
    let (doc, at) = (all.editor().doc(), place(step, "at")?);
    let Some(into) = step.get("in") else {
        return Ok((set, at.unwrap_or_else(|| sets::beside(doc)), None));
    };
    let [id] = find(doc, names, into)?[..] else { return Err("in is one frame.".into()) };
    let frame = frames::of(doc, id).ok_or("in is the name of a frame.")?;
    let at = on_it(all, &frame, at, sets::size(&set))?;
    Ok((set, at, Some(id)))
}

/// What came with it is new, and its frame has the name that the step gives it.
fn stands_there(
    all: &mut Batch,
    names: &mut Names,
    made: &mut Made,
    step: &Step,
    new: &[Id],
    into: Option<Id>,
) -> Result<(), String> {
    let bad = |why: ScriptError| why.to_string();
    let frame = sets::one(all.editor().doc(), new);
    if let Some(words) = step.get("words").and_then(Value::as_str).filter(|it| !it.trim().is_empty()) {
        let frame = frame.and_then(|it| frames::of(all.editor().doc(), it)?.name);
        let name = frame.ok_or("This set is not one frame, so words has nothing to name.")?;
        if !called_so(all.editor().doc(), words).is_empty() {
            return Err(format!("There is a frame {words:?} already. Give this one another name."));
        }
        all.retext(name, words).map_err(bad)?;
    }
    if let Some(name) = step.get("id").and_then(Value::as_str) {
        let first = frame.or(if let [one] = new { Some(*one) } else { None });
        names.insert(name.to_owned(), first.ok_or("This set is several things. Leave out id.")?);
    }
    if let Some(into) = into {
        for id in new {
            let is = all.editor().doc().bounds(*id);
            frames::grows(all, into, &is).map_err(bad)?;
        }
    }
    // What tells of it names the frame, and not each thing on it.
    let mut new = new.to_vec();
    new.sort_by_key(|it| Some(*it) != frame);
    made.added.extend(new);
    Ok(())
}

/// Where a frame is, its place is counted from there, and without one it goes where there is room.
fn on_it(all: &Batch, frame: &Frame, at: Option<DVec2>, size: DVec2) -> Result<DVec2, String> {
    let doc = all.editor().doc();
    // It may have grown since.
    let is = frames::of(doc, frame.id).ok_or("This frame is gone.")?;
    match at {
        Some(at) if at.min_element() < 0.0 => Err("With in, at is counted from the corner of the frame.".into()),
        Some(at) => Ok(DVec2::new(is.lies.x, is.lies.y) + at),
        None => Ok(frames::room(doc, &is, size)),
    }
}

/// A frame moves with what lies on it. Its size is its own.
fn changes(
    all: &mut Batch,
    it: &Frame,
    step: &Step,
    at: Option<DVec2>,
    size: Option<DVec2>,
    words: Option<&str>,
) -> Result<(), String> {
    let bad = |why: ScriptError| why.to_string();
    if step.contains_key("in") || step.contains_key("fill") {
        return Err("A frame has only at, size, words and color.".into());
    }
    if let Some(at) = at {
        let ids = with_theirs(all, vec![it.id]);
        all.translate(&ids, at - DVec2::new(it.lies.x, it.lies.y)).map_err(bad)?;
    }
    if let (Some(size), Some(is)) = (size, frames::of(all.editor().doc(), it.id)) {
        all.reframe(&[is.edge], DRect { w: size.x, h: size.y, ..is.lies }).map_err(bad)?;
    }
    if let (Some(words), Some(name)) = (words, it.name) {
        all.retext(name, words).map_err(bad)?;
    }
    Ok(())
}

fn with_theirs(all: &Batch, ids: Vec<Id>) -> Vec<Id> {
    with_theirs_on(all.editor().doc(), ids)
}

fn with_theirs_on(doc: &Doc, ids: Vec<Id>) -> Vec<Id> {
    let theirs: Vec<_> =
        ids.iter().filter(|it| frames::of(doc, **it).is_some()).flat_map(|it| frames::on(doc, *it)).collect();
    let mut seen = std::collections::HashSet::new();
    ids.into_iter().chain(theirs).filter(|it| seen.insert(*it)).collect()
}

/// An arrow holds on to the line of a frame.
fn edge(all: &Batch, id: Id) -> Id {
    frames::of(all.editor().doc(), id).map_or(id, |it| it.edge)
}

fn called_so(doc: &Doc, name: &str) -> Vec<Id> {
    let same = |it: &str| it.trim().to_lowercase() == name.trim().to_lowercase();
    frames::all(doc).iter().filter(|it| same(&frames::called(doc, it))).map(|it| it.id).collect()
}

fn form(name: &str) -> Option<Form> {
    serde_json::from_value(name.into()).ok()
}

fn looks(all: &mut Batch, ids: &[Id], step: &Step) -> Result<(), String> {
    let color = match step.get("color").and_then(Value::as_str) {
        None => None,
        Some(name) => {
            let at = COLORS.iter().position(|it| *it == name).and_then(|it| Swatch::new(it as u8));
            let color = at.map(Color::Swatch).or_else(|| name.parse().ok().filter(|_| name.starts_with('#')));
            Some(color.ok_or_else(|| format!("There is no colour {name:?}."))?)
        }
    };
    let ground = match step.get("fill").and_then(Value::as_str) {
        None => None,
        Some("thin") => Some(Ground::Thin),
        Some("solid") => Some(Ground::Solid),
        Some("none") => Some(Ground::None),
        Some(_) => return Err("fill is thin, solid or none.".into()),
    };
    if let Some(it) = step.get("letters") {
        let high = it.as_f64().filter(|it| (4.0..=400.0).contains(it)).ok_or("letters is how high they are: 28.")?;
        all.restyle(ids, StyleEdit::FontSize(high as f32)).map_err(|why| why.to_string())?;
    }
    if color.is_none() && ground.is_none() {
        return Ok(());
    }
    for id in ids {
        let Some(it) = all.editor().doc().shape(*id) else { continue };
        let is = Inspect::of(it);
        let color = color.or(colors::shown(&is).1).unwrap_or_default();
        for edit in colors::edits(color, ground.unwrap_or(colors::of(&it.kind))) {
            all.restyle(&[*id], edit).map_err(|why| why.to_string())?;
        }
    }
    Ok(())
}

fn place(step: &Step, key: &str) -> Result<Option<DVec2>, String> {
    let Some(it) = step.get(key) else { return Ok(None) };
    let numbers: Option<Vec<_>> = it.as_array().map(|it| it.iter().filter_map(Value::as_f64).collect());
    match numbers.as_deref() {
        Some([x, y]) if x.abs() < 1e6 && y.abs() < 1e6 => Ok(Some(DVec2::new(*x, *y))),
        _ => Err(format!("{key} is two numbers: [0, 0].")),
    }
}

/// Its own words for what it just made, the name of a frame, or the beginning of an id.
fn find(doc: &Doc, names: &Names, what: &Value) -> Result<Vec<Id>, String> {
    let one = |it: &Value| {
        let name = it.as_str().ok_or("Say its id.")?;
        if let Some(id) = names.get(name) {
            return Ok(*id);
        }
        match called_so(doc, name)[..] {
            [id] => return Ok(id),
            [] => {}
            _ => return Err(format!("Several frames are called {name:?}. Say the id.")),
        }
        // A frame is nothing that is painted, and an agent hears its id too.
        let is: Vec<_> = doc.paint_order().iter().copied().chain(frames::all(doc).iter().map(|it| it.id)).collect();
        let near: Vec<_> = is.iter().filter(|it| name.len() >= 4 && it.to_string().starts_with(name)).collect();
        match near[..] {
            [id] => Ok(*id),
            [] => Err(format!("There is no shape {name}.")),
            _ => Err(format!("Several begin with {name}: say {} letters.", {
                let all: Vec<_> = is.iter().map(ToString::to_string).collect();
                short(&all.iter().map(String::as_str).collect::<Vec<_>>())
            })),
        }
    };
    match what {
        Value::Array(all) => all.iter().map(one).collect(),
        it => one(it).map(|it| vec![it]),
    }
}
