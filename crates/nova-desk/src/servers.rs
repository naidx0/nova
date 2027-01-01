//! What agents can use: the servers of each computer.

use crate::{Asked, Desk, Over, Reach, Show, Strip, View};
use nova_model::{
    Act, Get, Got, No, Row, Server, ServerId,
    health::Part,
    servers::{AskServer, DoServer, Login, May, Plugin, Visit, Works},
};

#[cfg(test)]
thread_local! {
    /// How often all connections were put in order.
    pub(crate) static SORTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What became of the text that the person pasted. The text itself is nowhere here: it may hold a key.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    Asked,
    There(Vec<ServerId>),
    Plugins(Vec<nova_model::servers::Plugin>),
    /// And why.
    No(String),
}

impl Desk {
    /// As they were added, those of this computer first.
    pub fn servers(&self) -> Vec<&Server> {
        #[cfg(test)]
        SORTS.set(SORTS.get() + 1);
        let mut all: Vec<(&Server, usize)> = self.all().collect();
        all.sort_unstable_by_key(|(it, h)| (*h, it.made, it.id));
        all.into_iter().map(|(it, _)| it).collect()
    }

    pub fn server(&self, id: ServerId) -> Option<&Server> {
        self.one(id.0)
    }

    /// The computer that it is on answers.
    pub(crate) fn is_there(&self, it: &Server) -> bool {
        self.host_of(it.id.0).is_some_and(|h| self.hosts[h].reach == Reach::Here)
    }

    /// On this computer. `mail`: its mail is wanted in the Inbox. What comes of it is in `added`.
    pub fn add_server(&mut self, text: &str, mail: bool) {
        self.ask_server(AskServer::Add { text: text.into(), mail });
    }

    pub fn ask_server(&mut self, ask: AskServer) {
        let here = self.own_computers().first().map(|(h, _)| *h).filter(|h| self.hosts[*h].reach == Reach::Here);
        if here.is_none() && ask == AskServer::Plugins {
            // Somebody was quicker than the engine. They come with it, and nobody has to press again.
            self.plugins_late = true;
            return;
        }
        if let Some(h) = here
            && matches!(ask, AskServer::Plugins | AskServer::RemovePlugin { .. } | AskServer::Install { .. })
        {
            if ask == AskServer::Plugins {
                let on = |it: &usize| *it != h && self.hosts[*it].reach == Reach::Here;
                let others: Vec<_> = self.own_computers().iter().map(|it| it.0).filter(on).collect();
                others.into_iter().for_each(|it| self.ask_plugins(it));
            }
            self.plugin_query = self.ask(h, Asked::Plugins, Get::Server(ask));
            return;
        }
        self.added = Some(match here {
            Some(h) => {
                self.adding = self.ask(h, Asked::Server, Get::Server(ask));
                Added::Asked
            }
            None => Added::No(format!("{}. Try again", crate::words::ENGINE_AWAY)),
        });
    }

    fn ask_plugins(&mut self, h: usize) {
        self.ask(h, Asked::TheirPlugins, Get::Server(AskServer::Plugins));
    }

    /// Another computer of the person is there: what it has beside its list, so that it is known here also when it sleeps.
    pub(crate) fn ask_what_works(&mut self, h: usize) {
        let home = crate::connected::here(self);
        if home == Some(h) && std::mem::take(&mut self.plugins_late) {
            return self.ask_server(AskServer::Plugins);
        }
        if self.hosts[h].room() || home.is_none_or(|home| home == h) {
            return;
        }
        self.ask_plugins(h);
        if !self.hosts[h].health.contains_key(&Part::Github) {
            self.check(h, Part::Github);
        }
    }

    /// An older Nova does not say it, and then nothing is known of them.
    pub(crate) fn their_plugins(&mut self, h: usize, got: Result<Got, No>) {
        let Ok(Got::Plugins(all)) = got else { return };
        // What it runs, and what went wrong with that, is for its own computer.
        let named = |it: Plugin| Plugin { parts: vec![], defaults: 0, issue: None, ..it };
        let all: Vec<_> = all.into_iter().map(named).collect();
        if self.hosts[h].plugins != all {
            (self.hosts[h].plugins, self.hosts[h].changed) = (all, true);
            self.keep_host(h);
            self.show(Show::Control);
        }
    }

    /// How often agents used the services, of each own computer that is here. For each look at them once.
    pub fn ask_server_uses(&mut self) {
        for h in self.own_here() {
            if !self.asked.values().any(|(at, ask)| *at == h && matches!(ask, Asked::ServerUses)) {
                self.ask(h, Asked::ServerUses, Get::Server(AskServer::Uses));
            }
        }
    }

    /// One from before this has nothing to say.
    pub(crate) fn server_uses_came(&mut self, h: usize, got: Result<Got, No>) {
        self.hosts[h].server_uses = if let Ok(Got::ServerUses(it)) = got { Some(it) } else { None };
        self.show(Show::Control);
    }

    /// For pictures: as if the computer had said it.
    #[doc(hidden)]
    pub fn pretend_uses(&mut self, h: usize, uses: nova_model::ServerUses) {
        self.server_uses_came(h, Ok(Got::ServerUses(uses)));
    }

    fn counts_of(&self, id: ServerId) -> Option<&nova_model::ServerUses> {
        self.hosts[self.host_of(id.0)?].server_uses.as_ref()
    }

    /// Nothing: not used since `server_counts`, or nobody counts it there.
    pub fn server_uses(&self, id: ServerId) -> Option<&nova_model::TimesUsed> {
        self.counts_of(id)?.uses.iter().find(|it| it.0 == id).map(|it| &it.1)
    }

    /// Since when the computer of this service counts.
    pub fn server_counts(&self, id: ServerId) -> Option<nova_model::Ms> {
        self.counts_of(id).map(|it| it.since)
    }

    /// The link is another one now. Whether the engine still did it only the list can say.
    pub(crate) fn server_lost(&mut self, h: usize) {
        let waits = matches!(self.asked.get(&self.adding), Some((at, Asked::Server)) if *at == h);
        if waits && self.added == Some(Added::Asked) {
            self.added = Some(Added::No("The connection broke. Try again".into()));
            self.show(Show::Control);
        }
    }

    /// Only what was asked last is waited for.
    pub(crate) fn server_came(&mut self, id: u64, got: Result<Got, No>) {
        if id != self.adding {
            return;
        }
        self.added = Some(match got {
            Ok(Got::Plugins(list)) => Added::Plugins(list),
            Ok(Got::Added(ids)) => Added::There(ids),
            Ok(_) => Added::No("Update Nova there first".into()),
            Err(no) => Added::No(no.words),
        });
        self.show(Show::Control);
    }

    /// A callback port belongs to the computer that opens the browser.
    pub fn sign_in(&mut self, id: ServerId, local: &str) {
        self.shut_allow.remove(&id);
        let Some(h) = self.host_of(id.0) else { return };
        if self.hosts[h].road.as_deref() != Some(local) || self.hosts[h].reach != Reach::Here {
            self.say_note("Sign in on its computer");
            return;
        }
        if self.server(id).is_some_and(|it| it.reach.is_slack()) {
            self.slack_waits(false);
        }
        if self.server(id).is_some_and(Server::asks)
            && !self.asked.values().any(|(_, ask)| matches!(ask,Asked::SignIn(it) if *it==id))
        {
            self.ask(h, Asked::SignIn(id), Get::Server(AskServer::SignIn { server: id }));
        }
    }

    /// An admin has to say yes first, or nobody waits for that any more.
    pub fn slack_waits(&mut self, yes: bool) {
        if self.taste.slack_waits != yes {
            (self.taste.slack_waits, self.stale) = (yes, true);
            self.show(Show::Control);
        }
    }

    /// The page of this sign-in is a tab in front. Gives what lay over the tabs, for `ends_allow`.
    pub fn opens_allow(&mut self, id: ServerId) -> Over {
        let (view, over) = (View::Allow(id), self.over());
        self.stale = true;
        self.put_over(Over::Nothing);
        if !self.places.find(view) {
            let group = self.group_here();
            self.places.open(view, Strip::Browser, None, false);
            self.places.stood_in(group);
        }
        over
    }

    /// Its page goes. Who still has it in front is back where they pressed, and all others stay where they are.
    pub fn ends_allow(&mut self, id: ServerId, back: Over) {
        let view = View::Allow(id);
        let front = self.over() == Over::Nothing && self.front() == view;
        self.stale = true;
        self.under_all(|d| d.places.forget(view));
        if front {
            self.put_over(back);
        }
        self.show(Show::Tabs);
    }

    /// The person closed its page: nobody waits for an Allow any more, and its row says why.
    pub fn shuts_allow(&mut self, id: ServerId) {
        self.do_server(DoServer::SignOut { id });
        self.shut_allow.insert(id);
        self.show(Show::Control);
    }

    pub(crate) fn has_shut_allow(&self, id: ServerId) -> bool {
        self.shut_allow.contains(&id)
    }

    /// Whose address is the next one.
    pub fn next_visit(&self) -> Option<ServerId> {
        self.visits.front().map(|it| it.0)
    }

    /// Only the window that asked receives the one-time address.
    pub fn take_visit(&mut self) -> Option<(ServerId, Visit)> {
        while let Some((id, visit)) = self.visits.pop_front() {
            // It can be here before the row says that the sign-in waits. Who cancelled took it away already.
            let waits = |it: &Server| it.asks() || it.on && it.login == Some(Login::Waiting);
            if self.server(id).is_some_and(|it| waits(it) && self.is_there(it)) {
                return Some((id, visit));
            }
        }
        None
    }

    pub fn do_server(&mut self, act: DoServer) {
        if matches!(act, DoServer::SignOut { .. } | DoServer::Switch { on: false, .. } | DoServer::Drop { .. }) {
            let id = act.id();
            self.visits.retain(|(it, _)| *it != id);
            self.asked.retain(|_, (_, ask)| !matches!(ask, Asked::SignIn(it) if *it == id));
        }
        self.act(act.id().0, Act::Server(act));
    }
}

/// How a row looks once the host has done this.
pub(crate) fn apply(act: &DoServer, row: Option<Row>) -> Option<Row> {
    let Some(Row::Server(mut it)) = row else { return row };
    match act {
        DoServer::Switch { on, .. } => it.on = *on,
        DoServer::SwitchIn { workspace, on, .. } => {
            it.not_in.retain(|not| not != workspace);
            it.not_in.extend((!on).then_some(*workspace));
        }
        DoServer::Mail { on, .. } => it.mail = it.mail.map(|_| *on),
        DoServer::Agents { on, .. } => (it.agents, it.inbox) = (*on, *on),
        DoServer::Thinks { on, .. } => it.thinks = *on,
        DoServer::May { may, .. } => (it.presses, it.writes) = (*may > May::Reads, *may == May::Agents),
        DoServer::Try { .. } => it.is_tried_anew(),
        DoServer::SignOut { .. } => {
            it.login = Some(Login::Needed);
            it.tools.clear();
            it.works = Works::No("Sign in to use this service.".into());
        }
        DoServer::Drop { .. } => return None,
    }
    Some(Row::Server(it))
}
