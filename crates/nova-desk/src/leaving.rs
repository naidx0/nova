//! A whole session goes on at another computer: where it can, what stands in the way there, what stays here, and the line over
//! the box of the one that was left.

use nova_model::{Act, Elsewhere, Get, Got, HostId, Kind, Leaving, No, Place, Thing, ThingId, afar};

use crate::{
    Asked, Desk, Reach, Show,
    relay::{Next, Stands},
    words,
};

/// The computers at which this one can go on, as its engine says. Nobody presses twice at once, so one is enough.
#[derive(Default)]
pub(crate) struct Where {
    of: Option<ThingId>,
    places: Option<Result<Vec<Place>, String>>,
}

/// One computer to go on at, before anybody presses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    pub host: HostId,
    pub name: String,
    /// What stands in the way there, or what stays here. Empty: nothing.
    pub says: String,
    /// All that stays, for whoever wants to know.
    pub stays: String,
    /// Keys that go along. Empty: none.
    pub along: String,
    /// It has a plan, and that stays here.
    pub plan: bool,
    pub goes: bool,
}

impl Desk {
    /// It is a session of the person that works here, and there is another computer.
    pub fn can_go_elsewhere(&self, id: ThingId) -> bool {
        let own = |it: &Thing| {
            let helps = it.from.is_some() || it.inside || it.caller.is_some() || it.routine.is_some();
            matches!(it.kind, Kind::Thread { pick: Some(_) }) && !helps && it.on.is_none() && !it.cloud
        };
        let here = self.host_of(id.0).filter(|h| self.hosts[*h].reach == Reach::Here && !self.hosts[*h].room());
        self.thing(id).is_some_and(|it| own(it) && it.elsewhere.is_none())
            && !self.is_nova(id)
            && here.is_some_and(|here| self.own_computers().iter().any(|it| it.0 != here))
    }

    /// The person looks where it can go on, so its engine is asked how it is there now.
    pub fn look_elsewhere(&mut self, id: ThingId) {
        let Some(h) = self.host_of(id.0).filter(|_| self.can_go_elsewhere(id)) else { return };
        self.goes_where = Where { of: Some(id), places: None };
        self.ask(h, Asked::Elsewhere(id), Get::Elsewhere(id));
    }

    pub(crate) fn elsewhere_came(&mut self, id: ThingId, got: Result<Got, No>) {
        if self.goes_where.of != Some(id) {
            return;
        }
        self.goes_where.places = Some(match got {
            Ok(Got::Places(all)) => Ok(all),
            Ok(_) => return,
            Err(no) => Err(no.words),
        });
        self.show(Show::Box(id));
    }

    /// Each other computer. Until the engine has looked, those that this window knows, and nobody can press yet.
    /// An error: why it can go to none at all.
    pub fn ways_elsewhere(&self, id: ThingId) -> Result<Vec<Way>, &str> {
        let known = self.goes_where.places.as_ref().filter(|_| self.goes_where.of == Some(id));
        match known {
            Some(Ok(all)) => Ok(all.iter().map(way).collect()),
            Some(Err(why)) => Err(why),
            None => {
                let here = self.host_of(id.0);
                let one = |(h, it): (usize, crate::Computer<'_>)| {
                    let says = if it.reach == Reach::Away { "Offline" } else { "Connecting" };
                    let (host, name) = (self.host_on(it.road?)?, it.name.to_owned());
                    (Some(h) != here).then(|| Way {
                        host,
                        name,
                        says: says.into(),
                        stays: String::new(),
                        along: String::new(),
                        plan: false,
                        goes: false,
                    })
                };
                Ok(self.own_computers().into_iter().filter_map(one).collect())
            }
        }
    }

    pub fn go_elsewhere(&mut self, id: ThingId, on: HostId) {
        if self.can_go_elsewhere(id) {
            let new = ThingId(self.luck.id(self.now));
            self.act(id.0, Act::GoElsewhere { thing: id, new, on: Some(on) });
        }
    }

    pub fn stay_here(&mut self, id: ThingId) {
        if let Some(it) = self.thing(id).and_then(|it| it.elsewhere.as_deref()).filter(|it| it.may_stay()) {
            let new = it.thing;
            self.act(id.0, Act::GoElsewhere { thing: id, new, on: None });
        }
    }

    /// It goes on elsewhere, so nobody writes here any more.
    pub fn is_left(&self, id: ThingId) -> bool {
        self.thing(id).and_then(|it| it.elsewhere.as_deref()).is_some_and(Elsewhere::is_shut)
    }

    /// Nobody writes here any more, so there is no box. What was still typed in it when it went stays to be read and copied.
    pub fn hides_box(&self, id: ThingId) -> bool {
        let paper = self.paper(id);
        self.is_left(id) && paper.text.trim().is_empty() && paper.files.is_empty()
    }

    /// The same as in the line over its box, for the list. Empty while one writes here.
    pub(crate) fn left_for(&self, it: &Thing) -> String {
        let shut = it.elsewhere.as_ref().is_some_and(|it| it.is_shut());
        self.stands_elsewhere(it).filter(|_| shut).map_or(String::new(), |it| it.head)
    }

    /// Where it went, or that it goes there.
    pub(crate) fn stands_elsewhere(&self, it: &Thing) -> Option<Stands> {
        let to = it.elsewhere.as_deref()?;
        let of = |h: &usize| self.hosts[*h].id == Some(to.host.id);
        let known = self.own_computers().into_iter().find(|it| of(&it.0)).map(|it| it.1);
        let name = known.as_ref().map(|it| it.name.to_owned()).or(to.nick.clone());
        let name = name.unwrap_or_else(|| to.host.name.clone());
        let there = self.thing(to.thing).map(|it| it.id);
        let goes = format!("Moving to {name}");
        let (head, says, next) = match to.way {
            Leaving::Waits => (format!("{goes} when it's done"), String::new(), Next::Stays),
            Leaving::Goes => (goes, String::new(), Next::Stays),
            Leaving::Lost => (goes, format!("{name} is no longer connected. It may still run there"), Next::Here),
            Leaving::Closed => (goes, "Starts as soon as that computer responds".into(), Next::Back),
            Leaving::Went => (format!("Continued on {name}"), String::new(), Next::Leads(there)),
        };
        Some(Stands { head, says, made: known.map(|it| it.made), gone: None, next })
    }
}

fn way(it: &Place) -> Way {
    let says = match &it.why {
        Some(why) => words::capital(why),
        None if it.stays.is_empty() => String::new(),
        None => format!("{} won't be moved", afar::some_of(&it.stays, it.more, 1)),
    };
    let stays = if it.stays.is_empty() { String::new() } else { afar::some_of(&it.stays, it.more, 20) };
    let along = if it.along.is_empty() {
        String::new()
    } else {
        format!("Includes {} from its commits", afar::some_of(&it.along, 0, 1))
    };
    Way { host: it.host, name: it.name.clone(), says, stays, along, plan: it.plan, goes: it.why.is_none() }
}
