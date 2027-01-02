//! The page of a plan. One writes in it as in any page: a press into a sentence changes it, Enter makes a step, an empty
//! one goes away. What was written goes to the desk when its place is left, and after a pause.

#[cfg(test)]
mod calm_tests;
mod comes;
mod glass;
pub mod near;
mod pull;
#[cfg(test)]
mod same_tests;
pub mod strokes;
#[cfg(test)]
mod tests;
mod view;

pub use comes::{Dismissed, actions, aside, changed, draw as comes, named, offered, put_off, stands, start_id, way};
pub use glass::list;
pub use view::{Page, SHEET, page_id, reads};

use std::collections::{HashMap, HashSet};

use nova_desk::{Far, View};
use nova_model::{
    StepId, ThingId, called,
    plans::{By, DoPlan, Plan, Set, State, Step},
};
use stencil_ui::{Document, NodeId, ScrollBlock};

use crate::nova::Nova;
use crate::panes;
use crate::signs::Stands;
use crate::talk::sees;

/// Words that stand still for so long are handed on, also when one is still in them.
const PAUSE: f64 = 1.2;

/// A place on the page where one can write.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Field {
    Title,
    Why,
    Step(StepId),
    /// What tells that this step is done.
    Done(StepId),
    /// Where it works, in the glass of the step.
    Folder(StepId),
    /// The empty line that becomes a step.
    New,
}

/// Where the empty line stands.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Place {
    #[default]
    End,
    Top,
    Behind(StepId),
}

struct Writing {
    /// It stays the same when the empty line becomes a step, so that whoever writes there writes on.
    key: u32,
    text: String,
    /// As the desk has it.
    told: String,
}

#[derive(Default)]
struct Sheet {
    lines: HashMap<Field, Writing>,
    new: Place,
    /// Where one writes.
    at: Option<u32>,
    /// That step stood with what is done when one began.
    past: bool,
}

#[derive(Default)]
pub struct Plans {
    pages: HashMap<ThingId, Sheet>,
    count: u32,
    /// The words that were typed last, and since when they stand still.
    still: Option<(ThingId, u32, f64)>,
    /// The step whose glass shows the others that it could come after.
    others: bool,
    /// The step whose glass is open, and whether it stood with what is done then.
    glass: Option<(ThingId, StepId, bool)>,
    /// What the keyboard goes back to when a glass closes.
    back: Option<String>,
    held: Option<pull::Held>,
    /// The steps that show all of their words, and what tells that they are done.
    open: HashSet<StepId>,
    /// The lists that show what is done, step by step.
    done: HashSet<ThingId>,
    /// The step of an agent's list that shows all of its words, and these. It has no other name, and its place can be another's.
    opened: Option<(ThingId, usize, String)>,
    /// The plans that say all of what they are for.
    whole: HashSet<ThingId>,
    /// Where the person writes one of their own, also while the agent keeps a list for itself.
    writes: HashSet<ThingId>,
    /// The one that Undo brings back.
    removed: Option<ThingId>,
    sides: Sides,
}

/// When a plan may come to the side of its talk by itself.
#[derive(Default)]
struct Sides {
    /// The sessions that one already saw in the last picture.
    seen: Vec<ThingId>,
    /// Where the person has just sent something.
    sent: Option<ThingId>,
    /// One came for this picture.
    came: bool,
}

/// Before the first letter, behind the last, or before this byte.
#[derive(Clone, Copy)]
enum Caret {
    Start,
    End,
    At(usize),
}

impl Plans {
    fn line(&self, thing: ThingId, field: Field) -> Option<&Writing> {
        self.pages.get(&thing)?.lines.get(&field)
    }

    /// What the line with this key is now.
    fn field(&self, thing: ThingId, key: u32) -> Option<Field> {
        self.pages.get(&thing)?.lines.iter().find(|(_, line)| line.key == key).map(|(field, _)| *field)
    }

    fn at(&self, thing: ThingId) -> Option<Field> {
        self.field(thing, self.pages.get(&thing)?.at?)
    }

    fn writing(&mut self, text: &str) -> Writing {
        self.count += 1;
        Writing { key: self.count, text: text.into(), told: text.into() }
    }

    /// The node that has the keyboard when nobody writes on the page.
    pub fn rests(&self, doc: &Document, thing: ThingId) -> String {
        let Some(back) = self.back.clone() else { return page_id(thing) };
        let all = [back, done_id(thing)];
        // The step can stand with what is done by now, or be gone.
        all.into_iter().find(|it| doc.get_element_by_id(it).is_some()).unwrap_or_else(|| page_id(thing))
    }
}

/// The line that says how many steps are done.
fn done_id(thing: ThingId) -> String {
    format!("done-{thing}")
}

/// Draws what has steps in it. A step that ends gets another row, or none while what is done is folded. Then the keyboard is at
/// the new one, or at the line that the step is behind now.
fn keeps_keys(doc: &mut Document, at: NodeId, thing: ThingId, draws: impl FnOnce(&mut Document)) {
    let within = |doc: &Document, it: NodeId| doc.inclusive_ancestors(it).any(|it| it == at);
    let was = doc.focused().filter(|it| within(doc, *it));
    let name = was.and_then(|it| Some(doc.attr(it, "id")?.text()?.into_owned()));
    draws(doc);
    if was.is_none() || doc.focused().is_some() {
        return;
    }
    let all = name.into_iter().chain([done_id(thing), page_id(thing)]);
    let to = all.filter_map(|it| doc.get_element_by_id(&it)).find(|it| within(doc, *it));
    if let Some(to) = to {
        doc.focus(to);
    }
}

pub fn field_id(key: u32) -> String {
    format!("writes-{key}")
}

/// The page comes beside its thread, with the keyboard.
pub fn open(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| {
        d.go(View::Plan(thing));
        d.go(View::Plan(thing));
    });
    let plans = nova.my::<Plans>();
    plans.back = None;
    plans.writes.insert(thing);
    if nova.desk.plan(thing).is_some() {
        nova.focus_box();
    } else {
        fill(nova, thing);
        to(nova, thing, Field::Title, Caret::End);
    }
}

/// It stands beside its thread, where one sees it: a tab can have more than the window has room for.
pub fn beside(nova: &Nova, thing: ThingId) -> bool {
    let view = View::Plan(thing);
    nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|it| it.view == view)) && sees::in_sight(nova, view)
}

/// What stands at the side of this session is the list that its agent keeps for itself, or that is still on its way. Else it is
/// a plan of Nova's, with its fields.
pub fn is_list(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.plan(thing).is_none()
        && !nova.see::<Plans>().writes.contains(&thing)
        && (nova.desk.list_of(thing).is_some() || nova.desk.list_comes(thing))
}

/// One reads at the side what goes on, so nothing else says it. `page`: it goes on by a plan of Nova's.
pub fn says(nova: &Nova, thing: ThingId, page: bool) -> bool {
    beside(nova, thing) && page != is_list(nova, thing)
}

/// From the line over the box: at the right side of its talk where there is room. Else what it opened before, and also where the
/// person writes a plan of their own at the side.
pub fn show(nova: &mut Nova, thing: ThingId, line: String) {
    let page = nova.desk.doing(thing).is_some_and(|it| it.page);
    if panes::has_side_of(nova, thing) && (page || !beside(nova, thing)) {
        nova.act(|d| d.plan_beside(thing));
        nova.focus_box();
    } else if page {
        open(nova, thing);
    } else {
        list(nova, thing, line);
    }
}

/// The next one comes to the side by itself, when the person comes to that session or sends something there. In between it would
/// push the words aside that they read.
fn follows(nova: &mut Nova) {
    let shown: Vec<ThingId> =
        nova.desk.tab().map_or(vec![], |tab| tab.panes()).iter().filter_map(|it| it.view.thing()).collect();
    let was = std::mem::take(&mut nova.quiet::<Plans>().sides);
    let sent = |it: &ThingId| was.sent == Some(*it);
    let wants = |it: &ThingId| {
        (sent(it) || !was.seen.contains(it)) && nova.desk.wants_plan(*it) || sent(it) && nova.desk.left_list(*it)
    };
    let follow = nova.desk.plans_follow();
    let new: Vec<ThingId> = shown.iter().copied().filter(|it| follow && wants(it)).collect();
    // What is not loaded yet was not seen, and a new session has nothing to load.
    let known = |it: &ThingId| was.seen.contains(it) || nova.desk.thing(*it).is_none() || nova.desk.around(*it).loaded;
    let seen = shown.iter().copied().filter(known).collect();
    let mut came = false;
    for thing in new {
        // One after the other: the room that the first takes is no longer there for the next.
        if panes::has_side_of(nova, thing) {
            nova.act(|d| d.plan_follows(thing));
            came = true;
        }
    }
    nova.quiet::<Plans>().sides = Sides { seen, sent: None, came };
}

/// The person sent something in this session.
pub fn sent(nova: &mut Nova, thing: ThingId) {
    nova.quiet::<Plans>().sides.sent = Some(thing);
}

/// One came to the side by itself for this picture, and stands there without a movement.
pub fn came(nova: &Nova) -> bool {
    nova.see::<Plans>().sides.came
}

/// There is more in this step than its name.
fn folds(step: &Step) -> bool {
    !step.done_when.is_empty() || is_long(step)
}

fn is_long(step: &Step) -> bool {
    called(&step.words) != step.words.trim()
}

/// Shows all of a step, or its name again.
fn unfold(nova: &mut Nova, step: StepId) {
    let open = &mut nova.my::<Plans>().open;
    if !open.remove(&step) {
        open.insert(step);
    }
}

/// It stands with what is done, in one line that one can open. Not where there is still something to decide. The one that
/// somebody writes in or has in the hand, and the one whose glass is open, stays where it was: its row would take the keyboard
/// along, and the glass.
fn is_past(nova: &Nova, it: &Plan, step: &Step) -> bool {
    let plans = nova.see::<Plans>();
    if let Some(held) = plans.held.filter(|held| held.step == step.id) {
        return held.past;
    }
    if let Some((.., past)) = plans.glass.filter(|(_, at, _)| *at == step.id) {
        return past;
    }
    if matches!(plans.at(it.thing), Some(Field::Step(at) | Field::Done(at)) if at == step.id) {
        return plans.pages.get(&it.thing).is_some_and(|page| page.past);
    }
    step.state == State::Done
        && step.wishes.is_empty()
        && step.old.is_none()
        // With the last step those that one sees there stay where they are.
        && (plans.done.contains(&it.thing) || !it.over())
}

/// One sees it there, because what is done is open.
fn stands_past(nova: &Nova, thing: ThingId, step: StepId) -> bool {
    nova.see::<Plans>().done.contains(&thing)
        && nova.desk.plan(thing).is_some_and(|it| it.step(step).is_some_and(|step| is_past(nova, it, step)))
}

/// Every place of the page from the top to the end, as it is read: what is done comes first, when one opened that.
fn fields(nova: &Nova, thing: ThingId) -> Vec<Field> {
    let plans = nova.see::<Plans>();
    let place = plans.pages.get(&thing).map_or(Place::End, |page| page.new);
    let at = plans.at(thing);
    let (mut all, mut left) = (vec![Field::Title, Field::Why], vec![]);
    if place == Place::Top {
        left.push(Field::New);
    }
    for (it, step) in nova.desk.plan(thing).into_iter().flat_map(|it| it.steps.iter().map(move |step| (it, step))) {
        let is_past = is_past(nova, it, step);
        let to = if is_past { &mut all } else { &mut left };
        if !is_past || plans.done.contains(&thing) {
            to.push(Field::Step(step.id));
            // One only reads what is proposed.
            if step.proposed() {
                continue;
            }
            if !step.done_when.is_empty() && plans.open.contains(&step.id) || at == Some(Field::Done(step.id)) {
                to.push(Field::Done(step.id));
            }
        }
        if place == Place::Behind(step.id) {
            left.push(Field::New);
        }
    }
    if !left.contains(&Field::New) {
        left.push(Field::New);
    }
    all.extend(left);
    all
}

/// What the desk has there. Nothing: there is no such place any more.
fn words(it: Option<&Plan>, field: Field) -> Option<&str> {
    match field {
        Field::Title => Some(it.map_or("", |it| &it.title)),
        Field::Why => Some(it.map_or("", |it| &it.why)),
        Field::Step(id) => it?.step(id).map(|step| &*step.words),
        Field::Done(id) => it?.step(id).map(|step| &*step.done_when),
        Field::Folder(id) => it?.step(id).map(|step| &*step.folder),
        Field::New => Some(""),
    }
}

/// Before each picture. Gives when words that stand still are handed on.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    comes::turn(nova);
    follows(nova);
    let of = |view| if let View::Plan(thing) = view { Some(thing) } else { None };
    let shown: Vec<ThingId> =
        nova.desk.tab().map_or(vec![], |tab| tab.panes().iter().filter_map(|p| of(p.view)).collect());
    for thing in shown.iter().copied().filter(|it| is_list(nova, *it) && nova.desk.seeks_list(*it)).collect::<Vec<_>>()
    {
        nova.act(|d| d.seek_list(thing));
    }
    let gone: Vec<ThingId> = nova.see::<Plans>().pages.keys().copied().filter(|it| !shown.contains(it)).collect();
    for thing in gone {
        hand_on_page(nova, thing);
        let plans = nova.my::<Plans>();
        plans.pages.remove(&thing);
        plans.writes.remove(&thing);
    }
    if let Some((thing, step, _)) = nova.see::<Plans>().glass.filter(|_| !nova.is_open(glass::STEP)) {
        // What was typed in it counts.
        hand_on(nova, thing, Field::Folder(step), true);
        let plans = nova.my::<Plans>();
        (plans.glass, plans.others) = (None, false);
    }
    let due = nova.see::<Plans>().still.map(|(thing, key, since)| (thing, key, since + PAUSE));
    let due = match due {
        Some((thing, key, at)) if nova.clock >= at => {
            nova.my::<Plans>().still = None;
            // What is at work hears of others only when the person tells it.
            if let Some(field) = nova.see::<Plans>().field(thing, key) {
                hand_on(nova, thing, field, false);
            }
            None
        }
        due => due.map(|it| it.2),
    };
    shown.into_iter().for_each(|thing| fill(nova, thing));
    due
}

/// Every place has the words of the desk, but for those that somebody writes in.
fn fill(nova: &mut Nova, thing: ThingId) {
    let it = nova.desk.plan(thing);
    let mut all = vec![Field::Title, Field::Why, Field::New];
    let steps = it.into_iter().flat_map(|it| &it.steps);
    all.extend(steps.flat_map(|step| [Field::Step(step.id), Field::Done(step.id), Field::Folder(step.id)]));
    let page = nova.see::<Plans>().pages.get(&thing);
    let stale = |field: &Field| {
        let now = words(it, *field).unwrap_or("");
        page.and_then(|page| page.lines.get(field))
            .is_none_or(|line| line.told != now && line.text.trim() == line.told.trim())
    };
    let gone: Vec<Field> =
        page.map_or(vec![], |page| page.lines.keys().copied().filter(|it| !all.contains(it)).collect());
    let lost = matches!(page.map(|page| page.new), Some(Place::Behind(id)) if !all.contains(&Field::Step(id)));
    let stale: Vec<(Field, String)> =
        all.iter().copied().filter(stale).map(|field| (field, words(it, field).unwrap_or("").into())).collect();
    // Nothing is touched when nothing is different: whoever touches it is drawn again.
    for field in gone {
        // Its words are not lost: the desk puts them into the box.
        hand_on(nova, thing, field, true);
        if let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) {
            page.lines.remove(&field);
        }
    }
    if lost && let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) {
        page.new = Place::End;
    }
    for (field, now) in stale {
        let plans = nova.my::<Plans>();
        let new = plans.writing(&now);
        let line = plans.pages.entry(thing).or_default().lines.entry(field).or_insert(new);
        (line.text, line.told) = (now.clone(), now);
    }
}

/// What was written there goes to the desk. `left`: nobody writes there any more, so an empty step goes away.
fn hand_on(nova: &mut Nova, thing: ThingId, field: Field, left: bool) {
    let same = |line: &Writing| line.text.trim() == line.told.trim();
    let Some(line) = nova.see::<Plans>().line(thing, field).filter(|line| !same(line)) else { return };
    let words = line.text.trim().to_string();
    if words.is_empty() && !left && matches!(field, Field::Step(_)) {
        return;
    }
    let last = nova.desk.plan(thing).and_then(|it| it.steps.last()).map(|step| step.id);
    let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) else { return };
    let Some(line) = page.lines.get_mut(&field) else { return };
    let was = std::mem::replace(&mut line.told, words.clone());
    let set = |step, set| DoPlan::Step { thing, step, set };
    let act = match field {
        Field::Title => DoPlan::Title { thing, title: words },
        Field::Why => DoPlan::Why { thing, why: words, was },
        Field::Done(step) => set(step, Set::DoneWhen { words, was }),
        Field::Folder(step) => set(step, Set::Folder(words)),
        Field::Step(step) if words.is_empty() => set(step, Set::Gone),
        Field::Step(step) => set(step, Set::Words { words, was }),
        Field::New => {
            let after = match std::mem::take(&mut page.new) {
                Place::End => last,
                Place::Top => None,
                Place::Behind(step) => Some(step),
            };
            let line = page.lines.remove(&Field::New);
            let step = nova.act(|d| d.new_step(thing, after, &words));
            if let (Some(line), Some(page)) = (line, nova.my::<Plans>().pages.get_mut(&thing)) {
                page.lines.insert(Field::Step(step), line);
            }
            return fill(nova, thing);
        }
    };
    nova.act(|d| d.do_plan(act));
}

fn hand_on_page(nova: &mut Nova, thing: ThingId) {
    let all: Vec<Field> =
        nova.see::<Plans>().pages.get(&thing).map_or(vec![], |page| page.lines.keys().copied().collect());
    all.into_iter().for_each(|field| hand_on(nova, thing, field, true));
}

/// Everything that was written, before something is done with the plan and before the window goes.
pub fn hand_on_all(nova: &mut Nova) {
    let all: Vec<ThingId> = nova.see::<Plans>().pages.keys().copied().collect();
    all.into_iter().for_each(|thing| hand_on_page(nova, thing));
}

fn typed(nova: &mut Nova, thing: ThingId, key: u32, text: String) {
    let clock = nova.clock;
    let plans = nova.my::<Plans>();
    if let Some(line) =
        plans.pages.get_mut(&thing).and_then(|page| page.lines.values_mut().find(|line| line.key == key))
    {
        line.text = text;
        plans.still = Some((thing, key, clock));
    }
}

/// The keyboard is in this line now, or in none of the page.
fn focus_is(nova: &mut Nova, thing: ThingId, key: Option<u32>) {
    let Some(page) = nova.see::<Plans>().pages.get(&thing) else { return };
    let was = page.at.filter(|was| Some(*was) != key);
    if page.at != key {
        let to = key.and_then(|key| nova.see::<Plans>().field(thing, key));
        let past = matches!(to, Some(Field::Step(step) | Field::Done(step)) if stands_past(nova, thing, step));
        if let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) {
            (page.at, page.past) = (key, past);
        }
        if key.is_some() {
            nova.my::<Plans>().back = None;
        }
        // It stays open when one leaves it: what one presses next must not move away under the pointer.
        if let Some(Field::Step(step) | Field::Done(step)) = to {
            nova.my::<Plans>().open.insert(step);
        }
    }
    let Some(field) = was.and_then(|was| nova.see::<Plans>().field(thing, was)) else { return };
    hand_on(nova, thing, field, true);
    if field == Field::New
        && let Some(page) = nova.my::<Plans>().pages.get_mut(&thing)
    {
        page.new = Place::End;
    }
}

/// The agent of the helper who does this step of the plan, and how that goes. Nobody: the session does it itself.
pub fn who_does(nova: &Nova, thing: ThingId, at: usize) -> Option<(&str, Stands)> {
    let step = nova.desk.plan(thing)?.real().nth(at)?;
    let agent = nova.desk.helps_with(thing, step)?;
    let held = step.thing.is_some_and(|it| nova.desk.waits_for_plan(it).is_some());
    Some((agent, if held { Stands::Limit } else { nova_desk::far(step).into() }))
}

/// The keyboard goes to this place.
fn to(nova: &mut Nova, thing: ThingId, field: Field, caret: Caret) {
    let Some(key) = nova.see::<Plans>().line(thing, field).map(|line| line.key) else { return };
    // An empty place shows only while one writes there.
    focus_is(nova, thing, Some(key));
    nova.later(move |doc, _| {
        let Some(node) = doc.get_element_by_id(&field_id(key)) else { return };
        doc.focus(node);
        let text = doc.input_value(node);
        let at = match caret {
            Caret::Start => 0,
            Caret::End => text.chars().count(),
            Caret::At(byte) => text.get(..byte).map_or(usize::MAX, |it| it.chars().count()),
        };
        doc.select_input_range(node, at, at);
        doc.scroll_into_view(node, ScrollBlock::Nearest);
    });
}

/// The empty line comes here, with the keyboard.
fn new_at(nova: &mut Nova, thing: ThingId, place: Place) {
    fill(nova, thing);
    if let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) {
        page.new = place;
    }
    let Some(key) = nova.see::<Plans>().line(thing, Field::New).map(|line| line.key) else { return };
    if nova.see::<Plans>().pages.get(&thing).is_some_and(|page| page.at == Some(key)) {
        return;
    }
    to(nova, thing, Field::New, Caret::End);
    if let Some(page) = nova.my::<Plans>().pages.get_mut(&thing) {
        page.new = place;
    }
}

pub fn start(nova: &mut Nova, thing: ThingId, rev: nova_model::Rev) {
    if !nova.desk.plan(thing).is_some_and(|it| it.rev == rev) {
        nova.tell("The plan changed. Look again");
        return;
    }
    hand_on_all(nova);
    nova.act(|d| d.start_plan(thing));
    // The button is gone now.
    home(nova, thing);
}

/// The keyboard is on the page and in no line of it.
fn home(nova: &mut Nova, thing: ThingId) {
    nova.my::<Plans>().back = None;
    nova.focus_on(page_id(thing), None);
}

/// What is only proposed stands there to be read.
fn only_read(nova: &Nova, thing: ThingId, field: Field) -> bool {
    let Field::Step(id) = field else { return false };
    nova.desk.plan(thing).and_then(|it| it.step(id)).is_some_and(Step::proposed)
}

/// To the place above or below.
fn step_to(nova: &mut Nova, thing: ThingId, field: Field, down: bool) {
    let mut all = fields(nova, thing);
    all.retain(|it| !only_read(nova, thing, *it));
    let Some(at) = all.iter().position(|it| *it == field) else { return };
    let next = if down { all.get(at + 1) } else { at.checked_sub(1).and_then(|at| all.get(at)) };
    if let Some(next) = next {
        to(nova, thing, *next, if down { Caret::Start } else { Caret::End });
    }
}

/// What stands behind the caret becomes a step of its own.
fn enter(nova: &mut Nova, thing: ThingId, key: u32, from: usize, until: usize) {
    let Some(field) = nova.see::<Plans>().field(thing, key) else { return };
    match field {
        Field::Title => to(nova, thing, Field::Why, Caret::End),
        Field::Why => step_to(nova, thing, field, true),
        Field::Done(step) => new_at(nova, thing, Place::Behind(step)),
        Field::Folder(_) => {
            hand_on(nova, thing, field, true);
            nova.shut();
        }
        Field::New => {
            if nova.see::<Plans>().line(thing, field).is_none_or(|line| line.text.trim().is_empty()) {
                return;
            }
            hand_on(nova, thing, field, true);
            if let Some(Field::Step(step)) = nova.see::<Plans>().field(thing, key) {
                new_at(nova, thing, Place::Behind(step));
            }
        }
        Field::Step(step) => {
            let Some(it) = nova.desk.plan(thing) else { return };
            let Some(at) = it.steps.iter().position(|it| it.id == step) else { return };
            let (begun, above) = (it.steps[at].state != State::Todo, at.checked_sub(1).map(|at| it.steps[at].id));
            let Some(line) = nova.see::<Plans>().line(thing, field) else { return };
            let part = |it: Option<&str>| it.unwrap_or_default().trim().to_string();
            let (first, rest) = (part(line.text.get(..from)), part(line.text.get(until..)));
            if begun || rest.is_empty() {
                return new_at(nova, thing, Place::Behind(step));
            }
            if first.is_empty() {
                return new_at(nova, thing, above.map_or(Place::Top, Place::Behind));
            }
            write(nova, thing, field, first);
            hand_on(nova, thing, field, false);
            let next = nova.act(|d| d.new_step(thing, Some(step), &rest));
            fill(nova, thing);
            to(nova, thing, Field::Step(next), Caret::Start);
        }
    }
}

/// Backspace before the first letter: an empty step goes away, and the words of another go on in the one above.
fn join(nova: &mut Nova, thing: ThingId, key: u32) {
    let Some(field) = nova.see::<Plans>().field(thing, key) else { return };
    let all = fields(nova, thing);
    let Some(at) = all.iter().position(|it| *it == field) else { return };
    // One writes on in the next above that can be written in, but words do not jump over a step.
    let Some(up) = (0..at).rev().find(|up| !only_read(nova, thing, all[*up])) else { return };
    let (above, beside) = (all[up], up + 1 == at);
    let text =
        |nova: &Nova, field| nova.see::<Plans>().line(thing, field).map_or(String::new(), |line| line.text.clone());
    let words = text(nova, field).trim().to_string();
    let to_do = |field| {
        let Field::Step(id) = field else { return false };
        nova.desk.plan(thing).and_then(|it| it.step(id)).is_some_and(|step| step.state == State::Todo)
    };
    match field {
        Field::Step(_) if to_do(field) && (words.is_empty() || beside && to_do(above)) => {
            let before = text(nova, above);
            write(nova, thing, field, String::new());
            hand_on(nova, thing, field, true);
            fill(nova, thing);
            if !words.is_empty() {
                write(nova, thing, above, format!("{} {words}", before.trim_end()));
            }
            to(nova, thing, above, Caret::At(before.len()));
        }
        Field::New if words.is_empty() => to(nova, thing, above, Caret::End),
        _ => {}
    }
}

fn write(nova: &mut Nova, thing: ThingId, field: Field, words: String) {
    if let Some(line) = nova.my::<Plans>().pages.get_mut(&thing).and_then(|page| page.lines.get_mut(&field)) {
        line.text = words;
    }
}

/// Its new place, when that is another one than it has.
fn place(it: &Plan, step: StepId, after: Option<StepId>) -> Option<Option<StepId>> {
    let at = it.steps.iter().position(|other| other.id == step)?;
    let above = at.checked_sub(1).map(|at| it.steps[at].id);
    (after != Some(step) && after != above).then_some(after)
}

/// This step among those that one sees beside it, in their order.
fn among(nova: &Nova, it: &Plan, step: StepId) -> Vec<StepId> {
    it.steps.iter().filter(|other| other.id == step || !is_past(nova, it, other)).map(|it| it.id).collect()
}

/// One place up or down.
fn moved(nova: &mut Nova, thing: ThingId, step: StepId, down: bool) {
    let Some(it) = nova.desk.plan(thing) else { return };
    let ids = among(nova, it, step);
    let Some(at) = ids.iter().position(|id| *id == step) else { return };
    let after = match (down, at) {
        (true, at) if at + 1 < ids.len() => Some(ids[at + 1]),
        (false, at) if at > 0 => {
            let above = it.steps.iter().position(|it| it.id == ids[at - 1]);
            above.and_then(|at| at.checked_sub(1)).map(|at| it.steps[at].id)
        }
        // It is at the end already.
        _ => return,
    };
    nova.act(|d| d.do_plan(DoPlan::Step { thing, step, set: Set::After(after) }));
}

/// Alt and an arrow where one writes in a step: it goes up or down, and one writes on.
fn moves(nova: &mut Nova, thing: ThingId, key: u32, down: bool) {
    if let Some(Field::Step(step)) = nova.see::<Plans>().field(thing, key) {
        moved(nova, thing, step, down);
    }
}

/// The list that the agent keeps for itself becomes the plan, and its page comes.
pub fn take_list(nova: &mut Nova, thing: ThingId) {
    let Some(list) = nova.desk.own_list(thing).map(|(list, _)| list) else { return };
    nova.act(|d| d.do_plan(DoPlan::Take { thing, list }));
    open(nova, thing);
}

/// All of it goes from the line over the box, its page and what the agent is told, and can come back for a moment.
pub fn remove(nova: &mut Nova, thing: ThingId) {
    if nova.desk.plan(thing).is_none() || nova.desk.is_guest(thing) {
        return;
    }
    nova.act(|d| d.remove_plan(thing));
    nova.my::<Plans>().removed = Some(thing);
    nova.tell_undo("The plan is removed", |n| {
        if let Some(thing) = n.my::<Plans>().removed.take() {
            n.act(|d| d.do_plan(DoPlan::Keep { thing }));
        }
    });
    nova.focus_box();
}
