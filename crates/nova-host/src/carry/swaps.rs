//! One thing takes the place of another one of its name, here or from another computer of the person. The one that was here is
//! put aside whole, with its keys, and comes back with one press for thirty days. What takes its place passes the same looks
//! as anything that comes.
//!
//! A setting is only a value and belongs to the windows: the engine says what it is to be, and one of them sets it.

use super::*;
use crate::{
    Window, lock,
    servers::{self, plugin::carries::Aside},
    tools,
};
use nova_model::{
    Down, Server, SkillGoneId,
    carry::{Swapped, Undone, pair},
};
use nova_store::{Write, now};
use serde::{Deserialize, Serialize};
use std::fs;

const SWAPS: &str = "carries-swapped";
const DECIDED: &str = "carries-decided";
/// As long as a skill that was taken away can come back.
const KEPT: Ms = 30 * 86_400_000;
/// Whoever pressed in the last moment still finds it.
const LATER: Ms = 3_600_000;
/// Far more than anybody decides, and the oldest go first.
const DECISIONS: usize = 1_000;

#[derive(Serialize, Deserialize)]
struct Swap {
    kind: Carries,
    key: String,
    name: String,
    at: Ms,
    /// The computer on which the person said so. None: this one.
    by: Option<String>,
    /// The stamps of the one that was here and of the one that came.
    was: Uuid,
    is: Uuid,
    old: Old,
    /// Written down before the first step, so that a start after a kill knows what was meant.
    moving: bool,
    /// The one from before is back, or on its way.
    undone: bool,
    /// Of a plugin: the one that comes, by the id that it gets. Whatever else has its name is of the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new: Option<Uuid>,
    /// Of a plugin: its services that were off when it came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    off: Vec<ServerId>,
    /// Of a skill that goes back: by this id the one in its place goes aside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aside: Option<Uuid>,
}

#[derive(Serialize, Deserialize)]
enum Old {
    /// It lies with those that were taken away, by the same id.
    Skill,
    Plugin(Box<Aside>),
    Service {
        it: Box<Server>,
        /// The one that comes in its place, by the id that it gets.
        new: Option<ServerId>,
    },
    Setting {
        was: String,
        to: String,
        /// No window has set it so far.
        waits: bool,
    },
}

fn other(name: &str) -> No {
    failed(format!("{name} stays, for you changed it here since."))
}

fn all(w: &Write) -> nova_store::Result<Vec<(Uuid, Swap)>> {
    w.all_kept(SWAPS)
}

/// The one from before is here, as the person wanted it, so nobody offers them these two again.
fn ends(w: &mut Write, id: Uuid, about: Uuid) -> nova_store::Result<()> {
    w.keep::<Swap>(SWAPS, id, None)?;
    decides(w, about)
}

fn decides(w: &mut Write, about: Uuid) -> nova_store::Result<()> {
    let mut all: Vec<Uuid> = w.kept(DECIDED, Uuid::nil())?.unwrap_or_default();
    all.retain(|it| *it != about);
    all.push(about);
    all.drain(..all.len().saturating_sub(DECISIONS));
    w.keep(DECIDED, Uuid::nil(), Some(&all))
}

/// This setting is to be what was said last, so what was said before waits for no window any more.
fn orders(w: &mut Write, id: Uuid, it: &Swap) -> nova_store::Result<()> {
    for (before, mut had) in all(w)?.into_iter().filter(|(_, had)| had.key == it.key) {
        if let Old::Setting { waits, .. } = &mut had.old
            && std::mem::take(waits)
        {
            w.keep(SWAPS, before, Some(&had).filter(|had| !had.undone))?;
        }
    }
    w.keep(SWAPS, id, Some(it))
}

/// What no window has set so far counts as if it was.
pub(super) fn to_be(w: &Write) -> nova_store::Result<Vec<(String, String, Ms)>> {
    let waits = |(_, it): (Uuid, Swap)| match it.old {
        Old::Setting { to, waits: true, .. } => Some((it.key, to, it.at)),
        _ => None,
    };
    Ok(all(w)?.into_iter().filter_map(waits).collect())
}

impl Host {
    fn swap(self: &Arc<Self>, id: Uuid) -> Came<Option<Swap>> {
        self.write(Keep::Soon, |w| w.kept(SWAPS, id)).map_err(crate::failed)
    }

    fn keeps_swap(self: &Arc<Self>, id: Uuid, it: Option<&Swap>) -> Came<()> {
        self.write(Keep::Disk, |w| w.keep(SWAPS, id, it)).map_err(crate::failed)
    }

    fn says_swaps(&self) {
        self.core().send(&Down::Swaps, Window::is_here);
    }

    /// This very one stands here now.
    fn is_here(self: &Arc<Self>, kind: Carries, key: &str, is: Uuid) -> Came<bool> {
        match kind {
            Carries::Skill => Ok(self.skill_at(key)? == Some(Some(is))),
            Carries::Plugin => Ok(self.plugin_at(key)?.is_some_and(|had| had.1 == is)),
            Carries::Service => {
                let all = self.write(Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
                Ok(all.iter().any(|had| had.name == key && servers::carries::is_still(had, is)))
            }
            Carries::Setting | Carries::Extension => Ok(self.one_here(kind, key)?.is_some_and(|had| had.stamp == is)),
        }
    }

    /// It took that place before, and only the answer was lost. None: it did not. By the id in it the other one comes back.
    fn came_before(self: &Arc<Self>, it: &Carried, over: Uuid) -> Came<Option<Option<Uuid>>> {
        if !self.is_here(it.kind, &it.key, it.stamp)? {
            return Ok(None);
        }
        let all = self.write(Keep::Soon, |w| all(w)).map_err(crate::failed)?;
        let of = |(_, had): &(Uuid, Swap)| {
            let same = (had.kind, &had.key, had.was, had.is) == (it.kind, &it.key, over, it.stamp);
            same && !had.moving && !had.undone
        };
        Ok(Some(all.into_iter().filter(of).max_by_key(|it| it.1.at).map(|it| it.0)))
    }

    fn one_here(self: &Arc<Self>, kind: Carries, key: &str) -> Came<Option<Carried>> {
        Ok(self.own(kind)?.into_iter().find(|it| it.key == key))
    }

    /// The one with the stamp `over` goes aside, and this one is here. When it cannot be, all is as it was. Once more changes
    /// nothing and gives the same. None: it stood here already and took no place.
    pub(super) async fn swaps_in(
        self: &Arc<Self>,
        it: Carried,
        files: Vec<CarriedFile>,
        over: Uuid,
        by: Option<String>,
    ) -> Came<Option<Uuid>> {
        let one = self.swaps.lock().await;
        let came = self.takes_its_place(it, files, over, by).await;
        // What could not be ended has its way back in the list, as soon as nobody is at it.
        drop(one);
        came.inspect_err(|_| self.says_swaps())
    }

    async fn takes_its_place(
        self: &Arc<Self>,
        it: Carried,
        files: Vec<CarriedFile>,
        over: Uuid,
        by: Option<String>,
    ) -> Came<Option<Uuid>> {
        let (host, one) = (self.clone(), it.clone());
        let before = move || {
            host.settle_swaps();
            host.came_before(&one, over)
        };
        if let Some(before) = blocking(before).await? {
            return Ok(before);
        }
        // Known before it comes, so nothing that the person adds themselves is taken for it, whenever that is.
        let (id, new) = (Uuid::now_v7(), Uuid::now_v7());
        let (host, one) = (self.clone(), it.clone());
        blocking(move || host.puts_aside(id, new, &one, over, by)).await?;
        let (kind, key, is) = (it.kind, it.key.clone(), it.stamp);
        let landed = match it.kind {
            Carries::Setting => Ok(None),
            Carries::Service => self.lands_service(&it, ServerId(new)).await.map(Some),
            _ => {
                let host = self.clone();
                blocking(move || host.lands_files(&it, files, new)).await
            }
        };
        let host = self.clone();
        let done = move || match landed {
            Ok(_) => host.swap_stands(id).map(|()| Some(id)),
            // What was here is the one thing that may not be missing. The new one can be there all the same, and only the word
            // of it was not taken.
            Err(no) => match host.settles_swap(id)? || !host.is_here(kind, &key, is)? {
                true => Err(no),
                false => Ok(Some(id)),
            },
        };
        blocking(done).await
    }

    fn puts_aside(self: &Arc<Self>, id: Uuid, new: Uuid, it: &Carried, over: Uuid, by: Option<String>) -> Came<()> {
        let changed = || failed(format!("It changed on {} since you looked", self.me.name));
        let had = self.one_here(it.kind, &it.key)?.filter(|had| had.stamp == over).ok_or_else(changed)?;
        if let Some(why) = had.stays.or_else(|| it.stays.clone()).or_else(|| servers::carries::lacks(&it.starts)) {
            return Err(failed(why));
        }
        let of = |old| Swap {
            kind: it.kind,
            key: it.key.clone(),
            name: had.name.clone(),
            at: now(),
            by,
            was: over,
            is: it.stamp,
            old,
            moving: true,
            undone: false,
            new: (it.kind == Carries::Plugin).then_some(new),
            off: vec![],
            aside: None,
        };
        match it.kind {
            Carries::Skill => {
                self.keeps_swap(id, Some(&of(Old::Skill)))?;
                let aside = self.puts_skill_aside(SkillGoneId(id), &it.key, over);
                aside.or_else(|no| self.settles_swap(id).and(Err(no)))
            }
            Carries::Plugin => {
                let one = self.plugin_at(&it.key)?.filter(|had| had.1 == over).ok_or_else(changed)?;
                self.write(Keep::Disk, |w| {
                    let aside = servers::plugin::carries::goes(w, one.0)?.ok_or_else(changed)?;
                    w.keep(SWAPS, id, Some(&of(Old::Plugin(Box::new(aside)))))
                })
                .map_err(crate::failed)
            }
            Carries::Service => self
                .write(Keep::Disk, |w| {
                    let is = |had: &Server| had.name == it.key && servers::carries::is_still(had, over);
                    let had = w.servers()?.into_iter().find(is).ok_or_else(changed)?;
                    servers::carries::goes(w, had.id)?;
                    w.keep(SWAPS, id, Some(&of(Old::Service { it: Box::new(had), new: Some(ServerId(new)) })))
                })
                .map_err(crate::failed),
            Carries::Setting => {
                let (was, to) = had.value.clone().zip(it.value.clone()).ok_or_else(changed)?;
                let it = of(Old::Setting { was, to, waits: true });
                self.write(Keep::Disk, |w| orders(w, id, &it)).map_err(crate::failed)
            }
            Carries::Extension => Err(failed(ANOTHER)),
        }
    }

    /// It stands there, and goes back with one press.
    fn swap_stands(self: &Arc<Self>, id: Uuid) -> Came<()> {
        let stands = |w: &mut Write| {
            let Some(mut it) = w.kept::<Swap>(SWAPS, id)? else { return Ok(false) };
            if let Some(new) = it.new {
                it.off = servers::plugin::carries::off(w, new)?.unwrap_or_default();
            }
            (it.moving, it.undone, it.aside) = (false, false, None);
            w.keep(SWAPS, id, Some(&it))?;
            Ok(matches!(it.old, Old::Skill))
        };
        if self.write(Keep::Disk, stands).map_err(crate::failed)? {
            self.links_skill(SkillGoneId(id));
        }
        self.says_swaps();
        Ok(())
    }

    /// Ends what was cut off by a kill, or by a disk that took nothing, on the way here or back. What stands in the place says
    /// how far it came, so this can be done as often as one likes. True: the one from before is here and nothing is left to do.
    /// False: the other one is, or something new of the person, and one press takes it back. An error: nobody can tell now, or
    /// it cannot be done now, and then it is still to be done.
    fn settles_swap(self: &Arc<Self>, id: Uuid) -> Came<bool> {
        let Some(it) = self.swap(id)? else { return Ok(true) };
        if !it.moving {
            return Ok(false);
        }
        if it.kind == Carries::Setting {
            return self.swap_stands(id).map(|()| false);
        }
        if it.kind == Carries::Skill {
            return self.settles_skill(id, &it);
        }
        let back = self.write(Keep::Disk, |w| {
            // The one from before went aside together with this word of it, so whatever has its name came later.
            let taken = match it.kind {
                Carries::Plugin => servers::plugin::carries::named(w, &it.key)?.is_some(),
                _ => w.servers()?.iter().any(|had| had.name == it.key),
            };
            match it.old {
                _ if taken => return Ok(false),
                Old::Plugin(aside) => servers::plugin::carries::comes(w, *aside)?,
                Old::Service { it, .. } => servers::carries::comes(w, *it)?,
                Old::Skill | Old::Setting { .. } => {}
            }
            w.keep::<Swap>(SWAPS, id, None)?;
            Ok(true)
        });
        match back {
            Ok(true) => {
                self.servers.wake();
                Ok(true)
            }
            // Something new has its name, or starts the same. Once that is gone it can come back.
            Ok(false) | Err(nova_store::Error::No(_)) => self.swap_stands(id).map(|()| false),
            Err(e) => Err(crate::failed(e)),
        }
    }

    fn settles_skill(self: &Arc<Self>, id: Uuid, it: &Swap) -> Came<bool> {
        let gone = SkillGoneId(id);
        match self.skill_at(&it.key)? {
            None => {
                if let Err(no) = self.brings_skill_again(gone) {
                    let lost = no.code == NoCode::Missing && !self.skill_is_aside(gone)?;
                    // Then the one that was to go, so that at least that is here.
                    let other = match it.aside.map(SkillGoneId) {
                        None => false,
                        Some(aside) => match self.brings_skill_again(aside) {
                            Ok(()) => true,
                            // It cannot come now, and only this word of it knows where it lies.
                            Err(why) if self.skill_is_aside(aside)? => return Err(if lost { why } else { no }),
                            Err(_) => false,
                        },
                    };
                    if lost {
                        // Nobody has it any more, so it is offered to nobody.
                        self.keeps_swap(id, None)?;
                    } else if other {
                        self.swap_stands(id)?;
                    }
                    return Err(no);
                }
            }
            // It is here, and perhaps only the word of it is missing.
            Some(had) if had == Some(it.was) => _ = self.brings_skill_again(gone),
            // The person changed it before it went, so nothing took its place.
            Some(had) if had != Some(it.is) && !it.undone && !self.skill_is_aside(gone)? => {}
            Some(_) => return self.swap_stands(id).map(|()| false),
        }
        let about = pair(it.was, it.is);
        let done = |w: &mut Write| if it.undone { ends(w, id, about) } else { w.keep::<Swap>(SWAPS, id, None) };
        self.write(Keep::Disk, done).map(|()| true).map_err(crate::failed)
    }

    /// What one of these took the place of is here again, and what stood there goes aside. Once more changes nothing.
    pub(super) async fn undoes(self: &Arc<Self>, all: Vec<Uuid>) -> Vec<Undone> {
        let one = self.swaps.lock().await;
        // The newest first: what it put aside is what the one before it put there.
        let mut newest: Vec<_> = all.iter().take(MOST).copied().collect();
        newest.sort_unstable_by(|a, b| b.cmp(a));
        newest.dedup();
        let mut came = HashMap::new();
        for id in newest {
            let host = self.clone();
            let no = blocking(move || host.undoes_one(id)).await.err();
            let gone = no.as_ref().is_some_and(|no| no.code == NoCode::Missing);
            came.insert(id, Undone { id, why: no.map(|no| no.words), waits: false, gone });
        }
        drop(one);
        self.says_swaps();
        all.iter().filter_map(|id| came.get(id).cloned()).collect()
    }

    fn undoes_one(self: &Arc<Self>, id: Uuid) -> Came<()> {
        // Where it was cut off is where this begins. Also of one that never came whole the person says here which one they want.
        if let Some(it) = self.swap(id)?.filter(|it| it.moving)
            && self.settles_swap(id)?
        {
            return self.decides_two(pair(it.was, it.is));
        }
        let Some(mut it) = self.swap(id)?.filter(|it| !it.undone) else { return Ok(()) };
        if it.at + KEPT <= now() {
            return Err(no(NoCode::Missing, format!("{} can no longer be brought back.", it.name)));
        }
        let (was, is, about) = (it.was, it.is, pair(it.was, it.is));
        // This one was here last, for as long as the other one was.
        let (kind, key, name) = (it.kind, it.key.clone(), it.name.clone());
        let aside = |old| Swap {
            kind,
            key: key.clone(),
            name: name.clone(),
            at: now(),
            by: None,
            was: is,
            is: was,
            old,
            moving: false,
            undone: true,
            new: None,
            off: vec![],
            aside: None,
        };
        let changed = || tools::refuse(NoCode::Failed, other(&name).words);
        let back = match it.old {
            Old::Skill => {
                let new = Uuid::now_v7();
                (it.moving, it.undone, it.aside) = (true, true, Some(new));
                self.keeps_swap(id, Some(&it))?;
                let went = self.puts_skill_aside(SkillGoneId(new), &key, is);
                // What stands there now says the rest, also when the person took it away themselves.
                if self.settles_swap(id)? {
                    return Ok(());
                }
                let stays = went.err().filter(|_| self.is_here(kind, &key, is).unwrap_or_default());
                return Err(stays.unwrap_or_else(|| other(&name)));
            }
            Old::Plugin(old) => {
                // By its id: another one of its name is of the person, and then there is no room for the one from before.
                let here = self.plugin_at(&key)?.filter(|here| Some(here.0) == it.new);
                if here.is_some_and(|here| here.1 != is) {
                    return Err(other(&name));
                }
                self.write(Keep::Disk, |w| {
                    if let Some((new, _)) = here {
                        if servers::plugin::carries::off(w, new)?.is_some_and(|off| off != it.off) {
                            return changed();
                        }
                        if let Some(new) = servers::plugin::carries::goes(w, new)? {
                            w.keep(SWAPS, Uuid::now_v7(), Some(&aside(Old::Plugin(Box::new(new)))))?;
                        }
                    }
                    servers::plugin::carries::comes(w, *old)?;
                    ends(w, id, about)
                })
            }
            Old::Service { it: old, new } => self.write(Keep::Disk, |w| {
                if let Some(new) = new.map(|new| w.server(new)).transpose()?.flatten() {
                    if !servers::carries::is_still(&new, is) {
                        return changed();
                    }
                    servers::carries::goes(w, new.id)?;
                    w.keep(SWAPS, Uuid::now_v7(), Some(&aside(Old::Service { it: Box::new(new), new: None })))?;
                }
                servers::carries::comes(w, *old)?;
                ends(w, id, about)
            }),
            Old::Setting { was: before, to, .. } => self.write(Keep::Disk, |w| {
                let here = said(w)?.into_iter().find(|had| (had.kind, &had.key) == (kind, &key));
                if here.and_then(|it| it.value).as_ref() != Some(&to) {
                    return changed();
                }
                ends(w, id, about)?;
                // By an id of its own: a window can say later than this that it has set the one that came.
                orders(w, Uuid::now_v7(), &aside(Old::Setting { was: to, to: before, waits: true }))
            }),
        };
        back.map_err(crate::failed)?;
        self.servers.wake();
        Ok(())
    }

    pub(super) fn decides_two(self: &Arc<Self>, about: Uuid) -> Came<()> {
        self.write(Keep::Disk, |w| decides(w, about)).map_err(crate::failed)
    }

    pub(super) fn decided(self: &Arc<Self>) -> Came<Vec<Uuid>> {
        let all = self.write(Keep::Soon, |w| w.kept(DECIDED, Uuid::nil()));
        Ok(all.map_err(crate::failed)?.unwrap_or_default())
    }

    /// For a window: what can go back, and what it has to set.
    pub(super) fn swapped(self: &Arc<Self>) -> Came<Vec<Swapped>> {
        // With nobody at it, what still moves was cut off. What cannot be ended now either is in the list, to be pressed again.
        let _looks = lock(&self.swaps_seen);
        let idle = self.swaps.try_lock();
        if idle.is_ok() {
            self.settle_swaps();
        }
        let all = self.write(Keep::Soon, |w| all(w)).map_err(crate::failed)?;
        let one = |(id, it): (Uuid, Swap)| {
            let sets = if let Old::Setting { to, waits: true, .. } = it.old { Some(to) } else { None };
            let open = if it.moving { idle.is_ok() } else { !it.undone || sets.is_some() };
            let shows = open && it.at + KEPT > now();
            shows.then_some(Swapped { id, kind: it.kind, key: it.key, name: it.name, at: it.at, by: it.by, sets })
        };
        Ok(all.into_iter().filter_map(one).collect())
    }

    pub(super) fn is_set(self: &Arc<Self>, ids: &[Uuid]) -> Came<()> {
        self.write(Keep::Soon, |w| {
            for id in ids {
                let Some(mut it) = w.kept::<Swap>(SWAPS, *id)? else { continue };
                if let Old::Setting { waits, .. } = &mut it.old {
                    *waits = false;
                    w.keep(SWAPS, *id, Some(&it).filter(|it| !it.undone))?;
                }
            }
            Ok(())
        })
        .map_err(crate::failed)?;
        self.says_swaps();
        Ok(())
    }

    /// Whether it is still on its way here or back, or made room for one that is, so nothing of it may go. Also when nobody can
    /// tell.
    pub(crate) fn swap_moves(self: &Arc<Self>, id: Uuid) -> bool {
        let of = |(swap, it): (Uuid, Swap)| it.moving && (swap == id || it.aside == Some(id));
        self.write(Keep::Soon, |w| all(w)).map_or(true, |all| all.into_iter().any(of))
    }

    /// The folders of plugins that are put aside. None: nobody knows, so nothing may go.
    pub(crate) fn plugins_aside(self: &Arc<Self>) -> Option<Vec<String>> {
        let all = self.write(Keep::Soon, |w| all(w)).ok()?;
        let folder =
            |it: (Uuid, Swap)| if let Old::Plugin(it) = it.1.old { Some(it.folder().to_owned()) } else { None };
        Some(all.into_iter().filter_map(folder).collect())
    }

    /// All that was cut off: what came is in its place, or what was here is here again. What cannot be ended now stays for the
    /// next time, at the latest the next start.
    pub(crate) fn settle_swaps(self: &Arc<Self>) {
        let Ok(all) = self.write(Keep::Soon, |w| all(w)) else { return };
        for (id, _) in all.into_iter().rev().filter(|(_, it)| it.moving) {
            let _ = self.settles_swap(id);
        }
    }

    /// After thirty days, with the keys of what was put aside.
    pub(crate) fn clear_swaps(self: &Arc<Self>) {
        let Ok(all) = self.write(Keep::Soon, |w| all(w)) else { return };
        for (id, it) in all.into_iter().filter(|(_, it)| !it.moving && it.at + KEPT + LATER <= now()) {
            let folder = if let Old::Plugin(it) = &it.old { Some(it.folder().to_owned()) } else { None };
            let gone = self.write(Keep::Disk, |w| {
                match it.old {
                    Old::Plugin(aside) => servers::plugin::carries::ends(w, *aside)?,
                    Old::Service { it, .. } => servers::carries::ends(w, *it)?,
                    Old::Skill | Old::Setting { .. } => {}
                }
                w.keep::<Swap>(SWAPS, id, None)
            });
            if let (Ok(()), Some(folder)) = (gone, folder) {
                let _ = fs::remove_dir_all(self.folder.join(servers::PLUGINS).join(folder));
            }
        }
        self.servers.wake();
    }
}

pub(super) async fn blocking<T: Send + 'static>(does: impl FnOnce() -> Came<T> + Send + 'static) -> Came<T> {
    spawn_blocking(does).await.unwrap_or_else(|_| Err(failed("Nova could not write it down.")))
}
