//! A plan that a person and their agents write together, and what came of each step. It belongs to a thread. What an
//! agent keeps as its own list in a turn is something else: `Body::Plan`.
//!
//! What a press changes is worked out here, so that a window shows it at once and the host does the same.

use crate::{ItemId, Ms, Pick, PlanId, Rev, StepId, StepState, ThingId, WorkspaceId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// So many steps are at work at the same time, as long as the person says nothing else, and at most.
pub const AT_ONCE: u32 = 3;
pub const MOST_AT_ONCE: u32 = 8;
pub const STEPS: usize = 60;
/// The longest words of a step, and of a title, in bytes.
pub const WORDS: usize = 4_000;
pub const TITLE: usize = 300;
/// What stands beside one step at most.
const WISHES: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub id: PlanId,
    pub rev: Rev,
    /// A thread has one plan.
    pub thing: ThingId,
    pub title: String,
    /// One sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub steps: Vec<Step>,
    pub at_once: u32,
    /// Steps in one folder may be at work at the same time. Only the person says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub together: bool,
    /// How often it was started.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub starts: u32,
    /// Where its helpers work. Nothing: where the thread does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<WorkspaceId>,
    /// The person removed it. It lies here until they take that back or the next one is written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    pub made: Ms,
}

/// Another computer. It is known by its id: the name is what it was called when the step was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elsewhere {
    pub host: crate::HostId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub words: String,
    /// What tells that it is done.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub done_when: String,
    /// What has to be done before it. Nothing said: the one above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<StepId>>,
    #[serde(default)]
    pub by: By,
    /// Where it works, below the folder of the project. Empty: anywhere in it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Its helper works in a copy of the project that nobody else is in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy: bool,
    /// Its helper works on this other computer of the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Elsewhere>,
    pub state: State,
    /// Start was pressed with this in it: it begins as soon as nothing holds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub due: bool,
    /// What happens once it has come to rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Then>,
    /// The thread that is at it or did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<ThingId>,
    /// What came of it, on one line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub came: String,
    /// The words it began with, when others stand there by now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    /// The person wrote these words, so an agent only proposes others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yours: bool,
    /// What stands beside it until the person takes or leaves it: one of each agent, and all that the person wrote on
    /// devices that did not hear of each other.
    #[serde(rename = "wish", default, skip_serializing_if = "Vec::is_empty", with = "one_or_more")]
    pub wishes: Vec<Wish>,
    /// How it went before, the last time first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<Past>,
}

/// One is written as itself, as it lies in files since there could only be one.
mod one_or_more {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Wish;

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Read {
        One(Wish),
        More(Vec<Wish>),
    }

    pub fn serialize<S: Serializer>(all: &[Wish], to: S) -> Result<S::Ok, S::Error> {
        if let [one] = all { one.serialize(to) } else { all.serialize(to) }
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Vec<Wish>, D::Error> {
        Ok(match Read::deserialize(from)? {
            Read::One(one) => vec![one],
            Read::More(all) => all,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The thread that has the plan.
    #[default]
    Here,
    /// A thread of its own, with this agent or the one that the plan's thread has.
    Helper(Option<Pick>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Todo,
    Works,
    /// Only the person can go on.
    Waits,
    Done,
    /// And why.
    Stopped(String),
}

/// Why a step stands whose agent met the limit of its plan. That is no fault, and it goes on from there.
pub const AT_LIMIT: &str = "The agent's plan limit is reached.";

impl State {
    pub fn at_limit(&self) -> bool {
        // The second is from before 0.0.15, in plans that are kept.
        matches!(self, Self::Stopped(why) if why == AT_LIMIT || why == "The limit of its agent is reached.")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    Stop,
    Again,
}

/// Something that is proposed. It counts when the person takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish {
    /// The thread whose agent wants it. Nothing: the person wrote it on another device, at the same time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ThingId>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// All of this step.
    New,
    Words {
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        done_when: Option<String>,
    },
    DoneWhen(String),
    /// That it goes.
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    pub thing: Option<ThingId>,
    pub words: String,
    pub came: String,
}

/// What a person does with a plan. Agents have a tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoPlan {
    /// Makes one of the list that the agent keeps for itself, which is this item of the thread.
    Take {
        thing: ThingId,
        list: ItemId,
    },
    Title {
        thing: ThingId,
        title: String,
    },
    /// `was`: what stood there when the person began.
    Why {
        thing: ThingId,
        why: String,
        was: String,
    },
    Step {
        thing: ThingId,
        step: StepId,
        set: Set,
    },
    Rules {
        thing: ThingId,
        at_once: u32,
        together: bool,
    },
    /// Old windows sent no record of what the person saw. Read those presses but never run them.
    Start {
        thing: ThingId,
        times: u32,
    },
    /// A distinct action so older hosts cannot drop the check and start an unseen plan.
    Begin {
        thing: ThingId,
        times: u32,
        seen: Uuid,
    },
    /// One step, or all of it.
    Stop {
        thing: ThingId,
        step: Option<StepId>,
        /// What the person saw at work: `Plan::run`. When that is over, nothing is stopped. Older windows do not say it, and
        /// older engines pass over it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen: Option<Uuid>,
    },
    /// All of it goes, and what works on it stops.
    Remove {
        thing: ThingId,
    },
    /// It is there again, as it was when it went.
    Keep {
        thing: ThingId,
    },
    /// `times`: how often it was tried before, as the person sees it. So a press that comes late does nothing.
    Again {
        thing: ThingId,
        step: StepId,
        times: u32,
    },
    /// The person puts this version of it away, or takes that back: see `Plan::version`. It is kept with the session, and
    /// not in the plan, whose number stays: by that a window of 0.0.10 knows what was put away in it.
    PutOff {
        thing: ThingId,
        version: Uuid,
        away: bool,
    },
    /// Its thread hears the words that stand there now.
    Tell {
        thing: ThingId,
        step: StepId,
    },
    /// Takes what is proposed, or leaves it. `what`: as the person read it, so a press never takes other words.
    Wish {
        thing: ThingId,
        step: StepId,
        what: What,
        take: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    /// Makes it, behind this one or on top.
    New {
        words: String,
        after: Option<StepId>,
    },
    /// `was`: what the person changed. When something else stands there by then, both are shown.
    Words {
        words: String,
        was: String,
    },
    DoneWhen {
        words: String,
        was: String,
    },
    Needs(Option<Vec<StepId>>),
    By(By),
    Folder(String),
    /// Moves it behind this one or to the top.
    After(Option<StepId>),
    /// The person did it, or it needs nobody any more.
    Done,
    Gone,
}

/// Why a step that is due does not begin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
    /// These are not done.
    Needs(Vec<StepId>),
    /// The thread does one step after the other.
    Here(StepId),
    /// This one works in the same folder.
    Folder(StepId),
    /// So many are at work already.
    Full(u32),
}

type Done = Result<(), &'static str>;

const GONE: &str = "This step no longer exists.";
const AT_WORK: &str = "This step is running. Stop it first.";
const LOOP: &str = "These steps would wait for each other.";
const LONG: &str = "This is too long for a step. Put it in a file and link to that.";

impl PlanId {
    pub fn of(thing: ThingId) -> Self {
        Self(Uuid::new_v5(&thing.0, b"plan"))
    }
}

impl DoPlan {
    pub fn thing(&self) -> ThingId {
        match self {
            Self::Take { thing, .. }
            | Self::Title { thing, .. }
            | Self::Why { thing, .. }
            | Self::Step { thing, .. }
            | Self::Rules { thing, .. }
            | Self::Start { thing, .. }
            | Self::Begin { thing, .. }
            | Self::Stop { thing, .. }
            | Self::Remove { thing }
            | Self::Keep { thing }
            | Self::Again { thing, .. }
            | Self::PutOff { thing, .. }
            | Self::Tell { thing, .. }
            | Self::Wish { thing, .. } => *thing,
        }
    }
}

impl Step {
    pub fn new(id: StepId, words: &str) -> Self {
        Self {
            id,
            words: words.trim().into(),
            done_when: String::new(),
            needs: None,
            by: By::Here,
            folder: String::new(),
            copy: false,
            on: None,
            state: State::Todo,
            due: false,
            then: None,
            thing: None,
            came: String::new(),
            old: None,
            yours: false,
            wishes: vec![],
            before: vec![],
        }
    }

    /// Only proposed, so it is no part of the plan yet.
    pub fn proposed(&self) -> bool {
        self.wishes.iter().any(|wish| wish.what == What::New)
    }

    pub fn at_work(&self) -> bool {
        matches!(self.state, State::Works | State::Waits)
    }

    /// Whatever others do in the project, it is not in their way.
    pub fn apart(&self) -> bool {
        self.copy && self.by != By::Here
    }

    /// The other computer on which it is done.
    pub fn elsewhere(&self) -> Option<crate::HostId> {
        self.on.as_ref().filter(|_| self.by != By::Here).map(|it| it.host)
    }

    /// Words that count from now on. One that has begun remembers what it began with.
    fn words(&mut self, words: &str) {
        let words = words.trim();
        if self.words == words {
            return;
        }
        let before = std::mem::replace(&mut self.words, words.into());
        if self.state != State::Todo {
            let began = self.old.take().unwrap_or(before);
            self.old = (began != self.words).then_some(began);
        }
    }

    /// What an agent proposes now, in place of what it proposed before.
    pub fn propose(&mut self, from: ThingId, what: What) {
        self.wishes.retain(|wish| wish.from != Some(from));
        self.wishes.push(Wish { from: Some(from), what });
    }

    /// What the person wrote on a device that had not heard of the words that stand here. `was`: what it wrote before,
    /// which this goes on with.
    fn also(&mut self, what: What, was: &What) -> Done {
        let own = |wish: &&mut Wish| wish.from.is_none();
        if self.wishes.iter().any(|wish| wish.from.is_none() && wish.what == what) {
            return Ok(());
        }
        if let Some(wish) = self.wishes.iter_mut().filter(own).find(|wish| wish.what == *was) {
            wish.what = what;
        } else if self.wishes.len() >= WISHES {
            return Err("This step has too many suggestions. Accept or dismiss some first.");
        } else {
            self.wishes.push(Wish { from: None, what });
        }
        Ok(())
    }

    /// Puts what came of it with what was before, and it is to do once more.
    pub fn anew(&mut self) {
        let came = match std::mem::take(&mut self.state) {
            State::Stopped(why) => why,
            _ => std::mem::take(&mut self.came),
        };
        let words = self.old.take().unwrap_or_else(|| self.words.clone());
        self.before.insert(0, Past { thing: self.thing.take(), words, came });
        (self.came, self.then, self.due) = (String::new(), None, true);
    }
}

impl Plan {
    pub fn new(thing: ThingId, made: Ms) -> Self {
        let (id, title, why) = (PlanId::of(thing), String::new(), String::new());
        let (steps, at_once, together, starts, project) = (vec![], AT_ONCE, false, 0, None);
        Self { id, rev: 0, thing, title, why, steps, at_once, together, starts, project, gone: false, made }
    }

    /// The agent's own list as a plan. The same list always gives the same one, whoever presses.
    pub fn of_list(thing: ThingId, list: ItemId, all: &crate::Plan, title: &str, made: Ms) -> Self {
        let steps = all.phases.iter().flat_map(|phase| &phase.steps).take(STEPS).enumerate().map(|(at, it)| {
            let mut step = Step::new(StepId(Uuid::new_v5(&list.0, &at.to_le_bytes())), &it.text);
            if it.state == StepState::Done {
                step.state = State::Done;
            }
            step
        });
        let (steps, title) = (steps.collect(), title.into());
        Self { steps, title, ..Self::new(thing, made) }
    }

    /// As a line says it: "the plan Open on Sundays".
    pub fn called(&self) -> String {
        if self.title.is_empty() { "the plan".into() } else { format!("the plan {}", self.title) }
    }

    /// There is nothing on the page.
    pub fn blank(&self) -> bool {
        self.gone || self.steps.is_empty() && self.title.is_empty() && self.why.is_empty()
    }

    /// What one writes on in: behind a plan that was removed a new one begins.
    pub fn open(self) -> Result<Self, &'static str> {
        match self.gone {
            false => Ok(self),
            true if self.at_work() => Err("The previous plan is still stopping. Try again in a moment."),
            true => Ok(Self { rev: self.rev, starts: self.starts, ..Self::new(self.thing, self.made) }),
        }
    }

    /// The steps that count.
    pub fn real(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(|step| !step.proposed())
    }

    /// Start was pressed: from here on an agent only proposes.
    pub fn begun(&self) -> bool {
        self.steps.iter().any(|step| step.due || step.thing.is_some())
    }

    /// It is written, and nobody has pressed Start.
    pub fn waits(&self) -> bool {
        self.can_start() && !self.begun()
    }

    /// Nothing is left to do in it.
    pub fn over(&self) -> bool {
        self.real().next().is_some() && self.real().all(|step| step.state == State::Done)
    }

    pub fn at_work(&self) -> bool {
        self.steps.iter().any(Step::at_work)
    }

    /// Whether Start would do something.
    pub fn can_start(&self) -> bool {
        self.real().any(startable)
    }

    pub fn step(&self, id: StepId) -> Option<&Step> {
        self.steps.iter().find(|step| step.id == id)
    }

    fn place(&self, id: StepId) -> Result<usize, &'static str> {
        self.steps.iter().position(|step| step.id == id).ok_or(GONE)
    }

    /// What it goes by since it was started last.
    pub fn round(&self) -> Uuid {
        Uuid::new_v5(&self.id.0, &self.starts.to_be_bytes())
    }

    /// What has to be done before this one.
    pub fn needs(&self, at: usize) -> Vec<StepId> {
        match self.steps.get(at).map(|step| &step.needs) {
            Some(Some(needs)) => needs.clone(),
            Some(None) => {
                self.steps[..at].iter().rev().find(|step| !step.proposed()).map(|s| s.id).into_iter().collect()
            }
            None => vec![],
        }
    }

    /// Everything that waits for this one to be done, over however many others, in the order of the page.
    pub fn behind(&self, id: StepId) -> Vec<StepId> {
        let mut all = vec![id];
        loop {
            let waits = |(at, step): &(usize, &Step)| {
                step.state != State::Done && !step.proposed() && !all.contains(&step.id) && {
                    self.needs(*at).iter().any(|need| all.contains(need))
                }
            };
            let Some(next) = self.steps.iter().enumerate().find(waits).map(|(_, step)| step.id) else { break };
            all.push(next);
        }
        self.steps.iter().map(|step| step.id).filter(|step| *step != id && all.contains(step)).collect()
    }

    /// Why this one could not begin now.
    pub fn holds(&self, at: usize) -> Option<Holds> {
        let step = self.steps.get(at)?;
        let open = |id: &StepId| self.step(*id).is_some_and(|it| it.state != State::Done);
        let needs: Vec<StepId> = self.needs(at).into_iter().filter(open).collect();
        if !needs.is_empty() {
            return Some(Holds::Needs(needs));
        }
        let mut works = self.steps.iter().filter(|it| it.at_work());
        if let Some(other) = works.clone().find(|it| step.by == By::Here && it.by == By::Here) {
            return Some(Holds::Here(other.id));
        }
        let apart = |it: &Step| self.together || it.apart() || step.apart() || it.elsewhere() != step.elsewhere();
        if let Some(other) = works.find(|it| !apart(it) && same_folder(&it.folder, &step.folder)) {
            return Some(Holds::Folder(other.id));
        }
        let count = self.steps.iter().filter(|it| it.at_work()).count() as u32;
        (count >= self.at_once).then_some(Holds::Full(count))
    }

    /// Edits made offline have no host revision yet. Bind the press to the work, including its order and rules.
    pub fn start(&self) -> DoPlan {
        DoPlan::Begin { thing: self.thing, times: self.starts, seen: self.work() }
    }

    /// What is at work: all since it was started last, or this one step since it began last. So a Stop knows what it stops.
    pub fn run(&self, step: Option<StepId>) -> Uuid {
        let Some(id) = step else {
            return Uuid::new_v5(
                &self.id.0,
                &[self.made.to_le_bytes().as_slice(), &self.starts.to_le_bytes()].concat(),
            );
        };
        let times = self.step(id).map_or(0, |it| it.before.len() as u32);
        Uuid::new_v5(&id.0, &times.to_le_bytes())
    }

    fn work(&self) -> Uuid {
        let Self { id, title, why, steps, at_once, together, project, thing: _, starts: _, rev: _, made: _, gone: _ } =
            self;
        let work = serde_json::to_vec(&(title, why, steps, at_once, together, project));
        work.map(|bytes| Uuid::new_v5(&id.0, &bytes)).unwrap_or_default()
    }

    /// What is offered: this work, before this start. Whatever is written in it or begun makes it another one.
    pub fn version(&self) -> Uuid {
        Uuid::new_v5(&self.work(), &self.starts.to_le_bytes())
    }

    /// The person put it away as it is now.
    pub fn is_put_off(&self, home: &crate::Thing) -> bool {
        home.plan_off.is_some_and(|it| it == self.version())
    }

    /// What is kept with its session after such a press. One that comes late is about another version and changes nothing, so
    /// Start wins, whoever was first.
    pub fn puts_off(&self, home: &mut crate::Thing, version: Uuid, away: bool) {
        if away && version == self.version() {
            home.plan_off = Some(version);
        } else if !away && home.plan_off == Some(version) {
            home.plan_off = None;
        }
    }

    fn mark_due(&mut self) {
        self.steps.iter_mut().filter(|step| startable(step)).for_each(|step| step.due = true);
    }

    /// How many steps would begin at once with Start.
    pub fn begins(&self) -> usize {
        let mut it = self.clone();
        it.mark_due();
        let next = |it: &Self| {
            let begins = |at: &usize| {
                let step = &it.steps[*at];
                step.due && step.state == State::Todo && !step.proposed() && it.holds(*at).is_none()
            };
            (0..it.steps.len()).find(begins)
        };
        let mut count = 0;
        while let Some(at) = next(&it) {
            it.steps[at].state = State::Works;
            count += 1;
        }
        count
    }

    /// Whether some steps wait for each other in a ring.
    fn loops(&self) -> bool {
        let mut left: Vec<usize> = (0..self.steps.len()).collect();
        loop {
            let ids: Vec<StepId> = left.iter().map(|at| self.steps[*at].id).collect();
            let before = left.len();
            left.retain(|at| self.needs(*at).iter().any(|need| ids.contains(need)));
            if left.is_empty() || left.len() == before {
                return !left.is_empty();
            }
        }
    }

    /// The change as a whole, or nothing of it.
    pub fn does(&mut self, act: &DoPlan) -> Done {
        let mut to = self.clone();
        if !matches!(act, DoPlan::Remove { .. } | DoPlan::Keep { .. } | DoPlan::Stop { .. } | DoPlan::PutOff { .. }) {
            to = to.open()?;
        }
        to.change(act)?;
        if to.loops() {
            return Err(LOOP);
        }
        *self = to;
        Ok(())
    }

    fn change(&mut self, act: &DoPlan) -> Done {
        match act {
            DoPlan::Take { .. } | DoPlan::Tell { .. } | DoPlan::PutOff { .. } => {}
            DoPlan::Title { title, .. } => {
                if title.len() > TITLE {
                    return Err("This is too long for a title.");
                }
                self.title = title.trim().into();
            }
            DoPlan::Why { why, was, .. } => {
                let mut why = why.trim().to_owned();
                // Written on two devices while they did not hear of each other: both sentences stand there.
                if self.why != was.trim() && !self.why.is_empty() {
                    why = if self.why.contains(&why) { self.why.clone() } else { format!("{} {why}", self.why) };
                }
                if why.len() > WORDS {
                    return Err(LONG);
                }
                self.why = why;
            }
            DoPlan::Rules { at_once, together, .. } => {
                if !(1..=MOST_AT_ONCE).contains(at_once) {
                    return Err("Choose between one and eight steps at a time.");
                }
                (self.at_once, self.together) = (*at_once, *together);
            }
            DoPlan::Start { .. } => return Err("Update Nova and reopen the plan before starting it."),
            DoPlan::Begin { times, seen, .. } => {
                // Two devices can approve the same run. A late duplicate must not start another one.
                if *times < self.starts {
                    return Ok(());
                }
                if seen.is_nil() || *act != self.start() {
                    return Err("The plan changed. Review it again");
                }
                if self.real().next().is_none() {
                    return Err("This plan has no steps yet.");
                }
                if self.can_start() {
                    self.starts += 1;
                    self.mark_due();
                }
            }
            DoPlan::Stop { step, seen, .. } => {
                if let Some(step) = step {
                    self.place(*step)?;
                }
                if seen.is_some_and(|seen| seen != self.run(*step)) {
                    return Err(crate::BEGAN_SINCE);
                }
                for step in self.steps.iter_mut().filter(|it| step.is_none_or(|only| only == it.id)) {
                    step.due = false;
                    if step.at_work() {
                        step.then = Some(Then::Stop);
                    }
                }
            }
            DoPlan::Remove { thing } => {
                self.change(&DoPlan::Stop { thing: *thing, step: None, seen: None })?;
                self.gone = true;
            }
            DoPlan::Keep { .. } if self.gone => self.gone = false,
            DoPlan::Keep { .. } => return Err("There is a newer plan."),
            DoPlan::Again { step, times, .. } => {
                let at = self.place(*step)?;
                let step = &mut self.steps[at];
                if step.before.len() != *times as usize || step.then == Some(Then::Again) {
                    return Err("It was already restarted.");
                }
                match step.state {
                    State::Todo => return Err("It hasn't started yet."),
                    State::Works | State::Waits => step.then = Some(Then::Again),
                    State::Done | State::Stopped(_) => step.anew(),
                }
            }
            DoPlan::Wish { step, what, take, .. } => self.wish(*step, what, *take)?,
            DoPlan::Step { step, set, .. } => self.set(*step, set)?,
        }
        Ok(())
    }

    fn set(&mut self, id: StepId, set: &Set) -> Done {
        if let Set::New { words, after } = set {
            if self.step(id).is_some() {
                return Err("This step already exists.");
            }
            if self.steps.len() >= STEPS {
                return Err("A plan can have up to 60 steps.");
            }
            let mut step = Step { yours: true, ..Step::new(id, words) };
            if words.len() > WORDS {
                return Err(LONG);
            }
            // As the ones around it are done: whoever writes on in a list goes on with it.
            if let Some(above) = after.and_then(|after| self.step(after)) {
                (step.by, step.folder) = (above.by.clone(), above.folder.clone());
            }
            let at = self.behind_of(*after);
            self.steps.insert(at, step);
            return Ok(());
        }
        let at = self.place(id)?;
        let step = &mut self.steps[at];
        match set {
            Set::New { .. } => {}
            Set::Words { words, was } | Set::DoneWhen { words, was } => {
                let title = matches!(set, Set::Words { .. });
                let (words, was) = (words.trim(), was.trim());
                if words.len() > WORDS || (title && words.is_empty()) {
                    return Err(LONG);
                }
                let of = |words: &str| {
                    if title {
                        What::Words { words: words.into(), done_when: None }
                    } else {
                        What::DoneWhen(words.into())
                    }
                };
                // Written on two devices while they did not hear of each other.
                let current = if title { &step.words } else { &step.done_when };
                if current != was && current != words {
                    return if words.is_empty() { Ok(()) } else { step.also(of(words), &of(was)) };
                }
                if title {
                    step.words(words);
                    step.yours = true;
                } else {
                    step.done_when = words.into();
                }
                step.wishes.retain(|wish| wish.from.is_some() || wish.what != of(words));
            }
            Set::Needs(_) | Set::By(_) | Set::Folder(_) | Set::Done | Set::Gone if step.at_work() => {
                return Err(AT_WORK);
            }
            Set::Needs(needs) => {
                // In plan order, once each, and only steps still here.
                self.steps[at].needs = needs.as_ref().map(|needs| {
                    self.steps.iter().map(|it| it.id).filter(|it| *it != id && needs.contains(it)).collect()
                });
            }
            Set::By(by) => step.by = by.clone(),
            Set::Folder(folder) => {
                if folder.len() > TITLE {
                    return Err("The folder name is too long.");
                }
                step.folder = folder.trim().into();
            }
            Set::After(after) => {
                if *after == Some(id) {
                    return Ok(());
                }
                let step = self.steps.remove(at);
                let to = self.behind_of(*after);
                self.steps.insert(to, step);
            }
            Set::Done => {
                (step.state, step.due, step.then) = (State::Done, false, None);
            }
            Set::Gone => {
                self.steps.remove(at);
                self.forget(id);
            }
        }
        Ok(())
    }

    /// The place behind this step. One that is gone by now: the end, where nothing is torn apart.
    fn behind_of(&self, after: Option<StepId>) -> usize {
        after.map_or(0, |after| self.place(after).map_or(self.steps.len(), |at| at + 1))
    }

    fn forget(&mut self, id: StepId) {
        self.steps.iter_mut().filter_map(|step| step.needs.as_mut()).for_each(|needs| needs.retain(|it| *it != id));
    }

    fn wish(&mut self, id: StepId, what: &What, take: bool) -> Done {
        let at = self.place(id)?;
        let Some(one) = self.steps[at].wishes.iter().position(|wish| wish.what == *what) else {
            return Err("This suggestion is no longer available.");
        };
        match (what, take) {
            (What::Gone, true) if self.steps[at].at_work() => return Err(AT_WORK),
            (What::New, false) | (What::Gone, true) => {
                self.steps.remove(at);
                self.forget(id);
                return Ok(());
            }
            (What::Words { words, done_when }, true) => {
                self.steps[at].words(words);
                if let Some(done_when) = done_when {
                    self.steps[at].done_when.clone_from(done_when);
                }
            }
            (What::DoneWhen(words), true) => self.steps[at].done_when.clone_from(words),
            (What::New, true) | (What::Words { .. } | What::DoneWhen(_) | What::Gone, false) => {}
        }
        self.steps[at].wishes.remove(one);
        Ok(())
    }
}

fn startable(step: &Step) -> bool {
    step.state == State::Todo && !step.due && !step.proposed() && !step.words.is_empty()
}

/// Whether one of the two is the other, or lies in it.
fn same_folder(a: &str, b: &str) -> bool {
    let parts = |it: &str| {
        let it = it.replace('\\', "/").to_lowercase();
        it.split('/').filter(|part| !matches!(*part, "" | ".")).map(str::to_owned).collect::<Vec<_>>()
    };
    let (a, b) = (parts(a), parts(b));
    a.iter().zip(&b).all(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn plan(words: &[&str]) -> Plan {
        let mut plan = Plan::new(ThingId::new(), 1);
        plan.steps = words.iter().map(|words| Step::new(StepId::new(), words)).collect();
        plan
    }

    fn set(plan: &mut Plan, at: usize, set: Set) -> Done {
        let (thing, step) = (plan.thing, plan.steps[at].id);
        plan.does(&DoPlan::Step { thing, step, set })
    }

    fn words(plan: &Plan) -> Vec<&str> {
        plan.steps.iter().map(|step| step.words.as_str()).collect()
    }

    fn of(words: &str) -> What {
        What::Words { words: words.into(), done_when: None }
    }

    /// What stands beside the first step.
    fn beside(plan: &Plan) -> Vec<&str> {
        let whats = plan.steps[0].wishes.iter().map(|wish| match &wish.what {
            What::Words { words, .. } | What::DoneWhen(words) => words.as_str(),
            _ => "",
        });
        whats.collect()
    }

    /// What would begin now, of those that are due.
    fn begins(plan: &Plan) -> Vec<&str> {
        let ready = |(at, step): &(usize, &Step)| step.due && step.state == State::Todo && plan.holds(*at).is_none();
        plan.steps.iter().enumerate().filter(ready).map(|(_, step)| step.words.as_str()).collect()
    }

    #[test]
    fn a_plain_list_goes_from_the_top_to_the_bottom() {
        let mut plan = plan(&["a", "b", "c"]);
        assert_eq!((begins(&plan), plan.begins()), (vec![], 1), "nothing before Start");
        plan.does(&plan.start()).unwrap();
        assert_eq!(begins(&plan), ["a"]);
        plan.steps[0].state = State::Done;
        assert_eq!(begins(&plan), ["b"]);
        // Moved to the end, the one before it is another one.
        let last = plan.steps[2].id;
        set(&mut plan, 1, Set::After(Some(last))).unwrap();
        assert_eq!((words(&plan), begins(&plan)), (vec!["a", "c", "b"], vec!["c"]));
        assert_eq!(plan.behind(plan.steps[1].id), [plan.steps[2].id]);
    }

    #[test]
    fn what_needs_nothing_goes_side_by_side_but_not_in_one_folder() {
        let mut plan = plan(&["a", "b", "c", "d"]);
        let (thing, a, b) = (plan.thing, plan.steps[0].id, plan.steps[1].id);
        for at in [0, 1] {
            set(&mut plan, at, Set::Needs(Some(vec![]))).unwrap();
            set(&mut plan, at, Set::By(By::Helper(None))).unwrap();
        }
        set(&mut plan, 2, Set::Needs(Some(vec![b, a, b]))).unwrap();
        assert_eq!((plan.begins(), Plan { together: true, ..plan.clone() }.begins()), (1, 2));
        plan.does(&plan.start()).unwrap();
        plan.steps[0].state = State::Works;
        assert_eq!(plan.holds(1), Some(Holds::Folder(a)), "both may be anywhere in the project");
        set(&mut plan, 1, Set::Folder("./Shop/hours".into())).unwrap();
        for (at_work, holds) in [("shop", true), ("shop\\hours\\", true), ("site", false), ("shops", false), ("", true)]
        {
            plan.steps[0].folder = at_work.into();
            assert_eq!(plan.holds(1).is_some(), holds, "{at_work}");
        }
        plan.does(&DoPlan::Rules { thing, at_once: 3, together: true }).unwrap();
        assert_eq!(plan.holds(1), None, "the person lets them");
        plan.does(&DoPlan::Rules { thing, at_once: 1, together: true }).unwrap();
        assert_eq!(plan.holds(1), Some(Holds::Full(1)));
        plan.steps[1].state = State::Works;
        assert_eq!(plan.holds(2), Some(Holds::Needs(vec![a, b])));
        assert_eq!(plan.behind(a), [plan.steps[2].id, plan.steps[3].id]);
        plan.steps[0].state = State::Done;
        plan.steps[1].state = State::Stopped("no".into());
        assert_eq!(plan.holds(2), Some(Holds::Needs(vec![b])), "what was stopped is not done");
    }

    #[test]
    fn no_two_steps_wait_for_each_other() {
        let mut plan = plan(&["a", "b", "c"]);
        let (b, c) = (plan.steps[1].id, plan.steps[2].id);
        let before = plan.clone();
        assert!(set(&mut plan, 0, Set::Needs(Some(vec![c]))).is_err(), "c needs b, and b the one above it");
        assert_eq!(plan, before, "and nothing of it was done");
        set(&mut plan, 2, Set::Needs(Some(vec![]))).unwrap();
        set(&mut plan, 0, Set::Needs(Some(vec![c]))).unwrap();
        assert!(set(&mut plan, 2, Set::After(Some(b))).is_ok());
        assert!(set(&mut plan, 2, Set::Needs(None)).is_err());
    }

    #[test]
    fn a_step_that_has_begun_keeps_the_words_it_works_by() {
        let mut plan = plan(&["ten to four"]);
        let say = |words: &str, was: &str| Set::Words { words: words.into(), was: was.into() };
        set(&mut plan, 0, say("ten to five", "ten to four")).unwrap();
        assert_eq!((plan.steps[0].old.as_deref(), plan.steps[0].yours), (None, true));
        plan.steps[0].state = State::Works;
        set(&mut plan, 0, say("ten to six", "ten to five")).unwrap();
        set(&mut plan, 0, say("ten to seven", "ten to six")).unwrap();
        assert_eq!(plan.steps[0].old.as_deref(), Some("ten to five"));
        set(&mut plan, 0, say("ten to five", "ten to seven")).unwrap();
        assert_eq!(plan.steps[0].old, None, "they are the same again");
    }

    #[test]
    fn what_was_written_on_two_devices_at_once_is_both_there() {
        let mut plan = plan(&["ten to four"]);
        let (thing, step) = (plan.thing, plan.steps[0].id);
        let say = |words: &str| Set::Words { words: words.into(), was: "ten to four".into() };
        set(&mut plan, 0, say("ten to five")).unwrap();
        set(&mut plan, 0, say("ten to five")).unwrap();
        assert_eq!(beside(&plan), [""; 0], "both wrote the same");
        set(&mut plan, 0, say("ten to six")).unwrap();
        assert_eq!(words(&plan), ["ten to five"]);
        let mut left = plan.clone();
        let six = |take| DoPlan::Wish { thing, step, what: of("ten to six"), take };
        plan.does(&six(true)).unwrap();
        assert_eq!((words(&plan), beside(&plan)), (vec!["ten to six"], vec![]));
        left.does(&six(false)).unwrap();
        assert_eq!((words(&left), beside(&left)), (vec!["ten to five"], vec![]));
        assert!(left.does(&six(true)).is_err(), "pressed on two devices");
    }

    #[test]
    fn what_was_written_on_three_devices_at_once_is_all_there() {
        let mut plan = plan(&["ten to four"]);
        let (thing, step) = (plan.thing, plan.steps[0].id);
        let say = |words: &str, was: &str| Set::Words { words: words.into(), was: was.into() };
        for hours in ["ten to five", "ten to six", "ten to seven", "ten to six"] {
            set(&mut plan, 0, say(hours, "ten to four")).unwrap();
        }
        assert_eq!((words(&plan), beside(&plan)), (vec!["ten to five"], vec!["ten to six", "ten to seven"]));
        // The second device had written on before it heard of the others.
        set(&mut plan, 0, say("ten to half past six", "ten to six")).unwrap();
        assert_eq!(beside(&plan), ["ten to half past six", "ten to seven"]);
        plan.does(&DoPlan::Wish { thing, step, what: of("ten to seven"), take: true }).unwrap();
        assert_eq!((words(&plan), beside(&plan)), (vec!["ten to seven"], vec!["ten to half past six"]));
        set(&mut plan, 0, say("ten to half past six", "ten to seven")).unwrap();
        assert_eq!(beside(&plan), [""; 0], "it stands there now");
    }

    #[test]
    fn an_agent_has_one_proposal_and_takes_none_of_the_persons() {
        let mut plan = plan(&["ten to four"]);
        let (thing, step) = (plan.thing, plan.steps[0].id);
        plan.steps[0].propose(thing, of("ten to one"));
        for hours in ["ten to five", "ten to six"] {
            set(&mut plan, 0, Set::Words { words: hours.into(), was: "ten to four".into() }).unwrap();
        }
        plan.steps[0].propose(thing, of("ten to two"));
        assert_eq!(beside(&plan), ["ten to six", "ten to two"]);
        let late = DoPlan::Wish { thing, step, what: of("ten to one"), take: true };
        assert!(plan.does(&late).is_err(), "the agent wrote anew while the person pressed");
        assert_eq!(words(&plan), ["ten to five"]);
    }

    #[test]
    fn what_else_is_written_on_two_devices_at_once_is_both_there() {
        let mut plan = plan(&["ten to four"]);
        let (thing, step) = (plan.thing, plan.steps[0].id);
        let done = |words: &str, was: &str| Set::DoneWhen { words: words.into(), was: was.into() };
        for words in ["The sign says it", "The page says it", ""] {
            set(&mut plan, 0, done(words, "")).unwrap();
        }
        assert_eq!((&*plan.steps[0].done_when, beside(&plan)), ("The sign says it", vec!["The page says it"]));
        plan.does(&DoPlan::Wish { thing, step, what: What::DoneWhen("The page says it".into()), take: true }).unwrap();
        assert_eq!((&*plan.steps[0].done_when, beside(&plan)), ("The page says it", vec![]));
        let why = |why: &str, was: &str| DoPlan::Why { thing, why: why.into(), was: was.into() };
        plan.does(&why("People ask for it.", "")).unwrap();
        plan.does(&DoPlan::Title { thing, title: "Sundays".into() }).unwrap();
        plan.does(&why("The others do it.", "")).unwrap();
        plan.does(&why("The others do it.", "")).unwrap();
        assert_eq!((&*plan.title, &*plan.why), ("Sundays", "People ask for it. The others do it."));
        plan.does(&why("They ask.", "People ask for it. The others do it.")).unwrap();
        assert_eq!(plan.why, "They ask.");
    }

    #[test]
    fn a_late_press_on_again_does_nothing() {
        let mut plan = plan(&["a", "b"]);
        let (thing, step) = (plan.thing, plan.steps[0].id);
        let again = |times| DoPlan::Again { thing, step, times };
        assert!(plan.does(&again(0)).is_err(), "it has not begun");
        plan.steps[0].state = State::Stopped("The bank was closed".into());
        plan.steps[0].thing = Some(thing);
        plan.does(&again(0)).unwrap();
        assert_eq!(plan.steps[0].state, State::Todo);
        assert_eq!((plan.steps[0].due, &*plan.steps[0].before[0].came), (true, "The bank was closed"));
        plan.steps[0].state = State::Stopped("Once more".into());
        assert!(plan.does(&again(0)).is_err(), "the other device pressed for the time before");
        plan.steps[0].state = State::Works;
        plan.does(&again(1)).unwrap();
        assert_eq!((&plan.steps[0].state, plan.steps[0].then), (&State::Works, Some(Then::Again)), "first it stops");
        assert!(plan.does(&again(1)).is_err());
    }

    #[test]
    fn start_is_for_the_steps_the_person_saw() {
        let mut plan = plan(&["Read the menu"]);
        let start = plan.start();
        assert!(plan.does(&DoPlan::Start { thing: plan.thing, times: 0 }).is_err());
        let mut other = plan.clone();
        other.steps[0].copy = true;
        assert!(other.does(&start).is_err(), "same words in another folder");
        assert!(!other.steps[0].due);
        plan.rev += 1;
        plan.steps[0].words = "Write a menu".into();
        let before = plan.clone();
        assert!(plan.does(&start).is_err());
        assert_eq!(plan, before);
        plan.does(&plan.start()).unwrap();
        assert!(plan.steps[0].due);
    }

    #[test]
    fn stop_and_start_count_for_what_has_not_begun() {
        let mut plan = plan(&["a", "b"]);
        let thing = plan.thing;
        let start = plan.start();
        plan.does(&start).unwrap();
        let once = plan.clone();
        plan.does(&start).unwrap();
        assert_eq!(plan, once, "pressed twice is pressed once");
        plan.does(&DoPlan::Stop { thing, step: None, seen: None }).unwrap();
        plan.does(&start).unwrap();
        assert!(!plan.steps[0].due, "it comes late, and was stopped meanwhile");
        plan.does(&plan.start()).unwrap();
        assert!(plan.steps[0].due && plan.starts == 2);
        (plan.steps[0].state, plan.steps[0].due) = (State::Works, false);
        assert!(!plan.can_start());
        // One that is written now waits for a press of its own.
        let new = StepId::new();
        let after = Some(plan.steps[1].id);
        plan.does(&DoPlan::Step { thing, step: new, set: Set::New { words: "c".into(), after } }).unwrap();
        assert!(plan.can_start() && !plan.steps[2].due);
        plan.does(&DoPlan::Stop { thing, step: None, seen: None }).unwrap();
        assert_eq!((plan.steps[0].then, plan.steps[1].due), (Some(Then::Stop), false));
        assert!(set(&mut plan, 0, Set::Gone).is_err(), "it is still at work");
    }

    #[test]
    fn what_is_proposed_is_no_part_of_it_until_it_is_taken() {
        let mut plan = plan(&["a", "x", "b"]);
        let (thing, a, x) = (plan.thing, plan.steps[0].id, plan.steps[1].id);
        plan.steps[1].propose(thing, What::New);
        plan.does(&plan.start()).unwrap();
        assert!(!plan.steps[1].due);
        assert_eq!(plan.needs(2), [a], "the one above it is the one that counts");
        plan.steps[0].state = State::Done;
        plan.steps[2].state = State::Done;
        assert!(plan.over());
        let mut taken = plan.clone();
        taken.does(&DoPlan::Wish { thing, step: x, what: What::New, take: true }).unwrap();
        assert!(!taken.over() && taken.can_start());
        plan.does(&DoPlan::Wish { thing, step: x, what: What::New, take: false }).unwrap();
        assert_eq!(words(&plan), ["a", "b"]);
    }

    #[test]
    fn a_step_that_goes_is_waited_for_no_more() {
        let mut plan = plan(&["a", "b", "c"]);
        let (a, b) = (plan.steps[0].id, plan.steps[1].id);
        set(&mut plan, 2, Set::Needs(Some(vec![a, b]))).unwrap();
        set(&mut plan, 1, Set::Gone).unwrap();
        assert_eq!(plan.steps[1].needs, Some(vec![a]));
    }

    #[test]
    fn the_same_list_makes_the_same_plan_on_every_device() {
        let step = |text: &str, state| crate::Step { text: text.into(), state, at: None };
        let steps = vec![step("Find out", StepState::Done), step("Mend it", StepState::Now)];
        let list = crate::Plan { phases: vec![crate::Phase { name: String::new(), steps }] };
        let (thing, item) = (ThingId::new(), ItemId::new());
        let one = Plan::of_list(thing, item, &list, "Mend the till", 1);
        assert_eq!(one, Plan::of_list(thing, item, &list, "Mend the till", 1));
        assert_eq!(words(&one), ["Find out", "Mend it"]);
        assert_eq!((&one.steps[0].state, &one.steps[1].state), (&State::Done, &State::Todo));
        assert!(!one.begun() && one.can_start());
    }

    /// A Nova of 0.0.10 passes over what is new in a session, and its engine refuses the press by a word of its own.
    #[test]
    fn what_was_put_away_is_known_by_its_version_and_strange_to_no_older_nova() {
        let it = plan(&["Measure", "Compare"]);
        let mut home = crate::Thing::new(
            it.thing,
            crate::WorkspaceId::new(),
            crate::Kind::Thread { pick: None },
            "Live bench".into(),
            1,
        );
        let before = serde_json::to_value(&home).unwrap();
        assert!(before.get("plan_off").is_none(), "nothing is said where nothing was put away");
        it.puts_off(&mut home, it.version(), true);
        assert!(it.is_put_off(&home));
        let mut same = it.clone();
        same.rev += 9;
        assert!(same.is_put_off(&home), "it is the same work");
        let mut other = it.clone();
        other.steps[0].words = "Measure twice".into();
        assert!(!other.is_put_off(&home));
        let mut begun = it.clone();
        begun.does(&it.start()).unwrap();
        begun.does(&DoPlan::Stop { thing: it.thing, step: None, seen: None }).unwrap();
        assert!(begun.waits() && !begun.is_put_off(&home), "started and stopped, it is offered again");
        home = serde_json::from_value(before).unwrap();
        assert_eq!(home.plan_off, None);
        let act = crate::Act::Plan(DoPlan::PutOff { thing: it.thing, version: it.version(), away: true });
        let said = serde_json::to_string(&act).unwrap();
        assert_eq!(serde_json::from_str::<crate::Act>(&said).unwrap(), act);
    }
}
