//! Copies of a project that helpers have for themselves. How each is to be stands in the row of its thread and is written
//! there first. Here the disk is made to agree with that, one after the other. So it does not matter when the engine
//! dies: the next look goes on from there.

use crate::{
    Host, acts, decisions, foreign, fork, health, plans,
    tools::{folder_of, refuse},
    turn::Order,
};
use nova_model::{Copied, Copying, Gone, How, ItemId, Mark, Ms, NoCode, Row, Thing, ThingId, Who, WorkspaceId};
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

const TIGHT: &str = "Not enough disk space for a copy.";
const GONE: &str = "Its copy no longer exists.";
/// How a helper hears that it has to settle a clash. The pretend agent knows it.
pub const CLASH: &str = "Others changed the same lines, so your changes aren't in the project yet.";

/// Whether this row wants something of the disk: its helper came to rest just now, or its copy has to go.
pub fn is_due(thing: &Thing, copy: &Copied) -> bool {
    match copy.is {
        Copying::ToCome => false,
        // Until its first message nothing can have changed there, and it has to lie there for that.
        Copying::There => !thing.busy() && copy.counted != rests(thing) && !fork::is_fresh(thing),
        Copying::Goes(_) | Copying::Returns | Copying::Taken | Copying::Thrown => true,
    }
}

/// Since when it rests. As long as something it started still runs that is another time, so all is counted again after it. So is
/// that of a fork that was put away.
fn rests(thing: &Thing) -> Ms {
    let since = thing.touched + Ms::from(thing.forked.is_some() && thing.settled);
    if thing.background.is_some() || thing.waits() { -since } else { since }
}

pub fn stirs(news: &News) -> bool {
    news.rows.iter().any(|row| match row {
        Row::Thing(thing) => thing.copy.as_ref().is_some_and(|copy| is_due(thing, copy)),
        row => matches!(row, Row::Gone(Gone::Thing(_))),
    })
}

/// Nothing runs there: its next message waits for its plan, which can take days.
pub fn only_waits(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.thing(thing)?.is_some_and(|it| it.waits_for_plan()) && w.turn(thing)?.is_none())
}

/// It is to go into the project, and `who` wants that, or away. What is there already comes out again.
pub fn wants(w: &mut Write, thing: ThingId, who: Option<Who>) -> Result<()> {
    let Some(mut it) = w.thing(thing)? else { return refuse(NoCode::Missing, GONE) };
    if it.busy() && !only_waits(w, thing)? {
        return refuse(NoCode::Late, "It's still running. Wait until it's done, or stop it first.");
    }
    if who.is_some() && (it.background.is_some() || it.waits()) {
        let first = it.background.iter().flat_map(|it| &it.names).chain(&it.commands).next();
        let what = first.map_or("Something it started", |it| it);
        return refuse(
            NoCode::Late,
            format!("{what} is still running there. Wait for it to finish, or stop it first."),
        );
    }
    let Some(copy) = it.copy.as_mut() else { return refuse(NoCode::Late, GONE) };
    copy.is = match who {
        Some(who) if copy.is == Copying::There => Copying::Goes(who),
        None if copy.is == Copying::There => Copying::Thrown,
        None if copy.undoes() => Copying::Returns,
        _ => return refuse(NoCode::Late, GONE),
    };
    copy.stuck = None;
    decisions::copy_waits(w, &it)?;
    w.put_thing(it)
}

/// It goes into another project. Its copy is one of the old project, so that has to be empty, and the next one is of the new one.
/// True: its program stood in the old one.
pub fn moves(w: &mut Write, host: &Host, thing: ThingId, to: WorkspaceId, holds: bool) -> Result<bool> {
    let Some(mut it) = w.thing(thing)?.filter(|it| it.workspace != to) else { return Ok(false) };
    let Some(copy) = &it.copy else { return Ok(false) };
    let there = copy.there();
    if holds || copy.moves() || copy.waits() || there && it.busy() {
        return refuse(NoCode::Late, "Apply or discard its changes first.");
    }
    it.copy = if host.no_copy(w, to)?.is_some() { None } else { Some(host.copied(w, thing, to)?) };
    w.put_thing(it)?;
    Ok(there)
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

    /// Whether something lies in its copy that is not in the project, also what nobody has counted yet.
    pub fn holds_changes(self: &Arc<Self>, thing: ThingId) -> bool {
        let _one = crate::lock(&self.copying);
        let there = |it: &Thing| it.copy.as_ref().is_some_and(|copy| copy.there());
        let it = self.write(Keep::Soon, |w| Ok(w.thing(thing)?.is_some_and(|it| there(&it))));
        let at = self.copy_at(&thing.to_string());
        it.unwrap_or(true) && self.changes.shelf.changed(&at).map_or(at.exists(), |it| it.0 > 0 || !it.1.is_empty())
    }

    /// Right before an agent starts in one.
    pub fn makes_copy(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let _one = crate::lock(&self.copying);
        // What it changed before may still be on its way into the project.
        self.sees_to(thing)?;
        let Some(it) = self.write(Keep::Soon, |w| w.thing(thing))? else { return refuse(NoCode::Missing, GONE) };
        let Some(copy) = it.copy.clone().filter(|copy| !copy.there()) else { return Ok(()) };
        // Many may have been ordered while there was room, and what is built in each takes as much as in the project.
        if health::free(&self.folder).is_ok_and(|free| free < self.limits.room) {
            return refuse(NoCode::Failed, TIGHT);
        }
        let at = self.copy_at(&thing.to_string());
        let (project, first) =
            self.write(Keep::Soon, |w| Ok((folder_of(self, w, it.workspace)?, fork::begins_in(w, &it)?)))?;
        match first {
            Some(first) => self.changes.shelf.copy_too(&self.copy_at(&first.to_string()), &at)?,
            None => self.changes.shelf.copy(&project, &at)?,
        }
        // What the first one changed is in no project yet, and from here on it lies in this copy too.
        let (changed, left) = if first.is_some() { self.changes.shelf.changed(&at)? } else { Default::default() };
        let has = |folder: &Path| folder.join(".env").exists();
        let copy = Copied {
            no_env: has(&project) && !has(Path::new(&copy.folder)),
            folder: copy.folder,
            is: Copying::There,
            changed: changed as u32,
            left,
            ..Copied::default()
        };
        // Meanwhile the person can have chosen that it works in the project itself. Then what lies there goes at the next look.
        self.write(Keep::Disk, |w| {
            w.change_thing(thing, |it| it.copy = it.copy.take().filter(|it| !it.there()).map(|_| copy.into()))
        })
    }

    /// Nova ended between the press and the copy of a fork: it is made now and not with the first message.
    pub fn makes_missing_copies(self: &Arc<Self>) {
        let host = self.clone();
        spawn_blocking(move || {
            let all = host.write(Keep::Soon, |w| w.copied()).unwrap_or_default();
            let misses =
                |it: &&Thing| fork::is_fresh(it) && it.copy.as_ref().is_some_and(|copy| copy.is == Copying::ToCome);
            // What fails is tried again with the first message, and said then.
            all.iter().filter(misses).for_each(|it| _ = host.makes_copy(it.id));
        });
    }

    /// Does what the rows want, and clears away what no row knows.
    pub fn sees_to_copies(self: &Arc<Self>, core: &crate::Core) {
        let Some(work) = core.working() else { return };
        let host = self.clone();
        let look = move || -> Result<()> {
            let _one = crate::lock(&host.copying);
            // One that cannot go on holds up none of the others.
            let went: Vec<_> = host.write(Keep::Soon, |w| w.copied())?.iter().map(|it| host.sees_to(it.id)).collect();
            let all = host.write(Keep::Soon, |w| w.copied())?;
            let there = all.iter().filter(|it| it.copy.as_ref().is_some_and(|it| it.there()));
            let there: Vec<_> = there.map(|it| std::ffi::OsString::from(it.id.to_string())).collect();
            let lies = fs::read_dir(host.copy_at("")).into_iter().flatten().flatten().map(|it| it.file_name());
            for name in lies.filter(|it| !there.contains(it)) {
                // One that is still in use goes at the next look.
                let _ = host.changes.shelf.throw(&host.copy_at("").join(name));
            }
            went.into_iter().collect()
        };
        let host = self.clone();
        self.spawn(async move {
            let _work = work;
            // One of them may still write in its copy.
            host.those_before_are_gone().await;
            // The disk is full, say: then what it did is not written down yet.
            while let Ok(Err(_)) = spawn_blocking(look.clone()).await {
                sleep(Duration::from_secs(2)).await;
            }
        });
    }

    /// Counts what is in a copy, or takes it over.
    fn sees_to(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let Some(it) = self.write(Keep::Soon, |w| w.thing(thing))? else { return Ok(()) };
        let Some(mut copy) = it.copy.clone().filter(|copy| copy.there() && is_due(&it, copy)) else { return Ok(()) };
        let (shelf, at) = (&self.changes.shelf, self.copy_at(&thing.to_string()));
        let (mut clash, project) = (vec![], self.write(Keep::Soon, |w| folder_of(self, w, it.workspace))?);
        let returns = copy.is == Copying::Returns;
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
                shelf.take(&at, thing, &it.name).map(|files| (took, clash) = (files.is_empty(), files))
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
                // A fork keeps what it began with, also when it changed nothing of it yet.
                let goes = took || it.forked.is_none() || it.settled;
                Ok(goes && clash.is_empty() && count == 0 && copy.left.is_empty() && it.background.is_none())
            })
        };
        (copy.counted, copy.size) = (if returns { 0 } else { rests(&it) }, size(&at));
        // The first time its helper settles that.
        let settles = !clash.is_empty() && copy.back.is_none();
        copy.back = copy.back.filter(|_| !took).or(for_whom.clone().filter(|_| settles));
        copy.stuck = match came {
            Ok(true) => {
                copy.is = Copying::Taken;
                None
            }
            Ok(false) if settles || clash.is_empty() => None,
            Ok(false) => Some(format!("Its changes conflict with the project in {}", clash.join(", "))),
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
                let stays = there || busy && !only_waits(w, thing)?;
                return Ok(((), if stays { vec![] } else { vec![(thing, Order::Leave)] }));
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
