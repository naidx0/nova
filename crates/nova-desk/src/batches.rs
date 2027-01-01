//! The helpers of a session by the message that started them, as both views of the page of helpers show them.

use crate::{Desk, acts::Slip, table::day_of, usage, words::Stand};
use nova_model::{
    Act, BatchId, Board, DoBatch, Fares, Kind, Mark, Ms, StartedBy, StepId, Thing, ThingId, called, of_account,
    plans::{By, Plan, State},
};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// Nothing: their engine is from before batches. Then nothing can be done with all of them at once. Several can have the
    /// same one: those of before of whom nobody knows the message share a row.
    pub id: Option<BatchId>,
    /// Nothing: nobody wrote down what started them.
    pub by: Option<StartedBy>,
    /// The first line of that message, or what else started them. When nobody knows, the name of the first helper.
    pub name: String,
    pub began: Ms,
    /// When the last of them ended, once nobody works any more. Nothing also when nobody wrote that down.
    pub ended: Option<Ms>,
    /// With those that helpers of it started, in the order in which they were started.
    pub all: Vec<ThingId>,
    /// Of these who is at it, also when it is quiet, the first to begin first.
    pub works: Vec<ThingId>,
    /// Who waits for room, for a command or for whom they sent.
    pub waits: Vec<ThingId>,
    /// Who is over and needs nobody, the last one done on top.
    pub over: Vec<ThingId>,
    /// Steps of its plan that begin by themselves later, in the order of the plan.
    pub next: Vec<Next>,
    pub stand: Stand,
    /// So many are at work that their agent cannot end alone. They end with the turn of their session.
    pub stays: usize,
    /// All of them are put away.
    pub away: bool,
}

impl Batch {
    /// Of so many: also those that are still to begin.
    pub fn count(&self) -> usize {
        self.all.len() + self.next.len()
    }

    pub fn goes_on(&self) -> bool {
        !self.stand.over() || !self.next.is_empty()
    }
}

/// Somebody who does not work yet, as a plan says.
#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    pub step: StepId,
    pub name: String,
    /// The helper at work after whom it begins. Of several the one that began last.
    pub under: Option<ThingId>,
    /// What the step before it is called. Empty: it waits only for room.
    pub after: String,
}

/// The page of helpers from top to bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ByBatch {
    /// Who needs the person: who waits longest is first, then who failed.
    pub needs: Vec<ThingId>,
    /// The newest one, and the others at work.
    pub front: Vec<Batch>,
    /// All others by the day on which they began: "Today", "Yesterday", "Sunday", "23 December".
    pub older: Vec<(String, Vec<Batch>)>,
    /// Put away, wherever they stood.
    pub away: Vec<Batch>,
}

/// So many helpers one above the other at most. Two that name each other would be a chain without an end.
const DEEP: usize = 8;
/// Where nobody knows the message, a new batch begins after so long without a start.
const APART: Ms = 30 * 60_000;

impl Desk {
    /// What began last is first.
    pub fn batches(&self, of: ThingId) -> Vec<Batch> {
        let above = self.batch_above(of);
        let mut by: HashMap<Option<BatchId>, Vec<&Thing>> = HashMap::new();
        for top in self.sent_by(of) {
            by.entry(top.batch.or(above)).or_default().push(top);
        }
        let mut all = vec![];
        for (id, mut tops) in by {
            tops.sort_by_key(|it| (it.made, it.id));
            let row = id.and_then(|id| self.one::<nova_model::Batch>(id.0));
            let told = row.is_some_and(|it| it.by.is_some());
            for its in tops.chunk_by(|a, b| told || b.made - a.made < APART) {
                all.push(self.batch(row, its));
            }
        }
        all.sort_by_key(|it| (Reverse(it.began), it.id));
        self.begin_next(of, &mut all);
        all
    }

    pub fn helpers_by_batch(&self, of: ThingId) -> ByBatch {
        let mut page = ByBatch::default();
        let mut needs = vec![];
        let (now, today) = (self.now(), day_of(self.now, self.ahead));
        for it in self.batches(of) {
            for thing in it.all.iter().filter_map(|id| self.thing(*id)) {
                match self.fares_now(thing, now) {
                    Fares::Needs => needs.push((0, self.needs_since(thing.id), thing.id)),
                    Fares::Stopped { failed: true } if !it.away => {
                        needs.push((1, self.needs_since(thing.id), thing.id));
                    }
                    _ => {}
                }
            }
            if it.away {
                page.away.push(it);
            } else if page.front.is_empty() && page.older.is_empty() || it.goes_on() {
                page.front.push(it);
            } else {
                let day = day_of(it.began, self.ahead);
                let name = match today - day {
                    ..=0 => "Today".into(),
                    1 => "Yesterday".into(),
                    2..=6 => usage::weekday(day).into(),
                    _ => usage::date(day),
                };
                match page.older.last_mut().filter(|it| it.0 == name) {
                    Some((_, all)) => all.push(it),
                    None => page.older.push((name, vec![it])),
                }
            }
        }
        needs.sort_unstable();
        page.needs = needs.into_iter().map(|it| it.2).collect();
        page
    }

    /// Since when one waits for the person: since it asked, or since it ended.
    pub fn needs_since(&self, id: ThingId) -> Option<Ms> {
        let it = self.thing(id)?;
        let asks = |it: &Thing| it.times.last.last().filter(|it| it.waits && it.until.is_none()).map(|it| it.from);
        // The question of one within an agent's program stands in its session.
        let above = || self.thing(it.from.filter(|_| it.inside && it.busy())?).and_then(asks);
        asks(it).or_else(above).or_else(|| it.ended()).or(Some(it.touched))
    }

    /// As `Helper::fares`, without all that the line of one says.
    fn fares_now(&self, it: &Thing, now: Ms) -> Fares {
        let above = || it.from.filter(|_| it.inside && it.busy() && it.mark != Mark::Asks);
        if above().is_some_and(|from| self.helpers_asking(from).contains(&it.id)) {
            Fares::Needs
        } else {
            it.stands(now)
        }
    }

    fn sent_by(&self, of: ThingId) -> impl Iterator<Item = &Thing> {
        self.rows.kin(of).filter(move |it| it.from == Some(of) && it.is_thread())
    }

    fn helpers_below<'a>(&'a self, of: ThingId, deep: usize, all: &mut Vec<&'a Thing>) {
        if deep < DEEP {
            for it in self.sent_by(of) {
                all.push(it);
                self.helpers_below(it.id, deep + 1, all);
            }
        }
    }

    /// The batch that this helper is in: that of the one on top. Nothing: it is none, or nobody said so.
    fn batch_above(&self, id: ThingId) -> Option<BatchId> {
        let mut it = self.thing(id)?;
        for _ in 0..DEEP {
            if it.batch.is_some() {
                break;
            }
            it = self.thing(it.from?)?;
        }
        it.batch
    }

    fn batch(&self, row: Option<&nova_model::Batch>, tops: &[&Thing]) -> Batch {
        let mut its = tops.to_vec();
        tops.iter().for_each(|top| self.helpers_below(top.id, 0, &mut its));
        its.sort_by_key(|it| (it.made, it.id));
        let put = row.map(|it| self.put_by_presses(it)).unwrap_or_default();
        let (now, mut works, mut waits, mut over) = (self.now(), vec![], vec![], vec![]);
        let mut stands = Vec::with_capacity(its.len());
        for it in &its {
            let fares = self.fares_now(it, now);
            stands.push((fares, it.over()));
            match fares {
                Fares::Needs | Fares::Stopped { failed: true } => {}
                Fares::Works | Fares::Quiet => works.push(it.id),
                Fares::Waits => waits.push(it.id),
                Fares::Done | Fares::Stopped { .. } | Fares::Aside => {
                    over.push((it.ended().unwrap_or(it.touched), it.id))
                }
            }
        }
        over.sort_by_key(|it| Reverse(*it));
        let stand = Stand::of(stands.into_iter());
        let by = row.and_then(|it| it.by.clone());
        let name = match &by {
            Some(StartedBy::Said { line: name, .. } | StartedBy::Named(name)) if !name.is_empty() => name.clone(),
            _ => tops.first().map(|it| it.name.clone()).unwrap_or_default(),
        };
        Batch {
            // Without its row nobody there knows of it.
            id: row.map(|it| it.id),
            by,
            name,
            began: its.iter().map(|it| it.made).min().unwrap_or_default(),
            ended: its.iter().filter_map(|it| it.ended()).max().filter(|_| stand.over()),
            works,
            waits,
            over: over.into_iter().map(|it| it.1).collect(),
            next: vec![],
            stays: its.iter().filter(|it| !it.over() && !self.ends_alone(it)).count(),
            // What needs the person stays in sight.
            away: stand.needs == 0 && its.iter().all(|it| put.away(it)),
            stand,
            all: its.into_iter().map(|it| it.id).collect(),
        }
    }

    /// Who begins later stands in the batch of the helper after whom it does, and else in that of its plan. Before anybody of
    /// it was started there is none.
    fn begin_next(&self, of: ThingId, all: &mut [Batch]) {
        let Some(plan) = self.plan(of) else { return };
        let own = BatchId::of_plan(plan);
        for next in self.still_to_begin(plan) {
            let its = |it: &Batch| match next.under {
                Some(under) => it.all.contains(&under),
                None => it.id == Some(own),
            };
            let of_plan = |it: &Batch| plan.steps.iter().filter_map(|it| it.thing).any(|id| it.all.contains(&id));
            let at = all.iter().position(its).or_else(|| all.iter().position(of_plan));
            if let Some(at) = at {
                all[at].next.push(next);
            }
        }
    }

    fn still_to_begin(&self, plan: &Plan) -> Vec<Next> {
        let to_begin = |step: &nova_model::plans::Step| {
            step.due && step.state == State::Todo && !step.proposed() && matches!(step.by, By::Helper(_))
        };
        let mut all = vec![];
        for (at, step) in plan.steps.iter().enumerate().filter(|(_, step)| to_begin(step)) {
            let needs = plan.needs(at);
            let open: Vec<_> =
                needs.iter().filter_map(|id| plan.step(*id)).filter(|it| it.state != State::Done).collect();
            let helper = |id: &ThingId| *id != plan.thing;
            let begun = open.iter().filter(|it| it.at_work()).filter_map(|before| {
                let thing = self.thing(before.thing.filter(helper)?)?;
                Some((thing.made, thing.id, before))
            });
            let last = begun.max_by_key(|it| (it.0, it.1));
            let before = last.map(|it| it.2).or(open.first());
            all.push(Next {
                step: step.id,
                name: called(&step.words),
                under: last.map(|it| it.1),
                after: before.map(|it| called(&it.words)).unwrap_or_default(),
            });
        }
        all
    }

    /// Within an agent's program only some can be stopped without the others.
    fn ends_alone(&self, it: &Thing) -> bool {
        let Kind::Thread { pick: Some(pick) } = &it.kind else { return !it.inside };
        let ends = |from| {
            let mut all = self.agents(from)?.iter();
            all.find(|agent| agent.name == of_account(&pick.agent).0).map(|agent| agent.can.ends_helper)
        };
        !it.inside || it.call.is_some() && it.from.and_then(ends).unwrap_or(false)
    }

    /// Those of it that are so now.
    fn in_batch(&self, batch: &Batch, is: impl Fn(&Put, &Thing) -> bool) -> Vec<ThingId> {
        let Some(row) = batch.id.and_then(|id| self.one::<nova_model::Batch>(id.0)) else { return vec![] };
        let put = self.put_by_presses(row);
        batch.all.iter().filter(|id| self.thing(**id).is_some_and(|it| is(&put, it))).copied().collect()
    }

    /// Everybody in it, as it was in sight, who can be stopped now, and nobody who comes later.
    pub fn stop_batch(&mut self, batch: &Batch) {
        let things = self.in_batch(batch, |_, it| !it.over() && self.ends_alone(it) && !self.stopping(it.id));
        let Some(id) = batch.id.filter(|id| !things.is_empty() && self.stops_here(ThingId(id.0))) else { return };
        let mut with = vec![];
        for id in &things {
            if self.thing(*id).is_some_and(|it| !it.inside) {
                with.extend(self.says_stopping(*id));
            }
        }
        let saw = |id: &ThingId| if let Act::Halt { task, .. } = self.halt(*id, false) { task } else { 0 };
        let tasks = things.iter().map(saw).collect();
        self.act(id.0, Act::Batch { batch: id, things, does: DoBatch::Stop, at: None, tasks, with });
    }

    /// Everybody in it, in one press.
    pub fn put_batch_away(&mut self, batch: &Batch) {
        let things = self.in_batch(batch, |put, it| !put.away(it));
        let Some(id) = batch.id.filter(|_| !things.is_empty()) else { return };
        self.out_of_sight(&things, &[], &things);
        let at = Some(self.settles_at());
        self.act(id.0, Act::Batch { batch: id, things, does: DoBatch::PutAway, at, tasks: vec![], with: vec![] });
    }

    /// Those of it that such a press took, and not one that was away before.
    pub fn bring_batch_back(&mut self, batch: &Batch) {
        let things = self.in_batch(batch, |put, it| put.took.contains(&it.id) || put.waits.contains(&it.id));
        let Some(id) = batch.id.filter(|_| !things.is_empty()) else { return };
        self.act(
            id.0,
            Act::Batch { batch: id, things, does: DoBatch::BringBack, at: None, tasks: vec![], with: vec![] },
        );
    }

    /// Whether the helpers of a session are shown as a board, on whichever computer the person said so last.
    pub fn shows_board(&self) -> bool {
        self.board().is_some_and(|it| it.on)
    }

    fn board(&self) -> Option<Board> {
        self.own_novas().filter_map(|(_, it)| it.board).max_by_key(|it| it.at)
    }

    /// One choice for all sessions, and for all computers of the person.
    pub fn show_as_board(&mut self, on: bool) {
        let at = self.now.max(self.board().map_or(0, |it| it.at + 1));
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Board { id, board: Board { on, at } });
        }
    }

    /// A computer that was away while the person chose hears of it once it is back.
    pub(crate) fn carry_board(&mut self) {
        let Some(board) = self.board() else { return };
        let old = |it: &Thing| it.board.is_none_or(|old| old.at < board.at);
        let lacks: Vec<_> =
            self.own_novas().filter(|(h, it)| self.hosts[*h].listed() && old(it)).map(|(_, it)| it.id).collect();
        lacks.into_iter().for_each(|id| self.act(id.0, Act::Board { id, board }));
    }

    /// Whom the presses for this batch put away, also the presses that its computer did not hear of yet.
    fn put_by_presses(&self, row: &nova_model::Batch) -> Put {
        let mut put = Put { took: row.away.iter().copied().collect(), ..Put::default() };
        for sending in self.slips.get(&row.id.0).into_iter().flat_map(Slip::waits) {
            match &sending.act {
                Act::Batch { does: DoBatch::PutAway, things, .. } => put.waits.extend(things),
                Act::Batch { does: DoBatch::BringBack, things, .. } => {
                    put.took.retain(|it| !things.contains(it));
                    put.waits.retain(|it| !things.contains(it));
                }
                _ => {}
            }
        }
        put
    }
}

/// Only a press puts a batch away. That a helper is settled does not: Nova does that by itself, too.
#[derive(Default)]
struct Put {
    took: HashSet<ThingId>,
    waits: HashSet<ThingId>,
}

impl Put {
    fn away(&self, it: &Thing) -> bool {
        // One of them that works again, or that the person brought back by itself, is in sight.
        let took = self.took.contains(&it.id) && (it.inside || it.settled);
        !it.busy() && (took || self.waits.contains(&it.id))
    }
}
