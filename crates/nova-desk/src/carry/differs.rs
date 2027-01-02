//! Two computers have a thing of one name, and not the same. Which of the two stays is proposed by one rule for all kinds, and
//! the person can say another. What was there before comes back with one press, at each of the two computers.

use super::*;
use nova_model::carry::{Stays, Swapped, Undone, Words};

/// The clocks of two computers are never quite the same.
const CLOSE: Ms = 60_000;
/// A time so far ahead is a clock that goes wrong, and says nothing.
const AHEAD: Ms = 300_000;
/// As long as it is news that another computer changed something here.
const DAY: Ms = 86_400_000;

/// The words of two skills beside each other, which the person asked for.
pub(super) struct Compares {
    pub asked: u64,
    pub one: Ticked,
    pub got: Option<Result<Vec<Words>, String>>,
}

fn known(at: Option<Ms>, now: Ms) -> Option<Ms> {
    at.filter(|at| *at <= now + AHEAD)
}

/// The one rule: what was changed last stays. When nobody knows which one that is, each computer keeps its own.
fn rule(here: Option<Ms>, there: Option<Ms>, now: Ms) -> Stays {
    match known(here, now).zip(known(there, now)) {
        Some((here, there)) if here - there > CLOSE => Stays::Here,
        Some((here, there)) if there - here > CLOSE => Stays::There,
        _ => Stays::Both,
    }
}

impl Line {
    /// Both have it, and the person has not decided about these two.
    pub fn differs(&self) -> bool {
        self.here.is_some() && !self.decided
    }

    /// It is what the person saw. Which one stays they say with it.
    pub(super) fn is_what(&self, one: &Ticked) -> bool {
        let now = self.tick();
        let seen = |it: &Ticked| (it.kind, it.key.clone(), it.stamp, it.over.as_ref().map(|it| it.here));
        seen(&now) == seen(one)
    }

    /// What starts, and what is still to be done, on the computer where this one is new.
    pub fn side_does(&self, stays: Stays, from: &str) -> String {
        let (it, place) = match (stays, &self.here) {
            (Stays::There, _) => (&self.it, "here".to_owned()),
            (Stays::Here, Some(it)) => (it, format!("on {from}")),
            _ => return String::new(),
        };
        let asks = match () {
            () if !it.wants.is_empty() => format!("Needs its key {place}."),
            () if it.signs_in => format!("Sign in {place} afterwards."),
            () => String::new(),
        };
        [asks, does(it)].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

impl Desk {
    fn day_of(&self, at: Ms) -> String {
        words::day_alone(at, self.now, self.ahead)
    }

    /// What Nova would do with these two.
    pub fn carry_proposes(&self, line: &Line) -> Stays {
        match &line.here {
            Some(here) if !line.decided => rule(here.at, line.it.at, self.now),
            _ => Stays::Both,
        }
    }

    /// Why this one stays, in a few words.
    pub fn carry_why(&self, line: &Line, stays: Stays) -> String {
        let at = |it: Option<&Carried>| it.and_then(|it| known(it.at, self.now));
        let (here, there) = (at(line.here.as_ref()), at(Some(&line.it)));
        let newer = |at: Option<Ms>| at.map_or_else(String::new, |at| format!("Newer, changed {}", self.day_of(at)));
        match stays {
            _ if line.decided || stays != self.carry_proposes(line) => match stays {
                Stays::Both => "Both stay".into(),
                _ => "Your choice".into(),
            },
            Stays::Here => newer(here),
            Stays::There => newer(there),
            Stays::Both if here.and(there).is_some() => "Same age, both stay".into(),
            Stays::Both => "Age unknown, both stay".into(),
        }
    }

    /// What stands for the one here and for the one there: a setting by its value, a service by where it is, else its day.
    pub fn carry_sides(&self, line: &Line) -> [String; 2] {
        let Some(here) = &line.here else { return Default::default() };
        let says = |it: &Carried, close: bool| match (it.kind, it.starts.first()) {
            (Carries::Setting, _) => {
                let to = it.value.as_deref().unwrap_or_default();
                self.setting(&it.key).map_or_else(String::new, |own| begins_large(own.says(to)))
            }
            (Carries::Service, Some(Way::Address(address))) if close => address.clone(),
            (Carries::Service, Some(Way::Address(address))) => host(address).into(),
            (Carries::Service, Some(Way::Program { command, args })) if close => {
                [&[command.clone()], &args[..]].concat().join(" ")
            }
            (Carries::Service, Some(Way::Program { command, .. })) => {
                command.rsplit(['/', '\\']).next().unwrap_or_default().into()
            }
            _ => match known(it.at, self.now) {
                Some(at) if close => begins_large(&words::used_ago(at, self.now, self.ahead)),
                Some(at) => format!("Changed {}", self.day_of(at)),
                None => "Age unknown".into(),
            },
        };
        let both = [says(here, false), says(&line.it, false)];
        if both[0] == both[1] { [says(here, true), says(&line.it, true)] } else { both }
    }

    /// So many are on both computers and not the same, and nobody decided about them.
    pub fn carry_differs(&self, road: &str) -> usize {
        self.carrying(road).map_or(0, |it| it.of(Line::differs).len())
    }

    /// 2 only on Studio, 1 different.
    pub(super) fn differs_says(&self, it: &Carrying) -> Option<Says> {
        let (new, differs) = (it.of(|it| self.carry_is_new(it)).len(), it.of(Line::differs));
        let words = match (new, differs.len()) {
            (_, 0) => return None,
            (0, many) => format!("{many} different on {}", it.from),
            (new, many) => format!("{new} only on {}, {many} different", it.from),
        };
        // A press that changes nothing is none. Who wants one of them on both computers chooses.
        let settles = new > 0 || differs.iter().any(|it| it.stays != Stays::Both);
        Some(Says { words, next: settles.then_some(Next::Sync), whole: true })
    }

    /// What came of a press with such ones in it.
    pub(super) fn differs_came(it: &Carrying) -> String {
        let came = it.of(|it| it.came == Some(Ok(())));
        let of = |is: fn(&Line) -> bool| came.iter().filter(|it| is(it)).copied().collect::<Vec<_>>();
        let over = of(|it| it.here.is_none() || it.stays == Stays::There);
        let went = of(|it| it.stays == Stays::Here);
        match (over.is_empty(), went.is_empty()) {
            (true, true) => "Both computers keep their own".into(),
            (true, false) => format!("{} went to {}", names(&went), it.from),
            (false, true) => format!("{} came from {}", names(&over), it.from),
            (false, false) => format!("{} came from {}, {} went there", names(&over), it.from, names(&went)),
        }
    }

    /// What stands in the words of these two skills and is not the same. It comes later, see `carry_compared`.
    pub fn carry_compares(&mut self, road: &str, one: Ticked) {
        let Some(home) = here(self) else { return };
        let ask = AskCarry::Words { road: road.into(), one: one.clone() };
        let asked = self.ask(home, Asked::Carry, Get::Carry(ask));
        self.carry.compares.retain(|it| (it.one.kind, &it.one.key) != (one.kind, &one.key));
        self.carry.compares.push(Compares { asked, one, got: None });
    }

    /// Each once, when it is here.
    pub fn carry_compared(&mut self) -> Option<(Ticked, Result<Vec<Words>, String>)> {
        let at = self.carry.compares.iter().position(|it| it.got.is_some())?;
        let it = self.carry.compares.remove(at);
        it.got.map(|got| (it.one, got))
    }

    /// The person leaves these two as they are, and hears no more of it until one of them changes.
    pub(super) fn keeps_both(&mut self, road: &str, all: Vec<Ticked>) {
        let Some(home) = here(self).filter(|_| !all.is_empty()) else { return };
        let of = self.carry.there.iter_mut().filter(|it| it.road == road).flat_map(|it| &mut it.lines);
        for line in of.filter(|line| all.iter().any(|it| line.is_what(it))) {
            (line.decided, line.stays) = (true, Stays::Both);
        }
        let both = |mut it: Ticked| {
            it.over.iter_mut().for_each(|it| it.stays = Stays::Both);
            it
        };
        let ask = AskCarry::Bring { road: road.into(), all: all.into_iter().map(both).collect() };
        self.ask(home, Asked::CarryTold, Get::Carry(ask));
    }

    /// The engine here says again what took the place of something.
    pub(crate) fn asks_swaps(&mut self) {
        if let Some(home) = here(self) {
            self.ask(home, Asked::Carry, Get::Carry(AskCarry::Swaps));
        }
    }

    /// A setting belongs to the windows, so one of them sets what the engine was told. Never one with which agents may do more.
    pub(super) fn swaps_came(&mut self, all: Vec<Swapped>) {
        for it in &all {
            let Some(to) = &it.sets else { continue };
            if self.knows_setting(&it.key, to) && !opens(&it.key, to) {
                self.set(&it.key, to);
            }
            self.carry.set.push(it.id);
            self.carry.news = true;
        }
        self.carry.swaps = all;
        self.show(Show::Control);
    }

    /// What was set is told first, and then that it is set. So no other computer hears the old value in between.
    pub(super) fn says_it_is_set(&mut self, home: usize) {
        let all = std::mem::take(&mut self.carry.set);
        if !all.is_empty() {
            self.ask(home, Asked::CarryTold, Get::Carry(AskCarry::Set(all)));
        }
    }

    /// Who changed this here. Without a name: this computer, and no press of it knows that any more, for its window ended
    /// before the answer. None: it is not to be said.
    fn changed_by<'a>(&self, it: &'a Swapped, long: bool) -> Option<&'a str> {
        let known = |press: &Brought| press.all.iter().any(|one| one.swap.as_ref().is_some_and(|had| had.id == it.id));
        let comes = self.carry.there.iter().any(|it| it.is == Is::Comes);
        let mut presses = self.carry.brought.iter().chain(self.carry.there.iter().filter_map(|it| it.press.as_ref()));
        let mut lost = || long && !comes && it.sets.is_none() && !presses.any(known);
        let by = it.by.as_deref().or_else(|| lost().then_some(""));
        by.filter(|_| it.at > self.now - if long { KEPT } else { DAY })
    }

    /// What another computer changed here: its name, and what is said of it. As news for a day, and `long` for as long as it
    /// can come back.
    pub fn carry_changed(&self, long: bool) -> Vec<(String, String)> {
        let mut all: Vec<(&str, Vec<String>)> = vec![];
        for it in &self.carry.swaps {
            let Some(by) = self.changed_by(it, long) else { continue };
            let name = self.swap_name(it);
            match all.iter_mut().find(|it| it.0 == by) {
                // It came more than once.
                Some(of) if of.1.contains(&name) => {}
                Some(of) => of.1.push(name),
                None => all.push((by, vec![name])),
            }
        }
        let says = |by: &str, all| match by {
            "" => format!("You changed {}", named(all)),
            by => format!("{by} changed {}", named(all)),
        };
        all.into_iter().map(|(by, all)| (by.into(), says(by, all))).collect()
    }

    /// A setting is called here as on its page.
    fn swap_name(&self, it: &Swapped) -> String {
        let own = self.setting(&it.key).filter(|_| it.kind == Carries::Setting);
        own.map_or_else(|| it.name.clone(), |own| own.whole())
    }

    /// All that this line says is as it was before.
    pub fn carry_changed_back(&mut self, by: &str, long: bool) {
        let Some(home) = here(self) else { return };
        let of = |it: &&Swapped| self.changed_by(it, long) == Some(by);
        let all = self.carry.swaps.iter().filter(of).map(|it| it.id).collect();
        self.takes_over_back(home, String::new(), all, vec![]);
    }

    pub(super) fn takes_over_back(&mut self, home: usize, road: String, here: Vec<Uuid>, there: Vec<Uuid>) {
        let ask = AskCarry::Undo { road: road.clone(), here, there };
        let asked = self.ask(home, Asked::Carry, Get::Carry(ask));
        self.carry.undoes.push((asked, road));
    }

    /// What is back is said once. What did not go can be tried again, for as long as its computer has it.
    pub(super) fn swaps_undone(&mut self, road: &str, got: Result<Vec<Undone>, String>) {
        let all = match got {
            Ok(all) => all,
            Err(why) => return self.say_note(&format!("{}.", why.trim_end_matches('.'))),
        };
        let (mut back, mut whys) = (vec![], BTreeSet::new());
        for it in all {
            let one = |one: &One| one.swap.as_ref().is_some_and(|swap| swap.id == it.id);
            let own = self.carry.brought.iter().flat_map(|it| &it.all).find(|it| one(it)).map(|it| it.name.clone());
            let name = own.or_else(|| self.carry.swaps.iter().find(|had| had.id == it.id).map(|it| self.swap_name(it)));
            if it.why.is_none() || it.gone {
                self.carry.brought.iter_mut().for_each(|press| press.all.retain(|it| !one(it)));
            }
            match it.why {
                Some(why) => drop(whys.insert(format!("{}.", why.trim_end_matches('.')))),
                None => back.extend(name.filter(|it| !back.contains(it))),
            }
        }
        self.carry.brought.retain(|it| !it.all.is_empty());
        self.keep_carried();
        whys.iter().for_each(|why| self.say_note(why));
        if !back.is_empty() {
            let is = if back.len() == 1 { "is" } else { "are" };
            self.say_note(&format!("{} {is} as before.", named(back)));
        }
        // What came back is in the lists of this computer now, and a look from before found the other one here still.
        self.lists_again();
        if let Some(pressed) =
            self.carrying(road).filter(|it| matches!(it.is, Is::Looks | Is::There)).map(|it| it.pressed)
        {
            self.carry_from(road, self.carry.fits.clone(), pressed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_changed_last_stays_and_without_a_time_both_do() {
        let now = 1_000 * DAY;
        let days = |n: Ms| Some(now - n * DAY);
        for (here, there, stays) in [
            (days(3), days(0), Stays::There),
            (days(0), days(3), Stays::Here),
            (None, days(0), Stays::Both),
            (days(0), None, Stays::Both),
            (None, None, Stays::Both),
            (days(1), days(1).map(|it| it + CLOSE), Stays::Both),
            (days(1), days(1).map(|it| it + CLOSE + 1), Stays::There),
            (days(1), Some(now + DAY), Stays::Both),
        ] {
            assert_eq!(rule(here, there, now), stays, "{here:?} {there:?}");
        }
    }
}
