//! Presses that count only at once and went away with the link that they were for. The person hears which, as soon as their
//! computer is there again and it is known whether they can still be done.

use nova_model::{Act, JobState, Ms, ThingId, plans::DoPlan};
use uuid::Uuid;

use crate::{Desk, Reach, Show, words};

/// So long the person waits to hear of them when no line comes.
const WAITS: Ms = 30_000;

pub(crate) struct Missed {
    h: usize,
    about: Uuid,
    act: Act,
    /// A link had it, so its computer may have done it.
    left: bool,
    /// The work that stood there then: `Thing::task`.
    task: Option<u32>,
    /// What it did, for the person.
    says: String,
    since: Ms,
}

impl Desk {
    /// One that went away with the link of this computer.
    pub(crate) fn missed(&mut self, h: usize, about: Uuid, (act, left): (Act, bool)) {
        let it = self.not_heard(h, about, act, left);
        self.missed.push(it);
    }

    pub(crate) fn not_heard(&self, h: usize, about: Uuid, act: Act, left: bool) -> Missed {
        let (task, says) = (self.thing(ThingId(about)).map(|it| it.task), self.did(about, &act));
        Missed { h, about, act, left, task, says, since: self.now }
    }

    /// The list of this computer is whole, so it is known what stands there now.
    pub(crate) fn tell_missed(&mut self, h: usize) {
        let (mine, others) = std::mem::take(&mut self.missed).into_iter().partition(|it| it.h == h);
        self.missed = others;
        self.says_missed(mine);
    }

    /// No line came for them.
    pub(crate) fn give_up_missed(&mut self) {
        let now = self.now;
        let (late, others) = std::mem::take(&mut self.missed).into_iter().partition(|it| it.since + WAITS <= now);
        self.missed = others;
        self.says_missed(late);
    }

    pub(crate) fn missed_due(&self) -> Option<Ms> {
        self.missed.iter().map(|it| it.since + WAITS).min()
    }

    pub(crate) fn says_missed(&mut self, all: Vec<Missed>) {
        if all.is_empty() {
            return;
        }
        let words = words::presses_missed(all.iter().map(|it| &*it.says), all.iter().any(|it| it.left));
        let again = all.iter().all(|it| self.still_can(it));
        self.not_done = if again { all } else { vec![] };
        self.show(Show::Missed { words, again });
    }

    /// "Do it now": what `Show::Missed` told of last.
    pub fn do_missed(&mut self) {
        let mut late = vec![];
        for it in std::mem::take(&mut self.not_done) {
            if !self.only_now(ThingId(it.about)) {
                return;
            }
            if self.still_can(&it) {
                // It is pressed anew. Under its old name the link lets go what it is too late for, without a word.
                self.note(it.h, it.about, it.act);
                self.send_off(it.h, it.about);
            } else {
                late.push(it.says);
            }
        }
        // Somebody did it meanwhile, or it is about something else by now.
        if !late.is_empty() {
            self.say_note(&words::changed_meanwhile(&late));
        }
    }

    /// Whether it would do there what it was pressed for.
    fn still_can(&self, it: &Missed) -> bool {
        if self.hosts[it.h].reach != Reach::Here || self.host_of(it.about) != Some(it.h) {
            return false;
        }
        match &it.act {
            Act::NameAnew { .. } => true,
            Act::Shorten { thing } => self.can_shorten(*thing),
            Act::Job { thing, job, .. } => {
                self.jobs_of(*thing).iter().any(|it| it.id == *job && it.state == JobState::Stopped)
            }
            // It was for the work of then.
            Act::Switch { thing, .. } => self.thing(*thing).map(|it| it.task) == it.task,
            Act::GoOn { thing, .. } => self.can_go_on(*thing),
            _ => false,
        }
    }

    /// What this press did, in few words.
    pub(crate) fn did(&self, about: Uuid, act: &Act) -> String {
        let name = |id: ThingId| self.thing(id).map_or_else(|| words::NEW_THREAD.to_owned(), |it| it.name.clone());
        let its = name(ThingId(about));
        match act {
            Act::NameAnew { .. } => format!("renamed {its}"),
            Act::Shorten { .. } => format!("compacted the memory of {its}"),
            Act::Switch { .. } => format!("switched {its}"),
            Act::GoOn { thing, .. } => format!("resumed {}", name(*thing)),
            Act::Job { thing, job, .. } | Act::KeepJob { thing, job } => {
                let job = self.jobs_of(*thing).into_iter().find(|it| it.id == *job).map(|it| {
                    // As it stands in the list.
                    let page = it.ports.first().and_then(|it| it.page.clone());
                    page.unwrap_or_else(|| it.words.clone())
                });
                let does = match act {
                    Act::Job { on: true, .. } => "started",
                    Act::Job { .. } => "stopped",
                    _ => "kept",
                };
                job.map_or_else(|| format!("{does} a command in {its}"), |it| format!("{does} {it}"))
            }
            Act::StopCall { .. } => format!("stopped a command in {its}"),
            Act::SendNow { .. } => format!("sent a message in {its}"),
            Act::Plan(DoPlan::Stop { thing, step: Some(_), .. }) => {
                format!("stopped a step of the plan of {}", name(*thing))
            }
            Act::Plan(it) => format!("stopped the plan of {}", name(it.thing())),
            Act::StartNow { thing, .. } => format!("started {} now", name(*thing)),
            Act::Batch { things, .. } => match &things[..] {
                [one] => format!("stopped {}", name(*one)),
                all => format!("stopped {} helpers", all.len()),
            },
            act => act
                .halts()
                .map_or_else(|| format!("an action in {its}"), |(thing, _)| format!("stopped {}", name(thing))),
        }
    }
}
