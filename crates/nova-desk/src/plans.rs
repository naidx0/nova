//! What is to be done in a thread, step by step, as the person changes it and starts it.

use crate::{Desk, words};
use nova_model::{
    Act, Body, ItemId, Kind, Ms, Pick, PlanId, Rev, Row, StepId, StepState, Thing, ThingId, Who, called, of_account,
    plain,
    plans::{By, DoPlan, Holds, Plan, Set, State, Step, Then, What, Wish},
};
use std::collections::HashSet;
use uuid::Uuid;

/// How far a step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Far {
    ToCome,
    Works,
    /// For the person.
    Waits,
    Done,
    Stopped,
    /// At the limit of its agent, which is no fault.
    Limit,
}

/// What is worked by in a thread: its plan, or else the list that its agent keeps for itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Doing<'a> {
    /// How far each is, and what it is called.
    pub steps: Vec<(Far, String)>,
    /// The one that says most: what needs the person, else what is at work.
    pub at: usize,
    /// Its words. Before anything has begun, what the plan is for.
    pub says: String,
    /// It is a plan with a page of its own.
    pub page: bool,
    /// The parts of it that have a name, each with its first step.
    pub parts: Vec<(usize, &'a str)>,
}

impl<'a> Doing<'a> {
    pub fn of(it: &'a Plan) -> Option<Self> {
        let steps: Vec<_> = it.real().map(|step| (far(step), called(&step.words))).collect();
        let first = |far: &Far| steps.iter().position(|(is, _)| is == far);
        let at = [Far::Waits, Far::Works, Far::Stopped, Far::Limit, Far::ToCome].iter().find_map(first).unwrap_or(0);
        let named = !it.title.is_empty() && (it.over() || !it.begun());
        // Nobody is at the next step until somebody presses Start.
        let rests = it.begun() && !goes(it) && steps.get(at)?.0 == Far::ToCome;
        let says = if named {
            plain(&it.title)
        } else if rests {
            words::left(steps.iter().filter(|(far, _)| *far == Far::ToCome).count())
        } else {
            steps.get(at)?.1.clone()
        };
        (!steps.is_empty()).then_some(Self { steps, at, says, page: true, parts: vec![] })
    }

    fn of_list(list: &'a nova_model::Plan) -> Option<Self> {
        let one = |step: &nova_model::Step| match step.state {
            StepState::Done => Far::Done,
            StepState::Now => Far::Works,
            StepState::Todo => Far::ToCome,
        };
        let begins = list.phases.iter().scan(0, |at, part| Some(std::mem::replace(at, *at + part.steps.len())));
        let named = begins.zip(&list.phases).filter(|(_, part)| !part.name.is_empty() && !part.steps.is_empty());
        let parts = named.map(|(from, part)| (from, &*part.name)).collect();
        let steps: Vec<_> = list.phases.iter().flat_map(|p| &p.steps).map(|it| (one(it), called(&it.text))).collect();
        // Between two steps it is at the next one.
        let done = steps.iter().filter(|(far, _)| *far == Far::Done).count();
        let now = steps.iter().position(|(far, _)| *far == Far::Works);
        let at = now.unwrap_or(done.min(steps.len().saturating_sub(1)));
        let says = steps.get(at)?.1.clone();
        Some(Self { steps, at, says, page: false, parts })
    }

    /// Each step is done.
    pub fn over(&self) -> bool {
        self.steps.iter().all(|(far, _)| *far == Far::Done)
    }

    /// How far each step is, those around the one it is at when there are many.
    pub fn circles(&self) -> impl Iterator<Item = Far> {
        let from = self.at.saturating_sub(MOST / 2).min(self.steps.len().saturating_sub(MOST));
        self.each().skip(from).take(MOST)
    }

    /// How far each step is, while somebody works at it.
    pub fn each(&self) -> impl Iterator<Item = Far> {
        self.steps.iter().enumerate().map(|(at, (far, _))| match far {
            // The agent does not say where it is, only what is behind it.
            Far::ToCome if at == self.at && !self.page => Far::Works,
            far => *far,
        })
    }

    pub fn done(&self) -> usize {
        self.steps.iter().filter(|(far, _)| *far == Far::Done).count()
    }

    /// The steps that are left, each by its place.
    pub fn left(&self) -> Vec<usize> {
        (0..self.steps.len()).filter(|at| self.steps[*at].0 != Far::Done).collect()
    }

    /// Those of them that have a line where there are so many lines, and how many more there are. All that is done has one
    /// line, and so has how many more. Two that failed go first, then what runs, then what comes, and they stand as in the plan.
    pub fn near(&self, lines: usize) -> (Vec<usize>, usize) {
        let mut left = self.left();
        let room = lines - usize::from(self.done() > 0);
        if left.len() <= room {
            return (left, 0);
        }
        let failed: Vec<_> = left.iter().copied().filter(|at| self.steps[*at].0 == Far::Stopped).take(2).collect();
        left.sort_by_key(|at| match self.steps[*at].0 {
            _ if *at == self.at || failed.contains(at) => 0,
            Far::Works | Far::Waits | Far::Limit => 1,
            Far::ToCome => 2,
            Far::Stopped | Far::Done => 3,
        });
        let more = left.split_off(room - 1).len();
        left.sort_unstable();
        (left, more)
    }

    pub fn count(&self) -> String {
        if self.steps.len() == 1 { "one step".into() } else { format!("{} steps", self.steps.len()) }
    }

    /// For who does not see the circles.
    pub fn heard(&self) -> String {
        let ((far, words), count) = (&self.steps[self.at], self.steps.len());
        if *words != self.says {
            return format!("{}, a plan of {}", self.says, self.count());
        }
        let state = if self.page && !far.words().is_empty() { format!(", {}", far.words()) } else { String::new() };
        format!("{}, step {} of {count}{state}", self.says, self.at + 1)
    }
}

/// More steps than this are not told apart as circles.
const MOST: usize = 12;

pub fn far(step: &Step) -> Far {
    match step.state {
        State::Todo => Far::ToCome,
        State::Works => Far::Works,
        State::Waits => Far::Waits,
        State::Done => Far::Done,
        State::Stopped(_) if step.state.at_limit() => Far::Limit,
        State::Stopped(_) => Far::Stopped,
    }
}

impl Far {
    /// Nothing before it begins.
    pub fn words(self) -> &'static str {
        match self {
            Self::ToCome => "",
            Self::Works => "running",
            Self::Waits => "needs you",
            Self::Done => "done",
            Self::Stopped => "stopped",
            Self::Limit => "waiting for the plan limit to reset",
        }
    }
}

/// Something of it is at work or will be.
pub fn goes(it: &Plan) -> bool {
    it.at_work() || it.steps.iter().any(|step| step.due && step.state == State::Todo)
}

/// How far it is, once it goes on.
pub fn plan_says(it: &Plan) -> String {
    let done = it.real().filter(|step| step.state == State::Done).count();
    if goes(it) || it.begun() { format!("{} done", words::plan(done, it.real().count())) } else { String::new() }
}

/// A quiet line under a step, and what can be pressed at its end.
pub struct Under {
    /// What it is of: `wish`, `now`, `old` or `past`.
    pub of: &'static str,
    pub says: String,
    pub since: Option<Ms>,
    /// The thread that it is about.
    pub to: Option<ThingId>,
    pub acts: Vec<(&'static str, DoPlan)>,
}

/// That it began with other words than stand there now, and how it is called to try it with these.
fn old_says(step: &Step) -> Option<(String, &'static str)> {
    let old = step.old.as_ref().filter(|_| step.then != Some(Then::Again))?;
    let (how, again) = match step.state {
        State::Todo => return None,
        State::Works | State::Waits => ("Working", "Run again"),
        State::Done => ("Done", "Run again"),
        State::Stopped(_) => ("Tried", "Retry"),
    };
    Some((format!("{how} with the earlier text: {}", called(old)), again))
}

/// What is proposed for a step that is there already.
fn wish_says(step: &Step, wish: &Wish) -> Option<String> {
    let from = if wish.from.is_some() { "Proposed" } else { "Also edited on another device" };
    Some(match &wish.what {
        What::New => return None,
        What::Gone => format!("{from}: remove this step"),
        What::DoneWhen(done) => format!("{from}: Done when {}", plain(done)),
        What::Words { words, done_when } => {
            let done = done_when.as_ref().map_or(String::new(), |done| format!(" Done when {}", plain(done)));
            if *words == step.words { format!("{from}:{done}") } else { format!("{from}: {}{done}", plain(words)) }
        }
    })
}

/// How it went before.
fn past_says(step: &Step) -> Option<String> {
    let last = step.before.first()?;
    Some(match step.before.len() {
        1 => format!("Tried once before: {}", last.came),
        n => format!("Tried {n} times before, last result: {}", last.came),
    })
}

impl Desk {
    /// The agent of the helper who does this step of the plan of `thing`, or will. Nothing where the thread does it itself.
    pub fn helps_with<'a>(&'a self, thing: ThingId, step: &'a Step) -> Option<&'a str> {
        let By::Helper(pick) = &step.by else { return None };
        let own = step.thing.map(|it| self.provider(it)).filter(|it| !it.is_empty());
        let picked = || pick.as_ref().map(|it| of_account(&it.agent).0);
        Some(own.or_else(picked).unwrap_or_else(|| self.provider(thing)))
    }

    /// What goes on by a plan or a list. Nothing when nothing of it is left to do.
    pub fn doing(&self, thing: ThingId) -> Option<Doing<'_>> {
        if let Some(it) = self.plan(thing).filter(|it| !it.over()).and_then(Doing::of) {
            return Some(it);
        }
        Doing::of_list(self.plan_now(thing)?.1).filter(|it| !it.over())
    }

    /// The list that the agent keeps for itself, also when all of it is done.
    pub fn list_of(&self, thing: ThingId) -> Option<Doing<'_>> {
        Doing::of_list(self.own_list(thing)?.1)
    }

    /// What stands quietly under a step, when there is more to say than its words.
    pub fn step_says(&self, it: &Plan, at: usize) -> Option<String> {
        let step = it.steps.get(at)?;
        let opens = || self.step_opens(step).map(|(until, ahead)| words::plan_opens(until, self.now(), ahead));
        let line = || opens().or_else(|| self.thing(step.thing?).map(|thing| thing.line.clone()));
        let later = || self.goes_on_later(step.thing?).map(|it| it.1);
        let said = match &step.state {
            State::Works | State::Waits => match step.then {
                Some(Then::Stop) => "Stopping".into(),
                Some(Then::Again) => "Stopping, then restarting".into(),
                None => line().unwrap_or_default(),
            },
            State::Done => step.came.clone(),
            State::Stopped(why) if step.state.at_limit() => {
                later().or_else(opens).unwrap_or_else(|| words::of_note(why).into())
            }
            State::Stopped(why) => why.clone(),
            State::Todo => {
                let named = |all: &[StepId]| {
                    let name = |id: &StepId| Some(format!("“{}”", called(&it.step(*id)?.words)));
                    words::and(all.iter().filter_map(name).collect())
                };
                match it.holds(at).filter(|_| step.due) {
                    Some(Holds::Folder(id)) => format!("After {}, which uses the same folder", named(&[id])),
                    Some(Holds::Here(id)) => format!("After {}", named(&[id])),
                    Some(Holds::Full(_)) => "Next, when a slot is free".into(),
                    Some(Holds::Needs(needs)) if step.needs.is_some() => format!("After {}", named(&needs)),
                    _ if at > 0 && it.needs(at) == it.needs(at - 1) => "At the same time".into(),
                    _ => match &step.needs {
                        Some(needs) if needs.is_empty() && at > 0 => "Starts right away".into(),
                        Some(needs) if !needs.is_empty() => format!("After {}", named(needs)),
                        _ => String::new(),
                    },
                }
            }
        };
        let said = plain(&said);
        (!said.is_empty()).then_some(said)
    }

    /// When the plan opens that a step waits for, and how far the clock at the wall is ahead. Nothing once it was told to go on
    /// then: that is what it says.
    pub fn step_opens(&self, step: &Step) -> Option<(Ms, Ms)> {
        let thing = step.thing.filter(|_| step.then.is_none())?;
        match far(step) {
            Far::Works | Far::Waits => self.waits_for_plan(thing),
            Far::Limit if self.goes_on_later(thing).is_none() => {
                let until = self.thing(thing)?.limit?.until.filter(|until| *until > self.now())?;
                Some((until, self.ahead))
            }
            _ => None,
        }
    }

    /// Everything there is to say about a step, quietly, from top to bottom. That it has nothing to say `now` is said too.
    pub fn under(&self, it: &Plan, at: usize) -> Vec<Under> {
        let Some(step) = it.steps.get(at) else { return vec![] };
        let (thing, id, far) = (it.thing, step.id, far(step));
        let line = |of, says, acts| Under { of, says, since: None, to: None, acts };
        let wish = |what: &What| {
            let one = |(name, take)| (name, DoPlan::Wish { thing, step: id, what: what.clone(), take });
            [(words::TAKE_IT, true), (words::DISCARD, false)].map(one).into()
        };
        if step.proposed() {
            return vec![line("wish", "Proposed".into(), wish(&What::New))];
        }
        let again = |name| (name, DoPlan::Again { thing, step: id, times: step.before.len() as u32 });
        let wishes = step.wishes.iter().filter_map(|it| Some(line("wish", wish_says(step, it)?, wish(&it.what))));
        let mut all: Vec<_> = wishes.collect();
        let (says, since) = (self.step_says(it, at), self.step_since(it, step));
        let to = step.thing.filter(|_| far != Far::ToCome && (says.is_some() || since.is_some()));
        // Before its plan is open it would only meet the limit again.
        let open = || self.step_opens(step).is_none() && step.thing.is_none_or(|it| self.goes_on_later(it).is_none());
        let stopped = (far == Far::Stopped || far == Far::Limit && open()) && step.old.is_none();
        let now = line("now", says.unwrap_or_default(), stopped.then(|| again("Retry")).into_iter().collect());
        all.push(Under { since, to, ..now });
        if let Some((says, name)) = old_says(step) {
            let tell = step.thing.map(|_| ("Send a message", DoPlan::Tell { thing, step: id }));
            all.push(line("old", says, tell.into_iter().chain([again(name)]).collect()));
        }
        if let Some((says, last)) = past_says(step).zip(step.before.first()) {
            all.push(Under { to: last.thing, ..line("past", says, vec![]) });
        }
        all
    }

    /// What has each step again that stopped, when nothing of the plan is at work and nothing will be before that. Nothing: it
    /// goes on, it is over, it waits for a limit, or one can start it.
    pub fn again_all(&self, it: &Plan) -> Vec<DoPlan> {
        let all = it.steps.iter().enumerate().filter(|(_, step)| matches!(step.state, State::Stopped(_)));
        let again =
            |at| self.under(it, at).into_iter().flat_map(|it| it.acts).find(|it| matches!(it.1, DoPlan::Again { .. }));
        let acts: Option<Vec<_>> = all.clone().map(|(at, _)| again(at).map(|it| it.1)).collect();
        let behind: HashSet<_> = all.flat_map(|(_, step)| it.behind(step.id)).collect();
        let goes = |step: &Step| step.due && step.state == State::Todo && !behind.contains(&step.id);
        if it.at_work() || it.can_start() || it.steps.iter().any(goes) { vec![] } else { acts.unwrap_or_default() }
    }

    /// Who does a step and where: as short as it can be, and whole.
    pub fn step_by(&self, it: &Plan, step: &Step) -> [String; 2] {
        let name = match &step.by {
            By::Here => "This session".to_string(),
            By::Helper(None) => "A helper".into(),
            By::Helper(Some(pick)) => self.pick_name(it.thing, pick).0,
        };
        // Folders differ at their end.
        let last = step.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
        let on = step.on.as_ref().map(|it| format!(" on {}", it.name)).unwrap_or_default();
        [last, &step.folder].map(|to| if to.is_empty() { format!("{name}{on}") } else { format!("{name} in {to}{on}") })
    }

    /// Since when a step is at work, when it has a thread of its own. While that waits for its plan nobody works.
    pub fn step_since(&self, it: &Plan, step: &Step) -> Option<Ms> {
        let thing = step.thing.filter(|thing| *thing != it.thing && step.state == State::Works)?;
        self.thing(thing).filter(|it| !it.waits_for_plan()).map(|thing| thing.made)
    }

    /// The plan of a thread, as soon as something is in it.
    pub fn plan(&self, thing: ThingId) -> Option<&Plan> {
        self.one(PlanId::of(thing).0).filter(|it: &&Plan| !it.blank())
    }

    /// The one that its agent took away, by the words of that line, while it can still come back.
    pub fn plan_can_come_back(&self, thing: ThingId, called: &str) -> bool {
        let gone = self.one::<Plan>(PlanId::of(thing).0).filter(|it| it.gone && !self.is_guest(thing));
        gone.is_some_and(|it| it.called() == called)
    }

    /// The plan that the agent wrote as the last thing in this talk and that nobody has started yet. Once the person has said
    /// something else it is only the line over the box, unless they put it aside before that. Nobody begins it here when the
    /// session went on elsewhere.
    pub fn plan_comes(&self, thing: ThingId) -> Option<&Plan> {
        let it = self.plan(thing).filter(|it| it.waits() && !self.is_guest(thing) && !self.is_left(thing))?;
        let last = self.chat(thing)?.newest().find_map(|it| match &it.body {
            Body::Said(said) if !matches!(said.by, Who::Agent(_)) => Some(false),
            Body::Did(did) if did.what == nova_model::What::Plan && did.no.is_none() => Some(true),
            _ => None,
        });
        (last == Some(true) || self.keeps_plan(it) && !self.thing(thing)?.settled).then_some(it)
    }

    /// The list that the agent keeps for itself, when there is one in what is open here.
    pub fn own_list(&self, thing: ThingId) -> Option<(ItemId, &nova_model::Plan)> {
        self.chat(thing)?
            .newest()
            .find_map(|it| if let Body::Plan(plan) = &it.body { Some((it.id, plan)) } else { None })
    }

    /// The plan that this thread does a step of, and which.
    pub fn step_of(&self, thing: ThingId) -> Option<(&Plan, &Step)> {
        let home = self.thing(thing)?.from.unwrap_or(thing);
        let at = |home| {
            let it = self.plan(home)?;
            let its = |step: &&Step| step.thing == Some(thing) && (home != thing || step.at_work());
            Some((it, it.steps.iter().find(its)?))
        };
        at(home).or_else(|| at(thing))
    }

    /// The steps that go on once this thread is done with its own.
    pub fn frees(&self, thing: ThingId) -> Vec<&Step> {
        let Some((it, step)) = self.step_of(thing) else { return vec![] };
        let behind = it.behind(step.id);
        it.steps.iter().filter(|step| step.due && behind.contains(&step.id)).collect()
    }

    /// What an answer to this thread sets free, in one sentence.
    pub fn goes_on(&self, thing: ThingId) -> Option<String> {
        let all = self.frees(thing);
        let mut names: Vec<_> = all.iter().take(2).map(|it| format!("“{}”", called(&it.words))).collect();
        match all.len() {
            0 => return None,
            1 | 2 => {}
            n => names.push(format!("{} more", n - 2)),
        }
        Some(format!("Then {} {}", words::and(names), if all.len() == 1 { "continues" } else { "continue" }))
    }

    /// Models that a helper of this thread could have beside its own: those of its other steps, then those that were
    /// used last on its computer.
    pub fn picks_lately(&self, thing: ThingId) -> Vec<Pick> {
        let h = self.rows.get(&thing.0).map(|row| row.h);
        let steps = self.plan(thing).into_iter().flat_map(|it| &it.steps);
        let of_steps = steps.filter_map(|step| if let By::Helper(pick) = &step.by { pick.clone() } else { None });
        let mut threads: Vec<(&Thing, usize)> = self.all().filter(|(_, at)| Some(*at) == h).collect();
        threads.sort_by_key(|(it, _)| std::cmp::Reverse(it.touched));
        let picked = |it: &Thing| if let Kind::Thread { pick } = &it.kind { pick.clone() } else { None };
        let of_threads = threads.into_iter().filter_map(|(it, _)| picked(it));
        let own = self.thing(thing).and_then(picked);
        let here = |pick: &Pick| self.agents(thing).is_some_and(|all| all.iter().any(|it| it.name == pick.agent));
        let mut seen = HashSet::new();
        let others = of_steps.chain(of_threads).filter(here).filter(|pick| Some(pick) != own.as_ref());
        others.filter(|it| seen.insert((it.agent.clone(), it.model.clone()))).collect()
    }

    pub fn do_plan(&mut self, mut act: DoPlan) {
        let (thing, about) = (act.thing(), PlanId::of(act.thing()).0);
        let Some(h) = self.host_of(thing.0) else { return };
        if let DoPlan::Stop { step, seen, .. } = &mut act {
            // Its computer does not have this one yet, so it cannot have begun anew there.
            let new = matches!(self.under.get(&about), Some(None));
            *seen = self.plan(thing).filter(|_| !new).map(|it| it.run(*step));
            if self.away(h) {
                return self.say_note(&words::no_stop(self.who_is_away(h)));
            }
            if self.waits_already(about, &Act::Plan(act.clone())) {
                return;
            }
        }
        if let DoPlan::Step { step, set: Set::Words { words, .. }, .. } = &act
            && let Some(last) =
                self.slips.get_mut(&about).and_then(|slip| slip.acts.last_mut()).filter(|last| !last.said)
            && let Act::Plan(DoPlan::Step { step: same, set: Set::Words { words: before, .. }, .. }) = &mut last.act
            && same == step
        {
            // Of what was written in a step while its computer is away only the last words count.
            before.clone_from(words);
        } else {
            self.note(h, about, Act::Plan(act));
        }
        self.send_off(h, about);
    }

    /// A step behind this one, or on top.
    pub fn new_step(&mut self, thing: ThingId, after: Option<StepId>, words: &str) -> StepId {
        let step = StepId(self.luck.id(self.now));
        self.do_plan(DoPlan::Step { thing, step, set: Set::New { words: words.into(), after } });
        step
    }

    /// All of it, with its page.
    pub fn remove_plan(&mut self, thing: ThingId) {
        if self.plan(thing).is_some() {
            self.do_plan(DoPlan::Remove { thing });
            self.stale = true;
            self.places.forget(crate::View::Plan(thing));
        }
    }

    /// The person put this offer away, here or on another of their computers. A plan that is written anew is offered again.
    pub fn is_put_off(&self, it: &Plan) -> bool {
        let slip = self.slips.get(&PlanId::of(it.thing).0);
        let pressed = slip.into_iter().flat_map(|slip| slip.waits()).filter_map(|sending| match sending.act {
            Act::Plan(DoPlan::PutOff { version, away, .. }) => Some((version, away)),
            _ => None,
        });
        match pressed.last() {
            Some((version, away)) if version == it.version() => away,
            _ => self.thing(it.thing).is_some_and(|home| it.is_put_off(home)),
        }
    }

    /// Puts the offer that stands there away for every window and computer of the person. That version, for `plan_back`.
    pub fn put_plan_off(&mut self, thing: ThingId) -> Option<Uuid> {
        let version = self.plan(thing).filter(|it| it.waits() && !self.is_guest(thing))?.version();
        self.do_plan(DoPlan::PutOff { thing, version, away: true });
        Some(version)
    }

    pub fn plan_back(&mut self, thing: ThingId, version: Uuid) {
        self.off_only_here.retain(|it| it.0 != thing);
        self.do_plan(DoPlan::PutOff { thing, version, away: false });
    }

    /// Offers that were put away and whose computer has a Nova that cannot keep that. Whoever asks keeps it for itself.
    pub fn take_off_only_here(&mut self) -> Vec<(ThingId, Rev)> {
        let all = std::mem::take(&mut self.off_only_here);
        let now = |(thing, version): (ThingId, Uuid)| {
            self.plan(thing).filter(|it| it.version() == version).map(|it| (thing, it.rev))
        };
        all.into_iter().filter_map(now).collect()
    }

    pub fn start_plan(&mut self, thing: ThingId) {
        if let Some(plan) = self.plan(thing).filter(|it| it.can_start()) {
            self.do_plan(plan.start());
        }
    }

    /// Tries a step again, as often as the person sees that it was tried.
    pub fn step_again(&mut self, thing: ThingId, step: StepId) {
        if let Some(times) = self.plan(thing).and_then(|it| it.step(step)).map(|step| step.before.len() as u32) {
            self.do_plan(DoPlan::Again { thing, step, times });
        }
    }
}

/// How a plan looks once the host has done this. What it refuses changes nothing.
pub(crate) fn apply(act: &DoPlan, row: Option<Row>, at: Ms) -> Option<Row> {
    let mut it = match row {
        Some(Row::Plan(it)) => it,
        None => Plan::new(act.thing(), at),
        other => return other,
    };
    if let DoPlan::Tell { step, .. } = act {
        it.steps.iter_mut().filter(|it| it.id == *step).for_each(|it| it.old = None);
    }
    let _ = it.does(act);
    Some(Row::Plan(it))
}

/// Words of the person that must not be lost with an act that was refused.
pub(crate) fn words_in(act: &Act) -> Option<(ThingId, String)> {
    let Act::Plan(act) = act else { return None };
    let words = match act {
        DoPlan::Step {
            set: Set::Words { words, .. } | Set::New { words, .. } | Set::DoneWhen { words, .. }, ..
        } => words,
        DoPlan::Why { why, .. } => why,
        _ => return None,
    };
    (!words.trim().is_empty()).then(|| (act.thing(), words.clone()))
}
