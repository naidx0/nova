//! What Nova does by itself.

use crate::{Desk, Need, Reach, models::models, words};
use nova_model::{
    Act, ItemId, Mark, Ms, Pick, Routine, RoutineId, Row, Thing, ThingId,
    routines::{Came, DoRoutine, Paused, Run, When, read},
};

/// What became of one routine in a turn, from how it was before to how it was left.
struct Net<'a> {
    id: RoutineId,
    was: &'a str,
    name: &'a str,
    now: &'a str,
    asks: bool,
}

impl Net<'_> {
    fn kept(&self) -> (RoutineId, [String; 3], bool) {
        (self.id, [self.was, self.name, self.now].map(Into::into), self.asks)
    }
}

/// What one turn did with routines.
pub struct Changed<'a> {
    all: Vec<Net<'a>>,
    /// Those that are not there any more: how each was, and what it was called.
    pub gone: Vec<(&'a str, &'a str)>,
    pub now: Vec<&'a Routine>,
}

impl Changed<'_> {
    /// There is something to take back, and it was not yet.
    pub fn undoes(&self) -> bool {
        !self.all.is_empty() && !(self.now.is_empty() && self.gone.is_empty())
    }

    /// Over the rows, when one of them alone does not say all of it: "2 routines replaced by 1".
    pub fn says(&self) -> Option<String> {
        let many = |n| words::many(n, "routine", "routines");
        match (self.gone.len(), self.now.len()) {
            (0, 0) if !self.all.is_empty() => Some("The routines are as before".into()),
            (0, 0 | 1) => None,
            (0, now) => Some(many(now)),
            (gone, 0) => Some(format!("{} removed", many(gone))),
            (gone, now) => Some(format!("{} replaced by {now}", many(gone))),
        }
    }
}

/// What goes on by itself, on all computers.
#[derive(Debug, Default, PartialEq)]
pub struct ByItself<'a> {
    /// These run when their time comes.
    pub run: Vec<RoutineId>,
    /// So many are there and do nothing.
    pub rest: usize,
    /// They were stopped, and these computers do not know it yet.
    pub late: Vec<&'a str>,
}

impl ByItself<'_> {
    /// In one line. Nothing for whoever has none.
    pub fn says(&self) -> Option<String> {
        let all = match (self.run.len(), self.rest) {
            (0, 0) => return None,
            (0, rest) => words::many(rest, "routine is stopped", "routines are stopped"),
            (run, _) => words::many(run, "routine still runs", "routines still run"),
        };
        Some(match &self.late[..] {
            [] => all,
            [one] => format!("{all}, on {one} as soon as it answers"),
            more => format!("{all}, on {} as soon as they answer", more.join(" and on ")),
        })
    }
}

impl Desk {
    /// Nobody begins with a routine any more, and whoever has some can see that they go on, stop them and take that back.
    pub fn by_itself_now(&self) -> ByItself<'_> {
        let mut now = ByItself::default();
        for it in self.routines() {
            if it.paused.is_none() {
                now.run.push(it.id);
                continue;
            }
            now.rest += 1;
            let off = |act: &Act| matches!(act, Act::Routine(DoRoutine::Pause { paused: true, .. }));
            let late = self.slips.get(&it.id.0).filter(|slip| slip.acts.iter().any(|it| off(&it.act)));
            if let Some(h) = late.map(|slip| slip.h).filter(|h| self.hosts[*h].reach != Reach::Here) {
                let name = &*self.hosts[h].called;
                if !now.late.contains(&name) {
                    now.late.push(name);
                }
            }
        }
        now
    }

    /// As they were made.
    pub fn routines(&self) -> Vec<&Routine> {
        let mut all: Vec<&Routine> = self.all().map(|it| it.0).collect();
        all.sort_unstable_by_key(|it| (it.made, it.id));
        all
    }

    pub fn routine(&self, id: RoutineId) -> Option<&Routine> {
        self.one(id.0)
    }

    /// Makes one from a sentence, on the computer of Nova. False when there is no time in it.
    pub fn add_routine(&mut self, text: &str) -> bool {
        self.put_routine(text, "", false)
    }

    /// One that was taken away, off again if it was off.
    fn put_routine(&mut self, text: &str, name: &str, off: bool) -> bool {
        let Some(h) = self.nova().and_then(|nova| self.host_of(nova.0)) else { return false };
        let fits = read(text).is_some();
        if fits {
            let id = RoutineId(self.luck.id(self.now));
            let name = Some(name.to_owned()).filter(|it| !it.is_empty());
            self.act_on(h, id.0, Act::Routine(DoRoutine::Put { id, text: text.trim().into(), project: None, name }));
            if off {
                self.act_on(h, id.0, Act::Routine(DoRoutine::Pause { id, paused: true }));
            }
        }
        fits
    }

    /// Another name, time or work for it. False when that is no time, or there is nothing to do.
    pub fn change_routine(&mut self, id: RoutineId, [name, when, what]: [&str; 3]) -> bool {
        let (Some(it), Some(when), what) = (self.routine(id), When::read(when), what.trim()) else { return false };
        // Nobody gave it the name that its words make.
        let name = Some(name.trim()).filter(|name| *name != it.called());
        if (&when, what) != (&it.when, &*it.what) || name.is_some() {
            let (project, text, name) = (it.project, format!("{}: {what}", when.words()), name.map(Into::into));
            if read(&text).is_none() {
                return false;
            }
            self.act(id.0, Act::Routine(DoRoutine::Put { id, text, project, name }));
        }
        true
    }

    /// What the turn around this step did with routines, all of it as one.
    pub fn changed_routines(&self, thing: ThingId, item: ItemId) -> Changed<'_> {
        let mut all: Vec<Net> = vec![];
        let sets = self.chat(thing).and_then(|chat| Some(chat.routines(chat.item(item)?.n))).unwrap_or_default();
        for (id, set) in sets {
            let id = RoutineId(id.0);
            match all.iter_mut().find(|it| it.id == id) {
                Some(it) => (it.now, it.asks) = (&set.now, set.asks),
                None => all.push(Net { id, was: &set.was, name: &set.name, now: &set.now, asks: set.asks }),
            }
        }
        let mut now: Vec<&Routine> = vec![];
        for it in all.iter().filter(|it| !it.now.is_empty()) {
            let is = self.routine(it.id).or_else(|| self.routines().into_iter().find(|r| r.covers(it.now)));
            now.extend(is.filter(|is| now.iter().all(|it| it.id != is.id)));
        }
        let gone =
            |it: &&Net| it.now.is_empty() && !it.was.is_empty() && !self.routines().iter().any(|r| r.covers(it.was));
        let gone = all.iter().filter(gone).map(|it| (it.was, it.name)).collect();
        // What the person changed since then is theirs.
        let since = |it: &Net| self.routine(it.id).is_some_and(|is| !it.now.is_empty() && !is.covers(it.now));
        all.retain(|it| it.was != it.now && !since(it));
        Changed { all, gone, now }
    }

    /// All of that as it was before.
    pub fn undo_routines(&mut self, thing: ThingId, item: ItemId) {
        let all: Vec<_> = self.changed_routines(thing, item).all.iter().map(Net::kept).collect();
        let mut again = vec![];
        for (id, [was, name, now], asks) in all {
            match (was.is_empty(), now.is_empty(), self.routine(id)) {
                (true, _, Some(_)) => self.do_routine(DoRoutine::Drop { id }),
                (false, false, Some(it)) => {
                    let (project, name) = (it.project, Some(name));
                    self.act(id.0, Act::Routine(DoRoutine::Put { id, text: was, project, name }));
                }
                (false, true, _) => again.push((was, name, asks)),
                _ => {}
            }
        }
        for (was, name, off) in again {
            if !self.routines().iter().any(|it| it.covers(&was)) {
                self.put_routine(&was, &name, off);
            }
        }
    }

    /// When it comes next and how far the clock at the wall is ahead, for `words::comes`. Else why it does not.
    pub fn due_next(&self, it: &Routine) -> Result<(Ms, Ms), String> {
        Err(match (&it.paused, it.next) {
            (Some(Paused::WentWrong(_)), _) => "Paused".into(),
            // Its switch says that it is off, and the name needs the room.
            (Some(Paused::ByYou), _) => {
                let due = words::due(&it.when);
                due.strip_prefix("Every day at ").map(Into::into).unwrap_or(due)
            }
            _ if self.waits_in(it) => "Waits for you".into(),
            _ if it.runs.iter().any(|run| run.came == Came::Runs) => "At it now".into(),
            (_, Some(at)) => return Ok((at, self.ahead)),
            _ => words::due(&it.when),
        })
    }

    /// Who does it: the one that is chosen, or that did it last. Nothing: nobody did yet.
    pub fn routine_by(&self, it: &Routine) -> Option<String> {
        let pick = it.pick.as_ref().or_else(|| it.runs.iter().find_map(|run| run.by.as_ref()))?;
        Some(self.run_by(it.id, pick))
    }

    fn run_by(&self, id: RoutineId, pick: &Pick) -> String {
        let all = self.host_of(id.0).map(|h| models(&self.hosts[h].agents)).unwrap_or_default();
        let is = all.into_iter().find(|it| it.agent == pick.agent && (it.id == pick.model || pick.model.is_none()));
        let bare = || pick.model.clone().unwrap_or_else(|| pick.agent.clone());
        is.map_or_else(bare, |it| if pick.model.is_none() { it.program } else { it.name })
    }

    /// Who could do it, each program with its models: whoever is signed in there and asks before it acts.
    pub fn routine_models(&self, id: RoutineId) -> Vec<(String, Vec<(String, Pick)>)> {
        let Some(h) = self.host_of(id.0) else { return vec![] };
        let mut all = vec![];
        for agent in self.hosts[h].agents.iter().filter(|it| it.can.alone) {
            let its = models(std::slice::from_ref(agent)).into_iter().filter(|it| it.signed_in);
            let its: Vec<_> = its.map(|it| (it.name, Pick { agent: it.agent, model: it.id, effort: None })).collect();
            all.extend((!its.is_empty()).then(|| (agent.label.clone(), its)));
        }
        all
    }

    /// Its run asks the person something.
    pub fn waits_in(&self, it: &Routine) -> bool {
        let asks = |run: &Run| run.thing.and_then(|t| self.thing(t)).is_some_and(|t| t.mark == Mark::Asks);
        it.runs.iter().any(|run| run.came == Came::Runs && asks(run))
    }

    pub fn do_routine(&mut self, act: DoRoutine) {
        let (DoRoutine::Put { id, .. }
        | DoRoutine::Pause { id, .. }
        | DoRoutine::Limit { id, .. }
        | DoRoutine::Model { id, .. }
        | DoRoutine::Now { id }
        | DoRoutine::Drop { id }) = &act;
        self.act(id.0, Act::Routine(act));
    }

    /// What Nova did by itself and cannot go on with before the person said something: what has waited longest.
    pub fn run_that_asks(&self) -> Option<&Thing> {
        self.needs()
            .iter()
            .filter_map(|it| if let Need::Asks(id) = it { self.thing(*id) } else { None })
            .find(|it| self.by_itself(it))
    }

    /// A run of a routine, or a thread that one started. It stands under its routine and in no other list.
    pub fn by_itself(&self, thing: &Thing) -> bool {
        let from = std::iter::successors(Some(thing), |it| self.thing(it.from?));
        // No chain is longer. Two that name each other would be one without an end.
        from.take(8).any(|it| it.routine.is_some())
    }
}

/// How a row looks once the host has done this. When it is due next only the host knows.
pub(crate) fn apply(act: &DoRoutine, row: Option<Row>, at: Ms) -> Option<Row> {
    let mut row = match (act, row) {
        (DoRoutine::Drop { .. }, _) => return None,
        (DoRoutine::Put { id, text, project, name }, None) => {
            let ((when, what), name) = (read(text)?, name.clone().unwrap_or_default());
            return Some(Row::Routine(Routine { name, ..Routine::new(*id, what, when, *project, at) }));
        }
        (_, row) => row?,
    };
    if let Row::Routine(it) = &mut row {
        match act {
            DoRoutine::Put { text, project, name, .. } => {
                if let Some((when, what)) = read(text) {
                    (it.when, it.what, it.project) = (when, what, *project);
                }
                it.name = name.clone().unwrap_or_else(|| std::mem::take(&mut it.name));
            }
            DoRoutine::Pause { paused, .. } => it.paused = paused.then_some(Paused::ByYou),
            DoRoutine::Limit { a_day, minutes, .. } => (it.a_day, it.minutes) = (*a_day, *minutes),
            DoRoutine::Model { pick, .. } => (it.pick, it.chosen) = (pick.clone(), pick.is_some()),
            DoRoutine::Now { .. } | DoRoutine::Drop { .. } => {}
        }
    }
    Some(row)
}
