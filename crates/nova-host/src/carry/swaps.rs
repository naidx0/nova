//! One thing takes the place of another one of its name, here or from another computer of the person. The one that was here is
//! put aside whole, with its keys, and comes back with one press for thirty days. What takes its place passes the same looks
//! as anything that comes.
//!
//! A setting is only a value and belongs to the windows: the engine says what it is to be, and one of them sets it.

use super::*;
use crate::{
    Window,
    servers::{self, plugin::carries::Aside},
    tools,
};
use nova_model::{
    Down, Server, ServerId, SkillGoneId,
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
    /// Of a plugin: its services that were off when it came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    off: Vec<ServerId>,
}

#[derive(Serialize, Deserialize)]
enum Old {
    /// It lies with those that were taken away, by the same id.
    Skill,
    Plugin(Box<Aside>),
    Service {
        it: Box<Server>,
        /// The one in its place.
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
        if kind != Carries::Service {
            return Ok(self.one_here(kind, key)?.is_some_and(|had| had.stamp == is));
        }
        let all = self.write(Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
        Ok(all.iter().any(|had| had.name == key && servers::carries::is_still(had, is)))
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
        let _one = self.swaps.lock().await;
        let (host, one) = (self.clone(), it.clone());
        if let Some(before) = blocking(move || host.came_before(&one, over)).await? {
            return Ok(before);
        }
        let id = Uuid::now_v7();
        let (host, one) = (self.clone(), it.clone());
        blocking(move || host.puts_aside(id, &one, over, by)).await?;
        let landed = match it.kind {
            Carries::Setting => Ok(None),
            Carries::Service => self.lands_service(&it).await.map(Some),
            _ => {
                let host = self.clone();
                blocking(move || host.lands_files(&it, files)).await
            }
        };
        let host = self.clone();
        blocking(move || match landed {
            Ok(new) => host.is_in_place(id, new).map(|()| Some(id)),
            Err(no) => {
                // What was here is the one thing that may not be missing. The next start tries it once more.
                host.comes_back(id)?;
                Err(no)
            }
        })
        .await
    }

    fn puts_aside(self: &Arc<Self>, id: Uuid, it: &Carried, over: Uuid, by: Option<String>) -> Came<()> {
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
            off: vec![],
        };
        match it.kind {
            Carries::Skill => {
                self.keeps_swap(id, Some(&of(Old::Skill)))?;
                let aside = self.puts_skill_aside(SkillGoneId(id), &it.key, over);
                aside.or_else(|no| self.keeps_swap(id, None).and(Err(no)))
            }
            Carries::Plugin => self
                .write(Keep::Disk, |w| {
                    let aside = servers::plugin::carries::goes(w, &it.key)?.ok_or_else(changed)?;
                    w.keep(SWAPS, id, Some(&of(Old::Plugin(Box::new(aside)))))
                })
                .map_err(crate::failed),
            Carries::Service => self
                .write(Keep::Disk, |w| {
                    let had = w.servers()?.into_iter().find(|had| had.name == it.key).ok_or_else(changed)?;
                    servers::carries::goes(w, had.id)?;
                    w.keep(SWAPS, id, Some(&of(Old::Service { it: Box::new(had), new: None })))
                })
                .map_err(crate::failed),
            Carries::Setting => {
                let (was, to) = had.value.clone().zip(it.value.clone()).ok_or_else(changed)?;
                self.keeps_swap(id, Some(&of(Old::Setting { was, to, waits: true })))
            }
            Carries::Extension => Err(failed(ANOTHER)),
        }
    }

    fn is_in_place(self: &Arc<Self>, id: Uuid, came: Option<Uuid>) -> Came<()> {
        let Some(mut it) = self.swap(id)? else { return Ok(()) };
        match &mut it.old {
            Old::Skill => self.links_skill(SkillGoneId(id)),
            Old::Service { new, .. } => *new = came.map(ServerId),
            Old::Plugin(_) => {
                let off = self.write(Keep::Soon, |w| servers::plugin::carries::off(w, &it.key));
                it.off = off.map_err(crate::failed)?.unwrap_or_default();
            }
            _ => {}
        }
        it.moving = false;
        self.keeps_swap(id, Some(&it))?;
        self.says_swaps();
        Ok(())
    }

    /// Nothing came in its place, so the one that was here is here again.
    fn comes_back(self: &Arc<Self>, id: Uuid) -> Came<()> {
        let Some(it) = self.swap(id)? else { return Ok(()) };
        if matches!(it.old, Old::Skill) {
            self.brings_skill_again(SkillGoneId(id))?;
        }
        self.write(Keep::Disk, |w| {
            match it.old {
                Old::Plugin(aside) => servers::plugin::carries::comes(w, *aside)?,
                Old::Service { it, .. } => servers::carries::comes(w, *it)?,
                Old::Skill | Old::Setting { .. } => {}
            }
            w.keep::<Swap>(SWAPS, id, None)
        })
        .map_err(crate::failed)?;
        self.servers.wake();
        Ok(())
    }

    /// What one of these took the place of is here again, and what stood there goes aside. Once more changes nothing.
    pub(super) async fn undoes(self: &Arc<Self>, all: Vec<Uuid>) -> Vec<Undone> {
        let _one = self.swaps.lock().await;
        let mut came = vec![];
        for id in all.into_iter().take(MOST) {
            let host = self.clone();
            let no = blocking(move || host.undoes_one(id)).await.err();
            let gone = no.as_ref().is_some_and(|no| no.code == NoCode::Missing);
            came.push(Undone { id, why: no.map(|no| no.words), waits: false, gone });
        }
        self.says_swaps();
        came
    }

    /// An undo of a skill was cut off. The one from before is here now, or all is as it was and one can press again.
    fn ends_undo(self: &Arc<Self>, id: Uuid, mut it: Swap) -> Came<()> {
        let here = self.one_here(it.kind, &it.key)?.map(|here| here.stamp);
        if here != Some(it.is) && (self.brings_skill_again(SkillGoneId(id)).is_ok() || here == Some(it.was)) {
            self.keeps_swap(id, None)?;
            return self.decides_two(pair(it.was, it.is));
        }
        (it.moving, it.undone) = (false, false);
        self.keeps_swap(id, Some(&it))
    }

    fn undoes_one(self: &Arc<Self>, id: Uuid) -> Came<()> {
        if let Some(it) = self.swap(id)?.filter(|it| it.moving && it.undone) {
            self.ends_undo(id, it)?;
        }
        let Some(mut it) = self.swap(id)?.filter(|it| !it.undone) else { return Ok(()) };
        if it.at + KEPT <= now() {
            return Err(no(NoCode::Missing, format!("{} can no longer be brought back.", it.name)));
        }
        let (was, is) = (it.was, it.is);
        // This one was here last, for as long as the other one was.
        let aside = |old| Swap {
            kind: it.kind,
            key: it.key.clone(),
            name: it.name.clone(),
            at: now(),
            by: None,
            was: is,
            is: was,
            old,
            moving: false,
            undone: true,
            off: vec![],
        };
        let changed = || tools::refuse(NoCode::Failed, other(&it.name).words);
        match &mut it.old {
            Old::Skill => {
                let new = SkillGoneId(Uuid::now_v7());
                (it.moving, it.undone) = (true, true);
                self.keeps_swap(id, Some(&it))?;
                let went = match self.puts_skill_aside(new, &it.key, is) {
                    // The person took it away themselves.
                    Err(no) if no.code == NoCode::Missing => Ok(false),
                    went => went.map(|()| true),
                };
                let back = went.and_then(|went| {
                    let back = self.brings_skill_again(SkillGoneId(id));
                    back.or_else(|no| if went { self.brings_skill_again(new).and(Err(no)) } else { Err(no) })
                });
                if let Err(no) = back {
                    (it.moving, it.undone) = (false, false);
                    self.keeps_swap(id, Some(&it))?;
                    return Err(no);
                }
                self.keeps_swap(id, None)?;
            }
            Old::Plugin(_) => {
                let here = self.one_here(it.kind, &it.key)?;
                if here.is_some_and(|here| here.stamp != is) {
                    return Err(other(&it.name));
                }
                self.write(Keep::Disk, |w| {
                    if servers::plugin::carries::off(w, &it.key)?.is_some_and(|off| off != it.off) {
                        return changed();
                    }
                    if let Some(new) = servers::plugin::carries::goes(w, &it.key)? {
                        w.keep(SWAPS, Uuid::now_v7(), Some(&aside(Old::Plugin(Box::new(new)))))?;
                    }
                    let Some(Swap { old: Old::Plugin(old), .. }) = w.kept::<Swap>(SWAPS, id)? else { return Ok(()) };
                    servers::plugin::carries::comes(w, *old)?;
                    w.keep::<Swap>(SWAPS, id, None)
                })
                .map_err(crate::failed)?;
            }
            Old::Service { it: old, new } => {
                self.write(Keep::Disk, |w| {
                    if let Some(new) = new.map(|new| w.server(new)).transpose()?.flatten() {
                        if !servers::carries::is_still(&new, is) {
                            return changed();
                        }
                        servers::carries::goes(w, new.id)?;
                        let old = Old::Service { it: Box::new(new), new: None };
                        w.keep(SWAPS, Uuid::now_v7(), Some(&aside(old)))?;
                    }
                    servers::carries::comes(w, (**old).clone())?;
                    w.keep::<Swap>(SWAPS, id, None)
                })
                .map_err(crate::failed)?;
            }
            Old::Setting { was, to, waits } => {
                let here = self.one_here(it.kind, &it.key)?;
                if here.and_then(|it| it.value).as_ref() != Some(&*to) {
                    return Err(other(&it.name));
                }
                std::mem::swap(was, to);
                (*waits, it.undone, it.by) = (true, true, None);
                (it.was, it.is) = (is, it.was);
                self.keeps_swap(id, Some(&it))?;
            }
        }
        self.servers.wake();
        // They wanted each to stay as it was, so nobody offers them the same again.
        self.decides_two(pair(was, is))
    }

    pub(super) fn decides_two(self: &Arc<Self>, about: Uuid) -> Came<()> {
        self.write(Keep::Disk, |w| {
            let mut all: Vec<Uuid> = w.kept(DECIDED, Uuid::nil())?.unwrap_or_default();
            all.retain(|it| *it != about);
            all.push(about);
            all.drain(..all.len().saturating_sub(DECISIONS));
            w.keep(DECIDED, Uuid::nil(), Some(&all))
        })
        .map_err(crate::failed)
    }

    pub(super) fn decided(self: &Arc<Self>) -> Came<Vec<Uuid>> {
        let all = self.write(Keep::Soon, |w| w.kept(DECIDED, Uuid::nil()));
        Ok(all.map_err(crate::failed)?.unwrap_or_default())
    }

    /// For a window: what can go back, and what it has to set.
    pub(super) fn swapped(self: &Arc<Self>) -> Came<Vec<Swapped>> {
        let all = self.write(Keep::Soon, |w| all(w)).map_err(crate::failed)?;
        let one = |(id, it): (Uuid, Swap)| {
            let sets = if let Old::Setting { to, waits: true, .. } = it.old { Some(to) } else { None };
            let shows = !it.moving && it.at + KEPT > now() && (!it.undone || sets.is_some());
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

    /// What no window has set so far counts as if it was.
    pub(super) fn to_be(self: &Arc<Self>) -> Came<Vec<(String, String, Ms)>> {
        let all = self.write(Keep::Soon, |w| all(w)).map_err(crate::failed)?;
        let waits = |(_, it): (Uuid, Swap)| match it.old {
            Old::Setting { to, waits: true, .. } => Some((it.key, to, it.at)),
            _ => None,
        };
        Ok(all.into_iter().filter_map(waits).collect())
    }

    /// The folders of plugins that are put aside. None: nobody knows, so nothing may go.
    pub(crate) fn plugins_aside(self: &Arc<Self>) -> Option<Vec<String>> {
        let all = self.write(Keep::Soon, |w| all(w)).ok()?;
        let folder =
            |it: (Uuid, Swap)| if let Old::Plugin(it) = it.1.old { Some(it.folder().to_owned()) } else { None };
        Some(all.into_iter().filter_map(folder).collect())
    }

    /// What a kill cut off: what came is in its place, or what was here is here again.
    pub(crate) fn settle_swaps(self: &Arc<Self>) {
        let Ok(all) = self.write(Keep::Soon, |w| all(w)) else { return };
        for (id, it) in all.into_iter().filter(|(_, it)| it.moving) {
            if it.undone {
                let _ = self.ends_undo(id, it);
                continue;
            }
            let here = self.one_here(it.kind, &it.key).ok().flatten();
            if self.is_here(it.kind, &it.key, it.is).unwrap_or_default() || it.kind == Carries::Setting {
                let named =
                    |w: &mut Write| Ok(w.servers()?.into_iter().find(|had| had.name == it.key).map(|it| it.id.0));
                let _ = self.is_in_place(id, self.write(Keep::Soon, named).ok().flatten());
            } else if here.is_some_and(|here| here.stamp == it.was) {
                // It had not begun.
                let _ = self.keeps_swap(id, None);
            } else {
                let _ = self.comes_back(id);
            }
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
