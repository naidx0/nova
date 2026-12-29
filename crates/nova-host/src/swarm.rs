//! Which helpers run now. One that is to begin takes a place, or stands in line until there is room. Who stands there says
//! so in its row, so the line is the same after a kill.

use crate::{Host, accounts, load::Room, loops, turn::Order, words};
use nova_model::{AtLimit, Body, Item, ItemId, Ms, Pick, Sent, Thing, ThingId, health::Used};
use nova_store::{Keep, Result, Write, now};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{sync::Notify, time::sleep};

/// So many work at once, however full the computer is.
const ALWAYS: usize = 2;
/// While somebody waits and nobody ends.
const EVERY: Duration = Duration::from_secs(5);
/// While nobody knows yet how full the computer is.
const SOON: Duration = Duration::from_millis(1_200);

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
    /// Plans that a turn ended at, by agent and model, and until when.
    full: HashMap<(String, Option<String>), Ms>,
}

impl All {
    /// Until when the plan of this one is used up.
    fn full(&self, pick: &Pick, plans: &[Used]) -> Option<Ms> {
        let model = pick.model.as_deref().unwrap_or_default().to_lowercase();
        // Of a group of models each is named: "Claude and GPT".
        let counts = |of: &str| of.is_empty() || of.to_lowercase().split(" and ").any(|it| model.contains(it));
        let spans = plans.iter().filter(|it| it.agent == pick.agent).flat_map(|it| &it.spans);
        let said = spans.filter(|it| it.percent >= 100 && counts(&it.model)).filter_map(|it| it.until);
        let met = self.full.get(&(pick.agent.clone(), pick.model.clone())).copied();
        said.chain(met).filter(|until| *until > now()).max()
    }

    /// Gives places as long as there is room, and says who has one now.
    fn gives(&mut self, plans: &[Used], fits: fn(&mut Room, usize) -> Option<usize>) -> Vec<ThingId> {
        let ready = |(id, (thing, pick)): (&ItemId, &(ThingId, Pick))| {
            self.full(pick, plans).is_none().then_some((*id, *thing))
        };
        let ready: Vec<_> = self.line.iter().filter_map(ready).collect();
        let (mut room, mut given) = (None, vec![]);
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
            self.line.remove(&id);
            self.works.insert(thing);
            self.room.takes();
            given.push(thing);
        }
        given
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

impl Swarm {
    fn all(&self) -> MutexGuard<'_, All> {
        crate::lock(&self.all)
    }

    /// After a start, before anybody begins: whoever stood in line stands there again.
    pub fn lines_up(&self, w: &Write, busy: &[ThingId]) -> Result<()> {
        for thing in busy {
            if w.thing(*thing)?.is_some_and(|it| it.waits)
                && let Some((item, pick)) = begins_with(w, *thing)?
            {
                self.all().line.insert(item, (*thing, pick));
            }
        }
        Ok(())
    }

    /// It works whether or not there is room.
    pub fn has_place(&self, thing: ThingId) {
        self.all().works.insert(thing);
    }

    /// It has no program any more, or that only keeps what it left running.
    pub fn leaves(&self, thing: ThingId) {
        if self.all().works.remove(&thing) {
            self.moves.notify_one();
        }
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

impl Host {
    /// Whether a helper without a program may begin with this message now. If not it stands in line, and hears of it.
    pub fn takes_place(self: &Arc<Self>, thing: ThingId, item: ItemId, pick: &Pick) -> bool {
        if self.swarm.all().works.contains(&thing) {
            return true;
        }
        self.swarm.all().line.insert(item, (thing, pick.clone()));
        let mine = self.gives_places(false).contains(&thing);
        if !mine && self.swarm.all().line.len() == 1 {
            self.swarm.moves.notify_one();
        }
        mine
    }

    /// Whoever got a place and was never told, because the one who gives them broke, stands in line again. One that heard it
    /// by now only looks once more.
    fn stands_again(self: &Arc<Self>) {
        let all: Vec<_> = self.swarm.all().works.iter().copied().collect();
        for thing in all {
            let waits = self.write(Keep::Soon, |w| {
                if w.thing(thing)?.is_some_and(|it| it.waits) { begins_with(w, thing) } else { Ok(None) }
            });
            if let Ok(Some((item, pick))) = waits {
                let mut all = self.swarm.all();
                all.works.remove(&thing);
                all.line.insert(item, (thing, pick));
            }
        }
    }

    /// Whoever has a place now begins. The others say what they wait for. `kept`: the one who asks begins again when it breaks,
    /// which a session that asks for itself does not.
    fn gives_places(self: &Arc<Self>, kept: bool) -> Vec<ThingId> {
        let plans = self.core().plans.clone();
        let (given, waits) = {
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
            let given = all.gives(&plans, self.limits.helpers);
            let waits: Vec<_> =
                all.line.iter().map(|(item, (thing, pick))| (*item, *thing, all.full(pick, &plans))).collect();
            (given, waits)
        };
        if kept && !given.is_empty() {
            loops::point(self, "helpers");
        }
        if given.is_empty() && waits.is_empty() {
            return given;
        }
        let _ = self.change(|w| {
            for (item, thing, until) in waits {
                let is = w.thing(thing)?.filter(Thing::busy);
                // Somebody stopped it, or took its message back.
                if is.is_none() || begins_with(w, thing)?.is_none_or(|it| it.0 != item) {
                    self.swarm.all().line.remove(&item);
                } else if self.swarm.all().line.contains_key(&item) {
                    w.change_thing(thing, |it| {
                        it.waits = true;
                        it.limit = until.map(|until| AtLimit { until: Some(until) });
                        it.line = if until.is_some() { words::WAITS_LIMIT } else { words::WAITS_ROOM }.into();
                    })?;
                }
            }
            for thing in &given {
                w.change_thing(*thing, |it| {
                    if it.waits {
                        (it.waits, it.limit, it.line) = (false, None, words::STARTING.into());
                    }
                })?;
            }
            Ok(((), given.iter().map(|thing| (*thing, Order::Look)).collect()))
        });
        given
    }
}

/// Looks when one ends, and once in a while as long as somebody waits. It sleeps for good when nobody does.
pub async fn keep(host: Arc<Host>) {
    host.stands_again();
    loop {
        let next = {
            let all = host.swarm.all();
            (!all.line.is_empty()).then_some(if all.unknown { SOON } else { EVERY })
        };
        tokio::select! {
            () = host.swarm.moves.notified() => {}
            () = sleep(next.unwrap_or(EVERY)), if next.is_some() => {}
        }
        host.gives_places(true);
    }
}
