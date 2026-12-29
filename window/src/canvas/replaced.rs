//! What an agent clears from a drawing: what is on a frame that it replaces, or shapes that it takes away. What agents drew they
//! may clear, what the person drew, changed or brought back only with their yes. What went lies in Nova's own folder, so that
//! one press brings it back, also after a restart.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use nova_model::ThingId;
use nova_model::tools::Drew;
use serde::{Deserialize, Serialize};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Editor, Measure};
use stencil_canvas::model::{Color, Id, Kind, Route, Shape, Snapshot};
use stencil_math::DVec2;
use uuid::Uuid;

use super::agent::{self, Made};
use super::settle::{self, Placed};
use super::sketch::Touches;
use super::{differs, frames, luck, shape_of};
use crate::nova::Nova;
use crate::press::hand;

/// Their names among what the window keeps. Each drawing has one of the first.
const DREW: &str = "drawn-by-agents-";
const WENT: &str = "cleared-by-agents";
/// So many can be brought back, over all drawings.
const KEPT: usize = 24;
/// So many shapes of one drawing are known as drawn by an agent. Of what is forgotten the person is asked.
const KNOWN: usize = 5_000;
/// Of more drawings than this those that are nowhere any more are forgotten.
const DRAWINGS: usize = 64;

/// What one ask cleared, or what a press took away for it.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Gone {
    /// What went, with its pictures.
    is: Snapshot,
    /// The frames that were cleared and stand there still, with their line and their name, as they were.
    frames: Vec<Shape>,
    /// The others that it lay on, as they were.
    homes: Vec<Shape>,
    /// What came for it, beside what is on those frames.
    came: Vec<Id>,
    /// What of it lay on or over what, as somebody had it.
    over: Vec<(Id, Id)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Went {
    page: ThingId,
    /// The ask that cleared it. The line in the talk knows it by that.
    id: Uuid,
    gone: Gone,
    /// It was brought back, and the later one lies here.
    back: bool,
}

#[derive(Default)]
pub struct Replaced {
    /// Of each drawing, how each shape looked when an agent had drawn it.
    drew: HashMap<ThingId, HashMap<Id, u64>>,
    went: VecDeque<Went>,
}

impl Replaced {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        for (name, bytes) in kept {
            if name == WENT {
                self.went = serde_json::from_slice(bytes).unwrap_or_default();
            } else if let Some(page) = name.strip_prefix(DREW).and_then(|it| it.parse().ok()) {
                let its: Vec<(Id, u64)> = serde_json::from_slice(bytes).unwrap_or_default();
                self.drew.insert(ThingId(page), its.into_iter().collect());
            }
        }
    }
}

/// Another number when somebody changed it. An arrow follows its shapes with each of its corners, or Nova finds its spots and
/// corners, the name of a frame follows its corner, and the kit gives a box the height of its words and those a colour that can
/// be read: that is nobody.
fn looks(it: &Shape) -> u64 {
    let mut is = it.clone();
    match &mut is.kind {
        Kind::Arrow(it) => {
            if settle::is_led(it) {
                (it.route, it.bend) = (Route::Straight, None);
                it.waypoints.clear();
            }
            for end in [&mut it.start.bind, &mut it.end.bind].into_iter().flatten().filter(|it| settle::is_aimed(it)) {
                end.anchor = DVec2::splat(0.5);
            }
            let ends = [&mut it.start.point, &mut it.end.point].into_iter();
            ends.chain(&mut it.waypoints).chain(&mut it.bend).for_each(|it| *it = DVec2::ZERO);
            (is.x, is.y) = (0.0, 0.0);
        }
        Kind::Text(it) => (it.w, it.h) = (0.0, 0.0),
        Kind::Geo(it) => (it.label.style.color, it.grown) = (Color::default(), DVec2::ZERO),
        Kind::Polygon(it) => (it.label.style.color, it.grown) = (Color::default(), DVec2::ZERO),
        _ => {}
    }
    if is.parent.is_some() || matches!(is.kind, Kind::Group) {
        (is.x, is.y) = (0.0, 0.0);
    }
    let mut hash = DefaultHasher::new();
    // Hundredths are not what somebody moved.
    [is.x * 10.0, is.y * 10.0, is.rotation * 100.0].map(|it| it.round() as i64).hash(&mut hash);
    (is.opacity.to_bits(), is.locked).hash(&mut hash);
    serde_json::to_string(&is.kind).unwrap_or_default().hash(&mut hash);
    hash.finish()
}

/// An agent just drew these.
pub fn drew(nova: &mut Nova, page: ThingId, wrote: &Touches, all: &Snapshot) {
    if wrote.is_empty() {
        return;
    }
    let its = nova.quiet::<Replaced>().drew.entry(page).or_default();
    let there: HashMap<_, _> = all.shapes.iter().map(|it| (it.id, it)).collect();
    its.retain(|id, _| there.contains_key(id));
    for (id, was, _) in wrote {
        // What the person drew stays theirs, also when an agent changes it.
        let own = was.as_ref().is_none_or(|it| its.get(id) == Some(&looks(it)));
        match there.get(id).filter(|_| own && (its.len() < KNOWN || its.contains_key(id))) {
            Some(it) => _ = its.insert(*id, looks(it)),
            None => _ = its.remove(id),
        }
    }
    keeps_drew(nova, page);
    if nova.see::<Replaced>().drew.len() > DRAWINGS {
        let known = nova.see::<Replaced>().drew.keys().copied();
        let lost: Vec<_> = known.filter(|it| nova.desk.thing(*it).is_none()).collect();
        for page in lost {
            nova.quiet::<Replaced>().drew.remove(&page);
            keeps_drew(nova, page);
        }
    }
}

fn keeps_drew(nova: &Nova, page: ThingId) {
    let its: Vec<_> = nova.see::<Replaced>().drew.get(&page).into_iter().flatten().collect();
    nova.keep(&format!("{DREW}{}", page.0), (!its.is_empty()).then(|| serde_json::to_vec(&its).ok()).flatten());
}

fn keeps_went(nova: &Nova) {
    let went = &nova.see::<Replaced>().went;
    nova.keep(WENT, (!went.is_empty()).then(|| serde_json::to_vec(went).ok()).flatten());
}

/// An agent drew it, and nobody changed it or brought it back since.
pub fn is_agents(nova: &Nova, page: ThingId, it: &Shape) -> bool {
    nova.see::<Replaced>().drew.get(&page).is_some_and(|known| known.get(&it.id) == Some(&looks(it)))
}

/// All on it that came from agents, also what the person changed since.
pub fn from_agents(nova: &Nova, page: ThingId) -> HashSet<Id> {
    nova.see::<Replaced>().drew.get(&page).into_iter().flat_map(HashMap::keys).copied().collect()
}

/// Whether something went that the person drew, changed or brought back.
pub fn is_theirs(nova: &Nova, page: ThingId, wrote: &Touches) -> bool {
    let went = wrote.iter().filter(|it| it.2.is_none()).filter_map(|it| it.1.as_ref());
    went.filter(|it| !matches!(it.kind, Kind::Group)).any(|it| !is_agents(nova, page, it))
}

/// An agent cleared this with one ask.
pub fn went(nova: &mut Nova, page: ThingId, id: Uuid, gone: Option<Gone>) {
    let Some(gone) = gone else { return };
    let its = &mut nova.my::<Replaced>().went;
    its.push_back(Went { page, id, gone, back: false });
    let over = its.len().saturating_sub(KEPT);
    its.drain(..over);
    keeps_went(nova);
}

/// It, and all that is in it.
fn whole(all: &Doc, id: Id) -> Vec<Id> {
    [id].into_iter().chain(all.children(Some(id)).iter().flat_map(|it| whole(all, *it))).collect()
}

/// These, with their pictures.
fn with_pictures(all: &Doc, shapes: Vec<Shape>) -> Snapshot {
    let its = shapes.iter().filter_map(|it| if let Kind::Image(it) = &it.kind { Some(it.asset) } else { None });
    let assets = its.collect::<HashSet<_>>().into_iter().filter_map(|it| all.asset(it).cloned()).collect();
    Snapshot { shapes, assets, ..Snapshot::default() }
}

impl Gone {
    /// What went with these steps, or nothing. `cleared`: frames that stand there for what is new. `came`: all that is new.
    pub fn new(all: &Doc, wrote: &Touches, cleared: &[Id], came: &[Id], over: Vec<(Id, Id)>) -> Option<Self> {
        let went: Vec<_> = wrote.iter().filter(|it| it.2.is_none()).filter_map(|it| it.1.clone()).collect();
        let was = |id: Id| wrote.iter().find(|it| it.0 == id).map_or_else(|| all.shape(id).cloned(), |it| it.1.clone());
        let as_they_were = |its: &[Id]| its.iter().flat_map(|it| whole(all, *it)).filter_map(was).collect();
        let there = |its: &[Id]| its.iter().copied().filter(|it| all.shape(*it).is_some()).collect::<Vec<_>>();
        let mut homes: Vec<_> = over.iter().map(|it| it.1).filter(|it| frames::of(all, *it).is_some()).collect();
        homes.sort_unstable();
        homes.dedup();
        homes.retain(|it| !cleared.contains(it));
        let (frames, homes, came) = (as_they_were(&there(cleared)), as_they_were(&homes), there(came));
        (!went.is_empty()).then(|| Self { is: with_pictures(all, went), frames, homes, came, over })
    }
}

/// What went stands there again as it was, and what took its place goes. The kit has no step for shapes that keep their ids, and
/// without those no arrow would hold on to them.
fn again(it: &mut Editor, m: &mut dyn Measure, gone: &Gone) -> Result<Made, String> {
    let (now, doc) = (it.doc().snapshot(), it.doc());
    if gone.is.shapes.iter().any(|it| doc.shape(it.id).is_some()) {
        return Err("It is there already.".into());
    }
    let shapes = [&gone.is.shapes[..], &gone.frames[..]].concat();
    let alone = |shapes: Vec<Shape>| Doc::new(Snapshot { shapes, ..Snapshot::default() });
    let (before, lay) = (alone(shapes.clone()), alone([&shapes[..], &gone.homes[..]].concat()));
    // Its frames may be somewhere else by now, and what was on them goes there, with the smallest that has it.
    let (mut its, mut by) = (frames::all(&lay), HashMap::new());
    its.sort_by(|a, b| (b.lies.w * b.lies.h).total_cmp(&(a.lies.w * a.lies.h)));
    for (was, is) in its.iter().filter_map(|it| Some((it, frames::of(doc, it.id)?))) {
        let on = frames::on(&lay, was.id).into_iter().chain([was.id]);
        by.extend(on.map(|it| (it, is.lies.origin() - was.lies.origin())));
    }
    let stood: Vec<_> = gone.frames.iter().map(|it| it.id).filter(|it| frames::of(doc, *it).is_some()).collect();
    let came = gone.came.iter().filter(|it| doc.shape(**it).is_some() && !stood.contains(it));
    let frames = stood.iter().chain(came.clone()).filter(|it| frames::of(doc, **it).is_some());
    let mut goes: Vec<_> = frames.flat_map(|it| frames::on(doc, *it)).chain(came.copied()).collect();
    goes.extend(settle::lead_to(doc, &goes));
    goes.retain(|it| !stood.contains(it));
    let goes = [&stood[..], &goes[..]].concat();
    let lies = Placed::of(doc, &goes, &stood);

    let mut then = now.clone();
    let goes: HashSet<_> = goes.iter().flat_map(|it| whole(doc, *it)).collect();
    then.shapes.retain(|it| !goes.contains(&it.id));
    then.shapes.extend(shapes.into_iter().map(|mut it| {
        let by = by.get(&it.id).copied().unwrap_or(DVec2::ZERO);
        (it.x, it.y) = (it.x + by.x, it.y + by.y);
        it
    }));
    then.assets.extend(gone.is.assets.iter().filter(|it| doc.asset(it.id).is_none()).cloned());
    let there: HashSet<_> = then.shapes.iter().map(|it| it.id).collect();
    for it in &mut then.shapes {
        let Kind::Arrow(it) = &mut it.kind else { continue };
        for end in [&mut it.start, &mut it.end] {
            end.bind = end.bind.filter(|it| there.contains(&it.target));
        }
    }
    // Somebody may have drawn there meanwhile. What those frames lie over now is as somebody has it, too.
    let mut all = Editor::new(then, luck());
    let mut placed = Placed::again(&before, all.doc(), &stood, &[&gone.over[..], &lies.lay_over(doc)[..]].concat());
    let mut step = all.batch(&mut *m);
    placed.touches(&mut step);
    placed.settles(&mut step)?;
    std::mem::forget(step);
    settle::leads(&mut all, m, &placed, &[]);

    let change = differs(&now, &all.doc().snapshot());
    let of = |doc: &Doc, id: Id| doc.shape(id).cloned();
    let wrote: Touches =
        change.ops.iter().filter_map(shape_of).map(|id| (id, of(doc, id), of(all.doc(), id))).collect();
    let ids: Vec<_> = before.children(None).iter().copied().filter(|it| !stood.contains(it)).collect();
    // The next press takes it away in the same way.
    let back = Gone::new(all.doc(), &wrote, &stood, &ids, lies.lay_over(all.doc()));
    it.receive(&change);
    Ok(Made::again([stood, ids].concat(), wrote, back))
}

/// What the line in the talk offers for what was drawn there: the words on its button.
pub fn offers(nova: &Nova, page: ThingId, it: &Drew) -> Option<&'static str> {
    let mut its = nova.see::<Replaced>().went.iter();
    let went = its.find(|one| one.page == page && Some(one.id) == it.went)?;
    // Undone, or the person drew it again.
    let there = |all: &Doc| went.gone.is.shapes.iter().any(|it| all.shape(it.id).is_some());
    let there = super::live(nova, page, there) == Some(true);
    (!there).then_some(if went.back { "Take the new one" } else { "Bring back" })
}

/// Both change places, so that the same press leads back.
pub fn swaps(nova: &mut Nova, page: ThingId, id: Uuid) {
    let its = &nova.see::<Replaced>().went;
    let Some(it) = its.iter().find(|it| it.page == page && it.id == id).cloned() else { return };
    nova.later(move |doc, nova| {
        let done = agent::works(doc, nova, page, |all, m| again(all, m, &it.gone));
        hand(doc, move |n| match done {
            Ok(done) => {
                let all = n.my::<Replaced>();
                if let Some(at) = all.went.iter().position(|one| one.page == page && one.id == id) {
                    match done.gone {
                        Some(gone) => (all.went[at].gone, all.went[at].back) = (gone, !it.back),
                        None => _ = all.went.remove(at),
                    }
                }
                // What somebody brought back is theirs. What was there all the while is whose it was.
                if let Some(known) = all.drew.get_mut(&page) {
                    done.wrote.iter().filter(|it| it.1.is_none()).for_each(|it| _ = known.remove(&it.0));
                }
                keeps_went(n);
                keeps_drew(n, page);
            }
            Err(why) => n.tell(format!("It cannot be brought back. {why}")),
        });
    });
}
