//! Which helpers run now. One that is to begin takes a place, or stands in line until there is room. Who stands there says
//! so in its row, so the line is the same after a kill.

use crate::{Host, accounts, load, load::Room, loops, tools, turn::Order, words};
use nova_model::{
    AtLimit, Body, Gone, Item, ItemId, Lacks, Ms, NoCode, Pick, Row, Sent, Thing, ThingId, afar::HasRoom, health::Used,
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
/// While nobody knows yet how full the computer is.
const SOON: Duration = Duration::from_millis(1_200);
/// Under a helper: the message with which it begins whether or not there is room, because a person wants that.
const AT_ONCE: &str = "starts now";

#[derive(Default)]
pub struct Swarm {
    all: Mutex<All>,
    /// For whom results are gathered for a moment.
    gathers: Mutex<HashSet<ThingId>>,
    /// Somebody left a place, or came into the line.
    moves: Notify,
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
    /// Plans that a turn ended at, by agent and model, and until when.
    full: HashMap<(String, Option<String>), Ms>,
}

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
        let met = self.full.get(&(pick.agent.clone(), pick.model.clone())).copied();
        said.chain(met).filter(|until| *until > now()).max()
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

/// The message that a helper waits with. Nothing: it is none, or it waits for nothing.
fn begins_with(w: &Write, thing: ThingId) -> Result<Option<(ItemId, Pick)>> {
    let first = |item: Item| match item.body {
        Body::Said(said) if said.sent == Sent::Waiting => said.pick.map(|pick| (item.id, pick)),
        _ => None,
    };
    Ok(w.unfinished(thing)?.into_iter().find_map(first))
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

    /// After a start, before anybody begins: whoever stood in line stands there again, and whoever was at work keeps its
    /// place and goes on.
    pub fn lines_up(&self, w: &Write, busy: &[ThingId]) -> Result<()> {
        for thing in busy {
            let Some(it) = w.thing(*thing)?.filter(|it| it.from.is_some()) else { continue };
            // One that cannot be read says so when its turn comes. Here it would keep everybody from going on.
            let Ok(Some((item, pick))) = begins_with(w, *thing) else { continue };
            if it.waits {
                self.all().line.insert(item, (*thing, pick));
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

    /// A person wants it to begin now. One that stands in no line has begun, or soon does.
    pub fn begins(&self, thing: ThingId) {
        let mut all = self.all();
        if all.steps_out(thing) {
            all.works.insert(thing);
            all.room.takes();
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

    /// Who worked for it broke. When it goes on it asks again.
    pub fn broke(&self, thing: ThingId) {
        self.all().line.retain(|_, it| it.0 != thing);
        self.leaves(thing);
    }

    /// Results for this session are gathered from now on, or no more. False: that was so already.
    pub fn brings(&self, thing: ThingId, on: bool) -> bool {
        let mut all = crate::lock(&self.gathers);
        if on { all.insert(thing) } else { all.remove(&thing) }
    }

    /// A turn ended at the limit of its plan, which opens again then. Nothing: one went well.
    pub fn limit(&self, agent: &str, model: Option<String>, until: Option<Ms>) {
        let (mut all, key) = (self.all(), (agent.to_owned(), model));
        match until {
            Some(until) => _ = all.full.insert(key, until),
            None => _ = all.full.remove(&key),
        }
    }
}

impl Swarm {
    /// Until when the plan of this one is used up.
    pub fn full(&self, pick: &Pick, plans: &[Used]) -> Option<Ms> {
        self.all().full(pick, plans)
    }
}

impl Host {
    /// Whether a helper without a program may begin with this message now. If not it stands in line, and hears of it.
    pub fn takes_place(self: &Arc<Self>, thing: ThingId, item: ItemId, pick: &Pick) -> bool {
        loops::held(self, "places", || {
            self.write(Keep::Soon, |w| w.thing(thing)).ok().flatten().map(|it| it.name).unwrap_or_default()
        });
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
        let mine = self.gives_places().contains(&thing);
        if !mine && self.swarm.all().line.len() == 1 {
            self.swarm.moves.notify_one();
        }
        mine
    }

    /// Whoever has a place now begins. The others say what they wait for.
    fn gives_places(self: &Arc<Self>) -> Vec<ThingId> {
        let plans = self.core().plans.clone();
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
            for (item, pick) in line.unwrap_or_default() {
                all.line.entry(item).and_modify(|it| it.1 = pick);
            }
            all.gives(&plans, self.limits.helpers, &mut told.1);
            let waits: Vec<_> =
                all.line.iter().map(|(item, (thing, pick))| (*item, *thing, all.full(pick, &plans))).collect();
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
                before += usize::from(until.is_none());
            }
            for thing in &given {
                w.change_thing(*thing, |it| {
                    if it.waits {
                        starts(it);
                    }
                })?;
            }
            Ok(((), given.iter().map(|thing| (*thing, Order::Look)).collect()))
        });
        if kept.is_err() {
            return vec![];
        }
        told.1.clear();
        given
    }
}

fn starts(it: &mut Thing) {
    (it.waits, it.limit, it.line) = (false, None, words::STARTING.into());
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
    /// Whether a helper with this agent could begin here now, for another computer of the person.
    pub async fn room_for(self: &Arc<Self>, agent: &str) -> HasRoom {
        let plans = self.core().plans.clone();
        let answers = |key: &String| {
            let (name, account) = of_account(key);
            let known = crate::lock(&self.lately).get(name).map(|it| (it.signed_in, it.info.clone()));
            let out = known.is_some_and(|(signed_in, info)| {
                info.is_some_and(|it| it.out) || signed_in == Some(false) && account.is_empty()
            });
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

/// Looks when one ends, and once in a while as long as somebody waits. It sleeps for good when nobody does.
pub async fn keep(host: Arc<Host>) {
    loop {
        let next = {
            let all = host.swarm.all();
            (!all.line.is_empty()).then_some(if all.unknown { SOON } else { EVERY })
        };
        tokio::select! {
            () = host.swarm.moves.notified() => {}
            () = sleep(next.unwrap_or(EVERY)), if next.is_some() => {}
        }
        host.gives_places();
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
