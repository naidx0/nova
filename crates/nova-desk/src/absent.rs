//! A computer that is away, as every place shows it: one sign with its short name. Since when that is, and what it means, is
//! one sentence for all of them.

use nova_model::{Ms, ThingId, computer, rooms::May};

use crate::{Desk, HERE, Reach, words};

/// Who does not answer now.
#[derive(Clone, Debug, PartialEq)]
pub struct Absent {
    /// What it is called for short.
    pub nick: String,
    pub made: computer::Kind,
    /// When it was here last. 0: it never was.
    pub seen: Ms,
    /// The person sits at that computer, so it is not away, and only Nova's engine is.
    pub engine: bool,
    /// What the person sends there waits here.
    pub waits: bool,
    /// The reason that it gave. Empty when it says nothing at all.
    why: String,
}

impl Absent {
    /// Who is away, in words.
    pub fn says(&self) -> String {
        if self.engine { words::ENGINE_AWAY.into() } else { format!("{} is away", self.nick) }
    }

    /// Beside that, what it means: the reason that it gave, or that what one sends waits.
    pub(crate) fn means(&self) -> &str {
        match () {
            () if !self.why.is_empty() => self.why.trim_end_matches('.'),
            () if self.waits => words::WAITS_HERE,
            () => "",
        }
    }

    /// The whole sentence, for who rests the pointer there or has it read aloud. `ms`: so long ago it was here last.
    pub fn tells(&self, ms: Ms) -> String {
        let since = if self.seen > 0 { words::last_seen(ms) } else { String::new() };
        let means = match () {
            () if !self.why.is_empty() => self.why.trim_end_matches('.'),
            () if self.waits => words::WAITS_FOR_IT,
            () => return format!("{}{since}", self.says()),
        };
        format!("{}{since}. {means}", self.says())
    }
}

impl Desk {
    /// The computer with this number, while it does not answer.
    pub fn absent(&self, h: usize) -> Option<Absent> {
        let it = self.hosts.get(h).filter(|it| it.reach == Reach::Away)?;
        let trouble = &*it.trouble;
        let why = if [nova_model::AWAY, words::AWAY].contains(&trouble) { "" } else { trouble };
        Some(Absent {
            nick: self.nick(h),
            made: self.computer(h).made,
            seen: it.seen,
            engine: it.road.as_deref() == Some(HERE),
            // In a room of somebody else only who may write there sends anything.
            waits: !it.room(),
            why: why.into(),
        })
    }

    /// The one that this is on. Of a copy it is also the one on which that works: from here nothing goes there until it is
    /// back, and nothing waits for that.
    pub fn absent_from(&self, thing: ThingId) -> Option<Absent> {
        let h = self.host_of(thing.0)?;
        let Some(mut it) = self.absent(h) else {
            let it = self.thing(thing)?;
            let (seen, on) = it.on.as_ref()?.away.zip(self.works_on(it))?;
            return Some(Absent {
                nick: on.nick,
                made: on.made,
                seen,
                engine: false,
                waits: false,
                why: String::new(),
            });
        };
        it.waits |= self.room(thing).is_some_and(|room| room.may() >= May::Write);
        Some(it)
    }

    /// Whether another computer that is away has the same sign.
    pub fn looks_like_another(&self, it: &Absent) -> bool {
        let same = |h: &usize| self.absent(*h).is_some_and(|other| !other.engine && other.made == it.made);
        (0..self.hosts.len()).filter(same).any(|h| self.nick(h) != it.nick)
    }

    /// Or that is at the end of this road.
    pub fn absent_at(&self, road: &str) -> Option<Absent> {
        self.absent(self.hosts.iter().position(|it| it.road.as_deref() == Some(road))?)
    }
}
