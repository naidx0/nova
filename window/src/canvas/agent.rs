//! An agent draws. It says steps in words, and they are done where the person sees the drawing: all of them as one step back,
//! or none when one is wrong. Its hand goes to what it did. One in a tab behind, or in none, is drawn on just as well.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use nova_model::plugs::canvas::{COLORS, FORMS, drew, says, short};
use nova_model::tools::{Drawn, Drew};
use nova_model::{PageAnswer, PageAsk, PageWant, ThingId, Up};
use serde_json::{Map, Value};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Editor, End, Inspect, Make, Measure, StyleEdit};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Color, Form, Head, Id, Look, Snapshot, Swatch, TextStyle};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::Document;
use stencil_ui::text::FontSystem;
use uuid::Uuid;

use super::colors::{self, Ground};
use super::frames::Frame;
use super::keeps::{self, Arrives, Keeps, Way};
use super::replaced::Gone;
use super::settle::{self, Placed, bad};
use super::sketch::{Proposal, Proposals, Touches};
use super::{
    Away, Visits, around, asks, by_name, frames, hand_of, luck, names, read, reads, replaced, sets, sight, sketch,
};
use crate::files;
use crate::nova::{Nova, Post};

/// A picture for a model is never wider or higher.
const PICTURE: f64 = 1_568.0;
/// On a card, on a fine screen.
const SMALL: f64 = 640.0;
const CARD: f64 = 4.0 / 3.0;
/// Smaller than this, words on it can hardly be read.
const READS: f64 = 0.6;
/// So many of what was drawn are shown again by a press.
const LIT: usize = 200;
const FRAME: DVec2 = DVec2::new(800.0, 500.0);
/// Room for a text of which nobody says how wide it is.
const TEXT: DVec2 = DVec2::new(180.0, 30.0);
/// So long after its last picture a window can be found hidden, and so long a picture may take.
const HIDES: Duration = Duration::from_millis(1_100);
const LOOKS: Duration = Duration::from_secs(3);
/// So many that were drawn are known by their numbers.
const KNOWN: usize = 64;
/// In a step that adds a set, all of its file. The engine put it there.
const FILE: &str = "file";

pub type Step = Map<String, Value>;
/// What it calls the shapes that it makes.
/// What the steps of one ask call what they made, and what was there to be named before them.
#[derive(Default)]
struct Names {
    own: HashMap<String, Id>,
    there: RefCell<Option<Rc<There>>>,
}

/// Each step may name something, so it is gone through once and not for each of them.
#[derive(Clone)]
struct There {
    /// By the name in small letters.
    frames: HashMap<String, Vec<Id>>,
    /// All of them, by size.
    ids: Vec<Id>,
}

impl Names {
    fn there(&self, doc: &Doc) -> Rc<There> {
        let looks = || {
            super::goes_through(doc.paint_order().len());
            let (mut frames, mut ids) = (HashMap::<_, Vec<_>>::new(), doc.paint_order().to_vec());
            for it in frames::all(doc) {
                frames.entry(small(&frames::called(doc, &it))).or_default().push(it.id);
                // A frame is nothing that is painted, and an agent hears its id too.
                ids.push(it.id);
            }
            ids.sort_unstable();
            ids.dedup();
            Rc::new(There { frames, ids })
        };
        self.there.borrow_mut().get_or_insert_with(looks).clone()
    }

    /// This frame is new, and all else is as it was.
    fn frame(&self, name: &str, id: Id) {
        if let Some(it) = self.there.borrow_mut().as_mut().map(Rc::make_mut) {
            it.frames.entry(small(name)).or_default().push(id);
            let at = it.ids.partition_point(|it| *it < id);
            it.ids.insert(at, id);
        }
    }

    /// A step did more than to add something new, so other frames may be there now.
    fn forgets(&self) {
        self.there.take();
    }
}

impl There {
    /// Those whose id begins so.
    fn begin(&self, with: &str) -> &[Id] {
        let is_one = (4..=16).contains(&with.len()) && with.bytes().all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'));
        let end = |fill: char| format!("{with}{}", String::from(fill).repeat(16 - with.len())).parse::<Id>().ok();
        let Some((first, last)) = is_one.then(|| Some((end('0')?, end('f')?))).flatten() else { return &[] };
        &self.ids[self.ids.partition_point(|it| *it < first)..self.ids.partition_point(|it| *it <= last)]
    }
}

fn small(name: &str) -> String {
    name.trim().to_lowercase()
}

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
        PageWant::Look | PageWant::SignIn { .. } => (vec![], Value::Bool(true), false, None, None),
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
        // What the person drew goes only with their yes, so what this clears is looked at before it is done.
        let clears = steps.iter().any(|it| it.contains_key("replace") || it.contains_key("remove"));
        let tried =
            (propose && !again || clears).then(|| now(doc, nova, page).and_then(|was| on(doc, &was, &steps, &only)));
        let clears = matches!(&tried, Some(Ok((made, _))) if replaced::is_theirs(nova, page, &made.wrote));
        let theirs = if clears && !propose {
            "\nThe person drew or changed some of what you clear, so they are asked first."
        } else {
            ""
        };
        let propose = propose || clears;
        let saves = match saves(nova, page, &steps) {
            Ok(it) if !it.is_empty() && propose => Err("Save a set once the person took what is on it.".into()),
            it => it,
        };
        let saves = match saves {
            Ok(it) => it,
            Err(why) => return post.send(move |n| answers(n, page, id, Err(why))),
        };
        let done = match tried.filter(|_| propose) {
            Some(it) => it.and_then(proposes).map(|(name, done)| {
                let it = Proposal { id, by, steps, name };
                post.send(move |n| {
                    sketch::changes(n, |all| {
                        all.forgets((page, by));
                        all.all.insert(page, it);
                    });
                });
                done
            }),
            None => works(doc, nova, page, |it, m| does(it, m, &steps, &only)),
        };
        let Done { drew, names, wrote, moved, gone, all } = match done {
            Ok(it) => it,
            Err(why) => return post.send(move |n| answers(n, page, id, Err(why))),
        };
        let drew = drew.map(|it| Drew { went: gone.is_some().then_some(id), ..it });
        let new = reads::new(&wrote);
        if let Some(it) = drew.clone().filter(|it| !propose && it.did != Drawn::Shown) {
            // It can be undone, and its agent hears of that.
            let is = all.clone();
            sketch::will_say(nova);
            post.send(move |n| {
                replaced::drew(n, page, &wrote, &is);
                replaced::went(n, page, id, gone);
                sketch::drew(n, (page, by), &it, wrote, &is);
            });
        }
        let mut drawn = asks.drawn.borrow_mut();
        drawn.extend([id]);
        // It may be asked for once more.
        drawn.extend(before.filter(|_| again));
        let over = drawn.len().saturating_sub(KNOWN);
        drawn.drain(..over);
        drop(drawn);
        let own = if new.is_empty() { HashSet::new() } else { replaced::from_agents(nova, page) };
        let (all_, room) = (all.clone(), room(doc, page));
        let mut tells = Tells { all: all_, room, new, own, more: moved + theirs, after: "" };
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
    let ids = with_theirs(all, &Placed::default(), find(all, names, what)?);
    sets::keeps(to, &sets::cut(&mut Letters(&mut doc.fonts), &all.snapshot(), &ids)?)?;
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
    /// What this ask made anew, and all that agents made.
    new: reads::New,
    own: HashSet<Id>,
    more: String,
    after: &'static str,
}

impl Tells {
    fn says(self) -> String {
        let all = Doc::new(Arc::unwrap_or_clone(self.all));
        let words = says(&export::file(&all)).unwrap_or_default();
        words + &self.more + &reads::says(self.room, &all, &self.new, &self.own) + self.after
    }
}

/// How large the pane is that shows it.
fn room(doc: &Document, page: ThingId) -> Option<DVec2> {
    let size = by_name(doc, page).map(|it| doc.box_size(it.surface()));
    size.map(|it| DVec2::new(it.w.into(), it.h.into())).filter(|it| it.min_element() > 200.0)
}

fn answers(nova: &mut Nova, page: ThingId, id: Uuid, it: Result<(String, Vec<String>, Option<Drew>), String>) {
    let ok = it.is_ok();
    let (text, pictures, drew) = it.unwrap_or_else(|why| (why, vec![], None));
    nova.ask(page, Up::Paged { id, answer: PageAnswer { ok, text, pictures, drew, ..Default::default() } });
}

/// All of it, or a part with what is around it, and how large it is. Where words would be small, only names stand in it.
fn picture(doc: &mut Document, all: &Doc, part: Option<DRect>) -> Option<(stencil_ui::picture::Picture, f64)> {
    picture_for(doc, all, part, PICTURE)
}

/// For a card.
pub fn small_of(doc: &mut Document, it: &Snapshot) -> Option<stencil_ui::picture::Picture> {
    let all = Doc::new(it.clone());
    // As wide for its height as the card, so that nothing of it is cut.
    let it = all.content()?;
    let (w, h) = (it.w.max(it.h * CARD), it.h.max(it.w / CARD));
    let part = DRect { x: it.x - (w - it.w) / 2.0, y: it.y - (h - it.h) / 2.0, w, h };
    picture_for(doc, &all, Some(part), SMALL).map(|it| it.0)
}

fn picture_for(
    doc: &mut Document,
    all: &Doc,
    part: Option<DRect>,
    most: f64,
) -> Option<(stencil_ui::picture::Picture, f64)> {
    let mut options = export::Options::default();
    let air = options.padding;
    options.frame = part.map(|it| DRect { x: it.x - air, y: it.y - air, w: it.w + 2.0 * air, h: it.h + 2.0 * air });
    let size = part.or_else(|| all.content())?;
    let long = size.w.max(size.h) + 2.0 * air + 2.0;
    let scale = (most / long).min(2.0);
    let all = sight::whole(all, scale < READS, &mut Letters(&mut doc.fonts));
    Some((export::picture(&all, None, true, &options, &mut doc.fonts, scale as f32).ok()?, scale))
}

/// These steps on a drawing that nobody sees, and what is on it then.
pub fn on(doc: &mut Document, was: &Snapshot, steps: &[Step], only: &[Id]) -> Result<(Made, Snapshot), String> {
    let mut it = Editor::new(was.clone(), luck());
    let made = does(&mut it, &mut Letters(&mut doc.fonts), steps, only)?;
    Ok((made, it.doc().snapshot()))
}

/// What steps came to.
pub struct Done {
    drew: Option<Drew>,
    names: Names,
    pub wrote: Touches,
    moved: String,
    /// What was cleared, so that it can come back.
    pub gone: Option<Gone>,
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

/// What it would come to, and nothing is drawn.
fn proposes((made, all): (Made, Snapshot)) -> Result<(String, Done), String> {
    let mut done = made.done(&Doc::new(all.clone()), Arc::new(all));
    let drew = done.drew.as_mut().filter(|it| it.did != Drawn::Shown);
    let drew = drew.ok_or("A proposal has to change something.")?;
    if std::mem::replace(&mut drew.did, Drawn::Proposed) == Drawn::Removed {
        drew.name = format!("to remove {}", drew.name);
    }
    Ok((drew.name.clone(), done))
}

pub(super) fn draws(doc: &mut Document, nova: &Nova, page: ThingId, steps: &[Step]) -> Result<Done, String> {
    works(doc, nova, page, |it, m| does(it, m, steps, &[]))
}

/// Does this on the drawing wherever it is: in its pane, behind another tab, or only in its file.
pub fn works(
    doc: &mut Document,
    nova: &Nova,
    page: ThingId,
    does: impl FnOnce(&mut Editor, &mut dyn Measure) -> Result<Made, String>,
) -> Result<Done, String> {
    if let Some(view) = stands(doc, nova, page) {
        let made = view.edit(doc, does)?;
        // One copy for its file and for the words that its agent reads.
        let hand = hand_of(doc, &view);
        let whole = hand.as_ref().map_or_else(|| Arc::new(view.editor().doc().snapshot()), |it| it.all(&view));
        // Without pictures no pane looks whether it is time for the disk, and this one may have been the last.
        if let Some(hand) = hand.filter(|_| !made.wrote.is_empty()) {
            // The kit says only later that something is different, and of what came back nothing.
            hand.touches(made.wrote.iter().map(|it| it.0));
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
        return Ok(made.done(all, whole));
    }
    if let Some((editor, keeps)) = nova.see::<Away>().0.borrow_mut().get_mut(&page) {
        let made = does(editor, &mut Letters(&mut doc.fonts))?;
        files::path(nova, page).map(|it| keeps.lies(it));
        let all = Arc::new(editor.doc().snapshot());
        keeps.gives(all.clone());
        return Ok(made.done(editor.doc(), all));
    }
    let path = files::path(nova, page).filter(|_| nova.desk.is_here(page));
    let path = path.ok_or("This drawing is not on the computer of this window.")?;
    let way = nova.see::<Way>();
    // Its tab may have gone a moment ago.
    way.arrives();
    let bytes = nova_model::plugs::read(&path).map_err(|why| files::read::gone(&why))?;
    let was = *read(&bytes)?.downcast::<Snapshot>().map_err(|_| "This is no drawing.")?;
    let mut editor = Editor::new(was.clone(), luck());
    let made = does(&mut editor, &mut Letters(&mut doc.fonts))?;
    let all = Arc::new(editor.doc().snapshot());
    if !made.wrote.is_empty() {
        // The next call may come at once, and it reads the file.
        keeps::once(path, way, (crate::plugs::sum(&bytes), was), &all)?;
        // Its pane may have come with it, and read an empty one.
        nova.post().send(move |n| files::wrote(n, page));
    }
    Ok(made.done(editor.doc(), all))
}

/// What the steps came to.
#[derive(Default)]
pub struct Made {
    added: Vec<Id>,
    changed: Vec<Id>,
    /// Frames that were cleared and stand there for what is new.
    cleared: Vec<Id>,
    /// It only points at these.
    shown: Vec<Id>,
    names: Names,
    /// Their kinds and words: they are gone.
    removed: Vec<(String, String)>,
    /// The arrows that led to those, and went with them.
    along: Vec<Id>,
    led: Vec<(String, String)>,
    /// Each shape that is different, also an arrow that followed.
    pub wrote: Touches,
    placed: Placed,
    /// What lies elsewhere than it wrote.
    pub moved: String,
    gone: Option<Gone>,
}

impl Made {
    /// What a press brought back.
    pub fn again(added: Vec<Id>, wrote: Touches, gone: Option<Gone>) -> Self {
        Self { added, wrote, gone, ..Self::default() }
    }

    fn done(self, is: &Doc, all: Arc<Snapshot>) -> Done {
        let drew = self.tells(is);
        let Self { names, wrote, moved, gone, .. } = self;
        Done { drew, names, wrote, moved, gone, all }
    }

    fn there<'a>(&'a self, all: &'a Doc) -> impl Iterator<Item = Id> + 'a {
        self.added.iter().chain(&self.changed).chain(&self.shown).copied().filter(|it| all.shape(*it).is_some())
    }

    /// Without the arrows that are gone already, with what they led to: whoever takes one away after that is right too.
    fn left(&self, names: &Names, what: &Value) -> Value {
        let went = |it: &Value| {
            let name = it.as_str().unwrap_or_default();
            let is = |id: &Id| names.own.get(name) == Some(id) || name.len() >= 4 && id.to_string().starts_with(name);
            self.along.iter().any(is)
        };
        let all = what.as_array().cloned().unwrap_or_else(|| vec![what.clone()]);
        all.into_iter().filter(|it| !went(it)).collect()
    }

    /// For the line in the talk. What came counts more than what was moved for it.
    fn tells(&self, all: &Doc) -> Option<Drew> {
        let names = |ids: &[Id]| {
            let mut ids: Vec<_> = ids.iter().filter(|it| all.shape(**it).is_some()).copied().collect();
            let mut seen = HashSet::new();
            ids.retain(|it| seen.insert(*it));
            ids.iter().filter_map(|it| called(all, *it)).collect::<Vec<_>>()
        };
        let (added, changed) = (names(&[&self.cleared[..], &self.added[..]].concat()), names(&self.changed));
        let (did, told) = match (added.is_empty(), changed.is_empty()) {
            (false, _) => (Drawn::Added, added),
            (_, false) => (Drawn::Changed, changed),
            _ if !self.removed.is_empty() => (Drawn::Removed, self.removed.clone()),
            _ if self.shown.is_empty() => return None,
            _ => (Drawn::Shown, names(&self.shown)),
        };
        let told: Vec<_> = told.iter().map(|it| (it.0.as_str(), it.1.as_str())).collect();
        let shapes = self.there(all).take(LIT).map(|it| it.to_string()).collect();
        Some(Drew { did, name: drew(&told), shapes, went: None, unseen: false })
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
    Some((is, names::name(kind).unwrap_or_default().to_owned()))
}

/// How large words are where no pane shows them.
pub(super) struct Letters<'a>(pub(super) &'a mut FontSystem);

impl Measure for Letters<'_> {
    fn measure(&mut self, text: &str, style: &TextStyle, look: Look, width: Option<f64>) -> DVec2 {
        let it = stencil_canvas::text::layout(self.0, text, style, look, width);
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

/// Whether all of it stayed where the person points. `was`: all that was there, and what of it was in reach.
fn stayed(doc: &Doc, only: &[Id], was: &(HashSet<Id>, HashSet<Id>), made: &Made) -> Result<(), String> {
    let (now, there) = (reach(doc, only), doc.children(None).iter().copied().collect::<HashSet<_>>());
    let root = |id: &Id| frames::root(doc, *id);
    // An arrow from elsewhere goes with what it led to.
    let gone = was.0.iter().filter(|it| !there.contains(it) && !only.contains(it) && !made.along.contains(it));
    let new = || made.added.iter().map(root);
    // Its frame may not be as large yet as it has to be for it.
    let on = |it: Id| now.contains(&it) || made.placed.is_on(it, only);
    let left = new().chain(made.changed.iter().map(root)).any(|it| there.contains(&it) && !on(it));
    let theirs = made.changed.iter().map(root).filter(|it| was.0.contains(it)).chain(gone.copied());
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
    let new: HashSet<_> = new().collect();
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
    let m = &mut names::AsSeen(m);
    let chosen = it.selection().to_vec();
    // What the person has begun ends here, as a step of its own.
    drop(it.batch(&mut *m));
    let was = it.doc().revision();
    let mut made = all_of(it, m, steps, only);
    if let Ok(made) = &mut made
        && it.doc().revision() != was
    {
        made.wrote = sketch::touches(it);
        let over = made.placed.lay_over(it.doc());
        made.gone = Gone::new(it.doc(), &made.wrote, &made.cleared, &made.added, over);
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
    let mut names = Names::default();
    let mut all = it.batch(&mut *m);
    let mut made = Made { placed: Placed::new(only), ..Made::default() };
    let was = (!only.is_empty()).then(|| {
        let doc = all.editor().doc();
        (doc.children(None).iter().copied().collect(), reach(doc, only))
    });
    let stays =
        |all: &Batch, made: &Made| was.as_ref().map_or(Ok(()), |was| stayed(all.editor().doc(), only, was, made));
    for (at, step) in steps.iter().enumerate() {
        let done = if is_set(step) {
            match set(&all, &made.placed, &names, step) {
                Ok((shapes, at, into)) => {
                    // The step stays open for the kit.
                    std::mem::forget(all);
                    let new;
                    (all, new) = sets::puts(&mut *it, &mut *m, &shapes, at);
                    stands_there(&mut all, &mut names, &mut made, step, new, into)
                }
                Err(why) => Err(why),
            }
        } else {
            one(&mut all, &mut names, &mut made, step)
        };
        if !step.get("add").is_some_and(|it| it != "set") {
            names.forgets();
        }
        if let Err(why) = done.and_then(|()| stays(&all, &made)) {
            all.abandon();
            return Err(format!("Nothing was drawn. Step {}: {why}", at + 1));
        }
    }
    if let Err(why) = made.placed.settles(&mut all).and_then(|()| stays(&all, &made)) {
        all.abandon();
        return Err(format!("Nothing was drawn. {why}"));
    }
    if !made.led.is_empty() {
        let led: Vec<_> = made.led.iter().map(|it| (it.0.as_str(), it.1.as_str())).collect();
        made.moved = format!("\nWhat led there went with it: {}.", drew(&led));
    }
    made.moved += &made.placed.says(all.editor().doc());
    // The ways of the arrows belong to the same step.
    std::mem::forget(all);
    made.moved += &settle::leads(it, m, &made.placed, &made.added);
    drop(it.batch(m));
    made.names = names;
    Ok(made)
}

fn one(all: &mut Batch, names: &mut Names, made: &mut Made, step: &Step) -> Result<(), String> {
    let known = |keys: &[&str]| match step.keys().find(|it| !keys.contains(&it.as_str())) {
        Some(other) => Err(format!("There is no {other:?} here. There is {}.", keys.join(", "))),
        None => Ok(()),
    };
    let said = |key: &str| step.get(key).map(|it| it.as_str().map_or_else(|| it.to_string(), str::to_owned));
    let (words, about, letters) = (said("words"), said("about"), letters(step)?);
    let own = step.get("id").and_then(Value::as_str).map(str::to_owned);
    let at = place(step, "at")?;
    let size = place(step, "size")?;
    if size.is_some_and(|it| it.min_element() <= 0.0) {
        return Err("size is wide, high, both above 0.".into());
    }
    let into = match step.get("in").map(|it| find(all.editor().doc(), names, it)).transpose()?.as_deref() {
        None => None,
        Some([id]) => Some(frames::of(all.editor().doc(), *id).ok_or("in is the name of a frame.")?.id),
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
    if let Some(what) = step.get("replace") {
        known(&["replace", "id", "size", "words"])?;
        let doc = all.editor().doc();
        let [id] = find(doc, names, what)?[..] else { return Err("replace is the name of one frame.".into()) };
        let is = frames::of(doc, id).ok_or("replace is the name of one frame.")?;
        let called = frames::called(doc, &is);
        let words = words.filter(|it| !it.trim().is_empty());
        if let Some(words) = words.iter().find(|it| called_so(doc, it).iter().any(|it| *it != id)) {
            return Err(format!("There is a frame {words:?} already. Give this one another name."));
        }
        made.placed.changes(doc, id);
        let on = made.placed.on(doc, id);
        clears(all, made, on)?;
        if let Some(size) = size {
            all.reframe(&[is.edge], DRect { w: size.x, h: size.y, ..is.lies }).map_err(bad)?;
        }
        if let Some((name, words)) = is.name.zip(words) {
            all.retext(name, &words).map_err(bad)?;
        }
        // Steps after it may still say the old name.
        names.own.extend(own.into_iter().chain([called]).map(|it| (it, id)));
        made.placed.cleared(all.editor().doc(), id, size.is_none());
        made.cleared.push(id);
        made.changed.push(id);
        return Ok(());
    }
    if let Some(what) = step.get("remove") {
        known(&["remove"])?;
        let doc = all.editor().doc();
        let ids = with_theirs(doc, &made.placed, find(doc, names, &made.left(names, what))?);
        return clears(all, made, ids);
    }
    if let Some(ids) = step.get("change") {
        known(&["change", "in", "at", "size", "words", "about", "letters", "color", "fill"])?;
        let ids = find(all.editor().doc(), names, ids)?;
        // Another colour covers nothing.
        let writes = ["words", "about", "letters"].iter().any(|it| step.contains_key(*it));
        let moves = writes || ["in", "at", "size"].iter().any(|it| step.contains_key(*it));
        for id in ids {
            let doc = all.editor().doc();
            if moves {
                made.placed.changes(doc, id);
            }
            let is = settle::lies(doc, id);
            let wide = size.unwrap_or(DVec2::new(is.w, is.h));
            // Not when it is there already.
            let sits = into.filter(|it| at.is_none() && !made.placed.on(doc, *it).contains(&id));
            let at = match into {
                Some(_) if at.is_none() && sits.is_none() => None,
                Some(it) => Some(on_it(doc, &made.placed, it, at, wide)?),
                None => at,
            };
            if let Some(it) = frames::of(doc, id) {
                changes(all, &made.placed, &it, step, at, size, words.as_deref())?;
            } else {
                if at.is_some() || size.is_some() {
                    let at = at.unwrap_or(DVec2::new(is.x, is.y));
                    all.reframe(&[id], DRect { x: at.x, y: at.y, w: wide.x, h: wide.y }).map_err(bad)?;
                }
                if writes {
                    rewrites(all, id, (words.as_deref(), about.as_deref()), letters)?;
                }
            }
            looks(all, &[id], step)?;
            made.changed.push(id);
            if size.is_some() {
                made.placed.sized(id);
            }
            if sits.is_some() {
                made.placed.sits(all, id, into)?;
            }
            if at.is_some() {
                made.placed.stands(all, id, into)?;
            } else if moves {
                made.placed.stays(all.editor().doc(), id);
            }
        }
        return Ok(());
    }
    let Some(kind) = step.get("add").and_then(Value::as_str) else {
        return Err("It begins with add, change, replace, remove, show or save.".into());
    };
    let doc = all.editor().doc();
    let mut set: Vec<_> = letters.map(StyleEdit::FontSize).into_iter().collect();
    let make = match kind {
        "arrow" | "line" => {
            known(&["add", "id", "from", "to", "words", "letters", "color"])?;
            let end = |key: &str| match step.get(key) {
                Some(it) if it.is_array() => Ok(End::Point(place(step, key)?.unwrap_or_default())),
                Some(it) => find(doc, names, it)?
                    .first()
                    .map(|it| End::Shape(edge(doc, *it)))
                    .ok_or_else(|| "from what?".into()),
                None => Err(format!("{kind} needs from and to.")),
            };
            match (kind, end("from")?, end("to")?) {
                ("arrow", from, to) => Make::Arrow { from, to, label: words.unwrap_or_default() },
                (_, End::Point(from), End::Point(to)) => Make::Line { from, to },
                // It stays at shapes as an arrow does, and has no head.
                (_, from, to) => {
                    set.push(StyleEdit::EndHead(Head::None));
                    Make::Arrow { from, to, label: words.unwrap_or_default() }
                }
            }
        }
        "frame" => {
            known(&["add", "id", "at", "size", "words", "around"])?;
            let name = words.filter(|it| !it.trim().is_empty()).ok_or("frame needs words: its name.")?;
            if names.there(doc).frames.contains_key(&small(&name)) {
                return Err(format!("There is a frame {name:?} already. Draw into it with \"in\"."));
            }
            let around = step.get("around").map(|it| find(doc, names, it)).transpose()?;
            let around = around.map(|it| it.iter().map(|it| frames::root(doc, *it)).collect::<Vec<_>>());
            let id = surrounds(all, made, &name, around, at, size.unwrap_or(FRAME))?;
            names.frame(&name, id);
            names.own.extend(own.map(|it| (it, id)));
            made.added.push(id);
            return Ok(());
        }
        "text" => {
            known(&["add", "id", "in", "at", "size", "words", "letters", "color"])?;
            let wide = size.unwrap_or(TEXT);
            let at = match into {
                Some(it) => on_it(doc, &made.placed, it, at, wide)?,
                None => at.unwrap_or_else(|| made.placed.somewhere(doc, wide)),
            };
            Make::Text { at, text: words.unwrap_or_default(), width: size.map(|it| it.x) }
        }
        kind => {
            known(&["add", "id", "in", "at", "size", "words", "about", "letters", "color", "fill"])?;
            let form = FORMS.iter().find(|it| it.0 == kind).and_then(|it| form(it.1));
            let form = form.ok_or_else(|| format!("There is no {kind:?} to add."))?;
            let its = names::written(Some(form), None, words.as_deref(), about.as_deref(), letters)?;
            let size = size.unwrap_or_else(|| names::size(form, &its));
            let at = match into {
                Some(it) => on_it(doc, &made.placed, it, at, size)?,
                None => at.unwrap_or_else(|| made.placed.somewhere(doc, size)),
            };
            let rect = DRect { x: at.x, y: at.y, w: size.x, h: size.y };
            set = its.edits;
            Make::Geo { form, rect, label: its.text }
        }
    };
    let id = all.add(make, &set).map_err(bad)?;
    // Not in what the person drew with last.
    let kind = all.editor().doc().shape(id).map(|it| it.kind.clone());
    if !matches!(kind, Some(stencil_canvas::model::Kind::Geo(it)) if it.form == Form::Note) {
        for edit in colors::edits(Color::default(), Ground::None) {
            all.restyle(&[id], edit).map_err(bad)?;
        }
        all.restyle(&[id], StyleEdit::Width(2.0)).map_err(bad)?;
    }
    looks(all, &[id], step)?;
    names.own.extend(own.map(|it| (it, id)));
    made.added.push(id);
    if at.is_none() && !step.contains_key("from") {
        made.placed.frees(id);
        made.placed.sits(all, id, into)?;
    }
    made.placed.stands(all, id, into)
}

/// These go, and with them the arrows that led there.
fn clears(all: &mut Batch, made: &mut Made, ids: Vec<Id>) -> Result<(), String> {
    let doc = all.editor().doc();
    let along = settle::lead_to(doc, &ids);
    ids.iter().chain(&along).for_each(|id| made.placed.changes(doc, *id));
    // What came in this very ask is no loss.
    let old = ids.iter().filter(|it| !made.added.contains(it));
    made.removed.extend(old.filter_map(|it| called(doc, *it)));
    made.led.extend(along.iter().filter_map(|it| called(doc, *it)));
    made.along.extend(&along);
    all.delete(&[ids, along].concat()).map_err(bad)?;
    made.placed.went(all.editor().doc());
    Ok(())
}

/// A new frame: around these, or at its place around what came there in this ask, or where there is room.
fn surrounds(
    all: &mut Batch,
    made: &mut Made,
    name: &str,
    around: Option<Vec<Id>>,
    at: Option<DVec2>,
    size: DVec2,
) -> Result<Id, String> {
    // An arrow goes where its ends go.
    let doc = all.editor().doc();
    let holds = |it: &Id| frames::ends(doc, *it) == [None; 2];
    let around = around.map(|it| it.into_iter().filter(holds).collect::<Vec<_>>());
    // Beside what was there its own things have their place first.
    if around.iter().flatten().any(|it| !made.placed.is_open(*it)) {
        made.placed.settles(all)?;
    }
    let doc = all.editor().doc();
    let free = around.is_none() && at.is_none();
    let at = at.unwrap_or_else(|| settle::after(doc, size));
    let mut lies = DRect { x: at.x, y: at.y, w: size.x, h: size.y };
    let its = around.clone().unwrap_or_else(|| if free { vec![] } else { made.placed.under(doc, &lies) });
    let has: Vec<_> = its.iter().map(|it| made.placed.lies(doc, *it).outset(frames::AIR)).collect();
    if let Some(has) = super::around(&has) {
        lies = if around.is_some() { has } else { has.union(&lies) };
    }
    let id = frames::adds(all, lies, name).map_err(bad)?;
    if free {
        made.placed.frees(id);
    }
    made.placed.frames(all, id, &its)?;
    Ok(id)
}

/// A set that is to be added: what is in it, where it goes, and on which frame.
fn set(all: &Batch, placed: &Placed, names: &Names, step: &Step) -> Result<(Snapshot, DVec2, Option<Id>), String> {
    const KNOWN: [&str; 7] = ["add", "set", "id", "in", "at", "words", FILE];
    if let Some(other) = step.keys().find(|it| !KNOWN.contains(&it.as_str())) {
        return Err(format!("There is no {other:?} here. There is {}.", KNOWN[..6].join(", ")));
    }
    let file = step.get(FILE).and_then(Value::as_str).ok_or("set is the name of one.")?;
    let set = sets::opens(file.as_bytes())?;
    let (doc, at) = (all.editor().doc(), place(step, "at")?);
    let Some(into) = step.get("in") else {
        let at = at.unwrap_or_else(|| settle::after(doc, sets::size(&set)));
        return Ok((set, at, None));
    };
    let [id] = find(doc, names, into)?[..] else { return Err("in is one frame.".into()) };
    let id = frames::of(doc, id).ok_or("in is the name of a frame.")?.id;
    let at = on_it(doc, placed, id, at, sets::size(&set))?;
    Ok((set, at, Some(id)))
}

/// What came with it is new, and its frame has the name that the step gives it.
fn stands_there(
    all: &mut Batch,
    names: &mut Names,
    made: &mut Made,
    step: &Step,
    mut new: Vec<Id>,
    into: Option<Id>,
) -> Result<(), String> {
    let frame = sets::one(all.editor().doc(), &new);
    if let Some(words) = step.get("words").and_then(Value::as_str).filter(|it| !it.trim().is_empty()) {
        let frame = frame.and_then(|it| frames::of(all.editor().doc(), it)?.name);
        let name = frame.ok_or("This set is not one frame, so words has nothing to name.")?;
        if !called_so(all.editor().doc(), words).is_empty() {
            return Err(format!("There is a frame {words:?} already. Give this one another name."));
        }
        all.retext(name, words).map_err(bad)?;
    }
    if let Some(name) = step.get("id").and_then(Value::as_str) {
        let first = frame.or(if let [one] = new[..] { Some(one) } else { None });
        names.own.insert(name.to_owned(), first.ok_or("This set is several things. Leave out id.")?);
    }
    // What tells of it names the frame, and not each thing on it.
    new.sort_by_key(|it| Some(*it) != frame);
    made.added.extend(&new);
    made.placed.brings(all, &new, into, !step.contains_key("at"))
}

/// What this names, of all that is there.
pub fn finds(all: &Doc, what: &Value) -> Vec<Id> {
    let each = what.as_array().map_or_else(|| vec![what], |it| it.iter().collect());
    let names = Names::default();
    each.into_iter().flat_map(|it| find(all, &names, it).unwrap_or_default()).collect()
}

/// Where a frame is, its place is counted from there, and without one it goes where there is room.
fn on_it(doc: &Doc, placed: &Placed, frame: Id, at: Option<DVec2>, size: DVec2) -> Result<DVec2, String> {
    let is = frames::of(doc, frame).ok_or("This frame is gone.")?;
    match at {
        Some(at) if at.min_element() < 0.0 => Err("With in, at is counted from the corner of the frame.".into()),
        Some(at) => Ok(DVec2::new(is.lies.x, is.lies.y) + at),
        None => Ok(frames::room(&is, &placed.boxes(doc, frame), size)),
    }
}

/// A frame moves with what lies on it. Its size is its own, but nothing falls off it.
fn changes(
    all: &mut Batch,
    placed: &Placed,
    it: &Frame,
    step: &Step,
    at: Option<DVec2>,
    size: Option<DVec2>,
    words: Option<&str>,
) -> Result<(), String> {
    if ["in", "fill", "about", "letters"].iter().any(|it| step.contains_key(*it)) {
        return Err("A frame has only at, size, words and color.".into());
    }
    if let Some(at) = at {
        let ids = with_theirs(all.editor().doc(), placed, vec![it.id]);
        all.translate(&ids, at - DVec2::new(it.lies.x, it.lies.y)).map_err(bad)?;
    }
    if let (Some(size), Some(is)) = (size, frames::of(all.editor().doc(), it.id)) {
        let size = size.max(placed.least(all.editor().doc(), it.id));
        all.reframe(&[is.edge], DRect { w: size.x, h: size.y, ..is.lies }).map_err(bad)?;
    }
    if let (Some(words), Some(name)) = (words, it.name) {
        all.retext(name, words).map_err(bad)?;
    }
    Ok(())
}

/// These, and what is on the frames among them.
fn with_theirs(doc: &Doc, placed: &Placed, ids: Vec<Id>) -> Vec<Id> {
    let on = ids.iter().filter(|it| frames::of(doc, **it).is_some()).flat_map(|it| placed.on(doc, *it));
    let on: Vec<_> = on.collect();
    let mut seen = HashSet::new();
    ids.into_iter().chain(on).filter(|it| seen.insert(*it)).collect()
}

/// An arrow holds on to the line of a frame.
fn edge(doc: &Doc, id: Id) -> Id {
    frames::of(doc, id).map_or(id, |it| it.edge)
}

fn called_so(doc: &Doc, name: &str) -> Vec<Id> {
    let name = small(name);
    frames::all(doc).iter().filter(|it| small(&frames::called(doc, it)) == name).map(|it| it.id).collect()
}

fn form(name: &str) -> Option<Form> {
    serde_json::from_value(name.into()).ok()
}

/// How high the words are to be.
fn letters(step: &Step) -> Result<Option<f32>, String> {
    let Some(it) = step.get("letters") else { return Ok(None) };
    let high = it.as_f64().filter(|it| (4.0..=400.0).contains(it)).ok_or("letters is how high they are: 28.")?;
    Ok(Some(high as f32))
}

/// A box gets its name and what is about it, and all else its words.
fn rewrites(
    all: &mut Batch,
    id: Id,
    (words, about): (Option<&str>, Option<&str>),
    letters: Option<f32>,
) -> Result<(), String> {
    let kind = &all.editor().doc().shape(id).ok_or("This shape is gone.")?.kind;
    let its = names::label(kind).map(|was| names::written(names::form(kind), Some(was), words, about, letters));
    let its = its.transpose()?;
    if its.is_none() && about.is_some() {
        return Err("Only what has words in it has about.".into());
    }
    let text = its.as_ref().map(|it| &*it.text).or(words);
    if let Some(text) = text {
        all.retext(id, text).map_err(bad)?;
    }
    let edits = its.map_or_else(|| letters.map(StyleEdit::FontSize).into_iter().collect(), |it| it.edits);
    edits.into_iter().try_for_each(|it| all.restyle(&[id], it).map(drop).map_err(bad))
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
    if color.is_none() && ground.is_none() {
        return Ok(());
    }
    for id in ids {
        let Some(it) = all.editor().doc().shape(*id) else { continue };
        let is = Inspect::of(it);
        let color = color.or(colors::shown(&is).1).unwrap_or_default();
        for edit in colors::edits(color, ground.unwrap_or(colors::of(&it.kind))) {
            all.restyle(&[*id], edit).map_err(bad)?;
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
        if let Some(id) = names.own.get(name).filter(|it| doc.shape(**it).is_some()) {
            return Ok(*id);
        }
        let there = names.there(doc);
        match there.frames.get(&small(name)).map(Vec::as_slice) {
            Some([id]) => return Ok(*id),
            None | Some([]) => {}
            Some(_) => return Err(format!("Several frames are called {name:?}. Say the id.")),
        }
        match there.begin(name) {
            [id] => Ok(*id),
            [] => Err(format!("There is no shape {name}.")),
            _ => Err(format!("Several begin with {name}: say {} letters.", {
                let all: Vec<_> = there.ids.iter().map(ToString::to_string).collect();
                short(&all.iter().map(String::as_str).collect::<Vec<_>>())
            })),
        }
    };
    match what {
        Value::Array(all) => all.iter().map(one).collect(),
        it => one(it).map(|it| vec![it]),
    }
}

/// The file of a drawing that these steps make.
#[cfg(test)]
pub fn file_of(doc: &mut Document, steps: Value) -> String {
    let steps: Vec<Step> = serde_json::from_value(steps).unwrap();
    let (_, all) = on(doc, &Snapshot::default(), &steps, &[]).unwrap();
    String::from_utf8(export::file(&Doc::new(all))).unwrap()
}
