//! The list at the left, in which each session stands once. On top and in no group what the person pinned. Then groups
//! that fold. The first is Default. Who has a place there goes by how it stands: who waits for them, then who works, what just
//! ended and what is open, then whose last moment with the person was the last. Who is there stays, whatever happens to it, until one is begun
//! or the person shows less. Behind it their own groups. What is too old for Default stands behind those, by the folder it
//! works in.
//!
//! In which order they stand says only when they had their last moment with the person, the newest on top: that one wrote there,
//! or was asked something (decided 131). So nothing that an agent does by itself moves one.
//!
//! Only sessions stand here. What stands beside another session is found in that one, so is a helper as long as the one
//! it helps is here, and both make that one wait when they need the person. A page or a terminal by itself is a tab.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use nova_model::{Act, Kind, Mark, Ms, Thing, ThingId, WorkspaceId};
use serde::{Deserialize, Serialize};

/// A session, and how it is doing.
type Stands<'a> = (&'a Thing, Sign);

use crate::{
    Desk, Need, Show, Sign,
    list::called,
    places::{Fact, View},
    words,
};

/// The sizes that everything can have, in percent.
pub const SIZES: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

const DAY: Ms = 24 * 60 * 60 * 1000;

/// So many sessions stand in Default, more only when more of them wait for the person.
const FEW: usize = 8;
/// So many folders, and those that are open.
const FOLDERS: usize = 6;

/// How much the list says of a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lines {
    /// Its name.
    One,
    /// And where it works.
    #[default]
    Two,
    /// And what it does.
    Three,
}

/// A group behind Default.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub count: usize,
    pub open: bool,
    /// The folder of a computer that it stands for.
    pub project: Option<WorkspaceId>,
    /// The person made it here.
    pub own: bool,
    /// No group: who stands in it helps a session that is not known here. Nobody puts anything into it.
    pub helpers: bool,
    /// How many in it wait for the person, how many failed, and how many work.
    pub asks: u32,
    pub failed: u32,
    pub works: u32,
    /// Those that wait for the person and then those that failed, as they stand there. Nobody goes up for that, so its head
    /// leads to them.
    pub stuck: Vec<ThingId>,
}

/// One line at the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Left {
    /// The head of the first group: how many in it wait for the person, how many failed, how many work, and whether it
    /// is open.
    Default { asks: u32, failed: u32, works: u32, open: bool },
    /// A session in it.
    One(ThingId),
    /// So many more go on there. 0: all of them show, and a press hides them again.
    More(u32),
    /// The head of another one, see `Desk::group`.
    Group(usize),
    /// A session in that.
    In(ThingId),
    /// So many more folders, or 0.
    MoreFolders(u32),
}

#[derive(Default)]
pub(crate) struct Groups {
    all: Vec<Group>,
    /// So many of them stand over Default.
    over: usize,
    /// The names as the person put them, as long as the pointer holds the list: see `heads`.
    hand: Vec<String>,
    /// They just did, and no pointer keeps that waiting.
    pub(crate) moved: bool,
    lines: Vec<Left>,
    waits: HashSet<ThingId>,
    /// Those that stand in a folder, not in Default and in no group of the person.
    old: HashSet<ThingId>,
    /// Those that have a place in Default, also while it is folded.
    shown: HashSet<ThingId>,
    /// Those that the person put somewhere with a press. No pointer keeps them waiting.
    pub(crate) put: HashSet<ThingId>,
    /// They pressed a line that shows more of Default, or all of it again.
    pressed: bool,
    /// What is done and unread, and the one in front as long as the person looks at it.
    results: HashSet<ThingId>,
    /// Sessions in Default, including those behind More or a fold.
    default: u32,
    /// Those of them that `Group::stuck` has of another one.
    stuck: Vec<ThingId>,
    /// Where the end begins that tells a name from another one, see `differ`.
    ends: HashMap<ThingId, usize>,
    /// What stands for each in the slim list, as long as it is slim.
    pub(crate) letters: HashMap<ThingId, String>,
    /// When the first plan opens again, or is so near to it that its row says the hour.
    pub(crate) opens: Option<Ms>,
}

/// What the list knows beside the rows themselves.
#[derive(Default)]
pub(crate) struct Newer {
    /// Nobody has looked yet who has a place beside it.
    begun: HashSet<ThingId>,
    /// Where each stood when the pointer or the keyboard came into the list. Until both are away nothing goes from there.
    stood: HashMap<ThingId, (Ms, Ms, ThingId)>,
}

impl Newer {
    /// Just now, and not in a list that is read as a whole.
    pub(crate) fn hears(&mut self, it: &Thing) {
        if it.is_thread() {
            self.begun.insert(it.id);
        }
    }

    pub(crate) fn forget(&mut self, id: ThingId) {
        self.begun.remove(&id);
    }
}

/// So many that work show at once. Whoever has more of them at work sees the rest with "12 more".
const AT_WORK: usize = 20;
/// So many results that nobody has read stand over what works. Older ones come behind it, or they would hide it.
const RESULTS: usize = 5;

/// So many letters show of a name in any row. Whose names are the same for longer look the same.
const ALIKE: usize = 16;
/// And so many of the end leave the beginning some room.
const END: usize = 12;

/// Whether the line for helpers of sessions that cannot be seen is open. Its words change with the computers.
const UNSEEN: &str = " helpers";

/// The network is of no use to most.
pub(crate) const ASKED_FOR: [Fact; 1] = [Fact::Network];

/// What is settled stands in no group, unless it asks.
fn is_here(t: &Thing) -> bool {
    !t.settled || t.mark == Mark::Asks
}

impl Desk {
    pub fn left(&self) -> &[Left] {
        &self.groups.lines
    }

    /// How many sessions Default has, also while it is folded.
    pub fn in_default(&self) -> u32 {
        self.groups.default
    }

    pub fn group(&self, at: usize) -> Option<&Group> {
        self.groups.all.get(at)
    }

    /// Whether it needs the person, or something that stands in it or helps it does.
    pub fn waits(&self, id: ThingId) -> bool {
        self.groups.waits.contains(&id)
    }

    pub(crate) fn needing(&self) -> impl Iterator<Item = ThingId> {
        self.groups.waits.iter().copied()
    }

    /// Whether it has a line outside the person's groups and the folders: over them, or in Default.
    pub fn is_default(&self, id: ThingId) -> bool {
        self.groups.lines.contains(&Left::One(id))
    }

    /// Those in Default that wait for the person, and then those that failed, as they stand there.
    pub fn stuck_in_default(&self) -> &[ThingId] {
        &self.groups.stuck
    }

    pub fn fold_default(&mut self) {
        self.places.shut ^= true;
        self.groups.pressed = true;
        self.stale = true;
    }

    /// Whether one opened it, also before the list is made anew. No name: Default.
    pub fn is_unfolded(&self, group: Option<&str>) -> bool {
        group.map_or(!self.places.shut, |name| self.places.open.contains(self.fold_of(name)))
    }

    /// Under what is kept whether this one is open.
    fn fold_of<'a>(&self, name: &'a str) -> &'a str {
        if self.groups.all.iter().any(|it| it.helpers && it.name == name) { UNSEEN } else { name }
    }

    /// And the rest of Default.
    pub fn has_more_default(&self) -> bool {
        self.places.more
    }

    /// Opens what it stands in at the left, so that it can be seen there.
    pub fn unfold_to(&mut self, id: ThingId) {
        let Some(it) = self.thing(id).filter(|it| !it.pinned) else { return };
        match it.group.clone() {
            Some(name) => _ = self.places.open.insert(name),
            None if self.helps_unseen(it) => _ = self.places.open.insert(UNSEEN.into()),
            None if self.groups.old.contains(&id) => {
                let name = self.folder_of(it).to_owned();
                self.places.open.insert(name);
            }
            None if self.is_default(id) => return,
            // It has a place there, so nobody has to see all the others for it.
            None if self.groups.shown.contains(&id) => (self.places.shut, self.groups.pressed) = (false, true),
            None => (self.places.more, self.places.shut, self.groups.pressed) = (true, false, true),
        }
        self.groups.put.insert(id);
        self.stale = true;
    }

    /// All that go on there, or only the first of them.
    pub fn more_default(&mut self) {
        self.places.more ^= true;
        self.groups.pressed = true;
        if !self.places.more {
            self.groups.shown.clear();
        }
        self.stale = true;
    }

    /// All folders, or only those of the last days.
    pub fn more_folders(&mut self) {
        self.places.every ^= true;
        self.stale = true;
    }

    pub fn lines(&self) -> Lines {
        self.taste.lines
    }

    pub fn show_lines(&mut self, lines: Lines) {
        self.taste.lines = lines;
        self.stale = true;
        self.show(Show::List);
    }

    /// The folder it works in, by its name.
    pub(crate) fn folder_of<'a>(&'a self, thing: &'a Thing) -> &'a str {
        self.folder_names(thing).0
    }

    /// The same, and as a person reads it.
    pub(crate) fn folder_names<'a>(&'a self, thing: &'a Thing) -> (&'a str, &'a str) {
        if self.host_of(thing.id.0).is_some_and(|h| self.hosts[h].room()) {
            return (words::SHARED, words::SHARED);
        }
        self.space(thing.workspace).map_or((words::NO_PROJECT, words::FIRST_SPACE), |(s, _)| (called(s), &s.name))
    }

    /// The groups that the person made. One is there as long as something is in it, also something settled, and an empty
    /// one where it was made.
    pub fn own_groups(&self) -> Vec<String> {
        let folders: HashSet<&str> = self.projects().into_iter().map(|p| p.name).collect();
        let mut all: Vec<String> = self.taste.groups.iter().cloned().collect();
        all.extend(self.rows.groups().map(str::to_owned));
        all.retain(|name| !folders.contains(&**name));
        all.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        all.dedup();
        all
    }

    /// The place in `group` of the one that the person put it into.
    pub fn group_of(&self, id: ThingId) -> Option<usize> {
        let name = self.thing(id)?.group.as_deref()?;
        self.groups.all.iter().position(|g| g.name == name)
    }

    /// Whether it gets a line of its own in a group, also where one does not see it now because its group is closed.
    pub fn can_group(&self, id: ThingId) -> bool {
        self.thing(id).is_some_and(|it| {
            it.is_thread() && is_here(it) && !self.unlisted(id) && !self.under_its_boss(it, true) && !self.by_itself(it)
        })
    }

    /// Whether it stands at the session that it helps. `own`: the person gave it a place, which a worker of Nova keeps.
    fn under_its_boss(&self, t: &Thing, own: bool) -> bool {
        t.is_thread() && t.from.is_some_and(|f| self.thing(f).is_some_and(is_here) && !(self.is_nova(f) && own))
    }

    /// A new group with nothing in it, open, and the name that it got: `name`, or that with a number.
    pub fn make_group(&mut self, name: &str) -> String {
        let mut all = self.own_groups();
        all.extend(self.projects().into_iter().map(|p| p.name.to_string()));
        let free = |name: &String| !all.contains(name);
        let name = std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name} {n}"))).find(free);
        let name = name.expect("there is always one more number");
        self.taste.set_group(&name, true, self.now);
        self.places.open.insert(name.clone());
        self.stale = true;
        name
    }

    /// Nothing: back to Default.
    pub fn put_in_group(&mut self, id: ThingId, group: Option<&str>) {
        let Some(it) = self.thing(id) else { return };
        let was = it.group.clone();
        self.groups.put.insert(id);
        // What somebody else shares lives with them, and only they sort it.
        let theirs = self.host_of(id.0).is_some_and(|h| self.hosts[h].room());
        if !theirs && was.as_deref() != group {
            let act = Act::Group { id, group: group.map(Into::into) };
            // The one that it leaves stays, also when it was the last one there.
            for name in was.as_deref().into_iter().chain(group) {
                self.taste.set_group(name, true, self.now);
            }
            self.act(id.0, act);
            self.stale = true;
        }
    }

    /// Another name for a group, and for the folder when it stands for one. One that is there already takes it in.
    pub fn rename_group(&mut self, name: &str, to: &str) {
        let to = to.trim();
        if to.is_empty() || to == name {
            return;
        }
        self.head_called(name, Some(to));
        let folders = self.folders_called(name);
        if self.taste.groups.contains(name) || folders.is_empty() {
            self.taste.set_group(name, false, self.now);
            self.taste.set_group(to, true, self.now);
        }
        if self.places.open.remove(name) {
            self.places.open.insert(to.into());
        }
        folders.into_iter().for_each(|id| self.rename_project(id, to));
        self.all_in(name).into_iter().for_each(|id| self.act(id.0, Act::Group { id, group: Some(to.into()) }));
        self.stale = true;
    }

    /// It goes from the list, what was in it stays, and so does its folder.
    pub fn drop_group(&mut self, name: &str) {
        self.head_called(name, None);
        self.taste.set_group(name, false, self.now);
        self.places.open.remove(name);
        self.folders_called(name).into_iter().for_each(|id| self.close_project(id, true));
        self.all_in(name).into_iter().for_each(|id| self.act(id.0, Act::Group { id, group: None }));
        self.stale = true;
    }

    fn folders_called(&self, name: &str) -> Vec<WorkspaceId> {
        self.projects().into_iter().filter(|p| p.name == name).map(|p| p.id).collect()
    }

    fn all_in(&self, name: &str) -> Vec<ThingId> {
        self.things().filter(|t| !t.kind.is_site() && t.group.as_deref() == Some(name)).map(|t| t.id).collect()
    }

    /// Opens a group, or folds it again.
    pub fn fold_group(&mut self, name: &str) {
        let name = self.fold_of(name);
        if !self.places.open.remove(name) {
            self.places.open.insert(name.into());
        }
        self.stale = true;
    }

    /// Whether the line at the bottom says it.
    pub fn says(&self, fact: Fact) -> bool {
        if fact == Fact::Disk {
            return !self.taste.no_disk;
        }
        if ASKED_FOR.contains(&fact) { self.taste.also.contains(&fact) } else { !self.taste.quiet.contains(&fact) }
    }

    pub fn say_or_not(&mut self, fact: Fact) {
        self.stale = true;
        if fact == Fact::Disk {
            self.taste.no_disk ^= true;
            return;
        }
        let those = if ASKED_FOR.contains(&fact) { &mut self.taste.also } else { &mut self.taste.quiet };
        if !those.remove(&fact) {
            those.insert(fact);
        }
    }

    /// Whether the system says it when something needs the person who is in another program.
    pub fn calls(&self) -> bool {
        !self.taste.silent
    }

    /// Whether it also says what needs nobody this moment: `reaches`.
    pub fn calls_for_all(&self) -> bool {
        self.taste.every
    }

    pub fn call_for_all_or_not(&mut self) {
        self.taste.every ^= true;
        self.stale = true;
        self.show(Show::Control);
    }

    pub fn call_or_not(&mut self) {
        self.taste.silent ^= true;
        self.stale = true;
        self.show(Show::Control);
    }

    /// How large everything is drawn, in percent.
    pub fn size(&self) -> u16 {
        self.taste.size.unwrap_or(100)
    }

    /// One step larger or smaller, or as it comes.
    pub fn resize(&mut self, by: i16) {
        let at = SIZES.iter().position(|it| *it >= self.size()).unwrap_or(0);
        let at = at.saturating_add_signed(by.signum().into()).min(SIZES.len() - 1);
        self.show_size(if by == 0 { 100 } else { SIZES[at] });
    }

    pub fn show_size(&mut self, to: u16) {
        self.taste.size = Some(to).filter(|it| *it != 100);
        self.stale = true;
    }

    /// Of those that begin alike for longer than a row shows: where the word begins in which each differs from the others.
    /// Sorted by name such ones stand side by side, so nothing is measured.
    fn differ(&self, lines: &[Left]) -> HashMap<ThingId, usize> {
        let id = |line: &Left| if let Left::One(id) | Left::In(id) = line { Some(*id) } else { None };
        let mut all: Vec<(&str, ThingId)> =
            lines.iter().filter_map(id).filter_map(|id| Some((&*self.thing(id)?.name, id))).collect();
        all.sort_unstable();
        let mut ends = HashMap::new();
        for two in all.windows(2) {
            let (a, b) = (two[0].0, two[1].0);
            let same: usize = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
            if a[..same].chars().count() < ALIKE {
                continue;
            }
            let word = a[..same].rfind(' ').map_or(same, |at| at + 1);
            // With the word before it, when that is short: "rounds up".
            let two_words = a[..word].trim_end().rfind(' ').map_or(word, |at| at + 1);
            for (name, id) in two.iter().filter(|it| it.0.len() > same) {
                let from = if name[two_words..].chars().count() <= END { two_words } else { word };
                // The space goes with the end, so that it stands off from a beginning that is cut.
                let from = name[..from].trim_end().len();
                let at: &mut usize = ends.entry(*id).or_insert(from);
                *at = from.max(*at);
            }
        }
        ends
    }

    /// Its name in the list, and the end that stays in sight when there is no room for all of it.
    pub fn name_and_end<'a>(&self, id: ThingId, name: &'a str) -> (&'a str, &'a str) {
        self.groups.ends.get(&id).and_then(|at| name.split_at_checked(*at)).unwrap_or((name, ""))
    }

    /// What stands in the tabs of the person's other windows. It counts as open here too, so all lists have one order.
    pub fn open_beside(&mut self, all: HashSet<ThingId>) {
        self.stale |= self.open_beside != all;
        self.open_beside = all;
    }

    /// A newly started session has never stood in a folder. Keep the section until the tab closes.
    fn remember_sections(&mut self) -> HashSet<ThingId> {
        let mut open: HashSet<_> =
            self.places.tabs.iter().flat_map(|tab| tab.views()).filter_map(View::thing).collect();
        open.extend(&self.open_beside);
        self.places.in_folder.retain(|id, _| open.contains(id));
        for &id in &open {
            let Some(it) = self.thing(id) else { continue };
            if !it.is_thread() || it.pinned || it.group.is_some() {
                self.places.in_folder.remove(&id);
            } else {
                self.places.in_folder.entry(id).or_insert_with(|| self.groups.old.contains(&id));
            }
        }
        open
    }

    /// Something begins or ends to keep the list as it is.
    pub(crate) fn keeps_places(&mut self, before: bool) {
        self.newer.stood = match self.stands_still() {
            true if before => return,
            true => self.rows.awake().filter(|it| it.is_thread()).map(|it| (it.id, self.last_with_me(it))).collect(),
            false => HashMap::new(),
        };
    }

    /// How far the clock of a computer is ahead of this one. Two seconds are only the way that its word had to go.
    pub(crate) fn heard_clock(&mut self, h: usize, says: Ms) {
        let fast = Some(says - self.now).filter(|it| it.abs() > 2_000 && self.now > 0).unwrap_or(0);
        if (fast - self.hosts[h].fast).abs() > 2_000 {
            (self.hosts[h].fast, self.stale) = (fast, true);
        }
    }

    /// Its last moment with the person (decided 131). The engine says it, so all lists have one order, and by one clock.
    fn last_with_me(&self, it: &Thing) -> (Ms, Ms, ThingId) {
        let (moment, made, id) = it.stands_at();
        let fast = self.host_of(id.0).map_or(0, |h| self.hosts[h].fast);
        (moment - fast, made - fast, id)
    }

    pub(crate) fn regroup(&mut self) {
        let open = self.remember_sections();
        let helps = |t: &Thing| self.under_its_boss(t, t.pinned || t.group.is_some());
        // Whose helper it is a computer has not said yet. It has a line of its own once that session is known to be gone.
        let mut unseen: Vec<Stands<'_>> = vec![];
        let mut waits: HashSet<ThingId> = HashSet::new();
        let mut all: Vec<Stands<'_>> = vec![];
        for thing in self.rows.awake() {
            if !is_here(thing) || self.unlisted(thing.id) || self.settled_with(thing).is_some() {
                continue;
            }
            // Of a computer that is away each keeps the place it had: else a line that breaks for a moment moves the whole list.
            let sign = self.sign(thing, false);
            let needs = sign == Sign::NeedsYou;
            let tool = matches!(thing.kind, Kind::Page { .. } | Kind::Terminal { .. });
            if tool || helps(thing) {
                waits.extend(if tool { self.carrier(thing.id) } else { thing.from }.filter(|_| needs));
                continue;
            }
            // A run of a routine never stands here. When it needs the person Nova says so.
            if self.by_itself(thing) {
                continue;
            }
            if needs {
                waits.insert(thing.id);
            }
            if self.helps_unseen(thing) {
                unseen.push((thing, sign));
                continue;
            }
            all.push((thing, sign));
        }
        // Those that stand still until the person says how it goes on: the Inbox has them too.
        let stuck = |need: &Need| {
            if let Need::Decision(id) = need { self.decision(*id).filter(|it| it.holds)?.about } else { None }
        };
        let stuck: HashSet<ThingId> = self.needs().iter().filter_map(stuck).map(|it| it.0).collect();
        // One card stands for all that are at a limit. The way out of it is looked for once for each.
        let at_limit = |id: &ThingId| self.thing(*id).is_some_and(|it| it.limit.is_some());
        let asked = stuck.iter().any(at_limit);
        let out: HashSet<ThingId> = all
            .iter()
            // One whose message goes by itself then leaves nothing to do.
            .filter(|(t, sign)| *sign == Sign::Limit && asked && !t.waits_for_plan() && self.past_limit(t))
            .map(|(t, _)| t.id)
            .collect();
        let opens = all
            .iter()
            .filter(|(_, sign)| *sign == Sign::Limit)
            .filter_map(|(t, _)| t.limit?.until)
            .flat_map(|until| [until - words::SOON, until])
            .filter(|it| *it > self.now)
            .min();
        // What is done is the person's turn, what works is not. Looking at a result does not move it, leaving it does.
        let front = self.front().thing();
        let reads = |id: ThingId| front == Some(id) && self.groups.results.contains(&id);
        let mut results: Vec<_> = all.iter().filter(|(t, sign)| *sign == Sign::New || reads(t.id)).collect();
        results.sort_unstable_by_key(|(t, _)| Reverse((t.touched, t.id)));
        let mut n = 0;
        let results: HashSet<ThingId> = results
            .into_iter()
            .filter(|(t, _)| t.pinned || t.group.is_some() || (n += 1, n <= RESULTS).1)
            .map(|(t, _)| t.id)
            .collect();
        let rank = |thing: &Thing, sign: Sign, tabs: bool| match sign {
            _ if waits.contains(&thing.id) => 0,
            Sign::Stopped if stuck.contains(&thing.id) => 1,
            Sign::Limit if out.contains(&thing.id) => 1,
            Sign::Stopped => 2,
            Sign::Works(_) => 4,
            Sign::Waits => 6,
            Sign::Limit => 7,
            _ if results.contains(&thing.id) => 3,
            Sign::New => 5,
            _ if tabs && (open.contains(&thing.id) || self.newer.begun.contains(&thing.id)) => 5,
            _ => 8,
        };
        // While the pointer is over it, everything stays where it is.
        let hold = self.stands_still();
        let moved = self.groups.moved;
        let by_hand = match self.heads_order().filter(|_| moved || !hold) {
            Some(it) => it.hand.clone(),
            None => self.groups.hand.clone(),
        };
        let stood: HashSet<Left> = self.groups.lines.iter().copied().collect();
        let place = |t: &Thing| Reverse(self.newer.stood.get(&t.id).copied().unwrap_or_else(|| self.last_with_me(t)));
        // Who comes first to a place there. Of those the newer session at equal times, even before it has a tab.
        let needs_it = |(t, sign): &Stands<'_>, tabs: bool| (rank(t, *sign, tabs), place(t));
        // Each is asked once where it stands: with two thousand of them a sort asks forty thousand times.
        all.sort_by_cached_key(|it| needs_it(it, false));
        let works = |(t, sign): &&Stands<'_>| {
            matches!(sign, Sign::Works(_)) && self.host_of(t.id.0).is_some_and(|h| !self.nobody_hears(t, h))
        };
        let mut new = Groups::default();
        // What they pinned stands over all groups and in none, as it was made: nothing that happens there moves it. Only
        // a press of theirs does, so it goes there at once, also under the pointer.
        let mut pins = all.extract_if(.., |(t, _)| t.pinned).collect::<Vec<_>>();
        pins.sort_unstable_by_key(|(t, _)| (t.made, t.id));
        new.lines.extend(pins.iter().map(|(t, _)| Left::One(t.id)));
        let kept: HashSet<_> = self.rows.groups().chain(self.taste.groups.iter().map(String::as_str)).collect();
        let added = self.projects();
        let folders: HashMap<&str, WorkspaceId> = added.iter().rev().map(|p| (p.name, p.id)).collect();
        // One that was taken off the list takes nothing with it.
        let in_folder = |t: &Thing| {
            let name = self.folder_of(t);
            name == words::SHARED || folders.contains_key(name) && name != words::NO_PROJECT
        };
        // Those that the person put nowhere. Under the pointer none leaves its folder.
        let stays =
            |t: &Thing| hold && !self.groups.put.contains(&t.id) && stood.contains(&Left::In(t.id)) && in_folder(t);
        let (mut old, loose): (Vec<Stands<'_>>, Vec<Stands<'_>>) =
            all.iter().filter(|(t, _)| t.group.is_none()).partition(|(t, _)| stays(t));
        let of = |most: u8| loose.iter().filter(|(t, s)| rank(t, *s, false) <= most).count();
        let few = FEW.max(of(1) + (of(4) - of(1)).min(AT_WORK));
        let (many, mut n) = (few.max(of(7)), 0);
        // Who has a place there keeps it, whatever happens to it, or a row would go because somebody read it. Only when another
        // was begun since, or the person shows less, is it looked at anew who has one: "rows keep their place, a new one on
        // top" (decided 88), and a list that grows all day is not that.
        let had = &self.groups.shown;
        // The newest has a place also before it has a tab, unless so many need theirs more.
        let mut begun: Vec<_> = if hold || self.newer.begun.is_empty() { vec![] } else { loose.iter().collect() };
        begun.sort_unstable_by_key(|it| needs_it(it, true));
        begun.truncate(few);
        begun.retain(|(t, _)| {
            self.newer.begun.contains(&t.id) && self.places.in_folder.get(&t.id).is_none_or(|folder| !folder)
        });
        let put = &self.groups.put;
        let stays_there = |t: &Thing| begun.is_empty() && had.contains(&t.id) || begun.iter().any(|it| it.0.id == t.id);
        // Count everyone before keeping an open session on its previous side of the cut.
        let (mut loose, rest): (Vec<Stands<'_>>, Vec<Stands<'_>>) = loose.iter().partition(|(t, _)| {
            n += 1;
            let there = n <= many || stays_there(t);
            !in_folder(t) || self.places.in_folder.get(&t.id).map_or(there, |folder| !folder)
        });
        old.extend(rest);
        // Those in a group that wait for the person, those that failed, and all of them in the order in which they stand.
        // One at its limit that asks keeps the place it has, and counts here as it does in the Inbox.
        let limit = |t: &Thing, sign: Sign| sign == Sign::Limit && stuck.contains(&t.id);
        let stuck_in = |all: &[&Stands<'_>]| {
            let asks = |t: &Thing, sign: Sign| waits.contains(&t.id) || limit(t, sign);
            let mut its: Vec<_> =
                all.iter().filter(|(t, sign)| asks(t, *sign) || *sign == Sign::Stopped).copied().collect();
            its.sort_unstable_by_key(|(t, sign)| (!asks(t, *sign), place(t)));
            let count = its.iter().filter(|(t, sign)| asks(t, *sign)).count();
            (count as u32, (its.len() - count) as u32, its.into_iter().map(|it| it.0.id).collect::<Vec<_>>())
        };
        // Without a place there it still asks.
        let more = old.iter().filter(|(t, sign)| limit(t, *sign));
        let (asks, failed, stuck) = stuck_in(&loose.iter().chain(more).collect::<Vec<_>>());
        new.stuck = stuck;
        loose.sort_unstable_by_key(|it| needs_it(it, true));
        // The panes in front have a place there, those who come first to one, and beside them who had one.
        let front: HashSet<_> = self.places.in_front().into_iter().filter_map(View::thing).collect();
        let mut room = few.saturating_sub(loose.iter().filter(|(t, _)| front.contains(&t.id)).count());
        let mut there: Vec<&Thing> = loose.iter().map(|(t, _)| *t).collect();
        there.retain(|t| {
            let comes = !front.contains(&t.id) && room > 0;
            room -= usize::from(comes);
            comes || front.contains(&t.id) || stays_there(t)
        });
        // "1 more" would take the room of the one that it keeps back.
        let mut many = loose.len() > there.len() + 1;
        if self.places.more || !many {
            there = loose.iter().map(|(t, _)| *t).collect();
        }
        // What comes from elsewhere waits until the pointer leaves, or it would push the others from under it. A press on the
        // last line brings all at once.
        if hold && !stood.is_empty() && !self.groups.pressed {
            there.retain(|t| front.contains(&t.id) || put.contains(&t.id) || stays_there(t));
            let stands = stood.iter().any(|line| matches!(line, Left::More(_)));
            many = stands && (self.places.more || loose.len() > there.len());
        }
        there.sort_unstable_by_key(|t| place(t));
        new.shown = there.iter().map(|t| t.id).collect();
        // One that was put away, pinned or put into a group had a place too, and has it again when that is taken back.
        if begun.is_empty() {
            let here: HashSet<_> = loose.iter().map(|(t, _)| t.id).collect();
            new.shown.extend(had.iter().filter(|id| !here.contains(id) && self.thing(**id).is_some()));
        }
        new.default = loose.len() as u32;
        let mut default = vec![];
        if !all.is_empty() || !pins.is_empty() {
            let works = loose.iter().filter(works).count();
            default.push(Left::Default { asks, failed, works: works as u32, open: !self.places.shut });
        }
        if !self.places.shut {
            default.extend(there.iter().map(|t| Left::One(t.id)));
            if many {
                let more = if self.places.more { 0 } else { loose.len() - there.len() };
                default.push(Left::More(more as u32));
            }
        }
        let mut groups: BTreeMap<&str, Vec<&Stands<'_>>> = BTreeMap::new();
        // An explicit group can also be a folder. Even its last settled session still names it.
        for &name in &kept {
            groups.entry(name).or_default();
        }
        let was: HashMap<&str, usize> = self.groups.all.iter().enumerate().map(|(i, g)| (&*g.name, i)).collect();
        // A folder makes no group by itself. Only under the pointer one stays whose last session just went up.
        for folder in added.iter().filter(|p| hold && was.contains_key(p.name)) {
            groups.entry(folder.name).or_default();
        }
        // What comes from elsewhere waits also in a group that is open. A new group stands behind the others and pushes none.
        let waits_outside = |t: &Thing, name: &str| {
            let stood = [Left::In(t.id), Left::One(t.id)].iter().any(|line| stood.contains(line));
            let seen = was.get(name).is_some_and(|at| self.groups.all[*at].open);
            hold && seen && !stood && !front.contains(&t.id) && !put.contains(&t.id)
        };
        for it in all.iter().filter(|(t, _)| t.group.is_some()).chain(&old) {
            let name = it.0.group.as_deref().unwrap_or_else(|| self.folder_of(it.0));
            if !waits_outside(it.0, name) {
                groups.entry(name).or_default().push(it);
            }
        }
        new.old = old.iter().map(|(t, _)| t.id).collect();
        // First what the person put somewhere, as they did. Then Default, and then their own. Of the folders those of today
        // come first, and among them the order is that of their names: two that both work do not change places all day.
        let is_own = |name: &str| kept.contains(name);
        let many = groups.len() > kept.len() + FOLDERS + 1;
        let put: HashMap<&str, usize> = by_hand.iter().enumerate().map(|(at, name)| (&**name, at)).collect();
        let over = self.groups.over;
        let mut heads: Vec<_> = groups.into_iter().map(Some).chain([None]).collect();
        heads.sort_by_cached_key(|it| {
            let (name, things) = it.as_ref().map_or(("", &[][..]), |it| (it.0, &*it.1));
            let was = match it {
                Some(_) => was.get(name).map(|at| at + usize::from(*at >= over)),
                None => Some(over),
            };
            // One that comes back under the pointer waits behind the others for its place.
            let hand = put.get(name).filter(|_| !hold || moved || was.is_some());
            let (kind, day) = match it {
                None => (0, 0),
                Some(_) if is_own(name) => (1, 0),
                Some(_) => (2, things.iter().map(|(t, _)| self.last_with_me(t).0).max().unwrap_or(0) / DAY),
            };
            let was = if hold { was.unwrap_or(usize::MAX) } else { 0 };
            (hand.copied().unwrap_or(usize::MAX), was, kind, Reverse(day), name.to_lowercase())
        });
        let (mut left_out, mut folders_in) = (0, 0);
        for it in heads {
            let Some((name, mut things)) = it else {
                new.over = new.all.len();
                new.lines.append(&mut default);
                continue;
            };
            let (at, open, own_one) = (new.all.len(), self.places.open.contains(name), is_own(name));
            let (asks, failed, stuck) = stuck_in(&things);
            new.all.push(Group {
                name: name.into(),
                count: things.len(),
                open,
                project: folders.get(name).copied(),
                own: own_one && !folders.contains_key(name),
                helpers: false,
                asks,
                failed,
                stuck,
                works: things.iter().filter(|it| works(it)).count() as u32,
            });
            folders_in += usize::from(!own_one);
            let few = many && !self.places.every && !own_one && folders_in > FOLDERS;
            if few && !open && !put.contains_key(name) {
                left_out += 1;
                continue;
            }
            new.lines.push(Left::Group(at));
            if open {
                things.sort_by_cached_key(|(t, _)| place(t));
                new.lines.extend(things.iter().map(|(t, _)| Left::In(t.id)));
            }
        }
        if left_out > 0 || many && self.places.every {
            new.lines.push(Left::MoreFolders(left_out));
        }
        if !unseen.is_empty() {
            unseen.sort_by_cached_key(|(t, _)| place(t));
            let (asks, failed, stuck) = stuck_in(&unseen.iter().collect::<Vec<_>>());
            let open = self.places.open.contains(UNSEEN);
            new.lines.push(Left::Group(new.all.len()));
            // Who needs the person is seen, whether the others are or not.
            new.lines.extend(unseen.iter().filter(|(t, _)| open || waits.contains(&t.id)).map(|(t, _)| Left::In(t.id)));
            let at: HashSet<usize> = unseen.iter().flat_map(|(t, _)| self.may_be_at(t)).collect();
            let nick = at.iter().next().filter(|_| at.len() == 1).map(|h| self.nick(*h));
            let mut name = words::unseen_helpers(nick.as_deref());
            // The person can have a group of that name, and a press would fold both.
            while new.all.iter().any(|it| it.name == name) {
                name.insert_str(0, "Other ");
            }
            new.all.push(Group {
                name,
                count: unseen.len(),
                open,
                project: None,
                own: false,
                helpers: true,
                asks,
                failed,
                works: unseen.iter().filter(|it| works(it)).count() as u32,
                stuck,
            });
        }
        new.waits = waits;
        new.ends = self.differ(&new.lines);
        if self.places.slim {
            let id = |line: &Left| if let Left::One(id) | Left::In(id) = line { self.thing(*id) } else { None };
            let mut all: Vec<_> = new.lines.iter().filter_map(id).collect();
            all.sort_unstable_by_key(|it| (it.made, it.id));
            new.letters = crate::letters::of(all.into_iter().map(|it| (it.id, &*it.name)), &self.groups.letters);
        }
        self.groups.shown.clone_from(&new.shown);
        (self.groups.pressed, self.groups.moved) = (false, false);
        self.groups.hand.clone_from(&by_hand);
        new.hand = by_hand;
        if !hold {
            self.newer.begun.clear();
        }
        new.put = std::mem::take(&mut self.groups.put);
        if !hold {
            new.put.clear();
        }
        self.groups.put.clone_from(&new.put);
        self.groups.old.clone_from(&new.old);
        self.groups.opens = opens;
        self.groups.results.clone_from(&results);
        new.results = results;
        new.opens = opens;
        if (&new.all, &new.lines, &new.waits, &new.stuck, &new.default, &new.ends, &new.letters)
            != (
                &self.groups.all,
                &self.groups.lines,
                &self.groups.waits,
                &self.groups.stuck,
                &self.groups.default,
                &self.groups.ends,
                &self.groups.letters,
            )
        {
            self.groups = new;
            self.show(Show::List);
        }
    }
}
