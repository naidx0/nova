//! How far a helper is with the parts of its work, and who goes on with that where: when it was stopped, or its computer is
//! away. Of every other session the same line says only that.

use nova_model::{Act, Body, CallState, Fares, Get, Got, HostId, Ms, No, Place, Relay, Thing, ThingId, Tool, computer};

use crate::{Asked, Desk, Reach, Said, Show, View};

pub const ELSEWHERE: &str = "Go on elsewhere";

/// The one line over the box of a session that does not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    pub head: String,
    pub says: String,
    /// The sign of its computer, and whether that is away.
    pub made: Option<computer::Kind>,
    pub asleep: bool,
    pub next: Next,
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
        let sent = it.from.is_some_and(|it| self.thing(it).is_some_and(Thing::is_thread));
        let reached = self.hosts[home].reach == Reach::Here && !self.hosts[home].room();
        // One computer alone has no other.
        let other = self.sent_far.contains_key(&id) || self.own_computers().iter().any(|it| it.0 != home);
        stands && sent && reached && other && relay.to.is_none()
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

    fn sleeps_at(&self, id: ThingId) -> bool {
        self.absent_from(id).is_some_and(|it| !it.engine)
    }

    /// Why it does not go on, or who goes on with it. While it works its own line and its computer under the box say all.
    pub fn stands_at(&self, id: ThingId) -> Option<Stands> {
        let it = self.thing(id).filter(|it| it.is_thread() && !it.inside)?;
        self.relayed(it).or_else(|| self.stands_away(id))
    }

    /// Its computer is away. In the window that is said here and nowhere else, and the list has its small sign (decided 67).
    fn stands_away(&self, id: ThingId) -> Option<Stands> {
        let it = self.absent_from(id).filter(|it| !it.engine)?;
        Some(Stands { head: it.says(), says: it.means().into(), made: Some(it.made), asleep: true, next: Next::Back })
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
            let head = now.map_or("Goes on elsewhere".into(), |now| match self.works_at(now.id) {
                at if at.is_empty() => "Goes on elsewhere".into(),
                at if now.stands(Ms::MIN) == Fares::Done => format!("Finished on {at}"),
                at => format!("Goes on on {at}"),
            });
            let far = now.and_then(|now| Some(progress(self.sent(now)?.1))).filter(|it| !it.is_empty());
            let far = now.map(|now| far.map_or_else(|| now.name.clone(), |far| format!("{}, {far}", now.name)));
            let left = now.and_then(|now| self.left_there(it, now));
            let says = far.into_iter().chain(left).collect::<Vec<_>>().join(". ");
            let made = now.and_then(|now| self.made_like(now.id));
            let asleep = now.is_some_and(|now| self.sleeps_at(now.id));
            return Some(Stands { head, says, made, asleep, next: Next::Leads(now.map(|it| it.id)) });
        }
        let far = progress(relay);
        if self.can_go_on(id) {
            let stands = if it.stands(Ms::MIN) == (Fares::Stopped { failed: true }) { "Failed" } else { "Stopped" };
            let gone = self.sent_far.get(&id).is_some_and(|it| it.2.is_some());
            let gone = gone.then(|| format!("{} is away", self.works_at(id)));
            let asleep = gone.is_some() || self.sleeps_at(id);
            let head = self.absent_from(id).map(|it| it.says()).or(gone).unwrap_or_else(|| stands.into());
            let says = if far.is_empty() { "It kept no list, so the next one looks first".into() } else { far };
            // There is no press then, so the line says why.
            let says = match &self.places_for(id)[..] {
                [Place { name, why: Some(why), .. }] => format!("{says}. {name}: {why}"),
                _ => says,
            };
            return Some(Stands { head, says, made: self.made_like(id), asleep, next: Next::Elsewhere });
        }
        if let Some((at, asks)) = self.yes_at(id) {
            let head = format!("Waits for a yes at {at}");
            let (made, asleep) = (self.made_like(id), self.sleeps_at(id));
            return Some(Stands { head, says: asks.into(), made, asleep, next: Next::Waits });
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
            Some(format!("What it wrote lies on {}", self.works_at(old.id)))
        } else {
            (wrote && old.copy.is_some()).then(|| "What it wrote lies in its own copy".into())
        }
    }

    /// The computers on which another one can go on, each with what stands in the way. Until the engine has looked, only what
    /// this window knows. Where the first one is it goes on by itself.
    pub fn places_for(&self, id: ThingId) -> Vec<Place> {
        let on = self.thing(id).and_then(|it| it.on.as_ref()).map(|on| on.host.id).or_else(|| self.is_on(id));
        let known = |(_, it): (usize, crate::Computer<'_>)| {
            let why = (it.reach != Reach::Here).then(|| "away".into());
            Some(Place { host: self.host_on(it.road?)?, name: it.name.into(), why })
        };
        let all = self.goes_to.get(&id).and_then(|it| it.1.clone());
        let mut all = all.unwrap_or_else(|| self.own_computers().into_iter().filter_map(known).collect());
        all.retain(|it| Some(it.host) != on);
        all
    }

    /// What the press says that lets it go on, and where it does. Nothing for where: there are several, and one is chosen.
    /// Nothing at all: there is only one, and something stands in its way.
    pub fn goes_on_with(&self, id: ThingId) -> Option<(String, Option<HostId>)> {
        if !self.can_go_on(id) {
            return None;
        }
        match &self.places_for(id)[..] {
            [] | [Place { why: Some(_), .. }] => None,
            [it] if Some(it.host) == self.hosts[self.home()].id => Some(("Go on here".into(), Some(it.host))),
            [it] => Some((format!("Go on at {}", it.name), Some(it.host))),
            _ => Some((ELSEWHERE.into(), None)),
        }
    }

    /// Another one does there what this one did not.
    pub fn go_on_at(&mut self, id: ThingId, on: HostId) {
        if !self.can_go_on(id) {
            return;
        }
        // The computer of its session decides, not the one on which it was.
        let Some(of) = self.thing(id).and_then(|it| it.from) else { return };
        if !self.only_now(of) {
            return;
        }
        let new = ThingId(self.luck.id(self.now));
        self.leads.push(id);
        self.act(of.0, Act::GoOn { thing: id, new, on: Some(on) });
    }

    /// Before the press the choice says where a folder is missing, so the engine is asked as soon as somebody sees it.
    pub(crate) fn look_at_places(&mut self) {
        if !self.told && !self.sight_changed() {
            return;
        }
        self.lead_on();
        let mut all: Vec<ThingId> = self.in_sight().into_iter().filter_map(|it| it.thing()).collect();
        for of in all.clone() {
            all.extend(self.rows.kin(of).filter(|it| it.from == Some(of)).map(|it| it.id));
        }
        all.sort_unstable();
        all.dedup();
        all.retain(|it| self.can_go_on(*it));
        self.goes_to.retain(|it, _| all.contains(it));
        // Something else may stand in the way when one comes or goes.
        let reach: Vec<_> = self.hosts.iter().map(|it| it.reach).collect();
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

    pub(crate) fn places_came(&mut self, id: ThingId, got: Result<Got, No>) {
        if let (Ok(Got::Places(all)), Some(it)) = (got, self.goes_to.get_mut(&id)) {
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
                let waits = it.from.and_then(|of| self.slips.get(&of.0)).is_some_and(|it| {
                    it.acts.iter().any(|it| it.no.is_none() && matches!(it.act, Act::GoOn { thing, .. } if thing == id))
                });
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
