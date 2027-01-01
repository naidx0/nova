//! What one sets up once so that Nova can be used whole: one list for the page "Set up", for its number, and for the mark at
//! the gear. How each of them stands is asked of what is there and kept nowhere. Kept is only what the person does not want
//! now.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::Desk;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Agent,
    Bookmarks,
    Passwords,
    Services,
    /// What this computer has to allow.
    Allows,
    Computer,
    Phone,
}

use Step::{Agent, Allows, Bookmarks, Computer, Passwords, Phone, Services};

/// As the cards stand there.
pub const ALL: [Step; 7] = [Agent, Bookmarks, Passwords, Services, Allows, Computer, Phone];
/// Which one is next. Nobody works without a service, and many have one computer.
const NEXT: [Step; 7] = [Agent, Bookmarks, Services, Computer, Allows, Passwords, Phone];

impl Step {
    /// For the code, and for what is kept.
    pub fn key(self) -> &'static str {
        match self {
            Agent => "agent",
            Bookmarks => "bookmarks",
            Passwords => "passwords",
            Services => "services",
            Allows => "allows",
            Computer => "computer",
            Phone => "phone",
        }
    }
}

/// How it stands with one of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum How {
    /// This computer has nothing of the kind, or nobody said so far how it is.
    #[default]
    Not,
    Done,
    /// It is on its way.
    Comes,
    Open,
    /// It was there, and does not go on without the person.
    Calls,
    /// Nova cannot know it, and does not guess.
    Unknown,
}

/// What stands at the gear.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Calls,
    Open,
}

/// The first questions of a new tab, as one of what is put off. Whoever left them has them in the settings.
const START: &str = "start";

/// The card of a new tab, in the same way. A line stands in its place.
const CARD: &str = "card";

/// What the person does not want now, in all their windows. What a newer Nova wrote stays in it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Kept(BTreeSet<String>);

impl Kept {
    pub fn later(&mut self, step: Step) {
        self.0.insert(step.key().into());
    }

    fn has(&self, step: Step) -> bool {
        self.0.contains(step.key())
    }
}

/// Before the key of a service.
const HELPS: &str = "helps-";

impl Desk {
    pub fn later_steps(&self) -> &Kept {
        &self.taste.put_off
    }

    /// "Not now".
    pub fn puts_off(&mut self, step: Step) {
        self.taste.put_off.later(step);
        self.stale = true;
    }

    /// "Not now" beside a service that would help: it is not offered again.
    pub fn needs_not(&mut self, service: &str) {
        self.taste.put_off.0.insert(format!("{HELPS}{service}"));
        self.stale = true;
    }

    pub fn needs_it_not(&self, service: &str) -> bool {
        self.taste.put_off.0.contains(&format!("{HELPS}{service}"))
    }

    /// The person left the first questions, or does not want an agent now.
    pub fn left_start(&self) -> bool {
        self.taste.put_off.0.contains(START) || self.taste.put_off.has(Agent)
    }

    /// "Later" on the card of a new tab. What is left is said in a line from then on.
    pub fn folds_set_up(&mut self) {
        self.taste.put_off.0.insert(CARD.into());
        self.stale = true;
    }

    pub fn set_up_is_folded(&self) -> bool {
        self.taste.put_off.0.contains(CARD)
    }

    pub fn leaves_start(&mut self) {
        self.taste.put_off.0.insert(START.into());
        self.stale = true;
    }

    /// Somebody can answer, or the person brings one now. When nobody can after that it is something new, whatever they put
    /// off before.
    pub fn wants_agent(&mut self) {
        if self.left_start() {
            [START, Agent.key()].into_iter().for_each(|it| _ = self.taste.put_off.0.remove(it));
            self.stale = true;
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Steps {
    how: [How; 7],
    later: [bool; 7],
}

impl Steps {
    pub fn new(kept: &Kept, how: impl Fn(Step) -> How) -> Self {
        Self { how: ALL.map(how), later: ALL.map(|it| kept.has(it)) }
    }

    pub fn how(&self, step: Step) -> How {
        self.how[step as usize]
    }

    /// It counts: something is to be done, and the person did not say "Not now".
    pub fn is_open(&self, step: Step) -> bool {
        match self.how(step) {
            How::Calls | How::Open => !self.later[step as usize],
            _ => false,
        }
    }

    pub fn open(&self) -> usize {
        ALL.into_iter().filter(|it| self.is_open(*it)).count()
    }

    /// How many are answered, which is done, on their way, or not wanted, and how many there are. What nobody knows asks for
    /// nothing and is not done, so it is in neither.
    pub fn far(&self) -> (usize, usize) {
        let all = self.how.iter().filter(|it| !matches!(it, How::Not | How::Unknown)).count();
        (all - self.open(), all)
    }

    /// The one that stands large: what the person pressed, else the first that is open.
    pub fn next(&self, chosen: Option<Step>) -> Option<Step> {
        // Whoever presses one that they had put off wants it now.
        let wants = chosen.filter(|it| matches!(self.how(*it), How::Open | How::Calls));
        wants.or_else(|| NEXT.into_iter().find(|it| self.is_open(*it)))
    }

    pub fn mark(&self) -> Option<Mark> {
        let calls = ALL.into_iter().any(|it| self.how(it) == How::Calls && self.is_open(it));
        if calls { Some(Mark::Calls) } else { (self.open() > 0).then_some(Mark::Open) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(open: &[Step]) -> impl Fn(Step) -> How {
        move |it| if open.contains(&it) { How::Open } else { How::Done }
    }

    #[test]
    fn each_stands_where_its_number_says() {
        for (n, step) in ALL.into_iter().enumerate() {
            assert_eq!(step as usize, n);
            assert!(NEXT.contains(&step));
        }
    }

    #[test]
    fn the_next_one_is_the_first_that_is_open_or_the_one_that_was_pressed() {
        let steps = Steps::new(&Kept::default(), all(&[Services, Computer, Phone]));
        assert_eq!((steps.next(None), steps.open(), steps.mark()), (Some(Services), 3, Some(Mark::Open)));
        assert_eq!(steps.next(Some(Phone)), Some(Phone));
        assert_eq!(steps.next(Some(Bookmarks)), Some(Services), "that one is done meanwhile");
    }

    #[test]
    fn what_is_put_off_is_out_of_the_count_and_can_still_be_pressed() {
        let mut kept = Kept::default();
        kept.later(Computer);
        kept.later(Agent);
        let steps = Steps::new(&kept, all(&[Computer]));
        assert_eq!((steps.next(None), steps.open(), steps.mark()), (None, 0, None));
        assert_eq!(steps.next(Some(Computer)), Some(Computer));
        // The one that calls too: "Not now" holds.
        let calls = |it| if it == Agent { How::Calls } else { How::Done };
        let steps = Steps::new(&kept, calls);
        assert_eq!((steps.next(None), steps.open(), steps.mark()), (None, 0, None));
        assert_eq!(steps.next(Some(Agent)), Some(Agent));
        let steps = Steps::new(&Kept::default(), calls);
        assert_eq!((steps.next(None), steps.open(), steps.mark()), (Some(Agent), 1, Some(Mark::Calls)));
    }

    #[test]
    fn what_nobody_knows_and_what_is_on_its_way_asks_for_nothing() {
        for how in [How::Not, How::Unknown, How::Comes, How::Done] {
            let steps = Steps::new(&Kept::default(), |_| how);
            assert_eq!((steps.next(None), steps.open(), steps.mark()), (None, 0, None), "{how:?}");
        }
    }

    #[test]
    fn what_a_newer_nova_put_off_is_kept() {
        let mut kept: Kept = serde_json::from_str(r#"["ribbons"]"#).unwrap();
        kept.later(Phone);
        assert_eq!(serde_json::to_string(&kept).unwrap(), r#"["phone","ribbons"]"#);
    }

    #[test]
    fn what_nobody_knows_is_not_counted_as_done() {
        let steps = Steps::new(&Kept::default(), |it| match it {
            Agent => How::Unknown,
            Services | Computer => How::Open,
            _ => How::Not,
        });
        assert_eq!(steps.far().0, 0, "nothing was done or put off");
        assert_eq!(steps.far().1, steps.open(), "and what is left is the same number wherever it stands");
    }
}
