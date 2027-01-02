//! Computers and links that exist only in memory, as `nova-host` and `nova_link::connect` behave, and an app around the
//! desk that writes what it is told to. All chance comes from one number.
#![allow(dead_code, clippy::unwrap_used)]

use base64::Engine as _;
use nova_desk::*;
use nova_model::{Row as Fact, carry, files::Files, wrote, *};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use uuid::Uuid;

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn to(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    /// One time in `n`.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.to(n) == 0
    }
    pub fn of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        (!all.is_empty()).then(|| all[self.to(all.len())].clone())
    }
}

/// What a host keeps in its file.
#[derive(Clone, Default)]
pub struct File {
    pub rev: Rev,
    pub rows: BTreeMap<Uuid, (Rev, Fact)>,
    pub items: BTreeMap<ThingId, Vec<Item>>,
    /// Every start on this file, and the last number it gave.
    starts: HashMap<StartId, Option<Rev>>,
    acts: HashMap<ActId, Outcome>,
    first_saves: HashMap<(ThingId, DraftId), ActId>,
    keep_draft: BTreeSet<ItemId>,
    first_rev: HashMap<ItemId, Rev>,
}

pub struct Engine {
    pub me: Host,
    pub start: StartId,
    pub file: File,
    /// How many bytes of the words that stream are in the file.
    saved: HashMap<ItemId, usize>,
    backup: Option<File>,
    ids: u128,
    pub now: Ms,
    lines: BTreeMap<usize, Line>,
    lined: usize,
    /// Answers with more items than this come in parts.
    pub part: usize,
    /// It never gives more items than this at once, so that threads have holes and older pages without being long.
    pub page: usize,
    /// It has no answer for who asks for older items.
    pub refuses: bool,
    /// How often it left out what lies between what a window had and the newest page.
    pub holes: usize,
    /// Every message it took, also in a file that was put away since.
    pub taken: Vec<ItemId>,
    pub agents: Vec<AgentInfo>,
    /// How each message was to go.
    pub hows: Vec<How>,
    pub chosen: Vec<Vec<nova_model::rooms::Chosen>>,
    /// Its agent has the message, so it only says later whether that comes back.
    pub slow_back: bool,
    pub paces: Vec<nova_model::health::Pace>,
    /// The newest first.
    pub made: Vec<Piece>,
    /// How often sessions were given what it remembers. None: it is from before one could ask for that.
    pub times: Option<Given>,
    /// What was done to what is remembered, the newest first. Nothing: it is of before that.
    pub moments: Option<Vec<Moment>>,
    pub asked_moments: Vec<AskMoments>,
    pub spent: Vec<nova_model::health::Spending>,
    pub logged: nova_model::health::Logged,
    pub takes: Vec<nova_model::health::Takes>,
    /// What agents said to each other. None: this computer is of a time before that.
    pub hops: Option<Vec<nova_model::Hop>>,
    pub asked_hops: usize,
    pub asked_names: usize,
    /// Where the work of a helper can go on, how often somebody asked that, and what a person had begin.
    pub places: Vec<nova_model::Place>,
    pub asked_places: usize,
    pub starts: Vec<(ThingId, Option<HostId>)>,
    /// Which one goes on elsewhere, as which one, and where. No computer: it stays after all.
    pub left: Vec<(ThingId, ThingId, Option<HostId>)>,
    /// Nobody gets a fork here.
    pub no_fork: bool,
    /// What lies in its Inbox, and what was done with it.
    pub came: Vec<brain::Talk>,
    /// The keys of the sources of its Inbox.
    pub feeds: Vec<String>,
    pub came_did: Vec<brain::AskBrain>,
    /// What was said in each talk, and where each is on the web.
    pub came_said: Vec<brain::Entry>,
    pub came_place: Option<String>,
    pub came_files: Vec<brain::Attached>,
    /// What the sites of its sources are called.
    pub sites: Vec<(String, String)>,
    /// Each act that had a key, with how it was asked and the number it got.
    pub came_how: Vec<(brain::How, i64)>,
    /// The letters that the person writes there. None: it is from before that.
    pub wrote: Option<Vec<wrote::Wrote>>,
    pub wrote_did: Vec<wrote::DoLetter>,
    /// Why the mailbox does not take the next one.
    pub wrote_wrong: String,
    /// That mailbox does not answer, so nobody says whom a letter names.
    pub mute: bool,
    /// Nobody gets to this computer now.
    pub off: bool,
    /// Whom one finds there by a few letters.
    pub known: Vec<String>,
    /// It is from before one kept what another one has.
    pub came_old: bool,
    /// It still works out who wrote last in what is from before.
    pub came_sorting: bool,
    /// It is from before one could ask for the older things that were made.
    pub made_old: bool,
    /// The computer that the person is at, as it says. Nothing: it does not know that question.
    pub came_tells: Option<HostId>,
    /// What its agents did, and what was taken back of it.
    pub came_moved: Vec<brain::Moved>,
    pub came_back: Vec<(i64, i64)>,
    /// The files of every project.
    pub names: Vec<String>,
    pub slashes: Vec<Slash>,
    /// Its program says them only once somebody has typed the sign.
    pub waits_for_slash: bool,
    pub skills: Vec<Skill>,
    /// Nothing gets lost, late or doubled any more.
    pub calm: bool,
    pub reject_drafts: bool,
    /// Nothing is ever deleted there.
    pub keeps: bool,
    /// It lets the window into a room and has no main agent for it.
    pub room: bool,
    /// It is from before one computer heard of another what is known about the person, and before one changed what waits.
    pub old: bool,
    /// Files that were given to its talks from elsewhere, as far as they are there.
    pub given: HashMap<Uuid, Vec<u8>>,
    /// Its disk is, so it takes no file.
    pub full: bool,
    /// Each press for a whole batch, as it came.
    pub batched: Vec<Act>,
    /// It says no to them.
    pub no_batch: bool,
    /// What each part answers when it is asked how it stands. One that is not here says nothing at all.
    pub parts: HashMap<health::Part, Result<health::Health, No>>,
    /// An `old` one tells nobody else of them.
    pub plugins: Vec<servers::Plugin>,
    pub asked_plugins: usize,
    /// What another computer of the person has, as this one says it. What was asked of it, and why some of it did not come.
    pub carries: Result<Vec<carry::Coming>, No>,
    pub carry_asked: Vec<carry::AskCarry>,
    pub carry_fails: Vec<(String, String)>,
    /// The other computer went away before these.
    pub carry_waits: Vec<String>,
    /// What another computer put in the place of something here, and what stands in two skills.
    pub carry_swaps: Vec<carry::Swapped>,
    pub carry_words: Vec<carry::Words>,
    /// Why nothing goes back now.
    pub carry_stuck: Option<String>,
    /// And nothing of it is kept any more.
    pub carry_gone: bool,
    /// Skills that the person changed since they came.
    pub skills_changed: Vec<String>,
    /// Where one is signed in there, and out of what. None: it is from before one could ask for that.
    pub signed: Option<Signed>,
    /// How often somebody told it what one signs out of.
    pub outs_heard: usize,
    /// What it names by itself as soon as it hears that one signs out of everything there.
    pub names_all: Vec<SignOut>,
}

/// One window's connection, as the host sees it, with what is on its way.
#[derive(Default)]
struct Line {
    watches: bool,
    open: BTreeSet<ThingId>,
    up: VecDeque<Up>,
    down: VecDeque<Down>,
}

pub fn words(body: &mut Body) -> Option<&mut String> {
    match body {
        Body::Words { text, done: false } | Body::Thought { text, took: None } => Some(text),
        _ => None,
    }
}

impl File {
    /// The newest item of each thread that has these words.
    fn find(&self, text: &str, count: u32) -> Vec<Found> {
        let said = |i: &&Item| match &i.body {
            Body::Said(Said { text: t, .. }) | Body::Words { text: t, .. } => {
                t.to_lowercase().contains(&text.to_lowercase())
            }
            _ => false,
        };
        let one = |(thing, items): (&ThingId, &Vec<Item>)| {
            let item = items.iter().rev().find(said)?;
            let around =
                if let Body::Said(Said { text, .. }) | Body::Words { text, .. } = &item.body { text } else { "" };
            Some(Found { thing: *thing, item: Some(item.id), around: around.into() })
        };
        self.items.iter().filter_map(one).take(count as usize).collect()
    }
}

impl Engine {
    pub fn new(name: &str, seed: u64) -> Self {
        let mut it = Self {
            me: Host {
                id: HostId(Uuid::nil()),
                name: name.into(),
                system: "windows".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            },
            start: StartId(Uuid::nil()),
            file: File { rev: 1, ..File::default() },
            saved: HashMap::new(),
            backup: None,
            ids: u128::from(seed) << 64,
            now: 1_000_000,
            lines: BTreeMap::new(),
            lined: 0,
            part: 1000,
            holes: 0,
            page: 1000,
            refuses: false,
            taken: vec![],
            agents: vec![],
            hows: vec![],
            chosen: vec![],
            slow_back: false,
            names: vec![],
            slashes: vec![],
            waits_for_slash: false,
            skills: vec![],
            calm: false,
            reject_drafts: false,
            keeps: false,
            room: false,
            old: false,
            parts: HashMap::new(),
            plugins: vec![],
            asked_plugins: 0,
            carries: Ok(vec![]),
            carry_asked: vec![],
            carry_fails: vec![],
            carry_waits: vec![],
            carry_swaps: vec![],
            carry_words: vec![],
            carry_stuck: None,
            carry_gone: false,
            skills_changed: vec![],
            signed: None,
            outs_heard: 0,
            names_all: vec![],
            given: HashMap::new(),
            full: false,
            batched: vec![],
            no_batch: false,
            paces: vec![],
            made: vec![],
            times: Some(Given::default()),
            moments: Some(vec![]),
            asked_moments: vec![],
            spent: vec![],
            logged: nova_model::health::Logged { read: 100, ..Default::default() },
            takes: vec![],
            hops: Some(vec![]),
            asked_hops: 0,
            asked_names: 0,
            places: vec![],
            asked_places: 0,
            starts: vec![],
            left: vec![],
            no_fork: false,
            came: vec![],
            came_did: vec![],
            came_said: vec![],
            came_place: None,
            came_files: vec![],
            sites: vec![],
            came_how: vec![],
            wrote: None,
            wrote_did: vec![],
            wrote_wrong: String::new(),
            mute: false,
            off: false,
            known: vec![],
            came_old: false,
            came_sorting: false,
            made_old: false,
            came_tells: None,
            came_moved: vec![],
            came_back: vec![],
            feeds: vec![],
        };
        it.me.id = HostId(it.id());
        it.begin();
        it
    }

    fn begin(&mut self) {
        self.start = StartId(self.id());
        let rev = self.file.rev;
        self.file.starts.values_mut().for_each(|last| *last = last.or(Some(rev)));
        self.file.starts.insert(self.start, None);
    }

    /// 0 when it is not from this file's past.
    fn from(&self, since: Option<Since>) -> Rev {
        let there =
            |s: &Since| self.file.starts.get(&s.start).is_some_and(|last| s.rev <= last.unwrap_or(self.file.rev));
        since.filter(there).map_or(0, |s| s.rev)
    }

    pub fn id(&mut self) -> Uuid {
        self.ids += 1;
        Uuid::from_u128(self.ids)
    }

    pub fn things(&self) -> Vec<Thing> {
        let thing = |(_, r): &(Rev, Fact)| if let Fact::Thing(t) = r { Some(t.clone()) } else { None };
        self.file.rows.values().filter_map(thing).filter(|t| t.id.0 != self.me.id.0).collect()
    }

    /// The main agent, which a real host makes at its first start. It is not one of the `things`.
    pub fn make_nova(&mut self) -> ThingId {
        self.thread_as(ThingId(self.me.id.0), WorkspaceId(self.me.id.0), "Nova");
        ThingId(self.me.id.0)
    }

    pub fn spaces(&self) -> Vec<WorkspaceId> {
        let space = |(_, r): &(Rev, Fact)| if let Fact::Workspace(s) = r { Some(s.id) } else { None };
        self.file.rows.values().filter_map(space).collect()
    }

    /// What it knows about the person, and not only about one project.
    pub fn knows(&self) -> BTreeMap<MemoryId, String> {
        let about = |(_, r): &(Rev, Fact)| match r {
            Fact::Memory(it) if it.folder.is_none() && !it.gone() => Some((it.id, it.text.clone())),
            _ => None,
        };
        self.file.rows.values().filter_map(about).collect()
    }

    /// What is about everything stays without its words, so that no other computer brings it back.
    pub fn forget(&mut self, id: MemoryId, at: Ms) {
        let row = match self.file.rows.get(&id.0) {
            Some((_, Fact::Memory(it))) if it.folder.is_none() => Fact::Memory(it.forgotten(at)),
            _ => Fact::Gone(Gone::Memory(id)),
        };
        self.write(vec![row], vec![]);
    }

    /// Writes rows and items in one go and tells every window that listens.
    pub fn write(&mut self, mut rows: Vec<Fact>, mut items: Vec<Item>) {
        self.file.rev += 1;
        let rev = self.file.rev;
        for row in &mut rows {
            match row {
                Fact::Workspace(it) => it.rev = rev,
                Fact::Thing(it) => {
                    // As the store of the real one.
                    let before = match self.file.rows.get(&it.id.0) {
                        Some((_, Fact::Thing(before))) => Some(before),
                        _ => None,
                    };
                    it.was_settled(before, self.now);
                    it.rev = rev;
                }
                Fact::Decision(it) => it.rev = rev,
                Fact::Memory(it) => it.rev = rev,
                Fact::Rule(it) => it.rev = rev,
                Fact::Room(it) => it.rev = rev,
                Fact::Routine(it) => it.rev = rev,
                Fact::Errand(it) => it.rev = rev,
                Fact::Server(it) => it.rev = rev,
                Fact::Plan(it) => it.rev = rev,
                Fact::Draft(it) => it.rev = rev,
                Fact::Batch(it) => it.rev = rev,
                Fact::Unknown(odd) => odd["routine"]["rev"] = rev.into(),
                Fact::Gone(_) => {}
            }
            let id = row.id().unwrap();
            self.file.rows.insert(id, (rev, row.clone()));
            if let Fact::Gone(Gone::Thing(id)) = row
                && let Some(items) = self.file.items.remove(id)
            {
                for item in items {
                    self.file.first_rev.remove(&item.id);
                    self.file.keep_draft.remove(&item.id);
                }
            }
        }
        for item in &mut items {
            item.rev = rev;
            let all = self.file.items.entry(item.thing).or_default();
            if item.n == 0 {
                item.n = all.len() as u64 + 1;
                all.push(item.clone());
            } else {
                let old = &mut all[item.n as usize - 1];
                if matches!(&old.body, Body::Said(s) if s.by == Who::Me) {
                    self.file.first_rev.entry(old.id).or_insert(old.rev);
                }
                *old = item.clone();
            }
            if let Some(text) = words(&mut item.body.clone()) {
                self.saved.insert(item.id, text.len());
            }
        }
        for line in self.lines.values_mut() {
            for thing in items.iter().map(|i| i.thing).collect::<BTreeSet<_>>() {
                if line.open.contains(&thing) {
                    let items = items.iter().filter(|i| i.thing == thing).cloned().collect();
                    line.down.push_back(Down::Items { thing, rev, items, older: None, anew: false });
                }
            }
            if line.watches && !rows.is_empty() {
                line.down.push_back(Down::Rows { rev, rows: rows.clone(), anew: false });
            }
        }
    }

    /// Everybody who watches hears where one is signed in there.
    pub fn says_signed(&mut self) {
        let Some(it) = &self.signed else { return };
        self.lines.values_mut().filter(|it| it.watches).for_each(|line| line.down.push_back(Down::Signed(it.clone())));
    }

    pub fn space(&mut self, name: &str) -> WorkspaceId {
        let id = WorkspaceId(self.id());
        let (name, made) = (name.into(), self.now);
        self.write(
            vec![Fact::Workspace(Workspace {
                id,
                rev: 0,
                name,
                folder: None,
                closed: false,
                made,
                skills_off: vec![],
            })],
            vec![],
        );
        id
    }

    pub fn thread(&mut self, workspace: WorkspaceId, name: &str) -> ThingId {
        let id = ThingId(self.id());
        self.thread_as(id, workspace, name);
        id
    }

    fn thread_as(&mut self, id: ThingId, workspace: WorkspaceId, name: &str) {
        self.put(Thing::new(id, workspace, Kind::Thread { pick: None }, name.into(), self.now));
    }

    pub fn put(&mut self, mut thing: Thing) {
        thing.times.later = thing.times.later.filter(|_| thing.mark == Mark::Asks);
        self.write(vec![Fact::Thing(thing)], vec![]);
    }

    pub fn change(&mut self, id: ThingId, change: impl FnOnce(&mut Thing)) {
        if let Some((_, Fact::Thing(thing))) = self.file.rows.get(&id.0) {
            let (mut thing, was) = (thing.clone(), thing.mark.clone());
            change(&mut thing);
            // As an engine writes it down when a question comes.
            if thing.mark == Mark::Asks && was != Mark::Asks {
                thing.moment = thing.moment.max(Some(self.now));
            }
            self.put(thing);
        }
    }

    pub fn item(&mut self, thing: ThingId, run: Option<RunId>, body: Body) -> Item {
        Item { id: ItemId(self.id()), thing, n: 0, rev: 0, at: self.now, run, stands: None, body }
    }

    pub fn add(&mut self, thing: ThingId, body: Body) -> ItemId {
        // As `rooms::there` for a guest: the engine says what is open, wherever it stands in the talk.
        let room = self.file.rows.get(&RoomId::of(thing).0).map(|it| it.1.clone());
        let row = match (room, &body) {
            (Some(Fact::Room(mut room)), Body::Shared(it)) if room.me.is_some() => {
                room.agents.get_or_insert_default();
                room.open.push(it.clone());
                vec![Fact::Room(room)]
            }
            _ => vec![],
        };
        let item = self.item(thing, None, body);
        let id = item.id;
        self.write(row, vec![item]);
        id
    }

    /// More words, that are not in the file yet.
    pub fn grow(&mut self, thing: ThingId, n: u64, more: &str) {
        let item = &mut self.file.items.get_mut(&thing).unwrap()[n as usize - 1];
        let id = item.id;
        let Some(text) = words(&mut item.body) else { return };
        let at = text.len() as u64;
        text.push_str(more);
        for line in self.lines.values_mut().filter(|l| l.open.contains(&thing)) {
            line.down.push_back(Down::Grow { thing, item: id, at, text: more.into() });
        }
    }

    /// Once a second the host writes what streamed. Nobody is told.
    pub fn save(&mut self) {
        self.file.rev += 1;
        for item in self.file.items.values_mut().flatten() {
            if let Some(text) = words(&mut item.body)
                && self.saved.get(&item.id) != Some(&text.len())
            {
                self.saved.insert(item.id, text.len());
                item.rev = self.file.rev;
            }
        }
    }

    /// The program dies and starts again. What was not in the file is gone, and what was open is closed.
    pub fn restart(&mut self) {
        self.lines.clear();
        self.begin();
        self.file.rev += 1 << 20;
        let mut cut = vec![];
        for item in self.file.items.values_mut().flatten() {
            let saved = self.saved.get(&item.id).copied().unwrap_or(0);
            if let Some(text) = words(&mut item.body) {
                text.truncate(saved);
                let mut item = item.clone();
                match &mut item.body {
                    Body::Words { done, .. } => *done = true,
                    Body::Thought { took, .. } => *took = Some(1),
                    _ => {}
                }
                cut.push(item);
            }
        }
        self.write(vec![], cut);
    }

    pub fn back_up(&mut self) {
        self.save();
        self.backup = Some(self.file.clone());
    }

    /// The old copy of the file is put back.
    pub fn go_back(&mut self) {
        if let Some(file) = self.backup.clone() {
            self.file = file;
            self.saved.clear();
            let lengths =
                self.file.items.values_mut().flatten().filter_map(|i| Some((i.id, words(&mut i.body)?.len())));
            self.saved = lengths.collect();
            self.restart();
        }
    }

    /// The folder was emptied: another host at the end of the same road.
    pub fn begin_new(&mut self) {
        let nova = self.file.rows.contains_key(&self.me.id.0);
        self.file = File { rev: 1, ..File::default() };
        self.backup = None;
        self.me.id = HostId(self.id());
        if nova {
            self.make_nova();
        }
        self.restart();
    }

    // Its side of a link.

    fn dial(&mut self) -> usize {
        self.lined += 1;
        let mut line = Line::default();
        let nova = ThingId(if self.room { Uuid::nil() } else { self.me.id.0 });
        line.down.push_back(Down::Welcome { protocol: PROTOCOL, host: self.me.clone(), start: self.start, nova });
        line.down.push_back(Down::Clock(self.now));
        self.lines.insert(self.lined, line);
        self.lined
    }

    /// Hears all that is on its way to it. Nobody hears what it says to that.
    pub fn hears_all(&mut self) {
        let mut rng = Rng(1);
        for at in self.lines.keys().copied().collect::<Vec<_>>() {
            while self.hear(at, &mut rng) {}
        }
    }

    /// Reads the next thing a window said, if there is one.
    fn hear(&mut self, at: usize, rng: &mut Rng) -> bool {
        let Some(line) = self.lines.get_mut(&at) else { return false };
        let Some(up) = line.up.pop_front() else { return false };
        let since = match &up {
            Up::Watch { since } | Up::Open { since, .. } => self.from(*since),
            _ => 0,
        };
        let Some(line) = self.lines.get_mut(&at) else { return false };
        let mut anew = since == 0;
        match up {
            Up::Watch { .. } => {
                line.watches = true;
                let mut rows: Vec<_> = self.file.rows.values().filter(|(rev, _)| *rev > since).cloned().collect();
                rows.retain(|(_, r)| since > 0 || !matches!(r, Fact::Gone(_)));
                rows.sort_by_key(|(rev, _)| *rev);
                let all = self.file.rev;
                let mut parts: Vec<_> = rows.chunks(self.part).map(|p| (since, p.to_vec())).collect();
                match parts.last_mut() {
                    Some(last) => last.0 = all,
                    None => parts.push((all, vec![])),
                }
                for (rev, rows) in parts {
                    line.down.push_back(Down::Rows { rev, rows: rows.into_iter().map(|(_, r)| r).collect(), anew });
                    anew = false;
                }
                line.down.extend(self.signed.clone().map(Down::Signed));
            }
            Up::Open { thing, since: asked, last } => {
                let all = self.file.items.get(&thing).map_or(&[][..], |i| &i[..]);
                let mut from = all.len().saturating_sub(self.page.min(last as usize)) as u64;
                // As `Store::open_from` does it.
                let tail = asked.and_then(|it| it.tail).filter(|_| since > 0);
                let page = |tail: &Tail| self.page.min(tail.last as usize) as u64;
                let tail = tail.filter(|it| (all.len() as u64).saturating_sub(it.n) > 2 * page(it));
                from = tail.map_or(from, |it| from.min(all.len() as u64 - page(&it)));
                self.holes += usize::from(tail.is_some());
                let until = tail.map_or(u64::MAX, |it| it.n);
                let asks = |i: &Item| matches!(&i.body, Body::Ask(ask) if ask.state == AskState::Open);
                let wants = |i: &&Item| {
                    i.n > from
                        || since > 0 && i.rev > since && i.n <= until
                        || words(&mut i.body.clone()).is_some()
                        || asks(i)
                };
                let mut items: Vec<Item> = all.iter().filter(wants).cloned().collect();
                let older = Some(items.first().is_some_and(|i| i.n > 1));
                loop {
                    let rest = items.split_off(self.part.min(items.len()));
                    let rev = if rest.is_empty() { self.file.rev } else { since };
                    line.down.push_back(Down::Items { thing, rev, items, older, anew });
                    anew = false;
                    items = rest;
                    if items.is_empty() {
                        break;
                    }
                }
                line.open.insert(thing);
            }
            Up::Close { thing } => drop(line.open.remove(&thing)),
            Up::Do(it) => {
                let outcome = self.act(it.clone());
                if let Some(line) = self.lines.get_mut(&at) {
                    line.down.push_back(Down::Done { id: it.id, outcome });
                }
            }
            Up::Get { id, get } => {
                let mut stirs = None;
                if let Get::Check(part) = &get {
                    if let Some(got) = self.parts.get(part).cloned() {
                        line.down.push_back(Down::Got { id, got: got.map(Got::Checked) });
                    }
                    return true;
                }
                if get == Get::Server(servers::AskServer::Plugins) {
                    self.asked_plugins += 1;
                    let words = "Open Nova on the computer with this service.".into();
                    let no = No { code: NoCode::Forbidden, words };
                    let got = if self.old { Err(no) } else { Ok(Got::Plugins(self.plugins.clone())) };
                    line.down.push_back(Down::Got { id, got });
                    return true;
                }
                if let Get::Carry(ask) = &get {
                    // What a window asks by itself when it begins.
                    if *ask != carry::AskCarry::Swaps {
                        self.carry_asked.push(ask.clone());
                    }
                    let came = |it: &carry::Ticked| {
                        let why = self.carry_fails.iter().find(|no| no.0 == it.key).map(|no| no.1.clone());
                        let has_id = matches!(it.kind, carry::Carries::Plugin | carry::Carries::Service);
                        let waits = self.carry_waits.contains(&it.key);
                        let why = why.or(waits.then(|| "The other computer is offline.".into()));
                        let id = (has_id && why.is_none()).then(Uuid::now_v7);
                        let over = it.over.as_ref().filter(|it| it.stays != carry::Stays::Both);
                        let swap = over.filter(|_| why.is_none()).map(|it| Uuid::new_v5(&it.here, b"swap"));
                        carry::Arrived { kind: it.kind, key: it.key.clone(), id, why, waits, swap }
                    };
                    let got = match ask {
                        carry::AskCarry::Has(_) => Ok(carry::GotCarry::Has),
                        carry::AskCarry::From { .. } => self.carries.clone().map(carry::GotCarry::There),
                        carry::AskCarry::Bring { all, .. } => Ok(carry::GotCarry::Came(all.iter().map(came).collect())),
                        carry::AskCarry::Swaps => Ok(carry::GotCarry::Swaps(self.carry_swaps.clone())),
                        carry::AskCarry::Set(_) => Ok(carry::GotCarry::Has),
                        carry::AskCarry::Undo { here, there, .. } => {
                            let one = |id: &Uuid| {
                                let away = self.carry_waits.iter().any(|_| there.contains(id));
                                let why = away.then(|| "The other computer is away.".into());
                                let why = why.or(self.carry_stuck.clone());
                                carry::Undone { id: *id, why, waits: away, gone: self.carry_gone }
                            };
                            Ok(carry::GotCarry::Undone(here.iter().chain(there).map(one).collect()))
                        }
                        carry::AskCarry::Words { .. } => Ok(carry::GotCarry::Words(self.carry_words.clone())),
                    };
                    line.down.push_back(Down::Got { id, got: got.map(Got::Carry) });
                    return true;
                }
                if let Get::Bring { name, .. } = &get
                    && self.full
                {
                    let words = format!("The file {name} didn't arrive: No space left on device");
                    line.down.push_back(Down::Got { id, got: Err(No { code: NoCode::Failed, words }) });
                    return true;
                }
                if let Get::Bring { id: file, at, piece, .. } = &get {
                    let there = self.given.entry(*file).or_default();
                    assert!(*at <= there.len() as u64, "a piece is missing");
                    there.truncate(*at as usize);
                    there.extend(base64::prelude::BASE64_STANDARD.decode(piece).unwrap());
                }
                self.asked_names += usize::from(matches!(get, Get::Names { .. }));
                self.asked_places += usize::from(matches!(get, Get::Places(_)));
                if let Get::Hops { before, .. } = &get {
                    self.asked_hops += 1;
                    let older = |it: &&nova_model::Hop| before.is_none_or(|n| it.n < n);
                    let got = self.hops.as_ref().map(|all| {
                        let mut hops: Vec<_> = all.iter().filter(older).cloned().collect();
                        let first = hops.len().saturating_sub(200);
                        hops.drain(..first);
                        hops.reverse();
                        Got::Hops { hops, older: first > 0 }
                    });
                    let got = got.ok_or(No { code: NoCode::Invalid, words: "Update Nova on this computer.".into() });
                    line.down.push_back(Down::Got { id, got });
                    return true;
                }
                if self.refuses && matches!(get, Get::Older { count: 1.., .. }) {
                    let no = No { code: NoCode::Failed, words: "The disk did not answer.".into() };
                    line.down.push_back(Down::Got { id, got: Err(no) });
                    return true;
                }
                let got = match get {
                    Get::Sessions => Got::Sessions(Default::default()),
                    Get::SessionsThere => Got::SessionsThere(false),
                    Get::Bring { name, last, .. } => Got::Brought(last.then(|| format!("/there/{name}"))),
                    Get::Older { thing, before, count, light } => {
                        let all = self.file.items.get(&thing).map_or(&[][..], |i| &i[..]);
                        let mut items: Vec<Item> = all
                            .iter()
                            .rev()
                            .filter(|i| i.n < before)
                            .take(self.page.min(count as usize))
                            .cloned()
                            .collect();
                        if light {
                            items.iter_mut().for_each(Item::cut);
                        }
                        Got::Older { older: items.last().is_some_and(|i| i.n > 1), items }
                    }
                    Get::Agents => Got::Agents(self.agents.clone()),
                    Get::Find { text, count } => Got::Find(self.file.find(&text, count)),
                    Get::Places(_) | Get::Elsewhere(_) => Got::Places(self.places.clone()),
                    Get::Names { .. } => Got::Names(Files::of("/shop".into(), self.names.clone())),
                    Get::Slashes { typed, .. } => {
                        Got::Slashes(if typed || !self.waits_for_slash { self.slashes.clone() } else { vec![] })
                    }
                    Get::Skills(_) if !self.skills.is_empty() => Got::Skills(self.skills.clone()),
                    Get::Skills(_) => Got::Skills(vec![]),
                    Get::SkillWays(_) => Got::SkillWays(SkillWays::default()),
                    Get::OwnSkills(_) => Got::OwnSkills(OwnSkills::default()),
                    Get::SkillLinks { .. } => Got::SkillLinks(vec![]),
                    Get::Plans => Got::Plans(vec![]),
                    Get::Paces => Got::Paces(self.paces.clone()),
                    Get::Running => Got::Running(vec![]),
                    Get::Spent { .. } => Got::Spent(self.spent.clone()),
                    Get::Logged { .. } => Got::Logged(self.logged.clone()),
                    Get::Holds => Got::Holds(vec![]),
                    Get::Takes { .. } => Got::Takes(self.takes.clone()),
                    Get::Held => Got::Held(Default::default()),
                    Get::Prints { .. } => Got::Prints { text: String::new(), had: 0, over: true },
                    Get::Library => Got::Library(self.made.iter().take(LIBRARY).cloned().collect()),
                    Get::Given => match &self.times {
                        Some(all) => Got::Given(all.clone()),
                        None => {
                            let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                            line.down.push_back(Down::Got { id, got: Err(no) });
                            return true;
                        }
                    },
                    Get::Moments(it) => {
                        self.asked_moments.push(it.clone());
                        match &self.moments {
                            Some(all) => {
                                // As on Windows, where the engine writes a folder in its own way.
                                let key =
                                    |it: &Option<String>| it.as_ref().map(|it| it.replace('/', "\\").to_lowercase());
                                let all = all.iter().filter(|one| key(&one.folder) == key(&it.folder));
                                let all = all.filter(|one| it.before.is_none_or(|last| (one.at, one.id) < last));
                                Got::Moments(all.take(it.count as usize).cloned().collect())
                            }
                            None => {
                                let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                                line.down.push_back(Down::Got { id, got: Err(no) });
                                return true;
                            }
                        }
                    }
                    Get::LibraryAfter(..) if self.made_old => {
                        let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                        line.down.push_back(Down::Got { id, got: Err(no) });
                        return true;
                    }
                    Get::LibraryAfter(at, _) => {
                        let rest = self.made.iter().skip_while(|it| it.at >= at);
                        Got::Library(rest.take(LIBRARY).cloned().collect())
                    }
                    Get::Made(_) | Get::MadeSince(_) => Got::Library(vec![]),
                    Get::Shelve { .. } => Got::Shelved(0),
                    Get::Inbox(brain::AskBrain::Look(look)) => {
                        let is = |it: &&brain::Talk| match look.which {
                            // What was sent stays there when it is cleared.
                            brain::Which::Open if look.way == Some(brain::MailWay::Sent) => it.mine,
                            brain::Which::Open => {
                                let all = !look.worth || !look.words.trim().is_empty();
                                matches!(it.stand, brain::Stand::New | brain::Stand::Seen)
                                    && (all || it.worth || it.waits)
                            }
                            brain::Which::Later => it.stand == brain::Stand::Later,
                            brain::Which::Done => it.stand == brain::Stand::Done,
                        };
                        let mut talks: Vec<_> = self.came.iter().filter(is).cloned().collect();
                        let more = talks.len() > look.count as usize;
                        talks.truncate(look.count as usize);
                        let feeds = self.feeds.iter().map(|key| brain::Feed {
                            key: key.clone(),
                            name: key.clone(),
                            kind: if key == "meetings" { brain::Kind::Meeting } else { brain::Kind::default() },
                            open: self.came.iter().filter(is).filter(|it| it.feed == *key).count() as u32,
                            site: self.sites.iter().find(|it| it.0 == *key).map(|it| it.1.clone()).unwrap_or_default(),
                            ..Default::default()
                        });
                        let feeds = feeds.collect();
                        Got::Inbox(brain::GotBrain::Stream(brain::Stream {
                            ways: !self.came_old,
                            sorting: self.came_sorting,
                            writes: self.wrote.is_some(),
                            wrote: self.wrote.clone().unwrap_or_default(),
                            now: self.now,
                            feeds,
                            open: talks.len() as u32,
                            talks,
                            more,
                            ..Default::default()
                        }))
                    }
                    Get::Inbox(brain::AskBrain::Copy { .. }) if self.came_old => {
                        let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                        line.down.push_back(Down::Got { id, got: Err(no) });
                        return true;
                    }
                    Get::Inbox(brain::AskBrain::Moved { since, back }) => {
                        let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                        let sorted = self.came_moved.iter().filter(|it| it.batch > since).cloned().collect();
                        let back = self.came_back.iter().filter(|it| it.0 > back).copied().collect();
                        let got = Got::Inbox(brain::GotBrain::Moved { sorted, back });
                        line.down.push_back(Down::Got { id, got: if self.came_old { Err(no) } else { Ok(got) } });
                        return true;
                    }
                    Get::Inbox(brain::AskBrain::Back(key)) => {
                        // What it did with this key: all of it was new before.
                        let was = self.came_how.iter().find(|it| it.0.key == Some(key)).map(|it| it.0.same.clone());
                        for it in was.iter().flatten() {
                            let is = |one: &&mut brain::Talk| one.same == it.talk;
                            self.came.iter_mut().filter(is).for_each(|it| it.stand = brain::Stand::New);
                        }
                        self.came_did.push(brain::AskBrain::Back(key));
                        Got::Inbox(brain::GotBrain::Well)
                    }
                    Get::Inbox(brain::AskBrain::Whole(_) | brain::AskBrain::Place(_)) if self.came_old => {
                        let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                        line.down.push_back(Down::Got { id, got: Err(no) });
                        return true;
                    }
                    Get::Inbox(brain::AskBrain::Tells { .. }) => {
                        let no = No { code: NoCode::Invalid, words: "Update Nova there.".into() };
                        let got = self.came_tells.map(|it| Got::Inbox(brain::GotBrain::Tells(it))).ok_or(no);
                        line.down.push_back(Down::Got { id, got });
                        return true;
                    }
                    Get::Inbox(brain::AskBrain::Copy { .. }) => {
                        let talks: Vec<_> =
                            self.came.iter().filter(|it| it.stand != brain::Stand::Done).cloned().collect();
                        let said = |it: &brain::Talk| {
                            let text = format!("All of {}", it.title);
                            (it.id, vec![brain::Entry { id: it.id, text, ..Default::default() }])
                        };
                        let said = talks.iter().map(said).collect();
                        let stream = Box::new(brain::Stream {
                            ways: true,
                            feeds: self
                                .feeds
                                .iter()
                                .map(|key| brain::Feed { key: key.clone(), name: key.clone(), ..Default::default() })
                                .collect(),
                            open: talks.len() as u32,
                            talks,
                            ..Default::default()
                        });
                        Got::Inbox(brain::GotBrain::Copy { turn: 1, stream, said })
                    }
                    Get::Inbox(brain::AskBrain::Do { how, .. })
                        if self.came_how.iter().any(|it| it.0.key == how.key && !self.came_old) =>
                    {
                        let was = self.came_how.iter().find(|it| it.0.key == how.key).map_or(0, |it| it.1);
                        Got::Inbox(brain::GotBrain::Did(was))
                    }
                    Get::Inbox(brain::AskBrain::Letter(it)) => {
                        let gone =
                            |had: &wrote::Wrote| !matches!(had.stage, wrote::Stage::Draft | wrote::Stage::Unknown);
                        let had = self.wrote.iter().flatten().find(|had| had.id == it.id());
                        if matches!(it, wrote::DoLetter::Keep { .. }) && had.is_some_and(gone) {
                            let words = "It was already sent.".into();
                            let no = Down::Got { id, got: Err(No { code: NoCode::Late, words }) };
                            line.down.push_back(no);
                            return true;
                        }
                        self.wrote_did.push(it.clone());
                        // It was written long ago, and it went: a second press on Send says so.
                        if let (wrote::DoLetter::Send { .. }, Some(had)) = (&it, had)
                            && let wrote::Stage::Sent(_) = had.stage
                        {
                            let it = Got::Inbox(brain::GotBrain::Letter(Box::new(had.clone())));
                            line.down.push_back(Down::Got { id, got: Ok(it) });
                            return true;
                        }
                        if let wrote::DoLetter::Send { says, .. } = &it
                            && let Some(who) = says.to.iter().find(|it| !it.contains('@'))
                        {
                            let no = No { code: NoCode::Invalid, words: format!("{who} isn't an email address.") };
                            line.down.push_back(Down::Got { id, got: Err(no) });
                            return true;
                        }
                        let all = self.wrote.get_or_insert_default();
                        Got::Inbox(writes_letter(&mut self.now, all, &self.came, &self.given, it, self.mute))
                    }
                    Get::Inbox(brain::AskBrain::Names(words)) => {
                        let fits = |it: &&String| it.to_lowercase().contains(&words.to_lowercase());
                        Got::Inbox(brain::GotBrain::Names(self.known.iter().filter(fits).cloned().collect()))
                    }
                    Get::Inbox(mut it) => {
                        if let brain::AskBrain::Do { how, talks, .. } = &mut it {
                            let how = std::mem::take(how);
                            let mut knew: Vec<_> = talks.iter().copied().zip(how.at.iter().copied()).collect();
                            for it in &how.same {
                                let is = |one: &&brain::Talk| {
                                    one.same == it.talk && (one.feed == it.source || one.feed.starts_with("mail:"))
                                };
                                if let Some(one) = self.came.iter().find(is) {
                                    talks.push(one.id);
                                    knew.push((one.id, it.at));
                                }
                            }
                            // Something came since, which the person has not seen.
                            let new = |id: &i64| {
                                let at = self.came.iter().find(|it| it.id == *id).map(|it| it.at);
                                knew.iter().any(|it| it.0 == *id && at.is_some_and(|at| at > it.1))
                            };
                            talks.retain(|it| !new(it));
                            self.came_how.push((how, self.came_did.len() as i64 + 1));
                        }
                        self.came_did.push(it.clone());
                        if let brain::AskBrain::Do { talks, does, .. } = &it {
                            let stand = match does {
                                brain::DoTalk::Done => brain::Stand::Done,
                                brain::DoTalk::Later(_) => brain::Stand::Later,
                                brain::DoTalk::New => brain::Stand::New,
                                _ => brain::Stand::Seen,
                            };
                            // What the person sent is never news to them.
                            for it in self.came.iter_mut().filter(|it| talks.contains(&it.id)) {
                                let new = it.mine && stand == brain::Stand::New;
                                it.stand = if new { brain::Stand::Seen } else { stand };
                            }
                            let all: Vec<_> = self.came.iter().filter(|it| it.waits).cloned().collect();
                            stirs = Some(Down::Waits(all));
                        }
                        if let brain::AskBrain::Worth { talk, worth, .. } = it {
                            for it in self.came.iter_mut().filter(|it| it.id == talk) {
                                (it.worth, it.waits) = (worth, it.waits && worth);
                            }
                        }
                        Got::Inbox(match it {
                            brain::AskBrain::Do { .. } => brain::GotBrain::Did(self.came_did.len() as i64),
                            brain::AskBrain::Talk(id) | brain::AskBrain::Whole(id) => {
                                brain::GotBrain::Talk { id, entries: self.came_said.clone(), facts: vec![] }
                            }
                            brain::AskBrain::Place(_) => brain::GotBrain::Place(self.came_place.clone()),
                            brain::AskBrain::Files(letter) => {
                                brain::GotBrain::Files { letter, files: self.came_files.clone() }
                            }
                            brain::AskBrain::CardFiles(_) => {
                                brain::GotBrain::Files { letter: 7, files: self.came_files.clone() }
                            }
                            brain::AskBrain::Attached { file, .. } => {
                                brain::GotBrain::Attached(format!("/letters/{}", file.name))
                            }
                            _ => brain::GotBrain::Well,
                        })
                    }
                    Get::Hops { .. } => unreachable!("answered above"),
                    Get::Use(_)
                    | Get::Runs { .. }
                    | Get::Renew(_)
                    | Get::Changes(_)
                    | Get::Check(_)
                    | Get::Carry(_)
                    | Get::Server(_)
                    | Get::Shared { .. }
                    | Get::Showed { .. }
                    | Get::Folders(_)
                    | Get::Show { .. }
                    | Get::File { .. }
                    | Get::Seen { .. }
                    | Get::Picture { .. }
                    | Get::Join { .. }
                    | Get::Online
                    | Get::Carry(_)
                    | Get::Signed(_)
                    | Get::Passwords(_)
                    | Get::Unknown(_) => Got::Find(vec![]),
                };
                line.down.push_back(Down::Got { id, got: Ok(got) });
                if let Some(it) = stirs {
                    self.lines.values_mut().filter(|it| it.watches).for_each(|line| line.down.push_back(it.clone()));
                }
                // A page is read under the lock and sent after it, so news can overtake it.
                if !self.calm && rng.one_in(3) {
                    self.late(at, rng);
                }
            }
            Up::Hello { .. }
            | Up::Terminal { .. }
            | Up::Pages(_)
            | Up::Lent(_)
            | Up::Busy(_)
            | Up::Offers(_)
            | Up::Prints(_)
            | Up::Soon(_)
            | Up::Paged { .. }
            | Up::Yours(_)
            | Up::Uses(_)
            | Up::Rests(_)
            | Up::Newest(_)
            | Up::Keeps(_) => {}
        }
        true
    }

    fn late(&mut self, at: usize, rng: &mut Rng) {
        let page = self.lines.get_mut(&at).and_then(|l| l.down.pop_back());
        let Some(page @ Down::Got { got: Ok(Got::Older { .. }), .. }) = page else {
            if let (Some(line), Some(other)) = (self.lines.get_mut(&at), page) {
                line.down.push_back(other);
            }
            return;
        };
        let empty = matches!(&page, Down::Got { got: Ok(Got::Older { items, .. }), .. } if items.is_empty());
        if !empty {
            (0..1 + rng.to(4)).for_each(|_| chance(self, rng));
        }
        if let Some(line) = self.lines.get_mut(&at) {
            line.down.push_back(page);
        }
    }

    /// The time to take it back is over: it goes, or the mailbox says why not.
    /// Its answer gets lost.
    pub fn hears_letter(&mut self, it: wrote::DoLetter) -> brain::GotBrain {
        let all = self.wrote.get_or_insert_default();
        writes_letter(&mut self.now, all, &self.came, &self.given, it, self.mute)
    }

    pub fn letters_go(&mut self) {
        for it in self.wrote.iter_mut().flatten().filter(|it| matches!(it.stage, wrote::Stage::Holds(_))) {
            self.now += 1;
            it.at = self.now;
            it.wrong = std::mem::take(&mut self.wrote_wrong);
            it.stage = if it.wrong.is_empty() { wrote::Stage::Sent(self.now) } else { wrote::Stage::Draft };
        }
    }

    pub fn act(&mut self, it: Do) -> Outcome {
        if let Some(outcome) = self.file.acts.get(&it.id) {
            return outcome.clone();
        }
        let no = |code| Outcome::No(No { code, words: "It cannot be done.".into() });
        let row = |f: &File, id: Uuid| f.rows.get(&id).map(|(_, r)| r.clone()).filter(|r| !matches!(r, Fact::Gone(_)));
        let thing = |f: &File, id: ThingId| match row(f, id.0) {
            Some(Fact::Thing(t)) => Some(t),
            _ => None,
        };
        let now = self.now;
        if let Act::Rename { id, .. } | Act::Move { id, .. } | Act::Settle { id, .. } | Act::Delete { id } = &it.act {
            assert_ne!(id.0, self.me.id.0, "the main agent always stays as it is");
        }
        let id = it.id;
        let outcome = match it.act {
            Act::MakeWorkspace { id, name, folder } => match row(&self.file, id.0) {
                Some(_) => no(NoCode::Clash),
                None => {
                    let space = Workspace { id, rev: 0, name, folder, closed: false, made: now, skills_off: vec![] };
                    self.write(vec![Fact::Workspace(space)], vec![]);
                    Outcome::Ok
                }
            },
            Act::RenameWorkspace { id, .. } | Act::CloseWorkspace { id, .. } => match row(&self.file, id.0) {
                Some(Fact::Workspace(mut space)) => {
                    match it.act {
                        Act::RenameWorkspace { name, .. } => space.name = name,
                        Act::CloseWorkspace { closed, .. } => space.closed = closed,
                        _ => {}
                    }
                    self.write(vec![Fact::Workspace(space)], vec![]);
                    Outcome::Ok
                }
                _ => no(NoCode::Missing),
            },
            Act::Make { id, workspace, kind, name } => {
                if row(&self.file, id.0).is_some() {
                    no(NoCode::Clash)
                } else if !matches!(row(&self.file, workspace.0), Some(Fact::Workspace(_))) {
                    no(NoCode::Missing)
                } else {
                    self.put(Thing::new(id, workspace, kind, name.unwrap_or("New session".into()), now));
                    Outcome::Ok
                }
            }
            Act::Say { thing: to, item, text, files, pick, how, chosen, by_hand: _ } => match thing(&self.file, to) {
                None => no(NoCode::Missing),
                Some(_) if text.contains("refuse") => no(NoCode::Invalid),
                Some(mut t) => {
                    (t.touched, t.moment, t.settled) = (now, t.moment.max(Some(now)), false);
                    if t.name == "New session" {
                        t.name = text.lines().next().unwrap_or("").chars().take(48).collect();
                    }
                    let said = Said {
                        by: Who::Me,
                        text,
                        files,
                        pick,
                        sent: Sent::Waiting,
                        answers: vec![],
                        left_out: false,
                        chosen: chosen.clone(),
                    };
                    let item = Item {
                        id: item,
                        thing: to,
                        n: 0,
                        rev: 0,
                        at: now,
                        run: None,
                        stands: how.is_next().then_some(1),
                        body: Body::Said(said),
                    };
                    self.taken.push(item.id);
                    self.hows.push(how);
                    self.chosen.push(chosen);
                    if !how.uses_draft() {
                        self.file.keep_draft.insert(item.id);
                    }
                    let mut rows = vec![Fact::Thing(t)];
                    let Body::Said(said) = &item.body else { unreachable!() };
                    let in_it = |it: &Draft| how.uses_draft() && begins(&said.text, &it.text);
                    rows.extend(self.drafts(to).into_iter().filter(in_it).map(|it| Fact::Gone(Gone::Draft(it.id))));
                    self.write(rows, vec![item]);
                    Outcome::Ok
                }
            },
            Act::Rename { id, name } => self.with(id, |t| t.name = name),
            Act::Went { id, url, title } => self.with(id, |t| {
                if let Kind::Page { url: at, .. } = &mut t.kind {
                    (*at, t.name) = (url, title);
                }
            }),
            Act::Move { id, workspace } => self.with(id, |t| t.workspace = workspace),
            Act::Job { .. } => no(NoCode::Late),
            Act::StartNow { thing, at } => {
                self.starts.push((thing, at.map(|it| it.on)));
                Outcome::Ok
            }
            Act::Fork { id, from } => match thing(&self.file, from) {
                Some(_) if self.no_fork => {
                    let words = "This session has no finished answer yet.".into();
                    Outcome::No(No { code: NoCode::Late, words })
                }
                Some(it) => {
                    self.put(it.fork(id, 1, self.now));
                    self.add(id, Body::Note(format!("Forked from {}", it.name)));
                    Outcome::Ok
                }
                None => no(NoCode::Missing),
            },
            Act::InCopy { thing, on } => self.with(thing, |it| it.copy = on.then(Box::default)),
            Act::GoElsewhere { thing, new, on } => {
                self.left.push((thing, new, on));
                Outcome::Ok
            }
            Act::Group { id, group } => self.with(id, |t| t.group = group),
            Act::Nick { id, nick } => {
                self.change(id, |t| t.nick = (!nick.is_empty()).then_some(nick));
                Outcome::Ok
            }
            Act::NameAnew { id } => self.with(id, |t| t.name = "Named anew".into()),
            Act::Names { id, on } => self.with(id, |t| t.unnamed = !on),
            Act::Resumes { id, on } if id.0 == self.me.id.0 && thing(&self.file, id).is_some() => {
                self.change(id, |t| t.stays = !on);
                Outcome::Ok
            }
            Act::Resumes { .. } => no(NoCode::Missing),
            // The main session is deliberately absent from things(), which with() searches.
            Act::Renews { id, on } if id.0 == self.me.id.0 && thing(&self.file, id).is_some() => {
                self.change(id, |t| t.renews = on);
                Outcome::Ok
            }
            Act::Renews { .. } => no(NoCode::Missing),
            Act::Browses { id, by } if id.0 == self.me.id.0 && thing(&self.file, id).is_some() => {
                self.change(id, |t| t.browser = by);
                Outcome::Ok
            }
            Act::Browses { .. } => no(NoCode::Missing),
            Act::AgentMay { id, agent, rights } => {
                self.change(id, |t| {
                    t.differs.retain(|it| it.agent != agent);
                    let may = |rights| JustHere { rights, over: Rights::Reads };
                    t.differs.extend(rights.map(|it| nova_model::AgentMay { agent, may: may(it) }));
                });
                Outcome::Ok
            }
            Act::Tidy { .. } if self.old => no(NoCode::Invalid),
            Act::Tidy { id, tidy } => {
                self.change(id, |t| {
                    if t.tidy.is_none_or(|it| it.at <= tidy.at) {
                        t.tidy = Some(tidy)
                    }
                });
                Outcome::Ok
            }
            Act::Face { id, face } => {
                self.change(id, |t| {
                    if t.face.as_ref().map(|it| it.at) <= face.as_ref().map(|it| it.at) {
                        t.face = face
                    }
                });
                Outcome::Ok
            }
            Act::Panels { id, panels } => {
                self.change(id, |t| {
                    if t.panels.as_ref().is_none_or(|it| it.at <= panels.at) {
                        t.panels = Some(panels)
                    }
                });
                Outcome::Ok
            }
            Act::Heads { .. } if self.old => no(NoCode::Invalid),
            Act::Heads { id, heads } => {
                self.change(id, |t| {
                    if t.heads.as_ref().and_then(nova_model::Sorted::rank) <= heads.rank() {
                        t.heads = Some(heads)
                    }
                });
                Outcome::Ok
            }
            Act::Board { .. } if self.old => no(NoCode::Invalid),
            Act::Board { id, board } => {
                self.change(id, |t| {
                    if t.board.is_none_or(|old| old.at <= board.at) {
                        t.board = Some(board)
                    }
                });
                Outcome::Ok
            }
            Act::DropLasting(it) => {
                self.change(ThingId(self.me.id.0), |t| t.lasting.retain(|one| *one != it));
                Outcome::Ok
            }
            Act::RightsHere { thing, rights } => {
                self.with(thing, |t| t.rights = rights.map(|rights| JustHere { rights, over: Rights::Reads }))
            }
            Act::Pin { id, pinned } => self.with(id, |t| t.pinned = pinned),
            Act::Pick { id, pick } | Act::Switch { thing: id, pick } => {
                self.with(id, |t| t.kind = Kind::Thread { pick: Some(pick) })
            }
            Act::Disallow { thing } => self.with(thing, |t| t.allowed = false),
            Act::Batch { .. } if self.no_batch => no(NoCode::Late),
            Act::Batch { batch, ref things, does, at, .. } => {
                self.batched.push(it.act.clone());
                let Some(Fact::Batch(mut its)) = row(&self.file, batch.0) else { return no(NoCode::Missing) };
                let at = Thing::pressed_at(at, now);
                use nova_model::DoBatch::*;
                let things = match does {
                    BringBack => its.away.extract_if(.., |it| things.is_empty() || things.contains(it)).collect(),
                    _ => things.clone(),
                };
                let was = |id: &ThingId| self.things().iter().any(|t| t.id == *id && t.settled && !t.inside);
                if does == PutAway {
                    its.settled.extend(things.iter().copied().filter(was));
                }
                let stay = std::mem::take(&mut its.settled);
                for id in things.iter().filter(|id| does == Stop || !stay.contains(id)) {
                    self.change(*id, |t| match does {
                        Stop => (t.mark, t.line) = (Mark::Seen, nova_model::STOPPED.into()),
                        does => t.pressed(does == PutAway, at),
                    });
                }
                its.settled = stay.into_iter().filter(|id| does != BringBack || !things.contains(id)).collect();
                if does == PutAway {
                    its.away.extend(things);
                }
                self.write(vec![Fact::Batch(its)], vec![]);
                Outcome::Ok
            }
            Act::Settle { id, settled, at } => {
                let now = self.now;
                self.with(id, |t| t.pressed(settled, Thing::pressed_at(at, now)))
            }
            Act::Control(DoControl::Later { decision, until }) => match row(&self.file, decision.0) {
                Some(Fact::Decision(it)) => {
                    self.write(vec![Fact::Decision(Decision { later: until, ..it })], vec![]);
                    Outcome::Ok
                }
                _ => no(NoCode::Missing),
            },
            Act::Decide { decision, choice, asked } => match row(&self.file, decision.0) {
                Some(Fact::Decision(it)) if it.state == Decided::Open => {
                    let Some(choice) = it.meant(&choice, asked) else { return no(NoCode::Late) };
                    let state = Decided::Chosen { choice, at: self.now };
                    self.write(vec![Fact::Decision(Decision { state, ..it })], vec![]);
                    Outcome::Ok
                }
                _ => no(NoCode::Late),
            },
            Act::Undo { decision } => match row(&self.file, decision.0) {
                Some(Fact::Decision(it)) if it.can_undo() => {
                    self.write(vec![Fact::Decision(Decision { state: Decided::Open, ..it })], vec![]);
                    Outcome::Ok
                }
                _ => no(NoCode::Late),
            },
            Act::Later { thing, until } => self.with(thing, |t| {
                if t.mark == Mark::Asks {
                    t.times.later = until
                }
            }),
            Act::Shorten { thing } => self.with(thing, |t| {
                if let Some(fill) = &mut t.fill {
                    (fill.used, fill.shortened) = (fill.used / 10, fill.shortened + 1);
                }
            }),
            Act::Seen { id } => self.with(id, |t| {
                if t.mark == Mark::Fresh {
                    t.mark = Mark::Seen
                }
            }),
            Act::With { id, to } => self.with(id, |t| t.with = to),
            Act::Copy { thing, take } => self.with(thing, |t| {
                if let Some(copy) = &mut t.copy {
                    copy.is = if take { Copying::Taken } else { Copying::Thrown };
                }
            }),
            Act::Delete { id } => match thing(&self.file, id) {
                Some(_) => {
                    self.delete(id);
                    Outcome::Ok
                }
                None => no(NoCode::Missing),
            },
            Act::TakeBack { .. } if self.slow_back => Outcome::Ok,
            Act::TakeBack { item } => {
                let all = self.file.items.values().flatten();
                let waits = |i: &&Item| i.id == item && matches!(&i.body, Body::Said(s) if s.sent == Sent::Waiting);
                match all.into_iter().find(waits).cloned() {
                    Some(mut item) => {
                        if let Body::Said(said) = &mut item.body {
                            said.sent = Sent::TakenBack;
                        }
                        // As the engine does.
                        let held = self.things().into_iter().find(|it| it.waiting.holds(item.id)).map(|mut it| {
                            it.waiting.held = None;
                            Fact::Thing(it)
                        });
                        self.write(held.into_iter().collect(), vec![item]);
                        Outcome::Ok
                    }
                    None => no(NoCode::Late),
                }
            }
            // As `rooms::allows` for a guest.
            Act::Waiting { .. } if self.room => no(NoCode::Forbidden),
            Act::Waiting { .. } if self.old => no(NoCode::Invalid),
            Act::Waiting { thing: of, does } => match thing(&self.file, of) {
                Some(it) => self.waiting(it, does),
                None => no(NoCode::Missing),
            },
            Act::SendNow { item } => {
                let mut all = self.file.items.values().flatten();
                let Some(mut item) = all.find(|i| i.id == item).cloned() else { return no(NoCode::Missing) };
                if let Body::Said(said) = &mut item.body {
                    said.sent = Sent::Taken;
                }
                self.write(vec![], vec![item]);
                Outcome::Ok
            }
            Act::Halt { thing: id, task, .. } => match thing(&self.file, id) {
                Some(it) if it.busy() && it.task == task => {
                    self.change(id, |it| it.mark = Mark::Idle);
                    Outcome::Ok
                }
                _ => no(NoCode::Late),
            },
            Act::StopCall { thing, call } => {
                let mut all = self.file.items.get(&thing).into_iter().flatten();
                let Some(mut item) = all.find(|i| i.id == call).cloned() else { return no(NoCode::Missing) };
                if let Body::Call(call) = &mut item.body {
                    call.result = "Stopping".into();
                }
                self.write(vec![], vec![item]);
                Outcome::Ok
            }
            Act::Answer { ask, answer } => {
                let mut all = self.file.items.values().flatten();
                match all.find(|i| i.id.0 == ask.0).cloned() {
                    Some(mut item) => {
                        if let Body::Ask(ask) = &mut item.body {
                            ask.state = AskState::Answered(answer);
                        }
                        let thing = item.thing;
                        self.write(vec![], vec![item]);
                        self.with(thing, |t| t.mark = Mark::Working { work: Work::Think })
                    }
                    None => no(NoCode::Late),
                }
            }
            Act::Remember { id, text, folder, at } => {
                let old = if let Some(Fact::Memory(it)) = row(&self.file, id.0) { Some(it) } else { None };
                if old.as_ref().is_none_or(|it| it.accepts(at, &text)) {
                    let from = old.as_ref().and_then(|it| it.from);
                    let changed = at.unwrap_or_else(|| old.map_or(now, |it| it.next_change(now)));
                    let it = Memory { changed, ..Memory::new(id, text, folder, from, at.unwrap_or(now)) };
                    self.write(vec![Fact::Memory(it)], vec![]);
                }
                Outcome::Ok
            }
            Act::Recall(it) => {
                self.write(vec![Fact::Memory(*it)], vec![]);
                Outcome::Ok
            }
            Act::SignOuts(new) => {
                self.outs_heard += 1;
                match &mut self.signed {
                    None => no(NoCode::Invalid),
                    Some(it) => {
                        let all = new.iter().any(|it| it.of == OutOf::All && it.on == self.me.id);
                        let names = if all { std::mem::take(&mut self.names_all) } else { vec![] };
                        it.outs = SignOut::last(it.outs.drain(..).chain(new).chain(names));
                        self.says_signed();
                        Outcome::Ok
                    }
                }
            }
            Act::Know(_) if self.old => no(NoCode::Invalid),
            Act::Know(it) => {
                let known = matches!(row(&self.file, it.id.0), Some(Fact::Memory(its)) if !it.after(&its));
                if !known {
                    self.write(vec![Fact::Memory(*it)], vec![]);
                }
                Outcome::Ok
            }
            Act::Forget { id, at } => match row(&self.file, id.0) {
                Some(Fact::Memory(it)) if !it.accepts(at, "") => Outcome::Ok,
                Some(Fact::Memory(it)) if !it.gone() || at.is_some() => {
                    self.forget(id, at.unwrap_or(now));
                    Outcome::Ok
                }
                _ => no(NoCode::Missing),
            },
            Act::TakeBackMoment { moment, line, again } => {
                let one = self.moments.iter_mut().flatten().find(|it| it.id == moment);
                let lines = one.into_iter().flat_map(|it| &mut it.did);
                lines.filter(|it| line.is_none_or(|n| n == it.n)).for_each(|it| it.back = !again);
                Outcome::Ok
            }
            Act::Plan(plans::DoPlan::PutOff { .. }) if self.room => no(NoCode::Forbidden),
            Act::Plan(plans::DoPlan::PutOff { .. }) if self.old => no(NoCode::Invalid),
            Act::Plan(plans::DoPlan::PutOff { thing: home, version, away }) => {
                match (row(&self.file, PlanId::of(home).0), thing(&self.file, home)) {
                    (Some(Fact::Plan(plan)), Some(mut home)) => {
                        plan.puts_off(&mut home, version, away);
                        self.put(home);
                        Outcome::Ok
                    }
                    _ => no(NoCode::Missing),
                }
            }
            Act::Plan(it) => {
                let mut plan = match row(&self.file, PlanId::of(it.thing()).0) {
                    Some(Fact::Plan(plan)) => plan,
                    _ => plans::Plan::new(it.thing(), now),
                };
                if thing(&self.file, it.thing()).is_none() {
                    no(NoCode::Missing)
                } else if plan.does(&it).is_ok() {
                    self.write(vec![Fact::Plan(plan)], vec![]);
                    Outcome::Ok
                } else {
                    no(NoCode::Late)
                }
            }
            Act::Draft(_) if self.reject_drafts => no(NoCode::Failed),
            Act::Draft(it) => {
                assert!(!self.room, "a guest told the computer of somebody else what they typed");
                let slot = (it.thing, it.draft);
                if self.file.first_saves.get(&slot) == Some(&id) {
                    return Outcome::Ok;
                }
                let all = self.drafts(it.thing);
                let mine = self.file.items.get(&it.thing).into_iter().flatten();
                let after = it.over.iter().map(|(_, rev)| *rev).max().unwrap_or(0);
                let like = |i: &Item| {
                    (after == 0 || self.file.first_rev.get(&i.id).copied().unwrap_or(i.rev) > after)
                        && !self.file.keep_draft.contains(&i.id)
                        && matches!(&i.body, Body::Said(s) if s.by == Who::Me && begins(&s.text, &it.text))
                };
                let becomes = it.does(&all, || it.again && mine.rev().any(like), now);
                if thing(&self.file, it.thing).is_some() {
                    if !it.again && !it.text.trim().is_empty() {
                        self.file.first_saves.insert(slot, id);
                    }
                    let gone = becomes.gone.into_iter().map(|id| Fact::Gone(Gone::Draft(id)));
                    let rows: Vec<_> = gone.chain(becomes.put.map(Fact::Draft)).collect();
                    if !rows.is_empty() {
                        self.write(rows, vec![]);
                    }
                }
                if let Some(last) = it.last {
                    self.file.acts.remove(&last);
                }
                Outcome::Ok
            }
            Act::Program { agent, file } => {
                let out = file.as_deref() == Some("");
                for it in self.agents.iter_mut().filter(|it| it.name == agent) {
                    (it.out, it.version) = (out, (!out).then(|| "1".into()));
                }
                let (part, is) = (health::Part::Agent(agent), if out { health::Is::Unused } else { health::Is::Good });
                let stands = health::Health {
                    part: part.clone(),
                    is,
                    words: String::new(),
                    version: String::new(),
                    took_ms: 1,
                    breaks: vec![],
                };
                self.parts.insert(part, Ok(stands));
                Outcome::Ok
            }
            // As `servers::perform` in `nova-host`.
            Act::Server(servers::DoServer::Drop { id }) => {
                self.write(vec![Fact::Gone(Gone::Server(id))], vec![]);
                Outcome::Ok
            }
            // As `remove_skill` in `nova-host`.
            Act::RemoveSkill { skill: SkillId::Home(key), is: Some(_), .. } if self.skills_changed.contains(&key) => {
                let words = format!("{key} wasn't deleted because you changed it here.");
                Outcome::No(No { code: NoCode::Invalid, words })
            }
            Act::RemoveSkill { .. } => Outcome::Ok,
            _ => no(NoCode::Late),
        };
        self.file.acts.insert(it.id, outcome.clone());
        outcome
    }

    /// As `waiting::perform` in `nova-host`, for an agent that hears nothing while it works.
    fn waiting(&mut self, mut thing: Thing, does: DoWaiting) -> Outcome {
        let no = |code| Outcome::No(No { code, words: "It cannot be done.".into() });
        let is = |sent| move |it: &Item| matches!(&it.body, Body::Said(said) if said.sent == sent);
        let find = |f: &File, id| f.items.get(&thing.id).into_iter().flatten().find(|it| it.id == id).cloned();
        let mut items = vec![];
        match does {
            DoWaiting::Hold { item, by, draft } => {
                let open = |held: &Held| {
                    held.item != item && find(&self.file, held.item).is_some_and(|it| is(Sent::Waiting)(&it))
                };
                let elsewhere = |held: &Held| held.by != by && self.now - held.at < waiting::SILENT;
                if !find(&self.file, item).is_some_and(|it| is(Sent::Waiting)(&it))
                    || thing.waiting.held.as_deref().is_some_and(|held| elsewhere(held) || open(held))
                {
                    return no(NoCode::Late);
                }
                let before = thing.waiting.held.as_ref().filter(|it| it.item == item);
                let kept = before.and_then(|it| it.agreed().cloned());
                let (at, done, read) = (self.now, false, false);
                thing.waiting.held = Some(Box::new(Held { item, by, at, draft, done, read, was: None, kept }));
            }
            DoWaiting::Keep { item, by, words } => {
                let mine = thing.waiting.held.take_if(|it| it.item == item && it.by == by).is_some();
                let Some(mut it) = find(&self.file, item).filter(|it| mine && is(Sent::Waiting)(it)) else {
                    return no(NoCode::Late);
                };
                if let Body::Said(said) = &mut it.body {
                    (said.text, said.files) = (words.text, words.files);
                }
                items.push(it);
            }
            DoWaiting::LetGo { item, .. } => {
                let Some(held) = thing.waiting.held.take_if(|it| it.item == item) else { return no(NoCode::Late) };
                if let Some((mut it, kept)) = find(&self.file, item).filter(is(Sent::Waiting)).zip(held.kept)
                    && let Body::Said(said) = &mut it.body
                {
                    (said.text, said.files) = (kept.text, kept.files);
                    items.push(it);
                }
            }
            DoWaiting::TooLate { item, goes } => {
                let Some(held) = thing.waiting.held.take_if(|it| it.item == item && it.read) else {
                    return no(NoCode::Late);
                };
                if goes {
                    let new = Said {
                        by: Who::Me,
                        text: held.draft.text,
                        files: held.draft.files,
                        pick: held.draft.pick,
                        sent: Sent::Waiting,
                        answers: vec![],
                        left_out: false,
                        chosen: vec![],
                    };
                    items.push(self.item(thing.id, None, Body::Said(new)));
                }
            }
            DoWaiting::Order { items } => thing.waiting.order = items,
            DoWaiting::Join { item, with } => {
                let both = find(&self.file, item).zip(find(&self.file, with));
                let Some((mut it, mut to)) = both.filter(|(a, b)| is(Sent::Waiting)(a) && is(Sent::Waiting)(b)) else {
                    return no(NoCode::Late);
                };
                if let (Body::Said(from), Body::Said(all)) = (&mut it.body, &mut to.body) {
                    all.text += &format!("\n\n{}", from.text);
                    from.sent = Sent::TakenBack;
                }
                items = vec![it, to];
            }
            DoWaiting::Back { item } => {
                let Some(mut it) = find(&self.file, item).filter(is(Sent::TakenBack)) else { return no(NoCode::Late) };
                if let Body::Said(said) = &mut it.body {
                    said.sent = Sent::Waiting;
                }
                items.push(it);
            }
        }
        self.write(vec![Fact::Thing(thing)], items);
        Outcome::Ok
    }

    pub fn drafts(&self, thing: ThingId) -> Vec<Draft> {
        let draft = |(_, r): &(Rev, Fact)| if let Fact::Draft(it) = r { Some(it.clone()) } else { None };
        self.file.rows.values().filter_map(draft).filter(|it| it.thing == thing).collect()
    }

    pub fn delete(&mut self, id: ThingId) {
        self.file.first_saves.retain(|(thing, _), _| *thing != id);
        let mut rows = vec![Fact::Gone(Gone::Thing(id))];
        rows.extend(self.drafts(id).into_iter().map(|it| Fact::Gone(Gone::Draft(it.id))));
        self.write(rows, vec![]);
    }

    fn with(&mut self, id: ThingId, change: impl FnOnce(&mut Thing)) -> Outcome {
        if self.things().iter().any(|t| t.id == id) {
            self.change(id, change);
            return Outcome::Ok;
        }
        Outcome::No(No { code: NoCode::Missing, words: "This no longer is.".into() })
    }
}

/// Something happens on a computer that no window asked for.
pub fn chance(c: &mut Engine, rng: &mut Rng) {
    c.now += rng.to(5_000) as Ms;
    let things = c.things();
    let Some(thing) = rng.of(&things).map(|t| t.id) else {
        let space = c.space("Work");
        c.thread(space, "First");
        return;
    };
    let count = c.file.items.get(&thing).map_or(0, Vec::len);
    let run = RunId(Uuid::from_u128(1 + (count as u128 / 7)));
    let call = |rng: &mut Rng, state| {
        let tool = [Tool::Read, Tool::Write, Tool::Run, Tool::Search, Tool::Other("Look".into())][rng.to(5)].clone();
        let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 9, removed: 3 });
        Call {
            out: String::new(),
            tool,
            target: format!("src/{}.rs", rng.to(4)),
            result: String::new(),
            state,
            took: None,
            changes,
            ..Call::default()
        }
    };
    match rng.to(28) {
        0..6 => {
            let open = |i: &&mut Item| words(&mut i.body.clone()).is_some();
            let all = c.file.items.get_mut(&thing).into_iter().flatten().filter(open).map(|i| i.n);
            match rng.of(&all.collect::<Vec<_>>()) {
                Some(n) => c.grow(thing, n, ["one ", "zwei Wörter ", "三", "é", "more and more "][rng.to(5)]),
                None => drop(c.add(thing, Body::Words { text: "So: ".into(), done: false })),
            }
        }
        6 => drop(c.add(thing, Body::Thought { text: "Hm".into(), took: None })),
        7..12 => {
            let state = [CallState::Running, CallState::Done, CallState::Failed][rng.to(3)];
            let body = Body::Call(call(rng, state));
            let item = c.item(thing, Some(run), body);
            c.write(vec![], vec![item]);
        }
        12..16 if count > 0 => {
            // Something that is there changes, the newest most often.
            let n = if rng.one_in(3) { rng.to(count) } else { count - 1 - rng.to(count.min(3)) };
            let mut item = c.file.items[&thing][n].clone();
            match &mut item.body {
                Body::Words { done, .. } => *done = true,
                // It said that to the person, and its program told so only behind it.
                Body::Thought { text, .. } if rng.one_in(3) => {
                    item.body = Body::Words { text: std::mem::take(text), done: true };
                }
                Body::Thought { took, .. } => *took = Some(4_000),
                Body::Call(it) => *it = call(rng, CallState::Done),
                Body::Said(said) => {
                    said.sent = [Sent::Taken, Sent::NotSent, Sent::Unsure][rng.to(3)];
                    item.run = [None, Some(run)][rng.to(2)];
                }
                Body::Ask(ask) => ask.state = AskState::Over,
                Body::Plan(plan) => plan.phases[0].steps[0].state = StepState::Done,
                Body::Did(_)
                | Body::Ended(_)
                | Body::Note(_)
                | Body::Compacted(_)
                | Body::Shared(_)
                | Body::Speaks(_)
                | Body::Unknown(_) => {}
            }
            c.write(vec![], vec![item]);
        }
        16 => {
            let why = [Why::Done, Why::Stopped, Why::Failed("It broke.".into())][rng.to(3)].clone();
            let item = c.item(thing, Some(run), Body::Ended(Ended { why, took: 9, ..Ended::default() }));
            c.write(vec![], vec![item]);
        }
        17 => {
            let step = Step { text: "Look".into(), state: StepState::Now, at: None };
            c.add(thing, Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps: vec![step] }] }));
        }
        18 => {
            let id = c.id();
            let kind = AskKind::Permission { tool: Tool::Run, target: "ls".into(), always: true };
            let ask = Ask {
                id: AskId(id),
                kind,
                text: "May I?".into(),
                why: String::new(),
                window: None,
                needs: None,
                would: None,
                helper: None,
                wants: nova_model::Wants::Word,
                state: AskState::Open,
            };
            let mut item = c.item(thing, Some(run), Body::Ask(ask));
            item.id = ItemId(id);
            c.write(vec![], vec![item]);
            c.change(thing, |t| t.mark = Mark::Asks);
        }
        19 => {
            let marks = [Mark::Working { work: Work::Run }, Mark::Asks, Mark::Fresh, Mark::Stopped];
            let (mark, now) = (marks[rng.to(4)], c.now);
            c.change(thing, |t| (t.mark, t.touched, t.line) = (mark, now, format!("At {now}")));
        }
        20 => {
            let space = c.spaces()[0];
            let id = c.thread(space, "Another");
            c.change(id, |t| t.from = Some(thing));
        }
        21 if things.len() > 2 && !c.keeps => c.delete(thing),
        22 => {
            let (id, made) = (DecisionId(c.id()), c.now);
            let mut decision = Decision::new(id, "agent", "Merge?", "All is green.", made);
            decision.choices = vec![Way::new("Merge", Does::Final), Way::new("Look first", Does::Back)];
            c.write(vec![Fact::Decision(decision)], vec![]);
        }
        23 => c.save(),
        27 => {
            let known = |(_, r): &(Rev, Fact)| if let Fact::Memory(it) = r { Some(it.id) } else { None };
            let known: Vec<_> = c.file.rows.values().filter_map(known).collect();
            match rng.of(&known).filter(|_| rng.one_in(2)) {
                Some(id) => c.forget(id, c.now),
                None => {
                    let (id, made) = (MemoryId(c.id()), c.now);
                    let (text, folder) = (format!("Noted at {made}."), rng.one_in(2).then(|| "C:/shop".to_owned()));
                    let it = Memory::new(id, text, folder, Some(thing), made);
                    c.write(vec![Fact::Memory(it)], vec![]);
                }
            }
        }
        // What only a later version has words for.
        26 => {
            let to = c.spaces();
            let to = to[rng.to(to.len())];
            c.change(thing, |t| t.workspace = to);
        }
        24 if count.is_multiple_of(2) => drop(c.add(thing, Body::Note(format!("Nova ended something {count}.")))),
        24 => drop(c.add(thing, Body::Unknown(json!({ "picture": { "file": format!("{count}.png") } })))),
        25 => {
            let id = c.id();
            c.write(vec![Fact::Unknown(json!({ "routine": { "id": id, "every": "day" } }))], vec![]);
        }
        _ => {}
    }
}

/// The window's end of a connection, as `nova_link::connect` keeps it: it says again what has no answer.
#[derive(Default)]
struct Link {
    at: Option<usize>,
    away: bool,
    host: Option<(HostId, StartId)>,
    watch: Option<Option<Since>>,
    /// Since when, how many, whether the answer has begun, and the last place that came.
    open: BTreeMap<ThingId, (Option<Since>, u32, bool, u64)>,
    acts: Vec<Do>,
    gets: Vec<(u64, Get)>,
    /// Rows that came over this line, to come again later.
    old: Vec<Fact>,
}

fn heard(host: Option<(HostId, StartId)>, rev: Rev, anew: bool) -> impl Fn(Option<Since>) -> Option<Since> {
    move |since| {
        let before = since.filter(|_| !anew).map_or(0, |s| s.rev);
        host.map(|(_, start)| Since { start, rev: before.max(rev), half: None, tail: None })
    }
}

impl Link {
    fn say(&mut self, up: Up, computer: &mut Engine) {
        match up.clone() {
            Up::Watch { since } => self.watch = Some(since),
            Up::Open { thing, since, last } => {
                let end = since.and_then(|it| it.tail).map_or(0, |it| it.n);
                self.open.insert(thing, (since, last, false, end));
            }
            Up::Close { thing } => drop(self.open.remove(&thing)),
            Up::Do(it) => self.acts.push(it),
            Up::Get { get, .. } if get.is_once() && (self.away || self.at.is_none()) => return,
            Up::Get { id, get } => self.gets.push((id, get)),
            Up::Hello { .. } | Up::Terminal { .. } | Up::Pages(_) | Up::Lent(_) | Up::Busy(_) | Up::Paged { .. } => {}
            Up::Soon(_) | Up::Offers(_) | Up::Prints(_) => {}
            Up::Yours(_) | Up::Keeps(_) | Up::Uses(_) | Up::Rests(_) | Up::Newest(_) => {}
        }
        if let Some(line) = self.at.filter(|_| !self.away).and_then(|at| computer.lines.get_mut(&at)) {
            line.up.push_back(up);
        }
    }

    fn hear(&mut self, down: &Down) -> bool {
        match down {
            Down::Welcome { host, start, .. } => {
                if self.host.replace((host.id, *start)).is_some_and(|(before, _)| before != host.id) {
                    self.watch = None;
                    self.open.clear();
                    self.acts.clear();
                    self.gets.clear();
                    self.old.clear();
                }
                self.open.values_mut().for_each(|o| o.2 = false);
                true
            }
            Down::Rows { rev, anew, .. } => {
                let heard = heard(self.host, *rev, *anew);
                self.watch.as_mut().is_some_and(|since| {
                    *since = heard(*since);
                    true
                })
            }
            Down::Items { thing, rev, older, anew, items } => {
                let heard = heard(self.host, *rev, *anew);
                self.open.get_mut(thing).is_some_and(|open| {
                    open.2 |= older.is_some();
                    if open.2 {
                        open.0 = heard(open.0);
                        open.3 = items.iter().map(|it| it.n).fold(if *anew { 0 } else { open.3 }, u64::max);
                    }
                    open.2
                })
            }
            Down::NotOpen { thing, .. } => self.open.remove(thing).is_some(),
            Down::Grow { thing, .. } => self.open.get(thing).is_some_and(|open| open.2),
            Down::Done { id, .. } => {
                let at = self.acts.iter().position(|it| it.id == *id);
                at.map(|at| self.acts.remove(at)).is_some()
            }
            Down::Got { id, .. } => {
                let at = self.gets.iter().position(|(get, _)| get == id);
                at.map(|at| self.gets.remove(at)).is_some()
            }
            Down::Bye { .. }
            | Down::Terminal { .. }
            | Down::Does { .. }
            | Down::Page(_)
            | Down::Window(_)
            | Down::Another(_)
            | Down::Here(_)
            | Down::Again { .. }
            | Down::SetHere(_)
            | Down::PageCut { .. }
            | Down::ShowLent { .. }
            | Down::PageMay { .. } => true,
            Down::Devices(_)
            | Down::Plans(_)
            | Down::Rights(_)
            | Down::Freely(_)
            | Down::Passwords(_)
            | Down::Door(_)
            | Down::Jobs(_)
            | Down::Waits(_)
            | Down::Signed(_)
            | Down::Renewal(_)
            | Down::ComesNewest
            | Down::Swaps
            | Down::Clock(_)
            | Down::Busy(_) => true,
        }
    }

    fn again(&self) -> Vec<Up> {
        let tail = |last: u32, n: u64| Some(Tail { n, last }).filter(|_| n > 0);
        let since = |o: &(Option<Since>, u32, bool, u64)| o.0.map(|it| Since { tail: tail(o.1, o.3), ..it });
        let open = self.open.iter().map(|(thing, o)| Up::Open { thing: *thing, since: since(o), last: o.1 });
        let acts = self.acts.iter().cloned().map(Up::Do);
        let gets = self.gets.iter().map(|(id, get)| Up::Get { id: *id, get: get.clone() });
        acts.chain(open).chain(self.watch.map(|since| Up::Watch { since })).chain(gets).collect()
    }
}

/// As `nova_host::wrote` does it.
fn writes_letter(
    now: &mut Ms,
    all: &mut Vec<wrote::Wrote>,
    came: &[brain::Talk],
    given: &HashMap<Uuid, Vec<u8>>,
    it: wrote::DoLetter,
    mute: bool,
) -> brain::GotBrain {
    use wrote::{Begins, DoLetter, Paper, Stage, Wrote};
    *now += 1;
    let (id, now) = (it.id(), *now);
    if let DoLetter::Begin { id, feed, begins, talk } = &it
        && all.iter().all(|it| it.id != *id)
    {
        let of = came.iter().find(|it| Some(it.id) == *talk);
        let mut new = Wrote { id: *id, feed: feed.clone(), begins: *begins, talk: *talk, ..Wrote::default() };
        if let Some(of) = of.filter(|_| *begins != Begins::Forward) {
            new.says.subject = format!("Re: {}", of.title);
            new.lacks = "proof@example.com".into();
        } else if mute && *begins == Begins::Forward {
            (new.says.text, new.lacks) = ("\n\nFrom: Ada".into(), "proof@example.com".into());
        }
        all.push(new);
    }
    let Some(one) = all.iter_mut().find(|it| it.id == id) else { return brain::GotBrain::Well };
    one.at = now;
    match it {
        DoLetter::Begin { .. } if mute || one.lacks.is_empty() => {}
        DoLetter::Begin { .. } => {
            let who = &came.iter().find(|it| Some(it.id) == one.talk).unwrap().who;
            if one.begins != Begins::Forward {
                one.says.to = vec![format!("{who} <{}@example.com>", who.to_lowercase())];
            }
            one.lacks.clear();
        }
        DoLetter::Keep { says, .. } => one.says = says,
        DoLetter::File { path, .. } => {
            let name = path.rsplit('/').next().unwrap().to_owned();
            one.files.push(Paper { name, size: given.values().map(|it| it.len() as u64).max().unwrap_or(1) });
        }
        DoLetter::NoFile { name, .. } => one.files.retain(|it| it.name != name),
        DoLetter::From { feed, .. } => one.feed = feed,
        DoLetter::Send { says, .. } => {
            one.says = says;
            one.wrong.clear();
            one.stage = Stage::Holds(now + wrote::HOLDS);
        }
        DoLetter::Back(_) => one.stage = Stage::Draft,
        DoLetter::Drop(id) => {
            all.retain(|it| it.id != id);
            return brain::GotBrain::Well;
        }
    }
    brain::GotBrain::Letter(Box::new(one.clone()))
}

/// The program around a desk: it does what it is told, in order.
pub struct App {
    pub desk: Desk,
    links: Vec<Link>,
    pub disk: BTreeMap<String, Vec<u8>>,
    /// Written within a second, so not yet.
    pub soon: BTreeMap<String, Option<Vec<u8>>>,
    /// What a toolkit would hold of each thread: its rows as it was told, and what each looked like.
    pub mirror: HashMap<ThingId, Vec<(RowId, u32, String)>>,
    pub look: bool,
    pub notes: Vec<String>,
    /// Every message that went out.
    pub said: HashMap<String, ItemId>,
    pub shows: Vec<Show>,
    /// Everything that was said to any computer.
    pub ups: Vec<Up>,
    pub now: Ms,
    lives: u8,
    seed: u64,
    here: bool,
    /// It is a phone, and asks for less.
    pub less: bool,
}

pub fn road(at: usize) -> String {
    format!("road-{at}")
}

impl App {
    pub fn new(roads: usize, seed: u64) -> Self {
        Self::at(roads, seed, false)
    }

    /// The window is at the first computer.
    pub fn here(roads: usize, seed: u64) -> Self {
        Self::at(roads, seed, true)
    }

    pub fn road(&self, at: usize) -> String {
        if self.here && at == 0 { HERE.into() } else { road(at) }
    }

    fn at(roads: usize, seed: u64, here: bool) -> Self {
        let mut app = Self {
            here,
            desk: Desk::open([], 0, [0; 16]),
            links: vec![],
            disk: BTreeMap::new(),
            soon: BTreeMap::new(),
            mirror: HashMap::new(),
            look: true,
            notes: vec![],
            said: HashMap::new(),
            shows: vec![],
            ups: vec![],
            now: 1_000_000,
            lives: 0,
            seed,
            less: false,
        };
        app.begin(roads);
        app
    }

    fn begin(&mut self, roads: usize) {
        self.lives += 1;
        let mut luck = [self.lives; 16];
        luck[8..].copy_from_slice(&self.seed.to_le_bytes());
        self.desk = Desk::open(self.disk.clone(), self.now, luck);
        if self.less {
            self.desk.asks_for_less();
        }
        self.links = (0..roads).map(|_| Link { away: true, ..Link::default() }).collect();
        self.mirror.clear();
        for at in 0..roads {
            let road = self.road(at);
            self.desk.link(&road);
        }
    }

    /// The program is killed: only what is on the disk is left, and what was on its way is lost.
    pub fn die(&mut self) {
        self.soon.clear();
        self.begin(self.links.len());
    }

    /// The person closes the window and opens it again.
    pub fn close_and_open(&mut self, computers: &mut [Engine]) {
        self.desk.leave();
        self.act(computers);
        self.flush();
        self.begin(self.links.len());
    }

    pub fn flush(&mut self) {
        for (name, bytes) in std::mem::take(&mut self.soon) {
            match bytes {
                Some(bytes) => drop(self.disk.insert(name, bytes)),
                None => drop(self.disk.remove(&name)),
            }
        }
    }

    /// Does what the desk says, and checks what it says about rows.
    pub fn act(&mut self, computers: &mut [Engine]) {
        self.desk.time(self.now);
        for out in self.desk.take() {
            if std::env::var_os("NOVA_TRACE").is_some() && !matches!(out, Out::Keep { .. }) {
                println!("        {out:?}");
            }
            match out {
                Out::Keep { name, bytes, now } => {
                    self.soon.insert(name.clone(), bytes);
                    if now {
                        let bytes = self.soon.remove(&name).unwrap();
                        match bytes {
                            Some(bytes) => drop(self.disk.insert(name, bytes)),
                            None => drop(self.disk.remove(&name)),
                        }
                    }
                }
                Out::Say { road, up } => {
                    let at: usize = road.strip_prefix("road-").map_or(0, |at| at.parse().unwrap());
                    if let Up::Do(it) = &up
                        && let Act::Say { text, item, .. } = &it.act
                    {
                        let quoted = serde_json::to_string(text).unwrap();
                        let kept = self.disk.values().any(|b| String::from_utf8_lossy(b).contains(&quoted));
                        assert!(kept, "a message goes out before it is on the disk: {text}");
                        self.said.insert(text.clone(), *item);
                    }
                    self.ups.push(up.clone());
                    self.links[at].say(up, &mut computers[at]);
                }
                Out::Show(Show::Rows { thing, splice: Splice { at, gone, new } }) => {
                    let mirror = self.mirror.entry(thing).or_default();
                    let blank =
                        (0..new).map(|_| (RowId { item: ItemId(Uuid::nil()), part: Part::Item }, 0, String::new()));
                    drop(mirror.splice(at..at + gone, blank));
                    self.shows.push(Show::Rows { thing, splice: Splice { at, gone, new } });
                }
                Out::Show(Show::Note(words)) => self.notes.push(words),
                Out::Show(Show::Missed { words, again }) => {
                    self.notes.push(if again { format!("{words} [Do it now]") } else { words })
                }
                Out::Show(show) => self.shows.push(show),
            }
        }
        if self.look {
            self.check_rows();
        }
        self.check_panes();
    }

    /// The panes fill the room, the keyboard is in one that can be seen, and nothing shows twice.
    fn check_panes(&self) {
        let Some(task) = self.desk.tab() else { return assert_eq!(self.desk.front(), View::Control) };
        let panes = task.panes();
        let room: f32 = panes.iter().map(|p| p.area.w * p.area.h).sum();
        assert!((room - 1.0).abs() < 0.001, "{panes:?}");
        assert!(panes.iter().any(|p| p.id == task.at && p.view == self.desk.front()), "{panes:?}");
        let mut views: Vec<_> = panes.iter().map(|p| format!("{:?}", p.view)).collect();
        views.sort();
        views.dedup();
        assert_eq!(views.len(), panes.len(), "{panes:?}");
        // The tool in front of a pane is one of its tools, and each is there once.
        for pane in &panes {
            let tools = task.tools(pane.id);
            assert!(tools.is_empty() || tools.iter().filter(|v| **v == pane.view).count() == 1, "{tools:?}");
        }
        let mut inside: Vec<_> = task.views().iter().map(|v| format!("{v:?}")).collect();
        let count = inside.len();
        inside.sort();
        inside.dedup();
        assert_eq!(inside.len(), count, "{inside:?}");
        // A session is in one tab at most, and in one of the lists at most.
        let tabs = self.desk.tabs();
        let open = tabs.iter().flat_map(|t| if t.inside.is_empty() { vec![t.main] } else { t.inside.clone() });
        let open: Vec<_> = open.filter(|v| matches!(v, View::Thing(_))).collect();
        let lists = self.desk.threads().iter().chain(self.desk.settled()).map(|t| View::Thing(*t));
        let all: Vec<_> = open.into_iter().chain(lists).collect();
        let mut once: Vec<_> = all.iter().map(|v| format!("{v:?}")).collect();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), all.len(), "something stands in two places");
    }

    /// The rows that were not named are the same as before, down to the last letter.
    fn check_rows(&mut self) {
        for (thing, mirror) in &mut self.mirror {
            assert_eq!(mirror.len(), self.desk.rows(*thing), "how many rows {thing} has");
            for (at, mine) in mirror.iter_mut().enumerate() {
                let row = self.desk.row(*thing, at).expect("a row that is counted");
                let now = (row.id, row.version, format!("{:?}", row.is));
                if mine.0.item.0.is_nil() {
                    *mine = now;
                } else {
                    assert_eq!(*mine, now, "row {at} changed and nobody was told");
                }
            }
        }
    }

    /// One thing arrives at the desk or at the computer. False when nothing was on its way.
    pub fn step(&mut self, computers: &mut [Engine], at: usize, rng: &mut Rng) -> bool {
        let link = &mut self.links[at];
        if link.at.is_none_or(|line| !computers[at].lines.contains_key(&line)) {
            if !link.away {
                self.cut(computers, at);
                return true;
            }
            if computers[at].off {
                return false;
            }
            link.at = Some(computers[at].dial());
            return true;
        }
        let line = link.at.unwrap();
        if rng.one_in(2) && computers[at].hear(line, rng) {
            return true;
        }
        let Some(down) = computers[at].lines.get_mut(&line).unwrap().down.pop_front() else {
            return computers[at].hear(line, rng);
        };
        let welcome = matches!(down, Down::Welcome { .. });
        if self.links[at].hear(&down) {
            if welcome {
                self.links[at].away = false;
                for up in self.links[at].again() {
                    computers[at].lines.get_mut(&line).unwrap().up.push_back(up);
                }
            }
            if let Down::Rows { rows, .. } = &down {
                self.old_copy(computers, at, rng);
                self.links[at].old.extend(rows.iter().cloned());
            }
            let road = self.road(at);
            let grow = matches!(down, Down::Grow { .. });
            // Words get lost or come twice. The next ones do not fit then, and the desk has to see it.
            if !grow || computers[at].calm || !rng.one_in(12) {
                self.desk.time(self.now);
                if std::env::var_os("NOVA_TRACE").is_some() {
                    println!("{at} says {down:?}");
                }
                self.desk.hear(&road, down.clone());
            }
            if grow && !computers[at].calm && rng.one_in(12) {
                self.desk.hear(&road, down);
            }
        }
        true
    }

    /// A row comes again as it was before.
    fn old_copy(&mut self, computers: &[Engine], at: usize, rng: &mut Rng) {
        let gone = |id: &Uuid| matches!(computers[at].file.rows.get(id), None | Some((_, Fact::Gone(_))));
        let is_gone = |row: &Fact| matches!(row, Fact::Gone(_)) || row.id().is_none_or(|id| gone(&id));
        let old = rng.of(&self.links[at].old).filter(|row| !computers[at].calm && !is_gone(row) && rng.one_in(3));
        if let Some(row) = old {
            let road = self.road(at);
            self.desk.hear(&road, Down::Rows { rev: 0, rows: vec![row], anew: false });
        }
    }

    /// The connection breaks.
    pub fn cut(&mut self, computers: &mut [Engine], at: usize) {
        self.ends(computers, at, nova_model::AWAY);
    }

    /// The line broke, and nobody knows yet whether that computer is away.
    pub fn breaks(&mut self, computers: &mut [Engine], at: usize) {
        self.ends(computers, at, nova_model::COMING);
    }

    fn ends(&mut self, computers: &mut [Engine], at: usize, words: &str) {
        let link = &mut self.links[at];
        if let Some(line) = link.at.take() {
            computers[at].lines.remove(&line);
        }
        if !link.away {
            link.away = true;
            link.old.clear();
            // The link says this only once, and here the window hears nothing of that but the end of the line.
            link.gets.retain(|(_, get)| !get.is_once());
            self.desk.time(self.now);
            let road = self.road(at);
            self.desk.hear(&road, Down::Bye { words: words.into() });
        }
    }

    /// The program throws its link away and makes a new one, which knows nothing.
    pub fn link_anew(&mut self, computers: &mut [Engine], at: usize) {
        self.cut(computers, at);
        self.links[at] = Link { away: true, ..Link::default() };
        let road = self.road(at);
        self.desk.link(&road);
    }

    /// Lets everything arrive.
    pub fn settle(&mut self, computers: &mut [Engine], rng: &mut Rng) {
        for _ in 0..100_000 {
            self.act(computers);
            let mut more = false;
            for at in 0..self.links.len() {
                more |= self.step(computers, at, rng);
            }
            if !more {
                return;
            }
        }
        panic!("it never comes to rest");
    }
}
