//! How far a helper is with the parts of its work, and who goes on with that where: when it was stopped, or its computer is
//! away. Of every other session the same line says only that.

use nova_model::{
    Act, Body, CallState, Fares, Get, Got, HostId, Kind, Lacks, Ms, No, Place, Relay, StartAt, Thing, ThingId, Tool,
    WorkspaceId, computer,
};

use std::collections::HashMap;

use crate::{Asked, Desk, Reach, Said, Show, View};

pub const ELSEWHERE: &str = "Continue on another computer";
pub const START_ELSEWHERE: &str = "Start on\u{2026}";
/// Before "Start now", where memory is what is missing.
const MAY_SLOW: &str = "Other apps may slow down";
/// Another computer gets room, or loses it, and nobody tells of that.
const ROOM_CHANGES: Ms = 15_000;

/// Those that wait where all of this is the same can begin on the same computers: the one of their session, their project,
/// the one they wait at, and their agent.
type Alike = (usize, WorkspaceId, Option<HostId>, String);

/// Where those can begin that wait for room, as far as anybody said.
#[derive(Default)]
pub(crate) struct Rooms(HashMap<Alike, Asks>);

struct Asks {
    at: Ms,
    reach: Vec<Reach>,
    places: Option<Vec<Place>>,
}

/// The one line over the box of a session that does not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    pub head: String,
    pub says: String,
    /// The sign of its computer, and whether that is gone.
    pub made: Option<computer::Kind>,
    pub gone: Option<Gone>,
    pub next: Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    Away,
    /// It only does not answer, and may be awake.
    Silent,
}

impl Gone {
    fn of(it: &crate::Absent) -> Self {
        if it.silent { Self::Silent } else { Self::Away }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Another one can do what is missing.
    Elsewhere,
    /// Another one does that already. Nothing: it is not here yet, or was deleted.
    Leads(Option<ThingId>),
    /// It waits for a yes that is given only at its computer.
    Waits,
    /// Its computer has to come back.
    Back,
    /// All of it goes to another computer, and it can stay after all.
    Stays,
    /// It was given to a computer that is no longer paired, and it can go on here.
    Here,
}

/// How far it is, and what it is at or comes next.
fn progress(it: &Relay) -> String {
    match (it.done, it.of) {
        (_, 0) => String::new(),
        (done, of) if done >= of || it.next.is_empty() => format!("{done} of {of} done"),
        (done, of) => format!("{done} of {of} done, next: {}", it.next),
    }
}

impl Desk {
    /// A window with a line to both computers shows the session itself. What its sender knows of it stands in the copy there.
    pub(crate) fn copy_in(&mut self, h: usize, id: uuid::Uuid, row: &Said) {
        let id = ThingId(id);
        let new = match row {
            Said::Thing(it) => it.on.as_ref().map(|on| (h, it.relay.clone(), on.away)),
            _ => None,
        };
        let old = self.sent_far.get(&id);
        if old == new.as_ref() || new.is_none() && old.is_none_or(|it| it.0 != h) {
            return;
        }
        match new {
            Some(new) => _ = self.sent_far.insert(id, new),
            None => _ = self.sent_far.remove(&id),
        }
        self.told = true;
        self.show(Show::Box(id));
        if let Some(of) = self.thing(id).and_then(|it| it.from) {
            self.show(Show::Thing(of));
        }
    }

    /// The computer of the session that sent it, how far that knows it to be, and whether nobody hears it.
    fn sent<'a>(&'a self, it: &'a Thing) -> Option<(usize, &'a Relay, bool)> {
        let at = self.host_of(it.id.0)?;
        let far = self.sent_far.get(&it.id).filter(|far| !self.hosts[far.0].over);
        Some(far.map_or((at, &it.relay, false), |(h, relay, away)| (*h, relay, away.is_some())))
    }

    /// Whether another one can go on with what this one did not do: it was stopped, it failed, or its computer is away.
    pub fn can_go_on(&self, id: ThingId) -> bool {
        let Some(it) = self.thing(id).filter(|it| it.is_thread() && !it.inside) else { return false };
        let Some((home, relay, away)) = self.sent(it) else { return false };
        let away = away || self.host_of(id.0).is_some_and(|h| h != home && self.nobody_hears(it, h));
        let stands = match it.stands(Ms::MIN) {
            Fares::Stopped { .. } => true,
            Fares::Done | Fares::Aside => false,
            _ => away && !it.settled,
        };
        stands && self.has_others(it, home, relay)
    }

    /// Another one of the same session can take over its work on another computer, as far as this window knows.
    fn has_others(&self, it: &Thing, home: usize, relay: &Relay) -> bool {
        let sent = it.from.is_some_and(|it| self.thing(it).is_some_and(Thing::is_thread));
        let reached = !self.away(home) && !self.hosts[home].room();
        // One computer alone has no other.
        let other = self.sent_far.contains_key(&it.id) || self.own_computers().iter().any(|it| it.0 != home);
        sent && reached && other && relay.to.is_none()
    }

    /// It waits for room, which a person can do something about. Not for its plan, and an older Nova does not say what is
    /// missing and knows no such press. Not once somebody pressed.
    fn waits_for_room(&self, id: ThingId) -> Option<(&Thing, Lacks)> {
        let it = self.thing(id).filter(|it| it.waits && it.limit.is_none() && !it.inside)?;
        let lacks = it.lacks?;
        let starts = |it: &Act| matches!(it, Act::StartNow { thing, .. } if *thing == id);
        let pressed = [Some(id), it.from].into_iter().flatten().any(|about| self.is_on_its_way(about, starts));
        (!pressed).then_some((it, lacks))
    }

    /// The person pressed that, and it was not refused.
    fn is_on_its_way(&self, about: ThingId, is: impl Fn(&Act) -> bool) -> bool {
        self.slips.get(&about.0).is_some_and(|it| it.acts.iter().any(|it| it.no.is_none() && is(&it.act)))
    }

    /// Whether it can begin at once, past the line, and what that means for the computer it is on. Empty: nothing to speak of.
    pub fn starts_now(&self, id: ThingId) -> Option<&'static str> {
        let (it, lacks) = self.waits_for_room(id)?;
        let (home, ..) = self.sent(it)?;
        let reached = !self.away(home) && !self.hosts[home].room();
        reached.then_some(if lacks == Lacks::Memory { MAY_SLOW } else { "" })
    }

    fn can_start_elsewhere(&self, id: ThingId) -> bool {
        let Some((it, _)) = self.waits_for_room(id) else { return false };
        self.sent(it).is_some_and(|(home, relay, _)| self.has_others(it, home, relay))
    }

    fn alike(&self, id: ThingId) -> Option<Alike> {
        let it = self.thing(id)?;
        let agent = if let Kind::Thread { pick: Some(pick) } = &it.kind { pick.agent.clone() } else { String::new() };
        Some((self.sent(it)?.0, it.workspace, self.is_where(id), agent))
    }

    fn is_where(&self, id: ThingId) -> Option<HostId> {
        self.thing(id).and_then(|it| it.on.as_ref()).map(|on| on.host.id).or_else(|| self.is_on(id))
    }

    /// Who does the work of this one now, at the end of all that went on with it.
    fn at_last(&self, it: &Thing) -> Option<&Thing> {
        std::iter::successors(self.thing(it.relay.to?), |it| self.thing(it.relay.to?)).take(16).last()
    }

    fn made_like(&self, id: ThingId) -> Option<computer::Kind> {
        self.computer_for(id).map(|it| it.made)
    }

    fn works_at(&self, id: ThingId) -> String {
        self.computer_for(id).map(|it| it.name.to_owned()).unwrap_or_default()
    }

    fn gone_at(&self, id: ThingId) -> Option<Gone> {
        self.absent_from(id).filter(|it| !it.engine).map(|it| Gone::of(&it))
    }

    /// Why it does not go on, or who goes on with it. While it works its own line and its computer under the box say all.
    pub fn stands_at(&self, id: ThingId) -> Option<Stands> {
        let it = self.thing(id).filter(|it| it.is_thread() && !it.inside)?;
        self.stands_elsewhere(it).or_else(|| self.relayed(it)).or_else(|| self.stands_away(id))
    }

    /// Its computer is away. In the window that is said here and nowhere else, and the list has its small sign (decided 67).
    fn stands_away(&self, id: ThingId) -> Option<Stands> {
        let it = self.absent_from(id).filter(|it| !it.engine)?;
        let gone = Some(Gone::of(&it));
        Some(Stands { head: it.says(), says: it.means().into(), made: Some(it.made), gone, next: Next::Back })
    }

    /// Whether a session in sight says over its box that the computer at the end of this road is away. A question that is open
    /// has the place of that line.
    pub fn says_away(&self, road: &str) -> bool {
        self.in_sight().into_iter().any(|it| {
            let View::Thing(id) = it else { return false };
            let there = self.lies_on(id).is_some_and(|h| self.hosts[h].road.as_deref() == Some(road));
            let says = |gone: crate::Absent| self.stands_at(id).is_some_and(|it| it.head == gone.says());
            there && self.questions(id).is_empty() && self.absent_from(id).is_some_and(says)
        })
    }

    /// A helper that another one goes on with, or could.
    fn relayed(&self, it: &Thing) -> Option<Stands> {
        let id = it.id;
        let (_, relay, _) = self.sent(it).filter(|_| it.from.is_some())?;
        if relay.to.is_some() {
            let now = self.at_last(it);
            let head = now.map_or("Continuing on another computer".into(), |now| match self.works_at(now.id) {
                at if at.is_empty() => "Continuing on another computer".into(),
                at if now.stands(Ms::MIN) == Fares::Done => format!("Finished on {at}"),
                at => format!("Continuing on {at}"),
            });
            let far = now.and_then(|now| Some(progress(self.sent(now)?.1))).filter(|it| !it.is_empty());
            let far = now.map(|now| far.map_or_else(|| now.name.clone(), |far| format!("{}, {far}", now.name)));
            let left = now.and_then(|now| self.left_there(it, now));
            let says = far.into_iter().chain(left).collect::<Vec<_>>().join(". ");
            let made = now.and_then(|now| self.made_like(now.id));
            let gone = now.and_then(|now| self.gone_at(now.id));
            return Some(Stands { head, says, made, gone, next: Next::Leads(now.map(|it| it.id)) });
        }
        let far = progress(relay);
        if self.can_go_on(id) {
            let stands = if it.stands(Ms::MIN) == (Fares::Stopped { failed: true }) { "Failed" } else { "Stopped" };
            let away = self.sent_far.get(&id).is_some_and(|it| it.2.is_some());
            let gone = self.gone_at(id).or(away.then_some(Gone::Away));
            let away = away.then(|| format!("{} is offline", self.works_at(id)));
            let head = self.absent_from(id).map(|it| it.says()).or(away).unwrap_or_else(|| stands.into());
            let says =
                if far.is_empty() { "It left no task list, so the next helper checks first".into() } else { far };
            // There is no press then, so the line says why.
            let says = match &self.places_for(id)[..] {
                [Place { name, why: Some(why), .. }] => format!("{says}. {name}: {why}"),
                _ => says,
            };
            return Some(Stands { head, says, made: self.made_like(id), gone, next: Next::Elsewhere });
        }
        if let Some((at, asks)) = self.yes_at(id) {
            let head = format!("Waiting for your approval on {at}");
            let (made, gone) = (self.made_like(id), self.gone_at(id));
            return Some(Stands { head, says: asks.into(), made, gone, next: Next::Waits });
        }
        None
    }

    /// It was sent to a computer at which this window does not stand.
    pub(crate) fn is_yes_elsewhere(&self, id: ThingId) -> bool {
        let sent = self.sent_far.contains_key(&id) || self.thing(id).is_some_and(|it| it.on.is_some());
        sent && !self.is_here(id)
    }

    /// The computer at which somebody has to say yes, and to what. Nobody does that from here.
    pub fn yes_at(&self, id: ThingId) -> Option<(String, &str)> {
        let (_, ask) = self.open_asks(id).find(|it| it.1.is_given_there()).filter(|_| self.is_yes_elsewhere(id))?;
        Some((self.works_at(id), &ask.text))
    }

    /// What the first one wrote and the next one does not have.
    fn left_there(&self, old: &Thing, now: &Thing) -> Option<String> {
        let at = |it: &Thing| it.on.as_ref().map(|on| on.host.id).or_else(|| self.is_on(it.id));
        let wrote = self.chat(old.id)?.items().any(|it| match &it.body {
            Body::Call(call) => call.tool == Tool::Write && call.state == CallState::Done,
            Body::Ended(end) => !end.wrote.is_empty(),
            _ => false,
        });
        if wrote && at(old) != at(now) {
            Some(format!("Its changes are on {}", self.works_at(old.id)))
        } else {
            (wrote && old.copy.is_some()).then(|| "Its changes are in a separate copy".into())
        }
    }

    /// The computers on which another one can go on, each with what stands in the way. Until the engine has looked, only what
    /// this window knows. Where the first one is it goes on by itself.
    pub fn places_for(&self, id: ThingId) -> Vec<Place> {
        let on = self.is_where(id);
        let known = |(_, it): (usize, crate::Computer<'_>)| {
            let why = (it.reach == Reach::Away).then(|| it.is_gone().trim_start_matches("is ").into());
            Some(Place::new(self.host_on(it.road?)?, it.name, why))
        };
        let mut all = if self.can_start_elsewhere(id) {
            // Whether there is room this window does not know by itself.
            self.alike(id).and_then(|it| self.rooms.0.get(&it)?.places.clone()).unwrap_or_default()
        } else {
            let all = self.goes_to.get(&id).and_then(|it| it.1.clone());
            all.unwrap_or_else(|| self.own_computers().into_iter().filter_map(known).collect())
        };
        all.retain(|it| Some(it.host) != on);
        // The engine says it with the word that engines of every age know.
        for why in all.iter_mut().filter_map(|it| it.why.as_mut()).filter(|it| *it == "away") {
            *why = "offline".into();
        }
        all
    }

    /// What the press says that lets it go on, and where it does. Nothing for where: there are several, and one is chosen.
    /// Nothing at all: there is only one, and something stands in its way.
    /// One that waits begins there, where there is room now.
    pub fn goes_on_with(&self, id: ThingId) -> Option<(String, Option<HostId>)> {
        let here = |it: &Place| Some(it.host) == self.hosts[self.home()].id;
        if self.can_start_elsewhere(id) {
            let mut all = self.places_for(id);
            all.retain(|it| it.why.is_none());
            return match &all[..] {
                [] => None,
                [it] if here(it) => Some(("Start here".into(), Some(it.host))),
                [it] => Some((format!("Start on {}", it.name), Some(it.host))),
                _ => Some((START_ELSEWHERE.into(), None)),
            };
        }
        if !self.can_go_on(id) {
            return None;
        }
        match &self.places_for(id)[..] {
            [] | [Place { why: Some(_), .. }] => None,
            [it] if here(it) => Some(("Continue here".into(), Some(it.host))),
            [it] => Some((format!("Continue on {}", it.name), Some(it.host))),
            _ => Some((ELSEWHERE.into(), None)),
        }
    }

    /// Another one does there what this one did not, or did not begin yet.
    pub fn go_on_at(&mut self, id: ThingId, on: HostId) {
        let waits = self.can_start_elsewhere(id);
        if !waits && !self.can_go_on(id) {
            return;
        }
        // The computer of its session decides, not the one on which it was.
        let Some(of) = self.thing(id).and_then(|it| it.from) else { return };
        if !self.starts_here(of) {
            return;
        }
        let new = ThingId(self.luck.id(self.now));
        self.leads.push(id);
        let act = if waits {
            Act::StartNow { thing: id, at: Some(StartAt { new, on }) }
        } else {
            Act::GoOn { thing: id, new, on: Some(on) }
        };
        self.act(of.0, act);
        if waits {
            self.shows_who_waits();
        }
    }

    /// A person has it begin at once, past the line.
    pub fn start_now(&mut self, id: ThingId) {
        if self.starts_now(id).is_some() {
            self.act(id.0, Act::StartNow { thing: id, at: None });
            self.shows_who_waits();
        }
    }

    /// Before the press the choice says where a folder is missing, so the engine is asked as soon as somebody sees it.
    pub(crate) fn look_at_places(&mut self) {
        if !self.told && !self.sight_changed() && self.rooms_due().is_none_or(|at| at > self.now) {
            return;
        }
        self.lead_on();
        let mut all: Vec<ThingId> = self.in_sight().into_iter().filter_map(|it| it.thing()).collect();
        for of in all.clone() {
            all.extend(self.rows.kin(of).filter(|it| it.from == Some(of)).map(|it| it.id));
        }
        all.sort_unstable();
        all.dedup();
        // Something else may stand in the way when one comes or goes.
        let reach: Vec<_> = self.hosts.iter().map(|it| it.reach).collect();
        self.look_for_room(&all, &reach);
        all.retain(|it| self.can_go_on(*it));
        self.goes_to.retain(|it, _| all.contains(it));
        for id in all {
            let Some((rev, h)) = self.thing(id).and_then(|it| Some((it.rev, self.sent(it)?.0))) else { continue };
            let is = (rev, reach.clone());
            if self.goes_to.get(&id).is_none_or(|it| it.0 != is) {
                let known = self.goes_to.remove(&id).and_then(|it| it.1);
                self.goes_to.insert(id, (is, known));
                self.ask(h, Asked::Places(id), Get::Places(id));
            }
        }
    }

    /// For all that wait in the same way one question is enough. It is asked again after a while, for as long as one of them is
    /// in sight.
    fn look_for_room(&mut self, all: &[ThingId], reach: &[Reach]) {
        let wait = all.iter().filter(|it| self.can_start_elsewhere(**it));
        let wait: HashMap<Alike, ThingId> = wait.filter_map(|it| Some((self.alike(*it)?, *it))).collect();
        self.rooms.0.retain(|it, _| wait.contains_key(it));
        for (alike, id) in wait {
            let was = self.rooms.0.get(&alike);
            if was.is_some_and(|it| it.reach == reach && it.at + ROOM_CHANGES > self.now) {
                continue;
            }
            let (h, places) = (alike.0, was.and_then(|it| it.places.clone()));
            self.rooms.0.insert(alike, Asks { at: self.now, reach: reach.to_vec(), places });
            self.ask(h, Asked::Places(id), Get::Places(id));
        }
    }

    /// When to ask again where there is room.
    pub(crate) fn rooms_due(&self) -> Option<Ms> {
        self.rooms.0.values().map(|it| it.at + ROOM_CHANGES).min()
    }

    fn rooms_came(&mut self, id: ThingId, all: Vec<Place>) {
        let Some(alike) = self.alike(id) else { return };
        let Some(it) = self.rooms.0.get_mut(&alike).filter(|it| it.places.as_ref() != Some(&all)) else { return };
        it.places = Some(all);
        self.shows_who_waits();
    }

    /// What one can do for those that wait is another now, and none of their rows says so.
    pub(crate) fn shows_who_waits(&mut self) {
        self.told = true;
        let wait: Vec<_> = self.awake().filter(|it| it.waits).map(|it| (it.id, it.from)).collect();
        for (id, of) in wait {
            self.show(Show::Box(id));
            of.into_iter().for_each(|of| self.show(Show::Thing(of)));
        }
    }

    pub(crate) fn places_came(&mut self, id: ThingId, got: Result<Got, No>) {
        if self.thing(id).is_some_and(|it| it.waits) {
            if let Ok(Got::Places(all)) = got {
                self.rooms_came(id, all);
            }
        } else if let (Ok(Got::Places(all)), Some(it)) = (got, self.goes_to.get_mut(&id)) {
            it.1 = Some(all);
            self.show(Show::Box(id));
            // Its card there has the same press.
            if let Some(of) = self.thing(id).and_then(|it| it.from) {
                self.show(Show::Thing(of));
            }
        }
    }

    /// Who pressed there sees the next one as soon as it is here, also when somebody else was first.
    fn lead_on(&mut self) {
        for id in std::mem::take(&mut self.leads) {
            let Some(it) = self.thing(id) else { continue };
            let Some(to) = self.at_last(it).map(|it| it.id) else {
                let goes = |it: &Act| match it {
                    Act::GoOn { thing, .. } | Act::StartNow { thing, at: Some(_) } => *thing == id,
                    _ => false,
                };
                let waits = it.from.is_some_and(|of| self.is_on_its_way(of, goes));
                if waits || it.relay.to.is_some() {
                    self.leads.push(id);
                }
                continue;
            };
            if let Some(of) = it.from.filter(|of| self.looked_at(*of) == Some(id)) {
                self.looks_at_helper(of, Some(to));
            }
            if self.front() == View::Thing(id) {
                self.go(View::Thing(to));
            }
        }
    }
}
