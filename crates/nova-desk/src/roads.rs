//! Which computer is at the end of which road.

use nova_model::{Act, Browser, Face, NICK, Thing, ThingId};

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

    /// The computer at the end of this road. Until it answers, its name is the road.
    pub fn computer_at(&self, road: &str) -> Option<Computer<'_>> {
        let h = self.hosts.iter().position(|h| h.road.as_deref() == Some(road))?;
        Some(self.computer(h))
    }

    /// The computer that it is on, or that a new one would be on.
    pub fn computer_for(&self, thing: ThingId) -> Option<Computer<'_>> {
        let h = self.host_for(thing);
        (h < self.hosts.len()).then(|| self.computer(h))
    }

    /// The person's own computers, where new work can go, with the number that `choose_computer` takes.
    pub fn own_computers(&self) -> Vec<(usize, Computer<'_>)> {
        let own = self.hosts.iter().enumerate().filter(|(_, h)| !h.over && !h.room());
        own.map(|(i, _)| (i, self.computer(i))).collect()
    }

    /// The short name of the computer that it is on, or that a new one would be on.
    pub fn nick_for(&self, thing: ThingId) -> Option<String> {
        let h = self.host_for(thing);
        (h < self.hosts.len()).then(|| self.nick(h))
    }

    /// Why nothing goes on there now, for its line in a list. One that says why it lets nobody in is awake, and so nobody knows
    /// it of one that never answered.
    pub fn rests(&self, at: usize) -> Option<&'static str> {
        let it = self.hosts.get(at).filter(|it| it.reach == Reach::Away)?;
        let why = !it.trouble.is_empty() && it.trouble != nova_model::AWAY;
        Some(if why || it.seen == 0 { "not reachable" } else { "asleep" })
    }

    /// What a computer is called where there is little room: as the person says, else its own name when that is short, else its
    /// kind. Two of a kind are told apart by a number, the same one on every computer.
    pub fn nick(&self, at: usize) -> String {
        let made = |at: usize| {
            let it = &self.hosts[at];
            if let Some(nick) = it.nova.and_then(|id| self.thing(id)?.nick.clone()) {
                return nick;
            }
            let name = it.name.trim();
            let known = ["MacBook", "Mac mini", "Mac Studio", "Mac Pro", "iMac", "Surface", "ThinkPad"];
            if name.chars().count() <= NICK {
                return name.into();
            }
            // Somebody else's has the name of that person.
            if it.room() {
                return name.split_whitespace().next().unwrap_or(name).chars().take(NICK).collect();
            }
            let kind = known.into_iter().find(|kind| name.to_lowercase().contains(&kind.to_lowercase()));
            kind.unwrap_or(match (&*it.system, it.laptop) {
                ("macos", true) => "MacBook",
                ("macos", false) => "Mac",
                (_, true) => "Laptop",
                ("linux", false) => "Linux",
                _ => "PC",
            })
            .into()
        };
        let mine = made(at);
        let before = (0..self.hosts.len())
            .filter(|h| {
                self.hosts[*h].id < self.hosts[at].id
                    && self.hosts[*h].id.is_some()
                    && self.hosts[*h].road.is_some()
                    && !self.hosts[*h].over
                    && made(*h) == mine
            })
            .count();
        if before == 0 {
            mine
        } else {
            format!("{} {}", mine.chars().take(NICK - 2).collect::<String>().trim_end(), before + 1)
        }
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
        let host = &mut self.hosts[h];
        (host.reach, host.road, host.over) = (Reach::Away, None, true);
        if let Some(id) = host.id.take() {
            self.taste.picks.remove(&id);
            self.forgets_came(id);
            self.forgets_habits_of(id);
            self.outs.push(Out::Keep { name: format!("host-{id}"), bytes: None, now: false });
        }
        self.stale = true;
        self.show(Show::Computers);
    }
}
