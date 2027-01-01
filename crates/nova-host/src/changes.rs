//! What changed in the folder of a thread. Remembers how it lay before each turn, notes what the agent says it changed,
//! and answers a window. Git does the work, on threads where nobody waits for it.

use crate::{Host, acts, copies, failed, place, say_ahead, say_done, tools, words};
use base64::{Engine, engine::general_purpose::STANDARD};
use nova_changes::{Book, Shelf, Tools, WROTE};
use nova_link::Line;
use nova_model::{
    Act, ActId, Body, Call, CallState, Do, Down, Ended, Got, Item, ItemId, Kind, Ms, No, NoCode, Outcome, PlanId,
    RunId, Thing, ThingId, Through, Tool, Who, Wrote,
    changes::{AskChanges, DoChanges, GotChanges, Holds, Paper, Pull, Span},
    files::{self, FileKind},
};
use nova_store::{Error, Keep, no};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, mpsc, watch},
    task::spawn_blocking,
    time::{sleep, timeout},
};

/// An agent does not wait longer than this for Nova to note how a folder is. Then the turn begins, and the note is finished
/// beside it.
pub const WAIT: Duration = Duration::from_secs(2);
/// After this the line says what it waits for.
pub const QUIET: Duration = Duration::from_millis(700);
/// The end of a turn waits so long for what its commands wrote.
const ENDS: Duration = Duration::from_secs(20);
/// So much later than it did something an agent may tell of it.
const TELLS: Duration = Duration::from_millis(500);
/// So large may a file be that somebody reads here, in bytes.
const TEXT: u64 = 2 << 20;
const PICTURE: u64 = 8 << 20;
/// Of the first look of a page or a drawing.
const PAGE: usize = 32 << 10;
const WHY: usize = 600;
const SUBJECT: usize = 72;

pub struct Changes {
    pub shelf: Arc<Shelf>,
    /// Somebody looked, and it is on its way that this is let go when nobody reads on.
    read: AtomicBool,
    /// Acts that are being done. A repeat waits here for the first.
    pub(crate) doing: Mutex<HashMap<ActId, Arc<tokio::sync::Mutex<()>>>>,
    /// Folders whose branch is switching now, so turns in them wait until git finishes.
    switching: Mutex<HashMap<String, (usize, Arc<Notify>)>>,
}

pub struct Switching {
    host: Arc<Host>,
    folder: String,
}

impl Drop for Switching {
    fn drop(&mut self) {
        let notify = {
            let mut switching = crate::lock(&self.host.changes.switching);
            let Some((count, notify)) = switching.get_mut(&self.folder) else { return };
            *count -= 1;
            let notify = notify.clone();
            if *count == 0 {
                switching.remove(&self.folder);
            }
            notify
        };
        notify.notify_waiters();
    }
}

impl Changes {
    /// `private`: nothing of the person's own is asked, and GitHub is what a file in this folder says.
    pub fn new(folder: &Path, private: bool) -> Self {
        let (own, found) = (folder.to_owned(), OnceLock::new());
        let tools = move || {
            if found.get().is_none() {
                let mut tools = Tools::find()?;
                if private {
                    #[cfg(feature = "pretend")]
                    let gh = crate::decisions::PretendGh::program(&own);
                    #[cfg(not(feature = "pretend"))]
                    let gh = None;
                    tools.gh = gh;
                    #[cfg(feature = "pretend")]
                    if let Some(git) = Some(own.join("git")).filter(|it| it.is_file()) {
                        tools.git = git;
                    }
                }
                _ = found.set(tools);
            }
            #[cfg(not(feature = "pretend"))]
            let _ = &own;
            found.get().cloned()
        };
        Self {
            shelf: Arc::new(Shelf::new(folder.join("changes"), tools)),
            read: AtomicBool::new(false),
            doing: Mutex::default(),
            switching: Mutex::default(),
        }
    }
}

/// What the folder says when a turn is over.
#[derive(Default)]
pub struct Told {
    /// What its commands wrote.
    pub wrote: Vec<Wrote>,
    /// When a file of code was last another one.
    pub changed_at: Option<Ms>,
    /// Whether that is all of it. Nothing where none ran that can write a file without a word.
    pub seen: Option<bool>,
}

/// One turn, told in order.
pub struct Diary {
    run: RunId,
    notes: Option<mpsc::UnboundedSender<Note>>,
    /// Since when it is noted how the folder was. The other end is gone when that did not work.
    noted: watch::Receiver<Option<Instant>>,
    /// The turn began before that, and nothing it did can have changed a file yet.
    early: bool,
    over: tokio::task::JoinHandle<Told>,
    /// It did something that can write a file without a word. Else what is different is the person's own work.
    ran: bool,
}

enum Note {
    Step {
        item: ItemId,
        path: Option<PathBuf>,
        why: String,
    },
    /// It was at work before the folder was noted.
    Late,
    /// It never was.
    Never,
}

impl Diary {
    /// Waits until it is noted how the folder was, or that cannot be told, but not longer than this.
    pub async fn is_noted(&mut self, most: Duration) -> bool {
        self.early = timeout(most, self.noted.wait_for(Option::is_some)).await.is_err();
        !self.early
    }

    /// The program ended a call that writes. Then the file is as it left it.
    pub fn call(&mut self, host: &Arc<Host>, folder: &Path, thing: ThingId, item: ItemId, call: &Call) {
        let runs = matches!(call.tool, Tool::Run | Tool::Agent | Tool::Other(_));
        self.ran |= runs;
        if self.early && (runs || call.tool == Tool::Write) {
            self.early = false;
            if self.noted.borrow().is_none_or(|at| at.elapsed() < TELLS)
                && let Some(notes) = &self.notes
            {
                let _ = notes.send(Note::Late);
            }
        }
        if call.tool != Tool::Write || call.state != CallState::Done {
            return;
        }
        let path = files::within(folder, &call.target).filter(|p| !call.target.is_empty() && p.is_file());
        let why = host.write(Keep::Soon, |w| Ok(why(&w.newest(thing, 0, 40)?, self.run, item))).unwrap_or_default();
        if let Some(notes) = &self.notes {
            let _ = notes.send(Note::Step { item, path, why });
        }
    }

    /// The turn did not come about: what is different since then is nobody's work in it.
    pub fn never_was(self) {
        if let Some(notes) = &self.notes {
            let _ = notes.send(Note::Never);
        }
    }

    /// Everything is written down when this comes back, so whoever hears that the turn is over can look at once.
    pub async fn ends(mut self) -> Told {
        self.notes = None;
        // A git that has not come back in the whole turn does not hold its end either.
        let noted = self.noted.borrow().is_some();
        let told = if noted { timeout(ENDS, &mut self.over).await.ok().and_then(Result::ok) } else { None };
        if !self.ran {
            return Told::default();
        }
        let told = told.unwrap_or_default();
        Told { seen: Some(told.seen == Some(true)), ..told }
    }
}

/// What the agent said right before it did this.
fn why(newest: &[Item], run: RunId, item: ItemId) -> String {
    let before = newest.iter().skip_while(|i| i.id != item).skip(1).take_while(|i| i.run == Some(run));
    let words = before.filter_map(|i| match &i.body {
        Body::Words { text, .. } => Some(text),
        _ => None,
    });
    let last = words.map(|text| text.trim()).find(|t| !t.is_empty()).unwrap_or_default();
    let last = last.rsplit("\n\n").next().unwrap_or(last).replace(['`', '*'], "");
    let last = last.trim().trim_end_matches(':');
    last[..last.floor_char_boundary(WHY)].to_owned()
}

/// A first line from what the thread is about, and what the agent said at its end.
fn message(thing: &Thing, newest: &[Item]) -> String {
    let first = thing.name.lines().next().unwrap_or_default().trim().trim_end_matches(['.', '…']);
    let first = &first[..first.floor_char_boundary(SUBJECT)];
    let said = newest.iter().find_map(|i| match &i.body {
        Body::Words { text, done: true } => Some(text.trim()),
        _ => None,
    });
    let said = said.and_then(|t| t.split("\n\n").next()).unwrap_or_default();
    let said = &said[..said.floor_char_boundary(WHY)];
    if said.is_empty() || newest.iter().all(|i| !matches!(&i.body, Body::Said(s) if s.by == Who::Me)) {
        first.to_owned()
    } else {
        format!("{first}\n\n{said}")
    }
}

/// The job of an item of the talk. The end that tells a whole plan stands for all of that, and its id is a name for it.
fn of_talk(w: &nova_store::Write, span: Span) -> Result<Span, Error> {
    let (Span::At(ItemId(id)) | Span::Job(RunId(id))) = span else { return Ok(span) };
    let Some(item) = w.item(ItemId(id))? else { return Ok(span) };
    Ok(match &item.body {
        Body::Ended(Ended { plan: Some(plan), .. }) => Span::Plan(plan.turns[0], plan.turns[1]),
        _ => item.run.map_or(span, Span::Job),
    })
}

impl Host {
    /// The folder that this thread works in.
    pub fn folder_of(self: &Arc<Self>, thing: ThingId) -> Result<PathBuf, No> {
        let found = self.write(Keep::Soon, |w| {
            let Some(thing) = w.thing(thing)? else { return Ok(None) };
            tools::afar::lies_here(&thing)?;
            // What was taken over is in the project.
            let copy = thing.copy.as_ref().filter(|it| it.there());
            copy.map_or_else(|| tools::project_in(self, w, &thing), |copy| Ok(copy.folder.clone().into())).map(Some)
        });
        found.map_err(failed)?.ok_or_else(|| no(NoCode::Missing, "This session is not there any more."))
    }

    /// Where its agent works now, and the branch that was noted there.
    fn stands(self: &Arc<Self>, thing: ThingId) -> Option<(PathBuf, Option<String>)> {
        let known = self.write(Keep::Soon, |w| self.stands_in_write(w, thing));
        known.ok().flatten()
    }

    fn stands_in_write(
        self: &Arc<Self>,
        w: &nova_store::Write,
        thing: ThingId,
    ) -> nova_store::Result<Option<(PathBuf, Option<String>)>> {
        let Some(it) = w.thing(thing)?.filter(Thing::is_thread) else { return Ok(None) };
        tools::afar::lies_here(&it)?;
        let folder =
            it.works.as_ref().map_or_else(|| tools::project_in(self, w, &it), |works| Ok(PathBuf::from(works)))?;
        Ok(Some((folder, it.branch)))
    }

    /// Waits while a branch switch is running in `folder`.
    pub async fn wait_for_switch(&self, folder: &Path) {
        let folder = tools::key(folder);
        loop {
            // Made while the list is held, so the end of that switch is not missed.
            let over = crate::lock(&self.changes.switching).get(&folder).map(|it| it.1.clone().notified_owned());
            let Some(over) = over else { return };
            over.await;
        }
    }

    /// Reserves `thing`'s folder for a branch switch before the task spawns so later sends wait for it.
    fn reserve_switch(self: &Arc<Self>, thing: ThingId) -> Result<Option<Switching>, No> {
        self.write(Keep::Soon, |w| {
            // Only the names are compared: nobody asks a disk while the engine is held.
            let there = self.stands_in_write(w, thing)?.map(|it| tools::key(&it.0));
            self.reserves(w, Some(thing), there)
        })
        .map_err(|e| match e {
            Error::No(no) => no,
            other => failed(other),
        })
    }

    /// Turns in this folder wait until the answer is dropped. Refuses when one is at work there.
    pub fn reserve_folder(self: &Arc<Self>, folder: &Path) -> nova_store::Result<Option<Switching>> {
        self.write(Keep::Soon, |w| self.reserves(w, None, Some(tools::key(folder))))
    }

    fn reserves(
        self: &Arc<Self>,
        w: &mut nova_store::Write,
        thing: Option<ThingId>,
        there: Option<String>,
    ) -> nova_store::Result<Option<Switching>> {
        for other in w.busy()? {
            // Its next message waits for its plan, and nothing runs. When that begins it waits for this switch.
            if copies::only_waits(w, other)? && !w.left(other)? {
                continue;
            }
            let same = Some(other) == thing
                || there.is_some() && self.stands_in_write(w, other)?.map(|it| tools::key(&it.0)) == there;
            if same {
                return Err(Error::No(no(
                    NoCode::Invalid,
                    "An agent works in this folder. Change the branch when it is done.",
                )));
            }
        }
        Ok(there.map(|folder| {
            let mut switching = crate::lock(&self.changes.switching);
            let entry = switching.entry(folder.clone()).or_insert_with(|| (0, Arc::new(Notify::new())));
            entry.0 += 1;
            Switching { host: self.clone(), folder }
        }))
    }

    /// The book of the folder whose branch stands under its box.
    fn stands_in(self: &Arc<Self>, thing: ThingId) -> Result<Arc<Book>, No> {
        self.stands(thing).map_or_else(|| self.book(thing), |it| self.changes.shelf.book(&it.0))
    }

    /// Another branch there. The folder was reserved under `Core` before spawning so no turn runs alongside git.
    fn switch(self: &Arc<Self>, thing: ThingId, name: &str) -> Result<(), No> {
        self.stands_in(thing)?.switch(name)?;
        if let Some((folder, was)) = self.stands(thing) {
            let branch = place::branch(&folder);
            if branch != was {
                let _ = self.write(Keep::Soon, |w| w.change_thing(thing, |it| it.branch = branch));
            }
        }
        Ok(())
    }

    /// Notes which branch lies where this thread works, after all that can have changed it.
    pub fn notes_branch(self: &Arc<Self>, thing: ThingId) {
        let host = self.clone();
        spawn_blocking(move || {
            let Some((folder, was)) = host.stands(thing) else { return };
            let branch = place::branch(&folder);
            if branch != was {
                // Said again with the next look.
                let _ = host.write(Keep::Soon, |w| w.change_thing(thing, |it| it.branch = branch));
            }
        });
    }

    /// An agent's program starts, which takes a while. Meanwhile git finds its way in the folder, so that `begins` asks
    /// it only once.
    pub fn look_ahead(self: &Arc<Self>, folder: PathBuf) {
        let shelf = self.changes.shelf.clone();
        spawn_blocking(move || shelf.book(&folder).map(|book| book.look_ahead()));
    }

    /// Before an agent gets to work: how everything lies now. Where that cannot be told the turn goes without.
    pub fn begins(self: &Arc<Self>, thing: ThingId, run: RunId, folder: PathBuf) -> Diary {
        Self::looks_at(self.changes.shelf.clone(), thing, run, folder)
    }

    fn looks_at(shelf: Arc<Shelf>, thing: ThingId, run: RunId, folder: PathBuf) -> Diary {
        let (notes, mut told) = mpsc::unbounded_channel::<Note>();
        let (says, noted) = watch::channel(None);
        // At once, and not when this thread has time for it again: it goes on to write, and waits for the disk.
        let begun = spawn_blocking(move || {
            let book = shelf.book(&folder)?;
            book.begins(thing, run).map(|()| book)
        });
        let over = tokio::spawn(async move {
            let Ok(Ok(book)) = begun.await else { return Default::default() };
            says.send_replace(Some(Instant::now()));
            while let Some(note) = told.recv().await {
                if matches!(note, Note::Never) {
                    let _ = spawn_blocking(move || book.never_was(run)).await;
                    return Default::default();
                }
                let book = book.clone();
                let _ = spawn_blocking(move || match note {
                    Note::Step { item, path, why } => book.step(run, Some(item), path.as_deref(), &why),
                    Note::Late => {
                        book.late(run);
                        Ok(())
                    }
                    Note::Never => Ok(()),
                })
                .await;
            }
            let ends = spawn_blocking(move || {
                let wrote = book.over(run).ok().flatten();
                let seen = Some(wrote.is_some());
                let mut wrote = wrote.unwrap_or_default();
                // The one that is left out can be the last one that was changed.
                let changed_at = book.changed_at(run, &wrote);
                wrote.truncate(WROTE);
                Told { wrote, changed_at, seen }
            });
            ends.await.unwrap_or_default()
        });
        Diary { run, notes: Some(notes), noted, early: false, over, ran: false }
    }

    /// A plan is through: which files it changed stands under its last step once git has said it. Where that is none, or nobody
    /// knows, each step says for itself what it did.
    pub fn tells_through(self: &Arc<Self>, end: Item, runs: Vec<RunId>, mut it: Through) {
        let host = self.clone();
        spawn_blocking(move || {
            let Ok(book) = host.book(end.thing) else { return };
            // One that changed nothing is not remembered: mostly the first one reads, and the last one tests.
            let Some(turns) = book.turns(&runs) else { return };
            let Ok(own) = book.own(end.thing, Span::Plan(turns[0], turns[1])) else { return };
            if own.files.is_empty() {
                return;
            }
            (it.turns, it.files, it.unsure) = (turns, own.files, own.unsure);
            // Said again by each step, when this does not get there.
            let _ = host.write(Keep::Soon, |w| {
                let Some(mut item) = w.item(end.id)? else { return Ok(()) };
                let Body::Ended(ended) = &mut item.body else { return Ok(()) };
                ended.plan = Some(Box::new(it));
                w.put_item(item)
            });
        });
    }

    /// Asks git, so nobody may wait for it.
    fn book(self: &Arc<Self>, thing: ThingId) -> Result<Arc<Book>, No> {
        self.changes.shelf.book(&self.folder_of(thing)?)
    }

    /// Does what may need a look, and sees to it afterwards that this is let go when nobody reads on. What a large change
    /// shows takes megabytes, and git may need longer for it than Nova waits. Nothing wakes for it while nobody looks.
    async fn looks<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce() -> Result<T, No> + Send + 'static,
    ) -> Result<T, No> {
        let done = blocking(work).await;
        if !self.changes.read.swap(true, SeqCst) {
            let (host, rest) = (self.clone(), self.limits.idle);
            self.spawn(async move {
                loop {
                    sleep(rest).await;
                    // Before the look, so that whoever is through with one from now on sees to it themselves.
                    host.changes.read.swap(false, SeqCst);
                    let more = host.changes.shelf.rests(rest);
                    host.core().works.over.notify_one();
                    if !more || host.changes.read.swap(true, SeqCst) {
                        return;
                    }
                }
            });
        }
        done
    }

    pub fn see(self: &Arc<Self>, id: u64, ask: AskChanges, line: Line) {
        let host = self.clone();
        self.spawn(async move {
            let seen = host.clone();
            let got = host.looks(move || seen.seen(ask)).await.map(Got::Changes);
            say_ahead(&line, &Down::Got { id, got });
        });
    }

    fn seen(self: &Arc<Self>, ask: AskChanges) -> Result<GotChanges, No> {
        let of = |look: &str| self.changes.shelf.with(look);
        Ok(match ask {
            AskChanges::Look { thing, span } => {
                let asked = span;
                let known = self.write(Keep::Soon, |w| {
                    let span = of_talk(w, asked)?;
                    let mut about = w.thing(thing)?;
                    // A whole plan has a name of its own.
                    if let Span::Plan(..) = span
                        && let Some(plan) = w.plan(PlanId::of(thing))?.filter(|it| !it.title.is_empty())
                    {
                        about.iter_mut().for_each(|it| it.name.clone_from(&plan.title));
                    }
                    let words = about.map(|it| Ok::<_, Error>(message(&it, &w.newest(thing, 0, 60)?)));
                    Ok((span, words.transpose()?.unwrap_or_default()))
                });
                let (span, words) = known.map_err(failed)?;
                let mut look = self.book(thing)?.look(thing, span, &words)?;
                if let (Span::Plan(..), Span::At(end)) = (span, asked) {
                    (look.span, look.plan) = (Span::Job(RunId(end.0)), true);
                } else if let Span::Plan(..) = span {
                    (look.span, look.plan) = (asked, true);
                }
                GotChanges::Look(Box::new(look))
            }
            AskChanges::Files { look, from } => GotChanges::Files(of(&look)?.files(&look, from)?),
            AskChanges::Lines { look, file, from, count } => {
                GotChanges::Lines(of(&look)?.lines(&look, file, from, count)?)
            }
            AskChanges::Both { look, files } => {
                GotChanges::Both(of(&look)?.both(&look, &files, &self.folder.join("previews/both"))?)
            }
            AskChanges::File { thing, path } => GotChanges::File(Box::new(paper(&self.folder_of(thing)?, &path)?)),
            AskChanges::Small { thing, path } => GotChanges::File(Box::new(small(&self.folder_of(thing)?, &path)?)),
            AskChanges::Pull { thing, fresh } => GotChanges::Pull(self.book(thing)?.pull(fresh)?.map(Box::new)),
            AskChanges::Branches { thing } => GotChanges::Branches(self.stands_in(thing)?.names()?),
            AskChanges::Log { thing, job } => GotChanges::Log(self.book(thing)?.log(job)?),
            AskChanges::Pulls { thing } => GotChanges::Pulls(self.pulls(&*self.book(thing)?)?),
        })
    }

    /// The open pull requests of a repository, each with the thread that works on its branch.
    fn pulls(&self, book: &Book) -> Result<Vec<Pull>, No> {
        let found = crate::lock(&self.finder).things();
        let (mut things, spaces) = found.map_err(failed)?;
        things.retain(|it| matches!(it.kind, Kind::Thread { .. }) && !it.inside && !it.settled);
        let mut all = book.pulls()?;
        let folders: Vec<String> = spaces.iter().map(|it| it.folder.clone().unwrap_or_default()).collect();
        let on = book.branches(&folders);
        for it in &mut all {
            let there = spaces.iter().zip(&on).filter(|(_, on)| on.as_ref() == Some(&it.from)).map(|(of, _)| of.id);
            // The one that somebody was in last.
            it.thing = things.iter().find(|thing| there.clone().any(|id| id == thing.workspace)).map(|it| it.id);
        }
        Ok(all)
    }

    /// All that changed, in the way that a patch is read, and a name for it.
    pub async fn change_words(
        self: &Arc<Self>,
        thing: ThingId,
        span: Span,
        most: usize,
    ) -> Result<(String, String), No> {
        let host = self.clone();
        self.looks(move || host.book(thing)?.words(thing, host.span_of(span)?, most)).await
    }

    /// Does it once, however often it is asked for: what came of it is kept with its id.
    pub fn do_changes(self: &Arc<Self>, it: Do, line: Line) {
        let host = self.clone();
        // Reserve branch switches before returning to the connection loop so a following Say waits for git.
        let reserved = match &it.act {
            Act::Changes(DoChanges::Switch { thing, .. }) if self.known(&it).is_none() => {
                Some(self.reserve_switch(*thing))
            }
            _ => None,
        };
        self.spawn(async move {
            let doing = || crate::lock(&host.changes.doing);
            let turn = {
                // Under both locks, as in `leave`. Without an answer the window asks the next engine.
                let core = host.core();
                if core.leaves {
                    return;
                }
                doing().entry(it.id).or_default().clone()
            };
            let held = turn.lock().await;
            let outcome = match host.known(&it) {
                Some(outcome) => outcome,
                None => {
                    let done = match (&it.act, &reserved) {
                        (Act::Changes(DoChanges::Switch { .. }), Some(Err(no))) => Err(no.clone()),
                        (Act::Changes(it), _) => {
                            let (mine, it) = (host.clone(), it.clone());
                            host.looks(move || mine.carry_out(it)).await
                        }
                        (Act::AddSkill { workspace, source }, _) => host.add_skill(it.id, *workspace, source).await,
                        (Act::RemoveSkill { id, workspace, skill, is }, _) => {
                            let (mine, id, workspace, skill, is) = (host.clone(), *id, *workspace, skill.clone(), *is);
                            blocking(move || mine.remove_skill(id, workspace, &skill, is)).await
                        }
                        (Act::BringSkill { id, workspace }, _) => {
                            let (mine, id, workspace) = (host.clone(), *id, *workspace);
                            blocking(move || mine.bring_skill(id, workspace)).await
                        }
                        _ => Err(no(NoCode::Invalid, acts::OLD)),
                    };
                    let noted = {
                        let mut core = host.core();
                        let noted = core.store.act(&it, |w| {
                            done.map_err(Error::No)?;
                            match it.act {
                                Act::AddSkill { workspace, .. } => {
                                    crate::skills::received(w, it.id)?;
                                    crate::skills::changed(w, workspace)?;
                                    if let Some(project) = w.workspace(workspace)? {
                                        w.put_workspace(project)?;
                                    }
                                }
                                Act::RemoveSkill { id, .. } => crate::skills::gone::went(&host, w, id)?,
                                Act::BringSkill { id, .. } => crate::skills::gone::came(&host, w, id)?,
                                _ => {}
                            }
                            Ok(())
                        });
                        noted.map_err(failed).map(|(outcome, made)| {
                            if let Some(((), news)) = made {
                                host.after(&mut core, news);
                            }
                            outcome
                        })
                    };
                    let mine = host.clone();
                    match (&it.act, noted) {
                        (Act::BringSkill { id, .. }, Ok(Outcome::Ok)) => {
                            let id = *id;
                            let _ = spawn_blocking(move || mine.clear_skill(id)).await;
                            Outcome::Ok
                        }
                        (Act::RemoveSkill { id, .. }, Err(no)) => {
                            // Nobody would know that it is away.
                            let id = *id;
                            let _ = spawn_blocking(move || mine.takes_skill_back(id)).await;
                            Outcome::No(no)
                        }
                        (_, noted) => noted.unwrap_or_else(Outcome::No),
                    }
                }
            };
            drop(held);
            doing().remove(&it.id);
            say_done(&line, it.id, outcome);
        });
    }

    /// What came of it the first time.
    fn known(&self, it: &Do) -> Option<Outcome> {
        let not_yet = |_: &mut nova_store::Write| Err::<(), _>(Error::Io(std::io::ErrorKind::NotFound.into()));
        self.core().store.act(it, not_yet).ok().map(|(outcome, _)| outcome)
    }

    /// Which jobs these changes are, when they are named by a place in the talk.
    fn span_of(self: &Arc<Self>, span: Span) -> Result<Span, No> {
        self.write(Keep::Soon, |w| of_talk(w, span)).map_err(failed)
    }

    fn carry_out(self: &Arc<Self>, mut it: DoChanges) -> Result<(), No> {
        if let Some(span) = it.span() {
            *span = self.span_of(*span)?;
        }
        if let DoChanges::Switch { thing, name } = &it {
            return self.switch(*thing, name);
        }
        let book = self.book(it.thing())?;
        match it {
            DoChanges::Switch { .. } => Ok(()),
            DoChanges::Keep { thing, span, what, kept } => book.keep(thing, span, &what, kept),
            DoChanges::KeepOwn { thing, span } => book.keep_own(thing, span),
            DoChanges::Drop { thing, span, what } => book.put_back(thing, span, &what),
            DoChanges::Undo { .. } => book.undo(),
            DoChanges::Commit { thing, span, message, kept } => book.commit(thing, span, &message, kept),
            DoChanges::CommitAll { thing, span, message, look } => book.commit_all(thing, span, &message, &look),
            DoChanges::Ready { who, .. } => book.ready(&who),
            DoChanges::Branch { name, .. } => book.branch(&name),
            DoChanges::Push { head, .. } => book.push(&head),
            DoChanges::Publish { head, to, title, text, .. } => book.publish(&head, &to, &title, &text),
            DoChanges::Answer { url, talk, words, .. } => book.answer(&url, talk.as_deref(), &words),
            DoChanges::Settle { url, talk, settled, .. } => book.settle(&url, &talk, settled),
            DoChanges::Next { head, next, .. } => book.next(&head, next),
            DoChanges::Again { job, .. } => book.again(job),
        }
    }
}

/// A file that an agent named, for the person to read.
fn paper(folder: &Path, path: &str) -> Result<Paper, No> {
    let (mut it, bytes) = read(folder, path)?;
    match it.holds {
        Holds::Picture => it.inside = STANDARD.encode(bytes),
        Holds::Text => it.inside = String::from_utf8_lossy(&bytes).into_owned(),
        _ => {}
    }
    Ok(it)
}

/// Only its first look.
fn small(folder: &Path, path: &str) -> Result<Paper, No> {
    let (mut it, bytes) = read(folder, path)?;
    it.inside = match (it.holds, FileKind::of(&it.path)) {
        (Holds::Picture, _) => nova_small::picture(bytes).map(|it| STANDARD.encode(it)).unwrap_or_default(),
        (Holds::Text, FileKind::Page) => String::from_utf8_lossy(&bytes[..bytes.len().min(PAGE)]).into_owned(),
        // Half a drawing is none.
        (Holds::Text, FileKind::Picture) if bytes.len() <= PAGE => String::from_utf8_lossy(&bytes).into_owned(),
        _ => String::new(),
    };
    Ok(it)
}

fn read(folder: &Path, path: &str) -> Result<(Paper, Vec<u8>), No> {
    let named = path.replace('\\', "/");
    let name = named.rsplit('/').next().unwrap_or_default();
    let missing = || no(NoCode::Missing, format!("There is no file {} there.", words::clip(name, 80)));
    let whole = files::within(folder, &named).ok_or_else(missing)?;
    let real = files::real(whole).map_err(|_| missing())?;
    let about = real.metadata().map_err(|_| missing())?;
    if about.is_dir() {
        return Err(no(NoCode::Invalid, format!("{} is a folder.", words::clip(name, 80))));
    }
    // Whoever reads from a pipe or a device waits for ever.
    if !about.is_file() {
        return Err(missing());
    }
    let below = |of: &Path, before: &str| {
        let of = files::real(of).ok()?;
        Some(format!("{before}{}", files::bare(&real).strip_prefix(files::bare(&of)).ok()?.display()))
    };
    let shown = below(folder, "").or_else(|| below(&std::env::home_dir()?, "~/"));
    let shown = shown.unwrap_or_else(|| files::bare(&real).display().to_string());
    let mut it = Paper {
        path: shown.replace('\\', "/"),
        url: files::file_url(&real.to_string_lossy()),
        size: about.len(),
        ..Paper::default()
    };
    let picture = nova_changes::is_picture(name);
    if it.size > if picture { PICTURE } else { TEXT } {
        it.holds = Holds::Large;
        return Ok((it, vec![]));
    }
    let bytes = std::fs::read(&real).map_err(|e| no(NoCode::Failed, format!("{name} cannot be read: {e}")))?;
    it.holds = if picture {
        Holds::Picture
    } else if bytes.contains(&0) {
        Holds::Binary
    } else {
        Holds::Text
    };
    Ok((it, bytes))
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, No> + Send + 'static) -> Result<T, No> {
    spawn_blocking(work).await.unwrap_or_else(|_| Err(no(NoCode::Failed, "Nova failed at this. Nothing was changed.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever begins a turn writes it down next, and that thread waits for the disk. What it woke right before would wait with it.
    #[tokio::test]
    async fn git_looks_though_the_thread_that_asked_does_not_rest() {
        let room = tempfile::tempdir().unwrap();
        let (work, nova) = (room.path().join("shop"), room.path().join("nova"));
        let made = std::process::Command::new("git").args(["init", "-q"]).arg(&work).status().unwrap();
        assert!(made.success());
        let shelf = Changes::new(&nova, true).shelf.clone();
        let diary = Host::looks_at(shelf, ThingId::new(), RunId::new(), work);
        let looked = || {
            let books = std::fs::read_dir(nova.join("changes")).into_iter().flatten().flatten();
            let mut all = books.filter_map(|it| std::fs::read_to_string(it.path().join("state.json")).ok());
            all.any(|it| it.contains("\"before\""))
        };
        let began = Instant::now();
        // Nothing is awaited here: this thread is at work.
        while !looked() {
            assert!(began.elapsed() < Duration::from_secs(20), "git waits until this one rests");
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(diary);
    }
}
