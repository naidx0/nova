//! What an agent opened: pages, files and terminals. It opens what it needs. Nova puts away what nobody needs any more, and
//! the agent brings it back by naming it. Away is only settled: its row, its address and its place in the talk stay.

use crate::{
    Core, Host, routines,
    tools::{Me, TURNED_OFF, did, plain, refuse},
};
use nova_model::{
    Down, Kind, Ms, NoCode, Profile, Thing, ThingId, What,
    tools::{Deed, is, short},
};
use nova_store::{Keep, Result, Write, now};
use std::{cmp::Reverse, collections::HashSet, sync::Arc};

/// So many of one agent stay open.
const STAY: usize = 24;
/// So many new ones in one turn are a loop that went wrong.
pub const LOOP: usize = 200;

/// What an agent hears of what does not come in sight by itself.
pub const ROW: &str = " as a row in the talk: a press there leads to it";

/// When its agent or the person last had something to do with it, and whether the person ever saw it.
#[derive(Clone, Copy, Default)]
pub struct Last {
    at: Ms,
    seen: bool,
}

/// What may not go away by itself now.
#[derive(Default)]
pub struct Needed {
    /// The person has it: it stands in front of them, they wrote in it, or took it over.
    pub person: HashSet<ThingId>,
    /// A program runs in it, or on it.
    pub runs: HashSet<ThingId>,
}

/// The person moved it, pinned it or put it into a group.
pub fn placed(it: &Thing) -> bool {
    it.with.is_some_and(|with| Some(with) != it.from) || it.pinned || it.group.is_some()
}

impl Needed {
    /// Whether it is the person's to put away.
    pub fn theirs(&self, it: &Thing) -> bool {
        // A page that goes on with their sign-ins is theirs too.
        let mine = matches!(it.kind, Kind::Page { profile: Profile::Mine, .. }) && it.kind.file().is_none();
        self.person.contains(&it.id) || placed(it) || mine
    }

    fn goes(&self, it: &Thing) -> bool {
        !self.theirs(it) && !self.runs.contains(&it.id)
    }
}

/// As the agent reads it.
pub fn called(all: &[Thing]) -> String {
    all.iter().map(|it| format!("{} \"{}\"", short(it.id.0), plain(&it.name))).collect::<Vec<_>>().join(", ")
}

fn theirs(all: &[Thing]) -> String {
    format!("The person has these, so they stay: {}.", called(all))
}

/// All that this agent opened, without its sessions.
pub fn tools_of(w: &Write, thing: ThingId) -> Result<Vec<Thing>> {
    Ok(w.started_by(thing)?.into_iter().filter(|it| !it.is_thread() && !it.inside).collect())
}

/// The one it has with this address already, rather one that is open.
pub fn same_address(w: &Write, thing: ThingId, kind: &Kind) -> Result<Option<Thing>> {
    let Kind::Page { url, .. } = kind else { return Ok(None) };
    let its = |it: &Thing| matches!(&it.kind, Kind::Page { url: its, profile: Profile::Agents } if its.trim_end_matches('/') == url.trim_end_matches('/'));
    Ok(tools_of(w, thing)?.into_iter().filter(its).min_by_key(|it| (it.settled, Reverse(it.touched), it.id)))
}

impl Core {
    pub fn needed(&self, host: &Host) -> Needed {
        let own = || self.windows.values().filter(|it| it.guest.is_none());
        let person = own().flat_map(|it| it.keeps.as_ref().unwrap_or(&it.pages).iter().chain(&it.yours)).copied();
        let shells = host.terminals.shells().into_iter().map(|it| it.thing);
        Needed { person: person.collect(), runs: shells.chain(host.hands.pages()).collect() }
    }
}

impl Host {
    /// A write that sees what may not go away, and the windows cannot change that in the middle of it.
    pub fn write_open<T>(self: &Arc<Self>, change: impl FnOnce(&mut Write, &Needed) -> Result<T>) -> Result<T> {
        let mut core = self.core();
        let needed = core.needed(self);
        let (value, news) = core.store.write(Keep::Disk, |w| change(w, &needed))?;
        self.after(&mut core, news);
        Ok(value)
    }

    /// The window says what it needs. Of whatever is not in it any more, this was the person's last look.
    pub fn kept(self: &Arc<Self>, window: u64, keeps: Vec<ThingId>) {
        let mut core = self.core();
        let Some(it) = core.windows.get_mut(&window) else { return };
        let old = it.keeps.replace(keeps.clone()).unwrap_or_default();
        let at = now();
        // They went back to what they had closed, so it is as any other again.
        let shut = |w: &mut Write| {
            for id in keeps.iter().filter(|it| !old.contains(it)) {
                if w.thing(*id)?.is_some_and(|it| it.shut && !it.settled) {
                    w.change_thing(*id, |it| (it.shut, it.behind, it.extra) = (false, false, false))?;
                }
            }
            Ok(())
        };
        if let Ok(((), news)) = core.store.write(Keep::Soon, shut) {
            self.after(&mut core, news);
        }
        crate::lock(&self.used).extend(old.into_iter().map(|it| (it, Last { at, seen: true })));
    }

    /// When it was last used.
    fn last(&self, it: &Thing) -> Last {
        crate::lock(&self.used).get(&it.id).copied().unwrap_or(Last { at: it.touched, seen: false })
    }

    fn now_used(&self, thing: ThingId, at: Ms) {
        crate::lock(&self.used).entry(thing).or_default().at = at;
    }

    /// Its agent works with it now. One that was away is back.
    pub fn uses(&self, w: &mut Write, needed: &Needed, thing: ThingId, it: &mut Thing) -> Result<()> {
        if it.from != Some(thing) || it.is_thread() {
            return Ok(());
        }
        // One of a run is only there as long as the person lets it read as them.
        if routines::alone(w, thing)? && !routines::as_you(w, thing)? {
            return refuse(NoCode::Forbidden, TURNED_OFF);
        }
        self.now_used(it.id, w.now);
        if it.settled {
            it.settle(false);
            w.put_thing(it.clone())?;
            self.makes_room(w, needed, thing, it.id)?;
        }
        Ok(())
    }

    /// Puts away what nobody needs until so many stay as may. First what the agent opened for itself, then what the person
    /// has seen, last what they have not seen, each time what was not used for longest. Gives what went.
    pub fn makes_room(&self, w: &mut Write, needed: &Needed, thing: ThingId, new: ThingId) -> Result<Vec<Thing>> {
        let mut open = tools_of(w, thing)?;
        open.retain(|it| !it.settled);
        let more = open.len().saturating_sub(STAY);
        open.retain(|it| it.id != new && needed.goes(it));
        open.sort_by_cached_key(|it| {
            let last = self.last(it);
            (!it.behind, !last.seen, last.at, it.id)
        });
        open.truncate(more);
        for it in &open {
            self.puts(w, it, true)?;
        }
        Ok(open)
    }

    fn puts(&self, w: &mut Write, it: &Thing, away: bool) -> Result<()> {
        if away {
            crate::lock(&self.used).remove(&it.id);
        }
        w.change_thing(it.id, |it| it.settle(away))
    }

    /// Settle, back and stop with what this agent opened: one, several with commas between, or all. None: it means no such.
    pub async fn with_opened(self: &Arc<Self>, thing: ThingId, deed: Deed, to: &str) -> Result<Option<String>> {
        let whole = deed == Deed::Settle && to.trim().eq_ignore_ascii_case("all");
        let (me, all) = self.write(Keep::Soon, |w| {
            let me = self.me(w, thing)?;
            let tools = tools_of(w, thing)?;
            if whole {
                return Ok((me, tools));
            }
            // Of several with one name rather the one with which there is something to do.
            let find = |what: &str| {
                let ours = |it: &&Thing| is(it.id.0, what) || it.name.eq_ignore_ascii_case(what.trim());
                tools
                    .iter()
                    .filter(ours)
                    .min_by_key(|it| (it.settled != (deed == Deed::Back), Reverse(it.touched)))
                    .cloned()
            };
            if let Some(it) = find(to) {
                return Ok((me, vec![it]));
            }
            let parts: Vec<_> = to.split(',').map(str::trim).filter(|it| !it.is_empty()).collect();
            let found: Vec<_> = parts.iter().map(|it| find(it)).collect();
            if found.iter().any(Option::is_some)
                && let Some(at) = found.iter().position(Option::is_none)
            {
                return refuse(
                    NoCode::Missing,
                    format!("You opened nothing called {}. Nothing was done.", plain(parts[at])),
                );
            }
            Ok((me, found.into_iter().flatten().collect()))
        })?;
        if all.is_empty() && !whole {
            return Ok(None);
        }
        let ids: Vec<_> = all.iter().map(|it| it.id).collect();
        if deed != Deed::Stop {
            return self.tidies(&me, &ids, whole, deed == Deed::Settle).map(Some);
        }
        // The person can have taken over a terminal and run something of their own there.
        let needed = self.core().needed(self);
        let (stay, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| needed.theirs(it));
        let mut words = vec![];
        if !all.is_empty() {
            let ids: Vec<_> = all.iter().map(|it| it.id).collect();
            let told = nova_model::stopped(&self.stops_in(&ids).await);
            if told.is_some() {
                let says =
                    |w: &mut Write| all.iter().try_for_each(|it| did(w, &me, What::Stopped, Some(it.id), &it.name));
                self.write(Keep::Soon, says)?;
            }
            words.push(told.map_or_else(|| "Nothing runs there.".into(), |it| format!("{it}.")));
        }
        if !stay.is_empty() {
            words.push(theirs(&stay));
        }
        Ok(Some(words.join(" ")))
    }

    /// The agent does it itself, with those that it opened. Gives what it hears about them.
    pub fn tidies(self: &Arc<Self>, me: &Me, all: &[ThingId], whole: bool, away: bool) -> Result<String> {
        let thing = me.thing.id;
        let (done, stay) = self.write_open(|w, needed| {
            let (mut done, mut stay) = (vec![], vec![]);
            for it in tools_of(w, thing)?.into_iter().filter(|it| all.contains(&it.id)) {
                if away && needed.theirs(&it) {
                    stay.push(it);
                } else if it.settled != away && !(whole && needed.runs.contains(&it.id)) {
                    self.puts(w, &it, away)?;
                    did(w, me, if away { What::Settled } else { What::Changed }, Some(it.id), &it.name)?;
                    done.push(it);
                }
            }
            if !away && let Some(last) = done.last() {
                done.iter().for_each(|it| self.now_used(it.id, w.now));
                self.makes_room(w, needed, thing, last.id)?;
            }
            Ok((done, stay))
        })?;
        if !away {
            done.iter().for_each(|it| self.again(it.id));
        }
        let mut words = vec![];
        if !done.is_empty() {
            words.push(format!("{}: {}.", if away { "Closed" } else { "Back" }, called(&done)));
        }
        if !stay.is_empty() {
            words.push(theirs(&stay));
        }
        if words.is_empty() {
            words.push(if away { "Nothing of it was open." } else { "Nothing of it was away." }.into());
        }
        Ok(words.join(" "))
    }

    /// Its windows load it anew and show it, if it is to be seen.
    pub fn again(&self, page: ThingId) {
        self.core().send(&Down::Again { page }, |w| w.guest.is_none() && w.watches);
    }

    /// Too many new ones: nothing but a loop does that.
    pub fn loops<T>(&self, w: &Write, thing: ThingId) -> Result<T> {
        let mut last = tools_of(w, thing)?;
        last.sort_by_cached_key(|it| Reverse((self.last(it).at, it.id)));
        last.truncate(3);
        refuse(
            NoCode::Forbidden,
            format!(
                "You opened {LOOP} new things in this turn. Go on with one that you have. Last you used {}.",
                called(&last)
            ),
        )
    }
}
