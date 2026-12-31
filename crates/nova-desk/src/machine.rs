//! The sign of a computer, the same wherever one stands: what it is, whether it is away, and whether its name has to stand
//! beside it.

use nova_model::{ThingId, computer};

use crate::{Absent, Desk};

/// A computer as its sign shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    /// Its whole name, for who rests the pointer there or has it read aloud.
    pub name: String,
    pub made: computer::Kind,
    /// What stands beside the sign: nothing, unless another one looks the same.
    pub beside: String,
    pub absent: Option<Absent>,
}

impl Desk {
    /// The computer that this works on. Nothing while all work is on the one where the person sits: from the first session on
    /// another one on both have their sign, so that nobody has to know what nothing means.
    pub fn machine_of(&self, thing: ThingId) -> Option<Machine> {
        let absent = self.absent_from(thing);
        if let Some(it) = self.thing(thing).and_then(|it| self.works_on(it)) {
            return Some(Machine { name: it.name.into(), made: it.made, beside: it.beside, absent });
        }
        let h = self.host_for(thing);
        if h >= self.hosts.len() || h == self.home() && !self.works_elsewhere() {
            return None;
        }
        let it = self.computer(h);
        let beside = self.beside(h);
        (!it.name.is_empty()).then(|| Machine { name: it.name.into(), made: it.made, beside, absent })
    }

    /// There is a session on another computer than this one. That its Nova is there is no work of the person.
    pub(crate) fn works_elsewhere(&self) -> bool {
        let nova = |h: usize| self.hosts[h].nova.and_then(|id| self.thing(id)).is_some_and(|it| it.is_thread());
        let has = |(h, many): (usize, usize)| h != self.home() && many > usize::from(nova(h));
        self.rows.has_copies() || self.rows.sessions().any(has)
    }

    /// What stands beside the sign of this computer.
    pub(crate) fn beside(&self, h: usize) -> String {
        let (it, nick) = (&self.hosts[h], self.nick(h));
        // Somebody else's: the name is that of a person, and no sign says that.
        if it.room() {
            nick
        } else {
            self.tells_from_others(Some(h), &it.called, it.made(), &nick, self.said(h).is_some())
        }
    }

    /// Its sign alone says which one it is, unless another one looks the same. Then it is what the person calls it, or the
    /// part of its name that differs, or its one word. `said`: the person called it `nick`.
    pub(crate) fn tells_from_others(
        &self,
        at: Option<usize>,
        name: &str,
        made: computer::Kind,
        nick: &str,
        said: bool,
    ) -> String {
        let looks_the_same = |(h, it): &(usize, &crate::Host)| Some(*h) != at && self.is_known(*h) && it.made() == made;
        let others: Vec<_> = self.hosts.iter().enumerate().filter(looks_the_same).map(|it| &*it.1.called).collect();
        match () {
            () if others.is_empty() => String::new(),
            () if said => nick.into(),
            () => differs(name, &others).unwrap_or_else(|| nick.into()),
        }
    }
}

/// The words of a name that the others do not have, when all begin or end alike: "Pro" of "MacBook Pro" beside "MacBook Air".
/// Nothing when that leaves no word that one could say.
fn differs(name: &str, others: &[&str]) -> Option<String> {
    let words: Vec<_> = name.split_whitespace().collect();
    let others: Vec<Vec<_>> = others.iter().map(|it| it.split_whitespace().collect()).collect();
    let begins = (0..words.len()).take_while(|n| others.iter().all(|it| it.get(*n) == Some(&words[*n]))).count();
    let ends = |n: &usize| {
        let last = |it: &[&str]| it.len().checked_sub(n + 1).filter(|at| *at >= begins);
        let word = last(&words).map(|at| words[at]);
        word.is_some() && others.iter().all(|it| last(it).map(|at| it[at]) == word)
    };
    let ends = (0..words.len()).take_while(ends).count();
    let rest = &words[begins..words.len() - ends];
    let says = rest.iter().any(|it| it.chars().any(char::is_alphabetic));
    (begins + ends > 0 && says).then(|| rest.join(" "))
}
