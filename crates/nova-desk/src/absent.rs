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
    /// No line to it came about, and nobody knows why. It may be awake.
    pub silent: bool,
    /// What the person sends there waits here.
    pub waits: bool,
    /// The reason that it gave. Empty when it says nothing at all.
    why: String,
}

impl Absent {
    /// Who is away, in words.
    pub fn says(&self) -> String {
        if self.engine { words::ENGINE_AWAY.into() } else { format!("{} {}", self.nick, words::is_gone(self.silent)) }
    }

    /// The same in one word, where its name stands already.
    pub fn word(&self) -> &'static str {
        if self.silent { words::SILENT } else { words::AWAY }
    }

    /// Beside that, what it means: the reason that it gave, or that what one sends waits.
    pub(crate) fn means(&self) -> &str {
        match () {
            () if !self.why.is_empty() => self.why.trim_end_matches('.'),
            () if self.waits => words::GOES_LATER,
            () => "",
        }
    }

    /// The whole sentence, for who rests the pointer there or has it read aloud. `ms`: so long ago it was here last.
    pub fn tells(&self, ms: Ms) -> String {
        let since = if self.seen > 0 { words::last_seen(ms) } else { String::new() };
        let means = match () {
            () if !self.why.is_empty() => self.why.trim_end_matches('.'),
            () if self.waits => words::GOES_LATER,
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
        let why = if [nova_model::AWAY, words::AWAY, words::SILENT].contains(&trouble) { "" } else { trouble };
        Some(Absent {
            nick: self.nick(h),
            made: self.computer(h).made,
            seen: it.seen,
            engine: it.road.as_deref() == Some(HERE),
            silent: trouble == words::SILENT,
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
                silent: false,
                waits: false,
                why: String::new(),
            });
        };
        it.waits |= self.room(thing).is_some_and(|room| room.may() >= May::Write);
        Some(it)
    }

    /// Whether the computer of this one is away and another that is away has the same sign. `alike`: `away_alike`.
    pub fn stands_alike(&self, thing: ThingId, alike: &[bool]) -> bool {
        match self.host_of(thing.0) {
            Some(h) if self.away(h) => alike.get(h) == Some(&true),
            // What works on another computer says that itself, and there are few of those.
            _ => {
                self.thing(thing).is_some_and(|it| it.on.is_some())
                    && self.absent_from(thing).is_some_and(|it| !it.engine && self.looks_like_another(&it))
            }
        }
    }

    /// Whether another computer that is away has the same sign.
    pub fn looks_like_another(&self, it: &Absent) -> bool {
        let same = |h: &usize| self.absent(*h).is_some_and(|other| !other.engine && other.made == it.made);
        (0..self.hosts.len()).filter(same).any(|h| self.nick(h) != it.nick)
    }

    /// The same of each computer by its number, for who asks it of every row: once for each, and not once for each row.
    pub fn away_alike(&self) -> Vec<bool> {
        let away = |h: usize| self.away(h) && self.hosts[h].road.as_deref() != Some(HERE);
        let all: Vec<_> = (0..self.hosts.len()).filter(|h| away(*h)).map(|h| (h, self.computer(h).made)).collect();
        let mut alike = vec![false; self.hosts.len()];
        if all.len() < 2 {
            return alike;
        }
        let nicks = self.nicks(None);
        // One at no road any more is not among them.
        let nick = |h| nicks.iter().find(|it| it.0 == h).map_or_else(|| self.nick(h), |it| it.1.clone());
        let all: Vec<_> = all.into_iter().map(|(h, made)| (h, made, nick(h))).collect();
        for (h, made, nick) in &all {
            alike[*h] = all.iter().any(|it| it.1 == *made && it.2 != *nick);
        }
        alike
    }

    /// Or that is at the end of this road.
    pub fn absent_at(&self, road: &str) -> Option<Absent> {
        self.absent(self.hosts.iter().position(|it| it.road.as_deref() == Some(road))?)
    }
}
