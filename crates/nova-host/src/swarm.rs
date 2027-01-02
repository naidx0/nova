//! Which helpers run now. One that is to begin takes a place, or stands in line until there is room. Who stands there says
//! so in its row, so the line is the same after a kill. What a person wrote in a session needs no place, but at the limit of
//! its plan it waits here too, until that opens again.

use crate::{
    Host, accounts, load,
    load::Room,
    loops, tools,
    turn::{self, Order},
    waiting, words,
};
use nova_model::{
    AtLimit, Body, Gone, Item, ItemId, Lacks, Ms, NoCode, Pick, Row, Thing, ThingId,
    afar::HasRoom,
    health::{Span, Used},
    of_account,
};
use nova_store::{Keep, Result, Write, now};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::sleep};

/// So many work at once, however full the computer is.
const ALWAYS: usize = 2;
/// While somebody waits and nobody ends.
const EVERY: Duration = Duration::from_secs(5);
/// So much of a plan is used up, as its maker says it: that may be rounded.
const NEARLY: u8 = 95;
/// Two times so close to each other are of the same limit.
const SAME: Ms = 10 * 60_000;
const MINUTE: Ms = 60_000;
/// A plan opens late, or the clock here is ahead: so long after each time that it was refused all the same it is tried again,
/// and not before the time that was said then.
const TRIES: [Ms; 4] = [MINUTE, 3 * MINUTE, 10 * MINUTE, LATER];
/// The last of these. What opens later than that is another limit.
pub const LATER: Ms = 30 * MINUTE;
/// While nobody knows yet how full the computer is.
const SOON: Duration = Duration::from_millis(1_200);
/// Under a helper: the message with which it begins whether or not there is room, because a person wants that.
const AT_ONCE: &str = "starts now";

#[derive(Default)]
pub struct Swarm {
    all: Mutex<All>,
    /// For whom results are gathered for a moment.
    gathers: Mutex<HashSet<ThingId>>,
    /// Somebody left a place, or came into the line, or something new was said of a plan.
    pub moves: Arc<Notify>,
}

#[derive(Default)]
struct All {
    /// By the message that each is to begin with, so the first that was ordered is the first.
    line: BTreeMap<ItemId, (ThingId, Pick)>,
    works: HashSet<ThingId>,
    room: Room,
    /// It takes another look to know how much room there is.
    unknown: bool,
    /// The agents at rest that are to go, so that one that waits gets their memory, and since when.
    goes: Vec<ThingId>,
    asked: Option<Instant>,
    /// Plans that a turn ended at, by agent and model.
    full: HashMap<(String, Option<String>), Met>,
    /// Sessions whose next message waits for its plan, and for whom that is.
    own: HashMap<ThingId, Pick>,
    /// Nobody waited for room, so who looks after them sleeps until somebody calls, or for as long as a plan is closed.
    sleeps: bool,
}

/// The limit of a plan, as a turn met it.
struct Met {
    /// When it opens, as was said.
    until: Ms,
    /// When it is tried: then, or later when it was refused after that.
    tries: Ms,
    /// How often it was refused after the first time that was said for it.
    late: usize,
    /// When that was.
    at: Ms,
    /// What was said of the plan until then is known already.
    since: Ms,
    /// Its maker says of this very limit how much is used. Of others nobody hears that they are over.
    said: bool,
}

/// When a plan is tried again, and how often it was refused after it was to be open.
pub type Tries = (Ms, usize);

type Place = (ItemId, ThingId, Pick);

/// Whoever got a place and was not told yet. When the one who gives them breaks before that, they stand in line again.
struct Given<'a>(&'a Swarm, Vec<Place>);

impl Drop for Given<'_> {
    fn drop(&mut self) {
        let mut all = self.0.all();
        for (item, thing, pick) in self.1.drain(..) {
            all.works.remove(&thing);
            all.line.insert(item, (thing, pick));
        }
        if std::thread::panicking() {
            self.0.moves.notify_one();
        }
    }
}

impl All {
    fn steps_out(&mut self, thing: ThingId) -> bool {
        let before = self.line.len();
        self.line.retain(|_, it| it.0 != thing);
        self.line.len() < before
    }

    /// So many wait for memory, and these agents rest, the longest rest first: as many of them are to go. Who could not within a
    /// moment, for what it left running, has the next one go as well.
    fn asks_to_go(&mut self, waits: usize, rests: &[ThingId]) {
        if waits == 0 {
            (self.asked, self.goes) = (None, vec![]);
        } else if self.asked.is_none_or(|at| at.elapsed() >= SOON) {
            self.goes.retain(|it| rests.contains(it));
            let next: Vec<_> = rests.iter().filter(|it| !self.goes.contains(it)).take(waits).copied().collect();
            self.asked = (!next.is_empty()).then(Instant::now);
            self.goes.extend(next);
        }
        // Soon there is another look at what is free.
        self.unknown |= self.asked.is_some();
    }

    /// Until when the plan of this one is used up.
    fn full(&self, pick: &Pick, plans: &[Used]) -> Option<Ms> {
        let model = pick.model.as_deref().unwrap_or_default();
        let spans = plans.iter().filter(|it| it.agent == pick.agent).flat_map(|it| &it.spans);
        let said = spans.filter(|it| it.percent >= 100 && it.counts(model)).filter_map(|it| it.until);
        said.chain(self.met(pick).map(|met| met.tries)).filter(|until| *until > now()).max()
    }

    /// The same as a turn met it. That a maker calls a plan used up is not enough for a person: some go on all the same.
    fn met(&self, pick: &Pick) -> Option<&Met> {
        self.full.get(&(pick.agent.clone(), pick.model.clone())).filter(|met| met.tries > now())
    }

    /// What was said since a limit was met: another time, or that there is room again, as with a new plan.
    fn hears(&mut self, plans: &[Used]) {
        self.full.retain(|(agent, model), met| {
            let Some(it) = plans.iter().find(|it| it.agent == *agent && it.at > met.since) else { return true };
            met.since = it.at;
            let (any, until) = used_up(it, model.as_deref(), met.until);
            if let Some(until) = until {
                // A pause that grew does not shrink again with a short time.
                let tries = if met.late > 0 { met.tries.max(until) } else { until };
                (met.until, met.tries, met.said) = (until, tries, true);
            }
            // One that says there is room and refuses all the same would be asked without end.
            until.is_some() || !any || !met.said || met.late > 0
        });
    }

    /// When it is looked at once more. Nothing: nobody waits.
    fn next_look(&mut self, plans: &[Used]) -> Option<Duration> {
        let line = self.line.values().map(|(_, pick)| self.full(pick, plans));
        let own = self.own.values().map(|pick| self.met(pick).map(|met| met.tries));
        // Who waits for room, or can go now, is looked at soon. A plan is not open before it is tried again.
        let soonest = line.chain(own).map(|at| at.unwrap_or(0)).min();
        self.sleeps = soonest != Some(0);
        Some(match soonest? {
            0 if self.unknown => SOON,
            0 => EVERY,
            at => Duration::from_millis((at - now()).max(0) as u64),
        })
    }

    /// Gives places as long as there is room. `given`: who has one now, with which message.
    fn gives(&mut self, plans: &[Used], fits: fn(&mut Room, usize) -> Option<usize>, given: &mut Vec<Place>) {
        let ready = |(id, (thing, pick)): (&ItemId, &(ThingId, Pick))| {
            self.full(pick, plans).is_none().then_some((*id, *thing))
        };
        let ready: Vec<_> = self.line.iter().filter_map(ready).collect();
        let mut room = None;
        self.unknown = false;
        for (id, thing) in ready {
            if self.works.len() >= ALWAYS {
                let left = room.get_or_insert_with(|| {
                    let fits = fits(&mut self.room, self.works.len());
                    self.unknown = fits.is_none();
                    fits.unwrap_or(0)
                });
                if *left == 0 {
                    break;
                }
                *left -= 1;
            }
            let Some((_, pick)) = self.line.remove(&id) else { continue };
            self.works.insert(thing);
            self.room.takes();
            given.push((id, thing, pick));
        }
    }
}

/// Whether the maker said anything of the plan of this model, and until when it is used up. `met`: when the limit that a turn met
/// is over. That very one can be rounded down, and another one that is only nearly used up closes nothing.
fn used_up(plan: &Used, model: Option<&str>, met: Ms) -> (bool, Option<Ms>) {
    // Who chose no model may have any of them.
    let spans: Vec<_> = plan.spans.iter().filter(|it| model.is_none_or(|model| it.counts(model))).collect();
    let closed = |it: &&&Span| {
        it.percent >= 100 || it.percent >= NEARLY && it.until.is_some_and(|until| (until - met).abs() < SAME)
    };
    let until = spans.iter().filter(closed).filter_map(|it| it.until).filter(|it| *it > now()).max();
    (!spans.is_empty(), until)
}

/// How the row of a session stands whose next message waits for its plan until then, or no more.
fn shows(it: &mut Thing, until: Option<Ms>) {
    if until.is_some() {
        (it.waits, it.lacks, it.limit, it.line) = (true, None, Some(AtLimit { until }), words::WAITS_LIMIT.into());
    } else if it.waits {
        starts(it);
    }
}

/// Who is to have the next message of a session, with the account that counts now.
fn next_of(w: &Write, thing: ThingId) -> Result<Option<Pick>> {
    let busy = w.thing(thing)?.is_some_and(|it| it.busy());
    let next = if busy { waiting::next_for(w, thing)? } else { None };
    next.map(|pick| accounts::resolve(w, thing, &pick)).transpose()
}

/// The message that one waits with: the first in the order of the person. Nothing: it is none, or it waits for nothing.
pub(crate) fn begins_with(w: &Write, thing: ThingId) -> Result<Option<(ItemId, Pick)>> {
    let first = |item: Item| match item.body {
        Body::Said(said) => said.pick.map(|pick| (item.id, pick)),
        _ => None,
    };
    Ok(waiting::in_order(w, thing)?.into_iter().find_map(first))
}

/// Whoever was told to begin before this one by the same session, never did yet, and may not have asked for a place. The person
/// sees them in that order.
fn before(w: &Write, thing: ThingId, item: ItemId) -> Result<Vec<Place>> {
    let Some(from) = w.thing(thing)?.and_then(|it| it.from) else { return Ok(vec![]) };
    let mut all = vec![];
    for it in w.started_by(from)?.into_iter().filter(|it| it.id != thing && !it.inside && it.on.is_none() && it.busy())
    {
        let began = w.turn(it.id)?.is_some() || tools::latest_end(w, it.id)?.is_some();
        if let Some((first, pick)) = begins_with(w, it.id)?.filter(|it| !began && it.0 < item) {
            all.push((first, it.id, pick));
        }
    }
    Ok(all)
}

impl Swarm {
    fn all(&self) -> MutexGuard<'_, All> {
        crate::lock(&self.all)
    }

    /// After a start, before anybody begins: whoever stood in line stands there again, and a helper that was at work keeps its
    /// place and goes on.
    pub fn lines_up(&self, w: &Write, busy: &[ThingId], plans: &[Used]) -> Result<()> {
        for thing in busy {
            let Some(it) = w.thing(*thing)?.filter(|it| it.waits || it.from.is_some()) else { continue };
            // One that cannot be read says so when its turn comes. Here it would keep everybody from going on.
            let Ok(Some((item, pick))) = begins_with(w, *thing) else { continue };
            if it.waits {
                // For a helper that may be only what its maker said, and that is looked at anew.
                let by_person = w.item(item)?.is_some_and(|it| turn::by_person(&it));
                if let Some(until) = it.limit.and_then(|it| it.until).filter(|_| by_person) {
                    let who = accounts::resolve(w, *thing, &pick)?;
                    let tries = turn::tried(w, item, &who.agent)?;
                    self.stands_again(who, until, tries, plans);
                }
                // A session asks by itself, before its message goes.
                if it.from.is_some() {
                    self.all().line.insert(item, (*thing, pick));
                }
            } else if tools::is_tried_again(w, item)? {
                self.all().works.insert(*thing);
            }
        }
        Ok(())
    }

    /// Whether this one rests and is to go now.
    pub fn is_to_go(&self, thing: ThingId) -> bool {
        let all = self.all();
        !all.line.is_empty() && all.goes.contains(&thing)
    }

    /// It works whether or not there is room.
    pub fn has_place(&self, thing: ThingId) {
        let mut all = self.all();
        all.steps_out(thing);
        all.works.insert(thing);
    }

    /// A person wants it to begin now. One that stands in no line has begun, or soon does. Those behind it move up.
    pub fn begins(&self, thing: ThingId) {
        let mut all = self.all();
        if all.steps_out(thing) {
            all.works.insert(thing);
            all.room.takes();
            self.moves.notify_one();
        }
    }

    /// Another one does its work, so nobody gives it a place any more. False: it has one.
    pub fn steps_aside(&self, thing: ThingId) -> bool {
        self.all().steps_out(thing)
    }

    /// Whoever stands in line and does not wait any more was stopped, or is gone. Those behind it move up.
    pub fn hears(&self, rows: &[Row]) {
        let all = self.all();
        if all.line.is_empty() {
            return;
        }
        let left = |row: &Row| match row {
            Row::Thing(it) => (!it.waits).then_some(it.id),
            Row::Gone(Gone::Thing(id)) => Some(*id),
            _ => None,
        };
        if rows.iter().filter_map(left).any(|id| all.line.values().any(|it| it.0 == id)) {
            self.moves.notify_one();
        }
    }

    /// Whether one more could begin now. Nothing: ask again in a moment.
    fn has_room(&self, plans: &[Used], fits: fn(&mut Room, usize) -> Option<usize>) -> Option<bool> {
        let mut all = self.all();
        let works = all.works.len();
        if all.line.values().any(|(_, pick)| all.full(pick, plans).is_none()) {
            return Some(false);
        }
        if works < ALWAYS { Some(true) } else { fits(&mut all.room, works).map(|it| it > 0) }
    }

    /// It has no program any more, or that only keeps what it left running.
    pub fn leaves(&self, thing: ThingId) {
        if self.all().works.remove(&thing) {
            self.moves.notify_one();
        }
    }

    /// What waits for a plan is for another one than a moment ago.
    pub fn looks(&self) {
        self.moves.notify_one();
    }

    /// Who worked for it broke. When it goes on it asks again.
    pub fn broke(&self, thing: ThingId) {
        let mut all = self.all();
        all.line.retain(|_, it| it.0 != thing);
        all.own.remove(&thing);
        drop(all);
        self.leaves(thing);
    }

    /// Results for this session are gathered from now on, or no more. False: that was so already.
    pub fn brings(&self, thing: ThingId, on: bool) -> bool {
        let mut all = crate::lock(&self.gathers);
        if on { all.insert(thing) } else { all.remove(&thing) }
    }

    /// A turn that began then ended at the limit of its plan, which opens again at `until`. Gives when it is tried again, and
    /// how often it was refused after the first time that was said.
    pub fn limit(&self, agent: &str, model: Option<String>, until: Ms, began: Ms, plans: &[Used]) -> Tries {
        let plan = plans.iter().find(|it| it.agent == agent);
        let said = plan.is_some_and(|it| used_up(it, model.as_deref(), until).1.is_some());
        let (mut all, key, now) = (self.all(), (agent.to_owned(), model), now());
        let before = all.full.get(&key);
        let late = before.map_or(0, |it| it.late);
        let (until, tries, late) = match before {
            _ if until - now >= LATER => (until, until, 0),
            None if until > now => (until, until, 0),
            // It went before the next try, or beside another one that was refused already.
            Some(it) if began < it.tries && it.tries > now => (it.until.max(until), it.tries.max(until), late),
            // Also when a short time is said once more: a limit by the minute can be used up by somebody else for days.
            _ => (until, until.max(now + TRIES[late.min(TRIES.len() - 1)]), late + 1),
        };
        all.full.insert(key, Met { until, tries, late, at: now, since: now, said });
        (tries, late)
    }

    /// After a start, as the row of one says who waits for it. What was tried since then only its message knows.
    fn stands_again(&self, who: Pick, until: Ms, tried: Option<Tries>, plans: &[Used]) {
        let plan = plans.iter().find(|it| it.agent == who.agent);
        let said = plan.is_some_and(|it| used_up(it, who.model.as_deref(), until).1.is_some());
        let ((tries, late), at) = (tried.unwrap_or((until, 0)), now());
        let (mut all, key) = (self.all(), (who.agent, who.model));
        if all.full.get(&key).is_none_or(|it| it.tries < tries) {
            all.full.insert(key, Met { until, tries, late, at, since: at, said });
        }
    }

    /// It was tried for long enough, and the person decides. What they send then goes at once.
    pub fn gives_up(&self, agent: &str, model: Option<String>) {
        self.all().full.remove(&(agent.to_owned(), model));
        self.moves.notify_one();
    }

    /// One went well that began then, so there is room. What was under way when the limit came does not say that.
    pub fn went_well(&self, agent: &str, model: Option<String>, began: Ms) {
        let (mut all, key) = (self.all(), (agent.to_owned(), model));
        if all.full.get(&key).is_some_and(|met| met.at <= began) {
            all.full.remove(&key);
            self.moves.notify_one();
        }
    }

    /// Somebody else is signed in there now.
    pub fn another_account(&self, agent: &str) {
        self.all().full.retain(|key, _| key.0 != agent);
        self.moves.notify_one();
    }
}

impl Swarm {
    /// Until when the plan of this one is used up.
    pub fn full(&self, pick: &Pick, plans: &[Used]) -> Option<Ms> {
        let mut all = self.all();
        all.hears(plans);
        all.full(pick, plans)
    }
}

impl Host {
    /// The person chose who goes on each time this plan is used up, and that one has something left: it is for that one now.
    pub fn goes_on_alone(&self, w: &mut Write, thing: ThingId, plans: &[Used]) -> Result<bool> {
        turn::goes_on_alone(w, thing, |pick| self.swarm.full(pick, plans).is_some(), |agent| self.label_of(agent))
    }

    /// Whether a helper without a program may begin with this message now. If not it stands in line, and hears of it.
    pub fn takes_place(self: &Arc<Self>, thing: ThingId, item: ItemId, pick: &Pick) -> bool {
        let name = || self.write(Keep::Soon, |w| w.thing(thing)).ok().flatten().map(|it| it.name).unwrap_or_default();
        loops::held(self, "places", name);
        let at_once = |w: &mut Write| {
            let wants = w.kept::<ItemId>(AT_ONCE, thing.0)?;
            Ok(wants == Some(item) || wants.is_some() && tools::is_tried_again(w, item)?)
        };
        if self.write(Keep::Soon, at_once).unwrap_or(false) {
            self.swarm.has_place(thing);
            return true;
        }
        let stands = |before: Vec<Place>| {
            // In one go: else somebody gives it a place in between, and it stands in line all the same.
            let mut all = self.swarm.all();
            if all.works.contains(&thing) {
                return true;
            }
            for (item, other, pick) in before {
                if !all.works.contains(&other) {
                    all.line.insert(item, (other, pick));
                }
            }
            all.line.insert(item, (thing, pick.clone()));
            false
        };
        // The others within the write: else one of them begins and ends in between, and stands in line for nothing.
        let has = self.write(Keep::Soon, |w| Ok(stands(before(w, thing, item)?)));
        if has.unwrap_or_else(|_| stands(vec![])) {
            return true;
        }
        loops::held(self, "gives", name);
        // Or one that asked at the same moment was quicker, and gave it to this one.
        let mine = self.gives_places().contains(&thing) || self.swarm.all().works.contains(&thing);
        // Two can have come in the same moment, so nobody can tell by the line that it was the first.
        if !mine && self.swarm.all().sleeps {
            self.swarm.moves.notify_one();
        }
        mine
    }

    /// Whether the next message of a session waits, as a turn met the limit of its plan. Its row says until when. `stood`: it
    /// says so already. `now`: it goes all the same. `refused`: this message was, and once the said time is over only such a one
    /// waits on. A new one tries it.
    pub fn waits_for_plan(
        self: &Arc<Self>,
        thing: ThingId,
        pick: &Pick,
        stood: bool,
        now: bool,
        refused: bool,
    ) -> bool {
        let plans = self.core().plans.clone();
        let until = {
            let mut all = self.swarm.all();
            all.hears(&plans);
            let until =
                all.met(pick).filter(|met| !now && (refused || met.until > nova_store::now())).map(|met| met.until);
            if until.is_some() {
                all.own.insert(thing, pick.clone())
            } else {
                all.own.remove(&thing)
            };
            until
        };
        if stood || until.is_some() {
            _ = self.change(|w| {
                // Somebody may have stopped it or taken it back just now.
                if until.is_none() || waiting::next_for(w, thing)?.is_some() {
                    w.change_thing(thing, |it| shows(it, until))?;
                }
                Ok(((), vec![]))
            });
        }
        if until.is_some() {
            self.swarm.moves.notify_one();
        }
        until.is_some()
    }

    /// The sessions whose plan is open again, or whose message is for another one now, go on. The others say until when they
    /// wait.
    fn opens_plans(self: &Arc<Self>, plans: &[Used]) {
        let own: Vec<_> = self.swarm.all().own.keys().copied().collect();
        if own.is_empty() {
            return;
        }
        let mut over = vec![];
        let kept = self.change(|w| {
            let mut goes = vec![];
            for thing in own {
                // One that nobody can read says so by its own worker, and holds up no other.
                let Ok(next) = next_of(w, thing) else { continue };
                // It works at something else meanwhile, and says that.
                if w.turn(thing)?.is_some() {
                    continue;
                }
                let until = {
                    let mut all = self.swarm.all();
                    all.hears(plans);
                    let until = next.as_ref().and_then(|pick| all.met(pick)).map(|met| met.until);
                    match &next {
                        // It can be for another one than before.
                        Some(pick) if until.is_some() => _ = all.own.insert(thing, pick.clone()),
                        _ => over.extend(all.own.remove(&thing).map(|pick| (thing, pick))),
                    }
                    until
                };
                if next.is_some() {
                    w.change_thing(thing, |it| shows(it, until))?;
                    if until.is_some() && self.goes_on_alone(w, thing, plans)? {
                        self.swarm.all().own.remove(&thing);
                        goes.push((thing, Order::Look));
                    }
                    goes.extend(until.is_none().then_some((thing, Order::Look)));
                }
            }
            Ok(((), goes))
        });
        // Nobody was told, so they are looked at once more.
        if kept.is_err() {
            self.swarm.all().own.extend(over);
        }
    }

    /// Whoever has a place now begins. The others say what they wait for.
    fn gives_places(self: &Arc<Self>) -> Vec<ThingId> {
        let plans = self.core().plans.clone();
        self.opens_plans(&plans);
        let mut rests = self.ready.borrow().clone();
        rests.retain(|it| !self.shows(*it));
        let mut told = Given(&self.swarm, vec![]);
        let (waits, lacks, asks): (Vec<_>, _, _) = {
            // Whoever started it may have another account by now.
            let line: Vec<_> = self.swarm.all().line.iter().map(|(item, it)| (*item, it.clone())).collect();
            let line = self.write(Keep::Soon, |w| {
                line.into_iter()
                    .map(|(item, (thing, pick))| Ok((item, accounts::resolve(w, thing, &pick)?)))
                    .collect::<Result<Vec<_>>>()
            });
            let mut all = self.swarm.all();
            all.hears(&plans);
            for (item, pick) in line.unwrap_or_default() {
                all.line.entry(item).and_modify(|it| it.1 = pick);
            }
            all.gives(&plans, self.limits.helpers, &mut told.1);
            // When it is only tried nobody has said.
            let says = |pick: &Pick| {
                all.full(pick, &plans)
                    .map(|until| all.met(pick).filter(|it| it.tries == until).map_or(until, |it| it.until))
            };
            let waits: Vec<_> = all.line.iter().map(|(item, (thing, pick))| (*item, *thing, says(pick))).collect();
            let lacks = all.room.lacks(all.works.len());
            let many = waits.iter().filter(|it| it.2.is_none() && lacks == Lacks::Memory).count();
            all.asks_to_go(many, &rests);
            (waits, lacks, !all.goes.is_empty())
        };
        if asks {
            self.ready.send_modify(|_| {});
        }
        let given: Vec<_> = told.1.iter().map(|it| it.1).collect();
        if !given.is_empty() {
            loops::point(self, "helpers");
        }
        if given.is_empty() && waits.is_empty() {
            return given;
        }
        let kept = self.change(|w| {
            // Whoever waits for its plan is passed by, so it is before nobody.
            let mut before = 0;
            let mut alone = vec![];
            for (item, thing, until) in waits {
                let is = w.thing(thing)?.filter(Thing::busy);
                // Somebody stopped it, or took its message back.
                if is.is_none() || begins_with(w, thing)?.is_none_or(|it| it.0 != item) {
                    self.swarm.all().line.remove(&item);
                    continue;
                }
                if !self.swarm.all().line.contains_key(&item) {
                    continue;
                }
                w.change_thing(thing, |it| {
                    it.waits = true;
                    it.limit = until.map(|until| AtLimit { until: Some(until) });
                    it.lacks = until.is_none().then_some(lacks);
                    it.line = until.map_or_else(|| words::waits_for(lacks, before), |_| words::WAITS_LIMIT.into());
                })?;
                if until.is_some() && self.goes_on_alone(w, thing, &plans)? {
                    self.swarm.all().line.remove(&item);
                    alone.push(thing);
                }
                before += usize::from(until.is_none());
            }
            for thing in &given {
                w.change_thing(*thing, |it| {
                    if it.waits {
                        starts(it);
                    }
                })?;
            }
            Ok(((), given.iter().chain(&alone).map(|thing| (*thing, Order::Look)).collect()))
        });
        if kept.is_err() {
            return vec![];
        }
        told.1.clear();
        given
    }
}

fn starts(it: &mut Thing) {
    (it.waits, it.lacks, it.limit, it.line) = (false, None, None, words::STARTING.into());
}

/// A person has this one begin now, whether or not there is room. True: it did wait. It is kept, so it begins also when
/// Nova ends before its program is there.
pub fn starts_now(w: &mut Write, thing: ThingId) -> Result<bool> {
    let Some(it) = w.thing(thing)? else { return tools::refuse(NoCode::Missing, "This is not there any more.") };
    if !it.waits {
        return if it.busy() { Ok(false) } else { tools::refuse(NoCode::Late, "It does not wait any more.") };
    }
    if it.limit.is_some() {
        return tools::refuse(NoCode::Late, "Its plan is used up, so it would not come far.");
    }
    let Some((item, _)) = begins_with(w, thing)? else {
        return tools::refuse(NoCode::Late, "It does not wait any more.");
    };
    w.keep(AT_ONCE, thing.0, Some(&item))?;
    w.change_thing(thing, starts)?;
    Ok(true)
}

impl Host {
    /// This agent said lately that nobody is signed in. `first`: it is about the sign-in that its program has by itself.
    fn says_it_is_out(&self, name: &str, first: bool) -> bool {
        let known = crate::lock(&self.lately).get(name).map(|it| (it.signed_in, it.info.clone()));
        known.is_some_and(|(signed_in, info)| info.is_some_and(|it| it.out) || signed_in == Some(false) && first)
    }

    /// Nobody is signed in with this agent here, by any account.
    pub fn is_signed_out(self: &Arc<Self>, agent: &str) -> bool {
        let out = |key: &String| self.says_it_is_out(agent, of_account(key).1.is_empty());
        self.sign_ins().iter().filter(|it| of_account(it).0 == agent).all(out)
    }

    /// Whether a helper with this agent could begin here now, for another computer of the person.
    pub async fn room_for(self: &Arc<Self>, agent: &str) -> HasRoom {
        let plans = self.core().plans.clone();
        let answers = |key: &String| {
            let (name, account) = of_account(key);
            let out = self.says_it_is_out(name, account.is_empty());
            let pick = Pick { agent: key.clone(), model: None, effort: None };
            name == agent && !out && self.swarm.full(&pick, &plans).is_none()
        };
        if !self.sign_ins().iter().any(answers) {
            return HasRoom::NoAgent;
        }
        // It takes two looks to know how full it is.
        for _ in 0..3 {
            match self.swarm.has_room(&plans, self.limits.helpers) {
                Some(true) => return HasRoom::Yes,
                Some(false) => break,
                None => sleep(load::FIRST).await,
            }
        }
        HasRoom::Busy
    }
}

/// Looks when one ends, when its maker says something new of a plan, and once in a while as long as somebody waits for room. Who
/// waits for a plan is looked at when that is tried again. It sleeps for good when nobody waits.
pub async fn keep(host: Arc<Host>) {
    let next = || {
        let plans = host.core().plans.clone();
        host.swarm.all().next_look(&plans)
    };
    loop {
        let at = next();
        let woken = tokio::select! {
            () = host.swarm.moves.notified() => true,
            // A computer that slept has another clock than its timers, so never for long. Then only the time is looked at.
            () = sleep(at.unwrap_or(EVERY).min(host.limits.tick)), if at.is_some() => false,
        };
        if woken || next().is_some_and(|at| at <= EVERY) {
            host.gives_places();
        }
    }
}

/// Also one that asked at the same moment, whose row does not say yet that it waits.
#[test]
fn whoever_was_never_told_of_its_place_stands_in_line_again() {
    let (swarm, pick) = (Swarm::default(), Pick { agent: "a".into(), model: None, effort: None });
    for _ in 0..2 {
        swarm.all().line.insert(ItemId::new(), (ThingId::new(), pick.clone()));
    }
    let before = swarm.all().line.clone();
    let mut told = Given(&swarm, vec![]);
    swarm.all().gives(&[], |_, _| Some(0), &mut told.1);
    let left = swarm.all().line.len();
    assert_eq!((told.1.len(), left), (2, 0));
    drop(told);
    let all = swarm.all();
    assert_eq!((&all.line, all.works.len()), (&before, 0));
}

/// A plan can be used up for days. Until it is tried again there is nothing to look at.
#[test]
fn who_only_waits_for_a_plan_is_looked_at_when_that_is_tried_again() {
    const HOUR: Ms = 60 * MINUTE;
    let pick = |agent: &str| Pick { agent: agent.into(), model: None, effort: None };
    let hours = |it: Duration| (it.as_secs_f64() / 3_600.0 * 10.0).round() / 10.0;
    let (mut all, start) = (All::default(), now());
    assert_eq!(all.next_look(&[]), None);
    let met = |tries| Met { until: start, tries, late: 0, at: start, since: start, said: false };
    all.full.insert(("a".into(), None), met(start + 9 * HOUR));
    all.full.insert(("b".into(), None), met(start + 5 * HOUR));
    all.own.insert(ThingId::new(), pick("a"));
    assert_eq!(all.next_look(&[]).map(hours), Some(9.0));
    all.own.insert(ThingId::new(), pick("b"));
    assert_eq!(all.next_look(&[]).map(hours), Some(5.0), "the soonest");
    // Of a helper it may be only what the maker of its agent says.
    let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(start + 2 * HOUR) };
    let said = [Used { agent: "c".into(), at: start, spans: vec![span], ..Used::default() }];
    all.line.insert(ItemId::new(), (ThingId::new(), pick("c")));
    assert_eq!(all.next_look(&said).map(hours), Some(2.0));
    // One that waits for room, and one whose plan is open.
    assert_eq!(all.next_look(&[]), Some(EVERY));
    all.unknown = true;
    assert_eq!(all.next_look(&[]), Some(SOON));
}
