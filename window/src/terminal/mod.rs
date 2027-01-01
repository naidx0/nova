//! Terminals in the window. The engine has the shell and its screen; a pane has a copy, draws it, and says what the
//! person does.
//!
//! A pane follows the end until the person scrolls up. Then it stays at its row, whatever comes, for rows keep their
//! numbers. When the width changes they do not, and the pane asks where its line is now.

mod boxes;
mod command;
pub use command::command;
mod draw;
mod keys;
mod kit;
mod select;
#[cfg(test)]
pub mod tests;
mod view;

use std::collections::HashMap;
use std::sync::Arc;

use nova_desk::{Over, Side, Strip, View};
use nova_model::terminal::{Does, Line, Modes, Mouse, Size, Spot, TerminalDown, TerminalUp};
use nova_model::{Get, Got, Kind, Ms, No, NoCode, ThingId, Up};
use nova_terminal::Copy;
use stencil_ui::Key;
use stencil_window::Clipboard;

use crate::lately::STAYS;
use crate::nova::{Nova, now};
use draw::Cell;
use keys::{Button, Move, Press};
use kit::{KeyEvent, Mods};
use select::{Picked, Place, Unit};
pub use view::{SHEET, Terminal};

/// So long, in seconds, a new shell on another computer may take to show a prompt before it gets its first command anyway.
const SILENT: f64 = 5.0;
/// So long, in milliseconds, that command waits for a line that broke, and how old it may be when one is back.
const WAITS: Ms = 5_000;
const SLEPT: Ms = 30_000;
/// The questions of terminals begin here, so that nobody else takes the answers for theirs.
pub const MINE: u64 = 1 << 45;
/// How many places are looked for at once.
const PLACES: u32 = 2_000;
const MAC: bool = cfg!(target_os = "macos");

#[derive(Default)]
struct Terminals {
    /// How often the engine was asked to run something.
    count: u64,
    all: HashMap<ThingId, Pane>,
    /// The last command that the engine was asked to run in each.
    asked: HashMap<ThingId, Asked>,
    /// Commands for terminals of other computers that are not open yet.
    first: HashMap<ThingId, First>,
    /// The computers whose line is broken, by their road, and since when.
    gone: HashMap<String, Ms>,
    /// The whole first line, where the name is only the beginning of it.
    whole: HashMap<ThingId, String>,
}

struct First {
    command: String,
    /// When it was asked for.
    at: Ms,
    /// The line was away for too long. It is never typed, and its terminal says so.
    late: bool,
}

/// Seconds: sooner than any screen shows its next picture.
const AT_ONCE: f64 = 0.004;

#[derive(Default)]
struct Pane {
    copy: Copy,
    /// The engine sends what changes.
    open: bool,
    /// The engine has yet to hear that.
    unsaid: bool,
    /// How large it is, and one cell in it.
    size: [f32; 2],
    cell: Cell,
    /// The row at the upper edge, and how much of it is above. Nothing: it stays at the end.
    at: Option<f64>,
    /// The line that will be at the upper edge when the engine has said where it is, and how much is above.
    landing: Option<(Spot, f64)>,
    picked: Option<Picked>,
    /// The pointer is held above or below: so many rows a second, and until when that was done.
    pull: f64,
    pulled: Option<f64>,
    /// The button that went down here, and whether the program was told.
    held: Option<(Button, bool)>,
    /// The key that is down, for a program that asked to hear of it.
    down: Option<Key>,
    /// The cell under the pointer, and whether a press opens the link there.
    over: Option<Place>,
    opens: bool,
    wheel: f64,
    find: Option<Find>,
    /// What an input method shows before it is typed.
    before: String,
    /// The program knows that it has the keyboard.
    told: bool,
    /// When it was there first, until it has its first command.
    since: Option<f64>,
    /// Since when nobody looks at it, until it let go of the rows that nobody comes back to.
    left: Option<f64>,
    /// Rows in sight are not here, and why.
    lacks: Option<String>,
}

/// A command of Nova, which the engine types and follows.
struct Asked {
    id: uuid::Uuid,
    command: String,
    /// The number of the question to the engine.
    n: u64,
    /// The engine has yet to hear it, for the first time or once more after a break.
    unsaid: bool,
    is: Does,
    /// The last lines of it.
    said: Vec<String>,
    /// It was over, and the person typed on.
    other: bool,
}

#[derive(Default)]
struct Find {
    words: String,
    asked: String,
    /// Which of the places, counted from the newest. Nothing before there are any.
    at: Option<usize>,
}

impl Pane {
    fn new(size: [f32; 2], cell: Cell) -> Self {
        Self { copy: Copy::new(cells(size, cell), true, uuid::Uuid::new_v4()), size, cell, ..Self::default() }
    }

    /// The first row on the screen, how many it has, how many columns, and the oldest row.
    fn edges(&self) -> (u64, u16, u16, u64) {
        self.copy.now.as_ref().map_or((0, 0, 0, 0), |now| (now.top, now.size.rows, now.size.cols, now.first))
    }

    /// Some of those in sight are not here.
    fn lacks_rows(&self) -> bool {
        let (top, rows, _, first) = self.edges();
        let from = (self.top() as u64).max(first);
        (from..(from + u64::from(rows)).min(top)).any(|n| self.copy.row(n).is_none())
    }

    fn top(&self) -> f64 {
        self.at.unwrap_or(self.edges().0 as f64)
    }

    fn last(&self) -> u64 {
        let (top, rows, ..) = self.edges();
        top + u64::from(rows.max(1)) - 1
    }

    fn go(&mut self, to: f64) {
        let (top, _, _, first) = self.edges();
        self.landing = None;
        self.at = (to < top as f64).then_some(to.max(first as f64));
    }

    /// So that a row is well in sight.
    fn show(&mut self, n: u64) {
        let rows = f64::from(self.edges().1);
        let above = n as f64 - self.top();
        if !(1.0..rows - 1.0).contains(&above) {
            self.go(n as f64 - (rows / 2.0).floor());
        }
    }

    /// The cell at a point, and the nearest place between two cells.
    fn place(&self, [x, y]: [f32; 2]) -> (Place, Place) {
        let (_, _, cols, first) = self.edges();
        let n = (self.top() + f64::from(y / self.cell.high)).floor().clamp(first as f64, self.last() as f64) as u64;
        let x = (x / self.cell.wide).max(0.0);
        let place = |x: f32| (x as u16).min(cols);
        ((n, place(x.floor()).min(cols.saturating_sub(1))), (n, place(x.round())))
    }

    /// Rows that are looked at or soon will be, and are not here.
    fn want(&mut self) -> Option<TerminalUp> {
        let at = self.at? as u64;
        let rows = u64::from(self.edges().1);
        self.copy.want(at..at + rows + 1).or_else(|| self.copy.want(at.saturating_sub(2 * rows)..at + 3 * rows))
    }

    fn ended(&self) -> Option<&str> {
        self.copy.now.as_ref()?.ended.as_deref()
    }

    /// The link that a press would open.
    fn link(&self) -> Option<select::Link> {
        select::link(&self.copy, self.over.filter(|_| self.opens)?)
    }
}

fn cells([w, h]: [f32; 2], cell: Cell) -> Size {
    let count = |v: f32| (v + 0.01).floor().clamp(1.0, 1000.0) as u16;
    nova_terminal::sane(Size { cols: count(w / cell.wide), rows: count(h / cell.high) })
}

/// The one in this place, if it is one.
pub fn of(nova: &Nova, view: View) -> Option<ThingId> {
    let thing = view.thing().filter(|_| matches!(view, View::New(_) | View::Thing(_)))?;
    nova.desk.thing(thing).filter(|t| matches!(t.kind, Kind::Terminal { .. })).map(|_| thing)
}

/// The one that has the keyboard.
fn front(nova: &Nova) -> Option<ThingId> {
    of(nova, nova.desk.front()).filter(|_| nova.desk.over() == Over::Nothing && nova.desk.focused())
}

fn pane(nova: &mut Nova, thing: ThingId) -> Option<&mut Pane> {
    nova.my::<Terminals>().all.get_mut(&thing)
}

/// The same, and it knows what time it is: before anything is typed there or heard from there.
fn timed(nova: &mut Nova, thing: ThingId) -> Option<&mut Pane> {
    let far = nova.road_for(thing).is_some_and(|road| road != nova_desk::HERE);
    let pane = pane(nova, thing)?;
    pane.copy.time(now(), far);
    Some(pane)
}

fn seen(nova: &Nova, thing: ThingId) -> Option<&Pane> {
    nova.see::<Terminals>().all.get(&thing)
}

/// A hidden tab keeps its rows. A settled or deleted terminal can let them go.
pub fn forget(nova: &mut Nova, thing: ThingId) {
    let state = nova.see::<Terminals>();
    if state.all.contains_key(&thing) || state.first.contains_key(&thing) || state.asked.contains_key(&thing) {
        let state = nova.my::<Terminals>();
        state.all.remove(&thing);
        state.first.remove(&thing);
        state.asked.remove(&thing);
    }
}

fn tell(nova: &mut Nova, thing: ThingId, ups: impl IntoIterator<Item = TerminalUp>) {
    let known = seen(nova, thing).is_some_and(|p| p.copy.now.is_some());
    ups.into_iter().for_each(|up| nova.tell_terminal(thing, up, known));
}

/// The pane has a size, or another one.
fn fit(nova: &mut Nova, thing: ThingId, size: [f32; 2], cell: Cell) {
    let front = front(nova) == Some(thing);
    let told = nova.desk.is_told(thing);
    let road = nova.road_for(thing).map(String::from);
    let state = nova.my::<Terminals>();
    let gone = road.and_then(|road| state.gone.get(&road).copied());
    let pane = state.all.entry(thing).or_insert_with(|| {
        let mut pane = Pane::new(size, cell);
        gone.into_iter().for_each(|at| pane.copy.breaks(at));
        pane
    });
    (pane.size, pane.cell) = (size, cell);
    let mut ups: Vec<_> = pane.copy.resize(cells(size, cell), front).into_iter().collect();
    if !std::mem::replace(&mut pane.open, true) {
        (pane.unsaid, pane.left) = (!told, None);
        ups = if told { vec![pane.copy.open()] } else { vec![] };
    }
    tell(nova, thing, ups);
}

/// The terminals at the end of this road.
fn at(nova: &Nova, road: &str) -> Vec<ThingId> {
    nova.see::<Terminals>().all.keys().copied().filter(|it| nova.road_for(*it) == Some(road)).collect()
}

/// The line to the engine at the end of this road broke.
pub fn left(nova: &mut Nova, road: &str) {
    let since = *nova.quiet::<Terminals>().gone.entry(road.into()).or_insert_with(now);
    for thing in at(nova, road) {
        if let Some(pane) = timed(nova, thing) {
            pane.copy.breaks(since);
        }
    }
}

/// The engine at the end of this road is there again. What is said to it here goes with `asks_engine`.
pub fn welcome(nova: &mut Nova, road: &str) {
    for thing in at(nova, road) {
        if let Some(pane) = timed(nova, thing) {
            pane.copy.returns();
            pane.unsaid |= pane.open;
        }
    }
    first_late(nova, Some(road));
    nova.quiet::<Terminals>().gone.remove(road);
    if road == nova_desk::HERE {
        let asked = nova.my::<Terminals>().asked.values_mut();
        asked.filter(|it| it.is != Does::Over).for_each(|it| it.unsaid = true);
    }
}

/// A first command waits for a line no longer than what is typed. `back`: this one is there again, and what was asked for long
/// before that, as when this computer slept, is as late.
fn first_late(nova: &mut Nova, back: Option<&str>) {
    let state = nova.see::<Terminals>();
    let late = |(thing, it): (&ThingId, &First)| {
        let road = nova.road_for(*thing)?;
        let waited = now() - it.at;
        let broken = state.gone.get(road).is_some_and(|gone| now() - it.at.max(*gone) > WAITS);
        (!it.late && (broken || back == Some(road) && waited > SLEPT)).then_some(*thing)
    };
    let late: Vec<_> = state.first.iter().filter_map(late).collect();
    for thing in late {
        if let Some(it) = nova.quiet::<Terminals>().first.get_mut(&thing) {
            it.late = true;
        }
    }
    let state = nova.see::<Terminals>();
    let says: Vec<_> = state.first.iter().filter(|(it, first)| first.late && state.all.contains_key(it)).collect();
    for thing in says.into_iter().map(|it| *it.0).collect::<Vec<_>>() {
        let state = nova.my::<Terminals>();
        state.first.remove(&thing);
        state.all.get_mut(&thing).into_iter().for_each(|pane| pane.copy.loses());
    }
}

/// When the next of them is too late.
fn first_due(nova: &Nova) -> Option<Ms> {
    let state = nova.see::<Terminals>();
    let waits = state.first.iter().filter(|(_, it)| !it.late);
    let due = waits.filter_map(|(thing, it)| Some(it.at.max(*state.gone.get(nova.road_for(*thing)?)?) + WAITS + 1));
    due.min()
}

/// What the engine has yet to hear of terminals, once it knows them: that they are open, and their commands.
pub fn asks_engine(nova: &mut Nova) {
    let state = nova.see::<Terminals>();
    let opens = state.all.iter().filter(|(_, it)| it.open && it.unsaid).map(|it| *it.0);
    let runs = state.asked.iter().filter(|(_, it)| it.unsaid).map(|it| *it.0);
    let told = |it: &ThingId| nova.desk.is_told(*it);
    let (opens, runs): (Vec<_>, Vec<_>) = (opens.filter(told).collect(), runs.filter(told).collect());
    for thing in opens {
        let up = pane(nova, thing).map(|it| {
            it.unsaid = false;
            it.copy.open()
        });
        tell(nova, thing, up);
    }
    if runs.is_empty() {
        return;
    }
    let asked = nova.my::<Terminals>().asked.iter_mut().filter(|(thing, _)| runs.contains(thing));
    let gets: Vec<_> = asked
        .map(|(thing, it)| {
            it.unsaid = false;
            (it.n, Get::Runs { thing: *thing, id: it.id, command: it.command.clone() })
        })
        .collect();
    gets.into_iter().for_each(|(id, get)| nova.ask_road(nova_desk::HERE, Up::Get { id, get }));
}

/// Whether the engine takes it. One from before this cannot follow a command: then the window types it, as the person would,
/// and nobody hears when it is over.
pub fn taken(nova: &mut Nova, n: u64, got: Result<Got, No>) {
    if !got.is_err_and(|no| no.code == NoCode::Invalid) {
        return;
    }
    let state = nova.my::<Terminals>();
    let Some(thing) = state.asked.iter().find(|(_, it)| it.n == n).map(|it| *it.0) else { return };
    let first = |it: Asked| (thing, First { command: it.command, at: now(), late: false });
    state.first.extend(state.asked.remove(&thing).map(first));
}

/// How a command of Nova goes.
pub fn does(nova: &mut Nova, thing: ThingId, id: uuid::Uuid, is: Does, said: Vec<String>) {
    // It can be about the one before.
    let Some(it) = nova.see::<Terminals>().asked.get(&thing).filter(|it| it.id == id) else { return };
    let command = it.command.clone();
    if let Some(it) = nova.my::<Terminals>().asked.get_mut(&thing) {
        (it.is, it.said) = (if is == Does::Theirs { Does::Over } else { is }, said);
        it.other |= is == Does::Theirs;
    }
    if is != Does::Theirs {
        return;
    }
    let name = nova.desk.thing(thing).map(|it| it.name.clone()).unwrap_or_default();
    let shown = nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|it| it.view == View::Thing(thing)));
    let front = nova.desk.front();
    let own = if shown { beside(nova, command, Some(&name)) } else { under(nova, command, &name) };
    crate::first::moves(nova, thing, own);
    // They are in the middle of something.
    nova.act(|d| d.under_all(|d| d.go(front)));
    nova.focus_box();
}

pub fn hear(nova: &mut Nova, thing: ThingId, down: TerminalDown) {
    let unseen = nova.unseen;
    timed(nova, thing);
    let state = nova.my::<Terminals>();
    let Some(pane) = state.all.get_mut(&thing) else { return };
    if let TerminalDown::Copy { text } = down {
        // It was on its way while the person left.
        return if pane.open && !unseen {
            nova.copy(text)
        };
    }
    let era = pane.copy.now.as_ref().map(|now| now.era);
    // A reply can arrive after Escape, a new question or a resize.
    if let TerminalDown::Found { text, era: from, .. } = &down
        && (Some(*from) != era || pane.find.as_ref().is_none_or(|f| f.words != *text || f.asked != *text))
    {
        return;
    }
    let upper = pane.at.and_then(|at| Some((pane.copy.row(at as u64)?.clone(), at.fract())));
    let marked = picked_rows(pane);
    let found = matches!(down, TerminalDown::Found { .. });
    let stood = pane.copy.now.as_ref().map(|it| (it.folder.clone(), it.runs.clone()));
    let took = pane.copy.takes();
    let mut ups = pane.copy.hear(down);
    if !took && pane.copy.takes() {
        // That it has the keyboard was not taken either.
        pane.told = false;
    }
    // A server that says something all day would fill the window with it.
    pane.copy.trim(pane.top() as u64);
    let moved = pane
        .copy
        .now
        .as_ref()
        .is_some_and(|it| stood.as_ref().is_none_or(|(folder, runs)| (folder, runs) != (&it.folder, &it.runs)));
    let (top, _, cols, first) = pane.edges();
    if era.is_some() && pane.copy.now.as_ref().map(|now| now.era) != era {
        pane.picked = None;
        // The same rows have other numbers now.
        if let Some(at) = pane.at {
            pane.at = Some(at.clamp(first as f64, top as f64));
            if let Some((line, above)) = upper {
                let ask = pane.copy.land(line.line, line.part * u32::from(cols));
                if let TerminalUp::Past { from, .. } = &ask {
                    pane.landing = Some((*from, above));
                }
                ups.push(ask);
            }
        }
        if let Some(find) = &mut pane.find {
            find.asked.clear();
        }
    } else if marked.is_some_and(|rows| picked_rows(pane).is_none_or(|now| !same(&rows, &now))) {
        // Other words stand there now.
        pane.picked = None;
    }
    if let Some((spot, n)) = pane.copy.landed.take()
        && let Some((_, above)) = pane.landing.take_if(|(asked, _)| *asked == spot)
    {
        pane.go(n as f64 + above);
    }
    if let Some(at) = pane.at {
        pane.at = (at < top as f64).then_some(at.max(first as f64));
    }
    // At a prompt the cursor stands behind it. Before that the shell is not there yet: it would lose the command or show
    // it twice.
    if pane.copy.cursor().is_some_and(|c| c.col > 0) {
        ups.extend(begin(pane, state.first.remove(&thing)));
    }
    if found {
        // The first one at or above the end of what is in sight.
        let end = pane.top() + f64::from(pane.edges().1);
        let places = pane.copy.found.as_ref().map_or(&[][..], |f| &f.places);
        let at = places.iter().position(|p| (p.0 as f64) < end).or((!places.is_empty()).then_some(0));
        let row = at.map(|at| places[at].0);
        if let Some(find) = &mut pane.find {
            find.at = at;
        }
        row.into_iter().for_each(|n| pane.show(n));
    }
    ups.extend(pane.want());
    tell(nova, thing, ups);
    // The head of its pane says it.
    if moved {
        nova.changed(nova_desk::Show::Tabs);
    }
}

/// Types the first command on another computer.
fn begin(pane: &mut Pane, first: Option<First>) -> Vec<TerminalUp> {
    let Some(First { command, late: false, .. }) = first else { return vec![] };
    pane.copy.types(&[keys::paste(&command, &Modes::default()), b"\r".to_vec()].concat())
}

/// The command of Nova is over, or the whole shell.
pub fn rests(nova: &Nova, thing: ThingId) -> bool {
    let ended = seen(nova, thing).is_some_and(|it| it.ended().is_some());
    ended || nova.see::<Terminals>().asked.get(&thing).is_some_and(|it| it.is == Does::Over)
}

/// The command of Nova was over, and the person typed on.
pub fn is_theirs(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Terminals>().asked.get(&thing).is_some_and(|it| it.other)
}

/// Where its shell is, and what runs in it. Nothing until its computer has said it.
pub fn says(nova: &Nova, thing: ThingId) -> Option<String> {
    let now = seen(nova, thing)?.copy.now.as_ref()?;
    let place = nova_desk::words::short_path(now.folder.as_deref()?);
    Some(now.runs.as_ref().map_or_else(|| place.clone(), |it| format!("{it} in {place}")))
}

/// It is a terminal, and its shell has not ended as far as this window has seen it.
pub fn runs(nova: &Nova, thing: ThingId) -> bool {
    of(nova, View::Thing(thing)).is_some() && seen(nova, thing).is_none_or(|it| it.ended().is_none())
}

/// The last lines of the command of Nova, once it asks something or is over.
pub fn said(nova: &Nova, thing: ThingId) -> Vec<String> {
    nova.see::<Terminals>().asked.get(&thing).map(|it| it.said.clone()).unwrap_or_default()
}

/// It has asked something and waits there for an answer.
pub fn asks(nova: &Nova, thing: ThingId) -> bool {
    !rests(nova, thing) && nova.see::<Terminals>().asked.get(&thing).is_some_and(|it| it.is == Does::Asks)
}

/// A command of Nova for this terminal. The engine of this computer types it once the shell is ready and says when it is over,
/// also while nobody looks. On another computer only the person's own keys may type, and so may what they put into the box
/// there; several lines are more than one command.
pub fn then(nova: &mut Nova, thing: ThingId, command: String) {
    if nova.road_for(thing) != Some(nova_desk::HERE) || command.contains(char::is_control) {
        nova.my::<Terminals>().first.insert(thing, First { command, at: now(), late: false });
        return;
    }
    let (id, is) = (uuid::Uuid::new_v4(), Does::Goes);
    let state = nova.my::<Terminals>();
    state.count += 1;
    let n = MINE + state.count;
    let it = Asked { id, command, n, unsaid: true, is, said: vec![], other: false };
    nova.my::<Terminals>().asked.insert(thing, it);
}

/// Those rows of the picked words that can still change.
fn picked_rows(pane: &Pane) -> Option<Vec<Option<Arc<Line>>>> {
    let ((from, _), (to, _)) = pane.picked?.range();
    let top = pane.edges().0;
    Some((from.max(top)..=to).map(|n| pane.copy.row(n).cloned()).collect())
}

fn same(before: &[Option<Arc<Line>>], now: &[Option<Arc<Line>>]) -> bool {
    // Rows that went into the history are missing at the start.
    let now = now.iter().rev();
    before.iter().rev().zip(now).all(|(a, b)| match (a, b) {
        (Some(a), Some(b)) => a.row.text == b.row.text,
        _ => true,
    })
}

/// Before each picture. Gives when the next one is due though nothing happens.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    if nova.see::<Terminals>().all.is_empty() {
        return None;
    }
    let shown: Vec<_> = nova.desk.tab().map(|t| t.panes()).unwrap_or_default();
    let shown: Vec<_> = shown.into_iter().filter_map(|pane| of(nova, pane.view)).collect();
    let (front, clock) = (front(nova), nova.clock);
    let (mut say, mut next) = (vec![], None::<f64>);
    let mut due = |at: f64| next = Some(next.map_or(at, |it: f64| it.min(at)));
    let all: Vec<_> = nova.see::<Terminals>().all.keys().copied().collect();
    first_late(nova, None);
    let soon = |at: Ms| clock + (at - now()).max(0) as f64 / 1000.0;
    first_due(nova).into_iter().for_each(|at| due(soon(at)));
    for thing in all {
        let (was, far) = (seen(nova, thing).map(|it| it.copy.lost()), nova.road_for(thing) != Some(nova_desk::HERE));
        let copy = nova.quiet::<Terminals>().all.get_mut(&thing).map(|it| {
            it.copy.time(now(), far);
            (it.copy.lost(), it.copy.due())
        });
        if let Some((lost, at)) = copy {
            if was != Some(lost) {
                // It says so in this picture.
                nova.my::<Terminals>();
            }
            at.into_iter().for_each(|at| due(soon(at)));
        }
        let away = nova.desk.comes_when(thing);
        let lacks = seen(nova, thing).filter(|pane| away.is_some() && shown.contains(&thing) && pane.lacks_rows());
        let lacks = lacks.and(away.as_ref()).map(|why| format!("More lines {why}"));
        if seen(nova, thing).is_some_and(|pane| pane.lacks != lacks)
            && let Some(pane) = pane(nova, thing)
        {
            pane.lacks = lacks;
        }
        let waits = nova.see::<Terminals>().first.contains_key(&thing);
        let Some(was) = seen(nova, thing) else { continue };
        let here = front == Some(thing);
        let looks = was.find.as_ref().is_some_and(|find| find.words != find.asked);
        let shuts = !shown.contains(&thing);
        if let Some(left) = was.left.filter(|_| shuts) {
            // Nobody could bring its rows again while its computer is away.
            if clock > left + STAYS
                && nova.desk.reaches(thing)
                && let Some(pane) = nova.quiet::<Terminals>().all.get_mut(&thing)
            {
                pane.left = None;
                pane.copy.rests(pane.top() as u64);
            }
            continue;
        }
        // Looking changes nothing, and what changes is drawn again.
        if !(shuts && was.open || !shuts && (waits || here != was.told || was.pull != 0.0 || looks)) {
            continue;
        }
        let state = nova.my::<Terminals>();
        let Some(pane) = state.all.get_mut(&thing) else { continue };
        if shuts {
            (pane.open, pane.left) = (false, Some(clock));
            say.push((thing, TerminalUp::Close));
            continue;
        }
        if waits && pane.copy.now.is_some() {
            let since = *pane.since.get_or_insert(clock);
            if clock >= since + SILENT {
                // A prompt of another kind.
                let command = state.first.remove(&thing);
                say.extend(begin(pane, command).into_iter().map(|up| (thing, up)));
            } else {
                due(since + SILENT);
            }
        }
        if here != pane.told {
            pane.told = here;
            if pane.open {
                say.extend(pane.copy.resize(cells(pane.size, pane.cell), here).map(|up| (thing, up)));
            }
            if pane.copy.modes().focus {
                let ups = pane.copy.write(if here { b"\x1b[I" } else { b"\x1b[O" });
                say.extend(ups.into_iter().map(|up| (thing, up)));
            }
        }
        if pane.pull != 0.0 {
            // As far as the time goes, however many pictures a second the screen shows.
            let past = pane.pulled.replace(clock).map_or(0.0, |was| (clock - was).clamp(0.0, 0.1));
            pane.go(pane.top() + pane.pull * past);
            if let (Some(mut picked), Some(over)) = (pane.picked, pane.over) {
                let rows = f64::from(pane.edges().1);
                let n = if pane.pull < 0.0 { pane.top() } else { pane.top() + rows - 1.0 } as u64;
                picked.drag(&pane.copy, (n, over.1), (n, over.1));
                pane.picked = Some(picked);
            }
            say.extend(pane.want().map(|up| (thing, up)));
            due(clock + AT_ONCE);
        }
        if let Some(find) = pane.find.as_mut().filter(|find| find.words != find.asked) {
            find.asked.clone_from(&find.words);
            find.at = None;
            pane.copy.found = None;
            say.push((thing, TerminalUp::Find { text: find.asked.clone(), count: PLACES }));
        }
    }
    say.into_iter().for_each(|(thing, up)| tell(nova, thing, [up]));
    next
}

/// The person's own. In a test nothing that is typed is ever run, unless that test says in what.
fn shell() -> Option<String> {
    #[cfg(test)]
    return Some(tests::SHELL.get().into());
    #[cfg(not(test))]
    None
}

/// The empty page becomes a terminal. The command is the first thing in it, as if the person had typed it at the prompt.
pub fn start(nova: &mut Nova, thing: ThingId, command: Option<String>) {
    let line = command.as_deref().and_then(|c| c.lines().next());
    let name = line.map_or_else(|| "Terminal".into(), nova_desk::command_name);
    named(nova, thing, command, &name);
}

fn named(nova: &mut Nova, thing: ThingId, command: Option<String>, name: &str) {
    nova.act(|d| d.start(thing, Kind::Terminal { shell: shell() }, name));
    if let Some(command) = command {
        runs_first(nova, thing, command);
    }
    nova.focus_box();
}

fn runs_first(nova: &mut Nova, thing: ThingId, command: String) {
    let whole = command.lines().next().unwrap_or("").into();
    nova.my::<Terminals>().whole.insert(thing, whole);
    then(nova, thing, command);
}

/// The command that this terminal began with, when its name does not say all of it.
pub fn began(nova: &Nova, thing: ThingId) -> Option<&str> {
    nova.see::<Terminals>().whole.get(&thing).map(String::as_str)
}

/// A command that the person asked for with a press runs where they see it: in the side of the session in front, beside an empty page, or in a tab of its
/// own.
pub fn beside(nova: &mut Nova, command: String, plan: Option<&str>) -> ThingId {
    let to = nova.act(|d| {
        let side = d.tab().map(|it| it.at).and_then(|pane| d.new_beside(pane));
        let to = side.or_else(|| d.split(Side::Right)).unwrap_or_else(|| d.new_tab(Strip::Agent));
        d.stays_here(to);
        to
    });
    match plan {
        Some(name) => named(nova, to, Some(command), name),
        None => start(nova, to, Some(command)),
    }
    to
}

/// The same in a tab of its own, and what lies over the tabs stays there.
pub fn under(nova: &mut Nova, command: String, name: &str) -> ThingId {
    let to = nova.act(|d| {
        d.under_all(|d| {
            let to = d.new_tab(Strip::Agent);
            d.stays_here(to);
            d.start(to, Kind::Terminal { shell: shell() }, name);
            to
        })
    });
    runs_first(nova, to, command);
    to
}

/// What the mouse made.
fn write(nova: &mut Nova, thing: ThingId, bytes: &[u8]) {
    let ups = timed(nova, thing).map(|p| p.copy.write(bytes));
    tell(nova, thing, ups.into_iter().flatten());
}

/// The same, and what comes of it is in sight.
fn typed(nova: &mut Nova, thing: ThingId, bytes: &[u8]) {
    if rests(nova, thing)
        && !is_theirs(nova, thing)
        && let Some(it) = nova.my::<Terminals>().asked.get_mut(&thing)
    {
        it.other = true;
    }
    if let Some(pane) = pane(nova, thing) {
        (pane.at, pane.landing, pane.picked) = (None, None, None);
    }
    let ups = timed(nova, thing).map(|p| p.copy.types(bytes));
    tell(nova, thing, ups.into_iter().flatten());
}

fn paste(nova: &mut Nova, thing: ThingId, text: &str) {
    let modes = seen(nova, thing).map(|p| p.copy.modes()).unwrap_or_default();
    if !text.is_empty() {
        typed(nova, thing, &keys::paste(text, &modes));
    }
}

/// Who copied may answer slowly, so nobody waits for them.
fn ask_paste(nova: &mut Nova, thing: ThingId) {
    let post = nova.post();
    nova.system(move |host| {
        let Some(reader) = host.detach() else {
            let text = host.text().unwrap_or_default();
            return post.send(move |n| paste(n, thing, &text));
        };
        std::thread::spawn(move || {
            let text = reader.text().unwrap_or_default();
            post.send(move |n| paste(n, thing, &text));
        });
    });
}

/// True when there was something to copy.
fn copy(nova: &mut Nova, thing: ThingId) -> bool {
    let Some(pane) = seen(nova, thing) else { return false };
    let Some(picked) = pane.picked.filter(|p| !p.is_empty()) else { return false };
    let (from, to) = picked.range();
    let rows: Option<Vec<_>> = (from.0..=to.0).map(|n| pane.copy.row(n)).collect();
    if let Some(rows) = rows {
        let words = nova_terminal::words(rows.into_iter().map(|r| &r.row), from.1, to.1);
        nova.copy(words);
    } else if let Some(now) = &pane.copy.now {
        let up = TerminalUp::Words { era: now.era, from, to };
        tell(nova, thing, [up]);
    }
    true
}

fn unpick(nova: &mut Nova, thing: ThingId) {
    if let Some(pane) = pane(nova, thing) {
        pane.picked = None;
    }
}

fn pick_all(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = pane(nova, thing) else { return };
    let first = pane.edges().3;
    let mut all = Picked::new(&pane.copy, (first, 0), (first, 0), Unit::Letter);
    all.go((pane.last(), u16::MAX), true);
    pane.picked = Some(all);
}

fn find(nova: &mut Nova, thing: ThingId, open: bool) {
    let Some(pane) = pane(nova, thing) else { return };
    if open {
        pane.find.get_or_insert_default();
        nova.focus_on(view::find_id(thing), Some(0));
    } else {
        pane.find = None;
        pane.copy.found = None;
        nova.focus_box();
    }
}

/// To the next place further up, or down.
fn next(nova: &mut Nova, thing: ThingId, up: bool) {
    moves(nova, thing, |pane| {
        let (Some(find), Some(found)) = (&mut pane.find, &pane.copy.found) else { return };
        let count = found.places.len();
        let Some(at) = find.at.filter(|_| count > 0) else { return };
        let at = if up { at + 1 } else { at + count - 1 } % count;
        find.at = Some(at);
        let n = found.places[at].0;
        pane.show(n);
    });
}

/// Other rows come into sight. Those that are not here are asked for.
fn moves(nova: &mut Nova, thing: ThingId, does: impl FnOnce(&mut Pane)) {
    let Some(pane) = pane(nova, thing) else { return };
    does(pane);
    let ups = pane.want();
    tell(nova, thing, ups);
}

/// Whose a key is while a terminal has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// The window's, as everywhere.
    Window,
    /// The window's too, and there it is called without Shift.
    Named(&'static str),
    /// It writes something, and that comes as text.
    Text,
    /// What is done with the words here: one of `c`, `v`, `a`, `f`, `m`.
    Here(char),
    Shell,
}

/// Ctrl and a letter is the shell's, with Shift it is Nova's. Ctrl+T always opens a tab, so that nobody is stuck in here.
/// On a Mac Command is Nova's and Control the shell's. `right`: that Option key, with which one writes.
fn whose(event: &KeyEvent, right: bool, modes: &Modes) -> Whose {
    let mods = event.mods;
    let letter = event.letter().map(|c| c.to_ascii_lowercase());
    let command = if MAC { mods.cmd && !mods.ctrl } else { mods.ctrl && mods.shift && !mods.alt };
    if command && letter.is_some() {
        return match letter {
            // The system pastes there itself.
            Some('v') if MAC => Whose::Text,
            Some(c @ ('c' | 'v' | 'a' | 'f')) if !MAC || !mods.shift => Whose::Here(c),
            Some('m') if MAC == mods.shift || !MAC => Whose::Here('m'),
            _ if MAC => Whose::Window,
            Some('w') => Whose::Named("w"),
            Some('k') => Whose::Named("k"),
            Some('j') => Whose::Named("j"),
            Some('e') => Whose::Named("e"),
            Some('i') => Whose::Named("i"),
            Some('b') => Whose::Named("b"),
            _ => Whose::Window,
        };
    }
    // No shell knows the others. They are the settings, and how large everything is.
    match letter {
        Some('t') if !MAC && mods.ctrl && !mods.alt => return Whose::Named("t"),
        Some(',' | '=' | '+' | '-') if !MAC && mods.ctrl && !mods.alt => return Whose::Window,
        _ => {}
    }
    let arrow = matches!(event.key, Key::Left | Key::Right | Key::Up | Key::Down);
    if mods.ctrl && (event.key == Key::Tab || matches!(letter, Some('0'..='9'))) || !MAC && mods.alt && arrow {
        return Whose::Window;
    }
    // On Windows the third letter of a key comes as Ctrl and Alt together, and is meant as the letter.
    let third = if MAC { mods.alt && right } else { mods.ctrl && mods.alt };
    let plain = !mods.ctrl && !mods.alt && !mods.cmd && !mods.logo;
    if letter.is_some() && (third || plain && modes.keys & keys::ALL == 0) {
        return Whose::Text;
    }
    if mods.logo || MAC && mods.cmd { Whose::Window } else { Whose::Shell }
}

/// What is done with the words here.
fn here(nova: &mut Nova, thing: ThingId, letter: char) {
    match letter {
        'c' => _ = copy(nova, thing),
        'v' => ask_paste(nova, thing),
        'a' => pick_all(nova, thing),
        'f' => find(nova, thing, true),
        _ => {
            let Some(pane) = pane(nova, thing) else { return };
            let top = pane.edges().0;
            let at = pane.copy.cursor().map_or((top, 0), |c| (top + u64::from(c.row), c.col));
            let mut picked = Picked::new(&pane.copy, at, at, Unit::Letter);
            picked.keys = true;
            pane.picked = Some(picked);
        }
    }
}

/// A key for the shell, or for what is picked.
fn key(nova: &mut Nova, thing: ThingId, event: KeyEvent) {
    let Some(pane) = seen(nova, thing) else { return };
    let (mods, modes) = (event.mods, pane.copy.modes());
    let page = f64::from(pane.edges().1.saturating_sub(1));
    if let Some(mut picked) = pane.picked.filter(|p| p.keys || mods.shift && !p.is_empty()) {
        if let Some(to) = step(pane, &picked, event.key) {
            picked.go(to, mods.shift);
            return moves(nova, thing, |pane| {
                pane.picked = Some(picked);
                pane.show(to.0);
            });
        }
        if picked.keys && matches!(event.key, Key::Enter | Key::Escape) {
            if event.key == Key::Enter {
                copy(nova, thing);
            }
            return unpick(nova, thing);
        }
    }
    if mods.shift && !modes.alt {
        let to: Option<fn(&Pane, f64) -> f64> = match event.key {
            Key::PageUp => Some(|p, page| p.top() - page),
            Key::PageDown => Some(|p, page| p.top() + page),
            Key::Home => Some(|_, _| 0.0),
            Key::End => Some(|_, _| f64::MAX),
            _ => None,
        };
        if let Some(to) = to {
            return moves(nova, thing, |pane| pane.go(to(pane, page)));
        }
    }
    // Ctrl+C copies a selection even after the shell has ended.
    let ended = pane.ended().is_some();
    let ctrl = !MAC && mods == (Mods { ctrl: true, cmd: true, ..Mods::NONE });
    if ctrl && event.letter() == Some('c') && copy(nova, thing) {
        return unpick(nova, thing);
    }
    if ended {
        if event.key == Key::Enter
            && let Some(pane) = self::pane(nova, thing)
        {
            pane.at = None;
            let ups = pane.copy.again();
            tell(nova, thing, ups);
        }
        return;
    }
    if cfg!(windows) && ctrl && event.letter() == Some('v') {
        return ask_paste(nova, thing);
    }
    let down = (modes.keys & keys::EVENTS != 0).then_some(event.key);
    let press = if down.is_some() && self::pane(nova, thing).is_some_and(|pane| pane.down == down) {
        Press::Again
    } else {
        Press::Down
    };
    if let Some(pane) = self::pane(nova, thing) {
        pane.down = down;
    }
    if let Some(bytes) = keys::key(&event, press, &modes) {
        typed(nova, thing, &bytes);
    }
}

/// No key is down any more, or nobody would say so: the keyboard went elsewhere.
fn let_go(nova: &mut Nova, thing: ThingId) {
    if let Some(pane) = pane(nova, thing).filter(|pane| pane.down.is_some()) {
        pane.down = None;
    }
}

fn key_up(nova: &mut Nova, thing: ThingId, event: KeyEvent) {
    let modes = seen(nova, thing).map(|p| p.copy.modes()).unwrap_or_default();
    let_go(nova, thing);
    if let Some(bytes) = keys::key(&event, Press::Up, &modes) {
        write(nova, thing, &bytes);
    }
}

/// Where the picked end goes with this key.
fn step(pane: &Pane, picked: &Picked, key: Key) -> Option<Place> {
    let (_, rows, cols, first) = pane.edges();
    let last = pane.last();
    let (n, at) = picked.end();
    let at = at.min(cols);
    Some(match key {
        Key::Left if at > 0 => (n, at - 1),
        Key::Left if n > first => (n - 1, cols),
        Key::Left => (n, 0),
        Key::Right if at < cols => (n, at + 1),
        Key::Right if n < last => (n + 1, 0),
        Key::Right => (n, cols),
        Key::Up => (n.saturating_sub(1).max(first), at),
        Key::Down => ((n + 1).min(last), at),
        Key::Home => (n, 0),
        Key::End => (n, pane.copy.row(n).map_or(0, |r| r.row.cols())),
        Key::PageUp => (n.saturating_sub(rows.into()).max(first), at),
        Key::PageDown => ((n + u64::from(rows)).min(last), at),
        _ => return None,
    })
}

/// A press opens a link.
fn opens(mods: Mods) -> bool {
    if MAC { mods.cmd } else { mods.ctrl }
}

/// The program wants to hear of the mouse. With Shift it is the window's.
fn heard(modes: &Modes, mods: Mods) -> bool {
    modes.mouse != Mouse::Off && !mods.shift
}

/// The cell on the screen itself, for the program.
fn on_screen(pane: &Pane, cell: Place) -> (u16, u16) {
    (cell.1, cell.0.saturating_sub(pane.edges().0) as u16)
}

/// The pointer at a place in the pane.
#[derive(Clone, Copy)]
struct Hand {
    how: Move,
    at: [f32; 2],
    /// The one that goes down.
    button: Button,
    clicks: u32,
    mods: Mods,
}

/// A button went down here, the pointer moves with it, or it comes up. True: a menu belongs there.
fn dragged(nova: &mut Nova, thing: ThingId, hand: Hand) -> bool {
    let mods = hand.mods;
    let Some(pane) = pane(nova, thing) else { return false };
    let modes = pane.copy.modes();
    let (cell, edge) = pane.place(hand.at);
    if hand.how == Move::Down {
        if opens(mods)
            && hand.button == Button::Left
            && let Some(link) = select::link(&pane.copy, cell)
        {
            crate::talk::follow(nova, thing, &link.address);
            return false;
        }
        pane.held = Some((hand.button, heard(&modes, mods)));
    }
    let Some((button, told)) = pane.held else { return false };
    if hand.how == Move::Up {
        pane.held = None;
    }
    if told {
        if pane.over.replace(cell) == Some(cell) && hand.how == Move::Drag {
            return false;
        }
        if let Some(bytes) = keys::mouse(button, hand.how, on_screen(pane, cell), mods, &modes) {
            write(nova, thing, &bytes);
        }
        return false;
    }
    if button != Button::Left {
        let down = hand.how == Move::Down && button == Button::Right;
        // As a terminal does it there: with something picked it copies, else it pastes.
        if down && cfg!(windows) {
            if copy(nova, thing) { unpick(nova, thing) } else { ask_paste(nova, thing) }
        }
        return down && !cfg!(windows);
    }
    match hand.how {
        Move::Down => {
            let unit = [Unit::Letter, Unit::Word, Unit::Line][(hand.clicks.max(1) as usize - 1) % 3];
            pane.picked = match pane.picked {
                Some(mut picked) if mods.shift && unit == Unit::Letter => {
                    picked.drag(&pane.copy, cell, edge);
                    Some(picked)
                }
                _ => Some(Picked::new(&pane.copy, cell, edge, unit)),
            };
        }
        Move::Drag => {
            if let Some(mut picked) = pane.picked {
                picked.drag(&pane.copy, cell, edge);
                pane.picked = Some(picked);
            }
            let y = hand.at[1];
            let out = if y < 0.0 { y } else { (y - pane.size[1]).max(0.0) };
            pane.pull = f64::from(out).clamp(-240.0, 240.0);
            pane.pulled = pane.pulled.filter(|_| pane.pull != 0.0);
            pane.over = Some(edge);
        }
        Move::Up => {
            (pane.pull, pane.pulled) = (0.0, None);
            pane.picked = pane.picked.filter(|p| !p.is_empty());
        }
    }
    false
}

/// So many points towards the end.
fn wheeled(nova: &mut Nova, thing: ThingId, by: f32, at: [f32; 2], mods: Mods) {
    let Some(pane) = pane(nova, thing) else { return };
    let modes = pane.copy.modes();
    let rows = f64::from(by / pane.cell.high);
    let told = heard(&modes, mods);
    if !told && !(modes.alt && modes.wheel) {
        // An alternate screen has no history.
        if !modes.alt {
            moves(nova, thing, |pane| pane.go(pane.top() + rows));
        }
        return;
    }
    pane.wheel += rows;
    let steps = pane.wheel.trunc();
    pane.wheel -= steps;
    let up = steps < 0.0;
    let one = if told {
        let button = if up { Button::WheelUp } else { Button::WheelDown };
        keys::mouse(button, Move::Down, on_screen(pane, pane.place(at).0), mods, &modes)
    } else {
        keys::key(&KeyEvent::new(if up { Key::Up } else { Key::Down }, Mods::NONE, None), Press::Down, &modes)
    };
    if let Some(one) = one {
        write(nova, thing, &one.repeat(steps.abs().min(100.0) as usize));
    }
}

/// The pointer passes with nothing held, or left when it is nowhere.
fn moved(nova: &mut Nova, thing: ThingId, at: Option<[f32; 2]>, mods: Mods) {
    let Some(was) = seen(nova, thing) else { return };
    let (cell, opens) = (at.map(|at| was.place(at).0), opens(mods));
    if was.held.is_some() || (was.over, was.opens) == (cell, opens) {
        return;
    }
    let (modes, other) = (was.copy.modes(), was.over != cell);
    let Some(pane) = pane(nova, thing) else { return };
    (pane.over, pane.opens) = (cell, opens);
    if other
        && heard(&modes, mods)
        && let Some(cell) = cell
        && let Some(bytes) = keys::mouse(Button::None, Move::Drag, on_screen(pane, cell), mods, &modes)
    {
        write(nova, thing, &bytes);
    }
}

/// Only what opens a link was pressed or let go.
fn held(nova: &mut Nova, thing: ThingId, mods: Mods) {
    if seen(nova, thing).is_some_and(|p| p.over.is_some() && p.opens != opens(mods))
        && let Some(pane) = pane(nova, thing)
    {
        pane.opens = opens(mods);
    }
}
