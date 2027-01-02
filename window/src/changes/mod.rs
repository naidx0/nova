//! What an agent changed, beside its talk, read like a pull request: files, one under another, with their lines. What is
//! not wanted is undone, a line can be talked about, and the rest is committed. The rest of the window knows `open`,
//! `turn`, `back`, `line` and what `Nova` hears for it.

mod both;
#[cfg(test)]
mod front_tests;
mod pull;
mod rows;
mod story;
#[cfg(test)]
pub mod tests;
mod view;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use nova_desk::{LineNote, View, Weight, written};
use nova_model::changes::{
    AskChanges, DoChanges, FileChange, GoesOut, GotChanges, Is, Kept, Line, Look, Part, Span, What,
};
use nova_model::rooms::May;
use nova_model::{
    Act, ActId, Body, CallState, Do, Down, Get, Got, Item, ItemId, Mark, No, NoCode, Outcome, Row as ListRow, RunId,
    ThingId, Tool, Up,
};
use stencil_ui::ScrollBlock;

use crate::lately::STAYS;
use crate::nova::Nova;
use pull::Pulled;
use rows::{Folds, Row, Rows, picked, rows};

pub use view::{Page, SHEET, line, reads};

/// The window's own count for what it asks starts here, far from the desk's.
pub const MINE: u64 = 1 << 40;
/// So many lines are asked for at once, and so many before and after those in sight.
const PIECE: u32 = 300;
/// So many files one sees at once, when there is the room.
const SEEN: u32 = 3;
const AROUND: usize = 200;
/// So many answers may be on their way.
const ASKED: usize = 6;
/// So many lines go to the agent with the words on them. The agent has the file.
const QUOTED: usize = 12;
/// The engine names so many commits.
const LOGGED: usize = 50;

#[derive(Default)]
pub struct Changes {
    panes: HashMap<ThingId, Pane>,
    /// Threads whose changes can be seen.
    shown: Vec<ThingId>,
    /// Who works, and the page of this computer that was open beside the talk when that began.
    works: HashMap<ThingId, Option<String>>,
}

/// What is on its way. Nobody draws it.
#[derive(Default)]
struct Asking {
    count: u64,
    asked: HashMap<u64, (ThingId, AskChanges)>,
}

#[derive(Default)]
struct Pane {
    span: Span,
    /// Its files are all that came so far.
    look: Option<Rc<Look>>,
    rows: Rc<Rows>,
    /// Counts what makes the rows others than they were.
    turn: u64,
    /// There is room for before and now beside each other.
    wide: bool,
    /// Which of the steps is looked at.
    story: story::Story,
    /// What one sees of it, before and now, and the room there is for that.
    both: both::Boths,
    room: f32,
    /// How high the page is. Nothing until it was drawn.
    high: f32,
    /// Counts what makes that, or the steps, others than they were.
    pictured: u64,
    lines: HashMap<String, Vec<Option<Rc<Line>>>>,
    folds: Folds,
    /// The part that the keys are for, or a file that has none in sight.
    at: Option<String>,
    /// The file that was pressed. It comes into sight as soon as it is there.
    goal: Option<String>,
    /// What is surely of the plan is picked as soon as it is there.
    picks: bool,
    /// The part that an undo brought back. It comes into sight too.
    back: Option<String>,
    /// Lines of it that were chosen: the first and the one after the last.
    some: Option<(String, u32, u32)>,
    message: String,
    /// The message that Nova wrote. While the person has not changed it, a better one takes its place.
    told: String,
    /// What went wrong, in words.
    trouble: Option<String>,
    looking: bool,
    again: bool,
    /// The engine said no, and what is shown here as done already is not: its next look counts, also when it is the same one.
    refused: bool,
    /// The next look shows what an undo brought back, and the keys go there.
    undid: bool,
    /// One thing after another, in the order the person did them.
    queue: VecDeque<DoChanges>,
    doing: Option<Do>,
    seen: RefCell<Range<usize>>,
    /// The last thing that was done here was an undo, and it can be brought back at once.
    undone: bool,
    /// What the person wrote on lines, as the page shows it, with what they are writing now.
    words: Vec<LineNote>,
    /// The same as the desk has it: what is being written is not in it yet.
    told_words: Vec<LineNote>,
    writes: Option<Writes>,
    /// The name of a new branch is being written.
    branch: bool,
    /// The job that something was said about. What the agent does next is read together with it.
    about: Option<RunId>,
    /// What was committed goes on to the branch there. These were the commits that nobody had there before.
    sends: Option<Vec<String>>,
    /// The same once it is committed. The next look says what goes out.
    sent: Option<Vec<String>>,
    pull: Pulled,
    /// Since when nobody looks at it, until it let go of what nobody comes back to.
    left: Option<f64>,
    /// Lines in sight are not here, and why.
    lacks: Option<String>,
}

/// Which of the words is being written, and what they were before.
struct Writes {
    at: usize,
    was: String,
}

impl Pane {
    fn files(&self) -> &[FileChange] {
        self.look.as_ref().map_or(&[], |l| &l.files)
    }

    fn part(&self, file: u32, part: u32) -> Option<(&FileChange, &Part)> {
        let file = self.files().get(file as usize)?;
        Some((file, file.parts.get(part as usize)?))
    }

    fn line(&self, file: u32, part: u32, n: u32) -> Option<&Rc<Line>> {
        let (_, part) = self.part(file, part)?;
        self.lines.get(&part.id)?.get(n as usize)?.as_ref()
    }

    /// Some of those in sight are not here.
    fn lacks_lines(&self) -> bool {
        let seen = self.seen.borrow();
        self.rows.all.iter().take(seen.end).skip(seen.start).any(|row| match *row {
            Row::Line(f, p, n) => self.line(f, p, n).is_none(),
            Row::Pair(f, p, a, b) => [a, b].into_iter().flatten().any(|n| self.line(f, p, n).is_none()),
            Row::More => true,
            _ => false,
        })
    }

    /// The file and the place of a part, by its id.
    fn find(&self, id: &str) -> Option<(usize, usize)> {
        let files = self.files().iter().enumerate();
        files.into_iter().find_map(|(f, file)| Some((f, file.parts.iter().position(|p| p.id == id)?)))
    }

    /// The steps stand over the files where one does not see at once what changed. Over a few in sight they say it twice.
    fn leads(&self) -> bool {
        let Some(look) = self.look.as_ref().filter(|it| !it.steps.is_empty()) else { return false };
        look.count > SEEN || self.high > 0.0 && view::needs(&look.files) > self.high
    }

    fn lay_out(&mut self) {
        let (files, more) = match &self.look {
            Some(look) => (&look.files[..], look.files.len() < look.count as usize),
            None => (&[][..], false),
        };
        let steps = self.look.as_ref().map_or(&[][..], |look| &look.steps);
        let leads = self.leads();
        self.folds.only = self.story.at(steps).filter(|_| leads).map(|it| it as u32);
        let says = (0..).zip(steps).filter(|(_, it)| !leads && !it.words.is_empty()).map(|(i, _)| i);
        self.folds.whys = says.collect();
        let seen = self.both.shows() || leads;
        self.rows = Rc::new(rows(seen, files, more, &self.folds, self.wide, &self.words, self.pull.spots().as_deref()));
        self.turn += 1;
    }

    /// Nobody looks at it. Whoever comes back begins at the top: the lines of two pages stay there. The engine has the others,
    /// and the rows are made again from the files.
    fn rests(&mut self) {
        let pages = 2 * self.seen.borrow().len();
        let mut near = HashMap::new();
        for row in self.rows.all.iter().take(pages) {
            let (f, p, lines) = match *row {
                Row::Line(f, p, n) => (f, p, [Some(n), None]),
                Row::Pair(f, p, a, b) => (f, p, [a, b]),
                _ => continue,
            };
            let Some((_, part)) = self.part(f, p) else { continue };
            for n in lines.into_iter().flatten() {
                let Some(line) = self.line(f, p, n) else { continue };
                // No longer than it has to be: a part can have 50,000 lines.
                let all: &mut Vec<_> = near.entry(part.id.clone()).or_default();
                all.resize(all.len().max(n as usize + 1), None);
                all[n as usize] = Some(line.clone());
            }
        }
        (self.lines, self.rows) = (near, Rc::default());
    }

    /// Everything that the keys can be for, in reading order, each with its key and whether it was decided.
    fn stops(&self) -> impl Iterator<Item = (String, bool)> {
        stops(self.files(), &self.folds)
    }

    /// The first part in sight, when this line is the first.
    fn first_from(&self, line: usize) -> Option<String> {
        self.stops().map(|it| it.0).find(|id| row_of(self, id).is_some_and(|at| at >= line))
    }

    /// What the keys are for when they were for this: a part goes when its file folds, and a file when it opens.
    fn stop_of(&self, id: &str) -> String {
        let files = self.files();
        let file = files.iter().find(|f| f.id == id || f.parts.iter().any(|p| p.id == id));
        let whole = |f: &&FileChange| f.parts.is_empty() || self.folds.shuts(f);
        match file {
            Some(file) if whole(&file) => file.id.clone(),
            Some(file) if file.id == id => file.parts[0].id.clone(),
            _ => id.into(),
        }
    }

    /// The folder has it, and not only another branch. Under its name stands which.
    fn is_here(&self, id: &str) -> bool {
        let of = |f: &&FileChange| f.id == id || f.parts.iter().any(|p| p.id == id);
        self.files().iter().find(of).is_none_or(|f| f.away.is_none())
    }

    /// Everything of a file, or of a part. Of the part with chosen lines only those.
    fn what(&self, id: &str) -> Option<What> {
        if let Some(file) = self.files().iter().find(|f| f.id == id) {
            return Some(What { path: file.path.clone(), ids: vec![file.id.clone()], lines: None });
        }
        let (file, _) = self.find(id)?;
        let lines = self.some.as_ref().filter(|_| self.some_of(id) > 0).map(|s| (s.1, s.2));
        Some(What { path: self.files()[file].path.clone(), ids: vec![id.to_owned()], lines })
    }

    /// Places of the lines of a part that came or went.
    fn changed(&self, id: &str) -> Vec<u32> {
        let Some((file, part)) = self.find(id) else { return vec![] };
        let (mut at, mut all) = (0, vec![]);
        for (is, count) in &self.files()[file].parts[part].runs {
            if *is != Is::Same {
                all.extend(at..at + count);
            }
            at += count;
        }
        all
    }

    /// How many lines that came or went are chosen in this part.
    fn some_of(&self, id: &str) -> usize {
        let Some((_, from, to)) = self.some.as_ref().filter(|s| s.0 == id) else { return 0 };
        self.changed(id).iter().filter(|n| (from..to).contains(n)).count()
    }

    /// An undo of it is on its way.
    fn goes(&self, id: &str) -> bool {
        let doing = self.doing.iter().filter_map(|it| if let Act::Changes(it) = &it.act { Some(it) } else { None });
        doing
            .chain(&self.queue)
            .any(|it| matches!(it, DoChanges::Drop { what, .. } if what.ids.iter().any(|it| it == id)))
    }

    /// Lines of a part as the agent gets them: where they are, and what they say.
    fn quoted(&self, id: &str, from: u32, to: u32) -> Option<String> {
        let (file, _) = self.find(id)?;
        let lines: Vec<&Line> =
            self.lines.get(id)?.get(from as usize..to as usize)?.iter().flatten().map(|it| &**it).collect();
        // Their numbers now. Lines that are all gone have only those from before.
        let mut now = lines.iter().filter(|it| it.is != Is::Removed).peekable();
        let ends = if now.peek().is_some() {
            (now.next(), now.next_back())
        } else {
            (lines.first(), lines.get(1..).and_then(<[_]>::last))
        };
        let path = &self.files()[file].path;
        let mut all = vec![match ends {
            (Some(first), Some(last)) => format!("{path}, lines {} to {}", first.n, last.n),
            (Some(only), None) => format!("{path}, line {}", only.n),
            _ => return None,
        }];
        let sign = |is| match is {
            Is::Same => ' ',
            Is::Added => '+',
            Is::Removed => '-',
        };
        all.extend(lines.iter().take(QUOTED).map(|it| format!("{} {}", sign(it.is), it.text)));
        if lines.len() > QUOTED {
            all.push(format!("and {} more lines", lines.len() - QUOTED));
        }
        // The person points at them and did not write them.
        Some(nova_model::inert(&all.join("\n")))
    }
}

/// Nobody has to look at it again, or nothing can be done with it here.
fn decided(file: &FileChange) -> bool {
    match &file.parts[..] {
        _ if file.away.is_some() => true,
        [] => file.kept || file.committed,
        parts => parts.iter().all(|p| matches!(p.kept, Kept::All | Kept::Committed)),
    }
}

fn stops(files: &[FileChange], folds: &Folds) -> impl Iterator<Item = (String, bool)> {
    files.iter().filter(|f| !folds.shut.contains(&f.path) && folds.has(f)).flat_map(|f| {
        let whole = f.parts.is_empty() || folds.shuts(f);
        let parts = if whole { &[][..] } else { &f.parts };
        let whole = whole.then(|| (f.id.clone(), decided(f)));
        whole.into_iter().chain(
            parts
                .iter()
                .filter(|p| folds.takes(p.step))
                .map(|p| (p.id.clone(), matches!(p.kept, Kept::All | Kept::Committed))),
        )
    })
}

/// The row that a part or a file begins with.
fn row_of(pane: &Pane, id: &str) -> Option<usize> {
    if let Some((f, p)) = pane.find(id) {
        let (f, p) = (f as u32, p as u32);
        let place = pane.rows.place(f, p).map(|it| it.rows.start);
        return place.or_else(|| pane.rows.all.iter().position(|row| *row == Row::Picked(f, p)));
    }
    let at = pane.files().iter().position(|f| f.id == id)?;
    pane.rows.heads.get(at).copied()
}

/// The lines of changes that somebody looked at, and the lists of files they belong to.
pub fn weighs(nova: &Nova) -> Weight {
    let panes = || nova.see::<Changes>().panes.values();
    let lines = || panes().flat_map(|it| it.lines.values().flatten().flatten());
    let looks = panes().filter_map(|it| it.look.as_deref()).map(written).sum::<usize>();
    let rows: usize = panes().map(|it| it.rows.all.capacity() * size_of::<rows::Row>()).sum();
    let bytes = looks + rows + lines().map(|it| size_of::<Line>() + it.text.capacity()).sum::<usize>();
    Weight { what: "lines of changes", many: lines().count(), bytes }
}

pub fn page_id(thing: ThingId) -> String {
    format!("changes-{thing}")
}

/// Shows what the job changed that this item of the talk is in, beside the talk. `path` is the file that was pressed.
pub fn open(nova: &mut Nova, thing: ThingId, item: ItemId, path: Option<&str>) {
    let pane = beside(nova, thing);
    (pane.span, pane.trouble, pane.undone, pane.about) = (Span::At(item), None, false, None);
    pane.goal = path.map(|p| p.replace('\\', "/"));
    look(nova, thing);
    nova.focus_box();
}

/// A whole plan, whose last step ended with `item`. What is surely of it is picked. It is committed with the button there.
pub fn open_plan(nova: &mut Nova, thing: ThingId, item: ItemId) {
    open(nova, thing, item, None);
    nova.my::<Changes>().panes.entry(thing).or_default().picks = true;
}

/// What this session changed, as one left it.
pub fn come(nova: &mut Nova, thing: ThingId) {
    beside(nova, thing);
    nova.focus_box();
}

/// Goes to these changes of that thread.
fn show(nova: &mut Nova, thing: ThingId, span: Span) {
    beside(nova, thing);
    choose_span(nova, thing, span);
    nova.focus_box();
}

/// It comes beside its thread, and then gets the keyboard.
fn beside(nova: &mut Nova, thing: ThingId) -> &mut Pane {
    nova.act(|d| {
        d.go(View::Changes(thing));
        d.go(View::Changes(thing));
    });
    nova.my::<Changes>().panes.entry(thing).or_default()
}

pub fn ask(nova: &mut Nova, thing: ThingId, ask: AskChanges) {
    let asking = nova.my::<Asking>();
    asking.count += 1;
    let id = MINE + asking.count;
    asking.asked.insert(id, (thing, ask.clone()));
    nova.ask(thing, Up::Get { id, get: Get::Changes(ask) });
}

/// Whether this answer is about something that was done here.
pub fn did(nova: &Nova, id: ActId) -> bool {
    nova.see::<Changes>().panes.values().any(|p| p.doing.as_ref().is_some_and(|d| d.id == id))
}

/// Something came for the desk. When an agent wrote, or came to its end, what is seen is looked at again.
pub fn hear(nova: &mut Nova, down: &Down) {
    let shown = &nova.see::<Changes>().shown;
    if shown.is_empty() {
        return;
    }
    let wrote = |i: &Item| match &i.body {
        Body::Call(call) => call.tool == Tool::Write && call.state == CallState::Done,
        Body::Ended(_) => true,
        _ => false,
    };
    let of: Vec<ThingId> = match down {
        Down::Items { thing, items, .. } if items.iter().any(wrote) => vec![*thing],
        Down::Rows { rows, .. } => {
            let rests = |row: &ListRow| match row {
                ListRow::Thing(t) if !matches!(t.mark, Mark::Working { .. }) => Some(t.id),
                _ => None,
            };
            rows.iter().filter_map(rests).collect()
        }
        _ => return,
    };
    let of: Vec<_> = of.into_iter().filter(|it| shown.contains(it)).collect();
    of.into_iter().for_each(|thing| look(nova, thing));
}

/// The window is in front again: somebody may have worked in the folder meanwhile.
pub fn back(nova: &mut Nova) {
    nova.see::<Changes>().shown.clone().into_iter().for_each(|thing| look_far(nova, thing));
}

/// An engine is there again. What was asked before it went is asked again; an act has its own id, so it is done once.
pub fn welcome(nova: &mut Nova, road: &str) {
    let open: Vec<ThingId> = nova.see::<Changes>().panes.keys().copied().collect();
    for thing in open.into_iter().filter(|it| nova.desk.road_of(*it) == Some(road)).collect::<Vec<_>>() {
        nova.my::<Asking>().asked.retain(|_, it| it.0 != thing);
        let state = nova.my::<Changes>();
        let shown = state.shown.contains(&thing);
        let Some(pane) = state.panes.get_mut(&thing) else { continue };
        pane.looking = false;
        pane.both = both::Boths::default();
        pull::forget_question(pane);
        // What was committed goes out with the next look, whether one still sees it or not.
        let looks = shown || pane.sent.is_some();
        if let Some(it) = pane.doing.clone() {
            nova.ask(thing, Up::Do(it));
        }
        if looks {
            look(nova, thing);
        }
    }
}

/// A comparison that stands in no tab any more is not kept: opened again, it is looked at anew. What the person wrote, folded
/// or chose there stays, and so does one where something went wrong, until it is seen.
pub fn lets_go(nova: &mut Nova) {
    let gone = |(thing, pane): (&ThingId, &Pane)| {
        (pane.look.is_some() && pane.trouble.is_none() && !nova.desk.has_tab(View::Changes(*thing))).then_some(*thing)
    };
    let gone: Vec<ThingId> = nova.see::<Changes>().panes.iter().filter_map(gone).collect();
    for thing in gone {
        if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) {
            (pane.look, pane.lines, pane.both) = (None, HashMap::new(), both::Boths::default());
            pane.lay_out();
        }
    }
}

/// Before each picture: what can be seen for the first time, or again, is looked at anew, and what was pressed comes into
/// sight once it is there.
pub fn turn(nova: &mut Nova) {
    both::watch(nova);
    let of = |view| if let View::Changes(thing) = view { Some(thing) } else { None };
    let shown: Vec<ThingId> =
        nova.desk.tab().map_or(vec![], |tab| tab.panes().iter().filter_map(|p| of(p.view)).collect());
    if shown != nova.see::<Changes>().shown {
        let before = std::mem::replace(&mut nova.my::<Changes>().shown, shown.clone());
        // Pictures are large. They are made again with the next look.
        for gone in before.iter().filter(|it| !shown.contains(it)) {
            let left = Some(nova.clock);
            nova.my::<Changes>()
                .panes
                .get_mut(gone)
                .into_iter()
                .for_each(|pane| (pane.both, pane.left) = (both::Boths::default(), left));
        }
        for thing in shown.iter().filter(|it| !before.contains(it)) {
            let pane = nova.my::<Changes>().panes.entry(*thing).or_default();
            (pane.pull.fresh, pane.left) = (true, None);
            if pane.rows.all.is_empty() && pane.look.is_some() {
                pane.lay_out();
            }
            if !pane.looking {
                look(nova, *thing);
            }
        }
    }
    let now = nova.clock;
    let long = |it: &(&ThingId, &Pane)| it.1.left.is_some_and(|at| now > at + STAYS);
    // Nobody could bring its lines again while its computer is away.
    let rest = nova.see::<Changes>().panes.iter().filter(long).map(|it| *it.0);
    for thing in rest.filter(|it| nova.desk.reaches(*it)).collect::<Vec<_>>() {
        if let Some(pane) = nova.quiet::<Changes>().panes.get_mut(&thing) {
            pane.left = None;
            pane.rests();
        }
    }
    for thing in &shown {
        let away = nova.desk.comes_when(*thing);
        let Some(pane) = nova.see::<Changes>().panes.get(thing) else { continue };
        let lacks = away.filter(|_| pane.lacks_lines()).map(|why| format!("More lines {why}"));
        if pane.lacks != lacks
            && let Some(pane) = nova.my::<Changes>().panes.get_mut(thing)
        {
            pane.lacks = lacks;
        }
        let told = nova.desk.notes(*thing);
        if nova.see::<Changes>().panes.get(thing).is_some_and(|p| p.told_words != told) {
            let told = told.to_vec();
            if let Some(pane) = nova.my::<Changes>().panes.get_mut(thing) {
                hear_words(pane, told);
            }
        }
    }
    let waits = |p: &Pane| p.back.is_some() || (p.goal.is_some() && !p.looking);
    for thing in shown {
        if !nova.see::<Changes>().panes.get(&thing).is_some_and(waits) {
            continue;
        }
        let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { continue };
        let mut to = pane.back.take().and_then(|id| row_of(pane, &id)).map(|at| (at, ScrollBlock::Nearest));
        // Agents name files in their own way: from the root of the disk, or from the folder.
        let is = |goal: &str, path: &str| goal.strip_suffix(path).is_some_and(|b| b.is_empty() || b.ends_with('/'));
        if !pane.looking
            && let Some(goal) = pane.goal.take()
            && let Some(at) = pane.files().iter().position(|f| is(&goal, &f.path))
        {
            to = show_file(pane, at).map(|at| (at, ScrollBlock::Start)).or(to);
        }
        if let Some((row, block)) = to {
            reveal(nova, thing, row, block);
        }
    }
}

fn reveal(nova: &mut Nova, thing: ThingId, row: usize, block: ScrollBlock) {
    nova.later(move |doc, _| {
        if let Some(list) = doc.get_element_by_id(&view::list_id(thing)) {
            doc.reveal_item(list, row, block);
        }
    });
}

/// Unfolds a file and says in which row it begins. When the step that is looked at has nothing of it, all of them are there.
fn show_file(pane: &mut Pane, at: usize) -> Option<usize> {
    if !pane.folds.has(pane.files().get(at)?) {
        pane.story.on = None;
        pane.pictured += 1;
        pane.lay_out();
    }
    let file = pane.files().get(at)?;
    if pane.folds.shuts(file) {
        let path = file.path.clone();
        turn_fold(pane, &path);
        pane.lay_out();
    }
    pane.rows.heads.get(at).copied()
}

fn lay_out(nova: &mut Nova, thing: ThingId, does: impl FnOnce(&mut Pane)) {
    if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) {
        does(pane);
        pane.lay_out();
    }
}

fn turn_fold(pane: &mut Pane, path: &str) {
    let Some(file) = pane.files().iter().find(|f| f.path == path) else { return };
    if !pane.folds.shuts(file) {
        pane.folds.open.remove(path);
        pane.folds.shut.insert(path.into());
        return;
    }
    // One that was picked folds by itself, so it is not enough that nobody shut it.
    if picked(file) {
        pane.folds.open.insert(path.into());
    }
    pane.folds.shut.remove(path);
}

/// The desk has other words than before, say none any more because they were sent. What is being written stays.
fn hear_words(pane: &mut Pane, told: Vec<LineNote>) {
    let writes = pane.writes.take().map(|it| (pane.words.swap_remove(it.at), it.was));
    pane.words.clone_from(&told);
    if let Some((word, was)) = writes {
        let at = pane.words.iter().position(|it| (&it.part, it.from, it.to) == (&word.part, word.from, word.to));
        let at = at.unwrap_or(pane.words.len());
        if at < pane.words.len() {
            pane.words[at] = word
        } else {
            pane.words.push(word)
        }
        pane.writes = Some(Writes { at, was });
    }
    pane.told_words = told;
    pane.lay_out();
}

/// One writes on the chosen lines, else on those that changed in the part that the keys are for.
fn write(nova: &mut Nova, thing: ThingId) {
    wrote(nova, thing, false);
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let lines = pane.some.clone().or_else(|| {
        let at = pane.at.clone()?;
        let changed = pane.changed(&at);
        Some((at, *changed.first()?, changed.last()? + 1))
    });
    let Some((part, from, end)) = lines else { return };
    let Some(lines) = pane.quoted(&part, from, end) else { return };
    let Some((file, _)) = pane.find(&part) else { return };
    let word = LineNote { path: pane.files()[file].path.clone(), part, from, to: end - 1, lines, words: String::new() };
    write_at(nova, thing, &word);
}

/// The words on these lines are being written, and the keyboard is there.
fn write_at(nova: &mut Nova, thing: ThingId, word: &LineNote) {
    if !may(nova, thing) {
        return;
    }
    wrote(nova, thing, false);
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let known = pane.words.iter().position(|it| (&it.part, it.from, it.to) == (&word.part, word.from, word.to));
    let at = known.unwrap_or(pane.words.len());
    if known.is_none() {
        pane.words.push(word.clone());
    }
    pane.writes = Some(Writes { at, was: pane.words[at].words.clone() });
    pane.lay_out();
    let row = pane.rows.all.iter().position(|row| *row == Row::Word(at as u32));
    row.into_iter().for_each(|row| reveal(nova, thing, row, ScrollBlock::Nearest));
    nova.focus_on(view::word_id(thing), Some(usize::MAX));
}

/// They stand as they are now, or as they were. Without a letter there are none.
fn wrote(nova: &mut Nova, thing: ThingId, back: bool) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let Some(Writes { at, was }) = pane.writes.take() else { return };
    if back {
        pane.words[at].words = was;
    }
    pane.words.retain(|it| !it.words.trim().is_empty());
    // What comes of them is read together with what is being read now.
    if let Some(Span::Job(run) | Span::Since(run)) = pane.look.as_ref().filter(|l| !l.plan).map(|l| l.span)
        && !pane.words.is_empty()
    {
        pane.about = Some(run);
    }
    keep_words(nova, thing);
}

fn unwrite(nova: &mut Nova, thing: ThingId, word: &LineNote) {
    wrote(nova, thing, false);
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    pane.words.retain(|it| it != word);
    if pane.words.is_empty() {
        pane.about = None;
    }
    keep_words(nova, thing);
}

fn keep_words(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    pane.told_words.clone_from(&pane.words);
    pane.lay_out();
    let words = pane.words.clone();
    if nova.desk.notes(thing) != words {
        nova.act(|d| d.write_on(thing, words));
    }
}

/// Those who may only look at a talk cannot change anything in its folder.
fn may(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.room(thing).is_none_or(|room| room.may() != May::Read)
}

/// Which rows are in sight. Lines around them are asked for.
fn sees(nova: &mut Nova, thing: ThingId, rows: Range<usize>) {
    if let Some(pane) = nova.see::<Changes>().panes.get(&thing) {
        pane.seen.replace(rows);
        fetch(nova, thing);
    }
}

/// Asks for the lines in sight and around that are not here yet.
fn fetch(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.see::<Changes>().panes.get(&thing) else { return };
    let Some(look) = pane.look.clone() else { return };
    let asking = &nova.see::<Asking>().asked;
    let free = ASKED.saturating_sub(asking.len());
    let asked = |file: u32, at: u32| {
        let on_its_way = |it: &(ThingId, AskChanges)| matches!(it, (of, AskChanges::Lines { look: l, file: f, from, count }) if *of == thing && *l == look.id && *f == file && (*from..from + count).contains(&at));
        asking.values().any(on_its_way)
    };
    let all = &pane.rows.all;
    let near = |r: Range<usize>| r.start.min(all.len())..r.end.min(all.len());
    let seen = pane.seen.borrow().clone();
    let (sight, around) = (near(seen.clone()), near(seen.start.saturating_sub(AROUND)..seen.end + AROUND));
    let mut wanted: Vec<(u32, u32, u32)> = vec![];
    let mut files = false;
    for row in all[sight].iter().chain(&all[around]) {
        if wanted.len() >= free {
            break;
        }
        let missing = match *row {
            Row::Line(f, p, n) => [Some((f, p, n)), None],
            Row::Pair(f, p, a, b) => [a.map(|n| (f, p, n)), b.map(|n| (f, p, n))],
            Row::More => {
                files = !asking.values().any(|a| matches!(a.1, AskChanges::Files { .. }));
                continue;
            }
            _ => continue,
        };
        for (f, p, n) in missing.into_iter().flatten() {
            if pane.line(f, p, n).is_some() {
                continue;
            }
            let before: u32 = look.files[f as usize].parts[..p as usize].iter().map(|p| p.lines).sum();
            let have = wanted.iter().any(|(file, at, count)| *file == f && (*at..at + count).contains(&(before + n)));
            if !have && !asked(f, before + n) {
                // From a round number, so that scrolling up asks for what is above too. What is here already is left out.
                let round = ((before + n) / PIECE * PIECE).max(before);
                let from = (round..before + n).find(|at| pane.line(f, p, at - before).is_none()).unwrap_or(before + n);
                wanted.push((f, from, PIECE));
            }
        }
    }
    if files {
        ask(nova, thing, AskChanges::Files { look: look.id.clone(), from: look.files.len() as u32 });
    }
    for (file, from, count) in wanted {
        ask(nova, thing, AskChanges::Lines { look: look.id.clone(), file, from, count });
    }
}

/// The same, and GitHub is asked too.
fn look_far(nova: &mut Nova, thing: ThingId) {
    if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) {
        pane.pull.fresh = true;
        look(nova, thing);
    }
}

/// Asks what is changed now. When that was asked already, once more after the answer.
fn look(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    if std::mem::replace(&mut pane.looking, true) {
        pane.again = true;
        return;
    }
    let span = pane.span;
    ask(nova, thing, AskChanges::Look { thing, span });
}

/// Which changes of this thread one looks at.
pub fn span(nova: &Nova, thing: ThingId) -> Span {
    nova.see::<Changes>().panes.get(&thing).map(|pane| pane.span).unwrap_or_default()
}

fn choose_span(nova: &mut Nova, thing: ThingId, span: Span) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    if pane.span != span {
        (pane.span, pane.trouble, pane.at, pane.undone, pane.about) = (span, None, None, false, None);
        look(nova, thing);
    }
}

pub fn got(nova: &mut Nova, id: u64, got: Result<Got, No>) {
    let Some((thing, asked)) = nova.my::<Asking>().asked.remove(&id) else { return };
    if let AskChanges::Branches { .. } = asked {
        return match got {
            Ok(Got::Changes(GotChanges::Branches(all))) => crate::foot::branches(nova, thing, all),
            Err(no) => nova.tell(no.words),
            Ok(_) => {}
        };
    }
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    match (asked, got) {
        (AskChanges::Look { .. }, got) => {
            pane.looking = false;
            match got {
                Ok(Got::Changes(GotChanges::Look(new))) => take_look(pane, *new),
                Err(no) => pane.trouble = Some(no.words),
                Ok(_) => {}
            }
            pull::read(nova, thing);
            both::begin(nova, thing);
            let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
            if std::mem::take(&mut pane.again) {
                look(nova, thing);
            } else if let Some(before) = pane.sent.take() {
                match goes_on(thing, &before, pane.look.as_ref().and_then(|l| l.out.as_ref())) {
                    Ok(it) => act(nova, it),
                    Err(words) => pane.trouble = Some(words),
                }
            }
            // Its tab was closed while this was on its way.
            lets_go(nova);
        }
        (AskChanges::Pull { .. }, it) => {
            let it = it
                .map_err(|no| no.words)
                .map(|it| if let Got::Changes(GotChanges::Pull(it)) = it { it.map(|it| *it) } else { None });
            pull::got(nova, thing, it);
        }
        (AskChanges::Both { look, files }, it) => {
            let all = if let Ok(Got::Changes(GotChanges::Both(all))) = it { all } else { vec![] };
            return both::got(nova, thing, look, files, all);
        }
        // Without an answer those from before stay.
        (AskChanges::Pulls { .. }, Ok(Got::Changes(GotChanges::Pulls(open)))) => pane.pull.open = open,
        (AskChanges::Log { job, .. }, it) => {
            let log = if let Ok(Got::Changes(GotChanges::Log(log))) = it { Some(log) } else { None };
            pull::got_log(nova, thing, job, log);
        }
        (AskChanges::Files { look, .. }, Ok(Got::Changes(GotChanges::Files(more)))) => {
            if let Some(known) = pane.look.as_mut().filter(|l| l.id == look) {
                Rc::make_mut(known).files.extend(more);
                pane.lay_out();
            }
        }
        (AskChanges::Lines { look, file, from, .. }, Ok(Got::Changes(GotChanges::Lines(lines)))) => {
            if pane.look.as_ref().is_some_and(|l| l.id == look) {
                take_lines(pane, file, from, lines);
            }
        }
        // The look is an old one. A new one is on its way, or is asked for now.
        (_, Err(no)) if no.code == NoCode::Late => look(nova, thing),
        _ => {}
    }
    if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing)
        && pane.picks
        // Not from the one that was shown before.
        && let Some(span) = pane.look.as_ref().filter(|it| it.plan && it.span == pane.span).map(|it| it.span)
    {
        pane.picks = false;
        act(nova, DoChanges::KeepOwn { thing, span });
    }
    fetch(nova, thing);
}

fn take_look(pane: &mut Pane, new: Look) {
    if let Span::At(_) = pane.span {
        pane.span = if new.last && !new.plan { Span::Last } else { new.span };
    }
    let same = pane.look.as_ref().is_some_and(|old| old.id == new.id && old.commit == new.commit);
    if !std::mem::take(&mut pane.refused) && same {
        return;
    }
    let over = |look: &Look| look.kept + look.committed == look.parts;
    // Something was said about what is being read here, and this came of it. It is read together.
    if pane.span == Span::Last
        && let Some(run) = pane.about
        && new.span != Span::Job(run)
        && !pane.look.as_deref().is_some_and(over)
    {
        (pane.span, pane.about, pane.again) = (Span::Since(run), None, true);
        return;
    }
    let was = pane.look.take();
    // All of it was decided, and now there is new work: that is the last job.
    if matches!(pane.span, Span::Since(_)) && !pane.undid && was.as_deref().is_some_and(over) && !over(&new) {
        (pane.span, pane.again) = (Span::Last, true);
    }
    let new = Rc::new(new);
    if pane.message.trim().is_empty() || pane.message == pane.told {
        pane.told.clone_from(&new.commit.message);
        pane.message.clone_from(&new.commit.message);
    }
    // Parts that are the same keep their lines. Only which of them are kept may be another.
    let ids: HashSet<&str> = new.files.iter().flat_map(|f| &f.parts).map(|p| &*p.id).collect();
    if new.files.len() == new.count as usize {
        pane.lines.retain(|id, _| ids.contains(&**id));
    }
    for part in new.files.iter().flat_map(|f| &f.parts).filter(|p| p.kept == Kept::Some) {
        pane.lines.remove(&part.id);
    }
    pane.look = Some(new.clone());
    pane.pictured += 1;
    let before: Vec<(String, bool)> = was.iter().flat_map(|look| stops(&look.files, &pane.folds)).collect();
    if std::mem::take(&mut pane.undid) {
        let back = pane.stops().find(|stop| !before.contains(stop)).map(|(id, _)| id);
        pane.back.clone_from(&back);
        pane.at = back.or(pane.at.take());
    }
    // The part the keys are for is gone, say because it was dropped: they are for the next that nobody decided on.
    pane.at = pane.at.as_deref().map(|at| pane.stop_of(at));
    if let Some(at) = pane.at.clone()
        && !pane.stops().any(|(id, _)| id == at)
    {
        let place = before.iter().position(|(id, _)| *id == at);
        let next = pane.stops().skip(place.unwrap_or(0)).chain(pane.stops()).find(|(_, done)| !done);
        pane.at = next.map(|(id, _)| id);
    }
    pane.some = None;
    pane.lay_out();
}

fn take_lines(pane: &mut Pane, file: u32, from: u32, lines: Vec<Line>) {
    let Some(look) = pane.look.clone() else { return };
    let Some(file) = look.files.get(file as usize) else { return };
    let mut lines = lines.into_iter();
    let (mut start, mut at) = (0, from);
    for part in &file.parts {
        let end = start + part.lines;
        if at < end {
            let known = pane.lines.entry(part.id.clone()).or_default();
            known.resize(part.lines as usize, None);
            while at < end {
                let Some(line) = lines.next() else { return };
                known[(at - start) as usize] = Some(Rc::new(line));
                at += 1;
            }
        }
        start = end;
    }
}

/// Does one thing after another: the second may be about what the first leaves.
fn act(nova: &mut Nova, it: DoChanges) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&it.thing()) else { return };
    let thing = it.thing();
    (pane.trouble, pane.undone) = (None, false);
    pane.queue.push_back(it);
    next(nova, thing);
}

fn next(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing).filter(|p| p.doing.is_none()) else { return };
    if let Some(act) = pane.queue.pop_front() {
        let it = Do { id: ActId::new(), act: Act::Changes(act) };
        pane.doing = Some(it.clone());
        nova.ask(thing, Up::Do(it));
    }
}

pub fn done(nova: &mut Nova, id: ActId, outcome: Outcome) {
    let is = |p: &Pane| p.doing.as_ref().is_some_and(|d| d.id == id);
    let Some((thing, pane)) = nova.my::<Changes>().panes.iter_mut().find(|(_, p)| is(p)) else { return };
    let thing = *thing;
    let it = pane.doing.take();
    let mut tells = None;
    match outcome {
        Outcome::No(no) => {
            (pane.trouble, pane.refused) = (Some(no.words), true);
            // What came after it was meant for what it would have left.
            pane.queue.clear();
            pane.sends = None;
        }
        Outcome::Ok => match it.map(|it| it.act) {
            Some(Act::Changes(DoChanges::Commit { .. } | DoChanges::CommitAll { .. })) => {
                (pane.message, pane.told) = (String::new(), String::new());
                pane.sent = pane.sends.take();
                tells = pane.sent.is_none().then_some("Committed");
            }
            Some(Act::Changes(DoChanges::Drop { .. })) => pane.undone = true,
            Some(Act::Changes(DoChanges::Undo { .. })) => pane.undid = true,
            None | Some(Act::Changes(DoChanges::Keep { .. } | DoChanges::KeepOwn { .. } | DoChanges::Ready { .. })) => {
            }
            // All else was done at GitHub, or changes what one sees of it.
            Some(it) => {
                pane.pull.fresh = true;
                match it {
                    Act::Changes(DoChanges::Push { .. }) => tells = Some("Pushed"),
                    Act::Changes(DoChanges::Answer { words, .. }) => pull::went(pane, &words),
                    _ => {}
                }
            }
        },
    }
    if let Some(words) = tells {
        nova.tell(words);
    }
    look(nova, thing);
    next(nova, thing);
}

/// Picks a part, a file or the chosen lines for the commit, or no longer, and goes on to the next. It shows at once, before the engine has said so.
fn keep(nova: &mut Nova, thing: ThingId, id: &str) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let Some(what) = pane.what(id).filter(|_| pane.is_here(id)) else { return };
    let kept = !pane.stops().any(|(i, done)| i == id && done);
    if what.lines.is_none()
        && let Some(look) = &mut pane.look
    {
        let look = Rc::make_mut(look);
        for file in &mut look.files {
            let whole = file.id == id;
            for part in file.parts.iter_mut().filter(|p| whole || p.id == id) {
                part.kept = if kept { Kept::All } else { Kept::No };
                pane.folds.open.remove(&part.id);
            }
            if whole {
                file.kept = kept;
            }
        }
    }
    pane.some = None;
    pane.at = Some(pane.stop_of(id));
    pane.lay_out();
    let span = look_span(pane);
    act(nova, DoChanges::Keep { thing, span, what, kept });
    if kept {
        step(nova, thing, true, true);
    }
}

/// What is shown is one certain job, also when "the last one" is another meanwhile.
fn look_span(pane: &Pane) -> Span {
    pane.look.as_ref().map_or(pane.span, |l| l.span)
}

fn drop_it(nova: &mut Nova, thing: ThingId, id: &str) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let Some(what) = pane.what(id).filter(|_| !pane.goes(id) && pane.is_here(id)) else { return };
    (pane.some, pane.at) = (None, Some(id.to_owned()));
    let span = look_span(pane);
    act(nova, DoChanges::Drop { thing, span, what });
}

/// What was picked, or else everything that is shown.
fn commit(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.my::<Changes>().panes.get(&thing).filter(|p| p.doing.is_none()) else { return };
    let Some(look) = pane.look.as_ref().filter(|_| !pane.message.trim().is_empty()) else { return };
    let (span, message) = (look.span, pane.message.clone());
    let it = if look.commit.no.is_none() {
        DoChanges::Commit { thing, span, message, kept: look.kept }
    } else if look.commit.all && !(look.plan && pane.looking) {
        // What was just picked of a plan is not seen yet.
        DoChanges::CommitAll { thing, span, message, look: look.id.clone() }
    } else {
        return;
    };
    act(nova, it);
}

/// Whether what is committed here goes on to the branch there with the same press. Not when it is the one that all others
/// start from, or nobody knows which one that is: that takes a press of its own.
fn goes_on_with(look: &Look) -> bool {
    look.out
        .as_ref()
        .is_some_and(|out| out.push.is_some() && !out.into.is_empty() && look.branch.as_ref() != Some(&out.into))
}

fn commit_and_push(nova: &mut Nova, thing: ThingId) {
    // While something else is on its way nothing is committed, and then nothing is to go out later either.
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing).filter(|p| p.doing.is_none()) else { return };
    let look = pane.look.as_deref().filter(|it| goes_on_with(it));
    let before = look.and_then(|it| it.out.as_ref()?.push.clone());
    commit(nova, thing);
    if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing).filter(|p| p.doing.is_some()) {
        pane.sends = before;
    }
}

/// What goes out after a commit: that one and those the person knew of, or nothing.
fn goes_on(thing: ThingId, before: &[String], out: Option<&GoesOut>) -> Result<DoChanges, String> {
    let all = out.and_then(|out| Some((&out.head, out.push.as_deref()?)));
    let Some((head, [_, rest @ ..])) = all else { return Err("This branch has no remote to push to.".into()) };
    // Of very many only the newest are named.
    if rest.len() > before.len() || !before.starts_with(rest) || rest.len() < before.len().min(LOGGED - 1) {
        return Err("Not pushed. Someone else committed too. Check the commits, then click Push.".into());
    }
    Ok(DoChanges::Push { thing, head: head.clone() })
}

fn push(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.see::<Changes>().panes.get(&thing).filter(|p| p.doing.is_none()) else { return };
    let out = pane.look.as_ref().and_then(|l| l.out.as_ref()).filter(|out| out.push.is_some());
    if let Some(head) = out.map(|out| out.head.clone()) {
        act(nova, DoChanges::Push { thing, head });
    }
}

/// A name for a branch, from the first line of what the commit says.
fn branch_name(message: &str) -> String {
    let words = message.lines().next().unwrap_or_default().to_lowercase();
    let words: Vec<&str> =
        words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|it| !it.is_empty()).take(6).collect();
    words.join("-")
}

/// The name is being written, or no longer. With one the work goes on in that branch.
fn name_branch(nova: &mut Nova, thing: ThingId, begins: bool, name: Option<String>) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    pane.branch = begins;
    if let Some(name) = name.map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()) {
        act(nova, DoChanges::Branch { thing, name });
    }
    if begins {
        nova.focus_on(view::branch_id(thing), Some(0));
    }
}

fn publish(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing).filter(|p| p.doing.is_none()) else { return };
    let Some(out) = pane.look.as_ref().and_then(|l| l.out.as_ref()) else { return };
    if let Some(no) = out.no.clone() {
        pane.trouble = Some(no);
        return;
    }
    let GoesOut { head, to, title, text, .. } = out.clone();
    act(nova, DoChanges::Publish { thing, head, to, title, text });
}

/// The keys go to the next part, or the one before. `open`: only to one that nobody decided on.
fn step(nova: &mut Nova, thing: ThingId, on: bool, open: bool) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let stops: Vec<(String, bool)> = pane.stops().collect();
    let at = pane.at.as_ref().map(|at| pane.stop_of(at)).and_then(|at| stops.iter().position(|(id, _)| *id == at));
    let fits = |s: &&(String, bool)| !open || !s.1;
    let next = match (at, on) {
        (None, _) => stops.iter().find(fits),
        (Some(at), true) => stops[at + 1..].iter().find(fits).or_else(|| stops.iter().filter(|_| open).find(fits)),
        (Some(at), false) => stops[..at].iter().rfind(fits),
    };
    if let Some((id, _)) = next {
        (pane.at, pane.some, pane.back) = (Some(id.clone()), None, Some(id.clone()));
        pane.turn += 1;
    }
}

/// Lines of a part, from one to another. `more`: also those that were chosen before.
fn choose_lines(nova: &mut Nova, thing: ThingId, id: &str, (from, to): (u32, u32), more: bool) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let (from, to) = (from.min(to), from.max(to) + 1);
    let now = match pane.some.take().filter(|s| more && s.0 == id) {
        Some((id, a, b)) => (id, a.min(from), b.max(to)),
        None => (id.to_owned(), from, to),
    };
    pane.some = Some(now);
    pane.at = Some(id.to_owned());
    pane.turn += 1;
}

/// One more changed line of the part, or one less.
fn more_lines(nova: &mut Nova, thing: ThingId, id: &str, more: bool) {
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let changed = pane.changed(id);
    let known = pane.some.take().filter(|s| s.0 == id);
    let from = known.as_ref().map_or(changed.first().copied().unwrap_or(0), |s| s.1);
    let to = known.map_or(from, |s| s.2);
    let to = if more {
        changed.iter().find(|n| **n >= to).map_or(to, |n| n + 1)
    } else {
        changed.iter().rfind(|n| **n + 1 < to).map_or(from, |n| n + 1)
    };
    pane.some = (to > from).then(|| (id.to_owned(), from, to));
    pane.turn += 1;
}
