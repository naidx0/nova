//! Which computer is at the end of which road.

use nova_model::{Act, Browser, Face, NICK, Thing, ThingId, Tidy};

use uuid::Uuid;

use crate::list::Computer;
use crate::{Desk, HERE, Out, Reach, Show};

impl Desk {
    /// The last identity the window saw on this road, even while the computer is away.
    pub fn host_on(&self, road: &str) -> Option<nova_model::HostId> {
        self.hosts.iter().find(|h| h.road.as_deref() == Some(road))?.id
    }

    /// The computer that this is on.
    pub fn is_on(&self, thing: ThingId) -> Option<nova_model::HostId> {
        self.hosts[self.host_of(thing.0)?].id
    }

    /// The road to the computer that this is on, or that it is meant for. Nothing when no link was started to it.
    pub fn road_of(&self, thing: ThingId) -> Option<&str> {
        let h = self.rows.get(&thing.0).map(|r| r.h).or_else(|| self.slips.get(&thing.0).map(|s| s.h))?;
        self.hosts[h].road.as_deref()
    }

    /// The place of the computer on which it works, and on which its files lie. Of a copy that is another one than the one
    /// that has the copy, and nothing when this window has no way there.
    pub(crate) fn lies_on(&self, thing: ThingId) -> Option<usize> {
        match self.thing(thing).and_then(|it| it.on.as_ref()) {
            Some(on) => self.hosts.iter().position(|it| it.id == Some(on.host.id) && !it.over),
            None => self.host_of(thing.0),
        }
    }

    /// The road to that computer.
    pub fn road_to(&self, thing: ThingId) -> Option<&str> {
        self.hosts[self.lies_on(thing)?].road.as_deref()
    }

    /// The computer at the end of this road. Until it answers, its name is the road.
    pub fn computer_at(&self, road: &str) -> Option<Computer<'_>> {
        let h = self.hosts.iter().position(|h| h.road.as_deref() == Some(road))?;
        Some(self.computer(h))
    }

    /// The computer that it is on, or that a new one would be on. Of one that is only a copy here, the one that it works on, by
    /// the road on which that copy came.
    pub fn computer_for(&self, thing: ThingId) -> Option<Computer<'_>> {
        let h = self.host_for(thing);
        let at = (h < self.hosts.len()).then(|| self.computer(h))?;
        let it = self.thing(thing);
        let Some(on) = it.and_then(|it| self.works_on(it)) else { return Some(at) };
        let reach = if it.is_some_and(|it| self.nobody_hears(it, h)) { Reach::Away } else { at.reach };
        Some(Computer { name: on.name, laptop: on.laptop, made: on.made, reach, ..at })
    }

    /// The person's own computers, where new work can go, with the number that `choose_computer` takes.
    pub fn own_computers(&self) -> Vec<(usize, Computer<'_>)> {
        let own = self.hosts.iter().enumerate().filter(|(_, h)| !h.over && !h.room());
        own.map(|(i, _)| (i, self.computer(i))).collect()
    }

    /// What a computer is called wherever it is named: as the person says, else by one word (`nova_model::computer`). Two that
    /// would be the same are told apart by a number, the same one on every computer.
    pub fn nick(&self, at: usize) -> String {
        self.nicks(Some(at)).into_iter().find(|(h, _)| *h == at).map(|it| it.1).unwrap_or_default()
    }

    /// Those of all computers that are known, and of this one: all are told apart at once, so who needs more than one asks here.
    pub(crate) fn nicks(&self, at: Option<usize>) -> Vec<(usize, String)> {
        let known = |h: &usize| {
            Some(*h) == at || self.hosts[*h].id.is_some() && self.hosts[*h].road.is_some() && !self.hosts[*h].over
        };
        let mut all: Vec<usize> = (0..self.hosts.len()).filter(known).collect();
        // Their ids tell which was there first. One that has none yet comes last.
        all.sort_by_key(|h| (self.hosts[*h].id.is_none(), self.hosts[*h].id));
        let words: Vec<_> = all.iter().map(|h| self.word(*h)).collect();
        let said = |h: usize| self.hosts[h].nova.and_then(|id| self.thing(id)?.nick.as_deref());
        let names = nova_model::computer::apart(
            &all.iter().zip(&words).map(|(h, word)| (said(*h), word.as_str())).collect::<Vec<_>>(),
        );
        all.into_iter().zip(names).collect()
    }

    /// Whole names in the same way, in the same order: "Mac mini" and "Mac mini 2". Once for each change, as every row asks.
    pub(crate) fn tells_apart(&mut self) {
        let mut all: Vec<usize> = (0..self.hosts.len()).filter(|h| !self.hosts[*h].over).collect();
        // One that is at no road any more is still named by what is left of it here, after those that are.
        all.sort_by_key(|h| (self.hosts[*h].road.is_none(), self.hosts[*h].id.is_none(), self.hosts[*h].id));
        let names = all.iter().map(|h| (None, self.hosts[*h].name.trim())).collect::<Vec<_>>();
        let names = nova_model::computer::apart(&names);
        all.into_iter().zip(names).for_each(|(h, name)| self.hosts[h].called = name);
    }

    /// The word for it when nobody gave it a name.
    fn word(&self, at: usize) -> String {
        let it = &self.hosts[at];
        let name = it.name.trim();
        // Somebody else's has the name of that person.
        if it.room() {
            let first = name.split_whitespace().next().unwrap_or(name);
            return if name.chars().count() <= NICK { name.into() } else { first.chars().take(NICK).collect() };
        }
        nova_model::computer::word(name, &it.system, it.laptop)
    }

    /// How the person made Nova look.
    pub fn face(&self) -> Option<&Face> {
        self.own_novas().filter_map(|(_, it)| it.face.as_ref()).max_by_key(|it| it.at)
    }

    /// The Nova of each own computer looks like that, so it is one and the same wherever one opens it.
    pub fn look_like(&mut self, color: &str, shape: &str) {
        let at = self.now.max(self.face().map_or(0, |it| it.at + 1));
        let face = Face { color: color.into(), shape: shape.into(), at };
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Face { id, face: Some(face.clone()) });
        }
    }

    /// A computer that was away while the person chose gets the later face once it is back.
    pub(crate) fn carry_face(&mut self) {
        let Some(face) = self.face().cloned() else { return };
        let old = |it: &Thing| it.face.as_ref().is_none_or(|old| old.at < face.at);
        let lacks: Vec<_> =
            self.own_novas().filter(|(h, it)| self.hosts[*h].listed() && old(it)).map(|(_, it)| it.id).collect();
        lacks.into_iter().for_each(|id| self.act(id.0, Act::Face { id, face: Some(face.clone()) }));
    }

    /// After how many hours sessions that nobody used settle by themselves. 0: never.
    pub fn settles_after(&self) -> u32 {
        self.tidy().unwrap_or(Tidy::FIRST).hours
    }

    /// The same for the tabs of this window.
    pub fn closes_tabs_after(&self) -> u32 {
        self.tidy().unwrap_or(Tidy::FIRST).tabs()
    }

    fn tidy(&self) -> Option<Tidy> {
        self.own_novas().filter_map(|(_, it)| it.tidy).chain(self.taste.tidy).max_by_key(|it| it.at)
    }

    pub fn settle_after(&mut self, hours: u32) {
        self.choose_tidy(hours, self.closes_tabs_after());
    }

    pub fn close_tabs_after(&mut self, hours: u32) {
        self.choose_tidy(self.settles_after(), hours);
    }

    /// Nothing goes by itself.
    pub fn never_tidy(&mut self) {
        self.choose_tidy(0, 0);
    }

    fn choose_tidy(&mut self, hours: u32, tabs: u32) {
        self.taste.knows_tidy = true;
        self.show(crate::Show::Tidied);
        let at = self.now.max(self.tidy().map_or(0, |it| it.at + 1));
        let tidy = Tidy { hours, tabs: Some(tabs), at };
        self.taste.tidy = Some(tidy);
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Tidy { id, tidy });
        }
    }

    /// The same for a computer that was away then, or whose engine was too old. That one is asked again once it is another.
    pub(crate) fn carry_tidy(&mut self) {
        let Some(tidy) = self.tidy() else { return };
        let old = |it: &Thing| it.tidy.is_none_or(|old| old.at < tidy.at);
        let asks = |h: usize| self.hosts[h].listed() && !self.hosts[h].no_tidy;
        let lacks: Vec<_> = self.own_novas().filter(|(h, it)| asks(*h) && old(it)).map(|(_, it)| it.id).collect();
        lacks.into_iter().for_each(|id| self.act(id.0, Act::Tidy { id, tidy }));
    }

    /// The computers that are too old to know it.
    pub(crate) fn cannot_tidy(&self) -> Vec<&str> {
        self.own_novas().filter(|(h, _)| self.hosts[*h].no_tidy).map(|(h, _)| self.hosts[h].name.as_str()).collect()
    }

    /// Whether agents name their sessions, on all own computers alike.
    pub fn names_sessions(&self) -> bool {
        self.own_novas().all(|(_, it)| !it.unnamed)
    }

    pub fn name_or_not(&mut self) {
        let on = !self.names_sessions();
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Names { id, on });
        }
    }

    /// Even one computer updating needs an Off switch. One press stops them all.
    pub fn renews(&self) -> bool {
        self.own_novas().any(|(_, it)| it.renews)
    }

    /// A session that a limit cut off goes on by itself once that is over. One switch for all own computers.
    pub fn resumes(&self) -> bool {
        self.own_novas().all(|(_, it)| !it.stays)
    }

    pub fn resume_or_not(&mut self) {
        let on = !self.resumes();
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Resumes { id, on });
        }
    }

    /// Which browser agents use, on all own computers alike. Where they differ it is the one that lets them the least.
    pub fn browser(&self) -> Browser {
        let is = |by| self.own_novas().any(|(_, it)| it.browser == by);
        [Browser::Nova, Browser::Ask]
            .into_iter()
            .find(|by| is(*by))
            .unwrap_or_else(|| if is(Browser::Any) { Browser::Any } else { Browser::Nova })
    }

    pub fn browse_with(&mut self, by: Browser) {
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Browses { id, by });
        }
    }

    pub fn renew_or_not(&mut self) {
        let on = !self.renews();
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Renews { id, on });
        }
    }

    /// By the number of the computer.
    pub fn own_novas(&self) -> impl Iterator<Item = (usize, &Thing)> {
        let own = self.hosts.iter().enumerate().filter(|(_, h)| !h.over && !h.room() && h.road.is_some());
        own.filter_map(|(at, h)| Some((at, self.thing(h.nova?)?)))
    }

    /// Nothing: the one it gets by itself.
    pub fn call(&mut self, at: usize, nick: &str) {
        if let Some(id) = self.hosts[at].nova {
            self.act(id.0, Act::Nick { id, nick: nick.trim().into() });
        }
    }

    /// The person is done with a room of somebody else, or took away another computer of theirs: it goes, with all that is
    /// kept of it here.
    pub fn forget_computer(&mut self, road: &str) {
        let Some(h) = self.hosts.iter().position(|h| h.road.as_deref() == Some(road)).filter(|_| road != HERE) else {
            return;
        };
        let gone: Vec<_> = self.stopped.keys().copied().filter(|t| self.host_of(t.0) == Some(h)).collect();
        gone.into_iter().for_each(|t| _ = self.stopped.remove(&t));
        let mut all: Vec<Uuid> = self.slips.iter().filter(|(_, s)| s.h == h).map(|(id, _)| *id).collect();
        for id in all.drain(..) {
            self.slips.remove(&id);
            self.acts.retain(|_, about| *about != id);
            self.keep_slip(id, false);
        }
        all.extend(self.rows.iter().filter(|(_, r)| r.h == h).map(|(id, _)| *id));
        for id in all {
            self.under.remove(&id);
            self.put(id, h, None);
        }
        self.asked.retain(|_, (at, _)| *at != h);
        // Whoever takes their other computer away wants none now.
        if !self.hosts[h].room() && !self.hosts[h].over {
            self.taste.put_off.later(crate::steps::Step::Computer);
        }
        let host = &mut self.hosts[h];
        (host.reach, host.road, host.over) = (Reach::Away, None, true);
        let id = host.id.take();
        self.tells_apart();
        self.models_came();
        if let Some(id) = id {
            self.taste.picks.remove(&id);
            self.taste.from_settings.remove(&id);
            self.forgets_came(id);
            self.forgets_habits_of(id);
            self.outs.push(Out::Keep { name: format!("host-{id}"), bytes: None, now: false });
        }
        self.stale = true;
        self.show(Show::Computers);
    }
}
