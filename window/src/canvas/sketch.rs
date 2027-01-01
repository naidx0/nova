//! A change that an agent proposes. It stands over the drawing as a sketch: what would be new is whole, what stays is quiet,
//! and what would go is faint. The drawing itself is as it was until the person takes the change, and then it is one step.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};

use nova_desk::View;
use nova_model::tools::{Drawn, Drew};
use nova_model::{Along, ThingId};
use serde::{Deserialize, Serialize};
use stencil_canvas::doc::{Doc, Write};
use stencil_canvas::editor::{Command, Editor, Tool};
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Id, Ids, Kind, Op, Shape, Snapshot};
use stencil_canvas::view::{CanvasView, Options};
use stencil_ui::{Document, NodeId, ui};
use uuid::Uuid;

use super::agent::{self, Step};
use super::frames::root;
use super::{Hand, Visits, around, differs, luck, sight};
use crate::nova::Nova;
use crate::press::{hand, press};

/// So much is seen of what stays, and of what would go.
const STAYS: f32 = 0.45;
const GOES: f32 = 0.15;

/// So many of the last times that an agent drew by itself are known.
const DREW: usize = 8;

/// Their name among what the window keeps.
const PIECE: &str = "proposals";

/// By its drawing and its talk.
type Of = (ThingId, ThingId);

/// At most one for each drawing: a new one takes the place of the one before.
#[derive(Default)]
pub struct Proposals {
    pub all: HashMap<ThingId, Proposal>,
    /// The person left this one, and may want it back.
    left: Option<(ThingId, Proposal)>,
    /// What became of one. The agent hears it with the next words of the person.
    became: HashMap<Of, Became>,
    took: HashMap<Of, Took>,
    /// What agents drew without asking, the last at the end. Only as long as the window is there: after it nobody can say
    /// whether something was undone.
    drew: HashMap<Of, VecDeque<(String, Took)>>,
    /// So many times an agent drew and it is not said here yet. Until then nobody knows who made what is different.
    unsaid: Cell<usize>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Became {
    Taken,
    /// And taken back again.
    Undone,
    Left,
    Lost,
}

/// The shapes that a change touched. One that is not there is nothing.
type Touched = Vec<(Id, Option<Shape>)>;

/// One that was taken or drawn, as long as its steps can be taken back.
struct Took {
    /// It is on the drawing.
    stands: bool,
    /// The same as its agent heard it last. It hears again when that is not so any more.
    heard: Option<bool>,
    was: Touched,
    /// How they were when it last stood.
    is: Touched,
    /// The state of the drawing that was looked at.
    seen: Option<u64>,
}

/// Each shape that a step wrote, as it was before and after it.
pub type Touches = Vec<(Id, Option<Shape>, Option<Shape>)>;

/// The last step back of this one. The kit knows what it wrote, so nothing else is gone through.
pub fn touches(it: &Editor) -> Touches {
    let wrote = it.history().undoable().next().map(|it| it.writes()).unwrap_or_default();
    let shapes = wrote.into_iter().filter_map(|it| match it {
        Write::Shape(was, is) if was != is => Some((was.or(is)?.id, was.cloned(), is.cloned())),
        _ => None,
    });
    shapes.collect()
}

impl Took {
    /// Nothing when nothing is different.
    fn new(all: Touches, heard: Option<bool>) -> Option<Self> {
        let (was, is): (Touched, Touched) = all.into_iter().map(|(id, was, is)| ((id, was), (id, is))).unzip();
        (!was.is_empty()).then_some(Self { stands: true, heard, was, is, seen: None })
    }

    fn now(&self, all: &Doc) -> Touched {
        self.was.iter().map(|it| (it.0, all.shape(it.0).cloned())).collect()
    }

    /// True: it was undone, or done again.
    fn turns(&mut self, is: Touched) -> bool {
        let stands = is != self.was && (self.stands || is == self.is);
        // What the person changes on it later is theirs, and taking back only that is no undoing of the whole.
        if stands {
            self.is = is;
        }
        std::mem::replace(&mut self.stands, stands) != stands
    }

    /// Its agent believes something else, or has heard nothing yet.
    fn is_news(&self) -> bool {
        self.heard != Some(self.stands)
    }
}

impl Proposals {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        type Kept = (Vec<(ThingId, Proposal)>, Vec<(Of, Became)>);
        let it = kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice::<Kept>(&it.1).ok());
        let (all, became) = it.unwrap_or_default();
        self.all = all.into_iter().collect();
        self.became = became.into_iter().collect();
    }

    /// Its agent has heard what became of it. The person can still take that back.
    fn heard(&mut self, of: Of) {
        let became = self.became.remove(&of);
        if let Some(it) = self.took.get_mut(&of)
            && matches!(became, Some(Became::Taken | Became::Undone))
        {
            it.heard = Some(it.stands);
        }
    }

    pub fn forgets(&mut self, of: Of) {
        self.became.remove(&of);
        self.took.remove(&of);
    }
}

/// Whatever is different then is still so in the next window.
pub fn changes(nova: &mut Nova, does: impl FnOnce(&mut Proposals)) {
    let it = nova.my::<Proposals>();
    does(it);
    let kept: (Vec<_>, Vec<_>) = (it.all.iter().collect(), it.became.iter().collect());
    let bytes = if kept.0.is_empty() && kept.1.is_empty() { None } else { serde_json::to_vec(&kept).ok() };
    nova.keep(PIECE, bytes);
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Proposal {
    pub id: Uuid,
    /// The talk that proposes it.
    pub by: ThingId,
    pub steps: Vec<Step>,
    /// "Supplier, Review and 2 arrows".
    pub name: String,
}

/// The sketch in a pane.
pub struct Sketch {
    view: CanvasView,
    /// Of which proposal, over which state of the drawing.
    of: (Uuid, u64),
}

impl Sketch {
    fn new(doc: &mut Document, at: NodeId) -> Self {
        let editor = Editor::new(Snapshot::default(), 0);
        let view = CanvasView::mount(doc, at, editor, Options { keys: false, chrome: false });
        sight::shows(doc, &view);
        Self { view, of: (Uuid::nil(), 0) }
    }
}

/// Before each picture. True: it just came, and this is where it is.
pub fn draw(
    doc: &mut Document,
    nova: &Nova,
    (thing, at): (ThingId, NodeId),
    view: &CanvasView,
    hand_: &Hand,
    is: &mut Option<Sketch>,
) -> Option<DRect> {
    let Some(it) = nova.see::<Proposals>().all.get(&thing) else {
        if let Some(it) = is.take() {
            it.view.remove(doc);
            hand_.sketch.set(None);
            hand_.over.take();
            under(doc, view, false);
            view.run(doc, Command::Tool(Tool::Select));
        }
        return None;
    };
    // Not in the middle of a stroke or of a word.
    if is.is_none() && (hand_.down.get() || view.editor().editing().is_some()) {
        return None;
    }
    let of = (it.id, view.editor().doc().revision());
    let mut came = None;
    if is.as_ref().is_none_or(|is| is.of != of) {
        let now = view.editor().doc().snapshot();
        // Whatever was drawn since, one sees what taking it would do now.
        let (to, new) = match agent::on(doc, &now, &it.steps, &[]) {
            Ok((_, to)) => over(&now, &to),
            Err(_) => {
                let id = it.id;
                hand(doc, move |n| gone(n, thing, id));
                return None;
            }
        };
        let new_one = is.as_ref().is_none_or(|is| is.of.0 != it.id);
        if is.is_none() {
            super::frames::shuts(doc, view);
            view.edit(doc, |it, _| it.select(&[]));
            view.run(doc, Command::Tool(Tool::Hand));
            under(doc, view, true);
        }
        let is = is.get_or_insert_with(|| Sketch::new(doc, at));
        hand_.over.replace(Some(is.view.clone()));
        is.of = of;
        is.view.reset(doc, to);
        hand_.sketch.set(new);
        came = new.filter(|_| new_one);
    }
    // The drawing below has the pointer. The sketch goes where that goes.
    if let Some(is) = is {
        let camera = view.editor().camera();
        if is.view.editor().camera() != camera {
            is.view.edit(doc, |it, _| it.set_camera(camera));
        }
    }
    came
}

fn under(doc: &mut Document, view: &CanvasView, is: bool) {
    if let Some(place) = doc.parent(view.root()) {
        doc.toggle_class(place, "canvas-beneath", is);
    }
}

fn gone(nova: &mut Nova, thing: ThingId, id: Uuid) {
    if let Some(by) = nova.see::<Proposals>().all.get(&thing).filter(|it| it.id == id).map(|it| it.by) {
        changes(nova, |all| {
            all.all.remove(&thing);
            all.became.insert((thing, by), Became::Lost);
        });
        nova.tell("The drawing changed, so this suggestion no longer applies");
    }
}

/// Both in one picture, and where the new is.
fn over(now: &Snapshot, to: &Snapshot) -> (Snapshot, Option<DRect>) {
    let (was, is) = (Doc::new(now.clone()), Doc::new(to.clone()));
    let (mut new, mut old) = (HashSet::new(), HashSet::new());
    for op in differs(now, to).ops {
        let id = match op {
            Op::Put(it) => it.id,
            Op::Remove(id) => id,
            _ => continue,
        };
        if is.shape(id).is_some() {
            new.insert(root(&is, id));
        }
        if was.shape(id).is_some() {
            old.insert(root(&was, id));
        }
    }
    let ends = |it: &Shape| -> Vec<Id> {
        let Kind::Arrow(it) = &it.kind else { return vec![] };
        [&it.start, &it.end].into_iter().filter_map(|it| Some(it.bind.as_ref()?.target)).collect()
    };
    let mut all = to.clone();
    for it in all.shapes.iter_mut().filter(|it| !matches!(it.kind, Kind::Group)) {
        // An arrow follows its shapes without a change of its own.
        let whole = new.contains(&root(&is, it.id)) || ends(it).iter().any(|id| new.contains(&root(&is, *id)));
        it.opacity *= if whole { 1.0 } else { STAYS };
    }
    let mut ids = Ids::new(luck());
    let faint: Vec<_> = now.shapes.iter().filter(|it| old.contains(&root(&was, it.id))).collect();
    let named: HashMap<Id, Id> = faint.iter().map(|it| (it.id, ids.mint())).collect();
    all.shapes.extend(faint.into_iter().map(|it| {
        let mut it = it.clone();
        it.id = named[&it.id];
        it.parent = it.parent.and_then(|id| named.get(&id).copied());
        if !matches!(it.kind, Kind::Group) {
            it.opacity *= GOES;
        }
        // Without the mark of its line it is no frame, or one would go to it.
        if let Kind::Geo(it) = &mut it.kind {
            it.label.style.underline &= !it.label.text.is_empty();
        }
        if let Kind::Arrow(arrow) = &mut it.kind {
            for bind in [&mut arrow.start, &mut arrow.end].into_iter().filter_map(|it| it.bind.as_mut()) {
                bind.target = named.get(&bind.target).copied().unwrap_or(bind.target);
            }
        }
        it
    }));
    let pictures = now.assets.iter().filter(|it| !to.assets.iter().any(|other| other.id == it.id));
    all.assets.extend(pictures.cloned());
    let places: Vec<_> = new.iter().map(|id| is.bounds(*id)).collect();
    let gone: Vec<_> = old.iter().map(|id| was.bounds(*id)).collect();
    (all, around(&places).or_else(|| around(&gone)))
}

/// It is drawn as if the agent had drawn it just now: one step, wherever the drawing is.
pub fn takes(nova: &mut Nova, thing: ThingId) {
    let Some(it) = nova.see::<Proposals>().all.get(&thing).cloned() else { return };
    changes(nova, |all| _ = all.all.remove(&thing));
    let of = (thing, it.by);
    nova.later(move |doc, nova| {
        match agent::draws(doc, nova, thing, &it.steps) {
            Ok(done) => {
                // They have just looked at it. No hand has to go over it again.
                nova.see::<Visits>().0.borrow_mut().remove(&thing);
                let (wrote, gone) = (done.wrote.clone(), done.gone);
                let took = Took::new(done.wrote, None);
                will_say(nova);
                hand(doc, move |n| {
                    super::replaced::drew(n, thing, &wrote, &done.all);
                    super::replaced::went(n, thing, it.id, gone);
                    undoes_none(n, thing, &done.all);
                    changes(n, |all| {
                        all.became.insert(of, Became::Taken);
                        all.took.extend(took.map(|it| (of, it)));
                    });
                });
            }
            Err(why) => hand(doc, move |n| {
                changes(n, |all| _ = all.became.insert(of, Became::Lost));
                n.tell(format!("The drawing changed, so this suggestion no longer applies. {why}"));
            }),
        }
    });
}

/// Before each picture: the person may take back what they took or what an agent drew, or do it again.
pub fn follows(doc: &mut Document, nova: &Nova, thing: ThingId, view: &CanvasView, hand_: &Hand) {
    let all = nova.see::<Proposals>();
    // In the middle of a stroke nothing is undone.
    if all.took.is_empty() && all.drew.is_empty() || hand_.down.get() || all.unsaid.get() > 0 {
        return;
    }
    let editor = view.editor();
    let now = editor.doc().revision();
    let looks = |it: &Took| (it.seen != Some(now)).then(|| it.now(editor.doc()));
    let took = all.took.iter().filter(|it| it.0.0 == thing);
    let took: Vec<_> = took.filter_map(|(of, it)| Some((*of, looks(it)?))).collect();
    let drew = all.drew.iter().filter(|it| it.0.0 == thing);
    let drew = drew.flat_map(|(of, all)| all.iter().enumerate().map(move |(at, it)| (*of, at, &it.1)));
    let drew: Vec<_> = drew.filter_map(|(of, at, it)| Some((of, at, looks(it)?))).collect();
    drop(editor);
    if !took.is_empty() {
        hand(doc, move |n| took.into_iter().for_each(|(of, is)| stands(n, of, now, is)));
    }
    if !drew.is_empty() {
        hand(doc, move |n| {
            let all = &mut n.quiet::<Proposals>().drew;
            let turned = drew.into_iter().filter_map(|(of, at, is)| {
                let it = &mut all.get_mut(&of)?.get_mut(at)?.1;
                it.seen = Some(now);
                Some(it.turns(is))
            });
            if turned.fold(false, |any, it| any | it) {
                // The line over the box of its talk is another one now.
                n.my::<Proposals>();
            }
        });
    }
}

fn stands(nova: &mut Nova, of: Of, now: u64, is: Touched) {
    let all = nova.quiet::<Proposals>();
    let Some(it) = all.took.get_mut(&of) else { return };
    it.seen = Some(now);
    // What became of a later one is said first.
    if matches!(all.became.get(&of), Some(Became::Left | Became::Lost)) || !it.turns(is) {
        return;
    }
    let (stands, news) = (it.stands, it.is_news());
    changes(nova, |all| {
        if news {
            all.became.insert(of, if stands { Became::Taken } else { Became::Undone });
        } else {
            all.became.remove(&of);
        }
    });
}

/// An agent just drew, and `undoes_none` hears of it in a moment.
pub fn will_say(nova: &Nova) {
    let its = &nova.see::<Proposals>().unsaid;
    its.set(its.get() + 1);
}

/// An agent brought these back to how they were, so nobody undid that.
fn undoes_none(nova: &mut Nova, thing: ThingId, all: &Snapshot) {
    let its = nova.see::<Proposals>();
    its.unsaid.set(its.unsaid.get().saturating_sub(1));
    let took = its.took.iter().map(|(of, it)| (of, it));
    let known = took.chain(its.drew.iter().flat_map(|(of, all)| all.iter().map(move |it| (of, &it.1))));
    let ids: HashSet<_> =
        known.filter(|(of, it)| of.0 == thing && it.stands).flat_map(|(_, it)| it.was.iter().map(|it| it.0)).collect();
    if ids.is_empty() {
        return;
    }
    let reads = |all: &Doc| ids.iter().map(|id| (*id, all.shape(*id).cloned())).collect::<HashMap<_, _>>();
    let now = super::live(nova, thing, reads).unwrap_or_else(|| reads(&Doc::new(all.clone())));
    let keeps = |of: &Of, it: &Took| {
        of.0 != thing || !it.stands || it.was.iter().any(|(id, was)| now.get(id).is_some_and(|now| now != was))
    };
    let its = nova.quiet::<Proposals>();
    its.took.retain(|of, it| keeps(of, it));
    its.drew.retain(|of, them| {
        them.retain(|it| keeps(of, &it.1));
        !them.is_empty()
    });
}

/// An agent drew this by itself.
pub fn drew(nova: &mut Nova, of: Of, it: &Drew, wrote: Touches, all: &Snapshot) {
    undoes_none(nova, of.0, all);
    let Some(took) = Took::new(wrote, Some(true)) else { return };
    let did = match it.did {
        Drawn::Added => "added",
        Drawn::Changed => "changed",
        Drawn::Removed => "removed",
        Drawn::Shown | Drawn::Proposed => return,
    };
    let its = nova.quiet::<Proposals>().drew.entry(of).or_default();
    its.push_back((format!("{did} {}", it.name), took));
    its.drain(..its.len().saturating_sub(DREW));
}

pub fn leaves(nova: &mut Nova, thing: ThingId) {
    let Some(it) = nova.see::<Proposals>().all.get(&thing).cloned() else { return };
    changes(nova, |all| {
        all.all.remove(&thing);
        all.became.insert((thing, it.by), Became::Left);
        all.left = Some((thing, it));
    });
    nova.tell_undo("Change discarded", |n| {
        changes(n, |all| {
            if let Some((thing, it)) = all.left.take() {
                all.forgets((thing, it.by));
                all.all.entry(thing).or_insert(it);
            }
        });
    });
}

/// For the talk that drew or proposed them, also when the drawing is nowhere in sight. One for each drawing.
pub fn became(nova: &Nova, talk: ThingId) -> Vec<Along> {
    let its = nova.see::<Proposals>();
    let mut all: Vec<_> = its.became.keys().chain(its.drew.keys()).filter(|it| it.1 == talk).map(|it| it.0).collect();
    all.sort_by_key(|it| it.0);
    all.dedup();
    all.into_iter()
        .filter_map(|from| {
            let name = &nova.desk.thing(from)?.name;
            let (mut says, mut tells) = (vec![], vec![]);
            if let Some(it) = its.became.get(&(from, talk)) {
                let (short, long) = match it {
                    Became::Taken => ("applied", "was taken"),
                    Became::Undone => ("undone", "was taken and then undone, so nothing of it is there"),
                    Became::Left => ("discarded", "was left, so the drawing stays as it was"),
                    Became::Lost => ("no longer applies", "did not fit the drawing any more and is gone"),
                };
                says.push(format!("Change {short}"));
                tells.push(format!("Your change for the drawing \"{name}\" {long}."));
            }
            let drew = its.drew.get(&(from, talk)).into_iter().flatten().filter(|it| it.1.is_news());
            let (again, undone): (Vec<_>, Vec<_>) = drew.partition(|it| it.1.stands);
            for (them, short, long) in [
                (undone, "undone", "The person undid what you drew yourself on"),
                (again, "back", "The person brought back what you drew yourself on"),
            ] {
                if !them.is_empty() {
                    let what = them.iter().map(|it| it.0.as_str()).collect::<Vec<_>>().join("; ");
                    says.push(format!("Steps {short}"));
                    tells.push(format!("{long} the drawing \"{name}\": you {what}."));
                }
            }
            let (says, tells) = (says.join(", "), tells.join(" "));
            (!says.is_empty()).then_some(Along {
                from,
                says,
                tells,
                points: false,
                shapes: vec![],
                only: false,
                letter: None,
            })
        })
        .collect()
}

/// The agent heard it, or does not have to.
pub fn told(nova: &mut Nova, thing: ThingId, talk: ThingId) {
    let of = (thing, talk);
    if let Some(all) = nova.quiet::<Proposals>().drew.get_mut(&of) {
        all.iter_mut().for_each(|it| it.1.heard = Some(it.1.stands));
        nova.my::<Proposals>();
    }
    if nova.see::<Proposals>().became.contains_key(&of) {
        changes(nova, |all| all.heard(of));
    }
}

/// Over the box of the talk that proposes it, also when the drawing is nowhere in sight.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, talk: ThingId) -> NodeId {
    let all = &nova.see::<Proposals>().all;
    let mut all: Vec<_> =
        all.iter().filter(|(_, it)| it.by == talk).filter_map(|(id, it)| Some((nova.desk.thing(*id)?, it))).collect();
    all.sort_by_key(|(thing, _)| thing.id.0);
    let seen = |id: ThingId| nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(id)).is_some());
    ui!(retain doc, at =>
        <div class="also-place">
            for (thing, name, what) in all.iter().map(|(thing, it)| (thing.id, thing.name.clone(), it.name.clone())), key = thing.0 {
                <div class="also">
                    <span class="also-on">{format!("Suggested change to {name}")}</span>
                    <span class="also-says fades" title={what.clone()}>{&what}</span>
                    if !seen(thing) { <button class="act bare" aria-label={format!("Show the change to {name}")} on:click={press(move |n| n.act(|d| d.view_beside(talk, View::Thing(thing))))}>"Show"</button> }
                    <button id={format!("take-{thing}")} class="act bare" aria-label={format!("Apply the change to {name}")} on:click={press(move |n| { takes(n, thing); n.focus_box(); })}>"Apply"</button>
                    <button id={format!("leave-{thing}")} class="act bare" aria-label={format!("Discard the change to {name}")} on:click={press(move |n| { leaves(n, thing); n.focus_box(); })}>"Discard"</button>
                </div>
            }
            {|doc: &mut Document, at| super::strays::line(doc, at, nova, talk)}
        </div>
    )
}
