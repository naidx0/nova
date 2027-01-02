//! What goes with the keys alone. The Inbox is for every day and has the middle: what needs the person, and under it every
//! agent that works. On top stands what there is, with a number where it calls for something, and each shows only that. The settings are for now and then
//! and lie over whatever is open, one list at a time. What Nova does by itself, knows and may use stands beside its talk.
//!
//! The Inbox is `nova_desk::through`, with the rule that a press never hits what was not seen. The other lists share one
//! row that opens (`row`), and what they remember is `Page`.

pub mod accounts;
mod agents;
mod attached;
pub mod bar;
pub mod beside;
#[cfg(test)]
mod beside_tests;
pub mod came;
pub mod cards;
#[cfg(test)]
mod cards_tests;
pub mod carries;
#[cfg(test)]
mod carries_tests;
pub mod connect;
pub mod connected;
pub mod differs;
#[cfg(test)]
pub mod glance_tests;
pub mod goes;
mod hint;
pub mod inbox;
pub mod itself;
pub mod letter;
pub mod library;
pub mod looks;
pub mod may;
pub mod may_one;
#[cfg(test)]
mod may_tests;
mod memory;
mod moments;
pub mod now;
#[cfg(test)]
mod opened_tests;
#[cfg(test)]
pub mod orchard;
pub mod out;
#[cfg(test)]
mod overview_read;
#[cfg(test)]
mod overview_tests;
mod own;
mod panels;
pub mod places;
#[cfg(test)]
pub mod places_tests;
pub mod plus;
mod programs;
#[cfg(test)]
mod programs_tests;
mod roster;
#[cfg(test)]
pub mod roster_tests;
pub(crate) mod row;
#[cfg(test)]
mod shop_read;
pub mod skill_table;
#[cfg(test)]
mod skill_table_tests;
pub mod whole;
pub use row::{Entry, can, switch, switch_line};
#[cfg(test)]
pub mod cookbook;
mod service;
pub mod settings;
#[cfg(test)]
mod settings_tests;
pub mod shop;
mod sifts;
mod skills;
pub mod table;
#[cfg(test)]
pub mod tests;
#[cfg(test)]
mod to_agents_tests;
mod ways;
mod writing;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use nova_desk::came::{Id, One};
use nova_desk::connected::{Connected, Gets, Row, Signs};
use nova_desk::notice::About;
use nova_desk::table::{MemoryAs, Sifted};
use nova_desk::through::{Go, Then, Through, Writes};
use nova_desk::whence::Known;
use nova_desk::works::{Sum, Want};
use nova_desk::{Added, Desk, Over, Show, View};
use nova_model::brain::{DoTalk, Look, Which};
use nova_model::tools::{Deed, DoHere, Lead, Place};
use nova_model::wrote::Begins;
use nova_model::{
    Decided, DecisionId, HostId, Memory, MemoryId, Ms, RoutineId, RuleId, ServerId, ThingId, routines::DoRoutine,
};
use stencil_ui::input::selection_text;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBehavior, ScrollBlock, Sheet, sheet, ui};
use uuid::Uuid;

use table::Is as InTable;

use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, drawn_in, hand, press, soon};
use crate::reach;
use crate::ribbon::Words;
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("control.css");

/// How long a row says that it is settled or forgotten, and can be taken back.
const UNDO: Ms = 5_000;
/// A sentence that is gone is missed only once one read on.
const UNDO_SENTENCE: Ms = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum List {
    #[default]
    Inbox,
    /// What stands beside its talk.
    Nova,
    /// What is not set up yet.
    SetUp,
    Appearance,
    /// Their page in Connections. It stands in no settings either.
    Agents,
    Sessions,
    Browser,
    Notifications,
    /// The page Connections. It is a tab and stands in no settings.
    Connected,
    Keys,
    /// This one with its Nova and what it allows, and the way to the others.
    Computers,
}

/// Each with its name for the code, and for the person.
const SETTINGS: &[(List, &str, &str)] = &[
    (List::SetUp, "set-up", "Set up"),
    (List::Appearance, "appearance", "Appearance"),
    (List::Sessions, "sessions", "Sessions"),
    (List::Browser, "browser", "Browser"),
    (List::Notifications, "notifications", "Notifications"),
    (List::Keys, "keys", "Shortcuts"),
    (List::Computers, "computers", "Computers"),
];

/// They stand between them, and each leads to its own page.
const AWAY: [(List, &str, &str); 2] =
    [(List::Agents, "agents-page", "Agents"), (List::Connected, "connections", "Connections")];

/// They stand under "General", which folds out.
const GENERAL: [List; 5] = [List::Appearance, List::Sessions, List::Browser, List::Notifications, List::Computers];

/// One of the five that go before what came in, and what it shows alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Only {
    Waits,
    Works,
    Memory,
    Library,
    Done,
    /// What the person wrote.
    Sent,
    /// From everywhere, whether it needs the person or not.
    All,
}

/// By their numbers on the keyboard.
const FIVE: [Only; 5] = [Only::Waits, Only::Works, Only::Memory, Only::Library, Only::Done];

/// A row that the keys can be for, in every list but the questions of the Inbox.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    Agent(ThingId),
    /// It came in.
    Talk(Id),
    /// The person writes it, and it stands by itself.
    Letter(Uuid),
    /// Several letters of one sender that need nothing.
    Same(u64),
    /// It was decided, by the person or by a rule.
    Done(DecisionId),
    Sentence(MemoryId),
    /// What it is about has a panel of Memory.
    Panel(u64),
    Routine(RoutineId),
    Rule(RuleId),
    Connected(Row),
    Skill(u64),
    Plugin(uuid::Uuid),
}

/// What is being written, in place of what it changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Say(ThingId),
    /// To all that are picked.
    SayAll,
    Sentence(MemoryId),
    Routine(RoutineId),
    Limits(RoutineId),
    Rule(RuleId),
    /// The person's own way to search.
    Search,
    /// The short name of this computer.
    Nick(usize),
}

#[derive(Clone, Debug)]
enum What {
    Settled(Vec<ThingId>),
    Forgot(usize, Box<Memory>),
    Routine(RoutineId),
    Server(ServerId),
}

impl What {
    fn is_drop(&self) -> bool {
        matches!(self, Self::Routine(_) | Self::Server(_))
    }
}

/// It just went out of its list, and says so where it stood.
#[derive(Clone, Debug)]
pub struct Gone {
    id: u64,
    list: List,
    title: String,
    chose: &'static str,
    /// Its group, and how many groups and rows of it stood above.
    group: String,
    after: usize,
    above: usize,
    /// When it went, and until when it can be taken back.
    at: Ms,
    until: Ms,
    what: What,
    /// What one looked for then. Whoever looks for something else finds nothing of it.
    find: String,
    /// The panel of Memory in which it stood.
    of: Option<Known>,
    /// Which one that was among all panels, and how often it was given.
    stood: (usize, u64),
}

impl Gone {
    fn shows(&self, page: &Page) -> bool {
        // Back from its panel one still sees it, and on another panel not.
        let on = self.of == page.panel || page.panel.is_none();
        let same = !matches!(self.what, What::Forgot(..)) || on && self.find.trim() == page.find.trim();
        same && self.list == page.list
    }
}

/// What the page remembers. Another view in front and most of it is gone.
#[derive(Default)]
pub struct Page {
    list: List,
    /// Of the Inbox. Nothing: what waits, and who works.
    only: Option<Only>,
    /// It is the table, with one of it open beside it: all of the Inbox but what Nova keeps.
    mail: bool,
    /// Nothing is looked for there.
    plain: bool,
    /// It is what was put off.
    later: bool,
    /// A question of it is open. One that came in is in `open`.
    reads: bool,
    /// Senders whose letters stand there one by one.
    unfolded: Vec<u64>,
    /// One is led to this letter, and the list with it is still to come. What it is about is looked for once when it is not
    /// among the newest.
    led: Option<(Id, String)>,
    /// The letter that one writes an answer to, as it was when one could still answer it. It can go from the list meanwhile.
    writes_to: Option<One>,
    /// It was not found, and that is still to be said.
    lost: bool,
    /// The pull request in front, while nobody asked GitHub for it.
    asks_pull: Option<DecisionId>,
    through: Through,
    at: Option<At>,
    /// The pointer is at the list of what works where, and the row that was chosen when it left.
    under: bool,
    /// Of the page Connections: it shows, and those that need the person there. While somebody points at them they stay.
    seen: bool,
    /// How often the services were used is to be asked.
    counts: bool,
    /// What lies only where one agent keeps its skills is to be looked for: each time one comes to the page, and never else.
    looks: bool,
    /// The same for what would help them next, and what was found.
    helps: bool,
    next: Vec<&'static nova_desk::services::Service>,
    needs: Vec<At>,
    /// The pointer is at the page, and what that had when it came there.
    at_side: bool,
    stands: Option<shop::Stood>,
    /// What the page shows.
    side: shop::Side,
    /// Where the way back from the page for agents leads.
    back: shop::Side,
    /// The next picture of it begins at its top, wherever one was.
    tops: Cell<bool>,
    /// Somebody just signed in to one of its rows, and the next picture shows how it goes up.
    rises: Cell<bool>,
    left_at: Option<At>,
    open: Option<At>,
    /// The address that this one had read stands there whole.
    whole: Option<MemoryId>,
    field: Option<Field>,
    /// Something stands in the field for words to an agent.
    typed: bool,
    /// Words that one began to a question of an agent, or to Nova about a letter, by what they are about.
    begun: HashMap<String, String>,
    letter: letter::Writing,
    /// The sentence whose field is there, and what stands in it.
    writing: Option<writing::Writing>,
    /// What one said to remember and an engine did not take. The last one stands in the field for a new sentence.
    returned: Vec<String>,
    /// Of what Nova knows this has the page.
    panel: Option<Known>,
    moments: moments::Moments,
    /// The place on the screen that it opens from.
    grows: Cell<Option<[f32; 4]>>,
    /// Also those after the first ones stand there.
    all_panels: bool,
    /// The one that was open is no longer there, and the window has still to go back to all of them.
    emptied: bool,
    /// So far down one was among all of them when that one opened.
    stood: f32,
    /// Agents that something is done with together.
    picked: Vec<ThingId>,
    /// Of the conversation that is open the letters that are, and those of which one sees what they repeat.
    letters: (Option<Id>, BTreeSet<i64>, BTreeSet<i64>),
    /// Talks that something is done with together, and the line that was chosen last.
    chosen: BTreeSet<Id>,
    /// All that the filters let through is to be chosen, as soon as it is here.
    wants_all: bool,
    /// The menu of the filters opens as soon as its numbers are here.
    wants_filters: bool,
    last: Option<table::Is>,
    /// The first line, as long as the person chose none.
    first: Option<table::Is>,
    /// This list had a line under its keys. When that goes elsewhere they are for none until one goes on, for nobody has seen
    /// another one under them.
    had: bool,
    /// The lines of the table, and those that its list was made of. They are the same until something in them changes.
    lines: RefCell<Option<Rc<table::Lines>>>,
    drawn: RefCell<Option<(NodeId, Rc<table::Lines>)>>,
    /// What came into them a moment ago, and when.
    late: RefCell<Vec<(f64, table::Held)>>,
    /// The letter under the pointer. It stays one there when its answer gets ready, so that no button becomes another one.
    points: Option<Id>,
    /// The letter on which the pointer lies for so long that it means nothing any more, and when such a one became a question.
    lies: Option<Id>,
    turned: f64,
    /// More places are there than the few that one sees at first, and the person wants all of them.
    every_source: bool,
    /// What `through.hides` was made of, and until when it holds.
    hidden: Option<((u64, Option<DecisionId>, Option<Id>), Ms)>,
    /// The question of a letter that is read, and its talk.
    read_of: Option<(DecisionId, Id)>,
    gone: Vec<Gone>,
    count: u64,
    /// What is typed where one looks for a sentence.
    find: String,
    own: own::Own,
    library: library::Library,
    connected: Connected,
    /// The settings open at what is not set up.
    begins_new: bool,
    /// The server whose tools are named.
    tools: Option<ServerId>,
    plugs: connect::Plugs,
    skills: skills::Skills,
    /// What it wants asked, by who may change something.
    asks: Vec<Row>,
    /// Removals whose undo window has expired.
    drops: Vec<What>,
    /// One went elsewhere since the last change.
    left: bool,
    /// While the person writes beside it: what stood there, and nothing else comes in.
    held: Option<table::Held>,
    /// The whole Inbox opens as it is here.
    stays: bool,
    /// This is what the whole Inbox shows, or showed until one left it, and nothing else had the page since.
    whole_one: bool,
    /// Something else had it since: so the whole Inbox was.
    was: Option<Was>,
    /// So far down its list and what one read there were.
    down: Cell<[f32; 2]>,
    /// The letter that one was in is not here yet, for the list of its place is still to come.
    again: Option<Id>,
    /// Beside a session the field in which one looks for something is there.
    finds: bool,
    /// What is looked for in the settings.
    seeks: String,
    /// What is rare on this page of the settings is there too.
    more: bool,
    /// What of it stands at once, for the person had chosen it otherwise when they came to this page. Nothing: not looked yet.
    changed: Option<Vec<&'static str>>,
}

/// Where one was in the whole Inbox when one left it.
struct Was {
    only: Option<Only>,
    look: Look,
    unfolded: Vec<u64>,
    /// The line that the keys were at, whether it was read beside the list, and a letter of one's own that stood there alone.
    here: Option<InTable>,
    reads: bool,
    alone: Option<Uuid>,
    letter: letter::Writing,
}

/// The Inbox, the settings and what stands beside Nova's talk, one at a time.
#[derive(Default)]
pub struct Mine(RefCell<Page>);

/// The page Connections. It can stand beside a session that has the Inbox at its side, so each keeps what is open on it.
pub struct Links(RefCell<Page>);

impl Default for Links {
    fn default() -> Self {
        Self(RefCell::new(Page { list: List::Connected, ..Page::default() }))
    }
}

impl Page {
    fn rests(d: &Desk) -> List {
        if d.at_nova() { List::Nova } else { List::Inbox }
    }

    /// Before each view. Gives at which second of `clock` something here is over though nothing happens.
    fn turn(&mut self, d: &Desk, clock: f64) -> Option<f64> {
        if self.list == List::Connected {
            return self.turn_links(d, clock);
        }
        if d.over() == Over::Settings || Self::rests(d) != List::Inbox {
            self.remembers(d);
        }
        if d.over() != Over::Settings {
            self.show(Self::rests(d));
        } else if matches!(self.list, List::Inbox | List::Nova) {
            self.show(if self.begins_new { List::SetUp } else { List::Appearance });
        }
        if d.over() == Over::Settings && self.changed.is_none() {
            self.changed = Some(d.settings().iter().filter(|it| it.is_changed()).map(|it| it.key).collect());
        }
        self.hides(d, clock);
        let Self { through, begun, .. } = self;
        through.owns(d, |it| begun.get(&inbox::own_of(it)).is_some_and(|it| !it.trim().is_empty()));
        let read = self.card_read();
        if let Some(id) = read {
            let its = d.came().talks().find(|it| it.card == Some(id)).map(|it| it.id);
            self.read_of = its.or(self.read_of.filter(|it| it.0 == id).map(|it| it.1)).map(|it| (id, it));
        }
        let answered = self.through.turn(d);
        // Somebody read it on their phone, so it is no question any more. It does not shut for that: it is its talk now.
        if let Some((id, talk)) = self.read_of.filter(|it| read == Some(it.0) && self.card_read() != read)
            && d.decision(id).is_some_and(|it| matches!(it.state, Decided::Passed { .. }))
        {
            self.stands(table::Is::Talk(talk), true);
        }
        self.mail = self.list == List::Inbox && !matches!(self.only, Some(Only::Memory | Only::Library));
        let look = &d.came().look;
        self.plain = came::is_plain(look);
        self.later = look.which == Which::Later && came::is_plain(&Look { which: Which::Open, ..look.clone() });
        self.hides(d, clock);
        self.through.needs_only = self.mail && self.only == Some(Only::Waits);
        let now = d.now();
        self.lets_past(d);
        if let Some(of) = &self.panel
            && self.only == Some(Only::Memory)
            && !self.moments.took
            && !self.gone.iter().any(|it| it.of.as_ref() == Some(of))
            && d.on_panel(of).is_empty()
        {
            // Its project has another name now, its computer went away, or nothing of it waits any longer.
            self.shuts();
            (self.panel, self.moments, self.emptied) = (None, Default::default(), true);
        }
        if !self.picked.is_empty() {
            let there: Vec<_> = d.all_at_work().iter().map(|it| it.0).collect();
            self.picked.retain(|id| there.contains(id));
        }
        if self.mail {
            self.takes_wanted(d);
            self.keeps_written(d);
            let lines = table::lines(d, self);
            // A computer went, and another one that has the same letter stands for it now.
            let shown = |at: At| if let At::Talk(id) = at { At::Talk(d.came().shown(id)) } else { at };
            (self.at, self.open) = (self.at.map(shown), self.open.map(shown));
            self.first = self
                .first
                .map(|is| if let table::Is::Talk(id) = is { table::Is::Talk(d.came().shown(id)) } else { is });
            let agents = self.places(d);
            let written = self.writes_to.as_ref().map(|it| At::Talk(it.id));
            let writes = |at: &At| matches!(at, At::Letter(id) if d.letter(*id).is_some_and(|it| it.is_draft()));
            let there = |at: &At| lines.has(*at) || agents.contains(at) || written == Some(*at) || writes(at);
            let (at, open) = (self.at.filter(there), self.open.filter(there));
            let chosen = std::mem::take(&mut self.chosen).into_iter().map(|id| d.came().shown(id));
            let chosen = chosen.filter(|id| there(&At::Talk(*id))).collect();
            (self.at, self.open, self.chosen) = (at, open, chosen);
            self.begins(d);
        } else {
            // While the keys are nowhere and nothing is open, nobody has to know all that is there.
            let all = if self.at.or(self.open).is_some() { self.places(d) } else { vec![] };
            (self.at, self.open) = (self.at.filter(|at| all.contains(at)), self.open.filter(|at| all.contains(at)));
            self.chosen.clear();
        }
        let ends = self.gone.iter().map(|it| it.until).chain(answered).min();
        let pull = if self.mail { came::pull_of(d, self) } else { None };
        self.asks_pull = pull.filter(|id| d.came().pull.as_ref().is_none_or(|it| it.0 != *id));
        ends.map(|at| clock + (at - now).max(0) as f64 / 1000.0)
    }

    /// The same for the page Connections. What one adds goes on while it is not in front.
    fn turn_links(&mut self, d: &Desk, clock: f64) -> Option<f64> {
        let seen = connected::shows(d);
        if self.seen && !seen {
            // What one looked at is still there when one comes back. What was removed is gone.
            let (side, back, open) = (self.side.clone(), self.back.clone(), self.open);
            self.leave();
            (self.side, self.back, self.open) = (side, back, open);
            self.gone.iter_mut().for_each(|it| it.until = d.now());
        }
        // How often a service was used is asked for each time one comes to look.
        self.counts |= seen && !self.seen;
        self.looks |= seen && !self.seen;
        self.helps |= seen && !self.seen;
        self.seen = seen;
        self.lets_past(d);
        if self.connected.adds.turn(d)
            && let Some(Added::There(ids)) = &d.added
        {
            self.plugs.came(ids);
        }
        let mut due = None;
        if seen {
            let open = match self.open {
                Some(At::Connected(row)) => Some(row),
                _ => None,
            };
            // Only the keys that went there since the pointer left hold a row. A press leaves it chosen for ever.
            self.left_at = self.left_at.filter(|_| self.left_at == self.at);
            self.connected.still = self.under || self.at.is_some() && self.left_at.is_none();
            // However one came there.
            self.connected.every |= self.side == shop::Side::Agents;
            let turn = self.connected.turn(d, open, clock);
            self.asks.extend(turn.asks);
            due = turn.next;
            let opens = self.skills.turn(d);
            self.open = self.open.or(opens);
            // Who signs in here to a service of another computer gets a line of this one in its place, and stays at it.
            let follows = |at: At| match at {
                At::Connected(row) => At::Connected(self.connected.stands_in(row)),
                at => at,
            };
            (self.at, self.open) = (self.at.map(follows), self.open.map(follows));
            if self.rises.get() || shop::has_more(d, self) {
                // Until the pointer comes back, for it may ask for something only in a moment.
                (self.stands, self.at_side) = (None, false);
            }
            // Not while somebody writes the name of the next one.
            let free = self.plugs.words.trim().is_empty();
            if std::mem::take(&mut self.plugs.came) && free && self.side == shop::Side::Add {
                self.side = Default::default();
                shop::turns(self);
                self.tops.set(true);
            }
            self.needs = shop::needs(d, self);
            let there = shop::places(d, self);
            self.at = self.at.filter(|at| there.contains(at));
            self.open = self.open.filter(|at| shop::is_there(d, self, *at));
        }
        let ends = self.gone.iter().map(|it| it.until).min();
        due.into_iter().chain(ends.map(|at| clock + (at - d.now()).max(0) as f64 / 1000.0)).reduce(f64::min)
    }

    /// What cannot be taken back any longer.
    fn lets_past(&mut self, d: &Desk) {
        let now = d.now();
        self.drops.extend(self.gone.iter().filter(|it| it.until <= now && it.what.is_drop()).map(|it| it.what.clone()));
        self.gone.retain(|it| {
            it.until > now
                && match &it.what {
                    What::Settled(all) => all.iter().any(|id| d.thing(*id).is_some_and(|it| it.settled)),
                    What::Forgot(_, it) => d.memory_of(it.id).is_none(),
                    What::Routine(id) => d.routine(*id).is_some(),
                    What::Server(id) => d.server(*id).is_some(),
                }
        });
    }

    /// The words of an answer stay with their letter, also when that is answered elsewhere meanwhile and goes.
    fn keeps_written(&mut self, d: &Desk) {
        let (Some(Writes::Reply(card)), Some(At::Talk(id))) = (self.through.writes(), self.open) else {
            return self.writes_to = None;
        };
        let now = d.came().of(id).filter(|it| it.card == Some(card)).cloned();
        self.writes_to = now.or_else(|| self.writes_to.take()).filter(|it| it.card == Some(card));
    }

    /// This talk as one reads it.
    fn talk<'a>(&'a self, d: &'a Desk, id: Id) -> Option<&'a One> {
        self.writes_to.as_ref().filter(|it| it.id == id).or_else(|| d.came().of(id))
    }

    /// Whether there is something new about the letter that one is led to.
    fn is_led(&self, d: &Desk) -> bool {
        self.led.as_ref().is_some_and(|it| d.came().of(it.0).is_some() || d.is_looked(it.0.on))
    }

    /// The letter that one is led to opens as soon as it is there. Not among those that came, it is looked for, and then given
    /// up.
    fn comes_there(&mut self, d: &mut Desk) {
        // One that went meanwhile leaves only the list.
        if let Some(id) = self.again.take_if(|it| d.came().of(*it).is_some() || d.is_looked(it.on))
            && d.came().of(id).is_some()
        {
            self.stands(InTable::Talk(id), true);
        }
        let Some((id, about)) = self.led.take_if(|it| d.came().of(it.0).is_some() || d.is_looked(it.0.on)) else {
            return;
        };
        if d.came().of(id).is_some() {
            table::reads(self, d, id);
        } else if d.came().look.words != about {
            d.look_for(|it| it.words.clone_from(&about));
            self.led = Some((id, about));
        } else {
            d.look_for(|it| it.words.clear());
            self.lost = true;
        }
    }

    /// Letters that stand as talks are not here as questions, too.
    fn hides(&mut self, d: &Desk, clock: f64) {
        if !self.mail {
            (self.through.hides, self.hidden) = Default::default();
            return;
        }
        let of = (d.came_stands(), came::open_card(d, self).or(self.card_read()), self.points);
        if self.hidden.as_ref().is_none_or(|(was, until)| *was != of || d.now() >= *until) {
            let until = d.came().stream().into_iter().flat_map(|it| &it.letters);
            let until = until.filter_map(|id| d.decision(*id)?.later).filter(|at| *at > d.now()).min();
            self.through.hides = Rc::new(came::as_talks(d, self));
            self.hidden = Some((of, until.unwrap_or(Ms::MAX)));
        }
        // It has other buttons in other places now, under a pointer that nobody moves.
        let card = self.lies.and_then(|id| d.came().of(id)?.card);
        if card.is_some_and(|it| !self.through.hides.contains(&it) && came::open_card(d, self) != Some(it)) {
            (self.lies, self.turned) = (None, clock);
        }
    }

    fn show(&mut self, list: List) {
        if self.list != list {
            self.leave();
            self.list = list;
        }
    }

    /// Nothing is open or written any longer. What can be taken back stays, words that one began, and the card of the
    /// Library where one was: what one opened there leads away from it.
    fn leave(&mut self) {
        self.through.leave();
        self.connected.leave();
        let (plugs, skills, own) = (self.plugs.leave(), self.skills.leave(), self.own.leave());
        let library = self.library.leave();
        // A sentence that is being written is put down with the next change.
        let Self {
            list, through, gone, count, connected, drops, begun, begins_new, writing, returned, was, down, ..
        } = std::mem::take(self);
        let find = returned.last().cloned().unwrap_or_default();
        let kept = Self {
            list,
            through,
            gone,
            count,
            connected,
            drops,
            begun,
            begins_new,
            writing,
            returned,
            find,
            was,
            down,
            ..Self::default()
        };
        *self = Self { plugs, skills, own, library, left: true, ..kept };
    }

    /// The page is for something else now. Whoever comes back to the whole Inbox finds it as they left it.
    fn remembers(&mut self, d: &Desk) {
        if !std::mem::take(&mut self.whole_one) || !self.mail {
            return;
        }
        self.was = Some(Was {
            only: self.only,
            look: d.came().look.clone(),
            unfolded: self.unfolded.clone(),
            here: self.here(),
            reads: self.reading(),
            alone: if let Some(At::Letter(id)) = self.open { Some(id) } else { None },
            letter: std::mem::take(&mut self.letter),
        });
    }

    /// The whole Inbox is in front again.
    fn stands_again(&mut self, d: &mut Desk, was: Was) {
        d.look_for(|it| {
            (it.which, it.worth, it.feed, it.way) = (was.look.which, was.look.worth, was.look.feed, was.look.way);
            it.words = was.look.words;
        });
        (self.only, self.unfolded, self.letter, self.whole_one) = (was.only, was.unfolded, was.letter, true);
        self.mail = true;
        match was.here {
            Some(InTable::Talk(id)) if was.reads && was.alone.is_none() => self.again = Some(id),
            Some(is) => self.stands(is, was.reads && was.alone.is_none()),
            None => {}
        }
        if was.alone.is_some_and(|id| d.letter(id).is_some()) {
            self.open = was.alone.map(At::Letter);
        }
    }

    fn groups(&self, d: &Desk) -> Vec<(String, Vec<At>)> {
        match self.list {
            List::Inbox => match self.only {
                None | Some(Only::Waits | Only::Library | Only::Sent | Only::All) => vec![],
                Some(Only::Works) => agents::groups(d),
                Some(Only::Memory) => memory::groups(d, &self.find, self.panel.as_ref()),
                Some(Only::Done) => agents::lately(d),
            },
            _ => vec![],
        }
    }

    /// Everything the keys can go to in this list, from top to bottom.
    fn places(&self, d: &Desk) -> Vec<At> {
        let rows = self.groups(d).into_iter().flat_map(|(_, rows)| rows);
        if self.list == List::Nova {
            return d.routines().into_iter().map(|it| At::Routine(it.id)).collect();
        }
        if self.only != Some(Only::Memory) {
            return rows.collect();
        }
        // The rules stand under what is remembered.
        let whole = self.panel.is_none() && self.find.trim().is_empty() && d.memory_as() == MemoryAs::Picture;
        let panels = whole.then(|| panels::places(d, self.all_panels)).into_iter().flatten();
        panels.chain(rows).chain(d.rules().into_iter().map(|it| At::Rule(it.id))).collect()
    }

    /// Nothing is open, and the keys are nowhere.
    fn shuts(&mut self) {
        (self.at, self.open, self.field, self.reads, self.led) = (None, None, None, false, None);
        (self.first, self.had) = (None, false);
    }

    /// Nothing is chosen any longer.
    fn lets_go(&mut self, d: &mut Desk) {
        self.chosen.clear();
        self.through.key(d, Go::Unmark);
    }

    /// Back in the list, where one was.
    fn closes(&mut self) {
        (self.open, self.reads) = (None, false);
    }

    /// The decision that is read as a question.
    fn card_read(&self) -> Option<DecisionId> {
        let read = self
            .through
            .open()
            .filter(|_| self.mail && self.reads && !matches!(self.open, Some(At::Talk(_) | At::Letter(_))));
        if let Some(nova_desk::through::At::Need(nova_desk::Need::Decision(id))) = read { Some(id) } else { None }
    }

    /// One thing of the Inbox has the page.
    fn reading(&self) -> bool {
        matches!(self.open, Some(At::Talk(_) | At::Letter(_)))
            || self.mail && self.reads && self.through.open().is_some_and(|at| self.asks(at))
    }

    /// The questions are there, and with them their keys.
    fn asks_here(&self) -> bool {
        self.mail && self.plain && !matches!(self.only, Some(Only::Works | Only::Sent))
    }

    /// Escape has something to leave there.
    fn goes_back(&self, d: &Desk) -> bool {
        let look = &d.came().look;
        self.at.is_some()
            || !matches!(self.only, None | Some(Only::All))
            || self.mail && (look.which != Which::Open || look.feed.is_some() || !d.table().sift.is_empty())
    }

    /// This one stands in the list that shows.
    fn asks(&self, at: nova_desk::through::At) -> bool {
        if let nova_desk::through::At::Away(_) = at { self.mail && self.later } else { self.asks_here() }
    }

    /// One of the Inbox gets large, or a line again. The keys are there from now on.
    fn turns(&mut self, at: nova_desk::through::At) {
        (self.at, self.first) = (None, None);
        self.through.toggle(at);
    }

    fn toggle(&mut self, at: At) {
        (self.at, self.field) = (Some(at), None);
        self.open = (self.open != Some(at)).then_some(at);
    }

    /// One more, or one less, that something is done with together.
    fn pick(&mut self, id: ThingId) {
        if self.picked.contains(&id) { self.picked.retain(|it| *it != id) } else { self.picked.push(id) }
    }

    /// The keys go on to the next of its kind.
    fn goes(&mut self, d: &Desk, at: At, title: String, chose: &'static str, what: What) {
        let groups = self.groups(d);
        let kind = std::mem::discriminant(&at);
        let all: Vec<At> =
            groups.iter().flat_map(|it| &it.1).copied().filter(|it| std::mem::discriminant(it) == kind).collect();
        let here = all.iter().position(|it| *it == at).unwrap_or(all.len());
        self.at = all.get(here + 1).or(here.checked_sub(1).and_then(|at| all.get(at))).copied();
        let place = |(after, (name, rows)): (usize, &(String, Vec<At>))| {
            Some((name.clone(), after, rows.iter().position(|row| *row == at)?))
        };
        let (group, after, above) = groups.iter().enumerate().find_map(place).unwrap_or_default();
        self.count += 1;
        let at_once = d.now();
        let until = at_once + if let What::Forgot(..) = what { UNDO_SENTENCE } else { UNDO };
        let waits = self.panel.is_none() && self.find.trim().is_empty() && d.memory_as() == MemoryAs::Picture;
        let of = self.panel.clone().or(waits.then_some(Known::Waits));
        let find = self.find.clone();
        let panels = if of.is_some() && matches!(what, What::Forgot(..)) { panels::all(d) } else { vec![] };
        let stood = panels.iter().enumerate().find(|it| Some(&it.1.of) == of.as_ref());
        let stood = stood.map(|(n, it)| (n, it.used)).unwrap_or_default();
        self.gone.push(Gone {
            id: self.count,
            list: self.list,
            title,
            chose,
            group,
            after,
            above,
            at: at_once,
            until,
            what,
            find,
            of,
            stood,
        });
    }

    fn settle(&mut self, d: &mut Desk, all: Vec<ThingId>) {
        let Some(first) = all.first().copied() else { return };
        // One after the other they are one line, which stays where the first of them stood.
        let before = self.gone.iter().position(|it| it.list == self.list && matches!(it.what, What::Settled(_)));
        let before = before.map(|at| self.gone.remove(at));
        let mut gone = all.clone();
        if let Some(Gone { what: What::Settled(those), .. }) = &before {
            gone.splice(0..0, those.iter().copied().filter(|id| !all.contains(id)));
        }
        let title = match gone.len() {
            1 => d.thing(first).map(|it| it.name.clone()).unwrap_or_default(),
            n => format!("{n} that were done"),
        };
        self.goes(d, At::Agent(first), title, "Settled", What::Settled(gone));
        if let (Some(before), Some(now)) = (before, self.gone.last_mut()) {
            let over = now.group == before.group && now.above < before.above;
            (now.id, now.group, now.above) = (before.id, before.group, before.above - usize::from(over));
        }
        // What is put away last stands first, so the first of them goes last.
        all.into_iter().rev().for_each(|id| d.settle(id, true));
    }

    fn forget(&mut self, d: &mut Desk, id: MemoryId) {
        let Some(it) = d.memory_of(id).cloned() else { return };
        let computer = d.memories().iter().find(|it| it.id == id).map_or(0, |it| it.at);
        let keys = self.at;
        self.goes(d, At::Sentence(id), it.text.clone(), "Forgotten", What::Forgot(computer, Box::new(it)));
        // Forgotten with the pointer it leaves the keys where they are.
        if keys != Some(At::Sentence(id)) {
            self.at = keys;
        }
        (self.open, self.field) =
            (self.open.filter(|it| *it != At::Sentence(id)), self.field.filter(|it| *it != Field::Sentence(id)));
        d.forget_memory(id);
    }

    fn remove(&mut self, d: &Desk, at: At, title: String, what: What) {
        self.open = self.open.filter(|it| *it != at);
        self.goes(d, at, title, "Removed", what);
    }

    fn remove_routine(&mut self, d: &Desk, id: RoutineId) {
        if let Some(it) = d.routine(id) {
            self.remove(d, At::Routine(id), it.called(), What::Routine(id));
        }
    }

    fn remove_server(&mut self, d: &Desk, id: ServerId) {
        if let Some(it) = d.server(id) {
            let title = nova_desk::services::known(it).map_or_else(|| it.name.clone(), |s| s.name.into());
            self.remove(d, At::Connected(Row::Server(id)), title, What::Server(id));
        }
    }

    fn gone_of(&self, keep: impl Fn(&What) -> bool) -> Vec<&Gone> {
        self.gone.iter().filter(|it| keep(&it.what)).collect()
    }

    fn removing(&self, at: At) -> bool {
        self.gone.iter().any(|it| match (&it.what, at) {
            (What::Routine(a), At::Routine(b)) => *a == b,
            (What::Server(a), At::Connected(Row::Server(b))) => *a == b,
            _ => false,
        })
    }

    fn undo(&mut self, d: &mut Desk, id: u64) {
        let Some(at) = self.gone.iter().position(|it| it.id == id) else { return };
        match self.gone.remove(at).what {
            What::Settled(all) => all.into_iter().for_each(|id| d.settle(id, false)),
            What::Forgot(computer, it) => {
                let id = d.recall(computer, *it);
                self.at = self.at.map(|_| At::Sentence(id));
            }
            What::Routine(id) => self.at = Some(At::Routine(id)),
            What::Server(id) => self.at = Some(At::Connected(Row::Server(id))),
        }
    }
}

/// How far the clock at the wall is ahead in a test that goes by the day.
#[cfg(test)]
thread_local!(pub static AHEAD: std::cell::Cell<Option<Ms>> = const { std::cell::Cell::new(None) });

/// How far the clock at the wall is ahead here.
pub fn wall() -> Ms {
    #[cfg(test)]
    if let Some(it) = AHEAD.get() {
        return it;
    }
    i64::from(chrono::Local::now().offset().local_minus_utc()) * 1_000
}

/// The one way in which something changes on the page Connections.
fn links<T>(nova: &mut Nova, does: impl FnOnce(&mut Page, &mut Desk) -> T) -> T {
    let mut page = nova.my::<Links>().0.take();
    let clock = nova.clock;
    let out = nova.act(|d| {
        page.turn(d, clock);
        let out = does(&mut page, d);
        page.turn(d, clock);
        if std::mem::take(&mut page.left) {
            page.connected.adds.leave(d);
        }
        for drop in std::mem::take(&mut page.drops) {
            if let What::Server(id) = drop {
                d.do_server(nova_model::servers::DoServer::Drop { id });
            }
        }
        std::mem::take(&mut page.asks).into_iter().for_each(|row| nova_desk::connected::ask(d, row));
        if std::mem::take(&mut page.counts) {
            d.ask_server_uses();
        }
        if std::mem::take(&mut page.looks) {
            d.ask_own_skills();
        }
        std::mem::take(&mut page.skills.wants).into_iter().for_each(|project| d.ask_skills(project));
        out
    });
    nova.my::<Links>().0.replace(page);
    out
}

/// The one way in which something changes in all the others.
fn change<T>(nova: &mut Nova, does: impl FnOnce(&mut Page, &mut Desk) -> T) -> T {
    let mut page = nova.my::<Mine>().0.take();
    let clock = nova.clock;
    let mut back = None;
    let out = nova.act(|d| {
        d.wall(wall());
        page.turn(d, clock);
        let out = does(&mut page, d);
        back = page.gets_back(d);
        page.comes_there(d);
        match page.open {
            Some(At::Talk(id)) => d.open_talk(id),
            _ => d.shut_talk(),
        }
        if let Some(id) = page.asks_pull.take() {
            d.open_pull(id);
        }
        if std::mem::take(&mut page.left) {
            d.look_for(|it| (it.which, it.worth) = (Default::default(), it.worth || it.count > 0));
            if d.front() == View::Control
                && page.list == List::Inbox
                && let Some(was) = page.was.take()
                // One is led to something else there.
                && !page.reading()
                && page.led.is_none()
            {
                page.stands_again(d, was);
                page.comes_there(d);
            }
        }
        page.turn(d, clock);
        page.keeps_words(d);
        for drop in std::mem::take(&mut page.drops) {
            if let What::Routine(id) = drop {
                d.do_routine(DoRoutine::Drop { id });
            }
        }
        out
    });
    let lost = std::mem::take(&mut page.lost);
    let (emptied, stood) = (std::mem::take(&mut page.emptied), page.stood);
    nova.my::<Mine>().0.replace(page);
    back.into_iter().for_each(|it| writing::puts_back(nova, it));
    if emptied {
        panels::comes_back(nova, stood);
    }
    if lost {
        came::empties(nova);
        nova.tell("This email wasn't found");
    }
    out
}

/// An answer in the Inbox, and what the window still has to do for it.
fn answers(nova: &mut Nova, does: impl FnOnce(&mut Through, &mut Desk) -> Then) {
    let answered = |page: &mut Page, d: &mut Desk| {
        let had = page.through.justs().count();
        let then = does(&mut page.through, d);
        // The person did it, so the next line comes to its place.
        page.had &= page.through.justs().count() <= had;
        then
    };
    match change(nova, answered) {
        Then::Nothing => {}
        Then::Goes => nova.focus_box(),
        Then::Browse(url) => nova.system(move |host| _ = host.open_url(&url)),
        Then::SignIn(id) => connect::sign_in(nova, id),
        // They hang on the box of its talk, which may only just be coming.
        Then::Model(thing) => nova.later(move |doc, _| hand(doc, move |n| crate::talk::choose_model(n, thing))),
        Then::Folder(thing) => nova
            .later(move |doc, _| hand(doc, move |n| crate::talk::projects::choose(n, thing, format!("paper-{thing}")))),
        Then::Sessions(thing, ask) => {
            _ = crate::left::bring::answers(nova, thing, ask, &nova_model::Answer::Picked(vec![0]))
        }
        Then::Say(words) => nova.tell(words),
    }
}

/// Something is written in place of this from now on. The field has the keyboard, and what stood there is chosen.
fn write(nova: &mut Nova, field: Field) {
    of(nova, field, |page| {
        (page.field, page.typed) = (Some(field), false);
        if let Field::Say(id) = field {
            (page.at, page.open) = (Some(At::Agent(id)), Some(At::Agent(id)));
        }
    });
    nova.focus_on(if let Field::Routine(_) = field { itself::WHEN } else { row::WORDS }, None);
}

/// Enter in the field.
fn written(nova: &mut Nova, field: Field, text: &str) {
    let text = text.trim();
    match field {
        Field::Sentence(id) => return writing::enters(nova, id, text),
        // Without words this drops it.
        Field::Rule(id) => nova.act(|d| d.reword_rule(id, text)),
        Field::Nick(_) if text.chars().count() > nova_model::NICK => {
            return nova.tell(format!("{} characters at most.", nova_model::NICK));
        }
        Field::Nick(at) => nova.act(|d| d.call(at, text)),
        _ if text.is_empty() => {}
        Field::Say(id) => nova.say_to(id, text),
        Field::SayAll => {
            let all = change(nova, |page, _| std::mem::take(&mut page.picked));
            nova.act(|d| d.say_to_all(&all, text));
        }
        Field::Search => {
            if !nova.act(|d| d.search_with(text)) {
                return nova.tell("Use %s where the search words go, like example.org/find?q=%s.");
            }
        }
        // It has three fields, see `itself::saves`.
        Field::Routine(_) => return,
        Field::Limits(id) => {
            let numbers: Vec<u32> = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
            let Some((a_day, minutes)) =
                numbers.first().copied().zip(numbers.get(1).copied()).filter(|(a, b)| *a > 0 && *b > 0)
            else {
                return nova.tell("For example: 20 runs a day, 30 minutes each");
            };
            nova.act(|d| d.do_routine(DoRoutine::Limit { id, a_day, minutes }));
        }
    }
    of(nova, field, Page::unwrite);
}

/// Changes the page that has this field.
fn of(nova: &mut Nova, field: Field, does: impl FnOnce(&mut Page)) {
    if let Field::Nick(_) = field { links(nova, |page, _| does(page)) } else { change(nova, |page, _| does(page)) }
}

fn visit(nova: &mut Nova, thing: ThingId, item: Option<nova_model::ItemId>) {
    if nova.desk.nova() == Some(thing) {
        return reach::show(nova);
    }
    nova.act(|d| d.go_to(thing, item));
    nova.focus_box();
}

/// The keys are for the Inbox itself, and Tab begins in it.
pub fn inbox(doc: &mut Document) {
    match drawn(doc, ".centre.inbox") {
        Some(all) => doc.focus(all),
        None => doc.blur(),
    }
}

/// It has no place elsewhere, so it is read here.
pub fn reads(nova: &mut Nova, of: About) {
    inbox::opens(nova, of, View::Control);
}

/// The key that lets a pane fill the room, and at the side of a session the Inbox is one. So it is no Enter here: it opens
/// nothing, and sends nothing that one still writes.
fn fills(ev: &Event) -> bool {
    ev.key == Some(Key::Enter) && ev.mods.primary && ev.mods.shift
}

/// A key that nothing in the page took. True when it was for this page.
pub fn key(doc: &mut Document, ev: &mut Event, held: bool) -> bool {
    if shop::key(doc, ev, held) {
        return true;
    }
    let set = doc.top_layer().and_then(|it| settings_in(doc, it));
    let here = |what: &str| doc.query_all(what).is_ok_and(|all| !all.is_empty());
    // Beside a session the keys are for it only while it has them. All else is for the talk.
    let small = set.is_none() && beside::small(doc).is_some();
    if small && !beside::has_keys(doc) {
        return false;
    }
    // Whoever has the keyboard in the list of the window or in the tabs does not mean all letters, and clears none. Where
    // there are no letters all of it is all that one reads, as everywhere.
    let elsewhere = doc.focused().is_some_and(|it| doc.closest(it, ".inbox").is_none());
    let writes = elsewhere || doc.focused().is_some_and(|it| doc.matches(it, "textarea, input"));
    if ev.mods.primary
        && !ev.mods.shift
        && !ev.mods.alt
        && ev.key == Some(Key::Char('a'))
        && doc.top_layer().is_none()
        && !writes
        && here("#take-all:not(:disabled)")
    {
        ev.prevent();
        if !held {
            hand(doc, sifts::takes_all);
        }
        return true;
    }
    // Words that the pointer marked go first.
    let copies = ev.mods.primary && !ev.mods.shift && !ev.mods.alt && ev.key == Some(Key::Char('c'));
    if copies && doc.top_layer().is_none() && !writes && here(".mail.marking") && selection_text(doc).is_empty() {
        ev.prevent();
        if !held {
            hand(doc, table::copies);
        }
        return true;
    }
    let opens = ev.mods.primary && ev.key == Some(Key::Enter) && !fills(ev);
    if opens && doc.top_layer().is_none() && !writes && here(".mail-one") {
        ev.prevent();
        if !held {
            hand(doc, |n| {
                let is = n.see::<Mine>().0.borrow().here();
                if let Some(is) = is
                    && !table::goes(n, is)
                {
                    table::shows_beside(n, is);
                }
            });
        }
        return true;
    }
    if ev.mods.primary || ev.mods.secondary || doc.top_layer().is_some() && set.is_none() {
        return false;
    }
    // Who looks for something goes from one that was found to the next, and writes on.
    let by = if let Some(Key::Up) = ev.key { -1 } else { 1 };
    if matches!(ev.key, Some(Key::Up | Key::Down)) && !ev.mods.alt && here(came::FIELD) {
        let field = doc.get_element_by_id(&came::FIELD[1..]);
        if field.is_some() && doc.focused() == field {
            ev.prevent();
            // Beside a session, and where both would be too narrow, it would lie over the list.
            let shows = field
                .and_then(|it| doc.closest(it, ".inbox"))
                .is_some_and(|it| !doc.has_class(it, "small") && doc.box_size(it).w > BOTH);
            hand(doc, move |n| goes_on(n, by, shows));
            return true;
        }
    }
    let focused = doc.focused().filter(|it| !doc.matches(*it, ".inbox"));
    if !here(".centre") || focused.is_some_and(|it| doc.matches(it, "textarea, input")) {
        return false;
    }
    if set.is_none() && !ev.mods.alt && letter::hears(doc, ev) {
        return true;
    }
    let here = |what: &str| doc.query_all(what).is_ok_and(|all| !all.is_empty());
    let arrow = matches!(ev.key, Some(Key::Left | Key::Right | Key::Up | Key::Down));
    if arrow && set.is_none() && here(".panel-place.here") {
        let (key, along) = (ev.key.unwrap(), ev.mods.alt);
        let to = if along { None } else { panels::walks(doc, key) };
        // Under the last of them the list goes on.
        if along || to.is_some() || matches!(key, Key::Left | Key::Right) {
            ev.prevent();
            if let Some(here) = drawn(doc, ".panel-place.here").filter(|_| along) {
                crate::moving::by_key(doc, here);
            }
            hand(doc, move |n| {
                if along {
                    return panels::takes_along(n, matches!(key, Key::Left | Key::Up));
                }
                to.into_iter().for_each(|to| change(n, |page, _| page.at = Some(to)));
                n.later(|doc, _| panels::in_sight(doc));
            });
            return true;
        }
    }
    if ev.mods.alt {
        let nth = if let Some(Key::Char(c @ '1'..='6')) = ev.key { c as usize - '1' as usize } else { return false };
        if small {
            return false;
        }
        if set.is_none() && !held {
            ev.prevent();
            let only = FIVE.get(nth).copied().unwrap_or(Only::All);
            hand(doc, move |n| came::part(n, only, Default::default()));
        }
        return set.is_none();
    }
    let is = match ev.key {
        // It is for the button that has the ring.
        Some(Key::Enter) if focused.is_some() && focused != set => {
            return false;
        }
        // One step back at a time, and from its lines it closes. The way back of what was cleared there is no step.
        Some(Key::Escape) if small && !here(".small :is([data-does=none], .mail-reads, .small-find)") => return false,
        Some(Key::Escape) if !here(".centre-picked, .inbox.goes-back, .mail-reads, .small-find") => {
            return false;
        }
        Some(it @ (Key::Enter | Key::Escape | Key::Up | Key::Down | Key::Left | Key::Right)) => it,
        Some(Key::Char(c @ ('1'..='9' | 'X'))) => Key::Char(c),
        Some(Key::Delete | Key::Backspace) if here("#take-all") && !elsewhere => Key::Char('e'),
        Some(Key::Delete | Key::Backspace) if here(".knows.here") && !elsewhere => Key::Delete,
        Some(Key::Char('/')) if set.is_none() && (small || here(came::FIELD) || here("#find-made")) => Key::Char('/'),
        Some(Key::Char(c)) if set.is_none() && here(".mail") && "crfa".contains(c.to_ascii_lowercase()) => {
            Key::Char(c.to_ascii_lowercase())
        }
        Some(Key::Char(c)) if small && "ag".contains(c.to_ascii_lowercase()) => Key::Char(c.to_ascii_lowercase()),
        Some(Key::Char(c)) if "jkezuxls".contains(c.to_ascii_lowercase()) => Key::Char(c.to_ascii_lowercase()),
        // Other letters are not for the box that is behind the settings.
        _ => return set.is_some() && matches!(ev.key, Some(Key::Char(_))),
    };
    ev.prevent();
    // A key that is held goes on through the list, but it does something only once: what comes next was not read yet.
    if !held || matches!(is, Key::Up | Key::Down | Key::Left | Key::Right | Key::Char('j' | 'k')) {
        let more = ev.mods.shift;
        let piece = focused.and_then(|it| library::piece_of(doc, it));
        hand(doc, move |n| {
            library::stands_at(n, piece);
            pressed(n, is, more)
        });
    }
    true
}

/// What was done last with letters or with what agents ask, unless something else was after it.
fn undoes_last(nova: &mut Nova) -> bool {
    let last = {
        let page = nova.see::<Mine>().0.borrow();
        let asks = page.through.undoes().filter(|_| page.asks_here());
        let gone = page.gone.iter().rfind(|it| it.list == page.list).map(|it| it.at);
        // Elsewhere, as among the skills, the key is for what one sees there.
        let came = nova.desk.undoes_came().filter(|_| page.list == List::Inbox);
        came.max(asks).filter(|it| gone.is_none_or(|gone| gone <= *it))
    };
    if let Some((_, id)) = letter::held(&nova.desk).filter(|it| last.is_none_or(|last| last <= it.0)) {
        letter::takes_back(nova, id);
        return true;
    }
    last.into_iter().for_each(|at| undoes(nova, at));
    last.is_some()
}

/// This one, and what the same press did with letters.
fn undoes_one(nova: &mut Nova, id: u64) {
    let at = nova.see::<Mine>().0.borrow().through.just(id).and_then(|it| it.undoes());
    change(nova, |page, d| {
        page.through.undo(d, id);
        if at.is_some() && at == d.undoes_came() {
            d.undo_came();
        }
    });
}

/// All that one press did at that time: "Clear all" takes letters and questions.
fn undoes(nova: &mut Nova, at: Ms) {
    if nova.see::<Mine>().0.borrow().through.undoes() == Some(at) {
        answers(nova, |through, d| through.key(d, Go::TakeBack));
    }
    if nova.desk.undoes_came() == Some(at) {
        change(nova, |_, d| d.undo_came());
    }
}

/// One panel of Memory is open, and nothing is looked for.
fn on_panel(nova: &Nova) -> bool {
    let page = nova.see::<Mine>().0.borrow();
    page.list == List::Inbox && page.only == Some(Only::Memory) && page.panel.is_some() && page.find.trim().is_empty()
}

fn pressed(nova: &mut Nova, key: Key, more: bool) {
    if nova.see::<Mine>().0.borrow().mail && in_table(nova, key, more) {
        return;
    }
    let walks = |nova: &Nova| nova.desk.over() != Over::Settings && nova.see::<Mine>().0.borrow().shows_library();
    if walks(nova) && library::walks(nova, key) {
        return;
    }
    let takes_back = matches!(key, Key::Char('z' | 'u'));
    if takes_back && undoes_last(nova) {
        return;
    }
    let mail = nova.see::<Mine>().0.borrow().mail;
    if mail && key == Key::Char('c') {
        return letter::new(nova);
    }
    let (list, asks) = {
        let page = nova.see::<Mine>().0.borrow();
        // It is for the agent that the keys are at, or takes back what was done with one. No answer is given down there.
        let below = if takes_back { page.gone.iter().any(|it| it.list == List::Inbox) } else { page.at.is_some() };
        (page.list, page.asks_here() && !below)
    };
    match key {
        // The older moments lie to the right.
        Key::Left | Key::Right if on_panel(nova) => return moments::goes(nova, if key == Key::Left { -1 } else { 1 }),
        Key::Left | Key::Right => {
            // The connections have a page of their own, and no key leads there by the way.
            let all: Vec<_> = in_order(nova).into_iter().filter(|it| AWAY.iter().all(|away| away.0 != *it)).collect();
            let Some(at) = all.iter().position(|it| *it == list) else { return };
            let to = at.saturating_add_signed(if key == Key::Left { -1 } else { 1 }).min(all.len() - 1);
            return open(nova, all[to]);
        }
        // First what is marked, then the list that shows alone.
        Key::Escape if on_panel(nova) => panels::closes(nova, true),
        Key::Escape => {
            let stops = {
                let page = nova.see::<Mine>().0.borrow();
                page.finds && !page.reading() && !page.has_taken()
            };
            if stops {
                return came::leaves(nova);
            }
            return change(nova, |page, d| {
                if page.reading() {
                    return page.closes();
                }
                if page.mail && page.has_taken() {
                    return page.lets_go(d);
                }
                // Out of a part of it one comes with one press, wherever the keys are.
                let whole = matches!(page.only, None | Some(Only::All)) && d.came().look.which == Which::Open;
                if page.mail && page.picked.is_empty() && page.at.take().is_some() && whole {
                    return;
                }
                // What is hidden stays so until one says otherwise.
                let sift = &d.table().sift;
                let kept =
                    Sifted { not_who: sift.not_who.clone(), not_feeds: sift.not_feeds.clone(), ..Sifted::default() };
                if page.mail && *sift != kept {
                    return d.make_table(|it| it.sift = kept);
                }
                if page.picked.is_empty() && page.through.marks().is_empty() {
                    page.only = None;
                    if page.mail {
                        // Out of a source one comes to what is important, as with a second press on it.
                        d.look_for(|it| {
                            it.worth |= it.feed.take().is_some();
                            it.which = Which::Open;
                        });
                    }
                }
                page.picked.clear();
                page.through.key(d, Go::Unmark);
            });
        }
        Key::Down | Key::Char('j') => change(nova, |page, d| page.step(d, 1)),
        Key::Up | Key::Char('k') => change(nova, |page, d| page.step(d, -1)),
        _ if asks => {
            let go = match key {
                Key::Enter => Go::Enter,
                Key::Char('e') => Go::Later,
                Key::Char('z' | 'u') => Go::TakeBack,
                Key::Char(c @ ('x' | 'X')) => Go::Mark(c == 'X'),
                Key::Char(c @ '1'..='9') => Go::Nth(c as usize - '1' as usize),
                _ => return,
            };
            answers(nova, |through, d| through.key(d, go));
            // A key that begins to write something leads there.
            if nova
                .see::<Mine>()
                .0
                .borrow()
                .through
                .writes()
                .is_some_and(|it| matches!(it, Writes::Reply(_) | Writes::Own(..)))
            {
                return nova.focus_on(row::WORDS, None);
            }
        }
        Key::Enter => enter(nova),
        Key::Delete => change(nova, |page, d| {
            if let Some(At::Sentence(id)) = page.at {
                page.forget(d, id);
            }
        }),
        Key::Char('z' | 'u') => change(nova, |page, d| {
            if let Some(At::Done(id)) = page.at {
                page.through.undo_decision(d, id);
            } else if let Some(id) = page.gone.iter().rfind(|it| it.list == list).map(|it| it.id) {
                page.undo(d, id);
            }
        }),
        Key::Char('e') => change(nova, |page, d| {
            if let (Some(Only::Done), Some(At::Agent(id))) = (page.only, page.at) {
                page.settle(d, vec![id]);
            }
        }),
        Key::Char('x' | 'X') => change(nova, |page, _| {
            if let Some(At::Agent(id)) = page.at {
                page.pick(id);
            }
        }),
        _ => {}
    }
    // From here on Enter is for the row again, as long as it did not lead away from here.
    nova.later(|doc, nova| {
        match settings_in(doc, doc.root()) {
            Some(set) => doc.focus(set),
            None if !is_seen(nova) => return,
            None => inbox(doc),
        }
        if let Some(row) = drawn(doc, ".centre .here") {
            doc.scroll_into_view(row, ScrollBlock::Nearest);
        }
    });
}

impl Page {
    fn shows_library(&self) -> bool {
        !self.mail && self.only == Some(Only::Library)
    }

    /// Nothing is written any longer. A row that opened for that closes again.
    fn unwrite(&mut self) {
        if let Some(Field::Say(id)) = self.field.take() {
            self.open = self.open.filter(|it| *it != At::Agent(id));
        }
    }

    /// The keys go on from the last question to the rows under it, and back.
    fn step(&mut self, d: &mut Desk, by: isize) {
        let (all, asked) = (self.places(d), self.through.at());
        if self.asks_here() && self.at.is_none() {
            self.through.key(d, if by < 0 { Go::Up } else { Go::Down });
            if by < 0 || self.through.at() != asked {
                return;
            }
        } else if self.asks_here() && by < 0 && self.at == all.first().copied() && asked.is_some() {
            return self.at = None;
        }
        let now = self.at.and_then(|at| all.iter().position(|a| *a == at));
        let to = now.map_or(0, |now| now.saturating_add_signed(by).min(all.len().saturating_sub(1)));
        self.at = all.get(to).copied().or(self.at);
    }
}

/// A key for the table, where one line says enough. False: it is for what lies under it, or beside it.
fn in_table(nova: &mut Nova, key: Key, more: bool) -> bool {
    let did = does_in_table(nova, key, more);
    if did && matches!(key, Key::Down | Key::Up | Key::Char('j' | 'k')) {
        hint::by_key(nova);
    }
    did
}

fn does_in_table(nova: &mut Nova, key: Key, more: bool) -> bool {
    let (is, taken, reads) = {
        let page = nova.see::<Mine>().0.borrow();
        (page.here(), page.has_taken(), page.reading())
    };
    match (key, is) {
        (Key::Down | Key::Char('j'), _) => change(nova, |page, d| page.moves(d, 1, more)),
        (Key::Up | Key::Char('k'), _) => change(nova, |page, d| page.moves(d, -1, more)),
        (Key::Char('e'), _) if taken => table::does_all(nova, table::All::Clear),
        (Key::Char('s'), _) if taken && !more => table::does_all(nova, table::All::Agent),
        (Key::Char('l'), _) if taken => table::does_all(nova, table::All::Later),
        (Key::Char('x'), Some(is)) => change(nova, |page, d| page.takes(d, is, None)),
        (Key::Char('X'), Some(is)) => change(nova, |page, d| page.takes_to(d, is)),
        (Key::Enter, Some(InTable::Asks(_))) if reads => return false,
        (Key::Enter, Some(InTable::Same(key))) => table::unfolds(nova, key),
        (Key::Enter, Some(_)) if reads => change(nova, |page, _| page.closes()),
        (Key::Enter, Some(is)) => table::shows_beside(nova, is),
        (Key::Char('e'), Some(is)) => table::clears(nova, is),
        // With the big key one says something to it first.
        (Key::Char('s'), Some(is)) if more => {
            table::hands(nova, is);
            return true;
        }
        (Key::Char('s'), Some(is)) => table::sends(nova, is, None),
        (Key::Char('l'), Some(is @ (InTable::Talk(_) | InTable::Same(_)))) => {
            let until = nova.desk.later().0;
            table::does(nova, is, DoTalk::Later(until), nova_desk::words::LATER);
        }
        (Key::Char('l'), Some(InTable::Asks(at))) => answers(nova, |through, d| {
            through.stands_at(at);
            through.key(d, Go::Later)
        }),
        (Key::Char('/'), _) => {
            came::searches(nova);
            return true;
        }
        (Key::Char('g'), Some(is)) => {
            beside::gives(nova, is);
            return true;
        }
        (Key::Char(c @ ('r' | 'a' | 'f')), Some(is)) => {
            let small = beside::session(nova).is_some();
            let how = match c {
                'f' => Begins::Forward,
                'a' if !small => Begins::All,
                _ => Begins::Answer,
            };
            match letter::of_line(&nova.desk, is) {
                of @ Some(_) => _ = letter::begins(nova, how, of),
                None if small && c == 'a' => beside::answers(nova, is),
                None => return false,
            }
            return true;
        }
        // Its places stand only in the whole Inbox.
        (Key::Char('1'..='9'), _) if !reads && beside::session(nova).is_some() => {}
        // A line says too little to answer it by a number.
        (Key::Char(n @ '1'..='9'), _) if !reads => ways::nth(nova, n as usize - '1' as usize),
        _ => return false,
    }
    // The line that the keys came to is in sight.
    nova.later(|doc, _| {
        inbox(doc);
        if let Some(row) = drawn(doc, ".mail-row.here") {
            doc.scroll_into_view(row, ScrollBlock::Nearest);
        }
    });
    true
}

/// A page that wide has room for the list and a letter beside each other, as its sheet says.
const BOTH: f32 = 1060.0;

/// From one line to the next while one writes what one looks for. `shows`: its letter has room beside the list, and the first
/// step shows that of the line that is chosen.
fn goes_on(nova: &mut Nova, by: isize, shows: bool) {
    change(nova, |page, d| {
        // One that is read there already goes on with the line.
        let shows = shows || page.reading();
        let is = page.here().filter(|it| shows && !page.reading() && !matches!(it, InTable::Same(_)));
        if is.is_none() {
            page.moves(d, by, false);
        }
        if let Some(is) = is.or_else(|| page.here()).filter(|_| shows) {
            page.stands(is, true);
        }
    });
    nova.later(|doc, _| {
        if let Some(row) = drawn(doc, ".mail-row.here") {
            doc.scroll_into_view(row, ScrollBlock::Nearest);
        }
    });
}

/// The first time its second line, then what it is about.
fn enter(nova: &mut Nova) {
    let (at, open) = {
        let page = nova.see::<Mine>().0.borrow();
        (page.at, page.open)
    };
    match at {
        None => {}
        Some(At::Same(key)) => table::unfolds(nova, key),
        Some(At::Panel(key)) => panels::opens_at(nova, key),
        Some(at @ At::Sentence(id)) if open != Some(at) => {
            let waits = nova.desk.memory_of(id).is_some_and(|it| !it.counts());
            memory::opens(nova, id, waits);
        }
        Some(at) if open != Some(at) => change(nova, |page, _| page.toggle(at)),
        Some(at @ (At::Connected(_) | At::Plugin(_) | At::Skill(_) | At::Done(_) | At::Talk(_))) => {
            change(nova, |page, _| page.toggle(at))
        }
        Some(At::Agent(id)) => visit(nova, id, None),
        // It has the keys itself.
        Some(At::Letter(_)) => {}
        Some(At::Sentence(id)) => write(nova, Field::Sentence(id)),
        Some(At::Routine(id)) => write(nova, Field::Routine(id)),
        Some(At::Rule(id)) => write(nova, Field::Rule(id)),
    }
}

/// The page of the settings on which one presses for a newer Nova is in front.
pub fn is_computers(nova: &Nova) -> bool {
    nova.desk.over() == Over::Settings && nova.see::<Mine>().0.borrow().list == List::Computers
}

/// The settings with this list, over whatever is open. Where it lies in "General", that opens too. The connections are a
/// page of their own, in a tab.
pub fn open(nova: &mut Nova, list: List) {
    if list == List::Agents {
        return connected::all_agents(nova);
    }
    if list == List::Connected {
        // It is no sheet that lies over Nova's own talk, so that goes.
        if nova.is_open(crate::reach::NAME) {
            nova.shut();
        }
        if !connected::in_front(nova) {
            nova.act(|d| d.go(View::Connections));
        }
        links(nova, |_, d| d.ask_server(nova_model::servers::AskServer::Plugins));
        // Who came by key goes on by key there, and who writes meanwhile is not disturbed.
        nova.later(|doc, _| {
            let page = doc.query_all(".shop").ok().and_then(|all| all.first().copied());
            if let Some(page) = page.filter(|_| doc.focused().is_none()) {
                doc.focus(page);
            }
        });
        // The person can have signed out there since, or the site did it.
        return crate::pages::signed::look(nova);
    }
    if GENERAL.contains(&list) {
        nova.act(|d| d.opens_general(true));
    }
    opens(nova, list);
}

/// What was just let in stays in sight, though nothing waits for the person there any more.
fn shows_more(nova: &mut Nova) {
    change(nova, |page, _| page.more = true);
}

/// Its first part shows. Folded again the page stays.
fn general(nova: &mut Nova) {
    if nova.desk.general_is_open() { nova.act(|d| d.opens_general(false)) } else { open(nova, List::Appearance) }
}

fn opens(nova: &mut Nova, list: List) {
    if nova.desk.over() != Over::Settings {
        nova.act(|d| d.run(nova_desk::Command::Settings));
    }
    change(nova, |page, _| {
        page.show(list);
        page.seeks.clear();
    });
    // In a narrow window the row of the pages goes on sideways.
    if let Some((_, name, _)) = SETTINGS.iter().find(|it| it.0 == list) {
        nova.later(move |doc, _| {
            if let Some(it) = doc.get_element_by_id(&format!("list-{name}")) {
                doc.scroll_into_view(it, ScrollBlock::Nearest);
            }
        });
    }
}

/// Where the person looks for it by a word.
pub fn to(nova: &mut Nova, to: nova_desk::Where) {
    use nova_desk::Where;
    match to {
        Where::Memory => itself::inbox(nova, Only::Memory),
        Where::Library => itself::inbox(nova, Only::Library),
        Where::Connections => open(nova, List::Connected),
        Where::Keys => open(nova, List::Keys),
        Where::Routines => itself::show(nova, None),
        Where::Changes => nova.desk.session_here().into_iter().for_each(|it| crate::changes::come(nova, it)),
        Where::Plan => nova.desk.session_here().into_iter().for_each(|it| crate::plans::open(nova, it)),
        Where::Mac => open(nova, List::Computers),
    }
}

/// The settings with this one in sight, and the keyboard on it.
pub fn to_setting(nova: &mut Nova, key: &'static str) {
    let (list, rare) = nova.desk.setting(key).map_or((List::Sessions, true), |it| (page_of(it.sheet()), it.is_rare()));
    let on = if list == List::Agents { ".roster" } else { ".settings-page" };
    to_row(nova, list, rare, format!("{on} #{key}, {on} [id^='{key}-'][aria-checked=true]"));
}

/// The page of the settings of the desk.
fn page_of(sheet: nova_desk::settings::Sheet) -> List {
    use nova_desk::settings::Sheet;
    match sheet {
        Sheet::Look => List::Appearance,
        Sheet::Agents => List::Agents,
        Sheet::Sessions => List::Sessions,
        Sheet::Browser => List::Browser,
        Sheet::Notifications => List::Notifications,
    }
}

/// The same for whatever these words of a sheet name on this page, and the first of it. `rare`: it lies under "More".
pub fn to_row(nova: &mut Nova, list: List, rare: bool, one: String) {
    open(nova, list);
    change(nova, |page, _| page.more |= rare);
    // The sheet comes with the next picture.
    nova.later(move |doc, _| {
        soon(doc, move |n| {
            n.later(move |doc, _| {
                doc.query_all(&one).into_iter().flatten().take(1).for_each(|it| crate::rove::goes(doc, it));
            });
        });
    });
}

/// Where a row leads that an agent left in a talk of this computer.
pub fn leads(nova: &mut Nova, on: Option<HostId>, words: &str) {
    let Some(lead) = Lead::read(words) else { return };
    let (place, to) = (Some(lead.place()), Some(words.to_owned()));
    let here = DoHere { id: Uuid::nil(), deed: Deed::Show, place, what: None, on: None, to };
    nova.act(|d| d.here(&here));
    shows(nova, on, &here);
}

/// Nova opens a list of the settings for the person, a letter, or what stands beside its talk. All else that it does here
/// is the desk's.
pub fn shows(nova: &mut Nova, on: Option<HostId>, it: &DoHere) {
    let list = match it.place {
        _ if it.deed != Deed::Show => return,
        Some(Place::Settings) => List::Appearance,
        Some(Place::Connections) => List::Connected,
        Some(Place::Keys) => List::Keys,
        Some(Place::Routines) => return itself::show(nova, None),
        Some(Place::Memory) => return itself::knows(nova),
        Some(Place::Inbox) => return came::leads(nova, on, it.to.as_deref().and_then(Lead::read)),
        _ => return,
    };
    open(nova, list);
}

/// The gear in the foot: the settings come, and with the same press again they go.
pub fn come(nova: &mut Nova) {
    let there = nova.desk.over() == Over::Settings;
    let first = if cards::first(nova) { List::SetUp } else { List::Appearance };
    if there { nova.shut() } else { opens(nova, first) }
}

/// Memory or Library, when one of them is in front.
fn kept(nova: &Nova) -> Option<Only> {
    let only = nova.see::<Mine>().0.borrow().only;
    only.filter(|it| matches!(it, Only::Memory | Only::Library) && nova.desk.front() == View::Control)
}

/// The Inbox is in sight, whole or beside a session.
pub fn is_seen(nova: &Nova) -> bool {
    nova.desk.front() == View::Control || beside::session(nova).is_some()
}

/// The Inbox, also from these two.
pub fn front(nova: &mut Nova) {
    let kept = kept(nova).is_some();
    nova.act(|d| d.go(View::Control));
    if kept {
        change(nova, |page, _| {
            page.only = None;
            page.shuts();
        });
    }
}

/// Before each picture. When the settings closed, nothing is open or half written there any longer.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    beside::turn(nova);
    attached::turn(nova);
    let now = crate::nova::now();
    let (list, only, flush) = {
        let page = nova.see::<Mine>().0.borrow();
        (page.list, page.only, page.gone.iter().any(|it| it.what.is_drop() && it.until <= now))
    };
    if flush || nova.desk.over() != Over::Settings && list != Page::rests(&nova.desk) {
        change(nova, |_, _| ());
    }
    let (seen, flush) = {
        let page = nova.see::<Links>().0.borrow();
        (page.seen, page.gone.iter().any(|it| it.until <= now))
    };
    let front = connected::shows(&nova.desk);
    if flush || seen != front {
        links(nova, |_, _| ());
    }
    if nova.see::<Links>().0.borrow().helps {
        let next = shop::helps(nova);
        links(nova, |page, _| (page.helps, page.next) = (false, next));
    }
    shop::holds(nova);
    let rights = crate::over::rights::turn(
        nova,
        cfg!(target_os = "macos") && nova.desk.over() == Over::Settings && list == List::Computers,
    );
    let cards = cards::turn(nova);
    nova.see::<Mine>().0.borrow_mut().begins_new = cards::first(nova);
    if (reach::sees_does(nova) && nova.desk.at_library()
        || only == Some(Only::Library) && nova.desk.front() == View::Control)
    {
        if nova.desk.library_due() {
            nova.act(Desk::ask_library);
        }
        // How much there is of each group one knows only of all of it.
        if nova.desk.library_goes_on() {
            nova.act(Desk::ask_older_library);
        }
        if nova.desk.find_due() {
            nova.act(Desk::find_again);
        }
    }
    // What one writes is kept wherever one goes meanwhile.
    if nova.desk.writing_due().is_some_and(|at| at <= now) {
        nova.act(Desk::writing_turn);
    }
    let writes = nova.desk.writing_due();
    if only == Some(Only::Memory) && nova.desk.front() == View::Control && nova.desk.given_due() {
        nova.act(Desk::ask_given);
    }
    if on_panel(nova) && nova.desk.front() == View::Control {
        moments::asks(nova);
    }
    if only != Some(Only::Library) || nova.desk.front() != View::Control {
        library::closes(nova);
    }
    // What came in is asked for while it shows.
    let mut came = None;
    if list == List::Inbox && is_seen(nova) {
        let waits = |page: &Page| page.asks_pull.is_some() || page.is_led(&nova.desk);
        if waits(&nova.see::<Mine>().0.borrow()) {
            change(nova, |_, _| ());
        }
        sifts::opens(nova);
        if nova.desk.came().just.as_ref().is_some_and(|it| it.until <= now) {
            nova.act(Desk::came_turn);
        }
        if nova.desk.came_due().is_some_and(|at| at <= now) {
            nova.act(Desk::look_at_came);
        }
        came = nova.desk.came_due().into_iter().chain(nova.desk.came().just.as_ref().map(|it| it.until)).min();
    } else if nova.desk.has_letter_going() {
        // Whoever pressed Send hears also elsewhere when it did not go.
        if nova.desk.came_due().is_some_and(|at| at <= now) {
            nova.act(Desk::look_at_came);
        }
        came = nova.desk.came_due();
    }
    // The rows of the services say how much of them is in the Inbox, and the settings who sorts it.
    if front || list == List::Notifications && nova.desk.over() == Over::Settings {
        if nova.desk.came_due().is_some_and(|at| at <= now) {
            nova.act(Desk::look_at_came);
        }
        // Beside the Inbox in the same tab, what goes there at its time is the earlier one.
        came = came.into_iter().chain(nova.desk.came_due()).min();
    }
    let came = came.into_iter().chain(writes).min().map(|at| nova.clock + (at - now).max(0) as f64 / 1000.0);
    let still = nova.see::<Mine>().0.borrow().own.turn();
    if still.is_some_and(|at| at <= nova.clock) {
        own::keeps(nova);
    }
    let next = connect::turn(nova).into_iter().chain(still.filter(|at| *at > nova.clock)).reduce(f64::min);
    let ends = |page: &Page| page.gone.iter().filter(|it| it.what.is_drop()).map(|it| it.until).min();
    let gone = [ends(&nova.see::<Mine>().0.borrow()), ends(&nova.see::<Links>().0.borrow())];
    let gone = gone.into_iter().flatten().min();
    next.into_iter()
        .chain(rights)
        .chain(cards)
        .chain(came)
        .chain(gone.map(|at| nova.clock + (at - now).max(0) as f64 / 1000.0))
        .reduce(f64::min)
}

/// The settings lie over the window, and nothing over them.
pub fn settings_on_top(doc: &Document) -> bool {
    doc.top_layer().is_some_and(|it| settings_in(doc, it).is_some())
}

/// The settings under this node. They have the keyboard as long as no field of theirs has it.
fn settings_in(doc: &Document, at: NodeId) -> Option<NodeId> {
    drawn_in(doc, at, ".sheet:not(.bye) .set")
}

/// Something of these pages changed, like how far a service is that one connects.
pub fn changed(news: &News) -> bool {
    news.own::<Mine>()
        || news.own::<Links>()
        || news.own::<itself::Opened>()
        || news.own::<beside::Small>()
        || news.own::<hint::Rests>()
        || news.own::<whole::Whole>()
}

/// Something in the list Connected waits for a sign-in or a program.
pub fn waits(nova: &Nova) -> bool {
    nova.see::<Links>().0.borrow().connected.waiting(&nova.desk).next().is_some()
}

/// How far the program of GitHub is, for its row.
pub fn gets(nova: &Nova) -> Gets {
    nova.see::<Links>().0.borrow().connected.gets.clone()
}

pub fn set_gets(nova: &mut Nova, it: Gets) {
    links(nova, |page, _| page.connected.gets = it);
}

/// The three groups in numbers, and what one press can give this computer. Nothing with one computer.
pub fn sum(nova: &Nova) -> Option<Sum> {
    nova.see::<Links>().0.borrow().connected.sum(&nova.desk)
}

/// What one press can sign in to here, also with one computer.
pub fn lacks(nova: &Nova) -> Vec<nova_desk::works::Lack> {
    nova.see::<Links>().0.borrow().connected.lacks(&nova.desk)
}

fn lacks_github(nova: &Nova) -> bool {
    nova.see::<Links>().0.borrow().connected.lacks_github(&nova.desk)
}

/// How far the sign-in to this agent is, for its row.
pub fn signs(nova: &mut Nova, agent: &str, it: Option<Signs>) {
    if signs_of(nova, agent) != it {
        links(nova, |page, _| match it {
            Some(it) => _ = page.connected.signs.insert(agent.into(), it),
            None => _ = page.connected.signs.remove(agent),
        });
    }
}

pub fn signs_of(nova: &Nova, agent: &str) -> Option<Signs> {
    nova.see::<Links>().0.borrow().connected.signs.get(agent).copied()
}

/// Somebody signed in to it here: its row goes up while they watch, and says so for a moment.
pub fn is_in(nova: &mut Nova, want: &Want) {
    let clock = nova.clock;
    links(nova, |page, d| {
        page.connected.goes_up(d, want);
        page.rises.set(true);
        if let Want::Agent(name) = want {
            page.plugs.signs(name, clock);
        }
    });
}

/// Why this agent did not come, for its row, until it is pressed again.
pub fn set_failed(nova: &mut Nova, agent: &str, why: Option<String>) {
    if why.is_none() && !nova.see::<Links>().0.borrow().connected.failed.contains_key(agent) {
        return;
    }
    links(nova, |page, _| match why {
        Some(why) => _ = page.connected.failed.insert(agent.into(), why),
        None => _ = page.connected.failed.remove(agent),
    });
}

/// The window is in front again, perhaps from a sign-in in the browser or in a terminal.
pub fn back(nova: &mut Nova) {
    // An agent is asked by a press, or while the sign-in that was begun here runs (`first::back`).
    let is = |it: &Row| !matches!(it, Row::Agent(_));
    let rows: Vec<_> = nova.see::<Links>().0.borrow().connected.waiting(&nova.desk).filter(is).collect();
    if !rows.is_empty() {
        links(nova, |page, _| page.asks.extend(rows));
    }
}

/// Which of them this is.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    Inbox,
    /// The same beside a session, in either of its places.
    Small,
    Settings,
    /// The page Connections, in a tab.
    Connections,
    /// Beside Nova's talk where there is room, or `over` it.
    Nova {
        over: bool,
    },
}

impl Is {
    /// Its page is looked at again.
    fn looks(self, nova: &mut Nova) {
        if self == Self::Connections { links(nova, |_, _| ()) } else { change(nova, |_, _| ()) }
    }
}

pub struct Control {
    at: NodeId,
    is: Is,
    /// When something here is over, by the window clock and by wall clock.
    due: Option<f64>,
    due_wall: Option<Ms>,
    /// What the Inbox has, of which only those in sight are drawn.
    lines: Option<NodeId>,
    /// The talk that was drawn last, and how much was said in it.
    said: Option<(Id, usize)>,
    /// The place that shows, in the row where they stand beside each other, and how wide that was when it came into sight.
    chosen: Option<(NodeId, f32)>,
    /// So far down one was when one left it, until all of that is here.
    down: Option<Down>,
    /// Until then what one reads does not move to what was said last.
    quiet: f64,
    /// Which page of Connections was drawn last, and how far down one was on each.
    stood: shop::Places,
}

struct Down {
    /// In the list, and in what one read there.
    to: [f32; 2],
    /// Where they were put last. Whoever moves one of them since then wants to be somewhere else.
    put: [Option<f32>; 2],
    since: f64,
}

impl Down {
    /// True: they are there, or need not go there any more.
    fn stands(&mut self, doc: &mut Document, page: NodeId) -> bool {
        let mut all = true;
        for (n, what) in [".mail-list", ".mail-open"].into_iter().enumerate() {
            if self.to[n] == 0.0 {
                continue;
            }
            let Some(at) = drawn_in(doc, page, what) else {
                all = false;
                continue;
            };
            doc.rect(at);
            if self.put[n].is_some_and(|put| (doc.node(at).scroll.y - put).abs() > 1.0) {
                continue;
            }
            // What it has does not reach so far yet.
            let is = self.to[n].min(doc.max_scroll(at).y);
            doc.set_scroll(at, 0.0, is);
            self.put[n] = Some(is);
            all &= is >= self.to[n] - 1.0;
        }
        all
    }
}

/// What came meanwhile is here by then, or it does not come.
const AGAIN: f64 = 2.0;

impl Control {
    fn of(at: NodeId, is: Is) -> Self {
        let (due, due_wall, lines, said, chosen, down) = Default::default();
        Self { at, is, due, due_wall, lines, said, chosen, down, quiet: 0.0, stood: Default::default() }
    }

    pub fn settings(at: NodeId) -> Self {
        Self::of(at, Is::Settings)
    }

    pub fn connections(at: NodeId) -> Self {
        Self::of(at, Is::Connections)
    }

    pub fn beside_nova(at: NodeId, over: bool) -> Self {
        Self::of(at, Is::Nova { over })
    }

    /// The Inbox beside a session. It comes and goes between two places, so nothing of the page is left behind here.
    pub fn small(at: NodeId) -> Self {
        Self::of(at, Is::Small)
    }

    /// The Inbox.
    pub fn new(doc: &mut Document, at: NodeId, nova: &Nova) -> Self {
        let down;
        {
            let mut page = nova.see::<Mine>().0.borrow_mut();
            if std::mem::take(&mut page.stays) {
                page.was = None;
                page.down.take();
            } else if !(page.whole_one && page.mail) {
                // Of Memory and the Library one sees the first page, as ever.
                page.leave();
            }
            page.whole_one = page.was.is_none();
            down = Some(Down { to: page.down.get(), put: [None; 2], since: nova.clock });
        }
        // Whoever comes by key has the keys on the page, and not on what they had at the left. Nobody is over it yet.
        doc.blur();
        soon(doc, |n| {
            n.focus_box();
            change(n, |_, d| d.hold_needs(false));
        });
        let quiet = nova.clock + if down.as_ref().is_some_and(|it| it.to[1] > 0.0) { AGAIN } else { 0.0 };
        Self { down, quiet, ..Self::of(at, Is::Inbox) }
    }
}

impl Area for Control {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| {
            matches!(
                show,
                Show::Control
                    | Show::List
                    | Show::Thing(_)
                    | Show::Tabs
                    | Show::Computers
                    | Show::Models
                    | Show::Box(_)
            )
        };
        let live = || matches!(self.is, Is::Nova { .. }) && now::changed(news);
        if !live()
            && !news.any(about)
            && !changed(news)
            && !news.own::<crate::setup::Said>()
            && !news.own::<crate::devices::Devices>()
            && !news.own::<crate::pages::Web>()
            && !news.own::<crate::pages::crossing::Crossing>()
            && !news.own::<crate::over::Asks>()
            && !news.own::<crate::first::round::Round>()
            && !news.own::<crate::over::rights::Page>()
            && !(self.is == Is::Settings && (news.own::<cards::Cards>() || crate::first::changed(news)))
        {
            return;
        }
        if let Is::Nova { over } = self.is {
            let wide = reach::panel(nova);
            if !over && wide == 0.0 {
                self.due = None;
                return itself::beside(doc, self.at, nova, None);
            }
            // They lie over it, and what is open is theirs.
            if nova.desk.over() == Over::Settings {
                return;
            }
        }
        // They lie over it, and what is open is theirs.
        if matches!(self.is, Is::Inbox | Is::Small | Is::Connections) && nova.desk.over() == Over::Settings {
            return;
        }
        let its = if self.is == Is::Connections { &nova.see::<Links>().0 } else { &nova.see::<Mine>().0 };
        let page = &mut *its.borrow_mut();
        self.due = page.turn(&nova.desk, nova.clock);
        self.due_wall = self.due.map(|at| nova.desk.now() + ((at - nova.clock).max(0.0) * 1000.0) as Ms);
        let waits =
            page.left || page.emptied || page.writing.is_some() && page.field.is_none() || nova.desk.has_not_known();
        if !page.asks.is_empty() || !page.drops.is_empty() || !page.skills.wants.is_empty() || waits {
            let is = self.is;
            soon(doc, move |n| is.looks(n));
        }
        let page = &*page;
        match self.is {
            Is::Settings => return settings(doc, self.at, nova, page),
            Is::Connections => {
                let was = page.rises.take().then(|| shop::stand(doc)).unwrap_or_default();
                self.stood.leaves(doc, self.at, page);
                shop::draw(doc, self.at, nova, page);
                return shop::rises(doc, &was);
            }
            Is::Nova { over: true } => {
                itself::draw(doc, self.at, nova, page, true);
                return;
            }
            Is::Nova { over: false } => return itself::beside(doc, self.at, nova, Some(page)),
            Is::Inbox | Is::Small => {}
        }
        let small = self.is == Is::Small;
        // The pane at the side says already what it is, and one who listens hears one Inbox.
        let named = !matches!(beside::at(nova), Some((_, beside::At::Side)) if small);
        let d = &nova.desk;
        ui!(retain doc, self.at =>
            <div class="centre inbox" class:small={small} class:aside={small && !named} class:goes-back={page.goes_back(d)} tabindex="-1" role={named.then(|| "region".to_owned())} aria-label={named.then(|| "Inbox".to_owned())}
                on:click={move |doc: &mut Document, _: &mut Event| if small { soon(doc, |n| n.later(beside::takes_keys)) }}
                on:pointerdown={move |doc: &mut Document, ev: &mut Event| if small { beside::by_mouse(doc, ev) }} on:swipe={move |doc: &mut Document, ev: &mut Event| if small { beside::by_fingers(doc, ev) }}>
                if small { <div>{|doc: &mut Document, at| beside::head(doc, at, nova, page)}</div> } else { <div class="rail-side">{|doc: &mut Document, at| ways::draw(doc, at, nova, page)}</div> }
                <div class="inbox-page">
                if page.mail { <div class="inbox-all">{|doc: &mut Document, at| table::draw(doc, at, nova, page)}</div> } else {
                    <div class="inbox-all centre-scroll scrolls soft-end" class:has-library={page.shows_library()} role="tabpanel" aria-label="Inbox">
                        <div class="centre-in">
                            if page.only == Some(Only::Memory) { <div>{|doc: &mut Document, at| itself::about(doc, at, nova, page)}</div> } else { <div>{|doc: &mut Document, at| library::draw(doc, at, nova, page)}</div> }
                        </div>
                    </div>
                }
                </div>
                <div class="inbox-bar">
                    if d.writing().any(letter::is_going) { <div>{|doc: &mut Document, at| letter::goes(doc, at, nova)}</div> }
                    if d.came().just.is_some() { <div>{|doc: &mut Document, at| came::undo(doc, at, nova)}</div> }
                    if page.has_taken() { <div>{|doc: &mut Document, at| table::taken(doc, at, nova, page)}</div> }
                    if !page.picked.is_empty() { <div>{|doc: &mut Document, at| agents::chosen(doc, at, nova, page)}</div> }
                </div>
                if small { <div>{|doc: &mut Document, at| hint::draw(doc, at, nova, page)}</div> }
            </div>
        );
        let list = match page.only {
            _ if page.mail => ".mail-lines",
            Some(Only::Library) => ".piece-list",
            _ => ".centre-list",
        };
        self.lines = drawn_in(doc, self.at, list);
        let wide = self.chosen.map_or(0.0, |it| it.1);
        let on = drawn_in(doc, self.at, ".rail-one.on");
        self.chosen = on.map(|on| (on, if self.chosen.is_some_and(|it| it.0 == on) { wide } else { 0.0 }));
        // Messages are read from the end, with what led there above.
        let said = page.reading().then(|| d.came().talk.as_ref().map(|it| (it.0, it.1.len()))).flatten();
        // Its words can come after the place where one was in them.
        let back = nova.clock < self.quiet;
        if std::mem::replace(&mut self.said, said) != said
            && !back
            && let Some(last) = drawn_in(doc, self.at, ".mail-place:last-child > .mail-bubble")
        {
            doc.scroll_into_view(last, ScrollBlock::Nearest);
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if self.is == Is::Small {
            beside::fit(doc, nova, self.at);
            hint::fit(doc, nova, self.at);
        }
        if let Some((on, was)) = self.chosen.filter(|it| doc.is_attached(it.0)) {
            let wide = doc.closest(on, ".rail").map_or(0.0, |it| doc.box_size(it).w);
            if wide != was {
                self.chosen = Some((on, wide));
                doc.scroll_into_view(on, ScrollBlock::Nearest);
            }
        }
        if self.is == Is::Connections {
            self.stood.lands(doc, self.at);
            skill_table::fit(doc, self.at, nova);
        }
        if let Some(mut down) = self.down.take() {
            let page = nova.see::<Mine>().0.borrow();
            let ready = !page.left && page.was.is_none() && page.again.is_none();
            let stands = ready && down.stands(doc, self.at);
            self.down = Some(down).filter(|it| !stands && nova.clock - it.since < AGAIN);
        }
        if matches!(self.is, Is::Inbox) {
            panels::fits(doc, self.at, &nova.see::<Mine>().0.borrow());
        }
        if matches!(self.is, Is::Inbox)
            && let Some(list) = self.lines.filter(|list| doc.is_attached(*list))
            && nova.see::<Mine>().0.borrow().shows_library()
        {
            library::fit(doc, list, nova, &nova.see::<Mine>().0.borrow());
        } else if matches!(self.is, Is::Inbox | Is::Small)
            && let Some(list) = self.lines.filter(|list| doc.is_attached(*list) && doc.items_pending(*list))
        {
            let page = nova.see::<Mine>().0.borrow();
            if page.mail {
                table::bind(doc, list, nova, &page);
            } else {
                memory::bind(doc, list, nova, &page);
            }
        }
    }

    /// By a key one goes away from a field that nobody left.
    fn leaves(&mut self, doc: &mut Document, nova: &Nova) {
        if self.is == Is::Inbox {
            let down = |what| drawn_in(doc, self.at, what).map_or(0.0, |it| doc.node(it).scroll.y);
            nova.see::<Mine>().0.borrow().down.set([down(".mail-list"), down(".mail-open")]);
        }
        if nova.see::<Mine>().0.borrow().writing.is_some() {
            soon(doc, |n| change(n, |page, _| page.unwrite()));
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if self.due.is_some_and(|at| nova.clock >= at) || self.due_wall.is_some_and(|at| nova.desk.now() >= at) {
            (self.due, self.due_wall) = (None, None);
            let is = self.is;
            soon(doc, move |n| is.looks(n));
        }
        let card = if self.is == Is::Small { hint::beat(doc, nova) } else { None };
        self.due.into_iter().chain(card).reduce(f64::min)
    }
}

/// The head stands still over the page, and in a low window it is a third of the sheet. The wheel moves the page also there.
fn over_head(doc: &mut Document, ev: &mut Event) {
    let page = doc
        .closest(ev.target, ".set-page")
        .and_then(|it| doc.query_all_in(it, ".centre-scroll").ok()?.first().copied());
    let Some(page) = page.filter(|_| !ev.mods.primary && ev.delta.y != 0.0) else { return };
    let at = doc.scroll_target(page).unwrap_or_else(|| doc.node(page).scroll);
    let how = if ev.precise || crate::pace::at_once(doc) { ScrollBehavior::Instant } else { ScrollBehavior::Smooth };
    doc.scroll_to(page, at.x, at.y + ev.delta.y, how);
    ev.prevent();
}

/// What stands before its name.
fn sign_of(list: List) -> Icon {
    match list {
        List::SetUp => Icon::Goal,
        List::Appearance => Icon::Half,
        List::Agents => Icon::Agents,
        List::Sessions => Icon::MessageSquare,
        List::Browser => Icon::Globe,
        List::Notifications => Icon::Bell,
        List::Computers => crate::marks::computer(Default::default()),
        List::Connected => Icon::Plug,
        List::Keys => Icon::Keyboard,
        List::Inbox | List::Nova => Icon::Settings,
    }
}

/// The pages as they stand, also those that are folded. What is left to set up is on top, and when nothing is it can still be
/// changed at the end.
fn in_order(nova: &Nova) -> Vec<List> {
    let left = cards::steps(nova).open() > 0;
    let set_up = |is: bool| is.then_some(List::SetUp);
    set_up(left)
        .into_iter()
        .chain(GENERAL)
        .chain(AWAY.map(|it| it.0))
        .chain([List::Keys])
        .chain(set_up(!left))
        .collect()
}

/// Its lists at the left, and at the right the one that shows.
fn settings(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) {
    let (now, _, name) = SETTINGS.iter().copied().find(|it| it.0 == page.list).unwrap_or(SETTINGS[0]);
    let comes = settings_in(doc, at).is_none();
    let left = cards::steps(nova).open();
    let seeks = !page.seeks.trim().is_empty();
    let shows = |list: List| now == list && !seeks;
    let ribbon = !seeks && matches!(now, List::Appearance | List::SetUp);
    let far = cards::steps(nova).far();
    let parts = nova.desk.general_is_open();
    let mut lists = vec![];
    for list in in_order(nova) {
        if list == GENERAL[0] {
            lists.push(None);
        }
        if parts || !GENERAL.contains(&list) {
            lists.extend(SETTINGS.iter().chain(&AWAY).copied().filter(|it| it.0 == list).map(Some));
        }
    }
    let node = ui!(retain doc, at =>
        <div class="centre set" tabindex="-1">
            <div class="set-side">
            {|doc: &mut Document, at| settings::finds(doc, at, page)}
            <div class="set-lists" role="tablist" aria-label="Settings" aria-orientation="vertical">
                for it in lists, key = it.map_or("general", |it| it.1) { <div class="set-place">if let Some((list, key, name)) = it {
                    if AWAY.iter().any(|it| it.0 == list) {
                        <button id={format!("to-{key}")} class="row set-list" on:click={press(move |n| open(n, list))}><i:{sign_of(list)} class="set-mark"/><span class="set-list-name">{name}</span><i:arrow-right/></button>
                    } else {
                    <button id={format!("list-{key}")} class="row set-list" class:set-inside={GENERAL.contains(&list)} class:set-last={GENERAL.last() == Some(&list)} class:on={shows(list)} role="tab"
                        aria-selected={shows(list).to_string()} on:click={press(move |n| open(n, list))}><i:{sign_of(list)} class="set-mark"/><span class="set-list-name">{name}</span>
                        if list == List::SetUp && left > 0 { <span class="set-count digits">{left.to_string()}</span> }</button>
                    }
                } else {
                    <button id="list-general" class="row set-list set-general" class:on={!parts && !seeks && GENERAL.contains(&now)} aria-expanded={parts.to_string()} on:click={press(general)}><i:{Icon::Settings} class="set-mark"/><span class="set-list-name">"General"</span><i:{Icon::ChevronDown12} class="caret"/></button>
                }</div> }
            </div>
            </div>
            <div class="set-page">
                <div class="set-head" class:on-ribbon={ribbon} on:wheel={|doc: &mut Document, ev: &mut Event| over_head(doc, ev)}>if ribbon { <div class="ribbon" aria-hidden="true">{|doc: &mut Document, at| if now == List::SetUp { cards::grows(doc, at, Words::Head, far) } else { crate::ribbon::lies(doc, at, Words::Head) }}</div> }<h2>{if seeks { "Results" } else if now == List::SetUp && left == 0 && far.1 > 0 { "All set" } else { name }}</h2>
                    <button id="settings-close" class="icon" title="Close" aria-label="Close" on:click={press(Nova::shut)}><i:x/></button>
                </div>
                for (list, name) in [if seeks { (None, "Results") } else { (Some(now), name) }], key = name {
                    <div class="centre-scroll scrolls" role="tabpanel" aria-label={name}>
                        <div class="centre-in">{|doc: &mut Document, at| match list {
                            None => settings::found(doc, at, nova, page),
                            Some(List::Keys) => settings::keys(doc, at, nova),
                            Some(List::SetUp) => cards::draw(doc, at, nova),
                            Some(list) => settings::sheet(doc, at, nova, page, list),
                        }}</div>
                    </div>
                }
            </div>
        </div>
    );
    if let Some(on) = doc.query_all_in(node, ".set-list.on").ok().and_then(|all| all.first().copied()) {
        doc.scroll_into_view(on, ScrollBlock::Nearest);
    }
    if comes {
        doc.focus(node);
    }
}
