//! What is at the left, at the top and in Control: every computer's threads as one list.
//!
//! **A calm order.** Threads stand newest first. While the pointer is over the list (`hold`) no row moves: what is new
//! waits at the bottom, and the order is made again when the pointer leaves. Tabs never move by themselves.

use crate::{
    Absent, Desk, HERE, Reach, SWARM, Shape, Show, Sign,
    chat::Chat,
    has_items,
    held::{is_awake, put_away},
    places::{Strip, Tab, TabId, View},
    short, words,
};
use nova_model::{
    AskKind, Decided, Decision, DecisionId, Does, ErrandId, Fares, InRow, Kind, Mark, Memory, Ms, Profile, Row, Stands,
    Thing, ThingId, Work, Workspace, WorkspaceId, computer, files,
};
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct List {
    /// In no tab, and not settled or still at work.
    pub(crate) threads: Vec<ThingId>,
    settled: Arc<Vec<ThingId>>,
    /// What those were made of.
    calm: Calm,
    /// `held::Turns` at which the places were made.
    kin: u64,
    pub hold: bool,
    /// Something is in the hand, wherever that is.
    pub hand: bool,
    /// How many threads each one started that work now.
    helpers: HashMap<ThingId, u32>,
    /// Of each that helps its place among those that ever helped the same session.
    pub places: Arc<HashMap<ThingId, usize>>,
    /// How many of those that help one need the person, and how many failed and nobody has said yet what now.
    trouble: HashMap<ThingId, [u32; 2]>,
    needs: Vec<Need>,
    /// What was put away, the first that comes back first.
    away: Vec<(Ms, Need)>,
    /// When the first of the messages that others change has heard nothing of them for too long.
    changing: Option<Ms>,
    /// The pointer is over what needs the person: nothing moves away from under it.
    still: bool,
    running: Vec<ThingId>,
}

/// All that the list of the settled ones follows from. While it is the same, so is that, and nobody goes through them.
#[derive(Clone, Default, PartialEq)]
struct Calm {
    turn: u64,
    open: BTreeSet<ThingId>,
    novas: Vec<Option<ThingId>>,
    /// They stand among the others until nobody has their hands on anything.
    goes: BTreeSet<ThingId>,
    /// Whether the session of a helper is gone when it is in no list.
    said: bool,
}

/// Something that waits for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Need {
    Decision(DecisionId),
    /// A thread with a question.
    Asks(ThingId),
    /// An errand of Nova that waits for an answer. The answer is said to Nova.
    Errand(ErrandId),
    /// A message there waits because somebody was changing it, in a window that is gone.
    Waits(ThingId),
    /// Words that were typed for a thread that is gone.
    Typed(ThingId),
}

/// A tab on top, and at the left under Open.
#[derive(Clone, Debug, PartialEq)]
pub struct Open<'a> {
    pub id: TabId,
    /// Which side of the divider.
    pub strip: Strip,
    /// What it is called after: the first agent in it, or the first page.
    pub main: View,
    pub look: Look<'a>,
    /// What it says: one or two telling words of what a session is called, of others the name.
    pub short: Cow<'a, str>,
    /// Something in it, the mark of the first one aside.
    pub needs_you: bool,
    pub here: bool,
    /// The number that goes there with Ctrl.
    pub key: Option<u8>,
    /// What stands under it at the left, when that is more than one thing.
    pub inside: Vec<View>,
}

/// A folder to work in. It is a quiet word on a thread and nothing more.
#[derive(Clone, Debug, PartialEq)]
pub struct Project<'a> {
    pub id: WorkspaceId,
    pub name: &'a str,
    /// The same as a person reads it: also where they work in no project there is one.
    pub reads: &'a str,
    pub folder: Option<&'a str>,
    /// Which computer it is on, when there are several.
    pub computer: Option<&'a str>,
    pub away: bool,
}

/// The one that is made by itself is no project to anybody.
pub(crate) fn called(space: &Workspace) -> &str {
    if space.folder.is_none() && space.name == words::FIRST_SPACE { words::NO_PROJECT } else { &space.name }
}

/// A test run or a long search says nothing for a while, too.
const STILL: Ms = 15 * 60_000;

/// A sentence that later threads get to see, and the computer that keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence<'a> {
    it: &'a Memory,
    pub at: usize,
    pub computer: Option<&'a str>,
}

impl<'a> Sentence<'a> {
    /// The folder that it is about, for as long as the desk has it.
    pub(crate) fn folder_words(&self) -> Option<&'a str> {
        self.it.folder.as_deref()
    }
}

impl std::ops::Deref for Sentence<'_> {
    type Target = Memory;

    fn deref(&self) -> &Memory {
        self.it
    }
}

/// One thing at the left: its name, and what is happening in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry<'a> {
    pub id: ThingId,
    pub kind: &'a Kind,
    pub name: &'a str,
    pub line: String,
    pub sign: Sign,
    /// When something came last. How long ago that is changes by itself, so whoever shows it counts.
    pub touched: Ms,
    pub away: bool,
    /// Which computer that is, for its sign.
    pub absent: Option<Absent>,
    /// It worked when its computer was seen last, which was then, and nobody knows whether it still does.
    pub seen: Option<Ms>,
    /// The project or the folder that its agent works in, by its name.
    pub project: &'a str,
    /// The same as a person reads it: also where they work in no project there is one.
    pub reads: &'a str,
    /// Which computer it is on, when there are several.
    pub computer: Option<&'a str>,
    /// The same, always, and whether that is a laptop.
    pub on: &'a str,
    /// In at most ten letters.
    pub nick: String,
    pub laptop: bool,
    /// What it is, for its sign.
    pub made: computer::Kind,
    /// Since when it works on what it is at.
    pub since: Option<Ms>,
    /// The person stopped it, and nothing was said there since.
    pub halted: bool,
    /// It stands at the limit of its plan: when it goes on, "Until 9:40", or the word for that when nobody knows or it is far.
    pub limit: Option<String>,
    /// When that is over, and the words for it until then. They change by themselves too.
    pub until: Option<(Ms, String)>,
    /// Its turn is over, and it waits for this: "Waits for Explore". Empty for one that does not.
    pub waits: String,
    /// Nobody writes here any more: "Went on at Desk". Empty for every other one.
    pub left: String,
}

impl Entry<'_> {
    /// How it stands, in the word at the end of its row. Empty: a time says it.
    pub fn stands(&self, sign: Sign) -> &str {
        match sign {
            Sign::Works(_) => "",
            Sign::New => "Done",
            Sign::Limit => self.limit.as_deref().unwrap_or_default(),
            Sign::Waits => &self.waits,
            Sign::NeedsYou | Sign::Stopped => words::sign(sign),
            Sign::None | Sign::Seen if self.seen.is_some() => self.absent.as_ref().map_or(words::AWAY, Absent::word),
            Sign::None | Sign::Seen => {
                if self.halted {
                    nova_model::STOPPED
                } else {
                    ""
                }
            }
        }
    }
}

/// What a session needs the person for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaitsFor<'a> {
    /// In two or three words. Empty as long as its question is on its way here.
    pub short: &'static str,
    /// The question.
    pub text: &'a str,
    /// All of what it wants to do, when it asks for leave.
    pub wants: &'a str,
}

/// What something is called, its mark, and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Look<'a> {
    pub name: &'a str,
    pub sign: Sign,
    pub kind: Option<&'a Kind>,
}

impl Computer<'_> {
    /// Behind its name, when nothing comes from there.
    pub fn is_gone(&self) -> &'static str {
        words::is_gone(self.words == words::SILENT)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Computer<'a> {
    /// Its own name, also of the one that the person sits at: it is called the same on all of them.
    pub name: &'a str,
    pub laptop: bool,
    /// What it is, for its sign.
    pub made: computer::Kind,
    /// The Nova that ran there when it was last here. Nothing: it never was. See `nova_model::beside`.
    pub version: Option<&'a str>,
    /// It answered, and its Nova and this one no longer speak the same words.
    pub strange: bool,
    pub road: Option<&'a str>,
    pub reach: Reach,
    /// Why it is not here, or when it was.
    pub words: String,
    /// When it was last here.
    pub seen: Ms,
    /// Somebody else's: only one thread of theirs is here, and the name is the person's.
    pub room: bool,
}

pub(crate) struct FarOn<'a> {
    pub name: &'a str,
    pub laptop: bool,
    pub made: computer::Kind,
    pub nick: String,
}

impl List {
    pub fn asks(&self) -> impl Iterator<Item = ThingId> {
        let asks = self.needs.iter().filter_map(|need| if let Need::Asks(thing) = need { Some(*thing) } else { None });
        asks.chain(self.away.iter().filter_map(|(_, it)| if let Need::Asks(thing) = it { Some(*thing) } else { None }))
    }
}

/// It is at work, or waits for something that it began: whom it helps waits for it.
fn goes_on(thing: &Thing, now: Ms) -> bool {
    matches!(thing.mark, Mark::Working { .. }) || thing.fares(now) == Fares::Waits
}

/// The person stopped it, and nothing was said there since.
fn halted(thing: &Thing) -> bool {
    matches!(thing.mark, Mark::Idle | Mark::Seen) && thing.line == nova_model::STOPPED
}

impl Desk {
    pub(crate) fn sign(&self, thing: &Thing, away: bool) -> Sign {
        let runs = thing.waits() || self.list.helpers.contains_key(&thing.id);
        match thing.mark {
            // Nova's own talk is never one of these: its errands have a place of their own.
            Mark::Idle | Mark::Fresh | Mark::Seen
                if runs && !away && !thing.settled && !halted(thing) && !self.is_nova(thing.id) =>
            {
                Sign::Waits
            }
            Mark::Idle => Sign::None,
            // Nobody knows whether it still does.
            Mark::Working { .. } if away => Sign::None,
            Mark::Working { .. } if self.list.helpers.contains_key(&thing.id) => Sign::Works(Shape::Helpers),
            // Nobody works there, and that can be so for days.
            Mark::Working { .. } if thing.waits_for_plan() => Sign::Limit,
            Mark::Working { work, .. } => Sign::Works(match work {
                Work::Think => Shape::Think,
                Work::Read => Shape::Read,
                Work::Write => Shape::Write,
                Work::Run => Shape::Run,
                Work::Help => Shape::Helpers,
            }),
            Mark::Asks => Sign::NeedsYou,
            Mark::Fresh => Sign::New,
            Mark::Seen => Sign::Seen,
            Mark::Stopped if thing.stands(Ms::MIN) == Fares::Aside => Sign::None,
            Mark::Stopped if thing.limit.is_some() => Sign::Limit,
            Mark::Stopped => Sign::Stopped,
        }
    }

    /// It stands at a limit, and the person can do something about that: the time is over, another agent is signed in
    /// that has something left, or only this one model is used up.
    pub(crate) fn past_limit(&self, thing: &Thing) -> bool {
        let Some(limit) = thing.limit else { return false };
        let used = self.host_of(thing.id.0).map_or(vec![], |h| self.plans_at(h));
        let full = |agent: &str, model: bool| {
            used.iter()
                .filter(|it| it.agent == agent)
                .flat_map(|it| &it.spans)
                .any(|it| it.percent >= 100 && it.model.is_empty() != model)
        };
        let agent = self.pick_of(thing.id).map(|it| it.agent).unwrap_or_default();
        let now = self.host_of(thing.id.0).map_or(agent.clone(), |h| self.in_use(h, &agent));
        limit.until.is_some_and(|until| until <= self.now)
            || full(&now, true) && !full(&now, false)
            // The person has another account in use since.
            || thing.account.as_ref().is_some_and(|it| *it != now) && !full(&now, false)
            || !self.others_at(thing.id).is_empty()
    }

    /// Why nothing comes from there.
    pub(crate) fn who_is_away(&self, h: usize) -> &'static str {
        match &self.hosts[h] {
            it if it.road.as_deref() == Some(HERE) => words::ENGINE_AWAY,
            it if it.trouble == words::SILENT => words::COMPUTER_SILENT,
            _ => words::COMPUTER_AWAY,
        }
    }

    /// The same of the one that this is on.
    pub fn away_from(&self, thing: ThingId) -> &'static str {
        self.host_of(thing.0).map_or(words::COMPUTER_AWAY, |h| self.who_is_away(h))
    }

    pub(crate) fn away(&self, h: usize) -> bool {
        self.hosts[h].reach == Reach::Away
    }

    /// What stands in the row with this id, when it is of this kind.
    pub(crate) fn one<T: InRow>(&self, id: Uuid) -> Option<&T> {
        T::seen(&self.rows.get(&id)?.row)
    }

    /// All of one kind, each with the place of its computer.
    pub(crate) fn all<'a, T: InRow + 'a>(&'a self) -> impl Iterator<Item = (&'a T, usize)> {
        self.rows.every()
    }

    pub fn thing(&self, id: ThingId) -> Option<&Thing> {
        self.one(id.0)
    }

    pub fn things(&self) -> impl Iterator<Item = &Thing> {
        self.all().map(|it| it.0)
    }

    /// Whatever is not settled, or works or asks all the same.
    pub fn awake(&self) -> impl Iterator<Item = &Thing> {
        self.rows.awake()
    }

    /// Pages that an agent opened and may need now, whether anybody sees them or not.
    pub fn pages_at_work(&self) -> impl Iterator<Item = ThingId> {
        self.rows.pages().filter(|t| self.agent_page_at_work(t)).map(|t| t.id)
    }

    /// Detaching a tab keeps its original agent. A late popup has only the session it was attached to.
    pub(crate) fn agent_page_at_work(&self, t: &Thing) -> bool {
        matches!(t.kind, Kind::Page { profile: Profile::Agents, .. })
            && !t.settled
            && t.from.or(t.with).and_then(|id| self.thing(id)).is_some_and(|it| it.busy())
    }

    /// The person's own pages that stand in no tab, the last one first.
    pub fn closed_pages(&self) -> impl Iterator<Item = &Thing> {
        let mine = |t: &&Thing| matches!(t.kind, Kind::Page { profile: Profile::Mine, .. });
        let away = |t: &&Thing| self.places.tab_of(View::Thing(t.id)).is_none();
        let mut all: Vec<_> = self.rows.pages().filter(mine).filter(away).collect();
        all.sort_unstable_by_key(|t| (Reverse(t.touched), t.id));
        all.into_iter()
    }

    /// All that stands in a tab of this window, also in a side that is hidden.
    pub fn in_tabs(&self) -> Vec<View> {
        self.places.tabs.iter().flat_map(Tab::views).collect()
    }

    /// The person's own pages that stand in a tab.
    pub fn open_pages(&self) -> impl Iterator<Item = &Thing> {
        let mine = |t: &&Thing| matches!(t.kind, Kind::Page { profile: Profile::Mine, .. });
        self.rows.pages().filter(mine).filter(|t| self.places.tab_of(View::Thing(t.id)).is_some())
    }

    /// What is remembered: first what is about everything, then folder by folder, the newest first in each.
    pub fn memories(&self) -> Vec<Sentence<'_>> {
        let mut all: Vec<(usize, &Memory)> =
            self.sentences().into_values().filter(|(_, it)| !it.gone() && !it.own()).collect();
        // What is about everything is on all computers, so it stands nowhere else when another one had a use for it.
        all.sort_unstable_by_key(|(h, it)| (it.folder.as_ref().map(|it| (it, *h)), Reverse(it.made), it.id));
        all.into_iter().map(|(at, it)| Sentence { it, at, computer: self.computer_of(at) }).collect()
    }

    /// One of them, without a look at the others.
    pub fn sentence_of(&self, id: nova_model::MemoryId) -> Option<Sentence<'_>> {
        self.sentence(id).map(|(at, it)| Sentence { it, at, computer: self.computer_of(at) })
    }

    pub fn decision(&self, id: DecisionId) -> Option<&Decision> {
        self.one(id.0)
    }

    /// What this answer to it does.
    pub fn way(&self, id: DecisionId, choice: u32) -> Option<&Does> {
        self.decision(id)?.choices.get(choice as usize).map(|way| &way.does)
    }

    /// The projects a thread can be in, as they were made.
    pub fn projects<'a>(&'a self) -> Vec<Project<'a>> {
        let mut all: Vec<(&Workspace, usize)> = self.all().collect();
        all.retain(|(space, h)| !space.closed && !self.hosts[*h].room());
        all.sort_unstable_by_key(|(space, _)| (space.made, space.id));
        all.into_iter().map(|(space, h)| self.as_project(space, h)).collect()
    }

    pub(crate) fn as_project<'a>(&'a self, space: &'a Workspace, h: usize) -> Project<'a> {
        let (folder, computer) = (space.folder.as_deref(), self.computer_of(h));
        Project { id: space.id, name: called(space), reads: &space.name, folder, computer, away: self.away(h) }
    }

    /// The one of them that this is.
    pub fn project(&self, id: WorkspaceId) -> Option<Project<'_>> {
        let (space, h) = self.space(id).filter(|(space, h)| !space.closed && !self.hosts[*h].room())?;
        Some(self.as_project(space, h))
    }

    /// The project of this folder on that computer.
    pub(crate) fn project_in(&self, h: usize, folder: &str) -> Option<Project<'_>> {
        let is = |space: &Workspace| !space.closed && space.folder.as_deref().is_some_and(|it| files::same(it, folder));
        let here = self.all().filter(|(space, at)| *at == h && !self.hosts[h].room() && is(space));
        here.min_by_key(|(space, _)| (space.made, space.id)).map(|(space, h)| self.as_project(space, h))
    }

    /// Where its agent works when that is not its project: the project of that folder, if there is one, and what it is
    /// called.
    pub fn elsewhere(&self, id: ThingId) -> Option<(Option<WorkspaceId>, &str)> {
        let it = self.thing(id)?;
        let folder = it.works.as_deref()?;
        match self.project_in(self.host_of(id.0)?, folder) {
            Some(p) => (p.id != it.workspace).then_some((Some(p.id), p.name)),
            None => Some((None, files::names(folder).next()?)),
        }
    }

    /// The project that this is in.
    pub fn project_at(&self, id: ThingId) -> Option<Project<'_>> {
        self.project(self.thing(id)?.workspace)
    }

    pub(crate) fn space(&self, id: WorkspaceId) -> Option<(&Workspace, usize)> {
        Some((self.one(id.0)?, self.rows.get(&id.0)?.h))
    }

    /// What it is called, when there are several.
    pub fn computer_of(&self, h: usize) -> Option<&str> {
        let several = h > 0 || self.hosts.iter().filter(|h| h.id.is_some()).count() > 1;
        several.then(|| &*self.hosts[h].called)
    }

    /// When the last independent page leaves a split, a session left there has no place in the list of pages.
    pub(crate) fn two_sides(&mut self) {
        for at in 0..self.places.tabs.len() {
            let tab = &self.places.tabs[at];
            if tab.strip != Strip::Browser {
                continue;
            }
            let other = tab.first_plain(&|v| self.talk_in(v).is_none());
            if other.is_none() && tab.first_plain(&|_| true).is_some() {
                self.places.tabs[at].strip = Strip::Agent;
            }
        }
        self.places.tabs.sort_by_key(|tab| tab.strip == Strip::Browser);
        self.stand_together();
    }

    /// The one in this tab that it is called after.
    pub fn names(&self, tab: &Tab) -> View {
        let is_page =
            |v: View| v.thing().and_then(|t| self.thing(t)).is_some_and(|t| matches!(t.kind, Kind::Page { .. }));
        let inside = tab.views();
        let fits = |v: View| matches!(v, View::Thing(_)) && is_page(v) == (tab.strip == Strip::Browser);
        // A session dragged to the left can have pages of its own before the browser page.
        let main = match tab.strip {
            Strip::Browser if inside.len() > 1 => tab.first_plain(&fits),
            _ => inside.iter().copied().find(|v| fits(*v)),
        };
        main.unwrap_or(inside[0])
    }

    /// The strip on top, in the order the person gave it.
    pub fn tabs(&self) -> Vec<Open<'_>> {
        let one = |(at, tab): (usize, &Tab)| {
            let (inside, main) = (tab.views(), self.names(tab));
            // Nova beside a talk says so itself: the talk needs nobody because of it.
            let looks = |v: &View| v.thing() != self.nova() && self.look(*v).sign == Sign::NeedsYou;
            let look = self.look(main);
            let short = match look.kind {
                Some(Kind::Thread { .. }) => short::name(look.name).into(),
                Some(Kind::Page { url, .. }) => short::page(look.name, url).into(),
                _ => look.name.into(),
            };
            Open {
                id: tab.id,
                strip: tab.strip,
                main,
                look,
                short,
                needs_you: inside.iter().any(looks),
                here: self.places.now == Some(tab.id),
                key: u8::try_from(at + 1).ok().filter(|n| *n < 10),
                inside: if inside.len() > 1 { inside } else { vec![] },
            }
        };
        self.places.tabs.iter().filter(|t| !self.is_novas(t)).enumerate().map(one).collect()
    }

    /// What the person put away: the sessions that are settled. A tab that is closed is only closed, and the small arrow at
    /// the tabs has it. A settled one stays here while it is open to be read. What was put away last is first.
    pub fn put_by(&self) -> Vec<ThingId> {
        let mut all: Vec<ThingId> = self.all_put_by().collect();
        all.sort_by_key(|id| self.thing(*id).map(put_away));
        all
    }

    /// How many that are. Their order takes most of the time, and is only asked for when they show.
    pub fn many_put_by(&self) -> usize {
        self.all_put_by().count()
    }

    /// Helpers stay in their parent's history. Nova starts sessions for the person,
    /// and neither Nova nor a page has a helper list to bring them back from.
    pub fn settled_on_its_own(&self, it: &Thing) -> bool {
        if !it.settled || it.inside {
            return false;
        }
        let Some(parent) = it.from.filter(|_| it.is_thread()) else { return true };
        let own = match self.thing(parent) {
            Some(parent) => !parent.is_thread(),
            // Its session was deleted, or is at a computer that has not said yet what it has.
            None => self.each_said(),
        };
        own || self.is_nova(parent)
    }

    /// Each computer on which that session could be has said once what it has.
    pub(crate) fn each_said(&self) -> bool {
        self.hosts.iter().all(|it| it.said_all() || !it.may_say())
    }

    fn all_put_by(&self) -> impl Iterator<Item = ThingId> {
        let open = self.places.tabs.iter().flat_map(Tab::views).filter_map(|v| self.talk_in(v));
        let read = open.filter(|id| self.thing(*id).is_some_and(|t| t.is_thread() && self.settled_on_its_own(t)));
        self.list.settled.iter().copied().chain(read)
    }

    /// Everything in no tab that is not settled, newest first. What still works stays here also when it is.
    pub fn threads(&self) -> &[ThingId] {
        &self.list.threads
    }

    /// What the person is done with, newest first. A new word in it brings it back.
    pub fn settled(&self) -> &[ThingId] {
        &self.list.settled
    }

    /// Its computer is away, or the one on which what stands here only as a copy works.
    pub(crate) fn nobody_hears(&self, it: &Thing, h: usize) -> bool {
        self.away(h) || it.on.as_ref().is_some_and(|on| on.away.is_some())
    }

    /// How it stands, without all that `entry` says besides.
    pub fn sign_of(&self, id: ThingId) -> Option<Sign> {
        let (thing, h) = (self.thing(id)?, self.rows.get(&id.0)?.h);
        Some(self.sign(thing, self.nobody_hears(thing, h)))
    }

    /// The other computer on which it works, when what stands here is a copy.
    pub(crate) fn works_on<'a>(&'a self, it: &'a Thing) -> Option<FarOn<'a>> {
        let on = it.on.as_deref()?;
        // As this window calls it, when it knows it too.
        if let Some(h) = self.hosts.iter().position(|it| it.id == Some(on.host.id)) {
            let Computer { name, laptop, made, .. } = self.computer(h);
            return Some(FarOn { name, laptop, made, nick: self.nick(h) });
        }
        let nova_model::Host { name, system, laptop, made, .. } = &on.host;
        Some(FarOn {
            name,
            laptop: *laptop,
            made: made.unwrap_or_else(|| computer::kind(name, *laptop)),
            nick: on.nick.clone().unwrap_or_else(|| computer::word(name, system, *laptop)),
        })
    }

    pub fn entry(&self, id: ThingId) -> Option<Entry<'_>> {
        let (thing, h) = (self.thing(id)?, self.rows.get(&id.0)?.h);
        let away = self.nobody_hears(thing, h);
        let absent = self.absent_from(id);
        let left = self.left_for(thing);
        let line = if !left.is_empty() {
            left.clone()
        } else if away && self.waits_to_go(id) {
            words::waits_for(self.hosts[h].called())
        } else if away && matches!(thing.mark, Mark::Working { .. }) {
            absent.as_ref().map_or(words::AWAY, Absent::word).into()
        } else if self.shows_draft(thing) {
            words::DRAFT.into()
        } else if self.stopping(id) {
            words::STOPPING.into()
        } else {
            self.helped_line(thing).unwrap_or_else(|| thing.line.clone())
        };
        let (project, reads) = match thing.from {
            Some(from) if self.is_nova(from) && thing.is_thread() => (words::WORKER, words::WORKER),
            _ => self.elsewhere(id).map_or_else(|| self.folder_names(thing), |it| (it.1, it.1)),
        };
        // Nobody has to be told of the one they sit at.
        let computer = self.computer_of(h).filter(|_| self.hosts[h].road.as_deref() != Some(HERE));
        let far = self.works_on(thing);
        let computer = far.as_ref().map(|it| it.name).or(computer);
        let (kind, sign) = (&thing.kind, self.sign(thing, away));
        let since = thing.times.works_since().filter(|_| !away);
        let since = since.filter(|_| matches!(sign, Sign::Works(_)));
        let halted = halted(thing);
        let until = thing.limit.and_then(|it| it.until).filter(|_| sign == Sign::Limit);
        let until = until.map(|at| (at, format!("Until {}", words::hour(at + self.ahead))));
        let limit = (sign == Sign::Limit).then(|| match &until {
            // As it is now. Who shows it for longer has `until`, and `due` wakes the desk when that has come.
            Some((at, says)) => {
                let ms = self.now - at;
                words::limit(ms, says)
            }
            None => words::sign(sign).into(),
        });
        let Computer { name, laptop, made, .. } = self.computer(h);
        let its = || FarOn { name, laptop, made, nick: self.nick(h) };
        let seen = thing.on.as_ref().and_then(|it| it.away).unwrap_or(self.hosts[h].seen);
        let FarOn { name: on, laptop, made, nick } = far.unwrap_or_else(its);
        let name = &*thing.name;
        Some(Entry {
            id,
            kind,
            name,
            line,
            sign,
            touched: thing.touched,
            away,
            absent,
            seen: (away && matches!(thing.mark, Mark::Working { .. })).then_some(seen),
            project,
            reads,
            computer,
            on,
            laptop,
            made,
            since,
            halted,
            limit,
            until,
            waits: if sign == Sign::Waits { self.waits_on(thing) } else { String::new() },
            left,
            nick,
        })
    }

    /// Whom or what it waits for while it does nothing itself.
    pub(crate) fn waits_on(&self, thing: &Thing) -> String {
        let goes_on = |it: &&Thing| it.from == Some(thing.id) && goes_on(it, self.now);
        let mut helpers = self.rows.kin(thing.id).filter(goes_on);
        match (helpers.next(), helpers.count()) {
            (Some(one), 0) => return words::waits_for_it(&one.name),
            (Some(_), more) => return words::waits_for_it(&words::many(more + 1, "helper", "helpers")),
            _ => {}
        }
        let behind = thing.background.as_ref().filter(|it| !it.serves);
        let names = behind.map_or(&thing.commands, |it| &it.names);
        let count = behind.map_or(names.len(), |it| it.count);
        match &names[..] {
            _ if count > 1 => words::waits_for_it(&words::many(count, "command", "commands")),
            [name] if crate::deeds::is_a_name(name) => words::waits_for_it(&nova_model::shown_command(name)),
            _ => words::waits_for_it("a command"),
        }
    }

    /// Its helpers are at work and it waits for them: how many, and what the newest of them does.
    fn helped_line(&self, thing: &Thing) -> Option<String> {
        let count = self.helpers(thing.id) as usize;
        let own = match thing.mark {
            Mark::Working { work } => work != Work::Help && !words::says_nothing(&thing.line),
            Mark::Idle | Mark::Fresh | Mark::Seen => halted(thing),
            Mark::Asks | Mark::Stopped => true,
        };
        if count == 0 || own || self.is_nova(thing.id) {
            return None;
        }
        let newest = self
            .rows
            .kin(thing.id)
            .filter(|it| it.from == Some(thing.id) && matches!(it.mark, Mark::Working { .. }))
            .max_by_key(|it| (it.touched, it.id));
        // Of a swarm the newest is another one with each look.
        let does = newest
            .map(|it| it.line.as_str())
            .filter(|line| count < SWARM && !line.is_empty() && !words::says_nothing(line));
        Some(does.map_or_else(|| words::at_work(count), |does| format!("{}. {does}", words::at_work(count))))
    }

    /// What the person is needed for there, by itself or by one that helps it.
    pub fn waits_for(&self, id: ThingId) -> Option<WaitsFor<'_>> {
        let asks = |it: &&Thing| it.mark == Mark::Asks;
        // Most visible rows have nobody asking. Check the index before walking the other sessions.
        let it = self.thing(id).filter(asks).or_else(|| {
            if !self.waits(id) {
                return None;
            }
            self.rows.kin(id).filter(|it| it.from == Some(id)).find(asks)
        })?;
        if let Some((_, ask)) = self.open_asks(it.id).next() {
            let wants = if let AskKind::Permission { target, .. } = &ask.kind { target } else { "" };
            return Some(WaitsFor { short: words::waits_for_you(ask), text: &ask.text, wants });
        }
        let known = !has_items(&it.kind) || self.is_all_here(it.id);
        Some(WaitsFor { short: if known { words::A_QUESTION } else { "" }, text: &it.line, wants: "" })
    }

    /// The person typed there and did not send it, and there is nothing else to say. In front of them the box says it.
    fn shows_draft(&self, it: &Thing) -> bool {
        matches!(it.mark, Mark::Idle | Mark::Seen)
            && has_items(&it.kind)
            && self.has_draft(it.id)
            && !self.in_sight().contains(&View::Thing(it.id))
    }

    pub fn look(&self, view: View) -> Look<'_> {
        let of =
            |id: ThingId| self.thing(id).map(|t| (t, self.rows.get(&id.0).is_some_and(|r| self.nobody_hears(t, r.h))));
        let plain = |name| Look { name, sign: Sign::None, kind: None };
        match view {
            View::Control if self.list.needs.is_empty() => plain(words::CONTROL),
            View::Control => Look { name: words::CONTROL, sign: Sign::NeedsYou, kind: None },
            View::New(_) => plain(words::NEW),
            View::Usage => plain(words::USAGE),
            View::Connections => plain(words::CONNECTIONS),
            View::Vault => plain(words::VAULT),
            View::Plan(_) => plain(words::PLAN),
            View::Changes(_) => plain(words::CHANGES),
            View::Windows(_) => plain(words::WINDOWS),
            View::Trace(_) => plain(words::TRACE),
            View::Helpers(_) => plain(words::HELPERS),
            View::Inbox(_) => plain(words::CONTROL),
            View::Allow(id) => plain(self.server(id).map_or(words::SIGN_IN, |it| &it.name)),
            View::Thing(id) => match of(id) {
                Some((t, away)) => Look { name: &t.name, sign: self.sign(t, away), kind: Some(&t.kind) },
                None => plain(words::GONE_TAB),
            },
        }
    }

    /// Every computer this window knows, in the order it met them.
    pub fn computers(&self) -> Vec<Computer<'_>> {
        (0..self.hosts.len()).filter(|h| !self.hosts[*h].over).map(|h| self.computer(h)).collect()
    }

    pub(crate) fn computer(&self, at: usize) -> Computer<'_> {
        let h = &self.hosts[at];
        let words = match h.reach {
            Reach::Here if self.rows.is_odd(at) => words::NEWER_ROWS.into(),
            Reach::Here | Reach::Coming => String::new(),
            Reach::Away if !h.trouble.is_empty() => h.trouble.clone(),
            Reach::Away => words::AWAY.into(),
        };
        // Not before its list is whole: until then what shows is from last time.
        let reach = if h.reach == Reach::Here && !h.listed() { Reach::Coming } else { h.reach };
        // Until it answered for the first time it has only the name of its road.
        let unknown = h.id.is_none() && h.road.as_deref() == Some(HERE);
        let name = if unknown { words::THIS_COMPUTER } else { &h.called };
        let made = h.made.unwrap_or_else(|| computer::kind(&h.name, h.laptop));
        Computer {
            name,
            laptop: h.laptop,
            made,
            version: (!h.version.is_empty()).then_some(&*h.version),
            strange: h.reach == Reach::Away && h.trouble == nova_model::STRANGE,
            road: h.road.as_deref(),
            reach,
            words,
            seen: h.seen,
            room: h.room(),
        }
    }

    /// What waits for the person: what holds up most work first, then what has waited longest.
    pub fn needs(&self) -> &[Need] {
        &self.list.needs
    }

    /// What the person put away, and until when.
    pub fn put_away(&self) -> &[(Ms, Need)] {
        &self.list.away
    }

    /// The pointer came over what needs the person or left it.
    pub fn hold_needs(&mut self, still: bool) {
        self.stale |= std::mem::replace(&mut self.list.still, still) != still;
    }

    /// When something is to be written, comes back or is asked again. Say the time and call `take` then.
    pub fn due(&self) -> Option<Ms> {
        let asks = (0..self.hosts.len()).filter_map(|h| self.asks_again(h));
        let held = self.held_until();
        self.drafts_due()
            .into_iter()
            .chain(held)
            .chain(self.tidies_next())
            .chain(self.edits_due())
            .chain(self.stops_due())
            .chain(self.missed_due())
            .chain(self.escape_due())
            .chain(self.goes_in_due())
            .chain(self.lets_go_next())
            .chain(self.list.away.first().map(|(until, _)| *until))
            .chain(asks)
            .chain(self.groups.opens)
            .chain(self.chats.iter().filter_map(Chat::next_hour))
            .chain(self.list.changing)
            .chain(self.rooms_due())
            .chain(self.comes_until())
            .min()
    }

    /// The time went on.
    pub(crate) fn comes_back(&mut self) {
        self.stale |= self.list.away.first().is_some_and(|(until, _)| *until <= self.now)
            || self.list.changing.is_some_and(|until| until <= self.now);
    }

    /// How many threads that this one started work now.
    pub fn helpers(&self, thing: ThingId) -> u32 {
        self.list.helpers.get(&thing).copied().unwrap_or(0)
    }

    /// Whether one of those that this one started waits for an answer of the person.
    pub(crate) fn helper_asks(&self, thing: ThingId) -> bool {
        self.list.trouble.get(&thing).is_some_and(|it| it[0] > 0)
    }

    /// Everybody whose helpers are at work.
    pub(crate) fn has_helpers(&self) -> impl Iterator<Item = ThingId> {
        self.list.helpers.keys().copied()
    }

    /// The same one by one, for their signs: who needs the person, who failed, and who works, each as they were sent.
    pub fn crew(&self, thing: ThingId) -> Vec<(ThingId, Fares)> {
        if self.helpers(thing) == 0 && !self.list.trouble.contains_key(&thing) {
            return vec![];
        }
        let fares = |it: &Thing| match self.troubles(it, thing) {
            Some(0) => Some(Fares::Needs),
            Some(_) => Some(Fares::Stopped { failed: true }),
            None => (is_awake(it) && goes_on(it, self.now)).then_some(Fares::Works),
        };
        let its = self.rows.kin(thing).filter(|it| it.from == Some(thing) && it.is_thread());
        let mut all: Vec<_> = its.filter_map(|it| Some((fares(it)?, it.made, it.id))).collect();
        all.sort_unstable();
        all.into_iter().map(|(fares, _, id)| (id, fares)).collect()
    }

    /// Who helps it, in one word for its line in the list: who needs the person, else who failed, else how many work.
    pub fn who_helps(&self, thing: ThingId) -> String {
        match (self.list.trouble.get(&thing).copied().unwrap_or_default(), self.helpers(thing) as usize) {
            ([1, _], _) => "1 needs you".into(),
            ([needs @ 2..=u32::MAX, _], _) => format!("{needs} need you"),
            ([_, failed @ 1..=u32::MAX], _) => format!("{failed} {}", words::FAILED),
            (_, 0) => String::new(),
            (_, works) => words::many(works, "helper", "helpers"),
        }
    }

    /// Everything that works now, on any computer that is here.
    pub fn running(&self) -> &[ThingId] {
        &self.list.running
    }

    /// Everybody who is there to be managed, helpers too: first who waits for the person, then who works, then the
    /// others, the last one first. What is settled is over, and the main agent has a place of its own.
    pub fn all_agents(&self) -> Vec<ThingId> {
        let rank = |it: &Thing| match it.mark {
            Mark::Asks => 0,
            Mark::Working { .. } => 1,
            _ => 2,
        };
        let mut all: Vec<_> = self.rows.awake().filter(|it| it.is_thread()).collect();
        all.retain(|it| (!it.settled && self.settled_with(it).is_none() || rank(it) < 2) && !self.unlisted(it.id));
        // What a routine did by itself stands with that, once it is done.
        all.retain(|it| rank(it) < 2 || !self.by_itself(it));
        all.sort_unstable_by_key(|it| (rank(it), Reverse(it.touched), it.id));
        all.into_iter().map(|it| it.id).collect()
    }

    /// Since when it stands as it does.
    pub fn since(&self, id: ThingId) -> Option<Ms> {
        let it = self.thing(id)?;
        let now = it.times.last.last().filter(|it| it.until.is_none());
        Some(now.map_or(it.touched, |it| it.from))
    }

    /// For how long a thread that works has said nothing at all, when that is too long. One whose helpers are at work
    /// waits for them, and one that waits for its place or its plan goes by itself.
    pub fn still(&self, id: ThingId) -> Option<Ms> {
        let it = self.thing(id)?;
        let away = self.host_of(id.0).is_some_and(|h| self.nobody_hears(it, h));
        let works =
            matches!(it.mark, Mark::Working { .. }) && !it.waits && !away && !self.list.helpers.contains_key(&id);
        // An older host does not say when it heard something.
        Some(self.now - it.times.heard).filter(|quiet| works && it.times.heard > 0 && *quiet > STILL)
    }

    /// The pointer came over the list or left it, or a menu of one of its rows opened or closed.
    pub fn hold(&mut self, hold: bool) {
        let before = self.stands_still();
        self.list.hold = hold;
        self.keeps_places(before);
        self.stale = true;
    }

    /// Something is in the hand of the person now, or not any more. The pointer over the list counts for itself.
    pub fn in_hand(&mut self, held: bool) {
        let before = self.stands_still();
        self.list.hand = held;
        self.keeps_places(before);
        self.stale = true;
    }

    /// Nothing in the list changes its place.
    pub(crate) fn stands_still(&self) -> bool {
        self.list.hold || self.list.hand
    }

    /// Makes the lists again after something that can change them.
    pub(crate) fn relist(&mut self) {
        let helped = std::mem::take(&mut self.list.helpers);
        let trouble = self.trouble();
        let troubled = std::mem::replace(&mut self.list.trouble, trouble);
        for it in self.rows.awake() {
            if let Some(from) = it.from
                && it.is_thread()
                && goes_on(it, self.now)
            {
                *self.list.helpers.entry(from).or_default() += 1;
            }
        }
        // Whose last helper is done waits for nothing any more, and the list says how many there are.
        let other: Vec<_> = helped
            .keys()
            .chain(self.list.helpers.keys())
            .filter(|it| helped.get(it) != self.list.helpers.get(it))
            .copied()
            .collect();
        other.into_iter().for_each(|it| self.show(Show::Thing(it)));
        let other: Vec<_> = troubled
            .keys()
            .chain(self.list.trouble.keys())
            .filter(|it| troubled.get(it) != self.list.trouble.get(it))
            .copied()
            .collect();
        other.into_iter().for_each(|it| self.show(Show::Thing(it)));
        let new = self.listed();
        let old = std::mem::replace(&mut self.list, new);
        if (&self.list.threads, &self.list.settled) != (&old.threads, &old.settled) {
            self.show(Show::List);
        }
        if (&self.list.needs, &self.list.away, &self.list.running) != (&old.needs, &old.away, &old.running) {
            self.show(Show::Control);
        }
        (self.list.helpers, self.list.trouble) = (old.helpers, old.trouble);
        self.list.places = old.places;
        // Else nobody came, went or helps another one.
        if std::mem::replace(&mut self.list.kin, self.rows.turns().kin) != self.rows.turns().kin {
            self.places_anew();
        }
        debug_assert!(self.rows.fits() && self.lists_fit(), "what is kept beside the rows is not what they say");
    }

    fn places_anew(&mut self) {
        let mut all: Vec<_> =
            self.things().filter(|t| t.is_thread()).filter_map(|t| Some((t.from?, t.made, t.id))).collect();
        all.sort_unstable();
        let places = all
            .chunk_by(|a, b| a.0 == b.0)
            .flat_map(|of| of.iter().enumerate().map(|(place, it)| (it.2, place)))
            .collect();
        if *self.list.places != places {
            self.list.places = Arc::new(places);
        }
    }

    /// Who needs the person is 0, who failed is 1. One that failed counts until the person decided about it or began something
    /// new there.
    fn troubles(&self, it: &Thing, from: ThingId) -> Option<usize> {
        // What else a session began, a page or a terminal, is nobody who helps.
        if !it.is_thread() || self.is_nova(it.id) || self.is_nova(from) {
            return None;
        }
        let new = || {
            let began = || self.thing(from).and_then(|it| it.times.last.last()).map(|it| it.from);
            it.made >= self.chat(from).and_then(Chat::wished).or_else(began).unwrap_or(Ms::MAX)
        };
        match it.fares(Ms::MIN) {
            Fares::Needs if it.mark == Mark::Asks => Some(0),
            Fares::Stopped { failed: true } if it.undecided() && new() => Some(1),
            _ => None,
        }
    }

    fn trouble(&self) -> HashMap<ThingId, [u32; 2]> {
        let mut all: HashMap<ThingId, [u32; 2]> = HashMap::new();
        for it in self.rows.troubled() {
            if let Some(from) = it.from
                && let Some(is) = self.troubles(it, from)
            {
                all.entry(from).or_default()[is] += 1;
            }
        }
        all
    }

    fn listed(&self) -> List {
        let mut list = List {
            hold: self.list.hold,
            hand: self.list.hand,
            still: self.list.still,
            kin: self.list.kin,
            ..List::default()
        };
        let open: HashSet<_> = self.places.tabs.iter().filter(|t| !self.is_novas(t)).flat_map(Tab::views).collect();
        let mut things: Vec<(&Thing, bool)> = vec![];
        // What holds up work comes first, and of that what holds up most of it. Then what has waited longest.
        let mut needs: Vec<(Reverse<usize>, Ms, Need)> = vec![];
        things
            .extend(self.rows.awake().map(|it| (it, self.host_of(it.id.0).is_some_and(|h| self.nobody_hears(it, h)))));
        let goes: Vec<_> =
            self.places.goes.iter().filter_map(|id| self.thing(*id)).filter(|it| self.still_stands(it)).collect();
        things.extend(goes.iter().filter(|it| !crate::held::is_awake(it)).map(|it| (*it, false)));
        for held in self.rows.others() {
            match &held.row {
                Row::Decision(it) if it.state == Decided::Open && it.later.is_some_and(|until| until > self.now) => {
                    list.away.extend(it.later.map(|until| (until, Need::Decision(it.id))));
                }
                Row::Decision(it) if it.state == Decided::Open && !it.came_in() => {
                    let holds = it.about.map_or(0, |(thing, _)| self.frees(thing).len());
                    needs.push((Reverse(usize::from(it.holds) + holds), it.made, Need::Decision(it.id)))
                }
                Row::Errand(it) if matches!(it.state, Stands::Waits(_)) && !self.is_cleared(Need::Errand(it.id)) => {
                    needs.push((Reverse(1), it.touched, Need::Errand(it.id)))
                }
                _ => {}
            }
        }
        things.sort_unstable_by_key(|(t, _)| (Reverse(t.touched), t.id));
        for (thing, away) in things {
            if let Some(until) = self.is_changed_until(thing) {
                if until <= self.now {
                    needs.push((Reverse(0), until, Need::Waits(thing.id)));
                } else {
                    list.changing = Some(list.changing.map_or(until, |it| it.min(until)));
                }
            }
            let sign = self.sign(thing, away);
            match sign {
                Sign::NeedsYou if thing.times.later.is_some_and(|until| until > self.now) => {
                    list.away.extend(thing.times.later.map(|until| (until, Need::Asks(thing.id))));
                }
                Sign::NeedsYou => {
                    // Another question behind it does not move it away from under the person's hand.
                    let since = self.open_asks(thing.id).next().map_or(thing.touched, |(at, _)| at);
                    needs.push((Reverse(1 + self.frees(thing.id).len()), since, Need::Asks(thing.id)));
                }
                Sign::Works(_) if !thing.inside => list.running.push(thing.id),
                _ => {}
            }
            // Nothing that needs the person vanishes unseen: for a run of a routine Nova says it. What still works goes on where it was put.
            let stays = self.still_stands(thing);
            let rests = thing.settled && thing.mark != Mark::Asks && !stays || self.settled_with(thing).is_some();
            let quiet = self.by_itself(thing) || !matches!(sign, Sign::NeedsYou) && self.carrier(thing.id).is_some();
            if !rests && !open.contains(&View::Thing(thing.id)) && !self.unlisted(thing.id) && !quiet {
                list.threads.push(thing.id);
            }
        }
        list.calm = Calm {
            turn: self.rows.turns().settled,
            open: open.iter().filter_map(|it| if let View::Thing(id) = it { Some(*id) } else { None }).collect(),
            novas: self.hosts.iter().map(|it| it.nova).chain([self.nova()]).collect(),
            goes: goes.iter().map(|it| it.id).collect(),
            said: self.each_said(),
        };
        list.settled = if list.calm == self.list.calm {
            self.list.settled.clone()
        } else {
            let there = |it: &&Thing| {
                it.is_thread()
                    && !list.calm.open.contains(&it.id)
                    && !list.calm.goes.contains(&it.id)
                    && !self.unlisted(it.id)
                    && !self.by_itself(it)
                    && self.carrier(it.id).is_none()
                    && self.settled_on_its_own(it)
            };
            Arc::new(self.rows.settled().filter(there).map(|it| it.id).collect())
        };
        if self.stands_still() {
            let place: HashMap<_, _> = self.list.threads.iter().enumerate().map(|(at, id)| (*id, at)).collect();
            list.threads.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));
        }
        for (about, slip) in &self.slips {
            let host = &self.hosts[slip.h];
            let known = host.listed() || host.reach == Reach::Away;
            let shows = self.rows.contains_key(about) || self.places.holds(View::New(ThingId(*about)));
            let need = Need::Typed(ThingId(*about));
            if known && !shows && slip.needs_rescue() && !self.is_cleared(need) {
                needs.push((Reverse(0), slip.acts.last().map_or(0, |s| s.at), need));
            }
        }
        needs.sort_unstable();
        list.needs = needs.into_iter().map(|(.., need)| need).collect();
        if list.still {
            let place: HashMap<_, _> = self.list.needs.iter().enumerate().map(|(at, need)| (*need, at)).collect();
            list.needs.sort_by_key(|need| place.get(need).copied().unwrap_or(usize::MAX));
        }
        list.away.sort_unstable();
        list
    }

    /// Whether the lists that are only made anew after some changes are those that one gets who makes them every time.
    fn lists_fit(&self) -> bool {
        let open: HashSet<_> = self.places.tabs.iter().filter(|t| !self.is_novas(t)).flat_map(Tab::views).collect();
        let mut settled: Vec<_> =
            self.things().filter(|it| it.is_thread() && it.settled && it.mark != Mark::Asks).collect();
        settled.retain(|it| !open.contains(&View::Thing(it.id)) && !self.unlisted(it.id));
        settled.retain(|it| !self.still_stands(it));
        settled.retain(|it| !self.by_itself(it) && self.carrier(it.id).is_none() && self.settled_on_its_own(it));
        settled.sort_unstable_by_key(|it| put_away(it));
        let mut helps: Vec<_> =
            self.things().filter(|t| t.is_thread()).filter_map(|t| Some((t.from?, t.made, t.id))).collect();
        helps.sort_unstable();
        let place = |(at, it): (usize, &(ThingId, Ms, ThingId))| {
            let first = helps[..at].iter().rposition(|other| other.0 != it.0).map_or(0, |last| last + 1);
            (it.2, at - first)
        };
        let places: HashMap<_, _> = helps.iter().enumerate().map(place).collect();
        settled.iter().map(|it| it.id).eq(self.list.settled.iter().copied()) && places == *self.list.places
    }
}
