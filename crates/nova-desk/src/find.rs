//! One search over all that this window knows and every computer that is here, and what a press on a link does.

use crate::{Asked, Command, Desk, FAR, Out, Over, PAGE, Reach, Show, View, words};
use nova_model::{Found, Get, ItemId, Kind, Profile, Thing, ThingId, files, tools};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

/// No more than one can look through.
const MOST: usize = 50;

/// What one computer found.
#[derive(Default)]
pub(crate) struct Looked {
    /// What it looks for now. One question at a time: whoever types fast asks for the last word only.
    now: Option<String>,
    /// What it looked for, and what it found.
    text: String,
    found: Vec<Found>,
}

/// Of so many talks it is remembered where the person read. Then the oldest is forgotten.
const READ: usize = 200;

/// What the person wants to see of a talk, which may not have been read so far back yet.
#[derive(Clone, Copy)]
pub(crate) enum Seek {
    Item(ItemId),
    /// The message that this line quotes.
    Wish(ItemId),
    /// A message between sessions, by the name that it has on both sides.
    Said(ItemId),
    /// The same item as `Item`, and seen whole.
    Open(ItemId),
    /// What stood on top when the person left the talk, and its place. If it is gone nobody looks further up than that.
    Read(ItemId, u64),
}

/// In which talk, and how many items are asked for next on the way there.
pub(crate) type Sought = (ThingId, Seek, u32);

pub(crate) struct Place {
    thing: ThingId,
    item: Option<ItemId>,
    around: Option<String>,
}

/// A thread, page or terminal that has the words.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit<'a> {
    pub thing: ThingId,
    /// The words around the match, or what it said last.
    pub around: &'a str,
    /// Where in the thread they stand: `go_to` goes there.
    pub item: Option<ItemId>,
    pub away: bool,
}

impl Desk {
    /// The words in the field of Find. Call it with each letter, and with none when Find closes.
    pub fn find(&mut self, text: &str) {
        let text = text.trim();
        if self.finds != text {
            self.finds = text.into();
            self.hits.clear();
            (0..self.hosts.len()).for_each(|h| self.look_on(h));
            self.gather();
        }
    }

    /// Best first: what has the words in its name, then in that of its project, then in its last line, then anywhere in it. What is
    /// settled or closed stands among them as all others do.
    pub fn hits(&self) -> impl Iterator<Item = Hit<'_>> {
        self.hits.iter().filter_map(|place| {
            let (it, h) = (self.thing(place.thing)?, self.host_of(place.thing.0)?);
            let around = place.around.as_ref().unwrap_or(&it.line);
            Some(Hit { thing: it.id, around, item: place.item, away: self.away(h) })
        })
    }

    /// A computer still looks, so there may be more in a moment.
    pub fn searching(&self) -> bool {
        self.hosts.iter().any(|h| h.reach == Reach::Coming || h.looked.now.is_some())
    }

    /// The computers that could not be asked, in words. Of these only names and last lines are found.
    pub fn not_searched(&self) -> Option<String> {
        let gone = self.hosts.iter().filter(|h| h.reach == Reach::Away && h.id.is_some());
        let (silent, away): (Vec<_>, Vec<_>) = gone.partition(|h| h.trouble == words::SILENT);
        let called = |all: Vec<&crate::Host>| all.into_iter().map(|h| h.called.clone()).collect();
        words::are_away(called(away), called(silent)).map(|it| words::not_searched(&it))
    }

    /// Asks a computer when it is here and has nothing else to look for.
    pub(crate) fn look_on(&mut self, h: usize) {
        let (text, host) = (&self.finds, &mut self.hosts[h]);
        let looked = &mut host.looked;
        if !text.is_empty() && host.reach == Reach::Here && looked.now.is_none() && looked.text != *text {
            let text = text.clone();
            looked.now = Some(text.clone());
            self.ask(h, Asked::Find, Get::Find { text, count: MOST as u32 });
        }
    }

    pub(crate) fn looked(&mut self, h: usize, found: Vec<Found>) {
        let looked = &mut self.hosts[h].looked;
        (looked.text, looked.found) = (looked.now.take().unwrap_or_default(), found);
        self.look_on(h);
        self.gather();
    }

    pub(crate) fn gather(&mut self) {
        let low = self.finds.to_lowercase();
        let parts: Vec<&str> = low.split_whitespace().collect();
        let has = |text: &str| {
            let text = text.to_lowercase();
            parts.iter().all(|part| text.contains(part))
        };
        let mut known: Vec<_> = self.things().filter(|_| !parts.is_empty()).collect();
        // For the same words each stays where it stands: somebody reads the list, or aims at a line of it.
        let stood: HashMap<_, _> = self.hits.iter().enumerate().map(|(at, it)| (it.thing, at)).collect();
        known.sort_unstable_by_key(|t| (stood.get(&t.id).copied().unwrap_or(MOST), Reverse(t.touched), t.id));
        let (named, rest): (Vec<_>, Vec<_>) = known.into_iter().partition(|t| has(&t.name));
        let (inside, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|t| has(self.folder_names(t).1));
        let said = rest.into_iter().filter(|t| has(&t.line));
        // Who is found by its project says so: nothing else in the line has the words.
        let inside = inside.into_iter().map(|t| (t.id, None, Some(self.folder_names(t).1.to_owned())));
        let of = |t: &Thing| (t.id, None, None);
        let known = named.into_iter().map(of).chain(inside).chain(said.map(of));
        // What was found for the beginning of a word stands until the rest is looked for, if one can see that it fits.
        let begins = |l: &&Looked| !l.text.is_empty() && self.finds.starts_with(&l.text);
        let fits = |l: &Looked, f: &Found| l.text == self.finds || has(&f.around);
        let found = self.hosts.iter().map(|h| &h.looked).filter(begins);
        let mut found: Vec<_> =
            found.flat_map(|l| l.found.iter().enumerate().filter(move |(_, f)| fits(l, f))).collect();
        // The best of each computer, then the second best.
        found.sort_by_key(|(at, _)| *at);
        let place = |f: &Found| (f.thing, f.item, Some(f.around.clone()));
        let mut seen = HashSet::new();
        let all = known.chain(found.into_iter().map(|(_, f)| place(f)));
        let mut all: Vec<_> = all
            .filter_map(|(thing, item, around)| {
                self.thing(thing).filter(|_| seen.insert(thing))?;
                Some(Place { thing, item, around })
            })
            .collect();
        all.truncate(MOST);
        self.hits = all;
        self.show(Show::Found);
    }

    /// The sessions with all these words in their name, the last one first.
    pub fn talks_named(&self, words: &str) -> Vec<ThingId> {
        let low = words.to_lowercase();
        let has = |name: &str| low.split_whitespace().all(|word| name.contains(word));
        let is =
            |t: &&Thing| matches!(t.kind, Kind::Thread { .. } | Kind::Room) && !t.inside && has(&t.name.to_lowercase());
        let mut all: Vec<_> = self.things().filter(is).filter(|t| self.nova() != Some(t.id)).collect();
        all.sort_unstable_by_key(|t| (Reverse(t.touched), t.id));
        all.into_iter().map(|t| t.id).collect()
    }

    /// The person wants to see one place at a time. Where they read in what stands beside it stays.
    fn seeks(&mut self, thing: ThingId, seek: Option<Seek>) {
        self.visit(View::Thing(thing));
        self.seek.retain(|it| it.0 != thing && matches!(it.1, Seek::Read(..)));
        self.seek.extend(seek.map(|it| (thing, it, PAGE)));
    }

    /// Opens a thread at this item. When the row is there, `Show::At` says which one it is.
    pub fn go_to(&mut self, thing: ThingId, item: Option<ItemId>) {
        self.seeks(thing, item.map(Seek::Item));
    }

    /// The same for a message between sessions, by the name that it has on both sides. It is not looked for further up.
    pub(crate) fn go_to_said(&mut self, thing: ThingId, said: Option<ItemId>) {
        self.seeks(thing, said.map(Seek::Said));
    }

    /// There it is seen whole, also when another row says it.
    pub(crate) fn go_to_open(&mut self, thing: ThingId, item: Option<ItemId>) {
        self.seeks(thing, item.map(Seek::Open));
    }

    /// To the person's own message that this line of Nova's talk quotes.
    pub fn go_to_wish(&mut self, thing: ThingId, quote: ItemId) {
        self.seeks(thing, Some(Seek::Wish(quote)));
    }

    /// Where one reads in a talk is written down when it goes out of sight, for nobody draws it there. It is there again when
    /// one comes back to its tab, when it opens again and after the next start (decided 81). `leaves`: the window goes.
    pub(crate) fn keeps_where_one_reads(&mut self, leaves: bool) {
        let sight: Vec<_> = self.places.in_front().into_iter().filter_map(View::thing).collect();
        for chat in &self.chats {
            let thing = chat.thing;
            let left = self.seen_since.contains(&thing) && (leaves || !sight.contains(&thing));
            // One that is still on its way there was not read since.
            if !left || !chat.loaded() || self.seek.iter().any(|it| it.0 == thing) {
                continue;
            }
            match chat.reads_where() {
                Some(Some(place)) => _ = self.places.read.insert(thing, place),
                // Nothing was drawn since it opened there.
                Some(None) => {}
                None => _ = self.places.read.remove(&thing),
            }
        }
        while self.places.read.len() > READ {
            self.places.read.pop_first();
        }
        self.seen_since.retain(|it| sight.contains(it));
        for thing in sight {
            if self.seen_since.insert(thing)
                && !leaves
                && self.seek.iter().all(|it| it.0 != thing)
                && let Some((item, n)) = self.places.read.get(&thing)
            {
                self.seek.push((thing, Seek::Read(*item, *n), PAGE));
            }
        }
    }

    /// The person scrolled in it or sent something there. They are not led back to where they read before any more.
    pub(crate) fn reads_no_more(&mut self, thing: ThingId) {
        self.seek.retain(|it| it.0 != thing || !matches!(it.1, Seek::Read(..)));
    }

    /// One step nearer to the item the person wants to see, and to where they read in what came into sight.
    pub(crate) fn step_to(&mut self) {
        for it in std::mem::take(&mut self.seek) {
            let still = self.steps(it);
            self.seek.extend(still);
        }
    }

    /// Gives what is still to be done.
    fn steps(&mut self, (thing, seek, count): Sought) -> Option<Sought> {
        // Its row can be a new one then, and is told before anybody goes there.
        if let Seek::Open(item) = seek
            && let Some(chat) = self.chats.iter_mut().find(|it| it.thing == thing && it.loaded() && !it.coming())
            && let Some(row) = chat.opens(item)
        {
            chat.unfold(row);
            let splices = chat.splices();
            self.outs.extend(splices.into_iter().map(|splice| Out::Show(Show::Rows { thing, splice })));
        }
        let there = match seek {
            Seek::Read(..) => self.places.in_front().contains(&View::Thing(thing)),
            _ => self.front() == View::Thing(thing),
        };
        let Some(chat) = self.chat(thing).filter(|c| there && c.loaded() && !c.lacks()) else {
            return there.then_some((thing, seek, count));
        };
        let (item, session) = match seek {
            Seek::Item(item) | Seek::Open(item) | Seek::Read(item, _) => (Some(item), None),
            Seek::Said(said) => (chat.said_as(said), None),
            Seek::Wish(quote) => chat.quoted(quote).unwrap_or_default(),
        };
        match item.and_then(|item| chat.row_of(item)) {
            None if matches!(seek, Seek::Said(_)) || matches!(seek, Seek::Read(_, n) if chat.from() <= n) => {}
            // Most are near. One that is not in the first page is far, and each page costs the way there and back.
            None if chat.older() => return Some((thing, seek, if self.ask_older(thing, count) { FAR } else { count })),
            Some(row) => {
                self.reads_above(thing, true);
                self.show(if let Seek::Read(..) = seek { Show::On { thing, row } } else { Show::At { thing, row } });
            }
            // It quotes no message, only what the work was called.
            None => session.into_iter().for_each(|it| self.go(View::Thing(it))),
        }
        None
    }

    /// What `nova:9f3ab2` names. Of two with the same end the one on the computer of `from` counts, then the newest.
    pub fn named_by(&self, from: ThingId, link: &str) -> Option<ThingId> {
        let here = self.host_of(from.0);
        let named = self.things().filter(|t| tools::is(t.id.0, link));
        named.max_by_key(|t| (self.host_of(t.id.0) == here, t.touched)).map(|t| t.id)
    }

    /// A press on a link in what the agent of `from` says. `nova:9f3ab2` goes to what it names, an address opens beside
    /// the thread. False: it is something else, a file perhaps, and nothing happened.
    pub fn follow(&mut self, from: ThingId, link: &str) -> bool {
        if link.starts_with(tools::COMPUTER) || link.starts_with(nova_model::does::TOOL) {
            return true;
        }
        if link.starts_with("nova:") {
            match self.named_by(from, link) {
                Some(thing) if self.nova() == Some(thing) => self.run(Command::Nova),
                Some(thing) => self.go(View::Thing(thing)),
                None => self.say_note(words::GONE_LINK),
            }
            return true;
        }
        let Some((url, name)) = words::site(link) else { return false };
        self.page_beside(from, Kind::Page { url, profile: Profile::Mine }, &name);
        true
    }

    /// The path came from another computer. Keep it with the talk that asked, without bringing back
    /// a closed talk or taking the keyboard from the place the person went in the meantime.
    pub fn file_arrived(&mut self, from: ThingId, path: &str, front: View, apart: Option<bool>) -> bool {
        let source = self.places.tab_of(View::Thing(from)).map(|it| it.id);
        if source.is_none() && self.reached != Some(from) {
            return false;
        }
        let here = self.front() == front && self.over() == Over::Nothing;
        // Another conversation in this tab has its own side. Leave its keyboard where it is.
        let mut refocus = None;
        if !here
            && apart.is_none()
            && let Some(tab) = self.tab().filter(|it| Some(it.id) == source)
        {
            // A link in a file belongs to the talk beside which that file stands. Who reads something else there keeps it.
            let talk = self.talk_in(View::Thing(from)).or_else(|| self.carrier(from));
            if talk.is_some() && self.talk_of(tab.at) == talk && tab.tooled(tab.at) {
                return false;
            }
            refocus = Some((tab.id, tab.at, tab.full));
        }
        let stay = (!here || apart == Some(false)).then(|| (self.places.stands(), self.over));
        let name = files::names(path).next().unwrap_or(path);
        let page = Kind::Page { url: files::file_url(path), profile: Profile::Mine };
        if apart.is_some() {
            self.page_as_tab(from, page, name)
        } else {
            self.page_beside(from, page, name)
        }
        if let Some((was, over)) = stay {
            self.stay_in_tab(was, over);
            if let Some((id, pane, full)) = refocus
                && let Some(tab) = self.places.tab_mut(id)
            {
                // Finding a new page can temporarily fill the tab with that page.
                tab.full = full;
                tab.at = pane;
            }
            return false;
        }
        true
    }

    /// The place among these where this page is open. `from` is where its address was read.
    fn page_among(&self, from: ThingId, page: &Kind, all: impl IntoIterator<Item = View>) -> Option<View> {
        let end = |url: &str| {
            let path = url.split_once("://").and_then(|it| it.1.split_once('/')).map_or("", |it| it.1);
            words::door(url).map_or_else(|| url.trim_end_matches('/').to_owned(), |port| format!("{port}/{path}"))
        };
        let Kind::Page { url, profile } = page else { return None };
        let (address, file) = (end(url), page.file().is_some());
        all.into_iter().find(|v| {
            let Some(t) = v.thing().and_then(|id| self.thing(id)) else { return false };
            // A URL can show a different account. A file belongs to one computer.
            matches!(&t.kind, Kind::Page { url, profile: p } if p == profile && (!file || self.host_of(t.id.0) == self.lies_on(from)) && end(url) == address)
        })
    }

    /// A guest may open a shared copy, never a path from a message. A lost source has no fallback computer.
    fn allows_page(&self, from: ThingId, page: &Kind) -> bool {
        page.file().is_none() || self.host_of(from.0).is_some_and(|h| !self.hosts[h].room())
    }

    /// Goes to this page in the side of the session `from`, and makes it there when that has none. One that stands in the
    /// row on top or beside another session is another one.
    pub fn page_beside(&mut self, from: ThingId, page: Kind, name: &str) {
        if self.apart.is_some() {
            return self.page_as_tab(from, page, name);
        }
        if !self.allows_page(from, &page) {
            return;
        }
        let talk = self.talk_in(View::Thing(from)).or_else(|| self.carrier(from));
        let open = self.places.tab_of(View::Thing(from)).map_or(vec![], |tab| match talk {
            Some(talk) => self.side_of(tab, View::Thing(talk)).iter().flat_map(|it| tab.tools(*it)).copied().collect(),
            None => tab.views(),
        });
        // Its session is open nowhere yet, or in another window.
        let all = open.into_iter().chain(talk.into_iter().flat_map(|it| self.tools_of(it)).map(View::Thing));
        let all: Vec<_> = all.collect();
        // One that its agent worked in and that closed when that was over comes back as it was, also with the agent's sign-ins.
        let left = || {
            let Kind::Page { url, .. } = &page else { return None };
            let its = Kind::Page { url: url.clone(), profile: Profile::Agents };
            self.page_among(from, &its, self.places.left_by_itself(View::Thing(talk?)))
        };
        match self.page_among(from, &page, all).or_else(left) {
            Some(open) => self.go(open),
            None => drop(self.start_beside(from, page, name)),
        }
    }

    /// The same as a tab in the row on top, because the person asked for that.
    pub fn page_as_tab(&mut self, from: ThingId, page: Kind, name: &str) {
        if !self.allows_page(from, &page) {
            return;
        }
        let alone = self
            .places
            .tabs
            .iter()
            .map(crate::Tab::parent)
            .filter(|v| v.thing().is_some_and(|it| self.carrier(it).is_none()));
        let inbox = self.front() == View::Control;
        if let Some(open) = self.page_among(from, &page, alone.collect::<Vec<_>>()) {
            self.go(open);
            return self.leads_back(inbox);
        }
        let new = self.new_tab(if page.file().is_some() { crate::Strip::Agent } else { crate::Strip::Browser });
        self.start_from(from, new, page, name);
        self.places.stands_beside(View::Thing(new), View::Thing(from));
        self.leads_back(inbox);
    }

    /// What one opened from the Inbox leads back there when it closes.
    fn leads_back(&mut self, inbox: bool) {
        if let Some(tab) = self.places.here().map(|it| it.id).filter(|_| inbox) {
            self.places.of_control(tab);
        }
    }
}
