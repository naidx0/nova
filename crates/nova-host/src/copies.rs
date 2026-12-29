//! Copies of a project that helpers have for themselves. How each is to be stands in the row of its thread and is written
//! there first. Here the disk is made to agree with that, one after the other. So it does not matter when the engine
//! dies: the next look goes on from there.

use crate::{
    Host, acts, decisions, foreign, health, plans,
    tools::{folder_of, refuse},
    turn::Order,
};
use nova_model::{
    CloseCopy, Copied, Copying, Gone, How, ItemId, Mark, Ms, NoCode, Row, Thing, ThingId, Who, WorkspaceId,
};
use nova_store::{Keep, News, Result, Wait, Write};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    task::spawn_blocking,
    time::{Duration, sleep},
};

const TIGHT: &str = "There is too little room on this computer for a copy.";
const GONE: &str = "Its copy is not there any more.";
/// How a helper hears that it has to settle a clash. The pretend agent knows it.
pub const CLASH: &str = "Others changed the same lines, so nothing of yours is in the project yet.";

pub(super) enum Scan {
    Idle,
    Running,
    Again,
}

/// Whether this row wants something of the disk: its helper came to rest just now, or its copy has to go.
fn is_due(thing: &Thing, copy: &Copied) -> bool {
    match copy.is {
        Copying::ToCome => false,
        Copying::There => !thing.busy() && copy.counted != rests(thing),
        Copying::Goes(_) | Copying::Returns | Copying::Taken | Copying::Thrown => true,
    }
}

/// Since when it rests. As long as something it started still runs that is another time, so all is counted again after it.
fn rests(thing: &Thing) -> Ms {
    if thing.background.is_some() { -thing.touched } else { thing.touched }
}

pub fn stirs(news: &News) -> bool {
    news.rows.iter().any(|row| match row {
        Row::Thing(thing) => thing.copy.as_ref().is_some_and(|copy| is_due(thing, copy)),
        row => matches!(row, Row::Gone(Gone::Thing(_))),
    })
}

/// Only the team copy was restored to the winning attempt. An agent may have edited its own files since then.
pub fn wants(w: &mut Write, thing: ThingId, who: Option<Who>) -> Result<()> {
    let Some(it) = w.thing(thing)? else { return refuse(NoCode::Missing, GONE) };
    if it.lane.is_some() && who.is_some() {
        return refuse(NoCode::Invalid, "Take over the winning copy from the team.");
    }
    let Some(copy) = it.copy.as_ref() else { return refuse(NoCode::Late, GONE) };
    let next = match who {
        Some(who) if copy.is == Copying::There => Copying::Goes(who),
        // Only older windows ask for Undo and Throw away with the same message.
        None if it.swarm.is_some() || it.lane.is_some() => return refuse(NoCode::Late, "Choose again in the team."),
        None if copy.is == Copying::There => Copying::Thrown,
        None if copy.undoes() => Copying::Returns,
        _ => return refuse(NoCode::Late, GONE),
    };
    change(w, it, next)
}

pub fn close(w: &mut Write, thing: ThingId, how: CloseCopy) -> Result<()> {
    let Some(it) = w.thing(thing)? else { return refuse(NoCode::Missing, GONE) };
    let Some(next) = it.copy.as_deref().and_then(|copy| how.next(copy)) else {
        return refuse(NoCode::Late, "This copy has changed since you saw it.");
    };
    change(w, it, next)
}

fn change(w: &mut Write, mut it: Thing, next: Copying) -> Result<()> {
    if it.busy() {
        return refuse(NoCode::Late, "It is still at work. Wait until it is done, or stop it first.");
    }
    if let Some(runs) = it.background.as_ref().filter(|_| matches!(next, Copying::Goes(_))) {
        let what = runs.names.first().map_or("Something it started", |it| it);
        return refuse(NoCode::Late, format!("{what} still runs there. Wait until it is done, or stop it first."));
    }
    // A returned copy and a conflict require a fresh discard confirmation, even if the team has been idle.
    if it.swarm.is_some() || it.lane.is_some() {
        it.touched = w.now.max(it.touched.saturating_add(1));
    }
    let Some(copy) = it.copy.as_mut() else { return refuse(NoCode::Late, GONE) };
    copy.is = next;
    copy.stuck = None;
    decisions::copy_waits(w, &it)?;
    w.put_thing(it)
}

/// What an agent hears of its copy when it begins.
pub fn about(it: &Copied) -> String {
    let env = if it.no_env {
        " The project has a .env, this copy has none: say so when something fails for that."
    } else {
        ""
    };
    format!(
        "You work in a copy of the project that nobody else is in, with all that lay there, also what is in no commit. \
         What git leaves out is not in it, so install or build first when you need that.{env} Do not commit: what you \
         changed goes into the project as one."
    )
}

impl Host {
    fn copy_at(&self, thing: &str) -> PathBuf {
        self.folder.join("copies").join(thing)
    }

    /// Why there can be no copy of this project now.
    pub fn no_copy(&self, w: &Write, space: WorkspaceId) -> Result<Option<&'static str>> {
        Ok(if let Err(why) = self.changes.shelf.copies(&folder_of(self, w, space)?) {
            Some(why)
        } else if health::free(&self.folder).is_ok_and(|free| free < self.limits.room) {
            Some(TIGHT)
        } else {
            None
        })
    }

    /// The copy that a new thread will have.
    pub fn copied(&self, w: &Write, thing: ThingId, space: WorkspaceId) -> Result<Box<Copied>> {
        let project = folder_of(self, w, space)?;
        let folder = self.copy_at(&thing.to_string()).join(self.changes.shelf.copies(&project).unwrap_or_default());
        Ok(Copied { folder: folder.display().to_string(), ..Copied::default() }.into())
    }

    /// Right before an agent starts in one.
    pub fn makes_copy(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let _one = crate::lock(&self.copying);
        // What it changed before may still be on its way into the project.
        self.sees_to(thing)?;
        let Some(it) = self.write(Keep::Soon, |w| w.thing(thing))? else { return refuse(NoCode::Missing, GONE) };
        let Some(copy) = it.copy.filter(|copy| !copy.there()) else { return Ok(()) };
        // Many may have been ordered while there was room, and what is built in each takes as much as in the project.
        if health::free(&self.folder).is_ok_and(|free| free < self.limits.room) {
            return refuse(NoCode::Failed, TIGHT);
        }
        let project = self.write(Keep::Soon, |w| folder_of(self, w, it.workspace))?;
        self.changes.shelf.copy(&project, &self.copy_at(&thing.to_string()))?;
        let member = it.lane.is_some() && copy.is == Copying::ToCome;
        let has = |folder: &Path| folder.join(".env").exists();
        let copy = Copied {
            no_env: has(&project) && !has(Path::new(&copy.folder)),
            folder: copy.folder,
            is: Copying::There,
            ..Copied::default()
        };
        if member {
            return self.start_copy(thing, copy);
        }
        self.write(Keep::Disk, |w| w.change_thing(thing, |it| it.copy = Some(copy.into())))
    }

    /// The whole team shares one pass over the copies. Changes during it need only one more pass.
    pub fn sees_to_copies(self: &Arc<Self>, core: &mut crate::Core) {
        if !matches!(core.copy_scan, Scan::Idle) {
            core.copy_scan = Scan::Again;
            return;
        }
        let Some(work) = core.working() else { return };
        core.copy_scan = Scan::Running;
        let host = self.clone();
        self.spawn(async move {
            loop {
                let scan = host.clone();
                // The disk is full, say: then what it did is not written down yet.
                if let Ok(Err(_)) = spawn_blocking(move || scan.scan_copies()).await {
                    sleep(Duration::from_secs(2)).await;
                    continue;
                }
                let mut core = host.core();
                if matches!(core.copy_scan, Scan::Again) {
                    core.copy_scan = Scan::Running;
                    continue;
                }
                core.copy_scan = Scan::Idle;
                drop(work);
                break;
            }
        });
    }

    /// Does what the rows want, and clears away what no row knows.
    fn scan_copies(self: &Arc<Self>) -> Result<()> {
        let _one = crate::lock(&self.copying);
        // One that cannot go on holds up none of the others.
        let went: Vec<_> = self.write(Keep::Soon, |w| w.copied())?.iter().map(|it| self.sees_to(it.id)).collect();
        let all = self.write(Keep::Soon, |w| w.copied())?;
        let there = all.iter().filter(|it| it.copy.as_ref().is_some_and(|it| it.there()));
        let there: Vec<_> = there.map(|it| std::ffi::OsString::from(it.id.to_string())).collect();
        let lies = fs::read_dir(self.copy_at("")).into_iter().flatten().flatten().map(|it| it.file_name());
        for name in lies.filter(|it| !there.contains(it)) {
            // One that is still in use goes at the next look.
            let _ = self.changes.shelf.throw(&self.copy_at("").join(name));
        }
        went.into_iter().collect()
    }

    /// Counts what is in a copy, or takes it over.
    fn sees_to(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let Some(it) = self.write(Keep::Soon, |w| w.thing(thing))? else { return Ok(()) };
        let Some(mut copy) = it.copy.clone().filter(|copy| copy.there() && is_due(&it, copy)) else { return Ok(()) };
        let (shelf, at) = (&self.changes.shelf, self.copy_at(&thing.to_string()));
        let (mut clash, project) = (vec![], self.write(Keep::Soon, |w| folder_of(self, w, it.workspace))?);
        let returns = copy.is == Copying::Returns;
        let helper = it.swarm.is_none() && it.lane.is_none();
        if !helper {
            copy.back = None;
        }
        let for_whom = match std::mem::replace(&mut copy.is, Copying::There) {
            Copying::Goes(who) => Some(who),
            _ => copy.back.clone().filter(|_| it.mark != Mark::Stopped),
        };
        let mut took = false;
        let came = if returns {
            // It is there as it was before somebody took it over, and is counted like any other.
            shelf.gives_back(&project, &at, thing, &it.name).inspect_err(|_| copy.is = Copying::Taken).map(|()| {
                (copy.taken, copy.stuck) = (None, None);
                false
            })
        } else {
            let takes = for_whom.as_ref().map_or(Ok(()), |_| {
                let result = if it.swarm.is_some() {
                    shelf.take_winner(&at, thing, &it.name)
                } else {
                    shelf.take(&at, thing, &it.name)
                };
                result.map(|files| (took, clash) = (files.is_empty(), files))
            });
            takes.and_then(|()| {
                let (count, left) =
                    if clash.is_empty() { shelf.changed(&at)? } else { (copy.changed as usize, vec![]) };
                // Of one that is gone the row says how much it brought.
                if !took || !left.is_empty() {
                    copy.changed = count as u32;
                }
                copy.taken = copy.taken.filter(|_| count == 0);
                copy.left = left;
                Ok(clash.is_empty() && count == 0 && copy.left.is_empty() && it.background.is_none())
            })
        };
        (copy.counted, copy.size) = (if returns { 0 } else { rests(&it) }, size(&at));
        // A team has finished. Leave both versions in its copy for the person to review.
        let settles = helper && !clash.is_empty() && copy.back.is_none();
        copy.back = copy.back.filter(|_| !took).or(for_whom.clone().filter(|_| settles));
        copy.stuck = match came {
            Ok(true) => {
                copy.is = Copying::Taken;
                None
            }
            Ok(false) if settles || clash.is_empty() => None,
            Ok(false) => Some(format!("Its changes clash with the project in {}", clash.join(", "))),
            Err(no) => Some(no.words),
        };
        self.change(|w| {
            let busy = it.busy();
            // Somebody pressed or said something meanwhile: then the next look finds it as it is now.
            let same = |now: &Thing| {
                (&now.copy, now.touched, now.busy(), &now.background) == (&it.copy, it.touched, busy, &it.background)
            };
            let Some(mut now) = w.thing(thing)?.filter(same) else { return Ok(((), vec![])) };
            if let Some(why) = copy.stuck.as_ref().filter(|_| !busy) {
                now.fails(why.clone());
            }
            let there = copy.there();
            copy.taken = if took { Some(w.now) } else { copy.taken };
            now.copy = Some(copy);
            decisions::copy_waits(w, &now)?;
            w.put_thing(now)?;
            if !settles {
                // Its program stands in a folder that goes.
                return Ok(((), if there || busy { vec![] } else { vec![(thing, Order::Leave)] }));
            }
            let text = format!(
                "{CLASH} Your copy now has the project as it is with your changes in it. In these files both versions \
                 stand between <<<<<<< (the project) and >>>>>>> (yours): {}. Settle each so that what both wanted is \
                 in it, see that it works, and end your turn.",
                clash.join(", ")
            );
            let item = ItemId::new();
            plans::goes_on(w, thing, item, true)?;
            foreign::wrote(w, thing, item)?;
            if let Some(Who::Agent(by)) = for_whom {
                w.put_wait(&Wait { id: item, thing: by, upon: Some(thing), held: false, answer: None })?;
            }
            let order = acts::generated(w, thing, item, &text, How::Next, |_| true)?;
            Ok(((), order.into_iter().collect()))
        })
    }
}

/// All that lies in a folder, in bytes.
fn size(folder: &Path) -> u64 {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    let all = all.filter_map(|it| Some((it.path(), it.metadata().ok()?)));
    all.map(|(at, about)| if about.is_dir() { size(&at) } else { about.len() }).sum()
}
